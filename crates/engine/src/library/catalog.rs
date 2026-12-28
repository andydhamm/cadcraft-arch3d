//! The library's catalogs as [`ItemRecord`]s: the built-in items (the catalogues the existing
//! commands already know), the embedded sample set, catalogs installed into the user dir, local
//! folders of `.glb` files and the user's own items.
//!
//! A catalog.json is `{"version": 1, "items": [...]}`. Each entry is read with serde into an
//! [`ItemRecord`] and checked; an entry that cannot be trusted (no licence, no source, no file, an
//! unknown category or placement, a hostile number or path) is skipped with its reason, never
//! repaired. The native file system code is behind `#[cfg(not(target_arch = "wasm32"))]`: the web
//! build has the built-in and sample items only.

use cadcraft_arch::library::{Category, ItemKind, ItemRecord, LightSettings, folder_for};
use cadcraft_doc::arch::opening_type::{DoorOperation, OpeningType, WindowOperation, type_for_style};
use cadcraft_doc::arch::{CabinetKind, Finish, FixtureKind, FrontStyle, LightKind, LightMount, OpeningKind, Placement, PlantForm};
use serde_json::Value;

/// The door styles the `door` command accepts (`crates/engine/src/cmd/arch/opening.rs`).
pub const DOOR_STYLES: [&str; 5] = ["hinged", "sliding", "pocket", "bifold", "shower"];

/// The window styles the `window` command accepts (`crates/engine/src/cmd/arch/opening.rs`).
pub const WINDOW_STYLES: [&str; 11] =
    ["single-hung", "double-hung", "slider", "casement", "picture", "bay", "box", "bow", "awning", "fixed", "hopper"];

/// The type each built-in door item carries, looked up by its style. Phase 31 gives every opening
/// item a type of its own instead of a style name that other code reads for words; the table is
/// data, so a style with no entry here is a gap in this list, not a silent default.
pub const DOOR_ITEM_TYPES: [(&str, &str); 5] =
    [("hinged", "swing"), ("sliding", "slide"), ("pocket", "pocket"), ("bifold", "bifold"), ("shower", "swing")];

/// The type each built-in window item carries, looked up by its style.
pub const WINDOW_ITEM_TYPES: [(&str, &str); 11] = [
    ("single-hung", "single-hung"),
    ("double-hung", "double-hung"),
    ("slider", "slider"),
    ("casement", "casement"),
    ("picture", "picture"),
    ("bay", "bay"),
    ("box", "box"),
    ("bow", "bow"),
    ("awning", "awning"),
    ("fixed", "fixed"),
    ("hopper", "hopper"),
];

/// The type a style is listed under, or `None` when the style has no entry. The table is a `const`
/// of static data, so the type it names outlives the call.
fn item_type(table: &'static [(&'static str, &'static str)], style: &str) -> Option<&'static str> {
    table.iter().find(|(s, _)| *s == style).map(|(_, t)| *t)
}

/// The cabinet kinds the `cabinet` command accepts, with their item names.
pub const CABINET_KINDS: [(&str, &str, CabinetKind); 3] =
    [("base", "Base cabinet", CabinetKind::Base), ("wall", "Wall cabinet", CabinetKind::Wall), ("tall", "Tall cabinet", CabinetKind::Tall)];

/// The fixture kinds the `fixture` command accepts, with their item names.
pub const FIXTURE_KINDS: [(&str, &str, FixtureKind); 23] = [
    ("sink", "Sink", FixtureKind::Sink),
    ("lavatory", "Lavatory", FixtureKind::Lavatory),
    ("toilet", "Toilet", FixtureKind::Toilet),
    ("bathtub", "Bathtub", FixtureKind::Bathtub),
    ("shower", "Shower", FixtureKind::Shower),
    ("range", "Range", FixtureKind::Range),
    ("refrigerator", "Refrigerator", FixtureKind::Refrigerator),
    ("dishwasher", "Dishwasher", FixtureKind::Dishwasher),
    ("utility-sink", "Utility sink", FixtureKind::UtilitySink),
    ("laundry-sink", "Laundry sink", FixtureKind::LaundrySink),
    ("faucet-bath", "Bath faucet", FixtureKind::FaucetBath),
    ("faucet-kitchen", "Kitchen faucet", FixtureKind::FaucetKitchen),
    ("faucet-bar", "Bar faucet", FixtureKind::FaucetBar),
    ("shower-valve", "Shower valve", FixtureKind::ShowerValve),
    ("tub-filler", "Tub filler", FixtureKind::TubFiller),
    ("water-heater", "Water heater", FixtureKind::WaterHeater),
    ("water-heater-tankless", "Tankless water heater", FixtureKind::WaterHeaterTankless),
    ("furnace", "Furnace", FixtureKind::Furnace),
    ("air-handler", "Air handler", FixtureKind::AirHandler),
    ("heat-pump", "Heat pump", FixtureKind::HeatPump),
    ("water-softener", "Water softener", FixtureKind::WaterSoftener),
    ("sump-pump", "Sump pump", FixtureKind::SumpPump),
    ("electrical-panel", "Electrical panel", FixtureKind::ElectricalPanel),
];

/// Whether the `door` command takes this style as a shower door: the style's own type says so,
/// never the style's text.
fn shower_door(style: &str, width: f64) -> bool {
    matches!(type_for_style(OpeningKind::Door, style, width), Some(OpeningType::Door(d)) if d.operation == DoorOperation::Shower)
}

/// Whether the `window` command takes this style as a picture window: the style's own type says
/// so, never the style's text.
fn picture_window(style: &str, width: f64) -> bool {
    matches!(type_for_style(OpeningKind::Window, style, width), Some(OpeningType::Window(w)) if w.operation == WindowOperation::Picture)
}

/// Most entries one catalog.json may hold.
pub const MAX_CATALOG_ITEMS: usize = 20_000;
/// Largest catalog.json (and state.json, and user item file) read.
pub const MAX_CATALOG_BYTES: usize = 16 << 20;
/// Largest item file (a .glb or an image) read.
pub const MAX_ITEM_FILE_BYTES: usize = 256 << 20;
/// Most files one local folder walk visits.
pub const MAX_LOCAL_FILES: usize = 20_000;
/// Deepest folder a local walk descends into.
pub const MAX_LOCAL_DEPTH: usize = 32;
/// Most installed catalogs read.
pub const MAX_INSTALLED: usize = 256;
/// Most user item files read.
pub const MAX_USER_FILES: usize = 10_000;
/// Longest id, name, folder, style, keyword or licence (characters).
const MAX_SHORT: usize = 256;
/// Longest source, author, attribution or notes (characters).
const MAX_LONG: usize = 4096;
/// Most keywords one entry may carry.
const MAX_KEYWORDS: usize = 64;
/// Largest size, elevation or cut-out (m).
const MAX_METRES: f64 = 1000.0;

/// The licence, source and author of every built-in item.
const BUILTIN_LICENCE: &str = "CC0-1.0";
const BUILTIN_SOURCE: &str = "built in";
const BUILTIN_AUTHOR: &str = "CADCraft";

/// An entry a catalog did not take, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// The entry's file (its id when it names none).
    pub file: String,
    pub reason: String,
}

impl Skipped {
    pub fn new(file: impl Into<String>, reason: impl Into<String>) -> Self {
        Skipped { file: file.into(), reason: reason.into() }
    }

    /// `{"file", "reason"}`.
    pub fn json(&self) -> Value {
        serde_json::json!({ "file": self.file, "reason": self.reason })
    }
}

/// What `library.install` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// `installed:<name>`.
    pub catalog: String,
    /// The entries it took.
    pub items: usize,
    /// The licence counts of the entries it took.
    pub licences: std::collections::BTreeMap<String, usize>,
    /// The package's catalog version.
    pub version: u64,
    pub skipped: Vec<Skipped>,
}

/// Options for a local folder catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalOptions {
    pub category: Category,
    pub folder: Option<String>,
    pub symbol_type: Option<String>,
    pub placement: Option<String>,
    pub dedupe: bool,
    pub redistributable: bool,
}

impl Default for LocalOptions {
    fn default() -> Self {
        Self { category: Category::Furniture, folder: None, symbol_type: None, placement: None, dedupe: false, redistributable: true }
    }
}

pub(crate) fn local_categories_list() -> String {
    Category::ALL.iter().filter(|c| **c != Category::User).map(|c| c.name()).collect::<Vec<_>>().join(", ")
}

/// `folder_for`, and for a compound symbol type such as `chair/stool` the folder of its first
/// part that has one.
pub fn default_folder(category: &str, symbol_type: &str) -> String {
    let folder = folder_for(category, symbol_type);
    if folder == "Other"
        && let Some(f) = symbol_type.split('/').map(|t| folder_for(category, t.trim())).find(|f| *f != "Other")
    {
        return f.to_string();
    }
    folder.to_string()
}

pub(crate) fn content_key(bytes: &[u8]) -> (u64, usize) {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    let len = bytes.len();
    for b in len.to_le_bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    (hash, len)
}

fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

pub(crate) fn builtin(
    id: String,
    name: String,
    category: Category,
    folder: &str,
    kind: ItemKind,
    symbol_type: &str,
    keywords: &[&str],
) -> ItemRecord {
    ItemRecord {
        id,
        name,
        category: category.name().to_string(),
        folder: folder.to_string(),
        kind,
        symbol_type: symbol_type.to_string(),
        keywords: keywords.iter().map(|k| (*k).to_string()).collect(),
        source: BUILTIN_SOURCE.to_string(),
        licence: BUILTIN_LICENCE.to_string(),
        author: BUILTIN_AUTHOR.to_string(),
        catalog: "builtin".to_string(),
        read_only: true,
        redistributable: cadcraft_arch::library::redistributable(BUILTIN_LICENCE),
        ..Default::default()
    }
}

fn form_words(form: PlantForm) -> [&'static str; 2] {
    match form {
        PlantForm::DeciduousTree => ["tree", "deciduous"],
        PlantForm::EvergreenTree => ["tree", "evergreen"],
        PlantForm::Shrub => ["shrub", "bush"],
        PlantForm::GroundCover => ["ground cover", "groundcover"],
    }
}

fn mount_name(m: LightMount) -> &'static str {
    match m {
        LightMount::Ceiling => Placement::Ceiling.name(),
        LightMount::Wall => Placement::Wall.name(),
        LightMount::Floor => Placement::Floor.name(),
    }
}

fn positive(v: f64) -> Option<f64> {
    (v.is_finite() && v > 0.0).then_some(v)
}

/// The light settings a built-in light fixture carries in the library.
fn light_settings(t: &cadcraft_arch::light::FixtureType) -> LightSettings {
    let spot = matches!(t.kind, LightKind::Spot);
    let mut settings =
        LightSettings { kind: if spot { "spot".to_string() } else { "point".to_string() }, lumens: t.lumens, kelvin: t.kelvin, ..Default::default() };
    if spot {
        settings.cone = Some(t.cone);
        settings.falloff = Some(t.falloff);
    }
    settings
}

/// Every built-in item: the doors and windows, plants, light fixtures, finishes, cabinets,
/// fixtures, front styles and backdrops the existing commands already offer.
pub fn builtin_items() -> Vec<ItemRecord> {
    let mut v = Vec::new();
    for style in DOOR_STYLES {
        let mut r = builtin(
            format!("door:{style}"),
            format!("{} door", capitalised(style)),
            Category::DoorsAndWindows,
            "Doors",
            ItemKind::Door,
            "door",
            &["door", style],
        );
        r.style = Some(style.to_string());
        r.door_type = item_type(&DOOR_ITEM_TYPES, style).map(str::to_string);
        r.mark = Some(style.to_string());
        r.size = Some(if shower_door(style, 0.9) { [0.7, 0.01, 1.9] } else { [0.9, 0.2, 2.1] });
        v.push(r);
    }
    for style in WINDOW_STYLES {
        let mut r = builtin(
            format!("window:{style}"),
            format!("{} window", capitalised(style)),
            Category::DoorsAndWindows,
            "Windows",
            ItemKind::Window,
            "window",
            &["window", style],
        );
        r.style = Some(style.to_string());
        r.window_type = item_type(&WINDOW_ITEM_TYPES, style).map(str::to_string);
        // A picture window is the wide one: its size tells it from a fixed window.
        r.size = Some(if picture_window(style, 1.2) { [1.8, 0.2, 1.2] } else { [1.2, 0.2, 1.2] });
        v.push(r);
    }
    for sp in cadcraft_arch::plant::catalogue() {
        let words = form_words(sp.form);
        let mut r = builtin(
            format!("plant:{}", sp.name),
            sp.name.clone(),
            Category::Plants,
            folder_for(Category::Plants.name(), "plant"),
            ItemKind::Plant,
            "plant",
            &["plant", words[0], words[1]],
        );
        if let (Some(spread), Some(height)) = (positive(sp.mature_spread), positive(sp.mature_height)) {
            r.size = Some([spread, spread, height]);
        }
        v.push(r);
    }
    for t in cadcraft_arch::light::catalogue() {
        let mut r = builtin(
            format!("lightfixture:{}", t.name),
            t.name.to_string(),
            Category::LightingAndElectrical,
            folder_for(Category::LightingAndElectrical.name(), "light"),
            ItemKind::LightFixture,
            "light",
            &["light", "fixture"],
        );
        r.placement = Some(mount_name(t.mount).to_string());
        r.light = Some(light_settings(&t));
        v.push(r);
    }
    for f in Finish::ALL {
        let uses: &[&str] = match f {
            Finish::Siding | Finish::Brick => &["finish", "wall"],
            Finish::Shingles => &["finish", "roof"],
            Finish::Wood => &["finish", "wall", "roof", "floor"],
            Finish::Concrete => &["finish", "wall", "floor"],
            Finish::Tile => &["finish", "wall", "floor"],
            Finish::Carpet => &["finish", "floor"],
            Finish::Drywall => &["finish", "wall", "ceiling"],
            Finish::Plaster => &["finish", "ceiling"],
        };
        v.push(builtin(format!("finish:{}", f.name()), capitalised(f.name()), Category::Materials, "Finishes", ItemKind::Finish, "finish", uses));
    }
    for (kind, name, k) in CABINET_KINDS {
        let c = cadcraft_arch::casework::cabinet_defaults(k);
        let mut r = builtin(
            format!("cabinet:{kind}"),
            name.to_string(),
            Category::CabinetParts,
            "Cabinets",
            ItemKind::Cabinet,
            "cabinet",
            &["cabinet", kind],
        );
        r.size = Some([c.width, c.depth, c.height]);
        r.elevation = positive(c.elevation);
        v.push(r);
    }
    for (kind, name, k) in FIXTURE_KINDS {
        let f = cadcraft_arch::casework::fixture_defaults(k);
        let folder = match k {
            FixtureKind::WaterHeater
            | FixtureKind::WaterHeaterTankless
            | FixtureKind::Furnace
            | FixtureKind::AirHandler
            | FixtureKind::HeatPump
            | FixtureKind::WaterSoftener
            | FixtureKind::SumpPump
            | FixtureKind::ElectricalPanel => "Mechanical",
            FixtureKind::UtilitySink
            | FixtureKind::LaundrySink
            | FixtureKind::FaucetBath
            | FixtureKind::FaucetKitchen
            | FixtureKind::FaucetBar
            | FixtureKind::ShowerValve
            | FixtureKind::TubFiller => "Plumbing",
            _ => "Parametric",
        };
        let mut r = builtin(
            format!("fixture:{kind}"),
            name.to_string(),
            Category::AppliancesAndPlumbing,
            folder,
            ItemKind::Fixture,
            kind,
            &["fixture", kind],
        );
        r.size = Some([f.width, f.depth, f.height]);
        r.elevation = positive(f.elevation);
        v.push(r);
    }
    for (id, name, size, words) in [
        ("appliance:microwave-drawer", "Microwave drawer", [0.762, 0.6, 0.381], ["appliance", "face", "microwave drawer"]),
        ("appliance:wall-oven", "Wall oven", [0.762, 0.6, 0.737], ["appliance", "face", "oven"]),
        ("appliance:warming-drawer", "Warming drawer", [0.762, 0.6, 0.254], ["appliance", "face", "warming drawer"]),
    ] {
        let mut r = builtin(
            id.to_string(),
            name.to_string(),
            Category::AppliancesAndPlumbing,
            "Built-in appliances",
            ItemKind::FaceAppliance,
            "appliance",
            &words,
        );
        r.placement = Some("in-cabinet".to_string());
        r.size = Some(size);
        v.push(r);
    }
    for part in ["door", "drawer"] {
        for style in FrontStyle::ALL {
            let mut r = builtin(
                format!("frontstyle:{part}-{}", style.name()),
                format!("{} {part}", capitalised(style.name())),
                Category::CabinetParts,
                "Front styles",
                ItemKind::FrontStyle,
                "front",
                &["front", part, style.name()],
            );
            r.style = Some(style.name().to_string());
            v.push(r);
        }
    }
    for (id, name) in [("colour", "Colour"), ("gradient", "Gradient")] {
        v.push(builtin(
            format!("backdrop:{id}"),
            name.to_string(),
            Category::Backdrops,
            folder_for(Category::Backdrops.name(), "backdrop"),
            ItemKind::Backdrop,
            "backdrop",
            &["backdrop", "background", id],
        ));
    }
    for (id, name) in cadcraft_arch::molding_profile::BUILTIN {
        let Some(profile) = cadcraft_arch::molding_profile::builtin_profile(id) else { continue };
        let (w, h) = profile_extent(&profile.points);
        let word = match id {
            "molding:base" => "base",
            "molding:shoe" => "shoe",
            "molding:crown" => "crown",
            "molding:chair-rail" => "chair rail",
            _ => "casing",
        };
        let mut r =
            builtin(id.to_string(), name.to_string(), Category::CabinetParts, "Moldings", ItemKind::Molding, "molding", &["molding", "trim", word]);
        r.size = Some([w, 1.0, h]);
        r.profile = Some(profile.points);
        v.push(r);
    }
    v.extend(super::builtin_materials::items());
    v.extend(super::builtin_devices::items());
    v.extend(super::builtin_hardware::items());
    v
}

/// Width and height of a profile's bounding box.
fn profile_extent(points: &[[f64; 2]]) -> (f64, f64) {
    let max = |i: usize| points.iter().map(|p| p[i]).fold(0.0_f64, f64::max);
    (max(0), max(1))
}

/// A record with a `profile` must carry a valid one (never repaired).
fn check_profile(r: &ItemRecord) -> Result<(), String> {
    match &r.profile {
        Some(p) => cadcraft_arch::molding_profile::validate_profile(p).map_err(|e| format!("the profile is invalid: {e}")),
        None => Ok(()),
    }
}

/// The metadata and entries in a catalog file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogData {
    pub version: u64,
    pub name: Option<String>,
    pub source: Option<String>,
    pub licence: Option<String>,
    pub items: Vec<Value>,
}

/// The entries of a catalog.json: `{"version": 1, "items": [...]}` with at most
/// [`MAX_CATALOG_ITEMS`] entries. Anything else is refused. A missing `version` is treated as 1,
/// matching the old package format.
pub fn catalog_data(bytes: &[u8]) -> Result<CatalogData, String> {
    if bytes.len() > MAX_CATALOG_BYTES {
        return Err(format!("catalog.json is larger than {} MiB", MAX_CATALOG_BYTES >> 20));
    }
    let v: Value = serde_json::from_slice(bytes).map_err(|e| format!("catalog.json is not valid JSON: {e}"))?;
    let Some(obj) = v.as_object() else { return Err("catalog.json must be an object".into()) };
    let version = if let Some(version) = obj.get("version") {
        let some = version
            .as_u64()
            .or_else(|| version.as_i64().and_then(|i| i.try_into().ok()))
            .ok_or_else(|| "catalog.json's \"version\" must be a whole number, such as 1".to_string())?;
        if some != 1 {
            return Err("catalog.json must have \"version\": 1".into());
        }
        some
    } else {
        1
    };
    let name = match obj.get("name") {
        Some(Value::Null) | None => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Err("catalog.json's \"name\" must be a string".into()),
    };
    let source = match obj.get("source") {
        Some(Value::Null) | None => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Err("catalog.json's \"source\" must be a string".into()),
    };
    let licence = match obj.get("licence") {
        Some(Value::Null) | None => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Err("catalog.json's \"licence\" must be a string".into()),
    };
    let Some(items) = obj.get("items").and_then(Value::as_array) else { return Err("catalog.json must have an \"items\" list".into()) };
    if items.len() > MAX_CATALOG_ITEMS {
        return Err(format!("catalog.json has more than {MAX_CATALOG_ITEMS} items"));
    }
    Ok(CatalogData { version, name, source, licence, items: items.clone() })
}

pub fn catalog_entries(bytes: &[u8]) -> Result<Vec<Value>, String> {
    Ok(catalog_data(bytes)?.items)
}

/// What a skipped entry is called: its file, else its id, else its position.
pub fn entry_label(v: &Value, index: usize) -> String {
    let named = |k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| s.chars().take(MAX_SHORT).collect::<String>());
    named("file").or_else(|| named("id")).unwrap_or_else(|| format!("item {}", index + 1))
}

fn short(what: &str, s: &str, required: bool) -> Result<(), String> {
    if required && s.trim().is_empty() {
        return Err(format!("no {what}"));
    }
    if s.chars().count() > MAX_SHORT {
        return Err(format!("the {what} is longer than {MAX_SHORT} characters"));
    }
    if s.chars().any(char::is_control) {
        return Err(format!("the {what} has control characters"));
    }
    Ok(())
}

fn long(what: &str, s: &str) -> Result<(), String> {
    if s.chars().count() > MAX_LONG {
        return Err(format!("the {what} is longer than {MAX_LONG} characters"));
    }
    Ok(())
}

fn metres(what: &str, v: f64, zero_ok: bool) -> Result<(), String> {
    let ok = v.is_finite() && v.abs() <= MAX_METRES && (v > 0.0 || (zero_ok && v >= 0.0));
    if ok { Ok(()) } else { Err(format!("the {what} {v} is out of range")) }
}

/// Whether `file` is a plain relative path inside its catalog's folder: `/`-separated names, none
/// empty, `.` or `..` or starting with `.`, no drive or backslash, no control characters.
pub fn safe_relative(file: &str) -> bool {
    !file.is_empty()
        && file.chars().count() <= MAX_SHORT
        && !file.contains('\\')
        && !file.contains(':')
        && file.split('/').all(|c| !c.is_empty() && !c.starts_with('.') && !c.chars().any(char::is_control))
}

/// The lower-case extension of a file name.
fn extension(file: &str) -> String {
    file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// Ids the generated catalogs own: a catalog.json may not use them.
const RESERVED_PREFIXES: [&str; 2] = ["local:", "user:"];

/// One catalog.json entry as an item of `catalog`, checked: the kind follows the file (a `.glb` is
/// a symbol, an image a material or a backdrop by category), the folder defaults to
/// [`default_folder`], the tags come from state.json (any in the entry are dropped).
pub fn entry_record(v: &Value, catalog: &str) -> Result<ItemRecord, String> {
    entry_record_with_defaults(v, catalog, None, None)
}

pub fn entry_record_with_defaults(v: &Value, catalog: &str, top_licence: Option<&str>, top_source: Option<&str>) -> Result<ItemRecord, String> {
    if !v.is_object() {
        return Err("the entry is not an object".into());
    }
    // A settings block must be an object: a list, a number or a string is refused, never defaulted
    // (a derived struct reads a sequence as its fields, so `[]` would otherwise pass).
    for key in ["device", "hardware", "light"] {
        if let Some(block) = v.get(key).filter(|b| !b.is_null())
            && !block.is_object()
        {
            return Err(format!("`{key}` must be an object of settings"));
        }
    }
    let mut r: ItemRecord = serde_json::from_value(v.clone()).map_err(|e| format!("the entry is unreadable: {e}"))?;
    // A `light` without `lumens` is the lamp model's source geometry, not light settings.
    if v.get("light").and_then(|light| light.get("lumens")).and_then(Value::as_f64).is_none() {
        r.light = None;
    }
    short("id", &r.id, true)?;
    if r.id.trim() != r.id {
        return Err("the id starts or ends with a space".into());
    }
    if let Some(p) = RESERVED_PREFIXES.iter().find(|p| r.id.starts_with(**p)) {
        return Err(format!("ids starting with `{p}` are reserved"));
    }
    short("name", &r.name, true)?;
    match Category::parse(&r.category) {
        None => return Err(format!("unknown category `{}`", r.category.chars().take(MAX_SHORT).collect::<String>())),
        Some(Category::User) => return Err("only your own items go in the User catalog".into()),
        Some(_) => {}
    }
    if r.licence.trim().is_empty() {
        if let Some(l) = top_licence.filter(|s| !s.trim().is_empty()) {
            r.licence = l.to_string();
        }
    }
    if r.source.trim().is_empty() {
        if let Some(s) = top_source.filter(|t| !t.trim().is_empty()) {
            r.source = s.to_string();
        }
    }
    short("licence", &r.licence, true)?;
    if r.source.trim().is_empty() {
        return Err("no source".into());
    }
    long("source", &r.source)?;
    long("author", &r.author)?;
    long("attribution", &r.attribution)?;
    long("notes", &r.notes)?;
    short("folder", &r.folder, false)?;
    short("symbol type", &r.symbol_type, false)?;
    if let Some(s) = &r.style {
        short("style", s, false)?;
    }
    if r.keywords.len() > MAX_KEYWORDS {
        return Err(format!("more than {MAX_KEYWORDS} keywords"));
    }
    for k in &r.keywords {
        short("keyword", k, false)?;
    }
    if let Some(p) = &r.placement
        && Placement::parse(p).is_none()
    {
        return Err(format!("unknown placement `{}`", p.chars().take(MAX_SHORT).collect::<String>()));
    }
    if let Some(size) = r.size {
        for v in size {
            metres("size", v, false)?;
        }
    }
    if let Some(e) = r.elevation {
        metres("elevation", e, true)?;
    }
    if let Some(c) = r.cutout {
        for v in c {
            metres("cut-out", v, false)?;
        }
    }
    check_profile(&r)?;
    let file = r.file.clone().unwrap_or_default();
    if file.is_empty() {
        return Err("no file".into());
    }
    if !safe_relative(&file) {
        return Err("the file must be a plain relative path inside the catalog's folder".into());
    }
    if let Some(normal) = r.normal_map.as_deref() {
        if normal.trim().is_empty() {
            return Err("the normal map is empty".into());
        }
        if !safe_relative(normal) {
            return Err("the normal map must be a plain relative path inside the catalog's folder".into());
        }
        match extension(normal).as_str() {
            "png" | "jpg" | "jpeg" => {}
            ext => return Err(format!("unsupported normal map type `.{}`", ext.chars().take(16).collect::<String>())),
        }
    }
    for (kind, map) in r.maps.entries() {
        let Some(map) = map else { continue };
        if !safe_relative(map) {
            return Err(format!("`{kind}` must be a plain relative path inside the catalog's folder"));
        }
        if !matches!(extension(map).as_str(), "png" | "jpg" | "jpeg") {
            return Err(format!("`{kind}` must be a PNG or JPEG image"));
        }
    }
    r.kind = match (extension(&file).as_str(), Category::parse(&r.category)) {
        ("glb", _) => ItemKind::Symbol,
        ("png" | "jpg" | "jpeg", Some(Category::Materials)) => ItemKind::Material,
        ("png" | "jpg" | "jpeg", Some(Category::Backdrops)) => ItemKind::Backdrop,
        ("png" | "jpg" | "jpeg", _) => return Err("an image item belongs in Materials or Backdrops".into()),
        ("hdr", Some(Category::Backdrops)) => ItemKind::Backdrop,
        ("hdr", _) => return Err("an HDR item belongs in Backdrops".into()),
        (ext, _) => return Err(format!("unsupported file type `.{}`", ext.chars().take(16).collect::<String>())),
    };
    if r.folder.is_empty() {
        r.folder = default_folder(&r.category, &r.symbol_type);
    }
    r.tags.clear();
    r.catalog = catalog.to_string();
    r.read_only = true;
    r.redistributable = cadcraft_arch::library::redistributable(&r.licence);
    Ok(r)
}

/// The sample set's items (catalog `sample`): the entries of its catalog.json whose files the set
/// holds.
pub fn sample_items(files: &[(&str, &[u8])]) -> Vec<ItemRecord> {
    let Some((_, bytes)) = files.iter().find(|(name, _)| *name == "catalog.json") else {
        log::warn!("library: the sample set has no catalog.json");
        return Vec::new();
    };
    let entries = match catalog_entries(bytes) {
        Ok(e) => e,
        Err(e) => {
            log::warn!("library: the sample catalog: {e}");
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    for (i, v) in entries.iter().enumerate() {
        match entry_record(v, "sample") {
            Ok(r) if files.iter().any(|(name, _)| Some(*name) == r.file.as_deref()) => out.push(r),
            Ok(_) => log::warn!("library: sample {}: the file is not in the set", entry_label(v, i)),
            Err(e) => log::warn!("library: sample {}: {e}", entry_label(v, i)),
        }
    }
    out
}

/// A user item file (`user/<slug>.json` = `{"record": ItemRecord, ...}`) as an item of catalog
/// `user`, editable.
pub fn user_record(v: &Value) -> Result<ItemRecord, String> {
    let rec = v.get("record").ok_or("no \"record\"")?;
    let mut r: ItemRecord = serde_json::from_value(rec.clone()).map_err(|e| format!("the record is unreadable: {e}"))?;
    short("id", &r.id, true)?;
    short("name", &r.name, true)?;
    check_profile(&r)?;
    r.tags.clear();
    r.catalog = "user".to_string();
    r.read_only = false;
    r.redistributable = cadcraft_arch::library::redistributable(&r.licence);
    Ok(r)
}

/// The installed catalog name for a folder name: every character outside `[A-Za-z0-9._-]` becomes
/// `-` and leading dots go (a dot-name is the installer's own scratch folder).
pub fn sanitised_name(name: &str) -> Result<String, String> {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '-' }).collect();
    let s = s.trim_start_matches('.').to_string();
    if s.is_empty() {
        return Err("the catalog folder's name has no usable characters".into());
    }
    if s.chars().count() > 64 {
        return Err("the catalog folder's name is longer than 64 characters".into());
    }
    if cadcraft_doc::arch::awkward_name(&s) {
        return Err(format!("`{s}` cannot be a catalog's name: some systems have another use for it"));
    }
    Ok(s)
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::{
        Category, Installed, ItemKind, ItemRecord, LocalOptions, MAX_CATALOG_BYTES, MAX_INSTALLED, MAX_ITEM_FILE_BYTES, MAX_LOCAL_DEPTH,
        MAX_LOCAL_FILES, MAX_SHORT, MAX_USER_FILES, Placement, Skipped, Value, catalog_data, content_key, default_folder, entry_label,
        entry_record_with_defaults, extension, sanitised_name, user_record,
    };
    use crate::capped_read::read_capped;
    use crate::library::LibraryIo;
    use crate::library::file_index::{FileFacts, FileIndex};
    use crate::library::packs::PACK_FILE;
    use cadcraft_doc::arch::PlanPack;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Unique scratch names within this process.
    static SEQ: AtomicU64 = AtomicU64::new(0);

    /// The names in `dir`, sorted, with whether each is a real folder or a regular file (symlinks
    /// are neither: they are not followed).
    fn listing(dir: &Path) -> std::io::Result<Vec<(String, bool, bool)>> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                out.push((String::new(), false, false));
                continue;
            };
            let ft = entry.file_type()?;
            out.push((name, ft.is_dir(), ft.is_file()));
        }
        out.sort();
        Ok(out)
    }

    /// Whether `path` is a regular file (not a symlink).
    fn regular_file(path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
    }

    /// `relative` (a [`safe_relative`] path) under `dir`.
    pub fn join_relative(dir: &Path, relative: &str) -> PathBuf {
        relative.split('/').fold(dir.to_path_buf(), |p, c| p.join(c))
    }

    /// Where each catalog installed in `<user dir>/installed/` came from, by name: its `pack.json`, for those that have
    /// one that can be used.
    pub fn installed_origins(user_dir: &Path) -> std::collections::BTreeMap<String, PackOrigin> {
        let root = user_dir.join("installed");
        let names = listing(&root).unwrap_or_default().into_iter().filter(|(n, d, _)| *d && !n.is_empty() && !n.starts_with('.'));
        names.take(MAX_INSTALLED).filter_map(|(name, _, _)| origin_in(&root.join(&name), &name).map(|origin| (name, origin))).collect()
    }

    /// Where the catalog `name` in the folder `dir` came from, when its `pack.json` can be used.
    fn origin_in(dir: &Path, name: &str) -> Option<PackOrigin> {
        let bytes = read_capped(&dir.join(PACK_FILE), MAX_CATALOG_BYTES).ok()?;
        let origin: PackOrigin = serde_json::from_slice(&bytes).ok()?;
        (origin.pack.name == name && origin.pack.check().is_ok()).then_some(origin)
    }

    /// The items of every catalog installed in `<user dir>/installed/`, by folder name. Entries
    /// whose file is missing are dropped. The .glb files were read when they were installed, so
    /// they are not read again here. The catalog.json's top-level licence and source fill the
    /// entries that have none of their own.
    pub fn installed_items(user_dir: &Path) -> Vec<ItemRecord> {
        let root = user_dir.join("installed");
        let Ok(names) = listing(&root) else { return Vec::new() };
        let mut out = Vec::new();
        for (name, _, _) in names.into_iter().filter(|(n, d, _)| *d && !n.is_empty() && !n.starts_with('.')).take(MAX_INSTALLED) {
            let dir = root.join(&name);
            let catalog = format!("installed:{name}");
            let info = match read_capped(&dir.join("catalog.json"), MAX_CATALOG_BYTES).map_err(|e| e.to_string()).and_then(|b| catalog_data(&b)) {
                Ok(d) => d,
                Err(e) => {
                    log::warn!("library: {catalog}: {e}");
                    continue;
                }
            };
            for (i, v) in info.items.iter().enumerate() {
                match entry_record_with_defaults(v, &catalog, info.licence.as_deref(), info.source.as_deref()) {
                    Ok(r) if r.file.as_deref().is_some_and(|f| regular_file(&join_relative(&dir, f))) => out.push(r),
                    Ok(_) => log::warn!("library: {catalog} {}: the file is missing", entry_label(v, i)),
                    Err(e) => log::warn!("library: {catalog} {}: {e}", entry_label(v, i)),
                }
            }
        }
        out
    }

    /// The user's items, `<user dir>/user/*.json`, sorted by file name.
    pub fn user_items(user_dir: &Path) -> Vec<ItemRecord> {
        let root = user_dir.join("user");
        let Ok(names) = listing(&root) else { return Vec::new() };
        let mut out = Vec::new();
        for (name, _, _) in names.into_iter().filter(|(n, _, f)| *f && n.ends_with(".json")).take(MAX_USER_FILES) {
            let parsed = read_capped(&root.join(&name), MAX_CATALOG_BYTES)
                .map_err(|e| e.to_string())
                .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()))
                .and_then(|v| user_record(&v));
            match parsed {
                Ok(r) => out.push(r),
                Err(e) => log::warn!("library: user item {name}: {e}"),
            }
        }
        out
    }

    /// The bytes of a catalog file, at most [`MAX_ITEM_FILE_BYTES`].
    pub fn read_item_file(path: &Path) -> Result<Vec<u8>, String> {
        read_capped(path, MAX_ITEM_FILE_BYTES).map_err(|e| cannot_read(path, &e))
    }

    fn cannot_read(path: &Path, e: &std::io::Error) -> String {
        format!("cannot read {}: {e}", path.display())
    }

    /// Where an installed catalog came from (`pack.json`).
    #[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
    pub struct PackOrigin {
        #[serde(flatten)]
        pub pack: PlanPack,
        /// It was downloaded from there and checked. Otherwise whoever installed it from a folder said so.
        #[serde(default)]
        pub downloaded: bool,
    }

    /// How [`install`] goes about it.
    pub struct InstallHow<'a> {
        /// The catalog that has the id given first, when it is another than the one given second.
        pub taken: &'a dyn Fn(&str, &str) -> Option<String>,
        /// Where the catalog came from, to be remembered with it.
        pub origin: Option<&'a PlanPack>,
        /// Whether it was downloaded from there. Otherwise that is only what whoever installs it says.
        pub downloaded: bool,
        /// The name the catalog must have.
        pub name: Option<&'a str>,
        /// Told how many entries of how many were read; `false` stops the install, which then leaves nothing.
        pub go_on: &'a dyn Fn(usize, usize) -> bool,
        /// Asked in the last moment whether the catalog that has the name now may go: where it was downloaded from, when it
        /// was. The error is why not.
        pub replace: &'a dyn Fn(Option<&PlanPack>) -> Result<(), String>,
    }

    /// What a stopped [`install`] says.
    pub const INSTALL_STOPPED: &str = "the install was stopped";

    /// What a file of a catalog is read as.
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum ReadAs {
        Model,
        Sky,
        Picture,
    }

    /// The files of a catalog on their way into the library: each is read and checked once, however many entries name it,
    /// and written at once, so that only one is in memory.
    struct Copier<'a> {
        io: &'a LibraryIo,
        from: &'a Path,
        to: &'a Path,
        read: std::collections::BTreeMap<(String, ReadAs), Result<(), String>>,
    }

    impl Copier<'_> {
        fn take(&mut self, file: &str, what: ReadAs) -> Result<(), String> {
            let key = (file.to_string(), what);
            if let Some(known) = self.read.get(&key) {
                return known.clone();
            }
            let done = self.copy(file, what);
            self.read.insert(key, done.clone());
            done
        }

        fn copy(&self, file: &str, what: ReadAs) -> Result<(), String> {
            let data = read_item_file(&join_relative(self.from, file))?;
            match what {
                ReadAs::Model => {
                    let mesh = (self.io.read_glb)(&data)?;
                    if mesh.triangles() > cadcraft_doc::arch::MAX_SYMBOL_TRIANGLES {
                        return Err(format!("more than {} triangles", cadcraft_doc::arch::MAX_SYMBOL_TRIANGLES));
                    }
                }
                ReadAs::Sky => {
                    cadcraft_arch::hdr::read_hdr(&data).map_err(|e| format!("`{file}` is not a valid HDR image: {e}"))?;
                }
                ReadAs::Picture => drop((self.io.read_image)(&data, 1024)?),
            }
            let path = join_relative(self.to, file);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("cannot make {}: {e}", parent.display()))?;
            }
            std::fs::write(&path, data).map_err(|e| format!("cannot write {}: {e}", path.display()))
        }
    }

    /// A folder that goes again unless it was put in its place.
    struct Staging(PathBuf);

    impl Drop for Staging {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The folder in `root` that is the catalog `name` on some system: of that name, or of one that differs by case alone.
    fn folder_of(root: &Path, name: &str) -> Option<String> {
        let names = listing(root).unwrap_or_default();
        let mut same = names.into_iter().map(|(n, _, _)| n).filter(|n| n.eq_ignore_ascii_case(name)).collect::<Vec<_>>();
        same.sort_by_key(|n| n != name);
        same.into_iter().next()
    }

    /// Install the catalog in folder `from` into `<user dir>/installed/<name>/`, replacing an
    /// earlier install of that name. Each entry is
    /// checked as [`entry_record`] does, its file must be a regular file in the folder, and a .glb
    /// must pass `read_glb` (an image `read_image`); the rest are skipped with their reasons. The
    /// copy is written to a scratch folder first and swapped in by renames.
    pub fn install(io: &LibraryIo, user_dir: &Path, from: &Path, how: &InstallHow) -> Result<Installed, String> {
        let meta = std::fs::metadata(from).map_err(|e| format!("cannot open {}: {e}", from.display()))?;
        if !meta.is_dir() {
            return Err(format!("{} is not a folder", from.display()));
        }
        let from = std::fs::canonicalize(from).map_err(|e| format!("cannot open {}: {e}", from.display()))?;
        let folder_name = from.file_name().and_then(|n| n.to_str()).ok_or("the catalog folder has no usable name")?;
        let catalog_bytes = read_capped(&from.join("catalog.json"), MAX_CATALOG_BYTES).map_err(|e| format!("cannot read catalog.json: {e}"))?;
        let mut info = catalog_data(&catalog_bytes)?;
        drop(catalog_bytes);
        let name = info.name.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(folder_name);
        let name = sanitised_name(name)?;
        if let Some(wanted) = how.name.filter(|w| *w != name) {
            return Err(format!("the file holds the catalog `{name}`, not `{wanted}`"));
        }
        let catalog = format!("installed:{name}");
        let entries = std::mem::take(&mut info.items);

        let root = user_dir.join("installed");
        std::fs::create_dir_all(&root).map_err(|e| format!("cannot make {}: {e}", root.display()))?;
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let staging = Staging(root.join(format!(".{name}.partial-{}-{seq}", std::process::id())));
        let _ = std::fs::remove_dir_all(&staging.0);
        std::fs::create_dir(&staging.0).map_err(|e| format!("cannot make {}: {e}", staging.0.display()))?;
        let mut copier = Copier { io, from: &from, to: &staging.0, read: Default::default() };

        let mut skipped = Vec::new();
        let mut accepted: Vec<Value> = Vec::new();
        // The files the accepted entries need; those of the others go again.
        let mut needed: BTreeSet<String> = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut licences = std::collections::BTreeMap::<String, usize>::new();
        let of = entries.len();
        for (i, v) in entries.into_iter().enumerate() {
            if !(how.go_on)(i, of) {
                return Err(INSTALL_STOPPED.into());
            }
            let checked = entry_record_with_defaults(&v, &catalog, info.licence.as_deref(), info.source.as_deref()).and_then(|r| {
                if let Some(other) = (how.taken)(&r.id, &catalog) {
                    let other = other.strip_prefix("installed:").map(|n| format!(", in your catalog `{n}`")).unwrap_or_default();
                    return Err(format!("the id `{}` is already in the library{other}", r.id));
                }
                if !ids.insert(r.id.clone()) {
                    return Err(format!("the id `{}` is already in the library", r.id));
                }
                let file = r.file.clone().unwrap_or_default();
                if !regular_file(&join_relative(&from, &file)) {
                    return Err("the file is not in the folder".into());
                }
                let mut files = vec![file.clone()];
                let maps = r.maps.entries().into_iter().filter_map(|(_, map)| map);
                for map in r.normal_map.as_deref().into_iter().chain(maps) {
                    if !regular_file(&join_relative(&from, map)) {
                        let what = if Some(map) == r.normal_map.as_deref() { "the normal map" } else { map };
                        return Err(format!("{what} is not in the folder"));
                    }
                    copier.take(map, ReadAs::Picture)?;
                    files.push(map.to_string());
                }
                let what = match r.kind {
                    ItemKind::Symbol => ReadAs::Model,
                    ItemKind::Backdrop if file.to_ascii_lowercase().ends_with(".hdr") => ReadAs::Sky,
                    _ => ReadAs::Picture,
                };
                copier.take(&file, what)?;
                *licences.entry(r.licence.clone()).or_insert(0) += 1;
                Ok(files)
            });
            // A reader that was stopped says so of its file: that is the end of the install.
            if cadcraft_doc::work::stopped() {
                return Err(INSTALL_STOPPED.into());
            }
            match checked {
                Ok(files) => {
                    needed.extend(files);
                    accepted.push(v);
                }
                Err(reason) => skipped.push(Skipped::new(entry_label(&v, i), reason)),
            }
        }
        for (file, _) in copier.read.keys().filter(|(file, _)| !needed.contains(file)) {
            let _ = std::fs::remove_file(join_relative(&staging.0, file));
        }
        let items = accepted.len();
        write_catalog(&staging.0, accepted, info.name.as_deref(), info.source.as_deref(), info.licence.as_deref(), info.version)?;
        write_origin(&staging.0, &name, how)?;
        if !(how.go_on)(of, of) {
            return Err(INSTALL_STOPPED.into());
        }
        swap_in(&root, &name, &staging.0, seq, how)?;
        Ok(Installed { catalog, items, licences, version: info.version, skipped })
    }

    /// Put the finished folder `staging` in the place of the catalog `name`. The one that is there is moved aside first and
    /// looked at then, when nobody can change it any more; when it may not be replaced it goes back.
    fn swap_in(root: &Path, name: &str, staging: &Path, seq: u64, how: &InstallHow) -> Result<(), String> {
        let target = root.join(name);
        let there = folder_of(root, name).map(|n| (root.join(&n), n));
        let old = root.join(format!(".{name}.old-{}-{seq}", std::process::id()));
        if let Some((path, folder)) = &there {
            std::fs::rename(path, &old).map_err(|e| format!("cannot replace {}: {e}", path.display()))?;
            if let Err(why) = (how.replace)(origin_in(&old, folder).filter(|o| o.downloaded).map(|o| o.pack).as_ref()) {
                let _ = std::fs::rename(&old, path);
                return Err(why);
            }
        }
        if let Err(e) = std::fs::rename(staging, &target) {
            if let Some((path, _)) = &there {
                let _ = std::fs::rename(&old, path);
            }
            return Err(format!("cannot install into {}: {e}", target.display()));
        }
        if there.is_some() {
            let _ = std::fs::remove_dir_all(&old);
        }
        Ok(())
    }

    /// `pack.json` of catalog `name` in `dir`: where it came from.
    fn write_origin(dir: &Path, name: &str, how: &InstallHow) -> Result<(), String> {
        let Some(origin) = how.origin else { return Ok(()) };
        let pack = PlanPack { name: name.to_string(), items: Default::default(), leave_out: false, ..origin.clone() };
        let text = serde_json::to_vec_pretty(&PackOrigin { pack, downloaded: how.downloaded }).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(PACK_FILE), text).map_err(|e| format!("cannot write {PACK_FILE}: {e}"))
    }

    /// A catalog.json listing just the accepted entries.
    fn write_catalog(
        dir: &Path,
        items: Vec<Value>,
        name: Option<&str>,
        source: Option<&str>,
        licence: Option<&str>,
        version: u64,
    ) -> Result<(), String> {
        let mut catalog = serde_json::Map::new();
        catalog.insert("version".to_string(), serde_json::Value::from(version));
        if let Some(name) = name.filter(|n| !n.trim().is_empty()) {
            catalog.insert("name".to_string(), serde_json::Value::String(name.to_string()));
        }
        if let Some(source) = source.filter(|s| !s.trim().is_empty()) {
            catalog.insert("source".to_string(), serde_json::Value::String(source.to_string()));
        }
        if let Some(licence) = licence.filter(|l| !l.trim().is_empty()) {
            catalog.insert("licence".to_string(), serde_json::Value::String(licence.to_string()));
        }
        catalog.insert("items".to_string(), serde_json::Value::Array(items));
        let text = serde_json::to_vec_pretty(&serde_json::Value::Object(catalog)).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("catalog.json"), text).map_err(|e| format!("cannot write catalog.json: {e}"))
    }

    /// Read the model or the sky `path`: what is in it, or what is wrong with it. An error is one of
    /// the disk and not of the file.
    fn read_facts(io: &LibraryIo, path: &Path) -> Result<FileFacts, String> {
        let bytes = match read_capped(path, MAX_ITEM_FILE_BYTES) {
            Ok(b) => b,
            // Larger than the limit.
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                return Ok(FileFacts { extents: Err(cannot_read(path, &e)), content: (0, 0) });
            }
            Err(e) => return Err(cannot_read(path, &e)),
        };
        let sky = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("hdr"));
        let extents = if sky { cadcraft_arch::hdr::read_hdr(&bytes).map(|_| None) } else { (io.read_glb)(&bytes).map(|m| m.extents()).map(Some) };
        Ok(FileFacts { extents, content: content_key(&bytes) })
    }

    /// The .glb and .hdr files under `root` as items of catalog `local` (see `library.local`): a
    /// sorted walk that never follows a symlink and refuses a folder of more than [`MAX_LOCAL_FILES`]
    /// files. Each file that `known` does not hold as it is now is read; the ones that cannot be are
    /// skipped with the reason. A .hdr file is a backdrop.
    pub fn local_items_with_options(
        io: &LibraryIo,
        root: &Path,
        licence: &str,
        opts: LocalOptions,
        known: &mut FileIndex,
    ) -> Result<(Vec<ItemRecord>, Vec<Skipped>), String> {
        if licence.trim().is_empty() {
            return Err("empty licence refused".into());
        }
        if let Some(p) = opts.placement.as_deref() {
            if Placement::parse(p).is_none() {
                return Err(format!(
                    "unknown placement `{}`; use floor, wall, ceiling, counter or in-cabinet",
                    p.chars().take(MAX_SHORT).collect::<String>()
                ));
            }
        }
        let mut files = Vec::new();
        let mut skipped = Vec::new();
        let mut visited = 0usize;
        walk(root, &mut Vec::new(), &mut visited, &mut files, &mut skipped)?;
        files.sort();
        // Models lie among their textures and texts, which are no items; in a folder of backdrops a
        // file that is not taken is a surprise.
        let (files, other): (Vec<String>, Vec<String>) = files.into_iter().partition(|f| matches!(extension(f).as_str(), "glb" | "hdr"));
        if opts.category == Category::Backdrops {
            skipped.extend(other.into_iter().map(|f| Skipped::new(f, "not a .hdr or .glb file")));
        }
        let mut seen = std::collections::BTreeMap::<(u64, usize), String>::new();
        let mut items = Vec::new();
        let paths: Vec<PathBuf> = files.iter().map(|rel| join_relative(root, rel)).collect();
        let facts = known.facts(&paths, &|path| read_facts(io, path));
        for ((rel, path), facts) in files.into_iter().zip(paths).zip(facts) {
            let parts: Vec<&str> = rel.split('/').collect();
            let sky = extension(&rel) == "hdr";
            let (extents, content) = match facts.and_then(|f| Ok((f.extents?, f.content))) {
                Ok(known) => known,
                Err(e) => {
                    skipped.push(Skipped::new(rel.clone(), e));
                    continue;
                }
            };
            if opts.dedupe {
                if let Some(first) = seen.get(&content) {
                    skipped.push(Skipped::new(rel.clone(), format!("duplicate of {first}")));
                    continue;
                }
                seen.insert(content, rel.clone());
            }
            let file_name = parts.last().copied().unwrap_or_default();
            let stem = file_name.get(..file_name.len().saturating_sub(4)).unwrap_or(file_name).to_string();
            let id_path = rel.get(..rel.len().saturating_sub(4)).unwrap_or(&rel).to_string();
            let folders = parts.get(..parts.len().saturating_sub(1)).unwrap_or(&[]);
            let category =
                folders.first().and_then(|f| Category::parse(f)).filter(|c| *c != Category::User).unwrap_or(opts.category).name().to_string();
            let symbol_type = opts.symbol_type.clone().unwrap_or_default();
            let folder = opts.folder.clone().or_else(|| folders.last().filter(|f| !f.is_empty()).map(|f| (*f).to_string()));
            let folder = match folder {
                Some(f) => f,
                None if symbol_type.is_empty() => String::new(),
                None => default_folder(&category, &symbol_type),
            };
            let placement = opts.placement.clone().unwrap_or_else(|| Placement::Floor.name().to_string());
            let mut r = ItemRecord {
                id: format!("local:{id_path}"),
                name: stem,
                category,
                folder,
                kind: ItemKind::Symbol,
                symbol_type: symbol_type.clone(),
                placement: Some(placement),
                licence: licence.to_string(),
                redistributable: opts.redistributable && cadcraft_arch::library::redistributable(licence),
                source: path.to_string_lossy().into_owned(),
                catalog: "local".to_string(),
                read_only: true,
                file: Some(rel.clone()),
                ..Default::default()
            };
            r.size = extents.filter(|e| e.iter().all(|v| v.is_finite() && *v >= 0.0));
            if sky {
                // An environment is a backdrop whatever else is in the folder.
                r.category = Category::Backdrops.name().to_string();
                r.kind = ItemKind::Backdrop;
                r.symbol_type = "backdrop".into();
                r.placement = None;
            }
            items.push(r);
        }
        Ok((items, skipped))
    }

    fn walk(dir: &Path, rel: &mut Vec<String>, visited: &mut usize, files: &mut Vec<String>, skipped: &mut Vec<Skipped>) -> Result<(), String> {
        if rel.len() > MAX_LOCAL_DEPTH {
            skipped.push(Skipped::new(rel.join("/"), format!("deeper than {MAX_LOCAL_DEPTH} folders")));
            return Ok(());
        }
        let names = listing(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
        for (name, is_dir, is_file) in names {
            *visited += 1;
            if *visited > MAX_LOCAL_FILES {
                return Err(format!("the folder holds more than {MAX_LOCAL_FILES} files"));
            }
            if name.is_empty() {
                skipped.push(Skipped::new(rel.join("/"), "a file name is not UTF-8"));
                continue;
            }
            if is_dir {
                rel.push(name.clone());
                let r = walk(&dir.join(&name), rel, visited, files, skipped);
                rel.pop();
                r?;
            } else if is_file {
                let mut p = rel.clone();
                p.push(name);
                files.push(p.join("/"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    fn ids(items: &[ItemRecord], prefix: &str) -> Vec<String> {
        items.iter().filter(|r| r.id.starts_with(prefix)).map(|r| r.id.clone()).collect()
    }

    /// The built-in opening ids are the ones phase 30 pinned: `door:<style>` and `window:<style>`,
    /// in the command's own style order.
    #[test]
    fn builtin_ids_are_unchanged() {
        let items = builtin_items();
        assert_eq!(ids(&items, "door:"), DOOR_STYLES.map(|s| format!("door:{s}")));
        assert_eq!(ids(&items, "window:"), WINDOW_STYLES.map(|s| format!("window:{s}")));
        for r in items.iter().filter(|r| r.id.starts_with("door:") || r.id.starts_with("window:")) {
            assert_eq!(r.category, "Doors and windows", "{}", r.id);
        }
    }

    /// Every built-in door and window item carries the type it places as.
    #[test]
    fn every_builtin_opening_item_has_a_type_and_mark() {
        let items = builtin_items();
        let doors: Vec<&ItemRecord> = items.iter().filter(|r| r.id.starts_with("door:")).collect();
        let windows: Vec<&ItemRecord> = items.iter().filter(|r| r.id.starts_with("window:")).collect();
        assert_eq!(doors.len(), DOOR_STYLES.len());
        assert_eq!(windows.len(), WINDOW_STYLES.len());
        for r in doors {
            let style = r.id.strip_prefix("door:").unwrap_or_default();
            assert_eq!(r.door_type.as_deref(), item_type(&DOOR_ITEM_TYPES, style), "{}", r.id);
            assert!(!r.door_type.as_deref().unwrap_or_default().is_empty(), "{}", r.id);
        }
        for r in windows {
            let style = r.id.strip_prefix("window:").unwrap_or_default();
            assert_eq!(r.window_type.as_deref(), item_type(&WINDOW_ITEM_TYPES, style), "{}", r.id);
            assert!(!r.window_type.as_deref().unwrap_or_default().is_empty(), "{}", r.id);
        }
    }

    #[test]
    fn builtin_items_cover_the_existing_catalogues() {
        let items = builtin_items();
        built_in_and_licensed(&items);
        doors_and_windows(&items);
        plants_and_lights(&items);
        finishes(&items);
        casework(&items);
        fronts_and_backdrops(&items);
    }

    #[test]
    fn builtin_light_items_carry_light_settings() {
        let items = builtin_items();
        let lights: Vec<&ItemRecord> = items.iter().filter(|r| r.id.starts_with("lightfixture:")).collect();
        assert_eq!(lights.len(), 7);
        let settings = |id: &str| lights.iter().find(|r| r.id == id).and_then(|r| r.light.as_ref()).expect("light settings");
        for t in cadcraft_arch::light::catalogue() {
            let item = settings(&format!("lightfixture:{}", t.name));
            assert_eq!(item.lumens, t.lumens, "{}", t.name);
            assert_eq!(item.kelvin, t.kelvin, "{}", t.name);
            let spot = matches!(t.kind, LightKind::Spot);
            assert_eq!(item.kind, if spot { "spot" } else { "point" }, "{}", t.name);
            if spot {
                assert_eq!(item.cone, Some(t.cone), "{}", t.name);
                assert_eq!(item.falloff, Some(t.falloff), "{}", t.name);
            } else {
                assert_eq!(item.cone, None, "{}", t.name);
            }
        }
        assert_eq!(settings("lightfixture:Recessed pot light").cone, Some(60.0));
        assert_eq!(settings("lightfixture:Recessed pot light").falloff, Some(60.0));
        assert_eq!(settings("lightfixture:Pendant").cone, None);
    }

    /// Unique ids, all built in, read-only and licensed.
    fn built_in_and_licensed(items: &[ItemRecord]) {
        let mut seen = std::collections::BTreeSet::new();
        for r in items {
            assert!(seen.insert(r.id.clone()), "duplicate {}", r.id);
            assert_eq!((r.catalog.as_str(), r.read_only), ("builtin", true), "{}", r.id);
            assert_eq!((r.source.as_str(), r.licence.as_str(), r.author.as_str()), ("built in", "CC0-1.0", "CADCraft"), "{}", r.id);
            assert!(Category::parse(&r.category).is_some_and(|c| c != Category::User), "{}: {}", r.id, r.category);
            assert!(!r.name.is_empty() && !r.folder.is_empty(), "{}", r.id);
        }
    }

    /// Every door and window style, each accepted by its command.
    fn doors_and_windows(items: &[ItemRecord]) {
        assert_eq!(ids(items, "door:"), DOOR_STYLES.map(|s| format!("door:{s}")));
        assert_eq!(ids(items, "window:"), WINDOW_STYLES.map(|s| format!("window:{s}")));
        for r in items.iter().filter(|r| r.id.starts_with("door:") || r.id.starts_with("window:")) {
            assert_eq!(r.category, "Doors and windows");
            let door = r.id.starts_with("door:");
            assert_eq!(r.kind, if door { ItemKind::Door } else { ItemKind::Window });
            let want = if r.id == "door:shower" {
                [0.7, 0.01, 1.9]
            } else if door {
                [0.9, 0.2, 2.1]
            } else if r.id == "window:picture" {
                [1.8, 0.2, 1.2]
            } else {
                [1.2, 0.2, 1.2]
            };
            assert_eq!(r.size, Some(want), "{}", r.id);
        }
        for (cmd, styles) in [("door", DOOR_STYLES.as_slice()), ("window", WINDOW_STYLES.as_slice())] {
            for style in styles {
                let mut s = Session::new();
                let mut wall = json!({"points": [[0.0, 0.0], [10.0, 0.0]]});
                if *style == "shower" {
                    wall["type"] = json!("glass");
                }
                s.execute("wall", &wall).expect("wall");
                let r = s.execute(cmd, &json!({"wall": "w0", "offset": 5.0, "style": style}));
                assert!(r.is_ok(), "{cmd} refuses the built-in style {style}: {r:?}");
            }
        }
    }

    /// One item per plant species and light fixture type, each known to its command.
    fn plants_and_lights(items: &[ItemRecord]) {
        let plants: Vec<String> = cadcraft_arch::plant::catalogue().iter().map(|p| format!("plant:{}", p.name)).collect();
        let mut got = ids(items, "plant:");
        let mut want = plants.clone();
        got.sort();
        want.sort();
        assert_eq!(got, want);
        assert!(items.iter().filter(|r| r.id.starts_with("plant:")).all(|r| r.category == "Plants" && r.kind == ItemKind::Plant));
        let lights: Vec<String> = cadcraft_arch::light::catalogue().iter().map(|t| format!("lightfixture:{}", t.name)).collect();
        assert_eq!(ids(items, "lightfixture:"), lights);
        assert!(
            items
                .iter()
                .filter(|r| r.id.starts_with("lightfixture:"))
                .all(|r| r.category == "Lighting and electrical" && r.kind == ItemKind::LightFixture)
        );
        for r in items.iter().filter(|r| r.id.starts_with("plant:")) {
            assert!(cadcraft_arch::plant::find_species(&cadcraft_doc::ArchModel::default(), &r.name).is_some(), "the plant command knows {}", r.name);
        }
        for r in items.iter().filter(|r| r.id.starts_with("lightfixture:")) {
            assert!(cadcraft_arch::light::find_type(&r.name).is_some(), "the lightfixture command knows {}", r.name);
            assert!(r.placement.as_deref().is_some_and(|p| Placement::parse(p).is_some()), "{}", r.id);
        }
    }

    /// The nine finishes, with their names.
    fn finishes(items: &[ItemRecord]) {
        let finishes: Vec<(String, String)> = items.iter().filter(|r| r.id.starts_with("finish:")).map(|r| (r.id.clone(), r.name.clone())).collect();
        assert_eq!(
            finishes,
            [
                ("finish:siding", "Siding"),
                ("finish:shingles", "Shingles"),
                ("finish:brick", "Brick"),
                ("finish:wood", "Wood"),
                ("finish:concrete", "Concrete"),
                ("finish:tile", "Tile"),
                ("finish:carpet", "Carpet"),
                ("finish:drywall", "Drywall"),
                ("finish:plaster", "Plaster"),
            ]
            .map(|(a, b)| (a.to_string(), b.to_string()))
        );
        assert!(items.iter().filter(|r| r.id.starts_with("finish:")).all(|r| r.category == "Materials" && r.kind == ItemKind::Finish));
        for f in Finish::ALL {
            assert!(Finish::parse(f.name()).is_some());
        }
    }

    /// Cabinets and fixtures, each accepted by its command.
    fn casework(items: &[ItemRecord]) {
        assert_eq!(ids(items, "cabinet:"), ["cabinet:base", "cabinet:wall", "cabinet:tall"]);
        assert!(
            items
                .iter()
                .filter(|r| r.id.starts_with("cabinet:"))
                .all(|r| r.category == "Cabinet parts" && r.kind == ItemKind::Cabinet && r.folder == "Cabinets")
        );
        assert_eq!(ids(items, "fixture:"), FIXTURE_KINDS.map(|(k, _, _)| format!("fixture:{k}")));
        assert!(items.iter().filter(|r| r.id.starts_with("fixture:")).all(|r| r.category == "Appliances and plumbing fixtures"
            && r.kind == ItemKind::Fixture
            && matches!(r.folder.as_str(), "Parametric" | "Plumbing" | "Mechanical")));
        for (kind, _, _) in CABINET_KINDS {
            let mut s = Session::new();
            assert!(s.execute("cabinet", &json!({"kind": kind, "at": [0.0, 0.0]})).is_ok(), "cabinet {kind}");
        }
        for (kind, _, _) in FIXTURE_KINDS {
            let mut s = Session::new();
            assert!(s.execute("fixture", &json!({"kind": kind, "at": [0.0, 0.0]})).is_ok(), "fixture {kind}");
        }
    }

    /// Door and drawer fronts of every style, and the two backdrops.
    fn fronts_and_backdrops(items: &[ItemRecord]) {
        assert_eq!(
            ids(items, "frontstyle:"),
            ["door-slab", "door-shaker", "door-raised-panel", "drawer-slab", "drawer-shaker", "drawer-raised-panel"]
                .map(|s| format!("frontstyle:{s}"))
        );
        for r in items.iter().filter(|r| r.id.starts_with("frontstyle:")) {
            assert_eq!((r.category.as_str(), r.kind, r.folder.as_str()), ("Cabinet parts", ItemKind::FrontStyle, "Front styles"));
            let style = r.style.as_deref().unwrap_or_default();
            assert!(FrontStyle::parse(style).is_some() && r.id.ends_with(style), "{}", r.id);
        }

        assert_eq!(ids(items, "appliance:"), ["appliance:microwave-drawer", "appliance:wall-oven", "appliance:warming-drawer"]);
        assert!(items.iter().filter(|r| r.id.starts_with("appliance:")).all(|r| r.category == "Appliances and plumbing fixtures"
            && r.kind == ItemKind::FaceAppliance
            && r.folder == "Built-in appliances"
            && r.placement.as_deref() == Some("in-cabinet")));

        // Backdrops.
        assert_eq!(ids(items, "backdrop:"), ["backdrop:colour", "backdrop:gradient"]);
        assert!(items.iter().filter(|r| r.id.starts_with("backdrop:")).all(|r| r.category == "Backdrops" && r.kind == ItemKind::Backdrop));
    }

    #[test]
    fn sample_items_come_from_the_catalog() {
        use crate::library::testing;
        let dir = crate::temp_dir::TempDir::new("library-sample");
        // A tag saved earlier comes back on the sample item.
        dir.file("state.json", r#"{"tags": {"armchair": ["Favorites", "living room"]}}"#);
        testing::install_io();
        let mut lib = crate::library::Library::with_user_dir(Some(dir.to_path_buf()));

        let files = cadcraft_io::library::sample_files();
        let entries = catalog_entries(files[0].1).expect("the sample catalog parses");
        let sample: Vec<&ItemRecord> = lib.items().iter().filter(|r| r.catalog == "sample").collect();
        assert_eq!(sample.len(), entries.len(), "every sample entry is an item");
        for v in &entries {
            let id = v["id"].as_str().unwrap_or_default();
            let r = lib.item(id).unwrap_or_else(|| panic!("no sample item {id}"));
            assert_eq!(r.catalog, "sample");
            assert!(r.read_only);
            assert_eq!(r.name, v["name"].as_str().unwrap_or_default());
            assert_eq!(r.category, v["category"].as_str().unwrap_or_default());
            assert_eq!(r.licence, v["licence"].as_str().unwrap_or_default());
            assert_eq!(r.source, v["source"].as_str().unwrap_or_default());
            assert_eq!(r.folder, default_folder(&r.category, &r.symbol_type));
            let file = v["file"].as_str().unwrap_or_default();
            let want = if file.ends_with(".glb") {
                ItemKind::Symbol
            } else if r.category == "Backdrops" {
                ItemKind::Backdrop
            } else {
                ItemKind::Material
            };
            assert_eq!(r.kind, want, "{id}");
            let bytes = files.iter().find(|f| f.0 == file).map(|f| f.1.to_vec());
            assert_eq!(lib.file_bytes(id).ok(), bytes, "{id}'s file");
        }
        // Folders from folder_for, compound symbol types by their first part.
        assert_eq!(lib.item("armchair").map(|r| r.folder.as_str()), Some("Chairs and stools"));
        assert_eq!(lib.item("own:pull-knob-32").map(|r| r.folder.as_str()), Some("Pulls"));
        assert_eq!(lib.item("material-oak").map(|r| (r.kind, r.folder.as_str())), Some((ItemKind::Material, "Images")));
        assert_eq!(lib.item("own:backdrop-sky").map(|r| r.kind), Some(ItemKind::Backdrop));
        // Tags from state.json.
        assert_eq!(lib.item("armchair").map(|r| r.tags.clone()), Some(vec!["Favorites".to_string(), "living room".to_string()]));

        // Symbols and images are read through the readers and cached.
        let mesh = lib.symbol("armchair").expect("symbol");
        assert_eq!(mesh.key, cadcraft_doc::arch::fnv1a64_hex(lib.file_bytes("armchair").unwrap_or_default().as_slice()));
        assert_eq!(lib.symbol("armchair").ok(), Some(mesh));
        assert!(lib.symbol("material-oak").is_err(), "a material is not a symbol");
        let oak = lib.image("material-oak").expect("image");
        assert!(oak.is_valid() && oak.width.max(oak.height) <= 256);
        let sky = lib.image("own:backdrop-sky").expect("backdrop");
        assert!(sky.is_valid() && sky.width.max(sky.height) <= 1024);
        assert!(lib.image("armchair").is_err());
        assert!(lib.file_bytes("door:hinged").is_err(), "a built-in item has no file");
        assert!(lib.file_bytes("nothing").is_err());
    }

    #[test]
    fn builtin_moldings_in_the_moldings_folder() {
        let items = builtin_items();
        let moldings: Vec<&ItemRecord> = items.iter().filter(|r| r.kind == ItemKind::Molding).collect();
        let ids: Vec<&str> = moldings.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "molding:base",
                "molding:shoe",
                "molding:crown",
                "molding:chair-rail",
                "molding:casing",
                "molding:picture-rail",
                "molding:crown-stacked"
            ]
        );
        for r in &moldings {
            assert_eq!((r.category.as_str(), r.folder.as_str(), r.symbol_type.as_str()), ("Cabinet parts", "Moldings", "molding"));
            assert!(r.keywords.contains(&"molding".to_string()) && r.read_only);
            let profile = r.profile.as_ref().expect("profile");
            assert!(cadcraft_arch::molding_profile::validate_profile(profile).is_ok(), "{}", r.id);
            let size = r.size.expect("size");
            assert!((size[1] - 1.0).abs() < 1e-12);
        }
        let size = |id: &str| moldings.iter().find(|r| r.id == id).and_then(|r| r.size).expect("size");
        assert!((size("molding:base")[0] - 0.015).abs() < 1e-9 && (size("molding:base")[2] - 0.09).abs() < 1e-9);
        assert!((size("molding:crown")[0] - 0.1).abs() < 1e-9 && (size("molding:crown")[2] - 0.1).abs() < 1e-9);
    }

    #[test]
    fn user_record_profile_is_validated_on_load() {
        let good =
            json!({"record": {"id": "user:cap", "name": "Cap", "kind": "molding", "profile": [[0.0, 0.0], [0.02, 0.0], [0.02, 0.05], [0.0, 0.07]]}});
        let r = user_record(&good).expect("valid profile");
        assert_eq!(r.profile.as_ref().map(Vec::len), Some(4));
        // Clockwise, a bow-tie, too few points, non-finite and too small: refused, never repaired.
        let bad = [
            json!([[0.0, 0.0], [0.0, 0.07], [0.02, 0.05], [0.02, 0.0]]),
            json!([[0.0, 0.0], [0.02, 0.05], [0.02, 0.0], [0.0, 0.05]]),
            json!([[0.0, 0.0], [0.02, 0.0]]),
            json!([[0.0, 0.0], [0.02, 0.0], [0.02, 9.0], [0.0, 0.07]]),
            json!([[0.0, 0.0], [0.0001, 0.0], [0.0001, 0.0001]]),
        ];
        for profile in bad {
            let v = json!({"record": {"id": "user:cap", "name": "Cap", "kind": "molding", "profile": profile}});
            assert!(user_record(&v).is_err(), "{profile}");
        }
        let mut entry = json!({"id": "x:y", "name": "Y", "category": "Cabinet parts", "licence": "CC0-1.0", "source": "s", "file": "y.glb",
            "profile": [[0.0, 0.0], [0.0, 0.07], [0.02, 0.05], [0.02, 0.0]]});
        assert!(entry_record(&entry, "c").is_err());
        entry["profile"] = json!([[0.0, 0.0], [0.02, 0.0], [0.02, 0.05], [0.0, 0.07]]);
        assert!(entry_record(&entry, "c").is_ok());
    }

    #[test]
    fn entry_record_non_object_is_refused() {
        // A catalog entry must be a JSON object; anything else is refused with a stable
        // reason (never repaired, never a crash).
        assert!(entry_record(&json!(1), "c").is_err());
        assert!(entry_record(&json!(["a"]), "c").is_err());
        assert!(entry_record(&json!("x"), "c").is_err());
        assert!(entry_record(&json!(null), "c").is_err());
        // A minimal valid object is accepted.
        let rec = json!({
            "id": "a",
            "name": "A",
            "category": "Furniture",
            "licence": "CC0",
            "source": "s",
            "file": "a.glb",
        });
        assert!(entry_record(&rec, "c").is_ok());
    }

    #[test]
    fn user_record_requires_and_validates_record() {
        // A user item file must contain a "record" object; an empty one is refused.
        assert!(user_record(&json!({})).is_err());
        assert!(user_record(&json!(null)).is_err());
        // A valid user record is accepted, forced to the "user" catalog and editable.
        let v = json!({"record": {"id": "user:z", "name": "Z", "category": "Furniture"}});
        let r = user_record(&v).expect("valid user record");
        assert_eq!((r.catalog.as_str(), r.read_only), ("user", false));
        // A bad profile in a user record is still refused (never repaired).
        let bad = json!({"record": {"id": "user:z", "name": "Z", "profile": [[0.0, 0.0], [0.01, 0.0]]}});
        assert!(user_record(&bad).is_err());
    }

    #[test]
    fn hostile_entries_are_skipped_with_a_reason() {
        let ok = json!({"id": "a", "name": "A", "category": "Furniture", "licence": "CC0-1.0", "source": "me", "file": "a.glb"});
        assert!(entry_record(&ok, "x").is_ok());
        let bad = [
            ("licence", json!("")),
            ("source", json!(" ")),
            ("file", json!("../a.glb")),
            ("file", json!("/etc/passwd.glb")),
            ("file", json!("C:/a.glb")),
            ("file", json!("a.exe")),
            ("category", json!("User catalog")),
            ("category", json!("Spaceships")),
            ("size", json!([1, 1e300, 1])),
            ("size", json!([1, -1, 1])),
            ("size", json!([1, "x", 1])),
            ("elevation", json!(1e9)),
            ("placement", json!("orbit")),
            ("id", json!("local:a")),
            ("id", json!(" a")),
            ("name", json!("")),
        ];
        for (k, v) in bad {
            let mut e = ok.clone();
            e[k] = v.clone();
            assert!(entry_record(&e, "x").is_err(), "{k} = {v} is taken");
        }
        let mut image = ok.clone();
        image["file"] = json!("a.png");
        assert!(entry_record(&image, "x").is_err(), "an image in Furniture");
        image["category"] = json!("Materials");
        assert_eq!(entry_record(&image, "x").map(|r| r.kind), Ok(ItemKind::Material));
        for bad in ["{}", "[]", r#"{"version": 2, "items": []}"#, r#"{"version": 1}"#, "nope"] {
            assert!(catalog_entries(bad.as_bytes()).is_err(), "{bad}");
        }
        assert_eq!(sanitised_name("My Catalog!").as_deref(), Ok("My-Catalog-"));
        assert_eq!(sanitised_name("..hidden").as_deref(), Ok("hidden"));
        assert!(sanitised_name("...").is_err());
    }

    #[test]
    fn install_copies_and_validates_the_normal_map() {
        use crate::library::testing;
        testing::install_io();
        let dir = crate::temp_dir::TempDir::new("library-install-normal");
        let catalog = dir.join("catalog");
        std::fs::create_dir_all(&catalog).unwrap();
        let image = cadcraft_doc::arch::ImageRgba { width: 8, height: 8, rgba: vec![200; 8 * 8 * 4], ..Default::default() };
        let normal = cadcraft_doc::arch::ImageRgba { width: 8, height: 8, rgba: vec![128; 8 * 8 * 4], ..Default::default() };
        std::fs::write(catalog.join("mat.png"), cadcraft_io::png::encode_rgba8(image.width, image.height, &image.rgba).unwrap()).unwrap();
        std::fs::write(catalog.join("mat-normal.png"), cadcraft_io::png::encode_rgba8(normal.width, normal.height, &normal.rgba).unwrap()).unwrap();
        let entries = vec![
            json!({"id": "x:mat", "name": "Mat", "category": "Materials", "folder": "Images", "file": "mat.png", "normalMap": "mat-normal.png", "source": "me", "licence": "CC0-1.0"}),
        ];
        std::fs::write(catalog.join("catalog.json"), serde_json::to_vec_pretty(&json!({"version": 1, "items": entries})).unwrap()).unwrap();
        let mut lib = crate::library::Library::with_user_dir(Some(dir.to_path_buf()));
        let done = lib.install(&catalog).unwrap();
        assert_eq!(done.items, 1);
        assert_eq!(done.skipped.len(), 0);
        let rec = lib.item("x:mat").unwrap();
        assert_eq!(rec.normal_map.as_deref(), Some("mat-normal.png"));
        let bytes = lib.normal_map_bytes("x:mat").unwrap().unwrap();
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']));
        // A missing normal map skips the item.
        let dir2 = crate::temp_dir::TempDir::new("library-install-normal-missing");
        let catalog2 = dir2.join("catalog");
        std::fs::create_dir_all(&catalog2).unwrap();
        std::fs::write(catalog2.join("mat.png"), cadcraft_io::png::encode_rgba8(image.width, image.height, &image.rgba).unwrap()).unwrap();
        let entries2 = vec![
            json!({"id": "x:mat2", "name": "Mat2", "category": "Materials", "folder": "Images", "file": "mat.png", "normalMap": "mat-normal.png", "source": "me", "licence": "CC0-1.0"}),
        ];
        std::fs::write(catalog2.join("catalog.json"), serde_json::to_vec_pretty(&json!({"version": 1, "items": entries2})).unwrap()).unwrap();
        let mut lib2 = crate::library::Library::with_user_dir(Some(dir2.to_path_buf()));
        let done2 = lib2.install(&catalog2).unwrap();
        assert_eq!(done2.items, 0);
        assert_eq!(done2.skipped.len(), 1);
        assert!(done2.skipped[0].reason.contains("normal map"));
    }

    #[test]
    fn install_copies_the_maps_of_a_scanned_material() {
        crate::library::testing::install_io();
        let dir = crate::temp_dir::TempDir::new("library-install-maps");
        let catalog = dir.join("catalog");
        std::fs::create_dir_all(catalog.join("maps")).unwrap();
        for (file, value) in [("oak.png", 200u8), ("maps/rough.png", 90), ("maps/height.png", 30)] {
            std::fs::write(catalog.join(file), cadcraft_io::png::encode_rgba8(8, 8, &[value; 8 * 8 * 4]).unwrap()).unwrap();
        }
        let item = |id: &str, maps: Value| json!({"id": id, "name": id, "category": "Materials", "folder": "Images", "file": "oak.png", "maps": maps, "source": "me", "licence": "CC0-1.0"});
        let items = json!([
            item("x:oak", json!({"roughnessMap": "maps/rough.png", "heightMap": "maps/height.png", "grainUp": true})),
            item("x:gone", json!({"metalnessMap": "maps/none.png"})),
            item("x:out", json!({"occlusionMap": "../oak.png"})),
            item("x:type", json!({"normalMap": "maps/oak.tga"})),
        ]);
        std::fs::write(catalog.join("catalog.json"), serde_json::to_vec(&json!({"version": 1, "items": items})).unwrap()).unwrap();
        let mut lib = crate::library::Library::with_user_dir(Some(dir.to_path_buf()));
        let done = lib.install(&catalog).unwrap();
        assert_eq!((done.items, done.skipped.len()), (1, 3));
        let (files, maps) = lib.material_files("x:oak", [1.0, 0.5]).unwrap();
        let keys: Vec<&str> = files.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["x:oak", "x:oak:roughness", "x:oak:height", "x:oak:normal"]);
        assert!(maps.grain_up && maps.roughness_map.as_deref() == Some("x:oak:roughness") && maps.metalness_map.is_none());
    }

    #[test]
    fn entry_record_rejects_hostile_normal_map() {
        let base = json!({"id": "a", "name": "A", "category": "Materials", "licence": "CC0-1.0", "source": "me", "file": "a.png"});
        // Empty normal map.
        let mut e = base.clone();
        e["normalMap"] = json!("");
        assert!(entry_record(&e, "x").is_err(), "empty normalMap taken");
        // Normal map with no extension.
        let mut e = base.clone();
        e["normalMap"] = json!("a-normal");
        assert!(entry_record(&e, "x").is_err(), "normalMap with no extension taken");
        // Normal map with unsupported extension.
        let mut e = base.clone();
        e["normalMap"] = json!("a-normal.bmp");
        assert!(entry_record(&e, "x").is_err(), "normalMap with .bmp taken");
        // Normal map not a safe relative path.
        let mut e = base.clone();
        e["normalMap"] = json!("../a-normal.png");
        assert!(entry_record(&e, "x").is_err(), "normalMap with .. taken");
        // Good normal map.
        let mut e = base.clone();
        e["normalMap"] = json!("a-normal.png");
        assert!(entry_record(&e, "x").is_ok());
        // JPG normal map.
        let mut e = base.clone();
        e["file"] = json!("a.jpg");
        e["normalMap"] = json!("a-normal.jpg");
        assert!(entry_record(&e, "x").is_ok());
    }

    #[test]
    fn hdr_entry_in_wrong_category_refused() {
        let entry = serde_json::json!({"id":"x:hdr-wrong","name":"HDR Wrong","category":"Materials","folder":"Images","symbolType":"backdrop","file":"hdr/sample.hdr","source":"test","licence":"CC0-1.0","author":"CADCraft","attribution":"test"});
        let err = entry_record(&entry, "sample").unwrap_err();
        assert!(err.contains("HDR") && err.contains("Backdrops"), "{err}");
    }

    #[test]
    fn shower_style_is_door_only() {
        assert!(DOOR_STYLES.contains(&"shower"), "shower must be a door style");
        assert!(!WINDOW_STYLES.contains(&"shower"), "shower must not be a window style");
        let items = builtin_items();
        assert!(items.iter().any(|r| r.id == "door:shower"), "builtin items must include door:shower");
        assert!(!items.iter().any(|r| r.id == "window:shower"), "builtin items must not include window:shower");
    }

    #[test]
    fn shower_door_has_thin_frameless_size() {
        let items = builtin_items();
        let shower = items.iter().find(|r| r.id == "door:shower").expect("door:shower item");
        assert_eq!(shower.size, Some([0.7, 0.01, 1.9]), "shower door must be 0.7 x 0.01 x 1.9");
        let hinged = items.iter().find(|r| r.id == "door:hinged").expect("door:hinged item");
        assert_eq!(hinged.size, Some([0.9, 0.2, 2.1]), "other doors must be 0.9 x 0.2 x 2.1");
    }

    /// A shower door item's size is derived from its type, not its name.
    #[test]
    fn shower_door_size_comes_from_type() {
        let items = builtin_items();
        let shower = items.iter().find(|r| r.id == "door:shower").expect("door:shower item");
        // The type for "shower" is DoorOperation::Shower.
        assert!(shower_door("shower", 0.9), "the style resolves to a shower door");
        assert_eq!(shower.size, Some([0.7, 0.01, 1.9]), "the size matches the shower type");
    }

    /// A picture window item's size is derived from its type, not its name.
    #[test]
    fn picture_window_size_comes_from_type() {
        let items = builtin_items();
        let picture = items.iter().find(|r| r.id == "window:picture").expect("window:picture item");
        // The type for "picture" is WindowOperation::Picture.
        assert!(picture_window("picture", 1.2), "the style resolves to a picture window");
        assert_eq!(picture.size, Some([1.8, 0.2, 1.2]), "the size matches the picture type");
    }

    /// A fixed window item's size is NOT derived from the picture window logic.
    #[test]
    fn fixed_window_size_is_not_picture_window_size() {
        let items = builtin_items();
        let fixed = items.iter().find(|r| r.id == "window:fixed").expect("window:fixed item");
        assert!(!picture_window("fixed", 1.2), "fixed is not a picture window");
        assert_eq!(fixed.size, Some([1.2, 0.2, 1.2]), "fixed uses the default window size");
    }

    #[test]
    fn sample_light_source_geometry_is_not_light_settings() {
        let base = json!({
            "id": "sample:lamp-light-geometry",
            "name": "Lamp",
            "category": "Furniture",
            "symbolType": "light",
            "placement": "ceiling",
            "file": "lamp.glb",
            "source": "sample",
            "licence": "CC0-1.0",
            "author": "CADCraft",
            "attribution": "test"
        });
        let mut source = base.clone();
        source["light"] = json!({
            "position": [0.0, 0.0, 0.36],
            "diameter": 0.06,
            "colour": "#888888"
        });
        let item = entry_record_with_defaults(&source, "sample", None, None).unwrap();
        assert!(item.light.is_none(), "fixture geometry is not a light record");
        let mut tuned = base;
        tuned["light"] = json!({
            "kind": "point",
            "lumens": 1200.0,
            "kelvin": 3000.0
        });
        let item = entry_record_with_defaults(&tuned, "sample", None, None).unwrap();
        assert_eq!(item.light.as_ref().map(|l| l.lumens), Some(1200.0));
    }

    #[test]
    fn package_defaults_fill_missing_licence_and_source() {
        let rec = json!({
            "id": "pkg:chair",
            "name": "Chair",
            "category": "Furniture",
            "symbolType": "chair",
            "placement": "floor",
            "file": "chair.glb"
        });
        let item = entry_record_with_defaults(&rec, "installed:pkg", Some("CC0-1.0"), Some("https://example.org/pkg")).unwrap();
        assert_eq!(item.licence, "CC0-1.0");
        assert_eq!(item.source, "https://example.org/pkg");
    }

    #[test]
    fn package_items_keep_their_own_licence() {
        let rec = json!({
            "id": "pkg:chair",
            "name": "Chair",
            "category": "Furniture",
            "symbolType": "chair",
            "placement": "floor",
            "licence": "MIT",
            "source": "custom",
            "file": "chair.glb"
        });
        let item = entry_record_with_defaults(&rec, "installed:pkg", Some("CC0-1.0"), Some("https://example.org/pkg")).unwrap();
        assert_eq!(item.licence, "MIT");
        assert_eq!(item.source, "custom");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn installed_items_apply_top_level_defaults() {
        let dir = crate::temp_dir::TempDir::new("library-installed-defaults");
        let installed = dir.join("installed").join("x");
        std::fs::create_dir_all(&installed).unwrap();
        let catalog = json!({"version": 1, "licence": "CC-BY-4.0", "source": "https://example.org/pack", "items": [
            {"id": "x:one", "name": "One", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "one.glb"}
        ]});
        std::fs::write(installed.join("catalog.json"), catalog.to_string()).unwrap();
        std::fs::write(installed.join("one.glb"), crate::library::testing::glb([1.0, 1.0, 0.5])).unwrap();
        let items = installed_items(&dir.join(""));
        assert_eq!(ids(&items, "x:"), ["x:one"]);
        assert_eq!(items[0].licence, "CC-BY-4.0");
        assert_eq!(items[0].source, "https://example.org/pack");
        assert!(items[0].redistributable);
    }

    /// The top level fills only what an entry leaves empty: an entry's own licence wins, and a
    /// whitespace-only source counts as empty.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn installed_items_fill_only_what_the_entry_leaves_empty() {
        let dir = crate::temp_dir::TempDir::new("library-installed-empty-fields");
        let installed = dir.join("installed").join("x");
        std::fs::create_dir_all(&installed).unwrap();
        let catalog = json!({"version": 1, "licence": "CC-BY-4.0", "source": "https://example.org/pack", "items": [
            {"id": "x:one", "name": "One", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "one.glb"},
            {"id": "x:two", "name": "Two", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "two.glb",
             "licence": "CC0-1.0", "source": "   "}
        ]});
        std::fs::write(installed.join("catalog.json"), catalog.to_string()).unwrap();
        std::fs::write(installed.join("one.glb"), crate::library::testing::glb([1.0, 1.0, 0.5])).unwrap();
        std::fs::write(installed.join("two.glb"), crate::library::testing::glb([0.8, 0.8, 0.5])).unwrap();
        let items = installed_items(&dir.join(""));
        assert_eq!(ids(&items, "x:"), ["x:one", "x:two"], "the entries keep their order");
        assert_eq!((items[0].licence.as_str(), items[0].source.as_str()), ("CC-BY-4.0", "https://example.org/pack"));
        assert_eq!((items[1].licence.as_str(), items[1].source.as_str()), ("CC0-1.0", "https://example.org/pack"));
        assert!(items.iter().all(|r| r.catalog == "installed:x" && r.read_only && r.redistributable));
    }

    /// An entry the loader cannot trust still drops out on a reload: an unknown category, a
    /// reserved id, a missing file. Only the good one loads, with the package's defaults.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn installed_items_drop_entries_they_cannot_trust() {
        let dir = crate::temp_dir::TempDir::new("library-installed-untrusted");
        let installed = dir.join("installed").join("x");
        std::fs::create_dir_all(&installed).unwrap();
        let catalog = json!({"version": 1, "licence": "CC-BY-4.0", "source": "https://example.org/pack", "items": [
            {"id": "x:good", "name": "Good", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "good.glb"},
            {"id": "x:odd", "name": "Odd", "category": "Spaceships", "symbolType": "table", "placement": "floor", "file": "odd.glb"},
            {"id": "x:gone", "name": "Gone", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "gone.glb"},
            {"id": "local:x", "name": "Reserved", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "good.glb"}
        ]});
        std::fs::write(installed.join("catalog.json"), catalog.to_string()).unwrap();
        std::fs::write(installed.join("good.glb"), crate::library::testing::glb([1.0, 1.0, 0.5])).unwrap();
        let items = installed_items(&dir.join(""));
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!(ids(&items, "x:"), ["x:good"]);
        assert_eq!((items[0].licence.as_str(), items[0].source.as_str()), ("CC-BY-4.0", "https://example.org/pack"));
    }

    /// A catalog.json the loader cannot read takes nothing: no `installed/` folder, version 2,
    /// corrupt JSON and a `licence` that is not a string. None of them may panic.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn installed_items_take_nothing_from_a_catalog_they_cannot_read() {
        let good = json!({"version": 1, "licence": "CC-BY-4.0", "source": "https://example.org/pack", "items": [
            {"id": "x:one", "name": "One", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "one.glb"}
        ]});
        let cases: [(&str, Option<Value>); 4] = [
            ("none", None),
            ("v2", Some(json!({"version": 2, "licence": "CC-BY-4.0", "items": []}))),
            ("corrupt", Some(json!({"not": "json at all"}))),
            ("odd-licence", Some(json!({"version": 1, "licence": 5, "items": []}))),
        ];
        for (name, catalog) in cases {
            let dir = crate::temp_dir::TempDir::new(&format!("library-installed-unreadable-{name}"));
            let installed = dir.join("installed").join("x");
            if name != "none" {
                std::fs::create_dir_all(&installed).unwrap();
                std::fs::write(installed.join("catalog.json"), catalog.unwrap_or_default().to_string()).unwrap();
                std::fs::write(installed.join("one.glb"), crate::library::testing::glb([1.0, 1.0, 0.5])).unwrap();
            }
            assert!(installed_items(&dir.join("")).is_empty(), "{name} loaded items");
        }
    }

    /// Hostile entries are refused per entry on a reload: a size out of range, an absolute file
    /// path, an entry that is not an object. Only the good one loads, with the package's defaults.
    /// A top-level licence or source that is empty is not a default, so nothing loads at all.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn installed_items_refuse_hostile_entries_and_a_blank_top_level() {
        let dir = crate::temp_dir::TempDir::new("library-installed-hostile");
        let installed = dir.join("installed").join("y");
        std::fs::create_dir_all(&installed).unwrap();
        let catalog = json!({"version": 1, "licence": "CC-BY-4.0", "source": "https://example.org/y", "items": [
            {"id": "y:ok", "name": "Ok", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "ok.glb"},
            {"id": "y:huge", "name": "Huge", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "huge.glb",
             "size": [1.0, 1e300, 1.0]},
            {"id": "y:abs", "name": "Abs", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "/etc/passwd.glb"},
            5,
            "nope"
        ]});
        std::fs::write(installed.join("catalog.json"), catalog.to_string()).unwrap();
        std::fs::write(installed.join("ok.glb"), b"not a glb, never read here").unwrap();
        std::fs::write(installed.join("huge.glb"), b"not a glb, never read here").unwrap();
        let items = installed_items(&dir.join(""));
        assert_eq!(ids(&items, "y:"), ["y:ok"], "{items:?}");
        assert_eq!((items[0].licence.as_str(), items[0].source.as_str()), ("CC-BY-4.0", "https://example.org/y"));
        assert!(items[0].redistributable && items[0].read_only);

        let dir2 = crate::temp_dir::TempDir::new("library-installed-blank-top");
        let installed2 = dir2.join("installed").join("y");
        std::fs::create_dir_all(&installed2).unwrap();
        let catalog2 = json!({"version": 1, "licence": "", "source": "   ", "items": [
            {"id": "y:ok", "name": "Ok", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "ok.glb"}
        ]});
        std::fs::write(installed2.join("catalog.json"), catalog2.to_string()).unwrap();
        std::fs::write(installed2.join("ok.glb"), b"not a glb, never read here").unwrap();
        assert!(installed_items(&dir2.join("")).is_empty(), "a blank top-level licence is no default");
    }

    /// An entry whose file is a folder, and an entry whose file is missing, drop out on a reload;
    /// a regular file loads. No file is read, so its bytes are irrelevant.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn installed_items_drop_files_that_are_not_regular_files() {
        let dir = crate::temp_dir::TempDir::new("library-installed-irregular");
        let installed = dir.join("installed").join("w");
        std::fs::create_dir_all(&installed).unwrap();
        std::fs::create_dir_all(installed.join("a-dir.glb")).unwrap();
        let catalog = json!({"version": 1, "licence": "CC0-1.0", "source": "s", "items": [
            {"id": "w:dir", "name": "Dir", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "a-dir.glb"},
            {"id": "w:gone", "name": "Gone", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "gone.glb"},
            {"id": "w:file", "name": "File", "category": "Furniture", "symbolType": "table", "placement": "floor", "file": "real.glb"}
        ]});
        std::fs::write(installed.join("catalog.json"), catalog.to_string()).unwrap();
        std::fs::write(installed.join("real.glb"), b"not a glb, never read here").unwrap();
        let items = installed_items(&dir.join(""));
        assert_eq!(ids(&items, "w:"), ["w:file"], "{items:?}");
        assert_eq!((items[0].licence.as_str(), items[0].source.as_str()), ("CC0-1.0", "s"));
    }

    #[test]
    fn install_reply_counts_licences() {
        let dir = crate::temp_dir::TempDir::new("library-install-count-licences");
        let user = dir.join("user-dir");
        let mut s = crate::library::testing::session(&user);
        let src = dir.join("catalog");
        std::fs::create_dir_all(&src).unwrap();
        let entries = json!([
            {"id": "k:one", "name": "One", "category": "Furniture", "symbolType": "table", "placement": "floor", "licence": "CC0-1.0", "source": "pkg", "file": "one.glb"},
            {"id": "k:two", "name": "Two", "category": "Furniture", "symbolType": "table", "placement": "floor", "licence": "MIT", "source": "pkg", "file": "two.glb"}
        ]);
        std::fs::write(
            src.join("catalog.json"),
            serde_json::to_vec_pretty(&json!({"version": 1, "name": "Kits", "licence": "CC0-1.0", "source": "pkg", "items": entries})).unwrap(),
        )
        .unwrap();
        std::fs::write(src.join("one.glb"), crate::library::testing::glb([1.0, 1.0, 0.5])).unwrap();
        std::fs::write(src.join("two.glb"), crate::library::testing::glb([1.0, 1.0, 0.5])).unwrap();
        let r = crate::library::testing::run(&mut s, "library.install", json!({"path": src.to_string_lossy()}));
        assert_eq!(r["items"], json!(2));
        assert_eq!(r["licenses"], json!({"CC0-1.0": 1, "MIT": 1}));
        assert_eq!(r["version"], json!(1));
    }

    #[test]
    fn library_reply_lists_catalogs() {
        crate::library::testing::install_io();
        let dir = crate::temp_dir::TempDir::new("library-catalogs");
        let mut s = crate::library::testing::session(&dir);
        let r = crate::library::testing::run(&mut s, "library", json!({}));
        let names: Vec<String> = r["catalogs"].as_array().unwrap().iter().filter_map(|c| c["name"].as_str().map(String::from)).collect();
        assert!(names.iter().any(|n| n == "sample"));
        assert!(names.iter().any(|n| n == "builtin"));
        assert!(names.iter().any(|n| n == "user"));
        assert_eq!(names[0], "sample");
        assert_eq!(names[names.len() - 1], "user");
        assert!(r["catalogs"].as_array().unwrap().iter().all(|c| c.get("licenses").is_some()));
    }

    #[test]
    fn old_catalog_form_still_installs() {
        let dir = crate::temp_dir::TempDir::new("library-old-form");
        let user = dir.join("user-dir");
        let mut s = crate::library::testing::session(&user);
        let src = dir.join("legacy");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("catalog.json"), serde_json::to_vec_pretty(&json!({"version": 1, "items": [
            {"id": "legacy:one", "name": "One", "category": "Furniture", "symbolType": "table", "placement": "floor", "licence": "CC0-1.0", "source": "pkg", "file": "one.glb"}
        ]})).unwrap()).unwrap();
        std::fs::write(src.join("one.glb"), crate::library::testing::glb([1.0, 1.0, 0.5])).unwrap();
        let r = crate::library::testing::run(&mut s, "library.install", json!({"path": src.to_string_lossy()}));
        assert_eq!(r["catalog"], json!("installed:legacy"));
        assert_eq!(r["items"], json!(1));
        assert_eq!(r["version"], json!(1));
    }

    #[test]
    fn item_with_no_licence_anywhere_is_skipped() {
        let dir = crate::temp_dir::TempDir::new("library-no-licence");
        let user = dir.join("user-dir");
        let mut s = crate::library::testing::session(&user);
        let src = dir.join("bad");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("catalog.json"), serde_json::to_vec_pretty(&json!({"version": 1, "name": "Bad", "source": "pkg", "items": [
            {"id": "bad:one", "name": "One", "category": "Furniture", "symbolType": "table", "placement": "floor", "source": "pkg", "file": "one.glb"}
        ]})).unwrap()).unwrap();
        std::fs::write(src.join("one.glb"), crate::library::testing::glb([1.0, 1.0, 0.5])).unwrap();
        let r = crate::library::testing::run(&mut s, "library.install", json!({"path": src.to_string_lossy()}));
        assert_eq!(r["items"], json!(0));
        assert_eq!(r["skipped"].as_array().unwrap().len(), 1);
        assert!(r["skipped"][0]["reason"].as_str().unwrap().contains("no licence"));
    }

    #[test]
    fn positive_returns_none_for_non_positive_and_non_finite() {
        assert_eq!(positive(1.0), Some(1.0));
        assert_eq!(positive(0.0), None);
        assert_eq!(positive(-0.5), None);
        assert_eq!(positive(f64::NAN), None);
        assert_eq!(positive(f64::INFINITY), None);
        assert_eq!(positive(f64::NEG_INFINITY), None);
    }

    #[test]
    fn safe_relative_rejects_hostile_paths() {
        assert!(safe_relative("a.glb"));
        assert!(safe_relative("sub/a.glb"));
        assert!(!safe_relative(""));
        assert!(!safe_relative("/etc/passwd"));
        assert!(!safe_relative("C:/a.glb"));
        assert!(!safe_relative("a\\b.glb"));
        assert!(!safe_relative("../a.glb"));
        assert!(!safe_relative("./a.glb"));
        assert!(!safe_relative("a/b/.glb"));
        assert!(!safe_relative("a/b/../c.glb"));
        let long = "a".repeat(257);
        assert!(!safe_relative(&long));
    }

    #[test]
    fn capitalised_handles_edge_cases() {
        assert_eq!(capitalised(""), "");
        assert_eq!(capitalised("door"), "Door");
        assert_eq!(capitalised("Door"), "Door");
        assert_eq!(capitalised("sliding"), "Sliding");
        assert_eq!(capitalised("a"), "A");
    }

    #[test]
    fn finish_items_have_correct_uses() {
        let items = builtin_items();
        let finish_items: Vec<&ItemRecord> = items.iter().filter(|r| r.id.starts_with("finish:")).collect();
        assert_eq!(finish_items.len(), 9);
        let expected_uses: [(Finish, &[&str]); 9] = [
            (Finish::Siding, &["finish", "wall"]),
            (Finish::Shingles, &["finish", "roof"]),
            (Finish::Brick, &["finish", "wall"]),
            (Finish::Wood, &["finish", "wall", "roof", "floor"]),
            (Finish::Concrete, &["finish", "wall", "floor"]),
            (Finish::Tile, &["finish", "wall", "floor"]),
            (Finish::Carpet, &["finish", "floor"]),
            (Finish::Drywall, &["finish", "wall", "ceiling"]),
            (Finish::Plaster, &["finish", "ceiling"]),
        ];
        for (f, expected) in expected_uses {
            let item = finish_items.iter().find(|r| r.id == format!("finish:{}", f.name())).unwrap();
            let keywords: Vec<&str> = item.keywords.iter().map(|s| s.as_str()).collect();
            for k in expected {
                assert!(keywords.contains(k), "finish {} missing keyword {}", f.name(), k);
            }
        }

        #[test]
        fn entry_record_keyword_boundary() {
            let base = json!({
                "id": "k:b",
                "name": "B",
                "category": "Furniture",
                "licence": "CC0-1.0",
                "source": "s",
                "file": "b.glb"
            });
            // exactly MAX_KEYWORDS (64) keywords is accepted
            let kw64: Vec<Value> = (0..64).map(|i| Value::String(format!("kw{}", i))).collect();
            let mut e = base.clone();
            e["keywords"] = Value::Array(kw64);
            assert!(entry_record(&e, "x").is_ok());
            // 65 keywords is refused
            let kw65: Vec<Value> = (0..65).map(|i| Value::String(format!("kw{}", i))).collect();
            let mut e2 = base.clone();
            e2["keywords"] = Value::Array(kw65);
            assert!(entry_record(&e2, "x").is_err());
            // a keyword exactly at MAX_SHORT (256) chars is accepted
            let long_kw = "a".repeat(256);
            let mut e3 = base.clone();
            e3["keywords"] = json!([long_kw]);
            assert!(entry_record(&e3, "x").is_ok());
            // a keyword at 257 chars is refused
            let long_kw2 = "a".repeat(257);
            let mut e4 = base.clone();
            e4["keywords"] = json!([long_kw2]);
            assert!(entry_record(&e4, "x").is_err());
            // symbolType exactly at MAX_SHORT (256) is accepted
            let long_st = "s".repeat(256);
            let mut e5 = base.clone();
            e5["symbolType"] = json!(long_st);
            assert!(entry_record(&e5, "x").is_ok());
            // symbolType at 257 chars is refused
            let long_st2 = "s".repeat(257);
            let mut e6 = base.clone();
            e6["symbolType"] = json!(long_st2);
            assert!(entry_record(&e6, "x").is_err());
            // elevation 0.0 is accepted (unlike size, zero is allowed)
            let mut e7 = base.clone();
            e7["elevation"] = json!(0.0);
            assert!(entry_record(&e7, "x").is_ok());
        }
    }

    #[test]
    fn builtin_door_items_have_marks() {
        let items = builtin_items();
        let doors: Vec<&ItemRecord> = items.iter().filter(|r| r.id.starts_with("door:")).collect();
        assert!(!doors.is_empty());
        for r in doors {
            assert!(r.mark.is_some(), "{} has no mark", r.id);
            assert!(!r.mark.as_ref().unwrap().is_empty(), "{} has an empty mark", r.id);
        }
    }

    #[test]
    fn builtin_door_marks_match_styles() {
        let items = builtin_items();
        let doors: Vec<&ItemRecord> = items.iter().filter(|r| r.id.starts_with("door:")).collect();
        for r in doors {
            let style = r.id.strip_prefix("door:").unwrap_or_default();
            assert_eq!(r.mark.as_deref(), Some(style), "{} mark does not match style", r.id);
        }
    }

    #[test]
    fn item_type_returns_none_for_unknown_style() {
        assert_eq!(item_type(&DOOR_ITEM_TYPES, "unknown"), None);
        assert_eq!(item_type(&WINDOW_ITEM_TYPES, "unknown"), None);
        assert_eq!(item_type(&DOOR_ITEM_TYPES, ""), None);
        assert_eq!(item_type(&WINDOW_ITEM_TYPES, ""), None);
    }

    #[test]
    fn window_hopper_is_a_builtin_item() {
        let items = builtin_items();
        let r = items.iter().find(|r| r.id == "window:hopper").expect("window:hopper item");
        assert_eq!(r.window_type.as_deref(), Some("hopper"));
        assert!(WINDOW_STYLES.contains(&"hopper"));

        let mut s = Session::new();
        let mut wall = json!({"points": [[0.0, 0.0], [10.0, 0.0]]});
        s.execute("wall", &wall).expect("wall");
        assert!(s.execute("window", &json!({"wall": "w0", "offset": 5.0, "style": "hopper"})).is_ok());
    }

    #[test]
    fn every_window_style_has_an_item_type() {
        for style in WINDOW_STYLES {
            assert!(item_type(&WINDOW_ITEM_TYPES, style).is_some(), "no item type for window style {style}");
        }
        for style in DOOR_STYLES {
            assert!(item_type(&DOOR_ITEM_TYPES, style).is_some(), "no item type for door style {style}");
        }
    }

    /// A catalog entry keeps the phase 30 settings blocks it carries, and every record builder marks
    /// `redistributable` from its licence: an entry with none is refused, so it never loads.
    #[test]
    fn entry_record_sets_redistributable_and_keeps_settings() {
        let base = json!({"id": "d:outlet", "name": "Outlet", "category": "Lighting and electrical", "source": "me",
            "file": "outlet.glb", "symbolType": "device", "placement": "wall", "licence": "CC0-1.0",
            "device": {"style": "decorator", "gangs": 3, "ports": ["data", "usb"]},
            "hardware": {"finish": "brass", "size": [0.1, 0.02, 0.02]}});
        let r = entry_record(&base, "installed:x").expect("a device entry");
        assert!(r.redistributable, "CC0-1.0 ships with the app");
        assert_eq!((r.catalog.as_str(), r.read_only, r.kind), ("installed:x", true, ItemKind::Symbol));
        assert_eq!(r.folder, "Outlets and switches");
        let device = r.device.as_ref().expect("the device settings");
        assert_eq!((device.style.as_str(), device.gangs), ("decorator", 3));
        assert!(device.validate().is_ok());
        assert!(r.hardware.as_ref().is_some_and(|h| h.validate().is_ok()));

        // A licence that does not ship with the app is carried, but marked as such.
        let mut gpl = base.clone();
        gpl["licence"] = json!("GPL-3.0");
        assert!(!entry_record(&gpl, "installed:x").expect("an entry").redistributable);
        // No licence anywhere is refused, so the item never loads.
        let none = json!({"id": "d:outlet", "name": "Outlet", "category": "Lighting and electrical", "source": "me", "file": "outlet.glb"});
        assert!(entry_record(&none, "installed:x").is_err());
    }

    /// A settings block the reader cannot take refuses the whole entry (never repaired), and one it
    /// can take is carried into the record exactly as the file spelled it.
    /// A settings block that is not an object is refused for each of the three blocks: a list, a
    /// number, a string, a boolean and `null` (an absent block). An object carrying a field no
    /// reader knows is still taken, with the fields it does carry.
    #[test]
    fn entry_record_refuses_a_settings_block_that_is_not_an_object() {
        let base = json!({"id": "d:x", "name": "X", "category": "Lighting and electrical", "source": "me",
            "file": "x.glb", "symbolType": "device", "placement": "wall", "licence": "CC0-1.0"});
        for key in ["device", "hardware", "light"] {
            for bad in [json!([]), json!([{"gangs": 1}]), json!(5), json!("brass"), json!(true), json!(-1.5)] {
                let mut e = base.clone();
                e[key] = bad.clone();
                assert!(entry_record(&e, "installed:x").is_err(), "{key} = {bad} was taken");
            }
            // An absent block is not a refusal.
            let mut none = base.clone();
            none[key] = json!(null);
            assert!(entry_record(&none, "installed:x").is_ok(), "{key} = null refused");
        }
        // A field no reader knows is ignored, and the fields it does carry are kept.
        let mut ok = base.clone();
        ok["device"] = json!({"style": "decorator", "gangs": 2, "unknown": [1, 2, 3]});
        let r = entry_record(&ok, "installed:x").expect("an object block is an object block");
        let d = r.device.expect("the device settings");
        assert_eq!((d.style.as_str(), d.gangs), ("decorator", 2));
    }

    #[test]
    fn entry_record_refuses_a_hostile_settings_block() {
        let base = json!({"id": "d:sw", "name": "Switch", "category": "Lighting and electrical", "source": "me",
            "file": "sw.glb", "symbolType": "device", "placement": "wall", "licence": "CC0-1.0"});
        // A block of the wrong type, and a field of the wrong type or out of range for its type.
        for (key, v) in [
            ("device", json!([])),
            ("device", json!({"gangs": 300})),
            ("device", json!({"ports": ["usb", 5]})),
            ("hardware", json!("brass")),
            ("hardware", json!({"size": "big"})),
            ("light", json!(5)),
            ("light", json!({"lumens": "many"})),
        ] {
            let mut e = base.clone();
            e[key] = v.clone();
            assert!(entry_record(&e, "installed:x").is_err(), "{key} = {v} was taken");
        }
        // An in-range block is kept as it stands, and its own validation still holds.
        let mut ok = base.clone();
        ok["device"] = json!({"style": "decorator", "gangs": 4, "ports": ["usb", "data"]});
        ok["hardware"] = json!({"finish": "brass", "size": [0.1, 0.02, 0.02]});
        ok["light"] = json!({"kind": "spot", "lumens": 900.0, "kelvin": 3000.0, "cone": 45.0});
        let r = entry_record(&ok, "installed:x").expect("a record with all three blocks");
        assert!(r.redistributable);
        let d = r.device.expect("the device settings");
        assert_eq!(d.style, "decorator");
        assert_eq!(d.gangs, 4_u8);
        assert_eq!(d.ports, vec!["usb".to_string(), "data".to_string()]);
        assert!(d.validate().is_ok());
        assert!(r.hardware.expect("the hardware settings").validate().is_ok());
        assert!(r.light.expect("the light settings").validate().is_ok());
        // An empty block reads as the defaults the spec names, which validate.
        let mut plain = base.clone();
        plain["device"] = json!({});
        let r = entry_record(&plain, "installed:x").expect("an empty device block");
        let d = r.device.expect("the defaults");
        assert_eq!((d.style.as_str(), d.gangs, d.ports.len()), ("toggle", 1, 0));
        assert!(d.validate().is_ok());
    }
}
