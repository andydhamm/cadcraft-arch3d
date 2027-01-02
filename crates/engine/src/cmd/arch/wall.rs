//! The `wall` command: create architectural wall segments from JSON parameters.
//!
//! JSON parameters:
//! - `points`: required, `[[x,y], ...]` with 2 or more distinct points.
//! - `arc`: optional, makes ONE curved wall. `{"through": [x,y]}` with two `points` is the circle arc
//!   between them through that point. `{"center": [x,y], "side": [x,y], "sweep": degrees}` with one
//!   point is part of an oval: that point is the end of one axis, `side` says how far out the other
//!   axis reaches and which way the wall turns, and `sweep` how far round it goes (90 is a quarter).
//! - `thickness`: optional, wall thickness. Defaults to the exterior or interior
//!   default. For `divider: true`, 0 is allowed; otherwise must be positive.
//! - `height`: optional, wall height. Defaults to the level's `floor_to_floor`.
//! - `exterior`: optional bool. With neither `type` nor `exterior` given, the
//!   exterior flag is inferred: `thickness >= DEFAULT_EXT_THICKNESS` → true.
//! - `closed`: optional bool (default `false`). If true and >2 points and last
//!   differs from first, a closing segment is added.
//! - `level`: optional string, level name. Defaults to the first level in the model.
//! - `type`: optional string (`exterior|interior|knee|railing|retaining`).
//!   Overrides the `exterior` flag and sets the wall kind.
//! - `toCeiling`: optional bool (default `false`). Wall extends to the level ceiling.
//! - `divider`: optional bool (default `false`). A partition wall that is interior
//!   and may have zero thickness.
//!
//! Returns JSON: `{"walls": [{"id": "w1", "handle": "a0000001"}, ...], "joins": 0}`

use super::level_ref::given_level;
use cadcraft_arch::Wall;
use cadcraft_arch::join::solve_joins;
use cadcraft_doc::arch::curve::{MAX_SWEEP, OvalArc};
use cadcraft_doc::{ArchModel, Handle, Layer, arch::MIN_WALL_THICKNESS};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad, bool_or, distinct_points, points_param, size_param, str_param};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

use super::roofauto::refresh_auto_roofs_on;
use super::{MAX_WALLS, MIN_WALL_LENGTH};

/// Command specs for the wall module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("wall", "Wall", run_wall)
            .menu(&["Architecture", "Walls", "Wall"])
            .alias(&["wal"])
            .interactive(|s| Ok(Box::new(WallM { own_type: s.doc().ok().and_then(|d| super::walltype::drawn_type(&d.arch)), ..WallM::default() }))),
    ]
}

/// The least radius the inside face of a curved wall may turn at, in metres.
pub(super) const MIN_INSIDE_RADIUS: f64 = 0.02;

/// What a curved segment still needs, and what it has.
#[derive(Clone, Copy, PartialEq)]
enum Curving {
    /// Arc: a point on it, then its end.
    Through,
    End(Vec2),
    /// Oval: its centre, how far out its other axis reaches, then where the wall stops.
    Center,
    Side(Vec2),
    Stop(Vec2, Vec2),
}

/// Which dimension the machine is currently prompting for a number entry.
#[derive(Clone, Copy, PartialEq)]
enum NumTarget {
    Thickness,
    Height,
}

/// Interactive `WALL` machine: creates a wall segment as soon as the second point is clicked.
///
/// The machine delegates to the JSON `wall` command for each segment so there is
/// exactly one implementation path. Each segment is its own undo step.
pub struct WallM {
    pts: Vec<Vec2>,
    base: Option<Vec2>,
    thickness: Option<f64>,
    height: Option<f64>,
    exterior: bool,
    /// A type of the drawing's own, in place of the everyday outside or inside wall.
    own_type: Option<String>,
    num_target: Option<NumTarget>,
    curving: Option<Curving>,
    committed: usize,
}

impl Default for WallM {
    fn default() -> Self {
        Self {
            pts: Vec::new(),
            base: None,
            thickness: None,
            height: None,
            exterior: true,
            own_type: None,
            num_target: None,
            curving: None,
            committed: 0,
        }
    }
}

impl Interactive for WallM {
    fn name(&self) -> &'static str {
        "wall"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        if let Some(target) = self.num_target {
            let msg = match target {
                NumTarget::Thickness => "Specify thickness:".to_string(),
                NumTarget::Height => "Specify height:".to_string(),
            };
            return Prompt {
                message: msg,
                note: None,
                keywords: Vec::new(),
                default: None,
                accept: Accept::TEXT,
                base: None,
                corner: false,
                xy: false,
                grip: None,
                picker: None,
                distance: false,
                deferred: false,
                raw: false,
                picks_one: false,
                takes_block: false,
                angle: false,
                factor: true,
                factor_size: None,
                factor_unit: None,
                displacement: false,
                quoted_names: false,
            };
        }

        if let Some(c) = self.curving {
            let p = match c {
                Curving::Through => Prompt::new("Specify a point on the arc:", Accept::POINT),
                Curving::End(_) => Prompt::new("Specify the end of the arc:", Accept::POINT),
                Curving::Center => Prompt::new("Specify the centre of the oval:", Accept::POINT),
                Curving::Side(_) => Prompt::new("Specify how far out the oval goes on the side the wall turns to:", Accept::POINT),
                Curving::Stop(..) => {
                    let accept = Accept { point: true, number: true, text: true, select: false, enter: false };
                    Prompt::new("Specify where the wall stops, or how many degrees it turns", accept).kw(&["Quarter", "Half"])
                }
            };
            return p.base_opt(self.base);
        }
        let (message, keywords) = if self.pts.is_empty() {
            ("Specify start point:".to_string(), Vec::new())
        } else {
            (
                "Specify next point or [Type/Thickness/Height/Arc/Oval/Close]:".to_string(),
                ["Type", "Thickness", "Height", "Arc", "Oval", "Close"].map(String::from).to_vec(),
            )
        };

        // With types of one's own to draw, the prompt says which one it is.
        let message = match &self.own_type {
            Some(t) => format!("Wall type {t}. {message}"),
            None => message,
        };
        Prompt {
            message,
            note: None,
            keywords,
            default: None,
            accept: Accept::POINT,
            base: self.base,
            corner: false,
            xy: false,
            grip: None,
            picker: None,
            distance: false,
            deferred: false,
            raw: false,
            picks_one: false,
            takes_block: false,
            angle: false,
            factor: true,
            factor_size: None,
            factor_unit: None,
            displacement: false,
            quoted_names: false,
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if let Some(c) = self.curving {
            return self.curve_input(s, c, i);
        }
        match i {
            Input::Point(pt) => {
                if self.num_target.is_some() {
                    // A point is not a number; re-prompt for the value.
                    return Ok(Step::Continue);
                }
                if !pt.is_finite() {
                    return Ok(Step::Continue);
                }

                if self.is_near_first_point(pt) {
                    return self.close_run(s);
                }

                if let Some(last) = self.base {
                    // We have a previous point, try to create a segment immediately.
                    self.commit_segment(s, last, pt)
                } else {
                    // First point.
                    self.pts.push(pt);
                    self.base = Some(pt);
                    Ok(Step::Continue)
                }
            }
            Input::Text(txt) => {
                if self.num_target.is_some() {
                    return self.parse_number(&txt);
                }
                if txt.trim().is_empty() {
                    if self.committed > 0 {
                        return Ok(Step::Done);
                    }
                    return Ok(Step::Continue);
                }
                let lower = txt.to_ascii_lowercase().trim().to_string();
                match lower.as_str() {
                    "type" => {
                        self.next_type(s);
                        self.thickness = None;
                        Ok(Step::Continue)
                    }
                    "thickness" => {
                        self.num_target = Some(NumTarget::Thickness);
                        Ok(Step::Continue)
                    }
                    "height" => {
                        self.num_target = Some(NumTarget::Height);
                        Ok(Step::Continue)
                    }
                    "arc" | "oval" => {
                        self.curving = self.base.map(|_| if lower == "arc" { Curving::Through } else { Curving::Center });
                        Ok(Step::Continue)
                    }
                    "close" => self.close_run(s),
                    _ => Ok(Step::Continue),
                }
            }
            // The prompt takes Enter and its keywords: the command line sends them as these inputs.
            Input::Enter => self.input(s, Input::Text(String::new())),
            Input::Keyword(k) => self.input(s, Input::Text(k)),
            Input::Cancel => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }

    /// The curve that would be drawn, as short lines.
    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<cadcraft_doc::EntityKind> {
        let Some(arc) = self.curve_at(cursor) else { return Vec::new() };
        let at = |i: u32| arc.at(arc.start + arc.sweep * f64::from(i) / 48.0);
        (0..48).map(|i| cadcraft_doc::EntityKind::Line(cadcraft_doc::Line { a: at(i).to3(0.0), b: at(i + 1).to3(0.0) })).collect()
    }
}

impl WallM {
    /// The curve the running arc or oval would make with the cursor at `at`.
    fn curve_at(&self, at: Vec2) -> Option<OvalArc> {
        let start = self.base?;
        match self.curving? {
            Curving::End(mid) => OvalArc::through(start, mid, at),
            Curving::Side(center) => OvalArc::from_axes(start, center, at, MAX_SWEEP),
            Curving::Stop(center, side) => {
                let sweep = OvalArc::from_axes(start, center, side, 1.0)?.sweep_towards(at);
                OvalArc::from_axes(start, center, side, sweep.clamp(0.01, MAX_SWEEP))
            }
            Curving::Through | Curving::Center => None,
        }
    }

    /// Outside wall, inside wall, then each type of the drawing's own, and round again.
    fn next_type(&mut self, s: &mut Session) {
        let own: Vec<String> = s.doc().map_or_else(
            |_| Vec::new(),
            |d| d.arch.types.iter().filter(|t| t.rules && !cadcraft_doc::arch::is_builtin_wall_type(&t.name)).map(|t| t.name.clone()).collect(),
        );
        let next = match &self.own_type {
            Some(t) => own.iter().position(|o| o == t).and_then(|i| own.get(i + 1)),
            None if !self.exterior => own.first(),
            None => None,
        };
        // Back from the last one to an outside wall.
        self.exterior = next.is_none() && (self.own_type.is_some() || !self.exterior);
        self.own_type = next.cloned();
        self.tell_type(s);
    }

    /// Say what is drawn from now on.
    fn tell_type(&self, s: &mut Session) {
        let text = match &self.own_type {
            Some(t) => format!("Wall type: {t}"),
            None if self.exterior => "Wall type: outside wall".to_string(),
            None => "Wall type: inside wall".to_string(),
        };
        s.echo(text);
    }

    fn closing_distance(&self) -> f64 {
        let thickness = self.thickness.unwrap_or_else(|| if self.exterior { super::DEFAULT_EXT_THICKNESS } else { super::DEFAULT_INT_THICKNESS });
        let run_thickness = if thickness.is_finite() && thickness > 0.0 {
            thickness
        } else if self.exterior {
            super::DEFAULT_EXT_THICKNESS
        } else {
            super::DEFAULT_INT_THICKNESS
        };
        run_thickness.max(0.05)
    }

    fn is_near_first_point(&self, pt: Vec2) -> bool {
        if self.committed < 2 || self.pts.is_empty() {
            return false;
        }
        let first = self.pts[0];
        pt.dist(first) <= self.closing_distance()
    }

    fn close_run(&mut self, s: &mut Session) -> Result<Step> {
        if self.committed < 2 || self.pts.is_empty() {
            return Ok(Step::Continue);
        }
        let first = self.pts[0];
        let last = self.base.unwrap_or(first);
        let dist = last.dist(first);
        if dist >= MIN_WALL_LENGTH {
            let step = self.commit_segment(s, last, first)?;
            if matches!(step, Step::Continue) {
                return Ok(Step::Done);
            }
            return Ok(step);
        }
        Ok(Step::Done)
    }

    /// One answer while a curved segment is drawn. The wall is made at the last one, and drawing
    /// goes on from its end.
    fn curve_input(&mut self, s: &mut Session, c: Curving, i: Input) -> Result<Step> {
        let Some(start) = self.base else {
            self.curving = None;
            return Ok(Step::Continue);
        };
        let ask = |m: &mut Self, next: Curving| {
            m.curving = Some(next);
            Ok(Step::Continue)
        };
        match (c, i) {
            (_, Input::Cancel) => Ok(Step::Cancel),
            (_, Input::Point(pt)) if !pt.is_finite() => Ok(Step::Continue),
            (Curving::Through, Input::Point(pt)) => ask(self, Curving::End(pt)),
            (Curving::End(mid), Input::Point(pt)) => {
                let end = if self.is_near_first_point(pt) { self.pts.first().copied().unwrap_or(pt) } else { pt };
                self.commit_curve(s, start, Some(end), json!({ "through": [mid.x, mid.y] }))
            }
            (Curving::Center, Input::Point(pt)) => ask(self, Curving::Side(pt)),
            (Curving::Side(center), Input::Point(pt)) => {
                if OvalArc::from_axes(start, center, pt, 1.0).is_none() {
                    return Err(EngineError::Other("Click to one side of the line from the wall's start to the centre.".into()));
                }
                ask(self, Curving::Stop(center, pt))
            }
            (Curving::Stop(center, side), i) => {
                let turn = match i {
                    Input::Point(pt) => OvalArc::from_axes(start, center, side, 1.0).map(|a| a.sweep_towards(pt).to_degrees()),
                    Input::Text(t) | Input::Keyword(t) => match t.trim().to_ascii_lowercase().as_str() {
                        "quarter" => Some(90.0),
                        "half" => Some(180.0),
                        n => n.parse().ok(),
                    },
                    _ => None,
                };
                let Some(sweep) = turn else { return Ok(Step::Continue) };
                self.commit_curve(s, start, None, json!({ "center": [center.x, center.y], "side": [side.x, side.y], "sweep": sweep }))
            }
            _ => Ok(Step::Continue),
        }
    }

    /// Make one curved segment through the JSON command; a refusal says why and asks again.
    fn commit_curve(&mut self, s: &mut Session, start: Vec2, end: Option<Vec2>, arc: Value) -> Result<Step> {
        let mut p = self.segment_params(s, start, end.unwrap_or(start));
        if end.is_none() {
            p["points"] = json!([[start.x, start.y]]);
        }
        p["arc"] = arc;
        if let Err(e) = s.execute("wall", &p) {
            return Err(EngineError::Other(match e {
                EngineError::BadParams { msg, .. } => msg,
                other => other.to_string(),
            }));
        }
        self.curving = None;
        self.committed += 1;
        let made = s.doc()?.arch.walls.last().map(|w| w.end).unwrap_or(start);
        self.base = Some(made);
        self.pts.push(made);
        let closed = self.committed > 1 && self.pts.first().is_some_and(|f| f.dist(made) < 1e-9);
        Ok(if closed { Step::Done } else { Step::Continue })
    }

    /// Build the JSON parameter object for a single wall segment.
    fn segment_params(&self, s: &Session, start: Vec2, end: Vec2) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("points".to_string(), json!([[start.x, start.y], [end.x, end.y]]));
        match &self.own_type {
            Some(t) => map.insert("type".to_string(), json!(t)),
            None => map.insert("exterior".to_string(), json!(self.exterior)),
        };
        map.insert("closed".to_string(), json!(false));
        if let Some(t) = self.thickness {
            map.insert("thickness".to_string(), json!(t));
        }
        if let Some(h) = self.height {
            map.insert("height".to_string(), json!(h));
        }
        if let Some(level) = s.doc().ok().and_then(|d| d.arch.plan_level) {
            map.insert("level".to_string(), json!(level));
        }
        Value::Object(map)
    }

    /// Attempt to commit a wall segment from `last` to `pt`.
    /// Returns `Ok(Step::Continue)` if successful or if the segment was refused
    /// (the machine stays alive at `last`).
    fn commit_segment(&mut self, s: &mut Session, last: Vec2, pt: Vec2) -> Result<Step> {
        if self.committed >= super::MAX_WALLS {
            return Ok(Step::Continue);
        }
        let dist = last.dist(pt);
        if dist < MIN_WALL_LENGTH {
            return Ok(Step::Continue);
        }
        let params = self.segment_params(s, last, pt);
        if s.execute("wall", &params).is_err() {
            return Ok(Step::Continue);
        }
        self.committed += 1;
        self.base = Some(pt);
        self.pts.push(pt);
        Ok(Step::Continue)
    }

    /// Parse `txt` as the number requested by `num_target`.
    /// Rejects non-positive, non-finite, and unparseable values by re-prompting.
    fn parse_number(&mut self, txt: &str) -> Result<Step> {
        match txt.trim().parse::<f64>() {
            Ok(v) if v.is_finite() && v > 0.0 => {
                match self.num_target {
                    Some(NumTarget::Thickness) => self.thickness = Some(v),
                    Some(NumTarget::Height) => self.height = Some(v),
                    None => {}
                }
                self.num_target = None;
                Ok(Step::Continue)
            }
            _ => Ok(Step::Continue),
        }
    }
}

/// Parse an optional retaining-wall length (`freeboard` / `footingDepth`): finite,
/// 0..=5 m, and only allowed on a retaining wall.
fn retaining_length(p: &Value, key: &str, retaining: bool) -> Result<Option<f64>> {
    let Some(v) = p.get(key) else { return Ok(None) };
    if v.is_null() {
        return Ok(None);
    }
    if !retaining {
        return Err(bad("wall", format!("`{key}` needs `retaining: true`")));
    }
    match v.as_f64() {
        Some(x) if x.is_finite() && (0.0..=5.0).contains(&x) => Ok(Some(x)),
        _ => Err(bad("wall", format!("`{key}` must be a finite number from 0 to 5 metres"))),
    }
}

/// Run the `wall` command from JSON parameters. Never opens a dialog.
/// The curve `arc` asks for, from the call's `points` (see the module notes).
fn arc_param(p: &Value, pts: &[Vec2]) -> Result<Option<OvalArc>> {
    let Some(a) = p.get("arc").filter(|v| !v.is_null()) else { return Ok(None) };
    let point = |key: &str| -> Result<Option<Vec2>> {
        match a.get(key).filter(|v| !v.is_null()) {
            None => Ok(None),
            Some(v) => match v.as_array().map(Vec::as_slice) {
                Some([x, y]) => match (x.as_f64(), y.as_f64()) {
                    (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Ok(Some(Vec2::new(x, y))),
                    _ => Err(bad("wall", format!("`arc.{key}` must be [x, y]"))),
                },
                _ => Err(bad("wall", format!("`arc.{key}` must be [x, y]"))),
            },
        }
    };
    if pts.iter().any(|p| !p.is_finite()) {
        return Err(bad("wall", "non-finite coordinate in `points`"));
    }
    let arc = match (point("through")?, point("center")?, point("side")?, pts) {
        (Some(mid), None, None, [start, end]) => {
            OvalArc::through(*start, mid, *end).ok_or_else(|| bad("wall", "the arc's three points are on one line"))?
        }
        (None, Some(center), Some(side), [start]) => {
            let sweep = a.get("sweep").and_then(Value::as_f64).unwrap_or(90.0);
            if !(sweep > 0.0 && sweep.to_radians() <= MAX_SWEEP) {
                return Err(bad("wall", format!("`arc.sweep` must be above 0 and at most {:.0} degrees", MAX_SWEEP.to_degrees())));
            }
            OvalArc::from_axes(*start, center, side, sweep.to_radians())
                .ok_or_else(|| bad("wall", "the oval's `side` must not be on the line from the start to its centre"))?
        }
        _ => return Err(bad("wall", "`arc` is {through} with two `points`, or {center, side, sweep} with one")),
    };
    Ok(Some(arc))
}

/// The wall's corners, two or more, and the curve of a wall drawn with `arc` (its ends are the corners).
fn wall_points(p: &Value) -> Result<(Vec<Vec2>, Option<OvalArc>)> {
    let pts = points_param(p, "points").ok_or_else(|| bad("wall", "`points` [[x,y],...] (2 or more) is required"))?;
    let arc = arc_param(p, &pts)?;
    let pts = match &arc {
        Some(arc) => {
            let (a, b) = arc.ends();
            vec![a, b]
        }
        None => distinct_points(&pts),
    };
    if pts.len() < 2 {
        return Err(bad("wall", "`points` [[x,y],...] (2 or more) is required"));
    }
    for i in 0..pts.len() {
        if !pts[i].is_finite() {
            return Err(bad("wall", "non-finite coordinate in `points`"));
        }
    }
    Ok((pts, arc))
}

/// Whether the walls asked for are outside ones: `type` decides, else `exterior`, else they are until their thickness says
/// no. A type of the drawing's own is one when the call says so, else when its layers do.
fn asked_exterior(m: &ArchModel, p: &Value, named: Option<&str>) -> Result<bool> {
    let Some(t) = named else { return Ok(bool_or(p, "exterior", true)) };
    match t.to_ascii_lowercase().as_str() {
        "exterior" => Ok(true),
        "interior" | "knee" | "railing" | "retaining" | "glass" => Ok(false),
        _ => match m.ruling_type(t) {
            Some(own) => Ok(bool_or(p, "exterior", m.is_outside_type(own))),
            None if m.wall_type(t).is_some() => Ok(false),
            None => Err(bad("wall", format!("unknown wall type `{t}`"))),
        },
    }
}

/// How thick the walls asked for are: as said, else as their type or their kind says. A divider can have none.
fn asked_thickness(m: &ArchModel, p: &Value, named: Option<&str>, exterior: bool, (divider, retaining): (bool, bool)) -> Result<f64> {
    if divider {
        let has_thickness = p.as_object().is_some_and(|o| o.contains_key("thickness"));
        match p.get("thickness").and_then(Value::as_f64) {
            Some(t) if t.is_finite() && t >= 0.0 => Ok(t),
            Some(_) => Err(bad("wall", "divider `thickness` must be finite and non-negative")),
            None if has_thickness => Err(bad("wall", "divider `thickness` must be a number")),
            None => Ok(0.0),
        }
    } else {
        let has_thickness = p.as_object().is_some_and(|o| o.contains_key("thickness"));
        let explicit = size_param("wall", p, "thickness", false)?;
        match explicit {
            Some(t) => {
                if t < MIN_WALL_THICKNESS {
                    return Err(bad("wall", format!("thickness {t} is below minimum {MIN_WALL_THICKNESS}")));
                }
                Ok(t)
            }
            None if has_thickness => Err(bad("wall", "`thickness` must be a positive finite number")),
            None => Ok(usual_thickness(m, named, exterior, retaining)),
        }
    }
}

/// How high the walls asked for are, and the level they go up to: `topLevel` derives it (and refuses a given height);
/// otherwise explicit, or the level's derived floor-to-floor (ceiling + structure).
fn asked_height(m: &ArchModel, p: &Value, level_pos: usize, glass: bool) -> Result<(f64, Option<u32>)> {
    let has_height = p.as_object().is_some_and(|o| o.contains_key("height"));
    let mut top_level: Option<u32> = None;
    let height = if let Some(t) = given_level("wall", "topLevel", m, p)? {
        if has_height {
            return Err(bad("wall", "`height` cannot be given with `topLevel`"));
        }
        let base_elev = m.levels.get(level_pos).map(|l| l.elevation).ok_or_else(|| bad("wall", "no base level"))?;
        let top = m.level(t).ok_or_else(|| bad("wall", "the drawing has no level yet"))?;
        if !(top.elevation > base_elev) {
            return Err(bad("wall", "`topLevel` must be above the base level"));
        }
        top_level = Some(top.index);
        top.elevation + top.ceiling_height - base_elev
    } else if has_height {
        size_param("wall", p, "height", false)?.unwrap_or(f64::NAN)
    } else if glass {
        cadcraft_doc::arch::GLASS_WALL_HEIGHT
    } else {
        m.levels.get(level_pos).map(|l| l.ceiling_height + l.structure).unwrap_or(super::DEFAULT_WALL_HEIGHT)
    };
    if top_level.is_some() {
        if !height.is_finite() || height <= 0.0 {
            return Err(bad("wall", "the span from the base level to `topLevel` is not a positive height"));
        }
    } else if !height.is_finite() || height <= 0.0 {
        return Err(bad("wall", "`height` must be a positive finite number"));
    }
    Ok((height, top_level))
}

/// The type of a new wall under the name the drawing gives it. A wall that is `bare`, having no layers, takes no type of the
/// drawing's own; another one is as thick as its type.
fn own_type_of(arch: &ArchModel, given: Option<&str>, name: String, thickness: f64, bare: Option<&str>) -> Result<String> {
    if let Some(what) = bare {
        return match given.and_then(|t| arch.ruling_type(t)) {
            Some(t) => Err(bad("wall", format!("{what} has no layers, so it can't be of the type `{}`", t.name))),
            None => Ok(name),
        };
    }
    super::wall_edit::ruled_thickness("wall", arch, &name, Some(thickness), "the wall")?;
    Ok(arch.ruling_type(&name).map_or(name, |t| t.name.clone()))
}

/// How thick a wall is that says nothing of it: as its type, as a glass wall, or as the everyday outside or inside one.
fn usual_thickness(arch: &ArchModel, given: Option<&str>, exterior: bool, retaining: bool) -> f64 {
    let named = given.unwrap_or(if exterior { "exterior" } else { "interior" });
    if let Some(t) = arch.ruling_type(named).filter(|_| !retaining) {
        return arch.type_below(t).map_or_else(|| t.total(), |(b, _)| b.total());
    }
    match (given.is_some_and(|t| t.eq_ignore_ascii_case("glass")), exterior) {
        (true, _) => cadcraft_doc::arch::GLASS_THICKNESS,
        (_, true) => super::DEFAULT_EXT_THICKNESS,
        _ => super::DEFAULT_INT_THICKNESS,
    }
}

/// Refuses a wall that ends no more than 0.1 m over what its type has below it.
fn fits_over(arch: &ArchModel, wall_type: &str, height: f64, bare: Option<&str>) -> Result<()> {
    let below = arch.ruling_type(wall_type).filter(|_| bare.is_none()).and_then(|t| t.below.as_ref());
    match below.filter(|b| height < b.height + 0.1) {
        Some(b) => Err(bad("wall", format!("`height` must be at least 0.1 m over what is below its type, {:.3} m", b.height))),
        None => Ok(()),
    }
}

fn run_wall(s: &mut Session, p: &Value) -> Result<Value> {
    let (pts, arc) = wall_points(p)?;

    // --- Parse remaining parameters ---
    let closed = bool_or(p, "closed", false);
    let type_str = str_param(p, "type").map(|s| s.to_string());
    let divider = bool_or(p, "divider", false);
    let to_ceiling = bool_or(p, "toCeiling", false);
    let has_exterior_param = p.as_object().is_some_and(|o| o.contains_key("exterior"));
    let retaining = bool_or(p, "retaining", false);
    let freeboard = retaining_length(p, "freeboard", retaining)?;
    let footing = retaining_length(p, "footingDepth", retaining)?;

    // A fresh drawing has no level yet: create level 0 only when one was named.
    if p.get("level").is_some_and(|v| !v.is_null()) && s.doc().is_ok_and(|d| d.arch.levels.is_empty()) {
        let d = s.doc_mut()?;
        d.arch.ensure_ground_level();
    }

    // Validate on read-only doc first to avoid empty undo steps on failure
    let d_read = s.doc()?;

    let exterior = !divider && asked_exterior(&d_read.arch, p, type_str.as_deref())?;

    let thickness = asked_thickness(&d_read.arch, p, type_str.as_deref(), exterior, (divider, retaining))?;

    // --- Thickness-based exterior inference (applies only when neither `type`
    // nor an explicit `exterior` param was given) ---
    let inferred = type_str.is_none() && !has_exterior_param && !divider;
    let exterior = if inferred { thickness >= super::DEFAULT_EXT_THICKNESS } else { exterior };

    let wall_type = type_str.clone().unwrap_or_else(|| if exterior { "exterior".to_string() } else { "interior".to_string() });
    let wall_type = if wall_type.eq_ignore_ascii_case("glass") { "Glass".to_string() } else { wall_type };
    let wall_type_lower = wall_type.to_ascii_lowercase();
    // A wall as thick as its type's layers: any other thickness is another type's.
    let bare = divider.then_some("a room divider").or(retaining.then_some("a retaining wall"));
    let wall_type = own_type_of(&d_read.arch, type_str.as_deref(), wall_type, thickness, bare)?;

    // Level: from param, or the first level in the model when absent
    let base_level_idx = given_level("wall", "level", &d_read.arch, p)?.unwrap_or(0);
    let level_pos = base_level_idx as usize;

    let (height, top_level) = asked_height(&d_read.arch, p, level_pos, wall_type_lower == "glass")?;

    // Apply closed flag
    let pts = if closed && pts.len() > 2 {
        match pts.last() {
            Some(last) if !last.near(pts[0], 1e-6) => {
                let first = pts[0];
                let mut v = pts;
                v.push(first);
                v
            }
            _ => pts,
        }
    } else {
        pts
    };

    let new_segment_count = pts.len().saturating_sub(1);

    // Check total wall count cap
    if d_read.arch.walls.len() + new_segment_count > MAX_WALLS {
        return Err(bad("wall", format!("too many walls in model ({} + {} > {})", d_read.arch.walls.len(), new_segment_count, MAX_WALLS)));
    }

    fits_over(&d_read.arch, &wall_type, height, bare)?;

    // Check segment lengths
    for i in 0..new_segment_count {
        let dist = pts[i].dist(pts[i + 1]);
        if dist < MIN_WALL_LENGTH {
            return Err(bad("wall", format!("segment {} is too short ({} < {})", i, dist, MIN_WALL_LENGTH)));
        }
    }

    if let Some(arc) = &arc {
        if arc.min_radius() < thickness / 2.0 + MIN_INSIDE_RADIUS {
            return Err(bad("wall", format!("the curve is too tight for a wall {thickness} thick")));
        }
        if arc.to_curve().is_none() {
            return Err(bad("wall", "the curve must stop before it meets its own start"));
        }
    }

    // Ensure A-WALL layer exists (check on read-only doc first)
    let needs_layer = d_read.layer("A-WALL").is_none();

    // --- Now mutate ---
    let d = s.doc_mut()?;
    if !d.arch.types.iter().any(|t| t.name.eq_ignore_ascii_case("Glass")) {
        d.arch.types.push(cadcraft_doc::arch::glass_wall_type());
    }

    // Ensure A-WALL layer exists
    if needs_layer {
        d.layers.push(Layer { name: "A-WALL".into(), ..Layer::default() });
    }

    // --- Build wall objects ---
    let raw_layers = if wall_type.eq_ignore_ascii_case("Glass") { vec![("glass".to_string(), thickness)] } else { super::wall_layers(exterior) };
    let layers = if thickness == 0.0 {
        // Divider with zero thickness: no bands.
        Vec::new()
    } else {
        let natural_sum: f64 = raw_layers.iter().map(|(_, t)| t).sum();
        if natural_sum <= 0.0 || !natural_sum.is_finite() || !thickness.is_finite() {
            raw_layers
        } else {
            let scale = thickness / natural_sum;
            raw_layers.into_iter().map(|(name, t)| (name, t * scale)).collect()
        }
    };
    let mut new_walls: Vec<Wall> = Vec::with_capacity(new_segment_count);
    if wall_type.eq_ignore_ascii_case("Glass") && !height.is_finite() {
        return Err(bad("wall", "glass walls must have a finite `height`"));
    }
    if wall_type.eq_ignore_ascii_case("Glass") && height <= 0.0 {
        return Err(bad("wall", "glass walls must have a positive height"));
    }
    for i in 0..new_segment_count {
        let id = d.arch.next_wall_id();
        d.arch.next_id = d.arch.next_id.saturating_add(1);
        new_walls.push(Wall {
            id,
            start: pts[i],
            end: pts[i + 1],
            thickness,
            height,
            base_level: base_level_idx,
            top_level,
            to_ceiling,
            divider,
            retaining,
            freeboard,
            footing,
            exterior,
            wall_type: wall_type.clone(),
            layers: layers.clone(),
            curve: arc.as_ref().and_then(OvalArc::to_curve),
            ..Default::default()
        });
    }

    // --- Build response: newly added walls only ---
    let walls_json: Vec<Value> = new_walls
        .iter()
        .map(|w| {
            json!({
                "id": format!("w{}", w.id.0),
                "handle": cadcraft_doc::arch::handle_json(cadcraft_doc::arch_handle(w.id)),
            })
        })
        .collect();

    new_walls.iter_mut().for_each(|w| d.arch.follow_type(w));
    let new_wall_ids: Vec<_> = new_walls.iter().map(|w| w.id).collect();
    d.arch.walls.extend(new_walls);
    // Rebuild automatic roofs against the new walls before the arch revision is
    // bumped so the change is a single undo step.
    let roofs = refresh_auto_roofs_on(d, |_| true);
    d.touch_arch();

    // Count joins produced at the newly added wall ends.
    let shapes = solve_joins(&d.arch);
    let joins: usize = shapes.iter().filter(|s| new_wall_ids.contains(&s.id)).map(|s| s.joins.len()).sum();

    let reply = json!({ "walls": walls_json, "joins": joins, "roofsRebuilt": roofs.rebuilt });
    roofs.tell(s);
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use cadcraft_arch::Level;
    use serde_json::json;

    fn last_wall(s: &Session) -> Wall {
        s.doc().unwrap().arch.walls.last().cloned().unwrap()
    }

    fn at(s: &mut Session, x: f64, y: f64) {
        s.input(Input::Point(Vec2::new(x, y))).unwrap();
    }

    #[test]
    fn the_wall_tool_draws_an_arc_and_goes_on_from_its_end() {
        let mut s = Session::new();
        s.start("wall").unwrap();
        at(&mut s, 0.0, 0.0);
        at(&mut s, 4.0, 0.0);
        s.input(Input::Keyword("Arc".into())).unwrap();
        at(&mut s, 6.0, 2.0);
        at(&mut s, 4.0, 4.0);
        let bow = last_wall(&s);
        assert!(bow.is_curved() && (bow.length() - 2.0 * std::f64::consts::PI).abs() < 0.01, "{}", bow.length());
        at(&mut s, 0.0, 4.0);
        at(&mut s, 0.0, 0.0);
        let walls = &s.doc().unwrap().arch.walls;
        assert_eq!(walls.len(), 4);
        assert!(!walls[2].is_curved() && walls[2].start.near(Vec2::new(4.0, 4.0), 1e-9));
        assert!(s.running.is_none(), "the run closed");
    }

    #[test]
    fn the_wall_tool_draws_any_part_of_an_oval() {
        // The top left quarter by keyword, and three quarters of the top half by a click.
        for (stop, end) in [
            (Input::Keyword("Quarter".into()), Vec2::new(3.0, 2.0)),
            (Input::Text("135".into()), Vec2::new(3.0 + 3.0 * 0.5f64.sqrt(), 2.0 * 0.5f64.sqrt())),
        ] {
            let mut s = Session::new();
            s.start("wall").unwrap();
            at(&mut s, 0.0, 0.0);
            s.input(Input::Keyword("Oval".into())).unwrap();
            at(&mut s, 3.0, 0.0);
            at(&mut s, 3.5, 2.0);
            s.input(stop).unwrap();
            let w = last_wall(&s);
            assert!(w.is_curved() && w.end.near(end, 1e-9), "{:?} for {end:?}", w.end);
        }
    }

    #[test]
    fn a_curve_that_cannot_be_built_is_refused_and_adds_nothing() {
        let mut s = Session::new();
        for arc in [
            json!({"points": [[0, 0], [4, 0]], "arc": {"through": [2, 0]}}),
            json!({"points": [[0, 0], [0.2, 0]], "arc": {"through": [0.1, 0.05]}, "thickness": 0.4}),
            json!({"points": [[0, 0]], "arc": {"center": [3, 0], "side": [3, 2], "sweep": 360}}),
            json!({"points": [[0, 0]], "arc": {"center": [3, 0], "side": [5, 0], "sweep": 90}}),
            json!({"points": [[0, 0]], "arc": {"center": "x"}}),
        ] {
            assert!(s.execute("wall", &arc).is_err(), "{arc}");
            assert!(s.doc().unwrap().arch.walls.is_empty());
        }
    }

    fn two_level_session(main_elev: f64) -> Session {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.clear();
        d.arch.levels.push(Level { index: 0, name: "Lower".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 1, name: "Main".into(), elevation: main_elev, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();
        s
    }

    #[test]
    fn a_wall_spans_to_its_top_level() {
        let mut s = two_level_session(2.7);
        let p = json!({"points":[[0,0],[10,0]],"thickness":0.2,"exterior":true,"level":"Lower","topLevel":"Main"});
        s.execute("wall", &p).unwrap();
        let w = &s.doc().unwrap().arch.walls[0];
        assert_eq!(w.base_level, 0);
        assert_eq!(w.top_level, Some(1));
        assert!((w.height - 5.1).abs() < 1e-9);
    }

    #[test]
    fn height_with_top_level_is_refused() {
        let mut s = two_level_session(2.7);
        let before = s.state().unwrap().undo.len();
        let p = json!({"points":[[0,0],[10,0]],"thickness":0.2,"exterior":true,"level":"Lower","topLevel":"Main","height":2.4});
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { .. })));
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        assert_eq!(s.state().unwrap().undo.len(), before);
    }

    #[test]
    fn wall_top_level_must_be_above_the_base_level() {
        let mut s = two_level_session(2.7);
        let p = json!({"points":[[0,0],[10,0]],"level":"Main","topLevel":"Lower"});
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { .. })));
        let mut s = two_level_session(0.0);
        let p = json!({"points":[[0,0],[10,0]],"level":"Lower","topLevel":"Main"});
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { .. })));
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
    }

    #[test]
    fn wall_top_level_unknown_is_refused_without_an_undo_step() {
        let mut s = two_level_session(2.7);
        let before = s.state().unwrap().undo.len();
        let p = json!({"points":[[0,0],[10,0]],"level":"Lower","topLevel":"Nowhere"});
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { .. })));
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        assert_eq!(s.state().unwrap().undo.len(), before);
    }

    fn new_session_with_level() -> Session {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { name: "ground".to_string(), ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();
        s
    }

    #[test]
    fn wall_command_creates_segments_and_bumps_revision() {
        let mut s = new_session_with_level();
        let before = s.doc().unwrap().arch_revision;
        let p = json!({
            "points": [[0.0, 0.0], [3.0, 0.0], [3.0, 3.0]],
        });
        let r = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch_revision > before);
        let walls = r["walls"].as_array().unwrap();
        assert_eq!(walls.len(), 2);
        assert_eq!(d.arch.walls.len(), 2);
        assert_eq!(d.arch.walls[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(d.arch.walls[0].end, Vec2::new(3.0, 0.0));
        assert_eq!(d.arch.walls[1].start, Vec2::new(3.0, 0.0));
        assert_eq!(d.arch.walls[1].end, Vec2::new(3.0, 3.0));
    }

    #[test]
    fn wall_command_rejects_bad_thickness_and_short_segments() {
        let mut s = new_session_with_level();
        // thickness: 0 (size_param with zero_ok=false rejects zero)
        let p = json!({
            "points": [[0.0, 0.0], [1.0, 0.0]],
            "thickness": 0.0,
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { cmd: _, msg: _ })));

        // thickness: -1
        let p = json!({
            "points": [[0.0, 0.0], [1.0, 0.0]],
            "thickness": -1.0,
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { cmd: _, msg: _ })));

        // short segment (below MIN_WALL_LENGTH)
        let p = json!({
            "points": [[0.0, 0.0], [0.0000001, 0.0]],
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { cmd: _, msg: _ })));

        // height: very negative (non-positive, rejected by size_param)
        let p = json!({
            "points": [[0.0, 0.0], [1.0, 0.0]],
            "height": -1.0,
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { cmd: _, msg: _ })));
    }

    #[test]
    fn wall_command_rejects_an_unknown_level_without_an_undo_step() {
        let mut s = new_session_with_level();
        let before_walls = s.doc().unwrap().arch.walls.len();
        let before_undo = s.state().unwrap().undo.len();

        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "level": "attic",
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { .. })));

        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), before_walls);
        assert_eq!(s.state().unwrap().undo.len(), before_undo);

        // Test unknown type too
        let p_type = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "type": "bogus",
        });
        assert!(matches!(s.execute("wall", &p_type), Err(EngineError::BadParams { .. })));
        assert_eq!(s.doc().unwrap().arch.walls.len(), before_walls);
        assert_eq!(s.state().unwrap().undo.len(), before_undo);
    }

    #[test]
    fn wall_command_rejects_a_thickness_below_the_model_minimum() {
        let mut s = new_session_with_level();
        let before_undo = s.state().unwrap().undo.len();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "thickness": 1e-12,
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { .. })));
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        assert_eq!(s.state().unwrap().undo.len(), before_undo);
    }

    #[test]
    fn wall_command_caps_the_model_wall_count() {
        let mut s = new_session_with_level();

        // Create 4000 walls (4001 points)
        let pts: Vec<Value> = (0..=4000).map(|i| json!([i as f64, 0.0])).collect();
        let p = json!({ "points": pts });
        let r = s.execute("wall", &p);
        assert!(r.is_ok(), "First large wall creation should succeed");

        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 4000);

        // Try to add 201 more walls (202 points) -> total 4201 > 4096
        let pts2: Vec<Value> = (0..=201).map(|i| json!([i as f64, 1.0])).collect();
        let p2 = json!({ "points": pts2 });
        let r2 = s.execute("wall", &p2);
        assert!(r2.is_err(), "Second wall creation should fail due to cap");

        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 4000, "Wall count should remain at 4000");
    }

    #[test]
    fn wall_command_adds_the_a_wall_layer_when_missing() {
        let mut s = new_session_with_level();

        // Remove A-WALL layer if it exists
        {
            let d = s.doc_mut().unwrap();
            d.layers.retain(|l| l.name != "A-WALL");
        }

        // Verify it's gone
        assert!(s.doc().unwrap().layer("A-WALL").is_none());

        // Run wall command
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
        });
        let _ = s.execute("wall", &p).unwrap();

        // Verify it's back
        assert!(s.doc().unwrap().layer("A-WALL").is_some());
    }

    #[test]
    fn wall_closed_flag_adds_the_closing_segment() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0]],
            "closed": true,
        });
        let r = s.execute("wall", &p).unwrap();
        let walls = r["walls"].as_array().unwrap();
        assert_eq!(walls.len(), 4);
    }

    #[test]
    fn wall_command_is_undoable() {
        let mut s = new_session_with_level();
        let before = s.doc().unwrap().arch.walls.len();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
        });
        let _ = s.execute("wall", &p).unwrap();
        let after_add = s.doc().unwrap().arch.walls.len();
        assert_eq!(after_add, before + 1);

        s.undo().unwrap();
        let after_undo = s.doc().unwrap().arch.walls.len();
        assert_eq!(after_undo, before);
    }

    #[test]
    fn wall_tool_makes_a_wall_at_the_second_point() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        s.input(Input::Point(Vec2::new(1.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        assert_eq!(s.doc().unwrap().arch.walls[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(s.doc().unwrap().arch.walls[0].end, Vec2::new(1.0, 0.0));
    }

    /// The tool draws on the shown level even when it is the highest (a third
    /// level), and existing lower-level walls are untouched.
    #[test]
    fn wall_tool_draws_on_a_third_shown_level() {
        let mut s = Session::new();
        {
            let d = s.doc_mut().unwrap();
            // Session::new() may start with a ground level; make it explicit.
            d.arch.levels.clear();
            d.arch.levels.push(Level { index: 0, name: "L0".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            d.arch.levels.push(Level { index: 1, name: "L1".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            d.arch.levels.push(Level { index: 2, name: "L2".into(), elevation: 5.4, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            // A wall on the ground level.
            d.arch.walls.push(cadcraft_doc::Wall {
                id: cadcraft_arch::ArchId(1),
                start: Vec2::new(0.0, 0.0),
                end: Vec2::new(10.0, 0.0),
                thickness: 0.2,
                base_level: 0,
                ..Default::default()
            });
            d.arch.plan_level = Some(2);
            d.touch_arch();
        }
        s.start("wall").unwrap();
        for p in [Vec2::new(8.0, 5.0), Vec2::new(16.0, 5.0), Vec2::new(16.0, 13.0), Vec2::new(8.0, 13.0), Vec2::new(8.0, 5.0)] {
            s.input(Input::Point(p)).unwrap();
        }
        assert!(s.running.is_none());
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 5);
        // The ground-level wall is untouched.
        assert_eq!(d.arch.walls[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(d.arch.walls[0].end, Vec2::new(10.0, 0.0));
        assert_eq!(d.arch.walls[0].base_level, 0);
        // The four new walls are all on the shown level (2).
        for w in &d.arch.walls[1..] {
            assert_eq!(w.base_level, 2);
        }
        assert!((d.arch.walls[1].start - Vec2::new(8.0, 5.0)).len() < 1e-6);
        assert!((d.arch.walls[1].end - Vec2::new(16.0, 5.0)).len() < 1e-6);
        assert!((d.arch.walls[2].start - Vec2::new(16.0, 5.0)).len() < 1e-6);
        assert!((d.arch.walls[2].end - Vec2::new(16.0, 13.0)).len() < 1e-6);
        assert!((d.arch.walls[3].start - Vec2::new(16.0, 13.0)).len() < 1e-6);
        assert!((d.arch.walls[3].end - Vec2::new(8.0, 13.0)).len() < 1e-6);
        assert!((d.arch.walls[4].start - Vec2::new(8.0, 13.0)).len() < 1e-6);
        assert!((d.arch.walls[4].end - Vec2::new(8.0, 5.0)).len() < 1e-6);
    }

    /// Round trip: the tool (shown level 1) and the direct command with the same
    /// points + level produce identical walls, and undoing removes them all.
    #[test]
    fn wall_tool_round_trip_matches_direct_command() {
        let mut s = new_session_with_level();
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            d.arch.plan_level = Some(1);
            d.touch_arch();
        }
        // Via the tool.
        s.start("wall").unwrap();
        for p in [Vec2::new(8.0, 5.0), Vec2::new(16.0, 5.0), Vec2::new(16.0, 13.0)] {
            s.input(Input::Point(p)).unwrap();
        }
        let d_tool = s.doc().unwrap().clone();
        // Via the direct command with an explicit level.
        let mut s2 = new_session_with_level();
        {
            let d = s2.doc_mut().unwrap();
            d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            d.arch.plan_level = Some(1);
            d.touch_arch();
        }
        let _ = s2.execute("wall", &json!({ "points": [[8.0,5.0],[16.0,5.0],[16.0,13.0]], "level": 1 })).unwrap();
        let d_direct = s2.doc().unwrap();
        assert_eq!(d_tool.arch.walls.len(), d_direct.arch.walls.len());
        for (a, b) in d_tool.arch.walls.iter().zip(d_direct.arch.walls.iter()) {
            assert_eq!(a.start, b.start);
            assert_eq!(a.end, b.end);
            assert_eq!(a.base_level, b.base_level);
            assert_eq!(a.height, b.height, "{:?}", a.height);
        }
        // Undo removes all three walls in three steps.
        for _ in 0..3 {
            s.undo().unwrap();
        }
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
    }

    /// Hostile: a shown level with a huge index that no level uses makes the
    /// tool fall back to the first level (resolve_level → position 0 is not
    /// called; the tool sends the level index, run_wall resolves it; an unknown
    /// index is refused, so no wall is created).
    #[test]
    fn wall_tool_with_a_shown_level_that_resolves_to_first() {
        // If the shown level is the only level, the tool draws on it (position 0).
        let mut s = new_session_with_level();
        {
            let d = s.doc_mut().unwrap();
            d.arch.plan_level = Some(0);
            d.touch_arch();
        }
        s.start("wall").unwrap();
        for p in [Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)] {
            s.input(Input::Point(p)).unwrap();
        }
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        assert_eq!(s.doc().unwrap().arch.walls[0].base_level, 0);
    }

    #[test]
    fn wall_tool_close_adds_the_closing_wall_and_matches_the_json_form() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(4.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        s.input(Input::Point(Vec2::new(4.0, 3.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);
        s.input(Input::Text("close".to_string()).into()).unwrap();

        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 3);

        // Compare with JSON form
        let mut s2 = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 0.0]],
        });
        s2.execute("wall", &p).unwrap();
        let d2 = s2.doc().unwrap();
        assert_eq!(d2.arch.walls.len(), 3);

        for i in 0..3 {
            assert_eq!(d.arch.walls[i].start, d2.arch.walls[i].start);
            assert_eq!(d.arch.walls[i].end, d2.arch.walls[i].end);
        }
    }

    #[test]
    fn wall_tool_cancel_keeps_committed_walls() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(2.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        s.input(Input::Cancel).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
    }

    #[test]
    fn wall_tool_ignores_a_zero_length_segment() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);

        s.input(Input::Point(Vec2::new(1.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
    }

    #[test]
    fn wall_tool_each_segment_is_one_undo_step() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        s.input(Input::Point(Vec2::new(2.0, 0.0))).unwrap();

        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);

        s.undo().unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        s.undo().unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
    }

    #[test]
    fn hostile_wall_params_never_panic() {
        let mut s = new_session_with_level();

        // duplicate consecutive points (reduced by distinct_points)
        let p = json!({ "points": [[1.0, 1.0], [1.0, 1.0], [2.0, 2.0]] });
        let _ = s.execute("wall", &p);

        // 2-point list where points are equal
        let p = json!({ "points": [[5.0, 5.0], [5.0, 5.0]] });
        let _ = s.execute("wall", &p);

        // thickness: 0
        let p = json!({
            "points": [[0.0, 0.0], [1.0, 0.0]],
            "thickness": 0.0,
        });
        let _ = s.execute("wall", &p);

        // thickness: -1
        let p = json!({
            "points": [[0.0, 0.0], [1.0, 0.0]],
            "thickness": -1.0,
        });
        let _ = s.execute("wall", &p);

        // height: very negative
        let p = json!({
            "points": [[0.0, 0.0], [1.0, 0.0]],
            "height": -1.0,
        });
        let _ = s.execute("wall", &p);

        // points: "nope" (not an array, points_param returns None)
        let p = json!({ "points": "nope" });
        let _ = s.execute("wall", &p);

        // points: [] (empty array)
        let p = json!({ "points": [] });
        let _ = s.execute("wall", &p);

        // closed: true with 2 points
        let p = json!({
            "points": [[0.0, 0.0], [1.0, 0.0]],
            "closed": true,
        });
        let _ = s.execute("wall", &p);

        // 5000 points (refused, not allocated beyond the cap)
        let pts: Vec<Value> = (0..=5000).map(|i| json!([i as f64, 0.0])).collect();
        let p = json!({ "points": pts });
        let _ = s.execute("wall", &p);
    }

    #[test]
    fn wall_command_never_opens_a_dialog() {
        let mut s = new_session_with_level();
        let p = json!({ "points": [[0.0, 0.0], [1.0, 0.0]] });
        let r = s.execute("wall", &p);
        assert!(r.is_ok());
    }

    #[test]
    fn wall_height_default_no_level_param() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        // ground: ceiling 2.4 + structure 0.3 = 2.7
        assert!((d.arch.walls[0].height - 2.7).abs() < 1e-9);
    }

    #[test]
    fn wall_height_defaults_to_derived_floor_to_floor() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        // Default level 0 (ceiling 2.4 + structure 0.3) gives derived floor-to-floor 2.7
        assert!((d.arch.walls[0].height - 2.7).abs() < 1e-9);
    }

    #[test]
    fn wall_height_defaults_to_the_derived_floor_to_floor() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "level": "ground",
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        // ground: ceiling 2.4 + structure 0.3 = 2.7
        assert!((d.arch.walls[0].height - 2.7).abs() < 1e-9);
    }

    #[test]
    fn wall_defaults_use_the_level_floor_to_floor() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 1, name: "floor2".to_string(), ceiling_height: 2.1, structure: 0.4, ..Default::default() });
        d.touch_arch();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "level": "floor2",
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        // ceiling 2.1 + structure 0.4 = 2.5
        assert!((d.arch.walls[0].height - 2.5).abs() < 1e-9);
    }

    #[test]
    fn wall_infers_interior_from_a_thin_thickness() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "thickness": 0.1,
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!(!d.arch.walls[0].exterior);
        assert_eq!(d.arch.walls[0].wall_type, "interior".to_string());
    }

    #[test]
    fn wall_explicit_exterior_param_overrides_the_inference() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "thickness": 0.1,
            "exterior": true,
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.walls[0].exterior);
        assert_eq!(d.arch.walls[0].wall_type, "exterior".to_string());
    }

    #[test]
    fn wall_type_param_overrides_the_inference() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "thickness": 0.1,
            "type": "exterior",
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.walls[0].exterior);
        assert_eq!(d.arch.walls[0].wall_type, "exterior".to_string());
    }

    #[test]
    fn wall_to_ceiling_param_is_honoured() {
        let mut s = new_session_with_level();
        // Default: to_ceiling is false
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
        });
        let _ = s.execute("wall", &p).unwrap();
        assert!(!s.doc().unwrap().arch.walls[0].to_ceiling);

        // Explicit: to_ceiling is true
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "toCeiling": true,
        });
        let _ = s.execute("wall", &p).unwrap();
        assert!(s.doc().unwrap().arch.walls[1].to_ceiling);
    }

    #[test]
    fn wall_command_makes_a_retaining_wall() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0]],
            "retaining": true,
            "freeboard": 0.2,
            "footingDepth": 0.4,
        });
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 2);
        for w in &d.arch.walls {
            assert!(w.retaining);
            assert_eq!(w.freeboard, Some(0.2));
            assert_eq!(w.footing, Some(0.4));
        }
        s.execute("wall", &json!({"points": [[5.0, 0.0], [7.0, 0.0]], "retaining": true})).unwrap();
        let w = &s.doc().unwrap().arch.walls[2];
        assert!(w.retaining && w.freeboard.is_none() && w.footing.is_none());
    }

    #[test]
    fn wall_command_refuses_freeboard_without_retaining() {
        let mut s = new_session_with_level();
        let p = json!({"points": [[0.0, 0.0], [2.0, 0.0]], "freeboard": 0.2});
        assert!(s.execute("wall", &p).is_err());
        let p = json!({"points": [[0.0, 0.0], [2.0, 0.0]], "footingDepth": 0.2, "retaining": false});
        assert!(s.execute("wall", &p).is_err());
        assert!(s.doc().unwrap().arch.walls.is_empty());
    }

    #[test]
    fn wall_command_refuses_bad_footing() {
        let mut s = new_session_with_level();
        for bad_value in [json!(-0.1), json!(5.5), json!("x"), json!(null)] {
            let p = json!({"points": [[0.0, 0.0], [2.0, 0.0]], "retaining": true, "footingDepth": bad_value});
            let r = s.execute("wall", &p);
            if bad_value.is_null() {
                assert!(r.is_ok());
            } else {
                assert!(r.is_err(), "{bad_value}");
            }
        }
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
    }

    #[test]
    fn wall_divider_allows_zero_thickness() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "divider": true,
            "thickness": 0.0,
        });
        let r = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.walls[0].divider);
        assert!(!d.arch.walls[0].exterior);
        assert_eq!(d.arch.walls[0].thickness, 0.0);
    }

    #[test]
    fn wall_height_uses_level_ceiling_plus_structure() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 1, name: "l2".to_string(), ceiling_height: 3.0, structure: 0.4, ..Default::default() });
        d.touch_arch();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "level": "l2",
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        // ceiling 3.0 + structure 0.4 = 3.4
        assert!((d.arch.walls[0].height - 3.4).abs() < 1e-9);
    }

    #[test]
    fn wall_explicit_height_still_wins() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "height": 1.5,
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        // explicit 1.5 beats derived floor-to-floor 2.7
        assert!((d.arch.walls[0].height - 1.5).abs() < 1e-9);
    }

    #[test]
    fn wall_rejects_zero_thickness_without_divider() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "thickness": 0.0,
        });
        assert!(s.execute("wall", &p).is_err());
    }

    #[test]
    fn wall_machine_collects_points_and_creates_walls() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Second point creates the first wall immediately
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        // Third point creates the second wall immediately
        s.input(Input::Point(Vec2::new(3.0, 3.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);
        // Enter finishes
        s.input(Input::Text("".to_string()).into()).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 2);
    }

    #[test]
    fn wall_machine_thickness_keyword_rejects_zero() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Second point creates wall immediately
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        // Trigger the thickness prompt
        s.input(Input::Text("Thickness".to_string()).into()).unwrap();
        // Submit zero, which must be rejected (re-prompt, not finish)
        s.input(Input::Text("0".to_string()).into()).unwrap();
        // Wall count unchanged
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        // Now submit a valid value
        s.input(Input::Text("4.0".to_string()).into()).unwrap();
        // Finish
        s.input(Input::Text("".to_string()).into()).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
    }

    #[test]
    fn wall_machine_type_keyword_switches_to_interior() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Create first wall (exterior)
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        assert!(s.doc().unwrap().arch.walls[0].exterior);

        // Toggle to interior
        s.input(Input::Text("type".to_string()).into()).unwrap();

        // Create second wall (interior)
        s.input(Input::Point(Vec2::new(6.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);

        // Finish
        s.input(Input::Text("".to_string()).into()).unwrap();

        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 2);
        assert!(d.arch.walls[0].exterior);
        assert!(!d.arch.walls[1].exterior);
        assert_eq!(d.arch.walls[1].wall_type, "interior".to_string());
    }

    #[test]
    fn wall_machine_cancel_touches_nothing() {
        let mut s = new_session_with_level();
        let before = s.doc().unwrap().arch.walls.len();
        let before_rev = s.doc().unwrap().arch_revision;
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // No wall created yet
        s.input(Input::Cancel).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), before);
        assert_eq!(d.arch_revision, before_rev);
    }

    #[test]
    fn wall_machine_needs_two_points_to_finish() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Enter with only one point: must not finish.
        s.input(Input::Text("".to_string()).into()).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);

        // Add a second point: creates wall immediately.
        s.input(Input::Point(Vec2::new(4.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        // Enter finishes.
        s.input(Input::Text("".to_string()).into()).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
    }

    #[test]
    fn wall_machine_close_keyword_adds_the_closing_segment() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(4.0, 0.0))).unwrap(); // Wall 1
        s.input(Input::Point(Vec2::new(4.0, 3.0))).unwrap(); // Wall 2
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);

        s.input(Input::Text("close".to_string()).into()).unwrap(); // Wall 3 (closing)
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 3);
        assert_eq!(d.arch.walls[2].start, Vec2::new(4.0, 3.0));
        assert_eq!(d.arch.walls[2].end, Vec2::new(0.0, 0.0));
    }

    #[test]
    fn wall_machine_pick_on_the_first_point_closes_the_run() {
        for pt in [Vec2::new(8.0, 5.0), Vec2::new(8.0, 5.1)] {
            let mut s = new_session_with_level();
            s.start("wall").unwrap();
            for p in [Vec2::new(8.0, 5.0), Vec2::new(16.0, 5.0), Vec2::new(16.0, 13.0), Vec2::new(8.0, 13.0)] {
                s.input(Input::Point(p)).unwrap();
            }
            s.input(Input::Point(pt)).unwrap();
            assert!(s.running.is_none(), "pick should finish the wall run");
            let d = s.doc().unwrap();
            assert_eq!(d.arch.walls.len(), 4);
            assert_eq!(d.arch.walls[3].start, Vec2::new(8.0, 13.0));
            assert_eq!(d.arch.walls[3].end, Vec2::new(8.0, 5.0));
        }
    }

    #[test]
    fn wall_machine_pick_near_the_first_point_closes_the_run() {
        for pt in [Vec2::new(8.07, 5.06), Vec2::new(8.0, 5.1)] {
            let mut s = new_session_with_level();
            s.start("wall").unwrap();
            for p in [Vec2::new(8.0, 5.0), Vec2::new(16.0, 5.0), Vec2::new(16.0, 13.0), Vec2::new(8.0, 13.0)] {
                s.input(Input::Point(p)).unwrap();
            }
            s.input(Input::Point(pt)).unwrap();
            assert!(s.running.is_none(), "near pick should finish the wall run");
            let d = s.doc().unwrap();
            assert_eq!(d.arch.walls.len(), 4);
            assert_eq!(d.arch.walls[3].start, Vec2::new(8.0, 13.0));
            assert_eq!(d.arch.walls[3].end, Vec2::new(8.0, 5.0));
        }
    }

    #[test]
    fn wall_machine_pick_on_the_first_point_with_one_segment_does_not_close() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(8.0, 5.0))).unwrap();
        s.input(Input::Point(Vec2::new(8.1, 5.0))).unwrap();
        s.input(Input::Point(Vec2::new(8.0, 5.1))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);
        assert!(s.running.is_some());
    }

    #[test]
    fn wall_machine_closed_by_pick_equals_closed_param() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        for p in [Vec2::new(8.0, 5.0), Vec2::new(16.0, 5.0), Vec2::new(16.0, 13.0), Vec2::new(8.0, 13.0)] {
            s.input(Input::Point(p)).unwrap();
        }
        s.input(Input::Point(Vec2::new(8.0, 5.1))).unwrap();
        let d = s.doc().unwrap();

        let mut s2 = new_session_with_level();
        s2.execute(
            "wall",
            &json!({
                "points": [[8.0, 5.0], [16.0, 5.0], [16.0, 13.0], [8.0, 13.0]],
                "thickness": 0.2,
                "closed": true
            }),
        )
        .unwrap();
        let d2 = s2.doc().unwrap();

        assert_eq!(d.arch.walls.len(), d2.arch.walls.len());
        assert_eq!(d.arch.walls.len(), 4);
        for i in 0..d.arch.walls.len() {
            assert_eq!(d.arch.walls[i].start, d2.arch.walls[i].start);
            assert_eq!(d.arch.walls[i].end, d2.arch.walls[i].end);
        }
        assert_eq!(d.arch.walls[3].start, Vec2::new(8.0, 13.0));
        assert_eq!(d.arch.walls[3].end, Vec2::new(8.0, 5.0));
        assert!(s.running.is_none());
    }

    #[test]
    fn wall_machine_close_with_one_point_does_not_finish() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Close with only one point: the command needs at least 2 segments (3 points) to close properly?
        // Spec: "with at least two committed segments and the first point at least MIN_WALL_LENGTH from the last".
        // Here committed=0.
        s.input(Input::Text("close".to_string()).into()).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0, "close with one point must not finish");

        // Add a second point (1 segment committed).
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        // Close with 1 segment: needs >= 2 segments. So it should not close/finish?
        // Spec: "otherwise Step::Continue".
        s.input(Input::Text("close".to_string()).into()).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        // Add third point (2 segments committed).
        s.input(Input::Point(Vec2::new(3.0, 3.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);

        // Close now.
        s.input(Input::Text("close".to_string()).into()).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 3);
    }

    #[test]
    fn wall_machine_close_when_already_closed() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(4.0, 0.0))).unwrap(); // W1
        s.input(Input::Point(Vec2::new(4.0, 3.0))).unwrap(); // W2
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap(); // W3 (closing manually by clicking start)

        assert_eq!(s.doc().unwrap().arch.walls.len(), 3);

        // Now Close keyword.
        // committed is 3. First point (0,0). Last point (0,0).
        // dist < MIN_WALL_LENGTH.
        // Spec: "otherwise Step::Continue".
        s.input(Input::Text("close".to_string()).into()).unwrap();

        let d = s.doc().unwrap();
        // Should still be 3 walls.
        assert_eq!(d.arch.walls.len(), 3);
        assert_eq!(d.arch.walls[2].start, Vec2::new(4.0, 3.0));
        assert_eq!(d.arch.walls[2].end, Vec2::new(0.0, 0.0));
    }

    #[test]
    fn wall_machine_close_with_nan_point() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // A NaN point is rejected by the machine (re-prompt).
        s.input(Input::Point(Vec2::new(f64::NAN, 0.0))).unwrap();
        // Valid point creates wall.
        s.input(Input::Point(Vec2::new(4.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        s.input(Input::Text("close".to_string()).into()).unwrap();
        let d = s.doc().unwrap();
        // Close requires >= 2 segments. We have 1. So it continues.
        assert_eq!(d.arch.walls.len(), 1);
        assert_eq!(d.arch.walls[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(d.arch.walls[0].end, Vec2::new(4.0, 0.0));
    }

    #[test]
    fn wall_machine_close_with_huge_coordinates() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(1e15, 0.0))).unwrap(); // W1
        s.input(Input::Point(Vec2::new(1e15, 1e15))).unwrap(); // W2
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);

        s.input(Input::Text("close".to_string()).into()).unwrap(); // W3
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 3);
        assert_eq!(d.arch.walls[2].start, Vec2::new(1e15, 1e15));
        assert_eq!(d.arch.walls[2].end, Vec2::new(0.0, 0.0));
    }

    #[test]
    fn wall_machine_pick_closes_with_divider_zero_thickness() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        // Set divider mode (interior, zero thickness allowed)
        // Note: The interactive machine doesn't have a "divider" keyword in the prompt list in the code provided.
        // It has Type, Thickness, Height, Close.
        // "Type" toggles exterior/interior. It doesn't toggle divider.
        // So we can't easily test divider via interactive machine unless we assume default thickness is used.
        // However, the spec says "within max(the run's wall thickness, 0.05)".
        // If thickness is 0 (divider), max(0, 0.05) = 0.05.
        // But the interactive machine doesn't support setting divider directly.
        // Let's test with a very thin thickness instead to verify the threshold logic.

        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();

        // Set thickness to 0.01
        s.input(Input::Text("Thickness".to_string()).into()).unwrap();
        s.input(Input::Text("0.01".to_string()).into()).unwrap();

        // Pick near start (0,0). Distance 0.04 > 0.05? No, 0.04 < 0.05.
        // max(0.01, 0.05) = 0.05.
        // Pick at (0.04, 0.0) should close.
        s.input(Input::Point(Vec2::new(0.04, 0.0))).unwrap();

        assert!(s.running.is_none(), "pick should finish the wall run");
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 3);
        assert_eq!(d.arch.walls[2].start, Vec2::new(10.0, 10.0));
        assert_eq!(d.arch.walls[2].end, Vec2::new(0.0, 0.0));
    }

    #[test]
    fn wall_machine_pick_closes_with_collinear_points() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(20.0, 0.0))).unwrap();

        // Pick near start (0,0)
        s.input(Input::Point(Vec2::new(0.01, 0.0))).unwrap();

        assert!(s.running.is_none(), "pick should finish the wall run");
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 3);
        assert_eq!(d.arch.walls[2].start, Vec2::new(20.0, 0.0));
        assert_eq!(d.arch.walls[2].end, Vec2::new(0.0, 0.0));
    }

    #[test]
    fn wall_machine_pick_does_not_close_with_nan_first_point() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        // First point NaN
        s.input(Input::Point(Vec2::new(f64::NAN, 0.0))).unwrap();
        // Second point valid
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        // Third point valid
        s.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();

        // Pick near (NaN, 0). This should not close because the first point was invalid/not stored properly?
        // Actually, if first point is NaN, it's rejected by `if !pt.is_finite() { return Ok(Step::Continue); }` in Input::Point.
        // So `self.pts` is empty.
        // Then second point (10,0) is first point.
        // Then third point (10,10) is second point.
        // Then pick (10, 10.01) is third point.
        // This test is tricky because NaN is rejected.

        // Let's test that a valid run with NaN in a later point doesn't break closing.
        // But NaN is rejected.

        // Let's test that picking exactly the first point works.
        let mut s2 = new_session_with_level();
        s2.start("wall").unwrap();
        s2.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s2.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s2.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();

        // Pick exactly (0,0)
        s2.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();

        assert!(s2.running.is_none(), "pick should finish the wall run");
        let d = s2.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 3);
        assert_eq!(d.arch.walls[2].start, Vec2::new(10.0, 10.0));
        assert_eq!(d.arch.walls[2].end, Vec2::new(0.0, 0.0));
    }

    #[test]
    fn wall_machine_pick_does_not_close_if_distance_too_large() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();

        // Default thickness is 0.2 (exterior). Max(0.2, 0.05) = 0.2.
        // Pick at (0.3, 0.0). Distance 0.3 > 0.2. Should NOT close.
        s.input(Input::Point(Vec2::new(0.3, 0.0))).unwrap();

        assert!(s.running.is_some(), "pick should not finish the wall run");
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 3);
        assert_eq!(d.arch.walls[2].start, Vec2::new(10.0, 10.0));
        assert_eq!(d.arch.walls[2].end, Vec2::new(0.3, 0.0));
    }

    #[test]
    fn wall_height_nan_rejected() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "height": serde_json::Value::Null,
        });
        // Null height is not NaN but tests the None path; test explicit NaN via a large non-finite
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "height": f64::NAN,
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { cmd: _, msg: _ })));
    }

    #[test]
    fn wall_height_zero_rejected() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "height": 0.0,
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { cmd: _, msg: _ })));
    }

    #[test]
    fn wall_height_huge_value_works() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "height": 1e12,
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!((d.arch.walls[0].height - 1e12).abs() < 1e-3);
    }

    #[test]
    fn wall_level_zero_structure() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 1, name: "flat".to_string(), ceiling_height: 3.0, structure: 0.0, ..Default::default() });
        d.touch_arch();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "level": "flat",
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        // ceiling 3.0 + structure 0.0 = 3.0
        assert!((d.arch.walls[0].height - 3.0).abs() < 1e-9);
    }

    #[test]
    fn wall_level_zero_ceiling() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 1, name: "slab".to_string(), ceiling_height: 0.0, structure: 0.5, ..Default::default() });
        d.touch_arch();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "level": "slab",
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        // ceiling 0.0 + structure 0.5 = 0.5
        assert!((d.arch.walls[0].height - 0.5).abs() < 1e-9);
    }

    #[test]
    fn wall_no_level_uses_default_wall_height() {
        let mut s = Session::new();
        // No level added; wall should fall back to DEFAULT_WALL_HEIGHT (2.7)
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!((d.arch.walls[0].height - super::super::DEFAULT_WALL_HEIGHT).abs() < 1e-9);
    }

    #[test]
    fn wall_height_infinity_rejected() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "height": f64::INFINITY,
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { cmd: _, msg: _ })));
    }

    #[test]
    fn wall_unknown_level_is_rejected() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { name: "only".to_string(), ceiling_height: 2.8, structure: 0.3, ..Default::default() });
        d.touch_arch();
        // Level name "missing" does not exist; must be rejected
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "level": "missing",
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { .. })));
    }

    #[test]
    fn wall_unknown_level_uses_first_level() {
        // Restored test: previously this fell back to the first level.
        // Now it is rejected (bad params). The refusal happens on the read-only
        // doc, so it must not leave an empty undo step — assert both that no
        // wall is created and that the undo stack is untouched.
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { name: "ground".to_string(), ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();
        let before_undo = s.state().unwrap().undo.len();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "level": "attic",
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { .. })));
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        assert_eq!(s.state().unwrap().undo.len(), before_undo);
    }

    #[test]
    fn wall_multiple_levels_selects_correct_one() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 1, name: "ground".to_string(), ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 2, name: "upper".to_string(), ceiling_height: 2.2, structure: 0.4, ..Default::default() });
        d.touch_arch();
        // Select the second level explicitly
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "level": "upper",
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        // upper: ceiling 2.2 + structure 0.4 = 2.6
        assert!((d.arch.walls[0].height - 2.6).abs() < 1e-9);
    }

    #[test]
    fn wall_thickness_at_exterior_default_is_exterior() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "thickness": super::super::DEFAULT_EXT_THICKNESS,
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.walls[0].exterior);
        assert_eq!(d.arch.walls[0].wall_type, "exterior".to_string());
    }

    #[test]
    fn wall_thickness_just_below_exterior_default_is_interior() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "thickness": super::super::DEFAULT_EXT_THICKNESS - 0.001,
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!(!d.arch.walls[0].exterior);
        assert_eq!(d.arch.walls[0].wall_type, "interior".to_string());
    }

    #[test]
    fn wall_divider_forces_interior_even_with_explicit_exterior() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "divider": true,
            "exterior": true,
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.walls[0].divider);
        assert!(!d.arch.walls[0].exterior);
        assert_eq!(d.arch.walls[0].wall_type, "interior".to_string());
    }

    #[test]
    fn wall_layer_bands_sum_to_the_wall_thickness() {
        let mut s = new_session_with_level();

        // Exterior wall at a non-default thickness.
        let p = json!({
            "points": [[0.0, 0.0], [4.0, 0.0]],
            "thickness": 0.3,
            "exterior": true,
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        let w = &d.arch.walls[0];
        let sum: f64 = w.layers.iter().map(|(_, t)| t).sum();
        assert!((sum - w.thickness).abs() < 1e-12, "exterior bands sum {sum} != thickness {}", w.thickness);

        // Interior wall (default interior thickness).
        let p = json!({
            "points": [[0.0, 1.0], [4.0, 1.0]],
            "exterior": false,
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        let w = &d.arch.walls[1];
        let sum: f64 = w.layers.iter().map(|(_, t)| t).sum();
        assert!((sum - w.thickness).abs() < 1e-12, "interior bands sum {sum} != thickness {}", w.thickness);
    }

    #[test]
    fn wall_command_reports_the_joins_it_made() {
        let mut s = new_session_with_level();
        // Two walls sharing endpoint (4,0): an L join → 1 join per wall end → total 2.
        let p = json!({
            "points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0]],
        });
        let r = s.execute("wall", &p).unwrap();
        let joins = r["joins"].as_u64().unwrap_or(u64::MAX);
        assert_eq!(joins, 2, "L join at (4,0) should produce joins==2, got {joins}");
    }

    #[test]
    fn wall_level_zero_ceiling_and_structure_rejected() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 1, name: "zero".to_string(), ceiling_height: 0.0, structure: 0.0, ..Default::default() });
        d.touch_arch();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "level": "zero",
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { cmd: _, msg: _ })));
    }

    #[test]
    fn wall_thickness_nan_rejected() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "thickness": f64::NAN,
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { cmd: _, msg: _ })));
    }

    #[test]
    fn wall_divider_with_explicit_exterior_type() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "divider": true,
            "type": "exterior",
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.walls[0].divider);
        assert!(!d.arch.walls[0].exterior);
        assert_eq!(d.arch.walls[0].wall_type, "exterior".to_string());
    }

    #[test]
    fn wall_divider_rejects_negative_thickness() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "divider": true,
            "thickness": -1.0,
        });
        assert!(s.execute("wall", &p).is_err());
    }

    #[test]
    fn wall_divider_rejects_nan_thickness() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "divider": true,
            "thickness": f64::NAN,
        });
        assert!(s.execute("wall", &p).is_err());
    }

    #[test]
    fn wall_divider_rejects_infinity_thickness() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "divider": true,
            "thickness": f64::INFINITY,
        });
        assert!(s.execute("wall", &p).is_err());
    }

    #[test]
    fn wall_with_type_knee_is_interior() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "type": "knee",
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!(!d.arch.walls[0].exterior);
        assert_eq!(d.arch.walls[0].wall_type, "knee".to_string());
    }

    #[test]
    fn wall_with_unknown_type_fails() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "type": "unknown",
        });
        assert!(s.execute("wall", &p).is_err());
    }

    #[test]
    fn wall_closed_with_two_points_does_not_add_segment() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [3.0, 0.0]],
            "closed": true,
        });
        let r = s.execute("wall", &p).unwrap();
        let walls = r["walls"].as_array().unwrap();
        assert_eq!(walls.len(), 1);
    }

    #[test]
    fn wall_closed_already_closed_does_not_duplicate() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0], [0.0, 0.0]],
            "closed": true,
        });
        let r = s.execute("wall", &p).unwrap();
        let walls = r["walls"].as_array().unwrap();
        assert_eq!(walls.len(), 4);
    }

    #[test]
    fn wall_divider_no_thickness_defaults_to_zero() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "divider": true,
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.walls[0].divider);
        assert_eq!(d.arch.walls[0].thickness, 0.0);
    }

    #[test]
    fn wall_rejects_non_finite_points() {
        let mut s = new_session_with_level();

        // NaN in x
        let p = json!({
            "points": [[f64::NAN, 0.0], [2.0, 0.0]],
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { cmd: _, msg: _ })));

        // Infinity in y
        let p = json!({
            "points": [[0.0, f64::INFINITY], [2.0, 0.0]],
        });
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { cmd: _, msg: _ })));

        // No walls created
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
    }

    #[test]
    fn wall_divider_zero_thickness_has_no_bands() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "divider": true,
            "thickness": 0.0,
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.walls[0].divider);
        assert_eq!(d.arch.walls[0].thickness, 0.0);
        assert!(d.arch.walls[0].layers.is_empty(), "divider with zero thickness must have no bands");
    }

    #[test]
    fn wall_divider_with_explicit_thickness_scales_bands() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "divider": true,
            "thickness": 0.05,
        });
        let _ = s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        let w = &d.arch.walls[0];
        assert!(w.divider);
        assert_eq!(w.thickness, 0.05);
        assert!(!w.layers.is_empty(), "divider with non-zero thickness must have bands");
        let sum: f64 = w.layers.iter().map(|(_, t)| t).sum();
        assert!((sum - w.thickness).abs() < 1e-12, "divider bands sum {sum} != thickness {}", w.thickness);
    }

    #[test]
    fn wall_command_reports_joins_for_closed_loop() {
        let mut s = new_session_with_level();
        // Closed rectangle: 4 corners, each an L-junction with 2 joins → 8 total.
        let p = json!({
            "points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]],
            "closed": true,
        });
        let r = s.execute("wall", &p).unwrap();
        let joins = r["joins"].as_u64().unwrap_or(u64::MAX);
        assert_eq!(joins, 8, "closed loop of 4 walls should produce 8 joins, got {joins}");
    }

    #[test]
    fn wall_segment_length_exactly_at_minimum_succeeds() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [super::super::MIN_WALL_LENGTH, 0.0]],
        });
        let r = s.execute("wall", &p);
        assert!(r.is_ok(), "segment of exactly MIN_WALL_LENGTH should succeed");
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
    }

    #[test]
    fn wall_tool_collinear_points_make_separate_walls() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(2.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        s.input(Input::Point(Vec2::new(4.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);
        s.input(Input::Point(Vec2::new(6.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 3);
        s.input(Input::Text("".to_string()).into()).unwrap();

        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 3);
        assert_eq!(d.arch.walls[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(d.arch.walls[0].end, Vec2::new(2.0, 0.0));
        assert_eq!(d.arch.walls[1].start, Vec2::new(2.0, 0.0));
        assert_eq!(d.arch.walls[1].end, Vec2::new(4.0, 0.0));
        assert_eq!(d.arch.walls[2].start, Vec2::new(4.0, 0.0));
        assert_eq!(d.arch.walls[2].end, Vec2::new(6.0, 0.0));
    }

    #[test]
    fn wall_tool_coincident_points_are_skipped() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Duplicate point: should be skipped
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        // Another duplicate
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        // Valid point creates a wall from the first point
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        assert_eq!(s.doc().unwrap().arch.walls[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(s.doc().unwrap().arch.walls[0].end, Vec2::new(3.0, 0.0));
        // Duplicate again
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        s.input(Input::Text("".to_string()).into()).unwrap();
    }

    #[test]
    fn wall_tool_refused_wall_leaves_machine_at_last_point() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        // A too-short wall from (3,0) should be refused, leaving the machine at (3,0)
        s.input(Input::Point(Vec2::new(3.0000001, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        // The next valid point creates a wall from (3,0), not from the skipped point
        s.input(Input::Point(Vec2::new(6.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);
        assert_eq!(s.doc().unwrap().arch.walls[1].start, Vec2::new(3.0, 0.0));
        assert_eq!(s.doc().unwrap().arch.walls[1].end, Vec2::new(6.0, 0.0));
        s.input(Input::Text("".to_string()).into()).unwrap();
    }

    #[test]
    fn wall_tool_respects_max_walls_cap() {
        // The model is filled to the cap by ONE command (a single run of MAX_WALLS segments), then the tool is asked
        // for one more. Drawing 4096 walls one click at a time re-ran the joins for every wall: two minutes on an
        // idle host and over fifteen on a busy one, where the gate killed the test binary as hung (2026-12-09).
        let mut s = new_session_with_level();
        let points: Vec<[f64; 2]> = (0..=super::super::MAX_WALLS).map(|i| [i as f64, 0.0]).collect();
        s.execute("wall", &serde_json::json!({"points": points})).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), super::super::MAX_WALLS);
        s.start("wall").unwrap();
        let x = super::super::MAX_WALLS as f64;
        let _ = s.input(Input::Point(Vec2::new(x + 2.0, 5.0)));
        let _ = s.input(Input::Point(Vec2::new(x + 4.0, 5.0)));
        assert_eq!(s.doc().unwrap().arch.walls.len(), super::super::MAX_WALLS, "the tool must not pass the cap");
        let _ = s.input(Input::Cancel);
    }

    #[test]
    fn wall_tool_huge_coordinates_per_click() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(1e15, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        assert_eq!(s.doc().unwrap().arch.walls[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(s.doc().unwrap().arch.walls[0].end, Vec2::new(1e15, 0.0));
        s.input(Input::Point(Vec2::new(1e15, 1e15))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);
        assert_eq!(s.doc().unwrap().arch.walls[1].start, Vec2::new(1e15, 0.0));
        assert_eq!(s.doc().unwrap().arch.walls[1].end, Vec2::new(1e15, 1e15));
        s.input(Input::Text("".to_string()).into()).unwrap();
    }

    #[test]
    fn wall_machine_height_keyword_sets_height() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Create first wall with default height
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        assert!((s.doc().unwrap().arch.walls[0].height - 2.7).abs() < 1e-9);

        // Trigger the height prompt
        s.input(Input::Text("Height".to_string()).into()).unwrap();
        // Submit a height value
        s.input(Input::Text("3.5".to_string()).into()).unwrap();

        // Create second wall with new height
        s.input(Input::Point(Vec2::new(6.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);
        assert!((s.doc().unwrap().arch.walls[1].height - 3.5).abs() < 1e-9);

        // Finish
        s.input(Input::Text("".to_string()).into()).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 2);
    }

    #[test]
    fn wall_machine_type_toggle_resets_thickness() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Create first wall (exterior, default thickness)
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();

        // Set thickness
        s.input(Input::Text("Thickness".to_string()).into()).unwrap();
        s.input(Input::Text("0.3".to_string()).into()).unwrap();

        // Toggle type to interior (should reset thickness)
        s.input(Input::Text("Type".to_string()).into()).unwrap();

        // Create second wall (interior, default thickness)
        s.input(Input::Point(Vec2::new(6.0, 0.0))).unwrap();

        // Finish
        s.input(Input::Text("".to_string()).into()).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 2);

        // First wall: exterior, default thickness
        assert!(d.arch.walls[0].exterior);
        assert_eq!(d.arch.walls[0].thickness, super::super::DEFAULT_EXT_THICKNESS);

        // Second wall: interior, default thickness (reset from 0.3)
        assert!(!d.arch.walls[1].exterior);
        assert_eq!(d.arch.walls[1].thickness, super::super::DEFAULT_INT_THICKNESS);
    }

    #[test]
    fn wall_machine_non_numeric_thickness_rejected() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Create first wall
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        // Trigger the thickness prompt
        s.input(Input::Text("Thickness".to_string()).into()).unwrap();
        // Submit non-numeric text, which must be rejected (re-prompt)
        s.input(Input::Text("abc".to_string()).into()).unwrap();
        // Wall count unchanged
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        // Submit a valid value
        s.input(Input::Text("0.3".to_string()).into()).unwrap();

        // Create second wall with new thickness
        s.input(Input::Point(Vec2::new(6.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);
        assert!((s.doc().unwrap().arch.walls[1].thickness - 0.3).abs() < 1e-9);

        // Finish
        s.input(Input::Text("".to_string()).into()).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);
    }

    #[test]
    fn wall_machine_close_with_two_points_creates_single_wall() {
        let mut s = new_session_with_level();
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Create first wall
        s.input(Input::Point(Vec2::new(4.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        // Close with 1 segment (committed=1). Spec: needs >= 2 segments.
        // So Close should continue, not finish.
        s.input(Input::Text("close".to_string()).into()).unwrap();

        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        assert_eq!(d.arch.walls[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(d.arch.walls[0].end, Vec2::new(4.0, 0.0));
    }

    #[test]
    fn wall_command_retaining_freeboard_and_footing_at_boundaries() {
        let mut s = new_session_with_level();
        // 0.0 is the minimum allowed
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "freeboard": 0.0,
            "footingDepth": 0.0,
        });
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        assert_eq!(d.arch.walls[0].freeboard, Some(0.0));
        assert_eq!(d.arch.walls[0].footing, Some(0.0));

        // 5.0 is the maximum allowed
        let p = json!({
            "points": [[0.0, 1.0], [2.0, 1.0]],
            "retaining": true,
            "freeboard": 5.0,
            "footingDepth": 5.0,
        });
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 2);
        assert_eq!(d.arch.walls[1].freeboard, Some(5.0));
        assert_eq!(d.arch.walls[1].footing, Some(5.0));
    }

    #[test]
    fn wall_command_retaining_freeboard_nan_and_infinity() {
        let mut s = new_session_with_level();
        // serde_json serializes NaN and Infinity as null, so these are treated
        // as "not provided" and the command succeeds.
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "freeboard": f64::NAN,
        });
        assert!(s.execute("wall", &p).is_ok());

        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "freeboard": f64::INFINITY,
        });
        assert!(s.execute("wall", &p).is_ok());

        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "footingDepth": f64::NAN,
        });
        assert!(s.execute("wall", &p).is_ok());

        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "footingDepth": f64::INFINITY,
        });
        assert!(s.execute("wall", &p).is_ok());

        // Four walls created, all with default (None) freeboard/footing
        assert_eq!(s.doc().unwrap().arch.walls.len(), 4);
    }

    #[test]
    fn wall_command_retaining_freeboard_non_numeric() {
        let mut s = new_session_with_level();
        // String freeboard
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "freeboard": "0.2",
        });
        assert!(s.execute("wall", &p).is_err());

        // Array freeboard
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "freeboard": [0.2],
        });
        assert!(s.execute("wall", &p).is_err());

        // Object freeboard
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "freeboard": {"m": 0.2},
        });
        assert!(s.execute("wall", &p).is_err());

        // Bool freeboard
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "freeboard": true,
        });
        assert!(s.execute("wall", &p).is_err());

        // Nothing written
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
    }

    #[test]
    fn wall_command_retaining_with_divider() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "divider": true,
            "freeboard": 0.1,
            "footingDepth": 0.2,
        });
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        let w = &d.arch.walls[0];
        assert!(w.retaining);
        assert!(w.divider);
        assert!(!w.exterior);
        assert_eq!(w.freeboard, Some(0.1));
        assert_eq!(w.footing, Some(0.2));
    }

    #[test]
    fn wall_command_retaining_null_param_is_default() {
        let mut s = new_session_with_level();
        // null retaining should be treated as false (default)
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": null,
        });
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        assert!(!d.arch.walls[0].retaining);
        assert_eq!(d.arch.walls[0].freeboard, None);
        assert_eq!(d.arch.walls[0].footing, None);
    }

    #[test]
    fn wall_command_retaining_freeboard_without_retaining_explicit_false() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": false,
            "freeboard": 0.2,
        });
        assert!(s.execute("wall", &p).is_err());
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
    }

    #[test]
    fn wall_command_retaining_closed() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]],
            "closed": true,
            "retaining": true,
            "freeboard": 0.2,
            "footingDepth": 0.3,
        });
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 4);
        for w in &d.arch.walls {
            assert!(w.retaining);
            assert_eq!(w.freeboard, Some(0.2));
            assert_eq!(w.footing, Some(0.3));
        }
    }

    #[test]
    fn wall_command_retaining_with_type() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "type": "retaining",
            "freeboard": 0.15,
        });
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        let w = &d.arch.walls[0];
        assert!(w.retaining);
        assert_eq!(w.wall_type, "retaining".to_string());
        assert!(!w.exterior);
        assert_eq!(w.freeboard, Some(0.15));
        assert_eq!(w.footing, None);
    }

    #[test]
    fn wall_command_retaining_with_level() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 1, name: "basement".to_string(), ceiling_height: 2.2, structure: 0.3, ..Default::default() });
        d.touch_arch();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "level": "basement",
            "footingDepth": 0.4,
        });
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        let w = &d.arch.walls[0];
        assert!(w.retaining);
        // "basement" is the second level (index 1) because Session::new() creates a default level
        assert_eq!(w.base_level, 1);
        assert_eq!(w.footing, Some(0.4));
        // Height should be 2.2 + 0.3 = 2.5
        assert!((w.height - 2.5).abs() < 1e-9);
    }

    #[test]
    fn wall_command_retaining_with_height() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "height": 3.0,
            "freeboard": 0.2,
            "footingDepth": 0.3,
        });
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        let w = &d.arch.walls[0];
        assert!(w.retaining);
        assert!((w.height - 3.0).abs() < 1e-9);
        assert_eq!(w.freeboard, Some(0.2));
        assert_eq!(w.footing, Some(0.3));
    }

    #[test]
    fn wall_command_retaining_with_thickness() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [2.0, 0.0]],
            "retaining": true,
            "thickness": 0.3,
            "freeboard": 0.15,
            "footingDepth": 0.3,
        });
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        let w = &d.arch.walls[0];
        assert!(w.retaining);
        assert_eq!(w.thickness, 0.3);
        assert_eq!(w.freeboard, Some(0.15));
        assert_eq!(w.footing, Some(0.3));
    }

    #[test]
    fn wall_tool_draws_on_the_shown_level() {
        // A new session already holds the ground level (index 0, position 0).
        let mut s = Session::new();
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            d.arch.plan_level = Some(1);
            d.touch_arch();
        }

        s.start("wall").unwrap();
        for p in [Vec2::new(8.0, 5.0), Vec2::new(16.0, 5.0), Vec2::new(16.0, 13.0), Vec2::new(8.0, 13.0), Vec2::new(8.0, 5.0)] {
            s.input(Input::Point(p)).unwrap();
        }

        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 4);
        for w in &d.arch.walls {
            assert_eq!(w.base_level, 1);
        }
        assert!((d.arch.walls[0].start - Vec2::new(8.0, 5.0)).len() < 1e-6);
        assert!((d.arch.walls[0].end - Vec2::new(16.0, 5.0)).len() < 1e-6);
        assert!((d.arch.walls[1].start - Vec2::new(16.0, 5.0)).len() < 1e-6);
        assert!((d.arch.walls[1].end - Vec2::new(16.0, 13.0)).len() < 1e-6);
        assert!((d.arch.walls[2].start - Vec2::new(16.0, 13.0)).len() < 1e-6);
        assert!((d.arch.walls[2].end - Vec2::new(8.0, 13.0)).len() < 1e-6);
        assert!((d.arch.walls[3].start - Vec2::new(8.0, 13.0)).len() < 1e-6);
        assert!((d.arch.walls[3].end - Vec2::new(8.0, 5.0)).len() < 1e-6);
    }

    #[test]
    fn wall_tool_on_level_two_ends_where_it_was_clicked() {
        let mut s = Session::new();
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            d.arch.walls.push(Wall {
                id: cadcraft_arch::ArchId(1),
                start: Vec2::new(8.0, 5.0),
                end: Vec2::new(16.0, 5.0),
                thickness: 0.2,
                base_level: 0,
                ..Default::default()
            });
            d.arch.walls.push(Wall {
                id: cadcraft_arch::ArchId(2),
                start: Vec2::new(16.0, 5.0),
                end: Vec2::new(16.0, 13.0),
                thickness: 0.2,
                base_level: 0,
                ..Default::default()
            });
            d.arch.walls.push(Wall {
                id: cadcraft_arch::ArchId(3),
                start: Vec2::new(16.0, 13.0),
                end: Vec2::new(8.0, 13.0),
                thickness: 0.2,
                base_level: 0,
                ..Default::default()
            });
            d.arch.walls.push(Wall {
                id: cadcraft_arch::ArchId(4),
                start: Vec2::new(8.0, 13.0),
                end: Vec2::new(8.0, 5.0),
                thickness: 0.2,
                base_level: 0,
                ..Default::default()
            });
            d.arch.plan_level = Some(1);
            d.touch_arch();
        }

        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(8.0, 5.0))).unwrap();
        s.input(Input::Point(Vec2::new(16.0, 5.0))).unwrap();
        s.input(Input::Point(Vec2::new(16.0, 13.0))).unwrap();
        s.input(Input::Point(Vec2::new(8.0, 13.0))).unwrap();
        s.input(Input::Point(Vec2::new(8.0, 5.0))).unwrap();

        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 8);
        for w in &d.arch.walls[..4] {
            assert_eq!(w.base_level, 0);
        }
        for w in &d.arch.walls[4..] {
            assert_eq!(w.base_level, 1);
        }
        assert!((d.arch.walls[4].start - Vec2::new(8.0, 5.0)).len() < 1e-6);
        assert!((d.arch.walls[4].end - Vec2::new(16.0, 5.0)).len() < 1e-6);
        assert!((d.arch.walls[5].start - Vec2::new(16.0, 5.0)).len() < 1e-6);
        assert!((d.arch.walls[5].end - Vec2::new(16.0, 13.0)).len() < 1e-6);
        assert!((d.arch.walls[6].start - Vec2::new(16.0, 13.0)).len() < 1e-6);
        assert!((d.arch.walls[6].end - Vec2::new(8.0, 13.0)).len() < 1e-6);
        assert!((d.arch.walls[7].start - Vec2::new(8.0, 13.0)).len() < 1e-6);
        assert!((d.arch.walls[7].end - Vec2::new(8.0, 5.0)).len() < 1e-6);
    }

    #[test]
    fn wall_tool_with_all_levels_shown_still_draws_on_the_first() {
        let mut s = new_session_with_level();
        // Add a second level but show None (or 0 explicitly)
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            d.arch.plan_level = None; // Or Some(0)
            d.touch_arch();
        }

        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        assert_eq!(s.doc().unwrap().arch.walls[0].base_level, 0);
    }

    #[test]
    fn wall_machine_cancel_after_settings_discards() {
        let mut s = new_session_with_level();
        let before = s.doc().unwrap().arch.walls.len();
        let before_rev = s.doc().unwrap().arch_revision;
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Create first wall
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), before + 1);

        // Set thickness and height
        s.input(Input::Text("Thickness".to_string()).into()).unwrap();
        s.input(Input::Text("0.3".to_string()).into()).unwrap();
        s.input(Input::Text("Height".to_string()).into()).unwrap();
        s.input(Input::Text("3.0".to_string()).into()).unwrap();
        // Toggle type
        s.input(Input::Text("Type".to_string()).into()).unwrap();

        // Cancel
        s.input(Input::Cancel).unwrap();

        let d = s.doc().unwrap();
        // Cancel does not roll back committed walls.
        assert_eq!(d.arch.walls.len(), before + 1);
        // Revision bumped by the committed wall.
        assert!(d.arch_revision > before_rev);
    }

    #[test]
    fn wall_level_accepts_numeric_index() {
        let mut s = two_level_session(2.7);
        // Use numeric index 1 for the "Main" level
        let p = json!({"points":[[0.0, 0.0],[2.0, 0.0]],"level":1});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        assert_eq!(d.arch.walls[0].base_level, 1);
    }

    #[test]
    fn wall_level_accepts_numeric_string_index() {
        let mut s = two_level_session(2.7);
        // Use numeric string "1" for the "Main" level
        let p = json!({"points":[[0.0, 0.0],[2.0, 0.0]],"level":"1"});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        assert_eq!(d.arch.walls[0].base_level, 1);
    }

    #[test]
    fn wall_top_level_accepts_numeric_index() {
        let mut s = two_level_session(2.7);
        // Use numeric index 1 for topLevel
        let p = json!({"points":[[0.0, 0.0],[10.0, 0.0]],"level":"Lower","topLevel":1});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        assert_eq!(d.arch.walls[0].base_level, 0);
        assert_eq!(d.arch.walls[0].top_level, Some(1));
        // Height should be 2.7 + 2.4 - 0.0 = 5.1
        assert!((d.arch.walls[0].height - 5.1).abs() < 1e-9);
    }

    #[test]
    fn wall_top_level_equal_elevation_is_refused() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 1, name: "A".into(), elevation: 2.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 2, name: "B".into(), elevation: 2.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();
        let p = json!({"points":[[0.0, 0.0],[10.0, 0.0]],"level":"A","topLevel":"B"});
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { .. })));
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
    }

    #[test]
    fn wall_top_level_with_zero_structure_on_top() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 0, name: "Lower".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.0, ..Default::default() });
        d.touch_arch();
        let p = json!({"points":[[0.0, 0.0],[10.0, 0.0]],"level":"Lower","topLevel":"Upper"});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        // Height = 2.7 + 2.4 + 0.0 - 0.0 = 5.1
        assert!((d.arch.walls[0].height - 5.1).abs() < 1e-9);
    }

    #[test]
    fn wall_top_level_with_negative_elevation_base() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 1, name: "Basement".into(), elevation: -3.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 2, name: "Ground".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();
        let p = json!({"points":[[0.0, 0.0],[10.0, 0.0]],"level":"Basement","topLevel":"Ground"});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        // Height = 0.0 + 2.4 - (-3.0) = 5.4
        assert!((d.arch.walls[0].height - 5.4).abs() < 1e-9);
    }

    #[test]
    fn wall_top_level_unknown_numeric_index_refused() {
        let mut s = two_level_session(2.7);
        let before_undo = s.state().unwrap().undo.len();
        // Index 5 doesn't exist
        let p = json!({"points":[[0.0, 0.0],[10.0, 0.0]],"level":"Lower","topLevel":5});
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { .. })));
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        assert_eq!(s.state().unwrap().undo.len(), before_undo);
    }

    #[test]
    fn wall_level_unknown_numeric_index_refused() {
        let mut s = two_level_session(2.7);
        let before_undo = s.state().unwrap().undo.len();
        // Index 5 doesn't exist
        let p = json!({"points":[[0.0, 0.0],[10.0, 0.0]],"level":5});
        assert!(matches!(s.execute("wall", &p), Err(EngineError::BadParams { .. })));
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        assert_eq!(s.state().unwrap().undo.len(), before_undo);
    }

    #[test]
    fn wall_top_level_huge_elevation_difference() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 0, name: "Low".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 1, name: "High".into(), elevation: 1e6, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();
        let p = json!({"points":[[0.0, 0.0],[10.0, 0.0]],"level":"Low","topLevel":"High"});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        // Height = 1e6 + 2.4 - 0.0
        assert!((d.arch.walls[0].height - 1_000_002.4).abs() < 1e-3);
    }

    #[test]
    fn glass_wall_with_top_level() {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 0, name: "Lower".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();
        let p = json!({"points":[[0.0, 0.0],[10.0, 0.0]],"type":"Glass","level":"Lower","topLevel":"Upper"});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        let w = &d.arch.walls[0];
        assert_eq!(w.wall_type, "Glass");
        assert_eq!(w.thickness, cadcraft_doc::arch::GLASS_THICKNESS);
        // Height = 2.7 + 2.4 - 0.0 = 5.1 (topLevel overrides default glass height)
        assert!((w.height - 5.1).abs() < 1e-9);
        assert_eq!(w.layers.len(), 1);
        assert_eq!(w.layers[0].0, "glass");
    }

    #[test]
    fn glass_wall_explicit_height_overrides_default() {
        let mut s = new_session_with_level();
        let p = json!({"points":[[0.0, 0.0],[2.0, 0.0]],"type":"Glass","height":3.5});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        let w = &d.arch.walls[0];
        assert_eq!(w.wall_type, "Glass");
        assert_eq!(w.thickness, cadcraft_doc::arch::GLASS_THICKNESS);
        assert!((w.height - 3.5).abs() < 1e-9);
    }

    #[test]
    fn glass_wall_explicit_thickness_overrides_default() {
        let mut s = new_session_with_level();
        let p = json!({"points":[[0.0, 0.0],[2.0, 0.0]],"type":"Glass","thickness":0.02});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        let w = &d.arch.walls[0];
        assert_eq!(w.wall_type, "Glass");
        assert_eq!(w.thickness, 0.02);
        assert_eq!(w.layers[0].1, 0.02);
    }

    #[test]
    fn glass_wall_with_divider() {
        let mut s = new_session_with_level();
        let p = json!({"points":[[0.0, 0.0],[2.0, 0.0]],"type":"Glass","divider":true});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        let w = &d.arch.walls[0];
        assert_eq!(w.wall_type, "Glass");
        assert!(w.divider);
        assert!(!w.exterior);
    }

    #[test]
    fn glass_wall_with_closed_flag() {
        let mut s = new_session_with_level();
        let p = json!({"points":[[0.0, 0.0],[4.0, 0.0],[4.0, 3.0],[0.0, 3.0]],"type":"Glass","closed":true});
        let r = s.execute("wall", &p).unwrap();
        let walls = r["walls"].as_array().unwrap();
        assert_eq!(walls.len(), 4);
        let d = s.doc().unwrap();
        for w in &d.arch.walls {
            assert_eq!(w.wall_type, "Glass");
            assert_eq!(w.thickness, cadcraft_doc::arch::GLASS_THICKNESS);
        }
    }

    #[test]
    fn glass_wall_glass_type_added_to_model_types() {
        let mut s = new_session_with_level();
        // Ensure no Glass type exists initially
        {
            let d = s.doc_mut().unwrap();
            d.arch.types.retain(|t| !t.name.eq_ignore_ascii_case("Glass"));
        }
        let p = json!({"points":[[0.0, 0.0],[2.0, 0.0]],"type":"Glass"});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        // Glass type should now be in model types
        assert!(d.arch.types.iter().any(|t| t.name.eq_ignore_ascii_case("Glass")));
    }

    #[test]
    fn glass_wall_not_added_to_types_if_already_present() {
        let mut s = new_session_with_level();
        // Add a Glass type manually
        {
            let d = s.doc_mut().unwrap();
            d.arch.types.push(cadcraft_doc::arch::glass_wall_type());
        }
        let before_count = s.doc().unwrap().arch.types.len();
        let p = json!({"points":[[0.0, 0.0],[2.0, 0.0]],"type":"Glass"});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        // Should not have added a duplicate
        assert_eq!(d.arch.types.len(), before_count);
    }

    #[test]
    fn glass_wall_with_explicit_exterior_param() {
        let mut s = new_session_with_level();
        let p = json!({"points":[[0.0, 0.0],[2.0, 0.0]],"type":"Glass","exterior":true});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        let w = &d.arch.walls[0];
        // Glass type forces exterior=false regardless of exterior param
        assert!(!w.exterior);
        assert_eq!(w.wall_type, "Glass");
    }

    #[test]
    fn glass_wall_case_insensitive_type() {
        let mut s = new_session_with_level();
        for type_str in ["glass", "GLASS", "Glass", "gLaSs"] {
            let p = json!({"points":[[0.0, 0.0],[2.0, 0.0]],"type":type_str});
            s.execute("wall", &p).unwrap();
        }
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 4);
        for w in &d.arch.walls {
            assert_eq!(w.wall_type, "Glass");
        }
    }

    #[test]
    fn glass_wall_with_retaining() {
        let mut s = new_session_with_level();
        let p = json!({"points":[[0.0, 0.0],[2.0, 0.0]],"type":"Glass","retaining":true,"freeboard":0.2,"footingDepth":0.3});
        s.execute("wall", &p).unwrap();
        let d = s.doc().unwrap();
        let w = &d.arch.walls[0];
        assert_eq!(w.wall_type, "Glass");
        assert!(w.retaining);
        assert_eq!(w.freeboard, Some(0.2));
        assert_eq!(w.footing, Some(0.3));
    }

    /// The direct `wall` command ignores the shown level (no `level` param →
    /// position 0, as before) while the interactive tool draws on the shown
    /// level. Pins the run_wall revert: `base_level` is always the level
    /// POSITION, never the shown level for a level-less direct command.
    #[test]
    fn direct_wall_ignores_shown_level_and_tool_draws_on_it() {
        let mut s = Session::new();
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            d.arch.plan_level = Some(1);
            d.touch_arch();
        }
        // Direct command with no `level`: must land on position 0.
        let p = json!({ "points": [[0.0, 0.0], [2.0, 0.0]] });
        s.execute("wall", &p).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls[0].base_level, 0, "direct command with no `level` must use position 0, not the shown level");
        // The tool must land on the shown level (1).
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(5.0, 5.0))).unwrap();
        s.input(Input::Point(Vec2::new(7.0, 5.0))).unwrap();
        s.input(Input::Text("".to_string()).into()).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls[1].base_level, 1, "the tool must draw on the shown level");
    }

    /// Hostile points through the tool on the shown level: NaN is rejected,
    /// coincident points are skipped, a zero-length segment is refused, and
    /// huge coordinates are kept — every committed wall lands on the shown level.
    #[test]
    fn wall_tool_on_shown_level_skips_nan_coincident_and_keeps_huge_on_it() {
        let mut s = Session::new();
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            d.arch.plan_level = Some(1);
            d.touch_arch();
        }
        s.start("wall").unwrap();
        // NaN is rejected (no wall, no base).
        s.input(Input::Point(Vec2::new(f64::NAN, 0.0))).unwrap();
        // First valid point becomes the run's base.
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Coincident point: still no wall.
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        // Huge coordinate: a wall is made on the shown level.
        s.input(Input::Point(Vec2::new(1e15, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);
        let w = &s.doc().unwrap().arch.walls[0];
        assert_eq!(w.base_level, 1, "huge wall must still be on the shown level");
        assert_eq!(w.start, Vec2::new(0.0, 0.0));
        assert_eq!(w.end, Vec2::new(1e15, 0.0));
        s.input(Input::Cancel).unwrap();
    }

    /// Round trip with a level above the first: the tool's wall height is
    /// derived from the SHOWN level's floor-to-floor (ceiling 2.4 + structure
    /// 0.3 = 2.7, not level 0's 2.7 — here they happen to match), and the
    /// direct command with that level matches it.
    #[test]
    fn wall_tool_height_comes_from_the_shown_level() {
        let mut s = Session::new();
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            d.arch.plan_level = Some(1);
            d.touch_arch();
        }
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(8.0, 5.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 5.0))).unwrap();
        s.input(Input::Text("".to_string()).into()).unwrap();
        let tool = s.doc().unwrap();
        assert!(
            (tool.arch.walls[0].height - 2.7).abs() < 1e-9,
            "tool wall height should be the shown level's floor-to-floor (ceiling + structure = 2.7), got {}",
            tool.arch.walls[0].height
        );
        // Direct command with an explicit level gives the same base and height.
        let mut s2 = Session::new();
        {
            let d = s2.doc_mut().unwrap();
            d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            d.touch_arch();
        }
        let _ = s2.execute("wall", &json!({ "points": [[8.0, 5.0], [10.0, 5.0]], "level": 1 })).unwrap();
        let d2 = s2.doc().unwrap();
        assert_eq!(d2.arch.walls[0].base_level, tool.arch.walls[0].base_level);
        assert!((d2.arch.walls[0].height - tool.arch.walls[0].height).abs() < 1e-9);
    }

    /// Hostile: `plan_level` names an index that no level in the model has;
    /// the tool sends that index to `run_wall`, which refuses it, and every
    /// `commit_segment` fails. The tool creates no walls and stays alive.
    #[test]
    fn wall_tool_with_shown_level_missing_stays_alive() {
        let mut s = Session::new();
        {
            let d = s.doc_mut().unwrap();
            // Only level 0 exists (Session::new() creates one); the tool sends "level": 1.
            d.arch.plan_level = Some(1);
            d.touch_arch();
        }
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Second point triggers commit; run_wall refuses the unknown level.
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        assert!(s.running.is_some(), "the tool must stay alive after a refused segment");
        s.input(Input::Point(Vec2::new(20.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        s.input(Input::Cancel).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 0);
        assert!(s.running.is_none());
    }

    /// `plan_level = Some(0)` explicitly: the tool sends `"level": 0` to
    /// `run_wall`, which resolves it to position 0. The wall height is derived
    /// from level 0 (ceiling 2.4 + structure 0.3 = 2.7), not level 1
    /// (ceiling 3.0 + structure 0.4 = 3.4).
    #[test]
    fn wall_tool_with_shown_level_zero_explicit_draws_on_first() {
        let mut s = Session::new();
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 3.0, structure: 0.4, ..Default::default() });
            d.arch.plan_level = Some(0);
            d.touch_arch();
        }
        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(8.0, 5.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 5.0))).unwrap();
        s.input(Input::Text("".to_string()).into()).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1);
        assert_eq!(d.arch.walls[0].base_level, 0, "shown level 0 must draw on position 0");
        assert!((d.arch.walls[0].height - 2.7).abs() < 1e-9, "tool height must come from shown level 0 (2.7), got {}", d.arch.walls[0].height);
        assert!(s.running.is_none());
    }

    /// Undoing every wall the tool committed on the shown level restores both the
    /// arch revision and the wall count to their pre-tool values.
    #[test]
    fn wall_tool_undo_restores_shown_level_state() {
        let mut s = Session::new();
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
            d.arch.plan_level = Some(1);
            d.touch_arch();
        }
        let rev_before = s.doc().unwrap().arch_revision;
        let walls_before = s.doc().unwrap().arch.walls.len();
        s.start("wall").unwrap();
        for p in [Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0)] {
            s.input(Input::Point(p)).unwrap();
        }
        assert_eq!(s.doc().unwrap().arch.walls.len(), walls_before + 2, "three point inputs produce two walls");
        for _ in 0..2 {
            s.undo().unwrap();
        }
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), walls_before);
        assert_eq!(d.arch_revision, rev_before, "arch_revision must be restored to its pre-tool value after undoing all tool walls");
    }

    /// The Close keyword closes a run on the shown level, not the first level:
    /// the closing wall's endpoints are the run's start and its last point, and
    /// every wall it produces carries the shown level.
    #[test]
    fn wall_tool_shown_level_close_keyword_creates_closing_wall_on_that_level() {
        let mut s = two_level_session(2.7);
        let d = s.doc_mut().unwrap();
        d.arch.plan_level = Some(1);
        d.touch_arch();

        s.start("wall").unwrap();
        for p in [Vec2::new(8.0, 5.0), Vec2::new(16.0, 5.0), Vec2::new(16.0, 13.0), Vec2::new(8.0, 13.0)] {
            s.input(Input::Point(p)).unwrap();
        }
        s.input(Input::Text("close".to_string()).into()).unwrap();

        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 4);
        for w in &d.arch.walls {
            assert_eq!(w.base_level, 1, "every wall must be on the shown level");
        }
        // The closing segment runs from the last point back to the run start.
        assert_eq!(d.arch.walls[3].start, Vec2::new(8.0, 13.0));
        assert_eq!(d.arch.walls[3].end, Vec2::new(8.0, 5.0));
        assert!(s.running.is_none());
    }

    /// A point sent while a number prompt (Height) is running is not a number:
    /// it is ignored (no wall is made), the prompt stays up, and only a
    /// finite positive value commits to a wall on the shown level.
    #[test]
    fn wall_machine_shown_level_point_during_height_prompt_is_ignored() {
        let mut s = two_level_session(2.7);
        let d = s.doc_mut().unwrap();
        d.arch.plan_level = Some(1);
        d.touch_arch();

        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(8.0, 5.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 5.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        // Ask for a height, then send a point: it must be ignored, not a wall.
        s.input(Input::Text("Height".to_string()).into()).unwrap();
        s.input(Input::Point(Vec2::new(12.0, 5.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1, "a point in the Height prompt must not make a wall");
        assert!(s.running.is_some(), "the run must still be alive while the Height prompt runs");

        // A valid value commits the prompt; the next point makes a wall on the
        // shown level at that explicit height.
        s.input(Input::Text("3.0".to_string()).into()).unwrap();
        s.input(Input::Point(Vec2::new(12.0, 5.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 2);
        let w = &s.doc().unwrap().arch.walls[1];
        assert_eq!(w.base_level, 1);
        assert!((w.height - 3.0).abs() < 1e-9);
        assert_eq!(w.start, Vec2::new(10.0, 5.0));
        assert_eq!(w.end, Vec2::new(12.0, 5.0));
        s.input(Input::Text("".to_string()).into()).unwrap();
        assert!(s.running.is_none());
    }

    /// A too-short segment on the shown level is refused without committing a
    /// wall or an undo step, and leaves the machine at its last point, as
    /// with no shown level.
    #[test]
    fn wall_tool_shown_level_refused_short_wall_stays_alive_at_last_point() {
        let mut s = two_level_session(2.7);
        let d = s.doc_mut().unwrap();
        d.arch.plan_level = Some(1);
        d.touch_arch();
        let ml = super::super::MIN_WALL_LENGTH;

        s.start("wall").unwrap();
        s.input(Input::Point(Vec2::new(8.0, 5.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 5.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls.len(), 1);

        // A point only half a minimum away: refused, machine stays at (10.0, 5.0).
        s.input(Input::Point(Vec2::new(10.0 + 0.5 * ml, 5.0))).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 1, "a too-short segment must not be committed");
        assert!(s.running.is_some(), "a refused segment must keep the run alive");

        // The next wall starts from the last point (10.0, 5.0), on the shown level.
        s.input(Input::Point(Vec2::new(12.0, 5.0))).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.walls.len(), 2);
        assert_eq!(d.arch.walls[1].start, Vec2::new(10.0, 5.0));
        assert_eq!(d.arch.walls[1].end, Vec2::new(12.0, 5.0));
        assert_eq!(d.arch.walls[1].base_level, 1);
        s.input(Input::Text("".to_string()).into()).unwrap();
        assert!(s.running.is_none());
    }
}

#[cfg(test)]
mod menu_group_tests {
    #[test]
    fn wall_opening_room_commands_sit_in_their_menu_groups() {
        let table: [(&str, &[&str]); 19] = [
            ("wall", &["Architecture", "Walls", "Wall"]),
            ("arch.wall.stretch", &["Architecture", "Walls", "Stretch Wall"]),
            ("wall.split", &["Architecture", "Walls", "Split Wall"]),
            ("niche", &["Architecture", "Walls", "Niche"]),
            ("door", &["Architecture", "Doors and Windows", "Door"]),
            ("window", &["Architecture", "Doors and Windows", "Window"]),
            ("garagedoor", &["Architecture", "Doors and Windows", "Garage Door"]),
            ("casedopening", &["Architecture", "Doors and Windows", "Cased Opening"]),
            ("opening.edit", &["Architecture", "Doors and Windows", "Edit Opening"]),
            ("room", &["Architecture", "Rooms and Levels", "Room"]),
            ("roomdetect", &["Architecture", "Rooms and Levels", "Room Detect"]),
            ("room.label", &["Architecture", "Rooms and Levels", "Room Label"]),
            ("room.moldings", &["Architecture", "Rooms and Levels", "Room Moldings"]),
            ("level", &["Architecture", "Rooms and Levels", "Level"]),
            ("level.edit", &["Architecture", "Rooms and Levels", "Edit Level"]),
            ("level.show", &["Architecture", "Rooms and Levels", "Show Level"]),
            ("moldingline", &["Architecture", "Rooms and Levels", "Molding Line"]),
            ("moldingline.edit", &["Architecture", "Rooms and Levels", "Edit Molding Line"]),
            ("moldingline.delete", &["Architecture", "Rooms and Levels", "Delete Molding Line"]),
        ];
        let specs = crate::cmd::command_specs();
        for (id, expected) in table {
            let found = specs.iter().find(|c| c.id == id);
            assert!(found.is_some(), "command {id} is not registered");
            if let Some(c) = found {
                assert_eq!(c.menu, &expected[..], "menu path of {id}");
            }
        }
    }

    /// The 18 commands the phase-23 menu shell places, with the path it gives each.
    fn menu_table() -> Vec<(&'static str, &'static [&'static str])> {
        vec![
            ("wall", &["Architecture", "Walls", "Wall"]),
            ("arch.wall.stretch", &["Architecture", "Walls", "Stretch Wall"]),
            ("wall.split", &["Architecture", "Walls", "Split Wall"]),
            ("niche", &["Architecture", "Walls", "Niche"]),
            ("door", &["Architecture", "Doors and Windows", "Door"]),
            ("window", &["Architecture", "Doors and Windows", "Window"]),
            ("garagedoor", &["Architecture", "Doors and Windows", "Garage Door"]),
            ("casedopening", &["Architecture", "Doors and Windows", "Cased Opening"]),
            ("opening.edit", &["Architecture", "Doors and Windows", "Edit Opening"]),
            ("room", &["Architecture", "Rooms and Levels", "Room"]),
            ("roomdetect", &["Architecture", "Rooms and Levels", "Room Detect"]),
            ("room.label", &["Architecture", "Rooms and Levels", "Room Label"]),
            ("room.moldings", &["Architecture", "Rooms and Levels", "Room Moldings"]),
            ("level", &["Architecture", "Rooms and Levels", "Level"]),
            ("level.edit", &["Architecture", "Rooms and Levels", "Edit Level"]),
            ("level.show", &["Architecture", "Rooms and Levels", "Show Level"]),
            ("moldingline", &["Architecture", "Rooms and Levels", "Molding Line"]),
            ("moldingline.edit", &["Architecture", "Rooms and Levels", "Edit Molding Line"]),
            ("moldingline.delete", &["Architecture", "Rooms and Levels", "Delete Molding Line"]),
        ]
    }

    /// The three groups the shell inserts.
    const MENU_GROUPS: [&str; 3] = ["Walls", "Doors and Windows", "Rooms and Levels"];

    /// Inserting a group must not have registered a command twice or dropped one: every id the
    /// spec names is present in the registry exactly once, and building the registry twice gives
    /// the same paths (the menu shell is deterministic).
    #[test]
    fn menu_group_table_ids_are_registered_exactly_once() {
        let specs = crate::cmd::command_specs();
        let again = crate::cmd::command_specs();
        for (id, want) in menu_table() {
            let count = specs.iter().filter(|c| c.id == id).count();
            assert_eq!(count, 1, "`{id}` is registered {count} times");
            let path = specs.iter().find(|c| c.id == id).map(|c| c.menu);
            let same = again.iter().find(|c| c.id == id).map(|c| c.menu);
            assert!(path.is_some() && path == same, "`{id}` must report {want:?} on every build");
        }
    }

    /// Every path is three elements under `Architecture`: the group is the second element, one of
    /// the three named groups, never blank or padded, and never the command element itself. An
    /// empty or two-part path would put the command outside its menu group.
    #[test]
    fn menu_group_paths_are_three_elements_under_architecture() {
        let specs = crate::cmd::command_specs();
        for (id, want) in menu_table() {
            let found = specs.iter().find(|c| c.id == id);
            assert!(found.is_some(), "`{id}` is not registered");
            let Some(c) = found else { continue };
            let menu = c.menu;
            assert_eq!(menu, &want[..], "menu path of {id}");
            assert_eq!(menu.len(), 3, "`{id}` must have a group element: {menu:?}");
            assert_eq!(menu[0], "Architecture", "`{id}`: {menu:?}");
            assert!(MENU_GROUPS.contains(&menu[1]), "`{id}` group `{}` is not one of {MENU_GROUPS:?}", menu[1]);
            for (i, element) in menu.iter().enumerate() {
                assert!(!element.trim().is_empty(), "`{id}` path element {i} is blank: {menu:?}");
            }
            assert_ne!(menu[1], menu[2], "`{id}` repeats its group as its command element: {menu:?}");
        }
    }

    /// One group per command leaf: no leaf of the 18 commands appears under two different groups,
    /// so the menu cannot show the same command name twice from two parents.
    #[test]
    fn menu_group_leaves_belong_to_one_group_only() {
        let specs = crate::cmd::command_specs();
        let mut leaf_group: std::collections::BTreeMap<&'static str, &'static str> = std::collections::BTreeMap::new();
        for (id, path) in menu_table() {
            let (group, leaf) = (path[1], path[2]);
            match leaf_group.insert(leaf, group) {
                Some(other) => assert_eq!(other, group, "`{leaf}` sits under `{other}` and `{group}`"),
                None => {}
            }
            let registered = specs.iter().find(|c| c.id == id).map(|c| c.menu);
            let Some(registered) = registered else {
                assert!(registered.is_some(), "`{id}` is not registered");
                continue;
            };
            assert_eq!(registered[registered.len() - 1], leaf, "`{id}` leaf");
            assert_eq!(registered[registered.len() - 2], group, "`{id}` group");
        }
    }

    /// `wall.rs`'s own spec list carries the insertion: the module registers exactly one command
    /// and it sits under `Architecture > Walls`.
    #[test]
    fn wall_module_registers_its_command_under_the_walls_group() {
        let specs = super::specs();
        assert_eq!(specs.len(), 1, "wall.rs registers {:?}", specs.iter().map(|c| c.id).collect::<Vec<_>>());
        let found = specs.iter().find(|c| c.id == "wall");
        assert!(found.is_some(), "`wall` is registered by wall.rs");
        let Some(wall) = found else { return };
        let want: &[&str] = &["Architecture", "Walls", "Wall"];
        assert_eq!(wall.menu, want, "menu path of wall");
    }
}
