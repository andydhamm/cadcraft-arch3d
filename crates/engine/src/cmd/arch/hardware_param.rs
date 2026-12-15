//! The `hardware` parameter of `door` and `opening.edit` (phase 30): `null` (none), an object
//! `{handle?, function?, deadbolt?, hinges?, finish?}`, or a library item id of a door hardware set.

use crate::cmd::bad;
use crate::{Result, Session};
use cadcraft_arch::library::ItemKind;
use cadcraft_doc::arch::{DoorFunction, DoorHandle, DoorHardware, HARDWARE_FINISHES};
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
    // A copy's own finish applies, but it goes through the same rule as a typed one.
    if let Some(h) = &rec.hardware {
        hw.finish = finish_key(cmd, &h.finish)?;
    }
    Ok(hw)
}

/// A finish word as the parser stores it: one of [`HARDWARE_FINISHES`], without its case. Anything
/// else is refused with a sentence naming the field and listing the accepted words (decision 12:
/// refused, never clamped).
fn finish_key(cmd: &str, word: &str) -> Result<String> {
    let lower = word.trim().to_ascii_lowercase();
    if HARDWARE_FINISHES.iter().any(|(n, _)| *n == lower) {
        Ok(lower)
    } else {
        let names = HARDWARE_FINISHES.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ");
        Err(bad(cmd, format!("`hardware.finish` must be one of {names}; got `{word}`")))
    }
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
        // A whole number written as a JSON float (`2.0`) is a whole number; a fraction, a
        // non-number and an out-of-range count are all refused with the same sentence.
        let whole = v.as_f64().filter(|n| n.is_finite() && n.fract() == 0.0).and_then(|n| i64::try_from(n as i128).ok());
        let n = whole.ok_or_else(|| bad(cmd, format!("`hardware.hinges` must be a whole number from 2 to 5; got `{v}`")))?;
        hw.hinges = u8::try_from(n)
            .ok()
            .filter(|n| (2..=5).contains(n))
            .ok_or_else(|| bad(cmd, format!("`hardware.hinges` must be a whole number from 2 to 5; got `{v}`")))?;
    }
    if let Some(t) = word("finish")? {
        hw.finish = finish_key(cmd, t)?;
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

    /// A fixed set name carries every member the spec gives it: the words it spells, and the
    /// defaults for the ones it does not (lever / passage / no deadbolt / 3 hinges / satin-nickel).
    /// An object naming only a finish keeps all of those too.
    #[test]
    fn a_set_name_and_a_finish_only_object_keep_every_other_default() {
        let set = set_from_name("hardware:door-passage-knob").expect("a set name");
        assert_eq!((set.handle, set.function, set.deadbolt, set.hinges), (DoorHandle::Knob, DoorFunction::Passage, false, 3));
        assert_eq!(set.finish, "satin-nickel", "the default finish");
        let only_finish = from_object("hardware", &obj(json!({"finish": "chrome"}))).expect("a finish only");
        assert_eq!(
            (only_finish.handle, only_finish.function, only_finish.deadbolt, only_finish.hinges),
            (DoorHandle::Lever, DoorFunction::Passage, false, 3)
        );
        assert_eq!(only_finish.finish, "chrome");
    }

    /// An item id is read without its surrounding whitespace, so a padded fixed set name is the set
    /// it names rather than "unknown library item".
    #[test]
    fn a_padded_set_item_id_is_the_set_it_names() {
        let s = Session::new();
        for (name, function, handle) in [
            ("  hardware:door-entry-handleset  ", DoorFunction::Entry, DoorHandle::Handleset),
            ("\thardware:door-privacy-lever\n", DoorFunction::Privacy, DoorHandle::Lever),
        ] {
            let hw = parse_hardware(&s, "hardware", &json!(name)).expect(name).expect("a set");
            assert_eq!((hw.function, hw.handle, hw.deadbolt), (function, handle, function == DoorFunction::Entry), "{name}");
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

    /// Every finish the design log lists is stored verbatim, in any case and with surrounding
    /// spaces; any other word — empty, a made-up one, a two-word one — is refused with a sentence
    /// naming the field, so the loose JSON path and the keyword path agree (decision 12: never clamp).
    #[test]
    fn hardware_finish_is_one_of_the_five_or_refused() {
        for (name, _) in HARDWARE_FINISHES.iter() {
            let plain = from_object("hardware", &obj(json!({"finish": name}))).expect(name);
            assert_eq!(plain.finish, *name);
            let loud = from_object("hardware", &obj(json!({"finish": &name.to_uppercase()}))).expect(name);
            assert_eq!(loud.finish, *name);
        }
        for other in ["gold", "brass-ish", "", " ", "  ", "satin nickel", "nickel", "steel", "brass2"] {
            let e = from_object("hardware", &obj(json!({"finish": other}))).expect_err(other);
            assert!(format!("{e}").contains("finish"), "{other}: {e}");
        }
        // An unknown finish changes nothing else: a set that is refused is refused as a whole.
        let e = from_object("hardware", &obj(json!({"function": "entry", "hinges": 5, "finish": "gold"}))).expect_err("gold");
        assert!(format!("{e}").contains("finish"), "{e}");
    }

    /// A hinge count written as a JSON number that is a whole number survives the round trip, and
    /// one with a fraction is refused with a sentence naming the field: never clamped, never
    /// truncated (decision 12).
    #[test]
    fn hinges_read_a_whole_float_and_refuse_a_fraction() {
        for n in [2.0f64, 3.0, 4.0, 5.0] {
            let hw = from_object("hardware", &obj(json!({"hinges": n}))).expect(&format!("{n}"));
            assert_eq!(hw.hinges, n as u8, "hinges {n}");
        }
        for n in [2.5f64, 3.1, 4.999] {
            let e = from_object("hardware", &obj(json!({"hinges": n}))).expect_err(&format!("{n}"));
            assert!(format!("{e}").contains("hinges"), "{n}: {e}");
        }
    }

    /// Words the parser accepts are trimmed and matched without their case, so the JSON path and the
    /// keyword path read `" KNOB "`, `"ENTRY"` and `"  BRASS  "` alike; an entry function still
    /// brings its deadbolt, and a fixed set name keeps the words it spells.
    #[test]
    fn hardware_words_are_trimmed_and_matched_without_their_case() {
        let s = Session::new();
        let hw = parse_hardware(&s, "door", &json!({ "handle": " KNOB ", "function": "ENTRY", "finish": "  BRASS  " }))
            .expect("trimmed words parse")
            .expect("a set");
        assert_eq!((hw.handle, hw.function, hw.deadbolt, hw.hinges, hw.finish.as_str()), (DoorHandle::Knob, DoorFunction::Entry, true, 3, "brass"));
        let set = parse_hardware(&s, "door", &json!("hardware:door-entry-handleset")).expect("a set name").expect("a set");
        assert_eq!((set.handle, set.function, set.deadbolt), (DoorHandle::Handleset, DoorFunction::Entry, true));
    }

    /// An id that is neither one of the fixed set names nor a record in the library is refused with a
    /// sentence naming `hardware`: it is never read as "no hardware", because only `null` clears a
    /// door's set (decision 12: refused, never clamped).
    #[test]
    fn an_unknown_item_id_is_refused_and_not_read_as_no_hardware() {
        let s = Session::new();
        assert!(parse_hardware(&s, "door", &json!(null)).expect("null is no hardware").is_none());
        for id in ["hardware:door-entry-dummy", "hardware:door-sliding-lever", "hardware:door-privacy-roman", "my-lever", "door-passage-knob"] {
            let e = parse_hardware(&s, "door", &json!(id)).expect_err(id);
            assert!(format!("{e}").contains("hardware"), "{id}: {e}");
        }
    }

    /// `hardware_json` and the parser agree on every finish: a set written out can be given straight
    /// back to `door` or `opening.edit`, so the JSON a door stores is always parseable (a round trip
    /// the fixed finishes could break once a new one joins the list).
    #[test]
    fn hardware_json_round_trips_for_every_finish() {
        let s = Session::new();
        for (name, _) in HARDWARE_FINISHES.iter() {
            let hw = DoorHardware { finish: (*name).to_string(), ..DoorHardware::default() };
            let back = parse_hardware(&s, "hardware", &hardware_json(&hw)).expect(name);
            assert_eq!(back.expect("a set is not cleared by its own JSON").finish, *name);
        }
    }

    /// The finish of a set is not a place for the other fields: a `finish` that is not a string, a
    /// number, a boolean or a nested object is refused, and an empty object stays the defaults (the
    /// satin-nickel lever of the spec), never an empty finish word.
    #[test]
    fn hardware_finish_keeps_the_default_when_it_is_not_a_word() {
        let plain = from_object("hardware", &obj(json!({}))).expect("the defaults");
        assert_eq!(plain.finish, "satin-nickel", "the default finish is the spec's");
        for bad in [json!({"finish": 5}), json!({"finish": true}), json!({"finish": []}), json!({"finish": {}})] {
            let e = from_object("hardware", &obj(bad.clone())).expect_err(&format!("{bad}"));
            assert!(format!("{e}").contains("finish"), "{bad}: {e}");
        }
    }

    /// A refusal of the finish lists every accepted word, so the reader can see what to type.
    #[test]
    fn hardware_finish_refusal_lists_every_finish() {
        let e = from_object("hardware", &obj(json!({"finish": "gold"}))).expect_err("gold");
        let text = format!("{e}");
        assert!(text.contains("finish"), "{text}");
        for (name, _) in HARDWARE_FINISHES.iter() {
            assert!(text.contains(name), "{text} must list {name}");
        }
    }

    /// A hinge count outside the range is refused with a sentence naming both the field and the
    /// count that was given (never clamped into the range).
    #[test]
    fn hardware_hinges_refusal_names_the_offending_count() {
        for n in [1u64, 6, 40] {
            let e = from_object("hardware", &obj(json!({"hinges": n}))).expect_err(&format!("{n}"));
            let text = format!("{e}");
            assert!(text.contains("hinges"), "{text}");
            assert!(text.contains(&n.to_string()), "{text} must name {n}");
        }
    }

    /// A finish is trimmed before it is matched, so surrounding spaces and case never matter; a
    /// word that is only whitespace is refused rather than stored as an empty finish.
    #[test]
    fn hardware_finish_is_trimmed_before_it_is_matched() {
        for raw in ["  brass  ", "\tBRASS\n", " Bronze "] {
            let hw = from_object("hardware", &obj(json!({"finish": raw}))).expect(raw);
            assert_eq!(hw.finish, raw.trim().to_ascii_lowercase(), "{raw}");
        }
        let e = from_object("hardware", &obj(json!({"finish": "   "}))).expect_err("blank");
        assert!(format!("{e}").contains("finish"), "{e}");
    }

    /// `hardware_json` writes exactly the five members the object form accepts, in a fixed set: a
    /// sixth member would make a stored set unparseable, and a missing one would silently take a
    /// default on the way back in.
    #[test]
    fn hardware_json_lists_exactly_the_five_members() {
        let h = DoorHardware { function: DoorFunction::Entry, handle: DoorHandle::Handleset, deadbolt: true, hinges: 5, finish: "brass".into() };
        let v = hardware_json(&h);
        let mut keys: Vec<&str> = v.as_object().expect("a set's JSON is an object").keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["deadbolt", "finish", "function", "handle", "hinges"]);
    }

    /// Every hinge count of the accepted range survives the round trip through `hardware_json` and
    /// `parse_hardware` unchanged (decision 12: the count is stored verbatim, never clamped).
    #[test]
    fn hinges_at_every_count_of_the_range_round_trip() {
        let s = Session::new();
        for n in 2..=5u8 {
            let hw = DoorHardware { hinges: n, ..DoorHardware::default() };
            let back = parse_hardware(&s, "hardware", &hardware_json(&hw)).expect(&format!("hinges {n}")).expect("a set is not cleared");
            assert_eq!(back.hinges, n);
        }
    }

    /// A member that is not a word, a nested object where a number belongs and a member this parser
    /// does not know are each refused with a sentence naming that member; none of them is read as a
    /// default (decision 12).
    #[test]
    fn object_refusals_name_a_nested_or_unknown_member() {
        for (bad, word) in [
            (json!({"function": {"a": "entry"}}), "function"),
            (json!({"hinges": {"n": 3}}), "hinges"),
            (json!({"deadbolt": {"yes": true}}), "deadbolt"),
            (json!({"handleset": true}), "handleset"),
            (json!({"Hardware": {"finish": "brass"}}), "Hardware"),
        ] {
            let e = from_object("hardware", &obj(bad.clone())).expect_err(&format!("{bad}"));
            assert!(format!("{e}").contains(word), "{bad}: {e}");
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

    /// A hinge count written as a JSON float is accepted only when it is a whole number inside the
    /// range; the refusal repeats the caller's value, so `2.0` stores 2 and `2.5` is refused.
    #[test]
    fn hardware_hinges_floats_are_whole_or_refused() {
        for n in [2.0f64, 3.0, 4.0, 5.0] {
            let hw = from_object("hardware", &obj(json!({"hinges": n}))).expect(&format!("{n}"));
            assert_eq!(hw.hinges, n as u8, "hinges {n}");
        }
        for n in [1.0f64, 2.5, 3.1, 5.5, 6.0, 1e20, -2.0] {
            let e = from_object("hardware", &obj(json!({"hinges": n}))).expect_err(&format!("{n}"));
            let text = format!("{e}");
            assert!(text.contains("hinges"), "{n}: {text}");
        }
    }

    /// A set name keeps the members it does not spell as the parser's defaults, and `hardware_json`
    /// writes the set without inventing a member the object parser would refuse.
    #[test]
    fn hardware_set_name_defaults_survive_the_json_round_trip() {
        let s = Session::new();
        let set = set_from_name("hardware:door-privacy-lever").expect("a privacy lever");
        assert_eq!(
            (set.handle, set.function, set.deadbolt, set.hinges, set.finish.as_str()),
            (DoorHandle::Lever, DoorFunction::Privacy, false, 3, "satin-nickel")
        );
        let back = parse_hardware(&s, "hardware", &hardware_json(&set)).expect("a set name round trips").expect("not cleared");
        assert_eq!(
            (back.handle, back.function, back.deadbolt, back.hinges, back.finish.as_str()),
            (DoorHandle::Lever, DoorFunction::Privacy, false, 3, "satin-nickel")
        );
    }

    /// A finish word is matched after trimming and lower-casing, and a refusal names the offending
    /// word without changing the other members that were given.
    #[test]
    fn hardware_finish_word_is_trimmed_and_refusals_name_the_word() {
        for raw in ["  BRASS  ", "\tChrome\n", " Black "] {
            let hw = from_object("hardware", &obj(json!({"finish": raw}))).expect(raw);
            assert_eq!(hw.finish, raw.trim().to_ascii_lowercase(), "{raw}");
        }
        let e = from_object("hardware", &obj(json!({"finish": "  gold  "}))).expect_err("gold");
        let text = format!("{e}");
        assert!(text.contains("finish"), "{text}");
        assert!(text.contains("gold"), "{text}");
    }

    /// An enormous finish word is refused with the same sentence as a short unknown one, so no
    /// caller can push an unbounded string into a drawing's hardware; padding around a real
    /// finish still parses (decision 12: refused, never clamped).
    #[test]
    fn a_huge_finish_word_is_refused_like_any_other() {
        let long = "a".repeat(100_000);
        let e = from_object("hardware", &obj(json!({"finish": long.clone()}))).expect_err("a huge finish");
        let text = format!("{e}");
        assert!(text.contains("finish"), "{text}");
        let padded = format!("   {}   ", HARDWARE_FINISHES[0].0);
        let hw = from_object("hardware", &obj(json!({"finish": padded}))).expect("a padded finish");
        assert_eq!(hw.finish, HARDWARE_FINISHES[0].0);
    }

    /// A set name with a stray or trailing separator, or only the category prefix, stands for no
    /// set: it is refused with a sentence naming `hardware`, never read as a default lever.
    #[test]
    fn malformed_set_names_are_refused() {
        let s = Session::new();
        for id in ["hardware:door-", "hardware:", "hardware:door-passage--knob", "hardware:door-passage-knob-", "hardware:door-entry-lever--"] {
            let e = parse_hardware(&s, "door", &json!(id)).expect_err(id);
            assert!(format!("{e}").contains("hardware"), "{id}: {e}");
        }
    }
}
