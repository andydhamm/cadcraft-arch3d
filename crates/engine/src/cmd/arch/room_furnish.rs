//! Ready-made rooms (phase 45): `room.furnish` puts a set of furniture, cabinets and fixtures into a room.
//!
//! Where the pieces go is `cadcraft_arch::room_sets`'s to find; they are placed with the ordinary commands, so that they
//! are cabinets, fixtures and furnishings like all others, with one undo step for the whole room.

use std::fmt::Write as _;

use serde_json::{Map, Value, json};

use cadcraft_arch::casework::{cabinet_defaults, fixture_defaults};
use cadcraft_arch::room_sets::{Asked, Fit, Piece, PiecePlace, PieceSize, RoomSet, Taken, fit, set, sets};
use cadcraft_doc::arch::{CabinetKind, FixtureKind, FixtureShape, Placement, Room, room_label};
use cadcraft_doc::{ArchModel, Drawing};
use cadcraft_geom::{Vec2, point_in_polygon};

use crate::Session;
use crate::cmd::{CommandSpec, bad, run_within};
use crate::error::{EngineError, Result};
use crate::library::packs;
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};

const CMD: &str = "room.furnish";
/// Thickness of the piece of counter over a dishwasher, as the cabinets' own, metres.
const COUNTER: f64 = 0.038;
/// Underside of that counter: the top of a base cabinet, metres.
const COUNTER_AT: f64 = 0.876;
/// The words the tool offers first, with the type of set each stands for.
const KINDS: [(&str, &str); 5] = [("Kitchen", "kitchen"), ("Bath", "bath"), ("Bedroom", "bedroom"), ("Living", "living"), ("Office", "office")];

/// Command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD, "Furnish Room", run_furnish)
            .menu(&["Architecture", "Rooms and Levels", "Furnish Room"])
            .interactive(|_| Ok(Box::new(FurnishM::default()))),
        CommandSpec::new("room.furnish.list", "List Furnished Rooms", run_list).noundo(),
    ]
}

fn present<'a>(p: &'a Value, key: &str) -> Option<&'a Value> {
    p.get(key).filter(|v| !v.is_null())
}

fn flag(p: &Value, key: &str) -> Result<Option<bool>> {
    present(p, key).map(|v| v.as_bool().ok_or_else(|| bad(CMD, format!("`{key}` must be true or false")))).transpose()
}

fn run_list(_s: &mut Session, _p: &Value) -> Result<Value> {
    let row = |s: &RoomSet| {
        let pieces: Vec<&str> = s.pieces.iter().map(|p| p.name.as_str()).collect();
        json!({ "id": s.id, "name": s.name, "type": s.kind, "size": s.size, "door": s.door, "pieces": pieces })
    };
    Ok(json!({ "sets": sets().iter().map(row).collect::<Vec<_>>() }))
}

/// A piece's size, or why there is none.
fn solid(s: &mut Session, p: &Piece) -> std::result::Result<PieceSize, String> {
    let own = match p.what.split_once(':') {
        Some(("cabinet", kind)) => {
            let kind = match kind {
                "base" => CabinetKind::Base,
                "wall" => CabinetKind::Wall,
                "tall" => CabinetKind::Tall,
                _ => return Err(format!("no kind of cabinet is called {kind}")),
            };
            let c = cabinet_defaults(kind);
            let top = if kind == CabinetKind::Base { c.counter_thickness } else { 0.0 };
            let height = p.height.unwrap_or(c.height) + top;
            return Ok(PieceSize::new(p.width.unwrap_or(c.width), p.depth.unwrap_or(c.depth), height, p.elevation.unwrap_or(c.elevation)));
        }
        Some(("fixture", kind)) => {
            let kind = fixture_kind(kind).ok_or_else(|| format!("no fixture is called {kind}"))?;
            let f = fixture_defaults(kind);
            PieceSize::new(f.width, f.depth, f.height, f.elevation)
        }
        Some(("item", id)) => {
            let item = packs::item_of(s, id).ok_or_else(|| format!("the library has no {id}"))?;
            let (_, [width, depth, height]) = s.library.symbol_and_size(&item).map_err(|e| e.to_string())?;
            PieceSize::new(width, depth, height, item.elevation.unwrap_or(0.0))
        }
        _ if p.what == "countertop" => PieceSize::new(0.6, 0.625, COUNTER, COUNTER_AT),
        _ => return Err(format!("nobody knows what {} is", p.what)),
    };
    Ok(PieceSize::new(
        p.width.unwrap_or(own.width),
        p.depth.unwrap_or(own.depth),
        p.height.unwrap_or(own.height),
        p.elevation.unwrap_or(own.elevation),
    ))
}

fn fixture_kind(name: &str) -> Option<FixtureKind> {
    super::casework::FIXTURE_KINDS.iter().find(|(n, _)| *n == name).map(|(_, k)| *k)
}

/// Something that stands on the floor of a room or hangs on its walls.
struct Standing {
    /// The command that deletes it, `None` for what `replace` leaves alone.
    cmd: Option<&'static str>,
    label: String,
    taken: Taken,
    /// Whether its middle is in the room: what only reaches in from the next one is in the way, and stays.
    inside: bool,
}

/// What `replace` never takes: the machines a house runs on.
const SERVICES: [FixtureKind; 8] = [
    FixtureKind::WaterHeater,
    FixtureKind::WaterHeaterTankless,
    FixtureKind::Furnace,
    FixtureKind::AirHandler,
    FixtureKind::HeatPump,
    FixtureKind::WaterSoftener,
    FixtureKind::SumpPump,
    FixtureKind::ElectricalPanel,
];
/// Half the width a floor lamp takes, metres.
const LAMP: f64 = 0.18;

/// What stands in a room or reaches into it.
fn standing(m: &ArchModel, room: &Room) -> Vec<Standing> {
    let mut out = Vec::new();
    let near = |ring: &[Vec2]| {
        let meets = |of: fn(&Vec2) -> f64| {
            let span = |r: &[Vec2]| r.iter().map(of).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
            let ((a, b), (c, d)) = (span(ring), span(&room.polygon));
            a < d && b > c
        };
        meets(|p| p.x) && meets(|p| p.y)
    };
    let mut push = |cmd: Option<&'static str>, label: String, outline: Vec<Vec2>, band: [f64; 2], name: &str| {
        let middle = outline.iter().fold(Vec2::ZERO, |a, b| a + *b) * (1.0 / outline.len().max(1) as f64);
        if near(&outline) {
            let inside = point_in_polygon(&room.polygon, middle);
            out.push(Standing { cmd, taken: Taken { outline, band, what: format!("the {name} {label}") }, label, inside });
        }
    };
    for l in m.lights.iter().filter(|l| l.level == room.level && l.shape == FixtureShape::FloorLamp) {
        let ring = [(-LAMP, -LAMP), (LAMP, -LAMP), (LAMP, LAMP), (-LAMP, LAMP)].map(|(x, y)| l.position + Vec2::new(x, y));
        push(None, cadcraft_doc::arch::light_label(l.id), ring.to_vec(), [0.0, cadcraft_doc::arch::DEFAULT_FLOOR_LAMP_HEIGHT], "floor lamp");
    }
    for r in m.railings.iter().filter(|r| r.level == room.level) {
        for (a, b) in r.path.iter().zip(r.path.iter().skip(1)) {
            let side = (*b - *a).normalized().perp();
            let (n, shift) = (side * (r.thickness.max(0.02) / 2.0), side * r.inset);
            let ring = vec![*a + shift - n, *b + shift - n, *b + shift + n, *a + shift + n];
            push(None, cadcraft_doc::arch::railing_label(r.id), ring, [0.0, r.height], "railing");
        }
    }
    let mut add = |cmd: &'static str, label: String, name: &str, spot: PiecePlace| {
        push(Some(cmd), label, spot.outline().to_vec(), [spot.solid.elevation, spot.solid.elevation + spot.solid.height], name);
    };
    let ray = |deg: f64| Vec2::new(deg.to_radians().cos(), deg.to_radians().sin());
    for f in m.furnishings.iter().filter(|f| f.level == room.level && !f.on_terrain && f.placement != Placement::Ceiling) {
        let facing = ray(f.rotation - 90.0);
        let solid = PieceSize::new(f.size[0], f.size[1], f.size[2], f.elevation);
        let back = Vec2::new(f.at[0], f.at[1]) - facing * (solid.depth / 2.0);
        add("furnishing.delete", cadcraft_doc::arch::furnishing_label(f.id), &f.name.to_lowercase(), PiecePlace::new(0, solid, back, facing));
    }
    for f in m.fixtures.iter().filter(|f| f.level == room.level) {
        let spot = PiecePlace::new(0, PieceSize::new(f.width, f.depth, f.height, f.elevation), f.position, ray(f.rotation + 90.0));
        if !SERVICES.contains(&f.kind) {
            add("fixture.delete", cadcraft_doc::arch::fixture_label(f.id), "fixture", spot);
        }
    }
    for c in m.cabinets.iter().filter(|c| c.level == room.level) {
        let spot =
            PiecePlace::new(0, PieceSize::new(c.width, c.depth, c.height + c.counter_thickness, c.elevation), c.position, ray(c.rotation + 90.0));
        add("cabinet.delete", cadcraft_doc::arch::cabinet_label(c.id), "cabinet", spot);
    }
    for f in m.fixtures.iter().filter(|f| f.level == room.level && SERVICES.contains(&f.kind)) {
        let spot = PiecePlace::new(0, PieceSize::new(f.width, f.depth, f.height, f.elevation), f.position, ray(f.rotation + 90.0));
        push(None, cadcraft_doc::arch::fixture_label(f.id), spot.outline().to_vec(), [f.elevation, f.elevation + f.height], "fixture");
    }
    out
}

/// Counters without cabinets under them that are in a room, by label.
fn counters(m: &ArchModel, room: &Room) -> Vec<String> {
    let middle = |p: &[Vec2]| p.iter().fold(Vec2::ZERO, |a, b| a + *b) * (1.0 / p.len().max(1) as f64);
    let there = |c: &&cadcraft_doc::arch::Countertop| c.level == room.level && point_in_polygon(&room.polygon, middle(&c.polygon));
    m.countertops.iter().filter(there).map(|c| cadcraft_doc::arch::countertop_label(c.id)).collect()
}

/// The counters in a room as what is in the way, down to the floor, in triangles: a counter goes around corners.
fn tops(m: &ArchModel, room: &Room) -> Vec<Taken> {
    let ids = counters(m, room);
    let mut out = Vec::new();
    for c in m.countertops.iter().filter(|c| ids.contains(&cadcraft_doc::arch::countertop_label(c.id))) {
        for t in cadcraft_arch3d::planar::region_triangles(&c.polygon, &[]) {
            let what = format!("the counter {}", cadcraft_doc::arch::countertop_label(c.id));
            out.push(Taken { outline: t.to_vec(), band: [0.0, c.top], what });
        }
    }
    out
}

/// The ceiling over a place, above the floor of the room: that of a slope where the room is under one, a tray's border and a soffit
/// where they hang lower.
fn height_of<'a>(d: &'a Drawing, room: &'a Room) -> impl Fn(Vec2) -> f64 + 'a {
    let level = d.arch.level(room.level);
    let elevation = level.map_or(0.0, |l| l.elevation);
    let raised = cadcraft_arch::floor::room_floor(&d.arch, room) - elevation;
    let usual = cadcraft_arch::area::effective_ceiling(room, level).filter(|h| h.is_finite()).unwrap_or(f64::INFINITY);
    move |p| {
        let over = cadcraft_arch::ceiling::finished_ceiling_in(&d.arch, room, p).map_or(usual, |z| z - elevation);
        let soffit = cadcraft_arch::ceiling::soffit::bottom_at(&d.arch, room.level, p).map_or(f64::INFINITY, |z| z - elevation);
        over.min(soffit) - raised
    }
}

fn run_furnish(s: &mut Session, p: &Value) -> Result<Value> {
    super::sheets::guarded(s, |s| furnish(s, p))
}

fn furnish(s: &mut Session, p: &Value) -> Result<Value> {
    let ids = || sets().iter().map(|s| s.id.as_str()).collect::<Vec<_>>().join(", ");
    let name = present(p, "set").and_then(Value::as_str).ok_or_else(|| bad(CMD, format!("`set` is required, one of {}", ids())))?;
    let set = set(name).ok_or_else(|| bad(CMD, format!("no furnished room is called `{name}`; there are {}", ids())))?;
    let asked = present(p, "room").and_then(Value::as_str).ok_or_else(|| bad(CMD, "`room` (such as \"r0\", or the room's name) is required"))?;
    let turn = match present(p, "turn") {
        None => None,
        Some(v) => {
            let quarter = v.as_f64().map(|t| t / 90.0).filter(|q| q.fract() == 0.0 && (0.0..4.0).contains(q));
            Some(quarter.ok_or_else(|| bad(CMD, "`turn` must be 0, 90, 180 or 270"))? as u32)
        }
    };
    let mut ask = Asked { turn, ..Asked::default() };
    ask.mirrored = flag(p, "mirrored")?;
    let replace = flag(p, "replace")?.unwrap_or(false);
    let level = present(p, "level").map(|v| super::level_ref::level_named(CMD, "level", &s.doc()?.arch, v)).transpose()?;
    let room = super::views::find_room(CMD, &s.doc()?.arch, asked, level)?.clone();
    s.library.sync_io();

    let mut removed = Vec::new();
    if replace {
        for Standing { cmd, label: id, .. } in standing(&s.doc()?.arch, &room).into_iter().filter(|x| x.inside) {
            let Some(cmd) = cmd else { continue };
            // What stood on a cabinet has gone with it.
            if standing(&s.doc()?.arch, &room).iter().any(|x| x.label == id) {
                run_within(s, cmd, &json!({ "id": id }))?;
                removed.push(id);
            }
        }
        for id in counters(&s.doc()?.arch, &room) {
            run_within(s, "countertop.delete", &json!({ "id": id }))?;
            removed.push(id);
        }
    }
    // A piece without a size has none in the plan either: it is left out at once.
    let mut sizes = Vec::new();
    for piece in &set.pieces {
        sizes.push(solid(s, piece));
    }
    let known: Vec<Piece> = set.pieces.iter().zip(&sizes).filter(|(_, x)| x.is_ok()).map(|(p, _)| p.clone()).collect();
    let solids: Vec<PieceSize> = sizes.iter().filter_map(|x| x.as_ref().ok().copied()).collect();
    let unknown = set.pieces.iter().zip(&sizes).filter_map(|(p, x)| x.as_ref().err().map(|e| (p.name.clone(), e.clone())));
    let mut left_out: Vec<(String, String)> = unknown.collect();
    if let Some((p, Err(why))) = set.pieces.iter().zip(&sizes).find(|(p, x)| p.main && x.is_err()) {
        return Err(bad(CMD, format!("{} can't be placed: {} ({why})", set.name, p.name)));
    }
    let set = RoomSet { pieces: known, ..set.clone() };

    let d = s.doc()?;
    let there = standing(&d.arch, &room);
    let label = room_label(room.id);
    let mut there: Vec<Taken> = there.into_iter().map(|x| x.taken).collect();
    there.extend(tops(&d.arch, &room));
    let into = |there: Vec<Taken>| fit(&d.arch, &room, &set, &solids, &height_of(d, &room), there, ask);
    // Whether it is the furniture that leaves no room: without it more would find a place.
    let bare = if there.is_empty() { 0 } else { into(Vec::new()).map_or(0, |f| f.placed.len()) };
    let full = bare > 0;
    let fit = into(there).map_err(|why| {
        let hint = if full { ". The room has furniture: `replace` takes it away first" } else { "" };
        bad(CMD, format!("{} does not go into room {label}: {why}{hint}", set.name))
    })?;
    if bare > fit.placed.len() && fit.placed.len() * 4 < set.pieces.len() * 3 {
        let (some, all) = (fit.placed.len(), set.pieces.len());
        let why =
            format!("room {label} is too full of furniture: only {some} of {all} pieces find a place. `replace` takes the furniture away first");
        return Err(bad(CMD, why));
    }
    let mut placed = Vec::new();
    for spot in &fit.placed {
        let Some(piece) = set.pieces.get(spot.piece) else { continue };
        if let Some(host) = piece.needs.as_ref().filter(|n| left_out.iter().any(|(name, _)| name == *n)) {
            left_out.push((piece.name.clone(), format!("there is no {host}")));
            continue;
        }
        match put(s, piece, spot, room.level) {
            Ok(id) => placed.push(json!({ "name": piece.name, "id": id })),
            Err(e) if piece.main => return Err(e),
            Err(e) => left_out.push((piece.name.clone(), super::sheets::retry(e).to_string())),
        }
    }
    left_out.extend(fit.left_out.iter().map(|(i, why)| (set.pieces.get(*i).map(|p| p.name.clone()).unwrap_or_default(), why.clone())));
    let said = says(&set, &fit, placed.len(), &left_out);
    s.echo(said);
    let left: Vec<Value> = left_out.iter().map(|(name, why)| json!({ "name": name, "why": why })).collect();
    Ok(json!({
        "room": label, "set": set.id, "turn": fit.turn * 90, "mirrored": fit.mirrored,
        "size": fit.size, "part": fit.part, "placed": placed, "leftOut": left, "removed": removed,
    }))
}

/// What the tool tells a person.
fn says(set: &RoomSet, fit: &Fit, placed: usize, left_out: &[(String, String)]) -> String {
    let mut out = format!("{}: {placed} pieces placed.", set.name);
    if fit.part {
        let _ = write!(out, " They are in the largest rectangle of the room, {:.2} by {:.2} m.", fit.size[0], fit.size[1]);
    }
    for (name, why) in left_out {
        let _ = write!(out, " Left out: {name} ({why}).");
    }
    out
}

/// Place one piece with its command; the label of what is made.
fn put(s: &mut Session, p: &Piece, spot: &PiecePlace, level: u32) -> Result<String> {
    let deg = |v: Vec2| (v.y.atan2(v.x).to_degrees() + 360.0) % 360.0;
    let x = spot.solid;
    let (cmd, params) = match p.what.split_once(':') {
        Some((cmd @ ("cabinet" | "fixture"), kind)) => {
            let mut q: Map<String, Value> = p.with.clone();
            let height = if cmd == "cabinet" && kind == "base" { x.height - cabinet_defaults(CabinetKind::Base).counter_thickness } else { x.height };
            q.insert("kind".into(), json!(kind));
            q.insert("at".into(), json!([spot.back.x, spot.back.y]));
            q.insert("rotation".into(), json!(deg(spot.facing) - 90.0));
            for (key, v) in [("width", x.width), ("depth", x.depth), ("height", height), ("elevation", x.elevation)] {
                q.insert(key.into(), json!(v));
            }
            q.insert("level".into(), json!(level));
            (cmd, Value::Object(q))
        }
        Some(("item", id)) => {
            let at = spot.center();
            let mut q = json!({ "item": id, "at": [at.x, at.y], "rotation": (deg(spot.facing) + 90.0) % 360.0, "level": level, "size": [x.width, x.depth, x.height] });
            if x.elevation > 0.0 {
                q["elevation"] = json!(x.elevation);
            }
            ("library.place", q)
        }
        _ => {
            let ring: Vec<[f64; 2]> = spot.outline().iter().map(|v| [v.x, v.y]).collect();
            ("countertop", json!({ "polygon": ring, "top": x.elevation + x.height, "thickness": x.height, "level": level }))
        }
    };
    let r = run_within(s, cmd, &params)?;
    let id = ["id", "furnishing", "cabinet", "fixture", "countertop"].iter().find_map(|k| r.get(*k).and_then(Value::as_str));
    let first = || ["cabinets", "fixtures"].iter().find_map(|k| r.get(*k)?.get(0)?.as_str());
    Ok(id.or_else(first).unwrap_or_default().to_string())
}

/// Interactive `room.furnish`: choose a kind of room and one of its sets, then click a room.
#[derive(Default)]
struct FurnishM {
    kind: Option<&'static str>,
    set: Option<&'static RoomSet>,
    replace: bool,
}

impl Interactive for FurnishM {
    fn name(&self) -> &'static str {
        CMD
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match (self.set, self.kind) {
            (Some(_), _) if self.replace => Prompt::new("Click the room to furnish; its furniture goes", Accept::POINT).kw(&["Keep"]),
            (Some(_), _) => Prompt::new("Click the room to furnish", Accept::POINT).kw(&["Replace"]),
            (None, Some(kind)) => {
                let names: Vec<&str> = sets().iter().filter(|x| x.kind == kind).map(|x| x.name.as_str()).collect();
                Prompt::new("Choose a furnished room", Accept::TEXT).kw(&names)
            }
            (None, None) => Prompt::new("Choose the kind of room", Accept::TEXT).kw(&KINDS.map(|k| k.0)),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let text = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter if self.set.is_none() && self.kind.is_none() => return Ok(Step::Done),
            // Back to the choice before.
            Input::Enter => {
                if self.set.take().is_none() {
                    self.kind = None;
                }
                return Ok(Step::Continue);
            }
            Input::Point(p) => {
                let Some(set) = self.set else { return Ok(Step::Continue) };
                let d = s.doc()?;
                let level = d.arch.plan_level.unwrap_or(0);
                let room = cadcraft_arch::room::room_at(&d.arch, level, p).ok_or_else(|| EngineError::Other("Click inside a room.".into()))?;
                let params = json!({ "room": room_label(room), "set": set.id, "level": level, "replace": self.replace });
                super::picture_notes::within(s, CMD, &params)?;
                return Ok(Step::Done);
            }
            Input::Keyword(t) | Input::Text(t) => t,
            _ => return Ok(Step::Continue),
        };
        let word = self.prompt(s).match_keyword(text.trim()).unwrap_or(text);
        match (self.set, self.kind) {
            (Some(_), _) => self.replace = word == "Replace",
            (None, Some(kind)) => {
                let found = set(&word).filter(|x| x.kind == kind);
                self.set = Some(found.ok_or_else(|| EngineError::Other(format!("No furnished room is called {word}.")))?);
            }
            (None, None) => {
                // The name of a set does as well.
                self.set = set(&word);
                self.kind = KINDS.iter().find(|k| k.0 == word).map(|k| k.1);
                if self.set.is_none() && self.kind.is_none() {
                    return Err(EngineError::Other("Choose Kitchen, Bath, Bedroom, Living or Office.".into()));
                }
            }
        }
        Ok(Step::Continue)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    fn room(w: f64, d: f64) -> Session {
        let mut s = Session::new();
        s.new_drawing(true);
        run(&mut s, "wall", json!({"points": [[0, 0], [w, 0], [w, d], [0, d]], "closed": true, "thickness": 0.2, "exterior": true, "height": 2.7}));
        run(&mut s, "roomdetect", json!({}));
        s
    }

    #[test]
    fn the_tool_furnishes_the_clicked_room_in_one_undo_step() {
        let mut s = room(4.0, 4.0);
        let undo = s.state().unwrap().undo.len();
        s.start(CMD).unwrap();
        s.input(Input::Keyword("Bath".into())).unwrap();
        assert_eq!(s.current_prompt().unwrap().keywords.len(), 5);
        // Enter goes back, and the name of a set works at once.
        s.input(Input::Enter).unwrap();
        s.input(Input::Text("Bath with a tub".into())).unwrap();
        let _ = s.input(Input::Point(Vec2::new(40.0, 40.0)));
        s.input(Input::Point(Vec2::new(2.0, 2.0))).unwrap();
        let a = &s.doc().unwrap().arch;
        assert_eq!(a.fixtures.len(), 3);
        assert!(a.fixtures.iter().any(|f| f.kind == FixtureKind::Bathtub));
        assert_eq!(s.state().unwrap().undo.len(), undo + 1);
        run(&mut s, "undo", json!({}));
        assert!(s.doc().unwrap().arch.fixtures.is_empty());
    }

    #[test]
    fn what_stands_in_the_room_is_in_the_way_until_it_is_replaced() {
        let mut s = room(2.0, 2.6);
        run(&mut s, "fixture", json!({"kind": "bathtub", "at": [1.0, 0.1], "rotation": 0}));
        run(&mut s, "fixture", json!({"kind": "bathtub", "at": [1.0, 2.5], "rotation": 180}));
        let e = s.execute(CMD, &json!({"room": "r0", "set": "bath-tub"})).unwrap_err().to_string();
        assert!(e.contains("replace"), "{e}");
        assert_eq!(s.doc().unwrap().arch.fixtures.len(), 2, "a refused command changes nothing");
        let r = run(&mut s, CMD, json!({"room": "r0", "set": "bath-tub", "replace": true}));
        assert_eq!(r["removed"], json!(["fx0", "fx1"]));
        assert_eq!(s.doc().unwrap().arch.fixtures.len(), 3);
    }

    /// A room is out of the way of what stands over its edges only as far as it reaches in.
    #[test]
    fn a_floor_lamp_a_railing_and_the_neighbours_table_are_in_the_way() {
        let mut s = room(4.2, 4.2);
        run(&mut s, "lightfixture", json!({"type": "Floor lamp", "at": [2.1, 0.5]}));
        run(&mut s, "railing", json!({"points": [[1.2, 3.4], [3.0, 3.4]]}));
        let r = run(&mut s, CMD, json!({"room": "r0", "set": "bedroom-double"}));
        let d = s.doc().unwrap();
        let there = standing(&d.arch, d.arch.room(cadcraft_doc::ArchId(0)).unwrap());
        let (fixed, placed): (Vec<_>, Vec<_>) = there.iter().partition(|x| x.cmd.is_none());
        assert_eq!(fixed.len(), 2, "{r}");
        for (a, b) in fixed.iter().flat_map(|a| placed.iter().map(move |b| (a, b))) {
            assert!(cadcraft_arch::room_sets::overlap(&a.taken.outline, &b.taken.outline) < 0.011, "{} is on {}", b.label, a.label);
        }
        // `replace` leaves both where they are.
        let r = run(&mut s, CMD, json!({"room": "r0", "set": "bedroom-double", "replace": true}));
        assert!(!r["removed"].as_array().unwrap().is_empty());
        assert_eq!((s.doc().unwrap().arch.lights.len(), s.doc().unwrap().arch.railings.len()), (1, 1));
    }

    #[test]
    fn the_machines_of_the_house_stay_when_the_furniture_goes() {
        let mut s = room(4.0, 4.0);
        run(&mut s, "fixture", json!({"kind": "water-heater", "at": [3.5, 3.9], "rotation": 180}));
        run(&mut s, "fixture", json!({"kind": "toilet", "at": [1.0, 3.9], "rotation": 180}));
        let r = run(&mut s, CMD, json!({"room": "r0", "set": "bath-shower", "replace": true}));
        assert_eq!(r["removed"], json!(["fx1"]));
        assert!(s.doc().unwrap().arch.fixtures.iter().any(|f| f.kind == FixtureKind::WaterHeater));
    }

    /// Low eaves: nothing goes up through the slope.
    #[test]
    fn under_a_slope_what_is_too_high_is_left_out() {
        let mut s = Session::new();
        s.new_drawing(true);
        run(
            &mut s,
            "wall",
            json!({"points": [[-0.1, -0.1], [5.1, -0.1], [5.1, 5.1], [-0.1, 5.1]], "closed": true, "thickness": 0.2, "exterior": true, "height": 1.5}),
        );
        run(&mut s, "roomdetect", json!({}));
        run(&mut s, "roofauto", json!({"pitch": 8, "walls": [{"wall": "w1", "roof": "gable"}, {"wall": "w3", "roof": "gable"}]}));
        run(&mut s, "room.edit", json!({"id": "r0", "flatCeiling": false}));
        run(&mut s, CMD, json!({"room": "r0", "set": "kitchen-l"}));
        let d = s.doc().unwrap();
        let r = d.arch.room(cadcraft_doc::ArchId(0)).unwrap();
        for x in standing(&d.arch, r) {
            let low =
                x.taken.outline.iter().filter_map(|p| cadcraft_arch::ceiling::finished_ceiling_in(&d.arch, r, p.lerp(Vec2::new(2.5, 2.5), 0.02)));
            let low = low.fold(f64::INFINITY, f64::min);
            assert!(x.taken.band[1] <= low + 0.02, "{} goes up to {} under {low}", x.label, x.taken.band[1]);
        }
    }

    /// In an L the largest rectangle has a side without a wall.
    #[test]
    fn a_kitchen_in_an_l_stands_at_its_walls() {
        let mut s = Session::new();
        s.new_drawing(true);
        let ring = json!([[-0.1, -0.1], [5.2, -0.1], [5.2, 1.98], [3.2, 1.98], [3.2, 3.4], [-0.1, 3.4]]);
        run(&mut s, "wall", json!({"points": ring, "closed": true, "thickness": 0.2, "exterior": true, "height": 2.7}));
        run(&mut s, "roomdetect", json!({}));
        for set in ["kitchen-l", "kitchen-one-wall", "bath-family"] {
            if s.execute(CMD, &json!({"room": "r0", "set": set, "replace": true})).is_err() {
                continue;
            }
            let d = s.doc().unwrap();
            let r = d.arch.room(cadcraft_doc::ArchId(0)).unwrap();
            for c in d.arch.fixtures.iter().filter(|f| f.kind == FixtureKind::Refrigerator || f.kind == FixtureKind::Toilet) {
                let ring = r.polygon.iter().zip(r.polygon.iter().cycle().skip(1));
                let near = ring.map(|(a, b)| cadcraft_arch::poly::point_segment_dist(c.position, *a, *b)).fold(f64::INFINITY, f64::min);
                assert!(near < 0.04, "{set}: a fixture stands {near} m from any wall");
            }
        }
    }

    #[test]
    fn nothing_hangs_on_a_divider_or_a_low_wall() {
        for extra in [json!({"divider": true}), json!({"height": 1.0}), json!({"type": "glass"})] {
            let mut s = Session::new();
            s.new_drawing(true);
            run(&mut s, "wall", json!({"points": [[0, 4.8], [0, 0], [4.6, 0], [4.6, 4.8]], "thickness": 0.2, "exterior": true, "height": 2.7}));
            let mut w = json!({"points": [[4.6, 4.8], [0, 4.8]], "thickness": 0.1});
            extra.as_object().unwrap().iter().for_each(|(k, v)| w[k] = v.clone());
            run(&mut s, "wall", w);
            run(&mut s, "roomdetect", json!({}));
            let _ = s.execute(CMD, &json!({"room": "r0", "set": "kitchen-one-wall", "turn": 180}));
            let hung = s.doc().unwrap().arch.cabinets.iter().filter(|c| c.kind == CabinetKind::Wall).count();
            assert_eq!(hung, 0, "{extra}");
        }
    }

    #[test]
    fn every_piece_is_known_and_its_parameters_are_its_commands_own() {
        let mut s = room(8.0, 8.0);
        for x in sets() {
            let r = run(&mut s, CMD, json!({"room": "r0", "set": x.id, "replace": true}));
            assert_eq!(r["leftOut"], json!([]), "{}", x.id);
            assert_eq!(r["placed"].as_array().unwrap().len(), x.pieces.len(), "{}", x.id);
            assert!(r["placed"].as_array().unwrap().iter().all(|p| p["id"] != ""), "{r}");
        }
    }

    #[test]
    fn a_counter_that_stands_alone_is_in_the_way() {
        let mut s = room(6.0, 5.0);
        run(&mut s, "countertop", json!({"polygon": [[2.0, 1.5], [4.0, 1.5], [4.0, 3.5], [2.0, 3.5]], "top": 0.9, "thickness": 0.04}));
        let before = s.doc().unwrap().arch.cabinets.len();
        for set in sets() {
            let undo = s.state().unwrap().undo.len();
            if s.execute(CMD, &json!({"room": "r0", "set": set.id})).is_err() {
                continue;
            }
            let d = s.doc().unwrap();
            let r = d.arch.room(cadcraft_doc::ArchId(0)).unwrap().clone();
            let counter = [[2.0, 1.5], [4.0, 1.5], [4.0, 3.5], [2.0, 3.5]].map(|p| Vec2::new(p[0], p[1]));
            for Standing { label: id, taken: t, .. } in standing(&d.arch, &r) {
                let apart = cadcraft_arch::room_sets::overlap(&t.outline, &counter) < 0.011 || t.band[0] > 0.9 - 1e-6;
                assert!(apart, "{}: {id} {t:?}", set.id);
            }
            while s.state().unwrap().undo.len() > undo {
                s.undo().unwrap();
            }
            assert_eq!(s.doc().unwrap().arch.cabinets.len(), before);
        }
    }
}
