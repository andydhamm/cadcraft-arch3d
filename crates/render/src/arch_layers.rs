//! The layers of a wall whose type rules it, in a plan and in the cut of a section.

use cadcraft_doc::arch::{DEFAULT_PLAN_CUT, NO_FILL, SOLID_FILL, WallPart};
use cadcraft_doc::{ArchId, ArchModel, Drawing, Handle};
use cadcraft_geom::Vec2;

use cadcraft_arch::wall_layers::{WallLayers, fill_of, wall_layers};

use crate::arch::{Scale, push_polyline_with_transparency, push_tris};
use crate::{DisplayList, Ink};

/// Two lines are drawn beside each other when they are at least this far apart, millimetres as they are seen.
const LEAST_LAYER_MM: f64 = 0.35;
/// Distance between the lines of a layer's pattern, millimetres on paper.
const PATTERN_MM: f64 = 1.5;
/// The least distance between them, millimetres as they are seen: closer, they run together to a black surface.
const LEAST_PATTERN_MM: f64 = 0.7;
/// Millimetres a metre is taken for where nothing says how large it is drawn: a plan at 1:50.
const USUAL_MM: f64 = 20.0;

/// The layers a plan shows of each wall that has some: of a pony wall those of the part the plan is cut through.
pub(crate) fn plan_layers(m: &ArchModel) -> Vec<WallLayers<'_>> {
    let mut all = wall_layers(m, true);
    all.retain(|l| {
        let split = m.wall(l.wall).and_then(|w| w.split.as_ref()).map_or(0.0, |s| s.height);
        match l.part {
            WallPart::Whole => true,
            WallPart::Below => split > DEFAULT_PLAN_CUT,
            WallPart::Above => split <= DEFAULT_PLAN_CUT,
        }
    });
    all
}

/// Which boundaries of `l` can be told apart where a metre is `seen` millimetres: its faces, then those of its main
/// layer, then the others, thick layers first.
fn readable(l: &WallLayers<'_>, seen: f64) -> Vec<usize> {
    let at = l.ty.boundaries();
    let last = at.len().saturating_sub(1);
    let mut order: Vec<usize> = l.ty.main().into_iter().flat_map(|m| [m, m + 1]).collect();
    let mut layers: Vec<(usize, f64)> = l.ty.layers.iter().map(|x| x.thickness).enumerate().collect();
    layers.sort_by(|a, b| b.1.total_cmp(&a.1));
    order.extend(layers.into_iter().flat_map(|(i, _)| [i, i + 1]));
    let mut kept = vec![0, last];
    for k in order {
        let Some(here) = at.get(k) else { continue };
        let apart = |j: &usize| at.get(*j).is_some_and(|there| (there - here).abs() * seen >= LEAST_LAYER_MM);
        if !kept.contains(&k) && kept.iter().all(apart) {
            kept.push(k);
        }
    }
    kept.sort_unstable();
    kept
}

/// Draw the layers of `l`: the lines between those that can be told apart, and how each of those is filled. `false` when
/// there is no such line, and the wall is a solid as any other.
pub(crate) fn push_plan_layers(list: &mut DisplayList, handle: Handle, ink: &Ink, l: &WallLayers<'_>, transparency: u8, scale: Scale) -> bool {
    let paper = scale.paper.unwrap_or(USUAL_MM);
    let seen = scale.seen.unwrap_or(paper);
    let kept = readable(l, seen);
    if kept.len() < 3 && l.ty.layers.len() > 1 {
        return false;
    }
    for (i, _) in l.ty.layers.iter().enumerate().filter(|(i, _)| kept.contains(i) && kept.contains(&(i + 1))) {
        for ring in l.rings(i) {
            push_layer_fill(list, handle, ink, &ring, fill_of(l.ty, i), transparency, (paper, seen));
        }
    }
    for k in kept {
        // The line towards the next layer inwards is the outer one's.
        let weight = k.checked_sub(1).and_then(|i| l.ty.layers.get(i)).and_then(|l| l.line).unwrap_or(0.0);
        for line in l.boundary_lines(k).into_iter().filter(|p| p.iter().all(|p| p.is_finite())) {
            push_polyline_with_transparency(list, handle, ink, &line, transparency);
            if let Some(p) = list.prims.last_mut() {
                p.lw = weight as f32;
            }
        }
    }
    true
}

/// Fill `ring`, a piece of a layer, where a metre is `paper` millimetres on paper and is seen as `seen` millimetres.
pub(crate) fn push_layer_fill(list: &mut DisplayList, handle: Handle, ink: &Ink, ring: &[Vec2], fill: &str, transparency: u8, (paper, seen): (f64, f64)) {
    match fill {
        NO_FILL => {}
        SOLID_FILL => push_tris(list, handle, ink, &crate::triangulate_evenodd(&[ring.to_vec()]), transparency),
        name => {
            if PATTERN_MM / paper * seen < LEAST_PATTERN_MM {
                return;
            }
            for run in crate::arch_views::pattern_strokes(name, ring, PATTERN_MM / paper) {
                push_polyline_with_transparency(list, handle, ink, &run, transparency);
            }
        }
    }
}

/// The layers of the wall `id`, among those [`plan_layers`] gave.
pub(crate) fn layers_of<'a, 'm>(all: &'a [WallLayers<'m>], id: ArchId) -> Option<&'a WallLayers<'m>> {
    all.iter().find(|l| l.wall == id)
}

/// Whether the drawing has walls with layers at all.
pub(crate) fn any(d: &Drawing) -> bool {
    d.arch.has_ruling_types()
}
