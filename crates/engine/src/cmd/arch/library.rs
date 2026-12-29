//! The library commands (phase 14): `library` (search, Back and Forward, what fits a surface),
//! `library.item`, `library.tag`, `library.filter`, `library.install` and `library.local`. None
//! of them changes the drawing (all `.noundo()`); they act on [`Session::library`](crate::Session)
//! ([`crate::library::Library`]). Hostile parameters are refused, never repaired.

use std::path::Path;

use cadcraft_arch::library::{Category, ChipKind, ItemRecord, Query, folders, query_for, search};
use cadcraft_doc::arch::{ArchId, ArchModel, PlanPack, Surface};
use serde_json::{Map, Value, json};

use crate::cmd::{CommandSpec, always, bad};
use crate::library::Library;
use crate::{Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("library", "Library", run_library).menu(&["Architecture", "Library", "Library"]).enabled(always).noundo(),
        CommandSpec::new("library.item", "Library Item", run_item).menu(&["Architecture", "Library", "Library Item"]).enabled(always).noundo(),
        CommandSpec::new("library.tag", "Tag Library Item", run_tag).menu(&["Architecture", "Library", "Tag Library Item"]).enabled(always).noundo(),
        CommandSpec::new("library.filter", "Library Filters", run_filter)
            .menu(&["Architecture", "Library", "Library Filters"])
            .enabled(always)
            .noundo(),
        CommandSpec::new("library.filter.apply", "Apply Library Filter", run_filter_apply)
            .menu(&["Architecture", "Library", "Apply Library Filter"])
            .enabled(always)
            .noundo(),
        CommandSpec::new("library.filter.delete", "Delete Library Filter", run_filter_delete)
            .menu(&["Architecture", "Library", "Delete Library Filter"])
            .enabled(always)
            .noundo(),
        CommandSpec::new("library.install", "Install Catalog", run_install)
            .menu(&["Architecture", "Library", "Install Catalog"])
            .enabled(always)
            .noundo(),
        CommandSpec::new("library.local", "Local Catalog", run_local).menu(&["Architecture", "Library", "Local Catalog"]).enabled(always).noundo(),
    ]
}

/// The parameters as an object (`null` is the empty one).
fn object<'a>(cmd: &str, p: &'a Value) -> Result<Option<&'a Map<String, Value>>> {
    match p {
        Value::Null => Ok(None),
        Value::Object(m) => Ok(Some(m)),
        _ => Err(bad(cmd, "the parameters must be an object")),
    }
}

fn get<'a>(m: Option<&'a Map<String, Value>>, key: &str) -> Option<&'a Value> {
    m.and_then(|m| m.get(key)).filter(|v| !v.is_null())
}

/// An optional `true`/`false` flag; anything else is refused.
fn flag(cmd: &str, m: Option<&Map<String, Value>>, key: &str) -> Result<bool> {
    match get(m, key) {
        None => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(bad(cmd, format!("`{key}` must be true or false"))),
    }
}

/// A required non-empty string.
fn text<'a>(cmd: &str, m: Option<&'a Map<String, Value>>, key: &str) -> Result<&'a str> {
    match get(m, key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s),
        Some(Value::String(_)) => Err(bad(cmd, format!("`{key}` is empty"))),
        Some(_) => Err(bad(cmd, format!("`{key}` must be a string"))),
        None => Err(bad(cmd, format!("`{key}` is required"))),
    }
}

/// A record as the replies spell it: its serde form, with `license` for `licence` and a material's colours `#rrggbb`.
fn record_json(r: &ItemRecord) -> Value {
    let mut v = serde_json::to_value(r).unwrap_or_default();
    if let Some(o) = v.as_object_mut()
        && let Some(license) = o.remove("licence")
    {
        o.insert("license".to_string(), license);
    }
    if let Some(spec) = &r.material {
        v["material"] = super::materials_inspect::spec_json(spec);
    }
    v
}

/// What `library` replies for query `q`: all nine categories (their counts and icon items over
/// the whole library; the User catalog counts user items only), the matching items, the query and
/// whether Back and Forward can step, plus the folders of the matches when a category chip is on.
pub(crate) fn listing(lib: &Library, q: &Query) -> Value {
    let items = lib.items();
    let categories: Vec<Value> = Category::ALL
        .iter()
        .map(|c| {
            let name = c.name();
            let first = items.iter().filter(|r| r.category == name && (*c != Category::User || r.catalog == "user")).fold(
                (0usize, None::<&ItemRecord>),
                |(n, best), r| {
                    let better = best.is_none_or(|b| (&r.folder, &r.name, &r.id) < (&b.folder, &b.name, &b.id));
                    (n + 1, if better { Some(r) } else { best })
                },
            );
            json!({ "name": name, "items": first.0, "icon": first.1.map_or("", |r| r.id.as_str()) })
        })
        .collect();
    let found = search(items, q);
    let mut out = json!({
        "categories": categories,
        "catalogs": lib.catalogs_summary(),
        "items": found.iter().map(|r| record_json(r)).collect::<Vec<_>>(),
        "total": found.len(),
        "query": serde_json::to_value(q).unwrap_or_default(),
        "back": lib.history.can_back(),
        "forward": lib.history.can_forward(),
    });
    if q.chips.iter().any(|c| c.kind == ChipKind::Category) {
        out["folders"] = folders(&found).into_iter().map(|(name, n)| json!({ "name": name, "items": n })).collect();
    }
    out
}

/// Whether the surface `s` names an object in `m`.
fn surface_exists(m: &ArchModel, s: &Surface) -> bool {
    match s {
        Surface::WallSide { wall, .. } => m.wall(*wall).is_some(),
        Surface::RoomFloor(r) | Surface::RoomCeiling(r) | Surface::RoomMolding { room: r, .. } => m.room(*r).is_some(),
        Surface::MoldingLine(l) => m.molding_line(*l).is_some(),
        Surface::Casing(o) | Surface::Opening { opening: o, .. } => m.openings.iter().any(|x| x.id == *o),
        Surface::Roof(r) | Surface::RoofPart { roof: r, .. } => m.roof(*r).is_some(),
        Surface::Cabinet { cabinet, .. } => m.cabinets.iter().any(|c| c.id == *cabinet),
        Surface::Fixture(f) => m.fixtures.iter().any(|x| x.id == *f),
        Surface::Furnishing { furnishing, .. } => m.furnishing(*furnishing).is_some(),
        Surface::Countertop(c) => m.countertop(*c).is_some(),
        Surface::Backsplash(b) => m.backsplash(*b).is_some(),
        Surface::Electrical(e) => m.electrical.iter().any(|d| d.id == *e),
        Surface::Terrain => m.terrain.is_some(),
        Surface::Path(id) => cadcraft_arch::paint::path_material(m, *id).is_some(),
    }
}

/// For the molding targets (`room/r<n>/molding`, `cabinet/cb<n>/crown`, `cabinet/cb<n>/lightRail`,
/// `moldingLine/ml<n>`, which are not surfaces): whether the object exists; `None` for any other key.
fn molding_target_exists(m: &ArchModel, key: &str) -> Option<bool> {
    let parts: Vec<&str> = key.split('/').collect();
    let id = |p: &str, prefix: &str| -> Option<ArchId> {
        let digits = p.strip_prefix(prefix)?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.parse::<u32>().ok().map(ArchId)
    };
    match parts.as_slice() {
        ["room", r, "molding"] => Some(id(r, "r").is_some_and(|i| m.room(i).is_some())),
        ["cabinet", c, "crown" | "lightRail"] => Some(id(c, "cb").is_some_and(|i| m.cabinets.iter().any(|x| x.id == i))),
        ["moldingLine", l] => Some(id(l, "ml").is_some_and(|i| m.molding_line(i).is_some())),
        _ => None,
    }
}

/// The query for `{"for": surface key}`: the key must name a surface of the active drawing that
/// some library items fit.
fn for_query(s: &Session, v: &Value) -> Result<Query> {
    const CMD: &str = "library";
    let key = v.as_str().ok_or_else(|| bad(CMD, "`for` must be a surface key such as \"cabinet/cb0/pull\""))?;
    let shown: String = key.chars().take(64).collect();
    let d = s.doc().map_err(|_| bad(CMD, "`for` needs an open drawing"))?;
    if let Some(exists) = molding_target_exists(&d.arch, key) {
        if !exists {
            let object = key.split('/').next().unwrap_or("object");
            let object = if object == "moldingLine" { "molding line" } else { object };
            return Err(bad(CMD, format!("the drawing has no {object} `{shown}`")));
        }
        return query_for(key).ok_or_else(|| bad(CMD, format!("no library items fit {shown}")));
    }
    let surface = Surface::parse(key).ok_or_else(|| bad(CMD, format!("`{shown}` is not a surface key")))?;
    if !surface_exists(&d.arch, &surface) {
        return Err(bad(CMD, format!("the drawing has no {}", surface.object_key())));
    }
    query_for(key).ok_or_else(|| bad(CMD, format!("no library items fit {shown}")))
}

/// `library {text?, chips?, for?, back?, forward?}`.
fn run_library(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "library";
    let m = object(CMD, p)?;
    s.library.sync_io();
    let back = flag(CMD, m, "back")?;
    let forward = flag(CMD, m, "forward")?;
    let searching = ["text", "chips", "for"].iter().any(|k| get(m, k).is_some());
    if back && forward {
        return Err(bad(CMD, "`back` and `forward` together"));
    }
    if (back || forward) && searching {
        return Err(bad(CMD, "`back` and `forward` step the history: give no `text`, `chips` or `for` with them"));
    }
    let q = if back {
        s.library.history.back().ok_or_else(|| bad(CMD, "there is no earlier search"))?
    } else if forward {
        s.library.history.forward().ok_or_else(|| bad(CMD, "there is no later search"))?
    } else {
        let mut q = match get(m, "for") {
            Some(v) => for_query(s, v)?,
            None => Query::default(),
        };
        let given = crate::library::parse_query(get(m, "text"), get(m, "chips")).map_err(|e| bad(CMD, e))?;
        if !given.text.is_empty() {
            q.text = given.text;
        }
        q.chips.extend(given.chips);
        if q.chips.len() > crate::library::MAX_CHIPS {
            return Err(bad(CMD, format!("more than {} chips", crate::library::MAX_CHIPS)));
        }
        s.library.history.push(q.clone());
        q
    };
    Ok(listing(&s.library, &q))
}

/// `library.item {item}`.
fn run_item(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "library.item";
    let m = object(CMD, p)?;
    s.library.sync_io();
    let id = text(CMD, m, "item")?;
    let r = s.library.item(id).ok_or_else(|| bad(CMD, format!("no library item `{}`", id.chars().take(256).collect::<String>())))?;
    Ok(json!({ "item": record_json(r) }))
}

/// `library.tag {item, tag, on?}`; `{}` lists the tags (Favorites always).
fn run_tag(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "library.tag";
    let m = object(CMD, p)?;
    s.library.sync_io();
    if get(m, "item").is_none() && get(m, "tag").is_none() && get(m, "on").is_none() {
        return Ok(json!({ "tags": s.library.tags() }));
    }
    let item = text(CMD, m, "item")?;
    let tag = match get(m, "tag") {
        Some(Value::String(t)) => t.as_str(),
        Some(_) => return Err(bad(CMD, "`tag` must be a string")),
        None => return Err(bad(CMD, "`tag` is required")),
    };
    let on = match get(m, "on") {
        None => true,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(bad(CMD, "`on` must be true or false")),
    };
    let tags = s.library.set_tag(item, tag, on).map_err(|e| bad(CMD, e))?;
    Ok(json!({ "item": item, "tag": tag, "on": on, "tags": tags }))
}

fn filters_json(lib: &Library) -> Value {
    lib.filters().iter().map(|f| json!({ "name": f.name, "query": serde_json::to_value(&f.query).unwrap_or_default() })).collect()
}

/// `library.filter {name}` keeps the present search under a name; `{}` lists the saved filters.
fn run_filter(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "library.filter";
    let m = object(CMD, p)?;
    s.library.sync_io();
    if get(m, "name").is_none() {
        return Ok(json!({ "filters": filters_json(&s.library) }));
    }
    let name = filter_name(CMD, m)?;
    let q = s.library.history.current().cloned().unwrap_or_default();
    s.library.save_filter(name, q).map_err(|e| bad(CMD, e))?;
    Ok(json!({ "saved": name, "filters": filters_json(&s.library) }))
}

/// `library.filter.apply {name}`: search as a saved filter does.
fn run_filter_apply(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "library.filter.apply";
    let name = filter_name(CMD, object(CMD, p)?)?;
    s.library.sync_io();
    let q = s.library.filter(name).cloned().ok_or_else(|| no_filter(CMD, name))?;
    s.library.history.push(q.clone());
    Ok(listing(&s.library, &q))
}

/// `library.filter.delete {name}`: forget a saved filter.
fn run_filter_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "library.filter.delete";
    let name = filter_name(CMD, object(CMD, p)?)?;
    s.library.sync_io();
    s.library.delete_filter(name).map_err(|_| no_filter(CMD, name))?;
    Ok(json!({ "deleted": name, "filters": filters_json(&s.library) }))
}

fn filter_name<'a>(cmd: &str, m: Option<&'a Map<String, Value>>) -> Result<&'a str> {
    get(m, "name").and_then(Value::as_str).ok_or_else(|| bad(cmd, "`name` must be a filter name"))
}

fn no_filter(cmd: &str, name: &str) -> crate::EngineError {
    bad(cmd, format!("no saved filter `{}`", name.chars().take(64).collect::<String>()))
}

/// `library.install {path, address?, bytes?, sha256?, version?, license?}`: copy a catalog folder into the user dir
/// (native only), with where it can be downloaded when that is given.
fn run_install(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "library.install";
    let m = object(CMD, p)?;
    let from = text(CMD, m, "path")?;
    let origin = match m {
        Some(m) if ["address", "bytes", "sha256", "version", "license"].iter().any(|k| get(Some(m), k).is_some()) => {
            // The name is the catalog's own; any that is well formed does here.
            let origin = super::library_packs::with_source(CMD, m, PlanPack { name: "catalog".into(), ..Default::default() })?;
            origin.check().map_err(|e| bad(CMD, e))?;
            Some(origin)
        }
        _ => None,
    };
    s.library.sync_io();
    let done = s.library.install_from(Path::new(from), origin.as_ref()).map_err(|e| bad(CMD, e))?;
    crate::library::packs::fill_stand_ins(s);
    Ok(json!({
        "catalog": done.catalog,
        "items": done.items,
        "licenses": done.licences,
        "version": done.version,
        "skipped": done.skipped.iter().map(|k| k.json()).collect::<Vec<_>>(),
    }))
}

/// `library.local {path, license, category?, folder?, symbolType?, placement?, dedupe?, noRedistribution?}`:
/// a folder of .glb models and .hdr skies as the local catalog (native only).
fn run_local(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "library.local";
    let m = object(CMD, p)?;
    let path = text(CMD, m, "path")?;
    let licence = match get(m, "license") {
        Some(Value::String(l)) if !l.trim().is_empty() => l.as_str(),
        _ => return Err(bad(CMD, "a local catalog needs a license: `license`, such as \"CC0-1.0\", for every file in the folder")),
    };
    if licence.chars().count() > 128 || licence.chars().any(char::is_control) || licence.trim() != licence {
        return Err(bad(CMD, "`license` must be a license name such as \"CC0-1.0\""));
    }
    let category = match get(m, "category") {
        None => Category::Furniture,
        Some(Value::String(c)) => match Category::parse(c) {
            Some(Category::User) => {
                return Err(bad(
                    CMD,
                    format!("local items cannot go in the User catalog; choose one of: {}", crate::library::catalog::local_categories_list()),
                ));
            }
            Some(c) => c,
            None => {
                return Err(bad(
                    CMD,
                    format!(
                        "unknown category `{}`; choose one of: {}",
                        c.chars().take(64).collect::<String>(),
                        crate::library::catalog::local_categories_list()
                    ),
                ));
            }
        },
        Some(_) => return Err(bad(CMD, "`category` must be a category name")),
    };
    let folder = get(m, "folder").and_then(Value::as_str).map(str::to_string).filter(|s| !s.trim().is_empty());
    let symbol_type = get(m, "symbolType").and_then(Value::as_str).map(str::to_string).filter(|s| !s.trim().is_empty());
    let placement = get(m, "placement").and_then(Value::as_str).map(str::to_string).filter(|s| !s.trim().is_empty());
    if let Some(p) = placement.as_deref() {
        if cadcraft_doc::arch::Placement::parse(p).is_none() {
            return Err(bad(CMD, format!("`placement` must be one of floor, wall, ceiling, counter, in-cabinet; got `{}`", p)));
        }
    }
    let dedupe = flag(CMD, m, "dedupe")?;
    let no_redistribution = flag(CMD, m, "noRedistribution")?;
    s.library.sync_io();
    let (n, skipped) = s
        .library
        .add_local_with_options(
            Path::new(path),
            licence,
            crate::library::catalog::LocalOptions { category, folder, symbol_type, placement, dedupe, redistributable: !no_redistribution },
        )
        .map_err(|e| bad(CMD, e))?;
    Ok(json!({ "catalog": "local", "items": n, "skipped": skipped.iter().map(|k| k.json()).collect::<Vec<_>>() }))
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use crate::library::testing::{glb, session};
    use crate::library::{FAVORITES, Library};
    use crate::temp_dir::TempDir;
    use cadcraft_arch::library::{Category, ItemKind};
    use serde_json::{Value, json};

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    fn ids(v: &Value) -> Vec<String> {
        v["items"].as_array().map(|a| a.iter().filter_map(|i| i["id"].as_str().map(String::from)).collect()).unwrap_or_default()
    }

    #[test]
    fn library_material_records_spell_colours_hex() {
        let dir = TempDir::new("library-material-hex");
        let mut s = session(&dir);
        let r = run(&mut s, "library", json!({}));
        let materials: Vec<&Value> = r["items"].as_array().into_iter().flatten().filter(|i| i["kind"] == json!("material")).collect();
        assert!(!materials.is_empty());
        for i in materials {
            assert!(i["material"]["color"].as_str().is_some_and(|c| c.len() == 7 && c.starts_with('#')), "{i}");
        }
        let m = run(&mut s, "library.item", json!({"item": "material:tile-checker"}))["item"]["material"].clone();
        assert_eq!(m["color"], json!("#ffffff"), "{m}");
        assert_eq!(m["pattern"]["colors"], json!(["#ffffff", "#dcdcdc"]), "{m}");
        assert_eq!(m["pattern"]["grout"]["width"], json!(0.0), "{m}");
    }

    #[test]
    fn library_item_material_without_pattern_has_null_pattern() {
        let dir = TempDir::new("library-material-no-pattern");
        let mut s = session(&dir);
        // Create a material without a pattern, then check library.item returns null for it.
        let new = run(&mut s, "material.new", json!({"name": "Plain Red", "class": "plaster", "color": "#ff0000"}));
        let id = new["item"].as_str().unwrap().to_string();
        let r = run(&mut s, "library.item", json!({"item": id}));
        let m = r["item"]["material"].clone();
        assert!(m["pattern"].is_null(), "{m}");
        assert!(m["color"].as_str().is_some_and(|c| c.len() == 7 && c.starts_with('#')), "{m}");
    }

    #[test]
    fn library_place_still_places_a_chair() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        let r = s.execute("library.place", &json!({"item": "chair-dining-2", "at": [0.0, 0.0]}));
        assert!(r.is_ok(), "{r:?}");
        let item = run(&mut s, "library.item", json!({"item": "chair-dining-2"}));
        assert!(item.to_string().contains("\"redistributable\":true"), "{item}");
    }

    #[test]
    fn library_lists_nine_categories_with_icons() {
        let dir = TempDir::new("library-cats");
        let mut s = session(&dir);
        let r = run(&mut s, "library", json!({}));
        let cats = r["categories"].as_array().cloned().unwrap_or_default();
        let names: Vec<&str> = cats.iter().filter_map(|c| c["name"].as_str()).collect();
        assert_eq!(names, Category::ALL.map(Category::name));
        // No query lists every item.
        assert_eq!(r["total"], json!(s.library.items().len()));
        assert_eq!(ids(&r).len(), s.library.items().len());
        for c in &cats {
            let name = c["name"].as_str().unwrap_or_default();
            let mut members: Vec<_> =
                s.library.items().iter().filter(|i| i.category == name && (name != "User catalog" || i.catalog == "user")).collect();
            members.sort_by(|a, b| (&a.folder, &a.name, &a.id).cmp(&(&b.folder, &b.name, &b.id)));
            assert_eq!(c["items"], json!(members.len()), "{name}");
            assert_eq!(c["icon"], json!(members.first().map_or("", |i| i.id.as_str())), "{name}");
        }
        // Every category but the (empty) User catalog has items and an icon.
        for c in &cats[..8] {
            assert!(c["items"].as_u64().unwrap_or(0) > 0 && c["icon"] != json!(""), "{c}");
        }
        assert_eq!(cats[8], json!({"name": "User catalog", "items": 0, "icon": ""}));
        assert_eq!(cats[5]["icon"], json!("hardware:door-deadbolt"), "Doors and windows: Door hardware, Deadbolt first");
        // A user item counts in the User catalog.
        s.library.add_user_item(cadcraft_arch::library::ItemRecord {
            id: "user:my-kitchen".into(),
            name: "My kitchen".into(),
            category: "User catalog".into(),
            kind: ItemKind::Group,
            ..Default::default()
        });
        let r = run(&mut s, "library", json!({}));
        assert_eq!(r["categories"][8], json!({"name": "User catalog", "items": 1, "icon": "user:my-kitchen"}));
        assert!(r.get("folders").is_none(), "folders only with a category chip");
        // Deterministic.
        assert_eq!(run(&mut s, "library", json!({})), r);
    }

    #[test]
    fn library_text_and_chips_search() {
        let dir = TempDir::new("library-search");
        let mut s = session(&dir);
        let r = run(&mut s, "library", json!({"text": "chair"}));
        let found = ids(&r);
        assert!(found.contains(&"armchair".to_string()) && found.contains(&"chair-dining-wood".to_string()), "{found:?}");
        assert!(found.iter().all(|id| {
            let i = s.library.item(id).map(|i| (i.name.to_lowercase(), i.folder.to_lowercase(), i.keywords.join(" ").to_lowercase()));
            i.is_some_and(|(n, f, k)| n.contains("chair") || f.contains("chair") || k.contains("chair"))
        }));
        assert_eq!(r["query"], json!({"text": "chair", "chips": []}));
        // Every word must match; chips narrow with AND.
        let r = run(&mut s, "library", json!({"text": "dining chair"}));
        assert!(ids(&r).iter().all(|id| id.starts_with("chair-dining")), "{:?}", ids(&r));
        let r = run(&mut s, "library", json!({"chips": [{"kind": "category", "value": "Furniture"}, {"kind": "folder", "value": "Sofas"}]}));
        assert_eq!(ids(&r), ["sofa-chaise", "sofa-futon"]);
        assert_eq!(r["folders"], json!([{"name": "Sofas", "items": 2}]));
        let r = run(&mut s, "library", json!({"chips": [{"kind": "category", "value": "Doors and windows"}]}));
        assert_eq!(
            r["folders"],
            json!([{"name": "Door hardware", "items": 8}, {"name": "Doors", "items": 5}, {"name": "Windows", "items": crate::library::catalog::WINDOW_STYLES.len()}])
        );
        // Results sorted by category order, folder, name, id.
        let r = run(&mut s, "library", json!({"chips": [{"kind": "style", "value": "shaker"}]}));
        assert_eq!(ids(&r), ["frontstyle:door-shaker", "frontstyle:drawer-shaker"]);
        let r = run(&mut s, "library", json!({"chips": [{"kind": "source", "value": "builtin"}, {"kind": "placement", "value": "wall"}]}));
        assert!(ids(&r).iter().any(|id| id == "lightfixture:Wall sconce"));
        assert!(ids(&r).iter().any(|id| id == "device:duplex"));
        assert!(ids(&r).iter().all(|id| id.starts_with("device:") || id == "lightfixture:Wall sconce"));
        let r = run(&mut s, "library", json!({"text": "sofa", "chips": [{"kind": "source", "value": "sample"}]}));
        assert_eq!(ids(&r), ["sofa-chaise", "sofa-futon", "material-fabric"], "a keyword matches too");
        // Zero results is a valid answer.
        let r = run(&mut s, "library", json!({"text": "spaceship"}));
        assert_eq!((r["total"].clone(), ids(&r).len()), (json!(0), 0));
        assert_eq!(r["categories"].as_array().map(Vec::len), Some(9));
    }

    #[test]
    fn library_back_and_forward() {
        let dir = TempDir::new("library-history");
        let mut s = session(&dir);
        assert!(s.execute("library", &json!({"back": true})).is_err(), "nothing to go back to");
        let r = run(&mut s, "library", json!({"text": "chair"}));
        assert_eq!((r["back"].clone(), r["forward"].clone()), (json!(false), json!(false)));
        let r = run(&mut s, "library", json!({"text": "sofa"}));
        assert_eq!((r["back"].clone(), r["forward"].clone()), (json!(true), json!(false)));
        let sofa = r.clone();
        run(&mut s, "library", json!({"chips": [{"kind": "category", "value": "Plants"}]}));
        let r = run(&mut s, "library", json!({"back": true}));
        assert_eq!(
            r,
            sofa.as_object()
                .map(|o| {
                    let mut o = o.clone();
                    o.insert("forward".into(), json!(true));
                    Value::Object(o)
                })
                .unwrap_or_default()
        );
        let r = run(&mut s, "library", json!({"back": true}));
        assert_eq!(r["query"]["text"], json!("chair"));
        assert_eq!((r["back"].clone(), r["forward"].clone()), (json!(false), json!(true)));
        assert!(s.execute("library", &json!({"back": true})).is_err());
        let r = run(&mut s, "library", json!({"forward": true}));
        assert_eq!(r["query"]["text"], json!("sofa"));
        let r = run(&mut s, "library", json!({"forward": true}));
        assert_eq!(r["query"]["chips"], json!([{"kind": "category", "value": "Plants"}]));
        assert_eq!(r["forward"], json!(false));
        assert!(s.execute("library", &json!({"forward": true})).is_err());
        // A new search drops the forward part.
        run(&mut s, "library", json!({"back": true}));
        let r = run(&mut s, "library", json!({"text": "lamp"}));
        assert_eq!((r["back"].clone(), r["forward"].clone()), (json!(true), json!(false)));
        // Stepping with a search, or both ways at once, is refused.
        assert!(s.execute("library", &json!({"back": true, "text": "x"})).is_err());
        assert!(s.execute("library", &json!({"back": true, "forward": true})).is_err());
        assert!(s.execute("library", &json!({"back": "yes"})).is_err());
    }

    #[test]
    fn library_for_a_pull_lists_pulls() {
        let dir = TempDir::new("library-for");
        let mut s = session(&dir);
        run(&mut s, "wall", json!({"points": [[0.0, 0.0], [5.0, 0.0]]}));
        run(&mut s, "cabinet", json!({"kind": "base", "at": [1.0, 1.0]}));
        let r = run(&mut s, "library", json!({"for": "cabinet/cb0/pull"}));
        let found = ids(&r);
        assert_eq!(found.len(), 9, "{found:?}");
        assert!(found.contains(&"own:pull-bar-128".to_string()) && found.contains(&"own:pull-knob-32".to_string()), "{found:?}");
        assert!(found.contains(&"hardware:pull-cup".to_string()), "{found:?}");
        assert_eq!(r["query"], json!({"text": "", "chips": [{"kind": "symbolType", "value": "pull"}]}));
        let r = run(&mut s, "library", json!({"for": "cabinet/cb0/front"}));
        assert_eq!(r["total"], json!(6));
        assert!(ids(&r).iter().all(|id| id.starts_with("frontstyle:")));
        let r = run(&mut s, "library", json!({"for": "cabinet/cb0/carcass"}));
        assert!(ids(&r).contains(&"oven-built-in".to_string()), "{:?}", ids(&r));
        let r = run(&mut s, "library", json!({"for": "wall/w0/left"}));
        assert!(r["items"].as_array().is_some_and(|a| !a.is_empty() && a.iter().all(|i| i["category"] == json!("Materials"))));
        // With text, the text narrows what fits.
        let r = run(&mut s, "library", json!({"for": "cabinet/cb0/pull", "text": "knob"}));
        assert_eq!(ids(&r), ["hardware:knob-round", "hardware:knob-square", "hardware:knob-t", "own:pull-knob-32"]);
        // A surface the drawing lacks, a malformed key, one nothing fits: refused.
        for bad in [json!("cabinet/cb9/pull"), json!("wall/w4/left"), json!("cabinet/cb0/handle"), json!("nonsense"), json!(5)] {
            assert!(s.execute("library", &json!({"for": bad})).is_err(), "{bad}");
        }
        run(&mut s, "fixture", json!({"kind": "sink", "at": [3.0, 1.0]}));
        assert!(s.execute("library", &json!({"for": "fixture/fx0"})).is_err(), "nothing in the library fits a fixture");
    }

    fn square_room(s: &mut Session) {
        run(s, "wall", json!({"points": [[0, 0], [4.1, 0], [4.1, 3.1], [0, 3.1], [0, 0]], "thickness": 0.1, "height": 2.4, "exterior": true}));
        run(s, "roomdetect", json!({}));
    }

    #[test]
    fn for_room_molding_is_the_moldings_folder() {
        let dir = TempDir::new("library-for-room-molding");
        let mut s = session(&dir);
        square_room(&mut s);
        let r = run(&mut s, "library", json!({"for": "room/r0/molding"}));
        assert_eq!(r["query"], json!({"text": "", "chips": [{"kind": "folder", "value": "Moldings"}]}));
        let found = ids(&r);
        assert!(found.contains(&"molding:crown".to_string()) && found.len() >= 5, "{found:?}");
        assert!(found.iter().all(|id| id.starts_with("molding:")), "{found:?}");
    }

    #[test]
    fn for_cabinet_crown_light_rail_and_molding_line_targets() {
        let dir = TempDir::new("library-for-molding-targets");
        let mut s = session(&dir);
        run(&mut s, "wall", json!({"points": [[0.0, 0.0], [5.0, 0.0]]}));
        run(&mut s, "cabinet", json!({"kind": "base", "at": [1.0, 1.0]}));
        let line = cadcraft_doc::arch::MoldingLine {
            points: vec![cadcraft_geom::Vec2::new(0.0, 0.0), cadcraft_geom::Vec2::new(2.0, 0.0)],
            ..Default::default()
        };
        let id = s.doc_mut().unwrap().arch.push_molding_line(line);
        let line_key = format!("moldingLine/ml{}", id.0);
        for key in ["cabinet/cb0/crown", "cabinet/cb0/lightRail", line_key.as_str()] {
            let r = run(&mut s, "library", json!({"for": key}));
            assert_eq!(r["query"]["chips"], json!([{"kind": "folder", "value": "Moldings"}]), "{key}");
            assert!(ids(&r).contains(&"molding:base".to_string()), "{key}");
        }
    }

    #[test]
    fn for_a_missing_room_cabinet_or_molding_line_is_refused() {
        let dir = TempDir::new("library-for-molding-missing");
        let mut s = session(&dir);
        square_room(&mut s);
        for key in ["room/r9/molding", "cabinet/cb0/crown", "cabinet/cb0/lightRail", "moldingLine/ml0", "room/rx/molding", "room//molding"] {
            let e = s.execute("library", &json!({"for": key})).unwrap_err().to_string();
            assert!(e.contains("the drawing has no"), "{key}: {e}");
        }
    }

    #[test]
    fn for_molding_targets_with_malformed_keys() {
        let dir = TempDir::new("library-for-molding-malformed");
        let mut s = session(&dir);
        square_room(&mut s);
        // Malformed keys: missing or non-numeric ids
        for key in ["room//molding", "cabinet//crown", "cabinet//lightRail", "moldingLine/", "room/r/molding", "cabinet/cb/crown", "moldingLine/ml"] {
            let e = s.execute("library", &json!({"for": key})).unwrap_err().to_string();
            assert!(e.contains("the drawing has no"), "{key}: {e}");
        }
        // Valid keys still work
        let r = run(&mut s, "library", json!({"for": "room/r0/molding"}));
        assert!(r["total"].as_u64().unwrap_or(0) > 0);
    }

    #[test]
    fn unknown_chip_kinds_are_refused() {
        let dir = TempDir::new("library-chips");
        let mut s = session(&dir);
        run(&mut s, "library", json!({"text": "chair"}));
        for bad in [
            json!({"chips": [{"kind": "colour", "value": "red"}]}),
            json!({"chips": [{"kind": "Category", "value": "Furniture"}]}),
            json!({"chips": [{"kind": 3, "value": "x"}]}),
            json!({"chips": [{"kind": "tag", "value": ""}]}),
            json!({"chips": [{"kind": "tag", "value": 7}]}),
            json!({"chips": [{"kind": "tag"}]}),
            json!({"chips": ["tag"]}),
            json!({"chips": {"kind": "tag", "value": "x"}}),
            json!({"chips": (0..40).map(|_| json!({"kind": "tag", "value": "x"})).collect::<Vec<_>>()}),
            json!({"text": 5}),
            json!({"text": "x".repeat(2000)}),
            json!([]),
            json!("chair"),
        ] {
            let e = s.execute("library", &bad);
            assert!(e.is_err(), "{bad} was taken");
        }
        let e = s.execute("library", &json!({"chips": [{"kind": "colour", "value": "red"}]})).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(e.contains("unknown chip kind `colour`"), "{e}");
        // A refused search leaves the history as it was.
        assert_eq!(s.library.history.current().map(|q| q.text.as_str()), Some("chair"));
        assert!(!s.library.history.can_back());
    }

    #[test]
    fn favorites_tag_and_untag() {
        let dir = TempDir::new("library-tags");
        let mut s = session(&dir);
        // Favorites is always offered.
        assert_eq!(run(&mut s, "library.tag", json!({})), json!({"tags": [FAVORITES]}));
        let r = run(&mut s, "library.tag", json!({"item": "armchair", "tag": "Favorites"}));
        assert_eq!(r["tags"], json!(["Favorites"]));
        run(&mut s, "library.tag", json!({"item": "door:pocket", "tag": "Favorites", "on": true}));
        run(&mut s, "library.tag", json!({"item": "armchair", "tag": "living room"}));
        assert_eq!(run(&mut s, "library.tag", json!({})), json!({"tags": ["Favorites", "living room"]}));
        let r = run(&mut s, "library", json!({"chips": [{"kind": "tag", "value": "Favorites"}]}));
        assert_eq!(ids(&r), ["armchair", "door:pocket"]);
        assert_eq!(run(&mut s, "library.item", json!({"item": "armchair"}))["item"]["tags"], json!(["Favorites", "living room"]));
        // Saved in state.json: a new library sees them.
        let state: Value = serde_json::from_slice(&std::fs::read(dir.join("state.json")).unwrap_or_default()).unwrap_or_default();
        assert_eq!(state["tags"]["armchair"], json!(["Favorites", "living room"]));
        let again = Library::with_user_dir(Some(dir.to_path_buf()));
        assert_eq!(again.item("door:pocket").map(|i| i.tags.clone()), Some(vec!["Favorites".to_string()]));
        // Untag.
        let r = run(&mut s, "library.tag", json!({"item": "armchair", "tag": "Favorites", "on": false}));
        assert_eq!(r["tags"], json!(["living room"]));
        run(&mut s, "library.tag", json!({"item": "door:pocket", "tag": "Favorites", "on": false}));
        let r = run(&mut s, "library", json!({"chips": [{"kind": "tag", "value": "Favorites"}]}));
        assert_eq!(r["total"], json!(0));
        assert_eq!(run(&mut s, "library.tag", json!({})), json!({"tags": ["Favorites", "living room"]}));
        let again = Library::with_user_dir(Some(dir.to_path_buf()));
        assert!(again.item("door:pocket").is_some_and(|i| i.tags.is_empty()));
        // Refused: unknown items, empty, long or untidy tags, bad flags.
        for bad in [
            json!({"item": "no-such-item", "tag": "Favorites"}),
            json!({"item": "armchair", "tag": ""}),
            json!({"item": "armchair", "tag": "x".repeat(65)}),
            json!({"item": "armchair", "tag": " padded"}),
            json!({"item": "armchair", "tag": "a\u{7}b"}),
            json!({"item": "armchair", "tag": 5}),
            json!({"item": "armchair"}),
            json!({"tag": "Favorites"}),
            json!({"item": "armchair", "tag": "x", "on": "no"}),
        ] {
            assert!(s.execute("library.tag", &bad).is_err(), "{bad}");
        }
        assert!(s.execute("library.tag", &json!({"item": "armchair", "tag": "x".repeat(64)})).is_ok(), "64 characters is fine");
    }

    #[test]
    fn saved_filters_persist() {
        let dir = TempDir::new("library-filters");
        let mut s = session(&dir);
        assert_eq!(run(&mut s, "library.filter", json!({})), json!({"filters": []}));
        run(&mut s, "library", json!({"text": "chair", "chips": [{"kind": "category", "value": "Furniture"}]}));
        let r = run(&mut s, "library.filter", json!({"name": "Chairs"}));
        assert_eq!(r["filters"], json!([{"name": "Chairs", "query": {"text": "chair", "chips": [{"kind": "category", "value": "Furniture"}]}}]));
        run(&mut s, "library", json!({"chips": [{"kind": "category", "value": "Plants"}]}));
        run(&mut s, "library.filter", json!({"name": "All plants"}));
        // Persisted: a new session reads them back, by name.
        let mut t = session(&dir);
        let listed = run(&mut t, "library.filter", json!({}));
        let names: Vec<&str> = listed["filters"].as_array().map(|a| a.iter().filter_map(|f| f["name"].as_str()).collect()).unwrap_or_default();
        assert_eq!(names, ["All plants", "Chairs"]);
        let applied = run(&mut t, "library.filter.apply", json!({"name": "Chairs"}));
        let direct = run(&mut s, "library", json!({"text": "chair", "chips": [{"kind": "category", "value": "Furniture"}]}));
        assert_eq!(applied["items"], direct["items"]);
        assert_eq!(applied["folders"], direct["folders"]);
        assert_eq!(t.library.history.current().map(|q| q.text.as_str()), Some("chair"));
        // Saving again under a name replaces it.
        run(&mut t, "library", json!({"text": "stool"}));
        run(&mut t, "library.filter", json!({"name": "Chairs"}));
        assert_eq!(t.library.filter("Chairs").map(|q| q.text.as_str()), Some("stool"));
        // Delete.
        let r = run(&mut t, "library.filter.delete", json!({"name": "All plants"}));
        assert_eq!(r["filters"].as_array().map(Vec::len), Some(1));
        let u = Library::with_user_dir(Some(dir.to_path_buf()));
        assert_eq!(u.filters().iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Chairs"]);
        // Unknown names and bad requests are refused.
        for bad in [
            json!({"apply": "Chairs"}),
            json!({"delete": "Chairs"}),
            json!({"name": ""}),
            json!({"name": "x".repeat(65)}),
            json!({"name": 3}),
            json!({"name": "a", "apply": "Chairs"}),
        ] {
            assert!(t.execute("library.filter", &bad).is_err(), "{bad}");
        }
        for cmd in ["library.filter.apply", "library.filter.delete"] {
            assert!(t.execute(cmd, &json!({"name": "Nope"})).is_err(), "{cmd}");
        }
    }

    /// A catalog folder at `dir/<name>` with `items` (catalog.json entries) and `files`.
    fn catalog_folder(dir: &TempDir, name: &str, items: Value, files: &[(&str, Vec<u8>)]) -> std::path::PathBuf {
        let root = dir.join(name);
        let _ = std::fs::create_dir_all(&root);
        let catalog = json!({"version": 1, "items": items});
        let _ = std::fs::write(root.join("catalog.json"), catalog.to_string());
        for (f, b) in files {
            let _ = std::fs::write(root.join(f), b);
        }
        root
    }

    fn entry(id: &str, file: &str) -> Value {
        json!({"id": id, "name": id, "category": "Furniture", "symbolType": "table", "placement": "floor", "licence": "CC0-1.0",
               "source": "https://example.org/tables", "author": "A. Maker", "file": file})
    }

    #[test]
    fn install_copies_and_updates_a_catalog() {
        let dir = TempDir::new("library-install");
        let user = dir.join("user-dir");
        let mut s = session(&user);
        let src = catalog_folder(
            &dir,
            "Nice Tables!",
            json!([entry("nt:table-a", "table-a.glb"), entry("nt:table-b", "table-b.glb")]),
            &[("table-a.glb", glb([1.2, 0.8, 0.75])), ("table-b.glb", glb([2.0, 1.0, 0.75]))],
        );
        let from = src.to_string_lossy().into_owned();
        let r = run(&mut s, "library.install", json!({"path": from}));
        assert_eq!(r["catalog"], json!("installed:Nice-Tables-"));
        assert_eq!(r["items"], json!(2));
        assert_eq!(r["licenses"], json!({"CC0-1.0": 2}));
        assert_eq!(r["version"], json!(1));
        assert_eq!(r["skipped"], json!([]));
        let installed = user.join("installed").join("Nice-Tables-");
        assert!(installed.join("catalog.json").is_file() && installed.join("table-a.glb").is_file() && installed.join("table-b.glb").is_file());
        let a = s.library.item("nt:table-a").cloned().unwrap_or_default();
        assert_eq!((a.catalog.as_str(), a.read_only, a.kind, a.folder.as_str()), ("installed:Nice-Tables-", true, ItemKind::Symbol, "Tables"));
        assert_eq!(s.library.file_bytes("nt:table-a").ok(), Some(glb([1.2, 0.8, 0.75])));
        let r = run(&mut s, "library", json!({"chips": [{"kind": "source", "value": "installed"}]}));
        assert_eq!(ids(&r), ["nt:table-a", "nt:table-b"]);
        // Read back by a new session.
        let t = session(&user);
        assert!(t.library.item("nt:table-b").is_some());

        // Installing again updates: table-b goes, table-c comes, table-a changes.
        let _ = std::fs::remove_file(src.join("table-b.glb"));
        catalog_folder(
            &dir,
            "Nice Tables!",
            json!([entry("nt:table-a", "table-a.glb"), entry("nt:table-c", "table-c.glb")]),
            &[("table-a.glb", glb([1.4, 0.8, 0.75])), ("table-c.glb", glb([0.6, 0.6, 0.75]))],
        );
        let r = run(&mut s, "library.install", json!({"path": from}));
        assert_eq!(r["catalog"], json!("installed:Nice-Tables-"));
        assert_eq!(r["items"], json!(2));
        assert_eq!(r["licenses"], json!({"CC0-1.0": 2}));
        assert_eq!(r["skipped"], json!([]));
        assert!(s.library.item("nt:table-b").is_none() && s.library.item("nt:table-c").is_some());
        assert!(!installed.join("table-b.glb").exists(), "the old install is replaced");
        assert_eq!(s.library.file_bytes("nt:table-a").ok(), Some(glb([1.4, 0.8, 0.75])));
        let e = s.library.symbol("nt:table-a").map(|m| m.extents()).unwrap_or_default();
        assert!((e[0] - 1.4).abs() < 1e-6 && (e[1] - 0.8).abs() < 1e-6 && (e[2] - 0.75).abs() < 1e-6, "{e:?}");
        // Only the installer's own folders are left in installed/.
        let names: Vec<String> =
            std::fs::read_dir(user.join("installed")).map(|d| d.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect()).unwrap_or_default();
        assert_eq!(names, ["Nice-Tables-"]);

        // Refused: no folder, no catalog.json, a catalog of the wrong version.
        for bad in [json!({}), json!({"path": ""}), json!({"path": 5}), json!({"path": dir.join("nowhere").to_string_lossy()})] {
            assert!(s.execute("library.install", &bad).is_err(), "{bad}");
        }
        let empty = dir.join("empty");
        let _ = std::fs::create_dir_all(&empty);
        assert!(s.execute("library.install", &json!({"path": empty.to_string_lossy()})).is_err(), "no catalog.json");
        let v2 = dir.join("v2");
        let _ = std::fs::create_dir_all(&v2);
        let _ = std::fs::write(v2.join("catalog.json"), r#"{"version": 2, "items": []}"#);
        assert!(s.execute("library.install", &json!({"path": v2.to_string_lossy()})).is_err(), "version 2");
    }

    #[test]
    fn installed_package_defaults_survive_reload() {
        let dir = TempDir::new("library-install-defaults");
        let user = dir.join("user-dir");
        let mut s = session(&user);
        let mut a = entry("pk:a", "a.glb");
        if let Some(o) = a.as_object_mut() {
            o.remove("licence");
            o.remove("source");
        }
        let mut b = entry("pk:b", "b.glb");
        b["licence"] = json!("LAL-1.3");
        let src = catalog_folder(&dir, "pack", json!([]), &[("a.glb", glb([1.0, 1.0, 0.5])), ("b.glb", glb([0.8, 0.8, 0.5]))]);
        let catalog = json!({"version": 1, "name": "Pack", "source": "https://example.org/pack", "licence": "CC-BY-4.0", "items": [a, b]});
        let written = std::fs::write(src.join("catalog.json"), catalog.to_string());
        assert!(written.is_ok(), "{written:?}");

        let r = run(&mut s, "library.install", json!({"path": src.to_string_lossy()}));
        assert_eq!(r["items"], json!(2), "{r}");
        assert_eq!(r["licenses"], json!({"CC-BY-4.0": 1, "LAL-1.3": 1}));

        let r = run(&mut s, "library", json!({}));
        let item = |id: &str| r["items"].as_array().and_then(|a| a.iter().find(|i| i["id"] == json!(id))).cloned().unwrap_or_default();
        let a = item("pk:a");
        assert_eq!((&a["license"], &a["source"], &a["redistributable"]), (&json!("CC-BY-4.0"), &json!("https://example.org/pack"), &json!(true)));
        assert_eq!(item("pk:b")["license"], json!("LAL-1.3"));
        let pack = r["catalogs"].as_array().and_then(|a| a.iter().find(|c| c["name"] == json!("installed:Pack"))).cloned().unwrap_or_default();
        assert_eq!(pack["items"], json!(2), "{pack}");
        assert_eq!(pack["licenses"], json!({"CC-BY-4.0": 1, "LAL-1.3": 1}));
    }

    /// A catalog folder at `dir/<name>`: `catalog.json` as given, plus `files`.
    fn package_folder(dir: &TempDir, name: &str, catalog: Value, files: &[(&str, Vec<u8>)]) -> std::path::PathBuf {
        let root = dir.join(name);
        let _ = std::fs::create_dir_all(&root);
        let _ = std::fs::write(root.join("catalog.json"), catalog.to_string());
        for (f, b) in files {
            let _ = std::fs::write(root.join(f), b);
        }
        root
    }

    /// `entry` with its licence and/or source taken off, so the package's top level must fill it.
    fn entry_without(id: &str, file: &str, licence: bool, source: bool) -> Value {
        let mut e = entry(id, file);
        if let Some(o) = e.as_object_mut() {
            if !licence {
                o.remove("licence");
            }
            if !source {
                o.remove("source");
            }
        }
        e
    }

    /// The package's top-level defaults reach a reload and survive an update install.
    #[test]
    fn installed_defaults_reach_an_update_and_a_reload() {
        let dir = TempDir::new("library-install-defaults-update");
        let user = dir.join("user-dir");
        let mut s = session(&user);
        let src = package_folder(
            &dir,
            "Fill",
            json!({"version": 1, "name": "Fill", "source": "https://example.org/fill", "licence": "CC-BY-4.0",
                   "items": [entry_without("pk:x", "x.glb", false, false), entry_without("pk:y", "y.glb", true, false)]}),
            &[("x.glb", glb([1.0, 1.0, 0.5])), ("y.glb", glb([0.8, 0.8, 0.5]))],
        );
        let r = run(&mut s, "library.install", json!({"path": src.to_string_lossy()}));
        assert_eq!(r["items"], json!(2), "{r}");
        assert_eq!(r["licenses"], json!({"CC-BY-4.0": 1, "CC0-1.0": 1}), "{r}");
        // Read back by a new session.
        let t = session(&user);
        let a = t.library.item("pk:x").cloned().unwrap_or_default();
        let b = t.library.item("pk:y").cloned().unwrap_or_default();
        assert_eq!(a.licence, "CC-BY-4.0");
        assert_eq!(a.source, "https://example.org/fill");
        assert!(a.redistributable);
        assert_eq!(b.licence, "CC0-1.0");
        assert_eq!(b.source, "https://example.org/fill");
        // An update install replaces the package and keeps the defaults.
        let src2 = package_folder(
            &dir,
            "Fill2",
            json!({"version": 1, "name": "Fill", "source": "https://example.org/fill", "licence": "CC-BY-4.0",
                   "items": [entry_without("pk:z", "z.glb", false, false)]}),
            &[("z.glb", glb([0.6, 0.6, 0.6]))],
        );
        let _ = src2;
        let root = dir.join("Fill");
        let _ = std::fs::write(
            root.join("catalog.json"),
            json!({"version": 1, "name": "Fill", "source": "https://example.org/fill", "licence": "CC-BY-4.0",
                   "items": [entry_without("pk:z", "z.glb", false, false)]})
            .to_string(),
        );
        let _ = std::fs::write(root.join("z.glb"), glb([0.6, 0.6, 0.6]));
        let r = run(&mut s, "library.install", json!({"path": root.to_string_lossy()}));
        assert_eq!(r["items"], json!(1), "{r}");
        let u = session(&user);
        let z = u.library.item("pk:z").cloned().unwrap_or_default();
        assert_eq!((z.licence.as_str(), z.source.as_str()), ("CC-BY-4.0", "https://example.org/fill"));
        assert!(u.library.item("pk:x").is_none(), "the old install is replaced");
    }

    /// Entries the installer refused stay out of a reload too; the good one keeps its defaults.
    #[test]
    fn installed_bad_entries_stay_out_after_a_reload() {
        let dir = TempDir::new("library-install-bad-entries");
        let user = dir.join("user-dir");
        let mut s = session(&user);
        let mut odd = entry("pk:odd", "odd.glb");
        odd["category"] = json!("Spaceships");
        let src = package_folder(
            &dir,
            "Guarded",
            json!({"version": 1, "name": "Guarded", "source": "https://example.org/guarded", "licence": "CC-BY-4.0",
                   "items": [entry_without("pk:good", "good.glb", false, false), odd, entry("pk:gone", "gone.glb")]}),
            &[("good.glb", glb([1.0, 1.0, 0.5]))],
        );
        let r = run(&mut s, "library.install", json!({"path": src.to_string_lossy()}));
        assert_eq!(r["items"], json!(1), "{r}");
        assert_eq!(r["licenses"], json!({"CC-BY-4.0": 1}), "{r}");
        let reasons: Vec<String> =
            r["skipped"].as_array().map(|a| a.iter().filter_map(|s| s["reason"].as_str().map(String::from)).collect()).unwrap_or_default();
        assert_eq!(reasons.len(), 2, "{r}");
        assert!(reasons.iter().any(|e| e.contains("Spaceships")), "{reasons:?}");
        assert!(reasons.iter().any(|e| e == "the file is not in the folder"), "{reasons:?}");
        let t = session(&user);
        assert!(t.library.item("pk:good").is_some());
        assert!(t.library.item("pk:gone").is_none());
        let good = t.library.item("pk:good").cloned().unwrap_or_default();
        assert_eq!((good.licence.as_str(), good.source.as_str()), ("CC-BY-4.0", "https://example.org/guarded"));
    }

    /// An empty top-level licence or source is not a default: each entry is refused for its own
    /// missing field, and nothing loads on a reload.
    #[test]
    fn installed_package_with_empty_top_level_defaults_is_refused_per_item() {
        let dir = TempDir::new("library-install-empty-defaults");
        let user = dir.join("user-dir");
        let mut s = session(&user);
        let src = package_folder(
            &dir,
            "Empty",
            json!({"version": 1, "name": "Empty", "source": "   ", "licence": "",
                   "items": [entry_without("pk:no-licence", "no-licence.glb", false, false),
                             entry_without("pk:no-source", "no-source.glb", true, false),
                             entry("pk:own", "own.glb")]}),
            &[("no-licence.glb", glb([1.0, 1.0, 0.5])), ("no-source.glb", glb([0.8, 0.8, 0.5])), ("own.glb", glb([0.6, 0.6, 0.6]))],
        );
        let r = run(&mut s, "library.install", json!({"path": src.to_string_lossy()}));
        assert_eq!(r["items"], json!(1), "{r}");
        assert_eq!(r["licenses"], json!({"CC0-1.0": 1}), "{r}");
        assert_eq!(
            r["skipped"],
            json!([
                {"file": "no-licence.glb", "reason": "no licence"},
                {"file": "no-source.glb", "reason": "no source"},
            ]),
            "{r}"
        );
        let t = session(&user);
        assert!(t.library.item("pk:own").is_some());
        assert!(t.library.item("pk:no-licence").is_none() && t.library.item("pk:no-source").is_none());
    }

    /// A package folder whose name needs sanitising installs under that name, and the name, the
    /// defaults and the licence counts all survive a reload.
    #[test]
    fn installed_sanitised_folder_name_survives_a_reload() {
        let dir = TempDir::new("library-install-sanitised");
        let user = dir.join("user-dir");
        let mut s = session(&user);
        let src = package_folder(
            &dir,
            "My Catalog!!",
            json!({"version": 1, "source": "https://example.org/mc", "licence": "CC-BY-4.0",
                   "items": [entry_without("mc:one", "one.glb", false, false)]}),
            &[("one.glb", glb([1.0, 1.0, 0.5]))],
        );
        let r = run(&mut s, "library.install", json!({"path": src.to_string_lossy()}));
        assert_eq!(r["catalog"], json!("installed:My-Catalog--"), "{r}");
        assert_eq!(r["items"], json!(1), "{r}");
        assert_eq!(r["licenses"], json!({"CC-BY-4.0": 1}), "{r}");
        assert_eq!(r["skipped"], json!([]), "{r}");
        assert!(user.join("installed").join("My-Catalog--").join("catalog.json").is_file());
        let mut t = session(&user);
        let listed = run(&mut t, "library", json!({}));
        let item = listed["items"].as_array().and_then(|a| a.iter().find(|i| i["id"] == json!("mc:one"))).cloned().unwrap_or_default();
        assert_eq!(
            (item["license"].clone(), item["source"].clone(), item["redistributable"].clone()),
            (json!("CC-BY-4.0"), json!("https://example.org/mc"), json!(true)),
            "{item}"
        );
        let pack =
            listed["catalogs"].as_array().and_then(|a| a.iter().find(|c| c["name"] == json!("installed:My-Catalog--"))).cloned().unwrap_or_default();
        assert_eq!((pack["items"].clone(), pack["licenses"].clone()), (json!(1), json!({"CC-BY-4.0": 1})), "{pack}");
    }

    /// A package of hostile entries takes nothing: an entry that is not an object, one with a size
    /// out of range and one with an absolute file path. Each is skipped with a reason, the reply
    /// counts no licence, and none of them loads on a reload.
    #[test]
    fn installed_package_of_hostile_entries_takes_nothing() {
        let dir = TempDir::new("library-install-hostile-entries");
        let user = dir.join("user-dir");
        let mut s = session(&user);
        let src = package_folder(
            &dir,
            "Hostile",
            json!({"version": 1, "name": "Hostile", "source": "https://example.org/hostile", "licence": "CC0-1.0",
                   "items": [5, "nope", [],
                             {"id": "h:odd", "name": "Odd", "category": "Spaceships", "source": "s", "licence": "CC0-1.0", "file": "odd.glb"},
                             {"id": "h:huge", "name": "Huge", "category": "Furniture", "source": "s", "licence": "CC0-1.0", "file": "huge.glb",
                              "size": [1.0, 1e300, 1.0]},
                             {"id": "h:abs", "name": "Abs", "category": "Furniture", "source": "s", "licence": "CC0-1.0", "file": "../hostile.glb"}]}),
            &[("odd.glb", glb([1.0, 1.0, 1.0])), ("huge.glb", glb([1.0, 1.0, 1.0]))],
        );
        let r = run(&mut s, "library.install", json!({"path": src.to_string_lossy()}));
        assert_eq!(r["items"], json!(0), "{r}");
        assert_eq!(r["licenses"], json!({}), "{r}");
        assert_eq!(r["skipped"].as_array().map(Vec::len), Some(6), "{r}");
        let t = session(&user);
        assert!(t.library.items().iter().all(|i| !i.catalog.starts_with("installed:Hostile")), "a refused entry loaded");
        assert!(t.library.item("h:odd").is_none() && t.library.item("h:huge").is_none() && t.library.item("h:abs").is_none());
    }

    #[test]
    fn install_copies_and_validates_the_normal_map() {
        let dir = TempDir::new("library-install-normal");
        let user = dir.join("user-dir");
        let mut s = session(&user);

        let mut good = entry("test-mat", "test-mat.png");
        good["category"] = json!("Materials");
        good["normalMap"] = json!("test-mat-normal.png");
        let image = cadcraft_doc::arch::ImageRgba { width: 64, height: 64, rgba: vec![255; 64 * 64 * 4], ..Default::default() };
        let normal = cadcraft_doc::arch::ImageRgba { width: 64, height: 64, rgba: vec![128; 64 * 64 * 4], ..Default::default() };
        let src = catalog_folder(
            &dir,
            "mat",
            json!([good]),
            &[
                ("test-mat.png", cadcraft_io::png::encode_rgba8(image.width, image.height, &image.rgba).unwrap()),
                ("test-mat-normal.png", cadcraft_io::png::encode_rgba8(normal.width, normal.height, &normal.rgba).unwrap()),
            ],
        );
        let r = run(&mut s, "library.install", json!({"path": src.to_string_lossy()}));
        assert_eq!(r["items"], json!(1));
        assert_eq!(r["skipped"], json!([]));
        let installed = user.join("installed").join("mat");
        assert!(installed.join("test-mat.png").is_file());
        assert!(installed.join("test-mat-normal.png").is_file());
        assert_eq!(
            s.library.normal_map_bytes("test-mat").unwrap().unwrap(),
            cadcraft_io::png::encode_rgba8(normal.width, normal.height, &normal.rgba).unwrap()
        );

        let bad = catalog_folder(
            &dir,
            "bad-mat",
            json!([{
                "id": "bad-mat",
                "name": "Bad Mat",
                "category": "Materials",
                "licence": "CC0-1.0",
                "source": "https://example.org",
                "author": "A. Maker",
                "file": "bad-mat.png",
                "normalMap": "../outside.png"
            }]),
            &[("bad-mat.png", cadcraft_io::png::encode_rgba8(8, 8, &vec![255; 8 * 8 * 4]).unwrap())],
        );
        let r = run(&mut s, "library.install", json!({"path": bad.to_string_lossy()}));
        assert_eq!(r["items"], json!(0));
        assert_eq!(r["skipped"].as_array().map(Vec::len), Some(1));
        assert!(r["skipped"][0]["reason"].as_str().unwrap().contains("normal map"));
    }

    #[test]
    fn install_skips_unlicensed_items() {
        let dir = TempDir::new("library-install-skip");
        let user = dir.join("user-dir");
        let mut s = session(&user);
        let mut unlicensed = entry("x:unlicensed", "unlicensed.glb");
        unlicensed["licence"] = json!("");
        let mut no_source = entry("x:nosource", "nosource.glb");
        if let Some(o) = no_source.as_object_mut() {
            o.remove("source");
        }
        let src = catalog_folder(
            &dir,
            "mixed",
            json!([
                entry("x:good", "good.glb"),
                unlicensed,
                no_source,
                entry("x:missing", "missing.glb"),
                entry("x:broken", "broken.glb"),
                entry("armchair", "dup.glb"),
                {"id": "x:nofile", "name": "No file", "category": "Furniture", "licence": "CC0-1.0", "source": "s"},
            ]),
            &[
                ("good.glb", glb([1.0, 1.0, 1.0])),
                ("unlicensed.glb", glb([1.0, 1.0, 1.0])),
                ("nosource.glb", glb([1.0, 1.0, 1.0])),
                ("broken.glb", b"not a glb at all".to_vec()),
                ("dup.glb", glb([1.0, 1.0, 1.0])),
            ],
        );
        let r = run(&mut s, "library.install", json!({"path": src.to_string_lossy()}));
        assert_eq!(r["catalog"], json!("installed:mixed"));
        assert_eq!(r["items"], json!(1));
        assert_eq!(
            r["skipped"],
            json!([
                {"file": "unlicensed.glb", "reason": "no licence"},
                {"file": "nosource.glb", "reason": "no source"},
                {"file": "missing.glb", "reason": "the file is not in the folder"},
                {"file": "broken.glb", "reason": "not a glTF binary file (no glTF header)"},
                {"file": "dup.glb", "reason": "the id `armchair` is already in the library"},
                {"file": "x:nofile", "reason": "no file"},
            ])
        );
        assert!(s.library.item("x:good").is_some());
        for id in ["x:unlicensed", "x:nosource", "x:missing", "x:broken", "x:nofile"] {
            assert!(s.library.item(id).is_none(), "{id} loaded");
        }
        assert_eq!(s.library.item("armchair").map(|i| i.catalog.as_str()), Some("sample"));
        // Only the accepted item's file is copied, and the copied catalog lists only it.
        let inst = user.join("installed").join("mixed");
        assert!(inst.join("good.glb").is_file() && !inst.join("unlicensed.glb").exists() && !inst.join("broken.glb").exists());
        let copied: Value = serde_json::from_slice(&std::fs::read(inst.join("catalog.json")).unwrap_or_default()).unwrap_or_default();
        assert_eq!(copied["items"].as_array().map(Vec::len), Some(1));
        // An unlicensed entry that reaches the folder anyway never loads.
        let _ = std::fs::write(
            inst.join("catalog.json"),
            json!({"version": 1, "items": [entry("x:good", "good.glb"), {
            "id": "x:sneaky", "name": "Sneaky", "category": "Furniture", "source": "s", "file": "good.glb"}]})
            .to_string(),
        );
        s.library.reload();
        assert!(s.library.item("x:good").is_some() && s.library.item("x:sneaky").is_none());
    }

    #[test]
    fn local_reads_glb_folders() {
        let dir = TempDir::new("library-local");
        let user = dir.join("user-dir");
        let root = dir.join("models");
        for (rel, bytes) in [
            ("Furniture/Chairs/chair-a.glb", glb([0.5, 0.5, 0.9])),
            ("Plants/fern.glb", glb([0.4, 0.4, 0.6])),
            ("Chairs/stool.glb", glb([0.4, 0.4, 0.7])),
            ("loose.GLB", glb([1.0, 2.0, 3.0])),
            ("bad.glb", b"junk".to_vec()),
            ("notes.txt", b"not a model".to_vec()),
        ] {
            let p = root.join(rel);
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(&root));
            let _ = std::fs::write(&p, bytes);
        }
        #[cfg(unix)]
        {
            let _ = std::os::unix::fs::symlink(root.join("Plants"), root.join("linked"));
            let _ = std::os::unix::fs::symlink(root.join("Plants/fern.glb"), root.join("fern-link.glb"));
        }
        let mut s = session(&user);
        let r = run(
            &mut s,
            "library.local",
            json!({"path": root.to_string_lossy(), "license": "CC-BY-4.0", "category": "Appliances and plumbing fixtures"}),
        );
        assert_eq!(r["catalog"], json!("local"));
        assert_eq!(r["items"], json!(4));
        assert_eq!(r["skipped"], json!([{"file": "bad.glb", "reason": "not a glTF binary file (no glTF header)"}]));
        let root = std::fs::canonicalize(&root).unwrap_or(root);
        let local: Vec<_> = s.library.items().iter().filter(|i| i.catalog == "local").cloned().collect();
        let summary: Vec<(String, String, String, String)> =
            local.iter().map(|i| (i.id.clone(), i.name.clone(), i.category.clone(), i.folder.clone())).collect();
        let row = |a: &str, b: &str, c: &str, d: &str| (a.to_string(), b.to_string(), c.to_string(), d.to_string());
        assert_eq!(
            summary,
            [
                row("local:Chairs/stool", "stool", "Appliances and plumbing fixtures", "Chairs"),
                row("local:Furniture/Chairs/chair-a", "chair-a", "Furniture", "Chairs"),
                row("local:Plants/fern", "fern", "Plants", "Plants"),
                row("local:loose", "loose", "Appliances and plumbing fixtures", ""),
            ]
        );
        let chair = s.library.item("local:Furniture/Chairs/chair-a").cloned().unwrap_or_default();
        assert_eq!(chair.licence, "CC-BY-4.0");
        assert_eq!(chair.source, root.join("Furniture").join("Chairs").join("chair-a.glb").to_string_lossy());
        assert_eq!(
            (chair.kind, chair.symbol_type.as_str(), chair.placement.as_deref(), chair.read_only),
            (ItemKind::Symbol, "", Some("floor"), true)
        );
        let size = chair.size.unwrap_or_default();
        assert!((size[0] - 0.5).abs() < 1e-6 && (size[1] - 0.5).abs() < 1e-6 && (size[2] - 0.9).abs() < 1e-6, "{size:?}");
        assert_eq!(s.library.symbol("local:loose").map(|m| m.triangles()).ok(), Some(12));
        // Remembered in state.json and read again by a new library.
        let state: Value = serde_json::from_slice(&std::fs::read(user.join("state.json")).unwrap_or_default()).unwrap_or_default();
        assert_eq!(state["local"], json!([{"path": root.to_string_lossy(), "licence": "CC-BY-4.0", "category": "Appliances and plumbing fixtures"}]));
        let t = session(&user);
        let again: Vec<_> = t.library.items().iter().filter(|i| i.catalog == "local").cloned().collect();
        assert_eq!(again, local);
        // Adding the same folder again replaces it (no duplicates).
        let r = run(&mut s, "library.local", json!({"path": root.to_string_lossy(), "license": "CC0-1.0"}));
        assert_eq!(r["items"], json!(4));
        assert_eq!(s.library.local_catalogs().len(), 1);
        assert_eq!(s.library.item("local:loose").map(|i| (i.category.as_str(), i.licence.as_str())), Some(("Furniture", "CC0-1.0")));
        // Not a folder, an unknown or the User category: refused.
        for bad in [
            json!({"path": dir.join("nowhere").to_string_lossy(), "license": "CC0-1.0"}),
            json!({"path": root.join("loose.GLB").to_string_lossy(), "license": "CC0-1.0"}),
            json!({"path": root.to_string_lossy(), "license": "CC0-1.0", "category": "Spaceships"}),
            json!({"path": root.to_string_lossy(), "license": "CC0-1.0", "category": "User catalog"}),
            json!({"license": "CC0-1.0"}),
        ] {
            assert!(s.execute("library.local", &bad).is_err(), "{bad}");
        }
    }

    /// A rug or a picture without a thickness lies on the floor and hangs on the wall.
    #[test]
    fn a_flat_model_is_placed_and_a_line_is_refused_by_name() {
        let dir = TempDir::new("library-flat");
        let root = dir.join("models");
        std::fs::create_dir_all(&root).unwrap();
        for (name, size) in [("rug", [2.0, 1.4, 0.0]), ("line", [2.0, 0.0, 0.0])] {
            std::fs::write(root.join(format!("{name}.glb")), crate::library::testing::glb(size)).unwrap();
        }
        let mut s = session(&dir.join("user-dir"));
        run(&mut s, "library.local", json!({"path": root.to_string_lossy(), "license": "CC0-1.0"}));
        let r = run(&mut s, "library.place", json!({"item": "local:rug", "at": [1, 1]}));
        let [w, d, h] = [0, 1, 2].map(|i| r["size"][i].as_f64().unwrap());
        assert!((w - 2.0).abs() < 1e-6 && (d - 1.4).abs() < 1e-6 && h > 0.0 && h < 0.01, "{r}");
        let scene = cadcraft_arch3d::Scene3d::build(&s.doc().unwrap().arch);
        let rug = scene.meshes.iter().find(|m| m.material.starts_with("sym:")).unwrap().bounds();
        assert!(rug.min[2] > 0.0 && f64::from(rug.max[2]) <= h + 1e-6, "above the floor: {rug:?}");
        let e = s.execute("library.place", &json!({"item": "local:line", "at": [1, 1]})).unwrap_err().to_string();
        assert!(e.contains("local:line") && e.contains("no depth and no height"), "{e}");
    }

    /// A folder's models are read once: not again for a new material, a second look at the folder or
    /// the next start of the program, but at once after a file has changed.
    #[test]
    fn a_local_folder_is_read_once_until_a_file_changes() {
        use crate::library::testing::{glb, reads};
        let dir = TempDir::new("library-local-once");
        let (user, root) = (dir.join("user-dir"), dir.join("models"));
        std::fs::create_dir_all(&root).unwrap();
        let (a, b, bad) = (glb([0.501, 0.4, 0.9]), glb([0.502, 0.4, 0.9]), b"no model of ours".to_vec());
        for (name, bytes) in [("a.glb", &a), ("b.glb", &b), ("bad.glb", &bad)] {
            std::fs::write(root.join(name), bytes).unwrap();
        }
        let settle = || std::thread::sleep(std::time::Duration::from_millis(40));
        settle();
        let mut s = session(&user);
        let local = json!({"path": root.to_string_lossy(), "license": "CC0-1.0"});
        let r = run(&mut s, "library.local", local.clone());
        assert_eq!((r["items"].as_u64(), r["skipped"].as_array().map(Vec::len)), (Some(2), Some(1)), "{r}");
        for name in ["One", "Two"] {
            run(&mut s, "material.new", json!({"name": name, "color": "#112233"}));
        }
        assert_eq!(run(&mut s, "library.local", local.clone()), r, "a file that cannot be read is still named");
        assert_eq!((reads(&a), reads(&b), reads(&bad)), (1, 1, 1));
        // The model itself is read when it is placed, and stays read when the catalogs are read again.
        run(&mut s, "library.place", json!({"item": "local:a", "at": [0, 0]}));
        run(&mut s, "material.new", json!({"name": "Three", "color": "#112233"}));
        run(&mut s, "library.place", json!({"item": "local:a", "at": [2, 0]}));
        assert_eq!((reads(&a), reads(&b)), (2, 1));
        // Another start of the program.
        let next = session(&user);
        assert_eq!(next.library.item("local:b").and_then(|i| i.size), Some([0.502, 0.4, 0.9].map(|v: f32| f64::from(v / 2.0) * 2.0)));
        assert_eq!((reads(&a), reads(&b), reads(&bad)), (2, 1, 1));
        // A file of the same length with its old time put back is still another file.
        let changed = glb([0.777, 0.4, 0.9]);
        let time = std::fs::metadata(root.join("a.glb")).unwrap().modified().unwrap();
        std::fs::write(root.join("a.glb"), &changed).unwrap();
        #[cfg(unix)]
        std::fs::File::options().write(true).open(root.join("a.glb")).unwrap().set_modified(time).unwrap();
        #[cfg(not(unix))]
        let _ = time;
        run(&mut s, "library.place", json!({"item": "local:a", "at": [4, 0]}));
        let placed = |s: &Session| s.doc().unwrap().arch.furnishings.last().unwrap().symbol.clone();
        assert_eq!(placed(&s), cadcraft_doc::arch::fnv1a64_hex(&changed), "placed as it is now");
        run(&mut s, "material.new", json!({"name": "Four", "color": "#112233"}));
        let width = s.library.item("local:a").and_then(|i| i.size).unwrap()[0];
        assert!((width - 0.777).abs() < 1e-6, "{width}");
        assert_eq!((reads(&a), reads(&b)), (2, 1));
        // A removed file is gone, and an index of nonsense is no index.
        std::fs::remove_file(root.join("b.glb")).unwrap();
        std::fs::write(user.join("local-files.json"), b"{\"made_by\": 7").unwrap();
        let last = session(&user);
        assert!(last.library.item("local:b").is_none() && last.library.item("local:a").is_some());
    }

    /// A model saved again with other proportions is placed as large as it is now, by itself, as a copy and in place
    /// of another; a size given in the call still counts.
    #[test]
    fn a_changed_model_is_placed_in_its_new_size() {
        let dir = TempDir::new("library-local-resized");
        let root = dir.join("models");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.glb"), glb([0.9, 0.625, 0.914])).unwrap();
        std::fs::write(root.join("b.glb"), glb([0.4, 0.4, 0.4])).unwrap();
        let mut s = session(&dir.join("user-dir"));
        run(&mut s, "library.local", json!({"path": root.to_string_lossy(), "license": "CC0-1.0"}));
        let near = |v: &Value, want: [f64; 3]| (0..3).all(|k| (v[k].as_f64().unwrap() - want[k]).abs() < 1e-6);
        let r = run(&mut s, "library.place", json!({"item": "local:a", "at": [0, 0]}));
        assert!(near(&r["size"], [0.9, 0.625, 0.914]), "{r}");
        run(&mut s, "library.place", json!({"item": "local:b", "at": [6, 0]}));
        let changed = |to: [f64; 3]| {
            std::fs::write(root.join("a.glb"), glb(to)).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(40));
        };
        changed([0.5, 0.6, 2.134]);
        let r = run(&mut s, "library.place", json!({"item": "local:a", "at": [2, 0]}));
        assert!(near(&r["size"], [0.5, 0.6, 2.134]), "{r}");
        assert!(near(&json!(s.library.item("local:a").unwrap().size.unwrap()), [0.5, 0.6, 2.134]), "the library shows it too");
        let r = run(&mut s, "library.place", json!({"item": "local:a", "at": [4, 0], "size": [1.0, 1.0, 1.0]}));
        assert!(near(&r["size"], [1.0, 1.0, 1.0]), "{r}");
        changed([0.7, 0.3, 1.5]);
        run(&mut s, "paint.object", json!({"item": "local:a", "target": "furnishing/f1/0", "scope": "component"}));
        let swapped = s.doc().unwrap().arch.furnishings[1].size;
        assert!(near(&json!(swapped), [0.7, 0.3, 1.5]), "{swapped:?}");
    }

    /// What a folder was added with counts after a reload and the next start of the program too: above all that its
    /// models may not be passed on.
    #[test]
    fn a_local_folder_keeps_its_options() {
        let dir = TempDir::new("library-local-options");
        let (user, root) = (dir.join("user-dir"), dir.join("models"));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        for (name, size) in [("a.glb", [0.5, 0.4, 0.9]), ("sub/a-again.glb", [0.5, 0.4, 0.9]), ("sub/b.glb", [0.6, 0.4, 0.9])] {
            std::fs::write(root.join(name), glb(size)).unwrap();
        }
        let mut s = session(&user);
        let options = json!({
            "path": root.to_string_lossy(), "license": "CC0-1.0", "category": "Appliances and plumbing fixtures", "folder": "Mine",
            "symbolType": "lamp", "placement": "ceiling", "dedupe": true, "noRedistribution": true,
        });
        run(&mut s, "library.local", options);
        let local = |s: &Session| s.library.items().iter().filter(|i| i.catalog == "local").cloned().collect::<Vec<_>>();
        let first = local(&s);
        let seen = |i: &cadcraft_arch::library::ItemRecord| {
            (i.folder.clone(), i.symbol_type.clone(), i.placement.clone().unwrap_or_default(), i.redistributable)
        };
        let want = ("Mine".to_string(), "lamp".to_string(), "ceiling".to_string(), false);
        assert_eq!(first.iter().map(seen).collect::<Vec<_>>(), [want.clone(), want]);
        // Making a material reads the catalogs again.
        run(&mut s, "material.new", json!({"name": "One", "color": "#112233"}));
        assert_eq!(local(&s), first);
        assert_eq!(local(&session(&user)), first);
        // A state written before there were options, and one with a flag nobody can read.
        let path = user.join("state.json");
        let write = |more: &str| {
            let root = std::fs::canonicalize(&root).unwrap();
            let entry = format!("{{\"path\": {}, \"licence\": \"CC0-1.0\", \"category\": \"Furniture\"{more}}}", json!(root.to_string_lossy()));
            std::fs::write(&path, format!("{{\"tags\": {{}}, \"filters\": [], \"local\": [{entry}]}}")).unwrap();
        };
        write("");
        let old = local(&session(&user));
        assert_eq!(old.len(), 3, "no option, no deduplication");
        assert!(old.iter().all(|i| i.redistributable && i.placement.as_deref() == Some("floor") && i.symbol_type.is_empty()));
        write(", \"placement\": \"orbit\", \"noRedistribution\": \"yes\"");
        let odd = local(&session(&user));
        assert!(odd.len() == 3 && odd.iter().all(|i| !i.redistributable && i.placement.as_deref() == Some("floor")), "{odd:?}");
    }

    /// A ceiling panel without a thickness hangs under the ceiling, where it can be seen from the room, and stays
    /// there when the ceiling changes.
    #[test]
    fn a_flat_model_on_the_ceiling_is_seen() {
        let dir = TempDir::new("library-flat-ceiling");
        let root = dir.join("models");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("rose.glb"), glb([0.8, 0.8, 0.0])).unwrap();
        let mut s = session(&dir.join("user-dir"));
        run(&mut s, "wall", json!({"points": [[0, 0], [5, 0], [5, 4], [0, 4], [0, 0]], "height": 2.4}));
        run(&mut s, "roomdetect", json!({}));
        run(&mut s, "library.local", json!({"path": root.to_string_lossy(), "license": "CC0-1.0", "placement": "ceiling"}));
        run(&mut s, "library.place", json!({"item": "local:rose", "at": [2, 2]}));
        let gap = |s: &Session| {
            let scene = cadcraft_arch3d::Scene3d::build(&s.doc().unwrap().arch);
            let of = |name: &str| scene.meshes.iter().find(|m| m.material.starts_with(name)).unwrap().bounds();
            f64::from(of("ceiling").min[2]) - f64::from(of("sym:").max[2])
        };
        assert!((0.0005..0.01).contains(&gap(&s)), "{}", gap(&s));
        for change in [json!({"id": "r0", "ceilingHeight": 2.2}), json!({"id": "r0", "ceilingStack": "suspended"})] {
            run(&mut s, "room.edit", change.clone());
            assert!((0.0005..0.01).contains(&gap(&s)), "{change}: {}", gap(&s));
        }
    }

    #[test]
    fn local_takes_skies_and_names_what_it_leaves_in_a_folder_of_backdrops() {
        let dir = TempDir::new("library-local-skies");
        let root = dir.join("skies");
        std::fs::create_dir_all(&root).unwrap();
        let mut hdr = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 4\n".to_vec();
        hdr.extend([128u8, 128, 128, 129].repeat(8));
        for (name, bytes) in [("noon.hdr", hdr.clone()), ("dusk.HDR", hdr), ("bad.hdr", b"junk".to_vec()), ("read me.txt", b"text".to_vec())] {
            std::fs::write(root.join(name), bytes).unwrap();
        }
        let mut s = session(&dir.join("user-dir"));
        let r = run(&mut s, "library.local", json!({"path": root.to_string_lossy(), "license": "CC0-1.0", "category": "Backdrops"}));
        assert_eq!(r["items"], json!(2));
        assert_eq!(
            r["skipped"],
            json!([{"file": "read me.txt", "reason": "not a .hdr or .glb file"}, {"file": "bad.hdr", "reason": "bad HDR magic"}])
        );
        let noon = s.library.item("local:noon").cloned().unwrap();
        assert_eq!((noon.kind, noon.category.as_str(), noon.symbol_type.as_str()), (ItemKind::Backdrop, "Backdrops", "backdrop"));
        // It is a backdrop like the bundled one, by its command and from the library.
        run(&mut s, "backdrop", json!({"kind": "hdri", "item": "local:noon"}));
        run(&mut s, "library.place", json!({"item": "local:dusk", "at": [0, 0]}));
        assert!(s.doc().unwrap().arch.hdr_images.contains_key("local:dusk"));
        // Among models a text is no surprise, and a sky is still a backdrop.
        let r = run(&mut s, "library.local", json!({"path": root.to_string_lossy(), "license": "CC0-1.0", "category": "Plants"}));
        assert_eq!((r["items"].clone(), r["skipped"].as_array().unwrap().len()), (json!(2), 1));
        assert_eq!(s.library.item("local:noon").unwrap().category, "Backdrops");
    }

    #[test]
    fn local_folder_files_into_the_given_category_and_folder() {
        let dir = TempDir::new("library-local-folder");
        let user = dir.join("user-dir");
        let root = dir.join("models");
        let path = root.join("Furniture").join("Chairs").join("chair.glb");
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = std::fs::write(&path, glb([0.5, 0.5, 0.9]));
        let mut s = session(&user);
        let r =
            run(&mut s, "library.local", json!({"path": root.to_string_lossy(), "license": "CC0-1.0", "category": "Plants", "folder": "Kitchen"}));
        assert_eq!(r["items"], json!(1));
        let item = s.library.item("local:Furniture/Chairs/chair").unwrap();
        assert_eq!(item.category, "Furniture");
        assert_eq!(item.folder, "Kitchen");
        assert_eq!(item.symbol_type, "");
    }

    #[test]
    fn local_dedupe_keeps_one_of_identical_files() {
        let dir = TempDir::new("library-local-dedupe");
        let user = dir.join("user-dir");
        let root = dir.join("models");
        let _ = std::fs::create_dir_all(&root);
        let bytes = glb([0.5, 0.5, 0.9]);
        std::fs::write(root.join("a.glb"), &bytes).unwrap();
        std::fs::write(root.join("b.glb"), &bytes).unwrap();
        let mut s = session(&user);
        let r = run(&mut s, "library.local", json!({"path": root.to_string_lossy(), "license": "CC0-1.0", "dedupe": true}));
        assert_eq!(r["items"], json!(1));
        assert_eq!(r["skipped"][0]["reason"], json!("duplicate of a.glb"));
        assert!(s.library.item("local:a").is_some());
        assert!(s.library.item("local:b").is_none());
    }

    #[test]
    fn local_no_redistribution_marks_its_items() {
        let dir = TempDir::new("library-local-noredist");
        let user = dir.join("user-dir");
        let root = dir.join("models");
        let _ = std::fs::create_dir_all(&root);
        std::fs::write(root.join("chair.glb"), glb([0.5, 0.5, 0.9])).unwrap();
        let mut s = session(&user);
        let _ = run(&mut s, "library.local", json!({"path": root.to_string_lossy(), "license": "CC0-1.0", "noRedistribution": true}));
        let item = s.library.item("local:chair").unwrap();
        assert!(!item.redistributable);
    }

    #[test]
    fn local_user_category_is_refused() {
        let dir = TempDir::new("library-local-user");
        let user = dir.join("user-dir");
        let root = dir.join("models");
        let _ = std::fs::create_dir_all(&root);
        std::fs::write(root.join("chair.glb"), glb([0.5, 0.5, 0.9])).unwrap();
        let mut s = session(&user);
        let e = s.execute("library.local", &json!({"path": root.to_string_lossy(), "license": "CC0-1.0", "category": "User catalog"}));
        assert!(e.is_err());
        let msg = e.unwrap_err().to_string();
        assert!(msg.contains("User catalog"));
    }

    #[test]
    fn two_local_folders_are_both_listed() {
        let dir = TempDir::new("library-local-two");
        let user = dir.join("user-dir");
        let root1 = dir.join("one");
        let root2 = dir.join("two");
        let _ = std::fs::create_dir_all(&root1);
        let _ = std::fs::create_dir_all(&root2);
        std::fs::write(root1.join("chair.glb"), glb([0.5, 0.5, 0.9])).unwrap();
        std::fs::write(root2.join("chair.glb"), glb([0.6, 0.6, 0.9])).unwrap();
        let mut s = session(&user);
        run(&mut s, "library.local", json!({"path": root1.to_string_lossy(), "license": "CC0-1.0"}));
        run(&mut s, "library.local", json!({"path": root2.to_string_lossy(), "license": "CC0-1.0"}));
        assert_eq!(s.library.local_catalogs().len(), 2);
        assert!(s.library.item("local:chair").is_some());
        assert!(s.library.item("local:chair-2").is_some());
    }

    #[test]
    fn local_pull_is_a_cabinet_pull() {
        let dir = TempDir::new("library-local-pull");
        let user = dir.join("user-dir");
        let root = dir.join("models");
        let _ = std::fs::create_dir_all(&root);
        std::fs::write(root.join("pull.glb"), glb([0.1, 0.02, 0.02])).unwrap();
        let mut s = session(&user);
        let r = run(&mut s, "library.local", json!({"path": root.to_string_lossy(), "license": "CC0-1.0", "symbolType": "pull"}));
        assert_eq!(r["items"], json!(1));
        let item = s.library.item("local:pull").unwrap();
        assert_eq!(item.symbol_type, "pull");
        assert_eq!(item.folder, "Pulls");
    }

    #[test]
    fn local_invalid_placement_refused() {
        let dir = TempDir::new("library-local-placement");
        let user = dir.join("user-dir");
        let root = dir.join("models");
        let _ = std::fs::create_dir_all(&root);
        std::fs::write(root.join("chair.glb"), glb([0.5, 0.5, 0.9])).unwrap();
        let mut s = session(&user);
        let path = root.to_string_lossy().into_owned();

        // Invalid placement
        let e = s.execute("library.local", &json!({"path": path, "license": "CC0-1.0", "placement": "orbit"}));
        assert!(e.is_err(), "invalid placement accepted");
        let msg = e.unwrap_err().to_string();
        assert!(msg.contains("placement"), "{msg}");

        // Valid placements
        for p in ["floor", "wall", "ceiling", "counter", "in-cabinet"] {
            let r = s.execute("library.local", &json!({"path": path, "license": "CC0-1.0", "placement": p}));
            assert!(r.is_ok(), "valid placement {p} refused: {r:?}");
        }
    }

    #[test]
    fn local_folder_category_override() {
        let dir = TempDir::new("library-local-folder-cat");
        let user = dir.join("user-dir");
        let root = dir.join("models");
        // Create a folder named "Plants" inside the root
        let plants_dir = root.join("Plants");
        let _ = std::fs::create_dir_all(&plants_dir);
        std::fs::write(plants_dir.join("fern.glb"), glb([0.4, 0.4, 0.6])).unwrap();

        let mut s = session(&user);
        // Pass category "Furniture", but the folder is "Plants"
        let r = run(&mut s, "library.local", json!({"path": root.to_string_lossy(), "license": "CC0-1.0", "category": "Furniture"}));
        assert_eq!(r["items"], json!(1));

        let item = s.library.item("local:Plants/fern").unwrap();
        // The first folder "Plants" should win over the param "Furniture"
        assert_eq!(item.category, "Plants", "folder name should override category param");
    }

    #[test]
    fn local_symbol_type_pull_places() {
        let dir = TempDir::new("library-local-pull-place");
        let user = dir.join("user-dir");
        let root = dir.join("models");
        let _ = std::fs::create_dir_all(&root);
        std::fs::write(root.join("pull.glb"), glb([0.1, 0.02, 0.02])).unwrap();

        let mut s = session(&user);
        run(&mut s, "library.local", json!({"path": root.to_string_lossy(), "license": "CC0-1.0", "symbolType": "pull"}));

        // Place a cabinet to attach the pull to
        run(&mut s, "wall", json!({"points": [[0.0, 0.0], [5.0, 0.0]]}));
        run(&mut s, "cabinet", json!({"kind": "base", "at": [1.0, 1.0]}));

        // Place the pull
        let r = s.execute("library.place", &json!({"item": "local:pull", "at": [1.0, 1.0]}));
        assert!(r.is_ok(), "placing a local pull failed: {r:?}");
    }

    #[test]
    fn local_needs_a_licence() {
        let dir = TempDir::new("library-local-licence");
        let user = dir.join("user-dir");
        let root = dir.join("models");
        let _ = std::fs::create_dir_all(&root);
        let _ = std::fs::write(root.join("chair.glb"), glb([0.5, 0.5, 0.9]));
        let mut s = session(&user);
        let path = root.to_string_lossy().into_owned();
        for bad in [
            json!({"path": path}),
            json!({"path": path, "license": ""}),
            json!({"path": path, "license": "   "}),
            json!({"path": path, "license": 0}),
            json!({"path": path, "license": null}),
        ] {
            let e = s.execute("library.local", &bad).err().map(|e| e.to_string()).unwrap_or_default();
            assert!(e.contains("needs a license"), "{bad}: {e}");
        }
        assert!(s.library.items().iter().all(|i| i.catalog != "local"), "nothing was added");
        assert!(s.library.local_catalogs().is_empty());
        assert!(!user.join("state.json").exists(), "nothing was remembered");
        assert!(s.execute("library.local", &json!({"path": path, "license": "CC0-1.0"})).is_ok());
        assert!(s.library.item("local:chair").is_some());
    }

    #[test]
    fn library_item_and_hostile_params() {
        let dir = TempDir::new("library-item");
        let mut s = session(&dir);
        let r = run(&mut s, "library.item", json!({"item": "fixture:sink"}));
        assert_eq!(r["item"]["name"], json!("Sink"));
        assert_eq!(r["item"]["folder"], json!("Parametric"));
        assert_eq!(r["item"]["readOnly"], json!(true));
        for bad in [json!({}), json!({"item": "nope"}), json!({"item": 3}), json!([])] {
            assert!(s.execute("library.item", &bad).is_err(), "{bad}");
        }
        // The commands run without a drawing (the Start tab) and change no drawing.
        let mut e = Session::empty();
        assert!(e.execute("library", &json!({"text": "door"})).is_ok());
        assert!(e.execute("library", &json!({"for": "wall/w0/left"})).is_err());
        let before = s.doc().map(|d| d.arch_revision).ok();
        run(&mut s, "library", json!({}));
        assert_eq!(s.doc().map(|d| d.arch_revision).ok(), before);
    }
}
