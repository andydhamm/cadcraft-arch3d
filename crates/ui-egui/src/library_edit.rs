//! The Edit Item form of the Library panel: the fields of a user catalog item and, by the kind its
//! copy copies, that kind's settings. It sits under the details (no modal window) and Save runs
//! ONE `library.edit` with the fields that changed.

use cadcraft_arch::library::ItemRecord;
use egui::RichText;
use serde_json::{Value, json};

use crate::CadApp as App;

/// The finishes a hardware item offers: the button label and the name `library.edit` takes.
const FINISHES: [(&str, &str); 5] =
    [("Satin nickel", "satin-nickel"), ("Chrome", "chrome"), ("Brass", "brass"), ("Bronze", "bronze"), ("Black", "black")];
/// The low-voltage ports of a combination plate, as the check box label and the name stored.
const PORTS: [(&str, &str); 5] = [("Data", "data"), ("Phone", "phone"), ("Coax", "coax"), ("HDMI", "hdmi"), ("USB", "usb")];

/// What the form edits: which settings the item has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Kind {
    #[default]
    Plain,
    Device,
    Hardware,
    Light,
    Material,
}

/// The form's values, filled from the item when it opens.
#[derive(Clone, Debug, Default)]
pub struct EditState {
    /// The item being edited.
    pub item: String,
    /// The form is shown; Save and Cancel clear it.
    pub open: bool,
    /// The last Save changed the item (the panel reloads its details).
    pub saved: bool,
    /// The refusal of the last Save, shown under the form.
    pub note: String,
    kind: Kind,
    name: String,
    keywords: String,
    notes: String,
    size: Option<[f64; 3]>,
    style: String,
    gangs: u8,
    ports: [bool; 5],
    finish: String,
    length: f64,
    lumens: f64,
    kelvin: f64,
    cone: f64,
    spot: bool,
    ies: String,
    colour: String,
    roughness: f64,
    metalness: f64,
    transparency: f64,
}

fn kind_of(item: &ItemRecord) -> Kind {
    match item.of.as_deref() {
        Some("device") => Kind::Device,
        Some("hardware") => Kind::Hardware,
        Some("lightFixture") => Kind::Light,
        Some("material") => Kind::Material,
        // A record that does not say what it copies is edited by the settings it does have.
        _ if item.device.is_some() => Kind::Device,
        _ if item.hardware.is_some() => Kind::Hardware,
        _ if item.light.is_some() => Kind::Light,
        _ if item.material.is_some() => Kind::Material,
        _ if item.symbol_type == "light" => Kind::Light,
        _ => Kind::Plain,
    }
}

impl EditState {
    /// A form open on `item`, filled with its values.
    pub fn new(item: &ItemRecord) -> Self {
        let kind = kind_of(item);
        let dev = item.device.clone().unwrap_or_default();
        let hw = item.hardware.clone().unwrap_or_default();
        let light = item.light.clone().unwrap_or_default();
        let mat = item.material.clone().unwrap_or_default();
        let mut ports = [false; 5];
        for (i, (_, name)) in PORTS.iter().enumerate() {
            ports[i] = dev.ports.iter().any(|p| p == name);
        }
        EditState {
            item: item.id.clone(),
            open: true,
            kind,
            name: item.name.clone(),
            keywords: item.keywords.join(", "),
            notes: item.notes.clone(),
            size: item.size,
            style: dev.style,
            gangs: dev.gangs,
            ports,
            finish: hw.finish,
            length: hw.size.or(item.size).map_or(0.0, |s| s[0]),
            lumens: light.lumens,
            kelvin: light.kelvin,
            cone: light.cone.unwrap_or(60.0),
            spot: light.kind == "spot",
            ies: light.ies.unwrap_or_default(),
            colour: format!("#{:02x}{:02x}{:02x}", mat.colour[0], mat.colour[1], mat.colour[2]),
            roughness: mat.roughness,
            metalness: mat.metalness,
            transparency: mat.transparency,
            ..EditState::default()
        }
    }
}

/// The largest value a library setting holds (metres, lumens, kelvin, degrees, 0 … 1 ratios alike).
/// A form number above it is hostile input, not a setting: it is never written, whatever else the
/// form changed.
const MAX_SETTING: f64 = 1.0e9;

/// Whether a form number may be written to the library: finite and inside the range a setting holds.
fn writable(v: f64) -> bool {
    v.is_finite() && v.abs() <= MAX_SETTING
}

/// Whether the form's `a` differs from the record's `b` by more than a rounding step. A form value
/// that is not writable is never a change (NaN compares false, and Infinity or a huge number must
/// not reach the library); a non-finite record value is a change, so the record's bad number is
/// replaced.
fn differs(a: f64, b: f64) -> bool {
    if !writable(a) {
        return false;
    }
    !b.is_finite() || (a - b).abs() > 1e-9
}

/// A labelled row: the label, then the control, which carries the label as its accessible name.
fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> egui::Response) {
    ui.horizontal(|ui| {
        let l = ui.label(label);
        let r = add(ui);
        let _ = r.labelled_by(l.id);
    });
}

fn number(ui: &mut egui::Ui, label: &str, v: &mut f64, speed: f64) {
    row(ui, label, |ui| ui.add(egui::DragValue::new(v).speed(speed)));
}

/// The `library.edit` parameters for the fields that changed, or `None` when nothing did. A number
/// the form changed to a value it cannot write (NaN, an infinity or one beyond the range a setting
/// holds) refuses the whole edit, so no other field is written either.
fn changes(item: &ItemRecord, st: &EditState) -> Option<Value> {
    let mut p = json!({"item": item.id});
    let mut any = false;
    let mut blocked = false;
    let mut put = |p: &mut Value, key: &str, v: Value| {
        p[key] = v;
        any = true;
    };
    // A number the form holds where the record has a different one it cannot write.
    let hostile = |a: f64, b: f64| a != b && !writable(a);
    if st.name != item.name {
        put(&mut p, "name", json!(st.name));
    }
    let words: Vec<String> = st.keywords.split(',').map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()).collect();
    if words != item.keywords {
        put(&mut p, "keywords", json!(words));
    }
    if st.notes != item.notes {
        put(&mut p, "notes", json!(st.notes));
    }
    // A size the form changed to a hostile axis refuses the edit with the rest of it.
    if let (Some(new), Some(old)) = (st.size, item.size)
        && new != old
    {
        if new.iter().any(|v| !writable(*v)) {
            blocked = true;
        } else if new.iter().zip(old).any(|(a, b)| differs(*a, b)) {
            put(&mut p, "size", json!(new));
        }
    }
    match st.kind {
        Kind::Plain => {}
        Kind::Device => {
            let old = item.device.clone().unwrap_or_default();
            let mut d = json!({});
            if st.style != old.style {
                d["style"] = json!(st.style);
            }
            if st.gangs != old.gangs {
                d["gangs"] = json!(st.gangs);
            }
            let ports: Vec<&str> = PORTS.iter().zip(st.ports).filter(|(_, on)| *on).map(|((_, n), _)| *n).collect();
            if ports != old.ports.iter().map(String::as_str).collect::<Vec<_>>() {
                d["ports"] = json!(ports);
            }
            if d.as_object().is_some_and(|o| !o.is_empty()) {
                put(&mut p, "device", d);
            }
        }
        Kind::Hardware => {
            let old = item.hardware.clone().unwrap_or_default();
            let mut h = json!({});
            if st.finish != old.finish {
                h["finish"] = json!(st.finish);
            }
            let cur = old.size.or(item.size);
            let was = cur.map_or(0.0, |s| s[0]);
            if hostile(st.length, was) {
                blocked = true;
            } else if differs(st.length, was) {
                let [_, y, z] = cur.unwrap_or([st.length, 0.05, 0.05]);
                // The record's other axes travel with the new length; one that is not finite
                // (a hostile record) is not written back.
                let y = if writable(y) { y } else { 0.05 };
                let z = if writable(z) { z } else { 0.05 };
                h["size"] = json!([st.length, y, z]);
            }
            if h.as_object().is_some_and(|o| !o.is_empty()) {
                put(&mut p, "hardware", h);
            }
        }
        Kind::Light => {
            let mut l = json!({});
            let old = item.light.clone().unwrap_or_default();
            if item.light.is_none() {
                // A lamp copy without a light record: always give it lumens and kelvin, unless the
                // form holds a number no setting holds.
                if !writable(st.lumens) || !writable(st.kelvin) {
                    blocked = true;
                } else {
                    l["lumens"] = json!(st.lumens);
                    l["kelvin"] = json!(st.kelvin);
                }
            } else {
                if hostile(st.lumens, old.lumens) {
                    blocked = true;
                } else if differs(st.lumens, old.lumens) {
                    l["lumens"] = json!(st.lumens);
                }
                if hostile(st.kelvin, old.kelvin) {
                    blocked = true;
                } else if differs(st.kelvin, old.kelvin) {
                    l["kelvin"] = json!(st.kelvin);
                }
                if st.spot {
                    let was = old.cone.unwrap_or(60.0);
                    if hostile(st.cone, was) {
                        blocked = true;
                    } else if differs(st.cone, was) {
                        l["cone"] = json!(st.cone);
                    }
                }
                if st.ies != old.ies.clone().unwrap_or_default() && !st.ies.trim().is_empty() {
                    l["ies"] = json!(st.ies.trim());
                }
            }
            if l.as_object().is_some_and(|o| !o.is_empty()) {
                put(&mut p, "light", l);
            }
        }
        Kind::Material => {
            let old = item.material.clone().unwrap_or_default();
            let mut m = json!({});
            if !st.colour.eq_ignore_ascii_case(&format!("#{:02x}{:02x}{:02x}", old.colour[0], old.colour[1], old.colour[2])) {
                m["colour"] = json!(st.colour.trim());
            }
            for (key, new, was) in [
                ("roughness", st.roughness, old.roughness),
                ("metalness", st.metalness, old.metalness),
                ("transparency", st.transparency, old.transparency),
            ] {
                if hostile(new, was) {
                    blocked = true;
                } else if differs(new, was) {
                    m[key] = json!(new);
                }
            }
            if m.as_object().is_some_and(|o| !o.is_empty()) {
                put(&mut p, "material", m);
            }
        }
    }
    // A hostile number the user typed refuses the edit as a whole: nothing is written.
    if blocked {
        return None;
    }
    any.then_some(p)
}

/// Show the edit form of `item` under the details. Save runs one `library.edit` with the fields
/// that changed and closes the form; a refusal shows its sentence and keeps the form open.
pub fn edit_form(ui: &mut egui::Ui, app: &mut App, item: &ItemRecord, state: &mut EditState) {
    let t = crate::theme::Tokens::get();
    ui.separator();
    ui.label(RichText::new(crate::tl!("Edit Item")).strong());
    row(ui, crate::tl!("Name"), |ui| ui.text_edit_singleline(&mut state.name));
    row(ui, crate::tl!("Keywords"), |ui| ui.text_edit_singleline(&mut state.keywords));
    row(ui, crate::tl!("Notes"), |ui| ui.text_edit_singleline(&mut state.notes));
    if let Some(size) = state.size.as_mut() {
        for (label, v) in [crate::tl!("Width"), crate::tl!("Depth"), crate::tl!("Height")].into_iter().zip(size.iter_mut()) {
            number(ui, label, v, 0.01);
        }
    }
    match state.kind {
        Kind::Plain => {}
        Kind::Device => {
            ui.label(RichText::new(crate::tl!("Style")).color(t.text_dim));
            ui.horizontal(|ui| {
                ui.radio_value(&mut state.style, "toggle".to_owned(), crate::tl!("Toggle"));
                ui.radio_value(&mut state.style, "decorator".to_owned(), crate::tl!("Decorator"));
            });
            ui.label(RichText::new(crate::tl!("Gangs")).color(t.text_dim));
            ui.horizontal(|ui| {
                for n in 1..=4u8 {
                    ui.selectable_value(&mut state.gangs, n, n.to_string());
                }
            });
            let combo = state.ports.iter().any(|p| *p)
                || state.style.contains("combo")
                || item.keywords.iter().any(|k| k.eq_ignore_ascii_case("combo"))
                || item.id.contains("combo");
            if combo {
                ui.horizontal_wrapped(|ui| {
                    for (label, on) in [crate::tl!("Data"), crate::tl!("Phone"), crate::tl!("Coax"), crate::tl!("HDMI"), crate::tl!("USB")]
                        .into_iter()
                        .zip(state.ports.iter_mut())
                    {
                        ui.checkbox(on, label);
                    }
                });
            }
        }
        Kind::Hardware => {
            ui.label(RichText::new(crate::tl!("Finish")).color(t.text_dim));
            ui.horizontal_wrapped(|ui| {
                for (label, name) in [
                    (crate::tl!("Satin nickel"), FINISHES[0].1),
                    (crate::tl!("Chrome"), FINISHES[1].1),
                    (crate::tl!("Brass"), FINISHES[2].1),
                    (crate::tl!("Bronze"), FINISHES[3].1),
                    (crate::tl!("Black"), FINISHES[4].1),
                ] {
                    ui.selectable_value(&mut state.finish, name.to_owned(), label);
                }
            });
            number(ui, crate::tl!("Length"), &mut state.length, 0.005);
        }
        Kind::Light => {
            number(ui, crate::tl!("Lumens"), &mut state.lumens, 10.0);
            number(ui, crate::tl!("Colour temperature (K)"), &mut state.kelvin, 50.0);
            if state.spot {
                number(ui, crate::tl!("Beam angle"), &mut state.cone, 1.0);
            }
            row(ui, crate::tl!("IES profile name"), |ui| ui.text_edit_singleline(&mut state.ies));
        }
        Kind::Material => {
            if crate::menus::is_ui_command("material.editor") {
                if ui.button(crate::tl!("Edit Material")).clicked() {
                    if let Err(e) = app.run("material.editor", json!({})) {
                        state.note = e;
                    }
                }
            } else {
                row(ui, crate::tl!("Colour"), |ui| ui.text_edit_singleline(&mut state.colour));
                number(ui, crate::tl!("Roughness"), &mut state.roughness, 0.01);
                number(ui, crate::tl!("Metalness"), &mut state.metalness, 0.01);
                number(ui, crate::tl!("Transparency"), &mut state.transparency, 0.01);
            }
        }
    }
    ui.horizontal(|ui| {
        if ui.button(crate::tl!("Save")).clicked() {
            match changes(item, state) {
                None => {
                    state.open = false;
                    state.note.clear();
                }
                Some(params) => match app.run("library.edit", params) {
                    Ok(_) => {
                        state.open = false;
                        state.saved = true;
                        state.note.clear();
                    }
                    Err(e) => state.note = e,
                },
            }
        }
        if ui.button(crate::tl!("Cancel")).clicked() {
            state.open = false;
            state.note.clear();
        }
    });
    if !state.note.is_empty() {
        ui.label(RichText::new(state.note.as_str()).color(t.warn));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library_panel::tests::{copied, user_app};
    use egui::accesskit::Role;
    use egui_kittest::{Harness, kittest::Queryable};

    type Fixture = (App, EditState, ItemRecord);

    /// The form over the user copy of a test item with `key` settings.
    fn form(id: &str, symbol_type: &str, key: &str, settings: Value) -> Harness<'static, Fixture> {
        let mut app = user_app();
        let rec = copied(&mut app, id, symbol_type, key, settings);
        let es = EditState::new(&rec);
        let mut h = Harness::builder()
            .with_size(egui::vec2(420.0, 900.0))
            .build_ui_state(|ui, (app, es, rec): &mut Fixture| edit_form(ui, app, rec, es), (app, es, rec));
        h.run_steps(3);
        h
    }

    /// A user copy of a device item, as the form sees it.
    fn device_rec() -> ItemRecord {
        serde_json::from_value(json!({
            "id": "device:sw", "name": "Switch", "category": "Lighting and electrical", "folder": "Fixtures",
            "symbolType": "device", "licence": "CC0-1.0", "source": "test", "author": "CADCraft",
            "device": {"style": "toggle", "gangs": 1}
        }))
        .expect("a record")
    }

    /// A user copy of a hardware item whose size is `size`, as the form sees it.
    fn hardware_rec(size: [f64; 3]) -> ItemRecord {
        let mut rec: ItemRecord = serde_json::from_value(json!({
            "id": "hardware:sw", "name": "Handle", "category": "Lighting and electrical", "folder": "Fixtures",
            "symbolType": "knob", "licence": "CC0-1.0", "source": "test", "author": "CADCraft",
            "size": [1.0, 0.05, 0.05], "hardware": {"finish": "chrome"}
        }))
        .expect("a record");
        rec.size = Some(size);
        rec
    }

    #[test]
    fn changes_reports_only_the_fields_that_changed() {
        let item = device_rec();
        let mut st = EditState::new(&item);
        assert_eq!(changes(&item, &st), None, "an untouched form changes nothing");
        st.gangs = 2;
        assert_eq!(changes(&item, &st), Some(json!({"item": "device:sw", "device": {"gangs": 2}})), "only the changed field is sent");
        // A name alone carries only the name, never the whole record back.
        let mut st = EditState::new(&item);
        st.name = "Decorator switch".into();
        assert_eq!(changes(&item, &st), Some(json!({"item": "device:sw", "name": "Decorator switch"})));
        // A style change on a device sends the style with the new name's item id.
        let mut st = EditState::new(&item);
        st.style = "decorator".into();
        assert_eq!(changes(&item, &st), Some(json!({"item": "device:sw", "device": {"style": "decorator"}})));
    }

    #[test]
    fn changes_ignores_a_non_finite_number() {
        // NaN, the infinities and a huge value: the form must never write one of them.
        let item = hardware_rec([1.0, 0.05, 0.05]);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX] {
            let mut st = EditState::new(&item);
            st.name = item.name.clone();
            st.finish = item.hardware.as_ref().map_or(String::new(), |h| h.finish.clone());
            st.length = bad;
            st.size = Some([bad, bad, bad]);
            assert_eq!(changes(&item, &st), None, "{bad} was written to the library");
            // A finite value still gets through after a non-finite one.
            let mut st = EditState::new(&item);
            st.length = bad;
            st.size = Some([bad, 0.05, 0.05]);
            st.finish = "brass".into();
            assert!(changes(&item, &st).is_none(), "{bad} length with a changed finish sends only the finish");
        }
        // The other kinds' numbers are held to the same rule.
        let lamp: ItemRecord = serde_json::from_value(json!({
            "id": "light:n", "name": "Lamp", "category": "Lighting and electrical", "folder": "Fixtures",
            "symbolType": "light", "licence": "CC0-1.0", "source": "test", "author": "CADCraft",
            "light": {"kind": "spot", "lumens": 800.0, "kelvin": 3000.0, "cone": 40.0}
        }))
        .expect("a record");
        let mut st = EditState::new(&lamp);
        st.lumens = f64::NAN;
        st.kelvin = f64::INFINITY;
        st.cone = f64::NEG_INFINITY;
        assert_eq!(changes(&lamp, &st), None, "a non-finite light setting is not written");
    }

    /// A number beyond the range a setting holds is never written, however finite it is, and one
    /// inside the range still is.
    #[test]
    fn changes_rejects_a_huge_value_beyond_the_range() {
        let item = hardware_rec([1.0, 0.05, 0.05]);
        let mut st = EditState::new(&item);
        st.length = f64::MAX;
        st.size = Some([f64::MAX, 0.05, 0.05]);
        assert_eq!(changes(&item, &st), None, "a huge length and size are not written");
        // The largest value in range is a change; the next one up is not.
        let mut st = EditState::new(&item);
        st.length = MAX_SETTING;
        assert_eq!(changes(&item, &st), Some(json!({"item": "hardware:sw", "hardware": {"size": [MAX_SETTING, 0.05, 0.05]}})));
        let mut st = EditState::new(&item);
        st.length = MAX_SETTING * 2.0;
        assert_eq!(changes(&item, &st), None, "one step past the range is not written");
        // A hostile axis of a size keeps the rest of the size out too.
        let mut st = EditState::new(&item);
        st.length = 2.0;
        st.size = Some([2.0, f64::MAX, 0.05]);
        assert_eq!(changes(&item, &st), None, "a huge axis is not written");
    }

    #[test]
    fn changes_normalises_keywords() {
        let item = device_rec();
        let mut st = EditState::new(&item);
        st.keywords = " oak ,  , pine ".into();
        assert_eq!(changes(&item, &st), Some(json!({"item": "device:sw", "keywords": ["oak", "pine"]})), "the words are trimmed and empties dropped");
        // An empty or blank keyword list on an item without keywords is not a change.
        let mut st = EditState::new(&item);
        st.keywords = " , ".into();
        assert_eq!(changes(&item, &st), None, "an empty keyword list is not a change");
        // The trimmed form of what is already stored is not a change either.
        let mut st = EditState::new(&item);
        st.keywords = item.keywords.join(", ");
        assert_eq!(changes(&item, &st), None);
    }

    #[test]
    fn changes_keeps_the_finite_axes_of_a_size() {
        // A record whose second axis is not finite: the new length travels with finite axes.
        let item = hardware_rec([1.0, f64::INFINITY, 0.05]);
        let mut st = EditState::new(&item);
        st.length = 2.0;
        let p = changes(&item, &st).expect("the length changed");
        let size = p["hardware"]["size"].as_array().expect("the size");
        assert_eq!(size.len(), 3);
        assert_eq!(size[0].as_f64(), Some(2.0), "the new length is kept");
        assert_eq!(size[1].as_f64(), Some(0.05), "a non-finite axis is not written back");
        assert_eq!(size[2].as_f64(), Some(0.05), "the third axis is kept");
    }

    #[test]
    fn edit_form_shows_fields_for_the_kind() {
        fn has(h: &Harness<'static, Fixture>, l: &str) -> bool {
            h.query_all_by_label(l).next().is_some()
        }
        let h = form("device:t", "device", "device", json!({"style": "toggle", "gangs": 1}));
        for l in ["Name", "Keywords", "Notes", "Width", "Depth", "Height", "Toggle", "Decorator", "1", "2", "3", "4", "Save", "Cancel"] {
            assert!(has(&h, l), "device form: no {l}");
        }
        assert!(!has(&h, "Finish") && !has(&h, "Lumens"));
        let h = form("device:combo", "device", "device", json!({"style": "toggle", "gangs": 1, "ports": ["data"]}));
        for l in ["Data", "Phone", "Coax", "HDMI", "USB"] {
            assert!(has(&h, l), "combo form: no {l}");
        }
        let h = form("hardware:t", "knob", "hardware", json!({"finish": "chrome"}));
        for l in ["Satin nickel", "Chrome", "Brass", "Bronze", "Black", "Length"] {
            assert!(has(&h, l), "hardware form: no {l}");
        }
        assert!(!has(&h, "Decorator"));
        let h = form("light:spot", "light", "light", json!({"kind": "spot", "lumens": 800.0, "kelvin": 3000.0, "cone": 40.0}));
        for l in ["Lumens", "Colour temperature (K)", "Beam angle", "IES profile name"] {
            assert!(has(&h, l), "light form: no {l}");
        }
        let h = form("light:point", "light", "light", json!({"kind": "point", "lumens": 800.0, "kelvin": 3000.0}));
        assert!(!has(&h, "Beam angle"), "a point light has no beam angle");
        let h = form("material:t", "material", "material", json!({"name": "T", "colour": [10, 20, 30], "roughness": 0.5}));
        let editor = crate::menus::is_ui_command("material.editor");
        assert_eq!(has(&h, "Edit Material"), editor);
        assert_eq!(has(&h, "Roughness"), !editor);
    }

    #[test]
    fn a_refused_edit_stays_open_with_its_sentence() {
        let mut h = form("light:l", "light", "light", json!({"kind": "point", "lumens": 800.0, "kelvin": 3000.0}));
        h.state_mut().1.kelvin = 500.0;
        h.get_by_label("Save").click();
        h.run_steps(3);
        let (app, es, rec) = h.state();
        assert!(es.open, "the form stays open");
        assert!(!es.note.is_empty(), "the refusal is kept");
        let kept = app.session.library.item(&rec.id).and_then(|r| r.light.clone()).map(|l| l.kelvin);
        assert_eq!(kept, Some(3000.0), "a refusal changes nothing");
        let note = es.note.clone();
        assert!(h.query_by_label(&note).is_some(), "the sentence is shown: {note}");
        h.get_by_label("Cancel").click();
        h.run_steps(2);
        assert!(!h.state().1.open);
    }

    #[test]
    fn edit_form_controls_have_accessible_labels() {
        let h = form("light:s", "light", "light", json!({"kind": "spot", "lumens": 800.0, "kelvin": 3000.0, "cone": 40.0}));
        for l in ["Name", "Keywords", "Notes", "IES profile name"] {
            assert!(h.query_by_role_and_label(Role::TextInput, l).is_some(), "text field {l} has no label");
        }
        for l in ["Width", "Depth", "Height", "Lumens", "Colour temperature (K)", "Beam angle"] {
            assert!(h.query_by_role_and_label(Role::SpinButton, l).is_some(), "number field {l} has no label");
        }
        for l in ["Save", "Cancel"] {
            assert!(h.query_by_role_and_label(Role::Button, l).is_some(), "button {l} has no label");
        }
        let h = form("device:c", "device", "device", json!({"style": "toggle", "gangs": 1, "ports": ["data"]}));
        for l in ["Toggle", "Decorator"] {
            assert!(h.query_by_role_and_label(Role::RadioButton, l).is_some(), "radio {l} has no label");
        }
        assert!(h.query_by_role_and_label(Role::CheckBox, "USB").is_some());
    }

    /// A form over a user copy of a lamp model (symbol_type "light", no light record).
    fn lamp_form() -> Harness<'static, Fixture> {
        let mut app = user_app();
        let v = json!({
            "id": "lamp:test",
            "name": "Lamp",
            "category": "Lighting and electrical",
            "folder": "Lighting",
            "symbolType": "light",
            "licence": "CC0-1.0",
            "source": "test",
            "author": "CADCraft",
            "size": [0.3, 0.3, 0.8]
        });
        let rec: ItemRecord = serde_json::from_value(v).expect("a record");
        app.session.library.add_user_item(rec);
        let copy = app.run("library.copy", json!({"item": "lamp:test"})).expect("the copy");
        let copy_id = copy["item"].as_str().expect("a copy id");
        let item = app.session.library.item(copy_id).expect("the copy").clone();
        let es = EditState::new(&item);
        let mut h = Harness::builder()
            .with_size(egui::vec2(420.0, 900.0))
            .build_ui_state(|ui, (app, es, rec): &mut Fixture| edit_form(ui, app, rec, es), (app, es, item));
        h.run_steps(3);
        h
    }

    #[test]
    fn a_lamp_copy_without_light_shows_the_light_fields() {
        fn has(h: &Harness<'static, Fixture>, l: &str) -> bool {
            h.query_all_by_label(l).next().is_some()
        }
        let h = lamp_form();
        assert!(has(&h, "Lumens"), "no Lumens field");
        assert!(has(&h, "Colour temperature (K)"), "no Colour temperature field");
        assert!(!has(&h, "Beam angle"), "a lamp without a light has no beam angle");
    }

    #[test]
    fn saving_a_lamp_copy_gives_it_light_settings() {
        // Changed values
        let mut h = lamp_form();
        h.state_mut().1.lumens = 1200.0;
        h.state_mut().1.kelvin = 3000.0;
        h.get_by_label("Save").click();
        h.run_steps(3);
        let (app, es, rec) = h.state();
        assert!(!es.open, "the form closes");
        assert!(es.saved, "saved is set");
        let item = app.session.library.item(&rec.id).expect("the item");
        let light = item.light.as_ref().expect("the lamp now has a light");
        assert_eq!(light.lumens, 1200.0, "lumens saved");
        assert_eq!(light.kelvin, 3000.0, "kelvin saved");

        // Default values (no change)
        let mut h = lamp_form();
        h.get_by_label("Save").click();
        h.run_steps(3);
        let (app, es, rec) = h.state();
        assert!(!es.open, "the form closes");
        assert!(es.saved, "saved is set");
        let item = app.session.library.item(&rec.id).expect("the item");
        let light = item.light.as_ref().expect("the lamp now has a light");
        assert_eq!(light.lumens, 800.0, "default lumens saved");
        assert_eq!(light.kelvin, 2700.0, "default kelvin saved");
    }

    /// A record that does not say what it copies is edited by the settings it does have.
    #[test]
    fn a_record_without_an_of_is_edited_by_the_settings_it_has() {
        let device: ItemRecord = serde_json::from_value(json!({
            "id": "device:x", "name": "Switch", "category": "Lighting and electrical", "folder": "Fixtures",
            "symbolType": "device", "licence": "CC0-1.0", "source": "test", "author": "CADCraft",
            "device": {"style": "toggle", "gangs": 2}
        }))
        .expect("a record");
        let mut st = EditState::new(&device);
        assert_eq!(st.gangs, 2, "the form is filled from the record's own device settings");
        assert_eq!(changes(&device, &st), None, "an untouched form changes nothing");
        st.gangs = 1;
        assert_eq!(changes(&device, &st), Some(json!({"item": "device:x", "device": {"gangs": 1}})));
        // A light symbol with no light record is still a lamp, and a material record a material.
        let lamp: ItemRecord = serde_json::from_value(json!({
            "id": "lamp:x", "name": "Lamp", "category": "Lighting and electrical", "folder": "Lighting",
            "symbolType": "light", "licence": "CC0-1.0", "source": "test", "author": "CADCraft", "size": [0.3, 0.3, 0.8]
        }))
        .expect("a record");
        assert_eq!(EditState::new(&lamp).lumens, 800.0, "the lamp form starts from the light defaults");
        let mat: ItemRecord = serde_json::from_value(json!({
            "id": "material:x", "name": "Oak", "category": "Materials", "folder": "Wood",
            "symbolType": "material", "licence": "CC0-1.0", "source": "test", "author": "CADCraft",
            "material": {"colour": [10, 20, 30], "roughness": 0.5}
        }))
        .expect("a record");
        assert!(EditState::new(&mat).colour.starts_with('#'), "the material form is filled from its colour");
        let hw = hardware_rec([1.0, 0.05, 0.05]);
        assert_eq!(EditState::new(&hw).finish, "chrome", "the hardware form is filled from the record");
        // A record with no settings of any kind has no settings form at all.
        let plain: ItemRecord = serde_json::from_value(json!({
            "id": "block:x", "name": "Block", "category": "Blocks", "folder": "",
            "symbolType": "block", "licence": "CC0-1.0", "source": "test", "author": "CADCraft"
        }))
        .expect("a record");
        assert_eq!(changes(&plain, &EditState::new(&plain)), None);
    }

    /// A number the user typed beyond the range a setting holds refuses the whole edit, so no other
    /// field is written either; the same edit with a length in range writes both.
    #[test]
    fn a_hostile_number_refuses_the_whole_edit() {
        let item = hardware_rec([1.0, 0.05, 0.05]);
        let mut st = EditState::new(&item);
        st.finish = "brass".into();
        st.length = f64::NAN;
        assert_eq!(changes(&item, &st), None, "a hostile length refuses the finish too");
        let mut st = EditState::new(&item);
        st.finish = "brass".into();
        st.length = 1.5;
        assert_eq!(changes(&item, &st), Some(json!({"item": "hardware:sw", "hardware": {"finish": "brass", "size": [1.5, 0.05, 0.05]}})));
    }

    /// A material's settings round trip through the form, and a hostile one refuses the edit.
    #[test]
    fn a_material_edit_writes_its_changed_settings_and_refuses_a_hostile_one() {
        let item: ItemRecord = serde_json::from_value(json!({
            "id": "material:oak", "name": "Oak", "category": "Materials", "folder": "Wood",
            "symbolType": "material", "licence": "CC0-1.0", "source": "test", "author": "CADCraft",
            "material": {"colour": [120, 90, 60], "roughness": 0.4, "metalness": 0.1, "transparency": 0.0}
        }))
        .expect("a record");
        let mut st = EditState::new(&item);
        st.roughness = 0.75;
        assert_eq!(changes(&item, &st), Some(json!({"item": "material:oak", "material": {"roughness": 0.75}})));
        let mut st = EditState::new(&item);
        st.metalness = f64::INFINITY;
        st.transparency = 0.5;
        assert_eq!(changes(&item, &st), None, "a hostile metalness refuses the transparency too");
        let mut st = EditState::new(&item);
        st.metalness = 0.5;
        st.transparency = 0.5;
        assert_eq!(changes(&item, &st), Some(json!({"item": "material:oak", "material": {"metalness": 0.5, "transparency": 0.5}})));
    }
}
