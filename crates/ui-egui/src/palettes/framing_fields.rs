//! The Properties rows of the framing of a wall, round an opening and under a room, in a house that has a frame, and of
//! the views that can show it.
//!
//! A row without a value of its own shows the house's, or stays empty where that depends on the size of the opening.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use cadcraft_arch::frame::{Framed, Host, HouseFrame, Member, MemberRole, RoofNote};
use cadcraft_arch::plan::framing::FrameParts;
use cadcraft_doc::arch::{
    ArchId, ArchModel, ArchView, CornerLayout, HeaderSide, JunctionLayout, LumberSize, Opening, Roof, RoofPlane, Room, ViewKind, Wall, arch_handle,
    dormer_handle, roof_handle, roof_label, room_handle,
};
use cadcraft_doc::{Drawing, Handle};
use cadcraft_geom::Vec2;
use serde_json::json;

use crate::CadApp;

use super::arch_fields::{
    ArchField, ArchObject,
    Input::{Bool, Choice, Length, Number, Text},
};
use super::timber_fields::rows;

/// The frame of the drawing the rows were last shown for: they are drawn again with every frame of the window.
#[derive(Default)]
struct Last {
    model: ArchModel,
    frame: HouseFrame,
    /// How often one was worked out.
    #[cfg(test)]
    made: usize,
}

thread_local! {
    static LAST: RefCell<Last> = RefCell::default();
}

/// What `read` finds in the frame of `model`, which is worked out again only when `model` has changed.
fn in_frame<T>(model: &ArchModel, read: impl FnOnce(&HouseFrame) -> T) -> T {
    LAST.with_borrow_mut(|last| {
        if last.model != *model {
            last.frame = HouseFrame::make(model, Some(std::mem::take(&mut last.frame)));
            last.model = model.clone();
            #[cfg(test)]
            {
                last.made += 1;
            }
        }
        read(&last.frame)
    })
}

pub(super) fn wall_rows(model: &ArchModel, w: &Wall) -> Vec<ArchField> {
    let Some(f) = cadcraft_arch::frame::settings(model).filter(|_| cadcraft_arch::frame::unframed(model, w).is_none_or(|why| why == "thin")) else {
        return Vec::new();
    };
    let layout = f.layout();
    // What the wall does not say comes from its type, then from the house.
    let own = model.framed_wall(w).framing.as_deref().cloned().unwrap_or_default();
    // Whether joists rest on an inside wall is worked out with the floor over it.
    let bears = own.bearing.unwrap_or_else(|| w.exterior || in_frame(model, |f| f.bears(w.id)));
    let stud = own.stud.unwrap_or(if w.exterior { layout.exterior_stud } else { layout.interior_stud });
    rows(
        "wall.framing",
        vec![
            ("framing:studSize", "Stud size", json!(stud.to_string()), Text),
            ("framing:studSpacing", "Stud spacing", json!(own.stud_spacing.unwrap_or(layout.stud_spacing)), Length),
            ("framing:topPlates", "Top plates", json!(own.top_plates.unwrap_or(2)), Number),
            ("framing:bearing", "Bearing wall", json!(bears), Bool),
            ("framing:balloon", "Studs through the floor", json!(own.balloon.unwrap_or(false)), Bool),
            ("framing:cornerLayout", "Corner studs", json!(own.corner.unwrap_or(CornerLayout::Three)), Choice(&["three", "twoAndClips"])),
            ("framing:junctionLayout", "Wall junction", json!(own.junction.unwrap_or(JunctionLayout::Pair)), Choice(&["pair", "ladder"])),
            ("framing:blocking", "Blocking", json!(own.blocking.unwrap_or(false)), Bool),
        ],
    )
}

pub(super) fn opening_rows(model: &ArchModel, o: &Opening) -> Vec<ArchField> {
    if model.wall(o.host).is_none_or(|w| wall_rows(model, w).is_empty()) {
        return Vec::new();
    }
    let own = o.framing.as_deref().cloned().unwrap_or_default();
    rows(
        "opening.framing",
        vec![
            ("framing:headerSize", "Header size", json!(own.header.map(|s| s.to_string())), Text),
            ("framing:headerPlies", "Header plies", json!(own.header_plies), Number),
            ("framing:headerKind", "Header kind", json!(own.header_kind), Choice(&["onEdge", "flat"])),
            ("framing:headerSide", "Header side", json!(own.header_side.unwrap_or(HeaderSide::Outside)), Choice(&["outside", "inside", "middle"])),
            ("framing:kingStuds", "King studs", json!(own.king_studs.unwrap_or(1)), Number),
            ("framing:trimmers", "Trimmers", json!(own.trimmers), Number),
        ],
    )
}

/// The joists under the floor of `r`, where it has some.
pub(super) fn room_rows(model: &ArchModel, r: &Room) -> Vec<ArchField> {
    if cadcraft_arch::frame::settings(model).is_none() {
        return Vec::new();
    }
    let (under, over) = in_frame(model, |f| (f.joists_under(r.id).cloned(), f.joists_over(r.id).cloned()));
    let mut list = Vec::new();
    let way = |d: f64| json!((d * 1e6).round() / 1e6);
    if let Some(there) = under {
        let blocking = r.framing.as_ref().and_then(|f| f.blocking).unwrap_or(false);
        list.extend([
            ("framing:joistDirection", "Joist direction", way(there.direction), Number),
            ("framing:joistSize", "Joist size", json!(there.size.to_string()), Text),
            ("framing:joistSpacing", "Joist spacing", json!(there.spacing), Length),
            ("framing:blocking", "Blocking", json!(blocking), Bool),
        ]);
    }
    if let Some(there) = over {
        list.extend([
            ("framing:ceilingJoistDirection", "Ceiling joist direction", way(there.direction), Number),
            ("framing:ceilingJoistSize", "Ceiling joist size", json!(there.size.to_string()), Text),
            ("framing:ceilingJoistSpacing", "Ceiling joist spacing", json!(there.spacing), Length),
        ]);
    }
    rows("room.framing", list)
}

/// The rafters of `r`: with the size that is there, where it is not the one asked for.
pub(super) fn roof_rows(model: &ArchModel, r: &Roof) -> Vec<ArchField> {
    let Some(f) = cadcraft_arch::frame::settings(model) else { return Vec::new() };
    let layout = f.layout();
    let own = r.framing.as_deref().cloned().unwrap_or_default();
    let ridge = in_frame(model, |f| f.roof(r.id)?.iter().find(|m| m.key.role == MemberRole::Ridge).map(|m| m.size.to_string()));
    let rafter = in_frame(model, |f| f.usual_rafter(r).map(|s| s.to_string()));
    rows(
        "roof.framing",
        vec![
            ("framing:rafterSize", "Rafter size", json!(rafter.unwrap_or_else(|| own.rafter.unwrap_or(layout.rafter).to_string())), Text),
            ("framing:rafterSpacing", "Rafter spacing", json!(own.rafter_spacing.unwrap_or(layout.rafter_spacing)), Length),
            ("framing:ridgeSize", "Ridge size", json!(ridge.or(own.ridge.map(|s| s.to_string()))), Text),
            ("framing:lookouts", "Lookouts", json!(own.lookouts.unwrap_or(true)), Bool),
            ("framing:ties", "Rafter ties", json!(own.ties.unwrap_or(true)), Bool),
        ],
    )
}

/// Most slopes of a roof with rows of their own.
const MOST_SLOPES: usize = 24;

/// The slopes of the roof `h`, each with its rafters, and the wall under its eave.
pub(super) fn slopes_of(model: &ArchModel, h: Handle) -> Vec<(ArchObject, Option<ArchId>)> {
    let Some(f) = cadcraft_arch::frame::settings(model) else { return Vec::new() };
    let Some(r) = model.roofs.iter().find(|r| roof_handle(r.id) == h) else { return Vec::new() };
    let own = r.framing.as_deref().cloned().unwrap_or_default();
    let usual = own.rafter_spacing.unwrap_or(f.layout().rafter_spacing);
    let of = |(k, p): (usize, &RoofPlane)| {
        let size = in_frame(model, |f| f.rafter_in(r.id, k).map(|s| s.to_string()))?;
        let set = own.planes.iter().rev().find(|q| cadcraft_geom::point_in_polygon(&p.ring, q.at));
        let fields = rows(
            "roof.framing",
            vec![
                ("framing:rafterSize", "Rafter size", json!(size), Text),
                ("framing:rafterSpacing", "Rafter spacing", json!(set.and_then(|q| q.rafter_spacing).unwrap_or(usual)), Length),
            ],
        );
        Some((ArchObject { title: "Roof", id: format!("{}p{k}", roof_label(r.id)), fields }, p.eave_wall))
    };
    r.planes.iter().enumerate().filter(|(_, p)| p.is_covering()).filter_map(of).take(MOST_SLOPES).collect()
}

/// What the whole house is framed with, for when nothing is selected.
pub(super) fn house_rows(model: &ArchModel) -> Vec<ArchField> {
    let Some(f) = cadcraft_arch::frame::settings(model) else { return Vec::new() };
    let layout = f.layout();
    let size = |s: Option<&LumberSize>| json!(s.map(ToString::to_string));
    rows(
        "framing",
        vec![
            ("standard", "Lumber", json!(f.standard), Choice(&["northAmerican", "metric"])),
            ("exteriorStudSize", "Outside wall studs", json!(layout.exterior_stud.to_string()), Text),
            ("interiorStudSize", "Inside wall studs", json!(layout.interior_stud.to_string()), Text),
            ("studSpacing", "Stud spacing", json!(layout.stud_spacing), Length),
            ("joistSize", "Joist size", size(f.joist.as_ref()), Text),
            ("joistSpacing", "Joist spacing", json!(layout.joist_spacing), Length),
            ("rafterSize", "Rafter size", json!(layout.rafter.to_string()), Text),
            ("rafterSpacing", "Rafter spacing", json!(layout.rafter_spacing), Length),
            ("ridgeSize", "Ridge size", size(f.ridge.as_ref()), Text),
            ("ceilingJoistSize", "Ceiling joist size", json!(layout.ceiling_joist.to_string()), Text),
            ("ceilingJoistSpacing", "Ceiling joist spacing", json!(layout.ceiling_joist_spacing), Length),
        ],
    )
}

fn handle_of(n: &RoofNote) -> Handle {
    match n.of.framed {
        Framed::Ceiling => room_handle(n.of.id),
        Framed::Dormer => dormer_handle(n.of.id),
        _ => roof_handle(n.of.id),
    }
}

/// What there is to say about the frame of the roof or the ceiling of the room `h`.
pub(super) fn notes_of(model: &ArchModel, h: Handle) -> Vec<String> {
    if cadcraft_arch::frame::settings(model).is_none() {
        return Vec::new();
    }
    let sentence = |n: &RoofNote| {
        let mut letters = n.text.chars();
        letters.next().map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
    };
    in_frame(model, |f| f.roof_notes().filter(|n| handle_of(n) == h).map(sentence).collect())
}

/// Whether the length `key` can be emptied, for the usual one to hold again.
pub(super) fn can_be_empty(key: &str) -> bool {
    matches!(key.rsplit(':').next(), Some("studSpacing" | "joistSpacing" | "rafterSpacing" | "ceilingJoistSpacing" | "shutterWidth"))
}

/// Which drawing the notes were last looked for in, and those that hold for each: one is said when it comes, and not again
/// when only a number in it changes.
#[derive(Default)]
pub(crate) struct Told {
    drawing: Option<(u64, u64)>,
    said: BTreeMap<u64, BTreeSet<(Handle, String)>>,
}

/// Most notes told at once.
const MOST_TOLD: usize = 3;

/// Says on the command line what is new to say about the frames of the roofs, after a change of the house.
pub(crate) fn tell_notes(app: &mut CadApp) {
    let Ok(st) = app.session.state() else { return };
    let (uid, now) = (st.uid, (st.uid, st.doc.arch_revision));
    if app.framing_told.drawing == Some(now) || app.session.active_command_id().is_some() {
        return;
    }
    app.framing_told.drawing = Some(now);
    let model = &st.doc.arch;
    if model.roofs.is_empty() || cadcraft_arch::frame::settings(model).is_none() {
        app.framing_told.said.remove(&uid);
        return;
    }
    let without_numbers = |t: &str| t.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
    let all: Vec<((Handle, String), String)> = in_frame(model, |f| {
        let said = |n: &RoofNote| {
            let kind = match n.of.framed {
                Framed::Ceiling => "Room",
                Framed::Dormer => "Dormer",
                _ => "Roof",
            };
            format!("{kind} {}: {}", n.of.label(), n.text)
        };
        f.roof_notes().map(|n| ((handle_of(n), without_numbers(&n.text)), said(n))).collect()
    });
    let before = app.framing_told.said.insert(uid, all.iter().map(|(key, _)| key.clone()).collect()).unwrap_or_default();
    let new: Vec<String> = all.into_iter().filter(|(key, _)| !before.contains(key)).map(|(_, text)| text).collect();
    for text in new.iter().take(MOST_TOLD) {
        app.session.echo(text.clone());
    }
    if let Some(more) = new.len().checked_sub(MOST_TOLD).filter(|n| *n > 0) {
        app.session.echo(crate::tf!("{n} more notes about the framing are in the Properties of the roofs and rooms.", n = more).to_string());
    }
    if let Some(first) = new.into_iter().next() {
        app.set_status(first);
    }
}

/// The roof, the room or the storey's floor whose rafter or joist is drawn at `p`, where the plan shows it.
pub(crate) fn pick(d: &Drawing, p: Vec2, aperture: f64) -> Option<Handle> {
    let on = |name: &str| d.layer(name).is_some_and(|l| l.on && !l.frozen);
    cadcraft_arch::frame::settings(&d.arch)?;
    let parts = FrameParts::of_open(&d.arch, on);
    if !(parts.roofs || parts.ceilings) {
        return None;
    }
    let level = d.arch.plan_level;
    let shown = |m: &&Member| match m.key.host.framed {
        Framed::Roof => parts.roofs && d.arch.roof(m.key.host.id).is_some_and(|r| parts.roof_level.is_none_or(|l| l == r.level)),
        Framed::Dormer => parts.roofs && d.arch.dormer(m.key.host.id).is_some_and(|dm| level.is_none_or(|l| l == dm.level)),
        Framed::Ceiling => parts.ceilings && d.arch.room(m.key.host.id).is_some_and(|r| level.is_none_or(|l| l == r.level)),
        _ => false,
    };
    let near = |m: &Member| {
        let ring = &m.board.ring;
        if cadcraft_geom::point_in_polygon(ring, p) {
            return 0.0;
        }
        let sides = ring.iter().zip(ring.iter().cycle().skip(1));
        sides.map(|(a, b)| cadcraft_arch::poly::point_segment_dist(p, *a, *b)).fold(f64::INFINITY, f64::min)
    };
    in_frame(&d.arch, |f| {
        let there = f.members().filter(shown).map(|m| (near(m), m)).filter(|(off, _)| *off <= aperture);
        let (_, m) = there.min_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(match m.key.host.framed {
            Framed::Ceiling => room_handle(m.key.host.id),
            Framed::Dormer => dormer_handle(m.key.host.id),
            _ => roof_handle(m.key.host.id),
        })
    })
}

/// The part of the house the piece of the frame drawn at `p` is in, when its pieces can be changed one by one, and how
/// many changes by hand that has.
pub(crate) fn piece_host(d: &Drawing, p: Vec2, reach: f64) -> Option<(Host, usize)> {
    cadcraft_arch::frame::settings(&d.arch)?;
    let (key, _) = in_frame(&d.arch, |f| cadcraft_engine::piece_under(d, f, p, reach))?;
    cadcraft_engine::keeps_changes(key.host).then(|| (key.host, cadcraft_engine::framing_changes(&d.arch, key.host)))
}

/// What was changed by hand on the frame of one object.
pub(super) struct ByHand {
    pub host: Host,
    /// All changes, those that sleep among them.
    pub changes: usize,
    /// Those whose piece the layout has no longer.
    pub sleeping: usize,
}

/// The changes by hand of the wall, the room or the roof `h`; `None` when it has none.
pub(super) fn by_hand(model: &ArchModel, h: Handle) -> Option<ByHand> {
    cadcraft_arch::frame::settings(model)?;
    let host = [
        model.walls.iter().find(|w| arch_handle(w.id) == h).map(|w| Host::new(Framed::Wall, w.id)),
        model.rooms.iter().find(|r| room_handle(r.id) == h).map(|r| Host::new(Framed::Floor, r.id)),
        model.roofs.iter().find(|r| roof_handle(r.id) == h).map(|r| Host::new(Framed::Roof, r.id)),
    ];
    let host = host.into_iter().flatten().next()?;
    let changes = cadcraft_engine::framing_changes(model, host);
    // A room keeps those of its floor and of its ceiling.
    let here = |on: Host| on == host || (host.framed == Framed::Floor && on == Host::new(Framed::Ceiling, host.id));
    (changes > 0).then(|| ByHand { host, changes, sleeping: in_frame(model, |f| f.sleeping().filter(|x| here(x.on)).count()) })
}

/// Draws them; returns the command that Drop runs.
pub(super) fn by_hand_rows(ui: &mut egui::Ui, hand: &ByHand) -> Option<(&'static str, serde_json::Value)> {
    super::arch_fields::named_row(ui, "Changes by hand", |ui| super::read_only(ui, &hand.changes.to_string()));
    if hand.sleeping == 0 {
        return None;
    }
    let text = crate::i18n::count(hand.sleeping as u64, "{n} change has no place any more", "{n} changes have no place any more");
    let pressed = ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.add(egui::Label::new(egui::RichText::new(text).font(crate::theme::small())));
        ui.button(crate::tl!("Drop")).on_hover_text(crate::tl!("Forget the changes that have no place any more")).clicked()
    });
    let mut params = cadcraft_engine::reset_params(hand.host);
    params["asleep"] = json!(true);
    pressed.inner.then_some(("framing.reset", params))
}

/// An elevation, a section or the drawing of a wall's frame.
pub(super) fn view_rows(v: &ArchView) -> Vec<ArchField> {
    let mut list = vec![
        ("name", "View name", json!(v.name), Text),
        ("scale", "View scale", json!(v.scale), Number),
        ("dimensions", "View dimensions", json!(v.dimensions), Bool),
    ];
    // The view of a room shows its finish, the drawing of a wall's frame that frame.
    if v.kind != ViewKind::Interior && v.framed_wall().is_none() {
        list.push(("framing", "View framing", json!(v.framing), Bool));
    }
    rows("view.edit", list)
}

#[cfg(test)]
mod tests {
    use super::super::arch_fields::{describe, edit_call};
    use crate::{CadApp, Services};
    use cadcraft_doc::arch::{ArchId, HeaderKind, arch_handle, opening_handle, view_handle};
    use cadcraft_engine::Session;
    use serde_json::json;

    /// The rows of a selected room are asked for with every repaint.
    #[test]
    fn the_frame_is_worked_out_once_for_each_change() {
        let mut app = CadApp::new(Session::default(), Services::default());
        app.run("wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        app.run("roomdetect", json!({})).unwrap();
        app.run("framing", json!({ "enabled": true })).unwrap();
        let room = cadcraft_doc::arch::room_handle(ArchId(0));
        let spacing = |app: &CadApp| {
            let fields = describe(&app.session.doc().unwrap().arch, room).unwrap().fields;
            fields.into_iter().find(|f| f.key == "framing:joistSpacing").unwrap().value
        };
        let made = || super::LAST.with_borrow(|l| l.made);
        let before = made();
        let usual = spacing(&app);
        (0..5).for_each(|_| assert_eq!(spacing(&app), usual));
        assert_eq!(made() - before, 1);
        app.run("room.framing", json!({ "ids": ["r0"], "joistSpacing": 0.3 })).unwrap();
        assert!(spacing(&app) == json!(0.3) && spacing(&app) != usual);
        assert_eq!(made() - before, 2);
    }

    /// A garage has no joists to set, and its floor takes no wood.
    #[test]
    fn a_garage_shows_no_joists() {
        let mut app = CadApp::new(Session::default(), Services::default());
        app.run("wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        app.run("roomdetect", json!({})).unwrap();
        app.run("framing", json!({ "enabled": true })).unwrap();
        let room = cadcraft_doc::arch::room_handle(ArchId(0));
        let of = |app: &CadApp| describe(&app.session.doc().unwrap().arch, room).unwrap();
        let joists = |app: &CadApp| of(app).fields.iter().filter(|f| f.key.starts_with("framing:")).count();
        assert_eq!(joists(&app), 4);
        app.run("room.edit", json!({ "id": "r0", "type": "garage" })).unwrap();
        assert_eq!(joists(&app), 0);
        let floors = |app: &CadApp| {
            let row = of(app).fields.into_iter().find(|f| f.key == "floorFinish").unwrap();
            let super::super::arch_fields::Input::ChoiceDynamic(list) = row.input else { panic!("a choice") };
            list
        };
        assert!(floors(&app).contains(&"concrete".to_string()) && !floors(&app).contains(&"wood".to_string()));
        for (floor, taken) in [("wood", false), ("concrete", true)] {
            let (cmd, params) = edit_call(&of(&app), "floorFinish", json!(floor)).unwrap();
            assert_eq!(app.run(cmd, params).is_ok(), taken, "{floor}");
        }
        app.run("room.edit", json!({ "id": "r0", "type": "utility" })).unwrap();
        assert!(floors(&app).contains(&"wood".to_string()));
    }

    #[test]
    fn a_wall_shows_the_studs_its_type_says() {
        let mut app = CadApp::new(Session::default(), Services::default());
        let layers = json!([{"material": "wood", "thickness": 0.14, "function": "structure"}]);
        app.run("walltype", json!({ "name": "Mine", "layers": layers, "studSize": "2x4", "studSpacing": 0.3 })).unwrap();
        app.run("wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true, "type": "Mine" })).unwrap();
        app.run("framing", json!({ "enabled": true })).unwrap();
        let of = |app: &CadApp, key: &str| {
            let fields = describe(&app.session.doc().unwrap().arch, arch_handle(ArchId(0))).unwrap().fields;
            fields.into_iter().find(|f| f.key == key).unwrap().value
        };
        assert_eq!((of(&app, "framing:studSize"), of(&app, "framing:studSpacing")), (json!("2x4"), json!(0.3)));
        app.run("wall.framing", json!({ "id": "w0", "studSpacing": 0.6 })).unwrap();
        assert_eq!((of(&app, "framing:studSize"), of(&app, "framing:studSpacing")), (json!("2x4"), json!(0.6)));
    }

    #[test]
    fn a_wall_and_an_opening_show_their_framing_once_the_house_has_a_frame() {
        let mut app = CadApp::new(Session::default(), Services::default());
        app.run("wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        app.run("window", json!({ "wall": "w0", "offset": 4 })).unwrap();
        let (wall, opening) = (arch_handle(ArchId(0)), opening_handle(ArchId(0)));
        let rows = |app: &CadApp, h| {
            let fields = describe(&app.session.doc().unwrap().arch, h).unwrap().fields;
            fields.iter().filter(|f| f.key.starts_with("framing:")).count()
        };
        assert_eq!((rows(&app, wall), rows(&app, opening)), (0, 0));
        app.run("framing", json!({ "enabled": true })).unwrap();
        assert_eq!((rows(&app, wall), rows(&app, opening)), (8, 6));
        // How many trimmers a wide opening gets depends on its size: the row says nothing it does not know.
        let trimmers = |app: &CadApp| {
            let fields = describe(&app.session.doc().unwrap().arch, opening).unwrap().fields;
            fields.into_iter().find(|f| f.key == "framing:trimmers").unwrap().value
        };
        assert_eq!(trimmers(&app), json!(null));
        for (h, key, value) in [
            (opening, "framing:trimmers", json!(2.0)),
            (wall, "framing:studSize", json!("2x4")),
            (wall, "framing:topPlates", json!(1.0)),
            (wall, "framing:cornerLayout", json!("twoAndClips")),
            (wall, "framing:blocking", json!(true)),
            (opening, "framing:headerPlies", json!(3.0)),
            (opening, "framing:headerKind", json!("flat")),
            (opening, "framing:headerSize", json!("2x4")),
        ] {
            let object = describe(&app.session.doc().unwrap().arch, h).unwrap();
            let (cmd, params) = edit_call(&object, key, value).unwrap_or_else(|| panic!("{key}"));
            app.run(cmd, params).unwrap();
        }
        let own = |app: &CadApp| {
            let arch = app.session.doc().unwrap().arch.clone();
            (arch.walls[0].framing.as_deref().cloned().unwrap(), arch.openings[0].framing.as_deref().cloned().unwrap())
        };
        let (w, o) = own(&app);
        assert_eq!((w.stud.map(|s| s.to_string()).as_deref(), w.top_plates, w.blocking), (Some("2x4"), Some(1), Some(true)));
        assert_eq!((trimmers(&app), o.trimmers), (json!(2), Some(2)));
        assert_eq!((o.header_plies, o.header_kind), (Some(3), Some(HeaderKind::Flat)));
        // The joists under a room.
        app.run("roomdetect", json!({})).unwrap();
        let room = cadcraft_doc::arch::room_handle(ArchId(0));
        assert_eq!(rows(&app, room), 4);
        for (key, value) in [("framing:joistDirection", json!(0.0)), ("framing:joistSize", json!("2x8")), ("framing:blocking", json!(true))] {
            let object = describe(&app.session.doc().unwrap().arch, room).unwrap();
            let (cmd, params) = edit_call(&object, key, value).unwrap_or_else(|| panic!("{key}"));
            app.run(cmd, params).unwrap();
        }
        let under = app.session.doc().unwrap().arch.rooms[0].framing.as_deref().cloned().unwrap();
        assert_eq!((under.joist_direction, under.joist.map(|s| s.to_string()).as_deref(), under.blocking), (Some(0.0), Some("2x8"), Some(true)));
        // A size emptied goes back to the house's.
        let object = describe(&app.session.doc().unwrap().arch, wall).unwrap();
        let (cmd, params) = edit_call(&object, "framing:studSize", json!("")).unwrap();
        app.run(cmd, params).unwrap();
        assert!(own(&app).0.stud.is_none());
    }

    #[test]
    fn a_view_shows_its_frame_with_a_switch_that_the_drawing_of_a_wall_does_not_need() {
        let mut app = CadApp::new(Session::default(), Services::default());
        app.run("wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        app.run("framing", json!({ "enabled": true })).unwrap();
        app.run("section", json!({ "from": [4, 8], "to": [4, -2] })).unwrap();
        app.run("elevation", json!({ "wall": "w0", "framing": true })).unwrap();
        let view = |app: &CadApp, n| describe(&app.session.doc().unwrap().arch, view_handle(ArchId(n))).unwrap();
        let (cmd, params) = edit_call(&view(&app, 0), "framing", json!(true)).unwrap();
        app.run(cmd, params).unwrap();
        assert!(app.session.doc().unwrap().arch.views[0].framing);
        let (cmd, params) = edit_call(&view(&app, 1), "scale", json!(100.0)).unwrap();
        app.run(cmd, params).unwrap();
        assert_eq!(app.session.doc().unwrap().arch.views[1].scale, 100.0);
        assert!(view(&app, 1).fields.iter().all(|f| f.key != "framing"));
    }

    /// A gable house in one room with a frame.
    fn roofed() -> CadApp {
        let mut app = CadApp::new(Session::default(), Services::default());
        let corners = json!([[0, 0], [8, 0], [8, 6], [0, 6]]);
        app.run("wall", json!({ "points": corners, "closed": true, "exterior": true, "height": 2.4 })).unwrap();
        app.run("roomdetect", json!({})).unwrap();
        app.run("room.edit", json!({ "id": "r0", "ceilingHeight": 2.4 })).unwrap();
        app.run("roofauto", json!({ "style": "gable", "pitch": 6, "overhang": 0.4, "thickness": 0.25 })).unwrap();
        app.run("framing", json!({ "enabled": true })).unwrap();
        app
    }

    #[test]
    fn a_roof_shows_the_rafters_that_are_there_and_says_why_they_are_not_those_asked_for() {
        let mut app = roofed();
        let roof = cadcraft_doc::arch::roof_handle(ArchId(0));
        app.run("roof.framing", json!({ "ids": ["r0"], "rafterSize": "2x12" })).unwrap();
        let model = |app: &CadApp| app.session.doc().unwrap().arch.clone();
        let row = |app: &CadApp, key: &str| describe(&model(app), roof).unwrap().fields.into_iter().find(|f| f.key == key).unwrap().value;
        assert_eq!(row(&app, "framing:rafterSize"), json!("2x10"));
        let notes = super::notes_of(&model(&app), roof);
        assert!(notes.iter().any(|n| n.contains("2x12 does not fit")), "{notes:?}");
        // One slope alone, by the rows of that slope.
        let slopes = super::slopes_of(&model(&app), roof);
        assert_eq!((slopes.len(), slopes[1].0.id.as_str()), (2, "r0p1"));
        let (cmd, params) = edit_call(&slopes[1].0, "framing:rafterSize", json!("2x6")).unwrap();
        assert_eq!((cmd, &params), ("roof.framing", &json!({ "id": "r0p1", "rafterSize": "2x6" })));
        app.run(cmd, params).unwrap();
        let sizes: Vec<_> = super::slopes_of(&model(&app), roof).iter().map(|s| s.0.fields[0].value.clone()).collect();
        assert_eq!(sizes, [json!("2x10"), json!("2x6")]);
    }

    #[test]
    fn the_whole_house_is_framed_by_the_rows_shown_with_nothing_selected() {
        let mut app = roofed();
        let rows = |app: &CadApp| super::house_rows(&app.session.doc().unwrap().arch);
        let house = |app: &CadApp| super::ArchObject { title: "Framing of the house", id: "house".into(), fields: rows(app) };
        assert_eq!(rows(&app).len(), 11);
        for (key, value) in [("rafterSize", json!("2x6")), ("ceilingJoistSpacing", json!(0.3)), ("standard", json!("metric"))] {
            let (cmd, params) = edit_call(&house(&app), key, value.clone()).unwrap();
            app.run(cmd, params).unwrap();
            assert_eq!(rows(&app).into_iter().find(|f| f.key == key).unwrap().value, value);
        }
        app.run("framing", json!({ "enabled": false })).unwrap();
        assert!(rows(&app).is_empty());
    }

    #[test]
    fn a_note_is_told_once_and_not_again_when_only_its_numbers_change() {
        let mut app = roofed();
        super::tell_notes(&mut app);
        let told = |app: &CadApp, what: &str| app.session.log.iter().filter(|l| l.contains(what)).count();
        assert_eq!(told(&app, "does not fit"), 0);
        app.run("roof.framing", json!({ "ids": ["r0"], "rafterSize": "2x12" })).unwrap();
        super::tell_notes(&mut app);
        assert_eq!(told(&app, "Roof r0: its rafters are 2x10"), 1);
        assert!(app.status.as_ref().is_some_and(|s| s.0.contains("does not fit")));
        for pitch in [5, 7, 8] {
            app.run("roof.edit", json!({ "id": "r0", "pitch": pitch })).unwrap();
            super::tell_notes(&mut app);
        }
        assert_eq!(told(&app, "does not fit"), 1);
        app.run("roof.edit", json!({ "id": "r0", "style": "arched" })).unwrap();
        super::tell_notes(&mut app);
        assert_eq!(told(&app, "curved"), 1);
    }

    /// Each roof has notes of its own, and one that comes back is said again.
    #[test]
    fn a_note_is_told_for_every_roof_and_again_when_it_comes_back() {
        let mut app = roofed();
        let porch = json!({ "polygon": [[20, 0], [26, 0], [26, 3], [20, 3]], "baseEdge": [20, 0, 26, 0], "pitch": 3, "thickness": 0.2 });
        app.run("roofplane", porch).unwrap();
        let ids: Vec<String> = app.session.doc().unwrap().arch.roofs.iter().map(|r| cadcraft_doc::arch::roof_label(r.id)).collect();
        assert_eq!(ids.len(), 2);
        let thin = |app: &CadApp| app.session.log.iter().filter(|l| l.contains("too thin for rafters")).count();
        let mut set = |id: &str, thickness: f64| {
            let (cmd, id) = if id == "r0" { ("roof.edit", id.to_string()) } else { ("roofplane.edit", format!("{id}p0")) };
            app.run(cmd, json!({ "id": id, "thickness": thickness })).unwrap();
            super::tell_notes(&mut app);
            thin(&app)
        };
        assert_eq!([set(&ids[0], 0.07), set(&ids[1], 0.07), set(&ids[1], 0.06)], [1, 2, 2]);
        assert_eq!([set(&ids[0], 0.25), set(&ids[0], 0.07)], [2, 3]);
    }

    #[test]
    fn a_spacing_of_the_whole_house_is_taken_back_by_emptying_it() {
        let mut app = roofed();
        app.run("framing", json!({ "rafterSpacing": 0.4 })).unwrap();
        let rafters =
            |app: &CadApp| super::house_rows(&app.session.doc().unwrap().arch).into_iter().find(|f| f.key == "rafterSpacing").unwrap().value;
        assert_eq!(rafters(&app), json!(0.4));
        assert!(super::can_be_empty("rafterSpacing") && super::can_be_empty("framing:studSpacing") && !super::can_be_empty("postSpacing"));
        let house = super::super::arch_fields::ArchObject {
            title: "Framing of the house",
            id: "house".into(),
            fields: super::house_rows(&app.session.doc().unwrap().arch),
        };
        let (cmd, params) = edit_call(&house, "rafterSpacing", json!(null)).unwrap();
        app.run(cmd, params).unwrap();
        assert_eq!(rafters(&app), json!(0.6096));
    }

    #[test]
    fn a_click_on_a_rafter_or_a_ceiling_joist_in_its_plan_takes_the_roof_or_the_room() {
        let mut app = roofed();
        let doc = |app: &CadApp| app.session.doc().unwrap().clone();
        let at = |app: &CadApp, framed: super::Framed, role: super::MemberRole| {
            let frame = super::HouseFrame::make(&doc(app).arch, None);
            let m = frame.members().find(|m| (m.key.host.framed, m.key.role) == (framed, role)).cloned().unwrap();
            m.board.ring.iter().fold(cadcraft_geom::Vec2::ZERO, |a, p| a + *p) / m.board.ring.len() as f64
        };
        let (rafter, joist) = (at(&app, super::Framed::Roof, super::MemberRole::Rafter), at(&app, super::Framed::Ceiling, super::MemberRole::Joist));
        assert_eq!(super::pick(&doc(&app), rafter, 0.01), None, "no plan of the frame is open");
        app.run("framing.roofs", json!({})).unwrap();
        assert_eq!(super::pick(&doc(&app), rafter, 0.01), Some(cadcraft_doc::arch::roof_handle(ArchId(0))));
        app.run("framing.ceilings", json!({})).unwrap();
        assert_eq!(super::pick(&doc(&app), joist, 0.01), Some(cadcraft_doc::arch::room_handle(ArchId(0))));
        assert_eq!(super::pick(&doc(&app), cadcraft_geom::Vec2::new(90.0, 0.0), 0.01), None);
    }

    /// Properties count the changes by hand of a wall, and Drop forgets those that have no place any more.
    #[test]
    fn properties_say_how_many_changes_sleep() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        let mut app = CadApp::new(Session::default(), Services::default());
        let corners = json!([[0, 0], [6, 0], [6, 4], [0, 4]]);
        app.run("wall", json!({ "points": corners, "closed": true, "thickness": 0.2, "exterior": true })).unwrap();
        app.run("window", json!({ "wall": "w0", "offset": 3.0, "width": 1.2, "height": 1.2, "sill": 0.9 })).unwrap();
        app.run("roomdetect", json!({})).unwrap();
        app.run("framing", json!({ "enabled": true })).unwrap();
        let (wall, room) = (arch_handle(ArchId(0)), cadcraft_doc::arch::room_handle(ArchId(0)));
        let hand = |app: &CadApp, h| super::by_hand(&app.session.doc().unwrap().arch, h).map(|b| (b.changes, b.sleeping));
        assert_eq!(hand(&app, wall), None);
        let list = app.run("arch.inspect", json!({ "framing": true, "members": true })).unwrap()["framing"]["memberList"].clone();
        let id = |start: &str| list.as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).filter(|i| i.starts_with(start)).nth(1).unwrap();
        let header = list.as_array().unwrap().iter().find(|m| m["id"].as_str().unwrap().starts_with("w0/header@")).unwrap();
        app.run("member.edit", json!({ "id": id("w0/stud@"), "offset": 0.1 })).unwrap();
        app.run("member.delete", json!({ "id": id("w0/stud@") })).unwrap();
        app.run("member.edit", json!({ "id": header["id"], "size": "2x12" })).unwrap();
        app.run("member.edit", json!({ "id": id("r0/joist@"), "size": "2x12" })).unwrap();
        assert_eq!((hand(&app, wall), hand(&app, room)), (Some((2, 0)), Some((1, 0))));
        // Without the window the change of its header sleeps.
        app.run("opening.delete", json!({ "id": "o0" })).unwrap();
        assert_eq!((hand(&app, wall), hand(&app, room)), (Some((2, 1)), Some((1, 0))));
        let mut h = Harness::builder().with_size(egui::vec2(420.0, 2000.0)).build_ui_state(
            move |ui, app: &mut CadApp| {
                super::super::arch_fields::section(ui, app, wall, 2, 3);
            },
            app,
        );
        h.run();
        h.get_by_label("1 change has no place any more");
        h.get_by_label("Drop").click();
        h.run();
        assert!(h.query_by_label("Drop").is_none());
        assert_eq!((hand(h.state(), wall), hand(h.state(), room)), (Some((1, 0)), Some((1, 0))));
    }
}
