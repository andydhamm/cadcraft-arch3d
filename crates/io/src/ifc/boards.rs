//! The trim of walls, the panelling of rooms and the beams under their ceilings, and one `IfcMember` per piece of
//! the frame: a wall's, a room's floor and ceiling, a level's and a roof's.
//!
//! glTF and OBJ hold every piece of a frame merged, as before; only the IFC export takes them apart, one member per
//! [`Member`], each with its own tag, its size, its length and a shape it shares with the pieces that are the same.

use std::collections::BTreeMap;

use super::guid::global_id;
use super::{Ctx, geometry};
use crate::step::{P, Ref};
use cadcraft_arch::frame::{Framed, Member};
use cadcraft_arch::plan::framing::NOTICE;
use cadcraft_doc::arch::ArchId;

/// Per mesh of a wall's trim or a room's wainscot one `IfcCovering` (`.CLADDING.`), and per beam under a room's
/// ceiling one `IfcBeam`, each named as in glTF and placed in its object's storey.
pub(super) fn emit(ctx: &mut Ctx) {
    boards(ctx);
    frame(ctx);
}

fn boards(ctx: &mut Ctx) {
    let walls = ctx.model.walls.iter().map(|w| ("walltrim", w.id, w.base_level));
    let rooms = ctx.model.rooms.iter().flat_map(|r| ["wainscot", "ceilingbeam"].map(|k| (k, r.id, r.level)));
    for (kind, id, level) in walls.chain(rooms) {
        for (i, mesh) in ctx.pieces.get(kind, id).to_vec().into_iter().enumerate() {
            let slot = ctx.storey_for(level);
            let name = crate::glb::board_name(&mesh.material, id).unwrap_or_default();
            let (class, ty) = match kind {
                "ceilingbeam" => ("IfcBeam", "BEAM"),
                _ => ("IfcCovering", "CLADDING"),
            };
            let text = [P::str(&name), P::Null, P::Null];
            ctx.element_described(class, &format!("{kind}/{}/{i}", id.0), text, slot, &[mesh], vec![P::Null, P::Enum(ty)]);
        }
    }
}

/// The objects whose frame shows, by the merged mesh of its kind being in the scene, as it was before.
fn hosts(ctx: &Ctx) -> Vec<(Framed, &'static str, ArchId, u32)> {
    let mut out = Vec::new();
    for w in &ctx.model.walls {
        if !ctx.pieces.get("wallframe", w.id).is_empty() {
            out.push((Framed::Wall, "wallframe", w.id, w.base_level));
        }
    }
    for r in &ctx.model.rooms {
        if !ctx.pieces.get("floorframe", r.id).is_empty() {
            out.push((Framed::Floor, "floorframe", r.id, r.level));
        }
        if !ctx.pieces.get("ceilingframe", r.id).is_empty() {
            out.push((Framed::Ceiling, "ceilingframe", r.id, r.level));
        }
    }
    for l in &ctx.model.levels {
        if !ctx.pieces.get("levelframe", ArchId(l.index)).is_empty() {
            out.push((Framed::Level, "levelframe", ArchId(l.index), l.index));
        }
    }
    out
}

/// One `IfcMember` per piece of the frame that shows.
fn frame(ctx: &mut Ctx) {
    for (framed, kind, id, level) in hosts(ctx) {
        let members = match framed {
            Framed::Wall => ctx.frame.wall(id),
            Framed::Floor => ctx.frame.floor(id),
            Framed::Ceiling => ctx.frame.ceiling(id),
            Framed::Level => ctx.frame.loose_floor(level),
            // Those of a roof and of a dormer are parts of it (roofs.rs).
            Framed::Roof | Framed::Dormer => None,
        };
        let Some(members) = members else { continue };
        let members = members.to_vec();
        let slot = ctx.storey_for(level);
        for product in piece_members(ctx, kind, framed, id, slot, &members) {
            ctx.contain(slot, product);
        }
    }
}

/// One `IfcMember` for each piece of `members`: named as its mesh is named in glTF, tagged with its own key, its
/// size as its `ObjectType`, its length among the quantities of the pieces that are as long, and its shape held once
/// for every piece that is the same. Returns the products, in order: the caller says what they are in.
pub(super) fn piece_members(ctx: &mut Ctx, kind: &'static str, framed: Framed, object: ArchId, slot: usize, members: &[Member]) -> Vec<Ref> {
    let (plain, trusses) = piece_members_with_trusses(ctx, kind, framed, object, slot, members);
    let mut out = plain;
    out.extend(trusses.into_iter().flat_map(|group| group.refs));
    out
}

/// The pieces of one truss, ready for an `IfcElementAssembly`.
#[derive(Clone, Debug)]
pub(super) struct TrussGroup {
    /// The truss id, as the assembly's `Tag`.
    pub tag: String,
    /// The truss kind's label, as the assembly's `ObjectType`.
    pub object_type: String,
    /// The `IfcMember` products of the pieces, in the order the pieces were laid out.
    pub refs: Vec<Ref>,
}

/// Like [`piece_members`], but pieces of a truss are left out of the returned list and grouped for one assembly each.
pub(super) fn piece_members_with_trusses(
    ctx: &mut Ctx,
    kind: &'static str,
    framed: Framed,
    object: ArchId,
    slot: usize,
    members: &[Member],
) -> (Vec<Ref>, Vec<TrussGroup>) {
    let z0 = ctx.storeys.get(slot).map_or(0.0, |s| s.elevation);
    // The kind of truss is the roof's own setting: a piece names the truss it is part of, not its kind.
    let kind_label = ctx
        .model
        .roof(object)
        .and_then(|r| r.framing.as_deref())
        .and_then(|f| f.truss_kind.as_ref())
        .map_or_else(|| "truss".to_string(), |k| k.label().to_string());
    let mut plain: Vec<Ref> = Vec::with_capacity(members.len());
    let mut trusses: BTreeMap<String, TrussGroup> = BTreeMap::new();
    for m in members {
        let mesh = cadcraft_arch3d::boards::member_mesh(z0, m);
        if mesh.indices.is_empty() {
            continue;
        }
        let Some(local) = geometry::local(&mesh, z0, cadcraft_arch3d::boards::member_run(m)) else { continue };
        let Some(body) = ctx.mapped_piece_body(&local) else { continue };
        let name = crate::glb::board_name(&mesh.material, object).unwrap_or_default();
        let tag = m.key.to_string();
        let key = format!("{kind}/{}/{tag}", object.0);
        let ty = m.key.role.ifc_type(framed);
        let placement = ctx.placement_in_storey(slot);
        let product = ctx.w.add(
            "IfcMember",
            vec![
                P::str(global_id(&key)),
                P::Null,
                P::str(name),
                P::str(NOTICE),
                P::str(m.size.to_string()),
                P::Ref(placement),
                P::Ref(body),
                P::str(tag),
                P::Enum(ty),
            ],
        );
        ctx.member_lengths.entry(format!("{:.4}", m.length)).or_default().push(product);
        if let Some(truss) = &m.truss {
            let tag = truss.to_string();
            let group = trusses.entry(tag.clone()).or_insert_with(|| TrussGroup { object_type: kind_label.clone(), tag, refs: Vec::new() });
            group.refs.push(product);
        } else {
            plain.push(product);
        }
    }
    (plain, trusses.into_values().collect())
}

/// One `IfcElementAssembly` per truss, aggregating its `IfcMember` pieces. Returns the assemblies, in truss-id order.
pub(super) fn truss_assemblies(ctx: &mut Ctx, object: ArchId, slot: usize, groups: Vec<TrussGroup>) -> Vec<Ref> {
    let mut out: Vec<Ref> = Vec::with_capacity(groups.len());
    for group in groups {
        let name = format!("roof-r{}-truss", object.0);
        let key = format!("truss/{}/{}", object.0, group.tag);
        let tag = group.tag.clone();
        let placement = ctx.placement_in_storey(slot);
        let assembly = ctx.w.add(
            "IfcElementAssembly",
            vec![
                P::str(global_id(&key)),
                P::Null,
                P::str(name),
                P::str(NOTICE),
                P::str(group.object_type),
                P::Null,
                P::Ref(placement),
                P::Null,
                P::str(&tag),
                P::Enum("FACTORY"),
                P::Enum("TRUSS"),
            ],
        );
        let rel = format!("rel/aggregates/truss/{}/{}/pieces", object.0, tag);
        ctx.rel("IfcRelAggregates", &rel, vec![P::Ref(assembly), P::refs(&group.refs)]);
        out.push(assembly);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{IfcOptions, write_model};
    use cadcraft_arch::plan::framing::NOTICE;
    use cadcraft_arch3d::Scene3d;
    use cadcraft_doc::arch::{ArchModel, CeilingBeams, Opening, OpeningTrim, Room, RoomType, Wainscot, Wall, WallTrim};
    use cadcraft_geom::Vec2;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn boards_are_exported_under_their_own_names_and_an_openings_stay_with_it() {
        let mut m = ArchModel::default();
        let c = [(-0.1, -0.1), (4.1, -0.1), (4.1, 3.1), (-0.1, 3.1)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            let mut w = Wall::new(c[i], c[(i + 1) % 4], 0.2);
            w.trim = Some(WallTrim { frieze: 0.2, material: Some("wood".into()), ..Default::default() });
            m.push_wall(w);
        }
        m.push_opening(Opening { offset: 2.0, trim: Some(OpeningTrim::default()), ..Default::default() });
        m.rooms.push(Room {
            polygon: [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)].map(|(x, y)| Vec2::new(x, y)).to_vec(),
            room_type: RoomType::Dining,
            wainscot: Some(Wainscot::default()),
            ceiling_beams: Some(CeilingBeams::default()),
            ..Default::default()
        });
        let scene = Scene3d::build(&m);
        let text = write_model(&m, &scene, &IfcOptions::default());
        let names = crate::glb::node_names(&scene);
        for (name, class) in [("wall-w0-trim-frieze", "IFCCOVERING("), ("wainscot-r0-rail", "IFCCOVERING("), ("ceiling-r0-beam", "IFCBEAM(")] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
            assert!(text.lines().any(|l| l.contains(&format!("'{name}'")) && l.contains(class)), "{name}");
        }
        assert!(names.iter().any(|n| n == "door-trim-left-o0"), "{names:?}");
        assert_eq!(text.matches("=IFCDOOR(").count(), 1);
    }

    /// A dormer's frame is taken apart as the roof's is.
    #[test]
    fn every_piece_of_a_dormer_is_a_member_with_its_own_tag() {
        use cadcraft_doc::arch::{Dormer, DormerKind, FrameSettings, Roof, RoofShape, RoofStyle};
        let mut m = ArchModel { frame: Some(FrameSettings { enabled: true, whole: true, ..Default::default() }), ..Default::default() };
        let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)].map(|(x, y)| Vec2::new(x, y));
        (0..4).for_each(|i| drop(m.push_wall(Wall { height: 2.7, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) })));
        let shape = RoofShape { style: RoofStyle::Gable, ..Default::default() };
        let wish = Roof { shape, pitch_rise: 12.0, pitch_run: 12.0, overhang: 0.4, thickness: 0.25, ..Default::default() };
        m.push_roof(cadcraft_arch::roof::build_roof(&m, 0, &wish).unwrap());
        let size = Dormer { width: 1.6, wall_height: 0.7, pitch: 6.0, window_height: 0.5, ..Dormer::of(DormerKind::Gable) };
        let id = m.push_dormer(Dormer { at: Vec2::new(4.0, 1.0), ..size });
        let house = cadcraft_arch::frame::HouseFrame::make(&m, None);
        let pieces = house.dormer(id).unwrap();
        assert!(pieces.len() > 4, "{}", pieces.len());
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        for p in pieces.iter() {
            let of: Vec<&str> = text.lines().filter(|l| l.contains("IFCMEMBER(") && l.contains(&format!("'{}'", p.key))).collect();
            assert!(of.len() == 1 && of[0].contains(NOTICE), "{}: {of:?}", p.key);
        }
    }

    /// The pieces of a roof and of a ceiling under it, by the names glTF gives them.
    #[test]
    fn rafters_and_ceiling_joists_are_members_of_their_own() {
        let mut m =
            ArchModel { frame: Some(cadcraft_doc::arch::FrameSettings { enabled: true, whole: true, ..Default::default() }), ..Default::default() };
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        (0..4).for_each(|i| drop(m.push_wall(Wall { height: 2.7, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) })));
        let polygon = [(0.1, 0.1), (7.9, 0.1), (7.9, 5.9), (0.1, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { polygon, ceiling_height: Some(2.4), ..Default::default() });
        let shape = cadcraft_doc::arch::RoofShape { style: cadcraft_doc::arch::RoofStyle::Gable, ..Default::default() };
        let wish = cadcraft_doc::arch::Roof { shape, pitch_rise: 6.0, pitch_run: 12.0, overhang: 0.4, thickness: 0.25, ..Default::default() };
        let roof = cadcraft_arch::roof::build_roof(&m, 0, &wish).unwrap();
        m.push_roof(roof);
        let scene = Scene3d::build(&m);
        let text = write_model(&m, &scene, &IfcOptions::default());
        let names = crate::glb::node_names(&scene);
        for name in [
            "roof-r0-frame-rafter",
            "roof-r0-frame-ridge",
            "roof-r0-frame-tie",
            "roof-r0-frame-lookout",
            "ceiling-r0-frame-joist",
            "ceiling-r0-frame-ledger",
        ] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
            let line = text.lines().find(|l| l.contains(&format!("'{name}'"))).unwrap_or_default();
            assert!(line.contains("IFCMEMBER(") && line.contains("'Drawing aid. Sizes are not calculated.'"), "{line}");
        }
        // The other formats say it once, and none does of the finished house.
        let glb = |s: &Scene3d| String::from_utf8_lossy(&crate::glb::write(s)).matches("Sizes are not calculated").count();
        let obj = |s: &Scene3d| crate::obj::write_obj(s, "x.mtl").matches("# Drawing aid. Sizes are not calculated.").count();
        assert_eq!((glb(&scene), obj(&scene)), (1, 1));
        m.frame = None;
        let bare = Scene3d::build(&m);
        assert_eq!((glb(&bare), obj(&bare)), (0, 0));
        assert!(!write_model(&m, &bare, &IfcOptions::default()).contains("Drawing aid"));
    }

    /// A house of framed walls with no openings, so every stud of a wall is one and the same piece.
    fn house() -> ArchModel {
        let mut m = ArchModel::default();
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        (0..4).for_each(|i| drop(m.push_wall(Wall { height: 2.7, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) })));
        m.frame = Some(cadcraft_doc::arch::FrameSettings { enabled: true, whole: true, ..Default::default() });
        m
    }

    fn export(m: &ArchModel) -> String {
        write_model(m, &Scene3d::build(m), &IfcOptions { timestamp: 1_793_556_000, file_name: "t.ifc".into(), ..Default::default() })
    }

    /// A parameter list split at its top-level commas (quotes and parentheses respected).
    fn split(raw: &str) -> Vec<String> {
        let (mut out, mut cur, mut depth, mut quoted) = (Vec::new(), String::new(), 0i32, false);
        for c in raw.chars() {
            match c {
                '\'' => quoted = !quoted,
                '(' if !quoted => depth += 1,
                ')' if !quoted => depth -= 1,
                ',' if !quoted && depth == 0 => {
                    out.push(std::mem::take(&mut cur));
                    continue;
                }
                _ => {}
            }
            cur.push(c);
        }
        // The last parameter is not followed by a comma.
        if !cur.trim().is_empty() {
            out.push(cur);
        }
        out
    }

    /// (entity, parameters) by instance number, from the DATA section. The writer breaks a long entity over more
    /// than one line, so every line without its `#` belongs to the instance before it.
    fn instances(text: &str) -> BTreeMap<u32, (String, Vec<String>)> {
        let mut raw: BTreeMap<u32, (String, String)> = BTreeMap::new();
        let mut last: Option<u32> = None;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix('#') {
                let (n, body) = rest.split_once('=').unwrap_or_default();
                let (name, params) = body.split_once('(').unwrap_or_default();
                let n = n.parse().unwrap_or(0);
                raw.insert(n, (name.to_string(), params.to_string()));
                last = Some(n);
            } else if let Some((_, tail)) = last.and_then(|n| raw.get_mut(&n)) {
                tail.push_str(line);
            }
        }
        raw.into_iter()
            .map(|(n, (name, params))| {
                let trimmed = params.trim_end();
                (n, (name, split(trimmed.strip_suffix(");").unwrap_or(trimmed))))
            })
            .collect()
    }

    /// The references in a parameter.
    fn refs(p: &str) -> Vec<u32> {
        let b = p.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        let mut quoted = false;
        while i < b.len() {
            if b[i] == b'\'' {
                quoted = !quoted;
            } else if !quoted && b[i] == b'#' {
                let start = i + 1;
                i = start;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                out.push(p[start..i].parse().unwrap_or(0));
                continue;
            }
            i += 1;
        }
        out
    }

    /// The `IfcMember` products: (instance, parameters).
    fn members(inst: &BTreeMap<u32, (String, Vec<String>)>) -> Vec<(u32, &Vec<String>)> {
        inst.iter().filter(|(_, (e, _))| e == "IFCMEMBER").map(|(n, (_, p))| (*n, p)).collect()
    }

    #[test]
    fn every_piece_is_a_member_with_its_own_tag() {
        let text = export(&house());
        let inst = instances(&text);
        let pieces = members(&inst);
        assert!(pieces.len() > 4, "{} pieces: {text}", pieces.len());
        let tags: BTreeSet<&String> = pieces.iter().map(|(_, p)| &p[7]).collect();
        assert_eq!(tags.len(), pieces.len(), "every piece has a tag of its own");
        for (_, p) in &pieces {
            assert!(p[7].contains('/'), "the tag is the member's key: {}", p[7]);
            assert_eq!(p[3], format!("'{NOTICE}'"), "every piece says it is a drawing aid: {}", p[3]);
            assert!(p[4] != "$", "every piece names its size: {}", p[4]);
            assert!(p[8] != "$", "every piece has a predefined type: {}", p[8]);
        }
        // Every tag names the object it belongs to and the role it plays in it.
        for (_, p) in &pieces {
            let tag = p[7].trim_matches('\'');
            let object = tag.split('/').next().unwrap_or_default();
            let named = object.starts_with('w') || object.starts_with('r') || object.starts_with("level") || object.starts_with("roof");
            assert!(named, "the tag names its object: {}", tag);
        }
    }

    #[test]
    fn equal_pieces_share_one_shape() {
        let text = export(&house());
        let inst = instances(&text);
        let shape = |inst: &BTreeMap<u32, (String, Vec<String>)>, p: &Vec<String>| {
            let body = refs(&p[6]).first().copied().expect("a piece has a body");
            assert_eq!(inst[&body].0, "IFCPRODUCTDEFINITIONSHAPE");
            let rep = refs(&inst[&body].1[2]).first().copied().expect("a body has a representation");
            assert_eq!((inst[&rep].0.as_str(), inst[&rep].1[2].as_str()), ("IFCSHAPEREPRESENTATION", "'MappedRepresentation'"));
            let mapped = refs(&inst[&rep].1[3]).first().copied().expect("a representation has a mapped item");
            assert_eq!(inst[&mapped].0, "IFCMAPPEDITEM");
            let map = refs(&inst[&mapped].1[0]).first().copied().expect("a mapped item has a representation map");
            assert_eq!(inst[&map].0, "IFCREPRESENTATIONMAP");
            assert!(refs(&inst[&mapped].1[0]).contains(&map), "the mapped item places the map");
            refs(&inst[&map].1[1]).first().copied().expect("a representation map has a representation")
        };
        let studs: Vec<&Vec<String>> = members(&inst).into_iter().filter(|(_, p)| p[2] == "'wall-w0-frame-stud'").map(|(_, p)| p).collect();
        assert!(studs.len() > 1, "a wall has more than one stud: {studs:?}");
        let shapes: BTreeSet<u32> = studs.iter().map(|p| shape(&inst, p)).collect();
        assert_eq!(shapes.len(), 1, "the studs of one length hold one shape between them: {shapes:?}");
    }

    #[test]
    fn the_length_is_among_the_quantities() {
        let text = export(&house());
        let inst = instances(&text);
        let quantities: Vec<(u32, &Vec<String>)> =
            inst.iter().filter(|(_, (e, p))| e == "IFCELEMENTQUANTITY" && p[2] == "'Qto_MemberBaseQuantities'").map(|(n, (_, p))| (*n, p)).collect();
        assert!(!quantities.is_empty(), "{text}");
        for (_, p) in &quantities {
            // `IfcElementQuantity`'s sixth attribute is its list of quantities.
            let values = refs(&p[5]);
            assert!(!values.is_empty(), "a quantity set holds its values: {p:?}");
            for v in values {
                assert_eq!(inst[&v].0, "IFCQUANTITYLENGTH");
                assert!(inst[&v].1[3].parse::<f64>().is_ok(), "the length is a number: {}", inst[&v].1[3]);
            }
        }
        // Every set is related to the pieces that are as long, and one length holds more than one piece.
        let rels: Vec<&Vec<String>> = inst.values().filter(|(e, _)| e == "IFCRELDEFINESBYPROPERTIES").map(|(_, p)| p).collect();
        let (mut grouped, mut told) = (0, 0);
        for (set, _) in &quantities {
            let held = rels.iter().find(|p| refs(&p[5]).contains(set)).map_or_else(Vec::new, |p| refs(&p[4]));
            assert!(!held.is_empty() && held.iter().all(|h| inst[h].0 == "IFCMEMBER"), "the set {set} is of members: {held:?}");
            grouped += usize::from(held.len() > 1);
            told += held.len();
        }
        assert_eq!(told, members(&inst).len(), "every piece has its length once");
        assert!(grouped > 0, "one length holds more than one piece: {quantities:?}");
    }

    /// A framed gable house that asks for fink trusses: one room with a flat ceiling under the roof, since a truss is
    /// laid out from its ceiling (its bottom chord stands there) and no room is refused with *there is no room under
    /// it*, which would leave the roof its rafters and no truss to export.
    fn truss_house() -> ArchModel {
        use cadcraft_doc::arch::{FrameSettings, RoofFraming, RoofSystem, TrussKind};

        let mut m = ArchModel { frame: Some(FrameSettings { enabled: true, whole: true, ..Default::default() }), ..Default::default() };
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        (0..4).for_each(|i| drop(m.push_wall(Wall { height: 2.7, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) })));
        let room = [(0.1, 0.1), (7.9, 0.1), (7.9, 5.9), (0.1, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { polygon: room, room_type: RoomType::Living, ceiling_height: Some(2.0), ..Default::default() });
        let shape = cadcraft_doc::arch::RoofShape { style: cadcraft_doc::arch::RoofStyle::Gable, ..Default::default() };
        let wish = cadcraft_doc::arch::Roof {
            shape,
            pitch_rise: 6.0,
            pitch_run: 12.0,
            overhang: 0.4,
            thickness: 0.25,
            framing: Some(Box::new(RoofFraming { system: Some(RoofSystem::Trusses), truss_kind: Some(TrussKind::Fink), ..Default::default() })),
            ..Default::default()
        };
        m.push_roof(cadcraft_arch::roof::build_roof(&m, 0, &wish).unwrap());
        m
    }

    fn assembly_aggregates(inst: &BTreeMap<u32, (String, Vec<String>)>) -> Vec<(u32, &Vec<String>)> {
        inst.iter()
            .filter(|(_, (e, _))| e == "IFCRELAGGREGATES")
            .filter(|(_, (_, p))| refs(&p[4]).first().is_some_and(|r| inst.get(r).is_some_and(|(e, _)| e == "IFCELEMENTASSEMBLY")))
            .map(|(n, (_, p))| (*n, p))
            .collect()
    }

    #[test]
    fn every_truss_is_an_assembly_of_its_own_pieces() {
        use cadcraft_doc::arch::TrussKind;

        let text = export(&truss_house());
        let inst = instances(&text);
        let aggregates = assembly_aggregates(&inst);
        assert!(!aggregates.is_empty(), "no truss assembly: {text}");

        for (_, p) in &aggregates {
            // The relationship runs from the truss's assembly to the pieces that make it up.
            let Some(assembly) = refs(&p[4]).first().copied() else { continue };
            let Some((_, ap)) = inst.get(&assembly) else { continue };
            assert_eq!(ap[2], "'roof-r0-truss'", "{ap:?}");
            assert_eq!(ap[3], format!("'{NOTICE}'"), "{ap:?}");
            assert_eq!(ap[4], format!("'{}'", TrussKind::Fink.label()), "{ap:?}");
            // The tag is the truss's id, as STEP text (a string parameter always carries its quotes).
            assert!(ap[8].starts_with('\'') && ap[8].ends_with('\''), "tag is text: {:?}", ap[8]);
            let tag = ap[8].trim_matches('\'');
            assert!(!tag.is_empty() && tag != "$", "{ap:?}");
            assert!(tag.starts_with(&format!("r{}", 0)), "the tag names the truss of this roof: {tag}");
            assert!(tag.contains("truss"), "the tag names a truss: {tag}");
            assert!(ap.iter().any(|s| s == ".FACTORY."), "{ap:?}");
            assert!(ap.iter().any(|s| s == ".TRUSS."), "{ap:?}");

            let pieces = refs(&p[5]);
            assert!(!pieces.is_empty(), "an assembly has no pieces: {p:?}");
            assert!(pieces.iter().all(|r| inst.get(r).is_some_and(|(e, _)| e == "IFCMEMBER")), "{p:?}");
        }
    }

    #[test]
    fn a_piece_is_in_one_whole_only() {
        let text = export(&truss_house());
        let inst = instances(&text);
        let aggregates = assembly_aggregates(&inst);
        assert!(!aggregates.is_empty(), "no truss assembly: {text}");

        let mut in_assembly: BTreeMap<u32, usize> = BTreeMap::new();
        for (_, p) in &aggregates {
            for piece in refs(&p[5]) {
                *in_assembly.entry(piece).or_default() += 1;
            }
        }
        assert!(!in_assembly.is_empty(), "no piece is in an assembly");

        let contained: BTreeSet<u32> =
            inst.values().filter(|(e, _)| e == "IFCRELCONTAINEDINSPATIALSTRUCTURE").flat_map(|(_, p)| refs(&p[4])).collect();
        let other_aggregates: BTreeSet<u32> = inst
            .values()
            .filter(|(e, _)| e == "IFCRELAGGREGATES")
            .filter(|(_, p)| refs(&p[4]).first().is_none_or(|r| inst.get(r).is_none_or(|(e, _)| e != "IFCELEMENTASSEMBLY")))
            .flat_map(|(_, p)| refs(&p[5]))
            .collect();

        for (piece, count) in in_assembly {
            assert_eq!(count, 1, "piece {piece} is in {count} wholes");
            assert!(!contained.contains(&piece), "piece {piece} is also contained in the storey: {text}");
            assert!(!other_aggregates.contains(&piece), "piece {piece} is also aggregated elsewhere: {text}");
        }
    }
}
