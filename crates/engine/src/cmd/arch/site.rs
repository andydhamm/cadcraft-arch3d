//! `site`: where the drawing is on Earth (phase 9).

use serde_json::{Map, Value, json};

use cadcraft_doc::arch::{SiteLocation, SiteReference};

use crate::{
    EngineError, Input, Prompt, Result, Session, Step,
    cmd::{CommandSpec, bad, point_value},
    prompt::{Accept, Interactive},
};

/// Command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new("site", "Site Location", run_site)
        .menu(&["Architecture", "Site and Terrain", "Site Location"])
        .params(
            "{latitude?, longitude?, elevation?, trueNorth?, reference?: {point: [x,y], easting, northing, crs}, northArrowAt?: [x,y], clear?: true}",
        )
        .interactive(|_| Ok(Box::new(SiteM::default())))]
}

const KEYS: [&str; 7] = ["latitude", "longitude", "elevation", "trueNorth", "reference", "northArrowAt", "clear"];

/// A finite number under `key`, or a refusal.
fn number(obj: &Map<String, Value>, key: &str) -> Result<Option<f64>> {
    match obj.get(key) {
        None => Ok(None),
        Some(v) => match v.as_f64().filter(|x| x.is_finite()) {
            Some(x) => Ok(Some(x)),
            None => Err(bad("site", format!("`{key}` must be a finite number"))),
        },
    }
}

fn parse_reference(v: &Value) -> Result<SiteReference> {
    let obj = v.as_object().ok_or_else(|| bad("site", "`reference` must be an object or null"))?;
    if let Some(k) = obj.keys().find(|k| !["point", "easting", "northing", "crs"].contains(&k.as_str())) {
        return Err(bad("site", format!("unknown `reference` key `{k}`")));
    }
    let point = obj.get("point").and_then(point_value).ok_or_else(|| bad("site", "`reference.point` ([x, y]) is required"))?;
    let easting = number(obj, "easting")?.ok_or_else(|| bad("site", "`reference.easting` (number) is required"))?;
    let northing = number(obj, "northing")?.ok_or_else(|| bad("site", "`reference.northing` (number) is required"))?;
    let crs = match obj.get("crs") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err(bad("site", "`reference.crs` must be a string")),
    };
    Ok(SiteReference { point, easting, northing, crs })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SiteAsk {
    Latitude,
    Longitude,
    North,
    TimeZone,
}

#[derive(Default)]
pub struct SiteM {
    ask: Option<SiteAsk>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    true_north: Option<f64>,
    time_zone: Option<f64>,
}

impl SiteM {
    fn current(&self, s: &Session) -> SiteLocation {
        let mut current = s.doc().ok().and_then(|d| d.arch.site.clone()).unwrap_or_default();
        if let Some(v) = self.latitude {
            current.latitude = v;
        }
        if let Some(v) = self.longitude {
            current.longitude = v;
        }
        if let Some(v) = self.true_north {
            current.true_north = v;
        }
        current
    }

    fn params(&self, s: &Session) -> Value {
        let current = self.current(s);
        let mut obj = serde_json::Map::new();
        if self.latitude.is_some() || current.latitude.is_finite() {
            obj.insert("latitude".to_string(), json!(self.latitude.unwrap_or(current.latitude)));
        }
        if self.longitude.is_some() || current.longitude.is_finite() {
            obj.insert("longitude".to_string(), json!(self.longitude.unwrap_or(current.longitude)));
        }
        if self.true_north.is_some() || current.true_north.is_finite() {
            obj.insert("trueNorth".to_string(), json!(self.true_north.unwrap_or(current.true_north)));
        }
        Value::Object(obj)
    }

    fn finish(&self, s: &mut Session) -> Result<Step> {
        let params = self.params(s);
        s.execute("site", &params).map_err(|e| match e {
            EngineError::BadParams { msg, .. } => EngineError::Other(msg),
            other => other,
        })?;
        Ok(Step::Done)
    }

    fn parse_number(value: &str, label: &str) -> Result<f64> {
        let n = value.trim().parse::<f64>().map_err(|_| EngineError::Other(format!("{label} must be a finite number.")))?;
        if !n.is_finite() {
            return Err(EngineError::Other(format!("{label} must be a finite number.")));
        }
        Ok(n)
    }

    fn parse_pair(&self, text: &str) -> Result<(f64, f64)> {
        let mut parts = text.split(',');
        let lat = parts.next().ok_or_else(|| EngineError::Other("Use latitude,longitude or a keyword.".into()))?;
        let lon = parts.next().ok_or_else(|| EngineError::Other("Use latitude,longitude or a keyword.".into()))?;
        if parts.next().is_some() {
            return Err(EngineError::Other("Use latitude,longitude or a keyword.".into()));
        }
        Ok((Self::parse_number(lat, "Latitude")?, Self::parse_number(lon, "Longitude")?))
    }
}

impl Interactive for SiteM {
    fn name(&self) -> &'static str {
        "site"
    }

    fn prompt(&self, s: &Session) -> Prompt {
        let current = self.current(s);
        let keywords = ["Latitude", "Longitude", "North", "TimeZone"];
        match self.ask {
            Some(SiteAsk::Latitude) => Prompt::new("Site latitude:", Accept::TEXT).default(current.latitude.to_string()).kw(&keywords),
            Some(SiteAsk::Longitude) => Prompt::new("Site longitude:", Accept::TEXT).default(current.longitude.to_string()).kw(&keywords),
            Some(SiteAsk::North) => Prompt::new("True north:", Accept::TEXT).default(current.true_north.to_string()).kw(&keywords),
            Some(SiteAsk::TimeZone) => Prompt::new("Time zone:", Accept::TEXT).default(self.time_zone.unwrap_or(0.0).to_string()).kw(&keywords),
            None => Prompt::new("Site location:", Accept::TEXT).default(format!("{},{}", current.latitude, current.longitude)).kw(&keywords),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Keyword(k) => {
                let word = k.trim();
                if word.is_empty() {
                    if self.ask.is_some() {
                        self.ask = None;
                        return Ok(Step::Continue);
                    }
                    return self.finish(s);
                }
                match word.to_ascii_lowercase().as_str() {
                    "latitude" => {
                        self.ask = Some(SiteAsk::Latitude);
                        Ok(Step::Continue)
                    }
                    "longitude" => {
                        self.ask = Some(SiteAsk::Longitude);
                        Ok(Step::Continue)
                    }
                    "north" => {
                        self.ask = Some(SiteAsk::North);
                        Ok(Step::Continue)
                    }
                    "timezone" => {
                        self.ask = Some(SiteAsk::TimeZone);
                        Ok(Step::Continue)
                    }
                    _ => Err(EngineError::Other(format!("Unknown option `{word}`: choose Latitude, Longitude, North or TimeZone, or press Enter."))),
                }
            }
            Input::Enter => {
                if self.ask.is_some() {
                    self.ask = None;
                    return Ok(Step::Continue);
                }
                self.finish(s)
            }
            Input::Text(t) => {
                let text = t.trim();
                if text.is_empty() {
                    if self.ask.is_some() {
                        self.ask = None;
                        return Ok(Step::Continue);
                    }
                    return self.finish(s);
                }
                if let Some(field) = self.ask.take() {
                    let value = match field {
                        SiteAsk::Latitude => Self::parse_number(text, "Latitude")?,
                        SiteAsk::Longitude => Self::parse_number(text, "Longitude")?,
                        SiteAsk::North => Self::parse_number(text, "North")?,
                        SiteAsk::TimeZone => {
                            let v = Self::parse_number(text, "TimeZone")?;
                            self.time_zone = Some(v);
                            return Ok(Step::Continue);
                        }
                    };
                    match field {
                        SiteAsk::Latitude => self.latitude = Some(value),
                        SiteAsk::Longitude => self.longitude = Some(value),
                        SiteAsk::North => self.true_north = Some(value),
                        SiteAsk::TimeZone => {}
                    }
                    return Ok(Step::Continue);
                }
                match text.to_ascii_lowercase().as_str() {
                    "latitude" | "longitude" | "north" | "timezone" => {
                        self.ask = Some(match text.to_ascii_lowercase().as_str() {
                            "latitude" => SiteAsk::Latitude,
                            "longitude" => SiteAsk::Longitude,
                            "north" => SiteAsk::North,
                            _ => SiteAsk::TimeZone,
                        });
                        Ok(Step::Continue)
                    }
                    _ => {
                        if let Ok((lat, lon)) = self.parse_pair(text) {
                            self.latitude = Some(lat);
                            self.longitude = Some(lon);
                            Ok(Step::Continue)
                        } else {
                            Err(EngineError::Other("Use latitude,longitude or a keyword.".into()))
                        }
                    }
                }
            }
            _ => Ok(Step::Continue),
        }
    }
}

/// The reply describing the drawing's site.
fn describe(s: &Session) -> Result<Value> {
    let model = &s.doc()?.arch;
    let Some(site) = &model.site else { return Ok(json!({ "site": null })) };
    let reference =
        site.reference.as_ref().map(|r| json!({ "point": [r.point.x, r.point.y], "easting": r.easting, "northing": r.northing, "crs": r.crs }));
    let arrow = cadcraft_arch::site::north_arrow(model).map(|a| json!({ "at": [a.at.x, a.at.y], "direction": [a.direction.x, a.direction.y] }));
    Ok(json!({ "site": {
        "latitude": site.latitude,
        "longitude": site.longitude,
        "elevation": site.elevation,
        "trueNorth": site.true_north,
        "reference": reference,
        "northArrow": arrow,
    } }))
}

/// Set, merge into, report or clear the site location. With no keys nothing is written.
fn run_site(s: &mut Session, params: &Value) -> Result<Value> {
    let empty = Map::new();
    let obj = match params {
        Value::Null => &empty,
        Value::Object(o) => o,
        _ => return Err(bad("site", "params must be an object")),
    };
    if let Some(k) = obj.keys().find(|k| !KEYS.contains(&k.as_str())) {
        return Err(bad("site", format!("unknown key `{k}`")));
    }
    let clear = match obj.get("clear") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(bad("site", "`clear` must be true or false")),
    };
    if obj.is_empty() {
        return describe(s);
    }
    if clear {
        if obj.len() > 1 {
            return Err(bad("site", "`clear` cannot be combined with other keys"));
        }
        s.doc()?;
        let d = s.doc_mut()?;
        d.arch.site = None;
        d.touch_arch();
        return describe(s);
    }

    let mut site: SiteLocation = s.doc()?.arch.site.clone().unwrap_or_default();
    if let Some(v) = number(obj, "latitude")? {
        site.latitude = v;
    }
    if let Some(v) = number(obj, "longitude")? {
        site.longitude = v;
    }
    if let Some(v) = number(obj, "elevation")? {
        site.elevation = v;
    }
    if let Some(v) = number(obj, "trueNorth")? {
        site.true_north = v;
    }
    match obj.get("reference") {
        None => {}
        Some(Value::Null) => site.reference = None,
        Some(v) => site.reference = Some(parse_reference(v)?),
    }
    match obj.get("northArrowAt") {
        None => {}
        Some(Value::Null) => site.north_arrow_at = None,
        Some(v) => site.north_arrow_at = Some(point_value(v).ok_or_else(|| bad("site", "`northArrowAt` must be [x, y] or null"))?),
    }
    cadcraft_arch::site::validate_site(&site).map_err(|e| bad("site", e))?;

    let d = s.doc_mut()?;
    d.arch.site = Some(site);
    d.touch_arch();
    describe(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrow_dir(r: &Value) -> (f64, f64) {
        let d = &r["site"]["northArrow"]["direction"];
        (d[0].as_f64().unwrap_or(f64::NAN), d[1].as_f64().unwrap_or(f64::NAN))
    }

    #[test]
    fn site_sets_merges_and_clears() {
        let mut s = Session::new();
        assert_eq!(s.execute("site", &json!({})).unwrap()["site"], Value::Null);
        let rev = s.doc().unwrap().arch_revision;
        let r = s.execute("site", &json!({ "latitude": 51.05, "longitude": -114.07, "elevation": 1045.0 })).unwrap();
        assert_eq!(r["site"]["latitude"], json!(51.05));
        assert!(s.doc().unwrap().arch_revision > rev);
        let r = s
            .execute(
                "site",
                &json!({ "trueNorth": 30.0, "reference": { "point": [0, 0], "easting": 500000.0, "northing": 5655000.0, "crs": "EPSG:32611" } }),
            )
            .unwrap();
        assert_eq!(r["site"]["latitude"], json!(51.05), "merge keeps earlier keys");
        assert_eq!(r["site"]["trueNorth"], json!(30.0));
        assert_eq!(r["site"]["reference"]["crs"], json!("EPSG:32611"));
        // Query only: nothing is written.
        let rev = s.doc().unwrap().arch_revision;
        let r = s.execute("site", &json!({})).unwrap();
        assert_eq!(r["site"]["elevation"], json!(1045.0));
        assert_eq!(s.doc().unwrap().arch_revision, rev);
        let r = s.execute("site", &json!({ "reference": null, "northArrowAt": [5, 6] })).unwrap();
        assert_eq!(r["site"]["reference"], Value::Null);
        assert_eq!(r["site"]["northArrow"]["at"], json!([5.0, 6.0]));
        let r = s.execute("site", &json!({ "northArrowAt": null })).unwrap();
        assert!(s.doc().unwrap().arch.site.as_ref().unwrap().north_arrow_at.is_none());
        assert_eq!(r["site"]["trueNorth"], json!(30.0));
        let r = s.execute("site", &json!({ "clear": true })).unwrap();
        assert_eq!(r["site"], Value::Null);
        assert!(s.doc().unwrap().arch.site.is_none());
    }

    #[test]
    fn site_refuses_bad_values_and_changes_nothing() {
        let mut s = Session::new();
        s.execute("site", &json!({ "latitude": 10.0 })).unwrap();
        let before = s.doc().unwrap().arch.site.clone();
        let rev = s.doc().unwrap().arch_revision;
        let bads = [
            json!({ "latitude": 91.0 }),
            json!({ "longitude": 181.0 }),
            json!({ "latitude": "x" }),
            json!({ "elevation": f64::NAN }),
            json!({ "bogus": 1 }),
            json!({ "reference": 5 }),
            json!({ "reference": { "point": [0, 0], "easting": 1.0 } }),
            json!({ "northArrowAt": "nope" }),
            json!({ "clear": 1 }),
            json!({ "clear": true, "latitude": 1.0 }),
            json!({ "latitude": 20.0, "trueNorth": "n" }),
        ];
        for p in &bads {
            assert!(s.execute("site", p).is_err(), "should refuse {p}");
        }
        assert_eq!(s.doc().unwrap().arch.site, before);
        assert_eq!(s.doc().unwrap().arch_revision, rev);
    }

    #[test]
    fn site_reports_the_north_arrow() {
        let mut s = Session::new();
        let r = s.execute("site", &json!({ "latitude": 51.05, "trueNorth": 30.0 })).unwrap();
        let (x, y) = arrow_dir(&r);
        assert!((x + 0.5).abs() < 1e-6 && (y - 0.866_025).abs() < 1e-3, "{x},{y}");
        assert!(r["site"]["northArrow"]["at"].is_array());
    }

    #[test]
    fn site_tool_takes_latitude_and_longitude_in_one_answer() {
        let mut s = Session::new();
        s.start("site").unwrap();
        assert_eq!(
            s.current_prompt().unwrap().keywords,
            vec!["Latitude".to_string(), "Longitude".to_string(), "North".to_string(), "TimeZone".to_string()]
        );
        s.input(Input::Text("51.05,-114.07".into())).unwrap();
        assert_eq!(s.doc().unwrap().arch.site, None);
        s.input(Input::Enter).unwrap();
        let site = s.doc().unwrap().arch.site.as_ref().unwrap();
        assert!((site.latitude - 51.05).abs() < 1e-9);
        assert!((site.longitude + 114.07).abs() < 1e-9);
    }

    #[test]
    fn site_tool_keywords_set_one_value_each() {
        let mut s = Session::new();
        s.start("site").unwrap();
        s.input(Input::Keyword("Latitude".into())).unwrap();
        s.input(Input::Text("12.5".into())).unwrap();
        s.input(Input::Keyword("Longitude".into())).unwrap();
        s.input(Input::Text("-45.6".into())).unwrap();
        s.input(Input::Keyword("North".into())).unwrap();
        s.input(Input::Text("30.0".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let site = s.doc().unwrap().arch.site.as_ref().unwrap();
        assert!((site.latitude - 12.5).abs() < 1e-9);
        assert!((site.longitude + 45.6).abs() < 1e-9);
        assert!((site.true_north - 30.0).abs() < 1e-9);
    }

    #[test]
    fn site_tool_enter_keeps_the_current_values() {
        let mut s = Session::new();
        s.execute("site", &json!({"latitude": 10.0, "longitude": -20.0, "trueNorth": 45.0})).unwrap();
        s.start("site").unwrap();
        s.input(Input::Enter).unwrap();
        let site = s.doc().unwrap().arch.site.as_ref().unwrap();
        assert!((site.latitude - 10.0).abs() < 1e-9);
        assert!((site.longitude + 20.0).abs() < 1e-9);
        assert!((site.true_north - 45.0).abs() < 1e-9);
    }

    #[test]
    fn site_clear_without_site_is_ok() {
        let mut s = Session::new();
        let r = s.execute("site", &json!({ "clear": true })).unwrap();
        assert_eq!(r["site"], Value::Null);
        assert!(s.doc().unwrap().arch.site.is_none());
    }

    #[test]
    fn site_refuses_non_finite_latitude() {
        let mut s = Session::new();
        let r = s.execute("site", &json!({ "latitude": f64::INFINITY }));
        assert!(r.is_err(), "infinite latitude should be refused");
        let r = s.execute("site", &json!({ "latitude": f64::NAN }));
        assert!(r.is_err(), "NaN latitude should be refused");
        assert!(s.doc().unwrap().arch.site.is_none());
    }

    #[test]
    fn site_reference_round_trip() {
        let mut s = Session::new();
        let r = s
            .execute("site", &json!({ "reference": { "point": [10, 20], "easting": 500000.0, "northing": 5655000.0, "crs": "EPSG:32611" } }))
            .unwrap();
        assert_eq!(r["site"]["reference"]["point"], json!([10.0, 20.0]));
        assert_eq!(r["site"]["reference"]["easting"], json!(500000.0));
        assert_eq!(r["site"]["reference"]["northing"], json!(5655000.0));
        assert_eq!(r["site"]["reference"]["crs"], json!("EPSG:32611"));
    }

    #[test]
    fn site_north_arrow_at_custom_location() {
        let mut s = Session::new();
        let r = s.execute("site", &json!({ "latitude": 51.05, "northArrowAt": [5, 6] })).unwrap();
        assert_eq!(r["site"]["northArrow"]["at"], json!([5.0, 6.0]));
    }

    #[test]
    fn site_tool_extra_comma_pair_is_refused() {
        let mut s = Session::new();
        s.start("site").unwrap();
        // A pair with a third value is not `latitude,longitude`: the tool re-prompts and
        // writes nothing, then a valid pair completes it.
        s.input(Input::Text("51.05,-114.07,99".into())).unwrap();
        assert!(s.doc().unwrap().arch.site.is_none(), "a bad pair must not be written");
        assert!(s.current_prompt().is_some(), "the tool must stay at the prompt, not end");
        s.input(Input::Text("51.05,-114.07".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let site = s.doc().unwrap().arch.site.as_ref().unwrap();
        assert!((site.latitude - 51.05).abs() < 1e-9);
        assert!((site.longitude + 114.07).abs() < 1e-9);
    }

    #[test]
    fn site_tool_nan_pair_is_refused() {
        let mut s = Session::new();
        s.start("site").unwrap();
        // `NaN` fails the finite check in `parse_number`, so the pair is refused.
        s.input(Input::Text("NaN,-114.07".into())).unwrap();
        assert!(s.doc().unwrap().arch.site.is_none(), "a NaN pair must not be written");
        assert!(s.current_prompt().is_some(), "the tool must stay at the prompt, not end");
        s.input(Input::Text("51.05,-114.07".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let site = s.doc().unwrap().arch.site.as_ref().unwrap();
        assert!((site.latitude - 51.05).abs() < 1e-9);
        assert!((site.longitude + 114.07).abs() < 1e-9);
    }

    #[test]
    fn site_tool_empty_text_cancels_pending_ask() {
        let mut s = Session::new();
        s.start("site").unwrap();
        s.input(Input::Keyword("Latitude".into())).unwrap();
        // Empty text while a field is pending cancels back to the start prompt.
        s.input(Input::Text("".into())).unwrap();
        // Entering now applies the current (zero) defaults and finishes.
        s.input(Input::Enter).unwrap();
        let site = s.doc().unwrap().arch.site.as_ref().unwrap();
        assert_eq!(site.latitude, 0.0);
        assert_eq!(site.longitude, 0.0);
        assert_eq!(site.true_north, 0.0);
    }

    #[test]
    fn site_tool_out_of_range_latitude_is_refused_and_recoverable() {
        let mut s = Session::new();
        s.start("site").unwrap();
        s.input(Input::Keyword("Latitude".into())).unwrap();
        // A finite but out-of-range number is stored and only rejected at finish:
        // the tool re-prompts and writes nothing.
        s.input(Input::Text("95.0".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.doc().unwrap().arch.site.is_none(), "latitude 95 must not be written");
        assert!(s.current_prompt().is_some(), "the tool must stay at the prompt, not end");
        // The tool stays at the prompt: a valid re-entry completes it (not a dead end).
        s.input(Input::Keyword("Latitude".into())).unwrap();
        s.input(Input::Text("-40.0".into())).unwrap();
        s.input(Input::Keyword("Longitude".into())).unwrap();
        s.input(Input::Text("150.0".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let site = s.doc().unwrap().arch.site.as_ref().unwrap();
        assert!((site.latitude - (-40.0)).abs() < 1e-9);
        assert!((site.longitude - 150.0).abs() < 1e-9);
    }

    #[test]
    fn site_tool_huge_pair_value_is_refused_and_recoverable() {
        let mut s = Session::new();
        s.start("site").unwrap();
        // 1e300 is a finite f64, so it is stored then rejected by range validation:
        // the tool re-prompts and writes nothing.
        s.input(Input::Keyword("Latitude".into())).unwrap();
        s.input(Input::Text("1e300".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.doc().unwrap().arch.site.is_none(), "a huge latitude must not be written");
        assert!(s.current_prompt().is_some(), "the tool must stay at the prompt, not end");
        // A finite, in-range value recovers the tool.
        s.input(Input::Keyword("Latitude".into())).unwrap();
        s.input(Input::Text("51.05".into())).unwrap();
        s.input(Input::Keyword("Longitude".into())).unwrap();
        s.input(Input::Text("-114.07".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let site = s.doc().unwrap().arch.site.as_ref().unwrap();
        assert!((site.latitude - 51.05).abs() < 1e-9);
        assert!((site.longitude + 114.07).abs() < 1e-9);
    }

    #[test]
    fn site_tool_cancel_leaves_nothing_behind() {
        let mut s = Session::new();
        s.execute("site", &json!({ "latitude": 51.05, "longitude": -114.07 })).unwrap();
        s.start("site").unwrap();
        // Escape ends the tool without writing (the tool has not yet finished).
        s.input(Input::Cancel).unwrap();
        assert!(s.current_prompt().is_none(), "cancel must end the tool");
        // The pre-existing site is untouched: cancel writes nothing.
        let site = s.doc().unwrap().arch.site.as_ref().unwrap();
        assert!((site.latitude - 51.05).abs() < 1e-9);
        assert!((site.longitude + 114.07).abs() < 1e-9);
        assert_eq!(
            s.doc().unwrap().arch.site.clone(),
            Some(SiteLocation { latitude: 51.05, longitude: -114.07, elevation: 0.0, true_north: 0.0, reference: None, north_arrow_at: None })
        );
    }

    #[test]
    fn site_tool_non_finite_field_value_is_refused_and_recoverable() {
        let mut s = Session::new();
        s.start("site").unwrap();
        // A non-finite answer in a single field (NaN, then Infinity) is refused each time
        // and drops back to the prompt without writing; the tool stays recoverable.
        s.input(Input::Keyword("Latitude".into())).unwrap();
        s.input(Input::Text("NaN".into())).unwrap();
        assert!(s.doc().unwrap().arch.site.is_none(), "NaN must not be written");
        assert!(s.current_prompt().is_some(), "the tool must stay at the prompt");
        s.input(Input::Keyword("Longitude".into())).unwrap();
        s.input(Input::Text("Infinity".into())).unwrap();
        assert!(s.doc().unwrap().arch.site.is_none(), "Infinity must not be written");
        // A finite value completes the tool.
        s.input(Input::Keyword("Latitude".into())).unwrap();
        s.input(Input::Text("51.05".into())).unwrap();
        s.input(Input::Keyword("Longitude".into())).unwrap();
        s.input(Input::Text("-114.07".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let site = s.doc().unwrap().arch.site.as_ref().unwrap();
        assert!((site.latitude - 51.05).abs() < 1e-9);
        assert!((site.longitude + 114.07).abs() < 1e-9);
    }

    #[test]
    fn site_tool_unknown_keyword_is_refused_and_recoverable() {
        let mut s = Session::new();
        s.start("site").unwrap();
        // A keyword the tool does not offer is refused and re-prompted, nothing written.
        s.input(Input::Keyword("Bogus".into())).unwrap();
        assert!(s.doc().unwrap().arch.site.is_none(), "an unknown keyword must not be written");
        assert!(s.current_prompt().is_some(), "the tool must stay at the prompt");
        // The tool is still usable: a valid pair finishes it.
        s.input(Input::Text("51.05,-114.07".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let site = s.doc().unwrap().arch.site.as_ref().unwrap();
        assert!((site.latitude - 51.05).abs() < 1e-9);
        assert!((site.longitude + 114.07).abs() < 1e-9);
    }

    #[test]
    fn site_tool_free_text_is_refused_and_recoverable() {
        let mut s = Session::new();
        s.start("site").unwrap();
        // Free text at the start prompt is neither a keyword nor a pair: refused, no write.
        s.input(Input::Text("hello".into())).unwrap();
        assert!(s.doc().unwrap().arch.site.is_none(), "free text must not be written");
        assert!(s.current_prompt().is_some(), "the tool must stay at the prompt");
        // The tool is still usable: a valid pair finishes it.
        s.input(Input::Text("51.05,-114.07".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let site = s.doc().unwrap().arch.site.as_ref().unwrap();
        assert!((site.latitude - 51.05).abs() < 1e-9);
        assert!((site.longitude + 114.07).abs() < 1e-9);
    }
}
