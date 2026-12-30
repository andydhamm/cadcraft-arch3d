//! Library icons (phase 14): deterministic PNG thumbnails for item and category icons.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use cadcraft_arch::library::{Category, ItemKind, ItemRecord};
use cadcraft_arch3d::icon::{IconView, render_material, render_meshes, render_sphere, render_symbol, solid, thumbnail};
use cadcraft_doc::arch::opening_type::OpeningType;
use cadcraft_doc::arch::{Finish, FixtureKind, ImageRgba, OpeningKind, fnv1a64_hex};
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, always, bad};
use crate::library::Library;
use crate::library::preview::item_preview;
use crate::{EngineError, Result, Session};

/// How an icon was drawn: the PNG bytes and the `drawn` word of the reply.
type Cached = (Vec<u8>, &'static str);

static ICON_CACHE: OnceLock<Mutex<BTreeMap<String, Cached>>> = OnceLock::new();

fn icon_cache() -> &'static Mutex<BTreeMap<String, Cached>> {
    ICON_CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn icon_hash_for(lib: &Library, item: &ItemRecord, view: &IconView) -> String {
    let mut bytes = lib.file_bytes(&item.id).unwrap_or_else(|_| item.id.as_bytes().to_vec());
    if item.kind == ItemKind::WallType {
        // It has no file whose bytes change with it.
        bytes.extend(serde_json::to_vec(&item.wall_types).unwrap_or_default());
    }
    let extra = format!("|{}|{}|{}|{}|v3", view.size, view.yaw, view.pitch, view.zoom);
    bytes.extend_from_slice(extra.as_bytes());
    fnv1a64_hex(&bytes)
}

/// Linear light of an sRGB byte colour.
fn linear_of(rgb: [u8; 3]) -> [f32; 3] {
    rgb.map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    })
}

/// The colour of a mesh whose material the preview does not define: what its name suggests.
fn legacy_colour(material: &str) -> [f32; 3] {
    let srgb = if material.contains("glass") {
        [150, 190, 220]
    } else if material.contains("leaf") {
        [140, 98, 62]
    } else if material.contains("trunk") {
        [100, 72, 48]
    } else if material.contains("crown") {
        [70, 140, 64]
    } else {
        [225, 223, 216]
    };
    linear_of(srgb)
}

/// The layers of a wall type side by side, from outside to inside, on white.
fn wall_type_icon(item: &ItemRecord, size: u32) -> ImageRgba {
    use cadcraft_doc::arch::LayerFunction;
    let mut img = solid([255, 255, 255], size);
    let Some(t) = item.wall_types.first().filter(|t| t.total() > 0.0) else { return img };
    let (total, side) = (t.total(), size as usize);
    let colour = |f: LayerFunction| match f {
        LayerFunction::Structure => [186, 148, 98],
        LayerFunction::Sheathing => [214, 190, 146],
        LayerFunction::Insulation => [240, 214, 120],
        LayerFunction::Air => [214, 230, 242],
        LayerFunction::Board => [206, 206, 202],
        LayerFunction::Finish => [178, 98, 78],
    };
    let ends: Vec<(f64, [u8; 3])> = t.boundaries().iter().skip(1).zip(&t.layers).map(|(at, l)| (at / total, colour(l.role()))).collect();
    let margin = side / 8;
    let (from, to) = (margin, side.saturating_sub(margin));
    for y in from..to {
        let mut last = None;
        for x in from..to {
            let along = (x - from) as f64 / (to - from) as f64;
            let at = ends.iter().position(|(end, _)| along < *end).unwrap_or(ends.len().saturating_sub(1));
            // A dark line where one layer ends and the next begins, and round them all.
            let edge = last != Some(at) || y == from || y + 1 == to || x + 1 == to;
            last = Some(at);
            let rgb = if edge { [60, 60, 60] } else { ends.get(at).map_or([255; 3], |(_, c)| *c) };
            let i = (y * side + x) * 4;
            if let Some(px) = img.rgba.get_mut(i..i + 3) {
                px.copy_from_slice(&rgb);
            }
        }
    }
    img
}

/// The icon of `item` and how it was drawn (`mesh`, `material`, `image` or `sphere`).
fn render_item_icon(lib: &mut Library, item: &ItemRecord, view: &IconView) -> Result<(ImageRgba, &'static str)> {
    if let Some(preview) = item_preview(lib, item).map_err(EngineError::Other)? {
        let colour_of = |m: &cadcraft_arch3d::Mesh| match preview.materials.get(&m.material) {
            Some(def) => [def.base_color[0], def.base_color[1], def.base_color[2]],
            None => legacy_colour(&m.material),
        };
        let texture_of = |m: &cadcraft_arch3d::Mesh| {
            let key = preview.materials.get(&m.material)?.texture.as_ref()?;
            preview.textures.get(key).filter(|t| t.is_valid())
        };
        return Ok((render_meshes(&preview.meshes, &colour_of, &texture_of, view), "mesh"));
    }
    match item.kind {
        ItemKind::Symbol => {
            let mesh = lib.symbol(&item.id).map_err(EngineError::Other)?;
            Ok((render_symbol(&mesh, view), "mesh"))
        }
        ItemKind::Material => {
            if let Some(spec) = &item.material {
                let colour = linear_of(spec.colour);
                let image = if spec.class == "glass" {
                    None
                } else if let Some(pattern) = &spec.pattern {
                    Some(cadcraft_arch3d::texture_pattern::pattern_image(pattern)).filter(ImageRgba::is_valid)
                } else if item.file.is_some() {
                    lib.image(&item.id).ok()
                } else {
                    None
                };
                return Ok(match image {
                    Some(img) => (render_material(Some(&img), [1.0, 1.0, 1.0], view), "material"),
                    None => (render_material(None, colour, view), "material"),
                });
            }
            let image = lib.image(&item.id).map_err(EngineError::Other)?;
            Ok((render_material(Some(&image), [1.0, 1.0, 1.0], view), "material"))
        }
        ItemKind::Backdrop => {
            let img = if item.file.is_some() {
                let image = lib.image(&item.id).map_err(EngineError::Other)?;
                thumbnail(&image, view.size)
            } else if item.id == "backdrop:colour" {
                solid([128, 160, 200], view.size)
            } else if item.id == "backdrop:gradient" {
                cadcraft_arch3d::icon::gradient([74, 128, 196], [214, 228, 240], view.size)
            } else {
                let image = lib.image(&item.id).map_err(EngineError::Other)?;
                thumbnail(&image, view.size)
            };
            Ok((img, "image"))
        }
        ItemKind::Finish => {
            let name = item.id.strip_prefix("finish:").or_else(|| item.symbol_type.strip_prefix("finish:")).unwrap_or(item.symbol_type.as_str());
            let finish = Finish::parse(name).ok_or_else(|| EngineError::Other(format!("`{}` is not a finish", item.id)))?;
            let texture = cadcraft_arch3d::texture::texture(finish);
            let img = ImageRgba { width: texture.width, height: texture.height, rgba: texture.rgba, ..Default::default() };
            Ok((render_material(Some(&img), [1.0, 1.0, 1.0], view), "material"))
        }
        ItemKind::Molding => {
            let profile = item.profile.as_deref().ok_or_else(|| EngineError::Other(format!("`{}` has no profile", item.id)))?;
            let path = [cadcraft_geom::Vec2::new(0.0, 0.0), cadcraft_geom::Vec2::new(0.3, 0.0)];
            let mesh = cadcraft_arch3d::sweep::sweep(profile, &path, &[0.0, 0.0], false, 1.0, "molding", cadcraft_doc::arch::ArchId(0))
                .ok_or_else(|| EngineError::Other(format!("`{}` has an unusable profile", item.id)))?;
            let part = cadcraft_doc::arch::SymbolPart {
                name: "molding".to_string(),
                positions: mesh.positions.into(),
                normals: mesh.normals.into(),
                indices: mesh.indices.into(),
                base_color: [0.8, 0.78, 0.72, 1.0],
                metallic: 0.0,
                roughness: 0.6,
                ..Default::default()
            };
            Ok((render_symbol(&cadcraft_doc::arch::SymbolMesh { parts: vec![part], ..Default::default() }, view), "mesh"))
        }
        ItemKind::WallType => Ok((wall_type_icon(item, view.size), "image")),
        _ => {
            let rgb = colour_for(item);
            Ok((render_sphere(None, [f32::from(rgb[0]) / 255.0, f32::from(rgb[1]) / 255.0, f32::from(rgb[2]) / 255.0], view), "sphere"))
        }
    }
}

fn colour_for(item: &ItemRecord) -> [u8; 3] {
    let hash = fnv1a64_hex(item.id.as_bytes());
    let mut rgb = [0u8; 3];
    for (slot, chunk) in rgb.iter_mut().zip([0, 2, 4].into_iter()) {
        let hi = &hash[chunk..chunk + 2];
        if let Ok(v) = u8::from_str_radix(hi, 16) {
            *slot = v;
        }
    }
    rgb
}

/// Parse an opening object id (`o0`, `o12`) into the numeric id carried by `Opening`.
fn opening_id_number(id: &str) -> Option<u32> {
    let digits = id.strip_prefix('o')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// The string form of an opening's type: the same words the built-in item records use.
fn opening_type_word(o: &cadcraft_doc::arch::Opening) -> String {
    cadcraft_doc::arch::opening_type::canonical_style(&o.opening_type()).to_string()
}

/// A built-in item as the source for a placed door or window, with the object's size and type.
fn object_item(lib: &Library, o: &cadcraft_doc::arch::Opening) -> Option<ItemRecord> {
    let style = if o.style.trim().is_empty() { cadcraft_doc::arch::opening_type::default_style(o.kind) } else { o.style.trim() };
    let wanted = match o.kind {
        OpeningKind::Door => format!("door:{style}"),
        OpeningKind::Window => format!("window:{style}"),
        OpeningKind::GarageDoor => format!("garage:{style}"),
        OpeningKind::CasedOpening => format!("door:{style}"),
        OpeningKind::Niche => format!("door:{style}"),
    };
    let fallback = match o.kind {
        OpeningKind::Window => "window:fixed",
        _ => "door:hinged",
    };
    let mut item = lib.item(&wanted).or_else(|| lib.item(fallback))?.clone();
    item.size = Some([o.width, 0.2, o.height]);
    match o.opening_type() {
        OpeningType::Door(_) => item.door_type = Some(opening_type_word(o)),
        OpeningType::Window(_) => item.window_type = Some(opening_type_word(o)),
        OpeningType::None => {}
    }
    Some(item)
}

/// The icon cache key for a placed object: the object's id, type words and size are part of it.
fn object_icon_hash_for(object_id: &str, item: &ItemRecord, type_word: &str, view: &IconView) -> String {
    let size = item.size.unwrap_or([0.0, 0.0, 0.0]);
    let mut bytes = object_id.as_bytes().to_vec();
    bytes.extend_from_slice(
        format!(
            "|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|v3",
            object_id, item.id, type_word, size[0], size[1], size[2], view.size, view.yaw, view.pitch, view.zoom
        )
        .as_bytes(),
    );
    fnv1a64_hex(&bytes)
}

fn item_for_category<'a>(lib: &'a Library, category: &str) -> Result<&'a ItemRecord> {
    let mut items: Vec<&ItemRecord> = lib.items().iter().filter(|r| r.category == category).collect();
    if items.is_empty() {
        if category == Category::User.name() {
            return Err(EngineError::Other("the User catalog has no items yet".to_string()));
        }
        return Err(EngineError::Other(format!("no items in category `{category}`")));
    }
    items.sort_by(|a, b| (&a.folder, &a.name, &a.id).cmp(&(&b.folder, &b.name, &b.id)));
    Ok(items[0])
}

fn empty_category_icon(category: &str, view: &IconView) -> ImageRgba {
    if category == Category::User.name() { solid([200, 200, 200], view.size) } else { solid([180, 180, 180], view.size) }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_disk_cache(dir: &PathBuf, hash: &str) -> Option<Vec<u8>> {
    std::fs::read(dir.join("icons").join(format!("{hash}.png"))).ok()
}

#[cfg(target_arch = "wasm32")]
fn read_disk_cache(_dir: &PathBuf, _hash: &str) -> Option<Vec<u8>> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn write_disk_cache(dir: &PathBuf, hash: &str, png: &[u8]) -> bool {
    let icons = dir.join("icons");
    if std::fs::create_dir_all(&icons).is_err() {
        return false;
    }
    std::fs::write(icons.join(format!("{hash}.png")), png).is_ok()
}

#[cfg(target_arch = "wasm32")]
fn write_disk_cache(_dir: &PathBuf, _hash: &str, _png: &[u8]) -> bool {
    false
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("library.icon", "Library Icon", run_library_icon)
            .menu(&["Architecture", "Library", "Library Icon"])
            .enabled(always)
            .noundo(),
    ]
}

pub(crate) fn run_library_icon(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "library.icon";
    let Some(obj) = p.as_object() else {
        return Err(bad(CMD, "the parameters must be an object"));
    };

    s.library.sync_io();

    let cache_flag = obj.get("cache").and_then(Value::as_bool).unwrap_or(true);
    let item_id = obj.get("item").and_then(Value::as_str);
    let category_id = obj.get("category").and_then(Value::as_str);
    let object_id = obj.get("object").and_then(Value::as_str);
    let given = item_id.is_some() as usize + category_id.is_some() as usize + object_id.is_some() as usize;
    if given > 1 {
        return Err(bad(CMD, "give only one of item, category or object"));
    }
    let size = obj.get("size").and_then(Value::as_u64).unwrap_or(128) as u32;
    let yaw = obj.get("yaw").and_then(Value::as_f64).unwrap_or(-30.0);
    let pitch = obj.get("pitch").and_then(Value::as_f64).unwrap_or(25.0);
    let zoom = obj.get("zoom").and_then(Value::as_f64).unwrap_or(1.0);
    let view = IconView::new(size, yaw, pitch, zoom).map_err(|e| bad(CMD, e))?;

    let mut object_key = String::new();
    let source = if let Some(object_id) = object_id {
        let Some(n) = opening_id_number(object_id) else {
            return Err(bad(CMD, format!("no door or window {object_id}")));
        };
        let opening = s.doc()?.arch.openings.iter().find(|o| o.id.0 == n).cloned();
        let Some(opening) = opening else {
            return Err(bad(CMD, format!("no door or window {object_id}")));
        };
        let type_word = opening_type_word(&opening);
        let Some(item) = object_item(&s.library, &opening) else {
            return Err(bad(CMD, format!("no door or window {object_id}")));
        };
        object_key = object_icon_hash_for(object_id, &item, &type_word, &view);
        item
    } else {
        match (item_id, category_id) {
            (Some(id), None) => s.library.item(id).ok_or_else(|| bad(CMD, format!("no library item `{id}`")))?.clone(),
            // One of the nine categories, or refused: only a real category with no items gets the grey icon.
            (None, Some(name)) if Category::parse(name).is_none() => {
                let names: Vec<&str> = Category::ALL.iter().map(|c| c.name()).collect();
                return Err(bad(CMD, format!("unknown category `{name}`: one of {}", names.join(", "))));
            }
            (None, Some(name)) => match item_for_category(&s.library, name) {
                Ok(item) => item.clone(),
                Err(_) => {
                    let grey = empty_category_icon(name, &view);
                    let raw = match crate::library::library_io() {
                        Some(reader) => (reader.encode_png)(&grey),
                        None => grey.rgba.clone(),
                    };
                    let hash = fnv1a64_hex(format!("category:{}|{}|{}|{}|{}|v3", name, view.size, view.yaw, view.pitch, view.zoom).as_bytes());
                    return Ok(
                        json!({ "item": name, "hash": hash, "png": crate::cmd::file::base64_encode(&raw), "cached": false, "size": view.size, "drawn": "image" }),
                    );
                }
            },
            _ => return Err(bad(CMD, "give one of item, category or object")),
        }
    };

    let hash = if object_id.is_some() { object_key } else { icon_hash_for(&s.library, &source, &view) };
    let reply_id = match object_id {
        Some(id) => id.to_string(),
        None => source.id.clone(),
    };
    let (png, drawn) = if cache_flag {
        let key = hash.clone();
        if let Ok(guard) = icon_cache().lock() {
            if let Some((existing, drawn)) = guard.get(&key) {
                return Ok(json!({
                    "item": reply_id, "hash": key, "png": crate::cmd::file::base64_encode(existing), "cached": true, "size": view.size, "drawn": drawn
                }));
            }
        }
        let (rendered, drawn) = render_item_icon(&mut s.library, &source, &view).map_err(|e| bad(CMD, e.to_string()))?;
        let raw = match crate::library::library_io() {
            Some(reader) => (reader.encode_png)(&rendered),
            None => rendered.rgba.clone(),
        };
        if let Some(dir) = s.library.user_dir() {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let _ = write_disk_cache(&dir, &hash, &raw.as_slice());
            }
        }
        if let Ok(mut guard) = icon_cache().lock() {
            guard.insert(hash.clone(), (raw.clone(), drawn));
        }
        (raw, drawn)
    } else {
        let (rendered, drawn) = render_item_icon(&mut s.library, &source, &view).map_err(|e| bad(CMD, e.to_string()))?;
        let raw = match crate::library::library_io() {
            Some(reader) => (reader.encode_png)(&rendered),
            None => rendered.rgba.clone(),
        };
        (raw, drawn)
    };

    Ok(json!({ "item": reply_id, "hash": hash, "png": crate::cmd::file::base64_encode(&png), "cached": false, "size": view.size, "drawn": drawn }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;

    fn png_dimensions(png: &[u8]) -> Option<(u32, u32)> {
        if png.len() < 24 || &png[..8] != [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] {
            return None;
        }
        let mut pos = 8usize;
        while pos + 12 <= png.len() {
            let len = u32::from_be_bytes([png[pos], png[pos + 1], png[pos + 2], png[pos + 3]]) as usize;
            let kind = &png[pos + 4..pos + 8];
            let data = &png[pos + 8..pos + 8 + len];
            if kind == b"IHDR" && data.len() >= 8 {
                let w = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                let h = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                return Some((w, h));
            }
            pos += 12 + len;
        }
        None
    }

    #[test]
    fn icons_are_png_of_the_view_size() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let result = run_library_icon(&mut s, &json!({"item": "door:hinged", "size": 128, "cache": false})).unwrap();
        let png = crate::cmd::file::base64_decode(result["png"].as_str().unwrap()).unwrap();
        let (w, h) = png_dimensions(&png).unwrap();
        assert_eq!((w, h), (128, 128));
    }

    #[test]
    fn two_renders_are_byte_identical() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let a = run_library_icon(&mut s, &json!({"item": "door:hinged", "cache": false})).unwrap();
        let b = run_library_icon(&mut s, &json!({"item": "door:hinged", "cache": false})).unwrap();
        assert_eq!(a["png"], b["png"]);
    }

    fn drawn(s: &mut crate::Session, item: &str) -> Value {
        run_library_icon(s, &json!({"item": item, "cache": false})).unwrap()
    }

    #[test]
    fn door_and_window_icons_are_drawn_from_their_meshes() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        for id in ["door:hinged", "door:sliding", "window:casement", "window:double-hung"] {
            let r = drawn(&mut s, id);
            assert_eq!(r["drawn"], "mesh", "{id}");
        }
        let item = s.library.item("window:casement").unwrap().clone();
        let preview = item_preview(&mut s.library, &item).unwrap().unwrap();
        assert!(preview.meshes.iter().any(|m| m.material.contains("glass")));
        assert!(preview.meshes.iter().any(|m| m.material.contains("frame")));
        // The wall is not part of the picture.
        assert!(preview.meshes.iter().all(|m| !m.material.starts_with("wall")));
        // A door is not a window.
        assert_ne!(drawn(&mut s, "door:hinged")["png"], drawn(&mut s, "window:casement")["png"]);
    }

    #[test]
    fn every_window_style_draws_its_own_icon() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let styles = crate::library::catalog::WINDOW_STYLES;
        let pngs: std::collections::BTreeSet<String> =
            styles.iter().map(|style| drawn(&mut s, &format!("window:{style}"))["png"].as_str().unwrap().to_string()).collect();
        assert_eq!(pngs.len(), styles.len(), "two window styles share an icon");
    }

    /// Every window style's icon is drawn from its opening: glass is there, the preview wall is not.
    #[test]
    fn every_window_style_icon_comes_from_the_opening_geometry() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        for style in crate::library::catalog::WINDOW_STYLES {
            let id = format!("window:{style}");
            assert_eq!(drawn(&mut s, &id)["drawn"], "mesh", "{style}");
            let item = s.library.item(&id).unwrap().clone();
            let preview = item_preview(&mut s.library, &item).unwrap().unwrap();
            assert!(preview.meshes.iter().any(|m| m.material == "window-glass"), "{style}: no glass");
            assert!(preview.meshes.iter().all(|m| !m.material.starts_with("wall")), "{style}: the wall is in the picture");
        }
    }

    #[test]
    fn plant_icons_are_drawn_from_their_meshes() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let plants: Vec<String> = s.library.items().iter().filter(|r| r.kind == ItemKind::Plant).map(|r| r.id.clone()).take(3).collect();
        assert!(!plants.is_empty());
        let mut pngs = Vec::new();
        for id in &plants {
            let r = drawn(&mut s, id);
            assert_eq!(r["drawn"], "mesh", "{id}");
            pngs.push(r["png"].clone());
        }
        let item = s.library.item(&plants[0]).unwrap().clone();
        let preview = item_preview(&mut s.library, &item).unwrap().unwrap();
        assert!(preview.meshes.iter().all(|m| m.material.starts_with("plant-")) && !preview.meshes.is_empty());
        pngs.dedup();
        assert!(pngs.len() > 1, "plants all look the same");
    }

    #[test]
    fn no_builtin_icon_is_a_bare_disc_or_nearly_empty() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let items: Vec<ItemRecord> = s.library.items().iter().filter(|r| r.catalog == "builtin").cloned().collect();
        assert!(!items.is_empty());
        for item in items {
            let id = &item.id;
            let (img, _) = render_item_icon(&mut s.library, &item, &IconView::default()).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert_eq!((img.width, img.height), (128, 128), "{id}");
            let overlap = cadcraft_arch3d::icon::disc_overlap(&img);
            assert!(overlap <= 0.9, "{id}: the icon is the placeholder sphere (overlap {overlap})");
            let opaque: Vec<&[u8]> = img.rgba.chunks(4).filter(|p| p.get(3).is_some_and(|a| *a > 127)).collect();
            assert!(opaque.len() >= 300, "{id}: the icon is nearly empty ({} opaque pixels)", opaque.len());
            if item.kind != ItemKind::Backdrop {
                let colours: std::collections::BTreeSet<&[u8]> = opaque.iter().filter_map(|p| p.get(..3)).collect();
                assert!(colours.len() >= 2, "{id}: the icon has one colour");
            }
        }
    }

    #[test]
    fn a_shrub_icon_stands_on_soil() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let item = s.library.item("plant:Boxwood").unwrap().clone();
        let preview = item_preview(&mut s.library, &item).unwrap().unwrap();
        let soil = preview.meshes.iter().find(|m| m.material == "plant-soil").expect("the shrub stands on soil");
        assert!(soil.bounds().max[2].abs() <= 1e-6, "the soil's top is at the ground");
        assert!(preview.meshes.iter().all(|m| m.material.starts_with("plant-")));
        assert!(preview.materials.contains_key("plant-soil"));
        for id in ["plant:Boxwood", "plant:Common Lilac"] {
            let item = s.library.item(id).unwrap().clone();
            let (img, _) = render_item_icon(&mut s.library, &item, &IconView::default()).unwrap();
            assert!(cadcraft_arch3d::icon::disc_overlap(&img) <= 0.9, "{id}");
        }
    }

    /// Plant icons contain soil pixels (brown), not just green foliage.
    #[test]
    fn plant_icons_have_soil_pixels() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let plants: Vec<String> = s.library.items().iter().filter(|r| r.kind == ItemKind::Plant).map(|r| r.id.clone()).take(3).collect();
        assert!(!plants.is_empty());
        for id in &plants {
            let item = s.library.item(id).unwrap().clone();
            let (img, _) = render_item_icon(&mut s.library, &item, &IconView::default()).unwrap();
            // Count brown-ish pixels (soil color is sRGB 110, 84, 60).
            let soil_pixels: usize = img
                .rgba
                .chunks(4)
                .filter(|p| p.get(3).is_some_and(|a| *a > 127) && p[0] > 80 && p[0] < 140 && p[1] > 50 && p[1] < 120 && p[2] > 30 && p[2] < 100)
                .count();
            assert!(soil_pixels > 10, "{id} has no soil pixels (found {soil_pixels})");
        }
    }

    #[test]
    fn icon_reply_says_how_it_was_drawn() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let finish = s.library.items().iter().find(|r| r.kind == ItemKind::Finish).unwrap().id.clone();
        assert_eq!(drawn(&mut s, &finish)["drawn"], "material");
        let backdrop = s.library.items().iter().find(|r| r.kind == ItemKind::Backdrop).unwrap().id.clone();
        assert_eq!(drawn(&mut s, &backdrop)["drawn"], "image");
        assert_eq!(drawn(&mut s, "molding:crown")["drawn"], "mesh");
        assert_eq!(drawn(&mut s, "door:hinged")["drawn"], "mesh");
        // The cached answer says the same.
        let a = run_library_icon(&mut s, &json!({"item": "door:hinged", "cache": true})).unwrap();
        let b = run_library_icon(&mut s, &json!({"item": "door:hinged", "cache": true})).unwrap();
        assert_eq!((b["cached"].as_bool(), &b["drawn"]), (Some(true), &a["drawn"]));
        // Every item replies with one of the four words.
        let ids: Vec<String> = s.library.items().iter().map(|r| r.id.clone()).take(40).collect();
        for id in ids {
            let r = drawn(&mut s, &id);
            assert!(["mesh", "material", "image", "sphere"].contains(&r["drawn"].as_str().unwrap_or("")), "{id}: {r}");
        }
    }

    /// The old `|v2` cache key is dead: today's hash is never the v2 one, and the reply names the
    /// same key whether the cache is consulted or not.
    #[test]
    fn icon_hash_changed_to_v2() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let item = s.library.item("door:hinged").unwrap().clone();
        let view = IconView::default();
        let mut v2 = item.id.as_bytes().to_vec();
        v2.extend_from_slice(format!("|{}|{}|{}|{}|v2", view.size, view.yaw, view.pitch, view.zoom).as_bytes());
        assert_ne!(icon_hash_for(&s.library, &item, &view), fnv1a64_hex(&v2), "the v2 key is still served");
        let r = run_library_icon(&mut s, &json!({"item": "door:hinged", "cache": false})).unwrap();
        assert_eq!(r["hash"], icon_hash_for(&s.library, &item, &view));
        assert_eq!(r["cached"], false);
    }

    #[test]
    fn icon_cache_key_is_v3() {
        crate::library::testing::install_io();
        let s = crate::Session::new();
        let item = s.library.item("door:hinged").unwrap().clone();
        let view = IconView::default();
        let mut bytes = s.library.file_bytes(&item.id).unwrap_or_else(|_| item.id.as_bytes().to_vec());
        let mut v2 = bytes.clone();
        v2.extend_from_slice(format!("|{}|{}|{}|{}|v2", view.size, view.yaw, view.pitch, view.zoom).as_bytes());
        bytes.extend_from_slice(format!("|{}|{}|{}|{}|v3", view.size, view.yaw, view.pitch, view.zoom).as_bytes());
        assert_eq!(icon_hash_for(&s.library, &item, &view), fnv1a64_hex(&bytes));
        // A picture drawn the old way is not served from the new key.
        assert_ne!(icon_hash_for(&s.library, &item, &view), fnv1a64_hex(&v2));
        // The category placeholder carries the suffix too.
        let mut s = s;
        let r = run_library_icon(&mut s, &json!({"category": "User catalog", "cache": false})).unwrap();
        let v3 = fnv1a64_hex(format!("category:User catalog|{}|{}|{}|{}|v3", view.size, view.yaw, view.pitch, view.zoom).as_bytes());
        assert_eq!(r["hash"], v3);
    }

    #[test]
    fn two_icon_renders_are_byte_identical() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        for id in ["door:hinged", "window:casement", "finish:brick"] {
            assert_eq!(drawn(&mut s, id)["png"], drawn(&mut s, id)["png"], "{id}");
        }
        let plant = s.library.items().iter().find(|r| r.kind == ItemKind::Plant).unwrap().id.clone();
        assert_eq!(drawn(&mut s, &plant)["png"], drawn(&mut s, &plant)["png"]);
    }

    #[test]
    fn cache_returns_the_same_bytes() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let a = run_library_icon(&mut s, &json!({"item": "finish:brick", "cache": true})).unwrap();
        let b = run_library_icon(&mut s, &json!({"item": "finish:brick", "cache": true})).unwrap();
        assert_eq!(a["png"], b["png"]);
    }

    #[test]
    fn every_kind_has_an_icon() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let ids = [
            s.library.items().iter().find(|r| r.kind == ItemKind::Door).unwrap().id.clone(),
            s.library.items().iter().find(|r| r.kind == ItemKind::Window).unwrap().id.clone(),
            s.library.items().iter().find(|r| r.kind == ItemKind::Plant).unwrap().id.clone(),
            s.library.items().iter().find(|r| r.kind == ItemKind::LightFixture).unwrap().id.clone(),
            s.library.items().iter().find(|r| r.kind == ItemKind::Finish).unwrap().id.clone(),
            s.library.items().iter().find(|r| r.kind == ItemKind::Cabinet).unwrap().id.clone(),
            s.library.items().iter().find(|r| r.kind == ItemKind::Fixture).unwrap().id.clone(),
            s.library.items().iter().find(|r| r.kind == ItemKind::FrontStyle).unwrap().id.clone(),
            s.library.items().iter().find(|r| r.kind == ItemKind::Backdrop).unwrap().id.clone(),
        ];
        for item in ids {
            let r = run_library_icon(&mut s, &json!({"item": item, "cache": false})).unwrap();
            assert!(r["png"].as_str().is_some_and(|s| !s.is_empty()));
        }
    }

    #[test]
    fn cabinet_icons_are_drawn_from_the_cabinet() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        for id in ["cabinet:base", "cabinet:wall", "cabinet:tall"] {
            let r = drawn(&mut s, id);
            assert_eq!(r["drawn"], "mesh", "{id}");
            let item = s.library.item(id).unwrap().clone();
            let preview = item_preview(&mut s.library, &item).unwrap().unwrap();
            assert!(!preview.meshes.is_empty(), "{id}");
            assert!(preview.meshes.iter().any(|m| m.material == "cabinet-box" || m.material == "cabinet-front" || m.material == "counter"), "{id}");
        }
    }

    #[test]
    fn every_fixture_kind_has_a_mesh_icon() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let ids: Vec<String> = FixtureKind::ALL.iter().map(|kind| format!("fixture:{}", kind.key())).collect();
        let mut pngs = Vec::new();
        for id in &ids {
            let r = drawn(&mut s, id);
            assert_eq!(r["drawn"], "mesh", "{id}");
            let item = s.library.item(id).unwrap().clone();
            let preview = item_preview(&mut s.library, &item).unwrap().unwrap();
            assert!(!preview.meshes.is_empty(), "{id}");
            assert!(
                preview.meshes.iter().all(|m| m.material.starts_with("fixture-")
                    || m.material.starts_with("cabinet-")
                    || m.material.starts_with("pull-")
                    || m.material == "counter"),
                "{id}"
            );
            pngs.push(r["png"].clone());
        }
        let unique: usize = pngs.iter().map(|p| format!("{}", p)).collect::<std::collections::BTreeSet<_>>().len();
        assert!(unique >= 14, "need at least 14 distinct fixture thumbnails, got {unique}");
    }

    #[test]
    fn front_style_icons_differ_by_style() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let shaker = drawn(&mut s, "frontstyle:door-shaker");
        let panel = drawn(&mut s, "frontstyle:door-raised-panel");
        let drawer = drawn(&mut s, "frontstyle:drawer-shaker");
        assert_eq!(shaker["drawn"], "mesh");
        assert_eq!(panel["drawn"], "mesh");
        assert_eq!(drawer["drawn"], "mesh");
        let shaker_item = s.library.item("frontstyle:door-shaker").unwrap().clone();
        let panel_item = s.library.item("frontstyle:door-raised-panel").unwrap().clone();
        let left = item_preview(&mut s.library, &shaker_item).unwrap().unwrap();
        let right = item_preview(&mut s.library, &panel_item).unwrap().unwrap();
        eprintln!("left meshes: {:?}", left.meshes.iter().map(|m| (&m.material, m.positions.len(), m.indices.len())).collect::<Vec<_>>());
        eprintln!("right meshes: {:?}", right.meshes.iter().map(|m| (&m.material, m.positions.len(), m.indices.len())).collect::<Vec<_>>());
        assert_ne!(shaker["png"], panel["png"]);
        assert_ne!(shaker["png"], drawer["png"]);
        assert!(!left.meshes.is_empty());
        assert!(!right.meshes.is_empty());
        assert!(left.meshes.iter().all(|m| m.material == "cabinet-front"));
        assert!(right.meshes.iter().all(|m| m.material == "cabinet-front"));
    }

    #[test]
    fn face_appliance_icons_are_drawn_from_their_mesh() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        for id in ["appliance:microwave-drawer", "appliance:wall-oven", "appliance:warming-drawer"] {
            let r = drawn(&mut s, id);
            assert_eq!(r["drawn"], "mesh", "{id}");
            let item = s.library.item(id).unwrap().clone();
            let preview = item_preview(&mut s.library, &item).unwrap().unwrap();
            assert!(!preview.meshes.is_empty(), "{id}");
            assert!(preview.meshes.iter().any(|m| m.material == "cabinet-appliance" || m.material == "cabinet-front"), "{id}");
        }
    }

    #[test]
    fn category_icons_use_their_first_item() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let category = Category::Furniture.name();
        let item_id = item_for_category(&s.library, category).unwrap().id.clone();
        let response = run_library_icon(&mut s, &json!({"category": category, "cache": false})).unwrap();
        assert_eq!(response["item"], item_id);
    }

    #[test]
    fn an_unknown_category_is_refused() {
        // 11-04: phase-14 check 11 sent `library.icon {"category": "Spaceships"}` and got a grey PNG back.
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let err = run_library_icon(&mut s, &json!({"category": "Spaceships", "cache": false})).unwrap_err();
        assert!(err.to_string().contains("Spaceships"), "{err}");
    }

    #[test]
    fn every_real_category_gets_an_icon() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        for c in Category::ALL {
            let r = run_library_icon(&mut s, &json!({"category": c.name(), "cache": false})).unwrap_or_else(|e| panic!("{}: {e}", c.name()));
            assert!(r["png"].as_str().is_some_and(|p| !p.is_empty()), "{}", c.name());
        }
    }

    #[test]
    fn bad_views_are_refused() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let err = run_library_icon(&mut s, &json!({"item": "door:hinged", "size": 0, "cache": false})).unwrap_err();
        assert!(err.to_string().contains("size") || err.to_string().contains("range"));
        let err2 = run_library_icon(&mut s, &json!({"item": "door:hinged", "pitch": 200.0, "cache": false})).unwrap_err();
        assert!(err2.to_string().contains("pitch") || err2.to_string().contains("range"));
    }

    #[test]
    fn unknown_items_are_refused() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let err = run_library_icon(&mut s, &json!({"item": "no-such-item", "cache": false})).unwrap_err();
        assert!(err.to_string().contains("no library item") || err.to_string().contains("no such"));
    }

    #[test]
    fn category_icon_hash_changes_with_zoom() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let a = run_library_icon(&mut s, &json!({"category": "Furniture", "zoom": 1.0, "cache": false})).unwrap();
        let b = run_library_icon(&mut s, &json!({"category": "Furniture", "zoom": 2.0, "cache": false})).unwrap();
        assert_ne!(a["hash"], b["hash"]);
    }

    #[test]
    fn item_icon_hash_changes_with_view_params() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let base = run_library_icon(&mut s, &json!({"item": "door:hinged", "cache": false})).unwrap();
        let different_size = run_library_icon(&mut s, &json!({"item": "door:hinged", "size": 64, "cache": false})).unwrap();
        let different_yaw = run_library_icon(&mut s, &json!({"item": "door:hinged", "yaw": 0.0, "cache": false})).unwrap();
        let different_pitch = run_library_icon(&mut s, &json!({"item": "door:hinged", "pitch": 0.0, "cache": false})).unwrap();
        let different_zoom = run_library_icon(&mut s, &json!({"item": "door:hinged", "zoom": 2.0, "cache": false})).unwrap();
        assert_ne!(base["hash"], different_size["hash"]);
        assert_ne!(base["hash"], different_yaw["hash"]);
        assert_ne!(base["hash"], different_pitch["hash"]);
        assert_ne!(base["hash"], different_zoom["hash"]);
    }

    #[test]
    fn hostile_json_is_refused() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let err = run_library_icon(&mut s, &json!(42)).unwrap_err();
        assert!(err.to_string().contains("object") || err.to_string().contains("parameters"));
        let err2 = run_library_icon(&mut s, &json!(null)).unwrap_err();
        assert!(err2.to_string().contains("object") || err2.to_string().contains("parameters"));
        let err3 = run_library_icon(&mut s, &json!(["array"])).unwrap_err();
        assert!(err3.to_string().contains("object") || err3.to_string().contains("parameters"));
    }

    #[test]
    fn both_item_and_category_are_refused() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let err = run_library_icon(&mut s, &json!({"item": "door:hinged", "category": "Furniture", "cache": false})).unwrap_err();
        assert!(err.to_string().contains("one of"));
    }

    #[test]
    fn neither_item_nor_category_is_refused() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let err = run_library_icon(&mut s, &json!({"cache": false})).unwrap_err();
        assert!(err.to_string().contains("one of"));
    }

    #[test]
    fn library_icon_draws_a_placed_window() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        s.execute("window", &json!({"wall": "w0", "offset": 5.0, "style": "casement"})).expect("window");
        let object_id = {
            let d = s.doc().expect("doc");
            let o = d.arch.openings.iter().find(|o| matches!(o.kind, OpeningKind::Window)).expect("window opening");
            format!("o{}", o.id.0)
        };
        let r = run_library_icon(&mut s, &json!({"object": object_id, "cache": false})).expect("object icon");
        assert_eq!(r["item"], object_id);
        assert_eq!(r["drawn"], "mesh");
    }

    #[test]
    fn library_icon_refuses_two_sources() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let err = run_library_icon(&mut s, &json!({"item": "door:hinged", "category": "Furniture", "cache": false})).unwrap_err();
        assert!(err.to_string().contains("give only one of item, category or object"), "{err}");
    }

    #[test]
    fn library_icon_refuses_an_unknown_object() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let err = run_library_icon(&mut s, &json!({"object": "o9", "cache": false})).unwrap_err();
        assert!(err.to_string().contains("no door or window o9"), "{err}");
    }

    #[test]
    fn molding_icon_is_deterministic_and_not_blank() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let a = run_library_icon(&mut s, &json!({"item": "molding:crown", "cache": false})).unwrap();
        let b = run_library_icon(&mut s, &json!({"item": "molding:crown", "cache": false})).unwrap();
        assert_eq!(a["png"], b["png"]);
        assert!(a["png"].as_str().is_some_and(|p| !p.is_empty()));
        let casing = run_library_icon(&mut s, &json!({"item": "molding:casing", "cache": false})).unwrap();
        assert_ne!(a["png"], casing["png"]);
        // Not blank: a profile sweep is drawn, so it differs from the flat grey of an empty category.
        let flat = run_library_icon(&mut s, &json!({"category": "User catalog", "cache": false})).unwrap();
        assert_ne!(a["png"], flat["png"]);
    }

    #[test]
    fn icon_hash_changes_with_size() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let base = run_library_icon(&mut s, &json!({"item": "door:hinged", "size": 128, "cache": false})).unwrap();
        let small = run_library_icon(&mut s, &json!({"item": "door:hinged", "size": 64, "cache": false})).unwrap();
        assert_ne!(base["hash"], small["hash"]);
    }

    #[test]
    fn icon_hash_changes_with_yaw() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let base = run_library_icon(&mut s, &json!({"item": "door:hinged", "yaw": -30.0, "cache": false})).unwrap();
        let turned = run_library_icon(&mut s, &json!({"item": "door:hinged", "yaw": 0.0, "cache": false})).unwrap();
        assert_ne!(base["hash"], turned["hash"]);
    }

    #[test]
    fn icon_hash_changes_with_pitch() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let base = run_library_icon(&mut s, &json!({"item": "door:hinged", "pitch": 25.0, "cache": false})).unwrap();
        let raised = run_library_icon(&mut s, &json!({"item": "door:hinged", "pitch": 45.0, "cache": false})).unwrap();
        assert_ne!(base["hash"], raised["hash"]);
    }

    #[test]
    fn icon_refuses_invalid_view_params() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        // Size too small
        let err = run_library_icon(&mut s, &json!({"item": "door:hinged", "size": 10, "cache": false})).unwrap_err();
        assert!(err.to_string().contains("size"), "Expected size error, got: {err}");

        // Size too large
        let err = run_library_icon(&mut s, &json!({"item": "door:hinged", "size": 1000, "cache": false})).unwrap_err();
        assert!(err.to_string().contains("size"), "Expected size error, got: {err}");

        // Pitch out of range
        let err = run_library_icon(&mut s, &json!({"item": "door:hinged", "pitch": 100.0, "cache": false})).unwrap_err();
        assert!(err.to_string().contains("pitch"), "Expected pitch error, got: {err}");

        // Zoom out of range
        let err = run_library_icon(&mut s, &json!({"item": "door:hinged", "zoom": 10.0, "cache": false})).unwrap_err();
        assert!(err.to_string().contains("zoom"), "Expected zoom error, got: {err}");
    }

    #[test]
    fn icon_material_without_spec_uses_image() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        // Find a material item that has an image but no spec (if any exist in sample set)
        // Or just test that a material with a spec renders as 'material'
        let material_ids: Vec<String> =
            s.library.items().iter().filter(|r| r.kind == ItemKind::Material && r.material.is_some()).map(|r| r.id.clone()).collect();
        for id in material_ids {
            let r = run_library_icon(&mut s, &json!({"item": id, "cache": false})).unwrap();
            assert_eq!(r["drawn"], "material", "Material with spec should be drawn as material");
        }

        // Test a material without a spec but with a file (if any)
        // The logic falls back to lib.image() which might fail if no readers, but testing::install_io sets them up.
        // If we find one without spec:
        let no_spec_ids: Vec<String> = s
            .library
            .items()
            .iter()
            .filter(|r| r.kind == ItemKind::Material && r.material.is_none() && r.file.is_some())
            .map(|r| r.id.clone())
            .collect();
        for id in no_spec_ids {
            let r = run_library_icon(&mut s, &json!({"item": id, "cache": false})).unwrap();
            assert_eq!(r["drawn"], "material", "Material with file should be drawn as material");
        }
    }

    #[test]
    fn icon_backdrop_color_is_solid() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        // backdrop:colour is a known built-in
        let r = run_library_icon(&mut s, &json!({"item": "backdrop:colour", "cache": false})).unwrap();
        assert_eq!(r["drawn"], "image", "Backdrop colour should be drawn as image");
        assert!(r["png"].as_str().is_some_and(|p| !p.is_empty()));
    }

    #[test]
    fn icon_molding_is_mesh_and_deterministic() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let id = "molding:crown";
        let r1 = run_library_icon(&mut s, &json!({"item": id, "cache": false})).unwrap();
        let r2 = run_library_icon(&mut s, &json!({"item": id, "cache": false})).unwrap();
        assert_eq!(r1["drawn"], "mesh", "Molding should be drawn as mesh");
        assert_eq!(r1["png"], r2["png"], "Molding icon should be deterministic");
        assert!(r1["png"].as_str().is_some_and(|p| !p.is_empty()));
    }

    #[test]
    fn icon_symbol_is_mesh() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        // Find a symbol item
        let symbol_ids: Vec<String> = s.library.items().iter().filter(|r| r.kind == ItemKind::Symbol).map(|r| r.id.clone()).take(1).collect();
        if let Some(id) = symbol_ids.first() {
            let r = run_library_icon(&mut s, &json!({"item": id, "cache": false})).unwrap();
            assert_eq!(r["drawn"], "mesh", "Symbol should be drawn as mesh");
            assert!(r["png"].as_str().is_some_and(|p| !p.is_empty()));
        }
    }

    /// A window icon served from the cache is the picture that was drawn for it, marks and all.
    #[test]
    fn a_window_icon_is_the_same_picture_from_the_cache() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let fresh = drawn(&mut s, "window:double-hung");
        let first = run_library_icon(&mut s, &json!({"item": "window:double-hung", "cache": true})).unwrap();
        let again = run_library_icon(&mut s, &json!({"item": "window:double-hung", "cache": true})).unwrap();
        assert_eq!(first["cached"], false);
        assert_eq!(again["cached"], true);
        assert_eq!(again["drawn"], "mesh");
        assert_eq!(again["png"], fresh["png"]);
    }

    #[test]
    fn library_icon_draws_a_placed_door() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        s.execute("door", &json!({"wall": "w0", "offset": 5.0, "style": "hinged"})).expect("door");
        let object_id = {
            let d = s.doc().expect("doc");
            let o = d.arch.openings.iter().find(|o| matches!(o.kind, OpeningKind::Door)).expect("door opening");
            format!("o{}", o.id.0)
        };
        let r = run_library_icon(&mut s, &json!({"object": object_id, "cache": false})).expect("object icon");
        assert_eq!(r["item"], object_id);
        assert_eq!(r["drawn"], "mesh");
    }

    #[test]
    fn library_icon_refuses_bad_object_id_format() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        for id in ["o", "o12a", "O0", "0", ""] {
            let err = run_library_icon(&mut s, &json!({"object": id, "cache": false})).unwrap_err();
            assert!(err.to_string().contains("no door or window"), "{id}: {err}");
        }
    }

    #[test]
    fn library_icon_object_cache_returns_same_bytes() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        s.execute("window", &json!({"wall": "w0", "offset": 5.0, "style": "casement"})).expect("window");
        let object_id = {
            let d = s.doc().expect("doc");
            let o = d.arch.openings.iter().find(|o| matches!(o.kind, OpeningKind::Window)).expect("window opening");
            format!("o{}", o.id.0)
        };
        let first = run_library_icon(&mut s, &json!({"object": object_id, "cache": true})).unwrap();
        let again = run_library_icon(&mut s, &json!({"object": object_id, "cache": true})).unwrap();
        assert_eq!(first["cached"], false);
        assert_eq!(again["cached"], true);
        assert_eq!(again["png"], first["png"]);
        assert_eq!(again["drawn"], "mesh");
    }

    #[test]
    fn library_icon_refuses_all_three_sources() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let err = run_library_icon(&mut s, &json!({"item": "door:hinged", "category": "Furniture", "object": "o0", "cache": false})).unwrap_err();
        assert!(err.to_string().contains("give only one of item, category or object"), "{err}");
    }

    #[test]
    fn library_icon_object_hash_differs_for_different_openings() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        s.execute("window", &json!({"wall": "w0", "offset": 3.0, "style": "casement"})).expect("window 1");
        s.execute("window", &json!({"wall": "w0", "offset": 7.0, "style": "double-hung"})).expect("window 2");
        let ids: Vec<String> = {
            let d = s.doc().expect("doc");
            d.arch.openings.iter().filter(|o| matches!(o.kind, OpeningKind::Window)).map(|o| format!("o{}", o.id.0)).collect()
        };
        assert_eq!(ids.len(), 2);
        let a = run_library_icon(&mut s, &json!({"object": ids[0], "cache": false})).unwrap();
        let b = run_library_icon(&mut s, &json!({"object": ids[1], "cache": false})).unwrap();
        assert_ne!(a["hash"], b["hash"]);
        assert_ne!(a["png"], b["png"]);
    }
}
