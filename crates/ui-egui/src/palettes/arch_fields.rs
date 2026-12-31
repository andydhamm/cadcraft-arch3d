//! The Properties rows of one selected architectural object: the fields its own edit command
//! takes, read from the model, shown in the drawing's units. An edit runs that command (one undo
//! step); the palette never writes the model. A kind with no edit command shows its fields
//! read-only, with the reason, instead of pretending they can be changed.

use cadcraft_doc::Handle;
use cadcraft_doc::arch::opening_type::DoorOperation;
use cadcraft_doc::arch::{
    ArchModel, DoorFunction, DoorHandle, DoorHardware, Dormer, DormerKind, ElectricalKind, Finish, FixtureKind, OpeningKind, arch_handle,
    backsplash_handle, backsplash_label, beam_handle, beam_label, cabinet_handle, cabinet_label, countertop_handle, countertop_label, dormer_handle,
    dormer_label, electrical_handle, electrical_label, fixture_handle, fixture_label, foundation_handle, foundation_label, furnishing_handle,
    furnishing_label, light_handle, light_label, molding_line_handle, molding_line_label, opening_handle, opening_label, plant_handle, plant_label,
    post_handle, post_label, railing_handle, railing_label, roof_handle, roof_label, room_handle, room_label, soffit_handle, soffit_label,
    stair_handle, stair_label, tray_handle, tray_label, wall_label,
};
use serde::Serialize;
use serde_json::{Value, json};

use super::{edit_field, number, pick_menu, prop_row, read_only, report_bad};
use crate::CadApp;

/// How a field's value is entered.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Input {
    /// A length, shown and read back in the drawing's units.
    Length,
    /// A plain number.
    Number,
    /// One line of text.
    Text,
    /// A yes/no switch.
    Bool,
    /// One of these values (the command's own spelling).
    Choice(&'static [&'static str]),
    /// One of these values, determined at runtime (e.g. library items).
    ChoiceDynamic(Vec<String>),
}

/// One row: the command parameter it sets, its label and its current value.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ArchField {
    /// The edit command's parameter.
    pub key: &'static str,
    /// The row label (English; translated when drawn).
    pub label: &'static str,
    /// The current value as the model holds it (`null` when unset).
    pub value: Value,
    pub input: Input,
    /// The command that changes it; `None`: no command edits it, the row is read-only.
    pub command: Option<&'static str>,
}

/// The Properties of one architectural object.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ArchObject {
    /// The kind, as the group header names it.
    pub title: &'static str,
    /// The object's id as commands take it (`w0`, `o1`, ...).
    pub id: String,
    pub fields: Vec<ArchField>,
}

/// A row definition: the parameter, its label, the key in the stored object, how it is entered.
type Spec = (&'static str, &'static str, &'static str, Input);

use Input::{Bool, Choice, Length, Number, Text};

const WALL: &[Spec] = &[
    ("thickness", "Thickness", "thickness", Length),
    ("height", "Height", "height", Length),
    ("exterior", "Exterior", "exterior", Bool),
    ("toCeiling", "To ceiling", "to_ceiling", Bool),
    ("gable", "Gable End", "roof_directive", Bool),
];
const OPENING: &[Spec] = &[
    ("width", "Width", "width", Length),
    ("height", "Height", "height", Length),
    ("sill", "Sill", "sill", Length),
    ("style", "Style", "style", Text),
];
const ROOM: &[Spec] = &[
    ("name", "Name", "name", Text),
    ("type", "Room type", "room_type", Text),
    ("ceilingHeight", "Ceiling height", "ceiling_height", Length),
    ("floorHeight", "Floor height", "floor_height", Length),
    ("flatCeiling", "Flat ceiling", "flat_ceiling", Bool),
];
const DECK: &[Spec] = &[("height", "Deck height", "deck_height", Length), ("boardDirection", "Board angle", "deck_boards", Number)];
const STAIR: &[Spec] = &[
    ("width", "Width", "width", Length),
    ("treadDepth", "Tread depth", "tread_depth", Length),
    ("risers", "Risers", "risers", Number),
    ("openRisers", "Open risers", "open_risers", Bool),
    ("undersideDepth", "Underside", "underside", Number),
    ("planCutHeight", "Plan cut", "plan_cut", Number),
];
const STAIR_FACTS: &[Spec] = &[("totalRise", "Rise", "rise", Length), ("riserHeight", "Riser height", "riser_height", Length)];
const RAILING: &[Spec] = &[
    ("height", "Height", "height", Length),
    ("thickness", "Thickness", "thickness", Length),
    ("postSpacing", "Post spacing", "post_spacing", Length),
    ("inset", "Inset", "inset", Length),
];
const ROOF: &[Spec] = &[
    ("overhang", "Overhang", "overhang", Length),
    ("thickness", "Thickness", "thickness", Length),
    ("fascia", "Fascia", "fascia", Bool),
    ("soffit", "Soffit", "soffit", Bool),
];
const FOUNDATION: &[Spec] = &[("kind", "Kind", "kind", Choice(&["stem", "slab"])), ("footingDepth", "Depth", "footing_depth", Length)];
const CABINET: &[Spec] = &[
    ("width", "Width", "width", Length),
    ("depth", "Depth", "depth", Length),
    ("height", "Height", "height", Length),
    ("elevation", "Elevation", "elevation", Length),
    ("doors", "Doors", "doors", Number),
    ("drawers", "Drawers", "drawers", Number),
    ("counter", "Counter", "counter", Bool),
];
const FIXTURE: &[Spec] = &[
    ("width", "Width", "width", Length),
    ("depth", "Depth", "depth", Length),
    ("height", "Height", "height", Length),
    ("elevation", "Elevation", "elevation", Length),
];
const COUNTERTOP: &[Spec] = &[("top", "Top", "top", Length), ("thickness", "Thickness", "thickness", Length)];
const BACKSPLASH: &[Spec] = &[("height", "Height", "height", Length)];
const BACKSPLASH_FACTS: &[Spec] = &[("thickness", "Thickness", "thickness", Length)];
const ELECTRICAL: &[Spec] =
    &[("offset", "Offset", "offset", Length), ("height", "Height", "height", Length), ("side", "Side", "side", Choice(&["left", "right"]))];
const LIGHT: &[Spec] = &[
    ("height", "Height", "height", Length),
    ("tilt", "Tilt", "tilt", Number),
    ("lumens", "Lumens", "lumens", Number),
    ("kelvin", "Color temperature", "kelvin", Number),
    ("cone", "Cone angle", "cone", Number),
    ("falloff", "Falloff", "falloff", Number),
    ("width", "Width", "width", Length),
    ("length", "Length", "length", Length),
    ("on", "On", "on", Bool),
];
const TRAY: &[Spec] = &[("inset", "Inset", "inset", Length), ("depth", "Depth", "depth", Length)];
const SOFFIT: &[Spec] = &[("bottom", "Bottom", "bottom", Length), ("depth", "Depth", "depth", Length), ("material", "Material", "material", Text)];
const POST: &[Spec] = &[("size", "Size", "size", Length), ("height", "Height", "height", Length), ("material", "Material", "material", Text)];
const BEAM: &[Spec] = &[("width", "Width", "width", Length), ("depth", "Depth", "depth", Length), ("material", "Material", "material", Text)];
const DORMER: &[Spec] = &[
    ("overhang", "Overhang", "overhang", Length),
    ("windowWidth", "Window width", "window_width", Length),
    ("windowHeight", "Window height", "window_height", Length),
];
const MOLDING: &[Spec] =
    &[("elevation", "Elevation", "elevation", Length), ("inset", "Inset", "inset", Length), ("closed", "Closed", "closed", Bool)];
const FURNISHING: &[Spec] = &[("elevation", "Elevation", "elevation", Length), ("onTerrain", "On the terrain", "onTerrain", Bool)];
const FURNISHING_FACTS: &[Spec] = &[("name", "Name", "name", Text), ("category", "Category", "category", Text)];
const PLANT: &[Spec] = &[("species", "Species", "species", Text), ("age", "Age", "age", Number), ("name", "Name", "name", Text)];

/// The fields of stored object `obj` the specs name, set by `command` (`None`: read-only).
fn fields<T: Serialize>(obj: &T, specs: &[Spec], command: Option<&'static str>) -> Vec<ArchField> {
    let stored = serde_json::to_value(obj).unwrap_or(Value::Null);
    specs
        .iter()
        .map(|(key, label, src, input)| ArchField {
            key,
            label,
            value: stored.get(src).cloned().unwrap_or(Value::Null),
            input: input.clone(),
            command,
        })
        .collect()
}

/// The floor finishes the `material` command accepts for a room, in `Finish::ALL` order.
fn floor_materials() -> Vec<String> {
    Finish::ALL.iter().copied().filter(|f| f.for_floors()).map(|f| f.name().to_string()).collect()
}

/// The wall types `wall.edit` takes: the built-in ones, then the drawing's own.
fn wall_types(model: &ArchModel) -> Vec<String> {
    let mut names: Vec<String> = ["Exterior", "Interior", "Knee", "Railing", "Retaining", "Glass"].map(String::from).to_vec();
    for t in &model.types {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(&t.name)) {
            names.push(t.name.clone());
        }
    }
    names
}

fn hardware_finishes() -> Vec<String> {
    cadcraft_doc::arch::HARDWARE_FINISHES.iter().map(|(name, _)| (*name).to_string()).collect()
}

fn fixture_kinds() -> Vec<String> {
    FixtureKind::ALL.iter().map(|k| k.key().to_string()).collect()
}

fn default_hardware_from(o: &cadcraft_doc::arch::Opening) -> cadcraft_doc::arch::DoorHardware {
    o.hardware.clone().unwrap_or_default()
}

fn default_hardware_finish_list() -> Vec<String> {
    cadcraft_doc::arch::HARDWARE_FINISHES.iter().map(|(name, _)| (*name).to_string()).collect()
}

fn door_hardware_rows(o: &cadcraft_doc::arch::Opening) -> Vec<ArchField> {
    let hw = default_hardware_from(o);
    vec![
        ArchField {
            key: "handle",
            label: "Handle",
            value: Value::String(hw.handle.key().to_string()),
            input: Choice(&["none", "knob", "lever", "handleset"]),
            command: Some("opening.edit"),
        },
        ArchField {
            key: "function",
            label: "Function",
            value: Value::String(hw.function.key().to_string()),
            input: Choice(&["passage", "privacy", "entry"]),
            command: Some("opening.edit"),
        },
        ArchField { key: "deadbolt", label: "Deadbolt", value: Value::Bool(hw.deadbolt), input: Bool, command: Some("opening.edit") },
        ArchField { key: "hinges", label: "Hinges", value: Value::Number(hw.hinges.into()), input: Number, command: Some("opening.edit") },
        ArchField {
            key: "finish",
            label: "Finish",
            value: Value::String(hw.finish.clone()),
            input: Input::ChoiceDynamic(default_hardware_finish_list()),
            command: Some("opening.edit"),
        },
    ]
}

/// The shutter rows of a window or an outside door: always the row that adds or takes the pair
/// away, and its sizes only while it has one.
fn shutter_rows(o: &cadcraft_doc::arch::Opening) -> Vec<ArchField> {
    let mut rows = vec![ArchField {
        key: "shutters",
        label: "Shutters",
        value: json!(o.shutters.as_ref().map_or("none", |s| s.kind.key())),
        input: Choice(&["none", "louvred", "panelled", "boardAndBatten"]),
        command: Some("opening.edit"),
    }];
    if let Some(s) = &o.shutters {
        rows.push(ArchField { key: "shutterWidth", label: "Shutter width", value: json!(s.width), input: Length, command: Some("opening.edit") });
        rows.push(ArchField {
            key: "shutterMaterial",
            label: "Shutter material",
            value: json!(s.material),
            input: Text,
            command: Some("opening.edit"),
        });
        rows.push(ArchField {
            key: "shutterHardware",
            label: "Shutter hardware",
            value: json!(s.hardware),
            input: Bool,
            command: Some("opening.edit"),
        });
    }
    rows
}

/// The window box rows of a window: always the row that adds or takes the box
/// away, and its sizes only while it has one.
fn window_box_rows(o: &cadcraft_doc::arch::Opening) -> Vec<ArchField> {
    let mut rows = vec![ArchField {
        key: "windowBox",
        label: "Window box",
        value: json!(o.window_box.as_ref().map_or("none", |_| "default")),
        input: Choice(&["none", "default"]),
        command: Some("opening.edit"),
    }];
    if let Some(b) = &o.window_box {
        rows.push(ArchField {
            key: "windowBoxWidth",
            label: "Window box width",
            value: json!(b.width),
            input: Length,
            command: Some("opening.edit"),
        });
        rows.push(ArchField {
            key: "windowBoxDepth",
            label: "Window box depth",
            value: json!(b.depth),
            input: Length,
            command: Some("opening.edit"),
        });
        rows.push(ArchField {
            key: "windowBoxHeight",
            label: "Window box height",
            value: json!(b.height),
            input: Length,
            command: Some("opening.edit"),
        });
        rows.push(ArchField {
            key: "windowBoxMaterial",
            label: "Window box material",
            value: json!(b.material),
            input: Text,
            command: Some("opening.edit"),
        });
        rows.push(ArchField {
            key: "windowBoxPlants",
            label: "Window box plants",
            value: json!(b.plants.as_ref().map(|p| p.item.clone())),
            input: Text,
            command: Some("opening.edit"),
        });
    }
    rows
}

fn window_box_payload_from_fields(obj: &ArchObject) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    for field in &obj.fields {
        match field.key {
            "windowBoxWidth" => {
                out.insert("width".into(), whole_number(field.value.clone()));
            }
            "windowBoxDepth" => {
                out.insert("depth".into(), whole_number(field.value.clone()));
            }
            "windowBoxHeight" => {
                out.insert("height".into(), whole_number(field.value.clone()));
            }
            "windowBoxMaterial" => {
                out.insert("material".into(), field.value.clone());
            }
            "windowBoxPlants" => {
                if let Some(item) = field.value.as_str() {
                    out.insert("plants".into(), json!({ "item": item }));
                }
            }
            _ => {}
        }
    }
    out
}

fn shutter_payload_from_fields(obj: &ArchObject) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    for field in &obj.fields {
        match field.key {
            "shutters" => {
                if let Some(s) = field.value.as_str() {
                    out.insert("kind".into(), Value::String(s.to_string()));
                }
            }
            "shutterWidth" => {
                out.insert("width".into(), whole_number(field.value.clone()));
            }
            "shutterMaterial" => {
                out.insert("material".into(), field.value.clone());
            }
            "shutterHardware" => {
                out.insert("hardware".into(), Value::Bool(field.value.as_bool().unwrap_or(false)));
            }
            _ => {}
        }
    }
    out
}

fn hardware_payload_from_fields(obj: &ArchObject) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    let mut handle = DoorHandle::default();
    let mut function = DoorFunction::default();
    let mut deadbolt = false;
    let mut hinges = 3u8;
    let mut finish = "satin-nickel".to_string();

    for field in &obj.fields {
        match field.key {
            "handle" => {
                if let Some(s) = field.value.as_str() {
                    if let Some(parsed) = DoorHandle::parse(s) {
                        handle = parsed;
                    }
                }
            }
            "function" => {
                if let Some(s) = field.value.as_str() {
                    if let Some(parsed) = DoorFunction::parse(s) {
                        function = parsed;
                    }
                }
            }
            "deadbolt" => deadbolt = field.value.as_bool().unwrap_or(false),
            "hinges" => hinges = field.value.as_u64().map(|n| n.min(u64::from(u8::MAX)) as u8).unwrap_or(3),
            "finish" => {
                if let Some(s) = field.value.as_str() {
                    finish = s.to_string();
                }
            }
            _ => {}
        }
    }

    out.insert("handle".into(), Value::String(handle.key().to_string()));
    out.insert("function".into(), Value::String(function.key().to_string()));
    out.insert("deadbolt".into(), Value::Bool(deadbolt));
    out.insert("hinges".into(), Value::Number(hinges.into()));
    out.insert("finish".into(), Value::String(finish));
    out
}

/// A whole number typed into a row arrives as a float (`4.0`); the command's integer fields read
/// `4`. Any other value is passed through untouched.
fn whole_number(v: Value) -> Value {
    let Value::Number(n) = &v else { return v };
    let Some(f) = n.as_f64() else { return v };
    if !f.is_finite() || f.fract() != 0.0 {
        return v;
    }
    // `f64` has no `TryFrom` into an integer: the value is known whole and finite here, so the
    // range is compared and then cast once.
    if f < 0.0 || f > u64::MAX as f64 {
        return v;
    }
    Value::Number((f as u64).into())
}

/// A stair's shape and, when it has a landing, which way it turns and how many risers come before
/// it. A curved stair keeps its one flight.
fn shape_rows(s: &cadcraft_doc::arch::Stair) -> Vec<ArchField> {
    if s.turn_radius != 0.0 {
        return Vec::new();
    }
    let mut rows = fields(s, &[("shape", "Shape", "shape", Choice(&["straight", "l", "u"]))], Some("stair.edit"));
    if let Some(split) = cadcraft_arch::stair_layout::risers_before_landing(s) {
        let turn = Value::String(s.turn.name().to_string());
        let command = Some("stair.edit");
        rows.push(ArchField { key: "turn", label: "Turn", value: turn, input: Choice(&["left", "right"]), command });
        rows.push(ArchField { key: "risersToLanding", label: "Risers to landing", value: json!(split), input: Number, command });
    }
    rows
}

/// An automatic roof's style and the settings that style has.
fn style_rows(model: &ArchModel, r: &cadcraft_doc::arch::Roof) -> Vec<ArchField> {
    use cadcraft_doc::arch::RoofStyle as S;
    const STYLES: &[&str] = &["hip", "gable", "shed", "flat", "gambrel", "mansard", "dutchGable", "halfHip", "arched", "curved"];
    let shape = &r.shape;
    let row = |key, label, value, input| ArchField { key, label, value, input, command: Some("roof.edit") };
    let mut rows = vec![row("style", "Roof style", json!(shape.style.key()), Choice(STYLES))];
    if matches!(shape.style, S::Shed | S::Flat) {
        let walls = model.walls.iter().filter(|w| w.exterior && w.base_level == r.level).map(|w| wall_label(w.id)).collect();
        rows.push(row("lowWall", "Low wall", json!(shape.low_wall.map(wall_label)), Input::ChoiceDynamic(walls)));
    }
    if shape.style == S::Flat {
        rows.push(row("fall", "Fall", json!(shape.fall.unwrap_or(cadcraft_doc::arch::FLAT_ROOF_FALL)), Number));
        rows.push(row("parapetHeight", "Parapet height", json!(shape.parapet.map_or(0.0, |p| p.height)), Length));
        if let Some(p) = shape.parapet {
            rows.push(row("parapetCapThickness", "Parapet cap", json!(p.cap), Length));
        }
    }
    if matches!(shape.style, S::Gambrel | S::Mansard) {
        rows.push(row("upperPitch", "Upper pitch rise", json!(shape.upper_rise.map(|rise| r.in_12(rise))), Number));
    }
    if matches!(shape.style, S::Gambrel | S::Mansard | S::DutchGable | S::HalfHip) {
        rows.push(row("breakHeight", "Slope changes at", json!(shape.break_height), Length));
    }
    if matches!(shape.style, S::Arched | S::Curved) {
        rows.push(row("rise", "Rise to ridge", json!(shape.rise), Length));
    }
    rows.extend(edge_rows(r));
    rows
}

/// What dresses a roof's edges.
fn edge_rows(r: &cadcraft_doc::arch::Roof) -> [ArchField; 4] {
    let row = |key, label, value, input| ArchField { key, label, value, input, command: Some("roof.edit") };
    let trim = &r.trim;
    [
        row("returnLength", "Roof returns", json!(trim.returns), Length),
        row("rafterTailSpacing", "Rafter tail spacing", json!(trim.tails), Length),
        row("gableTrim", "Gable timber", json!(trim.gable.key()), Choice(&["none", "beams", "truss"])),
        row("gutters", "Gutters", json!(trim.gutters), Bool),
    ]
}

/// A dormer's kind and the sizes that kind has; a skylight's width and length.
fn dormer_rows(d: &Dormer) -> Vec<ArchField> {
    let command = Some("dormer.edit");
    if d.kind == DormerKind::Skylight {
        return fields(d, &[("width", "Width", "width", Length), ("length", "Length", "window_height", Length)], command);
    }
    let mut rows = fields(d, &[("kind", "Kind", "kind", Choice(&["gable", "hip", "shed", "arched", "eyebrow"]))], command);
    rows.extend(fields(d, &[("width", "Width", "width", Length)], command));
    if d.kind != DormerKind::Eyebrow {
        rows.extend(fields(d, &[("wallHeight", "Wall height", "wall_height", Length)], command));
    }
    let slope = if d.kind.is_curved() { ("rise", "Rise", "rise", Length) } else { ("pitch", "Pitch rise", "pitch", Number) };
    rows.extend(fields(d, &[slope], command));
    rows.extend(fields(d, DORMER, command));
    rows
}

/// The object `h` names in `model` with its own fields, or `None` when `h` is no arch object
/// (or one the Properties palette has no rows for). Objects that carry a remodel status get
/// the Status row last, in [`super::status_fields`].
pub(super) fn describe(model: &ArchModel, h: Handle) -> Option<ArchObject> {
    let mut obj = describe_inner(model, h)?;
    if let Some(object) = cadcraft_doc::arch::arch_object(h)
        && let Some(field) = super::status_fields::status_field(model, object.kind, object.id)
    {
        obj.fields.push(field);
    }
    Some(obj)
}

fn describe_inner(model: &ArchModel, h: Handle) -> Option<ArchObject> {
    let make = |title, id: String, f: Vec<ArchField>| Some(ArchObject { title, id, fields: f });
    if let Some(w) = model.walls.iter().find(|w| arch_handle(w.id) == h) {
        let mut f = fields(w, WALL, Some("wall.edit"));
        if let Some(field) = f.iter_mut().find(|field| field.key == "gable") {
            field.command = Some("wall.gable");
        }
        if w.exterior && !w.divider {
            let ends = Choice(&["auto", "hip", "gable", "shed", "dutchGable", "halfHip"]);
            let command = Some("wall.roof");
            f.push(ArchField { key: "roof", label: "Roof at this wall", value: json!(w.roof_directive.key()), input: ends, command });
            f.push(ArchField {
                key: "pitch",
                label: "Roof pitch at this wall",
                value: json!(cadcraft_engine::own_pitch(model, w)),
                input: Number,
                command,
            });
        }
        // A room divider has no type.
        if !w.divider {
            f.push(ArchField {
                key: "type",
                label: "Wall type",
                value: Value::String(w.wall_type.clone()),
                input: Input::ChoiceDynamic(wall_types(model)),
                command: Some("wall.edit"),
            });
        }
        f.extend(super::timber_fields::wall_rows(w));
        f.extend(super::framing_fields::wall_rows(model, w));
        return make("Wall", wall_label(w.id), f);
    }
    if let Some(o) = model.openings.iter().find(|o| opening_handle(o.id) == h) {
        let title = match o.kind {
            OpeningKind::Door => "Door",
            OpeningKind::Window => "Window",
            OpeningKind::GarageDoor => "Garage Door",
            OpeningKind::CasedOpening => "Cased Opening",
            OpeningKind::Niche => "Niche",
        };
        let mut f = fields(o, OPENING, Some("opening.edit"));
        // The hardware rows belong to a door whose type swings, read from the model's type.
        if o.kind == OpeningKind::Door && o.door_type().is_some_and(|d| d.operation == DoorOperation::Swing) {
            f.extend(door_hardware_rows(o));
        }
        if matches!(o.kind, OpeningKind::Window | OpeningKind::Door) {
            f.extend(shutter_rows(o));
        }
        if o.kind == OpeningKind::Window {
            f.extend(window_box_rows(o));
        }
        f.extend(super::timber_fields::opening_rows(o));
        f.extend(super::framing_fields::opening_rows(model, o));
        return make(title, opening_label(o.id), f);
    }
    if let Some(r) = model.rooms.iter().find(|r| room_handle(r.id) == h) {
        let mut f = fields(r, ROOM, Some("room.edit"));
        if r.deck_height.is_some() {
            f.extend(fields(r, DECK, Some("deck.edit")));
            return make("Deck", room_label(r.id), f);
        }

        // Add Floor finish field for rooms
        let finish_value = r.floor_finish.as_ref().map(|f| Value::String(f.name().to_string())).unwrap_or(Value::Null);
        let mut floors = floor_materials();
        // The floor of a garage is never wood; one that has it from an older drawing still shows it.
        if finish_value != "wood" && cadcraft_arch::garage::is_garage(model, r) {
            floors.retain(|f| f != "wood");
        }
        f.push(ArchField {
            key: "floorFinish",
            label: "Floor finish",
            value: finish_value,
            input: Input::ChoiceDynamic(floors),
            command: Some("material"),
        });

        f.extend(super::timber_fields::room_rows(r));
        f.extend(super::framing_fields::room_rows(model, r));
        return make("Room", room_label(r.id), f);
    }
    if let Some(r) = model.roofs.iter().find(|r| roof_handle(r.id) == h) {
        // A roof drawn or edited by hand has no walls to be made from again: only its edges change.
        let command = (!r.manual && !r.hand_edited).then_some("roof.edit");
        let mut rows = if command.is_some() { style_rows(model, r) } else { edge_rows(r).into() };
        rows.push(ArchField { key: "pitch", label: "Pitch rise", value: json!(r.in_12(r.pitch_rise)), input: Number, command });
        rows.extend(fields(r, ROOF, command));
        for row in rows.iter_mut().filter(|row| matches!(row.key, "fascia" | "soffit")) {
            row.command = Some("roof.edit");
        }
        rows.extend(super::framing_fields::roof_rows(model, r));
        return make("Roof", roof_label(r.id), rows);
    }
    if let Some(s) = model.stairs.iter().find(|s| stair_handle(s.id) == h) {
        let mut f = shape_rows(s);
        f.extend(fields(s, STAIR, Some("stair.edit")));
        f.extend(fields(s, STAIR_FACTS, None));
        return make("Stair", stair_label(s.id), f);
    }
    if let Some(r) = model.railings.iter().find(|r| railing_handle(r.id) == h) {
        return make("Railing", railing_label(r.id), fields(r, RAILING, None));
    }
    if let Some(f) = model.foundations.iter().find(|f| foundation_handle(f.id) == h) {
        return make("Foundation", foundation_label(f.id), fields(f, FOUNDATION, Some("foundation.edit")));
    }
    if let Some(c) = model.cabinets.iter().find(|c| cabinet_handle(c.id) == h) {
        let mut rows = fields(c, CABINET, Some("cabinet.edit"));
        rows.push(ArchField {
            key: "hardwareFinish",
            label: "Hardware finish",
            value: c.hardware_finish.as_ref().map(|f| Value::String(f.clone())).unwrap_or(Value::Null),
            input: Input::ChoiceDynamic(hardware_finishes()),
            command: Some("cabinet.edit"),
        });
        return make("Cabinet", cabinet_label(c.id), rows);
    }
    if let Some(c) = model.fixtures.iter().find(|c| fixture_handle(c.id) == h) {
        let mut rows = fields(c, FIXTURE, Some("fixture.edit"));
        rows.push(ArchField {
            key: "kind",
            label: "Kind",
            value: Value::String(c.kind.key().to_string()),
            input: Input::ChoiceDynamic(fixture_kinds()),
            command: Some("fixture.edit"),
        });
        return make("Fixture", fixture_label(c.id), rows);
    }
    if let Some(c) = model.countertops.iter().find(|c| countertop_handle(c.id) == h) {
        return make("Countertop", countertop_label(c.id), fields(c, COUNTERTOP, Some("countertop.edit")));
    }
    if let Some(b) = model.backsplashes.iter().find(|b| backsplash_handle(b.id) == h) {
        let mut f = fields(b, BACKSPLASH, Some("backsplash.edit"));
        f.extend(fields(b, BACKSPLASH_FACTS, None));
        return make("Backsplash", backsplash_label(b.id), f);
    }
    if let Some(e) = model.electrical.iter().find(|e| electrical_handle(e.id) == h) {
        let mut rows = fields(e, ELECTRICAL, Some("electrical.edit"));
        rows.push(ArchField {
            key: "style",
            label: "Style",
            value: Value::String(e.style.key().to_string()),
            input: Input::Choice(&["toggle", "decorator"]),
            command: Some("electrical.edit"),
        });
        rows.push(ArchField {
            key: "gangs",
            label: "Gangs",
            value: Value::Number((e.gangs as u64).into()),
            input: Input::Number,
            command: Some("electrical.edit"),
        });
        if e.kind == ElectricalKind::Combo {
            rows.push(ArchField {
                key: "ports",
                label: "Ports",
                value: Value::Array(e.ports.iter().map(|p| Value::String(p.key().to_string())).collect()),
                input: Input::Choice(&["data", "phone", "coax", "hdmi", "usb"]),
                command: Some("electrical.edit"),
            });
        }
        return make("Electrical", electrical_label(e.id), rows);
    }
    if let Some(l) = model.lights.iter().find(|l| light_handle(l.id) == h) {
        return make("Light Fixture", light_label(l.id), fields(l, LIGHT, Some("lightfixture.edit")));
    }
    if let Some(t) = model.trays.iter().find(|t| tray_handle(t.id) == h) {
        return make("Tray Ceiling", tray_label(t.id), fields(t, TRAY, Some("tray.edit")));
    }
    if let Some(s) = model.soffits.iter().find(|s| soffit_handle(s.id) == h) {
        return make("Soffit", soffit_label(s.id), fields(s, SOFFIT, Some("soffit.edit")));
    }
    if let Some(p) = model.posts.iter().find(|p| post_handle(p.id) == h) {
        let mut rows = fields(p, POST, Some("post.edit"));
        rows.extend(super::timber_fields::post_rows(p));
        return make("Post", post_label(p.id), rows);
    }
    if let Some(v) = model.views.iter().find(|v| cadcraft_doc::arch::view_handle(v.id) == h) {
        return make("View", cadcraft_doc::arch::view_label(v.id), super::framing_fields::view_rows(v));
    }
    if let Some(b) = model.beams.iter().find(|b| beam_handle(b.id) == h) {
        let mut rows = fields(b, BEAM, Some("beam.edit"));
        rows.extend(super::timber_fields::beam_rows(b));
        return make("Beam", beam_label(b.id), rows);
    }
    if let Some(d) = model.dormers.iter().find(|d| dormer_handle(d.id) == h) {
        let title = if d.kind == DormerKind::Skylight { "Skylight" } else { "Dormer" };
        return make(title, dormer_label(d.id), dormer_rows(d));
    }
    if let Some(m) = model.molding_lines.iter().find(|m| molding_line_handle(m.id) == h) {
        return make("Molding Line", molding_line_label(m.id), fields(m, MOLDING, Some("moldingline.edit")));
    }
    if let Some(f) = model.furnishings.iter().find(|f| furnishing_handle(f.id) == h) {
        let mut rows = fields(f, FURNISHING, Some("furnishing.edit"));
        rows.extend(fields(f, FURNISHING_FACTS, None));
        return make("Furnishing", furnishing_label(f.id), rows);
    }
    if let Some(p) = model.plants.iter().find(|p| plant_handle(p.id) == h) {
        return make("Plant", plant_label(p.id), fields(p, PLANT, None));
    }
    None
}

/// The value as the row shows it: lengths in the drawing's units (LUNITS, LUPREC), so what is
/// shown reads back through the same parser.
pub(super) fn display(f: &ArchField, lunits: i64, luprec: i64) -> String {
    match (&f.value, &f.input) {
        (Value::Null, _) => String::new(),
        (Value::Number(n), Length) => cadcraft_engine::units::format_distance(n.as_f64().unwrap_or(0.0), lunits, luprec),
        // A switch row that somehow holds a number shows it as stored, not reformatted.
        (Value::Number(n), Bool) => n.to_string(),
        (Value::Number(n), _) => n.as_f64().map_or_else(|| n.to_string(), |v| format!("{v:.4}")),
        (Value::Bool(b), _) => crate::i18n::t(if *b { "Yes" } else { "No" }).to_string(),
        (Value::String(s), Choice(options)) => options.iter().find(|o| o.eq_ignore_ascii_case(s)).map_or_else(|| s.clone(), |o| (*o).to_string()),
        (Value::String(s), Input::ChoiceDynamic(options)) => options.iter().find(|o| o.eq_ignore_ascii_case(s)).cloned().unwrap_or_else(|| s.clone()),
        (Value::String(s), _) => s.clone(),
        (other, _) => other.to_string(),
    }
}

/// The command and parameters that set field `key` of `obj` to `value`; `None` when no command
/// edits that field.
pub(super) fn edit_call(obj: &ArchObject, key: &str, value: Value) -> Option<(&'static str, Value)> {
    let f = obj.fields.iter().find(|f| f.key == key)?;
    let cmd = f.command?;
    if cmd == "arch.status" {
        // The row shows the display names; `arch.status` takes the word, as a list of ids.
        // The key names the kind, so the id is qualified: a bare `r0` is a deck or a roof.
        let kind = key.strip_prefix("status:")?;
        let word = value.as_str().and_then(super::status_fields::word_of)?;
        return Some((cmd, json!({ "ids": [format!("{kind}/{}", obj.id)], "status": word })));
    }
    if cmd == "wall.gable" {
        return Some((cmd, json!({ "id": obj.id, "gable": value })));
    }
    if cmd == "wall.roof" {
        return Some((cmd, json!({ "id": obj.id, key: value })));
    }
    if cmd == "material" && key == "floorFinish" {
        // `material` takes the target as its key (`rooms`: the ids) and the finish name.
        return Some((cmd, json!({ "rooms": [obj.id], "finish": value })));
    }
    if cmd == "opening.edit" && matches!(key, "shutters" | "shutterWidth" | "shutterMaterial" | "shutterHardware") {
        if key == "shutters" && value == Value::String("none".to_string()) {
            return Some((cmd, json!({ "id": obj.id, "shutters": Value::Null })));
        }
        let mut payload = shutter_payload_from_fields(obj);
        match key {
            "shutters" => {
                payload.insert("kind".to_string(), value);
            }
            "shutterWidth" => {
                payload.insert("width".to_string(), whole_number(value));
            }
            "shutterMaterial" => {
                payload.insert("material".to_string(), value);
            }
            "shutterHardware" => {
                payload.insert("hardware".to_string(), value);
            }
            _ => {}
        }
        return Some((cmd, json!({ "id": obj.id, "shutters": Value::Object(payload) })));
    }
    if cmd == "opening.edit"
        && matches!(key, "windowBox" | "windowBoxWidth" | "windowBoxDepth" | "windowBoxHeight" | "windowBoxMaterial" | "windowBoxPlants")
    {
        if key == "windowBox" && value == Value::String("none".to_string()) {
            return Some((cmd, json!({ "id": obj.id, "windowBox": Value::Null })));
        }
        let mut payload = window_box_payload_from_fields(obj);
        match key {
            "windowBoxWidth" => {
                payload.insert("width".to_string(), whole_number(value));
            }
            "windowBoxDepth" => {
                payload.insert("depth".to_string(), whole_number(value));
            }
            "windowBoxHeight" => {
                payload.insert("height".to_string(), whole_number(value));
            }
            "windowBoxMaterial" => {
                payload.insert("material".to_string(), value);
            }
            "windowBoxPlants" => match value.as_str() {
                Some(item) if !item.trim().is_empty() => {
                    payload.insert("plants".to_string(), json!({ "item": item }));
                }
                _ => {
                    payload.insert("plants".to_string(), Value::Null);
                }
            },
            _ => {}
        }
        return Some((cmd, json!({ "id": obj.id, "windowBox": Value::Object(payload) })));
    }
    if cmd == "opening.edit" && matches!(key, "handle" | "function" | "deadbolt" | "hinges" | "finish") {
        let clear = key == "handle" && value == Value::String("none".to_string());
        if clear {
            return Some((cmd, json!({ "id": obj.id, "hardware": Value::Null })));
        }
        let mut payload = hardware_payload_from_fields(obj);
        payload.insert(key.to_string(), whole_number(value.clone()));
        return Some((cmd, json!({ "id": obj.id, "hardware": Value::Object(payload) })));
    }
    // A key may name its part before a colon.
    let param = key.rsplit(':').next().unwrap_or(key);
    // The settings of the whole house are no object's.
    if cmd == "framing" {
        return Some((cmd, json!({ param: value })));
    }
    Some((cmd, json!({ "id": obj.id, param: value })))
}

/// Draws `obj`'s rows; returns the command call an edit made.
pub(super) fn rows(ui: &mut egui::Ui, obj: &ArchObject, lunits: i64, luprec: i64, bad: &mut Option<String>) -> Option<(&'static str, Value)> {
    let mut call = None;
    for f in &obj.fields {
        let shown = display(f, lunits, luprec);
        let label = f.label;
        // The row's label names its control for screen readers.
        ui.name_inputs(crate::i18n::t(label).to_string(), |ui| {
            prop_row(ui, label, |ui| {
                let id = ui.scope_id().with(("arch", &obj.id, f.key));
                if f.command.is_none() {
                    read_only(ui, &shown);
                    return;
                }
                let value = match &f.input {
                    Length if super::framing_fields::can_be_empty(f.key) => {
                        let text = edit_field(ui, id, shown.clone());
                        if text.as_ref().is_some_and(|t| t.trim().is_empty()) { Some(Value::Null) } else { number(text, bad).map(|v| json!(v)) }
                    }
                    Length | Number => number(edit_field(ui, id, shown.clone()), bad).map(|v| json!(v)),
                    Text => edit_field(ui, id, shown.clone()).map(Value::String),
                    Bool => {
                        let mut on = match f.key {
                            "gable" | "roof_directive" => {
                                matches!(f.value, Value::String(ref s) if s == "gable") || f.value.as_bool().unwrap_or(false)
                            }
                            _ => f.value.as_bool().unwrap_or(false),
                        };
                        let text = crate::i18n::t(if on { "Yes" } else { "No" });
                        ui.checkbox(&mut on, text).changed().then(|| json!(on))
                    }
                    Choice(options) => pick_menu(ui, &shown, options.iter().map(|o| (*o).to_string())).map(Value::String),
                    Input::ChoiceDynamic(options) => pick_menu(ui, &shown, options.iter().cloned()).map(Value::String),
                };
                if let Some(v) = value {
                    call = edit_call(obj, f.key, v);
                }
            });
        });
    }
    call
}

/// A group header, as the palette draws General and Geometry.
fn group(ui: &mut egui::Ui, title: &str) {
    let t = crate::theme::Tokens::get();
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 20.0), egui::Sense::hover());
    ui.painter().rect_filled(r.shrink2(egui::vec2(6.0, 1.0)), 2.0, t.chrome_dark);
    ui.painter().text(egui::pos2(r.left() + 12.0, r.center().y), egui::Align2::LEFT_CENTER, crate::i18n::t(title), crate::theme::small(), t.text_dim);
}

/// Draws what the whole house is framed with, when it has a frame.
pub(super) fn house_framing(ui: &mut egui::Ui, app: &mut CadApp, lunits: i64, luprec: i64) {
    let fields = app.session.doc().map(|d| super::framing_fields::house_rows(&d.arch)).unwrap_or_default();
    if fields.is_empty() {
        return;
    }
    let house = ArchObject { title: "Framing of the house", id: "house".into(), fields };
    group(ui, house.title);
    let mut bad = None;
    if let Some((cmd, params)) = rows(ui, &house, lunits, luprec, &mut bad)
        && let Err(e) = app.run(cmd, params)
    {
        app.session.echo(e);
    }
    report_bad(app, bad);
}

/// Draws the arch object `h` when it is one; `true` when the palette drew it. An edit runs the
/// kind's edit command.
pub(super) fn section(ui: &mut egui::Ui, app: &mut CadApp, h: Handle, lunits: i64, luprec: i64) -> bool {
    let Some(obj) = app.session.doc().ok().and_then(|d| describe(&d.arch, h)) else { return false };
    group(ui, obj.title);
    let mut bad = None;
    let mut call = rows(ui, &obj, lunits, luprec, &mut bad);
    let model = app.session.doc().ok().map(|d| &d.arch);
    let slopes = model.map(|m| super::framing_fields::slopes_of(m, h)).unwrap_or_default();
    if slopes.len() > 1 {
        egui::CollapsingHeader::new(crate::tl!("Rafters of single slopes")).id_salt(("slopes", &obj.id)).show(ui, |ui| {
            for (slope, wall) in &slopes {
                let over = wall.map(cadcraft_doc::arch::wall_label);
                group(ui, &over.map_or_else(|| slope.id.clone(), |w| crate::tf!("{slope} over {wall}", slope = slope.id, wall = w).to_string()));
                call = rows(ui, slope, lunits, luprec, &mut bad).or(call.take());
            }
        });
    }
    for note in model.map(|m| super::framing_fields::notes_of(m, h)).unwrap_or_default() {
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.add(egui::Label::new(egui::RichText::new(note).font(crate::theme::small())).wrap());
        });
    }
    if obj.fields.iter().any(|f| f.command.is_none()) {
        ui.label(crate::tl!("Fields without an edit command are shown read-only."));
    }
    if obj.title == "Wall" && ui.button(crate::tl!("Wall Types...")).clicked() {
        crate::wall_types::open(app, obj.fields.iter().find(|f| f.key == "type").and_then(|f| f.value.as_str()));
    }
    if let Some((cmd, params)) = call
        && let Err(e) = app.run(cmd, params)
    {
        app.session.echo(e.to_string());
    }
    report_bad(app, bad);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::ArchId;
    use cadcraft_engine::Session;

    /// A closed square house: a hinged door (`o0`) and a window (`o1`) on the south wall.
    fn house() -> CadApp {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], "closed": true })).expect("a wall");
        app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "hinged" })).expect("a door");
        app.run("window", json!({ "wall": "w0", "offset": 7.0, "width": 1.0, "height": 1.2 })).expect("a window");
        app
    }

    fn object(app: &CadApp, h: cadcraft_doc::Handle) -> ArchObject {
        describe(&app.session.doc().expect("a drawing").arch, h).expect("an arch object")
    }

    /// A session with one furnishing placed, as the read-only facts rows need.
    fn app_with_furnishing() -> CadApp {
        crate::start_page::install_library_readers();
        let mut s = Session::new();
        s.execute("library.place", &json!({"item": "armchair", "at": [12.0, 9.0], "rotation": 0.0})).expect("a furnishing");
        CadApp::new(s, crate::Services::default())
    }

    /// A hinged door shows the hardware group; a window does not.
    #[test]
    fn hardware_group_is_hidden_on_a_window() {
        let app = house();
        let door = object(&app, cadcraft_doc::arch::opening_handle(ArchId(0)));
        assert_eq!(door.title, "Door");
        for key in ["handle", "function", "deadbolt", "hinges", "finish"] {
            assert!(door.fields.iter().any(|f| f.key == key), "{key} is a hardware row of a hinged door");
        }
        // The rows of its trim and frame name their part before a colon and have commands of their own;
        // the Status row is `arch.status`, not `opening.edit`.
        assert!(door.fields.iter().filter(|f| !f.key.contains(':')).all(|f| f.command == Some("opening.edit")));
        assert!(door.fields.iter().any(|f| f.key == "status:opening" && f.command == Some("arch.status")));

        let window = object(&app, cadcraft_doc::arch::opening_handle(ArchId(1)));
        assert_eq!(window.title, "Window");
        for key in ["handle", "function", "deadbolt", "hinges", "finish"] {
            assert!(!window.fields.iter().any(|f| f.key == key), "a window has no {key} row");
        }
        assert!(window.fields.iter().any(|f| f.key == "width"), "the window keeps its own rows");
    }

    /// Every hardware row queues ONE `opening.edit` carrying the whole hardware object; Handle
    /// None clears it, and a whole number typed into Hinges is sent as a whole number.
    #[test]
    fn door_hardware_edit_queues_one_opening_edit_with_the_whole_set() {
        let app = house();
        let obj = object(&app, cadcraft_doc::arch::opening_handle(ArchId(0)));
        let finish = hardware_finishes().into_iter().next().expect("a hardware finish");
        for (key, value) in
            [("function", json!("privacy")), ("deadbolt", json!(true)), ("hinges", json!(4.0)), ("hinges", json!(4)), ("finish", json!(finish))]
        {
            let (cmd, params) = edit_call(&obj, key, value.clone()).expect("an edit");
            assert_eq!(cmd, "opening.edit", "{key} is edited by opening.edit");
            assert_eq!(params["id"], json!("o0"));
            let hw = params.get("hardware").and_then(Value::as_object).expect("the whole hardware object");
            assert_eq!(hw.len(), 5, "the whole set travels in the one call for {key}");
            if key == "hinges" {
                assert_eq!(hw["hinges"], json!(4), "a float is sent as a whole number");
            }
            if key == "function" {
                assert_eq!(hw["function"], json!("privacy"));
            }
        }
        let (_, params) = edit_call(&obj, "handle", json!("none")).expect("the clear");
        assert!(params["hardware"].is_null(), "Handle None sends no hardware");
        assert_eq!(params["id"], json!("o0"));
    }

    /// The cabinet's Hardware finish row is one `cabinet.edit` on the cabinet's own id.
    #[test]
    fn cabinet_hardware_finish_row_is_one_cabinet_edit() {
        let mut s = Session::new();
        s.execute("cabinet", &json!({ "kind": "base", "at": [1.0, 1.0], "width": 0.6 })).expect("a cabinet");
        let app = CadApp::new(s, crate::Services::default());
        let obj = object(&app, cadcraft_doc::arch::cabinet_handle(ArchId(0)));
        assert_eq!(obj.title, "Cabinet");
        assert_eq!(obj.id, "cb0");
        let row = obj.fields.iter().find(|f| f.key == "hardwareFinish").expect("a Hardware finish row");
        assert_eq!(row.command, Some("cabinet.edit"));
        assert!(matches!(row.input, Input::ChoiceDynamic(ref o) if *o == hardware_finishes()));
        let (cmd, params) = edit_call(&obj, "hardwareFinish", json!(hardware_finishes()[0])).expect("the edit");
        assert_eq!(cmd, "cabinet.edit");
        assert_eq!(params, json!({ "id": "cb0", "hardwareFinish": hardware_finishes()[0] }));
        // A row with no command edits nothing rather than pretending.
        let width = obj.fields.iter().find(|f| f.key == "width").expect("a width row");
        assert_eq!(width.command, Some("cabinet.edit"));
        assert!(edit_call(&obj, "noSuchKey", json!(1)).is_none(), "an unknown key edits nothing");
    }

    /// A row shows its value: a length in the drawing's units, a switch as Yes/No, a choice by
    /// name, and nothing at all when the object stores none.
    #[test]
    fn display_shows_a_length_a_switch_and_a_choice() {
        let row = |key: &'static str, value: Value, input: Input| ArchField { key, label: key, value, input, command: None };
        let shown = display(&row("width", json!(2.0), Length), 2, 3);
        assert!(!shown.is_empty(), "a length is shown");
        assert_eq!(display(&row("counter", json!(true), Bool), 2, 3), crate::i18n::t("Yes"));
        assert_eq!(display(&row("counter", json!(false), Bool), 2, 3), crate::i18n::t("No"));
        assert_eq!(display(&row("handle", json!("lever"), Choice(&["none", "knob", "lever", "handleset"])), 2, 3), "lever");
        // A value the list does not know is still shown as stored, not dropped.
        assert_eq!(display(&row("handle", json!("weird"), Choice(&["none", "knob"])), 2, 3), "weird");
        assert_eq!(display(&row("name", Value::Null, Text), 2, 3), String::new());
    }

    /// A handle that is no architectural object describes as `None`, so the palette leaves the
    /// object's own section to the drafting rows.
    #[test]
    fn describe_of_a_handle_that_is_no_arch_object_is_none() {
        let app = house();
        let arch = &app.session.doc().expect("a drawing").arch;
        assert!(describe(arch, cadcraft_doc::Handle(0x1234)).is_none(), "an ordinary handle");
        assert!(describe(arch, cadcraft_doc::Handle(u64::MAX)).is_none(), "a huge handle");
    }

    /// A handle inside an architectural range that names no stored object describes as `None` too.
    #[test]
    fn describe_of_a_handle_inside_the_arch_range_that_names_nothing_is_none() {
        let app = house();
        let arch = &app.session.doc().expect("a drawing").arch;
        assert!(describe(arch, arch_handle(ArchId(u32::MAX))).is_none(), "no wall of that id");
        assert!(describe(arch, opening_handle(ArchId(u32::MAX))).is_none(), "no opening of that id");
        assert!(describe(arch, cabinet_handle(ArchId(u32::MAX))).is_none(), "no cabinet of that id");
    }

    /// The hardware rows follow the door's own type, not the spelling of its style: a pocket door
    /// that is told to swing shows them, and a hinged door of the sliding type shows none.
    #[test]
    fn hinged_hardware_rows_follow_the_door_type() {
        let mut app = house();
        app.run("door", json!({ "wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.1, "style": "pocket", "operation": "swing" }))
            .expect("a pocket door that swings");
        let swinging = object(&app, cadcraft_doc::arch::opening_handle(ArchId(2)));
        assert_eq!(swinging.title, "Door");
        assert!(swinging.fields.iter().any(|f| f.key == "handle"), "a door whose type swings shows the hardware rows");

        let mut app = house();
        app.run("door", json!({ "wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.1, "style": "hinged", "operation": "sliding" }))
            .expect("a hinged door of the sliding type");
        let quiet = object(&app, cadcraft_doc::arch::opening_handle(ArchId(2)));
        assert_eq!(quiet.title, "Door");
        assert!(!quiet.fields.iter().any(|f| f.key == "handle"), "the type decides, not the style");
    }

    /// A door with a style that resolves to Swing operation shows hardware rows.
    #[test]
    fn door_with_swing_operation_shows_hardware_rows() {
        let mut app = house();
        app.run("door", json!({ "wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.1, "style": "hinged" })).unwrap();
        let obj = object(&app, cadcraft_doc::arch::opening_handle(ArchId(2)));
        assert!(obj.fields.iter().any(|f| f.key == "handle"), "a door with swing operation shows hardware rows");
    }

    /// A door with a style that resolves to Sliding operation does NOT show hardware rows.
    #[test]
    fn door_with_sliding_operation_hides_hardware_rows() {
        let mut app = house();
        app.run("door", json!({ "wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.1, "style": "sliding" })).unwrap();
        let obj = object(&app, cadcraft_doc::arch::opening_handle(ArchId(2)));
        assert!(!obj.fields.iter().any(|f| f.key == "handle"), "a door with sliding operation hides hardware rows");
    }

    /// A door with an explicit operation that is Swing shows hardware rows even if the style is Sliding.
    #[test]
    fn door_with_explicit_swing_operation_shows_hardware_rows() {
        let mut app = house();
        app.run("door", json!({ "wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.1, "style": "sliding", "operation": "swing" })).unwrap();
        let obj = object(&app, cadcraft_doc::arch::opening_handle(ArchId(2)));
        assert!(obj.fields.iter().any(|f| f.key == "handle"), "a door with explicit swing operation shows hardware rows");
    }

    /// A whole number typed into a row arrives as a float; a number a command's whole field cannot
    /// hold (negative, huge, or not whole at all) is sent as it is rather than truncated.
    #[test]
    fn whole_number_leaves_what_it_cannot_send_as_a_whole_number() {
        assert_eq!(whole_number(json!(4.0)), json!(4), "a whole float is a whole number");
        assert_eq!(whole_number(json!(4)), json!(4), "a whole number stays one");
        assert_eq!(whole_number(json!(0.0)), json!(0), "zero is whole");
        assert_eq!(whole_number(json!(2.5)), json!(2.5), "a fraction is left alone");
        assert_eq!(whole_number(json!(-1.0)), json!(-1.0), "a negative count is left alone");
        assert_eq!(whole_number(json!(1e300)), json!(1e300), "a huge value is left alone");
        assert_eq!(whole_number(json!("4")), json!("4"), "a string is left alone");
        assert_eq!(whole_number(json!(true)), json!(true), "a switch is left alone");
        assert_eq!(whole_number(Value::Null), Value::Null, "nothing is left alone");
    }

    /// The wall's Gable End row reads the stored directive as the switch it draws, and one edit
    /// toggles it in the model.
    #[test]
    fn gable_row_is_a_switch_on_the_walls_own_directive() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).expect("a wall");
        let handle = cadcraft_doc::arch::arch_handle(ArchId(0));
        let row = |app: &CadApp| {
            let obj = object(app, handle);
            obj.fields.into_iter().find(|f| f.key == "gable").expect("a Gable End row")
        };
        assert_eq!(row(&app).value, json!("auto"), "an unset directive reads as the model stores it");
        assert_eq!(row(&app).input, Bool, "the row draws a Yes/No switch");
        let (cmd, params) = edit_call(&object(&app, handle), "gable", json!(true)).expect("the edit");
        assert_eq!(cmd, "wall.gable");
        assert_eq!(params, json!({ "id": "w0", "gable": true }), "the row's own parameters");
        app.run(cmd, params).expect("wall.gable");
        assert_eq!(row(&app).value, json!("gable"), "the model is read back after the edit");
        app.run("wall.gable", json!({ "id": "w0", "gable": false })).expect("wall.gable");
        assert_eq!(row(&app).value, json!("hip"), "a hip directive reads back as stored");
    }

    /// The Status row queues one `arch.status` with the object's id as a list, the display
    /// name translated to the command's word, and No mark as `none`.
    #[test]
    fn status_row_queues_one_arch_status_with_ids() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).expect("a wall");
        let obj = object(&app, cadcraft_doc::arch::arch_handle(ArchId(0)));
        let row = obj.fields.iter().find(|f| f.key == "status:wall").expect("a Status row");
        assert_eq!(row.value, json!("Existing"), "before the first mark it reads existing");
        assert_eq!(
            edit_call(&obj, "status:wall", json!("To be demolished")),
            Some(("arch.status", json!({ "ids": ["wall/w0"], "status": "demolish" })))
        );
        assert_eq!(edit_call(&obj, "status:wall", json!("No mark")), Some(("arch.status", json!({ "ids": ["wall/w0"], "status": "none" }))));
        assert_eq!(edit_call(&obj, "status:wall", json!("gone")), None, "a word the row does not offer queues nothing");
        // A roof and a deck are both `r0`: the roof's row sends `roof/r0`, not `r0`.
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true })).expect("a wall");
        app.run("roofauto", json!({ "style": "gable" })).expect("a roof");
        app.run("deck", json!({ "polygon": [[12.0, 0.0], [16.0, 0.0], [16.0, 3.0], [12.0, 3.0], [12.0, 0.0]] })).expect("a deck");
        let roof = object(&app, cadcraft_doc::arch::roof_handle(ArchId(0)));
        assert_eq!(edit_call(&roof, "status:roof", json!("New")), Some(("arch.status", json!({ "ids": ["roof/r0"], "status": "new" }))));
    }

    /// A row with no command never queues one, however it is edited; the object's editable rows
    /// still do.
    #[test]
    fn read_only_rows_queue_no_command() {
        let app = app_with_furnishing();
        let obj = object(&app, cadcraft_doc::arch::furnishing_handle(ArchId(0)));
        for key in ["name", "category"] {
            let row = obj.fields.iter().find(|f| f.key == key).expect("a facts row");
            assert_eq!(row.command, None, "{key} is read-only");
            assert!(edit_call(&obj, key, json!("x")).is_none(), "{key} queues nothing");
        }
        let (cmd, params) = edit_call(&obj, "elevation", json!(0.9)).expect("the elevation edits");
        assert_eq!(cmd, "furnishing.edit");
        assert_eq!(params, json!({ "id": obj.id, "elevation": 0.9 }), "one command on the object's id");
        assert!(edit_call(&obj, "noSuchKey", json!(1)).is_none(), "an unknown key queues nothing");
    }

    /// The Ports row belongs to a combination plate only: a duplex plate carries no such row, and
    /// the combo's row queues one `electrical.edit` on the device's own id.
    #[test]
    fn electrical_ports_row_is_only_on_a_combo_plate() {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], "closed": true })).expect("a wall");
        s.execute("outlet", &json!({ "kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left" })).expect("a duplex");
        s.execute(
            "outlet",
            &json!({ "kind": "combo", "wall": "w0", "offset": 2.0, "side": "left", "style": "toggle", "gangs": 2, "ports": ["data", "usb"] }),
        )
        .expect("a combo");
        let app = CadApp::new(s, crate::Services::default());
        let duplex = object(&app, cadcraft_doc::arch::electrical_handle(ArchId(0)));
        assert_eq!(duplex.title, "Electrical");
        assert!(!duplex.fields.iter().any(|f| f.key == "ports"), "a duplex plate has no Ports row");
        let combo = object(&app, cadcraft_doc::arch::electrical_handle(ArchId(1)));
        let ports = combo.fields.iter().find(|f| f.key == "ports").expect("a combo plate has a Ports row");
        assert_eq!(ports.command, Some("electrical.edit"));
        let (cmd, params) = edit_call(&combo, "ports", json!(["data"])).expect("the edit");
        assert_eq!(cmd, "electrical.edit");
        assert_eq!(params, json!({ "id": combo.id, "ports": ["data"] }), "one command on the device's id");
    }

    /// A hardware edit is read back through the same rows, so the Properties panel shows what the
    /// model now holds rather than the values it was opened with.
    #[test]
    fn door_hardware_rows_read_the_model_after_an_edit() {
        let mut app = house();
        let handle = cadcraft_doc::arch::opening_handle(ArchId(0));
        let obj = object(&app, handle);
        let (cmd, params) = edit_call(&obj, "function", json!("privacy")).expect("an edit");
        app.run(cmd, params).expect("opening.edit");

        let after = object(&app, handle);
        let function = after.fields.iter().find(|f| f.key == "function").expect("a Function row");
        assert_eq!(function.value, json!("privacy"));
        assert_eq!(display(&function, 2, 3), "privacy", "the row shows the new value");
    }

    /// A window's Shutters row adds a pair of louvred shutters, and its size row edits the pair
    /// with one `opening.edit` carrying the whole set; `none` takes the pair away.
    #[test]
    fn window_shutters_rows_add_and_edit_a_pair() {
        let mut app = house();
        let handle = cadcraft_doc::arch::opening_handle(ArchId(1));
        let obj = object(&app, handle);
        let row = obj.fields.iter().find(|f| f.key == "shutters").expect("a Shutters row");
        assert_eq!(row.value, json!("none"));
        let (cmd, params) = edit_call(&obj, "shutters", json!("panelled")).expect("an edit");
        assert_eq!(cmd, "opening.edit");
        assert_eq!(params, json!({ "id": obj.id, "shutters": { "kind": "panelled" } }));
        app.run(cmd, params).expect("opening.edit");
        let after = object(&app, handle);
        assert_eq!(after.fields.iter().find(|f| f.key == "shutters").unwrap().value, json!("panelled"));
        assert!(after.fields.iter().any(|f| f.key == "shutterWidth"));
        let (cmd, params) = edit_call(&after, "shutterWidth", json!(0.4)).expect("an edit");
        assert_eq!(params, json!({ "id": after.id, "shutters": { "kind": "panelled", "width": 0.4, "material": Value::Null, "hardware": false } }));
        app.run(cmd, params).expect("opening.edit");
        let (cmd, params) = edit_call(&object(&app, handle), "shutters", json!("none")).expect("an edit");
        assert_eq!(params, json!({ "id": obj.id, "shutters": Value::Null }));
    }

    /// A window's Window box row adds a default box, and its width row edits it.
    #[test]
    fn window_window_box_rows_add_and_edit_a_box() {
        let mut app = house();
        let handle = cadcraft_doc::arch::opening_handle(ArchId(1));
        let obj = object(&app, handle);
        let row = obj.fields.iter().find(|f| f.key == "windowBox").expect("a Window box row");
        assert_eq!(row.value, json!("none"));
        let (cmd, params) = edit_call(&obj, "windowBox", json!("default")).expect("an edit");
        assert_eq!(cmd, "opening.edit");
        assert_eq!(params, json!({ "id": obj.id, "windowBox": {} }));
        app.run(cmd, params).expect("opening.edit");
        let after = object(&app, handle);
        assert_eq!(after.fields.iter().find(|f| f.key == "windowBox").unwrap().value, json!("default"));
        assert!(after.fields.iter().any(|f| f.key == "windowBoxWidth"));
        let (cmd, params) = edit_call(&after, "windowBoxWidth", json!(1.6)).expect("an edit");
        assert_eq!(
            params,
            json!({ "id": after.id, "windowBox": { "width": 1.6, "depth": Value::Null, "height": Value::Null, "material": Value::Null } })
        );
        app.run(cmd, params).expect("opening.edit");
        let (cmd, params) = edit_call(&object(&app, handle), "windowBox", json!("none")).expect("an edit");
        assert_eq!(params, json!({ "id": obj.id, "windowBox": Value::Null }));
    }

    /// Decision 50: hardware is asked for, never invented. Choosing a hardware row on a door that
    /// had none is one undo step, and undoing it leaves the door with no hardware at all.
    #[test]
    fn door_hardware_edit_is_undone_by_one_undo() {
        let mut app = house();
        assert!(app.session.doc().expect("a drawing").arch.openings[0].hardware.is_none(), "a door with no hardware asked for stores none");
        let obj = object(&app, cadcraft_doc::arch::opening_handle(ArchId(0)));
        let (cmd, params) = edit_call(&obj, "deadbolt", json!(true)).expect("an edit");
        app.run(cmd, params).expect("opening.edit");
        assert!(app.session.doc().expect("a drawing").arch.openings[0].hardware.as_ref().is_some_and(|h| h.deadbolt));

        app.run("undo", json!({})).expect("undo");
        assert!(app.session.doc().expect("a drawing").arch.openings[0].hardware.is_none(), "one undo step takes the hardware back off");
    }

    /// `display` shows what it cannot read back: an empty choice list, or a value of a shape the
    /// row does not draw. Nothing is dropped.
    #[test]
    fn display_shows_what_it_cannot_read_back() {
        let row = |key: &'static str, value: Value, input: Input| ArchField { key, label: key, value, input, command: None };
        assert_eq!(display(&row("kind", json!("sink"), Input::ChoiceDynamic(Vec::new())), 2, 3), "sink", "an empty list still shows the value");
        assert_eq!(
            display(&row("ports", json!(["data", "phone"]), Choice(&["data"])), 2, 3),
            r#"["data","phone"]"#,
            "another shape is shown as stored"
        );
        assert_eq!(display(&row("on", json!(1), Bool), 2, 3), "1", "a switch holding a number shows the number");
    }

    /// The wall's size and type rows run `wall.edit` and its Gable End toggle runs `wall.gable`. Its
    /// other rows are read-only: a field with no edit command queues nothing.
    #[test]
    fn the_walls_size_type_and_gable_rows_are_editable() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], "closed": true })).expect("a wall");
        let obj = object(&app, cadcraft_doc::arch::arch_handle(ArchId(0)));
        assert_eq!(obj.title, "Wall");
        assert_eq!(obj.id, "w0");
        let editable: Vec<&str> = obj.fields.iter().filter_map(|f| f.command.map(|_| f.key)).collect();
        assert_eq!(
            editable,
            ["thickness", "height", "exterior", "toCeiling", "gable", "roof", "pitch", "type", "trim:style", "cast:style", "status:wall"]
        );
        for f in obj.fields.iter().filter(|f| f.command.is_none()) {
            assert!(edit_call(&obj, f.key, json!(1)).is_none(), "the read-only row {} queues nothing", f.key);
        }
        assert_eq!(edit_call(&obj, "thickness", json!(0.2)), Some(("wall.edit", json!({ "id": "w0", "thickness": 0.2 }))));
        assert_eq!(edit_call(&obj, "toCeiling", json!(true)), Some(("wall.edit", json!({ "id": "w0", "toCeiling": true }))));
        let (cmd, params) = edit_call(&obj, "gable", json!(true)).expect("the gable edits");
        assert_eq!(cmd, "wall.gable");
        assert_eq!(params, json!({ "id": "w0", "gable": true }), "the toggle's own parameters");
    }

    /// Kinds the drawing holds none of describe as `None` at their own base handle, so the palette
    /// draws no empty section for them.
    #[test]
    fn describe_leaves_out_kinds_the_drawing_holds_none_of() {
        let app = house();
        let arch = &app.session.doc().expect("a drawing").arch;
        for h in [
            roof_handle(ArchId(0)),
            stair_handle(ArchId(0)),
            railing_handle(ArchId(0)),
            foundation_handle(ArchId(0)),
            countertop_handle(ArchId(0)),
            backsplash_handle(ArchId(0)),
            electrical_handle(ArchId(0)),
            light_handle(ArchId(0)),
            tray_handle(ArchId(0)),
            soffit_handle(ArchId(0)),
            molding_line_handle(ArchId(0)),
            fixture_handle(ArchId(0)),
            furnishing_handle(ArchId(0)),
            plant_handle(ArchId(0)),
        ] {
            assert!(describe(arch, h).is_none(), "no object of that kind is stored: {h:?}");
        }
    }

    /// A plain number row shows four decimals, so what is shown reads back through the same parser.
    #[test]
    fn a_plain_number_row_shows_four_decimals() {
        let row = ArchField { key: "underside", label: "Underside", value: json!(2.5), input: Number, command: None };
        assert_eq!(display(&row, 2, 3), "2.5000");
        let zero = ArchField { key: "hinges", label: "Hinges", value: json!(0), input: Number, command: None };
        assert_eq!(display(&zero, 2, 3), "0.0000");
    }
}
