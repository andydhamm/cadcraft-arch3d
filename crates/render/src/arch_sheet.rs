use cadcraft_doc::arch::sheet::{LINK_SHEET_VIEW, read_link};
use cadcraft_doc::arch::{PlanLayer, SheetSource};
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
    PlanLayer::give_back_all(&d.arch.plan_layers, &mut local.layers);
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
    plan.apply_layers(&mut local.layers);
    local.arch.active_plan_view = Some(plan.name.clone());
    Some(local)
}

/// A clone of `d` with every layer as the open plan view found it, for what lies on a sheet itself: its title block, its
/// schedules. `None` when no layer was changed.
pub(crate) fn as_found(d: &Drawing) -> Option<Drawing> {
    (!d.arch.plan_layers.is_empty()).then(|| {
        let mut local = d.clone();
        PlanLayer::give_back_all(&d.arch.plan_layers, &mut local.layers);
        local
    })
}

/// A clone of `d` with the layers of the view `id` as the open plan view found them: its rules are about the plan, not
/// about the elevations on a sheet. `None` when it changed none of them.
fn view_layers_on(d: &Drawing, id: cadcraft_doc::ArchId) -> Option<Drawing> {
    let layers = d.arch.view(id)?.layers();
    let changed: Vec<_> = d.arch.plan_layers.iter().filter(|c| layers.iter().any(|l| l.eq_ignore_ascii_case(&c.name))).collect();
    if changed.is_empty() {
        return None;
    }
    let mut local = d.clone();
    for c in changed {
        if let Some(l) = local.layer_mut(&c.name) {
            c.give_back(l);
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
    fn a_view_on_a_sheet_has_its_layers_as_the_open_plan_found_them() {
        use cadcraft_doc::arch::{ArchView, LAYER_ELEV_PATTERN, LayerLook};
        let look = |on, transparency| LayerLook { on, transparency, ..Default::default() };
        let mut d = Drawing::new_metric();
        let id = d.arch.push_view(ArchView { name: "South".into(), ..Default::default() }).unwrap();
        for l in ["A-ELEV", "A-ANNO-DIMS", LAYER_ELEV_PATTERN, "A-WALL"] {
            d.ensure_layer(l);
            d.layer_mut(l).unwrap().on = false;
        }
        d.arch.active_plan_view = Some("Roof Plan".into());
        assert!(view_layers_on(&d, id).is_none(), "the plan changed none of them: one's own choice");
        d.arch.plan_layers = vec![PlanLayer::new("A-WALL".into(), look(true, 0), look(false, 0))];
        assert!(view_layers_on(&d, id).is_none(), "no layer of the view");
        d.arch.plan_layers = ["A-ELEV", "a-anno-dims"].map(|l| PlanLayer::new(l.into(), look(true, 40), look(false, 0))).to_vec();
        let local = view_layers_on(&d, id).unwrap();
        let seen = |l: &str| local.layer(l).map(|l| (l.on, l.transparency)).unwrap();
        assert_eq!((seen("A-ELEV"), seen("A-ANNO-DIMS")), ((true, 40), (true, 40)), "as they were");
        assert_eq!((seen(LAYER_ELEV_PATTERN), seen("A-WALL")), ((false, 0), (false, 0)), "that one turned off");
        // What one changed since is one's own.
        d.layer_mut("A-ELEV").unwrap().transparency = 70;
        assert_eq!(view_layers_on(&d, id).unwrap().layer("A-ELEV").unwrap().transparency, 70);
    }
}
