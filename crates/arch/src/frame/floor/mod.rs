//! The frame of a level's floor: joists on the walls, the beams or the foundation under it, with rims round them,
//! blocking over what carries them, and double joists with headers round stairs and open parts.
//!
//! `input` gathers what a floor is laid out from, this file lays it out, `field` lays the joists of one piece of it and
//! `area` is the geometry of the outlines.

use std::collections::{BTreeMap, BTreeSet};

use cadcraft_doc::arch::{ArchId, LumberSize, RoomFraming, beam_label, room_label, wall_label};
use cadcraft_geom::Vec2;
use cadcraft_geom::bool2d::BoolOp;

use super::Timber;
use super::member::{Framed, Laid, MemberRole, Members, Place};
use crate::boards::Board;
use area::{Along, Band, Edge, Plan, Rings, along_edge, combined, inset, sides};
use field::{Bay, Carrier, Field, Piece};

mod area;
mod field;
mod input;
mod outline;
#[cfg(test)]
mod tests;

pub(super) use input::{Strips, has_joists, inputs, is_framed};
pub(super) use outline::outlines;

/// The most furring there is between a ceiling and the joists over it, and the most a beam lies under them (m).
const FURRING: f64 = 0.089;
/// How far joists go on past the last wall under them without a beam being asked for: 2 feet (m).
const PAST_THE_WALL: f64 = 0.61;
/// Joists that run free too far both ways go the long way when they run free less than this share of the other.
const MUCH_LESS: f64 = 0.9;
/// Studs that stand further than this past the concrete under them are named (m).
const STANDS_PAST: f64 = 0.002;
/// Two heights this near are one (m).
const LEVEL: f64 = 0.005;

/// What is under an edge of a floor, by what the one who asks has to know.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Side {
    a: Vec2,
    b: Vec2,
    /// The wall that stands on it.
    wall: Option<ArchId>,
    /// How far its rim or ledger lies in from it.
    inset: f64,
    along: Along,
    /// Whether joists rest on something there.
    held: bool,
    /// The top of the concrete under it: a stem wall, or a wall of concrete.
    concrete: Option<f64>,
    /// With nothing under it, how far the nearest wall under the floor is: inside it or, below zero, outside it.
    reach: Option<f64>,
    /// How far the studs on it stand in past the concrete under it.
    past: f64,
}

/// The outline of one building on a level, or of a room by itself.
#[derive(Clone, Debug, Default, PartialEq)]
struct Outline {
    sides: Vec<Side>,
    /// Whether a stem wall is under it.
    stem: bool,
    /// Whether nothing at all is.
    bare: bool,
}

/// A wall or a beam under the floor.
#[derive(Clone, Debug, Default, PartialEq)]
struct Below {
    wall: Option<ArchId>,
    beam: Option<ArchId>,
    /// The middle of its timber.
    a: Vec2,
    b: Vec2,
    half: f64,
    /// Whether joists rest on it, when somebody says; an outside wall does.
    bears: Option<bool>,
    /// Whether it goes on up past the floor.
    through: bool,
    concrete: bool,
    /// How far the face of the wall lies out over its timber.
    cover: f64,
    /// Its foot and its top as they are drawn.
    z: (f64, f64),
}

impl Below {
    /// What joists with their underside at `z` lie on: its timber, or the plate `plate` wide on concrete and on a beam
    /// that does not reach up to them.
    fn carrier(&self, z: f64, plate: f64) -> Carrier {
        let plated = self.concrete || (self.beam.is_some() && z - self.z.1 > LEVEL);
        Carrier::new((self.a, self.b), if plated { self.half.min(plate / 2.0) } else { self.half }, self.bears)
    }
}

/// A room over the floor.
#[derive(Clone, Debug, Default, PartialEq)]
struct RoomOver {
    id: ArchId,
    ring: Vec<Vec2>,
    /// How far out from each side the middle of the wall round it is.
    out: Vec<f64>,
    /// Its floor over its level's.
    offset: f64,
    framing: Option<RoomFraming>,
}

/// What says why a level has no floor frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Without {
    #[default]
    Nothing,
    /// Its floor hangs between the walls round it.
    Landing,
}

/// Everything the frame of one level's floor is laid out from.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct FloorIn {
    level: u32,
    name: String,
    /// The height of its floor, and how thick it is.
    top: f64,
    structure: f64,
    /// The ceiling of the level under it.
    ceiling: Option<f64>,
    without: Without,
    outlines: Vec<Outline>,
    rooms: Vec<RoomOver>,
    /// The holes in it: stairs and open parts.
    wells: Vec<Vec<Vec2>>,
    below: Vec<Below>,
    /// The way the joists of its outlines run, by the place of the outline, where it is worked out already.
    ways: Vec<(usize, Vec2)>,
}

/// What a floor is framed with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Joists {
    pub size: LumberSize,
    /// The distance between their centres (m).
    pub spacing: f64,
    /// The way they run, in degrees counter-clockwise from +x, from 0 up to 180.
    pub direction: f64,
    /// Their underside and their top (absolute).
    pub z: (f64, f64),
}

/// Something about the frame of a floor one should know, with the wall or the room it is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FloorNote {
    pub level: u32,
    pub wall: Option<ArchId>,
    pub room: Option<ArchId>,
    pub text: String,
}

/// Where walls end under a floor: its outline, the underside of its joists, and the pieces in it with another one.
#[derive(Clone, Debug, Default)]
pub(super) struct Under {
    pub ring: Vec<Vec2>,
    pub z: f64,
    pub inner: Vec<(Vec<Vec2>, f64)>,
}

/// The frame of one level's floor.
#[derive(Clone, Debug, Default)]
pub(super) struct FloorMade {
    pub rooms: BTreeMap<ArchId, Members>,
    /// What is under no room, on a level without any.
    pub loose: Members,
    pub notes: Vec<FloorNote>,
    /// The inside walls the joists rest on.
    pub bears: BTreeSet<ArchId>,
    pub under: Vec<Under>,
    /// How the level is framed, and every room.
    pub joists: Option<Joists>,
    pub by_room: BTreeMap<ArchId, Joists>,
}

/// A piece of the floor whose joists are all alike.
#[derive(Clone, Debug, Default)]
struct Part {
    rings: Rings,
    /// The room it is for; `None` for the floor of the level.
    room: Option<ArchId>,
    size: LumberSize,
    spacing: f64,
    direction: Option<f64>,
    /// The top of the joists.
    top: f64,
}

impl Part {
    fn z(&self) -> (f64, f64) {
        (self.top - self.size.depth, self.top)
    }

    /// Whether the joists of both can lie in one field.
    fn like(&self, other: &Part) -> bool {
        let way = |p: &Part| p.direction.map(|d| (d.rem_euclid(180.0) * 100.0).round() as i64);
        (way(self), &self.size, self.top) == (way(other), &other.size, other.top) && self.spacing == other.spacing
    }
}

/// A floor while its frame is laid out.
struct Laying<'a> {
    i: &'a FloorIn,
    timber: &'a Timber,
    /// The board on top of concrete.
    sill: LumberSize,
    /// Every board with its heights and its size.
    boards: Vec<(MemberRole, Board, LumberSize)>,
    made: FloorMade,
    ways: Vec<(usize, Vec2)>,
    /// Only to find out which walls carry the joists: no board is laid.
    dry: bool,
}

/// The way the joists run when nobody says, the same for every way of going round the outline.
fn short_way(ring: &[Vec2]) -> Vec2 {
    canonical(crate::panelling::short_way(ring))
}

/// `d` or its opposite, the same for both.
fn canonical(d: Vec2) -> Vec2 {
    if d.x.abs() < 1e-9 {
        Vec2::Y
    } else if d.y.abs() < 1e-9 {
        Vec2::X
    } else if d.x > 0.0 {
        d
    } else {
        -d
    }
}

/// Where the layout of joists along `d` starts: at the first edge of the floor across them.
fn start_of(outline: &[Edge], d: Vec2) -> f64 {
    outline.iter().map(|e| e.a.dot(d.perp())).fold(f64::INFINITY, f64::min)
}

fn direction_of(degrees: f64) -> Vec2 {
    let turn = degrees.rem_euclid(180.0);
    if (turn - 90.0).abs() < 1e-9 { Vec2::Y } else { Vec2::from_angle(turn.to_radians()) }
}

impl<'a> Laying<'a> {
    fn new(i: &'a FloorIn, timber: &'a Timber, dry: bool) -> Laying<'a> {
        let sill = LumberSize { plies: 1, ..timber.standard.layout().exterior_stud };
        Laying { i, timber, sill, boards: Vec::new(), made: FloorMade::default(), ways: i.ways.clone(), dry }
    }

    fn run(&mut self) {
        let i = self.i;
        if i.without == Without::Landing {
            return self.note(None, None, format!("The floor of {} hangs between its walls and is not framed.", i.name));
        }
        (0..i.outlines.len()).for_each(|k| self.outline(k));
    }
}

/// `i` with the inside walls the joists rest on said, and without the others: what is left tells whether another frame
/// is to be laid out.
pub(super) fn settled(i: &FloorIn, timber: &Timber) -> FloorIn {
    if i.below.is_empty() {
        return i.clone();
    }
    let mut l = Laying::new(i, timber, true);
    l.run();
    let bears = l.made.bears;
    let mut out = FloorIn { ways: l.ways, ..i.clone() };
    out.below.retain_mut(|b| {
        let chosen = b.bears.is_none() && b.wall.is_some_and(|w| bears.contains(&w));
        if chosen {
            b.bears = Some(true);
        }
        chosen || b.bears == Some(true) || b.through || b.concrete
    });
    out
}

/// The frame of the floor of `i`, whose walls are [`settled`].
pub(super) fn lay(i: &FloorIn, timber: &Timber) -> FloorMade {
    let mut l = Laying::new(i, timber, false);
    l.run();
    l.done()
}

impl Laying<'_> {
    fn note(&mut self, wall: Option<ArchId>, room: Option<ArchId>, text: String) {
        let note = FloorNote { level: self.i.level, wall, room, text };
        if !self.made.notes.contains(&note) {
            self.made.notes.push(note);
        }
    }

    /// The joist for a floor with `room` for it: the size asked for when it fits, else the deepest that does.
    fn size(&mut self, own: Option<&LumberSize>, on: Option<ArchId>, room: f64) -> Option<LumberSize> {
        let layout = &self.timber.layout;
        let asked = own.unwrap_or(&layout.joist);
        let size = LumberSize { plies: 1, ..asked.fitting(self.timber.standard, room)? };
        if (own.is_some() || self.timber.joist_asked) && size.depth < asked.depth - 1e-9 {
            let whose = on.map_or_else(|| self.i.name.clone(), room_label);
            self.note(None, on, format!("The joists under {whose} are {size}: {asked} does not fit in the floor."));
        }
        Some(size)
    }

    fn outline(&mut self, k: usize) {
        let i = self.i;
        let o = &i.outlines[k];
        let ring: Vec<Vec2> = o.sides.iter().map(|s| s.a).collect();
        let by: Vec<f64> = o.sides.iter().map(|s| s.inset).collect();
        let Some(points) = inset(&ring, &by) else {
            return self.note(None, None, format!("The outline of {} is too narrow or too crooked for joists.", i.name));
        };
        let edges: Vec<Edge> = sides(&points.iter().map(|p| p.0).collect::<Vec<_>>())
            .zip(&points)
            .map(|((a, b), (_, k))| match k.and_then(|k| o.sides.get(k)) {
                Some(s) => Edge::new((a, b), s.along, s.held),
                None => Edge::new((a, b), Along::Rim, true),
            })
            .collect();
        let ring: Vec<Vec2> = edges.iter().map(|e| e.a).collect();
        let deck = self.timber.layout.deck_thickness;
        let room = i.structure - deck - if o.stem || o.bare { self.sill.width } else { 0.0 };
        let Some(size) = self.size(None, None, room) else {
            return self.note(None, None, format!("The floor of {} is too thin for joists.", i.name));
        };
        let top = i.top - deck;
        let level = Part { rings: vec![ring.clone()], size, spacing: self.timber.layout.joist_spacing, top, ..Default::default() };
        let j = level.z().0;
        let way = self.ways.iter().find(|w| w.0 == k).map(|w| w.1).unwrap_or_else(|| self.way(&level, &edges));
        if self.dry {
            self.ways.push((k, way));
        }
        let parts = self.parts(level, (&ring, way), room);
        self.made.under.push(Under {
            ring: ring.clone(),
            z: j,
            inner: parts.iter().filter(|p| p.room.is_some() && !p.rings.is_empty()).map(|p| (p.rings[0].clone(), p.z().0)).collect(),
        });
        for part in &parts {
            self.field(part, &edges, way);
        }
        if self.dry {
            return;
        }
        self.sills(&points, o, j);
        self.beams(&ring, j);
        self.say(o, way, j);
    }

    /// The floor in pieces: that of the level first, then the rooms framed another way or lying at another height.
    fn parts(&mut self, level: Part, (outline, way): (&[Vec2], Vec2), space: f64) -> Vec<Part> {
        let i = self.i;
        let around = |ring: &[Vec2]| cadcraft_geom::region::interior_point(ring).is_some_and(|p| cadcraft_geom::point_in_polygon(outline, p));
        let mut own: Vec<Part> = Vec::new();
        for r in i.rooms.iter().filter(|r| around(&r.ring)) {
            let f = r.framing.clone().unwrap_or_default();
            if f.joist_direction.is_none() && f.joist.is_none() && f.joist_spacing.is_none() && r.offset == 0.0 {
                continue;
            }
            // A size of its own that the level's floor has too is none.
            let size = if f.joist.is_some() { self.size(f.joist.as_ref(), Some(r.id), space) } else { None };
            let part = Part {
                room: Some(r.id),
                size: size.unwrap_or_else(|| level.size.clone()),
                spacing: f.joist_spacing.unwrap_or(level.spacing),
                direction: f.joist_direction,
                top: level.top + r.offset,
                rings: Vec::new(),
            };
            let same_way = |d: f64| direction_of(d).cross(way).abs() < 1e-6;
            if (Part { direction: None, ..part.clone() }).like(&level) && f.joist_direction.is_some_and(same_way) {
                continue;
            }
            // Out to the walls round it, unless it lies lower or higher: then it hangs in the floor beside it.
            let out: Vec<f64> = r.out.iter().map(|d| if r.offset == 0.0 { -d } else { 0.0 }).collect();
            let ring = inset(&r.ring, &out).map_or_else(|| r.ring.clone(), |p| p.into_iter().map(|p| p.0).collect());
            match own.iter_mut().find(|p| p.like(&part)) {
                Some(p) => p.rings.push(ring),
                None => own.push(Part { rings: vec![ring], ..part }),
            }
        }
        let mut out = vec![level];
        if own.is_empty() && i.wells.is_empty() {
            return out;
        }
        let mut cut: Vec<Vec<Vec2>> = i.wells.clone();
        let mut inner: Vec<Part> = Vec::new();
        for p in own {
            let joined = p
                .rings
                .iter()
                .skip(1)
                .try_fold(vec![p.rings[..1].to_vec()], |all, r| combined(&all.concat(), std::slice::from_ref(r), BoolOp::Union));
            let within = joined.and_then(|j| combined(&j.concat(), &[outline.to_vec()], BoolOp::Intersect));
            let Some(pieces) = within.and_then(|w| if cut.is_empty() { Some(w) } else { combined(&w.concat(), &cut, BoolOp::Subtract) }) else {
                let room = p.room.unwrap_or_default();
                self.note(None, p.room, format!("{} could not be framed by itself: its joists run with the others.", room_label(room)));
                continue;
            };
            let w = 2.0 * out[0].size.width;
            for rings in pieces {
                // The next one leaves room for the double boards round this one.
                cut.push(crate::poly::offset_polygon(&rings[0], &vec![w; rings[0].len()], true).unwrap_or_else(|| rings[0].clone()));
                inner.push(Part { rings, ..p.clone() });
            }
        }
        let mut holes: Vec<Vec<Vec2>> = i.wells.clone();
        holes.extend(inner.iter().map(|p| p.rings[0].clone()));
        let joined =
            holes.iter().skip(1).try_fold(vec![holes[..1].to_vec()], |all, r| combined(&all.concat(), std::slice::from_ref(r), BoolOp::Union));
        match joined.and_then(|h| combined(&out[0].rings, &h.concat(), BoolOp::Subtract)) {
            Some(pieces) => {
                let level = out.remove(0);
                out.extend(pieces.into_iter().map(|rings| Part { rings, ..level.clone() }));
                if out.is_empty() {
                    out.push(Part { rings: Vec::new(), ..level });
                }
            }
            None => {
                self.note(None, None, format!("The holes in the floor of {} could not be framed.", i.name));
                inner.clear();
            }
        }
        out.extend(inner);
        out
    }

    /// What the joists of `part` are laid out in, and the walls its carriers are.
    fn piece(&self, part: &Part, rings: &[Vec<Vec2>], outline: &[Edge]) -> (Field, Vec<Option<ArchId>>) {
        let z = part.z();
        let hung = part.room.is_some() && part.top != self.i.top - self.timber.layout.deck_thickness;
        let on_outline = |a: Vec2, b: Vec2| {
            let near = |e: &&Edge| {
                let dir = (e.b - e.a).normalized();
                let off = |p: Vec2| dir.cross(p - e.a).abs() < 1e-4;
                let mid = (a.mid(b) - e.a).dot(dir);
                off(a) && off(b) && mid > 0.0 && mid < e.a.dist(e.b)
            };
            outline.iter().find(near).copied()
        };
        let edge = |(a, b): (Vec2, Vec2)| match on_outline(a, b) {
            Some(e) => Edge::new((a, b), e.along, e.held),
            None if part.room.is_none() => Edge::new((a, b), Along::Header, true),
            None => Edge::new((a, b), if hung { Along::Rim } else { Along::Nothing }, true),
        };
        let mut field = Field { width: part.size.width, spacing: part.spacing, ..Default::default() };
        field.rings = rings.iter().map(|r| sides(r).map(edge).collect()).collect();
        let mut walls: Vec<Option<ArchId>> = Vec::new();
        for b in &self.i.below {
            if b.through || (b.beam.is_some() && b.z.1 > z.0 + LEVEL && b.z.0 < z.1) {
                field.solid.push((Carrier::new((b.a, b.b), b.half, None), b.through));
            } else if b.beam.is_none() || (b.z.1 >= z.0 - FURRING - 1e-6 && b.z.1 <= z.0 + LEVEL) {
                field.carriers.push(b.carrier(z.0, self.sill.depth));
                walls.push(b.wall);
            }
        }
        (field, walls)
    }

    /// The way the joists of the level run: the short way, or the long one where joists run free too far the short way
    /// and not, or much less, the long way. Rooms framed another way change nothing in it.
    fn way(&self, level: &Part, outline: &[Edge]) -> Vec2 {
        let ring: Vec<Vec2> = outline.iter().map(|e| e.a).collect();
        let short = short_way(&ring);
        if self.i.below.is_empty() {
            return short;
        }
        let long = canonical(short.perp());
        let (field, _) = self.piece(level, std::slice::from_ref(&ring), outline);
        let far = |d: Vec2| Bay::new(&field, d, start_of(outline, d)).too_long();
        match far(short) {
            Some(one) if far(long).is_none_or(|other| other < one * MUCH_LESS) => long,
            _ => short,
        }
    }

    /// The boards of `part`; the joists of the level run along `usual`.
    fn field(&mut self, part: &Part, outline: &[Edge], usual: Vec2) {
        let (field, walls) = self.piece(part, &part.rings, outline);
        let z = part.z();
        let ring: Vec<Vec2> = part.rings.first().cloned().unwrap_or_default();
        let way = part.direction.map_or(usual, direction_of);
        let mut bay = Bay::new(&field, way, start_of(outline, way));
        self.made.bears.extend(walls.iter().zip(&bay.bears).filter(|(_, b)| **b).filter_map(|(w, _)| *w));
        if self.dry {
            return;
        }
        let blocked: Vec<&RoomOver> = self.i.rooms.iter().filter(|r| r.framing.as_ref().is_some_and(|f| f.blocking == Some(true))).collect();
        let in_one = |p: Vec2| blocked.iter().any(|r| cadcraft_geom::point_in_polygon(&r.ring, p));
        bay.joists((!blocked.is_empty()).then_some(in_one));
        let (out, full) = (bay.out, bay.full);
        if full {
            self.note(None, part.room, format!("The floor of {} has more joists than are drawn.", self.i.name));
        }
        // A room with a hole in its middle has its joists beside that.
        let over = |r: &RoomOver| {
            out.iter().any(|p| (1..8).any(|k| cadcraft_geom::point_in_polygon(&r.ring, super::on_middle(&p.ring, f64::from(k) / 8.0))))
        };
        let inside = |r: &RoomOver| cadcraft_geom::region::interior_point(&r.ring).is_some_and(|p| cadcraft_geom::point_in_polygon(&ring, p));
        let under: Vec<ArchId> = self.i.rooms.iter().filter(|r| inside(r) || over(r)).map(|r| r.id).collect();
        for p in out {
            self.push(p, z, &part.size);
        }
        let mut turn = way.y.atan2(way.x).to_degrees().rem_euclid(180.0);
        if turn > 180.0 - 1e-9 {
            turn = 0.0;
        }
        let about = Joists { size: part.size.clone(), spacing: part.spacing, direction: turn, z };
        for id in under {
            if part.room.map_or(!self.made.by_room.contains_key(&id), |own| own == id) {
                self.made.by_room.insert(id, about.clone());
            }
        }
        if part.room.is_none() && self.made.joists.is_none() {
            self.made.joists = Some(about);
        }
    }

    fn push(&mut self, p: Piece, z: (f64, f64), size: &LumberSize) {
        let board = Board { ring: p.ring, z, along: p.along, material: self.timber.material.clone(), ..Default::default() };
        self.boards.push((p.role, board, size.clone()));
    }

    /// Plates that fill the space from `foot` up to `z`, under joists or on concrete: as many as fit, the last one tight.
    fn stack(&mut self, ring: &[Vec2], along: Vec2, (foot, z): (f64, f64), size: &LumberSize) {
        let mut top = z;
        for _ in 0..4 {
            if top - size.width < foot - 1e-6 {
                break;
            }
            self.push(Piece { role: MemberRole::SillPlate, ring: ring.to_vec(), along }, (top - size.width, top), size);
            top -= size.width;
        }
    }

    /// The plates on the concrete under the edges of the floor and in the middle of it; `z` is the underside of the
    /// joists.
    fn sills(&mut self, points: &[(Vec2, Option<usize>)], o: &Outline, z: f64) {
        let size = self.sill.clone();
        let ring: Vec<Vec2> = points.iter().map(|p| p.0).collect();
        let concrete: Vec<Option<f64>> = points.iter().map(|p| p.1.and_then(|k| o.sides.get(k)).and_then(|s| s.concrete)).collect();
        let bands: Vec<Band> = sides(&ring).zip(&concrete).map(|(e, c)| Band::new(e, if c.is_some() { size.depth } else { 0.0 }, 1)).collect();
        let mut plan = Plan::of(bands.iter().map(|b| (b.a, b.b)));
        for (k, top) in concrete.iter().enumerate() {
            let Some(top) = top else { continue };
            if let Some(shape) = along_edge(&bands, k, (0.0, size.depth)) {
                self.stack(&shape, (bands[k].b - bands[k].a).normalized(), (top.min(z - size.width), z), &size);
                plan.taken.push((shape, true));
            }
        }
        for b in self.i.below.iter().filter(|b| b.concrete && !b.through) {
            let Some(size) = size.fitting(self.timber.standard, 2.0 * b.half) else { continue };
            self.along_line(&mut plan, b, (b.z.1.min(z - size.width), z), &size);
        }
    }

    /// Plates along the middle of `b`, as far as it lies under the floor of `plan`.
    fn along_line(&mut self, plan: &mut Plan, b: &Below, z: (f64, f64), size: &LumberSize) {
        let d = (b.b - b.a).normalized();
        let s = b.a.dot(d.perp());
        let (from, to) = (b.a.dot(d) - b.half, b.b.dot(d) + b.half);
        for g in plan.gaps(d, (s - size.depth / 2.0, s + size.depth / 2.0)) {
            let (u, v) = (g.from.max(from), g.to.min(to));
            if v - u > size.depth {
                let at = |u: f64, t: f64| d * u + d.perp() * (s + t * size.depth / 2.0);
                let shape = vec![at(u, -1.0), at(v, -1.0), at(v, 1.0), at(u, 1.0)];
                self.stack(&shape, d, z, size);
                plan.taken.push((shape, true));
            }
        }
    }

    /// Plates on the beams under the joists that do not reach up to them, and a word about those too low for that.
    fn beams(&mut self, ring: &[Vec2], z: f64) {
        let mut plan = Plan::of(sides(ring));
        for b in self.i.below.iter().filter(|b| b.beam.is_some()) {
            let gap = z - b.z.1;
            let crosses = plan.contains(b.a.mid(b.b));
            if gap > LEVEL && gap <= FURRING + 1e-6 {
                if let Some(size) = self.sill.fitting(self.timber.standard, 2.0 * b.half) {
                    self.along_line(&mut plan, b, (b.z.1, z), &size);
                }
            } else if gap > FURRING && gap < 0.3 && crosses {
                let name = b.beam.map(beam_label).unwrap_or_default();
                self.note(None, None, format!("The top of {name} is {gap:.2} m below the joists of {}.", self.i.name));
            }
        }
    }

    /// What there is to say about the outline `o`, whose joists run along `way` with their underside at `z`.
    fn say(&mut self, o: &Outline, way: Vec2, z: f64) {
        let i = self.i;
        if o.bare {
            let whose = if i.outlines.len() == 1 { i.name.clone() } else { format!("a part of {}", i.name) };
            self.note(None, None, format!("No foundation is drawn under {whose}. Its floor rests on nothing."));
        }
        for s in o.sides.iter().filter(|s| !o.bare && !s.held && s.a.dist(s.b) > PAST_THE_WALL) {
            let across = (s.b - s.a).normalized().dot(way).abs() < 0.7;
            // Where only its end stands out, the wall round the corner says so.
            let partly = s.reach.is_none() && o.sides.iter().any(|t| t.wall == s.wall && t.held);
            let Some(wall) = s.wall.filter(|_| !partly) else { continue };
            let text = match s.reach {
                Some(d) if (0.0..=PAST_THE_WALL).contains(&d) && across => continue,
                Some(d) if d >= 0.0 => format!("{} stands {d:.2} m out past the wall below. A beam is needed.", wall_label(wall)),
                Some(d) => format!("{} stands {:.2} m inside the wall below. A beam is needed.", wall_label(wall), -d),
                None => format!("No wall stands under {}. A beam is needed.", wall_label(wall)),
            };
            self.note(Some(wall), None, text);
        }
        let mut said = Vec::new();
        for (wall, past) in o.sides.iter().filter(|s| s.past > STANDS_PAST).filter_map(|s| Some((s.wall?, s.past))) {
            if !said.contains(&wall) {
                said.push(wall);
                self.note(
                    Some(wall),
                    None,
                    format!("The studs of {} stand {:.0} mm in past the concrete under it.", wall_label(wall), past * 1000.0),
                );
            }
        }
        for r in i.rooms.iter().filter(|r| r.offset != 0.0) {
            let depth = self.made.by_room.get(&r.id).map_or(0.0, |j| j.size.depth);
            let how = if r.offset < 0.0 { "lower" } else { "higher" };
            let rest = if r.offset.abs() < depth { "hangs in it" } else { "rests on nothing" };
            let text = format!("The floor of {} lies {:.2} m {how} than the one round it and {rest}.", room_label(r.id), r.offset.abs());
            self.note(None, Some(r.id), text);
        }
        if let Some(c) = i.ceiling.filter(|c| z - c > FURRING + 1e-6) {
            self.note(None, None, format!("The ceiling under {} hangs {:.2} m below the joists and has no frame.", i.name, z - c));
        }
    }

    /// Every board in the room its middle lies in, or the nearest one.
    fn done(mut self) -> FloorMade {
        // A room under whose floor no joist has its middle has a frame all the same.
        let mut by_room: BTreeMap<ArchId, Laid> = self.made.by_room.keys().map(|id| (*id, Laid::new(Framed::Floor, *id))).collect();
        let mut loose = Laid::new(Framed::Level, ArchId(self.i.level));
        for (role, board, size) in std::mem::take(&mut self.boards) {
            let mid = crate::poly::centre(&board.ring);
            let out = match self.nearest(mid) {
                Some(id) => by_room.entry(id).or_insert_with(|| Laid::new(Framed::Floor, id)),
                None => &mut loose,
            };
            out.add(role, Place::At(mid), size, board);
        }
        self.made.rooms = by_room.into_iter().map(|(id, l)| (id, l.done().into_iter().collect())).collect();
        self.made.loose = loose.done().into_iter().collect();
        self.made
    }

    /// The room `p` is in, or the nearest one; of several the smallest.
    fn nearest(&self, p: Vec2) -> Option<ArchId> {
        let off = |r: &RoomOver| {
            if cadcraft_geom::point_in_polygon(&r.ring, p) {
                return 0.0;
            }
            sides(&r.ring).map(|(a, b)| crate::poly::point_segment_dist(p, a, b)).fold(f64::INFINITY, f64::min)
        };
        let near = self.i.rooms.iter().map(|r| (off(r), crate::poly::ring_area(&r.ring), r.id)).filter(|x| x.0.is_finite());
        near.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2))).map(|x| x.2)
    }
}
