//! A project item as a drawing to look at: what the small pictures of the project browser draw.
//! No command, no session, nothing that needs the UI: it runs on another thread.

use std::borrow::Cow;

use cadcraft_doc::arch::{ArchId, ProjectKind, ProjectRef};
use cadcraft_doc::{Drawing, Space};
use cadcraft_geom::{Bounds2, Vec2};

use super::planview::apply_plan_view;
use super::sheets::{frame_of, plan_frame, schedule_extents};

/// What a project item shows: the drawing to render, the space, and the window to render.
pub struct Seen<'a> {
    /// The drawing to render (borrowed or cloned).
    pub doc: Cow<'a, Drawing>,
    /// The space to render (model or a layout).
    pub space: Space,
    /// The window to render, in the space's coordinates.
    pub window: Bounds2,
}

/// What `item` shows, or why it shows nothing (English, a sentence without a full stop).
pub fn seen<'a>(d: &'a Drawing, item: &ProjectRef) -> Result<Seen<'a>, String> {
    match item.kind {
        ProjectKind::PlanView => {
            let name = item.name.as_deref().ok_or("no plan view name")?;
            let view = d.arch.plan_view(name).ok_or_else(|| format!("no plan view `{name}`"))?;
            let mut doc = d.clone();
            apply_plan_view(&mut doc, view);
            let window = plan_frame(d, name, view.level);
            check_window(&window)?;
            Ok(Seen { doc: Cow::Owned(doc), space: Space::Model, window })
        }
        ProjectKind::Floor => {
            let level = item.level.ok_or("no floor level")?;
            let mut doc = d.clone();
            let name = level_name(&doc, level);
            let view = doc
                .arch
                .plan_view(&name)
                .or_else(|| doc.arch.plan_view("Floor Plan"))
                .or_else(|| doc.arch.plan_views.first())
                .ok_or("no plan view for this level")?;
            apply_plan_view(&mut doc, view);
            doc.arch.plan_level = Some(level);
            let window = plan_frame(&doc, &view.name, Some(level));
            check_window(&window)?;
            Ok(Seen { doc: Cow::Owned(doc), space: Space::Model, window })
        }
        ProjectKind::View | ProjectKind::Schedule => {
            let window = bounds_of(d, item).ok_or("There is nothing to show yet")?;
            check_window(&window)?;
            Ok(Seen { doc: Cow::Borrowed(d), space: Space::Model, window })
        }
        ProjectKind::Sheet | ProjectKind::Layout => {
            let name = item.name.as_deref().ok_or("no sheet or layout name")?;
            let window = cadcraft_render::paper::sheet(d, name).map(|s| s.bounds()).ok_or_else(|| format!("no layout `{name}`"))?;
            if item.kind == ProjectKind::Layout && d.layout(name).map_or(true, |l| l.entities.is_empty()) {
                return Err("This layout is empty".into());
            }
            check_window(&window)?;
            Ok(Seen { doc: Cow::Borrowed(d), space: Space::Paper(name.to_string()), window })
        }
        ProjectKind::SavedView => {
            let name = item.name.as_deref().ok_or("no saved view name")?;
            let sv = d.arch.saved_views.iter().find(|sv| sv.name == name).ok_or_else(|| format!("no saved view `{name}`"))?;
            let window = Bounds2::new(
                Vec2::new(sv.center[0] - sv.width / 2.0, sv.center[1] - sv.height / 2.0),
                Vec2::new(sv.center[0] + sv.width / 2.0, sv.center[1] + sv.height / 2.0),
            );
            check_window(&window)?;
            Ok(Seen { doc: Cow::Borrowed(d), space: sv.space.clone(), window })
        }
        ProjectKind::Camera => Err("A camera has a picture of its own".into()),
        ProjectKind::Framing => {
            let name = item.name.as_deref().ok_or("no framing name")?;
            let view = d.arch.plan_view(name).ok_or_else(|| format!("no plan view `{name}`"))?;
            let mut doc = d.clone();
            apply_plan_view(&mut doc, view);
            let window = plan_frame(d, name, view.level);
            check_window(&window)?;
            Ok(Seen { doc: Cow::Owned(doc), space: Space::Model, window })
        }
    }
}

/// Whether `item` looks the same in both drawings.
pub fn same_to_see(a: &Drawing, b: &Drawing, item: &ProjectRef) -> bool {
    let sa = seen(a, item);
    let sb = seen(b, item);
    match (sa, sb) {
        (Err(ea), Err(eb)) => ea == eb,
        (Ok(sa), Ok(sb)) => {
            if sa.space != sb.space {
                return false;
            }
            if !bounds_equal(&sa.window, &sb.window) {
                return false;
            }
            drawings_same_for_item(&sa.doc, &sb.doc, item)
        }
        _ => false,
    }
}

/// Where a view or a schedule is drawn in the model.
pub(crate) fn bounds_of(d: &Drawing, item: &ProjectRef) -> Option<Bounds2> {
    match item.kind {
        ProjectKind::View => {
            let id = item.id?;
            let v = d.arch.view(id)?;
            let [x0, y0, x1, y1] = v.bounds()?;
            Some(Bounds2::from_points([Vec2::new(x0, y0), Vec2::new(x1, y1)]).expand(1.5))
        }
        ProjectKind::Schedule => {
            let id = item.id?;
            let b = schedule_extents(d, id);
            if b.is_empty() { None } else { Some(b.expand(0.2)) }
        }
        _ => None,
    }
}

fn level_name(d: &Drawing, level: u32) -> String {
    d.arch.levels.get(level as usize).map(|l| l.name.clone()).unwrap_or_default()
}

fn check_window(w: &Bounds2) -> Result<(), String> {
    if w.is_empty() || !w.min.is_finite() || !w.max.is_finite() {
        return Err("There is nothing to show yet".into());
    }
    let diag = w.width().max(w.height());
    if !diag.is_finite() || diag > 1e7 {
        return Err("There is nothing to show yet".into());
    }
    Ok(())
}

fn bounds_equal(a: &Bounds2, b: &Bounds2) -> bool {
    let tol = 1e-9;
    (a.min.x - b.min.x).abs() < tol && (a.min.y - b.min.y).abs() < tol && (a.max.x - b.max.x).abs() < tol && (a.max.y - b.max.y).abs() < tol
}

fn drawings_same_for_item(a: &Drawing, b: &Drawing, item: &ProjectRef) -> bool {
    let mut na = a.clone();
    let mut nb = b.clone();
    // Even out what opening things changes.
    na.arch.open_plan_views = Vec::new();
    nb.arch.open_plan_views = Vec::new();
    na.arch.active_plan_view = None;
    nb.arch.active_plan_view = None;
    na.arch.active_camera = None;
    nb.arch.active_camera = None;
    match item.kind {
        ProjectKind::PlanView | ProjectKind::Floor | ProjectKind::Framing => {}
        _ => {
            na.arch.plan_level = None;
            nb.arch.plan_level = None;
        }
    }
    na.arch.plan_layers = Vec::new();
    nb.arch.plan_layers = Vec::new();
    na.arch.plan_layers_kept = false;
    nb.arch.plan_layers_kept = false;
    na.arch.project_pins = Vec::new();
    nb.arch.project_pins = Vec::new();
    na.arch_revision = 0;
    nb.arch_revision = 0;
    na.header = b.header.clone();
    nb.header = b.header.clone();
    na.handseed = 0;
    nb.handseed = 0;
    na.handle_floor = 0;
    nb.handle_floor = 0;
    na.passed_over = 0;
    nb.passed_over = 0;
    na.active_layout = None;
    nb.active_layout = None;
    for v in &mut na.arch.plan_views {
        v.zoom = None;
    }
    for v in &mut nb.arch.plan_views {
        v.zoom = None;
    }
    if item.kind != ProjectKind::Camera {
        na.arch.cameras = Vec::new();
        nb.arch.cameras = Vec::new();
    }
    // Layers that only one has are left out.
    let names_a: std::collections::HashSet<&str> = na.layers.iter().map(|l| l.name.as_str()).collect();
    let names_b: std::collections::HashSet<&str> = nb.layers.iter().map(|l| l.name.as_str()).collect();
    na.layers.retain(|l| names_b.contains(l.name.as_str()));
    nb.layers.retain(|l| names_a.contains(l.name.as_str()));
    na == nb
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::Wall;
    use serde_json::json;

    fn house() -> Drawing {
        let mut d = Drawing::new();
        let c = [Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0)];
        for i in 0..4 {
            d.arch.push_wall(Wall { start: c[i], end: c[(i + 1) % 4], thickness: 0.2, height: 2.7, ..Wall::default() });
        }
        d.touch_arch();
        d
    }

    #[test]
    fn a_plan_view_is_seen_with_its_own_layers() {
        let d = house();
        let item = ProjectRef::PlanView("Floor Plan".into());
        let s = seen(&d, &item).expect("Floor Plan should be seen");
        assert_eq!(s.space, Space::Model);
        assert!(!s.window.is_empty());
        // The plan view's layers should be applied (A-WALL on).
        let wall_layer = s.doc.layer("A-WALL");
        assert!(wall_layer.is_some(), "plan view should ensure A-WALL layer exists");
    }

    #[test]
    fn opening_another_view_changes_no_picture() {
        let mut d1 = house();
        let mut d2 = house();
        // Open different plan views in each.
        apply_plan_view(&mut d1, d1.arch.plan_view("Floor Plan").unwrap());
        apply_plan_view(&mut d2, d2.arch.plan_view("Reflected Ceiling").unwrap());
        let item = ProjectRef::PlanView("Floor Plan".into());
        assert!(same_to_see(&d1, &d2, &item), "opening another view should not change the Floor Plan picture");
    }

    #[test]
    fn a_new_wall_changes_the_plan_and_not_a_schedule_of_sheets() {
        let mut d1 = house();
        let mut d2 = house();
        // Add a wall to d2.
        d2.arch.push_wall(Wall { start: Vec2::new(5.0, 0.0), end: Vec2::new(5.0, 8.0), thickness: 0.1, height: 2.7, ..Wall::default() });
        d2.touch_arch();
        let plan_item = ProjectRef::PlanView("Floor Plan".into());
        assert!(!same_to_see(&d1, &d2, &plan_item), "a new wall should change the plan picture");
        // A schedule of sheets should not change (no schedule exists, so both error the same).
        let sched_item = ProjectRef::Schedule(ArchId(0));
        assert!(same_to_see(&d1, &d2, &sched_item), "a new wall should not change a schedule picture");
    }

    #[test]
    fn an_empty_layout_says_so() {
        let d = house();
        let item = ProjectRef::Layout("Model".into());
        let result = seen(&d, &item);
        assert!(result.is_err(), "empty layout should error");
        assert_eq!(result.unwrap_err(), "This layout is empty");
    }

    #[test]
    fn a_hostile_window_is_refused() {
        // A drawing with no walls: plan_frame returns an empty window.
        let d = Drawing::new();
        let item = ProjectRef::PlanView("Floor Plan".into());
        let result = seen(&d, &item);
        assert!(result.is_err(), "empty drawing should error");
        assert_eq!(result.unwrap_err(), "There is nothing to show yet");
    }
}
