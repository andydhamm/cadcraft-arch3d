//! `material.new`: a material made from scratch, with a texture or a tile pattern, saved as a
//! user-catalog item that `paint.material` takes at once.

use cadcraft_arch::library::{Category, ItemKind, ItemRecord};
use cadcraft_doc::arch::{MATERIAL_CLASSES, MATERIAL_MAP_KINDS, MaterialMaps, MaterialSpec, TileLayout, TilePattern, TileShape};
use serde_json::{Map, Value, json};

use crate::cmd::{CommandSpec, always, bad};
use crate::library::user::{UserItemFile, unique_slug, write_user_file};
use crate::{Result, Session};

const CMD: &str = "material.new";
/// The folder a new material is filed under in the User catalog.
const FOLDER: &str = "Materials";
/// The largest texture file taken (bytes).
const MAX_TEXTURE_BYTES: usize = 16 * 1024 * 1024;
/// The largest texture side taken (pixels).
const MAX_TEXTURE_SIDE: u32 = 4096;
const KEYS: &[&str] = &[
    "name",
    "class",
    "colour",
    "texture",
    "size",
    "roughness",
    "metalness",
    "transparency",
    "glow",
    "pattern",
    "normalStyle",
    "grain",
    "normalMap",
    "roughnessMap",
    "metalnessMap",
    "occlusionMap",
    "heightMap",
];

/// Command specs for `material.new`.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD, "New Material", run_new)
            .menu(&["Architecture", "Library", "User Catalog", "New Material"])
            .enabled(always)
            .noundo()
            .params(
                "{name, class?, colour?: \"#rrggbb\", texture?: path | item id, size?: [w, h], roughness?, metalness?, transparency?, glow?: cd/m2, \
                 pattern?: {shape, layout, tile: [w, h], colours: [\"#rrggbb\", ..], grout?: {width, colour}}, \
                 normalMap?, roughnessMap?, metalnessMap?, occlusionMap?, heightMap?: path, normalStyle?: \"opengl\"|\"directx\", \
                 grain?: \"across\"|\"up\"}",
            ),
    ]
}

fn parse_hex(key: &str, v: &Value) -> Result<[u8; 3]> {
    let s = v.as_str().ok_or_else(|| bad(CMD, format!("`{key}` must be a #rrggbb string")))?;
    let rest = s.strip_prefix('#').filter(|r| r.len() == 6 && r.is_ascii()).ok_or_else(|| bad(CMD, format!("`{key}` must be #rrggbb")))?;
    let byte = |i: usize| rest.get(i * 2..i * 2 + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
    match (byte(0), byte(1), byte(2)) {
        (Some(r), Some(g), Some(b)) => Ok([r, g, b]),
        _ => Err(bad(CMD, format!("`{key}` must be #rrggbb"))),
    }
}

fn number(key: &str, v: &Value) -> Result<f64> {
    v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad(CMD, format!("`{key}` must be a finite number")))
}

fn pair(key: &str, v: &Value) -> Result<[f64; 2]> {
    match v.as_array().map(Vec::as_slice) {
        Some([a, b]) => Ok([number(key, a)?, number(key, b)?]),
        _ => Err(bad(CMD, format!("`{key}` must be [w, h]"))),
    }
}

fn given<'a>(m: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    m.get(key).filter(|v| !v.is_null())
}

fn parse_pattern(v: &Value) -> Result<TilePattern> {
    let m = v.as_object().ok_or_else(|| bad(CMD, "`pattern` must be an object"))?;
    if let Some(k) = m.keys().find(|k| !["shape", "layout", "tile", "colours", "grout"].contains(&k.as_str())) {
        return Err(bad(CMD, format!("`pattern.{k}` is not a pattern key")));
    }
    let word = |key: &str| given(m, key).and_then(Value::as_str).ok_or_else(|| bad(CMD, format!("`pattern.{key}` is required")));
    let shape = TileShape::parse(word("shape")?).ok_or_else(|| bad(CMD, "`pattern.shape` is not a tile shape"))?;
    let layout = TileLayout::parse(word("layout")?).ok_or_else(|| bad(CMD, "`pattern.layout` is not a tile layout"))?;
    let tile = pair("pattern.tile", given(m, "tile").ok_or_else(|| bad(CMD, "`pattern.tile` is required"))?)?;
    let colours = given(m, "colours")
        .and_then(Value::as_array)
        .ok_or_else(|| bad(CMD, "`pattern.colours` must be a list of #rrggbb"))?
        .iter()
        .map(|c| parse_hex("pattern.colours", c))
        .collect::<Result<Vec<_>>>()?;
    let mut pattern = TilePattern { shape, layout, tile, colours, ..TilePattern::default() };
    if let Some(g) = given(m, "grout") {
        let g = g.as_object().ok_or_else(|| bad(CMD, "`pattern.grout` must be {width, colour}"))?;
        if let Some(k) = g.keys().find(|k| !["width", "colour"].contains(&k.as_str())) {
            return Err(bad(CMD, format!("`pattern.grout.{k}` is not a grout key")));
        }
        pattern.grout_width = number("pattern.grout.width", given(g, "width").ok_or_else(|| bad(CMD, "`pattern.grout.width` is required"))?)?;
        if let Some(c) = given(g, "colour") {
            pattern.grout_colour = parse_hex("pattern.grout.colour", c)?;
        }
    }
    pattern.validate().map_err(|e| bad(CMD, e))?;
    Ok(pattern)
}

/// The texture's file bytes and extension, from a library item or a file path.
fn texture_bytes(s: &mut Session, t: &str) -> Result<(Vec<u8>, &'static str)> {
    if let Some(rec) = s.library.item(t).cloned() {
        if rec.kind != ItemKind::Material {
            return Err(bad(CMD, format!("`{t}` is not a material, so it has no texture")));
        }
        if rec.file.is_some() {
            let bytes = s.library.file_bytes(t).map_err(|e| bad(CMD, e))?;
            let ext = extension_of(&bytes);
            return Ok((bytes, ext));
        }
        let img = s.library.image(t).map_err(|e| bad(CMD, e))?;
        let io = crate::library::library_io().ok_or_else(|| bad(CMD, crate::library::NO_READERS))?;
        return Ok(((io.encode_png)(&img), "png"));
    }
    read_texture_file(t)
}

/// `jpg` for a JPEG, else `png` (the readers take only these two).
fn extension_of(head: &[u8]) -> &'static str {
    if head.starts_with(&[0xff, 0xd8]) { "jpg" } else { "png" }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_texture_file(path: &str) -> Result<(Vec<u8>, &'static str)> {
    crate::file_access::check_read(path).map_err(|e| bad(CMD, e))?;
    let bytes = crate::capped_read::read_capped(std::path::Path::new(path), MAX_TEXTURE_BYTES)
        .map_err(|e| bad(CMD, format!("cannot read texture `{path}` (at most 16 MiB): {e}")))?;
    let io = crate::library::library_io().ok_or_else(|| bad(CMD, crate::library::NO_READERS))?;
    // The reader takes up to 16384 px and refuses more; ask for that and check our own, smaller limit.
    let img = (io.read_image)(&bytes, 16384).map_err(|e| bad(CMD, format!("texture `{path}`: {e}")))?;
    if !img.is_valid() || img.width > MAX_TEXTURE_SIDE || img.height > MAX_TEXTURE_SIDE {
        return Err(bad(CMD, format!("texture `{path}` must be a valid image at most {MAX_TEXTURE_SIDE} px a side")));
    }
    let ext = extension_of(&bytes);
    Ok((bytes, ext))
}

#[cfg(target_arch = "wasm32")]
fn read_texture_file(_path: &str) -> Result<(Vec<u8>, &'static str)> {
    Err(bad(CMD, "a texture file can only be read in the desktop app; in the web build name a library material instead"))
}

/// One of two words, `first` when it is not given; true for `second`.
fn choice(m: &Map<String, Value>, key: &str, first: &str, second: &str) -> Result<bool> {
    match given(m, key).map(|v| v.as_str()) {
        None => Ok(false),
        Some(Some(w)) if w == first => Ok(false),
        Some(Some(w)) if w == second => Ok(true),
        Some(_) => Err(bad(CMD, format!("`{key}` must be {first} or {second}"))),
    }
}

/// A scanned material's images beside its colour: the file names its record gets, for the item
/// `slug`, and the files' bytes.
fn read_maps(m: &Map<String, Value>, slug: &str) -> Result<(MaterialMaps, Vec<(String, Vec<u8>)>)> {
    let mut maps = MaterialMaps {
        normal_down: choice(m, "normalStyle", "opengl", "directx")?,
        grain_up: choice(m, "grain", "across", "up")?,
        ..Default::default()
    };
    let mut files = Vec::new();
    for kind in MATERIAL_MAP_KINDS {
        let Some(path) = given(m, kind) else { continue };
        let path = path.as_str().ok_or_else(|| bad(CMD, format!("`{kind}` must be a path")))?;
        let (bytes, ext) = read_texture_file(path)?;
        let file = format!("{slug}-{}.{ext}", kind.trim_end_matches("Map"));
        maps.set(kind, Some(file.clone()));
        files.push((file, bytes));
    }
    Ok((maps, files))
}

fn run_new(s: &mut Session, p: &Value) -> Result<Value> {
    let m = p.as_object().ok_or_else(|| bad(CMD, "the parameters must be an object"))?;
    if let Some(k) = m.keys().find(|k| !KEYS.contains(&k.as_str())) {
        return Err(bad(CMD, format!("`{k}` is not a parameter of material.new")));
    }
    let name = given(m, "name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(CMD, "`name` is required"))?;
    let mut spec = MaterialSpec { name: name.to_string(), ..MaterialSpec::default() };
    let pattern = given(m, "pattern").map(parse_pattern).transpose()?;
    if let Some(class) = given(m, "class") {
        spec.class = class.as_str().ok_or_else(|| bad(CMD, "`class` must be a string"))?.to_string();
        if !MATERIAL_CLASSES.contains(&spec.class.as_str()) {
            return Err(bad(CMD, format!("`class` must be one of {}", MATERIAL_CLASSES.join(", "))));
        }
    } else if pattern.is_some() {
        spec.class = "tile".into();
    }
    if let Some(c) = given(m, "colour") {
        spec.colour = parse_hex("colour", c)?;
    } else if let Some(first) = pattern.as_ref().and_then(|p| p.colours.first()) {
        spec.colour = *first;
    }
    for (key, slot) in
        [("roughness", &mut spec.roughness), ("metalness", &mut spec.metalness), ("transparency", &mut spec.transparency), ("glow", &mut spec.glow)]
    {
        if let Some(v) = given(m, key) {
            *slot = number(key, v)?;
        }
    }
    match (&pattern, given(m, "size")) {
        (Some(_), Some(_)) => return Err(bad(CMD, "`size` comes from the pattern: leave it out")),
        (Some(pat), None) => spec.size = pat.repeat(),
        (None, Some(v)) => spec.size = pair("size", v)?,
        (None, None) => {}
    }
    spec.pattern = pattern;
    spec.validate().map_err(|e| bad(CMD, e))?;

    let Some(dir) = s.library.user_dir() else {
        return Err(bad(CMD, "there is no library folder"));
    };
    let texture = given(m, "texture").map(|t| t.as_str().ok_or_else(|| bad(CMD, "`texture` must be a path or a library item id"))).transpose()?;
    let image = texture.map(|t| texture_bytes(s, t)).transpose()?;
    let slug = unique_slug(name, &dir).map_err(|e| bad(CMD, e))?;
    let (maps, mut files) = read_maps(m, &slug)?;
    if !maps.is_empty() && (image.is_none() || spec.pattern.is_some()) {
        return Err(bad(CMD, "the maps of a scanned material go with its colour image: give `texture`, and no pattern"));
    }
    let id = format!("user:{slug}");
    let file = image.as_ref().map(|(_, ext)| format!("{slug}.{ext}"));
    if file.is_some() {
        spec.texture = Some(id.clone());
    }
    let record = ItemRecord {
        id: id.clone(),
        name: name.to_string(),
        category: Category::User.name().to_string(),
        folder: FOLDER.to_string(),
        kind: ItemKind::Material,
        symbol_type: "material".into(),
        catalog: "user".into(),
        read_only: false,
        source: "user".into(),
        author: "CADCraft".into(),
        licence: "CC0-1.0".into(),
        redistributable: true,
        file: file.clone(),
        of: Some("material".into()),
        material: Some(spec.clone()),
        maps: maps.clone(),
        ..Default::default()
    };
    if let (Some((bytes, _)), Some(file)) = (image, file) {
        files.push((file, bytes));
    }
    let written = files
        .iter()
        .try_for_each(|(file, bytes)| write_texture(&dir, file, bytes))
        .and_then(|()| write_user_file(&dir, &UserItemFile { record, ..Default::default() }).map_err(|e| bad(CMD, e)));
    if let Err(e) = written {
        files.iter().for_each(|(file, _)| remove_texture(&dir, file));
        return Err(e);
    }
    s.library.reload();
    spec.maps = maps;
    Ok(json!({ "item": id, "material": super::materials_inspect::spec_json(&spec) }))
}

#[cfg(not(target_arch = "wasm32"))]
fn write_texture(dir: &std::path::Path, file: &str, bytes: &[u8]) -> Result<()> {
    let path = dir.join("user").join(file);
    crate::atomic_write::write_atomic_making_folders(&path, bytes).map_err(|e| bad(CMD, format!("cannot save {}: {e}", path.display())))
}

#[cfg(target_arch = "wasm32")]
fn write_texture(_dir: &std::path::Path, _file: &str, _bytes: &[u8]) -> Result<()> {
    Ok(())
}

fn remove_texture(dir: &std::path::Path, file: &str) {
    let _ = std::fs::remove_file(dir.join("user").join(file));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use crate::library::testing::session;
    use crate::temp_dir::TempDir;
    use cadcraft_doc::arch::MaterialRef;
    use cadcraft_doc::{Room, Wall};
    use cadcraft_geom::Vec2;

    /// A JSON object scalar, for a parameter that must be an array.
    fn null_placeholder() -> Value {
        Value::Number(serde_json::Number::from(3))
    }

    fn user_files(dir: &std::path::Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir.join("user"))
            .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    #[test]
    fn material_new_writes_a_user_material() {
        let dir = TempDir::new("material-new");
        let mut s = session(&dir);
        let r = s
            .execute("material.new", &json!({"name": " Slate Grey ", "class": "stone", "colour": "#405060", "roughness": 0.4, "metalness": 0.1}))
            .unwrap();
        assert_eq!(r["item"], "user:slate-grey");
        assert_eq!(r["material"]["class"], "stone");
        assert_eq!(r["material"]["colour"], "#405060");
        let spec = s.library.material_spec("user:slate-grey").unwrap();
        assert_eq!((spec.name.as_str(), spec.colour, spec.pattern.is_none()), ("Slate Grey", [0x40, 0x50, 0x60], true));
        // The same name again gets its own item.
        let again = s.execute("material.new", &json!({"name": "Slate Grey"})).unwrap();
        assert_ne!(again["item"], r["item"]);
        assert_eq!(s.library.material_spec("user:slate-grey-2").unwrap().class, "other");
    }

    #[test]
    fn material_new_takes_a_glow() {
        let dir = TempDir::new("material-new-glow");
        let mut s = session(&dir);
        let r = s.execute("material.new", &json!({"name": "Opal", "class": "glass", "colour": "#ffd0a0", "glow": 1500})).unwrap();
        assert_eq!(r["material"]["glow"], 1500.0);
        assert_eq!(s.library.material_spec("user:opal").unwrap().glow, 1500.0);
        for bad in [json!(-1), json!(2.0e6), json!("bright")] {
            assert!(s.execute("material.new", &json!({"name": "Bad", "glow": bad})).is_err());
        }
        let plain = s.execute("material.new", &json!({"name": "Plain"})).unwrap();
        assert!(plain["material"].get("glow").is_none());
    }

    #[test]
    fn material_new_with_a_pattern_takes_the_repeat_as_size() {
        let dir = TempDir::new("material-new-pattern");
        let mut s = session(&dir);
        let pattern = json!({"shape": "square", "layout": "brick", "tile": [0.2, 0.1], "colours": ["#aa0000", "#00aa00"], "grout": {"width": 0.01, "colour": "#cccccc"}});
        let r = s.execute("material.new", &json!({"name": "Brick Tile", "pattern": pattern})).unwrap();
        let spec = s.library.material_spec(r["item"].as_str().unwrap()).unwrap();
        assert_eq!(spec.class, "tile");
        let repeat = spec.pattern.as_ref().unwrap().repeat();
        assert_eq!(spec.size, repeat);
        assert_eq!(r["material"]["size"], json!(repeat));
        assert_eq!(r["material"]["pattern"]["grout"]["colour"], "#cccccc");
        // The first pattern colour is the material's colour.
        assert_eq!(r["material"]["colour"], "#aa0000");
        // A size beside a pattern is refused.
        assert!(s.execute("material.new", &json!({"name": "X", "pattern": pattern, "size": [1, 1]})).is_err());
    }

    #[test]
    fn material_new_with_a_texture_file_keeps_the_image() {
        let dir = TempDir::new("material-new-tex");
        let mut s = session(&dir);
        let mut rgba = Vec::new();
        for _ in 0..16 * 16 {
            rgba.extend_from_slice(&[200, 40, 40, 255]);
        }
        let png = cadcraft_io::png::encode_rgba8(16, 16, &rgba).unwrap();
        let elsewhere = TempDir::new("material-new-src");
        let src = elsewhere.join("red.png");
        std::fs::write(&src, &png).unwrap();
        let r = s.execute("material.new", &json!({"name": "Red Paint", "texture": src.to_string_lossy(), "size": [0.5, 0.5]})).unwrap();
        let id = r["item"].as_str().unwrap().to_string();
        assert_eq!(r["material"]["texture"], json!(id));
        assert!(user_files(&dir).contains(&"red-paint.png".to_string()));
        let img = s.library.image(&id).unwrap();
        assert_eq!((img.width, img.height), (16, 16));
        assert_eq!(img.mean_srgb(), [200, 40, 40]);
        // A library material's image is taken the same way.
        let copy = s.execute("material.new", &json!({"name": "Copy Of Red", "texture": id})).unwrap();
        assert!(s.library.image(copy["item"].as_str().unwrap()).is_ok());
    }

    #[test]
    fn material_new_refuses_bad_values_and_writes_nothing() {
        let dir = TempDir::new("material-new-bad");
        let mut s = session(&dir);
        let long = "x".repeat(121);
        let cases = [
            json!({}),
            json!({"name": "  "}),
            json!({"name": long}),
            json!({"name": "A", "class": "plastic"}),
            json!({"name": "A", "colour": "red"}),
            json!({"name": "A", "colour": "#12345"}),
            json!({"name": "A", "roughness": 1.5}),
            json!({"name": "A", "metalness": -0.1}),
            json!({"name": "A", "transparency": 0.99}),
            json!({"name": "A", "size": [0.0, 1.0]}),
            json!({"name": "A", "size": [1.0]}),
            json!({"name": "A", "texture": "/no/such/file.png"}),
            json!({"name": "A", "texture": "material:wood-oak", "bogus": 1}),
            json!({"name": "A", "pattern": {"shape": "square", "layout": "grid", "tile": [0.1, 0.1], "colours": []}}),
            json!({"name": "A", "pattern": {"shape": "star", "layout": "grid", "tile": [0.1, 0.1], "colours": ["#000000"]}}),
            json!({"name": "A", "pattern": {"shape": "square", "layout": "grid", "tile": [0.1, 0.1], "colours": ["#000000"], "grout": {"width": 0.5}}}),
        ];
        for p in cases {
            assert!(s.execute("material.new", &p).is_err(), "{p}");
        }
        assert!(user_files(&dir).is_empty(), "{:?}", user_files(&dir));
    }

    #[test]
    fn new_material_paints_a_wall() {
        let dir = TempDir::new("material-new-paint");
        let mut s = session(&dir);
        let d = s.doc_mut().unwrap();
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)],
            ..Default::default()
        });
        d.touch_arch();
        let r = s.execute("material.new", &json!({"name": "Teal", "colour": "#106070"})).unwrap();
        let id = r["item"].as_str().unwrap().to_string();
        s.execute("paint.material", &json!({"material": id, "target": "wall/w0/left", "scope": "component"})).unwrap();
        let paint = s.doc().unwrap().arch.paints.get("wall/w0/left").cloned().unwrap();
        assert_eq!(paint.material, Some(MaterialRef::Item(id)));
    }

    /// The record the command writes: the user-catalog item fields the spec names.
    #[test]
    fn material_new_keeps_the_user_item_fields_the_spec_names() {
        let dir = TempDir::new("material-new-record");
        let mut s = session(&dir);
        let r = s.execute("material.new", &json!({"name": "Blue Plaster"})).unwrap();
        let id = r["item"].as_str().unwrap().to_string();
        let rec = s.library.item(&id).cloned().expect("the new item");
        assert_eq!(rec.id, id);
        assert_eq!(rec.name, "Blue Plaster");
        assert_eq!(rec.category, Category::User.name());
        assert_eq!(rec.folder, FOLDER);
        assert_eq!(rec.kind, ItemKind::Material);
        assert_eq!(rec.of.as_deref(), Some("material"));
        assert_eq!(rec.catalog, "user");
        assert_eq!(rec.source, "user");
        assert_eq!(rec.author, "CADCraft");
        assert_eq!(rec.licence, "CC0-1.0");
        assert!(rec.redistributable);
        assert!(!rec.read_only);
        assert!(rec.file.is_none());
        let spec = rec.material.as_ref().expect("the material");
        assert_eq!(spec.name, "Blue Plaster");
        assert!(spec.pattern.is_none());
        assert!(spec.texture.is_none());
        // The reply describes the material that was written, with no texture or pattern.
        assert_eq!(r["material"]["class"], "other");
        assert!(r["material"]["texture"].is_null());
        assert!(r["material"]["pattern"].is_null());
    }

    /// An optional parameter given as `null` counts as absent, not as a bad value.
    #[test]
    fn material_new_takes_a_null_optional_parameter_as_absent() {
        let dir = TempDir::new("material-new-null");
        let mut s = session(&dir);
        let r = s
            .execute(
                "material.new",
                &json!({
                    "name": "Nulls", "class": null, "colour": null, "texture": null, "size": null,
                    "roughness": null, "metalness": null, "transparency": null, "pattern": null,
                }),
            )
            .unwrap();
        let id = r["item"].as_str().unwrap().to_string();
        assert_eq!(s.library.material_spec(&id).unwrap().class, "other");
        assert_eq!(r["material"]["class"], "other");
        assert!(r["material"]["texture"].is_null());
        assert!(r["material"]["pattern"].is_null());
    }

    /// `#rrggbb` is accepted in either case; what is stored and replied is lower case.
    #[test]
    fn material_new_takes_uppercase_hex_and_replies_lowercase() {
        let dir = TempDir::new("material-new-hex");
        let mut s = session(&dir);
        let pattern =
            json!({"shape": "square", "layout": "grid", "tile": [0.2, 0.1], "colours": ["#AABBCC"], "grout": {"width": 0.01, "colour": "#DDEEFF"}});
        let r = s.execute("material.new", &json!({"name": "Upper Case", "colour": "#AABBCC", "pattern": pattern})).unwrap();
        let id = r["item"].as_str().unwrap().to_string();
        let spec = s.library.material_spec(&id).unwrap();
        assert_eq!(spec.colour, [0xaa, 0xbb, 0xcc]);
        assert_eq!(spec.class, "tile");
        let pat = spec.pattern.as_ref().unwrap();
        assert_eq!(pat.colours, vec![[0xaa, 0xbb, 0xcc]]);
        assert_eq!(pat.grout_colour, [0xdd, 0xee, 0xff]);
        assert_eq!(r["material"]["colour"], "#aabbcc");
        assert_eq!(r["material"]["pattern"]["colours"], json!(["#aabbcc"]));
        assert_eq!(r["material"]["pattern"]["grout"]["colour"], "#ddeeff");
    }

    /// The name limit is inclusive: 120 characters after trimming are taken, 121 refused.
    #[test]
    fn material_new_takes_a_name_of_the_longest_allowed_length() {
        let dir = TempDir::new("material-new-longest");
        let mut s = session(&dir);
        let name = "n".repeat(120);
        let r = s.execute("material.new", &json!({"name": name.clone()})).unwrap();
        let id = r["item"].as_str().unwrap().to_string();
        assert_eq!(s.library.material_spec(&id).unwrap().name, name);
        assert_eq!(s.library.item(&id).expect("the item").name, name);
        assert!(s.execute("material.new", &json!({"name": format!("{name}x")})).is_err());
    }

    /// Parameters of the wrong type, or malformed, are refused; nothing is written.
    #[test]
    fn material_new_refuses_wrong_types_and_leaves_the_library_alone() {
        let dir = TempDir::new("material-new-types");
        let mut s = session(&dir);
        let cases = [
            json!({"name": "A", "class": 5}),
            json!({"name": "A", "colour": "#AABBCCDD"}),
            json!({"name": "A", "colour": "#aabbcc "}),
            json!({"name": "A", "roughness": "0.5"}),
            json!({"name": "A", "size": [1.0, 1.0, 1.0]}),
            json!({"name": "A", "size": null_placeholder()}),
            json!({"name": "A", "texture": 7}),
            json!({"name": "A", "pattern": "square"}),
            json!({"name": "A", "pattern": {"shape": null, "layout": "grid", "tile": [0.1, 0.1], "colours": ["#000000"]}}),
            json!({"name": "A", "pattern": {"shape": "square", "layout": "grid", "tile": null, "colours": ["#000000"]}}),
            json!({"name": "A", "pattern": {"shape": "square", "layout": "grid", "tile": [0.1, 0.1], "colours": null}}),
            json!({"name": "A", "pattern": {"shape": "square", "layout": "grid", "tile": [0.1, 0.1], "colours": ["#1234567"]}}),
            json!({"name": "A", "pattern": {"shape": "square", "layout": "grid", "tile": [0.1, 0.1], "colours": ["#000000"], "grout": {"width": 0.01, "colour": "#12"}}}),
            json!({"name": "A", "pattern": {"shape": "square", "layout": "grid", "tile": [0.1, 0.1], "colours": ["#000000"], "bogus": 1}}),
        ];
        for p in cases {
            assert!(s.execute("material.new", &p).is_err(), "{p}");
        }
        assert!(user_files(&dir).is_empty(), "{:?}", user_files(&dir));
    }

    /// Every class the document lists is taken as it is, and the reply names all eight keys.
    #[test]
    fn material_new_accepts_every_listed_class() {
        let dir = TempDir::new("material-new-classes");
        let mut s = session(&dir);
        for class in MATERIAL_CLASSES.iter().copied() {
            let r = s.execute("material.new", &json!({"name": format!("M {class}"), "class": class})).unwrap();
            let id = r["item"].as_str().unwrap().to_string();
            assert_eq!(s.library.material_spec(&id).unwrap().class, class);
            assert_eq!(r["material"]["class"], json!(class));
            for key in ["class", "colour", "texture", "size", "roughness", "metalness", "transparency", "pattern"] {
                assert!(r["material"].get(key).is_some(), "the reply lacks `{key}`");
            }
        }
        assert_eq!(user_files(&dir).len(), MATERIAL_CLASSES.len());
    }

    /// Parameters that are not an object, or a name of the wrong type, write nothing.
    #[test]
    fn material_new_refuses_parameters_that_are_not_an_object() {
        let dir = TempDir::new("material-new-params");
        let mut s = session(&dir);
        let cases = [json!("material.new"), json!([{"name": "A"}]), json!(7), json!(null), json!({"name": 5})];
        for p in cases {
            assert!(s.execute("material.new", &p).is_err(), "{p}");
        }
        assert!(user_files(&dir).is_empty(), "{:?}", user_files(&dir));
    }

    /// A texture file the image readers cannot decode is refused, and nothing is written.
    #[test]
    fn material_new_refuses_a_texture_file_that_is_not_an_image() {
        let dir = TempDir::new("material-new-junk");
        let mut s = session(&dir);
        let elsewhere = TempDir::new("material-new-junk-src");
        let src = elsewhere.join("junk.png");
        std::fs::write(&src, b"this is not an image at all").unwrap();
        assert!(s.execute("material.new", &json!({"name": "Junk", "texture": src.to_string_lossy()})).is_err());
        assert!(user_files(&dir).is_empty(), "{:?}", user_files(&dir));
    }

    /// A texture file over the 16 MiB cap is refused before it is decoded.
    #[test]
    fn material_new_refuses_a_texture_file_over_the_size_cap() {
        let dir = TempDir::new("material-new-big");
        let mut s = session(&dir);
        let elsewhere = TempDir::new("material-new-big-src");
        let src = elsewhere.join("big.png");
        std::fs::write(&src, vec![0u8; 16 * 1024 * 1024 + 1]).unwrap();
        assert!(s.execute("material.new", &json!({"name": "Big", "texture": src.to_string_lossy()})).is_err());
        assert!(user_files(&dir).is_empty(), "{:?}", user_files(&dir));
    }

    /// A pattern, with a grout width but no grout colour, survives the round trip through the
    /// library and the reply.
    #[test]
    fn material_new_round_trips_a_pattern_through_the_library() {
        let dir = TempDir::new("material-new-round-trip");
        let mut s = session(&dir);
        let pattern = json!({
            "shape": "square", "layout": "grid", "tile": [0.3, 0.15],
            "colours": ["#112233"], "grout": {"width": 0.005},
        });
        let r = s.execute("material.new", &json!({"name": "Round Trip Tile", "pattern": pattern})).unwrap();
        let id = r["item"].as_str().unwrap().to_string();
        s.library.reload();
        let pat = s.library.material_spec(&id).unwrap().pattern.expect("the pattern");
        assert_eq!(pat.tile, [0.3, 0.15]);
        assert_eq!(pat.colours, vec![[0x11, 0x22, 0x33]]);
        assert_eq!(pat.grout_width, 0.005);
        assert_eq!(r["material"]["pattern"]["tile"], json!([0.3, 0.15]));
        assert_eq!(r["material"]["pattern"]["colours"], json!(["#112233"]));
        // The grout colour defaults to a #rrggbb string when it is not given.
        let grout = r["material"]["pattern"]["grout"]["colour"].as_str().expect("the grout colour");
        assert!(grout.starts_with('#') && grout.len() == 7, "{grout}");
    }
}
