//! Posts and beams in the plan: each post's shafts filled inside its pier (`S-COLS`), each beam's
//! footprint dashed (`S-BEAM`), tagged with their handles.

use cadcraft_color::Color;
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{beam_handle, post_handle};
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
