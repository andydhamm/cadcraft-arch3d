//! The framing of walls, floors and roofs, worked out from the model: studs with plates, headers,
//! sills and cripples; joists with their rims; rafters with ridges, hips and valleys.
//!
//! [`HouseFrame`] holds all of it for a house; everything that draws or counts the frame reads it from there. It
//! shows how such a house is put together: a drawing aid, with nothing in it worked out from a load.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use cadcraft_doc::arch::{
    ArchId, ArchModel, Beam, FrameLayout, FrameSettings, Level, LumberSize, LumberStandard, MemberEdit, Opening, Roof, Room, Side, TrussKind, Wall,
    WallFraming,
};
use cadcraft_geom::Vec2;

use crate::garage::GarageDoors;
use crate::roof::{Footprint, outer_footprints, under_one_roof};

mod ceiling;
pub mod count;
mod edits;
#[cfg(test)]
mod fit_tests;
mod floor;
mod gaps;
mod held;
mod meet;
mod member;
mod opening;
mod roof;
#[cfg(test)]
mod roof_tests;
mod slope_settings;
mod storeys;
mod truss;
mod truss_plan;
#[cfg(test)]
pub(crate) mod truss_tests;
mod wall;
#[cfg(test)]
mod wall_tests;

pub use count::{CountRow, count};
pub use edits::Sleeping;
pub use floor::{Concrete, ConcretePart, FloorNote, Joists};
pub use member::{
    Around, Edited, Fitted, Framed, Host, Member, MemberKey, MemberRole, Members, Note, Place, RoofNote, edit_place, of_mesh, part_of, part_word,
    place_of,
};
pub use slope_settings::{follow, point_in};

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
fn stud_of(model: &ArchModel, f: &FrameSettings, layout: &FrameLayout, w: &Wall) -> Option<LumberSize> {
    let w = &*model.framed_wall(w);
    let usual = if w.exterior { &layout.exterior_stud } else { &layout.interior_stud };
    let asked = own(w).and_then(|own| own.stud.as_ref()).unwrap_or(usual);
    // In a wall with layers they stand in its main one.
    match model.main_layer(w, Side::Right, false) {
        Some((lo, hi)) => asked.fitting(f.standard, hi - lo).map(|s| LumberSize { plies: 1, ..s }),
        None => meet::stud_size(w, asked, f.standard),
    }
}

/// The distance between the studs `w` gets.
fn spacing_of(layout: &FrameLayout, w: &Wall) -> f64 {
    own(w).and_then(|f| f.stud_spacing).unwrap_or(layout.stud_spacing)
}

/// Why `w` has no studs, in one word; `None` when it has.
pub fn unframed(model: &ArchModel, w: &Wall) -> Option<&'static str> {
    let thin = || {
        let usual = FrameSettings::default();
        let f = model.frame.as_ref().unwrap_or(&usual);
        stud_of(model, f, &f.layout(), w).is_none().then_some("thin")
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
    .or_else(|| on_another_wall(model, w))
}

/// Why the studs of the upper part of `w` can't go down through its lower one, a wall type of its own: that is of concrete,
/// or its main layer is not where they stand.
fn on_another_wall(model: &ArchModel, w: &Wall) -> Option<&'static str> {
    let parts = model.layered_parts(w);
    let [low, _] = parts.as_slice() else { return None };
    if model.is_concrete_wall(&Wall { wall_type: low.ty.name.clone(), ..Wall::default() }) {
        return Some("concrete");
    }
    let ((a, b), (p, q)) = (model.main_layer(w, Side::Right, true)?, model.main_layer(w, Side::Right, false)?);
    (p < a - 1e-6 || q > b + 1e-6).then_some("below")
}

/// Whether `w` is to show its framing in place of its finish; [`HouseFrame::shows`] says whether it has one to show.
pub fn wall_shows(model: &ArchModel, w: &Wall) -> bool {
    settings(model).is_some_and(|f| f.walls && f.shows(w.base_level, w.start.lerp(w.end, 0.5))) && unframed(model, w).is_none()
}

/// Whether the floors over and under `room` are shown without their finish: its ceiling is gone then, and its floor
/// where that has a frame.
pub fn room_open(model: &ArchModel, room: &Room) -> bool {
    let shown = |f: &FrameSettings| f.floors && f.shows(room.level, crate::poly::centre(&room.polygon));
    room.room_type != cadcraft_doc::arch::RoomType::Deck && settings(model).is_some_and(shown)
}

/// Whether the floor of `room` shows its framing in place of its finish. A deck has a frame of its own, and a floor on
/// the ground or in a garage none.
pub fn floor_shows(model: &ArchModel, room: &Room) -> bool {
    room_open(model, room) && floor::has_joists(room, &GarageDoors::of(model)) && floor::is_framed(model, room.level)
}

/// Whether the floor of `level` can have joists: a landing hangs between its walls, a slab and the floor of a basement
/// lie on the ground.
pub fn level_has_joists(model: &ArchModel, level: u32) -> bool {
    floor::is_framed(model, level)
}

/// Whether the wall `w` reaches up to the joists of the floor of `level` from a storey under it.
pub fn carries_floor(model: &ArchModel, w: &Wall, level: &Level) -> bool {
    crate::wall_top::wall_span(model, w).is_some_and(|span| storeys::carries(model, w, span, level))
}

/// The level of the floor `m` is a member of; `None` for one of a wall or a roof.
pub fn floor_level(model: &ArchModel, m: &Member) -> Option<u32> {
    match m.key.host.framed {
        Framed::Level => Some(m.key.host.id.0),
        Framed::Floor => model.room(m.key.host.id).map(|r| r.level),
        Framed::Wall | Framed::Ceiling | Framed::Roof | Framed::Dormer => None,
    }
}

/// Whether the floor of `level`, one without rooms, shows its frame round `at`.
pub fn level_shows(model: &ArchModel, level: u32, at: Vec2) -> bool {
    settings(model).is_some_and(|f| f.floors && f.shows(level, at))
}

/// A ceiling no lower than this under the rafters is fixed to them (m).
const ON_THE_RAFTERS: f64 = 0.15;

/// The sizes, the distances and the material the whole frame is laid out with.
#[derive(Clone, Debug, Default, PartialEq)]
struct Timber {
    layout: FrameLayout,
    standard: LumberStandard,
    material: Option<String>,
    /// Whether the size of the joists was asked for.
    joist_asked: bool,
}

/// One roof truss as a whole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Truss {
    /// What it is called: `r0/truss@4.680,3.500`, by the middle of its span. Its pieces name it ([`Member::truss`]).
    pub key: MemberKey,
    pub kind: TrussKind,
    /// Between the outer faces of the studs that carry it (m).
    pub span: f64,
    /// The rise of its top chords in 12.
    pub pitch: f64,
    /// The top of a top chord over the outer face of the studs, from the plate (m).
    pub heel: f64,
    /// Its highest place and the plate it stands on (absolute).
    pub peak: f64,
    pub foot: f64,
}

impl Truss {
    /// The truss `key` over `span` that rises `pitch` in 12, from `foot` and `heel` to `peak`.
    pub fn new((key, kind): (MemberKey, TrussKind), (span, pitch): (f64, f64), (heel, peak, foot): (f64, f64, f64)) -> Truss {
        Truss { key, kind, span, pitch, heel, peak, foot }
    }
}

/// The members of one object, as they come out of its layout.
#[derive(Clone, Debug, Default)]
struct Made {
    members: Members,
    /// For each member of a roof the planes it is in or along; empty elsewhere.
    planes: Vec<Vec<usize>>,
    notes: Vec<Note>,
    /// What stands round the openings of a wall.
    round: Vec<Fitted>,
    /// Why a wall that could have a frame has none.
    bare: Option<&'static str>,
    /// What there is to say about a roof or a ceiling.
    said: Vec<RoofNote>,
    /// The trusses of a roof.
    trusses: Vec<Truss>,
}

/// The members of one object, with what they were laid out from.
#[derive(Clone, Debug)]
struct Part<I> {
    input: I,
    made: Made,
}

/// The parts for `items`: one of `prev` with the same input stays, any other is laid out. Of several objects with one id
/// the first counts.
fn parts<I: PartialEq>(
    mut prev: BTreeMap<ArchId, Part<I>>,
    items: impl Iterator<Item = (ArchId, I)>,
    lay: impl Fn(ArchId, &I) -> Made,
) -> BTreeMap<ArchId, Part<I>> {
    let mut there: BTreeSet<ArchId> = BTreeSet::new();
    for (id, input) in items {
        if there.insert(id) && prev.get(&id).is_none_or(|p| p.input != input) {
            let made = lay(id, &input);
            prev.insert(id, Part { input, made });
        }
    }
    if prev.len() > there.len() {
        prev.retain(|id, _| there.contains(id));
    }
    prev
}

/// The frame of the whole house. Nothing when the house has none.
#[derive(Clone, Debug, Default)]
pub struct HouseFrame {
    timber: Timber,
    walls: BTreeMap<ArchId, Part<wall::WallIn>>,
    /// By the index of the level.
    floors: Floors,
    roofs: BTreeMap<ArchId, Part<roof::RoofIn>>,
    /// The roofs of the dormers that stand.
    dormers: BTreeMap<ArchId, Part<roof::dormer::DormerIn>>,
    /// By the first of the rooms under each.
    ceilings: ceiling::Ceilings,
    /// Per level its walls and the outer footprints they make.
    footprints: Footprints,
    /// The walls without studs that end under a floor, also those too short for any.
    cuts: BTreeMap<ArchId, Cut>,
    /// What there is to say about the openings in them.
    cut_notes: Vec<Note>,
    /// What there is to say about ceilings that are not framed.
    open_notes: Vec<RoofNote>,
    /// Changes by hand laid on the members of one object, by the part of the house and its id.
    edited: BTreeMap<(Framed, ArchId), edits::Overlay>,
}

/// The outer footprints of a level's buildings, for its walls: as the roof has them all as one, and for its floors each
/// by itself.
#[derive(Clone, Debug, Default)]
struct Prints {
    /// The outside walls they go round, and the curved ones.
    walls: Vec<Wall>,
    /// The outlines of its floors.
    floors: Arc<Vec<Footprint>>,
    joined: Option<Arc<Footprint>>,
    /// What its walls enclose, once somebody asks, with every wall that can be on the level.
    faces: Option<(Vec<Wall>, Arc<Vec<Vec<Vec2>>>)>,
}

/// Those of all levels.
#[derive(Clone, Debug, Default)]
struct Footprints {
    /// The levels they were made for.
    levels: Vec<Level>,
    made: BTreeMap<u32, Prints>,
}

/// Where a wall without studs ends in the frame because joists lie on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cut {
    /// The level whose floor that is.
    pub level: u32,
    /// Its top (absolute), and where that is not level all along the line of it: along the wall, and up from its foot.
    pub top: f64,
    pub line: Option<Vec<Vec2>>,
}

/// The members of one roof together with the planes each of them lies in, laid out or changed by hand.
enum RoofParts<'a> {
    Made { members: &'a Members, planes: &'a [Vec<usize>] },
    Edited { members: &'a Members, planes: Vec<Vec<usize>> },
}

impl<'a> RoofParts<'a> {
    fn members(&self) -> &'a Members {
        match self {
            RoofParts::Made { members, .. } | RoofParts::Edited { members, .. } => *members,
        }
    }

    fn planes(&self) -> &[Vec<usize>] {
        match self {
            RoofParts::Made { planes, .. } => planes,
            RoofParts::Edited { planes, .. } => planes.as_slice(),
        }
    }
}

impl HouseFrame {
    /// The frame of `model`, moving over from `prev` every part whose inputs are the same.
    pub fn make(model: &ArchModel, prev: Option<HouseFrame>) -> HouseFrame {
        let Some(f) = settings(model) else { return HouseFrame::default() };
        let timber = Timber { layout: f.layout(), standard: f.standard, material: f.material.clone(), joist_asked: f.joist.is_some() };
        let mut prev = prev.filter(|p| p.timber == timber).unwrap_or_default();
        let mut prints = PrintsOf::new(model, prev.footprints);
        let walls = WallAt::of(model, (f, &timber.layout), &mut prints);
        let floors = floors_of(model, &timber, (&walls, &mut prints), prev.floors);
        let slopes: Vec<roof::seat::Slopes> =
            model.roofs.iter().map(|r| (r.level, if roof::is_a_cover(r, &model.walls) { Vec::new() } else { roof::slopes(r, &timber).0 })).collect();
        let covers: Vec<roof::seat::Slopes> = model.roofs.iter().zip(&slopes).map(|(r, (_, s))| (r.level, roof::covers(r, s, &timber))).collect();
        let dormers = crate::dormer::standing_in(model);
        let plans: Vec<Option<Result<truss_plan::TrussPlan, String>>> =
            model.roofs.iter().zip(&slopes).map(|(r, (_, s))| truss_plan::plan(model, r, s, &walls, &dormers)).collect();
        let (heads, ceilings, open_notes) = under_the_roofs(model, &walls, (&slopes, &covers), (&floors, &plans));
        let (walls, mut cuts, caps) = wall_inputs(model, &timber, (walls, &floors, &heads), &mut prints);
        let walls = parts(prev.walls, walls.into_iter(), |_, i| {
            let made = wall::lay(i, &timber);
            Made { members: made.members.into_iter().collect(), notes: made.notes, round: made.round, bare: made.bare, ..Default::default() }
        });
        // One too short for studs ends under the joists as those do that have none.
        let bare = walls.iter().filter(|(_, p)| p.made.bare.is_some());
        cuts.extend(bare.filter_map(|(id, p)| {
            let (w, here) = (&p.input.wall, caps.get(id)?);
            Some((*id, storeys::cut(here, crate::wall_top::wall_span(model, w)?, w.start.dist(w.end))?))
        }));
        let under: Vec<(u32, _)> = ceilings.iter().filter_map(|c| Some((c.level(), c.place(&timber)?))).collect();
        let (rests, stops) = if model.roofs.is_empty() { Default::default() } else { rests_of(model, &walls, &cuts) };
        let roofs =
            roof_inputs(model, timber.layout.interior_stud.width, (&rests, &stops), &dormers).into_iter().zip(plans).map(|((id, mut i), plan)| {
                (i.truss, i.keeps) = match plan {
                    Some(Ok(plan)) => (Some(plan), None),
                    Some(Err(why)) => (None, Some(why)),
                    None => (None, None),
                };
                let elevation = |l: u32| model.level(l).map_or(0.0, |l| l.elevation);
                let over = elevation(i.roof.level) + storeys::OVER;
                let higher = floors.iter().filter(|(l, _)| elevation(l.0) > over);
                i.floors(higher.flat_map(|(_, f)| f.made.rooms.values().flat_map(|m| m.iter()).chain(f.made.loose.iter())));
                if !i.ends.is_empty() {
                    i.over = model.roofs.iter().filter(|r| elevation(r.level) > over).cloned().collect();
                }
                i.ceilings = under.iter().filter(|(level, _)| *level == i.roof.level).map(|(_, c)| c.clone()).collect();
                (id, i)
            });
        let mut roofs: Vec<(ArchId, roof::RoofIn)> = roofs.collect();
        roof::not_too_many(roofs.iter_mut().map(|(_, i)| i));
        let prev_dormers = std::mem::take(&mut prev.dormers);
        let roofs = parts(prev.roofs, roofs.into_iter(), |id, i| {
            let made = roof::lay(id, i, &timber);
            Made { members: made.members.into_iter().collect(), planes: made.planes, said: made.notes, trusses: made.trusses, ..Default::default() }
        });
        let dormer_inputs =
            dormers.iter().filter_map(|b| model.roof(b.roof).map(|r| (b.id, roof::dormer::DormerIn { built: b.clone(), roof: r.clone() })));
        let dormer_frames = parts(prev_dormers, dormer_inputs, |id, i| {
            let made = roof::dormer::lay(id, i, &timber);
            Made { members: made.members.into_iter().collect(), said: made.notes, ..Default::default() }
        });
        let over = |mut c: ceiling::CeilingIn| {
            c.on(&rests);
            let own = |b: &&crate::dormer::Built| model.roofs.iter().any(|r| r.id == b.roof && r.level == c.level());
            let dormers: Vec<&crate::dormer::Built> = dormers.iter().filter(own).collect();
            c.under(&dormers);
            let on = model.roofs.iter().filter(|r| r.level == c.level());
            c.roofs = on.filter_map(|r| roofs.get(&r.id)).map(|p| p.made.members.clone()).collect();
            c
        };
        let ceilings = ceiling::made(ceilings.into_iter().map(over).collect(), prev.ceilings, &timber);
        let frame = HouseFrame {
            walls,
            floors,
            roofs,
            dormers: dormer_frames,
            ceilings,
            footprints: prints.now,
            cut_notes: too_high(model, &cuts),
            open_notes,
            cuts,
            timber,
            edited: BTreeMap::new(),
        };
        // Changes by hand are the last step, and only the hosts that have one.
        let edited = edits::overlays(&frame, model, prev.edited);
        HouseFrame { edited, ..frame }
    }

    /// The members `made`, or the ones a change by hand made from them.
    fn picked<'a>(&'a self, framed: Framed, id: ArchId, made: &'a Members) -> &'a Members {
        self.edited.get(&(framed, id)).map_or(made, |o| o.members())
    }

    /// The trusses of all roofs, those of each along its ridge.
    pub fn trusses(&self) -> impl Iterator<Item = &Truss> {
        self.roofs.values().flat_map(|p| &p.made.trusses)
    }

    /// The members of the wall `id`, when it has a frame.
    pub fn wall(&self, id: ArchId) -> Option<&Members> {
        let made = self.walls.get(&id).filter(|p| p.made.bare.is_none()).map(|p| &p.made.members)?;
        Some(self.picked(Framed::Wall, id, made))
    }

    /// Whether the wall `w` of `model` shows its frame in place of its finish: what is on the finish goes with it.
    pub fn shows(&self, model: &ArchModel, w: &Wall) -> bool {
        self.wall(w.id).is_some() && wall_shows(model, w)
    }

    /// Why the wall `w` of the framed `model` has no studs, in one word: what [`unframed`] says, or that it is too low
    /// or too short for any, or that another wall stands in its place.
    pub fn unframed(&self, model: &ArchModel, w: &Wall) -> Option<&'static str> {
        unframed(model, w).or_else(|| self.walls.get(&w.id)?.made.bare)
    }

    /// What stands round the opening `o`, when its wall has a frame.
    pub fn round(&self, o: &Opening) -> Option<&Fitted> {
        let host = self.walls.get(&o.host)?;
        let host = host.input.carried.and_then(|under| self.walls.get(&under)).unwrap_or(host);
        host.made.round.iter().find(|r| r.opening == o.id)
    }

    /// The members under the floor of the room `id`.
    pub fn floor(&self, id: ArchId) -> Option<&Members> {
        let made = self.floors.values().find_map(|f| f.made.rooms.get(&id))?;
        Some(self.picked(Framed::Floor, id, made))
    }

    /// What shows in place of the floor of `room` when only some rooms are open: its own members, and those of rooms
    /// that are not `open` as far as they lie under it. `None` when its floor has no frame.
    pub fn floor_under(&self, model: &ArchModel, room: &Room, open: impl Fn(&Room) -> bool) -> Option<Members> {
        let own = self.joists_under(room.id).and(self.floor(room.id))?;
        let on_level = |r: &&Room| r.level == room.level && r.id != room.id;
        let closed: Vec<&Members> = model.rooms.iter().filter(on_level).filter(|r| !open(r)).filter_map(|r| self.floor(r.id)).collect();
        if closed.is_empty() {
            return Some(own.clone());
        }
        // One that lies under several open rooms goes with the first of them.
        let others: Vec<&Room> = model.rooms.iter().filter(on_level).filter(|r| r.id < room.id && open(r)).collect();
        let under = |m: &&Member| {
            let along: Vec<Vec2> = (0..=8).map(|k| on_middle(&m.board.ring, f64::from(k) / 8.0)).collect();
            let lies = |r: &Room| along.iter().any(|p| cadcraft_geom::point_in_polygon(&r.polygon, *p));
            lies(room) && !others.iter().any(|r| lies(r))
        };
        let more = closed.into_iter().flat_map(|m| m.iter()).filter(|m| m.board.ring.len() == 4).filter(under);
        Some(own.iter().chain(more).cloned().collect())
    }

    /// The members of the floor of `level`, one without rooms.
    pub fn loose_floor(&self, level: u32) -> Option<&Members> {
        self.floors.get(&ArchId(level)).map(|f| &f.made.loose).filter(|m| !m.is_empty())
    }

    /// The concrete round the garages of framed levels that only a framed house shows, by the level it is on.
    pub fn concrete(&self) -> impl Iterator<Item = (u32, &Concrete)> {
        self.floors.iter().flat_map(|(level, f)| f.input.concrete().map(|c| (level.0, c)))
    }

    /// How the floor of `level` is framed; `None` when it has no joists.
    pub fn joists(&self, level: u32) -> Option<&Joists> {
        self.floors.get(&ArchId(level))?.made.joists.as_ref()
    }

    /// How the floor of the room `id` is framed.
    pub fn joists_under(&self, id: ArchId) -> Option<&Joists> {
        self.floors.values().find_map(|f| f.made.by_room.get(&id))
    }

    /// Whether joists rest on the inside wall `id`: because it was said, or because they would run free too far.
    pub fn bears(&self, id: ArchId) -> bool {
        self.floors.values().any(|f| f.made.bears.contains(&id))
    }

    /// Whether joists of the floor of `level` lie on the beam `b` or end at it: a girder under the lowest floor is of
    /// that level itself.
    pub fn rests_on(&self, model: &ArchModel, b: &Beam, level: &Level) -> bool {
        let Some(on) = model.level(b.level) else { return false };
        let foot = on.elevation + model.beam_bottom(b);
        let top = foot + b.depth;
        let from_under = b.level == level.index || on.elevation < level.elevation - storeys::OVER;
        // The joists over a point of it: those of the room there, or of the level.
        let over = |p: Vec2| {
            let room = model.rooms.iter().find(|r| r.level == level.index && cadcraft_geom::point_in_polygon(&r.polygon, p));
            room.and_then(|r| self.joists_under(r.id)).or_else(|| self.joists(level.index))
        };
        let meets = |j: &Joists| floor::reaches(top, j.z.0) && foot < j.z.1 && top <= level.elevation;
        from_under && [0.02, 0.25, 0.5, 0.75, 0.98].iter().filter_map(|t| over(b.start.lerp(b.end, *t))).any(meets)
    }

    /// Where the wall `id`, one without studs, ends in the frame; `None` where it stands as it is drawn.
    pub fn cut(&self, id: ArchId) -> Option<&Cut> {
        self.cuts.get(&id)
    }

    /// What there is to say about the frames of the floors.
    pub fn floor_notes(&self) -> impl Iterator<Item = &FloorNote> {
        self.floors.values().flat_map(|f| &f.made.notes)
    }

    /// What there is to say about the frames of the roofs and of the ceilings under them.
    pub fn roof_notes(&self) -> impl Iterator<Item = &RoofNote> {
        self.roofs
            .values()
            .flat_map(|p| &p.made.said)
            .chain(self.dormers.values().flat_map(|p| &p.made.said))
            .chain(self.ceilings.values().flat_map(|p| &p.made.notes))
            .chain(&self.open_notes)
    }

    /// The members over the flat ceiling of the room `id`, one under a roof.
    pub fn ceiling(&self, id: ArchId) -> Option<&Members> {
        let made = self.ceilings.values().find_map(|c| c.made.rooms.get(&id))?;
        Some(self.picked(Framed::Ceiling, id, made))
    }

    /// How the ceiling of the room `id` is framed.
    pub fn joists_over(&self, id: ArchId) -> Option<&Joists> {
        self.ceilings.values().find_map(|c| c.made.joists.get(&id))
    }

    /// The members of the roof `id`.
    pub fn roof(&self, id: ArchId) -> Option<&Members> {
        self.roof_parts(id).map(|parts| parts.members())
    }

    /// Changes by hand that found no piece to land on.
    pub fn sleeping(&self) -> impl Iterator<Item = &Sleeping> + '_ {
        self.edited.values().flat_map(|o| o.sleeping().iter())
    }

    /// The piece `key` as the layout laid it, before any change by hand; `None` for one that was added.
    pub fn laid_out(&self, key: &MemberKey) -> Option<&Member> {
        match self.edited.get(&(key.host.framed, key.host.id)) {
            Some(overlay) => overlay.base().iter().find(|m| m.key == *key),
            None => self.members().find(|m| m.key == *key),
        }
    }

    /// The change by hand that made the piece `key` what it is.
    pub fn change_on(&self, key: &MemberKey) -> Option<&MemberEdit> {
        self.edited.get(&(key.host.framed, key.host.id))?.change_on(key)
    }

    /// The members of the roof `id` with one row of planes in step for each of them.
    fn roof_parts(&self, id: ArchId) -> Option<RoofParts<'_>> {
        let part = self.roofs.get(&id)?;
        match self.edited.get(&(Framed::Roof, id)) {
            Some(overlay) => {
                let planes = overlay.source().iter().map(|&source| part.made.planes.get(source).cloned().unwrap_or_default()).collect();
                Some(RoofParts::Edited { members: overlay.members(), planes })
            }
            None => Some(RoofParts::Made { members: &part.made.members, planes: &part.made.planes }),
        }
    }

    /// The members of the roof of the dormer `id`, when it has a frame.
    pub fn dormer(&self, id: ArchId) -> Option<&Members> {
        self.dormers.get(&id).map(|p| &p.made.members)
    }

    /// Which planes of `roof` show their framing in place of their finish, by index: those with rafters. One that is too
    /// thin for them, or bent, keeps its finish.
    pub fn planes_shown(&self, model: &ArchModel, roof: &Roof) -> Vec<usize> {
        let Some(f) = settings(model).filter(|f| f.roofs) else { return Vec::new() };
        let Some(part) = self.roof_parts(roof.id) else { return Vec::new() };
        let rafters = part.members().iter().zip(part.planes()).filter(|(m, _)| matches!(m.key.role, MemberRole::Rafter | MemberRole::TopChord));
        let framed: BTreeSet<usize> = rafters.flat_map(|(_, on)| on.iter().copied()).collect();
        let shown = |(k, p): &(usize, &cadcraft_doc::arch::RoofPlane)| framed.contains(k) && f.shows(roof.level, crate::poly::centre(&p.ring));
        roof.planes.iter().enumerate().filter(shown).map(|(k, _)| k).collect()
    }

    /// Whether `room`, whose floors show their frame, keeps the board of its ceiling: it is under a roof, and no joists and
    /// no rafters stand in for it.
    pub fn keeps_ceiling(&self, model: &ArchModel, room: &Room) -> bool {
        if !room_open(model, room) || !room.room_type.has_ceiling() || self.ceiling(room.id).is_some_and(|c| !c.is_empty()) {
            return false;
        }
        let mid = crate::poly::centre(&room.polygon);
        let over = |r: &&Roof| r.level == room.level;
        let plane = model.roofs.iter().filter(over).find_map(|r| {
            let k = r.planes.iter().position(|p| roof::is_framed(p) && cadcraft_geom::point_in_polygon(&p.ring, mid))?;
            Some((r, k))
        });
        let Some((r, k)) = plane else { return false };
        let clear = |z: f64| crate::ceiling::underside_z_of(&r.planes[k], mid).is_some_and(|under| under - z > ON_THE_RAFTERS);
        // The bottom chords of trusses are where the board was.
        let trussed = self.roofs.get(&r.id).is_some_and(|p| !p.made.trusses.is_empty());
        let hangs = !trussed && room.flat_ceiling && crate::ceiling::flat_ceiling_z(model, room).is_some_and(clear);
        hangs || !self.planes_shown(model, r).contains(&k)
    }

    /// The size of the rafters in the plane `k` of the roof `id`, where it has some.
    pub fn rafter_in(&self, id: ArchId, k: usize) -> Option<&LumberSize> {
        let made = &self.roofs.get(&id)?.made;
        let own =
            made.members.iter().zip(&made.planes).find(|(m, on)| matches!(m.key.role, MemberRole::Rafter | MemberRole::TopChord) && on.contains(&k));
        own.map(|(m, _)| &m.size)
    }

    /// The size of the rafters of `roof` in the slopes that have none of their own.
    pub fn usual_rafter(&self, roof: &Roof) -> Option<&LumberSize> {
        let own = roof.framing.as_deref().map_or(&[][..], |f| f.planes.as_slice());
        let is_own = |ring: &[Vec2]| own.iter().any(|q| q.rafter.is_some() && cadcraft_geom::point_in_polygon(ring, q.at));
        roof.planes.iter().enumerate().filter(|(_, p)| !is_own(&p.ring)).find_map(|(k, _)| self.rafter_in(roof.id, k))
    }

    /// The members of the roof `id` in or along its `planes`, and the whole of each truss with a top chord in one of them.
    pub fn roof_in(&self, id: ArchId, planes: &[usize]) -> Members {
        let Some(part) = self.roof_parts(id) else { return Members::default() };
        let within = |on: &Vec<usize>| on.iter().any(|k| planes.contains(k));
        if part.planes().iter().all(within) {
            return part.members().clone();
        }
        let chord = |(m, on): (&Member, &Vec<usize>)| m.truss.filter(|_| m.key.role == MemberRole::TopChord && within(on));
        let mut trusses: Vec<MemberKey> = part.members().iter().zip(part.planes()).filter_map(chord).collect();
        trusses.dedup();
        let shown = |(m, on): &(&Member, &Vec<usize>)| m.truss.map_or_else(|| within(on), |t| trusses.contains(&t));
        part.members().iter().zip(part.planes()).filter(shown).map(|(m, _)| m.clone()).collect()
    }

    /// Every member: the walls', the floors', the ceilings', then the roofs' and the dormers', each as changes by hand
    /// left it. The order of the objects and of the pieces in one is that of the layout.
    pub fn members(&self) -> impl Iterator<Item = &Member> {
        let walls = self.walls.iter().flat_map(|(id, p)| self.picked(Framed::Wall, *id, &p.made.members).iter());
        let floors = self
            .floors
            .iter()
            .flat_map(move |(id, f)| {
                f.made.rooms.iter().map(move |(room, made)| self.picked(Framed::Floor, *room, made)).chain(std::iter::once(self.picked(
                    Framed::Level,
                    *id,
                    &f.made.loose,
                )))
            })
            .flat_map(|made| made.iter());
        let ceilings = self
            .ceilings
            .iter()
            .flat_map(move |(id, c)| c.made.rooms.iter().map(move |(room, made)| self.picked(Framed::Ceiling, *room, made)))
            .flat_map(|made| made.iter());
        let roofs = self.roofs.iter().flat_map(|(id, p)| self.picked(Framed::Roof, *id, &p.made.members).iter());
        let dormers = self.dormers.values().flat_map(|p| p.made.members.iter());
        walls.chain(floors).chain(ceilings).chain(roofs).chain(dormers)
    }

    /// What there is to say about the frames of the walls.
    pub fn notes(&self) -> impl Iterator<Item = &Note> {
        self.walls.values().flat_map(|p| &p.made.notes).chain(&self.cut_notes)
    }

    /// The size of the studs of the wall `id`, when it has a frame.
    pub fn stud(&self, id: ArchId) -> Option<&LumberSize> {
        self.walls.get(&id).filter(|p| p.made.bare.is_none()).map(|p| &p.input.stud)
    }

    /// The distance the studs of the wall `id` are laid out at (m), when it has a frame.
    pub fn stud_spacing(&self, id: ArchId) -> Option<f64> {
        self.walls.get(&id).filter(|p| p.made.bare.is_none()).map(|p| spacing_of(&self.timber.layout, &p.input.wall))
    }
}

/// Lays the upper top plates over the ends and the cuts of the walls: only where both walls have several top plates of
/// one thickness, level and at one height there.
fn lap_plates(walls: &mut [(ArchId, wall::WallIn)], laps: Vec<meet::Lap>) {
    let at: BTreeMap<ArchId, usize> = walls.iter().enumerate().rev().map(|(k, (id, _))| (*id, k)).collect();
    for lap in laps {
        let Some(over) = at.get(&lap.over).copied() else { continue };
        let Some(under) = lap.under.iter().map(|(id, open)| Some((*at.get(id)?, *open))).collect::<Option<Vec<_>>>() else { continue };
        let me = &walls[over].1;
        // What is left of a wall beside the place counts, not the place itself.
        let near = |z: f64, side: f64| wall::level_top(me, (z.min(z + side * 0.1), z.max(z + side * 0.1)));
        let height = match lap.at {
            meet::LapAt::End(true, _) => near(me.runs.to, -1.0),
            meet::LapAt::End(false, _) => near(me.runs.from, 1.0),
            meet::LapAt::Cut(a, b) => near(a, -1.0).filter(|z| near(b, 1.0) == Some(*z)),
        };
        let several = |i: &wall::WallIn| wall::top_plates(&i.wall) > 1;
        let fits = |(k, open): &(usize, (f64, f64))| {
            let i = &walls[*k].1;
            let taken = i.runs.open.iter().any(|o| o.0 < open.1 - 1e-6 && o.1 > open.0 + 1e-6);
            let same = wall::level_top(i, *open).zip(height).is_some_and(|(a, b)| (a - b).abs() < 1e-6);
            same && !taken && several(i) && i.stud.width == me.stud.width
        };
        if !(several(me) && under.iter().all(fits)) {
            continue;
        }
        under.iter().for_each(|(k, open)| walls[*k].1.runs.open.push(*open));
        let runs = &mut walls[over].1.runs;
        match lap.at {
            meet::LapAt::End(true, to) => runs.laps[1] = to - runs.to,
            meet::LapAt::End(false, to) => runs.laps[0] = runs.from - to,
            meet::LapAt::Cut(a, b) => runs.bridged.push((a, b)),
        }
    }
}

/// Makes the footprints of a level when they are asked for; those in `old` are used again for a level whose walls are
/// the same.
struct PrintsOf<'a> {
    model: &'a ArchModel,
    old: Footprints,
    now: Footprints,
}

/// The walls that can be on `level`: one of another level can reach up into it.
fn walls_of(model: &ArchModel, level: u32) -> impl Iterator<Item = &Wall> {
    model.walls.iter().filter(move |w| w.base_level == level || w.top_level.is_some())
}

impl PrintsOf<'_> {
    fn new(model: &ArchModel, old: Footprints) -> PrintsOf<'_> {
        PrintsOf { model, old, now: Footprints { levels: model.levels.clone(), ..Default::default() } }
    }

    fn of(&mut self, level: u32) -> &Prints {
        let (model, old) = (self.model, &mut self.old);
        self.now.made.entry(level).or_insert_with(|| {
            let walls = || walls_of(model, level).filter(|w| (w.exterior && !w.divider) || w.is_curved());
            let same = old.levels == model.levels;
            old.made.remove(&level).filter(|p| same && walls().eq(&p.walls)).unwrap_or_else(|| {
                let each = outer_footprints(model, level);
                let floors = Arc::new(floor::outlines(model, level, &each));
                Prints { walls: walls().cloned().collect(), joined: under_one_roof(each).map(Arc::new), floors, faces: None }
            })
        })
    }
}

impl floor::Prints for PrintsOf<'_> {
    fn footprints(&mut self, level: u32) -> Arc<Vec<Footprint>> {
        self.of(level).floors.clone()
    }

    fn faces(&mut self, level: u32) -> Arc<Vec<Vec<Vec2>>> {
        let model = self.model;
        if let Some((walls, there)) = &self.of(level).faces
            && walls_of(model, level).eq(walls)
        {
            return there.clone();
        }
        let found = Arc::new(crate::room::detect_rooms_at_level(self.model, level).into_iter().map(|r| r.polygon).collect::<Vec<_>>());
        if let Some(p) = self.now.made.get_mut(&level) {
            p.faces = Some((walls_of(model, level).cloned().collect(), found.clone()));
        }
        found
    }
}

/// A wall as every part of the frame sees it.
struct WallAt<'a> {
    wall: &'a Wall,
    /// The foot and the top of its solid.
    span: Option<(f64, f64)>,
    /// `None` when it has no studs.
    stud: Option<LumberSize>,
    outer: Side,
    /// Seen from above; a curved wall in straight pieces.
    strips: Vec<meet::Strip>,
}

impl<'a> WallAt<'a> {
    fn of(model: &'a ArchModel, (f, layout): (&FrameSettings, &FrameLayout), prints: &mut PrintsOf) -> Vec<WallAt<'a>> {
        let one = |wall: &'a Wall| {
            let span = crate::wall_top::wall_span(model, wall);
            let stud = if not_built_of_studs(model, wall).is_some() { None } else { stud_of(model, f, layout, wall) };
            let outer = match (&stud, wall.exterior) {
                (Some(_), true) => crate::outer_side::side_of(model, prints.of(wall.base_level).joined.as_deref(), wall),
                (Some(_), false) => meet::fixed_side(wall),
                _ => Side::Right,
            };
            let main = model.main_layer(wall, outer, false).filter(|_| stud.is_some());
            let strips = meet::strips_of(wall, span, (outer, main), stud.as_ref());
            WallAt { wall, span, stud, outer, strips }
        };
        let mut out: Vec<WallAt> = model.walls.iter().map(one).collect();
        // Where studs run on through two storeys, the two walls run through the same corners.
        let joined: Vec<ArchId> = model.walls.iter().filter_map(|w| Some([w.id, storeys::runs_on(model, w)?.id])).flatten().collect();
        for w in out.iter_mut().filter(|w| joined.contains(&w.wall.id)) {
            w.strips.iter_mut().for_each(|s| *s = s.first());
        }
        out
    }
}

/// The openings that go up past the joists on their wall, in walls that have no studs.
fn too_high(model: &ArchModel, cuts: &BTreeMap<ArchId, Cut>) -> Vec<Note> {
    let above = |o: &&Opening| {
        let Some((cut, w)) = cuts.get(&o.host).zip(model.wall(o.host)) else { return false };
        let Some((foot, _)) = crate::wall_top::wall_span(model, w) else { return false };
        // The lowest its wall is over it.
        let (from, to) = (o.offset - o.width / 2.0, o.offset + o.width / 2.0);
        let over = |line: &Vec<Vec2>| {
            let within = line.iter().filter(|p| p.x > from && p.x < to).map(|p| p.y);
            let at_ends = line.windows(2).flat_map(|s| {
                let on = |u: f64| (s[1].x > s[0].x && u >= s[0].x && u <= s[1].x).then(|| s[0].lerp(s[1], (u - s[0].x) / (s[1].x - s[0].x)).y);
                [on(from + 1e-6), on(to - 1e-6)]
            });
            within.chain(at_ends.flatten()).reduce(f64::min)
        };
        let top = cut.line.as_ref().and_then(over).map_or(cut.top, |z| foot + z);
        foot + o.sill + o.height > top + 1e-6
    };
    let note = |o: &Opening| Note::new(o.host, Some(o.id), "it reaches up into the joists over it".into());
    if cuts.is_empty() { Vec::new() } else { model.openings.iter().filter(above).map(note).collect() }
}

/// The middle of a board from its one end, at 0, to the other, at 1.
fn on_middle(ring: &[Vec2], t: f64) -> Vec2 {
    let [a, b, c, d, ..] = ring else { return crate::poly::centre(ring) };
    a.mid(*d).lerp(b.mid(*c), t)
}

/// The frame of one floor, with what it was laid out from: as it is in the model, and with its walls settled.
#[derive(Clone, Debug)]
struct FloorPart {
    input: floor::FloorIn,
    settled: floor::FloorIn,
    made: Arc<floor::FloorMade>,
}

type Floors = BTreeMap<ArchId, FloorPart>;

/// The frames of all floors; one of `old` that would come out the same is used again.
fn floors_of(model: &ArchModel, timber: &Timber, (walls, prints): (&[WallAt], &mut PrintsOf), mut old: Floors) -> Floors {
    let mut strips: floor::Strips = BTreeMap::new();
    for w in walls {
        strips.entry(w.wall.id).or_insert_with(|| (w.wall, w.strips.iter().collect()));
    }
    let made = |(id, input): (ArchId, floor::FloorIn)| {
        let before = old.remove(&id);
        if before.as_ref().is_some_and(|b| b.input == input) {
            return before.map(|b| (id, b));
        }
        let again = before.as_ref().and_then(|b| floor::settled_again((&b.input, &b.settled), &input));
        let settled = again.unwrap_or_else(|| floor::settled(&input, timber));
        let made = before.filter(|b| b.settled == settled).map_or_else(|| Arc::new(floor::lay(&settled, timber)), |b| b.made);
        Some((id, FloorPart { input, settled, made }))
    };
    floor::inputs(model, timber, &strips, prints).into_iter().filter_map(made).collect()
}

/// What the frame of every framed wall is laid out from, where the others end under a floor, and the stretches of every
/// wall that lie under one.
fn wall_inputs(
    model: &ArchModel,
    timber: &Timber,
    (walls, floors, heads): (Vec<WallAt>, &Floors, &BTreeMap<ArchId, Vec<storeys::Cap>>),
    prints: &mut PrintsOf,
) -> (Vec<(ArchId, wall::WallIn)>, BTreeMap<ArchId, Cut>, BTreeMap<ArchId, Vec<storeys::Cap>>) {
    let mut openings: BTreeMap<ArchId, Vec<&Opening>> = BTreeMap::new();
    model.openings.iter().for_each(|o| openings.entry(o.host).or_default().push(o));
    let spans: Vec<Option<(f64, f64)>> = walls.iter().map(|w| w.span).collect();
    let plate = timber.standard.layout().exterior_stud.width;
    let over = |level| {
        let under = floors.get(&ArchId(level)).map_or(&[][..], |f| f.made.under.as_slice());
        model.level(level).map(|level| storeys::FloorOver::new(level, under, plate))
    };
    let floors_over: Vec<storeys::FloorOver> = model.levels.iter().filter_map(|l| over(l.index)).collect();
    let caps = storeys::caps(model, &spans, &floors_over, &mut |level| prints.of(level).floors.clone());
    // A wall over a framed floor stands on its joists: what reaches up beside it stays clear of these too.
    let joists = |w: &Wall| floors.get(&ArchId(w.base_level)).and_then(|f| f.made.joists.as_ref()).map(|j| j.z.0);
    let strips: Vec<meet::Strip> = walls.iter().flat_map(|w| w.strips.iter().map(|s| s.on(joists(w.wall)))).collect();
    let (mut meetings, laps) = meet::meetings(&strips, &caps);
    let straight = crate::roof_parts::straight(model);
    let bears: BTreeSet<ArchId> = floors.values().flat_map(|f| f.made.bears.iter().copied()).collect();
    let mut out = Vec::with_capacity(walls.len());
    let mut cuts = BTreeMap::new();
    for WallAt { wall: w, span, stud, outer, .. } in walls {
        let Some((base, top)) = span else { continue };
        let here = caps.get(&w.id).map_or(&[][..], Vec::as_slice);
        let len = w.start.dist(w.end);
        let Some(stud) = stud else {
            cuts.extend(storeys::cut(here, (base, top), len).map(|cut| (w.id, cut)));
            continue;
        };
        let Some((strip, runs)) = meetings.remove(&w.id) else { continue };
        // The part of glass over a lower wall has no studs.
        let glass = w.split.as_ref().filter(|_| w.upper_is_glass()).map(|s| base + s.height).filter(|z| *z < top);
        let roof_top = if model.roofs.is_empty() || glass.is_some() {
            None
        } else {
            let print = prints.of(w.base_level).joined.as_deref();
            let own = crate::wall_top::roof_top_polyline_in(&straight, print, w, base, top);
            own.or_else(|| crate::wall_top::roof_top_polyline_in(&straight, Some(&in_line_with(print?, w)?), w, base, top))
        };
        let on = openings.get(&w.id).into_iter().flatten().map(|o| {
            let sill = o.sill + crate::floor::opening_offset(model, w, o);
            Opening { sill, ..(*o).clone() }
        });
        let here = if glass.is_some() { &[][..] } else { here };
        let under_roof = heads.get(&w.id).filter(|_| glass.is_none()).map(|own| storeys::Cap::beside(own.clone(), here, len));
        let here = under_roof.as_deref().unwrap_or(here);
        let (top, roof_top) = storeys::top_line(here, (base, glass.unwrap_or(top)), len, roof_top);
        let input = wall::WallIn {
            wall: model.framed_wall(w).into_owned(),
            span: (base, top),
            roof_top,
            openings: on.collect(),
            stud,
            across: (strip.lo, strip.hi),
            outside_right: outer == Side::Right,
            bears: own(w).and_then(|f| f.bearing).unwrap_or(w.exterior || bears.contains(&w.id)),
            runs,
            ..Default::default()
        };
        out.push((w.id, input));
    }
    let laps = run_on(model, &mut out, laps);
    lap_plates(&mut out, laps);
    (out, cuts, caps)
}

/// The part of the outline `print` that the outside wall `w` lies on where walls in one line are one side of it, and that
/// side has the name of another one.
fn in_line_with(print: &Footprint, w: &Wall) -> Option<Footprint> {
    if !w.exterior || w.is_curved() || print.edges.iter().any(|e| e.wall == w.id) {
        return None;
    }
    let (d, mid) = ((w.end - w.start).normalized(), w.start.mid(w.end));
    let on = |e: &&crate::roof::FootprintEdge| {
        let off = crate::poly::point_segment_dist(mid, e.a, e.b);
        (e.b - e.a).normalized().cross(d).abs() < 1e-3 && off < w.thickness / 2.0 + 0.01
    };
    let e = print.edges.iter().find(on)?;
    let along = (e.b - e.a).normalized();
    let at = |p: Vec2| e.a + along * (p - e.a).dot(along).clamp(0.0, e.a.dist(e.b));
    let (a, b) = if along.dot(d) > 0.0 { (at(w.start), at(w.end)) } else { (at(w.end), at(w.start)) };
    let edge = crate::roof::FootprintEdge { against: e.against, ..crate::roof::FootprintEdge::new(w.id, a, b) };
    (a.dist(b) > 0.1).then(|| Footprint { edges: vec![edge], ..Default::default() })
}

/// The heights the walls under roofs end at there, outside ones under the rafters and inside ones under the joists of the
/// ceilings, and those ceilings. `slopes` are those with rafters, `covers` all.
fn under_the_roofs(
    model: &ArchModel,
    walls: &[WallAt],
    (slopes, covers): (&[roof::seat::Slopes], &[roof::seat::Slopes]),
    (floors, plans): (&Floors, &[Option<Result<truss_plan::TrussPlan, String>>]),
) -> (BTreeMap<ArchId, Vec<storeys::Cap>>, Vec<ceiling::CeilingIn>, Vec<RoofNote>) {
    if covers.iter().all(|(_, s)| s.is_empty()) {
        return Default::default();
    }
    let of = |plan: &Option<Result<truss_plan::TrussPlan, String>>| plan.as_ref().and_then(|p| p.as_ref().ok()).and_then(|p| p.foot);
    let feet: Vec<Option<f64>> = plans.iter().map(of).collect();
    let mut heads = roof::seat::caps(model, walls, slopes, &feet, |w, p| ceiling_beside(model, w, p));
    // What stands over a level, with the edge of its floor.
    let storeys = |level: u32| {
        let from = model.level(level).map_or(0.0, |l| l.elevation) + storeys::OVER;
        let higher = model.levels.iter().filter(|l| l.elevation > from).filter_map(|l| floors.get(&ArchId(l.index)));
        higher.flat_map(|f| f.made.under.iter().map(|u| u.ring.clone())).collect()
    };
    let plan = ceiling::plan(model, (walls, covers, &heads), &storeys);
    heads.extend(plan.caps);
    let text = "its ceiling is not framed: only a part of it lies under the roof";
    // The bottom chords of trusses are the joists of the ceilings under them.
    let trussed = |id: ArchId| {
        model.room(id).is_some_and(|room| {
            let mid = crate::poly::centre(&room.polygon);
            let plans = plans.iter().zip(slopes).filter_map(|(p, s)| Some((p.as_ref()?.as_ref().ok()?, s)));
            plans.into_iter().any(|(p, (level, slopes))| *level == room.level && truss_plan::is_under(slopes, p.d, mid))
        })
    };
    let ceilings = plan.ceilings.into_iter().filter(|c| !c.rooms().all(trussed)).collect();
    let bare = plan.bare.into_iter().filter(|id| !trussed(*id)).map(|id| RoofNote::new(Host::new(Framed::Ceiling, id), text.to_string())).collect();
    (heads, ceilings, bare)
}

/// The highest flat ceiling of a room under a roof beside the wall `w` at the point `p` of its line.
fn ceiling_beside(model: &ArchModel, w: &WallAt, p: Vec2) -> Option<f64> {
    let off = (w.wall.end - w.wall.start).normalized().perp() * (w.wall.thickness / 2.0 + 0.05);
    let room = |p: Vec2| crate::ceiling::room_at_point(model, w.wall.base_level, p).filter(|r| r.flat_ceiling);
    let heights = [p + off, p - off].into_iter().filter_map(|p| crate::ceiling::flat_ceiling_z(model, room(p)?));
    heights.reduce(f64::max)
}

/// What the frame of every roof is laid out from.
fn roof_inputs(
    model: &ArchModel,
    plate: f64,
    (rests, stops): (&[roof::Rest], &[roof::Stop]),
    holes: &[crate::dormer::Built],
) -> Vec<(ArchId, roof::RoofIn)> {
    let beside = roof::beside(&model.roofs);
    let one = |r: &Roof| {
        let all: Vec<Vec2> = r.planes.iter().flat_map(|p| p.ring.iter().copied()).collect();
        let (x, y) = (crate::panelling::extent(&all, Vec2::X), crate::panelling::extent(&all, Vec2::Y));
        let near = |ring: &[Vec2]| {
            let (a, b) = (crate::panelling::extent(ring, Vec2::X), crate::panelling::extent(ring, Vec2::Y));
            a.0 < x.1 + 0.3 && a.1 > x.0 - 0.3 && b.0 < y.1 + 0.3 && b.1 > y.0 - 0.3
        };
        let heights = r.planes.iter().flat_map(|p| p.ring.iter().filter_map(|q| crate::ceiling::underside_z_of(p, *q)));
        let (lo, hi) = heights.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| (a.min(z), b.max(z)));
        let within = |q: &roof::Rest| near(&q.ring) && q.foot < hi + 0.5 && q.ring.iter().any(|p| q.top(*p) > lo - 0.5);
        let by: Vec<&roof::Rest> = rests.iter().filter(|q| within(q)).collect();
        // Those that reach its underside, and of the others those higher than the lowest of these: ties go round them. The
        // roof stays as it is when one of the rest moves.
        let reaches = |q: &roof::Rest| {
            r.planes.iter().filter(|f| roof::boxes_meet(&f.ring, &q.ring)).any(|f| {
                let on = roof::cut::common(&f.ring, &q.ring);
                on.iter().any(|p| crate::ceiling::underside_z_of(f, *p).is_some_and(|z| q.top(*p) > z - 0.06))
            })
        };
        let reach: Vec<bool> = by.iter().map(|q| reaches(q)).collect();
        let top = |q: &roof::Rest| q.ring.iter().map(|p| q.top(*p)).fold(f64::NEG_INFINITY, f64::max);
        let lowest = by.iter().zip(&reach).filter(|(_, r)| **r).map(|(q, _)| top(q)).fold(f64::INFINITY, f64::min);
        let own = by.into_iter().zip(reach).filter(|(q, reaches)| *reaches || top(q) > lowest + 1e-3).map(|(q, _)| q.clone()).collect();
        let vaulted = |q: &&Room| q.level == r.level && !q.flat_ceiling && q.room_type.has_ceiling() && near(&q.polygon);
        roof::RoofIn {
            roof: r.clone(),
            holes: holes.iter().filter(|b| b.roof == r.id).map(|b| (b.plane, b.hole.clone())).collect(),
            rests: own,
            stops: stops.iter().filter(|s| near(&[s.a, s.b]) && s.z.1 > lo && s.z.0 < hi + 0.5).copied().collect(),
            beside: beside(r),
            dormers: holes.iter().any(|b| b.roof == r.id && b.kind != cadcraft_doc::arch::DormerKind::Skylight),
            ends: roof::ends::of(model, r, plate),
            under: roof::in_the_way(&model.roofs, r),
            bare: roof::is_a_cover(r, &model.walls).then_some("it only covers the top of a wall"),
            vaults: model.rooms.iter().filter(vaulted).map(|q| q.polygon.clone()).collect(),
            ..Default::default()
        }
    };
    model.roofs.iter().map(|r| (r.id, one(r))).collect()
}

/// The walls and beams a roof can rest on, and the faces of those that go up past one.
fn rests_of(model: &ArchModel, walls: &BTreeMap<ArchId, Part<wall::WallIn>>, cuts: &BTreeMap<ArchId, Cut>) -> (Vec<roof::Rest>, Vec<roof::Stop>) {
    let level = |z: f64| [0.0, 0.0, z];
    let mut rests: Vec<roof::Rest> = Vec::new();
    let mut stops: Vec<roof::Stop> = Vec::new();
    for w in model.walls.iter().filter(|w| !w.divider && !w.retaining) {
        let Some((base, top)) = crate::wall_top::wall_span(model, w) else { continue };
        let (d, half) = ((w.end - w.start).normalized(), w.thickness / 2.0);
        if let Some(p) = walls.get(&w.id).filter(|p| p.made.bare.is_none()) {
            rests.extend(wall::crowns(&p.input).into_iter().map(|(ring, plane)| roof::Rest::new(ring, plane, base)));
        } else if !w.is_curved() {
            let top = cuts.get(&w.id).map_or(top, |c| c.top.min(top));
            let n = d.perp() * half;
            rests.push(roof::Rest::new(vec![w.start - n, w.end - n, w.end + n, w.start + n], level(top), base));
        }
        if w.exterior && !w.is_curved() {
            // Its body goes down over the edge of the floor it stands on.
            let foot = base - model.level(w.base_level).map_or(0.0, |l| l.structure);
            for n in [d.perp() * half, -d.perp() * half] {
                stops.push(roof::Stop::new(w.start - d * half + n, w.end + d * half + n, (foot, top)));
            }
        }
    }
    for b in &model.beams {
        let foot = model.level(b.level).map_or(0.0, |l| l.elevation) + model.beam_bottom(b);
        rests.push(roof::Rest::new(b.outline(), level(foot + b.depth), foot));
    }
    (rests, stops)
}

/// Joins the walls whose studs run on through the wall over them with that one: the openings of both, what meets
/// both, and the top of the upper one. The `laps` of the upper one are then those of the lower.
fn run_on(model: &ArchModel, walls: &mut [(ArchId, wall::WallIn)], mut laps: Vec<meet::Lap>) -> Vec<meet::Lap> {
    for k in 0..walls.len() {
        let me = &walls[k].1;
        if me.carried.is_some() || own(&me.wall).is_none_or(|f| f.balloon != Some(true)) {
            continue;
        }
        let over = storeys::runs_on(model, &me.wall).and_then(|o| walls.iter().position(|(id, _)| *id == o.id));
        let Some(upper) = over.filter(|o| walls[*o].1.carried.is_none() && walls[*o].1.stud.width == me.stud.width) else {
            walls[k].1.alone = true;
            continue;
        };
        let (under, up) = (walls[k].0, walls[upper].1.clone());
        walls[upper].1.carried = Some(under);
        let me = &mut walls[k].1;
        let len = me.wall.start.dist(me.wall.end);
        let turned = me.wall.start.dist(up.wall.start) > len / 2.0;
        let along = |u: f64| if turned { len - u } else { u };
        let rise = up.span.0 - me.span.0;
        laps = laps.into_iter().map(|l| l.carried((walls[upper].0, under), len, turned)).collect();
        let me = &mut walls[k].1;
        me.openings.extend(up.openings.iter().map(|o| Opening { offset: along(o.offset), sill: o.sill + rise, ..o.clone() }));
        me.runs.joints.extend(if turned { up.runs.turned(len).joints } else { up.runs.joints });
        me.roof_top = up.roof_top.map(|line| {
            let mut line: Vec<Vec2> = line.iter().map(|p| Vec2::new(along(p.x), p.y + rise)).collect();
            if turned {
                line.reverse();
            }
            line
        });
        me.span.1 = up.span.1;
    }
    laps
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
        HouseFrame::make(m, None).walls.remove(&m.walls[i].id).expect("framed").input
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
    fn corner_windows_have_no_stud_in_the_corner_band_and_their_headers_meet() {
        use cadcraft_doc::arch::{CornerWindow, WallEnd};
        let mut m = house();
        let mut a = Opening {
            host: ArchId(0),
            offset: 7.4,
            width: 1.2,
            height: 1.2,
            sill: 0.9,
            kind: OpeningKind::Window,
            style: "slider".into(),
            corner: Some(Box::new(CornerWindow { other: ArchId(1), end: WallEnd::End, post: 0.0, ..Default::default() })),
            ..Default::default()
        };
        let mut b = Opening {
            host: ArchId(1),
            offset: 0.6,
            width: 1.2,
            height: 1.2,
            sill: 0.9,
            kind: OpeningKind::Window,
            style: "slider".into(),
            corner: Some(Box::new(CornerWindow { other: ArchId(0), end: WallEnd::Start, post: 0.0, ..Default::default() })),
            ..Default::default()
        };
        a.id = ArchId(0);
        b.id = ArchId(1);
        m.openings = vec![a, b];
        let made = HouseFrame::make(&m, None);
        let texts: Vec<String> = made.notes().map(|n| n.text.clone()).collect();
        assert!(texts.iter().any(|t| t.contains("the corner has no post: nothing here is calculated")), "{texts:?}");
        // No stud, king or trimmer stands in the band between sill and head at the corner.
        let in_band = |boards: &[Board], corner: bool| {
            boards.iter().any(|bd| {
                matches!(bd.part, "stud" | "king" | "trimmer" | "corner")
                    && bd.z.0 < 2.1 - 1e-9
                    && bd.z.1 > 0.9 + 1e-9
                    && bd.ring.iter().any(|p| if corner { p.x > 6.8 } else { p.y < 1.2 })
            })
        };
        assert!(!in_band(&frame_of(&m, 0), true), "wall 0 keeps the corner band open");
        assert!(!in_band(&frame_of(&m, 1), false), "wall 1 keeps the corner band open");
        // Each header runs past its wall's end to the outer face, so the two meet at the corner.
        let reaches = |boards: &[Board], corner: bool| {
            boards.iter().any(|bd| bd.part == "header" && bd.ring.iter().any(|p| if corner { p.x > 8.0 + 1e-9 } else { p.y < 0.0 - 1e-9 }))
        };
        assert!(reaches(&frame_of(&m, 0), true), "wall 0's header runs to the outer face");
        assert!(reaches(&frame_of(&m, 1), false), "wall 1's header runs to the outer face");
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
        let b = boards(&wall::lay(&wall::WallIn { roof_top, ..input(&m, 1) }, &Timber::default()).members);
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
            // From rim to rim: these stand over the outer side of the studs, 47 mm in from the face of the walls.
            let (lo, hi) = crate::panelling::extent(&j.ring, Vec2::Y);
            let rim = -0.1 + 0.047 + 0.038;
            assert!((lo - rim).abs() < 1e-6 && (hi - (6.0 - rim)).abs() < 1e-6, "{lo} {hi}");
            assert!((j.z.1 + 0.018).abs() < 1e-9 && (j.z.1 - j.z.0 - 0.235).abs() < 1e-9, "{:?}", j.z);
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
                    let (ends, laps) = (wall_ends(&m, 2), input(&m, 2).runs.laps);
                    // Only the upper top plate goes on over the walls it ends at.
                    let lap = |b: &Board, k: usize| if b.part == "plate" && b.z.1 > 2.4 - 1e-9 { laps[k] } else { 0.0 };
                    let within = |b: &Board| on(b).0 >= -ends[0] - lap(b, 0) - 1e-9 && on(b).1 <= 8.0 + ends[1] + lap(b, 1) + 1e-9;
                    assert!(b.iter().all(within), "nothing runs past the wall");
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
        for want in ["w0/plate@4.000", "w0/header@o0.over#1", "w0/trimmer@o0.left", "w0/header@o1.over", "w0/sill@o1.under"] {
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
        // A change by hand on a stud of the first wall: it is the last step, and its outcome is that of a new frame.
        let mut by_hand = m.clone();
        by_hand.walls[0].framing = Some(Box::new(cadcraft_doc::arch::WallFraming {
            edits: vec![cadcraft_doc::arch::MemberEdit::Change {
                on: cadcraft_doc::arch::PieceRef { role: "stud".into(), place: cadcraft_doc::arch::EditPlace::Along(1.0), nth: 0 },
                size: None,
                to: Some(cadcraft_doc::arch::EditPlace::Along(1.4)),
            }],
            ..Default::default()
        }));
        step(&by_hand, &mut frame);
        assert_eq!(frame.wall(ArchId(0)).expect("framed").iter().filter(|m| m.edited.is_some()).count(), 1);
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
        assert!(!is_shown(&m) && !wall_shows(&m, &m.walls[0]) && HouseFrame::make(&m, None).planes_shown(&m, &m.roofs[0]).is_empty());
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
