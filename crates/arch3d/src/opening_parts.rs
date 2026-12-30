//! The glass panes and leaf boxes of an opening, as plain numbers for inspection and probing.
//!
//! Both lists are written from the same numbers [`crate::openings::opening_meshes`] builds its
//! glass and leaf solids from, so a pane centre probes `glass` and a leaf box centre probes `leaf`.

use cadcraft_arch::projection::{MIN_CENTRE_PANEL, ProjectionSpec, outward_normal, projection_panels};
use cadcraft_doc::arch::{Opening, OpeningKind, OpeningTop, OpeningType};
use cadcraft_doc::{ArchModel, Wall};
use cadcraft_geom::Vec2;

use crate::openings::{has_glass, leaf_parts};
use crate::projecting::PANEL_FRAME;

/// One glass pane of an opening, in model coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    /// Centre of the pane, in the middle of its thickness.
    pub centre: [f64; 3],
    /// Unit normal of the pane (the host wall's left normal, `z` zero).
    pub normal: [f64; 3],
    /// Size along the wall.
    pub width: f64,
    /// Size up.
    pub height: f64,
}

/// One leaf slab of a door in its closed position, in model coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeafBox {
    /// Centre of the box.
    pub centre: [f64; 3],
    /// Unit normal through the leaf (the host wall's left normal, `z` zero).
    pub normal: [f64; 3],
    /// Size along the wall.
    pub width: f64,
    /// Size up.
    pub height: f64,
    /// Size through the leaf.
    pub thickness: f64,
}

/// The panes of `o`: one per sash pane for windows, one for a glazed door — the glass rectangle
/// [`crate::openings::flat_glass`] gives it, which is the upper half of the frame for a half-glazed
/// leaf — none otherwise, with a missing or degenerate host wall, or with a hostile offset,
/// width, height or sill — the same numbers [`leaf_boxes`] refuses.
pub fn panes(model: &ArchModel, o: &Opening) -> Vec<Pane> {
    if !has_glass(o)
        || !o.offset.is_finite()
        || !(o.width.is_finite() && o.width > 1e-9)
        || !(o.height.is_finite() && o.height > 1e-9)
        || !o.sill.is_finite()
    {
        return Vec::new();
    }
    let Some(wall) = model.walls.iter().find(|w| w.id == o.host) else { return Vec::new() };
    let wall = &*wall.straight_at(o.offset);
    let d = wall.end - wall.start;
    if !(d.len() > 1e-9) || !d.len().is_finite() {
        return Vec::new();
    }
    let dir = d.normalized();
    let normal = Vec2::new(-dir.y, dir.x);
    let (base, top) = crate::opening_span(model, wall, o).unwrap_or((0.0, wall.height));
    // A projecting window's glass is built outside the wall, one solid per panel (`crate::projecting`),
    // so its panes are the projection's panels and not the flat sash rectangles below.
    if matches!(o.kind, OpeningKind::Window) {
        let projecting = projection_panes(wall, o, base);
        if !projecting.is_empty() {
            return projecting;
        }
    }
    let (flat, glass_off) = crate::openings::flat_glass(o, wall.thickness, base, top);
    // A shaped top glazes the shaped outline (`shaped_parts` builds it), so the reported pane must
    // come from the same outline rather than from the square rectangle: `glass_plane` reads it the
    // same way, and a pane centre outside the glass built would answer the wrong part on a probe.
    let roof_top = if o.top != OpeningTop::Square && o.top != OpeningTop::Roof {
        None
    } else if o.top == OpeningTop::Roof {
        crate::walls::roof_top_polyline(model, wall, base, top)
    } else {
        None
    };
    let glass_rect = if o.top != OpeningTop::Square {
        crate::openings::shaped_glass(o, roof_top.as_deref()).and_then(|g| {
            if g.len() < 3 {
                return None;
            }
            let (u0, u1) = g.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.x), b.max(p.x)));
            let (z0, z1) = g.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.y), b.max(p.y)));
            Some(crate::openings::GlassRect::new(u0 - o.offset, u1 - o.offset, base + z0, base + z1))
        })
    } else {
        None
    };
    let shaped = o.top != OpeningTop::Square;
    let glass_rect = glass_rect.unwrap_or(flat);

    let sash_panes = if matches!(o.kind, OpeningKind::Window) && shaped {
        // A shaped window's glass is a profile solid, not one rectangular sash box. Report its
        // pane from the outline's centre line so the pane centre remains a point inside the glass.
        let height = crate::openings::height_at(&crate::openings::shaped_glass(o, roof_top.as_deref()).unwrap_or_default(), o.offset)
            .map_or(glass_rect.z1 - glass_rect.z0, |top| top - glass_rect.z0);
        vec![crate::sash::SashPane {
            centre_u: (glass_rect.u0 + glass_rect.u1) / 2.0,
            centre_z: glass_rect.z0 + height / 2.0,
            width: glass_rect.u1 - glass_rect.u0,
            height,
            off: glass_off,
            ..Default::default()
        }]
    } else if matches!(o.kind, OpeningKind::Window) {
        let (_, panes) = crate::sash::build(o, &glass_rect, "window", glass_off);
        panes
    } else if matches!(o.kind, OpeningKind::Door) {
        // Glazed door: one pane at the glass plane, the rectangle `flat_glass` gives it. A half-glazed
        // leaf's rectangle is already the upper half of the frame's glass — the same one the builder
        // meshes — so halving it here again would report a pane a quarter of the unit's height.
        vec![crate::sash::SashPane {
            centre_u: (glass_rect.u0 + glass_rect.u1) / 2.0,
            centre_z: (glass_rect.z0 + glass_rect.z1) / 2.0,
            width: glass_rect.u1 - glass_rect.u0,
            height: glass_rect.z1 - glass_rect.z0,
            off: glass_off,
            ..Default::default()
        }]
    } else {
        // A kind that carries no leaf and no glass (a niche, a cased opening) never reports a pane,
        // however its type fields are filled in.
        Vec::new()
    };

    let mut out = Vec::new();
    for p in sash_panes {
        let mid = wall.start + dir * (o.offset + p.centre_u) + normal * p.off;
        if mid.x.is_finite()
            && mid.y.is_finite()
            && p.centre_z.is_finite()
            && p.width.is_finite()
            && p.height.is_finite()
            && p.width > 1e-9
            && p.height > 1e-9
        {
            out.push(Pane { centre: [mid.x, mid.y, p.centre_z], normal: [normal.x, normal.y, 0.0], width: p.width, height: p.height });
        }
    }
    out
}

/// The most a bay's side panel may run along the wall, in metres, so the centre panel keeps at least
/// [`MIN_CENTRE_PANEL`] of the unit's width.
fn max_side_run(width: f64) -> f64 {
    ((width - MIN_CENTRE_PANEL) / 2.0).max(0.0)
}

/// The [`ProjectionSpec`] of a window, from its stored window type's projection: a box stands square to
/// the wall and a bow splits its arc into `sashes` panels. `None` for a window that does not project,
/// and for any opening that is not a window.
///
/// A bay's side panels never run past the middle of the unit: a drawing saved before types existed is
/// typed through the style table (a 0.6 m depth at 45 degrees), and on a narrow unit that run reaches
/// the centre, where the two outer corners meet and the centre panel collapses to a point. Such a bay
/// keeps its depth and its centre panel — the side panels run only as far as the centre panel is left.
pub(crate) fn projection_spec(o: &Opening) -> Option<ProjectionSpec> {
    if o.kind != OpeningKind::Window {
        return None;
    }
    let w = match o.window_type() {
        Some(w) => w,
        None => return None,
    };
    let default = ProjectionSpec::default();
    // The projection is read through the type's own name, the identity `opening_type` gives it:
    // `cadcraft_doc::arch::Projection` names another type, so no window-projection variant can be
    // matched here. A box stands square to the wall; a bow splits its arc into `sashes` panels.
    let (side_angle, panels) = match w.projection.name() {
        "bay" => (w.side_angle, default.panels),
        "box" => (90.0, default.panels),
        "bow" => (0.0, usize::from(w.sashes.max(2))),
        _ => return None,
    };
    let depth = if w.projection_depth.is_finite() && w.projection_depth > 1e-9 { w.projection_depth } else { default.depth };
    // A bay's side panels stop where the centre panel is left, so the centre panel keeps a real width
    // and stands the full depth out, parallel to the wall.
    let side_angle = if side_angle.is_finite() && side_angle.is_sign_positive() && side_angle < 90.0 && depth.is_finite() && depth > 0.0 {
        let run = depth / side_angle.to_radians().tan();
        let limit = max_side_run(o.width);
        if run.is_finite() && run > limit && limit > 0.0 { depth.atan2(limit).to_degrees() } else { side_angle }
    } else {
        side_angle
    };
    // A non-default base keeps this literal compiling when another segment adds a field.
    Some(ProjectionSpec { depth, side_angle, panels, ..Default::default() })
}

/// The opening's two ends on the host wall's **exterior** face — the right side of start → end, at
/// `+thickness / 2` along `(dir.y, -dir.x)`, where a projecting window stands — in the order whose
/// left normal points out of the wall: the same pair [`crate::projecting`] builds the projection
/// from, so a reported pane is a pane the builder made. A pane of the projection is measured from
/// this face, never from the wall's centre plane.
pub(crate) fn projection_ends(o: &Opening, wall: &Wall) -> (Vec2, Vec2) {
    let wall = &*wall.straight_at(o.offset);
    let dir = (wall.end - wall.start).normalized();
    let out = Vec2::new(dir.y, -dir.x) * (wall.thickness / 2.0).abs();
    let centre = wall.start + dir * o.offset;
    let half = (o.width / 2.0).max(0.0);
    (centre + dir * half + out, centre - dir * half + out)
}

/// The panes of a projecting window: one per panel of the projection's plan chain, on the line the
/// builder's glass band runs along and over the glass height it gives it. Empty for a window that
/// does not project, or when the projection cannot be drawn, so the caller falls back to the sashes.
fn projection_panes(wall: &Wall, o: &Opening, base: f64) -> Vec<Pane> {
    let Some(spec) = projection_spec(o) else { return Vec::new() };
    let (a, b) = projection_ends(o, wall);
    let Some(panels) = projection_panels(&spec, a, b) else { return Vec::new() };
    let (z0, z1) = ((base + o.sill) + PANEL_FRAME, (base + o.sill + o.height) - PANEL_FRAME);
    if !(z1 > z0) {
        return Vec::new();
    }
    if !crate::projecting::projecting_meshes(o, Some(wall), &spec, base, None).iter().any(|m| m.material == "window-glass") {
        return Vec::new();
    }
    // The projection stands out on the outward side of the wall the panels run along, so a panel's
    // normal is its own outward horizontal normal, flipped when the chain runs the other way.
    let Some(out) = outward_normal(a, b) else { return Vec::new() };
    let mid_z = (z0 + z1) / 2.0;
    let mut out_panes = Vec::with_capacity(panels.len());
    for (s, e) in panels {
        let d = e - s;
        let (len, mid) = (d.len(), s + d / 2.0);
        if !(len > 1e-9) || !mid.is_finite() {
            continue;
        }
        let mut n = outward_normal(s, e).unwrap_or(out);
        if n.dot(out) < 0.0 {
            n = -n;
        }
        out_panes.push(Pane { centre: [mid.x, mid.y, mid_z], normal: [n.x, n.y, 0.0], width: len, height: z1 - z0 });
    }
    out_panes
}

/// The leaf boxes of `o` in the closed position, one per leaf solid the mesh builder makes.
pub fn leaf_boxes(model: &ArchModel, o: &Opening) -> Vec<LeafBox> {
    if !o.offset.is_finite() || !(o.width.is_finite() && o.width > 1e-9) || !(o.height.is_finite() && o.height > 1e-9) || !o.sill.is_finite() {
        return Vec::new();
    }
    let Some(wall) = model.walls.iter().find(|w| w.id == o.host) else { return Vec::new() };
    let wall = &*wall.straight_at(o.offset);
    let d = wall.end - wall.start;
    if !(d.len() > 1e-9) || !d.len().is_finite() {
        return Vec::new();
    }
    let dir = d.normalized();
    let normal = Vec2::new(-dir.y, dir.x);
    let (base, top) = crate::opening_span(model, wall, o).unwrap_or((0.0, wall.height));
    let frame_z0 = base + o.sill;
    let frame_z1 = (base + o.sill + o.height).min(top);
    let centre = wall.start + dir * o.offset;
    let mut out = Vec::new();
    for p in leaf_parts(o, wall.thickness, frame_z0, frame_z1) {
        let (width, height) = (p.u1 - p.u0, p.z1 - p.z0);
        let mid = centre + dir * ((p.u0 + p.u1) / 2.0) + normal * p.off;
        let z = (p.z0 + p.z1) / 2.0;
        let finite = mid.x.is_finite() && mid.y.is_finite() && z.is_finite() && width.is_finite() && height.is_finite();
        if finite && width.abs() > 1e-9 && height.abs() > 1e-9 && p.depth > 0.0 {
            out.push(LeafBox { centre: [mid.x, mid.y, z], normal: [normal.x, normal.y, 0.0], width, height, thickness: p.depth });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scene3d;
    use crate::probe::probe;
    use cadcraft_doc::arch::opening_type::type_for_style;
    use cadcraft_doc::arch::{DoorOperation, DoorType, LeafKind, OpeningKind, WindowOperation, WindowType};
    use cadcraft_doc::{ArchId, Wall};

    fn model() -> ArchModel {
        let mut m = ArchModel::default();
        m.walls.push(Wall {
            id: ArchId(1),
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.3,
            height: 2.5,
            ..Default::default()
        });
        m
    }

    fn opening(kind: OpeningKind, style: &str, width: f64, height: f64, sill: f64) -> Opening {
        Opening {
            id: ArchId(100),
            host: ArchId(1),
            offset: 5.0,
            width,
            height,
            sill,
            frame_width: 0.05,
            frame_depth: 0.1,
            casing_width: 0.05,
            casing_depth: 0.02,
            style: style.to_string(),
            kind,
            ..Default::default()
        }
    }

    /// The leaf count the door type carries, however wide it is: a count chosen by the user is only
    /// kept when `leaves_set` says so, so the test marks it as chosen.
    fn set_leaves(o: &mut Opening, n: usize) {
        let Some(mut dt) = o.door_type() else { return };
        let Ok(n) = n.try_into() else { return };
        dt.leaves = n;
        dt.leaves_set = true;
        o.door_type = Some(dt);
    }

    /// The leaf boxes of an opening on the wall of the fixture (which runs along +x at y = 0), so
    /// `centre[0]` is the position along the wall and `centre[1]` the offset from its centre plane.
    fn scene_with(m: &ArchModel, o: Opening) -> Scene3d {
        let mut m = m.clone();
        m.openings.push(o);
        Scene3d::build(&m)
    }

    #[test]
    fn pane_centres_probe_glass() {
        let m = model();
        for o in [opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9), opening(OpeningKind::Door, "sliding", 1.8, 2.1, 0.0)] {
            let found = panes(&m, &o);
            assert_eq!(found.len(), 1, "{}", o.style);
            let scene = scene_with(&m, o.clone());
            let c = found[0].centre;
            let hit = probe(&scene, cadcraft_geom::Vec3::new(c[0], c[1], c[2]));
            assert_eq!(hit.map(|h| h.part).as_deref(), Some("glass"), "{}", o.style);
        }
        assert!(panes(&m, &opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0)).is_empty());
    }

    #[test]
    fn leaf_box_centres_probe_leaf() {
        let m = model();
        // A glazed leaf (sliding) is solid only round its glass, so its centre is not leaf.
        let cases = [("hinged", 0.9, true), ("hinged", 1.5, true), ("sliding", 1.8, false), ("bifold", 1.2, true)];
        for (style, width, solid) in cases {
            let o = opening(OpeningKind::Door, style, width, 2.1, 0.0);
            let boxes = leaf_boxes(&m, &o);
            assert!(!boxes.is_empty(), "{style}");
            let scene = scene_with(&m, o);
            for b in boxes {
                let hit = probe(&scene, cadcraft_geom::Vec3::new(b.centre[0], b.centre[1], b.centre[2]));
                assert_eq!(hit.map(|h| h.part).as_deref() == Some("leaf"), solid, "{style} {width}");
            }
        }
        let cased = opening(OpeningKind::CasedOpening, "cased", 0.9, 2.1, 0.0);
        assert!(leaf_boxes(&m, &cased).is_empty());
        assert!(leaf_boxes(&m, &opening(OpeningKind::Window, "fixed", 1.0, 1.0, 0.9)).is_empty());
    }

    /// The door type of a leaf kind, on the fixture's hinged door.
    fn with_leaf(o: &mut Opening, leaf: LeafKind) {
        o.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf, ..DoorType::default() });
    }

    /// A half-glazed leaf carries one pane, in the leaf's upper half: its centre is above the leaf's
    /// middle, its pane starts no lower than it, and it probes the glass the builder makes. No
    /// reported pane sits in the leaf's lower half.
    #[test]
    fn a_half_glazed_leaf_reports_one_pane_in_its_upper_half() {
        let m = model();
        let mut o = opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0);
        with_leaf(&mut o, LeafKind::HalfGlazed);
        let found = panes(&m, &o);
        assert_eq!(found.len(), 1, "a half-glazed leaf carries one pane");
        let leaf = leaf_boxes(&m, &o).first().copied();
        let Some(leaf) = leaf else {
            panic!("the half-glazed leaf has a leaf box");
        };
        let middle = leaf.centre[2];
        let p = found[0];
        assert!(p.centre[2] > middle, "the pane's centre is not in the leaf's upper half: {} vs {}", p.centre[2], middle);
        assert!(p.height > 0.0, "the pane has a real height: {}", p.height);
        assert!(p.centre[2] - p.height / 2.0 >= middle - 1e-9, "the pane starts below the leaf's middle");
        for other in &found {
            assert!(other.centre[2] > middle, "a reported pane sits in the leaf's lower half");
        }
        let scene = scene_with(&m, o);
        let hit = probe(&scene, cadcraft_geom::Vec3::new(p.centre[0], p.centre[1], p.centre[2]));
        assert_eq!(hit.map(|h| h.part).as_deref(), Some("glass"), "the pane's centre probes the glass");
    }

    /// A fully glazed leaf keeps its full-height pane: it spans the glass rectangle from the bottom
    /// rail to the head, its centre is the leaf's middle, and it probes the glass.
    #[test]
    fn a_glazed_leaf_reports_a_full_height_pane() {
        let m = model();
        let mut o = opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0);
        with_leaf(&mut o, LeafKind::Glazed);
        let found = panes(&m, &o);
        assert_eq!(found.len(), 1, "a glazed leaf carries one pane");
        let leaf = leaf_boxes(&m, &o).first().copied();
        let Some(leaf) = leaf else {
            panic!("the glazed leaf has a leaf box");
        };
        let p = found[0];
        let (bottom, top) = (leaf.centre[2] - leaf.height / 2.0, leaf.centre[2] + leaf.height / 2.0);
        assert!((p.height - (top - bottom)).abs() < 1e-9, "the pane is the leaf's full height: {} vs {}", p.height, top - bottom);
        assert!((p.centre[2] - leaf.centre[2]).abs() < 1e-9, "the pane is centred on the leaf: {}", p.centre[2]);
        let scene = scene_with(&m, o);
        let hit = probe(&scene, cadcraft_geom::Vec3::new(p.centre[0], p.centre[1], p.centre[2]));
        assert_eq!(hit.map(|h| h.part).as_deref(), Some("glass"), "the pane's centre probes the glass");
    }

    #[test]
    fn a_glazed_leaf_door_has_a_pane() {
        let m = model();
        let mut o = opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0);
        assert!(panes(&m, &o).is_empty(), "a slab leaf has no glass");
        o.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::Glazed, ..DoorType::default() });
        assert_eq!(panes(&m, &o).len(), 1);
        o.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::HalfGlazed, ..DoorType::default() });
        assert_eq!(panes(&m, &o).len(), 1);
        // A slab bifold has no glass.
        let bifold = opening(OpeningKind::Door, "bifold", 0.9, 2.1, 0.0);
        assert!(panes(&m, &bifold).is_empty());
    }

    #[test]
    fn a_four_leaf_bifold_has_four_leaves_with_gaps() {
        let m = model();
        let mut o = opening(OpeningKind::Door, "bifold", 1.8, 2.1, 0.0);
        set_leaves(&mut o, 4);
        let boxes = leaf_boxes(&m, &o);
        assert_eq!(boxes.len(), 4, "a four-leaf bifold has four leaves");
        let scene = scene_with(&m, o.clone());
        for (i, b) in boxes.iter().enumerate() {
            assert!(b.centre[0].is_finite() && b.centre[2].is_finite(), "leaf {i}");
            let hit = probe(&scene, cadcraft_geom::Vec3::new(b.centre[0], b.centre[1], b.centre[2]));
            assert_eq!(hit.map(|h| h.part).as_deref(), Some("leaf"), "leaf {i} probes");
        }
        for (a, b) in boxes.iter().zip(boxes.iter().skip(1)) {
            assert_eq!(a.normal, b.normal, "a bifold's leaves fold on one plane");
            assert_eq!(a.centre[1], boxes[0].centre[1], "a bifold's leaves stay on one plane");
            assert!((a.width - b.width).abs() < 1e-9, "bifold leaves are equal");
            let step = b.centre[0] - a.centre[0];
            let gap = step - (a.width + b.width) / 2.0;
            assert!((gap - crate::openings::DOOR_LEAF_GAP).abs() < 1e-9, "bifold leaf gap {gap}");
        }
    }

    #[test]
    fn sliding_leaves_run_on_two_tracks() {
        let m = model();
        let mut o = opening(OpeningKind::Door, "sliding", 1.8, 2.1, 0.0);
        set_leaves(&mut o, 4);
        let boxes = leaf_boxes(&m, &o);
        assert_eq!(boxes.len(), 4, "a four-leaf slider has four leaves");
        let t = boxes[0].thickness;
        let step = t + crate::openings::SLIDING_TRACK_GAP;
        let half_band = 0.3 / 2.0;
        for (k, b) in boxes.iter().enumerate() {
            let track = b.centre[1] - boxes[0].centre[1];
            let off_track = track.abs().min((track - step).abs());
            assert!(off_track < 1e-9, "leaf {k} is on neither track: {}", b.centre[1]);
            assert!((b.centre[1].abs() + t / 2.0) <= half_band + 1e-9, "leaf {k} left the wall band: {}", b.centre[1]);
        }
        for (k, b) in boxes.iter().enumerate().skip(1) {
            let expected = if k % 2 == 0 { boxes[0].centre[1] } else { boxes[0].centre[1] + step };
            assert!((b.centre[1] - expected).abs() < 1e-9, "leaf {k} is on the wrong track");
        }
    }

    #[test]
    fn a_pocket_pair_has_one_leaf_each_side() {
        let m = model();
        let mut o = opening(OpeningKind::Door, "pocket", 1.8, 2.1, 0.0);
        set_leaves(&mut o, 2);
        let boxes = leaf_boxes(&m, &o);
        assert_eq!(boxes.len(), 2, "a pocket pair has two leaves");
        let centre = o.offset;
        for (k, b) in boxes.iter().enumerate() {
            let side = if b.centre[0] < centre { -1.0 } else { 1.0 };
            assert_eq!(side, if k == 0 { -1.0 } else { 1.0 }, "pocket leaf {k} is on the wrong side");
            assert_eq!(b.normal, boxes[0].normal, "a pocket pair closes on one plane");
        }
        assert!((boxes[1].centre[0] - boxes[0].centre[0] - boxes[0].width).abs() >= crate::openings::DOOR_LEAF_GAP - 1e-9);
    }

    #[test]
    fn leaf_boxes_match_the_built_leaves() {
        let m = model();
        let wm: std::collections::BTreeMap<cadcraft_doc::ArchId, &cadcraft_doc::Wall> = m.walls.iter().map(|w| (w.id, w)).collect();
        for (style, n) in [("sliding", 4usize), ("bifold", 4), ("pocket", 2), ("hinged", 1), ("french", 2)] {
            let mut o = opening(OpeningKind::Door, style, 1.8, 2.1, 0.0);
            set_leaves(&mut o, n);
            let boxes = leaf_boxes(&m, &o);
            assert_eq!(boxes.len(), n, "{style}");
            let meshes = crate::openings::opening_meshes(&wm, &o, None);
            // A slab leaf is one box; a glazed leaf (sliding, french) is two stiles and two rails.
            let per_leaf = if crate::openings::has_glass(&o) { 4 } else { 1 };
            match meshes.iter().find(|x| x.material == "door-leaf") {
                Some(leaf) => assert_eq!(leaf.triangle_count(), boxes.len() * per_leaf * 12, "{style} leaf solids"),
                None => assert!(boxes.is_empty(), "{style} built a leaf mesh"),
            }
        }
    }

    #[test]
    fn a_glazed_sliding_leaf_shows_its_glass() {
        let m = model();
        let mut o = opening(OpeningKind::Door, "sliding", 1.8, 2.1, 0.0);
        set_leaves(&mut o, 2);
        let Some(mut dt) = o.door_type() else { return };
        dt.leaf = LeafKind::Glazed;
        o.door_type = Some(dt);
        let panes = panes(&m, &o);
        assert_eq!(panes.len(), 1, "a glazed sliding leaf carries glass");
        let wm: std::collections::BTreeMap<cadcraft_doc::ArchId, &cadcraft_doc::Wall> = m.walls.iter().map(|w| (w.id, w)).collect();
        let meshes = crate::openings::opening_meshes(&wm, &o, None);
        assert!(meshes.iter().any(|x| x.material == "door-glass"), "the glass is built");
        assert!(meshes.iter().any(|x| x.material == "door-leaf"), "the leaves are built");
        // The pane is not buried behind an opaque slab: no leaf covers it in depth.
        let gy = panes[0].centre[1];
        for b in leaf_boxes(&m, &o) {
            assert!((b.centre[1] - gy).abs() > b.thickness / 2.0, "the glass is behind a leaf");
        }
    }

    /// The pane list `panes` reports and the one `sash::build` builds come from the same numbers:
    /// each reported pane sits on its own track at the pane's centre, in model coordinates.
    #[test]
    fn the_reported_panes_are_the_ones_the_sash_builder_builds() {
        let m = model();
        // The casement carries the two sashes phase-31 check 04 places: how many panels a window that
        // opens is split into is the type's data, not a width rule, so the case must say two.
        for (style, op, sashes) in
            [("double-hung", WindowOperation::DoubleHung, 1u8), ("slider", WindowOperation::Slider, 1), ("casement", WindowOperation::Casement, 2)]
        {
            let o = Opening {
                kind: OpeningKind::Window,
                style: style.to_string(),
                width: 2.4,
                height: 1.4,
                sill: 0.9,
                window_type: Some(WindowType { operation: op, sashes, ..WindowType::default() }),
                ..opening(OpeningKind::Window, style, 2.4, 1.4, 0.9)
            };
            let reported = panes(&m, &o);
            assert_eq!(reported.len(), 2, "{style} carries two panes");

            let wall = &m.walls[0];
            let (base, top) = crate::wall_span(&m, wall).unwrap_or((0.0, wall.height));
            let (rect, off) = crate::openings::flat_glass(&o, wall.thickness, base, top);
            let (_, built) = crate::sash::build(&o, &rect, "window", off);
            assert_eq!(reported.len(), built.len(), "{style}");

            let dir = (wall.end - wall.start).normalized();
            let normal = Vec2::new(-dir.y, dir.x);
            for (p, b) in reported.iter().zip(&built) {
                let centre = wall.start + dir * (o.offset + b.centre_u) + normal * b.off;
                assert!((p.centre[0] - centre.x).abs() < 1e-9, "{style} pane centre x: {}", p.centre[0]);
                assert!((p.centre[1] - centre.y).abs() < 1e-9, "{style} pane centre y: {}", p.centre[1]);
                assert!((p.centre[2] - b.centre_z).abs() < 1e-9, "{style} pane centre z: {}", p.centre[2]);
                assert!((p.width - b.width).abs() < 1e-9, "{style} pane width: {}", p.width);
                assert!((p.height - b.height).abs() < 1e-9, "{style} pane height: {}", p.height);
            }
        }
    }

    /// A shaped-top window builds its glass from the shaped outline (`openings::shaped_parts`), so
    /// the pane `panes` reports must come from that same outline: its centre probes the glass and
    /// its size matches the glass mesh's bounding box.
    #[test]
    fn a_shaped_window_reports_the_pane_of_the_glass_it_builds() {
        let m = model();
        let mut o = opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9);
        o.top = OpeningTop::Round;
        let found = panes(&m, &o);
        assert_eq!(found.len(), 1, "a shaped window carries one pane");
        let wm = m.walls.iter().map(|w| (w.id, w)).collect();
        let meshes = crate::openings::opening_meshes(&wm, &o, None);
        let glass = meshes.iter().find(|x| x.material == "window-glass").expect("the shaped glass is built");
        let b = glass.bounds();
        let c = found[0].centre;
        assert!((c[0] - (b.min[0] + b.max[0]) / 2.0).abs() < 1e-6, "pane centre along the wall: {}", c[0]);
        assert!((c[2] - (b.min[2] + b.max[2]) / 2.0).abs() < 1e-6, "pane centre height: {}", c[2]);
        assert!((found[0].width - (b.max[0] - b.min[0])).abs() < 1e-6, "pane width: {}", found[0].width);
        assert!((found[0].height - (b.max[2] - b.min[2])).abs() < 1e-6, "pane height: {}", found[0].height);
        let scene = scene_with(&m, o);
        // The pane's centre sits on the outline's centre line, where a probe ray can graze the arch
        // apex. Probe squarely inside the pane it reports instead: a quarter of its height down from
        // the centre and a quarter of its width away from the centre line.
        let inside = c[2] - found[0].height / 4.0;
        let probe_x = c[0] + found[0].width / 4.0;
        let hit = probe(&scene, cadcraft_geom::Vec3::new(probe_x, c[1], inside));
        assert_eq!(hit.map(|h| h.part).as_deref(), Some("glass"), "the pane probes the glass it reports");
    }

    /// A shaped-top opening whose roof top cannot be shaped keeps the square pane rather than an
    /// empty one: a hostile roof polyline must never leave `panes` without the glazing.
    #[test]
    fn a_shaped_window_with_a_hostile_roof_top_keeps_a_pane() {
        let m = model();
        let mut o = opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9);
        o.top = OpeningTop::Roof;
        let found = panes(&m, &o);
        assert_eq!(found.len(), 1, "a roof-top window still reports its pane");
        assert!(found[0].width.is_finite() && found[0].height.is_finite());
        assert!(found[0].width > 0.0 && found[0].height > 0.0);
        let cased = opening(OpeningKind::CasedOpening, "cased", 1.2, 1.5, 0.9);
        assert!(panes(&m, &cased).is_empty());
    }

    #[test]
    fn shaped_window_pane_stays_inside_the_glass_outline() {
        let m = model();
        let mut o = opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9);
        o.top = OpeningTop::Round;
        let glass = crate::openings::shaped_glass(&o, None).expect("round window glass");
        let found = panes(&m, &o);
        assert_eq!(found.len(), 1);
        let centre = found[0].centre;
        assert!(centre[0].is_finite() && centre[1].is_finite() && centre[2].is_finite());
        assert!(
            glass.iter().any(|p| (p.x - (centre[0] - m.walls[0].start.x)).abs() < 1e-9),
            "reported pane centre does not correspond to the shaped outline centre: {centre:?}"
        );
        // The pane stays inside the glass outline's vertical extent: it has a real height, it does
        // not reach below the outline's lowest point, and it does not reach above its highest.
        let (lo, hi) = glass.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.y), b.max(p.y)));
        assert!(found[0].height > 0.0, "the shaped pane has a real height");
        assert!(found[0].height <= hi - lo + 1e-9, "the pane is taller than the glass outline it reports: {} vs {}", found[0].height, hi - lo);
        assert!(centre[2] - found[0].height / 2.0 >= lo - 1e-9, "the pane starts below the glass outline");
        assert!(centre[2] + found[0].height / 2.0 <= hi + 1e-9, "the pane ends above the glass outline");
    }

    #[test]
    fn shaped_window_pane_is_rejected_for_hostile_dimensions() {
        let m = model();
        let cases = [
            ("nan width", Opening { width: f64::NAN, ..opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9) }),
            ("infinite width", Opening { width: f64::INFINITY, ..opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9) }),
            ("zero width", Opening { width: 0.0, ..opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9) }),
            ("nan sill", Opening { sill: f64::NAN, ..opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9) }),
        ];
        for (name, mut o) in cases {
            o.top = OpeningTop::Round;
            assert!(panes(&m, &o).is_empty(), "{name} must not report a shaped pane");
        }
    }

    #[test]
    fn a_labelled_window_builds_from_its_fields() {
        let m = model();
        // A style text that names nothing: only the fields decide.
        let mut o = opening(OpeningKind::Window, "Kitchen door glass sliding", 0.8, 1.5, 0.9);
        o.label = Some("W1".to_string());
        o.window_type = Some(WindowType { operation: WindowOperation::Casement, ..WindowType::default() });
        let wm = m.walls.iter().map(|w| (w.id, w)).collect();
        let meshes = crate::openings::opening_meshes(&wm, &o, None);
        assert!(meshes.iter().any(|x| x.material == "window-glass"));
        assert!(meshes.iter().any(|x| x.material == "window-frame"));
        assert!(!meshes.iter().any(|x| x.material.contains("leaf")));
        assert_eq!(panes(&m, &o).len(), 1);
        assert!(leaf_boxes(&m, &o).is_empty());
    }

    /// A pane or a leaf box is reported only where the builder would find a host wall with a real
    /// direction: a missing wall, a point-length wall and a non-finite offset all answer nothing
    /// rather than poisoned numbers.
    #[test]
    fn panes_and_leaf_boxes_are_empty_without_a_usable_host() {
        let m = model();
        let window = opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9);
        let door = opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0);

        assert!(panes(&m, &Opening { host: ArchId(99), ..window.clone() }).is_empty(), "a pane on a missing wall");
        assert!(leaf_boxes(&m, &Opening { host: ArchId(99), ..door.clone() }).is_empty(), "a leaf on a missing wall");

        let mut collapsed = ArchModel::default();
        collapsed.walls.push(Wall {
            id: ArchId(1),
            start: Vec2::new(2.0, 3.0),
            end: Vec2::new(2.0, 3.0),
            thickness: 0.3,
            height: 2.5,
            ..Default::default()
        });
        assert!(panes(&collapsed, &window).is_empty(), "a point-length wall has no direction");
        assert!(leaf_boxes(&collapsed, &door).is_empty(), "a point-length wall has no direction");

        for hostile in [f64::NAN, f64::INFINITY] {
            assert!(panes(&m, &Opening { offset: hostile, ..window.clone() }).is_empty(), "a non-finite offset has no pane");
            assert!(leaf_boxes(&m, &Opening { offset: hostile, ..door.clone() }).is_empty(), "a non-finite offset has no leaf");
        }
    }

    /// A hostile sill, width or height gives no leaf box: `leaf_boxes` refuses the input instead of
    /// reporting a box with a NaN centre, while a sane door of the same fixture still reports one.
    #[test]
    fn leaf_boxes_are_empty_for_a_hostile_sill_width_or_height() {
        let m = model();
        let cases = [
            ("nan sill", opening(OpeningKind::Door, "hinged", 0.9, 2.1, f64::NAN)),
            ("infinite sill", opening(OpeningKind::Door, "hinged", 0.9, 2.1, f64::INFINITY)),
            ("nan width", opening(OpeningKind::Door, "hinged", f64::NAN, 2.1, 0.0)),
            ("zero width", opening(OpeningKind::Door, "hinged", 0.0, 2.1, 0.0)),
            ("infinite height", opening(OpeningKind::Door, "hinged", 0.9, f64::INFINITY, 0.0)),
        ];
        for (name, o) in &cases {
            assert!(leaf_boxes(&m, o).is_empty(), "{name} must not report a leaf box");
        }
        let sane = leaf_boxes(&m, &opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0));
        assert_eq!(sane.len(), 1, "a hinged leaf door reports one box");
        let b = sane[0];
        assert!(b.centre.iter().all(|v| v.is_finite()) && b.width > 0.0 && b.height > 0.0 && b.thickness > 0.0);
    }

    /// A projecting window carries its projection in its window type: depth, side angle and the
    /// panels a bow's arc is split into. The projection itself is the type table's entry for `name`
    /// ("bay", "box" or "bow"), so no doc-crate `Projection` variant is named here.
    fn projecting_window(name: &str, depth: f64, side_angle: f64, sashes: u8) -> Opening {
        let from_table = match type_for_style(OpeningKind::Window, name, 1.2) {
            Some(OpeningType::Window(w)) => w,
            _ => WindowType::default(),
        };
        Opening {
            id: ArchId(100),
            host: ArchId(1),
            offset: 5.0,
            width: 1.2,
            height: 1.5,
            sill: 0.9,
            frame_width: 0.05,
            frame_depth: 0.1,
            style: name.to_string(),
            kind: OpeningKind::Window,
            window_type: Some(WindowType {
                operation: from_table.operation,
                projection: from_table.projection,
                projection_depth: depth,
                side_angle,
                sashes,
                ..WindowType::default()
            }),
            ..Default::default()
        }
    }

    /// A bay is two side panels and a centre panel: three panes, the middle one one depth out on the
    /// wall's outward side and the two sides one run along it either side of it.
    #[test]
    fn bay_window_reports_three_panes_at_its_panels() {
        let m = model();
        let o = projecting_window("bay", 0.6, 60.0, 3);
        let panes = panes(&m, &o);
        assert_eq!(panes.len(), 3, "a bay carries one pane per panel");
        for p in &panes {
            assert!(p.centre.iter().all(|v| v.is_finite()), "pane centre: {:?}", p.centre);
            assert!(p.width > 0.0 && p.height > 0.0, "pane size: {:?}", (p.width, p.height));
            assert!(p.centre[1] < 0.0, "a bay's panes stand out from the exterior face: {:?}", p.centre);
        }
        // The middle pane runs parallel to the wall on the centre line; each side panel runs at the
        // side angle, so its middle is half the depth out from the exterior face.
        assert!((panes[1].centre[0] - 5.0).abs() < 1e-9, "the centre panel is on the centre line");
        assert!((panes[1].centre[1] + (0.15 + 0.6)).abs() < 1e-6, "the centre panel is one depth out: {}", panes[1].centre[1]);
        // This bay's side panels run 0.346 m along the wall, short of the limit, so each one spans
        // the whole depth and its middle is half the depth out from the exterior face.
        for k in [0usize, 2] {
            assert!((panes[k].centre[1] + (0.15 + 0.6 / 2.0)).abs() < 1e-6, "side panel {k} is half the depth out: {}", panes[k].centre[1]);
        }
        // Every pane is the glass height the builder gives it: the unit's height less its frame member.
        let glass_height = 1.5 - 2.0 * PANEL_FRAME;
        for p in &panes {
            assert!((p.height - glass_height).abs() < 1e-9, "pane height: {}", p.height);
        }
    }

    /// A bay saved before types existed is typed through the style table — a 0.6 m depth at 45
    /// degrees — and on a 1.2 m unit that run reaches the middle of the unit, where the centre panel
    /// collapses. The bay still carries three panes and its centre pane stands the full depth out,
    /// parallel to the wall, one depth beyond the exterior face.
    #[test]
    fn a_narrow_bay_keeps_its_centre_pane_at_the_full_depth() {
        let m = model();
        let (depth, face) = (0.6, 0.15);
        let found = panes(&m, &projecting_window("bay", depth, 45.0, 3));
        assert_eq!(found.len(), 3, "a bay carries one pane per panel");
        let centre = found[1];
        assert!((centre.normal[1] + 1.0).abs() < 1e-9, "the centre panel runs parallel to the wall: {:?}", centre.normal);
        assert!((centre.centre[1] + (face + depth)).abs() < 1e-6, "the centre pane stands one depth beyond the exterior face: {}", centre.centre[1]);
        assert!(centre.width >= MIN_CENTRE_PANEL - 1e-9, "the centre panel keeps a real width: {}", centre.width);
        for p in &found {
            assert!(p.centre[1] < -face, "a pane sits inside the exterior face: {:?}", p.centre);
        }
    }

    /// A bay's centre panel runs parallel to the wall one projection depth out from the wall's
    /// **exterior** face — the right side of start → end, y = -thickness/2 for a wall along +x —
    /// and its two side panels run out at the side angle, half the depth out.
    #[test]
    fn bay_centre_pane_is_depth_out_from_the_exterior_face() {
        let m = model();
        let (depth, face) = (0.6, 0.15);
        let o = projecting_window("bay", depth, 60.0, 3);
        let found = panes(&m, &o);
        assert_eq!(found.len(), 3, "a bay carries one pane per panel");
        let centre = found[1];
        assert!(centre.normal[0].abs() < 1e-9, "the centre panel runs parallel to the wall: {:?}", centre.normal);
        assert!((centre.normal[1] + 1.0).abs() < 1e-9, "the centre panel faces out of the wall: {:?}", centre.normal);
        assert!((centre.centre[1] + (face + depth)).abs() < 1e-6, "the centre panel is one depth out from the exterior face: {}", centre.centre[1]);
        for p in &found {
            assert!(p.centre[1] < -face, "a pane sits inside the exterior face: {:?}", p.centre);
        }
    }

    /// A bow splits its arc into `sashes` panels, so it reports one pane per sash, each on the arc and
    /// bulging outward.
    #[test]
    fn bow_window_reports_one_pane_per_sash() {
        let m = model();
        let o = projecting_window("bow", 0.5, 0.0, 5);
        let panes = panes(&m, &o);
        assert_eq!(panes.len(), 5, "a five-sash bow carries five panes");
        for (k, p) in panes.iter().enumerate() {
            assert!(p.centre.iter().all(|v| v.is_finite()), "sash {k} centre: {:?}", p.centre);
            assert!(p.width > 0.0 && p.height > 0.0, "sash {k} size: {:?}", (p.width, p.height));
            assert!(p.centre[1] < 0.0, "sash {k} stands out from the exterior face: {:?}", p.centre);
        }
        let mid = panes[2].centre[1];
        assert!(mid < -0.4, "the middle sash stands out past the exterior face: {mid}");
        assert!(panes[0].centre[1] > mid && panes[4].centre[1] > mid, "the ends of the arc are in by the middle");
        // Every sash of an evenly split arc is the same length.
        for p in &panes {
            assert!((p.width - panes[0].width).abs() < 1e-9, "the arc's panels are equal: {}", p.width);
        }
    }

    /// Does `p`'s centre lie in the sheet of glass the builder makes for it? A pane centre sits on
    /// the glass, so a probe exactly there can graze the panel's edge; the four points either side
    /// are the pane's own area.
    fn pane_probes_glass(p: &Pane, glass: &[crate::mesh::Mesh]) -> bool {
        let tangent = [p.normal[1], -p.normal[0], 0.0];
        let along = (p.width / 4.0).min(0.02);
        let up = (p.height / 4.0).min(0.02);
        let candidates = [
            [p.centre[0], p.centre[1], p.centre[2]],
            [p.centre[0] + tangent[0] * along, p.centre[1] + tangent[1] * along, p.centre[2]],
            [p.centre[0] - tangent[0] * along, p.centre[1] - tangent[1] * along, p.centre[2]],
            [p.centre[0], p.centre[1], p.centre[2] + up],
            [p.centre[0], p.centre[1], p.centre[2] - up],
        ];
        candidates.into_iter().any(|c| {
            let point = cadcraft_geom::Vec3::new(c[0], c[1], c[2]);
            glass.iter().any(|mesh| crate::probe::part_of(mesh) == "glass" && crate::probe::probe_mesh(mesh, point))
        })
    }

    /// The glass solids the builder makes for a projecting window on the fixture's host wall.
    fn projection_glass(o: &Opening) -> Vec<crate::mesh::Mesh> {
        let m = model();
        let spec = projection_spec(o).expect("a projecting window has a spec");
        crate::projecting::projecting_meshes(&o, Some(&m.walls[0]), &spec, 0.0, None)
            .into_iter()
            .filter(|mesh| mesh.material == "window-glass")
            .collect()
    }

    /// A projecting pane's centre is a point on the glass the 3D builder builds for it, so a probe
    /// there reports `glass` for a bay, a box and a bow alike.
    #[test]
    fn projecting_pane_centres_probe_glass() {
        for (name, o) in [
            ("bay", projecting_window("bay", 0.6, 60.0, 3)),
            ("box", projecting_window("box", 0.5, 90.0, 3)),
            ("bow", projecting_window("bow", 0.5, 0.0, 5)),
        ] {
            let m = model();
            let found = panes(&m, &o);
            assert!(!found.is_empty(), "{name} reports no panes");
            let glass = projection_glass(&o);
            assert!(!glass.is_empty(), "{name} builds glass");
            for (k, p) in found.iter().enumerate() {
                assert!(pane_probes_glass(p, &glass), "{name} sash {k} centre probes glass");
            }
        }
    }

    /// Every pane a projecting window reports is on the **exterior** side of its host wall and in
    /// the glass built for it: a bay, a box and a bow all stand out from the wall, none into the
    /// room.
    #[test]
    fn every_projecting_pane_centre_probes_glass() {
        let m = model();
        let face = m.walls[0].thickness / 2.0;
        for (name, o) in [
            ("bay", projecting_window("bay", 0.6, 60.0, 3)),
            ("box", projecting_window("box", 0.5, 90.0, 3)),
            ("bow", projecting_window("bow", 0.5, 0.0, 5)),
        ] {
            let found = panes(&m, &o);
            assert!(!found.is_empty(), "{name} reports no panes");
            let glass = projection_glass(&o);
            for (k, p) in found.iter().enumerate() {
                assert!(p.centre[1] < -face, "{name} pane {k} stands inside the wall at {:?}", p.centre);
                assert!(pane_probes_glass(p, &glass), "{name} pane {k} centre is not in the glass it reports");
            }
        }
    }

    /// A shaped-top window whose centre line lies outside its glass outline (a hostile offset past
    /// the arch) still reports one pane of the outline's extent, finite and with a real area, rather
    /// than a zero-height pane nobody could draw.
    #[test]
    fn a_shaped_window_past_its_outline_still_reports_one_finite_pane() {
        let m = model();
        let mut o = opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9);
        o.top = OpeningTop::Round;
        let found = panes(&m, &Opening { offset: 40.0, ..o.clone() });
        assert_eq!(found.len(), 1, "the outline's extent is still reported");
        let p = found[0];
        assert!(p.centre.iter().all(|v| v.is_finite()), "pane centre: {:?}", p.centre);
        assert!(p.width.is_finite() && p.height.is_finite(), "pane size: {:?}", (p.width, p.height));
        assert!(p.width > 0.0 && p.height > 0.0, "the pane has a real area");
    }

    /// `panes` refuses the same hostile numbers `leaf_boxes` refuses, so a glass opening with a NaN
    /// or infinite height or sill reports no pane at all rather than relying on the finiteness filter
    /// at the end of the loop: flat and shaped alike, and a projecting window refuses too instead of
    /// falling back to the flat sashes.
    #[test]
    fn panes_are_empty_for_a_hostile_height_or_sill() {
        let m = model();
        let cases = [
            ("nan height", Opening { height: f64::NAN, ..opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9) }),
            ("infinite height", Opening { height: f64::INFINITY, ..opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9) }),
            ("zero height", Opening { height: 0.0, ..opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9) }),
            ("nan sill", Opening { sill: f64::NAN, ..opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9) }),
            ("infinite sill", Opening { sill: f64::INFINITY, ..opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9) }),
            ("nan height on a projecting window", Opening { height: f64::NAN, ..projecting_window("bay", 0.6, 60.0, 3) }),
        ];
        for (name, o) in cases {
            assert!(panes(&m, &o).is_empty(), "{name} must not report a pane");
            let shaped = Opening { top: OpeningTop::Round, ..o.clone() };
            assert!(panes(&m, &shaped).is_empty(), "{name} must not report a shaped pane");
        }
        // A sane opening on the same fixture still reports its panes.
        assert_eq!(panes(&m, &opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9)).len(), 1);
    }

    /// `projection_spec` takes a depth that is not a real depth as "no depth was given" and reads the
    /// projection's own default, so every such depth answers the same pane list: a hostile depth keeps
    /// the projection instead of changing what `panes` reports.
    #[test]
    fn a_non_positive_projection_depth_reports_the_default_panels() {
        let m = model();
        let plain = panes(&m, &projecting_window("bay", 0.0, 60.0, 3));
        assert!(!plain.is_empty(), "a bay reports a pane list whatever its depth");
        for hostile in [0.0f64, -0.5, f64::NEG_INFINITY, f64::NAN] {
            let found = panes(&m, &projecting_window("bay", hostile, 60.0, 3));
            assert_eq!(found, plain, "the depth {hostile} is not a real depth, so it keeps the default");
            for (k, p) in found.iter().enumerate() {
                assert!(p.centre.iter().all(|v| v.is_finite()), "pane {k} centre {:?}", p.centre);
                assert!(p.width > 0.0 && p.height > 0.0, "pane {k} size {:?}", (p.width, p.height));
            }
        }
    }

    /// A projection whose own numbers are hostile — a NaN side angle, an infinite side angle, an
    /// infinite depth, more panels than an arc can hold — still reports a pane list of finite panes
    /// with a real area, or nothing at all; never a poisoned number.
    #[test]
    fn a_projecting_window_with_hostile_projection_numbers_stays_finite() {
        let m = model();
        let cases = [
            ("nan side angle", "bay", 0.6, f64::NAN, 3u8),
            ("infinite side angle", "box", 0.5, f64::INFINITY, 3),
            ("nan depth", "bow", f64::NAN, 0.0, 5),
            ("no sashes on a bow", "bow", 0.4, 0.0, 0),
            ("a hundred panels on a short arc", "bow", 0.4, 0.0, 120),
            ("a huge depth", "box", 1e9, 90.0, 3),
        ];
        for (name, kind, depth, side, sashes) in cases {
            let o = projecting_window(kind, depth, side, sashes);
            let found = panes(&m, &o);
            assert!(!found.is_empty(), "{name}: no pane reported");
            for (k, p) in found.iter().enumerate() {
                assert!(p.centre.iter().all(|v| v.is_finite()), "{name}: pane {k} centre {:?}", p.centre);
                assert!(p.normal.iter().all(|v| v.is_finite()), "{name}: pane {k} normal {:?}", p.normal);
                assert!(p.width.is_finite() && p.width > 0.0, "{name}: pane {k} width {}", p.width);
                assert!(p.height.is_finite() && p.height > 0.0, "{name}: pane {k} height {}", p.height);
            }
        }
    }

    /// A box projection stands square to the wall (its side angle is 90), so its centre panel runs
    /// parallel to the wall one depth out and its two side panels run out from the wall: each side's
    /// middle is half the depth out and its length is the depth.
    #[test]
    fn a_box_projection_reports_its_side_panels_at_half_depth() {
        let m = model();
        let depth = 0.5;
        let (width, face) = (1.2, 0.15);
        let found = panes(&m, &projecting_window("box", depth, 90.0, 3));
        assert_eq!(found.len(), 3, "a box carries one pane per panel");
        let centre = found[1];
        assert!((centre.centre[1] + (face + depth)).abs() < 1e-6, "the centre panel is one depth out from the exterior face: {}", centre.centre[1]);
        assert!((centre.normal[1] + 1.0).abs() < 1e-6, "the centre panel runs along the wall: {:?}", centre.normal);
        // A box's side panels are square to the wall, so they run no distance along it and their
        // middle is half the depth out; each is as long as the depth.
        for k in [0usize, 2] {
            let side = found[k];
            assert!(side.centre[1] < 0.0 && side.centre[1] > -(face + depth), "side panel {k} is in by half the depth: {}", side.centre[1]);
            assert!((side.centre[1] + (face + depth / 2.0)).abs() < 1e-6, "side panel {k} is half the depth out: {}", side.centre[1]);
            assert!((side.width - depth).abs() < 1e-6, "side panel {k} is as long as the depth: {}", side.width);
        }
        // A bay whose side panels would run past the middle of the unit keeps its centre panel: the
        // run is limited, so the centre panel is the code's minimum width and the sides are steeper.
        let bay = panes(&m, &projecting_window("bay", depth, 45.0, 3));
        assert_eq!(bay.len(), 3, "a narrow bay still carries three panes");
        let run = (width - MIN_CENTRE_PANEL) / 2.0;
        assert!((bay[1].centre[1] + (face + depth)).abs() < 1e-6, "the centre pane stands one depth out: {}", bay[1].centre[1]);
        assert!((bay[1].width - MIN_CENTRE_PANEL).abs() < 1e-6, "the centre panel is the minimum width: {}", bay[1].width);
        for k in [0usize, 2] {
            let side = bay[k];
            assert!((side.centre[1] + (face + depth / 2.0)).abs() < 1e-6, "side panel {k} is half the depth out: {}", side.centre[1]);
            assert!((side.width - run.hypot(depth)).abs() < 1e-6, "side panel {k} runs the limited run: {}", side.width);
        }
    }

    /// A half-glazed leaf's pane is the upper half of the glass rectangle: it lies inside the glass
    /// solids the builder makes, its own area probes that glass, and its centre probes `glass` in
    /// the built scene.
    #[test]
    fn a_half_glazed_pane_sits_inside_the_glass_the_builder_builds() {
        let m = model();
        let mut o = opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0);
        with_leaf(&mut o, LeafKind::HalfGlazed);
        let found = panes(&m, &o);
        assert_eq!(found.len(), 1, "a half-glazed leaf carries one pane");
        let wm: std::collections::BTreeMap<cadcraft_doc::ArchId, &cadcraft_doc::Wall> = m.walls.iter().map(|w| (w.id, w)).collect();
        let meshes = crate::openings::opening_meshes(&wm, &o, None);
        let glass: Vec<crate::mesh::Mesh> = meshes.iter().filter(|x| x.material == "door-glass").cloned().collect();
        assert!(!glass.is_empty(), "a half-glazed leaf builds glass");
        assert!(pane_probes_glass(&found[0], &glass), "the pane's own area probes the glass");
        let mut glass_bounds = crate::mesh::Bounds3::empty();
        for g in &glass {
            glass_bounds.extend(&g.bounds());
        }
        let p = found[0];
        let z0 = p.centre[2] - p.height / 2.0;
        let z1 = p.centre[2] + p.height / 2.0;
        assert!(z0 >= glass_bounds.min[2] - 1e-6, "the pane starts below the glass it reports: {z0} vs {}", glass_bounds.min[2]);
        assert!(z1 <= glass_bounds.max[2] + 1e-6, "the pane ends above the glass it reports: {z1} vs {}", glass_bounds.max[2]);
        let u0 = p.centre[0] - p.width / 2.0;
        let u1 = p.centre[0] + p.width / 2.0;
        assert!(u0 >= glass_bounds.min[0] - 1e-6 && u1 <= glass_bounds.max[0] + 1e-6, "the pane is wider than the glass it reports");
        let scene = scene_with(&m, o);
        let hit = probe(&scene, cadcraft_geom::Vec3::new(p.centre[0], p.centre[1], p.centre[2]));
        assert_eq!(hit.map(|h| h.part).as_deref(), Some("glass"), "the pane's centre probes the glass");
    }

    /// The spec's other half: nothing in the leaf's lower half answers `glass`. Both the glass plane
    /// and the leaf's own plane are probed there.
    #[test]
    fn the_lower_half_of_a_half_glazed_leaf_answers_no_glass() {
        let m = model();
        let mut o = opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0);
        with_leaf(&mut o, LeafKind::HalfGlazed);
        let Some(leaf) = leaf_boxes(&m, &o).first().copied() else {
            panic!("the half-glazed leaf has a leaf box");
        };
        let scene = scene_with(&m, o);
        let middle = leaf.centre[2];
        assert!(middle > 0.0, "the leaf's middle sits above the floor: {middle}");
        for z in [middle / 2.0, middle * 0.75, middle - 1e-4] {
            let hit = probe(&scene, cadcraft_geom::Vec3::new(leaf.centre[0], leaf.centre[1], z));
            assert_ne!(hit.map(|h| h.part).as_deref(), Some("glass"), "the leaf's lower half probes glass at z {z}");
        }
    }

    /// A half-glazed leaf's pane is exactly the upper half of the pane a fully glazed leaf reports
    /// on the same fixture: the same width, the same top, half the height.
    #[test]
    fn a_half_glazed_pane_is_the_upper_half_of_a_glazed_leaves_pane() {
        let m = model();
        let mut glazed = opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0);
        with_leaf(&mut glazed, LeafKind::Glazed);
        let mut half = opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0);
        with_leaf(&mut half, LeafKind::HalfGlazed);
        let (g, h) = (panes(&m, &glazed), panes(&m, &half));
        assert_eq!(g.len(), 1, "a glazed leaf carries one pane");
        assert_eq!(h.len(), 1, "a half-glazed leaf carries one pane");
        assert!((h[0].width - g[0].width).abs() < 1e-9, "the pane widths agree: {} vs {}", h[0].width, g[0].width);
        assert!((h[0].height - g[0].height / 2.0).abs() < 1e-9, "the half-glazed pane is half the height: {} vs {}", h[0].height, g[0].height / 2.0);
        let g_top = g[0].centre[2] + g[0].height / 2.0;
        let h_top = h[0].centre[2] + h[0].height / 2.0;
        assert!((h_top - g_top).abs() < 1e-9, "both panes end at the glass's top: {h_top} vs {g_top}");
        assert!(h[0].centre[2] > h_top - h[0].height, "the half-glazed pane sits in the upper half");
    }

    /// A kind that carries no leaf and no glass never reports a pane, however its type fields are
    /// filled in: a glazed door type on a niche is not glass.
    #[test]
    fn a_glazed_door_type_on_a_kind_without_a_leaf_reports_no_pane() {
        let m = model();
        let mut niche = opening(OpeningKind::Niche, "niche", 0.6, 0.9, 1.0);
        niche.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::HalfGlazed, ..DoorType::default() });
        assert!(panes(&m, &niche).is_empty(), "a niche has no glass to report");
        niche.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::Glazed, ..DoorType::default() });
        assert!(panes(&m, &niche).is_empty(), "a niche has no glass to report");
        let mut cased = opening(OpeningKind::CasedOpening, "cased", 0.9, 2.1, 0.0);
        cased.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::HalfGlazed, ..DoorType::default() });
        assert!(panes(&m, &cased).is_empty(), "a cased opening has no leaf to glaze");
        // A door of the same fixture still reports its pane.
        let mut door = opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0);
        with_leaf(&mut door, LeafKind::HalfGlazed);
        assert_eq!(panes(&m, &door).len(), 1, "a half-glazed door still reports its pane");
    }

    /// A half-glazed door reports nothing without a usable host or with hostile numbers, and always
    /// reports the same list when called twice on the same model: the leaf kind must never be a way
    /// past `panes`'s refusals.
    #[test]
    fn a_half_glazed_leaf_reports_nothing_without_a_usable_host() {
        let m = model();
        let half = |o: Opening| {
            let mut o = o;
            with_leaf(&mut o, LeafKind::HalfGlazed);
            o
        };
        let sane = half(opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0));
        assert!(panes(&m, &half(Opening { host: ArchId(99), ..sane.clone() })).is_empty(), "a pane on a missing wall");
        let collapsed = ArchModel::default();
        assert!(panes(&collapsed, &sane).is_empty(), "a point-length wall has no direction");
        for hostile in [f64::NAN, f64::INFINITY, 0.0] {
            assert!(panes(&m, &half(Opening { width: hostile, ..sane.clone() })).is_empty(), "the width {hostile} has no pane");
            assert!(panes(&m, &half(Opening { height: hostile, ..sane.clone() })).is_empty(), "the height {hostile} has no pane");
        }
        assert!(panes(&m, &half(Opening { sill: f64::NAN, ..sane.clone() })).is_empty(), "a non-finite sill has no pane");
        // The answer is a pure function of the model and the opening.
        let first = panes(&m, &sane);
        let again = panes(&m, &sane);
        assert_eq!(first, again, "`panes` is deterministic");
        assert_eq!(first, panes(&m.clone(), &sane), "`panes` reads no session state");
        assert!(!first.is_empty(), "a sane half-glazed door reports its pane");
    }

    /// A projecting window with a width so narrow that the side panels would consume the entire
    /// width (leaving no room for a centre panel) must not panic or produce invalid panes.
    /// It should either report no panes (falling back to flat glass which might also be empty if
    /// the projection is invalid) or report valid finite panes.
    #[test]
    fn a_narrow_projecting_window_does_not_panic() {
        let m = model();
        // Width 0.1 m, depth 0.6 m, angle 45 deg.
        // Run = 0.6 / tan(45) = 0.6. Limit = (0.1 - 0.3) / 2 = negative.
        // The code keeps the original angle. projection_panels might fail or produce degenerate panels.
        let o = projecting_window("bay", 0.6, 45.0, 3);
        let narrow = Opening { width: 0.1, ..o };
        let found = panes(&m, &narrow);
        // We just check that it doesn't panic and that any reported panes are finite.
        for (k, p) in found.iter().enumerate() {
            assert!(p.centre.iter().all(|v| v.is_finite()), "narrow bay pane {k} centre is not finite");
            assert!(p.width.is_finite() && p.height.is_finite(), "narrow bay pane {k} size is not finite");
            assert!(p.width >= 0.0 && p.height >= 0.0, "narrow bay pane {k} has negative size");
        }
    }

    /// A projecting window with a huge depth should not cause numerical overflow or invalid panes.
    #[test]
    fn a_huge_depth_projecting_window_is_stable() {
        let m = model();
        let o = projecting_window("bay", 1e9, 45.0, 3);
        let found = panes(&m, &o);
        for (k, p) in found.iter().enumerate() {
            assert!(p.centre.iter().all(|v| v.is_finite()), "huge depth bay pane {k} centre is not finite");
            assert!(p.width.is_finite() && p.height.is_finite(), "huge depth bay pane {k} size is not finite");
            assert!(p.width >= 0.0 && p.height >= 0.0, "huge depth bay pane {k} has negative size");
        }
    }

    /// A projecting window with NaN or Infinite values in its type fields (depth, angle) should
    /// not panic. The `projection_spec` function handles non-finite values by using defaults or
    /// returning None, leading to a fallback or empty list.
    #[test]
    fn projecting_window_with_non_finite_type_fields_is_stable() {
        let m = model();
        let cases = [
            ("nan depth", f64::NAN, 45.0),
            ("inf depth", f64::INFINITY, 45.0),
            ("nan angle", 0.6, f64::NAN),
            ("inf angle", 0.6, f64::INFINITY),
            ("neg angle", 0.6, -45.0),
        ];
        for (name, depth, angle) in cases {
            let o = projecting_window("bay", depth, angle, 3);
            let found = panes(&m, &o);
            for (k, p) in found.iter().enumerate() {
                assert!(p.centre.iter().all(|v| v.is_finite()), "{name}: pane {k} centre is not finite");
                assert!(p.width.is_finite() && p.height.is_finite(), "{name}: pane {k} size is not finite");
                assert!(p.width >= 0.0 && p.height >= 0.0, "{name}: pane {k} has negative size");
            }
        }
    }

    /// `panes` and `leaf_boxes` must return empty vectors for openings with non-finite or
    /// non-positive dimensions (width, height, sill, offset) rather than producing invalid
    /// geometry or panicking.
    #[test]
    fn panes_and_leaf_boxes_are_empty_for_hostile_dimensions() {
        let m = model();
        let hostile_cases = [
            ("nan width", Opening { width: f64::NAN, ..opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0) }),
            ("inf width", Opening { width: f64::INFINITY, ..opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0) }),
            ("zero width", Opening { width: 0.0, ..opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0) }),
            ("nan height", Opening { height: f64::NAN, ..opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0) }),
            ("inf height", Opening { height: f64::INFINITY, ..opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0) }),
            ("zero height", Opening { height: 0.0, ..opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0) }),
            ("nan sill", Opening { sill: f64::NAN, ..opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0) }),
            ("inf sill", Opening { sill: f64::INFINITY, ..opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0) }),
            ("nan offset", Opening { offset: f64::NAN, ..opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0) }),
            ("inf offset", Opening { offset: f64::INFINITY, ..opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0) }),
        ];

        for (name, o) in hostile_cases {
            assert!(panes(&m, &o).is_empty(), "{name} must not report panes");
            assert!(leaf_boxes(&m, &o).is_empty(), "{name} must not report leaf boxes");
        }
    }

    /// A half-glazed door reports exactly one pane in the upper half of its leaf.
    /// The pane's centre must probe `glass` in the built scene.
    #[test]
    fn half_glazed_door_reports_one_pane_in_upper_half() {
        let m = model();
        let mut o = opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0);
        o.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::HalfGlazed, ..DoorType::default() });

        let found = panes(&m, &o);
        assert_eq!(found.len(), 1, "a half-glazed door carries one pane");
        let pane = found[0];

        // Verify the pane is in the upper half
        let leaf = leaf_boxes(&m, &o).first().copied().expect("a half-glazed door has a leaf");
        let leaf_mid_z = leaf.centre[2];
        let pane_mid_z = pane.centre[2];

        assert!(pane_mid_z > leaf_mid_z, "pane centre {} should be above leaf centre {}", pane_mid_z, leaf_mid_z);
        assert!(pane.height > 0.0, "pane height should be positive");

        // Probe the pane centre to ensure it hits glass
        let scene = scene_with(&m, o);
        let hit = probe(&scene, cadcraft_geom::Vec3::new(pane.centre[0], pane.centre[1], pane.centre[2]));
        assert_eq!(hit.map(|h| h.part).as_deref(), Some("glass"), "pane centre should probe glass");
    }

    fn model_020() -> ArchModel {
        let mut m = ArchModel::default();
        m.walls.push(Wall {
            id: ArchId(1),
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.2,
            height: 2.5,
            ..Default::default()
        });
        m
    }

    fn projecting_window_020(name: &str, width: f64, depth: f64, side_angle: f64, sashes: u8) -> Opening {
        let from_table = match type_for_style(OpeningKind::Window, name, width) {
            Some(OpeningType::Window(w)) => w,
            _ => WindowType::default(),
        };
        Opening {
            id: ArchId(101),
            host: ArchId(1),
            offset: 2.0,
            width,
            height: 1.5,
            sill: 0.75,
            frame_width: 0.05,
            frame_depth: 0.1,
            style: name.to_string(),
            kind: OpeningKind::Window,
            window_type: Some(WindowType {
                operation: from_table.operation,
                projection: from_table.projection,
                projection_depth: depth,
                side_angle,
                sashes,
                ..WindowType::default()
            }),
            ..Default::default()
        }
    }

    fn projecting_glass(o: &Opening, m: &ArchModel) -> Vec<crate::mesh::Mesh> {
        let spec = projection_spec(o).unwrap_or_default();
        crate::projecting::projecting_meshes(o, Some(&m.walls[0]), &spec, 0.0, None)
            .into_iter()
            .filter(|mesh| mesh.material == "window-glass")
            .collect()
    }

    /// Does a reported pane centre sit in the glass, or within one millimetre of it? A pane centre is
    /// on the glass sheet, so the eight nearby points cover an edge-grazing centre.
    fn pane_is_inside_or_within_one_mm_of_glass(p: &Pane, glass: &[crate::mesh::Mesh]) -> bool {
        let tangent = [p.normal[1], -p.normal[0], 0.0];
        let step = 1e-3;
        let candidates = [
            [p.centre[0], p.centre[1], p.centre[2]],
            [p.centre[0] + tangent[0] * step, p.centre[1] + tangent[1] * step, p.centre[2]],
            [p.centre[0] - tangent[0] * step, p.centre[1] - tangent[1] * step, p.centre[2]],
            [p.centre[0], p.centre[1], p.centre[2] + step],
            [p.centre[0], p.centre[1], p.centre[2] - step],
            [p.centre[0] + tangent[0] * step, p.centre[1] + tangent[1] * step, p.centre[2] + step],
            [p.centre[0] + tangent[0] * step, p.centre[1] + tangent[1] * step, p.centre[2] - step],
            [p.centre[0] - tangent[0] * step, p.centre[1] - tangent[1] * step, p.centre[2] + step],
            [p.centre[0] - tangent[0] * step, p.centre[1] - tangent[1] * step, p.centre[2] - step],
        ];
        candidates.into_iter().any(|c| {
            let point = cadcraft_geom::Vec3::new(c[0], c[1], c[2]);
            glass.iter().any(|mesh| crate::probe::part_of(mesh) == "glass" && crate::probe::probe_mesh(mesh, point))
        })
    }

    #[test]
    fn every_reported_pane_centre_is_inside_built_glass() {
        let m = model_020();
        for (name, width, depth, side_angle, sashes) in
            [("bay", 1.2f64, 0.6, 60.0, 3u8), ("bay", 2.0, 0.6, 60.0, 3), ("box", 1.2, 0.5, 90.0, 3), ("bow", 1.2, 0.5, 0.0, 5)]
        {
            let o = projecting_window_020(name, width, depth, side_angle, sashes);
            let found = panes(&m, &o);
            assert!(!found.is_empty(), "{name} {width} reports no panes");
            let glass = projecting_glass(&o, &m);
            assert!(!glass.is_empty(), "{name} {width} builds glass");
            for (k, p) in found.iter().enumerate() {
                assert!(
                    pane_is_inside_or_within_one_mm_of_glass(p, &glass),
                    "{name} {width} pane {k} centre {:?} is not in the built glass",
                    p.centre
                );
            }
        }
    }

    /// A glazed door reports one pane spanning the full height of the leaf.
    /// The pane's centre must probe `glass`.
    /// A projecting pane needs a wall to stand on: an opening whose host is gone, or one on a
    /// point-length wall, reports nothing, while the same window on the fixture's wall still
    /// reports one pane per panel of its projection.
    #[test]
    fn projecting_panes_need_a_usable_host_wall() {
        let m = model();
        let orphan = Opening { host: ArchId(99), ..projecting_window("bay", 0.6, 60.0, 3) };
        assert!(panes(&m, &orphan).is_empty(), "a pane on a missing wall");
        let mut collapsed = m.clone();
        collapsed.walls[0].end = collapsed.walls[0].start;
        assert!(panes(&collapsed, &projecting_window("bay", 0.6, 60.0, 3)).is_empty(), "a point-length wall has no direction");
        for hostile in [f64::NAN, f64::INFINITY] {
            assert!(panes(&m, &Opening { offset: hostile, ..projecting_window("box", 0.5, 90.0, 3) }).is_empty(), "a non-finite offset");
        }
        assert_eq!(panes(&m, &projecting_window("bay", 0.6, 60.0, 3)).len(), 3, "the fixture's bay still carries three panes");
    }

    /// A bow asked for more sashes than an arc can hold keeps [`MAX_BOW_PANELS`]: its pane list is
    /// that long, every pane is finite with a real area, and each stands out of the wall.
    #[test]
    fn a_bow_past_the_panel_cap_reports_the_capped_pane_count() {
        use cadcraft_arch::projection::MAX_BOW_PANELS;
        let m = model();
        let found = panes(&m, &projecting_window("bow", 0.5, 0.0, 200));
        assert_eq!(found.len(), MAX_BOW_PANELS, "the arc is split into at most {MAX_BOW_PANELS} panels");
        for (k, p) in found.iter().enumerate() {
            assert!(p.centre.iter().all(|v| v.is_finite()), "pane {k} centre {:?}", p.centre);
            assert!(p.normal.iter().all(|v| v.is_finite()), "pane {k} normal {:?}", p.normal);
            assert!(p.width.is_finite() && p.width > 0.0, "pane {k} width {}", p.width);
            assert!(p.height.is_finite() && p.height > 0.0, "pane {k} height {}", p.height);
            assert!(p.centre[1] < 0.0, "pane {k} stands out of the exterior face: {:?}", p.centre);
        }
    }

    /// A projecting pane needs a wall to stand on: an opening whose host is gone, or one on a
    /// point-length wall, reports nothing, while the same window on the fixture's wall still
    /// reports one pane per panel of its projection.
    #[test]
    fn projecting_panes_need_a_usable_host_wall() {
        let m = model();
        let orphan = Opening { host: ArchId(99), ..projecting_window("bay", 0.6, 60.0, 3) };
        assert!(panes(&m, &orphan).is_empty(), "a pane on a missing wall");
        let mut collapsed = m.clone();
        collapsed.walls[0].end = collapsed.walls[0].start;
        assert!(panes(&collapsed, &projecting_window("bay", 0.6, 60.0, 3)).is_empty(), "a point-length wall has no direction");
        for hostile in [f64::NAN, f64::INFINITY] {
            assert!(panes(&m, &Opening { offset: hostile, ..projecting_window("box", 0.5, 90.0, 3) }).is_empty(), "a non-finite offset");
        }
        assert_eq!(panes(&m, &projecting_window("bay", 0.6, 60.0, 3)).len(), 3, "the fixture's bay still carries three panes");
    }

    /// A bow asked for more sashes than an arc can hold keeps [`MAX_BOW_PANELS`]: its pane list is
    /// that long, every pane is finite with a real area, and each stands out of the wall.
    #[test]
    fn a_bow_past_the_panel_cap_reports_the_capped_pane_count() {
        use cadcraft_arch::projection::MAX_BOW_PANELS;
        let m = model();
        let found = panes(&m, &projecting_window("bow", 0.5, 0.0, 200));
        assert_eq!(found.len(), MAX_BOW_PANELS, "the arc is split into at most {MAX_BOW_PANELS} panels");
        for (k, p) in found.iter().enumerate() {
            assert!(p.centre.iter().all(|v| v.is_finite()), "pane {k} centre {:?}", p.centre);
            assert!(p.normal.iter().all(|v| v.is_finite()), "pane {k} normal {:?}", p.normal);
            assert!(p.width.is_finite() && p.width > 0.0, "pane {k} width {}", p.width);
            assert!(p.height.is_finite() && p.height > 0.0, "pane {k} height {}", p.height);
            assert!(p.centre[1] < 0.0, "pane {k} stands out of the exterior face: {:?}", p.centre);
        }
    }

    #[test]
    fn glazed_door_reports_full_height_pane() {
        let m = model();
        let mut o = opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0);
        o.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::Glazed, ..DoorType::default() });

        let found = panes(&m, &o);
        assert_eq!(found.len(), 1, "a glazed door carries one pane");
        let pane = found[0];

        let leaf = leaf_boxes(&m, &o).first().copied().expect("a glazed door has a leaf");
        let leaf_mid_z = leaf.centre[2];
        let pane_mid_z = pane.centre[2];

        // The pane should be roughly centered on the leaf
        assert!((pane_mid_z - leaf_mid_z).abs() < 1e-3, "pane centre {} should be near leaf centre {}", pane_mid_z, leaf_mid_z);

        // Probe the pane centre to ensure it hits glass
        let scene = scene_with(&m, o);
        let hit = probe(&scene, cadcraft_geom::Vec3::new(pane.centre[0], pane.centre[1], pane.centre[2]));
        assert_eq!(hit.map(|h| h.part).as_deref(), Some("glass"), "pane centre should probe glass");
    }
}
