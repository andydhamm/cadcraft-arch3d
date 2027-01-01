//! A project item as a drawing to look at: what the small pictures of the project browser draw.
//! No command, no session, nothing that needs the UI: it runs on another thread.

use std::borrow::Cow;
use std::collections::HashSet;

use cadcraft_doc::arch::{PlanKind, PlanView, ProjectKind, ProjectRef, SheetSource};
use cadcraft_doc::{Drawing, Space};
use cadcraft_geom::{Bounds2, Vec2};
use cadcraft_render::{DImage, DisplayList, Kind};

use super::planview::apply_plan_view;
use super::sheets::{frame_of, plan_frame};

/// What a project item shows: a window of a space of a drawing.
#[derive(Clone, Debug)]
pub struct Seen<'a> {
    /// The drawing to draw: the one asked about, or a copy with its layers as the item has them.
    pub doc: Cow<'a, Drawing>,
    /// The model or a layout.
    pub space: Space,
    /// What to draw of it, in the units of that space.
    pub window: Bounds2,
}

/// No window is wider than this.
const WIDEST: f64 = 1e7;
/// What opening a view, a layout or the file itself leaves in the header. None of it changes what is drawn.
const OPENED: [&str; 9] = ["CLAYER", "TEXTSTYLE", "DIMSTYLE", "VIEWCTR", "VIEWSIZE", "TILEMODE", "CTAB", "TDUPDATE", "TDUUPDATE"];

/// What `item` shows, or why it shows nothing (English, a sentence without a full stop).
pub fn seen<'a>(d: &'a Drawing, item: &ProjectRef) -> Result<Seen<'a>, String> {
    let gone = || format!("There is no {item} in the drawing");
    let key = item.key.as_str();
    let (doc, space, window) = match item.kind {
        ProjectKind::Plan => {
            let view = d.arch.plan_view(key).ok_or_else(gone)?;
            (with_plan(d, view, view.level), Space::Model, plan_frame(d, &view.name, view.level))
        }
        ProjectKind::Level => {
            let level = key.parse().ok().and_then(|i| d.arch.level(i)).ok_or_else(gone)?;
            let view = plan_of_level(d, level.index, &level.name).ok_or_else(gone)?;
            (with_plan(d, view, Some(level.index)), Space::Model, plan_frame(d, &view.name, Some(level.index)))
        }
        ProjectKind::View | ProjectKind::Schedule => (d.shown_on(true), Space::Model, bounds_of(d, item).ok_or_else(nothing)?),
        ProjectKind::Sheet | ProjectKind::Layout => {
            let layout = d.layout(key).ok_or_else(gone)?;
            if layout.entities.is_empty() {
                return Err("This layout is empty".into());
            }
            let paper = cadcraft_render::paper::sheet(d, &layout.name).ok_or_else(gone)?;
            (d.shown_on(true), Space::Paper(layout.name.clone()), paper.bounds())
        }
        ProjectKind::Saved => {
            let v = d.views.iter().find(|v| v.name.eq_ignore_ascii_case(key)).ok_or_else(gone)?;
            let space = match &v.layout {
                Some(name) => Space::Paper(d.layout(name).ok_or_else(gone)?.name.clone()),
                None => Space::Model,
            };
            let half = Vec2::new(v.width.abs(), v.height.abs()) * 0.5;
            (d.shown_on(true), space, Bounds2::from_points([v.center - half, v.center + half]))
        }
        ProjectKind::Camera => return Err("A camera has a picture of its own".into()),
    };
    let (w, h) = (window.width(), window.height());
    let fits = |v: f64| v.is_finite() && v > 0.0 && v <= WIDEST;
    let there = !window.is_empty() && window.min.is_finite() && window.max.is_finite() && fits(w) && fits(h);
    if there { Ok(Seen { doc, space, window }) } else { Err(nothing()) }
}

fn nothing() -> String {
    "There is nothing to show yet".into()
}

/// A copy of `d` with the plan view `view` open, and the floor `level` shown when it is one.
fn with_plan<'a>(d: &Drawing, view: &PlanView, level: Option<u32>) -> Cow<'a, Drawing> {
    let mut doc = d.clone();
    apply_plan_view(&mut doc, view);
    doc.arch.plan_level = level.or(doc.arch.plan_level);
    Cow::Owned(doc)
}

/// The plan view that shows the floor `level`: the one made for it, else of its name, else the general one, else any.
/// Which of them is open does not matter, or opening another would change the picture.
fn plan_of_level<'a>(d: &'a Drawing, level: u32, name: &str) -> Option<&'a PlanView> {
    let own = d.arch.plan_views.iter().find(|v| v.level == Some(level) && v.kind == PlanKind::Floor);
    own.or_else(|| d.arch.plan_view(name)).or_else(|| d.arch.plan_view("Floor Plan")).or_else(|| d.arch.plan_views.first())
}

/// Where a view or a schedule is drawn in the model, with the margin it has on a sheet.
pub(crate) fn bounds_of(d: &Drawing, item: &ProjectRef) -> Option<Bounds2> {
    let source = match item.kind {
        ProjectKind::View => SheetSource::View { id: d.arch.view_by_label(&item.key)?.id },
        ProjectKind::Schedule => SheetSource::Schedule { id: d.arch.schedule_by_ref(&item.key)?.id },
        _ => return None,
    };
    Some(frame_of(d, &source)).filter(|b| !b.is_empty())
}

/// Whether `item` looks the same in both drawings. A wrong `false` costs a picture, a wrong `true` shows an old one, so
/// whatever is not known to change nothing counts as a change.
pub fn same_to_see(a: &Drawing, b: &Drawing, item: &ProjectRef) -> bool {
    let (a, b) = match (seen(a, item), seen(b, item)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(a), Err(b)) => return a == b,
        _ => return false,
    };
    let near = |p: Vec2, q: Vec2| (p.x - q.x).abs() < 1e-9 && (p.y - q.y).abs() < 1e-9;
    if a.space != b.space || !near(a.window.min, b.window.min) || !near(a.window.max, b.window.max) {
        return false;
    }
    // A table stands beside the house: what is built there changes nothing unless it is drawn in the table's window.
    let drawn = |s: &Seen| cadcraft_render::build(&s.doc, &s.space, &cadcraft_render::Options { view: Some(s.window), ..Default::default() });
    let as_drawn = item.kind == ProjectKind::Schedule && same_inside(&drawn(&a), &drawn(&b), &a.window);
    as_drawn || {
        let (mut a, mut b) = (a.doc.into_owned(), b.doc.into_owned());
        even_out(&mut a, item);
        even_out(&mut b, item);
        keep_common_layers(&mut a, &mut b);
        a == b
    }
}

/// Take out of `d` what opening things changes and the picture of `item` does not show.
fn even_out(d: &mut Drawing, item: &ProjectRef) {
    // These show the model as it is: the chosen floor, and the words of the plan that is open.
    let as_it_is = match item.kind {
        ProjectKind::Saved | ProjectKind::Layout => true,
        // A sheet shows each plan with a floor of its own, or the chosen one.
        ProjectKind::Sheet => d.arch.sheet(&item.key).is_none_or(|s| {
            let own = |view: &str| d.arch.plan_view(view).is_some_and(|v| v.level.is_some());
            s.views.iter().any(|v| matches!(&v.source, SheetSource::Plan { view, level: None } if !own(view)))
        }),
        _ => false,
    };
    // A plan has its own floor by now, or shows the chosen one.
    if !as_it_is && !matches!(item.kind, ProjectKind::Plan | ProjectKind::Level) {
        d.arch.plan_level = None;
    }
    if !as_it_is {
        d.arch.active_plan_view = None;
    }
    d.arch.open_plan_views.clear();
    d.arch.active_camera = None;
    d.arch.cameras.clear();
    d.arch.plan_layers.clear();
    d.arch.plan_layers_kept = false;
    d.arch.project_pins.clear();
    d.arch.plan_views.iter_mut().for_each(|v| v.zoom = None);
    d.arch_revision = 0;
    d.header.vars.retain(|name, _| !OPENED.contains(&name.as_str()));
    d.handseed = 0;
    d.handle_floor = Default::default();
    d.passed_over.clear();
    d.active_layout = None;
    d.layouts.iter_mut().for_each(|l| l.view = None);
    d.vports.clear();
}

/// Leave only the layers that both have: a plan view makes the one for its notes when it is opened first. What lies on any
/// other is in one of the drawings only, and that is seen by itself.
fn keep_common_layers(a: &mut Drawing, b: &mut Drawing) {
    let names = |d: &Drawing| d.layers.iter().map(|l| l.name.to_ascii_lowercase()).collect::<HashSet<String>>();
    let both: HashSet<String> = names(a).intersection(&names(b)).cloned().collect();
    for d in [a, b] {
        d.layers.retain(|l| both.contains(&l.name.to_ascii_lowercase()));
    }
}

/// Whether both lists draw the same inside `window`, in the same order.
fn same_inside(a: &DisplayList, b: &DisplayList, window: &Bounds2) -> bool {
    if a.truncated || b.truncated {
        return false;
    }
    inside(a, window).eq(inside(b, window))
}

/// A thing drawn: how, along which points, and the picture it is when it is one. Not whose it is.
type Drawn<'a> = ((cadcraft_color::Rgb, bool, f32, u8, Kind), &'a [Vec2], Option<&'a DImage>);

fn inside<'a>(list: &'a DisplayList, window: &Bounds2) -> impl Iterator<Item = Drawn<'a>> {
    // Lines are as wide as their pens, and those of a picture are some pixels at most.
    let window = window.expand(window.width().max(window.height()) * 0.02);
    list.prims.iter().filter_map(move |p| {
        let points = list.points(p);
        let at = Bounds2::from_points(points.iter().copied());
        if !matches!(p.kind, Kind::Infinite { .. }) && !at.intersects(&window) {
            return None;
        }
        let (kind, image) = match p.kind {
            Kind::Image { index } => (Kind::Image { index: 0 }, list.images.get(index as usize)),
            kind => (kind, None),
        };
        Some(((p.color, p.aci7, p.lw, p.transparency, kind), points, image))
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::Session;
    use cadcraft_doc::arch::LayerLook;
    use cadcraft_doc::{NamedView, Wall};
    use serde_json::json;

    fn house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2, "height": 2.7})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 3, "width": 0.9})).unwrap();
        s
    }

    fn item(s: &str) -> ProjectRef {
        ProjectRef::parse(s).unwrap()
    }

    fn doc(s: &Session) -> Drawing {
        s.doc().unwrap().clone()
    }

    /// The same house after one more step.
    fn after(s: &mut Session, command: &str, params: serde_json::Value) -> Drawing {
        s.execute(command, &params).unwrap();
        doc(s)
    }

    #[test]
    fn a_plan_view_is_seen_with_its_own_layers() {
        let mut s = house();
        s.execute("planview.open", &json!({"name": "Working"})).unwrap();
        let d = doc(&s);
        for v in &d.arch.plan_views {
            let got = seen(&d, &item(&format!("plan:{}", v.name))).unwrap();
            let mut want = d.clone();
            apply_plan_view(&mut want, v);
            let looks = |d: &Drawing| d.layers.iter().map(|l| (l.name.clone(), LayerLook::of(l))).collect::<Vec<_>>();
            assert_eq!(looks(&got.doc), looks(&want), "{}", v.name);
            assert_eq!(got.space, Space::Model);
            assert!(got.window.width() > 10.0 && got.window.height() > 8.0, "{:?}", got.window);
        }
        assert!(seen(&d, &item("plan:Nowhere")).unwrap_err().contains("plan:Nowhere"));
    }

    /// The chosen floor does not matter for a level, and each level is found by its number.
    #[test]
    fn a_level_is_seen_by_itself() {
        let mut s = house();
        s.execute("level", &json!({"above": 0, "name": "Upper"})).unwrap();
        s.execute("wall", &json!({"points": [[20, 0], [24, 0]], "thickness": 0.2, "height": 2.7, "level": 1})).unwrap();
        let d = doc(&s);
        let of = |n: u32| seen(&d, &item(&format!("level:{n}"))).unwrap();
        assert_eq!((of(0).doc.arch.plan_level, of(1).doc.arch.plan_level), (Some(0), Some(1)));
        assert!(of(0).window.max.x < 15.0 && of(1).window.min.x > 15.0, "{:?} {:?}", of(0).window, of(1).window);
        let mut other = d.clone();
        other.arch.plan_level = Some(0);
        assert!(same_to_see(&d, &other, &item("level:1")));
        assert!(seen(&d, &item("level:9")).is_err());
    }

    #[test]
    fn opening_another_view_changes_no_picture() {
        let mut s = house();
        s.execute("schedule", &json!({"kind": "door"})).unwrap();
        s.execute("elevation", &json!({"look": [0, 1], "at": [30, 0]})).unwrap();
        s.execute("planview.open", &json!({"name": "Floor Plan"})).unwrap();
        let before = doc(&s);
        let names: Vec<String> = before.arch.plan_views.iter().map(|v| v.name.clone()).collect();
        assert!(names.len() > 2, "{names:?}");
        let mut items: Vec<String> = names.iter().map(|n| format!("plan:{n}")).collect();
        items.extend(["level:0", "view:v0", "schedule:sc0"].map(String::from));
        for open in &names {
            let now = after(&mut s, "planview.open", json!({ "name": open }));
            for i in &items {
                assert!(seen(&now, &item(i)).is_ok(), "{i}: {:?}", seen(&now, &item(i)).err());
                assert!(same_to_see(&before, &now, &item(i)), "{i} with {open} open");
            }
        }
    }

    #[test]
    fn a_new_wall_changes_the_plan_and_not_a_schedule_of_sheets() {
        let mut s = house();
        s.execute("schedule", &json!({"kind": "sheet", "at": [40, 0]})).unwrap();
        s.execute("schedule", &json!({"kind": "door", "at": [60, 0]})).unwrap();
        let before = doc(&s);
        let now = after(&mut s, "wall", json!({"points": [[5, 0], [5, 8]], "thickness": 0.1, "height": 2.7}));
        assert!(!same_to_see(&before, &now, &item("plan:Floor Plan")));
        assert!(!same_to_see(&before, &now, &item("level:0")));
        assert!(same_to_see(&before, &now, &item("schedule:sc0")));
        // Another door is another row of the one table and not of the other; a wall through the table is in its picture.
        let door = after(&mut s, "door", json!({"wall": "w2", "offset": 3, "width": 0.8}));
        assert!(!same_to_see(&now, &door, &item("schedule:sc1")));
        assert!(same_to_see(&now, &door, &item("schedule:sc0")));
        let c = seen(&door, &item("schedule:sc1")).unwrap().window.center();
        let across = after(&mut s, "wall", json!({"points": [[c.x - 9.0, c.y], [c.x + 9.0, c.y]], "thickness": 0.1, "height": 2.7}));
        assert!(!same_to_see(&door, &across, &item("schedule:sc1")));
    }

    /// The scale of dashed lines is in the picture; the current layer, the zoom and the time of the last change are not.
    #[test]
    fn a_setting_that_is_drawn_counts() {
        let d = doc(&house());
        let (mut other, plan) = (d.clone(), item("plan:Floor Plan"));
        other.header.set_saved_view(Vec2::new(3.0, 3.0), 2.0);
        other.header.set_f64("TDUPDATE", 1.0);
        other.arch.plan_views.iter_mut().for_each(|v| v.zoom = Some(Default::default()));
        assert!(same_to_see(&d, &other, &plan));
        other.header.set_f64("LTSCALE", 7.0);
        assert!(!same_to_see(&d, &other, &plan));
    }

    #[test]
    fn an_empty_layout_says_so() {
        let d = doc(&house());
        let name = d.layouts.iter().next().unwrap().name.clone();
        assert_eq!(seen(&d, &item(&format!("layout:{name}"))).unwrap_err(), "This layout is empty");
        assert_eq!(seen(&d, &item("camera:Any")).unwrap_err(), "A camera has a picture of its own");
    }

    #[test]
    fn a_hostile_window_is_refused() {
        assert_eq!(seen(&Drawing::blank_metric(), &item("plan:Floor Plan")).unwrap_err(), nothing());
        for (center, size) in [(0.0, f64::NAN), (f64::INFINITY, 1.0), (0.0, 1e8), (0.0, 0.0), (1e300, 1.0), (0.0, f64::INFINITY)] {
            let mut d = doc(&house());
            d.views.push(NamedView { name: "Bad".into(), center: Vec2::new(center, 0.0), width: size, height: size, ..Default::default() });
            assert_eq!(seen(&d, &item("saved:bad")).unwrap_err(), nothing(), "{center} {size}");
        }
        let mut d = doc(&house());
        d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(1e9, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        assert_eq!(seen(&d, &item("plan:Floor Plan")).unwrap_err(), nothing());
    }

    #[test]
    fn a_saved_view_is_its_window() {
        let mut d = doc(&house());
        d.views.push(NamedView { name: "Door".into(), center: Vec2::new(3.0, 0.0), width: 4.0, height: 2.0, ..Default::default() });
        let w = seen(&d, &item("saved:Door")).unwrap().window;
        assert_eq!((w.min, w.max), (Vec2::new(1.0, -1.0), Vec2::new(5.0, 1.0)));
    }
}
