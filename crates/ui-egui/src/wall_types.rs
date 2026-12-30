//! Wall Types: the drawing's wall types, layer by layer, in one window. Every change runs one command at once, so the walls
//! of the type follow while the window is open, and one step back undoes it. The picture is a section through the wall.

use cadcraft_arch::library::ItemKind;
use cadcraft_arch::wall_layers::fill_of;
use cadcraft_doc::arch::{
    DimensionTo, Finish, LUMBER, LayerFunction, NO_FILL, RefSide, SOLID_FILL, WallLayer, WallType, is_builtin_wall_type, is_glass_type,
};
use cadcraft_geom::Vec2;
use egui::{Align2, RichText, Sense, pos2, vec2};
use serde_json::{Value, json};

use crate::CadApp;
use crate::palettes::{edit_field, number, pick_menu_named, prop_row};
use crate::theme::Tokens;

pub(crate) const DIALOG: &str = "walltypes";
/// Width of the list of types, and of the right side of the window.
const LIST: f32 = 170.0;
const SIDE: f32 = 560.0;
/// Height of the picture of the wall.
const PICTURE: f32 = 150.0;
/// How far the lines of a layer's pattern are apart in the picture, in points.
const PATTERN_PT: f32 = 11.0;
/// The patterns the window offers; a command takes any.
const FILLS: [&str; 6] = [NO_FILL, SOLID_FILL, "ANSI31", "ANSI37", "ZIGZAG", "BRICK"];

/// What the window remembers from frame to frame.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The type shown, by name.
    chosen: String,
    /// The layer the buttons work on, from 0.
    layer: usize,
    /// Why the last change was refused.
    refused: String,
}

/// Open the window for the commands of wall types picked or typed without parameters. JSON calls get the reply.
pub(crate) fn route(app: &mut CadApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !matches!(id, "walltype" | "walltype.edit" | "walltype.list" | "walltype.add" | "walltype.delete" | "walltype.use") || !params.is_null() {
        return None;
    }
    app.wall_types.refused.clear();
    app.ui.dialog = Some(DIALOG.into());
    Some(Ok(Value::Null))
}

/// Open the window on the type `name`.
pub(crate) fn open(app: &mut CadApp, name: Option<&str>) {
    app.wall_types = State { chosen: name.unwrap_or_default().to_string(), ..State::default() };
    app.ui.dialog = Some(DIALOG.into());
}

/// One command, and the name that the window shows afterwards.
struct Act {
    run: Vec<(&'static str, Value)>,
    then: Option<String>,
    /// Start this tool afterwards.
    start: Option<&'static str>,
}

fn act(cmd: &'static str, params: Value) -> Act {
    Act { run: vec![(cmd, params)], then: None, start: None }
}

fn perform(app: &mut CadApp, a: Act) {
    app.wall_types.refused.clear();
    for (cmd, params) in a.run {
        if let Err(e) = app.run(cmd, params) {
            // Without the name of the command: the window has no commands in it.
            app.wall_types.refused = e.rsplit_once("`: ").map_or(e.clone(), |_| e.splitn(2, "`: ").nth(1).unwrap_or(&e).to_string());
            return;
        }
    }
    if let Some(name) = a.then {
        app.wall_types.chosen = name;
    }
    if let Some(tool) = a.start {
        app.start(tool);
    }
}

/// The types that can be changed: those with layers of their own.
fn offered(types: &[WallType]) -> Vec<&WallType> {
    types.iter().filter(|t| !is_glass_type(&t.name) && !t.name.eq_ignore_ascii_case(cadcraft_doc::arch::CONCRETE_WALL_TYPE)).collect()
}

/// A name no type has yet: `stem`, or `stem` and a number.
fn free_name(types: &[WallType], stem: &str) -> String {
    let taken = |n: &str| is_builtin_wall_type(n) || types.iter().any(|t| t.name.trim().eq_ignore_ascii_case(n));
    let numbered = (2..).map(|n| format!("{stem} {n}"));
    std::iter::once(stem.to_string()).chain(numbered).find(|n| !taken(n)).unwrap_or_default()
}

/// The layers of `t` as the commands take them.
fn layers_param(layers: &[WallLayer]) -> Value {
    let one = |l: &WallLayer| {
        json!({
            "name": l.name, "material": l.material, "thickness": l.thickness, "function": l.role().key(), "fill": l.fill, "line": l.line,
            "rValue": l.r_value,
        })
    };
    layers.iter().map(one).collect()
}

/// The change of `t` that gives it `layers`. A main layer that was said by number goes along with its layer.
fn with_layers(t: &WallType, layers: &[WallLayer], main: Option<usize>) -> Act {
    let mut p = json!({ "name": t.name, "layers": layers_param(layers) });
    if t.main_layer.is_some() {
        p["mainLayer"] = json!(main.map(|m| m + 1));
    }
    act("walltype.edit", p)
}

fn function_label(f: LayerFunction) -> &'static str {
    match f {
        LayerFunction::Finish => crate::tl!("Finish"),
        LayerFunction::Sheathing => crate::tl!("Sheathing"),
        LayerFunction::Structure => crate::tl!("Structure"),
        LayerFunction::Insulation => crate::tl!("Insulation"),
        LayerFunction::Air => crate::tl!("Air gap"),
        LayerFunction::Board => crate::tl!("Board"),
    }
}

/// Pick one of `all`, shown by `label`; `name` is what assistive technology calls the menu.
fn choice<T: Copy + PartialEq>(ui: &mut egui::Ui, name: &str, now: T, all: &[T], label: impl Fn(T) -> String) -> Option<T> {
    let picked = pick_menu_named(ui, name, &label(now), all.iter().map(|x| label(*x)))?;
    all.iter().copied().find(|x| label(*x) == picked).filter(|x| *x != now)
}

pub(crate) fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let Ok(d) = app.session.doc() else {
        *open = false;
        return;
    };
    let units = (d.header.i64("LUNITS", 2), d.header.i64("LUPREC", 4));
    let types = d.arch.types.clone();
    let mut state = std::mem::take(&mut app.wall_types);
    let names = offered(&types);
    let shown = names.iter().find(|t| t.name.eq_ignore_ascii_case(&state.chosen)).or(names.last()).map(|t| (*t).clone());
    state.chosen = shown.as_ref().map(|t| t.name.clone()).unwrap_or_default();
    let mut todo = None;
    let mut bad = None;
    let window = egui::Window::new(crate::tl!("Wall Types")).id(egui::Id::unique("cc_wall_types")).open(open).collapsible(false).resizable(false);
    let t = Tokens::get();
    window.pivot(Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(LIST);
                list(ui, app, (&types, &names), &mut state, &mut todo);
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.set_width(SIDE);
                match &shown {
                    Some(w) => one_type(ui, (w, &types), units, &mut state, &mut todo, &mut bad),
                    None => {
                        ui.label(crate::tl!("This drawing has no wall types yet. Press New to make one."));
                    }
                }
            });
        });
        if !state.refused.is_empty() {
            ui.add(egui::Label::new(RichText::new(&state.refused).color(t.warn)).wrap());
        }
    });
    if let Some(text) = bad {
        state.refused = crate::tf!("Not a number or distance: {text}", text = text.trim());
    }
    app.wall_types = state;
    if let Some(a) = todo {
        perform(app, a);
    }
}

/// The list of types, and what one does with a whole type.
fn list(ui: &mut egui::Ui, app: &CadApp, (types, names): (&[WallType], &[&WallType]), state: &mut State, todo: &mut Option<Act>) {
    egui::ScrollArea::vertical().id_salt("wall_type_list").max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
        for w in names {
            if ui.selectable_label(w.name == state.chosen, &w.name).clicked() {
                (state.chosen, state.layer) = (w.name.clone(), 0);
                state.refused.clear();
            }
        }
    });
    ui.add_space(6.0);
    let chosen = names.iter().find(|w| w.name == state.chosen);
    let own = chosen.filter(|w| !is_builtin_wall_type(&w.name));
    ui.horizontal_wrapped(|ui| {
        if ui.button(crate::tl!("New")).clicked() {
            let name = free_name(types, crate::tl!("My wall"));
            *todo = Some(Act { then: Some(name.clone()), ..act("walltype", json!({ "name": name, "layers": layers_param(&first_layers()) })) });
        }
        if let Some(w) = chosen
            && ui.button(crate::tl!("Copy")).clicked()
        {
            let name = free_name(types, &w.name);
            let p = json!({
                "name": name, "layers": layers_param(&w.layers), "mainLayer": w.main_layer, "dimensionTo": w.dimension_to.key(),
                "reference": w.reference.key(), "studSize": w.stud.as_ref().map(ToString::to_string), "studSpacing": w.stud_spacing,
                "below": w.below.as_ref().map(|b| json!({ "type": b.wall_type, "height": b.height })),
            });
            *todo = Some(Act { then: Some(name), ..act("walltype", p) });
        }
        if let Some(w) = own
            && ui.button(crate::tl!("Delete")).clicked()
        {
            *todo = Some(act("walltype.delete", json!({ "name": w.name })));
        }
    });
    ui.add_space(6.0);
    ui.label(RichText::new(crate::tl!("User catalog")).strong());
    if let Some(w) = chosen
        && ui.button(crate::tl!("Add to User Catalog")).clicked()
    {
        let name = if is_builtin_wall_type(&w.name) { free_name(types, &w.name) } else { w.name.clone() };
        *todo = Some(act("library.add", json!({ "kind": "wallType", "objects": [w.name], "name": name })));
    }
    let saved: Vec<_> = app.session.library.items().iter().filter(|r| r.kind == ItemKind::WallType).collect();
    if !saved.is_empty()
        && let Some(picked) = pick_menu_named(ui, "User catalog", crate::tl!("Get From User Catalog"), saved.iter().map(|r| r.name.clone()))
        && let Some(item) = saved.iter().find(|r| r.name == picked)
    {
        let name = free_name(types, item.wall_types.first().map_or(&item.name, |t| &t.name));
        *todo = Some(Act { then: Some(name.clone()), ..act("walltype.add", json!({ "item": item.id, "name": name })) });
    }
}

/// What a new type starts with: a framed wall with a finish outside and a board inside.
fn first_layers() -> [WallLayer; 4] {
    let layer = |material: &str, thickness: f64, function: LayerFunction| WallLayer {
        thickness,
        material: material.into(),
        function: Some(function),
        ..WallLayer::default()
    };
    [
        layer("siding", 0.015, LayerFunction::Finish),
        layer("osb", 0.012, LayerFunction::Sheathing),
        layer("wood", 0.14, LayerFunction::Structure),
        layer("drywall", 0.0125, LayerFunction::Board),
    ]
}

/// The right side: name, picture, layers and settings of `w`.
fn one_type(
    ui: &mut egui::Ui,
    (w, types): (&WallType, &[WallType]),
    units: (i64, i64),
    state: &mut State,
    todo: &mut Option<Act>,
    bad: &mut Option<String>,
) {
    let id = egui::Id::unique(("wall_type", &w.name));
    state.layer = state.layer.min(w.layers.len().saturating_sub(1));
    let length = |v: f64| cadcraft_engine::units::format_distance(v, units.0, units.1);
    let edit = |key: &str, v: Value| act("walltype.edit", json!({ "name": w.name, key: v }));
    ui.name_inputs(crate::tl!("Name").to_string(), |ui| {
        prop_row(ui, "Name", |ui| {
            if is_builtin_wall_type(&w.name) {
                ui.label(&w.name);
            } else if let Some(name) = edit_field(ui, id.with("name"), w.name.clone()) {
                *todo = Some(Act { then: Some(name.trim().to_string()), ..edit("newName", json!(name)) });
            }
        });
    });
    let mut total = crate::tf!("Total thickness: {total}", total = length(w.total()));
    if let Some(r) = w.r_total() {
        total = format!("{total}     {}", crate::tf!("R-value of all layers: {r}", r = trimmed(r)));
    }
    ui.label(RichText::new(total).strong());
    if let Some(picked) = picture(ui, w, state.layer) {
        state.layer = picked;
    }
    layer_table(ui, w, (id, &length), state, todo, bad);
    layer_buttons(ui, w, state, todo);
    ui.separator();
    settings(ui, (w, types), (id, &length), todo, bad);
    ui.separator();
    ui.horizontal(|ui| {
        if ui.button(crate::tl!("Draw Walls of This Type")).clicked() {
            *todo = Some(Act { start: Some("wall"), ..act("walltype.use", json!({ "name": w.name })) });
        }
        if ui.button(crate::tl!("Give It to the Selected Walls")).clicked() {
            *todo = Some(act("wall.edit", json!({ "type": w.name })));
        }
    });
    if w.rules && !is_builtin_wall_type(&w.name) {
        let below = w.below.as_ref().and_then(|b| types.iter().find(|t| t.name.eq_ignore_ascii_case(&b.wall_type)));
        let text = if w.is_outside() || below.is_some_and(WallType::is_outside) {
            crate::tl!("New walls of this type are outside walls.")
        } else {
            crate::tl!("New walls of this type are inside walls.")
        };
        ui.label(RichText::new(text).color(Tokens::get().text_dim));
    }
    if !w.rules {
        ui.label(
            RichText::new(crate::tl!("Walls of this type have thicknesses of their own until you change it here.")).color(Tokens::get().text_dim),
        );
    }
}

/// A number without zeros behind it.
fn trimmed(v: f64) -> String {
    let text = format!("{v:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The wall as a section shows it, outside at the left. Answers the layer clicked.
fn picture(ui: &mut egui::Ui, w: &WallType, chosen: usize) -> Option<usize> {
    let t = Tokens::get();
    let (all, resp) = ui.allocate_exact_size(vec2(ui.available_width(), PICTURE), Sense::click());
    let said: Vec<String> = w.layers.iter().enumerate().map(|(i, l)| format!("{} {}", i + 1, l.label())).collect();
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Image, true, crate::tf!("Section from outside to inside: {layers}", layers = said.join(", ")))
    });
    let p = ui.painter_at(all);
    p.rect_filled(all, 3.0, t.field);
    let total = w.total();
    if !(total.is_finite() && total > 0.0) {
        return None;
    }
    let small = crate::theme::small();
    p.text(pos2(all.left() + 6.0, all.center().y), Align2::LEFT_CENTER, crate::tl!("Outside"), small.clone(), t.text_dim);
    p.text(pos2(all.right() - 6.0, all.center().y), Align2::RIGHT_CENTER, crate::tl!("Inside"), small.clone(), t.text_dim);
    let wall = egui::Rect::from_min_max(pos2(all.left() + 70.0, all.top() + 18.0), pos2(all.right() - 70.0, all.bottom() - 6.0));
    // A metre is so many points; a thin wall is drawn larger than a thick one.
    let scale = f64::from(wall.width()) / total;
    let at: Vec<f32> = w.boundaries().iter().map(|b| wall.left() + (b * scale) as f32).collect();
    let mut hit = None;
    for (i, x) in at.windows(2).enumerate() {
        let &[a, b] = x else { continue };
        let band = egui::Rect::from_min_max(pos2(a, wall.top()), pos2(b, wall.bottom()));
        if i == chosen {
            p.rect_filled(band, 0.0, t.select_bg);
        }
        match fill_of(w, i) {
            SOLID_FILL => _ = p.rect_filled(band.shrink2(vec2(1.0, 0.0)), 0.0, t.text_dim),
            NO_FILL => {}
            name => {
                let corner = |q: egui::Pos2| Vec2::new(f64::from(q.x), -f64::from(q.y));
                let ring = [band.left_top(), band.right_top(), band.right_bottom(), band.left_bottom()].map(corner);
                for run in cadcraft_render::pattern_strokes(name, &ring, f64::from(PATTERN_PT)) {
                    let line: Vec<egui::Pos2> = run.iter().map(|q| pos2(q.x as f32, -q.y as f32)).collect();
                    p.add(egui::Shape::line(line, egui::Stroke::new(1.0, t.text_faint)));
                }
            }
        }
        // Numbers that would run into each other are left to the table.
        if b - a > 9.0 {
            p.text(pos2((a + b) / 2.0, all.top() + 9.0), Align2::CENTER_CENTER, i + 1, small.clone(), t.text);
        }
        if resp.clicked() && resp.interact_pointer_pos().is_some_and(|q| q.x >= a && q.x < b) {
            hit = Some(i);
        }
    }
    for x in &at {
        p.line_segment([pos2(*x, wall.top()), pos2(*x, wall.bottom())], egui::Stroke::new(1.0, t.text));
    }
    hit
}

type Show<'a> = (egui::Id, &'a dyn Fn(f64) -> String);

fn layer_table(ui: &mut egui::Ui, w: &WallType, (id, length): Show<'_>, state: &mut State, todo: &mut Option<Act>, bad: &mut Option<String>) {
    let main = w.main_layer.and_then(|m| usize::try_from(m).ok()).map(|m| m.saturating_sub(1));
    let mut change = |i: usize, f: &dyn Fn(&mut WallLayer)| {
        let mut layers = w.layers.clone();
        if let Some(l) = layers.get_mut(i) {
            f(l);
        }
        *todo = Some(with_layers(w, &layers, main));
    };
    egui::ScrollArea::vertical().id_salt("wall_type_layers").max_height(210.0).auto_shrink([false, true]).show(ui, |ui| {
        egui::Grid::new("wall_type_grid").num_columns(6).spacing([6.0, 4.0]).show(ui, |ui| {
            for head in [
                crate::tl!("Wall layer"),
                crate::tl!("Material"),
                crate::tl!("Function"),
                crate::tl!("Layer thickness"),
                crate::tl!("Pattern"),
                crate::tl!("R-value"),
            ] {
                ui.label(RichText::new(head).color(Tokens::get().text_dim));
            }
            ui.end_row();
            for (i, l) in w.layers.iter().enumerate() {
                let of = |what: &str| crate::tf!("Layer {n}: {what}", n = i + 1, what = what);
                let row = id.with(("layer", i));
                if ui.selectable_label(i == state.layer, format!("  {}  ", i + 1)).clicked() {
                    state.layer = i;
                }
                cell(ui, 165.0, of(crate::tl!("Material")), |ui| {
                    let shown = if l.material.starts_with("item:") { l.label() } else { &l.material };
                    let typed = ui.allocate_ui(vec2(130.0, 22.0), |ui| edit_field(ui, row.with("material"), shown.to_string())).inner;
                    // A finish shows in 3D. Any other word is only what the layer is called.
                    let finishes = Finish::ALL.iter().filter(|f| f.for_walls()).map(|f| f.name().to_string());
                    let picked = pick_menu_named(ui, &of(crate::tl!("Finish")), "...", finishes);
                    if let Some(v) = typed.or(picked) {
                        change(i, &|l| (l.material, l.name) = (v.trim().to_string(), String::new()));
                    }
                });
                cell(ui, 100.0, of(crate::tl!("Function")), |ui| {
                    if let Some(f) = choice(ui, &of(crate::tl!("Function")), l.role(), &LayerFunction::ALL, |f| function_label(f).to_string()) {
                        change(i, &|l| l.function = Some(f));
                    }
                });
                cell(ui, 90.0, of(crate::tl!("Layer thickness")), |ui| {
                    if let Some(v) = number(edit_field(ui, row.with("thickness"), length(l.thickness)), bad) {
                        change(i, &|l| l.thickness = v);
                    }
                });
                cell(ui, 90.0, of(crate::tl!("Pattern")), |ui| {
                    let own = l.fill.clone();
                    let mut all: Vec<Option<String>> = vec![None];
                    all.extend(FILLS.map(|f| Some(f.to_string())));
                    let label = |f: &Option<String>| match f.as_deref() {
                        None => crate::tl!("By function").to_string(),
                        Some(NO_FILL) => crate::tl!("None").to_string(),
                        Some(SOLID_FILL) => crate::tl!("Filled").to_string(),
                        Some(name) => name.to_string(),
                    };
                    if let Some(picked) = pick_menu_named(ui, &of(crate::tl!("Pattern")), &label(&own), all.iter().map(label))
                        && let Some(f) = all.iter().find(|f| label(f) == picked).filter(|f| **f != own)
                    {
                        change(i, &|l| l.fill = f.clone());
                    }
                });
                cell(ui, 60.0, of(crate::tl!("R-value")), |ui| {
                    if let Some(v) = edit_field(ui, row.with("r"), l.r_value.map(trimmed).unwrap_or_default()) {
                        match v.trim() {
                            "" => change(i, &|l| l.r_value = None),
                            v => match v.parse::<f64>() {
                                Ok(r) => change(i, &|l| l.r_value = Some(r)),
                                Err(_) => *bad = Some(v.to_string()),
                            },
                        }
                    }
                });
                ui.end_row();
            }
        });
    });
}

/// One place of the table, with a name for assistive technology.
fn cell(ui: &mut egui::Ui, width: f32, name: String, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui(vec2(width, 22.0), |ui| ui.name_inputs(name, add));
}

/// Insert, move and remove the chosen layer.
fn layer_buttons(ui: &mut egui::Ui, w: &WallType, state: &mut State, todo: &mut Option<Act>) {
    let (at, n) = (state.layer, w.layers.len());
    let mut order: Vec<usize> = (0..n).collect();
    let mut inserted = None;
    let mut done = false;
    ui.horizontal(|ui| {
        let on = |ui: &mut egui::Ui, may: bool, text: &str| ui.add_enabled(may, egui::Button::new(text)).clicked();
        if on(ui, true, crate::tl!("Insert Before")) {
            (inserted, done) = (Some(at), true);
        }
        if on(ui, true, crate::tl!("Insert After")) {
            (inserted, done) = (Some((at + 1).min(n)), true);
        }
        if on(ui, at > 0, crate::tl!("Move to Outside")) {
            order.swap(at, at.saturating_sub(1));
            (state.layer, done) = (at.saturating_sub(1), true);
        }
        if on(ui, at + 1 < n, crate::tl!("Move to Inside")) {
            order.swap(at, at + 1);
            (state.layer, done) = (at + 1, true);
        }
        if on(ui, n > 1, crate::tl!("Remove")) {
            order.remove(at);
            done = true;
        }
    });
    if !done {
        return;
    }
    let mut layers: Vec<(Option<usize>, WallLayer)> = order.iter().filter_map(|i| Some((Some(*i), w.layers.get(*i)?.clone()))).collect();
    if let Some(i) = inserted {
        let [_, _, _, board] = first_layers();
        layers.insert(i.min(layers.len()), (None, board));
        state.layer = i;
    }
    let main = w.main_layer.and_then(|m| usize::try_from(m).ok()).map(|m| m.saturating_sub(1));
    let main = main.and_then(|m| layers.iter().position(|(was, _)| *was == Some(m)));
    let layers: Vec<WallLayer> = layers.into_iter().map(|(_, l)| l).collect();
    *todo = Some(with_layers(w, &layers, main));
}

fn settings(ui: &mut egui::Ui, (w, types): (&WallType, &[WallType]), (id, length): Show<'_>, todo: &mut Option<Act>, bad: &mut Option<String>) {
    let edit = |key: &str, v: Value| act("walltype.edit", json!({ "name": w.name, key: v }));
    let half = SIDE / 2.0 - 8.0;
    let row = |ui: &mut egui::Ui, label: &'static str, add: &mut dyn FnMut(&mut egui::Ui)| {
        ui.allocate_ui(vec2(half, 24.0), |ui| {
            ui.name_inputs(crate::i18n::t(label).to_string(), |ui| prop_row(ui, label, |ui| add(ui)));
        });
    };
    let automatic = || crate::tl!("Automatic").to_string();
    let house = || crate::tl!("As the house").to_string();
    ui.horizontal(|ui| {
        row(ui, "Main layer", &mut |ui| {
            let named = |m: u32| {
                let l = usize::try_from(m).ok().and_then(|m| w.layers.get(m.checked_sub(1)?));
                l.map_or_else(automatic, |l| format!("{m} {}", l.label()))
            };
            let all: Vec<u32> = (0..=u32::try_from(w.layers.len()).unwrap_or(0)).collect();
            if let Some(m) = choice(ui, "Main layer", w.main_layer.unwrap_or(0), &all, named) {
                *todo = Some(edit("mainLayer", if m == 0 { Value::Null } else { json!(m) }));
            }
        });
        row(ui, "Dimensions to", &mut |ui| {
            let label = |d| match d {
                DimensionTo::Surface => crate::tl!("Surface").to_string(),
                DimensionTo::MainLayer => crate::tl!("Main layer").to_string(),
                DimensionTo::Center => crate::tl!("Middle").to_string(),
            };
            if let Some(d) = choice(ui, "Dimensions to", w.dimension_to, &DimensionTo::ALL, label) {
                *todo = Some(edit("dimensionTo", json!(d.key())));
            }
        });
    });
    ui.horizontal(|ui| {
        row(ui, "Side that stays", &mut |ui| {
            let label = |r| match r {
                RefSide::Right => crate::tl!("Outside").to_string(),
                RefSide::Left => crate::tl!("Inside").to_string(),
                RefSide::Centre => crate::tl!("Middle").to_string(),
            };
            if let Some(r) = choice(ui, "Side that stays", w.reference, &[RefSide::Right, RefSide::Left, RefSide::Centre], label) {
                *todo = Some(edit("reference", json!(r.key())));
            }
        });
        row(ui, "Stud size", &mut |ui| {
            let now = w.stud.as_ref().map_or_else(house, ToString::to_string);
            let sizes = std::iter::once(house()).chain(LUMBER.iter().map(|(_, name, ..)| (*name).to_string()).filter(|n| !n.starts_with("LVL")));
            if let Some(size) = pick_menu_named(ui, "Stud size", &now, sizes) {
                *todo = Some(edit("studSize", if size == house() { Value::Null } else { json!(size) }));
            }
        });
    });
    ui.horizontal(|ui| {
        row(ui, "Stud spacing", &mut |ui| match edit_field(ui, id.with("spacing"), w.stud_spacing.map(length).unwrap_or_default()) {
            Some(v) if v.trim().is_empty() => *todo = Some(edit("studSpacing", Value::Null)),
            typed => *todo = number(typed, bad).map(|v| edit("studSpacing", json!(v))).or(todo.take()),
        });
    });
    let none = || crate::tl!("None").to_string();
    let height = w.below.as_ref().map_or(0.9, |b| b.height);
    ui.horizontal(|ui| {
        row(ui, "Type below", &mut |ui| {
            let now = w.below.as_ref().map_or_else(none, |b| b.wall_type.clone());
            let others = offered(types).into_iter().filter(|t| t.rules && t.name != w.name).map(|t| t.name.clone());
            if let Some(name) = pick_menu_named(ui, "Type below", &now, std::iter::once(none()).chain(others)) {
                *todo = Some(edit("below", if name == none() { Value::Null } else { json!({ "type": name, "height": height }) }));
            }
        });
        if let Some(b) = &w.below {
            row(ui, "Up to height", &mut |ui| {
                if let Some(v) = number(edit_field(ui, id.with("height"), length(b.height)), bad) {
                    *todo = Some(edit("below", json!({ "type": b.wall_type, "height": v })));
                }
            });
        }
    });
}

#[cfg(test)]
mod tests;
