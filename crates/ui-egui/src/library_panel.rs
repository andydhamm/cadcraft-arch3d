//! The Library side panel: the nine category tiles, a folder tree, the results as a grid of icons
//! or a list, a search box with its chips, Back and Forward, saved filters, the Favorites star and
//! the details of the selected item. A thin view over the engine's `library`, `library.item`,
//! `library.icon`, `library.tag` and `library.filter` commands: it never reaches into the
//! library itself, so the native and web builds behave alike.

use std::collections::BTreeMap;

use egui::RichText;
use serde_json::{Value, json};

use crate::CadApp;

/// The tag the star toggles.
const FAVORITES: &str = "Favorites";
/// The chip kinds, as the `library` command names them.
const CHIP_KINDS: [&str; 7] = ["category", "folder", "symbolType", "placement", "source", "style", "tag"];
/// Icons requested per frame at most, so a long result list fills in over a few frames.
const ICONS_PER_FRAME: usize = 8;
/// Milliseconds after which a frame asks for no other icon: a detailed model takes long to draw.
const ICONS_MS: f64 = 12.0;
/// Height a result takes at least, to tell whether it can be seen.
const TILE_ROOM: f32 = 60.0;
/// Icon textures kept; the cache is emptied when it grows past this.
const MAX_TEXTURES: usize = 512;
/// Pixel size of the tile and result icons.
const ICON_PX: u64 = 64;

/// Icon textures by request key, with the icon's hash (a texture handle has no `Debug`).
#[derive(Clone, Default)]
struct Textures(BTreeMap<String, (String, egui::TextureHandle)>);

impl std::fmt::Debug for Textures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Textures({})", self.0.len())
    }
}

impl std::ops::Deref for Textures {
    type Target = BTreeMap<String, (String, egui::TextureHandle)>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Textures {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// The panel's state, kept in [`crate::UiState`] (never persisted).
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The last `library` reply.
    reply: Option<Value>,
    /// The search box text.
    text: String,
    /// The chips of the query shown, as `(kind, value)`.
    chips: Vec<(String, String)>,
    /// The selected item and its `library.item` record.
    selected: Option<String>,
    detail: Option<Value>,
    /// Results as a list rather than a grid.
    list_mode: bool,
    /// The name typed for Save Filter, the saved filters' names.
    filter_name: String,
    filters: Vec<String>,
    filters_loaded: bool,
    /// The chip menu's kind and value.
    chip_kind: usize,
    chip_value: String,
    /// The last error, if any.
    note: String,
    /// Icon textures by request key (`category:<name>` or `item:<id>`) with the icon's hash.
    textures: Textures,
    /// Requests that failed, not repeated.
    no_icon: std::collections::BTreeSet<String>,
    /// The details' preview turned by dragging: yaw and pitch (degrees) and zoom.
    yaw: f64,
    pitch: f64,
    zoom: f64,
    /// The preview shows the top-down plan view.
    plan: bool,
    /// The Edit Item form, open on the selected user item.
    edit: Option<crate::library_edit::EditState>,
    /// The material editor, open under the results.
    editor: Option<crate::material_editor::MaterialEditor>,
}

/// What a click asks for, run once the panel is drawn.
enum Act {
    Search,
    AddChip(String, String),
    RemoveChip(usize),
    Category(String),
    Folder(String),
    Back,
    Forward,
    Select(String),
    Star(String, bool),
    SaveFilter,
    ApplyFilter(String),
    DeleteFilter(String),
    Copy(String),
    Edit(String),
    NewMaterial,
    EditMaterial(String),
}

/// An editor on user material `item`, or on a new material for `None`.
fn editor_for(app: &CadApp, item: Option<&str>) -> Result<crate::material_editor::MaterialEditor, String> {
    match item {
        None => Ok(crate::material_editor::MaterialEditor::new_material()),
        Some(id) => match app.session.library.item(id) {
            Some(rec) if rec.catalog == "user" && rec.material.is_some() => Ok(crate::material_editor::MaterialEditor::from_item(rec)),
            Some(_) => Err(crate::tl!("Only a material in the User catalog can be edited").to_owned()),
            None => Err(crate::tl!("No such item").to_owned()),
        },
    }
}

/// Open the material editor, on user material `item` or, with `None`, on a new material, and open
/// the Library panel. A refusal names why.
pub(crate) fn open_editor(app: &mut CadApp, item: Option<&str>) -> Result<Value, String> {
    let editor = editor_for(app, item)?;
    app.ui.library.editor = Some(editor);
    let _ = app.run("ui.dock", json!({"operation": "open", "panel": "library"}));
    Ok(json!({"item": item}))
}

/// The `material.editor` command: it opens the editor for `item`, else for the selected item when
/// that is a user material, else for a new material.
pub(crate) fn editor_command(app: &mut CadApp, params: &Value) -> Result<Value, String> {
    let named = params.get("item").and_then(Value::as_str).map(str::to_owned);
    let selected =
        app.ui.library.selected.clone().filter(|id| app.session.library.item(id).is_some_and(|r| r.catalog == "user" && r.material.is_some()));
    open_editor(app, named.as_deref().or(selected.as_deref()))
}

/// The New Material button at the top of the Materials category and of the User catalog.
fn new_material_button(st: &State, ui: &mut egui::Ui, act: &mut Option<Act>) {
    let on = st.chips.iter().any(|(k, v)| k == "category" && (v == "Materials" || v == cadcraft_arch::library::Category::User.name()));
    if on && st.editor.is_none() {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if ui.button(crate::tl!("New Material")).clicked() {
                *act = Some(Act::NewMaterial);
            }
        });
    }
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// Take the query a reply carries as the panel's text and chips.
fn adopt(st: &mut State, reply: Value) {
    if let Some(q) = reply.get("query") {
        st.text = str_of(q, "text").to_owned();
        st.chips = list(q, "chips").iter().map(|c| (str_of(c, "kind").to_owned(), str_of(c, "value").to_owned())).collect();
    }
    st.reply = Some(reply);
    st.note.clear();
}

/// Run `library` with the panel's text and chips.
fn search(app: &mut CadApp, st: &mut State) {
    let chips: Vec<Value> = st.chips.iter().map(|(k, v)| json!({"kind": k, "value": v})).collect();
    match app.run("library", json!({"text": st.text, "chips": chips})) {
        Ok(r) => adopt(st, r),
        Err(e) => st.note = e,
    }
}

/// Show the Library filtered to `category` (Replace from Library).
pub(crate) fn show_category(app: &mut CadApp, category: &str) {
    let mut st = std::mem::take(&mut app.ui.library);
    st.chips.retain(|(k, _)| k != "category" && k != "folder");
    st.chips.push(("category".into(), category.to_owned()));
    search(app, &mut st);
    app.ui.library = st;
}

fn step(app: &mut CadApp, st: &mut State, key: &str) {
    match app.run("library", json!({ key: true })) {
        Ok(r) => adopt(st, r),
        Err(e) => st.note = e,
    }
}

fn refresh_filters(app: &mut CadApp, st: &mut State) {
    if let Ok(r) = app.run("library.filter", json!({})) {
        st.filters = list(&r, "filters").iter().map(|f| str_of(f, "name").to_owned()).collect();
        st.filters_loaded = true;
    }
}

/// Select item `id` for the details and arm it: a material or finish becomes the material of the
/// `paint.material` command (started if it is not running), anything else arms `library.place`,
/// whose point the next click in the plan canvas or the 3D pane gives. Esc disarms.
fn select(app: &mut CadApp, st: &mut State, id: &str) {
    if refresh_detail(app, st, id) {
        // Replace from Library: the choice replaces the object instead of arming a placement.
        if crate::pane3d::finish_replace(app, id) {
            return;
        }
        st.yaw = -30.0;
        st.pitch = 25.0;
        st.zoom = 1.0;
        st.plan = false;
        arm(app, st, id);
    }
}

/// Reload the details of `id` without arming it.
fn refresh_detail(app: &mut CadApp, st: &mut State, id: &str) -> bool {
    match app.run("library.item", json!({"item": id})) {
        Ok(r) => {
            st.selected = Some(id.to_owned());
            st.detail = r.get("item").cloned();
            true
        }
        Err(e) => {
            st.note = e;
            false
        }
    }
}

/// Arm item `id` (see [`select`]).
fn arm(app: &mut CadApp, st: &mut State, id: &str) {
    let kind = st.detail.as_ref().map_or("", |d| str_of(d, "kind")).to_owned();
    app.pane3d.paint_item = Some(id.to_owned());
    app.pane3d.armed = None;
    // A running command does the work here, not the pane's own painter.
    app.pane3d.tool = crate::pane3d::PaintTool::Off;
    // A user copy of a material reports kind `group`, with the real kind in `of`.
    let of = st.detail.as_ref().map_or("", |d| str_of(d, "of")).to_owned();
    if kind == "material" || kind == "finish" || of == "material" || of == "finish" {
        give_painter(app, st, id);
        return;
    }
    if kind == "wallType" {
        // It comes into the drawing, and the Wall tool goes on with it.
        app.pane3d.paint_item = None;
        if app.session.prompting() {
            let _ = app.session.input(cadcraft_engine::Input::Cancel);
        }
        let added = app.run("walltype.add", json!({ "item": id }));
        let used = added.and_then(|r| app.run("walltype.use", json!({ "name": r.pointer("/type/name") })));
        match used {
            Ok(_) => app.start("wall"),
            Err(e) => st.note = e,
        }
        return;
    }
    if app.session.prompting() {
        let _ = app.session.input(cadcraft_engine::Input::Cancel);
    }
    app.start("library.place");
    if !app.session.prompting() {
        st.note = crate::tl!("Cannot place that here").to_owned();
        return;
    }
    match app.session.input(cadcraft_engine::Input::Text(id.to_owned())) {
        Ok(_) if app.session.prompting() => app.pane3d.armed = Some(id.to_owned()),
        Ok(_) => {}
        Err(e) => {
            st.note = e.to_string();
            let _ = app.session.input(cadcraft_engine::Input::Cancel);
        }
    }
}

/// Make material or finish `id` the material of `paint.material`: a running painter keeps
/// running and takes it; otherwise whatever command runs is cancelled and the painter started.
fn give_painter(app: &mut CadApp, st: &mut State, id: &str) {
    use cadcraft_engine::Input;
    const PAINT: &str = "paint.material";
    let painting = |app: &CadApp| app.session.running.as_ref().is_some_and(|r| r.id == PAINT);
    st.note.clear();
    if !painting(app) {
        if app.session.prompting() {
            let _ = app.session.input(Input::Cancel);
        }
        app.start(PAINT);
        if !painting(app) {
            st.note = crate::tl!("Cannot paint here").to_owned();
            return;
        }
    }
    // The painter may have a material already (chosen before, or sampled by the eyedropper).
    let chosen = app.session.current_prompt().is_some_and(|p| p.keywords.iter().any(|k| k == "Material"));
    let key = if id.starts_with("finish:") { id.to_owned() } else { format!("item:{id}") };
    let ready = if chosen { app.session.input(Input::Keyword("Material".into())) } else { Ok(()) };
    if let Err(e) = ready.and_then(|()| app.session.input(Input::Text(key))) {
        st.note = e.to_string();
    }
}

/// Run `library {for: key}` and show its answer in the Library panel, opening the panel.
pub fn narrow(app: &mut CadApp, key: &str) -> Result<(), String> {
    let reply = app.run("library", json!({"for": key}))?;
    adopt(&mut app.ui.library, reply);
    let _ = app.run("ui.dock", json!({"operation": "open", "panel": "library"}));
    Ok(())
}

/// Ask `library.icon` for an image and decode its PNG, with the icon's hash.
fn fetch_icon(app: &mut CadApp, params: Value) -> Option<(String, image::RgbaImage)> {
    let r = app.run("library.icon", params).ok()?;
    let hash = str_of(&r, "hash").to_owned();
    let png = cadcraft_engine::cmd::file::base64_decode(r.get("png")?.as_str()?)?;
    let img = image::load_from_memory_with_format(&png, image::ImageFormat::Png).ok()?.to_rgba8();
    Some((hash, img))
}

/// Size of the details' preview image.
const PREVIEW_PX: f32 = 256.0;

/// The 256 px preview of the selected item: drag to turn it, the wheel zooms, "Plan" shows it
/// from above.
fn preview(app: &mut CadApp, st: &mut State, ui: &mut egui::Ui) {
    let Some(id) = st.selected.clone() else { return };
    if st.zoom <= 0.0 {
        (st.yaw, st.pitch, st.zoom) = (-30.0, 25.0, 1.0);
    }
    let pitch = if st.plan { 89.9 } else { st.pitch };
    let key = format!("{id}|{:.0}|{:.0}|{:.2}|{}", st.yaw, pitch, st.zoom, st.plan);
    if st.textures.get("preview").is_none_or(|(k, _)| *k != key) {
        let params = json!({"item": id, "size": PREVIEW_PX as u32, "yaw": st.yaw.round(), "pitch": pitch.round().clamp(-89.9, 89.9), "zoom": st.zoom, "cache": false});
        if let Some((_, img)) = fetch_icon(app, params) {
            let size = [img.width() as usize, img.height() as usize];
            let tex =
                ui.ctx().load_texture("library-preview", egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR);
            st.textures.insert("preview".into(), (key, tex));
        }
    }
    ui.horizontal(|ui| {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(PREVIEW_PX, PREVIEW_PX), egui::Sense::click_and_drag());
        if let Some((_, tex)) = st.textures.get("preview") {
            ui.painter().image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        if response.dragged() && !st.plan {
            let d = response.drag_delta();
            st.yaw = (st.yaw - f64::from(d.x) * 0.5 + 180.0).rem_euclid(360.0) - 180.0;
            st.pitch = (st.pitch + f64::from(d.y) * 0.5).clamp(-85.0, 85.0);
        }
        if response.hovered() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel != 0.0 {
                st.zoom = (st.zoom * (f64::from(wheel) / 400.0).exp()).clamp(0.25, 4.0);
            }
        }
        ui.vertical(|ui| {
            if ui.selectable_label(st.plan, crate::tl!("Plan")).clicked() {
                st.plan = !st.plan;
            }
        });
    });
}

/// The texture for an icon request, asking the engine for it the first time.
fn icon(app: &mut CadApp, st: &mut State, ctx: &egui::Context, key: &str, budget: &mut usize) -> Option<egui::TextureHandle> {
    if let Some((_, tex)) = st.textures.get(key) {
        return Some(tex.clone());
    }
    if st.no_icon.contains(key) || *budget == 0 {
        return None;
    }
    *budget -= 1;
    let params = match key.split_once(':') {
        Some(("category", name)) => json!({"category": name, "size": ICON_PX}),
        Some(("item", id)) => json!({"item": id, "size": ICON_PX}),
        _ => return None,
    };
    let start = crate::now_ms();
    let fetched = fetch_icon(app, params);
    let spent = (crate::now_ms() - start) / ICONS_MS * ICONS_PER_FRAME as f64;
    *budget = budget.saturating_sub(spent as usize);
    let Some((hash, img)) = fetched else {
        st.no_icon.insert(key.to_owned());
        return None;
    };
    // Same hash as another request: share its texture.
    if let Some((_, tex)) = st.textures.values().find(|(h, _)| *h == hash) {
        let tex = tex.clone();
        st.textures.insert(key.to_owned(), (hash, tex.clone()));
        return Some(tex);
    }
    if st.textures.len() >= MAX_TEXTURES {
        st.textures.clear();
    }
    let size = [img.width() as usize, img.height() as usize];
    let tex = ctx.load_texture(format!("library-{key}"), egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR);
    st.textures.insert(key.to_owned(), (hash, tex.clone()));
    Some(tex)
}

/// The chip menu's selected kind, kept inside the table: the state can hold one out of range (a
/// hostile or saved value), which shows the last kind rather than indexing past the end.
fn chip_kind_index(kind: usize) -> usize {
    kind.min(CHIP_KINDS.len() - 1)
}

/// A button with an optional icon above its caption; `caption` is also its accessible name.
fn tile(ui: &mut egui::Ui, tex: Option<&egui::TextureHandle>, caption: &str, selected: bool, width: f32) -> egui::Response {
    let t = crate::theme::Tokens::get();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 84.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), caption));
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&response, selected);
        ui.painter().rect(rect, 3.0, visuals.bg_fill, visuals.bg_stroke, egui::StrokeKind::Inside);
        if let Some(tex) = tex {
            let img = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.min.y + 24.0), egui::vec2(40.0, 40.0));
            ui.painter().image(tex.id(), img, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        let galley = ui.painter().layout(caption.to_owned(), crate::theme::body(), t.text, width - 6.0);
        let pos = egui::pos2(rect.center().x - galley.size().x / 2.0, rect.min.y + 46.0);
        ui.painter().with_clip_rect(rect).galley(pos, galley, t.text);
    }
    response
}

fn size_text(item: &Value) -> String {
    match item.get("size").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()) {
        Some(s) if s.len() == 3 => format!("{:.2} × {:.2} × {:.2} m", s[0], s[1], s[2]),
        _ => String::new(),
    }
}

/// A device, hardware, light or material item's settings as one line of text.
fn settings_text(item: &Value) -> String {
    let num = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64);
    let mut parts: Vec<String> = Vec::new();
    if let Some(d) = item.get("device").filter(|d| d.is_object()) {
        parts.push(format!("{} · {} {}", str_of(d, "style"), d.get("gangs").and_then(Value::as_u64).unwrap_or(1), crate::tl!("gang")));
        let ports: Vec<&str> = list(d, "ports").iter().filter_map(Value::as_str).collect();
        if !ports.is_empty() {
            parts.push(ports.join(", "));
        }
    }
    if let Some(h) = item.get("hardware").filter(|h| h.is_object()) {
        parts.push(str_of(h, "finish").replace('-', " "));
        if let Some(s) = h.get("size").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_f64) {
            parts.push(format!("{} {s:.3} m", crate::tl!("Length")));
        }
    }
    if let Some(l) = item.get("light").filter(|l| l.is_object()) {
        parts.push(format!("{} {}", num(l, "lumens").unwrap_or(0.0), crate::tl!("lm")));
        parts.push(format!("{} K", num(l, "kelvin").unwrap_or(0.0)));
        if let Some(c) = num(l, "cone") {
            parts.push(format!("{c} °"));
        }
        if !str_of(l, "ies").is_empty() {
            parts.push(str_of(l, "ies").to_owned());
        }
    }
    if let Some(m) = item.get("material").filter(|m| m.is_object()) {
        for k in ["roughness", "metalness", "transparency"] {
            if let Some(v) = num(m, k) {
                parts.push(format!("{k} {v:.2}"));
            }
        }
    }
    parts.join(" · ")
}

fn is_favorite(item: &Value) -> bool {
    list(item, "tags").iter().any(|t| t.as_str() == Some(FAVORITES))
}

fn categories(app: &mut CadApp, st: &mut State, ui: &mut egui::Ui, act: &mut Option<Act>, budget: &mut usize) {
    let Some(reply) = st.reply.clone() else { return };
    let active = st.chips.iter().find(|(k, _)| k == "category").map(|(_, v)| v.clone());
    let width = ((ui.available_width() - 32.0) / 3.0).max(60.0);
    egui::Grid::new("library-categories").num_columns(3).spacing([4.0, 4.0]).show(ui, |ui| {
        for (i, c) in list(&reply, "categories").iter().enumerate() {
            let name = str_of(c, "name");
            let tex = icon(app, st, ui.ctx(), &format!("category:{name}"), budget);
            let count = c.get("items").and_then(Value::as_u64).unwrap_or(0);
            let r = tile(ui, tex.as_ref(), name, active.as_deref() == Some(name), width).on_hover_text(format!("{count}"));
            if r.clicked() {
                *act = Some(Act::Category(name.to_owned()));
            }
            if i % 3 == 2 {
                ui.end_row();
            }
        }
    });
}

fn folders(ui: &mut egui::Ui, st: &State, act: &mut Option<Act>) {
    let Some(reply) = st.reply.as_ref() else { return };
    let folders = list(reply, "folders");
    if folders.is_empty() {
        return;
    }
    let active = st.chips.iter().find(|(k, _)| k == "folder").map(|(_, v)| v.as_str());
    ui.add_space(4.0);
    ui.label(RichText::new(crate::tl!("Folders")).strong());
    for f in folders {
        let name = str_of(f, "name");
        let n = f.get("items").and_then(Value::as_u64).unwrap_or(0);
        if ui.selectable_label(active == Some(name), format!("{name} ({n})")).clicked() {
            *act = Some(Act::Folder(name.to_owned()));
        }
    }
}

fn results(app: &mut CadApp, st: &mut State, ui: &mut egui::Ui, act: &mut Option<Act>, budget: &mut usize) {
    let t = crate::theme::Tokens::get();
    let Some(reply) = st.reply.clone() else { return };
    let items = list(&reply, "items");
    if items.is_empty() {
        ui.label(RichText::new(crate::tl!("No items match")).color(t.text_dim));
        return;
    }
    if st.list_mode {
        for item in items {
            let id = str_of(item, "id");
            ui.horizontal(|ui| {
                star(ui, item, act);
                let on = st.selected.as_deref() == Some(id);
                if ui.selectable_label(on, str_of(item, "name")).clicked() {
                    *act = Some(Act::Select(id.to_owned()));
                }
                ui.label(RichText::new(str_of(item, "category")).color(t.text_dim));
                ui.label(RichText::new(size_text(item)).color(t.text_dim));
            });
        }
        return;
    }
    let width = ((ui.available_width() - 32.0) / 3.0).max(60.0);
    // A grid, not a wrapped row: a wrapped row does not break between these two-widget cells.
    egui::Grid::new("library-results").num_columns(3).spacing([4.0, 4.0]).show(ui, |ui| {
        for (i, item) in items.iter().enumerate() {
            let id = str_of(item, "id");
            // Only what can be seen: a library holds more items than textures are kept.
            let place = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, TILE_ROOM));
            let tex = if ui.is_rect_visible(place) { icon(app, st, ui.ctx(), &format!("item:{id}"), budget) } else { None };
            ui.vertical(|ui| {
                let on = st.selected.as_deref() == Some(id);
                if tile(ui, tex.as_ref(), str_of(item, "name"), on, width).clicked() {
                    *act = Some(Act::Select(id.to_owned()));
                }
                star(ui, item, act);
            });
            if i % 3 == 2 {
                ui.end_row();
            }
        }
    });
}

fn star(ui: &mut egui::Ui, item: &Value, act: &mut Option<Act>) {
    let on = is_favorite(item);
    let r = ui.add(egui::Button::new(if on { "★" } else { "☆" }).frame(false)).on_hover_text(crate::tl!("Favorites"));
    if r.clicked() {
        *act = Some(Act::Star(str_of(item, "id").to_owned(), !on));
    }
}

fn details(app: &mut CadApp, st: &mut State, ui: &mut egui::Ui, act: &mut Option<Act>) {
    let t = crate::theme::Tokens::get();
    let Some(item) = st.detail.clone() else { return };
    let item = &item;
    ui.separator();
    ui.label(RichText::new(crate::tl!("Details")).strong());
    ui.heading(str_of(item, "name"));
    preview(app, st, ui);
    let row = |ui: &mut egui::Ui, label: &str, value: &str| {
        if !value.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{label}:")).color(t.text_dim));
                ui.label(value);
            });
        }
    };
    row(ui, crate::tl!("Category"), str_of(item, "category"));
    row(ui, crate::tl!("Folder"), str_of(item, "folder"));
    row(ui, crate::tl!("Size"), &size_text(item));
    row(ui, crate::tl!("Source"), str_of(item, "source"));
    row(ui, crate::tl!("Licence"), str_of(item, "license"));
    row(ui, crate::tl!("Author"), str_of(item, "author"));
    row(ui, crate::tl!("Attribution"), str_of(item, "attribution"));
    if item.get("redistributable").and_then(Value::as_bool).is_some() {
        let yes = item.get("redistributable").and_then(Value::as_bool) == Some(true);
        row(ui, crate::tl!("Redistributable"), if yes { crate::tl!("Yes") } else { crate::tl!("No") });
    }
    row(ui, crate::tl!("Settings"), &settings_text(item));
    if str_of(item, "catalog") == "user" {
        row(ui, crate::tl!("Notes"), str_of(item, "notes"));
    }
    let id = str_of(item, "id").to_owned();
    ui.horizontal_wrapped(|ui| {
        if str_of(item, "catalog") != "user" {
            if ui.button(crate::tl!("Copy to User Catalog")).clicked() {
                *act = Some(Act::Copy(id.clone()));
            }
        } else if st.edit.is_none() {
            if ui.button(crate::tl!("Edit Item")).clicked() {
                *act = Some(Act::Edit(id.clone()));
            }
            if st.editor.is_none() && item.get("material").is_some_and(Value::is_object) && ui.button(crate::tl!("Edit Material")).clicked() {
                *act = Some(Act::EditMaterial(id.clone()));
            }
        }
    });
    if st.edit.as_ref().is_some_and(|e| e.item != id) {
        st.edit = None;
    }
    if let (Some(mut es), Some(rec)) = (st.edit.take(), app.session.library.item(&id).cloned()) {
        crate::library_edit::edit_form(ui, app, &rec, &mut es);
        if es.saved {
            refresh_detail(app, st, &id);
            search_keep(app, st);
        }
        if es.open {
            st.edit = Some(es);
        }
    }
    // Chips this item offers.
    let mut offers: Vec<(&str, String)> = Vec::new();
    for (kind, key) in [("symbolType", "symbolType"), ("placement", "placement"), ("style", "style")] {
        let v = str_of(item, key);
        if !v.is_empty() {
            offers.push((kind, v.to_owned()));
        }
    }
    let catalog = str_of(item, "catalog");
    if !catalog.is_empty() {
        offers.push(("source", catalog.split(':').next().unwrap_or(catalog).to_owned()));
    }
    offers.extend(list(item, "tags").iter().filter_map(Value::as_str).map(|tag| ("tag", tag.to_owned())));
    ui.label(RichText::new(crate::tl!("Tags")).color(t.text_dim));
    ui.horizontal_wrapped(|ui| {
        for (kind, value) in offers {
            if ui.small_button(format!("+ {kind}: {value}")).clicked() {
                *act = Some(Act::AddChip(kind.to_owned(), value));
            }
        }
    });
}

/// The panel body.
pub fn section(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = crate::theme::Tokens::get();
    let mut st = std::mem::take(&mut app.ui.library);
    // Commands run while the panel is drawn (the Edit Item form's Edit Material button runs
    // `material.editor`) see the selected item, and the editor they open is taken back below.
    app.ui.library.selected = st.selected.clone();
    if st.reply.is_none() {
        search(app, &mut st);
    }
    if !st.filters_loaded {
        refresh_filters(app, &mut st);
    }
    let mut act: Option<Act> = None;
    let mut budget = ICONS_PER_FRAME;
    let (can_back, can_forward) = st
        .reply
        .as_ref()
        .map_or((false, false), |r| (r.get("back").and_then(Value::as_bool) == Some(true), r.get("forward").and_then(Value::as_bool) == Some(true)));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        if ui.add_enabled(can_back, egui::Button::new(crate::tl!("Back"))).clicked() {
            act = Some(Act::Back);
        }
        if ui.add_enabled(can_forward, egui::Button::new(crate::tl!("Forward"))).clicked() {
            act = Some(Act::Forward);
        }
        let label = if st.list_mode { crate::tl!("Grid") } else { crate::tl!("List") };
        if ui.button(label).clicked() {
            st.list_mode = !st.list_mode;
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let edit = ui.add(egui::TextEdit::singleline(&mut st.text).hint_text(crate::tl!("Search")).desired_width(ui.available_width() - 8.0));
        let applied = st.reply.as_ref().and_then(|r| r.get("query")).map(|q| str_of(q, "text").to_owned()).unwrap_or_default();
        if edit.lost_focus() && st.text != applied {
            act = Some(Act::Search);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.add_space(8.0);
        for (i, (kind, value)) in st.chips.iter().enumerate() {
            if ui.small_button(format!("{kind}: {value} ×")).clicked() {
                act = Some(Act::RemoveChip(i));
            }
        }
        ui.menu_button("+", |ui| {
            egui::ComboBox::from_id_salt("library-chip-kind").selected_text(CHIP_KINDS[chip_kind_index(st.chip_kind)]).show_ui(ui, |ui| {
                for (i, k) in CHIP_KINDS.iter().enumerate() {
                    ui.selectable_value(&mut st.chip_kind, i, *k);
                }
            });
            ui.text_edit_singleline(&mut st.chip_value);
            if ui.button(crate::tl!("Add")).clicked() && !st.chip_value.trim().is_empty() {
                let kind = CHIP_KINDS[chip_kind_index(st.chip_kind)].to_owned();
                act = Some(Act::AddChip(kind, st.chip_value.trim().to_owned()));
                st.chip_value.clear();
                ui.close();
            }
        });
    });
    if !st.note.is_empty() {
        ui.label(RichText::new(st.note.as_str()).color(t.text_dim));
    }
    ui.add_space(4.0);
    categories(app, &mut st, ui, &mut act, &mut budget);
    folders(ui, &st, &mut act);
    ui.add_space(4.0);
    let mut filters_label = None;
    ui.horizontal_wrapped(|ui| {
        ui.add_space(8.0);
        filters_label = Some(ui.label(RichText::new(crate::tl!("Filters")).strong()).id);
        for name in st.filters.clone() {
            if ui.small_button(&name).clicked() {
                act = Some(Act::ApplyFilter(name.clone()));
            }
            if ui.small_button(format!("× {name}")).on_hover_text(crate::tl!("Delete")).clicked() {
                act = Some(Act::DeleteFilter(name));
            }
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let name = ui.add(egui::TextEdit::singleline(&mut st.filter_name).desired_width(120.0).id_salt("library-filter-name"));
        if let Some(label) = filters_label {
            name.labelled_by(label);
        }
        if ui.add_enabled(!st.filter_name.trim().is_empty(), egui::Button::new(crate::tl!("Save"))).clicked() {
            act = Some(Act::SaveFilter);
        }
    });
    ui.separator();
    new_material_button(&st, ui, &mut act);
    results(app, &mut st, ui, &mut act, &mut budget);
    if let Some(mut ed) = st.editor.take() {
        crate::material_editor::show(ui, app, &mut ed);
        if let Some(id) = ed.saved.take() {
            // The new or changed item, selected in the User catalog and not armed.
            st.chips.retain(|(k, _)| k != "category" && k != "folder");
            st.chips.push(("category".into(), cadcraft_arch::library::Category::User.name().to_owned()));
            search(app, &mut st);
            refresh_detail(app, &mut st, &id);
        }
        if ed.open {
            st.editor = Some(ed);
        }
    }
    details(app, &mut st, ui, &mut act);
    if budget < ICONS_PER_FRAME || st.reply.as_ref().is_some_and(|r| !list(r, "items").is_empty() && budget == 0) {
        ui.ctx().request_repaint();
    }

    match act {
        Some(Act::Search) => search(app, &mut st),
        Some(Act::AddChip(kind, value)) => {
            if !st.chips.iter().any(|c| c.0 == kind && c.1 == value) {
                st.chips.push((kind, value));
            }
            search(app, &mut st);
        }
        Some(Act::RemoveChip(i)) => {
            if i < st.chips.len() {
                st.chips.remove(i);
            }
            search(app, &mut st);
        }
        Some(Act::Category(name)) => {
            st.chips.retain(|(k, _)| k != "category" && k != "folder");
            st.chips.push(("category".into(), name));
            search(app, &mut st);
        }
        Some(Act::Folder(name)) => {
            st.chips.retain(|(k, _)| k != "folder");
            st.chips.push(("folder".into(), name));
            search(app, &mut st);
        }
        Some(Act::Back) => step(app, &mut st, "back"),
        Some(Act::Forward) => step(app, &mut st, "forward"),
        Some(Act::Select(id)) => match st.editor.as_mut().filter(|e| e.picking) {
            // From Library: the click gives the editor its texture and arms nothing.
            Some(ed) => ed.take_texture(app, &id),
            None => select(app, &mut st, &id),
        },
        Some(Act::NewMaterial) => st.editor = Some(crate::material_editor::MaterialEditor::new_material()),
        Some(Act::EditMaterial(id)) => match editor_for(app, Some(&id)) {
            Ok(ed) => st.editor = Some(ed),
            Err(e) => st.note = e,
        },
        Some(Act::Star(id, on)) => match app.run("library.tag", json!({"item": id, "tag": FAVORITES, "on": on})) {
            Ok(_) => {
                search_keep(app, &mut st);
                if st.selected.as_deref() == Some(id.as_str()) {
                    refresh_detail(app, &mut st, &id);
                }
            }
            Err(e) => st.note = e,
        },
        Some(Act::SaveFilter) => {
            let name = st.filter_name.trim().to_owned();
            match app.run("library.filter", json!({"name": name})) {
                Ok(_) => {
                    st.filter_name.clear();
                    refresh_filters(app, &mut st);
                }
                Err(e) => st.note = e,
            }
        }
        Some(Act::ApplyFilter(name)) => match app.run("library.filter.apply", json!({"name": name})) {
            Ok(r) => adopt(&mut st, r),
            Err(e) => st.note = e,
        },
        Some(Act::Copy(id)) => match app.run("library.copy", json!({"item": id})) {
            Ok(r) => {
                let copy = str_of(&r, "item").to_owned();
                st.chips.retain(|(k, _)| k != "category" && k != "folder");
                st.chips.push(("category".into(), cadcraft_arch::library::Category::User.name().to_owned()));
                search(app, &mut st);
                refresh_detail(app, &mut st, &copy);
            }
            Err(e) => st.note = e,
        },
        Some(Act::Edit(id)) => match app.session.library.item(&id) {
            Some(rec) => st.edit = Some(crate::library_edit::EditState::new(rec)),
            None => st.note = crate::tl!("No such item").to_owned(),
        },
        Some(Act::DeleteFilter(name)) => match app.run("library.filter.delete", json!({"name": name})) {
            Ok(_) => refresh_filters(app, &mut st),
            Err(e) => st.note = e,
        },
        None => {}
    }
    if let Some(ed) = app.ui.library.editor.take() {
        st.editor = Some(ed);
    }
    app.ui.library = st;
}

/// Re-run the shown query without it counting as a new search when it is unchanged (the
/// engine's history ignores a repeat of the current entry).
fn search_keep(app: &mut CadApp, st: &mut State) {
    search(app, st);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use cadcraft_engine::Session;
    use egui_kittest::{Harness, kittest::Queryable};

    /// An app whose library has a real (temporary) user folder, so Copy to User Catalog works.
    pub(crate) fn user_app() -> CadApp {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let mut app = app();
        let dir =
            std::env::temp_dir().join(format!("cadcraft-libcopy-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        app.session.library = cadcraft_engine::library::Library::with_user_dir(Some(dir));
        app
    }

    /// Add a test item with one settings object, copy it to the user catalog and return the
    /// copy's record. (`device:duplex` and its kin are not stock items yet.)
    pub(crate) fn copied(app: &mut CadApp, id: &str, symbol_type: &str, key: &str, settings: Value) -> cadcraft_arch::library::ItemRecord {
        let mut v = json!({"id": id, "name": id, "category": "Lighting and electrical", "folder": "Fixtures", "kind": "symbol",
            "symbolType": symbol_type, "licence": "CC0-1.0", "source": "test", "author": "CADCraft", "size": [0.1, 0.05, 0.12]});
        v[key] = settings;
        let rec: cadcraft_arch::library::ItemRecord = serde_json::from_value(v).expect("a record");
        app.session.library.add_user_item(rec);
        let copy = app.run("library.copy", json!({"item": id})).expect("the copy");
        app.session.library.item(str_of(&copy, "item")).cloned().expect("the copy is in the library")
    }

    fn app() -> CadApp {
        // The apps install the library's readers; so does the test.
        cadcraft_engine::library::set_library_io(cadcraft_engine::library::LibraryIo {
            read_glb: cadcraft_io::gltf_read::read_glb,
            read_image: cadcraft_io::image_read::read_image,
            encode_png: |img| cadcraft_io::png::encode_rgba8(img.width, img.height, &img.rgba).unwrap_or_default(),
            sample: cadcraft_io::library::sample_files,
        });
        let mut session = Session::new();
        // Everything in memory: the test never touches a real user dir.
        session.library = cadcraft_engine::library::Library::with_user_dir(None);
        CadApp::new(session, crate::Services::default())
    }

    fn harness() -> Harness<'static, CadApp> {
        let mut h = Harness::builder().with_size(egui::vec2(420.0, 1400.0)).build_ui_state(
            |ui, app: &mut CadApp| {
                egui::ScrollArea::vertical().show(ui, |ui| section(app, ui));
            },
            app(),
        );
        h.run_steps(3);
        h
    }

    fn total(h: &Harness<'_, CadApp>) -> u64 {
        h.state().ui.library.reply.as_ref().and_then(|r| r.get("total")).and_then(Value::as_u64).unwrap_or(u64::MAX)
    }

    fn search_for(h: &mut Harness<'_, CadApp>, text: &str) {
        // The search box is the first text input.
        if let Some(edit) = h.get_all_by_role(egui::accesskit::Role::TextInput).next() {
            edit.click();
        }
        h.run_steps(2);
        if let Some(edit) = h.get_all_by_role(egui::accesskit::Role::TextInput).next() {
            edit.type_text(text);
        }
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
    }

    #[test]
    fn library_panel_shows_nine_categories() {
        let h = harness();
        for c in cadcraft_arch::library::Category::ALL {
            assert!(h.query_by_label(c.name()).is_some(), "no tile for {}", c.name());
        }
        assert!(total(&h) > 0);
    }

    #[test]
    fn library_panel_search_and_chips() {
        let mut h = harness();
        let all = total(&h);
        search_for(&mut h, "chair");
        let chairs = total(&h);
        assert!(chairs > 0 && chairs < all, "chair: {chairs} of {all}");
        // The chip comes from an item's details: select a chair, add its symbol type.
        let first = list(h.state().ui.library.reply.as_ref().unwrap_or(&Value::Null), "items").first().cloned().unwrap_or_default();
        let id = str_of(&first, "id").to_owned();
        h.get_by_label(str_of(&first, "name")).click();
        h.run_steps(3);
        assert_eq!(h.state().ui.library.selected.as_deref(), Some(id.as_str()));
        let symbol = str_of(&first, "symbolType").to_owned();
        h.get_by_label(&format!("+ symbolType: {symbol}")).click();
        h.run_steps(3);
        let with_chip = total(&h);
        assert!(with_chip > 0 && with_chip <= chairs);
        assert!(list(h.state().ui.library.reply.as_ref().unwrap_or(&Value::Null), "items").iter().all(|i| str_of(i, "symbolType") == symbol));
        h.get_by_label(&format!("symbolType: {symbol} ×")).click();
        h.run_steps(3);
        assert!(h.state().ui.library.chips.is_empty());
        assert_eq!(total(&h), chairs, "removing the chip widens the results again");
        // Nothing matches: a valid answer.
        search_for(&mut h, "zzzzqq");
        assert_eq!(total(&h), 0);
        assert!(h.query_by_label("No items match").is_some());
    }

    #[test]
    fn library_panel_back_and_forward() {
        let mut h = harness();
        search_for(&mut h, "chair");
        let chairs = total(&h);
        h.get_by_label("Plants").click();
        h.run_steps(3);
        assert_eq!(h.state().ui.library.chips, vec![("category".to_owned(), "Plants".to_owned())]);
        let plants = total(&h);
        h.get_by_label("Back").click();
        h.run_steps(3);
        assert_eq!(total(&h), chairs);
        assert!(h.state().ui.library.chips.is_empty());
        assert_eq!(h.state().ui.library.text, "chair");
        h.get_by_label("Forward").click();
        h.run_steps(3);
        assert_eq!(total(&h), plants);
    }

    #[test]
    fn library_panel_details() {
        let mut h = harness();
        h.get_by_label("Doors and windows").click();
        h.run_steps(3);
        assert_eq!(h.state().ui.library.chips.len(), 1, "the category chip is set: {}", h.state().ui.library.note);
        let first = list(h.state().ui.library.reply.as_ref().unwrap_or(&Value::Null), "items").first().cloned().unwrap_or_default();
        h.get_by_label(str_of(&first, "name")).click();
        h.run_steps(3);
        assert!(h.query_by_label("Details").is_some());
        assert!(h.query_by_label("CC0-1.0").is_some(), "the licence is shown");
        assert!(h.query_by_label("built in").is_some(), "the source is shown: {:?}", h.state().ui.library.detail);
        assert!(h.query_by_label("CADCraft").is_some(), "the author is shown");
        // The Favorites star toggles through library.tag.
        let id = str_of(&first, "id").to_owned();
        let _ = h.state_mut().run("library.tag", json!({"item": id, "tag": FAVORITES, "on": true}));
        h.run_steps(2);
    }

    /// Search for chairs, click the first one and return its id.
    fn click_first_chair(h: &mut Harness<'_, CadApp>) -> String {
        search_for(h, "chair");
        let first = list(h.state().ui.library.reply.as_ref().unwrap_or(&Value::Null), "items").first().cloned().unwrap_or_default();
        h.get_by_label(str_of(&first, "name")).click();
        h.run_steps(3);
        str_of(&first, "id").to_owned()
    }

    #[test]
    fn clicking_an_item_arms_placement() {
        let mut h = harness();
        assert!(!h.state().session.prompting());
        let id = click_first_chair(&mut h);
        let app = h.state();
        assert!(app.session.prompting(), "library.place waits for its point: {}", app.ui.library.note);
        assert_eq!(app.session.running.as_ref().map(|r| r.id.to_string()), Some("library.place".to_owned()));
        assert_eq!(app.pane3d.armed.as_deref(), Some(id.as_str()));
        // The details show the preview.
        assert!(app.ui.library.textures.contains_key("preview"), "no preview texture");
    }

    #[test]
    fn clicking_a_wall_type_brings_it_in_and_draws_with_it() {
        let mut app = user_app();
        let layers =
            json!([{"material": "brick", "thickness": 0.1, "function": "finish"}, {"material": "wood", "thickness": 0.14, "function": "structure"}]);
        app.run("walltype", json!({"name": "House wall", "layers": layers})).unwrap();
        let id = app.run("library.add", json!({"kind": "wallType", "objects": ["House wall"], "name": "My wall"})).unwrap()["item"].clone();
        app.run("new", json!({})).unwrap();
        let mut st = State::default();
        for _ in 0..2 {
            select(&mut app, &mut st, id.as_str().unwrap());
            assert_eq!(app.session.running.as_ref().map(|r| r.id.to_string()), Some("wall".to_owned()), "{}", st.note);
            assert!(app.session.doc().unwrap().arch.wall_type("My wall").is_some());
        }
        for at in [[0.0, 0.0], [4.0, 0.0]] {
            app.session.input(cadcraft_engine::Input::Point(cadcraft_geom::Vec2::new(at[0], at[1]))).unwrap();
        }
        app.session.input(cadcraft_engine::Input::Enter).unwrap();
        let walls = &app.session.doc().unwrap().arch.walls;
        assert_eq!(walls.iter().map(|w| w.wall_type.as_str()).collect::<Vec<_>>(), ["My wall"]);
    }

    #[test]
    fn a_canvas_click_places_the_armed_item() {
        use cadcraft_engine::Input;
        use cadcraft_geom::Vec2;
        let mut h = harness();
        let id = click_first_chair(&mut h);
        let before = h.state().session.doc().map(|d| d.arch.furnishings.len()).unwrap_or(0);
        // What a click in the plan canvas sends.
        let app = h.state_mut();
        app.session.input(Input::Point(Vec2::new(2.0, 3.0))).expect("the point places the item");
        let doc = app.session.doc().expect("a drawing");
        assert_eq!(doc.arch.furnishings.len(), before + 1, "{id} placed");
        let f = doc.arch.furnishings.last().expect("the furnishing");
        assert!((f.at[0] - 2.0).abs() < 1e-9 && (f.at[1] - 3.0).abs() < 1e-9, "placed at the clicked point: {:?}", f.at);
        assert!(!app.session.prompting(), "the prompt ended");
        // Armed again, a click in the 3D pane places it at the struck point.
        let mut h = harness();
        let _ = click_first_chair(&mut h);
        let app = h.state_mut();
        app.pane3d.click = Some(crate::pane3d::Click {
            object: cadcraft_doc::ArchId(0),
            part: "floor".into(),
            owner: cadcraft_arch3d::incremental::ObjectKind::Room,
            material: "floor".into(),
            normal: [0.0, 0.0, 1.0],
            point: cadcraft_geom::Vec3::new(4.0, 5.0, 0.0),
            level: f64::NAN,
        });
        crate::pane3d::apply_pick(&mut app.pane3d, &mut app.session);
        let doc = app.session.doc().expect("a drawing");
        let f = doc.arch.furnishings.last().expect("the furnishing from the 3D click");
        assert!((f.at[0] - 4.0).abs() < 1e-9 && (f.at[1] - 5.0).abs() < 1e-9, "placed at the struck point: {:?}", f.at);
        assert!(app.pane3d.armed.is_none() && !app.session.prompting());
    }

    /// The panel over Home Design with an 8 m square house and its room.
    fn house_harness() -> Harness<'static, CadApp> {
        let mut h = harness();
        let app = h.state_mut();
        app.run("workspace", json!({"name": "Home Design"})).expect("Home Design");
        let walls = json!({"points": [[8, 5], [16, 5], [16, 13], [8, 13]], "closed": true, "thickness": 0.2, "exterior": true});
        app.session.execute("wall", &walls).expect("the walls");
        app.session.execute("roomdetect", &json!({})).expect("the room");
        h.run_steps(3);
        h
    }

    fn click_label(h: &mut Harness<'_, CadApp>, label: &str) {
        h.get_by_label(label).click();
        h.run_steps(3);
    }

    fn running(h: &Harness<'_, CadApp>) -> Option<String> {
        h.state().session.running.as_ref().map(|r| r.id.to_string())
    }

    fn prompt(h: &Harness<'_, CadApp>) -> String {
        h.state().session.current_prompt().map(|p| p.message).unwrap_or_default()
    }

    #[test]
    fn a_library_material_click_gives_the_running_painter_its_material() {
        let mut h = house_harness();
        h.state_mut().start("paint.material");
        click_label(&mut h, "Materials");
        click_label(&mut h, "Oak");
        assert_eq!(running(&h).as_deref(), Some("paint.material"), "{}", h.state().ui.library.note);
        assert!(prompt(&h).contains("material-oak"), "{}", prompt(&h));
        assert_eq!(h.state().pane3d.tool, crate::pane3d::PaintTool::Off);
        assert_eq!(h.state().pane3d.paint_item.as_deref(), Some("material-oak"));
    }

    #[test]
    fn a_library_material_click_starts_the_painter_when_idle() {
        let mut h = house_harness();
        click_label(&mut h, "Materials");
        assert!(running(&h).is_none());
        click_label(&mut h, "Oak");
        assert_eq!(running(&h).as_deref(), Some("paint.material"), "{}", h.state().ui.library.note);
        assert!(prompt(&h).contains("material-oak"), "{}", prompt(&h));
        assert_eq!(h.state().pane3d.tool, crate::pane3d::PaintTool::Off);
    }

    #[test]
    fn browsing_the_library_keeps_the_painter_running() {
        let mut h = house_harness();
        h.state_mut().start("paint.material");
        for label in ["Materials", "Back", "Forward", "List", "Grid", "Plants"] {
            click_label(&mut h, label);
            assert_eq!(running(&h).as_deref(), Some("paint.material"), "after {label}");
        }
        click_label(&mut h, "category: Plants ×");
        assert_eq!(running(&h).as_deref(), Some("paint.material"), "after removing a chip");
        search_for(&mut h, "chair");
        assert_eq!(running(&h).as_deref(), Some("paint.material"), "after a search");
    }

    #[test]
    fn a_second_material_click_changes_the_painters_material() {
        let mut h = house_harness();
        click_label(&mut h, "Materials");
        click_label(&mut h, "Oak");
        click_label(&mut h, "Marble");
        assert_eq!(running(&h).as_deref(), Some("paint.material"), "{}", h.state().ui.library.note);
        assert!(prompt(&h).contains("material-marble"), "{}", prompt(&h));
    }

    fn user_harness() -> Harness<'static, CadApp> {
        let mut h = Harness::builder().with_size(egui::vec2(420.0, 2400.0)).build_ui_state(
            |ui, app: &mut CadApp| {
                egui::ScrollArea::vertical().show(ui, |ui| section(app, ui));
            },
            user_app(),
        );
        h.run_steps(3);
        // No results, so the details are on screen.
        search_for(&mut h, "zzzzqq");
        h
    }

    /// Select `id` in the panel's details without arming it.
    fn show_details(h: &mut Harness<'_, CadApp>, id: &str) {
        let app = h.state_mut();
        let mut st = std::mem::take(&mut app.ui.library);
        assert!(refresh_detail(app, &mut st, id), "{}", st.note);
        app.ui.library = st;
        h.run_steps(3);
    }

    #[test]
    fn copy_button_makes_a_user_copy_and_selects_it() {
        let mut h = user_harness();
        show_details(&mut h, "sofa-futon");
        assert!(h.query_by_label("Edit Item").is_none(), "a stock item is not edited");
        click_label(&mut h, "Copy to User Catalog");
        let st = &h.state().ui.library;
        let sel = st.selected.clone().unwrap_or_default();
        assert!(sel.starts_with("user:"), "the copy is selected: {sel:?} {}", st.note);
        assert!(h.state().session.library.item(&sel).is_some());
        assert!(st.chips.contains(&("category".to_owned(), cadcraft_arch::library::Category::User.name().to_owned())), "{:?}", st.chips);
        assert!(h.query_by_label("Copy to User Catalog").is_none(), "a user item is not copied again");
        assert!(h.query_by_label("Edit Item").is_some());
    }

    #[test]
    fn switching_the_selection_closes_an_edit_form_of_another_item() {
        let mut h = user_harness();
        let copy = copied(h.state_mut(), "device:duplex", "device", "device", json!({"style": "toggle", "gangs": 1}));
        show_details(&mut h, &copy.id);
        click_label(&mut h, "Edit Item");
        assert!(h.state().ui.library.edit.is_some(), "the form opened on the user copy");
        // Selecting another item shows its details; the other item's form goes with it.
        show_details(&mut h, "sofa-futon");
        assert!(h.state().ui.library.edit.is_none(), "the form of another item is closed");
        assert_eq!(h.state().ui.library.selected.as_deref(), Some("sofa-futon"));
        // Reopening on the user copy shows its form again.
        show_details(&mut h, &copy.id);
        click_label(&mut h, "Edit Item");
        assert!(h.state().ui.library.edit.is_some(), "the form opens again");
    }

    #[test]
    fn edit_form_saves_device_style_and_gangs_with_one_command() {
        let mut h = user_harness();
        let copy = copied(h.state_mut(), "device:duplex", "device", "device", json!({"style": "toggle", "gangs": 1}));
        show_details(&mut h, &copy.id);
        click_label(&mut h, "Edit Item");
        click_label(&mut h, "Decorator");
        click_label(&mut h, "2");
        // The panel's Save Filter button is also "Save"; the form's is the last one.
        h.get_all_by_label("Save").last().expect("the form's Save").click();
        h.run_steps(3);
        assert!(h.state().ui.library.edit.is_none(), "Save closes the form: {:?}", h.state().ui.library.edit);
        let after = h.state().session.library.item(&copy.id).cloned().expect("the item");
        let dev = after.device.expect("device settings");
        assert_eq!((dev.style.as_str(), dev.gangs), ("decorator", 2));
        assert!(h.query_by_label("Decorator").is_none(), "the form is closed");
    }

    #[test]
    fn property_panel_library_button_narrows() {
        let mut app = app();
        app.session.execute("cabinet", &json!({"kind": "base", "at": [1.0, 1.0]})).expect("a cabinet");
        let id = app.session.doc().expect("doc").arch.cabinets.last().expect("cabinet").id;
        app.session.set_selection(vec![cadcraft_doc::arch::cabinet_handle(id)]);
        let mut h = Harness::builder()
            .with_size(egui::vec2(420.0, 900.0))
            .build_ui_state(|ui, app: &mut CadApp| crate::palettes::properties_section(app, ui), app);
        h.run_steps(3);
        h.get_all_by_label("Library…").next().expect("the Library… button").click();
        h.run_steps(3);
        let st = &h.state().ui.library;
        assert!(st.chips.contains(&("folder".to_owned(), "Front styles".to_owned())), "narrowed to the front styles: {:?} {}", st.chips, st.note);
        h.get_by_label("Pull Library…").click();
        h.run_steps(3);
        assert!(h.state().ui.library.chips.contains(&("symbolType".to_owned(), "pull".to_owned())));
    }

    /// The details' size line and settings line read what the `library.item` reply carries, which
    /// can be of the wrong length, the wrong type or absent altogether: nothing panics and nothing
    /// is invented.
    #[test]
    fn size_text_and_settings_text_survive_hostile_values() {
        assert_eq!(size_text(&Value::Null), "");
        assert_eq!(size_text(&json!({"size": [1.0, 2.0]})), "", "two numbers is not a size");
        assert_eq!(size_text(&json!({"size": [1.0, 2.0, 3.0, 4.0]})), "", "four numbers is not a size");
        assert_eq!(size_text(&json!({"size": ["a", "b", "c"]})), "");
        assert_eq!(size_text(&json!({"size": 3})), "");
        assert_eq!(size_text(&json!({"size": [0.2, 0.8, 2.4]})), "0.20 × 0.80 × 2.40 m");

        assert_eq!(settings_text(&Value::Null), "");
        assert_eq!(settings_text(&json!({})), "");
        assert_eq!(settings_text(&json!({"device": "toggle"})), "", "a device that is not an object");
        // A device whose ports mix strings, numbers and nulls: the strings are listed, the rest dropped.
        let dev = settings_text(&json!({"device": {"style": "toggle", "gangs": 2, "ports": ["A", 5, null]}}));
        assert!(dev.starts_with("toggle · 2"), "{dev}");
        assert!(dev.ends_with(" · A"), "{dev}");
        let light = settings_text(&json!({"light": {"lumens": 1e308, "kelvin": 2700.0, "cone": 38.0, "ies": "IES-1"}}));
        assert!(light.contains("2700 K") && light.contains("38 °") && light.ends_with("IES-1"), "{light}");
        // Settings of the wrong type are left out rather than shown as something else.
        assert_eq!(settings_text(&json!({"material": {"roughness": "high"}})), "");
        assert_eq!(settings_text(&json!({"hardware": {"size": []}})), "");
    }

    /// The panel takes the query a reply carries as its own text and chips, and a reply clears the
    /// last error. A reply with no query leaves what the panel had; chips and text of the wrong
    /// type are read as empty strings, not refused and not panicked on.
    #[test]
    fn adopt_takes_a_replys_query_and_clears_the_note() {
        let mut st = State::default();
        st.note = "stale".into();
        adopt(&mut st, json!({"query": {"text": "chair", "chips": [{"kind": "category", "value": "Plants"}]}}));
        assert_eq!(st.text, "chair");
        assert_eq!(st.chips, vec![("category".to_owned(), "Plants".to_owned())]);
        assert!(st.note.is_empty(), "a reply clears the last error");
        assert!(st.reply.is_some());

        // No query in the reply: the panel's own text and chips stay.
        adopt(&mut st, json!({"total": 0}));
        assert_eq!(st.text, "chair");
        assert_eq!(st.chips.len(), 1);

        // Hostile: a number for the text, a chip that is not an object at all.
        adopt(&mut st, json!({"query": {"text": 7, "chips": [42]}}));
        assert_eq!(st.text, "");
        assert_eq!(st.chips, vec![(String::new(), String::new())]);
    }

    /// A record whose tags, size and settings hold values of the wrong type or none at all: the
    /// details' lines come out empty (or without invented numbers) rather than panicking.
    #[test]
    fn hostile_details_fields_give_no_invented_line() {
        let item = json!({
            "tags": [1, null, {"a": 1}],
            "size": {"0": 1},
            "material": {"roughness": null},
            "light": {"lumens": null, "kelvin": null, "cone": null},
            "hardware": {"finish": 7, "size": [null]}
        });
        assert!(!is_favorite(&item), "a tag that is not a string is never the Favorites tag");
        assert_eq!(size_text(&item), "", "a size that is not three numbers is no size");
        let settings = settings_text(&item);
        assert!(!settings.contains("NaN") && !settings.contains("null") && !settings.contains("inf"), "{settings}");
    }

    /// The material editor opens only on a user material: an unknown id and a stock item are both
    /// refused with a message, and `None` asks for a new material.
    #[test]
    fn editing_an_unknown_item_is_refused_with_an_error() {
        let app = app();
        assert!(editor_for(&app, None).is_ok(), "None asks for a new material");
        let missing = editor_for(&app, Some("no-such-item")).expect_err("a missing item is refused");
        assert!(!missing.is_empty(), "the refusal says why");
        let finish = app.session.library.items().iter().find(|i| i.id.starts_with("finish:")).expect("a built-in finish").id.clone();
        assert!(editor_for(&app, Some(&finish)).is_err(), "a read-only item is not edited");
    }

    /// A fresh panel state carries no query, no selection, no error and no open form, so the first
    /// frame of the Library panel draws its controls and nothing else.
    #[test]
    fn a_fresh_panel_state_has_no_query_and_no_selection() {
        let st = State::default();
        assert!(st.reply.is_none() && st.selected.is_none() && st.detail.is_none());
        assert!(st.text.is_empty() && st.chips.is_empty() && st.filters.is_empty() && st.note.is_empty());
        assert!(!st.list_mode && !st.filters_loaded && st.edit.is_none() && st.editor.is_none());
        assert!(st.yaw == 0.0 && st.pitch == 0.0 && st.zoom == 0.0, "the preview resets itself on first use");
        assert!(chip_kind_index(st.chip_kind) < CHIP_KINDS.len());
    }

    /// The chip menu's kind index is kept inside the table: a state holding one out of range shows
    /// the last kind instead of indexing past the end.
    #[test]
    fn the_chip_menu_index_stays_inside_the_table() {
        let names = ["category", "folder", "symbolType", "placement", "source", "style", "tag"];
        assert_eq!(chip_kind_index(0), 0);
        assert_eq!(chip_kind_index(CHIP_KINDS.len() - 1), CHIP_KINDS.len() - 1);
        assert_eq!(chip_kind_index(CHIP_KINDS.len()), CHIP_KINDS.len() - 1);
        assert_eq!(chip_kind_index(usize::MAX), CHIP_KINDS.len() - 1);
        for i in 0..CHIP_KINDS.len() {
            assert_eq!(CHIP_KINDS[chip_kind_index(i)], names[i]);
        }
    }
}
