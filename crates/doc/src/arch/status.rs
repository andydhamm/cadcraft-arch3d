//! The remodel status of an object: existing, to be demolished or new (phase 39).
//!
//! The mark is kept in [`ArchModel::statuses`], a map from the object's key (`wall/w4`,
//! `opening/o0`, `room/r0` for a deck, ...) to its status, beside `paints`. A drawing with no
//! marks behaves as before: the field is left out of the file when empty, and `arch.inspect`
//! reports no status at all. An object with no mark of its own in a marked drawing counts as
//! existing; an opening without one follows its wall.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::{ArchId, ArchModel, RoomType, cabinet_label, fixture_label, opening_label, post_label, roof_label, room_label, stair_label, wall_label};
use crate::arch::transform::ObjectId;

/// The status of an object in a remodel.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ObjectStatus {
    /// It stands already.
    Existing,
    /// It is to be demolished.
    Demolish,
    /// It is to be built.
    New,
    /// A word from a file that this program does not know, kept as written until
    /// [`ArchModel::repair_statuses`] drops it on load. It reads as no mark.
    Unknown(String),
}

impl ObjectStatus {
    /// The word the commands and the inspection spell it with.
    pub fn name(&self) -> &'static str {
        match self {
            ObjectStatus::Existing => "existing",
            ObjectStatus::Demolish => "demolish",
            ObjectStatus::New => "new",
            ObjectStatus::Unknown(_) => "unknown",
        }
    }

    /// The words a table, CSV or HTML export shows for it, as the legend names the statuses.
    /// Parameters and JSON keep [`name`](Self::name); only what a person reads in a list uses this.
    pub fn display(&self) -> &'static str {
        match self {
            ObjectStatus::Existing => "Existing",
            ObjectStatus::Demolish => "To be demolished",
            ObjectStatus::New => "New",
            ObjectStatus::Unknown(_) => "unknown",
        }
    }

    /// Whether this is one of the three statuses this program knows.
    pub fn is_known(&self) -> bool {
        !matches!(self, ObjectStatus::Unknown(_))
    }

    /// The status a word names, without case; `None` for any other word.
    pub fn parse(word: &str) -> Option<ObjectStatus> {
        match word.trim().to_ascii_lowercase().as_str() {
            "existing" => Some(ObjectStatus::Existing),
            "demolish" => Some(ObjectStatus::Demolish),
            "new" => Some(ObjectStatus::New),
            _ => None,
        }
    }
}

impl Serialize for ObjectStatus {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            ObjectStatus::Existing => serializer.serialize_str("existing"),
            ObjectStatus::Demolish => serializer.serialize_str("demolish"),
            ObjectStatus::New => serializer.serialize_str("new"),
            // Written back as it came in, until validation drops it.
            ObjectStatus::Unknown(word) => serializer.serialize_str(word),
        }
    }
}

impl<'de> Deserialize<'de> for ObjectStatus {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Word;
        impl<'de> serde::de::Visitor<'de> for Word {
            type Value = ObjectStatus;
            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a status word: existing, demolish or new")
            }
            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<ObjectStatus, E> {
                Ok(ObjectStatus::parse(value).unwrap_or_else(|| ObjectStatus::Unknown(value.to_string())))
            }
            fn visit_string<E: serde::de::Error>(self, value: String) -> Result<ObjectStatus, E> {
                Ok(ObjectStatus::parse(&value).unwrap_or_else(|| ObjectStatus::Unknown(value)))
            }
        }
        deserializer.deserialize_str(Word)
    }
}

impl std::fmt::Display for ObjectStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// The kinds that carry a status, as [`super::ArchObject::kind`] spells them. A room carries one
/// only when it is a deck.
const STATUS_KINDS: [&str; 8] = ["wall", "opening", "roof", "stair", "cabinet", "fixture", "post", "room"];

/// Whether `kind` is one that carries a status.
pub fn is_status_kind(kind: &str) -> bool {
    STATUS_KINDS.contains(&kind)
}

impl ArchModel {
    /// The key of the object `id` of `kind` in [`ArchModel::statuses`], e.g. `wall/w4`; `None` for
    /// a kind that carries no status.
    pub fn status_key(kind: &str, id: ArchId) -> Option<String> {
        let label = match kind {
            "wall" => wall_label(id),
            "opening" => opening_label(id),
            "roof" => roof_label(id),
            "stair" => stair_label(id),
            "cabinet" => cabinet_label(id),
            "fixture" => fixture_label(id),
            "post" => post_label(id),
            "room" => room_label(id),
            _ => return None,
        };
        Some(format!("{kind}/{label}"))
    }

    /// The object the key `key` names, as `(kind, id)`; `None` for a key that is not a status key.
    pub fn status_key_of(key: &str) -> Option<(&'static str, ArchId)> {
        let (kind, label) = key.split_once('/')?;
        let kind = STATUS_KINDS.iter().find(|k| **k == kind)?;
        let digits = label.strip_prefix(match *kind {
            "wall" => "w",
            "opening" => "o",
            "roof" | "room" => "r",
            "stair" => "s",
            "cabinet" => "cb",
            "fixture" => "fx",
            "post" => "pt",
            _ => return None,
        })?;
        Some((*kind, ArchId(digits.parse().ok()?)))
    }

    /// Whether the object `id` of `kind` is there and carries a status: a room only when it is a deck.
    pub fn has_status_object(&self, kind: &str, id: ArchId) -> bool {
        match kind {
            "wall" => self.wall(id).is_some(),
            "opening" => self.openings.iter().any(|o| o.id == id),
            "roof" => self.roofs.iter().any(|r| r.id == id),
            "stair" => self.stair(id).is_some(),
            "cabinet" => self.cabinets.iter().any(|c| c.id == id),
            "fixture" => self.fixtures.iter().any(|f| f.id == id),
            "post" => self.post(id).is_some(),
            "room" => self.room(id).is_some_and(|r| r.room_type == RoomType::Deck),
            _ => false,
        }
    }

    /// The mark the object `id` of `kind` has of its own, or `None`.
    pub fn status_of(&self, kind: &str, id: ArchId) -> Option<ObjectStatus> {
        self.statuses.get(&Self::status_key(kind, id)?).cloned()
    }

    /// The status the object `id` of `kind` reads as in a marked drawing, or `None` when the
    /// drawing has no marks at all. An unmarked object counts as existing; an opening without
    /// its own mark follows its wall. A word this program does not know reads as no mark.
    pub fn effective_status(&self, kind: &str, id: ArchId) -> Option<ObjectStatus> {
        if self.statuses.is_empty() {
            return None;
        }
        if let Some(status) = self.status_of(kind, id).filter(|status| status.is_known()) {
            return Some(status);
        }
        if kind == "opening"
            && let Some(o) = self.openings.iter().find(|o| o.id == id)
            && let Some(status) = self.status_of("wall", o.host).filter(|status| status.is_known())
        {
            return Some(status);
        }
        Some(ObjectStatus::Existing)
    }

    /// Every object that carries a status, as `(kind, id)`.
    pub fn status_objects(&self) -> Vec<(&'static str, ArchId)> {
        self.objects().into_iter().filter(|(kind, id)| is_status_kind(kind) && self.has_status_object(kind, *id)).collect()
    }

    /// Set the mark of the object `id` of `kind`; `None` takes the mark away.
    pub fn set_status(&mut self, kind: &str, id: ArchId, status: Option<ObjectStatus>) {
        let Some(key) = Self::status_key(kind, id) else { return };
        match status {
            Some(status) => {
                self.statuses.insert(key, status);
            }
            None => {
                self.statuses.remove(&key);
            }
        }
    }

    /// Drop the marks that are not a status of an object that is there, saying each one:
    /// a word this program does not know, a key not spelled as [`status_key`](Self::status_key)
    /// spells it, and a mark for an object that is gone.
    pub fn repair_statuses(&mut self, messages: &mut Vec<String>) {
        let gone: Vec<(String, ObjectStatus)> = self
            .statuses
            .iter()
            .filter(|(key, status)| {
                if !status.is_known() {
                    return true;
                }
                match Self::status_key_of(key) {
                    Some((kind, id)) if self.has_status_object(kind, id) => Self::status_key(kind, id).as_deref() != Some(key.as_str()),
                    _ => true,
                }
            })
            .map(|(key, status)| (key.clone(), status.clone()))
            .collect();
        for (key, status) in gone {
            let why = match &status {
                ObjectStatus::Unknown(word) => format!("unknown status \"{word}\""),
                _ => match Self::status_key_of(&key) {
                    Some((kind, id)) if self.has_status_object(kind, id) => {
                        format!("not spelled as `{}`", Self::status_key(kind, id).unwrap_or_default())
                    }
                    _ => "no such object".to_string(),
                },
            };
            self.statuses.remove(&key);
            messages.push(format!("status `{key}` dropped: {why}"));
        }
    }

    /// The marks of the copies in `now` (by what each is a copy of), after that of their originals here.
    pub fn status_of_copies(&self, now: &HashMap<ObjectId, ArchId>) -> Vec<(String, ObjectStatus)> {
        self.statuses
            .iter()
            .filter_map(|(key, status)| {
                let (kind, id) = Self::status_key_of(key)?;
                let new = now.get(&(kind, id))?;
                Self::status_key(kind, *new).map(|key| (key, status.clone()))
            })
            .collect()
    }

    /// Give the copies in `now` (by what each is a copy of) their originals' marks.
    pub fn copy_status(&mut self, now: &HashMap<ObjectId, ArchId>) {
        let copies = self.status_of_copies(now);
        self.statuses.extend(copies);
    }

    /// After a command: drop marks of objects that are gone, and mark as new what the command
    /// made in a drawing that already had marks. A made object that already has a mark (a copy,
    /// a split half) keeps it. A new opening follows its wall when the wall reads demolish or
    /// new; into an existing wall it is new itself, and the wall stays existing. Returns
    /// whether anything changed.
    pub fn settle_statuses(&mut self, was: &ArchModel) -> bool {
        let mut changed = false;
        let had: HashSet<String> = was.status_objects().iter().filter_map(|&(kind, id)| Self::status_key(kind, id)).collect();
        let mut messages = Vec::new();
        let before_len = self.statuses.len();
        self.repair_statuses(&mut messages);
        changed |= self.statuses.len() != before_len;
        if !was.statuses.is_empty() {
            for (kind, id) in self.status_objects() {
                let Some(key) = Self::status_key(kind, id) else { continue };
                if had.contains(&key) || self.statuses.contains_key(&key) {
                    continue;
                }
                if kind == "opening" {
                    let host = self.openings.iter().find(|o| o.id == id).map(|o| o.host);
                    if host.is_some_and(|host| self.effective_status("wall", host) == Some(ObjectStatus::Existing)) {
                        self.statuses.insert(key, ObjectStatus::New);
                        changed = true;
                    }
                    continue;
                }
                self.statuses.insert(key, ObjectStatus::New);
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use crate::arch::{Opening, Wall};
    use cadcraft_geom::Vec2;

    fn house() -> ArchModel {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(6.0, 0.0), Vec2::new(6.0, 8.0), 0.2));
        m
    }

    #[test]
    fn a_mark_for_an_object_that_is_gone_is_dropped_on_validate() {
        let mut m = house();
        m.set_status("wall", ArchId(1), Some(ObjectStatus::Demolish));
        m.statuses.insert("wall/w99".into(), ObjectStatus::Demolish);
        m.statuses.insert("opening/o3".into(), ObjectStatus::New);
        let messages = m.validate();
        assert!(messages.iter().any(|t| t.contains("wall/w99") && t.contains("dropped")), "{messages:?}");
        assert!(messages.iter().any(|t| t.contains("opening/o3")), "{messages:?}");
        assert_eq!(m.status_of("wall", ArchId(1)), Some(ObjectStatus::Demolish));
        assert!(m.statuses.values().all(|_| true) && m.statuses.len() == 1);
    }

    #[test]
    fn an_unmarked_opening_follows_its_wall() {
        let mut m = house();
        m.push_opening(Opening { host: ArchId(1), ..Opening::default() });
        m.set_status("wall", ArchId(1), Some(ObjectStatus::Demolish));
        assert_eq!(m.effective_status("opening", ArchId(0)), Some(ObjectStatus::Demolish));
        assert_eq!(m.effective_status("wall", ArchId(0)), Some(ObjectStatus::Existing));
        m.set_status("opening", ArchId(0), Some(ObjectStatus::New));
        assert_eq!(m.effective_status("opening", ArchId(0)), Some(ObjectStatus::New));
        // No marks at all: no status is reported.
        let mut bare = house();
        bare.push_opening(Opening { host: ArchId(1), ..Opening::default() });
        assert_eq!(bare.effective_status("wall", ArchId(1)), None);
    }

    #[test]
    fn only_what_is_made_after_a_mark_is_new() {
        let was = house();
        let mut now = house();
        now.push_wall(Wall::new(Vec2::new(3.0, 0.0), Vec2::new(3.0, 8.0), 0.1));
        assert!(!now.settle_statuses(&was), "no marks before: nothing is marked new");
        assert!(now.statuses.is_empty());
        let mut marked = house();
        marked.set_status("wall", ArchId(1), Some(ObjectStatus::Demolish));
        now = marked.clone();
        now.push_wall(Wall::new(Vec2::new(3.0, 0.0), Vec2::new(3.0, 8.0), 0.1));
        assert!(now.settle_statuses(&marked));
        assert_eq!(now.status_of("wall", ArchId(2)), Some(ObjectStatus::New));
        assert_eq!(now.status_of("wall", ArchId(0)), None, "an old unmarked wall keeps no entry");
        assert_eq!(now.effective_status("wall", ArchId(0)), Some(ObjectStatus::Existing));
    }

    #[test]
    fn an_unknown_word_and_a_padded_key_are_dropped_on_validate() {
        let mut m = house();
        m.set_status("wall", ArchId(1), Some(ObjectStatus::Demolish));
        m.statuses.insert("wall/w0".into(), ObjectStatus::Unknown("gone".into()));
        m.statuses.insert("wall/w04".into(), ObjectStatus::New);
        let messages = m.validate();
        assert!(messages.iter().any(|t| t.contains("wall/w0") && t.contains("gone")), "{messages:?}");
        assert!(messages.iter().any(|t| t.contains("wall/w04")), "{messages:?}");
        assert_eq!(m.statuses.len(), 1, "only the sound mark stays");
        // An unknown word reads as no mark before validation too.
        let mut m = house();
        m.statuses.insert("wall/w0".into(), ObjectStatus::Unknown("gone".into()));
        assert_eq!(m.effective_status("wall", ArchId(0)), Some(ObjectStatus::Existing));
    }

    #[test]
    fn a_new_opening_is_new_in_an_existing_wall_and_follows_a_demolished_one() {
        let mut marked = house();
        marked.set_status("wall", ArchId(1), Some(ObjectStatus::Demolish));
        let mut now = marked.clone();
        now.push_opening(Opening { host: ArchId(0), ..Opening::default() });
        now.push_opening(Opening { host: ArchId(1), ..Opening::default() });
        assert!(now.settle_statuses(&marked));
        assert_eq!(now.status_of("opening", ArchId(0)), Some(ObjectStatus::New));
        assert_eq!(now.status_of("opening", ArchId(1)), None, "it follows its demolished wall");
        assert_eq!(now.effective_status("opening", ArchId(1)), Some(ObjectStatus::Demolish));
        assert_eq!(now.effective_status("wall", ArchId(0)), Some(ObjectStatus::Existing));
    }

    #[test]
    fn copies_take_their_originals_mark() {
        let mut m = house();
        m.set_status("wall", ArchId(1), Some(ObjectStatus::Demolish));
        let mut now: HashMap<ObjectId, ArchId> = HashMap::new();
        now.insert(("wall", ArchId(1)), ArchId(7));
        m.copy_status(&now);
        assert_eq!(m.status_of("wall", ArchId(7)), Some(ObjectStatus::Demolish));
    }
}
