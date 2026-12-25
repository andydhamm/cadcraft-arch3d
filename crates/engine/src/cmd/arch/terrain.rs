//! `terrain` and `terrain.delete`: the site boundary and its elevation data (phase 9).

use serde_json::{Value, json};

use cadcraft_doc::arch::{ElevationLine, Terrain};
use cadcraft_geom::{PolyVertex, Vec2, Vec3};

use crate::cmd::helpers::lwpoly;
use crate::cmd::{CommandSpec, bad, bool_or, point_value};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

/// How far (m) the TERRAIN tool's automatic perimeter lies outside the building, unless `Margin`
/// says otherwise.
const DEFAULT_MARGIN: f64 = 10.0;
/// The largest margin (m) the tool takes.
const MAX_MARGIN: f64 = 10_000.0;

/// Command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("terrain", "Terrain", run_terrain)
            .menu(&["Architecture", "Site and Terrain", "Terrain"])
            .params("{boundary: [[x,y],...], elevation?, points?: [[x,y,z],...], lines?: [{points: [[x,y],...], elevation, closed?}], csv?: path, csvText?: text, subtractReference?: bool, contours?: [minor, major], pad?: bool, padMargin?}")
            .interactive(|_| Ok(Box::new(TerrainM::default()))),
        CommandSpec::new("terrain.delete", "Delete Terrain", run_delete).menu(&["Architecture", "Site and Terrain", "Delete Terrain"]),
    ]
}

fn finite_number(v: &Value, key: &str, cmd: &str) -> Result<f64> {
    v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad(cmd, format!("`{key}` must be a finite number")))
}

fn parse_point_xy(v: &Value, cmd: &str, key: &str) -> Result<Vec2> {
    point_value(v).ok_or_else(|| bad(cmd, format!("`{key}` must be [x, y] with finite numbers")))
}

fn parse_point_xyz(v: &Value, cmd: &str, key: &str) -> Result<Vec3> {
    let a = v.as_array().filter(|a| a.len() == 3).ok_or_else(|| bad(cmd, format!("`{key}` must be [x, y, z] with three finite numbers")))?;
    let x = a
        .first()
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .ok_or_else(|| bad(cmd, format!("`{key}` must be [x, y, z] with three finite numbers")))?;
    let y = a
        .get(1)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .ok_or_else(|| bad(cmd, format!("`{key}` must be [x, y, z] with three finite numbers")))?;
    let z = a
        .get(2)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .ok_or_else(|| bad(cmd, format!("`{key}` must be [x, y, z] with three finite numbers")))?;
    Ok(Vec3::new(x, y, z))
}

fn parse_boundary(cmd: &str, v: &Value) -> Result<Vec<Vec2>> {
    let arr = v.as_array().ok_or_else(|| bad(cmd, "`boundary` must be an array of [x, y] points"))?;
    let mut pts = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let p = parse_point_xy(item, cmd, &format!("boundary[{i}]"))?;
        pts.push(p);
    }
    if pts.len() >= 2 && (pts[0].x - pts[pts.len() - 1].x).hypot(pts[0].y - pts[pts.len() - 1].y) <= 1e-12 {
        pts.pop();
    }
    // Deduplicate consecutive coincident points.
    let mut deduped = Vec::with_capacity(pts.len());
    for p in pts {
        if deduped.last().is_some_and(|last: &Vec2| (last.x - p.x).hypot(last.y - p.y) <= 1e-12) {
            continue;
        }
        deduped.push(p);
    }
    if deduped.len() >= 2 && (deduped[0].x - deduped[deduped.len() - 1].x).hypot(deduped[0].y - deduped[deduped.len() - 1].y) <= 1e-12 {
        deduped.pop();
    }
    pts = deduped;
    if pts.len() < 3 {
        return Err(bad(cmd, "`boundary` must contain at least 3 points after dropping a closing point"));
    }
    if pts.len() > cadcraft_doc::arch::MAX_RING_POINTS {
        return Err(bad(cmd, format!("`boundary` exceeds the {} point cap", cadcraft_doc::arch::MAX_RING_POINTS)));
    }
    let area = signed_area(&pts);
    if area < 0.0 {
        pts.reverse();
    }
    Ok(pts)
}

fn signed_area(ring: &[Vec2]) -> f64 {
    let mut area = 0.0;
    for i in 0..ring.len() {
        let next = (i + 1) % ring.len();
        area += ring[i].x * ring[next].y - ring[next].x * ring[i].y;
    }
    0.5 * area
}

fn parse_points_list(cmd: &str, key: &str, v: &Value) -> Result<Vec<Vec3>> {
    let arr = v.as_array().ok_or_else(|| bad(cmd, format!("`{key}` must be an array of [x, y, z] points")))?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        out.push(parse_point_xyz(item, cmd, &format!("{key}[{i}]"))?);
    }
    Ok(out)
}

fn parse_lines(cmd: &str, v: &Value) -> Result<Vec<ElevationLine>> {
    let arr = v.as_array().ok_or_else(|| bad(cmd, "`lines` must be an array of elevation-line objects"))?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let obj = item.as_object().ok_or_else(|| bad(cmd, format!("`lines[{i}]` must be an object")))?;
        let points_v = obj.get("points").ok_or_else(|| bad(cmd, format!("`lines[{i}].points` is required")))?;
        let pts_arr = points_v.as_array().ok_or_else(|| bad(cmd, format!("`lines[{i}].points` must be an array of [x, y] points")))?;
        let mut points = Vec::with_capacity(pts_arr.len());
        for (j, p) in pts_arr.iter().enumerate() {
            points.push(parse_point_xy(p, cmd, &format!("lines[{i}].points[{j}]"))?);
        }
        let elevation = obj
            .get("elevation")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite())
            .ok_or_else(|| bad(cmd, format!("`lines[{i}].elevation` must be a finite number")))?;
        let closed = obj.get("closed").and_then(Value::as_bool).unwrap_or(false);
        out.push(ElevationLine { points, elevation, closed });
    }
    Ok(out)
}

fn parse_contours(cmd: &str, v: &Value) -> Result<(f64, f64)> {
    let a = v.as_array().filter(|a| a.len() == 2).ok_or_else(|| bad(cmd, "`contours` must be [minor, major]"))?;
    let minor = finite_number(a.first().unwrap_or(&Value::Null), "minor", cmd)?;
    let major = finite_number(a.get(1).unwrap_or(&Value::Null), "major", cmd)?;
    Ok((minor, major))
}

fn run_terrain(s: &mut Session, params: &Value) -> Result<Value> {
    let cmd = "terrain";
    let obj = params.as_object().ok_or_else(|| bad(cmd, "params must be an object"))?;
    let site = s.doc()?.arch.site.clone();
    let existing = s.doc()?.arch.terrain.clone();

    let boundary = match obj.get("boundary") {
        Some(v) => parse_boundary(cmd, v)?,
        None => return Err(bad(cmd, "`boundary` is required")),
    };

    let mut points = match obj.get("points") {
        Some(v) if !v.is_null() => parse_points_list(cmd, "points", v)?,
        Some(_) | None => Vec::new(),
    };
    let offset = if bool_or(params, "subtractReference", false) {
        let Some(site) = site.as_ref() else {
            return Err(bad(cmd, "`subtractReference` requires a site reference"));
        };
        let Some(reference) = site.reference.as_ref() else {
            return Err(bad(cmd, "`subtractReference` requires a site reference"));
        };
        Some((reference.easting - reference.point.x, reference.northing - reference.point.y))
    } else {
        None
    };
    if let Some(v) = obj.get("csvText") {
        let text = v.as_str().ok_or_else(|| bad(cmd, "`csvText` must be a string"))?;
        let parsed = cadcraft_arch::terrain::csv::parse_points_csv(text, offset).map_err(|e| bad(cmd, e.to_string()))?;
        points.extend(parsed);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(v) = obj.get("csv") {
        let path = v.as_str().ok_or_else(|| bad(cmd, "`csv` must be a path string"))?;
        crate::file_access::check_read(path).map_err(|e| bad(cmd, e))?;
        let text = std::fs::read_to_string(path).map_err(|e| bad(cmd, format!("could not read `{path}`: {e}")))?;
        let parsed = cadcraft_arch::terrain::csv::parse_points_csv(&text, offset).map_err(|e| bad(cmd, e.to_string()))?;
        points.extend(parsed);
    }
    #[cfg(target_arch = "wasm32")]
    if obj.get("csv").is_some() {
        return Err(bad(cmd, "csv files are not available in the web build"));
    }

    let lines = match obj.get("lines") {
        Some(v) if !v.is_null() => parse_lines(cmd, v)?,
        Some(_) | None => Vec::new(),
    };

    let default_elevation = match obj.get("elevation") {
        Some(v) => finite_number(v, "elevation", cmd)?,
        None => existing.as_ref().map(|t| t.default_elevation).unwrap_or(0.0),
    };
    let contours = match obj.get("contours") {
        Some(v) if !v.is_null() => parse_contours(cmd, v)?,
        None => existing
            .as_ref()
            .map(|t| (t.contour_minor, t.contour_major))
            .unwrap_or((cadcraft_doc::arch::DEFAULT_CONTOUR_MINOR, cadcraft_doc::arch::DEFAULT_CONTOUR_MAJOR)),
        Some(_) => return Err(bad(cmd, "`contours` must be [minor, major] or null")),
    };
    let (contour_minor, contour_major) = contours;
    let pad = obj.get("pad").and_then(Value::as_bool).unwrap_or_else(|| existing.as_ref().map(|t| t.pad).unwrap_or(true));
    let pad_margin = match obj.get("padMargin") {
        Some(v) => finite_number(v, "padMargin", cmd)?,
        None => existing.as_ref().map(|t| t.pad_margin).unwrap_or(cadcraft_doc::arch::DEFAULT_PAD_MARGIN),
    };

    let terrain = Terrain {
        boundary,
        default_elevation,
        points,
        lines,
        modifiers: existing.as_ref().map(|t| t.modifiers.clone()).unwrap_or_default(),
        next_modifier_id: existing.as_ref().map(|t| t.next_modifier_id).unwrap_or(0),
        contour_minor,
        contour_major,
        pad,
        pad_margin,
        ..Default::default()
    };

    cadcraft_arch::terrain::validate_terrain(&terrain).map_err(|e| bad(cmd, e.0))?;
    let tin = cadcraft_arch::terrain::original_tin(&terrain).map_err(|e| bad(cmd, e.0))?;
    let range = tin.elevation_range().unwrap_or((0.0, 0.0));

    let d = s.doc_mut()?;
    d.arch.terrain = Some(terrain);
    d.touch_arch();

    Ok(
        json!({ "terrain": "t0", "points": d.arch.terrain.as_ref().map(|t| t.points.len()).unwrap_or(0), "lines": d.arch.terrain.as_ref().map(|t| t.lines.len()).unwrap_or(0), "triangles": tin.triangles.len(), "range": [range.0, range.1] }),
    )
}

/// The value the TERRAIN tool is waiting to have typed.
#[derive(Clone, Copy)]
enum Ask {
    Margin,
    Elevation,
}

/// The interactive TERRAIN tool: Enter at once makes a flat terrain around the building (its
/// bounds grown by `Margin`); clicked points draw the perimeter instead, closed on the first
/// point, with `Close` or with Enter. `Elevation` sets the terrain's height. It finishes through
/// the `terrain` command.
#[derive(Default)]
struct TerrainM {
    points: Vec<Vec3>,
    margin: Option<f64>,
    elevation: f64,
    asking: Option<Ask>,
}

/// An engine refusal as a re-prompt message (no `invalid parameters for …` lead).
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    }
}

/// The building's wall bounds grown by `margin`, counter-clockwise; `None` without walls.
fn building_perimeter(s: &Session, margin: f64) -> Option<Vec<Vec2>> {
    let b = s.doc().ok()?.arch.bounds();
    if b.is_empty() {
        return None;
    }
    let min = b.min - Vec2::new(margin, margin);
    let max = b.max + Vec2::new(margin, margin);
    Some(vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)])
}

impl TerrainM {
    fn finish(&self, s: &mut Session) -> Result<Step> {
        let ring = if self.points.is_empty() {
            building_perimeter(s, self.margin.unwrap_or(DEFAULT_MARGIN))
                .ok_or_else(|| EngineError::Other("There is no building yet: click the terrain perimeter (three or more points).".into()))?
        } else if self.points.len() < 3 {
            return Err(EngineError::Other("A perimeter needs at least three points.".into()));
        } else {
            self.points.iter().map(|p| p.xy()).collect()
        };
        let mut params = json!({"boundary": ring.iter().map(|p| json!([p.x, p.y])).collect::<Vec<_>>()});
        if self.points.is_empty() {
            params["elevation"] = json!(self.elevation);
        } else {
            let all_same = self.points.iter().all(|p| (p.z - self.points[0].z).abs() < 1e-12);
            if all_same {
                params["elevation"] = json!(self.points[0].z);
            } else {
                params["points"] = json!(self.points.iter().map(|p| json!([p.x, p.y, p.z])).collect::<Vec<_>>());
            }
        }
        s.execute("terrain", &params).map_err(retry)?;
        Ok(Step::Done)
    }

    fn point(&mut self, s: &mut Session, p: Vec2) -> Result<Step> {
        if !p.is_finite() {
            return Ok(Step::Continue);
        }
        let reach = s.pixel_size() * s.settings.pickbox.max(1.0) * 1.5;
        if self.points.len() >= 3 && self.points.first().is_some_and(|first| first.xy().dist(p) <= reach) {
            return self.finish(s);
        }
        if self.points.last().is_some_and(|last| last.xy().dist(p) <= 1e-9) {
            return Ok(Step::Continue);
        }
        if self.points.len() >= cadcraft_doc::arch::MAX_RING_POINTS {
            return Err(EngineError::Other("The perimeter can take no more points: press Enter to finish.".into()));
        }
        self.points.push(Vec3::new(p.x, p.y, self.elevation));
        Ok(Step::Continue)
    }

    fn value(&mut self, ask: Ask, text: &str) -> Result<Step> {
        let v = crate::units::parse_distance(text.trim()).filter(|v| v.is_finite());
        match ask {
            Ask::Margin => match v.filter(|m| (0.0..=MAX_MARGIN).contains(m)) {
                Some(m) => self.margin = Some(m),
                None => return Err(EngineError::Other(format!("Enter a margin from 0 to {MAX_MARGIN} metres."))),
            },
            Ask::Elevation => match v {
                Some(z) => self.elevation = z,
                None => return Err(EngineError::Other("Enter an elevation in metres.".into())),
            },
        }
        self.asking = None;
        Ok(Step::Continue)
    }
}

impl Interactive for TerrainM {
    fn name(&self) -> &'static str {
        "terrain"
    }

    fn prompt(&self, s: &Session) -> Prompt {
        match self.asking {
            Some(Ask::Margin) => {
                return Prompt::new("Specify margin around the building in metres", Accept::NUMBER)
                    .default(format!("{}", self.margin.unwrap_or(DEFAULT_MARGIN)));
            }
            Some(Ask::Elevation) => {
                return Prompt::new("Elevation of the next corners", Accept::NUMBER).default(format!("{}", self.elevation));
            }
            None => {}
        }
        match self.points.last() {
            None => Prompt::new("Specify first perimeter point, or press Enter for flat terrain around the building", Accept::POINT)
                .kw(&["Margin", "Elevation"])
                .default(format!("{}", self.elevation)),
            Some(last) => {
                let keywords: &[&str] = if self.points.len() >= 3 { &["Close", "Undo", "Elevation"] } else { &["Undo", "Elevation"] };
                Prompt::new("Specify next perimeter point", Accept::POINT).kw(keywords).base(last.xy()).default(format!("{}", self.elevation))
            }
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if let Some(ask) = self.asking {
            return match i {
                Input::Cancel => Ok(Step::Cancel),
                Input::Enter => {
                    self.asking = None;
                    Ok(Step::Continue)
                }
                Input::Text(t) | Input::Keyword(t) => self.value(ask, &t),
                _ => Ok(Step::Continue),
            };
        }
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Point(p) => self.point(s, p),
            Input::Enter => self.finish(s),
            Input::Text(t) | Input::Keyword(t) => {
                if t.trim().is_empty() {
                    return self.finish(s);
                }
                match self.prompt(s).match_keyword(&t).as_deref() {
                    Some("Margin") => self.asking = Some(Ask::Margin),
                    Some("Elevation") => self.asking = Some(Ask::Elevation),
                    Some("Undo") => {
                        self.points.pop();
                    }
                    Some("Close") => return self.finish(s),
                    _ => return Err(EngineError::Other("Click a perimeter point, choose an option, or press Enter.".into())),
                }
                Ok(Step::Continue)
            }
            _ => Ok(Step::Continue),
        }
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<cadcraft_doc::EntityKind> {
        let ring = if self.points.is_empty() {
            let Some(ring) = building_perimeter(s, self.margin.unwrap_or(DEFAULT_MARGIN)) else { return Vec::new() };
            ring
        } else {
            let mut ring: Vec<Vec2> = self.points.iter().map(|p| p.xy()).collect();
            ring.push(cursor);
            ring
        };
        vec![lwpoly(ring.into_iter().map(PolyVertex::new).collect(), true)]
    }
}

fn run_delete(s: &mut Session, _params: &Value) -> Result<Value> {
    let cmd = "terrain.delete";
    let has_terrain = s.doc()?.arch.terrain.is_some();
    if !has_terrain {
        return Err(bad(cmd, "there is no terrain to delete"));
    }
    let d = s.doc_mut()?;
    d.arch.terrain = None;
    d.arch.prune_ground_paint();
    d.touch_arch();
    Ok(json!({ "deleted": "t0" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{ModifierKind, TerrainModifier};
    use cadcraft_geom::Vec2;

    fn house() -> Session {
        let mut s = Session::new();
        s.execute(
            "wall",
            &json!({"points": [[8.0, 5.0], [16.0, 5.0], [16.0, 13.0], [8.0, 13.0]], "closed": true, "thickness": 0.2, "exterior": true}),
        )
        .unwrap();
        s
    }

    fn assert_grown_from_building(s: &Session, margin: f64) {
        let d = s.doc().unwrap();
        let building = d.arch.bounds();
        let t = d.arch.terrain.as_ref().unwrap();
        let ring = cadcraft_geom::Bounds2::from_points(t.boundary.iter().copied());
        assert!(ring.min.near(building.min - Vec2::new(margin, margin), 1e-9));
        assert!(ring.max.near(building.max + Vec2::new(margin, margin), 1e-9));
        assert!(t.points.is_empty() && t.lines.is_empty());
    }

    #[test]
    fn terrain_tool_enter_makes_a_flat_terrain_around_the_building() {
        let mut s = house();
        assert!(s.execute("terrain", &json!({})).is_err());
        s.start("terrain").unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        assert_grown_from_building(&s, DEFAULT_MARGIN);

        // With no building, Enter re-prompts and writes nothing.
        let mut s = Session::new();
        s.start("terrain").unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some());
        assert!(s.doc().unwrap().arch.terrain.is_none());
    }

    #[test]
    fn terrain_tool_takes_a_clicked_perimeter() {
        let corners = [Vec2::new(0.0, 0.0), Vec2::new(40.0, 0.0), Vec2::new(40.0, 30.0)];
        // Closed on the first point, and closed with Enter.
        for close in [Input::Point(corners[0]), Input::Enter] {
            let mut s = Session::new();
            s.start("terrain").unwrap();
            for p in corners {
                s.input(Input::Point(p)).unwrap();
            }
            s.input(close).unwrap();
            assert!(s.current_prompt().is_none());
            assert_eq!(s.doc().unwrap().arch.terrain.as_ref().unwrap().boundary, corners.to_vec());
        }
        // Too few points re-prompts; Escape leaves nothing behind.
        let mut s = house();
        s.start("terrain").unwrap();
        s.input(Input::Point(corners[0])).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some());
        assert!(s.doc().unwrap().arch.terrain.is_none());
        s.input(Input::Cancel).unwrap();
        assert!(s.doc().unwrap().arch.terrain.is_none());
    }

    #[test]
    fn terrain_tool_keywords_set_margin_and_elevation() {
        let mut s = house();
        s.start("terrain").unwrap();
        s.input(Input::Keyword("Margin".into())).unwrap();
        let asking = s.current_prompt().unwrap().message;
        s.input(Input::Text("-1".into())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, asking, "a bad margin asks again");
        s.input(Input::Text("3".into())).unwrap();
        s.input(Input::Keyword("Elevation".into())).unwrap();
        s.input(Input::Text("-1.5".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert_grown_from_building(&s, 3.0);
        let elevation = s.doc().unwrap().arch.terrain.as_ref().unwrap().default_elevation;
        assert!((elevation + 1.5).abs() < 1e-9);
    }

    #[test]
    fn terrain_command_builds_from_points_and_lines() {
        let mut s = Session::new();
        let r = s
            .execute(
                "terrain",
                &json!({
                    "boundary": [[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]],
                    "points": [[0.0, 0.0, 0.0], [40.0, 0.0, 2.0], [40.0, 30.0, 2.0], [0.0, 30.0, 0.0]],
                    "lines": [{"points": [[10.0, 0.0], [10.0, 20.0]], "elevation": 1.0}]
                }),
            )
            .unwrap();
        assert_eq!(r["terrain"], "t0");
        assert_eq!(r["points"], 4);
        assert_eq!(r["lines"], 1);
        let range = r["range"].as_array().unwrap();
        assert!((range[0].as_f64().unwrap() - 0.0).abs() < 1e-9);
        assert!((range[1].as_f64().unwrap() - 2.0).abs() < 1e-9);
        assert!(r["triangles"].as_u64().unwrap() > 0);
    }

    #[test]
    fn terrain_command_imports_csv_text_with_reference_offset() {
        let mut s = Session::new();
        s.execute(
            "site",
            &json!({
                "reference": { "point": [0.0, 0.0], "easting": 1000.0, "northing": 2000.0, "crs": "EPSG:32611" }
            }),
        )
        .unwrap();

        let r = s
            .execute(
                "terrain",
                &json!({
                    "boundary": [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]],
                    "csvText": "1000,2000,3\n1100,2100,4\n",
                    "subtractReference": true
                }),
            )
            .unwrap();
        assert_eq!(r["points"], 2);
        let terrain = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert_eq!(terrain.points.len(), 2);
        assert_eq!(terrain.points[0], cadcraft_geom::Vec3::new(0.0, 0.0, 3.0));
        assert_eq!(terrain.points[1], cadcraft_geom::Vec3::new(100.0, 100.0, 4.0));
    }

    #[test]
    fn terrain_command_refuses_bad_input_and_writes_nothing() {
        let mut s = Session::new();
        let before = s.doc().unwrap().arch.terrain.clone();
        let rev = s.doc().unwrap().arch_revision;
        let err = s
            .execute(
                "terrain",
                &json!({
                    "boundary": [[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]],
                    "csvText": "x,y,z\n1,2,3\n1,2\n"
                }),
            )
            .unwrap_err();
        assert!(matches!(err, crate::EngineError::BadParams { cmd: _, msg } if msg.contains("CSV line 3")));
        assert_eq!(s.doc().unwrap().arch.terrain, before);
        assert_eq!(s.doc().unwrap().arch_revision, rev);
    }

    #[test]
    fn terrain_command_keeps_modifiers_on_replace() {
        let mut s = Session::new();
        let mut terrain = Terrain::default();
        terrain.boundary = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)];
        terrain.modifiers = vec![TerrainModifier { id: 5, kind: ModifierKind::Hill { center: Vec2::new(5.0, 5.0), height: 1.5, radius: 8.0 } }];
        terrain.next_modifier_id = 7;
        s.doc_mut().unwrap().arch.terrain = Some(terrain);

        s.execute(
            "terrain",
            &json!({
                "boundary": [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
                "points": [[0.0, 0.0, 0.0], [20.0, 20.0, 0.0]]
            }),
        )
        .unwrap();

        let terrain = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert_eq!(terrain.modifiers.len(), 1);
        assert_eq!(terrain.modifiers[0].id, 5);
        assert_eq!(terrain.next_modifier_id, 7);
    }

    #[test]
    fn terrain_delete_removes_it() {
        let mut s = Session::new();
        s.execute(
            "terrain",
            &json!({
                "boundary": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
                "points": [[0.0, 0.0, 0.0], [10.0, 10.0, 0.0]]
            }),
        )
        .unwrap();
        assert!(s.doc().unwrap().arch.terrain.is_some());

        let r = s.execute("terrain.delete", &json!({})).unwrap();
        assert_eq!(r["deleted"], "t0");
        assert!(s.doc().unwrap().arch.terrain.is_none());
    }

    #[test]
    fn terrain_delete_refuses_when_none_exists() {
        let mut s = Session::new();
        let err = s.execute("terrain.delete", &json!({})).unwrap_err();
        assert!(matches!(
            err,
            crate::EngineError::BadParams { cmd, msg }
                if cmd == "terrain.delete" && msg.contains("no terrain")
        ));
        assert!(s.doc().unwrap().arch.terrain.is_none());
    }

    #[test]
    fn terrain_command_three_point_boundary() {
        let mut s = Session::new();
        let r = s
            .execute(
                "terrain",
                &json!({
                    "boundary": [[0.0, 0.0], [10.0, 0.0], [5.0, 10.0]],
                    "points": [[0.0, 0.0, 0.0], [10.0, 0.0, 1.0], [5.0, 10.0, 0.5]]
                }),
            )
            .unwrap();
        assert_eq!(r["terrain"], "t0");
        assert_eq!(r["points"], 3);
        let triangles = r["triangles"].as_u64().unwrap();
        assert!(triangles >= 1, "a three-point boundary must produce at least one triangle");
    }

    #[test]
    fn terrain_command_drops_repeated_closing_point() {
        let mut s = Session::new();
        let r = s
            .execute(
                "terrain",
                &json!({
                    "boundary": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0]],
                    "points": [[0.0, 0.0, 0.0], [10.0, 10.0, 0.0]]
                }),
            )
            .unwrap();
        assert_eq!(r["terrain"], "t0");
        let terrain = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert_eq!(terrain.boundary.len(), 4, "closing point should be dropped");
        assert!((terrain.boundary[0].x - 0.0).abs() < 1e-12 && (terrain.boundary[0].y - 0.0).abs() < 1e-12, "first point unchanged");
    }

    #[test]
    fn terrain_command_no_points_uses_default_elevation() {
        let mut s = Session::new();
        let r = s
            .execute(
                "terrain",
                &json!({
                    "boundary": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
                    "elevation": 5.0
                }),
            )
            .unwrap();
        assert_eq!(r["terrain"], "t0");
        assert_eq!(r["points"], 0);
        let range = r["range"].as_array().unwrap();
        assert!((range[0].as_f64().unwrap() - 5.0).abs() < 1e-9, "min elevation should be 5.0");
        assert!((range[1].as_f64().unwrap() - 5.0).abs() < 1e-9, "max elevation should be 5.0");
    }

    #[test]
    fn terrain_command_contours_parameter() {
        let mut s = Session::new();
        s.execute(
            "terrain",
            &json!({
                "boundary": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
                "points": [[0.0, 0.0, 0.0], [10.0, 10.0, 2.0]],
                "contours": [0.5, 2.0]
            }),
        )
        .unwrap();
        let terrain = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert!((terrain.contour_minor - 0.5).abs() < 1e-12, "minor contour interval should be 0.5");
        assert!((terrain.contour_major - 2.0).abs() < 1e-12, "major contour interval should be 2.0");
    }

    #[test]
    fn terrain_command_huge_coordinate_values() {
        let mut s = Session::new();
        let r = s
            .execute(
                "terrain",
                &json!({
                    "boundary": [[0.0, 0.0], [100000.0, 0.0], [100000.0, 100000.0], [0.0, 100000.0]],
                    "points": [[0.0, 0.0, 0.0], [100000.0, 100000.0, 1000.0]]
                }),
            )
            .unwrap();
        assert_eq!(r["terrain"], "t0");
        let range = r["range"].as_array().unwrap();
        assert!((range[0].as_f64().unwrap() - 0.0).abs() < 1e-6);
        assert!((range[1].as_f64().unwrap() - 1000.0).abs() < 1e-3);
    }

    #[test]
    fn terrain_command_coincident_adjacent_boundary_points() {
        let mut s = Session::new();
        let r = s
            .execute(
                "terrain",
                &json!({
                    "boundary": [[0.0, 0.0], [5.0, 5.0], [5.0, 5.0], [10.0, 0.0]],
                    "points": [[0.0, 0.0, 0.0], [5.0, 5.0, 1.0], [10.0, 0.0, 0.0]]
                }),
            )
            .unwrap();
        assert_eq!(r["terrain"], "t0");
        let terrain = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert_eq!(terrain.boundary.len(), 3, "coincident interior points are deduplicated");
    }

    #[test]
    fn terrain_command_rejects_two_point_boundary() {
        let mut s = Session::new();
        let err = s
            .execute(
                "terrain",
                &json!({
                    "boundary": [[0.0, 0.0], [10.0, 0.0]],
                    "points": [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]]
                }),
            )
            .unwrap_err();
        assert!(matches!(
            err,
            crate::EngineError::BadParams { cmd, msg }
                if cmd == "terrain" && msg.contains("at least 3 points")
        ));
        assert!(s.doc().unwrap().arch.terrain.is_none());
    }

    #[test]
    fn terrain_tool_undo_removes_last_point() {
        let mut s = Session::new();
        s.start("terrain").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();
        s.input(Input::Keyword("Undo".into())).unwrap();
        // After undo, only 2 points remain, so Enter should re-prompt (too few).
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some());
        assert!(s.doc().unwrap().arch.terrain.is_none());
        // Add the third point back and finish.
        s.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let terrain = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert_eq!(terrain.boundary.len(), 3);
    }

    #[test]
    fn terrain_command_rejects_non_number_in_boundary() {
        let mut s = Session::new();
        let err = s
            .execute(
                "terrain",
                &json!({
                    "boundary": [["x", 0.0], [10.0, 0.0], [5.0, 10.0]],
                    "points": [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [5.0, 10.0, 0.0]]
                }),
            )
            .unwrap_err();
        assert!(matches!(
            err,
            crate::EngineError::BadParams { cmd, msg }
                if cmd == "terrain" && msg.contains("boundary[0]")
        ));
        assert!(s.doc().unwrap().arch.terrain.is_none());
    }

    #[test]
    fn terrain_tool_margin_rejects_too_large() {
        let mut s = house();
        s.start("terrain").unwrap();
        s.input(Input::Keyword("Margin".into())).unwrap();
        let asking = s.current_prompt().unwrap().message;
        s.input(Input::Text("10001".into())).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, asking, "a margin over the cap asks again");
        s.input(Input::Text("10000".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        assert_grown_from_building(&s, 10000.0);
    }

    #[test]
    fn terrain_command_rejects_nan_boundary_point() {
        let mut s = Session::new();
        let err = s
            .execute(
                "terrain",
                &json!({
                    "boundary": [[f64::NAN, 0.0], [10.0, 0.0], [5.0, 10.0]],
                    "points": [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [5.0, 10.0, 0.0]]
                }),
            )
            .unwrap_err();
        assert!(matches!(
            err,
            crate::EngineError::BadParams { cmd, msg }
                if cmd == "terrain" && msg.contains("boundary[0]")
        ));
        assert!(s.doc().unwrap().arch.terrain.is_none());
    }

    #[test]
    fn terrain_tool_sets_elevation_only() {
        let mut s = house();
        s.start("terrain").unwrap();
        s.input(Input::Keyword("Elevation".into())).unwrap();
        s.input(Input::Text("2.5".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let t = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert!((t.default_elevation - 2.5).abs() < 1e-9);
        assert_grown_from_building(&s, DEFAULT_MARGIN);
    }

    #[test]
    fn terrain_command_max_ring_points() {
        let mut s = Session::new();
        let n = cadcraft_doc::arch::MAX_RING_POINTS;
        let mut boundary = Vec::new();
        for i in 0..n {
            let angle = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
            boundary.push(json!([angle.cos(), angle.sin()]));
        }
        let r = s
            .execute(
                "terrain",
                &json!({
                    "boundary": boundary,
                    "points": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
                }),
            )
            .unwrap();
        assert_eq!(r["terrain"], "t0");
        let t = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert_eq!(t.boundary.len(), n);
    }

    #[test]
    fn terrain_tool_elevation_applies_to_later_corners() {
        let mut s = Session::new();
        s.start("terrain").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s.input(Input::Keyword("Elevation".into())).unwrap();
        s.input(Input::Text("3".into())).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 10.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let t = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert_eq!(t.boundary.len(), 4);
        assert_eq!(t.points.len(), 4);
        assert!((t.points[0].z - 0.0).abs() < 1e-9);
        assert!((t.points[1].z - 0.0).abs() < 1e-9);
        assert!((t.points[2].z - 3.0).abs() < 1e-9);
        assert!((t.points[3].z - 3.0).abs() < 1e-9);
        let tin = cadcraft_arch::terrain::original_tin(t).unwrap();
        let range = tin.elevation_range().unwrap();
        assert!((range.0 - 0.0).abs() < 1e-9);
        assert!((range.1 - 3.0).abs() < 1e-9);
    }

    #[test]
    fn terrain_tool_flat_ground_is_unchanged() {
        let mut s = Session::new();
        s.start("terrain").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 10.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let t = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert_eq!(t.boundary.len(), 4);
        assert!(t.points.is_empty());
        assert!((t.default_elevation - 0.0).abs() < 1e-9);
    }

    /// The elevation answer is a number: anything else is refused with a sentence, the tool keeps
    /// running and the value stays what it was (decision 12: never clamp, and the tool contract).
    #[test]
    fn terrain_tool_elevation_refuses_a_non_number_and_keeps_running() {
        let mut s = Session::new();
        s.start("terrain").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Keyword("Elevation".into())).unwrap();
        let asking = s.current_prompt().unwrap().message;
        for text in ["up", "1e400"] {
            s.input(Input::Text(text.into())).unwrap();
            assert_eq!(s.current_prompt().unwrap().message, asking, "`{text}` is refused");
        }
        // A click is not an answer, so the question is answered with a number; the corner clicked
        // before the question keeps its own height (decision 12: never clamp, never invent).
        s.input(Input::Text("2".into())).unwrap();
        assert_ne!(s.current_prompt().unwrap().message, asking, "a number answers the question");
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let t = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        let z: Vec<f64> = t.points.iter().map(|p| p.z).collect();
        assert_eq!(z, vec![0.0, 2.0, 2.0], "the corner before the question kept its height");
    }

    /// `Undo` removes a corner and nothing else: the elevation answered before it still applies to
    /// the corners clicked after it.
    #[test]
    fn terrain_tool_elevation_survives_undo() {
        let mut s = Session::new();
        s.start("terrain").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s.input(Input::Keyword("Elevation".into())).unwrap();
        s.input(Input::Text("3".into())).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();
        s.input(Input::Keyword("Undo".into())).unwrap();
        assert!(s.doc().unwrap().arch.terrain.is_none());
        s.input(Input::Keyword("Elevation".into())).unwrap();
        s.input(Input::Text("4".into())).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 10.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let t = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        let z: Vec<f64> = t.points.iter().map(|p| p.z).collect();
        assert_eq!(z, vec![0.0, 0.0, 4.0, 4.0]);
    }

    /// The perimeter is oriented by the command, the recorded corners are not: a clockwise run
    /// still gives a counter-clockwise `boundary` and the clicked corners keep their coordinates
    /// and their own height.
    #[test]
    fn terrain_tool_clockwise_corners_give_a_counter_clockwise_boundary() {
        let mut s = Session::new();
        s.start("terrain").unwrap();
        for p in [Vec2::new(0.0, 0.0), Vec2::new(0.0, 10.0), Vec2::new(10.0, 10.0)] {
            s.input(Input::Point(p)).unwrap();
        }
        s.input(Input::Keyword("Elevation".into())).unwrap();
        s.input(Input::Text("1.5".into())).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let t = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert!(signed_area(&t.boundary) > 0.0, "the boundary is counter-clockwise");
        // The three corners clicked before `Elevation` keep the height they were clicked with.
        let clicked = [(0.0, 0.0, 0.0), (0.0, 10.0, 0.0), (10.0, 10.0, 0.0), (10.0, 0.0, 1.5)];
        assert_eq!(t.points.len(), clicked.len());
        for (p, (x, y, z)) in t.points.iter().zip(clicked) {
            assert!((p.x - x).abs() < 1e-12 && (p.y - y).abs() < 1e-12 && (p.z - z).abs() < 1e-12);
        }
        assert!((t.default_elevation).abs() < 1e-12, "corners carry their own heights");
    }

    /// A point that carries a non-finite number is not recorded and does not end the tool; with no
    /// building there is still no perimeter to draw, and nothing is written.
    #[test]
    fn terrain_tool_ignores_a_non_finite_click() {
        let mut s = Session::new();
        s.start("terrain").unwrap();
        for p in [Vec2::new(f64::NAN, 0.0), Vec2::new(0.0, f64::INFINITY), Vec2::new(f64::NEG_INFINITY, f64::NAN)] {
            s.input(Input::Point(p)).unwrap();
            assert!(s.current_prompt().is_some(), "a non-finite click leaves the tool running");
        }
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some());
        assert!(s.doc().unwrap().arch.terrain.is_none());
    }

    #[test]
    fn terrain_command_rejects_empty_boundary() {
        let mut s = Session::new();
        let err = s
            .execute(
                "terrain",
                &json!({
                    "boundary": [],
                    "points": [[0.0, 0.0, 0.0]]
                }),
            )
            .unwrap_err();
        assert!(matches!(
            err,
            crate::EngineError::BadParams { cmd, msg }
                if cmd == "terrain" && msg.contains("at least 3 points")
        ));
        assert!(s.doc().unwrap().arch.terrain.is_none());
    }

    /// A second `Elevation` answer mid-run applies to the corners clicked after it only: the
    /// corners already clicked keep their own height, and the ground is neither flat nor clamped.
    #[test]
    fn terrain_tool_elevation_changed_mid_run_keeps_the_corners_already_clicked() {
        let mut s = Session::new();
        s.start("terrain").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Keyword("Elevation".into())).unwrap();
        s.input(Input::Text("2".into())).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s.input(Input::Keyword("Elevation".into())).unwrap();
        s.input(Input::Text("-1".into())).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 10.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let t = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert_eq!(t.boundary.len(), 4);
        let z: Vec<f64> = t.points.iter().map(|p| p.z).collect();
        assert_eq!(z, vec![0.0, 2.0, -1.0, -1.0]);
        let tin = cadcraft_arch::terrain::original_tin(t).unwrap();
        let range = tin.elevation_range().unwrap();
        assert!((range.0 + 1.0).abs() < 1e-9);
        assert!((range.1 - 2.0).abs() < 1e-9);
        assert!(tin.triangles.len() > 1, "sloped ground is more than one flat plane");
    }

    /// A refused elevation is not a value: the question stays open, `Enter` leaves it, and the
    /// corners clicked afterwards still take the value from before the refusals.
    #[test]
    fn terrain_tool_a_refused_elevation_is_not_a_value_and_leaves_the_tool_running() {
        let mut s = Session::new();
        s.start("terrain").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Keyword("Elevation".into())).unwrap();
        let asking = s.current_prompt().unwrap().message;
        for text in ["up", "", "1e400"] {
            s.input(Input::Text(text.into())).unwrap();
            assert_eq!(s.current_prompt().unwrap().message, asking, "`{text}` is refused");
        }
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_some(), "the tool keeps running");
        assert!(s.doc().unwrap().arch.terrain.is_none());
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 10.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let t = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert!(t.points.is_empty(), "every corner is flat, so the elevation path is used");
        assert!(t.default_elevation.abs() < 1e-12, "the refusals left the elevation at 0");
    }

    /// An elevation answered before the first corner makes flat ground: the tool runs `terrain`
    /// with `elevation` and no points, as it did before point elevations.
    #[test]
    fn terrain_tool_elevation_answered_before_the_first_corner_makes_flat_ground() {
        let mut s = Session::new();
        s.start("terrain").unwrap();
        s.input(Input::Keyword("Elevation".into())).unwrap();
        s.input(Input::Text("5".into())).unwrap();
        for p in [Vec2::new(0.0, 0.0), Vec2::new(20.0, 0.0), Vec2::new(20.0, 15.0), Vec2::new(0.0, 15.0)] {
            s.input(Input::Point(p)).unwrap();
        }
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let t = s.doc().unwrap().arch.terrain.as_ref().unwrap();
        assert_eq!(t.boundary.len(), 4);
        assert!(t.points.is_empty());
        assert!((t.default_elevation - 5.0).abs() < 1e-9);
    }
}
