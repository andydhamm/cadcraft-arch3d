//! `roof.framing`: where the rafters of single roofs, or of single planes of one, differ from the house's, and how the
//! replies say how roofs are framed.

use cadcraft_arch::frame::{Framed, HouseFrame, MemberRole, RoofNote};
use cadcraft_doc::EntityKind;
use cadcraft_doc::arch::{ArchId, ArchModel, PlaneFraming, Roof, RoofFraming, RoofPlane, RoofSystem, TrussKind, roof_label, room_label};
use cadcraft_geom::{Vec2, point_in_polygon};
use serde_json::{Value, json};

use super::frame::{size, spacing};
use super::frame_parts::{choice, ids};
use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

const CMD: &str = "roof.framing";
/// What the whole roof is given, and what a plane of it can have of its own.
const KEYS: [&str; 7] = ["rafterSize", "rafterSpacing", "ridgeSize", "lookouts", "ties", "system", "trussKind"];
const OF_A_PLANE: [&str; 2] = ["rafterSize", "rafterSpacing"];

/// Whether `p` is a slope and not a parapet.
fn is_slope(p: &RoofPlane) -> bool {
    p.is_covering() && p.ring.len() >= 3
}

/// The planes named as `r0p1` under `ids` or `id`, and what is left of the parameters.
fn planes(model: &ArchModel, p: &Value) -> Result<(Vec<(ArchId, usize)>, Value)> {
    let mut rest = p.clone();
    let mut found = Vec::new();
    let mut take = |v: &Value| {
        let id = v.as_str().and_then(super::roofplane::parse_roof_plane_id);
        id.inspect(|id| found.push(*id)).is_some()
    };
    if let Some(map) = rest.as_object_mut() {
        if map.get("id").is_some_and(&mut take) {
            map.remove("id");
        }
        if let Some(Value::Array(list)) = map.get_mut("ids") {
            list.retain(|v| !take(v));
            if list.is_empty() {
                map.remove("ids");
            }
        }
    }
    for (id, k) in &found {
        let there = model.roofs.iter().find(|r| r.id == *id).and_then(|r| r.planes.get(*k));
        if !there.is_some_and(is_slope) {
            return Err(bad(CMD, format!("unknown plane \"{}p{k}\"", roof_label(*id))));
        }
    }
    Ok((found, rest))
}

/// `f` with what `p` says about the plane at `at` alone.
fn of_a_plane(p: &Value, f: &mut RoofFraming, plane: &RoofPlane) -> Result<()> {
    if let Some(key) = KEYS.iter().find(|k| p.get(**k).is_some() && !OF_A_PLANE.contains(k)) {
        return Err(bad(CMD, format!("`{key}` is for the whole roof: give the roof's id")));
    }
    let own = f.planes.iter().position(|q| point_in_polygon(&plane.ring, q.at));
    let mut it = own.map(|k| f.planes.remove(k)).unwrap_or_default();
    size(CMD, p, "rafterSize", &mut it.rafter)?;
    spacing(CMD, p, "rafterSpacing", &mut it.rafter_spacing)?;
    it.at = cadcraft_arch::frame::point_in(plane).ok_or_else(|| bad(CMD, "the plane is too narrow"))?;
    if it != (PlaneFraming { at: it.at, ..Default::default() }) {
        f.planes.push(it);
    }
    Ok(())
}

/// The roof system under `key`: null or "rafters" store None, "trusses" stores Trusses.
fn system(cmd: &str, p: &Value, key: &str, slot: &mut Option<RoofSystem>) -> Result<()> {
    match p.get(key) {
        None => {}
        Some(v) if v.is_null() || v.as_str() == Some("rafters") => *slot = None,
        Some(v) => {
            let text = v.as_str().ok_or_else(|| bad(cmd, format!("`{key}` must be rafters or trusses")))?;
            *slot = Some(RoofSystem::parse(text).ok_or_else(|| bad(cmd, format!("`{key}` must be rafters or trusses")))?);
        }
    }
    Ok(())
}

/// The truss kind under `key`: null or "auto" store None, the others store the kind.
fn truss_kind(cmd: &str, p: &Value, key: &str, slot: &mut Option<TrussKind>) -> Result<()> {
    match p.get(key) {
        None => {}
        Some(v) if v.is_null() || v.as_str() == Some("auto") => *slot = None,
        Some(v) => {
            let text = v.as_str().ok_or_else(|| bad(cmd, format!("`{key}` must be auto, kingPost, fink, howe, scissor or mono")))?;
            *slot = Some(TrussKind::parse(text).ok_or_else(|| bad(cmd, format!("`{key}` must be auto, kingPost, fink, howe, scissor or mono")))?);
        }
    }
    Ok(())
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let model = &s.doc()?.arch;
    let (single, rest) = planes(model, p)?;
    let all = || model.roofs.iter().map(|r| r.id).collect();
    let named = ["ids", "id"].iter().any(|k| rest.get(*k).is_some_and(|v| !v.is_null()));
    let whole = if named || single.is_empty() { ids(CMD, &rest, 'r', all, |id| model.roofs.iter().any(|r| r.id == id))?.0 } else { Vec::new() };
    let mut asked = whole.clone();
    asked.extend(single.iter().map(|s| s.0));
    asked.dedup();
    let mut made = Vec::with_capacity(asked.len());
    for r in model.roofs.iter().filter(|r| asked.contains(&r.id)) {
        let mut f = r.framing.as_deref().cloned().unwrap_or_default();
        if whole.contains(&r.id) {
            size(CMD, p, "rafterSize", &mut f.rafter)?;
            spacing(CMD, p, "rafterSpacing", &mut f.rafter_spacing)?;
            size(CMD, p, "ridgeSize", &mut f.ridge)?;
            choice(CMD, p, "lookouts", "true, false", &mut f.lookouts)?;
            choice(CMD, p, "ties", "true, false", &mut f.ties)?;
            system(CMD, p, "system", &mut f.system)?;
            truss_kind(CMD, p, "trussKind", &mut f.truss_kind)?;
            // As the house in everything, its slopes too.
            if KEYS.iter().all(|k| p.get(*k).is_some_and(Value::is_null)) {
                f.planes.clear();
            }
        }
        for (_, k) in single.iter().filter(|(id, _)| *id == r.id) {
            of_a_plane(p, &mut f, &r.planes[*k])?;
        }
        f.check().map_err(|e| bad(CMD, e))?;
        made.push((r.id, (f != RoofFraming::default()).then(|| Box::new(f))));
    }
    let doc = s.doc_mut()?;
    for (id, framing) in made {
        if let Some(r) = doc.arch.roofs.iter_mut().find(|r| r.id == id) {
            r.framing = framing;
        }
    }
    doc.touch_arch();
    let model = &doc.arch;
    let frame = HouseFrame::make(model, None);
    let rows: Vec<Value> = model.roofs.iter().filter(|r| asked.contains(&r.id)).map(|r| roof_row(model, &frame, r)).collect();
    let about = |n: &RoofNote| n.of.framed == Framed::Roof && asked.contains(&n.of.id);
    Ok(json!({ "roofs": rows, "notes": notes(&frame, about) }))
}

/// How `r` is framed, under the names it is set with: as its frame has it, else its own values and the house's.
fn roof_row(model: &ArchModel, frame: &HouseFrame, r: &Roof) -> Value {
    let layout = model.frame.clone().unwrap_or_default().layout();
    let own = r.framing.as_deref().cloned().unwrap_or_default();
    let there = |planes: &[usize], role: MemberRole| {
        let members = frame.roof_in(r.id, planes);
        members.iter().find(|m| m.key.role == role).map(|m| m.size.to_string())
    };
    let every: Vec<usize> = (0..r.planes.len()).collect();
    let of_plane = |(k, p): (usize, &RoofPlane)| {
        let it = own.planes.iter().rev().find(|q| point_in_polygon(&p.ring, q.at))?;
        let usual = own.rafter.as_ref().unwrap_or(&layout.rafter);
        Some(json!({
            "id": format!("{}p{k}", roof_label(r.id)),
            "rafterSize": there(&[k], MemberRole::Rafter).unwrap_or_else(|| it.rafter.as_ref().unwrap_or(usual).to_string()),
            "rafterSpacing": it.rafter_spacing.or(own.rafter_spacing).unwrap_or(layout.rafter_spacing),
        }))
    };
    let planes: Vec<Value> = r.planes.iter().enumerate().filter_map(of_plane).collect();
    let truss_ids: std::collections::BTreeSet<String> =
        frame.roof_in(r.id, &every).iter().filter_map(|m| m.truss.as_ref().map(|t| t.to_string())).collect();
    let trusses = truss_ids.len();
    json!({
        "id": roof_label(r.id),
        "rafterSize": frame.usual_rafter(r).unwrap_or(own.rafter.as_ref().unwrap_or(&layout.rafter)).to_string(),
        "rafterSpacing": own.rafter_spacing.unwrap_or(layout.rafter_spacing),
        "ridgeSize": there(&every, MemberRole::Ridge).or(own.ridge.map(|s| s.to_string())),
        "lookouts": own.lookouts.unwrap_or(true),
        "ties": own.ties.unwrap_or(true),
        "system": if own.system == Some(RoofSystem::Trusses) { "trusses" } else { "rafters" },
        "trussKind": own.truss_kind.map_or("auto", |k| k.key()),
        "trusses": trusses,
        "planes": planes,
    })
}

/// The roofs that differ from the house.
pub(super) fn own_rows(model: &ArchModel, frame: &HouseFrame) -> Vec<Value> {
    model.roofs.iter().filter(|r| r.framing.is_some()).map(|r| roof_row(model, frame, r)).collect()
}

/// What there is to say about the roofs and the ceilings under them.
pub(super) fn notes(frame: &HouseFrame, about: impl Fn(&RoofNote) -> bool) -> Vec<Value> {
    let one = |n: &RoofNote| match n.of.framed {
        Framed::Ceiling => json!({ "id": room_label(n.of.id), "of": "ceiling", "note": n.text }),
        Framed::Dormer => json!({ "id": cadcraft_doc::arch::dormer_label(n.of.id), "of": "dormer", "note": n.text }),
        _ => json!({ "id": roof_label(n.of.id), "of": "roof", "note": n.text }),
    };
    frame.roof_notes().filter(|n| about(n)).map(one).collect()
}

/// What a click of the tool sets on the roof under it.
fn words() -> [(&'static str, &'static str, Value); 7] {
    [
        ("Lookouts", "lookouts", json!(true)),
        ("NOLookouts", "lookouts", json!(false)),
        ("Ties", "ties", json!(true)),
        ("NOTies", "ties", json!(false)),
        ("TRusses", "system", json!("trusses")),
        ("RAfters", "system", json!("rafters")),
        ("House", "", Value::Null),
    ]
}

/// Says that what a tool has set shows once the house has a frame.
pub(super) fn say_without_a_frame(s: &mut Session) {
    let bare = s.doc().is_ok_and(|d| cadcraft_arch::frame::settings(&d.arch).is_none());
    let text = "The house has no frame yet: Framing turns it on.";
    if bare && s.log.last().is_none_or(|l| l != text) {
        s.echo(text);
    }
}

/// The tool: choose a setting, then pick roofs.
struct RoofsM {
    chosen: usize,
    picked: usize,
}

/// The roof over `p` on the shown level, else the highest one there.
pub(super) fn under(model: &ArchModel, p: Vec2) -> Option<&Roof> {
    let level = model.plan_level.unwrap_or(0);
    let over = |r: &&Roof| r.planes.iter().any(|q| is_slope(q) && point_in_polygon(&q.ring, p));
    let all = || model.roofs.iter().filter(over);
    all().find(|r| r.level == level).or_else(|| all().max_by_key(|r| r.level))
}

impl Interactive for RoofsM {
    fn name(&self) -> &'static str {
        CMD
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let message = if self.picked == 0 { "Pick a roof" } else { "Pick the next roof, or press Enter to end" };
        let w = words();
        let keywords: Vec<&str> = w.iter().map(|w| w.0).collect();
        Prompt::new(message, Accept::POINT).kw(&keywords).default(w[self.chosen].0.to_string())
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let i = match i {
            Input::Text(t) if t.trim().is_empty() => Input::Enter,
            Input::Text(t) => self.prompt(s).match_keyword(&t).map_or(Input::Text(t), Input::Keyword),
            other => other,
        };
        match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter => return Ok(Step::Done),
            Input::Keyword(k) => {
                let w = words();
                let chosen = w.iter().position(|w| w.0.eq_ignore_ascii_case(&k));
                self.chosen = chosen.ok_or_else(|| EngineError::Other("Choose one of the listed settings.".into()))?;
            }
            Input::Point(p) if p.is_finite() => {
                let id = under(&s.doc()?.arch, p).ok_or_else(|| EngineError::Other("No roof is there. Pick again.".into()))?.id;
                let mut params = json!({ "ids": [roof_label(id)] });
                let w = words();
                match &w[self.chosen] {
                    (_, key, Value::Null) => KEYS.iter().for_each(|k| params[*k] = Value::Null),
                    (_, key, value) => params[key] = value.clone(),
                }
                s.execute(CMD, &params).map_err(|e| match e {
                    EngineError::BadParams { msg, .. } => EngineError::Other(msg),
                    other => other,
                })?;
                say_without_a_frame(s);
                self.picked += 1;
            }
            _ => {}
        }
        Ok(Step::Continue)
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let Ok(d) = s.doc() else { return Vec::new() };
        let Some(r) = Some(cursor).filter(|c| c.is_finite()).and_then(|c| under(&d.arch, c)) else { return Vec::new() };
        r.planes.iter().filter(|p| is_slope(p)).flat_map(|p| super::framing::outline_preview(&p.ring)).collect()
    }
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD, "Roof Framing", run)
            .menu(&["Architecture", "Roof and Ceilings", "Roof Framing"])
            .interactive(|_| Ok(Box::new(RoofsM { chosen: 0, picked: 0 }))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A gable roof over one room, with a frame.
    fn house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true, "height": 2.4 })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute("room.edit", &json!({ "id": "r0", "ceilingHeight": 2.4 })).unwrap();
        s.execute("roofauto", &json!({ "style": "gable", "pitch": 6, "overhang": 0.4, "thickness": 0.25 })).unwrap();
        s.execute("framing", &json!({ "enabled": true })).unwrap();
        s
    }

    fn sizes(s: &Session, role: &str) -> std::collections::BTreeSet<String> {
        let frame = HouseFrame::make(&s.doc().unwrap().arch, None);
        frame.roof(ArchId(0)).unwrap().iter().filter(|m| m.key.role.word() == role).map(|m| m.size.to_string()).collect()
    }

    fn set(words: &[&str]) -> std::collections::BTreeSet<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn a_roof_is_framed_as_asked_and_null_goes_back_to_the_house() {
        let mut s = house();
        let bare = s.doc().unwrap().arch.clone();
        let usual = s.execute(CMD, &json!({ "ids": ["r0"] })).unwrap()["roofs"][0].clone();
        assert_eq!((&usual["rafterSize"], &usual["ridgeSize"], &usual["lookouts"]), (&json!("2x8"), &json!("2x10"), &json!(true)));
        let own = json!({ "ids": ["r0"], "rafterSize": "2x6", "rafterSpacing": 0.4, "ridgeSize": "2x12", "lookouts": false, "ties": false, "system": "rafters", "trussKind": "auto" });
        let r = s.execute(CMD, &own).unwrap();
        for key in KEYS {
            assert_eq!(r["roofs"][0][key], own[key], "{key}: {r}");
        }
        assert_eq!((sizes(&s, "rafter"), sizes(&s, "ridge"), sizes(&s, "lookout")), (set(&["2x6"]), set(&["2x12"]), set(&[])));
        let listed = s.execute("arch.inspect", &json!({ "framing": true })).unwrap();
        assert_eq!(listed["framing"]["roofFraming"], r["roofs"]);
        let mut none = json!({ "ids": "all" });
        KEYS.iter().for_each(|k| none[*k] = Value::Null);
        s.execute(CMD, &none).unwrap();
        assert_eq!(s.doc().unwrap().arch, bare, "nothing of its own is stored");
    }

    #[test]
    fn one_slope_has_rafters_of_its_own_and_keeps_them_when_the_roof_is_made_again() {
        let mut s = house();
        let r = s.execute(CMD, &json!({ "id": "r0p1", "rafterSize": "2x6" })).unwrap();
        assert_eq!(r["roofs"][0]["planes"], json!([{ "id": "r0p1", "rafterSize": "2x6", "rafterSpacing": 0.6096 }]), "{r}");
        assert_eq!(sizes(&s, "rafter"), set(&["2x6", "2x8"]));
        s.execute("roof.edit", &json!({ "id": "r0", "pitch": 8 })).unwrap();
        assert_eq!(sizes(&s, "rafter"), set(&["2x6", "2x8"]));
        s.execute(CMD, &json!({ "id": "r0p1", "rafterSize": null })).unwrap();
        assert!(s.doc().unwrap().arch.roofs[0].framing.is_none());
    }

    /// The slope of the first roof over the wall `w`.
    fn over(s: &Session, w: u32) -> Option<String> {
        let r = &s.doc().unwrap().arch.roofs[0];
        r.planes.iter().position(|p| p.eave_wall == Some(ArchId(w))).map(|k| format!("r0p{k}"))
    }

    #[test]
    fn what_is_set_for_a_slope_stays_over_its_wall_when_the_roof_is_made_again() {
        for (wall, makes) in [
            (2, json!({ "style": "hip" })),
            (0, json!({ "style": "hip" })),
            (2, json!({ "style": "gambrel" })),
            (0, json!({ "style": "shed", "lowWall": "w0" })),
        ] {
            let mut s = house();
            let id = over(&s, wall).unwrap();
            s.execute(CMD, &json!({ "id": id, "rafterSize": "2x6" })).unwrap();
            let mut edit = makes.clone();
            edit["id"] = json!("r0");
            let r = s.execute("roof.edit", &edit).unwrap();
            let now = over(&s, wall).unwrap();
            let row = s.execute(CMD, &json!({ "ids": ["r0"] })).unwrap()["roofs"][0].clone();
            assert_eq!((&row["planes"][0]["id"], &row["planes"][0]["rafterSize"]), (&json!(now), &json!("2x6")), "{makes}: {row}");
            assert_eq!(row["planes"].as_array().unwrap().len(), 1, "{makes}");
            assert!(!r.to_string().contains("rafters of its own"), "{r}");
        }
        // The walls move so far that the place the slope was picked at is under another slope.
        let mut s = house();
        let id = over(&s, 2).unwrap();
        s.execute(CMD, &json!({ "id": id, "rafterSize": "2x6" })).unwrap();
        s.execute("arch.wall.move", &json!({ "id": "w2", "distance": 5 })).unwrap();
        let row = s.execute(CMD, &json!({ "ids": ["r0"] })).unwrap()["roofs"][0].clone();
        assert_eq!(row["planes"][0]["id"], json!(over(&s, 2).unwrap()), "{row}");
    }

    #[test]
    fn a_copy_of_a_house_has_what_is_set_for_the_slopes_of_the_first() {
        let mut s = house();
        let id = over(&s, 2).unwrap();
        s.execute(CMD, &json!({ "id": id, "rafterSize": "2x6" })).unwrap();
        let m = &s.doc().unwrap().arch;
        let of = |kind: &str, id: ArchId| cadcraft_doc::arch::object_handle(kind, id).unwrap().hex();
        let walls = m.walls.iter().map(|w| of("wall", w.id));
        let all: Vec<String> = walls.chain(m.rooms.iter().map(|r| of("room", r.id))).chain([of("roof", ArchId(0))]).collect();
        s.execute("copy", &json!({ "handles": all, "delta": [20, 0] })).unwrap();
        let row = s.execute(CMD, &json!({ "ids": ["r0"] })).unwrap()["roofs"][0].clone();
        let planes = row["planes"].as_array().unwrap();
        assert!(planes.len() == 2 && planes.iter().all(|p| p["rafterSize"] == "2x6"), "{row}");
        let back = |p: &RoofPlane| p.base_edge[1] > 3.0 && p.base_edge[3] > 3.0;
        for p in planes {
            let k: usize = p["id"].as_str().unwrap().trim_start_matches("r0p").parse().unwrap();
            assert!(back(&s.doc().unwrap().arch.roofs[0].planes[k]), "{p}");
        }
    }

    #[test]
    fn what_was_set_for_a_slope_that_is_gone_is_dropped_and_the_reply_says_so() {
        let mut s = house();
        let id = over(&s, 2).unwrap();
        s.execute(CMD, &json!({ "id": id, "rafterSize": "2x6" })).unwrap();
        let r = s.execute("roof.edit", &json!({ "id": "r0", "style": "shed", "lowWall": "w0" })).unwrap();
        assert!(r["warnings"].to_string().contains("a slope with rafters of its own is gone"), "{r}");
        assert!(s.doc().unwrap().arch.roofs[0].framing.is_none());

        let mut s = house();
        s.execute("roof.edit", &json!({ "id": "r0", "style": "hip" })).unwrap();
        let id = over(&s, 1).unwrap();
        s.execute(CMD, &json!({ "id": id, "rafterSize": "2x6" })).unwrap();
        let r = s.execute("roofauto", &json!({ "style": "gable", "pitch": 6, "overhang": 0.4, "thickness": 0.25 })).unwrap();
        assert!(r["warnings"].to_string().contains("a slope with rafters of its own is gone"), "{r}");
    }

    #[test]
    fn what_cannot_be_is_refused_and_changes_nothing() {
        let mut s = house();
        let before = s.doc().unwrap().arch.clone();
        for (p, says) in [
            (json!({ "ties": false }), "ids"),
            (json!({ "ids": ["r7"], "ties": false }), "r7"),
            (json!({ "ids": ["r0p9"], "rafterSize": "2x6" }), "r0p9"),
            (json!({ "ids": ["r0p0"], "ties": false }), "whole roof"),
            (json!({ "ids": ["r0"], "rafterSize": "2x7" }), "rafterSize"),
            (json!({ "ids": ["r0"], "rafterSpacing": 0 }), "rafterSpacing"),
            (json!({ "ids": ["r0"], "lookouts": "yes" }), "lookouts"),
        ] {
            let e = s.execute(CMD, &p).unwrap_err().to_string();
            assert!(e.contains(says), "{p}: {e}");
            assert_eq!(s.doc().unwrap().arch, before, "{p}");
        }
    }

    #[test]
    fn a_click_sets_what_is_chosen_on_the_roof_under_it() {
        let mut s = house();
        s.start(CMD).unwrap();
        s.input(Input::Keyword("NOLookouts".into())).unwrap();
        s.input(Input::Point(Vec2::new(2.0, 2.0))).unwrap();
        assert!(s.input(Input::Point(Vec2::new(90.0, 2.0))).is_err() || s.current_prompt().is_some());
        let own = |s: &Session| s.doc().unwrap().arch.roofs[0].framing.as_deref().cloned();
        assert_eq!(own(&s).and_then(|f| f.lookouts), Some(false));
        s.input(Input::Text("House".into())).unwrap();
        s.input(Input::Point(Vec2::new(2.0, 2.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(own(&s).is_none());
    }

    #[test]
    fn the_reply_names_the_rafters_that_are_there_and_the_tool_takes_everything_back() {
        let mut s = house();
        let r = s.execute(CMD, &json!({ "ids": ["r0"], "rafterSize": "2x12" })).unwrap();
        assert_eq!(r["roofs"][0]["rafterSize"], "2x10", "{r}");
        assert!(r["notes"].to_string().contains("2x12 does not fit"), "{r}");
        s.execute(CMD, &json!({ "id": "r0p1", "rafterSize": "2x4" })).unwrap();
        s.start(CMD).unwrap();
        s.input(Input::Text("House".into())).unwrap();
        s.input(Input::Point(Vec2::new(2.0, 2.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.doc().unwrap().arch.roofs[0].framing.is_none(), "its slopes too");
        assert!(!s.log.iter().any(|l| l.contains("no frame yet")));
        s.execute("framing", &json!({ "enabled": false })).unwrap();
        s.start(CMD).unwrap();
        s.input(Input::Point(Vec2::new(2.0, 2.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(s.log.iter().filter(|l| l.contains("no frame yet")).count(), 1);
    }

    #[test]
    fn a_roof_says_what_it_leaves_out() {
        let mut s = house();
        s.execute("roof.edit", &json!({ "id": "r0", "thickness": 0.08 })).unwrap();
        let r = s.execute("framing", &json!({ "enabled": true })).unwrap();
        let said = |n: &Value| n["id"] == "r0" && n["of"] == "roof" && n["note"].as_str().is_some_and(|t| t.contains("too thin"));
        assert!(r["notes"].as_array().unwrap().iter().any(said), "{r}");
    }

    #[test]
    fn trusses_are_turned_on_and_off_and_undone() {
        let mut s = house();
        let bare = s.doc().unwrap().arch.clone();
        let r = s.execute(CMD, &json!({ "ids": ["r0"], "system": "trusses" })).unwrap();
        assert_eq!(r["roofs"][0]["system"], "trusses");
        assert!(s.doc().unwrap().arch.roofs[0].framing.is_some());
        s.execute(CMD, &json!({ "ids": ["r0"], "system": "rafters" })).unwrap();
        assert!(s.doc().unwrap().arch.roofs[0].framing.is_none());
        // One step back for each of the two.
        s.execute("undo", &json!({})).unwrap();
        assert!(s.doc().unwrap().arch.roofs[0].framing.is_some());
        s.execute("undo", &json!({})).unwrap();
        assert!(s.doc().unwrap().arch == bare);
    }

    #[test]
    fn the_reply_says_what_was_asked_and_how_many_stand() {
        let mut s = house();
        let r = s.execute(CMD, &json!({ "ids": ["r0"], "system": "trusses", "trussKind": "fink" })).unwrap();
        let row = &r["roofs"][0];
        assert_eq!(row["system"], "trusses");
        assert_eq!(row["trussKind"], "fink");
        assert!(row["trusses"].as_u64() > Some(0));
    }

    #[test]
    fn the_list_gathers_the_pieces_of_a_truss() {
        let mut s = house();
        s.execute(CMD, &json!({ "ids": ["r0"], "system": "trusses" })).unwrap();
        let r = s.execute("arch.inspect", &json!({ "framing": true, "members": true })).unwrap();
        let trusses = r["framing"]["trusses"].as_array().unwrap();
        assert!(!trusses.is_empty());
        let first = &trusses[0];
        assert!(first["id"].as_str().unwrap().starts_with("r0/truss@"));
        assert_eq!(first["roof"], "r0");
        // The numbers of the truss itself, not of an example.
        let is = |key: &str, want: f64| assert!((first[key].as_f64().unwrap() - want).abs() < 2e-3, "{key} is not {want}: {first}");
        // Walls and ceiling at 2.4, 6 m between the middles of the walls, 6 in 12, rafters 2x8.
        let up = 0.184 * 0.5f64.hypot(1.0);
        is("span", 6.2 - 2.0 * 0.047);
        is("pitch", 6.0);
        is("foot", 2.4);
        is("heel", 0.5 * 0.047 + up);
        is("peak", 2.4 + 0.5 * 3.1 + up);
        assert_eq!(first["kind"], "fink");
        let listed = r["framing"]["memberList"].as_array().unwrap().iter().filter(|m| m["truss"] == first["id"]).count();
        assert!(listed == first["pieces"].as_array().unwrap().len() && listed >= 7, "{first}");
    }

    #[test]
    fn a_wrong_kind_is_refused_by_name() {
        let mut s = house();
        let e = s.execute(CMD, &json!({ "ids": ["r0"], "system": "beams" })).unwrap_err().to_string();
        assert!(e.contains("system"), "{e}");
        let e = s.execute(CMD, &json!({ "ids": ["r0"], "trussKind": "scottish" })).unwrap_err().to_string();
        assert!(e.contains("trussKind"), "{e}");
    }

    /// Joists over the ceiling of a room, where a roof lies over it.
    #[test]
    fn a_room_under_a_roof_has_ceiling_joists_of_its_own() {
        let mut s = house();
        let ask = |s: &mut Session, p: Value| s.execute("room.framing", &p);
        let r = ask(&mut s, json!({ "ids": ["r0"], "ceilingJoistDirection": 180, "ceilingJoistSize": "2x8", "ceilingJoistSpacing": 0.5 })).unwrap();
        let row = &r["rooms"][0];
        assert_eq!((&row["ceilingJoistDirection"], &row["ceilingJoistSize"], &row["ceilingJoistSpacing"]), (&json!(0.0), &json!("2x8"), &json!(0.5)));
        let none = json!({ "ids": ["r0"], "ceilingJoistDirection": null, "ceilingJoistSize": null, "ceilingJoistSpacing": null });
        ask(&mut s, none).unwrap();
        assert!(s.doc().unwrap().arch.rooms[0].framing.is_none());
        // A vaulted room has none.
        s.execute("room.edit", &json!({ "id": "r0", "flatCeiling": false })).unwrap();
        let e = ask(&mut s, json!({ "ids": ["r0"], "ceilingJoistSize": "2x8" })).unwrap_err().to_string();
        assert!(e.contains("underside of the roof"), "{e}");
    }
}
