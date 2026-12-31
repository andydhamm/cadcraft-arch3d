//! Posts and beams in the plan: each post's shafts filled inside its pier (`S-COLS`), each beam's
//! footprint dashed (`S-BEAM`), tagged with their handles. And the frame of the house, on its own layers.

use cadcraft_arch::frame::HouseFrame;
use cadcraft_arch::plan::framing::{FrameParts, framing_plan, is_shaded};
use cadcraft_arch::plan::place::{Spot, text_width};
use cadcraft_arch::plan::{PlanAnnotation, active_view};
use cadcraft_color::{Color, Rgb};
use cadcraft_doc::arch::{FRAME_LAYERS, PlanKind, beam_handle, post_handle};
use cadcraft_doc::{Drawing, Wall};
use cadcraft_geom::Vec2;

use crate::arch::{arch_layer_skipped, layer_transparency, on_layer, on_shown_level, push_polyline_with_transparency};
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
        on_layer(d, list, plotting, &b.layer);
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
        on_layer(d, list, plotting, &p.layer);
    }
}

/// What a plan of framing fills bearing walls with: between the ink of the studs in them and the paper, light or dark.
const SHADE: Rgb = Rgb(150, 150, 150);
/// The ink of a new wall's studs in the framing plan: apart from the layer ink of the existing
/// ones, and dashed as well, so it reads apart in black and white print too. Amber, not blue:
/// at least 3:1 against both the dark theme canvas (34, 40, 47) and paper white (see the test).
const NEW_WORK: Rgb = Rgb(205, 105, 0);

/// Whether a framing plan is open.
fn framing_open(d: &Drawing) -> bool {
    active_view(&d.arch).is_some_and(|v| v.kind == PlanKind::Framing)
}

/// The parts of the frame whose layers are there and on. A house without a frame has none, whatever its layers are
/// called, but for what a framing plan shows of it.
fn parts_on(d: &Drawing, plotting: bool) -> FrameParts {
    if cadcraft_arch::frame::settings(&d.arch).is_none() && !framing_open(d) {
        return FrameParts::default();
    }
    FrameParts::of_open(&d.arch, |name| d.layer(name).is_some_and(|l| l.on && !l.frozen && (!plotting || l.plot))).in_units_of(d)
}

/// Whether the plan draws walls as thin lines: in a framing plan, and wherever their studs show in them.
pub(crate) fn thin_walls(d: &Drawing, plotting: bool) -> bool {
    parts_on(d, plotting).walls || framing_open(d)
}

/// The frame of the house when the plan shows any of it; nothing is worked out while its layers are off.
pub(crate) fn shown_frame(d: &Drawing, plotting: bool) -> Option<HouseFrame> {
    parts_on(d, plotting).any().then(|| HouseFrame::make(&d.arch, None))
}

/// The ink a thin wall is filled with, when it is.
pub(crate) fn shade(d: &Drawing, house: Option<&HouseFrame>, wall: &Wall, plotting: bool) -> Option<crate::Ink> {
    let shaded = parts_on(d, plotting).walls && house.is_some_and(|h| is_shaded(h, wall));
    shaded.then(|| crate::ink(Color::True(SHADE), Color::Index(7), Color::Index(7)))
}

/// What the plan shows of the frame of the house; nothing, and nothing is worked out, while its layers are off.
pub(crate) fn frame_plan(d: &Drawing, house: Option<&HouseFrame>, plotting: bool) -> PlanAnnotation {
    house.map_or_else(PlanAnnotation::default, |h| framing_plan(&d.arch, h, d.arch.plan_level, parts_on(d, plotting)))
}

/// Append the frame of the house: its lines and studs, then the sizes over them.
pub(crate) fn push_frame(d: &Drawing, list: &mut DisplayList, plotting: bool, house: Option<&HouseFrame>) {
    let mut plan = frame_plan(d, house, plotting);
    if plan == PlanAnnotation::default() {
        return;
    }
    let lines = std::mem::take(&mut plan.lines);
    for layer in FRAME_LAYERS {
        let on = PlanAnnotation { lines: lines.iter().filter(|l| l.layer == layer).cloned().collect(), ..Default::default() };
        crate::arch_plan::push_plan_lines(d, list, plotting, &on, false);
    }
    for f in &plan.fills {
        let new_work = f.status == Some(cadcraft_doc::arch::ObjectStatus::New);
        let ink = if new_work { crate::ink(Color::True(NEW_WORK), Color::Index(7), Color::Index(7)) } else { ink_of(d, &f.layer) };
        push_fill(list, f.handle, &ink, &f.ring, layer_transparency(d, &f.layer));
        if new_work {
            // A dashed outline as well as the colour, so new and existing studs read apart
            // in black and white print too.
            let mut ring = f.ring.clone();
            if let Some(first) = ring.first().copied() {
                ring.push(first);
            }
            for dash in dashed_segments(d, &f.layer, &ring) {
                if dash.len() >= 2 {
                    push_polyline_with_transparency(list, f.handle, &ink, &dash, layer_transparency(d, &f.layer));
                }
            }
        }
        on_layer(d, list, plotting, &f.layer);
    }
    for l in plan.labels.iter().filter(|l| l.masked) {
        let spot = Spot::new(l.at, Vec2::from_angle(l.rotation), (text_width(&l.text, l.height), l.height * 1.2));
        let before = list.prims.len();
        push_fill(list, l.handle, &ink_of(d, &l.layer), &spot.corners(), 0);
        if let Some(p) = list.prims.get_mut(before) {
            p.kind = Kind::Mask;
        }
        on_layer(d, list, plotting, &l.layer);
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
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::{Options, build_arch};
    use cadcraft_doc::arch::{ArchId, Beam, FRAMING_PLAN, FrameSettings, LAYER_FRAME_WALL, Post, Room, RoomType, arch_handle, room_handle};

    /// The labels are placed by a table of widths, which must be the font's.
    #[test]
    fn a_text_is_as_wide_as_it_is_placed_for() {
        let all: String = (' '..='~').filter(|c| *c != '%').collect();
        for text in ["Joists 2x10 @ 406", "(3) LVL 1-3/4x11-7/8", "Drawing aid. Sizes are not calculated.", "", all.as_str()] {
            let width = cadcraft_fonts::text_width(&cadcraft_fonts::TextFont::Stroke, text, 0.18, 1.0);
            assert!((width - text_width(text, 0.18)).abs() < 1e-9, "{text}: {width} and {}", text_width(text, 0.18));
        }
    }

    fn framed() -> Drawing {
        let mut d = Drawing::new_metric();
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        for k in 0..4 {
            d.arch.push_wall(Wall { exterior: k != 2, ..Wall::new(c[k], c[(k + 1) % 4], 0.2) });
        }
        let polygon = [(0.1, 0.1), (7.9, 0.1), (7.9, 5.9), (0.1, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        d.arch.push_room(Room { polygon, room_type: RoomType::Living, ..Default::default() });
        d.arch.plan_level = Some(0);
        d
    }

    #[test]
    fn a_plan_is_the_same_with_a_frame_until_a_layer_of_it_is_on() {
        let mut d = framed();
        let list = |d: &Drawing| build_arch(d, &Options::default(), false);
        let plain = list(&d);
        d.arch.frame = Some(FrameSettings { enabled: true, ..Default::default() });
        // Without the layers, and with them off.
        for _ in 0..2 {
            let on = list(&d);
            assert_eq!((on.prims.len(), &on.verts, &on.tris), (plain.prims.len(), &plain.verts, &plain.tris));
            for name in cadcraft_doc::arch::FRAME_LAYERS {
                d.ensure_layer(name);
                d.layer_mut(name).unwrap().on = false;
            }
        }
        d.layer_mut(LAYER_FRAME_WALL).unwrap().on = true;
        let studs = |d: &Drawing| list(d).prims.iter().filter(|p| p.handle == arch_handle(ArchId(0)) && p.kind == Kind::Tris && p.aci7).count();
        assert!(studs(&d) > 15, "each stud is a fill of its own");
        // The wall round them is grey when it bears and has no fill when it does not.
        let fills = |d: &Drawing, id| {
            list(d).prims.iter().filter(|p| p.handle == arch_handle(ArchId(id)) && p.kind == Kind::Tris && p.color == SHADE).count()
        };
        assert_eq!((fills(&d, 0), fills(&d, 2)), (1, 0));
        d.layer_mut(LAYER_FRAME_WALL).unwrap().plot = false;
        let plotted = build_arch(&d, &Options::default(), true);
        assert_eq!((plotted.prims.len(), &plotted.tris), (plain.prims.len(), &plain.tris), "a layer that is not plotted");
    }

    #[test]
    fn the_framing_plan_draws_the_joists_and_their_sizes() {
        let mut d = framed();
        d.arch.frame = Some(FrameSettings { enabled: true, ..Default::default() });
        let view = d.arch.plan_view(FRAMING_PLAN).unwrap().clone();
        for name in cadcraft_arch::plan::layers_in_use(&d.arch, view.kind) {
            d.ensure_layer(&name);
        }
        view.apply_layers(&mut d.layers);
        d.arch.active_plan_view = Some(view.name.clone());
        let plan = frame_plan(&d, shown_frame(&d, false).as_ref(), false);
        assert!(!plan.lines.is_empty() && !plan.labels.is_empty() && !plan.fills.is_empty());
        let list = build_arch(&d, &Options::default(), false);
        let on_room = list.prims.iter().filter(|p| p.handle == room_handle(ArchId(0))).count();
        assert!(on_room > plan.lines.iter().filter(|l| l.handle == room_handle(ArchId(0))).count(), "the lines and the letters");
        // The strokes of the letters stay within the places they were given.
        assert!(list.verts.iter().all(|p| p.is_finite()) && list.bounds.min.y < -0.4, "the notice is under the house");
    }

    #[test]
    #[test]
    fn new_work_ink_is_readable_on_dark_and_paper_grounds() {
        // WCAG relative luminance and contrast ratio, the same measure the accessibility
        // standard uses for text and controls.
        fn luminance(c: Rgb) -> f64 {
            let linear = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * linear(c.0) + 0.7152 * linear(c.1) + 0.0722 * linear(c.2)
        }
        let ratio = |a: Rgb, b: Rgb| {
            let (hi, lo) = (luminance(a), luminance(b));
            (hi.max(lo) + 0.05) / (hi.min(lo) + 0.05)
        };
        // The dark theme's canvas ground and paper white.
        assert!(ratio(NEW_WORK, Rgb(34, 40, 47)) >= 3.0, "new-work ink on the dark ground: {}", ratio(NEW_WORK, Rgb(34, 40, 47)));
        assert!(ratio(NEW_WORK, Rgb(255, 255, 255)) >= 3.0, "new-work ink on paper: {}", ratio(NEW_WORK, Rgb(255, 255, 255)));
    }

    #[test]
    fn a_new_walls_studs_are_amber_and_dashed_and_existing_ones_are_not() {
        use cadcraft_doc::arch::{ArchId, ObjectStatus, arch_handle};
        let mut d = framed();
        d.arch.frame = Some(FrameSettings { enabled: true, ..Default::default() });
        for name in cadcraft_doc::arch::FRAME_LAYERS {
            d.ensure_layer(name);
        }
        fn of<'a>(list: &'a crate::DisplayList, id: u32) -> impl Iterator<Item = &'a crate::DPrim> {
            list.prims.iter().filter(move |p| p.handle == arch_handle(ArchId(id)))
        }
        assert!(!of(&build_arch(&d, &Options::default(), false), 0).any(|p| p.color == NEW_WORK), "no marks: no new-work ink");
        d.arch.set_status("wall", ArchId(0), Some(ObjectStatus::New));
        let drawn = build_arch(&d, &Options::default(), false);
        assert!(of(&drawn, 0).any(|p| p.kind == Kind::Tris && p.color == NEW_WORK), "the new wall's studs are amber");
        assert!(of(&drawn, 0).any(|p| p.kind != Kind::Tris), "and dashed round them");
        assert!(!of(&drawn, 1).any(|p| p.color == NEW_WORK), "the existing wall keeps the layer ink");
    }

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
