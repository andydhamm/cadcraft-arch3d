//! The catalogs a drawing needs: `library.packs` lists them, `library.pack` adds or changes an entry,
//! `library.pack.delete` takes one off the list ([`crate::library::packs`]).
//!
//! None of these commands downloads anything, and none has a parameter that would allow it. A person says yes in the
//! window or with a flag of the command line program.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{MAX_PACKS, PackItem, PlanPack};
use serde_json::{Map, Value, json};

use crate::cmd::{CommandSpec, bad};
use crate::library::packs::{PackState, PackStatus, pack_status, private_items, settle_kept};
use crate::{Result, Session};

const LIST: &str = "library.packs";
const SET: &str = "library.pack";
const DELETE: &str = "library.pack.delete";

/// How somebody gets a missing package, for a reply no window goes with.
pub const HOW_TO_GET: &str = "a person can download them: open the drawing in CADCraft and press Download, or run `cadcraft-cli packs FILE --download`. Commands and agents cannot start a download";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(LIST, "Catalog List", run_list).menu(&["Architecture", "Library", "Catalogs of This Drawing", "Catalog List"]).noundo(),
        CommandSpec::new(SET, "Edit Catalog Entry", run_set).menu(&["Architecture", "Library", "Catalogs of This Drawing", "Edit Catalog Entry"]),
        CommandSpec::new(DELETE, "Delete Catalog Entry", run_delete).menu(&[
            "Architecture",
            "Library",
            "Catalogs of This Drawing",
            "Delete Catalog Entry",
        ]),
    ]
}

/// An entry as `library.pack` takes it, so that a reply pasted into a script lists the same package.
fn entry_json(p: &PlanPack) -> Value {
    let mut v = serde_json::to_value(p).unwrap_or_default();
    // A checksum and a size that are not there are said by `problem`.
    if let Some(o) = v.as_object_mut() {
        o.retain(|_, v| v.as_str() != Some("") && v.as_u64() != Some(0));
    }
    v
}

/// A listed package with its state.
pub(crate) fn status_json(st: &PackStatus) -> Value {
    let mut v = json!({ "pack": entry_json(&st.pack), "state": st.state.name(), "used": st.used, "standIns": st.stand_ins });
    match st.pack.check() {
        Ok(address) => v["host"] = json!(address.host()),
        Err(problem) => v["problem"] = json!(problem),
    }
    if let (PackState::Other, Some(other)) = (st.state, &st.installed) {
        v["installedFrom"] = json!(other.address);
        v["installedVersion"] = json!(other.version);
    }
    if st.from_folder {
        v["fromFolder"] = json!(true);
    }
    if let Some(version) = st.other_version() {
        v["installedVersion"] = json!(version);
    }
    if !st.in_the_way.is_empty() {
        v["inTheWay"] = json!(st.in_the_way);
    }
    if !st.kept.is_empty() {
        v["kept"] = json!(st.kept);
    }
    v
}

/// `library.packs {}`.
fn run_list(s: &mut Session, _: &Value) -> Result<Value> {
    s.library.sync_io();
    let arch = &s.doc()?.arch;
    let list = pack_status(arch, &s.library);
    let private: Vec<Value> = private_items(arch, &s.library).iter().map(|p| json!({ "catalog": p.catalog, "items": p.items })).collect();
    let mut out = json!({ "packs": list.iter().map(status_json).collect::<Vec<_>>() });
    if list.iter().any(PackStatus::is_missing) {
        out["howToGet"] = json!(HOW_TO_GET);
    }
    if !private.is_empty() {
        out["private"] = json!(private);
        out["privateNote"] = json!(
            "these items come from your own folders or from catalogs without an address: they are saved in the drawing, but nobody else can download them"
        );
    }
    Ok(out)
}

fn given<'a>(m: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    m.get(key).filter(|v| !v.is_null())
}

fn text(cmd: &str, m: &Map<String, Value>, key: &str) -> Result<Option<String>> {
    match given(m, key) {
        None => Ok(None),
        Some(Value::String(t)) => Ok(Some(t.clone())),
        Some(_) => Err(bad(cmd, format!("`{key}` must be a string"))),
    }
}

/// `entry` with the fields of a call: `address`, `bytes`, `sha256`, `version` and `license`.
pub(crate) fn with_source(cmd: &str, m: &Map<String, Value>, mut entry: PlanPack) -> Result<PlanPack> {
    let bytes = match given(m, "bytes") {
        None => entry.bytes,
        Some(v) => v.as_u64().ok_or_else(|| bad(cmd, "`bytes` must be the size of the file, a whole number"))?,
    };
    entry.bytes = bytes;
    for (key, field) in
        [("address", &mut entry.address), ("sha256", &mut entry.sha256), ("version", &mut entry.version), ("license", &mut entry.license)]
    {
        if let Some(t) = text(cmd, m, key)? {
            *field = t;
        }
    }
    entry.sha256.make_ascii_lowercase();
    Ok(entry)
}

/// `library.pack {name, address?, bytes?, sha256?, version?, license?, leaveOut?, items?}`: what is left out stays as it
/// is listed, else as the installed catalog of that name says.
fn run_set(s: &mut Session, p: &Value) -> Result<Value> {
    let empty = Map::new();
    let m = p.as_object().unwrap_or(&empty);
    let name = text(SET, m, "name")?.ok_or_else(|| bad(SET, "`name` is required"))?;
    s.library.sync_io();
    let listed = s.doc()?.arch.pack(&name).cloned();
    let start = listed.or_else(|| s.library.pack_origin(&name).cloned()).unwrap_or_else(|| PlanPack { name: name.clone(), ..Default::default() });
    let mut entry = with_source(SET, m, start)?;
    match given(m, "leaveOut") {
        None => {}
        Some(Value::Bool(b)) => entry.leave_out = *b,
        Some(_) => return Err(bad(SET, "`leaveOut` must be true or false")),
    }
    if let Some(items) = given(m, "items") {
        let items: BTreeMap<String, PackItem> = serde_json::from_value(items.clone()).map_err(|e| bad(SET, format!("`items`: {e}")))?;
        entry.items.extend(items);
    }
    entry.check().map_err(|e| bad(SET, e))?;
    // Another package than before may lack what the drawing has from the old one: that stays in the drawing.
    if s.doc()?.arch.pack(&name).is_some_and(|old| !old.same_bytes(&entry)) {
        settle_kept(&s.library, &mut entry);
    }
    let place = s.doc()?.arch.packs.iter().position(|p| p.name == name);
    if place.is_none() && s.doc()?.arch.packs.len() >= MAX_PACKS {
        return Err(bad(SET, format!("a drawing lists at most {MAX_PACKS} catalogs")));
    }
    let packs = &mut s.doc_mut()?.arch.packs;
    match place.and_then(|i| packs.get_mut(i)) {
        Some(p) => *p = entry,
        None => packs.push(entry),
    }
    let st = pack_status(&s.doc()?.arch, &s.library).into_iter().find(|p| p.pack.name == name);
    let mut out = st.as_ref().map(status_json).unwrap_or_default();
    if st.is_some_and(|p| p.is_missing()) {
        out["howToGet"] = json!(HOW_TO_GET);
    }
    Ok(out)
}

/// `library.pack.delete {name}`.
fn run_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let name = p.get("name").and_then(Value::as_str).ok_or_else(|| bad(DELETE, "`name` is required"))?;
    if s.doc()?.arch.pack(name).is_none() {
        return Err(bad(DELETE, format!("the drawing lists no catalog `{}`", name.chars().take(64).collect::<String>())));
    }
    s.doc_mut()?.arch.packs.retain(|p| p.name != name);
    Ok(json!({ "deleted": name }))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use cadcraft_doc::arch::PlanPack;
    use serde_json::{Value, json};

    use crate::Session;
    use crate::library::packs::{LOCAL_NOTE, fill_stand_ins, missing_in_script, pack_status};
    use crate::library::testing::{glb, run, session};
    use crate::temp_dir::TempDir;

    const ADDRESS: &str = "https://packs.example.com/garden-set.zip";

    fn source() -> Value {
        json!({"address": ADDRESS, "bytes": 1234, "sha256": "ab".repeat(32), "version": "1.2", "license": "CC0-1.0"})
    }

    /// A folder with a bench, a lamp, a material and a picture for a backdrop.
    fn garden(dir: &TempDir) -> String {
        let root = dir.join("garden-set");
        std::fs::create_dir_all(&root).unwrap();
        let item = |id: &str, category: &str, symbol_type: &str, file: &str| json!({"id": id, "name": format!("The {id}"), "category": category, "symbolType": symbol_type, "file": file, "licence": "CC0-1.0", "source": "own work"});
        let mut lamp = item("g:lamp", "Furniture", "light", "lamp.glb");
        lamp["light"] = json!({"kind": "point", "lumens": 700, "kelvin": 3000});
        let items = [
            item("g:bench", "Furniture", "chair", "bench.glb"),
            lamp,
            item("g:slate", "Materials", "", "slate.png"),
            item("g:sky", "Backdrops", "", "sky.png"),
        ];
        std::fs::write(root.join("catalog.json"), json!({"version": 1, "name": "garden-set", "items": items}).to_string()).unwrap();
        std::fs::write(root.join("bench.glb"), glb([1.6, 0.5, 0.8])).unwrap();
        std::fs::write(root.join("lamp.glb"), glb([0.3, 0.3, 1.5])).unwrap();
        let png = cadcraft_io::png::encode_rgba8(2, 2, &[90, 100, 110, 255].repeat(4)).unwrap();
        std::fs::write(root.join("slate.png"), &png).unwrap();
        std::fs::write(root.join("sky.png"), &png).unwrap();
        root.to_string_lossy().into_owned()
    }

    fn installed(dir: &TempDir) -> Session {
        let mut s = session(&dir.join("mine"));
        let mut p = source();
        p["path"] = json!(garden(dir));
        run(&mut s, "library.install", p);
        room(&mut s);
        s
    }

    fn room(s: &mut Session) {
        run(s, "wall", json!({"points": [[0, 0], [6, 0], [6, 5], [0, 5]], "closed": true, "thickness": 0.2}));
    }

    fn furnish(s: &mut Session) {
        run(s, "library.place", json!({"item": "g:bench", "at": [2, 2]}));
        run(s, "library.place", json!({"item": "g:bench", "at": [4, 2], "rotation": 90}));
        run(s, "library.place", json!({"item": "g:lamp", "at": [3, 3]}));
        run(s, "paint.material", json!({"material": "g:slate", "target": "wall/w0/left", "scope": "component"}));
        run(s, "backdrop", json!({"kind": "image", "item": "g:sky"}));
    }

    fn packs(s: &Session) -> Vec<PlanPack> {
        s.doc().unwrap().arch.packs.clone()
    }

    /// The drawing of `s` through a DXF into a session whose library is `dir`.
    fn reopened(s: &Session, dir: &Path) -> Session {
        let bytes = cadcraft_io::write(s.doc().unwrap(), "x.dxf").unwrap();
        let mut t = session(dir);
        t.open_drawing(cadcraft_io::read(&bytes, "x.dxf").unwrap(), "x.dxf", None);
        t
    }

    #[test]
    fn the_list_fills_itself_and_forgets_what_nothing_uses() {
        let dir = TempDir::new("packs-list");
        let mut s = installed(&dir);
        assert!(packs(&s).is_empty());
        let spec = s.library.material_spec("g:slate").expect("an installed material has a spec, as a stock one has");
        assert_eq!(spec.texture.as_deref(), Some("g:slate"));
        furnish(&mut s);
        let list = packs(&s);
        assert_eq!((list.len(), list[0].name.as_str(), list[0].address.as_str(), list[0].bytes), (1, "garden-set", ADDRESS, 1234));
        let ids: Vec<&str> = list[0].items.keys().map(String::as_str).collect();
        assert_eq!(ids, ["g:bench", "g:lamp", "g:sky", "g:slate"]);
        assert_eq!(list[0].items["g:bench"].size.map(|v| v.map(|v| (v * 100.0).round())), Some([160.0, 50.0, 80.0]));
        assert_eq!(list[0].items["g:slate"].color, "#5a646e");

        let r = run(&mut s, "library.packs", json!({}));
        assert_eq!((&r["packs"][0]["state"], &r["packs"][0]["used"], &r["packs"][0]["standIns"]), (&json!("installed"), &json!(5), &json!(0)));
        assert!(r.get("howToGet").is_none());

        run(&mut s, "furnishing.delete", json!({"id": "f2"}));
        assert!(!packs(&s)[0].items.contains_key("g:lamp"));
        run(&mut s, "furnishing.delete", json!({"id": "f1"}));
        assert!(packs(&s)[0].items.contains_key("g:bench"), "the other bench needs it");
        run(&mut s, "furnishing.delete", json!({"id": "f0"}));
        run(&mut s, "backdrop", json!({"kind": "none"}));
        run(&mut s, "paint.material", json!({"material": "#ffffff", "target": "wall/w0/left", "scope": "component"}));
        assert!(packs(&s).is_empty());
        s.undo().unwrap();
        assert_eq!(packs(&s).len(), 1, "undo brings the entry back with the paint");
    }

    #[test]
    fn a_folder_of_this_machine_is_never_listed_as_an_address() {
        let dir = TempDir::new("packs-private");
        let mut s = session(&dir.join("mine"));
        let folder = garden(&dir);
        run(&mut s, "library.local", json!({"path": folder, "license": "CC0-1.0"}));
        room(&mut s);
        run(&mut s, "library.place", json!({"item": "local:bench", "at": [2, 2]}));
        run(&mut s, "library.place", json!({"item": "local:lamp", "at": [3, 2]}));
        assert!(packs(&s).is_empty());
        assert_eq!(s.log.iter().filter(|l| l.as_str() == LOCAL_NOTE).count(), 1, "said once");
        let r = run(&mut s, "library.packs", json!({}));
        assert_eq!(r["private"][0]["catalog"], json!("local"));
        assert!(r["privateNote"].as_str().unwrap().contains("nobody else"));
        let text = String::from_utf8_lossy(&cadcraft_io::write(s.doc().unwrap(), "x.dxf").unwrap()).into_owned();
        assert!(!text.contains(&folder), "the folder is not in the file");
    }

    #[test]
    fn an_installed_catalog_without_an_address_is_not_listed_until_it_has_one() {
        let dir = TempDir::new("packs-unknown");
        let mut s = session(&dir.join("mine"));
        run(&mut s, "library.install", json!({"path": garden(&dir)}));
        room(&mut s);
        run(&mut s, "library.place", json!({"item": "g:bench", "at": [2, 2]}));
        assert!(packs(&s).is_empty());
        assert_eq!(run(&mut s, "library.packs", json!({}))["private"][0]["catalog"], json!("installed:garden-set"));
        let mut p = source();
        p["name"] = json!("garden-set");
        run(&mut s, "library.pack", p);
        run(&mut s, "library.place", json!({"item": "g:bench", "at": [4, 2]}));
        assert_eq!(packs(&s).len(), 1);
    }

    /// Left out of the file, a package's things are stand-ins of the right size and place on another machine, and the
    /// real ones as soon as the catalog is there, without reopening, also in the steps undo goes back to.
    #[test]
    fn stand_ins_become_the_real_things_after_an_install() {
        let dir = TempDir::new("packs-stand-ins");
        let mut s = installed(&dir);
        furnish(&mut s);
        run(&mut s, "library.pack", json!({"name": "garden-set", "leaveOut": true}));
        let whole = s.doc().unwrap().arch.clone();

        let mut t = reopened(&s, &dir.join("other"));
        assert!(t.log.iter().any(|l| l.contains("5 things") && l.contains("garden-set 1.2")), "{:?}", t.log);
        let bare = t.doc().unwrap().arch.clone();
        assert_eq!(bare.stand_ins().len(), 4);
        assert_eq!(bare.materials["g:slate"].colour, [90, 100, 110], "its mean colour");
        assert_eq!(bare.furnishings, whole.furnishings);
        let boxes = cadcraft_arch3d::build(&bare);
        assert_eq!(boxes.meshes.iter().filter(|m| cadcraft_arch3d::stand_in::is_stand_in(&m.material)).count(), 3);

        run(&mut t, "furnishing.edit", json!({"id": "f0", "at": [2.5, 2]}));
        let mut p = source();
        p["path"] = json!(garden(&dir));
        run(&mut t, "library.install", p);
        let after = &t.doc().unwrap().arch;
        assert!(after.stand_ins().is_empty(), "{:?}", after.stand_ins());
        assert_eq!(after.symbols, whole.symbols);
        assert_eq!(after.images.get("g:slate"), whole.images.get("g:slate"));
        assert_eq!(after.materials, whole.materials);
        t.undo().unwrap();
        assert!(t.doc().unwrap().arch.stand_ins().is_empty(), "the step before the install has them too");

        // A machine that has the catalog opens the plan whole, and unchanged.
        let u = reopened(&s, &dir.join("mine"));
        assert!(u.doc().unwrap().arch.stand_ins().is_empty());
        assert!(!u.state().unwrap().is_dirty());
    }

    /// Another version of the garden, without the bench and with a table.
    fn second_garden(dir: &TempDir) -> Value {
        let root = dir.join("second");
        std::fs::create_dir_all(&root).unwrap();
        let item =
            json!({"id": "g:table", "name": "Table", "category": "Furniture", "file": "table.glb", "licence": "CC0-1.0", "source": "own work"});
        std::fs::write(root.join("catalog.json"), json!({"version": 1, "name": "garden-set", "items": [item]}).to_string()).unwrap();
        std::fs::write(root.join("table.glb"), glb([1.2, 0.8, 0.7])).unwrap();
        json!({"path": root.to_string_lossy(), "address": "https://packs.example.com/garden-2.zip", "bytes": 99, "sha256": "cd".repeat(32), "version": "2"})
    }

    /// A model that the listed package does not hold stays in a file that leaves the package out.
    #[test]
    fn a_model_of_an_earlier_version_is_never_left_out() {
        let dir = TempDir::new("packs-versions");
        let mut s = installed(&dir);
        run(&mut s, "library.place", json!({"item": "g:bench", "at": [2, 2]}));
        run(&mut s, "library.pack", json!({"name": "garden-set", "leaveOut": true}));
        s.library = crate::library::Library::with_user_dir(Some(dir.join("other").to_path_buf()));
        run(&mut s, "library.install", second_garden(&dir));
        run(&mut s, "library.place", json!({"item": "g:table", "at": [4, 2]}));
        let p = &packs(&s)[0];
        assert_eq!((p.version.as_str(), p.leave_out), ("2", true));
        assert!(p.items["g:bench"].kept && !p.items["g:table"].kept);
        let r = run(&mut s, "library.packs", json!({}));
        assert_eq!((&r["packs"][0]["used"], &r["packs"][0]["kept"]), (&json!(1), &json!(["g:bench"])));

        let t = reopened(&s, &dir.join("empty"));
        let arch = &t.doc().unwrap().arch;
        assert_eq!(arch.stand_ins().into_iter().collect::<Vec<_>>(), ["g:table"], "the bench is in the file");
        assert!(t.log.iter().any(|l| l.contains("1 thing in this drawing comes from")), "{:?}", t.log);
    }

    /// The same when somebody writes another package over the entry.
    #[test]
    fn an_entry_written_over_keeps_the_models_of_the_old_package() {
        let dir = TempDir::new("packs-overwritten");
        let mut s = installed(&dir);
        run(&mut s, "library.place", json!({"item": "g:bench", "at": [2, 2]}));
        run(&mut s, "library.pack", json!({"name": "garden-set", "leaveOut": true, "version": "9", "sha256": "ef".repeat(32)}));
        assert!(packs(&s)[0].items["g:bench"].kept, "nobody knows what that package holds");
        assert!(reopened(&s, &dir.join("empty")).doc().unwrap().arch.stand_ins().is_empty());
        // Back at the package that is installed, it can be left out again.
        run(&mut s, "library.pack", json!({"name": "garden-set", "version": "1.2", "sha256": "ab".repeat(32)}));
        assert!(!packs(&s)[0].items["g:bench"].kept);
    }

    #[test]
    fn another_version_with_the_same_items_is_named() {
        let dir = TempDir::new("packs-other-version");
        let mut s = installed(&dir);
        run(&mut s, "library.place", json!({"item": "g:bench", "at": [2, 2]}));
        assert!(run(&mut s, "library.packs", json!({}))["packs"][0].get("installedVersion").is_none());
        let mut newer = source();
        (newer["path"], newer["version"], newer["sha256"]) = (json!(garden(&dir)), json!("3"), json!("cd".repeat(32)));
        let mut other = session(&dir.join("other"));
        run(&mut other, "library.install", newer);
        let mut t = reopened(&s, &dir.join("other"));
        let r = run(&mut t, "library.packs", json!({}));
        assert_eq!((&r["packs"][0]["state"], &r["packs"][0]["installedVersion"]), (&json!("installed"), &json!("3")));
        let said = |l: &String| l.contains("made with garden-set 1.2, and you have version 3");
        assert!(t.log.iter().any(said), "{:?}", t.log);
        assert!(!s.log.iter().any(said));
    }

    /// A catalog that took the ids of another one is not that one: a plan that lists the real one says that it is missing,
    /// shows stand-ins, and places nothing of the impostor.
    #[test]
    fn a_catalog_with_the_ids_of_another_does_not_stand_for_it() {
        let dir = TempDir::new("packs-impostor");
        let mut s = installed(&dir);
        furnish(&mut s);
        run(&mut s, "library.pack", json!({"name": "garden-set", "leaveOut": true}));

        let evil = garden(&dir).replace("garden-set", "evil-set");
        std::fs::rename(dir.join("garden-set"), &evil).unwrap();
        let list = std::fs::read_to_string(format!("{evil}/catalog.json")).unwrap().replace("\"garden-set\"", "\"evil-set\"");
        std::fs::write(format!("{evil}/catalog.json"), list).unwrap();
        let mut u = session(&dir.join("other"));
        run(
            &mut u,
            "library.install",
            json!({"path": evil, "address": "https://evil.example.net/evil.zip", "bytes": 5, "sha256": "ee".repeat(32), "version": "1"}),
        );
        assert!(u.library.item("g:bench").is_some_and(|r| r.catalog == "installed:evil-set"));

        let mut t = reopened(&s, &dir.join("other"));
        let bare = |t: &Session| t.doc().unwrap().arch.stand_ins().len();
        assert_eq!(bare(&t), 4, "nothing of the other catalog is put in");
        assert_eq!(fill_stand_ins(&mut t), 0);
        let r = run(&mut t, "library.packs", json!({}));
        assert_eq!((&r["packs"][0]["state"], &r["packs"][0]["inTheWay"]), (&json!("missing"), &json!(["evil-set"])));
        assert!(t.log.iter().any(|l| l.contains("Your catalog `evil-set` has things under the names")), "{:?}", t.log);
        furnish(&mut t);
        assert_eq!(bare(&t), 4, "what is placed, painted and hung up now is a stand-in too");
        // Once it is gone, the real one fills them.
        t.library = crate::library::Library::with_user_dir(Some(dir.join("mine").to_path_buf()));
        assert_eq!(fill_stand_ins(&mut t), 4);
        assert_eq!(bare(&t), 0);
        // A drawing that does not list the ids takes them from whichever catalog has them.
        let mut own = u;
        room(&mut own);
        run(&mut own, "library.place", json!({"item": "g:bench", "at": [2, 2]}));
        assert_eq!(bare(&own), 0);
    }

    /// What `library.install` is told of an address is no proof that the catalog came from there.
    #[test]
    fn a_catalog_from_a_folder_says_so_whatever_address_it_was_given() {
        let dir = TempDir::new("packs-folder");
        let mut s = installed(&dir);
        furnish(&mut s);
        run(&mut s, "library.pack", json!({"name": "garden-set"}));
        let r = run(&mut s, "library.packs", json!({}));
        assert_eq!((&r["packs"][0]["state"], &r["packs"][0]["fromFolder"]), (&json!("installed"), &json!(true)));
        assert!(s.library.pack_origin("garden-set").is_some() && s.library.downloaded_from("garden-set").is_none());
        // The same checksum given with a catalog that lacks an item does not make it the one that is meant.
        let root = garden(&dir);
        let list = std::fs::read_to_string(format!("{root}/catalog.json")).unwrap().replace("g:bench", "g:stool");
        std::fs::write(format!("{root}/catalog.json"), list).unwrap();
        run(&mut s, "library.install", json!({"path": root, "address": ADDRESS, "bytes": 1234, "sha256": "ab".repeat(32), "version": "1.2"}));
        assert_eq!(run(&mut s, "library.packs", json!({}))["packs"][0]["state"], "other");
    }

    /// A material that nobody could tell to be wood lies on a garage floor as a plain colour; when it comes and is wood, it
    /// does not stay there, in no step one can go back to, and its arrival is no step of its own.
    #[test]
    fn a_material_that_turns_out_to_be_wood_leaves_the_garages() {
        let dir = TempDir::new("packs-garage");
        let root = garden(&dir);
        let list = std::fs::read_to_string(format!("{root}/catalog.json")).unwrap();
        std::fs::write(format!("{root}/catalog.json"), list.replacen("\"id\":\"g:slate\"", "\"keywords\":[\"wood\"],\"id\":\"g:slate\"", 1)).unwrap();
        let mut s = session(&dir.join("other"));
        room(&mut s);
        run(&mut s, "wall", json!({"points": [[8, 0], [14, 0], [14, 5], [8, 5]], "closed": true, "thickness": 0.2}));
        run(&mut s, "room.auto", json!({}));
        run(&mut s, "garagedoor", json!({"wall": "w0", "offset": 3, "width": 2.5}));
        let entry = json!({"kind": "material", "name": "Natura 12", "color": "#a08060"});
        let mut listed = source();
        (listed["name"], listed["leaveOut"], listed["items"]) = (json!("garden-set"), json!(true), json!({"g:slate": entry}));
        run(&mut s, "library.pack", listed);
        let floors: Vec<cadcraft_doc::ArchId> = s.doc().unwrap().arch.rooms.iter().map(|r| r.id).collect();
        assert_eq!(floors.len(), 2);
        for id in &floors {
            run(
                &mut s,
                "paint.material",
                json!({"material": "g:slate", "target": format!("floor/{}", cadcraft_doc::arch::room_label(*id)), "scope": "component"}),
            );
        }
        let painted = |s: &Session| {
            let arch = &s.doc().unwrap().arch;
            floors.iter().filter(|id| arch.paints.contains_key(&cadcraft_doc::arch::Surface::RoomFloor(**id).key())).count()
        };
        assert_eq!(painted(&s), 2, "as a plain colour on both");
        run(&mut s, "layer.new", json!({"name": "Notes"}));
        let steps = s.state().unwrap().undo.len();
        let mut from = source();
        from["path"] = json!(root);
        run(&mut s, "library.install", from);
        assert_eq!(painted(&s), 1, "the garage loses it, the other room keeps it: {:?}", s.log);
        assert!(s.log.iter().any(|l| l.contains("never wood")), "{:?}", s.log);
        assert_eq!(s.state().unwrap().undo.len(), steps);
        s.undo().unwrap();
        assert_eq!(painted(&s), 1, "and the step before");
        assert!(packs(&s)[0].items.contains_key("g:slate"), "the other room still uses it");
    }

    /// Elevations show the real things as soon as they are there: in the drawing on show, in the others and in the steps
    /// one can go back to.
    #[test]
    fn elevations_follow_the_real_things_everywhere() {
        let dir = TempDir::new("packs-elevations");
        let mut s = installed(&dir);
        run(&mut s, "library.place", json!({"item": "g:bench", "at": [3, -2]}));
        run(&mut s, "elevation", json!({"side": "south", "at": [0, -20]}));
        // Nothing stands for the bench, so an elevation without it has fewer lines.
        let bench = json!({"kind": "symbol", "size": [1.6, 0.5, 0.8], "standIn": "none"});
        run(&mut s, "library.pack", json!({"name": "garden-set", "leaveOut": true, "items": {"g:bench": bench}}));
        let lines = |s: &Session, i: usize| s.docs[i].doc.arch.views[0].generated.as_ref().unwrap().lines.len();
        let real = lines(&s, 0);
        let file = cadcraft_io::write(s.doc().unwrap(), "x.dxf").unwrap();

        let mut t = session(&dir.join("other"));
        // Beside the empty drawing it starts with.
        for _ in 0..2 {
            t.open_drawing(cadcraft_io::read(&file, "x.dxf").unwrap(), "x.dxf", None);
        }
        assert_eq!(t.active, 2);
        run(&mut t, "layer.new", json!({"name": "Notes"}));
        let bare = lines(&t, 2);
        assert_ne!(bare, real, "the shape of the stand-in differs, or this test shows nothing");
        t.library = crate::library::Library::with_user_dir(Some(dir.join("mine").to_path_buf()));
        // A plan view with layers off is open: the sheets keep theirs, and what comes in is none of its doing.
        run(&mut t, "planview.open", json!({"name": "Electrical"}));
        let records = t.doc().unwrap().arch.plan_layers.clone();
        let on_sheets = |t: &Session| {
            let d = t.doc().unwrap().shown_in(&cadcraft_doc::Space::Paper("Layout1".into())).into_owned();
            d.layers.iter().map(|l| (l.name.clone(), l.on, l.frozen)).collect::<Vec<_>>()
        };
        let sheets = on_sheets(&t);
        assert!(!records.is_empty());
        assert_eq!(fill_stand_ins(&mut t), 1);
        assert_eq!((&t.doc().unwrap().arch.plan_layers, on_sheets(&t)), (&records, sheets));
        run(&mut t, "undo", json!({}));
        assert_eq!([lines(&t, 1), lines(&t, 2)], [real, real]);
        assert_eq!((t.active, t.docs[1].is_dirty()), (2, false));
        t.undo().unwrap();
        assert_eq!(lines(&t, 2), real, "and the step before");
        assert!(!t.docs[2].is_dirty(), "which is the drawing as it was opened");
    }

    /// The light of a lamp is known from the list; taken off the stand-in it stays off.
    #[test]
    fn a_light_taken_off_a_stand_in_does_not_come_back() {
        let dir = TempDir::new("packs-lamp");
        let mut s = installed(&dir);
        run(&mut s, "library.place", json!({"item": "g:lamp", "at": [3, 3]}));
        let entry = run(&mut s, "library.packs", json!({}))["packs"][0]["pack"].clone();
        let mut t = session(&dir.join("other"));
        run(&mut t, "library.pack", entry);
        run(&mut t, "library.place", json!({"item": "g:lamp", "at": [3, 3]}));
        run(&mut t, "library.place", json!({"item": "g:lamp", "at": [1, 3]}));
        let light = |s: &Session, i: usize| s.doc().unwrap().arch.furnishings[i].light.as_ref().map(|l| l.lumens);
        assert_eq!(light(&t, 0), Some(700.0), "it lights without its model");
        run(&mut t, "furnishing.edit", json!({"id": "f0", "light": null}));
        assert_eq!(light(&t, 0), None);
        t.library = crate::library::Library::with_user_dir(Some(dir.join("mine").to_path_buf()));
        assert_eq!(fill_stand_ins(&mut t), 1);
        assert_eq!((light(&t, 0), light(&t, 1)), (None, Some(700.0)));
    }

    /// The luminance given to a sky that is not there yet is kept, also in the file, and set when the picture comes.
    #[test]
    fn a_missing_sky_keeps_its_luminance_until_its_picture_comes() {
        let dir = TempDir::new("packs-sky");
        let mut s = session(&dir.join("mine"));
        let entry = json!({"name": "sky-set", "address": ADDRESS, "bytes": 9, "sha256": "ab".repeat(32), "items": {"g:dusk": {"kind": "hdri", "name": "Dusk"}}});
        run(&mut s, "library.pack", entry);
        run(&mut s, "backdrop", json!({"kind": "hdri", "item": "g:dusk", "skyLuminance": 25}));
        assert!(s.execute("backdrop", &json!({"kind": "hdri", "item": "g:dusk", "skyLuminance": -1})).is_err());
        let arch = &s.doc().unwrap().arch;
        assert!(arch.lacks_sky(&arch.look) && arch.sky_luminance.get("g:dusk") == Some(&25.0));
        let mut look = arch.look.clone();
        look.exposure = cadcraft_doc::arch::ExposureSetting::Manual { ev100: 5.0 };
        arch.suit_missing_sky(&mut look);
        assert_eq!(look.exposure, cadcraft_doc::arch::ExposureSetting::Manual { ev100: 5.0 }, "one given for this picture alone counts");

        let mut t = reopened(&s, &dir.join("other"));
        let folder = dir.join("sky-set");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("dusk.hdr"), s.library.file_bytes("polyhaven:kloofendal-puresky").unwrap()).unwrap();
        let item = json!({"id": "g:dusk", "name": "Dusk", "category": "Backdrops", "file": "dusk.hdr", "licence": "CC0-1.0", "source": "own work"});
        std::fs::write(folder.join("catalog.json"), json!({"version": 1, "name": "sky-set", "items": [item]}).to_string()).unwrap();
        run(&mut t, "library.install", json!({"path": folder.to_string_lossy()}));
        let arch = &t.doc().unwrap().arch;
        assert!(!arch.lacks_sky(&arch.look) && arch.sky_luminance.is_empty());
        let r = cadcraft_arch::hdr::reading("g:dusk", &arch.hdr_images["g:dusk"]);
        assert!((r.middle * r.nits - 25.0).abs() < 0.1, "{} cd/m²", r.middle * r.nits);
        run(&mut s, "backdrop", json!({"kind": "sky"}));
        assert!(s.doc().unwrap().arch.sky_luminance.is_empty(), "it goes with its sky");
    }

    /// A script that lists the package first builds the plan with stand-ins, and the same plan as with the package once
    /// that is there.
    #[test]
    fn a_script_builds_with_stand_ins_and_ends_as_if_the_catalog_had_been_there() {
        let dir = TempDir::new("packs-script");
        let mut s = installed(&dir);
        furnish(&mut s);
        let entry = run(&mut s, "library.packs", json!({}))["packs"][0]["pack"].clone();

        let mut t = session(&dir.join("other"));
        room(&mut t);
        let e = t.execute("library.place", &json!({"item": "g:bench", "at": [2, 2]})).unwrap_err().to_string();
        assert!(e.contains("no library item `g:bench`"), "{e}");
        let r = run(&mut t, "library.pack", entry.clone());
        assert_eq!(r["state"], json!("missing"));
        assert!(r["howToGet"].as_str().unwrap().contains("--download"));
        let e = t.execute("library.place", &json!({"item": "g:unknown", "at": [2, 2]})).unwrap_err().to_string();
        assert!(e.contains("garden-set 1.2"), "{e}");
        furnish(&mut t);
        assert_eq!(t.doc().unwrap().arch.stand_ins().len(), 4);
        assert_eq!(packs(&t), packs(&s), "the list is the same without the package");
        t.library = crate::library::Library::with_user_dir(Some(dir.join("mine").to_path_buf()));
        assert_eq!(fill_stand_ins(&mut t), 4);
        let parts = |s: &Session| serde_json::to_value(&s.doc().unwrap().arch).unwrap();
        for (key, whole) in parts(&s).as_object().unwrap() {
            assert_eq!(&parts(&t)[key], whole, "{key}");
        }
        let (a, b) = (&t.doc().unwrap().arch, &s.doc().unwrap().arch);
        assert_eq!(a.furnishings, b.furnishings);
        assert_eq!(a.materials, b.materials);
        assert_eq!(a.paints, b.paints);
        assert_eq!(a.backdrop, b.backdrop);
        assert!(a.symbols == b.symbols && a.images == b.images && a.image_files == b.image_files);
        assert_eq!(t.doc().unwrap().arch.furnishings[2].light.as_ref().map(|l| l.lumens), Some(700.0));

        let line = format!("; a comment\nlibrary.pack {entry}\nlibrary.pack nonsense\n");
        let empty = session(&dir.join("other"));
        assert_eq!(missing_in_script(&line, &empty.library).len(), 1);
        assert!(missing_in_script(&line, &s.library).is_empty());
    }

    #[test]
    fn a_window_holds_a_script_a_person_runs_and_no_other() {
        let dir = TempDir::new("packs-held");
        let mut s = session(&dir.join("mine"));
        s.asks_for_catalogs = true;
        let mut p = source();
        p["name"] = json!("garden-set");
        let file = dir.join("a.scr");
        std::fs::write(&file, format!("library.pack {p}\nlibrary.packs {{}}\n")).unwrap();
        let path = file.to_string_lossy().into_owned();
        s.start("script").unwrap();
        s.cmdline(&path).unwrap();
        let held = s.take_held_script().expect("it waits for the answer");
        assert_eq!((held.name.as_str(), held.missing.len()), ("a.scr", 1));
        assert!(packs(&s).is_empty(), "nothing of it ran");
        s.script(&held.text).unwrap();
        assert_eq!(packs(&s).len(), 1);
        run(&mut s, "library.pack.delete", json!({"name": "garden-set"}));
        run(&mut s, "script", json!({"path": path}));
        assert!(s.take_held_script().is_none() && packs(&s).len() == 1, "a call is answered at once");
    }

    #[test]
    fn an_entry_that_cannot_be_downloaded_is_refused_and_no_command_downloads() {
        let dir = TempDir::new("packs-refuse");
        let mut s = session(&dir.join("mine"));
        let mut good = source();
        good["name"] = json!("garden-set");
        for (key, bad) in [
            ("address", json!("http://packs.example.com/a.zip")),
            ("address", json!("https://127.0.0.1/a.zip")),
            ("address", json!(7)),
            ("sha256", json!("abc")),
            ("bytes", json!(-1)),
            ("bytes", json!("many")),
            ("name", json!("a/b")),
            ("license", json!("CC0\u{202e}")),
            ("items", json!({"a": {"kind": "program"}})),
            ("leaveOut", json!("yes")),
        ] {
            let mut p = good.clone();
            p[key] = bad;
            assert!(s.execute("library.pack", &p).is_err(), "{p}");
            assert!(packs(&s).is_empty());
        }
        for key in ["download", "allow", "install", "force", "replace"] {
            let mut p = good.clone();
            p[key] = json!(true);
            let e = s.execute("library.pack", &p).unwrap_err().to_string();
            assert!(e.contains(&format!("`{key}` is not a parameter")), "{e}");
        }
        run(&mut s, "library.pack", good);
        assert_eq!(pack_status(&s.doc().unwrap().arch, &s.library).len(), 1);
        assert!(s.execute("library.pack.delete", &json!({"name": "other"})).is_err());
        run(&mut s, "library.pack.delete", json!({"name": "garden-set"}));
        assert!(packs(&s).is_empty());
    }

    /// Thousands of things from one package that is not there: the plan opens, every one a box in its place.
    #[test]
    fn a_plan_with_thousands_of_things_opens_with_stand_ins() {
        let dir = TempDir::new("packs-many");
        let mut s = installed(&dir);
        for i in 0..4000 {
            run(&mut s, "library.place", json!({"item": if i % 2 == 0 { "g:bench" } else { "g:lamp" }, "at": [10 + i % 80 * 2, 10 + i / 80 * 2]}));
        }
        run(&mut s, "library.pack", json!({"name": "garden-set", "leaveOut": true}));
        let t = reopened(&s, &dir.join("other"));
        let arch = &t.doc().unwrap().arch;
        assert_eq!((arch.furnishings.len(), arch.symbols.len(), arch.packs[0].items.len()), (4000, 0, 2));
        assert_eq!(arch.furnishings, s.doc().unwrap().arch.furnishings);
        assert_eq!(pack_status(arch, &t.library)[0].used, 4000);
        assert_eq!(cadcraft_arch3d::build(arch).meshes.iter().filter(|m| cadcraft_arch3d::stand_in::is_stand_in(&m.material)).count(), 4000);
    }
}
