use cadcraft_doc::arch::SheetSource;
use cadcraft_doc::arch::sheet::{LINK_SHEET_VIEW, read_link};
use cadcraft_doc::{Drawing, Entity};

/// A clone of `d` set to the named plan view this sheet viewport shows, else `None`.
///
/// The cloned drawing keeps the active session's own view and level unchanged, but the viewport
/// path applies the plan view's layer state and plan-level rules to the copy before drawing it.
pub(crate) fn plan_view_drawing(d: &Drawing, e: &Entity) -> Option<Drawing> {
    let (role, sheet_name, number) = read_link(&e.common.xdata)?;
    if role != LINK_SHEET_VIEW {
        return None;
    }
    let sheet = d.arch.sheet(&sheet_name)?;
    let view = sheet.views.iter().find(|v| v.number == number)?;
    let (name, level) = match &view.source {
        SheetSource::Plan { view: name, level } => (name, level),
        SheetSource::View { id } => return view_layers_on(d, *id),
        _ => return None,
    };
    let plan = d.arch.plan_view(name)?;
    let mut local = d.clone();
    for layer in cadcraft_arch::plan::layers_in_use(&local.arch, plan.kind) {
        local.ensure_layer(layer.as_str());
    }
    if !plan.annotation.layer.is_empty() {
        local.ensure_layer(&plan.annotation.layer);
    }
    let view_level = plan.level.filter(|l| usize::try_from(*l).is_ok_and(|i| i < local.arch.levels.len()));
    let source_level = level.filter(|l| usize::try_from(*l).is_ok_and(|i| i < local.arch.levels.len()));
    if let Some(level) = source_level.or(view_level) {
        local.arch.plan_level = Some(level);
    }
    let _ = plan.layers.apply(&mut local.layers);
    local.arch.active_plan_view = Some(plan.name.clone());
    Some(local)
}

/// A clone of `d` with the layers of the view `id` as they are without the open plan view, which turns some off and
/// fades some: its rules are about the plan, not about the elevations on a sheet. `None` when it changes nothing.
fn view_layers_on(d: &Drawing, id: cadcraft_doc::ArchId) -> Option<Drawing> {
    let (view, plan) = (d.arch.view(id)?, cadcraft_arch::plan::active_view(&d.arch)?);
    let changed = |name: &&str| d.layer(name).is_some_and(|l| plan.undo_on(&mut l.clone()));
    let changed: Vec<&str> = view.layers().into_iter().filter(changed).collect();
    if changed.is_empty() {
        return None;
    }
    let mut local = d.clone();
    for name in changed {
        if let Some(l) = local.layer_mut(name) {
            plan.undo_on(l);
        }
    }
    Some(local)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_doc::arch::sheet::{LINK_SHEET_VIEW, SheetView, link_tags};
    use cadcraft_doc::arch::{PlanKind, PlanView, Sheet};
    use cadcraft_doc::{Entity, EntityKind, Handle, LayerState, Viewport};

    #[test]
    fn plan_viewport_hides_what_its_view_hides() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-WALL");
        d.ensure_layer("A-ROOM");
        d.arch.plan_views = vec![PlanView {
            name: "Demo".into(),
            kind: PlanKind::Floor,
            layers: LayerState {
                name: "Demo".into(),
                layers: Vec::new(),
                rules: vec![cadcraft_doc::LayerRule { pattern: "A-WALL".into(), on: Some(false), transparency: None }],
                ..Default::default()
            },
            ..PlanView::default()
        }];
        d.arch.sheets.push(Sheet {
            name: "S1".into(),
            views: vec![SheetView { number: 1, source: SheetSource::Plan { view: "Demo".into(), level: None }, ..SheetView::default() }],
            ..Sheet::default()
        });
        let mut e = Entity::new(Handle(1), EntityKind::Viewport(Viewport::default()));
        e.common.xdata = link_tags(LINK_SHEET_VIEW, "S1", 1).into_iter().collect();
        let local = plan_view_drawing(&d, &e).expect("plan sheet viewport");
        assert!(local.layer("A-WALL").is_some_and(|layer| !layer.on));
    }

    #[test]
    fn plan_viewport_draws_its_level() {
        let mut d = Drawing::new_metric();
        d.arch.levels.push(cadcraft_doc::arch::Level { index: 1, elevation: 3.0, ..cadcraft_doc::arch::Level::default() });
        d.arch.plan_views = vec![PlanView { name: "Demo".into(), kind: PlanKind::Floor, level: Some(1), ..PlanView::default() }];
        d.arch.sheets.push(Sheet {
            name: "S1".into(),
            views: vec![SheetView { number: 1, source: SheetSource::Plan { view: "Demo".into(), level: None }, ..SheetView::default() }],
            ..Sheet::default()
        });
        let mut e = Entity::new(Handle(2), EntityKind::Viewport(Viewport::default()));
        e.common.xdata = link_tags(LINK_SHEET_VIEW, "S1", 1).into_iter().collect();
        let local = plan_view_drawing(&d, &e).expect("plan sheet viewport");
        assert_eq!(local.arch.plan_level, Some(1));
    }

    #[test]
    fn plan_viewport_annotates_with_its_view() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ANNO-NOTE");
        d.arch.plan_views = vec![PlanView {
            name: "Demo".into(),
            kind: PlanKind::Floor,
            annotation: cadcraft_doc::arch::AnnotationSet { layer: "A-ANNO-NOTE".into(), ..cadcraft_doc::arch::AnnotationSet::default() },
            ..PlanView::default()
        }];
        d.arch.sheets.push(Sheet {
            name: "S1".into(),
            views: vec![SheetView { number: 1, source: SheetSource::Plan { view: "Demo".into(), level: None }, ..SheetView::default() }],
            ..Sheet::default()
        });
        let mut e = Entity::new(Handle(3), EntityKind::Viewport(Viewport::default()));
        e.common.xdata = link_tags(LINK_SHEET_VIEW, "S1", 1).into_iter().collect();
        let local = plan_view_drawing(&d, &e).expect("plan sheet viewport");
        assert_eq!(local.arch.active_plan_view.as_deref(), Some("Demo"));
        assert!(local.layer("A-ANNO-NOTE").is_some());
    }

    #[test]
    fn other_viewports_are_unchanged() {
        let mut d = Drawing::new_metric();
        d.arch.active_plan_view = Some("Other".into());
        d.arch.plan_level = Some(0);
        d.arch.plan_views = vec![
            PlanView { name: "Other".into(), kind: PlanKind::Floor, ..PlanView::default() },
            PlanView { name: "Demo".into(), kind: PlanKind::Floor, ..PlanView::default() },
        ];
        d.arch.sheets.push(Sheet {
            name: "S1".into(),
            views: vec![SheetView { number: 1, source: SheetSource::Plan { view: "Other".into(), level: None }, ..SheetView::default() }],
            ..Sheet::default()
        });
        let mut e = Entity::new(Handle(4), EntityKind::Viewport(Viewport::default()));
        e.common.xdata = link_tags(LINK_SHEET_VIEW, "S1", 1).into_iter().collect();
        let local = plan_view_drawing(&d, &e).expect("plan sheet viewport");
        assert_eq!(d.arch.active_plan_view.as_deref(), Some("Other"));
        assert_eq!(local.arch.active_plan_view.as_deref(), Some("Other"));
    }

    #[test]
    fn a_dangling_link_draws_the_plain_model() {
        let mut d = Drawing::new_metric();
        d.arch.plan_views = vec![PlanView { name: "Demo".into(), kind: PlanKind::Floor, ..PlanView::default() }];
        d.arch.sheets.push(Sheet {
            name: "S1".into(),
            views: vec![SheetView { number: 1, source: SheetSource::Plan { view: "Missing".into(), level: None }, ..SheetView::default() }],
            ..Sheet::default()
        });
        let mut e = Entity::new(Handle(5), EntityKind::Viewport(Viewport::default()));
        e.common.xdata = link_tags(LINK_SHEET_VIEW, "S1", 1).into_iter().collect();
        assert!(plan_view_drawing(&d, &e).is_none());
    }

    #[test]
    fn plan_viewport_source_level_overrides_view_level() {
        let mut d = Drawing::new_metric();
        d.arch.levels.push(cadcraft_doc::arch::Level { index: 0, elevation: 0.0, ..cadcraft_doc::arch::Level::default() });
        d.arch.levels.push(cadcraft_doc::arch::Level { index: 1, elevation: 3.0, ..cadcraft_doc::arch::Level::default() });
        d.arch.levels.push(cadcraft_doc::arch::Level { index: 2, elevation: 6.0, ..cadcraft_doc::arch::Level::default() });
        d.arch.plan_views = vec![PlanView { name: "Demo".into(), kind: PlanKind::Floor, level: Some(1), ..PlanView::default() }];
        d.arch.sheets.push(Sheet {
            name: "S1".into(),
            views: vec![SheetView { number: 1, source: SheetSource::Plan { view: "Demo".into(), level: Some(2) }, ..SheetView::default() }],
            ..Sheet::default()
        });
        let mut e = Entity::new(Handle(1), EntityKind::Viewport(Viewport::default()));
        e.common.xdata = link_tags(LINK_SHEET_VIEW, "S1", 1).into_iter().collect();
        let local = plan_view_drawing(&d, &e).expect("plan sheet viewport");
        assert_eq!(local.arch.plan_level, Some(2));
    }

    #[test]
    fn viewport_without_link_returns_none() {
        let d = Drawing::new_metric();
        let e = Entity::new(Handle(1), EntityKind::Viewport(Viewport::default()));
        assert!(plan_view_drawing(&d, &e).is_none());
    }

    #[test]
    fn viewport_with_wrong_link_role_returns_none() {
        let d = Drawing::new_metric();
        let mut e = Entity::new(Handle(1), EntityKind::Viewport(Viewport::default()));
        e.common.xdata = link_tags("", "S1", 1).into_iter().collect();
        assert!(plan_view_drawing(&d, &e).is_none());
    }

    #[test]
    fn out_of_bounds_level_leaves_plan_level_unchanged() {
        let mut d = Drawing::new_metric();
        d.arch.plan_level = Some(0);
        d.arch.levels.push(cadcraft_doc::arch::Level { index: 0, elevation: 0.0, ..cadcraft_doc::arch::Level::default() });
        d.arch.plan_views = vec![PlanView { name: "Demo".into(), kind: PlanKind::Floor, level: Some(99), ..PlanView::default() }];
        d.arch.sheets.push(Sheet {
            name: "S1".into(),
            views: vec![SheetView { number: 1, source: SheetSource::Plan { view: "Demo".into(), level: None }, ..SheetView::default() }],
            ..Sheet::default()
        });
        let mut e = Entity::new(Handle(1), EntityKind::Viewport(Viewport::default()));
        e.common.xdata = link_tags(LINK_SHEET_VIEW, "S1", 1).into_iter().collect();
        let local = plan_view_drawing(&d, &e).expect("plan sheet viewport");
        assert_eq!(local.arch.plan_level, Some(0));
    }

    #[test]
    fn multiple_layer_rules_all_applied() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-WALL");
        d.ensure_layer("A-ROOM");
        d.ensure_layer("A-DOOR");
        d.arch.plan_views = vec![PlanView {
            name: "Demo".into(),
            kind: PlanKind::Floor,
            layers: LayerState {
                name: "Demo".into(),
                layers: Vec::new(),
                rules: vec![
                    cadcraft_doc::LayerRule { pattern: "A-WALL".into(), on: Some(false), transparency: None },
                    cadcraft_doc::LayerRule { pattern: "A-DOOR".into(), on: Some(false), transparency: None },
                ],
                ..Default::default()
            },
            ..PlanView::default()
        }];
        d.arch.sheets.push(Sheet {
            name: "S1".into(),
            views: vec![SheetView { number: 1, source: SheetSource::Plan { view: "Demo".into(), level: None }, ..SheetView::default() }],
            ..Sheet::default()
        });
        let mut e = Entity::new(Handle(1), EntityKind::Viewport(Viewport::default()));
        e.common.xdata = link_tags(LINK_SHEET_VIEW, "S1", 1).into_iter().collect();
        let local = plan_view_drawing(&d, &e).expect("plan sheet viewport");
        assert!(local.layer("A-WALL").is_some_and(|layer| !layer.on));
        assert!(local.layer("A-DOOR").is_some_and(|layer| !layer.on));
        assert!(local.layer("A-ROOM").is_some_and(|layer| layer.on));
    }

    #[test]
    fn missing_sheet_returns_none() {
        let mut d = Drawing::new_metric();
        d.arch.plan_views = vec![PlanView { name: "Demo".into(), kind: PlanKind::Floor, ..PlanView::default() }];
        let mut e = Entity::new(Handle(1), EntityKind::Viewport(Viewport::default()));
        e.common.xdata = link_tags(LINK_SHEET_VIEW, "MissingSheet", 1).into_iter().collect();
        assert!(plan_view_drawing(&d, &e).is_none());
    }

    #[test]
    fn missing_view_number_returns_none() {
        let mut d = Drawing::new_metric();
        d.arch.plan_views = vec![PlanView { name: "Demo".into(), kind: PlanKind::Floor, ..PlanView::default() }];
        d.arch.sheets.push(Sheet {
            name: "S1".into(),
            views: vec![SheetView { number: 1, source: SheetSource::Plan { view: "Demo".into(), level: None }, ..SheetView::default() }],
            ..Sheet::default()
        });
        let mut e = Entity::new(Handle(1), EntityKind::Viewport(Viewport::default()));
        e.common.xdata = link_tags(LINK_SHEET_VIEW, "S1", 99).into_iter().collect();
        assert!(plan_view_drawing(&d, &e).is_none());
    }

    #[test]
    fn a_view_on_a_sheet_keeps_the_layers_that_the_open_plan_turns_off_and_not_those_one_turned_off() {
        use cadcraft_doc::arch::{ArchView, LAYER_ELEV_PATTERN};
        let mut d = Drawing::new_metric();
        let id = d.arch.push_view(ArchView { name: "South".into(), ..Default::default() }).unwrap();
        for l in ["A-ELEV", "A-ANNO-DIMS", LAYER_ELEV_PATTERN] {
            d.ensure_layer(l);
            d.layer_mut(l).unwrap().on = false;
        }
        assert!(view_layers_on(&d, id).is_none(), "no plan view is open: one's own choice");
        d.arch.active_plan_view = Some("Roof Plan".into());
        let local = view_layers_on(&d, id).unwrap();
        assert!(["A-ELEV", "A-ANNO-DIMS", LAYER_ELEV_PATTERN].iter().all(|l| local.layer(l).unwrap().on));
        d.arch.active_plan_view = Some("Floor Plan".into());
        assert!(view_layers_on(&d, id).is_none(), "that plan shows them, so one turned them off");
        d.arch.active_plan_view = Some("Electrical".into());
        let elev = d.layer_mut("A-ELEV").unwrap();
        (elev.on, elev.transparency) = (true, 70);
        assert_eq!(view_layers_on(&d, id).unwrap().layer("A-ELEV").unwrap().transparency, 0, "that plan fades what is not electrical");
    }
}
