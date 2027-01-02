//! `member`, `member.edit`, `member.delete` and `framing.reset` by mouse.
//!
//! A click only names a piece and a place: what changes the house is the command of the same name, so that its reply,
//! its refusals and its undo step are the command's own.

use cadcraft_arch::frame::{Edited, Framed, Host, HouseFrame, Member, MemberKey, part_word, settings};
use cadcraft_arch::plan::framing::{FrameParts, piece_at};
use cadcraft_arch3d::views::framing::{along_drawn, face_drawn, piece_drawn};
use cadcraft_doc::arch::{ArchId, ArchModel};
use cadcraft_doc::{Drawing, EntityKind};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::framing::outline_preview;
use super::member::{ADD, DELETE, EDIT, RESET, offset_way};
use super::trim::Pick;
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

const NO_FRAME: &str = "The house has no frame yet: Framing turns it on";
const NO_PIECE: &str = "There is no piece here. Pick again.";

fn say(text: impl Into<String>) -> EngineError {
    EngineError::Other(text.into())
}

/// The piece of the frame drawn at `p`, in the open plan or in the drawing of a wall's frame, and that drawing.
pub fn piece_under(d: &Drawing, house: &HouseFrame, p: Vec2, reach: f64) -> Option<(MemberKey, Option<ArchId>)> {
    if let Some((view, piece)) = piece_drawn(&d.arch, house, p, reach) {
        return piece.map(|key| (key, Some(view)));
    }
    let parts = FrameParts::of_open(&d.arch, |name| d.layer(name).is_some_and(|l| l.on && !l.frozen));
    piece_at(&d.arch, house, d.arch.plan_level, parts, p, reach).map(|key| (key, None))
}

/// Whether the pieces of `host` can be changed one by one: there is an object that keeps the changes.
pub fn keeps_changes(host: Host) -> bool {
    !matches!(host.framed, Framed::Level | Framed::Dormer)
}

fn reach(s: &Session) -> f64 {
    s.pixel_size() * s.settings.pickbox.max(1.0) * 1.5
}

/// The tool in a house without a frame, where there is nothing to pick: it says so, and whatever comes next ends it.
struct Frameless(&'static str);

impl Interactive for Frameless {
    fn name(&self) -> &'static str {
        self.0
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new(NO_FRAME, Accept::POINT)
    }

    fn input(&mut self, _s: &mut Session, i: Input) -> Result<Step> {
        Ok(if matches!(i, Input::Cancel) { Step::Cancel } else { Step::Done })
    }
}

/// Runs the command, and says a refusal without the lead that names its parameters.
fn run(s: &mut Session, command: &str, params: &Value) -> Result<()> {
    s.execute(command, params).map(|_| ()).map_err(|e| match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    })
}

/// A piece that was picked, where it was laid out and where it is now.
struct Picked {
    /// What an offset counts from: where it was laid out, or where a piece added by hand is.
    laid: Member,
    now: Member,
    /// The drawing of a wall's frame it was picked in; `None` in the plan.
    view: Option<ArchId>,
}

impl Picked {
    fn id(&self) -> String {
        self.now.key.to_string()
    }

    /// How far from where `m` lies the point `p` puts it; `None` for an upright piece of a roof.
    fn way_to(&self, model: &ArchModel, m: &Member, p: Vec2) -> Option<f64> {
        match self.view {
            Some(id) => along_drawn(model, model.views.iter().find(|v| v.id == id)?, m, p),
            None => offset_way(model, m).map(|way| (p - m.board.middle()).dot(way)),
        }
    }
}

/// `member`, `member.edit` and `member.delete`: pick a piece, then say what happens to it, and on to the next.
struct MemberTool {
    command: &'static str,
    picked: Option<Picked>,
    /// The size is asked for.
    sizing: bool,
}

impl MemberTool {
    fn pick(&mut self, s: &Session, p: Vec2) -> Result<()> {
        let d = s.doc()?;
        let house = HouseFrame::make(&d.arch, None);
        let (key, view) = piece_under(d, &house, p, reach(s)).ok_or_else(|| say(NO_PIECE))?;
        if !keeps_changes(key.host) {
            return Err(say(format!("The pieces of {} cannot be changed one by one. Pick again.", key.host.label())));
        }
        let now = house.members().find(|m| m.key == key).cloned().ok_or_else(|| say(NO_PIECE))?;
        let laid = house.laid_out(&key).cloned().unwrap_or_else(|| now.clone());
        self.picked = Some(Picked { laid, now, view });
        Ok(())
    }

    /// The point `p` was clicked for the picked piece: it goes there, or with `member` another like it.
    fn put(&mut self, s: &mut Session, p: Vec2) -> Result<()> {
        let Some(picked) = &self.picked else { return Ok(()) };
        let model = &s.doc()?.arch;
        let no_side = || say(format!("{} is upright and has no side to move to.", picked.id()));
        if self.command != ADD {
            let by = picked.way_to(model, &picked.laid, p).ok_or_else(no_side)?;
            run(s, EDIT, &json!({ "id": picked.id(), "offset": by }))?;
        } else {
            let (key, m) = (picked.now.key, &picked.now);
            let at = match model.wall(key.host.id).filter(|_| key.host.framed == Framed::Wall) {
                Some(w) => {
                    let along = (m.board.middle() - w.start).dot((w.end - w.start).normalized());
                    json!(along + picked.way_to(model, m, p).ok_or_else(no_side)?)
                }
                None => json!([p.x, p.y]),
            };
            let mut params = json!({ "on": key.host.label(), "role": part_word(key.host.framed, key.role), "at": at });
            if m.size != picked.laid.size || m.edited == Some(Edited::Added) {
                params["size"] = json!(m.size.to_string());
            }
            run(s, ADD, &params)?;
        }
        self.picked = None;
        Ok(())
    }

    fn keyword(&mut self, s: &mut Session, word: &str) -> Result<()> {
        let Some(picked) = &self.picked else { return Err(say("Pick a piece first.")) };
        let id = json!(picked.id());
        match word.to_ascii_lowercase().as_str() {
            "size" => {
                self.sizing = true;
                return Ok(());
            }
            "delete" => run(s, DELETE, &json!({ "id": id }))?,
            // All that was changed about a piece added by hand is that it is there.
            "reset" if picked.now.edited == Some(Edited::Added) => run(s, DELETE, &json!({ "id": id }))?,
            "reset" => run(s, EDIT, &json!({ "id": id, "offset": 0.0, "size": null }))?,
            _ => return Err(say("Choose Size, Delete or Reset.")),
        }
        self.picked = None;
        Ok(())
    }
}

impl Interactive for MemberTool {
    fn name(&self) -> &'static str {
        self.command
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let Some(picked) = &self.picked else {
            return Prompt::new("Pick a piece in a framing plan or in the drawing of a wall's frame", Accept::POINT);
        };
        let id = picked.id();
        if self.sizing {
            return Prompt::new(format!("Size of {id}, such as 2x4"), Accept::TEXT).default(picked.now.size.to_string());
        }
        let ask = if self.command == ADD { format!("Put another {id} at a point") } else { format!("Move {id} to a point") };
        let prompt = Prompt::new(ask, Accept::POINT).kw(&["Size", "Delete", "Reset"]);
        if self.command == DELETE { prompt.default("Delete".to_string()) } else { prompt }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let i = match i {
            Input::Text(t) if t.trim().is_empty() => Input::Enter,
            Input::Text(t) if !self.sizing => self.prompt(s).match_keyword(&t).map_or(Input::Text(t), Input::Keyword),
            other => other,
        };
        match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Text(t) if self.sizing => {
                let Some(picked) = &self.picked else { return Ok(Step::Done) };
                run(s, EDIT, &json!({ "id": picked.id(), "size": t.trim() }))?;
                (self.picked, self.sizing) = (None, false);
            }
            Input::Enter if self.sizing => self.sizing = false,
            Input::Enter if self.picked.is_some() && self.command == DELETE => self.keyword(s, "delete")?,
            Input::Enter => return Ok(Step::Done),
            Input::Keyword(k) => self.keyword(s, &k)?,
            Input::Point(p) if p.is_finite() && !self.sizing => match self.picked {
                Some(_) => self.put(s, p)?,
                None => self.pick(s, p)?,
            },
            Input::Text(_) if self.picked.is_some() => return Err(say("Click a point, or choose Size, Delete or Reset.")),
            Input::Text(_) => return Err(say(NO_PIECE)),
            _ => {}
        }
        Ok(Step::Continue)
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let (Some(picked), Ok(d)) = (&self.picked, s.doc()) else { return Vec::new() };
        if self.sizing || !cursor.is_finite() {
            return Vec::new();
        }
        let (model, m) = (&d.arch, &picked.now);
        let Some(by) = picked.way_to(model, m, cursor) else { return outline_preview(&m.board.ring) };
        let (ring, shift) = match picked.view {
            Some(id) => {
                let Some(view) = model.views.iter().find(|v| v.id == id) else { return Vec::new() };
                // On the sheet a piece moves along it alone, to where the pointer is.
                let ring = face_drawn(model, view, m).unwrap_or_default();
                let along = |p| along_drawn(model, view, m, p).unwrap_or_default();
                let to_the_right = if along(cursor + Vec2::new(1.0, 0.0)) < along(cursor) { -by } else { by };
                (ring, Vec2::new(to_the_right, 0.0))
            }
            None => (m.board.ring.clone(), offset_way(model, m).unwrap_or(Vec2::ZERO) * by),
        };
        outline_preview(&ring.into_iter().map(|p| p + shift).collect::<Vec<_>>())
    }
}

/// `framing.reset`: the changes of a wall, a room or a roof go back, or Enter first for those of the whole house.
#[derive(Default)]
struct ResetM {
    picked: usize,
}

/// What a click at `p` takes the changes back from: the object of the piece there, else the wall, the room or the roof
/// there, the first of them that has changes.
fn changed_at(s: &Session, p: Vec2) -> Result<Host> {
    let d = s.doc()?;
    let (model, house) = (&d.arch, HouseFrame::make(&d.arch, None));
    let piece = piece_under(d, &house, p, reach(s)).map(|(key, _)| key.host);
    let wall = Pick::Wall.under(model, p).map(|id| Host::new(Framed::Wall, id));
    let room = Pick::Room.under(model, p).map(|id| Host::new(Framed::Floor, id));
    let roof = super::frame_roofs::under(model, p).map(|r| Host::new(Framed::Roof, r.id));
    let there: Vec<Host> = [piece, wall, room, roof].into_iter().flatten().collect();
    if there.is_empty() {
        return Err(say("There is no wall, room or roof here. Pick again."));
    }
    let changed = there.into_iter().find(|h| super::member::changes(model, *h) > 0);
    changed.ok_or_else(|| say("Nothing here was changed by hand. Pick again."))
}

/// The parameters of `framing.reset` for `host` alone: a room and a roof can have the same label.
pub fn reset_params(host: Host) -> Value {
    let of = match host.framed {
        Framed::Wall => "wall",
        Framed::Roof => "roof",
        _ => "room",
    };
    json!({ "ids": [host.label()], "of": of })
}

impl Interactive for ResetM {
    fn name(&self) -> &'static str {
        RESET
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        let all = "Pick a wall, a room or a roof, or press Enter for all";
        Prompt::new(if self.picked == 0 { all } else { "Pick the next wall, room or roof" }, Accept::POINT)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Text(t) if !t.trim().is_empty() => return Err(say("Pick a wall, a room or a roof.")),
            Input::Enter | Input::Text(_) => {
                if self.picked == 0 {
                    run(s, RESET, &json!({ "ids": "all" }))?;
                }
                return Ok(Step::Done);
            }
            Input::Point(p) if p.is_finite() => {
                let host = changed_at(s, p)?;
                run(s, RESET, &reset_params(host))?;
                self.picked += 1;
            }
            _ => {}
        }
        Ok(Step::Continue)
    }
}

pub(super) fn start(s: &Session, command: &'static str) -> Result<Box<dyn Interactive>> {
    if settings(&s.doc()?.arch).is_none() {
        return Ok(Box::new(Frameless(command)));
    }
    Ok(if command == RESET { Box::new(ResetM::default()) } else { Box::new(MemberTool { command, picked: None, sizing: false }) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 6 x 4 m with a window in w0, a gable roof and a frame that the plan shows.
    fn house() -> Session {
        let mut s = Session::new();
        let wall = json!({ "points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": true, "thickness": 0.2, "exterior": true, "height": 2.7 });
        for (id, p) in [
            ("wall", wall),
            ("window", json!({ "wall": "w0", "offset": 3.0, "width": 1.2, "height": 1.2, "sill": 0.9 })),
            ("roomdetect", json!({})),
            ("roofauto", json!({ "style": "gable", "pitch": 6, "overhang": 0.4, "thickness": 0.25 })),
            ("framing", json!({ "enabled": true })),
        ] {
            s.execute(id, &p).unwrap();
        }
        show(&mut s, &["walls"]);
        s
    }

    /// Turns on the layers of the named parts, and those alone.
    fn show(s: &mut Session, parts: &[&str]) {
        use cadcraft_arch::plan::framing::layer_of;
        let doc = s.doc_mut().unwrap();
        for (part, framed) in [("walls", Framed::Wall), ("floors", Framed::Floor), ("ceilings", Framed::Ceiling), ("roofs", Framed::Roof)] {
            doc.ensure_layer(layer_of(framed));
            doc.layers.iter_mut().filter(|l| l.name == layer_of(framed)).for_each(|l| l.on = parts.contains(&part));
        }
    }

    fn members(s: &Session) -> Vec<Member> {
        HouseFrame::make(&s.doc().unwrap().arch, None).members().cloned().collect()
    }

    fn find(s: &Session, id: &str) -> Option<Member> {
        members(s).into_iter().find(|m| m.key.to_string() == id)
    }

    /// A stud of `w0` away from its ends.
    fn stud(s: &Session) -> (String, Vec2) {
        let m = members(s).into_iter().filter(|m| m.key.to_string().starts_with("w0/stud@")).nth(2).unwrap();
        (m.key.to_string(), m.board.middle())
    }

    fn message(s: &Session) -> String {
        s.current_prompt().map(|p| p.message).unwrap_or_default()
    }

    fn click(s: &mut Session, p: Vec2) {
        s.input(Input::Point(p)).unwrap();
    }

    /// What the command line says to an input the tool refuses.
    fn refused(s: &mut Session, i: Input) -> String {
        let before = s.log.len();
        s.input(i).unwrap();
        s.log[before..].join("\n")
    }

    const PICK: &str = "Pick a piece in a framing plan or in the drawing of a wall's frame";

    #[test]
    fn a_stud_is_picked_and_moved_by_two_clicks() {
        let mut s = house();
        let (id, at) = stud(&s);
        let count = members(&s).len();
        s.start(EDIT).unwrap();
        assert_eq!(message(&s), PICK);
        click(&mut s, at);
        assert_eq!(s.current_prompt().unwrap().display(), format!("Move {id} to a point or [Size/Delete/Reset]:"));
        // The height of the click says nothing: it goes along its wall.
        click(&mut s, at + Vec2::new(0.1, 0.4));
        assert_eq!(message(&s), PICK, "on to the next piece");
        let now = find(&s, &id).unwrap().board.middle();
        assert!((now - at - Vec2::new(0.1, 0.0)).len() < 1e-9, "{now:?}");
        // Again, from where it is now: the offset still counts from where it was laid out.
        click(&mut s, now);
        click(&mut s, at + Vec2::new(0.15, 0.0));
        assert!((find(&s, &id).unwrap().board.middle().x - at.x - 0.15).abs() < 1e-9);
        assert_eq!(members(&s).len(), count);
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        s.execute("undo", &json!({})).unwrap();
        assert!(find(&s, &id).unwrap().board.middle().x < at.x + 0.15 - 1e-3, "undo takes it back");
    }

    #[test]
    fn a_stud_is_moved_in_the_drawing_of_its_wall_from_both_sides() {
        // w2 runs to the west: its drawing and the plan differ in what is left and right.
        for wall in ["w0", "w2"] {
            for look in [[0.0, 1.0], [0.0, -1.0]] {
                let mut s = house();
                show(&mut s, &[]);
                s.execute("framing.walls", &json!({ "ids": [wall] })).unwrap();
                s.doc_mut().unwrap().arch.views[0].look = look;
                s.doc_mut().unwrap().touch_arch();
                super::super::views::refresh_views(&mut s);
                let m = members(&s).into_iter().filter(|m| m.key.to_string().starts_with(&format!("{wall}/stud@"))).nth(2).unwrap();
                let id = m.key.to_string();
                let middle = |s: &Session| {
                    let model = &s.doc().unwrap().arch;
                    let ring = face_drawn(model, &model.views[0], &find(s, &id).unwrap()).unwrap();
                    ring.iter().fold(Vec2::ZERO, |a, b| a + *b) * (1.0 / ring.len() as f64)
                };
                let at = middle(&s);
                s.start(EDIT).unwrap();
                click(&mut s, at);
                assert!(message(&s).contains(&id), "{wall} {look:?}: {}", message(&s));
                let to = at + Vec2::new(0.1, 0.3);
                let shown = s.running.as_ref().unwrap().machine.preview(&s, to);
                let left = |kinds: &[EntityKind]| {
                    let x = |k: &EntityKind| if let EntityKind::Line(l) = k { l.a.x } else { f64::INFINITY };
                    kinds.iter().map(x).fold(f64::INFINITY, f64::min)
                };
                let half = m.size.width / 2.0;
                assert!((left(&shown) - (at.x + 0.1 - half)).abs() < 1e-6, "{wall} {look:?}: the outline is under the pointer");
                click(&mut s, to);
                let moved = find(&s, &id).unwrap().board.middle().dist(m.board.middle());
                assert!((moved - 0.1).abs() < 1e-6, "{wall} {look:?}: {moved}");
                assert!((middle(&s).x - at.x - 0.1).abs() < 0.02, "{wall} {look:?}: it stands where it was clicked");
            }
        }
    }

    #[test]
    fn the_keywords_size_delete_and_reset_do_what_they_say() {
        let mut s = house();
        let bare = s.doc().unwrap().arch.clone();
        let (id, at) = stud(&s);
        let laid = find(&s, &id).unwrap();
        s.start(EDIT).unwrap();
        click(&mut s, at);
        s.input(Input::Text("s".into())).unwrap();
        assert_eq!(message(&s), format!("Size of {id}, such as 2x4"));
        assert!(refused(&mut s, Input::Text("0x0".into())).contains("`size`"));
        assert_eq!(message(&s), format!("Size of {id}, such as 2x4"), "a wrong size is asked for again");
        s.input(Input::Text("2x10".into())).unwrap();
        assert_eq!(find(&s, &id).unwrap().size.to_string(), "2x10");
        click(&mut s, at);
        s.input(Input::Keyword("Reset".into())).unwrap();
        assert_eq!(find(&s, &id).unwrap(), laid);
        assert_eq!(s.doc().unwrap().arch.walls, bare.walls, "nothing is stored any more");
        click(&mut s, at);
        s.input(Input::Keyword("Delete".into())).unwrap();
        assert!(find(&s, &id).is_none());
        assert_eq!(message(&s), PICK);
        s.input(Input::Enter).unwrap();
        // Delete Framing Piece offers what it is named after.
        s.execute(RESET, &json!({ "ids": "all" })).unwrap();
        s.start(DELETE).unwrap();
        click(&mut s, at);
        assert_eq!(s.current_prompt().unwrap().default.as_deref(), Some("Delete"));
        s.input(Input::Enter).unwrap();
        assert!(find(&s, &id).is_none());
    }

    #[test]
    fn another_piece_is_added_like_the_one_picked() {
        let mut s = house();
        let (_, at) = stud(&s);
        let count = members(&s).len();
        s.start(ADD).unwrap();
        click(&mut s, at);
        click(&mut s, at + Vec2::new(0.13, 0.0));
        let added = find(&s, "w0/stud@added0").unwrap();
        assert!((added.board.middle().x - at.x - 0.13).abs() < 1e-9);
        // Taking back an added piece takes it out.
        click(&mut s, added.board.middle());
        s.input(Input::Keyword("Reset".into())).unwrap();
        assert!(find(&s, "w0/stud@added0").is_none() && members(&s).len() == count);
        s.input(Input::Enter).unwrap();
        show(&mut s, &["roofs"]);
        let rafter = members(&s).into_iter().filter(|m| m.key.to_string().starts_with("r0/rafter@")).nth(4).unwrap();
        s.start(ADD).unwrap();
        click(&mut s, rafter.board.middle());
        assert!(message(&s).contains("r0/rafter@"), "{}", message(&s));
        click(&mut s, rafter.board.middle() + Vec2::new(0.2, 0.0));
        assert!(find(&s, "r0/rafter@added0").is_some());
    }

    #[test]
    fn a_click_where_no_piece_is_says_so_and_the_tool_goes_on() {
        let mut s = house();
        s.start(EDIT).unwrap();
        for p in [Vec2::new(40.0, 40.0), Vec2::new(3.0, 2.0)] {
            assert!(refused(&mut s, Input::Point(p)).contains(NO_PIECE));
            assert_eq!(message(&s), PICK);
        }
        assert!(refused(&mut s, Input::Keyword("Delete".into())).contains("Pick a piece first."));
        // What the command refuses is said, and the piece stays picked.
        let (id, at) = stud(&s);
        click(&mut s, at);
        let e = refused(&mut s, Input::Point(Vec2::new(60.0, 0.0)));
        assert!(e.contains("would stand outside w0"), "{e}");
        assert!(message(&s).contains(&id));
        // The layers of the frame are off in an ordinary plan: nothing is drawn to be picked.
        s.cancel();
        show(&mut s, &[]);
        s.start(EDIT).unwrap();
        assert!(refused(&mut s, Input::Point(at)).contains(NO_PIECE));
    }

    #[test]
    fn a_house_without_a_frame_says_why_and_ends() {
        let mut s = house();
        s.execute("framing", &json!({ "enabled": false })).unwrap();
        for tool in [ADD, EDIT, DELETE, RESET] {
            s.start(tool).unwrap();
            assert_eq!(message(&s), NO_FRAME, "{tool}");
            click(&mut s, Vec2::new(1.0, 0.0));
            assert!(s.current_prompt().is_none(), "{tool} ends");
        }
    }

    #[test]
    fn a_click_takes_the_changes_of_one_object_back_and_enter_those_of_all() {
        let mut s = house();
        show(&mut s, &[]);
        let first = |s: &Session, start: &str| members(s).iter().map(|m| m.key.to_string()).filter(|id| id.starts_with(start)).nth(4).unwrap();
        let (joist, rafter, post) = (first(&s, "r0/joist@"), first(&s, "r0/rafter@"), first(&s, "w0/stud@"));
        let change = |s: &mut Session| {
            for id in [&joist, &rafter, &post] {
                s.execute(EDIT, &json!({ "id": id, "size": "2x12" })).unwrap();
            }
        };
        let changed = |s: &Session| -> Vec<String> {
            let all = [&joist, &rafter, &post].into_iter().filter(|id| find(s, id).unwrap().edited.is_some());
            all.cloned().collect()
        };
        change(&mut s);
        s.start(RESET).unwrap();
        assert_eq!(message(&s), "Pick a wall, a room or a roof, or press Enter for all");
        // The room r0 and the roof r0 lie over one another: each click takes back one of them.
        let inside = Vec2::new(3.0, 1.5);
        click(&mut s, inside);
        assert_eq!(changed(&s), [rafter.clone(), post.clone()]);
        click(&mut s, inside);
        assert_eq!(changed(&s), [post.clone()]);
        assert!(refused(&mut s, Input::Point(inside)).contains("Nothing here was changed"));
        click(&mut s, Vec2::new(3.0, 0.0));
        assert!(changed(&s).is_empty());
        s.input(Input::Enter).unwrap();
        change(&mut s);
        s.start(RESET).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(changed(&s).is_empty() && s.current_prompt().is_none());
    }
}
