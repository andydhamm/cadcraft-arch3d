//! The `roofauto` command: generate automatic roofs from walls.

use super::level_ref::given_level;
use super::roofstyle::{OwnEaves, own_eaves, refusal, shape_params, trim_params, with_not_built};
use crate::cmd::{CommandSpec, bad, f64_or};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};
use cadcraft_arch::roof::{RoofError, build_roof, fit_roof, fit_roof_or_plain, style_refusal, top_level};
use cadcraft_arch::roof_storeys::Fit;
use cadcraft_doc::{
    Drawing,
    arch::{ArchId, ArchModel, Parapet, Roof, RoofDirective, RoofShape, RoofStyle, Wall},
};
use serde_json::{Value, json};

/// Command specs for the roofauto module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("roofauto", "Roof Automatic", run_roofauto)
            .menu(&["Architecture", "Roof and Ceilings", "Roof", "Automatic"])
            .alias(&["ra"])
            .interactive(|_| Ok(Box::new(RoofAutoM::default()))),
        CommandSpec::new("wall.gable", "Gable End", run_wall_gable).menu(&["Architecture", "Roof and Ceilings", "Gable End"]),
    ]
}

/// Interactive `roofauto` machine. With no automatic roof on the top level the click builds one at
/// once with the stored defaults and finishes in `begin`; with one, it offers `Pitch`, `Overhang`
/// (each a typed value, default the current one), `Style` and what the style adds, and Enter rebuilds.
#[derive(Default)]
pub struct RoofAutoM {
    /// Pitch rise per 12 of run, once typed.
    rise: Option<f64>,
    overhang: Option<f64>,
    /// The style, once chosen, with the settings typed since.
    shape: Option<RoofShape>,
    /// The option waiting for its typed value.
    asking: Option<Ask>,
}

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Pitch,
    Overhang,
    Style,
    Parapet,
    Crown,
    Break,
}

/// The styles as the prompt offers them.
const STYLE_WORDS: [&str; 10] = ["Hip", "Gable", "Shed", "Flat", "gaMbrel", "maNsard", "Dutch", "haLfhip", "Arched", "Curved"];

impl RoofAutoM {
    fn shape(&self, s: &Session) -> RoofShape {
        self.shape.clone().or_else(|| existing_auto(s).map(|r| r.shape)).unwrap_or_default()
    }

    /// The setting the chosen style adds to the prompt.
    fn extra(&self, s: &Session) -> Option<(&'static str, Ask)> {
        match self.shape(s).style {
            RoofStyle::Flat => Some(("paRapet", Ask::Parapet)),
            RoofStyle::Arched | RoofStyle::Curved => Some(("Rise", Ask::Crown)),
            RoofStyle::Gambrel | RoofStyle::Mansard | RoofStyle::DutchGable | RoofStyle::HalfHip => Some(("Break", Ask::Break)),
            _ => None,
        }
    }

    /// Rise per 12: typed, else the chosen style's own, else the roof's.
    fn rise_now(&self, s: &Session, cur: &Roof) -> f64 {
        let chosen = self.shape(s).style;
        let own = if chosen == cur.shape.style { rise_per_12(cur) } else { chosen.default_rise() };
        self.rise.unwrap_or(own)
    }

    fn choose_style(&mut self, s: &Session, word: &str) -> Result<()> {
        let prompt = Prompt::new("", Accept::TEXT).kw(&STYLE_WORDS);
        let at = prompt.match_keyword(word).and_then(|k| STYLE_WORDS.iter().position(|w| *w == k));
        let style = at.and_then(|i| RoofStyle::ALL.get(i).copied()).or_else(|| RoofStyle::parse(word));
        let style = style.ok_or_else(|| EngineError::Other("Choose one of the roof styles.".into()))?;
        let now = self.shape(s);
        self.shape = Some(if now.style == style { now } else { RoofShape { style, ..Default::default() } });
        self.asking = None;
        Ok(())
    }

    /// Take the typed number `n` for the option being asked.
    fn take(&mut self, s: &Session, ask: Ask, n: f64) {
        let mut shape = self.shape(s);
        match ask {
            Ask::Pitch => self.rise = Some(n),
            Ask::Overhang => self.overhang = Some(n),
            Ask::Parapet => shape.parapet = (n != 0.0).then(|| Parapet { height: n, ..shape.parapet.unwrap_or_default() }),
            Ask::Crown => shape.rise = Some(n),
            Ask::Break => shape.break_height = Some(n),
            Ask::Style => {}
        }
        if !matches!(ask, Ask::Pitch | Ask::Overhang) {
            self.shape = Some(shape);
        }
        self.asking = None;
    }
}

/// The automatic roof on the level a click builds on, if any.
fn existing_auto(s: &Session) -> Option<Roof> {
    let d = s.doc().ok()?;
    let level = top_level(&d.arch);
    d.arch.roofs.iter().find(|r| r.level == level && !r.manual).cloned()
}

/// An engine refusal as a re-prompt message (no `invalid parameters for` lead).
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    }
}

/// The one line logged for a finished build.
fn made_line(r: &Value, pitch: &str) -> String {
    if r.get("handEdited").and_then(Value::as_bool) == Some(true) {
        return "Roof left as it is: it was edited by hand.".to_string();
    }
    if r.get("manual").and_then(Value::as_bool) == Some(true) {
        return "Roof left as it is: it is manual.".to_string();
    }
    let planes = r.get("planes").and_then(Value::as_u64).unwrap_or(0);
    format!("Roof Automatic made {planes} roof planes at pitch {pitch}.")
}

/// The message of an engine refusal, ready to be echoed at the prompt: the
/// `invalid parameters for` lead stripped for `BadParams`, the `Other` message
/// as is.
fn refusal_message(e: &EngineError) -> String {
    match e {
        EngineError::Other(m) => m.clone(),
        EngineError::BadParams { msg, .. } => msg.clone(),
        other => format!("{other:?}"),
    }
}

/// Rise per 12 of run for a roof.
fn rise_per_12(r: &Roof) -> f64 {
    if r.pitch_run.is_finite() && r.pitch_run > 0.0 { r.pitch_rise * 12.0 / r.pitch_run } else { 6.0 }
}

impl Interactive for RoofAutoM {
    fn name(&self) -> &'static str {
        "roofauto"
    }

    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        if existing_auto(s).is_some() {
            return Ok(Step::Continue);
        }
        match s.execute("roofauto", &json!({})) {
            Ok(r) => {
                let line = made_line(&r, "6:12");
                s.echo(line);
                Ok(Step::Done)
            }
            // A refusal on the first build (no buildable walls) is echoed and the
            // tool finishes rather than being left running with nothing to do.
            Err(e) => {
                s.echo(refusal_message(&e));
                Ok(Step::Done)
            }
        }
    }

    fn prompt(&self, s: &Session) -> Prompt {
        let cur = existing_auto(s).unwrap_or_default();
        match self.asking {
            Some(Ask::Pitch) => Prompt::new(format!("Enter pitch rise per 12 of run <{}>:", self.rise_now(s, &cur)), Accept::TEXT),
            Some(Ask::Overhang) => Prompt::new(format!("Enter overhang <{}>:", self.overhang.unwrap_or(cur.overhang)), Accept::TEXT),
            Some(Ask::Style) => Prompt::new("Enter roof style", Accept::TEXT).kw(&STYLE_WORDS).default(self.shape(s).style.key()),
            Some(Ask::Parapet) => {
                Prompt::new("Enter parapet height, 0 for none", Accept::TEXT).default(self.shape(s).parapet.map_or(0.0, |p| p.height).to_string())
            }
            Some(Ask::Crown) => Prompt::new("Enter rise from eave to ridge", Accept::TEXT),
            Some(Ask::Break) => Prompt::new("Enter height above the eave where the slope changes", Accept::TEXT),
            None => {
                let mut words = vec!["Pitch", "Overhang", "Style"];
                words.extend(self.extra(s).map(|(w, _)| w));
                Prompt::new("Press Enter to rebuild the roof", Accept::TEXT).kw(&words)
            }
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Keyword(k) | Input::Text(k) if self.asking.is_none() && !k.trim().is_empty() => {
                let word = self.prompt(s).match_keyword(&k);
                let extra = self.extra(s).filter(|(w, _)| word.as_deref() == Some(*w)).map(|(_, ask)| ask);
                self.asking = Some(match word.as_deref() {
                    Some("Pitch") => Ask::Pitch,
                    Some("Overhang") => Ask::Overhang,
                    Some("Style") => Ask::Style,
                    _ => extra.ok_or_else(|| EngineError::Other("Choose one of the options, or press Enter.".into()))?,
                });
                Ok(Step::Continue)
            }
            Input::Keyword(k) | Input::Text(k) if self.asking == Some(Ask::Style) && !k.trim().is_empty() => {
                self.choose_style(s, k.trim())?;
                Ok(Step::Continue)
            }
            Input::Text(t) if self.asking.is_some() => {
                let v = t.trim();
                if v.is_empty() {
                    self.asking = None;
                    return Ok(Step::Continue);
                }
                let Some(n) = v.parse::<f64>().ok().filter(|n| n.is_finite()) else {
                    // A typed value that is not a number is not a dead end: echo the
                    // problem and keep the tool at the prompt so the user can retry.
                    s.echo("Enter a number.");
                    return Ok(Step::Continue);
                };
                if let Some(ask) = self.asking {
                    self.take(s, ask, n);
                }
                Ok(Step::Continue)
            }
            Input::Enter | Input::Text(_) | Input::Keyword(_) => {
                if self.asking.take().is_some() {
                    return Ok(Step::Continue);
                }
                let cur = existing_auto(s).unwrap_or_default();
                let rise12 = self.rise_now(s, &cur);
                let shape = self.shape(s);
                let mut params = json!({
                    "pitch": rise12,
                    "overhang": self.overhang.unwrap_or(cur.overhang),
                    "thickness": cur.thickness,
                    "soffit": cur.soffit,
                    "style": shape.style.key(),
                    "parapetHeight": shape.parapet.map_or(0.0, |p| p.height),
                    "rise": shape.rise,
                    "breakHeight": shape.break_height,
                });
                // A fascia named here would go over the ends of the rafter tails.
                if !cur.fascia {
                    params["fascia"] = json!(false);
                }
                let r = match s.execute("roofauto", &params) {
                    Ok(r) => r,
                    Err(e) => {
                        // A refusal from the command while the tool runs is a re-prompt,
                        // not a dead end: echo the stripped message and stay at the prompt.
                        s.echo(refusal_message(&e));
                        return Ok(Step::Continue);
                    }
                };
                let line = made_line(&r, &format!("{rise12}:12"));
                s.echo(line);
                Ok(Step::Done)
            }
            _ => Ok(Step::Continue),
        }
    }
}

/// Change what the roof does over wall `id` and make the automatic roofs again; how many there were. Refused, with
/// nothing changed, when a roof that wall stands under cannot be made so.
pub(super) fn change_end(s: &mut Session, id: ArchId, change: impl Fn(&mut Wall)) -> Result<usize> {
    let model = &s.doc()?.arch;
    let mut trial = model.clone();
    trial.walls.iter_mut().filter(|w| w.id == id).for_each(change);
    let over = |r: &&Roof| !r.manual && !r.hand_edited && super::delete::outside_walls(model, r.level).0.contains(&id);
    // What the style cannot do is refused also where a higher storey hides it for now.
    for roof in trial.roofs.iter().chain(&trial.covered_roofs).filter(over) {
        if let Some(e) = style_refusal(&trial, roof.level, roof)
            && style_refusal(model, roof.level, roof).is_none()
        {
            return Err(refusal(e));
        }
    }
    let mut levels = Vec::new();
    for roof in trial.roofs.iter().filter(over) {
        // One over walls that stand round no outline stays as it is.
        match build_roof(&trial, roof.level, roof) {
            Ok(_) => {}
            Err(RoofError::BadFootprint) if has_loose_walls(&trial, roof.level) => {}
            Err(e) => return Err(refusal(e)),
        }
        levels.push(roof.level);
    }
    let doc = s.doc_mut()?;
    doc.arch = trial;
    let done = refresh_auto_roofs_on(doc, |l| levels.contains(&l));
    doc.touch_arch();
    let rebuilt = done.rebuilt;
    done.tell(s);
    Ok(rebuilt)
}

/// Run `wall.gable`: set one wall's roof directive and rebuild the automatic roofs with it.
fn run_wall_gable(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "wall.gable";
    let obj = p.as_object().ok_or_else(|| bad(cmd, "parameters must be an object"))?;
    let id_str = obj.get("id").and_then(Value::as_str).ok_or_else(|| bad(cmd, "`id` must be a wall id such as `w1`"))?;
    let id = id_str.parse::<ArchId>().map_err(|_| bad(cmd, format!("invalid wall id `{id_str}`")))?;

    // Strictly require a boolean for `gable`.
    let gable_val = obj.get("gable").ok_or_else(|| bad(cmd, "`gable` is required"))?;
    let gable = gable_val.as_bool().ok_or_else(|| bad(cmd, "`gable` must be true or false"))?;

    let directive = if gable { RoofDirective::Gable } else { RoofDirective::Hip };
    if s.doc()?.arch.wall(id).is_none() {
        return Err(bad(cmd, format!("wall `{id_str}` not found")));
    }
    let rebuilt = change_end(s, id, |w| w.roof_directive = directive)?;
    Ok(json!({"wall": cadcraft_doc::arch::wall_label(id), "roof": if gable { "gable" } else { "hip" }, "roofsRebuilt": rebuilt}))
}

/// Run the `roofauto` command from JSON parameters.
fn run_roofauto(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "roofauto";

    // Parse and validate parameters
    let mut kept = stored_roof(s, p)?;
    kept.restate_in_12();
    let shape = shape_params(cmd, &s.doc()?.arch, p, &kept.shape)?;
    let trim = trim_params(cmd, p, &kept.trim)?;
    let pitch_run = 12.0;
    let pitch_rise = f64_or(p, "pitch", shape.style.default_rise());
    let overhang = f64_or(p, "overhang", 0.0);
    let thickness = f64_or(p, "thickness", 0.2);
    let fascia = p.get("fascia").and_then(Value::as_bool).unwrap_or(true);
    let soffit = p.get("soffit").and_then(Value::as_bool).unwrap_or(true);

    if !pitch_rise.is_finite() || pitch_rise < 0.0 {
        return Err(bad(cmd, "`pitch` must be finite and non-negative"));
    }
    if !overhang.is_finite() || overhang < 0.0 || overhang > 5.0 {
        return Err(bad(cmd, "overhang must be between 0 and 5"));
    }
    if !thickness.is_finite() || thickness <= 0.0 || thickness > 2.0 {
        return Err(bad(cmd, "`thickness` must be between 0 and 2"));
    }

    // Parse level
    let level = given_level(cmd, "level", &s.doc()?.arch, p)?;

    // Parse per-wall directives
    let mut directives: Vec<WallEnd> = Vec::new();
    if let Some(walls_val) = p.get("walls") {
        if let Some(arr) = walls_val.as_array() {
            for w in arr {
                let wall_id_str = w.get("wall").and_then(Value::as_str).ok_or_else(|| bad(cmd, "each wall directive needs a `wall` id"))?;
                let wall_id = wall_id_str.parse::<ArchId>().map_err(|_| bad(cmd, format!("invalid wall id `{wall_id_str}`")))?;

                // Check if wall exists
                let doc = s.doc()?;
                if doc.arch.walls.iter().all(|w| w.id != wall_id) {
                    return Err(bad(cmd, format!("wall `{wall_id_str}` not found")));
                }

                let directive_str = w.get("roof").and_then(Value::as_str).unwrap_or("auto");
                let directive = RoofDirective::parse(directive_str).ok_or_else(|| bad(cmd, format!("unknown directive `{directive_str}`")))?;

                let w_pitch = w.get("pitch").and_then(Value::as_f64).filter(|v| v.is_finite());
                let eaves = own_eaves(cmd, w)?;

                directives.push((wall_id, directive, w_pitch, eaves));
            }
        }
    }

    // Determine target level
    let target_level = level.unwrap_or(top_level(&s.doc()?.arch));

    // Build roof on a copy of the model to validate: the walls that stay, not the drawing as it stands.
    let mut model = match cadcraft_arch::stage::at_stage(&s.doc()?.arch, cadcraft_arch::stage::Stage::After) {
        Some(staged) => staged,
        None => s.doc()?.arch.clone(),
    };

    // Apply directives to walls in the model copy
    super::roofstyle::restate_in_12(&mut model, target_level);
    apply_ends(&mut model, &directives);

    // Construct a temporary Roof object for build_roof
    let temp_roof = Roof {
        id: ArchId(0), // Dummy ID for validation
        level: target_level,
        pitch_rise,
        pitch_run,
        overhang,
        thickness,
        fascia,
        soffit,
        shape,
        trim,
        ..Default::default()
    };

    let (built_roof, fit) = fit_roof(&model, target_level, &temp_roof).map_err(refusal)?;

    // Apply to document
    let mut doc = s.doc_mut()?;
    // Roofs add their save-time proxy layer on first use; a fresh drawing carries no
    // arch layers.
    doc.ensure_layer("A-ROOF");
    let (mut rebuilt, mut unset) = (false, 0);
    let seated = cadcraft_arch::ceiling::seated_ceiling_items(&doc.arch, target_level);

    super::roofstyle::restate_in_12(&mut doc.arch, target_level);

    // Find existing roof for this level
    let existing_idx = doc.arch.roofs.iter().position(|r| r.level == target_level);

    if let Some(idx) = existing_idx {
        if doc.arch.roofs[idx].hand_edited {
            return Ok(json!({"handEdited": true, "rebuilt": false}));
        }
        if doc.arch.roofs[idx].manual {
            return Ok(json!({"manual": true, "rebuilt": false}));
        }
        // Replace. The roof just asked for does not inherit the mark of the one it
        // replaces: a demolished roof asked for again is a new roof, and stands.
        let mut new_roof = built_roof;
        new_roof.id = doc.arch.roofs[idx].id;
        let had_mark = doc.arch.status_of("roof", new_roof.id).is_some();
        new_roof.covering = doc.arch.roofs[idx].covering;
        new_roof.framing.clone_from(&doc.arch.roofs[idx].framing);
        unset = cadcraft_arch::frame::follow(&doc.arch.roofs[idx], &mut new_roof);
        let roof_id = new_roof.id;
        doc.arch.roofs[idx] = new_roof;
        if had_mark {
            doc.arch.set_status("roof", roof_id, Some(cadcraft_doc::arch::ObjectStatus::New));
        }
        rebuilt = true;
    } else {
        // Push new
        let new_id = doc.arch.next_roof_id;
        let mut new_roof = built_roof;
        new_roof.id = ArchId(new_id);
        doc.arch.roofs.push(new_roof);
        doc.arch.next_roof_id = doc.arch.next_roof_id.saturating_add(1);
        rebuilt = true;
    }

    doc.arch.covered_roofs.retain(|r| r.level != target_level);
    apply_ends(&mut doc.arch, &directives);
    cadcraft_arch::ceiling::reseat(&mut doc.arch, &seated);
    doc.touch_arch();

    let handle = format!("r{}", doc.arch.roofs.iter().rev().find(|r| r.level == target_level).map(|r| r.id.0).unwrap_or(0));
    let planes = doc.arch.roofs.iter().find(|r| r.level == target_level).map(|r| r.planes.len()).unwrap_or(0);
    let projected_area =
        doc.arch.roofs.iter().find(|r| r.level == target_level).map(|r| r.planes.iter().map(|p| p.projected_area).sum()).unwrap_or(0.0);

    let id = doc.arch.roofs.iter().find(|r| r.level == target_level).map_or(ArchId(0), |r| r.id);
    let reply = json!({
        "handles": [handle],
        "planes": planes,
        "projectedArea": projected_area,
        "rebuilt": rebuilt
    });
    with_not_built("roofauto", s, p, id, reply).map(|reply| with_unset(with_fit(reply, fit), unset))
}

/// `reply` with a warning that the rafters asked for on `unset` slopes have gone with those slopes.
pub(super) fn with_unset(mut reply: Value, unset: usize) -> Value {
    if unset > 0 {
        let text = json!(unset_text(unset));
        match reply.get_mut("warnings").and_then(Value::as_array_mut) {
            Some(all) => all.push(text),
            None => reply["warnings"] = json!([text]),
        }
    }
    reply
}

fn unset_text(unset: usize) -> String {
    match unset {
        1 => "a slope with rafters of its own is gone, and what was set for it with it".to_string(),
        n => format!("{n} slopes with rafters of their own are gone, and what was set for them with them"),
    }
}

/// How many changes by hand `roof` holds: the ones that go with it when it is gone.
fn hand_edits(roof: &Roof) -> usize {
    roof.framing.as_ref().map_or(0, |f| f.edits.len())
}

/// The clause that says `n` changes by hand went with the roof that is gone.
fn edits_went(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => " 1 change by hand went with it".to_string(),
        n => format!(" {n} changes by hand went with it"),
    }
}

/// `reply` with what the roof had to give up beside a higher storey among its warnings.
pub(super) fn with_fit(mut reply: Value, fit: Option<Fit>) -> Value {
    let Some(fit) = fit else { return reply };
    match reply.get_mut("warnings").and_then(Value::as_array_mut) {
        Some(all) => all.push(json!(fit.to_string())),
        None => reply["warnings"] = json!([fit.to_string()]),
    }
    reply
}

/// What the roof does over one wall: `(wall, directive, pitch, eaves)`.
type WallEnd = (ArchId, RoofDirective, Option<f64>, OwnEaves);

/// Write what `ends` says on its walls, where every later rebuild reads it.
fn apply_ends(model: &mut cadcraft_doc::arch::ArchModel, ends: &[WallEnd]) {
    for (wall_id, directive, w_pitch, eaves) in ends {
        if let Some(wall) = model.walls.iter_mut().find(|w| w.id == *wall_id) {
            wall.roof_directive = *directive;
            if let Some(p) = w_pitch {
                wall.roof_pitch = Some(*p);
            }
            eaves.apply(wall);
        }
    }
}

/// The automatic roof `p` rebuilds: its style and its trim stay unless `p` names others.
fn stored_roof(s: &Session, p: &Value) -> Result<Roof> {
    let arch = &s.doc()?.arch;
    let level = given_level("roofauto", "level", arch, p)?.unwrap_or(top_level(arch));
    Ok(arch.roofs.iter().find(|r| r.level == level && !r.manual && !r.hand_edited).cloned().unwrap_or_default())
}

/// Rebuild every automatic roof from the model's current walls.
///
/// A roof is "automatic" when it is neither `manual` nor `hand_edited`. It is
/// rebuilt from its stored rise, run, `overhang`/`thickness` via the
/// same path `run_roofauto` uses (`build_roof`). A roof whose rebuild fails
/// (e.g. the walls no longer close a supporting exterior footprint) is dropped
/// rather than left half-built, as is a second one on its level. One that ends at a storey whose outline is open stays as
/// it was until that storey is closed again, one over walls that stand round no outline until they do, and one that a
/// storey stands on all of comes back when the storey goes.
///
/// Returns the number of roofs that were rebuilt.
pub fn refresh_auto_roofs(d: &mut Drawing) -> usize {
    refresh_auto_roofs_on(d, |_| true).rebuilt
}

/// What making the automatic roofs again came to.
#[derive(Debug, Default)]
pub(crate) struct Refreshed {
    pub rebuilt: usize,
    /// The roofs it was about.
    of: Vec<ArchId>,
    /// The roofs that stay as they were, and those that are gone, each with the reason.
    kept: Vec<Told>,
    removed: Vec<Told>,
    /// Those that are other than before and had to give something up beside a higher storey.
    fitted: Vec<Told>,
    /// Those that are back, the storey that stood on all of their level having gone.
    restored: Vec<Told>,
    /// Those that lost what was set for the rafters of a slope, the slope being gone.
    unset: Vec<Told>,
}

#[derive(Debug)]
struct Told {
    roof: ArchId,
    level: String,
    why: String,
}

impl Told {
    fn new(d: &Drawing, roof: &Roof, why: &dyn std::fmt::Display) -> Told {
        let level = d.arch.level(roof.level).map(|l| l.name.clone()).unwrap_or_default();
        Told { roof: roof.id, level, why: why.to_string() }
    }
}

impl Refreshed {
    /// Say on the command line, and in the reply of the command that runs, which roofs were not rebuilt or not as asked.
    pub fn tell(self, s: &mut Session) {
        let all = [
            (&self.kept, "stays as it was"),
            (&self.removed, "is gone"),
            (&self.fitted, "is made to fit"),
            (&self.restored, "is back"),
            (&self.unset, "has other slopes"),
        ];
        for (roofs, what) in all {
            for r in roofs {
                s.echo(format!("Roof r{} of \"{}\" {what}: {}.", r.roof.0, r.level, r.why));
            }
        }
        s.roofs_told.add(self);
    }

    /// Put to it that the automatic roofs of `levels` stay as they were, the outside walls under them being open.
    pub fn keep_open(mut self, d: &Drawing, levels: &[u32]) -> Refreshed {
        for roof in d.arch.roofs.iter().filter(|r| !r.manual && !r.hand_edited && levels.contains(&r.level)) {
            self.of.push(roof.id);
            self.kept.push(Told::new(d, roof, &OPEN_WALLS));
        }
        self
    }

    /// Put to it that `roof` lost what was set for `unset` of its slopes.
    fn lost(&mut self, d: &Drawing, roof: &Roof, unset: usize) {
        if unset > 0 {
            self.unset.push(Told::new(d, roof, &unset_text(unset)));
        }
    }

    /// Put `later` to it, made after it: of a roof in both, what came of it last.
    pub fn add(&mut self, later: Refreshed) {
        for list in [&mut self.kept, &mut self.removed, &mut self.fitted, &mut self.restored, &mut self.unset] {
            list.retain(|r| !later.of.contains(&r.roof));
        }
        self.of.extend(later.of);
        self.of.sort_unstable();
        self.of.dedup();
        self.rebuilt = self.rebuilt.saturating_add(later.rebuilt);
        self.kept.extend(later.kept);
        self.removed.extend(later.removed);
        self.fitted.extend(later.fitted);
        self.restored.extend(later.restored);
        self.unset.extend(later.unset);
    }

    /// `reply` with the roofs that were not rebuilt or not as asked, when there are any.
    pub fn in_reply(&self, mut reply: Value) -> Value {
        let all = [
            ("roofsKept", &self.kept),
            ("roofsRemoved", &self.removed),
            ("roofsFitted", &self.fitted),
            ("roofsRestored", &self.restored),
            ("slopesUnset", &self.unset),
        ];
        for (key, roofs) in all {
            if roofs.is_empty() {
                continue;
            }
            if reply.is_null() {
                reply = json!({});
            }
            let row = |r: &Told| json!({ "id": format!("r{}", r.roof.0), "level": r.level, "why": r.why });
            if let Some(o) = reply.as_object_mut() {
                o.insert(key.into(), roofs.iter().map(row).collect());
            }
        }
        reply
    }
}

const OPEN_WALLS: &str = "the outside walls under it do not stand round one closed outline";

/// The levels with an automatic roof, or with one that a storey stands on all of.
pub(crate) fn levels_with_roofs(m: &ArchModel) -> Vec<u32> {
    let mut levels: Vec<u32> = m.roofs.iter().chain(&m.covered_roofs).map(|r| r.level).collect();
    levels.sort_unstable();
    levels.dedup();
    levels
}

/// [`refresh_auto_roofs`] for the levels `on` accepts; the other levels' roofs stay as they are.
pub(crate) fn refresh_auto_roofs_on(d: &mut Drawing, on: impl Fn(u32) -> bool) -> Refreshed {
    let mut done = Refreshed::default();
    let mut kept: Vec<Roof> = Vec::with_capacity(d.arch.roofs.len());
    let mut covered: Vec<Roof> = Vec::new();
    let mut made: Vec<u32> = Vec::new();
    // Automatic roofs are made again from the walls that stay, not from the drawing as it stands.
    let staged = cadcraft_arch::stage::at_stage(&d.arch, cadcraft_arch::stage::Stage::After);
    let model = staged.as_ref().unwrap_or(&d.arch);
    let seated: Vec<ArchId> = levels_with_roofs(model).iter().flat_map(|l| cadcraft_arch::ceiling::seated_ceiling_items(model, *l)).collect();

    for roof in d.arch.roofs.iter() {
        if roof.manual
            || roof.hand_edited
            || !on(roof.level)
            || d.arch.effective_status("roof", roof.id).is_some_and(|s| s == cadcraft_doc::arch::ObjectStatus::Demolish)
        {
            // Manual and hand-edited roofs are left untouched, and so is a demolished one: it
            // stays in the drawing and comes back when its status changes.
            kept.push(roof.clone());
            continue;
        }
        done.of.push(roof.id);
        if made.contains(&roof.level) {
            // One that came with a copied house: the first covers that now.
            continue;
        }
        match fit_roof_or_plain(model, roof.level, roof) {
            Ok((mut new_roof, fit)) => {
                // The roof's own framing, with the changes by hand on it, is the one it had.
                new_roof.covering = roof.covering;
                new_roof.framing.clone_from(&roof.framing);
                made.push(roof.level);
                if fit == Some(Fit::Open) && new_roof.planes == roof.planes {
                    done.kept.push(Told::new(d, roof, &Fit::Open));
                    kept.push(roof.clone());
                    continue;
                }
                if let Some(fit) = fit.filter(|_| new_roof.planes != roof.planes) {
                    done.fitted.push(Told::new(d, roof, &fit));
                }
                done.lost(d, roof, cadcraft_arch::frame::follow(roof, &mut new_roof));
                kept.push(new_roof);
                done.rebuilt = done.rebuilt.saturating_add(1);
            }
            Err(RoofError::Covered) => {
                covered.push(Roof { planes: Vec::new(), edges: Vec::new(), ..roof.clone() });
                done.removed.push(Told::new(d, roof, &RoofError::Covered));
            }
            Err(_) if has_loose_walls(model, roof.level) => {
                done.kept.push(Told::new(d, roof, &OPEN_WALLS));
                kept.push(roof.clone());
            }
            // Dropped rather than left as a partial one, and with the changes by hand on it.
            Err(why) => {
                let text = format!("{why}{}", edits_went(hand_edits(roof)));
                done.removed.push(Told::new(d, roof, text.as_str()));
            }
        }
    }
    for roof in d.arch.covered_roofs.clone() {
        if kept.iter().any(|r| r.level == roof.level) {
            continue;
        }
        match fit_roof_or_plain(model, roof.level, &roof) {
            _ if !on(roof.level) => covered.push(roof),
            Ok((new, fit)) => {
                done.of.push(roof.id);
                done.restored.push(Told::new(d, &roof, &"the storey that stood on all of this level has gone"));
                done.fitted.extend(fit.map(|fit| Told::new(d, &roof, &fit)));
                done.rebuilt = done.rebuilt.saturating_add(1);
                let mut new = Roof { covering: roof.covering, framing: roof.framing.clone(), ..new };
                done.lost(d, &roof, cadcraft_arch::frame::follow(&roof, &mut new));
                kept.push(new);
            }
            Err(RoofError::Covered | RoofError::OpenStorey) => covered.push(roof),
            Err(_) if has_loose_walls(model, roof.level) => covered.push(roof),
            Err(_) => {}
        }
    }
    d.arch.covered_roofs = covered;
    d.arch.roofs = kept;
    cadcraft_arch::ceiling::reseat(&mut d.arch, &seated);
    done
}

/// Whether outside walls of `level` stand round no closed outline.
fn has_loose_walls(m: &ArchModel, level: u32) -> bool {
    let (standing, outline) = super::delete::outside_walls(m, level);
    !standing.is_subset(&outline)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{Level, Roof};
    use serde_json::json;

    fn new_session_with_level() -> Session {
        let mut s = Session::new();
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 1, name: "ground".to_string(), ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();
        s
    }

    fn rect_session() -> Session {
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true}))
            .unwrap();
        s
    }

    fn wall_ids(s: &Session) -> Vec<String> {
        s.doc().unwrap().arch.walls.iter().map(|w| cadcraft_doc::arch::wall_label(w.id)).collect()
    }

    #[test]
    fn roofauto_tool_builds_at_once_with_defaults() {
        let mut s = rect_session();
        s.start("roofauto").unwrap();
        assert!(s.current_prompt().is_none(), "tool must not be left running");
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);
        assert!(!s.doc().unwrap().arch.roofs[0].planes.is_empty());
        // The JSON form is still refused for bad parameters.
        assert!(s.execute("roofauto", &json!({"pitch": -1.0})).is_err());
    }

    #[test]
    fn roofauto_tool_on_an_existing_roof_offers_pitch_and_overhang() {
        let mut s = rect_session();
        s.execute("roofauto", &json!({})).unwrap();
        s.start("roofauto").unwrap();
        let p = s.current_prompt().expect("running");
        assert!(p.keywords.iter().any(|k| k == "Pitch") && p.keywords.iter().any(|k| k == "Overhang"));
        s.input(Input::Keyword("Overhang".into())).unwrap();
        s.input(Input::Text("0.5".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        assert!((s.doc().unwrap().arch.roofs[0].overhang - 0.5).abs() < 1e-9);
    }

    /// Escape while the tool is running (an existing automatic roof) changes nothing:
    /// the roof is untouched and the command is not left running.
    #[test]
    fn roofauto_tool_escape_leaves_nothing_behind() {
        let mut s = rect_session();
        s.execute("roofauto", &json!({})).unwrap();
        let overhang_before = s.doc().unwrap().arch.roofs[0].overhang;
        let planes_before = s.doc().unwrap().arch.roofs[0].planes.len();

        // With a roof present the tool starts at the prompt instead of building.
        s.start("roofauto").unwrap();
        assert!(s.current_prompt().is_some(), "tool should be at the prompt");

        // Escape leaves the tool stopped and the roof exactly as it was.
        let r = s.input(Input::Cancel);
        assert!(r.is_ok(), "Escape must not error: {r:?}");
        assert!(s.current_prompt().is_none(), "Escape must stop the tool");
        assert_eq!(s.doc().unwrap().arch.roofs[0].overhang, overhang_before);
        assert_eq!(s.doc().unwrap().arch.roofs[0].planes.len(), planes_before);
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);
    }

    /// Round trip: typing a new pitch through the prompt (Pitch keyword, value, Enter)
    /// rebuilds the roof with that pitch and stores it (the existing test covers
    /// Overhang; this pins the Pitch arm and the rise-per-12 -> pitch).
    #[test]
    fn roofauto_tool_pitch_round_trip() {
        let mut s = rect_session();
        s.execute("roofauto", &json!({})).unwrap();

        s.start("roofauto").unwrap();
        assert!(s.current_prompt().is_some(), "tool should be at the prompt");

        s.input(Input::Keyword("Pitch".into())).unwrap();
        assert!(s.current_prompt().is_some(), "after Pitch the tool should still be running");
        s.input(Input::Text("8".into())).unwrap();
        s.input(Input::Enter).unwrap();

        assert!(s.current_prompt().is_none(), "Enter must finish the tool");
        let rise = s.doc().unwrap().arch.roofs[0].pitch_rise;
        assert!((rise - 8.0).abs() < 1e-9, "pitch rise not stored: {rise}");
    }

    /// A non-numeric typed value is not a dead end: it echoes, re-prompts and lets the
    /// user retry, and a subsequently valid value still rebuilds with the entered pitch.
    #[test]
    fn roofauto_tool_non_numeric_value_reprompts() {
        let mut s = rect_session();
        s.execute("roofauto", &json!({})).unwrap();

        s.start("roofauto").unwrap();
        s.input(Input::Keyword("Pitch".into())).unwrap();

        // Garbage value: echoed and re-prompted, not accepted.
        s.input(Input::Text("not-a-number".into())).unwrap();
        assert!(s.current_prompt().is_some(), "non-numeric input must re-prompt, not end the tool");

        // Retry with a valid value and finish.
        s.input(Input::Text("10".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none(), "Enter must finish the tool");
        let rise = s.doc().unwrap().arch.roofs[0].pitch_rise;
        assert!((rise - 10.0).abs() < 1e-9, "pitch rise not stored: {rise}");
        assert_eq!(s.doc().unwrap().arch.roofs[0].planes.len(), 4);
    }

    /// A degenerate empty string while a value is being entered drops back to the main
    /// prompt; a following Enter still rebuilds (defaulting to the current pitch).
    #[test]
    fn roofauto_tool_empty_text_while_asking_reprompts() {
        let mut s = rect_session();
        s.execute("roofauto", &json!({})).unwrap();

        s.start("roofauto").unwrap();
        s.input(Input::Keyword("Pitch".into())).unwrap();
        s.input(Input::Text("".to_string())).unwrap();
        assert!(s.current_prompt().is_some(), "empty input must re-prompt");

        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none(), "Enter must finish the tool");
        // The rebuilt roof still has its four planes and re-uses the current pitch (6/12).
        let d = s.doc().unwrap();
        assert_eq!(d.arch.roofs[0].planes.len(), 4);
        assert!((d.arch.roofs[0].pitch_rise - 6.0).abs() < 1e-9);
    }

    /// The tool builds at once and logs what it made: the plane count and the pitch
    /// of the 6:12 default roof. The command is not left running.
    #[test]
    fn roofauto_tool_logs_what_it_made() {
        let mut s = rect_session();
        let mark = s.log_mark();
        s.start("roofauto").unwrap();
        assert!(s.current_prompt().is_none(), "tool must not be left running");
        assert!(s.doc().unwrap().arch.roofs.len() >= 1, "no roof was built");
        let output = s.log_since(mark).join("\n");
        assert!(output.contains("Roof Automatic made"), "no log line produced: {output}");
        assert!(output.contains("4 roof planes"), "wrong plane count in log: {output}");
        assert!(output.contains("6:12"), "wrong pitch in log: {output}");
    }

    /// When an existing automatic roof has been marked hand-edited, pressing Enter at
    /// the prompt reports that it was left alone, and the roof is unchanged.
    #[test]
    fn roofauto_tool_on_hand_edited_roof_reports_hand_edited() {
        let mut s = rect_session();
        s.execute("roofauto", &json!({})).unwrap();

        // Mark the roof hand-edited
        {
            let d = s.doc_mut().unwrap();
            d.arch.roofs[0].hand_edited = true;
            d.touch_arch();
        }

        s.start("roofauto").unwrap();
        assert!(s.current_prompt().is_some(), "tool should be at the prompt");

        // Enter attempts a rebuild; the hand-edited roof is left alone
        let mark = s.log_mark();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none(), "Enter must finish the tool");

        let output = s.log_since(mark).join("\n");
        assert!(output.contains("edited by hand"), "hand-edited message not in log: {output}");

        // The roof is unchanged
        assert!((s.doc().unwrap().arch.roofs[0].pitch_rise - 6.0).abs() < 1e-9);
        assert_eq!(s.doc().unwrap().arch.roofs[0].planes.len(), 4);
    }

    /// A refused rebuild (an automatic roof whose stored overhang violates the limit)
    /// echoes the command's message and leaves the tool at the prompt instead of ending it.
    #[test]
    fn roofauto_tool_rebuild_failure_is_echoed_not_fatal() {
        let mut s = rect_session();
        s.execute("roofauto", &json!({})).unwrap();

        // Break the stored overhang so the next rebuild must be refused.
        {
            let d = s.doc_mut().unwrap();
            d.arch.roofs[0].overhang = 9.0;
            d.touch_arch();
        }

        s.start("roofauto").unwrap();
        assert!(s.current_prompt().is_some(), "tool should be at the prompt");

        let mark = s.log_mark();
        let r = s.input(Input::Enter);
        assert!(r.is_ok(), "a refused rebuild must not end the tool");
        assert!(s.current_prompt().is_some(), "the tool must stay at the prompt");
        let output = s.log_since(mark).join("\n");
        assert!(output.contains("overhang must be between 0 and 5"), "refusal not echoed: {output}");
    }

    /// A refused rebuild changes nothing: the broken roof (and its planes) stays exactly
    /// as it was and no second roof appears.
    #[test]
    fn roofauto_tool_rebuild_failure_changes_nothing() {
        let mut s = rect_session();
        s.execute("roofauto", &json!({})).unwrap();
        {
            let d = s.doc_mut().unwrap();
            d.arch.roofs[0].overhang = 9.0;
            d.touch_arch();
        }
        s.start("roofauto").unwrap();
        let _ = s.input(Input::Enter);
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1, "no second roof from a failed rebuild");
        assert_eq!(s.doc().unwrap().arch.roofs[0].overhang, 9.0);
        assert_eq!(s.doc().unwrap().arch.roofs[0].planes.len(), 4);
    }

    /// After a refused rebuild, Escape still leaves nothing behind: the tool ends and
    /// the broken roof is untouched.
    #[test]
    fn roofauto_tool_escape_after_failure_leaves_nothing_behind() {
        let mut s = rect_session();
        s.execute("roofauto", &json!({})).unwrap();
        {
            let d = s.doc_mut().unwrap();
            d.arch.roofs[0].overhang = 9.0;
            d.touch_arch();
        }
        s.start("roofauto").unwrap();
        assert!(s.input(Input::Enter).is_ok(), "refused rebuild must not end the tool");
        assert!(s.input(Input::Cancel).is_ok(), "Escape must not error");
        assert!(s.current_prompt().is_none(), "Escape must stop the tool");
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);
        assert_eq!(s.doc().unwrap().arch.roofs[0].overhang, 9.0);
        assert_eq!(s.doc().unwrap().arch.roofs[0].planes.len(), 4);
    }

    /// With no exterior walls the roof cannot be built; the tool fails gracefully
    /// without leaving a partial roof or staying running.
    #[test]
    fn roofauto_tool_on_empty_model_fails_gracefully() {
        let mut s = new_session_with_level();

        let _ = s.start("roofauto");
        assert!(s.current_prompt().is_none(), "tool should not be left running after a failed build");
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 0, "no roof should be built from an empty model");
    }

    /// Typing "nan" as a pitch value is rejected (NaN is not finite) and the tool
    /// re-prompts; a subsequent valid value still rebuilds correctly.
    #[test]
    fn roofauto_tool_nan_pitch_input_reprompts() {
        let mut s = rect_session();
        s.execute("roofauto", &json!({})).unwrap();

        s.start("roofauto").unwrap();
        assert!(s.current_prompt().is_some(), "tool should be at the prompt");

        s.input(Input::Keyword("Pitch".into())).unwrap();
        s.input(Input::Text("nan".into())).unwrap();
        assert!(s.current_prompt().is_some(), "NaN input must re-prompt, not end the tool");

        // Retry with a valid value
        s.input(Input::Text("4".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none(), "Enter must finish the tool");
        let rise = s.doc().unwrap().arch.roofs[0].pitch_rise;
        assert!((rise - 4.0).abs() < 1e-9, "pitch after nan retry: {rise}");
    }

    #[test]
    fn wall_gable_sets_and_clears_the_directive() {
        let mut s = rect_session();
        let id = wall_ids(&s)[0].clone();
        let r = s.execute("wall.gable", &json!({"id": id, "gable": true})).unwrap();
        assert_eq!(r["roof"], "gable");
        assert_eq!(r["wall"], id.as_str());
        assert_eq!(s.doc().unwrap().arch.walls[0].roof_directive, RoofDirective::Gable);
        let r = s.execute("wall.gable", &json!({"id": id, "gable": false})).unwrap();
        assert_eq!(r["roof"], "hip");
        assert_eq!(s.doc().unwrap().arch.walls[0].roof_directive, RoofDirective::Hip);
    }

    #[test]
    fn wall_gable_rebuilds_an_automatic_roof() {
        let mut s = rect_session();
        s.execute("roofauto", &json!({})).unwrap();
        let before = s.doc().unwrap().arch.roofs[0].planes.len();
        let ids = wall_ids(&s);
        let mut n = 0;
        for i in [0usize, 2] {
            let r = s.execute("wall.gable", &json!({"id": ids[i], "gable": true})).unwrap();
            n = r["roofsRebuilt"].as_u64().unwrap();
        }
        assert_eq!(n, 1);
        assert!(s.doc().unwrap().arch.roofs[0].planes.len() < before);
    }

    #[test]
    fn wall_gable_rejects_hostile_input() {
        let mut s = rect_session();
        for p in [
            json!({}),
            json!({"id": "w1"}),
            json!({"gable": true}),
            json!({"id": "w1", "gable": "yes"}),
            json!({"id": "w1", "gable": 1}),
            json!({"id": "w999", "gable": true}),
            json!({"id": "zzz", "gable": true}),
            json!({"id": 5, "gable": true}),
            json!({"id": "w1", "gable": true, "junk": 1}),
            json!([1, 2]),
            json!(null),
        ] {
            assert!(s.execute("wall.gable", &p).is_err(), "{p}");
        }
    }

    #[test]
    fn wall_gable_rejects_non_bool_gable() {
        let mut s = rect_session();
        let id = wall_ids(&s)[0].clone();
        // Strict boolean check
        for gable_val in [json!(1), json!(0), json!("true"), json!("false"), json!(null), json!({})] {
            let p = json!({"id": id, "gable": gable_val});
            assert!(s.execute("wall.gable", &p).is_err(), "should reject non-bool gable: {gable_val}");
        }
    }

    #[test]
    fn wall_gable_rejects_unknown_params() {
        let mut s = rect_session();
        let id = wall_ids(&s)[0].clone();
        let p = json!({"id": id, "gable": true, "extra": 1});
        assert!(s.execute("wall.gable", &p).is_err(), "should reject unknown params");
    }

    #[test]
    fn wall_gable_handles_wall_not_found() {
        let mut s = rect_session();
        let p = json!({"id": "w999", "gable": true});
        let r = s.execute("wall.gable", &p);
        assert!(r.is_err());
        if let Err(e) = r {
            assert!(e.to_string().contains("not found"), "error should mention not found: {e}");
        }
    }

    #[test]
    fn wall_gable_is_undoable() {
        let mut s = rect_session();
        let id = wall_ids(&s)[0].clone();
        let initial_directive = s.doc().unwrap().arch.walls[0].roof_directive;

        // Set gable
        s.execute("wall.gable", &json!({"id": id, "gable": true})).unwrap();
        assert_eq!(s.doc().unwrap().arch.walls[0].roof_directive, RoofDirective::Gable);

        // Undo
        s.undo().unwrap();
        assert_eq!(s.doc().unwrap().arch.walls[0].roof_directive, initial_directive);

        // Redo
        s.redo().unwrap();
        assert_eq!(s.doc().unwrap().arch.walls[0].roof_directive, RoofDirective::Gable);
    }

    #[test]
    fn wall_gable_rejects_empty_wall_id() {
        let mut s = rect_session();
        let p = json!({"id": "", "gable": true});
        assert!(s.execute("wall.gable", &p).is_err(), "should reject empty wall id");
    }

    #[test]
    fn wall_gable_rejects_whitespace_wall_id() {
        let mut s = rect_session();
        let p = json!({"id": "   ", "gable": true});
        assert!(s.execute("wall.gable", &p).is_err(), "should reject whitespace wall id");
    }

    #[test]
    fn wall_gable_preserves_other_wall_properties() {
        let mut s = rect_session();
        let ids = wall_ids(&s);
        let id0 = ids[0].clone();
        let id1 = ids[1].clone();

        // Get initial properties of wall 1
        let initial_thickness = s.doc().unwrap().arch.walls[1].thickness;
        let initial_height = s.doc().unwrap().arch.walls[1].height;

        // Set gable on wall 0
        s.execute("wall.gable", &json!({"id": id0, "gable": true})).unwrap();

        // Check wall 1 properties are unchanged
        let wall1 = s.doc().unwrap().arch.walls.iter().find(|w| cadcraft_doc::arch::wall_label(w.id) == id1).unwrap();
        assert_eq!(wall1.thickness, initial_thickness);
        assert_eq!(wall1.height, initial_height);
    }

    #[test]
    fn wall_gable_rebuilds_only_auto_roofs() {
        let mut s = rect_session();
        // Create an auto roof
        s.execute("roofauto", &json!({})).unwrap();

        // Mark it hand-edited
        {
            let d = s.doc_mut().unwrap();
            d.arch.roofs[0].hand_edited = true;
            d.touch_arch();
        }

        let id = wall_ids(&s)[0].clone();
        let r = s.execute("wall.gable", &json!({"id": id, "gable": true})).unwrap();

        // Should report 0 rebuilt because the roof is hand-edited
        assert_eq!(r["roofsRebuilt"].as_u64().unwrap(), 0);

        // The directive should still be set on the wall
        assert_eq!(s.doc().unwrap().arch.walls[0].roof_directive, RoofDirective::Gable);
    }

    #[test]
    fn roofauto_without_walls_uses_stored_directives() {
        let mut s = rect_session();
        s.execute("roofauto", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch.roofs[0].planes.len(), 4);
        let ids = wall_ids(&s);
        for i in [0usize, 2] {
            s.execute("wall.gable", &json!({"id": ids[i], "gable": true})).unwrap();
        }
        s.doc_mut().unwrap().arch.roofs.clear();
        let r = s.execute("roofauto", &json!({})).unwrap();
        assert_eq!(r["planes"], 2);
    }

    #[test]
    fn roofauto_keeps_the_roof_covering() {
        use cadcraft_doc::arch::Finish;
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true}))
            .unwrap();
        let params = json!({"pitch": 6.0});
        s.execute("roofauto", &params).unwrap();
        assert_eq!(s.doc().unwrap().arch.roofs[0].covering, None);

        // A roof that never had a covering still has none after a rebuild.
        s.execute("roofauto", &params).unwrap();
        assert_eq!(s.doc().unwrap().arch.roofs[0].covering, None);

        s.doc_mut().unwrap().arch.roofs[0].covering = Some(Finish::Shingles);
        s.execute("roofauto", &params).unwrap();
        {
            let d = s.doc().unwrap();
            let roof = d.arch.roofs.iter().find(|r| r.level == 0).unwrap();
            assert_eq!(roof.covering, Some(Finish::Shingles));
            assert!(!roof.planes.is_empty());
        }

        let n = refresh_auto_roofs(s.doc_mut().unwrap());
        assert_eq!(n, 1);
        let d = s.doc().unwrap();
        let roof = d.arch.roofs.iter().find(|r| r.level == 0).unwrap();
        assert_eq!(roof.covering, Some(Finish::Shingles));
        assert!(!roof.planes.is_empty());
    }

    #[test]
    fn roofauto_builds_a_hip_roof() {
        let mut s = new_session_with_level();
        // Add walls
        let p = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
            "exterior": true,
        });
        s.execute("wall", &p).unwrap();

        let p = json!({
            "pitch": 6.0,
        });
        let r = s.execute("roofauto", &p).unwrap();
        assert!(r["rebuilt"].as_bool().unwrap());
        assert_eq!(r["planes"].as_u64().unwrap(), 4);
    }

    #[test]
    fn wall_edit_rebuilds_an_auto_roof() {
        let mut s = new_session_with_level();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
                "exterior": true,
                "closed": true,
            }),
        )
        .unwrap();
        s.execute("roofauto", &json!({ "pitch": 6.0 })).unwrap();
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);
        assert!(!s.doc().unwrap().arch.roofs[0].hand_edited);
        assert!(!s.doc().unwrap().arch.roofs[0].manual);

        // An interior wall changes the wall set; the automatic roof must be
        // regenerated against the new walls.
        let r = s
            .execute(
                "wall",
                &json!({
                    "points": [[2.0, 2.0], [8.0, 2.0]],
                    "type": "interior",
                }),
            )
            .unwrap();
        assert_eq!(r["roofsRebuilt"].as_u64().unwrap(), 1, "automatic roof not rebuilt");
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1, "roof should survive the rebuild");
    }

    #[test]
    fn hand_edited_roof_survives_a_wall_edit() {
        let mut s = new_session_with_level();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
                "exterior": true,
                "closed": true,
            }),
        )
        .unwrap();
        s.execute("roofauto", &json!({ "pitch": 6.0 })).unwrap();

        // Mark the roof hand-edited so wall edits must not rebuild or drop it.
        {
            let d = s.doc_mut().unwrap();
            d.arch.roofs[0].hand_edited = true;
            d.touch_arch();
        }

        let r = s
            .execute(
                "wall",
                &json!({
                    "points": [[2.0, 2.0], [8.0, 2.0]],
                    "type": "interior",
                }),
            )
            .unwrap();
        assert_eq!(r["roofsRebuilt"].as_u64().unwrap(), 0, "hand-edited roof was rebuilt");
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1, "hand-edited roof must survive");
        assert!(s.doc().unwrap().arch.roofs[0].hand_edited, "hand_edited flag lost");
    }

    #[test]
    fn failed_rebuild_removes_the_roof() {
        let mut s = new_session_with_level();
        // A model with no exterior walls has no supporting footprint, so the
        // rebuild must fail and drop the roof rather than leave a partial one.
        {
            let d = s.doc_mut().unwrap();
            d.arch.roofs.push(Roof { level: 0, pitch_rise: 6.0, pitch_run: 12.0, ..Roof::default() });
        }
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);

        let rebuilt = refresh_auto_roofs(s.doc_mut().unwrap());
        assert_eq!(rebuilt, 0, "failed rebuild must not count as rebuilt");
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 0, "failed rebuild must drop the roof");
    }

    #[test]
    fn roofauto_rejects_a_negative_pitch() {
        let mut s = new_session_with_level();
        let p = json!({
            "pitch": -1.0,
        });
        let e = s.execute("roofauto", &p).unwrap_err().to_string();
        assert!(e.contains("`pitch` must"), "{e}");
    }

    #[test]
    fn roofauto_rejects_negative_overhang() {
        let mut s = new_session_with_level();
        let p = json!({
            "overhang": -1.0,
        });
        assert!(s.execute("roofauto", &p).is_err());
    }

    #[test]
    fn roofauto_rejects_unknown_directive() {
        let mut s = new_session_with_level();
        let p = json!({
            "walls": [{"wall": "w1", "roof": "unknown"}]
        });
        assert!(s.execute("roofauto", &p).is_err());
    }

    #[test]
    fn roofauto_rejects_unknown_wall() {
        let mut s = new_session_with_level();
        let p = json!({
            "walls": [{"wall": "w99", "roof": "auto"}]
        });
        assert!(s.execute("roofauto", &p).is_err());
    }

    #[test]
    fn roofauto_failure_leaves_no_roof() {
        let mut s = new_session_with_level();
        let before = s.doc().unwrap().arch.roofs.len();
        let p = json!({
            "pitch": -1.0,
        });
        let _ = s.execute("roofauto", &p);
        let after = s.doc().unwrap().arch.roofs.len();
        assert_eq!(before, after);
    }

    #[test]
    fn roofauto_replaces_on_a_second_call() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
            "exterior": true,
        });
        s.execute("wall", &p).unwrap();

        let p1 = json!({"pitch": 6.0});
        s.execute("roofauto", &p1).unwrap();

        let p2 = json!({"pitch": 4.0});
        let r = s.execute("roofauto", &p2).unwrap();
        assert!(r["rebuilt"].as_bool().unwrap());
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);
    }

    #[test]
    fn roofauto_rebuilds_after_a_wall_edit() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
            "exterior": true,
        });
        s.execute("wall", &p).unwrap();

        let p_roof = json!({"pitch": 6.0});
        s.execute("roofauto", &p_roof).unwrap();

        // Add a wall, should trigger rebuild
        let p_wall = json!({
            "points": [[10.0, 0.0], [12.0, 0.0]],
            "exterior": true,
        });
        s.execute("wall", &p_wall).unwrap();

        // Check if roof was rebuilt (planes might change or just exist)
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);
    }

    #[test]
    fn hand_edited_roof_is_not_rebuilt() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
            "exterior": true,
        });
        s.execute("wall", &p).unwrap();

        let p_roof = json!({"pitch": 6.0});
        s.execute("roofauto", &p_roof).unwrap();

        // Mark as hand edited
        let d = s.doc_mut().unwrap();
        d.arch.roofs[0].hand_edited = true;
        d.touch_arch();

        // Try to rebuild
        let p_roof2 = json!({"pitch": 4.0});
        let r = s.execute("roofauto", &p_roof2).unwrap();
        assert_eq!(r["handEdited"].as_bool(), Some(true));
        assert_eq!(r["rebuilt"].as_bool(), Some(false));
    }

    #[test]
    fn roofauto_is_one_undo_step() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
            "exterior": true,
        });
        s.execute("wall", &p).unwrap();

        let before = s.doc().unwrap().arch.roofs.len();
        let p_roof = json!({"pitch": 6.0});
        s.execute("roofauto", &p_roof).unwrap();

        assert_eq!(s.doc().unwrap().arch.roofs.len(), before + 1);

        s.undo().unwrap();
        assert_eq!(s.doc().unwrap().arch.roofs.len(), before);
    }

    #[test]
    fn roofauto_accepts_flat_roof() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
            "exterior": true,
        });
        s.execute("wall", &p).unwrap();

        let p = json!({
            "pitch": 0.0,
        });
        let r = s.execute("roofauto", &p).unwrap();
        assert!(r["rebuilt"].as_bool().unwrap());
    }

    #[test]
    fn roofauto_rejects_overhang_above_max() {
        let mut s = new_session_with_level();
        let p = json!({
            "overhang": 5.1,
        });
        assert!(s.execute("roofauto", &p).is_err());
    }

    #[test]
    fn roofauto_rejects_thickness_above_max() {
        let mut s = new_session_with_level();
        let p = json!({
            "thickness": 2.1,
        });
        assert!(s.execute("roofauto", &p).is_err());
    }

    #[test]
    fn roofauto_rejects_unknown_level() {
        let mut s = new_session_with_level();
        let p = json!({
            "level": "unknown",
        });
        assert!(s.execute("roofauto", &p).is_err());
    }

    #[test]
    fn roofauto_with_per_wall_directives() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
            "exterior": true,
        });
        s.execute("wall", &p).unwrap();

        let wall_id = s.doc().unwrap().arch.walls.first().map(|w| format!("w{}", w.id.0)).unwrap();
        let p = json!({
            "walls": [
                {"wall": wall_id, "roof": "hip"}
            ]
        });
        let r = s.execute("roofauto", &p).unwrap();
        assert!(r["rebuilt"].as_bool().unwrap());
    }

    #[test]
    fn roofauto_rejects_missing_wall_id() {
        let mut s = new_session_with_level();
        let p = json!({
            "walls": [{"roof": "hip"}]
        });
        assert!(s.execute("roofauto", &p).is_err());
    }

    #[test]
    fn roofauto_accepts_fascia_soffit_false() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
            "exterior": true,
        });
        s.execute("wall", &p).unwrap();

        let p = json!({
            "fascia": false,
            "soffit": false,
        });
        let r = s.execute("roofauto", &p).unwrap();
        assert!(r["rebuilt"].as_bool().unwrap());
    }

    #[test]
    fn roofauto_with_specific_level() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
            "exterior": true,
            "level": "ground",
        });
        s.execute("wall", &p).unwrap();

        let p = json!({
            "level": "ground",
        });
        let r = s.execute("roofauto", &p).unwrap();
        assert!(r["rebuilt"].as_bool().unwrap());
    }

    #[test]
    fn roofauto_returns_correct_format() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
            "exterior": true,
        });
        s.execute("wall", &p).unwrap();

        let p = json!({});
        let r = s.execute("roofauto", &p).unwrap();
        assert!(r["handles"].is_array());
        assert!(r["handles"].as_array().unwrap().len() == 1);
        assert!(r["planes"].is_u64());
        assert!(r["projectedArea"].is_f64());
        assert!(r["rebuilt"].as_bool().is_some());
    }

    #[test]
    fn roofauto_handle_format() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
            "exterior": true,
        });
        s.execute("wall", &p).unwrap();

        let p = json!({});
        let r = s.execute("roofauto", &p).unwrap();
        let handle = r["handles"][0].as_str().unwrap();
        assert!(handle.starts_with("r"));
    }

    #[test]
    fn roofauto_accepts_huge_pitch() {
        let mut s = new_session_with_level();
        let p = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
            "exterior": true,
        });
        s.execute("wall", &p).unwrap();

        let p = json!({
            "pitch": 1000.0,
        });
        let r = s.execute("roofauto", &p).unwrap();
        assert!(r["rebuilt"].as_bool().unwrap());
    }

    /// `roofauto` creates the A-ROOF save-time proxy layer on first use (exactly once).
    #[test]
    fn a_roof_creates_the_roof_layer() {
        let mut s = new_session_with_level();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
                "exterior": true,
            }),
        )
        .unwrap();
        s.execute("roofauto", &json!({ "pitch": 6.0 })).unwrap();
        let d = s.doc().unwrap();
        assert!(d.layers.iter().any(|l| l.name == "A-ROOF"), "A-ROOF not created by roofauto");
        assert_eq!(d.layers.iter().filter(|l| l.name == "A-ROOF").count(), 1, "A-ROOF created more than once");
    }

    #[test]
    fn multiple_auto_roofs_rebuild_on_wall_edit() {
        let mut s = new_session_with_level();
        // Add a second level
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 2, name: "upper".to_string(), ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();

        // Add exterior walls on both levels
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
                "exterior": true,
                "closed": true,
                "level": "ground",
            }),
        )
        .unwrap();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
                "exterior": true,
                "closed": true,
                "level": "upper",
            }),
        )
        .unwrap();

        // Build auto roofs on both levels
        s.execute("roofauto", &json!({ "pitch": 6.0, "level": "ground" })).unwrap();
        s.execute("roofauto", &json!({ "pitch": 6.0, "level": "upper" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 2);

        // Edit a wall on the ground level
        let r = s
            .execute(
                "wall",
                &json!({
                    "points": [[2.0, 2.0], [8.0, 2.0]],
                    "type": "interior",
                    "level": "ground",
                }),
            )
            .unwrap();
        // refresh_auto_roofs rebuilds all auto roofs, not just the one whose level changed
        assert_eq!(r["roofsRebuilt"].as_u64().unwrap(), 2, "both auto roofs should rebuild");
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 2, "both roofs should survive");
    }

    #[test]
    fn mixed_auto_and_hand_edited_roofs() {
        let mut s = new_session_with_level();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
                "exterior": true,
                "closed": true,
            }),
        )
        .unwrap();

        // Build an auto roof and mark it hand-edited
        s.execute("roofauto", &json!({ "pitch": 6.0 })).unwrap();
        {
            let d = s.doc_mut().unwrap();
            d.arch.roofs[0].hand_edited = true;
            d.touch_arch();
        }

        // Add a second level with an auto roof
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 2, name: "upper".to_string(), ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();

        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
                "exterior": true,
                "closed": true,
                "level": "upper",
            }),
        )
        .unwrap();
        s.execute("roofauto", &json!({ "pitch": 6.0, "level": "upper" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 2);

        // Edit a wall
        let r = s
            .execute(
                "wall",
                &json!({
                    "points": [[2.0, 2.0], [8.0, 2.0]],
                    "type": "interior",
                }),
            )
            .unwrap();
        // Only the auto roof should rebuild
        assert_eq!(r["roofsRebuilt"].as_u64().unwrap(), 1, "only the auto roof should rebuild");
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 2, "both roofs should survive");
    }

    #[test]
    fn roof_rebuild_preserves_roof_id() {
        let mut s = new_session_with_level();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
                "exterior": true,
                "closed": true,
            }),
        )
        .unwrap();
        s.execute("roofauto", &json!({ "pitch": 6.0 })).unwrap();

        let original_id = s.doc().unwrap().arch.roofs[0].id;

        // Edit a wall to trigger rebuild
        s.execute(
            "wall",
            &json!({
                "points": [[2.0, 2.0], [8.0, 2.0]],
                "type": "interior",
            }),
        )
        .unwrap();

        let rebuilt_id = s.doc().unwrap().arch.roofs[0].id;
        assert_eq!(original_id, rebuilt_id, "rebuild should preserve roof id");
    }

    #[test]
    fn roof_rebuild_is_idempotent() {
        let mut s = new_session_with_level();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
                "exterior": true,
                "closed": true,
            }),
        )
        .unwrap();
        s.execute("roofauto", &json!({ "pitch": 6.0 })).unwrap();

        let first_planes = s.doc().unwrap().arch.roofs[0].planes.len();

        // Trigger rebuild twice with different wall edits
        s.execute(
            "wall",
            &json!({
                "points": [[2.0, 2.0], [8.0, 2.0]],
                "type": "interior",
            }),
        )
        .unwrap();
        let second_planes = s.doc().unwrap().arch.roofs[0].planes.len();

        s.execute(
            "wall",
            &json!({
                "points": [[2.0, 4.0], [8.0, 4.0]],
                "type": "interior",
            }),
        )
        .unwrap();
        let third_planes = s.doc().unwrap().arch.roofs[0].planes.len();

        assert_eq!(first_planes, second_planes, "rebuild should be idempotent");
        assert_eq!(second_planes, third_planes, "rebuild should be idempotent");
    }

    #[test]
    fn manual_roof_survives_wall_edit() {
        let mut s = new_session_with_level();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
                "exterior": true,
                "closed": true,
            }),
        )
        .unwrap();

        // Create a manual roof
        {
            let d = s.doc_mut().unwrap();
            d.arch.roofs.push(Roof { manual: true, ..Roof::default() });
            d.touch_arch();
        }
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);

        // Edit a wall
        let r = s
            .execute(
                "wall",
                &json!({
                    "points": [[2.0, 2.0], [8.0, 2.0]],
                    "type": "interior",
                }),
            )
            .unwrap();

        // Manual roof should survive and not rebuild
        assert_eq!(r["roofsRebuilt"].as_u64().unwrap(), 0, "manual roof should not rebuild");
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1, "manual roof should survive");
        assert!(s.doc().unwrap().arch.roofs[0].manual, "manual flag should be preserved");
    }

    #[test]
    fn roof_rebuild_with_nan_pitch_does_not_crash() {
        let mut s = new_session_with_level();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
                "exterior": true,
                "closed": true,
            }),
        )
        .unwrap();

        // Create a roof with NaN pitch
        {
            let d = s.doc_mut().unwrap();
            d.arch.roofs.push(Roof { pitch_rise: f64::NAN, pitch_run: 12.0, ..Roof::default() });
            d.touch_arch();
        }
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 1);

        // Edit a wall to trigger rebuild — should not crash
        let r = s.execute(
            "wall",
            &json!({
                "points": [[2.0, 2.0], [8.0, 2.0]],
                "type": "interior",
            }),
        );
        assert!(r.is_ok(), "wall edit with NaN pitch roof should not crash");
        assert!(s.doc().unwrap().arch.roofs.len() <= 1, "at most one roof should remain after rebuild");
    }

    #[test]
    fn wall_edit_with_no_roof_is_noop() {
        let mut s = new_session_with_level();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
                "exterior": true,
                "closed": true,
            }),
        )
        .unwrap();

        // No roof exists
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 0);

        // Edit a wall — should not crash and roofsRebuilt should be 0
        let r = s
            .execute(
                "wall",
                &json!({
                    "points": [[2.0, 2.0], [8.0, 2.0]],
                    "type": "interior",
                }),
            )
            .unwrap();

        assert_eq!(r["roofsRebuilt"].as_u64().unwrap(), 0, "no roofs to rebuild");
        assert_eq!(s.doc().unwrap().arch.roofs.len(), 0, "no roof should be created");
    }

    /// Multiple roofs on different levels, each with its own covering, rebuild
    /// independently and each keeps its own covering.
    #[test]
    fn multiple_roofs_each_keep_their_own_covering() {
        use cadcraft_doc::arch::Finish;
        let mut s = new_session_with_level();
        // Add a second level
        let d = s.doc_mut().unwrap();
        d.arch.levels.push(Level { index: 2, name: "upper".to_string(), ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.touch_arch();

        // Resolve level indices by name (don't assume 0 and 1)
        let ground_level = s.doc().unwrap().arch.levels.iter().position(|l| l.name == "ground").unwrap() as u32;
        let upper_level = s.doc().unwrap().arch.levels.iter().position(|l| l.name == "upper").unwrap() as u32;

        // Walls on both levels
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true, "level": "ground"})).unwrap();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true, "level": "upper"})).unwrap();

        // Build roofs on both levels
        s.execute("roofauto", &json!({"pitch": 6.0, "level": "ground"})).unwrap();
        s.execute("roofauto", &json!({"pitch": 6.0, "level": "upper"})).unwrap();

        // Give each a different covering
        {
            let d = s.doc_mut().unwrap();
            for roof in d.arch.roofs.iter_mut() {
                if roof.level == ground_level {
                    roof.covering = Some(Finish::Shingles);
                } else if roof.level == upper_level {
                    roof.covering = Some(Finish::Wood);
                }
            }
        }

        // Rebuild both via refresh
        let rebuilt = refresh_auto_roofs(s.doc_mut().unwrap());
        assert_eq!(rebuilt, 2);

        let d = s.doc().unwrap();
        let ground = d.arch.roofs.iter().find(|r| r.level == ground_level).unwrap();
        let upper = d.arch.roofs.iter().find(|r| r.level == upper_level).unwrap();
        assert_eq!(ground.covering, Some(Finish::Shingles));
        assert_eq!(upper.covering, Some(Finish::Wood));
        assert!(!ground.planes.is_empty());
        assert!(!upper.planes.is_empty());
    }

    /// A wall edit triggers refresh_auto_roofs, which must preserve the covering.
    #[test]
    fn wall_edit_rebuild_keeps_covering() {
        use cadcraft_doc::arch::Finish;
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true}))
            .unwrap();
        s.execute("roofauto", &json!({"pitch": 6.0})).unwrap();

        s.doc_mut().unwrap().arch.roofs[0].covering = Some(Finish::Shingles);

        // Wall edit triggers rebuild
        s.execute("wall", &json!({"points": [[2.0, 2.0], [8.0, 2.0]], "type": "interior"})).unwrap();

        let d = s.doc().unwrap();
        let roof = d.arch.roofs.iter().find(|r| r.level == 0).unwrap();
        assert_eq!(roof.covering, Some(Finish::Shingles));
        assert!(!roof.planes.is_empty());
    }

    /// Mixed manual, hand-edited and auto roofs: only the auto roof rebuilds and
    /// keeps its covering; the others are untouched.
    #[test]
    fn refresh_auto_roofs_with_mixed_roofs_keeps_covering() {
        use cadcraft_doc::arch::Finish;
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true}))
            .unwrap();
        s.execute("roofauto", &json!({"pitch": 6.0})).unwrap();

        // Add a manual roof on a different level (no walls needed for manual)
        {
            let d = s.doc_mut().unwrap();
            d.arch.roofs[0].covering = Some(Finish::Shingles);
            d.arch.roofs.push(Roof { level: 99, manual: true, covering: Some(Finish::Wood), ..Roof::default() });
            d.touch_arch();
        }

        let rebuilt = refresh_auto_roofs(s.doc_mut().unwrap());
        assert_eq!(rebuilt, 1, "only the auto roof should rebuild");

        let d = s.doc().unwrap();
        let auto = d.arch.roofs.iter().find(|r| r.level == 0).unwrap();
        let manual = d.arch.roofs.iter().find(|r| r.level == 99).unwrap();
        assert_eq!(auto.covering, Some(Finish::Shingles));
        assert_eq!(manual.covering, Some(Finish::Wood));
        assert!(manual.manual);
    }

    /// A rafter moved where it is put by hand stays where it is put: the roof command made again, a rebuild under a
    /// wall edit, and a change of style all keep it; one undo of the wall edit gives the rebuild back and leaves the
    /// change on the roof.
    #[test]
    fn a_changed_rafter_is_kept_when_the_roof_is_made_again() {
        use cadcraft_doc::arch::frame_edits::{EditPlace, MemberEdit, PieceRef};
        let mut s = rect_session();
        s.execute("roofauto", &json!({"pitch": 6.0, "overhang": 0.4})).unwrap();
        let edit = MemberEdit::Change {
            on: PieceRef { role: "rafter".into(), place: EditPlace::At([2.0, 2.0]), nth: 0 },
            to: Some(EditPlace::At([2.2, 2.0])),
            size: None,
        };
        {
            let d = s.doc_mut().unwrap();
            let framing = d.arch.roofs[0].framing.get_or_insert_with(Default::default);
            framing.edits.push(edit.clone());
            d.touch_arch();
        }
        let edits = |s: &Session| s.doc().unwrap().arch.roofs.iter().find(|r| r.level == 0).and_then(|r| r.framing.as_ref()).map(|f| f.edits.clone());
        assert_eq!(edits(&s), Some(vec![edit.clone()]), "the change is on the roof before it is made again");
        s.execute("roofauto", &json!({})).unwrap();
        assert_eq!(edits(&s), Some(vec![edit.clone()]), "roofauto keeps the change");
        s.execute("wall", &json!({"points": [[2.0, 2.0], [8.0, 2.0]], "type": "interior"})).unwrap();
        assert_eq!(edits(&s), Some(vec![edit.clone()]), "a wall edit keeps the change");
        let before = s.doc().unwrap().arch.clone();
        s.undo().unwrap();
        assert_eq!(edits(&s), Some(vec![edit]), "one undo gives back the rebuild and leaves the change");
        assert_ne!(s.doc().unwrap().arch, before, "the undo changed something");
    }

    /// A roof that cannot be made again goes, and the reply says what went with it.
    #[test]
    fn a_roof_that_cannot_be_made_again_says_what_went_with_it() {
        use cadcraft_doc::arch::frame_edits::{EditPlace, MemberEdit, PieceRef};
        let mut s = new_session_with_level();
        {
            let d = s.doc_mut().unwrap();
            let mut roof = Roof { level: 0, pitch_rise: 6.0, pitch_run: 12.0, ..Roof::default() };
            let framing = roof.framing.get_or_insert_with(Default::default);
            for at in [[2.0, 2.0], [3.0, 2.0]] {
                framing.edits.push(MemberEdit::Remove { on: PieceRef { role: "rafter".into(), place: EditPlace::At(at), nth: 0 } });
            }
            d.arch.roofs.push(roof);
            d.touch_arch();
        }
        // No exterior wall stands round an outline, so the roof cannot be made.
        let done = refresh_auto_roofs_on(s.doc_mut().unwrap(), |_| true);
        let reply = done.in_reply(json!({}));
        let rows = reply["roofsRemoved"].as_array().cloned().unwrap_or_default();
        let why = rows.first().and_then(|r| r["why"].as_str()).unwrap_or_default().to_string();
        assert!(why.contains("2 changes by hand went with it"), "{why}");
        assert!(s.doc().unwrap().arch.roofs.is_empty(), "the roof is gone");
        // With no change on it, nothing more is said.
        let mut s = new_session_with_level();
        s.doc_mut().unwrap().arch.roofs.push(Roof { level: 0, pitch_rise: 6.0, pitch_run: 12.0, ..Roof::default() });
        let done = refresh_auto_roofs_on(s.doc_mut().unwrap(), |_| true);
        let why = done.in_reply(json!({}))["roofsRemoved"][0]["why"].as_str().unwrap_or_default().to_string();
        assert!(!why.contains("went with it"), "{why}");
    }

    #[test]
    fn roofauto_is_never_refused_and_reseats_ceiling_items() {
        use cadcraft_doc::arch::{Furnishing, Placement};
        let mut s = new_session_with_level();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8], [0, 0]], "thickness": 0.2, "height": 2.4, "exterior": true})).unwrap();
        s.execute("room", &json!({"polygon": [[0.1, 0.1], [9.9, 0.1], [9.9, 2.95], [0.1, 2.95], [0.1, 0.1]]})).unwrap();
        let gable = |rise: f64| json!({"pitch": rise, "walls": [{"wall": "w1", "roof": "gable"}, {"wall": "w3", "roof": "gable"}]});
        s.execute("roofauto", &gable(6.0)).unwrap();
        s.execute("room.edit", &json!({"id": "r0", "flatCeiling": false})).unwrap();
        {
            let d = s.doc_mut().unwrap();
            d.arch.push_furnishing(Furnishing {
                placement: Placement::Ceiling,
                at: [5.0, 2.0],
                elevation: 3.45 - 0.5,
                size: [0.4, 0.4, 0.5],
                ..Default::default()
            });
            d.touch_arch();
        }
        s.execute("roofauto", &gable(8.0)).unwrap();
        let f = &s.doc().unwrap().arch.furnishings[0];
        assert!((f.elevation + f.size[2] - 3.8).abs() < 1e-6, "{}", f.elevation + f.size[2]);
        // A flat ceiling the lower roof leaves above the underside: the roof edit is accepted.
        s.execute("room.edit", &json!({"id": "r0", "flatCeiling": true, "ceilingHeight": 2.45})).unwrap();
        s.execute("roofauto", &gable(2.0)).unwrap();
    }
}
