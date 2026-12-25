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
//! - `host`: optional, `well`, `deck`, `stairLeft` or `stairRight` (case-insensitive); absent
//!   infers `deck` when every path point lies on a deck of the shown level.
//!
//! Returns `{"id":"ra0","handle":"...","height":h,"style":s,"balusterGap":g,"postSpacing":sp,
//! "inset":i,"posts":[[x,y],...],"host":...,"baseElevation":z}`.

use cadcraft_arch::railing::{GUARD_HEIGHT, baluster_spacing, deck_under_path, path_length};
use cadcraft_doc::arch::{MAX_RAILINGS, Railing, RailingHost, RailingStyle};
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
            .params("{path:[[x,y],...], level?, height?, style?: panel|balusters, thickness?, postSpacing?, inset?, host?: well|deck|stairLeft|stairRight}")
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

    let pts = points_param(p, "path").ok_or_else(|| bad("railing", "`path` [[x,y],...] (2 to 512 points) is required"))?;
    if pts.len() < 2 || pts.len() > MAX_POINTS {
        return Err(bad("railing", format!("`path` must have 2 to {} points, got {}", MAX_POINTS, pts.len())));
    }
    for pt in &pts {
        if !pt.is_finite() {
            return Err(bad("railing", "non-finite coordinate in `path`"));
        }
    }
    for i in 1..pts.len() {
        if pts[i].near(pts[i - 1], 1e-9) {
            return Err(bad("railing", "consecutive points in `path` are coincident"));
        }
    }

    let level = match p.get("level") {
        None => 0,
        Some(Value::Null) => 0,
        Some(Value::String(n)) => find_level(arch, n)?,
        Some(Value::Number(n)) => match n.as_u64() {
            Some(i) if i < arch.levels.len() as u64 => i as usize,
            Some(i) => return Err(bad("railing", format!("`level` index {i} out of range"))),
            None => return Err(bad("railing", "`level` index must be a non-negative integer")),
        },
        Some(other) => return Err(bad("railing", format!("`level` must be a string or number, got `{other}`"))),
    };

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

    let style = match p.get("style") {
        None | Some(Value::Null) => RailingStyle::default(),
        Some(Value::String(t)) => match parse_railing_style(t) {
            Some(s) => s,
            None => return Err(bad("railing", format!("`style` `{t}` must be `panel` or `balusters`"))),
        },
        Some(_) => return Err(bad("railing", "`style` must be a string")),
    };

    let thickness = size_param("railing", p, "thickness", false)?.unwrap_or(DEFAULT_THICKNESS);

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

    let gap = baluster_spacing(path_length(&pts), thickness).map(|(g, _)| g).unwrap_or(0.0);

    let inferred_deck = deck_under_path(&d.arch, level as u32, &pts);
    let host = match p.get("host") {
        None | Some(Value::Null) => inferred_deck.map_or(RailingHost::Well, |_| RailingHost::Deck),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "well" => RailingHost::Well,
            "deck" => RailingHost::Deck,
            "stairleft" => RailingHost::StairLeft,
            "stairright" => RailingHost::StairRight,
            _ => return Err(bad("railing", format!("`host` `{}` must be `well`, `deck`, `stairLeft` or `stairRight`", s))),
        },
        Some(_) => return Err(bad("railing", "`host` must be a string")),
    };
    let follows = if host == RailingHost::Deck { inferred_deck } else { None };

    if host == RailingHost::Deck {
        if let Some(deck) = follows {
            let existing_edges: Vec<[Vec2; 2]> = d
                .arch
                .railings
                .iter()
                .filter(|r| r.host == RailingHost::Deck && r.follows == Some(deck))
                .flat_map(|r| r.path.windows(2).map(|seg| [seg[0], seg[1]]))
                .collect();
            if !existing_edges.is_empty()
                && pts.windows(2).all(|seg| {
                    existing_edges.iter().any(|edge| {
                        let dir = edge[1] - edge[0];
                        let seg_dir = seg[1] - seg[0];
                        let len = dir.len();
                        let seg_len = seg_dir.len();
                        if len <= 1e-9 || seg_len <= 1e-9 || !dir.is_finite() || !seg_dir.is_finite() {
                            return false;
                        }
                        let edge_unit = dir / len;
                        let seg_unit = seg_dir / seg_len;
                        if seg_unit.dot(edge_unit).abs() < 0.999 {
                            return false;
                        }
                        let a = (seg[0] - edge[0]).cross(edge_unit).abs();
                        let b = (seg[1] - edge[0]).cross(edge_unit).abs();
                        if a > 0.02 || b > 0.02 {
                            return false;
                        }
                        let pa = (seg[0] - edge[0]).dot(edge_unit);
                        let pb = (seg[1] - edge[0]).dot(edge_unit);
                        pa.min(pb) <= len + 0.02 && pa.max(pb) >= -0.02
                    })
                })
            {
                return Err(EngineError::Other("That deck edge already has a railing.".to_string()));
            }
        }
    }

    if d.arch.railings.len() >= MAX_RAILINGS {
        return Err(bad("railing", "railing limit reached"));
    }

    let railing = Railing {
        path: pts,
        level: level as u32,
        height,
        style,
        thickness,
        baluster_gap: gap,
        post_spacing,
        inset,
        follows,
        host,
        ..Railing::default()
    };
    let posts: Vec<[f64; 2]> = cadcraft_arch::railing::post_points(&cadcraft_arch::railing::built_path(&railing.path, inset), post_spacing)
        .iter()
        .map(|v| [v.x, v.y])
        .collect();
    let id = d.arch.push_railing(railing);
    d.touch_arch();

    let base_elevation = match host {
        RailingHost::Deck => follows.and_then(|deck| d.arch.room(deck)).and_then(|room| {
            let level_z = d.arch.level(room.level).map_or(0.0, |l| l.elevation);
            room.deck_height.map(|h| level_z + h)
        }),
        _ => {
            let path = d.arch.railing(id).map_or(&[][..], |r| r.path.as_slice());
            d.arch.level(level as u32).map(|l| l.elevation + cadcraft_arch::floor::offset_beside(&d.arch, level as u32, path))
        }
    };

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
        "host": match host {
            RailingHost::Well => "well",
            RailingHost::StairLeft => "stairLeft",
            RailingHost::StairRight => "stairRight",
            RailingHost::Deck => "deck",
        },
        "baseElevation": base_elevation,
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
            displacement: false,
            quoted_names: false,
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if let Input::Enter = i {
            if self.pts.is_empty() {
                return Ok(Step::Continue);
            }
        }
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
    /// success. If the command refuses the path its message is returned, so the
    /// session echoes why, and the tool stays alive at its last point.
    fn close_run(&mut self, s: &mut Session) -> Result<Step> {
        if self.pts.len() < 2 {
            return Ok(Step::Continue);
        }
        let params = self.build_params();
        match s.execute("railing", &params) {
            Ok(_) => Ok(Step::Done),
            Err(e) => {
                self.pts.clear();
                Err(e)
            }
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
    use cadcraft_doc::arch::{RailingStyle, RoomType};
    use cadcraft_doc::{ArchId, Level};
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
    fn railing_over_a_deck_stands_on_the_deck() {
        let mut s = new_session();
        let d = s.doc_mut().unwrap();
        d.arch.levels = vec![Level { index: 0, elevation: 0.0, ..Level::default() }];
        let deck_id = d.arch.push_room(cadcraft_doc::arch::Room {
            id: ArchId(0),
            level: 0,
            room_type: RoomType::Deck,
            polygon: vec![Vec2::new(10.0, 2.0), Vec2::new(14.0, 2.0), Vec2::new(14.0, 4.9), Vec2::new(10.0, 4.9)],
            deck_height: Some(0.9),
            ..cadcraft_doc::arch::Room::default()
        });
        let r = s.execute("railing", &json!({"path": [[10.0, 3.5], [14.0, 3.5]]})).unwrap();
        assert_eq!(r["host"], json!("deck"));
        assert_eq!(r["baseElevation"], json!(0.9));
        let rail = &s.doc().unwrap().arch.railings[0];
        assert_eq!(rail.host, RailingHost::Deck);
        assert_eq!(rail.follows, Some(deck_id));
        assert!(rail.path.iter().all(|p| p.y >= 2.0 - 1e-6 && p.y <= 4.9 + 1e-6));
        assert!(matches!(cadcraft_arch::railing::rail_surface(&s.doc().unwrap().arch, rail), cadcraft_arch::railing::RailSurface::Deck { .. }));
    }

    #[test]
    fn railing_on_an_edge_with_a_railing_is_refused() {
        let mut s = new_session();
        let d = s.doc_mut().unwrap();
        d.arch.levels = vec![Level { index: 0, elevation: 0.0, ..Level::default() }];
        let deck_id = d.arch.push_room(cadcraft_doc::arch::Room {
            id: ArchId(0),
            level: 0,
            room_type: RoomType::Deck,
            polygon: vec![Vec2::new(10.0, 2.0), Vec2::new(14.0, 2.0), Vec2::new(14.0, 4.9), Vec2::new(10.0, 4.9)],
            deck_height: Some(0.9),
            ..cadcraft_doc::arch::Room::default()
        });
        d.arch.push_railing(Railing {
            id: ArchId(0),
            path: vec![Vec2::new(10.0, 2.0), Vec2::new(14.0, 2.0)],
            level: 0,
            host: RailingHost::Deck,
            follows: Some(deck_id),
            auto: true,
            ..Railing::default()
        });
        let err = s.execute("railing", &json!({ "path": [[10.0, 2.01], [14.0, 2.01]] })).err().unwrap();
        assert!(matches!(&err, EngineError::Other(msg) if msg == "That deck edge already has a railing."), "{err}");
        assert_eq!(s.doc().unwrap().arch.railings.len(), 1);
    }

    #[test]
    fn railing_tool_says_why_it_refuses_a_path() {
        let mut s = new_session();
        let d = s.doc_mut().unwrap();
        d.arch.levels = vec![Level { index: 0, elevation: 0.0, ..Level::default() }];
        let deck_id = d.arch.push_room(cadcraft_doc::arch::Room {
            id: ArchId(0),
            level: 0,
            room_type: RoomType::Deck,
            polygon: vec![Vec2::new(10.0, 2.0), Vec2::new(14.0, 2.0), Vec2::new(14.0, 4.9), Vec2::new(10.0, 4.9)],
            deck_height: Some(0.9),
            ..cadcraft_doc::arch::Room::default()
        });
        d.arch.push_railing(Railing {
            id: ArchId(0),
            path: vec![Vec2::new(10.0, 2.0), Vec2::new(14.0, 2.0)],
            level: 0,
            host: RailingHost::Deck,
            follows: Some(deck_id),
            auto: true,
            ..Railing::default()
        });
        s.start("railing").unwrap();
        s.input(Input::Point(Vec2::new(10.0, 2.0))).unwrap();
        s.input(Input::Point(Vec2::new(14.0, 2.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(s.log.last().map(String::as_str), Some("That deck edge already has a railing."));
        assert!(s.running.is_some());
        assert_eq!(s.doc().unwrap().arch.railings.len(), 1);
    }

    #[test]
    fn railing_off_any_deck_is_unchanged() {
        let mut s = new_session();
        let d = s.doc_mut().unwrap();
        d.arch.levels = vec![Level { index: 0, elevation: 0.0, ..Level::default() }];
        d.arch.push_room(cadcraft_doc::arch::Room {
            id: ArchId(0),
            level: 0,
            room_type: RoomType::Deck,
            polygon: vec![Vec2::new(10.0, 2.0), Vec2::new(14.0, 2.0), Vec2::new(14.0, 4.9), Vec2::new(10.0, 4.9)],
            deck_height: Some(0.9),
            ..cadcraft_doc::arch::Room::default()
        });
        let r = s.execute("railing", &json!({ "path": [[14.5, 1.0], [18.0, 1.0]] })).unwrap();
        assert_eq!(r["host"], json!("well"));
        assert_eq!(s.doc().unwrap().arch.railings[0].host, RailingHost::Well);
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

    #[test]
    fn railing_refuses_negative_or_fractional_level() {
        let mut s = new_session();
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels = vec![Level { index: 0, elevation: 0.0, ..Level::default() }, Level { index: 1, elevation: 2.7, ..Level::default() }];
        }
        assert!(s.execute("railing", &json!({ "path": simple_path(), "level": -1 })).is_err());
        assert!(s.execute("railing", &json!({ "path": simple_path(), "level": 1.5 })).is_err());
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
        let r = s.execute("railing", &json!({ "path": simple_path(), "level": 1 })).unwrap();
        assert_eq!(r["id"].as_str().unwrap(), "ra0");
        assert_eq!(s.doc().unwrap().arch.railings[0].level, 1);
    }

    #[test]
    fn railing_partial_path_along_existing_deck_edge_is_allowed() {
        let mut s = new_session();
        let deck_id;
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels = vec![Level { index: 0, elevation: 0.0, ..Level::default() }];
            deck_id = d.arch.push_room(cadcraft_doc::arch::Room {
                id: ArchId(0),
                level: 0,
                room_type: RoomType::Deck,
                polygon: vec![Vec2::new(10.0, 2.0), Vec2::new(14.0, 2.0), Vec2::new(14.0, 4.9), Vec2::new(10.0, 4.9)],
                deck_height: Some(0.9),
                ..cadcraft_doc::arch::Room::default()
            });
            d.arch.push_railing(Railing {
                id: ArchId(0),
                path: vec![Vec2::new(10.0, 2.0), Vec2::new(14.0, 2.0)],
                level: 0,
                host: RailingHost::Deck,
                follows: Some(deck_id),
                auto: true,
                ..Railing::default()
            });
        }
        let r = s.execute("railing", &json!({ "path": [[10.0, 2.0], [12.0, 2.0], [12.0, 4.0]] })).unwrap();
        assert_eq!(r["host"], json!("deck"));
        assert_eq!(r["baseElevation"], json!(0.9));
        let rail = &s.doc().unwrap().arch.railings[1];
        assert_eq!(rail.follows, Some(deck_id));
    }

    /// The deck of `railing_over_a_deck_stands_on_the_deck` (10,2 .. 14,4.9, 0.9 up).
    fn deck_session() -> (Session, cadcraft_doc::ArchId) {
        let mut s = new_session();
        let deck_id;
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels = vec![Level { index: 0, elevation: 0.0, ..Level::default() }];
            deck_id = d.arch.push_room(cadcraft_doc::arch::Room {
                id: ArchId(0),
                level: 0,
                room_type: RoomType::Deck,
                polygon: vec![Vec2::new(10.0, 2.0), Vec2::new(14.0, 2.0), Vec2::new(14.0, 4.9), Vec2::new(10.0, 4.9)],
                deck_height: Some(0.9),
                ..cadcraft_doc::arch::Room::default()
            });
        }
        (s, deck_id)
    }

    #[test]
    fn railing_over_a_deck_with_an_inset_stays_on_the_deck() {
        let (mut s, deck_id) = deck_session();
        let r = s.execute("railing", &json!({ "path": [[10.0, 3.5], [14.0, 3.5]], "inset": 0.2 })).unwrap();
        assert_eq!(r["host"], json!("deck"));
        assert_eq!(r["baseElevation"], json!(0.9));
        let rail = &s.doc().unwrap().arch.railings[0];
        assert_eq!(rail.follows, Some(deck_id));
        // The posts are the path moved 0.2 m left of travel, and the railing still stands on the deck.
        let posts = r["posts"].as_array().unwrap();
        assert!(!posts.is_empty());
        for p in posts {
            assert!((p[1].as_f64().unwrap() - 3.7).abs() < 1e-6, "{p}");
        }
        assert!(matches!(cadcraft_arch::railing::rail_surface(&s.doc().unwrap().arch, rail), cadcraft_arch::railing::RailSurface::Deck { .. }));
    }

    #[test]
    fn railing_partly_off_a_deck_stands_on_the_floor() {
        let (mut s, _deck_id) = deck_session();
        // Only the first point is on the deck, so no deck hosts the whole path.
        let r = s.execute("railing", &json!({ "path": [[10.0, 3.5], [15.0, 3.5]] })).unwrap();
        assert_eq!(r["host"], json!("well"));
        assert_eq!(r["baseElevation"], json!(0.0));
        let rail = &s.doc().unwrap().arch.railings[0];
        assert_eq!(rail.host, RailingHost::Well);
        assert_eq!(rail.follows, None);
    }

    #[test]
    fn railing_explicit_well_host_over_deck_stays_on_floor() {
        let mut s = new_session();
        {
            let d = s.doc_mut().unwrap();
            d.arch.levels = vec![Level { index: 0, elevation: 0.0, ..Level::default() }];
            d.arch.push_room(cadcraft_doc::arch::Room {
                id: ArchId(0),
                level: 0,
                room_type: RoomType::Deck,
                polygon: vec![Vec2::new(10.0, 2.0), Vec2::new(14.0, 2.0), Vec2::new(14.0, 4.9), Vec2::new(10.0, 4.9)],
                deck_height: Some(0.9),
                ..cadcraft_doc::arch::Room::default()
            });
        }
        let r = s.execute("railing", &json!({ "path": [[12.0, 3.5], [13.0, 3.5]], "host": "well" })).unwrap();
        assert_eq!(r["host"], json!("well"));
        assert_eq!(r["baseElevation"], json!(0.0));
        let rail = &s.doc().unwrap().arch.railings[0];
        assert_eq!(rail.host, RailingHost::Well);
        assert_eq!(rail.follows, None);
    }

    #[test]
    fn railing_tool_says_why_for_coincident_points() {
        let mut s = new_session();
        s.start("railing").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let last = s.log.last().map(String::as_str).unwrap_or("");
        assert!(last.contains("coincident"), "expected coincident points message, got: {last}");
        assert!(s.running.is_some(), "tool should stay running after BadParams refusal");
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
    }

    #[test]
    fn railing_tool_stays_alive_after_refusal() {
        let (mut s, _deck_id) = deck_session();
        d_arch_push_auto_railing(&mut s);
        s.start("railing").unwrap();
        // First attempt: refused (edge already has a railing).
        s.input(Input::Point(Vec2::new(10.0, 2.0))).unwrap();
        s.input(Input::Point(Vec2::new(14.0, 2.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(s.log.last().map(String::as_str), Some("That deck edge already has a railing."));
        assert!(s.running.is_some());
        // Continue the same run with a different edge; should succeed.
        s.input(Input::Point(Vec2::new(14.0, 2.0))).unwrap();
        s.input(Input::Point(Vec2::new(14.0, 4.9))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none(), "tool should finish after successful railing");
        assert_eq!(s.doc().unwrap().arch.railings.len(), 2);
    }

    #[test]
    fn railing_tool_enter_with_zero_points_continues_silently() {
        let mut s = new_session();
        s.start("railing").unwrap();
        let log_len_before = s.log.len();
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_some(), "tool should stay running");
        assert_eq!(s.log.len(), log_len_before, "Enter with 0 points should not log anything");
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
    }

    #[test]
    fn railing_tool_click_near_first_refusal_says_why() {
        let (mut s, _deck_id) = deck_session();
        d_arch_push_auto_railing(&mut s);
        s.start("railing").unwrap();
        s.input(Input::Point(Vec2::new(10.0, 2.0))).unwrap();
        s.input(Input::Point(Vec2::new(14.0, 2.0))).unwrap();
        // Click near the first point to close the path; refusal should be echoed.
        s.input(Input::Point(Vec2::new(10.1, 2.0))).unwrap();
        assert_eq!(s.log.last().map(String::as_str), Some("That deck edge already has a railing."));
        assert!(s.running.is_some());
        assert_eq!(s.doc().unwrap().arch.railings.len(), 1);
    }

    /// Push the auto deck railing along (10,2)-(14,2) used by several refusal tests.
    fn d_arch_push_auto_railing(s: &mut Session) {
        let d = s.doc_mut().unwrap();
        let deck_id = d.arch.rooms.iter().find(|r| r.room_type == RoomType::Deck).unwrap().id;
        d.arch.push_railing(Railing {
            id: ArchId(0),
            path: vec![Vec2::new(10.0, 2.0), Vec2::new(14.0, 2.0)],
            level: 0,
            host: RailingHost::Deck,
            follows: Some(deck_id),
            auto: true,
            ..Railing::default()
        });
    }

    #[test]
    fn railing_refuses_path_with_inf() {
        let mut s = new_session();
        let r = s.execute(
            "railing",
            &json!({
                "path": [[0.0, 0.0], [f64::INFINITY, 1.0]],
            }),
        );
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
    }

    #[test]
    fn railing_refuses_negative_thickness() {
        let mut s = new_session();
        let r = s.execute(
            "railing",
            &json!({
                "path": simple_path(),
                "thickness": -0.01,
            }),
        );
        assert!(matches!(r, Err(EngineError::BadParams { cmd: _, msg: _ })));
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
    }

    #[test]
    fn railing_tool_close_keyword_closes() {
        let mut s = new_session();
        s.start("railing").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        s.input(Input::Keyword("Close".to_string())).unwrap();
        assert!(s.running.is_none(), "Close keyword should finish the railing run");
        let d = s.doc().unwrap();
        assert_eq!(d.arch.railings.len(), 1);
        assert_eq!(d.arch.railings[0].height, 0.914);
    }

    #[test]
    fn railing_accepts_closed_path() {
        let mut s = new_session();
        let r = s.execute(
            "railing",
            &json!({
                "path": [[0.0, 0.0], [3.0, 0.0], [3.0, 2.0], [0.0, 2.0], [0.0, 0.0]],
            }),
        );
        assert!(r.is_ok());
        assert_eq!(s.doc().unwrap().arch.railings.len(), 1);
    }

    #[test]
    fn railing_tool_refusal_about_path_too_long() {
        let mut s = new_session();
        s.start("railing").unwrap();
        // Click 513 points (one more than MAX_POINTS).
        for i in 0..513 {
            s.input(Input::Point(Vec2::new(i as f64, 0.0))).unwrap();
        }
        s.input(Input::Enter).unwrap();
        let last = s.log.last().map(String::as_str).unwrap_or("");
        assert!(last.contains("512"), "expected too-many-points message, got: {last}");
        assert!(s.running.is_some(), "tool should stay running after refusal");
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
    }

    #[test]
    fn railing_tool_refusal_for_second_point_coincident_with_first() {
        let mut s = new_session();
        s.start("railing").unwrap();
        // Click the same point twice, then Enter.
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let last = s.log.last().map(String::as_str).unwrap_or("");
        assert!(last.contains("coincident"), "expected coincident points message, got: {last}");
        assert!(s.running.is_some(), "tool should stay running after refusal");
        assert_eq!(s.doc().unwrap().arch.railings.len(), 0);
    }

    #[test]
    fn railing_tool_refusal_message_preserved_across_multiple_refusals() {
        let (mut s, _deck_id) = deck_session();
        d_arch_push_auto_railing(&mut s);
        s.start("railing").unwrap();
        // First refusal: deck edge (10,2)-(14,2) already has a railing.
        s.input(Input::Point(Vec2::new(10.0, 2.0))).unwrap();
        s.input(Input::Point(Vec2::new(14.0, 2.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(s.log.last().map(String::as_str), Some("That deck edge already has a railing."));
        // Second refusal: coincident points.
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let last = s.log.last().map(String::as_str).unwrap_or("");
        assert!(last.contains("coincident"), "expected coincident points message, got: {last}");
        // Both messages should be in the log.
        let has_deck_msg = s.log.iter().any(|l| l == "That deck edge already has a railing.");
        let has_coincident_msg = s.log.iter().any(|l| l.contains("coincident"));
        assert!(has_deck_msg, "deck edge message should be in log");
        assert!(has_coincident_msg, "coincident points message should be in log");
        assert!(s.running.is_some(), "tool should stay running after refusals");
        assert_eq!(s.doc().unwrap().arch.railings.len(), 1);
    }
}
