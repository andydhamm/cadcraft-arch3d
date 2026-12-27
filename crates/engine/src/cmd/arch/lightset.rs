//! Named light sets for a rendering pass. The set is stored on the drawing and
//! applied at render time only; the underlying fixture states are never mutated.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, LightFixture, LightSet, LightState, light_label};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

const MAX_LIGHT_SETS: usize = 64;
const MAX_NAME_LEN: usize = 64;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("lightset", "Light Set", run_lightset)
            .menu(&["Architecture", "Electrical and Lighting", "Light Set"])
            .interactive(|_| Ok(Box::new(LightSetM::default()))),
        CommandSpec::new("lightset.delete", "Delete Light Set", run_delete).menu(&["Architecture", "Electrical and Lighting", "Delete Light Set"]),
        CommandSpec::new("lightset.list", "List Light Sets", run_list).menu(&["Architecture", "Electrical and Lighting", "List Light Sets"]).noundo(),
    ]
}

const LIGHT_PICK_REACH: f64 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LightSetAsk {
    #[default]
    Name,
    Lights,
}

#[derive(Default)]
struct LightSetM {
    ask: LightSetAsk,
    name: String,
    lights: BTreeMap<String, LightState>,
}

impl LightSetM {
    fn default_name(&self, s: &Session) -> String {
        let doc = s.try_doc();
        let used: std::collections::BTreeSet<String> = doc.iter().flat_map(|d| d.arch.light_sets.iter().map(|set| set.name.clone())).collect();
        for i in 1..=MAX_LIGHT_SETS + 1 {
            let name = format!("Set {i}");
            if !used.contains(&name) {
                return name;
            }
        }
        "Set 1".to_string()
    }

    fn choose_light(&self, s: &Session, pt: Vec2) -> Option<String> {
        let doc = s.try_doc()?;
        doc.arch
            .lights
            .iter()
            .filter_map(|fixture| {
                let dist = (fixture.position - pt).len();
                (dist <= LIGHT_PICK_REACH).then_some((dist, light_label(fixture.id)))
            })
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(_, id)| id)
    }

    fn all_lights(&self, s: &Session) -> BTreeMap<String, LightState> {
        let Some(doc) = s.try_doc() else { return BTreeMap::new() };
        doc.arch.lights.iter().map(|fixture| (light_label(fixture.id), LightState { on: true, brightness: 1.0, ..Default::default() })).collect()
    }
}

impl Interactive for LightSetM {
    fn name(&self) -> &'static str {
        "lightset"
    }

    fn prompt(&self, s: &Session) -> Prompt {
        match self.ask {
            LightSetAsk::Name => {
                let default = if self.name.is_empty() { self.default_name(s) } else { self.name.clone() };
                Prompt::new("Name for light set", Accept::TEXT).default(default)
            }
            LightSetAsk::Lights => Prompt::new("Select light or [All]", Accept::POINT).kw(&["All"]),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match self.ask {
            LightSetAsk::Name => match i {
                Input::Text(t) => {
                    let trimmed = t.trim();
                    self.name = if trimmed.is_empty() { self.default_name(s) } else { trimmed.to_string() };
                    self.ask = LightSetAsk::Lights;
                    Ok(Step::Continue)
                }
                Input::Keyword(k) => {
                    let trimmed = k.trim();
                    self.name = if trimmed.is_empty() { self.default_name(s) } else { trimmed.to_string() };
                    self.ask = LightSetAsk::Lights;
                    Ok(Step::Continue)
                }
                Input::Enter => {
                    self.name = self.default_name(s);
                    self.ask = LightSetAsk::Lights;
                    Ok(Step::Continue)
                }
                Input::Cancel => Ok(Step::Cancel),
                _ => Ok(Step::Continue),
            },
            LightSetAsk::Lights => match i {
                Input::Point(pt) => {
                    if !pt.is_finite() {
                        return Ok(Step::Continue);
                    }
                    if let Some(label) = self.choose_light(s, pt) {
                        self.lights.insert(label, LightState { on: true, brightness: 1.0, ..Default::default() });
                    }
                    Ok(Step::Continue)
                }
                Input::Keyword(k) if k.eq_ignore_ascii_case("all") => {
                    self.lights = self.all_lights(s);
                    Ok(Step::Continue)
                }
                Input::Text(t) if t.trim().eq_ignore_ascii_case("all") => {
                    self.lights = self.all_lights(s);
                    Ok(Step::Continue)
                }
                Input::Enter => {
                    let name = if self.name.trim().is_empty() { self.default_name(s) } else { self.name.clone() };
                    let params = json!({ "name": name, "lights": self.lights });
                    s.execute("lightset", &params).map_err(|e| match e {
                        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
                        other => other,
                    })?;
                    Ok(Step::Done)
                }
                Input::Cancel => Ok(Step::Cancel),
                _ => Ok(Step::Continue),
            },
        }
    }
}

fn parse_name(value: &Value, cmd: &str, key: &str) -> Result<String> {
    let name = value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= MAX_NAME_LEN)
        .ok_or_else(|| bad(cmd, format!("`{key}` must be a non-empty string of at most {MAX_NAME_LEN} chars")))?;
    Ok(name.to_string())
}

fn parse_light_states(doc: &cadcraft_doc::Drawing, value: &Value, cmd: &str) -> Result<BTreeMap<String, LightState>> {
    let obj = value.as_object().ok_or_else(|| bad(cmd, "`lights` must be an object keyed by light label"))?;
    let valid: BTreeMap<String, ()> = doc.arch.lights.iter().map(|f| (light_label(f.id), ())).collect();

    let mut out = BTreeMap::new();
    for (light, state) in obj {
        let key = light.trim();
        if !valid.contains_key(key) {
            return Err(bad(cmd, format!("unknown light `{key}`")));
        }
        let entry = state.as_object().ok_or_else(|| bad(cmd, format!("light `{key}` must be an object with `on` and optional `brightness`")))?;
        let on = entry.get("on").and_then(Value::as_bool).ok_or_else(|| bad(cmd, format!("light `{key}` must have a boolean `on` field")))?;
        let brightness = match entry.get("brightness") {
            None | Some(Value::Null) => 1.0,
            Some(v) => v
                .as_f64()
                .filter(|n| n.is_finite() && (0.0..=1.0).contains(n))
                .ok_or_else(|| bad(cmd, format!("light `{key}` brightness must be a finite number in [0, 1]")))?,
        };
        out.insert(key.to_string(), LightState { on, brightness, ..Default::default() });
    }
    Ok(out)
}

pub(crate) fn light_set_json(set: &LightSet) -> Value {
    json!({
        "name": set.name,
        "lights": set.lights.iter().map(|(light, state)| (light.clone(), json!({ "on": state.on, "brightness": state.brightness }))).collect::<BTreeMap<_, _>>()
    })
}

/// `lightset.list`: the light sets of the drawing.
fn run_list(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "ok": true, "lightSets": s.doc()?.arch.light_sets.iter().map(light_set_json).collect::<Vec<_>>() }))
}

/// `lightset.delete {name}`.
fn run_delete(s: &mut Session, params: &Value) -> Result<Value> {
    const CMD: &str = "lightset.delete";
    let name = parse_name(params.get("name").unwrap_or(&Value::Null), CMD, "name")?;
    if s.doc()?.arch.light_sets.iter().all(|set| set.name != name) {
        return Err(bad(CMD, format!("no light set named `{name}`")));
    }
    let doc = s.doc_mut()?;
    doc.arch.light_sets.retain(|set| set.name != name);
    doc.touch_arch();
    Ok(json!({ "deleted": name }))
}

fn run_lightset(s: &mut Session, params: &Value) -> Result<Value> {
    let name = params.get("name").filter(|v| !v.is_null()).ok_or_else(|| bad("lightset", "`name` is required"))?;
    let name = parse_name(name, "lightset", "name")?;
    let lights = params.get("lights").filter(|v| !v.is_null()).ok_or_else(|| bad("lightset", "`lights` is required"))?;
    let mut doc = s.doc_mut()?;
    let parsed = parse_light_states(&doc, lights, "lightset")?;
    if doc.arch.light_sets.iter().all(|set| set.name != name) && doc.arch.light_sets.len() >= MAX_LIGHT_SETS {
        return Err(bad("lightset", format!("at most {MAX_LIGHT_SETS} light sets are allowed")));
    }
    if let Some(pos) = doc.arch.light_sets.iter().position(|set| set.name == name) {
        doc.arch.light_sets[pos].lights = parsed;
    } else {
        doc.arch.light_sets.push(LightSet { name: name.clone(), lights: parsed, ..Default::default() });
    }
    doc.touch_arch();
    Ok(json!({ "lightSet": name, "lights": doc.arch.light_sets.iter().find(|set| set.name == name).map_or(0, |set| set.lights.len()) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{ArchId, LightFixture, LightKind};
    use cadcraft_geom::Vec2;
    use serde_json::json;

    fn session_with_light() -> Session {
        let mut s = Session::new();
        let mut doc = s.doc_mut().unwrap();
        doc.arch.lights.push(LightFixture::new(ArchId(0), "Recessed can", Vec2::new(0.0, 0.0)));
        doc.touch_arch();
        s
    }

    #[test]
    fn lightset_tool_defaults_its_name() {
        let mut s = session_with_light();
        s.start("lightset").unwrap();
        assert_eq!(s.current_prompt().unwrap().default.as_deref(), Some("Set 1"));
        s.input(Input::Enter).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.light_sets.len(), 1);
        assert_eq!(doc.arch.light_sets[0].name, "Set 1");
    }

    #[test]
    fn lightset_tool_makes_a_named_set_from_clicked_lights() {
        let mut s = session_with_light();
        s.start("lightset").unwrap();
        s.input(Input::Text("Evening".into())).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.light_sets.len(), 1);
        assert_eq!(doc.arch.light_sets[0].name, "Evening");
        assert_eq!(doc.arch.light_sets[0].lights.keys().cloned().collect::<Vec<_>>(), vec!["lf0".to_string()]);
    }

    #[test]
    fn lightset_tool_all_takes_every_light() {
        let mut s = Session::new();
        let mut doc = s.doc_mut().unwrap();
        doc.arch.lights.push(LightFixture::new(ArchId(0), "Recessed can", Vec2::new(0.0, 0.0)));
        doc.arch.lights.push(LightFixture::new(ArchId(1), "Pendant", Vec2::new(2.0, 0.0)));
        doc.touch_arch();
        s.start("lightset").unwrap();
        s.input(Input::Text("AllSet".into())).unwrap();
        s.input(Input::Keyword("All".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.light_sets.len(), 1);
        assert_eq!(doc.arch.light_sets[0].name, "AllSet");
        assert_eq!(doc.arch.light_sets[0].lights.len(), 2);
        assert!(doc.arch.light_sets[0].lights.contains_key("lf0"));
        assert!(doc.arch.light_sets[0].lights.contains_key("lf1"));
    }

    #[test]
    fn a_light_set_changes_only_the_render() {
        let mut s = session_with_light();
        s.execute("lightset", &json!({ "name": "night", "lights": { "lf0": { "on": false, "brightness": 0.25 } } })).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.lights[0].brightness, 1.0);
        assert!(!doc.arch.light_sets[0].lights["lf0"].on);
        let overrides = std::collections::BTreeMap::from([(
            "lf0".to_string(),
            cadcraft_doc::arch::LightState { on: false, brightness: 0.25, ..Default::default() },
        )]);
        let scene = cadcraft_arch3d::light::scene_lights_with(&doc.arch, &overrides);
        assert!(scene.is_empty());
    }

    #[test]
    fn unknown_light_sets_are_refused() {
        let mut s = session_with_light();
        let err = s.execute("camera", &json!({ "name": "front", "azimuth": 0.0, "lightSet": "missing" })).unwrap_err();
        assert!(err.to_string().contains("unknown light set"));
        let err = s.execute("lightset", &json!({ "name": "bad", "lights": { "lf9": { "on": true } } })).unwrap_err();
        assert!(err.to_string().contains("unknown light"));
    }

    #[test]
    fn empty_lights_object_creates_a_set_with_no_overrides() {
        let mut s = session_with_light();
        let r = s.execute("lightset", &json!({ "name": "empty", "lights": {} })).unwrap();
        assert_eq!(r["lightSet"], json!("empty"));
        assert_eq!(r["lights"], json!(0));
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.light_sets.len(), 1);
        assert!(doc.arch.light_sets[0].lights.is_empty());
    }

    #[test]
    fn brightness_boundaries_are_accepted_and_out_of_range_refused() {
        let mut s = session_with_light();
        // 0.0 and 1.0 are accepted
        s.execute("lightset", &json!({ "name": "a", "lights": { "lf0": { "on": true, "brightness": 0.0 } } })).unwrap();
        s.execute("lightset", &json!({ "name": "b", "lights": { "lf0": { "on": true, "brightness": 1.0 } } })).unwrap();
        // Just outside is refused
        let err = s.execute("lightset", &json!({ "name": "c", "lights": { "lf0": { "on": true, "brightness": 1.0001 } } })).unwrap_err();
        assert!(err.to_string().contains("brightness"));
        let err = s.execute("lightset", &json!({ "name": "d", "lights": { "lf0": { "on": true, "brightness": -0.0001 } } })).unwrap_err();
        assert!(err.to_string().contains("brightness"));
    }

    #[test]
    fn light_set_name_length_boundaries() {
        let mut s = session_with_light();
        let name64 = "a".repeat(64);
        s.execute("lightset", &json!({ "name": name64, "lights": {} })).unwrap();
        let name65 = "a".repeat(65);
        let err = s.execute("lightset", &json!({ "name": name65, "lights": {} })).unwrap_err();
        assert!(err.to_string().contains("64"));
    }

    #[test]
    fn light_set_create_and_delete_are_undoable() {
        let mut s = session_with_light();
        s.execute("lightset", &json!({ "name": "x", "lights": {} })).unwrap();
        assert_eq!(s.doc().unwrap().arch.light_sets.len(), 1);
        s.execute("u", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch.light_sets.len(), 0);
        s.execute("lightset", &json!({ "name": "y", "lights": {} })).unwrap();
        s.execute("lightset.delete", &json!({ "name": "y" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.light_sets.len(), 0);
        s.execute("u", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch.light_sets.len(), 1);
    }

    #[test]
    fn multiple_light_sets_coexist_and_list_in_order() {
        let mut s = session_with_light();
        s.execute("lightset", &json!({ "name": "first", "lights": {} })).unwrap();
        s.execute("lightset", &json!({ "name": "second", "lights": {} })).unwrap();
        s.execute("lightset", &json!({ "name": "third", "lights": {} })).unwrap();
        let r = s.execute("lightset.list", &json!({})).unwrap();
        let names: Vec<String> = r["lightSets"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, vec!["first", "second", "third"]);
    }

    #[test]
    fn replacing_a_light_set_keeps_its_position() {
        let mut s = session_with_light();
        s.execute("lightset", &json!({ "name": "a", "lights": {} })).unwrap();
        s.execute("lightset", &json!({ "name": "b", "lights": {} })).unwrap();
        s.execute("lightset", &json!({ "name": "a", "lights": { "lf0": { "on": false } } })).unwrap();
        let r = s.execute("lightset.list", &json!({})).unwrap();
        let names: Vec<String> = r["lightSets"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, vec!["a", "b"]);
    }

    #[test]
    fn lightset_tool_trims_name_whitespace() {
        let mut s = session_with_light();
        s.start("lightset").unwrap();
        s.input(Input::Text("  My Set  ".into())).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.light_sets.len(), 1);
        assert_eq!(doc.arch.light_sets[0].name, "My Set");
    }

    #[test]
    fn lightset_tool_ignores_nan_point() {
        let mut s = session_with_light();
        s.start("lightset").unwrap();
        s.input(Input::Text("NanTest".into())).unwrap();
        s.input(Input::Point(Vec2::new(f64::NAN, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.light_sets.len(), 1);
        assert_eq!(doc.arch.light_sets[0].name, "NanTest");
        assert!(doc.arch.light_sets[0].lights.is_empty());
    }

    #[test]
    fn lightset_tool_ignores_distant_point() {
        let mut s = session_with_light();
        s.start("lightset").unwrap();
        s.input(Input::Text("Distant".into())).unwrap();
        s.input(Input::Point(Vec2::new(100.0, 100.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.light_sets.len(), 1);
        assert_eq!(doc.arch.light_sets[0].name, "Distant");
        assert!(doc.arch.light_sets[0].lights.is_empty());
    }

    #[test]
    fn lightset_tool_picks_one_of_coincident_lights() {
        let mut s = Session::new();
        let mut doc = s.doc_mut().unwrap();
        doc.arch.lights.push(LightFixture::new(ArchId(0), "Light A", Vec2::new(0.0, 0.0)));
        doc.arch.lights.push(LightFixture::new(ArchId(1), "Light B", Vec2::new(0.0, 0.0)));
        doc.touch_arch();
        s.start("lightset").unwrap();
        s.input(Input::Text("Coincident".into())).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.light_sets.len(), 1);
        assert_eq!(doc.arch.light_sets[0].name, "Coincident");
        assert_eq!(doc.arch.light_sets[0].lights.len(), 1);
    }

    #[test]
    fn lightset_tool_all_with_no_lights() {
        let mut s = Session::new();
        s.start("lightset").unwrap();
        s.input(Input::Text("EmptyAll".into())).unwrap();
        s.input(Input::Keyword("All".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.light_sets.len(), 1);
        assert_eq!(doc.arch.light_sets[0].name, "EmptyAll");
        assert!(doc.arch.light_sets[0].lights.is_empty());
    }

    #[test]
    fn lightset_tool_overwrites_existing_name() {
        let mut s = session_with_light();
        s.execute("lightset", &json!({ "name": "Existing", "lights": {} })).unwrap();
        s.start("lightset").unwrap();
        s.input(Input::Text("Existing".into())).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.light_sets.len(), 1);
        assert_eq!(doc.arch.light_sets[0].name, "Existing");
        assert_eq!(doc.arch.light_sets[0].lights.len(), 1);
    }
}
