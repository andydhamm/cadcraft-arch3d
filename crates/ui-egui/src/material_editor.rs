//! The material editor of the Library panel: the fields of a user material (name, class, colour,
//! texture, size, roughness, metalness, transparency and a tile pattern) beside a live preview.
//! It sits under the results (no modal window). Save runs ONE `material.new` for a new material or
//! ONE `library.edit` for a user material; a refusal shows its sentence and keeps the editor open.

use std::hash::{Hash, Hasher};

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_arch3d::icon::{IconView, render_material};
use cadcraft_arch3d::texture_pattern::pattern_image;
use cadcraft_doc::arch::{ImageRgba, MaterialSpec, TileLayout, TilePattern, TileShape};
use egui::RichText;
use serde_json::{Value, json};

use crate::CadApp as App;

/// Side of the live preview picture, in pixels.
const PREVIEW_PX: u32 = 128;
/// The largest texture file the preview reads (bytes).
const MAX_PREVIEW_FILE: u64 = 16 * 1024 * 1024;

/// Where the material's texture comes from.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum TextureSource {
    /// No texture: the colour alone.
    #[default]
    None,
    /// A material item of the Library, by id.
    Library(String),
    /// An image file chosen with the file dialog.
    File(String),
    /// The texture a saved material already has (it cannot change).
    Kept(String),
}

/// The preview texture and the hash of the picture it shows (a texture handle has no `Debug`).
#[derive(Clone, Default)]
struct Preview(Option<(String, egui::TextureHandle)>);

impl std::fmt::Debug for Preview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Preview({})", self.0.is_some())
    }
}

/// The editor's fields and state, kept in the Library panel's state.
#[derive(Clone, Debug)]
pub struct MaterialEditor {
    /// The user material being edited; `None` for a new one.
    pub item: Option<String>,
    /// The editor is shown; Save and Cancel clear it.
    pub open: bool,
    /// The id of the item the last Save made or changed (the panel selects it).
    pub saved: Option<String>,
    /// The next material clicked in the results becomes the texture.
    pub picking: bool,
    /// The refusal of the last Save, or another sentence for the user.
    pub note: String,
    name: String,
    original_name: String,
    class: String,
    colour: [u8; 3],
    hex: String,
    texture: TextureSource,
    width: f64,
    height: f64,
    roughness: f64,
    metalness: f64,
    transparency: f64,
    use_pattern: bool,
    shape: TileShape,
    layout: TileLayout,
    tile_w: f64,
    tile_h: f64,
    colours: Vec<[u8; 3]>,
    grout_width: f64,
    grout_colour: [u8; 3],
    preview: Preview,
    preview_key: String,
    /// A hash of the picture the preview shows now; it changes when a field changes the picture.
    pub preview_hash: u64,
}

fn hex_of(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let rest = s.trim().strip_prefix('#').filter(|r| r.len() == 6 && r.is_ascii())?;
    let byte = |i: usize| rest.get(i * 2..i * 2 + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
    Some([byte(0)?, byte(1)?, byte(2)?])
}

/// sRGB bytes to linear RGB, as the library's icons take a colour.
fn linear_of(rgb: [u8; 3]) -> [f32; 3] {
    rgb.map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    })
}

impl Default for MaterialEditor {
    fn default() -> Self {
        let spec = MaterialSpec::default();
        MaterialEditor {
            item: None,
            open: true,
            saved: None,
            picking: false,
            note: String::new(),
            name: String::new(),
            original_name: String::new(),
            class: spec.class,
            colour: spec.colour,
            hex: hex_of(spec.colour),
            texture: TextureSource::None,
            width: spec.size[0],
            height: spec.size[1],
            roughness: spec.roughness,
            metalness: spec.metalness,
            transparency: spec.transparency,
            use_pattern: false,
            shape: TileShape::Square,
            layout: TileLayout::Grid,
            tile_w: 0.3,
            tile_h: 0.3,
            colours: vec![[176, 112, 88]],
            grout_width: 0.005,
            grout_colour: [214, 214, 210],
            preview: Preview::default(),
            preview_key: String::new(),
            preview_hash: 0,
        }
    }
}

impl MaterialEditor {
    /// An editor for a new material.
    pub fn new_material() -> Self {
        Self::default()
    }

    /// An editor open on a user material, filled with its values.
    pub fn from_item(item: &ItemRecord) -> Self {
        let spec = item.material.clone().unwrap_or_default();
        let mut ed = MaterialEditor {
            item: Some(item.id.clone()),
            name: item.name.clone(),
            original_name: item.name.clone(),
            class: spec.class.clone(),
            colour: spec.colour,
            hex: hex_of(spec.colour),
            texture: spec.texture.clone().map_or(TextureSource::None, TextureSource::Kept),
            width: spec.size[0],
            height: spec.size[1],
            roughness: spec.roughness,
            metalness: spec.metalness,
            transparency: spec.transparency,
            ..MaterialEditor::default()
        };
        if let Some(p) = &spec.pattern {
            ed.use_pattern = true;
            ed.shape = p.shape;
            ed.layout = p.layout;
            ed.tile_w = p.tile[0];
            ed.tile_h = p.tile[1];
            ed.colours = p.colours.clone();
            ed.grout_width = p.grout_width;
            ed.grout_colour = p.grout_colour;
        }
        ed
    }

    /// Take material item `id` as the texture (what the next click in the results does while
    /// `picking`). A refusal is kept in the note.
    pub fn take_texture(&mut self, app: &mut App, id: &str) {
        self.picking = false;
        match app.session.library.item(id) {
            Some(rec) if rec.kind == ItemKind::Material || rec.material.is_some() => {
                self.texture = TextureSource::Library(id.to_owned());
                self.note.clear();
            }
            Some(_) => self.note = crate::tl!("Only a material can be a texture").to_owned(),
            None => self.note = crate::tl!("No such item").to_owned(),
        }
    }

    fn pattern(&self) -> TilePattern {
        TilePattern {
            shape: self.shape,
            layout: self.layout,
            tile: [self.tile_w, self.tile_h],
            colours: self.colours.clone(),
            grout_width: self.grout_width,
            grout_colour: self.grout_colour,
        }
    }

    /// The spec the fields describe (not yet checked).
    fn spec(&self) -> MaterialSpec {
        let pattern = self.use_pattern.then(|| self.pattern());
        let size = pattern.as_ref().map_or([self.width, self.height], TilePattern::repeat);
        MaterialSpec {
            name: self.name.trim().to_owned(),
            class: self.class.clone(),
            colour: self.colour,
            texture: match &self.texture {
                TextureSource::Library(s) | TextureSource::File(s) | TextureSource::Kept(s) => Some(s.clone()),
                TextureSource::None => None,
            },
            size,
            roughness: self.roughness,
            metalness: self.metalness,
            transparency: self.transparency,
            pattern,
        }
    }

    /// The command and parameters Save runs.
    fn request(&self) -> Result<(&'static str, Value), String> {
        if parse_hex(&self.hex).is_none() {
            return Err(crate::tl!("The colour must be #rrggbb").to_owned());
        }
        let spec = self.spec();
        match &self.item {
            None => {
                let mut p = json!({"name": spec.name, "class": spec.class, "colour": hex_of(spec.colour),
                    "roughness": spec.roughness, "metalness": spec.metalness, "transparency": spec.transparency});
                if let Some(pat) = &spec.pattern {
                    p["pattern"] = json!({"shape": pat.shape.key(), "layout": pat.layout.key(), "tile": pat.tile,
                        "colours": pat.colours.iter().map(|c| hex_of(*c)).collect::<Vec<_>>(),
                        "grout": {"width": pat.grout_width, "colour": hex_of(pat.grout_colour)}});
                } else {
                    p["size"] = json!(spec.size);
                    match &self.texture {
                        TextureSource::Library(t) | TextureSource::File(t) => p["texture"] = json!(t),
                        TextureSource::None | TextureSource::Kept(_) => {}
                    }
                }
                Ok(("material.new", p))
            }
            Some(id) => {
                let pattern = spec.pattern.as_ref().and_then(|p| serde_json::to_value(p).ok()).unwrap_or(Value::Null);
                let mut p = json!({"item": id, "material": {"class": spec.class, "colour": hex_of(spec.colour), "size": spec.size,
                    "roughness": spec.roughness, "metalness": spec.metalness, "transparency": spec.transparency, "pattern": pattern}});
                if spec.name != self.original_name {
                    p["name"] = json!(spec.name);
                }
                Ok(("library.edit", p))
            }
        }
    }

    /// The picture the preview shows for the texture, if the material has one to show.
    fn texture_image(&self, app: &mut App) -> Option<ImageRgba> {
        if self.class == "glass" {
            return None;
        }
        if self.use_pattern {
            return Some(pattern_image(&self.pattern())).filter(ImageRgba::is_valid);
        }
        match &self.texture {
            TextureSource::None => None,
            TextureSource::Library(id) | TextureSource::Kept(id) => app.session.library.image(id).ok().filter(ImageRgba::is_valid),
            TextureSource::File(path) => {
                if std::fs::metadata(path).ok()?.len() > MAX_PREVIEW_FILE {
                    return None;
                }
                let img = image::open(path).ok()?.to_rgba8();
                Some(ImageRgba { width: img.width(), height: img.height(), rgba: img.into_raw(), ..Default::default() }).filter(ImageRgba::is_valid)
            }
        }
    }

    /// Redraw the preview when a field changed what it shows.
    fn refresh_preview(&mut self, app: &mut App, ctx: &egui::Context) {
        let key = format!("{:?}|{:?}", self.spec(), self.texture);
        if key == self.preview_key && self.preview.0.is_some() {
            return;
        }
        let image = self.texture_image(app);
        let view = IconView { size: PREVIEW_PX, ..IconView::default() };
        let img = match &image {
            Some(img) => render_material(Some(img), [1.0, 1.0, 1.0], &view),
            None => render_material(None, linear_of(self.colour), &view),
        };
        self.preview_key = key;
        if img.width == 0 || img.height == 0 || !img.is_valid() {
            return;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        img.rgba.hash(&mut h);
        self.preview_hash = h.finish();
        let size = [img.width as usize, img.height as usize];
        let tex =
            ctx.load_texture("material-editor-preview", egui::ColorImage::from_rgba_unmultiplied(size, &img.rgba), egui::TextureOptions::LINEAR);
        self.preview = Preview(Some((self.preview_key.clone(), tex)));
    }
}

/// A labelled row: the label, then the control, which carries the label as its accessible name.
fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> egui::Response) {
    ui.horizontal(|ui| {
        let l = ui.label(label);
        let r = add(ui);
        let _ = r.labelled_by(l.id);
    });
}

fn number(ui: &mut egui::Ui, label: &str, v: &mut f64, speed: f64, range: std::ops::RangeInclusive<f64>, suffix: &str) {
    row(ui, label, |ui| ui.add(egui::DragValue::new(v).speed(speed).range(range).suffix(suffix.to_owned())));
}

/// A slider with a number field, both named by the label.
fn unit(ui: &mut egui::Ui, label: &str, v: &mut f64, max: f64) {
    ui.horizontal(|ui| {
        let l = ui.label(label);
        let s = ui.add(egui::Slider::new(v, 0.0..=max).show_value(false));
        let _ = s.labelled_by(l.id);
        let d = ui.add(egui::DragValue::new(v).speed(0.01).range(0.0..=max).fixed_decimals(2));
        let _ = d.labelled_by(l.id);
    });
}

/// A colour button named `name`, with `hex` kept in step when it is given.
fn colour_button(ui: &mut egui::Ui, name: &str, c: &mut [u8; 3]) -> bool {
    let r = ui.color_edit_button_srgb(c);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name));
    r.changed()
}

/// A row of buttons, one per choice, the chosen one shown selected. True when the choice changed.
fn choices<T: Copy + PartialEq>(ui: &mut egui::Ui, label: &str, value: &mut T, options: &[(&str, T)]) -> bool {
    let mut changed = false;
    ui.label(label);
    ui.horizontal_wrapped(|ui| {
        for (text, v) in options {
            if ui.selectable_label(*value == *v, *text).clicked() && *value != *v {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}

/// Show the editor under the Library results. Save runs one command and closes the editor; a
/// refusal shows its sentence and keeps it open.
pub fn show(ui: &mut egui::Ui, app: &mut App, ed: &mut MaterialEditor) {
    let t = crate::theme::Tokens::get();
    ui.separator();
    ui.label(RichText::new(crate::tl!("Material Editor")).strong());
    ed.refresh_preview(app, ui.ctx());
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| fields(ui, app, ed));
        ui.vertical(|ui| {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(PREVIEW_PX as f32, PREVIEW_PX as f32), egui::Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, crate::tl!("Preview")));
            if let Some((_, tex)) = &ed.preview.0 {
                ui.painter().image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            ui.label(RichText::new(crate::tl!("Preview")).color(t.text_dim));
        });
    });
    ui.horizontal(|ui| {
        if ui.button(crate::tl!("Save")).clicked() {
            save(app, ed);
        }
        if ui.button(crate::tl!("Cancel")).clicked() {
            ed.open = false;
            ed.picking = false;
            ed.note.clear();
        }
    });
    if !ed.note.is_empty() {
        ui.label(RichText::new(ed.note.as_str()).color(t.warn));
    }
}

fn save(app: &mut App, ed: &mut MaterialEditor) {
    let result = ed.request().and_then(|(cmd, params)| app.run(cmd, params));
    match result {
        Ok(reply) => {
            ed.saved = ed.item.clone().or_else(|| reply.get("item").and_then(Value::as_str).map(str::to_owned));
            ed.open = false;
            ed.picking = false;
            ed.note.clear();
        }
        Err(e) => ed.note = e,
    }
}

fn fields(ui: &mut egui::Ui, app: &mut App, ed: &mut MaterialEditor) {
    let t = crate::theme::Tokens::get();
    row(ui, crate::tl!("Name"), |ui| ui.text_edit_singleline(&mut ed.name));
    let classes = [
        (crate::tl!("Tile"), "tile"),
        (crate::tl!("Carpet"), "carpet"),
        (crate::tl!("Siding"), "siding"),
        (crate::tl!("Wood"), "wood"),
        (crate::tl!("Laminate"), "laminate"),
        (crate::tl!("Concrete"), "concrete"),
        (crate::tl!("Stone"), "stone"),
        (crate::tl!("Glass"), "glass"),
        (crate::tl!("Metal"), "metal"),
        (crate::tl!("Other"), "other"),
    ];
    let mut class: &str = classes.iter().find(|(_, k)| *k == ed.class).map_or("other", |(_, k)| *k);
    if choices(ui, crate::tl!("Class"), &mut class, &classes) {
        ed.class = class.to_owned();
    }
    ui.horizontal(|ui| {
        let l = ui.label(crate::tl!("Colour"));
        if colour_button(ui, crate::tl!("Colour"), &mut ed.colour) {
            ed.hex = hex_of(ed.colour);
        }
        let r = ui.add(egui::TextEdit::singleline(&mut ed.hex).desired_width(70.0));
        let _ = r.clone().labelled_by(l.id);
        if r.changed() {
            if let Some(c) = parse_hex(&ed.hex) {
                ed.colour = c;
            }
        }
    });
    texture_row(ui, app, ed);
    number(ui, crate::tl!("Width"), &mut ed.width, 0.01, 0.01..=100.0, " m");
    number(ui, crate::tl!("Height"), &mut ed.height, 0.01, 0.01..=100.0, " m");
    unit(ui, crate::tl!("Roughness"), &mut ed.roughness, 1.0);
    unit(ui, crate::tl!("Metalness"), &mut ed.metalness, 1.0);
    unit(ui, crate::tl!("Transparency"), &mut ed.transparency, 0.95);
    ui.separator();
    ui.label(RichText::new(crate::tl!("Tile settings")).strong());
    if ui.checkbox(&mut ed.use_pattern, crate::tl!("Use tile pattern")).changed() && ed.use_pattern && ed.class == "other" {
        ed.class = "tile".to_owned();
    }
    ui.add_enabled_ui(ed.use_pattern, |ui| {
        choices(
            ui,
            crate::tl!("Shape"),
            &mut ed.shape,
            &[
                (crate::tl!("Square"), TileShape::Square),
                (crate::tl!("Rectangle"), TileShape::Rectangle),
                (crate::tl!("Hexagon"), TileShape::Hexagon),
                (crate::tl!("Plank"), TileShape::Plank),
            ],
        );
        choices(
            ui,
            crate::tl!("Layout"),
            &mut ed.layout,
            &[
                (crate::tl!("Grid"), TileLayout::Grid),
                (crate::tl!("Brick"), TileLayout::Brick),
                (crate::tl!("Third"), TileLayout::Third),
                (crate::tl!("Herringbone"), TileLayout::Herringbone),
            ],
        );
        number(ui, crate::tl!("Tile width"), &mut ed.tile_w, 0.005, 0.01..=10.0, " m");
        number(ui, crate::tl!("Tile height"), &mut ed.tile_h, 0.005, 0.01..=10.0, " m");
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::tl!("Colours"));
            for (i, c) in ed.colours.iter_mut().enumerate() {
                colour_button(ui, &format!("{} {}", crate::tl!("Colours"), i + 1), c);
            }
            if ui.add_enabled(ed.colours.len() < 4, egui::Button::new(crate::tl!("Add colour"))).clicked() {
                let last = ed.colours.last().copied().unwrap_or([200, 200, 200]);
                ed.colours.push(last);
            }
            if ui.add_enabled(ed.colours.len() > 1, egui::Button::new(crate::tl!("Remove colour"))).clicked() {
                ed.colours.pop();
            }
        });
        number(ui, crate::tl!("Grout width"), &mut ed.grout_width, 0.001, 0.0..=0.05, " m");
        ui.horizontal(|ui| {
            ui.label(crate::tl!("Grout colour"));
            colour_button(ui, crate::tl!("Grout colour"), &mut ed.grout_colour);
        });
    });
    if ed.use_pattern {
        ui.label(RichText::new(crate::tl!("The tile pattern sets the size of the texture")).color(t.text_dim));
    }
}

fn texture_row(ui: &mut egui::Ui, app: &mut App, ed: &mut MaterialEditor) {
    let t = crate::theme::Tokens::get();
    let saved = ed.item.is_some();
    ui.label(crate::tl!("Texture"));
    ui.add_enabled_ui(!saved, |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(ed.texture == TextureSource::None && !ed.picking, crate::tl!("None")).clicked() {
                ed.texture = TextureSource::None;
                ed.picking = false;
            }
            if ui.selectable_label(ed.picking || matches!(ed.texture, TextureSource::Library(_)), crate::tl!("From Library")).clicked() {
                ed.picking = true;
                ed.note.clear();
            }
            #[cfg(not(target_arch = "wasm32"))]
            if ui.selectable_label(matches!(ed.texture, TextureSource::File(_)), crate::tl!("Choose File")).clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter("Image", &["png", "jpg", "jpeg"]).pick_file() {
                    ed.texture = TextureSource::File(path.to_string_lossy().into_owned());
                    ed.picking = false;
                }
            }
        });
    });
    if ed.picking {
        ui.label(RichText::new(crate::tl!("Click a material in the results to use it as the texture")).color(t.text_dim));
    }
    let shown = match &ed.texture {
        TextureSource::None => None,
        TextureSource::Library(id) | TextureSource::Kept(id) => Some(app.session.library.item(id).map_or_else(|| id.clone(), |r| r.name.clone())),
        TextureSource::File(p) => Some(std::path::Path::new(p).file_name().map_or_else(|| p.clone(), |n| n.to_string_lossy().into_owned())),
    };
    if let Some(s) = shown {
        ui.label(RichText::new(s).color(t.text_dim));
    }
    if saved {
        ui.label(RichText::new(crate::tl!("The texture of a saved material cannot change")).color(t.text_dim));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library_panel::tests::{copied, user_app};
    use egui::accesskit::Role;
    use egui_kittest::{Harness, kittest::Queryable};

    type Fixture = (App, MaterialEditor);

    fn harness(app: App, ed: MaterialEditor) -> Harness<'static, Fixture> {
        let mut h =
            Harness::builder().with_size(egui::vec2(520.0, 1100.0)).build_ui_state(|ui, (app, ed): &mut Fixture| show(ui, app, ed), (app, ed));
        h.run_steps(3);
        h
    }

    fn type_into(h: &mut Harness<'static, Fixture>, label: &str, text: &str) {
        h.get_by_role_and_label(Role::TextInput, label).click();
        h.run_steps(2);
        h.get_by_role_and_label(Role::TextInput, label).type_text(text);
        h.run_steps(2);
    }

    fn click(h: &mut Harness<'static, Fixture>, label: &str) {
        h.get_by_label(label).click();
        h.run_steps(3);
    }

    fn user_materials(app: &App) -> Vec<ItemRecord> {
        app.session.library.items().iter().filter(|r| r.catalog == "user" && r.material.is_some()).cloned().collect()
    }

    #[test]
    fn new_material_saves_with_one_command() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        click(&mut h, "Glass");
        type_into(&mut h, "Name", "Smoked glass");
        h.state_mut().1.transparency = 0.5;
        h.run_steps(2);
        click(&mut h, "Save");
        let (app, ed) = h.state();
        assert!(ed.note.is_empty(), "{}", ed.note);
        assert!(!ed.open, "the editor closes");
        let made = user_materials(app);
        assert_eq!(made.len(), 1, "one command made one material");
        assert_eq!(ed.saved.as_deref(), Some(made[0].id.as_str()));
        let spec = made[0].material.clone().expect("settings");
        assert_eq!(made[0].name, "Smoked glass");
        assert_eq!(spec.class, "glass");
        assert!((spec.transparency - 0.5).abs() < 1e-9);
    }

    #[test]
    fn tile_pattern_fields_reach_material_new() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        type_into(&mut h, "Name", "Hex tile");
        click(&mut h, "Use tile pattern");
        click(&mut h, "Hexagon");
        click(&mut h, "Add colour");
        click(&mut h, "Save");
        let (app, ed) = h.state();
        assert!(ed.note.is_empty(), "{}", ed.note);
        let made = user_materials(app);
        assert_eq!(made.len(), 1);
        let spec = made[0].material.clone().expect("settings");
        let pattern = spec.pattern.expect("a pattern");
        assert_eq!(pattern.shape, TileShape::Hexagon);
        assert_eq!(pattern.colours.len(), 2);
        assert_eq!(spec.class, "tile");
    }

    #[test]
    fn editing_a_user_material_runs_library_edit() {
        let mut app = user_app();
        let rec = copied(&mut app, "material:t", "material", "material", json!({"name": "T", "colour": [10, 20, 30], "roughness": 0.5}));
        let id = rec.id.clone();
        let before = user_materials(&app).len();
        let mut h = harness(app, MaterialEditor::from_item(&rec));
        click(&mut h, "Metal");
        type_into(&mut h, "Name", " renamed");
        click(&mut h, "Save");
        let (app, ed) = h.state();
        assert!(ed.note.is_empty(), "{}", ed.note);
        assert_eq!(ed.saved.as_deref(), Some(id.as_str()));
        let after = app.session.library.item(&id).cloned().expect("the item");
        assert_eq!(after.material.expect("settings").class, "metal");
        assert!(after.name.ends_with("renamed"), "{}", after.name);
        assert_eq!(user_materials(app).len(), before, "no new item");
    }

    #[test]
    fn a_refusal_shows_its_sentence() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        click(&mut h, "Save");
        let (_, ed) = h.state();
        assert!(ed.open && !ed.note.is_empty());
        let note = ed.note.clone();
        assert!(h.query_by_label(&note).is_some(), "the sentence is shown: {note}");
    }

    #[test]
    fn preview_changes_when_a_field_changes() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        let plain = h.state().1.preview_hash;
        assert_ne!(plain, 0, "a preview is drawn");
        h.state_mut().1.hex = "#2040c0".into();
        h.state_mut().1.colour = [0x20, 0x40, 0xc0];
        h.run_steps(2);
        let blue = h.state().1.preview_hash;
        assert_ne!(plain, blue, "the colour changes the picture");
        click(&mut h, "Use tile pattern");
        let tiled = h.state().1.preview_hash;
        assert_ne!(blue, tiled, "a tile pattern changes the picture");
        click(&mut h, "Hexagon");
        assert_ne!(tiled, h.state().1.preview_hash, "the tile shape changes the picture");
    }

    #[test]
    fn material_editor_controls_have_accessible_labels() {
        let h = harness(user_app(), MaterialEditor::new_material());
        assert!(h.query_by_role_and_label(Role::TextInput, "Name").is_some(), "Name");
        assert!(h.query_by_role_and_label(Role::TextInput, "Colour").is_some(), "Colour hex field");
        assert!(h.query_by_role_and_label(Role::Button, "Colour").is_some(), "Colour button");
        for l in ["Width", "Height", "Roughness", "Metalness", "Transparency", "Tile width", "Tile height", "Grout width"] {
            assert!(h.query_by_role_and_label(Role::SpinButton, l).is_some(), "number field {l}");
        }
        for l in ["Roughness", "Metalness", "Transparency"] {
            assert!(h.query_by_role_and_label(Role::Slider, l).is_some(), "slider {l}");
        }
        for l in [
            "Tile",
            "Carpet",
            "Siding",
            "Wood",
            "Laminate",
            "Concrete",
            "Stone",
            "Glass",
            "Metal",
            "Other",
            "None",
            "From Library",
            "Square",
            "Rectangle",
            "Hexagon",
            "Plank",
            "Grid",
            "Brick",
            "Third",
            "Herringbone",
            "Add colour",
            "Remove colour",
            "Save",
            "Cancel",
            "Colours 1",
        ] {
            assert!(h.query_by_label(l).is_some(), "control {l} has no label");
        }
        assert!(h.query_by_role_and_label(Role::Button, "Grout colour").is_some(), "Grout colour button");
        assert!(h.query_by_role_and_label(Role::CheckBox, "Use tile pattern").is_some());
    }

    #[test]
    fn hex_parsing_rejects_invalid_input() {
        assert_eq!(parse_hex("#123456"), Some([0x12, 0x34, 0x56]));
        assert_eq!(parse_hex("123456"), None, "missing #");
        assert_eq!(parse_hex("#12345"), None, "too short");
        assert_eq!(parse_hex("#1234567"), None, "too long");
        assert_eq!(parse_hex("#12345g"), None, "non-hex digit");
        assert_eq!(parse_hex("#1234 56"), None, "space");
        assert_eq!(parse_hex("#123456 "), Some([0x12, 0x34, 0x56]), "trailing space trimmed");
        assert_eq!(parse_hex(" #123456"), Some([0x12, 0x34, 0x56]), "leading space trimmed");
    }

    #[test]
    fn save_refuses_invalid_hex_colour() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        type_into(&mut h, "Name", "Bad colour");
        // Set hex to invalid value directly in state to bypass UI validation if any
        h.state_mut().1.hex = "invalid".into();
        h.state_mut().1.colour = [0, 0, 0]; // Keep colour consistent or not, request checks hex
        h.run_steps(2);
        click(&mut h, "Save");
        let (_, ed) = h.state();
        assert!(ed.open, "editor stays open on refusal");
        assert!(!ed.note.is_empty(), "note shows error");
        assert!(ed.note.contains("colour"), "note mentions colour: {}", ed.note);
    }

    #[test]
    fn picking_non_material_item_shows_note() {
        let mut app = user_app();
        // Add a non-material item (e.g. a symbol/furniture)
        let mut v = json!({"id": "chair-test", "name": "Chair", "category": "Furniture", "folder": "Chairs", "kind": "symbol",
            "symbolType": "chair", "licence": "CC0-1.0", "source": "test", "author": "CADCraft", "size": [0.5, 0.5, 1.0]});
        let rec: ItemRecord = serde_json::from_value(v).expect("a record");
        app.session.library.add_user_item(rec);

        let mut ed = MaterialEditor::new_material();
        ed.picking = true;
        ed.take_texture(&mut app, "chair-test");

        assert!(!ed.picking, "picking stops");
        assert!(!ed.note.is_empty(), "note shows error");
        assert!(ed.note.contains("material"), "note mentions material: {}", ed.note);
        assert_eq!(ed.texture, TextureSource::None, "texture unchanged");
    }

    #[test]
    fn existing_material_texture_is_kept() {
        let mut app = user_app();
        // Create a material with a texture
        let spec = json!({
            "name": "Textured",
            "class": "tile",
            "colour": [255, 255, 255],
            "texture": "some-texture-id",
            "size": [1.0, 1.0],
            "roughness": 0.5,
            "metalness": 0.0,
            "transparency": 0.0
        });
        let rec = copied(&mut app, "material-textured", "material", "material", spec);

        let ed = MaterialEditor::from_item(&rec);
        assert_eq!(ed.texture, TextureSource::Kept("some-texture-id".into()));

        // Verify UI disables texture change for existing materials
        let mut h = harness(app, ed);
        // The "None" and "From Library" buttons should be disabled or not present in a way that allows change
        // In the current implementation, `add_enabled_ui(!saved, ...)` wraps the texture row.
        // So clicking "None" should do nothing.
        click(&mut h, "None");
        let (_, ed) = h.state();
        assert_eq!(ed.texture, TextureSource::Kept("some-texture-id".into()), "texture cannot change for saved material");
    }

    #[test]
    fn empty_name_refuses_save() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Name is empty by default
        click(&mut h, "Save");
        let (_, ed) = h.state();
        assert!(ed.open, "editor stays open on refusal");
        assert!(!ed.note.is_empty(), "note shows error for empty name");
    }

    #[test]
    fn invalid_hex_colour_refuses_save() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        type_into(&mut h, "Name", "Bad Hex");
        h.state_mut().1.hex = "not-a-hex".into();
        h.run_steps(2);
        click(&mut h, "Save");
        let (_, ed) = h.state();
        assert!(ed.open, "editor stays open on refusal");
        assert!(ed.note.contains("colour"), "note mentions colour: {}", ed.note);
    }

    #[test]
    fn texture_source_library_sets_texture() {
        let mut app = user_app();
        // Add a material item to the library to pick from
        let spec = json!({
            "name": "Source Mat",
            "class": "tile",
            "colour": [100, 100, 100],
            "size": [1.0, 1.0],
            "roughness": 0.5,
            "metalness": 0.0,
            "transparency": 0.0
        });
        let rec = copied(&mut app, "source-mat", "material", "material", spec);
        let id = rec.id.clone();

        let mut ed = MaterialEditor::new_material();
        ed.picking = true;
        ed.take_texture(&mut app, &id);

        assert!(!ed.picking, "picking stops");
        assert_eq!(ed.texture, TextureSource::Library(id), "texture is set to library item");
        assert!(ed.note.is_empty(), "no error");
    }

    #[test]
    fn tile_pattern_toggle_resets_class_to_tile_if_other() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Default class is likely "other" or similar, let's ensure it's not tile first
        // The default spec class is "other" usually.
        h.state_mut().1.class = "other".to_owned();
        h.run_steps(2);

        click(&mut h, "Use tile pattern");
        let (_, ed) = h.state();
        assert!(ed.use_pattern, "pattern enabled");
        assert_eq!(ed.class, "tile", "class switched to tile");
    }

    #[test]
    fn picking_symbol_without_material_shows_note() {
        let mut app = user_app();
        // Add a symbol item with NO material field
        let mut v = json!({"id": "chair-no-mat", "name": "Chair", "category": "Furniture", "folder": "Chairs", "kind": "symbol",
            "symbolType": "chair", "licence": "CC0-1.0", "source": "test", "author": "CADCraft", "size": [0.5, 0.5, 1.0]});
        let rec: ItemRecord = serde_json::from_value(v).expect("a record");
        app.session.library.add_user_item(rec);

        let mut ed = MaterialEditor::new_material();
        ed.picking = true;
        ed.take_texture(&mut app, "chair-no-mat");

        assert!(!ed.picking, "picking stops");
        assert!(!ed.note.is_empty(), "note shows error");
        assert!(ed.note.contains("material"), "note mentions material: {}", ed.note);
        assert_eq!(ed.texture, TextureSource::None, "texture unchanged");
    }

    #[test]
    fn hex_color_field_updates_colour_button() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Clear the field and type a hex value
        let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Colour");
        field.click();
        h.run_steps(2);
        // Clear the field: End, then Backspace multiple times
        h.key_press(egui::Key::End);
        for _ in 0..10 {
            h.key_press(egui::Key::Backspace);
        }
        h.run_steps(2);
        // Re-fetch the field after run_steps to avoid borrow conflicts
        let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Colour");
        field.type_text("#ff0000");
        h.run_steps(2);
        let (_, ed) = h.state();
        assert_eq!(ed.colour, [255, 0, 0], "hex input updates colour");
        assert_eq!(ed.hex, "#ff0000", "hex stays");
    }

    #[test]
    fn transparency_clamped_to_max() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Set transparency to a value > 0.95
        h.state_mut().1.transparency = 1.5;
        h.run_steps(2);
        let (_, ed) = h.state();
        // The UI slider is 0..=0.95, but DragValue allows typing.
        // The spec says transparency to 0.95. We check if the spec generation clamps it or if the UI clamps it.
        // Looking at `unit(ui, crate::tl!("Transparency"), &mut ed.transparency, 0.95);`
        // The slider clamps, but DragValue range is `0.0..=max`.
        // If we set it via state directly, we bypass UI clamping.
        // However, `spec()` uses `self.transparency`.
        // Let's verify that saving with >0.95 works or clamps.
        // The engine likely clamps or rejects.
        // For this test, we verify the UI control's max limit is respected when interacting.
        // But since we set state directly, we just check the state holds the value we set,
        // or that the UI clamps it on next interaction.
        // Actually, `DragValue` with `range` clamps on interaction.
        // Let's test that the UI clamps it.
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Transparency");
        drag.click();
        h.run_steps(2);
        h.key_press(egui::Key::End);
        h.key_press(egui::Key::Backspace); // clear
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Transparency");
        drag.type_text("1.5");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let (_, ed) = h.state();
        assert!(ed.transparency <= 0.95 + 1e-6, "transparency clamped to 0.95, got {}", ed.transparency);
    }

    #[test]
    fn invalid_tile_dimensions_handled() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        h.state_mut().1.use_pattern = true;
        h.state_mut().1.tile_w = 0.0;
        h.state_mut().1.tile_h = -1.0;
        h.run_steps(2);
        let (_, ed) = h.state();
        let pattern = ed.pattern();
        // The engine or UI should handle 0 or negative sizes.
        // UI DragValue has range 0.01..=10.0 for tile width/height.
        // So setting via state bypasses UI clamping.
        // We check if `pattern()` produces a valid pattern or if `spec()` handles it.
        // `TilePattern` likely expects positive sizes.
        // If we save, it might fail.
        // We verify that the pattern object is created without panic.
        // Note: pattern() does not clamp, but the UI does. The test verifies UI clamping.
        assert_eq!(pattern.tile[0], 0.0);
        assert_eq!(pattern.tile[1], -1.0);
        // Now check that UI clamps it.
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Tile width");
        drag.click();
        h.run_steps(2);
        h.key_press(egui::Key::End);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Tile width");
        drag.type_text("0.0");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let (_, ed) = h.state();
        assert!(ed.tile_w >= 0.01, "tile width clamped to min 0.01, got {}", ed.tile_w);
    }

    #[test]
    fn material_editor_transparency_clamped_to_max() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Set transparency to a value > 0.95
        h.state_mut().1.transparency = 1.5;
        h.run_steps(2);
        let (_, ed) = h.state();
        // The UI slider is 0..=0.95, but DragValue allows typing.
        // The spec says transparency to 0.95. We check if the spec generation clamps it or if the UI clamps it.
        // Looking at `unit(ui, crate::tl!("Transparency"), &mut ed.transparency, 0.95);`
        // The slider clamps, but DragValue range is `0.0..=max`.
        // If we set it via state directly, we bypass UI clamping.
        // However, `spec()` uses `self.transparency`.
        // Let's verify that saving with >0.95 works or clamps.
        // The engine likely clamps or rejects.
        // For this test, we verify the UI control's max limit is respected when interacting.
        // But since we set state directly, we just check the state holds the value we set,
        // or that the UI clamps it on next interaction.
        // Actually, `DragValue` with `range` clamps on interaction.
        // Let's test that the UI clamps it.
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Transparency");
        drag.click();
        h.run_steps(2);
        h.key_press(egui::Key::End);
        h.key_press(egui::Key::Backspace); // clear
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Transparency");
        drag.type_text("1.5");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let (_, ed) = h.state();
        assert!(ed.transparency <= 0.95 + 1e-6, "transparency clamped to 0.95, got {}", ed.transparency);
    }

    #[test]
    fn material_editor_tile_width_clamped_to_min() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        h.state_mut().1.use_pattern = true;
        h.state_mut().1.tile_w = 0.0;
        h.run_steps(2);

        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Tile width");
        drag.click();
        h.run_steps(2);
        h.key_press(egui::Key::End);
        for _ in 0..5 {
            h.key_press(egui::Key::Backspace);
        }
        h.run_steps(2);
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Tile width");
        drag.type_text("0.001");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let (_, ed) = h.state();
        assert!(ed.tile_w >= 0.01, "tile width clamped to min 0.01, got {}", ed.tile_w);
    }

    #[test]
    fn material_editor_rejects_invalid_hex_on_save() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        type_into(&mut h, "Name", "Bad Hex");
        h.state_mut().1.hex = "not-a-hex".into();
        h.run_steps(2);
        click(&mut h, "Save");
        let (_, ed) = h.state();
        assert!(ed.open, "editor stays open on refusal");
        assert!(ed.note.contains("colour"), "note mentions colour: {}", ed.note);
    }

    #[test]
    fn colour_hex_sync_round_trip() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Set colour via button (simulated by state change)
        h.state_mut().1.colour = [10, 20, 30];
        h.state_mut().1.hex = hex_of([10, 20, 30]);
        h.run_steps(2);
        let (_, ed) = h.state();
        assert_eq!(ed.hex, "#0a141e");

        // Change hex text
        let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Colour");
        field.click();
        h.run_steps(2);
        h.key_press(egui::Key::End);
        for _ in 0..10 {
            h.key_press(egui::Key::Backspace);
        }
        h.run_steps(2);
        let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Colour");
        field.type_text("#ffffff");
        h.run_steps(2);
        let (_, ed) = h.state();
        assert_eq!(ed.colour, [255, 255, 255], "hex text updates colour");

        // Invalid hex text should not update colour
        let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Colour");
        field.click();
        h.run_steps(2);
        h.key_press(egui::Key::End);
        for _ in 0..10 {
            h.key_press(egui::Key::Backspace);
        }
        h.run_steps(2);
        let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Colour");
        field.type_text("invalid");
        h.run_steps(2);
        let (_, ed) = h.state();
        assert_eq!(ed.colour, [255, 255, 255], "invalid hex does not update colour");
        assert_eq!(ed.hex, "invalid", "invalid hex stays in text field");
    }

    #[test]
    fn material_editor_width_height_update_spec() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        h.state_mut().1.width = 2.5;
        h.state_mut().1.height = 3.5;
        h.run_steps(2);
        let (_, ed) = h.state();
        let spec = ed.spec();
        assert_eq!(spec.size[0], 2.5, "width updates spec size");
        assert_eq!(spec.size[1], 3.5, "height updates spec size");
    }

    #[test]
    fn material_editor_roughness_metalness_update_spec() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        h.state_mut().1.roughness = 0.75;
        h.state_mut().1.metalness = 0.25;
        h.run_steps(2);
        let (_, ed) = h.state();
        let spec = ed.spec();
        assert!((spec.roughness - 0.75).abs() < 1e-9, "roughness updates spec");
        assert!((spec.metalness - 0.25).abs() < 1e-9, "metalness updates spec");
    }

    #[test]
    fn material_editor_grout_colour_updates_pattern() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        h.state_mut().1.use_pattern = true;
        h.state_mut().1.grout_colour = [10, 20, 30];
        h.run_steps(2);
        let (_, ed) = h.state();
        let pattern = ed.pattern();
        assert_eq!(pattern.grout_colour, [10, 20, 30], "grout colour updates pattern");
    }

    #[test]
    fn colour_button_updates_hex_field() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Set colour directly in state to simulate button click effect (since we can't easily click color picker in kittest)
        h.state_mut().1.colour = [0, 255, 0];
        h.state_mut().1.hex = hex_of([0, 255, 0]);
        h.run_steps(2);
        let (_, ed) = h.state();
        assert_eq!(ed.hex, "#00ff00", "colour change updates hex");
    }

    #[test]
    fn material_editor_transparency_clamped_to_max() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Set transparency to a value > 0.95
        h.state_mut().1.transparency = 1.5;
        h.run_steps(2);
        let (_, ed) = h.state();
        // The UI slider is 0..=0.95, but DragValue allows typing.
        // The spec says transparency to 0.95. We check if the spec generation clamps it or if the UI clamps it.
        // Looking at `unit(ui, crate::tl!("Transparency"), &mut ed.transparency, 0.95);`
        // The slider clamps, but DragValue range is `0.0..=max`.
        // If we set it via state directly, we bypass UI clamping.
        // However, `spec()` uses `self.transparency`.
        // Let's verify that saving with >0.95 works or clamps.
        // The engine likely clamps or rejects.
        // For this test, we verify the UI control's max limit is respected when interacting.
        // But since we set state directly, we just check the state holds the value we set,
        // or that the UI clamps it on next interaction.
        // Actually, `DragValue` with `range` clamps on interaction.
        // Let's test that the UI clamps it.
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Transparency");
        drag.click();
        h.run_steps(2);
        h.key_press(egui::Key::End);
        h.key_press(egui::Key::Backspace); // clear
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Transparency");
        drag.type_text("1.5");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let (_, ed) = h.state();
        assert!(ed.transparency <= 0.95 + 1e-6, "transparency clamped to 0.95, got {}", ed.transparency);
    }

    #[test]
    fn material_editor_tile_width_clamped_to_min() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        h.state_mut().1.use_pattern = true;
        h.state_mut().1.tile_w = 0.0;
        h.run_steps(2);

        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Tile width");
        drag.click();
        h.run_steps(2);
        h.key_press(egui::Key::End);
        for _ in 0..5 {
            h.key_press(egui::Key::Backspace);
        }
        h.run_steps(2);
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Tile width");
        drag.type_text("0.001");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let (_, ed) = h.state();
        assert!(ed.tile_w >= 0.01, "tile width clamped to min 0.01, got {}", ed.tile_w);
    }

    #[test]
    fn material_editor_rejects_invalid_hex_on_save() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        type_into(&mut h, "Name", "Bad Hex");
        h.state_mut().1.hex = "not-a-hex".into();
        h.run_steps(2);
        click(&mut h, "Save");
        let (_, ed) = h.state();
        assert!(ed.open, "editor stays open on refusal");
        assert!(ed.note.contains("colour"), "note mentions colour: {}", ed.note);
    }

    #[test]
    fn empty_name_refuses_save() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Name is empty by default
        click(&mut h, "Save");
        let (_, ed) = h.state();
        assert!(ed.open, "editor stays open on refusal");
        assert!(!ed.note.is_empty(), "note shows error for empty name");
    }

    #[test]
    fn invalid_hex_colour_refuses_save() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        type_into(&mut h, "Name", "Bad Hex");
        h.state_mut().1.hex = "not-a-hex".into();
        h.run_steps(2);
        click(&mut h, "Save");
        let (_, ed) = h.state();
        assert!(ed.open, "editor stays open on refusal");
        assert!(ed.note.contains("colour"), "note mentions colour: {}", ed.note);
    }

    #[test]
    fn texture_source_library_sets_texture() {
        let mut app = user_app();
        // Add a material item to the library to pick from
        let spec = json!({
            "name": "Source Mat",
            "class": "tile",
            "colour": [100, 100, 100],
            "size": [1.0, 1.0],
            "roughness": 0.5,
            "metalness": 0.0,
            "transparency": 0.0
        });
        let rec = copied(&mut app, "source-mat", "material", "material", spec);
        let id = rec.id.clone();

        let mut ed = MaterialEditor::new_material();
        ed.picking = true;
        ed.take_texture(&mut app, &id);

        assert!(!ed.picking, "picking stops");
        assert_eq!(ed.texture, TextureSource::Library(id), "texture is set to library item");
        assert!(ed.note.is_empty(), "no error");
    }

    #[test]
    fn tile_pattern_toggle_resets_class_to_tile_if_other() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Default class is likely "other" or similar, let's ensure it's not tile first
        // The default spec class is "other" usually.
        h.state_mut().1.class = "other".to_owned();
        h.run_steps(2);

        click(&mut h, "Use tile pattern");
        let (_, ed) = h.state();
        assert!(ed.use_pattern, "pattern enabled");
        assert_eq!(ed.class, "tile", "class switched to tile");
    }

    #[test]
    fn picking_symbol_without_material_shows_note() {
        let mut app = user_app();
        // Add a symbol item with NO material field
        let mut v = json!({"id": "chair-no-mat", "name": "Chair", "category": "Furniture", "folder": "Chairs", "kind": "symbol",
            "symbolType": "chair", "licence": "CC0-1.0", "source": "test", "author": "CADCraft", "size": [0.5, 0.5, 1.0]});
        let rec: ItemRecord = serde_json::from_value(v).expect("a record");
        app.session.library.add_user_item(rec);

        let mut ed = MaterialEditor::new_material();
        ed.picking = true;
        ed.take_texture(&mut app, "chair-no-mat");

        assert!(!ed.picking, "picking stops");
        assert!(!ed.note.is_empty(), "note shows error");
        assert!(ed.note.contains("material"), "note mentions material: {}", ed.note);
        assert_eq!(ed.texture, TextureSource::None, "texture unchanged");
    }

    #[test]
    fn hex_color_field_updates_colour_button() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Clear the field and type a hex value
        let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Colour");
        field.click();
        h.run_steps(2);
        // Clear the field: End, then Backspace multiple times
        h.key_press(egui::Key::End);
        for _ in 0..10 {
            h.key_press(egui::Key::Backspace);
        }
        h.run_steps(2);
        // Re-fetch the field after run_steps to avoid borrow conflicts
        let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Colour");
        field.type_text("#ff0000");
        h.run_steps(2);
        let (_, ed) = h.state();
        assert_eq!(ed.colour, [255, 0, 0], "hex input updates colour");
        assert_eq!(ed.hex, "#ff0000", "hex stays");
    }

    #[test]
    fn transparency_clamped_to_max() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Set transparency to a value > 0.95
        h.state_mut().1.transparency = 1.5;
        h.run_steps(2);
        let (_, ed) = h.state();
        // The UI slider is 0..=0.95, but DragValue allows typing.
        // The spec says transparency to 0.95. We check if the spec generation clamps it or if the UI clamps it.
        // Looking at `unit(ui, crate::tl!("Transparency"), &mut ed.transparency, 0.95);`
        // The slider clamps, but DragValue range is `0.0..=max`.
        // If we set it via state directly, we bypass UI clamping.
        // However, `spec()` uses `self.transparency`.
        // Let's verify that saving with >0.95 works or clamps.
        // The engine likely clamps or rejects.
        // For this test, we verify the UI control's max limit is respected when interacting.
        // But since we set state directly, we just check the state holds the value we set,
        // or that the UI clamps it on next interaction.
        // Actually, `DragValue` with `range` clamps on interaction.
        // Let's test that the UI clamps it.
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Transparency");
        drag.click();
        h.run_steps(2);
        h.key_press(egui::Key::End);
        h.key_press(egui::Key::Backspace); // clear
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Transparency");
        drag.type_text("1.5");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let (_, ed) = h.state();
        assert!(ed.transparency <= 0.95 + 1e-6, "transparency clamped to 0.95, got {}", ed.transparency);
    }

    #[test]
    fn invalid_tile_dimensions_handled() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        h.state_mut().1.use_pattern = true;
        h.state_mut().1.tile_w = 0.0;
        h.state_mut().1.tile_h = -1.0;
        h.run_steps(2);
        let (_, ed) = h.state();
        let pattern = ed.pattern();
        // The engine or UI should handle 0 or negative sizes.
        // UI DragValue has range 0.01..=10.0 for tile width/height.
        // So setting via state bypasses UI clamping.
        // We check if `pattern()` produces a valid pattern or if `spec()` handles it.
        // `TilePattern` likely expects positive sizes.
        // If we save, it might fail.
        // We verify that the pattern object is created without panic.
        // Note: pattern() does not clamp, but the UI does. The test verifies UI clamping.
        assert_eq!(pattern.tile[0], 0.0);
        assert_eq!(pattern.tile[1], -1.0);
        // Now check that UI clamps it.
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Tile width");
        drag.click();
        h.run_steps(2);
        h.key_press(egui::Key::End);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Tile width");
        drag.type_text("0.0");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let (_, ed) = h.state();
        assert!(ed.tile_w >= 0.01, "tile width clamped to min 0.01, got {}", ed.tile_w);
    }

    #[test]
    fn material_editor_transparency_clamped_to_max() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Set transparency to a value > 0.95
        h.state_mut().1.transparency = 1.5;
        h.run_steps(2);
        let (_, ed) = h.state();
        // The UI slider is 0..=0.95, but DragValue allows typing.
        // The spec says transparency to 0.95. We check if the spec generation clamps it or if the UI clamps it.
        // Looking at `unit(ui, crate::tl!("Transparency"), &mut ed.transparency, 0.95);`
        // The slider clamps, but DragValue range is `0.0..=max`.
        // If we set it via state directly, we bypass UI clamping.
        // However, `spec()` uses `self.transparency`.
        // Let's verify that saving with >0.95 works or clamps.
        // The engine likely clamps or rejects.
        // For this test, we verify the UI control's max limit is respected when interacting.
        // But since we set state directly, we just check the state holds the value we set,
        // or that the UI clamps it on next interaction.
        // Actually, `DragValue` with `range` clamps on interaction.
        // Let's test that the UI clamps it.
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Transparency");
        drag.click();
        h.run_steps(2);
        h.key_press(egui::Key::End);
        h.key_press(egui::Key::Backspace); // clear
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Backspace);
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Transparency");
        drag.type_text("1.5");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let (_, ed) = h.state();
        assert!(ed.transparency <= 0.95 + 1e-6, "transparency clamped to 0.95, got {}", ed.transparency);
    }

    #[test]
    fn material_editor_tile_width_clamped_to_min() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        h.state_mut().1.use_pattern = true;
        h.state_mut().1.tile_w = 0.0;
        h.run_steps(2);

        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Tile width");
        drag.click();
        h.run_steps(2);
        h.key_press(egui::Key::End);
        for _ in 0..5 {
            h.key_press(egui::Key::Backspace);
        }
        h.run_steps(2);
        let drag = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Tile width");
        drag.type_text("0.001");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let (_, ed) = h.state();
        assert!(ed.tile_w >= 0.01, "tile width clamped to min 0.01, got {}", ed.tile_w);
    }

    #[test]
    fn material_editor_rejects_invalid_hex_on_save() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        type_into(&mut h, "Name", "Bad Hex");
        h.state_mut().1.hex = "not-a-hex".into();
        h.run_steps(2);
        click(&mut h, "Save");
        let (_, ed) = h.state();
        assert!(ed.open, "editor stays open on refusal");
        assert!(ed.note.contains("colour"), "note mentions colour: {}", ed.note);
    }

    #[test]
    fn material_editor_nan_transparency_is_rejected_or_clamped() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        // Set transparency to NaN
        h.state_mut().1.transparency = f64::NAN;
        h.run_steps(2);
        // The UI might not allow typing NaN directly, but state can hold it.
        // Saving should either clamp it or refuse it.
        // The spec says transparency 0..0.95.
        // Let's see what `spec()` does. It just copies `self.transparency`.
        // The engine `material.new` likely rejects non-finite values.
        click(&mut h, "Save");
        let (_, ed) = h.state();
        // If the engine rejects it, the editor stays open.
        // If the UI clamps it, it might save.
        // Given "hostile input", we expect a refusal or a clamp.
        // If it saves, transparency should be finite.
        if !ed.open {
            // It saved. Check the saved value.
            // We can't easily check the saved value without querying the library again.
            // But we can check that the editor state is valid or that it didn't crash.
            // For now, just ensure it didn't panic.
            assert!(ed.transparency.is_finite() || ed.note.contains("finite"), "NaN transparency handled");
        } else {
            // It refused.
            assert!(!ed.note.is_empty(), "note shows error for NaN");
        }
    }

    #[test]
    fn material_editor_nan_tile_width_is_rejected_or_clamped() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        h.state_mut().1.use_pattern = true;
        h.state_mut().1.tile_w = f64::NAN;
        h.run_steps(2);

        // Try to save
        click(&mut h, "Save");
        let (_, ed) = h.state();

        if !ed.open {
            assert!(ed.tile_w.is_finite() || ed.note.contains("finite"), "NaN tile width handled");
        } else {
            assert!(!ed.note.is_empty(), "note shows error for NaN tile width");
        }
    }

    #[test]
    fn material_editor_empty_colours_list_handled() {
        let mut h = harness(user_app(), MaterialEditor::new_material());
        h.state_mut().1.use_pattern = true;
        // Remove all colours
        h.state_mut().1.colours.clear();
        h.run_steps(2);

        // Save should either refuse or add a default colour
        click(&mut h, "Save");
        let (_, ed) = h.state();

        if !ed.open {
            // It saved. Check that colours are not empty in the saved spec.
            // We can't easily check the saved spec without querying.
            // But we can check that the editor state has colours.
            assert!(!ed.colours.is_empty(), "colours were restored or defaulted");
        } else {
            assert!(!ed.note.is_empty(), "note shows error for empty colours");
        }
    }
}
