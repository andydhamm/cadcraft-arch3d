//! Join two windows glass to glass at an outside corner, and take them apart again.

use serde_json::{Value, json};

use cadcraft_arch::corner::{corner_ends, corner_pair, validate_corner};
use cadcraft_doc::arch::{ArchId, WallEnd, opening_label};
use cadcraft_geom::Vec2;

use crate::Session;
use crate::cmd::{CommandSpec, bad};
use crate::grips::{ArchTarget, arch_id_from_handle};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};

const CORNER: &str = "opening.corner";
const UNCORNER: &str = "opening.uncorner";

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CORNER, "Join Windows at a Corner", run_corner)
            .menu(&["Architecture", "Doors and Windows", "Join Windows at a Corner"])
            .params("{ids: [\"o0\", \"o1\"], post: 0.05}")
            .interactive(|_| Ok(Box::new(CornerM::default()))),
        CommandSpec::new(UNCORNER, "Take Corner Windows Apart", run_uncorner)
            .menu(&["Architecture", "Doors and Windows", "Take Corner Windows Apart"])
            .params("{id: \"o0\"}")
            .interactive(|_| Ok(Box::new(UncornerM::default()))),
    ]
}

fn run_corner(s: &mut Session, v: &Value) -> crate::Result<Value> {
    let ids = ids_param(v)?;
    let post = match v.get("post") {
        None | Some(Value::Null) => 0.0,
        Some(Value::Number(n)) => n.as_f64().ok_or_else(|| bad(CORNER, "`post`: give a number of metres"))?,
        Some(_) => return Err(bad(CORNER, "`post`: give a number of metres")),
    };
    if ids[0] == ids[1] {
        return Err(bad(CORNER, "`ids`: give the two windows"));
    }
    let doc = s.doc_mut()?;
    let (ra, rb) = {
        let model = &mut doc.arch;
        let a = model.opening(ids[0]).cloned().ok_or_else(|| bad(CORNER, format!("`ids`: unknown opening `{}`", ids[0])))?;
        let b = model.opening(ids[1]).cloned().ok_or_else(|| bad(CORNER, format!("`ids`: unknown opening `{}`", ids[1])))?;
        for o in [&a, &b] {
            if o.corner.is_some() {
                return Err(bad(CORNER, format!("`ids`: {} is already joined at a corner", opening_label(o.id))));
            }
        }
        validate_corner(model, &a, &b, post).map_err(|e| bad(CORNER, format!("`ids`: {}", e.0)))?;
        let (wall_a, wall_b) = (model.wall(a.host).cloned(), model.wall(b.host).cloned());
        let (Some(wall_a), Some(wall_b)) = (wall_a, wall_b) else {
            return Err(bad(CORNER, "`ids`: a corner window's wall is not there"));
        };
        let Some((end_a, end_b)) = corner_ends(&wall_a, &wall_b) else {
            return Err(bad(CORNER, format!("`ids`: walls w{} and w{} do not meet at a corner", wall_a.id.0, wall_b.id.0)));
        };
        let (ca, cb) = corner_pair(&a, &b, end_a, end_b, post);
        let mut na = a.clone();
        na.corner = Some(Box::new(ca));
        na.offset = match end_a {
            WallEnd::End => wall_a.length() - na.width / 2.0,
            WallEnd::Start => na.width / 2.0,
        };
        let mut nb = b.clone();
        nb.corner = Some(Box::new(cb));
        nb.offset = match end_b {
            WallEnd::End => wall_b.length() - nb.width / 2.0,
            WallEnd::Start => nb.width / 2.0,
        };
        model.remove_opening(a.id);
        model.remove_opening(b.id);
        model.put_opening(na);
        model.put_opening(nb);
        (reply_opening(&model, a.id), reply_opening(&model, b.id))
    };
    doc.touch_arch();
    Ok(json!({"openings": [ra, rb], "post": post}))
}

fn run_uncorner(s: &mut Session, v: &Value) -> crate::Result<Value> {
    let id = id_param(v, UNCORNER)?;
    let doc = s.doc_mut()?;
    let (ra, rb) = {
        let model = &mut doc.arch;
        let Some(o) = model.opening(id).cloned() else {
            return Err(bad(UNCORNER, format!("`id`: unknown opening `{id}`")));
        };
        let Some(other) = o.corner.as_ref().map(|c| c.other) else {
            return Err(bad(UNCORNER, format!("`id`: {} is not a corner window", opening_label(id))));
        };
        if !model.unlink_corner(id) {
            return Err(bad(UNCORNER, format!("`id`: {} is not a corner window", opening_label(id))));
        }
        (reply_opening(model, id), reply_opening(model, other))
    };
    doc.touch_arch();
    Ok(json!({"openings": [ra, rb]}))
}

fn reply_opening(model: &cadcraft_doc::ArchModel, id: ArchId) -> Value {
    match model.opening(id) {
        Some(o) => json!({"opening": opening_label(id), "offset": o.offset, "width": o.width}),
        None => json!({"opening": opening_label(id)}),
    }
}

fn ids_param(v: &Value) -> crate::Result<[ArchId; 2]> {
    let arr = v.get("ids").and_then(Value::as_array).ok_or_else(|| bad(CORNER, "`ids`: give the two windows"))?;
    if arr.len() != 2 {
        return Err(bad(CORNER, "`ids`: give the two windows"));
    }
    Ok([id_value(&arr[0], CORNER)?, id_value(&arr[1], CORNER)?])
}

fn id_param(v: &Value, cmd: &str) -> crate::Result<ArchId> {
    v.get("id").map(|x| id_value(x, cmd)).unwrap_or_else(|| Err(bad(cmd, "`id`: give the corner window")))
}

fn id_value(v: &Value, cmd: &str) -> crate::Result<ArchId> {
    match v {
        Value::Number(n) => n.as_u64().map(|n| ArchId(n as u32)).ok_or_else(|| bad(cmd, format!("unknown opening {v}"))),
        Value::String(s) => {
            let t = s.trim();
            let digits = t.strip_prefix(['o', 'O']).unwrap_or(t).trim();
            digits.parse::<u32>().map(ArchId).map_err(|_| bad(cmd, format!("unknown opening {v}")))
        }
        _ => Err(bad(cmd, format!("unknown opening {v}"))),
    }
}

/// Pick two windows, then a post width (Enter for glass meeting glass).
#[derive(Default)]
struct CornerM {
    first: Option<ArchId>,
    second: Option<ArchId>,
    asked_post: bool,
}

impl Interactive for CornerM {
    fn name(&self) -> &'static str {
        CORNER
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        if self.asked_post {
            return Prompt::new("Post width (Enter for glass meeting glass):", Accept::NUMBER).default("0");
        }
        if self.first.is_none() {
            Prompt::new("Select the first window:", Accept::POINT)
        } else if self.second.is_none() {
            Prompt::new("Select the second window:", Accept::POINT)
        } else {
            Prompt::new("Post width (Enter for glass meeting glass):", Accept::NUMBER).default("0")
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step, crate::EngineError> {
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Pick(handles) => {
                for h in &handles {
                    if let Some(ArchTarget::Opening(id)) = arch_id_from_handle(*h) {
                        self.take(id);
                        return Ok(Step::Continue);
                    }
                }
                Ok(Step::Continue)
            }
            Input::Point(pt) if !self.asked_post => {
                if let Some(id) = pick_opening(s, pt) {
                    self.take(id);
                }
                Ok(Step::Continue)
            }
            Input::Enter if self.first.is_some() && self.second.is_some() => self.join(s, 0.0),
            Input::Text(t) if self.first.is_some() && self.second.is_some() => {
                let Ok(post) = t.trim().parse::<f64>() else { return Ok(Step::Continue) };
                self.join(s, post)
            }
            _ => Ok(Step::Continue),
        }
    }
}

impl CornerM {
    fn take(&mut self, id: ArchId) {
        if self.first.is_none() {
            self.first = Some(id);
        } else if self.second.is_none() && Some(id) != self.first {
            self.second = Some(id);
            self.asked_post = true;
        }
    }

    fn join(&self, s: &mut Session, post: f64) -> Result<Step, crate::EngineError> {
        let (Some(a), Some(b)) = (self.first, self.second) else { return Ok(Step::Continue) };
        s.execute(CORNER, &json!({"ids": [opening_label(a), opening_label(b)], "post": post}))?;
        Ok(Step::Done)
    }
}

#[derive(Default)]
struct UncornerM {
    target: Option<ArchId>,
}

impl Interactive for UncornerM {
    fn name(&self) -> &'static str {
        UNCORNER
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Select a corner window:", Accept::POINT)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step, crate::EngineError> {
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Pick(handles) => {
                for h in &handles {
                    if let Some(ArchTarget::Opening(id)) = arch_id_from_handle(*h) {
                        self.target = Some(id);
                        break;
                    }
                }
                Ok(Step::Continue)
            }
            Input::Point(pt) => {
                self.target = pick_opening(s, pt);
                Ok(Step::Continue)
            }
            Input::Enter => match self.target {
                Some(id) => {
                    s.execute(UNCORNER, &json!({"id": opening_label(id)}))?;
                    Ok(Step::Done)
                }
                None => Ok(Step::Continue),
            },
            _ => Ok(Step::Continue),
        }
    }
}

fn pick_opening(s: &Session, pt: Vec2) -> Option<ArchId> {
    let d = s.doc().ok()?;
    let mut best: Option<(f64, ArchId)> = None;
    for opening in &d.arch.openings {
        let wall = d.arch.wall(opening.host)?;
        let dir = wall.end - wall.start;
        let dir_len = dir.len();
        if dir_len < 1e-9 {
            continue;
        }
        let proj = pt - wall.start;
        let along = proj.x * dir.x + proj.y * dir.y;
        let denom = dir_len * dir_len;
        let center = wall.start + dir * (along / denom);
        let offset = (center - pt).len();
        let along_delta = ((opening.offset + opening.width / 2.0) - (along / dir_len)).abs();
        if offset <= (wall.thickness * 0.65 + 0.25) && along_delta <= opening.width.max(0.6) * 0.75 + 0.25 {
            let score = offset + along_delta;
            if best.map_or(true, |(best_score, _)| score < best_score) {
                best = Some((score, opening.id));
            }
        }
    }
    best.map(|(_, id)| id)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    fn box_b() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2, "height": 2.7})).unwrap();
        s
    }

    fn corner_house() -> Session {
        let mut s = box_b();
        s.execute("window", &json!({"wall": "w0", "offset": 9.0, "width": 1.2, "height": 1.2, "sill": 0.9, "casingSides": "none"})).unwrap();
        s.execute("window", &json!({"wall": "w1", "offset": 2.0, "width": 1.2, "height": 1.2, "sill": 0.9, "casingSides": "none"})).unwrap();
        s
    }

    fn openings(s: &mut Session) -> Vec<Value> {
        s.execute("arch.inspect", &json!({"openings": true})).unwrap()["openings"].as_array().unwrap().clone()
    }

    #[test]
    fn joining_puts_both_windows_at_the_corner() {
        let mut s = corner_house();
        let r = s.execute("opening.corner", &json!({"ids": ["o0", "o1"]})).unwrap();
        assert_eq!(r["post"], 0.0);
        let rows = openings(&mut s);
        assert!((rows[0]["offset"].as_f64().unwrap() - 9.4).abs() < 1e-9, "{rows:?}");
        assert!((rows[1]["offset"].as_f64().unwrap() - 0.6).abs() < 1e-9, "{rows:?}");
        assert!(!rows[0]["corner"].is_null(), "{rows:?}");
    }

    #[test]
    fn uncornering_pulls_both_back_to_the_least_distance() {
        let mut s = corner_house();
        s.execute("opening.corner", &json!({"ids": ["o0", "o1"], "post": 0.05})).unwrap();
        let r = s.execute("opening.uncorner", &json!({"id": "o0"})).unwrap();
        assert_eq!(r["openings"].as_array().unwrap().len(), 2);
        let rows = openings(&mut s);
        assert!(rows.iter().all(|r| r["corner"].is_null()), "{rows:?}");
        // rough half 0.66 + least segment 0.15 from the end
        assert!((rows[0]["offset"].as_f64().unwrap() - (10.0 - 0.15 - 0.66)).abs() < 1e-9, "{rows:?}");
        assert!((rows[1]["offset"].as_f64().unwrap() - 0.81).abs() < 1e-9, "{rows:?}");
    }

    #[test]
    fn deleting_one_window_frees_the_other() {
        let mut s = corner_house();
        s.execute("opening.corner", &json!({"ids": ["o0", "o1"]})).unwrap();
        s.execute("opening.delete", &json!({"id": "o0"})).unwrap();
        let rows = openings(&mut s);
        assert_eq!(rows.len(), 1);
        assert!(rows[0]["corner"].is_null(), "{rows:?}");
        assert!((rows[0]["offset"].as_f64().unwrap() - 0.81).abs() < 1e-9, "{rows:?}");
    }

    #[test]
    fn a_window_joined_to_itself_is_refused() {
        let mut s = corner_house();
        let e = s.execute("opening.corner", &json!({"ids": ["o0", "o0"]})).unwrap_err();
        assert!(e.to_string().contains("two windows"), "{e}");
    }
}
