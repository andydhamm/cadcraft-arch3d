//! What a roof is built of along its edges: the slab with its covering drawn out over the boards, the fascia and
//! the rake boards that cover the slab's edge, and the soffit under the overhang.

use cadcraft_geom::point_in_polygon;

use crate::planar::{PlaneZ, split_by_level};
use crate::roof_edge::{BOARD, COVER, Edge, Inset, LIP, Side, along, convex, less};
use crate::roof_solid::{Height, RoofBlock};

/// A slab thinner than this (metres) is all covering.
const THIN: f64 = 0.01;
/// Thickness of a soffit that follows the roof, and of a flat one (metres).
const LINING: f64 = 0.015;
const PLATE: f64 = 0.02;
/// How far a soffit goes into the wall it ends at, so that no gap shows between the two (metres).
const TUCK: f64 = 0.005;

/// What a board over an edge is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Fascia,
    Rake,
    /// The bare edge of an open eave, no deeper than the slab.
    Bare,
}

impl Kind {
    /// The material of its mesh.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Fascia => "fascia",
            Kind::Rake => "fascia-rake",
            Kind::Bare => "fascia-edge",
        }
    }
}

/// What the soffit does along an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Lining {
    None,
    /// Under the slab from the board to the wall.
    Sloped,
    /// Level from the board inwards, so far. Where that falls short of a wall it is [`Lining::Sloped`].
    Level(f64),
}

/// How the edges of a slab are finished.
pub(crate) struct EdgeFinish<'a> {
    /// The board over an edge, and how far it hangs below the slab.
    pub board: &'a dyn Fn(&Side) -> Option<(Kind, f64)>,
    pub lining: &'a dyn Fn(&Side) -> Lining,
}

impl<'a> EdgeFinish<'a> {
    pub(crate) fn new(board: &'a dyn Fn(&Side) -> Option<(Kind, f64)>, lining: &'a dyn Fn(&Side) -> Lining) -> EdgeFinish<'a> {
        EdgeFinish { board, lining }
    }
}

/// A slab over an outline: its underside and its thickness, measured square to its slope.
pub(crate) struct Slab<'a> {
    pub sides: &'a [Side],
    pub under: Height,
    pub thickness: f64,
    pub holes: Vec<Vec<cadcraft_geom::Vec2>>,
    /// The slope from the eave, for a rake board to end as low as the fascia it meets; 0 on a curve.
    pub slope: f64,
}

impl<'a> Slab<'a> {
    /// A whole slab whose rake boards hang no lower than its fascia.
    pub(crate) fn new(sides: &'a [Side], under: Height, thickness: f64) -> Slab<'a> {
        Slab { sides, under, thickness, holes: Vec::new(), slope: 0.0 }
    }
}

/// The parts of a slab and its edges. None of them overlaps another.
#[derive(Default)]
pub(crate) struct Made {
    pub slab: Vec<RoofBlock>,
    /// The boards, each run of one kind round a corner in one piece.
    pub boards: Vec<(Kind, Vec<RoofBlock>)>,
    /// The soffit, side by side.
    pub soffit: Vec<Vec<RoofBlock>>,
}

impl Made {
    /// Put the board over side `i` of `n` to the run it goes on from. `runs` holds the first and last side of each.
    fn add_board(&mut self, runs: &mut Vec<(usize, usize)>, (i, n): (usize, usize), kind: Kind, mut blocks: Vec<RoofBlock>) {
        match (runs.last_mut(), self.boards.last_mut()) {
            (Some(run), Some(board)) if run.1 + 1 == i && board.0 == kind => {
                run.1 = i;
                board.1.append(&mut blocks);
            }
            _ => {
                runs.push((i, i));
                self.boards.push((kind, blocks));
            }
        }
        // All the way round: the last run is the start of the first.
        let closes = runs.len() > 1 && i + 1 == n && runs.first().is_some_and(|r| r.0 == 0) && self.boards.first().is_some_and(|b| b.0 == kind);
        if closes && let Some((_, last)) = self.boards.pop() {
            runs.pop();
            self.boards.iter_mut().take(1).for_each(|b| b.1.extend(last.iter().cloned()));
        }
    }
}

/// The sizes the boards and the lip are tried at, for an outline too narrow for whole ones.
pub(crate) const SCALES: [f64; 4] = [1.0, 0.5, 0.25, 0.125];

/// `slab` with its edges finished; `None` when its outline leaves no room for the boards.
pub(crate) fn made(slab: &Slab<'_>, finish: &EdgeFinish<'_>) -> Option<Made> {
    SCALES.into_iter().find_map(|scale| at_scale(slab, finish, scale))
}

/// The distances of the parts of an edge from the outline, inwards.
struct Bands {
    /// Where the covering ends, and the two faces of the board.
    lip: Inset,
    face: Inset,
    back: Inset,
}

/// [`made`] with the boards and the lip at one of the [`SCALES`].
pub(crate) fn at_scale(slab: &Slab<'_>, finish: &EdgeFinish<'_>, scale: f64) -> Option<Made> {
    let boarded = |s: &Side| s.edge != Edge::Closed && (finish.board)(s).is_some();
    let place = |s: &Side, d: f64| if boarded(s) { d * scale - s.out(scale) } else { 0.0 };
    let bands = Bands {
        lip: Inset::new(slab.sides, |s| place(s, 0.0))?,
        face: Inset::new(slab.sides, |s| place(s, LIP))?,
        back: Inset::new(slab.sides, |s| place(s, LIP + BOARD))?,
    };
    let inner = bands.back.ring();
    let mut out = Made::default();
    let top = slab.under.thick(slab.thickness);
    let thin = slab.thickness < THIN;
    let cover = if thin { slab.under.clone() } else { slab.under.thick(slab.thickness - COVER.min(slab.thickness / 2.0)) };
    let ring = if thin { bands.lip.ring() } else { inner.clone() };
    if slab.holes.iter().flatten().all(|p| point_in_polygon(&inner, *p)) {
        out.slab.push(RoofBlock { holes: slab.holes.clone(), ..RoofBlock::new(ring, slab.under.clone(), top.clone()) });
    } else {
        // A hole that reaches over the boards cuts the slab up.
        out.slab.extend(less(&ring, &slab.holes).into_iter().map(|r| RoofBlock::new(r, slab.under.clone(), top.clone())));
    }
    if !thin {
        let bands = bands.lip.bands(&bands.back);
        let rings = bands.iter().flat_map(|(_, ring)| less(ring, &slab.holes));
        out.slab.extend(rings.map(|ring| RoofBlock::new(ring, cover.clone(), top.clone())));
    }
    // The rake boards end as low as the fascia at its face.
    let eave = slab.sides.iter().find(|s| s.edge == Edge::Eave && boarded(s));
    let foot = eave.map_or(0.0, |s| slab.slope.max(0.0) * place(s, LIP));
    let mut runs = Vec::new();
    for (i, ring) in bands.face.bands(&bands.back) {
        let Some((side, (kind, depth))) = slab.sides.get(i).and_then(|s| Some((s, (finish.board)(s)?))) else { continue };
        let bottom = match level_at(slab, i).filter(|_| side.edge != Edge::Rake) {
            Some(z) => Height::Plane(PlaneZ::flat(z - depth)),
            None => slab.under.raised(-depth - if side.edge == Edge::Rake && kind != Kind::Bare { foot } else { 0.0 }),
        };
        let board = RoofBlock::new(ring, bottom, cover.clone());
        let blocks = side.floor.map_or_else(|| vec![board.clone()], |floor| over(&board, floor));
        if !blocks.is_empty() {
            out.add_board(&mut runs, (i, slab.sides.len()), kind, blocks);
        }
    }
    soffit(slab, finish, &bands.back, |s| place(s, LIP + BOARD), &mut out);
    Some(out)
}

/// The part of the straight `board` over `floor`.
fn over(board: &RoofBlock, floor: PlaneZ) -> Vec<RoofBlock> {
    let (Height::Plane(under), Height::Plane(top)) = (&board.under, &board.top) else { return vec![board.clone()] };
    let above = |z: &PlaneZ| PlaneZ::new(z.a - floor.a, z.b - floor.b, z.c - floor.c);
    let shown = split_by_level(&board.ring, above(top), 0.0).1;
    let (cut, whole) = split_by_level(&shown, above(under), 0.0);
    let parts = [(cut, floor), (whole, *under)].into_iter().filter(|(ring, _)| ring.len() >= 3);
    parts.map(|(ring, z)| RoofBlock::new(ring, Height::Plane(z), board.top.clone())).collect()
}

/// The height of the underside along side `i`, when it is level.
fn level_at(slab: &Slab<'_>, i: usize) -> Option<f64> {
    let (a, b) = (slab.sides.get(i)?.from, slab.sides.get((i + 1) % slab.sides.len())?.from);
    let (za, zb) = (slab.under.z(a)?, slab.under.z(b)?);
    ((za - zb).abs() < 1e-6).then_some(za)
}

fn soffit(slab: &Slab<'_>, finish: &EdgeFinish<'_>, back: &Inset, start: impl Fn(&Side) -> f64, out: &mut Made) {
    let lining = |s: &Side| match ((finish.lining)(s), s.room) {
        (Lining::Level(d), Some(room)) if start(s) + d < room - 1e-6 => Lining::Sloped,
        (lining, _) => lining,
    };
    // Up to the wall, where there is one.
    let reach = |s: &Side| {
        let from = start(s);
        let to = match (lining(s), s.room) {
            (_, _) if s.edge == Edge::Closed => from,
            (Lining::None, _) | (Lining::Sloped, None) => from,
            (Lining::Sloped, Some(room)) => room + TUCK,
            (Lining::Level(d), room) => (from + d).min(room.map_or(f64::INFINITY, |r| r + TUCK)),
        };
        if to > from + 2.0 * TUCK { to } else { from }
    };
    if !slab.sides.iter().any(|s| reach(s) > start(s)) {
        return;
    }
    let bands = match Inset::new(slab.sides, reach) {
        Some(end) => back.bands(&end),
        // Overhangs that meet in the middle of the plane.
        None if convex(slab.sides) => along(&back.ring(), slab.sides, |s| if reach(s) > start(s) { reach(s) } else { 0.0 }),
        None => return,
    };
    for (i, ring) in bands {
        let Some(side) = slab.sides.get(i) else { continue };
        out.soffit.push(match (lining(side), level_at(slab, i)) {
            (Lining::Level(_), Some(z)) => vec![RoofBlock::new(ring, Height::Plane(PlaneZ::flat(z - PLATE)), Height::Plane(PlaneZ::flat(z)))],
            _ => {
                let open = less(&ring, &slab.holes).into_iter();
                open.map(|ring| RoofBlock::new(ring, slab.under.raised(-LINING), slab.under.clone())).collect()
            }
        });
    }
}
