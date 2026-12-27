//! `sun` command: solar position for a latitude, date and time.

use chrono::Local;
use serde_json::{Value, json};

use crate::{
    EngineError, Session,
    cmd::{CommandSpec, bad, f64_req},
    prompt::{Accept, Input, Interactive, Prompt, Step},
};

/// `sun` command spec.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new("sun", "Sun", run_sun).menu(&["Architecture", "Render", "Sun"]).interactive(|_| Ok(Box::new(SunM::default()))).noundo()]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SunAsk {
    Date,
    Time,
    Name,
}

/// Interactive `sun` machine. The prompt shows the current date and time and offers the
/// command-line keywords that update the active values immediately; Enter ends the tool.
pub struct SunM {
    date: Option<String>,
    time: Option<String>,
    asking: Option<SunAsk>,
}

impl Default for SunM {
    fn default() -> Self {
        Self { date: None, time: None, asking: None }
    }
}

fn current_date() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

fn current_time() -> String {
    Local::now().format("%H:%M").to_string()
}

fn refusal_message(e: &EngineError) -> String {
    match e {
        EngineError::Other(m) => m.clone(),
        EngineError::BadParams { msg, .. } => msg.clone(),
        other => format!("{other:?}"),
    }
}

impl SunM {
    fn current_date_time(&self) -> (String, String) {
        (self.date.clone().unwrap_or_else(current_date), self.time.clone().unwrap_or_else(current_time))
    }

    /// Apply the sun date/time at `s`; return true on success. On refusal the values are
    /// not stored, `self.asking` is left as the caller last set it, and the caller decides
    /// whether to re-prompt the sub-prompt or stay at the main prompt.
    fn apply(&mut self, s: &mut Session, date: String, time: String) -> bool {
        let params = match s.doc().ok().and_then(|d| d.arch.site.as_ref().map(|site| site.latitude)) {
            Some(lat) => json!({ "latitude": lat, "date": date, "time": time }),
            None => json!({ "date": date, "time": time }),
        };
        match s.execute("sun", &params) {
            Ok(_) => {
                self.date = Some(date);
                self.time = Some(time);
                self.asking = None;
                true
            }
            Err(e) => {
                s.echo(refusal_message(&e));
                false
            }
        }
    }

    /// Save the current sun as a named sun angle; return true on success. On refusal the
    /// values are not changed and `self.asking` is left as the caller last set it.
    fn save_named(&mut self, s: &mut Session, name: &str) -> bool {
        let (date, time) = self.current_date_time();
        let name = name.trim();
        if name.is_empty() {
            s.echo("A name is required for the saved sun angle.");
            return false;
        }
        let params = json!({ "name": name, "date": date, "time": time });
        match s.execute("sunangle", &params) {
            Ok(_) => {
                self.asking = None;
                true
            }
            Err(e) => {
                s.echo(refusal_message(&e));
                false
            }
        }
    }
}

impl Interactive for SunM {
    fn name(&self) -> &'static str {
        "sun"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let (date, time) = self.current_date_time();
        match self.asking {
            Some(SunAsk::Date) => Prompt::new(format!("Specify date <{date}>:"), Accept::TEXT).default(date),
            Some(SunAsk::Time) => Prompt::new(format!("Specify time <{time}>:"), Accept::TEXT).default(time),
            Some(SunAsk::Name) => Prompt::new("Enter sun angle name:", Accept::TEXT),
            None => Prompt::new(format!("Current sun: {date} {time}."), Accept::TEXT).kw(&[
                "Date",
                "Time",
                "Now",
                "SummerSolstice",
                "WinterSolstice",
                "Noon",
                "Save",
            ]),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step, EngineError> {
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Enter => Ok(Step::Done),
            Input::Keyword(k) | Input::Text(k) => {
                let word = k.trim();
                if let Some(ask) = self.asking.take() {
                    match ask {
                        SunAsk::Date => {
                            if word.is_empty() {
                                // Empty reply: keep the sub-prompt in place and re-ask, so the
                                // caller does not drop back to the main prompt.
                                self.asking = Some(SunAsk::Date);
                                return Ok(Step::Continue);
                            }
                            let (_, time) = self.current_date_time();
                            if !self.apply(s, word.to_string(), time) {
                                // Refused: keep the Date sub-prompt so the user can retry.
                                self.asking = Some(SunAsk::Date);
                            }
                            return Ok(Step::Continue);
                        }
                        SunAsk::Time => {
                            if word.is_empty() {
                                self.asking = Some(SunAsk::Time);
                                return Ok(Step::Continue);
                            }
                            let (date, _) = self.current_date_time();
                            if !self.apply(s, date, word.to_string()) {
                                // Refused: keep the Time sub-prompt so the user can retry.
                                self.asking = Some(SunAsk::Time);
                            }
                            return Ok(Step::Continue);
                        }
                        SunAsk::Name => {
                            if !self.save_named(s, word) {
                                // Refused: keep the Name sub-prompt so the user can retry.
                                self.asking = Some(SunAsk::Name);
                            }
                            return Ok(Step::Continue);
                        }
                    }
                }
                let lower = word.to_ascii_lowercase();
                match lower.as_str() {
                    "date" => {
                        self.asking = Some(SunAsk::Date);
                        Ok(Step::Continue)
                    }
                    "time" => {
                        self.asking = Some(SunAsk::Time);
                        Ok(Step::Continue)
                    }
                    "now" => {
                        let date = current_date();
                        let time = current_time();
                        let _ = self.apply(s, date, time);
                        Ok(Step::Continue)
                    }
                    "summersolstice" => {
                        let date = format!("{}-06-21", Local::now().format("%Y"));
                        let _ = self.apply(s, date, "solar-noon".to_string());
                        Ok(Step::Continue)
                    }
                    "wintersolstice" => {
                        let date = format!("{}-12-21", Local::now().format("%Y"));
                        let _ = self.apply(s, date, "solar-noon".to_string());
                        Ok(Step::Continue)
                    }
                    "noon" => {
                        let (date, _) = self.current_date_time();
                        let _ = self.apply(s, date, "solar-noon".to_string());
                        Ok(Step::Continue)
                    }
                    "save" => {
                        self.asking = Some(SunAsk::Name);
                        Ok(Step::Continue)
                    }
                    _ => {
                        if word.is_empty() {
                            Ok(Step::Continue)
                        } else {
                            self.asking = None;
                            Ok(Step::Continue)
                        }
                    }
                }
            }
            _ => Ok(Step::Continue),
        }
    }
}

/// Report the sun's elevation, azimuth and direction vector.
///
/// `latitude` is a finite number in [-90, 90]; `date` is `YYYY-MM-DD`; `time` is `solar-noon` or
/// `HH:MM`. Anything missing or invalid is refused, never clamped. The document is not touched.
/// Returns `{"ok":true,"elevation":deg,"azimuth":deg,"dir":[x,y,z],"latitude":..,"date":..,"time":..}`.
fn run_sun(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let site = s.doc()?.arch.site.clone();
    let lat = match (params.get("latitude"), &site) {
        (None | Some(Value::Null), Some(site)) => site.latitude,
        (None | Some(Value::Null), None) => return Err(bad("sun", "`latitude` is required when the drawing has no site location")),
        _ => f64_req("sun", params, "latitude")?,
    };
    if lat.abs() > 90.0 {
        return Err(bad("sun", "`latitude` must be within -90..90"));
    }
    let date = params.get("date").and_then(Value::as_str).ok_or_else(|| bad("sun", "`date` (string) is required"))?;
    let time = params.get("time").and_then(Value::as_str).ok_or_else(|| bad("sun", "`time` (solar-noon or HH:MM) is required"))?;
    let sun = cadcraft_arch::sun::sun_position(lat, date, time).ok_or_else(|| bad("sun", "invalid `date` or `time`"))?;
    let dir = cadcraft_arch::site::true_to_drawing(site.as_ref(), cadcraft_arch::sun::sun_dir(&sun));
    let true_north = site.as_ref().map_or(0.0, |x| x.true_north);
    Ok(json!({
        "trueNorth": true_north,
        "ok": true,
        "elevation": sun.elevation_deg,
        "azimuth": sun.azimuth_deg,
        "dir": dir,
        "latitude": lat,
        "date": date,
        "time": time,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompt::Input;

    #[test]
    fn sun_tool_keywords_set_date_and_time() {
        let mut s = Session::new();
        s.start("sun").unwrap();
        let p = s.current_prompt().unwrap();
        assert!(p.keywords.iter().any(|k| k == "Date"));
        assert!(p.keywords.iter().any(|k| k == "Time"));
        assert!(p.keywords.iter().any(|k| k == "Now"));

        s.input(Input::Keyword("Date".into())).unwrap();
        assert!(s.current_prompt().unwrap().message.contains("Specify date"));
        s.input(Input::Text("2026-06-21".into())).unwrap();
        assert!(s.current_prompt().is_some());

        s.input(Input::Keyword("Time".into())).unwrap();
        s.input(Input::Text("solar-noon".into())).unwrap();
        assert!(s.current_prompt().is_some());
    }

    #[test]
    fn sun_tool_solstice_and_noon_shortcuts() {
        let mut s = Session::new();
        s.start("sun").unwrap();
        s.input(Input::Keyword("SummerSolstice".into())).unwrap();
        assert!(s.current_prompt().is_some());
        s.input(Input::Keyword("WinterSolstice".into())).unwrap();
        assert!(s.current_prompt().is_some());
        s.input(Input::Keyword("Noon".into())).unwrap();
        assert!(s.current_prompt().is_some());
    }

    #[test]
    fn sun_tool_save_stores_a_named_sun_angle() {
        let mut s = Session::new();
        let mut d = s.doc_mut().unwrap();
        d.arch.site = Some(cadcraft_doc::arch::site::SiteLocation { latitude: 51.05, ..cadcraft_doc::arch::site::SiteLocation::default() });
        d.touch_arch();
        s.start("sun").unwrap();
        s.input(Input::Keyword("Save".into())).unwrap();
        s.input(Input::Text("Test Sun".into())).unwrap();
        let list = s.execute("sunangle.list", &json!({})).unwrap();
        let names: Vec<String> = list["sunAngles"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap().to_string()).collect();
        assert!(names.iter().any(|n| n == "Test Sun"));
    }

    #[test]
    fn sun_tool_enter_ends_and_keeps_the_values() {
        let mut s = Session::new();
        s.start("sun").unwrap();
        s.input(Input::Keyword("Date".into())).unwrap();
        s.input(Input::Text("2026-06-21".into())).unwrap();
        s.input(Input::Keyword("Time".into())).unwrap();
        s.input(Input::Text("solar-noon".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
        assert!(s.current_prompt().is_none());
    }

    #[test]
    fn sun_command_reports_solar_noon_at_lat_51_05() {
        let mut s = Session::new();
        let r = s.execute("sun", &json!({ "latitude": 51.05, "date": "2024-06-21", "time": "solar-noon" })).unwrap();
        assert_eq!(r["ok"], json!(true));
        let el = r["elevation"].as_f64().unwrap();
        assert!((el - (90.0 - 51.05 + 23.44)).abs() < 1.0, "elevation {el}");
        let az = r["azimuth"].as_f64().unwrap();
        assert!((az - 180.0).abs() < 2.0, "azimuth {az}");
        let d: Vec<f64> = r["dir"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert_eq!(d.len(), 3);
        assert!(d[1] < 0.0 && d[2] > 0.0);
        assert_eq!(r["time"], json!("solar-noon"));
    }

    #[test]
    fn sun_command_refuses_bad_date_time_and_latitude() {
        let mut s = Session::new();
        let bads = [
            json!({ "date": "2024-06-21", "time": "12:00" }),
            json!({ "latitude": "x", "date": "2024-06-21", "time": "12:00" }),
            json!({ "latitude": 91.0, "date": "2024-06-21", "time": "12:00" }),
            json!({ "latitude": -90.5, "date": "2024-06-21", "time": "12:00" }),
            json!({ "latitude": 10.0, "time": "12:00" }),
            json!({ "latitude": 10.0, "date": 5, "time": "12:00" }),
            json!({ "latitude": 10.0, "date": "2024-13-45", "time": "12:00" }),
            json!({ "latitude": 10.0, "date": "nope", "time": "12:00" }),
            json!({ "latitude": 10.0, "date": "2024-06-21" }),
            json!({ "latitude": 10.0, "date": "2024-06-21", "time": "25:99" }),
            json!({ "latitude": 10.0, "date": "2024-06-21", "time": "noonish" }),
        ];
        for p in &bads {
            assert!(s.execute("sun", p).is_err(), "should refuse {p}");
        }
    }

    #[test]
    fn sun_uses_the_site_latitude_and_true_north() {
        let mut s = Session::new();
        s.execute("site", &json!({ "latitude": 51.05, "trueNorth": 30.0 })).unwrap();
        let r = s.execute("sun", &json!({ "date": "2026-06-21", "time": "solar-noon" })).unwrap();
        assert_eq!(r["trueNorth"], json!(30.0));
        let d: Vec<f64> = r["dir"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let n = (d[0] * d[0] + d[1] * d[1]).sqrt();
        let (sx, sy) = (-d[0] / n, -d[1] / n);
        assert!((sx + 0.5).abs() < 1e-3 && (sy - 0.866).abs() < 1e-3, "shadow {sx},{sy}");
        // An explicit lat still wins.
        let r = s.execute("sun", &json!({ "latitude": 0.0, "date": "2026-06-21", "time": "solar-noon" })).unwrap();
        assert_eq!(r["latitude"], json!(0.0));
    }

    #[test]
    fn sun_without_site_or_lat_is_refused() {
        let mut s = Session::new();
        assert!(s.execute("sun", &json!({ "date": "2026-06-21", "time": "solar-noon" })).is_err());
        let r = s.execute("sun", &json!({ "latitude": 10.0, "date": "2026-06-21", "time": "solar-noon" })).unwrap();
        assert_eq!(r["trueNorth"], json!(0.0));
    }

    #[test]
    fn sun_command_does_not_touch_the_document() {
        let mut s = Session::new();
        let before = s.doc().unwrap().arch_revision;
        let n = s.doc().unwrap().arch.walls.len();
        s.execute("sun", &json!({ "latitude": 0.0, "date": "2024-03-20", "time": "09:30" })).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch_revision, before);
        assert_eq!(doc.arch.walls.len(), n);
    }

    #[test]
    fn sun_command_accepts_boundary_latitudes() {
        let mut s = Session::new();
        let r = s.execute("sun", &json!({ "latitude": 90.0, "date": "2024-06-21", "time": "solar-noon" })).unwrap();
        assert_eq!(r["ok"], json!(true), "lat=90 should be accepted");
        let r = s.execute("sun", &json!({ "latitude": -90.0, "date": "2024-06-21", "time": "solar-noon" })).unwrap();
        assert_eq!(r["ok"], json!(true), "lat=-90 should be accepted");
    }

    #[test]
    fn sun_command_refuses_nan_latitude() {
        let mut s = Session::new();
        let r = s.execute("sun", &json!({ "latitude": f64::NAN, "date": "2024-06-21", "time": "12:00" }));
        assert!(r.is_err(), "NaN latitude should be refused");
    }

    #[test]
    fn sun_command_winter_solstice_elevation() {
        let mut s = Session::new();
        let r = s.execute("sun", &json!({ "latitude": 51.05, "date": "2024-12-21", "time": "solar-noon" })).unwrap();
        assert_eq!(r["ok"], json!(true));
        let el = r["elevation"].as_f64().unwrap();
        // Winter solstice: elevation = 90 - lat - 23.44 = 15.51
        assert!((el - 15.5).abs() < 1.0, "winter solstice elevation {el}");
    }

    #[test]
    fn sun_command_dir_is_unit_vector() {
        let mut s = Session::new();
        let r = s.execute("sun", &json!({ "latitude": 51.05, "date": "2024-06-21", "time": "solar-noon" })).unwrap();
        let d: Vec<f64> = r["dir"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-6, "dir should be unit vector, got len {len}");
    }

    #[test]
    fn sun_command_leap_year_date() {
        let mut s = Session::new();
        let r = s.execute("sun", &json!({ "latitude": 0.0, "date": "2024-02-29", "time": "solar-noon" }));
        assert!(r.is_ok(), "2024-02-29 is a valid leap year date");
        let r = s.execute("sun", &json!({ "latitude": 0.0, "date": "2023-02-29", "time": "solar-noon" }));
        assert!(r.is_err(), "2023-02-29 is not a valid date");
    }

    #[test]
    fn sun_command_echoes_input() {
        let mut s = Session::new();
        let r = s.execute("sun", &json!({ "latitude": 45.5, "date": "2024-07-15", "time": "14:30" })).unwrap();
        assert_eq!(r["latitude"], json!(45.5));
        assert_eq!(r["date"], json!("2024-07-15"));
        assert_eq!(r["time"], json!("14:30"));
    }

    #[test]
    fn sun_with_site_true_north_zero_no_rotation() {
        let mut s = Session::new();
        s.execute("site", &json!({ "latitude": 51.05, "trueNorth": 0.0 })).unwrap();
        let r = s.execute("sun", &json!({ "date": "2026-06-21", "time": "solar-noon" })).unwrap();
        let d: Vec<f64> = r["dir"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert!(d[1] < 0.0 && d[2] > 0.0, "direction should be south at solar noon with trueNorth=0");
        assert_eq!(r["trueNorth"], json!(0.0));
    }

    #[test]
    fn sun_with_site_true_north_180_flips_direction() {
        let mut s = Session::new();
        s.execute("site", &json!({ "latitude": 51.05, "trueNorth": 180.0 })).unwrap();
        let r = s.execute("sun", &json!({ "date": "2026-06-21", "time": "solar-noon" })).unwrap();
        let d: Vec<f64> = r["dir"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert!(d[1] > 0.0 && d[2] > 0.0, "direction should be north at solar noon with trueNorth=180");
    }

    #[test]
    fn sun_with_site_no_true_north_defaults_to_zero() {
        let mut s = Session::new();
        s.execute("site", &json!({ "latitude": 51.05 })).unwrap();
        let r = s.execute("sun", &json!({ "date": "2026-06-21", "time": "solar-noon" })).unwrap();
        assert_eq!(r["trueNorth"], json!(0.0));
    }

    // Hostile/edge: an empty (or whitespace) reply to a sub-prompt must re-ask the same
    // sub-prompt instead of dropping back to the main "Current sun" prompt (contract:
    // "the tool stays at the prompt").
    #[test]
    fn sun_tool_empty_text_in_date_prompt_stays_at_date_prompt() {
        let mut s = Session::new();
        s.start("sun").unwrap();
        s.input(Input::Keyword("Date".into())).unwrap();
        assert!(s.current_prompt().unwrap().message.contains("Specify date"));
        s.input(Input::Text("".into())).unwrap();
        assert!(
            s.running.is_some() && s.current_prompt().unwrap().message.contains("Specify date"),
            "empty date reply must re-ask 'Specify date', got {:?}",
            s.current_prompt().map(|p| p.message.clone())
        );
    }

    #[test]
    fn sun_tool_empty_text_in_time_prompt_stays_at_time_prompt() {
        let mut s = Session::new();
        s.start("sun").unwrap();
        s.input(Input::Keyword("Time".into())).unwrap();
        assert!(s.current_prompt().unwrap().message.contains("Specify time"));
        s.input(Input::Text("   ".into())).unwrap();
        assert!(
            s.running.is_some() && s.current_prompt().unwrap().message.contains("Specify time"),
            "empty time reply must re-ask 'Specify time', got {:?}",
            s.current_prompt().map(|p| p.message.clone())
        );
    }

    // Hostile/edge: a blank or whitespace-only saved sun angle name is refused; no angle is
    // stored and the tool stays alive at the prompt, ending cleanly on Enter.
    #[test]
    fn sun_tool_save_with_blank_name_is_refused_and_no_angle() {
        let mut s = Session::new();
        s.start("sun").unwrap();
        s.input(Input::Keyword("Save".into())).unwrap();
        assert!(s.current_prompt().unwrap().message.contains("sun angle name"));
        s.input(Input::Text("   ".into())).unwrap();
        assert!(s.running.is_some(), "blank name must not end the tool");
        let v: Value = s.execute("sunangle.list", &json!({})).unwrap();
        let names: Vec<String> = v["sunAngles"]
            .as_array()
            .expect("sunAngles should be an array")
            .iter()
            .map(|x| x["name"].as_str().map(str::to_owned).unwrap_or_default())
            .collect();
        assert!(names.is_empty(), "blank name must not store a sun angle: {names:?}");
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
    }

    // Hostile: an unknown keyword is ignored (not treated as text, not ending the tool) and
    // leaves the main prompt with its declared keywords intact.
    #[test]
    fn sun_tool_unknown_keyword_stays_at_main_prompt() {
        let mut s = Session::new();
        s.start("sun").unwrap();
        s.input(Input::Keyword("NotARealOption".into())).unwrap();
        let p = s.current_prompt().unwrap();
        assert!(p.message.contains("Current sun"), "unknown keyword lost the main prompt: {}", p.message);
        assert!(p.keywords.iter().any(|k| k == "Save"), "main prompt still offers Save");
    }

    // Degenerate: no site on the drawing. `Now` has no latitude to pass, so `sun` refuses;
    // the tool echoes, stays at the prompt, stores nothing, and ends on Enter.
    #[test]
    fn sun_tool_now_without_site_stays_at_prompt() {
        let mut s = Session::new();
        s.start("sun").unwrap();
        s.input(Input::Keyword("Now".into())).unwrap();
        assert!(s.running.is_some(), "Now without a site must keep the tool running");
        assert!(s.current_prompt().is_some(), "tool must re-prompt after the refusal");
        let v: Value = s.execute("sunangle.list", &json!({})).unwrap();
        assert!(v["sunAngles"].as_array().map_or(true, |a| a.is_empty()), "Now without a site must not store a sun angle");
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
    }

    /// A keyword typed while the Time sub-prompt is active is consumed as *text* for that
    /// sub-prompt, not as a switch to another sub-prompt. Pressing `Date` in the Time
    /// sub-prompt must treat "Date" as the time value (which the `sun` command refuses
    /// as invalid), echo the refusal, and leave the tool running at the Time sub-prompt.
    #[test]
    fn sun_tool_time_subprompt_treats_keyword_as_text() {
        let mut s = Session::new();
        let mut d = s.doc_mut().unwrap();
        d.arch.site = Some(cadcraft_doc::arch::site::SiteLocation { latitude: 51.05, ..cadcraft_doc::arch::site::SiteLocation::default() });
        d.touch_arch();
        s.start("sun").unwrap();
        s.input(Input::Keyword("Time".into())).unwrap();
        assert!(s.current_prompt().unwrap().message.contains("Specify time"));
        s.input(Input::Keyword("Date".into())).unwrap();
        assert!(
            s.running.is_some() && s.current_prompt().unwrap().message.contains("Specify time"),
            "Date keyword in the Time sub-prompt must re-ask Time after the refusal, got {:?}",
            s.current_prompt().map(|p| p.message.clone())
        );
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
    }

    /// After a successful date and time entry through the sub-prompts, the main prompt
    /// reports the updated values (round trip: stored state feeds the prompt text).
    #[test]
    fn sun_tool_date_time_roundtrip_shows_updated_prompt() {
        let mut s = Session::new();
        let mut d = s.doc_mut().unwrap();
        d.arch.site = Some(cadcraft_doc::arch::site::SiteLocation { latitude: 51.05, ..cadcraft_doc::arch::site::SiteLocation::default() });
        d.touch_arch();
        s.start("sun").unwrap();
        s.input(Input::Keyword("Date".into())).unwrap();
        s.input(Input::Text("2024-01-15".into())).unwrap();
        s.input(Input::Keyword("Time".into())).unwrap();
        s.input(Input::Text("08:30".into())).unwrap();
        let p = s.current_prompt().unwrap();
        assert!(p.message.contains("2024-01-15"), "prompt should show the new date");
        assert!(p.message.contains("08:30"), "prompt should show the new time");
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
    }

    /// Free text entered in the main sun prompt is ignored (not treated as a keyword,
    /// not applied as a date/time), and the prompt keeps its declared keywords.
    #[test]
    fn sun_tool_main_prompt_text_ignored_and_keywords_intact() {
        let mut s = Session::new();
        s.start("sun").unwrap();
        s.input(Input::Text("some random text".into())).unwrap();
        let p = s.current_prompt().unwrap();
        assert!(p.message.contains("Current sun"), "free text must not change the prompt");
        assert!(p.keywords.iter().any(|k| k == "Save"), "Save keyword must remain");
        assert!(p.keywords.iter().any(|k| k == "Date"), "Date keyword must remain");
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
    }

    /// Enter with no inputs ends the tool and leaves no trace: no sun angles, no changed
    /// document revision, no prompt state.
    #[test]
    fn sun_tool_enter_immediately_ends_with_no_side_effects() {
        let mut s = Session::new();
        let before = s.doc().unwrap().arch_revision;
        s.start("sun").unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none(), "Enter must end the tool");
        assert!(s.current_prompt().is_none(), "prompt must be gone after Enter");
        assert_eq!(s.doc().unwrap().arch_revision, before, "document must be untouched");
        let v: Value = s.execute("sunangle.list", &json!({})).unwrap();
        assert!(v["sunAngles"].as_array().map_or(true, |a| a.is_empty()), "no angles should be created");
    }

    /// A keyword typed while a sub-prompt is active is consumed as *text* for that
    /// sub-prompt, not as a switch to another sub-prompt. Pressing `Time` in the Date
    /// sub-prompt must treat "Time" as the date value (which the `sun` command refuses
    /// as invalid), echo the refusal, and leave the tool running at the Date sub-prompt.
    #[test]
    fn sun_tool_keyword_in_subprompt_is_treated_as_text() {
        let mut s = Session::new();
        let mut d = s.doc_mut().unwrap();
        d.arch.site = Some(cadcraft_doc::arch::site::SiteLocation { latitude: 51.05, ..cadcraft_doc::arch::site::SiteLocation::default() });
        d.touch_arch();
        s.start("sun").unwrap();
        s.input(Input::Keyword("Date".into())).unwrap();
        assert!(s.current_prompt().unwrap().message.contains("Specify date"));
        s.input(Input::Keyword("Time".into())).unwrap();
        assert!(
            s.running.is_some() && s.current_prompt().unwrap().message.contains("Specify date"),
            "Time keyword in the Date sub-prompt must re-ask Date after the refusal, got {:?}",
            s.current_prompt().map(|p| p.message.clone())
        );
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
    }

    /// Saving a sun angle whose name already exists is refused by `sunangle`; the tool
    /// echoes the refusal, keeps running, and the list still holds exactly one copy.
    #[test]
    fn sun_tool_save_duplicate_name_leaves_one_angle() {
        let mut s = Session::new();
        let mut d = s.doc_mut().unwrap();
        d.arch.site = Some(cadcraft_doc::arch::site::SiteLocation { latitude: 51.05, ..cadcraft_doc::arch::site::SiteLocation::default() });
        d.touch_arch();
        s.start("sun").unwrap();
        s.input(Input::Keyword("Now".into())).unwrap();
        s.input(Input::Keyword("Save".into())).unwrap();
        s.input(Input::Text("Test".into())).unwrap();
        // Second save with the same name:
        s.input(Input::Keyword("Now".into())).unwrap();
        s.input(Input::Keyword("Save".into())).unwrap();
        s.input(Input::Text("Test".into())).unwrap();
        assert!(s.running.is_some(), "tool must still be running after the duplicate is refused");
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
        let v: Value = s.execute("sunangle.list", &json!({})).unwrap();
        let names: Vec<String> = v["sunAngles"]
            .as_array()
            .expect("sunAngles should be an array")
            .iter()
            .map(|x| x["name"].as_str().map(str::to_owned).unwrap_or_default())
            .collect();
        assert_eq!(names, vec!["Test".to_string()], "only one Test angle may exist: {:?}", names);
    }

    /// An invalid date entered through the Date sub-prompt is refused by the `sun`
    /// command; the tool echoes the refusal, keeps running with no stored state, and
    /// Enter ends it cleanly.
    #[test]
    fn sun_tool_invalid_date_via_subprompt_keeps_running() {
        let mut s = Session::new();
        let mut d = s.doc_mut().unwrap();
        d.arch.site = Some(cadcraft_doc::arch::site::SiteLocation { latitude: 51.05, ..cadcraft_doc::arch::site::SiteLocation::default() });
        d.touch_arch();
        s.start("sun").unwrap();
        s.input(Input::Keyword("Date".into())).unwrap();
        s.input(Input::Text("not-a-valid-date".into())).unwrap();
        assert!(s.running.is_some(), "tool must still be running after a refused invalid date");
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
        let v: Value = s.execute("sunangle.list", &json!({})).unwrap();
        assert!(v["sunAngles"].as_array().map_or(true, |a| a.is_empty()), "no angles may be created from a refused date");
    }
}
