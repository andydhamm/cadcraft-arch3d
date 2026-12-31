//! JSON-only opening commands (`door`, `window`, `garagedoor`, `casedopening`).
//!
//! These commands place an [`Opening`](cadcraft_doc::arch::Opening) on an existing
//! wall and are reachable through `Session::execute`, the MCP `execute` tool and
//! the CLI.
//!
//! The interactive machines (`arch.opening.move`, grip-drag along the wall) land
//! in follow-up segments; nothing interactive is wired up in this file yet.

use super::level_ref::level_named;
use serde_json::Value;
use serde_json::json;
use std::str::FromStr;

use crate::EngineError;
use crate::Session;
use crate::cmd::CommandSpec;
use crate::grips::{ArchTarget, arch_id_from_handle};

use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use cadcraft_arch::opening::{ROUGH_ALLOWANCE, min_segment, place_opening, project_to_wall, validate_placement};
use cadcraft_doc::ArchId;
use cadcraft_doc::arch::opening_type::{
    DoorOperation, DoorType, LeafKind, OpeningType, ParsedMark, Projection, WindowOperation, WindowType, canonical_style, default_type, door_mark,
    location_error, parse_mark, style_names, type_for_style, window_mark,
};
use cadcraft_doc::arch::{
    ArchModel, Grille, Hinge, MAX_GRILLE_LITES, MAX_OPENINGS, Opening, OpeningKind, OpeningSides, OpeningTop, Swing, arch_handle, handle_json,
    opening_handle, opening_label, wall_label,
};
use cadcraft_doc::{ARCH_HANDLE_BASE, Handle, is_arch_handle};
use cadcraft_geom::Vec2;

// The allowed style names come from the phase-31 opening-type table.

/// Which number the machine is currently prompting for.
#[derive(Clone, Copy, PartialEq)]
enum NumTarget {
    Width,
    Height,
    Sill,
}

/// Interactive machine shared by the `door`, `window`, `garagedoor` and `casedopening` commands.
///
/// Stage 1: select a host wall (pick an arch handle, or click near a wall's centre line).
/// Stage 2: specify the offset (as a point or number) and optionally set
/// `width`/`height`/`sill`/`mark`/`hinge`/`swing` via keywords.
///
/// The machine delegates to the JSON command on finish, so the whole interaction is
/// one undo step and there is a single implementation path.
pub struct OpeningM {
    id: &'static str,
    kind: OpeningKind,
    host: Option<ArchId>,
    host_point: Option<Vec2>,
    offset: Option<f64>,
    point: Option<Vec2>,
    width: Option<f64>,
    height: Option<f64>,
    sill: Option<f64>,
    hinge: Option<&'static str>,
    swing: Option<&'static str>,
    /// The mark typed at the `Mark` prompt, kept exactly as it was typed: the command decodes it
    /// into the opening's own type and refuses one it cannot read (decision 12 — refuse, never
    /// invent a type).
    mark: Option<String>,
    /// Waiting for the mark's text, as `num_target` waits for a number.
    asking_mark: bool,
    num_target: Option<NumTarget>,
}

impl OpeningM {
    /// Create a new machine for the given opening kind.
    pub fn new(kind: OpeningKind) -> Self {
        let id = match kind {
            OpeningKind::Door => "door",
            OpeningKind::Window => "window",
            OpeningKind::GarageDoor => "garagedoor",
            OpeningKind::CasedOpening => "casedopening",
            _ => "door",
        };
        Self {
            id,
            kind,
            host: None,
            host_point: None,
            offset: None,
            point: None,
            width: None,
            height: None,
            sill: None,
            hinge: None,
            swing: None,
            mark: None,
            asking_mark: false,
            num_target: None,
        }
    }

    /// The mark the machine sends with the command, or `None` when none was typed.
    pub fn mark(&self) -> Option<&str> {
        self.mark.as_deref()
    }

    /// Set the mark the machine sends with the command; `None`, or text with nothing in it, clears
    /// it. A mark the command cannot read is refused by the command itself, never here, so the
    /// machine keeps exactly what was typed.
    pub fn set_mark(&mut self, mark: Option<String>) {
        self.mark = mark.filter(|m| !m.trim().is_empty());
    }

    /// Toggle the hinge value between `"left"` and `"right"`.
    fn toggle_hinge(current: Option<&'static str>) -> Option<&'static str> {
        match current {
            None => Some("left"),
            Some("left") => Some("right"),
            _ => Some("left"),
        }
    }

    /// Toggle the swing value between `"in"` and `"out"`.
    fn toggle_swing(current: Option<&'static str>) -> Option<&'static str> {
        match current {
            None => Some("in"),
            Some("in") => Some("out"),
            _ => Some("in"),
        }
    }

    /// Parse `txt` as the number requested by `num_target`.
    /// Accepts only finite values: `> 0.0` for width/height, `>= 0.0` for sill.
    /// Re-prompts (`Step::Continue`) on invalid input, mirroring `WallM::parse_number`.
    fn parse_number(&mut self, txt: &str) -> Result<Step, EngineError> {
        let v = match txt.trim().parse::<f64>() {
            Ok(v) if v.is_finite() => v,
            _ => return Ok(Step::Continue),
        };
        let ok = match self.num_target {
            Some(NumTarget::Sill) => v >= 0.0,
            _ => v > 0.0,
        };
        if !ok {
            return Ok(Step::Continue);
        }
        match self.num_target {
            Some(NumTarget::Width) => self.width = Some(v),
            Some(NumTarget::Height) => self.height = Some(v),
            Some(NumTarget::Sill) => self.sill = Some(v),
            None => {}
        }
        self.num_target = None;
        Ok(Step::Continue)
    }

    /// Build the JSON parameter map and execute the JSON command.
    /// Prefers `offset` over `at` when both are set.
    fn finish(&self, s: &mut Session) -> Result<Step, EngineError> {
        let Some(host) = self.host else {
            return Ok(Step::Continue);
        };
        let mut map = serde_json::Map::new();
        map.insert("wall".to_string(), json!(host.to_string()));
        if let Some(off) = self.offset {
            map.insert("offset".to_string(), json!(off));
        } else if let Some(pt) = self.point {
            map.insert("at".to_string(), json!([pt.x, pt.y]));
        }
        if let Some(w) = self.width {
            map.insert("width".to_string(), json!(w));
        }
        if let Some(h) = self.height {
            map.insert("height".to_string(), json!(h));
        }
        if let Some(s) = self.sill {
            map.insert("sill".to_string(), json!(s));
        }
        if let Some(h) = self.hinge {
            map.insert("hinge".to_string(), json!(h));
        }
        if let Some(s) = self.swing {
            map.insert("swing".to_string(), json!(s));
        }
        // Only when a mark was typed: the command decodes it into the opening's own type.
        if let Some(mark) = &self.mark {
            map.insert("mark".to_string(), json!(mark));
        }
        s.execute(self.id, &Value::Object(map)).map(|_| Step::Done)
    }
}

impl Interactive for OpeningM {
    fn name(&self) -> &'static str {
        self.id
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        // Stage 1: select a wall.
        if self.host.is_none() {
            // A point, not a selection: walls are not entities to pick, so the session would turn
            // a click into a selection window; the machine finds the wall under the point itself.
            return Prompt::new("Select wall:", Accept::POINT);
        }
        // Stage 2: specify offset or params.
        if self.asking_mark {
            return Prompt::new("Specify mark:", Accept::TEXT);
        }
        if let Some(target) = self.num_target {
            let msg = match target {
                NumTarget::Width => "Specify width:".to_string(),
                NumTarget::Height => "Specify height:".to_string(),
                NumTarget::Sill => "Specify sill:".to_string(),
            };
            return Prompt::new(msg, Accept::TEXT);
        }
        // Only a door has a leaf to hinge or swing.
        if self.kind != OpeningKind::Door {
            return Prompt::new("Specify offset or [Width/Height/Sill/Mark]:", Accept::POINT)
                .kw(&["Width", "Height", "Sill", "Mark"])
                .base_opt(self.host_point);
        }
        Prompt::new("Specify offset or [Width/Height/Sill/Mark/Hinge/Swing]:", Accept::POINT)
            .kw(&["Width", "Height", "Sill", "Mark", "Hinge", "Swing"])
            .base_opt(self.host_point)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step, EngineError> {
        match i {
            // --- Stage 1: wall selection ---
            Input::Pick(handles) if self.host.is_none() => {
                for h in &handles {
                    if !is_arch_handle(*h) {
                        continue;
                    }
                    let raw = (*h).0 - ARCH_HANDLE_BASE;
                    let id = match raw.try_into() {
                        Ok(v) => ArchId(v),
                        Err(_) => continue,
                    };
                    let Ok(d) = s.doc() else {
                        continue;
                    };
                    if d.arch.wall(id).is_some() {
                        self.host = Some(id);
                        return Ok(Step::Continue);
                    }
                }
                Ok(Step::Continue)
            }
            Input::Point(pt) if self.host.is_none() => {
                if !pt.is_finite() {
                    return Ok(Step::Continue);
                }
                let Ok(d) = s.doc() else {
                    return Ok(Step::Continue);
                };
                let mut best: Option<(f64, ArchId)> = None;
                for w in &d.arch.walls {
                    // The distance to the wall itself, not to its line: another wall in the same
                    // line may be nearer to it by rounding alone.
                    let Some((_, across)) = w.path().map(|path| path.project(pt)) else { continue };
                    let perp_dist = across.abs();
                    if perp_dist <= w.thickness / 2.0 + 1e-6 && project_to_wall(&d.arch, w.id, pt).is_some() {
                        let candidate = (perp_dist, w.id);
                        if best.map_or(true, |b| candidate.0 < b.0) {
                            best = Some(candidate);
                        }
                    }
                }
                match best {
                    Some((_dist, id)) => {
                        self.host = Some(id);
                        self.host_point = Some(pt);
                        self.point = Some(pt);
                        Ok(Step::Continue)
                    }
                    None => Ok(Step::Continue),
                }
            }
            Input::Cancel => Ok(Step::Cancel),
            Input::Enter if self.host.is_none() => Ok(Step::Continue),
            // A clicked keyword is the same answer as its typed word.
            Input::Keyword(k) => self.input(s, Input::Text(k)),

            // --- Stage 2: offset and params ---
            Input::Point(pt) if self.host.is_some() && self.num_target.is_none() => {
                if !pt.is_finite() {
                    return Ok(Step::Continue);
                }
                self.point = Some(pt);
                self.host_point = Some(pt);
                self.finish(s)
            }
            // The Type section can send its Mark keyword before the wall is picked, so the tool
            // can carry the mark into its first command call.
            Input::Text(txt) if self.host.is_none() => {
                if self.asking_mark {
                    let mark = txt.trim().to_string();
                    if !mark.is_empty() {
                        self.mark = Some(mark);
                    }
                    self.asking_mark = false;
                    return Ok(Step::Continue);
                }
                if txt.trim().eq_ignore_ascii_case("mark") {
                    self.asking_mark = true;
                }
                Ok(Step::Continue)
            }
            Input::Text(txt) if self.host.is_some() => {
                if self.asking_mark {
                    // The mark is kept as it was typed. The command parses it and refuses one it
                    // cannot read: nothing is placed then, the tool keeps running and the session
                    // echoes the refusal, so the sentence reaches the interface.
                    let mark = txt.trim().to_string();
                    if !mark.is_empty() {
                        self.mark = Some(mark);
                    }
                    self.asking_mark = false;
                    return Ok(Step::Continue);
                }
                if self.num_target.is_some() {
                    return self.parse_number(&txt);
                }
                if txt.trim().is_empty() {
                    return self.finish(s);
                }
                let lower = txt.to_ascii_lowercase().trim().to_string();
                match lower.as_str() {
                    "width" => {
                        self.num_target = Some(NumTarget::Width);
                        Ok(Step::Continue)
                    }
                    "height" => {
                        self.num_target = Some(NumTarget::Height);
                        Ok(Step::Continue)
                    }
                    "sill" => {
                        self.num_target = Some(NumTarget::Sill);
                        Ok(Step::Continue)
                    }
                    "mark" => {
                        self.asking_mark = true;
                        Ok(Step::Continue)
                    }
                    "hinge" if self.kind == OpeningKind::Door => {
                        self.hinge = Self::toggle_hinge(self.hinge);
                        Ok(Step::Continue)
                    }
                    "swing" if self.kind == OpeningKind::Door => {
                        self.swing = Self::toggle_swing(self.swing);
                        Ok(Step::Continue)
                    }
                    _ => {
                        if let Ok(v) = txt.trim().parse::<f64>()
                            && v.is_finite()
                        {
                            self.offset = Some(v);
                            return self.finish(s);
                        }
                        Ok(Step::Continue)
                    }
                }
            }
            Input::Enter if self.host.is_some() => self.finish(s),
            _ => Ok(Step::Continue),
        }
    }

    /// Returns an empty preview (the opening is only committed via the JSON command).
    fn preview(&self, _s: &Session, _cursor: Vec2) -> Vec<cadcraft_doc::EntityKind> {
        Vec::new()
    }
}

/// Parse a user-supplied id string into an [`ArchId`](cadcraft_doc::ArchId).
///
/// For the **wall** space: accepts `w{n}`, `W{n}`, or bare `{n}`.
/// For the **opening** space: accepts `o{n}`, `O{n}` only.
///
/// The caller validates that the returned id exists in the correct collection
/// (wall vs opening); this function only parses the prefix and numeric part.
pub(crate) fn parse_arch_id(s: &str, space: &str) -> Result<ArchId, String> {
    let s = s.trim();
    let digits = if space == "opening" {
        // Accepts o{n}, O{n}, w{n}, W{n}, or bare {n}
        let start = match s.as_bytes().first() {
            Some(b) if *b == b'o' || *b == b'O' || *b == b'w' || *b == b'W' => 1,
            _ => 0,
        };
        &s[start..]
    } else {
        // wall space: accepts w{n}, W{n}, or bare {n}
        let start = match s.as_bytes().first() {
            Some(b) if *b == b'w' || *b == b'W' => 1,
            _ => 0,
        };
        &s[start..]
    };
    if digits.is_empty() {
        return Err(format!("empty id `{s}`"));
    }
    let n: ArchId = digits.parse().map_err(|_| format!("invalid id `{s}`"))?;
    Ok(n)
}

fn style_param(cmd: &'static str, kind: OpeningKind, p: &Value) -> Result<Option<String>, EngineError> {
    let Some(st) = crate::cmd::str_param(p, "style") else {
        return Ok(None);
    };
    let lower = st.trim().to_ascii_lowercase();
    if style_names(kind).iter().any(|name| name.eq_ignore_ascii_case(&lower)) {
        Ok(Some(lower))
    } else {
        Err(crate::cmd::bad(cmd, format!("unknown style `{lower}` for {kind:?}")))
    }
}

fn enum_param<T>(
    cmd: &'static str,
    p: &Value,
    key: &str,
    parse: fn(&str) -> Option<T>,
    names: impl FnOnce() -> Vec<&'static str>,
) -> Result<Option<T>, EngineError> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let name = v.as_str().ok_or_else(|| crate::cmd::bad(cmd, format!("`{key}` must be a name")))?;
    match parse(name) {
        Some(v) => Ok(Some(v)),
        None => Err(crate::cmd::bad(cmd, format!("`{key}` must be {}, not `{name}`", names().join(", ")))),
    }
}

fn u8_param(cmd: &'static str, p: &Value, key: &str, lo: u8, hi: u8) -> Result<Option<u8>, EngineError> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let n = v.as_u64().ok_or_else(|| crate::cmd::bad(cmd, format!("`{key}` must be an integer in {lo}..={hi}")))?;
    if !(u64::from(lo)..=u64::from(hi)).contains(&n) {
        return Err(crate::cmd::bad(cmd, format!("`{key}` must be an integer in {lo}..={hi}")));
    }
    u8::try_from(n).ok().map(Some).ok_or_else(|| crate::cmd::bad(cmd, format!("`{key}` must be an integer in {lo}..={hi}")))
}

fn finite_param(cmd: &'static str, p: &Value, key: &str, low: f64, high: f64) -> Result<Option<f64>, EngineError> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let x = v
        .as_f64()
        .filter(|x| x.is_finite() && (*x >= low) && (*x <= high))
        .ok_or_else(|| crate::cmd::bad(cmd, format!("`{key}` must be a finite number in {low}..={high}")))?;
    Ok(Some(x))
}

fn label_param(cmd: &'static str, p: &Value) -> Result<Option<String>, EngineError> {
    let Some(v) = p.get("label").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let s = v.as_str().ok_or_else(|| crate::cmd::bad(cmd, "`label` must be a string of at most 200 characters"))?;
    if s.chars().count() > 200 {
        return Err(crate::cmd::bad(cmd, "`label` must be a string of at most 200 characters"));
    }
    Ok(Some(s.to_string()))
}

fn mark_letter_error(cmd: &'static str, mark: &str, expected: char, kind: OpeningKind) -> EngineError {
    crate::cmd::bad(cmd, format!("digit 0 (letter): mark `{mark}` must start with {expected} for {kind:?}"))
}

fn parse_mark_for_command(cmd: &'static str, kind: OpeningKind, mark: &str) -> Result<ParsedMark, EngineError> {
    match parse_mark(mark) {
        Ok(parsed) => Ok(parsed),
        Err(e) => {
            let msg = e.to_string();
            // A two-leaf overhead garage door is a valid sectional door, even though the generic
            // door table's overhead leaf range is narrower. Keep the fallback narrow: only this
            // kind, only this digit, and only a well-formed overhead mark.
            if kind == OpeningKind::GarageDoor && msg.contains("digit 3 (leaves)") {
                if let Some((exterior, ty)) = garage_overhead_mark(mark) {
                    return Ok(ParsedMark::Door { exterior, ty });
                }
            }
            Err(crate::cmd::bad(cmd, msg))
        }
    }
}

fn garage_overhead_mark(mark: &str) -> Option<(bool, DoorType)> {
    let b = mark.as_bytes();
    if b.len() != 7 || b.first().copied() != Some(b'D') {
        return None;
    }
    let digit = |i: usize| b.get(i).copied().and_then(|c| c.checked_sub(b'0'));
    let location = digit(1)?;
    if !matches!(location, 0 | 1) {
        return None;
    }
    let operation = digit(2)?;
    if DoorOperation::ALL.iter().copied().find(|op| op.digit() == operation) != Some(DoorOperation::Overhead) {
        return None;
    }
    let leaves = digit(3)?;
    if !(1..=9).contains(&leaves) {
        return None;
    }
    let style_no = mark.get(5..7)?.parse::<u8>().ok()?;
    if !(1..=99).contains(&style_no) {
        return None;
    }
    let OpeningType::Door(mut dt) = default_type(OpeningKind::GarageDoor) else {
        return None;
    };
    dt.operation = DoorOperation::Overhead;
    dt.leaves = leaves;
    dt.leaves_set = true;
    dt.style_no = style_no;
    Some((location == 0, dt))
}

fn door_operation_for_command(cmd: &'static str, kind: OpeningKind, ty: &OpeningType) -> Result<(), EngineError> {
    let OpeningType::Door(d) = ty else {
        return Ok(());
    };
    if kind == OpeningKind::Door && d.operation == DoorOperation::Overhead {
        return Err(crate::cmd::bad(cmd, format!("digit 2 (operation) is {}; overhead is a garage door: use garagedoor", d.operation.digit())));
    }
    if kind == OpeningKind::CasedOpening && d.operation != DoorOperation::None {
        return Err(crate::cmd::bad(cmd, format!("digit 2 (operation) is {}; a cased opening has no door: use door", d.operation.digit())));
    }
    if kind == OpeningKind::GarageDoor && d.operation != DoorOperation::Overhead {
        return Err(crate::cmd::bad(
            cmd,
            format!("digit 2 (operation) is {}; {} is not a garage door: use door", d.operation.digit(), d.operation.name()),
        ));
    }
    Ok(())
}

/// The phase-17 shape and trim values of an opening call; `None` leaves the opening's default.
#[derive(Default)]
pub(super) struct Trim {
    grille: Option<Grille>,
    top: Option<OpeningTop>,
    top_rise: Option<f64>,
    roof_offset: Option<f64>,
    sill_sides: Option<OpeningSides>,
    casing_sides: Option<OpeningSides>,
}

impl Trim {
    /// Parse and validate `grille`, `topShape`, `topRise`, `roofOffset`, `sillSides` and `casingSides`;
    /// wrong types and out-of-range values are refused, never clamped.
    pub(super) fn parse(cmd: &str, kind: OpeningKind, p: &Value) -> Result<Trim, EngineError> {
        use crate::cmd::bad;
        let mut t = Trim::default();
        match p.get("grille") {
            None | Some(Value::Null) => {}
            Some(Value::Object(m)) => {
                if let Some(k) = m.keys().find(|k| !matches!(k.as_str(), "across" | "down" | "part")) {
                    return Err(bad(cmd, format!("`grille` has no member `{k}`; use across, down and part")));
                }
                let count = |k: &str| -> Result<u32, EngineError> {
                    m.get(k)
                        .and_then(Value::as_u64)
                        .filter(|n| (1..=u64::from(MAX_GRILLE_LITES)).contains(n))
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| bad(cmd, format!("`grille.{k}` must be an integer in 1..={MAX_GRILLE_LITES}")))
                };
                let top_only = match m.get("part") {
                    None | Some(Value::Null) => false,
                    Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
                        "whole" => false,
                        "top" => true,
                        _ => return Err(bad(cmd, "`grille.part` must be \"whole\" or \"top\"")),
                    },
                    Some(_) => return Err(bad(cmd, "`grille.part` must be \"whole\" or \"top\"")),
                };
                t.grille = Some(Grille { across: count("across")?, down: count("down")?, top_only, ..Default::default() });
            }
            Some(_) => return Err(bad(cmd, "`grille` must be null or {across, down, part?}")),
        }
        if let Some(v) = p.get("topShape").filter(|v| !v.is_null()) {
            let top = v
                .as_str()
                .and_then(OpeningTop::parse)
                .ok_or_else(|| bad(cmd, "`topShape` must be square, round, segment, ellipse, tudor or roof"))?;
            let arched = kind == OpeningKind::CasedOpening && top != OpeningTop::Roof;
            if top != OpeningTop::Square && kind != OpeningKind::Window && !arched {
                return Err(bad(cmd, format!("`topShape` {} is for windows and cased openings only", top.name())));
            }
            t.top = Some(top);
        }
        if let Some(v) = p.get("topRise").filter(|v| !v.is_null()) {
            t.top_rise = Some(v.as_f64().filter(|x| x.is_finite() && *x > 0.0).ok_or_else(|| bad(cmd, "`topRise` must be a number above 0"))?);
        }
        if let Some(v) = p.get("roofOffset").filter(|v| !v.is_null()) {
            t.roof_offset = Some(v.as_f64().filter(|x| (0.0..=1.0).contains(x)).ok_or_else(|| bad(cmd, "`roofOffset` must be a number in [0, 1]"))?);
        }
        for (key, slot) in [("sillSides", &mut t.sill_sides), ("casingSides", &mut t.casing_sides)] {
            if let Some(v) = p.get(key).filter(|v| !v.is_null()) {
                *slot = Some(v.as_str().and_then(OpeningSides::parse).ok_or_else(|| bad(cmd, format!("`{key}` must be left, right, both or none")))?);
            }
        }
        Ok(t)
    }

    pub(super) fn apply(&self, o: &mut Opening) {
        if let Some(g) = self.grille {
            o.grille = Some(g);
        }
        if let Some(v) = self.top {
            o.top = v;
        }
        if let Some(v) = self.top_rise {
            o.top_rise = v;
        }
        if let Some(v) = self.roof_offset {
            o.roof_offset = v;
        }
        if let Some(v) = self.sill_sides {
            o.sill_sides = v;
        }
        if let Some(v) = self.casing_sides {
            o.casing_sides = v;
        }
    }
}

/// Check an opening's shaped top against its host wall and the roof over it, setting a roof top's
/// height. The outline starts at `o.sill` measured from the wall's bottom, so only the floor it stands on
/// is taken into account. Also called by `arch.opening.move`.
pub(crate) fn validate_top(arch: &ArchModel, o: &mut Opening) -> Result<(), String> {
    let wall = arch.wall(o.host).ok_or_else(|| format!("no wall {}", o.host))?;
    let (base, top) = cadcraft_arch3d::opening_span(arch, wall, o).unwrap_or((0.0, wall.height));
    let roof_top = if o.top == OpeningTop::Roof { cadcraft_arch3d::walls::roof_top_polyline(arch, wall, base, top) } else { None };
    cadcraft_arch::opening_top::validate(o, roof_top.as_deref())
}

/// The grille as reply JSON: `{across, down, part}` or null.
fn grille_json(g: Option<Grille>) -> Value {
    match g {
        Some(g) => json!({"across": g.across, "down": g.down, "part": if g.top_only { "top" } else { "whole" }}),
        None => Value::Null,
    }
}

/// Refuse the door settings a cased opening cannot have.
fn refuse_door_settings(cmd: &'static str, p: &Value) -> Result<(), EngineError> {
    let given = ["operation", "leaves", "leaf", "styleNumber", "hinge", "swing"].into_iter().find(|k| p.get(k).is_some_and(|v| !v.is_null()));
    match given {
        Some(key) => Err(crate::cmd::bad(cmd, format!("`{key}`: a cased opening has no door"))),
        None => Ok(()),
    }
}

/// The host wall named by `wall`.
fn host_param(cmd: &'static str, arch: &ArchModel, p: &Value) -> Result<ArchId, EngineError> {
    let wall_s = crate::cmd::str_param(p, "wall").ok_or_else(|| crate::cmd::bad(cmd, "`wall` (string id) is required"))?;
    let host: ArchId = parse_arch_id(wall_s, "wall").map_err(|e| crate::cmd::bad(cmd, e))?;
    if arch.wall(host).is_none() {
        return Err(crate::cmd::bad(cmd, format!("no wall {host}")));
    }
    Ok(host)
}

/// The offset along the wall: the explicit number or the projection of a point.
fn offset_param(cmd: &'static str, arch: &ArchModel, host: ArchId, p: &Value) -> Result<f64, EngineError> {
    if let Some(off) = p.get("offset").and_then(Value::as_f64) {
        if !off.is_finite() {
            return Err(crate::cmd::bad(cmd, "`offset` must be a finite number"));
        }
        Ok(off)
    } else if let Some(pt) = crate::cmd::point_param(p, "at") {
        project_to_wall(arch, host, pt).ok_or_else(|| crate::cmd::bad(cmd, "point does not project onto the wall"))
    } else {
        Err(crate::cmd::bad(cmd, "`offset` (number) or `at` ([x,y]) is required"))
    }
}

/// An opening's type while its command's parameters are read.
struct TypeChoice {
    ty: OpeningType,
    /// A type is stored only when the caller asked for one with `mark` or a type field.
    /// A plain style keeps its meaning in `style`, so `Opening::opening_type()` can read the table.
    given: bool,
    /// A supplied mark or an explicit field may deliberately override part of a marked/default
    /// type; table-level checks run only when neither replaced any of the type.
    field_given: bool,
    /// The mark of the type a supplied `mark` chose, for the reply.
    reply_mark: Option<String>,
}

impl TypeChoice {
    /// The table entry of `style`; an omitted style keeps the kind default `stored_style`.
    fn from_style(cmd: &'static str, kind: OpeningKind, style: Option<&str>, stored_style: &str, width: f64) -> Result<Self, EngineError> {
        let ty = match style {
            Some(s) => type_for_style(kind, s, width).ok_or_else(|| crate::cmd::bad(cmd, format!("unknown style `{s}` for {kind:?}")))?,
            None => type_for_style(kind, stored_style, width).unwrap_or_else(|| default_type(kind)),
        };
        Ok(TypeChoice { ty, given: false, field_given: false, reply_mark: None })
    }

    /// Take the type of `mark`, when given.
    fn read_mark(&mut self, cmd: &'static str, kind: OpeningKind, arch: &ArchModel, host: ArchId, p: &Value) -> Result<(), EngineError> {
        let Some(mark_value) = p.get("mark").filter(|v| !v.is_null()) else { return Ok(()) };
        let m = mark_value.as_str().ok_or_else(|| crate::cmd::bad(cmd, "`mark` must be a string"))?;
        let door_like = is_door_like(kind);
        let expected = if door_like { 'D' } else { 'W' };
        if m.chars().next() != Some(expected) {
            return Err(mark_letter_error(cmd, m, expected, kind));
        }
        match parse_mark_for_command(cmd, kind, m)? {
            ParsedMark::Door { exterior, ty: parsed } if door_like => {
                let wall_exterior = arch.wall(host).map(|w| w.exterior).unwrap_or(false);
                if wall_exterior != exterior {
                    return Err(crate::cmd::bad(cmd, location_error(m, &host.to_string(), wall_exterior)));
                }
                if let OpeningType::Door(dt) = &mut self.ty {
                    *dt = parsed;
                    dt.leaves_set = true;
                    self.reply_mark = Some(door_mark(dt, wall_exterior));
                }
            }
            ParsedMark::Window { ty: parsed } if !door_like => {
                self.reply_mark = Some(window_mark(&parsed));
                self.ty = OpeningType::Window(WindowType { sashes_set: true, ..parsed });
            }
            _ => return Err(mark_letter_error(cmd, m, expected, kind)),
        }
        self.given = true;
        Ok(())
    }

    /// Change the door type with one explicit field.
    fn set_door(&mut self, set: impl FnOnce(&mut DoorType)) {
        if let OpeningType::Door(dt) = &mut self.ty {
            set(dt);
            self.given = true;
            self.field_given = true;
        }
    }

    /// Change the window type with one explicit field.
    fn set_window(&mut self, set: impl FnOnce(&mut WindowType)) {
        if let OpeningType::Window(wt) = &mut self.ty {
            set(wt);
            self.given = true;
            self.field_given = true;
        }
    }

    /// Read a door's explicit type fields.
    fn read_door_fields(&mut self, cmd: &'static str, p: &Value) -> Result<(), EngineError> {
        if let Some(op) =
            enum_param(cmd, p, "operation", DoorOperation::parse, || DoorOperation::ALL.iter().copied().map(DoorOperation::name).collect::<Vec<_>>())?
        {
            self.set_door(|dt| dt.operation = op);
        }
        if let Some(n) = u8_param(cmd, p, "leaves", 0, 9)? {
            self.set_door(|dt| (dt.leaves, dt.leaves_set) = (n, true));
        }
        if let Some(leaf) = enum_param(cmd, p, "leaf", LeafKind::parse, || LeafKind::ALL.iter().copied().map(LeafKind::name).collect::<Vec<_>>())? {
            self.set_door(|dt| dt.leaf = leaf);
        }
        if let Some(n) = u8_param(cmd, p, "styleNumber", 1, 99)? {
            self.set_door(|dt| dt.style_no = n);
        }
        Ok(())
    }

    /// Read a window's explicit type fields and check a bay against the window's `width`.
    fn read_window_fields(&mut self, cmd: &'static str, p: &Value, width: f64) -> Result<(), EngineError> {
        if let Some(op) = enum_param(cmd, p, "operation", WindowOperation::parse, || {
            WindowOperation::ALL.iter().copied().map(WindowOperation::name).collect::<Vec<_>>()
        })? {
            self.set_window(|wt| wt.set_operation(op));
        }
        if let Some(projection) =
            enum_param(cmd, p, "projection", Projection::parse, || Projection::ALL.iter().copied().map(Projection::name).collect::<Vec<_>>())?
        {
            self.set_window(|wt| wt.projection = projection);
        }
        if let Some(n) = u8_param(cmd, p, "sashes", 1, 9)? {
            self.set_window(|wt| wt.set_sashes(n));
            self.check_sashes(cmd)?;
        }
        if let Some(n) = u8_param(cmd, p, "styleNumber", 1, 99)? {
            self.set_window(|wt| wt.style_no = n);
        }
        if let Some(depth) = finite_param(cmd, p, "projectionDepth", 0.3, 1.2)? {
            self.set_window(|wt| wt.projection_depth = depth);
        }
        if let Some(angle) = finite_param(cmd, p, "sideAngle", 30.0, 60.0)? {
            self.set_window(|wt| wt.side_angle = angle);
        }
        // A bay given its own depth or side angle must leave its centre panel at least
        // MIN_CENTRE_PANEL wide; it is refused, naming projectionDepth, instead of being clamped.
        // The clamp in arch3d's projection_spec stays for drawings saved before types existed.
        if p.get("projectionDepth").is_some_and(|v| !v.is_null()) || p.get("sideAngle").is_some_and(|v| !v.is_null()) {
            if let OpeningType::Window(wt) = &self.ty {
                if wt.projection == Projection::Bay {
                    let spec =
                        cadcraft_arch::projection::ProjectionSpec { depth: wt.projection_depth, side_angle: wt.side_angle, ..Default::default() };
                    cadcraft_arch::projection::validate_projection(&spec, Vec2::new(0.0, 0.0), Vec2::new(width, 0.0))
                        .map_err(|e| crate::cmd::bad(cmd, e.0))?;
                }
            }
        }
        Ok(())
    }

    /// Refuse a number of sashes the window's operation or projection cannot have: it would be drawn
    /// with another.
    fn check_sashes(&self, cmd: &'static str) -> Result<(), EngineError> {
        match &self.ty {
            OpeningType::Window(w) => w.check().or_else(|e| if e.field == "sashes" { Err(crate::cmd::bad(cmd, e.to_string())) } else { Ok(()) }),
            _ => Ok(()),
        }
    }

    /// The table's own checks. A supplied mark or explicit fields override a table-level rule by
    /// design, so they run only when neither replaced part of the type. The param parsers still
    /// refuse malformed values and out-of-range numbers.
    fn check(&self, cmd: &'static str) -> Result<(), EngineError> {
        if !self.field_given && self.reply_mark.is_none() {
            match &self.ty {
                OpeningType::Door(d) => d.check().map_err(|e| crate::cmd::bad(cmd, e.to_string()))?,
                OpeningType::Window(w) => w.check().map_err(|e| crate::cmd::bad(cmd, e.to_string()))?,
                OpeningType::None => {}
            }
        }
        Ok(())
    }
}

/// Whether openings of this kind have a door type (and a `D` mark).
fn is_door_like(kind: OpeningKind) -> bool {
    matches!(kind, OpeningKind::Door | OpeningKind::GarageDoor | OpeningKind::CasedOpening)
}

/// Hinge and swing (case-insensitive; unknown is a bad-params error).
pub(super) fn hinge_and_swing(cmd: &'static str, p: &Value) -> Result<(Hinge, Swing), EngineError> {
    let mut hinge = Hinge::Left;
    if let Some(h) = crate::cmd::str_param(p, "hinge") {
        hinge = match h.to_ascii_lowercase().as_str() {
            "left" => Hinge::Left,
            "right" => Hinge::Right,
            _ => return Err(crate::cmd::bad(cmd, format!("unknown hinge `{h}`"))),
        };
    }
    let mut swing = Swing::In;
    if let Some(sv) = crate::cmd::str_param(p, "swing") {
        swing = match sv.to_ascii_lowercase().as_str() {
            "in" => Swing::In,
            "out" => Swing::Out,
            _ => return Err(crate::cmd::bad(cmd, format!("unknown swing `{sv}`"))),
        };
    }
    Ok((hinge, swing))
}

/// The stored sill of an opening whose `sill` is measured from the floor of level `lv`:
/// `level.elevation - wall.bottom_z + sill`. The wall must span the level and the head must stay
/// under the wall's top; `head` is the opening's height, or `None` when a roof top derives it.
fn sill_on_level(cmd: &'static str, arch: &ArchModel, host: ArchId, lv: &Value, sill: f64, head: Option<f64>) -> Result<f64, EngineError> {
    let level = arch.level(level_named(cmd, "level", arch, lv)?).ok_or_else(|| crate::cmd::bad(cmd, "the drawing has no level yet"))?;
    let level_name = &level.name;
    let wall = arch.wall(host).ok_or_else(|| crate::cmd::bad(cmd, format!("no wall {host}")))?;
    if !wall.spans_level(level, &arch.levels) {
        return Err(crate::cmd::bad(cmd, format!("wall {host} does not span level `{level_name}`")));
    }
    let bottom = wall.bottom_z(&arch.levels);
    let top = wall.top_z(&arch.levels);
    let total = level.elevation - bottom + sill;
    if !total.is_finite() || total < 0.0 {
        return Err(crate::cmd::bad(cmd, format!("sill on level `{level_name}` would be below the wall bottom")));
    }
    // A roof top derives its own height, so the head check does not apply.
    if head.is_some_and(|height| bottom + total + height > top + 1e-9) {
        return Err(crate::cmd::bad(cmd, format!("opening on level `{level_name}` would rise above the top of wall {host}")));
    }
    Ok(total)
}

/// Place an opening on a wall from JSON parameters and return a summary.
fn place_from_params(cmd: &'static str, kind: OpeningKind, s: &mut Session, p: &Value) -> Result<Value, EngineError> {
    let trim = Trim::parse(cmd, kind, p)?;
    let hardware = match p.get("hardware") {
        Some(v) if kind == OpeningKind::Door => super::hardware_param::parse_hardware(s, cmd, v)?,
        Some(v) if !v.is_null() => return Err(crate::cmd::bad(cmd, "`hardware` belongs to doors")),
        _ => None,
    };
    if kind == OpeningKind::CasedOpening {
        refuse_door_settings(cmd, p)?;
    }
    let d = s.doc_mut()?;

    // 1. Host wall.
    let host = host_param(cmd, &d.arch, p)?;

    // 2. Offset: explicit number or projection of a point.
    let offset = offset_param(cmd, &d.arch, host, p)?;

    // 3. Sizes with per-kind defaults.
    let (def_width, def_height, def_sill) = match kind {
        OpeningKind::Door => (0.9, 2.1, 0.0),
        OpeningKind::Window => (1.2, 1.2, 0.9),
        OpeningKind::CasedOpening => (1.2, 2.1, 0.0),
        OpeningKind::GarageDoor => (2.4, 2.1, 0.0),
        OpeningKind::Niche => (0.6, 0.9, 1.0),
    };
    // 3b. Style, label and the seed's own style, read before the sizes: a shower door is a frameless
    // glass leaf, 0.7 x 1.9 unless sized, and the style's resolved type says so — never its text.
    let style = style_param(cmd, kind, p)?;
    let label = label_param(cmd, p)?;
    let seed = Opening::new(host, offset, def_width, def_height, kind);
    let stored_style = seed.style.clone();
    let shower = matches!(
        style.as_deref().and_then(|s| type_for_style(kind, s, def_width)).or_else(|| type_for_style(kind, &stored_style, def_width)),
        Some(OpeningType::Door(d)) if d.operation == DoorOperation::Shower
    );
    let (def_width, def_height) = if shower { (0.7, 1.9) } else { (def_width, def_height) };
    let width = crate::cmd::size_param(cmd, p, "width", false)?.unwrap_or(def_width);
    let height = crate::cmd::size_param(cmd, p, "height", false)?.unwrap_or(def_height);
    let sill = crate::cmd::size_param(cmd, p, "sill", true)?.unwrap_or(def_sill);
    let recess = crate::cmd::size_param(cmd, p, "recessDepth", true)?.unwrap_or(0.0);
    let casing = crate::cmd::size_param(cmd, p, "casingWidth", true)?.unwrap_or(0.0);

    // 4. Type. The style name selects the table entry; a mark or explicit type fields then
    // override individual fields. An omitted style keeps the kind default that `Opening::new`
    // stores unless a type field changes the type.
    let mut choice = TypeChoice::from_style(cmd, kind, style.as_deref(), &stored_style, width)?;
    choice.read_mark(cmd, kind, &d.arch, host, p)?;
    if is_door_like(kind) {
        choice.read_door_fields(cmd, p)?;
    }
    if kind == OpeningKind::Window {
        choice.read_window_fields(cmd, p, width)?;
    }

    door_operation_for_command(cmd, kind, &choice.ty)?;
    choice.check(cmd)?;
    let final_style: Option<String> = if style.is_some() {
        style.map(|s| s.to_string())
    } else if choice.given {
        Some(canonical_style(&choice.ty).to_string())
    } else {
        None
    };

    // 5. Hinge and swing.
    let (hinge, swing) = hinge_and_swing(cmd, p)?;

    // 6. Level: the sill is measured from that level's floor.
    let sill = match p.get("level").filter(|v| !v.is_null()) {
        // A roof top derives its own height, so the head check does not apply.
        Some(lv) => sill_on_level(cmd, &d.arch, host, lv, sill, (trim.top != Some(OpeningTop::Roof)).then_some(height))?,
        None => sill,
    };

    let fit = crate::cmd::bool_or(p, "fit", false);

    // 7. Capacity.
    if d.arch.openings.len() >= MAX_OPENINGS {
        return Err(crate::cmd::bad(cmd, "max number of openings reached"));
    }

    // 8. Construct, place, persist. The kind default style stands unless the
    // `style` param was supplied; `sill_depth` is the sill board's projection,
    // not the sill height, so it keeps its `Opening::new` value (0.03).
    let requested_width = width;
    let mut o = Opening::new(host, offset, width, height, kind);
    if let Some(s) = final_style {
        o.style = s;
    }
    o.label = label;
    if choice.given {
        o.set_type(choice.ty);
    }
    o.sill = sill;
    o.recess = recess;
    o.casing_width = casing;
    o.hinge = hinge;
    o.swing = swing;
    if shower {
        (o.frame_width, o.frame_depth, o.casing_width) = (0.0, 0.0, 0.0);
    }
    trim.apply(&mut o);
    if hardware.is_some() {
        cadcraft_arch::door_hardware::fits(&o).map_err(|e| crate::cmd::bad(cmd, format!("`hardware`: {e}")))?;
        o.hardware = hardware;
    }
    validate_top(&d.arch, &mut o).map_err(|e| crate::cmd::bad(cmd, e))?;

    // A shutter in the way is named before the rough-span rule speaks: without this,
    // a frame that also runs into a neighbour's rough span is refused with the
    // generic overlap, and the person sees a free wall. With `fit`, the placed
    // opening is checked below instead, once the fit has had its say.
    if !fit {
        cadcraft_arch::shutters::check_frame_room(&d.arch, &o, None).map_err(|e| crate::cmd::bad(cmd, e))?;
    }
    let mut placed = place_opening(&d.arch, o, fit).map_err(|e| crate::cmd::bad(cmd, e.to_string()))?;
    // `fit` may have slid or narrowed a shaped window: a roof top's derived height belongs to its
    // final centre, so derive it again there.
    if placed.top != OpeningTop::Square && ((placed.offset - offset).abs() > 1e-9 || (placed.width - requested_width).abs() > 1e-9) {
        validate_top(&d.arch, &mut placed).map_err(|e| crate::cmd::bad(cmd, e))?;
    }

    if shower {
        // Frameless: the plan gap is the exact cut (place_opening wrote size + ROUGH_ALLOWANCE).
        (placed.rough_width, placed.rough_height) = (placed.width, placed.height);
    }
    super::room::guard_door(&d.arch, &placed, cmd)?;
    cadcraft_arch::shutters::check_frame_room(&d.arch, &placed, None).map_err(|e| crate::cmd::bad(cmd, e))?;
    let placed_width = placed.width;
    let resized = (placed_width - requested_width).abs() > 1e-9;

    // Ensure the save-time proxy layer for this opening kind is present before
    // inserting; arch layers are not in a fresh drawing and are created on first
    // use (doors/garages/cased on `A-DOOR`, windows on `A-GLAZ`).
    d.ensure_layer(match kind {
        OpeningKind::Door | OpeningKind::CasedOpening | OpeningKind::GarageDoor => "A-DOOR",
        _ => "A-GLAZ",
    });

    let placed_ty = placed.opening_type();
    let wall_exterior = d.arch.wall(host).map(|w| w.exterior).unwrap_or(false);
    let (top_name, grille, sill_sides, casing_sides) =
        (placed.top.name(), grille_json(placed.grille), placed.sill_sides.name(), placed.casing_sides.name());
    let id = d.arch.push_opening(placed);
    d.touch_arch();

    let (operation, leaves, sashes, computed_mark) = match placed_ty {
        OpeningType::Door(dt) => (json!(dt.operation.name()), json!(dt.leaves), Value::Null, Some(door_mark(&dt, wall_exterior))),
        OpeningType::Window(wt) => (json!(wt.operation.name()), Value::Null, json!(wt.sashes), Some(window_mark(&wt))),
        OpeningType::None => (Value::Null, Value::Null, Value::Null, None),
    };
    let mark = match choice.reply_mark.or(computed_mark) {
        Some(m) => Value::String(m),
        None => Value::Null,
    };
    let mut row = json!({
        "id": opening_label(id),
        "handle": handle_json(opening_handle(id)),
        "wall": wall_label(host),
        "offset": offset,
        "width": placed_width,
        "resized": resized,
        "topShape": top_name,
        "grille": grille,
        "sillSides": sill_sides,
        "casingSides": casing_sides,
        "mark": mark,
        "operation": operation,
        "leaves": leaves,
        "sashes": sashes,
    });
    if row["mark"].is_null() {
        row.as_object_mut().map(|m| {
            m.remove("mark");
            m.remove("operation");
            m.remove("leaves");
            m.remove("sashes");
        });
    }

    Ok(json!({
        "openings": [row],
        "revision": d.arch_revision,
    }))
}

fn run_door(s: &mut Session, p: &Value) -> Result<Value, EngineError> {
    let mut merged = super::defaults::merged(s, "door", p);
    // A default's hardware only goes to a hinged door; it never makes another style refuse.
    let inherited = p.get("hardware").is_none();
    let hardware_style = p.get("style").or_else(|| merged.get("style")).and_then(Value::as_str).unwrap_or("hinged");
    let operation_keeps = p
        .get("operation")
        .and_then(Value::as_str)
        .and_then(DoorOperation::parse)
        .map(|op| matches!(op, DoorOperation::Swing | DoorOperation::DualSwing));
    let style_keeps = matches!(hardware_style.trim().to_ascii_lowercase().as_str(), "hinged" | "hinged double" | "dual-swing" | "french");
    let hinged = operation_keeps.unwrap_or(style_keeps);
    if inherited && !hinged {
        if let Some(m) = merged.as_object_mut() {
            m.remove("hardware");
        }
    }
    place_from_params("door", OpeningKind::Door, s, &merged)
}

fn run_window(s: &mut Session, p: &Value) -> Result<Value, EngineError> {
    let p = super::defaults::merged(s, "window", p);
    place_from_params("window", OpeningKind::Window, s, &p)
}

fn run_casedopening(s: &mut Session, p: &Value) -> Result<Value, EngineError> {
    place_from_params("casedopening", OpeningKind::CasedOpening, s, p)
}

fn run_garagedoor(s: &mut Session, p: &Value) -> Result<Value, EngineError> {
    place_from_params("garagedoor", OpeningKind::GarageDoor, s, p)
}

/// Move an existing opening along its host wall.
///
/// `id` is the opening to move (accepts `w{n}`, `o{n}` or a bare
/// number); `offset` gives the new distance from the wall start, or `at`
/// ([x,y]) which is projected onto the wall. The opening is re-validated against
/// the host wall (a position that runs past either end, leaving less than the
/// minimum wall segment, is rejected). Undoable by default.
fn run_opening_move(s: &mut Session, p: &Value) -> Result<Value, EngineError> {
    let cmd = "arch.opening.move";

    // 1. Host opening id.
    let id_s = crate::cmd::str_param(p, "id").ok_or_else(|| crate::cmd::bad(cmd, "`id` (string id) is required"))?;
    let id: ArchId = parse_arch_id(id_s, "opening").map_err(|e| crate::cmd::bad(cmd, e))?;

    // 2. Copy the opening's data into locals before touching `d.arch` again:
    // `d.arch.opening(id)` is a borrow that would conflict with the later
    // `d.arch.openings[i].offset = ...` mutation, so nothing is kept alive.
    let d = s.doc_mut()?;
    let mut clone = match d.arch.opening(id) {
        Some(o) => o.clone(),
        None => return Err(crate::cmd::bad(cmd, format!("no opening {id}"))),
    };
    let host = clone.host;
    if clone.corner.is_some() {
        return Err(crate::cmd::bad(
            cmd,
            format!("`id`: {} is joined at a corner: it stays at the corner (take it apart with opening.uncorner first)", opening_label(id)),
        ));
    }

    // 3. New offset: explicit number, or a point projected onto the host wall.
    let new_offset = match crate::cmd::f64_req(cmd, p, "offset") {
        Ok(off) => off,
        Err(_) => {
            if let Some(pt) = crate::cmd::point_param(p, "at") {
                cadcraft_arch::opening::project_to_wall(&d.arch, host, pt)
                    .ok_or_else(|| crate::cmd::bad(cmd, "point does not project onto the wall"))?
            } else {
                return Err(crate::cmd::bad(cmd, "`offset` (number) or `at` ([x,y]) is required"));
            }
        }
    };

    // The shutter check runs before the rough-span rule, so a move into a
    // neighbour's shutters is refused naming them, not with the generic overlap.
    let check_h = cadcraft_arch::opening::check_height(&d.arch, &clone);
    clone.offset = new_offset;
    if clone.shutters.is_some() {
        cadcraft_arch::shutters::check(&d.arch, &clone).map_err(|e| crate::cmd::bad(cmd, e))?;
    } else {
        cadcraft_arch::shutters::check_frame_room(&d.arch, &clone, Some(id)).map_err(|e| crate::cmd::bad(cmd, e))?;
    }
    if clone.window_box.is_some() {
        cadcraft_arch::window_box::check(&d.arch, &clone).map_err(|e| crate::cmd::bad(cmd, e))?;
    }
    if clone.corner.is_none() {
        cadcraft_arch::opening::validate_placement(
            &d.arch,
            host,
            new_offset,
            clone.width,
            clone.sill,
            check_h,
            clone.kind,
            &clone.opening_type(),
            Some(id),
        )
        .map_err(|e| crate::cmd::bad(cmd, e.to_string()))?;
    }
    // A shaped top is checked, and a roof top's height derived, at the new centre.
    let shaped = clone.top != OpeningTop::Square;
    if shaped {
        validate_top(&d.arch, &mut clone).map_err(|e| crate::cmd::bad(cmd, e))?;
    }

    super::room::guard_door(&d.arch, &clone, cmd)?;

    // 5. Write the new offset back through the index (there is no setter).
    if let Some(i) = d.arch.opening_index(id) {
        if let Some(o) = d.arch.openings.get_mut(i) {
            o.offset = new_offset;
            if shaped {
                o.height = clone.height;
                o.rough_height = clone.rough_height;
            }
        }
    }
    // A corner window stays at its corner.
    cadcraft_arch::corner::settle_corners(&mut d.arch);
    d.touch_arch();

    // 6. Summary.
    Ok(json!({
        "moved": opening_label(id),
        "offset": new_offset,
        "revision": d.arch_revision,
    }))
}

/// How far beyond a wall face a click still picks the opening it is next to, in metres.
const PICK_MARGIN: f64 = 0.15;

/// The interactive form of `arch.opening.move`: pick a door or window (or start on the one
/// selected), then click its new place along the same wall. Enter ends the tool.
///
/// Each move runs the JSON command, so it is one undo step with the usual checks.
#[derive(Default)]
struct MoveOpeningM {
    target: Option<ArchId>,
    /// The target came from the selection and has not been clicked on yet.
    preselected: bool,
}

/// The one selected opening, if exactly one is selected and still exists.
fn selected_opening(s: &Session) -> Option<ArchId> {
    let d = s.doc().ok()?;
    let mut ids = s.selection().into_iter().filter_map(|h| match arch_id_from_handle(h) {
        Some(ArchTarget::Opening(id)) if d.arch.opening(id).is_some() => Some(id),
        _ => None,
    });
    let first = ids.next()?;
    ids.next().is_none().then_some(first)
}

/// How far `p` is from the part of the host wall's centre line that opening `o` takes up, if
/// that is near enough to pick it. Only walls of the level shown in the plan count.
fn pick_distance(model: &ArchModel, o: &Opening, p: Vec2) -> Option<f64> {
    let wall = model.wall(o.host)?;
    if model.plan_level.is_some_and(|l| wall.base_level != l) {
        return None;
    }
    let along = (wall.end - wall.start).normalized();
    let from_centre = (p - wall.start).dot(along) - o.offset;
    let half = o.width / 2.0;
    let nearest = wall.start + along * (o.offset + from_centre.max(-half).min(half));
    let dist = p.dist(nearest);
    (dist <= wall.thickness / 2.0 + PICK_MARGIN).then_some(dist)
}

/// The opening under the plan point `p`.
fn opening_under(model: &ArchModel, p: Vec2) -> Option<ArchId> {
    model.openings.iter().filter_map(|o| pick_distance(model, o, p).map(|d| (d, o.id))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, id)| id)
}

/// Where the centre of opening `id` goes for a click at `p`: the click projected onto the host
/// wall and held far enough from both ends.
fn new_place(model: &ArchModel, id: ArchId, p: Vec2) -> Option<Vec2> {
    let o = model.opening(id)?;
    let wall = model.wall(o.host)?;
    let mut offset = project_to_wall(model, o.host, p)?;
    // The small extra keeps rounding of the point from putting the offset past the limit.
    let lo = min_segment(&o.opening_type()) + (o.width + ROUGH_ALLOWANCE) / 2.0 + 1e-6;
    let hi = wall.start.dist(wall.end) - lo;
    // A wall too short for any place is left for the command to refuse.
    if lo <= hi {
        offset = offset.clamp(lo, hi);
    }
    Some(wall.start + (wall.end - wall.start).normalized() * offset)
}

impl Interactive for MoveOpeningM {
    fn name(&self) -> &'static str {
        "arch.opening.move"
    }

    fn begin(&mut self, s: &mut Session) -> Result<Step, EngineError> {
        self.target = selected_opening(s);
        self.preselected = self.target.is_some();
        Ok(Step::Continue)
    }

    fn prompt(&self, s: &Session) -> Prompt {
        let centre = self.target.and_then(|id| {
            let model = &s.doc().ok()?.arch;
            let o = model.opening(id)?;
            let wall = model.wall(o.host)?;
            Some(wall.start + (wall.end - wall.start).normalized() * o.offset)
        });
        match centre {
            Some(c) => Prompt::new("Specify new position of the opening:", Accept::POINT).base(c),
            None => Prompt::new("Select a door or window:", Accept::POINT),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step, EngineError> {
        let p = match i {
            Input::Point(p) if p.is_finite() => p,
            Input::Enter => return Ok(Step::Done),
            Input::Cancel => return Ok(Step::Cancel),
            _ => return Ok(Step::Continue),
        };
        let model = &s.doc()?.arch;
        // The target may have been removed while the tool was running (undo).
        let Some(id) = self.target.filter(|id| model.opening(*id).is_some()) else {
            self.preselected = false;
            self.target = opening_under(model, p);
            return match self.target {
                Some(_) => Ok(Step::Continue),
                None => Err(EngineError::Other("No door or window there.".into())),
            };
        };
        // A first click on the selected opening itself takes hold of it; it is not a new place.
        if std::mem::take(&mut self.preselected) && model.opening(id).is_some_and(|o| pick_distance(model, o, p).is_some()) {
            return Ok(Step::Continue);
        }
        let Some(to) = new_place(model, id, p) else {
            return Err(EngineError::Other("The opening has no wall to move along.".into()));
        };
        s.execute("arch.opening.move", &json!({"id": opening_label(id), "at": [to.x, to.y]})).map_err(|e| match e {
            EngineError::BadParams { msg, .. } => EngineError::Other(msg),
            other => other,
        })?;
        self.target = None;
        Ok(Step::Continue)
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<cadcraft_doc::EntityKind> {
        let outline = || {
            let model = &s.doc().ok()?.arch;
            let id = self.target?;
            let o = model.opening(id)?;
            let wall = model.wall(o.host)?;
            let centre = new_place(model, id, cursor)?;
            let unit = (wall.end - wall.start).normalized();
            let along = unit * (o.width / 2.0);
            let across = unit.perp() * (wall.thickness / 2.0);
            let corners = [centre - along - across, centre + along - across, centre + along + across, centre - along + across];
            let sides = corners.iter().zip(corners.iter().cycle().skip(1));
            Some(sides.map(|(a, b)| cadcraft_doc::EntityKind::Line(cadcraft_doc::Line { a: a.to3(0.0), b: b.to3(0.0) })).collect())
        };
        outline().unwrap_or_default()
    }
}

/// Command specs for the opening module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("door", "Door", run_door)
            .menu(&["Architecture", "Doors and Windows", "Door"])
            .alias(&["dr"])
            .interactive(|_| Ok(Box::new(OpeningM::new(OpeningKind::Door)))),
        CommandSpec::new("window", "Window", run_window)
            .menu(&["Architecture", "Doors and Windows", "Window"])
            .alias(&["wn"])
            .interactive(|_| Ok(Box::new(OpeningM::new(OpeningKind::Window)))),
        CommandSpec::new("garagedoor", "Garage Door", run_garagedoor)
            .menu(&["Architecture", "Doors and Windows", "Garage Door"])
            .alias(&["gd"])
            .interactive(|_| Ok(Box::new(OpeningM::new(OpeningKind::GarageDoor)))),
        CommandSpec::new("casedopening", "Cased Opening", run_casedopening)
            .menu(&["Architecture", "Doors and Windows", "Cased Opening"])
            .interactive(|_| Ok(Box::new(OpeningM::new(OpeningKind::CasedOpening)))),
        CommandSpec::new("arch.opening.move", "Move Opening", run_opening_move).interactive(|_| Ok(Box::new(MoveOpeningM::default()))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A session with one 10-unit wall at the origin (host `w0`).
    fn session_with_wall() -> Session {
        let mut s = Session::new();
        let r = s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]}));
        r.expect("create wall");
        s
    }

    /// A session with the 10 m wall `w0` and one 0.9 m door `o0` at offset 3.0.
    fn session_with_door() -> Session {
        let mut s = session_with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1})).expect("create door");
        s
    }

    fn door_offset(s: &Session) -> f64 {
        s.doc().expect("doc").arch.opening(ArchId(0)).expect("door").offset
    }

    fn click(s: &mut Session, x: f64, y: f64) {
        s.input(Input::Point(Vec2::new(x, y))).expect("click");
    }

    #[test]
    fn a_click_picks_the_wall_under_it_not_another_in_its_line() {
        let mut s = Session::new();
        for x in [0.0, 10.0, 20.0] {
            s.execute("wall", &json!({"points": [[x, 7.7], [x + 1.7, 7.7]]})).expect("wall");
        }
        for (i, x) in [10.85, 20.85, 0.85].into_iter().enumerate() {
            s.start("window").expect("start");
            click(&mut s, x, 7.7 + 1e-8);
            click(&mut s, x, 7.7);
            let o = s.doc().expect("doc").arch.openings.get(i).cloned().expect("a window");
            assert_eq!(o.host.0, (x / 10.0) as u32);
        }
    }

    #[test]
    fn clicked_keywords_set_the_size_of_each_opening_tool() {
        for id in ["door", "window", "garagedoor", "casedopening"] {
            let mut s = session_with_wall();
            s.start(id).expect("start");
            click(&mut s, 5.0, 0.0);
            for (key, value) in [("Width", "1.9"), ("Height", "1.5")] {
                s.input(Input::Keyword(key.into())).expect("keyword");
                s.input(Input::Text(value.into())).expect("value");
            }
            click(&mut s, 5.0, 0.0);
            let o = s.doc().expect("doc").arch.openings.first().cloned().expect("an opening");
            assert_eq!((o.width, o.height), (1.9, 1.5), "{id}");
        }
    }

    /// Only a door has a leaf: the other tools offer no hinge and place their opening when one is typed.
    #[test]
    fn only_the_door_tool_offers_a_hinge() {
        for id in ["door", "window", "garagedoor", "casedopening"] {
            let mut s = session_with_wall();
            s.start(id).expect("start");
            click(&mut s, 5.0, 0.0);
            let offered = s.current_prompt().expect("a prompt").keywords.iter().any(|k| k == "Hinge");
            assert_eq!(offered, id == "door", "{id}");
            s.input(Input::Text("Hinge".into())).expect("text");
            click(&mut s, 5.0, 0.0);
            assert_eq!(s.doc().expect("doc").arch.openings.len(), 1, "{id}");
        }
    }

    /// Run `id` with `params`; each step says which refusal comes now and mends it with one value.
    /// After the last step the command succeeds.
    fn refusals_in_order(id: &str, mut params: Value, steps: &[(&str, &str, Value)]) -> Value {
        let mut s = session_with_wall();
        for (refusal, key, good) in steps {
            let e = s.execute(id, &params).expect_err(refusal).to_string();
            assert!(e.contains(refusal), "expected `{refusal}`, got `{e}` for {params}");
            assert!(s.doc().expect("doc").arch.openings.is_empty(), "a refused {id} placed an opening");
            params[*key] = good.clone();
        }
        s.execute(id, &params).expect("every parameter is mended")
    }

    #[test]
    fn a_door_with_many_bad_parameters_names_them_in_a_fixed_order() {
        let bad = json!({
            "swing": "up", "hinge": "up", "level": 7, "styleNumber": 0, "leaf": "mud", "leaves": 77, "operation": "spin", "mark": 4,
            "casingWidth": -1, "recessDepth": -1, "sill": -1, "height": -1, "width": -1, "label": 3, "style": "nope", "offset": "x", "wall": "w9",
            "hardware": 7, "grille": 5,
        });
        let r = refusals_in_order(
            "door",
            bad,
            &[
                ("`grille` must be null", "grille", Value::Null),
                ("`hardware` must be null", "hardware", Value::Null),
                ("no wall w9", "wall", json!("w0")),
                ("`offset` (number) or `at`", "offset", json!(5.0)),
                ("unknown style `nope`", "style", json!("hinged")),
                ("`label` must be a string", "label", json!("front")),
                ("`width` must be positive", "width", json!(0.9)),
                ("`height` must be positive", "height", json!(2.0)),
                ("`sill` must be zero or positive", "sill", json!(0.0)),
                ("`recessDepth` must be zero or positive", "recessDepth", json!(0.0)),
                ("`casingWidth` must be zero or positive", "casingWidth", json!(0.0)),
                ("`mark` must be a string", "mark", json!("W1")),
                ("must start with D", "mark", Value::Null),
                ("`operation` must be", "operation", json!("overhead")),
                ("`leaves` must be an integer", "leaves", json!(1)),
                ("`leaf` must be", "leaf", json!("slab")),
                ("`styleNumber` must be an integer", "styleNumber", json!(2)),
                ("overhead is a garage door", "operation", json!("swing")),
                ("unknown hinge `up`", "hinge", json!("right")),
                ("unknown swing `up`", "swing", json!("out")),
                ("unknown level 7", "level", json!(0)),
            ],
        );
        assert_eq!(r["openings"][0]["operation"], "swing");
        assert_eq!(r["openings"][0]["leaves"], 1);
    }

    #[test]
    fn a_window_with_many_bad_parameters_names_them_in_a_fixed_order() {
        let bad = json!({
            "level": "attic", "sideAngle": 5, "projectionDepth": 9, "styleNumber": 100, "sashes": 0,
            "projection": "oriel", "operation": "spin", "mark": "D1", "height": 0, "width": 0, "style": "nope", "wall": 3,
            "casingSides": "up", "sillSides": "up", "roofOffset": 2, "topRise": 0, "topShape": "pointed",
        });
        let r = refusals_in_order(
            "window",
            bad,
            &[
                ("`topShape` must be", "topShape", Value::Null),
                ("`topRise` must be", "topRise", Value::Null),
                ("`roofOffset` must be", "roofOffset", Value::Null),
                ("`sillSides` must be", "sillSides", json!("both")),
                ("`casingSides` must be", "casingSides", json!("both")),
                ("`wall` (string id) is required", "wall", json!("w0")),
                ("`offset` (number) or `at`", "at", json!([5.0, 0.0])),
                ("unknown style `nope`", "style", Value::Null),
                ("`width` must be positive", "width", json!(0.8)),
                ("`height` must be positive", "height", json!(9.0)),
                ("must start with W", "mark", Value::Null),
                ("`operation` must be", "operation", json!("casement")),
                ("`projection` must be", "projection", json!("bay")),
                ("`sashes` must be", "sashes", json!(3)),
                ("`styleNumber` must be", "styleNumber", json!(4)),
                ("`projectionDepth` must be a finite number", "projectionDepth", json!(1.2)),
                ("`sideAngle` must be a finite number", "sideAngle", json!(30.0)),
                ("projectionDepth", "width", json!(5.0)),
                ("unknown level \"attic\"", "level", json!(0)),
                ("would rise above the top of wall w0", "height", json!(1.2)),
            ],
        );
        assert_eq!(r["openings"][0]["operation"], "casement");
        assert_eq!(r["openings"][0]["sashes"], 3);
        assert_eq!(r["openings"][0]["sillSides"], "both");
    }

    /// The panes drawn are the sashes reported, and a number the style cannot have is refused with the reason.
    #[test]
    fn a_window_has_the_sashes_it_is_given_or_is_refused() {
        let place = |style: &str, sashes: u8| {
            let mut s = session_with_wall();
            let p = json!({"wall": "w0", "offset": 2.3, "width": 2.1, "height": 1.45, "sill": 0.85, "style": style, "sashes": sashes});
            s.execute("window", &p)?;
            s.execute("arch.inspect", &json!({"openings": true})).map(|r| r["openings"][0].clone())
        };
        for (style, sashes) in [
            ("slider", 3),
            ("slider", 4),
            ("double-hung", 2),
            ("double-hung", 4),
            ("casement", 3),
            ("fixed", 3),
            ("picture", 2),
            ("bay", 3),
            ("bow", 5),
        ] {
            let o = place(style, sashes).unwrap();
            assert_eq!(
                (o["sashes"].as_u64(), o["panes"].as_array().map(Vec::len)),
                (Some(u64::from(sashes)), Some(usize::from(sashes))),
                "{style}: {o}"
            );
        }
        for (style, sashes, why) in [
            ("double-hung", 3, "a double-hung window has an even number of sashes"),
            ("single-hung", 1, "a single-hung window has an even number of sashes"),
            ("slider", 1, "a slider has 2 to 4 sashes"),
            ("slider", 5, "a slider has 2 to 4 sashes"),
            ("bay", 4, "a bay or box window has exactly 3 sashes"),
            ("bow", 3, "a bow window has 4 to 9 sashes"),
        ] {
            let e = place(style, sashes).unwrap_err().to_string();
            assert!(e.contains(why), "{style} {sashes}: {e}");
        }
    }

    /// The sashes and the panes of opening `n`.
    fn sashes_and_panes(s: &mut Session, n: usize) -> (u64, usize) {
        let o = s.execute("arch.inspect", &json!({"openings": true})).unwrap()["openings"][n].clone();
        (o["sashes"].as_u64().unwrap(), o["panes"].as_array().unwrap().len())
    }

    /// A picture or a fixed window is one light unless sashes are asked for.
    #[test]
    fn a_fixed_window_is_one_light_unless_it_is_given_sashes() {
        let mut s = session_with_wall();
        let mut n = 0;
        let mut place = |s: &mut Session, more: Value| {
            let mut p = json!({"wall": "w0", "offset": 1.0 + 1.5 * n as f64, "width": 1.2, "height": 1.2});
            p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            s.execute("window", &p).unwrap();
            n += 1;
            sashes_and_panes(s, n - 1)
        };
        assert_eq!(place(&mut s, json!({"operation": "picture"})), (1, 1));
        assert_eq!(place(&mut s, json!({"operation": "fixed"})), (1, 1));
        assert_eq!(place(&mut s, json!({"style": "slider", "operation": "picture"})), (1, 1));
        assert_eq!(place(&mut s, json!({"operation": "fixed", "sashes": 3})), (3, 3));
        assert_eq!(place(&mut s, json!({"mark": "W70201"})), (2, 2));
        // Edited, from two sashes that were the operation's own.
        assert_eq!(place(&mut s, json!({"style": "double-hung"})), (2, 2));
        s.execute("opening.edit", &json!({"id": "o5", "operation": "fixed"})).unwrap();
        assert_eq!(sashes_and_panes(&mut s, 5), (1, 1));
        s.execute("opening.edit", &json!({"id": "o5", "sashes": 2})).unwrap();
        assert_eq!(sashes_and_panes(&mut s, 5), (2, 2));
        s.execute("opening.edit", &json!({"id": "o5", "operation": "picture"})).unwrap();
        assert_eq!(sashes_and_panes(&mut s, 5), (2, 2), "divided before, divided after");
    }

    /// A drawing whose fixed windows still carry the two sashes of the style they once had shows them as it always did.
    #[test]
    fn a_fixed_window_of_an_older_drawing_stays_one_light() {
        let mut s = session_with_wall();
        for (i, op) in ["picture", "fixed"].into_iter().enumerate() {
            s.execute("window", &json!({"wall": "w0", "offset": 2.0 + 2.0 * i as f64, "width": 1.2, "height": 1.2, "style": op})).unwrap();
            let stored = json!({"operation": op, "projection": "flat", "sashes": 2, "style_no": 1, "projection_depth": 0.6, "side_angle": 45.0});
            let doc = s.doc_mut().unwrap();
            doc.arch.openings[i].window_type = Some(serde_json::from_value(stored.clone()).unwrap());
            doc.touch_arch();
            assert_eq!(sashes_and_panes(&mut s, i).1, 1, "{op}");
            assert_eq!(serde_json::to_value(s.doc().unwrap().arch.openings[i].window_type).unwrap(), stored, "and is saved as it was");
        }
    }

    /// How many sashes a bay, a box or a bow has is the projection's matter, whatever they do.
    #[test]
    fn a_projecting_window_takes_the_sashes_of_its_projection() {
        let place = |more: Value| {
            let mut s = session_with_wall();
            let mut p = json!({"wall": "w0", "offset": 4.0, "width": 2.4, "height": 1.4});
            p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            s.execute("window", &p).map(|r| (sashes_and_panes(&mut s, 0), r["openings"][0]["mark"].clone()))
        };
        let (bay, mark) = place(json!({"style": "bay", "operation": "double-hung", "sashes": 3})).unwrap();
        assert_eq!((bay, &mark), ((3, 3), &json!("W21301")));
        assert_eq!(place(json!({"mark": mark})).unwrap().0, (3, 3), "its own mark is read");
        assert_eq!(place(json!({"projection": "bay", "operation": "single-hung", "sashes": 3})).unwrap().0, (3, 3));
        assert_eq!(place(json!({"style": "bow", "operation": "slider", "sashes": 5})).unwrap().0, (5, 5));
        for (more, why) in [
            (json!({"style": "bay", "operation": "double-hung", "sashes": 4}), "exactly 3 sashes"),
            (json!({"style": "bow", "operation": "slider", "sashes": 3}), "4 to 9 sashes"),
            (json!({"operation": "double-hung", "sashes": 3}), "an even number"),
        ] {
            let e = place(more).unwrap_err().to_string();
            assert!(e.contains(why), "{e}");
        }
    }

    /// A cased opening stands on the floor with no door, takes no door settings and only a
    /// no-operation mark.
    #[test]
    fn casedopening_places_a_floor_level_opening_without_a_door() {
        let mut s = session_with_wall();
        s.start("casedopening").expect("start");
        click(&mut s, 5.0, 0.0);
        click(&mut s, 5.0, 0.0);
        let o = s.doc().expect("doc").arch.openings.first().cloned().expect("an opening");
        assert_eq!(o.kind, OpeningKind::CasedOpening);
        assert!(o.sill.abs() < 1e-9, "on the floor");
        assert!(matches!(o.opening_type(), OpeningType::Door(d) if d.operation == DoorOperation::None && d.leaf == LeafKind::None));
        for (key, value) in [("hinge", json!("left")), ("leaf", json!("solid")), ("operation", json!("hinged"))] {
            let mut p = json!({"wall": "w0", "offset": 2.0});
            p[key] = value;
            assert!(s.execute("casedopening", &p).is_err(), "{key} is refused");
        }
        assert!(s.execute("casedopening", &json!({"wall": "w0", "offset": 2.0, "mark": "D111101"})).is_err());
        assert_eq!(s.doc().expect("doc").arch.openings.len(), 1);
    }

    #[test]
    fn move_opening_tool_moves_the_clicked_opening_to_the_second_click() {
        let mut s = session_with_door();
        s.start("arch.opening.move").expect("start");
        click(&mut s, 8.0, 4.0);
        assert!(s.current_prompt().is_some_and(|p| p.base.is_none()), "a click on nothing picks nothing and keeps the tool");
        click(&mut s, 3.4, 0.0);
        click(&mut s, 6.0, 0.7);
        assert!((door_offset(&s) - 6.0).abs() < 1e-9, "offset {}", door_offset(&s));
        s.input(Input::Enter).expect("enter");
        assert!(s.current_prompt().is_none(), "one Enter ends the tool");
    }

    #[test]
    fn move_opening_tool_cancel_leaves_opening_in_place() {
        let mut s = session_with_door();
        s.start("arch.opening.move").expect("start");
        click(&mut s, 3.0, 0.0);
        s.input(Input::Cancel).expect("cancel");
        assert!((door_offset(&s) - 3.0).abs() < 1e-9, "offset should be unchanged after cancel");
        assert!(s.current_prompt().is_none(), "cancel ends the tool");
    }

    #[test]
    fn move_opening_tool_moves_a_window() {
        let mut s = session_with_wall();
        s.execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 1.2, "height": 1.2, "sill": 0.9})).expect("create window");
        s.start("arch.opening.move").expect("start");
        click(&mut s, 3.0, 0.0);
        click(&mut s, 7.0, 0.0);
        let d = s.doc().expect("doc");
        let offset = d.arch.opening(ArchId(0)).expect("window").offset;
        assert!((offset - 7.0).abs() < 1e-9, "window offset should be 7.0, got {}", offset);
        s.input(Input::Enter).expect("enter");
    }

    #[test]
    fn move_opening_tool_undo_restores_position() {
        let mut s = session_with_door();
        s.start("arch.opening.move").expect("start");
        click(&mut s, 3.0, 0.0);
        click(&mut s, 7.0, 0.0);
        assert!((door_offset(&s) - 7.0).abs() < 1e-9, "offset should be 7.0 before undo");
        s.input(Input::Enter).expect("enter");
        s.undo().expect("undo");
        assert!((door_offset(&s) - 3.0).abs() < 1e-9, "offset should be 3.0 after undo");
    }

    #[test]
    fn move_opening_tool_clicks_far_vertically() {
        let mut s = session_with_door();
        s.start("arch.opening.move").expect("start");
        click(&mut s, 3.0, 0.0);
        click(&mut s, 6.0, 15.0);
        assert!((door_offset(&s) - 6.0).abs() < 1e-9, "offset should be 6.0 after far click");
        s.input(Input::Enter).expect("enter");
    }

    #[test]
    fn move_opening_tool_move_to_same_position_is_noop() {
        let mut s = session_with_door();
        s.start("arch.opening.move").expect("start");
        click(&mut s, 3.0, 0.0);
        click(&mut s, 3.0, 0.0);
        assert!((door_offset(&s) - 3.0).abs() < 1e-9, "offset should be unchanged");
        s.input(Input::Enter).expect("enter");
    }

    #[test]
    fn move_opening_tool_one_wall_two_openings() {
        let mut s = session_with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0, "width": 0.9, "height": 2.1})).expect("door 1");
        s.execute("door", &json!({"wall": "w0", "offset": 7.0, "width": 0.9, "height": 2.1})).expect("door 2");
        s.start("arch.opening.move").expect("start");
        click(&mut s, 2.0, 0.0);
        click(&mut s, 4.0, 0.0);
        let d = s.doc().expect("doc");
        let o0 = d.arch.opening(ArchId(0)).expect("door 0").offset;
        let o1 = d.arch.opening(ArchId(1)).expect("door 1").offset;
        assert!((o0 - 4.0).abs() < 1e-9, "door 0 should be at 4.0, got {}", o0);
        assert!((o1 - 7.0).abs() < 1e-9, "door 1 should be unchanged at 7.0, got {}", o1);
        s.input(Input::Enter).expect("enter");
    }

    #[test]
    fn move_opening_tool_uses_the_selected_opening() {
        let mut s = session_with_door();
        s.set_selection(vec![opening_handle(ArchId(0))]);
        s.start("arch.opening.move").expect("start");
        click(&mut s, 7.0, 0.0);
        assert!((door_offset(&s) - 7.0).abs() < 1e-9, "offset {}", door_offset(&s));
        s.input(Input::Enter).expect("enter");

        // Clicking the selected door first, as one would to pick it, does not move it.
        s.set_selection(vec![opening_handle(ArchId(0))]);
        s.start("arch.opening.move").expect("start");
        click(&mut s, 7.4, 0.0);
        assert!((door_offset(&s) - 7.0).abs() < 1e-9, "offset {}", door_offset(&s));
        click(&mut s, 4.0, 0.0);
        assert!((door_offset(&s) - 4.0).abs() < 1e-9, "offset {}", door_offset(&s));
    }

    #[test]
    fn move_opening_tool_keeps_the_opening_inside_its_wall() {
        let mut s = session_with_door();
        for x in [-5.0, 20.0] {
            s.start("arch.opening.move").expect("start");
            let at = door_offset(&s);
            click(&mut s, at, 0.0);
            click(&mut s, x, 0.0);
            let now = door_offset(&s);
            assert!(now > 0.45 && now < 9.55 && (now - x).abs() < (at - x).abs(), "offset {now}");
            s.input(Input::Enter).expect("enter");
        }
    }

    #[test]
    fn move_opening_tool_previews_the_new_place() {
        let mut s = session_with_door();
        s.start("arch.opening.move").expect("start");
        click(&mut s, 3.0, 0.0);
        let xs: Vec<f64> = s
            .preview(Vec2::new(7.0, 1.0))
            .iter()
            .filter_map(|e| match &e.kind {
                cadcraft_doc::EntityKind::Line(l) => Some(l.a.x),
                _ => None,
            })
            .collect();
        assert!(!xs.is_empty() && xs.iter().all(|x| (x - 7.0).abs() < 0.5), "{xs:?}");
        assert!((door_offset(&s) - 3.0).abs() < 1e-9, "the preview moves nothing");
    }

    #[test]
    fn door_reports_an_o_prefixed_id_and_a000_handle() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1})).expect("door execute");
        let one = &r["openings"].as_array().expect("openings")[0];
        assert_eq!(one["id"], json!("o0"), "id should be o0");
        let handle = one["handle"].as_str().expect("handle is a string");
        assert!(handle == "a0008000", "handle should be a0008000, got {handle}");
        assert_eq!(one["wall"], json!("w0"), "wall should be w0");
    }

    #[test]
    fn door_command_places_an_opening_and_bumps_revision() {
        let mut s = session_with_wall();
        let rev_before = s.doc().expect("doc").arch_revision;
        let r = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1})).expect("door execute");
        let rev_after = s.doc().expect("doc").arch_revision;
        assert_ne!(rev_before, rev_after, "arch revision did not change");
        let one = &r["openings"].as_array().expect("openings")[0];
        assert_eq!(one["wall"], json!("w0"));
        assert_eq!(one["offset"], json!(3.0));
        assert_eq!(one["width"], json!(0.9));
        assert_eq!(one["resized"], json!(false));
        assert_eq!(r["revision"], json!(rev_after));
    }

    #[test]
    fn window_stores_the_sill_and_recess() {
        let mut s = session_with_wall();
        s.execute("window", &json!({"wall": "w0", "offset": 2.0, "sill": 0.9, "recessDepth": 0.05})).expect("window execute");
        let d = s.doc().expect("doc");
        let opening = &d.arch.openings[0];
        assert!((opening.sill - 0.9).abs() < 1e-9, "sill should be 0.9, got {}", opening.sill);
        assert!((opening.sill_depth - 0.03).abs() < 1e-9, "sill_depth should stay at the default 0.03, got {}", opening.sill_depth);
        assert!((opening.recess - 0.05).abs() < 1e-9, "recess should be 0.05, got {}", opening.recess);
    }

    /// A door with no `style` param keeps the kind default (`"hinged"`).
    #[test]
    fn door_without_style_keeps_the_hinged_default() {
        let mut s = session_with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1})).expect("door execute");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.openings[0].style, "hinged");
    }

    /// A garage door with no `style` param keeps the kind default (`"garage"`).
    #[test]
    fn garagedoor_without_style_keeps_the_garage_style() {
        let mut s = session_with_wall();
        s.execute("garagedoor", &json!({"wall": "w0", "offset": 4.0, "width": 1.8, "height": 2.1})).expect("garage door execute");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.openings[0].style, "garage");
    }

    /// A window's `sill` height is stored separately from `sill_depth`; the
    /// latter is the sill board's projection and keeps the `Opening::new`
    /// default (0.03).
    #[test]
    fn window_sill_does_not_overwrite_sill_depth() {
        let mut s = session_with_wall();
        s.execute("window", &json!({"wall": "w0", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9, "recessDepth": 0.05}))
            .expect("window execute");
        let d = s.doc().expect("doc");
        let opening = &d.arch.openings[0];
        assert!((opening.sill - 0.9).abs() < 1e-9, "sill should be 0.9, got {}", opening.sill);
        assert!((opening.sill_depth - 0.03).abs() < 1e-9, "sill_depth should stay at the default 0.03, got {}", opening.sill_depth);
    }

    #[test]
    fn garagedoor_command_enforces_the_minimum_width() {
        let mut s = session_with_wall();
        let r = s.execute("garagedoor", &json!({"wall": "w0", "offset": 2.0, "width": 1.0}));
        let err = r.expect_err("garage door with width 1.0 < 1.8 m min should fail");
        assert!(err.to_string().contains("1.8"), "expected min-width error, got: {err}");
    }

    #[test]
    fn door_command_accepts_a_point_instead_of_an_offset() {
        let mut s = session_with_wall();
        // Wall w0 runs (0,0) -> (10,0); (3,0) projects to offset 3.0.
        let r = s.execute("door", &json!({"wall": "w0", "at": [3.0, 0.0], "width": 0.9, "height": 2.1})).expect("door with point execute");
        let one = &r["openings"].as_array().expect("openings")[0];
        assert_eq!(one["offset"], json!(3.0));
    }

    #[test]
    fn unknown_style_is_a_bad_params_error() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.1, "style": "spinning"}));
        let err = r.expect_err("unknown door style should be rejected");
        assert!(err.to_string().contains("unknown style"), "expected unknown-style error, got: {err}");
    }

    #[test]
    fn missing_offset_is_a_bad_params_error() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "width": 0.9, "height": 2.1}));
        let err = r.expect_err("missing offset/point should be rejected");
        assert!(err.to_string().contains("`offset` (number) or `at`"), "expected missing-offset error, got: {err}");
    }

    #[test]
    fn door_command_is_undoable() {
        let mut s = session_with_wall();
        let before = s.doc().expect("doc").arch.openings.len();
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1})).expect("door execute");
        let mid = s.doc().expect("doc").arch.openings.len();
        assert_eq!(mid, before + 1, "opening should be added");
        s.undo().expect("undo after door");
        let after = s.doc().expect("doc").arch.openings.len();
        assert_eq!(after, before, "opening should be removed by undo");
    }

    #[test]
    fn each_opening_command_is_one_undo_step() {
        for id in ["door", "window", "garagedoor", "casedopening"] {
            let mut s = session_with_wall();
            let before = s.doc().expect("doc").arch.openings.len();
            s.start(id).expect("start");
            s.input(Input::Pick(vec![cadcraft_doc::arch_handle(ArchId(0))])).expect("pick");
            s.input(Input::Text("3.0".into())).expect("offset");
            s.input(Input::Enter).expect("finish");
            let after = s.doc().expect("doc").arch.openings.len();
            assert_eq!(after, before + 1, "should have added one opening for {id}");
            s.undo().expect("undo");
            let after_undo = s.doc().expect("doc").arch.openings.len();
            assert_eq!(after_undo, before, "undo should remove the opening for {id}");
        }
    }

    #[test]
    fn opening_machine_selects_a_wall_then_an_offset() {
        let mut s = session_with_wall();
        let before = s.doc().expect("doc").arch.openings.len();
        s.start("door").expect("start");
        s.input(Input::Pick(vec![cadcraft_doc::arch_handle(ArchId(0))])).expect("pick");
        s.input(Input::Text("3.0".into())).expect("offset");
        s.input(Input::Enter).expect("finish");
        let after = s.doc().expect("doc").arch.openings.len();
        assert_eq!(after, before + 1, "should have added one opening");
        let opening = &s.doc().expect("doc").arch.openings[after - 1];
        assert_eq!(opening.offset, 3.0, "offset should be 3.0");
    }

    #[test]
    fn opening_machine_cancel_leaves_the_model_unchanged() {
        let mut s = session_with_wall();
        let before = s.doc().expect("doc").arch.openings.len();
        s.start("door").expect("start");
        s.input(Input::Pick(vec![cadcraft_doc::arch_handle(ArchId(0))])).expect("pick");
        s.input(Input::Cancel).expect("cancel");
        let after = s.doc().expect("doc").arch.openings.len();
        assert_eq!(after, before, "cancel should not add any opening");
    }

    #[test]
    fn opening_machine_keyword_changes_the_width() {
        let mut s = session_with_wall();
        let before = s.doc().expect("doc").arch.openings.len();
        s.start("door").expect("start");
        s.input(Input::Pick(vec![cadcraft_doc::arch_handle(ArchId(0))])).expect("pick");
        s.input(Input::Text("Width".into())).expect("width keyword");
        s.input(Input::Text("1.5".into())).expect("width value");
        s.input(Input::Text("3.0".into())).expect("offset");
        s.input(Input::Enter).expect("finish");
        let after = s.doc().expect("doc").arch.openings.len();
        assert_eq!(after, before + 1, "should have added one opening");
        let opening = &s.doc().expect("doc").arch.openings[after - 1];
        assert_eq!(opening.width, 1.5, "width should be 1.5 (user-set), not the default 0.9");
    }

    #[test]
    fn opening_move_updates_the_offset() {
        let mut s = session_with_door();
        let r = s.execute("arch.opening.move", &json!({"id": "o0", "offset": 6.5})).expect("move opening");
        assert_eq!(r["offset"], json!(6.5), "moved offset should be echoed");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.opening(ArchId(0)).map(|o| o.offset), Some(6.5), "stored offset should be 6.5");
    }

    #[test]
    fn opening_move_rejects_an_offset_past_the_wall_end() {
        let mut s = session_with_door();
        let r = s.execute("arch.opening.move", &json!({"id": "o0", "offset": 9.9}));
        let err = r.expect_err("offset 9.9 on a 10 m wall must fail (rough span exceeds wall)");
        assert!(!err.to_string().is_empty(), "expected a placement error, got empty");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.opening(ArchId(0)).map(|o| o.offset), Some(3.0), "stored offset must be unchanged");
    }

    #[test]
    fn opening_move_rejects_an_unknown_id() {
        let mut s = session_with_door();
        let r = s.execute("arch.opening.move", &json!({"id": "o99"}));
        let err = r.expect_err("moving a non-existent opening should be rejected");
        assert!(err.to_string().contains("no opening"), "expected 'no opening' error, got: {err}");
    }

    #[test]
    fn opening_move_accepts_a_point_instead_of_an_offset() {
        let mut s = session_with_door();
        // Wall w0 runs (0,0) -> (10,0); (6,0) projects to offset 6.0.
        let r = s.execute("arch.opening.move", &json!({"id": "o0", "at": [6.0, 0.0]})).expect("move opening via point");
        assert_eq!(r["offset"], json!(6.0), "projected offset should be 6.0");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.opening(ArchId(0)).map(|o| o.offset), Some(6.0), "stored offset should be 6.0");
    }

    #[test]
    fn opening_move_is_undoable() {
        let mut s = session_with_door();
        let before = s.doc().expect("doc").arch.opening(ArchId(0)).map(|o| o.offset);
        s.execute("arch.opening.move", &json!({"id": "o0", "offset": 5.0})).expect("move opening");
        let mid = s.doc().expect("doc").arch.opening(ArchId(0)).map(|o| o.offset);
        assert_eq!(mid, Some(5.0), "offset should be 5.0 after move");
        s.undo().expect("undo after move");
        let after = s.doc().expect("doc").arch.opening(ArchId(0)).map(|o| o.offset);
        assert_eq!(after, before, "offset should be restored after undo");
    }

    #[test]
    fn window_command_defaults_the_sill() {
        let mut s = session_with_wall();
        let r = s.execute("window", &json!({"wall": "w0", "offset": 2.0})).expect("window with default sill");
        let d = s.doc().expect("doc");
        let opening = &d.arch.openings[0];
        assert!((opening.sill - 0.9).abs() < 1e-9, "sill should default to 0.9, got {}", opening.sill);
    }

    #[test]
    fn opening_move_rejects_a_position_past_the_wall() {
        let mut s = session_with_door();
        let r = s.execute("arch.opening.move", &json!({"id": "o0", "at": [15.0, 0.0]}));
        let err = r.expect_err("point past the wall end must be rejected");
        assert!(!err.to_string().is_empty(), "expected a placement error, got empty");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.opening(ArchId(0)).map(|o| o.offset), Some(3.0), "stored offset must be unchanged");
    }

    /// A wall, then a door and a window: the save-time proxy layers are created on
    /// first use — `A-DOOR` for the door, `A-GLAZ` for the window — each exactly once.
    #[test]
    fn door_and_window_create_their_layers() {
        let mut s = session_with_wall();
        s.execute("door", &json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1 })).unwrap();
        s.execute("window", &json!({ "wall": "w0", "offset": 6.0, "width": 1.2, "height": 1.2 })).unwrap();
        let d = s.doc().expect("doc");
        assert!(d.layers.iter().any(|l| l.name == "A-DOOR"), "A-DOOR not created by the door command");
        assert!(d.layers.iter().any(|l| l.name == "A-GLAZ"), "A-GLAZ not created by the window command");
        assert_eq!(d.layers.iter().filter(|l| l.name == "A-DOOR").count(), 1, "A-DOOR created more than once");
        assert_eq!(d.layers.iter().filter(|l| l.name == "A-GLAZ").count(), 1, "A-GLAZ created more than once");
    }

    /// A wall, door, window and roof together create four distinct arch layers,
    /// each exactly once, with no duplication across commands.
    #[test]
    fn multiple_arch_commands_create_distinct_layers() {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "exterior": true })).unwrap();
        s.execute("door", &json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1 })).unwrap();
        s.execute("window", &json!({ "wall": "w1", "offset": 3.0, "width": 1.2, "height": 1.2 })).unwrap();
        let d = s.doc_mut().expect("doc");
        d.arch.levels.push(cadcraft_doc::Level { index: 1, name: "Level 1".into(), ..cadcraft_doc::Level::default() });
        d.touch_arch();
        s.execute("roofauto", &json!({ "pitch": 6.0 })).unwrap();

        let d = s.doc().expect("doc");
        for name in ["A-WALL", "A-DOOR", "A-GLAZ", "A-ROOF"] {
            assert!(d.layers.iter().any(|l| l.name == name), "{name} not created");
            assert_eq!(d.layers.iter().filter(|l| l.name == name).count(), 1, "{name} created more than once");
        }
    }

    /// A non-numeric offset is rejected as a bad-params error (not silently accepted).
    #[test]
    fn door_rejects_nan_offset() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": "not-a-number", "width": 0.9, "height": 2.1}));
        let err = r.expect_err("non-numeric offset should be rejected");
        assert!(err.to_string().contains("offset"), "expected offset error, got: {err}");
    }

    #[test]
    fn door_rejects_infinite_width() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 1e308, "height": 2.1}));
        let err = r.expect_err("infinite width should be rejected");
        assert!(!err.to_string().is_empty(), "expected an error for infinite width");
    }

    #[test]
    fn door_rejects_negative_height() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": -1.0}));
        let err = r.expect_err("negative height should be rejected");
        assert!(!err.to_string().is_empty(), "expected an error for negative height");
    }

    #[test]
    fn door_rejects_zero_height() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 0.0}));
        let err = r.expect_err("zero height should be rejected");
        assert!(!err.to_string().is_empty(), "expected an error for zero height");
    }

    #[test]
    fn door_accepts_offset_at_wall_start() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 0.8, "width": 0.9, "height": 2.1}));
        assert!(r.is_ok(), "door at offset 0.8 should succeed: {:?}", r.err());
    }

    #[test]
    fn door_accepts_offset_near_wall_end() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 9.2, "width": 0.9, "height": 2.1}));
        assert!(r.is_ok(), "door at offset 9.2 should succeed: {:?}", r.err());
    }

    #[test]
    fn window_rejects_negative_sill() {
        let mut s = session_with_wall();
        let r = s.execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 1.2, "height": 1.2, "sill": -0.1}));
        let err = r.expect_err("negative sill should be rejected");
        assert!(!err.to_string().is_empty(), "expected an error for negative sill");
    }

    #[test]
    fn garagedoor_rejects_negative_width() {
        let mut s = session_with_wall();
        let r = s.execute("garagedoor", &json!({"wall": "w0", "offset": 3.0, "width": -1.0}));
        let err = r.expect_err("negative width should be rejected");
        assert!(!err.to_string().is_empty(), "expected an error for negative width");
    }

    /// A zero width is rejected (width must be > 0).
    #[test]
    fn door_rejects_zero_width() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.0, "height": 2.1}));
        let err = r.expect_err("zero width should be rejected");
        assert!(!err.to_string().is_empty(), "expected an error, got empty");
    }

    /// Moving an opening to its current offset succeeds and is a no-op.
    #[test]
    fn opening_move_to_same_position_succeeds() {
        let mut s = session_with_door();
        let r = s.execute("arch.opening.move", &json!({"id": "o0", "offset": 3.0})).expect("move to same position");
        assert_eq!(r["offset"], json!(3.0), "offset should be echoed");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.opening(ArchId(0)).map(|o| o.offset), Some(3.0), "stored offset should be unchanged");
    }

    /// Moving one opening does not affect other openings on the same wall.
    #[test]
    fn opening_move_with_two_openings_only_moves_one() {
        let mut s = session_with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0, "width": 0.9, "height": 2.1})).expect("door 1");
        s.execute("door", &json!({"wall": "w0", "offset": 6.0, "width": 0.9, "height": 2.1})).expect("door 2");
        s.execute("arch.opening.move", &json!({"id": "o0", "offset": 4.0})).expect("move o0");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.opening(ArchId(0)).map(|o| o.offset), Some(4.0), "o0 should be at 4.0");
        assert_eq!(d.arch.opening(ArchId(1)).map(|o| o.offset), Some(6.0), "o1 should be unchanged at 6.0");
    }

    /// With fit=true, an oversized opening is resized to fit within the wall.
    #[test]
    fn door_with_fit_true_resizes_to_fit() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 10.0, "height": 2.1, "fit": true})).expect("door with fit");
        let one = &r["openings"].as_array().expect("openings")[0];
        assert!(one["width"].as_f64().unwrap() < 10.0, "width should be resized to fit");
        assert_eq!(one["resized"], json!(true), "resized should be true");
    }

    /// Style parsing is case-insensitive: "HINGED", "Hinged", "hinged" all store "hinged".
    #[test]
    fn door_style_is_case_insensitive() {
        let mut s = session_with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.1, "style": "HINGED"})).expect("HINGED");
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "Hinged"})).expect("Hinged");
        s.execute("door", &json!({"wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.1, "style": "hinged"})).expect("hinged");
        let d = s.doc().expect("doc");
        for (i, o) in d.arch.openings.iter().enumerate() {
            assert_eq!(o.style, "hinged", "opening {i} style should be lowercase hinged");
        }
    }

    /// An explicit window style overrides the kind default.
    #[test]
    fn window_with_explicit_style_stores_it() {
        let mut s = session_with_wall();
        s.execute("window", &json!({"wall": "w0", "offset": 2.0, "width": 1.2, "height": 1.2, "style": "casement"})).expect("window casement");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.openings[0].style, "casement", "explicit window style should be stored");
    }

    /// An explicit garage door style overrides the kind default.
    #[test]
    fn garagedoor_with_explicit_style_stores_it() {
        let mut s = session_with_wall();
        s.execute("garagedoor", &json!({"wall": "w0", "offset": 2.0, "width": 1.8, "height": 2.1, "style": "sectional"})).expect("garage sectional");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.openings[0].style, "sectional", "explicit garage door style should be stored");
    }

    /// Hinge and swing parsing is case-insensitive.
    #[test]
    fn door_hinge_and_swing_are_case_insensitive() {
        let mut s = session_with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.1, "hinge": "LEFT", "swing": "OUT"}))
            .expect("door LEFT OUT");
        let d = s.doc().expect("doc");
        let o = &d.arch.openings[0];
        assert_eq!(o.hinge, Hinge::Left, "LEFT should parse as Hinge::Left");
        assert_eq!(o.swing, Swing::Out, "OUT should parse as Swing::Out");
    }

    /// A sill of exactly 0.0 is accepted (the validation is >= 0.0).
    #[test]
    fn zero_sill_is_accepted() {
        let mut s = session_with_wall();
        s.execute("window", &json!({"wall": "w0", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.0})).expect("window sill 0");
        let d = s.doc().expect("doc");
        assert!((d.arch.openings[0].sill - 0.0).abs() < 1e-9, "sill should be 0.0");
    }

    /// Multiple openings on the same wall each keep their own style defaults.
    #[test]
    fn multiple_openings_keep_their_own_defaults() {
        let mut s = session_with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.1})).expect("door 1");
        s.execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 1.2, "height": 1.2})).expect("window 1");
        s.execute("door", &json!({"wall": "w0", "offset": 5.0, "width": 0.9, "height": 2.1})).expect("door 2");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.openings.len(), 3, "should have 3 openings");
        assert_eq!(d.arch.openings[0].style, "hinged", "first door should be hinged");
        assert_eq!(d.arch.openings[1].style, "slider", "window should be slider");
        assert_eq!(d.arch.openings[2].style, "hinged", "second door should be hinged");
    }

    /// Moving an opening requires either an offset or a point.
    #[test]
    fn opening_move_rejects_missing_offset_and_point() {
        let mut s = session_with_door();
        let r = s.execute("arch.opening.move", &json!({"id": "o0"}));
        let err = r.expect_err("missing both offset and point should be rejected");
        assert!(err.to_string().contains("`offset` (number) or `at`"), "expected missing-offset error, got: {err}");
    }

    /// When both offset and point are provided, offset takes precedence.
    #[test]
    fn opening_move_offset_takes_precedence_over_point() {
        let mut s = session_with_door();
        // offset 6.5, point projects to 7.0 - offset should win
        let r = s.execute("arch.opening.move", &json!({"id": "o0", "offset": 6.5, "at": [7.0, 0.0]})).expect("move with both");
        assert_eq!(r["offset"], json!(6.5), "offset should take precedence");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.opening(ArchId(0)).map(|o| o.offset), Some(6.5), "stored offset should be 6.5");
    }

    /// Moving an opening bumps the arch revision.
    #[test]
    fn opening_move_bumps_revision() {
        let mut s = session_with_door();
        let rev_before = s.doc().expect("doc").arch_revision;
        s.execute("arch.opening.move", &json!({"id": "o0", "offset": 5.0})).expect("move opening");
        let rev_after = s.doc().expect("doc").arch_revision;
        assert_ne!(rev_before, rev_after, "revision should change after move");
    }

    /// A null offset is rejected (not silently treated as missing).
    #[test]
    fn opening_move_rejects_null_offset() {
        let mut s = session_with_door();
        let r = s.execute("arch.opening.move", &json!({"id": "o0", "offset": null}));
        let err = r.expect_err("null offset should be rejected");
        assert!(!err.to_string().is_empty(), "expected an error, got empty");
    }

    #[test]
    fn opening_move_reply_names_the_opening() {
        let mut s = session_with_door();
        let r = s.execute("arch.opening.move", &json!({"id": "o0", "offset": 5.0})).expect("move");
        assert_eq!(r["moved"], "o0");
    }

    /// The opening id can be a bare number (no prefix).
    #[test]
    fn opening_move_accepts_bare_number_id() {
        let mut s = session_with_door();
        let r = s.execute("arch.opening.move", &json!({"id": "0", "offset": 5.0})).expect("move with bare number");
        assert!(r["moved"].is_string(), "moved should be a string");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.opening(ArchId(0)).map(|o| o.offset), Some(5.0), "stored offset should be 5.0");
    }

    /// The opening id can use the wall prefix format (w0).
    #[test]
    fn opening_move_accepts_wall_id_format() {
        let mut s = session_with_door();
        let r = s.execute("arch.opening.move", &json!({"id": "w0", "offset": 5.0})).expect("move with w-prefixed id");
        assert!(r["moved"].is_string(), "moved should be a string");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.opening(ArchId(0)).map(|o| o.offset), Some(5.0), "stored offset should be 5.0");
    }

    /// The response includes the current arch revision matching the doc.
    #[test]
    fn opening_move_returns_revision() {
        let mut s = session_with_door();
        let r = s.execute("arch.opening.move", &json!({"id": "o0", "offset": 5.0})).expect("move opening");
        let rev = r["revision"].as_u64().expect("revision should be a number");
        let d = s.doc().expect("doc");
        assert_eq!(rev, d.arch_revision, "revision in response should match doc revision");
    }

    /// A negative offset is rejected (the opening would be before the wall start).
    #[test]
    fn door_rejects_negative_offset() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": -1.0, "width": 0.9, "height": 2.1}));
        let err = r.expect_err("negative offset should be rejected");
        assert!(!err.to_string().is_empty(), "expected an error, got empty");
    }

    /// An offset past the wall end is rejected (the opening would be after the wall end).
    #[test]
    fn door_rejects_offset_past_wall_end() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 11.0, "width": 0.9, "height": 2.1}));
        let err = r.expect_err("offset past wall end should be rejected");
        assert!(!err.to_string().is_empty(), "expected an error, got empty");
    }

    /// A session with a wall spanning Lower (-1.2) .. Main (elevation 2.7, 2.4 tall)
    /// and an Entry landing level at 0.15.
    fn session_with_split_levels() -> Session {
        use cadcraft_doc::Level;
        let mut s = Session::new();
        let d = s.doc_mut().expect("doc");
        d.arch.levels.clear();
        d.arch.levels.push(Level { index: 0, name: "Lower".into(), elevation: -1.2, ceiling_height: 2.4, ..Level::default() });
        d.arch.levels.push(Level { index: 1, name: "Entry".into(), elevation: 0.15, ceiling_height: 2.4, ..Level::default() });
        d.arch.levels.push(Level { index: 2, name: "Main".into(), elevation: 2.7, ceiling_height: 2.4, ..Level::default() });
        d.touch_arch();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0]], "thickness": 0.2, "level": "Lower", "topLevel": "Main"})).expect("spanning wall");
        s
    }

    #[test]
    fn a_door_placed_on_a_landing_level_sits_on_the_landing() {
        let mut s = session_with_split_levels();
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "level": "Entry"})).expect("door on Entry");
        let d = s.doc().expect("doc");
        let w = &d.arch.walls[0];
        let o = &d.arch.openings[0];
        assert!((w.bottom_z(&d.arch.levels) + o.sill - 0.15).abs() < 1e-9, "sill {}", o.sill);
    }

    #[test]
    fn a_level_the_wall_does_not_span_is_refused() {
        let mut s = session_with_split_levels();
        s.execute("wall", &json!({"points": [[0, 5], [10, 5]], "thickness": 0.2, "level": "Entry"})).expect("single-level wall");
        let r = s.execute("door", &json!({"wall": "w1", "offset": 3.0, "level": "Main"}));
        assert!(r.is_err(), "wall not spanning Main must refuse");
        assert!(s.doc().expect("doc").arch.openings.is_empty());
    }

    #[test]
    fn a_door_without_level_keeps_its_sill() {
        let mut s = session_with_split_levels();
        s.execute("door", &json!({"wall": "w0", "offset": 3.0})).expect("door");
        s.execute("window", &json!({"wall": "w0", "offset": 6.0})).expect("window");
        let d = s.doc().expect("doc");
        assert!(d.arch.openings[0].sill.abs() < 1e-9);
        assert!((d.arch.openings[1].sill - 0.9).abs() < 1e-9);
    }

    #[test]
    fn a_window_on_a_level_has_sill_above_that_level_floor() {
        let mut s = session_with_split_levels();
        s.execute("window", &json!({"wall": "w0", "offset": 3.0, "level": "Entry"})).expect("window on Entry");
        let d = s.doc().expect("doc");
        let w = &d.arch.walls[0];
        let o = &d.arch.openings[0];
        let wall_bottom = w.bottom_z(&d.arch.levels);
        let entry_floor = 0.15;
        let expected_sill = entry_floor - wall_bottom + 0.9;
        assert!((o.sill - expected_sill).abs() < 1e-9, "sill should be 0.9 above Entry floor, got {}", o.sill);
    }

    #[test]
    fn a_door_on_a_level_with_explicit_sill() {
        let mut s = session_with_split_levels();
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "level": "Entry", "sill": 0.1})).expect("door on Entry with sill");
        let d = s.doc().expect("doc");
        let w = &d.arch.walls[0];
        let o = &d.arch.openings[0];
        let wall_bottom = w.bottom_z(&d.arch.levels);
        let entry_floor = 0.15;
        let expected_sill = entry_floor - wall_bottom + 0.1;
        assert!((o.sill - expected_sill).abs() < 1e-9, "sill should be 0.1 above Entry floor, got {}", o.sill);
    }

    #[test]
    fn a_door_whose_head_exceeds_the_wall_top_on_a_level_is_refused() {
        let mut s = session_with_split_levels();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "level": "Main", "height": 3.0}));
        let err = r.expect_err("door with height 3.0 on Main level should exceed wall top");
        assert!(!err.to_string().is_empty(), "expected an error, got empty");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "no opening should be added");
    }

    #[test]
    fn window_accepts_grille_top_sides() {
        let mut s = session_with_wall();
        let r = s
            .execute(
                "window",
                &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 1.5, "sill": 0.6, "topShape": "round",
                        "grille": {"across": 2, "down": 3, "part": "top"}, "sillSides": "both", "casingSides": "NONE", "topRise": 0.2, "roofOffset": 0.3}),
            )
            .unwrap();
        let o = &r["openings"][0];
        assert_eq!(o["topShape"], json!("round"));
        assert_eq!(o["grille"], json!({"across": 2, "down": 3, "part": "top"}));
        assert_eq!((o["sillSides"].as_str(), o["casingSides"].as_str()), (Some("both"), Some("none")));
        let op = &s.doc().unwrap().arch.openings[0];
        assert_eq!(op.grille, Some(Grille { across: 2, down: 3, top_only: true, ..Default::default() }));
        assert_eq!((op.top, op.top_rise, op.roof_offset), (OpeningTop::Round, 0.2, 0.3));
        assert_eq!((op.sill_sides, op.casing_sides), (OpeningSides::BOTH, OpeningSides::NONE));
        // Defaults: plain glass, square top, right sides; "whole" is the default part.
        let r = s.execute("window", &json!({"wall": "w0", "offset": 6.0, "grille": {"across": 1, "down": 2}})).unwrap();
        let o = &r["openings"][0];
        assert_eq!((o["topShape"].as_str(), o["sillSides"].as_str()), (Some("square"), Some("right")));
        assert_eq!(o["grille"]["part"], json!("whole"));
        let r = s.execute("window", &json!({"wall": "w0", "offset": 8.0, "grille": null})).unwrap();
        assert!(r["openings"][0]["grille"].is_null());
    }

    #[test]
    fn door_accepts_the_fixed_style() {
        let mut s = session_with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.6, "style": "fixed"})).unwrap();
        assert_eq!(s.doc().unwrap().arch.openings[0].style, "fixed");
    }

    #[test]
    fn door_refuses_a_top() {
        for (cmd, top) in [("door", "round"), ("door", "segment"), ("garagedoor", "roof"), ("door", "gothic")] {
            let mut s = session_with_wall();
            assert!(s.execute(cmd, &json!({"wall": "w0", "offset": 3.0, "topShape": top})).is_err(), "{cmd} {top}");
            assert!(s.doc().unwrap().arch.openings.is_empty());
        }
        // Not even a square one: a door takes no `top`.
        let mut s = session_with_wall();
        let e = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "top": "square"})).unwrap_err().to_string();
        assert!(e.contains("`top` is not a parameter"), "{e}");
    }

    /// One reader serves the four openings; each command still takes only its own names.
    #[test]
    fn an_opening_refuses_the_names_of_the_other_openings() {
        for (cmd, p) in [
            ("window", json!({"swing": "in"})),
            ("window", json!({"hinge": "left"})),
            ("window", json!({"hardware": null})),
            ("casedopening", json!({"hinge": "left"})),
            ("garagedoor", json!({"topRise": 0.2})),
        ] {
            let mut s = session_with_wall();
            let name = p.as_object().unwrap().keys().next().unwrap().clone();
            let mut params = json!({"wall": "w0", "offset": 3.0});
            params[&name] = p[&name].clone();
            let e = s.execute(cmd, &params).unwrap_err().to_string();
            assert!(e.contains(&format!("`{name}` is not a parameter")), "{cmd}: {e}");
            assert!(s.doc().unwrap().arch.openings.is_empty(), "{cmd} {name}");
        }
    }

    #[test]
    fn window_refuses_grille_counts_0_and_13_and_a_string() {
        for g in [
            json!({"across": 0, "down": 1}),
            json!({"across": 13, "down": 1}),
            json!({"across": 1, "down": 0}),
            json!({"across": 1}),
            json!({"across": 1.5, "down": 1}),
            json!({"across": 2, "down": 2, "part": "bottom"}),
            json!({"across": 2, "down": 2, "bars": 1}),
            json!("2x2"),
            json!(3),
        ] {
            let mut s = session_with_wall();
            assert!(s.execute("window", &json!({"wall": "w0", "offset": 3.0, "grille": g})).is_err(), "{g}");
            assert!(s.doc().unwrap().arch.openings.is_empty());
        }
    }

    #[test]
    fn window_refuses_unknown_top_and_sides() {
        for extra in [
            json!({"topShape": "gothic"}),
            json!({"topShape": 1}),
            json!({"sillSides": "up"}),
            json!({"casingSides": true}),
            json!({"topRise": 0}),
            json!({"topRise": "1"}),
            json!({"roofOffset": 1.5}),
            json!({"roofOffset": -0.1}),
        ] {
            let mut s = session_with_wall();
            let mut p = json!({"wall": "w0", "offset": 3.0});
            if let (Some(a), Some(b)) = (p.as_object_mut(), extra.as_object()) {
                for (k, v) in b {
                    a.insert(k.clone(), v.clone());
                }
            }
            assert!(s.execute("window", &p).is_err(), "{extra}");
            assert!(s.doc().unwrap().arch.openings.is_empty());
        }
    }

    #[test]
    fn roof_top_without_a_roof_reaches_validate() {
        // No roof: validate gets None and refuses; nothing is placed.
        let mut s = session_with_wall();
        let r = s.execute("window", &json!({"wall": "w0", "offset": 3.0, "topShape": "roof"}));
        assert!(r.is_err_and(|e| e.to_string().contains("needs a gable wall under a roof")));
        assert!(s.doc().unwrap().arch.openings.is_empty());
    }

    #[test]
    fn top_roof_skips_the_level_head_check() {
        let mut s = session_with_split_levels();
        // A square-top window this tall is refused on Main by the level head check.
        assert!(s.execute("window", &json!({"wall": "w0", "offset": 3.0, "level": "Main", "height": 3.0, "sill": 0.0})).is_err());
        // A roof top skips that check (its height is derived): without a roof it is refused by the
        // roof rule instead.
        let r = s.execute("window", &json!({"wall": "w0", "offset": 3.0, "level": "Main", "height": 1.2, "sill": 0.9, "topShape": "roof"}));
        assert!(r.is_err_and(|e| e.to_string().contains("needs a gable wall under a roof")));
    }

    #[test]
    fn validate_top_reports_a_missing_host() {
        let arch = ArchModel::default();
        let mut o = Opening::new(ArchId(7), 1.0, 0.9, 1.2, OpeningKind::Window);
        assert!(validate_top(&arch, &mut o).is_err());
        let mut s = session_with_wall();
        let d = s.doc_mut().unwrap();
        let mut o = Opening::new(ArchId(0), 1.0, 0.9, 1.2, OpeningKind::Window);
        assert!(validate_top(&d.arch, &mut o).is_ok());
    }

    #[test]
    fn a_door_on_a_level_with_sill_below_wall_bottom_is_refused() {
        let mut s = session_with_split_levels();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "level": "Lower", "sill": -1.0}));
        let err = r.expect_err("door with sill -1.0 on Lower level should be below wall bottom");
        assert!(!err.to_string().is_empty(), "expected an error, got empty");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "no opening should be added");
    }

    /// When both offset and point are provided, offset takes precedence.
    #[test]
    fn door_uses_offset_when_both_offset_and_point_given() {
        let mut s = session_with_wall();
        // offset 3.0, point projects to 5.0 - offset should win
        let r = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "at": [5.0, 0.0], "width": 0.9, "height": 2.1})).expect("door with both");
        let one = &r["openings"].as_array().expect("openings")[0];
        assert_eq!(one["offset"], json!(3.0), "offset should take precedence");
    }

    /// A point past the wall end is rejected (the projected offset is too far along the wall).
    #[test]
    fn door_rejects_point_past_wall_end() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "at": [15.0, 0.0], "width": 0.9, "height": 2.1}));
        let err = r.expect_err("point past wall end should be rejected");
        assert!(!err.to_string().is_empty(), "expected an error, got empty");
    }

    /// An unknown level is rejected.
    #[test]
    fn door_rejects_unknown_level() {
        let mut s = session_with_wall();
        let r = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "level": "Level 99"}));
        let err = r.expect_err("unknown level should be rejected");
        assert!(err.to_string().contains("unknown level"), "expected unknown level error, got: {err}");
    }

    /// The phase-1 10 x 8 house (walls 2.4 m high) under a 6/12 gable roof with gables on w1 and w3.
    /// `level` puts the walls on that level; the roof goes on the highest level.
    fn gable_house(level: Option<&str>) -> Session {
        let mut s = Session::new();
        let mut p =
            json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2, "height": 2.4, "exterior": true});
        if let Some(l) = level {
            s.execute("level", &json!({"above": "Level 1"})).expect("a second level");
            p["level"] = json!(l);
        }
        s.execute("wall", &p).expect("the ring");
        let id = |n: u32| format!("w{n}");
        let gables = json!([{"wall": id(1), "roof": "gable"}, {"wall": id(3), "roof": "gable"}]);
        s.execute("roofauto", &json!({"pitch": 6, "walls": gables})).expect("a gable roof");
        s
    }

    fn roof_window(s: &mut Session, offset: f64, extra: Value) -> Result<Value, EngineError> {
        let mut p = json!({"wall": "w3", "offset": offset, "width": 1.0, "sill": 1.2, "topShape": "roof"});
        if let (Some(m), Some(e)) = (p.as_object_mut(), extra.as_object()) {
            m.extend(e.clone());
        }
        s.execute("window", &p)
    }

    fn height_of(s: &Session, id: u32) -> f64 {
        s.doc().expect("doc").arch.opening(ArchId(id)).map_or(f64::NAN, |o| o.height)
    }

    #[test]
    fn roof_top_window_moves_and_rederives_its_height() {
        let mut s = gable_house(None);
        roof_window(&mut s, 6.5, json!({})).expect("a roof window");
        assert!((height_of(&s, 0) - 1.73).abs() < 1e-6, "{}", height_of(&s, 0));
        // y = 3: the underside is 2.4 + 0.5 * 3.1 = 3.95, the rough top 3.80, the height 3.80 - 0.12 - 1.2.
        s.execute("arch.opening.move", &json!({"id": "o0", "offset": 5.0})).expect("moved");
        let d = s.doc().expect("doc");
        let o = d.arch.opening(ArchId(0)).expect("o0");
        assert!((o.offset - 5.0).abs() < 1e-9);
        assert!((o.height - 2.48).abs() < 1e-6, "{}", o.height);
        assert!((o.rough_height - 2.6).abs() < 1e-6);
        // A move that would leave the roof's span is refused and changes nothing.
        let r = s.execute("arch.opening.move", &json!({"id": "o0", "offset": 7.95}));
        assert!(r.is_err());
        assert!((height_of(&s, 0) - 2.48).abs() < 1e-6);
    }

    #[test]
    fn a_square_window_moves_as_before() {
        let mut s = gable_house(None);
        s.execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 1.2, "sill": 0.9})).expect("window");
        s.execute("arch.opening.move", &json!({"id": "o0", "offset": 6.0})).expect("moved");
        let d = s.doc().expect("doc");
        let o = d.arch.opening(ArchId(0)).expect("o0");
        assert!((o.offset - 6.0).abs() < 1e-9 && (o.height - 1.2).abs() < 1e-12);
        // Too high for the wall: still refused, as before.
        assert!(s.execute("window", &json!({"wall": "w0", "offset": 1.5, "width": 0.9, "height": 2.0, "sill": 0.9})).is_err());
    }

    #[test]
    fn fit_slide_rederives_a_roof_top() {
        let mut s = gable_house(None);
        // At offset 7.4 the rough span ends past the wall's last 0.15 m: `fit` slides it to 7.29 (y 0.71).
        let r = roof_window(&mut s, 7.4, json!({"fit": true})).expect("slid into place");
        let _ = r;
        let placed = s.doc().expect("doc").arch.opening(ArchId(0)).map_or(f64::NAN, |o| o.offset);
        assert!((placed - 7.4).abs() > 1e-3, "slid: {placed}");
        // Underside 2.4 + 0.5 * (0.71 + 0.1) = 2.805; the height is 2.805 - 0.15 - 0.12 - 1.2.
        let want = 2.4 + 0.5 * (8.0 - placed + 0.1) - 0.15 - 0.12 - 1.2;
        assert!((height_of(&s, 0) - want).abs() < 1e-6, "{} vs {}", height_of(&s, 0), want);
    }

    #[test]
    fn roof_top_on_an_upper_level_gable_measures_from_the_wall_bottom() {
        let mut s = gable_house(Some("Level 2"));
        let r = roof_window(&mut s, 6.5, json!({"level": "Level 2"}));
        let d = s.doc().expect("doc");
        assert!(r.is_ok(), "{:?}", r.as_ref().err());
        let o = d.arch.opening(ArchId(0)).expect("o0");
        // The same numbers as the ground-floor gable, measured from the wall's bottom.
        assert!((o.sill - 1.2).abs() < 1e-9, "sill {}", o.sill);
        assert!((o.height - 1.73).abs() < 1e-6, "height {}", o.height);
    }

    #[test]
    fn stretch_keeps_a_roof_top_window() {
        let mut s = gable_house(None);
        roof_window(&mut s, 6.5, json!({})).expect("a roof window");
        // The window's head (sill + height = 2.93) is above the wall's nominal 2.4 m.
        s.execute("arch.wall.stretch", &json!({"id": "w3", "end": "start", "to": [0.0, 9.0]})).expect("stretch keeps the roof window");
        let d = s.doc().expect("doc");
        let o = d.arch.opening(ArchId(0)).expect("o0");
        assert!((o.offset - 7.5).abs() < 1e-6, "world position kept: {}", o.offset);
    }

    #[test]
    fn window_grille_at_boundary_counts() {
        let mut s = session_with_wall();
        // across=12, down=12 (max) are accepted.
        let r = s.execute("window", &json!({"wall": "w0", "offset": 2.0, "grille": {"across": 12, "down": 12}})).unwrap();
        assert_eq!(r["openings"][0]["grille"]["across"], json!(12));
        assert_eq!(r["openings"][0]["grille"]["down"], json!(12));
        // across=1, down=1 (min) are accepted.
        let r = s.execute("window", &json!({"wall": "w0", "offset": 4.0, "grille": {"across": 1, "down": 1}})).unwrap();
        assert_eq!(r["openings"][0]["grille"]["across"], json!(1));
        assert_eq!(r["openings"][0]["grille"]["down"], json!(1));
    }

    #[test]
    fn window_roof_offset_at_boundaries() {
        let mut s = session_with_wall();
        // roofOffset exactly at 0 and 1 are accepted.
        s.execute("window", &json!({"wall": "w0", "offset": 2.0, "roofOffset": 0.0})).unwrap();
        s.execute("window", &json!({"wall": "w0", "offset": 4.0, "roofOffset": 1.0})).unwrap();
        // Just outside the boundaries are refused.
        assert!(s.execute("window", &json!({"wall": "w0", "offset": 6.0, "roofOffset": -0.001})).is_err());
        assert!(s.execute("window", &json!({"wall": "w0", "offset": 6.0, "roofOffset": 1.001})).is_err());
    }

    /// A bay's depth and side angle are checked against the window's projection type, never against
    /// the style's words: a 1.2 m deep bay with a 30° side angle cannot leave its centre panel on a
    /// 1.0 m opening, so the command refuses naming `projectionDepth` and places nothing.
    #[test]
    fn bay_depth_refusal_reads_the_projection_type() {
        let mut s = session_with_wall();
        let r =
            s.execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 1.0, "projection": "bay", "projectionDepth": 1.2, "sideAngle": 30.0}));
        let err = r.expect_err("a 1.2 m deep bay on a 1.0 m opening must be refused");
        assert!(err.to_string().contains("projectionDepth"), "expected projectionDepth in the refusal, got: {err}");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "a refused bay must add no opening");
    }

    /// The bay's own numbers are refused, never clamped, whatever their shape: a wrong type, a value
    /// out of range or a huge one is a bad-params error naming the param, and nothing is placed.
    #[test]
    fn bay_numbers_are_refused_by_range_and_type_not_clamped() {
        let mut s = session_with_wall();
        let rev = s.doc().expect("doc").arch_revision;
        let bad: Vec<Value> = vec![
            json!({"projectionDepth": 0.0}),
            json!({"projectionDepth": 0.29}),
            json!({"projectionDepth": 1.21}),
            json!({"projectionDepth": -1.2}),
            json!({"projectionDepth": 1e6}),
            json!({"projectionDepth": "deep"}),
            json!({"projectionDepth": true}),
            json!({"projectionDepth": [1.2]}),
            json!({"projectionDepth": {"metres": 1.2}}),
            json!({"sideAngle": 0.0}),
            json!({"sideAngle": 29.9}),
            json!({"sideAngle": 61.0}),
            json!({"sideAngle": 1e6}),
            json!({"sideAngle": "corner"}),
        ];
        for extra in bad {
            let mut p = json!({"wall": "w0", "offset": 3.0, "width": 1.0, "projection": "bay"});
            if let (Some(base), Some(add)) = (p.as_object_mut(), extra.as_object()) {
                for (k, v) in add {
                    base.insert(k.clone(), v.clone());
                }
            }
            let key = if extra.get("projectionDepth").is_some() { "projectionDepth" } else { "sideAngle" };
            let e = s.execute("window", &p).expect_err(&format!("{extra}"));
            assert!(matches!(e, EngineError::BadParams { .. }), "{extra}: {e:?}");
            assert!(e.to_string().contains(key), "{extra}: expected {key} in the refusal, got {e}");
            assert!(s.doc().expect("doc").arch.openings.is_empty(), "{extra}: nothing may be placed");
            assert_eq!(s.doc().expect("doc").arch_revision, rev, "{extra}: a refusal bumps nothing");
        }
    }

    /// Only a word the projection table knows can turn the window into a bay: an unknown one is
    /// refused with the list of names and adds no opening.
    #[test]
    fn an_unknown_projection_word_is_refused_with_the_names() {
        let mut s = session_with_wall();
        let e = s.execute("window", &json!({"wall": "w0", "offset": 3.0, "projection": "bay-window"})).expect_err("unknown projection");
        let msg = e.to_string();
        assert!(msg.contains("projection"), "names the param: {msg}");
        assert!(msg.contains("not `bay-window`"), "quotes the word: {msg}");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "an unknown projection adds no opening");
    }

    /// `null` for either number is the same as leaving it out: no check runs, the bay is placed and
    /// its stored type keeps the Bay projection.
    #[test]
    fn null_bay_numbers_are_left_out_of_the_check() {
        let mut s = session_with_wall();
        let r = s
            .execute("window", &json!({"wall": "w0", "offset": 3.0, "projection": "bay", "projectionDepth": null, "sideAngle": null}))
            .expect("a bay with null numbers");
        assert_eq!(r["openings"].as_array().map_or(0, Vec::len), 1);
        let o = s.doc().expect("doc").arch.opening(ArchId(0)).expect("o0");
        assert!(matches!(o.opening_type(), OpeningType::Window(w) if w.projection == Projection::Bay), "the type is stored");
    }

    /// The refusal is a bad-params error that leaves the drawing exactly as it was, and `fit` does not
    /// rescue it: decision 12 — refuse, never clamp.
    #[test]
    fn a_bay_refusal_is_a_bad_params_error_and_leaves_the_drawing_alone() {
        let mut s = session_with_wall();
        let rev = s.doc().expect("doc").arch_revision;
        let e = s
            .execute(
                "window",
                &json!({"wall": "w0", "offset": 3.0, "width": 1.0, "fit": true, "projection": "bay", "projectionDepth": 1.2, "sideAngle": 30.0}),
            )
            .expect_err("the undersized bay must be refused");
        assert!(matches!(e, EngineError::BadParams { .. }), "{e:?}");
        assert!(e.to_string().contains("projectionDepth"), "names projectionDepth: {e}");
        let d = s.doc().expect("doc");
        assert!(d.arch.openings.is_empty(), "a refused bay must add no opening");
        assert_eq!(d.arch_revision, rev, "a refusal bumps nothing");
    }

    /// The check reads the type and the width, never where on the wall the opening sits: the same
    /// refusal comes at either end of the wall, and nothing is placed at either.
    #[test]
    fn the_bay_refusal_is_the_same_at_either_end_of_the_wall() {
        let mut s = session_with_wall();
        for offset in [0.6, 9.4] {
            let e = s
                .execute(
                    "window",
                    &json!({"wall": "w0", "offset": offset, "width": 1.0, "projection": "bay", "projectionDepth": 1.2, "sideAngle": 30.0}),
                )
                .expect_err("refused at either end");
            assert!(e.to_string().contains("projectionDepth"), "offset {offset}: {e}");
            assert!(s.doc().expect("doc").arch.openings.is_empty(), "offset {offset}: nothing may be placed");
        }
    }

    /// Only a window whose resolved type is a Bay is checked: the same two numbers on a slider (the
    /// default window) are stored on its type and place the opening.
    #[test]
    fn bay_numbers_on_a_slider_window_are_stored_not_checked() {
        let mut s = session_with_wall();
        let r = s
            .execute("window", &json!({"wall": "w0", "offset": 3.0, "projectionDepth": 1.2, "sideAngle": 30.0}))
            .expect("a slider takes the two numbers");
        assert_eq!(r["openings"].as_array().map_or(0, Vec::len), 1);
        let o = s.doc().expect("doc").arch.opening(ArchId(0)).expect("o0");
        assert!(
            matches!(o.opening_type(), OpeningType::Window(w) if w.projection != Projection::Bay && (w.projection_depth - 1.2).abs() < 1e-12 && (w.side_angle - 30.0).abs() < 1e-12),
            "the type keeps what was asked, and no bay check ran"
        );
    }

    /// The check follows the projection type, not the style's words: a casement given a Bay
    /// projection is checked and refused, while the same style with the same numbers and no
    /// projection places on the same wall.
    #[test]
    fn the_bay_check_follows_the_projection_type_not_the_style_name() {
        let mut s = session_with_wall();
        s.execute("window", &json!({"wall": "w0", "offset": 3.0, "style": "casement", "projectionDepth": 1.2, "sideAngle": 30.0}))
            .expect("a casement window places with the two numbers");
        let r = s.execute(
            "window",
            &json!({"wall": "w0", "offset": 6.0, "width": 1.0, "style": "casement", "projection": "bay", "projectionDepth": 1.2, "sideAngle": 30.0}),
        );
        assert!(r.is_err(), "a casement turned into a bay is checked like any other bay");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.openings.len(), 1, "only the placed casement is stored");
        let o = d.arch.opening(ArchId(0)).expect("o0");
        assert!((o.offset - 3.0).abs() < 1e-9, "the stored casement keeps its place");
    }

    /// The projection rule runs before the placement rules: on a short wall a 0.3 m bay cannot leave
    /// its centre panel, so the refusal names `projectionDepth`, while the same opening as a plain
    /// window places on the same wall.
    #[test]
    fn the_projection_rule_answers_before_the_placement_rules() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [2.0, 0.0]], "thickness": 0.2})).expect("a short wall");
        let plain = s.execute("window", &json!({"wall": "w0", "offset": 1.0, "width": 0.3}));
        assert!(plain.is_ok(), "the wall and the width are fine on their own: {:?}", plain.err());
        let e = s
            .execute("window", &json!({"wall": "w0", "offset": 1.0, "width": 0.3, "projection": "bay", "projectionDepth": 1.2, "sideAngle": 30.0}))
            .expect_err("a 0.3 m bay cannot leave its centre panel");
        assert!(e.to_string().contains("projectionDepth"), "the projection rule answers first: {e}");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.openings.len(), 1, "only the plain window is stored");
        assert!((d.arch.openings[0].offset - 1.0).abs() < 1e-9);
    }

    /// A refusal disturbs nothing already on the wall: the window placed first keeps its place and its
    /// own type, the refused call bumps no revision, and the same window places after the refusal.
    #[test]
    fn a_refused_bay_leaves_the_openings_already_on_the_wall_alone() {
        let mut s = session_with_wall();
        let rev = s.doc().expect("doc").arch_revision;
        let e = s
            .execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 1.0, "projection": "bay", "projectionDepth": 1.2, "sideAngle": 30.0}))
            .expect_err("the undersized bay is refused");
        assert!(matches!(e, EngineError::BadParams { .. }), "{e:?}");
        assert!(e.to_string().contains("projectionDepth"), "names the param: {e}");
        assert_eq!(s.doc().expect("doc").arch_revision, rev, "a refusal bumps nothing");
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "the refusal stores no opening");
        s.execute("window", &json!({"wall": "w0", "offset": 6.0, "width": 1.2})).expect("a plain window places after a refusal");
        let d = s.doc().expect("doc");
        assert_eq!(d.arch.openings.len(), 1);
        assert!((d.arch.openings[0].offset - 6.0).abs() < 1e-9, "offset {}", d.arch.openings[0].offset);
        assert!(!matches!(d.arch.openings[0].opening_type(), OpeningType::Window(w) if w.projection == Projection::Bay));
    }

    /// The refusal is not remembered: one undo removes the window that placed and leaves nothing of
    /// the refused bay behind, at the same revision the drawing had before either call.
    #[test]
    fn a_refused_bay_leaves_nothing_for_undo_to_remove() {
        let mut s = session_with_wall();
        let rev = s.doc().expect("doc").arch_revision;
        assert!(
            s.execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 1.0, "projection": "bay", "projectionDepth": 1.2, "sideAngle": 30.0}))
                .is_err(),
            "the undersized bay is refused"
        );
        assert_eq!(s.doc().expect("doc").arch_revision, rev);
        s.execute("window", &json!({"wall": "w0", "offset": 6.0, "width": 1.2})).expect("a plain window");
        // The undo name is the command's own title, exactly as the hardware round trip pins for `opening.edit`.
        assert_eq!(s.undo().expect("undo"), Some("Window".to_string()), "only the placed window is undone");
        let d = s.doc().expect("doc");
        assert!(d.arch.openings.is_empty(), "the refusal left no opening for undo");
        assert_eq!(d.arch_revision, rev, "undo returns the drawing to the revision it had");
    }

    /// `projection` is read as a name, never as another value: a number, a boolean, an array, an
    /// object or an empty word is refused naming the param, and nothing is placed.
    #[test]
    fn a_projection_given_in_the_wrong_type_is_refused_as_a_name() {
        let mut s = session_with_wall();
        let rev = s.doc().expect("doc").arch_revision;
        for bad in [json!(1), json!(true), json!([]), json!({}), json!("")] {
            let e = s
                .execute(
                    "window",
                    &json!({"wall": "w0", "offset": 3.0, "width": 1.0, "projection": bad.clone(), "projectionDepth": 1.2, "sideAngle": 30.0}),
                )
                .expect_err(&format!("{bad}"));
            assert!(matches!(e, EngineError::BadParams { .. }), "{bad}: {e:?}");
            assert!(e.to_string().contains("projection"), "{bad}: names the param, got {e}");
            assert!(s.doc().expect("doc").arch.openings.is_empty(), "{bad}: nothing may be placed");
        }
        assert_eq!(s.doc().expect("doc").arch_revision, rev, "a refused projection bumps nothing");
    }

    /// A refusal changes nothing at all: it stores no opening and leaves the layer list exactly as it
    /// was (`A-GLAZ` is already in a fresh drawing's list, so its presence proves nothing).
    #[test]
    fn a_refused_bay_creates_no_glazing_layer() {
        let mut s = session_with_wall();
        let layers_before: Vec<String> = s.doc().expect("doc").layers.iter().map(|l| l.name.clone()).collect();
        let e = s
            .execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 1.0, "projection": "bay", "projectionDepth": 1.2, "sideAngle": 30.0}))
            .expect_err("the undersized bay is refused");
        assert!(e.to_string().contains("projectionDepth"), "{e}");
        let d = s.doc().expect("doc");
        assert!(d.arch.openings.is_empty());
        let layers_after: Vec<String> = d.layers.iter().map(|l| l.name.clone()).collect();
        assert_eq!(layers_before, layers_after, "a refusal must change no layer");
        s.execute("window", &json!({"wall": "w0", "offset": 6.0, "width": 1.2})).expect("a plain window");
        assert!(s.doc().expect("doc").layers.iter().any(|l| l.name == "A-GLAZ"), "a placed window has the glazing layer");
    }

    /// The id parser both the opening command and `arch.opening.move` read their ids with: each space
    /// takes its own prefixes and a bare number, trims the string, and refuses an empty or
    /// unparseable id rather than guessing one.
    #[test]
    fn parse_arch_id_takes_the_spaces_own_prefixes() {
        for (id, want) in [("o0", "o0"), ("O7", "o7"), ("w3", "o3"), ("W11", "o11"), ("12", "o12"), (" o5 ", "o5")] {
            assert_eq!(parse_arch_id(id, "opening").map(|i| opening_label(i)), Ok(want.to_string()), "`{id}` in the opening space");
        }
        for (id, want) in [("w0", "w0"), ("W9", "w9"), ("4", "w4"), (" 6 ", "w6")] {
            assert_eq!(parse_arch_id(id, "wall").map(|i| wall_label(i)), Ok(want.to_string()), "`{id}` in the wall space");
        }
        // The spaces are not interchangeable: the wall space takes no `o` prefix.
        assert!(parse_arch_id("o0", "wall").is_err(), "the wall space takes no `o` prefix");
        for bad in ["", "   ", "w", "o", "abc", "w0x", "o1.5"] {
            assert!(parse_arch_id(bad, "opening").is_err(), "`{bad}` in the opening space");
            assert!(parse_arch_id(bad, "wall").is_err(), "`{bad}` in the wall space");
        }
    }

    /// `label` is free text that changes nothing the command decides: it is stored as typed, an
    /// omitted `label` and a `null` one both leave the opening unlabelled, and a value that is not a
    /// string of at most 200 characters is refused naming the param (decision 12 — never clamped).
    #[test]
    fn label_is_free_text_with_its_own_limit() {
        let mut s = session_with_wall();
        s.execute("window", &json!({"wall": "w0", "offset": 2.0, "label": "Kitchen window"})).expect("a labelled window");
        s.execute("window", &json!({"wall": "w0", "offset": 4.0, "label": null})).expect("a null label");
        s.execute("window", &json!({"wall": "w0", "offset": 6.0})).expect("a window with no label");
        let long = "x".repeat(200);
        s.execute("window", &json!({"wall": "w0", "offset": 8.0, "label": long.clone()})).expect("200 characters");
        let d = s.doc().expect("doc");
        assert_eq!(
            d.arch.openings.iter().map(|o| o.label.as_deref()).collect::<Vec<_>>(),
            vec![Some("Kitchen window"), None, None, Some(long.as_str())],
            "the label is stored as typed and nothing else changes it"
        );
        for bad in [json!(5), json!(true), json!([]), json!({}), json!("x".repeat(201))] {
            let e = s.execute("window", &json!({"wall": "w0", "offset": 1.0, "label": bad.clone()})).unwrap_err();
            assert!(format!("{e:?}").contains("label"), "{bad}: {e:?}");
        }
        assert_eq!(s.doc().expect("doc").arch.openings.len(), 4, "a refused label places nothing");
    }

    /// `styleNumber` is a digit of the mark, read as a number in its own range and never as a word:
    /// the stored type keeps it, an out-of-range number and a wrong type are refused naming the
    /// param, and nothing is placed.
    #[test]
    fn style_number_is_a_number_in_its_own_range() {
        let mut s = session_with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0, "width": 0.9, "styleNumber": 12})).expect("door style 12");
        s.execute("window", &json!({"wall": "w0", "offset": 5.0, "styleNumber": 1})).expect("window style 1");
        let d = s.doc().expect("doc");
        assert!(
            matches!(d.arch.openings[0].opening_type(), OpeningType::Door(dt) if dt.style_no == 12),
            "the door keeps the style number it was given"
        );
        assert!(
            matches!(d.arch.openings[1].opening_type(), OpeningType::Window(wt) if wt.style_no == 1),
            "the window keeps the style number it was given"
        );
        for cmd in ["door", "window"] {
            for bad in [json!(0), json!(100), json!("12"), json!(1.5), json!(true)] {
                let e = s.execute(cmd, &json!({"wall": "w0", "offset": 8.0, "styleNumber": bad.clone()})).unwrap_err();
                assert!(format!("{e:?}").contains("styleNumber"), "{cmd} {bad}: {e:?}");
            }
        }
        assert_eq!(s.doc().expect("doc").arch.openings.len(), 2, "a refused styleNumber places nothing");
    }

    /// The bay rule reads the width the call gave it, not the wall: the same depth and side angle on
    /// the same wall is refused on a narrow opening and places on a wide one, and every refusal names
    /// `projectionDepth` (decision 12 — the rule answers by the type's numbers, never by a word).
    #[test]
    fn the_bay_rule_reads_the_width_the_call_gave_it() {
        let mut refused: Vec<f64> = Vec::new();
        let mut placed: Vec<f64> = Vec::new();
        for width in [0.8, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0] {
            let mut s = session_with_wall();
            match s.execute(
                "window",
                &json!({"wall": "w0", "offset": 5.0, "width": width, "projection": "bay", "projectionDepth": 1.2, "sideAngle": 30.0}),
            ) {
                Ok(_) => placed.push(width),
                Err(e) => {
                    assert!(e.to_string().contains("projectionDepth"), "width {width}: {e}");
                    refused.push(width);
                }
            }
        }
        assert!(!refused.is_empty() && !placed.is_empty(), "refused {refused:?}, placed {placed:?}");
        assert!(
            refused.iter().copied().fold(f64::NEG_INFINITY, f64::max) < placed.iter().copied().fold(f64::INFINITY, f64::min),
            "the refusal is by width alone: refused {refused:?}, placed {placed:?}"
        );
    }

    /// The projection rule answers by the width alone and never by a word (decision 12): once a width
    /// leaves its centre panel, every wider opening does too, so the widths that place form one
    /// suffix of the list and the refusals all name `projectionDepth`.
    #[test]
    fn the_projection_rule_is_monotone_in_width() {
        let widths = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        let mut placed: Vec<(f64, bool)> = Vec::new();
        for width in widths {
            let mut s = session_with_wall();
            let r = s.execute(
                "window",
                &json!({"wall": "w0", "offset": 5.0, "width": width, "projection": "bay", "projectionDepth": 1.2, "sideAngle": 30.0}),
            );
            match r {
                Ok(_) => placed.push((width, true)),
                Err(e) => {
                    assert!(e.to_string().contains("projectionDepth"), "width {width}: {e}");
                    assert!(s.doc().expect("doc").arch.openings.is_empty(), "width {width}: a refusal stores no opening");
                    placed.push((width, false));
                }
            }
        }
        let first_placed = placed.iter().find(|(_, ok)| *ok).map(|(w, _)| *w);
        for (width, ok) in &placed {
            if let Some(first) = first_placed {
                assert_eq!(*ok, *width >= first, "width {width} must place once {first} does");
            }
        }
    }

    /// A bay wide enough to leave its centre panel places, and the depth and side angle it was given
    /// are stored on its own type; one undo removes it.
    #[test]
    fn a_wide_bay_places_and_keeps_its_numbers_on_its_type() {
        let mut s = session_with_wall();
        let r =
            s.execute("window", &json!({"wall": "w0", "offset": 5.0, "width": 2.0, "projection": "bay", "projectionDepth": 1.2, "sideAngle": 60.0}));
        assert!(r.is_ok(), "a 60 degree bay leaves its centre panel: {:?}", r.err());
        let d = s.doc().expect("doc");
        let o = d.arch.opening(ArchId(0)).expect("o0");
        assert!(
            matches!(
                o.opening_type(),
                OpeningType::Window(w) if w.projection == Projection::Bay && (w.projection_depth - 1.2).abs() < 1e-12 && (w.side_angle - 60.0).abs() < 1e-12
            ),
            "the type keeps the numbers it was given: {:?}",
            o.opening_type()
        );
        assert_eq!(s.undo().expect("undo"), Some("Window".to_string()));
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "one undo removes the bay");
    }

    /// A refusal by the projection rule disturbs nothing: the openings already on the wall keep their
    /// places, no revision is bumped, and every width the rule refuses leaves the drawing as it was.
    #[test]
    fn an_undersized_bay_leaves_the_wall_and_the_revision_untouched() {
        let mut s = session_with_wall();
        s.execute("window", &json!({"wall": "w0", "offset": 2.0, "width": 1.2})).expect("a plain window first");
        let rev = s.doc().expect("doc").arch_revision;
        let before = s.doc().expect("doc").arch.openings.clone();
        for width in [0.8, 1.0, 1.5, 2.0, 3.0, 4.0] {
            let e = s
                .execute(
                    "window",
                    &json!({"wall": "w0", "offset": 6.0, "width": width, "projection": "bay", "projectionDepth": 1.2, "sideAngle": 30.0}),
                )
                .expect_err(&format!("width {width}"));
            assert!(matches!(e, EngineError::BadParams { .. }), "width {width}: {e:?}");
            assert!(e.to_string().contains("projectionDepth"), "width {width}: {e}");
            assert_eq!(s.doc().expect("doc").arch_revision, rev, "width {width}: a refusal bumps nothing");
            assert_eq!(s.doc().expect("doc").arch.openings, before, "width {width}: a refusal changes nothing");
        }
    }

    #[test]
    fn door_fixed_style_with_hinge_and_swing() {
        let mut s = session_with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.6, "style": "fixed", "hinge": "right", "swing": "out"})).unwrap();
        let d = s.doc().unwrap();
        let o = &d.arch.openings[0];
        assert_eq!(o.style, "fixed");
        assert_eq!(o.hinge, Hinge::Right);
        assert_eq!(o.swing, Swing::Out);
    }

    /// A mark far longer than the codec holds is kept by the machine exactly as it was typed, places
    /// nothing (the command refuses it) and leaves the tool running: decision 12, refuse and never
    /// clamp, and the refusal reaches the session rather than ending the tool.
    #[test]
    fn a_huge_mark_places_nothing_and_keeps_the_tool_running() {
        let mut s = session_with_wall();
        let mark = format!("D0{}", "9".repeat(1000));
        s.start("door").expect("start");
        s.input(Input::Pick(vec![cadcraft_doc::arch_handle(ArchId(0))])).expect("pick");
        s.input(Input::Text("Mark".into())).expect("mark keyword");
        s.input(Input::Text(mark)).expect("the huge mark");
        // The offset finishes the machine, which hands the mark to `door`; that refuses it.
        let _ = s.input(Input::Text("3.0".into()));
        assert!(s.doc().expect("doc").arch.openings.is_empty(), "a refused mark places nothing");
        assert!(s.current_prompt().is_some(), "the refusal leaves the tool running");
    }

    /// A mark with nothing in it is not a mark at all: the machine keeps no mark, and the tool places
    /// the plain opening of its kind.
    #[test]
    fn a_whitespace_mark_is_kept_as_no_mark_and_the_plain_opening_places() {
        let mut s = session_with_wall();
        s.start("door").expect("start");
        s.input(Input::Pick(vec![cadcraft_doc::arch_handle(ArchId(0))])).expect("pick");
        s.input(Input::Text("Mark".into())).expect("mark keyword");
        s.input(Input::Text("   ".into())).expect("a whitespace mark");
        s.input(Input::Text("3.0".into())).expect("offset");
        assert_eq!(s.doc().expect("doc").arch.openings.len(), 1, "the plain door places");
        assert_eq!(s.doc().expect("doc").arch.openings[0].style, "hinged", "and nothing of the type was asked for");
    }

    /// The path the interface reaches: `set_mark` keeps what was typed, and a mark with nothing in it
    /// is no mark, so the machine sends none.
    #[test]
    fn set_mark_keeps_what_was_typed_and_clears_on_nothing() {
        let mut m = OpeningM::new(OpeningKind::Door);
        assert_eq!(m.mark(), None, "a fresh machine carries no mark");
        m.set_mark(Some("D112101".into()));
        assert_eq!(m.mark(), Some("D112101"), "the mark is kept as it was typed, never decoded here");
        m.set_mark(Some("  ".into()));
        assert_eq!(m.mark(), None, "a mark with nothing in it is no mark");
        m.set_mark(None);
        assert_eq!(m.mark(), None);
        m.set_mark(Some("W20201".into()));
        assert_eq!(m.mark(), Some("W20201"), "a window mark is kept by the same machine");
    }

    /// An offset that is not a number — `nan`, `inf`, a word — is no answer: the tool keeps running,
    /// nothing is placed and no value is clamped into a number.
    #[test]
    fn an_offset_that_is_no_number_keeps_the_tool_running_and_places_nothing() {
        for text in ["nan", "inf", "-inf", "three"] {
            let mut s = session_with_wall();
            s.start("window").expect("start");
            s.input(Input::Pick(vec![cadcraft_doc::arch_handle(ArchId(0))])).expect("pick");
            let _ = s.input(Input::Text(text.into()));
            assert!(s.doc().expect("doc").arch.openings.is_empty(), "`{text}` places nothing");
            assert!(s.current_prompt().is_some(), "`{text}` leaves the tool running");
        }
    }
}

#[cfg(test)]
mod hardware_tests {
    use cadcraft_doc::arch::{DoorFunction, DoorHandle};
    use serde_json::{Value, json};

    use crate::Session;

    fn with_wall() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        s
    }

    #[test]
    fn door_takes_hardware_as_object_and_as_item_id() {
        let mut s = with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0, "hardware": {"handle": "knob", "function": "entry", "finish": "black"}})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0, "hardware": "hardware:door-privacy-knob"})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 8.0, "hardware": "hardware:door-passage-lever"})).unwrap();
        let o = s.doc().unwrap().arch.openings.clone();
        let a = o[0].hardware.clone().expect("object hardware");
        assert_eq!((a.handle, a.function, a.deadbolt, a.hinges, a.finish.as_str()), (DoorHandle::Knob, DoorFunction::Entry, true, 3, "black"));
        let b = o[1].hardware.clone().expect("item hardware");
        assert_eq!((b.handle, b.function, b.deadbolt), (DoorHandle::Knob, DoorFunction::Privacy, false));
        let c = o[2].hardware.clone().expect("library item hardware");
        assert_eq!((c.handle, c.function), (DoorHandle::Lever, DoorFunction::Passage));
        // Refused with a sentence naming the field.
        for bad in [json!({"hinges": 1}), json!({"finish": "gold"}), json!(5), json!("hardware:pull-bar-128"), json!({"handle": "x"})] {
            let e = s.execute("door", &json!({"wall": "w0", "offset": 9.5, "width": 0.6, "hardware": bad.clone()})).unwrap_err();
            assert!(format!("{e:?}").contains("hardware"), "{bad}: {e:?}");
        }
        assert_eq!(s.doc().unwrap().arch.openings.len(), 3);
    }

    #[test]
    fn door_without_hardware_param_has_none() {
        let mut s = with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0, "hardware": null})).unwrap();
        assert!(s.doc().unwrap().arch.openings.iter().all(|o| o.hardware.is_none()));
    }

    #[test]
    fn hardware_on_a_sliding_door_is_refused_and_adds_nothing() {
        let mut s = with_wall();
        let e = s.execute("door", &json!({"wall": "w0", "offset": 2.0, "style": "sliding", "hardware": {}})).unwrap_err();
        assert!(format!("{e:?}").contains("hinged"), "{e:?}");
        assert!(s.doc().unwrap().arch.openings.is_empty());
    }

    /// Hostile `hardware` values are refused with a sentence naming the field and add no door: a
    /// wrong type, an unknown member, an unknown word, an array or a boolean, an id that is not a
    /// door hardware set, and an out-of-range hinge count. `hardware` belongs to doors only.
    #[test]
    fn hardware_refusals_add_no_door_and_name_the_field() {
        let mut s = with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0, "hardware": {"function": "privacy", "handle": "knob"}})).unwrap();
        let bad = [
            json!({"unknown": true}),
            json!({"handle": 5}),
            json!({"handle": "roman"}),
            json!({"function": "sliding"}),
            json!({"deadbolt": "yes"}),
            json!(5),
            json!(true),
            json!([]),
            json!("hardware:window-lever"),
            json!("hardware:door-passage-roman"),
            json!({"hinges": 6}),
            json!({"hinges": 0}),
        ];
        for hw in bad {
            let e = s.execute("door", &json!({"wall": "w0", "offset": 6.0, "width": 0.6, "hardware": hw.clone()})).unwrap_err();
            assert!(format!("{e:?}").contains("hardware"), "{hw}: {e:?}");
            assert_eq!(s.doc().unwrap().arch.openings.len(), 1, "`{hw}` must add no door");
        }
        // The other opening kinds take no hardware at all.
        for cmd in ["window", "garagedoor"] {
            let e = s.execute(cmd, &json!({"wall": "w0", "offset": 8.5, "hardware": {"handle": "knob"}})).unwrap_err();
            assert!(format!("{e:?}").contains("hardware"), "{cmd}: {e:?}");
        }
        assert_eq!(s.doc().unwrap().arch.openings.len(), 1);
    }

    /// Every finish of the list places a door (spelled in any case) and an unknown one is refused
    /// with a sentence naming the field and adds no door: the JSON path and the keyword path agree.
    #[test]
    fn a_door_takes_only_the_listed_finishes() {
        let mut s = with_wall();
        let e = s.execute("door", &json!({"wall": "w0", "offset": 2.0, "width": 0.6, "hardware": {"finish": "gold"}})).unwrap_err();
        assert!(format!("{e:?}").contains("finish"), "{e:?}");
        assert!(s.doc().unwrap().arch.openings.is_empty(), "a refused finish must add no door");
        let list = cadcraft_doc::arch::HARDWARE_FINISHES;
        for (i, (name, _)) in list.iter().enumerate() {
            let offset = 2.0 + i as f64 * 1.2;
            s.execute("door", &json!({"wall": "w0", "offset": offset, "width": 0.6, "hardware": {"finish": &name.to_uppercase()}})).unwrap();
        }
        let d = s.doc().unwrap();
        assert_eq!(d.arch.openings.len(), list.len());
        for (o, (name, _)) in d.arch.openings.iter().zip(list.iter()) {
            assert_eq!(o.hardware.as_ref().expect("a set").finish, *name);
        }
        let v = s.execute("arch.inspect", &json!({"openings": true})).unwrap();
        let rows = v["openings"].as_array().expect("openings array");
        assert_eq!(rows.len(), list.len());
        for (row, (name, _)) in rows.iter().zip(list.iter()) {
            assert_eq!(row["hardware"]["finish"], json!(*name), "inspect reports the stored finish");
        }
    }

    /// A door's hardware points are read from the wall and the opening on every inspect, so a wall
    /// stretched after the door keeps its set: the handle stays a finite point and every hinge
    /// lies on the new centre line.
    #[test]
    fn hardware_points_survive_a_stretched_host_wall() {
        let mut s = with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 3.0, "hardware": {"function": "entry", "hinges": 4}})).expect("door");
        s.execute("arch.wall.stretch", &json!({"id": "w0", "end": "end", "to": [14.0, 0.0]})).expect("stretch");
        let v = s.execute("arch.inspect", &json!({"openings": true})).expect("inspect");
        let h = &v["openings"][0]["hardware"];
        let handle = h["handleAt"].as_array().expect("handleAt must be an array");
        assert_eq!(handle.len(), 3, "a point is [x, y, z]");
        assert!(handle.iter().all(|c| c.as_f64().is_some_and(f64::is_finite)), "finite point: {handle:?}");
        let hinges = h["hingesAt"].as_array().expect("hingesAt must be an array");
        assert_eq!(hinges.len(), 4, "the stored hinge count is reported");
        for p in hinges {
            let x = p.as_array().expect("a hinge is [x, y, z]")[0].as_f64().expect("x must be a number");
            assert!((0.0..14.0).contains(&x), "a hinge is on the stretched wall: {x}");
        }
    }

    /// `opening.edit` re-validates the set the same way `door` does: hardware on a sliding door is
    /// refused with a sentence naming the field, and the door keeps exactly what it had.
    #[test]
    fn opening_edit_refuses_hardware_on_a_sliding_door() {
        let mut s = with_wall();
        s.execute("door", &json!({"wall": "w0", "offset": 2.0, "style": "sliding"})).unwrap();
        let before = s.doc().unwrap().arch.openings.clone();
        let e = s.execute("opening.edit", &json!({"id": "o0", "hardware": {"function": "privacy"}})).unwrap_err();
        assert!(format!("{e:?}").contains("hardware"), "{e:?}");
        assert_eq!(s.doc().unwrap().arch.openings, before, "a refused edit must change nothing");
        // Clearing is not refused: a door without a set stays without one.
        s.execute("opening.edit", &json!({"id": "o0", "hardware": null})).unwrap();
        assert!(s.doc().unwrap().arch.openings[0].hardware.is_none());
    }

    /// The hardware round trip: `door` stores the set, `arch.inspect {openings}` reports it with its
    /// points and leaves the drawing alone, `opening.edit` replaces it in one step and undo puts the
    /// first set back.
    #[test]
    fn hardware_round_trips_through_edit_inspect_and_undo() {
        let mut s = with_wall();
        s.execute(
            "door",
            &json!({"wall": "w0", "offset": 3.0, "hardware": {"function": "privacy", "handle": "knob", "hinges": 2, "finish": "bronze"}}),
        )
        .unwrap();
        let row = |s: &mut Session| -> Value {
            let v = s.execute("arch.inspect", &json!({"openings": true})).expect("inspect");
            v["openings"][0]["hardware"].clone()
        };
        let h = row(&mut s);
        assert_eq!(
            (h["handle"].as_str(), h["function"].as_str(), h["deadbolt"].as_bool(), h["hinges"].as_u64(), h["finish"].as_str()),
            (Some("knob"), Some("privacy"), Some(false), Some(2), Some("bronze"))
        );
        let handle_at = h["handleAt"].as_array().expect("handleAt must be an array");
        assert_eq!(handle_at.len(), 3, "a point is [x, y, z]");
        for c in handle_at {
            assert!(c.as_f64().is_some_and(f64::is_finite), "handleAt must be finite: {c}");
        }
        let hinges = h["hingesAt"].as_array().expect("hingesAt must be an array");
        assert_eq!(hinges.len(), 2, "the set's hinge count is reported");
        for p in hinges {
            let xyz = p.as_array().expect("each hinge is [x, y, z]");
            assert_eq!(xyz.len(), 3);
            assert!(xyz.iter().all(|c| c.as_f64().is_some_and(f64::is_finite)), "a hinge point must be finite: {p}");
        }
        // Reporting is read-only.
        let before = s.doc().unwrap().arch_revision;
        let _ = row(&mut s);
        assert_eq!(before, s.doc().unwrap().arch_revision, "arch.inspect must not bump the revision");

        s.execute("opening.edit", &json!({"id": "o0", "hardware": {"function": "privacy", "handle": "lever", "hinges": 4, "finish": "chrome"}}))
            .unwrap();
        let edited = row(&mut s);
        assert_eq!((edited["handle"].as_str(), edited["finish"].as_str(), edited["hinges"].as_u64()), (Some("lever"), Some("chrome"), Some(4)));
        assert_eq!(edited["hingesAt"].as_array().expect("hingesAt").len(), 4);
        assert_eq!(s.undo().expect("undo"), Some("Edit Opening".to_string()));
        let restored = row(&mut s);
        assert_eq!(restored["handle"].as_str(), Some("knob"));
        assert_eq!(restored["finish"].as_str(), Some("bronze"));
        assert_eq!(restored["hinges"].as_u64(), Some(2));
    }
}
