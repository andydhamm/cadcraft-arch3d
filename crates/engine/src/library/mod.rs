//! The library (phase 14): one set of items from every catalog — built in, the embedded sample
//! set, installed catalogs, local folders of .glb files and the user's own items — with tags,
//! saved filters and the search history. [`Session::library`](crate::Session) holds it.
//!
//! The file readers (glTF, PNG/JPEG, the PNG encoder and the sample set) live in lower layers the
//! engine does not depend on; the apps install them with [`set_library_io`], as they install the
//! drawing readers with `cmd::file::set_io`. Without them the library lists the built-in items
//! only, and installing or adding a local catalog is refused.
//!
//! THE USER DIR is `CADCRAFT_LIBRARY_USER_DIR`, else `$XDG_DATA_HOME/cadcraft/library`, else
//! `~/.local/share/cadcraft/library` (native only; the web build keeps everything in memory). It
//! holds `state.json` (tags, saved filters, local catalogs), `installed/<name>/` (catalog.json, its
//! files and, when it is known, pack.json: where it came from), `user/<slug>.json`, `trash/<slug>.json` and `icons/<hash>.png`. Writes are atomic.
//! The crate's own unit tests never look at the real one: they pass a temporary folder to
//! [`Library::with_user_dir`].

pub mod builtin_devices;
pub mod builtin_hardware;
pub mod builtin_materials;
pub mod catalog;
#[cfg(not(target_arch = "wasm32"))]
pub mod file_index;
pub mod molding;
pub mod packs;
pub mod preview;
pub mod user;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::OnceLock;

use cadcraft_arch::library::{Category, Chip, ChipKind, FilterHistory, ItemKind, ItemRecord, Query};
use cadcraft_doc::arch::{ImageFile, ImageRgba, MAX_SYMBOL_TRIANGLES, MaterialMaps, MaterialSpec, PlanPack, SymbolMesh};
use serde::Serialize;
use serde_json::{Value, json};

pub use catalog::{Installed, Skipped};

/// The library's file readers, installed by the app.
pub struct LibraryIo {
    /// A glTF 2.0 binary (.glb) as a symbol mesh.
    pub read_glb: fn(&[u8]) -> Result<SymbolMesh, String>,
    /// A PNG or JPEG, its longer side reduced to at most the given number of pixels.
    pub read_image: fn(&[u8], u32) -> Result<ImageRgba, String>,
    /// An image as PNG bytes (empty on failure).
    pub encode_png: fn(&ImageRgba) -> Vec<u8>,
    /// The embedded sample set: `catalog.json` and the files it names.
    pub sample: fn() -> &'static [(&'static str, &'static [u8])],
}

static IO: OnceLock<LibraryIo> = OnceLock::new();

/// Install the file readers (the first call wins).
pub fn set_library_io(io: LibraryIo) {
    let _ = IO.set(io);
}

/// The installed file readers, if any.
pub fn library_io() -> Option<&'static LibraryIo> {
    IO.get()
}

/// Longest side of a picture that a drawing keeps as plain pixels.
const SMALL_IMAGE: u32 = 256;
/// Longest side of a picture file a drawing keeps.
const PICTURE_SIDE: u32 = 2048;
/// A picture file larger than this is written again as a JPEG.
const PICTURE_BYTES: usize = 4 << 20;

/// `bytes` as a picture file for the drawing: as they are when they are small enough, else reduced
/// to [`PICTURE_SIDE`] and written again.
fn picture_file(io: &LibraryIo, bytes: &[u8]) -> Result<ImageFile, String> {
    if bytes.len() <= PICTURE_BYTES
        && let Ok(file) = ImageFile::new(bytes)
        && file.size.iter().all(|s| *s <= PICTURE_SIDE)
    {
        return Ok(file);
    }
    ImageFile::of(&(io.read_image)(bytes, PICTURE_SIDE)?)
}

/// What a build without the readers says when one is needed.
pub const NO_READERS: &str = "the library's file readers are not available in this build";

/// What an installer says when there is no user dir.
#[cfg(not(target_arch = "wasm32"))]
pub const NO_FOLDER: &str = "there is no library folder (set CADCRAFT_LIBRARY_USER_DIR)";

/// The longest tag or saved filter name (characters).
pub const MAX_TAG: usize = 64;
/// The built-in tag every listing offers.
pub const FAVORITES: &str = "Favorites";
/// Most tags on one item.
const MAX_TAGS_PER_ITEM: usize = 64;
/// Most tagged items.
const MAX_TAGGED_ITEMS: usize = 100_000;
/// Most saved filters.
const MAX_FILTERS: usize = 256;
/// Most local catalogs.
#[cfg(not(target_arch = "wasm32"))]
const MAX_LOCAL_CATALOGS: usize = 64;
/// Longest search text (characters).
pub const MAX_QUERY_TEXT: usize = 1000;
/// Most chips in one query.
pub const MAX_CHIPS: usize = 32;
/// Longest chip value (characters).
const MAX_CHIP_VALUE: usize = 256;

/// The user dir from the environment `var` gives: `CADCRAFT_LIBRARY_USER_DIR`, else
/// `$XDG_DATA_HOME/cadcraft/library` (an absolute one), else `$HOME/.local/share/cadcraft/library`
/// (on Windows `%APPDATA%\CADCraft\library` when there is no HOME). An empty variable is unset.
pub fn user_dir_from(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |k: &str| var(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    set("CADCRAFT_LIBRARY_USER_DIR")
        .or_else(|| set("XDG_DATA_HOME").filter(|p| p.is_absolute()).map(|p| p.join("cadcraft").join("library")))
        .or_else(|| set("HOME").map(|h| h.join(".local").join("share").join("cadcraft").join("library")))
        .or_else(|| if cfg!(windows) { set("APPDATA").map(|a| a.join("CADCraft").join("library")) } else { None })
}

/// The user dir a new [`Library`] uses: from the process environment natively; none on the web
/// and in this crate's unit tests (which pass their own folder to [`Library::with_user_dir`]).
pub fn default_user_dir() -> Option<PathBuf> {
    if cfg!(any(test, target_arch = "wasm32")) { None } else { user_dir_from(|k| std::env::var_os(k)) }
}

/// A saved filter.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SavedFilter {
    pub name: String,
    pub query: Query,
}

/// A remembered local catalog: its folder and what it was added with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalCatalog {
    pub path: String,
    pub licence: String,
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dedupe: bool,
    /// Its items may not be passed on, whatever the licence is called.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_redistribution: bool,
}

/// Read and added only natively.
#[cfg(not(target_arch = "wasm32"))]
impl LocalCatalog {
    fn new(path: &str, licence: &str, o: &catalog::LocalOptions) -> LocalCatalog {
        LocalCatalog {
            path: path.to_string(),
            licence: licence.to_string(),
            category: o.category.name().to_string(),
            folder: o.folder.clone(),
            symbol_type: o.symbol_type.clone(),
            placement: o.placement.clone(),
            dedupe: o.dedupe,
            no_redistribution: !o.redistributable,
        }
    }

    fn options(&self) -> catalog::LocalOptions {
        catalog::LocalOptions {
            category: Category::parse(&self.category).unwrap_or(Category::Furniture),
            folder: self.folder.clone(),
            symbol_type: self.symbol_type.clone(),
            placement: self.placement.clone(),
            dedupe: self.dedupe,
            redistributable: !self.no_redistribution,
        }
    }

    /// An entry of state.json; `None` without a folder, a licence or a category that items can have.
    /// Any other option that cannot be read counts as not given, but for the one that forbids passing
    /// the items on: that is taken for a yes.
    fn from_json(v: &Value) -> Option<LocalCatalog> {
        let text = |k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(str::to_string);
        let category = v.get("category").and_then(Value::as_str).unwrap_or(Category::Furniture.name());
        Category::parse(category).filter(|c| *c != Category::User)?;
        Some(LocalCatalog {
            path: v.get("path").and_then(Value::as_str).filter(|p| !p.is_empty())?.to_string(),
            licence: text("licence")?,
            category: category.to_string(),
            folder: text("folder"),
            symbol_type: text("symbolType"),
            placement: text("placement").filter(|p| cadcraft_doc::arch::Placement::parse(p).is_some()),
            dedupe: v.get("dedupe").and_then(Value::as_bool).unwrap_or_default(),
            no_redistribution: v.get("noRedistribution").is_some_and(|f| !matches!(f, Value::Null | Value::Bool(false))),
        })
    }
}

/// state.json: tags by item id, saved filters by name, local catalogs in the order added.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
struct State {
    tags: BTreeMap<String, Vec<String>>,
    filters: Vec<SavedFilter>,
    local: Vec<LocalCatalog>,
}

/// A tag or saved filter name: non-empty, at most [`MAX_TAG`] characters, no control characters
/// and no space at either end.
pub fn check_name(what: &str, s: &str) -> Result<(), String> {
    if s.is_empty() {
        return Err(format!("the {what} is empty"));
    }
    if s.chars().count() > MAX_TAG {
        return Err(format!("the {what} is longer than {MAX_TAG} characters"));
    }
    if s.chars().any(char::is_control) {
        return Err(format!("the {what} has control characters"));
    }
    if s.trim() != s {
        return Err(format!("the {what} starts or ends with a space"));
    }
    Ok(())
}

/// A query from its JSON parts: `text` a string (at most [`MAX_QUERY_TEXT`] characters), `chips`
/// a list (at most [`MAX_CHIPS`]) of `{kind, value}` objects with a known kind and a non-empty
/// string value. Anything else is refused.
pub fn parse_query(text: Option<&Value>, chips: Option<&Value>) -> Result<Query, String> {
    let text = match text {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(t)) if t.chars().count() <= MAX_QUERY_TEXT => t.clone(),
        Some(Value::String(_)) => return Err(format!("`text` is longer than {MAX_QUERY_TEXT} characters")),
        Some(_) => return Err("`text` must be a string".into()),
    };
    let mut out = Vec::new();
    match chips {
        None | Some(Value::Null) => {}
        Some(Value::Array(list)) => {
            if list.len() > MAX_CHIPS {
                return Err(format!("more than {MAX_CHIPS} chips"));
            }
            for c in list {
                let Some(obj) = c.as_object() else { return Err("each chip must be an object {kind, value}".into()) };
                let kind = obj.get("kind").and_then(Value::as_str).ok_or("a chip's `kind` must be a string")?;
                let kind =
                    ChipKind::parse(kind).ok_or_else(|| format!("unknown chip kind `{}`", kind.chars().take(MAX_CHIP_VALUE).collect::<String>()))?;
                let value = obj.get("value").and_then(Value::as_str).ok_or("a chip's `value` must be a string")?;
                if value.is_empty() {
                    return Err("a chip's `value` is empty".into());
                }
                if value.chars().count() > MAX_CHIP_VALUE {
                    return Err(format!("a chip's `value` is longer than {MAX_CHIP_VALUE} characters"));
                }
                out.push(Chip { kind, value: value.to_string(), ..Default::default() });
            }
        }
        Some(_) => return Err("`chips` must be a list".into()),
    }
    Ok(Query { text, chips: out, ..Default::default() })
}

/// Read only from a native user dir (the web build keeps the state in memory).
#[cfg(not(target_arch = "wasm32"))]
impl State {
    /// state.json, checked entry by entry: whatever is malformed is dropped, the rest kept.
    fn from_json(v: &Value) -> State {
        let mut st = State::default();
        if let Some(tags) = v.get("tags").and_then(Value::as_object) {
            for (item, list) in tags.iter().take(MAX_TAGGED_ITEMS) {
                if item.is_empty() || item.chars().count() > 256 {
                    continue;
                }
                let mut set = BTreeSet::new();
                for t in list.as_array().map(Vec::as_slice).unwrap_or_default() {
                    if let Some(t) = t.as_str().filter(|t| check_name("tag", t).is_ok()) {
                        set.insert(t.to_string());
                    }
                }
                if !set.is_empty() {
                    st.tags.insert(item.clone(), set.into_iter().take(MAX_TAGS_PER_ITEM).collect());
                }
            }
        }
        if let Some(filters) = v.get("filters").and_then(Value::as_array) {
            for f in filters {
                let Some(name) = f.get("name").and_then(Value::as_str).filter(|n| check_name("filter name", n).is_ok()) else { continue };
                let Some(q) = f.get("query") else { continue };
                let Ok(query) = parse_query(q.get("text"), q.get("chips")) else { continue };
                if st.filters.len() < MAX_FILTERS && !st.filters.iter().any(|s| s.name == name) {
                    st.filters.push(SavedFilter { name: name.to_string(), query });
                }
            }
            st.filters.sort_by(|a, b| a.name.cmp(&b.name));
        }
        if let Some(local) = v.get("local").and_then(Value::as_array) {
            for l in local.iter().filter_map(LocalCatalog::from_json) {
                if st.local.len() < MAX_LOCAL_CATALOGS && !st.local.iter().any(|x| x.path == l.path) {
                    st.local.push(l);
                }
            }
        }
        st
    }
}

/// A model or a picture and where it was read.
struct Kept<T> {
    from: Origin,
    value: T,
}

/// Where an item's model or picture comes from.
#[derive(PartialEq)]
enum Origin {
    /// The program or the item's settings, until the catalogs are read again.
    Settings,
    /// A file on disk as it was.
    #[cfg(not(target_arch = "wasm32"))]
    File(PathBuf, file_index::FileStamp),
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

/// Every catalog's items, with tags, saved filters and the search history.
pub struct Library {
    user_dir: Option<PathBuf>,
    state: State,
    /// Every catalog merged, sorted by id (an id taken by an earlier catalog drops a later one:
    /// built in, sample, installed, local, user).
    items: Vec<ItemRecord>,
    sample: Vec<ItemRecord>,
    installed: Vec<ItemRecord>,
    /// Where the installed catalogs came from, by name, for those that say it.
    origins: BTreeMap<String, PackOrigin>,
    /// Each remembered local catalog's items, by its path.
    locals: Vec<(String, Vec<ItemRecord>)>,
    /// The user dir's user items.
    user: Vec<ItemRecord>,
    /// User items added in memory ([`Library::add_user_item`]; the only store on the web).
    added: Vec<ItemRecord>,
    symbols: BTreeMap<String, Kept<SymbolMesh>>,
    images: BTreeMap<String, Kept<ImageRgba>>,
    /// The files of the local catalogs that need not be read again.
    #[cfg(not(target_arch = "wasm32"))]
    files: Option<file_index::FileIndex>,
    /// Whether the readers were installed when the catalogs were last read.
    io_seen: bool,
    /// The search history `library` pushes and Back and Forward step.
    pub history: FilterHistory,
}

impl Default for Library {
    fn default() -> Self {
        Library::new()
    }
}

impl Library {
    fn material_image(spec: &MaterialSpec) -> ImageRgba {
        if let Some(pattern) = &spec.pattern {
            let img = cadcraft_arch3d::texture_pattern::pattern_image(pattern);
            if img.is_valid() {
                return cadcraft_arch3d::icon::thumbnail(&img, 256);
            }
        }
        cadcraft_arch3d::icon::solid(spec.colour, 256)
    }

    /// The library with the [`default_user_dir`].
    pub fn new() -> Library {
        Library::with_user_dir(default_user_dir())
    }

    /// The library with its user dir at `dir` (`None`: nothing is read or written, everything
    /// stays in memory). Reads every catalog.
    pub fn with_user_dir(dir: Option<PathBuf>) -> Library {
        let mut lib = Library {
            user_dir: dir,
            state: State::default(),
            items: Vec::new(),
            sample: Vec::new(),
            installed: Vec::new(),
            origins: BTreeMap::new(),
            locals: Vec::new(),
            user: Vec::new(),
            added: Vec::new(),
            symbols: BTreeMap::new(),
            images: BTreeMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            files: None,
            io_seen: false,
            history: FilterHistory::default(),
        };
        lib.reload();
        lib
    }

    /// Every item of every catalog, sorted by id.
    pub fn items(&self) -> &[ItemRecord] {
        &self.items
    }

    /// The item `id`.
    pub fn item(&self, id: &str) -> Option<&ItemRecord> {
        self.items.binary_search_by(|r| r.id.as_str().cmp(id)).ok().and_then(|i| self.items.get(i))
    }

    /// Summary for each catalog source: sample, builtin, installed, local and user.
    pub fn catalogs_summary(&self) -> Vec<Value> {
        let mut out = Vec::new();
        let count_and_licences = |items: &[ItemRecord]| {
            let mut licences = BTreeMap::new();
            for r in items {
                *licences.entry(r.licence.clone()).or_insert(0usize) += 1;
            }
            (items.len(), licences)
        };

        if let Some(io) = library_io() {
            let sample = self.sample.clone();
            let (items, licences) = count_and_licences(&sample);
            out.push(json!({"name": "sample", "items": items, "licenses": licences, "readOnly": true}));
        }

        let builtins = catalog::builtin_items();
        let (items, licences) = count_and_licences(&builtins);
        out.push(json!({"name": "builtin", "items": items, "licenses": licences, "readOnly": true}));

        let mut installed: BTreeMap<String, Vec<ItemRecord>> = BTreeMap::new();
        for item in &self.installed {
            installed.entry(item.catalog.clone()).or_default().push(item.clone());
        }
        for (name, items) in installed {
            let (items, licences) = count_and_licences(&items);
            out.push(json!({"name": name, "items": items, "licenses": licences, "readOnly": true}));
        }

        for (path, items) in &self.locals {
            let (items, licences) = count_and_licences(items);
            out.push(json!({"name": path.clone(), "items": items, "licenses": licences, "readOnly": true}));
        }

        let mut user_items = self.user.clone();
        user_items.extend(self.added.iter().cloned().filter(|r| r.catalog == "user"));
        let (items, licences) = count_and_licences(&user_items);
        out.push(json!({"name": "user", "items": items, "licenses": licences, "readOnly": false}));
        out
    }

    /// Where the installed catalog `name` came from, when that is known.
    /// A name that differs by case alone is the same one: on some systems it is the same folder.
    pub fn pack_origin(&self, name: &str) -> Option<&PlanPack> {
        self.origin_of(name).map(|o| &o.pack)
    }

    /// Where the catalog `name` was downloaded from; `None` for one that was installed from a folder, whatever was said of it.
    pub fn downloaded_from(&self, name: &str) -> Option<&PlanPack> {
        self.origin_of(name).filter(|o| o.downloaded).map(|o| &o.pack)
    }

    fn origin_of(&self, name: &str) -> Option<&PackOrigin> {
        self.origins.get(name).or_else(|| self.origins.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, o)| o))
    }

    /// Whether any installed catalog says where it came from.
    pub(crate) fn knows_origins(&self) -> bool {
        !self.origins.is_empty()
    }

    /// Whether a catalog `name` is installed, whatever its case.
    pub fn has_catalog(&self, name: &str) -> bool {
        let same = |r: &ItemRecord| r.catalog.strip_prefix("installed:").is_some_and(|n| n.eq_ignore_ascii_case(name));
        self.pack_origin(name).is_some() || self.installed.iter().any(same)
    }

    /// The ids an installed catalog `name` may not take, each with the catalog that has it.
    pub fn ids_beside(&self, name: &str) -> BTreeMap<String, String> {
        let own = format!("installed:{name}");
        self.items.iter().filter(|r| !r.catalog.eq_ignore_ascii_case(&own)).map(|r| (r.id.clone(), r.catalog.clone())).collect()
    }

    /// The user dir, if there is one.
    pub fn user_dir(&self) -> Option<PathBuf> {
        self.user_dir.clone()
    }

    /// A user copy and the record of the item it copies, when it copies one: the copy carries its own
    /// settings (decision 148) while placing code reads the source's kind from the source record.
    /// `None` for any item that is not a user item.
    pub fn resolved(&self, id: &str) -> Option<(ItemRecord, Option<ItemRecord>)> {
        let record = self.item(id)?.clone();
        if !record.id.starts_with("user:") {
            return None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let source = match self.user_dir.as_deref() {
            Some(dir) => user::read_user_file(dir, &record.id).ok().and_then(|file| file.source_item).and_then(|source| self.item(&source).cloned()),
            None => None,
        };
        #[cfg(target_arch = "wasm32")]
        let source = None;
        Some((record, source))
    }

    /// Re-read state.json and the sample, installed, local and user catalogs. Models and pictures
    /// whose files are as they were are kept, everything else is read again when it is asked for.
    pub fn reload(&mut self) {
        let io = library_io();
        self.io_seen = io.is_some();
        self.state = self.read_state();
        self.sample = io.map(|io| catalog::sample_items((io.sample)())).unwrap_or_default();
        self.read_dir_catalogs(io);
        self.rebuild();
        self.fill_material_specs();
        self.forget_changed();
    }

    /// Drop the models and pictures read from a file that is no longer the item's, or no longer as it
    /// was.
    fn forget_changed(&mut self) {
        let (mut symbols, mut images) = (std::mem::take(&mut self.symbols), std::mem::take(&mut self.images));
        let same = |id: &str, from: &Origin| *from != Origin::Settings && self.origin(id).as_ref() == Some(from);
        symbols.retain(|id, k| same(id, &k.from));
        images.retain(|id, k| same(id, &k.from));
        (self.symbols, self.images) = (symbols, images);
    }

    /// Where item `id` comes from now; `None` for a file that is gone or changed a moment ago, of
    /// which nothing is kept.
    fn origin(&self, id: &str) -> Option<Origin> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = self.item(id).and_then(|r| self.item_path(r, &r.catalog, r.file.as_deref()).ok()) {
            let stamp = file_index::FileStamp::settled(&path)?;
            return Some(Origin::File(path, stamp));
        }
        self.item(id).map(|_| Origin::Settings)
    }

    /// Fill in material specs for sample/installed/user items of kind Material that lack one.
    fn fill_material_specs(&mut self) {
        let is_ours = |catalog: &str| matches!(catalog, "sample" | "user") || catalog.starts_with("installed:");
        for r in &mut self.items {
            if r.kind == ItemKind::Material && r.material.is_none() && is_ours(&r.catalog) {
                let class = cadcraft_arch::material_library::class_of_keywords(&r.keywords);
                r.material = Some(MaterialSpec { class: class.to_string(), texture: Some(r.id.clone()), size: [1.0, 1.0], ..Default::default() });
            }
        }
    }

    /// Re-read the catalogs if the readers were installed since they were last read (an app that
    /// made its session before installing them still gets the sample set).
    pub fn sync_io(&mut self) {
        if library_io().is_some() != self.io_seen {
            self.reload();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read_state(&self) -> State {
        let Some(dir) = &self.user_dir else { return State::default() };
        let path = dir.join("state.json");
        if std::fs::symlink_metadata(&path).is_err() {
            return State::default();
        }
        match crate::capped_read::read_capped(&path, catalog::MAX_CATALOG_BYTES)
            .map_err(|e| e.to_string())
            .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()))
        {
            Ok(v) => State::from_json(&v),
            Err(e) => {
                log::warn!("library: {}: {e}", path.display());
                State::default()
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn read_state(&self) -> State {
        self.state.clone()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read_dir_catalogs(&mut self, io: Option<&LibraryIo>) {
        let Some(dir) = self.user_dir.clone() else {
            self.installed.clear();
            self.origins.clear();
            self.user.clear();
            self.locals.clear();
            return;
        };
        self.installed = catalog::installed_items(&dir);
        self.origins = catalog::installed_origins(&dir);
        self.user = catalog::user_items(&dir);
        self.locals = match io {
            Some(io) => {
                let mut files = self.files.take().unwrap_or_else(|| file_index::FileIndex::load(&dir));
                files.keep_under(&self.state.local.iter().map(|l| std::path::Path::new(&l.path)).collect::<Vec<_>>());
                let mut used = BTreeSet::new();
                for r in catalog::builtin_items()
                    .into_iter()
                    .chain(self.sample.iter().cloned())
                    .chain(self.installed.iter().cloned())
                    .chain(self.user.iter().cloned())
                {
                    used.insert(r.id.clone());
                }
                let locals = self
                    .state
                    .local
                    .iter()
                    .map(|l| {
                        let read = catalog::local_items_with_options(io, std::path::Path::new(&l.path), &l.licence, l.options(), &mut files);
                        let items = read.map(|(items, _)| items);
                        let items = items.unwrap_or_else(|e| {
                            log::warn!("library: local catalog {}: {e}", l.path);
                            Vec::new()
                        });
                        (l.path.clone(), Self::unique_local_ids(items, &mut used))
                    })
                    .collect();
                files.save(&dir);
                self.files = Some(files);
                locals
            }
            None => Vec::new(),
        };
    }

    #[cfg(target_arch = "wasm32")]
    fn read_dir_catalogs(&mut self, _io: Option<&LibraryIo>) {}

    /// Ensure local IDs are unique while preserving the same file record content. A later item with
    /// a taken ID gets a `-2`, `-3`, ... suffix, just like an in-memory reload.
    fn unique_local_ids(mut items: Vec<ItemRecord>, used: &mut BTreeSet<String>) -> Vec<ItemRecord> {
        for r in &mut items {
            let mut base = r.id.clone();
            let mut i = 2usize;
            while used.contains(&base) {
                base = format!("{}-{i}", r.id);
                i += 1;
            }
            used.insert(base.clone());
            r.id = base;
        }
        items
    }

    /// Merge the catalogs into `items`: earlier catalogs keep a contested id, tags come from
    /// state.json, the result is sorted by id.
    fn rebuild(&mut self) {
        let mut seen = BTreeSet::new();
        let mut items = Vec::new();
        let locals = self.locals.iter().flat_map(|(_, items)| items.iter());
        for r in catalog::builtin_items()
            .into_iter()
            .chain(self.sample.iter().cloned())
            .chain(self.installed.iter().cloned())
            .chain(locals.cloned())
            .chain(self.user.iter().cloned())
            .chain(self.added.iter().cloned())
        {
            if seen.insert(r.id.clone()) {
                items.push(r);
            }
        }
        for r in &mut items {
            r.tags = self.state.tags.get(&r.id).cloned().unwrap_or_default();
        }
        items.sort_by(|a, b| a.id.cmp(&b.id));
        self.items = items;
    }

    /// Add (or replace, by id) a user item kept in memory: catalog `user`, editable.
    pub fn add_user_item(&mut self, mut rec: ItemRecord) {
        rec.catalog = "user".to_string();
        rec.read_only = false;
        rec.redistributable = cadcraft_arch::library::redistributable(&rec.licence);
        self.added.retain(|r| r.id != rec.id);
        self.added.push(rec);
        self.rebuild();
    }

    /// Remove a user item kept in memory; whether there was one.
    pub fn remove_user_item(&mut self, id: &str) -> bool {
        let before = self.added.len();
        self.added.retain(|r| r.id != id);
        let removed = self.added.len() != before;
        if removed {
            self.rebuild();
        }
        removed
    }

    /// The material spec of item `id`, if it has one.
    pub fn material_spec(&self, id: &str) -> Option<MaterialSpec> {
        self.item(id).and_then(|r| r.material.clone())
    }

    /// The item `id`'s file from its catalog. An item without a licence never loads.
    pub fn file_bytes(&self, id: &str) -> Result<Vec<u8>, String> {
        let r = self.item(id).ok_or_else(|| format!("no library item `{id}`"))?;
        if r.licence.trim().is_empty() {
            return Err(format!("`{id}` has no licence, so it never loads"));
        }
        let file = r.file.as_deref().filter(|f| !f.is_empty());
        match r.catalog.as_str() {
            "builtin" => {
                let picture = file.and_then(builtin_materials::picture).ok_or_else(|| format!("`{id}` is built in: it has no file"))?;
                Ok(picture.to_vec())
            }
            "sample" => {
                let io = library_io().ok_or(NO_READERS)?;
                let file = file.ok_or_else(|| format!("`{id}` has no file"))?;
                (io.sample)().iter().find(|(name, _)| *name == file).map(|(_, b)| b.to_vec()).ok_or_else(|| format!("the sample set has no {file}"))
            }
            other => self.dir_file(r, other, file),
        }
    }

    /// The item `id`'s companion normal map, if it has one. Reads alongside the item's file and
    /// respects the same catalogue and licence rules as [`Library::file_bytes`].
    pub fn normal_map_bytes(&self, id: &str) -> Result<Option<Vec<u8>>, String> {
        let r = self.item(id).ok_or_else(|| format!("no library item `{id}`"))?;
        match r.normal_map.as_deref().filter(|f| !f.is_empty()) {
            Some(file) => self.companion(r, file),
            None => Ok(None),
        }
    }

    /// The file `file` that belongs to `r` beside its own; `None` for a built-in item.
    fn companion(&self, r: &ItemRecord, file: &str) -> Result<Option<Vec<u8>>, String> {
        if r.licence.trim().is_empty() {
            return Err(format!("`{}` has no licence, so it never loads", r.id));
        }
        match r.catalog.as_str() {
            "builtin" => Ok(builtin_materials::picture(file).map(<[u8]>::to_vec)),
            "sample" => {
                let io = library_io().ok_or(NO_READERS)?;
                (io.sample)()
                    .iter()
                    .find(|(name, _)| *name == file)
                    .map(|(_, b)| Some(b.to_vec()))
                    .ok_or_else(|| format!("the sample set has no {file}"))
            }
            other => self.dir_file(r, other, Some(file)).map(Some),
        }
    }

    /// Every file of `r` that can be read, by its name in the record.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn item_files(&self, r: &ItemRecord) -> Vec<(String, Vec<u8>)> {
        let maps = r.maps.entries().into_iter().filter_map(|(_, file)| file).chain(r.normal_map.as_deref());
        let own = r.file.as_deref().and_then(|f| Some((f.to_string(), self.file_bytes(&r.id).ok()?)));
        let maps = maps.filter_map(|f| Some((f.to_string(), self.companion(r, f).ok()??)));
        own.into_iter().chain(maps).filter(|(f, _)| catalog::safe_relative(f)).collect()
    }

    /// The pictures of material item `id` as files the drawing keeps: its colour under `id` and,
    /// for a scanned material, every map under `id:<kind>`, with the map keys the material's spec
    /// gets. A height map without a normal map gives one. Empty for a material without a file or
    /// whose colour is a small image and all it has ([`Library::image`] serves it).
    pub fn material_files(&self, id: &str, size: [f64; 2]) -> Result<(Vec<(String, ImageFile)>, MaterialMaps), String> {
        let r = self.item(id).ok_or_else(|| format!("no library item `{id}`"))?;
        let mut keys = MaterialMaps::default();
        if r.file.is_none() {
            return Ok((Vec::new(), keys));
        }
        let io = library_io().ok_or(NO_READERS)?;
        let mut files = vec![(id.to_string(), picture_file(io, &self.file_bytes(id)?)?)];
        if r.maps.is_empty() {
            files.retain(|(_, f)| f.size.iter().any(|s| *s > SMALL_IMAGE));
            return Ok((files, keys));
        }
        (keys.normal_down, keys.grain_up) = (r.maps.normal_down, r.maps.grain_up);
        for (kind, file) in r.maps.entries() {
            let Some(bytes) = file.map(|f| self.companion(r, f)).transpose()?.flatten() else { continue };
            let key = format!("{id}:{}", kind.trim_end_matches("Map"));
            files.push((key.clone(), picture_file(io, &bytes).map_err(|e| format!("`{id}`'s {kind}: {e}"))?));
            keys.set(kind, Some(key));
        }
        if let (None, Some(height)) = (&keys.normal_map, &keys.height_map) {
            let picture = files.iter().find(|(k, _)| k == height).and_then(|(_, f)| f.decode()).ok_or("the height map cannot be read")?;
            // The relief of a tile, a board or a brick: about a fiftieth of the shorter repeat.
            let depth = size[0].min(size[1]) * 0.02;
            let normal = cadcraft_arch3d::texture::normal_from_height(&picture, [(depth / size[0]) as f32, (depth / size[1]) as f32]);
            let key = format!("{id}:normal");
            files.push((key.clone(), ImageFile::of(&normal)?));
            keys.normal_map = Some(key);
            keys.normal_down = false;
        }
        Ok((files, keys))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn dir_file(&self, r: &ItemRecord, catalog_name: &str, file: Option<&str>) -> Result<Vec<u8>, String> {
        catalog::read_item_file(&self.item_path(r, catalog_name, file)?)
    }

    /// Where the file `file` of `r` is.
    #[cfg(not(target_arch = "wasm32"))]
    fn item_path(&self, r: &ItemRecord, catalog_name: &str, file: Option<&str>) -> Result<PathBuf, String> {
        let id = &r.id;
        if catalog_name == "local" {
            return Ok(PathBuf::from(&r.source));
        }
        let dir = self.user_dir.as_ref().ok_or_else(|| format!("`{id}`'s catalog has no folder"))?;
        let file = file.filter(|f| catalog::safe_relative(f)).ok_or_else(|| format!("`{id}` has no file"))?;
        if let Some(name) = catalog_name.strip_prefix("installed:") {
            return Ok(catalog::join_relative(&dir.join("installed").join(name), file));
        }
        if catalog_name == "user" {
            return Ok(catalog::join_relative(&dir.join("user"), file));
        }
        Err(format!("`{id}` is in an unknown catalog"))
    }

    #[cfg(target_arch = "wasm32")]
    fn dir_file(&self, r: &ItemRecord, _catalog_name: &str, _file: Option<&str>) -> Result<Vec<u8>, String> {
        Err(format!("`{}`'s file is not available in the web build", r.id))
    }

    /// The symbol mesh of item `id` (kind symbol), read once as long as its file does not change.
    pub fn symbol(&mut self, id: &str) -> Result<SymbolMesh, String> {
        if let Some(mesh) = self.hardware_symbol(id) {
            return mesh;
        }
        self.sync_io();
        let from = self.origin(id);
        if let Some(m) = self.symbols.get(id).filter(|k| Some(&k.from) == from.as_ref()) {
            return Ok(m.value.clone());
        }
        let r = self.item(id).ok_or_else(|| format!("no library item `{id}`"))?;
        if r.kind != ItemKind::Symbol {
            return Err(format!("`{id}` is not a 3D symbol"));
        }
        let io = library_io().ok_or(NO_READERS)?;
        let bytes = self.file_bytes(id)?;
        let mesh = (io.read_glb)(&bytes)?;
        if mesh.triangles() > MAX_SYMBOL_TRIANGLES {
            return Err(format!("`{id}` has more than {MAX_SYMBOL_TRIANGLES} triangles"));
        }
        self.resize_local(id, mesh.extents());
        if let Some(from) = from {
            self.symbols.insert(id.to_string(), Kept { from, value: mesh.clone() });
        }
        Ok(mesh)
    }

    /// Give the local item `id` the size its model has now: the file may have changed since the
    /// folder was read.
    fn resize_local(&mut self, id: &str, size: [f64; 3]) {
        let of_folders = self.locals.iter_mut().flat_map(|(_, items)| items);
        for r in self.items.iter_mut().chain(of_folders).filter(|r| r.catalog == "local" && r.id == id) {
            r.size = Some(size).filter(|s| s.iter().all(|v| v.is_finite() && *v >= 0.0));
        }
    }

    /// The symbol mesh of the item of `rec` and the size it is placed with: the record's, or the
    /// item's own when the record has it from there and the item's file has changed since.
    pub fn symbol_and_size(&mut self, rec: &ItemRecord) -> Result<(SymbolMesh, [f64; 3]), String> {
        let before = self.item(&rec.id).and_then(|r| r.size);
        let mesh = self.symbol(&rec.id)?;
        let size = if rec.size == before { self.item(&rec.id).and_then(|r| r.size) } else { rec.size };
        let size = size.unwrap_or_else(|| mesh.extents());
        Ok((mesh, size))
    }

    /// The generated mesh of a hardware item: a `hardware:` id, or a user copy whose `of` (or
    /// `source`) names one, with the record's finish and size. `None` when `id` is neither.
    fn hardware_symbol(&self, id: &str) -> Option<Result<SymbolMesh, String>> {
        use cadcraft_arch::cabinet_hardware as hw;
        let rec = self.item(id);
        let settings = rec.and_then(|r| r.hardware.as_ref());
        let finish = settings.map_or("satin-nickel", |h| h.finish.as_str());
        let size = settings.and_then(|h| h.size);
        let of = rec
            .filter(|r| r.catalog == "user")
            .and_then(|r| [r.of.as_deref(), Some(r.source.as_str())].into_iter().flatten().find(|s| s.starts_with("hardware:")));
        // A copy made with Copy to User Catalog names its source only in its file.
        let copied = if of.is_none() && id.starts_with("user:") { self.resolved(id).and_then(|(_, src)| src).map(|s| s.id) } else { None };
        let base = if id.starts_with("hardware:") { id } else { of.or(copied.as_deref().filter(|s| s.starts_with("hardware:")))? };
        // A door set has no size of its own to change: its icon mesh is fixed.
        let mesh = if hw::DOOR_SETS.iter().any(|(d, _)| *d == base) { hw::door_set_mesh(base, finish) } else { hw::mesh(base, finish, size) };
        Some(mesh.ok_or_else(|| format!("`{id}` has no hardware mesh for finish `{finish}` and this size")))
    }

    /// The image of item `id` (materials at most 256 px, backdrops 1024 px), read once as long as its file does
    /// not change.
    pub fn image(&mut self, id: &str) -> Result<ImageRgba, String> {
        self.sync_io();
        let from = self.origin(id);
        if let Some(i) = self.images.get(id).filter(|k| Some(&k.from) == from.as_ref()) {
            return Ok(i.value.clone());
        }
        let r = self.item(id).ok_or_else(|| format!("no library item `{id}`"))?;
        // A user copy of a material is a group whose `of` says so.
        let kind = if r.kind == ItemKind::Group && r.of.as_deref() == Some("material") { ItemKind::Material } else { r.kind };
        let side = match kind {
            ItemKind::Material => 256,
            ItemKind::Backdrop if r.file.is_some() => 1024,
            _ => return Err(format!("`{id}` is not an image")),
        };
        let img = if kind == ItemKind::Material && r.file.is_none() {
            let spec = r.material.as_ref().ok_or_else(|| format!("`{id}` has no material spec"))?;
            Self::material_image(spec)
        } else {
            let io = library_io().ok_or(NO_READERS)?;
            let bytes = self.file_bytes(id)?;
            if r.kind == ItemKind::Backdrop && r.file.as_deref().is_some_and(|f| f.to_ascii_lowercase().ends_with(".hdr")) {
                let hdr = cadcraft_arch::hdr::read_hdr(&bytes).map_err(|e| format!("`{id}` is not a valid HDR image: {e}"))?;
                cadcraft_arch::hdr::display_image(&hdr, side)
            } else {
                (io.read_image)(&bytes, side)?
            }
        };
        if !img.is_valid() {
            return Err(format!("`{id}`'s image is not valid"));
        }
        if let Some(from) = from {
            self.images.insert(id.to_string(), Kept { from, value: img.clone() });
        }
        Ok(img)
    }

    /// Every tag in use, [`FAVORITES`] first (always offered), then by name.
    pub fn tags(&self) -> Vec<String> {
        let used: BTreeSet<&String> = self.state.tags.values().flatten().filter(|t| t.as_str() != FAVORITES).collect();
        std::iter::once(FAVORITES.to_string()).chain(used.into_iter().cloned()).collect()
    }

    /// Add (`on`) or remove a tag on item `item`, saved in state.json; the item's tags after.
    pub fn set_tag(&mut self, item: &str, tag: &str, on: bool) -> Result<Vec<String>, String> {
        if self.item(item).is_none() {
            return Err(format!("no library item `{item}`"));
        }
        check_name("tag", tag)?;
        let mut st = self.state.clone();
        let list = st.tags.entry(item.to_string()).or_default();
        let mut set: BTreeSet<String> = list.drain(..).collect();
        if on {
            set.insert(tag.to_string());
            if set.len() > MAX_TAGS_PER_ITEM {
                return Err(format!("an item takes at most {MAX_TAGS_PER_ITEM} tags"));
            }
        } else {
            set.remove(tag);
        }
        let after: Vec<String> = set.into_iter().collect();
        if after.is_empty() {
            st.tags.remove(item);
        } else {
            *list = after.clone();
        }
        if st.tags.len() > MAX_TAGGED_ITEMS {
            return Err(format!("at most {MAX_TAGGED_ITEMS} items can be tagged"));
        }
        self.write_state(st)?;
        self.rebuild();
        Ok(after)
    }

    /// The saved filters, by name.
    pub fn filters(&self) -> &[SavedFilter] {
        &self.state.filters
    }

    /// The saved filter `name`'s query.
    pub fn filter(&self, name: &str) -> Option<&Query> {
        self.state.filters.iter().find(|f| f.name == name).map(|f| &f.query)
    }

    /// Save `query` under `name` (replacing a filter of that name), in state.json.
    pub fn save_filter(&mut self, name: &str, query: Query) -> Result<(), String> {
        check_name("filter name", name)?;
        let mut st = self.state.clone();
        st.filters.retain(|f| f.name != name);
        if st.filters.len() >= MAX_FILTERS {
            return Err(format!("at most {MAX_FILTERS} filters can be saved"));
        }
        st.filters.push(SavedFilter { name: name.to_string(), query });
        st.filters.sort_by(|a, b| a.name.cmp(&b.name));
        self.write_state(st)
    }

    /// Delete the saved filter `name`.
    pub fn delete_filter(&mut self, name: &str) -> Result<(), String> {
        if self.filter(name).is_none() {
            return Err(format!("no saved filter `{name}`"));
        }
        let mut st = self.state.clone();
        st.filters.retain(|f| f.name != name);
        self.write_state(st)
    }

    /// The remembered local catalogs.
    pub fn local_catalogs(&self) -> &[LocalCatalog] {
        &self.state.local
    }

    /// Make `st` the state, writing state.json first (atomically) when there is a user dir.
    fn write_state(&mut self, st: State) -> Result<(), String> {
        self.persist(&st)?;
        self.state = st;
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn persist(&self, st: &State) -> Result<(), String> {
        let Some(dir) = &self.user_dir else { return Ok(()) };
        let text = serde_json::to_vec_pretty(st).map_err(|e| e.to_string())?;
        let path = dir.join("state.json");
        crate::atomic_write::write_atomic_making_folders(&path, &text)
            .map_err(|e| format!("cannot save the library state to {}: {e}", path.display()))
    }

    #[cfg(target_arch = "wasm32")]
    fn persist(&self, _st: &State) -> Result<(), String> {
        Ok(())
    }

    /// Whether `id` belongs to an item of a catalog other than `catalog`.
    #[cfg(not(target_arch = "wasm32"))]
    fn taken_elsewhere(&self, id: &str, catalog: &str) -> Option<String> {
        self.item(id).filter(|r| !r.catalog.eq_ignore_ascii_case(catalog)).map(|r| r.catalog.clone())
    }

    /// `library.install`: copy the catalog in folder `from` into the user dir and reload.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn install(&mut self, from: &std::path::Path) -> Result<Installed, String> {
        self.install_from(from, None)
    }

    /// [`Library::install`] with where the catalog can be downloaded: a drawing that uses its items then lists it. The
    /// name in `origin` is not looked at.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn install_from(&mut self, from: &std::path::Path, origin: Option<&PlanPack>) -> Result<Installed, String> {
        let io = library_io().ok_or(NO_READERS)?;
        let dir = self.user_dir.clone().ok_or(NO_FOLDER)?;
        let how = catalog::InstallHow {
            taken: &|id, cat| self.taken_elsewhere(id, cat),
            origin,
            downloaded: false,
            name: None,
            go_on: &|_, _| true,
            // Whoever names a folder on this machine means it.
            replace: &|_| Ok(()),
        };
        let done = catalog::install(io, &dir, from, &how)?;
        self.reload();
        Ok(done)
    }

    /// `library.local`: read the .glb files under `path` as the local catalog, remember it in
    /// state.json; the number of items it added and the files it skipped.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn add_local_with_options(
        &mut self,
        path: &std::path::Path,
        licence: &str,
        opts: catalog::LocalOptions,
    ) -> Result<(usize, Vec<Skipped>), String> {
        let io = library_io().ok_or(NO_READERS)?;
        let meta = std::fs::metadata(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        if !meta.is_dir() {
            return Err(format!("{} is not a folder", path.display()));
        }
        let root = std::fs::canonicalize(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        let key = root.to_str().ok_or("the folder's path is not UTF-8")?.to_string();
        let entry = LocalCatalog::new(&key, licence, &opts);
        let mut files = self.files.take().unwrap_or_default();
        let read = catalog::local_items_with_options(io, &root, licence, opts, &mut files);
        if let Some(dir) = &self.user_dir {
            files.save(dir);
        }
        self.files = Some(files);
        let (found, skipped) = read?;
        self.locals.retain(|(p, _)| *p != key);
        let mut used = BTreeSet::new();
        for r in self.items.iter().filter(|r| r.catalog != "local") {
            used.insert(r.id.clone());
        }
        for (_, list) in &self.locals {
            for r in list {
                used.insert(r.id.clone());
            }
        }
        let items = Self::unique_local_ids(found, &mut used);
        let mut st = self.state.clone();
        if let Some(l) = st.local.iter_mut().find(|l| l.path == key) {
            *l = entry;
        } else if st.local.len() >= MAX_LOCAL_CATALOGS {
            return Err(format!("at most {MAX_LOCAL_CATALOGS} local catalogs"));
        } else {
            st.local.push(entry);
        }
        self.write_state(st)?;
        let n = items.len();
        self.locals.push((key, items));
        self.rebuild();
        self.forget_changed();
        Ok((n, skipped))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn add_local(&mut self, path: &std::path::Path, licence: &str, category: Category) -> Result<(usize, Vec<Skipped>), String> {
        self.add_local_with_options(path, licence, catalog::LocalOptions { category, ..Default::default() })
    }

    #[cfg(target_arch = "wasm32")]
    pub fn install(&mut self, from: &std::path::Path) -> Result<Installed, String> {
        self.install_from(from, None)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn install_from(&mut self, _from: &std::path::Path, _origin: Option<&PlanPack>) -> Result<Installed, String> {
        Err("installing a catalog needs a file system: not available in the web build".into())
    }

    /// `library.local` with options: not available in the web build.
    #[cfg(target_arch = "wasm32")]
    pub fn add_local_with_options(
        &mut self,
        _path: &std::path::Path,
        _licence: &str,
        _opts: catalog::LocalOptions,
    ) -> Result<(usize, Vec<Skipped>), String> {
        Err("a local catalog needs a file system: not available in the web build".into())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn add_local(&mut self, _path: &std::path::Path, _licence: &str, _category: Category) -> Result<(usize, Vec<Skipped>), String> {
        Err("a local catalog needs a file system: not available in the web build".into())
    }
}

#[cfg(test)]
pub(crate) mod testing {
    //! The library readers every engine unit test installs. A `OnceLock` keeps the first
    //! [`set_library_io`], so tests never install another: they call [`install_io`].

    use super::*;
    use cadcraft_doc::arch::{SymbolPart, fnv1a64_hex};

    /// How many times [`fake_glb`] has read each file's bytes.
    static READS: std::sync::Mutex<BTreeMap<Vec<u8>, usize>> = std::sync::Mutex::new(BTreeMap::new());

    /// How many times a file holding `bytes` was read.
    pub(crate) fn reads(bytes: &[u8]) -> usize {
        READS.lock().unwrap().get(bytes).copied().unwrap_or_default()
    }

    /// Install the test readers: the real sample set, image decoder and PNG encoder, and a fake
    /// glTF reader ([`fake_glb`]).
    pub(crate) fn install_io() {
        set_library_io(LibraryIo {
            read_glb: fake_glb,
            read_image: cadcraft_io::image_read::read_image,
            encode_png: |img| cadcraft_io::png::encode_rgba8(img.width, img.height, &img.rgba).unwrap_or_default(),
            sample: cadcraft_io::library::sample_files,
        });
    }

    /// A box from `glTF` followed by its three sizes as text (`glTF 0.5 0.4 0.9`; a unit cube when
    /// they are missing, as in the sample set's real files); anything not starting `glTF` is
    /// refused.
    pub(crate) fn fake_glb(bytes: &[u8]) -> Result<SymbolMesh, String> {
        *READS.lock().unwrap().entry(bytes.to_vec()).or_default() += 1;
        let rest = bytes.strip_prefix(b"glTF").ok_or("not a glTF binary file (no glTF header)")?;
        let dims: Vec<f32> = std::str::from_utf8(rest).unwrap_or_default().split_whitespace().filter_map(|t| t.parse().ok()).collect();
        let [x, y, z] = match dims.as_slice() {
            [x, y, z] => [*x, *y, *z],
            _ => [1.0, 1.0, 1.0],
        };
        let (hx, hy) = (x / 2.0, y / 2.0);
        let positions = vec![[-hx, -hy, 0.0], [hx, -hy, 0.0], [hx, hy, 0.0], [-hx, hy, 0.0], [-hx, -hy, z], [hx, -hy, z], [hx, hy, z], [-hx, hy, z]];
        let indices = vec![0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7];
        let part = SymbolPart {
            name: "box".into(),
            normals: vec![[0.0, 0.0, 1.0]; positions.len()],
            positions,
            indices,
            base_color: [0.8, 0.8, 0.8, 1.0],
            roughness: 0.5,
            ..Default::default()
        };
        Ok(SymbolMesh { key: fnv1a64_hex(bytes), parts: vec![part], ..Default::default() })
    }

    /// The bytes [`fake_glb`] reads as a box of `size`.
    pub(crate) fn glb(size: [f64; 3]) -> Vec<u8> {
        format!("glTF {} {} {}", size[0], size[1], size[2]).into_bytes()
    }

    /// Run a library command against a session in tests.
    pub(crate) fn run(s: &mut crate::Session, cmd: &str, p: serde_json::Value) -> serde_json::Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    /// A session with the test readers whose library keeps its files in `dir`.
    pub(crate) fn session(dir: &std::path::Path) -> crate::Session {
        install_io();
        let mut s = crate::Session::new();
        s.library = Library::with_user_dir(Some(dir.to_path_buf()));
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |k| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v))
    }

    #[test]
    fn the_user_dir_follows_the_environment() {
        let p = |v: &[(&str, &str)]| user_dir_from(env(v));
        assert_eq!(p(&[("CADCRAFT_LIBRARY_USER_DIR", "/lib"), ("XDG_DATA_HOME", "/x"), ("HOME", "/h")]), Some(PathBuf::from("/lib")));
        assert_eq!(p(&[("CADCRAFT_LIBRARY_USER_DIR", ""), ("XDG_DATA_HOME", "/x"), ("HOME", "/h")]), Some(PathBuf::from("/x/cadcraft/library")));
        assert_eq!(p(&[("XDG_DATA_HOME", "rel"), ("HOME", "/h")]), Some(PathBuf::from("/h/.local/share/cadcraft/library")));
        if !cfg!(windows) {
            assert_eq!(p(&[]), None);
        }
        // This crate's tests never use the real one.
        assert_eq!(default_user_dir(), None);
    }

    #[test]
    fn normal_map_bytes_returns_none_when_absent() {
        use super::testing;
        testing::install_io();
        let dir = crate::temp_dir::TempDir::new("library-normal-absent");
        let mut lib = Library::with_user_dir(Some(dir.to_path_buf()));
        // A built-in item has no normal map.
        assert_eq!(lib.normal_map_bytes("door:hinged"), Ok(None));
        // A sample item without a normal map.
        assert_eq!(lib.normal_map_bytes("armchair").unwrap(), None);
        // A non-existent item.
        assert!(lib.normal_map_bytes("nothing").is_err());
    }

    #[test]
    fn library_symbol_returns_generated_hardware() {
        let mut lib = Library::with_user_dir(None);
        let pull = lib.symbol("hardware:pull-bar-128").expect("a pull");
        assert_eq!(pull.parts.len(), 1);
        assert_eq!(pull.parts[0].name, "hardware:pull-bar-128");
        assert!(!pull.parts[0].indices.is_empty());
        let knob = lib.symbol("hardware:knob-round").expect("a knob");
        assert_ne!(knob.extents(), pull.extents());
        let set = lib.symbol("hardware:door-entry-handleset").expect("a door set");
        assert_eq!(set.parts[0].name, "hardware:door-entry-handleset");
        // An id that looks like hardware but is not listed has no mesh.
        assert!(lib.symbol("hardware:nothing").is_err());
        // A built-in non-symbol is still not a 3D symbol.
        assert!(lib.symbol("door:hinged").is_err());
    }

    #[test]
    fn user_copy_of_a_pull_uses_its_finish_and_size() {
        use cadcraft_arch::library::{HardwareSettings, ItemKind};
        let mut lib = Library::with_user_dir(None);
        let original = lib.symbol("hardware:pull-bar-128").expect("source");
        let mut settings = HardwareSettings { finish: "brass".into(), ..Default::default() };
        settings.size = Some([0.3, 0.05, 0.02]);
        lib.add_user_item(ItemRecord {
            id: "user:my-pull".into(),
            name: "My pull".into(),
            category: Category::CabinetParts.name().into(),
            kind: ItemKind::Hardware,
            symbol_type: "pull".into(),
            of: Some("hardware:pull-bar-128".into()),
            licence: "CC0-1.0".into(),
            hardware: Some(settings),
            ..Default::default()
        });
        let copy = lib.symbol("user:my-pull").expect("copy");
        assert_ne!(copy.parts[0].base_color, original.parts[0].base_color, "the copy's finish");
        let (e, o) = (copy.extents(), original.extents());
        assert!(e[0] > o[0] && e[1] > o[1] && e[2] > o[2], "the copy's size: {e:?} vs {o:?}");
        // A copy of something that is not hardware gets no generated mesh.
        lib.add_user_item(ItemRecord { id: "user:plain".into(), kind: ItemKind::Hardware, ..Default::default() });
        assert!(lib.symbol("user:plain").is_err());
    }

    #[test]
    fn hostile_state_entries_are_dropped() {
        let v = serde_json::json!({
            "tags": {"a": ["Favorites", "", " x", 5, "ok"], "": ["y"], "b": "nope"},
            "filters": [{"name": "good", "query": {"text": "chair", "chips": [{"kind": "tag", "value": "Favorites"}]}},
                        {"name": "bad", "query": {"chips": [{"kind": "colour", "value": "x"}]}},
                        {"name": "", "query": {}}],
            "local": [{"path": "/x", "licence": ""}, {"path": "/y", "licence": "CC0-1.0", "category": "Spaceships"},
                      {"path": "/z", "licence": "CC0-1.0"}],
        });
        let st = State::from_json(&v);
        assert_eq!(st.tags.get("a"), Some(&vec!["Favorites".to_string(), "ok".to_string()]));
        assert_eq!(st.tags.len(), 1);
        assert_eq!(st.filters.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["good"]);
        assert_eq!(st.local, [LocalCatalog { path: "/z".into(), licence: "CC0-1.0".into(), category: "Furniture".into(), ..Default::default() }]);
    }

    #[test]
    fn parse_query_boundary_lengths() {
        // text exactly at MAX_QUERY_TEXT (1000 chars) is accepted
        let text1000 = "a".repeat(1000);
        let ok = parse_query(Some(&json!(text1000)), None).unwrap();
        assert_eq!(ok.text.chars().count(), 1000);
        // text at 1001 chars is refused
        let text1001 = "a".repeat(1001);
        assert!(parse_query(Some(&json!(text1001)), None).is_err());
        // chip value exactly at MAX_CHIP_VALUE (256) chars is accepted
        let v256 = json!([{"kind": "tag", "value": "b".repeat(256)}]);
        let ok2 = parse_query(None, Some(&v256)).unwrap();
        assert_eq!(ok2.chips.len(), 1);
        assert_eq!(ok2.chips[0].value.chars().count(), 256);
        // chip value at 257 chars is refused
        let v257 = json!([{"kind": "tag", "value": "b".repeat(257)}]);
        assert!(parse_query(None, Some(&v257)).is_err());
        // exactly MAX_CHIPS (32) chips are accepted (real {kind, value} chip objects).
        let many: Vec<Value> = (0..32).map(|i| json!({"kind": "tag", "value": format!("t{}", i)})).collect();
        let ok3 = parse_query(None, Some(&json!(many))).unwrap();
        assert_eq!(ok3.chips.len(), 32);
        // 33 chips are refused
        let too_many: Vec<Value> = (0..33).map(|i| json!({"kind": "tag", "value": format!("t{}", i)})).collect();
        assert!(parse_query(None, Some(&json!(too_many))).is_err());
        // an empty text string is accepted
        let ok4 = parse_query(Some(&json!("")), None).unwrap();
        assert_eq!(ok4.text, "");
        // null text and null chips give a default (empty) query
        let ok5 = parse_query(None, None).unwrap();
        assert_eq!(ok5.text, "");
        assert!(ok5.chips.is_empty());
    }

    #[test]
    fn check_name_boundary() {
        // length boundary: 64 chars accepted, 65 refused
        let name64 = "a".repeat(64);
        let name65 = "a".repeat(65);
        assert!(check_name("tag", &name64).is_ok());
        assert!(check_name("tag", &name65).is_err());
        // empty and space-at-either-end names are refused
        assert!(check_name("tag", "").is_err());
        assert!(check_name("tag", " leading").is_err());
        assert!(check_name("tag", "trailing ").is_err());
        assert!(check_name("tag", " a ").is_err());
        assert!(check_name("filter name", "  spaced  ").is_err());
        // control characters are refused
        assert!(check_name("tag", "a\u{7}b").is_err());
        assert!(check_name("tag", "a\nb").is_err());
        assert!(check_name("tag", "a\tb").is_err());
        // plain valid names pass
        assert!(check_name("tag", "ok").is_ok());
        assert!(check_name("filter name", "Living room").is_ok());
    }

    #[test]
    fn parse_query_string_chip_is_refused() {
        // A bare string chip is not a {kind, value} object, so it is refused — matching the
        // `{"chips": ["tag"]}` refusal pinned in the `library` command's tests.
        assert!(parse_query(None, Some(&json!(["tag"]))).is_err());
        // A list mixing a valid chip with a bare string is also refused.
        let mixed: Vec<Value> = vec![json!({"kind": "tag", "value": "x"}), json!("str")];
        assert!(parse_query(None, Some(&json!(mixed))).is_err());
        // chips must be a list; a single object is not a list and is refused.
        assert!(parse_query(None, Some(&json!({"kind": "tag", "value": "x"}))).is_err());
    }

    #[test]
    fn sample_image_materials_get_settings() {
        use super::testing;
        testing::install_io();
        let dir = crate::temp_dir::TempDir::new("library-material-spec");
        let mut lib = Library::with_user_dir(Some(dir.to_path_buf()));
        // Find a sample item of kind Material without a material spec
        let sample = lib.items().iter().find(|r| r.kind == ItemKind::Material && r.catalog == "sample");
        if let Some(r) = sample {
            assert!(r.material.is_some(), "sample material {} has no spec", r.id);
            let spec = r.material.as_ref().unwrap();
            assert_eq!(spec.texture, Some(r.id.clone()));
            assert_eq!(spec.size, [1.0, 1.0]);
        }
    }

    #[test]
    fn nine_finish_items_are_unchanged() {
        use super::testing;
        testing::install_io();
        let dir = crate::temp_dir::TempDir::new("library-finish-items");
        let lib = Library::with_user_dir(Some(dir.to_path_buf()));
        let finish_items = lib.items().iter().filter(|r| r.id.starts_with("finish:")).collect::<Vec<_>>();
        assert_eq!(finish_items.len(), 9, "expected 9 finish items, found {}", finish_items.len());
    }

    #[test]
    fn parse_query_combines_text_and_chips_and_refuses_any_bad() {
        // text and chips combine; every chip must be a valid {kind, value} object.
        let q = parse_query(
            Some(&json!("door")),
            Some(&json!([
                {"kind": "style", "value": "hinged"},
                {"kind": "category", "value": "Doors and windows"},
            ])),
        )
        .expect("text plus chips");
        assert_eq!(q.text, "door");
        assert_eq!(q.chips.len(), 2);
        // One bad chip among otherwise-valid ones refuses the whole query.
        assert!(
            parse_query(
                Some(&json!("door")),
                Some(&json!([
                    {"kind": "style", "value": "hinged"},
                    {"kind": "bogus", "value": "x"},
                ])),
            )
            .is_err()
        );
    }

    /// An item kept in memory is marked `redistributable` from its licence, and a copy that names
    /// a hardware kind keeps its settings and its own licence mark.
    #[test]
    fn an_added_user_item_keeps_its_settings_and_its_licence_mark() {
        use cadcraft_arch::library::{HardwareSettings, ItemKind};
        let mut lib = Library::with_user_dir(None);
        lib.add_user_item(ItemRecord {
            id: "user:my-knob".into(),
            name: "My knob".into(),
            category: Category::CabinetParts.name().into(),
            kind: ItemKind::Hardware,
            symbol_type: "knob".into(),
            hardware: Some(HardwareSettings { finish: "brass".into(), size: Some([0.05, 0.02, 0.02]), ..Default::default() }),
            licence: "MIT".into(),
            ..Default::default()
        });
        let rec = lib.item("user:my-knob").expect("the item");
        assert!(rec.redistributable, "MIT ships with the app");
        assert!(!rec.read_only);
        assert_eq!(rec.catalog, "user");
        let settings = rec.hardware.as_ref().expect("the hardware settings");
        assert_eq!(settings.finish, "brass");
        assert_eq!(settings.size, Some([0.05, 0.02, 0.02]));
        assert!(settings.validate().is_ok());
        assert!(lib.item("user:my-knob").is_some_and(|r| r.folder.is_empty()), "the folder is the command's to fill");
        // A licence outside the list is carried but marked as not shipping.
        lib.add_user_item(ItemRecord { id: "user:nc-2".into(), licence: "GPL-3.0".into(), ..Default::default() });
        assert!(!lib.item("user:nc-2").expect("the GPL item").redistributable);
    }

    /// A user item added in memory takes its `redistributable` from its licence, and removing one
    /// leaves the sorted index intact.
    #[test]
    fn user_items_are_marked_redistributable_from_their_licence() {
        let mut lib = Library::with_user_dir(None);
        lib.add_user_item(ItemRecord { id: "user:mit".into(), name: "MIT part".into(), licence: "MIT".into(), ..Default::default() });
        lib.add_user_item(ItemRecord { id: "user:nc".into(), name: "NC part".into(), licence: "CC-BY-NC-4.0".into(), ..Default::default() });
        assert!(lib.item("user:mit").expect("the MIT item").redistributable);
        assert!(!lib.item("user:nc").expect("the NC item").redistributable);
        // Only the user catalog's own items: the built-in and sample items are all still there.
        let added: Vec<&str> = lib.items().iter().filter(|r| r.catalog == "user").map(|r| r.id.as_str()).collect();
        assert_eq!(added, ["user:mit", "user:nc"]);
        assert!(lib.remove_user_item("user:mit"));
        assert!(!lib.remove_user_item("user:nothing"), "removing what is not there");
        assert!(lib.item("user:mit").is_none());
        assert!(lib.item("user:nc").is_some());
    }
}
