//! The painters (phase 14): `paint.material` (Material Painter), `paint.object` (Object Painter)
//! and `paint.pick` (Material Eyedropper).
//!
//! Surfaces are addressed by their key (`wall/w3/left`, `cabinet/cb0/pull`, ...), materials by a
//! finish name, `#rrggbb` or a library item id. Everything is validated before the drawing is
//! written, so a refused call changes nothing; a successful one is one undo step. Hostile
//! parameters are refused, never repaired.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_arch::paint::{Scope, effective_material, finish_fits, select, select_objects, surfaces};
use cadcraft_arch::room::{room_at, wall_on_level};
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{
    ArchId, CabinetPart, Finish, FrontStyle, ImageFile, ImageRgba, MAX_IMAGE_FILES_BYTES, MaterialRef, MaterialSpec, Paint, Side, Surface,
    SymbolMesh, furnishing_label,
};
use serde_json::{Map, Value, json};

use crate::cmd::{CommandSpec, bad, run_within};
use crate::library::packs;
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};
use cadcraft_geom::Vec2;

/// The scopes, as the parameters spell them.
const SCOPES: [&str; 5] = ["component", "object", "room", "floor", "plan"];

/// Command specs for the painters.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("paint.material", "Material Painter", run_material)
            .menu(&["Architecture", "Render", "Material Painter"])
            .interactive(|_| Ok(Box::new(PaintMaterialTool::default()))),
        CommandSpec::new("paint.object", "Object Painter", run_object)
            .menu(&["Architecture", "Render", "Object Painter"])
            .interactive(|_| Ok(Box::new(PaintM::new(Kind::Object)))),
        CommandSpec::new("paint.pick", "Material Eyedropper", run_pick)
            .menu(&["Architecture", "Render", "Material Eyedropper"])
            .noundo()
            .interactive(|_| Ok(Box::new(PaintM::new(Kind::Pick)))),
    ]
}

// ---- parameters ----

fn object<'a>(cmd: &str, p: &'a Value) -> Result<&'a Map<String, Value>> {
    match p {
        Value::Object(m) => Ok(m),
        _ => Err(bad(cmd, "the parameters must be an object")),
    }
}

/// A required non-empty string.
fn text<'a>(cmd: &str, m: &'a Map<String, Value>, key: &str) -> Result<&'a str> {
    match m.get(key).filter(|v| !v.is_null()) {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s.trim()),
        Some(Value::String(_)) => Err(bad(cmd, format!("`{key}` is empty"))),
        Some(_) => Err(bad(cmd, format!("`{key}` must be a string"))),
        None => Err(bad(cmd, format!("`{key}` is required"))),
    }
}

/// An optional string; a present value of another type is refused.
fn opt_text<'a>(cmd: &str, m: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>> {
    match m.get(key).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim())),
        Some(_) => Err(bad(cmd, format!("`{key}` must be a string"))),
    }
}

/// At most 128 characters of hostile text, for an error message.
fn clip(s: &str) -> String {
    s.chars().take(128).collect()
}

fn parse_target(cmd: &str, m: &Map<String, Value>) -> Result<Surface> {
    let t = text(cmd, m, "target")?;
    Surface::parse(t).ok_or_else(|| bad(cmd, format!("`{}` is not a surface key (wall/w3/left, room/r0/floor, cabinet/cb0/pull, ...)", clip(t))))
}

/// The required scope.
fn parse_scope(cmd: &str, m: &Map<String, Value>) -> Result<Scope> {
    let s = text(cmd, m, "scope")?;
    Scope::parse(s).ok_or_else(|| bad(cmd, format!("unknown scope `{}` ({})", clip(s), SCOPES.join(", "))))
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

// ---- paint.material ----

/// A material resolved against the library: what to store, its mean colour and its image.
#[derive(Clone)]
pub(crate) struct Resolved {
    pub(super) material: MaterialRef,
    mean: [u8; 3],
    image: Option<(String, ImageRgba)>,
    normal: Option<(String, ImageRgba)>,
    /// Its pictures as files: a colour too fine for `image`, and every map of a scanned material.
    files: Vec<(String, ImageFile)>,
    /// The library item's material spec, copied into the drawing with the paint.
    spec: Option<(String, MaterialSpec)>,
    /// Whether it is wood, or boards made of it.
    wood: bool,
}

impl Resolved {
    /// `material` without pictures or a spec.
    fn plain(material: MaterialRef) -> Self {
        Resolved {
            wood: material == MaterialRef::Finish(Finish::Wood),
            material,
            mean: [0; 3],
            image: None,
            normal: None,
            files: Vec::new(),
            spec: None,
        }
    }

    /// The library item it is, if it is one.
    pub(crate) fn item(&self) -> &str {
        if let MaterialRef::Item(id) = &self.material { id } else { "" }
    }

    /// Put its spec and all its pictures into the drawing.
    pub(crate) fn store(self, arch: &mut ArchModel) {
        arch.image_files.extend(self.files);
        if let Some((id, spec)) = self.spec {
            // The texture key the spec names holds the same image the item loaded.
            if let (Some(key), Some((_, img))) = (&spec.texture, &self.image) {
                arch.images.insert(key.clone(), img.clone());
            }
            arch.materials.insert(id, spec);
        }
        arch.images.extend(self.image.into_iter().chain(self.normal));
    }
}

fn finish_mean(f: Finish) -> [u8; 3] {
    cadcraft_arch3d::texture::mean_srgb(&cadcraft_arch3d::texture::texture(f))
}

pub(super) fn resolve_material(s: &mut Session, raw: &str) -> Result<Resolved> {
    resolve(s, raw, false)
}

/// [`resolve_material`]; with `any` an item of the library is taken whatever package the drawing means by its id.
fn resolve(s: &mut Session, raw: &str, any: bool) -> Result<Resolved> {
    const CMD: &str = "paint.material";
    let m = MaterialRef::parse(raw).ok_or_else(|| bad(CMD, format!("`{}` is not a material", clip(raw))))?;
    match m {
        MaterialRef::Finish(f) => Ok(Resolved { material: m, mean: finish_mean(f), ..Resolved::plain(MaterialRef::Finish(f)) }),
        MaterialRef::Colour(c) => Ok(Resolved { material: m, mean: c, ..Resolved::plain(MaterialRef::Colour(c)) }),
        MaterialRef::Item(id) => {
            s.library.sync_io();
            // A library item id first, then a class word's default material.
            let (id, rec) = match s.library.item(&id).cloned() {
                // The package the drawing means is not there, and another one has the id.
                Some(_) if !any && packs::item_of(s, &id).is_none() => {
                    return material_stand_in(s, &id).ok_or_else(|| bad(CMD, packs::no_item(s, &id)));
                }
                Some(rec) => (id, rec),
                None => {
                    let by_class =
                        cadcraft_arch::material_library::class_default(&id).and_then(|cid| s.library.item(&cid).cloned().map(|rec| (cid, rec)));
                    match by_class {
                        Some(found) => found,
                        None => return material_stand_in(s, &id).ok_or_else(|| bad(CMD, packs::no_item(s, &id))),
                    }
                }
            };
            // A user copy of a material or finish is a group whose `of` names the real kind.
            let kind = match (rec.kind, rec.of.as_deref()) {
                (ItemKind::Group, Some("material")) => ItemKind::Material,
                (ItemKind::Group, Some("finish")) => ItemKind::Finish,
                (k, _) => k,
            };
            match kind {
                ItemKind::Finish => {
                    let f = id
                        .strip_prefix("finish:")
                        .and_then(Finish::parse)
                        .ok_or_else(|| bad(CMD, format!("`{}` is not a finish this build knows", clip(&id))))?;
                    Ok(Resolved { material: MaterialRef::Finish(f), mean: finish_mean(f), ..Resolved::plain(MaterialRef::Finish(f)) })
                }
                ItemKind::Material => {
                    let img = s.library.image(&id).map_err(|e| bad(CMD, e))?;
                    let normal = match s.library.normal_map_bytes(&id).map_err(|e| bad(CMD, e))? {
                        Some(bytes) => {
                            let io = crate::library::library_io().ok_or_else(|| bad(CMD, crate::library::NO_READERS))?;
                            let img = (io.read_image)(&bytes, 1024).map_err(|e| bad(CMD, e))?;
                            if !img.is_valid() {
                                return Err(bad(CMD, format!("`{}`'s normal map is not valid", clip(&id))));
                            }
                            Some((format!("{id}:normal"), img))
                        }
                        None => None,
                    };
                    let scanned = !rec.maps.is_empty();
                    // A scanned material always has a spec: it holds the keys of its images.
                    let mut spec = s.library.material_spec(&id).or_else(|| {
                        scanned.then(|| MaterialSpec {
                            name: rec.name.clone(),
                            class: cadcraft_arch::material_library::class_of_keywords(&rec.keywords).to_string(),
                            ..Default::default()
                        })
                    });
                    let by_name = || cadcraft_arch::material_library::class_of_keywords(&rec.keywords).to_string();
                    let class = spec.as_ref().map(|sp| sp.class.clone()).filter(|c| !c.is_empty() && c != "other").unwrap_or_else(by_name);
                    let wood = cadcraft_arch::garage::named_wood(&class, &rec.name);
                    let size = spec.as_ref().map_or([1.0; 2], |sp| sp.size);
                    let (files, maps) = s.library.material_files(&id, size).map_err(|e| bad(CMD, e))?;
                    let mean = img.mean_srgb();
                    if let Some(sp) = spec.as_mut().filter(|_| scanned) {
                        sp.texture = Some(id.clone());
                        sp.maps = maps;
                    }
                    // A scanned material's pixels live in its files alone.
                    let image = (!scanned).then(|| (id.clone(), img));
                    Ok(Resolved { mean, image, normal, files, spec: spec.map(|sp| (id.clone(), sp)), wood, ..Resolved::plain(MaterialRef::Item(id)) })
                }
                _ => Err(bad(CMD, format!("`{}` is not a material", clip(&id)))),
            }
        }
    }
}

/// The plain color that stands for material `id` of a package that is not installed.
fn material_stand_in(s: &Session, id: &str) -> Option<Resolved> {
    let (_, item) = s.doc().ok()?.arch.pack_item(id).filter(|(_, i)| i.kind == "material")?;
    let spec = item.plain_material(id);
    Some(Resolved { mean: spec.colour, spec: Some((id.to_string(), spec)), ..Resolved::plain(MaterialRef::Item(id.to_string())) })
}

/// Material `id` of the library, with its pictures.
pub(crate) fn material_of(s: &mut Session, id: &str) -> std::result::Result<Resolved, String> {
    resolve(s, &MaterialRef::Item(id.to_string()).key(), true).map_err(|e| e.to_string())
}

/// Run `run`, a command that takes material keys under its params named `material` or `...Material`, with those
/// materials copied into the drawing as painting does. An unknown one refuses the command.
pub(super) fn with_materials(cmd: &str, s: &mut Session, p: &Value, run: impl FnOnce(&mut Session, &Value) -> Result<Value>) -> Result<Value> {
    let mut p = p.clone();
    let mut kept = Vec::new();
    let entries = p.as_object_mut().into_iter().flatten().filter(|(k, _)| *k == "material" || k.ends_with("Material"));
    for (key, v) in entries {
        // What is no key at all is for the command to refuse.
        let Some(MaterialRef::Item(id)) = v.as_str().and_then(MaterialRef::parse) else { continue };
        match resolve_material(s, &id) {
            Ok(r) => {
                *v = json!(r.material.key());
                kept.push(r);
            }
            // A drawing keeps its materials when the library has lost them.
            Err(_) if s.doc().is_ok_and(|d| d.arch.materials.contains_key(&id)) => {}
            Err(EngineError::BadParams { msg, .. }) => return Err(bad(cmd, format!("`{key}`: {msg}"))),
            Err(e) => return Err(e),
        }
    }
    let mut out = run(s, &p)?;
    if !kept.is_empty() {
        let d = s.doc_mut()?;
        kept.into_iter().for_each(|r| r.store(&mut d.arch));
        let note = d.arch.fit_images(MAX_IMAGE_FILES_BYTES);
        d.touch_arch();
        if let (Some(note), Some(o)) = (note, out.as_object_mut()) {
            o.insert("note".to_string(), json!(note));
        }
    }
    Ok(out)
}

/// What says that the floor of the garage `room` takes no wood.
pub(super) fn no_wood_in_a_garage(arch: &ArchModel, room: ArchId) -> String {
    let id = cadcraft_doc::arch::room_label(room);
    let typed = arch.room(room).is_some_and(|r| r.room_type == cadcraft_doc::arch::RoomType::Garage);
    let why = if typed { "is a garage" } else { "counts as a garage because a garage door opens into it" };
    let or = if typed { "" } else { ", or give the room another type" };
    format!(
        "{id} {why}: its floor can be tile, carpet, cement, concrete or gravel, never wood. Choose concrete, material:cement-smooth or material:gravel-grey{or}"
    )
}

/// Takes the floors of garages out of `chosen` when the material `m` is wood; refused when the `target` is one.
fn without_garage_floors(s: &Session, target: &Surface, m: &Resolved, chosen: &mut Vec<Surface>) -> Result<Vec<Surface>> {
    let arch = &s.doc()?.arch;
    if !m.wood {
        return Ok(Vec::new());
    }
    let doors = cadcraft_arch::garage::GarageDoors::of(arch);
    let garage = |sf: &Surface| matches!(sf, Surface::RoomFloor(id) if arch.room(*id).is_some_and(|r| doors.is_garage(r)));
    if let Surface::RoomFloor(id) = target
        && garage(target)
    {
        return Err(bad("paint.material", no_wood_in_a_garage(arch, *id)));
    }
    let (skipped, left) = std::mem::take(chosen).into_iter().partition(garage);
    *chosen = left;
    Ok(skipped)
}

fn run_material(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "paint.material";
    let m = object(CMD, p)?;
    let raw = text(CMD, m, "material")?;
    let target = parse_target(CMD, m)?;
    let scope = parse_scope(CMD, m)?;
    let blend = match opt_text(CMD, m, "mode")? {
        None | Some("paint") => false,
        Some("blend") => true,
        Some(o) => return Err(bad(CMD, format!("unknown mode `{}` (paint, blend)", clip(o)))),
    };
    let mut chosen = select(&s.doc()?.arch, &target, scope).map_err(|e| bad(CMD, e))?;
    let res = resolve_material(s, raw)?;
    // A blend takes a colour alone.
    let skipped = if blend { Vec::new() } else { without_garage_floors(s, &target, &res, &mut chosen)? };
    if let MaterialRef::Finish(f) = &res.material
        && let Some(sf) = chosen.iter().find(|sf| !finish_fits(sf, *f))
    {
        return Err(bad(CMD, format!("{} does not fit {}", f.name(), sf.key())));
    }
    let material_key = res.material.key();
    let d = s.doc_mut()?;
    let mut uses_image = false;
    for sf in &chosen {
        let key = sf.key();
        let old = d.arch.paints.remove(&key);
        let paint = if blend {
            // The surface keeps its material (painted or its own) and takes the new one's colour.
            Paint { tint: Some(res.mean), ..old.unwrap_or_default() }
        } else {
            Paint { material: Some(res.material.clone()), ..Default::default() }
        };
        // Painting a surface back to its unpainted material leaves no entry.
        let plain = paint.tint.is_none() && paint.material.as_ref().is_none_or(|m| m.key() == effective_material(&d.arch, sf));
        if !plain {
            uses_image |= !blend;
            d.arch.paints.insert(key, paint);
        }
    }
    if uses_image {
        res.store(&mut d.arch);
    }
    let note = d.arch.fit_images(MAX_IMAGE_FILES_BYTES);
    d.touch_arch();
    let mut painted: Vec<String> = chosen.iter().map(Surface::key).collect();
    painted.sort();
    painted.dedup();
    let mut out = json!({ "painted": painted, "material": material_key });
    if !skipped.is_empty() {
        out["skipped"] = json!(skipped.iter().map(Surface::key).collect::<Vec<_>>());
    }
    if let Some(note) = note {
        out["note"] = json!(note);
    }
    Ok(out)
}

// ---- paint.object ----

/// What an item replaces.
enum Replace {
    Pull { id: String, mesh: SymbolMesh },
    Front { door: bool, style: FrontStyle },
    Furnishing { rec: Box<ItemRecord>, size: [f64; 3], mesh: SymbolMesh },
}

fn front_style(rec: &ItemRecord) -> Option<(bool, FrontStyle)> {
    let rest = rec.id.strip_prefix("frontstyle:")?;
    let (kind, name) = rest.split_once('-')?;
    let door = match kind {
        "door" => true,
        "drawer" => false,
        _ => return None,
    };
    let style = rec.style.as_deref().and_then(FrontStyle::parse).or_else(|| FrontStyle::parse(name))?;
    Some((door, style))
}

fn is_pull(sf: &Surface) -> bool {
    matches!(sf, Surface::Cabinet { part: CabinetPart::Pull, .. })
}

fn is_front(sf: &Surface) -> bool {
    matches!(sf, Surface::Cabinet { part: CabinetPart::Front, .. })
}

fn is_furnishing(sf: &Surface) -> bool {
    matches!(sf, Surface::Furnishing { .. })
}

/// What item `id` does to the chosen surfaces; refused when it does not fit every one of them.
fn plan_replace(s: &mut Session, id: &str, target: &Surface, chosen: &[Surface]) -> Result<Replace> {
    const CMD: &str = "paint.object";
    s.library.sync_io();
    let rec = s.library.item(id).cloned().ok_or_else(|| bad(CMD, packs::no_item(s, id)))?;
    let fits = |want: fn(&Surface) -> bool, what: &str| {
        if chosen.iter().all(want) { Ok(()) } else { Err(bad(CMD, format!("`{}` is {what}, which does not fit {}", clip(id), target.key()))) }
    };
    match rec.kind {
        ItemKind::Symbol | ItemKind::Hardware if rec.symbol_type == "pull" => {
            fits(is_pull, "a pull")?;
            let mesh = s.library.symbol(id).map_err(|e| bad(CMD, e))?;
            Ok(Replace::Pull { id: rec.id, mesh })
        }
        ItemKind::Symbol => {
            let what = if rec.symbol_type.is_empty() { "a furnishing".to_string() } else { format!("a {}", rec.symbol_type) };
            fits(is_furnishing, &what)?;
            let (mesh, size) = s.library.symbol_and_size(&rec).map_err(|e| bad(CMD, e))?;
            let size = cadcraft_arch::library::placed_size(size).map_err(|e| bad(CMD, format!("`{}`: {e}", clip(id))))?;
            if !size.iter().all(|v| v.is_finite() && *v > 0.0) {
                return Err(bad(CMD, format!("`{}` has no usable size", clip(id))));
            }
            Ok(Replace::Furnishing { rec: Box::new(rec), size, mesh })
        }
        ItemKind::FrontStyle => {
            let (door, style) = front_style(&rec).ok_or_else(|| bad(CMD, format!("`{}` is not a door or drawer front style", clip(id))))?;
            fits(is_front, "a front style")?;
            Ok(Replace::Front { door, style })
        }
        _ => Err(bad(CMD, format!("`{}` cannot be painted onto a surface", clip(id)))),
    }
}

/// Apply a checked replacement to the objects behind `chosen`.
fn apply_replace(a: &mut ArchModel, plan: Replace, chosen: &[Surface]) {
    let cabinets: Vec<ArchId> = chosen
        .iter()
        .filter_map(|sf| match sf {
            Surface::Cabinet { cabinet, .. } => Some(*cabinet),
            _ => None,
        })
        .collect();
    let furnishings: Vec<ArchId> = chosen
        .iter()
        .filter_map(|sf| match sf {
            Surface::Furnishing { furnishing, .. } => Some(*furnishing),
            _ => None,
        })
        .collect();
    // The symbols the replaced objects used before.
    let mut old_symbols: Vec<String> = Vec::new();
    match plan {
        Replace::Pull { id, mesh } => {
            for c in a.cabinets.iter_mut().filter(|c| cabinets.contains(&c.id)) {
                old_symbols.extend(c.pull_symbol.replace(mesh.key.clone()));
                c.pull = Some(id.clone());
            }
            a.symbols.insert(mesh.key.clone(), mesh);
        }
        Replace::Front { door, style } => {
            for c in a.cabinets.iter_mut().filter(|c| cabinets.contains(&c.id)) {
                if door {
                    c.door_style = style;
                } else {
                    c.drawer_style = style;
                }
            }
        }
        Replace::Furnishing { rec, size, mesh } => {
            let mut new_symbol = Vec::new();
            for f in a.furnishings.iter_mut().filter(|f| furnishings.contains(&f.id)) {
                if f.symbol != mesh.key {
                    new_symbol.push(f.id);
                }
                old_symbols.push(std::mem::replace(&mut f.symbol, mesh.key.clone()));
                f.item = rec.id.clone();
                f.name = rec.name.clone();
                f.category = rec.category.clone();
                f.symbol_type = rec.symbol_type.clone();
                f.size = size;
                f.cutout = rec.cutout;
            }
            // Part paints of the old symbol do not address parts of the new one.
            for fid in new_symbol {
                let prefix = format!("furnishing/{}/", furnishing_label(fid));
                a.paints.retain(|k, _| !k.starts_with(&prefix));
            }
            a.symbols.insert(mesh.key.clone(), mesh);
        }
    }
    // An old symbol nothing uses any more leaves the drawing.
    for key in old_symbols {
        let used = a.furnishings.iter().any(|f| f.symbol == key) || a.cabinets.iter().any(|c| c.pull_symbol.as_deref() == Some(key.as_str()));
        if !used {
            a.symbols.remove(&key);
        }
    }
}

fn run_object(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "paint.object";
    let m = object(CMD, p)?;
    let id = text(CMD, m, "item")?;
    let target = parse_target(CMD, m)?;
    let scope = parse_scope(CMD, m)?;
    let chosen = select_objects(&s.doc()?.arch, &target, scope).map_err(|e| bad(CMD, e))?;
    let plan = plan_replace(s, id, &target, &chosen)?;
    let d = s.doc_mut()?;
    apply_replace(&mut d.arch, plan, &chosen);
    d.touch_arch();
    let mut replaced: Vec<String> = chosen.iter().map(Surface::key).collect();
    replaced.sort();
    replaced.dedup();
    Ok(json!({ "replaced": replaced }))
}

// ---- paint.pick ----

/// The library item of the object a surface belongs to: a cabinet's pull, its door style, a
/// furnishing's item.
fn item_at(model: &ArchModel, sf: &Surface) -> Option<String> {
    let cabinet = |id: &ArchId| model.cabinets.iter().find(|c| c.id == *id);
    match sf {
        Surface::Cabinet { cabinet: id, part: CabinetPart::Pull } => cabinet(id).and_then(|c| c.pull.clone()),
        Surface::Cabinet { cabinet: id, part: CabinetPart::Front } => cabinet(id).map(|c| format!("frontstyle:door-{}", c.door_style.name())),
        Surface::Furnishing { furnishing, .. } => model.furnishing(*furnishing).map(|f| f.item.clone()),
        _ => None,
    }
}

fn run_pick(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "paint.pick";
    let m = object(CMD, p)?;
    let target = parse_target(CMD, m)?;
    let uid = s.state()?.uid;
    let model = &s.doc()?.arch;
    if !surfaces(model).iter().any(|i| i.surface == target) {
        return Err(bad(CMD, format!("no such surface: {}", target.key())));
    }
    let material = effective_material(model, &target);
    let tint = model.paints.get(&target.key()).and_then(|p| p.tint).map(hex);
    remember(uid, Picked { material: material.clone(), item: item_at(model, &target) });
    Ok(json!({ "material": material, "tint": tint }))
}

// ---- interactive forms ----

/// What the eyedropper picked up last: the material key and the library item of the object it
/// was on (a pull, a front, a furnishing).
#[derive(Debug)]
struct Picked {
    material: String,
    item: Option<String>,
}

/// The eyedropper's last pick in each drawing (by its uid), until a painter started from the menu
/// in that drawing takes it.
static PICKS: Mutex<BTreeMap<u64, Picked>> = Mutex::new(BTreeMap::new());

/// Picks kept at most: past it the oldest drawing's goes first.
const MAX_PICKS: usize = 16;

fn remember(uid: u64, p: Picked) {
    let mut picks = PICKS.lock().unwrap_or_else(PoisonError::into_inner);
    picks.insert(uid, p);
    while picks.len() > MAX_PICKS {
        picks.pop_first();
    }
}

fn take_pick(uid: u64) -> Option<Picked> {
    PICKS.lock().unwrap_or_else(PoisonError::into_inner).remove(&uid)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Material,
    Object,
    Pick,
}

/// The painters ask for the material or item (unless the eyedropper's last pick supplies one),
/// then for surfaces to paint (a 3D pick arrives as the surface key typed in) until Enter; the
/// eyedropper asks for one surface. Each runs the JSON command's own code, and the whole
/// interactive run is one undo step.
struct PaintM {
    kind: Kind,
    value: Option<String>,
    scope: &'static str,
}

impl PaintM {
    fn new(kind: Kind) -> PaintM {
        PaintM { kind, value: None, scope: "component" }
    }

    /// The pick's material or item when this painter can use it.
    fn usable_pick(&self, s: &mut Session, p: Picked) -> Option<String> {
        s.library.sync_io();
        let kind_of = |id: &str| s.library.item(id).map(|r| r.kind);
        match self.kind {
            Kind::Material => match MaterialRef::parse(&p.material)? {
                MaterialRef::Item(id) => matches!(kind_of(&id), Some(ItemKind::Material | ItemKind::Finish)).then_some(p.material),
                _ => Some(p.material),
            },
            Kind::Object => p.item.filter(|id| matches!(kind_of(id), Some(ItemKind::Symbol | ItemKind::FrontStyle))),
            Kind::Pick => None,
        }
    }
}

impl Interactive for PaintM {
    fn name(&self) -> &'static str {
        match self.kind {
            Kind::Material => "paint.material",
            Kind::Object => "paint.object",
            Kind::Pick => "paint.pick",
        }
    }

    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        if self.kind != Kind::Pick
            && let Ok(uid) = s.state().map(|st| st.uid)
            && let Some(p) = take_pick(uid)
        {
            self.value = self.usable_pick(s, p);
        }
        Ok(Step::Continue)
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match (&self.value, self.kind) {
            (_, Kind::Pick) => Prompt::new("Select a surface to sample:", Accept::TEXT),
            (None, Kind::Material) => Prompt::new("Enter a material (finish name, #rrggbb or library item):", Accept::TEXT),
            (None, _) => Prompt::new("Enter a library item:", Accept::TEXT),
            (Some(v), _) => {
                Prompt::new(format!("Select a surface to paint with {v} or [Component/Object/Room/Floor/Plan] <{}>:", self.scope), Accept::TEXT)
                    .kw(&["Component", "Object", "Room", "Floor", "Plan"])
            }
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let t = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter => return Ok(Step::Done),
            Input::Text(t) | Input::Keyword(t) => t.trim().to_string(),
            _ => return Ok(Step::Continue),
        };
        if t.is_empty() {
            return Ok(Step::Done);
        }
        if self.kind == Kind::Pick {
            run_within(s, "paint.pick", &json!({ "target": t }))?;
            return Ok(Step::Done);
        }
        let Some(value) = self.value.clone() else {
            self.value = Some(t);
            return Ok(Step::Continue);
        };
        let lower = t.to_ascii_lowercase();
        if let Some(sc) = SCOPES.iter().find(|sc| **sc == lower) {
            self.scope = sc;
            return Ok(Step::Continue);
        }
        // The command's own code: the run's changes become one undo step when it ends.
        match self.kind {
            Kind::Material => run_within(s, "paint.material", &json!({ "material": value, "target": t, "scope": self.scope }))?,
            _ => run_within(s, "paint.object", &json!({ "item": value, "target": t, "scope": self.scope }))?,
        };
        Ok(Step::Continue)
    }
}

/// The interactive Material Painter: asks for a material (keyword or text), then paints the
/// surface under each plan click, or the surface key typed in (how a 3D pick arrives), until
/// Enter. `Material` asks for another material.
struct PaintMaterialTool {
    material: Option<String>,
    scope: &'static str,
}

impl Default for PaintMaterialTool {
    fn default() -> Self {
        Self { material: None, scope: "component" }
    }
}

impl PaintMaterialTool {
    /// The pick's material when this painter can use it.
    fn usable_pick(&self, s: &mut Session, p: Picked) -> Option<String> {
        s.library.sync_io();
        let kind_of = |id: &str| s.library.item(id).map(|r| r.kind);
        match MaterialRef::parse(&p.material)? {
            MaterialRef::Item(id) => matches!(kind_of(&id), Some(ItemKind::Material | ItemKind::Finish)).then_some(p.material),
            _ => Some(p.material),
        }
    }

    /// Paint `target`; a refusal is echoed and the tool keeps running.
    fn paint(&self, s: &mut Session, material: &str, target: &str) {
        if let Err(e) = run_within(s, "paint.material", &json!({ "material": material, "target": target, "scope": self.scope })) {
            s.echo(sentence(&strip_invalid_params(&e.to_string())));
        }
    }
}

impl Interactive for PaintMaterialTool {
    fn name(&self) -> &'static str {
        "paint.material"
    }

    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        // Try to use the last eyedropper pick if it's a material
        if let Ok(uid) = s.state().map(|st| st.uid)
            && let Some(p) = take_pick(uid)
        {
            self.material = self.usable_pick(s, p);
        }
        Ok(Step::Continue)
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match &self.material {
            None => Prompt::new("Pick a material in the Library, or choose a finish", Accept::TEXT)
                .kw(&["brick", "siding", "wood", "stone", "glass", "metal", "plaster", "drywall", "tile", "carpet", "concrete"]),
            Some(material) => Prompt::new(format!("Click a surface to paint with {material}"), Accept::POINT)
                .kw(&["Material", "Component", "Object", "Room", "Floor", "Plan"])
                .default(self.scope),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter => return Ok(Step::Done),
            Input::Point(pt) => {
                if let Some(material) = &self.material {
                    match plan_target(&s.doc()?.arch, pt) {
                        Some(surface) => self.paint(s, material, &surface.key()),
                        None => s.echo("Nothing to paint there."),
                    }
                }
            }
            Input::Text(t) | Input::Keyword(t) => {
                let t = t.trim();
                if t.is_empty() {
                    return Ok(Step::Done);
                }
                let Some(material) = &self.material else {
                    self.material = Some(t.to_string());
                    return Ok(Step::Continue);
                };
                if t.eq_ignore_ascii_case("material") {
                    self.material = None;
                } else if let Some(sc) = SCOPES.iter().find(|sc| sc.eq_ignore_ascii_case(t)) {
                    self.scope = sc;
                } else {
                    self.paint(s, material, t);
                }
            }
            _ => {}
        }
        Ok(Step::Continue)
    }
}

/// `msg` as a sentence: a capital first letter and a final period.
fn sentence(msg: &str) -> String {
    let mut chars = msg.chars();
    let mut out: String = chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect();
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// Strip the "invalid parameters for ..." lead from an error message for display.
fn strip_invalid_params(msg: &str) -> String {
    if let Some(rest) = msg.strip_prefix("invalid parameters for ") {
        // Remove the command name and the colon if present
        if let Some(colon_pos) = rest.find(": ") { rest[colon_pos + 2..].to_string() } else { rest.to_string() }
    } else {
        msg.to_string()
    }
}

/// How far past a wall's face, in metres, a plan click still means that face.
const FACE_REACH: f64 = 0.25;

/// The surface a plan click at `pt` paints, on the shown level (all levels when none is shown):
/// the face, on the click's side, of the nearest wall when the click is on it or just outside it,
/// else the floor of the room the click is in. `None` for nothing there or a non-finite point.
fn plan_target(model: &ArchModel, pt: Vec2) -> Option<Surface> {
    if !pt.is_finite() {
        return None;
    }
    let shown = model.plan_level;
    // A device answers a plan click within 0.12 m of its plan point, before walls.
    if let Some(e) = model
        .electrical
        .iter()
        .filter(|e| e.level == shown.unwrap_or(e.level))
        .find(|e| cadcraft_arch::electrical::place_device(model, e).is_ok_and(|p| (pt - p.at).len() <= 0.12))
    {
        return Some(Surface::Electrical(e.id));
    }
    // Distance to the centre line, the wall and the side of it the point is on.
    let nearest = model
        .walls
        .iter()
        .filter(|w| w.thickness > 0.0 && shown.is_none_or(|l| wall_on_level(model, w, l)))
        .filter_map(|w| {
            let d = w.end - w.start;
            let len = d.len();
            if !len.is_finite() || len < 1e-6 {
                return None;
            }
            let t = ((pt - w.start).dot(d) / (len * len)).clamp(0.0, 1.0);
            let off = pt - (w.start + d * t);
            let dist = off.len();
            let side = if off.dot(Vec2::new(-d.y, d.x)) >= 0.0 { Side::Left } else { Side::Right };
            dist.is_finite().then_some((dist, w, side))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((dist, w, side)) = nearest
        && dist <= w.thickness / 2.0 + FACE_REACH
    {
        return Some(Surface::WallSide { wall: w.id, side });
    }
    let levels: BTreeSet<u32> = match shown {
        Some(l) => BTreeSet::from([l]),
        None => model.rooms.iter().map(|r| r.level).collect(),
    };
    levels.into_iter().find_map(|l| room_at(model, l, pt)).map(Surface::RoomFloor)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use crate::library::testing::session;
    use crate::temp_dir::TempDir;
    use cadcraft_doc::arch::{Cabinet, Furnishing};
    use cadcraft_doc::{Room, Wall};
    use cadcraft_geom::Vec2;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vec2> {
        vec![Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)]
    }

    /// Two rooms side by side (r0 at x 0..4, r1 at x 10..14), each with a south wall whose left
    /// side faces it (w0, w1), and cabinets with the same pull: cb0 and cb1 in r0, cb2 in r1.
    fn setup(dir: &std::path::Path) -> Session {
        let mut s = session(dir);
        let d = s.doc_mut().unwrap();
        for x in [0.0, 10.0] {
            d.arch.push_wall(Wall::new(Vec2::new(x, 0.0), Vec2::new(x + 4.0, 0.0), 0.2));
            d.arch.push_room(Room { polygon: rect(x, 0.0, x + 4.0, 4.0), ..Default::default() });
        }
        for x in [1.0, 2.0, 11.0] {
            d.arch.push_cabinet(Cabinet {
                width: 0.6,
                depth: 0.6,
                position: Vec2::new(x, 1.0),
                pull: Some("own:pull-bar-128".into()),
                ..Default::default()
            });
        }
        d.touch_arch();
        s
    }

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    fn paint(s: &mut Session, material: &str, target: &str, scope: &str) -> Value {
        run(s, "paint.material", json!({"material": material, "target": target, "scope": scope}))
    }

    fn material(s: &Session, key: &str) -> Option<MaterialRef> {
        s.doc().unwrap().arch.paints.get(key).and_then(|p| p.material.clone())
    }

    fn undo_depth(s: &Session) -> usize {
        s.state().unwrap().undo.len()
    }

    /// The ids `arch.inspect {materials: true}` lists, in the order it lists them.
    fn material_ids(s: &mut Session) -> Vec<String> {
        run(s, "arch.inspect", json!({"materials": true}))["materials"]
            .as_array()
            .map(|rows| rows.iter().filter_map(|r| r["id"].as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }

    #[test]
    fn paint_room_scope_takes_like_materials_in_the_room() {
        let dir = TempDir::new("paint-room");
        let mut s = setup(&dir);
        // Room 0's ceiling and both rooms' inner wall sides share one colour.
        for t in ["room/r0/ceiling", "wall/w0/left", "wall/w1/left"] {
            paint(&mut s, "#102030", t, "component");
        }
        let r = paint(&mut s, "#c04020", "wall/w0/left", "room");
        // The like surfaces in room 0 only: not its floor (another material), not room 1's wall.
        assert_eq!(r["painted"], json!(["room/r0/ceiling", "wall/w0/left"]));
        assert_eq!(material(&s, "wall/w0/left"), Some(MaterialRef::Colour([0xc0, 0x40, 0x20])));
        assert_eq!(material(&s, "wall/w1/left"), Some(MaterialRef::Colour([0x10, 0x20, 0x30])));
        assert_eq!(material(&s, "room/r0/floor"), None);
        // Both carcasses in room 0, not the one in room 1.
        let r = paint(&mut s, "#ffffff", "cabinet/cb0/carcass", "room");
        assert_eq!(r["painted"], json!(["cabinet/cb0/carcass", "cabinet/cb1/carcass"]));
        // An exterior side has no room: just itself.
        let r = paint(&mut s, "#ffffff", "wall/w0/right", "room");
        assert_eq!(r["painted"], json!(["wall/w0/right"]));
    }

    #[test]
    fn paint_plan_scope_takes_every_like_material() {
        let dir = TempDir::new("paint-plan");
        let mut s = setup(&dir);
        let r = paint(&mut s, "brick", "wall/w0/right", "plan");
        // The right sides share the default wall material; the left sides face rooms (drywall).
        assert_eq!(r["painted"], json!(["wall/w0/right", "wall/w1/right"]));
        assert_eq!(material(&s, "wall/w1/right"), Some(MaterialRef::Finish(Finish::Brick)));
        assert_eq!(material(&s, "wall/w1/left"), None);
        let r = paint(&mut s, "#ffffff", "room/r0/ceiling", "plan");
        assert_eq!(r["painted"], json!(["room/r0/ceiling", "room/r1/ceiling"]));
        // Object scope: every surface of the clicked cabinet.
        let r = paint(&mut s, "#808080", "cabinet/cb2/front", "object");
        assert_eq!(r["painted"], json!(["cabinet/cb2/carcass", "cabinet/cb2/front", "cabinet/cb2/pull"]));
    }

    #[test]
    fn paint_takes_a_built_in_material() {
        let dir = TempDir::new("paint-builtin");
        let mut s = setup(&dir);
        paint(&mut s, "material:wood-oak", "room/r0/floor", "component");
        assert_eq!(material(&s, "room/r0/floor"), Some(MaterialRef::Item("material:wood-oak".into())));
        assert!(s.doc().unwrap().arch.images.contains_key("material:wood-oak"));
    }

    #[test]
    fn paint_blend_keeps_the_material_and_tints() {
        let dir = TempDir::new("paint-blend");
        let mut s = setup(&dir);
        paint(&mut s, "brick", "wall/w0/right", "component");
        run(&mut s, "paint.material", json!({"material": "#c04020", "target": "wall/w0/right", "scope": "component", "mode": "blend"}));
        let p = s.doc().unwrap().arch.paints.get("wall/w0/right").cloned().unwrap();
        assert_eq!(p.material, Some(MaterialRef::Finish(Finish::Brick)));
        assert_eq!(p.tint, Some([0xc0, 0x40, 0x20]));
        // On an unpainted surface the material stays unpainted and the tint is the finish's mean.
        run(&mut s, "paint.material", json!({"material": "wood", "target": "room/r1/floor", "scope": "component", "mode": "blend"}));
        let p = s.doc().unwrap().arch.paints.get("room/r1/floor").cloned().unwrap();
        assert_eq!(p.material, None);
        assert_eq!(p.tint, Some(finish_mean(Finish::Wood)));
        // An image material keeps the image and tints it; blending with an image tints by its mean
        // and stores no image the surface does not use.
        paint(&mut s, "material-oak", "room/r0/floor", "component");
        run(&mut s, "paint.material", json!({"material": "#3060a0", "target": "room/r0/floor", "scope": "component", "mode": "blend"}));
        let p = s.doc().unwrap().arch.paints.get("room/r0/floor").cloned().unwrap();
        assert_eq!((p.material, p.tint), (Some(MaterialRef::Item("material-oak".into())), Some([0x30, 0x60, 0xa0])));
        run(&mut s, "paint.material", json!({"material": "material-marble", "target": "room/r0/ceiling", "scope": "component", "mode": "blend"}));
        let marble = s.library.image("material-marble").unwrap().mean_srgb();
        let m = &s.doc().unwrap().arch;
        assert_eq!(m.paints.get("room/r0/ceiling").and_then(|p| p.tint), Some(marble));
        assert!(!m.images.contains_key("material-marble"));
        assert!(m.images.contains_key("material-oak"));
    }

    #[test]
    fn paint_takes_a_built_in_material_and_stores_its_image() {
        let dir = TempDir::new("paint-builtin");
        let mut s = setup(&dir);
        let id = "material:wood-oak";
        assert!(s.library.material_spec(id).is_some());
        paint(&mut s, id, "room/r0/floor", "component");
        assert_eq!(material(&s, "room/r0/floor"), Some(MaterialRef::Item(id.into())));
        assert!(s.doc().unwrap().arch.images.contains_key(id));
    }

    #[test]
    fn paint_refuses_unfit_finishes_and_unknown_targets() {
        let dir = TempDir::new("paint-refuse");
        let mut s = setup(&dir);
        // The left side of w0 and room 0's floor share one colour, so siding at plan scope takes
        // the floor too, which siding does not fit.
        paint(&mut s, "#123456", "wall/w0/left", "component");
        paint(&mut s, "#123456", "room/r0/floor", "component");
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        let e = s.execute("paint.material", &json!({"material": "siding", "target": "wall/w0/left", "scope": "plan"})).unwrap_err().to_string();
        assert!(e.contains("room/r0/floor"), "{e}");
        for p in [
            json!({"material": "shingles", "target": "wall/w0/left", "scope": "component"}),
            json!({"material": "shingles", "target": "room/r0/floor", "scope": "component"}),
            json!({"material": "brick", "target": "roof/r0", "scope": "component"}),
            json!({"material": "#c04020", "target": "wall/w9/left", "scope": "component"}),
            json!({"material": "#c04020", "target": "wall/w0/up", "scope": "component"}),
            json!({"material": "#c04020", "target": "nonsense", "scope": "component"}),
            json!({"material": "#c04020", "target": 7, "scope": "component"}),
            json!({"material": "#c04020", "target": "wall/w0/left", "scope": "galaxy"}),
            json!({"material": "#c04020", "target": "wall/w0/left", "scope": 2}),
            json!({"material": "#c04020", "target": "wall/w0/left"}),
            json!({"material": "#c04020", "target": "wall/w0/left", "scope": "component", "mode": "smear"}),
            json!({"material": "#c04020", "target": "wall/w0/left", "scope": "component", "mode": true}),
            json!({"material": "#12345", "target": "wall/w0/left", "scope": "component"}),
            json!({"material": "#c0402g", "target": "wall/w0/left", "scope": "component"}),
            json!({"material": "unobtainium", "target": "wall/w0/left", "scope": "component"}),
            json!({"material": "default:floor", "target": "room/r0/floor", "scope": "component"}),
            json!({"material": "armchair", "target": "wall/w0/left", "scope": "component"}),
            json!({"material": "own:pull-knob-32", "target": "wall/w0/left", "scope": "component"}),
            json!({"material": "", "target": "wall/w0/left", "scope": "component"}),
            json!({"material": 5, "target": "wall/w0/left", "scope": "component"}),
            json!({"target": "wall/w0/left", "scope": "component"}),
            json!(["wall/w0/left"]),
        ] {
            assert!(s.execute("paint.material", &p).is_err(), "{p}");
        }
        for p in [json!({"target": "wall/w9/left"}), json!({"target": "roof/r7"}), json!({"target": 3}), json!({})] {
            assert!(s.execute("paint.pick", &p).is_err(), "{p}");
        }
        assert_eq!(s.doc().unwrap().arch, before);
        assert_eq!(undo_depth(&s), depth);
    }

    #[test]
    fn paint_stores_the_item_image() {
        let dir = TempDir::new("paint-image");
        let mut s = setup(&dir);
        paint(&mut s, "material-oak", "room/r0/floor", "component");
        assert_eq!(material(&s, "room/r0/floor"), Some(MaterialRef::Item("material-oak".into())));
        let want = s.library.image("material-oak").unwrap();
        assert!(want.is_valid());
        assert_eq!(s.doc().unwrap().arch.images.get("material-oak"), Some(&want));
        // The eyedropper's key form names the same item.
        paint(&mut s, "item:material-oak", "room/r1/floor", "component");
        assert_eq!(material(&s, "room/r1/floor"), Some(MaterialRef::Item("material-oak".into())));
        assert_eq!(s.doc().unwrap().arch.images.len(), 1);
        // A library finish item paints the finish and stores no image.
        paint(&mut s, "finish:carpet", "room/r1/floor", "component");
        assert_eq!(material(&s, "room/r1/floor"), Some(MaterialRef::Finish(Finish::Carpet)));
        assert_eq!(s.doc().unwrap().arch.images.len(), 1);
    }

    #[test]
    fn item_normal_map_loads_with_paint() {
        let dir = TempDir::new("paint-normal-item");
        let mut s = setup(&dir);
        std::fs::create_dir_all(dir.join("user")).unwrap();
        let image = cadcraft_doc::arch::ImageRgba { width: 64, height: 64, rgba: vec![255; 64 * 64 * 4], ..Default::default() };
        let mut normal = cadcraft_doc::arch::ImageRgba { width: 64, height: 64, rgba: vec![0; 64 * 64 * 4], ..Default::default() };
        for (i, px) in normal.rgba.iter_mut().enumerate() {
            if i % 4 == 0 {
                *px = 255;
            } else if i % 4 == 1 {
                *px = 128;
            } else if i % 4 == 2 {
                *px = 255;
            } else {
                *px = 255;
            }
        }
        std::fs::write(dir.join("user").join("test-mat.png"), cadcraft_io::png::encode_rgba8(image.width, image.height, &image.rgba).unwrap())
            .unwrap();
        std::fs::write(
            dir.join("user").join("test-mat-normal.png"),
            cadcraft_io::png::encode_rgba8(normal.width, normal.height, &normal.rgba).unwrap(),
        )
        .unwrap();
        s.library.add_user_item(ItemRecord {
            id: "test-mat".into(),
            name: "Test Mat".into(),
            category: "Materials".into(),
            folder: "Images".into(),
            kind: ItemKind::Material,
            file: Some("test-mat.png".into()),
            normal_map: Some("test-mat-normal.png".into()),
            licence: "CC0-1.0".into(),
            source: "local".into(),
            catalog: "user".into(),
            read_only: false,
            ..Default::default()
        });
        let before = s.doc().unwrap().arch.clone();
        let result = paint(&mut s, "test-mat", "room/r0/floor", "component");
        assert_eq!(result["painted"], json!(["room/r0/floor"]));
        assert_eq!(material(&s, "room/r0/floor"), Some(MaterialRef::Item("test-mat".into())));
        assert_eq!(s.doc().unwrap().arch.images.get("test-mat").map(|img| img.is_valid()), Some(true));
        assert_eq!(s.doc().unwrap().arch.images.get("test-mat:normal").map(|img| img.is_valid()), Some(true));
        assert_ne!(s.doc().unwrap().arch, before);
    }

    /// Write an `n` x `n` picture of `px` as `name` in `dir`; its path.
    fn picture(dir: &TempDir, name: &str, n: u32, px: impl Fn(u32, u32) -> [u8; 4]) -> String {
        let rgba: Vec<u8> = (0..n * n).flat_map(|i| px(i % n, i / n)).collect();
        let path = dir.join(name);
        std::fs::write(&path, cadcraft_io::png::encode_rgba8(n, n, &rgba).unwrap()).unwrap();
        path.to_str().unwrap().to_string()
    }

    #[test]
    fn a_scanned_material_is_painted_with_every_map_in_one_step() {
        let dir = TempDir::new("paint-scan");
        let mut s = setup(&dir);
        let noise = |x: u32, y: u32| (x.wrapping_mul(97) ^ y.wrapping_mul(57)) as u8;
        let colour = picture(&dir, "oak.png", 600, |x, y| [160 + noise(x, y) % 30, 110, 70, 255]);
        let rough = picture(&dir, "oak-rough.png", 512, |x, _| [(x / 2) as u8, (x / 2) as u8, (x / 2) as u8, 255]);
        let height = picture(&dir, "oak-height.png", 512, |x, _| if x % 64 < 4 { [0, 0, 0, 255] } else { [255; 4] });
        let made = run(
            &mut s,
            "material.new",
            json!({"name": "Scanned oak", "class": "wood", "size": [1.2, 0.8], "texture": colour, "roughnessMap": rough, "heightMap": height, "grain": "up"}),
        );
        let id = made["item"].as_str().unwrap().to_string();
        let (before, depth) = (s.doc().unwrap().arch.clone(), undo_depth(&s));
        for target in ["wall/w0/left", "room/r0/floor"] {
            paint(&mut s, &id, target, "component");
        }
        assert_eq!(undo_depth(&s), depth + 2, "one step a paint");
        let arch = s.doc().unwrap().arch.clone();
        // The pictures are files under the item's keys, not pixels; the relief is made from the height.
        assert!(!arch.images.contains_key(&id));
        let keys: Vec<String> = arch.image_files.keys().cloned().collect();
        assert_eq!(keys, [id.clone(), format!("{id}:height"), format!("{id}:normal"), format!("{id}:roughness")]);
        assert_eq!(arch.image_files[&id].size, [600, 600]);
        let maps = &arch.materials[&id].maps;
        assert_eq!((maps.roughness_map.clone(), maps.grain_up, maps.normal_down), (Some(format!("{id}:roughness")), true, false));
        // The scene shows all of them at the material's real size.
        let scene = cadcraft_arch3d::Scene3d::build(&arch);
        for name in ["paint:wall/w0/left", "paint:room/r0/floor"] {
            let def = &scene.materials[name];
            assert_eq!((def.tile, def.roughness, def.normal_up), ([1.2, 0.8], 1.0, true), "{name}");
            for key in [&def.texture, &def.normal_texture, &def.roughness_texture] {
                assert!(key.as_deref().is_some_and(|k| scene.image(k).is_some()), "{name}: {key:?}");
            }
            // A metre of the surface is a metre of the picture.
            let mesh = scene.meshes.iter().find(|m| m.material == name).unwrap();
            let edge = |a: usize, b: usize| {
                let len = |d: Vec<f32>| d.iter().map(|v| v * v).sum::<f32>().sqrt();
                let world = len((0..3).map(|k| mesh.positions[a][k] - mesh.positions[b][k]).collect());
                (world, len((0..2).map(|k| mesh.uvs[a][k] - mesh.uvs[b][k]).collect()))
            };
            for t in mesh.indices.chunks_exact(3) {
                let (world, uv) = edge(t[0] as usize, t[1] as usize);
                assert!((world - uv).abs() < 2e-3 * world.max(1.0), "{name}: {world} m is {uv} m of the picture");
            }
        }
        // It survives the drawing file, and one undo takes a paint and its pictures back.
        let dxf = cadcraft_io::write(s.doc().unwrap(), "scan.dxf").unwrap();
        let back = cadcraft_io::read(&dxf, "scan.dxf").unwrap();
        assert_eq!(back.arch.image_files, arch.image_files);
        assert_eq!(back.arch.materials, arch.materials);
        run(&mut s, "undo", json!({}));
        run(&mut s, "undo", json!({}));
        assert_eq!(s.doc().unwrap().arch, before);
        // Its copy in the user catalog paints the same.
        let copy = run(&mut s, "library.copy", json!({"item": id}))["item"].as_str().unwrap().to_string();
        paint(&mut s, &copy, "wall/w0/left", "component");
        assert_eq!(s.doc().unwrap().arch.image_files.len(), 4);
    }

    #[test]
    fn a_maps_mistake_is_refused_before_anything_is_written() {
        let dir = TempDir::new("paint-scan-refused");
        let mut s = setup(&dir);
        let rough = picture(&dir, "r.png", 8, |_, _| [90; 4]);
        for p in [
            json!({"name": "A", "roughnessMap": rough}),
            json!({"name": "A", "texture": rough, "roughnessMap": "/no/such/file.png"}),
            json!({"name": "A", "texture": rough, "normalStyle": "sideways"}),
            json!({"name": "A", "texture": rough, "grain": 3}),
        ] {
            assert!(s.execute("material.new", &p).is_err(), "{p}");
        }
        assert!(!dir.join("user").exists() || std::fs::read_dir(dir.join("user")).unwrap().count() == 0);
    }

    #[test]
    fn paint_is_one_undo_step() {
        let dir = TempDir::new("paint-undo");
        let mut s = setup(&dir);
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        let r = paint(&mut s, "#c04020", "wall/w0/right", "plan");
        assert_eq!(r["painted"].as_array().map(Vec::len), Some(2));
        assert_eq!(s.doc().unwrap().arch.paints.len(), 2);
        assert_eq!(undo_depth(&s), depth + 1);
        run(&mut s, "undo", json!({}));
        assert_eq!(s.doc().unwrap().arch, before);
        run(&mut s, "redo", json!({}));
        assert_eq!(s.doc().unwrap().arch.paints.len(), 2);
        // Painting a surface back to its unpainted material removes its entry.
        s.doc_mut().unwrap().arch.rooms[0].floor_finish = Some(Finish::Wood);
        paint(&mut s, "#c04020", "room/r0/floor", "component");
        assert!(s.doc().unwrap().arch.paints.contains_key("room/r0/floor"));
        let r = paint(&mut s, "wood", "room/r0/floor", "component");
        assert_eq!(r["painted"], json!(["room/r0/floor"]));
        assert!(!s.doc().unwrap().arch.paints.contains_key("room/r0/floor"));
        let r = run(&mut s, "paint.pick", json!({"target": "room/r0/floor"}));
        assert_eq!(r["material"], "finish:wood");
    }

    /// The parts of a roof's edges take a paint of their own: it shows in the scene, one undo takes it back, it is
    /// saved and loaded, and it goes when the roof goes.
    #[test]
    fn the_edges_of_a_roof_are_painted() {
        let dir = TempDir::new("paint-roof-edges");
        let mut s = session(&dir);
        run(&mut s, "wall", json!({"points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true}));
        let ends = json!([{"wall": "w1", "roof": "gable"}, {"wall": "w3", "roof": "gable"}]);
        run(&mut s, "roofauto", json!({"style": "gable", "overhang": 0.5, "gutters": true, "gableTrim": "truss", "walls": ends}));
        let names = |s: &Session| -> Vec<String> {
            let scene = cadcraft_arch3d::Scene3d::build(&s.doc().unwrap().arch);
            scene.meshes.iter().map(|m| m.material.clone()).filter(|m| ["roof", "fascia", "soffit"].iter().any(|p| m.contains(p))).collect()
        };
        let before = s.doc().unwrap().arch.clone();
        let r = paint(&mut s, "#ffffff", "roof/r0/fascia", "component");
        assert_eq!(r["painted"], json!(["roof/r0/fascia"]));
        let now = names(&s);
        assert!(now.contains(&"paint:roof/r0/fascia".to_string()) && !now.contains(&"fascia".to_string()), "{now:?}");
        assert!(now.contains(&"fascia-rake".to_string()) && now.contains(&"roof".to_string()), "{now:?}");
        run(&mut s, "undo", json!({}));
        assert_eq!(s.doc().unwrap().arch, before);
        // The whole roof: every part it has.
        let r = paint(&mut s, "#ffffff", "roof/r0/fascia", "object");
        assert_eq!(r["painted"], json!(["roof/r0", "roof/r0/fascia", "roof/r0/gutter", "roof/r0/rake", "roof/r0/soffit", "roof/r0/timber"]));
        assert!(names(&s).iter().all(|n| n.starts_with("paint:")), "{:?}", names(&s));
        assert_eq!(run(&mut s, "paint.pick", json!({"target": "roof/r0/gutter"}))["material"], "colour:#ffffff");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc().unwrap()).as_bytes()).unwrap();
        assert_eq!(back.arch.paints, s.doc().unwrap().arch.paints, "saved and loaded");
        // What the roof does not have cannot be painted: a hip has no rakes.
        s.doc_mut().unwrap().arch.paints.clear();
        run(&mut s, "roof.edit", json!({"id": "r0", "style": "hip", "gutters": false, "gableTrim": "none"}));
        for w in ["w1", "w3"] {
            run(&mut s, "wall.roof", json!({"id": w, "roof": "hip"}));
        }
        for gone in ["roof/r0/rake", "roof/r0/gutter", "roof/r0/timber", "roof/r9/fascia", "roof/r0/ridge"] {
            assert!(s.execute("paint.material", &json!({"material": "wood", "target": gone, "scope": "component"})).is_err(), "{gone}");
        }
        paint(&mut s, "wood", "roof/r0/soffit", "component");
        s.doc_mut().unwrap().arch.remove_roof(cadcraft_doc::ArchId(0));
        assert!(s.doc().unwrap().arch.paints.is_empty());
    }

    /// The boards up the front of a dormer take the paint of the rakes, on a roof that has no rakes of its own too.
    #[test]
    fn the_rakes_of_a_dormer_on_a_hip_roof_are_painted() {
        for (kind, rakes) in [("gable", true), ("shed", true), ("arched", true), ("eyebrow", true), ("hip", false), ("skylight", false)] {
            let dir = TempDir::new("paint-dormer-rakes");
            let mut s = session(&dir);
            run(&mut s, "wall", json!({"points": [[0, 0], [12, 0], [12, 9], [0, 9]], "closed": true, "exterior": true}));
            run(&mut s, "roofauto", json!({"style": "hip", "overhang": 0.5, "pitch": 9}));
            if kind == "skylight" {
                run(&mut s, "skylight", json!({"at": [6, 1.2]}));
            } else {
                run(&mut s, "dormer", json!({"at": [6, 1.2], "kind": kind}));
            }
            let model = &s.doc().unwrap().arch;
            assert_eq!(cadcraft_arch::dormer::standing_in(model).len(), 1, "{kind}");
            let bare = |s: &Session| {
                let scene = cadcraft_arch3d::Scene3d::build(&s.doc().unwrap().arch);
                scene.meshes.iter().filter(|m| m.material == "fascia-dormer-rake").count()
            };
            assert_eq!(bare(&s), usize::from(rakes), "{kind}");
            let asked = s.execute("paint.material", &json!({"material": "#ffffff", "target": "roof/r0/rake", "scope": "component"}));
            assert_eq!(asked.is_ok(), rakes, "{kind}: {asked:?}");
            assert_eq!(bare(&s), 0, "{kind}");
            if rakes {
                s.execute("undo", &json!({})).unwrap();
                let r = paint(&mut s, "#ffffff", "roof/r0/fascia", "object");
                assert!(r["painted"].as_array().unwrap().contains(&json!("roof/r0/rake")), "{kind}: {r}");
            }
        }
        // A roof through points that ends as high as it starts has rake boards.
        let dir = TempDir::new("paint-curved-rakes");
        let mut s = session(&dir);
        run(&mut s, "wall", json!({"points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true}));
        run(&mut s, "roofauto", json!({"style": "curved", "overhang": 0.5, "curvePoints": [[0, 0], [2, 1.2], [4, 1.5], [6, 1], [8, 0]]}));
        assert_eq!(paint(&mut s, "#ffffff", "roof/r0/rake", "component")["painted"], json!(["roof/r0/rake"]));
    }

    /// The mesh materials of opening `id`, in scene order.
    fn parts_of(s: &Session, id: u32) -> Vec<String> {
        let scene = cadcraft_arch3d::Scene3d::build(&s.doc().unwrap().arch);
        let of = |m: &&cadcraft_arch3d::Mesh| {
            let key = cadcraft_arch3d::incremental::object_key(m);
            key.kind.label(key.id) == format!("o{id}")
        };
        scene.meshes.iter().filter(of).map(|m| m.material.clone()).collect()
    }

    /// The leaf and the frame of a door and the frame of a window take a paint of their own: it shows in the scene, one
    /// undo takes it back, and it goes when the opening goes.
    #[test]
    fn a_door_leaf_and_a_window_frame_are_painted() {
        let dir = TempDir::new("paint-opening");
        let mut s = setup(&dir);
        run(&mut s, "door", json!({"wall": "w0", "offset": 1.0}));
        run(&mut s, "window", json!({"wall": "w0", "offset": 3.0, "style": "double-hung", "width": 1.0, "grille": {"across": 2, "down": 2}}));
        let before = s.doc().unwrap().arch.clone();
        let r = paint(&mut s, "#1c1d1f", "opening/o0/leaf", "component");
        assert_eq!(r["painted"], json!(["opening/o0/leaf"]));
        let parts = parts_of(&s, 0);
        assert!(parts.contains(&"paint:opening/o0/leaf".to_string()) && !parts.contains(&"door-leaf".to_string()), "{parts:?}");
        assert!(parts.contains(&"door-frame".to_string()), "the frame keeps its own look: {parts:?}");
        let def = cadcraft_arch3d::Scene3d::build(&s.doc().unwrap().arch).materials["paint:opening/o0/leaf"].clone();
        assert!(def.base_color[..3].iter().all(|c| *c < 0.02), "{def:?}");
        run(&mut s, "undo", json!({}));
        assert_eq!(s.doc().unwrap().arch, before);
        // The frame of a window is its sashes, mullions and bars too.
        paint(&mut s, "#1c1d1f", "opening/o1/frame", "component");
        let parts = parts_of(&s, 1);
        assert!(parts.contains(&"paint:opening/o1/frame".to_string()), "{parts:?}");
        assert!(!parts.iter().any(|p| ["window-frame", "window-sash", "window-mullion", "window-grille"].contains(&p.as_str())), "{parts:?}");
        assert!(parts.contains(&"window-glass".to_string()), "{parts:?}");
        // Alike: both frames on the plan, but not the leaf.
        let r = paint(&mut s, "wood", "opening/o0/frame", "plan");
        assert_eq!(r["painted"], json!(["opening/o0/frame"]), "the window's frame no longer looks the same");
        let r = paint(&mut s, "wood", "opening/o0/leaf", "object");
        let painted: Vec<&str> = r["painted"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert!(painted.contains(&"opening/o0/leaf") && painted.contains(&"opening/o0/frame") && !painted.iter().any(|p| p.contains("o1")), "{r}");
        let listed = run(&mut s, "arch.inspect", json!({"surfaces": true}));
        let keys: Vec<&str> = listed["surfaces"].as_array().unwrap().iter().filter_map(|r| r["surface"].as_str()).collect();
        assert!(keys.contains(&"opening/o0/leaf") && keys.contains(&"opening/o1/frame"), "{keys:?}");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc().unwrap()).as_bytes()).unwrap();
        assert_eq!(back.arch.paints, s.doc().unwrap().arch.paints, "saved and loaded");
        // What an opening does not have cannot be painted.
        for gone in ["opening/o1/leaf", "opening/o9/leaf", "opening/o0/hinge"] {
            assert!(s.execute("paint.material", &json!({"material": "wood", "target": gone, "scope": "component"})).is_err(), "{gone}");
        }
        s.doc_mut().unwrap().arch.remove_opening(cadcraft_doc::ArchId(0));
        assert!(!s.doc().unwrap().arch.paints.keys().any(|k| k.starts_with("opening/o0/")));
    }

    /// A frame with a material of its own (`opening.frame`) answers the eyedropper with it, and a paint goes over it.
    #[test]
    fn a_painted_frame_goes_over_the_frame_material() {
        let dir = TempDir::new("paint-metal-frame");
        let mut s = setup(&dir);
        run(&mut s, "window", json!({"wall": "w0", "offset": 2.0, "width": 1.0}));
        run(&mut s, "opening.frame", json!({"style": "metal"}));
        let pick = |s: &mut Session| run(s, "paint.pick", json!({"target": "opening/o0/frame"}))["material"].clone();
        assert_eq!(pick(&mut s), json!("colour:#1c1d1f"));
        paint(&mut s, "#c04020", "opening/o0/frame", "component");
        assert_eq!(pick(&mut s), json!("colour:#c04020"));
        assert!(parts_of(&s, 0).contains(&"paint:opening/o0/frame".to_string()));
        paint(&mut s, "#1c1d1f", "opening/o0/frame", "component");
        assert!(s.doc().unwrap().arch.paints.is_empty(), "back to its own material leaves no entry");
    }

    #[test]
    fn paint_object_replaces_like_pulls_in_the_room() {
        let dir = TempDir::new("paint-object");
        let mut s = setup(&dir);
        let depth = undo_depth(&s);
        let r = run(&mut s, "paint.object", json!({"item": "own:pull-knob-32", "target": "cabinet/cb0/pull", "scope": "room"}));
        assert_eq!(r["replaced"], json!(["cabinet/cb0/pull", "cabinet/cb1/pull"]));
        assert_eq!(undo_depth(&s), depth + 1);
        let knob = s.library.symbol("own:pull-knob-32").unwrap();
        let m = &s.doc().unwrap().arch;
        let pulls: Vec<_> = m.cabinets.iter().map(|c| c.pull.clone().unwrap_or_default()).collect();
        assert_eq!(pulls, ["own:pull-knob-32", "own:pull-knob-32", "own:pull-bar-128"]);
        assert_eq!(m.cabinets[0].pull_symbol.as_deref(), Some(knob.key.as_str()));
        assert_eq!(m.symbols.get(&knob.key), Some(&knob));
        // Door and drawer front styles.
        run(&mut s, "paint.object", json!({"item": "frontstyle:door-shaker", "target": "cabinet/cb2/front", "scope": "component"}));
        run(&mut s, "paint.object", json!({"item": "frontstyle:drawer-raised-panel", "target": "cabinet/cb2/front", "scope": "component"}));
        let c = &s.doc().unwrap().arch.cabinets[2];
        assert_eq!((c.door_style, c.drawer_style), (FrontStyle::Shaker, FrontStyle::RaisedPanel));
        assert_eq!(s.doc().unwrap().arch.cabinets[1].door_style, FrontStyle::Slab);
        // Plan scope takes every like pull; the old symbol nothing uses leaves the drawing.
        let r = run(&mut s, "paint.object", json!({"item": "own:pull-bar-128", "target": "cabinet/cb1/pull", "scope": "plan"}));
        assert_eq!(r["replaced"], json!(["cabinet/cb0/pull", "cabinet/cb1/pull"]));
        assert!(!s.doc().unwrap().arch.symbols.contains_key(&knob.key));
        run(&mut s, "undo", json!({}));
        assert_eq!(s.doc().unwrap().arch.cabinets[0].pull.as_deref(), Some("own:pull-knob-32"));
    }

    #[test]
    fn paint_object_replaces_like_furnishings() {
        let dir = TempDir::new("paint-object-furnishing");
        let mut s = setup(&dir);
        let chair = s.library.symbol("armchair").unwrap();
        let d = s.doc_mut().unwrap();
        for (at, rotation) in [([1.0, 3.0], 0.0), ([3.0, 3.0], 90.0), ([12.0, 3.0], 0.0)] {
            let f = Furnishing {
                item: "armchair".into(),
                symbol: chair.key.clone(),
                at,
                rotation,
                elevation: 0.1,
                size: [0.6, 0.6, 0.9],
                ..Default::default()
            };
            d.arch.push_furnishing(f);
        }
        d.arch.symbols.insert(chair.key.clone(), chair.clone());
        d.arch.paints.insert("furnishing/f1/0".into(), Paint { tint: Some([1, 2, 3]), ..Default::default() });
        d.touch_arch();
        let r = run(&mut s, "paint.object", json!({"item": "sofa-futon", "target": "furnishing/f1/0", "scope": "room"}));
        assert_eq!(r["replaced"], json!(["furnishing/f0/0", "furnishing/f1/0"]));
        let sofa = s.library.symbol("sofa-futon").unwrap();
        let m = &s.doc().unwrap().arch;
        let f1 = m.furnishing(ArchId(1)).unwrap();
        assert_eq!(
            (f1.item.as_str(), f1.symbol.as_str(), f1.at, f1.rotation, f1.elevation),
            ("sofa-futon", sofa.key.as_str(), [3.0, 3.0], 90.0, 0.1)
        );
        assert_eq!(f1.size, s.library.item("sofa-futon").and_then(|r| r.size).unwrap());
        assert_eq!(m.furnishing(ArchId(2)).unwrap().item, "armchair");
        // The armchair symbol stays for f2; the old part paint is gone.
        assert!(m.symbols.contains_key(&chair.key) && m.symbols.contains_key(&sofa.key));
        assert!(!m.paints.contains_key("furnishing/f1/0"));
        // A pull is no furnishing.
        assert!(s.execute("paint.object", &json!({"item": "own:pull-knob-32", "target": "furnishing/f2/0", "scope": "component"})).is_err());
    }

    #[test]
    fn paint_object_refuses_a_mismatch() {
        let dir = TempDir::new("paint-mismatch");
        let mut s = setup(&dir);
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        for p in [
            json!({"item": "sofa-chaise", "target": "cabinet/cb0/pull", "scope": "room"}),
            json!({"item": "sofa-chaise", "target": "cabinet/cb0/front", "scope": "component"}),
            json!({"item": "own:pull-knob-32", "target": "wall/w0/left", "scope": "room"}),
            json!({"item": "own:pull-knob-32", "target": "cabinet/cb0/front", "scope": "component"}),
            json!({"item": "own:pull-knob-32", "target": "cabinet/cb9/pull", "scope": "room"}),
            json!({"item": "own:pull-knob-32", "target": "cabinet/cb0/pull", "scope": "galaxy"}),
            json!({"item": "own:pull-knob-32", "target": "cabinet/cb0/pull"}),
            json!({"item": "frontstyle:door-shaker", "target": "cabinet/cb0/pull", "scope": "component"}),
            json!({"item": "material-oak", "target": "cabinet/cb0/pull", "scope": "component"}),
            json!({"item": "finish:brick", "target": "cabinet/cb0/carcass", "scope": "component"}),
            json!({"item": "cabinet:base", "target": "cabinet/cb0/front", "scope": "component"}),
            json!({"item": "no-such-item", "target": "cabinet/cb0/pull", "scope": "component"}),
            json!({"item": 3, "target": "cabinet/cb0/pull", "scope": "component"}),
            json!({"target": "cabinet/cb0/pull", "scope": "component"}),
        ] {
            assert!(s.execute("paint.object", &p).is_err(), "{p}");
        }
        let e = s.execute("paint.object", &json!({"item": "sofa-chaise", "target": "cabinet/cb0/pull", "scope": "room"})).unwrap_err().to_string();
        assert!(e.contains("cabinet/cb0/pull"), "{e}");
        assert_eq!(s.doc().unwrap().arch, before);
        assert_eq!(undo_depth(&s), depth);
    }

    #[test]
    fn pick_reads_the_effective_material() {
        let dir = TempDir::new("paint-pick");
        let mut s = setup(&dir);
        let r = run(&mut s, "paint.pick", json!({"target": "wall/w0/left"}));
        assert_eq!(r, json!({"material": "finish:drywall", "tint": null}));
        paint(&mut s, "brick", "wall/w0/left", "component");
        run(&mut s, "paint.material", json!({"material": "#c04020", "target": "wall/w0/left", "scope": "component", "mode": "blend"}));
        let r = run(&mut s, "paint.pick", json!({"target": "wall/w0/left"}));
        assert_eq!(r, json!({"material": "finish:brick", "tint": "#c04020"}));
        let r = run(&mut s, "paint.pick", json!({"target": "cabinet/cb0/pull"}));
        assert_eq!(r, json!({"material": "item:own:pull-bar-128", "tint": null}));
        // The eyedropper changes nothing and records no undo step.
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        run(&mut s, "paint.pick", json!({"target": "room/r0/ceiling"}));
        assert_eq!((s.doc().unwrap().arch.clone(), undo_depth(&s)), (before, depth));
    }

    #[test]
    fn the_painters_take_the_eyedropper_pick() {
        let dir = TempDir::new("paint-interactive");
        let mut s = setup(&dir);
        paint(&mut s, "brick", "wall/w0/right", "component");
        let depth = undo_depth(&s);
        s.start("paint.pick").unwrap();
        s.input(Input::Text("wall/w0/right".into())).unwrap();
        assert!(s.running.is_none());
        // The Material Painter starts with the pick and paints surfaces until Enter: one undo step.
        s.start("paint.material").unwrap();
        assert!(s.current_prompt().unwrap().message.contains("finish:brick"));
        s.input(Input::Text("wall/w1/right".into())).unwrap();
        s.input(Input::Keyword("Room".into())).unwrap();
        s.input(Input::Text("cabinet/cb0/carcass".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
        assert_eq!(material(&s, "wall/w1/right"), Some(MaterialRef::Finish(Finish::Brick)));
        assert_eq!(material(&s, "cabinet/cb1/carcass"), Some(MaterialRef::Finish(Finish::Brick)));
        assert_eq!(undo_depth(&s), depth + 1);
        // The pick was used: the next painter asks for its material; a refused surface re-prompts.
        s.start("paint.material").unwrap();
        assert!(s.current_prompt().unwrap().message.starts_with("Pick a material"));
        s.input(Input::Text("#c04020".into())).unwrap();
        s.input(Input::Text("wall/w9/left".into())).unwrap();
        assert!(s.running.is_some());
        s.input(Input::Text("wall/w0/left".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(material(&s, "wall/w0/left"), Some(MaterialRef::Colour([0xc0, 0x40, 0x20])));
        // The Object Painter takes the item the eyedropper found on a pull.
        run(&mut s, "paint.object", json!({"item": "own:pull-knob-32", "target": "cabinet/cb2/pull", "scope": "component"}));
        s.start("paint.pick").unwrap();
        s.input(Input::Text("cabinet/cb2/pull".into())).unwrap();
        s.start("paint.object").unwrap();
        s.input(Input::Keyword("Room".into())).unwrap();
        s.input(Input::Text("cabinet/cb0/pull".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let pulls: Vec<_> = s.doc().unwrap().arch.cabinets.iter().map(|c| c.pull.clone().unwrap_or_default()).collect();
        assert_eq!(pulls, ["own:pull-knob-32"; 3]);
        // A pick the painter cannot use (a default material) is not offered.
        s.start("paint.pick").unwrap();
        s.input(Input::Text("cabinet/cb2/carcass".into())).unwrap();
        s.start("paint.material").unwrap();
        assert!(s.current_prompt().unwrap().message.starts_with("Pick a material"));
        s.input(Input::Cancel).unwrap();
    }

    /// A painter edit overrides the template finish for a room floor.
    #[test]
    fn paint_overrides_template_finish() {
        let dir = TempDir::new("paint-override-template");
        let mut s = setup(&dir);
        // Room 0 is type Other, so template floor is wood.
        // Pick the unpainted floor: should read the template finish.
        let r = run(&mut s, "paint.pick", json!({"target": "room/r0/floor"}));
        assert_eq!(r["material"], "finish:wood");
        // Paint it with tile.
        paint(&mut s, "tile", "room/r0/floor", "component");
        assert_eq!(material(&s, "room/r0/floor"), Some(MaterialRef::Finish(Finish::Tile)));
        // Pick should now read the paint, not the template.
        let r = run(&mut s, "paint.pick", json!({"target": "room/r0/floor"}));
        assert_eq!(r["material"], "finish:tile");
    }

    /// A floor_finish (phase-13) overrides the template floor finish.
    #[test]
    fn floor_finish_overrides_template_floor() {
        let dir = TempDir::new("floor-finish-override");
        let mut s = setup(&dir);
        // Room 0 is type Other, template floor is wood.
        // Set a floor_finish explicitly.
        s.doc_mut().unwrap().arch.rooms[0].floor_finish = Some(Finish::Tile);
        // Pick should read the floor_finish, not the template.
        let r = run(&mut s, "paint.pick", json!({"target": "room/r0/floor"}));
        assert_eq!(r["material"], "finish:tile");
    }

    /// Painting a room floor and undoing restores the template finish.
    #[test]
    fn paint_room_floor_undo_restores_template() {
        let dir = TempDir::new("paint-floor-undo");
        let mut s = setup(&dir);
        // Template floor for type Other is wood.
        let r = run(&mut s, "paint.pick", json!({"target": "room/r0/floor"}));
        assert_eq!(r["material"], "finish:wood");
        // Paint with carpet.
        paint(&mut s, "carpet", "room/r0/floor", "component");
        let r = run(&mut s, "paint.pick", json!({"target": "room/r0/floor"}));
        assert_eq!(r["material"], "finish:carpet");
        // Undo.
        run(&mut s, "undo", json!({}));
        // Back to template.
        let r = run(&mut s, "paint.pick", json!({"target": "room/r0/floor"}));
        assert_eq!(r["material"], "finish:wood");
    }

    /// Picking a cabinet front reads its door style and the Object Painter can use it.
    #[test]
    fn pick_reads_a_cabinet_front_style() {
        let dir = TempDir::new("paint-pick-front");
        let mut s = setup(&dir);
        // Set a specific door style on cb0.
        s.doc_mut().unwrap().arch.cabinets[0].door_style = FrontStyle::Shaker;
        // Pick the front.
        s.start("paint.pick").unwrap();
        s.input(Input::Text("cabinet/cb0/front".into())).unwrap();
        assert!(s.running.is_none());
        // The Object Painter should start with the front style.
        s.start("paint.object").unwrap();
        let prompt = s.current_prompt().unwrap().message;
        assert!(prompt.contains("frontstyle:door-shaker"), "{prompt}");
        // Paint cb2's front with the picked style.
        s.input(Input::Text("cabinet/cb2/front".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
        assert_eq!(s.doc().unwrap().arch.cabinets[2].door_style, FrontStyle::Shaker);
    }

    /// The Object Painter with room scope replaces like fronts in the room only.
    #[test]
    fn paint_object_replaces_like_fronts_in_the_room() {
        let dir = TempDir::new("paint-object-fronts");
        let mut s = setup(&dir);
        // cb0 and cb1 are in room 0, cb2 is in room 1.
        // Set cb0 and cb1 to slab, cb2 to shaker.
        s.doc_mut().unwrap().arch.cabinets[0].door_style = FrontStyle::Slab;
        s.doc_mut().unwrap().arch.cabinets[1].door_style = FrontStyle::Slab;
        s.doc_mut().unwrap().arch.cabinets[2].door_style = FrontStyle::Shaker;
        // Paint cb0's front with shaker, room scope.
        let r = run(&mut s, "paint.object", json!({"item": "frontstyle:door-shaker", "target": "cabinet/cb0/front", "scope": "room"}));
        assert_eq!(r["replaced"], json!(["cabinet/cb0/front", "cabinet/cb1/front"]));
        // cb0 and cb1 should now be shaker; cb2 was already shaker and is in a different room.
        assert_eq!(s.doc().unwrap().arch.cabinets[0].door_style, FrontStyle::Shaker);
        assert_eq!(s.doc().unwrap().arch.cabinets[1].door_style, FrontStyle::Shaker);
        assert_eq!(s.doc().unwrap().arch.cabinets[2].door_style, FrontStyle::Shaker);
    }

    /// Blend mode with a finish item keeps the existing material and tints with the finish's mean.
    #[test]
    fn paint_blend_with_finish_item() {
        let dir = TempDir::new("paint-blend-finish-item");
        let mut s = setup(&dir);
        // Paint a wall with brick, then blend with a finish item.
        paint(&mut s, "brick", "wall/w0/right", "component");
        run(&mut s, "paint.material", json!({"material": "finish:wood", "target": "wall/w0/right", "scope": "component", "mode": "blend"}));
        let p = s.doc().unwrap().arch.paints.get("wall/w0/right").cloned().unwrap();
        // The material should still be brick, and the tint should be wood's mean color.
        assert_eq!(p.material, Some(MaterialRef::Finish(Finish::Brick)));
        assert_eq!(p.tint, Some(finish_mean(Finish::Wood)));
    }

    #[test]
    fn paint_object_with_a_hardware_knob_swaps_the_pull() {
        let dir = TempDir::new("paint-hardware-knob");
        let mut s = setup(&dir);
        let r = run(&mut s, "paint.object", json!({"item": "hardware:knob-round", "target": "cabinet/cb0/pull", "scope": "object"}));
        assert_eq!(r["replaced"], json!(["cabinet/cb0/pull"]));
        assert_eq!(s.doc().unwrap().arch.cabinets[0].pull.as_deref(), Some("hardware:knob-round"));
    }

    #[test]
    fn paint_object_with_a_hinge_item_is_refused() {
        let dir = TempDir::new("paint-hardware-hinge");
        let mut s = setup(&dir);
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        let r = s.execute("paint.object", &json!({"item": "hardware:hinge-butt", "target": "cabinet/cb0/pull", "scope": "object"}));
        assert!(r.is_err());
        assert!(r.unwrap_err().to_string().contains("hardware:hinge-butt"));
        assert_eq!(s.doc().unwrap().arch, before);
        assert_eq!(undo_depth(&s), depth);
    }

    #[test]
    fn paint_object_with_a_hardware_knob_room_scope_replaces_like_pulls() {
        let dir = TempDir::new("paint-hardware-room-scope");
        let mut s = setup(&dir);
        let depth = undo_depth(&s);
        // cb0 and cb1 are in room 0, cb2 is in room 1.
        let r = run(&mut s, "paint.object", json!({"item": "hardware:knob-round", "target": "cabinet/cb0/pull", "scope": "room"}));
        assert_eq!(r["replaced"], json!(["cabinet/cb0/pull", "cabinet/cb1/pull"]));
        let pulls: Vec<_> = s.doc().unwrap().arch.cabinets.iter().map(|c| c.pull.clone().unwrap_or_default()).collect();
        assert_eq!(pulls, ["hardware:knob-round", "hardware:knob-round", "own:pull-bar-128"]);
        assert_eq!(undo_depth(&s), depth + 1);
    }

    #[test]
    fn paint_object_with_a_hardware_knob_plan_scope_replaces_all_pulls() {
        let dir = TempDir::new("paint-hardware-plan-scope");
        let mut s = setup(&dir);
        let depth = undo_depth(&s);
        let r = run(&mut s, "paint.object", json!({"item": "hardware:knob-round", "target": "cabinet/cb0/pull", "scope": "plan"}));
        assert_eq!(r["replaced"], json!(["cabinet/cb0/pull", "cabinet/cb1/pull", "cabinet/cb2/pull"]));
        let pulls: Vec<_> = s.doc().unwrap().arch.cabinets.iter().map(|c| c.pull.clone().unwrap_or_default()).collect();
        assert_eq!(pulls, ["hardware:knob-round", "hardware:knob-round", "hardware:knob-round"]);
        assert_eq!(undo_depth(&s), depth + 1);
    }

    #[test]
    fn paint_object_with_a_hardware_knob_undo_restores_old_pull() {
        let dir = TempDir::new("paint-hardware-undo");
        let mut s = setup(&dir);
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        run(&mut s, "paint.object", json!({"item": "hardware:knob-round", "target": "cabinet/cb0/pull", "scope": "object"}));
        assert_eq!(s.doc().unwrap().arch.cabinets[0].pull.as_deref(), Some("hardware:knob-round"));
        assert_eq!(undo_depth(&s), depth + 1);
        run(&mut s, "undo", json!({}));
        assert_eq!(s.doc().unwrap().arch, before);
        assert_eq!(s.doc().unwrap().arch.cabinets[0].pull.as_deref(), Some("own:pull-bar-128"));
        assert_eq!(undo_depth(&s), depth);
    }

    #[test]
    fn paint_object_with_a_hardware_knob_on_front_is_refused() {
        let dir = TempDir::new("paint-hardware-wrong-surface");
        let mut s = setup(&dir);
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        let r = s.execute("paint.object", &json!({"item": "hardware:knob-round", "target": "cabinet/cb0/front", "scope": "object"}));
        assert!(r.is_err());
        assert!(r.unwrap_err().to_string().contains("cabinet/cb0/front"));
        assert_eq!(s.doc().unwrap().arch, before);
        assert_eq!(undo_depth(&s), depth);
    }

    #[test]
    fn paint_object_with_a_hardware_knob_on_missing_cabinet_is_refused() {
        let dir = TempDir::new("paint-hardware-missing-cabinet");
        let mut s = setup(&dir);
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        let r = s.execute("paint.object", &json!({"item": "hardware:knob-round", "target": "cabinet/cb9/pull", "scope": "object"}));
        assert!(r.is_err());
        assert!(r.unwrap_err().to_string().contains("cabinet/cb9/pull"));
        assert_eq!(s.doc().unwrap().arch, before);
        assert_eq!(undo_depth(&s), depth);
    }

    #[test]
    fn the_architecture_tool_set_has_a_material_painter() {
        // This test is primarily for the UI crate, but we can check the command exists here.
        assert!(crate::cmd::find_command("paint.material").is_some());
    }

    #[test]
    fn material_painter_tool_paints_the_clicked_wall_face() {
        let dir = TempDir::new("paint-tool-click");
        let mut s = setup(&dir);

        // Start the tool
        s.start("paint.material").unwrap();

        // Provide material
        s.input(Input::Text("brick".into())).unwrap();

        // Click near wall w0 (which is at y=0, x=0..4). Click at (2.0, 0.1) which is near the left face (inside room) or right face?
        // The wall is from (0,0) to (4,0). Thickness 0.2.
        // Left face is y=0.1 (inside room 0 which is y 0..4). Right face is y=-0.1.
        // Point (2.0, 0.1) is on the left face.
        s.input(Input::Point(Vec2::new(2.0, 0.1))).unwrap();

        // Finish
        s.input(Input::Enter).unwrap();

        // Check result
        let m = &s.doc().unwrap().arch;
        assert_eq!(m.paints.get("wall/w0/left").and_then(|p| p.material.clone()), Some(MaterialRef::Finish(Finish::Brick)));
    }

    #[test]
    fn material_painter_tool_keyword_picks_the_material() {
        let dir = TempDir::new("paint-tool-keyword");
        let mut s = setup(&dir);

        s.start("paint.material").unwrap();

        // Use keyword "brick"
        s.input(Input::Keyword("brick".into())).unwrap();

        // Click wall
        s.input(Input::Point(Vec2::new(2.0, 0.1))).unwrap();

        s.input(Input::Enter).unwrap();

        let m = &s.doc().unwrap().arch;
        assert_eq!(m.paints.get("wall/w0/left").and_then(|p| p.material.clone()), Some(MaterialRef::Finish(Finish::Brick)));
    }

    #[test]
    fn material_painter_tool_keeps_painting_until_enter() {
        let dir = TempDir::new("paint-tool-multi");
        let mut s = setup(&dir);

        s.start("paint.material").unwrap();

        // Material
        s.input(Input::Text("brick".into())).unwrap();

        // Click wall w0 left face
        s.input(Input::Point(Vec2::new(2.0, 0.1))).unwrap();

        // Click wall w1 left face (w1 is at x=10..14, y=0). Point (12.0, 0.1)
        s.input(Input::Point(Vec2::new(12.0, 0.1))).unwrap();

        // Finish
        s.input(Input::Enter).unwrap();

        let m = &s.doc().unwrap().arch;
        assert_eq!(m.paints.get("wall/w0/left").and_then(|p| p.material.clone()), Some(MaterialRef::Finish(Finish::Brick)));
        assert_eq!(m.paints.get("wall/w1/left").and_then(|p| p.material.clone()), Some(MaterialRef::Finish(Finish::Brick)));
    }

    /// The 8 m square house (walls w0..w3 counter-clockwise from (8,5), one room r0) with the
    /// Material Painter running and `finish` chosen.
    fn house(dir: &std::path::Path, finish: &str) -> Session {
        let mut s = session(dir);
        run(&mut s, "wall", json!({"points": [[8, 5], [16, 5], [16, 13], [8, 13]], "closed": true, "thickness": 0.2, "exterior": true}));
        run(&mut s, "roomdetect", json!({}));
        s.start("paint.material").unwrap();
        s.input(Input::Keyword(finish.into())).unwrap();
        s
    }

    fn click(s: &mut Session, x: f64, y: f64) {
        s.input(Input::Point(Vec2::new(x, y))).unwrap();
    }

    /// The surfaces whose material is `material`, as `arch.inspect` lists them.
    fn painted(s: &mut Session, material: &str) -> Vec<String> {
        let v = run(s, "arch.inspect", json!({"surfaces": true}));
        v["surfaces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["material"] == material)
            .filter_map(|r| r["surface"].as_str().map(str::to_string))
            .collect()
    }

    #[test]
    fn a_click_just_outside_a_wall_paints_its_outer_face_only() {
        let dir = TempDir::new("paint-outer-face");
        let mut s = house(&dir, "wood");
        click(&mut s, 12.0, 4.8);
        let walls: Vec<_> = painted(&mut s, "finish:wood").into_iter().filter(|k| k.starts_with("wall/")).collect();
        assert_eq!(walls, ["wall/w0/right"]);
        assert!(s.running.is_some());
    }

    #[test]
    fn a_click_on_the_inner_half_of_a_wall_paints_its_inner_face() {
        let dir = TempDir::new("paint-inner-face");
        let mut s = house(&dir, "brick");
        click(&mut s, 12.0, 5.05);
        assert_eq!(painted(&mut s, "finish:brick"), ["wall/w0/left"]);
    }

    #[test]
    fn a_click_inside_a_room_away_from_walls_paints_its_floor() {
        let dir = TempDir::new("paint-room-floor");
        let mut s = house(&dir, "tile");
        click(&mut s, 12.0, 5.5);
        assert_eq!(painted(&mut s, "finish:tile"), ["room/r0/floor"]);
    }

    #[test]
    fn a_click_on_nothing_paints_nothing_and_keeps_the_tool() {
        let dir = TempDir::new("paint-nothing");
        let mut s = house(&dir, "siding");
        let before = s.doc().unwrap().arch.clone();
        let mark = s.log_mark();
        click(&mut s, 30.0, 30.0);
        assert!(s.log_since(mark).iter().any(|l| l == "Nothing to paint there."));
        // Siding does not fit a floor, and a bad key is no surface: both are said, neither paints.
        let mark = s.log_mark();
        click(&mut s, 12.0, 9.0);
        s.input(Input::Text("nonsense".into())).unwrap();
        let said = s.log_since(mark);
        assert!(said.iter().any(|l| l.contains("does not fit")), "{said:?}");
        assert!(said.iter().any(|l| l.contains("not a surface key")), "{said:?}");
        assert!(s.running.is_some());
        assert_eq!(s.doc().unwrap().arch, before);
        // A surface key typed in (a 3D pick) still paints; Escape ends the tool.
        s.input(Input::Text("wall/w1/right".into())).unwrap();
        assert_eq!(material(&s, "wall/w1/right"), Some(MaterialRef::Finish(Finish::Siding)));
        s.input(Input::Cancel).unwrap();
        assert!(s.running.is_none());
    }

    #[test]
    fn the_material_keyword_asks_for_a_material_again() {
        let dir = TempDir::new("paint-change-material");
        let mut s = house(&dir, "wood");
        s.input(Input::Keyword("Material".into())).unwrap();
        assert!(s.current_prompt().unwrap().message.starts_with("Pick a material"));
        s.input(Input::Keyword("brick".into())).unwrap();
        click(&mut s, 12.0, 4.8);
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
        assert_eq!(material(&s, "wall/w0/right"), Some(MaterialRef::Finish(Finish::Brick)));
    }

    #[test]
    fn plan_target_survives_hostile_points_and_empty_models() {
        let points = [(f64::NAN, 0.0), (0.0, f64::INFINITY), (f64::NEG_INFINITY, f64::NAN), (f64::MAX, -f64::MAX), (0.0, 0.0)];
        let empty = ArchModel::default();
        let mut hostile = ArchModel::default();
        hostile.push_wall(Wall::new(Vec2::new(f64::NAN, 0.0), Vec2::new(1.0, 0.0), 0.2));
        hostile.push_wall(Wall::new(Vec2::new(-f64::MAX, 1.0), Vec2::new(f64::MAX, 1.0), 0.2));
        hostile.push_wall(Wall::new(Vec2::new(5.0, 5.0), Vec2::new(5.0, 5.0), 0.2));
        hostile.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), f64::NAN));
        // A room divider is no wall to paint.
        hostile.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 0.0));
        for (x, y) in points {
            assert_eq!(plan_target(&empty, Vec2::new(x, y)), None);
            assert_eq!(plan_target(&hostile, Vec2::new(x, y)), None, "{x} {y}");
        }
        hostile.plan_level = Some(u32::MAX);
        assert_eq!(plan_target(&hostile, Vec2::ZERO), None);
    }

    #[test]
    fn painting_with_a_library_material_stores_its_spec() {
        let dir = TempDir::new("paint-spec");
        let mut s = setup(&dir);
        let id = "material:glass-clear";
        let want = s.library.material_spec(id).unwrap();
        let r = paint(&mut s, id, "wall/w0/right", "component");
        assert_eq!(r["material"], format!("item:{id}"));
        let m = &s.doc().unwrap().arch;
        assert_eq!(m.materials.get(id), Some(&want));
        assert_eq!(material(&s, "wall/w0/right"), Some(MaterialRef::Item(id.into())));
        // Blending stores no spec.
        run(&mut s, "paint.material", json!({"material": "material:metal-brass", "target": "wall/w1/right", "scope": "component", "mode": "blend"}));
        assert!(!s.doc().unwrap().arch.materials.contains_key("material:metal-brass"));
    }

    /// Every command that takes a material key puts the material into the drawing, in its own undo step.
    #[test]
    fn a_material_given_to_a_part_comes_into_the_drawing() {
        let dir = TempDir::new("paint-parts");
        let mut s = setup(&dir);
        s.execute("window", &json!({ "wall": "w0", "offset": 2.0, "width": 0.9, "height": 1.0, "sill": 1.0 })).unwrap();
        let id = "material:stone-granite";
        let post = json!({ "at": [1, 1], "style": "craftsman" });
        let beam = json!({ "from": [0, 9], "to": [4, 9], "arch": "segment", "archRise": 0.3, "keystoneWidth": 0.15 });
        let braced = json!({ "from": [0, 9], "to": [4, 9], "brace": "curved" });
        let cases = [
            ("wall.trim", "material", json!({ "style": "craftsman" })),
            ("wall.trim", "baseMaterial", json!({ "style": "craftsman" })),
            ("wall.trim", "capMaterial", json!({ "style": "craftsman" })),
            ("wall.trim", "beltMaterial", json!({ "style": "slabEdge" })),
            ("opening.trim", "material", json!({ "style": "craftsman" })),
            ("wall.cast", "material", json!({ "style": "smooth" })),
            ("opening.frame", "material", json!({ "style": "metal" })),
            ("canopy", "material", json!({ "wall": "w0", "projection": 0.5 })),
            ("framing", "material", json!({ "show": "house" })),
            ("post", "material", post.clone()),
            ("post", "trimMaterial", post.clone()),
            ("post", "pierMaterial", post.clone()),
            ("post", "capMaterial", post),
            ("beam", "material", beam.clone()),
            ("beam", "archMaterial", beam.clone()),
            ("beam", "keystoneMaterial", beam),
            ("beam", "braceMaterial", braced),
        ];
        let undoes = |s: &mut Session, bare: &ArchModel, what: &str| {
            s.execute("undo", &json!({})).unwrap();
            assert_eq!(&s.doc().unwrap().arch, bare, "{what}: one step");
        };
        for (cmd, key, params) in cases {
            let what = format!("{cmd} {key}");
            let bare = s.doc().unwrap().arch.clone();
            let with = |word: &str| {
                let mut p = params.clone();
                p[key] = json!(word);
                p
            };
            assert!(s.execute(cmd, &with("user:nothing-like-it")).is_err(), "{what}");
            assert_eq!(s.doc().unwrap().arch, bare, "{what}: refused without a change");
            // The key, and the word of its class.
            for word in [id, "stone"] {
                s.execute(cmd, &with(word)).unwrap_or_else(|e| panic!("{what}: {e}"));
                let m = &s.doc().unwrap().arch;
                assert_eq!(m.materials.get(id), s.library.material_spec(id).as_ref(), "{what}");
                assert!(m.images.contains_key(id) || m.image_files.contains_key(id), "{what}: its picture");
                assert!(serde_json::to_string(m).unwrap().contains(&format!(":\"item:{id}\"")), "{what}");
                undoes(&mut s, &bare, &what);
            }
        }
    }

    #[test]
    fn class_words_paint_with_the_first_material_of_the_class() {
        let dir = TempDir::new("paint-class");
        let mut s = setup(&dir);
        for (word, id) in [("glass", "material:glass-clear"), ("stone", "material:stone-granite"), ("metal", "material:metal-stainless")] {
            let r = paint(&mut s, word, "wall/w0/right", "component");
            assert_eq!(r["material"], format!("item:{id}"), "{word}");
            assert_eq!(material(&s, "wall/w0/right"), Some(MaterialRef::Item(id.into())));
            assert!(s.doc().unwrap().arch.materials.contains_key(id), "{word}");
        }
        assert!(s.execute("paint.material", &json!({"material": "unobtainium", "target": "wall/w0/right", "scope": "component"})).is_err());
    }

    #[test]
    fn every_painter_keyword_resolves() {
        let dir = TempDir::new("paint-keywords");
        let mut s = setup(&dir);
        let targets = ["wall/w0/right", "room/r0/floor", "room/r0/ceiling", "cabinet/cb0/carcass"];
        let prompt = PaintMaterialTool::default().prompt(&s);
        for word in prompt.keywords.iter().map(|k| k.to_string()) {
            let ok = targets.iter().any(|t| s.execute("paint.material", &json!({"material": word, "target": t, "scope": "component"})).is_ok());
            assert!(ok, "{word} resolves nowhere");
        }
        assert!(!prompt.keywords.is_empty());
    }

    #[test]
    fn undo_removes_the_paint_and_the_spec() {
        let dir = TempDir::new("paint-spec-undo");
        let mut s = setup(&dir);
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        paint(&mut s, "material:metal-brass", "wall/w0/right", "component");
        assert_eq!(undo_depth(&s), depth + 1);
        assert!(!s.doc().unwrap().arch.materials.is_empty());
        run(&mut s, "undo", json!({}));
        assert_eq!(s.doc().unwrap().arch, before);
        assert!(s.doc().unwrap().arch.materials.is_empty());
    }

    #[test]
    fn inspect_materials_lists_specs_in_id_order() {
        let dir = TempDir::new("paint-inspect-materials");
        let mut s = setup(&dir);
        assert!(run(&mut s, "arch.inspect", json!({})).get("materials").is_none());
        paint(&mut s, "material:metal-brass", "wall/w0/right", "component");
        paint(&mut s, "material:glass-clear", "wall/w1/right", "component");
        assert!(run(&mut s, "arch.inspect", json!({"materials": false})).get("materials").is_none());
        let r = run(&mut s, "arch.inspect", json!({"materials": true}));
        let rows = r["materials"].as_array().unwrap();
        let ids: Vec<&str> = rows.iter().map(|m| m["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["material:glass-clear", "material:metal-brass"]);
        assert_eq!(rows[0]["class"], "glass");
        assert!(rows[1]["color"].as_str().is_some_and(|c| c.starts_with('#') && c.len() == 7));
        assert!(rows[0]["texture"].is_null() && rows[0]["pattern"].is_null());
    }

    /// A spec no surface uses any more stays in the drawing (the spec allows it), and the undo
    /// steps take the paint and the spec back together: one undo returns to the item's paint with
    /// its spec still in the drawing, and the next takes both away.
    #[test]
    fn a_spec_no_surface_uses_any_more_stays_in_the_drawing() {
        let dir = TempDir::new("paint-spec-left-behind");
        let mut s = setup(&dir);
        paint(&mut s, "material:glass-clear", "wall/w0/right", "component");
        assert_eq!(material(&s, "wall/w0/right"), Some(MaterialRef::Item("material:glass-clear".into())));
        // The same surface painted with a finish keeps the item's spec behind it.
        paint(&mut s, "brick", "wall/w0/right", "component");
        assert_eq!(material(&s, "wall/w0/right"), Some(MaterialRef::Finish(Finish::Brick)));
        assert_eq!(material_ids(&mut s), ["material:glass-clear"]);
        // `arch.inspect` is read-only: it records no undo step of its own.
        let depth = undo_depth(&s);
        run(&mut s, "arch.inspect", json!({"materials": true}));
        assert_eq!(undo_depth(&s), depth);
        // Each paint is its own undo step: the first returns to the item's paint, spec and all.
        run(&mut s, "undo", json!({}));
        assert_eq!(material(&s, "wall/w0/right"), Some(MaterialRef::Item("material:glass-clear".into())));
        assert_eq!(material_ids(&mut s), ["material:glass-clear"]);
        // The next takes the paint and the spec back together.
        run(&mut s, "undo", json!({}));
        assert!(material(&s, "wall/w0/right").is_none());
        assert_eq!(material_ids(&mut s), Vec::<String>::new());
    }

    /// A stored spec carrying hostile numbers is reported as `null` wherever serde_json cannot hold
    /// the value; every key is still present, the colour is still a hex string, and reading bumps no
    /// revision.
    #[test]
    fn inspect_materials_reports_hostile_spec_numbers_as_null() {
        let dir = TempDir::new("paint-materials-hostile");
        let mut s = setup(&dir);
        paint(&mut s, "material:glass-clear", "wall/w0/right", "component");
        {
            let d = s.doc_mut().unwrap();
            let spec = d.arch.materials.get_mut("material:glass-clear").unwrap();
            spec.roughness = f64::NAN;
            spec.metalness = f64::INFINITY;
            spec.transparency = f64::NEG_INFINITY;
            spec.colour = [255, 255, 255];
        }
        let before = s.doc().unwrap().arch_revision;
        let r = run(&mut s, "arch.inspect", json!({"materials": true}));
        let rows = r["materials"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "{r}");
        let row = &rows[0];
        assert!(row["roughness"].is_null(), "NaN roughness must report null: {row}");
        assert!(row["metalness"].is_null(), "infinite metalness must report null: {row}");
        assert!(row["transparency"].is_null(), "negative infinite transparency must report null: {row}");
        assert_eq!(row["color"], "#ffffff");
        assert_eq!(row["id"], "material:glass-clear");
        assert_eq!(s.doc().unwrap().arch_revision, before, "arch.inspect must not bump the revision");
    }

    /// Every class word stores the first material of its class, once each; painting the same class
    /// word on another surface adds no spec of its own.
    #[test]
    fn class_words_store_one_spec_each_and_repeat_painting_adds_none() {
        let dir = TempDir::new("paint-class-words");
        let mut s = setup(&dir);
        for (word, target) in [("glass", "wall/w0/right"), ("stone", "wall/w1/right"), ("metal", "wall/w0/left")] {
            let r = paint(&mut s, word, target, "component");
            assert!(r["material"].as_str().is_some_and(|k| k.starts_with("item:")), "{word} painted {r}");
        }
        let ids = material_ids(&mut s);
        assert_eq!(ids.len(), 3, "{ids:?}");
        paint(&mut s, "glass", "wall/w1/left", "component");
        assert_eq!(material_ids(&mut s), ids, "a repeated class word stores no new spec");
    }

    /// An item named by its id and the same item named by its `item:` key form are one material:
    /// one spec, one image, and both surfaces carry it.
    #[test]
    fn an_item_and_its_item_key_form_store_one_spec() {
        let dir = TempDir::new("paint-material-two-forms");
        let mut s = setup(&dir);
        paint(&mut s, "material:wood-oak", "wall/w0/right", "component");
        paint(&mut s, "item:material:wood-oak", "wall/w1/right", "component");
        assert_eq!(material(&s, "wall/w0/right"), Some(MaterialRef::Item("material:wood-oak".into())));
        assert_eq!(material(&s, "wall/w1/right"), Some(MaterialRef::Item("material:wood-oak".into())));
        assert_eq!(material_ids(&mut s), ["material:wood-oak"]);
        assert_eq!(s.doc().unwrap().arch.images.len(), 1);
    }

    /// The rows are in id order whatever order they were painted in, and a `materials` value that is
    /// not a boolean asks for nothing.
    #[test]
    fn inspect_materials_lists_ids_in_order_and_ignores_a_non_boolean_flag() {
        let dir = TempDir::new("paint-materials-order");
        let mut s = setup(&dir);
        for id in ["material:wood-oak", "material:metal-brass", "material:glass-clear", "material:stone-granite"] {
            paint(&mut s, id, "wall/w0/right", "component");
        }
        let ids = material_ids(&mut s);
        assert_eq!(ids.len(), 4, "{ids:?}");
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(ids, sorted, "the rows are in id order");
        for p in [json!({"materials": "yes"}), json!({"materials": 1}), json!({"materials": null}), json!({})] {
            assert!(run(&mut s, "arch.inspect", p.clone()).get("materials").is_none(), "{p}");
        }
    }

    /// A hostile material string is refused, its id is clipped in the message, and nothing changes.
    #[test]
    fn an_unknown_material_is_refused_with_a_clipped_message() {
        let dir = TempDir::new("paint-material-clip");
        let mut s = setup(&dir);
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        let e = s
            .execute("paint.material", &json!({"material": "x".repeat(5000), "target": "wall/w0/right", "scope": "component"}))
            .unwrap_err()
            .to_string();
        assert!(!e.contains(&"x".repeat(129)), "the quoted id is clipped to 128 characters: {e}");
        assert!(e.len() < 400, "the message stays short: {e}");
        assert_eq!(s.doc().unwrap().arch, before);
        assert_eq!(undo_depth(&s), depth);
    }

    /// Two rooms side by side, each with a wall and a device inside it.
    fn electrical_setup(dir: &std::path::Path) -> Session {
        let mut s = session(dir);
        let d = s.doc_mut().unwrap();
        for x in [0.0, 10.0] {
            let wall = d.arch.push_wall(Wall::new(Vec2::new(x, 0.0), Vec2::new(x + 4.0, 0.0), 0.2));
            d.arch.push_room(Room { polygon: rect(x, 0.0, x + 4.0, 4.0), ..Default::default() });
            d.arch.push_electrical(cadcraft_doc::arch::ElectricalDevice {
                wall,
                side: cadcraft_doc::arch::WallSide::Left,
                offset: 1.0,
                height: 0.3,
                level: 0,
                ..Default::default()
            });
        }
        d.touch_arch();
        s
    }

    #[test]
    fn painting_a_plate_changes_only_that_plate() {
        let dir = TempDir::new("p30-paint-one");
        let mut s = electrical_setup(&dir);
        paint(&mut s, "brick", "electrical/el0", "component");
        let m = &s.doc().unwrap().arch;
        assert_eq!(m.paints.get("electrical/el0"), Some(&Paint { material: Some(MaterialRef::Finish(Finish::Brick)), ..Default::default() }));
        assert_eq!(m.paints.len(), 1);
        assert!(m.paints.keys().all(|k| k == "electrical/el0"));
    }

    #[test]
    fn room_scope_paints_like_devices_in_the_room() {
        let dir = TempDir::new("p30-paint-room-scope");
        let mut s = electrical_setup(&dir);
        let r = paint(&mut s, "brick", "electrical/el0", "room");
        assert_eq!(r["painted"], json!(["electrical/el0"]));
        let m = &s.doc().unwrap().arch;
        assert!(m.paints.contains_key("electrical/el0"));
        assert!(!m.paints.contains_key("electrical/el1"));
    }

    #[test]
    fn painting_a_missing_device_is_refused() {
        let dir = TempDir::new("p30-paint-missing");
        let mut s = electrical_setup(&dir);
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        let r = s.execute("paint.material", &json!({"material": "brick", "target": "electrical/el9", "scope": "component"}));
        assert!(r.is_err(), "painting a missing device should be refused");
        assert!(r.unwrap_err().to_string().contains("electrical/el9"));
        assert_eq!(s.doc().unwrap().arch, before);
        assert_eq!(undo_depth(&s), depth);
    }

    /// Plan scope takes every plate that shows the clicked one's material, whatever the room.
    #[test]
    fn plan_scope_paints_every_like_device_plate() {
        let dir = TempDir::new("p30-paint-plate-plan");
        let mut s = electrical_setup(&dir);
        let depth = undo_depth(&s);
        let r = paint(&mut s, "#c04020", "electrical/el0", "plan");
        assert_eq!(r["painted"], json!(["electrical/el0", "electrical/el1"]));
        let m = &s.doc().unwrap().arch;
        for k in ["electrical/el0", "electrical/el1"] {
            assert_eq!(m.paints.get(k).and_then(|p| p.material.clone()), Some(MaterialRef::Colour([0xc0, 0x40, 0x20])), "{k}");
        }
        assert_eq!(undo_depth(&s), depth + 1);
    }

    /// The eyedropper answers a plate's material, and its tint once one is blended on.
    #[test]
    fn picking_a_plate_answers_its_material_and_tint() {
        let dir = TempDir::new("p30-paint-plate-pick");
        let mut s = electrical_setup(&dir);
        let r = run(&mut s, "paint.pick", json!({"target": "electrical/el0"}));
        assert_eq!(r["material"], "default:electrical");
        assert!(r["tint"].is_null(), "{r}");
        paint(&mut s, "brick", "electrical/el0", "component");
        run(&mut s, "paint.material", json!({"material": "#c04020", "target": "electrical/el0", "scope": "component", "mode": "blend"}));
        let r = run(&mut s, "paint.pick", json!({"target": "electrical/el0"}));
        assert_eq!(r["material"], "finish:brick");
        assert_eq!(r["tint"], "#c04020");
        // The pick changes nothing and records no undo step of its own.
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        run(&mut s, "paint.pick", json!({"target": "electrical/el1"}));
        assert_eq!((s.doc().unwrap().arch.clone(), undo_depth(&s)), (before, depth));
    }

    /// An item is no material: the Object Painter refuses it on a plate and changes nothing.
    #[test]
    fn the_object_painter_refuses_an_item_on_a_device_plate() {
        let dir = TempDir::new("p30-paint-plate-object");
        let mut s = electrical_setup(&dir);
        let before = s.doc().unwrap().arch.clone();
        let depth = undo_depth(&s);
        for p in [
            json!({"item": "own:pull-knob-32", "target": "electrical/el0", "scope": "object"}),
            json!({"item": "own:pull-knob-32", "target": "electrical/el0", "scope": "room"}),
            json!({"item": "frontstyle:door-shaker", "target": "electrical/el0", "scope": "component"}),
        ] {
            assert!(s.execute("paint.object", &p).is_err(), "{p}");
        }
        let e =
            s.execute("paint.object", &json!({"item": "own:pull-knob-32", "target": "electrical/el0", "scope": "object"})).unwrap_err().to_string();
        assert!(e.contains("electrical/el0"), "{e}");
        assert_eq!(s.doc().unwrap().arch, before);
        assert_eq!(undo_depth(&s), depth);
    }

    #[test]
    fn scene_cache_equals_full_after_painting_a_plate() {
        let dir = TempDir::new("p30-scene-cache");
        let mut s = electrical_setup(&dir);
        paint(&mut s, "brick", "electrical/el0", "component");
        let full = cadcraft_arch3d::Scene3d::build(&s.doc().unwrap().arch);
        assert!(full.meshes.iter().any(|m| m.material == "paint:electrical/el0"), "painted plate");
        assert!(full.meshes.iter().any(|m| m.material.starts_with("electrical:")), "unpainted plate keeps plate_material");
        assert!(full.materials.contains_key("paint:electrical/el0"));
    }

    /// Before any library material is painted the drawing holds no spec: `{materials: true}`
    /// answers an empty array, and without the flag the key is absent altogether.
    #[test]
    fn inspect_materials_is_empty_until_a_library_material_is_painted() {
        let dir = TempDir::new("p30-materials-empty");
        let mut s = setup(&dir);
        assert!(run(&mut s, "arch.inspect", json!({})).get("materials").is_none(), "no flag, no key");
        assert_eq!(run(&mut s, "arch.inspect", json!({"materials": true}))["materials"], json!([]), "flag, no specs");
        // A finish and a colour are not specs either, whatever they paint.
        paint(&mut s, "brick", "wall/w0/right", "component");
        paint(&mut s, "#c04020", "wall/w1/right", "component");
        assert_eq!(material(&s, "wall/w0/right"), Some(MaterialRef::Finish(Finish::Brick)));
        assert_eq!(material(&s, "wall/w1/right"), Some(MaterialRef::Colour([0xc0, 0x40, 0x20])));
        assert_eq!(material_ids(&mut s), Vec::<String>::new());
        assert_eq!(run(&mut s, "arch.inspect", json!({"materials": true}))["materials"], json!([]));
    }

    /// One library material painted on two device plates stores one spec for both, and the undo
    /// steps take the paint and the spec back together.
    #[test]
    fn painting_two_plates_with_a_library_material_stores_one_spec() {
        let dir = TempDir::new("p30-materials-two-plates");
        let mut s = electrical_setup(&dir);
        let r = paint(&mut s, "material:glass-clear", "electrical/el0", "component");
        assert_eq!(r["material"], "item:material:glass-clear");
        assert_eq!(r["painted"], json!(["electrical/el0"]));
        let depth = undo_depth(&s);
        paint(&mut s, "material:glass-clear", "electrical/el1", "component");
        assert_eq!(material_ids(&mut s), ["material:glass-clear"], "the second plate reuses the stored spec");
        assert_eq!(undo_depth(&s), depth + 1);
        run(&mut s, "undo", json!({}));
        run(&mut s, "undo", json!({}));
        assert_eq!(undo_depth(&s), depth - 1);
        assert!(material(&s, "electrical/el0").is_none(), "the paint is undone");
        assert!(material(&s, "electrical/el1").is_none(), "the paint is undone");
        assert!(s.doc().unwrap().arch.materials.is_empty(), "the spec is undone with the paint");
    }

    #[test]
    fn the_ground_and_its_paths_are_painted_picked_and_deleted() {
        let dir = TempDir::new("paint-ground");
        let mut s = setup(&dir);
        let none = s.execute("paint.material", &json!({"material": "brick", "target": "terrain/t0", "scope": "component"}));
        assert!(none.unwrap_err().to_string().contains("no such surface"), "without a terrain there is no surface");
        run(&mut s, "terrain", json!({ "boundary": [[-20, -20], [40, -20], [40, 40], [-20, 40]] }));
        run(&mut s, "terrain.modify", json!({ "hill": { "center": [30, 30], "height": 1, "radius": 5 } }));
        for x in [-10, -15] {
            run(&mut s, "terrain.modify", json!({ "path": { "kind": "driveway", "points": [[x, -10], [x, 10]], "width": 3 } }));
        }
        assert_eq!(run(&mut s, "paint.pick", json!({ "target": "terrain/tm1" }))["material"], "default:path-concrete");
        let hill = s.execute("paint.material", &json!({"material": "brick", "target": "terrain/tm0", "scope": "component"}));
        assert!(hill.unwrap_err().to_string().contains("no such surface"), "a hill is part of the ground");

        // Listed like plates and moldings: once painted.
        let listed = run(&mut s, "arch.inspect", json!({ "surfaces": true }));
        assert!(!listed["surfaces"].as_array().unwrap().iter().any(|x| x["surface"].as_str().unwrap().starts_with("terrain/")));

        let before = s.doc().unwrap().arch.clone();
        paint(&mut s, "#336633", "terrain/t0", "component");
        run(&mut s, "undo", json!({}));
        assert_eq!(s.doc().unwrap().arch, before, "undone");
        run(&mut s, "redo", json!({}));
        assert_eq!(run(&mut s, "paint.pick", json!({ "target": "terrain/t0" }))["material"], "colour:#336633");
        // Like paths are painted together, the ground is not.
        let r = paint(&mut s, "brick", "terrain/tm1", "plan");
        assert_eq!(r["painted"], json!(["terrain/tm1", "terrain/tm2"]), "{r}");
        let listed = run(&mut s, "arch.inspect", json!({ "surfaces": true }));
        let of = |key: &str| listed["surfaces"].as_array().unwrap().iter().find(|x| x["surface"] == key).map(|x| x["material"].clone());
        assert_eq!((of("terrain/t0"), of("terrain/tm2")), (Some(json!("colour:#336633")), Some(json!("finish:brick"))));
        assert_eq!(of("terrain/tm0"), None);

        // Saved and opened again.
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc().unwrap()).as_bytes()).unwrap();
        assert_eq!(back.arch.paints, s.doc().unwrap().arch.paints);

        run(&mut s, "terrain.modify.delete", json!({ "id": "tm1" }));
        let keys = |s: &Session| s.doc().unwrap().arch.paints.keys().cloned().collect::<Vec<_>>();
        assert_eq!(keys(&s), ["terrain/t0", "terrain/tm2"]);
        run(&mut s, "terrain.delete", json!({}));
        assert!(keys(&s).is_empty());
        run(&mut s, "undo", json!({}));
        assert_eq!(keys(&s), ["terrain/t0", "terrain/tm2"], "undo brings the paint back with the ground");
    }

    /// A house of two rooms, r1 a garage by its door.
    fn with_a_garage() -> Session {
        crate::library::testing::install_io();
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0, 0], [12, 0], [12, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        s.execute("wall", &json!({ "points": [[7, 0], [7, 6]], "exterior": false })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute("garagedoor", &json!({ "wall": "w0", "offset": 9.5, "width": 2.6, "height": 2.1 })).unwrap();
        s
    }

    fn floor_of(s: &Session, id: u32) -> String {
        effective_material(&s.doc().unwrap().arch, &Surface::RoomFloor(ArchId(id)))
    }

    #[test]
    fn a_garage_floor_is_concrete_and_takes_cement_and_gravel_but_no_wood() {
        let mut s = with_a_garage();
        let garage = (0..2).find(|k| cadcraft_arch::garage::is_garage(&s.doc().unwrap().arch, &s.doc().unwrap().arch.rooms[*k as usize])).unwrap();
        let (key, id) = (format!("room/r{garage}/floor"), format!("r{garage}"));
        for typed in [false, true] {
            if typed {
                s.execute("room.edit", &json!({ "id": id, "type": "garage" })).unwrap();
            }
            assert_eq!((floor_of(&s, garage), floor_of(&s, 1 - garage)), ("finish:concrete".into(), "finish:wood".into()));
            let before = s.doc().unwrap().arch.clone();
            for wood in ["wood", "material:wood-oak", "material:laminate-grey-light", "laminate"] {
                let e = s.execute("paint.material", &json!({ "material": wood, "target": key, "scope": "component" })).unwrap_err().to_string();
                assert!(e.contains(&id) && e.contains("cement, concrete or gravel, never wood"), "{wood}: {e}");
            }
            let e = s.execute("material", &json!({ "rooms": [id], "finish": "wood" })).unwrap_err().to_string();
            assert!(e.contains("never wood") && s.doc().unwrap().arch == before, "{e}");
            for (floor, want) in [
                ("material:cement-smooth", "item:material:cement-smooth"),
                ("cement", "item:material:cement-smooth"),
                ("material:gravel-grey", "item:material:gravel-grey"),
                ("gravel", "item:material:gravel-grey"),
                ("material:concrete-polished", "item:material:concrete-polished"),
                ("concrete", "finish:concrete"),
            ] {
                s.execute("paint.material", &json!({ "material": floor, "target": key, "scope": "component" })).unwrap();
                assert_eq!(floor_of(&s, garage), want, "{floor}");
            }
        }
        // All floors at once: the garage keeps its own, and the reply says so.
        let r = s.execute("material", &json!({ "rooms": "all", "finish": "wood" })).unwrap();
        assert_eq!((&r["skipped"], r["ids"].as_array().unwrap().len()), (&json!([id]), 1));
        let target = format!("room/r{}/floor", 1 - garage);
        for floor in [&key, &target] {
            s.execute("paint.material", &json!({ "material": "tile", "target": floor, "scope": "component" })).unwrap();
        }
        let r = s.execute("paint.material", &json!({ "material": "material:wood-oak", "target": target, "scope": "plan" })).unwrap();
        assert_eq!((&r["skipped"], &r["painted"]), (&json!([key]), &json!([target])));
        assert_eq!((floor_of(&s, garage), floor_of(&s, 1 - garage)), ("finish:tile".into(), "item:material:wood-oak".into()));
    }

    /// An old drawing with wood in its garage opens as it was; a room that becomes a garage loses its wood.
    #[test]
    fn wood_that_lies_in_a_garage_already_stays() {
        let mut s = with_a_garage();
        s.doc_mut().unwrap().arch.rooms.iter_mut().for_each(|r| r.floor_finish = Some(Finish::Wood));
        let json = serde_json::to_string(&s.doc().unwrap().arch).unwrap();
        let read: ArchModel = serde_json::from_str(&json).unwrap();
        assert_eq!(read, s.doc().unwrap().arch);
        assert_eq!((floor_of(&s, 0), floor_of(&s, 1)), ("finish:wood".to_string(), "finish:wood".to_string()));
        let scene = cadcraft_arch3d::build(&read);
        assert!(scene.meshes.iter().filter(|m| m.material.starts_with("floor")).all(|m| m.material == "floor-wood"));
        // Edited on, it is not touched either.
        s.execute("room.edit", &json!({ "id": "r0", "name": "Hall" })).unwrap();
        s.execute("room.edit", &json!({ "id": "r1", "name": "Car" })).unwrap();
        assert_eq!((floor_of(&s, 0), floor_of(&s, 1)), ("finish:wood".to_string(), "finish:wood".to_string()));
        let mut s = with_a_garage();
        s.execute("room.edit", &json!({ "id": "r0", "type": "living" })).unwrap();
        s.execute("room.edit", &json!({ "id": "r1", "type": "living" })).unwrap();
        for id in ["r0", "r1"] {
            let target = format!("room/{id}/floor");
            s.execute("paint.material", &json!({ "material": "material:wood-oak", "target": target, "scope": "component" })).unwrap();
            s.execute("room.edit", &json!({ "id": id, "type": "garage" })).unwrap();
        }
        assert_eq!((floor_of(&s, 0), floor_of(&s, 1)), ("finish:concrete".to_string(), "finish:concrete".to_string()));
    }

    /// A house of two rooms.
    fn two_rooms(mut s: Session) -> Session {
        s.execute("wall", &json!({ "points": [[0, 0], [12, 0], [12, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        s.execute("wall", &json!({ "points": [[7, 0], [7, 6]], "exterior": false })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s
    }

    /// The same with wood on both floors, painted or as their finish.
    fn with_wood(painted: bool) -> Session {
        crate::library::testing::install_io();
        let mut s = two_rooms(Session::new());
        if painted {
            for id in ["r0", "r1"] {
                let p = json!({ "material": "material:wood-oak", "target": format!("room/{id}/floor"), "scope": "component" });
                s.execute("paint.material", &p).unwrap();
            }
        } else {
            s.execute("material", &json!({ "rooms": "all", "finish": "wood" })).unwrap();
        }
        s
    }

    fn garage_door(offset: f64) -> Value {
        json!({ "wall": "w0", "offset": offset, "width": 2.6, "height": 2.1 })
    }

    /// Whatever makes a room a garage takes the wood off its floor, in the same step, and says so.
    #[test]
    fn a_room_that_becomes_a_garage_loses_its_wood() {
        let ways: Vec<(&str, Vec<(&str, Value)>)> = vec![
            ("a door comes", vec![("garagedoor", garage_door(9.5))]),
            ("typed", vec![("room.edit", json!({ "id": "r1", "type": "garage" }))]),
            (
                "typed back",
                vec![
                    ("room.edit", json!({ "id": "r1", "type": "utility" })),
                    ("garagedoor", garage_door(9.5)),
                    ("material", json!({ "rooms": ["r1"], "finish": "wood" })),
                    ("room.edit", json!({ "id": "r1", "type": "other" })),
                ],
            ),
            (
                "a wall moves",
                vec![
                    ("room.edit", json!({ "id": "r0", "type": "living" })),
                    ("garagedoor", garage_door(5.0)),
                    ("move", json!({ "handles": [cadcraft_doc::arch::arch_handle(ArchId(4)).hex()], "delta": [-3.5, 0] })),
                ],
            ),
        ];
        for (painted, (what, steps)) in [true, false].into_iter().flat_map(|p| ways.iter().map(move |w| (p, w))) {
            let mut s = with_wood(painted);
            let wood = floor_of(&s, 1);
            let mut reply = Value::Null;
            for (k, (cmd, p)) in steps.iter().enumerate() {
                assert!(k + 1 < steps.len() || floor_of(&s, 1) == wood, "{what}");
                reply = s.execute(cmd, p).unwrap_or_else(|e| panic!("{what}: {e}"));
            }
            assert_eq!(floor_of(&s, 1), "finish:concrete", "{what}, painted {painted}");
            assert_eq!(reply["woodRemoved"], json!(["r1"]), "{what}: {reply}");
            let note = reply["note"].as_str().unwrap();
            assert!(note.contains("r1") && s.log.iter().any(|l| l.contains(note)), "{what}: {reply}");
            assert_eq!(floor_of(&s, 0), wood, "{what}");
            s.undo().unwrap();
            assert_eq!(floor_of(&s, 1), wood, "{what}: one step back brings it back");
            s.redo().unwrap();
            assert_eq!(floor_of(&s, 1), "finish:concrete", "{what}");
        }
    }

    /// A garage door moved or copied into a room, and one that comes with a pasted house.
    #[test]
    fn a_garage_door_that_moves_into_a_room_takes_the_wood() {
        let mut s = with_wood(false);
        let r = s.execute("garagedoor", &garage_door(4.0)).unwrap();
        assert_eq!(r["woodRemoved"], json!(["r0"]));
        let r = s.execute("arch.opening.move", &json!({ "id": "o0", "offset": 9.5 })).unwrap();
        assert_eq!((&r["woodRemoved"], floor_of(&s, 1)), (&json!(["r1"]), "finish:concrete".to_string()), "{r}");
        // Nothing more is said once it is gone.
        let r = s.execute("arch.opening.move", &json!({ "id": "o0", "offset": 9.4 })).unwrap();
        assert!(r.get("woodRemoved").is_none(), "{r}");

        let mut s = with_wood(true);
        s.execute("garagedoor", &garage_door(4.0)).unwrap();
        let door = cadcraft_doc::arch::opening_handle(ArchId(0)).hex();
        let r = s.execute("copy", &json!({ "handles": [door], "delta": [5.5, 0] })).unwrap();
        assert_eq!(s.doc().unwrap().arch.openings.len(), 2, "{r}");
        assert_eq!((&r["woodRemoved"], floor_of(&s, 1)), (&json!(["r1"]), "finish:concrete".to_string()), "{r}");
    }

    /// What is wood is said by the class of a material or by its name.
    #[test]
    fn a_material_is_wood_by_its_name_too() {
        let dir = crate::temp_dir::TempDir::new("garage-wood-names");
        let mut s = two_rooms(crate::library::testing::session(&dir));
        s.execute("garagedoor", &garage_door(9.5)).unwrap();
        let target = "room/r1/floor";
        let lay = |s: &mut Session, name: &str, class: Option<&str>| {
            let mut p = json!({ "name": name, "color": "#a07040" });
            if let Some(c) = class {
                p["class"] = json!(c);
            }
            let item = s.execute("material.new", &p).unwrap()["item"].as_str().unwrap().to_string();
            (s.execute("paint.material", &json!({ "material": item, "target": target, "scope": "component" })), item)
        };
        for name in
            ["Pine planks", "Parquet", "Bamboo", "Cherry floor", "Oak boards", "Hickory", "Engineered hardwood", "Laminate, light", "Rosewood"]
        {
            for class in [None, Some("other")] {
                let e = lay(&mut s, name, class).0.unwrap_err().to_string();
                assert!(e.contains("never wood"), "{name}: {e}");
            }
        }
        assert!(lay(&mut s, "Thing", Some("wood")).0.is_err());
        // What another word says is something else, and colours, are none.
        for (name, class) in
            [("Wood look tile", "tile"), ("Oak concrete", "concrete"), ("Vinyl plank", "other"), ("Cherry red", "other"), ("Woodland", "other")]
        {
            lay(&mut s, name, Some(class)).0.unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        for floor in ["carpet", "tile", "concrete"] {
            s.execute("paint.material", &json!({ "material": floor, "target": target, "scope": "component" })).unwrap();
        }
    }

    /// The material of a garage floor that is made wood in the library comes off that floor.
    #[test]
    fn a_material_that_becomes_wood_leaves_the_garage() {
        let dir = crate::temp_dir::TempDir::new("garage-wood-class");
        let mut s = two_rooms(crate::library::testing::session(&dir));
        s.execute("garagedoor", &garage_door(9.5)).unwrap();
        for (name, edit) in [("Thing", json!({ "material": { "class": "wood" } })), ("Plain", json!({ "name": "Oak planks" }))] {
            let item = s.execute("material.new", &json!({ "name": name, "class": "concrete", "color": "#a07040" })).unwrap()["item"].clone();
            for id in ["r0", "r1"] {
                let p = json!({ "material": item, "target": format!("room/{id}/floor"), "scope": "component" });
                s.execute("paint.material", &p).unwrap();
            }
            let laid = floor_of(&s, 1);
            let r = s.execute("library.edit", &json!({ "item": item, "notes": "plain" })).unwrap();
            assert!(r.get("woodRemoved").is_none() && floor_of(&s, 1) == laid, "{r}");
            let mut p = edit.clone();
            p["item"] = item.clone();
            let r = s.execute("library.edit", &p).unwrap();
            assert_eq!((&r["woodRemoved"], floor_of(&s, 1), floor_of(&s, 0)), (&json!(["r1"]), "finish:concrete".to_string(), laid.clone()), "{r}");
            s.undo().unwrap();
            assert_eq!(floor_of(&s, 1), laid);
        }
    }

    /// Gravel is a photograph of 2 m of it: colour, normal map and roughness go into the drawing.
    #[test]
    fn gravel_is_painted_with_its_pictures() {
        let mut s = with_a_garage();
        s.execute("paint.material", &json!({ "material": "gravel", "target": "room/r1/floor", "scope": "component" })).unwrap();
        let arch = &s.doc().unwrap().arch;
        let spec = &arch.materials["material:gravel-grey"];
        assert_eq!((spec.size, spec.texture.as_deref(), spec.class.as_str()), ([2.0, 2.0], Some("material:gravel-grey"), "stone"));
        let maps = [&spec.texture, &spec.maps.normal_map, &spec.maps.roughness_map].map(|k| &arch.image_files[k.as_ref().unwrap()]);
        assert_eq!(maps.map(|f| f.size[0]), [1024, 512, 512]);
        assert!(maps.iter().all(|f| f.decode().is_some()) && maps.iter().map(|f| f.bytes().len()).sum::<usize>() < 500_000);
        let item = s.library.item("material:gravel-grey").unwrap();
        assert!(item.licence == "CC0-1.0" && item.attribution.contains("Poly Haven"), "{item:?}");
        // The scene shows it, and a saved drawing keeps it.
        let scene = cadcraft_arch3d::Scene3d::build(arch);
        assert!(scene.materials["paint:room/r1/floor"].texture.is_some());
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc().unwrap()).as_bytes()).unwrap();
        assert_eq!(back.arch.image_files, s.doc().unwrap().arch.image_files);
    }
}
