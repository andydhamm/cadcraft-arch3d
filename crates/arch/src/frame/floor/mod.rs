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
use super::meet::{bounds, near};
use super::member::{Framed, Laid, MemberRole, Members, Place};
use crate::boards::Board;
use area::{Along, Band, Edge, Plan, Rings, along_edge, combined, inset, sides, spread, without};
use field::{Bay, Carrier, Field, Piece};
use garage::Garage;
use slant::{Boxed, squared};
use under_walls::Standing;

pub(super) mod area;
pub(super) mod field;
mod garage;
mod input;
mod outline;
mod slant;
#[cfg(test)]
mod tests;
mod under_walls;

pub use garage::{Concrete, ConcretePart};
pub(super) use input::{Prints, Strips, has_joists, inputs, is_framed};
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
/// Two boards that go on in one another run at less than this to each other, as a sine: neither holds the other.
const ALONGSIDE: f64 = 0.02;
/// Two double boards in one line this near each other are one (m).
const SPLICE: f64 = 0.02;
/// How far an edge of a room is moved to be square to the joists of the level (m).
const NEARLY: f64 = 0.02;
/// The least corner of floor beside a hole at a slant that is framed (square metres).
const LEAST_CORNER: f64 = 0.02;

/// Whether a beam with its top at `top` carries joists with their underside at `z`: on a plate where it lies a little
/// under them.
pub(super) fn reaches(top: f64, z: f64) -> bool {
    top >= z - FURRING - 1e-6
}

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
    /// Whether the floor of a garage begins there.
    beside: bool,
}

/// The outline of one building on a level, or of a room by itself.
#[derive(Clone, Debug, Default, PartialEq)]
struct Outline {
    /// The room it is, when it is that of no building.
    room: Option<ArchId>,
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
    curved: bool,
    /// How far the outer and the inner face of the wall lie out over its timber.
    cover: (f64, f64),
    /// Its foot and its top as they are drawn.
    z: (f64, f64),
}

impl Below {
    /// Its timber seen from above.
    fn body(&self) -> Vec<Vec2> {
        let side = (self.b - self.a).normalized().perp() * self.half;
        vec![self.a - side, self.b - side, self.b + side, self.a + side]
    }

    /// The same with its ends drawn back out of the bodies `solid`. Where the only one of those is in line with it, both
    /// go on over the corner between them: it ends in the middle of that.
    fn short_of(&self, solid: &[Vec<Vec2>]) -> Below {
        let (dir, len) = ((self.b - self.a).normalized(), self.a.dist(self.b));
        let in_line = |s: &Vec<Vec2>| (s[1] - s[0]).normalized().cross(dir).abs() < ALONGSIDE;
        let back = |from: Vec2, way: Vec2| {
            let on = |k: u32| from + way * (f64::from(k) * 0.01);
            let met = |s: &&Vec<Vec2>| (0..15).any(|k| cadcraft_geom::point_in_polygon(s, on(k)));
            if solid.iter().any(|s| met(&s)) && solid.iter().filter(met).all(in_line) {
                return from + way * self.half.min(len / 2.0);
            }
            let within = |k: &u32| solid.iter().any(|s| cadcraft_geom::point_in_polygon(s, on(*k)));
            // It begins within a hand's width of the end, and goes on for half a metre at most.
            let out = (0..15).find(within).and_then(|k| (k..k + 50).find(|k| !within(k)));
            out.map_or(from, |k| from + way * (f64::from(k) * 0.01).min(len / 2.0))
        };
        Below { a: back(self.a, dir), b: back(self.b, -dir), ..self.clone() }
    }

    /// Whether it lies along the edge from `p` to `q` for a good stretch, under a board `width` thick on it.
    fn runs_under(&self, (p, q): (Vec2, Vec2), width: f64) -> bool {
        let (dir, len) = ((q - p).normalized(), p.dist(q));
        let on = |x: Vec2| ((x - p).dot(dir), dir.cross(x - p).abs());
        let ((s, off), (t, other)) = (on(self.a), on(self.b));
        off.max(other) < self.half + width / 2.0 && s.max(t).min(len) - s.min(t).max(0.0) > PAST_THE_WALL.min(len / 2.0)
    }

    /// Whether the timber of both is in one place somewhere.
    fn touches(&self, o: &Below) -> bool {
        let near = |p: Vec2, l: &Below| crate::poly::point_segment_dist(p, l.a, l.b) <= self.half + o.half;
        let cross = |k: &Below, l: &Below| ((k.b - k.a).cross(l.a - k.a) > 0.0) != ((k.b - k.a).cross(l.b - k.a) > 0.0);
        near(self.a, o) || near(self.b, o) || near(o.a, self) || near(o.b, self) || (cross(self, o) && cross(o, self))
    }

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
    /// The holes in it: those of stairs, as many as `stairs` says, then the open parts.
    wells: Vec<Vec<Vec2>>,
    stairs: usize,
    below: Vec<Below>,
    /// The inside walls that stand on it.
    standing: Vec<Standing>,
    /// What stands beside the floor and reaches into its height, as concrete walls round a garage that lies lower do.
    blocks: Vec<(Vec<Vec2>, (f64, f64))>,
    /// The garages on the level: no wood lies in their floors.
    garages: Vec<Garage>,
    /// The stem walls the wooden floor beside them rests on, where the foundation has none.
    stems: Vec<Concrete>,
    /// The way the joists of its outlines run, by the place of the outline, where it is worked out already.
    ways: Vec<(usize, Vec2)>,
}

impl FloorIn {
    /// This floor with those of `walls` on it that run along its joists: one across them stands on many.
    fn with_standing(mut self, walls: &[Standing]) -> FloorIn {
        let own = self.rooms.iter().filter_map(|r| r.framing.as_ref()?.joist_direction).map(direction_of);
        let ways: Vec<Vec2> = self.ways.iter().map(|w| w.1).chain(own).collect();
        self.standing = walls.iter().filter(|s| ways.iter().any(|d| s.runs_along(*d))).cloned().collect();
        self
    }

    /// Whether `o` is the same floor, whatever walls stand on it.
    fn is_but_for_standing(&self, o: &FloorIn) -> bool {
        let FloorIn {
            level,
            name,
            top,
            structure,
            ceiling,
            without,
            outlines,
            rooms,
            wells,
            stairs,
            below,
            standing: _,
            blocks,
            garages,
            stems,
            ways,
        } = self;
        (level, name, top, structure, ceiling, without) == (&o.level, &o.name, &o.top, &o.structure, &o.ceiling, &o.without)
            && (outlines, rooms, wells, stairs, below) == (&o.outlines, &o.rooms, &o.wells, &o.stairs, &o.below)
            && (blocks, garages, stems, ways) == (&o.blocks, &o.garages, &o.stems, &o.ways)
    }

    /// The concrete under the walls round its garages.
    pub fn concrete(&self) -> impl Iterator<Item = &Concrete> {
        self.garages.iter().flat_map(|g| &g.edge).chain(&self.stems)
    }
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

impl Joists {
    /// Joists whose underside lies at `foot`.
    pub(super) fn new(size: LumberSize, spacing: f64, direction: f64, foot: f64) -> Joists {
        let z = (foot, foot + size.depth);
        Joists { size, spacing, direction, z }
    }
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
    /// Whether it is the concrete of a garage.
    pub concrete: bool,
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

/// What a piece of the floor is there for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum For {
    /// The floor of the level.
    #[default]
    Level,
    /// Rooms that are framed another way, all of them alike.
    Rooms(Vec<ArchId>),
    /// The floor between a hole at a slant and the square boards round it, by the place of the hole.
    Corner(usize),
}

/// A piece of the floor whose joists are all alike.
#[derive(Clone, Debug, Default)]
struct Part {
    rings: Rings,
    is: For,
    size: LumberSize,
    spacing: f64,
    direction: Option<f64>,
    /// The top of the joists.
    top: f64,
}

impl Part {
    /// The first of its rooms.
    fn room(&self) -> Option<ArchId> {
        if let For::Rooms(ids) = &self.is { ids.first().copied() } else { None }
    }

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
    /// The holes as they are framed: square to the joists.
    holes: Vec<Vec<Vec2>>,
    /// What of them stays open.
    open: Vec<Vec<Vec2>>,
    /// Only to find out which walls carry the joists: no board is laid.
    dry: bool,
    /// What the way of the joists was found with, for the floor of the level in one piece.
    tried: Option<Tried>,
}

/// Joists laid out one way: which walls carry them, and how far those run free that are longer than a board.
struct Tried {
    way: Vec2,
    ring: Vec<Vec2>,
    bears: Vec<bool>,
    far: Vec<(f64, Vec2)>,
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

/// The direction of joists along `d`, in degrees from 0 up to 180.
fn angle_of(d: Vec2) -> f64 {
    let turn = d.y.atan2(d.x).to_degrees().rem_euclid(180.0);
    if turn > 180.0 - 1e-9 { 0.0 } else { turn }
}

/// Whether the line from `a` to `b` lies on one of `edges`.
fn lies_on(mut edges: impl Iterator<Item = (Vec2, Vec2)>, (a, b): (Vec2, Vec2)) -> Option<usize> {
    edges.position(|(p, q)| {
        let dir = (q - p).normalized();
        let off = |x: Vec2| dir.cross(x - p).abs() < 1e-4;
        let mid = (a.mid(b) - p).dot(dir);
        off(a) && off(b) && mid > 0.0 && mid < p.dist(q)
    })
}

fn is_double(role: MemberRole) -> bool {
    matches!(role, MemberRole::Header | MemberRole::Trimmer)
}

/// Whether the end `end` of a board, `out` the way out of it, lies on one of `below` or ends at the side of one that holds
/// it there.
fn is_over(below: &[(Vec<Vec2>, bool)], (end, out): (Vec2, Vec2)) -> bool {
    below.iter().any(|(ring, holds)| {
        // A hand's width past the wall under it, it still lies on that.
        let over = |u: &f64| cadcraft_geom::point_in_polygon(ring, end - out * *u);
        [0.02, 0.06, 0.1, 0.14].iter().any(over) || (*holds && over(&-2e-3))
    })
}

fn direction_of(degrees: f64) -> Vec2 {
    let turn = degrees.rem_euclid(180.0);
    if (turn - 90.0).abs() < 1e-9 { Vec2::Y } else { Vec2::from_angle(turn.to_radians()) }
}

impl<'a> Laying<'a> {
    fn new(i: &'a FloorIn, timber: &'a Timber, dry: bool) -> Laying<'a> {
        let sill = LumberSize { plies: 1, ..timber.standard.layout().exterior_stud };
        Laying {
            i,
            timber,
            sill,
            boards: Vec::new(),
            made: FloorMade::default(),
            ways: i.ways.clone(),
            holes: Vec::new(),
            open: Vec::new(),
            dry,
            tried: None,
        }
    }

    fn run(&mut self) {
        let i = self.i;
        if i.without == Without::Landing {
            return self.note(None, None, format!("The floor of {} hangs between its walls and is not framed.", i.name));
        }
        (0..i.outlines.len()).for_each(|k| self.outline(k));
        let garages = if self.dry { &[][..] } else { &i.garages[..] };
        for g in garages {
            self.made.under.extend(g.area.iter().map(|ring| Under { ring: ring.clone(), z: i.top - i.structure, inner: Vec::new(), concrete: true }));
            if g.by_door {
                let text = match g.room {
                    Some(id) => format!("A garage door opens into {}: it counts as a garage, and no joists lie in its floor.", room_label(id)),
                    None => format!(
                        "A garage door opens into a part of {} without a room: it counts as a garage, and no joists lie in its floor.",
                        i.name
                    ),
                };
                self.note(None, g.room, text);
            }
        }
    }
}

/// `i` with the inside walls the joists rest on said, and without the others: what is left tells whether another frame
/// is to be laid out.
pub(super) fn settled(i: &FloorIn, timber: &Timber) -> FloorIn {
    if i.below.is_empty() && i.standing.is_empty() {
        return i.clone();
    }
    let mut l = Laying::new(i, timber, true);
    l.run();
    let bears = l.made.bears;
    let mut out = FloorIn { ways: l.ways, ..i.clone() };
    // The plates on concrete and on beams end at those of every wall they meet.
    let plated: Vec<&Below> = i.below.iter().filter(|b| b.concrete || b.beam.is_some()).collect();
    // Double boards that meet at a corner lie on whatever wall is there.
    let corners = !i.wells.is_empty() || i.rooms.iter().any(|r| r.framing.is_some());
    out.below.retain_mut(|b| {
        let chosen = b.bears.is_none() && b.wall.is_some_and(|w| bears.contains(&w));
        let stays = b.bears == Some(true) || b.through || b.concrete;
        if chosen || !stays {
            b.bears = Some(chosen);
        }
        chosen || stays || corners || plated.iter().any(|p| p.touches(b))
    });
    out.with_standing(&i.standing)
}

/// The same from `before`, a floor and what was [`settled`] of it, where only other walls stand on it now: what carries the
/// joists does not depend on them.
pub(super) fn settled_again((input, settled): (&FloorIn, &FloorIn), i: &FloorIn) -> Option<FloorIn> {
    (!settled.ways.is_empty() && input.is_but_for_standing(i)).then(|| settled.clone().with_standing(&i.standing))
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
        let own_height = |p: &&Part| p.room().is_some() && !p.rings.is_empty() && (p.z().0 - j).abs() > 1e-6;
        let others: Vec<(&Rings, f64)> = parts.iter().filter(own_height).map(|p| (&p.rings, p.z().0)).collect();
        self.made.under.push(Under { ring: ring.clone(), z: j, inner: others.iter().map(|(r, z)| (r[0].clone(), *z)).collect(), concrete: false });
        let mut far: Vec<(Option<ArchId>, f64)> = Vec::new();
        for part in &parts {
            for (longest, at) in self.field(part, &edges, way) {
                // Of several rooms framed alike the one these joists are under.
                let room = if let For::Rooms(ids) = &part.is { self.nearest_of(at, |id| ids.contains(&id)) } else { None };
                match far.iter_mut().find(|f| f.0 == room) {
                    Some(f) => f.1 = f.1.max(longest),
                    None => far.push((room, longest)),
                }
            }
        }
        if self.dry {
            return;
        }
        self.rims((&edges, &points), &parts[0]);
        self.plates(&points, o, (j, &others));
        self.say(o, way, j);
        if (parts.len() > 1 || !i.wells.is_empty()) && !o.bare {
            let below = self.supports(&parts[0]);
            self.join(&below);
            self.corners(&below);
        }
        for (room, by) in far.into_iter().filter(|_| !o.bare) {
            let whose = room.map_or_else(|| i.name.clone(), room_label);
            self.note(None, room, format!("The joists under {whose} run {by:.1} m with nothing under them."));
        }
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
                is: For::Rooms(vec![r.id]),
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
            let ring = if r.offset == 0.0 { spread(&r.ring, &r.out) } else { None }.unwrap_or_else(|| r.ring.clone());
            // Square to the boards round it.
            let ring = squared(&ring, way, NEARLY).unwrap_or(ring);
            match own.iter_mut().find(|p| p.like(&part)) {
                Some(p) => {
                    p.rings.push(ring);
                    if let For::Rooms(ids) = &mut p.is {
                        ids.push(r.id);
                    }
                }
                None => own.push(Part { rings: vec![ring], ..part }),
            }
        }
        let corners = self.square_holes(&level, &own, way);
        let mut out = vec![level];
        if own.is_empty() && i.wells.is_empty() {
            return out;
        }
        let mut cut: Vec<Vec<Vec2>> = self.holes.clone();
        let mut inner: Vec<Part> = Vec::new();
        for p in own {
            let joined = p
                .rings
                .iter()
                .skip(1)
                .try_fold(vec![p.rings[..1].to_vec()], |all, r| combined(&all.concat(), std::slice::from_ref(r), BoolOp::Union));
            let within = joined.and_then(|j| combined(&j.concat(), &[outline.to_vec()], BoolOp::Intersect));
            let Some(pieces) = within.and_then(|w| if cut.is_empty() { Some(w) } else { combined(&w.concat(), &cut, BoolOp::Subtract) }) else {
                let For::Rooms(ids) = &p.is else { continue };
                for id in ids {
                    self.note(None, Some(*id), format!("{} could not be framed by itself: its joists run with the others.", room_label(*id)));
                }
                continue;
            };
            let w = 2.0 * out[0].size.width;
            for rings in pieces {
                // The next one leaves room for the double boards round this one.
                cut.push(spread(&rings[0], &vec![w; rings[0].len()]).unwrap_or_else(|| rings[0].clone()));
                inner.push(Part { rings, ..p.clone() });
            }
        }
        let holes = self.holes.iter().chain(inner.iter().map(|p| &p.rings[0]));
        match holes.fold(Some(vec![out[0].rings.clone()]), |left, hole| without(left?, hole)) {
            Some(pieces) => {
                let level = out.remove(0);
                out.extend(pieces.into_iter().map(|rings| Part { rings, ..level.clone() }));
                if out.is_empty() {
                    out.push(Part { rings: Vec::new(), ..level });
                }
            }
            None => {
                self.note(None, None, format!("The holes in the floor of {} could not be framed.", i.name));
                return out;
            }
        }
        out.extend(inner);
        out.extend(corners.iter().flat_map(|c| self.free_of(c, outline)));
        out
    }

    /// The floor `corner` beside a hole as far as it lies in the outline and in no other hole; what lies in the boxes of
    /// two of them goes with the first.
    fn free_of(&self, corner: &Part, outline: &[Vec2]) -> Vec<Part> {
        let For::Corner(own) = corner.is else { return Vec::new() };
        let mut left = combined(&corner.rings, &[outline.to_vec()], BoolOp::Intersect).unwrap_or_default();
        for k in (0..self.holes.len()).filter(|k| *k != own) {
            let hole = if k < own { &self.holes[k] } else { &self.open[k] };
            left = without(left, hole).unwrap_or_default();
        }
        let size = |rings: &Rings| rings.iter().map(|r| crate::join::polygon_area(r)).sum::<f64>();
        left.into_iter().filter(|r| size(r) > LEAST_CORNER).map(|rings| Part { rings, ..corner.clone() }).collect()
    }

    /// Works out the holes as they are framed: one of a stair, or with four corners, that is not square to the joists round
    /// it gets boards that are. What is left between these and the hole itself are pieces of floor too.
    fn square_holes(&mut self, level: &Part, own: &[Part], way: Vec2) -> Vec<Part> {
        let i = self.i;
        let mut corners = Vec::new();
        self.holes = i.wells.clone();
        self.open = i.wells.clone();
        for (k, well) in i.wells.iter().enumerate() {
            let mid = crate::poly::centre(well);
            // The room it is in, or that is round most of it.
            let within = |p: &&Part| {
                let beside = |c: &&Vec2| p.rings.iter().any(|r| cadcraft_geom::point_in_polygon(r, mid + (**c - mid) * 1.1));
                2 * well.iter().filter(beside).count() >= well.len()
            };
            let round = own.iter().find(within).unwrap_or(level);
            let way = round.direction.map_or(way, direction_of);
            let Some(boxed) = (k < i.stairs || well.len() == 4).then(|| Boxed::new(well, way, round.spacing)).flatten() else {
                if let Some(square) = squared(well, way, f64::INFINITY) {
                    self.open[k].clone_from(&square);
                    self.holes[k] = square;
                }
                continue;
            };
            (self.holes[k], self.open[k]) = (boxed.square, boxed.hole);
            let direction = Some(angle_of(boxed.way));
            corners.extend(boxed.between.into_iter().map(|rings| Part { rings, is: For::Corner(k), direction, ..round.clone() }));
        }
        corners
    }

    /// What the joists of `part` are laid out in, and the walls its carriers are.
    fn piece(&self, part: &Part, rings: &[Vec<Vec2>], outline: &[Edge]) -> (Field, Vec<Option<ArchId>>) {
        let z = part.z();
        let hung = part.room().is_some() && part.top != self.i.top - self.timber.layout.deck_thickness;
        let edge = |(a, b): (Vec2, Vec2)| {
            if let Some(e) = lies_on(outline.iter().map(|e| (e.a, e.b)), (a, b)).map(|k| outline[k]) {
                return Edge::new((a, b), e.along, e.held);
            }
            // The boards between two pieces are those of the level; round a hole each piece has its own.
            let at = |holes: &[Vec<Vec2>]| lies_on(holes.iter().flat_map(|h| sides(h)), (a, b)).is_some();
            let along = match part.is {
                For::Level => Along::Header,
                For::Rooms(_) if at(&self.holes) => Along::Header,
                For::Rooms(_) if hung => Along::Rim,
                For::Rooms(_) => Along::Nothing,
                For::Corner(k) if at(&self.holes[k..=k]) => Along::Nothing,
                For::Corner(_) => Along::Header,
            };
            Edge::new((a, b), along, true)
        };
        let mut field = Field { width: part.size.width, spacing: part.spacing, ..Default::default() };
        field.rings = rings.iter().map(|r| sides(r).map(edge).collect()).collect();
        let mut walls: Vec<Option<ArchId>> = Vec::new();
        for b in &self.i.below {
            if b.through || (b.beam.is_some() && b.z.1 > z.0 + LEVEL && b.z.0 < z.1) {
                field.solid.push((Carrier::new((b.a, b.b), b.half, None), b.through));
            } else if b.beam.is_none() || (reaches(b.z.1, z.0) && b.z.1 <= z.0 + LEVEL) {
                field.carriers.push(b.carrier(z.0, self.sill.depth));
                walls.push(b.wall);
            }
        }
        (field, walls)
    }

    /// The way the joists of the level run: the short way, or the long one where joists run free too far the short way
    /// and not, or much less, the long way. Rooms framed another way change nothing in it.
    fn way(&mut self, level: &Part, outline: &[Edge]) -> Vec2 {
        let ring: Vec<Vec2> = outline.iter().map(|e| e.a).collect();
        let short = short_way(&ring);
        if self.i.below.is_empty() {
            return short;
        }
        let long = canonical(short.perp());
        let (field, _) = self.piece(level, std::slice::from_ref(&ring), outline);
        let laid = |d: Vec2| Bay::new(&field, d, start_of(outline, d));
        let mut bay = laid(short);
        if let Some(one) = bay.too_long() {
            let other = laid(long);
            if other.too_long().is_none_or(|other| other < one * MUCH_LESS) {
                bay = other;
            }
        }
        let (way, bears, far) = (bay.d, bay.bears, bay.far);
        self.tried = Some(Tried { way, ring, bears, far });
        way
    }

    /// Takes in which of `walls`, that joists of `part` are laid out over in `field`, carry them.
    fn carried(&mut self, (part, field): (&Part, &Field), walls: &[Option<ArchId>], bears: &[bool]) {
        self.made.bears.extend(walls.iter().zip(bears).filter(|(_, b)| **b).filter_map(|(w, _)| *w));
        // A wall along the double boards at the edge of a piece carries them.
        let headers: Vec<(Vec2, Vec2)> = field.rings.iter().flatten().filter(|e| e.along == Along::Header).map(|e| (e.a, e.b)).collect();
        let under = |b: &&Below| b.bears.is_none() && !b.through && headers.iter().any(|e| b.runs_under(*e, part.size.width));
        self.made.bears.extend(self.i.below.iter().filter(under).filter_map(|b| b.wall));
    }

    /// The boards of `part`; the joists of the level run along `usual`. How far those run free that are longer than a
    /// board, with the middle of each.
    fn field(&mut self, part: &Part, outline: &[Edge], usual: Vec2) -> Vec<(f64, Vec2)> {
        let (mut field, walls) = self.piece(part, &part.rings, outline);
        let z = part.z();
        let around = |ring: &[Vec2]| ring.iter().map(|p| bounds(*p, *p, 0.0)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        let here = part.rings.first().and_then(|r| around(r));
        let beside = |b: &&(MemberRole, Board, LumberSize)| {
            let level = b.1.z.0 < z.1 - 1e-6 && b.1.z.1 > z.0 + 1e-6;
            level && here.zip(around(&b.1.ring)).is_some_and(|(a, b)| near(&a, &b))
        };
        field.beside = self.boards.iter().filter(beside).map(|b| b.1.ring.clone()).chain(self.blocks(z)).collect();
        let ring: Vec<Vec2> = part.rings.first().cloned().unwrap_or_default();
        let way = part.direction.map_or(usual, direction_of);
        let whole = |t: &Tried| t.way == way && field.beside.is_empty() && matches!(part.is, For::Level) && part.rings.iter().eq([&t.ring]);
        if let Some(t) = self.tried.take().filter(|t| self.dry && whole(t)) {
            self.carried((part, &field), &walls, &t.bears);
            return t.far;
        }
        let mut bay = Bay::new(&field, way, start_of(outline, way));
        self.carried((part, &field), &walls, &bay.bears);
        let far = std::mem::take(&mut bay.far);
        if self.dry {
            return far;
        }
        let blocked: Vec<&RoomOver> = self.i.rooms.iter().filter(|r| r.framing.as_ref().is_some_and(|f| f.blocking == Some(true))).collect();
        if !matches!(part.is, For::Corner(_)) {
            bay.under_walls(&self.i.standing, z.0);
        }
        let in_one = |p: Vec2| blocked.iter().any(|r| cadcraft_geom::point_in_polygon(&r.ring, p));
        bay.joists((!blocked.is_empty()).then_some(in_one));
        let (out, full) = (bay.out, bay.full);
        if full {
            let one = if let For::Rooms(ids) = &part.is { Some(ids[0]).filter(|_| ids.len() == 1) } else { None };
            self.note(None, one, format!("The floor of {} has more joists than are drawn.", self.i.name));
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
        let about = Joists { size: part.size.clone(), spacing: part.spacing, direction: angle_of(way), z };
        for id in under {
            let its = match &part.is {
                For::Level => !self.made.by_room.contains_key(&id),
                For::Rooms(ids) => ids.contains(&id),
                For::Corner(_) => false,
            };
            if its {
                self.made.by_room.insert(id, about.clone());
            }
        }
        if part.is == For::Level && self.made.joists.is_none() {
            self.made.joists = Some(about);
        }
        far
    }

    /// The rim, or the ledger, where it is missing along the outline because the box round a hole at a slant reaches over it.
    fn rims(&mut self, (edges, points): (&[Edge], &[(Vec2, Option<usize>)]), level: &Part) {
        if self.holes == self.i.wells {
            return;
        }
        let ((low, high), w) = (level.z(), level.size.width);
        let bands: Vec<Band> = edges.iter().map(|e| Band::new((e.a, e.b), w, 1)).collect();
        let mut plan = Plan::of(edges.iter().map(|e| (e.a, e.b)));
        let there = self.boards.iter().filter(|b| b.1.z.0 < high - 1e-6 && b.1.z.1 > low + 1e-6).map(|b| b.1.ring.clone());
        plan.taken = there.chain(self.i.wells.iter().cloned()).map(|shape| (shape, true)).collect();
        for (k, e) in edges.iter().enumerate().filter(|(k, _)| points[*k].1.is_some()) {
            let role = if e.along == Along::Ledger { MemberRole::Ledger } else { MemberRole::Rim };
            for ring in along_edge(&bands, k, (0.0, w)).map(|shape| plan.parts_of(&shape)).unwrap_or_default() {
                self.push(Piece { role, ring, along: (e.b - e.a).normalized() }, (low, high), &level.size);
            }
        }
    }

    /// What stands beside the floor and has some of the heights `z`.
    fn blocks(&self, z: (f64, f64)) -> impl Iterator<Item = Vec<Vec2>> + '_ {
        self.i.blocks.iter().filter(move |b| b.1.0 < z.1 - 1e-6 && b.1.1 > z.0 + 1e-6).map(|b| b.0.clone())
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

    /// The plates under the joists: on the concrete under the edges of the floor and in the middle of it, then on the beams
    /// that do not reach up to them. `z` is the underside of the joists, and that of `others` within their rings.
    fn plates(&mut self, points: &[(Vec2, Option<usize>)], o: &Outline, (z, others): (f64, &[(&Rings, f64)])) {
        let size = self.sill.clone();
        let ring: Vec<Vec2> = points.iter().map(|p| p.0).collect();
        // A point in two rings is not in the level's own part.
        let own = sides(&ring).chain(others.iter().flat_map(|(r, _)| r.iter().flat_map(|r| sides(r))));
        let mut places: Vec<(Plan, f64)> = vec![(Plan::of(own), z)];
        places.extend(others.iter().map(|(r, z)| (Plan::of(r.iter().flat_map(|r| sides(r))), *z)));
        // On a step shorter than a plate is wide those beside it meet.
        let way = |k: usize| (ring[(k + 1) % ring.len()] - ring[k % ring.len()]).normalized();
        let bends = |k: usize| way(k + ring.len() - 1).cross(way(k)).abs().min(way(k).cross(way(k + 1)).abs()) > 0.5;
        let step = |k: usize| ring[k].dist(ring[(k + 1) % ring.len()]) < size.depth && bends(k);
        let of_side = |p: &(Vec2, Option<usize>)| p.1.and_then(|k| o.sides.get(k)).and_then(|s| s.concrete);
        let concrete: Vec<Option<f64>> = points.iter().enumerate().map(|(k, p)| of_side(p).filter(|_| !step(k))).collect();
        let bands: Vec<Band> = sides(&ring).zip(&concrete).map(|(e, c)| Band::new(e, if c.is_some() { size.depth } else { 0.0 }, 1)).collect();
        let i = self.i;
        let framed = || i.below.iter().filter(|b| b.wall.is_some() && (!b.concrete || b.through));
        // A framed wall that ends at concrete leaves that whole.
        let solid: Vec<Vec<Vec2>> = i.below.iter().filter(|b| b.concrete && !b.through).map(Below::body).collect();
        let beside = self.blocks((z - size.width, z));
        let short_of: Vec<Vec<Vec2>> = framed().map(|b| b.short_of(&solid).body()).chain(beside).collect();
        for (plan, _) in &mut places {
            plan.taken = short_of.iter().map(|shape| (shape.clone(), true)).collect();
        }
        let crossed = |shape: &[Vec2]| short_of.iter().any(|f| field::into(shape, f) > STANDS_PAST);
        let mut laid: Vec<Vec<Vec2>> = Vec::new();
        for (k, top) in concrete.iter().enumerate() {
            let Some((top, shape)) = top.zip(along_edge(&bands, k, (0.0, size.depth))) else { continue };
            for (plan, z) in &mut places {
                // At a step between two walls that are not equally thick it ends at the plate laid before it.
                let met = laid.iter().any(|other| field::into(&shape, other) > STANDS_PAST);
                let parts = if others.is_empty() && !met && !crossed(&shape) { vec![shape.clone()] } else { plan.parts_of(&shape) };
                for shape in parts {
                    self.stack(&shape, (bands[k].b - bands[k].a).normalized(), (top.min(*z - size.width), *z), &size);
                    plan.taken.push((shape.clone(), true));
                    laid.push(shape);
                }
            }
        }
        for (plan, _) in &mut places {
            plan.taken = laid.iter().cloned().chain(framed().map(Below::body)).map(|shape| (shape, true)).collect();
        }
        for b in i.below.iter().filter(|b| b.concrete && !b.through) {
            let Some(size) = size.fitting(self.timber.standard, 2.0 * b.half) else { continue };
            for (plan, z) in &mut places {
                self.along_line(plan, b, (b.z.1.min(*z - size.width), *z), &size);
            }
        }
        for b in i.below.iter().filter(|b| b.beam.is_some()) {
            for (plan, z) in &mut places {
                self.on_beam(plan, b, *z);
            }
        }
    }

    /// Plates along the middle of `b`, as far as it lies under the floor of `plan`.
    fn along_line(&mut self, plan: &mut Plan, b: &Below, z: (f64, f64), size: &LumberSize) {
        let d = (b.b - b.a).normalized();
        let s = b.a.dot(d.perp());
        for g in plan.gaps(d, (s - size.depth / 2.0, s + size.depth / 2.0)) {
            let (u, v) = (g.from.max(b.a.dot(d)), g.to.min(b.b.dot(d)));
            if v - u > size.depth {
                let at = |u: f64, t: f64| d * u + d.perp() * (s + t * size.depth / 2.0);
                let shape = vec![at(u, -1.0), at(v, -1.0), at(v, 1.0), at(u, 1.0)];
                self.stack(&shape, d, z, size);
                plan.taken.push((shape, true));
            }
        }
    }

    /// A plate on the beam `b` where it lies a little under the joists of `plan`, whose underside is at `z`, and a word
    /// about it where it lies too low for that.
    fn on_beam(&mut self, plan: &mut Plan, b: &Below, z: f64) {
        let gap = z - b.z.1;
        if gap > LEVEL && gap <= FURRING + 1e-6 {
            if let Some(size) = self.sill.fitting(self.timber.standard, 2.0 * b.half) {
                self.along_line(plan, b, (b.z.1, z), &size);
            }
        } else if gap > FURRING && gap < 0.3 && plan.contains(b.a.mid(b.b)) {
            let name = b.beam.map(beam_label).unwrap_or_default();
            self.note(None, None, format!("The top of {name} is {gap:.2} m below the joists of {}.", self.i.name));
        }
    }

    /// The walls and the beams double boards of `level` rest on, and whether those also hold them that end at their side.
    fn supports(&self, level: &Part) -> Vec<(Vec<Vec2>, bool)> {
        let z = level.z();
        let walls = self.i.below.iter().filter(|b| b.wall.is_some());
        // A beam carries them where it lies right under them, and holds them at its side where it stands between them.
        let beams = self.i.below.iter().filter(|b| b.beam.is_some() && reaches(b.z.1, z.0) && b.z.0 < z.1);
        walls.map(|b| (b.body(), b.through)).chain(beams.map(|b| (b.body(), b.z.1 > z.0 + LEVEL))).collect()
    }

    /// Makes one of two double boards that go on in one another in two pieces of the floor, with nothing under the joint.
    fn join(&mut self, below: &[(Vec<Vec2>, bool)]) {
        let square = |b: &Board| b.ring.len() == 4;
        let mut k = 0;
        while k < self.boards.len() {
            let (role, b, size) = &self.boards[k];
            let (from, to) = (super::on_middle(&b.ring, 0.0), super::on_middle(&b.ring, 1.0));
            let out = (to - from).normalized();
            // The board that begins where this one ends.
            let goes_on = |(role, o, other): &(MemberRole, Board, LumberSize)| {
                let (p, q) = (super::on_middle(&o.ring, 0.0), super::on_middle(&o.ring, 1.0));
                let same = is_double(*role) && square(o) && o.z == b.z && other == size && (q - p).normalized().cross(out).abs() < 1e-3;
                let turned = p.dist(to) > q.dist(to);
                let (begins, ends) = if turned { (q, p) } else { (p, q) };
                let in_line = begins.dist(to) < SPLICE && (begins - to).cross(out).abs() < STANDS_PAST;
                (same && in_line && (ends - to).dot(out) > SPLICE).then_some(turned)
            };
            let next = if is_double(*role) && square(b) && !is_over(below, (to, out)) {
                self.boards.iter().enumerate().filter(|(n, _)| *n != k).find_map(|(n, o)| goes_on(o).map(|turned| (n, turned)))
            } else {
                None
            };
            let Some((n, turned)) = next else {
                k += 1;
                continue;
            };
            let far = &self.boards[n].1.ring;
            let (right, left) = if turned { (far[3], far[0]) } else { (far[1], far[2]) };
            let ring = vec![b.ring[0], right, left, b.ring[3]];
            self.boards[k].0 = MemberRole::Trimmer;
            self.boards[k].1.ring = ring;
            self.boards.remove(n);
            k = 0;
        }
    }

    /// Names the rooms in whose floor double boards end at nothing: neither at another board that holds them nor over a wall
    /// or a beam. That is so at a corner of a hole or of a room that points into the floor.
    fn corners(&mut self, below: &[(Vec<Vec2>, bool)]) {
        let double = is_double;
        let near = 1.6 * self.boards.iter().filter(|b| double(b.0)).map(|b| b.2.width).fold(0.0, f64::max);
        // Every end of them with the way out of it, and the board it is of.
        let mut ends: Vec<(Vec2, Vec2, usize)> = Vec::new();
        for (k, (_, b, _)) in self.boards.iter().enumerate().filter(|(_, b)| double(b.0)) {
            let (from, to) = (super::on_middle(&b.ring, 0.0), super::on_middle(&b.ring, 1.0));
            let out = (to - from).normalized();
            ends.extend([(from, -out, k), (to, out, k)]);
        }
        // The boards each of them ends at.
        let beside = |(end, out, k): &(Vec2, Vec2, usize)| {
            let own = self.boards[*k].1.z;
            let meets = |(n, (role, o, _)): (usize, &(MemberRole, Board, LumberSize))| {
                let across = o.along.cross(*out).abs();
                let there = *role != MemberRole::Blocking && o.z.0 < own.1 && o.z.1 > own.0 && across > ALONGSIDE;
                (there && cadcraft_geom::point_in_polygon(&o.ring, *end + *out * (2e-3 / across))).then_some(n)
            };
            self.boards.iter().enumerate().filter_map(meets).collect::<Vec<usize>>()
        };
        let mut rests: Vec<bool> = ends.iter().map(|(end, out, _)| is_over(below, (*end, *out))).collect();
        let at: Vec<Vec<usize>> = ends.iter().zip(&rests).map(|(e, rests)| if *rests { Vec::new() } else { beside(e) }).collect();
        loop {
            let found: Vec<usize> = (0..ends.len())
                .filter(|n| {
                    let (end, out, _) = ends[*n];
                    // The two boards of a double one hold each other, and one that ends near the end of another is held only when
                    // that one is.
                    let twin = |m: usize| rests[m] && ends[m].0.dist(end) < near && ends[m].1.dot(out) > 0.9;
                    let holds = |o: &usize| {
                        !double(self.boards[*o].0)
                            || (0..ends.len()).filter(|m| ends[*m].2 == *o && ends[*m].0.dist(end) < 2.0 * near).all(|m| rests[m])
                    };
                    !rests[*n] && (at[*n].iter().any(holds) || (0..ends.len()).any(twin))
                })
                .collect();
            if found.is_empty() {
                break;
            }
            found.into_iter().for_each(|n| rests[n] = true);
        }
        let middle = |k: usize| crate::poly::centre(&self.boards[k].1.ring);
        let left = ends.iter().zip(&rests).filter(|(_, rests)| !**rests);
        let mut found: Vec<ArchId> = left.filter_map(|(e, _)| self.nearest(middle(e.2))).collect();
        found.sort();
        found.dedup();
        for id in found {
            let text = format!("The double joists round {} meet at a corner with nothing under it. A post is needed.", room_label(id));
            self.note(None, Some(id), text);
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
        for s in o.sides.iter().filter(|s| s.beside && s.wall.is_none() && !s.held && s.a.dist(s.b) > PAST_THE_WALL) {
            let beyond = s.a.mid(s.b) - (s.b - s.a).normalized().perp() * PAST_THE_WALL;
            let whose = i.garages.iter().find(|g| g.holds(beyond)).and_then(|g| g.room).map_or_else(|| "the garage".to_string(), room_label);
            self.note(None, None, format!("No wall stands between the floor of {} and {whose}. A beam is needed there.", i.name));
        }
        // An edge without a wall on it: how far it is past what is under the floor.
        let open = |s: &&Side| s.wall.is_none() && !s.held && s.reach.is_some_and(|d| d > PAST_THE_WALL);
        let past = o.sides.iter().filter(open).filter(|s| (s.b - s.a).normalized().dot(way).abs() < 0.7).filter_map(|s| s.reach).reduce(f64::max);
        if let Some((room, past)) = o.room.filter(|_| !o.bare).zip(past) {
            let text = format!("The floor of {} ends {past:.2} m past what is under it. A beam is needed.", room_label(room));
            self.note(None, Some(room), text);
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
        self.nearest_of(p, |_| true)
    }

    fn nearest_of(&self, p: Vec2, among: impl Fn(ArchId) -> bool) -> Option<ArchId> {
        let off = |r: &RoomOver| {
            if cadcraft_geom::point_in_polygon(&r.ring, p) {
                return 0.0;
            }
            sides(&r.ring).map(|(a, b)| crate::poly::point_segment_dist(p, a, b)).fold(f64::INFINITY, f64::min)
        };
        let near = self.i.rooms.iter().filter(|r| among(r.id)).map(|r| (off(r), crate::poly::ring_area(&r.ring), r.id)).filter(|x| x.0.is_finite());
        near.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2))).map(|x| x.2)
    }
}
