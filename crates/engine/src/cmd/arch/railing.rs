//! The `railing` command: create a railing along a polyline path.
//!
//! JSON parameters:
//! - `path`: required, `[[x, y], ...]` — 2 to 512 finite points.
//! - `level`: optional, a level's name or its numeric index; absent means index 0.
//!   Unknown names/indices are refused (never a silent default).
//! - `height`: optional, metres; must pass the guard-band check
//!   (`cadcraft_arch::railing::validate_height(h, false)`), i.e. finite and in
//!   0.914–1.2 m. Absent means `GUARD_HEIGHT` (0.914 m). A 0.5 m guard is an
//!   error — never clamped.
//! - `style`: optional, `panel` or `balusters` (case-insensitive); absent means
//!   `panel`. Unknown values are refused.
//! - `thickness`: optional, metres; default 0.05. Must be positive and finite.
//!
//! - `postSpacing`: optional, number in `[0.3, 3.0]`, default 1.8 m.
//! - `inset`: optional, number with `|inset| <= 0.5`, default 0; positive is left of travel.
//!
//! Returns `{"id":"ra0","handle":"...","height":h,"style":s,"balusterGap":g,"postSpacing":sp,
//! "inset":i,"posts":[[x,y],...]}`.

use cadcraft_arch::railing::{GUARD_HEIGHT, baluster_spacing, path_length};
use cadcraft_doc::arch::{MAX_RAILINGS, Railing, RailingStyle};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad, points_param, size_param};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

/// Maximum number of path points accepted for a railing.
const MAX_POINTS: usize = 512;

/// Default railing thickness (metres).
const DEFAULT_THICKNESS: f64 = 0.05;

/// Post spacing limits (metres).
const MIN_POST_SPACING: f64 = 0.3;
const MAX_POST_SPACING: f64 = 3.0;

/// Largest horizontal offset of the built railing from its path (metres).
const MAX_INSET: f64 = 0.5;

/// Distance (metres) within which a click on the path's first point closes the
/// path, like the wall tool's close run.
const CLOSE_DISTANCE: f64 = 0.3;

/// Command specs for the railing module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("railing", "Railing", run_railing)
            .menu(&["Architecture", "Stairs and Railings", "Railing"])
            .alias(&["rl"])
            .params("{path:[[x,y],...], level?, height?, style?: panel|balusters, thickness?, postSpacing?, inset?}")
            .interactive(|_| Ok(Box::new(RailingM::default()))),
    ]
}

/// Resolve a level reference (a level name or its numeric index) to a position in
/// the arch model's levels. An unknown name/index is an error, never a silent
/// fallback to level 0.
fn find_level(arch: &cadcraft_doc::arch::ArchModel, ref_val: &str) -> Result<usize> {
    if let Some(i) = ref_val.trim().parse::<u64>().ok() {
        if i < arch.levels.len() as u64 {
            return Ok(i as usize);
        }
    }
    if let Some((i, l)) = arch.levels.iter().enumerate().find(|(_, l)| l.name == ref_val.trim()) {
        return Ok(i);
    }
    Err(EngineError::Other(format!("railing: unknown level `{ref_val}`")))
}

/// Map a case-insensitive style name to a [`RailingStyle`]; `None` for unknown
/// strings (refused, never coerced).
fn parse_railing_style(s: &str) -> Option<RailingStyle> {
    match s.trim().to_ascii_lowercase().as_str() {
        "panel" => Some(RailingStyle::Panel),
        "balusters" => Some(RailingStyle::Balusters),
        _ => None,
    }
}

/// Run the `railing` command from JSON parameters. Never opens a dialog.
fn run_railing(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.doc_mut()?;
    let arch = &d.arch;

    // --- Path: required, 2..=512 finite points ---
    let pts = points_param(p, "path").ok_or_else(|| bad("railing", "`path` [[x,y],...] (2 to 512 points) is required"))?;
    if pts.len() < 2 || pts.len() > MAX_POINTS {
        return Err(bad("railing", format!("`path` must have 2 to {} points, got {}", MAX_POINTS, pts.len())));
    }
    for pt in &pts {
        if !pt.is_finite() {
            return Err(bad("railing", "non-finite coordinate in `path`"));
        }
    }
    // Reject coincident consecutive points (zero-length segments).
    for i in 1..pts.len() {
        if pts[i].near(pts[i - 1], 1e-9) {
            return Err(bad("railing", "consecutive points in `path` are coincident"));
        }
    }

    // --- Level: name or index (string or number), else 0; unknown is an error ---
    let level = match p.get("level") {
        None => 0,
        Some(Value::Null) => 0,
        Some(Value::String(n)) => find_level(arch, n)?,
        Some(Value::Number(n)) => {
            let i = n.as_u64().unwrap_or(0);
            if i < arch.levels.len() as u64 {
                i as usize
            } else {
                return Err(bad("railing", format!("`level` index {} out of range", i)));
            }
        }
        Some(other) => return Err(bad("railing", format!("`level` must be a string or number, got `{other}`"))),
    };

    // --- Height: optional, must pass the guard-band check (never clamped) ---
    let height = match p.get("height") {
        None | Some(Value::Null) => GUARD_HEIGHT,
        Some(v) => {
            let h = match v.as_f64() {
                Some(h) => h,
                _ => return Err(bad("railing", "`height` must be a number")),
            };
            match cadcraft_arch::railing::validate_height(h, false) {
                Some(h) => h,
                None => return Err(bad("railing", format!("`height` {} is outside the guard band ({}–{} m)", h, GUARD_HEIGHT, 1.2))),
            }
        }
    };

    // --- Style: panel or balusters, default panel; unknown refused ---
    let style = match p.get("style") {
        None | Some(Value::Null) => RailingStyle::default(),
        Some(Value::String(t)) => match parse_railing_style(t) {
            Some(s) => s,
            None => return Err(bad("railing", format!("`style` `{t}` must be `panel` or `balusters`"))),
        },
        Some(_) => return Err(bad("railing", "`style` must be a string")),
    };

    // --- Thickness: optional, default 0.05 m ---
    let thickness = size_param("railing", p, "thickness", false)?.unwrap_or(DEFAULT_THICKNESS);

    // --- Post spacing in [0.3, 3.0] (default 1.8) and inset |i| <= 0.5 (default 0); never clamped ---
    let post_spacing = match p.get("postSpacing") {
        None => Railing::default().post_spacing,
        Some(v) => match v.as_f64().filter(|x| x.is_finite() && (MIN_POST_SPACING..=MAX_POST_SPACING).contains(x)) {
            Some(x) => x,
            None => return Err(bad("railing", format!("`postSpacing` must be a number in [{MIN_POST_SPACING}, {MAX_POST_SPACING}]"))),
        },
    };
    let inset = match p.get("inset") {
        None => 0.0,
        Some(v) => match v.as_f64().filter(|x| x.is_finite() && x.abs() <= MAX_INSET) {
            Some(x) => x,
            None => return Err(bad("railing", format!("`inset` must be a number with |inset| <= {MAX_INSET}"))),
        },
    };

    // --- Baluster gap from path length and thickness; 0.0 when degenerate ---
    let gap = baluster_spacing(path_length(&pts), thickness).map(|(g, _)| g).unwrap_or(0.0);

    // --- Cap, then build and push (one mutation + one revision bump) ---
    if d.arch.railings.len() >= MAX_RAILINGS {
        return Err(bad("railing", "railing limit reached"));
    }
    let railing = Railing { path: pts, level: level as u32, height, style, thickness, baluster_gap: gap, post_spacing, inset, ..Railing::default() };
    let posts: Vec<[f64; 2]> = cadcraft_arch::railing::post_points(&cadcraft_arch::railing::built_path(&railing.path, inset), post_spacing)
        .iter()
        .map(|v| [v.x, v.y])
        .collect();
    let id = d.arch.push_railing(railing);
    d.touch_arch();

    Ok(json!({
        "postSpacing": post_spacing,
        "inset": inset,
        "posts": posts,
        "id": format!("ra{}", id.0),
        "handle": cadcraft_doc::arch::handle_json(cadcraft_doc::arch::railing_handle(id)),
        "height": height,
        "style": match style {
            RailingStyle::Panel => "panel",
            RailingStyle::Balusters => "balusters",
        },
        "balusterGap": gap,
    }))
}

/// Interactive `railing` machine: collect path points, then finish with the
/// `Close` keyword or an empty Enter. The machine delegates to the JSON `railing`
/// command on finish so there is exactly one implementation path and one undo step.
pub struct RailingM {
    pts: Vec<Vec2>,
    base: Option<Vec2>,
}

impl Default for RailingM {
    fn default() -> Self {
        Self { pts: Vec::new(), base: None }
    }
}

impl Interactive for RailingM {
    fn name(&self) -> &'static str {
        "railing"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let message = if self.pts.is_empty() { "Specify start point:".to_string() } else { "Specify next point or [Close]:".to_string() };
        let keywords = if self.pts.is_empty() { Vec::new() } else { vec!["Close".to_string()] };
        Prompt {
            message,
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
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let closes = match i {
            Input::Enter => true,
            Input::Keyword(_) => true,
            Input::Text(ref txt) => {
                let l = txt.trim().to_ascii_lowercase();
                l.is_empty() || l == "close"
            }
            _ => false,
        };
        if closes {
            return self.close_run(s);
        }
        match i {
            Input::Point(pt) => {
                if !pt.is_finite() {
                    return Ok(Step::Continue);
                }
                if self.is_near_first_point(pt) {
                    return self.close_run(s);
                }
                self.pts.push(pt);
                self.base = Some(pt);
                Ok(Step::Continue)
            }
            Input::Cancel => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
}

impl RailingM {
    /// Whether `pt` is within `CLOSE_DISTANCE` of the path's first point, with at
    /// least two points placed so the path can actually close.
    fn is_near_first_point(&self, pt: Vec2) -> bool {
        if self.pts.len() < 2 {
            return false;
        }
        pt.dist(self.pts[0]) <= CLOSE_DISTANCE
    }

    /// Run the `railing` command over the collected path. The machine ends on
    /// success and stays alive at its last point if the command refuses the path.
    fn close_run(&mut self, s: &mut Session) -> Result<Step> {
        if self.pts.len() < 2 {
            return Ok(Step::Continue);
        }
        let params = self.build_params();
        match s.execute("railing", &params) {
            Ok(_) => Ok(Step::Done),
            Err(_) => Ok(Step::Continue),
        }
    }

    /// Build the JSON parameter object the JSON `railing` command accepts. Only the
    /// fields the interactive form set (path) are emitted.
    fn build_params(&self) -> Value {
        let points: Vec<Value> = self.pts.iter().map(|p| json!([p.x, p.y])).collect();
        json!({ "path": points })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use cadcraft_doc::arch::RailingStyle;
    use serde_json::json;

    fn new_session() -> Session {
        Session::new()
    }

    /// A simple 2-point path (3 m long).
    fn simple_path() -> Value {
        json!([[0.0, 0.0], [3.0, 0.0]])
    }

    #[test]
    fn railing_accepts_post_spacing_and_inset_and_reports_posts() {
        let mut s = new_session();
        let r = s.execute("railing", &json!({ "path": [[12.0, 0.0], [16.0, 0.0]], "postSpacing": 1.0, "inset": 0.1 })).unwrap();
        assert_eq!(r["postSpacing"], json!(1.0));
        assert_eq!(r["inset"], json!(0.1));
        let posts = r["posts"].as_array().unwrap();
        assert_eq!(posts.len(), 5);
        for (i, p) in posts.iter().enumerate() {
            assert!((p[0].as_f64().unwrap() - (12.0 + i as f64)).abs() < 1e-6, "{p}");
            assert!((p[1].as_f64().unwrap() - 0.1).abs() < 1e-6, "{p}");
        }
        let ra = &s.doc().unwrap().arch.railings[0];
        assert_eq!((ra.post_spacing, ra.inset), (1.0, 0.1));
        // A negative inset is right of travel.
        let r = s.execute("railing", &json!({ "path": [[0.0, 0.0], [2.0, 0.0]], "inset": -0.5 })).unwrap();
        assert!((r["posts"][0][1].as_f64().unwrap() + 0.5).abs() < 1e-6);
    }

    #[test]
    fn railing_default_spacing_is_1_8() {
        let mut s = new_session();
        let r = s.execute("railing", &json!({ "path": simple_path() })).unwrap();
        assert_eq!(r["postSpacing"], json!(1.8));
        assert_eq!(r["inset"], json!(0.0));
        assert_eq!(s.doc().unwrap().arch.railings[0].post_spacing, 1.8);
        assert!(r["posts"].as_array().is_some_and(|p| p.len() >= 2));
    }

    #[test]
    fn railing_refuses_spacing_0_2_and_3_5_and_inset_0_6() {
        for extra in [
            json!({"postSpacing": 0.2}),
            json!({"postSpacing": 3.5}),
            json!({"postSpacing": "1"}),
            json!({"inset": 0.6}),
            json!({"inset": -0.6}),
            json!({"inset": 1e308}),
        ] {
            let mut s = new_session();
            let mut p = json!({ "path": simple_path() });
            if let (Some(a), Some(b)) = (p.as_object_mut(), extra.as_object()) {
                for (k, v) in b {
                    a.insert(k.clone(), v.clone());
                }
            }
            assert!(s.execute("railing", &p).is_err(), "{extra}");
            assert!(s.doc().unwrap().arch.railings.is_empty());
        }
    }

    #[test]
    fn railing_defaults_to_a_914_guard() {
        let mut s = new_session();
        let r = s.execute("railing", &json!({ "path": simple_path() })).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.railings.len(), 1);
        assert_eq!(d.arch.railings[0].height, 0.914);
        assert_eq!(d.arch.railings[0].style, RailingStyle::Panel);
        assert_eq!(r["id"].as_str().unwrap(), "ra0");
        assert_eq!(r["height"].as_f64().unwrap(), 0.914);
        assert_eq!(r["style"].as_str().unwrap(), "panel");
    }

    #[test]
    fn railing_refuses_a_500_guard() {
        let mut s = new_session();
        let r = s.execute(
            "railing",
            &json!({
                "path": simple_path(),
                "height": 0.5,
            }),
        );
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
    }

    #[test]
    fn railing_refuses_unknown_style() {
        let mut s = new_session();
        let r = s.execute(
            "railing",
            &json!({
                "path": simple_path(),
                "style": "bogus",
            }),
        );
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
    }

    #[test]
    fn railing_accepts_numeric_level() {
        let mut s = new_session();
        let r = s
            .execute(
                "railing",
                &json!({
                    "path": simple_path(),
                    "level": 0,
                }),
            )
            .unwrap();
        assert_eq!(r["id"].as_str().unwrap(), "ra0");
        assert_eq!(s.doc().unwrap().arch.railings[0].level, 0);
    }

    #[test]
    fn railing_refuses_coincident_consecutive_points() {
        let mut s = new_session();
        let r = s.execute(
            "railing",
            &json!({
                "path": [[0.0, 0.0], [0.0, 0.0], [3.0, 0.0]],
            }),
        );
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
    }

    #[test]
    fn railing_refuses_nan_in_path() {
        let mut s = new_session();
        let r = s.execute(
            "railing",
            &json!({
                "path": [[0.0, 0.0], [f64::NAN, 1.0]],
            }),
        );
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
    }

    #[test]
    fn railing_refuses_too_many_points() {
        let mut s = new_session();
        let pts: Vec<Value> = (0..=512).map(|i| json!([i as f64, 0.0])).collect();
        let r = s.execute(
            "railing",
            &json!({
                "path": pts,
            }),
        );
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
    }

    #[test]
    fn railing_accepts_spacing_and_inset_boundaries() {
        // postSpacing exactly at 0.3 and 3.0 are accepted.
        let mut s = new_session();
        let r = s.execute("railing", &json!({"path": simple_path(), "postSpacing": 0.3})).unwrap();
        assert_eq!(r["postSpacing"], json!(0.3));
        let r = s.execute("railing", &json!({"path": simple_path(), "postSpacing": 3.0})).unwrap();
        assert_eq!(r["postSpacing"], json!(3.0));
        // inset exactly at 0.5 and -0.5 are accepted.
        let r = s.execute("railing", &json!({"path": simple_path(), "inset": 0.5})).unwrap();
        assert_eq!(r["inset"], json!(0.5));
        let r = s.execute("railing", &json!({"path": simple_path(), "inset": -0.5})).unwrap();
        assert_eq!(r["inset"], json!(-0.5));
    }

    #[test]
    fn railing_refuses_nan_spacing_and_inset() {
        let mut s = new_session();
        assert!(s.execute("railing", &json!({"path": simple_path(), "postSpacing": f64::NAN})).is_err());
        assert!(s.execute("railing", &json!({"path": simple_path(), "inset": f64::NAN})).is_err());
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
    }

    #[test]
    fn railing_with_minimum_two_points() {
        let mut s = new_session();
        let r = s.execute("railing", &json!({"path": [[0.0, 0.0], [1.0, 0.0]]})).unwrap();
        assert!(r["posts"].as_array().is_some_and(|p| p.len() >= 2));
        assert_eq!(s.doc().unwrap().arch.railings.len(), 1);
    }

    #[test]
    fn railing_tool_enter_ends_the_path() {
        let mut s = new_session();
        s.start("railing").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(3.0, 2.0))).unwrap();
        // Enter makes the railing along the collected path.
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none(), "Enter should finish the railing run");
        let d = s.doc().unwrap();
        assert_eq!(d.arch.railings.len(), 1);
        assert_eq!(d.arch.railings[0].height, 0.914);
    }

    #[test]
    fn railing_tool_enter_with_one_point_does_not_close() {
        let mut s = new_session();
        s.start("railing").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Enter with only 1 point should not close (need 2+).
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_some(), "Enter with 1 point should not finish the railing run");
        // Add a second point and close.
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none(), "Enter with 2 points should finish the railing run");
        assert_eq!(s.doc().unwrap().arch.railings.len(), 1);
    }

    #[test]
    fn railing_tool_click_near_first_with_one_point_does_not_close() {
        let mut s = new_session();
        s.start("railing").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Click near first point with only 1 point should not close (need 2+).
        s.input(Input::Point(Vec2::new(0.1, 0.0))).unwrap();
        assert!(s.running.is_some(), "click near first point with 1 point should not finish");
        // The click was accepted as a second point; now close.
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none(), "Enter should finish the railing run");
        assert_eq!(s.doc().unwrap().arch.railings.len(), 1);
    }
}
