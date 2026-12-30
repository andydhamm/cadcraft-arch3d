//! The layers of a wall whose type rules it, in a plan and in the cut of a section.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{DEFAULT_PLAN_CUT, NO_FILL, SOLID_FILL, WallPart};
use cadcraft_doc::{ArchId, ArchModel, Drawing, Handle, Space};
use cadcraft_geom::{Bounds2, Vec2};

use cadcraft_arch::join::{End, Join, WallShape};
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

/// The extents of `space` by which to tell how large a plot fitted to it will be: with the walls of a house in model space
/// where some have layers, as those are drawn by the scale. `Drawing::extents` leaves the house out.
pub fn fitted_extents(d: &Drawing, space: &Space) -> Bounds2 {
    let own = d.extents(space);
    if !matches!(space, Space::Model) || !any(d) {
        return own;
    }
    let walls = d.arch.walls.iter().filter(|w| w.start.is_finite() && w.end.is_finite() && w.thickness.is_finite());
    walls.fold(own, |b, w| b.union(&Bounds2::from_points([w.start, w.end]).expand(w.thickness / 2.0)))
}

/// The layers a plan shows of each wall that has some: of a pony wall those of the part the plan is cut through.
pub(crate) fn plan_layers(m: &ArchModel) -> BTreeMap<ArchId, WallLayers<'_>> {
    let mut all = wall_layers(m, true);
    all.retain(|l| {
        let split = m.wall(l.wall).and_then(|w| w.split.as_ref()).map_or(0.0, |s| s.height);
        match l.part {
            WallPart::Whole => true,
            WallPart::Below => split > DEFAULT_PLAN_CUT,
            WallPart::Above => split <= DEFAULT_PLAN_CUT,
        }
    });
    all.into_iter().map(|l| (l.wall, l)).collect()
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

/// What else shows of a wall whose layers are drawn: its ends where it meets no other wall, the edges of its openings
/// `gaps`, its faces across those as every wall has them, and under the upper part of a pony wall the faces of the lower one.
pub(crate) fn push_outline(
    list: &mut DisplayList,
    handle: Handle,
    ink: &Ink,
    l: &WallLayers<'_>,
    (shape, gaps): (Option<&WallShape>, &[(f64, f64)]),
    transparency: u8,
) {
    let mut lines: Vec<Vec<Vec2>> = Vec::new();
    let (Some(&first), Some(&last)) = (l.offsets.first(), l.offsets.last()) else { return };
    let faces = [(first, l.boundary_spans(0)), (last, l.boundary_spans(l.offsets.len() - 1))];
    let across = |u: f64| vec![l.path().point(u, first), l.path().point(u, last)];
    let joined = |end: End| shape.is_some_and(|s| s.joins.iter().any(|j| j.end() == end && matches!(j, Join::L(_) | Join::T(_) | Join::X(_))));
    for end in [End::Start, End::End] {
        if joined(end) {
            continue;
        }
        let at = |(n, spans): &(f64, Vec<(f64, f64)>)| {
            let u = if end == End::Start { spans.first()?.0 } else { spans.last()?.1 };
            Some(l.path().point(u, *n))
        };
        lines.extend(faces.iter().map(at).collect::<Option<Vec<_>>>());
    }
    for &(a, b) in gaps {
        lines.extend([across(a), across(b), l.path().line(a, b, first), l.path().line(a, b, last)]);
    }
    if l.part == WallPart::Above
        && let Some([a, b, c, d]) = shape.map(|s| s.polygon.as_slice())
    {
        lines.extend([vec![*a, *b], vec![*c, *d]]);
        lines.extend((!joined(End::Start)).then(|| vec![*d, *a]));
        lines.extend((!joined(End::End)).then(|| vec![*b, *c]));
    }
    for line in lines.into_iter().filter(|p| p.len() > 1 && p.iter().all(|p| p.is_finite())) {
        push_polyline_with_transparency(list, handle, ink, &line, transparency);
    }
}

/// Fill `ring`, a piece of a layer, where a metre is `paper` millimetres on paper and is seen as `seen` millimetres.
pub(crate) fn push_layer_fill(
    list: &mut DisplayList,
    handle: Handle,
    ink: &Ink,
    ring: &[Vec2],
    fill: &str,
    transparency: u8,
    (paper, seen): (f64, f64),
) {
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

/// Whether the drawing has walls with layers at all.
pub(crate) fn any(d: &Drawing) -> bool {
    d.arch.has_ruling_types()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::Kind;
    use cadcraft_doc::arch::{BelowPart, LayerFunction, Wall, WallLayer, WallType};

    const INK: Ink = Ink { rgb: cadcraft_color::Rgb(0, 0, 0), aci7: false, aci: 1 };

    fn layer(thickness: f64, function: LayerFunction) -> WallLayer {
        WallLayer { material: "a".into(), thickness, function: Some(function), ..WallLayer::default() }
    }

    fn typed(name: &str, layers: Vec<WallLayer>) -> WallType {
        WallType { name: name.into(), layers, rules: true, ..WallType::default() }
    }

    /// One wall of drywall 0.013, studs 0.14 and drywall 0.013.
    fn model() -> ArchModel {
        let mut m = ArchModel::default();
        m.types
            .push(typed("Mine", vec![layer(0.013, LayerFunction::Board), layer(0.14, LayerFunction::Structure), layer(0.013, LayerFunction::Board)]));
        let mut w = Wall { wall_type: "Mine".into(), ..Wall::new(Vec2::ZERO, Vec2::new(4.0, 0.0), 0.2) };
        m.follow_type(&mut w);
        m.push_wall(w);
        m
    }

    /// The heights of the level lines a plan of `m` draws where a metre is `seen` millimetres.
    fn lines(m: &ArchModel, seen: f64) -> Vec<f64> {
        let all = plan_layers(m);
        let mut list = DisplayList::default();
        let scale = Scale { paper: Some(seen), seen: Some(seen) };
        if !push_plan_layers(&mut list, Handle(1), &INK, all.values().next().unwrap(), 0, scale) {
            return Vec::new();
        }
        let mut out: Vec<f64> = list
            .prims
            .iter()
            .filter(|p| matches!(p.kind, Kind::Polyline))
            .filter_map(|p| match list.verts.get(p.start as usize..(p.start + p.len) as usize)? {
                [a, b] if (a.y - b.y).abs() < 1e-9 && (a.x - b.x).abs() > 3.9 => Some(a.y),
                _ => None,
            })
            .collect();
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        out
    }

    #[test]
    fn a_plan_draws_the_lines_that_can_be_told_apart() {
        let m = model();
        // At 1:20 all of them; at 1:50 the drywall, 0.26 mm, is left out and the wall is a solid as any other.
        let all = lines(&m, 50.0);
        assert_eq!(all.len(), 4, "{all:?}");
        assert!(all.iter().zip([-0.083, -0.07, 0.07, 0.083]).all(|(a, b)| (a - b).abs() < 1e-9), "{all:?}");
        assert!(lines(&m, 20.0).is_empty());
    }

    /// Every line of a plan of `m` at 1:20, without its patterns.
    fn plan(m: ArchModel) -> Vec<(Vec2, Vec2)> {
        let mut d = Drawing::new_metric();
        d.arch = m;
        for t in &mut d.arch.types {
            t.layers.iter_mut().for_each(|l| l.fill = Some(NO_FILL.into()));
        }
        let scale = Scale { paper: Some(50.0), seen: Some(50.0) };
        let list = crate::arch::build_arch_with(&d, false, &crate::arch_plan::plan_annotation(&d), scale);
        let lines = list.prims.iter().filter(|p| matches!(p.kind, Kind::Polyline));
        lines.flat_map(|p| list.verts[p.start as usize..(p.start + p.len) as usize].windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()).collect()
    }

    #[test]
    fn no_line_goes_across_a_corner_or_a_t_and_one_closes_a_free_end() {
        let mut m = model();
        m.walls.clear();
        for (a, b) in [((0.0, 0.0), (6.0, 0.0)), ((6.0, 0.0), (6.0, 4.0)), ((3.0, 0.0), (3.0, 2.0))] {
            let mut w = Wall { wall_type: "Mine".into(), ..Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2) };
            m.follow_type(&mut w);
            m.push_wall(w);
        }
        let lines = plan(m);
        let long = |a: Vec2, b: Vec2| a.dist(b) > 1e-6;
        assert!(lines.iter().all(|(a, b)| (a.x - b.x).abs() < 1e-9 || (a.y - b.y).abs() < 1e-9), "a mitre: {lines:?}");
        let ends = [(0.0, 0.0), (6.0, 4.0), (3.0, 2.0)].map(|(x, y)| {
            let mid = Vec2::new(x, y);
            lines.iter().filter(|(a, b)| long(*a, *b) && a.mid(*b).dist(mid) < 1e-6 && (a.dist(*b) - 0.166).abs() < 1e-9).count()
        });
        assert_eq!(ends, [1, 1, 1], "each free end is closed once");
        // Where the wall in the middle stands, the board of the other makes room for its studs.
        assert!(!lines.iter().any(|(a, b)| (a.y - 0.083).abs() < 1e-9 && (b.y - 0.083).abs() < 1e-9 && a.x.min(b.x) < 2.99 && a.x.max(b.x) > 3.01));
    }

    #[test]
    fn a_plot_that_is_fitted_knows_how_large_the_house_is() {
        let mut d = Drawing::new_metric();
        d.arch = model();
        let b = fitted_extents(&d, &Space::Model);
        assert!((b.width() - 4.166).abs() < 1e-9, "{b:?}");
        // One without layers is left as it was: it is drawn the same at any scale.
        d.arch.types.iter_mut().for_each(|t| t.rules = false);
        assert_eq!(fitted_extents(&d, &Space::Model), d.extents(&Space::Model));
    }

    #[test]
    fn a_pony_wall_shows_the_part_the_plan_is_cut_through() {
        let mut m = model();
        m.types.push(typed("Low", vec![layer(0.3, LayerFunction::Structure)]));
        for (height, part) in [(0.6, WallPart::Above), (2.0, WallPart::Below)] {
            m.types.iter_mut().find(|t| t.name == "Mine").unwrap().below = Some(BelowPart { wall_type: "Low".into(), height });
            let mut w = m.walls[0].clone();
            m.follow_type(&mut w);
            m.walls[0] = w;
            assert_eq!(plan_layers(&m).values().map(|l| l.part).collect::<Vec<_>>(), [part], "split at {height}");
        }
    }

    #[test]
    fn a_pattern_that_would_run_together_is_left_out() {
        let ring = [Vec2::ZERO, Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, 1.0)];
        let count = |fill: &str, paper: f64, seen: f64| {
            let mut list = DisplayList::default();
            push_layer_fill(&mut list, Handle(1), &INK, &ring, fill, 0, (paper, seen));
            list.prims.len()
        };
        assert!(count("ANSI31", 20.0, 20.0) > 3 && count(SOLID_FILL, 20.0, 1.0) > 0);
        assert_eq!((count("ANSI31", 20.0, 5.0), count(NO_FILL, 20.0, 20.0), count("NO SUCH", 20.0, 20.0)), (0, 0, 0));
    }
}
