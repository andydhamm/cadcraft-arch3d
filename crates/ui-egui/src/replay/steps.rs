//! The steps, against [`Driver`]. Moved from `tests/support/ui_runner.rs` with their meaning kept.

use super::{Driver, answer, failed};
use crate::regions::Regions;
use egui::{Event, Modifiers, PointerButton, pos2, vec2};
use serde_json::{Value, json};

/// What one run of a script knows besides the step: the window size it was written for, whether
/// it renders, where shots go, and a drag the script holds.
pub struct Cx<'a> {
    pub size: [f32; 2],
    pub render: bool,
    pub out: Option<&'a std::path::Path>,
    pub held: Option<egui::Pos2>,
}

/// The kind of a JSON value, for a refusal that does not quote the hostile input back.
pub fn value_kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

/// Plays one step; `None` for a `restart` step, which the caller does (it rebuilds the app).
pub fn play<D: Driver>(d: &mut D, step: &Value, cx: &mut Cx<'_>) -> Option<Value> {
    let Some(map) = step.as_object() else { return Some(failed("a step must be an object")) };
    let params = || map.get("params").cloned().unwrap_or_else(|| json!({}));
    let text = |k: &str| map.get(k).and_then(Value::as_str).map(str::to_owned);
    let size = cx.size;
    Some(if let Some(id) = text("run") {
        d.run(&id, params(), map.get("quiet").and_then(Value::as_bool).unwrap_or(false))
    } else if let Some(method) = text("control") {
        d.control(&method, params())
    } else if map.contains_key("inspect") {
        d.control("ui.inspect", json!({}))
    } else if let Some(target) = map.get("see") {
        see(d, target, step, cx.render)
    } else if map.contains_key("drag") {
        answer(drag(d, step, &mut cx.held))
    } else if map.contains_key("release") {
        answer(release(d, &mut cx.held))
    } else if map.contains_key("click") {
        answer(click(d, step))
    } else if let Some(name) = text("key") {
        answer(key(d, &name))
    } else if let Some(name) = text("label") {
        let index = map.get("index").and_then(Value::as_u64).map(|i| i as usize);
        let in_panel = text("in");
        answer(label(d, &name, index, in_panel.as_deref(), size))
    } else if let Some(wanted) = map.get("keyword") {
        answer(keyword(d, wanted, size))
    } else if map.contains_key("plan") {
        answer(plan_click(d, step))
    } else if let Some(scroll_val) = map.get("scroll") {
        match scroll_val.as_str() {
            Some(panel) => {
                let to = map.get("to").and_then(Value::as_str).unwrap_or("");
                answer(scroll_to(d, panel, to, size))
            }
            None => answer(scroll(d, step)),
        }
    } else if let Some(typed) = text("text") {
        answer(type_text(d, &typed))
    } else if let Some(name) = text("shot") {
        answer(shot(d, step, &name, cx.out, cx.render, cx.held.is_some()))
    } else if map.contains_key("restart") {
        return None;
    } else {
        failed(format!("unknown step {step}"))
    })
}

fn point(v: Option<&Value>) -> Result<egui::Pos2, String> {
    let a = v.and_then(Value::as_array).filter(|a| a.len() == 2).ok_or("click needs [x, y]")?;
    let n = |i: usize| a.get(i).and_then(Value::as_f64).filter(|x| x.is_finite()).ok_or("click needs two finite numbers");
    Ok(pos2(n(0)? as f32, n(1)? as f32))
}

/// The regions of the window now, from `ui.inspect` and `cmdline.state`.
fn regions<D: Driver>(d: &mut D, size: [f32; 2]) -> Regions {
    let inspect = d.control("ui.inspect", json!({}));
    let cmdline = d.control("cmdline.state", json!({}));
    Regions::new(&inspect["reply"], &cmdline["reply"], size)
}

pub fn click<D: Driver>(d: &mut D, step: &Value) -> Result<Value, String> {
    let pos = point(step.get("click"))?;
    let button = match step.get("button").and_then(Value::as_str) {
        None | Some("primary") => PointerButton::Primary,
        Some("secondary") => PointerButton::Secondary,
        Some(other) => return Err(format!("unknown button {other:?}")),
    };
    let double = step.get("double").and_then(Value::as_bool).unwrap_or(false);
    d.event(Event::PointerMoved(pos));
    if double || step.get("settle").and_then(Value::as_bool).unwrap_or(false) {
        // A widget takes the press only once a frame has seen the pointer over it.
        d.frames(1);
    }
    d.event(Event::PointerButton { pos, button, pressed: true, modifiers: Modifiers::NONE });
    if double {
        d.quick_frames(1);
    } else {
        d.frames(1);
    }
    d.event(Event::PointerButton { pos, button, pressed: false, modifiers: Modifiers::NONE });
    if double {
        d.quick_frames(1);
        // A test driver's step is 0.25 s, longer than egui's default double-click delay.
        d.set_double_click_delay(1.0);
        d.event(Event::PointerButton { pos, button, pressed: true, modifiers: Modifiers::NONE });
        d.quick_frames(1);
        d.event(Event::PointerButton { pos, button, pressed: false, modifiers: Modifiers::NONE });
    }
    d.frames(1);
    Ok(json!({}))
}

pub fn key<D: Driver>(d: &mut D, name: &str) -> Result<Value, String> {
    let key = egui::Key::from_name(name).ok_or_else(|| format!("unknown key {name:?}"))?;
    for pressed in [true, false] {
        d.event(Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE });
        if pressed {
            d.frames(1);
        }
    }
    d.frames(1);
    Ok(json!({}))
}

fn label<D: Driver>(d: &mut D, text: &str, index: Option<usize>, in_panel: Option<&str>, size: [f32; 2]) -> Result<Value, String> {
    let node_rects = d.labelled(text);
    if node_rects.is_empty() {
        return Err(format!("{text:?} is not visible: no widget with that label exists"));
    }
    let before = regions(d, size);
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(size[0], size[1]));
    // A node counts only if its centre is inside the window and inside a visible panel.
    let mut visible: Vec<(usize, String)> = Vec::new();
    let mut hidden: Vec<usize> = Vec::new();
    for (i, rect) in node_rects.iter().enumerate() {
        let c = rect.center();
        match before.of(c).filter(|_| window.contains(c)) {
            Some(region) => visible.push((i, region)),
            None => hidden.push(i),
        }
    }
    // "matches" is the full pre-filter snapshot (every node the window shows in some
    // region), so an `"in"` pick still reports every visible twin, not just the panel's.
    let all_visible: Vec<(usize, String)> = visible.clone();
    let wanted = match in_panel {
        Some(panel) => match before.panel_rect(panel) {
            Ok(rect) => Some((panel, rect)),
            // A panel named by "in" that has no usable rect is a "not visible"
            // refusal that names the panel the script asked for.
            Err(_) => return Err(format!("{text:?} is not visible in {panel}")),
        },
        None => None,
    };
    if let Some((_, rect)) = &wanted {
        visible.retain(|(i, _)| rect.contains(node_rects[*i].center()));
    }
    // The edit toolbar repeats what the right-click menu and Properties offer, in both panes: a step that names such a
    // button means the one that was opened for it.
    if visible.len() > 1 && visible.iter().any(|(i, _)| !before.on_edit_bar(node_rects[*i].center())) {
        visible.retain(|(i, _)| !before.on_edit_bar(node_rects[*i].center()));
    }
    if visible.is_empty() {
        let docks = before.docks();
        let column = |c: egui::Pos2| match &wanted {
            Some((name, rect)) => rect.x_range().contains(c.x).then(|| (*name).to_string()),
            None => docks.iter().find(|(_, r)| r.x_range().contains(c.x)).map(|(n, _)| n.clone()),
        };
        let clipped = hidden.iter().find_map(|&i| column(node_rects[i].center()));
        return Err(match clipped {
            Some(panel) => format!("{text:?} is not visible: it is scrolled out of {panel}"),
            None if !hidden.is_empty() => format!("{text:?} is not visible: it is outside the window or every panel"),
            None => format!("{text:?} is not visible: no widget with that label is shown in {}", in_panel.unwrap_or("any panel")),
        });
    }
    let filtered: Vec<usize> = visible.iter().map(|(i, _)| *i).collect();
    let chosen_idx = match (filtered.len(), index) {
        (n, Some(i)) if i >= n => return Err(format!("{n} visible widgets are labelled {text:?}, so \"index\" must be under {n}")),
        (_, Some(i)) => filtered[i],
        (1, None) => filtered[0],
        (n, None) => {
            let panels: Vec<&str> = visible.iter().map(|(_, r)| r.as_str()).collect();
            let all_same = panels.iter().all(|p| *p == panels[0]);
            return Err(if all_same {
                format!("{n} visible widgets are labelled {text:?} (all in {}): pick one with \"index\"", panels[0])
            } else {
                format!("{n} visible widgets are labelled {text:?} ({}): name the panel with \"in\"", panels.join(", "))
            });
        }
    };
    let rect = node_rects[chosen_idx];
    let center = rect.center();
    click(d, &json!({"click": [center.x, center.y]}))?;
    // The panels are read again after the click, which may have moved them.
    let after = regions(d, size);
    let in_name = after.of(center).unwrap_or_else(|| "drawing".to_string());
    // Every visible twin is reported, not only those in the named panel; the toolbar's repeat of it is none.
    let on_bar = |i: usize| before.on_edit_bar(node_rects[i].center());
    let twins = all_visible.iter().filter(|(i, _)| on_bar(chosen_idx) || !on_bar(*i));
    let matches: Vec<String> = twins.map(|(i, _)| after.of(node_rects[*i].center()).unwrap_or_else(|| "drawing".to_string())).collect();
    Ok(json!({
        "at": [center.x, center.y],
        "rect": [rect.left(), rect.top(), rect.width(), rect.height()],
        "in": in_name,
        "matches": matches
    }))
}

/// `{"scroll": "<panel>", "to": "<label>"}`: scroll a panel until a labelled widget is wholly
/// inside its visible area, at most 200 turns of three wheel lines each.
pub fn scroll_to<D: Driver>(d: &mut D, panel: &str, label: &str, size: [f32; 2]) -> Result<Value, String> {
    let panel_rect = regions(d, size).panel_rect(panel)?;
    let panel_center = panel_rect.center();
    let mut turns = 0;
    loop {
        // Nodes whose centre is inside the panel's columns, also those scrolled out above or below.
        let candidates: Vec<egui::Rect> = d.labelled(label).into_iter().filter(|r| panel_rect.x_range().contains(r.center().x)).collect();
        // The twin nearest the panel's middle, so the least scrolling.
        let Some(node_rect) = candidates.into_iter().min_by(|r1, r2| {
            let d1 = (r1.center().y - panel_center.y).abs();
            let d2 = (r2.center().y - panel_center.y).abs();
            d1.partial_cmp(&d2).unwrap_or(std::cmp::Ordering::Equal)
        }) else {
            return Err(format!("no widget labelled {label:?} in {panel:?}"));
        };
        if node_rect.left() >= panel_rect.left()
            && node_rect.right() <= panel_rect.right()
            && node_rect.top() >= panel_rect.top()
            && node_rect.bottom() <= panel_rect.bottom()
        {
            return Ok(json!({"rect": [node_rect.left(), node_rect.top(), node_rect.width(), node_rect.height()]}));
        }
        if turns >= 200 {
            return Err(format!("{label:?} never came into view in {panel:?}"));
        }
        // Above the middle scrolls up (positive lines), below it down.
        let lines = if node_rect.center().y < panel_center.y { 3.0 } else { -3.0 };
        scroll(d, &json!({"scroll": [panel_center.x, panel_center.y], "lines": lines}))?;
        turns += 1;
    }
}

/// Turns the wheel `lines` lines over a window point: `{"scroll": [x, y], "lines": -8}`. Negative
/// lines scroll the content up (further down a list).
pub fn scroll<D: Driver>(d: &mut D, step: &Value) -> Result<Value, String> {
    let pos = point(step.get("scroll")).map_err(|e| e.replace("click", "scroll"))?;
    if !pos.is_finite() {
        return Err("scroll needs finite coordinates".into());
    }
    let lines =
        step.get("lines").and_then(Value::as_f64).filter(|l| l.is_finite() && l.abs() <= 1000.0).ok_or("scroll needs \"lines\", a finite number")?;
    d.event(Event::PointerMoved(pos));
    d.frames(1);
    d.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        source: egui::MouseWheelSource::Unknown,
        delta: vec2(0.0, lines as f32),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    d.frames(2);
    Ok(json!({}))
}

/// Types `text` into whatever has the keyboard, as one text event.
fn type_text<D: Driver>(d: &mut D, text: &str) -> Result<Value, String> {
    d.event(Event::Text(text.to_owned()));
    d.frames(1);
    Ok(json!({}))
}

/// The window point of the drawing point `[x, y]`, from the plan's rect and view in `ui.inspect`.
fn plan_point<D: Driver>(d: &mut D, v: Option<&Value>) -> Result<egui::Pos2, String> {
    let world = point(v).map_err(|e| e.replace("click", "plan"))?;
    let seen = d.control("ui.inspect", json!({}));
    let reply = &seen["reply"];
    let num = |v: &Value| v.as_f64().filter(|x| x.is_finite());
    let rect: Vec<f64> = reply["canvasRect"].as_array().map(|a| a.iter().filter_map(num).collect()).unwrap_or_default();
    let centre: Vec<f64> = reply["view"]["center"].as_array().map(|a| a.iter().filter_map(num).collect()).unwrap_or_default();
    let height = num(&reply["view"]["height"]).filter(|h| *h > 0.0);
    let (Some(height), 4, 2) = (height, rect.len(), centre.len()) else {
        return Err("plan needs an open drawing and a drawn plan panel".into());
    };
    let scale = rect[3] / height;
    let x = rect[0] + rect[2] / 2.0 + (f64::from(world.x) - centre[0]) * scale;
    let y = rect[1] + rect[3] / 2.0 - (f64::from(world.y) - centre[1]) * scale;
    if !x.is_finite() || !y.is_finite() {
        return Err(format!("the drawing point [{}, {}] maps to a non-finite screen point", world.x, world.y));
    }
    if x < rect[0] || x > rect[0] + rect[2] || y < rect[1] || y > rect[1] + rect[3] {
        return Err(format!("the drawing point [{}, {}] is outside the plan panel at this zoom", world.x, world.y));
    }
    Ok(pos2(x as f32, y as f32))
}

/// Clicks the plan at a drawing point.
fn plan_click<D: Driver>(d: &mut D, step: &Value) -> Result<Value, String> {
    let at = plan_point(d, step.get("plan"))?;
    let mut as_click = step.clone();
    as_click["click"] = json!([at.x, at.y]);
    click(d, &as_click)?;
    Ok(json!({"at": [at.x, at.y]}))
}

/// The window points per drawing unit of the plan, from `ui.inspect`.
fn plan_scale<D: Driver>(d: &mut D) -> Result<f64, String> {
    let seen = d.control("ui.inspect", json!({}));
    let reply = &seen["reply"];
    let rect_height = reply["canvasRect"].get(3).and_then(Value::as_f64).filter(|x| x.is_finite() && *x > 0.0);
    let height = reply["view"]["height"].as_f64().filter(|x| x.is_finite() && *x > 0.0);
    match (rect_height, height) {
        (Some(r), Some(v)) => Ok(r / v),
        _ => Err("drag needs an open drawing and a drawn plan panel".into()),
    }
}

/// The centre of the shown handle of `part` (see `ui.inspect` `handles`), preferring a selected object's.
fn handle_centre<D: Driver>(d: &mut D, part: &str) -> Result<egui::Pos2, String> {
    let seen = d.control("ui.inspect", json!({}));
    let reply = &seen["reply"];
    let selected: Vec<&str> = reply["session"]["selection"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let shown = reply["handles"].as_array().map(Vec::as_slice).unwrap_or_default();
    let matching: Vec<&Value> = shown.iter().filter(|e| e["part"].as_str() == Some(part)).collect();
    let chosen = matching.iter().find(|e| e["id"].as_str().is_some_and(|id| selected.contains(&id))).or(matching.first());
    let rect: Vec<f32> = chosen
        .and_then(|e| e["rect"].as_array())
        .map(|a| a.iter().filter_map(Value::as_f64).filter(|x| x.is_finite()).map(|x| x as f32).collect())
        .unwrap_or_default();
    match (chosen, rect.as_slice()) {
        (Some(_), [x, y, w, h]) => Ok(pos2(x + w / 2.0, y + h / 2.0)),
        _ => Err(format!("no handle \"{part}\" is shown")),
    }
}

/// One finite `[x, y]` of a drag path.
pub fn path_pair(v: &Value) -> Result<(f64, f64), String> {
    let a = v.as_array().filter(|a| a.len() == 2);
    match a.map(|a| (a[0].as_f64(), a[1].as_f64())) {
        Some((Some(x), Some(y))) if x.is_finite() && y.is_finite() => Ok((x, y)),
        _ => Err("each drag point needs [x, y] as two finite numbers".into()),
    }
}

/// Presses the primary button, moves along a path and releases (the `drag` step), or with `hold`
/// leaves the button down at the last point in `held`. Answers `{"from": [x, y], "to": [x, y]}`.
fn drag<D: Driver>(d: &mut D, step: &Value, held: &mut Option<egui::Pos2>) -> Result<Value, String> {
    if held.is_some() {
        return Err("a drag is already held; release it first".into());
    }
    let list = match (step.get("to"), step.get("by")) {
        (Some(_), Some(_)) => return Err("drag takes either \"to\" or \"by\", not both".into()),
        (None, None) => return Err("drag needs \"to\" or \"by\"".into()),
        (Some(v), None) | (None, Some(v)) => v,
    };
    let by = step.get("by").is_some();
    let list = list.as_array().filter(|a| !a.is_empty() && a.len() <= 64).ok_or("drag needs 1 to 64 points")?;
    let pairs = list.iter().map(path_pair).collect::<Result<Vec<_>, _>>()?;
    let frames = match step.get("frames") {
        None => 8,
        Some(v) => v.as_u64().filter(|n| (1..=120).contains(n)).ok_or("frames must be a whole number from 1 to 120")? as usize,
    };
    let screen = step.get("screen").and_then(Value::as_bool).unwrap_or(false);
    let handle = step.get("drag").and_then(|d| d.get("handle"));
    let from = match handle {
        Some(part) => handle_centre(d, part.as_str().ok_or("a handle is named by its part")?)?,
        None if screen => point(step.get("drag")).map_err(|e| e.replace("click", "drag"))?,
        None => plan_point(d, step.get("drag")).map_err(|e| e.replace("plan", "drag"))?,
    };
    let mut path = Vec::with_capacity(pairs.len());
    if by {
        let scale = plan_scale(d)?;
        for (dx, dy) in &pairs {
            path.push(pos2(from.x + (dx * scale) as f32, from.y - (dy * scale) as f32));
        }
    } else {
        for (x, y) in &pairs {
            path.push(if screen && handle.is_none() {
                pos2(*x as f32, *y as f32)
            } else {
                plan_point(d, Some(&json!([x, y]))).map_err(|e| e.replace("plan", "drag"))?
            });
        }
    }
    // Every frame advances the clock (at least 1/30 s), which is what turns the press into a drag
    // (canvas/press.rs: DRAG_DELAY outside TOLERANCE).
    d.event(Event::PointerMoved(from));
    d.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    d.frames(1);
    let mut at = from;
    for next in &path {
        for i in 1..=frames {
            let t = i as f32 / frames as f32;
            d.event(Event::PointerMoved(at + (*next - at) * t));
            d.frames(1);
        }
        at = *next;
    }
    if step.get("hold").and_then(Value::as_bool).unwrap_or(false) {
        *held = Some(at);
    } else {
        d.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        d.frames(2);
    }
    Ok(json!({"from": [from.x, from.y], "to": [at.x, at.y]}))
}

/// Lets go of a held drag at its last position (the `release` step).
pub fn release<D: Driver>(d: &mut D, held: &mut Option<egui::Pos2>) -> Result<Value, String> {
    let at = held.take().ok_or("no drag is held")?;
    d.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    d.frames(2);
    Ok(json!({"at": [at.x, at.y]}))
}

/// Clicks a keyword widget of the command line (the `keyword` step).
fn keyword<D: Driver>(d: &mut D, wanted: &Value, size: [f32; 2]) -> Result<Value, String> {
    let seen = d.control("cmdline.state", json!({}));
    let state = seen.get("reply").ok_or("cmdline.state failed")?;
    if state.get("running").is_none_or(Value::is_null) {
        return Err("keyword needs a running prompt".into());
    }
    let widgets = state.get("keywordWidgets").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let name = |w: &Value| w.get("keyword").and_then(Value::as_str).map(str::to_owned);
    let found = match wanted {
        Value::String(k) => widgets
            .iter()
            .find(|w| name(w).is_some_and(|n| n == *k))
            .or_else(|| widgets.iter().find(|w| name(w).is_some_and(|n| n.eq_ignore_ascii_case(k)))),
        v => v.as_u64().and_then(|n| usize::try_from(n).ok()).and_then(|n| widgets.get(n)),
    };
    let Some((widget, k)) = found.and_then(|w| Some((w, name(w)?))) else {
        let offered: Vec<String> = widgets.iter().filter_map(name).collect();
        return Err(format!("no keyword {wanted} at this prompt; its keywords are [{}]", offered.join(", ")));
    };
    let rect = |v: Option<&Value>| v.and_then(crate::regions::rect_of);
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(size[0], size[1]));
    let (Some(r), Some(line)) = (rect(widget.get("rect")), rect(state.get("rect"))) else {
        return Err(format!("the keyword {k} has no drawn rect"));
    };
    if !window.expand(0.5).contains_rect(r) || !line.expand(0.5).contains_rect(r) {
        return Err(format!("the keyword {k} is drawn outside the command line or the window"));
    }
    let at = r.center();
    click(d, &json!({"click": [at.x, at.y]}))?;
    Ok(json!({"at": [at.x, at.y], "keyword": k}))
}

/// Whether the plan or the 3D view shows `target` (the `see` step). `"in": "plan"` asks the plan;
/// `"click": true` (3D form) clicks the 3D view at the point the reply gives, once the target is
/// visible.
fn see<D: Driver>(d: &mut D, target: &Value, step: &Value, render: bool) -> Value {
    let name = target.as_str().map_or_else(|| target.to_string(), str::to_owned);
    if step.get("in").and_then(Value::as_str) == Some("plan") {
        let hidden = |why: &str| failed(format!("{name} is not visible in the plan: {why}"));
        let seen = d.control("plan.see", json!({"target": target}));
        if seen["ok"] != true {
            return hidden(seen["error"].as_str().unwrap_or("the control method failed"));
        }
        let reply = &seen["reply"];
        if reply["visible"] == true {
            return seen;
        }
        let at = reply["at"].as_array().and_then(|a| Some(format!("[{}, {}]", a.first()?, a.get(1)?)));
        let picked = reply["picked"].as_str().unwrap_or("nothing");
        return hidden(&format!("the click at {} takes {picked}", at.as_deref().unwrap_or("[no point]")));
    }
    let mut seen = see_3d(d, target);
    if seen["ok"] == true && render {
        // What the pick lands on: the pixel with the scene, and with its meshes not drawn.
        let ppp = d.pixels_per_point();
        let at = point(Some(&seen["reply"]["at"]));
        let pictures = at.and_then(|at| {
            let pixel = median_at(&d.render()?, at, ppp);
            d.control("view3d.blank", json!({"on": true}));
            d.frames(3);
            let behind = d.render();
            // The meshes are drawn again whatever the second render answered, so a photograph that
            // fails never leaves the 3D view blank for the steps after it.
            d.control("view3d.blank", json!({"on": false}));
            d.frames(3);
            Ok::<_, String>((pixel, median_at(&behind?, at, ppp)))
        });
        match pictures {
            Ok((pixel, behind)) => {
                seen["reply"]["pixel"] = json!(pixel);
                seen["reply"]["behind"] = json!(behind);
            }
            Err(e) => return failed(format!("{name} cannot be photographed: {e}")),
        }
    }
    if seen["ok"] == true && step.get("click").and_then(Value::as_bool) == Some(true) {
        let at = &seen["reply"]["at"];
        let clicked = point(Some(at)).and_then(|p| {
            click(d, &json!({"click": [p.x, p.y], "settle": true}))?;
            d.click_3d_without_picture(p);
            Ok(json!({}))
        });
        return match clicked {
            Ok(_) => seen,
            Err(e) => failed(format!("{name} cannot be clicked in the 3D view: {e}")),
        };
    }
    seen
}

/// Whether the 3D view shows `target`.
fn see_3d<D: Driver>(d: &mut D, target: &Value) -> Value {
    let name = target.as_str().map_or_else(|| target.to_string(), str::to_owned);
    let hidden = |why: &str| failed(format!("{name} is not visible in the 3D view: {why}"));
    let seen = d.control("view3d.see", json!({"target": target}));
    if seen["ok"] != true {
        return hidden(seen["error"].as_str().unwrap_or("the control method failed"));
    }
    let reply = &seen["reply"];
    if reply["visible"] == true {
        return seen;
    }
    let at = reply["at"].as_array().and_then(|a| Some(format!("[{}, {}]", a.first()?, a.get(1)?)));
    let struck = reply["struck"].as_str().unwrap_or("nothing");
    hidden(&format!("the pick at {} strikes {struck}", at.as_deref().unwrap_or("[no point]")))
}

/// 64-bit FNV-1a over the RGB bytes (no alpha) of the block `rect` = `[x0, y0, x1, y1]` (end
/// exclusive) of `pixels`, RGBA rows `width` pixels wide, row by row. Pixels outside the buffer are
/// skipped.
pub fn fnv1a_rgb(pixels: &[u8], width: usize, rect: [usize; 4]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for y in rect[1]..rect[3] {
        for x in rect[0]..rect[2].min(width) {
            let at = (y * width + x) * 4;
            if let Some(rgb) = pixels.get(at..at + 3) {
                for b in rgb {
                    hash = (hash ^ u64::from(*b)).wrapping_mul(0x100000001b3);
                }
            }
        }
    }
    hash
}

/// Lets the pointer leave the window and settles three frames, so no hover highlight, tooltip or
/// cursor is in the picture. Not done while a button is held or when `keep` is set. Answers the
/// pointer position egui holds afterwards.
pub fn prepare_shot<D: Driver>(d: &mut D, held: bool, keep: bool) -> Option<[f32; 2]> {
    if !held && !keep {
        d.event(Event::PointerGone);
        d.frames(3);
    }
    d.pointer().map(|p| [p.x, p.y])
}

/// The pixel block of a rect `[x, y, w, h]` in points, clipped to the picture and rounded inward.
pub fn pixel_rect(v: &Value, ppp: f32, width: usize, height: usize) -> Option<[usize; 4]> {
    let a = v.as_array()?;
    let n = |i: usize| a.get(i).and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| x as f32 * ppp);
    let (x, y) = (n(0)?, n(1)?);
    let (x1, y1) = (x + n(2)?, y + n(3)?);
    let lo = |v: f32, max: usize| (v.ceil().max(0.0) as usize).min(max);
    let hi = |v: f32, max: usize| (v.floor().max(0.0) as usize).min(max);
    let r = [lo(x, width), lo(y, height), hi(x1, width), hi(y1, height)];
    (r[0] < r[2] && r[1] < r[3]).then_some(r)
}

/// The median (by r+g+b) of the 7x7 pixels round the point `at` (in points) of a picture.
pub fn median_at(img: &image::RgbaImage, at: egui::Pos2, ppp: f32) -> [u8; 3] {
    let (cx, cy) = ((at.x * ppp).round() as i64, (at.y * ppp).round() as i64);
    let mut px = Vec::with_capacity(49);
    for y in cy - 3..=cy + 3 {
        for x in cx - 3..=cx + 3 {
            if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
                let p = img.get_pixel(x as u32, y as u32).0;
                px.push([p[0], p[1], p[2]]);
            }
        }
    }
    px.sort_by_key(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]));
    px.get(px.len() / 2).copied().unwrap_or([0, 0, 0])
}

pub fn shot<D: Driver>(d: &mut D, step: &Value, name: &str, out: Option<&std::path::Path>, render: bool, held: bool) -> Result<Value, String> {
    if !render {
        return Err("shot needs \"render\": true".into());
    }
    let out = out.ok_or("shot needs CADCRAFT_UI_OUT")?;
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return Err(format!("{name:?} is not a plain file name"));
    }
    let keep = step.get("keepPointer").and_then(Value::as_bool).unwrap_or(false);
    let pointer = prepare_shot(d, held, keep);
    let img = d.render()?;
    img.save(out.join(name)).map_err(|e| e.to_string())?;
    let (w, ht) = (img.width() as usize, img.height() as usize);
    let ppp = d.pixels_per_point();
    let inspect = d.control("ui.inspect", json!({}));
    let seen = &inspect["reply"];
    let state = d.control("cmdline.state", json!({}));
    let panel = |v: &Value| {
        pixel_rect(v, ppp, w, ht)
            .map(|r| json!({"rect": [r[0], r[1], r[2] - r[0], r[3] - r[1]], "digest": format!("{:016x}", fnv1a_rgb(img.as_raw(), w, r))}))
    };
    Ok(json!({
        "width": img.width(),
        "height": img.height(),
        "pointer": pointer,
        "prompt": state["reply"]["running"],
        "history": state["reply"]["history"],
        "digest": format!("{:016x}", fnv1a_rgb(img.as_raw(), w, [0, 0, w, ht])),
        "panels": {
            "canvas": panel(&seen["canvasRect"]),
            "view3d": panel(&seen["workspaceView"]["view3d"]["pictureRect"]),
        },
    }))
}

/// Why `expect` does not hold for `result` (the result of the step it checks), or None when it
/// holds.
pub fn expect_break(expect: &Value, result: &Value) -> Option<String> {
    let Some(map) = expect.as_object() else {
        return Some("expect must be an object".into());
    };
    let at = map.get("at").and_then(Value::as_str).unwrap_or("");
    let found = result.pointer(at);
    let mut tests = 0;
    for (op, want) in map.iter().filter(|(k, _)| k.as_str() != "at") {
        tests += 1;
        let size = found.and_then(|v| v.as_array().map(Vec::len).or_else(|| v.as_object().map(|o| o.len())));
        let holds = match op.as_str() {
            "exists" => want.as_bool() == Some(found.is_some_and(|v| !v.is_null())),
            "equals" => match (found.and_then(Value::as_f64), want.as_f64()) {
                (Some(a), Some(b)) => (a - b).abs() <= 1e-6 * b.abs().max(1.0),
                _ => found == Some(want),
            },
            "len" => size.map(|n| n as u64) == want.as_u64(),
            "minLen" => size.zip(want.as_u64()).is_some_and(|(n, w)| n as u64 >= w),
            "min" => found.and_then(Value::as_f64).zip(want.as_f64()).is_some_and(|(a, b)| a >= b),
            "max" => found.and_then(Value::as_f64).zip(want.as_f64()).is_some_and(|(a, b)| a <= b),
            "contains" => match found {
                Some(Value::String(s)) => want.as_str().is_some_and(|w| s.contains(w)),
                Some(Value::Array(a)) => a.contains(want),
                _ => false,
            },
            other => return Some(format!("unknown expect test {other:?} (exists, equals, len, minLen, min, max, contains)")),
        };
        if !holds {
            let got = found.map_or("nothing".to_owned(), |v| {
                let text = v.to_string();
                if text.len() > 600 { format!("{}...", text.chars().take(600).collect::<String>()) } else { text }
            });
            return Some(format!("expected {op} {want} at {at:?}, found {got}"));
        }
    }
    (tests == 0).then(|| "expect has no test".to_owned())
}
