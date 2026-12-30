//! The layers of the walls whose type rules them, in plan: where each layer starts and stops along its wall, cleaned up
//! where walls meet by what the layers are for.
//!
//! Only walls of a type that rules its walls ([`cadcraft_doc::arch::WallType::rules`]) have layers here. Everything is worked
//! out on the wall's own line: `u` along it from its start, `n` to its left. A layer is a strip between two of the type's
//! boundaries, cut into pieces where a stronger layer of another wall passes through it.

use std::borrow::Cow;
use std::collections::BTreeMap;

use cadcraft_doc::arch::curve::WallPath;
use cadcraft_doc::arch::{DimensionTo, Finish, LayerFunction, LayeredPart, MaterialRef, OpeningKind, Side, WallLayer, WallPart, WallType};
use cadcraft_doc::{ArchId, ArchModel, Wall};
use cadcraft_geom::{Bounds2, Vec2, line_line_infinite};

use crate::graph::WallGraph;
use crate::join::{ENDPOINT_TOL, End, Join, WallShape, polygon_area, share_level, solve_joins};
use crate::outer_side::OuterSides;

/// Two places this near are the same (m).
const EPS: f64 = 1e-9;
/// How near a corner worked out here must be to the wall's own corner (m).
const SAME_CORNER: f64 = 1e-6;
/// The strength of a main layer, and of a wall that has no layers.
const MAIN: u8 = 6;
const SOLID: u8 = 7;
/// Two walls whose directions have a cross product below this run beside each other.
const LEAST_TURN: f64 = 0.05;
/// A wall that ends this little under the top of another one, or starts this little over its bottom, is as high (m).
const AS_HIGH: f64 = 0.05;

/// A piece of a layer: from where to where it goes along the layer's outer and its inner boundary (`u`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerPiece {
    pub outer: (f64, f64),
    pub inner: (f64, f64),
}

impl LayerPiece {
    /// Move it `by` along the wall.
    fn go(&mut self, by: f64) {
        for (a, b) in [&mut self.outer, &mut self.inner] {
            *a += by;
            *b += by;
        }
    }
}

/// Where another wall passes through a layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Notch {
    /// What it takes out of the layer.
    pub piece: LayerPiece,
    /// The wall that passes.
    pub by: ArchId,
}

/// The layers of one wall, or of the lower or the upper part of one.
#[derive(Clone, Debug)]
pub struct WallLayers<'a> {
    pub wall: ArchId,
    pub part: WallPart,
    pub ty: &'a WallType,
    /// The boundaries of the layers from the outside face in, left of the wall's line (m).
    pub offsets: Vec<f64>,
    /// The pieces of each layer, from outside in.
    pub pieces: Vec<Vec<LayerPiece>>,
    /// Where other walls pass through each layer. Over a lower one the layer goes on: [`passes`].
    pub notches: Vec<Vec<Notch>>,
    path: WallPath,
}

impl WallLayers<'_> {
    /// The wall's centre line.
    pub fn path(&self) -> &WallPath {
        &self.path
    }

    /// The outline of `piece` of layer `layer` (from 0), counter-clockwise.
    pub fn ring(&self, layer: usize, piece: &LayerPiece) -> Vec<Vec2> {
        let (Some(&out), Some(&inn)) = (self.offsets.get(layer), self.offsets.get(layer + 1)) else { return Vec::new() };
        let mut ring = self.path.line(piece.outer.0, piece.outer.1, out);
        ring.extend(self.path.line(piece.inner.1, piece.inner.0, inn));
        ring.dedup_by(|a, b| a.dist(*b) < EPS);
        if polygon_area(&ring) < 0.0 {
            ring.reverse();
        }
        ring
    }

    /// The outlines of the pieces of layer `layer` (from 0).
    pub fn rings(&self, layer: usize) -> Vec<Vec<Vec2>> {
        self.pieces.get(layer).into_iter().flatten().map(|p| self.ring(layer, p)).filter(|r| r.len() > 2).collect()
    }

    /// From where to where the boundary `k` (0 is the outside face) is there: wherever a layer beside it is.
    pub fn boundary_spans(&self, k: usize) -> Vec<(f64, f64)> {
        let before = k.checked_sub(1).and_then(|l| self.pieces.get(l)).into_iter().flatten().map(|p| p.inner);
        let after = self.pieces.get(k).into_iter().flatten().map(|p| p.outer);
        let mut spans: Vec<(f64, f64)> = before.chain(after).filter(|s| s.1 - s.0 > EPS).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f64, f64)> = Vec::with_capacity(spans.len());
        for s in spans {
            match out.last_mut() {
                Some(last) if s.0 <= last.1 + EPS => last.1 = last.1.max(s.1),
                _ => out.push(s),
            }
        }
        out
    }

    /// The lines of the boundary `k`.
    pub fn boundary_lines(&self, k: usize) -> Vec<Vec<Vec2>> {
        let Some(&n) = self.offsets.get(k) else { return Vec::new() };
        self.boundary_spans(k).into_iter().map(|(a, b)| self.path.line(a, b, n)).collect()
    }
}

/// The material a layer shows in 3D: a finish, a colour, or a material of the drawing (`item:<id>`). Any other text is only
/// what it is called.
pub fn layer_material(model: &ArchModel, layer: &WallLayer) -> Option<MaterialRef> {
    let name = layer.material.trim();
    match Finish::parse(&name.to_ascii_lowercase()).map(MaterialRef::Finish).or_else(|| MaterialRef::parse(name))? {
        MaterialRef::Item(id) if !name.starts_with("item:") || !model.materials.contains_key(&id) => None,
        found => Some(found),
    }
}

/// The material that the layers of `w` show on `side`; of a split wall that of its lower part.
pub(crate) fn face_material(model: &ArchModel, outer: Side, w: &Wall, side: Side) -> Option<MaterialRef> {
    let part = model.layered_parts(w).into_iter().next()?;
    layer_material(model, if side == outer { part.ty.layers.first() } else { part.ty.layers.last() }?)
}

/// The layers of every wall that has some, in the order of the walls; the lower part of a wall before the upper one. With
/// `openings` the layers stop at doors and windows, as a plan shows them.
pub fn wall_layers(model: &ArchModel, openings: bool) -> Vec<WallLayers<'_>> {
    if !model.has_ruling_types() {
        return Vec::new();
    }
    let sides = OuterSides::new(model);
    let of = |w: &Wall, above: bool| {
        let parts = model.layered_parts(w);
        parts.into_iter().find(|p| (p.part == WallPart::Above) == above)
    };
    let mut out = solve(model, model, &solve_joins(model), &sides, openings, |w| of(w, false));
    if model.walls.iter().any(|w| of(w, true).is_some()) {
        // The upper parts meet each other, and the walls without parts, in the thickness they have up there.
        // Their middle need not be over the wall's line, so the corners are solved where they stand.
        let mut upper = model.clone();
        let lefts = model.walls.iter().filter_map(|w| of(w, true).filter(|p| p.out.abs() > EPS).map(|p| (w.id, p.left(sides.of(w)))));
        let lines = crate::wall_shift::shift_walls(model, &lefts.collect()).ends;
        for w in &mut upper.walls {
            if let Some(s) = w.split.take() {
                w.thickness = s.upper_thickness;
            }
            if let Some((start, end)) = lines.get(&w.id) {
                (w.start, w.end) = (*start, *end);
            }
        }
        let shapes = solve_joins(&upper);
        let high = solve(model, &upper, &shapes, &sides, openings, |w| of(w, true).or_else(|| w.split.is_none().then(|| of(w, false))?));
        out.extend(high.into_iter().filter(|l| l.part == WallPart::Above));
        let place: std::collections::HashMap<ArchId, usize> = model.walls.iter().enumerate().map(|(i, w)| (w.id, i)).collect();
        out.sort_by_key(|l| (place.get(&l.wall).copied(), l.part));
    }
    out
}

/// The offsets left of the line of `w`, its left one first, that a dimension of the wall measures to: its faces, or what its
/// type says.
pub fn measured(model: &ArchModel, w: &Wall) -> (f64, f64) {
    let faces = (w.thickness / 2.0, -w.thickness / 2.0);
    let Some(t) = model.framed_part(w) else { return faces };
    match t.dimension_to {
        DimensionTo::Surface => faces,
        DimensionTo::Center => (0.0, 0.0),
        DimensionTo::MainLayer => model.main_layer(w, crate::outer_side::outer_side(model, w), false).map_or(faces, |(lo, hi)| (hi, lo)),
    }
}

/// How far in from the outer face of `w` its main layer starts, and how far that is from the inner one; `None` for a wall
/// that has no layers.
pub fn main_covers(model: &ArchModel, w: &Wall) -> Option<(f64, f64)> {
    if model.layered_parts(w).is_empty() {
        return None;
    }
    let outer = crate::outer_side::outer_side(model, w);
    let (lo, hi) = model.main_layer(w, outer, true)?;
    let half = w.thickness / 2.0;
    let (right, left) = ((half + lo).max(0.0), (half - hi).max(0.0));
    Some(if outer == Side::Right { (right, left) } else { (left, right) })
}

/// `model` with nothing of its walls but their main layers, joined as the walls are: what foundations are laid out to. `None`
/// when no wall has layers. A curved wall, and one whose main layer can't be moved to its place without coming apart from
/// another wall, stays whole.
pub fn core_model(model: &ArchModel) -> Option<ArchModel> {
    if !model.has_ruling_types() {
        return None;
    }
    let sides = OuterSides::new(model);
    let straight = model.walls.iter().filter(|w| !w.is_curved());
    let cores: BTreeMap<ArchId, (f64, f64)> = straight.filter_map(|w| Some((w.id, model.main_layer(w, sides.of(w), true)?))).collect();
    if cores.is_empty() {
        return None;
    }
    let shifted = crate::wall_shift::shift_walls(model, &cores.iter().map(|(id, (lo, hi))| (*id, (lo + hi) / 2.0)).collect());
    let mut out = model.clone();
    for w in &mut out.walls {
        w.split = None;
        if let Some((lo, hi)) = cores.get(&w.id).filter(|_| !shifted.kept.contains(&w.id)) {
            w.thickness = hi - lo;
        }
        if let Some((start, end)) = shifted.ends.get(&w.id) {
            (w.start, w.end) = (*start, *end);
        }
    }
    out.types.iter_mut().for_each(|t| t.rules = false);
    Some(out)
}

/// A cut through a layer: from where to where it goes along its outer and its inner boundary.
#[derive(Clone, Copy)]
struct Cut {
    outer: (f64, f64),
    inner: (f64, f64),
    /// The wall that cuts; `None` for an opening.
    by: Option<ArchId>,
}

/// A wall being worked on.
struct Strip<'a> {
    wall: Cow<'a, Wall>,
    part: Option<LayeredPart<'a>>,
    path: WallPath,
    offsets: Vec<f64>,
    strength: Vec<u8>,
    main: usize,
    joins: Vec<Join>,
    /// Where each layer starts and ends, on its outer and on its inner boundary.
    starts: Vec<(f64, f64)>,
    ends: Vec<(f64, f64)>,
    cuts: Vec<Vec<Cut>>,
}

impl<'a> Strip<'a> {
    /// `w`, whose parts and openings are those of `own`, the same wall in its own model.
    fn new(own: &Wall, w: Cow<'a, Wall>, part: Option<LayeredPart<'a>>, shape: &WallShape, outer: Side) -> Option<Strip<'a>> {
        let path = w.path()?;
        let half = w.thickness / 2.0;
        let (offsets, strength, main) = match &part {
            Some(p) => {
                let main = p.ty.main()?;
                let strength = p.ty.layers.iter().enumerate().map(|(i, l)| if i == main { MAIN } else { l.role().strength() }).collect();
                // What its line was not moved by is in the offsets.
                let rest = moved_by(own, &w).1;
                (p.offsets(outer).into_iter().map(|n| n - rest).collect(), strength, main)
            }
            None => (vec![-half, half], vec![SOLID], 0),
        };
        let [right, left] = end_corners(&path, &shape.polygon)?;
        // The ends run straight from corner to corner.
        let at = |c: [f64; 2], n: f64| if half > EPS { c[0] + (c[1] - c[0]) * (n + half) / (2.0 * half) } else { c[0] };
        let ends_at = |c: [f64; 2]| offsets.windows(2).filter_map(|n| Some((at(c, *n.first()?), at(c, *n.get(1)?)))).collect::<Vec<_>>();
        let (starts, ends) = (ends_at([right[0], left[0]]), ends_at([right[1], left[1]]));
        let joins = if own.curve.is_some() { Vec::new() } else { shape.joins.clone() };
        let cuts = vec![Vec::new(); strength.len()];
        Some(Strip { wall: w, part, path, offsets, strength, main, joins, starts, ends, cuts })
    }

    fn straight(&self) -> bool {
        !self.path.is_curved()
    }

    fn dir(&self) -> Vec2 {
        self.path.at(0.0).1
    }

    fn joins(&self, join: Join) -> bool {
        self.joins.contains(&join)
    }

    /// The line at `n` left of the wall's own.
    fn line(&self, n: f64) -> (Vec2, Vec2) {
        let a = self.path.point(0.0, n);
        (a, a + self.dir())
    }

    /// Where along itself this wall's line at `n` crosses `other`.
    fn crossing(&self, n: f64, other: (Vec2, Vec2)) -> Option<f64> {
        let (a, b) = self.line(n);
        line_line_infinite(a, b, other.0, other.1).map(|(_, t, _)| t).filter(|t| t.is_finite())
    }

    fn along(&self, p: Vec2) -> f64 {
        (p - self.path.point(0.0, 0.0)).dot(self.dir())
    }

    /// Where the layer `layer` ends at `end`.
    fn end_mut(&mut self, layer: usize, end: End) -> Option<&mut (f64, f64)> {
        match end {
            End::Start => self.starts.get_mut(layer),
            End::End => self.ends.get_mut(layer),
        }
    }

    /// The boundaries of the layer `layer`.
    fn band(&self, layer: usize) -> Option<(f64, f64)> {
        Some((*self.offsets.get(layer)?, *self.offsets.get(layer + 1)?))
    }

    /// Let a band of the wall `by`, between its lines `a` and `b`, through the layer `layer`.
    fn cut(&mut self, layer: usize, by: ArchId, a: (Vec2, Vec2), b: (Vec2, Vec2)) {
        let cut = self.band(layer).and_then(|(out, inn)| {
            let on = |n: f64| Some((self.crossing(n, a)?, self.crossing(n, b)?));
            let sorted = |(p, q): (f64, f64)| if p <= q { (p, q) } else { (q, p) };
            Some(Cut { outer: sorted(on(out)?), inner: sorted(on(inn)?), by: Some(by) })
        });
        if let (Some(cut), Some(cuts)) = (cut, self.cuts.get_mut(layer)) {
            cuts.push(cut);
        }
    }

    /// What is left of each layer between its ends and its cuts, and what other walls took.
    fn pieces(&mut self) -> Vec<(Vec<LayerPiece>, Vec<Notch>)> {
        let ends = self.starts.iter().zip(&self.ends);
        ends.zip(&mut self.cuts)
            .map(|((start, end), cuts)| {
                cuts.sort_by(|a, b| (a.outer.0 + a.inner.0).total_cmp(&(b.outer.0 + b.inner.0)));
                let (mut out, mut notches) = (Vec::new(), Vec::new());
                let mut from = *start;
                let mut push = |from: (f64, f64), to: (f64, f64)| {
                    if to.0 - from.0 + to.1 - from.1 > 2.0 * EPS {
                        out.push(LayerPiece { outer: (from.0, to.0.max(from.0)), inner: (from.1, to.1.max(from.1)) });
                    }
                };
                for c in cuts.iter() {
                    let (a, b) = ((c.outer.0, c.inner.0), (c.outer.1, c.inner.1));
                    if (b.0 <= from.0 + EPS && b.1 <= from.1 + EPS) || (a.0 >= end.0 - EPS && a.1 >= end.1 - EPS) {
                        continue;
                    }
                    push(from, a);
                    let taken = LayerPiece { outer: (a.0.max(from.0), b.0.min(end.0)), inner: (a.1.max(from.1), b.1.min(end.1)) };
                    if let Some(by) = c.by.filter(|_| taken.outer.1 - taken.outer.0 > EPS && taken.inner.1 - taken.inner.0 > EPS) {
                        notches.push(Notch { piece: taken, by });
                    }
                    from = (from.0.max(b.0), from.1.max(b.1));
                }
                push(from, *end);
                (out, notches)
            })
            .collect()
    }

    fn bounds(&self) -> Bounds2 {
        Bounds2::from_points(self.path.points().iter().copied()).expand(self.wall.thickness)
    }
}

/// Where the corners of a wall's outline lie along it: `[[right start, right end], [left start, left end]]`.
fn end_corners(path: &WallPath, polygon: &[Vec2]) -> Option<[[f64; 2]; 2]> {
    let u = |p: &Vec2| {
        if path.is_curved() {
            // Past an end a curved wall runs on straight.
            let (a, da) = path.at(0.0);
            let (b, db) = path.at(path.length());
            let (before, after) = ((*p - a).dot(da), (*p - b).dot(db));
            let near = path.project(*p).0;
            if near <= EPS && before < 0.0 {
                before
            } else if near >= path.length() - EPS && after > 0.0 {
                path.length() + after
            } else {
                near
            }
        } else {
            let (a, d) = path.at(0.0);
            (*p - a).dot(d)
        }
    };
    let first = polygon.first()?;
    let last = polygon.last()?;
    let turn = if path.is_curved() {
        // The right face comes first; the left one starts where the outline crosses the line.
        polygon.windows(2).position(|w| matches!(w, [a, b] if path.project(*a).1 < 0.0 && path.project(*b).1 > 0.0))?
    } else {
        (polygon.len() == 4).then_some(1)?
    };
    Some([[u(first), u(polygon.get(turn)?)], [u(last), u(polygon.get(turn + 1)?)]])
}

/// The layers of the walls of `shown`, whose joins are `shapes`, by the parts `part` gives them. `model` is the drawing's.
fn solve<'a>(
    model: &'a ArchModel,
    shown: &ArchModel,
    shapes: &[WallShape],
    sides: &OuterSides<'_>,
    openings: bool,
    part: impl Fn(&Wall) -> Option<LayeredPart<'a>>,
) -> Vec<WallLayers<'a>> {
    let mut strips: Vec<Strip<'_>> = Vec::with_capacity(shapes.len());
    for (own, w) in model.walls.iter().zip(&shown.walls) {
        if own.divider {
            continue;
        }
        let Some(shape) = shapes.iter().find(|s| s.id == w.id) else { continue };
        let part = part(own);
        // Walls under and over a level have their own set; one that has no layers is only in the way of others.
        let outer = if part.is_some() { sides.of(own) } else { Side::Right };
        strips.extend(Strip::new(own, Cow::Owned(w.clone()), part, shape, outer));
    }
    let graph = WallGraph::build(shown);
    for ends in graph.clusters() {
        clean_node(shown, &mut strips, ends);
    }
    clean_stems(shown, &mut strips);
    clean_crossings(shown, &mut strips);
    let mut out = Vec::new();
    for mut s in strips {
        let Some(p) = s.part else { continue };
        let Some((own, path)) = model.wall(s.wall.id).and_then(|w| Some((w, w.path()?))) else { continue };
        let (along, left) = moved_by(own, &s.wall);
        if openings {
            for (a, b) in crate::symbol::poché_gaps(model, s.wall.id) {
                let span = (a - along, b - along);
                s.cuts.iter_mut().for_each(|c| c.push(Cut { outer: span, inner: span, by: None }));
            }
        }
        let (mut pieces, mut notches): (Vec<Vec<LayerPiece>>, Vec<Vec<Notch>>) = s.pieces().into_iter().unzip();
        // Everything is told along the wall's own line.
        if along != 0.0 || left != 0.0 {
            pieces.iter_mut().flatten().for_each(|p| p.go(along));
            notches.iter_mut().flatten().for_each(|n| n.piece.go(along));
            s.offsets.iter_mut().for_each(|n| *n += left);
            s.path = path;
        }
        out.push(WallLayers { wall: s.wall.id, part: p.part, ty: p.ty, offsets: s.offsets, pieces, notches, path: s.path });
    }
    out
}

/// How far the line of `now` starts along the line of `own`, and how far it lies to the left of it: a wall in two places.
fn moved_by(own: &Wall, now: &Wall) -> (f64, f64) {
    if own.curve.is_some() || (own.start == now.start && own.end == now.end) {
        return (0.0, 0.0);
    }
    let (dir, by) = ((own.end - own.start).normalized(), now.start - own.start);
    (by.dot(dir), by.dot(dir.perp()))
}

/// Two strips to change, by their places.
fn two<'s, 'a>(strips: &'s mut [Strip<'a>], i: usize, j: usize) -> Option<(&'s mut Strip<'a>, &'s mut Strip<'a>)> {
    let [a, b] = strips.get_disjoint_mut([i, j]).ok()?;
    Some((a, b))
}

/// Let the wall `i` end square where it ends at `end`.
fn square(strips: &mut [Strip<'_>], (i, end): (usize, End)) {
    let Some(s) = strips.get_mut(i) else { return };
    let u = s.along(end.point(&s.wall));
    let ends = if end == End::Start { &mut s.starts } else { &mut s.ends };
    ends.iter_mut().for_each(|e| *e = (u, u));
}

/// Where the face of `host` lies, left of its line, that a wall going `back` from it stands at.
fn near_face(host: &Strip<'_>, back: Vec2) -> Option<f64> {
    let far = |a: f64, b: f64| if host.dir().perp().dot(back) > 0.0 { a.max(b) } else { a.min(b) };
    Some(far(*host.offsets.first()?, *host.offsets.last()?))
}

/// The walls `stems` end at one place on `hosts` from its two sides, with no more than one on each: each stands against
/// the hosts as if it were alone. `hosts` is as in [`stem`].
fn both_sides(strips: &mut [Strip<'_>], stems: &[(usize, End)], hosts: &[(usize, bool)]) -> bool {
    let Some(host) = hosts.first() else { return false };
    let away = |s: &Strip<'_>, end: End| if end == End::Start { s.dir() } else { -s.dir() };
    let side = |strips: &[Strip<'_>], (i, end): (usize, End)| Some(strips.get(host.0)?.dir().cross(away(strips.get(i)?, end)));
    let sides: Option<Vec<f64>> = stems.iter().map(|s| side(strips, *s)).collect();
    if !sides.is_some_and(|s| matches!(s.as_slice(), [a, b] if a.abs() > LEAST_TURN && b.abs() > LEAST_TURN && a * b < 0.0)) {
        return false;
    }
    for (i, end) in stems {
        let Some((s, h)) = two(strips, *i, host.0) else { continue };
        if s.part.is_none() {
            continue;
        }
        let Some(face) = near_face(h, away(s, *end)) else { continue };
        for layer in 0..s.strength.len() {
            let Some((out, inn)) = s.band(layer) else { continue };
            if let (Some(p), Some(q)) = (s.crossing(out, h.line(face)), s.crossing(inn, h.line(face))) {
                s.end_mut(layer, *end).into_iter().for_each(|e| *e = (p, q));
            }
        }
        stem(strips, (*i, *end), hosts);
    }
    true
}

/// Clean up the walls that end at one place: a corner of two, one wall against two that go straight on, or two walls that
/// end on a third from its two sides.
fn clean_node(model: &ArchModel, strips: &mut [Strip<'_>], ends: &[(ArchId, End)]) {
    let at: Vec<(usize, End)> = ends.iter().filter_map(|(id, end)| Some((strips.iter().position(|s| s.wall.id == *id)?, *end))).collect();
    if let [a, b] = at.as_slice()
        && let Some(host) = host_of(model, strips, *a, *b)
        && both_sides(strips, &[*a, *b], &[(host, false)])
    {
        return;
    }
    let fit = |i: usize| strips.get(i).is_some_and(|s| s.part.is_some() && s.straight());
    if at.iter().any(|(i, _)| !fit(*i)) {
        return;
    }
    let meet = |i: usize, j: usize| match (strips.get(i), strips.get(j)) {
        (Some(a), Some(b)) => share_level(model, &a.wall, &b.wall),
        _ => false,
    };
    match at.as_slice() {
        [(i, a), (j, b)] if i != j && meet(*i, *j) => {
            if let Some((s, t)) = two(strips, *i, *j)
                && s.joins(Join::L(*a))
                && t.joins(Join::L(*b))
            {
                corner(s, *a, t, *b);
            }
        }
        [x, y, z] => {
            for ((i, a), (j, b), (k, c)) in [(*x, *y, *z), (*y, *z, *x), (*z, *x, *y)] {
                if i != j
                    && j != k
                    && i != k
                    && meet(i, j)
                    && meet(j, k)
                    && meet(i, k)
                    && let Some(turned) = straight_on(strips, (i, a), (j, b))
                {
                    // Both parts of the straight wall end square where the third one comes in.
                    square(strips, (i, a));
                    square(strips, (j, b));
                    stem(strips, (k, c), &[(i, false), (j, turned)]);
                    return;
                }
            }
        }
        // A crossing drawn as four walls: two go on, and the others stand against them.
        [w, x, y, z] if [(w, x), (w, y), (w, z), (x, y), (x, z), (y, z)].iter().all(|(p, q)| p.0 != q.0 && meet(p.0, q.0)) => {
            for (a, b, c, d) in [(w, x, y, z), (w, y, x, z), (w, z, x, y), (x, y, w, z), (x, z, w, y), (y, z, w, x)] {
                if let Some(turned) = straight_on(strips, *a, *b) {
                    let was: Vec<_> =
                        [a, b].into_iter().filter_map(|(i, _)| strips.get(*i).map(|s| (*i, s.starts.clone(), s.ends.clone()))).collect();
                    square(strips, *a);
                    square(strips, *b);
                    if both_sides(strips, &[*c, *d], &[(a.0, false), (b.0, turned)]) {
                        return;
                    }
                    for (i, starts, ends) in was {
                        if let Some(s) = strips.get_mut(i) {
                            (s.starts, s.ends) = (starts, ends);
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

/// The wall that two others end on the middle of, both at the same place.
fn host_of(model: &ArchModel, strips: &[Strip<'_>], (i, a): (usize, End), (j, b): (usize, End)) -> Option<usize> {
    let (s, t) = (strips.get(i)?, strips.get(j)?);
    if i == j || !s.straight() || !t.straight() || (s.part.is_none() && t.part.is_none()) {
        return None;
    }
    let (p, q) = (a.point(&s.wall), b.point(&t.wall));
    let on = |h: &Strip<'_>| on_middle(h, p) && on_middle(h, q) && share_level(model, &s.wall, &h.wall) && share_level(model, &t.wall, &h.wall);
    strips.iter().enumerate().position(|(k, h)| k != i && k != j && on(h))
}

/// Whether `p` lies on the line of the straight wall `h`, between its ends.
fn on_middle(h: &Strip<'_>, p: Vec2) -> bool {
    let (u, len) = (h.along(p), h.path.length());
    let off = (p - h.path.point(0.0, 0.0)).cross(h.dir());
    h.straight() && off.abs() < ENDPOINT_TOL && u > ENDPOINT_TOL && u < len - ENDPOINT_TOL
}

/// Whether two walls that end at one place go straight on through it with the same layers in the same places. `Some(true)`:
/// the second one counts them from the other side.
fn straight_on(strips: &[Strip<'_>], (i, a): (usize, End), (j, b): (usize, End)) -> Option<bool> {
    let (s, t) = (strips.get(i)?, strips.get(j)?);
    let away = |s: &Strip<'_>, end: End| if end == End::Start { s.dir() } else { -s.dir() };
    if away(s, a).cross(away(t, b)).abs() > EPS || away(s, a).dot(away(t, b)) > 0.0 {
        return None;
    }
    // Seen from the first wall, the offsets of one that runs the other way have the other sign.
    let sign = if a == b { -1.0 } else { 1.0 };
    let same = |strength: &[u8], offsets: &[f64]| {
        s.strength == strength && s.offsets.len() == offsets.len() && s.offsets.iter().zip(offsets).all(|(m, n)| (m - sign * n).abs() < EPS)
    };
    if same(&t.strength, &t.offsets) {
        return Some(false);
    }
    let back = |v: &[u8]| v.iter().rev().copied().collect::<Vec<_>>();
    same(&back(&t.strength), &t.offsets.iter().rev().copied().collect::<Vec<_>>()).then_some(true)
}

/// The pairs of layers of `a` and `b` that carry on into each other, both lists counted from their main layer outwards or
/// inwards: as many as there can be in the same order, those nearest to the main layers first.
fn matched(a: &[u8], b: &[u8]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let mut best = vec![vec![0usize; m + 1]; n + 1];
    let get = |best: &[Vec<usize>], i: usize, j: usize| best.get(i).and_then(|r| r.get(j)).copied().unwrap_or(0);
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let v = if a.get(i) == b.get(j) { get(&best, i + 1, j + 1) + 1 } else { get(&best, i + 1, j).max(get(&best, i, j + 1)) };
            if let Some(cell) = best.get_mut(i).and_then(|r| r.get_mut(j)) {
                *cell = v;
            }
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n && j < m {
        if a.get(i) == b.get(j) {
            out.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if get(&best, i + 1, j) >= get(&best, i, j + 1) {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// The corner of `s` at its end `a` and `t` at its end `b`: the main layers meet on their own mitre, and so does each pair
/// of layers that are for the same; any other layer ends on the line between those.
fn corner(s: &mut Strip<'_>, a: End, t: &mut Strip<'_>, b: End) {
    let away = |s: &Strip<'_>, end: End| if end == End::Start { s.dir() } else { -s.dir() };
    let left = away(s, a).cross(away(t, b)) > 0.0;
    // Both lists of boundaries go from the outside of the turn to its inside.
    let upward = |start: bool, first: bool| start == (first == left);
    let list = |s: &Strip<'_>, up: bool| -> Vec<usize> {
        let ascending = s.offsets.first() < s.offsets.last();
        if ascending == up { (0..s.offsets.len()).collect() } else { (0..s.offsets.len()).rev().collect() }
    };
    let (la, lb) = (list(s, upward(a == End::Start, true)), list(t, upward(b == End::Start, false)));
    let layer = |l: &[usize], k: usize| Some((*l.get(k)?).min(*l.get(k + 1)?));
    let strengths = |s: &Strip<'_>, l: &[usize]| -> Vec<u8> { (0..l.len() - 1).filter_map(|k| s.strength.get(layer(l, k)?).copied()).collect() };
    let (fa, fb) = (strengths(s, &la), strengths(t, &lb));
    let main = |s: &Strip<'_>, l: &[usize]| (0..l.len() - 1).find(|k| layer(l, *k) == Some(s.main));
    let (Some(ma), Some(mb)) = (main(s, &la), main(t, &lb)) else { return };

    let mut pairs = vec![(0, 0), (ma, mb), (ma + 1, mb + 1), (fa.len(), fb.len())];
    let back = |f: &[u8], m: usize| f.iter().take(m).rev().copied().collect::<Vec<_>>();
    for (p, q) in matched(&back(&fa, ma), &back(&fb, mb)) {
        let (p, q) = (ma - 1 - p, mb - 1 - q);
        pairs.extend([(p, q), (p + 1, q + 1)]);
    }
    let on = |f: &[u8], m: usize| f.iter().skip(m + 1).copied().collect::<Vec<_>>();
    for (p, q) in matched(&on(&fa, ma), &on(&fb, mb)) {
        let (p, q) = (ma + 1 + p, mb + 1 + q);
        pairs.extend([(p, q), (p + 1, q + 1)]);
    }
    pairs.sort_unstable();
    pairs.dedup();

    let meet = |(p, q): (usize, usize)| {
        let (m, n) = (*s.offsets.get(*la.get(p)?)?, *t.offsets.get(*lb.get(q)?)?);
        let (sa, ta) = (s.line(m), t.line(n));
        let (at, _, _) = line_line_infinite(sa.0, sa.1, ta.0, ta.1)?;
        at.is_finite().then_some((p, q, at))
    };
    let Some(points) = pairs.into_iter().map(meet).collect::<Option<Vec<_>>>() else { return };
    // The corners must be the ones the walls themselves have, or this is not such a corner.
    let known = |s: &Strip<'_>, l: &[usize], end: End, first: bool, p: Vec2| {
        let ends = if end == End::Start { &s.starts } else { &s.ends };
        let k = if first { l.first() } else { l.last() };
        let u = match k {
            Some(0) => ends.first().map(|e| e.0),
            _ => ends.last().map(|e| e.1),
        };
        u.is_some_and(|u| (u - s.along(p)).abs() < SAME_CORNER)
    };
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return };
    if ![(first.2, true), (last.2, false)].into_iter().all(|(p, f)| known(s, &la, a, f, p) && known(t, &lb, b, f, p)) {
        return;
    }
    let ends = |s: &Strip<'_>, l: &[usize], place: fn(&(usize, usize, Vec2)) -> usize| -> Vec<(usize, (f64, f64))> {
        let mut out = Vec::new();
        for k in 0..l.len() - 1 {
            // The one stretch of the line that this layer ends on.
            let hit = points.windows(2).find(|w| matches!(w, [x, y] if place(x) <= k && place(y) > k));
            let (Some([x, y]), Some(at)) = (hit, layer(l, k)) else { continue };
            let n = |k: usize| l.get(k).and_then(|i| s.offsets.get(*i)).copied().unwrap_or(0.0);
            let (n0, n1) = (n(place(x)), n(place(y)));
            let u = |k: usize| s.along(x.2.lerp(y.2, if (n1 - n0).abs() > EPS { (n(k) - n0) / (n1 - n0) } else { 0.0 }));
            let (p, q) = (u(k), u(k + 1));
            let outward = l.get(k) < l.get(k + 1);
            out.push((at, if outward { (p, q) } else { (q, p) }));
        }
        out
    };
    let (ea, eb) = (ends(s, &la, |p| p.0), ends(t, &lb, |p| p.1));
    for (at, e) in ea {
        s.end_mut(at, a).into_iter().for_each(|x| *x = e);
    }
    for (at, e) in eb {
        t.end_mut(at, b).into_iter().for_each(|x| *x = e);
    }
}

/// Clean up each wall that ends against the side of another one.
fn clean_stems(model: &ArchModel, strips: &mut [Strip<'_>]) {
    let mut found = Vec::new();
    for (i, s) in strips.iter().enumerate() {
        for end in [End::Start, End::End] {
            if s.part.is_none() || !s.straight() || !s.joins(Join::T(end)) {
                continue;
            }
            let p = end.point(&s.wall);
            let host =
                strips.iter().position(|h| h.part.is_some() && h.wall.id != s.wall.id && on_middle(h, p) && share_level(model, &s.wall, &h.wall));
            found.extend(host.map(|h| (i, end, h)));
        }
    }
    for (i, end, host) in found {
        stem(strips, (i, end), &[(host, false)]);
    }
}

/// The wall `i` ends, at `end`, against `hosts`: one wall, or two in line with the same layers, which the second one may
/// count from the other side. Each of its layers goes on
/// through the weaker layers of the host, no further than the main one, and those stop at it.
fn stem(strips: &mut [Strip<'_>], (i, end): (usize, End), hosts: &[(usize, bool)]) {
    let (Some(s), Some(h)) = (strips.get(i), hosts.first().and_then(|h| strips.get(h.0))) else { return };
    let back = if end == End::Start { s.dir() } else { -s.dir() };
    let near_left = h.dir().perp().dot(back) > 0.0;
    let ascending = h.offsets.first() < h.offsets.last();
    let n = h.strength.len();
    // The layers of the host from the near face on.
    let order: Vec<usize> = if ascending == near_left { (0..n).rev().collect() } else { (0..n).collect() };
    // The boundary of a layer that one meets first, and its number.
    let near = |l: usize| if ascending == near_left { l + 1 } else { l };
    let Some(face) = order.first().and_then(|l| h.offsets.get(near(*l))).copied() else { return };
    // The wall must end at that face now, or it is not such a join.
    let ends = if end == End::Start { &s.starts } else { &s.ends };
    let ok = ends.iter().enumerate().all(|(l, e)| {
        s.band(l).is_some_and(|(out, inn)| {
            let on = |n: f64, u: f64| s.crossing(n, h.line(face)).is_some_and(|v| (v - u).abs() < SAME_CORNER);
            on(out, e.0) && on(inn, e.1)
        })
    });
    if !ok {
        return;
    }
    let by = s.wall.id;
    let mut stops = Vec::new();
    let mut cuts = Vec::new();
    for (l, strength) in s.strength.iter().enumerate() {
        let Some((out, inn)) = s.band(l) else { continue };
        let passes = order.iter().take_while(|k| **k != h.main && h.strength.get(**k).is_some_and(|w| w < strength)).count();
        for k in order.iter().take(passes) {
            cuts.push((*k, s.line(out), s.line(inn)));
        }
        let Some(stop) = order.get(passes).and_then(|k| h.offsets.get(near(*k))).copied() else { continue };
        if let (Some(p), Some(q)) = (s.crossing(out, h.line(stop)), s.crossing(inn, h.line(stop))) {
            stops.push((l, (p, q)));
        }
    }
    for (host, turned) in hosts {
        let Some(h) = strips.get_mut(*host) else { continue };
        cuts.iter().for_each(|(k, a, b)| h.cut(if *turned { n - 1 - k } else { *k }, by, *a, *b));
    }
    if let Some(s) = strips.get_mut(i) {
        for (l, e) in stops {
            s.end_mut(l, end).into_iter().for_each(|x| *x = e);
        }
    }
}

/// Clean up walls that cross: where two layers cross the stronger one goes on, and of two as strong the first wall's.
fn clean_crossings(model: &ArchModel, strips: &mut [Strip<'_>]) {
    let bounds: Vec<Bounds2> = strips.iter().map(Strip::bounds).collect();
    let mut found = Vec::new();
    for (i, s) in strips.iter().enumerate() {
        for (j, t) in strips.iter().enumerate().skip(i + 1) {
            let apart = match (bounds.get(i), bounds.get(j)) {
                (Some(a), Some(b)) => !a.intersects(b),
                _ => true,
            };
            if apart || (s.part.is_none() && t.part.is_none()) || !s.straight() || !t.straight() || s.dir().cross(t.dir()).abs() < 1e-3 {
                continue;
            }
            let (Some(u), Some(v)) = (s.crossing(0.0, t.line(0.0)), t.crossing(0.0, s.line(0.0))) else { continue };
            let inside = |u: f64, len: f64| u > ENDPOINT_TOL && u < len - ENDPOINT_TOL;
            if inside(u, s.path.length()) && inside(v, t.path.length()) && share_level(model, &s.wall, &t.wall) {
                found.push((i, j));
            }
        }
    }
    for (i, j) in found {
        let Some((s, t)) = two(strips, i, j) else { continue };
        for a in 0..s.strength.len() {
            for b in 0..t.strength.len() {
                let (Some(x), Some(y)) = (s.band(a), t.band(b)) else { continue };
                if s.strength.get(a) >= t.strength.get(b) {
                    let lines = (s.line(x.0), s.line(x.1));
                    t.cut(b, s.wall.id, lines.0, lines.1);
                } else {
                    let lines = (t.line(y.0), t.line(y.1));
                    s.cut(a, t.wall.id, lines.0, lines.1);
                }
            }
        }
    }
}

/// The bottom of `w` (absolute z) and its top along it, over that: what the roof makes of it, or a ceiling that slopes.
fn top_line(model: &ArchModel, w: &Wall) -> Option<(f64, Vec<Vec2>)> {
    let (base, top) = crate::wall_top::wall_span(model, w)?;
    let straight = crate::roof_parts::straight(model);
    let roof = crate::outer_side::with_footprint(model, w.base_level, |fp| crate::wall_top::roof_top_polyline_in(&straight, fp, w, base, top));
    let line = roof.map(|l| past_ends(l, w.thickness)).or_else(|| crate::ceiling::vault::risen_top(model, w, base, top));
    Some((base, line.unwrap_or_else(|| vec![Vec2::new(0.0, top - base), Vec2::new(w.length(), top - base)])))
}

/// `line` going on by `by` past its two ends as it runs there: at a corner the outer layers do.
fn past_ends(mut line: Vec<Vec2>, by: f64) -> Vec<Vec2> {
    let on = |a: Vec2, b: Vec2| (a.x - b.x).abs().gt(&EPS).then(|| a + (a - b) * (by / (a.x - b.x).abs()));
    if let [a, b, ..] = line.as_slice()
        && let Some(p) = on(*a, *b)
    {
        line.insert(0, p);
    }
    if let [.., b, a] = line.as_slice()
        && let Some(p) = on(*a, *b)
    {
        line.push(p);
    }
    line
}

/// The bottom and the top of `w` beside the place `p` (absolute z).
fn rises(model: &ArchModel, w: &Wall, p: Vec2) -> Option<(f64, f64)> {
    let (base, line) = top_line(model, w)?;
    let u = w.path()?.project(p).0.clamp(0.0, w.length());
    Some((base, base + height_on(&line, u)))
}

/// From where to where `other` passes through the layers of `host` at the place `p` (absolute z); a side to which it goes as
/// far as `host` does is endless. `None` when one of them is not there.
pub fn passes(model: &ArchModel, host: &Wall, other: &Wall, p: Vec2) -> Option<(f64, f64)> {
    let ((bottom, top), (from, to)) = (rises(model, host, p)?, rises(model, other, p)?);
    Some((if from > bottom + AS_HIGH { from } else { f64::NEG_INFINITY }, if to < top - AS_HIGH { to } else { f64::INFINITY }))
}

/// The net area of each layer of `layers`, as made without openings (m2): what its pieces cover seen square to the wall, up
/// to the wall's own top under a roof or a sloped ceiling, less the holes for its doors and windows, each once. Over a lower
/// wall that ends on this one its layers go on.
pub fn net_areas(model: &ArchModel, layers: &WallLayers<'_>) -> Vec<f64> {
    let none = || vec![0.0; layers.pieces.len()];
    let Some(w) = model.wall(layers.wall) else { return none() };
    let Some((base, line)) = top_line(model, w) else { return none() };
    let split = w.split.as_ref().map(|s| s.height);
    let (from, to) = match layers.part {
        WallPart::Whole => (0.0, f64::INFINITY),
        WallPart::Below => (0.0, split.unwrap_or(f64::INFINITY)),
        WallPart::Above => (split.unwrap_or(0.0), f64::INFINITY),
    };
    let holes: Vec<Hole> = model.openings_on(w.id).into_iter().filter(|o| o.kind != OpeningKind::Niche).filter_map(Hole::of).collect();
    let area = |l: usize, p: &LayerPiece, v: (f64, f64)| {
        let v = (v.0.max(from), v.1.min(to));
        let (u0, u1) = ((p.outer.0 + p.inner.0) / 2.0, (p.outer.1 + p.inner.1) / 2.0);
        let width = layers.ty.layers.get(l).map_or(0.0, |l| l.thickness);
        if v.1 <= v.0 || u1 - u0 <= EPS || width <= EPS {
            return 0.0;
        }
        // On a curved wall an outer layer is longer than an inner one.
        polygon_area(&layers.ring(l, p)) / width / (u1 - u0) * net_area(&line, (u0, u1), v, &holes)
    };
    let beside = |l: usize, n: &Notch| {
        let Some(other) = model.wall(n.by) else { return 0.0 };
        let at = layers.path.point((n.piece.outer.0 + n.piece.outer.1) / 2.0, 0.0);
        let Some((a, b)) = passes(model, w, other, at) else { return 0.0 };
        area(l, &n.piece, (0.0, a - base)) + area(l, &n.piece, (b - base, f64::INFINITY))
    };
    let whole = layers.pieces.iter().enumerate().map(|(l, pieces)| pieces.iter().map(|p| area(l, p, (from, to))).sum::<f64>());
    let notches = layers.notches.iter().enumerate().map(|(l, all)| all.iter().map(|n| beside(l, n)).sum::<f64>());
    whole.zip(notches).map(|(a, b)| a + b).collect()
}

/// The height at `x` of the line `top`, points along a wall that rise in `x`.
fn height_on(top: &[Vec2], x: f64) -> f64 {
    let over = top.windows(2).find_map(|w| match w {
        [a, b] if x >= a.x && x <= b.x && b.x - a.x > EPS => Some(a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x)),
        _ => None,
    });
    over.or_else(|| if top.first().is_some_and(|p| x < p.x) { top.first() } else { top.last() }.map(|p| p.y)).unwrap_or(0.0)
}

/// A hole in a wall, along it and up from its bottom (m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    pub u: (f64, f64),
    pub v: (f64, f64),
}

impl Hole {
    fn of(o: &cadcraft_doc::Opening) -> Option<Hole> {
        let more = crate::opening::cut_allowance(o);
        let half = (o.width + more) / 2.0;
        let h = Hole { u: (o.offset - half, o.offset + half), v: (o.sill, o.sill + o.height + more) };
        [h.u.0, h.u.1, h.v.0, h.v.1].iter().all(|v| v.is_finite()).then_some(h)
    }
}

/// The area of a wall between `u` along it and `v` up it, under the line `top` (points along it, rising in `x`), less what
/// `holes` take out of it. Holes that overlap count once.
pub fn net_area(top: &[Vec2], u: (f64, f64), v: (f64, f64), holes: &[Hole]) -> f64 {
    let mut at: Vec<f64> = vec![u.0, u.1];
    at.extend(top.iter().map(|p| p.x));
    at.extend(holes.iter().flat_map(|h| [h.u.0, h.u.1]));
    // Where the top passes a height at which something starts or stops, the area changes its slope too.
    let levels = holes.iter().flat_map(|h| [h.v.0, h.v.1]).chain([v.0, v.1]);
    let levels: Vec<f64> = levels.collect();
    for w in top.windows(2) {
        let [a, b] = w else { continue };
        let rise = b.y - a.y;
        at.extend(
            levels.iter().filter(|_| rise.abs() > EPS).map(|z| (z - a.y) / rise).filter(|t| (0.0..=1.0).contains(t)).map(|t| a.x + (b.x - a.x) * t),
        );
    }
    at.retain(|x| *x >= u.0 && *x <= u.1);
    at.sort_by(f64::total_cmp);
    at.windows(2)
        .filter_map(|w| match w {
            [a, b] if b - a > EPS => Some((*a, *b)),
            _ => None,
        })
        .map(|(a, b)| {
            // In between everything is straight, so the middle says it all.
            let mid = (a + b) / 2.0;
            let high = height_on(top, mid).min(v.1);
            let mut spans: Vec<(f64, f64)> =
                holes.iter().filter(|h| h.u.0 < mid && h.u.1 > mid).map(|h| (h.v.0.max(v.0), h.v.1.min(high))).filter(|s| s.1 > s.0).collect();
            spans.sort_by(|x, y| x.0.total_cmp(&y.0));
            let (mut gone, mut seen) = (0.0, v.0);
            for s in spans {
                gone += (s.1 - s.0.max(seen)).max(0.0);
                seen = seen.max(s.1);
            }
            ((high - v.0).max(0.0) - gone).max(0.0) * (b - a)
        })
        .sum()
}

/// How each layer is filled where a plan or a section shows it, by its number from 0.
pub fn fill_of(ty: &WallType, layer: usize) -> &str {
    ty.layers
        .get(layer)
        .map_or(cadcraft_doc::arch::NO_FILL, |l| if l.role() == LayerFunction::Air { cadcraft_doc::arch::NO_FILL } else { l.filling() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::Opening;
    use cadcraft_doc::arch::{BelowPart, WallLayer};

    fn layer(thickness: f64, function: LayerFunction) -> WallLayer {
        WallLayer { material: function.key().into(), thickness, function: Some(function), ..WallLayer::default() }
    }

    fn ty(name: &str, layers: &[(f64, LayerFunction)]) -> WallType {
        WallType { name: name.into(), layers: layers.iter().map(|(t, f)| layer(*t, *f)).collect(), rules: true, ..WallType::default() }
    }

    use LayerFunction::{Air, Board, Finish, Insulation, Sheathing, Structure};

    fn model() -> ArchModel {
        let mut m = ArchModel::default();
        m.types.push(ty("Six", &[(0.09, Finish), (0.025, Air), (0.012, Sheathing), (0.14, Structure), (0.038, Insulation), (0.013, Board)]));
        m.types.push(ty("Part", &[(0.013, Board), (0.089, Structure), (0.013, Board)]));
        m.types.push(ty("Clad", &[(0.02, Finish), (0.09, Structure), (0.013, Board)]));
        m
    }

    fn wall(m: &mut ArchModel, name: &str, a: (f64, f64), b: (f64, f64), exterior: bool) -> ArchId {
        let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
        w.wall_type = name.into();
        w.exterior = exterior;
        m.follow_type(&mut w);
        m.push_wall(w)
    }

    fn house(m: &mut ArchModel, name: &str) {
        let at = [(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)];
        for i in 0..4 {
            wall(m, name, at[i], at[(i + 1) % 4], true);
        }
    }

    fn of<'a, 'm>(all: &'a [WallLayers<'m>], id: ArchId) -> &'a WallLayers<'m> {
        all.iter().find(|l| l.wall == id).unwrap()
    }

    fn spans(l: &WallLayers<'_>, k: usize, want: &[(f64, f64)]) {
        let got = l.boundary_spans(k);
        assert_eq!(got.len(), want.len(), "boundary {k}: {got:?}, not {want:?}");
        for (g, w) in got.iter().zip(want) {
            assert!((g.0 - w.0).abs() < 1e-9 && (g.1 - w.1).abs() < 1e-9, "boundary {k}: {got:?}, not {want:?}");
        }
    }

    fn covered(all: &[WallLayers<'_>]) -> f64 {
        all.iter().flat_map(|l| (0..l.pieces.len()).flat_map(|k| l.rings(k))).map(|r| polygon_area(&r)).sum()
    }

    #[test]
    fn a_wall_no_type_rules_has_no_layers() {
        let mut m = model();
        house(&mut m, "Exterior");
        assert!(wall_layers(&m, true).is_empty());
        for t in &mut m.types {
            t.rules = false;
        }
        assert!(wall_layers(&m, true).is_empty());
    }

    #[test]
    fn like_walls_meet_layer_by_layer_and_cover_the_plan_once() {
        let mut m = model();
        house(&mut m, "Six");
        let all = wall_layers(&m, false);
        let at = [-0.159, -0.069, -0.044, -0.032, 0.108, 0.146, 0.159];
        let south = of(&all, ArchId(0));
        for (k, n) in at.into_iter().enumerate() {
            assert!((south.offsets[k] - n).abs() < 1e-12);
            spans(south, k, &[(n, 6.0 - n)]);
        }
        assert!((covered(&all) - (6.318 * 4.318 - 5.682 * 3.682)).abs() < 1e-9);
    }

    #[test]
    fn studs_go_on_to_studs_at_a_t_and_through_a_crossing() {
        let mut m = model();
        house(&mut m, "Six");
        let up = wall(&mut m, "Part", (3.0, 0.0), (3.0, 4.0), false);
        let over = wall(&mut m, "Part", (0.0, 2.0), (6.0, 2.0), false);
        let all = wall_layers(&m, false);
        let south = of(&all, ArchId(0));
        spans(south, 4, &[(0.108, 5.892)]);
        spans(south, 5, &[(0.146, 2.9555), (3.0445, 5.854)]);
        spans(of(&all, up), 1, &[(0.108, 3.892)]);
        spans(of(&all, up), 0, &[(0.159, 1.9555), (2.0445, 3.841)]);
        spans(of(&all, over), 1, &[(0.108, 2.9555), (3.0445, 5.892)]);
        spans(of(&all, over), 0, &[(0.159, 2.9425), (3.0575, 5.841)]);
        let b = 0.115;
        let want = 6.318 * 4.318 - 5.682 * 3.682 + b * 3.682 + b * 5.682 - b * b;
        assert!((covered(&all) - want).abs() < 1e-9, "{} is not {want}", covered(&all));
    }

    #[test]
    fn unlike_walls_meet_main_layer_to_main_layer_and_still_cover_the_corner_once() {
        let mut m = model();
        let a = wall(&mut m, "Six", (0.0, 0.0), (6.0, 0.0), true);
        let b = wall(&mut m, "Clad", (6.0, 0.0), (6.0, 4.0), true);
        let all = wall_layers(&m, false);
        // Both have their outside right of them. The studs of `a` lie from -0.032 to 0.108, those of `b`, which goes up at
        // x = 6, from 5.9585 to 6.0485 (its middle is 0.0035 out of the wall's).
        let (la, lb) = (of(&all, a), of(&all, b));
        let half = 0.123 / 2.0;
        let (o, i) = (6.0 + half - 0.02, 6.0 - half + 0.013);
        assert!((la.pieces[3][0].outer.1 - o).abs() < 1e-9 && (la.pieces[3][0].inner.1 - i).abs() < 1e-9, "{:?}", la.pieces[3]);
        assert!((lb.pieces[1][0].outer.0 + 0.032).abs() < 1e-9 && (lb.pieces[1][0].inner.0 - 0.108).abs() < 1e-9, "{:?}", lb.pieces[1]);
        // Drywall meets drywall.
        assert!((la.pieces[5][0].inner.1 - (6.0 - half)).abs() < 1e-9 && (lb.pieces[2][0].inner.0 - 0.159).abs() < 1e-9);
        let want: f64 = solve_joins(&m).iter().map(|s| polygon_area(&s.polygon)).sum();
        assert!((covered(&all) - want).abs() < 1e-9);
    }

    /// The main wall of a T may be drawn as two walls in line, in either direction.
    #[test]
    fn a_t_against_two_walls_in_line_is_the_same_t() {
        for turned in [false, true] {
            let mut m = model();
            let (a, b) = ((0.0, 0.0), (6.0, 0.0));
            let one = wall(&mut m, "Part", a, (3.0, 0.0), false);
            let two = if turned { wall(&mut m, "Part", b, (3.0, 0.0), false) } else { wall(&mut m, "Part", (3.0, 0.0), b, false) };
            let stem = wall(&mut m, "Part", (3.0, 3.0), (3.0, 0.0), false);
            let all = wall_layers(&m, false);
            // The studs of the stem end on the studs of the wall, at 0.0445 from its line.
            let studs = of(&all, stem).pieces[1][0];
            assert!((studs.outer.1 - (3.0 - 0.0445)).abs() < 1e-9, "turned {turned}: {studs:?} {:?}", solve_joins(&m));
            let left = of(&all, one);
            let near = left.pieces.iter().filter(|p| p.iter().any(|p| (p.outer.1 - (3.0 - 0.0445)).abs() < 1e-9)).count();
            assert_eq!(near, 1, "only the board on the stem's side makes room, turned {turned}: {:?}", left.pieces);
            let whole = 6.0 * 0.115 + (3.0 - 0.0575) * 0.115;
            assert!((covered(&all) - whole).abs() < 1e-9, "{} is not {whole}", covered(&all));
            assert!(of(&all, two).pieces.iter().all(|p| p.len() == 1));
        }
    }

    /// Two walls that end on one from its two sides, at the same place, are two Ts.
    #[test]
    fn walls_that_end_on_both_sides_of_one_each_end_on_it() {
        let mut m = model();
        let host = wall(&mut m, "Part", (0.0, 0.0), (6.0, 0.0), false);
        let up = wall(&mut m, "Part", (3.0, 0.0), (3.0, 3.0), false);
        let down = wall(&mut m, "Part", (3.0, -3.0), (3.0, 0.0), false);
        let all = wall_layers(&m, false);
        let whole = 6.0 * 0.115 + 2.0 * (3.0 - 0.0575) * 0.115;
        assert!((covered(&all) - whole).abs() < 1e-9, "{} is not {whole}", covered(&all));
        // The studs of the host go through, those of the others end on them.
        spans(of(&all, host), 1, &[(0.0, 6.0)]);
        assert_eq!(of(&all, host).pieces.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1, 2]);
        assert!((of(&all, up).pieces[1][0].outer.0 - 0.0445).abs() < 1e-9);
        assert!((of(&all, down).pieces[1][0].outer.1 - (3.0 - 0.0445)).abs() < 1e-9);
        // On a wall without layers they end at its faces.
        m.walls[0].wall_type = "Interior".into();
        let all = wall_layers(&m, false);
        assert!((of(&all, up).pieces[1][0].outer.0 - 0.0575).abs() < 1e-9);
        assert!((covered(&all) - 2.0 * (3.0 - 0.0575) * 0.115).abs() < 1e-9);
    }

    #[test]
    fn a_crossing_drawn_as_four_walls_is_a_crossing() {
        let mut m = model();
        for end in [(3.0, 0.0), (0.0, 3.0), (-3.0, 0.0), (0.0, -3.0)] {
            wall(&mut m, "Part", (0.0, 0.0), end, false);
        }
        let all = wall_layers(&m, false);
        let whole = 6.0 * 0.115 + 2.0 * (3.0 - 0.0575) * 0.115;
        assert!((covered(&all) - whole).abs() < 1e-9, "{} is not {whole}", covered(&all));
        assert!((of(&all, ArchId(1)).pieces[1][0].outer.0 - 0.0445).abs() < 1e-9);
    }

    /// Worked out by hand: a wall 1 m high that ends on one of 2.4 m takes 0.089 m of its board out up to 1 m.
    #[test]
    fn over_a_lower_wall_the_layers_go_on() {
        let mut m = model();
        let host = wall(&mut m, "Part", (0.0, 0.0), (6.0, 0.0), false);
        let low = wall(&mut m, "Part", (3.0, 0.0), (3.0, 3.0), false);
        m.walls[1].height = 1.0;
        let all = wall_layers(&m, false);
        let areas = net_areas(&m, of(&all, host));
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        // The type's outside is on the right of an inside wall: its last layer is on the left, where the other wall is.
        assert!(near(areas[0], 14.4) && near(areas[1], 14.4) && near(areas[2], 14.4 - 0.089), "{areas:?}");
        assert!(near(net_areas(&m, of(&all, low))[1], 3.0 - 0.0445));
        m.walls[1].height = 2.4;
        let all = wall_layers(&m, false);
        assert!(near(net_areas(&m, of(&all, host))[2], 14.4 - 0.089 * 2.4));
    }

    /// Worked out by hand: under a roof that rises 0.5 in 1 from 2.4 m over the outer faces, a wall across it goes up to the
    /// underside: the gable by the roof of its own, the inside wall because its rooms have a ceiling that follows the roof.
    #[test]
    fn a_gable_and_a_wall_under_a_sloped_ceiling_have_their_triangle() {
        use cadcraft_doc::arch::{Roof, RoofDirective, Room};
        let mut m = model();
        house(&mut m, "Part");
        (m.walls[1].roof_directive, m.walls[3].roof_directive) = (RoofDirective::Gable, RoofDirective::Gable);
        m.walls.iter_mut().for_each(|w| w.height = 2.4);
        let inside = wall(&mut m, "Part", (3.0, 0.0), (3.0, 4.0), false);
        m.walls[4].height = 2.4;
        let h = 0.0575;
        for (x0, x1) in [(h, 3.0 - h), (3.0 + h, 6.0 - h)] {
            let polygon = vec![Vec2::new(x0, h), Vec2::new(x1, h), Vec2::new(x1, 4.0 - h), Vec2::new(x0, 4.0 - h)];
            m.push_room(Room { polygon, flat_ceiling: false, ..Room::default() });
        }
        let seed = Roof { pitch_rise: 6.0, pitch_run: 12.0, overhang: 0.4, thickness: 0.2, ..Roof::default() };
        let roof = crate::roof::build_roof(&m, 0, &seed).unwrap();
        m.push_roof(roof);
        let all = wall_layers(&m, false);
        // From y = -e to y = 4 + e it is 2.4 m, and over that 0.5 for each metre from the nearer outer face.
        let by_hand = |e: f64| (4.0 + 2.0 * e) * 2.4 + 0.5 * ((2.0 + h).powi(2) - (h - e).powi(2));
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        let gable = net_areas(&m, of(&all, ArchId(1)));
        // The outer board goes from outer face to outer face at its outside and 0.013 less at its inside: 0.051 in the middle.
        assert!(near(gable[1], by_hand(0.0)), "{} is not {}", gable[1], by_hand(0.0));
        assert!(near(gable[0], by_hand(0.051)), "{} is not {}", gable[0], by_hand(0.051));
        // The studs of the inside wall end on those of the outside ones, 0.0445 from their lines.
        let studs = net_areas(&m, of(&all, inside))[1];
        assert!(near(studs, by_hand(-0.0445)), "{studs} is not {}", by_hand(-0.0445));
    }

    /// There are more places where walls end than there are walls.
    #[test]
    fn a_corner_after_walls_that_stand_alone_is_cleaned_up_too() {
        let mut m = model();
        for i in 0..4 {
            wall(&mut m, "Part", (0.0, 5.0 + f64::from(i)), (3.0, 5.0 + f64::from(i)), false);
        }
        let a = wall(&mut m, "Six", (0.0, 0.0), (6.0, 0.0), true);
        wall(&mut m, "Clad", (6.0, 0.0), (6.0, 4.0), true);
        let studs = of(&wall_layers(&m, false), a).pieces[3][0];
        assert!((studs.outer.1 - (6.0 + 0.0615 - 0.02)).abs() < 1e-9, "{studs:?}");
    }

    #[test]
    fn a_slanting_t_cuts_slanting_ends_and_covers_once() {
        let mut m = model();
        wall(&mut m, "Six", (0.0, 0.0), (6.0, 0.0), true);
        wall(&mut m, "Part", (3.0, 0.0), (5.0, 2.0), false);
        let want: f64 = solve_joins(&m).iter().map(|s| polygon_area(&s.polygon)).sum();
        let got = covered(&wall_layers(&m, false));
        assert!((got - want).abs() < 1e-9, "{got} is not {want}");
    }

    #[test]
    fn a_curved_wall_has_bands_along_its_curve() {
        let mut m = model();
        let id = wall(&mut m, "Part", (0.0, 0.0), (4.0, 0.0), false);
        let arc = cadcraft_doc::arch::curve::OvalArc::through(Vec2::ZERO, Vec2::new(2.0, 2.0), Vec2::new(4.0, 0.0)).unwrap();
        assert!(m.walls[0].set_arc(&arc));
        let all = wall_layers(&m, true);
        let l = of(&all, id);
        assert_eq!(l.pieces.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1, 1]);
        // Half a circle of radius 2: each band is pi r t.
        for (k, piece) in l.pieces.iter().enumerate() {
            let r = 2.0 + (l.offsets[k] + l.offsets[k + 1]) / 2.0;
            let t = l.ty.layers[k].thickness;
            let got = polygon_area(&l.ring(k, &piece[0]));
            assert!((got - std::f64::consts::PI * r * t).abs() < 2e-3 * got, "layer {k}: {got}");
        }
    }

    #[test]
    fn openings_stop_every_layer_in_a_plan() {
        let mut m = model();
        let id = wall(&mut m, "Part", (0.0, 0.0), (4.0, 0.0), false);
        m.push_opening(Opening::new(id, 2.0, 0.9, 2.1, OpeningKind::Door));
        let all = wall_layers(&m, true);
        for k in 0..4 {
            spans(of(&all, id), k, &[(0.0, 1.49), (2.51, 4.0)]);
        }
        spans(of(&wall_layers(&m, false), id), 0, &[(0.0, 4.0)]);
    }

    #[test]
    fn a_pony_wall_has_the_layers_of_both_parts() {
        let mut m = model();
        m.types.push(ty("Base", &[(0.2, Structure)]));
        m.types.push(WallType {
            below: Some(BelowPart { wall_type: "Base".into(), height: 0.9 }),
            ..ty("On a base", &[(0.09, Structure), (0.013, Board)])
        });
        let id = wall(&mut m, "On a base", (0.0, 0.0), (4.0, 0.0), true);
        let w = m.wall(id).unwrap();
        assert!((w.thickness - 0.2).abs() < 1e-12 && w.split.as_ref().is_some_and(|s| (s.upper_thickness - 0.103).abs() < 1e-12));
        let all = wall_layers(&m, true);
        let parts: Vec<_> = all.iter().map(|l| (l.part, l.pieces.len())).collect();
        assert_eq!(parts, [(WallPart::Below, 1), (WallPart::Above, 2)]);
        let areas: Vec<Vec<f64>> = all.iter().map(|l| net_areas(&m, l)).collect();
        assert!((areas[0][0] - 4.0 * 0.9).abs() < 1e-9 && (areas[1][0] - 4.0 * 1.5).abs() < 1e-9, "{areas:?}");
    }

    #[test]
    fn upper_parts_out_of_the_middle_still_meet_in_clean_corners() {
        for turned in [false, true] {
            let mut m = model();
            m.types.push(ty("Base", &[(0.09, Finish), (0.2, Structure)]));
            m.types.push(WallType {
                below: Some(BelowPart { wall_type: "Base".into(), height: 0.9 }),
                ..ty("On a base", &[(0.013, Board), (0.089, Structure), (0.013, Board)])
            });
            let at = [(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)];
            for i in 0..4 {
                let (a, b) = (at[i], at[(i + 1) % 4]);
                let (a, b) = if turned { (b, a) } else { (a, b) };
                wall(&mut m, "On a base", a, b, true);
            }
            let all = wall_layers(&m, false);
            let high: Vec<_> = all.iter().filter(|l| l.part == WallPart::Above).collect();
            let area: f64 = high.iter().flat_map(|l| (0..3).flat_map(|i| l.rings(i))).map(|r| polygon_area(&r).abs()).sum();
            // Its faces are 0.068 m outside the line and 0.047 m inside it, all round.
            let want = (6.0 + 0.136) * (4.0 + 0.136) - (6.0 - 0.094) * (4.0 - 0.094);
            assert!((area - want).abs() < 1e-9, "{area} {want}");
            let far = high.iter().flat_map(|l| l.rings(0)).flatten().fold(f64::INFINITY, |a, p| a.min(p.y));
            assert!((far + 0.068).abs() < 1e-9, "{far}");
        }
    }

    /// Worked out by hand: a wall 4 m long, 2.4 m high, a door of 0.9 x 2.1 whose hole is 1.02 x 2.22 and a window of
    /// 1.0 x 1.2 at 0.9 whose hole is 1.12 x 1.32.
    #[test]
    fn the_net_area_of_a_layer_leaves_out_each_hole_once() {
        let mut m = model();
        let id = wall(&mut m, "Part", (0.0, 0.0), (4.0, 0.0), false);
        m.push_opening(Opening::new(id, 1.0, 0.9, 2.1, OpeningKind::Door));
        let mut win = Opening::new(id, 3.0, 1.0, 1.2, OpeningKind::Window);
        win.sill = 0.9;
        m.push_opening(win);
        let all = wall_layers(&m, false);
        for a in net_areas(&m, of(&all, id)) {
            assert!((a - (9.6 - 1.02 * 2.22 - 1.12 * 1.32)).abs() < 1e-9, "{a}");
        }
    }

    #[test]
    fn a_net_area_under_a_slope_and_with_holes_that_overlap() {
        // From 2 m high to 4 m high over 4 m: 12 m2. A hole that sticks out of the top counts up to it.
        let top = [Vec2::new(0.0, 2.0), Vec2::new(4.0, 4.0)];
        assert!((net_area(&top, (0.0, 4.0), (0.0, 9.0), &[]) - 12.0).abs() < 1e-9);
        let hole = Hole { u: (0.0, 2.0), v: (2.5, 10.0) };
        // Over the first two metres the top goes from 2 to 3: over 2.5 there is a triangle of 1 x 0.5 / 2.
        assert!((net_area(&top, (0.0, 4.0), (0.0, 9.0), &[hole]) - 11.75).abs() < 1e-9);
        let two = [Hole { u: (1.0, 2.0), v: (0.0, 1.0) }, Hole { u: (1.5, 2.5), v: (0.5, 1.5) }];
        assert!((net_area(&top, (0.0, 4.0), (0.0, 9.0), &two) - (12.0 - 1.75)).abs() < 1e-9);
        // Between 1 m and 3 m up: 1 m to 2 m high over the first two metres, then 2 m.
        assert!((net_area(&top, (0.0, 4.0), (1.0, 3.0), &[]) - 7.0).abs() < 1e-9);
    }

    #[test]
    fn hostile_walls_do_no_harm() {
        let mut m = model();
        for (a, b) in [((0.0, 0.0), (0.05, 0.0)), ((0.05, 0.0), (0.05, 0.05)), ((0.05, 0.05), (0.0, 0.0)), ((f64::NAN, 0.0), (1.0, 0.0))] {
            wall(&mut m, "Six", a, b, true);
        }
        for l in wall_layers(&m, true) {
            for k in 0..l.pieces.len() {
                assert!(l.rings(k).iter().flatten().all(|p| p.is_finite()));
            }
        }
    }
}
