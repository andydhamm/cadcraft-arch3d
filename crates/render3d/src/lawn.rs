//! Which plants of a scene are a lawn.
//!
//! A lawn is known by what it is: an item of the category Plants, all of it no higher than
//! [`TALLEST`] where it stands and at least twice as wide, whose loose sheets (its blades) laid flat
//! would cover [`COVER`] of the ground they stand on, and which together with the others like it that
//! it touches makes a carpet of [`LEAST_AREA`]. A tuft or a small tile on its own, a tall meadow, a
//! scatter of small plants and a rug are none.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use cadcraft_arch3d::copies::Placed;

use crate::types::Mesh;

/// The highest a lawn stands (m). The geometry pass looks for the shadows on a lawn this far above its
/// blades (`OVER_A_LAWN` in `shaders/drawing_geometry.wgsl`).
pub(crate) const TALLEST: f64 = 0.1;
/// The least share of the ground the blades of a lawn cover.
const COVER: f64 = 0.3;
/// The least area of a lawn (m2).
const LEAST_AREA: f64 = 4.0;
/// The side of the squares the ground under one object is measured in (m).
const FOOTPRINT: f64 = 0.1;
/// The side of the squares lawns are put together from, and the height of a step between two (m).
const SQUARE: f64 = 0.25;
const STEP: f64 = 0.5;

/// What a symbol is, in its own space.
struct Shape {
    lo: [f64; 3],
    hi: [f64; 3],
    /// A point for every square it stands on, none when it is too thin for a lawn; `None` before a low
    /// copy was seen.
    stands: Option<Vec<[f64; 3]>>,
}

/// A square of the ground and the step it lies on.
type Square = [i32; 3];

/// The symbols looked at so far.
#[derive(Default)]
pub(crate) struct Lawns {
    /// `None` for a symbol without a corner or a space of its own.
    shapes: BTreeMap<String, Option<Shape>>,
}

impl Lawns {
    /// For each of `meshes` (the meshes of a scene that have a draw) whether it is grass of a lawn.
    /// `leaves` says which of them are loose sheets.
    pub fn of(&mut self, meshes: &[&Mesh], leaves: &[bool]) -> Vec<bool> {
        let mut grass = Vec::new();
        let mut at = 0;
        while at < meshes.len() {
            let run = object(meshes, at);
            if let (Some(own), Some(blades)) = (meshes.get(run.clone()), leaves.get(run.clone()))
                && let Some(squares) = self.stands_on(own, blades)
            {
                grass.push((run.clone(), squares));
            }
            at = run.end;
        }
        let wide = carpets(&grass);
        let mut out = vec![false; meshes.len()];
        for (run, squares) in grass {
            if squares.iter().any(|s| wide.contains(s)) {
                run.filter(|i| leaves.get(*i) == Some(&true)).for_each(|i| out[i] = true);
            }
        }
        out
    }

    /// The squares an object stands on that could be a piece of a lawn, by itself.
    fn stands_on(&mut self, own: &[&Mesh], blades: &[bool]) -> Option<Vec<Square>> {
        let placed = &own.first()?.copy_of.as_ref()?.placed;
        if !placed.plant || !blades.contains(&true) {
            return None;
        }
        if !self.shapes.contains_key(&placed.symbol) {
            self.shapes.insert(placed.symbol.clone(), extent(own, placed));
        }
        let shape = self.shapes.get_mut(&placed.symbol)?.as_mut()?;
        if !is_low(shape, placed) {
            return None;
        }
        let stands = shape.stands.get_or_insert_with(|| footprint(own, blades, placed).unwrap_or_default());
        let square = |p: &[f64; 3]| {
            let p = placed.place.point(*p);
            [(p[0] / SQUARE).floor() as i32, (p[1] / SQUARE).floor() as i32, (p[2] / STEP).floor() as i32]
        };
        (!stands.is_empty()).then(|| stands.iter().map(square).collect::<HashSet<_>>().into_iter().collect())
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
    lo.iter().chain(&hi).all(|v| v.is_finite()).then_some(Shape { lo, hi, stands: None })
}

/// Whether a symbol is as low as a lawn where it is placed, and wider than high.
fn is_low(shape: &Shape, placed: &Placed) -> bool {
    let rows = &placed.place.0;
    // How far the box around the symbol reaches along an axis of the scene.
    let reach = |r: usize| (0..3).map(|k| (rows[r][k] * (shape.hi[k] - shape.lo[k])).abs()).sum::<f64>();
    let tall = reach(2);
    tall <= TALLEST && 2.0 * tall <= reach(0).max(reach(1))
}

/// A point of the symbol for every square an object stands on; none when its blades cover too little of
/// them.
fn footprint(own: &[&Mesh], blades: &[bool], placed: &Placed) -> Option<Vec<[f64; 3]>> {
    let back = placed.place.inverse()?;
    let mut on: HashMap<[i32; 2], [f32; 3]> = HashMap::new();
    let mut area = 0.0;
    for (mesh, _) in own.iter().zip(blades).filter(|(_, leaf)| **leaf) {
        for p in &mesh.positions {
            on.entry([0, 1].map(|k| (f64::from(p[k]) / FOOTPRINT).floor() as i32)).or_insert(*p);
        }
        area += mesh.indices.chunks_exact(3).filter_map(|t| triangle_area(mesh, t)).sum::<f64>();
    }
    let covered = area >= COVER * FOOTPRINT * FOOTPRINT * on.len() as f64;
    covered.then(|| on.into_values().map(|p| back.point(p.map(f64::from))).collect())
}

fn triangle_area(mesh: &Mesh, t: &[u32]) -> Option<f64> {
    let at = |k: usize| Some(mesh.positions.get(*t.get(k)? as usize)?.map(f64::from));
    let (a, b, c) = (at(0)?, at(1)?, at(2)?);
    let (p, q) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
    let n = [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]];
    Some(0.5 * n.iter().map(|v| v * v).sum::<f64>().sqrt())
}

/// The squares that hang together over [`LEAST_AREA`] of ground or more.
fn carpets(grass: &[(Range<usize>, Vec<Square>)]) -> HashSet<Square> {
    let mut left: HashSet<Square> = grass.iter().flat_map(|(_, squares)| squares.iter().copied()).collect();
    let mut wide = HashSet::new();
    while let Some(first) = left.iter().next().copied() {
        left.remove(&first);
        let mut carpet = vec![first];
        let mut next = 0;
        while let Some([x, y, z]) = carpet.get(next).copied() {
            next += 1;
            for k in 0..27 {
                let by = [x.saturating_add(k % 3 - 1), y.saturating_add(k / 3 % 3 - 1), z.saturating_add(k / 9 - 1)];
                if left.remove(&by) {
                    carpet.push(by);
                }
            }
        }
        // Two steps of one place are one piece of ground.
        let ground = carpet.iter().map(|[x, y, _]| (*x, *y)).collect::<HashSet<_>>().len();
        if ground as f64 * SQUARE * SQUARE >= LEAST_AREA {
            wide.extend(carpet);
        }
    }
    wide
}
