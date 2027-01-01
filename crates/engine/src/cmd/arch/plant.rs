//! `plant` and `plant.species`: plants from the catalogue and user species (phase 9).

use std::fs;

use cadcraft_arch::plant::{catalogue, find_species, plant_size, validate_species};
use cadcraft_doc::arch::{ArchId, CrownShape, MAX_PLANT_SPECIES, MAX_PLANTS, Plant, PlantForm, PlantSpecies, plant_label};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad, point_req, str_param};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

/// Species list `add` / `path` command.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("plant", "Plant", run_plant)
            .menu(&["Architecture", "Site and Terrain", "Plant"])
            .interactive(|_| Ok(Box::new(PlantM::default()))),
        CommandSpec::new("plant.edit", "Edit Plant", run_plant_edit).menu(&["Architecture", "Site and Terrain", "Edit Plant"]),
        CommandSpec::new("plant.species", "Plant Species", run_species).noundo(),
    ]
}

/// The default species (the first in the built-in catalogue).
fn default_species() -> String {
    catalogue().first().map(|sp| sp.name.clone()).unwrap_or_default()
}

/// An engine refusal as a re-prompt message (no `invalid parameters for` lead).
fn retry_message(e: EngineError) -> String {
    match e {
        EngineError::BadParams { msg, .. } => msg,
        other => format!("{other}"),
    }
}

/// Interactive `plant` machine: places one plant per click at the current species and
/// height. Enter or Escape ends the run. The species is picked with a keyword from the
/// command's own species list; the `Height` keyword asks for the planted height.
pub struct PlantM {
    species: String,
    height: Option<f64>,
    height_pending: bool,
}

impl Default for PlantM {
    fn default() -> Self {
        Self { species: default_species(), height: None, height_pending: false }
    }
}

impl Interactive for PlantM {
    fn name(&self) -> &'static str {
        "plant"
    }

    fn prompt(&self, s: &Session) -> Prompt {
        if self.height_pending {
            return Prompt {
                message: "Specify planted height:".to_string(),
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
        Prompt {
            message: "Specify plant location:".to_string(),
            note: None,
            keywords: self.species_keywords(s),
            default: None,
            accept: Accept::POINT,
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
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Point(pt) => {
                if self.height_pending || !pt.is_finite() {
                    return Ok(Step::Continue);
                }
                let params = self.plant_params(&pt);
                match s.execute("plant", &params) {
                    Ok(_) => Ok(Step::Continue),
                    // A refusal is shown as a re-prompt message; the tool stays at the prompt.
                    Err(e) => {
                        s.echo(retry_message(e));
                        Ok(Step::Continue)
                    }
                }
            }
            Input::Text(txt) => {
                if self.height_pending {
                    return self.parse_height(s, &txt);
                }
                let t = txt.trim();
                if t.is_empty() {
                    return Ok(Step::Continue);
                }
                if t.eq_ignore_ascii_case("height") {
                    self.height_pending = true;
                    return Ok(Step::Continue);
                }
                if let Some(name) = self.species_for(s, t) {
                    self.species = name;
                }
                Ok(Step::Continue)
            }
            // The command line sends the prompt's keywords as these inputs.
            Input::Keyword(k) => self.input(s, Input::Text(k)),
            Input::Enter => {
                if self.height_pending {
                    self.height_pending = false;
                    Ok(Step::Continue)
                } else {
                    Ok(Step::Done)
                }
            }
            Input::Cancel => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
}

impl PlantM {
    /// All species the command accepts (built-in catalogue plus user species).
    fn species_list(&self, s: &Session) -> Vec<String> {
        let mut list: Vec<String> = catalogue().iter().map(|sp| sp.name.clone()).collect();
        if let Ok(doc) = s.doc() {
            for sp in &doc.arch.plant_species {
                list.push(sp.name.clone());
            }
        }
        list
    }

    /// The keyword list shown in the prompt: every species plus `Height`.
    fn species_keywords(&self, s: &Session) -> Vec<String> {
        let mut keywords = self.species_list(s);
        keywords.push("Height".to_string());
        keywords
    }

    /// The species whose name matches `text` (case-insensitive), if any.
    fn species_for(&self, s: &Session, text: &str) -> Option<String> {
        self.species_list(s).into_iter().find(|name| name.eq_ignore_ascii_case(text))
    }

    /// The selected species' mature height (the `plantedHeight` upper bound).
    fn mature_height(&self, s: &Session) -> Option<f64> {
        let name = &self.species;
        if let Ok(doc) = s.doc() {
            if let Some(sp) = doc.arch.plant_species.iter().find(|sp| sp.name.eq_ignore_ascii_case(name)) {
                return Some(sp.mature_height);
            }
        }
        catalogue().iter().find(|sp| sp.name.eq_ignore_ascii_case(name)).map(|sp| sp.mature_height)
    }

    /// Build the JSON parameter object the JSON `plant` command accepts.
    fn plant_params(&self, at: &Vec2) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("species".to_string(), json!(self.species));
        map.insert("at".to_string(), json!([at.x, at.y]));
        if let Some(h) = self.height {
            map.insert("plantedHeight".to_string(), json!(h));
        }
        Value::Object(map)
    }

    /// Parse `txt` as the planted height; rejects non-positive, non-finite and
    /// over-mature values by re-prompting.
    fn parse_height(&mut self, s: &mut Session, txt: &str) -> Result<Step> {
        match txt.trim().parse::<f64>() {
            Ok(v) if v.is_finite() && v > 0.0 => {
                if let Some(max) = self.mature_height(s) {
                    if v > max {
                        s.echo(format!("`plantedHeight` must be <= {} m for `{}`", max, self.species));
                        return Ok(Step::Continue);
                    }
                }
                self.height = Some(v);
                self.height_pending = false;
                Ok(Step::Continue)
            }
            _ => {
                s.echo("Enter a height in metres.");
                Ok(Step::Continue)
            }
        }
    }
}

fn parse_plant_label(label: &str) -> Option<ArchId> {
    let label = label.trim();
    if label.is_empty() {
        return None;
    }
    let digits = label.strip_prefix('p').or_else(|| label.strip_prefix('P')).unwrap_or(label);
    let digits = digits.strip_prefix('l').or_else(|| digits.strip_prefix('L')).unwrap_or(digits);
    let n = digits.parse::<u32>().ok()?;
    Some(ArchId(n))
}

fn parse_form_value(value: &str) -> Option<PlantForm> {
    match value.trim().to_ascii_lowercase().as_str() {
        "deciduous-tree" | "deciduous tree" => Some(PlantForm::DeciduousTree),
        "evergreen-tree" | "evergreen tree" => Some(PlantForm::EvergreenTree),
        "shrub" => Some(PlantForm::Shrub),
        "ground-cover" | "ground cover" => Some(PlantForm::GroundCover),
        _ => None,
    }
}

fn parse_crown_value(value: &str) -> Option<CrownShape> {
    match value.trim().to_ascii_lowercase().as_str() {
        "sphere" => Some(CrownShape::Sphere),
        "cone" => Some(CrownShape::Cone),
        "ellipsoid" => Some(CrownShape::Ellipsoid),
        _ => None,
    }
}

fn species_to_json(species: &PlantSpecies, builtin: bool) -> Value {
    json!({
        "name": species.name,
        "form": match species.form {
            PlantForm::DeciduousTree => "deciduous-tree",
            PlantForm::EvergreenTree => "evergreen-tree",
            PlantForm::Shrub => "shrub",
            PlantForm::GroundCover => "ground-cover",
        },
        "crown": match species.crown {
            CrownShape::Sphere => "sphere",
            CrownShape::Cone => "cone",
            CrownShape::Ellipsoid => "ellipsoid",
        },
        "matureHeight": species.mature_height,
        "matureSpread": species.mature_spread,
        "plantedHeight": species.planted_height,
        "yearsToMature": species.years_to_mature,
        "builtin": builtin,
    })
}

fn parse_species_object(value: &Value) -> Result<PlantSpecies> {
    let name =
        str_param(value, "name").map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| bad("plant.species", "`name` is required"))?.to_string();

    let form = value
        .get("form")
        .and_then(Value::as_str)
        .and_then(parse_form_value)
        .ok_or_else(|| bad("plant.species", format!("invalid `form` for `{name}`")))?;

    let crown = value
        .get("crown")
        .and_then(Value::as_str)
        .and_then(parse_crown_value)
        .ok_or_else(|| bad("plant.species", format!("invalid `crown` for `{name}`")))?;

    let mature_height = value
        .get("matureHeight")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .ok_or_else(|| bad("plant.species", format!("`matureHeight` for `{name}` is required")))?;

    let mature_spread = value
        .get("matureSpread")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .ok_or_else(|| bad("plant.species", format!("`matureSpread` for `{name}` is required")))?;

    let planted_height = value
        .get("plantedHeight")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .ok_or_else(|| bad("plant.species", format!("`plantedHeight` for `{name}` is required")))?;

    let years_to_mature = value
        .get("yearsToMature")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .ok_or_else(|| bad("plant.species", format!("`yearsToMature` for `{name}` is required")))?;

    let mut species = PlantSpecies { name, form, crown, mature_height, mature_spread, planted_height, years_to_mature };
    validate_species(&species).map_err(|msg| bad("plant.species", format!("{msg} (`{}`)", species.name)))?;
    species.name = species.name.trim().to_string();
    Ok(species)
}

fn read_species_file(path: &str) -> Result<Vec<PlantSpecies>> {
    if cfg!(target_arch = "wasm32") {
        return Err(bad("plant.species", "`path` is not supported in wasm"));
    }
    crate::file_access::check_read(path).map_err(|e| bad("plant.species", e))?;
    let text = fs::read_to_string(path).map_err(|err| bad("plant.species", format!("could not read `{path}`: {err}")))?;
    let value: Value = serde_json::from_str(&text).map_err(|err| bad("plant.species", format!("invalid species file `{path}`: {err}")))?;
    let values = value.as_array().ok_or_else(|| bad("plant.species", format!("`path` must hold an array of species in `{path}`")))?;
    values.iter().map(|v| parse_species_object(&as_the_command_spells_it(v))).collect()
}

/// A species of a file. Files keep what they were written with, `mature_height` as well as `matureHeight`.
fn as_the_command_spells_it(species: &Value) -> Value {
    let mut out = species.clone();
    if let Some(map) = out.as_object_mut() {
        for (old, new) in [
            ("mature_height", "matureHeight"),
            ("mature_spread", "matureSpread"),
            ("planted_height", "plantedHeight"),
            ("years_to_mature", "yearsToMature"),
        ] {
            if let Some(v) = map.remove(old) {
                map.entry(new).or_insert(v);
            }
        }
    }
    out
}

fn run_plant_edit(session: &mut Session, params: &Value) -> Result<Value> {
    let obj = params.as_object().ok_or_else(|| bad("plant.edit", "the parameters must be an object"))?;
    let id_value =
        obj.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| bad("plant.edit", "`id` is required"))?;
    let id = parse_plant_label(id_value).ok_or_else(|| bad("plant.edit", format!("unknown plant `{id_value}`")))?;

    let mut doc = session.doc_mut()?;
    let idx = doc.arch.plants.iter().position(|plant| plant.id == id).ok_or_else(|| bad("plant.edit", format!("unknown plant `{id_value}`")))?;
    let mut plant = doc.arch.plants[idx].clone();

    if let Some(value) = obj.get("at") {
        if value.is_null() {
            return Err(bad("plant.edit", "`at` must be [x, y]"));
        }
        let at = point_req("plant.edit", params, "at")?;
        if !at.is_finite() {
            return Err(bad("plant.edit", "`at` must hold finite coordinates"));
        }
        plant.position = at;
    }

    doc.arch.plants[idx] = plant.clone();
    doc.touch_arch();
    Ok(json!({ "id": plant_label(id), "at": [plant.position.x, plant.position.y] }))
}

fn run_plant(session: &mut Session, params: &Value) -> Result<Value> {
    let species_name = str_param(params, "species").map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| bad("plant", "`species` is required"))?;

    let model = session.doc()?.arch.clone();
    let species =
        find_species(&model, species_name).ok_or_else(|| bad("plant", format!("unknown species `{species_name}`; plant.species lists them")))?;

    let age = match params.get("age") {
        None | Some(Value::Null) => 0.0,
        Some(value) => value.as_f64().filter(|v| v.is_finite() && *v >= 0.0).ok_or_else(|| bad("plant", "`age` must be a finite number >= 0"))?,
    };

    let planted_height = match params.get("plantedHeight") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let h = value
                .as_f64()
                .filter(|v| v.is_finite() && *v > 0.0 && *v <= species.mature_height)
                .ok_or_else(|| bad("plant", format!("`plantedHeight` must be finite, > 0 and <= {}", species.mature_height)))?;
            Some(h)
        }
    };

    let at = point_req("plant", params, "at")?;
    if !at.is_finite() {
        return Err(bad("plant", "`at` must hold finite coordinates"));
    }

    let doc = session.doc_mut()?;
    if doc.arch.plants.len() >= MAX_PLANTS {
        return Err(bad("plant", format!("at most {} plants are allowed", MAX_PLANTS)));
    }

    let id = ArchId(doc.arch.next_plant_id);
    doc.arch.next_plant_id = doc.arch.next_plant_id.saturating_add(1);
    let plant = Plant { id, species: species.name.clone(), position: at, age, planted_height };
    doc.arch.plants.push(plant.clone());
    doc.touch_arch();

    let (height, spread) = plant_size(&species, &plant);
    Ok(json!({ "plant": format!("pl{}", id.0), "height": height, "spread": spread }))
}

fn run_species(session: &mut Session, params: &Value) -> Result<Value> {
    if params.as_object().is_some_and(|obj| obj.is_empty()) {
        let doc = session.doc()?;
        let mut species = catalogue().into_iter().map(|sp| species_to_json(&sp, true)).collect::<Vec<_>>();
        species.extend(doc.arch.plant_species.iter().map(|sp| species_to_json(sp, false)));
        return Ok(json!({ "species": species }));
    }

    let mut parsed = Vec::new();
    if let Some(add) = params.get("add") {
        let values = add.as_array().ok_or_else(|| bad("plant.species", "`add` must be an array of species objects"))?;
        for value in values {
            if !value.is_object() {
                return Err(bad("plant.species", "each `add` item must be a species object"));
            }
            parsed.push(parse_species_object(value)?);
        }
    }
    if let Some(path) = params.get("path") {
        let path = path.as_str().ok_or_else(|| bad("plant.species", "`path` must be a path string"))?;
        parsed.extend(read_species_file(path)?);
    }

    if parsed.is_empty() {
        let doc = session.doc()?;
        let mut species = catalogue().into_iter().map(|sp| species_to_json(&sp, true)).collect::<Vec<_>>();
        species.extend(doc.arch.plant_species.iter().map(|sp| species_to_json(sp, false)));
        return Ok(json!({ "species": species }));
    }

    let doc = session.doc()?;
    let builtins = catalogue();
    let mut existing = doc.arch.plant_species.clone();
    let mut added_names = Vec::new();

    for sp in parsed {
        let name = sp.name.trim().to_string();
        if builtins.iter().any(|builtin| builtin.name.eq_ignore_ascii_case(&name)) {
            return Err(bad("plant.species", format!("`{name}` is already a built-in species")));
        }

        if let Some(index) = existing.iter().position(|existing| existing.name.eq_ignore_ascii_case(&name)) {
            existing[index] = sp.clone();
        } else {
            existing.push(sp.clone());
        }
        added_names.push(name.clone());
        if existing.len() > MAX_PLANT_SPECIES {
            return Err(bad("plant.species", format!("at most {} plant species are allowed", MAX_PLANT_SPECIES)));
        }
    }

    let doc = session.doc_mut()?;
    doc.arch.plant_species = existing;
    doc.touch_arch();
    Ok(json!({ "added": added_names }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plant_places_a_catalogue_species() {
        let mut session = Session::new();
        let out = run_plant(&mut session, &json!({"species": "Colorado Blue Spruce", "at": [10.0, 10.0], "age": 30.0})).unwrap();
        assert_eq!(out["plant"], "pl0");
        assert!((out["height"].as_f64().unwrap() - 15.0).abs() < 1e-9);
        assert!((out["spread"].as_f64().unwrap() - 5.0).abs() < 1e-9);
    }

    #[test]
    fn plant_grows_with_age() {
        let mut session = Session::new();
        let out = run_plant(&mut session, &json!({"species": "Colorado Blue Spruce", "at": [0.0, 0.0], "age": 15.0})).unwrap();
        let height = out["height"].as_f64().unwrap();
        let spread = out["spread"].as_f64().unwrap();
        assert!((height - 8.25).abs() < 1e-9);
        assert!((spread - 2.75).abs() < 1e-9);
    }

    #[test]
    fn plant_refuses_unknown_species_and_bad_age() {
        let mut session = Session::new();
        let err = run_plant(&mut session, &json!({"species": "Nonesuch", "at": [0.0, 0.0]})).unwrap_err();
        assert!(matches!(err, crate::EngineError::BadParams { .. }));
        let err = run_plant(&mut session, &json!({"species": "Colorado Blue Spruce", "at": [0.0, 0.0], "age": -1.0})).unwrap_err();
        assert!(matches!(err, crate::EngineError::BadParams { .. }));
    }

    #[test]
    fn plant_species_lists_the_catalogue() {
        let mut session = Session::new();
        let out = run_species(&mut session, &json!({})).unwrap();
        let species = out["species"].as_array().unwrap();
        assert!(species.iter().any(|item| item["name"].as_str() == Some("Colorado Blue Spruce")));
        assert!(species.iter().any(|item| item["builtin"].as_bool() == Some(true)));
    }

    #[test]
    fn plant_species_adds_from_json_and_refuses_duplicates_of_builtins() {
        let mut session = Session::new();
        let file = std::env::temp_dir().join("cadcraft-plant-species.json");
        std::fs::write(
            &file,
            r#"[{"name":"Saskatoon","form":"shrub","crown":"sphere","matureHeight":4.0,"matureSpread":3.0,"plantedHeight":1.0,"yearsToMature":10.0}]"#,
        )
        .unwrap();
        let added = run_species(&mut session, &json!({"path": file.to_string_lossy().as_ref()})).unwrap();
        assert_eq!(added["added"].as_array().unwrap()[0], "Saskatoon");
        // A file written with the old spelling is still read; the command itself takes the new one only.
        let old = r#"[{"name":"Hazel","form":"shrub","crown":"sphere","mature_height":4.0,"mature_spread":3.0,"planted_height":1.0,"years_to_mature":10.0}]"#;
        std::fs::write(&file, old).unwrap();
        assert_eq!(run_species(&mut session, &json!({"path": file.to_string_lossy().as_ref()})).unwrap()["added"][0], "Hazel");
        let add: Value = serde_json::from_str(old).unwrap();
        assert!(session.execute("plant.species", &json!({ "add": add })).unwrap_err().to_string().contains("matureHeight"));

        let err = run_species(&mut session, &json!({"add": [{"name": "Red Oak", "form": "shrub", "crown": "sphere", "matureHeight": 1.0, "matureSpread": 1.0, "plantedHeight": 0.5, "yearsToMature": 2.0}]})).unwrap_err();
        assert!(matches!(err, crate::EngineError::BadParams { .. }));
    }

    #[test]
    fn plant_refuses_planted_height_above_mature() {
        let mut session = Session::new();
        let err = run_plant(&mut session, &json!({"species": "Colorado Blue Spruce", "at": [0.0, 0.0], "plantedHeight": 20.0})).unwrap_err();
        assert!(matches!(err, crate::EngineError::BadParams { .. }));
    }

    #[test]
    fn plant_refuses_zero_planted_height() {
        let mut session = Session::new();
        let err = run_plant(&mut session, &json!({"species": "Colorado Blue Spruce", "at": [0.0, 0.0], "plantedHeight": 0.0})).unwrap_err();
        assert!(matches!(err, crate::EngineError::BadParams { .. }));
    }

    #[test]
    fn plant_delete_refuses_unknown_label() {
        let mut session = Session::new();
        let err = session.execute("plant.delete", &json!({"id": "pl99"})).unwrap_err();
        assert!(matches!(err, crate::EngineError::BadParams { .. }));
    }

    #[test]
    fn species_add_replaces_existing_user_species() {
        let mut session = Session::new();
        let added = run_species(&mut session, &json!({"add": [{"name": "Test Shrub", "form": "shrub", "crown": "sphere", "matureHeight": 2.0, "matureSpread": 1.5, "plantedHeight": 0.5, "yearsToMature": 5.0}]})).unwrap();
        assert_eq!(added["added"].as_array().unwrap()[0], "Test Shrub");
        let added2 = run_species(&mut session, &json!({"add": [{"name": "Test Shrub", "form": "shrub", "crown": "cone", "matureHeight": 3.0, "matureSpread": 2.0, "plantedHeight": 0.5, "yearsToMature": 8.0}]})).unwrap();
        assert_eq!(added2["added"].as_array().unwrap()[0], "Test Shrub");
        let list = run_species(&mut session, &json!({})).unwrap();
        let species = list["species"].as_array().unwrap();
        let test_shrub = species.iter().find(|s| s["name"].as_str() == Some("Test Shrub")).unwrap();
        assert_eq!(test_shrub["crown"].as_str().unwrap(), "cone");
        assert_eq!(test_shrub["matureHeight"].as_f64().unwrap(), 3.0);
    }

    #[test]
    fn species_add_refuses_missing_fields() {
        let mut session = Session::new();
        let err = run_species(&mut session, &json!({"add": [{"name": "Test"}]})).unwrap_err();
        assert!(matches!(err, crate::EngineError::BadParams { .. }));
    }

    #[test]
    fn plant_refuses_missing_at() {
        let mut session = Session::new();
        let err = run_plant(&mut session, &json!({"species": "Colorado Blue Spruce"})).unwrap_err();
        assert!(matches!(err, crate::EngineError::BadParams { .. }));
    }

    #[test]
    fn plant_tool_places_a_plant_at_each_click() {
        let mut s = Session::new();
        s.start("plant").unwrap();
        s.input(Input::Point(Vec2::new(5.0, 3.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.plants.len(), 1);
        s.input(Input::Point(Vec2::new(6.0, 3.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.plants.len(), 2);
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
        assert_eq!(s.doc().unwrap().arch.plants.len(), 2);
    }

    #[test]
    fn plant_tool_keyword_picks_the_species() {
        let mut s = Session::new();
        let list = catalogue();
        assert!(!list.is_empty());
        let species = list
            .iter()
            .find(|sp| sp.name != default_species())
            .map(|sp| sp.name.clone())
            .unwrap_or_else(|| list.first().map(|sp| sp.name.clone()).unwrap_or_default());
        s.start("plant").unwrap();
        s.input(Input::Keyword(species.clone())).unwrap();
        s.input(Input::Point(Vec2::new(5.0, 3.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.plants.len(), 1);
        assert_eq!(s.doc().unwrap().arch.plants[0].species, species);
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
    }

    #[test]
    fn plant_tool_enter_ends_the_run() {
        let mut s = Session::new();
        s.start("plant").unwrap();
        s.input(Input::Point(Vec2::new(5.0, 3.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.plants.len(), 1);
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
        assert_eq!(s.doc().unwrap().arch.plants.len(), 1);
    }

    #[test]
    fn plant_tool_height_keyword_sets_planted_height() {
        let mut s = Session::new();
        s.start("plant").unwrap();
        s.input(Input::Keyword("Height".to_string())).unwrap();
        s.input(Input::Text("5".to_string())).unwrap();
        s.input(Input::Point(Vec2::new(5.0, 3.0))).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.plants.len(), 1);
        assert_eq!(doc.arch.plants[0].planted_height, Some(5.0));
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
    }

    #[test]
    fn plant_tool_non_finite_point_is_ignored() {
        let mut s = Session::new();
        s.start("plant").unwrap();
        s.input(Input::Point(Vec2::new(f64::NAN, 3.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.plants.len(), 0);
        s.input(Input::Point(Vec2::new(f64::INFINITY, 3.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.plants.len(), 0);
        s.input(Input::Point(Vec2::new(5.0, 3.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.plants.len(), 1);
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
    }

    #[test]
    fn plant_tool_unknown_keyword_is_ignored() {
        let mut s = Session::new();
        s.start("plant").unwrap();
        s.input(Input::Keyword("Nonesuch".to_string())).unwrap();
        s.input(Input::Point(Vec2::new(5.0, 3.0))).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.plants.len(), 1);
        assert_eq!(doc.arch.plants[0].species, default_species());
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
    }

    #[test]
    fn plant_tool_height_too_large_is_rejected() {
        let mut s = Session::new();
        s.start("plant").unwrap();
        s.input(Input::Keyword("Height".to_string())).unwrap();
        s.input(Input::Text("100".to_string())).unwrap();
        s.input(Input::Point(Vec2::new(5.0, 3.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.plants.len(), 0);
        s.input(Input::Text("5".to_string())).unwrap();
        s.input(Input::Point(Vec2::new(5.0, 3.0))).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.plants.len(), 1);
        assert_eq!(doc.arch.plants[0].planted_height, Some(5.0));
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
    }

    #[test]
    fn plant_tool_cancel_with_escape() {
        let mut s = Session::new();
        s.start("plant").unwrap();
        s.input(Input::Point(Vec2::new(5.0, 3.0))).unwrap();
        assert_eq!(s.doc().unwrap().arch.plants.len(), 1);
        s.input(Input::Cancel).unwrap();
        assert!(s.running.is_none());
        assert_eq!(s.doc().unwrap().arch.plants.len(), 1);
    }

    #[test]
    fn run_plant_planted_height_exactly_mature_is_ok() {
        let mut session = Session::new();
        let out = run_plant(&mut session, &json!({"species": "Colorado Blue Spruce", "at": [0.0, 0.0], "plantedHeight": 15.0})).unwrap();
        assert_eq!(out["plant"], "pl0");
    }

    #[test]
    fn plant_edit_rejects_hostile_params() {
        let mut session = Session::new();
        session.execute("plant", &json!({"species": "Colorado Blue Spruce", "at": [0.0, 0.0]})).unwrap();
        let err = session.execute("plant.edit", &json!({"id": "pl0", "rotation": 45.0, "evil": true})).unwrap_err();
        assert!(matches!(err, crate::EngineError::BadParams { .. }));
        let err = run_plant_edit(&mut session, &json!({"id": "pl0", "at": [1.0, "nope"]})).unwrap_err();
        assert!(matches!(err, crate::EngineError::BadParams { .. }));
    }
}
