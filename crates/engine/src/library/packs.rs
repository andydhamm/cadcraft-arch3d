//! The packages a drawing lists ([`cadcraft_doc::arch::PlanPack`]) against the installed catalogs: which are missing,
//! what the list holds after a command, and the real things in place of their stand-ins once a package is installed.
//!
//! An installed catalog whose address is known has it beside its `catalog.json`, in `pack.json`. It is written by the
//! installer, never copied from a package.
//!
//! Nothing here contacts anything: downloads are another crate's (`cadcraft-packs`), which the engine cannot reach.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use cadcraft_arch::furnishing::plan_outline;
use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{ArchModel, Furnishing, MAX_PACK_ITEMS, MAX_PACK_OUTLINE, MAX_PACKS, PackItem, PlanPack, SymbolMesh, SymbolPart};

use super::Library;
use crate::Session;

/// The file beside an installed catalog that says where it came from.
pub const PACK_FILE: &str = "pack.json";

/// Whether the library has a package a drawing lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackState {
    /// Its items are here.
    Installed,
    /// There is no catalog of its name.
    Missing,
    /// There is another catalog of its name, without some of the items.
    Other,
}

impl PackState {
    pub fn name(self) -> &'static str {
        match self {
            PackState::Installed => "installed",
            PackState::Missing => "missing",
            PackState::Other => "other",
        }
    }
}

/// A listed package as it stands on this machine.
#[derive(Clone, Debug, PartialEq)]
pub struct PackStatus {
    pub pack: PlanPack,
    pub state: PackState,
    /// How many things in the drawing are items of it.
    pub used: usize,
    /// How many of its items are shown as stand-ins.
    pub stand_ins: usize,
    /// The catalog of its name that is installed, where its origin is known.
    pub installed: Option<PlanPack>,
}

impl PackStatus {
    pub fn is_missing(&self) -> bool {
        self.state != PackState::Installed
    }

    /// Whether something in the drawing needs a catalog that is not here. A drawing can list one that nothing in it uses:
    /// nobody is asked about that.
    pub fn is_needed(&self) -> bool {
        self.is_missing() && self.used > 0
    }

    /// `name version`.
    pub fn title(&self) -> String {
        let p = &self.pack;
        if p.version.is_empty() { p.name.clone() } else { format!("{} {}", p.name, p.version) }
    }
}

/// Items of a drawing that come from a catalog nobody else can fetch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivateItems {
    /// `local`, `user` or `installed:<name>`.
    pub catalog: String,
    /// The items and the number of things that show each.
    pub items: BTreeMap<String, usize>,
}

/// The packages `arch` lists.
pub fn pack_status(arch: &ArchModel, lib: &Library) -> Vec<PackStatus> {
    let used = arch.used_items();
    let bare = arch.stand_ins();
    let status = |pack: &PlanPack| {
        let installed = lib.pack_origin(&pack.name);
        let named = lib.has_catalog(&pack.name);
        let here = (named || !pack.items.is_empty()) && pack.items.keys().all(|id| lib.item(id).is_some());
        let state = if here || installed.is_some_and(|o| o.same_bytes(pack)) {
            PackState::Installed
        } else if named {
            PackState::Other
        } else {
            PackState::Missing
        };
        PackStatus {
            pack: pack.clone(),
            state,
            used: pack.items.keys().filter_map(|id| used.get(id.as_str())).sum(),
            stand_ins: pack.items.keys().filter(|id| bare.contains(id.as_str())).count(),
            installed: installed.cloned(),
        }
    };
    arch.packs.iter().map(status).collect()
}

/// The items of `arch` nobody else can fetch: from folders of this machine, the user's own, and from installed
/// catalogs whose address is not known and which the drawing does not list.
pub fn private_items(arch: &ArchModel, lib: &Library) -> Vec<PrivateItems> {
    let mut out: BTreeMap<&str, BTreeMap<String, usize>> = BTreeMap::new();
    for (id, n) in arch.used_items() {
        let Some(rec) = lib.item(id) else { continue };
        let private = match rec.catalog.as_str() {
            "local" | "user" => true,
            c => c.strip_prefix("installed:").is_some_and(|name| arch.pack(name).is_none() && lib.pack_origin(name).is_none()),
        };
        if private {
            out.entry(rec.catalog.as_str()).or_default().insert(id.to_string(), n);
        }
    }
    out.into_iter().map(|(catalog, items)| PrivateItems { catalog: catalog.to_string(), items }).collect()
}

/// What to tell someone whose drawing lists packages that are not installed; `None` when all are.
pub fn missing_note(arch: &ArchModel, lib: &Library) -> Option<String> {
    let missing: Vec<PackStatus> = pack_status(arch, lib).into_iter().filter(PackStatus::is_needed).collect();
    if missing.is_empty() {
        return None;
    }
    let used: usize = missing.iter().map(|m| m.used).sum();
    let names: Vec<String> = missing.iter().map(PackStatus::title).collect();
    let bare = missing.iter().any(|m| m.stand_ins > 0);
    let shown = match (bare, used) {
        (false, _) => "",
        (true, 1) => ". You see a plain shape in its place",
        (true, _) => ". You see plain shapes in their place",
    };
    let things = if used == 1 { "1 thing in this drawing comes" } else { &format!("{used} things in this drawing come") };
    let catalogs = if names.len() == 1 { "a catalog" } else { "catalogs" };
    Some(format!("{things} from {catalogs} you do not have: {}{shown}", names.join(", ")))
}

/// Why there is no item `id`, with the packages of the drawing it may be in.
pub(crate) fn no_item(s: &Session, id: &str) -> String {
    let shown: String = id.chars().take(128).collect();
    let missing: Vec<String> = match s.doc() {
        Ok(d) => pack_status(&d.arch, &s.library).iter().filter(|p| p.is_missing()).map(PackStatus::title).collect(),
        Err(_) => Vec::new(),
    };
    if missing.is_empty() {
        return format!("no library item `{shown}`");
    }
    format!("no library item `{shown}`; it may be in a catalog you do not have: {} (see `library.packs`)", missing.join(", "))
}

/// The record a stand-in of item `id` is placed with, when the active drawing's list knows the item and the library
/// does not.
pub(crate) fn stand_in(s: &Session, id: &str) -> Option<ItemRecord> {
    let (pack, item) = s.doc().ok()?.arch.pack_item(id)?;
    let kind = match item.kind.as_str() {
        "symbol" => ItemKind::Symbol,
        "material" => ItemKind::Material,
        _ => ItemKind::Backdrop,
    };
    let text = |s: &String| Some(s.clone()).filter(|s| !s.is_empty());
    Some(ItemRecord {
        id: id.to_string(),
        name: text(&item.name).unwrap_or_else(|| id.to_string()),
        category: item.category.clone(),
        kind,
        symbol_type: item.symbol_type.clone(),
        placement: text(&item.placement),
        size: item.size,
        elevation: item.elevation,
        cutout: item.cutout,
        catalog: format!("pack:{}", pack.name),
        ..Default::default()
    })
}

/// Whether `rec` is a record of [`stand_in`].
pub(crate) fn is_stand_in(rec: &ItemRecord) -> bool {
    rec.catalog.starts_with("pack:")
}

/// What a drawing keeps of `rec`, an item of an installed catalog. `None` for a kind no package holds.
pub(crate) fn known_of(lib: &mut Library, rec: &ItemRecord) -> Option<PackItem> {
    let hdr = rec.file.as_deref().is_some_and(|f| f.to_ascii_lowercase().ends_with(".hdr"));
    let kind = match rec.kind {
        ItemKind::Symbol => "symbol",
        ItemKind::Material => "material",
        ItemKind::Backdrop if hdr => "hdri",
        ItemKind::Backdrop => "image",
        _ => return None,
    };
    let mut item = PackItem {
        kind: kind.into(),
        name: rec.name.clone(),
        category: rec.category.clone(),
        symbol_type: rec.symbol_type.clone(),
        placement: rec.placement.clone().unwrap_or_default(),
        elevation: rec.elevation,
        cutout: rec.cutout,
        ..Default::default()
    };
    if kind == "symbol" {
        let (mesh, size) = lib.symbol_and_size(rec).ok()?;
        let size = cadcraft_arch::library::placed_size(size).ok()?;
        item.size = Some(size);
        item.color = colour_of(&mesh);
        item.outline = outline_of(mesh, size);
    } else if kind == "material" {
        item.color = lib.image(&rec.id).map(|i| i.mean_srgb()).map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}")).unwrap_or_default();
    }
    item.check().is_ok().then_some(item)
}

/// The mean colour of `mesh` by the area of its faces; empty for one without faces.
fn colour_of(mesh: &SymbolMesh) -> String {
    let (mut sum, mut all) = ([0.0f64; 3], 0.0);
    for part in &mesh.parts {
        let area = area_of(part);
        let picture = part.texture.and_then(|t| mesh.textures.get(usize::try_from(t).ok()?)).map_or([255; 3], |t| t.mean_srgb());
        let [r, g, b, _] = part.base_color;
        for ((sum, picture), base) in sum.iter_mut().zip(picture).zip([r, g, b]) {
            *sum += area * (f64::from(picture) / 255.0).powf(2.2) * f64::from(base).clamp(0.0, 1.0);
        }
        all += area;
    }
    if all.is_nan() || all <= 0.0 {
        return String::new();
    }
    let [r, g, b] = sum.map(|s| ((s / all).powf(1.0 / 2.2) * 255.0).round().clamp(0.0, 255.0) as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Twice the area of the faces of `part`.
fn area_of(part: &SymbolPart) -> f64 {
    let at = |i: u32| usize::try_from(i).ok().and_then(|i| part.positions.get(i)).map(|p| p.map(f64::from));
    let area = |[a, b, c]: &[u32; 3]| {
        let (a, b, c) = (at(*a)?, at(*b)?, at(*c)?);
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        Some((n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()).filter(|a| a.is_finite())
    };
    part.indices.as_chunks::<3>().0.iter().filter_map(area).sum()
}

/// The share of an item's rectangle an outline may be off by at each point that is left out.
const OUTLINE_SHARE: f64 = 2e-3;

/// The outline of `mesh` at `size`, in millimetres; none for one the plan would draw as its rectangle anyway.
fn outline_of(mesh: SymbolMesh, size: [f64; 3]) -> Vec<[f64; 2]> {
    let f = Furnishing { symbol: "s".into(), size, ..Default::default() };
    let mut m = ArchModel::default();
    m.symbols.insert("s".into(), mesh);
    let mut points: Vec<[f64; 2]> = plan_outline(&m, &f).iter().map(|p| [p.x, p.y]).collect();
    // The points that tell least go first.
    while points.len() > 3 {
        let n = points.len();
        let area = |i: usize| -> f64 {
            let ([ax, ay], [bx, by], [cx, cy]) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
            ((bx - ax) * (cy - ay) - (cx - ax) * (by - ay)).abs()
        };
        let Some(least) = (0..n).min_by(|a, b| area(*a).total_cmp(&area(*b))) else { break };
        if n <= MAX_PACK_OUTLINE && area(least) > 2.0 * OUTLINE_SHARE * size[0] * size[1] {
            break;
        }
        points.remove(least);
    }
    let corner = |[x, y]: &[f64; 2]| (x.abs() - size[0] / 2.0).abs() < 1e-3 && (y.abs() - size[1] / 2.0).abs() < 1e-3;
    if points.len() < 3 || (points.len() == 4 && points.iter().all(corner)) {
        return Vec::new();
    }
    points.iter().map(|p| p.map(|v| (v * 1000.0).round() / 1000.0)).collect()
}

/// After a command that changed the model: list the package of an item that was used now and whose address is known,
/// and forget the items, and the packages, that were used before and are not any more. An entry nothing has used yet
/// stays, for it was put there by hand.
pub(crate) fn follow_use(s: &mut Session, before: Option<&Arc<Drawing>>) {
    let (Some(before), Ok(d)) = (before, s.doc()) else { return };
    let nothing_to_do = d.arch.packs.is_empty() && !s.library.knows_origins() && s.library.local_catalogs().is_empty();
    if before.arch_revision == d.arch_revision || nothing_to_do {
        return;
    }
    let (then, now) = (before.arch.used_items(), d.arch.used_items());
    let gained: Vec<String> = now.iter().filter(|(id, n)| then.get(*id).is_none_or(|t| t < *n)).map(|(id, _)| id.to_string()).collect();
    let mut packs = d.arch.packs.clone();
    for p in &mut packs {
        p.items.retain(|id, _| now.contains_key(id.as_str()) || !then.contains_key(id.as_str()));
    }
    // An entry that lost its last item goes with it.
    packs.retain(|p| !p.items.is_empty() || d.arch.pack(&p.name).is_some_and(|old| old.items.is_empty()));
    let mut gained = gained;
    gained.sort();
    let local = |id: &str| s.library.item(id).is_some_and(|r| r.catalog == "local");
    let first_local = gained.iter().any(|id| local(id)) && !then.keys().any(|id| local(id));
    for id in gained {
        list_item(&mut s.library, &mut packs, &id);
    }
    if first_local {
        s.echo(LOCAL_NOTE);
    }
    if let Ok(st) = s.state_mut()
        && st.doc.arch.packs != packs
    {
        Arc::make_mut(&mut st.doc).arch.packs = packs;
    }
}

/// What the command line says when a drawing takes its first thing from a folder of this machine.
pub const LOCAL_NOTE: &str = "The drawing now uses something from your own folder (library.local). It is saved in the drawing, so other people can see it, but they cannot download the folder.";

/// Put item `id` under the package it is installed from.
fn list_item(lib: &mut Library, packs: &mut Vec<PlanPack>, id: &str) {
    let Some(rec) = lib.item(id).cloned() else { return };
    let Some(origin) = rec.catalog.strip_prefix("installed:").and_then(|name| lib.pack_origin(name)).cloned() else { return };
    let i = match packs.iter().position(|p| p.name == origin.name) {
        Some(i) => i,
        None if packs.len() < MAX_PACKS => {
            packs.push(origin.clone());
            packs.len() - 1
        }
        None => return,
    };
    let Some(entry) = packs.get_mut(i) else { return };
    if !entry.same_bytes(&origin) {
        // The thing used now is in the package that is installed, whatever version was listed.
        let old = std::mem::replace(entry, origin);
        (entry.items, entry.leave_out) = (old.items, old.leave_out);
    }
    if !entry.items.contains_key(id)
        && entry.items.len() < MAX_PACK_ITEMS
        && let Some(item) = known_of(lib, &rec)
    {
        entry.items.insert(id.to_string(), item);
    }
}

/// Puts the library's own models and pictures where drawings show stand-ins, in every open drawing and in the steps it
/// can go back to. The files are read one item at a time ([`Filler::step`]), so that a window can go on meanwhile, and
/// put into the drawings at once ([`Filler::finish`]).
#[derive(Default)]
pub struct Filler {
    ids: Vec<String>,
    /// How many of `ids` were read.
    read: usize,
    pieces: Vec<Piece>,
}

/// An item as it goes into a drawing.
enum Piece {
    Model(Box<ItemRecord>, Arc<SymbolMesh>),
    Material(Box<crate::cmd::arch::paint::Resolved>),
    Backdrop(String, Box<crate::cmd::arch::backdrop::Picture>),
}

impl Filler {
    /// The stand-ins of the open drawings that the library has the real thing for.
    pub fn new(s: &mut Session) -> Filler {
        s.library.sync_io();
        let docs = s.docs.iter().flat_map(|st| {
            let steps = st.undo.iter().chain(&st.redo).map(|snap| &snap.doc);
            std::iter::once(&st.doc).chain(steps)
        });
        let mut ids = BTreeSet::new();
        docs.for_each(|d| ids.extend(fillable(&d.arch, &s.library)));
        Filler { ids: ids.into_iter().collect(), ..Default::default() }
    }

    /// The items read and those to be read.
    pub fn parts(&self) -> (usize, usize) {
        (self.read, self.ids.len())
    }

    pub fn is_read(&self) -> bool {
        self.read >= self.ids.len()
    }

    /// Whether nothing was read that could go into a drawing.
    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// Read the next item. One that cannot be read stays a stand-in.
    pub fn step(&mut self, s: &mut Session) {
        let Some(id) = self.ids.get(self.read) else { return };
        match Piece::read(s, id) {
            Ok(piece) => self.pieces.push(piece),
            Err(e) => log::warn!("library: {id}: {e}"),
        }
        self.read += 1;
    }

    /// Put what was read into the drawings; the number of items. A drawing without unsaved changes stays one: nobody
    /// edited it.
    pub fn finish(self, s: &mut Session) -> usize {
        if self.pieces.is_empty() {
            return 0;
        }
        for st in &mut s.docs {
            let clean = !st.is_dirty();
            let steps = st.undo.iter_mut().chain(&mut st.redo).map(|snap| &mut snap.doc);
            for doc in steps {
                self.put_into(doc);
            }
            if self.put_into(&mut st.doc) {
                st.revision += 1;
                if clean {
                    st.saved = Arc::clone(&st.doc);
                }
            }
        }
        self.pieces.len()
    }

    /// Whether `doc` had a stand-in for any of the pieces.
    fn put_into(&self, doc: &mut Arc<Drawing>) -> bool {
        let bare: BTreeSet<String> = doc.arch.stand_ins().into_iter().map(str::to_string).collect();
        let wanted: Vec<&Piece> = self.pieces.iter().filter(|p| bare.contains(p.id())).collect();
        if wanted.is_empty() {
            return false;
        }
        let d = Arc::make_mut(doc);
        wanted.into_iter().for_each(|p| p.put(&mut d.arch));
        d.arch.fit_images(cadcraft_doc::arch::MAX_IMAGE_FILES_BYTES);
        d.touch_arch();
        true
    }
}

impl Piece {
    fn read(s: &mut Session, id: &str) -> Result<Piece, String> {
        let rec = s.library.item(id).cloned().ok_or("not in the library")?;
        match rec.kind {
            ItemKind::Symbol => Ok(Piece::Model(Box::new(rec), Arc::new(s.library.symbol(id)?))),
            ItemKind::Material => crate::cmd::arch::paint::material_of(s, id).map(|m| Piece::Material(Box::new(m))),
            ItemKind::Backdrop => crate::cmd::arch::backdrop::picture_of(s, id).map(|p| Piece::Backdrop(id.to_string(), Box::new(p))),
            _ => Err("it has no model or picture".into()),
        }
    }

    fn id(&self) -> &str {
        match self {
            Piece::Model(rec, _) => &rec.id,
            Piece::Material(m) => m.item(),
            Piece::Backdrop(id, _) => id,
        }
    }

    fn put(&self, arch: &mut ArchModel) {
        match self {
            Piece::Model(rec, mesh) => fill_symbol(arch, rec, mesh),
            Piece::Material(m) => {
                // The plain colour that stood for it.
                arch.materials.remove(m.item());
                (**m).clone().store(arch);
            }
            Piece::Backdrop(id, picture) => (**picture).clone().store(arch, id),
        }
    }
}

/// The items `arch` shows stand-ins of and `lib` has a file for.
pub fn fillable(arch: &ArchModel, lib: &Library) -> Vec<String> {
    arch.stand_ins().into_iter().filter(|id| lib.item(id).is_some_and(|r| r.file.is_some())).map(str::to_string).collect()
}

/// Fill in every stand-in at once; the number of items.
pub fn fill_stand_ins(s: &mut Session) -> usize {
    let mut filler = Filler::new(s);
    while !filler.is_read() {
        filler.step(s);
    }
    filler.finish(s)
}

/// [`fill_stand_ins`] for a drawing that is not open yet.
pub(crate) fn fill_drawing(s: &mut Session, doc: &mut Arc<Drawing>) {
    s.library.sync_io();
    let mut filler = Filler { ids: fillable(&doc.arch, &s.library), ..Default::default() };
    while !filler.is_read() {
        filler.step(s);
    }
    filler.put_into(doc);
}

/// The model of `rec` for every furnishing and pull that is without it, and what the stand-in did not know.
fn fill_symbol(arch: &mut ArchModel, rec: &ItemRecord, mesh: &Arc<SymbolMesh>) {
    let key = mesh.key.clone();
    let ArchModel { symbols, furnishings, cabinets, .. } = arch;
    let bare = |k: &str| k.is_empty() || !symbols.contains_key(k);
    for f in furnishings.iter_mut().filter(|f| f.item == rec.id && bare(&f.symbol)) {
        // A stand-in placed from the list has no key; one of a drawing that left its models out has everything else.
        if f.symbol.is_empty() {
            f.name.clone_from(&rec.name);
            f.category.clone_from(&rec.category);
            f.symbol_type.clone_from(&rec.symbol_type);
            f.cutout = f.cutout.or(rec.cutout);
            f.light = f.light.take().or_else(|| rec.light.as_ref().map(crate::cmd::arch::furnish::light_of));
        }
        f.symbol.clone_from(&key);
    }
    for c in cabinets.iter_mut().filter(|c| c.pull.as_deref() == Some(rec.id.as_str())) {
        if c.pull_symbol.as_deref().is_none_or(bare) {
            c.pull_symbol = Some(key.clone());
        }
    }
    symbols.insert_new(key, Arc::clone(mesh));
}

/// The packages a script lists with `library.pack {...}` lines and that are not installed.
pub fn missing_in_script(text: &str, lib: &Library) -> Vec<PackStatus> {
    let mut arch = ArchModel::default();
    for line in text.lines() {
        let Some(rest) = line.trim_start().strip_prefix("library.pack ") else { continue };
        let Ok(pack) = serde_json::from_str::<PlanPack>(rest.trim()) else { continue };
        if arch.packs.len() < MAX_PACKS && pack.check_texts().is_ok() && arch.pack(&pack.name).is_none() {
            arch.packs.push(pack);
        }
    }
    pack_status(&arch, lib).into_iter().filter(PackStatus::is_missing).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A large red face and a small white one.
    #[test]
    fn a_models_colour_is_the_mean_by_area() {
        let part = |size: f32, base_color: [f32; 4]| SymbolPart {
            positions: vec![[0.0; 3], [size, 0.0, 0.0], [0.0, size, 0.0]],
            indices: vec![0, 1, 2],
            base_color,
            ..Default::default()
        };
        let mesh = SymbolMesh::new("k".into(), vec![part(3.0, [1.0, 0.0, 0.0, 1.0]), part(1.0, [1.0; 4])], Vec::new());
        let want = ((0.1f64).powf(1.0 / 2.2) * 255.0).round() as u8;
        assert_eq!(colour_of(&mesh), format!("#ff{want:02x}{want:02x}"));
        assert_eq!(colour_of(&SymbolMesh::default()), "");
    }
}
