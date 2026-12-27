//! The framing of walls, floors and roofs, worked out from the model: studs with plates, headers,
//! sills and cripples; joists with their rims; rafters with ridges, hips and valleys.
//!
//! [`HouseFrame`] holds all of it for a house; everything that draws or counts the frame reads it from there. It
//! shows how such a house is put together: a drawing aid, with nothing in it worked out from a load.

use std::collections::BTreeMap;
use std::sync::Arc;

use cadcraft_doc::arch::{ArchId, ArchModel, FrameLayout, FrameSettings, LumberSize, LumberStandard, Opening, Roof, Room, Side, Wall, WallFraming};
use cadcraft_geom::Vec2;

use crate::roof::{Footprint, level_footprint};

mod floor;
mod meet;
mod member;
mod opening;
mod roof;
mod wall;
#[cfg(test)]
mod wall_tests;

pub use member::{Around, Framed, Host, Member, MemberKey, MemberRole, Members, Note, Place, of_mesh};

/// Most members of one kind in one object.
const MOST: usize = 2000;

/// The settings in use, when the house has a frame.
pub fn settings(model: &ArchModel) -> Option<&FrameSettings> {
    model.frame.as_ref().filter(|f| f.enabled && f.check().is_ok())
}

/// Whether some part of the house shows its framing in place of its finish.
pub fn is_shown(model: &ArchModel) -> bool {
    settings(model).is_some_and(|f| f.whole || !f.areas.is_empty())
}

/// What `w` has of its own, when it can be used.
fn own(w: &Wall) -> Option<&WallFraming> {
    w.framing.as_deref().filter(|f| f.check().is_ok())
}

/// The stud `w` gets with the settings `f`, when a real one fits in it.
fn stud_of(f: &FrameSettings, layout: &FrameLayout, w: &Wall) -> Option<LumberSize> {
    let usual = if w.exterior { &layout.exterior_stud } else { &layout.interior_stud };
    let asked = own(w).and_then(|own| own.stud.as_ref()).unwrap_or(usual);
    meet::stud_size(w, asked, f.standard)
}

/// Why `w` has no studs, in one word; `None` when it has.
pub fn unframed(model: &ArchModel, w: &Wall) -> Option<&'static str> {
    let thin = || {
        let usual = FrameSettings::default();
        let f = model.frame.as_ref().unwrap_or(&usual);
        stud_of(f, &f.layout(), w).is_none().then_some("thin")
    };
    not_built_of_studs(model, w).or_else(thin)
}

/// The same for a wall that has none whatever their size.
fn not_built_of_studs(model: &ArchModel, w: &Wall) -> Option<&'static str> {
    [
        (w.divider, "divider"),
        (w.retaining, "retaining"),
        (w.is_glass(), "glass"),
        (w.cast.is_some(), "cast"),
        (model.is_concrete_wall(w), "concrete"),
        (w.is_curved(), "curved"),
    ]
    .into_iter()
    .find_map(|(is, why)| is.then_some(why))
}

/// Whether `w` shows its framing in place of its finish.
pub fn wall_shows(model: &ArchModel, w: &Wall) -> bool {
    settings(model).is_some_and(|f| f.walls && f.shows(w.base_level, w.start.lerp(w.end, 0.5))) && unframed(model, w).is_none()
}

/// Whether the floor of `room` is framed. A deck has a frame of its own and a slab on the ground none.
fn floor_framed(model: &ArchModel, room: &Room) -> bool {
    use cadcraft_doc::arch::{FoundationKind, RoomType};
    let slab = || model.foundations.iter().any(|f| f.kind == FoundationKind::Slab && f.level == room.level);
    room.room_type.has_floor() && room.room_type != RoomType::Deck && !slab()
}

/// Whether the floor of `room` shows its framing in place of its finish.
pub fn floor_shows(model: &ArchModel, room: &Room) -> bool {
    settings(model).is_some_and(|f| f.floors && f.shows(room.level, crate::poly::centre(&room.polygon))) && floor_framed(model, room)
}

/// Which planes of `roof` show their framing in place of their finish, by index.
pub fn planes_shown(model: &ArchModel, roof: &Roof) -> Vec<usize> {
    let Some(f) = settings(model).filter(|f| f.roofs) else { return Vec::new() };
    let shown = |p: &cadcraft_doc::arch::RoofPlane| roof::is_framed(p) && f.shows(roof.level, crate::poly::centre(&p.ring));
    roof.planes.iter().enumerate().filter(|(_, p)| shown(p)).map(|(i, _)| i).collect()
}

/// The sizes, the distances and the material the whole frame is laid out with.
#[derive(Clone, Debug, Default, PartialEq)]
struct Timber {
    layout: FrameLayout,
    standard: LumberStandard,
    material: Option<String>,
}

/// The members of one object, as they come out of its layout.
#[derive(Clone, Debug, Default)]
struct Made {
    members: Members,
    /// For each member of a roof the planes it is in or along; empty elsewhere.
    planes: Vec<Vec<usize>>,
    notes: Vec<Note>,
}

/// The members of one object, with what they were laid out from.
#[derive(Clone, Debug)]
struct Part<I> {
    input: I,
    made: Made,
}

/// The parts for `items`: one of `prev` with the same input is moved over, any other is laid out. Of several objects
/// with one id the first counts.
fn parts<I: PartialEq>(
    mut prev: BTreeMap<ArchId, Part<I>>,
    items: impl Iterator<Item = (ArchId, I)>,
    lay: impl Fn(ArchId, &I) -> Made,
) -> BTreeMap<ArchId, Part<I>> {
    let mut out = BTreeMap::new();
    for (id, input) in items {
        out.entry(id).or_insert_with(|| match prev.remove(&id) {
            Some(p) if p.input == input => p,
            _ => {
                let made = lay(id, &input);
                Part { input, made }
            }
        });
    }
    out
}

/// The frame of the whole house. Nothing when the house has none.
#[derive(Clone, Debug, Default)]
pub struct HouseFrame {
    timber: Timber,
    walls: BTreeMap<ArchId, Part<wall::WallIn>>,
    /// By room.
    floors: BTreeMap<ArchId, Part<floor::FloorIn>>,
    roofs: BTreeMap<ArchId, Part<roof::RoofIn>>,
    /// Per level its walls and the outer footprint they make, for the walls' tops under a roof.
    footprints: Footprints,
}

type Footprints = BTreeMap<u32, (Vec<Wall>, Option<Arc<Footprint>>)>;

impl HouseFrame {
    /// The frame of `model`, moving over from `prev` every part whose inputs are the same.
    pub fn make(model: &ArchModel, prev: Option<HouseFrame>) -> HouseFrame {
        let Some(f) = settings(model) else { return HouseFrame::default() };
        let timber = Timber { layout: f.layout(), standard: f.standard, material: f.material.clone() };
        let prev = prev.filter(|p| p.timber == timber).unwrap_or_default();
        let (walls, footprints) = wall_inputs(model, (f, &timber.layout), prev.footprints);
        let rooms = model.rooms.iter().filter(|r| floor_framed(model, r)).map(|r| (r.id, floor::FloorIn::new(model, r)));
        let cuts = crate::dormer::standing_in(model);
        let holes = |id: ArchId| cuts.iter().filter(|b| b.roof == id).map(|b| (b.plane, b.hole.clone())).collect();
        let roofs = model.roofs.iter().map(|r| (r.id, roof::RoofIn { roof: r.clone(), holes: holes(r.id), ..Default::default() }));
        HouseFrame {
            walls: parts(prev.walls, walls.into_iter(), |_, i| {
                let (members, notes) = wall::lay(i, &timber);
                Made { members: members.into_iter().collect(), notes, ..Default::default() }
            }),
            floors: parts(prev.floors, rooms, |id, i| Made { members: floor::lay(id, i, &timber).into_iter().collect(), ..Default::default() }),
            roofs: parts(prev.roofs, roofs, |id, i| {
                let (members, planes) = roof::lay(id, i, &timber);
                Made { members: members.into_iter().collect(), planes, ..Default::default() }
            }),
            footprints,
            timber,
        }
    }

    /// The members of the wall `id`, when it has a frame.
    pub fn wall(&self, id: ArchId) -> Option<&Members> {
        self.walls.get(&id).map(|p| &p.made.members)
    }

    /// The members under the floor of the room `id`.
    pub fn floor(&self, id: ArchId) -> Option<&Members> {
        self.floors.get(&id).map(|p| &p.made.members)
    }

    /// The members of the roof `id`.
    pub fn roof(&self, id: ArchId) -> Option<&Members> {
        self.roofs.get(&id).map(|p| &p.made.members)
    }

    /// The members of the roof `id` in or along its `planes`.
    pub fn roof_in(&self, id: ArchId, planes: &[usize]) -> Members {
        let Some(part) = self.roofs.get(&id) else { return Members::default() };
        let within = |on: &Vec<usize>| on.iter().any(|k| planes.contains(k));
        if part.made.planes.iter().all(within) {
            return part.made.members.clone();
        }
        part.made.members.iter().zip(&part.made.planes).filter(|(_, on)| within(on)).map(|(m, _)| m.clone()).collect()
    }

    /// Every member: the walls', the floors', then the roofs'.
    pub fn members(&self) -> impl Iterator<Item = &Member> {
        let walls = self.walls.values().flat_map(|p| p.made.members.iter());
        let floors = self.floors.values().flat_map(|p| p.made.members.iter());
        walls.chain(floors).chain(self.roofs.values().flat_map(|p| p.made.members.iter()))
    }

    /// What there is to say about the frames of the walls.
    pub fn notes(&self) -> impl Iterator<Item = &Note> {
        self.walls.values().flat_map(|p| &p.made.notes)
    }

    /// The size of the studs of the wall `id`, when it has a frame.
    pub fn stud(&self, id: ArchId) -> Option<&LumberSize> {
        self.walls.get(&id).map(|p| &p.input.stud)
    }
}

/// The top `line` of `w`, whose foot is at `base`, cut at the foot of the walls that stand on it: a roof beside them can
/// be higher than that.
fn under_the_next_level(model: &ArchModel, w: &Wall, base: f64, line: Vec<Vec2>) -> Vec<Vec2> {
    let ends = |v: fn(&Vec2) -> f64| line.iter().map(v).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    let (across, high) = (ends(|p| p.x), ends(|p| p.y));
    let dir = (w.end - w.start).normalized();
    let on_it = model.walls.iter().filter(|o| o.base_level != w.base_level && !o.divider && !o.is_curved()).filter_map(|o| {
        let (foot, _) = crate::wall_top::wall_span(model, o)?;
        let (a, b) = (o.start - w.start, o.end - w.start);
        let beside = [a, b].iter().all(|p| dir.cross(*p).abs() < (w.thickness + o.thickness) / 2.0);
        let (u, v) = (a.dot(dir).min(b.dot(dir)), a.dot(dir).max(b.dot(dir)));
        let (foot, u) = (foot - base, (u.max(across.0), v.min(across.1)));
        (beside && u.1 - u.0 > 0.01 && foot > 0.3 && foot < high.1 - 1e-6).then_some((u, foot))
    });
    let caps: Vec<((f64, f64), f64)> = on_it.collect();
    if caps.is_empty() {
        return line;
    }
    let mut at: Vec<f64> = caps.iter().flat_map(|((a, b), _)| [*a, *b]).chain([across.0, across.1]).collect();
    at.sort_by(f64::total_cmp);
    let mut out = Vec::new();
    for w in at.windows(2).filter(|w| w[1] - w[0] > 1e-6) {
        let mid = (w[0] + w[1]) / 2.0;
        let cap = caps.iter().filter(|((a, b), _)| *a <= mid && mid <= *b).map(|(_, z)| *z).fold(high.1 + 1.0, f64::min);
        let under = crate::boards::Patch::new(w[0], w[1], high.0 - 1.0, cap);
        out.extend(crate::boards::between_lines(under, &[], &line).iter().flat_map(|s| [Vec2::new(s.u.0, s.top.0), Vec2::new(s.u.1, s.top.1)]));
    }
    out
}

/// What the frame of every framed wall is laid out from, with the footprints that took; those in `old` are used
/// again for a level whose walls are the same.
fn wall_inputs(model: &ArchModel, (f, layout): (&FrameSettings, &FrameLayout), mut old: Footprints) -> (Vec<(ArchId, wall::WallIn)>, Footprints) {
    let mut openings: BTreeMap<ArchId, Vec<&Opening>> = BTreeMap::new();
    model.openings.iter().for_each(|o| openings.entry(o.host).or_default().push(o));
    let mut footprints = Footprints::new();
    let mut footprint = |level: u32| {
        let entry = footprints.entry(level).or_insert_with(|| {
            // A wall of another level can reach up into this one.
            let walls: Vec<Wall> = model.walls.iter().filter(|w| w.base_level == level || w.top_level.is_some()).cloned().collect();
            match old.remove(&level) {
                Some((before, footprint)) if before == walls => (walls, footprint),
                _ => (walls, level_footprint(model, level).map(Arc::new)),
            }
        });
        entry.1.clone()
    };
    let mut strips = Vec::with_capacity(model.walls.len());
    let mut framed = Vec::with_capacity(model.walls.len());
    for w in &model.walls {
        let stud = if not_built_of_studs(model, w).is_some() { None } else { stud_of(f, layout, w) };
        let outer = match (&stud, w.exterior) {
            (Some(_), true) => crate::outer_side::side_of(model, footprint(w.base_level).as_deref(), w),
            (Some(_), false) => meet::fixed_side(w),
            _ => Side::Right,
        };
        strips.extend(meet::strips_of(model, w, outer, stud.as_ref()));
        framed.extend(stud.map(|stud| (w, stud, outer)));
    }
    let mut meetings = meet::meetings(&strips);
    let straight = crate::roof_parts::straight(model);
    let mut out = Vec::with_capacity(framed.len());
    for (w, stud, outer) in framed {
        let Some((base, top)) = crate::wall_top::wall_span(model, w) else { continue };
        let Some((strip, runs)) = meetings.remove(&w.id) else { continue };
        // The part of glass over a lower wall has no studs.
        let glass = w.split.as_ref().filter(|_| w.upper_is_glass()).map(|s| base + s.height).filter(|z| *z < top);
        let roof_top = if model.roofs.is_empty() || glass.is_some() {
            None
        } else {
            crate::wall_top::roof_top_polyline_in(&straight, footprint(w.base_level).as_deref(), w, base, top)
        };
        let on = openings.get(&w.id).into_iter().flatten().map(|o| {
            let sill = o.sill + crate::floor::opening_offset(model, w, o);
            Opening { sill, ..(*o).clone() }
        });
        let mut input = wall::WallIn {
            wall: w.clone(),
            span: (base, glass.unwrap_or(top)),
            openings: on.collect(),
            stud,
            across: (strip.lo, strip.hi),
            outside_right: outer == Side::Right,
            runs,
            ..Default::default()
        };
        input.roof_top = roof_top.map(|line| under_the_next_level(model, w, base, line));
        out.push((w.id, input));
    }
    (out, footprints)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boards::Board;
    use crate::panelling::extent;
    use cadcraft_doc::arch::{Dormer, DormerKind, FrameArea, LumberSize, LumberStandard, OpeningKind, RoomType};

    fn house() -> ArchModel {
        let mut m = ArchModel::default();
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            m.push_wall(Wall::new(c[i], c[(i + 1) % 4], 0.2));
        }
        let polygon = [(0.1, 0.1), (7.9, 0.1), (7.9, 5.9), (0.1, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { polygon, room_type: RoomType::Living, ..Default::default() });
        m.frame = Some(FrameSettings { enabled: true, whole: true, ..Default::default() });
        m
    }

    fn boards(members: &[Member]) -> Vec<Board> {
        members.iter().map(|m| m.board.clone()).collect()
    }

    fn frame_of(m: &ArchModel, i: usize) -> Vec<Board> {
        boards(HouseFrame::make(m, None).wall(m.walls[i].id).expect("framed"))
    }

    /// What the frame of the wall `i` is laid out from.
    fn input(m: &ArchModel, i: usize) -> wall::WallIn {
        let f = settings(m).expect("on");
        let (all, _) = wall_inputs(m, (f, &f.layout()), Footprints::new());
        all.into_iter().find(|(id, _)| *id == m.walls[i].id).expect("framed").1
    }

    /// How far the frame of the wall `i` runs on past its two ends.
    fn wall_ends(m: &ArchModel, i: usize) -> [f64; 2] {
        let runs = input(m, i).runs;
        [-runs.from, runs.to - m.walls[i].start.dist(m.walls[i].end)]
    }

    fn count(b: &[Board], part: &str) -> usize {
        b.iter().filter(|b| b.part == part).count()
    }

    fn volume(b: &Board) -> f64 {
        crate::join::polygon_area(&b.ring) * (b.z.1 - b.z.0)
    }

    #[test]
    fn a_plain_wall_has_plates_studs_on_centre_and_posts_at_its_corners() {
        let m = house();
        let b = frame_of(&m, 0);
        // Wall 0 runs through both corners, up to the outer side of the studs of the others: 13 mm for the finish
        // inside, then 140 mm of stud. Another one stops at their inner side.
        let near = |a: [f64; 2], b: [f64; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9);
        assert!(near(wall_ends(&m, 0), [0.053, 0.053]), "{:?}", wall_ends(&m, 0));
        assert!(near(wall_ends(&m, 2), [-0.087, 0.053]), "{:?}", wall_ends(&m, 2));
        assert_eq!((count(&b, "plate"), count(&b, "corner")), (3, 4));
        assert_eq!(count(&b, "stud"), 19, "8.106 long at 0.4064");
        let xs: Vec<f64> = b.iter().filter(|b| b.part == "stud").map(|b| b.ring[0].x).collect();
        assert!(xs.windows(2).all(|w| (w[1] - w[0] - 0.4064).abs() < 1e-9));
        assert!(b.iter().all(|b| b.z.0 >= -1e-9 && b.z.1 <= 2.4 + 1e-9 && volume(b) > 0.0));
        let stud = b.iter().find(|b| b.part == "stud").expect("a stud");
        assert!((stud.z.0 - 0.038).abs() < 1e-9 && (stud.z.1 - (2.4 - 0.076)).abs() < 1e-9);
    }

    #[test]
    fn openings_get_headers_trimmers_sills_and_cripples_and_no_two_pieces_overlap() {
        let mut m = house();
        let w = m.walls[0].id;
        m.push_opening(Opening { host: w, offset: 2.0, width: 0.9, height: 2.05, ..Default::default() });
        m.push_opening(Opening { host: w, offset: 5.0, width: 1.6, height: 1.1, sill: 0.9, kind: OpeningKind::Window, ..Default::default() });
        let b = frame_of(&m, 0);
        assert_eq!((count(&b, "header"), count(&b, "trimmer"), count(&b, "sill")), (4, 4, 1), "two boards in each header");
        assert_eq!(count(&b, "king"), 4);
        assert_eq!(count(&b, "plate"), 4, "the foot plate is open at the door");
        assert!(count(&b, "cripple") >= 6);
        let span = |b: &Board| (b.ring[0].x, b.ring[1].x);
        // The boards of a header stand side by side.
        let beside = |a: &Board, b: &Board| a.ring[2].y <= b.ring[0].y + 1e-6 || b.ring[2].y <= a.ring[0].y + 1e-6;
        for (i, a) in b.iter().enumerate() {
            for c in &b[i + 1..] {
                let (p, q) = (span(a), span(c));
                let apart = p.1 <= q.0 + 1e-6 || q.1 <= p.0 + 1e-6 || a.z.1 <= c.z.0 + 1e-6 || c.z.1 <= a.z.0 + 1e-6 || beside(a, c);
                assert!(apart, "{} {:?} {:?} / {} {:?} {:?}", a.part, p, a.z, c.part, q, c.z);
            }
        }
        // Nothing stands in the door or the window.
        let inside = |b: &Board, u: f64, z: f64| span(b).0 < u && span(b).1 > u && b.z.0 < z && b.z.1 > z;
        assert!(!b.iter().any(|b| inside(b, 2.0, 1.0) || inside(b, 5.0, 1.5) || inside(b, 1.6, 0.02)));
    }

    #[test]
    fn a_gable_wall_follows_the_roof() {
        let m = house();
        let roof_top = Some(vec![Vec2::new(-0.1, 2.4), Vec2::new(3.0, 4.0), Vec2::new(6.1, 2.4)]);
        let b = boards(&wall::lay(&wall::WallIn { roof_top, ..input(&m, 1) }, &Timber::default()).0);
        let top = |b: &Board| {
            let dir = Vec2::new(0.0, 1.0);
            b.tilt.map_or(b.z.1, |[_, t]| b.ring.iter().map(|p| t[0] * p.x + t[1] * p.dot(dir) + t[2]).fold(f64::NEG_INFINITY, f64::max))
        };
        let highest = b.iter().filter(|b| b.part == "stud").map(top).fold(0.0, f64::max);
        assert!(highest > 3.7 && highest < 4.0, "{highest}");
        assert_eq!(count(&b, "plate"), 5, "two plates up each slope and one at the foot");
        assert!(b.iter().map(top).fold(0.0, f64::max) < 4.0 + 1e-6);
    }

    #[test]
    fn joists_span_the_short_way_between_the_rims() {
        let m = house();
        let b = boards(HouseFrame::make(&m, None).floor(m.rooms[0].id).expect("framed"));
        assert_eq!((count(&b, "rim"), count(&b, "joist")), (4, 19));
        for j in b.iter().filter(|b| b.part == "joist") {
            let (lo, hi) = crate::panelling::extent(&j.ring, Vec2::Y);
            assert!((lo - 0.138).abs() < 1e-6 && (hi - 5.862).abs() < 1e-6 && (j.z.1).abs() < 1e-9 && (j.z.0 + 0.24).abs() < 1e-9);
        }
    }

    #[test]
    fn only_what_the_area_holds_shows_its_framing() {
        let mut m = house();
        let ring = [(-1.0, -1.0), (9.0, -1.0), (9.0, 1.0), (-1.0, 1.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.frame = Some(FrameSettings { enabled: true, areas: vec![FrameArea { ring, ..Default::default() }], ..Default::default() });
        assert!(wall_shows(&m, &m.walls[0]) && !wall_shows(&m, &m.walls[1]) && !floor_shows(&m, &m.rooms[0]));
        m.frame = Some(FrameSettings { enabled: true, whole: true, walls: false, ..Default::default() });
        assert!(!wall_shows(&m, &m.walls[0]) && floor_shows(&m, &m.rooms[0]));
        m.frame = Some(FrameSettings::default());
        assert!(settings(&m).is_none());
    }

    #[test]
    fn walls_that_are_not_built_of_timber_have_no_studs_and_say_why() {
        let mut m = house();
        let concrete = crate::foundation::concrete_wall_type();
        m.walls[0].wall_type = concrete.name.clone();
        m.walls[1].cast = Some(Default::default());
        m.walls[2].wall_type = "Glass".into();
        assert_eq!(unframed(&m, &m.walls[0]), Some("concrete"), "known by its name in a drawing without the type");
        m.types.push(concrete);
        let why: Vec<Option<&str>> = m.walls.iter().map(|w| unframed(&m, w)).collect();
        assert_eq!(why, [Some("concrete"), Some("cast"), Some("glass"), None]);
        assert!(m.walls.iter().all(|w| wall_shows(&m, w) == unframed(&m, w).is_none()));
        // A stud wall behind a thin concrete face keeps its studs.
        let layer = |name: &str, thickness: f64| cadcraft_doc::arch::WallLayer { name: name.into(), thickness, ..Default::default() };
        m.types.last_mut().expect("just added").layers = vec![layer("concrete", 0.05), layer("stud", 0.14)];
        assert_eq!(unframed(&m, &m.walls[0]), None);
    }

    #[test]
    fn a_door_at_the_very_end_of_a_wall_stays_open() {
        let mut m = house();
        m.walls.iter_mut().for_each(|w| w.thickness = 0.3);
        let host = m.walls[2].id;
        for m in crate::drawn::every_way(&m).into_iter().chain([m.clone()]) {
            for gap in [0.15, 0.16, 0.2, 0.25, 0.3] {
                for at_end in [false, true] {
                    let mut m = m.clone();
                    let mid = gap + 0.45;
                    let offset = if at_end { 8.0 - mid } else { mid };
                    m.push_opening(Opening { host, offset, width: 0.9, height: 2.05, ..Default::default() });
                    let b = frame_of(&m, 2);
                    let start = m.walls[2].start;
                    let u = |p: &Vec2| (*p - start).dot((m.walls[2].end - start).normalized());
                    let on = |b: &Board| b.ring.iter().map(u).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), s| (a.min(s), c.max(s)));
                    for z in [0.02, 1.0, 1.9] {
                        assert!(!b.iter().any(|b| on(b).0 < offset && on(b).1 > offset && b.z.0 < z && b.z.1 > z), "{gap} {at_end} at {z}");
                        let inner = |b: &&Board| on(b).1 > offset - 0.44 && on(b).0 < offset + 0.44 && b.z.0 < z && b.z.1 > z;
                        assert!(!b.iter().any(|b| inner(&b)), "{gap} {at_end} at {z}");
                    }
                    assert_eq!(count(&b, "header"), 2);
                    let ends = wall_ends(&m, 2);
                    assert!(b.iter().all(|b| on(b).0 >= -ends[0] - 1e-9 && on(b).1 <= 8.0 + ends[1] + 1e-9), "nothing runs past the wall");
                    let across = |b: &Board| b.ring.iter().map(|p| p.y).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), s| (a.min(s), c.max(s)));
                    for (i, a) in b.iter().enumerate() {
                        for c in &b[i + 1..] {
                            let (p, q, r, s) = (on(a), on(c), across(a), across(c));
                            let beside = r.1 <= s.0 + 1e-6 || s.1 <= r.0 + 1e-6;
                            let apart = p.1 <= q.0 + 1e-6 || q.1 <= p.0 + 1e-6 || a.z.1 <= c.z.0 + 1e-6 || c.z.1 <= a.z.0 + 1e-6;
                            assert!(apart || beside, "{a:?} {c:?}");
                        }
                    }
                }
            }
        }
    }

    /// A house with everything a frame has to go round: a door, a window, an inner wall, a roof with a skylight.
    fn full_house() -> ArchModel {
        let mut m = house();
        let w = m.walls[0].id;
        m.push_opening(Opening { host: w, offset: 2.0, width: 0.9, height: 2.05, ..Default::default() });
        m.push_opening(Opening { host: w, offset: 5.0, width: 1.6, height: 1.1, sill: 0.9, kind: OpeningKind::Window, ..Default::default() });
        m.push_wall(Wall { exterior: false, ..Wall::new(Vec2::new(4.0, 0.0), Vec2::new(4.0, 6.0), 0.12) });
        m.walls[1].roof_directive = cadcraft_doc::arch::RoofDirective::Gable;
        let roof = crate::roof::build_roof(&m, 0, &Default::default()).expect("a roof");
        m.push_roof(roof);
        m.push_dormer(Dormer { at: Vec2::new(4.0, 0.8), ..Dormer::of(DormerKind::Skylight) });
        let built = crate::dormer::resolve(&m);
        assert!(built[0].1.is_ok(), "{:?}", built[0].1.as_ref().err());
        m
    }

    #[test]
    fn every_member_has_a_key_of_its_own_that_stays_when_another_wall_moves() {
        let mut m = full_house();
        let ids = |f: &HouseFrame| f.members().map(|x| x.key.to_string()).collect::<Vec<_>>();
        let before = HouseFrame::make(&m, None);
        let all = ids(&before);
        let distinct: std::collections::BTreeSet<&String> = all.iter().collect();
        assert_eq!(distinct.len(), all.len());
        for want in ["w0/plate@4.000#1", "w0/trimmer@o0.left", "w0/header@o1.over", "w0/sill@o1.under"] {
            assert!(all.iter().any(|id| id == want), "{want} in {all:?}");
        }
        for part in ["/roof-header@", "/roof-trimmer@", "/ridge@", "/rafter@", "/joist@", "/rim@", "/corner@", "/cripple@"] {
            assert!(all.iter().any(|id| id.contains(part)), "{part} in {all:?}");
        }
        m.walls[4].start.x += 0.5;
        m.walls[4].end.x += 0.5;
        let after = HouseFrame::make(&m, None);
        // The wall it does not touch stays as it is, the one it runs into has other studs for it only.
        assert_eq!(before.wall(ArchId(1)), after.wall(ArchId(1)));
        let round = |f: &HouseFrame| {
            let on = f.wall(ArchId(0)).expect("framed").iter().filter(|x| matches!(x.key.place, Place::Opening(..)));
            on.map(|x| x.key.to_string()).collect::<Vec<_>>()
        };
        assert!(round(&before) == round(&after) && before.wall(ArchId(0)) != after.wall(ArchId(0)));
    }

    /// What a member is called and what it measures are one: its section is its size, and its length is right.
    #[test]
    fn the_section_of_every_member_is_its_size() {
        let mut m = full_house();
        for standard in [LumberStandard::NorthAmerican, LumberStandard::Metric] {
            m.frame = Some(FrameSettings { enabled: true, standard, ..Default::default() });
            let frame = HouseFrame::make(&m, None);
            for x in frame.members() {
                let b = &x.board;
                let ends = |d: Vec2| extent(&b.ring, d);
                let span = |d: Vec2| ends(d).1 - ends(d).0;
                let (across, upright) = if b.along == Vec2::ZERO {
                    // An upright's section lies in plan, square to its wall.
                    let d = (b.ring[1] - b.ring[0]).normalized();
                    (span(d), span(d.perp()))
                } else {
                    // Square to the slope it lies in.
                    let slope = b.tilt.map_or(0.0, |[_, top]| top[0].hypot(top[1]));
                    (span(b.along.perp()), (b.z.1 - b.z.0) / slope.hypot(1.0))
                };
                let mut measured = [across, upright];
                let mut size = [x.size.width, x.size.depth];
                measured.sort_by(f64::total_cmp);
                size.sort_by(f64::total_cmp);
                assert!(measured.iter().zip(size).all(|(a, b)| (a - b).abs() < 1e-6), "{}: {measured:?} {size:?}", x.key);
                assert!(x.length > 0.0 && x.length.is_finite(), "{}", x.key);
            }
        }
        let thickness = |standard| {
            m.frame = Some(FrameSettings { enabled: true, standard, ..Default::default() });
            HouseFrame::make(&m, None).wall(ArchId(0)).expect("framed")[0].size.width
        };
        let [ours, theirs] = [LumberStandard::NorthAmerican, LumberStandard::Metric].map(thickness);
        assert!(theirs > ours);
    }

    #[test]
    fn only_what_changed_is_laid_out_again_and_the_result_is_that_of_a_new_frame() {
        let same = |a: &HouseFrame, b: &HouseFrame| a.members().eq(b.members());
        let shared = |a: Option<&Members>, b: Option<&Members>| a.zip(b).is_some_and(|(a, b)| std::ptr::eq(a.as_ptr(), b.as_ptr()));
        let mut m = full_house();
        let mut frame = HouseFrame::make(&m, None);
        let step = |m: &ArchModel, frame: &mut HouseFrame| {
            let before = std::mem::replace(frame, HouseFrame::default());
            let kept = before.clone();
            *frame = HouseFrame::make(m, Some(before));
            assert!(same(frame, &HouseFrame::make(m, None)));
            kept
        };
        let before = step(&m, &mut frame);
        assert!(m.walls.iter().all(|w| shared(before.wall(w.id), frame.wall(w.id))));
        m.openings[0].width = 1.2;
        let before = step(&m, &mut frame);
        let moved: Vec<bool> = m.walls.iter().map(|w| !shared(before.wall(w.id), frame.wall(w.id))).collect();
        assert_eq!(moved, [true, false, false, false, false]);
        assert!(shared(before.roof(ArchId(0)), frame.roof(ArchId(0))) && shared(before.floor(ArchId(0)), frame.floor(ArchId(0))));
        // A roof, a floor and a setting.
        m.dormers.clear();
        let before = step(&m, &mut frame);
        assert!(!shared(before.roof(ArchId(0)), frame.roof(ArchId(0))));
        m.rooms[0].polygon[1].x -= 1.0;
        m.rooms[0].polygon[2].x -= 1.0;
        let before = step(&m, &mut frame);
        assert!(!shared(before.floor(ArchId(0)), frame.floor(ArchId(0))) && shared(before.wall(ArchId(0)), frame.wall(ArchId(0))));
        m.frame = Some(FrameSettings { enabled: true, joist: LumberSize::named("2x8"), ..Default::default() });
        step(&m, &mut frame);
        m.walls.remove(1);
        step(&m, &mut frame);
        m.frame = None;
        step(&m, &mut frame);
        assert_eq!(frame.members().count(), 0);
    }

    #[test]
    fn a_house_has_its_whole_frame_whatever_part_of_it_shows() {
        let mut m = full_house();
        let all = HouseFrame::make(&m, None).members().count();
        m.frame = Some(FrameSettings { enabled: true, ..Default::default() });
        assert!(!is_shown(&m) && !wall_shows(&m, &m.walls[0]) && planes_shown(&m, &m.roofs[0]).is_empty());
        assert_eq!(HouseFrame::make(&m, None).members().count(), all);
        m.frame = Some(FrameSettings { whole: true, ..Default::default() });
        assert!(!is_shown(&m), "switched off");
        assert_eq!(HouseFrame::make(&m, None).members().count(), 0);
        // One slope of the roof: its own rafters, and the ridge it shares.
        m.frame = Some(FrameSettings { enabled: true, ..Default::default() });
        let frame = HouseFrame::make(&m, None);
        let (whole, part) = (frame.roof(ArchId(0)).expect("framed"), frame.roof_in(ArchId(0), &[0]));
        let has = |f: &[Member], role| f.iter().filter(|x| x.key.role == role).count();
        assert!(has(&part, MemberRole::Ridge) == 1 && has(&part, MemberRole::Rafter) > 0);
        assert!(has(&part, MemberRole::Rafter) < has(whole, MemberRole::Rafter));
        let planes: Vec<usize> = (0..m.roofs[0].planes.len()).collect();
        assert_eq!(&frame.roof_in(ArchId(0), &planes), whole);
        assert!(frame.roof_in(ArchId(0), &[]).is_empty() && frame.roof_in(ArchId(9), &planes).is_empty());
    }
}
