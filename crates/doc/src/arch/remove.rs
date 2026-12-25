//! Taking objects out of an [`ArchModel`], with everything that exists only on them, and telling
//! which object a proxy handle stands for.

use std::collections::HashSet;

use super::{
    ARCH_HANDLE_BASE, ArchId, ArchModel, FurnishingHost, OPENING_HANDLE_OFFSET, RailingHost, RoomType, Surface, TERRAIN_HANDLE_OFFSET,
    is_terrain_handle, terrain_label, wall_label,
};
use crate::Handle;
use crate::arch as a;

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
const KINDS: [Kind; 21] = [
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
    /// The layer of the object `id` of `kind` (see [`ArchObject::kind`]), empty for a kind whose
    /// objects name none; `None` when the model has no such object.
    pub fn object_layer(&self, kind: &str, id: ArchId) -> Option<&str> {
        let bare = |found: bool| found.then_some("");
        match kind {
            "wall" => self.wall(id).map(|_| "A-WALL"),
            "opening" => self.opening(id).map(|x| x.layer.as_str()),
            "room" => bare(self.room(id).is_some()),
            "roof" => bare(self.roofs.iter().any(|x| x.id == id)),
            "stair" => self.stair(id).map(|x| x.layer.as_str()),
            "railing" => self.railings.iter().find(|x| x.id == id).map(|x| x.layer.as_str()),
            "view" => self.views.iter().find(|x| x.id == id).map(|x| x.layer.as_str()),
            "terrain" => bare(self.terrain.is_some()),
            "terrain.modifier" => bare(self.terrain.as_ref().is_some_and(|t| t.modifiers.iter().any(|m| m.id == id.0))),
            "plant" => bare(self.plants.iter().any(|x| x.id == id)),
            "lightfixture" => bare(self.lights.iter().any(|x| x.id == id)),
            "cabinet" => bare(self.cabinets.iter().any(|x| x.id == id)),
            "fixture" => bare(self.fixtures.iter().any(|x| x.id == id)),
            "furnishing" => bare(self.furnishing(id).is_some()),
            "electrical" => bare(self.electrical.iter().any(|x| x.id == id)),
            "connection" => bare(self.connections.iter().any(|x| x.id == id)),
            "tray" => self.tray(id).map(|x| x.layer.as_str()),
            "soffit" => self.soffit(id).map(|x| x.layer.as_str()),
            "foundation" => self.foundation(id).map(|x| x.layer.as_str()),
            "post" => self.post(id).map(|x| x.layer.as_str()),
            "beam" => self.beam(id).map(|x| x.layer.as_str()),
            "countertop" => self.countertop(id).map(|x| x.layer.as_str()),
            "backsplash" => self.backsplash(id).map(|x| x.layer.as_str()),
            "moldingline" => self.molding_line(id).map(|x| x.layer.as_str()),
            _ => None,
        }
    }

    /// Drop the paint of the object whose surface keys start with `object` (`wall/w3`).
    fn drop_paint(&mut self, object: &str) {
        self.paints.retain(|key, _| key.strip_prefix(object).is_none_or(|rest| !(rest.is_empty() || rest.starts_with('/'))));
    }

    /// Remove the walls `ids` with what is on them: openings, electrical devices (and the
    /// connections those switches start), backsplashes and paint. A furnishing attached to one
    /// stays where it is, free standing, and so does an interior view that looked at one.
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
            v.wall = v.wall.filter(|w| !ids.contains(w));
        }
        for id in &ids {
            self.drop_paint(&format!("wall/{}", wall_label(*id)));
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
        !take(&mut self.openings, |o| o.id, |o| o.id == id).is_empty()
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
        true
    }

    /// Remove a roof by id, with its paint. Returns true if it was found.
    pub fn remove_roof(&mut self, id: ArchId) -> bool {
        self.drop_paint(&Surface::Roof(id).key());
        !take(&mut self.roofs, |r| r.id, |r| r.id == id).is_empty()
    }

    /// Remove a stair by id, with the railings that follow it and the open-below room over its
    /// well. Returns true if it was found.
    pub fn remove_stair(&mut self, id: ArchId) -> bool {
        let well = self.stair(id).and_then(|s| s.well_room);
        if take(&mut self.stairs, |s| s.id, |s| s.id == id).is_empty() {
            return false;
        }
        self.railings.retain(|r| r.host == RailingHost::Deck || r.follows != Some(id));
        if let Some(room) = well.filter(|r| self.room(*r).is_some_and(|r| r.room_type == RoomType::OpenBelow)) {
            self.remove_room(room);
        }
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
        for (is, offset, kind, label) in KINDS {
            let h = Handle(ARCH_HANDLE_BASE + offset + 7);
            assert!(is(h), "{kind}");
            assert_eq!(name(h), (kind, label(ArchId(7))));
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
    fn paint_goes_with_its_own_object_only() {
        let mut m = ArchModel::default();
        for key in ["wall/w1/left", "wall/w10/left", "room/r1/floor", "roof/r1"] {
            m.paints.insert(key.into(), Paint::default());
        }
        m.remove_walls(&[ArchId(1)]);
        m.remove_roof(ArchId(1));
        assert_eq!(m.paints.keys().collect::<Vec<_>>(), ["room/r1/floor", "wall/w10/left"]);
    }
}
