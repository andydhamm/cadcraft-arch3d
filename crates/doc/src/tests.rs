use crate::DimKind;
use crate::arch::*;
use crate::*;
use cadcraft_geom::{Bounds2, Mat3, PolyVertex, Vec2, Vec3};

fn line(a: (f64, f64), b: (f64, f64)) -> EntityKind {
    EntityKind::Line(Line { a: Vec3::new(a.0, a.1, 0.0), b: Vec3::new(b.0, b.1, 0.0) })
}

#[test]
fn new_drawing_has_standard_tables() {
    let d = Drawing::new_imperial();
    assert!(d.layer("0").is_some());
    assert!(d.linetype("continuous").is_some());
    assert!(d.text_style("Standard").is_some());
    assert_eq!(d.header.f64("TEXTSIZE", 0.0), 0.2);
    let m = Drawing::new_metric();
    assert!(m.dim_style("ISO-25").is_some());
}

#[test]
fn new_metric_drawing_has_metric_multileader_and_table_styles() {
    let m = Drawing::new_metric();
    let iso = m.dim_style("ISO-25").unwrap();
    let ml = m.mleader_styles.iter().find(|s| s.name == "Standard").unwrap();
    assert_eq!((ml.text_height, ml.arrow_size), (iso.text_height, iso.arrow_size));
    assert_eq!(ml.dogleg, 5.0);
    let ts = m.table_styles.iter().find(|s| s.name == "Standard").unwrap();
    assert_eq!(ts.text_height, iso.text_height);
    assert_eq!(iso.text_height, 2.5);

    let i = Drawing::new_imperial();
    assert_eq!(i.mleader_styles, vec![MLeaderStyle::default()]);
    assert_eq!(i.table_styles, vec![TableStyle::default()]);
    assert_eq!((i.mleader_styles[0].text_height, i.table_styles[0].text_height), (0.18, 0.18));
}

#[test]
fn add_and_extents() {
    let mut d = Drawing::new_imperial();
    d.add(&Space::Model, Common::default(), line((0.0, 0.0), (10.0, 5.0))).unwrap();
    d.add(&Space::Model, Common::default(), EntityKind::Circle(Circle { center: Vec3::new(20.0, 0.0, 0.0), radius: 2.0 })).unwrap();
    let b = d.extents(&Space::Model);
    assert_eq!(b.min, Vec2::new(0.0, -2.0));
    assert_eq!(b.max, Vec2::new(22.0, 5.0));
}

#[test]
fn hidden_layers_excluded_from_extents() {
    let mut d = Drawing::new_imperial();
    let c = Common { layer: "Hidden".into(), ..Default::default() };
    d.add(&Space::Model, c, line((100.0, 100.0), (200.0, 200.0))).unwrap();
    d.add(&Space::Model, Common::default(), line((0.0, 0.0), (1.0, 1.0))).unwrap();
    d.layer_mut("Hidden").unwrap().on = false;
    assert_eq!(d.extents(&Space::Model).max, Vec2::new(200.0, 200.0));
    d.layer_mut("Hidden").unwrap().frozen = true;
    assert_eq!(d.extents(&Space::Model).max, Vec2::new(1.0, 1.0));
}

/// DXF group 12: a dimension moved by an older AutoCAD keeps its `*D` block where it was and
/// the move in the insertion point, and the block draws translated by it. Extents follow the
/// drawing, not the stale block contents (#2634).
#[test]
fn dimension_insertion_point_moves_its_block_in_extents() {
    let moved = |ins: Vec3| {
        let mut d = Drawing::new_metric();
        let mut blk = Block::new("*D1");
        blk.entities.push(on_layer("0", line((850.0, 920.0), (860.0, 920.0)), 2));
        d.blocks.insert("*D1".into(), std::sync::Arc::new(blk));
        let dm = Dimension {
            kind: DimKind::Aligned,
            defpt: Vec3::new(5.0, 1.0, 0.0),
            text_mid: Vec3::ZERO,
            p13: Vec3::ZERO,
            p14: Vec3::new(10.0, 0.0, 0.0),
            p15: Vec3::ZERO,
            p16: Vec3::ZERO,
            text: String::new(),
            style: "Standard".into(),
            measurement: 0.0,
            text_rotation: 0.0,
            user_text_pos: false,
            block: Some("*D1".into()),
            insertion_point: ins,
            overrides: Default::default(),
            assoc: Vec::new(),
            marks: Default::default(),
        };
        d.add(&Space::Model, Common::default(), EntityKind::Dimension(dm)).unwrap();
        d
    };
    // Without the offset the block's far-away contents reach the extents.
    assert!(moved(Vec3::ZERO).extents(&Space::Model).max.x > 800.0);
    // With it, the block draws at the definition points and the extents stay at the drawing.
    assert!(moved(Vec3::new(-850.0, -920.0, 0.0)).extents(&Space::Model).max.x < 20.0);
}

/// ZOOM Extents in AutoCAD 2024 (accoreconsole, EXTMIN/EXTMAX read back; AutoCAD pads them by a
/// few hundredths): a layer turned off counts and a frozen one does not, for an entity, for an
/// entity inside a block, and for a block reference itself.
#[test]
fn extents_count_layers_turned_off_as_autocad() {
    let mut d = Drawing::new_imperial();
    for (name, on, frozen) in [("OFFL", false, false), ("FRZ", true, true), ("BOFF", false, false), ("BFRZ", true, true)] {
        let mut l = Layer::new(name);
        (l.on, l.frozen) = (on, frozen);
        d.layers.push(l);
    }
    for (layer, b) in [("0", (10.0, 10.0)), ("OFFL", (100.0, 0.0)), ("FRZ", (0.0, 200.0))] {
        d.add(&Space::Model, Common { layer: layer.into(), ..Default::default() }, line((0.0, 0.0), b)).unwrap();
    }
    // AutoCAD: (-0.013, -0.009)…(100.027, 10.006).
    assert_eq!(extents_pair(&d), (Vec2::ZERO, Vec2::new(100.0, 10.0)));

    let mut d = Drawing::new_imperial();
    for (name, on, frozen) in [("FRZ", true, true), ("BOFF", false, false), ("BFRZ", true, true)] {
        let mut l = Layer::new(name);
        (l.on, l.frozen) = (on, frozen);
        d.layers.push(l);
    }
    let mut blk = Block::new("BX");
    blk.entities.push(on_layer("0", line((0.0, 0.0), (1.0, 1.0)), 1));
    blk.entities.push(on_layer("BOFF", line((0.0, 0.0), (50.0, 0.0)), 2));
    blk.entities.push(on_layer("BFRZ", line((0.0, 0.0), (0.0, 70.0)), 3));
    d.blocks.insert("BX".into(), std::sync::Arc::new(blk));
    let at = |x: f64| match plain_insert("BX") {
        EntityKind::Insert(i) => EntityKind::Insert(Insert { insert: Vec3::new(x, x, 0.0), ..i }),
        k => k,
    };
    d.add(&Space::Model, Common::default(), at(1000.0)).unwrap();
    d.add(&Space::Model, Common { layer: "FRZ".into(), ..Default::default() }, at(-500.0)).unwrap();
    // AutoCAD: (1000, 1000)…(1050, 1001).
    assert_eq!(extents_pair(&d), (Vec2::new(1000.0, 1000.0), Vec2::new(1050.0, 1001.0)));

    // An insert's attributes lie on their own layer, else on their definition's: one on a frozen
    // layer either way does not count, one on a layer turned off does.
    let mut d = Drawing::new_imperial();
    for (name, on, frozen) in [("IOFF", false, false), ("AOFF", false, false), ("AFRZ", true, true)] {
        let mut l = Layer::new(name);
        (l.on, l.frozen) = (on, frozen);
        d.layers.push(l);
    }
    let attrib = |tag: &str, at: (f64, f64), layer: Option<&str>| {
        let mut a = plain_attrib(tag);
        a.text.insert = Vec3::new(at.0, at.1, 0.0);
        a.props.layer = layer.map(str::to_string);
        a
    };
    let mut blk = Block::new("BA");
    blk.entities.push(on_layer("0", line((0.0, 0.0), (1.0, 1.0)), 1));
    blk.entities.push(on_layer("AFRZ", EntityKind::AttDef(plain_attrib("DEF")), 2));
    d.blocks.insert("BA".into(), std::sync::Arc::new(blk));
    let ins = match plain_insert("BA") {
        EntityKind::Insert(i) => {
            let attribs =
                vec![attrib("OWN", (0.0, 300.0), Some("AFRZ")), attrib("DEF", (0.0, -400.0), None), attrib("OFF", (40.0, 0.0), Some("AOFF"))];
            EntityKind::Insert(Insert { attribs, ..i })
        }
        k => k,
    };
    d.add(&Space::Model, Common { layer: "IOFF".into(), ..Default::default() }, ins).unwrap();
    let (min, max) = extents_pair(&d);
    assert!(min.y > -1.0 && max.y < 50.0 && max.x > 40.0, "{min:?} {max:?}");
}

#[test]
fn rays_and_xlines_do_not_stretch_extents() {
    // ZOOM Extents ignores infinite lines; real drawings carry stray rays millions of units away.
    let mut d = Drawing::new_imperial();
    d.add(&Space::Model, Common::default(), line((0.0, 0.0), (1.0, 1.0))).unwrap();
    let far = Vec3::new(-1_977_989.0, -1_952_638.0, 0.0);
    d.add(&Space::Model, Common::default(), EntityKind::Ray(RayLine { base: far, dir: Vec3::new(-0.7, -0.7, 0.0) })).unwrap();
    d.add(&Space::Model, Common::default(), EntityKind::XLine(RayLine { base: far, dir: Vec3::new(1.0, 0.0, 0.0) })).unwrap();
    let b = d.extents(&Space::Model);
    assert_eq!((b.min, b.max), (Vec2::ZERO, Vec2::new(1.0, 1.0)));
}

#[test]
fn inserts_of_missing_or_empty_blocks_do_not_stretch_extents() {
    // An unloaded xref or a purged definition draws nothing, so its insertion point is not an extent.
    let mut d = Drawing::new_imperial();
    d.add(&Space::Model, Common::default(), line((0.0, 0.0), (1.0, 1.0))).unwrap();
    let ins = |block: &str, x: f64, y: f64| {
        EntityKind::Insert(Insert {
            block: block.into(),
            insert: Vec3::new(x, y, 0.0),
            scale: Vec3::new(1.0, 1.0, 1.0),
            rotation: 0.0,
            attribs: vec![],
            cols: 1,
            rows: 1,
            col_spacing: 0.0,
            row_spacing: 0.0,
            clip: None,
        })
    };
    d.blocks.insert("Empty".into(), std::sync::Arc::new(Block::new("Empty")));
    d.add(&Space::Model, Common::default(), ins("Missing", -125_319.0, -79_990.0)).unwrap();
    d.add(&Space::Model, Common::default(), ins("Empty", 55_652.0, -3_448_576.0)).unwrap();
    let b = d.extents(&Space::Model);
    assert_eq!((b.min, b.max), (Vec2::ZERO, Vec2::new(1.0, 1.0)));
    // A block with geometry still counts.
    let mut full = Block::new("Full");
    full.entities.push(Entity::new(Handle(1), line((0.0, 0.0), (2.0, 2.0))));
    d.blocks.insert("Full".into(), std::sync::Arc::new(full));
    d.add(&Space::Model, Common::default(), ins("Full", 10.0, 10.0)).unwrap();
    assert_eq!(d.extents(&Space::Model).max, Vec2::new(12.0, 12.0));
}

#[test]
fn visible_attributes_of_a_missing_block_still_count() {
    // The renderer draws the attributes of a reference whose definition is missing, so they are
    // extents and selection targets, as with an empty definition. The insertion point still isn't.
    let attrib = |invisible: bool| Attrib {
        tag: "TAG".into(),
        text: Text {
            insert: Vec3::new(1000.0, 1000.0, 0.0),
            align_pt: None,
            height: 10.0,
            value: "hello".into(),
            rotation: 0.0,
            width_factor: 1.0,
            oblique: 0.0,
            style: "Standard".into(),
            halign: HAlign::Left,
            valign: VAlign::Baseline,
        },
        invisible,
        constant: false,
        prompt: String::new(),
        props: Default::default(),
        multiline: None,
        modes: Default::default(),
    };
    let ins = |block: &str, attribs: Vec<Attrib>| {
        Entity::new(
            Handle(1),
            EntityKind::Insert(Insert {
                block: block.into(),
                insert: Vec3::ZERO,
                scale: Vec3::new(1.0, 1.0, 1.0),
                rotation: 0.0,
                attribs,
                cols: 1,
                rows: 1,
                col_spacing: 0.0,
                row_spacing: 0.0,
                clip: None,
            }),
        )
    };
    let mut d = Drawing::new_imperial();
    d.blocks.insert("Empty".into(), std::sync::Arc::new(Block::new("Empty")));
    let missing = entity_bounds(&d, &ins("Missing", vec![attrib(false)]), 0);
    let empty = entity_bounds(&d, &ins("Empty", vec![attrib(false)]), 0);
    assert!(!missing.is_empty());
    assert_eq!((missing.min, missing.max), (empty.min, empty.max));
    assert_eq!(missing.min, Vec2::new(1000.0, 1000.0));
    // Without a visible attribute there is nothing to measure.
    assert!(entity_bounds(&d, &ins("Missing", vec![]), 0).is_empty());
    assert!(entity_bounds(&d, &ins("Missing", vec![attrib(true)]), 0).is_empty());
}

#[test]
fn transform_arc_mirror_keeps_shape() {
    let mut k = EntityKind::Arc(Arc { center: Vec3::ZERO, radius: 1.0, start: 0.0, end: std::f64::consts::FRAC_PI_2 });
    k.transform(&Mat3::mirror(Vec2::ZERO, Vec2::Y));
    if let EntityKind::Arc(a) = k {
        let g = cadcraft_geom::Arc::new(a.center.xy(), a.radius, a.start, a.end);
        assert!(g.mid_point().near(Vec2::from_angle(3.0 * std::f64::consts::FRAC_PI_4), 1e-9));
    } else {
        panic!()
    }
}

#[test]
fn insert_bounds_with_cyclic_block_terminate() {
    let mut d = Drawing::new_imperial();
    let mut b = Block::new("A");
    b.entities.push(Entity::new(
        Handle(1),
        EntityKind::Insert(Insert {
            block: "A".into(),
            insert: Vec3::ZERO,
            scale: Vec3::new(1.0, 1.0, 1.0),
            rotation: 0.0,
            attribs: vec![],
            cols: 1,
            rows: 1,
            col_spacing: 0.0,
            row_spacing: 0.0,
            clip: None,
        }),
    ));
    b.entities.push(Entity::new(Handle(2), line((0.0, 0.0), (1.0, 1.0))));
    d.blocks.insert("A".into(), std::sync::Arc::new(b));
    let h = d
        .add(
            &Space::Model,
            Common::default(),
            EntityKind::Insert(Insert {
                block: "A".into(),
                insert: Vec3::new(5.0, 5.0, 0.0),
                scale: Vec3::new(2.0, 2.0, 1.0),
                rotation: 0.0,
                attribs: vec![],
                cols: 1,
                rows: 1,
                col_spacing: 0.0,
                row_spacing: 0.0,
                clip: None,
            }),
        )
        .unwrap();
    let e = d.entity(h).unwrap().clone();
    let bb = entity_bounds(&d, &e, 0);
    assert_eq!(bb.max, Vec2::new(7.0, 7.0));
}

#[test]
fn entity_serde_roundtrip() {
    let e = Entity::new(Handle(7), line((1.0, 2.0), (3.0, 4.0)));
    let s = serde_json::to_string(&e).unwrap();
    let back: Entity = serde_json::from_str(&s).unwrap();
    assert_eq!(e, back);
}

#[test]
fn paper_space_entities() {
    let mut d = Drawing::new_imperial();
    let h = d.add(&Space::Paper("Layout1".into()), Common::default(), line((0.0, 0.0), (1.0, 0.0))).unwrap();
    assert_eq!(d.space_of(h), Some(Space::Paper("Layout1".into())));
    assert!(d.remove_entity(h).is_some());
    assert_eq!(d.entity_count(), 0);
}

fn wide_pline(verts: &[(f64, f64, f64, f64, f64)], closed: bool, const_width: f64) -> Bounds2 {
    // (x, y, start width, end width, bulge) per vertex.
    let mut d = Drawing::new_metric();
    let vertices = verts.iter().map(|&(x, y, s, e, b)| PolyVertex { p: Vec2::new(x, y), bulge: b, start_width: s, end_width: e }).collect();
    let kind = EntityKind::LwPolyline(LwPolyline { vertices, closed, const_width, elevation: 0.0, plinegen: false });
    d.add(&Space::Model, Common::default(), kind).unwrap();
    d.extents(&Space::Model)
}

fn near_bounds(b: Bounds2, min: (f64, f64), max: (f64, f64)) -> bool {
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    close(b.min.x, min.0) && close(b.min.y, min.1) && close(b.max.x, max.0) && close(b.max.y, max.1)
}

/// #90: a polyline's extents enclose its drawn band, whether the width is constant or per segment.
#[test]
fn wide_polyline_extents_follow_the_band() {
    // The issue's cases: constant width, the same band from per-segment widths, a taper,
    // two segments of different widths, and a width on the open end vertex (which draws nothing).
    let b = wide_pline(&[(0.0, 0.0, 0.0, 0.0, 0.0), (10.0, 0.0, 0.0, 0.0, 0.0)], false, 2.0);
    assert!(near_bounds(b, (0.0, -1.0), (10.0, 1.0)), "{b:?}");
    let b = wide_pline(&[(0.0, 0.0, 2.0, 2.0, 0.0), (10.0, 0.0, 2.0, 2.0, 0.0)], false, 0.0);
    assert!(near_bounds(b, (0.0, -1.0), (10.0, 1.0)), "{b:?}");
    let b = wide_pline(&[(0.0, 0.0, 0.0, 4.0, 0.0), (10.0, 0.0, 4.0, 0.0, 0.0)], false, 0.0);
    assert!(near_bounds(b, (0.0, -2.0), (10.0, 2.0)), "{b:?}");
    let b = wide_pline(&[(0.0, 0.0, 2.0, 2.0, 0.0), (10.0, 0.0, 6.0, 6.0, 0.0), (20.0, 0.0, 0.0, 0.0, 0.0)], false, 0.0);
    assert!(near_bounds(b, (0.0, -3.0), (20.0, 3.0)), "{b:?}");
    let b = wide_pline(&[(0.0, 0.0, 0.0, 0.0, 0.0), (10.0, 0.0, 6.0, 6.0, 0.0)], false, 0.0);
    assert!(near_bounds(b, (0.0, 0.0), (10.0, 0.0)), "{b:?}");
    // A diagonal band: its exact corners, not the centre line padded by the half-width.
    let h = std::f64::consts::FRAC_1_SQRT_2;
    let b = wide_pline(&[(0.0, 0.0, 0.0, 0.0, 0.0), (10.0, 10.0, 0.0, 0.0, 0.0)], false, 2.0);
    assert!(near_bounds(b, (-h, -h), (10.0 + h, 10.0 + h)), "{b:?}");
    // A closed polyline's closing segment counts (here the only wide one).
    let sq = [(0.0, 0.0, 0.0, 0.0, 0.0), (10.0, 0.0, 0.0, 0.0, 0.0), (10.0, 10.0, 0.0, 0.0, 0.0), (0.0, 10.0, 2.0, 2.0, 0.0)];
    assert!(near_bounds(wide_pline(&sq, true, 0.0), (-1.0, 0.0), (10.0, 10.0)));
    assert!(near_bounds(wide_pline(&sq, false, 0.0), (0.0, 0.0), (10.0, 10.0)), "open: the end vertex starts no segment");
    // Non-finite or negative widths count as zero.
    let b = wide_pline(&[(0.0, 0.0, f64::NAN, f64::INFINITY, 0.0), (10.0, 0.0, 0.0, 0.0, 0.0)], false, 0.0);
    assert!(near_bounds(b, (0.0, 0.0), (10.0, 0.0)), "{b:?}");
    let b = wide_pline(&[(0.0, 0.0, -4.0, -4.0, 0.0), (10.0, 0.0, 0.0, 0.0, 0.0)], false, 0.0);
    assert!(near_bounds(b, (0.0, 0.0), (10.0, 0.0)), "{b:?}");
}

/// A wide arc segment reaches its outer edge (radius plus half the width), never less, and only
/// by the sampling tolerance more.
#[test]
fn wide_arc_segment_extents_reach_the_outer_edge() {
    // A half circle below the axis (bulge 1, counter-clockwise from (0,0) to (10,0)), radius 5.
    let exact_min = (-1.0, -6.0);
    let exact_max = (11.0, 0.0);
    for b in [
        wide_pline(&[(0.0, 0.0, 0.0, 0.0, 1.0), (10.0, 0.0, 0.0, 0.0, 0.0)], false, 2.0),
        wide_pline(&[(0.0, 0.0, 2.0, 2.0, 1.0), (10.0, 0.0, 0.0, 0.0, 0.0)], false, 0.0),
    ] {
        assert!(b.min.x <= exact_min.0 && b.min.y <= exact_min.1 && b.max.x >= exact_max.0 && b.max.y >= exact_max.1, "never smaller: {b:?}");
        assert!(
            b.min.x > exact_min.0 - 1e-3 && b.min.y > exact_min.1 - 1e-3 && b.max.x < exact_max.0 + 1e-3 && b.max.y < exact_max.1 + 1e-3,
            "tight: {b:?}"
        );
    }
    // A taper along the arc (0 to 4 wide): compared with a brute-force sampling of both band
    // edges, since the extremes of a tapering curve lie between the obvious points.
    let b = wide_pline(&[(0.0, 0.0, 0.0, 4.0, 1.0), (10.0, 0.0, 0.0, 0.0, 0.0)], false, 0.0);
    let mut exact = Bounds2::EMPTY;
    for k in 0..=100_000 {
        let t = f64::from(k) / 100_000.0;
        // Counter-clockwise from angle pi (the start, (0,0)) to 2 pi (the end, (10,0)).
        let a = std::f64::consts::PI * (1.0 + t);
        let dir = Vec2::new(a.cos(), a.sin());
        let h = 2.0 * t;
        exact.add(Vec2::new(5.0, 0.0) + dir * (5.0 + h));
        exact.add(Vec2::new(5.0, 0.0) + dir * (5.0 - h));
    }
    for (got, want, outward) in [(b.min.x, exact.min.x, -1.0), (b.min.y, exact.min.y, -1.0), (b.max.x, exact.max.x, 1.0), (b.max.y, exact.max.y, 1.0)]
    {
        let over = (got - want) * outward;
        assert!(over > -1e-6 && over < 1e-3, "got {b:?}, exact {exact:?}");
    }
}

fn plain_insert(block: &str) -> EntityKind {
    EntityKind::Insert(Insert {
        block: block.into(),
        insert: Vec3::ZERO,
        scale: Vec3::new(1.0, 1.0, 1.0),
        rotation: 0.0,
        attribs: vec![],
        cols: 1,
        rows: 1,
        col_spacing: 0.0,
        row_spacing: 0.0,
        clip: None,
    })
}

/// An attribute (or its definition) `tag` at the origin, one unit high, reading "x".
fn plain_attrib(tag: &str) -> Attrib {
    Attrib {
        tag: tag.into(),
        text: Text {
            insert: Vec3::ZERO,
            align_pt: None,
            height: 1.0,
            value: "x".into(),
            rotation: 0.0,
            width_factor: 1.0,
            oblique: 0.0,
            style: "Standard".into(),
            halign: HAlign::Left,
            valign: VAlign::Baseline,
        },
        invisible: false,
        constant: false,
        prompt: String::new(),
        props: Default::default(),
        multiline: None,
        modes: Default::default(),
    }
}

fn on_layer(layer: &str, kind: EntityKind, h: u64) -> Entity {
    Entity { handle: Handle(h), common: Common { layer: layer.into(), ..Default::default() }, kind }
}

/// Model space with one insert of a block holding a near line (0,0)-(1,1) plus `extra`.
fn drawing_with_block(extra: Entity) -> Drawing {
    let mut d = Drawing::new_imperial();
    let mut blk = Block::new("B");
    blk.entities.push(Entity::new(Handle(1), line((0.0, 0.0), (1.0, 1.0))));
    blk.entities.push(extra);
    d.blocks.insert("B".into(), std::sync::Arc::new(blk));
    d.add(&Space::Model, Common::default(), plain_insert("B")).unwrap();
    d
}

fn far_line(layer: &str) -> Entity {
    on_layer(layer, line((5000.0, 5000.0), (6000.0, 6000.0)), 2)
}

fn extents_pair(d: &Drawing) -> (Vec2, Vec2) {
    let b = d.extents(&Space::Model);
    (b.min, b.max)
}

/// #706: block A reaches B once through a chain of 14 blocks (B at depth 15, its line's block E at
/// 16, past the limit) and once directly (B at depth 1). `children` picks which of the two A holds.
fn deep_and_shallow(children: &[&str]) -> Drawing {
    let mut d = Drawing::new_imperial();
    let mut add = |name: &str, kids: Vec<EntityKind>| {
        let mut blk = Block::new(name);
        for (i, k) in kids.into_iter().enumerate() {
            blk.entities.push(Entity::new(Handle(i as u64 + 1), k));
        }
        d.blocks.insert(name.into(), std::sync::Arc::new(blk));
    };
    add("E", vec![line((1000.0, 1000.0), (2000.0, 1000.0))]);
    add("B", vec![plain_insert("E")]);
    for i in 1..=14 {
        let next = if i == 14 { "B".to_string() } else { format!("C{}", i + 1) };
        add(&format!("C{i}"), vec![plain_insert(&next)]);
    }
    add("A", children.iter().map(|c| plain_insert(c)).collect());
    d.add(&Space::Model, Common::default(), plain_insert("A")).unwrap();
    d
}

#[test]
fn deep_block_visit_does_not_hide_a_shallow_reference() {
    let line = (Vec2::new(1000.0, 1000.0), Vec2::new(2000.0, 1000.0));
    // Control: past the limit, the deep path alone contributes nothing.
    assert!(deep_and_shallow(&["C1"]).extents(&Space::Model).is_empty());
    assert_eq!(extents_pair(&deep_and_shallow(&["B"])), line);
    assert_eq!(extents_pair(&deep_and_shallow(&["B", "C1"])), line);
    assert_eq!(extents_pair(&deep_and_shallow(&["C1", "B"])), line);
}

#[test]
fn block_entity_with_invisible_flag_is_ignored_in_insert_extents() {
    let mut far = far_line("0");
    far.common.visible = false;
    let d = drawing_with_block(far);
    assert_eq!(extents_pair(&d), (Vec2::ZERO, Vec2::new(1.0, 1.0)));
    // Control: the same entity visible does count.
    let d = drawing_with_block(far_line("0"));
    assert_eq!(d.extents(&Space::Model).max, Vec2::new(6000.0, 6000.0));
}

#[test]
fn a_visible_constant_attribute_definition_counts_in_insert_extents() {
    // #3413: a reference draws a constant definition's value, so its extents reach it.
    let def = |constant: bool, invisible: bool| {
        let mut a = plain_attrib("C");
        a.text.insert = Vec3::new(0.0, 50.0, 0.0);
        (a.constant, a.invisible) = (constant, invisible);
        Entity::new(Handle(2), EntityKind::AttDef(a))
    };
    let near = extents_pair(&drawing_with_block(def(false, false))).1;
    assert!(extents_pair(&drawing_with_block(def(true, false))).1.y > near.y + 40.0);
    // An invisible constant one, like a variable one, does not count.
    assert_eq!(extents_pair(&drawing_with_block(def(true, true))).1, near);
}

#[test]
fn block_entity_on_off_or_frozen_layer_is_ignored() {
    let mut d = drawing_with_block(far_line("Hidden"));
    assert!(d.layer("Hidden").is_none(), "block contents do not create layers");
    let mut layer = Layer::new("Hidden");
    layer.frozen = true;
    d.layers.push(layer);
    assert_eq!(extents_pair(&d), (Vec2::ZERO, Vec2::new(1.0, 1.0)));
    // Thawed but turned off, it counts.
    let l = d.layer_mut("Hidden").unwrap();
    l.frozen = false;
    l.on = false;
    assert_eq!(d.extents(&Space::Model).max, Vec2::new(6000.0, 6000.0));
}

#[test]
fn block_entity_on_layer_zero_counts_even_if_layer_zero_is_off_or_missing() {
    // Layer "0" takes the insert's layer, which the caller has already checked; so it counts here.
    // The insert itself sits on layer "Vis".
    let mut d = Drawing::new_imperial();
    d.add(&Space::Model, Common { layer: "Vis".into(), ..Default::default() }, plain_insert("B")).unwrap();
    let mut blk = Block::new("B");
    blk.entities.push(far_line("0"));
    d.blocks.insert("B".into(), std::sync::Arc::new(blk));
    // Layer 0 switched off.
    d.layer_mut("0").unwrap().on = false;
    assert_eq!(d.extents(&Space::Model).max, Vec2::new(6000.0, 6000.0));
    // Layer 0 frozen.
    let l = d.layer_mut("0").unwrap();
    l.on = true;
    l.frozen = true;
    assert_eq!(d.extents(&Space::Model).max, Vec2::new(6000.0, 6000.0));
    // Layer 0 not defined at all.
    d.layers.retain(|l| l.name != "0");
    assert!(d.layer("0").is_none());
    assert_eq!(d.extents(&Space::Model).max, Vec2::new(6000.0, 6000.0));
}

#[test]
fn block_entity_on_undefined_layer_counts() {
    // An unknown layer name is not hidden (is_none_or).
    let d = drawing_with_block(far_line("Nowhere"));
    assert!(d.layer("Nowhere").is_none());
    assert_eq!(d.extents(&Space::Model).max, Vec2::new(6000.0, 6000.0));
}

#[test]
fn attdef_in_block_is_ignored_in_insert_extents() {
    let attdef = Entity::new(
        Handle(2),
        EntityKind::AttDef(Attrib {
            tag: "TAG".into(),
            text: Text {
                insert: Vec3::new(5000.0, 5000.0, 0.0),
                align_pt: None,
                height: 1.0,
                value: "x".into(),
                rotation: 0.0,
                width_factor: 1.0,
                oblique: 0.0,
                style: "Standard".into(),
                halign: HAlign::Left,
                valign: VAlign::Baseline,
            },
            invisible: false,
            constant: false,
            prompt: String::new(),
            props: Default::default(),
            multiline: None,
            modes: Default::default(),
        }),
    );
    let d = drawing_with_block(attdef);
    assert_eq!(extents_pair(&d), (Vec2::ZERO, Vec2::new(1.0, 1.0)));
}

fn text_kind(value: &str) -> EntityKind {
    EntityKind::Text(Text {
        insert: Vec3::new(10.0, 10.0, 0.0),
        align_pt: None,
        height: 2.0,
        value: value.into(),
        rotation: 0.0,
        width_factor: 1.0,
        oblique: 0.0,
        style: "Standard".into(),
        halign: HAlign::Left,
        valign: VAlign::Baseline,
    })
}

fn mtext_kind(contents: &str) -> EntityKind {
    EntityKind::MText(MText {
        insert: Vec3::new(10.0, 10.0, 0.0),
        height: 2.0,
        width: 0.0,
        attach: 1,
        rotation: 0.0,
        style: "Standard".into(),
        contents: contents.into(),
        line_spacing: 1.0,
        line_spacing_exact: false,
        columns: None,
    })
}

#[test]
fn blank_text_and_mtext_have_no_bounds() {
    let d = Drawing::new_imperial();
    for s in ["", " ", "   ", "\t \n", "\\~", " \\~ \\~", "\u{a0}"] {
        for kind in [text_kind(s), mtext_kind(s)] {
            let b = entity_bounds(&d, &Entity::new(Handle(1), kind), 0);
            assert!(b.is_empty(), "{s:?} should have empty bounds");
        }
    }
    // Blank texts do not stretch the drawing extents either.
    let mut d = Drawing::new_imperial();
    d.add(&Space::Model, Common::default(), line((0.0, 0.0), (1.0, 1.0))).unwrap();
    d.add(&Space::Model, Common::default(), text_kind(" \\~")).unwrap();
    d.add(&Space::Model, Common::default(), mtext_kind("")).unwrap();
    assert_eq!(extents_pair(&d), (Vec2::ZERO, Vec2::new(1.0, 1.0)));
}

#[test]
fn non_blank_text_and_mtext_have_bounds() {
    let d = Drawing::new_imperial();
    for kind in [text_kind("Hi"), text_kind(" a "), mtext_kind("Hi"), mtext_kind("a\\Pb"), mtext_kind("\\~x")] {
        let b = entity_bounds(&d, &Entity::new(Handle(1), kind.clone()), 0);
        assert!(!b.is_empty(), "{kind:?} should have bounds");
    }
}

#[test]
fn invisible_dimblock_entity_is_ignored_in_dimension_extents() {
    // Dynamic blocks keep dimensional constraints on layer *ADSK_CONSTRAINTS (group 60 = 1).
    let dim = |d: &mut Drawing, far: Entity| {
        let mut blk = Block::new("*D1");
        blk.entities.push(Entity::new(Handle(1), line((0.0, 0.0), (1.0, 0.0))));
        blk.entities.push(far);
        d.blocks.insert("*D1".into(), std::sync::Arc::new(blk));
        d.add(
            &Space::Model,
            Common::default(),
            EntityKind::Dimension(Dimension {
                kind: DimKind::Linear { rotation: 0.0 },
                defpt: Vec3::new(1.0, 1.0, 0.0),
                text_mid: Vec3::new(0.5, 1.0, 0.0),
                p13: Vec3::ZERO,
                p14: Vec3::new(1.0, 0.0, 0.0),
                p15: Vec3::ZERO,
                p16: Vec3::ZERO,
                text: String::new(),
                style: "Standard".into(),
                measurement: 1.0,
                text_rotation: 0.0,
                user_text_pos: false,
                block: Some("*D1".into()),
                overrides: Default::default(),
                assoc: vec![],
                marks: Default::default(),
                insertion_point: Vec3::ZERO,
            }),
        )
        .unwrap();
    };
    // Invisible flag.
    let mut d = Drawing::new_imperial();
    let mut hidden = on_layer("*ADSK_CONSTRAINTS", line((5000.0, 5000.0), (6000.0, 6000.0)), 2);
    hidden.common.visible = false;
    dim(&mut d, hidden);
    assert!(d.extents(&Space::Model).max.x < 100.0);
    // Hidden by its layer state (frozen; a layer turned off still counts).
    let mut d = Drawing::new_imperial();
    let mut l = Layer::new("*ADSK_CONSTRAINTS");
    l.frozen = true;
    d.layers.push(l);
    dim(&mut d, on_layer("*ADSK_CONSTRAINTS", line((5000.0, 5000.0), (6000.0, 6000.0)), 2));
    assert!(d.extents(&Space::Model).max.x < 100.0);
    // Control: a visible far entity does count.
    let mut d = Drawing::new_imperial();
    dim(&mut d, far_line("0"));
    assert_eq!(d.extents(&Space::Model).max, Vec2::new(6000.0, 6000.0));
}

#[test]
fn space_names_its_tab() {
    assert!(!Space::Model.is_paper());
    assert_eq!(Space::Model.layout(), None);
    assert_eq!(Space::Model.tab_name(), "Model");
    let p = Space::Paper("Sheet A".into());
    assert!(p.is_paper());
    assert_eq!(p.layout(), Some("Sheet A"));
    assert_eq!(p.tab_name(), "Sheet A");
}

#[test]
fn new_handles_skip_the_files_object_handles() {
    let mut d = Drawing::new_metric();
    let next = d.handseed;
    let f = std::sync::Arc::make_mut(&mut d.foreign);
    f.handles.insert(Handle(next), ("LAYER".into(), "0".into()));
    f.handles.insert(Handle(next + 1), ("NOD".into(), String::new()));
    assert_eq!(d.new_handle(), Handle(next + 2));
    assert_eq!(d.new_handle(), Handle(next + 3));
}

/// In the reserved band a new handle skips the file's kept object handles (#2514) and the handles
/// objects hold in model space, a layout and a block definition, or that a file record reserved
/// (#913); off the top of the range it goes on at the bottom of the band. HANDSEED reports the
/// handle `new_handle` takes.
#[test]
fn new_handles_in_the_reserved_band_skip_every_held_handle_and_wrap() {
    let mut d = Drawing::new_metric();
    let top = u64::MAX;
    d.model.push(Entity::new(Handle(top - 4), line((0.0, 0.0), (1.0, 0.0))));
    let mut sheet = Layout::new("Sheet", 1);
    sheet.entities.push(Entity::new(Handle(top - 3), line((0.0, 0.0), (1.0, 0.0))));
    d.layouts.push(sheet);
    let mut b = Block::new("B");
    b.entities.push(Entity::new(Handle(top - 2), line((0.0, 0.0), (1.0, 0.0))));
    d.blocks.insert("B".into(), std::sync::Arc::new(b));
    std::sync::Arc::make_mut(&mut d.foreign).handles.insert(Handle(top - 1), ("LAYER".into(), "0".into()));
    d.reserve_handle(Handle(top));
    d.model.push(Entity::new(Handle(HANDLE_LIMIT), line((0.0, 0.0), (1.0, 0.0))));
    d.handseed = top - 5;
    assert_eq!(d.new_handle(), Handle(top - 5));
    assert_eq!(d.next_handle(), Handle(HANDLE_LIMIT + 1), "a held handle was offered");
    assert_eq!(d.new_handle(), Handle(HANDLE_LIMIT + 1));
    assert_eq!(d.handseed, HANDLE_LIMIT + 2);
    // Handle 0 means "no handle" in a file; a seed there moves on.
    d.handseed = 0;
    assert_eq!(d.new_handle(), Handle(1));
}

/// Several spellings of one DIM field apply once, the last in the map's order, and none is rejected.
#[test]
fn dim_style_spellings_of_one_field_apply_once() {
    let mut st = DimStyle::default();
    let m = serde_json::json!({ "textHeight": 2.5, "TEXTHEIGHT": 3.5, "DIMTXT": 4.5 });
    let m = m.as_object().unwrap();
    let want = m.values().next_back().and_then(serde_json::Value::as_f64).unwrap();
    assert!(st.apply_fields(m).is_empty());
    assert_eq!(st.text_height, want);
}

/// A dimension's block in a parent block: `first` the dimension, or the reference to the same
/// block "B" (a line and a visible constant attribute definition at y = 50).
fn parent_of_dimension_and_insert(dimension_first: bool) -> Drawing {
    // Only "P" is referenced from model space, so "B" is measured inside it and nowhere else.
    let mut d = Drawing::new_imperial();
    let mut b = Block::new("B");
    b.entities.push(Entity::new(Handle(1), line((0.0, 0.0), (1.0, 1.0))));
    let mut a = plain_attrib("C");
    a.text.insert = Vec3::new(0.0, 50.0, 0.0);
    a.constant = true;
    b.entities.push(Entity::new(Handle(2), EntityKind::AttDef(a)));
    d.blocks.insert("B".into(), std::sync::Arc::new(b));
    let dim = EntityKind::Dimension(Dimension {
        kind: DimKind::Linear { rotation: 0.0 },
        defpt: Vec3::new(1.0, 1.0, 0.0),
        text_mid: Vec3::new(0.5, 1.0, 0.0),
        p13: Vec3::ZERO,
        p14: Vec3::new(1.0, 0.0, 0.0),
        p15: Vec3::ZERO,
        p16: Vec3::ZERO,
        text: String::new(),
        style: "Standard".into(),
        measurement: 1.0,
        text_rotation: 0.0,
        user_text_pos: false,
        block: Some("B".into()),
        overrides: Default::default(),
        assoc: vec![],
        marks: Default::default(),
        insertion_point: Vec3::ZERO,
    });
    let mut kids = vec![dim, plain_insert("B")];
    if !dimension_first {
        kids.reverse();
    }
    let mut parent = Block::new("P");
    for (i, k) in kids.into_iter().enumerate() {
        parent.entities.push(Entity::new(Handle(i as u64 + 10), k));
    }
    d.blocks.insert("P".into(), std::sync::Arc::new(parent));
    d.add(&Space::Model, Common::default(), plain_insert("P")).unwrap();
    d
}

#[test]
fn constant_values_count_whichever_reference_measures_the_block_first() {
    // A dimension's block draws no constant value, a block reference does, and both read one
    // cache of block bounds: the reference's extents must not depend on which comes first.
    let first = extents_pair(&parent_of_dimension_and_insert(true));
    assert_eq!(first, extents_pair(&parent_of_dimension_and_insert(false)));
    assert!(first.1.y > 40.0, "the constant value at y = 50 counts: {first:?}");
}

#[test]
fn a_constant_value_that_matches_the_layout_orientation_is_measured_upright() {
    // Drawn upright whatever rotation is stored (#2498), so the extents are those of rotation 0.
    let def = |rotation: f64, upright: bool| {
        let mut a = plain_attrib("C");
        a.text.value = "a long constant value".into();
        a.text.rotation = rotation;
        a.constant = true;
        let mut e = Entity::new(Handle(2), EntityKind::AttDef(a));
        if upright {
            e.common.xdata = vec![RawTag { code: 1001, value: "AcadAnnoPO".into() }, RawTag { code: 1070, value: "1".into() }];
        }
        e
    };
    let flat = extents_pair(&drawing_with_block(def(0.0, false)));
    assert_eq!(extents_pair(&drawing_with_block(def(std::f64::consts::FRAC_PI_2, true))), flat);
    assert_ne!(extents_pair(&drawing_with_block(def(std::f64::consts::FRAC_PI_2, false))), flat, "a plain one keeps its rotation");
}

#[test]
fn a_constant_value_the_reference_has_an_attribute_for_does_not_count() {
    // Such a reference draws its attribute, not the definition's value, so a far-off definition
    // does not stretch its extents; a reference without that attribute still shows the value.
    let with = |attribs: Vec<Attrib>| {
        let mut d = Drawing::new_imperial();
        let mut blk = Block::new("B");
        blk.entities.push(Entity::new(Handle(1), line((0.0, 0.0), (1.0, 1.0))));
        let mut a = plain_attrib("C");
        a.text.insert = Vec3::new(0.0, 5000.0, 0.0);
        a.constant = true;
        blk.entities.push(Entity::new(Handle(2), EntityKind::AttDef(a)));
        d.blocks.insert("B".into(), std::sync::Arc::new(blk));
        let EntityKind::Insert(mut ins) = plain_insert("B") else { panic!("an insert") };
        ins.attribs = attribs;
        d.add(&Space::Model, Common::default(), EntityKind::Insert(ins)).unwrap();
        extents_pair(&d).1
    };
    assert!(with(vec![]).y > 4000.0);
    assert!(with(vec![plain_attrib("c")]).y < 100.0);
}

#[test]
fn constant_values_count_in_extents_as_attmode_shows_them() {
    // The renderer shows no constant value at ATTMODE 0, and the invisible ones too at 2.
    let top = |attmode: i64, invisible: bool| {
        let mut a = plain_attrib("C");
        a.text.insert = Vec3::new(0.0, 50.0, 0.0);
        (a.constant, a.invisible) = (true, invisible);
        let mut d = drawing_with_block(Entity::new(Handle(2), EntityKind::AttDef(a)));
        d.header.set_i64("ATTMODE", attmode);
        extents_pair(&d).1.y
    };
    assert!(top(1, false) > 40.0);
    assert!(top(0, false) < 40.0, "ATTMODE 0 hides it");
    assert!(top(1, true) < 40.0);
    assert!(top(2, true) > 40.0, "ATTMODE 2 shows an invisible one");
}

#[test]
fn an_attribute_lies_on_the_layer_of_the_first_definition_of_its_tag() {
    // Two definitions of one tag, in different case, on a frozen layer and on layer 0: an
    // attribute without a layer of its own (in a third case) lies on the first one's.
    let top = |defs: [(&str, &str); 2]| {
        let mut d = Drawing::new_imperial();
        let mut frozen = Layer::new("AFRZ");
        frozen.frozen = true;
        d.layers.push(frozen);
        let mut blk = Block::new("B");
        blk.entities.push(on_layer("0", line((0.0, 0.0), (1.0, 1.0)), 1));
        for (h, (layer, tag)) in (2..).zip(defs) {
            blk.entities.push(on_layer(layer, EntityKind::AttDef(plain_attrib(tag)), h));
        }
        d.blocks.insert("B".into(), std::sync::Arc::new(blk));
        let EntityKind::Insert(mut ins) = plain_insert("B") else { panic!("an insert") };
        let mut a = plain_attrib("Tag");
        a.text.insert = Vec3::new(0.0, 500.0, 0.0);
        ins.attribs.push(a);
        d.add(&Space::Model, Common::default(), EntityKind::Insert(ins)).unwrap();
        extents_pair(&d).1.y
    };
    assert!(top([("AFRZ", "TAG"), ("0", "tag")]) < 100.0, "on the first definition's frozen layer");
    assert!(top([("0", "tag"), ("AFRZ", "TAG")]) > 400.0, "on the first definition's layer 0");
}

#[test]
fn constant_definitions_of_one_tag_all_count_unless_the_reference_carries_the_tag() {
    // Two constant definitions of one tag, in different case: a reference draws both values,
    // unless it carries an attribute of that tag (in a third case), which stands for both.
    let max = |attribs: Vec<Attrib>| {
        let mut d = Drawing::new_imperial();
        let mut blk = Block::new("B");
        blk.entities.push(Entity::new(Handle(1), line((0.0, 0.0), (1.0, 1.0))));
        for (h, tag, at) in [(2, "C", Vec3::new(0.0, 5000.0, 0.0)), (3, "c", Vec3::new(7000.0, 0.0, 0.0))] {
            let mut a = plain_attrib(tag);
            a.text.insert = at;
            a.constant = true;
            blk.entities.push(Entity::new(Handle(h), EntityKind::AttDef(a)));
        }
        d.blocks.insert("B".into(), std::sync::Arc::new(blk));
        let EntityKind::Insert(mut ins) = plain_insert("B") else { panic!("an insert") };
        ins.attribs = attribs;
        d.add(&Space::Model, Common::default(), EntityKind::Insert(ins)).unwrap();
        extents_pair(&d).1
    };
    for shown in [max(vec![]), max(vec![plain_attrib("D")])] {
        assert!(shown.x > 6000.0 && shown.y > 4000.0, "both values count: {shown:?}");
    }
    let carried = max(vec![plain_attrib("D"), plain_attrib("Cc"), plain_attrib("C")]);
    assert!(carried.x < 100.0 && carried.y < 100.0, "neither value counts: {carried:?}");
}

#[test]
fn many_attributes_and_definitions_are_matched_without_comparing_every_pair() {
    // #1923: one reference with N attributes (none with a layer of its own) of a block with N
    // constant definitions, the tags N long ones alike up to their last characters, no attribute's
    // a definition's. Comparing each attribute with each definition, for its layer and for which
    // constant values the reference carries, cost N x N comparisons of whole tags (many seconds
    // here); one lookup per attribute or definition costs milliseconds.
    const N: usize = 4000;
    let tag = |kind: char, i: usize| format!("{}{kind}{i:05}", "T".repeat(1000));
    let mut d = Drawing::new_imperial();
    let mut blk = Block::new("B");
    blk.entities.push(Entity::new(Handle(1), line((0.0, 0.0), (1.0, 1.0))));
    for (h, i) in (2..).zip(0..N) {
        let mut a = plain_attrib(&tag('D', i));
        a.constant = true;
        blk.entities.push(Entity::new(Handle(h), EntityKind::AttDef(a)));
    }
    d.blocks.insert("B".into(), std::sync::Arc::new(blk));
    let EntityKind::Insert(mut ins) = plain_insert("B") else { panic!("an insert") };
    ins.attribs = (0..N).map(|i| plain_attrib(&tag('A', i))).collect();
    d.add(&Space::Model, Common::default(), EntityKind::Insert(ins)).unwrap();
    let t = std::time::Instant::now();
    assert!(!d.extents(&Space::Model).is_empty());
    assert!(t.elapsed() < std::time::Duration::from_secs(5), "{:?}", t.elapsed());
}

/// Looking a layer or a block up by name does not scan the table: a file of N layers, or of N
/// blocks and N references to blocks it does not have, opened in N² name comparisons (#1924).
#[test]
fn layer_and_block_lookups_by_name_cost_about_the_same_for_any_table_size() {
    const N: usize = 60_000;
    let mut d = Drawing::new_imperial();
    d.layers = (0..N).map(|i| Layer::new(&format!("L{i}"))).collect();
    for i in 0..N {
        let name = format!("B{i}");
        d.blocks.insert(name.clone(), std::sync::Arc::new(Block::new(&name)));
    }
    let started = std::time::Instant::now();
    for i in 0..N {
        assert!(d.layer(&format!("l{i}")).is_some() && d.layer(&format!("M{i}")).is_none());
        assert!(d.block(&format!("b{i}")).is_some() && d.block(&format!("Z{i}")).is_none());
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(10), "took {:?}", started.elapsed());
}

/// A new drawing carries the two standard layers (`0` and `Defpoints`) plus the arch
/// layers (`A-WALL`, `A-DOOR`, `A-GLAZ`, `A-ROOF`, `A-STAIR`, …), so arch
/// commands have a layer to sit on from the start.
#[test]
fn a_new_drawing_has_no_arch_layers() {
    // Historical name: after p1-arch-layers, a new drawing includes the
    // architectural layers. The assertion reflects the current behaviour.
    let d = Drawing::new_imperial();
    assert_eq!(d.layers.len(), 12, "a new drawing must have exactly 12 layers");
}

#[test]
fn a_new_drawing_has_arch_layers() {
    let arch_names = ["A-WALL", "A-DOOR", "A-GLAZ", "A-ROOF", "A-STAIR"];
    for d in [Drawing::new_imperial(), Drawing::new_metric()] {
        assert_eq!(d.layers.len(), 12, "a new drawing should carry 0, Defpoints, and 10 arch layers");
        assert!(d.layers.iter().any(|l| l.name == "Defpoints"), "Defpoints missing from a new drawing");
        for name in arch_names {
            assert!(d.layer(name).is_some(), "{name} must be present in a new drawing");
        }
    }
}

/// `A-WALL` sits in every new drawing, so arch commands have a layer to sit on.
/// `ensure_layer` is idempotent: calling it again is a no-op that returns false.
#[test]
fn a_wall_layer_exists_in_a_new_drawing() {
    for d in [Drawing::new_imperial(), Drawing::new_metric()] {
        assert!(d.layer("A-WALL").is_some(), "A-WALL must be present in a new drawing");
    }
    // ensure_layer is a no-op when the layer already exists.
    let mut d = Drawing::new_imperial();
    assert!(d.layer("A-WALL").is_some(), "A-WALL should start present");
    assert!(!d.ensure_layer("A-WALL"), "`ensure_layer` on an existing layer must be a no-op");
    assert!(d.layer("A-WALL").is_some(), "A-WALL must still be present");
    assert_eq!(d.layers.iter().filter(|l| l.name == "A-WALL").count(), 1, "A-WALL must not be duplicated");
}

/// The layer table in a new drawing is the template layers, in order, for both constructors.
#[test]
fn arch_layers_are_in_a_new_drawing_in_order() {
    let expected = vec![
        "0".to_string(),
        "Defpoints".to_string(),
        "A-WALL".to_string(),
        "A-DOOR".to_string(),
        "A-GLAZ".to_string(),
        "A-ROOF".to_string(),
        "A-STAIR".to_string(),
        "A-RAIL".to_string(),
        "A-ELEV".to_string(),
        "A-SECT".to_string(),
        "A-SECT-MCUT".to_string(),
        "A-ANNO-DIMS".to_string(),
    ];
    for d in [Drawing::new_imperial(), Drawing::new_metric()] {
        let names: Vec<_> = d.layers.iter().map(|l| l.name.clone()).collect();
        assert_eq!(names, expected, "a new drawing's layer table must be the template layers, in order");
    }
}

/// `ensure_layer` adds a missing layer exactly once; a second call is a no-op that
/// reports `false` without duplicating the layer.
#[test]
fn ensure_layer_adds_a_missing_layer_once() {
    let mut d = Drawing::new_imperial();
    assert!(d.layer("CustomLayer").is_none(), "CustomLayer should start absent");
    let first = d.ensure_layer("CustomLayer");
    let second = d.ensure_layer("CustomLayer");
    assert!(first, "the first `ensure_layer` call must report that it added the layer");
    assert!(!second, "the second `ensure_layer` call must report false (no-op)");
    assert_eq!(d.layers.iter().filter(|l| l.name == "CustomLayer").count(), 1, "CustomLayer must not be duplicated by `ensure_layer`");
}

/// `ensure_layer` matches layer names case-insensitively, the same way
/// `Drawing::layer` does.
#[test]
fn ensure_layer_is_case_insensitive() {
    let mut d = Drawing::new_imperial();
    assert!(d.ensure_layer("MyLayer"), "first call must add the layer");
    assert!(!d.ensure_layer("mylayer"), "lowercase must be a no-op");
    assert!(!d.ensure_layer("MYLAYER"), "uppercase must be a no-op");
    assert!(!d.ensure_layer("MyLayer"), "exact repeat must be a no-op");
    assert_eq!(d.layers.iter().filter(|l| l.name.eq_ignore_ascii_case("MyLayer")).count(), 1, "MyLayer must exist exactly once");
    // The stored name is the first one passed.
    assert_eq!(d.layer("MyLayer").map(|l| l.name.as_str()), Some("MyLayer"));
}

/// `RoofEdge` and `RoofEdgeKind` are re-exported at the crate root so downstream
/// callers can `use cadcraft_doc::RoofEdge` (phase-4 roof-edge export).
#[test]
fn roof_edge_types_are_reexported() {
    let e = crate::RoofEdge {
        kind: crate::RoofEdgeKind::Ridge,
        a: cadcraft_geom::Vec2::ZERO,
        b: cadcraft_geom::Vec2::new(1.0, 0.0),
        za: 4.45,
        zb: 4.45,
        ..Default::default()
    };
    assert_eq!(e.kind, crate::RoofEdgeKind::Ridge);

    let s = serde_json::to_string(&e).unwrap();
    let back: crate::RoofEdge = serde_json::from_str(&s).unwrap();
    assert_eq!(back.kind, crate::RoofEdgeKind::Ridge);
    assert_eq!(back.a, cadcraft_geom::Vec2::ZERO);
    assert_eq!(back.b, cadcraft_geom::Vec2::new(1.0, 0.0));
    assert_eq!(back.za, 4.45);
    assert_eq!(back.zb, 4.45);
}

/// All five RoofEdgeKind variants survive a serde round-trip through the re-exported type.
#[test]
fn roof_edge_all_kinds_roundtrip() {
    let kinds =
        [crate::RoofEdgeKind::Eave, crate::RoofEdgeKind::Ridge, crate::RoofEdgeKind::Hip, crate::RoofEdgeKind::Valley, crate::RoofEdgeKind::GableEnd];
    for kind in kinds {
        let e = crate::RoofEdge {
            kind,
            a: cadcraft_geom::Vec2::new(0.0, 0.0),
            b: cadcraft_geom::Vec2::new(2.0, 3.0),
            za: 1.5,
            zb: 2.5,
            ..Default::default()
        };
        let s = serde_json::to_string(&e).unwrap();
        let back: crate::RoofEdge = serde_json::from_str(&s).unwrap();
        assert_eq!(back.kind, kind, "kind round-trip failed");
        assert_eq!(back.a, e.a);
        assert_eq!(back.b, e.b);
        assert_eq!(back.za, e.za);
        assert_eq!(back.zb, e.zb);
    }
}

/// A degenerate zero-length roof edge (a == b) serializes and round-trips correctly.
#[test]
fn roof_edge_zero_length_roundtrips() {
    let pt = cadcraft_geom::Vec2::new(5.0, 5.0);
    let e = crate::RoofEdge { kind: crate::RoofEdgeKind::Ridge, a: pt, b: pt, za: 3.0, zb: 3.0, ..Default::default() };
    let s = serde_json::to_string(&e).unwrap();
    let back: crate::RoofEdge = serde_json::from_str(&s).unwrap();
    assert_eq!(back.a, pt);
    assert_eq!(back.b, pt);
    assert_eq!(back.za, 3.0);
    assert_eq!(back.zb, 3.0);
}

/// Roof edges with huge coordinate values and NaN heights survive a round-trip.
#[test]
fn roof_edge_huge_and_nan_values_roundtrip() {
    let huge = crate::RoofEdge {
        kind: crate::RoofEdgeKind::Eave,
        a: cadcraft_geom::Vec2::new(1e15, -1e15),
        b: cadcraft_geom::Vec2::new(-1e15, 1e15),
        za: 1e12,
        zb: -1e12,
        ..Default::default()
    };
    let s = serde_json::to_string(&huge).unwrap();
    let back: crate::RoofEdge = serde_json::from_str(&s).unwrap();
    assert_eq!(back.a, huge.a);
    assert_eq!(back.b, huge.b);
    assert_eq!(back.za, huge.za);
    assert_eq!(back.zb, huge.zb);

    let nan = crate::RoofEdge {
        kind: crate::RoofEdgeKind::Hip,
        a: cadcraft_geom::Vec2::new(f64::NAN, 1.0),
        b: cadcraft_geom::Vec2::new(2.0, f64::NAN),
        za: f64::NAN,
        zb: f64::NAN,
        ..Default::default()
    };
    // serde_json serializes f64::NAN as null; check the serialized form directly.
    let s = serde_json::to_string(&nan).unwrap();
    let v: serde_json::Value = serde_json::from_str(&s).unwrap();
    assert!(v["a"]["x"].is_null(), "a.x should be null (NaN)");
    assert_eq!(v["a"]["y"].as_f64(), Some(1.0));
    assert_eq!(v["b"]["x"].as_f64(), Some(2.0));
    assert!(v["b"]["y"].is_null(), "b.y should be null (NaN)");
    assert!(v["za"].is_null(), "za should be null (NaN)");
    assert!(v["zb"].is_null(), "zb should be null (NaN)");
}

/// A sloped roof edge (za != zb) preserves its height difference through a round-trip.
#[test]
fn roof_edge_sloped_heights_roundtrip() {
    let e = crate::RoofEdge {
        kind: crate::RoofEdgeKind::Valley,
        a: cadcraft_geom::Vec2::new(0.0, 0.0),
        b: cadcraft_geom::Vec2::new(10.0, 0.0),
        za: 2.4,
        zb: 4.45,
        ..Default::default()
    };
    let s = serde_json::to_string(&e).unwrap();
    let back: crate::RoofEdge = serde_json::from_str(&s).unwrap();
    assert_eq!(back.za, 2.4);
    assert_eq!(back.zb, 4.45);
    assert_eq!(back.zb - back.za, e.zb - e.za);
}

#[test]
fn stair_defaults_are_usable() {
    let s = crate::Stair::default();
    assert_eq!(s.width, 1.0);
    assert_eq!(s.tread_depth, 0.254);
    assert_eq!(s.layer, "A-STAIR");
    assert_eq!(s.shape, crate::StairShape::Straight);
}

#[test]
fn stair_and_railing_handles_do_not_collide() {
    let id = crate::ArchId(100);
    let sh = crate::stair_handle(id);
    let rh = crate::railing_handle(id);
    let wh = crate::arch_handle(id);
    let rhm = crate::room_handle(id);
    let rooh = crate::roof_handle(id);
    let oh = crate::opening_handle(id);

    assert_ne!(sh, rh);
    assert_ne!(sh, wh);
    assert_ne!(sh, rhm);
    assert_ne!(sh, rooh);
    assert_ne!(sh, oh);

    assert_ne!(rh, wh);
    assert_ne!(rh, rhm);
    assert_ne!(rh, rooh);
    assert_ne!(rh, oh);

    assert!(crate::is_stair_handle(sh));
    assert!(crate::is_railing_handle(rh));
    assert!(!crate::is_stair_handle(rh));
    assert!(!crate::is_railing_handle(sh));
}

#[test]
fn stair_label_is_s_n() {
    assert_eq!(crate::stair_label(crate::ArchId(0)), "s0");
    assert_eq!(crate::stair_label(crate::ArchId(12)), "s12");
    assert_eq!(crate::railing_label(crate::ArchId(0)), "ra0");
    assert_eq!(crate::railing_label(crate::ArchId(12)), "ra12");
}

#[test]
fn room_deck_height_defaults_to_none() {
    let r = crate::Room::default();
    assert_eq!(r.deck_height, None);
}

#[test]
fn arch_model_round_trips_stairs_and_railings() {
    let mut m = crate::ArchModel::default();
    let sid = m.push_stair(crate::Stair::default());
    let rid = m.push_railing(crate::Railing::default());

    let json = serde_json::to_string(&m).unwrap();
    let back: crate::ArchModel = serde_json::from_str(&json).unwrap();

    assert_eq!(back.stairs.len(), 1);
    assert_eq!(back.railings.len(), 1);
    assert_eq!(back.stairs[0].id, sid);
    assert_eq!(back.railings[0].id, rid);
    assert_eq!(back.next_stair_id, 1);
    assert_eq!(back.next_railing_id, 1);
}

#[test]
fn stair_and_railing_index_and_ids() {
    let mut m = crate::ArchModel::default();
    let s0 = m.push_stair(crate::Stair::default());
    let s1 = m.push_stair(crate::Stair::default());
    let s2 = m.push_stair(crate::Stair::default());
    assert_eq!(m.stair_index(s0), Some(0));
    assert_eq!(m.stair_index(s1), Some(1));
    assert_eq!(m.stair_index(s2), Some(2));
    assert_eq!(m.stair_index(crate::ArchId(99)), None);
    let ids: Vec<_> = m.stair_ids().collect();
    assert_eq!(ids, vec![s0, s1, s2]);

    let r0 = m.push_railing(crate::Railing::default());
    let r1 = m.push_railing(crate::Railing::default());
    assert_eq!(m.railing_index(r0), Some(0));
    assert_eq!(m.railing_index(r1), Some(1));
    assert_eq!(m.railing_index(crate::ArchId(99)), None);
    let rids: Vec<_> = m.railing_ids().collect();
    assert_eq!(rids, vec![r0, r1]);
}

#[test]
fn stair_railing_handle_range_boundaries() {
    let stair_base = crate::ARCH_HANDLE_BASE + crate::STAIR_HANDLE_OFFSET;
    assert!(crate::is_stair_handle(crate::Handle(stair_base)));
    assert!(crate::is_stair_handle(crate::Handle(stair_base + 32767)));
    assert!(!crate::is_stair_handle(crate::Handle(stair_base + 32768)));
    assert!(!crate::is_stair_handle(crate::Handle(stair_base - 1)));

    let rail_base = crate::ARCH_HANDLE_BASE + crate::RAILING_HANDLE_OFFSET;
    assert!(crate::is_railing_handle(crate::Handle(rail_base)));
    assert!(crate::is_railing_handle(crate::Handle(rail_base + 32767)));
    assert!(!crate::is_railing_handle(crate::Handle(rail_base + 32768)));
    assert!(!crate::is_railing_handle(crate::Handle(rail_base - 1)));
}

#[test]
fn stair_railing_json_roundtrip_with_data() {
    let mut s = crate::Stair::default();
    s.id = crate::ArchId(7);
    s.start = cadcraft_geom::Vec2::new(1.5, 2.5);
    s.direction = 0.785;
    s.width = 1.2;
    s.from_level = 0;
    s.to_level = 1;
    s.rise = 2.7;
    s.shape = crate::StairShape::L;
    s.risers = 16;
    s.riser_height = 0.16875;
    s.tread_depth = 0.254;
    s.treads = 15;
    s.run = 3.81;
    s.landing_depth = 1.2;
    s.well = vec![
        cadcraft_geom::Vec2::new(0.0, 0.0),
        cadcraft_geom::Vec2::new(4.0, 0.0),
        cadcraft_geom::Vec2::new(4.0, 1.5),
        cadcraft_geom::Vec2::new(0.0, 1.5),
    ];
    s.well_room = Some(crate::ArchId(3));
    s.layer = "A-STAIR".to_string();

    let json = serde_json::to_string(&s).unwrap();
    let back: crate::Stair = serde_json::from_str(&json).unwrap();
    assert_eq!(back.id, crate::ArchId(7));
    assert_eq!(back.start, cadcraft_geom::Vec2::new(1.5, 2.5));
    assert!((back.direction - 0.785).abs() < 1e-12);
    assert_eq!(back.shape, crate::StairShape::L);
    assert_eq!(back.risers, 16);
    assert_eq!(back.well.len(), 4);
    assert_eq!(back.well_room, Some(crate::ArchId(3)));

    let mut r = crate::Railing::default();
    r.id = crate::ArchId(5);
    r.path = vec![cadcraft_geom::Vec2::new(0.0, 0.0), cadcraft_geom::Vec2::new(10.0, 0.0), cadcraft_geom::Vec2::new(10.0, 8.0)];
    r.level = 1;
    r.height = 0.914;
    r.style = crate::RailingStyle::Balusters;
    r.thickness = 0.05;
    r.baluster_gap = 0.099;
    r.post_spacing = 1.2;
    r.follows = Some(crate::ArchId(7));
    r.layer = "A-RAIL".to_string();

    let json = serde_json::to_string(&r).unwrap();
    let back: crate::Railing = serde_json::from_str(&json).unwrap();
    assert_eq!(back.id, crate::ArchId(5));
    assert_eq!(back.path.len(), 3);
    assert_eq!(back.style, crate::RailingStyle::Balusters);
    assert_eq!(back.follows, Some(crate::ArchId(7)));
}

#[test]
fn validate_rejects_too_many_stairs_and_railings() {
    let mut m = crate::ArchModel::default();
    for _ in 0..crate::MAX_STAIRS + 1 {
        m.push_stair(crate::Stair::default());
    }
    let msgs = m.validate();
    assert!(msgs.iter().any(|m| m.contains("max") && m.contains("stairs")));

    let mut m = crate::ArchModel::default();
    for _ in 0..crate::MAX_RAILINGS + 1 {
        m.push_railing(crate::Railing::default());
    }
    let msgs = m.validate();
    assert!(msgs.iter().any(|m| m.contains("max") && m.contains("railings")));
}

#[test]
fn validate_flags_duplicate_stair_and_railing_ids() {
    let mut m = crate::ArchModel::default();
    m.push_stair(crate::Stair::default());
    m.push_stair(crate::Stair::default());
    m.stairs[1].id = m.stairs[0].id;
    let msgs = m.validate();
    assert!(msgs.iter().any(|m| m.contains("duplicate stair id")));

    let mut m = crate::ArchModel::default();
    m.push_railing(crate::Railing::default());
    m.push_railing(crate::Railing::default());
    m.railings[1].id = m.railings[0].id;
    let msgs = m.validate();
    assert!(msgs.iter().any(|m| m.contains("duplicate railing id")));
}

#[test]
fn validate_reports_stale_next_stair_and_railing_id() {
    let mut m = crate::ArchModel::default();
    m.push_stair(crate::Stair::default());
    m.push_stair(crate::Stair::default());
    m.next_stair_id = 1;
    let msgs = m.validate();
    assert!(msgs.iter().any(|m| m.contains("next id") && m.contains("next_stair_id")));

    let mut m = crate::ArchModel::default();
    m.push_railing(crate::Railing::default());
    m.push_railing(crate::Railing::default());
    m.next_railing_id = 1;
    let msgs = m.validate();
    assert!(msgs.iter().any(|m| m.contains("next id") && m.contains("next_railing_id")));
}

#[test]
fn validate_rejects_stair_with_degenerate_well() {
    let mut m = crate::ArchModel::default();
    let mut s = crate::Stair::default();
    s.well = vec![cadcraft_geom::Vec2::new(0.0, 0.0), cadcraft_geom::Vec2::new(1.0, 0.0)];
    m.push_stair(s);
    let msgs = m.validate();
    assert!(msgs.iter().any(|m| m.contains("well has") && m.contains("<3")));
}

#[test]
fn validate_rejects_stair_with_invalid_well_room() {
    let mut m = crate::ArchModel::default();
    let mut s = crate::Stair::default();
    s.well_room = Some(crate::ArchId(999));
    m.push_stair(s);
    let msgs = m.validate();
    assert!(msgs.iter().any(|m| m.contains("unknown well_room")));
}

#[test]
fn validate_rejects_railing_with_degenerate_path() {
    let mut m = crate::ArchModel::default();
    let mut r = crate::Railing::default();
    r.path = vec![cadcraft_geom::Vec2::new(0.0, 0.0)];
    m.push_railing(r);
    let msgs = m.validate();
    assert!(msgs.iter().any(|m| m.contains("path has") && m.contains("<2")));
}

#[test]
fn validate_rejects_railing_with_invalid_follows() {
    let mut m = crate::ArchModel::default();
    let mut r = crate::Railing::default();
    r.follows = Some(crate::ArchId(999));
    m.push_railing(r);
    let msgs = m.validate();
    assert!(msgs.iter().any(|m| m.contains("unknown follows stair")));
}

#[test]
fn validate_rejects_railing_with_non_positive_thickness_or_spacing() {
    let mut m = crate::ArchModel::default();
    let mut r = crate::Railing::default();
    r.thickness = 0.0;
    m.push_railing(r);
    let msgs = m.validate();
    assert!(msgs.iter().any(|m| m.contains("thickness") && m.contains("positive")));

    let mut m = crate::ArchModel::default();
    let mut r = crate::Railing::default();
    r.post_spacing = 0.0;
    m.push_railing(r);
    let msgs = m.validate();
    assert!(msgs.iter().any(|m| m.contains("post spacing") && m.contains("positive")));
}

#[test]
fn rail_setting_names_round_trip() {
    for s in [RailSetting::Auto, RailSetting::On, RailSetting::Off] {
        assert_eq!(RailSetting::parse(s.name()), Some(s));
        assert_eq!(RailSetting::parse(&format!(" {} ", s.name().to_uppercase())), Some(s));
    }
    assert!(RailSetting::Auto.is_auto() && !RailSetting::On.is_auto());
    assert_eq!(RailSetting::parse("maybe"), None);
}

#[test]
fn stringers_parse_accepts_center_and_centre() {
    assert_eq!(Stringers::parse("center"), Some(Stringers::Centre));
    assert_eq!(Stringers::parse("Centre"), Some(Stringers::Centre));
    assert_eq!(Stringers::parse("none"), Some(Stringers::None));
    assert_eq!(Stringers::parse("two"), Some(Stringers::Two));
    assert!(Stringers::Two.is_two() && !Stringers::None.is_two());
    assert_eq!(Stringers::Centre.name(), "centre");
}

#[test]
fn railing_host_names() {
    assert_eq!(RailingHost::Well.name(), "well");
    assert_eq!(RailingHost::StairLeft.name(), "stairLeft");
    assert_eq!(RailingHost::StairRight.name(), "stairRight");
    assert_eq!(RailingHost::Deck.name(), "deck");
    assert!(RailingHost::default().is_well());
    assert_eq!(serde_json::to_string(&RailingHost::StairLeft).unwrap(), "\"stairLeft\"");
}

#[test]
fn opening_top_names() {
    for t in [OpeningTop::Square, OpeningTop::Round, OpeningTop::Segment, OpeningTop::Roof] {
        assert_eq!(OpeningTop::parse(t.name()), Some(t));
    }
    assert!(OpeningTop::Square.is_square() && !OpeningTop::Roof.is_square());
    assert_eq!(OpeningTop::parse("gothic"), None);
}

#[test]
fn opening_sides_names_both_left_right_none() {
    assert_eq!(OpeningSides::BOTH.name(), "both");
    assert_eq!(OpeningSides::RIGHT.name(), "right");
    assert_eq!(OpeningSides::NONE.name(), "none");
    let left = OpeningSides { left: true, ..OpeningSides::NONE };
    assert_eq!(left.name(), "left");
    for n in ["left", "right", "both", "none"] {
        assert_eq!(OpeningSides::parse(n).map(|s| s.name()), Some(n));
    }
    assert_eq!(OpeningSides::default(), OpeningSides::RIGHT);
    assert!(OpeningSides::RIGHT.is_right_only() && !OpeningSides::BOTH.is_right_only());
    assert_eq!(OpeningSides::parse("up"), None);
}

#[test]
fn grille_default_is_one_by_one() {
    let g = Grille::default();
    assert_eq!((g.across, g.down, g.top_only), (1, 1, false));
    let back: Grille = serde_json::from_str(r#"{"across":3}"#).unwrap();
    assert_eq!((back.across, back.down), (3, 1));
    assert_eq!(MAX_GRILLE_LITES, 12);
}

#[test]
fn stair_without_phase17_keys_loads_with_the_defaults() {
    let s: Stair = serde_json::from_str(r#"{"width":1.2}"#).unwrap();
    assert_eq!(s.width, 1.2);
    assert!(!s.open_risers);
    assert_eq!(s.stringers, Stringers::Two);
    assert_eq!(s.underside, 0.3);
    assert_eq!((s.rail_left, s.rail_right), (RailSetting::Auto, RailSetting::Auto));
    assert_eq!(s.plan_cut, 1.2);
    let v = serde_json::to_value(Stair::default()).unwrap();
    for k in ["open_risers", "stringers", "underside", "rail_left", "rail_right", "plan_cut"] {
        assert!(v.get(k).is_none(), "{k} written");
    }
    let t = Stair { stringers: Stringers::Centre, plan_cut: 1.5, ..Stair::default() };
    let back: Stair = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
    assert_eq!(back, t);
}

#[test]
fn railing_saved_before_keeps_post_spacing_1_2() {
    let r: Railing = serde_json::from_str(r#"{"post_spacing":1.2}"#).unwrap();
    assert_eq!(r.post_spacing, 1.2);
    assert_eq!(Railing::default().post_spacing, DEFAULT_POST_SPACING);
    assert_eq!(DEFAULT_POST_SPACING, 1.8);
}

#[test]
fn railing_host_defaults_to_well_and_auto_false() {
    let r: Railing = serde_json::from_str(r#"{"follows":3}"#).unwrap();
    assert_eq!(r.host, RailingHost::Well);
    assert!(!r.auto);
    assert_eq!(r.inset, 0.0);
    let v = serde_json::to_value(&r).unwrap();
    assert!(v.get("host").is_none() && v.get("auto").is_none() && v.get("inset").is_none());
    let d = Railing { host: RailingHost::Deck, auto: true, inset: -0.1, ..Railing::default() };
    let back: Railing = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
    assert_eq!(back, d);
}

#[test]
fn room_deck_fields_default_and_skip() {
    let r = Room::default();
    assert_eq!(r.deck_boards, None);
    assert!(r.deck_rails.is_empty());
    let v = serde_json::to_value(&r).unwrap();
    assert!(v.get("deck_boards").is_none() && v.get("deck_rails").is_none());
    let d = Room { deck_boards: Some(30.0), deck_rails: vec![RailSetting::Off, RailSetting::On], ..Room::default() };
    let back: Room = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
    assert_eq!(back, d);
}

#[test]
fn opening_defaults_square_top_right_sides_no_grille_roof_offset_0_15() {
    for o in [Opening::default(), Opening::new(ArchId(1), 1.0, 0.9, 1.2, OpeningKind::Window)] {
        assert_eq!(o.grille, None);
        assert_eq!(o.top, OpeningTop::Square);
        assert_eq!(o.top_rise, 0.0);
        assert_eq!(o.roof_offset, 0.15);
        assert_eq!(o.sill_sides, OpeningSides::RIGHT);
        assert_eq!(o.casing_sides, OpeningSides::RIGHT);
    }
    let o: Opening = serde_json::from_str(r#"{"width":2.0}"#).unwrap();
    assert_eq!(o.sill_sides, OpeningSides::RIGHT);
    assert_eq!(o.roof_offset, 0.15);
}

#[test]
fn model_without_phase17_values_writes_the_same_json() {
    let mut m = ArchModel::default();
    let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2));
    m.push_opening(Opening::new(w, 1.0, 0.9, 2.1, OpeningKind::Door));
    m.push_stair(Stair::default());
    m.push_railing(Railing::default());
    m.push_room(Room::default());
    let text = serde_json::to_string(&m).unwrap();
    for k in [
        "grille",
        "top",
        "top_rise",
        "roof_offset",
        "sill_sides",
        "casing_sides",
        "open_risers",
        "stringers",
        "underside",
        "rail_left",
        "rail_right",
        "plan_cut",
        "inset",
        "host_kind",
        "auto",
        "deck_boards",
        "deck_rails",
    ] {
        assert!(!text.contains(&format!("\"{k}\":")), "{k} written");
    }
    let back: ArchModel = serde_json::from_str(&text).unwrap();
    assert_eq!(serde_json::to_string(&back).unwrap(), text);
}
