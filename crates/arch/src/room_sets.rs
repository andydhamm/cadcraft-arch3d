//! Ready-made rooms (phase 45): sets of furniture, cabinets and fixtures that are turned and mirrored to fit a room.
//!
//! A set is data (`room_sets.json`), a list of pieces each with a wall and distances, so that sets can be added without code.
//! [`fit`] finds the best way to put one into a room. It places nothing: the engine does, with the ordinary commands.

use std::sync::OnceLock;

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{OpeningKind, Room};
use cadcraft_geom::{Vec2, point_in_polygon};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Pieces may overlap each other, a door's swing or a wall by this much, metres.
const TOUCH: f64 = 0.01;
/// A piece in front of a window may be this much higher than its sill, metres.
const OVER_SILL: f64 = 0.05;
/// How far into the room the place in front of a window reaches, metres.
const WINDOW_DEPTH: f64 = 0.3;
/// A door or passage keeps at least and at most this much of the room free, metres; a hinged leaf as much as it is wide.
const DOOR_DEPTH: [f64; 2] = [0.6, 1.0];
/// Free floor before the first step of a stair, metres.
const STAIR_FOOT: f64 = 0.8;
/// Straight sides of a room at least this long are walls to put things at, metres.
const LONG_SIDE: f64 = 0.3;
/// A back edge this close to a wall is at it, metres.
const AT_WALL: f64 = 0.03;
/// Widest a growing piece gets, metres: the widest cabinet.
const MAX_WIDTH: f64 = 1.5;
/// Most reasons told why a set does not go into a room: each way round can have its own.
const REASONS: usize = 4;
/// Places tried for the sides of the rectangle in a room that is not made of right angles.
const SAMPLES: usize = 14;

/// A wall of the set's room. The room is drawn with its back wall at y = 0 and its left wall at x = 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SetWall {
    Back,
    Left,
    Right,
    Front,
}

impl SetWall {
    /// Its name.
    pub fn key(self) -> &'static str {
        match self {
            SetWall::Back => "back",
            SetWall::Left => "left",
            SetWall::Right => "right",
            SetWall::Front => "front",
        }
    }
}

/// Where along its wall a piece is measured from: the end at the back or left, the middle, or the other end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum From {
    Start,
    Center,
    End,
}

/// The door a set is made for.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetDoor {
    pub wall: SetWall,
    pub from: From,
    pub at: f64,
    pub width: f64,
}

fn is_none_turn(t: &f64) -> bool {
    *t == 0.0
}

/// One piece of a set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    /// What a person calls it; the set's only piece of that name.
    pub name: String,
    /// `item:` a library item, `cabinet:` or `fixture:` a kind, or `countertop`.
    pub what: String,
    /// The wall it stands at, its back to it.
    pub wall: SetWall,
    /// Which end `at` is measured from.
    pub from: From,
    /// Distance along the wall: from the end to the near side, or from the middle to the piece's middle.
    pub at: f64,
    /// Distance from the wall.
    #[serde(default, skip_serializing_if = "is_none_turn")]
    pub out: f64,
    /// Degrees it is turned from having its back to the wall: a multiple of 90.
    #[serde(default, skip_serializing_if = "is_none_turn")]
    pub turn: f64,
    /// Sizes other than its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevation: Option<f64>,
    /// The share of a longer wall that it gets wider by.
    #[serde(default, skip_serializing_if = "is_none_turn")]
    pub grow: f64,
    /// Without it nothing is placed.
    #[serde(default)]
    pub main: bool,
    /// The piece it stands on or belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
    /// More parameters of the command that places it.
    #[serde(flatten)]
    pub with: Map<String, Value>,
}

/// A ready-made room.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomSet {
    pub id: String,
    pub name: String,
    /// The type of room it is for: kitchen, bath, bedroom, living or office.
    #[serde(rename = "type")]
    pub kind: String,
    /// The least width (along the back wall) and depth of a room that takes all of it, metres.
    pub size: [f64; 2],
    pub door: SetDoor,
    pub pieces: Vec<Piece>,
}

/// The sets there are.
pub fn sets() -> &'static [RoomSet] {
    static SETS: OnceLock<Vec<RoomSet>> = OnceLock::new();
    SETS.get_or_init(|| serde_json::from_str(include_str!("room_sets.json")).unwrap_or_default())
}

/// The set with this id or name.
pub fn set(name: &str) -> Option<&'static RoomSet> {
    let name = name.trim();
    sets().iter().find(|s| s.id.eq_ignore_ascii_case(name) || s.name.eq_ignore_ascii_case(name))
}

/// How large a piece is: width, depth, height and the height of its underside above the floor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PieceSize {
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub elevation: f64,
}

impl PieceSize {
    pub fn new(width: f64, depth: f64, height: f64, elevation: f64) -> PieceSize {
        PieceSize { width, depth, height, elevation }
    }
}

/// A piece's place in the plan.
#[derive(Clone, Debug, PartialEq)]
pub struct PiecePlace {
    /// The piece's number in the set.
    pub piece: usize,
    pub solid: PieceSize,
    /// The middle of its back edge.
    pub back: Vec2,
    /// The way it faces.
    pub facing: Vec2,
}

impl PiecePlace {
    pub fn new(piece: usize, solid: PieceSize, back: Vec2, facing: Vec2) -> PiecePlace {
        PiecePlace { piece, solid, back, facing }
    }

    /// The middle of its outline.
    pub fn center(&self) -> Vec2 {
        self.back + self.facing * (self.solid.depth / 2.0)
    }

    /// Its outline.
    pub fn outline(&self) -> [Vec2; 4] {
        let side = Vec2::new(self.facing.y, -self.facing.x) * (self.solid.width / 2.0);
        let front = self.back + self.facing * self.solid.depth;
        [self.back - side, self.back + side, front + side, front - side]
    }

    fn band(&self) -> [f64; 2] {
        [self.solid.elevation, self.solid.elevation + self.solid.height]
    }
}

/// The turn (quarters) and the side that are asked for; `None` takes the best.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Asked {
    pub turn: Option<u32>,
    pub mirrored: Option<bool>,
}

/// How a set goes into a room.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    /// Quarter turns counter-clockwise from a back wall at the plan's lower side, and whether left and right are changed.
    pub turn: u32,
    pub mirrored: bool,
    /// Width and depth of the rectangle used, and whether the room has more than that.
    pub size: [f64; 2],
    pub part: bool,
    pub placed: Vec<PiecePlace>,
    /// The pieces left out, with the reason.
    pub left_out: Vec<(usize, String)>,
}

/// Something that is in the way: its outline, from and to which height, and what it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Taken {
    pub outline: Vec<Vec2>,
    pub band: [f64; 2],
    pub what: String,
}

/// A rectangle in the plan: a corner and two sides at a right angle.
#[derive(Clone, Copy, Debug)]
struct Rect {
    corner: Vec2,
    x: Vec2,
    y: Vec2,
    size: [f64; 2],
}

/// How deep two convex outlines are in each other, 0 when they are apart.
pub fn overlap(a: &[Vec2], b: &[Vec2]) -> f64 {
    let mut least = f64::INFINITY;
    for ring in [a, b] {
        for (i, p) in ring.iter().enumerate() {
            let Some(q) = ring.get((i + 1) % ring.len()) else { continue };
            let edge = *q - *p;
            let n = edge.len();
            if n < 1e-9 {
                continue;
            }
            let axis = Vec2::new(edge.y / n, -edge.x / n);
            let span = |r: &[Vec2]| r.iter().map(|v| v.dot(axis)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
            let ((a0, a1), (b0, b1)) = (span(a), span(b));
            least = least.min(a1.min(b1) - a0.max(b0));
        }
    }
    if least.is_finite() { least.max(0.0) } else { 0.0 }
}

fn cross(a: Vec2, b: Vec2) -> f64 {
    a.x * b.y - a.y * b.x
}

/// The largest rectangle in a room, along its longest wall, and whether there is more room than that.
fn largest(room: &Room) -> Option<(Rect, bool)> {
    let ring = &room.polygon;
    let edges = || ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| (*a, *b));
    let (a, b) = edges().max_by(|p, q| p.0.dist(p.1).total_cmp(&q.0.dist(q.1)))?;
    // Of the wall's four directions the one nearest to the plan's x axis: turn 0 has its back wall at the plan's lower side.
    let mut x = (b - a) * (1.0 / a.dist(b).max(1e-9));
    while !(x.x > 0.0 && x.y > -x.x && x.y <= x.x) && x.is_finite() && x.len() > 0.5 {
        x = Vec2::new(-x.y, x.x);
    }
    let y = Vec2::new(-x.y, x.x);
    if ring.iter().any(|p| !p.is_finite()) || !x.is_finite() {
        return None;
    }
    let local: Vec<Vec2> = ring.iter().map(|p| Vec2::new((*p - a).dot(x), (*p - a).dot(y))).collect();
    let holes: Vec<Vec<Vec2>> = room.holes.iter().map(|h| h.iter().map(|p| Vec2::new((*p - a).dot(x), (*p - a).dot(y))).collect()).collect();
    let straight = |r: &Vec<Vec2>| r.iter().zip(r.iter().cycle().skip(1)).all(|(p, q)| (p.x - q.x).abs() < 1e-3 || (p.y - q.y).abs() < 1e-3);
    let square = straight(&local) && holes.iter().all(straight);
    let ticks = |of: fn(&Vec2) -> f64, other: fn(&Vec2) -> f64| {
        // A side of the rectangle runs along a wall of the room or of what stands free in it.
        let mut t: Vec<f64> = local.iter().chain(holes.iter().flatten().filter(|p| p.is_finite())).map(of).collect();
        let (lo, hi) = t.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)));
        if !square || t.len() > 40 {
            if t.len() > SAMPLES {
                // Of a round or slanted room the straight walls count, the longest first.
                let rings = std::iter::once(&local).chain(&holes);
                let sides = rings.flat_map(|r| r.iter().zip(r.iter().cycle().skip(1))).filter(|(p, q)| (of(p) - of(q)).abs() < 1e-3);
                let mut long: Vec<(f64, f64)> = sides.map(|(p, q)| ((other(p) - other(q)).abs(), of(p))).filter(|s| s.0 >= LONG_SIDE).collect();
                long.sort_by(|a, b| b.0.total_cmp(&a.0));
                t = long.into_iter().take(SAMPLES).map(|s| s.1).chain([lo, hi]).collect();
            }
            t.extend((1..SAMPLES).map(|i| lo + (hi - lo) * i as f64 / SAMPLES as f64));
        }
        t.sort_by(f64::total_cmp);
        t.dedup_by(|p, q| (*p - *q).abs() < 1e-6);
        t
    };
    let (xs, ys) = (ticks(|p| p.x, |p| p.y), ticks(|p| p.y, |p| p.x));
    let mut best: Option<([f64; 4], f64)> = None;
    for (i, &x0) in xs.iter().enumerate() {
        for &x1 in xs.iter().skip(i + 1) {
            for (j, &y0) in ys.iter().enumerate() {
                for &y1 in ys.iter().skip(j + 1) {
                    let area = (x1 - x0) * (y1 - y0);
                    if best.is_none_or(|(_, b)| area > b + 1e-9) && inside(&local, &holes, [x0, y0, x1, y1]) {
                        best = Some(([x0, y0, x1, y1], area));
                    }
                }
            }
        }
    }
    let ([x0, y0, x1, y1], area) = best?;
    let all = local.iter().zip(local.iter().cycle().skip(1)).map(|(p, q)| cross(*p, *q)).sum::<f64>().abs() / 2.0;
    Some((Rect { corner: a + x * x0 + y * y0, x, y, size: [x1 - x0, y1 - y0] }, all - area > 0.05))
}

/// Whether a rectangle is in a ring and out of its holes; along the edges counts as in.
fn inside(ring: &[Vec2], holes: &[Vec<Vec2>], [x0, y0, x1, y1]: [f64; 4]) -> bool {
    let e = 1e-4;
    let middle = Vec2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    if !point_in_polygon(ring, middle) || holes.iter().any(|h| point_in_polygon(h, middle)) {
        return false;
    }
    // No edge may pass through the rectangle's inside.
    let crosses = |a: Vec2, b: Vec2| {
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (p, d, lo, hi) in [(a.x, b.x - a.x, x0 + e, x1 - e), (a.y, b.y - a.y, y0 + e, y1 - e)] {
            if d.abs() < 1e-12 {
                if p <= lo || p >= hi {
                    return false;
                }
                continue;
            }
            let (s, t) = ((lo - p) / d, (hi - p) / d);
            t0 = t0.max(s.min(t));
            t1 = t1.min(s.max(t));
        }
        t1 > t0
    };
    std::iter::once(ring).chain(holes.iter().map(Vec::as_slice)).all(|r| r.iter().zip(r.iter().cycle().skip(1)).all(|(a, b)| !crosses(*a, *b)))
}

/// How far into the room the place in front of a door or a passage reaches.
fn door_depth(o: &cadcraft_doc::arch::Opening) -> f64 {
    use cadcraft_doc::arch::DoorOperation::{DualSwing, Swing};
    let leaf = o.door_type().filter(|d| matches!(d.operation, Swing | DualSwing)).map(|d| o.width / f64::from(d.leaves.max(1)));
    o.width.clamp(DOOR_DEPTH[0], DOOR_DEPTH[1]).max(leaf.unwrap_or(0.0))
}

/// What keeps places free in a room: the doors' swings and the windows of its walls, stairs and posts.
fn taken(model: &ArchModel, room: &Room) -> Vec<Taken> {
    let mut out = Vec::new();
    for w in model.walls.iter().filter(|w| crate::room::wall_on_level(model, w, room.level)) {
        let Some(path) = w.path() else { continue };
        for o in model.openings.iter().filter(|o| o.host == w.id) {
            // Of a curved wall the chord between the two sides of the opening.
            let (a, b) = (path.point(o.offset - o.width / 2.0, 0.0), path.point(o.offset + o.width / 2.0, 0.0));
            let dir = (b - a).normalized();
            if !dir.is_finite() || dir.len() < 0.5 {
                continue;
            }
            for side in [dir.perp(), dir.perp() * -1.0] {
                let face = side * (w.thickness / 2.0);
                let middle = (a + b) * 0.5 + face;
                // Only the side of the wall that this room is on.
                if !point_in_polygon(&room.polygon, middle + side * 0.05) {
                    continue;
                }
                let (depth, what, from) = match o.kind {
                    OpeningKind::Window => (WINDOW_DEPTH, "window", o.sill + OVER_SILL),
                    OpeningKind::Niche => (WINDOW_DEPTH, "niche", o.sill),
                    _ => (door_depth(o), "door", 0.0),
                };
                let (p, q) = (a + face, b + face);
                out.push(Taken {
                    outline: vec![p, q, q + side * depth, p + side * depth],
                    band: [from, o.sill + o.height],
                    what: format!("the {what} o{}", o.id.0),
                });
            }
        }
    }
    let mut whole = |outline: Vec<Vec2>, what: String| out.push(Taken { outline, band: [0.0, f64::INFINITY], what });
    for s in &model.stairs {
        if s.from_level == room.level {
            let up = Vec2::new(s.direction.cos(), s.direction.sin());
            if let Some(first) = crate::stair_layout::stair_parts(model, s).iter().flat_map(|p| p.flights.iter()).next() {
                let ring = first.footprint();
                let ((u, _), (v0, v1)) = (crate::panelling::extent(&ring, up), crate::panelling::extent(&ring, up.perp()));
                let foot = [(u - STAIR_FOOT, v0), (u, v0), (u, v1), (u - STAIR_FOOT, v1)].map(|(u, v)| up * u + up.perp() * v).to_vec();
                whole(foot, format!("the foot of the stair s{}", s.id.0));
            }
            for f in crate::stair_layout::stair_parts(model, s).iter().flat_map(|p| p.flights.iter()) {
                whole(f.footprint(), format!("the stair s{}", s.id.0));
            }
            for l in crate::stair_layout::stair_parts(model, s).iter().flat_map(|p| p.landings.iter()) {
                whole(
                    l.line.line(l.u.0, l.t.0, l.u.1, l.t.0).into_iter().chain(l.line.line(l.u.1, l.t.1, l.u.0, l.t.1)).collect(),
                    format!("the stair s{}", s.id.0),
                );
            }
        } else if s.to_level == room.level
            && let Some(well) = crate::stair_well::stair_well(model, s)
        {
            whole(well.ring, format!("the stair s{}", s.id.0));
        }
    }
    for p in model.posts.iter().filter(|p| p.level == room.level) {
        let (h, r) = (p.size / 2.0, p.rotation.to_radians());
        let (u, v) = (Vec2::new(r.cos(), r.sin()) * h, Vec2::new(-r.sin(), r.cos()) * h);
        whole(vec![p.at - u - v, p.at + u - v, p.at + u + v, p.at - u + v], format!("the post pt{}", p.id.0));
    }
    out
}

/// The set's room put on a rectangle of the plan.
struct Frame {
    origin: Vec2,
    x: Vec2,
    y: Vec2,
    size: [f64; 2],
}

impl Frame {
    fn new(r: &Rect, turn: u32, mirrored: bool) -> Frame {
        let (w, d) = (r.size[0], r.size[1]);
        let (a, b, c) = (r.corner, r.corner + r.x * w, r.corner + r.y * d);
        let far = b + r.y * d;
        let back = r.x * -1.0;
        let down = r.y * -1.0;
        let (origin, x, y, size) = match turn % 4 {
            0 => (a, r.x, r.y, [w, d]),
            1 => (b, r.y, back, [d, w]),
            2 => (far, back, down, [w, d]),
            _ => (c, down, r.x, [d, w]),
        };
        if mirrored { Frame { origin: origin + x * size[0], x: x * -1.0, y, size } } else { Frame { origin, x, y, size } }
    }

    /// Where a piece goes, in the plan.
    fn spot(&self, i: usize, p: &Piece, solid: PieceSize, least: [f64; 2]) -> Result<PiecePlace, String> {
        let [w, d] = self.size;
        let along = matches!(p.wall, SetWall::Back | SetWall::Front);
        let (length, was, across) = if along { (w, least[0], d) } else { (d, least[1], w) };
        let mut solid = solid;
        if p.grow > 0.0 && length > was {
            solid.width = (solid.width + p.grow * (length - was)).min(MAX_WIDTH.max(solid.width));
        }
        let quarter = (p.turn / 90.0).round() as i64;
        let (wide, deep) = if quarter % 2 == 0 { (solid.width, solid.depth) } else { (solid.depth, solid.width) };
        let near = match p.from {
            From::Start => p.at,
            From::Center => length / 2.0 + p.at - wide / 2.0,
            From::End => length - p.at - wide,
        };
        let short = (-near).max(near + wide - length);
        if short > TOUCH / 2.0 {
            return Err(format!("the {} wall is {short:.2} m too short for it", p.wall.key()));
        }
        let short = p.out + deep - across;
        if short > TOUCH / 2.0 {
            return Err(format!("the room is {short:.2} m too narrow for it"));
        }
        // The middle of the piece, and the way from its wall into the room.
        let (s, o) = (near + wide / 2.0, p.out + deep / 2.0);
        let (at, into) = match p.wall {
            SetWall::Back => ([s, o], [0.0, 1.0]),
            SetWall::Front => ([s, d - o], [0.0, -1.0]),
            SetWall::Left => ([o, s], [1.0, 0.0]),
            SetWall::Right => ([w - o, s], [-1.0, 0.0]),
        };
        let facing = match quarter.rem_euclid(4) {
            0 => into,
            1 => [-into[1], into[0]],
            2 => [-into[0], -into[1]],
            _ => [into[1], -into[0]],
        };
        let world = |v: [f64; 2]| self.x * v[0] + self.y * v[1];
        let facing = world(facing);
        Ok(PiecePlace::new(i, solid, self.origin + world(at) - facing * (solid.depth / 2.0), facing))
    }
}

/// The best way to put `set` into `room`: of the four turns, mirrored or not (or of the one asked for), the one that
/// leaves out the least. `solids` are the pieces' sizes, `height` gives the ceiling over a place above the room's floor, `there`
/// is what stands in the room. Without its
/// main piece a set isn't placed.
pub fn fit(
    model: &ArchModel,
    room: &Room,
    set: &RoomSet,
    solids: &[PieceSize],
    height: &dyn Fn(Vec2) -> f64,
    there: Vec<Taken>,
    ask: Asked,
) -> Result<Fit, String> {
    let (rect, part) = largest(room).ok_or("the room has no outline")?;
    let mut taken = taken(model, room);
    taken.extend(there);
    let Asked { turn, mirrored } = ask;
    let mut best: Option<(Fit, (usize, f64))> = None;
    let mut why: Vec<String> = Vec::new();
    for t in 0..4 {
        for m in [false, true] {
            if turn.is_some_and(|x| x != t) || mirrored.is_some_and(|x| x != m) {
                continue;
            }
            let fit = attempt((model, room), set, solids, height, &rect, (t, m), &taken, part);
            let missing = fit.left_out.iter().find(|(i, _)| set.pieces.get(*i).is_some_and(|p| p.main));
            if let Some((i, reason)) = missing {
                let name = set.pieces.get(*i).map_or("", |p| p.name.as_str());
                let one = format!("its {name} does not fit: {reason}");
                if why.is_empty() {
                    why.push(one);
                } else if !why.iter().any(|w| w.ends_with(reason.as_str())) && why.len() < REASONS {
                    why.push(reason.clone());
                }
                continue;
            }
            let area = fit.placed.iter().map(|s| s.solid.width * s.solid.depth).sum::<f64>();
            let score = (fit.placed.len(), area);
            if best.as_ref().is_none_or(|(_, b)| score.0 > b.0 || (score.0 == b.0 && score.1 > b.1 + 1e-6)) {
                best = Some((fit, score));
            }
        }
    }
    best.map(|(f, _)| f).ok_or_else(|| why.join("; or "))
}

#[allow(clippy::too_many_arguments)]
fn attempt(
    (model, room): (&ArchModel, &Room),
    set: &RoomSet,
    solids: &[PieceSize],
    height: &dyn Fn(Vec2) -> f64,
    rect: &Rect,
    (turn, mirrored): (u32, bool),
    taken: &[Taken],
    part: bool,
) -> Fit {
    let frame = Frame::new(rect, turn, mirrored);
    let mut fit = Fit { turn, mirrored, size: frame.size, part, placed: Vec::new(), left_out: Vec::new() };
    let name = |i: usize| set.pieces.get(i).map_or("", |p| p.name.as_str());
    for (i, (p, solid)) in set.pieces.iter().zip(solids).enumerate() {
        let spot = frame.spot(i, p, *solid, set.size).and_then(|spot| {
            let host = p.needs.as_ref().map(|n| (n, fit.placed.iter().any(|s| name(s.piece) == n)));
            if let Some((n, false)) = host {
                return Err(format!("there is no {n}"));
            }
            let (outline, band) = (spot.outline(), spot.band());
            // Under a slope the lowest place over it counts; a little inside, for the ceiling ends at the wall.
            let middle = spot.center();
            let over = outline.iter().map(|p| height(p.lerp(middle, 0.05))).fold(height(middle), f64::min);
            if band[1] > over + 1e-6 {
                return Err(format!("the ceiling is {:.2} m too low for it", band[1] - over));
            }
            let apart = |b: [f64; 2]| band[1].min(b[1]) - band[0].max(b[0]) <= TOUCH;
            if let Some(t) = taken.iter().find(|t| !apart(t.band) && overlap(&outline, &t.outline) > TOUCH) {
                return Err(format!("{} is there", t.what));
            }
            // A piece rests on the one it needs.
            let other =
                fit.placed.iter().find(|s| Some(name(s.piece)) != p.needs.as_deref() && !apart(s.band()) && overlap(&outline, &s.outline()) > TOUCH);
            if let Some(s) = other {
                return Err(format!("the {} is there", name(s.piece)));
            }
            let hangs = spot.solid.elevation > 0.0;
            let backed = p.out == 0.0 && p.turn == 0.0;
            if p.needs.is_none() && hangs && !at_wall(model, room, &spot, band[1]) {
                return Err("there is no wall to hang it on".into());
            }
            // What stands with its back to a wall in the set does so in the room. Furniture may stand against a divider.
            let built = p.what.starts_with("cabinet:") || p.what.starts_with("fixture:");
            if p.needs.is_none() && !hangs && backed && !(at_side(room, &spot) && (!built || at_wall(model, room, &spot, LONG_SIDE))) {
                return Err("there is no wall behind it".into());
            }
            Ok(spot)
        });
        match spot {
            Ok(s) => fit.placed.push(s),
            Err(reason) => fit.left_out.push((i, reason)),
        }
    }
    fit
}

/// Whether the back of a piece is along walls that are there from the floor up to `top` (above the room's floor) and can carry it:
/// not a divider, glass or a low wall.
fn at_wall(model: &ArchModel, room: &Room, s: &PiecePlace, top: f64) -> bool {
    let floor = model.level(room.level).map_or(0.0, |l| l.elevation) + room.floor_height.unwrap_or(0.0);
    let carries = |w: &&cadcraft_doc::Wall| {
        !w.divider
            && !w.is_glass()
            && crate::room::wall_on_level(model, w, room.level)
            && crate::wall_top::wall_span(model, w).is_some_and(|(_, z)| z + TOUCH >= floor + top)
    };
    let walls: Vec<_> = model.walls.iter().filter(carries).collect();
    let [a, b, ..] = s.outline();
    // Both ends and the middle have wall behind them.
    [a, a.mid(b), b].iter().all(|p| {
        walls.iter().any(|w| {
            let Some(path) = w.path() else { return false };
            if path.is_curved() {
                return at_side(room, s);
            }
            let (d, len) = ((w.end - w.start).normalized(), w.start.dist(w.end));
            let (u, v) = ((*p - w.start).dot(d), (*p - w.start).dot(d.perp()));
            (v.abs() - w.thickness / 2.0).abs() <= AT_WALL && u >= -w.thickness && u <= len + w.thickness
        })
    })
}

/// Whether the back of a piece is along a side of the room.
fn at_side(room: &Room, s: &PiecePlace) -> bool {
    let [a, b, ..] = s.outline();
    [a, b].iter().all(|p| {
        room.polygon.iter().zip(room.polygon.iter().cycle().skip(1)).any(|(q, r)| {
            let (d, len) = (*r - *q, q.dist(*r));
            let t = if len > 1e-9 { ((*p - *q).dot(d) / (len * len)).clamp(0.0, 1.0) } else { 0.0 };
            p.dist(*q + d * t) <= AT_WALL
        })
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    fn room(points: &[[f64; 2]]) -> Room {
        Room { polygon: points.iter().map(|p| Vec2::new(p[0], p[1])).collect(), ..Room::default() }
    }

    fn solids(s: &RoomSet) -> Vec<PieceSize> {
        s.pieces.iter().map(|p| PieceSize::new(p.width.unwrap_or(0.5), p.depth.unwrap_or(0.5), 0.8, p.elevation.unwrap_or(0.0))).collect()
    }

    #[test]
    fn the_sets_are_the_ones_asked_for_and_make_sense() {
        let count = |k: &str| sets().iter().filter(|s| s.kind == k).count();
        assert_eq!([count("kitchen"), count("bath"), count("bedroom"), count("living"), count("office")], [5, 5, 3, 3, 3]);
        for s in sets() {
            assert_eq!(s.pieces.iter().filter(|p| p.main).count(), 1, "{}: one main piece", s.id);
            assert_eq!(set(&s.name).map(|x| &x.id), Some(&s.id), "{}: its name is its own", s.id);
            for (i, p) in s.pieces.iter().enumerate() {
                assert!(s.pieces.iter().skip(i + 1).all(|q| q.name != p.name), "{}: two pieces are called {}", s.id, p.name);
                assert!(
                    p.needs.as_ref().is_none_or(|n| s.pieces.iter().take(i).any(|q| q.name == *n)),
                    "{}: {} needs a piece before it",
                    s.id,
                    p.name
                );
                assert!(p.turn % 90.0 == 0.0 && (0.0..=1.0).contains(&p.grow), "{}: {}", s.id, p.name);
            }
        }
    }

    #[test]
    fn the_largest_rectangle_of_an_l_is_its_larger_leg() {
        let l = room(&[[0.0, 0.0], [6.0, 0.0], [6.0, 3.0], [2.0, 3.0], [2.0, 5.0], [0.0, 5.0]]);
        let (r, part) = largest(&l).unwrap();
        assert!(part && (r.size[0] - 6.0).abs() < 1e-6 && (r.size[1] - 3.0).abs() < 1e-6, "{r:?}");
        let (r, part) = largest(&room(&[[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]])).unwrap();
        assert!(!part && (r.size[0] * r.size[1] - 12.0).abs() < 1e-6, "{r:?}");
        let round: Vec<[f64; 2]> = (0..48).map(|i| (f64::from(i) * 7.5f64).to_radians()).map(|a| [3.0 * a.cos(), 3.0 * a.sin()]).collect();
        let (r, part) = largest(&room(&round)).unwrap();
        assert!(part && r.size[0] * r.size[1] > 14.0 && r.size[0] * r.size[1] <= 18.0 + 1e-6, "a square of 18 fits a circle of 3: {r:?}");
    }

    /// A room with a bow in one wall: its straight walls still carry the sides of the rectangle.
    #[test]
    fn a_bow_does_not_move_the_furniture_off_the_straight_walls() {
        let mut points = vec![[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [3.5, 4.0]];
        points.extend((1..16).map(|i| (f64::from(i) * 11.25f64).to_radians()).map(|a| [2.5 + a.cos(), 4.0 + 0.7 * a.sin()]));
        points.extend([[1.5, 4.0], [0.0, 4.0]]);
        let (r, _) = largest(&room(&points)).unwrap();
        assert!((r.size[0] * r.size[1] - 20.0).abs() < 1e-6, "all of 5 by 4 m: {r:?}");
    }

    #[test]
    fn a_wide_leaf_keeps_its_whole_swing_and_a_pair_half_of_it() {
        use cadcraft_doc::arch::{DoorOperation, DoorType, Opening, OpeningType};
        let door = |width: f64, leaves: u8| {
            let mut o = Opening { width, ..Opening::default() };
            o.set_type(OpeningType::Door(DoorType { operation: DoorOperation::Swing, leaves, leaves_set: true, ..Default::default() }));
            door_depth(&o)
        };
        assert_eq!([door(1.4, 1), door(0.5, 1), door(1.8, 2), door(2.4, 2)], [1.4, 0.6, 1.0, 1.2]);
    }

    #[test]
    fn overlap_is_the_least_way_out() {
        let sq = |x: f64, y: f64| [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|p| Vec2::new(p[0] + x, p[1] + y));
        assert!((overlap(&sq(0.0, 0.0), &sq(0.8, 0.1)) - 0.2).abs() < 1e-9);
        assert_eq!(overlap(&sq(0.0, 0.0), &sq(1.0, 0.0)), 0.0);
        assert_eq!(overlap(&sq(0.0, 0.0), &sq(5.0, 5.0)), 0.0);
    }

    #[test]
    fn every_turn_keeps_backs_to_walls_and_a_mirror_changes_sides() {
        let s = set("bedroom-single").unwrap();
        let r = room(&[[1.0, 1.0], [7.0, 1.0], [7.0, 6.0], [1.0, 6.0]]);
        let model = ArchModel::default();
        for t in 0..4 {
            for m in [false, true] {
                let f = fit(&model, &r, s, &solids(s), &|_| 2.4, Vec::new(), Asked { turn: Some(t), mirrored: Some(m) }).unwrap();
                let bed = f.placed.iter().find(|x| x.piece == 0).unwrap();
                assert!(at_side(&r, bed), "turn {t} {m}: {bed:?}");
                assert!(point_in_polygon(&r.polygon, bed.center()));
                let to_middle = Vec2::new(4.0, 3.5) - bed.back;
                assert!(to_middle.dot(bed.facing) > 0.0, "it faces the room");
            }
        }
        let x = |m| fit(&model, &r, s, &solids(s), &|_| 2.4, Vec::new(), Asked { turn: Some(0), mirrored: Some(m) }).unwrap().placed[0].center().x;
        assert!((x(false) + x(true) - 8.0).abs() < 1e-9, "{} {}", x(false), x(true));
    }

    #[test]
    fn a_piece_that_does_not_fit_is_named_and_the_main_one_stops_all() {
        let s = set("bedroom-double").unwrap();
        let mut sizes = solids(s);
        sizes[0].width = 1.9;
        let narrow = room(&[[0.0, 0.0], [2.2, 0.0], [2.2, 3.7], [0.0, 3.7]]);
        let f = fit(&ArchModel::default(), &narrow, s, &sizes, &|_| 2.4, Vec::new(), Asked { turn: Some(0), mirrored: Some(false) }).unwrap();
        assert_eq!(f.left_out.iter().map(|(i, _)| s.pieces[*i].name.as_str()).collect::<Vec<_>>(), ["left bedside table", "right bedside table"]);
        assert!(f.left_out[0].1.contains("too short"), "{:?}", f.left_out);
        let tiny = room(&[[0.0, 0.0], [1.5, 0.0], [1.5, 1.5], [0.0, 1.5]]);
        let e = fit(&ArchModel::default(), &tiny, s, &sizes, &|_| 2.4, Vec::new(), Asked::default()).unwrap_err();
        assert!(e.contains("bed does not fit"), "{e}");
    }

    #[test]
    fn a_room_with_something_free_in_the_middle_is_furnished_beside_it() {
        let hole = |x: f64, y: f64| [[x, y], [x, y + 1.0], [x + 1.0, y + 1.0], [x + 1.0, y]].map(|p| Vec2::new(p[0], p[1])).to_vec();
        let mut r = room(&[[0.0, 0.0], [9.0, 0.0], [9.0, 5.0], [0.0, 5.0]]);
        r.holes = vec![hole(4.0, 2.0)];
        let s = set("bedroom-single").unwrap();
        let f = fit(&ArchModel::default(), &r, s, &solids(s), &|_| 2.4, Vec::new(), Asked::default()).unwrap();
        assert!(f.part && !f.placed.is_empty());
        for x in &f.placed {
            assert!(overlap(&x.outline(), &r.holes[0]) < 1e-6, "{x:?}");
        }
    }
}
