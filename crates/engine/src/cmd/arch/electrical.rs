//! `outlet`, `switch`, `electrical.edit` and `electrical.delete` (phase 15).

use std::str::FromStr;

use cadcraft_arch::electrical::{device_room, device_symbol, place_device, plate_size, symbol_code};
use cadcraft_color::Color;
use cadcraft_doc::arch::{
    ArchId, ElectricalDevice, ElectricalKind, PlateStyle, Port, WallSide, electrical_handle, electrical_label, parse_electrical_label, room_label,
    wall_label,
};
use cadcraft_doc::{ArchModel, Handle};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::helpers::lwpoly;
use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

const OUTLET_KINDS: &[ElectricalKind] = &[
    ElectricalKind::Duplex,
    ElectricalKind::Gfci,
    ElectricalKind::Outlet240,
    ElectricalKind::Data,
    ElectricalKind::Phone,
    ElectricalKind::Coax,
    ElectricalKind::Hdmi,
    ElectricalKind::Usb,
    ElectricalKind::Combo,
];
const SWITCH_KINDS: &[ElectricalKind] = &[ElectricalKind::SinglePole, ElectricalKind::ThreeWay, ElectricalKind::Dimmer];

fn ensure_electrical_layers(doc: &mut cadcraft_doc::Drawing) {
    if doc.ensure_layer("E-POWR") {
        let idx = doc.layers.iter_mut().position(|l| l.name.eq_ignore_ascii_case("E-POWR")).unwrap();
        doc.layers[idx].color = Color::Index(1);
    }
    if doc.ensure_layer("E-LITE") {
        let idx = doc.layers.iter_mut().position(|l| l.name.eq_ignore_ascii_case("E-LITE")).unwrap();
        doc.layers[idx].color = Color::Index(2);
    }
    doc.ensure_layer("E-COMM");
    for layer in &mut doc.layers {
        match layer.name.as_str() {
            "E-POWR" => layer.color = Color::Index(1),
            "E-LITE" => layer.color = Color::Index(2),
            "E-COMM" => layer.color = Color::Index(4),
            _ => {}
        }
    }
}

fn parse_wall_id(doc: &cadcraft_doc::Drawing, raw: &Value, cmd: &str) -> Result<ArchId> {
    let text = raw.as_str().filter(|s| !s.trim().is_empty()).ok_or_else(|| bad(cmd, "`wall` must be a wall label such as `w0`"))?;
    let parsed = ArchId::from_str(text).map_err(|_| bad(cmd, format!("unknown wall `{text}`")))?;
    if doc.arch.wall(parsed).is_none() {
        return Err(bad(cmd, format!("wall `{text}` does not exist")));
    }
    Ok(parsed)
}

fn parse_side(raw: &Value, cmd: &str) -> Result<WallSide> {
    match raw.as_str().map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("left") => Ok(WallSide::Left),
        Some("right") => Ok(WallSide::Right),
        _ => Err(bad(cmd, "`side` must be `left` or `right`")),
    }
}

fn parse_level(doc: &cadcraft_doc::Drawing, raw: Option<&Value>, wall: ArchId, cmd: &str) -> Result<u32> {
    let wall_def = doc.arch.wall(wall).map(|w| w.base_level).unwrap_or(0);
    let value = match raw.filter(|v| !v.is_null()) {
        Some(v) => v,
        None => return Ok(wall_def),
    };
    if let Some(n) = value.as_u64() {
        let level = n as u32;
        if doc.arch.levels.iter().any(|l| l.index == level) {
            return Ok(level);
        }
    }
    if let Some(text) = value.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(index) = text.parse::<u32>() {
            if doc.arch.levels.iter().any(|l| l.index == index) {
                return Ok(index);
            }
        }
        if let Some(level) = doc.arch.levels.iter().find(|l| l.name == text).map(|l| l.index) {
            return Ok(level);
        }
    }
    Err(bad(cmd, format!("unknown level `{}`", value)))
}

fn parse_point(raw: &Value, cmd: &str) -> Result<Vec2> {
    let arr = raw.as_array().filter(|v| v.len() == 2).ok_or_else(|| bad(cmd, "`point` must be an `[x, y]` array"))?;
    let x = arr[0].as_f64().filter(|v| v.is_finite()).ok_or_else(|| bad(cmd, "`point[0]` must be a finite number"))?;
    let y = arr[1].as_f64().filter(|v| v.is_finite()).ok_or_else(|| bad(cmd, "`point[1]` must be a finite number"))?;
    Ok(Vec2::new(x, y))
}

fn parse_offset(raw: &Value, cmd: &str) -> Result<f64> {
    let off = raw.as_f64().filter(|v| v.is_finite()).ok_or_else(|| bad(cmd, "`offset` must be a finite number"))?;
    if !(0.0..=1e9).contains(&off) {
        return Err(bad(cmd, "`offset` must be a finite number"));
    }
    Ok(off)
}

fn parse_height(raw: Option<&Value>, cmd: &str, default: f64) -> Result<f64> {
    let Some(raw) = raw.filter(|v| !v.is_null()) else {
        return Ok(default);
    };
    let h = raw.as_f64().filter(|v| v.is_finite()).ok_or_else(|| bad(cmd, "`height` must be a finite number"))?;
    if !(0.0..=3.0).contains(&h) {
        return Err(bad(cmd, "`height` must be between 0 and 3 metres"));
    }
    Ok(h)
}

fn parse_kind(raw: Option<&Value>, cmd: &str, allowed: &[ElectricalKind]) -> Result<ElectricalKind> {
    let value = raw.ok_or_else(|| bad(cmd, "`kind` is required"))?;
    let text = value.as_str().ok_or_else(|| bad(cmd, "`kind` must be a string"))?;
    let kind = ElectricalKind::parse(text)
        .ok_or_else(|| bad(cmd, format!("`kind` must be one of {}", allowed.iter().map(|k| k.key()).collect::<Vec<_>>().join(" | "))))?;
    if !allowed.contains(&kind) {
        let names = allowed.iter().map(|k| k.key()).collect::<Vec<_>>().join(" | ");
        return Err(bad(cmd, format!("`kind` must be one of {names}; got `{text}`")));
    }
    Ok(kind)
}

fn parse_style(raw: Option<&Value>, cmd: &str) -> Result<PlateStyle> {
    let Some(raw) = raw.filter(|v| !v.is_null()) else {
        return Ok(PlateStyle::Toggle);
    };
    let lowered = raw.as_str().map(|s| s.trim().to_ascii_lowercase());
    let text = lowered.as_deref().ok_or_else(|| bad(cmd, "`style` must be `toggle` or `decorator`"))?;
    match text {
        "toggle" => Ok(PlateStyle::Toggle),
        "decorator" => Ok(PlateStyle::Decorator),
        _ => Err(bad(cmd, "`style` must be `toggle` or `decorator`")),
    }
}

fn parse_gangs(raw: Option<&Value>, cmd: &str) -> Result<u8> {
    let Some(raw) = raw.filter(|v| !v.is_null()) else {
        return Ok(1);
    };
    let n = raw.as_u64().filter(|n| (1..=4).contains(n)).ok_or_else(|| bad(cmd, "`gangs` must be an integer 1..=4"))?;
    Ok(n as u8)
}

fn parse_ports(raw: Option<&Value>, kind: ElectricalKind, cmd: &str) -> Result<Vec<Port>> {
    let Some(raw) = raw.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    if kind != ElectricalKind::Combo {
        return Err(bad(cmd, "`ports` is only valid for the `combo` kind"));
    }
    let arr = raw.as_array().ok_or_else(|| bad(cmd, "`ports` must be an array"))?;
    if arr.is_empty() || arr.len() > 6 {
        return Err(bad(cmd, "`ports` must have 1..=6 entries"));
    }
    let mut ports = Vec::new();
    for p in arr {
        let lowered = p.as_str().map(|s| s.trim().to_ascii_lowercase());
        let text = lowered.as_deref().ok_or_else(|| bad(cmd, "each `ports` entry must be a string"))?;
        let port = Port::parse(text).ok_or_else(|| bad(cmd, format!("unknown port `{text}`")))?;
        if ports.contains(&port) {
            return Err(bad(cmd, format!("duplicate port `{text}` in `ports`")));
        }
        ports.push(port);
    }
    Ok(ports)
}

fn build_device(
    doc: &cadcraft_doc::Drawing,
    cmd: &str,
    kind: ElectricalKind,
    wall_id: ArchId,
    offset: f64,
    side: WallSide,
    height: f64,
    counter: bool,
    level: u32,
) -> Result<(ElectricalDevice, cadcraft_arch::electrical::DevicePlace)> {
    let wall = doc.arch.wall(wall_id).ok_or_else(|| bad(cmd, format!("wall `{}` does not exist", wall_label(wall_id))))?;
    let level_def = doc.arch.levels.iter().find(|l| l.index == level).ok_or_else(|| bad(cmd, format!("unknown level `{level}`")))?;
    if !wall.spans_level(level_def, &doc.arch.levels) {
        return Err(bad(cmd, format!("level `{level}` does not fall within wall `{}`'s span", wall_label(wall_id))));
    }
    let device = ElectricalDevice { id: ArchId(0), kind, wall: wall_id, side, offset, height, counter, level, ..Default::default() };
    let place = place_device(&doc.arch, &device).map_err(|e| bad(cmd, e))?;
    Ok((device, place))
}

fn reply_device(cmd: &str, doc: &cadcraft_doc::Drawing, device: &ElectricalDevice, place: &cadcraft_arch::electrical::DevicePlace) -> Result<Value> {
    let _ = cmd;
    let id = doc.arch.electrical.iter().find(|d| d.id == device.id).ok_or_else(|| bad("electrical", "device was not added"))?;
    let room = device_room(&doc.arch, id).map(room_label).map(|label| Value::String(label)).unwrap_or(Value::Null);
    Ok(json!({
        "device": electrical_label(id.id),
        "handle": electrical_handle(id.id).hex(),
        "kind": id.kind.key(),
        "layer": id.kind.layer(),
        "at": [place.at.x, place.at.y],
        "z": place.z,
        "wall": wall_label(id.wall),
        "side": match id.side { WallSide::Left => "left", WallSide::Right => "right" },
        "offset": id.offset,
        "room": room,
    }))
}

fn run_device(s: &mut Session, cmd: &str, kind_allowed: &[ElectricalKind], allow_counter: bool, params: &Value) -> Result<Value> {
    let d = s.doc()?.clone();
    let wall = parse_wall_id(&d, params.get("wall").unwrap_or(&Value::Null), cmd)?;
    let side = parse_side(params.get("side").ok_or_else(|| bad(cmd, "`side` is required"))?, cmd)?;
    let kind = parse_kind(params.get("kind"), cmd, kind_allowed)?;
    let level = parse_level(&d, params.get("level"), wall, cmd)?;
    let height = parse_height(params.get("height"), cmd, kind.default_height())?;
    let style = parse_style(params.get("style"), cmd)?;
    let gangs = parse_gangs(params.get("gangs"), cmd)?;
    let ports = parse_ports(params.get("ports"), kind, cmd)?;
    let mut off = None;
    if let Some(value) = params.get("offset") {
        off = Some(parse_offset(value, cmd)?);
    } else if let Some(value) = params.get("point") {
        let point = parse_point(value, cmd)?;
        let wall = d.arch.wall(wall).ok_or_else(|| bad(cmd, format!("wall `{}` does not exist", wall_label(wall))))?;
        let dir = (wall.end - wall.start).normalized();
        if dir == Vec2::ZERO {
            return Err(bad(cmd, "wall direction is zero"));
        }
        let delta = point - wall.start;
        let projected = delta.dot(dir);
        off = Some(projected);
    }
    let offset = off.ok_or_else(|| bad(cmd, "either `offset` or `point` is required"))?;
    if !allow_counter && params.get("counter").is_some() {
        return Err(bad(cmd, "`counter` is only valid for outlets"));
    }
    let counter = params.get("counter").and_then(Value::as_bool).unwrap_or(false);
    if !allow_counter && counter {
        return Err(bad(cmd, "`counter` is only valid for outlets"));
    }
    let device =
        ElectricalDevice { id: ArchId(0), kind, wall: wall, side, offset, height, counter, level, style, gangs, ports, ..Default::default() };
    device.validate_plate().map_err(|e| bad(cmd, e))?;
    let place = place_device(&d.arch, &device).map_err(|e| bad(cmd, e))?;
    let mut doc = s.doc_mut()?;
    ensure_electrical_layers(&mut doc);
    let id = doc.arch.push_electrical(device.clone());
    let room = device_room(&doc.arch, &device).map(room_label).map(|label| Value::String(label)).unwrap_or(Value::Null);
    Ok(json!({
        "device": electrical_label(id),
        "handle": electrical_handle(id).hex(),
        "kind": device.kind.key(),
        "layer": device.kind.layer(),
        "at": [place.at.x, place.at.y],
        "z": place.z,
        "wall": wall_label(device.wall),
        "side": match device.side { WallSide::Left => "left", WallSide::Right => "right" },
        "offset": device.offset,
        "style": device.style.key(),
        "gangs": device.gangs,
        "ports": device.ports.iter().map(|p| p.key()).collect::<Vec<_>>(),
        "plate": plate_size(&device),
        "symbol": symbol_code(device.kind),
        "room": room,
    }))
}

/// How far from a wall face (metres) a click still picks that wall.
const REACH: f64 = 0.6;

/// The type keywords of a device tool, each with the type it picks.
fn kind_keywords(switch: bool) -> &'static [(&'static str, ElectricalKind)] {
    if switch {
        &[("Single-pole", ElectricalKind::SinglePole), ("Three-way", ElectricalKind::ThreeWay), ("Dimmer", ElectricalKind::Dimmer)]
    } else {
        &[
            ("Duplex", ElectricalKind::Duplex),
            ("GFCI", ElectricalKind::Gfci),
            ("240V", ElectricalKind::Outlet240),
            ("Data", ElectricalKind::Data),
            ("Phone", ElectricalKind::Phone),
            ("Coax", ElectricalKind::Coax),
            ("HDMI", ElectricalKind::Hdmi),
            ("USB", ElectricalKind::Usb),
            ("Combo", ElectricalKind::Combo),
        ]
    }
}

/// The wall face a plan click picks.
struct FaceHit {
    wall: ArchId,
    side: WallSide,
    offset: f64,
}

/// The wall nearest `p` within [`REACH`] of a face, among the walls on the plan's level.
fn face_hit(model: &ArchModel, p: Vec2) -> Option<FaceHit> {
    if !p.is_finite() {
        return None;
    }
    let level = model.plan_level.and_then(|i| model.levels.iter().find(|l| l.index == i));
    let mut best: Option<(f64, FaceHit)> = None;
    for w in &model.walls {
        if level.is_some_and(|l| !w.spans_level(l, &model.levels)) {
            continue;
        }
        let d = w.end - w.start;
        let len = d.len();
        if !(len.is_finite() && len > 1e-9) {
            continue;
        }
        let dir = d * (1.0 / len);
        let offset = (p - w.start).dot(dir);
        let across = (p - w.start).dot(dir.perp());
        let dist = across.abs();
        if !(0.0..=len).contains(&offset) || !dist.is_finite() || dist > w.thickness / 2.0 + REACH {
            continue;
        }
        if best.as_ref().is_none_or(|(b, _)| dist < *b) {
            let side = if across >= 0.0 { WallSide::Left } else { WallSide::Right };
            best = Some((dist, FaceHit { wall: w.id, side, offset }));
        }
    }
    best.map(|(_, h)| h)
}

/// The interactive form of `outlet` and `switch`: one device at each wall click until Enter. Each
/// click runs the JSON command's own code, and the whole run is one undo step.
struct DeviceM {
    switch: bool,
    kind: ElectricalKind,
    height: Option<f64>,
    asking_height: bool,
    style: PlateStyle,
    gangs: u8,
    ports: Vec<Port>,
    asking_ports: bool,
    asking_style: bool,
    asking_gangs: bool,
}

impl DeviceM {
    fn new(switch: bool) -> Self {
        let kind = if switch { ElectricalKind::SinglePole } else { ElectricalKind::Duplex };
        Self {
            switch,
            kind,
            height: None,
            asking_height: false,
            style: PlateStyle::Toggle,
            gangs: 1,
            ports: Vec::new(),
            asking_ports: false,
            asking_style: false,
            asking_gangs: false,
        }
    }

    fn command(&self) -> &'static str {
        if self.switch { "switch" } else { "outlet" }
    }

    fn keywords(&self) -> Vec<&'static str> {
        kind_keywords(self.switch).iter().map(|(k, _)| *k).chain(["Height", "Style", "Gangs"]).collect()
    }

    fn height(&self) -> f64 {
        self.height.unwrap_or_else(|| self.kind.default_height())
    }

    /// The command's JSON params for a click on `hit`.
    fn params(&self, model: &ArchModel, hit: &FaceHit) -> Value {
        let side = match hit.side {
            WallSide::Left => "left",
            WallSide::Right => "right",
        };
        let mut p = json!({ "kind": self.kind.key(), "wall": wall_label(hit.wall), "offset": hit.offset, "side": side });
        if let Some(m) = p.as_object_mut() {
            if let Some(h) = self.height {
                m.insert("height".into(), json!(h));
            }
            if let Some(l) = model.plan_level {
                m.insert("level".into(), json!(l));
            }
            m.insert("style".into(), json!(self.style.key()));
            m.insert("gangs".into(), json!(self.gangs));
            if self.kind == ElectricalKind::Combo {
                m.insert("ports".into(), json!(self.ports.iter().map(|p| p.key()).collect::<Vec<_>>()));
            }
        }
        p
    }

    fn place(&self, s: &mut Session, point: Vec2) -> Result<Step> {
        let arch = &s.doc()?.arch;
        let hit = face_hit(arch, point).ok_or_else(|| EngineError::Other("No wall there: click on a wall.".into()))?;
        let params = self.params(arch, &hit);
        // Not `execute`: it would record an undo step per click on top of the run's own.
        let run = if self.switch { run_switch } else { run_outlet };
        run(s, &params).map_err(|e| match e {
            EngineError::BadParams { msg, .. } => EngineError::Other(msg),
            other => other,
        })?;
        Ok(Step::Continue)
    }

    fn word(&mut self, text: &str) -> Result<Step> {
        let keywords = self.keywords();
        match Prompt::new("", Accept::TEXT).kw(&keywords).match_keyword(text).as_deref() {
            Some("Height") => self.asking_height = true,
            Some("Style") => self.asking_style = true,
            Some("Gangs") => self.asking_gangs = true,
            Some(w) => {
                if let Some((_, kind)) = kind_keywords(self.switch).iter().find(|(k, _)| *k == w) {
                    self.kind = *kind;
                    // Entering combo mode asks for ports.
                    if *kind == ElectricalKind::Combo {
                        self.asking_ports = true;
                    }
                }
            }
            None if text.trim().is_empty() => return Ok(Step::Done),
            None => return Err(EngineError::Other(format!("Click a wall or choose {}.", keywords.join(", ")))),
        }
        Ok(Step::Continue)
    }

    fn set_height(&mut self, text: &str) -> Result<Step> {
        let h = text.trim().parse::<f64>().ok().filter(|h| (0.0..=3.0).contains(h));
        self.height = Some(h.ok_or_else(|| EngineError::Other("Enter a height between 0 and 3 metres.".into()))?);
        self.asking_height = false;
        Ok(Step::Continue)
    }

    fn set_style(&mut self, text: &str) -> Result<Step> {
        let style = match text.trim().to_ascii_lowercase().as_str() {
            "toggle" => PlateStyle::Toggle,
            "decorator" => PlateStyle::Decorator,
            _ => return Err(EngineError::Other("Enter `Toggle` or `Decorator`.".into())),
        };
        self.style = style;
        self.asking_style = false;
        Ok(Step::Continue)
    }

    fn set_gangs(&mut self, text: &str) -> Result<Step> {
        let n = text.trim().parse::<u8>().ok().filter(|n| (1..=4).contains(n));
        self.gangs = n.ok_or_else(|| EngineError::Other("Enter 1, 2, 3 or 4.".into()))?;
        self.asking_gangs = false;
        Ok(Step::Continue)
    }

    fn set_port(&mut self, text: &str) -> Result<Step> {
        let t = text.trim();
        if t == "Done" {
            self.asking_ports = false;
            return Ok(Step::Continue);
        }
        let port = match t.to_ascii_lowercase().as_str() {
            "data" => Port::Data,
            "phone" => Port::Phone,
            "coax" => Port::Coax,
            "hdmi" => Port::Hdmi,
            "usb" => Port::Usb,
            _ => return Err(EngineError::Other(format!("Unknown port `{t}`; choose Data, Phone, Coax, HDMI or USB."))),
        };
        if self.ports.contains(&port) {
            self.ports.retain(|p| p != &port);
        } else {
            self.ports.push(port);
        }
        Ok(Step::Continue)
    }
}

impl Interactive for DeviceM {
    fn name(&self) -> &'static str {
        self.command()
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        if self.asking_height {
            return Prompt::new("Specify device height", Accept::NUMBER).default(format!("{}", self.height()));
        }
        if self.asking_ports {
            return Prompt::new("Specify the ports for the combo device", Accept::TEXT)
                .kw(&["Data", "Phone", "Coax", "HDMI", "USB", "Done"])
                .default(format!("{} selected", self.ports.len()));
        }
        if self.asking_style {
            return Prompt::new("Specify the plate style", Accept::TEXT).kw(&["Toggle", "Decorator"]).default(self.style.key());
        }
        if self.asking_gangs {
            return Prompt::new("Specify the number of gangs", Accept::TEXT).kw(&["1", "2", "3", "4"]).default(format!("{}", self.gangs));
        }
        let what = if self.switch { "switch" } else { "outlet" };
        let mut message = format!("Specify a point on a wall for the {what} ({}, {} gang", self.style.key(), self.gangs);
        if self.kind == ElectricalKind::Combo {
            let names = self.ports.iter().map(|p| p.key()).collect::<Vec<_>>().join(" ");
            message.push_str(&format!(", ports: {}", if names.is_empty() { "none" } else { &names }));
        }
        message.push(')');
        let current = kind_keywords(self.switch).iter().find(|(_, k)| *k == self.kind).map(|(w, _)| *w).unwrap_or_default();
        Prompt::new(message, Accept::POINT).kw(&self.keywords()).default(current)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if self.asking_height {
            return match i {
                Input::Cancel => Ok(Step::Cancel),
                Input::Enter => {
                    self.asking_height = false;
                    Ok(Step::Continue)
                }
                Input::Text(t) | Input::Keyword(t) => self.set_height(&t),
                _ => Ok(Step::Continue),
            };
        }
        if self.asking_style {
            return match i {
                Input::Cancel => Ok(Step::Cancel),
                Input::Enter => {
                    self.asking_style = false;
                    Ok(Step::Continue)
                }
                Input::Text(t) | Input::Keyword(t) => self.set_style(&t),
                _ => Ok(Step::Continue),
            };
        }
        if self.asking_gangs {
            return match i {
                Input::Cancel => Ok(Step::Cancel),
                Input::Enter => {
                    self.asking_gangs = false;
                    Ok(Step::Continue)
                }
                Input::Text(t) | Input::Keyword(t) => self.set_gangs(&t),
                _ => Ok(Step::Continue),
            };
        }
        if self.asking_ports {
            return match i {
                Input::Cancel => Ok(Step::Cancel),
                Input::Enter => {
                    self.asking_ports = false;
                    Ok(Step::Continue)
                }
                Input::Keyword(t) | Input::Text(t) => self.set_port(&t),
                // A click goes on to place, as if Done had been chosen.
                Input::Point(p) => {
                    self.asking_ports = false;
                    self.place(s, p)
                }
                _ => Ok(Step::Continue),
            };
        }
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Enter => Ok(Step::Done),
            Input::Point(p) => self.place(s, p),
            Input::Keyword(t) | Input::Text(t) => self.word(&t),
            _ => Ok(Step::Continue),
        }
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<cadcraft_doc::EntityKind> {
        let Ok(d) = s.doc() else { return Vec::new() };
        let Some(hit) = face_hit(&d.arch, cursor) else { return Vec::new() };
        let level = d.arch.plan_level.or_else(|| d.arch.wall(hit.wall).map(|w| w.base_level)).unwrap_or(0);
        let device = ElectricalDevice {
            kind: self.kind,
            wall: hit.wall,
            side: hit.side,
            offset: hit.offset,
            height: self.height(),
            level,
            style: self.style,
            gangs: self.gangs,
            ports: if self.kind == ElectricalKind::Combo { self.ports.clone() } else { Vec::new() },
            ..Default::default()
        };
        device_symbol(&d.arch, &device)
            .into_iter()
            .map(|line| lwpoly(line.into_iter().map(cadcraft_geom::PolyVertex::new).collect(), false))
            .collect()
    }
}

/// The `outlet`, `switch` and electrical editing command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("outlet", "Outlet", run_outlet).menu(&["Architecture", "Electrical and Lighting", "Electrical", "Outlet"]).params(
            "{kind: duplex|gfci|240v|data|phone|coax|hdmi|usb|combo, wall: \"w0\", offset?: m | point?: [x,y], side: left|right, height?: m, counter?: bool, level?: name|index, style?: toggle|decorator, gangs?: 1..=4, ports?: [data|phone|coax|hdmi|usb]}",
        )
        .interactive(|_| Ok(Box::new(DeviceM::new(false)))),
        CommandSpec::new("switch", "Switch", run_switch).menu(&["Architecture", "Electrical and Lighting", "Electrical", "Switch"]).params(
            "{kind: single-pole|three-way|dimmer, wall: \"w0\", offset?: m | point?: [x,y], side: left|right, height?: m, level?: name|index, style?: toggle|decorator, gangs?: 1..=4}",
        )
        .interactive(|_| Ok(Box::new(DeviceM::new(true)))),
        CommandSpec::new("electrical.edit", "Edit Electrical", run_electrical_edit)
            .menu(&["Architecture", "Electrical and Lighting", "Electrical", "Edit"])
            .params("{id: \"el0\", offset?: m, height?: m, side?: left|right, kind?: duplex|gfci|240v|data|phone|coax|hdmi|usb|combo|single-pole|three-way|dimmer, style?: toggle|decorator, gangs?: 1..=4, ports?: [data|phone|coax|hdmi|usb]}"),
        CommandSpec::new("electrical.delete", "Delete Electrical", run_electrical_delete)
            .menu(&["Architecture", "Electrical and Lighting", "Electrical", "Delete"])
            .params("{id: \"el0\"}"),
    ]
}

fn run_outlet(s: &mut Session, params: &Value) -> Result<Value> {
    run_device(s, "outlet", OUTLET_KINDS, true, params)
}

fn run_switch(s: &mut Session, params: &Value) -> Result<Value> {
    run_device(s, "switch", SWITCH_KINDS, false, params)
}

fn run_electrical_edit(s: &mut Session, params: &Value) -> Result<Value> {
    let cmd = "electrical.edit";
    let raw = params.get("id").and_then(Value::as_str).filter(|t| !t.trim().is_empty()).ok_or_else(|| bad(cmd, "`id` is required"))?;
    let id = parse_electrical_label(raw).ok_or_else(|| bad(cmd, format!("unknown electrical id `{raw}`")))?;
    let mut doc = s.doc_mut()?;
    let idx = doc.arch.electrical.iter().position(|d| d.id == id).ok_or_else(|| bad(cmd, format!("unknown electrical id `{raw}`")))?;
    let mut device = doc.arch.electrical[idx].clone();
    if let Some(v) = params.get("offset") {
        let offset = parse_offset(v, cmd)?;
        device.offset = offset;
    }
    if let Some(v) = params.get("height") {
        let height = parse_height(Some(v), cmd, device.height)?;
        device.height = height;
    }
    if let Some(v) = params.get("side") {
        device.side = parse_side(v, cmd)?;
    }
    if let Some(v) = params.get("kind") {
        let kind = ElectricalKind::parse(v.as_str().ok_or_else(|| bad(cmd, "`kind` must be a string"))?)
            .ok_or_else(|| bad(cmd, format!("unknown electrical kind `{}`", v)))?;
        if device.kind.is_switch() != kind.is_switch() {
            return Err(bad(cmd, "`kind` must keep the device in the same family (outlet or switch)"));
        }
        device.kind = kind;
        if kind != ElectricalKind::Combo && params.get("ports").is_none() {
            device.ports.clear();
        }
    }
    if let Some(v) = params.get("style") {
        device.style = parse_style(Some(v), cmd)?;
    }
    if let Some(v) = params.get("gangs") {
        device.gangs = parse_gangs(Some(v), cmd)?;
    }
    if let Some(v) = params.get("ports") {
        device.ports = parse_ports(Some(v), device.kind, cmd)?;
    }
    device.validate_plate().map_err(|e| bad(cmd, e))?;
    let place = place_device(&doc.arch, &device).map_err(|e| bad(cmd, e))?;
    doc.arch.electrical[idx] = device.clone();
    let room = device_room(&doc.arch, &device).map(room_label).map(|label| Value::String(label)).unwrap_or(Value::Null);
    Ok(json!({
        "device": electrical_label(device.id),
        "handle": electrical_handle(device.id).hex(),
        "kind": device.kind.key(),
        "layer": device.kind.layer(),
        "at": [place.at.x, place.at.y],
        "z": place.z,
        "wall": wall_label(device.wall),
        "side": match device.side { WallSide::Left => "left", WallSide::Right => "right" },
        "offset": device.offset,
        "style": device.style.key(),
        "gangs": device.gangs,
        "ports": device.ports.iter().map(|p| p.key()).collect::<Vec<_>>(),
        "plate": plate_size(&device),
        "symbol": symbol_code(device.kind),
        "room": room,
    }))
}

fn run_electrical_delete(s: &mut Session, params: &Value) -> Result<Value> {
    let cmd = "electrical.delete";
    let raw = params.get("id").and_then(Value::as_str).filter(|t| !t.trim().is_empty()).ok_or_else(|| bad(cmd, "`id` is required"))?;
    let id = parse_electrical_label(raw).ok_or_else(|| bad(cmd, format!("unknown electrical id `{raw}`")))?;
    let mut doc = s.doc_mut()?;
    let idx = doc.arch.electrical.iter().position(|d| d.id == id).ok_or_else(|| bad(cmd, format!("unknown electrical id `{raw}`")))?;
    let is_switch = doc.arch.electrical[idx].kind.is_switch();
    if is_switch {
        doc.arch.connections.retain(|c| c.from != id);
    }
    doc.arch.electrical.remove(idx);
    Ok(json!({ "deleted": electrical_label(id) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::{ArchId, ArchModel, Drawing, Wall};
    use serde_json::json;

    fn wall(model: &mut ArchModel, id: u32, start: Vec2, end: Vec2) -> ArchId {
        model.push_wall(Wall { id: ArchId(id), start, end, thickness: 0.2, height: 2.4, ..Wall::default() })
    }

    fn walled() -> Session {
        let mut s = Session::new();
        let points = json!([[8, 5], [16, 5], [16, 13], [8, 13]]);
        s.execute("wall", &json!({ "points": points, "closed": true, "thickness": 0.2 })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s
    }

    fn click(s: &mut Session, x: f64, y: f64) {
        s.input(Input::Point(Vec2::new(x, y))).unwrap();
    }

    #[test]
    fn outlet_tool_places_a_device_at_each_wall_click() {
        let mut s = walled();
        assert!(s.execute("outlet", &json!({})).is_err(), "the JSON form still needs its params");
        s.start("outlet").unwrap();
        click(&mut s, 10.5, 5.15);
        click(&mut s, 15.8, 9.0);
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none(), "Enter ends the run");
        let found = s.doc().unwrap().arch.electrical.clone();
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].kind, found[0].wall, found[0].side), (ElectricalKind::Duplex, ArchId(0), WallSide::Left));
        assert!((found[0].offset - 2.5).abs() < 1e-9);
        assert!((found[0].height - 0.3).abs() < 1e-9);
        assert_eq!(found[1].wall, ArchId(1));
        s.undo().unwrap();
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "the run is one undo step");
        s.undo().unwrap();
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "undo never brings a device back");
    }

    #[test]
    fn switch_tool_places_a_switch_at_its_default_height() {
        let mut s = walled();
        s.start("switch").unwrap();
        click(&mut s, 8.15, 7.5);
        s.input(Input::Enter).unwrap();
        let found = s.doc().unwrap().arch.electrical.clone();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].kind, found[0].wall), (ElectricalKind::SinglePole, ArchId(3)));
        assert!((found[0].height - 1.2).abs() < 1e-9);
        assert!(device_room(&s.doc().unwrap().arch, &found[0]).is_some(), "the switch faces into the room");
    }

    #[test]
    fn outlet_tool_keyword_picks_the_type() {
        let mut s = walled();
        s.start("outlet").unwrap();
        s.input(Input::Keyword("GFCI".into())).unwrap();
        click(&mut s, 10.5, 5.15);
        s.input(Input::Keyword("Height".into())).unwrap();
        s.input(Input::Text("9".into())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Specify device height", "a bad height re-prompts");
        s.input(Input::Text("1.1".into())).unwrap();
        s.input(Input::Keyword("240V".into())).unwrap();
        click(&mut s, 12.0, 5.15);
        s.input(Input::Enter).unwrap();
        let found = s.doc().unwrap().arch.electrical.clone();
        assert_eq!((found[0].kind, found[1].kind), (ElectricalKind::Gfci, ElectricalKind::Outlet240));
        assert!((found[1].height - 1.1).abs() < 1e-9);
    }

    #[test]
    fn outlet_tool_reprompts_away_from_walls() {
        let mut s = walled();
        s.start("outlet").unwrap();
        click(&mut s, 12.0, 9.0);
        assert!(s.log.last().unwrap().contains("No wall"), "{:?}", s.log.last());
        // Too close to the end of a wall: the command's refusal, without its lead.
        let logged = s.log.len();
        click(&mut s, 8.02, 4.9);
        assert!(s.log.len() > logged, "the refusal is shown");
        assert!(!s.log.last().unwrap().contains("invalid parameters"), "{:?}", s.log.last());
        assert!(s.current_prompt().is_some(), "the tool stays at the prompt");
        s.input(Input::Cancel).unwrap();
        assert!(s.doc().unwrap().arch.electrical.is_empty());
    }

    #[test]
    fn outlet_places_on_the_wall_face_at_0_3() {
        let mut s = Session::empty();
        s.new_drawing(false);
        let wall_id = {
            let mut doc = s.doc_mut().unwrap();
            let w = wall(&mut doc.arch, 0, Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0));
            doc.arch.rooms.push(cadcraft_doc::Room {
                id: ArchId(0),
                level: 0,
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
                ..Default::default()
            });
            w
        };
        let r = s.execute("outlet", &json!({ "kind": "duplex", "wall": "w0", "offset": 1.5, "side": "left" })).unwrap();
        assert_eq!(r["kind"], "duplex");
        assert_eq!(r["device"], "el0");
        assert_eq!(r["layer"], "E-POWR");
        assert_eq!(r["wall"], "w0");
        assert_eq!(r["side"], "left");
        assert_eq!(r["offset"], 1.5);
        let at = &r["at"].as_array().unwrap();
        assert!((at[0].as_f64().unwrap() - 1.5).abs() < 1e-9);
        assert!((at[1].as_f64().unwrap() - 0.1).abs() < 1e-9);
        assert!((r["z"].as_f64().unwrap() - 0.3).abs() < 1e-9);
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.electrical[0].kind, ElectricalKind::Duplex);
        assert_eq!(doc.arch.electrical[0].wall, wall_id);
    }

    #[test]
    fn switch_defaults_to_1_2() {
        let mut s = Session::empty();
        s.new_drawing(false);
        let mut doc = s.doc_mut().unwrap();
        let w = wall(&mut doc.arch, 0, Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0));
        doc.arch.rooms.push(cadcraft_doc::Room {
            id: ArchId(0),
            level: 0,
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
            ..Default::default()
        });
        let _ = w;
        drop(doc);
        let r = s.execute("switch", &json!({ "kind": "single-pole", "wall": "w0", "offset": 2.0, "side": "right" })).unwrap();
        assert_eq!(r["kind"], "single-pole");
        assert_eq!(r["layer"], "E-LITE");
        assert!((r["z"].as_f64().unwrap() - 1.2).abs() < 1e-9);
        assert_eq!(r["side"], "right");
    }

    #[test]
    fn counter_outlet_needs_a_counter() {
        let mut s = Session::empty();
        s.new_drawing(false);
        let mut doc = s.doc_mut().unwrap();
        let _ = wall(&mut doc.arch, 0, Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0));
        doc.arch.rooms.push(cadcraft_doc::Room {
            id: ArchId(0),
            level: 0,
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
            ..Default::default()
        });
        drop(doc);
        assert!(s.execute("outlet", &json!({ "kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left", "counter": true })).is_err());
    }

    #[test]
    fn edit_keeps_the_device_kind_family() {
        let mut s = Session::empty();
        s.new_drawing(false);
        let mut doc = s.doc_mut().unwrap();
        let _ = wall(&mut doc.arch, 0, Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0));
        doc.arch.rooms.push(cadcraft_doc::Room {
            id: ArchId(0),
            level: 0,
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
            ..Default::default()
        });
        drop(doc);
        s.execute("outlet", &json!({ "kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left" })).unwrap();
        s.execute("switch", &json!({ "kind": "single-pole", "wall": "w0", "offset": 4.0, "side": "right" })).unwrap();
        let outlet = s.execute("electrical.edit", &json!({ "id": "el0", "kind": "gfci" })).unwrap();
        assert_eq!(outlet["kind"], "gfci");
        let err = s.execute("electrical.edit", &json!({ "id": "el0", "kind": "single-pole" })).unwrap_err();
        assert!(err.to_string().contains("family"));
        let sw = s.execute("electrical.edit", &json!({ "id": "el1", "kind": "dimmer" })).unwrap();
        assert_eq!(sw["kind"], "dimmer");
    }

    #[test]
    fn deleting_a_switch_deletes_its_connections() {
        let mut s = Session::empty();
        s.new_drawing(false);
        let mut doc = s.doc_mut().unwrap();
        let _ = wall(&mut doc.arch, 0, Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0));
        doc.arch.rooms.push(cadcraft_doc::Room {
            id: ArchId(0),
            level: 0,
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
            ..Default::default()
        });
        drop(doc);
        s.execute("switch", &json!({ "kind": "single-pole", "wall": "w0", "offset": 1.0, "side": "left" })).unwrap();
        let switch_id = ArchId(0);
        let mut doc = s.doc_mut().unwrap();
        let conn = cadcraft_doc::arch::Connection { id: ArchId(0), from: switch_id, to: vec![ArchId(0)], bulge: 0.5, ..Default::default() };
        doc.arch.connections.push(conn);
        doc.arch.connections.push(cadcraft_doc::arch::Connection {
            id: ArchId(1),
            from: ArchId(0),
            to: vec![ArchId(1)],
            bulge: -0.5,
            ..Default::default()
        });
        drop(doc);
        assert_eq!(s.execute("electrical.delete", &json!({ "id": "el0" })).unwrap()["deleted"], "el0");
        assert!(s.doc().unwrap().arch.connections.iter().all(|c| c.from != switch_id));
    }

    #[test]
    fn electrical_edits_keep_the_cache_exact() {
        use cadcraft_arch3d::{Scene3d, SceneCache};
        let mut s = Session::empty();
        s.new_drawing(false);
        let mut doc = s.doc_mut().unwrap();
        // add a wall and room for electrical placement
        let w0 = wall(&mut doc.arch, 0, Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0));
        doc.arch.rooms.push(cadcraft_doc::Room {
            id: ArchId(0),
            level: 0,
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
            ..Default::default()
        });
        assert_eq!(w0, ArchId(0));
        drop(doc);
        s.execute("outlet", &json!({ "kind": "duplex", "wall": "w0", "offset": 1.5, "side": "left" })).unwrap();
        s.execute("switch", &json!({ "kind": "single-pole", "wall": "w0", "offset": 4.5, "side": "right" })).unwrap();
        let mut m = s.doc().unwrap().arch.clone();
        let (mut cache, _) = SceneCache::new(&m);
        let before = cache.scene().digest();
        m.electrical[0].offset = 2.3;
        m.electrical[1].height = 1.4;
        let stats = cache.update(&m);
        let rebuilt = Scene3d::build(&m);
        assert_eq!(cache.scene().digest(), rebuilt.digest(), "cache should exactly match the full build after electrical edits");
        assert!(stats.rebuilt > 0 || before == rebuilt.digest(), "cache did not update");
    }

    #[test]
    fn outlet_tool_nan_click_reprompts() {
        let mut s = walled();
        s.start("outlet").unwrap();
        click(&mut s, f64::NAN, 5.15);
        assert!(s.log.last().unwrap().contains("No wall"), "{:?}", s.log.last());
        assert!(s.current_prompt().is_some(), "the tool stays at the prompt");
        s.input(Input::Cancel).unwrap();
        assert!(s.doc().unwrap().arch.electrical.is_empty());
    }

    #[test]
    fn outlet_tool_huge_click_reprompts() {
        let mut s = walled();
        s.start("outlet").unwrap();
        click(&mut s, 1e300, 1e300);
        assert!(s.log.last().unwrap().contains("No wall"), "{:?}", s.log.last());
        assert!(s.current_prompt().is_some(), "the tool stays at the prompt");
        s.input(Input::Cancel).unwrap();
        assert!(s.doc().unwrap().arch.electrical.is_empty());
    }

    #[test]
    fn outlet_tool_zero_length_wall_skipped() {
        let mut s = Session::empty();
        s.new_drawing(false);
        let mut doc = s.doc_mut().unwrap();
        // A zero-length wall at the origin
        wall(&mut doc.arch, 0, Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0));
        // A normal wall nearby
        wall(&mut doc.arch, 1, Vec2::new(0.0, 2.0), Vec2::new(6.0, 2.0));
        doc.arch.rooms.push(cadcraft_doc::Room {
            id: ArchId(0),
            level: 0,
            polygon: vec![Vec2::new(0.0, 2.0), Vec2::new(6.0, 2.0), Vec2::new(6.0, 6.0), Vec2::new(0.0, 6.0)],
            ..Default::default()
        });
        drop(doc);
        s.start("outlet").unwrap();
        // Click near the zero-length wall — it should be skipped and the tool should reprompt
        click(&mut s, 0.0, 0.15);
        assert!(s.log.last().unwrap().contains("No wall"), "{:?}", s.log.last());
        // Click on the real wall — it should place
        click(&mut s, 3.0, 2.15);
        s.input(Input::Enter).unwrap();
        assert_eq!(s.doc().unwrap().arch.electrical.len(), 1);
        assert_eq!(s.doc().unwrap().arch.electrical[0].wall, ArchId(1));
    }

    #[test]
    fn outlet_tool_enter_accepts_default_height() {
        let mut s = walled();
        s.start("outlet").unwrap();
        s.input(Input::Keyword("Height".into())).unwrap();
        // Press Enter without typing a value — should accept the default (0.3 m for duplex)
        s.input(Input::Enter).unwrap();
        click(&mut s, 10.5, 5.15);
        s.input(Input::Enter).unwrap();
        let found = s.doc().unwrap().arch.electrical.clone();
        assert_eq!(found.len(), 1);
        assert!((found[0].height - 0.3).abs() < 1e-9, "default height should be used");
    }

    #[test]
    fn outlet_tool_click_at_wall_end() {
        let mut s = walled();
        s.start("outlet").unwrap();
        // Click at the corner where w0 and w1 meet; w1 (distance 0.0) is closer than w0 (0.15)
        click(&mut s, 16.0, 5.15);
        s.input(Input::Enter).unwrap();
        let found = s.doc().unwrap().arch.electrical.clone();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].wall, ArchId(1));
        assert!((found[0].offset - 0.15).abs() < 1e-9, "offset from w1 start");
    }

    #[test]
    fn outlet_tool_no_walls_reprompts() {
        let mut s = Session::empty();
        s.new_drawing(false);
        s.start("outlet").unwrap();
        click(&mut s, 5.0, 5.0);
        assert!(s.log.last().unwrap().contains("No wall"), "{:?}", s.log.last());
        assert!(s.current_prompt().is_some(), "the tool stays at the prompt");
        s.input(Input::Cancel).unwrap();
        assert!(s.doc().unwrap().arch.electrical.is_empty());
    }

    #[test]
    fn switch_tool_accepts_switch_keywords() {
        let mut s = walled();
        s.start("switch").unwrap();
        s.input(Input::Keyword("Three-way".into())).unwrap();
        click(&mut s, 8.15, 7.5);
        s.input(Input::Keyword("Dimmer".into())).unwrap();
        click(&mut s, 8.15, 10.0);
        s.input(Input::Enter).unwrap();
        let found = s.doc().unwrap().arch.electrical.clone();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].kind, ElectricalKind::ThreeWay);
        assert_eq!(found[1].kind, ElectricalKind::Dimmer);
    }

    fn inspect_elec(s: &mut Session) -> Value {
        s.execute("arch.inspect", &json!({ "electrical": true })).unwrap()
    }

    #[test]
    fn outlet_takes_low_voltage_kinds_on_e_comm() {
        let mut s = walled();
        s.execute("outlet", &json!({ "kind": "data", "wall": "w0", "offset": 1.0, "side": "left" })).unwrap();
        s.execute("outlet", &json!({ "kind": "phone", "wall": "w0", "offset": 2.0, "side": "left" })).unwrap();
        let r = inspect_elec(&mut s);
        let devs = r["electrical"].as_array().unwrap();
        assert_eq!(devs.len(), 2);
        assert_eq!(devs[0]["kind"], "data");
        assert_eq!(devs[0]["layer"], "E-COMM");
        assert_eq!(devs[1]["kind"], "phone");
        assert_eq!(devs[1]["layer"], "E-COMM");
    }

    #[test]
    fn style_and_gangs_reach_the_device_and_inspect() {
        let mut s = walled();
        s.execute("outlet", &json!({ "kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left", "style": "decorator", "gangs": 3 })).unwrap();
        let dev = s.doc().unwrap().arch.electrical[0].clone();
        assert_eq!(dev.style, PlateStyle::Decorator);
        assert_eq!(dev.gangs, 3);
        let r = inspect_elec(&mut s);
        let d = &r["electrical"][0];
        assert_eq!(d["style"], "decorator");
        assert_eq!(d["gangs"], 3);
    }

    #[test]
    fn combo_needs_ports_and_others_refuse_them() {
        let mut s = walled();
        // combo without ports is refused and adds nothing.
        assert!(s.execute("outlet", &json!({ "kind": "combo", "wall": "w0", "offset": 1.0, "side": "left" })).is_err());
        assert!(s.doc().unwrap().arch.electrical.is_empty());
        // combo with ports succeeds.
        s.execute("outlet", &json!({ "kind": "combo", "wall": "w0", "offset": 1.0, "side": "left", "ports": ["data", "phone", "hdmi"] })).unwrap();
        assert_eq!(s.doc().unwrap().arch.electrical.len(), 1);
        let r = inspect_elec(&mut s);
        let d = &r["electrical"][0];
        assert_eq!(d["kind"], "combo");
        assert_eq!(d["ports"], json!(["data", "phone", "hdmi"]));
        // non-combo with ports is refused.
        assert!(s.execute("outlet", &json!({ "kind": "duplex", "wall": "w0", "offset": 2.0, "side": "left", "ports": ["data"] })).is_err());
        assert_eq!(s.doc().unwrap().arch.electrical.len(), 1, "duplex with ports adds nothing");
    }

    #[test]
    fn out_of_range_plate_is_refused_and_adds_nothing() {
        let mut s = walled();
        assert!(s.execute("outlet", &json!({ "kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left", "gangs": 5 })).is_err());
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "out-of-range gangs adds nothing");
        // gangs 0 also refused.
        assert!(s.execute("outlet", &json!({ "kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left", "gangs": 0 })).is_err());
        assert!(s.doc().unwrap().arch.electrical.is_empty());
    }

    #[test]
    fn device_tool_keywords_set_style_gangs_and_ports() {
        let mut s = walled();
        s.start("outlet").unwrap();
        s.input(Input::Keyword("Style".into())).unwrap();
        s.input(Input::Keyword("Decorator".into())).unwrap();
        s.input(Input::Keyword("Gangs".into())).unwrap();
        s.input(Input::Keyword("3".into())).unwrap();
        s.input(Input::Keyword("Combo".into())).unwrap();
        s.input(Input::Keyword("Data".into())).unwrap();
        s.input(Input::Keyword("Phone".into())).unwrap();
        s.input(Input::Keyword("HDMI".into())).unwrap();
        click(&mut s, 10.5, 5.15);
        s.input(Input::Enter).unwrap();
        let found = s.doc().unwrap().arch.electrical.clone();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, ElectricalKind::Combo);
        assert_eq!(found[0].style, PlateStyle::Decorator);
        assert_eq!(found[0].gangs, 3);
        assert_eq!(found[0].ports, vec![Port::Data, Port::Phone, Port::Hdmi]);
    }

    #[test]
    fn electrical_edit_changes_style_and_gangs() {
        let mut s = walled();
        s.execute("outlet", &json!({ "kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left" })).unwrap();
        s.execute("electrical.edit", &json!({ "id": "el0", "style": "decorator", "gangs": 3 })).unwrap();
        let dev = s.doc().unwrap().arch.electrical[0].clone();
        assert_eq!(dev.style, PlateStyle::Decorator);
        assert_eq!(dev.gangs, 3);
        let r = inspect_elec(&mut s);
        assert_eq!(r["electrical"][0]["style"], "decorator");
        assert_eq!(r["electrical"][0]["gangs"], 3);
    }

    #[test]
    fn combo_ports_are_capped_and_must_be_distinct() {
        let mut s = walled();
        let empty = s.execute("outlet", &json!({ "kind": "combo", "wall": "w0", "offset": 1.0, "side": "left", "ports": [] })).unwrap_err();
        assert!(empty.to_string().contains("1..=6"), "{empty}");
        // Only five ports exist, so a six-entry list can only repeat one.
        let repeat = s
            .execute(
                "outlet",
                &json!({ "kind": "combo", "wall": "w0", "offset": 1.0, "side": "left", "ports": ["data", "phone", "coax", "hdmi", "usb", "data"] }),
            )
            .unwrap_err();
        assert!(repeat.to_string().contains("duplicate"), "{repeat}");
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "a refused list adds nothing");
        s.execute(
            "outlet",
            &json!({ "kind": "combo", "wall": "w0", "offset": 1.0, "side": "left", "ports": ["data", "phone", "coax", "hdmi", "usb"] }),
        )
        .unwrap();
        assert_eq!(s.doc().unwrap().arch.electrical.len(), 1);
    }

    #[test]
    fn ports_are_refused_outside_the_combo_kind() {
        let mut s = walled();
        let on_switch =
            s.execute("switch", &json!({ "kind": "single-pole", "wall": "w0", "offset": 1.0, "side": "left", "ports": ["data"] })).unwrap_err();
        assert!(on_switch.to_string().contains("combo"), "{on_switch}");
        assert!(s.doc().unwrap().arch.electrical.is_empty());
        s.execute("outlet", &json!({ "kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left" })).unwrap();
        let on_edit = s.execute("electrical.edit", &json!({ "id": "el0", "ports": ["usb"] })).unwrap_err();
        assert!(on_edit.to_string().contains("combo"), "{on_edit}");
        let dev = s.doc().unwrap().arch.electrical[0].clone();
        assert!(dev.ports.is_empty(), "a refused edit changes nothing");
    }

    #[test]
    fn hostile_plate_params_are_refused_and_add_nothing() {
        let mut s = walled();
        let base = json!({ "wall": "w0", "offset": 1.0, "side": "left" });
        for extra in [
            json!({ "kind": "duplex", "gangs": 2.5 }),
            json!({ "kind": "duplex", "gangs": "2" }),
            json!({ "kind": "duplex", "gangs": -1 }),
            json!({ "kind": "duplex", "style": 7 }),
            json!({ "kind": "duplex", "ports": "data" }),
            json!({ "kind": "combo", "ports": [] }),
            json!({ "kind": "combo", "ports": ["data", 7] }),
            json!({ "kind": "combo", "ports": ["video"] }),
        ] {
            let mut params = base.as_object().unwrap().clone();
            for (k, v) in extra.as_object().unwrap() {
                params.insert(k.clone(), v.clone());
            }
            let params = Value::Object(params);
            assert!(s.execute("outlet", &params).is_err(), "{params}");
        }
        assert!(s.doc().unwrap().arch.electrical.is_empty(), "no device survives a refused plate");
    }

    #[test]
    fn tool_gangs_keyword_bounds_and_style_reach_the_device() {
        let mut s = walled();
        s.start("switch").unwrap();
        s.input(Input::Keyword("Style".into())).unwrap();
        s.input(Input::Keyword("Decorator".into())).unwrap();
        s.input(Input::Keyword("Gangs".into())).unwrap();
        s.input(Input::Keyword("5".into())).unwrap();
        assert!(s.log.last().unwrap().contains("1, 2, 3 or 4"), "{:?}", s.log.last());
        assert!(s.current_prompt().is_some(), "a bad gang count re-prompts");
        s.input(Input::Keyword("2".into())).unwrap();
        click(&mut s, 8.15, 7.5);
        s.input(Input::Enter).unwrap();
        let found = s.doc().unwrap().arch.electrical.clone();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].style, found[0].gangs), (PlateStyle::Decorator, 2));
    }

    #[test]
    fn combo_tool_toggles_ports_and_keeps_its_choices() {
        let mut s = walled();
        s.start("outlet").unwrap();
        s.input(Input::Keyword("Combo".into())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Specify the ports for the combo device");
        s.input(Input::Keyword("Data".into())).unwrap();
        s.input(Input::Keyword("Data".into())).unwrap();
        s.input(Input::Keyword("Phone".into())).unwrap();
        s.input(Input::Keyword("Done".into())).unwrap();
        s.input(Input::Keyword("Style".into())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Specify the plate style");
        s.input(Input::Enter).unwrap();
        click(&mut s, 10.5, 5.15);
        s.input(Input::Enter).unwrap();
        let found = s.doc().unwrap().arch.electrical.clone();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, ElectricalKind::Combo);
        assert_eq!(found[0].ports, vec![Port::Phone], "a repeated port toggled off");
        assert_eq!(found[0].style, PlateStyle::Toggle);
    }

    #[test]
    fn switch_tool_refuses_an_outlet_kind_keyword() {
        let mut s = walled();
        s.start("switch").unwrap();
        let logged = s.log.len();
        let _ = s.input(Input::Keyword("Data".into()));
        assert!(s.log.len() > logged, "the keyword is refused");
        assert!(s.log.last().unwrap().contains("Single-pole"), "{:?}", s.log.last());
        assert!(s.current_prompt().is_some(), "the tool stays at its prompt");
        click(&mut s, 8.15, 7.5);
        s.input(Input::Enter).unwrap();
        let found = s.doc().unwrap().arch.electrical.clone();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, ElectricalKind::SinglePole);
    }

    #[test]
    fn electrical_edit_refuses_a_bad_style_and_changes_nothing() {
        let mut s = walled();
        s.execute("outlet", &json!({ "kind": "duplex", "wall": "w0", "offset": 1.0, "side": "left" })).unwrap();
        let e = s.execute("electrical.edit", &json!({ "id": "el0", "style": "flat" })).unwrap_err();
        assert!(e.to_string().contains("toggle"), "{e}");
        let dev = s.doc().unwrap().arch.electrical[0].clone();
        assert_eq!(dev.style, PlateStyle::Toggle);
        assert_eq!(dev.gangs, 1);
    }
}
