//! Posts and beams in the plan: each post's shafts filled inside its pier (`S-COLS`), each beam's
//! footprint dashed (`S-BEAM`), tagged with their handles. And the frame of the house, on its own layers.

use cadcraft_arch::frame::HouseFrame;
use cadcraft_arch::plan::framing::{FrameParts, framing_plan, is_shaded};
use cadcraft_arch::plan::place::{Spot, text_width};
use cadcraft_arch::plan::{PlanAnnotation, active_view};
use cadcraft_color::{Color, Rgb};
use cadcraft_doc::arch::{PlanKind, beam_handle, post_handle};
use cadcraft_doc::{Drawing, Wall};
use cadcraft_geom::Vec2;

use crate::arch::{arch_layer_skipped, layer_transparency, on_shown_level, push_polyline_with_transparency};
use crate::arch_electrical::dashed_segments;
use crate::{DPrim, DisplayList, Kind};

fn ink_of(d: &Drawing, layer: &str) -> crate::Ink {
    crate::ink(Color::ByLayer, d.layer(layer).map(|l| l.color).unwrap_or(Color::Index(7)), Color::Index(7))
}

/// Append every post and beam of the shown level to `list`.
pub(crate) fn push_framing(d: &Drawing, list: &mut DisplayList, plotting: bool) {
    for b in &d.arch.beams {
        let mut ring = b.outline();
        if ring.len() < 3 || !on_shown_level(d, b.level) || arch_layer_skipped(d, &b.layer, plotting) {
            continue;
        }
        if let Some(first) = ring.first().copied() {
            ring.push(first);
        }
        let ink = ink_of(d, &b.layer);
        for dash in dashed_segments(d, &b.layer, &ring) {
            if dash.len() >= 2 {
                push_polyline_with_transparency(list, beam_handle(b.id), &ink, &dash, layer_transparency(d, &b.layer));
            }
        }
    }
    for p in &d.arch.posts {
        if p.check().is_err() || !on_shown_level(d, p.level) || arch_layer_skipped(d, &p.layer, plotting) {
            continue;
        }
        let ink = ink_of(d, &p.layer);
        let transparency = layer_transparency(d, &p.layer);
        // A pier is drawn as its outline round the filled shafts.
        let open = usize::from(p.parts.pier.is_some());
        for (i, ring) in p.plan_rings().into_iter().enumerate() {
            if i >= open {
                push_fill(list, post_handle(p.id), &ink, &ring, transparency);
            }
            let mut closed = ring;
            if let Some(first) = closed.first().copied() {
                closed.push(first);
            }
            push_polyline_with_transparency(list, post_handle(p.id), &ink, &closed, transparency);
        }
    }
}

/// What a plan of framing fills bearing walls with: between the ink of the studs in them and the paper, light or dark.
const SHADE: Rgb = Rgb(150, 150, 150);

/// The parts of the frame whose layers are there and on.
fn parts_on(d: &Drawing, plotting: bool) -> FrameParts {
    FrameParts::of(|name| d.layer(name).is_some_and(|l| l.on && !l.frozen && (!plotting || l.plot)))
}

/// Whether the plan draws walls as thin lines: in a framing plan, and wherever their studs show in them.
pub(crate) fn thin_walls(d: &Drawing, plotting: bool) -> bool {
    parts_on(d, plotting).walls || active_view(&d.arch).is_some_and(|v| v.kind == PlanKind::Framing)
}

/// The ink a thin wall is filled with, when it is.
pub(crate) fn shade(d: &Drawing, wall: &Wall, plotting: bool) -> Option<crate::Ink> {
    (parts_on(d, plotting).walls && is_shaded(&d.arch, wall)).then(|| crate::ink(Color::True(SHADE), Color::Index(7), Color::Index(7)))
}

/// What the plan shows of the frame of the house; nothing, and nothing is worked out, while its layers are off.
pub(crate) fn frame_plan(d: &Drawing, plotting: bool) -> PlanAnnotation {
    let parts = parts_on(d, plotting);
    if !parts.any() {
        return PlanAnnotation::default();
    }
    framing_plan(&d.arch, &HouseFrame::make(&d.arch, None), d.arch.plan_level, parts)
}

/// Append the frame of the house: its lines and studs, then the sizes over them.
pub(crate) fn push_frame(d: &Drawing, list: &mut DisplayList, plotting: bool) {
    let plan = frame_plan(d, plotting);
    crate::arch_plan::push_plan_lines(d, list, plotting, &plan, false);
    for f in &plan.fills {
        push_fill(list, f.handle, &ink_of(d, &f.layer), &f.ring, layer_transparency(d, &f.layer));
    }
    for l in plan.labels.iter().filter(|l| l.masked) {
        let spot = Spot::new(l.at, Vec2::from_angle(l.rotation), (text_width(&l.text, l.height), l.height * 1.2));
        let before = list.prims.len();
        push_fill(list, l.handle, &ink_of(d, &l.layer), &spot.corners(), 0);
        if let Some(p) = list.prims.get_mut(before) {
            p.kind = Kind::Mask;
        }
    }
    crate::arch_plan::push_plan_labels(d, list, plotting, &plan);
}

fn push_fill(list: &mut DisplayList, handle: cadcraft_doc::Handle, ink: &crate::Ink, ring: &[Vec2], transparency: u8) {
    let tris = crate::triangulate_evenodd(&[ring.to_vec()]);
    if tris.len() < 3 {
        return;
    }
    let start = u32::try_from(list.tris.len()).unwrap_or(u32::MAX);
    for q in &tris {
        list.bounds.add(*q);
        list.tris.push(*q);
    }
    let len = u32::try_from(tris.len()).unwrap_or(u32::MAX);
    list.prims.push(DPrim { handle, color: ink.rgb, aci7: ink.aci7, lw: 0.0, transparency, kind: Kind::Tris, start, len });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, build_arch};
    use cadcraft_doc::arch::{ArchId, Beam, Post};

    #[test]
    fn posts_are_filled_and_beams_dashed_on_their_level_only() {
        let mut d = Drawing::new_metric();
        d.arch.push_post(Post::default());
        d.arch.push_beam(Beam { start: Vec2::ZERO, end: Vec2::new(4.0, 0.0), ..Default::default() });
        d.arch.plan_level = Some(0);
        let list = build_arch(&d, &Options::default(), false);
        let of = |list: &DisplayList, h| list.prims.iter().filter(|p| p.handle == h).map(|p| p.kind).collect::<Vec<_>>();
        assert!(of(&list, post_handle(ArchId(0))).contains(&Kind::Tris), "a post is solid");
        let beam = of(&list, beam_handle(ArchId(0)));
        assert!(beam.len() > 4 && !beam.contains(&Kind::Tris), "a beam is dashes, not a solid or four lines: {}", beam.len());
        d.arch.plan_level = Some(1);
        let list = build_arch(&d, &Options::default(), false);
        assert!(of(&list, post_handle(ArchId(0))).is_empty() && of(&list, beam_handle(ArchId(0))).is_empty());
    }
}
