//! The `stair` command: lay out a stair flight between two levels.
//!
//! JSON parameters:
//!
//! - `start`: required, `[x, y]` — centre of the bottom nosing line.
//! - `direction`: required, degrees counter-clockwise from +x; stored in
//!   radians on the model.
//! - `width`: optional, metres; defaults to 1.0, must be finite in `(0, 5]`.
//! - `fromLevel` / `toLevel`: optional, a level name or its numeric index
//!   (index tried first, then name, like the `level` command). Absent (or
//!   null) means the first level / the last level; a present but unknown
//!   level is refused. They name the two levels the stair joins, in either
//!   order: the pair is ordered by elevation and the stored `from_level` is
//!   the lower, `to_level` the upper. Equal elevations (one level: a deck stair
//!   to grade) need an explicit `totalRise` and cut no well. `start` is
//!   the centre of the bottom nosing line on the lower level.
//! - `totalRise`: optional, metres; when present must be finite and positive and is
//!   used as given. When absent it is derived as `upper.elevation -
//!   lower.elevation`.
//! - `shape`: optional, `straight|l|u` (case-insensitive, default `straight`). `l` climbs to a
//!   landing, turns a quarter and climbs on; `u` turns a half and climbs back beside its first
//!   flight. The landing is as deep as the stair is wide (or as one tread, when that is more) and
//!   counts as one tread, so every riser stays the same height.
//! - `turn`: optional with `l` and `u`, `left|right` (default `left`), seen walking up.
//! - `risersToLanding`: optional with `l` and `u`, how many risers come before the landing, or `half` (the
//!   default; the odd one goes to the first flight). Refused when it leaves a flight without a
//!   tread: it is from 2 to the number of risers less 2.
//! - `arc`: optional, makes the flight follow a circle tangent to `direction` at `start`:
//!   `{"through": [x,y]}` (a point on the curve) or `{"radius": r}` (metres at the centre line,
//!   positive turns left). Treads are sectors with `treadDepth` measured on the centre line. Refused
//!   when the radius is not over half the width, the inner going is under `MIN_INNER_GOING`, the
//!   flight would nearly close on itself, or `shape` is not straight.
//! - `treadDepth` / `maxRiserHeight` / `minTreadDepth`: optional positive metres; default to
//!   `MIN_TREAD` / `MAX_RISER` / `MIN_TREAD`.
//!
//! A well is considered whenever the upper level is above the lower (never by
//! list index). Headroom is measured against the upper level's slab underside
//! (`upper.elevation - upper.structure`), with riser tops counted from the
//! lower level's elevation (the stair's base). When the upper
//! floor lacks `MIN_HEADROOM` clear of the flight, the stair's well becomes an
//! `Open Below` room on the upper level ringed by a guard railing that follows
//! the stair, and is cut as a hole into the upper room that contains it.
//!
//! - `openRisers` (bool), `stringers` (`two|center|none`), `undersideDepth`
//!   (metres in `[MIN_UNDERSIDE, MAX_UNDERSIDE]`), `railLeft` / `railRight`
//!   (`auto|on|off`), `planCutHeight` (metres in `[0.3, 3.0]`): optional detail; wrong
//!   types and out-of-range values are refused before anything is written.
//!
//! Returns `{"id":"s0","handle":"...","risers":n,"riserHeight":h,"run":r,
//! "well":bool,"openRisers":..,"stringers":..,"undersideDepth":..,"railLeft":..,
//! "railRight":..,"planCutHeight":..,"railings":[labels]}`, and for `l` and `u` also `"shape"`, `"turn"`,
//! `"risersToLanding"` and `"landing"` (its height above the lower level).
//!
//! `stair.edit` changes only the values given on an existing stair, as one undo step: the detail
//! values; `shape`, `turn` and `risersToLanding`; and the sizes `width`, `treadDepth`, `risers` or `maxRiserHeight`,
//! `totalRise`, `start` and `direction`. `risers` sets the count outright, `maxRiserHeight` or `totalRise` works it
//! out again. A shape or a size remakes the well, its hole, its room and its guard, and the side
//! railings. The levels the stair joins stay. `fit` works the risers out of the rise between the two
//! levels the stair joins, from its lower level's floor to the upper level's.

use super::level_ref::given_level;
use std::f64::consts::PI;

use cadcraft_arch::railing_auto::{RailHostRef, regenerate};
use cadcraft_arch::stair::{MAX_RISER, MIN_TREAD, check_arc, plan_stair, radius_through};
use cadcraft_arch::stair_layout::{MIN_TURN_RISERS, StairParts, risers_before_landing};
use cadcraft_arch::stair_well::fit_well;
use cadcraft_doc::arch::{MAX_UNDERSIDE, MIN_UNDERSIDE, RailSetting, RailingHost, Stair, StairShape, StairTurn, Stringers, stair_handle};
use cadcraft_doc::{ArchId, railing_label};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad, f64_or, f64_req, point_req, size_param};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{Result, Session};

/// Prompt accept: number or free text (a level index or name, or a measure).
const TEXT_OR_NUMBER: Accept = Accept { point: false, number: true, text: true, select: false, enter: true };

/// Command specs for the stair module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("stair", "Stair", run_stair)
            .menu(&["Architecture", "Stairs and Railings", "Stair"])
            .alias(&["st"])
            .interactive(|_| Ok(Box::new(StairM::default()))),
        CommandSpec::new("stair.edit", "Edit Stair", run_stair_edit).menu(&["Architecture", "Stairs and Railings", "Edit Stair"]),
    ]
}

/// Plan cut height limits (metres above the from-level floor).
const MIN_PLAN_CUT: f64 = 0.3;
const MAX_PLAN_CUT: f64 = 3.0;
/// The longest run of a stair's flights (metres).
const MAX_RUN: f64 = 1000.0;

/// The phase-17 detail values a `stair` or `stair.edit` call gave; `None` is absent.
#[derive(Default)]
struct Detail {
    open_risers: Option<bool>,
    stringers: Option<Stringers>,
    underside: Option<f64>,
    rail_left: Option<RailSetting>,
    rail_right: Option<RailSetting>,
    plan_cut: Option<f64>,
}

impl Detail {
    fn any(&self) -> bool {
        self.open_risers.is_some()
            || self.stringers.is_some()
            || self.underside.is_some()
            || self.rail_left.is_some()
            || self.rail_right.is_some()
            || self.plan_cut.is_some()
    }

    /// Parse and validate every detail key (null = absent); nothing is written.
    fn parse(cmd: &str, p: &Value) -> Result<Detail> {
        let present = |k: &str| p.get(k).filter(|v| !v.is_null());
        let name = |k: &str, what: &str| -> Result<Option<String>> {
            match present(k) {
                None => Ok(None),
                Some(Value::String(t)) => Ok(Some(t.clone())),
                Some(_) => Err(bad(cmd, format!("`{k}` must be a string ({what})"))),
            }
        };
        let ranged = |k: &str, lo: f64, hi: f64| -> Result<Option<f64>> {
            match present(k) {
                None => Ok(None),
                Some(v) => match v.as_f64().filter(|x| x.is_finite() && *x >= lo && *x <= hi) {
                    Some(x) => Ok(Some(x)),
                    None => Err(bad(cmd, format!("`{k}` must be a number in [{lo}, {hi}]"))),
                },
            }
        };
        let rail = |k: &str| -> Result<Option<RailSetting>> {
            match name(k, "auto, on or off")? {
                None => Ok(None),
                Some(t) => RailSetting::parse(&t).map(Some).ok_or_else(|| bad(cmd, format!("`{k}` `{t}` must be auto, on or off"))),
            }
        };
        let open_risers = match present("openRisers") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            Some(_) => return Err(bad(cmd, "`openRisers` must be true or false")),
        };
        let stringers = match name("stringers", "two, center or none")? {
            None => None,
            Some(t) => Some(Stringers::parse(&t).ok_or_else(|| bad(cmd, format!("`stringers` `{t}` must be two, center or none")))?),
        };
        Ok(Detail {
            open_risers,
            stringers,
            underside: ranged("undersideDepth", MIN_UNDERSIDE, MAX_UNDERSIDE)?,
            rail_left: rail("railLeft")?,
            rail_right: rail("railRight")?,
            plan_cut: ranged("planCutHeight", MIN_PLAN_CUT, MAX_PLAN_CUT)?,
        })
    }

    /// Set the given values on a stair.
    fn apply(&self, st: &mut Stair) {
        if let Some(v) = self.open_risers {
            st.open_risers = v;
        }
        if let Some(v) = self.stringers {
            st.stringers = v;
        }
        if let Some(v) = self.underside {
            st.underside = v;
        }
        if let Some(v) = self.rail_left {
            st.rail_left = v;
        }
        if let Some(v) = self.rail_right {
            st.rail_right = v;
        }
        if let Some(v) = self.plan_cut {
            st.plan_cut = v;
        }
    }
}

/// The shape values a `stair` or `stair.edit` call gave; `None` is absent.
#[derive(Default)]
struct ShapeEdit {
    shape: Option<StairShape>,
    turn: Option<StairTurn>,
    /// `Some(None)` is `half`.
    split: Option<Option<usize>>,
    /// `fit`: the risers are worked out of the rise between the two levels.
    fit: bool,
}

impl ShapeEdit {
    fn any(&self) -> bool {
        self.shape.is_some() || self.turn.is_some() || self.split.is_some() || self.fit
    }

    /// Set `st`'s rise and risers to the `fit` of a rise `run_stair` would take between two levels: as many risers as
    /// [`plan_stair`] gives for it under [`MAX_RISER`], with the tread depth `st` has.
    fn fit(&self, rise: f64, st: &mut Stair) -> Result<()> {
        let plan = plan_stair(rise, st.width, Some(st.tread_depth), MAX_RISER, MIN_TREAD)
            .ok_or_else(|| bad("stair.edit", "no valid stair plan for the given rise, width and tread"))?;
        (st.rise, st.risers, st.treads, st.riser_height) = (rise, plan.risers, plan.treads, plan.riser_height);
        Ok(())
    }

    /// Parse the three keys (null = absent); nothing is written.
    fn parse(cmd: &str, p: &Value) -> Result<ShapeEdit> {
        let present = |k: &str| p.get(k).filter(|v| !v.is_null());
        let shape = match present("shape") {
            None => None,
            Some(Value::String(t)) => Some(parse_stair_shape(t).ok_or_else(|| bad(cmd, format!("shape `{t}` must be one of: straight, l or u")))?),
            Some(_) => return Err(bad(cmd, "shape must be a string")),
        };
        let turn = match present("turn") {
            None => None,
            Some(v) => Some(v.as_str().and_then(StairTurn::parse).ok_or_else(|| bad(cmd, "`turn` must be left or right"))?),
        };
        let split = match present("risersToLanding") {
            None => None,
            Some(Value::String(t)) if t.trim().eq_ignore_ascii_case("half") => Some(None),
            Some(v) => {
                let whole = v.as_f64().filter(|n| n.fract() == 0.0 && (0.0..=1e6).contains(n));
                Some(Some(whole.ok_or_else(|| bad(cmd, "`risersToLanding` must be a whole number of risers, or half"))? as usize))
            }
        };
        let fit = match present("fit") {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err(bad(cmd, "`fit` must be true or false")),
        };
        Ok(ShapeEdit { shape, turn, split, fit })
    }

    /// Set the given values on `st`, whose risers and treads are final, and its run to match.
    /// Refused when the shape cannot be climbed; `st` is then half changed and must be dropped.
    fn apply(&self, cmd: &str, st: &mut Stair) -> Result<()> {
        let shape = self.shape.unwrap_or(st.shape);
        *st = std::mem::take(st).with_shape(shape);
        if st.shape == StairShape::Straight {
            if self.turn.is_some() || self.split.is_some() {
                return Err(bad(cmd, "`turn` and `risersToLanding` are for a stair with a landing: give shape l or u"));
            }
            (st.turn, st.split) = (StairTurn::Left, None);
            check_run(cmd, st)?;
            if st.turn_radius != 0.0 {
                check_arc(st.turn_radius, st.width, st.tread_depth, st.run).map_err(|e| bad(cmd, e))?;
            }
        } else {
            if st.turn_radius != 0.0 {
                return Err(bad(cmd, "a curved stair makes one flight; it cannot also turn at a landing"));
            }
            if st.risers < MIN_TURN_RISERS {
                return Err(bad(
                    cmd,
                    format!("a stair with a landing needs at least {MIN_TURN_RISERS} risers, two in each flight; this rise takes {}", st.risers),
                ));
            }
            st.turn = self.turn.unwrap_or(st.turn);
            st.split = self.split.unwrap_or(st.split);
            let most = st.risers - 2;
            if let Some(n) = st.split.filter(|n| !(2..=most).contains(n)) {
                let flight = if n < 2 { "first" } else { "second" };
                return Err(bad(cmd, format!("`risersToLanding` {n} leaves the {flight} flight without a tread; give 2 to {most}")));
            }
            check_run(cmd, st)?;
            StairParts::new(st, 0.0).ok_or_else(|| bad(cmd, "no stair can be built from these numbers"))?;
        }
        Ok(())
    }
}

/// `direction` in degrees counter-clockwise from +x, as the radians a stair stores: a full turn is 2π, not 0.
fn parse_direction(cmd: &str, p: &Value) -> Result<f64> {
    let degrees = f64_req(cmd, p, "direction")?;
    let direction = degrees * PI / 180.0;
    if !direction.is_finite() {
        return Err(bad(cmd, "direction must be a finite number of degrees"));
    }
    let normalized = direction.rem_euclid(2.0 * PI);
    Ok(if normalized == 0.0 && degrees != 0.0 { 2.0 * PI } else { normalized })
}

/// `width` in metres, `None` when absent.
fn parse_width(cmd: &str, p: &Value) -> Result<Option<f64>> {
    let Some(v) = p.get("width").filter(|v| !v.is_null()) else { return Ok(None) };
    let width = v.as_f64().ok_or_else(|| bad(cmd, "width must be a number"))?;
    if !(width.is_finite() && width > 0.0 && width <= 5.0) {
        return Err(bad(cmd, format!("width {width} must be a finite number in (0, 5]")));
    }
    Ok(Some(width))
}

/// The size and place values a `stair.edit` call gave; `None` is absent.
#[derive(Default)]
struct SizeEdit {
    start: Option<Vec2>,
    direction: Option<f64>,
    width: Option<f64>,
    tread: Option<f64>,
    risers: Option<usize>,
    max_riser: Option<f64>,
    rise: Option<f64>,
}

impl SizeEdit {
    fn any(&self) -> bool {
        self.start.is_some()
            || self.direction.is_some()
            || self.width.is_some()
            || self.tread.is_some()
            || self.risers.is_some()
            || self.max_riser.is_some()
            || self.rise.is_some()
    }

    /// Parse the size keys (null = absent); nothing is written.
    fn parse(cmd: &str, p: &Value) -> Result<SizeEdit> {
        let present = |k: &str| p.get(k).filter(|v| !v.is_null());
        let start = match present("start") {
            None => None,
            Some(_) => Some(point_req(cmd, p, "start").ok().filter(|at| at.is_finite()).ok_or_else(|| bad(cmd, "start must be a finite point"))?),
        };
        let risers = risers_param(cmd, p)?;
        let edit = SizeEdit {
            start,
            direction: present("direction").map(|_| parse_direction(cmd, p)).transpose()?,
            width: parse_width(cmd, p)?,
            tread: size_param(cmd, p, "treadDepth", false)?,
            risers,
            max_riser: size_param(cmd, p, "maxRiserHeight", false)?,
            rise: size_param(cmd, p, "totalRise", false)?,
        };
        if edit.risers.is_some() && edit.max_riser.is_some() {
            return Err(bad(cmd, NOT_BOTH));
        }
        Ok(edit)
    }

    /// Set the given values on `st`. Its run and the check of a curve are [`ShapeEdit::apply`]'s, which comes after.
    fn apply(&self, cmd: &str, st: &mut Stair) -> Result<()> {
        st.start = self.start.unwrap_or(st.start);
        st.direction = self.direction.unwrap_or(st.direction);
        st.width = self.width.unwrap_or(st.width);
        st.tread_depth = self.tread.unwrap_or(st.tread_depth);
        st.rise = self.rise.unwrap_or(st.rise);
        // A stair made with higher risers than usual may keep them.
        let limit = self.max_riser.unwrap_or_else(|| MAX_RISER.max(st.riser_height));
        if let Some(n) = self.risers {
            (st.risers, st.treads, st.riser_height) = (n, n - 1, riser_height(cmd, st.rise, n, limit)?);
        } else if self.max_riser.is_some() || self.rise.is_some() {
            let plan = plan_stair(st.rise, st.width, Some(st.tread_depth), limit, MIN_TREAD)
                .ok_or_else(|| bad(cmd, "no valid stair plan for the given rise, width and tread"))?;
            (st.risers, st.treads, st.riser_height) = (plan.risers, plan.treads, plan.riser_height);
        }
        st.landing_depth = st.width.max(st.tread_depth);
        Ok(())
    }
}

const NOT_BOTH: &str = "give `risers` or `maxRiserHeight`, not both";

/// `fit` beside one of the keys that fix the risers themselves.
const FIT_BOTH: &str = "`fit` works out the risers: leave `risers` out";

/// The rise between the two levels a stair joins, by elevation whichever way they were named: the one `run_stair`
/// takes. Refused when the stair leads to no other floor.
fn fit_rise(cmd: &str, s: &Session, st: &Stair) -> Result<f64> {
    let elevation = |i: u32| s.doc().ok().and_then(|d| d.arch.levels.get(i as usize)).map(|l| l.elevation);
    let no_floor = || -> Result<f64> { Err(bad(cmd, format!("`fit`: s{} leads to no other floor", st.id.0))) };
    let (Some(lower), Some(upper)) = (elevation(st.from_level), elevation(st.to_level)) else {
        return no_floor();
    };
    let rise = if upper >= lower { upper - lower } else { lower - upper };
    if !rise.is_finite() || rise <= 0.0 {
        return no_floor();
    }
    Ok(rise)
}

/// The number of risers `p` asks for.
fn risers_param(cmd: &str, p: &Value) -> Result<Option<usize>> {
    let Some(v) = p.get("risers").filter(|v| !v.is_null()) else { return Ok(None) };
    let whole = v.as_f64().filter(|n| n.fract() == 0.0 && (2.0..=1000.0).contains(n));
    whole.map(|n| Some(n as usize)).ok_or_else(|| bad(cmd, "`risers` must be a whole number from 2 to 1000"))
}

/// How high each of `n` risers is; refused when that is over `limit`.
fn riser_height(cmd: &str, rise: f64, n: usize, limit: f64) -> Result<f64> {
    let height = rise / n as f64;
    if height <= limit + 1e-9 {
        return Ok(height);
    }
    let least = (rise / limit - 1e-9).ceil();
    Err(bad(cmd, format!("{n} risers would be {height:.3} m high, over {limit:.3} m; give at least {least}")))
}

/// Refuse a stair too long to be one (a tread depth typed in the wrong unit, or past what a drawing holds).
fn check_run(cmd: &str, st: &Stair) -> Result<()> {
    if st.run.is_finite() && st.run <= MAX_RUN && st.landing_depth <= MAX_RUN {
        return Ok(());
    }
    Err(bad(cmd, format!("treads {} m deep make a stair over {MAX_RUN} m long", st.tread_depth)))
}

/// What a reply says of a stair's landing: nothing for a stair without one.
fn landing_json(st: &Stair, m: &mut serde_json::Map<String, Value>) {
    let Some(split) = risers_before_landing(st) else { return };
    m.insert("shape".into(), json!(if st.shape == StairShape::U { "u" } else { "l" }));
    m.insert("turn".into(), json!(st.turn.name()));
    m.insert("risersToLanding".into(), json!(split));
    m.insert("landing".into(), json!(split as f64 * st.riser_height));
}

/// Labels of the automatic railings along a stair's flight, in model order.
fn auto_rail_labels(arch: &cadcraft_doc::arch::ArchModel, id: ArchId) -> Vec<String> {
    arch.railings
        .iter()
        .filter(|r| r.auto && r.follows == Some(id) && matches!(r.host, RailingHost::StairLeft | RailingHost::StairRight))
        .map(|r| railing_label(r.id))
        .collect()
}

/// The six detail values of a stair as reply JSON members.
fn detail_json(st: &Stair) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    m.insert("openRisers".into(), json!(st.open_risers));
    m.insert("stringers".into(), json!(st.stringers.name()));
    m.insert("undersideDepth".into(), json!(st.underside));
    m.insert("railLeft".into(), json!(st.rail_left.name()));
    m.insert("railRight".into(), json!(st.rail_right.name()));
    m.insert("planCutHeight".into(), json!(st.plan_cut));
    m
}

/// Parse a stair id: `"s3"` or the bare number (string or JSON number).
fn parse_stair_id(cmd: &str, p: &Value) -> Result<ArchId> {
    let err = || bad(cmd, "`id` must name a stair, like \"s0\"");
    let raw = match p.get("id") {
        Some(Value::String(t)) => t.trim().to_ascii_lowercase(),
        Some(Value::Number(n)) => n.as_u64().ok_or_else(err)?.to_string(),
        _ => return Err(err()),
    };
    let digits = raw.strip_prefix('s').unwrap_or(&raw);
    digits.parse::<u32>().map(ArchId).map_err(|_| err())
}

/// Run `stair.edit`: change the values given on an existing stair.
fn run_stair_edit(s: &mut Session, p: &Value) -> Result<Value> {
    let id = parse_stair_id("stair.edit", p)?;
    let detail = Detail::parse("stair.edit", p)?;
    let shape = ShapeEdit::parse("stair.edit", p)?;
    let size = SizeEdit::parse("stair.edit", p)?;
    let remade = shape.any() || size.any();
    if !detail.any() && !remade {
        return Err(bad(
            "stair.edit",
            "nothing to change: give width, treadDepth, risers, maxRiserHeight, totalRise, start, direction, shape, turn, risersToLanding, \
             openRisers, stringers, undersideDepth, railLeft, railRight or planCutHeight",
        ));
    }
    if shape.fit && (size.risers.is_some() || size.rise.is_some() || size.max_riser.is_some()) {
        return Err(bad("stair.edit", FIT_BOTH));
    }
    // `fit` reads the two levels before the drawing is taken for the edit.
    let fit_rise = match s.doc() {
        Ok(d) if shape.fit => {
            Some(fit_rise("stair.edit", s, d.arch.stair(id).ok_or_else(|| bad("stair.edit", format!("unknown stair `s{}`", id.0)))?)?)
        }
        _ => None,
    };
    let d = s.doc_mut()?;
    let unknown = || bad("stair.edit", format!("unknown stair `s{}`", id.0));
    let mut st = d.arch.stair(id).cloned().ok_or_else(unknown)?;
    let before = (st.rail_left, st.rail_right);
    detail.apply(&mut st);
    if remade {
        size.apply("stair.edit", &mut st)?;
        if let Some(rise) = fit_rise {
            shape.fit(rise, &mut st)?;
        }
        shape.apply("stair.edit", &mut st)?;
    }
    let rails_changed = before != (st.rail_left, st.rail_right) || remade;
    *d.arch.stairs.iter_mut().find(|x| x.id == id).ok_or_else(unknown)? = st;
    if remade {
        fit_well(&mut d.arch, id);
    }
    if rails_changed {
        let made = regenerate(&mut d.arch, RailHostRef::Stair(id));
        if !made.is_empty() {
            d.ensure_layer("A-RAIL");
        }
    }
    if remade {
        cadcraft_arch::area::refresh_areas(&mut d.arch);
    }
    d.touch_arch();
    let st = d.arch.stair(id).ok_or_else(unknown)?;
    let mut m = detail_json(st);
    landing_json(st, &mut m);
    if remade {
        m.insert("width".into(), json!(st.width));
        m.insert("treadDepth".into(), json!(st.tread_depth));
        m.insert("risers".into(), json!(st.risers));
        m.insert("riserHeight".into(), json!(st.riser_height));
        m.insert("run".into(), json!(st.run));
        m.insert("well".into(), json!(!st.well.is_empty()));
    }
    m.insert("stair".into(), json!(format!("s{}", id.0)));
    m.insert("railings".into(), json!(auto_rail_labels(&d.arch, id)));
    Ok(Value::Object(m))
}

/// Map a case-insensitive shape name to a [`StairShape`]; `None` for unknown
/// strings (refused, never coerced).
fn parse_stair_shape(s: &str) -> Option<StairShape> {
    match s.trim().to_ascii_lowercase().as_str() {
        "straight" => Some(StairShape::Straight),
        "l" => Some(StairShape::L),
        "u" => Some(StairShape::U),
        _ => None,
    }
}

/// The signed radius `arc` asks of `stair`, already checked against its width and treads.
fn arc_radius(a: &Value, stair: &Stair) -> Result<f64> {
    if stair.shape != StairShape::Straight {
        return Err(bad("stair", "`arc` makes one curved flight; leave `shape` straight"));
    }
    let given = |key: &str| a.get(key).filter(|v| !v.is_null());
    let radius = match (given("radius"), given("through")) {
        (Some(r), None) => r.as_f64().ok_or_else(|| bad("stair", "`arc.radius` must be a number"))?,
        (None, Some(_)) => {
            let through = point_req("stair", a, "through")?;
            radius_through(stair.start, stair.direction, through)
                .ok_or_else(|| bad("stair", "the point on the curve lies straight ahead of the start"))?
        }
        _ => return Err(bad("stair", "`arc` is {through: [x, y]} or {radius: r}")),
    };
    check_arc(radius, stair.width, stair.tread_depth, stair.run).map_err(|e| bad("stair", e))?;
    Ok(radius)
}

/// Run the `stair` command from JSON parameters. Programmatic calls never open
/// dialogs.
fn run_stair(s: &mut Session, p: &Value) -> Result<Value> {
    // --- start: required finite point ---
    let start = point_req("stair", p, "start")?;
    if !start.is_finite() {
        return Err(bad("stair", "start must be a finite point"));
    }

    let direction = parse_direction("stair", p)?;
    let width = parse_width("stair", p)?.unwrap_or(1.0);

    // --- shape, turn and split: unknown names refused. `fit` is a `stair.edit` key alone. ---
    let mut shape_params = p.clone();
    if let Some(o) = shape_params.as_object_mut() {
        o.remove("fit");
    }
    let shape = ShapeEdit::parse("stair", &shape_params)?;

    // --- phase-17 detail: validated before anything is written ---
    let detail = Detail::parse("stair", p)?;

    // --- levels: optional (first / last); a present unknown level -> error ---
    let d = s.doc_mut()?;
    let arch = &d.arch;
    let from_i = given_level("stair", "fromLevel", arch, p)?.unwrap_or(0) as usize;
    let to_i = given_level("stair", "toLevel", arch, p)?.map_or(arch.levels.len().saturating_sub(1), |i| i as usize);
    let first = arch.levels.get(from_i).ok_or_else(|| bad("stair", "unknown fromLevel"))?;
    let second = arch.levels.get(to_i).ok_or_else(|| bad("stair", "unknown toLevel"))?;
    // The two levels are ordered by elevation, whichever way they were named:
    // the lower is `from_level`, the upper `to_level`. Non-finite elevations are
    // refused. Equal elevations (one level, e.g. a deck stair to grade) are a
    // stair only with an explicit `totalRise` (a derived rise is then 0 and refused
    // below), and it climbs to no upper floor, so it cuts no well.
    if !(first.elevation.is_finite() && second.elevation.is_finite()) {
        return Err(bad("stair", "the two levels must have finite elevations"));
    }
    let (from_i, to_i, from_level, to_level) =
        if second.elevation >= first.elevation { (from_i, to_i, first, second) } else { (to_i, from_i, second, first) };

    // --- rise: param if finite & positive, else derived (finite & positive) ---
    let rise = match p.get("totalRise") {
        None | Some(Value::Null) => {
            let r = to_level.elevation - from_level.elevation;
            if r.is_finite() && r > 0.0 {
                r
            } else {
                return Err(bad("stair", "derived rise must be finite and positive"));
            }
        }
        Some(v) => match v.as_f64().filter(|x| x.is_finite()) {
            Some(x) if x > 0.0 => x,
            _ => return Err(bad("stair", "rise must be a finite positive number")),
        },
    };

    // --- optional positive sizes; absent => default ---
    let tread = size_param("stair", p, "treadDepth", false)?;
    let max_riser = size_param("stair", p, "maxRiserHeight", false)?;
    let min_tread = size_param("stair", p, "minTreadDepth", false)?;

    // --- plan; no write on failure ---
    let mut plan = plan_stair(rise, width, tread, max_riser.unwrap_or(MAX_RISER), min_tread.unwrap_or(MIN_TREAD))
        .ok_or_else(|| bad("stair", "no valid stair plan for the given rise, width and tread"))?;
    if let Some(n) = risers_param("stair", p)? {
        if max_riser.is_some() {
            return Err(bad("stair", NOT_BOTH));
        }
        (plan.risers, plan.treads, plan.riser_height) = (n, n - 1, riser_height("stair", rise, n, MAX_RISER)?);
        plan.run = plan.treads as f64 * plan.tread_depth;
    }

    let mut stair = Stair {
        start,
        direction,
        width,
        from_level: from_i as u32,
        to_level: to_i as u32,
        rise,
        shape: shape.shape.unwrap_or_default(),
        risers: plan.risers,
        riser_height: plan.riser_height,
        tread_depth: plan.tread_depth,
        treads: plan.treads,
        run: plan.run,
        landing_depth: plan.landing_depth,
        layer: "A-STAIR".into(),
        ..Stair::default()
    };
    detail.apply(&mut stair);
    if let Some(a) = p.get("arc").filter(|v| !v.is_null()) {
        stair.turn_radius = arc_radius(a, &stair)?;
    }
    check_run("stair", &stair)?;
    if shape.any() {
        shape.apply("stair", &mut stair)?;
    }
    let run = stair.run;

    // --- one mutation + one revision bump; never a partial write ---
    let stair_id = d.arch.push_stair(stair);
    // Where the upper floor lacks headroom: the well, its hole, its room and its guard.
    let has_well = fit_well(&mut d.arch, stair_id);

    // The side railings the stair should have (the well guard above stays).
    let rails = regenerate(&mut d.arch, RailHostRef::Stair(stair_id));
    if !rails.is_empty() {
        d.ensure_layer("A-RAIL");
    }

    cadcraft_arch::area::refresh_areas(&mut d.arch);
    d.touch_arch();

    let mut m = d.arch.stair(stair_id).map(detail_json).unwrap_or_default();
    if let Some(st) = d.arch.stair(stair_id) {
        landing_json(st, &mut m);
    }
    m.insert("id".into(), json!(format!("s{}", stair_id.0)));
    m.insert("handle".into(), json!(cadcraft_doc::arch::handle_json(stair_handle(stair_id))));
    m.insert("risers".into(), json!(plan.risers));
    m.insert("riserHeight".into(), json!(plan.riser_height));
    m.insert("run".into(), json!(run));
    m.insert("well".into(), json!(has_well));
    m.insert("railings".into(), json!(rails.iter().map(|r| railing_label(*r)).collect::<Vec<_>>()));
    Ok(Value::Object(m))
}

/// Interactive `stair` machine: the click flow is two plan points and then Enter,
/// with keyword overrides for width and levels. The command delegates to the JSON
/// `stair` implementation so validation and undo are single-sourced.
enum StairStage {
    Start,
    Direction,
    Width,
    From,
    To,
    Arc,
    Shape,
    Turn,
    Split,
}

/// Interactive `stair` machine: collect the start point, then direction,
/// optionally override width or the level pair, and finish with one Enter.
pub struct StairM {
    stage: StairStage,
    start: Option<Vec2>,
    direction: Option<f64>,
    width: Option<f64>,
    from_level: Option<String>,
    to_level: Option<String>,
    base: Option<Vec2>,
    /// The [Arc] option was picked; `through` is the point on the curve once given.
    arc: bool,
    through: Option<Vec2>,
    /// The shape, the way it turns and the risers before the landing, once given.
    shape: Option<StairShape>,
    turn: Option<StairTurn>,
    split: Option<usize>,
}

impl Default for StairM {
    fn default() -> Self {
        Self {
            stage: StairStage::Start,
            start: None,
            direction: None,
            width: None,
            from_level: None,
            to_level: None,
            base: None,
            arc: false,
            through: None,
            shape: None,
            turn: None,
            split: None,
        }
    }
}

impl StairM {
    fn level_names(s: &Session) -> Vec<String> {
        s.try_doc().map(|d| d.arch.levels.iter().map(|l| l.name.clone()).collect()).unwrap_or_default()
    }

    fn active_level_index(s: &Session) -> Option<usize> {
        let doc = s.try_doc()?;
        let active = doc.arch.plan_level.unwrap_or(0) as usize;
        if active < doc.arch.levels.len() { Some(active) } else { None }
    }

    fn default_from_level(s: &Session) -> Option<String> {
        let doc = s.try_doc()?;
        let index = Self::active_level_index(s).unwrap_or(0);
        doc.arch.levels.get(index).map(|l| l.name.clone())
    }

    fn default_to_level(s: &Session) -> Option<String> {
        let doc = s.try_doc()?;
        let index = Self::active_level_index(s).unwrap_or(0);
        let next = index + 1;
        doc.arch.levels.get(next).map(|l| l.name.clone())
    }

    /// One clear message when the active level has no level above to climb to.
    fn no_higher_level(s: &mut Session) -> Result<Step> {
        s.echo("Add a level first (Level tool)".to_string());
        Ok(Step::Continue)
    }

    fn finish(&mut self, s: &mut Session) -> Result<Step> {
        let Some(start) = self.start else {
            return Ok(Step::Continue);
        };
        let Some(direction) = self.direction else {
            return Ok(Step::Continue);
        };
        let default_from = Self::default_from_level(s).unwrap_or_else(|| "Level 0".to_string());
        let Some(default_to) = Self::default_to_level(s) else {
            return Self::no_higher_level(s);
        };
        let mut m = serde_json::Map::new();
        m.insert("start".into(), json!([start.x, start.y]));
        m.insert("direction".into(), json!(direction));
        if let Some(w) = self.width {
            m.insert("width".into(), json!(w));
        }
        m.insert("fromLevel".into(), json!(self.from_level.clone().unwrap_or_else(|| default_from.clone())));
        m.insert("toLevel".into(), json!(self.to_level.clone().unwrap_or(default_to)));
        if let Some(p) = self.through {
            m.insert("arc".into(), json!({ "through": [p.x, p.y] }));
        }
        if let Some(shape) = self.shape.filter(|x| *x != StairShape::Straight) {
            m.insert("shape".into(), json!(if shape == StairShape::U { "u" } else { "l" }));
            m.insert("turn".into(), json!(self.turn.unwrap_or_default().name()));
            if let Some(n) = self.split {
                m.insert("risersToLanding".into(), json!(n));
            }
        }
        s.execute("stair", &Value::Object(m)).map(|_| Step::Done)
    }

    /// A name or a number given at the Shape, Turn or Split prompt; anything else asks again.
    fn shape_value(&mut self, value: &str) -> Step {
        let next = match self.stage {
            StairStage::Shape => match parse_stair_shape(value) {
                // A stair with a landing is not a curved one.
                Some(shape) => {
                    self.shape = Some(shape);
                    (self.arc, self.through) = (false, None);
                    if shape == StairShape::Straight { StairStage::Direction } else { StairStage::Turn }
                }
                None => return Step::Continue,
            },
            StairStage::Turn => match StairTurn::parse(value) {
                Some(turn) => {
                    self.turn = Some(turn);
                    StairStage::Direction
                }
                None => return Step::Continue,
            },
            _ => {
                let half = value.eq_ignore_ascii_case("half");
                let given = value.parse::<f64>().ok().filter(|n| n.fract() == 0.0 && (2.0..=1e6).contains(n));
                if !half && given.is_none() {
                    return Step::Continue;
                }
                self.split = given.map(|n| n as usize);
                StairStage::Direction
            }
        };
        self.stage = next;
        Step::Continue
    }

    /// The keywords the direction prompt offers: the turn and the split once there is a landing.
    fn options(&self) -> &'static [&'static str] {
        match self.shape {
            Some(StairShape::L | StairShape::U) => &["Width", "From", "To", "Shape", "Turn", "Split", "Arc"],
            _ => &["Width", "From", "To", "Shape", "Arc"],
        }
    }

    fn is_option(&self, value: &str) -> bool {
        self.options().iter().any(|o| o.eq_ignore_ascii_case(value))
    }

    fn set_keyword_prompt(&mut self, keyword: &str) -> Step {
        match keyword.to_ascii_lowercase().as_str() {
            "width" => {
                self.stage = StairStage::Width;
                Step::Continue
            }
            "from" => {
                self.stage = StairStage::From;
                Step::Continue
            }
            "to" => {
                self.stage = StairStage::To;
                Step::Continue
            }
            "shape" => {
                self.stage = StairStage::Shape;
                Step::Continue
            }
            "turn" => {
                self.stage = StairStage::Turn;
                Step::Continue
            }
            "split" => {
                self.stage = StairStage::Split;
                Step::Continue
            }
            "arc" => {
                // The curve starts along the direction of travel, so that is asked first.
                self.arc = true;
                self.shape = None;
                if self.direction.is_some() {
                    self.stage = StairStage::Arc;
                }
                Step::Continue
            }
            _ => Step::Continue,
        }
    }

    fn prompt_for_levels(&self, s: &Session, label: &str) -> Prompt {
        let names = Self::level_names(s);
        Prompt::new(format!("Specify {label} level"), Accept { point: false, number: true, text: true, select: false, enter: true })
            .kw(&names.iter().map(String::as_str).collect::<Vec<_>>())
    }

    fn parse_level_value(s: &Session, value: &str) -> Option<String> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return None;
        }
        if s.try_doc().is_some_and(|d| d.arch.levels.iter().any(|l| l.name.eq_ignore_ascii_case(trimmed))) {
            return Some(trimmed.to_string());
        }
        trimmed.parse::<u32>().ok().and_then(|n| s.try_doc().and_then(|d| d.arch.levels.get(n as usize)).map(|l| l.name.clone()))
    }
}

impl Interactive for StairM {
    fn name(&self) -> &'static str {
        "stair"
    }

    fn prompt(&self, s: &Session) -> Prompt {
        match self.stage {
            StairStage::Start => Prompt::new("Specify start point:", Accept::POINT).base_opt(self.base),
            StairStage::Direction => Prompt::new("Specify direction", Accept { point: true, number: false, text: true, select: false, enter: true })
                .kw(self.options())
                .base_opt(self.base),
            StairStage::Width => {
                Prompt::new("Specify width in metres", Accept { point: false, number: true, text: true, select: false, enter: true })
                    .default(self.width.map(|v| v.to_string()).unwrap_or_else(|| "1".to_string()))
            }
            StairStage::From => self.prompt_for_levels(s, "from"),
            StairStage::To => self.prompt_for_levels(s, "to"),
            StairStage::Arc => Prompt::new("Specify a point on the curve:", Accept::POINT).base_opt(self.base),
            StairStage::Shape => {
                Prompt::new("Specify the stair's shape", Accept { point: false, number: false, text: true, select: false, enter: true })
                    .kw(&["Straight", "L", "U"])
            }
            StairStage::Turn => {
                Prompt::new("Specify which way it turns", Accept { point: false, number: false, text: true, select: false, enter: true })
                    .kw(&["Left", "Right"])
            }
            StairStage::Split => {
                Prompt::new("Specify risers before the landing", Accept { point: false, number: true, text: true, select: false, enter: true })
                    .kw(&["Half"])
            }
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Enter => match self.stage {
                StairStage::Direction => self.finish(s),
                StairStage::Width => {
                    self.stage = StairStage::Direction;
                    Ok(Step::Continue)
                }
                StairStage::From | StairStage::To | StairStage::Shape | StairStage::Turn | StairStage::Split => {
                    self.stage = StairStage::Direction;
                    Ok(Step::Continue)
                }
                StairStage::Start | StairStage::Arc => Ok(Step::Continue),
            },
            Input::Point(pt) => match self.stage {
                StairStage::Start => {
                    if !pt.is_finite() {
                        return Ok(Step::Continue);
                    }
                    self.start = Some(pt);
                    self.base = Some(pt);
                    self.stage = StairStage::Direction;
                    Ok(Step::Continue)
                }
                StairStage::Direction => {
                    let Some(start) = self.start else {
                        return Ok(Step::Continue);
                    };
                    if !pt.is_finite() {
                        return Ok(Step::Continue);
                    }
                    let dx = pt.x - start.x;
                    let dy = pt.y - start.y;
                    if dx == 0.0 && dy == 0.0 {
                        return Ok(Step::Continue);
                    }
                    let degrees = dy.atan2(dx).to_degrees();
                    self.direction = Some(degrees.rem_euclid(360.0));
                    if self.arc {
                        self.stage = StairStage::Arc;
                    }
                    Ok(Step::Continue)
                }
                StairStage::Width | StairStage::From | StairStage::To | StairStage::Shape | StairStage::Turn | StairStage::Split => {
                    Ok(Step::Continue)
                }
                StairStage::Arc => {
                    if !pt.is_finite() {
                        return Ok(Step::Continue);
                    }
                    self.through = Some(pt);
                    self.finish(s)
                }
            },
            Input::Text(text) => {
                let value = text.trim();
                match self.stage {
                    StairStage::Width => {
                        if value.is_empty() {
                            self.stage = StairStage::Direction;
                            return Ok(Step::Continue);
                        }
                        if let Ok(v) = value.parse::<f64>() {
                            if v.is_finite() && v > 0.0 && v <= 5.0 {
                                self.width = Some(v);
                                self.stage = StairStage::Direction;
                            }
                        }
                        Ok(Step::Continue)
                    }
                    StairStage::From | StairStage::To => {
                        let Some(level) = Self::parse_level_value(s, value) else {
                            return Ok(Step::Continue);
                        };
                        if matches!(self.stage, StairStage::From) {
                            self.from_level = Some(level);
                        } else {
                            self.to_level = Some(level);
                        }
                        self.stage = StairStage::Direction;
                        Ok(Step::Continue)
                    }
                    StairStage::Direction => {
                        let lower = value.to_ascii_lowercase();
                        if self.is_option(&lower) {
                            return Ok(self.set_keyword_prompt(&lower));
                        }
                        Ok(Step::Continue)
                    }
                    StairStage::Shape | StairStage::Turn | StairStage::Split => Ok(self.shape_value(value)),
                    StairStage::Start | StairStage::Arc => Ok(Step::Continue),
                }
            }
            Input::Keyword(key) => {
                let value = key.trim();
                if value.is_empty() {
                    return Ok(Step::Continue);
                }
                match self.stage {
                    StairStage::Direction => {
                        let lower = value.to_ascii_lowercase();
                        if lower == "cancel" {
                            return Ok(Step::Cancel);
                        }
                        if self.is_option(&lower) {
                            return Ok(self.set_keyword_prompt(&lower));
                        }
                        Ok(Step::Continue)
                    }
                    StairStage::Width => {
                        if let Ok(v) = value.parse::<f64>() {
                            if v.is_finite() && v > 0.0 && v <= 5.0 {
                                self.width = Some(v);
                                self.stage = StairStage::Direction;
                            }
                        }
                        Ok(Step::Continue)
                    }
                    StairStage::From | StairStage::To => {
                        let Some(level) = Self::parse_level_value(s, value) else {
                            return Ok(Step::Continue);
                        };
                        if matches!(self.stage, StairStage::From) {
                            self.from_level = Some(level);
                        } else {
                            self.to_level = Some(level);
                        }
                        self.stage = StairStage::Direction;
                        Ok(Step::Continue)
                    }
                    StairStage::Shape | StairStage::Turn | StairStage::Split => Ok(self.shape_value(value)),
                    StairStage::Start | StairStage::Arc => Ok(Step::Continue),
                }
            }
            _ => Ok(Step::Continue),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use cadcraft_arch::poly::ring_area;
    use cadcraft_doc::arch::{Room, RoomType};
    use serde_json::json;

    fn new_session() -> Session {
        Session::new()
    }

    /// Add a second level (Level 2 at 2.7 m) above the default Level 1.
    fn two_level_session() -> Session {
        let mut s = new_session();
        let _ = s.execute("level", &json!({"above": 0}));
        s
    }

    #[test]
    fn a_curved_flight_has_sector_treads_in_plan_3d_well_and_dxf() {
        let mut s = two_level_session();
        // Radius 3 to the left, setting off along +x: the centre is (0, 3).
        s.execute("stair", &json!({"start": [0.0, 0.0], "direction": 0.0, "width": 1.2, "arc": {"radius": 3.0}})).unwrap();
        let d = s.doc().unwrap();
        let st = d.arch.stairs[0].clone();
        assert_eq!(st.turn_radius, 3.0);
        let center = Vec2::new(0.0, 3.0);
        let in_ring = |p: Vec2| (2.39..3.61).contains(&p.dist(center));
        assert!(st.well.len() > 4 && st.well.iter().all(|p| in_ring(*p)), "{:?}", st.well);
        let sym = cadcraft_arch::stair_symbol::stair_symbol(&d.arch, &st, Some(0)).unwrap();
        assert!(sym.lines.iter().flat_map(|l| &l.points).all(|p| in_ring(*p)));
        let scene = cadcraft_arch3d::Scene3d::build(&d.arch);
        let treads: Vec<_> = scene.meshes.iter().filter(|m| m.material == "stair-tread").collect();
        assert_eq!(treads.len(), st.treads);
        for m in scene.meshes.iter().filter(|m| m.material.starts_with("stair-") && m.material != "stair-landing") {
            assert!(m.is_manifold(), "{}", m.material);
            assert!(m.positions.iter().all(|p| in_ring(Vec2::new(p[0].into(), p[1].into()))), "{}", m.material);
        }
        // Each side has a railing whose every point follows its side of the flight.
        for (r, radius) in d.arch.railings.iter().filter(|r| r.auto).zip([2.4, 3.6]) {
            assert!(r.path.len() > 6 && r.path.iter().all(|p| (p.dist(center) - radius).abs() < 1e-9), "{:?}", r.path);
        }
        let rows = s.execute("arch.inspect", &json!({"stairs": true})).unwrap();
        let arc = &rows["stairs"][0]["arc"];
        assert_eq!(arc["radius"], json!(3.0));
        assert!((arc["innerGoing"].as_f64().unwrap() - st.tread_depth * 0.8).abs() < 1e-9);
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc().unwrap()).as_bytes()).unwrap();
        assert_eq!(back.arch.stairs, s.doc().unwrap().arch.stairs);
    }

    /// The one stair, and the numbers its opening is made of: holes upstairs, open rooms, guards.
    fn opening(s: &Session) -> (Stair, Vec<Vec<Vec2>>, Vec<Room>, Vec<Vec<Vec2>>) {
        let a = &s.doc().unwrap().arch;
        let holes = a.rooms.iter().filter(|r| r.room_type != RoomType::OpenBelow).flat_map(|r| r.holes.clone()).collect();
        let open = a.rooms.iter().filter(|r| r.room_type == RoomType::OpenBelow).cloned().collect();
        let guards = a.railings.iter().filter(|r| r.host == RailingHost::Well).map(|r| r.path.clone()).collect();
        (a.stairs[0].clone(), holes, open, guards)
    }

    /// `risers` was dropped without a word: a stair of 14 came out with 16.
    #[test]
    fn a_stair_is_made_with_the_risers_it_is_given() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({"start": [0, 0], "direction": 0, "risers": 14, "treadDepth": 0.28})).unwrap();
        assert_eq!(r["risers"], 14, "{r}");
        assert!((r["riserHeight"].as_f64().unwrap() - 2.7 / 14.0).abs() < 1e-9 && (r["run"].as_f64().unwrap() - 13.0 * 0.28).abs() < 1e-9, "{r}");
        for (p, why) in [
            (json!({"risers": 5}), "give at least 14"),
            (json!({"risers": 14.5}), "whole number"),
            (json!({"risers": 16, "maxRiserHeight": 0.18}), "not both"),
        ] {
            let mut call = json!({"start": [5, 0], "direction": 0});
            call.as_object_mut().unwrap().extend(p.as_object().unwrap().clone());
            let e = s.execute("stair", &call).unwrap_err().to_string();
            assert!(e.contains(why), "{p}: {e}");
        }
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 1);
    }

    #[test]
    fn an_l_or_u_stair_is_made_with_its_landing_well_and_railings() {
        for (shape, turn) in [("l", "left"), ("U", "right")] {
            let mut s = two_level_session();
            add_big_room(&mut s, 1);
            let r = s.execute("stair", &json!({"start": [0, 0], "direction": 0, "shape": shape, "turn": turn, "risersToLanding": 6})).unwrap();
            assert_eq!((&r["shape"], &r["turn"], &r["risersToLanding"]), (&json!(shape.to_lowercase()), &json!(turn), &json!(6)));
            assert_eq!((&r["risers"], &r["well"]), (&json!(16), &json!(true)));
            assert!((r["landing"].as_f64().unwrap() - 6.0 * 0.16875).abs() < 1e-9);
            // The landing is one of the 15 treads, so 14 are in the flights.
            assert!((r["run"].as_f64().unwrap() - 14.0 * 0.254).abs() < 1e-9);
            assert_eq!(r["railings"].as_array().unwrap().len(), 2);
            let (st, holes, open, guards) = opening(&s);
            assert_eq!((holes, open.len(), guards.len()), (vec![st.well.clone()], 1, 1));
            assert_eq!(open[0].polygon, st.well);
            assert!(st.well.len() >= 6, "the well turns with the stair: {:?}", st.well);
            let d = s.doc().unwrap();
            let scene = cadcraft_arch3d::Scene3d::build(&d.arch);
            assert_eq!(scene.meshes.iter().filter(|m| m.material == "stair-tread").count(), 14);
            // The floor above is open over the landing and solid beside the stair.
            let l = cadcraft_arch::stair_layout::stair_parts(&d.arch, &st).unwrap().landings[0];
            let part = |p: Vec2| scene.probe(cadcraft_geom::Vec3::new(p.x, p.y, 2.6)).map(|h| h.part);
            assert_eq!((part(l.centre()), part(Vec2::new(-1.0, 0.0)).as_deref()), (None, Some("floor")));
            let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(d).as_bytes()).unwrap();
            assert_eq!(back.arch.stairs, d.arch.stairs);
        }
    }

    #[test]
    fn a_split_that_leaves_a_flight_without_a_tread_is_refused_and_writes_nothing() {
        let mut s = two_level_session();
        let base = json!({"start": [0, 0], "direction": 0});
        let with = |extra: Value| {
            let mut p = base.clone();
            p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            p
        };
        for (extra, says) in [
            (json!({"shape": "l", "risersToLanding": 1}), "first flight without a tread; give 2 to 14"),
            (json!({"shape": "u", "risersToLanding": 0}), "first flight"),
            (json!({"shape": "u", "risersToLanding": 15}), "second flight without a tread"),
            (json!({"shape": "u", "risersToLanding": 1e300}), "whole number"),
            (json!({"shape": "l", "risersToLanding": 2.5}), "whole number"),
            (json!({"shape": "l", "risersToLanding": "most"}), "whole number"),
            (json!({"shape": "l", "turn": "up"}), "left or right"),
            (json!({"turn": "left"}), "give shape l or u"),
            (json!({"risersToLanding": 8}), "give shape l or u"),
            // Two and three risers cannot turn.
            (json!({"shape": "l", "totalRise": 0.3}), "at least 4 risers"),
            (json!({"shape": "u", "totalRise": 0.5}), "this rise takes 3"),
            (json!({"shape": "l", "arc": {"radius": 3.0}}), "leave `shape` straight"),
        ] {
            let e = s.execute("stair", &with(extra.clone())).unwrap_err().to_string();
            assert!(e.contains(says), "{extra}: {e}");
        }
        assert!(s.doc().unwrap().arch.stairs.is_empty());
        for split in [json!(2), json!(14), json!("half"), Value::Null] {
            s.execute("stair", &with(json!({"shape": "l", "risersToLanding": split}))).unwrap();
        }
        assert_eq!(s.doc().unwrap().arch.stairs.iter().map(|x| x.split).collect::<Vec<_>>(), [Some(2), Some(14), None, None]);
    }

    #[test]
    fn stair_edit_reshapes_the_stair_with_its_well_in_one_undo_step() {
        let mut s = two_level_session();
        add_big_room(&mut s, 1);
        s.execute("stair", &json!({"start": [0, 0], "direction": 0})).unwrap();
        let first = s.doc().unwrap().arch.clone();
        let mut wells = vec![first.stairs[0].well.clone()];
        for (edit, run) in [
            (json!({"shape": "l"}), 14.0),
            (json!({"turn": "right"}), 14.0),
            (json!({"risersToLanding": 5}), 14.0),
            (json!({"shape": "u", "risersToLanding": "half"}), 14.0),
            (json!({"shape": "straight"}), 15.0),
        ] {
            let mut p = edit.clone();
            p["id"] = json!("s0");
            let r = s.execute("stair.edit", &p).unwrap();
            assert!((r["run"].as_f64().unwrap() - run * 0.254).abs() < 1e-9 && r["well"] == json!(true), "{edit}: {r}");
            let (st, holes, open, guards) = opening(&s);
            assert_eq!((holes, open.len(), guards.len()), (vec![st.well.clone()], 1, 1), "{edit}");
            assert_eq!(open[0].polygon, st.well, "{edit}");
            assert!(guards[0].iter().all(|p| st.well.iter().any(|q| q.dist(*p) < 1e-9)), "{edit}: the guard stands on the well");
            assert_ne!(wells.last(), Some(&st.well), "{edit}: the well follows");
            wells.push(st.well);
        }
        let last = s.doc().unwrap().arch.clone();
        assert_eq!((&last.stairs[0], wells.last()), (&first.stairs[0], wells.first()), "back where it began");
        // Each edit is one step.
        for k in (0..5).rev() {
            assert_eq!(s.undo().unwrap(), Some("Edit Stair".to_string()));
            assert_eq!(s.doc().unwrap().arch.stairs[0].well, wells[k]);
        }
        assert_eq!(s.doc().unwrap().arch, first);
    }

    #[test]
    fn stair_edit_resizes_and_moves_the_stair_with_its_well() {
        let mut s = two_level_session();
        add_big_room(&mut s, 1);
        s.execute("stair", &json!({"start": [0, 0], "direction": 0})).unwrap();
        let first = s.doc().unwrap().arch.clone();
        let rise = first.stairs[0].rise;
        let edits = [
            json!({"width": 1.4}),
            json!({"treadDepth": 0.3}),
            json!({"risers": 17}),
            json!({"start": [1, 1], "direction": 90}),
            json!({"shape": "l", "width": 0.9}),
            json!({"maxRiserHeight": 0.17}),
        ];
        let mut wells = vec![first.stairs[0].well.clone()];
        for edit in &edits {
            let mut p = edit.clone();
            p["id"] = json!("s0");
            s.execute("stair.edit", &p).unwrap();
            let (st, holes, open, guards) = opening(&s);
            assert_eq!((holes, open.len(), guards.len()), (vec![st.well.clone()], 1, 1), "{edit}");
            assert_eq!(open[0].polygon, st.well, "{edit}");
            assert!(guards[0].iter().all(|p| st.well.iter().any(|q| q.dist(*p) < 1e-9)), "{edit}: the guard stands on the well");
            assert!((st.riser_height * st.risers as f64 - rise).abs() < 1e-9 && st.treads == st.risers - 1, "{edit}: it still reaches the floor");
            assert_eq!(st.landing_depth, st.width.max(st.tread_depth), "{edit}");
            wells.push(st.well);
        }
        let st = s.doc().unwrap().arch.stairs[0].clone();
        assert_eq!((st.width, st.tread_depth, st.start, st.shape), (0.9, 0.3, Vec2::new(1.0, 1.0), StairShape::L));
        assert!((st.direction - PI / 2.0).abs() < 1e-12 && st.riser_height <= 0.17);
        assert_eq!(st.well_room, first.stairs[0].well_room, "the opening keeps its room");
        for k in (0..edits.len()).rev() {
            assert_eq!(s.undo().unwrap(), Some("Edit Stair".to_string()));
            assert_eq!(s.doc().unwrap().arch.stairs[0].well, wells[k]);
        }
        assert_eq!(s.doc().unwrap().arch, first);
    }

    /// The Open Below room comes before the floor's room when the stair was there first, and after Room Detect.
    #[test]
    fn stair_edit_cuts_the_floor_and_not_its_own_open_below_room() {
        let mut s = two_level_session();
        s.execute("stair", &json!({"start": [0, 0], "direction": 0})).unwrap();
        add_big_room(&mut s, 1);
        s.execute("stair.edit", &json!({"id": "s0", "width": 1.2})).unwrap();
        let m = &s.doc().unwrap().arch;
        let (st, open) = (&m.stairs[0], &m.rooms[0]);
        assert_eq!((open.room_type, &open.polygon, open.holes.len()), (RoomType::OpenBelow, &st.well, 0));
        assert_eq!(m.rooms[1].holes, [st.well.clone()]);
        assert!(open.interior_area > 1.0, "{}", open.interior_area);
    }

    #[test]
    fn stair_edit_turns_a_stored_l_stair_that_was_one_flight() {
        let mut s = two_level_session();
        s.execute("stair", &json!({"start": [0, 0], "direction": 0})).unwrap();
        s.doc_mut().unwrap().arch.stairs[0].shape = StairShape::L;
        let r = s.execute("stair.edit", &json!({"id": "s0", "openRisers": true})).unwrap();
        assert!(r.get("landing").is_none(), "{r}");
        let r = s.execute("stair.edit", &json!({"id": "s0", "shape": "l"})).unwrap();
        assert!(r.get("landing").is_some() && r["run"].as_f64().is_some_and(|x| (x - 14.0 * 0.254).abs() < 1e-9), "{r}");
    }

    #[test]
    fn stair_edit_refuses_a_size_the_stair_cannot_have() {
        let mut s = two_level_session();
        s.execute("stair", &json!({"start": [0, 0], "direction": 0, "arc": {"radius": 1.5}})).unwrap();
        s.execute("stair", &json!({"start": [0, 9], "direction": 0, "shape": "l", "risersToLanding": 14})).unwrap();
        let before = s.doc().unwrap().arch.clone();
        for (p, says) in [
            (json!({"id": "s0", "width": 2.9}), "inner edge"),
            (json!({"id": "s1", "width": 0}), "width"),
            (json!({"id": "s1", "width": "wide"}), "width"),
            (json!({"id": "s1", "treadDepth": -1}), "tread"),
            (json!({"id": "s1", "treadDepth": 1e308}), "over 1000 m"),
            (json!({"id": "s0", "treadDepth": 1e308}), "over 1000 m"),
            (json!({"id": "s1", "risers": 5}), "give at least"),
            (json!({"id": "s1", "risers": 16.5}), "whole number"),
            (json!({"id": "s1", "risers": 16, "maxRiserHeight": 0.2}), "not both"),
            (json!({"id": "s1", "risers": 15}), "`risersToLanding` 14"),
            (json!({"id": "s1", "start": [1]}), "start"),
            (json!({"id": "s1", "direction": "north"}), "direction"),
            (json!({"id": "s1", "totalRise": 0}), "totalRise"),
        ] {
            let e = s.execute("stair.edit", &p).unwrap_err().to_string();
            assert!(e.contains(says), "{p}: {e}");
        }
        assert_eq!(s.doc().unwrap().arch, before);
    }

    #[test]
    fn stair_edit_refuses_a_landing_the_stair_cannot_have() {
        let mut s = two_level_session();
        s.execute("stair", &json!({"start": [0, 0], "direction": 0, "arc": {"radius": 3.0}})).unwrap();
        s.execute("stair", &json!({"start": [9, 0], "direction": 0, "totalRise": 0.5})).unwrap();
        s.execute("stair", &json!({"start": [0, 9], "direction": 0, "shape": "l"})).unwrap();
        let before = s.doc().unwrap().arch.clone();
        for (p, says) in [
            (json!({"id": "s0", "shape": "l"}), "curved"),
            (json!({"id": "s0", "turn": "left"}), "give shape l or u"),
            (json!({"id": "s1", "shape": "u"}), "at least 4 risers"),
            (json!({"id": "s2", "risersToLanding": 15}), "second flight"),
            (json!({"id": "s2", "shape": "straight", "risersToLanding": 4}), "give shape l or u"),
        ] {
            let e = s.execute("stair.edit", &p).unwrap_err().to_string();
            assert!(e.contains(says), "{p}: {e}");
        }
        assert_eq!(s.doc().unwrap().arch, before);
    }

    /// 2.7 m from floor to floor is 16 risers of 0.16875 m, whichever way the stair got there.
    #[test]
    fn the_best_fit_reaches_the_floor_above() {
        let mut s = two_level_session();
        s.execute("stair", &json!({"start": [0, 0], "direction": 0})).unwrap();
        let before = s.doc().unwrap().arch.stairs[0].clone();
        assert_eq!(before.risers, 16);
        assert!((before.rise - 2.7).abs() < 1e-9, "{}", before.rise);
        // A rise of its own, then back to the floor above.
        s.execute("stair.edit", &json!({"id": "s0", "totalRise": 4.0})).unwrap();
        let edited = s.doc().unwrap().arch.stairs[0].clone();
        assert_ne!(edited.risers, before.risers);
        let r = s.execute("stair.edit", &json!({"id": "s0", "fit": true})).unwrap();
        assert_eq!(r["risers"], json!(16));
        let st = s.doc().unwrap().arch.stairs[0].clone();
        assert!((st.rise - 2.7).abs() < 1e-9, "{}", st.rise);
        assert!((st.riser_height - 2.7 / 16.0).abs() < 1e-9 && st.treads == 15, "{st:?}");
        assert_eq!(st.tread_depth, before.tread_depth, "the tread depth is kept");
        // One undo step takes back the fit, and leaves the rise it was given.
        assert_eq!(s.undo().unwrap(), Some("Edit Stair".to_string()));
        assert_eq!(s.doc().unwrap().arch.stairs[0], edited);
        // It is not beside the keys that fix the risers, and a stair needs another floor.
        for p in [
            json!({"id": "s0", "fit": true, "risers": 14}),
            json!({"id": "s0", "fit": true, "totalRise": 3.0}),
            json!({"id": "s0", "fit": true, "maxRiserHeight": 0.17}),
        ] {
            let e = s.execute("stair.edit", &p).unwrap_err().to_string();
            assert!(e.contains("leave `risers` out"), "{p}: {e}");
        }
        let mut single = new_session();
        single.execute("stair", &json!({"start": [0, 0], "direction": 0, "totalRise": 0.9})).unwrap();
        let e = single.execute("stair.edit", &json!({"id": "s0", "fit": true})).unwrap_err().to_string();
        assert!(e.contains("leads to no other floor"), "{e}");
    }

    #[test]
    fn stair_tool_asks_for_the_shape_the_turn_and_the_split() {
        let mut s = two_level_session();
        s.start("stair").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 0.0))).unwrap();
        let offers = |s: &Session, k: &str| s.current_prompt().unwrap().keywords.iter().any(|x| x == k);
        assert!(offers(&s, "Shape") && !offers(&s, "Split"), "no landing yet");
        s.input(Input::Keyword("Shape".to_string())).unwrap();
        assert!(offers(&s, "L") && offers(&s, "U"));
        s.input(Input::Keyword("U".to_string())).unwrap();
        assert!(offers(&s, "Left") && offers(&s, "Right"));
        s.input(Input::Keyword("Right".to_string())).unwrap();
        s.input(Input::Keyword("Split".to_string())).unwrap();
        s.input(Input::Text("one".to_string())).unwrap();
        s.input(Input::Text("6".to_string())).unwrap();
        s.input(Input::Enter).unwrap();
        let st = &s.doc().unwrap().arch.stairs[0];
        assert_eq!((st.shape, st.turn, st.split), (StairShape::U, StairTurn::Right, Some(6)));
    }

    #[test]
    fn an_arc_too_tight_for_its_treads_or_width_is_refused_and_writes_nothing() {
        let mut s = two_level_session();
        for (arc, says) in [
            (json!({"radius": 0.4}), "half the width"),
            (json!({"radius": -1.0}), "inner edge"),
            (json!({"through": [3.0, 0.0]}), "straight ahead"),
            (json!({"radius": 0.0}), "half the width"),
        ] {
            let e = s.execute("stair", &json!({"start": [0.0, 0.0], "direction": 0.0, "arc": arc})).unwrap_err();
            assert!(e.to_string().contains(says), "{e}");
        }
        assert!(s.doc().unwrap().arch.stairs.is_empty());
    }

    #[test]
    fn stair_tool_arc_takes_a_direction_then_a_point_on_the_curve() {
        let mut s = two_level_session();
        s.start("stair").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Keyword("Arc".to_string())).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 0.0))).unwrap();
        // A quarter of the circle of radius 3 to the right of the start.
        s.input(Input::Point(Vec2::new(3.0, -3.0))).unwrap();
        let st = &s.doc().unwrap().arch.stairs[0];
        assert!((st.turn_radius + 3.0).abs() < 1e-9, "{}", st.turn_radius);
    }

    #[test]
    fn stair_tool_two_clicks_and_enter_make_a_stair() {
        let mut s = two_level_session();
        s.start("stair").unwrap();
        s.input(Input::Point(Vec2::new(9.0, 6.0))).unwrap();
        s.input(Input::Point(Vec2::new(9.0, 10.0))).unwrap();
        assert!(s.doc().unwrap().arch.stairs.is_empty(), "nothing is made before Enter");
        s.input(Input::Enter).unwrap();
        let stairs = s.doc().unwrap().arch.stairs.clone();
        assert_eq!(stairs.len(), 1);
        assert_eq!(stairs[0].from_level, 0);
        assert_eq!(stairs[0].to_level, 1);
    }

    #[test]
    fn stair_tool_defaults_its_levels_to_the_active_one_and_the_next() {
        let mut s = two_level_session();
        s.start("stair").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let st = &s.doc().unwrap().arch.stairs[0];
        assert_eq!(st.from_level, 0);
        assert_eq!(st.to_level, 1);
    }

    #[test]
    fn stair_tool_keywords_set_width_and_levels() {
        let mut s = two_level_session();
        s.start("stair").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 0.0))).unwrap();
        s.input(Input::Keyword("Width".to_string())).unwrap();
        s.input(Input::Text("1.2".to_string())).unwrap();
        s.input(Input::Keyword("To".to_string())).unwrap();
        s.input(Input::Text("Level 2".to_string())).unwrap();
        s.input(Input::Enter).unwrap();
        let st = &s.doc().unwrap().arch.stairs[0];
        assert!((st.width - 1.2).abs() < 1e-9);
        assert_eq!(st.to_level, 1);
    }

    #[test]
    fn stair_tool_says_when_there_is_no_level_above() {
        let mut s = new_session();
        s.start("stair").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some(), "the tool stays at its prompt");
        assert!(s.log.iter().any(|m| m == "Add a level first (Level tool)"), "{}", s.log.join(" | "));
        assert!(s.doc().unwrap().arch.stairs.is_empty());
    }

    #[test]
    fn stair_command_16_risers_for_two_levels() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1 })).unwrap();
        assert_eq!(r["id"].as_str().unwrap(), "s0");
        assert_eq!(r["risers"].as_u64(), Some(16));
        let riser_height = r["riserHeight"].as_f64().unwrap();
        let run = r["run"].as_f64().unwrap();
        assert!((riser_height - 0.16875).abs() < 1e-9);
        assert!((run - 3.81).abs() < 1e-6);
    }

    /// Push a 20 m square room on `level` centred on the origin.
    fn add_big_room(s: &mut Session, level: u32) {
        let d = s.doc_mut().unwrap();
        let polygon = vec![Vec2::new(-10.0, -10.0), Vec2::new(10.0, -10.0), Vec2::new(10.0, 10.0), Vec2::new(-10.0, 10.0)];
        d.arch.push_room(Room { name: "Hall".into(), level, polygon, ..Room::default() });
    }

    #[test]
    fn stair_without_levels_uses_first_and_last_level() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0 })).unwrap();
        assert_eq!(r["risers"].as_u64(), Some(16));
        let st = &s.doc().unwrap().arch.stairs[0];
        assert_eq!((st.from_level, st.to_level), (0, 1));
        // One level and no rise: nothing to derive, refused.
        let mut one = new_session();
        assert!(one.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0 })).is_err());
        assert_eq!(one.doc().unwrap().arch.stairs.len(), 0);
        // A present unknown level is still refused.
        assert!(s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "toLevel": 99 })).is_err());
    }

    /// Phase-5 check 02: a one-level plan's deck stair to grade, given only its rise. Both levels default to the one level
    /// (equal elevations), which is a stair, not an error, when the rise is given; it climbs to no upper floor, so no well.
    #[test]
    fn one_level_stair_with_a_rise_is_made_without_a_well() {
        let mut s = new_session();
        let r = s.execute("stair", &json!({ "start": [2.0, -0.5], "direction": 90.0, "width": 0.9, "totalRise": 0.9 })).unwrap();
        assert_eq!(r["risers"].as_u64(), Some(5));
        assert_eq!(r["well"].as_bool(), Some(false));
        let d = s.doc().unwrap();
        assert_eq!(d.arch.stairs.len(), 1);
        assert!(d.arch.stairs[0].well.is_empty());
        assert!(d.arch.railings.iter().all(|r| !(r.host == RailingHost::Well && !r.auto)));
        assert!(d.arch.rooms.iter().all(|r| r.room_type != RoomType::OpenBelow));
        // Without a rise, equal elevations still have nothing to climb.
        assert!(s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0 })).is_err());
    }

    #[test]
    fn deck_stair_to_grade_makes_no_well() {
        let mut s = two_level_session();
        add_big_room(&mut s, 0);
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 1, "toLevel": 0, "totalRise": 2.7 })).unwrap();
        // Behaviour changed: the pair is ordered by elevation (lower first), so the well is
        // cut, and the stair keeps it.
        assert_eq!(r["well"].as_bool(), Some(true));
        let d = s.doc().unwrap();
        assert_eq!((d.arch.stairs[0].from_level, d.arch.stairs[0].to_level), (0, 1));
        assert!(!d.arch.stairs[0].well.is_empty());
    }

    #[test]
    fn top_down_pair_is_ordered_not_refused() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 1, "toLevel": 0 })).unwrap();
        assert_eq!(r["risers"].as_u64(), Some(16));
        let st = &s.doc().unwrap().arch.stairs[0];
        assert_eq!((st.from_level, st.to_level), (0, 1));
    }

    /// Level 0 renamed Main at 2.7 m and a lower level made after it at 0.
    fn main_above_lower_session() -> Session {
        let mut s = two_level_session();
        let d = s.doc_mut().unwrap();
        d.arch.levels[0].name = "Main".into();
        d.arch.levels[0].elevation = 2.7;
        d.arch.levels[1].name = "Lower".into();
        d.arch.levels[1].elevation = 0.0;
        s
    }

    #[test]
    fn stair_orders_its_levels_by_elevation() {
        for (from, to) in [("Lower", "Main"), ("Main", "Lower")] {
            let mut s = main_above_lower_session();
            add_big_room(&mut s, 0);
            add_big_room(&mut s, 1);
            let r = s.execute("stair", &json!({ "start": [2.0, 1.0], "direction": 90.0, "fromLevel": from, "toLevel": to })).unwrap();
            assert_eq!(r["well"].as_bool(), Some(true), "{from} -> {to}");
            let d = s.doc().unwrap();
            let st = &d.arch.stairs[0];
            assert_eq!((st.from_level, st.to_level), (1, 0), "{from} -> {to}");
            let open = d.arch.rooms.iter().find(|r| r.room_type == RoomType::OpenBelow).unwrap();
            assert_eq!(open.level, 0);
            let main_hall = d.arch.rooms.iter().find(|r| r.level == 0 && r.name == "Hall").unwrap();
            assert_eq!(main_hall.holes.len(), 1);
        }
        // Equal elevations are still refused.
        let mut s = main_above_lower_session();
        s.doc_mut().unwrap().arch.levels[1].elevation = 2.7;
        assert!(s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1 })).is_err());
    }

    #[test]
    fn stair_from_an_upper_level_measures_headroom_from_its_base() {
        let mut s = two_level_session();
        let _ = s.execute("level", &json!({"above": 1}));
        s.execute("stair", &json!({ "start": [2.0, 1.0], "direction": 90.0, "fromLevel": 1, "toLevel": 2 })).unwrap();
        let st = &s.doc().unwrap().arch.stairs[0];
        let ys: Vec<f64> = st.well.iter().map(|v| v.y).collect();
        let (lo, hi) = (ys.iter().cloned().fold(f64::MAX, f64::min), ys.iter().cloned().fold(f64::MIN, f64::max));
        assert!((lo - 1.508).abs() < 1e-9 && (hi - 4.81).abs() < 1e-9, "{ys:?}");
        let xs: Vec<f64> = st.well.iter().map(|v| v.x).collect();
        assert!(xs.iter().all(|x| (x - 1.5).abs() < 1e-9 || (x - 2.5).abs() < 1e-9));
    }

    #[test]
    fn stair_well_becomes_a_hole_of_the_upper_room() {
        let mut s = two_level_session();
        add_big_room(&mut s, 0);
        add_big_room(&mut s, 1);
        s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1 })).unwrap();
        let d = s.doc().unwrap();
        let well = d.arch.stairs[0].well.clone();
        assert!(!well.is_empty());
        let upper = d.arch.rooms.iter().find(|r| r.level == 1 && r.name == "Hall").unwrap();
        assert_eq!(upper.holes, vec![well]);
        let lower = d.arch.rooms.iter().find(|r| r.level == 0).unwrap();
        assert!(lower.holes.is_empty());
    }

    #[test]
    fn stair_well_room_area_matches_the_flight() {
        let mut s = two_level_session();
        add_big_room(&mut s, 1);
        s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1 })).unwrap();
        let d = s.doc().unwrap();
        let well_area = ring_area(&d.arch.stairs[0].well);
        assert!(well_area > 0.0);
        let upper = d.arch.rooms.iter().find(|r| r.name == "Hall").unwrap();
        assert!((upper.interior_area - (400.0 - well_area)).abs() < 1e-6, "{}", upper.interior_area);
        let open = d.arch.rooms.iter().find(|r| r.room_type == RoomType::OpenBelow).unwrap();
        assert!((open.interior_area - well_area).abs() < 1e-6);
    }

    #[test]
    fn stair_command_refuses_unknown_level() {
        let mut s = new_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 99 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_command_refuses_spiral_shape() {
        let mut s = two_level_session();
        let r = s.execute(
            "stair",
            &json!({
                "start": [0.0, 0.0],
                "direction": 90.0,
                "fromLevel": 0,
                "toLevel": 1,
                "shape": "spiral",
            }),
        );
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_command_creates_well_room_and_guard() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1 })).unwrap();
        let d = s.doc().unwrap();
        assert!(r["well"].as_bool().unwrap());
        assert_eq!(d.arch.stairs.len(), 1);
        assert!(!d.arch.stairs[0].well.is_empty());
        assert_eq!(d.arch.stairs[0].well_room, Some(d.arch.rooms.last().unwrap().id));
        let room = d.arch.rooms.last().unwrap();
        assert_eq!(room.room_type, RoomType::OpenBelow);
        assert!(!room.polygon.is_empty());
        let guards: Vec<_> = d.arch.railings.iter().filter(|r| r.host == RailingHost::Well && !r.auto).collect();
        assert_eq!(guards.len(), 1);
        assert_eq!(guards[0].follows, Some(d.arch.stairs[0].id));
    }

    fn detail_stair(extra: Value) -> Value {
        let mut m = json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1 });
        if let (Some(a), Some(b)) = (m.as_object_mut(), extra.as_object()) {
            for (k, v) in b {
                a.insert(k.clone(), v.clone());
            }
        }
        m
    }

    #[test]
    fn stair_accepts_the_detail_params() {
        let mut s = two_level_session();
        let r = s
            .execute(
                "stair",
                &detail_stair(json!({
                    "openRisers": true, "stringers": "Center", "undersideDepth": 0.4, "railLeft": "ON", "railRight": "off", "planCutHeight": 1.5
                })),
            )
            .unwrap();
        assert_eq!(r["openRisers"], json!(true));
        assert_eq!(r["stringers"], json!("center"));
        assert_eq!(r["undersideDepth"], json!(0.4));
        assert_eq!(r["railLeft"], json!("on"));
        assert_eq!(r["railRight"], json!("off"));
        assert_eq!(r["planCutHeight"], json!(1.5));
        assert!(r["railings"].is_array());
        let st = &s.doc().unwrap().arch.stairs[0];
        assert!(st.open_risers);
        assert_eq!(st.stringers, Stringers::Centre);
        assert_eq!((st.rail_left, st.rail_right), (RailSetting::On, RailSetting::Off));
        // Defaults when absent.
        let mut s = two_level_session();
        let r = s.execute("stair", &detail_stair(json!({}))).unwrap();
        assert_eq!(r["stringers"], json!("two"));
        assert_eq!(r["railLeft"], json!("auto"));
    }

    #[test]
    fn stair_refuses_bad_detail_params() {
        for bad_params in [
            json!({"openRisers": "yes"}),
            json!({"stringers": "three"}),
            json!({"stringers": 2}),
            json!({"undersideDepth": 0.1}),
            json!({"undersideDepth": 1.5}),
            json!({"undersideDepth": "0.4"}),
            json!({"railLeft": "maybe"}),
            json!({"railRight": true}),
            json!({"planCutHeight": 0.2}),
            json!({"planCutHeight": 3.5}),
            json!({"planCutHeight": 1e308}),
        ] {
            let mut s = two_level_session();
            assert!(s.execute("stair", &detail_stair(bad_params.clone())).is_err(), "{bad_params}");
            let a = &s.doc().unwrap().arch;
            assert!(a.stairs.is_empty() && a.rooms.is_empty() && a.railings.is_empty(), "{bad_params}");
        }
    }

    #[test]
    fn stair_edit_changes_only_given_fields_and_is_one_undo_step() {
        let mut s = two_level_session();
        s.execute("stair", &detail_stair(json!({"openRisers": true, "stringers": "center"}))).unwrap();
        let r = s.execute("stair.edit", &json!({"id": "s0", "stringers": "none", "planCutHeight": 2.0})).unwrap();
        assert_eq!(r["stair"], json!("s0"));
        assert_eq!(r["stringers"], json!("none"));
        assert_eq!(r["openRisers"], json!(true));
        assert_eq!(r["planCutHeight"], json!(2.0));
        assert!(r["railings"].is_array());
        let st = &s.doc().unwrap().arch.stairs[0];
        assert_eq!((st.stringers, st.open_risers, st.plan_cut), (Stringers::None, true, 2.0));
        assert_eq!(s.undo().unwrap(), Some("Edit Stair".to_string()));
        let st = &s.doc().unwrap().arch.stairs[0];
        assert_eq!((st.stringers, st.open_risers, st.plan_cut), (Stringers::Centre, true, 1.2));
        // The bare number names the stair too.
        s.execute("stair.edit", &json!({"id": 0, "undersideDepth": 0.5})).unwrap();
        assert_eq!(s.doc().unwrap().arch.stairs[0].underside, 0.5);
    }

    #[test]
    fn stair_edit_refuses_unknown_ids_and_empty_edits() {
        let mut s = two_level_session();
        s.execute("stair", &detail_stair(json!({}))).unwrap();
        let before = s.doc().unwrap().arch.stairs.clone();
        for bad_params in [
            json!({"id": "s9", "stringers": "none"}),
            json!({"id": "w0", "stringers": "none"}),
            json!({"stringers": "none"}),
            json!({"id": "s0"}),
            json!({"id": "s0", "colour": "red"}),
            json!({"id": "s0", "stringers": "none", "undersideDepth": 9.0}),
        ] {
            assert!(s.execute("stair.edit", &bad_params).is_err(), "{bad_params}");
            assert_eq!(s.doc().unwrap().arch.stairs, before, "{bad_params}");
        }
    }

    #[test]
    fn stair_edit_of_a_rail_setting_keeps_drawn_railings_and_the_well_guard() {
        let mut s = two_level_session();
        s.execute("stair", &detail_stair(json!({}))).unwrap();
        s.execute("railing", &json!({"points": [[10.0, 0.0], [14.0, 0.0]]})).unwrap();
        let before: Vec<_> = s.doc().unwrap().arch.railings.iter().filter(|r| !r.auto).cloned().collect();
        assert_eq!(before.len(), 2);
        let r = s.execute("stair.edit", &json!({"id": "s0", "railLeft": "off"})).unwrap();
        assert!(r["railings"].is_array());
        let after: Vec<_> = s.doc().unwrap().arch.railings.iter().filter(|r| !r.auto).cloned().collect();
        assert_eq!(before, after);
        assert_eq!(s.doc().unwrap().arch.stairs[0].rail_left, RailSetting::Off);
    }

    #[test]
    fn stair_command_writes_one_undo_step() {
        let mut s = two_level_session();
        let _ = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1 }));
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 1);
        assert_eq!(s.undo().unwrap(), Some("Stair".to_string()));
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_command_refuses_same_level() {
        let mut s = new_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 0 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_command_explicit_rise() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1, "totalRise": 1.0 })).unwrap();
        // 1.0 m rise: n=6 gives 0.1667 m risers (closest to 0.16875 without exceeding 0.196)
        assert_eq!(r["risers"].as_u64(), Some(6));
        let riser_height = r["riserHeight"].as_f64().unwrap();
        assert!((riser_height - 1.0 / 6.0).abs() < 1e-9);
    }

    #[test]
    fn stair_command_level_by_name() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": "Level 1", "toLevel": "Level 2" })).unwrap();
        assert_eq!(r["risers"].as_u64(), Some(16));
    }

    #[test]
    fn stair_command_width_zero() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "width": 0.0, "fromLevel": 0, "toLevel": 1 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_command_width_too_large() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "width": 5.1, "fromLevel": 0, "toLevel": 1 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_command_refuses_nan_start() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [f64::NAN, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_command_null_levels_treated_as_absent() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": null, "toLevel": null })).unwrap();
        assert_eq!(r["risers"].as_u64(), Some(16));
        let st = &s.doc().unwrap().arch.stairs[0];
        assert_eq!((st.from_level, st.to_level), (0, 1));
    }

    #[test]
    fn stair_command_three_levels_stair_between_first_and_last() {
        let mut s = two_level_session();
        let _ = s.execute("level", &json!({"above": 1}));
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0 })).unwrap();
        let st = &s.doc().unwrap().arch.stairs[0];
        assert_eq!((st.from_level, st.to_level), (0, 2));
        // Rise is 5.4 m (2 levels × 2.7 m); n minimises |5.4/n - 0.16875|
        // n=32 gives 0.16875 exactly
        assert_eq!(r["risers"].as_u64(), Some(32));
    }

    #[test]
    fn stair_command_well_with_no_containing_room() {
        let mut s = two_level_session();
        // No rooms on upper level — well is created but no hole is added
        s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1 })).unwrap();
        let d = s.doc().unwrap();
        assert!(!d.arch.stairs[0].well.is_empty());
        // Open Below room exists but no other room has a hole
        let other_rooms: Vec<_> = d.arch.rooms.iter().filter(|r| r.room_type != RoomType::OpenBelow).collect();
        assert!(other_rooms.iter().all(|r| r.holes.is_empty()));
    }

    #[test]
    fn stair_command_width_boundary_five() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "width": 5.0, "fromLevel": 0, "toLevel": 1 })).unwrap();
        assert_eq!(s.doc().unwrap().arch.stairs[0].width, 5.0);
    }

    #[test]
    fn stair_command_brings_its_automatic_side_railings() {
        let mut s = two_level_session();
        // Stair with well
        s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1 })).unwrap();
        let d = s.doc().unwrap();

        // Well guard
        let guards: Vec<_> = d.arch.railings.iter().filter(|r| r.host == RailingHost::Well && !r.auto).collect();
        assert_eq!(guards.len(), 1);

        // Auto side railings
        let auto_rails: Vec<_> = d.arch.railings.iter().filter(|r| r.auto && r.follows == Some(d.arch.stairs[0].id)).collect();
        assert_eq!(auto_rails.len(), 2);
        assert!(auto_rails.iter().any(|r| r.host == RailingHost::StairLeft));
        assert!(auto_rails.iter().any(|r| r.host == RailingHost::StairRight));
        assert!(auto_rails.iter().all(|r| r.level == 0));

        // Deck stair to grade
        let mut s2 = two_level_session();
        s2.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 1, "toLevel": 0, "totalRise": 2.7 })).unwrap();
        let d2 = s2.doc().unwrap();

        // The stair creates a well (levels ordered by elevation), so it has a guard
        let guards2: Vec<_> = d2.arch.railings.iter().filter(|r| r.host == RailingHost::Well && !r.auto).collect();
        assert_eq!(guards2.len(), 1);

        // Auto side railings
        let auto_rails2: Vec<_> = d2.arch.railings.iter().filter(|r| r.auto && r.follows == Some(d2.arch.stairs[0].id)).collect();
        assert_eq!(auto_rails2.len(), 2);
    }

    #[test]
    fn stair_orders_levels_given_by_name_top_down() {
        let mut s = two_level_session();
        let d = s.doc_mut().unwrap();
        d.arch.levels[0].name = "Upper".into();
        d.arch.levels[1].name = "Lower".into();
        // Upper is at 0, Lower is at 2.7 (inverted elevations)
        d.arch.levels[0].elevation = 0.0;
        d.arch.levels[1].elevation = 2.7;
        add_big_room(&mut s, 0);
        add_big_room(&mut s, 1);
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": "Upper", "toLevel": "Lower" })).unwrap();
        assert_eq!(r["risers"].as_u64(), Some(16));
        let st = &s.doc().unwrap().arch.stairs[0];
        // from_level should be 0 (Upper, elevation 0), to_level should be 1 (Lower, elevation 2.7)
        assert_eq!((st.from_level, st.to_level), (0, 1));
    }

    #[test]
    fn stair_refuses_equal_elevations_different_indices() {
        let mut s = two_level_session();
        // Make both levels have the same elevation but different indices
        s.doc_mut().unwrap().arch.levels[1].elevation = 0.0;
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_with_level_name_that_is_a_number_beyond_index() {
        let mut s = two_level_session();
        let d = s.doc_mut().unwrap();
        d.arch.levels[0].name = "Level 1".into();
        d.arch.levels[1].name = "2".into(); // Name is "2", but index 2 doesn't exist
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "fromLevel": "Level 1", "toLevel": "2" })).unwrap();
        assert_eq!(r["risers"].as_u64(), Some(16));
        let st = &s.doc().unwrap().arch.stairs[0];
        assert_eq!((st.from_level, st.to_level), (0, 1));
    }

    #[test]
    fn stair_refuses_nan_direction() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": f64::NAN, "fromLevel": 0, "toLevel": 1 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_accepts_plan_cut_boundaries() {
        let mut s = two_level_session();
        let r = s.execute("stair", &detail_stair(json!({ "planCutHeight": 0.3 }))).unwrap();
        assert_eq!(r["planCutHeight"], json!(0.3));
        let mut s2 = two_level_session();
        let r2 = s2.execute("stair", &detail_stair(json!({ "planCutHeight": 3.0 }))).unwrap();
        assert_eq!(r2["planCutHeight"], json!(3.0));
        // Just outside the boundaries are refused.
        let mut s3 = two_level_session();
        assert!(s3.execute("stair", &detail_stair(json!({ "planCutHeight": 0.29 }))).is_err());
        let mut s4 = two_level_session();
        assert!(s4.execute("stair", &detail_stair(json!({ "planCutHeight": 3.01 }))).is_err());
    }

    #[test]
    fn stair_edit_with_json_number_id() {
        let mut s = two_level_session();
        s.execute("stair", &detail_stair(json!({}))).unwrap();
        let r = s.execute("stair.edit", &json!({"id": 0, "stringers": "none"})).unwrap();
        assert_eq!(r["stair"], json!("s0"));
        assert_eq!(r["stringers"], json!("none"));
        assert_eq!(s.doc().unwrap().arch.stairs[0].stringers, Stringers::None);
    }

    #[test]
    fn stair_roof_foundation_commands_sit_in_their_menu_groups() {
        let cases: &[(&str, &[&str])] = &[
            ("stair", &["Architecture", "Stairs and Railings", "Stair"]),
            ("stair.edit", &["Architecture", "Stairs and Railings", "Edit Stair"]),
            ("railing", &["Architecture", "Stairs and Railings", "Railing"]),
            ("roofauto", &["Architecture", "Roof and Ceilings", "Roof", "Automatic"]),
            ("roofplane", &["Architecture", "Roof and Ceilings", "Roof", "Plane"]),
            ("tray", &["Architecture", "Roof and Ceilings", "Tray Ceiling"]),
            ("tray.edit", &["Architecture", "Roof and Ceilings", "Edit Tray"]),
            ("tray.delete", &["Architecture", "Roof and Ceilings", "Delete Tray"]),
            ("soffit", &["Architecture", "Roof and Ceilings", "Soffit"]),
            ("soffit.edit", &["Architecture", "Roof and Ceilings", "Edit Soffit"]),
            ("soffit.delete", &["Architecture", "Roof and Ceilings", "Delete Soffit"]),
            ("foundation", &["Architecture", "Foundation and Deck", "Foundation"]),
            ("foundation.edit", &["Architecture", "Foundation and Deck", "Edit Foundation"]),
            ("foundation.delete", &["Architecture", "Foundation and Deck", "Delete Foundation"]),
            ("deck", &["Architecture", "Foundation and Deck", "Deck"]),
            ("deck.edit", &["Architecture", "Foundation and Deck", "Edit Deck"]),
        ];

        for (id, expected) in cases {
            if let Some(cmd) = crate::cmd::command_specs().iter().find(|c| c.id == *id) {
                assert_eq!(cmd.menu, *expected);
            } else {
                assert!(false, "missing command {id}");
            }
        }
    }

    #[test]
    fn stair_tool_refuses_coincident_start_and_direction() {
        let mut s = two_level_session();
        s.start("stair").unwrap();
        s.input(Input::Point(Vec2::new(9.0, 6.0))).unwrap();
        s.input(Input::Point(Vec2::new(9.0, 6.0))).unwrap();
        assert!(s.doc().unwrap().arch.stairs.is_empty(), "nothing is made for coincident points");
    }

    #[test]
    fn stair_tool_refuses_nan_start_point() {
        let mut s = two_level_session();
        s.start("stair").unwrap();
        s.input(Input::Point(Vec2::new(f64::NAN, 6.0))).unwrap();
        assert!(s.doc().unwrap().arch.stairs.is_empty(), "nothing is made for NaN start");
    }

    #[test]
    fn stair_tool_cancel_at_any_stage() {
        let mut s = two_level_session();
        s.start("stair").unwrap();
        s.input(Input::Point(Vec2::new(9.0, 6.0))).unwrap();
        s.input(Input::Cancel).unwrap();
        assert!(s.doc().unwrap().arch.stairs.is_empty(), "cancel leaves no stair");
    }

    #[test]
    fn stair_command_refuses_string_width() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "width": "1.0", "fromLevel": 0, "toLevel": 1 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_command_refuses_nan_width() {
        let mut s = two_level_session();
        // JSON has no NaN; a boolean width is not a number and is refused.
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "width": true, "fromLevel": 0, "toLevel": 1 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_command_refuses_infinite_width() {
        let mut s = two_level_session();
        // JSON has no Infinity; a width above the maximum is refused.
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "width": 5.0001, "fromLevel": 0, "toLevel": 1 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_command_refuses_infinite_rise() {
        let mut s = two_level_session();
        // JSON has no Infinity; a zero rise is not positive and is refused.
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "totalRise": 0.0, "fromLevel": 0, "toLevel": 1 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_command_direction_360_is_full_circle() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 360.0, "fromLevel": 0, "toLevel": 1 })).unwrap();
        assert_eq!(r["risers"].as_u64(), Some(16));
        let st = &s.doc().unwrap().arch.stairs[0];
        let expected = 2.0 * PI;
        assert!((st.direction - expected).abs() < 1e-9);
    }

    #[test]
    fn stair_command_accepts_zero_direction() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 0.0, "fromLevel": 0, "toLevel": 1 })).unwrap();
        assert_eq!(r["risers"].as_u64(), Some(16));
        let st = &s.doc().unwrap().arch.stairs[0];
        assert!((st.direction - 0.0).abs() < 1e-9);
    }

    #[test]
    fn stair_command_direction_normalizes_past_full_circle() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 720.0, "fromLevel": 0, "toLevel": 1 })).unwrap();
        assert_eq!(r["risers"].as_u64(), Some(16));
        let st = &s.doc().unwrap().arch.stairs[0];
        // 720 degrees = 4π radians, which is a full two turns back to +x
        let expected = 2.0 * PI;
        assert!((st.direction - expected).abs() < 1e-9);
    }

    #[test]
    fn stair_command_refuses_one_element_start() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0], "direction": 90.0, "fromLevel": 0, "toLevel": 1 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_command_refuses_negative_tread() {
        let mut s = two_level_session();
        let r = s.execute("stair", &json!({ "start": [0.0, 0.0], "direction": 90.0, "treadDepth": -0.1, "fromLevel": 0, "toLevel": 1 }));
        assert!(r.is_err());
        assert_eq!(s.doc().unwrap().arch.stairs.len(), 0);
    }

    #[test]
    fn stair_tool_enter_before_start_stays_at_prompt() {
        let mut s = two_level_session();
        s.start("stair").unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some(), "Enter before start stays at prompt");
        assert!(s.doc().unwrap().arch.stairs.is_empty());
    }

    #[test]
    fn stair_tool_invalid_width_text_stays_at_prompt() {
        let mut s = two_level_session();
        s.start("stair").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 0.0))).unwrap();
        s.input(Input::Keyword("Width".to_string())).unwrap();
        s.input(Input::Text("abc".to_string())).unwrap();
        assert!(s.current_prompt().is_some(), "invalid width stays at prompt");
        assert!(s.doc().unwrap().arch.stairs.is_empty());
    }

    #[test]
    fn stair_tool_refuses_huge_width() {
        let mut s = two_level_session();
        s.start("stair").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 0.0))).unwrap();
        s.input(Input::Keyword("Width".to_string())).unwrap();
        s.input(Input::Text("100".to_string())).unwrap();
        assert!(s.current_prompt().is_some(), "huge width stays at prompt");
    }

    #[test]
    fn stair_tool_refuses_negative_width() {
        let mut s = two_level_session();
        s.start("stair").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(1.0, 0.0))).unwrap();
        s.input(Input::Keyword("Width".to_string())).unwrap();
        s.input(Input::Text("-1".to_string())).unwrap();
        assert!(s.current_prompt().is_some(), "negative width stays at prompt");
    }
}
