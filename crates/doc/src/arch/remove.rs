//! Taking objects out of an [`ArchModel`], with everything that exists only on them, and telling
//! which object a proxy handle stands for.

use std::collections::HashSet;

use super::{
    ARCH_HANDLE_BASE, ArchId, ArchModel, CabinetKind, CounterRef, FurnishingHost, ModifierKind, OPENING_HANDLE_OFFSET, RailingHost, RoomType,
    Surface, TERRAIN_HANDLE_OFFSET, is_terrain_handle, terrain_label, wall_label,
};
use crate::Handle;
use crate::arch as a;
use cadcraft_geom::Vec2;

/// An architectural object named by its proxy handle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchObject {
    /// The kind, as the commands spell it: `wall`, `opening`, `lightfixture`, `moldingline`, ...
    pub kind: &'static str,
    /// Its id within the kind.
    pub id: ArchId,
    /// Its label, e.g. `w3`.
    pub label: String,
}

type Kind = (fn(Handle) -> bool, u64, &'static str, fn(ArchId) -> String);

/// Every kind but walls and the terrain: its handle test, range offset, name and label.
const KINDS: [Kind; 22] = [
    (a::is_opening_handle, a::OPENING_HANDLE_OFFSET, "opening", a::opening_label),
    (a::is_room_handle, a::ROOM_HANDLE_OFFSET, "room", a::room_label),
    (a::is_roof_handle, a::ROOF_HANDLE_OFFSET, "roof", a::roof_label),
    (a::is_stair_handle, a::STAIR_HANDLE_OFFSET, "stair", a::stair_label),
    (a::is_railing_handle, a::RAILING_HANDLE_OFFSET, "railing", a::railing_label),
    (a::is_view_handle, a::VIEW_HANDLE_OFFSET, "view", a::view_label),
    (a::is_plant_handle, a::PLANT_HANDLE_OFFSET, "plant", a::plant_label),
    (a::is_light_handle, a::LIGHT_HANDLE_OFFSET, "lightfixture", a::light_label),
    (a::is_cabinet_handle, a::CABINET_HANDLE_OFFSET, "cabinet", a::cabinet_label),
    (a::is_fixture_handle, a::FIXTURE_HANDLE_OFFSET, "fixture", a::fixture_label),
    (a::is_furnishing_handle, a::FURNISHING_HANDLE_OFFSET, "furnishing", a::furnishing_label),
    (a::is_electrical_handle, a::ELECTRICAL_HANDLE_OFFSET, "electrical", a::electrical_label),
    (a::is_connection_handle, a::CONNECTION_HANDLE_OFFSET, "connection", a::connection_label),
    (a::is_tray_handle, a::TRAY_HANDLE_OFFSET, "tray", a::tray_label),
    (a::is_soffit_handle, a::SOFFIT_HANDLE_OFFSET, "soffit", a::soffit_label),
    (a::is_foundation_handle, a::FOUNDATION_HANDLE_OFFSET, "foundation", a::foundation_label),
    (a::is_post_handle, a::POST_HANDLE_OFFSET, "post", a::post_label),
    (a::is_beam_handle, a::BEAM_HANDLE_OFFSET, "beam", a::beam_label),
    (a::is_dormer_handle, a::DORMER_HANDLE_OFFSET, "dormer", a::dormer_label),
    (a::is_countertop_handle, a::COUNTERTOP_HANDLE_OFFSET, "countertop", a::countertop_label),
    (a::is_backsplash_handle, a::BACKSPLASH_HANDLE_OFFSET, "backsplash", a::backsplash_label),
    (a::is_molding_line_handle, a::MOLDING_LINE_HANDLE_OFFSET, "moldingline", a::molding_line_label),
];

/// The object proxy handle `h` stands for, whether or not the drawing still has it; `None` for a
/// drawing entity's handle and for a range no kind uses.
pub fn arch_object(h: Handle) -> Option<ArchObject> {
    let n = u32::try_from(h.0.checked_sub(ARCH_HANDLE_BASE)?).ok()?;
    if is_terrain_handle(h) {
        // The terrain's own handle comes first, then its modifiers'.
        let modifier = u64::from(n).checked_sub(TERRAIN_HANDLE_OFFSET)?.checked_sub(1).and_then(|m| u32::try_from(m).ok());
        let kind = if modifier.is_some() { "terrain.modifier" } else { "terrain" };
        return Some(ArchObject { kind, id: ArchId(modifier.unwrap_or(0)), label: terrain_label(modifier) });
    }
    if u64::from(n) < OPENING_HANDLE_OFFSET {
        return Some(ArchObject { kind: "wall", id: ArchId(n), label: wall_label(ArchId(n)) });
    }
    let (_, offset, kind, label) = KINDS.iter().find(|(is, ..)| is(h))?;
    let id = ArchId(u32::try_from(u64::from(n).checked_sub(*offset)?).ok()?);
    Some(ArchObject { kind, id, label: label(id) })
}

/// The proxy handle of the object `id` of `kind` (see [`ArchObject::kind`]); `None` for an unknown kind.
pub fn object_handle(kind: &str, id: ArchId) -> Option<Handle> {
    match kind {
        "wall" => Some(a::arch_handle(id)),
        "terrain" => Some(a::terrain_handle(None)),
        "terrain.modifier" => Some(a::terrain_handle(Some(id.0))),
        _ => KINDS.iter().find(|(_, _, k, _)| *k == kind).map(|(_, offset, ..)| Handle(ARCH_HANDLE_BASE + offset + u64::from(id.0))),
    }
}

/// What went with the walls [`ArchModel::remove_walls`] took.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoneWithWalls {
    /// Doors, windows, niches and cased openings.
    pub openings: Vec<ArchId>,
    /// Outlets, switches and the other devices on the walls.
    pub electrical: Vec<ArchId>,
    /// Backsplashes made on one of the walls.
    pub backsplashes: Vec<ArchId>,
}

/// Take the rows `gone` accepts out of `rows`; returns their ids.
fn take<T>(rows: &mut Vec<T>, id: fn(&T) -> ArchId, gone: impl Fn(&T) -> bool) -> Vec<ArchId> {
    let ids = rows.iter().filter(|r| gone(r)).map(id).collect();
    rows.retain(|r| !gone(r));
    ids
}

impl ArchModel {
    /// The layer the object `id` of `kind` (see [`ArchObject::kind`]) draws on, empty when the model
    /// does not say (a furnishing's follows its symbol); `None` when there is no such object.
    pub fn object_layer(&self, kind: &str, id: ArchId) -> Option<&str> {
        let on = |found: bool, layer| found.then_some(layer);
        match kind {
            "wall" => self.wall(id).map(|_| "A-WALL"),
            "opening" => self.opening(id).map(|x| x.layer.as_str()),
            "room" => on(self.room(id).is_some(), "A-ROOM"),
            "roof" => on(self.roofs.iter().any(|x| x.id == id), "A-ROOF"),
            "stair" => self.stair(id).map(|x| x.layer.as_str()),
            "railing" => self.railings.iter().find(|x| x.id == id).map(|x| x.layer.as_str()),
            "view" => self.views.iter().find(|x| x.id == id).map(|x| x.layer.as_str()),
            "terrain" => on(self.terrain.is_some(), "C-TOPO-BNDY"),
            "terrain.modifier" => on(self.terrain.as_ref().is_some_and(|t| t.modifiers.iter().any(|m| m.id == id.0)), "C-TOPO-GRAD"),
            "plant" => on(self.plants.iter().any(|x| x.id == id), "L-PLNT"),
            "lightfixture" => on(self.lights.iter().any(|x| x.id == id), "E-LITE"),
            "cabinet" => {
                self.cabinets.iter().find(|x| x.id == id).map(|x| if x.kind == CabinetKind::Wall { "A-FLOR-CASE-UPPR" } else { "A-FLOR-CASE" })
            }
            "fixture" => self.fixtures.iter().find(|x| x.id == id).map(|x| x.kind.layer()),
            "furnishing" => on(self.furnishing(id).is_some(), ""),
            "electrical" => self.electrical.iter().find(|x| x.id == id).map(|x| x.kind.layer()),
            "connection" => on(self.connections.iter().any(|x| x.id == id), "E-LITE"),
            "tray" => self.tray(id).map(|x| x.layer.as_str()),
            "soffit" => self.soffit(id).map(|x| x.layer.as_str()),
            "foundation" => self.foundation(id).map(|x| x.layer.as_str()),
            "post" => self.post(id).map(|x| x.layer.as_str()),
            "beam" => self.beam(id).map(|x| x.layer.as_str()),
            "dormer" => self.dormer(id).map(|x| x.layer.as_str()),
            "countertop" => self.countertop(id).map(|x| x.layer.as_str()),
            "backsplash" => self.backsplash(id).map(|x| x.layer.as_str()),
            "moldingline" => self.molding_line(id).map(|x| x.layer.as_str()),
            _ => None,
        }
    }

    /// Every object of the model, as its kind (see [`ArchObject::kind`]) and id.
    pub fn objects(&self) -> Vec<(&'static str, ArchId)> {
        let mut out: Vec<(&'static str, ArchId)> = Vec::new();
        out.extend(self.walls.iter().map(|x| ("wall", x.id)));
        out.extend(self.openings.iter().map(|x| ("opening", x.id)));
        out.extend(self.rooms.iter().map(|x| ("room", x.id)));
        out.extend(self.roofs.iter().map(|x| ("roof", x.id)));
        out.extend(self.stairs.iter().map(|x| ("stair", x.id)));
        out.extend(self.railings.iter().map(|x| ("railing", x.id)));
        out.extend(self.views.iter().map(|x| ("view", x.id)));
        if let Some(t) = &self.terrain {
            out.push(("terrain", ArchId(0)));
            out.extend(t.modifiers.iter().map(|m| ("terrain.modifier", ArchId(m.id))));
        }
        out.extend(self.plants.iter().map(|x| ("plant", x.id)));
        out.extend(self.lights.iter().map(|x| ("lightfixture", x.id)));
        out.extend(self.cabinets.iter().map(|x| ("cabinet", x.id)));
        out.extend(self.fixtures.iter().map(|x| ("fixture", x.id)));
        out.extend(self.furnishings.iter().map(|x| ("furnishing", x.id)));
        out.extend(self.electrical.iter().map(|x| ("electrical", x.id)));
        out.extend(self.connections.iter().map(|x| ("connection", x.id)));
        out.extend(self.trays.iter().map(|x| ("tray", x.id)));
        out.extend(self.soffits.iter().map(|x| ("soffit", x.id)));
        out.extend(self.foundations.iter().map(|x| ("foundation", x.id)));
        out.extend(self.posts.iter().map(|x| ("post", x.id)));
        out.extend(self.beams.iter().map(|x| ("beam", x.id)));
        out.extend(self.dormers.iter().map(|x| ("dormer", x.id)));
        out.extend(self.countertops.iter().map(|x| ("countertop", x.id)));
        out.extend(self.backsplashes.iter().map(|x| ("backsplash", x.id)));
        out.extend(self.molding_lines.iter().map(|x| ("moldingline", x.id)));
        out
    }

    /// Drop the paint of the object whose surface keys start with `object` (`wall/w3`).
    fn drop_paint(&mut self, object: &str) {
        self.paints.retain(|key, _| key.strip_prefix(object).is_none_or(|rest| !(rest.is_empty() || rest.starts_with('/'))));
    }

    /// Drop the remodel status of the object `id` of `kind`, if it has one.
    fn drop_status(&mut self, kind: &str, id: ArchId) {
        if let Some(key) = ArchModel::status_key(kind, id) {
            self.statuses.remove(&key);
        }
    }

    /// Drop the paint of a terrain or a path that is no longer there.
    pub fn prune_ground_paint(&mut self) {
        let terrain = self.terrain.as_ref();
        let path = |id: u32| terrain.is_some_and(|t| t.modifiers.iter().any(|m| m.id == id && matches!(m.kind, ModifierKind::Path { .. })));
        let here = |key: &str| match Surface::parse(key) {
            Some(Surface::Terrain) => terrain.is_some(),
            Some(Surface::Path(id)) => path(id),
            _ => true,
        };
        self.paints.retain(|key, _| here(key));
    }

    /// Remove the walls `ids` with what is on them: openings, electrical devices (and the
    /// connections those switches start), backsplashes and paint. A furnishing attached to one
    /// stays where it is, free standing, and so does an interior view that looked at one. The drawing of the frame of one
    /// keeps its wall, and says that it is gone: without one it would show the whole house.
    ///
    /// Rooms and roofs keep their shape: they are made from walls, not attached to them.
    pub fn remove_walls(&mut self, ids: &[ArchId]) -> GoneWithWalls {
        let ids: HashSet<ArchId> = ids.iter().copied().collect();
        self.walls.retain(|w| !ids.contains(&w.id));
        let gone = GoneWithWalls {
            openings: take(&mut self.openings, |o| o.id, |o| ids.contains(&o.host)),
            electrical: take(&mut self.electrical, |e| e.id, |e| ids.contains(&e.wall)),
            backsplashes: take(&mut self.backsplashes, |b| b.id, |b| b.wall.is_some_and(|w| ids.contains(&w))),
        };
        self.connections.retain(|c| !gone.electrical.contains(&c.from));
        for f in &mut self.furnishings {
            if matches!(f.host, FurnishingHost::Wall { wall } if ids.contains(&wall)) {
                f.host = FurnishingHost::None;
            }
        }
        for v in &mut self.views {
            if v.framed_wall().is_none() {
                v.wall = v.wall.filter(|w| !ids.contains(w));
            }
        }
        for id in &ids {
            self.drop_paint(&format!("wall/{}", wall_label(*id)));
            self.drop_status("wall", *id);
        }
        for id in &gone.openings {
            self.drop_paint(&Surface::Casing(*id).object_key());
            self.drop_status("opening", *id);
            self.free_corner(*id);
        }
        for id in &gone.electrical {
            self.drop_paint(&Surface::Electrical(*id).key());
        }
        for id in &gone.backsplashes {
            self.drop_paint(&Surface::Backsplash(*id).key());
        }
        gone
    }

    /// Remove an opening by id. Returns true if it was found.
    pub fn remove_opening(&mut self, id: ArchId) -> bool {
        self.drop_paint(&Surface::Casing(id).object_key());
        self.drop_status("opening", id);
        let found = !take(&mut self.openings, |o| o.id, |o| o.id == id).is_empty();
        if found {
            self.free_corner(id);
        }
        found
    }

    /// A window joined at a corner keeps the least distance to its wall's end once the corner
    /// goes: the wall segment the ordinary rule keeps.
    const MIN_CORNER_SEGMENT: f64 = 0.15;

    /// Free the corner window whose partner `gone` is: clear its corner and pull it back to
    /// [`MIN_CORNER_SEGMENT`](Self::MIN_CORNER_SEGMENT) from the end it reached.
    fn free_corner(&mut self, gone: ArchId) {
        let freed: Vec<(ArchId, a::WallEnd)> =
            self.openings.iter().filter_map(|o| o.corner.as_ref().filter(|c| c.other == gone).map(|c| (o.id, c.end))).collect();
        for (id, end) in freed {
            if let Some(o) = self.openings.iter_mut().find(|o| o.id == id) {
                o.corner = None;
            }
            self.pull_back(id, end);
        }
    }

    /// Take the corner off the opening `id` and its partner, pulling both back to the least
    /// distance from their wall's end. Returns false when `id` has no corner.
    pub fn unlink_corner(&mut self, id: ArchId) -> bool {
        let Some((other, end)) = self.openings.iter().find(|o| o.id == id).and_then(|o| o.corner.as_ref()).map(|c| (c.other, c.end)) else {
            return false;
        };
        let Some(other_end) = self.openings.iter().find(|o| o.id == other).and_then(|o| o.corner.as_ref()).map(|c| c.end) else {
            return false;
        };
        for o in &mut self.openings {
            if o.id == id || o.id == other {
                o.corner = None;
            }
        }
        self.pull_back(id, end);
        self.pull_back(other, other_end);
        true
    }

    /// Pull the opening `id` back from `end` to the least distance, as [`free_corner`](Self::free_corner) does.
    pub(crate) fn pull_back(&mut self, id: ArchId, end: a::WallEnd) {
        let (host, rough_width) = match self.openings.iter().find(|o| o.id == id) {
            Some(o) => (o.host, o.rough_width),
            None => return,
        };
        let Some(wall) = self.wall(host) else { return };
        let len = wall.length();
        let half = rough_width / 2.0;
        let Some(o) = self.openings.iter_mut().find(|o| o.id == id) else { return };
        o.offset = match end {
            a::WallEnd::End => (len - Self::MIN_CORNER_SEGMENT - half).clamp(0.0, len),
            a::WallEnd::Start => (Self::MIN_CORNER_SEGMENT + half).clamp(0.0, len),
        };
    }

    /// Remove a room by id, with its trays, its paint and, for a deck, the railings on its edges.
    /// Returns true if it was found.
    pub fn remove_room(&mut self, id: ArchId) -> bool {
        if take(&mut self.rooms, |r| r.id, |r| r.id == id).is_empty() {
            return false;
        }
        self.trays.retain(|t| t.room != id);
        self.railings.retain(|r| r.host != RailingHost::Deck || r.follows != Some(id));
        for s in &mut self.stairs {
            s.well_room = s.well_room.filter(|r| *r != id);
        }
        for v in &mut self.views {
            v.room = v.room.filter(|r| *r != id);
        }
        self.drop_paint(&format!("room/{}", a::room_label(id)));
        self.drop_status("room", id);
        true
    }

    /// Remove a roof by id, with its paint and the dormers in it. Returns true if it was found.
    pub fn remove_roof(&mut self, id: ArchId) -> bool {
        let over = |r: &a::Roof, d: &a::Dormer| r.level == d.level && r.planes.iter().any(|p| cadcraft_geom::point_in_polygon(&p.ring, d.at));
        let (gone, rest): (Vec<_>, Vec<_>) = self.roofs.iter().partition(|r| r.id == id);
        let lost: Vec<ArchId> =
            self.dormers.iter().filter(|d| gone.iter().any(|r| over(r, d)) && !rest.iter().any(|r| over(r, d))).map(|d| d.id).collect();
        self.dormers.retain(|d| !lost.contains(&d.id));
        self.drop_paint(&Surface::Roof(id).key());
        self.drop_status("roof", id);
        !take(&mut self.roofs, |r| r.id, |r| r.id == id).is_empty()
    }

    /// Remove a stair by id, with the railings that follow it, the open-below room over its well
    /// and the hole the well cut in the floor there. Returns true if it was found.
    pub fn remove_stair(&mut self, id: ArchId) -> bool {
        let Some(at) = self.stairs.iter().position(|s| s.id == id) else { return false };
        let stair = self.stairs.remove(at);
        let well = stair.well_room;
        let on_well = |p: &Vec2| stair.well.iter().any(|q| q.dist(*p) < 1e-6);
        for r in self.rooms.iter_mut().filter(|r| r.level == stair.to_level) {
            r.holes.retain(|h| h.len() != stair.well.len() || !h.iter().all(on_well));
        }
        self.railings.retain(|r| r.host == RailingHost::Deck || r.follows != Some(id));
        self.drop_status("stair", id);
        if let Some(room) = well.filter(|r| self.room(*r).is_some_and(|r| r.room_type == RoomType::OpenBelow)) {
            self.remove_room(room);
        }
        true
    }

    /// Point the backsplashes that follow the counter `was` at `now`; with none, they go.
    pub fn move_backsplashes(&mut self, was: CounterRef, now: Option<CounterRef>) {
        match now {
            Some(now) => self.backsplashes.iter_mut().filter(|b| b.counter == Some(was)).for_each(|b| b.counter = Some(now)),
            None => self.backsplashes.retain(|b| b.counter != Some(was)),
        }
    }

    /// Remove a cabinet by id, with its paint. Countertops and soffits over it let go of it, and a
    /// furnishing set in or against it stays where it is, free standing. Its backsplash is the
    /// caller's to move ([`ArchModel::move_backsplashes`]). Returns true if it was found.
    pub fn remove_cabinet(&mut self, id: ArchId) -> bool {
        if take(&mut self.cabinets, |c| c.id, |c| c.id == id).is_empty() {
            return false;
        }
        self.countertops.iter_mut().for_each(|c| c.cabinets.retain(|x| *x != id));
        self.soffits.iter_mut().for_each(|s| s.over.retain(|x| *x != id));
        for f in &mut self.furnishings {
            let gone = match f.host {
                FurnishingHost::Cabinet { cabinet } => cabinet == id,
                FurnishingHost::Gap { left, right } => left == id || right == id,
                _ => false,
            };
            if gone {
                f.host = FurnishingHost::None;
            }
        }
        self.drop_paint(&format!("cabinet/{}", a::cabinet_label(id)));
        self.drop_status("cabinet", id);
        true
    }

    /// Remove a railing by id. Returns true if it was found.
    pub fn remove_railing(&mut self, id: ArchId) -> bool {
        !take(&mut self.railings, |r| r.id, |r| r.id == id).is_empty()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::super::{Paint, arch_handle, terrain_handle};
    use super::*;

    #[test]
    fn a_handle_names_its_object() {
        let name = |h| arch_object(h).map(|o| (o.kind, o.label)).unwrap();
        assert_eq!(name(arch_handle(ArchId(3))), ("wall", "w3".to_string()));
        assert_eq!(name(terrain_handle(None)), ("terrain", "t0".to_string()));
        assert_eq!(name(terrain_handle(Some(2))), ("terrain.modifier", "tm2".to_string()));
        assert_eq!(object_handle("wall", ArchId(3)), Some(arch_handle(ArchId(3))));
        assert_eq!(object_handle("terrain.modifier", ArchId(2)), Some(terrain_handle(Some(2))));
        assert_eq!(object_handle("cheese", ArchId(2)), None);
        for (is, offset, kind, label) in KINDS {
            let h = Handle(ARCH_HANDLE_BASE + offset + 7);
            assert!(is(h), "{kind}");
            assert_eq!(name(h), (kind, label(ArchId(7))));
            assert_eq!(object_handle(kind, ArchId(7)), Some(h));
            assert_eq!(name(Handle(ARCH_HANDLE_BASE + offset)), (kind, label(ArchId(0))));
            let below = arch_object(Handle(ARCH_HANDLE_BASE + offset - 1));
            assert!(below.is_none_or(|o| o.kind != kind), "{kind} reaches below its offset");
        }
        // The walls have everything below the first kind.
        assert_eq!(name(Handle(ARCH_HANDLE_BASE + OPENING_HANDLE_OFFSET - 1)).0, "wall");
        for h in [0x2F, ARCH_HANDLE_BASE - 1, ARCH_HANDLE_BASE + 0xF_0000, u64::MAX] {
            assert_eq!(arch_object(Handle(h)), None, "{h:x}");
        }
    }

    #[test]
    fn the_objects_of_a_model_are_those_it_has_a_layer_for() {
        let id = ArchId(4);
        let m = ArchModel {
            walls: vec![a::Wall { id, ..Default::default() }],
            openings: vec![a::Opening { id, ..Default::default() }],
            furnishings: vec![a::Furnishing { id, ..Default::default() }],
            terrain: Some(a::Terrain::default()),
            ..Default::default()
        };
        let all = m.objects();
        assert_eq!(all, [("wall", id), ("opening", id), ("terrain", ArchId(0)), ("furnishing", id)]);
        assert!(all.iter().all(|(kind, id)| m.object_layer(kind, *id).is_some() && object_handle(kind, *id).is_some()));
    }

    #[test]
    fn paint_goes_with_its_own_object_only() {
        let mut m = ArchModel::default();
        for key in ["wall/w1/left", "wall/w10/left", "room/r1/floor", "roof/r1"] {
            m.paints.insert(key.into(), Paint::default());
        }
        m.remove_walls(&[ArchId(1)]);
        m.remove_roof(ArchId(1));
        assert_eq!(m.paints.keys().collect::<Vec<_>>(), ["room/r1/floor", "wall/w10/left"]);
    }

    #[test]
    fn the_drawing_of_a_deleted_walls_frame_does_not_become_one_of_the_house() {
        let mut m = ArchModel::default();
        let wall = m.push_wall(a::Wall::new(Vec2::ZERO, Vec2::new(4.0, 0.0), 0.2));
        let framed = a::ArchView { wall: Some(wall), framing: true, ..Default::default() };
        let interior = a::ArchView { wall: Some(wall), kind: a::ViewKind::Interior, ..Default::default() };
        m.views = vec![framed, interior];
        m.remove_walls(&[wall]);
        assert_eq!((m.views[0].framed_wall(), m.views[1].wall), (Some(wall), None));
        assert_ne!(m.push_wall(a::Wall::new(Vec2::ZERO, Vec2::new(4.0, 0.0), 0.2)), wall, "no other wall takes its place");
    }

    #[test]
    fn ground_paint_goes_with_the_terrain_and_its_paths() {
        let path = |id| a::TerrainModifier {
            id,
            kind: ModifierKind::Path { kind: a::PathKind::Road, polygon: Vec::new(), thickness: 0.1, material: "gravel".into() },
        };
        let hill = a::TerrainModifier { id: 3, kind: ModifierKind::Hill { center: Vec2::ZERO, height: 1.0, radius: 1.0 } };
        let mut m = ArchModel { terrain: Some(a::Terrain { modifiers: vec![path(1), path(12), hill], ..Default::default() }), ..Default::default() };
        for key in ["terrain/t0", "terrain/tm1", "terrain/tm12", "terrain/tm2", "terrain/tm3", "wall/w1/left"] {
            m.paints.insert(key.into(), Paint::default());
        }
        m.prune_ground_paint();
        assert_eq!(m.paints.keys().collect::<Vec<_>>(), ["terrain/t0", "terrain/tm1", "terrain/tm12", "wall/w1/left"], "a hill has no surface");
        m.terrain = None;
        m.prune_ground_paint();
        assert_eq!(m.paints.keys().collect::<Vec<_>>(), ["wall/w1/left"]);
    }
}
