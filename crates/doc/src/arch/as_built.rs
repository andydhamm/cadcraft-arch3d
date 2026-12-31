//! The house as built, kept while a remodel is marked (phase 39, item A3).
//!
//! Rooms and roofs are results that are stored, with names, finishes and hand edits, so the as-built
//! state cannot be worked out again on a copy of the walls without losing them. When the first
//! remodel mark is set, [`ArchModel::as_built`] takes a copy of `rooms`, `roofs` and `covered_roofs`;
//! it follows existing and demolished walls as they change, and is thrown away when the last mark
//! goes. A drawing without marks has no `as_built` at all and writes the same bytes as before.

use serde::{Deserialize, Serialize};

use super::{ArchModel, Roof, Room};

/// The rooms and roofs of the house as built, as they stood before the first mark.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AsBuilt {
    pub rooms: Vec<Room>,
    pub roofs: Vec<Roof>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covered_roofs: Vec<Roof>,
}

impl ArchModel {
    /// Keep the house as built when the drawing has marks and no kept part yet: the rooms and roofs
    /// of `self`, as they stand. Returns whether a kept part was taken.
    pub fn snapshot_as_built(&mut self) -> bool {
        if self.statuses.is_empty() || self.as_built.is_some() {
            return false;
        }
        self.as_built = Some(AsBuilt { rooms: self.rooms.clone(), roofs: self.roofs.clone(), covered_roofs: self.covered_roofs.clone() });
        true
    }

    /// Throw the kept part away when the drawing has no marks left. Returns whether one went.
    pub fn drop_as_built_if_unmarked(&mut self) -> bool {
        if self.statuses.is_empty() && self.as_built.is_some() {
            self.as_built = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use crate::arch::{ObjectStatus, Wall};
    use cadcraft_geom::Vec2;

    #[test]
    fn snapshot_only_with_marks_and_only_once() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        assert!(!m.snapshot_as_built(), "no marks: nothing is kept");
        m.set_status("wall", crate::ArchId(0), Some(ObjectStatus::Demolish));
        assert!(m.snapshot_as_built());
        m.rooms.push(Room { name: "Later".into(), ..Room::default() });
        assert!(!m.snapshot_as_built(), "a second mark does not reset the kept rooms");
        assert_eq!(m.as_built.as_ref().unwrap().rooms.len(), 0);
    }

    #[test]
    fn kept_rooms_and_roofs_are_checked_on_load_like_live_ones() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.set_status("wall", crate::ArchId(0), Some(ObjectStatus::Demolish));
        m.snapshot_as_built();
        // A kept room with a degenerate polygon and a kept roof with a bad pitch run, sharing
        // ids with live objects: only the kept copies are reported, once each.
        m.as_built.as_mut().unwrap().rooms.push(Room { id: crate::ArchId(7), polygon: vec![Vec2::ZERO], ..Room::default() });
        m.as_built.as_mut().unwrap().roofs.push(Roof { id: crate::ArchId(0), pitch_run: 0.0, ..Roof::default() });
        let messages = m.validate();
        assert!(messages.iter().any(|t| t.contains("as_built") && t.contains("7") && t.contains("outer polygon")), "{messages:?}");
        assert!(messages.iter().any(|t| t.contains("as_built") && t.contains("pitch run")), "{messages:?}");
        assert!(!messages.iter().any(|t| t.starts_with("7:") || t.starts_with("0:")), "live rooms and roofs are sound: {messages:?}");
    }

    #[test]
    fn the_kept_part_goes_with_the_last_mark() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.set_status("wall", crate::ArchId(0), Some(ObjectStatus::Demolish));
        m.snapshot_as_built();
        assert!(!m.drop_as_built_if_unmarked(), "a mark still stands");
        m.set_status("wall", crate::ArchId(0), None);
        assert!(m.drop_as_built_if_unmarked());
        assert!(m.as_built.is_none());
    }
}
