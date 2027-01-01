//! Saved plan views as commands: create, duplicate (`from`), edit and rename, delete, open, close
//! and list. A view is a named object in the drawing (`ArchModel::plan_views`): a level (or any
//! level), a layer state of wildcard rules and/or captured layers with transparency, an
//! annotation set (layer, text style, dimension style) and a zoom. Open views are tabs
//! (`open_plan_views`), one of them active.
//!
//! A new view copies `from` when it is given and otherwise starts from a default view: its label
//! show is the default one, so `labels.numbers` and `labels.marks` are both off until asked for.
//!
//! Every command edits clones, validates, and only then commits with one `doc_mut`, so a refusal
//! changes nothing and pushes no undo step. Nothing here calls `touch_arch`: the 2D plan is
//! rebuilt on every build, exactly as `level.show` leaves it.

use super::level_ref::level_named;
use cadcraft_doc::arch::{
    AnnotationSet, FRAMING_PLAN, LAYER_TITLE, LayerLook, MAX_PLAN_VIEWS, PlanKind, PlanLayer, PlanView, PlanViewStage, ReferenceDisplay,
    RoomLabelShow, SheetSource, ViewZoom, is_frame_layer, template_plan_views, validate_plan_view,
};
use cadcraft_doc::{Drawing, Entity, EntityKind, Layer, LayerRule, MAX_LAYER_PATTERN, MAX_LAYER_RULES, Space};
use serde_json::{Map, Value, json};

use crate::cmd::{CommandSpec, bad};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step, View};

const MENU: &str = "Plan Views";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("planview", "New Plan View", run_new)
            .menu(&["Architecture", "Views and Sheets", MENU, "New Plan View"])
            .interactive(|_| Ok(Box::new(NewView::default()))),
        CommandSpec::new("planview.edit", "Edit Plan View", run_edit).menu(&["Architecture", "Views and Sheets", MENU, "Edit Plan View"]),
        CommandSpec::new("planview.delete", "Delete Plan View", run_delete).menu(&["Architecture", "Views and Sheets", MENU, "Delete Plan View"]),
        CommandSpec::new("planview.open", "Open Plan View", run_open).menu(&["Architecture", "Views and Sheets", MENU, "Open Plan View"]),
        CommandSpec::new("planview.close", "Close Plan View", run_close).menu(&["Architecture", "Views and Sheets", MENU, "Close Plan View"]),
        CommandSpec::new("planview.list", "List Plan Views", run_list).menu(&["Architecture", "Views and Sheets", MENU, "List Plan Views"]).noundo(),
        CommandSpec::new("planview.stages", "Remodel Plan Views", run_stages).menu(&["Architecture", "Views and Sheets", MENU, "Remodel Plan Views"]),
    ]
}

/// What applying a plan view left in the layer table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ApplyReport {
    /// Layers on at transparency 0.
    pub on: usize,
    /// Layers off.
    pub off: usize,
    /// Layers on at a transparency above 0.
    pub dimmed: usize,
}

/// Create every layer the plan of `v` can draw the model's objects on (so its rules can hide
/// them), then the annotation layer when it has one. Applies nothing.
pub(crate) fn ensure_plan_layers(d: &mut Drawing, v: &PlanView) {
    for name in cadcraft_arch::plan::layers_in_use(&d.arch, v.kind) {
        ensure_plan_layer(d, &name);
    }
    if !v.annotation.layer.is_empty() {
        ensure_plan_layer(d, &v.annotation.layer);
    }
}

/// Make the layer `name` when the drawing lacks it. One of the frame of the house is off until a plan asks for it.
pub(crate) fn ensure_plan_layer(d: &mut Drawing, name: &str) {
    if d.ensure_layer(name)
        && is_frame_layer(name)
        && let Some(l) = d.layer_mut(name)
    {
        l.on = false;
    }
}

/// The layers that the sheets show something on, in their viewports too, and that are off or frozen in the layer list,
/// which is all that another program goes by: what an exported drawing says of them.
pub(crate) fn off_sheets_elsewhere(d: &Drawing) -> Option<String> {
    // Without a sheet, and with nothing that a plan view did, a layout shows what the list says.
    if d.arch.plan_layers.is_empty() && d.arch.sheets.is_empty() {
        return None;
    }
    let mut left: std::collections::BTreeSet<&str> = d.layers.iter().filter(|l| !l.visible()).map(|l| l.name.as_str()).collect();
    let mut names = std::collections::BTreeSet::new();
    let shown = d.shown_on(true);
    for layout in &d.layouts {
        // A layer that does not plot is on the sheet as well. A viewport shows nothing on a frozen one.
        let on_it = |e: &Entity| {
            let l = d.layer(&e.common.layer).filter(|l| l.frozen || !matches!(e.kind, EntityKind::Viewport(_)))?;
            (left.contains(l.name.as_str()) && shown.is_visible(e)).then_some(l.name.as_str())
        };
        let mut found: Vec<&str> = layout.entities.iter().filter_map(|e| on_it(e)).collect();
        left.retain(|n| !found.contains(n));
        if !left.is_empty() {
            found.extend(plotted_of(d, layout, &left));
        }
        left.retain(|n| !found.contains(n));
        names.extend(found);
    }
    (!names.is_empty()).then(|| {
        format!(
            "Other programs leave out what is on these layers of the sheets, as they go by the layer list, where they are off: {}. To keep \
             it, open the plan view Working or turn them on before you export.",
            names.into_iter().collect::<Vec<_>>().join(", ")
        )
    })
}

/// Which of the layers `asked` something of the sheet `layout` lies on when it is plotted. The others are frozen in its
/// viewports for that, so that nothing is worked out in vain.
fn plotted_of<'a>(d: &'a Drawing, layout: &cadcraft_doc::Layout, asked: &std::collections::BTreeSet<&str>) -> Vec<&'a str> {
    let others: Vec<String> = d.layers.iter().map(|l| &l.name).filter(|n| !asked.contains(n.as_str())).cloned().collect();
    let mut probe = d.clone();
    for e in layout.entities.iter().filter(|e| matches!(e.kind, EntityKind::Viewport(_))) {
        let freeze = |e: &mut Entity| {
            if let EntityKind::Viewport(v) = &mut e.kind {
                v.frozen_layers.extend(others.iter().cloned());
            }
        };
        // It is there: the layout it was taken from is in the copy.
        drop(probe.modify_entity(e.handle, freeze));
    }
    let list = cadcraft_render::build_plot(&probe, &Space::Paper(layout.name.clone()), &cadcraft_render::Options::default());
    let drawn: std::collections::HashSet<u32> = list.prim_layers.into_iter().collect();
    let named = drawn.into_iter().filter_map(|i| d.layers.get(usize::try_from(i).ok()?)).map(|l| l.name.as_str());
    named.filter(|n| asked.contains(n)).collect()
}

/// Make the layers that `which` accepts as the plan views found them.
fn give_back_layers(d: &mut Drawing, which: impl Fn(&Drawing, &str) -> bool) {
    let (back, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut d.arch.plan_layers).into_iter().partition(|c| which(d, &c.name));
    PlanLayer::give_back_all(&back, &mut d.layers);
    d.arch.plan_layers = stay;
}

/// Whether what is on `layer` is no part of a plan: the elevations and sections beside it, the title blocks of sheets,
/// and the frame of the house, which a plan shows only when it is asked for.
fn beside_the_plan(d: &Drawing, layer: &str) -> bool {
    let on_a_view = || d.arch.views.iter().any(|v| v.layers().iter().any(|l| l.eq_ignore_ascii_case(layer)));
    is_frame_layer(layer) || layer.eq_ignore_ascii_case(LAYER_TITLE) || on_a_view()
}

/// The layer `now` as the open plan view made it, when that is not how it was `found`.
pub(crate) fn changed(now: &Layer, found: LayerLook) -> Option<PlanLayer> {
    let made = LayerLook::of(now);
    (made != found).then(|| PlanLayer::new(now.name.clone(), found, made))
}

/// Make every layer that the elevations and sections draw on, so that one can hide it. The plan view that is open does
/// to a new one what it would have done when it was opened.
pub(crate) fn ensure_view_layers(d: &mut Drawing) {
    let names: std::collections::BTreeSet<String> = d.arch.views.iter().flat_map(|v| v.layers()).map(str::to_string).collect();
    let plan = cadcraft_arch::plan::active_view(&d.arch).cloned();
    for name in names {
        if !d.ensure_layer(&name) {
            continue;
        }
        let Some((plan, layer)) = plan.as_ref().zip(d.layer_mut(&name)) else { continue };
        let found = LayerLook::of(layer);
        plan.apply_layers(std::slice::from_mut(layer));
        let changed = changed(layer, found);
        d.arch.plan_layers.extend(changed);
    }
}

/// Apply `v` to the drawing: its layers, shown level, annotation defaults, and make it the active
/// tab (opening the tab when absent). Pure on the drawing; the zoom is the session's.
pub(crate) fn apply_plan_view(d: &mut Drawing, v: &PlanView) -> ApplyReport {
    give_back_layers(d, |_, _| true);
    ensure_plan_layers(d, v);
    let found: Vec<LayerLook> = d.layers.iter().map(LayerLook::of).collect();
    v.apply_layers(&mut d.layers);
    d.arch.plan_layers = d.layers.iter().zip(found).filter_map(|(l, f)| changed(l, f)).collect();
    d.arch.plan_layers_kept = true;
    if let Some(l) = v.level
        && (l as usize) < d.arch.levels.len()
    {
        d.arch.plan_level = Some(l);
    }
    let layer = d.layer(&v.annotation.layer).map(|l| l.name.clone());
    if let Some(name) = layer.filter(|_| !v.annotation.layer.is_empty()) {
        d.header.set_str("CLAYER", &name);
    }
    if !v.annotation.text_style.is_empty()
        && let Some(name) = d.text_style(&v.annotation.text_style).map(|t| t.name.clone())
    {
        d.header.set_str("TEXTSTYLE", &name);
    }
    if !v.annotation.dim_style.is_empty()
        && let Some(name) = d.dim_style(&v.annotation.dim_style).map(|t| t.name.clone())
    {
        d.header.set_str("DIMSTYLE", &name);
    }
    d.arch.active_plan_view = Some(v.name.clone());
    if !d.arch.open_plan_views.iter().any(|n| n.eq_ignore_ascii_case(&v.name)) {
        d.arch.open_plan_views.push(v.name.clone());
    }
    let mut r = ApplyReport::default();
    for l in &d.layers {
        if !l.on {
            r.off += 1;
        } else if l.transparency > 0 {
            r.dimmed += 1;
        } else {
            r.on += 1;
        }
    }
    r
}

/// Make active the open plan view pinned to `level`, opening a saved one pinned there when none
/// is open, or creating one named after the level (made unique when the name is taken). Returns
/// the name of the active view. Pure on the drawing, so the caller's command is one undo step.
pub(crate) fn activate_view_for_level(doc: &mut Drawing, level: u32) -> Result<String> {
    let Some(level_name) = doc.arch.levels.get(level as usize).map(|l| l.name.clone()) else {
        return Err(bad("level.show", format!("no level index {level}")));
    };
    let pinned = |v: &PlanView| v.level == Some(level) && v.kind == PlanKind::Floor;
    let open = doc.arch.open_plan_views.iter().find_map(|n| doc.arch.plan_view(n).filter(|v| pinned(v)).cloned());
    let existing = open.or_else(|| doc.arch.plan_views.iter().find(|v| pinned(v)).cloned());
    let view = match existing {
        Some(v) => v,
        None => {
            if doc.arch.plan_views.len() >= MAX_PLAN_VIEWS {
                return Err(bad("level.show", format!("a drawing holds at most {MAX_PLAN_VIEWS} plan views")));
            }
            let mut view = doc.arch.plan_view("Working").cloned().unwrap_or_default();
            let base = level_name.trim().to_string();
            let mut name = base.clone();
            let mut n = 2usize;
            while doc.arch.plan_views.iter().any(|v| same_name(&v.name, &name)) {
                name = format!("{base} ({n})");
                n += 1;
            }
            view.name = name;
            view.level = Some(level);
            view.kind = PlanKind::Floor;
            check("level.show", &view, doc)?;
            doc.arch.plan_views.push(view.clone());
            view
        }
    };
    apply_plan_view(doc, &view);
    Ok(view.name)
}

/// Show `v`'s zoom, when it has one, as a named view's model branch restores its area.
fn apply_zoom(s: &mut Session, v: &PlanView) -> Result<()> {
    let Some(z) = v.zoom else { return Ok(()) };
    if s.layout_space() != Space::Model && s.state()?.active_viewport().is_none() {
        crate::cmd::view::run_layout_set(s, &json!({ "name": "Model" }))?;
    }
    let (w, h) = s.viewport_px;
    let st = s.state_mut()?;
    let aspect = st.zoom_aspect(w / h.max(1.0)).max(1e-9);
    st.set_zoom_frame(View { center: cadcraft_geom::Vec2::new(z.center[0], z.center[1]), height: z.height.max(z.width / aspect), twist: 0.0 });
    Ok(())
}

/// Open the plan view `name`: apply it (layers, level, annotation), make its tab active, and show
/// its zoom. Used by `planview.open` and by exports.
pub(crate) fn open_plan_view(s: &mut Session, name: &str) -> Result<Value> {
    let v = s.doc()?.arch.plan_view(name).cloned().ok_or_else(|| bad("planview.open", format!("`name`: no plan view `{}`", name.trim())))?;
    let report = apply_plan_view(s.doc_mut()?, &v);
    apply_zoom(s, &v)?;
    let d = s.doc()?;
    Ok(json!({
        "planView": v.name,
        "level": d.arch.plan_level,
        "kind": v.kind.key(),
        "stage": v.stage.map(PlanViewStage::key),
        "layers": { "on": report.on, "off": report.off, "dimmed": report.dimmed },
        "clayer": d.header.str("CLAYER", "0"),
        "open": d.arch.open_plan_views,
        "active": d.arch.active_plan_view,
    }))
}

// ---------------------------------------------------------------- parsing

fn object<'a>(cmd: &str, key: &str, v: &'a Value, allowed: &[&str]) -> Result<&'a Map<String, Value>> {
    let m = v.as_object().ok_or_else(|| bad(cmd, format!("`{key}` must be an object")))?;
    if let Some(k) = m.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(bad(cmd, format!("unknown parameter `{key}.{k}`")));
    }
    Ok(m)
}

fn string(cmd: &str, key: &str, v: &Value) -> Result<String> {
    v.as_str().map(str::to_string).ok_or_else(|| bad(cmd, format!("`{key}` must be a string")))
}

fn boolean(cmd: &str, key: &str, v: &Value) -> Result<bool> {
    v.as_bool().ok_or_else(|| bad(cmd, format!("`{key}` must be true or false")))
}

fn transparency(cmd: &str, key: &str, v: &Value) -> Result<u8> {
    v.as_u64().filter(|t| *t <= 90).map(|t| t as u8).ok_or_else(|| bad(cmd, format!("`{key}` must be a whole number 0..90")))
}

fn finite(cmd: &str, key: &str, v: &Value) -> Result<f64> {
    v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad(cmd, format!("`{key}` must be a finite number")))
}

fn parse_color(cmd: &str, key: &str, v: &Value) -> Result<[u8; 3]> {
    let s = v.as_str().ok_or_else(|| bad(cmd, format!("`{key}` must be \"#rrggbb\"")))?;
    let hex = s.strip_prefix('#').filter(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()));
    let n = hex.and_then(|h| u32::from_str_radix(h, 16).ok()).ok_or_else(|| bad(cmd, format!("`{key}` must be \"#rrggbb\"")))?;
    Ok([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

/// Apply the view fields of `p` (everything but the name, `from`, `rename` and `open`) to `view`.
fn parse_fields(cmd: &str, p: &Map<String, Value>, view: &mut PlanView, d: &Drawing, current: Option<ViewZoom>) -> Result<()> {
    if let Some(v) = p.get("level") {
        view.level = match v {
            Value::Null => None,
            Value::String(s) if s.trim().eq_ignore_ascii_case("any") => None,
            _ => Some(level_named(cmd, "level", &d.arch, v)?),
        };
    }
    if let Some(v) = p.get("kind") {
        let k = string(cmd, "kind", v)?;
        view.kind = PlanKind::from_key(&k).ok_or_else(|| bad(cmd, "`kind` must be floor, reflectedCeiling, roof or framing"))?;
    }
    if let Some(v) = p.get("layers") {
        let m = object(cmd, "layers", v, &["rules", "capture"])?;
        if let Some(r) = m.get("rules") {
            let list = r.as_array().ok_or_else(|| bad(cmd, "`layers.rules` must be a list"))?;
            if list.len() > MAX_LAYER_RULES {
                return Err(bad(cmd, format!("`layers.rules` has more than {MAX_LAYER_RULES} rules")));
            }
            let mut rules = Vec::with_capacity(list.len());
            for (i, item) in list.iter().enumerate() {
                let at = format!("layers.rules[{i}]");
                let rm = object(cmd, &at, item, &["pattern", "on", "transparency"])?;
                let pattern =
                    string(cmd, &format!("{at}.pattern"), rm.get("pattern").ok_or_else(|| bad(cmd, format!("`{at}.pattern` is required")))?)?;
                if pattern.trim().is_empty() || pattern.chars().count() > MAX_LAYER_PATTERN || pattern.chars().any(|c| c.is_control()) {
                    return Err(bad(cmd, format!("`{at}.pattern` must be 1..={MAX_LAYER_PATTERN} characters without control characters")));
                }
                let on = match rm.get("on") {
                    None | Some(Value::Null) => None,
                    Some(b) => Some(boolean(cmd, &format!("{at}.on"), b)?),
                };
                let t = match rm.get("transparency") {
                    None | Some(Value::Null) => None,
                    Some(t) => Some(transparency(cmd, &format!("{at}.transparency"), t)?),
                };
                rules.push(LayerRule { pattern, on, transparency: t });
            }
            view.layers.rules = rules;
        }
        if let Some(c) = m.get("capture")
            && boolean(cmd, "layers.capture", c)?
        {
            view.layers.layers = d.layers.to_vec();
        }
    }
    if let Some(v) = p.get("annotation") {
        let m = object(cmd, "annotation", v, &["layer", "textStyle", "dimStyle"])?;
        let mut a: AnnotationSet = view.annotation.clone();
        if let Some(x) = m.get("layer") {
            a.layer = string(cmd, "annotation.layer", x)?;
        }
        if let Some(x) = m.get("textStyle") {
            a.text_style = string(cmd, "annotation.textStyle", x)?;
        }
        if let Some(x) = m.get("dimStyle") {
            a.dim_style = string(cmd, "annotation.dimStyle", x)?;
        }
        view.annotation = a;
    }
    if let Some(v) = p.get("labels") {
        let m = object(cmd, "labels", v, &["name", "area", "dimensions", "ceiling", "numbers", "marks"])?;
        let mut l: RoomLabelShow = view.labels;
        for (key, slot) in [
            ("name", &mut l.name),
            ("area", &mut l.area),
            ("dimensions", &mut l.dimensions),
            ("ceiling", &mut l.ceiling),
            ("numbers", &mut l.numbers),
            ("marks", &mut l.marks),
        ] {
            if let Some(x) = m.get(key) {
                *slot = boolean(cmd, &format!("labels.{key}"), x)?;
            }
        }
        view.labels = l;
    }
    if let Some(v) = p.get("reference") {
        view.reference = match v {
            Value::Null => None,
            _ => {
                let m = object(cmd, "reference", v, &["level", "color", "transparency"])?;
                let mut r: ReferenceDisplay = view.reference.unwrap_or_default();
                match m.get("level") {
                    Some(l) => r.level = level_named(cmd, "reference.level", &d.arch, l)?,
                    None if view.reference.is_none() => return Err(bad(cmd, "`reference.level` is required")),
                    None => {}
                }
                if let Some(c) = m.get("color") {
                    r.color = parse_color(cmd, "reference.color", c)?;
                }
                if let Some(t) = m.get("transparency") {
                    r.transparency = transparency(cmd, "reference.transparency", t)?;
                }
                Some(r)
            }
        };
    }
    if let Some(v) = p.get("zoom") {
        view.zoom = match v {
            Value::Null => None,
            Value::String(s) if s == "current" => Some(current.ok_or_else(|| bad(cmd, "`zoom`: there is no current view"))?),
            Value::Object(_) => {
                let m = object(cmd, "zoom", v, &["center", "width", "height"])?;
                let c = m.get("center").and_then(Value::as_array).filter(|a| a.len() == 2).ok_or_else(|| bad(cmd, "`zoom.center` must be [x, y]"))?;
                let width = finite(cmd, "zoom.width", m.get("width").unwrap_or(&Value::Null))?;
                let height = finite(cmd, "zoom.height", m.get("height").unwrap_or(&Value::Null))?;
                if !(0.0 < width && width <= 1e9) || !(0.0 < height && height <= 1e9) {
                    return Err(bad(cmd, "`zoom.width` and `zoom.height` must be in (0, 1e9]"));
                }
                Some(ViewZoom {
                    center: [finite(cmd, "zoom.center", &c[0])?, finite(cmd, "zoom.center", &c[1])?],
                    width,
                    height,
                    ..Default::default()
                })
            }
            _ => return Err(bad(cmd, "`zoom` must be \"current\", {center, width, height} or null")),
        };
    }
    if let Some(v) = p.get("stage") {
        view.stage = match v {
            Value::Null => None,
            Value::String(s) => Some(match s.trim().to_ascii_lowercase().as_str() {
                "asbuilt" => PlanViewStage::AsBuilt,
                "demolition" => PlanViewStage::Demolition,
                "new" => PlanViewStage::NewWork,
                _ => return Err(bad(cmd, format!("`stage` must be asBuilt, demolition or new, not `{s}`"))),
            }),
            _ => return Err(bad(cmd, "`stage` must be \"asBuilt\", \"demolition\" or \"new\"")),
        };
    }
    Ok(())
}

fn params_object<'a>(cmd: &str, p: &'a Value) -> Result<&'a Map<String, Value>> {
    p.as_object().ok_or_else(|| bad(cmd, "parameters must be an object"))
}

fn required_name(cmd: &str, m: &Map<String, Value>, key: &str) -> Result<String> {
    string(cmd, key, m.get(key).ok_or_else(|| bad(cmd, format!("`{key}` is required")))?)
}

fn check(cmd: &str, v: &PlanView, d: &Drawing) -> Result<()> {
    validate_plan_view(v, d.arch.levels.len()).map_err(|m| bad(cmd, m))
}

/// The view as shown now: centre, the height of the zoom frame and the width its aspect gives.
fn current_zoom(s: &Session) -> Option<ViewZoom> {
    let st = s.state().ok()?;
    let f = st.zoom_frame();
    let (w, h) = s.viewport_px;
    let aspect = st.zoom_aspect(w / h.max(1.0)).max(1e-9);
    let z = ViewZoom { center: [f.center.x, f.center.y], width: f.height * aspect, height: f.height, ..Default::default() };
    (z.center.iter().all(|c| c.is_finite()) && z.width.is_finite() && z.height.is_finite() && z.width > 0.0 && z.height > 0.0).then_some(z)
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

fn tabs(d: &Drawing) -> Value {
    json!({ "open": d.arch.open_plan_views, "active": d.arch.active_plan_view })
}

// ---------------------------------------------------------------- commands

fn run_new(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "planview";
    let m = params_object(CMD, p)?;
    let name = required_name(CMD, m, "name")?;
    let open = match m.get("open") {
        None => true,
        Some(b) => boolean(CMD, "open", b)?,
    };
    let current = if m.get("zoom").is_some_and(|z| z.as_str() == Some("current")) { current_zoom(s) } else { None };
    let d = s.doc()?;
    let base = match m.get("from") {
        Some(f) => {
            let f = string(CMD, "from", f)?;
            d.arch.plan_view(&f).cloned().ok_or_else(|| bad(CMD, format!("`from`: no plan view `{}`", f.trim())))?
        }
        // The layers of a framing plan are off anywhere else: a new one starts with those of its template.
        None if m.get("kind").and_then(Value::as_str) == Some(PlanKind::Framing.key()) => {
            template_plan_views().into_iter().find(|v| v.name == FRAMING_PLAN).unwrap_or_default()
        }
        None => PlanView::default(),
    };
    let mut view = base;
    view.name = name.trim().to_string();
    parse_fields(CMD, m, &mut view, d, current)?;
    if d.arch.plan_views.iter().any(|v| same_name(&v.name, &view.name)) {
        return Err(bad(CMD, format!("`name`: plan view `{}` already exists", view.name)));
    }
    if d.arch.plan_views.len() >= MAX_PLAN_VIEWS {
        return Err(bad(CMD, format!("a drawing holds at most {MAX_PLAN_VIEWS} plan views")));
    }
    check(CMD, &view, d)?;
    {
        let d = s.doc_mut()?;
        d.arch.plan_views.push(view.clone());
        if open {
            apply_plan_view(d, &view);
        }
    }
    if open {
        apply_zoom(s, &view)?;
    }
    let mut out = tabs(s.doc()?);
    out["planView"] = json!(view.name);
    Ok(out)
}

/// The first `View <n>` no plan view of the drawing has.
fn default_name(d: &Drawing) -> String {
    let mut n = 1usize;
    // At most one candidate per existing view can be taken.
    while n <= d.arch.plan_views.len() && d.arch.plan_view(&format!("View {n}")).is_some() {
        n += 1;
    }
    format!("View {n}")
}

/// The interactive New Plan View tool: Enter takes the default name and makes a view of the
/// shown level; a keyword picks the plan kind first.
#[derive(Default)]
struct NewView {
    kind: Option<PlanKind>,
}

impl NewView {
    fn create(&self, s: &mut Session, name: Option<String>) -> Result<Step> {
        let d = s.doc()?;
        let name = name.unwrap_or_else(|| default_name(d));
        let mut params = json!({ "name": name });
        let level = d.arch.plan_level.unwrap_or(0);
        if (level as usize) < d.arch.levels.len() {
            params["level"] = json!(level);
        }
        if let Some(k) = self.kind {
            params["kind"] = json!(k.key());
        }
        s.execute("planview", &params).map_err(|e| match e {
            EngineError::BadParams { msg, .. } => EngineError::Other(msg),
            other => other,
        })?;
        s.echo(format!("Plan view {} made and opened.", name.trim()));
        Ok(Step::Done)
    }
}

impl Interactive for NewView {
    fn name(&self) -> &'static str {
        "planview"
    }

    fn prompt(&self, s: &Session) -> Prompt {
        let message = match self.kind {
            None => "Enter a view name",
            Some(PlanKind::Floor) => "Enter a floor plan view name",
            Some(PlanKind::ReflectedCeiling) => "Enter a reflected ceiling view name",
            Some(PlanKind::Roof) => "Enter a roof plan view name",
            Some(PlanKind::Framing) => "Enter a framing plan view name",
        };
        let name = s.doc().map(default_name).unwrap_or_else(|_| "View 1".into());
        Prompt::new(message, Accept::TEXT).kw(&["Floor", "Ceiling", "Roof", "FRaming"]).default(name)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Enter => self.create(s, None),
            Input::Keyword(k) => {
                self.kind = match k.as_str() {
                    "Floor" => Some(PlanKind::Floor),
                    "Ceiling" => Some(PlanKind::ReflectedCeiling),
                    "Roof" => Some(PlanKind::Roof),
                    "FRaming" => Some(PlanKind::Framing),
                    _ => self.kind,
                };
                Ok(Step::Continue)
            }
            Input::Text(t) => self.create(s, Some(t).filter(|t| !t.trim().is_empty())),
            _ => Ok(Step::Continue),
        }
    }
}

fn run_edit(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "planview.edit";
    let m = params_object(CMD, p)?;
    let name = required_name(CMD, m, "name")?;
    let current = if m.get("zoom").is_some_and(|z| z.as_str() == Some("current")) { current_zoom(s) } else { None };
    let d = s.doc()?;
    let index = d
        .arch
        .plan_views
        .iter()
        .position(|v| same_name(&v.name, &name))
        .ok_or_else(|| bad(CMD, format!("`name`: no plan view `{}`", name.trim())))?;
    let Some(old) = d.arch.plan_views.get(index) else { return Err(bad(CMD, "`name`: no such plan view")) };
    let old_name = old.name.clone();
    let mut view = old.clone();
    if let Some(r) = m.get("rename") {
        let r = string(CMD, "rename", r)?;
        if d.arch.plan_views.iter().enumerate().any(|(i, v)| i != index && same_name(&v.name, &r)) {
            return Err(bad(CMD, format!("`rename`: plan view `{}` already exists", r.trim())));
        }
        view.name = r.trim().to_string();
    }
    parse_fields(CMD, m, &mut view, d, current)?;
    view.layers.name = view.name.clone();
    check(CMD, &view, d)?;
    let d = s.doc_mut()?;
    let was_active = d.arch.active_plan_view.as_deref().is_some_and(|a| same_name(a, &old_name));
    if let Some(slot) = d.arch.plan_views.get_mut(index) {
        *slot = view.clone();
    }
    for t in d.arch.open_plan_views.iter_mut() {
        if same_name(t, &old_name) {
            *t = view.name.clone();
        }
    }
    for name in d.arch.schedules.iter_mut().filter_map(|x| x.view.as_mut()).filter(|n| same_name(n, &old_name)) {
        *name = view.name.clone();
    }
    for shown in d.arch.sheets.iter_mut().flat_map(|x| &mut x.views) {
        if let SheetSource::Plan { view: name, .. } = &mut shown.source
            && same_name(name, &old_name)
        {
            *name = view.name.clone();
        }
    }
    if was_active {
        d.arch.active_plan_view = Some(view.name.clone());
        apply_plan_view(d, &view);
    }
    let mut out = tabs(d);
    out["planView"] = json!(view.name);
    Ok(out)
}

/// After the tab `gone` left the open list: when it was active, the last remaining tab becomes
/// active and is applied; with none left no view is active and the layers of the plan stay, those [`beside_the_plan`] are as they were.
fn reactivate(d: &mut Drawing, was_active: bool) {
    if !was_active {
        return;
    }
    d.arch.active_plan_view = None;
    let next = d.arch.open_plan_views.last().and_then(|n| d.arch.plan_view(n)).cloned();
    match next {
        Some(v) => drop(apply_plan_view(d, &v)),
        None => give_back_layers(d, beside_the_plan),
    }
}

fn run_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "planview.delete";
    let m = params_object(CMD, p)?;
    let name = required_name(CMD, m, "name")?;
    let d = s.doc()?;
    let index = d
        .arch
        .plan_views
        .iter()
        .position(|v| same_name(&v.name, &name))
        .ok_or_else(|| bad(CMD, format!("`name`: no plan view `{}`", name.trim())))?;
    let deleted = d.arch.plan_views.get(index).map(|v| v.name.clone()).unwrap_or_default();
    if let Some(legend) = d.arch.schedules.iter().find(|x| x.view.as_deref().is_some_and(|n| same_name(n, &deleted))) {
        let (name, id) = (&legend.name, legend.id.0);
        return Err(bad(CMD, format!("the legend `{name}` (sc{id}) shows the symbols of `{deleted}`: delete it or give it another view first")));
    }
    let d = s.doc_mut()?;
    let was_active = d.arch.active_plan_view.as_deref().is_some_and(|a| same_name(a, &deleted));
    d.arch.plan_views.remove(index);
    d.arch.open_plan_views.retain(|t| !same_name(t, &deleted));
    reactivate(d, was_active);
    let mut out = tabs(d);
    out["deleted"] = json!(deleted);
    Ok(out)
}

fn run_open(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "planview.open";
    let m = params_object(CMD, p)?;
    let name = required_name(CMD, m, "name")?;
    open_plan_view(s, &name)
}

fn run_close(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "planview.close";
    let m = params_object(CMD, p)?;
    let d = s.doc()?;
    let name = match m.get("name") {
        Some(n) => string(CMD, "name", n)?,
        None => d.arch.active_plan_view.clone().ok_or_else(|| bad(CMD, "`name` is required: no plan view is active"))?,
    };
    let closed = d
        .arch
        .open_plan_views
        .iter()
        .find(|t| same_name(t, &name))
        .cloned()
        .ok_or_else(|| bad(CMD, format!("`name`: plan view `{}` is not open", name.trim())))?;
    let d = s.doc_mut()?;
    let was_active = d.arch.active_plan_view.as_deref().is_some_and(|a| same_name(a, &closed));
    d.arch.open_plan_views.retain(|t| !same_name(t, &closed));
    reactivate(d, was_active);
    let mut out = tabs(d);
    out["closed"] = json!(closed);
    if d.arch.active_plan_view.is_none() && !d.arch.plan_layers.is_empty() {
        s.echo(format!("The plan keeps the layers of \"{closed}\"; the sheets have them as they were before."));
    }
    Ok(out)
}

fn run_list(s: &mut Session, p: &Value) -> Result<Value> {
    params_object("planview.list", p)?;
    let d = s.doc()?;
    let views: Vec<Value> = d
        .arch
        .plan_views
        .iter()
        .map(|v| json!({ "name": v.name, "level": v.level, "kind": v.kind.key(), "stage": v.stage.map(PlanViewStage::key) }))
        .collect();
    let mut out = tabs(d);
    out["planViews"] = Value::Array(views);
    Ok(out)
}

/// Make the three remodel plan views at once: As Built, Demolition and New Work, each a floor
/// plan of the same base as Floor Plan. A view of one of those names that already has the right
/// stage and kind is kept; only the missing ones are made, so a deleted view comes back by the
/// same menu item. Refused whole, naming it, when a name is taken by a view of another kind or
/// another stage, or when the drawing would go past its plan-view limit.
fn run_stages(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "planview.stages";
    // Started from the menu it arrives with no parameters at all.
    if !p.is_null() {
        params_object(CMD, p)?;
    }
    let d = s.doc()?;
    let wanted: [(&str, PlanViewStage); 3] =
        [("As Built", PlanViewStage::AsBuilt), ("Demolition", PlanViewStage::Demolition), ("New Work", PlanViewStage::NewWork)];
    let mut missing: Vec<(&str, PlanViewStage)> = Vec::new();
    for (name, stage) in wanted {
        match d.arch.plan_views.iter().find(|v| same_name(&v.name, name)) {
            None => missing.push((name, stage)),
            Some(v) if v.kind == PlanKind::Floor && v.stage == Some(stage) => {}
            Some(v) => {
                let what = match v.stage {
                    Some(s) => format!("a {} plan with stage `{}`", v.kind.key(), s.key()),
                    None => format!("a {} plan with no stage", v.kind.key()),
                };
                return Err(bad(CMD, format!("`name`: plan view `{name}` already exists as {what}")));
            }
        }
    }
    if d.arch.plan_views.len() + missing.len() > MAX_PLAN_VIEWS {
        return Err(bad(CMD, format!("a drawing holds at most {MAX_PLAN_VIEWS} plan views")));
    }
    let base = d.arch.plan_view("Floor Plan").cloned().unwrap_or_default();
    let mut views = Vec::with_capacity(missing.len());
    for (name, stage) in missing {
        let mut view = base.clone();
        view.name = name.to_string();
        view.kind = PlanKind::Floor;
        view.stage = Some(stage);
        check(CMD, &view, d)?;
        views.push(view);
    }
    let d = s.doc_mut()?;
    for view in &views {
        d.arch.plan_views.push(view.clone());
    }
    for view in &views {
        apply_plan_view(d, view);
    }
    let mut out = tabs(d);
    out["planViews"] = json!(wanted.iter().map(|(name, _)| *name).collect::<Vec<_>>());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::MAX_PLAN_VIEWS;
    use serde_json::json;

    fn session_with_house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0, 0], [10, 0]], "thickness": 0.2 })).unwrap();
        s.execute("wall", &json!({ "points": [[10, 0], [10, 8]], "thickness": 0.2 })).unwrap();
        s.execute("wall", &json!({ "points": [[10, 8], [0, 8]], "thickness": 0.2 })).unwrap();
        s.execute("wall", &json!({ "points": [[0, 8], [0, 0]], "thickness": 0.2 })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s
    }

    #[test]
    fn create_from_working_opens_and_activates() {
        let mut s = session_with_house();
        let v = s.execute("planview", &json!({ "name": "My View" })).unwrap();
        assert_eq!(v["planView"], "My View");
        assert!(v["open"].as_array().unwrap().iter().any(|n| n == "My View"));
        assert_eq!(v["active"], "My View");
        let d = s.doc().unwrap();
        assert!(d.arch.plan_view("My View").is_some());
    }

    #[test]
    fn new_plan_view_tool_enter_makes_and_opens_a_view() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Upper", "elevation": 2.7 })).unwrap();
        s.execute("level.show", &json!({ "level": 1 })).unwrap();
        s.start("planview").unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.current_prompt().is_none());
        let d = s.doc().unwrap();
        assert_eq!(d.arch.active_plan_view.as_deref(), Some("View 1"));
        assert_eq!(d.arch.plan_view("View 1").unwrap().level, Some(1));
        assert!(d.arch.open_plan_views.iter().any(|n| n == "View 1"));
    }

    #[test]
    fn new_plan_view_tool_defaults_its_name() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "view 1" })).unwrap();
        s.start("planview").unwrap();
        assert_eq!(s.current_prompt().unwrap().default.as_deref(), Some("View 2"));
        // A taken name re-prompts without leaving the tool.
        s.input(Input::Text("View 1".into())).unwrap();
        assert!(s.current_prompt().is_some());
        assert!(s.log.last().is_some_and(|l| l.contains("already exists") && !l.contains("invalid parameters")));
        s.input(Input::Keyword("Roof".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(s.doc().unwrap().arch.plan_view("View 2").unwrap().kind, PlanKind::Roof);
    }

    #[test]
    fn duplicate_copies_every_field() {
        let mut s = session_with_house();
        s.execute(
            "planview",
            &json!({
                "name": "Original",
                "kind": "reflectedCeiling",
                "labels": { "name": false, "area": true }
            }),
        )
        .unwrap();
        s.execute("planview", &json!({ "name": "Copy", "from": "Original" })).unwrap();
        let d = s.doc().unwrap();
        let orig = d.arch.plan_view("Original").unwrap();
        let copy = d.arch.plan_view("Copy").unwrap();
        assert_eq!(orig.kind, copy.kind);
        assert_eq!(orig.labels, copy.labels);
        assert_eq!(orig.layers, copy.layers);
        assert_eq!(orig.annotation, copy.annotation);
        assert_eq!(orig.reference, copy.reference);
        assert_eq!(orig.zoom, copy.zoom);
        assert_ne!(orig.name, copy.name);
    }

    #[test]
    fn rename_follows_tabs_and_active() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "Old Name" })).unwrap();
        s.execute("sheet", &json!({ "name": "S", "views": [{ "view": "Old Name", "scale": 100 }] })).unwrap();
        let v = s.execute("planview.edit", &json!({ "name": "Old Name", "rename": "New Name" })).unwrap();
        let on_sheet = &s.doc().unwrap().arch.sheets[0].views[0].source;
        assert!(matches!(on_sheet, SheetSource::Plan { view, .. } if view == "New Name"), "{on_sheet:?}");
        assert_eq!(v["planView"], "New Name");
        assert_eq!(v["active"], "New Name");
        let d = s.doc().unwrap();
        assert!(d.arch.plan_view("Old Name").is_none());
        assert!(d.arch.plan_view("New Name").is_some());
        assert!(d.arch.open_plan_views.iter().any(|n| n == "New Name"));
        assert!(!d.arch.open_plan_views.iter().any(|n| n == "Old Name"));
    }

    #[test]
    fn delete_closes_its_tab_and_activates_the_last_remaining() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "First" })).unwrap();
        s.execute("planview", &json!({ "name": "Second" })).unwrap();
        s.execute("planview", &json!({ "name": "Third" })).unwrap();
        let v = s.execute("planview.delete", &json!({ "name": "Third" })).unwrap();
        assert_eq!(v["deleted"], "Third");
        assert!(v["open"].as_array().unwrap().iter().any(|n| n == "Second"));
        assert_eq!(v["active"], "Second");
        let d = s.doc().unwrap();
        assert!(d.arch.plan_view("Third").is_none());
    }

    #[test]
    fn open_applies_level_layers_annotation_and_zoom() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Upper", "elevation": 2.7 })).unwrap();
        s.execute(
            "planview",
            &json!({
                "name": "Upper View",
                "level": 1,
                "annotation": { "layer": "A-ANNO-NOTE", "dimStyle": "Standard" }
            }),
        )
        .unwrap();
        let v = s.execute("planview.open", &json!({ "name": "Upper View" })).unwrap();
        assert_eq!(v["planView"], "Upper View");
        assert_eq!(v["level"], 1);
        assert_eq!(v["clayer"], "A-ANNO-NOTE");
        let d = s.doc().unwrap();
        assert_eq!(d.arch.plan_level, Some(1));
        assert_eq!(d.header.str("DIMSTYLE", ""), "Standard");
    }

    #[test]
    fn open_keeps_the_shown_level_for_an_any_level_view() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Upper", "elevation": 2.7 })).unwrap();
        s.execute("planview", &json!({ "name": "Any Level", "level": "any" })).unwrap();
        s.execute("level.show", &json!({ "level": 1 })).unwrap();
        s.execute("planview.open", &json!({ "name": "Any Level" })).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.plan_level, Some(1), "any-level view must not change the shown level");
    }

    #[test]
    fn open_creates_the_annotation_layer_and_the_arch_layers_first() {
        let mut s = session_with_house();
        s.execute("stair", &json!({ "start": [1, 1], "direction": 0, "width": 0.9, "totalRise": 2.7 })).unwrap();
        s.execute(
            "planview",
            &json!({
                "name": "RC View",
                "kind": "reflectedCeiling",
                "annotation": { "layer": "A-CLNG-ANNO" }
            }),
        )
        .unwrap();
        let d = s.doc().unwrap();
        assert!(d.layer("A-CLNG-ANNO").is_some());
        assert!(d.layer("A-WALL").is_some());
        assert!(d.layer("A-ROOM").is_some());
        assert!(d.layer("A-STAIR").is_some());
    }

    #[test]
    fn ensure_plan_layers_creates_without_applying() {
        let mut s = session_with_house();
        let d = s.doc().unwrap();
        let view = d.arch.plan_view("Floor Plan").unwrap().clone();
        let before = d.layers.len();
        {
            let d = s.doc_mut().unwrap();
            ensure_plan_layers(d, &view);
        }
        let d = s.doc().unwrap();
        assert!(d.layers.len() >= before);
        assert_eq!(d.arch.active_plan_view, None, "ensure_plan_layers must not apply the view");
    }

    #[test]
    fn close_activates_the_last_open_tab() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "A" })).unwrap();
        s.execute("planview", &json!({ "name": "B" })).unwrap();
        s.execute("planview", &json!({ "name": "C" })).unwrap();
        let v = s.execute("planview.close", &json!({ "name": "C" })).unwrap();
        assert_eq!(v["closed"], "C");
        assert_eq!(v["active"], "B");
        assert!(v["open"].as_array().unwrap().iter().any(|n| n == "A"));
        assert!(v["open"].as_array().unwrap().iter().any(|n| n == "B"));
    }

    #[test]
    fn capture_snapshots_the_current_layers() {
        let mut s = session_with_house();
        s.execute("layer.set", &json!({ "name": "A-WALL", "on": false })).unwrap();
        s.execute("planview", &json!({ "name": "Captured", "layers": { "capture": true } })).unwrap();
        let d = s.doc().unwrap();
        let view = d.arch.plan_view("Captured").unwrap();
        let wall_in_snapshot = view.layers.layers.iter().find(|l| l.name == "A-WALL").unwrap();
        assert!(!wall_in_snapshot.on, "captured snapshot must record A-WALL as off");
    }

    #[test]
    fn edit_of_the_active_view_reapplies() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "Active View" })).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.active_plan_view.as_deref(), Some("Active View"));
        s.execute(
            "planview.edit",
            &json!({
                "name": "Active View",
                "layers": { "rules": [{ "pattern": "*", "on": false, "transparency": 50 }] }
            }),
        )
        .unwrap();
        let d = s.doc().unwrap();
        let wall = d.layer("A-WALL").unwrap();
        assert!(!wall.on && wall.transparency == 50, "editing the active view must reapply it");
    }

    #[test]
    fn refusals_change_nothing_and_push_no_undo() {
        let mut s = session_with_house();
        let undo_before = s.state().unwrap().undo.len();
        let err = s.execute("planview", &json!({ "name": "working" })).unwrap_err();
        assert!(err.to_string().contains("already exists"));
        assert_eq!(s.state().unwrap().undo.len(), undo_before, "refusal must not push an undo step");
        assert!(!s.doc().unwrap().arch.plan_views.iter().any(|v| v.name == "working"));
        let err = s.execute("planview.open", &json!({ "name": "Nope" })).unwrap_err();
        assert!(err.to_string().contains("no plan view"));
        assert_eq!(s.state().unwrap().undo.len(), undo_before, "refusal must not push an undo step");
    }

    #[test]
    fn each_command_is_one_undo_step_and_never_touches_arch_revision() {
        let mut s = session_with_house();
        let rev_before = s.doc().unwrap().arch_revision;
        let undo_before = s.state().unwrap().undo.len();
        s.execute("planview", &json!({ "name": "V1" })).unwrap();
        assert_eq!(s.state().unwrap().undo.len(), undo_before + 1);
        assert_eq!(s.doc().unwrap().arch_revision, rev_before, "planview must not bump arch_revision");
        let undo_before = s.state().unwrap().undo.len();
        s.execute("planview.edit", &json!({ "name": "V1", "rename": "V1b" })).unwrap();
        assert_eq!(s.state().unwrap().undo.len(), undo_before + 1);
        assert_eq!(s.doc().unwrap().arch_revision, rev_before);
        let undo_before = s.state().unwrap().undo.len();
        s.execute("planview.delete", &json!({ "name": "V1b" })).unwrap();
        assert_eq!(s.state().unwrap().undo.len(), undo_before + 1);
        assert_eq!(s.doc().unwrap().arch_revision, rev_before);
    }

    #[test]
    fn apply_plan_view_is_pure_on_a_drawing() {
        let mut s = session_with_house();
        let d = s.doc().unwrap();
        let view = d.arch.plan_view("Floor Plan").unwrap().clone();
        let mut copy = d.clone();
        let report = apply_plan_view(&mut copy, &view);
        assert!(report.on > 0);
        assert_eq!(copy.arch.active_plan_view.as_deref(), Some("Floor Plan"));
        assert!(copy.arch.open_plan_views.iter().any(|n| n == "Floor Plan"));
        assert!(s.doc().unwrap().arch.active_plan_view.is_none(), "original drawing must be untouched");
    }

    #[test]
    fn level_show_after_open_moves_labels_with_the_walls() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Upper", "elevation": 2.7 })).unwrap();
        s.execute("planview", &json!({ "name": "Upper View", "level": 1 })).unwrap();
        s.execute("planview.open", &json!({ "name": "Upper View" })).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.plan_level, Some(1));
        s.execute("level.show", &json!({ "level": 0, "keepView": true })).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.plan_level, Some(0));
        assert_eq!(d.arch.active_plan_view.as_deref(), Some("Upper View"), "the view must stay active");
    }

    fn two_level_session() -> Session {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Level 2", "elevation": 2.7 })).unwrap();
        s.execute("planview", &json!({ "name": "Level 1", "level": 0 })).unwrap();
        s
    }

    #[test]
    fn level_show_activates_the_shown_levels_plan_view() {
        let mut s = two_level_session();
        let undo_before = s.state().unwrap().undo.len();
        let r = s.execute("level.show", &json!({ "level": 1 })).unwrap();
        assert_eq!(s.state().unwrap().undo.len(), undo_before + 1);
        assert_eq!(r["planView"], "Level 2");
        let d = s.doc().unwrap();
        assert_eq!(d.arch.active_plan_view.as_deref(), Some("Level 2"));
        assert_eq!(d.arch.plan_view("Level 2").unwrap().level, Some(1));
        let count = d.arch.plan_views.len();
        let r = s.execute("level.show", &json!({ "level": 0 })).unwrap();
        assert_eq!(r["planView"], "Level 1");
        let d = s.doc().unwrap();
        assert_eq!(d.arch.active_plan_view.as_deref(), Some("Level 1"));
        assert_eq!(d.arch.plan_views.len(), count, "no third view is created");
    }

    #[test]
    fn level_show_keep_view_leaves_the_active_view() {
        let mut s = two_level_session();
        let count = s.doc().unwrap().arch.plan_views.len();
        let r = s.execute("level.show", &json!({ "level": 1, "keepView": true })).unwrap();
        assert_eq!(r["planView"], "Level 1");
        let d = s.doc().unwrap();
        assert_eq!(d.arch.plan_level, Some(1));
        assert_eq!(d.arch.active_plan_view.as_deref(), Some("Level 1"));
        assert_eq!(d.arch.plan_views.len(), count);
    }

    #[test]
    fn planview_list_on_fresh_drawing_shows_templates() {
        let mut s = Session::new();
        let v = s.execute("planview.list", &json!({})).unwrap();
        let views = v["planViews"].as_array().unwrap();
        assert_eq!(views.len(), template_plan_views().len(), "fresh drawing has the template views");
        assert!(v["open"].as_array().unwrap().is_empty());
        assert!(v["active"].is_null());
    }

    #[test]
    fn planview_duplicate_name_refused() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "My View" })).unwrap();
        let err = s.execute("planview", &json!({ "name": "my view" })).unwrap_err();
        assert!(err.to_string().contains("already exists"));
    }

    #[test]
    fn planview_unknown_name_refused() {
        let mut s = session_with_house();
        let err = s.execute("planview.open", &json!({ "name": "Nope" })).unwrap_err();
        assert!(err.to_string().contains("no plan view"));
        let err = s.execute("planview.edit", &json!({ "name": "Nope" })).unwrap_err();
        assert!(err.to_string().contains("no plan view"));
        let err = s.execute("planview.delete", &json!({ "name": "Nope" })).unwrap_err();
        assert!(err.to_string().contains("no plan view"));
    }

    #[test]
    fn planview_close_not_open_refused() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "V1", "open": false })).unwrap();
        let err = s.execute("planview.close", &json!({ "name": "V1" })).unwrap_err();
        assert!(err.to_string().contains("not open"));
    }

    #[test]
    fn planview_close_no_active_refused() {
        let mut s = session_with_house();
        let err = s.execute("planview.close", &json!({})).unwrap_err();
        assert!(err.to_string().contains("no plan view is active"));
    }

    #[test]
    fn planview_zoom_validation() {
        let mut s = session_with_house();
        // Zero width refused.
        let err = s.execute("planview", &json!({ "name": "Z1", "zoom": { "center": [0, 0], "width": 0, "height": 1 } })).unwrap_err();
        assert!(err.to_string().contains("zoom.width"));
        // Bad width type refused.
        let err = s.execute("planview", &json!({ "name": "Z2", "zoom": { "center": [0, 0], "width": "bad", "height": 1 } })).unwrap_err();
        assert!(err.to_string().contains("zoom.width"));
        // Missing center refused.
        let err = s.execute("planview", &json!({ "name": "Z3", "zoom": { "width": 1, "height": 1 } })).unwrap_err();
        assert!(err.to_string().contains("zoom.center"));
    }

    #[test]
    fn planview_edit_no_changes_is_noop() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "V1" })).unwrap();
        let before = s.doc().unwrap().arch.plan_views[0].clone();
        s.execute("planview.edit", &json!({ "name": "V1" })).unwrap();
        let after = s.doc().unwrap().arch.plan_views[0].clone();
        assert_eq!(before, after);
    }

    #[test]
    fn planview_delete_last_view_clears_active() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "V1" })).unwrap();
        s.execute("planview.delete", &json!({ "name": "V1" })).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.active_plan_view.is_none());
        assert!(d.arch.open_plan_views.is_empty());
    }

    #[test]
    fn planview_max_views_cap() {
        let mut s = session_with_house();
        // A fresh drawing has 7 template plan views; leave room for them.
        for i in 0..(MAX_PLAN_VIEWS - template_plan_views().len()) {
            s.execute("planview", &json!({ "name": format!("V{i}"), "open": false })).unwrap();
        }
        let err = s.execute("planview", &json!({ "name": "One More", "open": false })).unwrap_err();
        assert!(err.to_string().contains("at most"));
    }

    #[test]
    fn planview_reference_level_validation() {
        let mut s = session_with_house();
        // Unknown level name refused.
        let err = s.execute("planview", &json!({ "name": "V1", "reference": { "level": "Nope" } })).unwrap_err();
        assert!(err.to_string().contains("reference.level"));
        // Missing level refused.
        let err = s.execute("planview", &json!({ "name": "V2", "reference": {} })).unwrap_err();
        assert!(err.to_string().contains("reference.level"));
    }

    #[test]
    fn planview_kind_validation() {
        let mut s = session_with_house();
        let err = s.execute("planview", &json!({ "name": "V1", "kind": "bad" })).unwrap_err();
        assert!(err.to_string().contains("kind"));
    }

    #[test]
    fn planview_layers_rules_validation() {
        let mut s = session_with_house();
        // Missing pattern refused.
        let err = s.execute("planview", &json!({ "name": "V1", "layers": { "rules": [{}] } })).unwrap_err();
        assert!(err.to_string().contains("pattern"));
        // Bad on type refused.
        let err = s.execute("planview", &json!({ "name": "V2", "layers": { "rules": [{ "pattern": "*", "on": "yes" }] } })).unwrap_err();
        assert!(err.to_string().contains("on"));
        // Transparency out of range refused.
        let err = s.execute("planview", &json!({ "name": "V3", "layers": { "rules": [{ "pattern": "*", "transparency": 100 }] } })).unwrap_err();
        assert!(err.to_string().contains("transparency"));
    }

    #[test]
    fn planview_refuses_empty_name() {
        let mut s = session_with_house();
        let err = s.execute("planview", &json!({ "name": "" })).unwrap_err();
        assert!(err.to_string().contains("name"));
    }

    #[test]
    fn planview_refuses_zoom_with_nan() {
        let mut s = session_with_house();
        let err = s.execute("planview", &json!({ "name": "Z1", "zoom": { "center": [f64::NAN, 0], "width": 1, "height": 1 } })).unwrap_err();
        assert!(err.to_string().contains("zoom.center"));
    }

    #[test]
    fn planview_refuses_reference_bad_color() {
        let mut s = session_with_house();
        let err = s.execute("planview", &json!({ "name": "V1", "reference": { "level": 0, "color": "red" } })).unwrap_err();
        assert!(err.to_string().contains("reference.color"));
    }

    #[test]
    fn planview_refuses_reference_transparency_out_of_range() {
        let mut s = session_with_house();
        let err = s.execute("planview", &json!({ "name": "V1", "reference": { "level": 0, "transparency": 100 } })).unwrap_err();
        assert!(err.to_string().contains("reference.transparency"));
    }

    #[test]
    fn activate_view_for_level_creates_if_missing() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Upper", "elevation": 2.7 })).unwrap();
        // No view for level 1 exists yet.
        let d = s.doc().unwrap();
        assert!(d.arch.plan_views.iter().all(|v| v.level != Some(1)));

        let mut d = s.doc_mut().unwrap();
        let name = activate_view_for_level(&mut d, 1).unwrap();

        assert_eq!(name, "Upper");
        assert_eq!(d.arch.active_plan_view.as_deref(), Some("Upper"));
        assert!(d.arch.open_plan_views.iter().any(|n| n == "Upper"));
        let view = d.arch.plan_view("Upper").unwrap();
        assert_eq!(view.level, Some(1));
        assert_eq!(view.kind, PlanKind::Floor);
    }

    #[test]
    fn activate_view_for_level_reuses_existing_closed_view() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Upper", "elevation": 2.7 })).unwrap();
        s.execute("planview", &json!({ "name": "Upper View", "level": 1, "open": false })).unwrap();

        let mut d = s.doc_mut().unwrap();
        let name = activate_view_for_level(&mut d, 1).unwrap();

        assert_eq!(name, "Upper View");
        assert_eq!(d.arch.active_plan_view.as_deref(), Some("Upper View"));
        assert!(d.arch.open_plan_views.iter().any(|n| n == "Upper View"));
    }

    #[test]
    fn activate_view_for_level_prefers_open_view() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Upper", "elevation": 2.7 })).unwrap();
        s.execute("planview", &json!({ "name": "Closed View", "level": 1, "open": false })).unwrap();
        s.execute("planview", &json!({ "name": "Open View", "level": 1, "open": true })).unwrap();

        let mut d = s.doc_mut().unwrap();
        let name = activate_view_for_level(&mut d, 1).unwrap();

        assert_eq!(name, "Open View");
        assert_eq!(d.arch.active_plan_view.as_deref(), Some("Open View"));
    }

    #[test]
    fn activate_view_for_level_handles_name_collision() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Level 2", "elevation": 2.7 })).unwrap();
        // Create a view named "Level 2" pinned to level 0 to cause a collision when creating for level 1
        s.execute("planview", &json!({ "name": "Level 2", "level": 0 })).unwrap();

        let mut d = s.doc_mut().unwrap();
        let name = activate_view_for_level(&mut d, 1).unwrap();

        // Should create "Level 2 (2)" or similar
        assert!(name.starts_with("Level 2"));
        assert_ne!(name, "Level 2");
        assert_eq!(d.arch.active_plan_view.as_deref(), Some(name.as_str()));
        let view = d.arch.plan_view(&name).unwrap();
        assert_eq!(view.level, Some(1));
    }

    #[test]
    fn planview_open_already_open_view() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "V1" })).unwrap();
        // Opening an already open view should not error.
        let v = s.execute("planview.open", &json!({ "name": "V1" })).unwrap();
        assert_eq!(v["planView"], "V1");
        // The tab should appear only once.
        let open = v["open"].as_array().unwrap();
        let count = open.iter().filter(|n| *n == "V1").count();
        assert_eq!(count, 1, "opening an already open view must not duplicate the tab");
    }

    #[test]
    fn planview_edit_rename_case_insensitive_same() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "My View" })).unwrap();
        // Renaming to the same name (different case) should not error.
        let v = s.execute("planview.edit", &json!({ "name": "My View", "rename": "MY VIEW" })).unwrap();
        assert_eq!(v["planView"], "MY VIEW");
    }

    #[test]
    fn planview_labels_marks_is_accepted_and_persisted() {
        let mut s = session_with_house();
        let v = s.execute("planview", &json!({ "name": "Marks", "labels": { "marks": true } })).unwrap();
        assert_eq!(v["planView"], "Marks");

        let d = s.doc().unwrap();
        let view = d.arch.plan_view("Marks").unwrap();
        assert!(view.labels.marks);
        assert!(!view.labels.numbers);
    }

    /// A view made without `from` starts from the default label show, so no label flag is on.
    #[test]
    fn planview_new_without_from_starts_from_the_default_label_show() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "Fresh" })).unwrap();
        let l = s.doc().unwrap().arch.plan_view("Fresh").unwrap().labels;
        assert!(l.name, "a new view starts from the default label show");
        assert!(!l.area && !l.dimensions && !l.ceiling && !l.numbers && !l.marks, "{l:?}");
    }

    /// `from` is still the way to copy a template, `Working` included.
    #[test]
    fn planview_from_working_copies_the_templates_label_show() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "From Working", "from": "Working" })).unwrap();
        let l = s.doc().unwrap().arch.plan_view("From Working").unwrap().labels;
        assert!(l.name && l.area && l.numbers, "{l:?}");
        assert!(!l.marks, "{l:?}");
    }

    /// Marks are a label flag like any other: an edit turns them on and then off again.
    #[test]
    fn planview_edit_turns_marks_on_and_off_again() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "Marks", "open": false })).unwrap();
        s.execute("planview.edit", &json!({ "name": "Marks", "labels": { "marks": true } })).unwrap();
        assert!(s.doc().unwrap().arch.plan_view("Marks").unwrap().labels.marks);
        s.execute("planview.edit", &json!({ "name": "Marks", "labels": { "marks": false } })).unwrap();
        assert!(!s.doc().unwrap().arch.plan_view("Marks").unwrap().labels.marks);
    }

    #[test]
    fn planview_stage_round_trips_and_from_keeps_it() {
        let mut s = session_with_house();
        s.execute("planview", &json!({ "name": "Demo", "stage": "demolition", "open": false })).unwrap();
        assert_eq!(s.doc().unwrap().arch.plan_view("Demo").unwrap().stage, Some(PlanViewStage::Demolition));
        s.execute("planview", &json!({ "name": "Copy", "from": "Demo", "open": false })).unwrap();
        assert_eq!(s.doc().unwrap().arch.plan_view("Copy").unwrap().stage, Some(PlanViewStage::Demolition));
        let v = s.execute("planview.list", &json!({})).unwrap();
        let demo = v["planViews"].as_array().unwrap().iter().find(|v| v["name"] == "Demo").unwrap();
        assert_eq!(demo["stage"], "demolition");
        let plain = v["planViews"].as_array().unwrap().iter().find(|v| v["name"] == "Working").unwrap();
        assert!(plain["stage"].is_null());
        // A stage on a non-floor plan is refused, and an unknown word too.
        assert!(s.execute("planview", &json!({ "name": "Roof", "kind": "roof", "stage": "new" })).unwrap_err().to_string().contains("stage"));
        assert!(s.execute("planview", &json!({ "name": "Bad", "stage": "demolished" })).unwrap_err().to_string().contains("demolished"));
        assert!(s.execute("planview", &json!({ "name": "Bad", "stage": 3 })).unwrap_err().to_string().contains("stage"));
        assert!(!s.doc().unwrap().arch.plan_views.iter().any(|v| v.name == "Roof" || v.name == "Bad"));
    }

    #[test]
    fn planview_stages_started_from_the_menu_takes_no_parameters() {
        let mut s = session_with_house();
        // Menu activation starts the command with no parameters at all.
        assert_eq!(s.execute("planview.stages", &Value::Null).unwrap()["planViews"], json!(["As Built", "Demolition", "New Work"]));
        assert!(s.execute("planview.stages", &json!("three")).is_err(), "a parameter that is not an object is still refused");
    }

    #[test]
    fn planview_stages_makes_and_opens_all_three() {
        let mut s = session_with_house();
        let v = s.execute("planview.stages", &json!({})).unwrap();
        assert_eq!(v["planViews"], json!(["As Built", "Demolition", "New Work"]));
        let d = s.doc().unwrap();
        let stages: Vec<_> = d
            .arch
            .plan_views
            .iter()
            .filter(|v| ["As Built", "Demolition", "New Work"].contains(&v.name.as_str()))
            .map(|v| (v.name.as_str(), v.stage))
            .collect();
        assert_eq!(
            stages,
            vec![
                ("As Built", Some(PlanViewStage::AsBuilt)),
                ("Demolition", Some(PlanViewStage::Demolition)),
                ("New Work", Some(PlanViewStage::NewWork)),
            ]
        );
        assert!(d.arch.open_plan_views.iter().all(|n| ["As Built", "Demolition", "New Work"].contains(&n.as_str())));
        // A second call makes nothing new and refuses nothing: all three are already right.
        let v = s.execute("planview.stages", &json!({})).unwrap();
        assert_eq!(v["planViews"], json!(["As Built", "Demolition", "New Work"]));
        assert_eq!(s.doc().unwrap().arch.plan_views.iter().filter(|v| v.name == "As Built").count(), 1);
    }

    #[test]
    fn planview_stages_makes_only_the_missing_and_refuses_a_clash() {
        // One already right, one deleted: the missing two are made, the right one is kept.
        let mut s = session_with_house();
        s.execute("planview", &json!({"name": "Demolition", "stage": "demolition", "open": false})).unwrap();
        let v = s.execute("planview.stages", &json!({})).unwrap();
        assert_eq!(v["planViews"], json!(["As Built", "Demolition", "New Work"]));
        let d = s.doc().unwrap();
        assert_eq!(d.arch.plan_views.iter().filter(|v| v.name == "Demolition").count(), 1);
        assert_eq!(d.arch.plan_view("Demolition").unwrap().stage, Some(PlanViewStage::Demolition));
        assert_eq!(d.arch.plan_view("As Built").unwrap().stage, Some(PlanViewStage::AsBuilt));
        // A name taken by a view of another kind, or another stage, refuses whole, naming it.
        let mut clash = session_with_house();
        clash.execute("planview", &json!({"name": "Demolition", "kind": "roof", "open": false})).unwrap();
        let before = clash.doc().unwrap().arch.plan_views.len();
        let err = clash.execute("planview.stages", &json!({})).unwrap_err().to_string();
        assert!(err.contains("Demolition"), "{err}");
        assert_eq!(clash.doc().unwrap().arch.plan_views.len(), before, "a clash makes none of the three");
        let mut wrong_stage = session_with_house();
        wrong_stage.execute("planview", &json!({"name": "New Work", "stage": "demolition", "open": false})).unwrap();
        let err = wrong_stage.execute("planview.stages", &json!({})).unwrap_err().to_string();
        assert!(err.contains("New Work"), "{err}");
        assert!(wrong_stage.doc().unwrap().arch.plan_view("As Built").is_none(), "a wrong-stage clash makes none");
    }

    #[test]
    fn planview_labels_marks_refuses_non_boolean() {
        let mut s = session_with_house();
        let err = s.execute("planview", &json!({ "name": "Marks", "labels": { "marks": "yes" } })).unwrap_err();
        assert!(err.to_string().contains("labels.marks"));
        assert!(!s.doc().unwrap().arch.plan_views.iter().any(|v| v.name == "Marks"));
    }
}

#[cfg(test)]
mod menu_group_tests {
    #[test]
    fn schedule_view_and_sheet_commands_sit_in_their_menu_groups() {
        const DS: &str = "Dimensions and Schedules";
        const VS: &str = "Views and Sheets";
        let three = |g: &'static str, l: &'static str| vec!["Architecture", g, l];
        let table: Vec<(&str, Vec<&str>)> = vec![
            ("schedule", three(DS, "Schedule")),
            ("schedule.edit", three(DS, "Edit Schedule")),
            ("schedule.delete", three(DS, "Delete Schedule")),
            ("view.note", three(DS, "View Note")),
            ("view.dim", three(DS, "View Dimension")),
            ("view.note.delete", three(DS, "Delete View Note")),
            ("elevation", three(VS, "Elevation")),
            ("section", three(VS, "Section")),
            ("view.delete", three(VS, "Delete View")),
            ("view.edit", three(VS, "Edit View")),
            ("viewsheet", three(VS, "View Sheet")),
            ("view3d", three(VS, "3D View")),
            ("walkthrough", three(VS, "Walkthrough")),
            ("sheet", three(VS, "Sheet")),
            ("sheet.edit", three(VS, "Edit Sheet")),
            ("sheet.delete", three(VS, "Delete Sheet")),
            ("sheet.list", three(VS, "List Sheets")),
            ("sheet.open", three(VS, "Open Sheet")),
            ("planview", vec!["Architecture", VS, "Plan Views", "New Plan View"]),
            ("planview.edit", vec!["Architecture", VS, "Plan Views", "Edit Plan View"]),
            ("planview.delete", vec!["Architecture", VS, "Plan Views", "Delete Plan View"]),
            ("planview.open", vec!["Architecture", VS, "Plan Views", "Open Plan View"]),
            ("planview.close", vec!["Architecture", VS, "Plan Views", "Close Plan View"]),
            ("planview.list", vec!["Architecture", VS, "Plan Views", "List Plan Views"]),
            ("planview.stages", vec!["Architecture", VS, "Plan Views", "Remodel Plan Views"]),
            ("framing.plan", vec!["Architecture", VS, "Plan Views", "Framing Plan"]),
        ];
        let specs = crate::cmd::command_specs();
        for (id, expected) in &table {
            let c = specs.iter().find(|c| c.id == *id);
            assert!(c.is_some(), "command {id} missing");
            if let Some(c) = c {
                assert_eq!(&c.menu[..], &expected[..], "menu path of {id}");
            }
        }
    }

    #[test]
    fn views_and_sheets_level_holds_fifteen_commands_and_the_plan_views_submenu() {
        let specs = crate::cmd::command_specs();
        let direct: Vec<_> = specs.iter().filter(|c| c.menu.len() == 3 && c.menu[0] == "Architecture" && c.menu[1] == "Views and Sheets").collect();
        let submenus: std::collections::HashSet<&'static str> =
            specs.iter().filter(|c| c.menu.len() == 4 && c.menu[0] == "Architecture" && c.menu[1] == "Views and Sheets").map(|c| c.menu[2]).collect();
        assert_eq!(direct.len(), 15, "the Views and Sheets level should hold 15 commands");
        assert_eq!(submenus.len(), 1, "the Views and Sheets level should hold one submenu");
        assert!(submenus.contains("Plan Views"), "that one submenu should be Plan Views");
        assert_eq!(
            specs
                .iter()
                .filter(|c| { c.menu.len() == 4 && c.menu[0] == "Architecture" && c.menu[1] == "Views and Sheets" && c.menu[2] == "Plan Views" })
                .count(),
            8,
            "the Plan Views submenu should hold 8 commands"
        );
        let immediate_children = direct.len() + submenus.len();
        assert!(immediate_children <= 16, "Views and Sheets must stay within its 16-child limit");
    }

    #[test]
    fn views_and_sheets_direct_children_are_the_named_commands() {
        let specs = crate::cmd::command_specs();
        let actual: std::collections::HashSet<&'static str> =
            specs.iter().filter(|c| c.menu.len() == 3 && c.menu[0] == "Architecture" && c.menu[1] == "Views and Sheets").map(|c| c.menu[2]).collect();
        let expected: std::collections::HashSet<&'static str> = [
            "Elevation",
            "All Elevations",
            "Section",
            "Delete View",
            "Edit View",
            "View Sheet",
            "3D View",
            "Walkthrough",
            "Sheet",
            "Edit Sheet",
            "Delete Sheet",
            "List Sheets",
            "Open Sheet",
            "Remake Picture",
            "Project Information",
        ]
        .iter()
        .copied()
        .collect();
        assert_eq!(actual, expected, "the Views and Sheets commands must be exactly these");
    }

    /// The camera commands in view.rs take no `.menu` call and must stay out of the
    /// menu tree (empty `menu`).
    #[test]
    fn camera_commands_carry_no_menu() {
        let specs = crate::cmd::command_specs();
        for id in ["camera", "camera.use", "camera.edit", "camera.delete", "camera.list", "camera.reset", "camera.orbit"] {
            match specs.iter().find(|c| c.id == id) {
                Some(c) => assert!(c.menu.is_empty(), "camera command {id} should carry no menu"),
                None => assert!(false, "command {id} is missing from command specs"),
            }
        }
    }

    /// The `Dimensions and Schedules` level is exactly the six commands the spec groups
    /// there (three from schedule.rs, three from view_notes.rs).
    #[test]
    fn dimensions_and_schedules_level_holds_the_named_group() {
        let specs = crate::cmd::command_specs();
        let actual: std::collections::HashSet<&'static str> = specs
            .iter()
            .filter(|c| c.menu.len() == 3 && c.menu[0] == "Architecture" && c.menu[1] == "Dimensions and Schedules")
            .map(|c| c.menu[2])
            .collect();
        let expected: std::collections::HashSet<&'static str> =
            ["Schedule", "Edit Schedule", "Delete Schedule", "View Note", "View Dimension", "Delete View Note"].iter().copied().collect();
        assert_eq!(actual, expected, "the Dimensions and Schedules level must hold exactly these six commands");
    }
}
