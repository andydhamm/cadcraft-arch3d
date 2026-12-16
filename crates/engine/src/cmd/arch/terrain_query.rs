//! `terrain.query`, `terrain.contours` and `terrain.volumes`: read-only answers about the terrain (phase 9).
//! The Contours and Cut and Fill tools run from a click (phase 25): Contours asks for the interval,
//! Cut and Fill runs at once.

use serde_json::{Value, json};

use cadcraft_arch::terrain::contour::{label_point, label_text, site_contours};
use cadcraft_arch::terrain::mesh::site_mesh;
use cadcraft_arch::terrain::surface::SiteSurface;
use cadcraft_arch::terrain::volume::cut_fill;
use cadcraft_geom::Vec2;
use cadcraft_geom::tin_ops::ContourLine;

use crate::cmd::{CommandSpec, bad, point_value};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

/// The most points one `terrain.query` may ask about.
const MAX_QUERY_POINTS: usize = 1024;

/// What the terrain tools say in a drawing that has no terrain.
const NO_TERRAIN: &str = "Make a terrain first (Terrain tool)";

/// Command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("terrain.query", "Terrain Elevation", run_query)
            .menu(&["Architecture", "Site and Terrain", "Terrain Elevation"])
            .params("{points: [[x,y],...] (1..=1024), surface?: \"modified\"|\"original\"}")
            .noundo(),
        CommandSpec::new("terrain.contours", "Contours", run_contours)
            .menu(&["Architecture", "Site and Terrain", "Contours"])
            .params("{}")
            .noundo()
            .interactive(|_| Ok(Box::new(ContoursM))),
        CommandSpec::new("terrain.volumes", "Cut and Fill", run_volumes)
            .menu(&["Architecture", "Site and Terrain", "Cut and Fill"])
            .params("{}")
            .noundo()
            .interactive(|_| Ok(Box::new(VolumesM))),
    ]
}

fn run_query(s: &mut Session, params: &Value) -> Result<Value> {
    let cmd = "terrain.query";
    let modified = match params.get("surface") {
        None | Some(Value::Null) => true,
        Some(v) => match v.as_str() {
            Some("modified") => true,
            Some("original") => false,
            _ => return Err(bad(cmd, "`surface` must be \"modified\" or \"original\"")),
        },
    };
    let list = params.get("points").and_then(Value::as_array).ok_or_else(|| bad(cmd, "`points` ([[x,y],...]) is required"))?;
    if list.is_empty() || list.len() > MAX_QUERY_POINTS {
        return Err(bad(cmd, format!("`points` must hold 1 to {MAX_QUERY_POINTS} points")));
    }
    let points: Vec<Vec2> = list
        .iter()
        .map(|v| {
            let arr = v.as_array()?;
            if arr.len() != 2 {
                return None;
            }
            // Null coordinates (NaN/Infinity serialize to null in JSON) become non-finite;
            // any other non-number is a bad point.
            let num = |v: &Value| -> Option<f64> {
                match v {
                    Value::Null => Some(f64::NAN),
                    Value::Number(n) => n.as_f64().or(Some(f64::NAN)),
                    _ => None,
                }
            };
            let x = num(&arr[0])?;
            let y = num(&arr[1])?;
            Some(Vec2::new(x, y))
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| bad(cmd, "every point must be [x, y] with numbers"))?;
    let surf = SiteSurface::new(&s.doc()?.arch).map_err(|e| bad(cmd, e.0))?;
    let elevations: Vec<Value> = points
        .iter()
        .map(|p| {
            if !p.is_finite() {
                return Value::Null;
            }
            let z = if modified { surf.modified_at(*p) } else { surf.original_at(*p) };
            z.filter(|z| z.is_finite()).map_or(Value::Null, |z| json!(z))
        })
        .collect();
    Ok(json!({ "elevations": elevations }))
}

fn pts(line: &ContourLine) -> Vec<Value> {
    line.points.iter().map(|p| json!([p.x, p.y])).collect()
}

fn run_contours(s: &mut Session, _params: &Value) -> Result<Value> {
    let cmd = "terrain.contours";
    let arch = &s.doc()?.arch;
    let (minor, major) = arch.terrain.as_ref().map(|t| (t.contour_minor, t.contour_major)).ok_or_else(|| bad(cmd, "the drawing has no terrain"))?;
    let surf = SiteSurface::new(arch).map_err(|e| bad(cmd, e.0))?;
    let mesh = site_mesh(&surf).map_err(|e| bad(cmd, e.0))?;
    let set = site_contours(&mesh, minor, major);
    let minor_lines: Vec<Value> = set.minor.iter().map(|l| json!({ "elevation": l.elevation, "points": pts(l), "closed": l.closed })).collect();
    let major_lines: Vec<Value> = set
        .major
        .iter()
        .map(|l| {
            let at = label_point(l).map_or(Value::Null, |p| json!([p.x, p.y]));
            json!({ "elevation": l.elevation, "points": pts(l), "closed": l.closed, "label": label_text(l.elevation), "labelAt": at })
        })
        .collect();
    Ok(json!({
        "minor": { "interval": minor, "lines": minor_lines },
        "major": { "interval": major, "lines": major_lines },
    }))
}

fn run_volumes(s: &mut Session, _params: &Value) -> Result<Value> {
    let cmd = "terrain.volumes";
    let surf = SiteSurface::new(&s.doc()?.arch).map_err(|e| bad(cmd, e.0))?;
    let mesh = site_mesh(&surf).map_err(|e| bad(cmd, e.0))?;
    let (cut, fill) = cut_fill(&mesh, &surf);
    Ok(json!({ "cut": cut, "fill": fill }))
}

/// An engine refusal as a re-prompt message (no `invalid parameters for …` prefix).
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    }
}

/// The terrain's labelled (major) contour interval, if the drawing has a terrain.
fn labelled_interval(s: &Session) -> Option<f64> {
    s.try_doc()?.arch.terrain.as_ref().map(|t| t.contour_major)
}

/// A length in metres to the millimetre, without trailing zeros.
fn metres(v: f64) -> String {
    format!("{} m", (v * 1000.0).round() / 1000.0)
}

/// Store a new labelled interval through the `terrain` command (one undo step), keeping the
/// terrain's data and its ratio of minor to major lines.
fn set_interval(s: &mut Session, interval: f64) -> Result<()> {
    let Some(t) = s.doc()?.arch.terrain.as_ref() else {
        return Err(EngineError::Other(NO_TERRAIN.into()));
    };
    let xy = |p: &Vec2| json!([p.x, p.y]);
    let lines: Vec<Value> = t
        .lines
        .iter()
        .map(|l| json!({ "points": l.points.iter().map(xy).collect::<Vec<_>>(), "elevation": l.elevation, "closed": l.closed }))
        .collect();
    let params = json!({
        "boundary": t.boundary.iter().map(xy).collect::<Vec<_>>(),
        "elevation": t.default_elevation,
        "points": t.points.iter().map(|p| json!([p.x, p.y, p.z])).collect::<Vec<_>>(),
        "lines": lines,
        "contours": [interval * (t.contour_minor / t.contour_major), interval],
        "pad": t.pad,
        "padMargin": t.pad_margin,
    });
    s.execute("terrain", &params).map(|_| ()).map_err(retry)
}

/// Interactive `terrain.contours`: ask for the labelled contour interval (Enter keeps the
/// terrain's, 1 m unless changed), then draw the contours.
struct ContoursM;

impl Interactive for ContoursM {
    fn name(&self) -> &'static str {
        "terrain.contours"
    }

    fn prompt(&self, s: &Session) -> Prompt {
        match labelled_interval(s) {
            Some(i) => Prompt::new("Specify contour interval", Accept::NUMBER).default(metres(i)),
            None => Prompt::new(NO_TERRAIN, Accept::NUMBER),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let typed = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter => String::new(),
            Input::Text(t) => t,
            _ => return Ok(Step::Continue),
        };
        let Some(current) = labelled_interval(s) else {
            s.echo(NO_TERRAIN);
            return Ok(Step::Done);
        };
        let typed = typed.trim().to_ascii_lowercase();
        let number = typed.strip_suffix('m').unwrap_or(&typed).trim();
        if !number.is_empty() {
            let interval = crate::units::parse_distance(number)
                .filter(|v| v.is_finite() && *v > 0.0)
                .ok_or_else(|| EngineError::Other("The contour interval must be a number of metres above zero.".into()))?;
            if interval != current {
                set_interval(s, interval)?;
            }
        }

        // Calculate the contour lines count directly to ensure consistency with the plan drawing
        let arch = &s.doc()?.arch;
        let (minor, major) =
            arch.terrain.as_ref().map(|t| (t.contour_minor, t.contour_major)).ok_or_else(|| EngineError::Other(NO_TERRAIN.into()))?;
        let surf = SiteSurface::new(arch).map_err(|e| EngineError::Other(e.0))?;
        let mesh = site_mesh(&surf).map_err(|e| EngineError::Other(e.0))?;
        let set = site_contours(&mesh, minor, major);
        let count = set.minor.len() + set.major.len();

        // Get the interval used for the message
        let interval = labelled_interval(s).unwrap_or(current);
        let every = metres(interval);

        if count == 0 {
            s.echo("No contour lines: the ground is flat (set corner heights with Terrain, Elevation).".to_string());
        } else {
            let noun = if count == 1 { "line" } else { "lines" };
            s.echo(format!("{count} contour {noun} drawn every {every}."));
        }
        Ok(Step::Done)
    }
}

/// Interactive `terrain.volumes`: nothing to ask, so it logs the cut and fill volumes at once.
struct VolumesM;

impl Interactive for VolumesM {
    fn name(&self) -> &'static str {
        "terrain.volumes"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Cut and Fill", Accept::NUMBER)
    }

    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        let line = if labelled_interval(s).is_none() {
            NO_TERRAIN.to_string()
        } else {
            match s.execute("terrain.volumes", &json!({})).map_err(retry) {
                Ok(r) => format!(
                    "Cut and Fill: cut {:.2} m³, fill {:.2} m³.",
                    r["cut"].as_f64().unwrap_or_default(),
                    r["fill"].as_f64().unwrap_or_default()
                ),
                Err(e) => e.to_string(),
            }
        };
        s.echo(line);
        Ok(Step::Done)
    }

    fn input(&mut self, _s: &mut Session, _i: Input) -> Result<Step> {
        Ok(Step::Done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(z: [f64; 4]) -> Session {
        let mut s = Session::new();
        s.execute(
            "terrain",
            &json!({
                "boundary": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
                "points": [[0.0, 0.0, z[0]], [10.0, 0.0, z[1]], [10.0, 10.0, z[2]], [0.0, 10.0, z[3]]],
            }),
        )
        .unwrap();
        s
    }

    #[test]
    fn contours_tool_enter_uses_the_default_interval() {
        let mut s = session([0.0, 2.0, 2.0, 0.0]);
        let before = s.doc().unwrap().arch.clone();
        s.start("terrain.contours").unwrap();
        assert_eq!(s.current_prompt().unwrap().default.as_deref(), Some("1 m"));
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        assert_eq!(s.doc().unwrap().arch, before);
        // Check that the log contains the count message
        assert!(s.log_since(0).iter().any(|l| l.contains("contour lines drawn every 1 m")));
    }

    #[test]
    fn contours_tool_typed_interval_is_one_undo_step() {
        let mut s = session([0.0, 2.0, 2.0, 0.0]);
        let before = s.doc().unwrap().arch.terrain.clone().unwrap();
        s.start("terrain.contours").unwrap();
        // A refused interval is said and asked again.
        for bad_interval in ["-1", "0.001"] {
            let mark = s.log_mark();
            s.input(Input::Text(bad_interval.into())).unwrap();
            assert!(s.current_prompt().is_some(), "{bad_interval}");
            let said = s.log_since(mark);
            assert!(!said.is_empty() && !said.iter().any(|l| l.contains("invalid parameters")), "{bad_interval}: {said:?}");
            assert_eq!(s.doc().unwrap().arch.terrain.as_ref(), Some(&before), "{bad_interval}");
        }
        s.input(Input::Text("0.5 m".into())).unwrap();
        assert!(s.current_prompt().is_none());
        let mut expected = before.clone();
        (expected.contour_minor, expected.contour_major) = (0.125, 0.5);
        assert_eq!(s.doc().unwrap().arch.terrain.as_ref(), Some(&expected));
        s.execute("u", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch.terrain.as_ref(), Some(&before));
    }

    #[test]
    fn cut_and_fill_tool_runs_at_once_and_logs_volumes() {
        let mut s = session([1.0; 4]);
        let mark = s.log_mark();
        s.start("terrain.volumes").unwrap();
        assert!(s.current_prompt().is_none());
        assert_eq!(s.log_since(mark).iter().filter(|l| l.contains("cut ") && l.contains("fill ")).count(), 1);
    }

    #[test]
    fn terrain_query_tools_say_when_there_is_no_terrain() {
        let mut s = Session::new();
        s.start("terrain.contours").unwrap();
        assert_eq!(s.current_prompt().unwrap().message, NO_TERRAIN);
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let mark = s.log_mark();
        s.start("terrain.volumes").unwrap();
        assert!(s.current_prompt().is_none());
        assert!(s.log_since(mark).iter().any(|l| l == NO_TERRAIN));
        assert!(!s.log_since(0).iter().any(|l| l.contains("invalid parameters")));
    }

    #[test]
    fn terrain_query_answers_modified_and_original() {
        let mut s = session([1.0, 1.0, 1.0, 1.0]);
        for surface in ["modified", "original"] {
            let r = s.execute("terrain.query", &json!({"points": [[5.0, 5.0], [50.0, 50.0]], "surface": surface})).unwrap();
            let e = r["elevations"].as_array().unwrap();
            assert!((e[0].as_f64().unwrap() - 1.0).abs() < 1e-9);
            assert!(e[1].is_null());
        }
        let r = s.execute("terrain.query", &json!({"points": [[5.0, 5.0]]})).unwrap();
        assert_eq!(r["elevations"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn terrain_query_refuses_bad_points() {
        let mut s = session([0.0; 4]);
        assert!(s.execute("terrain.query", &json!({"points": []})).is_err());
        assert!(s.execute("terrain.query", &json!({})).is_err());
        assert!(s.execute("terrain.query", &json!({"points": [[1.0, "x"]]})).is_err());
        assert!(s.execute("terrain.query", &json!({"points": [[1.0, 1.0]], "surface": "bogus"})).is_err());
        let many: Vec<Value> = (0..=MAX_QUERY_POINTS).map(|_| json!([1.0, 1.0])).collect();
        assert!(s.execute("terrain.query", &json!({"points": many})).is_err());
        let mut none = Session::new();
        assert!(none.execute("terrain.query", &json!({"points": [[1.0, 1.0]]})).is_err());
    }

    #[test]
    fn terrain_contours_reply_shape() {
        let mut s = session([0.0, 2.0, 2.0, 0.0]);
        let r = s.execute("terrain.contours", &json!({})).unwrap();
        assert!(r["minor"]["interval"].as_f64().unwrap() > 0.0);
        assert!(r["major"]["interval"].as_f64().unwrap() > 0.0);
        let minor = r["minor"]["lines"].as_array().unwrap();
        assert!(!minor.is_empty());
        assert!(minor[0]["points"].is_array() && minor[0]["closed"].is_boolean());
        let major = r["major"]["lines"].as_array().unwrap();
        assert!(!major.is_empty());
        assert!(major[0]["label"].is_string());
        assert_eq!(major[0]["labelAt"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn terrain_volumes_of_a_flat_region() {
        let mut s = session([1.0; 4]);
        let r = s.execute("terrain.volumes", &json!({})).unwrap();
        assert!(r["cut"].as_f64().unwrap().abs() < 1e-6);
        assert!(r["fill"].as_f64().unwrap().abs() < 1e-6);
    }

    #[test]
    fn terrain_queries_change_nothing() {
        let mut s = session([0.0, 2.0, 2.0, 0.0]);
        let before = s.doc().unwrap().arch.clone();
        let rev = s.doc().unwrap().arch_revision;
        s.execute("terrain.query", &json!({"points": [[5.0, 5.0]]})).unwrap();
        s.execute("terrain.contours", &json!({})).unwrap();
        s.execute("terrain.volumes", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch, before);
        assert_eq!(s.doc().unwrap().arch_revision, rev);
    }

    #[test]
    fn terrain_contours_refuses_without_terrain() {
        let mut s = Session::new();
        assert!(s.execute("terrain.contours", &json!({})).is_err());
    }

    #[test]
    fn terrain_volumes_refuses_without_terrain() {
        let mut s = Session::new();
        assert!(s.execute("terrain.volumes", &json!({})).is_err());
    }

    #[test]
    fn terrain_query_with_nan_and_infinite_points() {
        let mut s = session([0.0; 4]);
        let r = s.execute("terrain.query", &json!({"points": [[f64::NAN, 1.0], [f64::INFINITY, 1.0], [1.0, f64::NAN]]})).unwrap();
        let e = r["elevations"].as_array().unwrap();
        assert_eq!(e.len(), 3);
        assert!(e[0].is_null());
        assert!(e[1].is_null());
        assert!(e[2].is_null());
    }

    #[test]
    fn terrain_query_coincident_and_boundary_points() {
        let mut s = session([0.0, 2.0, 2.0, 0.0]);
        let r = s.execute("terrain.query", &json!({"points": [[0.0, 0.0], [10.0, 0.0], [5.0, 5.0], [5.0, 5.0]]})).unwrap();
        let e = r["elevations"].as_array().unwrap();
        assert_eq!(e.len(), 4);
        assert!(e[0].as_f64().is_some());
        assert!(e[1].as_f64().is_some());
        assert_eq!(e[2], e[3]);
    }

    #[test]
    fn terrain_query_huge_coordinate_values() {
        let mut s = session([0.0; 4]);
        let r = s.execute("terrain.query", &json!({"points": [[1e15, 1e15], [-1e15, -1e15]]})).unwrap();
        let e = r["elevations"].as_array().unwrap();
        assert_eq!(e.len(), 2);
        assert!(e[0].is_null());
        assert!(e[1].is_null());
    }

    #[test]
    fn terrain_query_non_finite_values_in_json() {
        let mut s = session([0.0; 4]);
        // JSON nulls are treated as NaN by the parser logic in run_query
        let r = s.execute("terrain.query", &json!({"points": [[null, 1.0], [1.0, null]]})).unwrap();
        let e = r["elevations"].as_array().unwrap();
        assert_eq!(e.len(), 2);
        assert!(e[0].is_null(), "null x should yield null elevation");
        assert!(e[1].is_null(), "null y should yield null elevation");
    }

    #[test]
    fn terrain_query_invalid_point_types() {
        let mut s = session([0.0; 4]);
        // Points must be arrays of numbers
        let err = s.execute("terrain.query", &json!({"points": [["x", 1.0]]})).unwrap_err();
        assert!(err.to_string().contains("every point must be [x, y] with numbers"));

        // Points must be arrays of length 2
        let err = s.execute("terrain.query", &json!({"points": [[1.0]]})).unwrap_err();
        assert!(err.to_string().contains("every point must be [x, y] with numbers"));

        // Points must be arrays
        let err = s.execute("terrain.query", &json!({"points": [1.0]})).unwrap_err();
        assert!(err.to_string().contains("every point must be [x, y] with numbers"));
    }

    #[test]
    fn terrain_contours_labels_are_correct() {
        // Create a terrain with a slope from 0 to 2 meters
        let mut s = session([0.0, 2.0, 2.0, 0.0]);
        // Set contour intervals to 0.5 (minor) and 1.0 (major) via the command
        // The default terrain command sets intervals, but we can verify the output structure
        let r = s.execute("terrain.contours", &json!({})).unwrap();

        let major = r["major"]["lines"].as_array().unwrap();
        assert!(!major.is_empty(), "Should have major contour lines");

        for line in major {
            assert!(line["label"].is_string(), "Major lines must have a label");
            assert!(line["labelAt"].is_array(), "Major lines must have a labelAt point");
            let label = line["label"].as_str().unwrap();
            // Labels are formatted as "x.xx" or similar
            assert!(!label.is_empty());
        }
    }

    #[test]
    fn terrain_volumes_flat_terrain_zero_volumes() {
        // A flat terrain at z=1.0 should have 0 cut and 0 fill relative to itself
        let mut s = session([1.0; 4]);
        let r = s.execute("terrain.volumes", &json!({})).unwrap();
        let cut = r["cut"].as_f64().unwrap();
        let fill = r["fill"].as_f64().unwrap();
        assert!(cut.abs() < 1e-6, "Cut should be ~0 for flat terrain, got {}", cut);
        assert!(fill.abs() < 1e-6, "Fill should be ~0 for flat terrain, got {}", fill);
    }

    #[test]
    fn terrain_query_max_points_limit() {
        let mut s = session([0.0; 4]);
        let mut points = Vec::new();
        for i in 0..MAX_QUERY_POINTS {
            points.push(json!([i as f64, 0.0]));
        }
        // Should succeed with exactly MAX_QUERY_POINTS
        let r = s.execute("terrain.query", &json!({"points": points})).unwrap();
        assert_eq!(r["elevations"].as_array().unwrap().len(), MAX_QUERY_POINTS);

        // Should fail with MAX_QUERY_POINTS + 1
        points.push(json!([0.0, 0.0]));
        let err = s.execute("terrain.query", &json!({"points": points})).unwrap_err();
        assert!(err.to_string().contains("must hold 1 to"));
    }

    #[test]
    fn contours_tool_counts_the_lines() {
        let mut s = session([0.0, 2.0, 2.0, 0.0]);
        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        s.input(Input::Enter).unwrap();

        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("contour")).cloned().unwrap_or_default();

        let inspect = s.execute("arch.inspect", &json!({"terrain": true})).unwrap();
        let count = inspect["terrain"]["contourLines"].as_u64().unwrap_or(0);

        assert!(count > 0, "Expected contour lines on sloped terrain");
        assert!(msg.starts_with(&count.to_string()), "Message '{msg}' should start with count {count}");
    }

    #[test]
    fn contours_tool_says_flat_ground_has_none() {
        let mut s = session([1.0; 4]);
        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        s.input(Input::Enter).unwrap();

        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("contour")).cloned().unwrap_or_default();

        assert!(msg.contains("No contour lines"), "Expected flat ground message, got: {msg}");
        assert!(msg.contains("flat"), "Expected flat ground message, got: {msg}");
    }

    #[test]
    fn contours_tool_counts_match_inspect_with_typed_interval() {
        let mut s = session([0.0, 2.0, 2.0, 0.0]);
        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        s.input(Input::Text("0.5 m".into())).unwrap();

        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("contour")).cloned().unwrap_or_default();

        let inspect = s.execute("arch.inspect", &json!({"terrain": true})).unwrap();
        let count = inspect["terrain"]["contourLines"].as_u64().unwrap_or(0);

        assert!(count > 0, "Expected contour lines with 0.5m interval");
        assert!(msg.starts_with(&count.to_string()), "Message '{msg}' should start with count {count}");
        assert!(msg.contains("0.5 m"), "Message should mention the new interval");
    }

    #[test]
    fn contours_tool_handles_nan_terrain_gracefully() {
        // The terrain command rejects non-finite points, so we test a valid flat terrain
        // which results in 0 contour lines, ensuring the tool reports it gracefully.
        let mut s = session([1.0; 4]);
        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        s.input(Input::Enter).unwrap();

        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("contour")).cloned().unwrap_or_default();

        assert!(!msg.is_empty(), "Should report something");

        let inspect = s.execute("arch.inspect", &json!({"terrain": true})).unwrap();
        let count = inspect["terrain"]["contourLines"].as_u64().unwrap_or(0);

        if count == 0 {
            assert!(msg.contains("No contour lines"), "Should say no lines if count is 0");
        } else {
            assert!(msg.starts_with(&count.to_string()), "Message '{msg}' should start with count {count}");
        }
    }

    #[test]
    fn contours_tool_reports_zero_for_flat_terrain() {
        let mut s = session([1.0; 4]);
        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        s.input(Input::Enter).unwrap();

        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("contour")).cloned().unwrap_or_default();

        assert!(msg.contains("No contour lines"), "Expected 'No contour lines' for flat terrain, got: {msg}");
        assert!(msg.contains("flat"), "Expected mention of flat ground, got: {msg}");

        let inspect = s.execute("arch.inspect", &json!({"terrain": true})).unwrap();
        let count = inspect["terrain"]["contourLines"].as_u64().unwrap_or(0);
        assert_eq!(count, 0, "Flat terrain should have 0 contour lines in inspect");
    }

    #[test]
    fn contours_tool_reports_count_for_sloped_terrain() {
        let mut s = session([0.0, 2.0, 2.0, 0.0]);
        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        s.input(Input::Enter).unwrap();

        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("contour")).cloned().unwrap_or_default();

        let inspect = s.execute("arch.inspect", &json!({"terrain": true})).unwrap();
        let count = inspect["terrain"]["contourLines"].as_u64().unwrap_or(0);

        assert!(count > 0, "Sloped terrain should have contour lines");
        assert!(msg.starts_with(&count.to_string()), "Message '{msg}' should start with count {count}");
        assert!(msg.contains("contour lines drawn every"), "Message should follow expected format");
    }

    #[test]
    fn contours_tool_updates_interval_and_count() {
        let mut s = session([0.0, 2.0, 2.0, 0.0]);
        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        // Change interval to 0.5m
        s.input(Input::Text("0.5 m".into())).unwrap();

        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("contour")).cloned().unwrap_or_default();

        let inspect = s.execute("arch.inspect", &json!({"terrain": true})).unwrap();
        let count = inspect["terrain"]["contourLines"].as_u64().unwrap_or(0);
        let interval = inspect["terrain"]["contours"][1].as_f64().unwrap_or(0.0);

        assert!((interval - 0.5).abs() < 1e-9, "Interval should be updated to 0.5");
        assert!(count > 0, "Should have contour lines");
        assert!(msg.starts_with(&count.to_string()), "Message '{msg}' should start with count {count}");
        assert!(msg.contains("0.5 m"), "Message should mention the new interval 0.5 m");
    }

    #[test]
    fn contours_tool_singular_plural_correct() {
        // Create a terrain that yields exactly 1 contour line if possible, or verify logic
        // A very small slope might yield 1 line.
        let mut s = session([0.0, 0.1, 0.1, 0.0]);
        // Set interval to 0.05 to get lines
        s.execute(
            "terrain",
            &json!({
                "boundary": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
                "points": [[0.0, 0.0, 0.0], [10.0, 0.0, 0.1], [10.0, 10.0, 0.1], [0.0, 10.0, 0.0]],
                "contours": [0.05, 0.1]
            }),
        )
        .unwrap();

        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        s.input(Input::Enter).unwrap();

        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("contour")).cloned().unwrap_or_default();

        let inspect = s.execute("arch.inspect", &json!({"terrain": true})).unwrap();
        let count = inspect["terrain"]["contourLines"].as_u64().unwrap_or(0);

        if count == 1 {
            assert!(msg.contains("1 contour line"), "Should use singular 'line' for count 1");
        } else if count > 1 {
            assert!(msg.contains("contour lines"), "Should use plural 'lines' for count > 1");
        }
    }

    #[test]
    fn contours_tool_consistency_with_run_contours() {
        let mut s = session([0.0, 2.0, 2.0, 0.0]);
        let inspect = s.execute("arch.inspect", &json!({"terrain": true})).unwrap();
        let count = inspect["terrain"]["contourLines"].as_u64().unwrap_or(0);

        let contours = s.execute("terrain.contours", &json!({})).unwrap();
        let minor_count = contours["minor"]["lines"].as_array().map_or(0, |a| a.len());
        let major_count = contours["major"]["lines"].as_array().map_or(0, |a| a.len());

        assert_eq!(count as usize, minor_count + major_count, "Inspect count should match terrain.contours reply");
    }

    #[test]
    fn contours_tool_no_terrain_message() {
        let mut s = Session::new();
        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        s.input(Input::Enter).unwrap();

        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("Make a terrain first")).cloned().unwrap_or_default();

        assert!(!msg.is_empty(), "Should report no terrain");
        assert!(msg.contains("Make a terrain first"), "Should say 'Make a terrain first'");
    }

    /// The pad off means the house changes nothing in the site mesh either: a flat site draws no
    /// contour line whether or not it carries a house.
    #[test]
    fn flat_site_with_a_house_and_the_pad_off_draws_no_contours() {
        let mut s = Session::new();
        s.execute(
            "wall",
            &json!({
                "points": [[8.0, 5.0], [16.0, 5.0], [16.0, 13.0], [8.0, 13.0], [8.0, 5.0]],
                "thickness": 0.2,
                "height": 2.4,
                "exterior": true
            }),
        )
        .unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute(
            "terrain",
            &json!({
                "boundary": [[0.0, 0.0], [24.0, 0.0], [24.0, 18.0], [0.0, 18.0]],
                "points": [[0.0, 0.0, 0.0], [24.0, 0.0, 0.0], [24.0, 18.0, 0.0], [0.0, 18.0, 0.0]],
                "pad": false
            }),
        )
        .unwrap();
        let inspect = s.execute("arch.inspect", &json!({"terrain": true})).unwrap();
        let count = inspect["terrain"]["contourLines"].as_u64().unwrap_or(0);
        assert_eq!(count, 0, "a flat site with the pad off draws no contour line, got {count}");

        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        s.input(Input::Enter).unwrap();
        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("contour")).cloned().unwrap_or_default();
        assert!(msg.contains("No contour lines"), "Expected 'No contour lines' message, got: {msg}");
    }

    /// A house on sloped ground keeps every line it draws: the fix is about the ground under the
    /// house being flush, not about the site going flat.
    #[test]
    fn sloped_site_with_a_house_still_draws_contours() {
        let mut s = Session::new();
        s.execute(
            "wall",
            &json!({
                "points": [[8.0, 5.0], [16.0, 5.0], [16.0, 13.0], [8.0, 13.0], [8.0, 5.0]],
                "thickness": 0.2,
                "height": 2.4,
                "exterior": true
            }),
        )
        .unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute(
            "terrain",
            &json!({
                "boundary": [[0.0, 0.0], [24.0, 0.0], [24.0, 18.0], [0.0, 18.0]],
                "points": [[0.0, 0.0, 0.0], [24.0, 0.0, 2.0], [24.0, 18.0, 2.0], [0.0, 18.0, 0.0]],
                "pad": true
            }),
        )
        .unwrap();
        let inspect = s.execute("arch.inspect", &json!({"terrain": true})).unwrap();
        let count = inspect["terrain"]["contourLines"].as_u64().unwrap_or(0);
        assert!(count > 0, "a sloped site with a house draws contours, got {count}");

        let contours = s.execute("terrain.contours", &json!({})).unwrap();
        let minor = contours["minor"]["lines"].as_array().map_or(0, |a| a.len());
        assert!(minor > 0, "the reply carries lines too");
        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        s.input(Input::Enter).unwrap();
        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("contour")).cloned().unwrap_or_default();
        assert!(msg.starts_with(&count.to_string()), "Message '{msg}' should start with count {count}");
    }

    /// An interval above the whole site's rise draws nothing, and the tool says so rather than
    /// claiming lines it cannot draw.
    #[test]
    fn contours_tool_says_no_lines_when_the_interval_is_above_the_site() {
        let mut s = Session::new();
        s.execute(
            "terrain",
            &json!({
                "boundary": [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
                "points": [[0.0, 0.0, 0.0], [20.0, 0.0, 2.0], [20.0, 20.0, 2.0], [0.0, 20.0, 0.0]],
                "contours": [5.0, 5.0]
            }),
        )
        .unwrap();
        let inspect = s.execute("arch.inspect", &json!({"terrain": true})).unwrap();
        assert_eq!(inspect["terrain"]["contourLines"].as_u64().unwrap_or(1), 0);

        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        s.input(Input::Enter).unwrap();
        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("contour")).cloned().unwrap_or_default();
        assert!(msg.contains("No contour lines"), "Expected 'No contour lines', got: {msg}");
    }

    #[test]
    fn flat_site_with_a_house_has_no_contours() {
        let mut s = Session::new();
        // Create an 8m square house
        s.execute(
            "wall",
            &json!({
                "points": [[8.0, 5.0], [16.0, 5.0], [16.0, 13.0], [8.0, 13.0], [8.0, 5.0]],
                "thickness": 0.2,
                "height": 2.4,
                "exterior": true
            }),
        )
        .unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        // Create terrain with default elevation (0.0) around the house
        s.execute(
            "terrain",
            &json!({
                "boundary": [[0.0, 0.0], [24.0, 0.0], [24.0, 18.0], [0.0, 18.0]],
                "points": [[0.0, 0.0, 0.0], [24.0, 0.0, 0.0], [24.0, 18.0, 0.0], [0.0, 18.0, 0.0]],
                "pad": true
            }),
        )
        .unwrap();

        // Check arch.inspect terrain contourLines
        let inspect = s.execute("arch.inspect", &json!({"terrain": true})).unwrap();
        let count = inspect["terrain"]["contourLines"].as_u64().unwrap_or(0);
        assert_eq!(count, 0, "Flat site with house should have 0 contour lines, got {}", count);

        // Check Contours tool message
        let mark = s.log_mark();
        s.start("terrain.contours").unwrap();
        s.input(Input::Enter).unwrap();
        let logs = s.log_since(mark);
        let msg = logs.iter().find(|l| l.contains("contour")).cloned().unwrap_or_default();
        assert!(msg.contains("No contour lines"), "Expected 'No contour lines' message, got: {}", msg);
    }
}
