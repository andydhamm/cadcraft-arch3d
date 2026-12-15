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
        hw.hinges = u8::try_from(n).unwrap_or(u8::MAX);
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
