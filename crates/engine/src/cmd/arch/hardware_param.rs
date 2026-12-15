//! The `hardware` parameter of `door` and `opening.edit` (phase 30): `null` (none), an object
//! `{handle?, function?, deadbolt?, hinges?, finish?}`, or a library item id of a door hardware set.

use crate::cmd::bad;
use crate::{Result, Session};
use cadcraft_arch::library::ItemKind;
use cadcraft_doc::arch::{DoorFunction, DoorHandle, DoorHardware};
use serde_json::Value;

/// The `Door hardware` item names the parser understands, as `(function, handle)` words.
fn set_from_name(name: &str) -> Option<DoorHardware> {
    let word = name.strip_prefix("hardware:door-")?;
    let (mut function, mut handle, mut deadbolt) = (None, None, false);
    for part in word.split('-') {
        match part {
            "passage" | "privacy" | "entry" => function = DoorFunction::parse(part),
            "knob" | "lever" | "handleset" => handle = DoorHandle::parse(part),
            "deadbolt" => {
                deadbolt = true;
                handle = Some(DoorHandle::None);
            }
            _ => return None,
        }
    }
    // A handleset is an entry set.
    if handle == Some(DoorHandle::Handleset) && function.is_none() {
        function = Some(DoorFunction::Entry);
    }
    let function = function.unwrap_or_default();
    Some(DoorHardware {
        handle: handle.unwrap_or_default(),
        function,
        deadbolt: deadbolt || function == DoorFunction::Entry,
        ..DoorHardware::default()
    })
}

/// The hardware a library item id stands for.
fn from_item(s: &Session, cmd: &str, id: &str) -> Result<DoorHardware> {
    // The fixed set names stand for themselves, library record or not.
    let Some(rec) = s.library.item(id) else {
        return set_from_name(id).ok_or_else(|| bad(cmd, format!("`hardware`: unknown library item `{id}`")));
    };
    if rec.kind != ItemKind::Hardware || rec.folder != "Door hardware" {
        return Err(bad(cmd, format!("`hardware`: `{id}` is not a door hardware item")));
    }
    let base = if id.starts_with("hardware:") {
        Some(id)
    } else {
        [rec.of.as_deref(), Some(rec.source.as_str())].into_iter().flatten().find(|x| x.starts_with("hardware:"))
    };
    let mut hw = base.and_then(set_from_name).ok_or_else(|| bad(cmd, format!("`hardware`: `{id}` is not one of the door hardware sets")))?;
    if let Some(h) = &rec.hardware {
        hw.finish = h.finish.clone();
    }
    Ok(hw)
}

fn from_object(cmd: &str, m: &serde_json::Map<String, Value>) -> Result<DoorHardware> {
    for k in m.keys() {
        if !["handle", "function", "deadbolt", "hinges", "finish"].contains(&k.as_str()) {
            return Err(bad(cmd, format!("`hardware.{k}` is not a hardware field")));
        }
    }
    let word = |key: &str| -> Result<Option<&str>> {
        match m.get(key) {
            None => Ok(None),
            Some(Value::String(t)) => Ok(Some(t.trim())),
            Some(_) => Err(bad(cmd, format!("`hardware.{key}` must be a string"))),
        }
    };
    let mut hw = DoorHardware::default();
    if let Some(t) = word("handle")? {
        hw.handle = DoorHandle::parse(&t.to_ascii_lowercase())
            .ok_or_else(|| bad(cmd, format!("`hardware.handle` must be knob, lever, handleset or none; got `{t}`")))?;
    }
    if let Some(t) = word("function")? {
        hw.function = DoorFunction::parse(&t.to_ascii_lowercase())
            .ok_or_else(|| bad(cmd, format!("`hardware.function` must be passage, privacy, entry or dummy; got `{t}`")))?;
    }
    hw.deadbolt = match m.get("deadbolt") {
        None => hw.function == DoorFunction::Entry,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(bad(cmd, "`hardware.deadbolt` must be true or false")),
    };
    if let Some(v) = m.get("hinges") {
        let n = v.as_u64().ok_or_else(|| bad(cmd, "`hardware.hinges` must be a whole number from 2 to 5"))?;
        hw.hinges = u8::try_from(n)
            .ok()
            .filter(|n| (2..=5).contains(n))
            .ok_or_else(|| bad(cmd, format!("`hardware.hinges` must be a whole number from 2 to 5; got `{n}`")))?;
    }
    if let Some(t) = word("finish")? {
        hw.finish = t.to_ascii_lowercase();
    }
    Ok(hw)
}

/// Parse a `hardware` value: `null` is no hardware, an object or a library item id is a set. Anything
/// else, or a value `DoorHardware::validate` refuses, is an error naming the field.
pub fn parse_hardware(s: &Session, cmd: &str, v: &Value) -> Result<Option<DoorHardware>> {
    let hw = match v {
        Value::Null => return Ok(None),
        Value::Object(m) => from_object(cmd, m)?,
        Value::String(id) if !id.trim().is_empty() => from_item(s, cmd, id.trim())?,
        _ => return Err(bad(cmd, "`hardware` must be null, an object or a door hardware item id")),
    };
    hw.validate().map_err(|e| bad(cmd, format!("`hardware`: {e}")))?;
    Ok(Some(hw))
}

/// The JSON of a door's hardware.
pub(crate) fn hardware_json(h: &DoorHardware) -> Value {
    serde_json::json!({
        "handle": h.handle.key(),
        "function": h.function.key(),
        "deadbolt": h.deadbolt,
        "hinges": h.hinges,
        "finish": h.finish,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An object as the parser receives it.
    fn obj(v: Value) -> serde_json::Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    /// Every fixed set name the spec lists parses to its own words; a name that is not one of them
    /// (another category, a cabinet pull, a stray word) stands for nothing.
    #[test]
    fn set_names_map_their_words_to_a_set() {
        let sets = [
            ("hardware:door-passage-knob", DoorFunction::Passage, DoorHandle::Knob, false),
            ("hardware:door-passage-lever", DoorFunction::Passage, DoorHandle::Lever, false),
            ("hardware:door-privacy-knob", DoorFunction::Privacy, DoorHandle::Knob, false),
            ("hardware:door-privacy-lever", DoorFunction::Privacy, DoorHandle::Lever, false),
            ("hardware:door-entry-knob", DoorFunction::Entry, DoorHandle::Knob, true),
            ("hardware:door-entry-lever", DoorFunction::Entry, DoorHandle::Lever, true),
            ("hardware:door-entry-handleset", DoorFunction::Entry, DoorHandle::Handleset, true),
        ];
        for (name, function, handle, deadbolt) in sets {
            let hw = set_from_name(name).unwrap_or_default();
            assert_eq!((hw.function, hw.handle, hw.deadbolt), (function, handle, deadbolt), "{name}");
            assert_eq!(hw.finish, "satin-nickel", "{name}");
            assert_eq!(hw.hinges, 3, "{name}");
        }
        // A name of another category or with a word we do not know is not a set.
        for not_a_set in [
            "hardware:pull-bar-128",
            "hardware:cabinet-door-slab",
            "hardware:door-passage-roman",
            "hardware:door-passage-knob-deadbolt-extra",
            "door-passage-knob",
        ] {
            assert!(set_from_name(not_a_set).is_none(), "{not_a_set} is not a door hardware set");
        }
    }

    /// The object form: the defaults the spec states, the entry rule for the deadbolt, an explicit
    /// `deadbolt` winning over it, and a finish taken case-insensitively.
    #[test]
    fn object_defaults_follow_the_spec() {
        let plain = from_object("hardware", &obj(json!({}))).expect("an empty object is the defaults");
        assert_eq!((plain.handle, plain.function, plain.deadbolt, plain.hinges), (DoorHandle::Lever, DoorFunction::Passage, false, 3));
        assert_eq!(plain.finish, "satin-nickel");
        // An entry set carries a deadbolt ...
        let entry = from_object("hardware", &obj(json!({"function": "entry"}))).expect("entry");
        assert_eq!(entry.deadbolt, true);
        // ... unless the caller says otherwise.
        let no_bolt = from_object("hardware", &obj(json!({"function": "entry", "deadbolt": false}))).expect("entry, no deadbolt");
        assert_eq!(no_bolt.deadbolt, false);
        let with_bolt = from_object("hardware", &obj(json!({"function": "passage", "deadbolt": true}))).expect("passage, deadbolt");
        assert_eq!((with_bolt.function, with_bolt.deadbolt), (DoorFunction::Passage, true));
        // A finish is matched without its case.
        let brass = from_object("hardware", &obj(json!({"finish": "BRASS"}))).expect("finish");
        assert_eq!(brass.finish, "brass");
    }

    /// A hinge count outside 2..=5 is refused with a sentence naming the field: one too small, one
    /// too large, one that does not fit a `u8`, a negative, a float, a wrong type and `null`. The
    /// whole accepted range is accepted verbatim (decision 12: refused, never clamped).
    #[test]
    fn object_refuses_hinges_out_of_range() {
        for bad in [
            json!({"hinges": 1}),
            json!({"hinges": 0}),
            json!({"hinges": 6}),
            json!({"hinges": 256}),
            json!({"hinges": 1e20}),
            json!({"hinges": -1}),
            json!({"hinges": null}),
            json!({"hinges": "3"}),
        ] {
            let e = from_object("hardware", &obj(bad.clone())).expect_err(&format!("{bad}"));
            assert!(format!("{e}").contains("hinges"), "{bad}: {e}");
        }
        for n in 2..=5u64 {
            let hw = from_object("hardware", &obj(json!({"hinges": n}))).expect(&format!("hinges {n}"));
            assert_eq!(hw.hinges, n as u8, "hinges {n}");
        }
    }

    /// A blank item id, an array and a boolean are refused with a sentence naming `hardware`; none of
    /// them is silently read as "no hardware" (only `null` clears it).
    #[test]
    fn parse_refuses_blank_ids_and_odd_types() {
        let s = Session::new();
        for v in [json!(""), json!("   "), json!([]), json!(true), json!(5), json!({"finish": 5})] {
            let e = parse_hardware(&s, "hardware", &v).expect_err(&format!("{v}"));
            assert!(format!("{e}").contains("hardware"), "{v}: {e}");
        }
    }

    /// `hardware_json` and the parser are inverses: the JSON a door's set is written as can be given
    /// straight back to `door` or `opening.edit` and comes back as the same set.
    #[test]
    fn hardware_json_round_trips_through_the_parser() {
        let s = Session::new();
        let sets = [
            DoorHardware::default(),
            DoorHardware { function: DoorFunction::Entry, handle: DoorHandle::Handleset, deadbolt: true, hinges: 4, finish: "brass".into() },
            DoorHardware { function: DoorFunction::Passage, handle: DoorHandle::Lever, deadbolt: false, hinges: 2, finish: "black".into() },
        ];
        for h in sets {
            let back = parse_hardware(&s, "hardware", &hardware_json(&h)).expect("a set's JSON parses");
            let b = back.expect("a set is not cleared by its own JSON");
            assert_eq!(
                (b.handle, b.function, b.deadbolt, b.hinges, b.finish.as_str()),
                (h.handle, h.function, h.deadbolt, h.hinges, h.finish.as_str()),
                "{}",
                h.finish
            );
        }
    }

    /// Wrong types, an unknown field, an unknown word and a value `DoorHardware::validate` refuses
    /// are all refused with a sentence naming the field; nothing is clamped (decision 12).
    #[test]
    fn object_refusals_name_the_field() {
        for (bad, words) in [
            (json!({"hinges": 1}), "hinges"),
            (json!({"hinges": 6}), "hinges"),
            (json!({"hinges": true}), "hinges"),
            (json!({"handle": 5}), "handle"),
            (json!({"handle": "roman"}), "handle"),
            (json!({"function": "sliding"}), "function"),
            (json!({"function": 2}), "function"),
            (json!({"deadbolt": "yes"}), "deadbolt"),
            (json!({"finish": "gold"}), "finish"),
            (json!({"finish": 5}), "finish"),
            (json!({"colour": "brass"}), "hardware.colour"),
        ] {
            let e = from_object("hardware", &obj(bad.clone())).expect_err(&format!("{bad}"));
            assert!(format!("{e}").contains(words), "{bad}: {e}");
        }
    }
}
