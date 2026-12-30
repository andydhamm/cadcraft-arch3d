//! Save-time proxies for the frame of the house (`S-FRAM-*`), so that a plan opened elsewhere shows it: the pieces a
//! plan cuts and the outlines of the others, their sizes and arrows. Written for the parts whose layers are on, at the
//! level that is shown, and dropped on read while the arch record is present.

use cadcraft_arch::frame::HouseFrame;
use cadcraft_arch::plan::PlanLabel;
use cadcraft_arch::plan::framing::{FrameParts, framing_plan};
use cadcraft_arch::plan::place::text_width;
use cadcraft_doc::Drawing;
use cadcraft_geom::Vec2;
use craft_dxf::Tag;

/// Marker in the `CADCRAFT` xdata of every piece written here.
const MARKER: &str = "CADCRAFT-FRAMING";
/// Most of them, so a pathological count cannot flood a save.
const MOST: usize = 200_000;

fn marked(mut tags: Vec<Tag>, what: &str) -> Vec<Tag> {
    tags.push(Tag::s(1001, crate::dxf_ext::APP));
    tags.push(Tag::s(1000, MARKER));
    tags.push(Tag::s(1000, what));
    tags
}

/// The groups of a TEXT with its middle at `at`.
pub(crate) fn centred_text(text: &str, at: Vec2, height: f64, rotation: f64) -> Vec<Tag> {
    let along = Vec2::from_angle(rotation);
    let from = at - along * (text_width(text, height) / 2.0) - along.perp() * (height / 2.0);
    vec![
        Tag::f(10, from.x),
        Tag::f(20, from.y),
        Tag::f(30, 0.0),
        Tag::f(40, height),
        Tag::s(1, text),
        Tag::f(50, rotation.to_degrees()),
        Tag::s(7, "Standard"),
    ]
}

/// `(entity kind, layer, tags)` for all the plan of the shown level shows of the frame.
pub(crate) fn proxy_framing_entities(d: &Drawing) -> Vec<(String, String, Vec<Tag>)> {
    let parts = FrameParts::of_open(&d.arch, |name| d.layer(name).is_some_and(|l| l.on && !l.frozen)).in_units_of(d);
    if !parts.any() || cadcraft_arch::frame::settings(&d.arch).is_none() {
        return Vec::new();
    }
    let plan = framing_plan(&d.arch, &HouseFrame::make(&d.arch, None), d.arch.plan_level, parts);
    let mut out: Vec<(String, String, Vec<Tag>)> = Vec::with_capacity(plan.lines.len() + plan.fills.len() + plan.labels.len());
    for l in &plan.lines {
        let mut tags = if l.dashed { vec![Tag::s(6, "DASHED")] } else { Vec::new() };
        tags.extend([Tag::f(10, l.a.x), Tag::f(20, l.a.y), Tag::f(11, l.b.x), Tag::f(21, l.b.y)]);
        out.push(("LINE".into(), l.layer.clone(), marked(tags, l.kind.key())));
    }
    for f in &plan.fills {
        let mut tags = vec![Tag::i(90, i64::try_from(f.ring.len()).unwrap_or_default()), Tag::i(70, 1)];
        tags.extend(f.ring.iter().flat_map(|p| [Tag::f(10, p.x), Tag::f(20, p.y)]));
        out.push(("LWPOLYLINE".into(), f.layer.clone(), marked(tags, f.role.word())));
    }
    let text = |l: &PlanLabel| ("TEXT".into(), l.layer.clone(), marked(centred_text(&l.text, l.at, l.height, l.rotation), l.kind.key()));
    out.extend(plan.labels.iter().map(text));
    out.truncate(MOST);
    out
}

/// Whether any of `proxies` is dashed (the save then needs a `DASHED` linetype).
pub(crate) fn needs_dashed(proxies: &[(String, String, Vec<Tag>)]) -> bool {
    proxies.iter().any(|(_, _, t)| t.first().is_some_and(|t| t.code == 6))
}

/// Whether the xdata of an entity marks it as written here.
pub(crate) fn is_framing_proxy(tags: &[Tag]) -> bool {
    crate::dxf_ext::xdata(tags, crate::dxf_ext::APP).iter().any(|t| t.code == 1000 && t.str().trim() == MARKER)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_doc::arch::{
        FRAME_LAYERS, FrameSettings, LAYER_FRAME_FLOOR, LAYER_FRAME_LABEL, LAYER_FRAME_ROOF, LAYER_FRAME_WALL, Opening, OpeningKind, Room, RoomType,
        Wall,
    };

    fn house() -> Drawing {
        let mut d = Drawing::new_metric();
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        for k in 0..4 {
            d.arch.push_wall(Wall::new(c[k], c[(k + 1) % 4], 0.2));
        }
        let host = d.arch.walls[0].id;
        d.arch.push_opening(Opening { host, offset: 4.0, width: 1.5, height: 1.2, sill: 0.9, kind: OpeningKind::Window, ..Default::default() });
        let polygon = [(0.1, 0.1), (7.9, 0.1), (7.9, 5.9), (0.1, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        d.arch.push_room(Room { polygon, room_type: RoomType::Living, ..Default::default() });
        d.arch.frame = Some(FrameSettings { enabled: true, ..Default::default() });
        for name in FRAME_LAYERS {
            d.ensure_layer(name);
        }
        d
    }

    #[test]
    fn the_pieces_go_out_on_the_layers_that_are_on_and_come_back_as_the_model_alone() {
        let mut d = house();
        d.linetypes.retain(|l| !l.name.eq_ignore_ascii_case("DASHED"));
        let all = proxy_framing_entities(&d);
        let on = |list: &[(String, String, Vec<Tag>)], kind: &str, layer: &str| list.iter().filter(|e| e.0 == kind && e.1 == layer).count();
        assert!(on(&all, "LWPOLYLINE", LAYER_FRAME_WALL) > 40, "studs");
        assert!(on(&all, "LINE", LAYER_FRAME_FLOOR) > 40 && on(&all, "LINE", LAYER_FRAME_WALL) >= 8, "joists and headers");
        assert!(on(&all, "TEXT", LAYER_FRAME_LABEL) >= 3 && on(&all, "LINE", LAYER_FRAME_ROOF) == 0);
        assert!(all.iter().all(|e| is_framing_proxy(&e.2)) && needs_dashed(&all));
        let text = crate::write_dxf(&d);
        assert!(text.contains("S-FRAM-FLOR") && text.contains("DASHED") && text.contains("Drawing aid. Sizes are not calculated."));
        let back = crate::read_dxf(text.as_bytes()).unwrap();
        assert_eq!((back.model.len(), &back.arch.frame), (d.model.len(), &d.arch.frame));
        // With its layers off nothing of the frame is written, and one more part never changes the others.
        d.layer_mut(LAYER_FRAME_WALL).unwrap().on = false;
        assert!(proxy_framing_entities(&d).iter().all(|e| e.1 != LAYER_FRAME_WALL));
        FRAME_LAYERS.iter().for_each(|l| d.layer_mut(l).unwrap().on = false);
        assert!(proxy_framing_entities(&d).is_empty());
    }
}
