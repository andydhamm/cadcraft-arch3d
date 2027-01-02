use cadcraft_arch::opening::{project_to_wall, validate_placement};
use cadcraft_doc::ArchId;
use cadcraft_doc::arch::opening_type::{
    DoorOperation, DoorType, LeafKind, OpeningType, ParsedMark, Projection, WindowOperation, WindowType, canonical_style, door_mark, parse_mark,
    style_names, type_for_style, window_mark,
};
use cadcraft_doc::arch::{
    DoorFunction, DoorHandle, DoorHardware, Grille, HARDWARE_FINISHES, Opening, OpeningKind, OpeningTop, ShutterKind, Shutters, Swing, opening_label,
};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad, size_param, str_param};
use crate::grips::{ArchTarget, arch_id_from_handle};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Session};

fn parse_opening_id(s: &str) -> Result<ArchId, String> {
    let s = s.trim();
    let bytes = s.as_bytes();
    if bytes.len() < 2 || (bytes[0] != b'o' && bytes[0] != b'O') {
        return Err("opening id must be like `o0`".to_string());
    }
    let digits = &s[1..];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("opening id `{s}` is not of the form `o<n>`"));
    }
    let n = digits.parse::<u32>().map_err(|_| format!("opening id `{s}` is not a valid `o<n>`"))?;
    Ok(ArchId(n))
}

/// The style names a kind of opening offers, in table order.
fn valid_style_list(kind: OpeningKind) -> Vec<String> {
    style_names(kind).into_iter().map(String::from).collect()
}

/// A whole-number param (`leaves`, `sashes`, `styleNumber`); a null or absent key is `None`.
fn u8_param(p: &Value, key: &str) -> Result<Option<u8>, EngineError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v.as_u64().ok_or_else(|| bad("opening.edit", format!("`{key}` must be a whole number")))?;
            u8::try_from(n).map(Some).map_err(|_| bad("opening.edit", format!("`{key}` must be at most 255; got {n}")))
        }
    }
}

/// A finite number param (`projectionDepth`, `sideAngle`); a null or absent key is `None`.
fn number_param(p: &Value, key: &str) -> Result<Option<f64>, EngineError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v.as_f64().ok_or_else(|| bad("opening.edit", format!("`{key}` must be a number")))?;
            if !n.is_finite() {
                return Err(bad("opening.edit", format!("`{key}` must be finite")));
            }
            Ok(Some(n))
        }
    }
}

/// The operation names the type's kind offers, for a refusal.
fn operation_names(ty: &OpeningType) -> String {
    match ty {
        OpeningType::Window(_) => WindowOperation::ALL.iter().map(|o| o.name()).collect::<Vec<_>>().join(", "),
        _ => DoorOperation::ALL.iter().map(|o| o.name()).collect::<Vec<_>>().join(", "),
    }
}

/// The mark of a type, or `None` for a niche. A door mark carries its location, which no edit
/// changes, so the reply reads the mark of an interior door.
fn opening_mark(ty: &OpeningType) -> Option<String> {
    match ty {
        OpeningType::Door(d) => Some(door_mark(d, false)),
        OpeningType::Window(w) => Some(window_mark(w)),
        OpeningType::None => None,
    }
}

/// The `shutters` param: `None` when not given, `Some(None)` for `null` (take the pair away),
/// `Some(Some(..))` for the object. A wrong kind, a width that is not a number and a hardware
/// that is not a yes or no are refused here; whether the pair fits is `check`'s.
fn parse_shutters(p: &Value) -> Result<Option<Option<Shutters>>, EngineError> {
    const CMD: &str = "opening.edit";
    let Some(v) = p.get("shutters") else { return Ok(None) };
    if v.is_null() {
        return Ok(Some(None));
    }
    let Some(obj) = v.as_object() else {
        return Err(bad(
            CMD,
            "`shutters` must be null or an object like {\"kind\":\"louvred\",\"width\":0.6,\"material\":\"oak\",\"hardware\":true}",
        ));
    };
    let kind = match obj.get("kind").filter(|v| !v.is_null()) {
        None => ShutterKind::Louvred,
        Some(Value::String(raw)) => {
            ShutterKind::parse(raw).ok_or_else(|| bad(CMD, format!("`shutters.kind` must be louvred, panelled or boardAndBatten; got `{raw}`")))?
        }
        Some(_) => return Err(bad(CMD, "`shutters.kind` must be louvred, panelled or boardAndBatten")),
    };
    let width = match obj.get("width").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => {
            let n = v.as_f64().ok_or_else(|| bad(CMD, "`shutters.width` must be a number"))?;
            if !n.is_finite() {
                return Err(bad(CMD, "`shutters.width` must be finite"));
            }
            Some(n)
        }
    };
    let material = match obj.get("material").filter(|v| !v.is_null()) {
        None => None,
        Some(Value::String(raw)) => {
            let t = raw.trim();
            if t.is_empty() {
                return Err(bad(CMD, "`shutters.material` is empty"));
            }
            Some(t.to_string())
        }
        Some(_) => return Err(bad(CMD, "`shutters.material` must be a string")),
    };
    let hardware = match obj.get("hardware").filter(|v| !v.is_null()) {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(bad(CMD, "`shutters.hardware` must be true or false")),
    };
    Ok(Some(Some(Shutters { kind, width, material, hardware })))
}

/// The `windowBox` param: `None` when not given, `Some(None)` for `null` (take the box away),
/// `Some(Some((box, symbol)))` for the object, with the plant's symbol read from the library
/// when plants are given. A size that is not a number and an unknown or non-symbol plant
/// item are refused here; whether the box fits is `check`'s.
fn parse_window_box(
    s: &mut Session,
    p: &Value,
) -> Result<Option<Option<(cadcraft_doc::arch::WindowBox, Option<cadcraft_doc::arch::SymbolMesh>)>>, EngineError> {
    const CMD: &str = "opening.edit";
    let Some(v) = p.get("windowBox") else { return Ok(None) };
    if v.is_null() {
        return Ok(Some(None));
    }
    let Some(obj) = v.as_object() else {
        return Err(bad(
            CMD,
            "`windowBox` must be null or an object like {\"width\":1.26,\"depth\":0.2,\"height\":0.2,\"material\":\"oak\",\"plants\":{\"item\":\"plant-small\",\"count\":5}}; other plant models are listed by `library` (Plants)",
        ));
    };
    let size = |key: &str| -> Result<Option<f64>, EngineError> {
        match obj.get(key).filter(|v| !v.is_null()) {
            None => Ok(None),
            Some(v) => {
                let n = v.as_f64().ok_or_else(|| bad(CMD, format!("`windowBox.{key}` must be a number")))?;
                if !n.is_finite() {
                    return Err(bad(CMD, format!("`windowBox.{key}` must be finite")));
                }
                Ok(Some(n))
            }
        }
    };
    let material = match obj.get("material").filter(|v| !v.is_null()) {
        None => None,
        Some(Value::String(raw)) => {
            let t = raw.trim();
            if t.is_empty() {
                return Err(bad(CMD, "`windowBox.material` is empty"));
            }
            Some(t.to_string())
        }
        Some(_) => return Err(bad(CMD, "`windowBox.material` must be a string")),
    };
    let mut plants = None;
    let mut symbol = None;
    if let Some(pv) = obj.get("plants").filter(|v| !v.is_null()) {
        let Some(pobj) = pv.as_object() else {
            return Err(bad(
                CMD,
                "`windowBox.plants` must be null or an object like {\"item\":\"plant-small\",\"count\":5}; other plant models are listed by `library` (Plants)",
            ));
        };
        let item = match pobj.get("item").and_then(Value::as_str) {
            Some(raw) if !raw.trim().is_empty() => raw.trim().to_string(),
            _ => return Err(bad(CMD, "`windowBox.plants.item` must be a library item id")),
        };
        let count = match pobj.get("count").filter(|v| !v.is_null()) {
            None => 5,
            Some(v) => {
                let n = v.as_u64().ok_or_else(|| bad(CMD, "`windowBox.plants.count` must be a whole number"))?;
                usize::try_from(n).map_err(|_| bad(CMD, "`windowBox.plants.count` is too large"))?
            }
        };
        s.library.sync_io();
        let rec = crate::library::packs::item_of(s, &item).ok_or_else(|| bad(CMD, crate::library::packs::no_item(s, &item)))?;
        if rec.kind != cadcraft_arch::library::ItemKind::Symbol {
            return Err(bad(
                CMD,
                format!("`windowBox.plants.item` `{item}` is a {:?}, not a 3D model: a box plant comes from a library model", rec.kind),
            ));
        }
        let mesh = s.library.symbol(&item).map_err(|e| bad(CMD, format!("`windowBox.plants.item` `{item}`: {e}")))?;
        let key = mesh.key.clone();
        plants = Some(cadcraft_doc::arch::BoxPlants { item, symbol: key, count });
        symbol = Some(mesh);
    }
    Ok(Some(Some((
        cadcraft_doc::arch::WindowBox { width: size("width")?, depth: size("depth")?, height: size("height")?, material, plants },
        symbol,
    ))))
}

/// Apply `opening.edit`'s type params to an opening: the style first, then a mark, then the
/// fields one at a time; each refusal names the field it read.
///
/// A field changed without a `style` renames the style to the type's canonical name, so the
/// stored name always says what the opening is. `label` is free text and changes no type.
fn apply_type_params(edited: &mut Opening, p: &Value, style_given: bool) -> Result<(), EngineError> {
    const FIELDS: [&str; 8] = ["operation", "leaves", "leaf", "styleNumber", "projection", "sashes", "projectionDepth", "sideAngle"];

    let label = str_param(p, "label").map(str::trim).filter(|s| !s.is_empty());
    let mark = str_param(p, "mark").map(str::trim).filter(|s| !s.is_empty());
    let mark_given = mark.is_some();
    let fields = FIELDS.iter().any(|k| p.get(*k).is_some_and(|v| !v.is_null()));
    if label.is_none() && !mark_given && !fields {
        return Ok(());
    }
    if edited.kind == OpeningKind::Niche {
        return Err(bad("opening.edit", "a niche has no type to edit"));
    }

    let mut ty = edited.opening_type();
    if style_given {
        // A style change re-reads the table at the opening's current width.
        ty = type_for_style(edited.kind, &edited.style, edited.width).unwrap_or(ty);
    }

    if let Some(raw) = mark {
        let parsed = parse_mark(raw).map_err(|e| bad("opening.edit", e.to_string()))?;
        match parsed {
            ParsedMark::Door { ty: d, .. } => {
                if edited.kind == OpeningKind::Window {
                    return Err(bad("opening.edit", format!("`mark` {raw} is a door mark and this opening is a window")));
                }
                ty = OpeningType::Door(d);
            }
            ParsedMark::Window { ty: w, .. } => {
                if edited.kind != OpeningKind::Window {
                    return Err(bad("opening.edit", format!("`mark` {raw} is a window mark and this opening is not a window")));
                }
                ty = OpeningType::Window(WindowType { sashes_set: true, ..w });
            }
        }
    }

    if let Some(raw) = str_param(p, "operation") {
        let name = raw.trim().to_ascii_lowercase();
        let allowed = operation_names(&ty);
        ty = match ty {
            OpeningType::Window(mut w) => {
                w.set_operation(
                    WindowOperation::parse(&name).ok_or_else(|| bad("opening.edit", format!("`operation` must be one of {allowed}; got `{raw}`")))?,
                );
                OpeningType::Window(w)
            }
            OpeningType::Door(d) => OpeningType::Door(DoorType {
                operation: DoorOperation::parse(&name)
                    .ok_or_else(|| bad("opening.edit", format!("`operation` must be one of {allowed}; got `{raw}`")))?,
                ..d
            }),
            OpeningType::None => return Err(bad("opening.edit", "`operation` needs a door or a window type")),
        };
    }

    if let Some(n) = u8_param(p, "leaves")? {
        match &mut ty {
            OpeningType::Door(d) => {
                d.leaves = n;
                // A count the caller gave is theirs: a resize never re-panels a door.
                d.leaves_set = true;
            }
            _ => return Err(bad("opening.edit", "`leaves` belongs to a door")),
        }
    }

    if let Some(raw) = str_param(p, "leaf") {
        let name = raw.trim().to_ascii_lowercase();
        let allowed = LeafKind::ALL.iter().map(|l| l.name()).collect::<Vec<_>>().join(", ");
        match &mut ty {
            OpeningType::Door(d) => {
                d.leaf = LeafKind::parse(&name).ok_or_else(|| bad("opening.edit", format!("`leaf` must be one of {allowed}; got `{raw}`")))?;
            }
            _ => return Err(bad("opening.edit", "`leaf` belongs to a door")),
        }
    }

    if let Some(n) = u8_param(p, "styleNumber")? {
        match &mut ty {
            OpeningType::Door(d) => d.style_no = n,
            OpeningType::Window(w) => w.style_no = n,
            OpeningType::None => return Err(bad("opening.edit", "`styleNumber` needs a door or a window type")),
        }
    }

    if let Some(raw) = str_param(p, "projection") {
        let name = raw.trim().to_ascii_lowercase();
        let allowed = Projection::ALL.iter().map(|p| p.name()).collect::<Vec<_>>().join(", ");
        match &mut ty {
            OpeningType::Window(w) => {
                w.projection =
                    Projection::parse(&name).ok_or_else(|| bad("opening.edit", format!("`projection` must be one of {allowed}; got `{raw}`")))?;
            }
            _ => return Err(bad("opening.edit", "`projection` belongs to a window")),
        }
    }

    if let Some(n) = u8_param(p, "sashes")? {
        match &mut ty {
            OpeningType::Window(w) => w.set_sashes(n),
            _ => return Err(bad("opening.edit", "`sashes` belongs to a window")),
        }
    }

    if let Some(n) = number_param(p, "projectionDepth")? {
        match &mut ty {
            OpeningType::Window(w) => w.projection_depth = n,
            _ => return Err(bad("opening.edit", "`projectionDepth` belongs to a window")),
        }
    }

    if let Some(n) = number_param(p, "sideAngle")? {
        match &mut ty {
            OpeningType::Window(w) => w.side_angle = n,
            _ => return Err(bad("opening.edit", "`sideAngle` belongs to a window")),
        }
    }

    if let Some(label) = label {
        edited.label = Some(label.to_string());
    }
    // A label alone is free text: it reads the type and changes nothing, so no type is stored
    // and the style name stays what it was.
    if !fields && !mark_given {
        return Ok(());
    }
    match &ty {
        OpeningType::Door(d) => d.check().map_err(|e| bad("opening.edit", e.to_string()))?,
        OpeningType::Window(w) => w.check().map_err(|e| bad("opening.edit", e.to_string()))?,
        OpeningType::None => {}
    }
    edited.set_type(ty);
    if !style_given && (fields || mark_given) {
        edited.style = canonical_style(&ty).to_string();
    }
    Ok(())
}

/// Apply the hinge, the shape of the head and the trim, read as the commands that make an opening read them.
fn apply_shape_and_trim(edited: &mut Opening, p: &Value) -> Result<(), EngineError> {
    const CMD: &str = "opening.edit";
    let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
    if given("hinge") {
        if edited.kind != OpeningKind::Door {
            return Err(bad(CMD, "`hinge` belongs to a door"));
        }
        edited.hinge = super::opening::hinge_and_swing(CMD, p)?.0;
    }
    if given("sillSides") && edited.kind == OpeningKind::CasedOpening {
        return Err(bad(CMD, "a cased opening has no sill"));
    }
    if edited.kind == OpeningKind::Niche && ["topShape", "recessDepth", "casingWidth", "sillSides", "casingSides"].iter().any(|k| given(k)) {
        return Err(bad(CMD, "a niche has no head, frame or casing to edit"));
    }
    // The grille has forms of its own here.
    let mut own = p.clone();
    own.as_object_mut().map(|o| o.remove("grille"));
    super::opening::Trim::parse(CMD, edited.kind, &own)?.apply(edited);
    if given("recessDepth") {
        edited.recess = size_param(CMD, p, "recessDepth", true)?.unwrap_or(edited.recess);
    }
    if given("casingWidth") {
        edited.casing_width = size_param(CMD, p, "casingWidth", true)?.unwrap_or(edited.casing_width);
    }
    Ok(())
}

fn run_opening_edit(s: &mut Session, p: &Value) -> Result<Value, crate::EngineError> {
    const CMD: &str = "opening.edit";

    let id_value = p.get("id").and_then(Value::as_str).ok_or_else(|| bad(CMD, "`id` (string opening label) is required"))?;
    let id = parse_opening_id(id_value).map_err(|e| bad(CMD, e))?;

    let any_change = [
        "width",
        "height",
        "sill",
        "swing",
        "style",
        "grille",
        "hardware",
        "label",
        "mark",
        "operation",
        "leaves",
        "leaf",
        "styleNumber",
        "projection",
        "sashes",
        "projectionDepth",
        "sideAngle",
        "hinge",
        "topShape",
        "topRise",
        "roofOffset",
        "recessDepth",
        "casingWidth",
        "sillSides",
        "casingSides",
    ]
    .iter()
    .any(|k| p.get(k).is_some_and(|v| !v.is_null()));
    // `hardware: null`, `shutters: null` and `windowBox: null` clear their parts,
    // so their mere presence is a change.
    let hardware = p.get("hardware").map(|v| super::hardware_param::parse_hardware(s, CMD, v)).transpose()?;
    let shutters = parse_shutters(p)?;
    let window_box = parse_window_box(s, p)?;
    if !any_change && hardware.is_none() && shutters.is_none() && window_box.is_none() {
        return Err(bad(
            CMD,
            "`width`, `height`, `sill`, `swing`, `style`, `hinge`, `topShape`, `recessDepth`, `casingWidth`, `grille`, `hardware`, `shutters`, `windowBox`, a side or a type param is required",
        ));
    }

    let (mut edited, partner_edited) = {
        let d = s.doc()?;
        let idx = d.arch.opening_index(id).ok_or_else(|| bad(CMD, format!("unknown opening `{id_value}`")))?;
        let base = d.arch.openings.get(idx).cloned().ok_or_else(|| bad(CMD, format!("unknown opening `{id_value}`")))?;

        let width_before = base.width;
        let height_before = base.height;
        let width = match p.get("width") {
            None | Some(Value::Null) => width_before,
            Some(_) => size_param(CMD, p, "width", false)?.ok_or_else(|| bad(CMD, "`width` must be positive"))?,
        };
        let height = match p.get("height") {
            None | Some(Value::Null) => height_before,
            Some(_) => size_param(CMD, p, "height", false)?.ok_or_else(|| bad(CMD, "`height` must be positive"))?,
        };
        let sill = match p.get("sill") {
            None | Some(Value::Null) => base.sill,
            Some(_) => size_param(CMD, p, "sill", true)?.ok_or_else(|| bad(CMD, "`sill` must be zero or positive"))?,
        };

        let mut edited = base;
        edited.width = width;
        edited.height = height;
        edited.sill = sill;

        let style_given = str_param(p, "style").is_some();
        if style_given {
            let raw = str_param(p, "style").unwrap_or_default();
            let lower = raw.trim().to_ascii_lowercase();
            let valid = valid_style_list(edited.kind);
            if !valid.iter().any(|item| *item == lower) {
                return Err(bad(CMD, format!("`style` must be one of {} for {:?}; got `{raw}`", valid.join(", "), edited.kind)));
            }
            edited.style = lower;
        }

        if let Some(raw) = str_param(p, "swing") {
            let lower = raw.trim().to_ascii_lowercase();
            edited.swing = match lower.as_str() {
                "in" => Swing::In,
                "out" => Swing::Out,
                _ => return Err(bad(CMD, format!("`swing` must be `in` or `out`; got `{raw}`"))),
            };
        }

        apply_shape_and_trim(&mut edited, p)?;

        if let Some(v) = p.get("grille").filter(|v| !v.is_null()) {
            let grille = match v {
                Value::Object(obj) => {
                    let across = obj
                        .get("across")
                        .and_then(Value::as_u64)
                        .filter(|n| *n > 0 && *n <= u64::from(cadcraft_doc::arch::MAX_GRILLE_LITES))
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| bad(CMD, "`grille.across` must be an integer in 1..=64"))?;
                    let down = obj
                        .get("down")
                        .and_then(Value::as_u64)
                        .filter(|n| *n > 0 && *n <= u64::from(cadcraft_doc::arch::MAX_GRILLE_LITES))
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| bad(CMD, "`grille.down` must be an integer in 1..=64"))?;
                    let top_only = match obj.get("part").unwrap_or(&Value::String("whole".into())).as_str() {
                        Some("whole") | None => false,
                        Some("top") => true,
                        Some(_) => return Err(bad(CMD, "`grille.part` must be `whole` or `top`")),
                    };
                    Some(Grille { across, down, top_only, ..Default::default() })
                }
                Value::String(raw) => {
                    let lower = raw.trim().to_ascii_lowercase();
                    match lower.as_str() {
                        "plain" | "none" => None,
                        _ => return Err(bad(CMD, "`grille` must be null, an object like {\"across\":3,\"down\":3,\"part\":\"whole\"} or plain")),
                    }
                }
                _ => return Err(bad(CMD, "`grille` must be an object with across/down/part or null")),
            };
            edited.grille = grille;
        }

        // The type params run after the style and the size, so a style change re-reads the
        // table at the new width and the leaf counts follow it.
        apply_type_params(&mut edited, p, style_given)?;

        if let Some(h) = hardware {
            edited.hardware = h;
        }
        if edited.hardware.is_some() {
            cadcraft_arch::door_hardware::fits(&edited).map_err(|e| bad(CMD, format!("`hardware`: {e}")))?;
        }
        let dress_given = shutters.is_some() || window_box.is_some();
        if let Some(given) = shutters {
            edited.shutters = given;
        }
        // A corner window takes no shutters: say so, before the fit check speaks of wall ends.
        if edited.corner.is_some() && edited.shutters.is_some() {
            return Err(bad(CMD, format!("opening {} has shutters: take them off before joining at a corner", opening_label(id))));
        }
        // A pair that does not fit (wall end, neighbour, inside door, bay) refuses the whole
        // edit, however the pair got there: set, widened into, or moved by another param.
        if edited.shutters.is_some() {
            cadcraft_arch::shutters::check(&d.arch, &edited).map_err(|e| bad(CMD, e))?;
        }
        if let Some(given) = &window_box {
            edited.window_box = given.as_ref().map(|(b, _)| b.clone());
        }
        if edited.corner.is_some() && edited.window_box.is_some() {
            return Err(bad(CMD, format!("opening {} has a window box: take it off before joining at a corner", opening_label(id))));
        }
        if edited.window_box.is_some() {
            cadcraft_arch::window_box::check(&d.arch, &edited).map_err(|e| bad(CMD, e))?;
        }

        // A label or a set of hardware is not refused because the roof over the window has gone.
        let head = ["topShape", "topRise", "roofOffset", "width", "height", "sill", "offset"];
        if edited.top != OpeningTop::Square && head.iter().any(|k| p.get(*k).is_some_and(|v| !v.is_null())) {
            super::opening::validate_top(&d.arch, &mut edited).map_err(|e| bad(CMD, e))?;
        }

        let width_changed = (edited.width - width_before).abs() > 1e-9;
        let height_changed = (edited.height - height_before).abs() > 1e-9;
        if width_changed || height_changed {
            edited.rough_width = edited.width + 0.12;
            edited.rough_height = edited.height + 0.12;
        }

        let host = edited.host;
        let check_h = cadcraft_arch::opening::check_height(&d.arch, &edited);
        if edited.corner.is_none() {
            validate_placement(&d.arch, host, edited.offset, edited.width, edited.sill, check_h, edited.kind, &edited.opening_type(), Some(id))
                .map_err(|e| bad(CMD, e.to_string()))?;
        } else if let Some(wall) = d.arch.wall(host) {
            // A corner window's rough span runs to the mitre; only its head is checked here.
            if edited.sill + check_h > wall.height + 1e-9 {
                return Err(bad(CMD, format!("sill+height {} exceeds wall height {}", edited.sill + check_h, wall.height)));
            }
        }
        super::room::guard_door(&d.arch, &edited, CMD)?;

        // A corner window's height and sill are the pair's: both change, or neither
        // does. Its width stays its own, but every size or type change is checked
        // against the pair, so a width runs into the next opening or a style the
        // corner does not allow is refused whole.
        let partner_edited = if edited.corner.is_some() {
            let Some(corner) = edited.corner.as_ref().cloned() else { return Err(bad(CMD, "a corner window has no link")) };
            let Some(partner) = d.arch.opening(corner.other).cloned() else {
                return Err(bad(CMD, format!("corner partner {} is not there", opening_label(corner.other))));
            };
            let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
            let type_given = ["style", "mark", "operation", "leaves", "leaf", "styleNumber", "projection", "sashes", "projectionDepth", "sideAngle"]
                .iter()
                .any(|k| given(k));
            if !(given("height") || given("sill") || given("width") || type_given || dress_given) {
                None
            } else {
                let partner_height_before = partner.height;
                let mut partner = partner;
                if given("height") {
                    partner.height = edited.height;
                }
                if given("sill") {
                    partner.sill = edited.sill;
                }
                if (partner.height - partner_height_before).abs() > 1e-9 {
                    partner.rough_height = partner.height + 0.12;
                }
                cadcraft_arch::corner::validate_corner(&d.arch, &edited, &partner, corner.post).map_err(|e| bad(CMD, e.0))?;
                Some(partner)
            }
        } else {
            None
        };
        (edited, partner_edited)
    };

    let ty = edited.opening_type();
    let response = json!({
        "opening": opening_label(id),
        "width": edited.width,
        "height": edited.height,
        "sill": edited.sill,
        "style": edited.style,
        "swing": match edited.swing {
            Swing::In => "in",
            Swing::Out => "out",
        },
        "hinge": edited.hinge,
        "topShape": edited.top.name(),
        "topRise": edited.top_rise,
        "roofOffset": edited.roof_offset,
        "recessDepth": edited.recess,
        "casingWidth": edited.casing_width,
        "sillSides": edited.sill_sides.name(),
        "casingSides": edited.casing_sides.name(),
        "hardware": edited.hardware.as_ref().map_or(Value::Null, super::hardware_param::hardware_json),
        "shutters": edited.shutters.as_ref().map_or(Value::Null, |s| json!({
            "kind": s.kind.key(),
            "width": s.width,
            "material": s.material,
            "hardware": s.hardware,
        })),
        "windowBox": edited.window_box.as_ref().map_or(Value::Null, |b| json!({
            "width": b.width,
            "depth": b.depth,
            "height": b.height,
            "material": b.material,
            "plants": b.plants.as_ref().map(|p| json!({
                "item": p.item,
                "symbol": p.symbol,
                "count": p.count,
            })),
        })),
        "label": edited.label.clone().unwrap_or_default(),
        "mark": opening_mark(&ty).map_or(Value::Null, Value::String),
        "operation": match &ty {
            OpeningType::Door(d) => d.operation.name(),
            OpeningType::Window(w) => w.operation.name(),
            OpeningType::None => "",
        },
        "leaves": match &ty {
            OpeningType::Door(d) => json!(d.leaves),
            _ => Value::Null,
        },
        "sashes": match &ty {
            OpeningType::Window(w) => json!(w.sashes),
            _ => Value::Null,
        },
        "projection": match &ty {
            OpeningType::Window(w) => json!(w.projection.name()),
            _ => Value::Null,
        },
        "partner": edited.corner.as_ref().map_or(Value::Null, |c| Value::String(opening_label(c.other))),
    });

    let mut d = s.doc_mut()?;
    let idx = d.arch.opening_index(id).ok_or_else(|| bad(CMD, format!("unknown opening `{id_value}`")))?;
    if let Some(opening) = d.arch.openings.get_mut(idx) {
        *opening = edited;
    }
    if let Some(partner) = partner_edited {
        if let Some(idx) = d.arch.opening_index(partner.id) {
            if let Some(opening) = d.arch.openings.get_mut(idx) {
                *opening = partner;
            }
        }
    }
    // A widened corner window grows away from the corner.
    cadcraft_arch::corner::settle_corners(&mut d.arch);
    // The plant's model is shared through the drawing's symbols, kept once.
    if let Some(Some((_, Some(mesh)))) = &window_box {
        d.arch.symbols.insert_new(mesh.key.clone(), mesh.clone());
    }
    d.touch_arch();

    let mut out = response.as_object().cloned().unwrap_or_default();
    out.insert("revision".to_string(), serde_json::Value::from(d.arch_revision));
    Ok(Value::Object(out))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Width,
    Height,
    Sill,
    Swing,
    Style,
    /// The grille's first number, bars across.
    GrilleAcross,
    /// The grille's second number, bars down, holding the count already given across.
    GrilleDown(u32),
    /// The hardware menu: None, Passage, Privacy, Entry, Finish, Deadbolt or Hinges.
    HwFunction,
    /// The handle of the set, once its function is chosen.
    HwHandle(DoorFunction),
    /// The finish of the set.
    HwFinish,
    /// The hinge count of the set.
    HwHinges,
}

/// The hardware a door has now, or the defaults when it has none.
fn current_hardware(s: &Session, id: ArchId) -> DoorHardware {
    s.doc().ok().and_then(|d| d.arch.opening(id)?.hardware.clone()).unwrap_or_default()
}

/// The prompt line's account of a door's hardware.
fn hardware_summary(s: &Session, id: ArchId) -> String {
    match s.doc().ok().and_then(|d| d.arch.opening(id)?.hardware.clone()) {
        None => "none".to_string(),
        Some(h) => {
            let bolt = if h.deadbolt { ", deadbolt" } else { "" };
            format!("{} {}{bolt}, {} hinges, {}", h.function.key(), h.handle.key(), h.hinges, h.finish)
        }
    }
}

/// The bars a grille stage offers when the opening has no grille yet.
const DEFAULT_BARS: u32 = 2;

/// A grille count as typed: a whole number in the range `opening.edit` accepts.
/// Mirrors the JSON path in `run_opening_edit`, which allows `1..=MAX_GRILLE_LITES`
/// (inclusive) — the across count may be the maximum, the next stage then re-prompts.
fn parse_bars(text: &str) -> Option<u32> {
    let n = text.trim().parse::<u32>().ok()?;
    if n > 0 && n <= u32::from(cadcraft_doc::arch::MAX_GRILLE_LITES) { Some(n) } else { None }
}

/// A style value written as a prompt keyword (`single-hung` is `Single-hung`).
fn keyword_for(value: &str) -> String {
    let mut chars = value.chars();
    chars.next().map(|c| c.to_ascii_uppercase()).into_iter().chain(chars).collect()
}

#[derive(Default)]
struct OpeningEditM {
    target: Option<ArchId>,
    field: Option<Field>,
}

impl OpeningEditM {
    fn resolve_selection(s: &Session) -> Option<ArchId> {
        let mut ids = s.selection().into_iter().filter_map(|h| match arch_id_from_handle(h) {
            Some(ArchTarget::Opening(id)) => Some(id),
            _ => None,
        });
        let first = ids.next()?;
        if ids.next().is_none() { Some(first) } else { None }
    }

    fn pick_opening(s: &Session, pt: Vec2) -> Option<ArchId> {
        let d = s.doc().ok()?;
        let mut best: Option<(f64, ArchId)> = None;
        for opening in &d.arch.openings {
            let wall = d.arch.wall(opening.host)?;
            let dir = wall.end - wall.start;
            let dir_len = dir.len();
            if dir_len < 1e-9 {
                continue;
            }
            let proj = pt - wall.start;
            let along = proj.x * dir.x + proj.y * dir.y;
            let denom = dir_len * dir_len;
            let center = wall.start + dir * (along / denom);
            let offset = (center - pt).len();
            let along_delta = ((opening.offset + opening.width / 2.0) - (along / dir_len)).abs();
            if offset <= (wall.thickness * 0.65 + 0.25) && along_delta <= opening.width.max(0.6) * 0.75 + 0.25 {
                let score = offset + along_delta;
                if best.map_or(true, |(best_score, _)| score < best_score) {
                    best = Some((score, opening.id));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    fn value_for(&self, s: &Session, field: Field) -> Option<String> {
        let id = self.target?;
        let d = s.doc().ok()?;
        let opening = d.arch.opening(id)?;
        match field {
            Field::Width => Some(format!("{}", opening.width)),
            Field::Height => Some(format!("{}", opening.height)),
            Field::Sill => Some(format!("{}", opening.sill)),
            Field::Swing => Some(match opening.swing {
                Swing::In => "in".to_string(),
                Swing::Out => "out".to_string(),
            }),
            Field::Style => Some(opening.style.clone()),
            Field::GrilleAcross => Some(opening.grille.as_ref().map_or(DEFAULT_BARS, |g| g.across).to_string()),
            Field::GrilleDown(_) => Some(opening.grille.as_ref().map_or(DEFAULT_BARS, |g| g.down).to_string()),
            Field::HwFunction => Some(opening.hardware.as_ref().map_or_else(|| "None".to_string(), |h| keyword_for(h.function.key()))),
            Field::HwHandle(_) => Some(keyword_for(current_hardware(s, id).handle.key())),
            Field::HwFinish => Some(keyword_for(&current_hardware(s, id).finish)),
            Field::HwHinges => Some(current_hardware(s, id).hinges.to_string()),
        }
    }

    /// One answer at a hardware stage; each answer that changes the door is one `opening.edit`.
    fn hardware_input(&mut self, s: &mut Session, field: Field, input: Input) -> Result<Step, EngineError> {
        let Some(id) = self.target else {
            return Ok(Step::Continue);
        };
        let word = match input {
            Input::Keyword(k) => k,
            Input::Text(t) => t,
            Input::Enter => self.value_for(s, field).unwrap_or_default(),
            Input::Cancel => return Ok(Step::Cancel),
            _ => return Ok(Step::Continue),
        };
        let word = word.trim().to_ascii_lowercase();
        let refuse = |what: &str| EngineError::Other(format!("Choose {what}."));
        let mut next = current_hardware(s, id);
        match field {
            Field::HwFunction => {
                let function = match word.as_str() {
                    "none" => {
                        self.field = None;
                        s.execute("opening.edit", &json!({"id": opening_label(id), "hardware": null}))?;
                        return Ok(Step::Continue);
                    }
                    "finish" => return self.go(Field::HwFinish),
                    "hinges" => return self.go(Field::HwHinges),
                    "deadbolt" => {
                        next.deadbolt = !next.deadbolt;
                        self.field = None;
                        return self.set_hardware(s, id, &next);
                    }
                    other => DoorFunction::parse(other)
                        .filter(|f| *f != DoorFunction::Dummy)
                        .ok_or_else(|| refuse("None, Passage, Privacy, Entry, Finish, Deadbolt or Hinges"))?,
                };
                self.go(Field::HwHandle(function))
            }
            Field::HwHandle(function) => {
                let handle = DoorHandle::parse(&word).filter(|h| *h != DoorHandle::None).ok_or_else(|| refuse("Knob, Lever or Handleset"))?;
                let had_entry_bolt = next.function == DoorFunction::Entry;
                next.deadbolt = function == DoorFunction::Entry || (next.deadbolt && !had_entry_bolt);
                (next.function, next.handle) = (function, handle);
                self.field = None;
                self.set_hardware(s, id, &next)
            }
            Field::HwFinish => {
                if !HARDWARE_FINISHES.iter().any(|(n, _)| *n == word) {
                    return Err(refuse("a finish: Satin-nickel, Chrome, Brass, Bronze or Black"));
                }
                next.finish = word;
                self.field = None;
                self.set_hardware(s, id, &next)
            }
            Field::HwHinges => {
                next.hinges = word.parse::<u8>().ok().filter(|n| (2..=5).contains(n)).ok_or_else(|| refuse("2, 3, 4 or 5 hinges"))?;
                self.field = None;
                self.set_hardware(s, id, &next)
            }
            _ => Ok(Step::Continue),
        }
    }

    /// Move to the next stage.
    fn go(&mut self, field: Field) -> Result<Step, EngineError> {
        self.field = Some(field);
        Ok(Step::Continue)
    }

    /// Set the door's hardware with one `opening.edit`.
    fn set_hardware(&mut self, s: &mut Session, id: ArchId, hw: &DoorHardware) -> Result<Step, EngineError> {
        s.execute("opening.edit", &json!({"id": opening_label(id), "hardware": super::hardware_param::hardware_json(hw)}))?;
        Ok(Step::Continue)
    }

    /// One input at either grille stage. A refused number leaves the stage in place, so the session
    /// asks again.
    fn grille_input(&mut self, s: &mut Session, field: Field, input: Input) -> Result<Step, EngineError> {
        let Some(id) = self.target else {
            return Ok(Step::Continue);
        };
        let typed = match input {
            Input::Text(text) => {
                let trimmed = text.trim().to_string();
                if trimmed.is_empty() {
                    return Err(EngineError::Other("Enter a whole number of bars.".to_string()));
                }
                if field == Field::GrilleAcross && trimmed.eq_ignore_ascii_case("none") {
                    self.field = None;
                    s.execute("opening.edit", &json!({"id": opening_label(id), "grille": "none"}))?;
                    return Ok(Step::Continue);
                }
                trimmed
            }
            Input::Enter => self.value_for(s, field).unwrap_or_default(),
            Input::Keyword(k) if field == Field::GrilleAcross && k.eq_ignore_ascii_case("none") => {
                self.field = None;
                s.execute("opening.edit", &json!({"id": opening_label(id), "grille": "none"}))?;
                return Ok(Step::Continue);
            }
            Input::Cancel => return Ok(Step::Cancel),
            _ => return Ok(Step::Continue),
        };
        let bars = parse_bars(&typed).ok_or_else(|| EngineError::Other("Enter a whole number of bars.".to_string()))?;
        let Field::GrilleDown(across) = field else {
            self.field = Some(Field::GrilleDown(bars));
            return Ok(Step::Continue);
        };
        self.field = None;
        let top_only = s.doc()?.arch.opening(id).and_then(|o| o.grille.as_ref()).is_some_and(|g| g.top_only);
        let part = if top_only { "top" } else { "whole" };
        s.execute("opening.edit", &json!({"id": opening_label(id), "grille": {"across": across, "down": bars, "part": part}}))?;
        Ok(Step::Continue)
    }

    fn apply_value(&mut self, s: &mut Session, field: Field, value: &str) -> Result<Step, crate::EngineError> {
        let Some(id) = self.target else {
            return Ok(Step::Continue);
        };
        let mut params = serde_json::Map::new();
        params.insert("id".to_string(), json!(opening_label(id)));
        match field {
            Field::Width => {
                let width = value.trim().parse::<f64>().map_err(|_| bad("opening.edit", "`width` must be a number"))?;
                if !width.is_finite() {
                    return Err(bad("opening.edit", "`width` must be finite"));
                }
                params.insert("width".to_string(), json!(width));
            }
            Field::Height => {
                let height = value.trim().parse::<f64>().map_err(|_| bad("opening.edit", "`height` must be a number"))?;
                if !height.is_finite() {
                    return Err(bad("opening.edit", "`height` must be finite"));
                }
                params.insert("height".to_string(), json!(height));
            }
            Field::Sill => {
                let sill = value.trim().parse::<f64>().map_err(|_| bad("opening.edit", "`sill` must be a number"))?;
                if !sill.is_finite() {
                    return Err(bad("opening.edit", "`sill` must be finite"));
                }
                params.insert("sill".to_string(), json!(sill));
            }
            Field::Swing => {
                let lower = value.trim().to_ascii_lowercase();
                if !matches!(lower.as_str(), "in" | "out") {
                    return Err(bad("opening.edit", "`swing` must be `in` or `out`"));
                }
                params.insert("swing".to_string(), json!(lower));
            }
            Field::Style => {
                let style = value.trim();
                params.insert("style".to_string(), json!(style.to_string()));
            }
            // The grille stages run the command themselves (`grille_input`).
            Field::GrilleAcross | Field::GrilleDown(_) => return Ok(Step::Continue),
            // The hardware stages run the command themselves (`hardware_input`).
            Field::HwFunction | Field::HwHandle(_) | Field::HwFinish | Field::HwHinges => return Ok(Step::Continue),
        }
        s.execute("opening.edit", &Value::Object(params)).map(|_| Step::Continue)
    }
}

impl Interactive for OpeningEditM {
    fn name(&self) -> &'static str {
        "opening.edit"
    }

    fn begin(&mut self, s: &mut Session) -> Result<Step, crate::EngineError> {
        self.target = Self::resolve_selection(s);
        Ok(Step::Continue)
    }

    fn prompt(&self, s: &Session) -> Prompt {
        if let Some(field) = self.field {
            let default = self.value_for(s, field).unwrap_or_default();
            // A prompt with keywords has no colon of its own: the display adds one after them.
            let prompt = match field {
                Field::Width => Prompt::new("Specify width:", Accept::TEXT),
                Field::Height => Prompt::new("Specify height:", Accept::TEXT),
                Field::Sill => Prompt::new("Specify sill:", Accept::TEXT),
                Field::Swing => Prompt::new("Specify swing", Accept::TEXT).kw(&["In", "Out"]),
                Field::Style => {
                    let kind = self.target.and_then(|id| s.doc().ok()?.arch.opening(id).map(|o| o.kind));
                    let styles: Vec<String> = match kind {
                        Some(kind) => valid_style_list(kind),
                        None => Vec::new(),
                    };
                    Prompt::new("Specify style", Accept::TEXT).kw(&styles.iter().map(String::as_str).collect::<Vec<_>>())
                }
                Field::GrilleAcross => Prompt::new("Grille bars across", Accept::NUMBER).kw(&["None"]),
                Field::GrilleDown(_) => Prompt::new("Grille bars down", Accept::NUMBER),
                Field::HwFunction => {
                    let now = self.target.map(|id| hardware_summary(s, id)).unwrap_or_default();
                    Prompt::new(format!("Hardware ({now})"), Accept::TEXT)
                        .kw(&["None", "Passage", "Privacy", "Entry", "Finish", "Deadbolt", "Hinges"])
                }
                Field::HwHandle(_) => Prompt::new("Specify handle", Accept::TEXT).kw(&["Knob", "Lever", "Handleset"]),
                Field::HwFinish => Prompt::new("Specify finish", Accept::TEXT).kw(&["Satin-nickel", "Chrome", "Brass", "Bronze", "Black"]),
                Field::HwHinges => Prompt::new("Specify hinges", Accept::TEXT).kw(&["2", "3", "4", "5"]),
            };
            return prompt.default(default);
        }
        if let Some(id) = self.target {
            let message = format!("Edit opening {}:", opening_label(id));
            let is_window = match s.doc().ok().and_then(|d| d.arch.opening(id)) {
                None => true,
                Some(o) => o.kind == OpeningKind::Window,
            };
            let hinged_door = s.doc().ok().and_then(|d| d.arch.opening(id)).is_some_and(|o| cadcraft_arch::door_hardware::fits(o).is_ok());
            let mut keywords: Vec<&'static str> = if is_window {
                vec!["Width", "Height", "Sill", "Swing", "Style", "Grille"]
            } else {
                vec!["Width", "Height", "Sill", "Swing", "Style"]
            };
            if hinged_door {
                keywords.push("Hardware");
            }
            return Prompt::new(message, Accept::POINT).kw(&keywords);
        }
        Prompt::new("Select an opening:", Accept::POINT)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step, crate::EngineError> {
        if let Some(field @ (Field::GrilleAcross | Field::GrilleDown(_))) = self.field {
            return self.grille_input(s, field, i);
        }
        if let Some(field @ (Field::HwFunction | Field::HwHandle(_) | Field::HwFinish | Field::HwHinges)) = self.field {
            return self.hardware_input(s, field, i);
        }
        match i {
            Input::Pick(handles) => {
                for h in &handles {
                    if let Some(ArchTarget::Opening(id)) = arch_id_from_handle(*h) {
                        self.target = Some(id);
                        return Ok(Step::Continue);
                    }
                }
                Ok(Step::Continue)
            }
            Input::Point(pt) if self.target.is_none() => {
                self.target = Self::pick_opening(s, pt);
                Ok(Step::Continue)
            }
            Input::Keyword(k) if self.field.is_none() => {
                let lower = k.trim().to_ascii_lowercase();
                let field = match lower.as_str() {
                    "width" => Some(Field::Width),
                    "height" => Some(Field::Height),
                    "sill" => Some(Field::Sill),
                    "swing" => Some(Field::Swing),
                    "style" => Some(Field::Style),
                    "hardware" => self
                        .target
                        .and_then(|id| s.doc().ok()?.arch.opening(id))
                        .and_then(|o| cadcraft_arch::door_hardware::fits(o).is_ok().then_some(Field::HwFunction)),
                    "grille" => self
                        .target
                        .and_then(|id| s.doc().ok()?.arch.opening(id))
                        .and_then(|o| (o.kind == OpeningKind::Window).then(|| Field::GrilleAcross)),
                    _ => None,
                };
                if let Some(f) = field {
                    self.field = Some(f);
                }
                Ok(Step::Continue)
            }
            Input::Keyword(k) => match self.field {
                Some(field @ (Field::Swing | Field::Style)) => {
                    self.field = None;
                    self.apply_value(s, field, &k)
                }
                _ => Ok(Step::Continue),
            },
            Input::Text(txt) if self.field.is_some() => {
                let Some(field) = self.field.take() else { return Ok(Step::Continue) };
                let value = txt.trim();
                if value.is_empty() {
                    let v = match self.value_for(s, field) {
                        Some(v) => v,
                        None => return Ok(Step::Continue),
                    };
                    return self.apply_value(s, field, &v);
                }
                self.apply_value(s, field, value)
            }
            Input::Enter if self.field.is_some() => {
                let Some(field) = self.field.take() else { return Ok(Step::Continue) };
                let value = match self.value_for(s, field) {
                    Some(v) => v,
                    None => return Ok(Step::Continue),
                };
                self.apply_value(s, field, &value)
            }
            Input::Enter => Ok(Step::Done),
            Input::Cancel => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("opening.edit", "Edit Opening", run_opening_edit)
            .menu(&["Architecture", "Doors and Windows", "Edit Opening"])
            .interactive(|_| Ok(Box::new(OpeningEditM::default()))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EngineError;
    use crate::prompt::Input;
    use serde_json::json;

    fn with_wall() -> Session {
        let mut s = Session::new();
        let _ = s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).unwrap();
        s
    }

    fn with_door() -> Session {
        let mut s = with_wall();
        let _ = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1})).unwrap();
        s
    }

    fn with_window() -> Session {
        let mut s = with_wall();
        let _ = s.execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 1.2, "height": 1.2, "style": "single-hung"})).unwrap();
        s
    }

    #[test]
    fn edit_opening_tool_uses_the_selected_opening() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let result = s.start("opening.edit");
        assert!(result.is_ok());
        assert!(s.current_prompt().is_some());
        let width_prompt = s.current_prompt().unwrap();
        assert!(width_prompt.keywords.iter().any(|k| k == "Width"));
    }

    #[test]
    fn edit_opening_tool_asks_for_a_pick_when_nothing_is_selected() {
        let mut s = with_window();
        assert!(s.start("opening.edit").is_ok());
        let prompt = s.current_prompt().unwrap();
        assert_eq!(prompt.message, "Select an opening:");
    }

    #[test]
    fn edit_opening_tool_keywords_change_one_field_each() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        let prompt = s.current_prompt().unwrap();
        assert!(prompt.keywords.contains(&"Width".to_string()));
        assert!(prompt.keywords.contains(&"Height".to_string()));
        assert!(prompt.keywords.contains(&"Sill".to_string()));
        assert!(prompt.keywords.contains(&"Swing".to_string()));
        assert!(prompt.keywords.contains(&"Style".to_string()));
        assert!(prompt.keywords.contains(&"Grille".to_string()));
    }

    #[test]
    fn edit_opening_without_params_is_still_refused_from_json() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"id": "o0"})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
    }

    #[test]
    fn edit_width_regrows_the_rough_opening() {
        let mut s = with_window();
        let r = s.execute("opening.edit", &json!({"id": "o0", "width": 1.5})).unwrap();
        assert_eq!(r["opening"], json!("o0"));
        assert_eq!(r["width"], json!(1.5));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.rough_width - 1.62).abs() < 1e-9, "rough width {} != 1.62", opening.rough_width);
        assert!((opening.rough_height - 1.32).abs() < 1e-9, "rough height {} != 1.32", opening.rough_height);
    }

    #[test]
    fn edit_is_revalidated_on_the_wall() {
        let mut s = with_door();
        let before = s.doc().unwrap().arch.openings[0].clone();
        let err = s.execute("opening.edit", &json!({"id": "o0", "width": 8.0})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        assert_eq!(s.doc().unwrap().arch.openings[0], before);
    }

    #[test]
    fn edit_refusals_change_nothing() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.openings[0].clone();
        let err = s.execute("opening.edit", &json!({"id": "o0", "style": "hinged"})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        assert_eq!(s.doc().unwrap().arch.openings[0], before);

        let mut s2 = with_window();
        let err = s2.execute("opening.edit", &json!({"id": "o0", "style": "single-hung"})).unwrap();
        assert_eq!(err["style"], json!("single-hung"));

        let mut s3 = with_door();
        assert!(s3.execute("opening.edit", &json!({"width": 1.2})).is_err());
        assert_eq!(s3.doc().unwrap().arch.openings.len(), 1);
    }

    #[test]
    fn edit_is_one_undo_step() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.openings[0].clone();
        let _ = s.execute("opening.edit", &json!({"id": "o0", "width": 1.5})).unwrap();
        assert_ne!(s.doc().unwrap().arch.openings[0], before);
        assert_eq!(s.undo().unwrap(), Some("Edit Opening".to_string()));
        assert_eq!(s.doc().unwrap().arch.openings[0], before);
    }

    #[test]
    fn edit_needs_a_key() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"width": 1.5})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
    }

    /// What `door` and `window` set and an edit could not: the hinge, the head, the recess, the casing and the sides.
    #[test]
    fn edit_changes_all_that_a_new_opening_is_given() {
        let read = |s: &mut Session| s.execute("arch.inspect", &json!({"openings": true})).unwrap()["openings"][0].clone();
        let mut s = with_door();
        s.execute("opening.edit", &json!({"id": "o0", "hinge": "right", "recessDepth": 0.05, "casingWidth": 0.12, "casingSides": "both"})).unwrap();
        let o = read(&mut s);
        assert_eq!((&o["hinge"], &o["recessDepth"], &o["casingSides"]), (&json!("right"), &json!(0.05), &json!("both")), "{o}");
        assert_eq!(s.doc().unwrap().arch.openings[0].casing_width, 0.12);
        assert!(s.execute("opening.edit", &json!({"id": "o0", "topShape": "round"})).is_err(), "a door has no head to shape");

        let mut s = with_window();
        s.execute("opening.edit", &json!({"id": "o0", "topShape": "segment", "topRise": 0.2, "sillSides": "none"})).unwrap();
        let o = read(&mut s);
        assert_eq!((&o["topShape"], &o["topRise"], &o["sillSides"]), (&json!("segment"), &json!(0.2), &json!("none")), "{o}");
        for p in
            [json!({"topRise": 5}), json!({"hinge": "left"}), json!({"topShape": "roof"}), json!({"recessDepth": -1}), json!({"casingSides": "up"})]
        {
            let mut call = json!({"id": "o0"});
            call.as_object_mut().unwrap().extend(p.as_object().unwrap().clone());
            assert!(s.execute("opening.edit", &call).is_err(), "{p}");
            assert_eq!(read(&mut s), o, "{p}");
        }
        // A window under a roof that has gone can still be named.
        s.doc_mut().unwrap().arch.openings[0].top = OpeningTop::Roof;
        let height = read(&mut s)["height"].clone();
        s.execute("opening.edit", &json!({"id": "o0", "sillSides": "both"})).unwrap();
        assert_eq!(read(&mut s)["height"], height);
        assert!(s.execute("opening.edit", &json!({"id": "o0", "roofOffset": 0.3})).is_err());
    }

    #[test]
    fn edit_style_follows_the_kind_whitelist() {
        let mut s = with_window();
        let r = s.execute("opening.edit", &json!({"id": "o0", "style": "Single-Hung"})).unwrap();
        assert_eq!(r["style"], json!("single-hung"));

        let mut s2 = with_door();
        let err = s2.execute("opening.edit", &json!({"id": "o0", "style": "casement"})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        assert_eq!(s2.doc().unwrap().arch.openings[0].style, "hinged");
    }

    #[test]
    fn edit_unknown_opening_id_is_refused() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"id": "o99", "width": 1.5})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        assert_eq!(s.doc().unwrap().arch.openings.len(), 1);
    }

    #[test]
    fn edit_bad_id_format_is_refused() {
        let mut s = with_window();
        for id in ["x0", "o", "o1a", "0", "o-1", ""] {
            let err = s.execute("opening.edit", &json!({"id": id, "width": 1.5})).unwrap_err();
            assert!(matches!(err, EngineError::BadParams { .. }), "id `{id}` should be refused");
        }
        assert_eq!(s.doc().unwrap().arch.openings.len(), 1);
    }

    #[test]
    fn edit_multiple_keys_at_once() {
        let mut s = with_window();
        let r = s.execute("opening.edit", &json!({"id": "o0", "width": 1.5, "height": 1.0, "sill": 1.2, "style": "casement"})).unwrap();
        assert_eq!(r["width"], json!(1.5));
        assert_eq!(r["height"], json!(1.0));
        assert_eq!(r["sill"], json!(1.2));
        assert_eq!(r["style"], json!("casement"));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.5).abs() < 1e-9);
        assert!((opening.height - 1.0).abs() < 1e-9);
        assert!((opening.sill - 1.2).abs() < 1e-9);
        assert_eq!(opening.style, "casement");
        assert!((opening.rough_width - 1.62).abs() < 1e-9);
        assert!((opening.rough_height - 1.12).abs() < 1e-9);
    }

    #[test]
    fn edit_null_values_treated_as_not_provided() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"id": "o0", "width": null})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.2).abs() < 1e-9, "width should be unchanged");
    }

    #[test]
    fn edit_non_numeric_width_is_refused() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"id": "o0", "width": "abc"})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.2).abs() < 1e-9, "width should be unchanged");
    }

    #[test]
    fn edit_sill_only_keeps_rough_dimensions() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
        let _ = s.execute("opening.edit", &json!({"id": "o0", "sill": 1.4})).unwrap();
        let after = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((after.sill - 1.4).abs() < 1e-9);
        assert!((after.rough_width - before.rough_width).abs() < 1e-9, "rough_width should be unchanged");
        assert!((after.rough_height - before.rough_height).abs() < 1e-9, "rough_height should be unchanged");
    }

    #[test]
    fn edit_style_only_keeps_rough_dimensions() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
        let _ = s.execute("opening.edit", &json!({"id": "o0", "style": "casement"})).unwrap();
        let after = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(after.style, "casement");
        assert!((after.rough_width - before.rough_width).abs() < 1e-9, "rough_width should be unchanged");
        assert!((after.rough_height - before.rough_height).abs() < 1e-9, "rough_height should be unchanged");
    }

    #[test]
    fn edit_zero_width_is_refused() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"id": "o0", "width": 0.0})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.2).abs() < 1e-9, "width should be unchanged");
    }

    #[test]
    fn edit_negative_sill_is_refused() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"id": "o0", "sill": -0.1})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.sill - 0.9).abs() < 1e-9, "sill should be unchanged");
    }

    #[test]
    fn edit_reply_includes_revision() {
        let mut s = with_window();
        let r = s.execute("opening.edit", &json!({"id": "o0", "width": 1.5})).unwrap();
        let rev = r["revision"].as_u64().expect("revision should be a number");
        let d = s.doc().unwrap();
        assert_eq!(rev, d.arch_revision, "revision in response should match doc revision");
    }

    /// A door (non‑window) must not offer the `Grille` field; only windows do.
    #[test]
    fn edit_opening_door_prompt_has_no_grille() {
        let mut s = with_door();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        let prompt = s.current_prompt().unwrap();
        assert_eq!(prompt.message, "Edit opening o0:");
        assert!(prompt.keywords.contains(&"Width".to_string()));
        assert!(prompt.keywords.contains(&"Style".to_string()));
        assert!(!prompt.keywords.contains(&"Grille".to_string()), "a door prompt must not offer Grille");
        let mut w = with_window();
        w.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        w.start("opening.edit").unwrap();
        assert!(w.current_prompt().unwrap().keywords.contains(&"Grille".to_string()), "a window prompt must offer Grille");
    }

    /// More than one opening in the selection means the tool falls back to
    /// asking for a click instead of auto‑starting.
    #[test]
    fn edit_opening_two_openings_asks_for_pick() {
        let mut s = with_door();
        let _ = s.execute("window", &json!({"wall": "w0", "offset": 7.0, "width": 1.0, "height": 1.0})).unwrap();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0)), cadcraft_doc::arch::opening_handle(ArchId(1))]);
        s.start("opening.edit").unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Select an opening:");
    }

    /// With nothing selected, a plan click on an opening starts the tool on it.
    #[test]
    fn edit_opening_point_pick_selects_opening() {
        let mut s = with_door();
        s.start("opening.edit").unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Select an opening:");
        // The door's centre is at offset = 3.0 on wall w0 ((0,0) -> (10,0)).
        s.input(Input::Point(cadcraft_geom::Vec2::new(3.0, 0.0)));
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:");
        assert!(s.current_prompt().unwrap().keywords.contains(&"Width".to_string()));
        assert!(!s.current_prompt().unwrap().keywords.contains(&"Grille".to_string()), "picking a door must not offer Grille");
    }

    /// A raw pick of an opening's handle also starts the tool on it.
    #[test]
    fn edit_opening_pick_handle_starts_on_opening() {
        let mut s = with_door();
        s.start("opening.edit").unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Select an opening:");
        s.input(Input::Pick(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]));
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:");
    }

    /// A door's prompt never offers Grille, and so a raw `Grille` keyword is refused on a door:
    /// the tool stays at its main prompt and no grille is set. This pins the window-only invariant
    /// at the *input* side, not just at the prompt.
    #[test]
    fn door_refuses_the_grille_keyword() {
        let mut s = with_door();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Grille".to_string())).unwrap();
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!(opening.grille.is_none(), "a door must never carry a grille");
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:", "the tool must stay on the main prompt");
        assert!(!s.current_prompt().unwrap().message.contains("Grille bars across"), "must not enter the grille stages");
        assert!(!s.current_prompt().unwrap().message.contains("Specify swing"), "still at the main prompt");
    }

    /// A refused count leaves an *existing* grille — including its `top` part — untouched.
    /// (The existing `a_grille_count…` test only exercises refusals while no grille is set.)
    #[test]
    fn a_refused_count_preserves_an_existing_grille() {
        let mut s = with_window();
        let before_grille = Some(Grille { across: 4, down: 3, top_only: true, ..Default::default() });
        s.execute("opening.edit", &json!({"id": "o0", "grille": {"across": 4, "down": 3, "part": "top"}})).unwrap();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Grille".to_string())).unwrap();
        for refused in ["two", "2.5", "0", "-1", "NaN", "{\"across\":2}", "99999999999999999999", ""] {
            let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
            s.input(Input::Text(refused.to_string())).unwrap();
            let after = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
            assert_eq!(after.grille, before_grille, "`{refused}` must change nothing");
            assert_eq!(after, before, "`{refused}` must change nothing");
            assert_eq!(s.current_prompt().unwrap().message, "Grille bars across", "`{refused}` must re-prompt the same stage");
        }
        assert_eq!(grille(&s).as_ref().map(|g| (g.across, g.down, g.top_only)), Some((4, 3, true)), "the top grille must survive all refusals");
    }

    /// The `None` keyword clears a pre-existing `top` grille and undo restores exactly that
    /// grille (across, down *and* top_only), proving the tool path runs the same params the JSON
    /// command takes for "no grille".
    #[test]
    fn the_none_keyword_clears_and_undoes_a_top_grille() {
        let mut s = with_window();
        s.execute("opening.edit", &json!({"id": "o0", "grille": {"across": 5, "down": 4, "part": "top"}})).unwrap();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Grille".to_string())).unwrap();
        s.cmdline("None").unwrap();
        assert_eq!(grille(&s), None, "None must clear the top grille");
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:", "must return to the main prompt");
        assert_eq!(s.undo().unwrap(), Some("Edit Opening".to_string()));
        assert_eq!(grille(&s), Some(Grille { across: 5, down: 4, top_only: true, ..Default::default() }), "undo must restore the top grille");
    }

    /// Leading zeros and surrounding whitespace parse as whole bar counts. The across text
    /// advances to the down stage without executing; the down text executes both counts.
    #[test]
    fn grille_counts_accept_leading_zeros_and_surrounding_spaces() {
        let mut s = editing(with_window(), "Grille");
        s.input(Input::Text(" 02 ".to_string())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Grille bars down", "across text must advance to the down stage");
        s.input(Input::Text(" 03 ".to_string())).unwrap();
        assert_eq!(grille(&s).map(|g| (g.across, g.down, g.top_only)), Some((2, 3, false)), "leading zeros and spaces must parse as whole numbers");
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:", "the flow must return to the main prompt");
    }

    /// Bar counts are capped at `MAX_GRILLE_LITES`: a value above the cap is refused at the
    /// across stage (re-prompting with the grille still unset) while the cap itself is accepted.
    #[test]
    fn grille_counts_refuse_values_beyond_sixty_four() {
        let max = u32::from(cadcraft_doc::arch::MAX_GRILLE_LITES);
        let above = max + 1;
        let mut s = editing(with_window(), "Grille");
        s.input(Input::Text(above.to_string())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Grille bars across", "`{above}` must be asked again");
        assert_eq!(grille(&s), None, "`{above}` must change nothing");
        s.input(Input::Text(max.to_string())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Grille bars down", "`{max}` at across must advance to the down stage");
        s.input(Input::Text("1".to_string())).unwrap();
        assert_eq!(grille(&s).map(|g| g.across), Some(max), "`{max}` is the maximum accepted count");
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:", "the flow must return to the main prompt");
    }

    /// `None` only clears at the *across* stage. At the *down* stage it is not a whole number
    /// and is refused, re-prompting the down stage and leaving the grille untouched.
    #[test]
    fn the_none_text_at_the_grille_down_stage_is_refused() {
        let mut s = editing(with_window(), "Grille");
        s.cmdline("2").unwrap();
        s.cmdline("None").unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Grille bars down", "the down stage must ask again");
        assert_eq!(grille(&s), None, "the down stage must not treat `None` as a clear");
    }

    /// Typing a value applies it at once and Enter ends the tool.
    #[test]
    fn edit_opening_text_applies_and_enter_ends() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Width".to_string()));
        s.input(Input::Text("1.0".to_string()));
        s.input(Input::Enter);
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.0).abs() < 1e-9, "width {} != 1.0", opening.width);
        assert!(s.current_prompt().is_none(), "Enter must end the tool");
    }

    /// The tool's edit is one undo step that restores the original width.
    #[test]
    fn edit_opening_tool_round_trip_width() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Width".to_string()));
        s.input(Input::Text("1.5".to_string()));
        s.input(Input::Enter);
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.5).abs() < 1e-9, "width {} != 1.5", opening.width);
        assert_eq!(s.undo().unwrap(), Some("Edit Opening".to_string()));
        let restored = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((restored.width - 1.2).abs() < 1e-9, "width after undo {} != 1.2", restored.width);
    }

    /// Cancelling before typing a value leaves the model untouched.
    #[test]
    fn edit_opening_cancel_without_typing_leaves_nothing() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Width".to_string()));
        s.input(Input::Cancel);
        assert!(s.current_prompt().is_none(), "Cancel must end the tool");
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(opening.width, before.width);
        assert_eq!(opening.height, before.height);
        assert_eq!(opening.sill, before.sill);
        assert_eq!(opening.style, before.style);
        assert_eq!(opening.kind, before.kind);
    }

    /// A NaN value typed into a numeric field is refused and changes nothing.
    #[test]
    fn edit_opening_nan_width_is_refused() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        let _ = s.input(Input::Keyword("Width".to_string()));
        let _ = s.input(Input::Text("NaN".to_string()));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.2).abs() < 1e-9, "NaN width should not change width");
    }

    /// A non‑finite height is refused and changes nothing.
    #[test]
    fn edit_opening_inf_height_is_refused() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        let _ = s.input(Input::Keyword("Height".to_string()));
        let _ = s.input(Input::Text("inf".to_string()));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.height - 1.2).abs() < 1e-9, "inf height should not change height");
    }

    /// A huge value is refused by the command's placement limits and changes nothing.
    #[test]
    fn edit_opening_huge_width_is_refused() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        let _ = s.input(Input::Keyword("Width".to_string()));
        let _ = s.input(Input::Text("99999999999999999999.0".to_string()));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.2).abs() < 1e-9, "huge width should not change width");
    }

    /// A keyword that is not a known field is ignored and the tool stays at its prompt.
    #[test]
    fn edit_opening_unknown_keyword_is_ignored() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("nonsense".to_string()));
        let prompt = s.current_prompt().unwrap();
        assert_eq!(prompt.message, "Edit opening o0:");
        assert!(prompt.keywords.contains(&"Width".to_string()));
    }

    /// The Swing field edits a door's swing, Enter ends the tool, and undo restores the
    /// exact previous swing value.
    #[test]
    fn edit_opening_door_swings_round_trip() {
        let mut s = with_door();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().swing;
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Swing".to_string()));
        s.input(Input::Text("out".to_string()));
        s.input(Input::Enter);
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!(matches!(opening.swing, Swing::Out), "swing should be out");
        assert!(s.current_prompt().is_none(), "Enter must end the tool");
        assert_eq!(s.undo().unwrap(), Some("Edit Opening".to_string()));
        let restored = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(restored.swing, before, "undo should restore the previous swing");
    }

    /// The window-only Grille field applies a grille and Enter ends the tool; undo restores
    /// the previous grille.
    #[test]
    fn edit_opening_window_grille_round_trip() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().grille.clone();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Grille".to_string()));
        s.input(Input::Text("3".to_string()));
        s.input(Input::Text("2".to_string()));
        s.input(Input::Enter);
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!(opening.grille.is_some(), "grille should be set");
        let g = opening.grille.as_ref().unwrap();
        assert_eq!((g.across, g.down, g.top_only), (3, 2, false));
        assert!(s.current_prompt().is_none(), "Enter must end the tool");
        assert_eq!(s.undo().unwrap(), Some("Edit Opening".to_string()));
        let restored = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(restored.grille, before, "undo should restore the previous grille");
    }

    fn editing(mut s: Session, keyword: &str) -> Session {
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword(keyword.to_string())).unwrap();
        s
    }

    fn grille(s: &Session) -> Option<Grille> {
        s.doc().unwrap().arch.opening(ArchId(0)).unwrap().grille
    }

    #[test]
    fn grille_asks_for_across_then_down_as_numbers() {
        let mut s = editing(with_window(), "Grille");
        let across = s.current_prompt().unwrap();
        assert_eq!((across.message.as_str(), across.default.as_deref(), across.accept), ("Grille bars across", Some("2"), Accept::NUMBER));
        s.input(Input::Enter).unwrap();
        let down = s.current_prompt().unwrap();
        assert_eq!((down.message.as_str(), down.default.as_deref(), down.accept), ("Grille bars down", Some("2"), Accept::NUMBER));
        s.cmdline("3").unwrap();
        assert_eq!(grille(&s).map(|g| (g.across, g.down, g.top_only)), Some((2, 3, false)));
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:");

        // The current counts are the defaults, and a `top` part set through the command is kept.
        let mut w = with_window();
        w.execute("opening.edit", &json!({"id": "o0", "grille": {"across": 4, "down": 3, "part": "top"}})).unwrap();
        let mut w = editing(w, "Grille");
        assert_eq!(w.current_prompt().unwrap().default.as_deref(), Some("4"));
        w.cmdline("5").unwrap();
        assert_eq!(w.current_prompt().unwrap().default.as_deref(), Some("3"));
        w.input(Input::Enter).unwrap();
        assert_eq!(grille(&w).map(|g| (g.across, g.down, g.top_only)), Some((5, 3, true)));
    }

    #[test]
    fn a_grille_count_that_is_not_a_number_is_refused_and_asked_again() {
        let mut s = editing(with_window(), "Grille");
        for stage in ["Grille bars across", "Grille bars down"] {
            for refused in ["two", "2.5", "0", "-1", "99", "NaN", "{\"across\":2}", "99999999999999999999"] {
                s.input(Input::Text(refused.to_string())).unwrap();
                assert_eq!(s.current_prompt().unwrap().message, stage, "`{refused}` must be asked again");
                assert_eq!(grille(&s), None, "`{refused}` must change nothing");
            }
            s.input(Input::Text("2".to_string())).unwrap();
        }
        assert_eq!(grille(&s).map(|g| (g.across, g.down)), Some((2, 2)));
    }

    #[test]
    fn the_none_keyword_removes_the_grille() {
        let mut s = with_window();
        s.execute("opening.edit", &json!({"id": "o0", "grille": {"across": 2, "down": 2}})).unwrap();
        let mut s = editing(s, "Grille");
        assert!(s.current_prompt().unwrap().keywords.contains(&"None".to_string()));
        s.cmdline("None").unwrap();
        assert_eq!(grille(&s), None);
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:");
    }

    #[test]
    fn no_opening_edit_prompt_takes_json() {
        for with in [with_door as fn() -> Session, with_window] {
            let mut base = with();
            base.execute("opening.edit", &json!({"id": "o0", "grille": {"across": 2, "down": 2}})).unwrap();
            let mut s = editing(base, "nonsense");
            for keyword in s.current_prompt().unwrap().keywords {
                s.input(Input::Keyword(keyword.clone())).unwrap();
                // Take every default until the main prompt is back (the grille asks twice).
                for _ in 0..3 {
                    let p = s.current_prompt().unwrap();
                    if p.message.starts_with("Edit opening") {
                        break;
                    }
                    assert!(!p.display().contains('{'), "{keyword} asks for JSON: {}", p.display());
                    s.input(Input::Enter).unwrap();
                }
                assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:", "after {keyword}");
            }
        }
    }

    #[test]
    fn swing_and_style_offer_their_values_as_keywords() {
        for (with, kind) in [(with_door as fn() -> Session, OpeningKind::Door), (with_window, OpeningKind::Window)] {
            let s = editing(with(), "Style");
            let offered: Vec<String> = s.current_prompt().unwrap().keywords.iter().map(|k| k.to_ascii_lowercase()).collect();
            assert_eq!(offered, valid_style_list(kind));
        }
        let mut s = editing(with_door(), "Swing");
        assert_eq!(s.current_prompt().unwrap().keywords, ["In", "Out"]);
        s.input(Input::Keyword("Out".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.opening(ArchId(0)).unwrap().swing, Swing::Out);
        s.input(Input::Keyword("Style".to_string())).unwrap();
        s.input(Input::Keyword("Pocket".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.opening(ArchId(0)).unwrap().style, "pocket");
        // Typed text still works.
        s.input(Input::Keyword("Style".to_string())).unwrap();
        s.cmdline("sliding").unwrap();
        assert_eq!(s.doc().unwrap().arch.opening(ArchId(0)).unwrap().style, "sliding");
    }

    /// Typing an empty value for a numeric field applies the field's current value (a
    /// no-op), Enter ends the tool, and nothing is changed.
    #[test]
    fn edit_opening_empty_text_applies_current_value() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Width".to_string()));
        s.input(Input::Text("".to_string()));
        s.input(Input::Enter);
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(opening.width, before.width, "empty width should keep the current width");
        assert_eq!(opening.height, before.height);
        assert_eq!(opening.sill, before.sill);
        assert_eq!(opening.style, before.style);
        assert_eq!(opening.kind, before.kind);
        assert_eq!(opening.style, before.style);
        assert!(s.current_prompt().is_none(), "Enter must end the tool");
    }

    /// A huge height is refused by the placement limits and changes nothing (mirrors the
    /// existing `edit_opening_huge_width_is_refused`).
    #[test]
    fn edit_opening_huge_height_is_refused() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Height".to_string()));
        s.input(Input::Text("99999999999999999999.0".to_string()));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.height - before.height).abs() < 1e-9, "huge height should not change height");
        assert_eq!(opening.width, before.width);
        assert_eq!(opening.sill, before.sill);
        assert_eq!(opening.style, before.style);
    }

    /// A two-number grille flow is one undo step that restores the *previous* grille (across,
    /// down and its part), proving the tool path runs the command exactly once, after the
    /// second count, and keeps the main prompt as the result.
    #[test]
    fn grille_two_number_flow_undoes_to_previous_grille() {
        let mut s = with_window();
        s.execute("opening.edit", &json!({"id": "o0", "grille": {"across": 4, "down": 3, "part": "whole"}})).unwrap();
        let mut s = editing(s, "Grille");
        s.input(Input::Text("2".to_string())).unwrap();
        s.input(Input::Text("3".to_string())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:", "the flow must return to the main prompt");
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(
            (opening.grille.as_ref().unwrap().across, opening.grille.as_ref().unwrap().down),
            (2, 3),
            "across must be the first count, down the second"
        );
        assert_eq!(opening.grille.unwrap().top_only, false, "part defaults to whole");
        assert_eq!(s.undo().unwrap(), Some("Edit Opening".to_string()));
        assert_eq!(
            s.doc().unwrap().arch.opening(ArchId(0)).unwrap().grille,
            Some(Grille { across: 4, down: 3, top_only: false, ..Default::default() }),
            "undo must restore the previous grille"
        );
    }

    /// Entering the default at the across stage uses the opening's *current* across count, and
    /// entering the default at the down stage keeps the current down count *and* the stored
    /// `top` part (so a top grille stays top through a defaults-only flow).
    #[test]
    fn grille_enter_defaults_keep_current_counts_and_top_part() {
        let mut s = with_window();
        s.execute("opening.edit", &json!({"id": "o0", "grille": {"across": 5, "down": 3, "part": "top"}})).unwrap();
        let mut s = editing(s, "Grille");
        s.input(Input::Enter).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Grille bars down", "Enter at the across stage must advance to the down stage");
        assert_eq!(s.current_prompt().unwrap().default.as_deref(), Some("3"), "the down default must be the current down count");
        s.input(Input::Enter).unwrap();
        assert_eq!(grille(&s).map(|g| (g.across, g.down, g.top_only)), Some((5, 3, true)), "defaults must keep the current counts and the top part");
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:", "the flow must return to the main prompt");
    }

    /// `None` typed as plain text (not the `None` keyword) removes the grille at the across
    /// stage and returns to the main prompt — the text path must behave like the keyword path.
    #[test]
    fn grille_none_text_removes_grille_and_reverts_to_main() {
        let mut s = with_window();
        s.execute("opening.edit", &json!({"id": "o0", "grille": {"across": 2, "down": 2, "part": "whole"}})).unwrap();
        let mut s = editing(s, "Grille");
        s.input(Input::Text("none".to_string())).unwrap();
        assert_eq!(grille(&s), None, "typed `None` must clear the grille");
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:", "must return to the main prompt");
    }

    /// The maximum allowed count (the cap) is accepted at the across stage and round-trips
    /// through undo, restoring the previous grille. This pins the inclusive upper bound so
    /// the prompt cannot silently reject a count the JSON command would accept.
    #[test]
    fn max_grille_count_is_accepted_at_across_and_undoes() {
        let max = u32::from(cadcraft_doc::arch::MAX_GRILLE_LITES);
        let mut s = with_window();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().grille.clone();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Grille".to_string())).unwrap();
        s.input(Input::Text(max.to_string())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Grille bars down", "the max across count must advance");
        s.input(Input::Text("1".to_string())).unwrap();
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(opening.grille.as_ref().map(|g| g.across), Some(max), "max across count must be stored");
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:", "must return to the main prompt");
        assert_eq!(s.undo().unwrap(), Some("Edit Opening".to_string()));
        assert_eq!(s.doc().unwrap().arch.opening(ArchId(0)).unwrap().grille, before, "undo must restore the previous (none) grille");
    }

    /// A whole number above the cap at the across stage is refused and re-prompts, and the
    /// refusal does not clobber a pre-existing grille's `top` part (mirrors the refusal
    /// invariant on the JSON path, which caps at the same bound).
    #[test]
    fn above_cap_across_count_is_refused_and_preserves_existing_grille() {
        let cap = u32::from(cadcraft_doc::arch::MAX_GRILLE_LITES);
        let above = cap + 1;
        let mut s = with_window();
        let pre = Grille { across: 3, down: 2, top_only: true, ..Default::default() };
        s.execute("opening.edit", &json!({"id": "o0", "grille": {"across": 3, "down": 2, "part": "top"}})).unwrap();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Grille".to_string())).unwrap();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
        s.input(Input::Text(above.to_string())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Grille bars across", "above cap must re-prompt");
        assert_eq!(s.doc().unwrap().arch.opening(ArchId(0)).unwrap().grille, Some(pre), "refusal must change nothing");
        s.input(Input::Text("3".to_string())).unwrap();
        s.input(Input::Text("2".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.opening(ArchId(0)).unwrap().grille, Some(pre), "part must survive a valid redo");
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:", "must return to the main prompt");
        assert_eq!(before, s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone(), "unchanged fields stay put");
    }

    /// The two-number flow writes `part` equal to the opening's *current* part (default
    /// `whole`), so redoing the grille through the prompt never silently flips a `top`
    /// grille to `whole` — the spec requires reusing the existing part, not the default.
    #[test]
    fn two_number_flow_keeps_existing_part_not_default() {
        let mut s = with_window();
        s.execute("opening.edit", &json!({"id": "o0", "grille": {"across": 4, "down": 3, "part": "top"}})).unwrap();
        let mut s = editing(s, "Grille");
        s.input(Input::Text("5".to_string())).unwrap();
        s.input(Input::Text("2".to_string())).unwrap();
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(
            opening.grille.as_ref().map(|g| (g.across, g.down, g.top_only)),
            Some((5, 2, true)),
            "part must be preserved (top, not default whole)"
        );
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:", "must return to the main prompt");
    }

    fn hardware_of(s: &Session) -> Option<DoorHardware> {
        s.doc().unwrap().arch.openings[0].hardware.clone()
    }

    /// A door that `door_hardware::fits` refuses (a sliding door) is never offered the `Hardware`
    /// keyword, and the keyword typed on it changes nothing and leaves the tool where it was.
    #[test]
    fn a_sliding_door_offers_no_hardware() {
        let mut s = with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0, "style": "sliding"})).unwrap();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        let prompt = s.current_prompt().unwrap();
        assert!(!prompt.keywords.contains(&"Hardware".to_string()), "{:?}", prompt.keywords);
        assert!(prompt.keywords.contains(&"Width".to_string()), "{:?}", prompt.keywords);
        s.input(Input::Keyword("Hardware".to_string())).unwrap();
        assert!(hardware_of(&s).is_none(), "a sliding door must keep no hardware");
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:");
    }

    /// A hardware answer may be typed as text (in any case) as well as clicked: the machine reads it
    /// like the keyword, and a hinge count typed as text is applied too.
    #[test]
    fn hardware_answers_also_accept_typed_text() {
        let mut s = with_door();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.cmdline("Hardware").unwrap();
        s.cmdline("Privacy").unwrap();
        s.cmdline("Knob").unwrap();
        let h = hardware_of(&s).expect("a privacy knob");
        assert_eq!((h.function, h.handle, h.deadbolt), (DoorFunction::Privacy, DoorHandle::Knob, false));
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:");
        s.cmdline("Hardware").unwrap();
        s.cmdline("Hinges").unwrap();
        s.cmdline("2").unwrap();
        assert_eq!(hardware_of(&s).expect("a set").hinges, 2);
        // A hinge count outside the range is refused at its stage and changes nothing.
        s.cmdline("Hardware").unwrap();
        s.cmdline("Hinges").unwrap();
        s.cmdline("1").unwrap();
        assert_eq!(hardware_of(&s).expect("a set").hinges, 2, "a refused count keeps the current hinges");
    }

    /// The Finish stage offers every finish the parser accepts as a keyword, and clicking one applies
    /// it and returns the tool to the main prompt (one `opening.edit`, so one undo step).
    #[test]
    fn the_finish_stage_offers_every_finish_the_parser_accepts() {
        let mut s = with_door();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.cmdline("Hardware").unwrap();
        s.cmdline("Finish").unwrap();
        let prompt = s.current_prompt().unwrap();
        for (name, _) in HARDWARE_FINISHES.iter() {
            assert!(prompt.keywords.iter().any(|k| k.eq_ignore_ascii_case(name)), "the prompt omits `{name}`: {:?}", prompt.keywords);
        }
        s.cmdline("Chrome").unwrap();
        assert_eq!(hardware_of(&s).expect("a set").finish, "chrome");
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:");
        assert_eq!(s.undo().expect("undo"), Some("Edit Opening".to_string()));
        assert!(hardware_of(&s).is_none(), "the undo step takes the set back off the door");
    }

    /// The Deadbolt keyword toggles the deadbolt of the set the door would carry, starting from the
    /// defaults on a plain door: one answer, one `opening.edit`, and the tool back at its main
    /// prompt.
    #[test]
    fn the_deadbolt_keyword_starts_from_the_defaults_on_a_plain_door() {
        let mut s = with_door();
        assert!(hardware_of(&s).is_none(), "a plain door carries no set");
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.cmdline("Hardware").unwrap();
        s.cmdline("Deadbolt").unwrap();
        let h = hardware_of(&s).expect("the toggle puts a set on the door");
        assert!((h.handle, h.function, h.hinges, h.finish.as_str()) == (DoorHandle::Lever, DoorFunction::Passage, 3, "satin-nickel"));
        assert!(h.deadbolt, "the toggle turns the deadbolt on");
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:");
        assert_eq!(s.undo().expect("undo"), Some("Edit Opening".to_string()));
    }

    #[test]
    fn opening_edit_sets_and_clears_hardware() {
        let mut s = with_door();
        s.execute("opening.edit", &json!({"id": "o0", "hardware": {"handle": "knob", "function": "privacy", "hinges": 4, "finish": "brass"}}))
            .unwrap();
        let h = hardware_of(&s).expect("hardware set");
        assert_eq!((h.handle, h.function, h.hinges, h.finish.as_str()), (DoorHandle::Knob, DoorFunction::Privacy, 4, "brass"));
        // A bad value is refused with a sentence naming the field, and changes nothing.
        let e = s.execute("opening.edit", &json!({"id": "o0", "hardware": {"hinges": 9}})).unwrap_err();
        assert!(format!("{e:?}").contains("hinges"), "{e:?}");
        let e = s.execute("opening.edit", &json!({"id": "o0", "hardware": 7})).unwrap_err();
        assert!(format!("{e:?}").contains("hardware"), "{e:?}");
        assert_eq!(hardware_of(&s).map(|h| h.hinges), Some(4));
        s.execute("opening.edit", &json!({"id": "o0", "hardware": null})).unwrap();
        assert!(hardware_of(&s).is_none());
    }

    /// Each Hardware answer is its own `opening.edit` (so its own undo step), and the prompt's
    /// account of the set is the set the door actually carries.
    #[test]
    fn hardware_answers_are_one_undo_step_each() {
        let mut s = with_door();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        let kw = |s: &mut Session, k: &str| s.input(Input::Keyword(k.to_string())).unwrap();

        kw(&mut s, "Hardware");
        kw(&mut s, "Entry");
        kw(&mut s, "Handleset");
        let h = hardware_of(&s).expect("an entry handleset");
        assert_eq!((h.function, h.handle, h.deadbolt), (DoorFunction::Entry, DoorHandle::Handleset, true));

        kw(&mut s, "Hardware");
        kw(&mut s, "Finish");
        kw(&mut s, "Black");
        kw(&mut s, "Hardware");
        kw(&mut s, "Hinges");
        kw(&mut s, "5");
        let h = hardware_of(&s).expect("a set with five hinges");
        assert_eq!((h.finish.as_str(), h.hinges), ("black", 5));
        // The prompt shows what the door has now.
        kw(&mut s, "Hardware");
        let shown = s.current_prompt().expect("the hardware prompt").message;
        assert!(shown.contains("5 hinges") && shown.contains("black"), "{shown}");

        // The last answer is one step: one undo takes the deadbolt toggle back and nothing else.
        kw(&mut s, "Deadbolt");
        assert!(!hardware_of(&s).expect("a set").deadbolt, "the deadbolt toggles off");
        assert_eq!(s.undo().expect("undo"), Some("Edit Opening".to_string()));
        let back = hardware_of(&s).expect("the set survives its undo step");
        assert_eq!((back.function, back.handle, back.hinges, back.finish.as_str()), (DoorFunction::Entry, DoorHandle::Handleset, 5, "black"));
        assert!(back.deadbolt, "only the toggle is undone");
    }

    #[test]
    fn edit_opening_keywords_set_hardware() {
        let mut s = with_door();
        s.start("opening.edit").unwrap();
        s.input(Input::Point(Vec2::new(3.45, 0.0))).unwrap();
        let kw = |s: &mut Session, k: &str| s.input(Input::Keyword(k.to_string())).unwrap();
        kw(&mut s, "Hardware");
        assert!(s.current_prompt().unwrap().message.contains("none"), "{:?}", s.current_prompt().unwrap().message);
        kw(&mut s, "Entry");
        kw(&mut s, "Handleset");
        let h = hardware_of(&s).expect("hardware set");
        assert_eq!((h.function, h.handle, h.deadbolt), (DoorFunction::Entry, DoorHandle::Handleset, true));
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:");
        kw(&mut s, "Hardware");
        kw(&mut s, "Finish");
        kw(&mut s, "Black");
        kw(&mut s, "Hardware");
        kw(&mut s, "Hinges");
        kw(&mut s, "5");
        kw(&mut s, "Hardware");
        kw(&mut s, "Deadbolt");
        let h = hardware_of(&s).expect("hardware set");
        assert_eq!((h.finish.as_str(), h.hinges, h.deadbolt), ("black", 5, false));
        kw(&mut s, "Hardware");
        kw(&mut s, "None");
        assert!(hardware_of(&s).is_none());
    }

    /// The prompt's account of the set is the set the door carries — including one put on through
    /// the JSON path — and not the parser's defaults.
    #[test]
    fn the_hardware_prompt_shows_a_set_the_door_already_carries() {
        let mut s = with_door();
        s.execute("opening.edit", &json!({"id": "o0", "hardware": {"function": "privacy", "handle": "knob", "hinges": 4, "finish": "bronze"}}))
            .expect("a set");
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").expect("start");
        s.cmdline("Hardware").expect("the hardware stage");
        let shown = s.current_prompt().expect("the hardware prompt").message;
        assert!(shown.contains("privacy") && shown.contains("knob"), "{shown}");
        assert!(shown.contains("4 hinges") && shown.contains("bronze"), "{shown}");
        assert!(!shown.contains("passage"), "the prompt must not show the defaults: {shown}");
        assert_eq!(s.doc().expect("doc").arch.openings[0].hardware.as_ref().expect("a set").hinges, 4);
    }

    /// Cancelling at the first hardware stage leaves the door exactly as it was: no set is
    /// invented, and the tool ends.
    #[test]
    fn hardware_cancel_before_an_answer_changes_nothing() {
        let mut s = with_door();
        let before = s.doc().unwrap().arch.openings[0].clone();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Hardware".to_string())).unwrap();
        assert!(s.current_prompt().unwrap().message.contains("none"), "{:?}", s.current_prompt());
        s.input(Input::Cancel).unwrap();
        assert_eq!(s.doc().unwrap().arch.openings[0], before);
        assert!(hardware_of(&s).is_none());
        assert!(s.current_prompt().is_none());
    }

    /// A finish keyword is accepted in any case and is one undo step on the door.
    #[test]
    fn hardware_finish_keyword_is_case_insensitive() {
        let mut s = with_door();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.cmdline("Hardware").unwrap();
        s.cmdline("Finish").unwrap();
        s.cmdline("BLACK").unwrap();
        assert_eq!(hardware_of(&s).expect("a set").finish, "black");
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:");
        assert_eq!(s.undo().expect("undo"), Some("Edit Opening".to_string()));
        assert!(hardware_of(&s).is_none());
    }

    /// A field the caller set without a `style` renames the style to the type's canonical name.
    #[test]
    fn edit_operation_resets_the_style_name() {
        let mut s = with_door();
        assert_eq!(s.doc().unwrap().arch.openings[0].style, "hinged");
        let r = s.execute("opening.edit", &json!({"id": "o0", "operation": "sliding"})).unwrap();
        assert_eq!(r["operation"], json!("sliding"));
        let o = s.doc().unwrap().arch.openings[0].clone();
        assert_eq!(o.style, "sliding", "the style must say what the door is");
        assert_eq!(o.door_type().map(|d| d.operation), Some(DoorOperation::Sliding));
        assert_eq!(r["style"], json!("sliding"));
    }

    /// A mark sets every field the type carries, and the style follows it.
    #[test]
    fn edit_mark_sets_every_field() {
        let mut s = with_window();
        let r = s.execute("opening.edit", &json!({"id": "o0", "mark": "W20201"})).unwrap();
        assert_eq!(r["mark"], json!("W20201"), "W: double-hung, flat, 2 sashes, style 1");
        assert_eq!(r["operation"], json!("double-hung"));
        assert_eq!(r["sashes"], json!(2));
        assert_eq!(r["projection"], json!("flat"));
        let o = s.doc().unwrap().arch.openings[0].clone();
        assert_eq!(o.window_type().map(|w| (w.operation, w.sashes, w.style_no)), Some((WindowOperation::DoubleHung, 2, 1)));
        assert_eq!(o.style, "double-hung", "the style follows the mark's type");
    }

    /// A label is free text: it changes no type, no style and no stored type field.
    #[test]
    fn edit_label_keeps_the_type() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.openings[0].opening_type();
        let r = s.execute("opening.edit", &json!({"id": "o0", "label": "Living room west"})).unwrap();
        assert_eq!(r["label"], json!("Living room west"));
        assert_eq!(r["style"], json!("single-hung"));
        assert_eq!(r["operation"], json!("single-hung"));
        let o = s.doc().unwrap().arch.openings[0].clone();
        assert_eq!(o.label.as_deref(), Some("Living room west"));
        assert_eq!(o.opening_type(), before, "a label changes no type");
        assert!(o.door_type.is_none() && o.window_type.is_none(), "a label stores no type");
    }

    /// A leaf count the caller gave is theirs: a resize never re-panels the door.
    #[test]
    fn resize_keeps_a_set_leaf_count() {
        let mut s = with_door();
        s.execute("opening.edit", &json!({"id": "o0", "leaves": 1})).unwrap();
        let o = s.doc().unwrap().arch.openings[0].clone();
        assert!(o.door_type().is_some_and(|d| d.leaves_set), "a given count is set, not derived");
        let r = s.execute("opening.edit", &json!({"id": "o0", "width": 2.0})).unwrap();
        assert_eq!(r["leaves"], json!(1), "a wide door keeps its one leaf");
        let o = s.doc().unwrap().arch.openings[0].clone();
        assert_eq!(o.door_type().map(|d| d.leaves), Some(1));
    }

    /// A window edited to a projecting type stores that type and is re-validated on its wall with
    /// it, and a door has no projection. The projecting style is read from the type table, so the
    /// test holds whatever the table's own type rules are (a hung window's sash count is the
    /// table's business, not the edit's).
    #[test]
    fn edit_to_a_bay_rechecks_the_wall_segment() {
        let mut s = with_window();
        let projecting = valid_style_list(OpeningKind::Window).into_iter().find(|name| {
            type_for_style(OpeningKind::Window, name, 1.2).is_some_and(|ty| matches!(&ty, OpeningType::Window(w) if w.projection.name() != "flat"))
        });
        let r = match projecting {
            Some(style) => s.execute("opening.edit", &json!({"id": "o0", "style": style, "width": 3.0})),
            None => s.execute("opening.edit", &json!({"id": "o0", "projection": "bay", "width": 3.0})),
        }
        .expect("a projecting window fits its wall");
        assert_ne!(r["projection"].as_str().unwrap_or_default(), "flat", "the edit stores a projecting type");
        let o = s.doc().unwrap().arch.openings[0].clone();
        assert_ne!(o.window_type().map(|w| w.projection.name()).unwrap_or_default(), "flat", "the type stores the projection");
        // The wall is checked with the new type: an opening wider than its wall is refused.
        let e = s.execute("opening.edit", &json!({"id": "o0", "width": 20.0})).unwrap_err();
        assert!(matches!(e, EngineError::BadParams { .. }), "{e:?}");
        assert_eq!(s.doc().unwrap().arch.openings[0].width, 3.0, "a refused edit changes nothing");

        let mut d = with_door();
        let e = d.execute("opening.edit", &json!({"id": "o0", "projection": "bay"})).unwrap_err();
        assert!(matches!(e, EngineError::BadParams { .. }), "{e:?}");
        assert!(d.doc().unwrap().arch.openings[0].window_type.is_none());
    }

    /// Choosing a function then a handle stores one set, and the next Hardware prompt shows that
    /// set rather than the defaults.
    #[test]
    fn hardware_prompt_shows_the_set_after_function_and_handle() {
        let mut s = with_door();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.cmdline("Hardware").unwrap();
        s.cmdline("Entry").unwrap();
        s.cmdline("Handleset").unwrap();
        let h = hardware_of(&s).expect("an entry handleset");
        assert_eq!((h.function, h.handle, h.deadbolt), (DoorFunction::Entry, DoorHandle::Handleset, true));
        s.cmdline("Hardware").unwrap();
        let shown = s.current_prompt().expect("hardware prompt").message;
        assert!(shown.contains("entry"), "{shown}");
        assert!(shown.contains("handleset"), "{shown}");
        assert!(shown.contains("deadbolt"), "{shown}");
    }

    /// The numeric type params read like every other number param: a string, a non-whole count, a
    /// negative count or a count over 255 is refused by its own field's message, and a refusal
    /// changes nothing on the opening.
    #[test]
    fn edit_numeric_type_fields_refuse_their_own_bad_values() {
        let cases: &[(&str, Value)] = &[
            ("sashes", json!("two")),
            ("sashes", json!(1.5)),
            ("sashes", json!(300)),
            ("styleNumber", json!(-1)),
            ("styleNumber", json!(300)),
            ("projectionDepth", json!("deep")),
        ];
        for (key, value) in cases {
            let mut s = with_window();
            let before = s.doc().unwrap().arch.openings[0].clone();
            let mut params = serde_json::Map::new();
            params.insert("id".to_string(), json!("o0"));
            params.insert((*key).to_string(), value.clone());
            let e = s.execute("opening.edit", &Value::Object(params)).unwrap_err();
            assert!(matches!(e, EngineError::BadParams { .. }), "`{key}` = {value} must be refused, got {e:?}");
            assert_eq!(s.doc().unwrap().arch.openings[0], before, "`{key}` = {value} must change nothing");
        }
        let mut s = with_window();
        let e = s.execute("opening.edit", &json!({"id": "o0", "styleNumber": 300})).unwrap_err();
        assert!(format!("{e:?}").contains("255"), "{e:?}");
    }

    /// A style or operation name is trimmed and read case-insensitively, and a field changed
    /// without a style renames the style to the type's canonical name.
    #[test]
    fn edit_type_names_are_trimmed_and_case_insensitive() {
        let mut s = with_door();
        let r = s.execute("opening.edit", &json!({"id": "o0", "operation": "  Sliding  "})).unwrap();
        assert_eq!(r["operation"], json!("sliding"));
        assert_eq!(r["style"], json!("sliding"), "the style follows the stored type");
        let o = s.doc().unwrap().arch.openings[0].clone();
        assert_eq!(o.style, "sliding");
        assert_eq!(o.door_type().map(|d| d.operation), Some(DoorOperation::Sliding));
    }

    /// Only a field changed *without* a style renames the style: a caller who gives a style and a
    /// type field together keeps the style it asked for, and the type it asked for is stored. A
    /// pocket door's operation is `sliding`, whose canonical style is `sliding` (pinned by
    /// `edit_operation_resets_the_style_name`), so this is the case where the two disagree.
    #[test]
    fn a_given_style_is_kept_when_a_type_field_also_changes() {
        let mut s = with_door();
        let r = s.execute("opening.edit", &json!({"id": "o0", "style": "pocket", "operation": "sliding"})).unwrap();
        assert_eq!(r["style"], json!("pocket"), "the style the caller gave is kept");
        assert_eq!(r["operation"], json!("sliding"));
        let o = s.doc().unwrap().arch.openings[0].clone();
        assert_eq!(o.style, "pocket");
        assert_eq!(o.door_type().map(|d| d.operation), Some(DoorOperation::Sliding));
    }

    /// A mark is for one kind of opening: a window mark on a door and a door mark on a window are
    /// refused, and neither changes the drawing.
    #[test]
    fn a_mark_of_the_other_kind_is_refused() {
        let mut d = with_door();
        let before = d.doc().unwrap().arch.openings[0].clone();
        let e = d.execute("opening.edit", &json!({"id": "o0", "mark": "W20201"})).unwrap_err();
        assert!(matches!(e, EngineError::BadParams { .. }), "{e:?}");
        assert_eq!(d.doc().unwrap().arch.openings[0], before, "a window mark must not touch a door");

        let mut w = with_window();
        let before = w.doc().unwrap().arch.openings[0].clone();
        let e = w.execute("opening.edit", &json!({"id": "o0", "mark": "D112101"})).unwrap_err();
        assert!(matches!(e, EngineError::BadParams { .. }), "{e:?}");
        assert_eq!(w.doc().unwrap().arch.openings[0], before, "a door mark must not touch a window");
    }

    /// A mark edit is one undo step: the style, the stored type and the mark all come back.
    #[test]
    fn edit_a_mark_is_one_undo_step() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.openings[0].clone();
        let r = s.execute("opening.edit", &json!({"id": "o0", "mark": "W20201"})).unwrap();
        assert_eq!(r["style"], json!("double-hung"));
        assert_ne!(s.doc().unwrap().arch.openings[0], before);
        assert_eq!(s.undo().expect("undo"), Some("Edit Opening".to_string()));
        assert_eq!(s.doc().unwrap().arch.openings[0], before);
    }

    /// The reply carries the fields of the opening's own kind and `null` for the other kind's,
    /// and an unset `label` reads as the empty string.
    #[test]
    fn the_reply_nulls_the_fields_of_the_other_kind() {
        let mut w = with_window();
        let r = w.execute("opening.edit", &json!({"id": "o0", "style": "single-hung"})).unwrap();
        assert!(r["leaves"].is_null(), "a window has no leaf count: {r}");
        assert!(!r["projection"].is_null(), "a window reports its projection: {r}");
        assert_eq!(r["label"], json!(""));

        let mut d = with_door();
        let r = d.execute("opening.edit", &json!({"id": "o0", "style": "hinged"})).unwrap();
        assert!(r["sashes"].is_null(), "a door has no sash count: {r}");
        assert!(r["projection"].is_null(), "a door has no projection: {r}");
        assert_eq!(r["label"], json!(""));
    }

    /// A style change re-reads the table, so a casement window carries one sash; asking for a hung
    /// operation on it is refused by the type's own rule (a hung window has an even number of
    /// sashes) and the edit is refused, never clamped, and changes nothing on the drawing.
    #[test]
    fn a_hung_operation_on_a_casement_is_refused() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.openings[0].clone();
        let e = s.execute("opening.edit", &json!({"id": "o0", "style": "casement", "operation": "single-hung"})).unwrap_err();
        assert!(matches!(e, EngineError::BadParams { .. }), "{e:?}");
        assert_eq!(s.doc().unwrap().arch.openings[0], before, "a refused type edit changes nothing");
    }

    /// The whole-number type params read their JSON kind: a string, an object, a bool or an array
    /// is refused by its own field's message, and a refusal changes nothing.
    #[test]
    fn edit_refuses_a_whole_number_param_of_the_wrong_kind() {
        for (key, value) in [("leaves", json!("2")), ("sashes", json!({})), ("styleNumber", json!(true)), ("leaves", json!([]))] {
            let mut s = with_window();
            let before = s.doc().unwrap().arch.openings[0].clone();
            let mut params = serde_json::Map::new();
            params.insert("id".to_string(), json!("o0"));
            params.insert((*key).to_string(), value.clone());
            let e = s.execute("opening.edit", &Value::Object(params)).unwrap_err();
            assert!(matches!(e, EngineError::BadParams { .. }), "`{key}` = {value} must be refused, got {e:?}");
            assert_eq!(s.doc().unwrap().arch.openings[0], before, "`{key}` = {value} must change nothing");
        }
    }

    fn corner_house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2, "height": 2.7})).unwrap();
        s.execute("window", &json!({"wall": "w0", "offset": 9.0, "width": 1.2, "height": 1.2, "sill": 0.9, "casingSides": "none"})).unwrap();
        s.execute("window", &json!({"wall": "w1", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9, "casingSides": "none"})).unwrap();
        s.execute("opening.corner", &json!({"ids": ["o0", "o1"]})).unwrap();
        s
    }

    #[test]
    fn editing_a_corner_height_changes_both_in_one_undo_step() {
        let mut s = corner_house();
        let r = s.execute("opening.edit", &json!({"id": "o0", "height": 1.4})).unwrap();
        assert_eq!(r["partner"], json!("o1"));
        assert_eq!(r["height"], json!(1.4));
        let arch = &s.doc().unwrap().arch;
        assert_eq!(arch.opening(ArchId(0)).unwrap().height, 1.4);
        assert_eq!(arch.opening(ArchId(1)).unwrap().height, 1.4);
        s.undo().unwrap();
        let arch = &s.doc().unwrap().arch;
        assert_eq!(arch.opening(ArchId(0)).unwrap().height, 1.2);
        assert_eq!(arch.opening(ArchId(1)).unwrap().height, 1.2);
    }

    #[test]
    fn editing_a_corner_sill_that_does_not_fit_changes_neither() {
        let mut s = corner_house();
        // Sill 1.6 with height 1.2 puts the head over the 2.7 wall top for both.
        assert!(s.execute("opening.edit", &json!({"id": "o1", "sill": 1.6})).is_err());
        let arch = &s.doc().unwrap().arch;
        assert_eq!(arch.opening(ArchId(0)).unwrap().sill, 0.9);
        assert_eq!(arch.opening(ArchId(1)).unwrap().sill, 0.9);
    }

    #[test]
    fn editing_a_corner_width_stays_its_own_but_is_checked() {
        let mut s = corner_house();
        let r = s.execute("opening.edit", &json!({"id": "o0", "width": 1.5})).unwrap();
        assert_eq!(r["width"], json!(1.5));
        let arch = &s.doc().unwrap().arch;
        assert_eq!(arch.opening(ArchId(0)).unwrap().width, 1.5);
        assert_eq!(arch.opening(ArchId(1)).unwrap().width, 1.2);
        // Too long for the wall: the far segment is gone.
        assert!(s.execute("opening.edit", &json!({"id": "o1", "width": 8.0})).is_err());
    }

    #[test]
    fn a_corner_window_cannot_become_a_bay_or_take_shutters_or_a_window_box() {
        let mut s = corner_house();
        assert!(s.execute("opening.edit", &json!({"id": "o0", "projection": "bay"})).unwrap_err().to_string().contains("bay"));
        let e = s.execute("opening.edit", &json!({"id": "o0", "shutters": {"kind": "louvred"}})).unwrap_err();
        assert!(e.to_string().contains("shutters"), "shutters error: {e}");
        assert!(s.execute("opening.edit", &json!({"id": "o0", "windowBox": {"width": 1.0}})).unwrap_err().to_string().contains("window box"));
        let arch = &s.doc().unwrap().arch;
        assert!(arch.opening(ArchId(0)).unwrap().corner.is_some());
        assert!(arch.opening(ArchId(0)).unwrap().shutters.is_none());
        assert!(arch.opening(ArchId(0)).unwrap().window_box.is_none());
    }

    /// A label is free text and is trimmed; a label and a type field together are one edit and one
    /// undo step, and the stored type is the one the field asked for.
    #[test]
    fn a_label_and_a_type_change_are_one_undo_step() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.openings[0].clone();
        let r = s.execute("opening.edit", &json!({"id": "o0", "label": "  North  ", "operation": "double-hung"})).unwrap();
        assert_eq!(r["label"], json!("North"), "a label is trimmed");
        assert_eq!(r["operation"], json!("double-hung"));
        let o = s.doc().unwrap().arch.openings[0].clone();
        assert_eq!(o.label.as_deref(), Some("North"));
        assert_eq!(o.window_type().map(|w| w.operation), WindowOperation::parse("double-hung"));
        assert_ne!(o, before, "the type is stored");
        assert_eq!(s.undo().expect("undo"), Some("Edit Opening".to_string()));
        assert_eq!(s.doc().unwrap().arch.openings[0], before, "one undo step takes both back");
    }
}
