//! Which plants of a scene are a lawn, of what colour, and the ground each lawn covers.
//!
//! A lawn is known by what it is: items of the category Plants, all of each no higher than [`TALLEST`]
//! where it stands and at least twice as wide, whose loose sheets (its blades) laid flat would cover
//! [`COVER`] of the ground they stand on, and which together with the others like it that they touch make
//! a carpet of [`LEAST_AREA`]. Grass up to [`NEARLY`] as high is part of a lawn that has as much lower
//! grass. A tuft or a small tile on its own, a tall meadow, a scatter of small plants and a rug are none.
//!
//! Seen from above a lawn is mostly the earth between its blades, so a lawn has a sod: a flat piece as
//! large as the ground the blades stand on, just above it. It says which earth belongs to the lawn and is
//! never seen itself.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use cadcraft_arch3d::copies::{Place, Placed};

use crate::types::Mesh;

/// The highest a lawn stands (m).
const TALLEST: f64 = 0.1;
/// How high grass among that of a lawn stands (m). The geometry pass looks for the shadows on a lawn this
/// far above its blades (`OVER_A_LAWN` in `shaders/drawing_geometry.wgsl`).
const NEARLY: f64 = 0.125;
/// The least share of the ground the blades of a lawn cover.
const COVER: f64 = 0.3;
/// The least area of a lawn (m2).
const LEAST_AREA: f64 = 4.0;
/// The side of the squares the ground under one object is measured in (m).
const FOOTPRINT: f64 = 0.1;
/// Where those squares begin: tiles often end on a round number, which must not be the border of one.
const FIRST: f64 = 0.37;
/// The side of the squares lawns are put together from, and the height of a step between two (m).
const SQUARE: f64 = 0.25;
const STEP: f64 = 0.5;
/// Copies whose sizes differ by no more than about this factor are measured once.
const ONE_SIZE: f64 = 1.25;
/// How far the sod lies above the foot of the blades (m): over the earth, under a flagstone.
const SOD: f64 = 0.01;
/// The part of a blade, from the ground up, that stands on the ground it belongs to; the rest may lean
/// over a path.
const FOOT: f64 = 0.35;
/// The most squares of [`FOOTPRINT`] of a gap between the blades; a larger one is a hole in the lawn.
const GAP: usize = 20;
/// Lawns whose colours are nearer than this (the distance in sRGB, 0..=1) are of one colour.
const ONE_COLOUR: f64 = 0.1;
/// The most colours lawns are told apart by (`GROUPS` in `shaders/drawing.wgsl`).
pub(crate) const COLOURS: usize = 16;

/// What a symbol is, in its own space.
struct Shape {
    lo: [f64; 3],
    hi: [f64; 3],
    /// Some of its corners, by which it is known again ([`corners`]).
    corners: Vec<[f64; 3]>,
    /// The ground it covers by the size it is placed at ([`size_class`]).
    sizes: BTreeMap<[i32; 3], Turf>,
}

/// The ground a symbol covers at one size, in its own space.
#[derive(Default)]
struct Turf {
    /// A point for every square it stands on, none when it is too thin for a lawn.
    stands: Vec<[f64; 3]>,
    /// The ground under its blades as rectangles: x and y of two corners.
    sod: Vec<[f64; 4]>,
    /// How large the blades of each of its parts are.
    areas: Vec<f64>,
}

/// A square of the ground and the step it lies on.
type Square = [i32; 3];

/// An object that could be a piece of a lawn, by itself.
struct Piece {
    run: Range<usize>,
    squares: Vec<Square>,
    /// No higher than [`TALLEST`].
    low: bool,
    size: [i32; 3],
}

/// The lawns of a scene.
#[derive(Default)]
pub(crate) struct SceneLawns {
    /// For each mesh the number of the colour of the lawn it is grass of.
    pub grass: Vec<Option<u8>>,
    /// Linear, at most [`COLOURS`].
    pub colours: Vec<[f32; 3]>,
    /// The triangles of the sods: a corner in the scene and the number of the colour.
    pub sod: Vec<[f32; 4]>,
}

/// The symbols looked at so far.
#[derive(Default)]
pub(crate) struct Lawns {
    /// `None` for a symbol without a corner or a space of its own. An item of the library can change while the
    /// program runs: what is known of a symbol holds while its corners are the same.
    shapes: BTreeMap<String, Option<Shape>>,
}

impl Lawns {
    /// The lawns among `meshes` (the meshes of a scene that have a draw). `leaves` says which of them are
    /// loose sheets and `colour` what colour a material has.
    pub fn of(&mut self, meshes: &[&Mesh], leaves: &[bool], colour: impl Fn(&str) -> [f32; 3]) -> SceneLawns {
        let mut grass = Vec::new();
        let mut at = 0;
        while at < meshes.len() {
            let run = object(meshes, at);
            at = run.end;
            grass.extend(self.piece(meshes, leaves, run));
        }
        let wide = carpets(&grass);
        grass.retain(|p| p.squares.iter().any(|s| wide.contains(s)));
        let mut known = BTreeMap::new();
        let mut look = |m: &Mesh| *known.entry(m.material.clone()).or_insert_with(|| colour(&m.material));
        let own: Vec<_> = grass.iter().map(|p| self.mean_colour(p, meshes, &mut look)).collect();
        let (group, colours) = groups(&own);
        let mut out = SceneLawns { grass: vec![None; meshes.len()], colours, sod: Vec::new() };
        for (piece, group) in grass.iter().zip(group) {
            for i in piece.run.clone().filter(|i| leaves.get(*i) == Some(&true)) {
                out.grass[i] = Some(group);
            }
            self.lay_sod(piece, meshes, group, &mut out.sod);
        }
        out
    }

    /// The object `run` if it could be a piece of a lawn, by itself.
    fn piece(&mut self, meshes: &[&Mesh], leaves: &[bool], run: Range<usize>) -> Option<Piece> {
        let (own, blades) = (meshes.get(run.clone())?, leaves.get(run.clone())?);
        let placed = &own.first()?.copy_of.as_ref()?.placed;
        if !placed.plant || !blades.contains(&true) {
            return None;
        }
        let known = self.shapes.get(&placed.symbol).is_some_and(|s| s.as_ref().is_none_or(|s| s.is_of(own, placed)));
        if !known {
            self.shapes.insert(placed.symbol.clone(), extent(own, placed));
        }
        let shape = self.shapes.get_mut(&placed.symbol)?.as_mut()?;
        let tall = low_and_wide(shape, placed)?;
        let size = size_class(&placed.place);
        if !shape.sizes.contains_key(&size) {
            let turf = measure(own, blades, shape, &placed.place, size).unwrap_or_default();
            shape.sizes.insert(size, turf);
        }
        let square = |p: &[f64; 3]| {
            let p = placed.place.point(*p);
            [(p[0] / SQUARE).floor() as i32, (p[1] / SQUARE).floor() as i32, (p[2] / STEP).floor() as i32]
        };
        let squares: HashSet<Square> = shape.sizes.get(&size)?.stands.iter().map(square).collect();
        (!squares.is_empty()).then(|| Piece { run, squares: squares.into_iter().collect(), low: tall <= TALLEST + 1e-6, size })
    }

    fn turf(&self, piece: &Piece, meshes: &[&Mesh]) -> Option<(&Shape, &Turf, Arc<Placed>)> {
        let placed = &meshes.get(piece.run.start)?.copy_of.as_ref()?.placed;
        let shape = self.shapes.get(&placed.symbol)?.as_ref()?;
        Some((shape, shape.sizes.get(&piece.size)?, placed.clone()))
    }

    /// The colour of the blades of `piece` and how many there are of it.
    fn mean_colour(&self, piece: &Piece, meshes: &[&Mesh], look: &mut impl FnMut(&Mesh) -> [f32; 3]) -> ([f64; 3], f64) {
        let mut sum = ([0.0; 3], 0.0);
        let Some((_, turf, _)) = self.turf(piece, meshes) else { return sum };
        for (mesh, area) in piece.run.clone().filter_map(|i| meshes.get(i)).zip(&turf.areas).filter(|(_, area)| **area > 0.0) {
            let c = look(mesh);
            (0..3).for_each(|k| sum.0[k] += f64::from(c[k]) * area);
            sum.1 += area;
        }
        (sum.0.map(|v| v / sum.1.max(f64::MIN_POSITIVE)), sum.1)
    }

    /// Lay the sod of `piece`. A symbol that does not stand upright has none.
    fn lay_sod(&self, piece: &Piece, meshes: &[&Mesh], group: u8, out: &mut Vec<[f32; 4]>) {
        let Some((shape, turf, placed)) = self.turf(piece, meshes) else { return };
        let up = placed.place.vector([0.0, 0.0, 1.0]);
        if up[2] <= 0.9 * up.iter().map(|v| v * v).sum::<f64>().sqrt() {
            return;
        }
        let corner = |x: f64, y: f64| {
            let p = placed.place.point([x, y, shape.lo[2]]);
            [p[0] as f32, p[1] as f32, (p[2] + SOD) as f32, f32::from(group)]
        };
        for [x0, y0, x1, y1] in &turf.sod {
            let [a, b, c, d] = [corner(*x0, *y0), corner(*x1, *y0), corner(*x1, *y1), corner(*x0, *y1)];
            out.extend([a, b, c, a, c, d]);
        }
    }
}

/// The meshes from `at` on that are of one object.
fn object(meshes: &[&Mesh], at: usize) -> Range<usize> {
    let placed = |i: usize| meshes.get(i).and_then(|m| m.copy_of.as_ref()).map(|c| &c.placed);
    let Some(first) = placed(at) else { return at..at + 1 };
    let end = (at + 1..meshes.len()).find(|i| !placed(*i).is_some_and(|p| Arc::ptr_eq(p, first)));
    at..end.unwrap_or(meshes.len())
}

/// The box around an object in its symbol's space.
fn extent(own: &[&Mesh], placed: &Placed) -> Option<Shape> {
    let back = placed.place.inverse()?;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in own.iter().flat_map(|m| &m.positions) {
        let p = back.point(p.map(f64::from));
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    lo.iter().chain(&hi).all(|v| v.is_finite()).then_some(Shape { lo, hi, corners: corners(own, &back), sizes: BTreeMap::new() })
}

/// Some corners of an object in its symbol's space, and how many it has.
fn corners(own: &[&Mesh], back: &Place) -> Vec<[f64; 3]> {
    let some = |m: &&Mesh| {
        let n = m.positions.len();
        let at = [0, n / 3, n / 2, n.saturating_sub(1)].into_iter().filter_map(|i| m.positions.get(i));
        at.map(|p| back.point(p.map(f64::from))).chain([[n as f64, m.indices.len() as f64, 0.0]]).collect::<Vec<_>>()
    };
    own.iter().flat_map(some).collect()
}

impl Shape {
    /// Whether `own` is a copy of this shape.
    fn is_of(&self, own: &[&Mesh], placed: &Placed) -> bool {
        let Some(back) = placed.place.inverse() else { return true };
        let size = (0..3).map(|k| self.hi[k] - self.lo[k]).fold(0.0, f64::max);
        let same = |(a, b): (&[f64; 3], &[f64; 3])| (0..3).all(|k| (a[k] - b[k]).abs() <= 2e-3 * size);
        let there = corners(own, &back);
        there.len() == self.corners.len() && there.iter().zip(&self.corners).all(same)
    }
}

/// How high a symbol stands where it is placed, if that is as low as a lawn and it is wider than high.
fn low_and_wide(shape: &Shape, placed: &Placed) -> Option<f64> {
    let rows = &placed.place.0;
    // How far the box around the symbol reaches along an axis of the scene.
    let reach = |r: usize| (0..3).map(|k| (rows[r][k] * (shape.hi[k] - shape.lo[k])).abs()).sum::<f64>();
    let tall = reach(2);
    (tall <= NEARLY + 1e-6 && 2.0 * tall <= reach(0).max(reach(1))).then_some(tall)
}

/// The size a symbol is placed at along its axes, in steps of [`ONE_SIZE`].
fn size_class(place: &Place) -> [i32; 3] {
    [0, 1, 2].map(|k| {
        let long = place.0.iter().map(|r| r[k] * r[k]).sum::<f64>().sqrt();
        (long.ln() / ONE_SIZE.ln()).round().clamp(-1000.0, 1000.0) as i32
    })
}

/// What blades stand on a square of the ground of a symbol.
struct Tuft {
    /// A corner of one of them.
    point: [f64; 3],
    /// The box around their feet, empty where they only lean over.
    feet: [f64; 4],
}

/// The ground an object covers at `size`; `None` when its blades cover too little of it. It is measured in
/// the symbol's space, so it is the same whichever copy is seen first.
fn measure(own: &[&Mesh], blades: &[bool], shape: &Shape, place: &Place, size: [i32; 3]) -> Option<Turf> {
    let back = place.inverse()?;
    let scale = size.map(|k| ONE_SIZE.powi(k));
    let foot = shape.lo[2] + FOOT * (shape.hi[2] - shape.lo[2]);
    let mut on: HashMap<[i32; 2], Tuft> = HashMap::new();
    let mut areas = vec![0.0; own.len()];
    for ((mesh, _), area) in own.iter().zip(blades).zip(&mut areas).filter(|((_, leaf), _)| **leaf) {
        let points: Vec<[f64; 3]> = mesh.positions.iter().map(|p| back.point(p.map(f64::from))).collect();
        for p in &points {
            let square = [0, 1].map(|k| (p[k] * scale[k] / FOOTPRINT + FIRST).floor() as i32);
            let none = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
            let tuft = on.entry(square).or_insert(Tuft { point: *p, feet: none });
            if p[2] <= foot {
                let [a, b, c, d] = tuft.feet;
                tuft.feet = [a.min(p[0]), b.min(p[1]), c.max(p[0]), d.max(p[1])];
            }
        }
        let flat = |t: &[u32]| triangle_area(&points, t, scale);
        *area = mesh.indices.chunks_exact(3).filter_map(flat).sum::<f64>();
    }
    let covered = areas.iter().sum::<f64>() >= COVER * FOOTPRINT * FOOTPRINT * on.len() as f64;
    covered.then(|| Turf { sod: sod(&on, scale), stands: on.into_values().map(|t| t.point).collect(), areas })
}

/// The ground under the feet of the blades as rectangles: whole squares, cut where the feet end at the
/// rim. A gap between them is ground of the lawn too.
fn sod(on: &HashMap<[i32; 2], Tuft>, scale: [f64; 3]) -> Vec<[f64; 4]> {
    let mut feet: BTreeMap<[i32; 2], [f64; 4]> = on.iter().filter(|(_, t)| t.feet[0] <= t.feet[2]).map(|(s, t)| ([s[1], s[0]], t.feet)).collect();
    let square = |[y, x]: [i32; 2]| {
        let at = |v: i32, k: usize| (f64::from(v) - FIRST) * FOOTPRINT / scale[k];
        [at(x, 0), at(y, 1), at(x + 1, 0), at(y + 1, 1)]
    };
    for gap in gaps(&feet) {
        feet.insert(gap, square(gap));
    }
    let mut out: Vec<[f64; 4]> = Vec::new();
    // Rows of squares, each as one rectangle as far as it is as wide.
    for ([y, x], own) in &feet {
        let (full, has) = (square([*y, *x]), |by: [i32; 2]| feet.contains_key(&by));
        let beside = [has([*y, x - 1]), has([y - 1, *x]), has([*y, x + 1]), has([y + 1, *x])];
        let part = [0, 1, 2, 3].map(|k| if beside[k] { full[k] } else { own[k] });
        match out.last_mut() {
            Some(last) if beside[0] && last[2] == part[0] && last[1] == part[1] && last[3] == part[3] => last[2] = part[2],
            _ => out.push(part),
        }
    }
    out
}

/// The squares without a foot between others: with one on either side, or of a hole of up to [`GAP`] squares.
fn gaps(feet: &BTreeMap<[i32; 2], [f64; 4]>) -> Vec<[i32; 2]> {
    let sides = |[y, x]: [i32; 2]| [[y, x - 1], [y, x + 1], [y - 1, x], [y + 1, x]];
    let bare = |s: &[i32; 2]| !feet.contains_key(s);
    let mut known: HashSet<[i32; 2]> = HashSet::new();
    let mut out = Vec::new();
    for first in feet.keys().flat_map(|s| sides(*s)).filter(bare) {
        let [left, right, below, above] = sides(first).map(|s| !bare(&s));
        if !known.insert(first) {
            continue;
        }
        if (left && right) || (below && above) {
            out.push(first);
            continue;
        }
        let mut hole = vec![first];
        let mut next = 0;
        while let Some(at) = hole.get(next).copied().filter(|_| hole.len() <= GAP) {
            next += 1;
            let more: Vec<_> = sides(at).into_iter().filter(|s| bare(s) && !hole.contains(s)).collect();
            hole.extend(more);
        }
        if hole.len() <= GAP {
            known.extend(&hole);
            out.extend(hole);
        }
    }
    out
}

/// The area of triangle `t` of a symbol placed `scale` times as large.
fn triangle_area(points: &[[f64; 3]], t: &[u32], scale: [f64; 3]) -> Option<f64> {
    let at = |k: usize| points.get(*t.get(k)? as usize);
    let (a, b, c) = (at(0)?, at(1)?, at(2)?);
    let (p, q) = ([0, 1, 2].map(|k| (b[k] - a[k]) * scale[k]), [0, 1, 2].map(|k| (c[k] - a[k]) * scale[k]));
    let n = [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]];
    Some(0.5 * n.iter().map(|v| v * v).sum::<f64>().sqrt())
}

/// The squares that hang together over [`LEAST_AREA`] of ground or more, as much of it under grass no higher
/// than [`TALLEST`].
fn carpets(grass: &[Piece]) -> HashSet<Square> {
    let mut left: HashMap<Square, bool> = HashMap::new();
    for piece in grass {
        piece.squares.iter().for_each(|s| *left.entry(*s).or_default() |= piece.low);
    }
    let mut wide = HashSet::new();
    while let Some((first, is_low)) = left.iter().next().map(|(s, l)| (*s, *l)) {
        left.remove(&first);
        let mut carpet = vec![(first, is_low)];
        let mut next = 0;
        while let Some(([x, y, z], _)) = carpet.get(next).copied() {
            next += 1;
            for k in 0..27 {
                let by = [x.saturating_add(k % 3 - 1), y.saturating_add(k / 3 % 3 - 1), z.saturating_add(k / 9 - 1)];
                if let Some(is_low) = left.remove(&by) {
                    carpet.push((by, is_low));
                }
            }
        }
        // Two steps of one place are one piece of ground.
        let low = carpet.iter().filter(|(_, is_low)| *is_low).map(|([x, y, _], _)| (*x, *y)).collect::<HashSet<_>>().len();
        if low as f64 * SQUARE * SQUARE >= LEAST_AREA {
            wide.extend(carpet.into_iter().map(|(s, _)| s));
        }
    }
    wide
}

/// Lawns of nearly one colour put together: the number of the colour for each of `own` (linear colours and
/// how much there is of each), and the colours, the most frequent first.
fn groups(own: &[([f64; 3], f64)]) -> (Vec<u8>, Vec<[f32; 3]>) {
    let key = |c: &[f64; 3]| c.map(|v| i32::from(crate::final_render::linear_to_srgb(v as f32)));
    let mut shades: BTreeMap<[i32; 3], ([f64; 3], f64)> = BTreeMap::new();
    for (c, n) in own {
        let sum = shades.entry(key(c)).or_default();
        (0..3).for_each(|k| sum.0[k] += c[k] * n);
        sum.1 += n;
    }
    let near = |a: &[i32; 3], b: &[i32; 3]| {
        let far = (0..3).map(|k| f64::from(a[k] - b[k]).powi(2)).sum::<f64>();
        far.sqrt() / 255.0
    };
    let mut left: Vec<[i32; 3]> = shades.keys().copied().collect();
    let mut found: Vec<(Vec<[i32; 3]>, [f64; 3], f64)> = Vec::new();
    while let Some(first) = left.pop() {
        let mut one = vec![first];
        let mut next = 0;
        while let Some(at) = one.get(next).copied() {
            next += 1;
            let (join, rest) = left.into_iter().partition(|c| near(&at, c) < ONE_COLOUR);
            one.extend::<Vec<_>>(join);
            left = rest;
        }
        let mut sum = ([0.0; 3], 0.0);
        for (c, n) in one.iter().filter_map(|k| shades.get(k)) {
            (0..3).for_each(|k| sum.0[k] += c[k]);
            sum.1 += n;
        }
        found.push((one, sum.0.map(|v| v / sum.1.max(f64::MIN_POSITIVE)), sum.1));
    }
    found.sort_by(|a, b| b.2.total_cmp(&a.2));
    let colours: Vec<[f64; 3]> = found.iter().take(COLOURS).map(|f| f.1).collect();
    let number = |k: &[i32; 3]| {
        let whole = found.iter().take(COLOURS).position(|f| f.0.contains(k));
        let apart = |i: &usize| colours.get(*i).map_or(f64::INFINITY, |c| near(&key(c), k));
        whole.or_else(|| (0..colours.len()).min_by(|a, b| apart(a).total_cmp(&apart(b)))).unwrap_or(0) as u8
    };
    let numbers: BTreeMap<[i32; 3], u8> = shades.keys().map(|k| (*k, number(k))).collect();
    let group = own.iter().map(|(c, _)| numbers.get(&key(c)).copied().unwrap_or(0)).collect();
    (group, colours.into_iter().map(|c| c.map(|v| v as f32)).collect())
}
