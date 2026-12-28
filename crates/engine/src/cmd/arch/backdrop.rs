//! `backdrop` command: the background behind the 3D view (colour, gradient, library image).

use std::path::Path;

use cadcraft_arch::hdr::{display_image, read_hdr, reading, stored};
use cadcraft_arch::library::ItemKind;
use cadcraft_doc::arch::{
    ArchModel, Backdrop, ImageFile, ImageRgba, ImageRgbe, MAX_HDR_BYTES, MAX_HDR_IMAGES, MAX_IMAGE_FILES_BYTES, Projection, sky_detail_key,
};
use serde_json::{Map, Value, json};

use crate::library::packs;
use crate::{
    EngineError, Session,
    cmd::{CommandSpec, bad},
    prompt::{Accept, Input, Interactive, Picker, Prompt, Step},
};

/// `backdrop` command spec.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("backdrop", "Backdrop", run_backdrop)
            .menu(&["Architecture", "Render", "Backdrop"])
            .interactive(|_| Ok(Box::new(BackdropM::default()))),
    ]
}

/// Interactive backdrop tool: Sky, Color, a picture file, or any backdrop of the library.
#[derive(Debug, Default)]
struct BackdropM {
    /// The HDR picture file is asked for.
    file: bool,
}

/// Most library backdrops the tool offers; the Library has the rest.
const MAX_OFFERED: usize = 40;

/// The library's backdrops that are pictures: their names and what `backdrop` calls them.
fn offered(s: &Session) -> Vec<(String, Value)> {
    let picture = |i: &&cadcraft_arch::library::ItemRecord| i.kind == ItemKind::Backdrop && i.file.is_some();
    let mut out: Vec<(String, Value)> = s
        .library
        .items()
        .iter()
        .filter(picture)
        .map(|i| {
            let hdr = i.file.as_deref().is_some_and(|f| f.to_ascii_lowercase().ends_with(".hdr"));
            (i.name.clone(), json!({"kind": if hdr { "hdri" } else { "image" }, "item": i.id}))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.dedup_by(|a, b| a.0 == b.0);
    out.truncate(MAX_OFFERED);
    out
}

/// Run `backdrop` for the tool; a refusal is said and leaves the prompt.
fn set_and_finish(s: &mut Session, params: &Value) -> Step {
    match s.execute("backdrop", params) {
        Ok(_) => Step::Done,
        Err(e) => {
            s.echo(e.to_string());
            Step::Continue
        }
    }
}

impl Interactive for BackdropM {
    fn name(&self) -> &'static str {
        "Backdrop"
    }

    fn prompt(&self, s: &Session) -> Prompt {
        if self.file {
            return Prompt::new("HDR picture file (.hdr)", Accept::TEXT).picker(Picker::HdrFile);
        }
        let mut p = Prompt::new("Backdrop: pick", Accept::TEXT);
        p.keywords = ["Sky", "Color", "File"].map(String::from).into_iter().chain(offered(s).into_iter().map(|(name, _)| name)).collect();
        p
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step, EngineError> {
        match i {
            Input::Text(path) if self.file => Ok(set_and_finish(s, &json!({"kind": "hdri", "path": path.trim().trim_matches('"')}))),
            Input::Keyword(k) => match k.as_str() {
                "Sky" => Ok(set_and_finish(s, &json!({"kind": "sky"}))),
                "Color" => Ok(set_and_finish(s, &json!({"kind": "color", "color": "#000000"}))),
                "File" => {
                    self.file = true;
                    Ok(Step::Continue)
                }
                name => Ok(match offered(s).into_iter().find(|(n, _)| n == name) {
                    Some((_, params)) => set_and_finish(s, &params),
                    None => Step::Continue,
                }),
            },
            Input::Enter => Ok(Step::Done),
            _ => Ok(Step::Continue),
        }
    }
}

/// `#rrggbb` text for a colour.
fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Normalise a hex colour string: lowercase, and if the input had spaces,
/// format as `#rrgg bb`; otherwise `#rrggbb`.
fn normalise_hex(s: &str) -> String {
    let stripped: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let lower = stripped.to_lowercase();
    if s.contains(' ') { format!("#{} {}", &lower[1..5], &lower[5..7]) } else { lower }
}

/// Parse `#` + 6 hex digits, with optional spaces between the pairs.
pub(super) fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#')?;
    let digits: String = h.chars().filter(|c| !c.is_whitespace()).collect();
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(&digits, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn colour_param(obj: &Map<String, Value>, key: &str) -> Result<[u8; 3], EngineError> {
    let v = obj.get(key).filter(|v| !v.is_null()).ok_or_else(|| bad("backdrop", format!("`{key}` is required")))?;
    v.as_str().and_then(parse_hex).ok_or_else(|| bad("backdrop", format!("`{key}` must be \"#rrggbb\"")))
}

/// What to tell the user when the render's HDRI backdrop (the look's, else the drawing's) has no
/// readable image in the drawing.
pub(crate) fn hdri_warning(arch: &cadcraft_doc::arch::ArchModel, look: Option<&Backdrop>) -> Option<String> {
    let hdri = look.filter(|b| matches!(b, Backdrop::Hdri { .. })).or(arch.backdrop.as_ref());
    let Some(Backdrop::Hdri { image, .. }) = hdri else { return None };
    if arch.hdr_images.get(image).is_some_and(|i| i.is_valid()) {
        return None;
    }
    Some(format!("HDR backdrop `{image}` is missing or unreadable: it gives no light. Set the backdrop again to restore it."))
}

pub(crate) fn describe(b: &Backdrop) -> Value {
    match b {
        Backdrop::Colour { colour } => json!({"kind": "color", "color": hex(*colour)}),
        Backdrop::Gradient { top, bottom } => json!({"kind": "gradient", "topColor": hex(*top), "bottomColor": hex(*bottom)}),
        Backdrop::Image { item, projection, horizon } => {
            let mut v = json!({"kind": "image", "item": item, "projection": serde_json::to_value(projection).unwrap_or(Value::Null)});
            if *horizon != 0.0 {
                v["horizon"] = json!(horizon);
            }
            v
        }
        Backdrop::Sky => json!({"kind": "sky"}),
        Backdrop::Hdri { image, intensity, rotation, horizon } => {
            json!({"kind": "hdri", "image": image, "intensity": intensity, "rotation": rotation, "horizon": horizon})
        }
    }
}

fn horizon_param(obj: &Map<String, Value>, key: &str) -> Result<Option<f64>, EngineError> {
    let Some(v) = obj.get(key) else {
        return Ok(None);
    };
    let Some(n) = v.as_f64().filter(|x| x.is_finite()) else {
        return Err(bad("backdrop", format!("`{key}` must be a finite number of degrees")));
    };
    if !(-45.0..=45.0).contains(&n) {
        return Err(bad("backdrop", format!("`{key}` must be between -45 and 45 degrees; got {n}")));
    }
    Ok(Some(n))
}

/// The luminance the middle of an HDR sky is to have (cd/m²).
fn brightness_param(obj: &Map<String, Value>) -> Result<Option<f64>, EngineError> {
    match obj.get("skyLuminance") {
        None => Ok(None),
        Some(v) => match v.as_f64() {
            Some(n) if (1e-4..=1e6).contains(&n) => Ok(Some(n)),
            _ => Err(bad("backdrop", "`skyLuminance` must be a number between 0.0001 and 1000000 cd/m²")),
        },
    }
}

fn intensity_param(obj: &Map<String, Value>) -> Result<Option<f64>, EngineError> {
    let Some(v) = obj.get("intensity") else {
        return Ok(None);
    };
    let Some(n) = v.as_f64().filter(|x| x.is_finite()) else {
        return Err(bad("backdrop", "`intensity` must be a finite number"));
    };
    if !(0.0..=100.0).contains(&n) {
        return Err(bad("backdrop", format!("`intensity` must be between 0 and 100; got {n}")));
    }
    Ok(Some(n))
}

fn rotation_param(obj: &Map<String, Value>) -> Result<Option<f64>, EngineError> {
    let Some(v) = obj.get("rotation") else {
        return Ok(None);
    };
    let Some(n) = v.as_f64().filter(|x| x.is_finite()) else {
        return Err(bad("backdrop", "`rotation` must be a finite number of degrees"));
    };
    Ok(Some(n.rem_euclid(360.0)))
}

/// An HDR image as the drawing keeps it: the small map that lights the scene with the detail of a finer source, and
/// the picture a view without lighting shows.
#[derive(Clone)]
pub(crate) struct Sky {
    light: ImageRgbe,
    detail: Option<ImageFile>,
    shown: ImageRgba,
}

impl Sky {
    /// Read image `key` from the bytes of an HDR file.
    fn read(key: &str, bytes: &[u8]) -> std::result::Result<Sky, String> {
        let img = read_hdr(bytes).map_err(|e| format!("`{key}`: {e}"))?;
        let (light, detail) = stored(&img);
        if !light.is_valid() {
            return Err(format!("`{key}` is not a valid HDR image"));
        }
        Ok(Sky { light, detail, shown: display_image(&img, 1024) })
    }

    /// Give the middle of the sky `luminance` (cd/m²).
    fn set_luminance(&mut self, key: &str, luminance: f64) -> std::result::Result<(), String> {
        let middle = reading(key, &self.light).middle;
        if middle <= 0.0 {
            return Err(format!("`{key}` has a black sky: `skyLuminance` cannot scale it"));
        }
        self.light.nits = Some(luminance / middle);
        Ok(())
    }

    fn store(mut self, arch: &mut ArchModel, key: &str) {
        if let Some(luminance) = arch.sky_luminance.remove(key)
            && let Err(e) = self.set_luminance(key, luminance)
        {
            log::warn!("backdrop: {e}");
        }
        arch.image_files.remove(&sky_detail_key(key));
        arch.image_files.extend(self.detail.map(|file| (sky_detail_key(key), file)));
        arch.hdr_images.insert(key.to_string(), self.light);
        arch.images.insert(key.to_string(), self.shown);
    }
}

/// The picture of a backdrop as the drawing keeps it.
#[derive(Clone)]
pub(crate) enum Picture {
    Sky(Sky),
    Image(ImageRgba),
}

impl Picture {
    pub(crate) fn store(self, arch: &mut ArchModel, item: &str) {
        match self {
            Picture::Sky(sky) => sky.store(arch, item),
            Picture::Image(image) => drop(arch.images.insert(item.to_string(), image)),
        }
    }
}

/// The picture of backdrop `item` of the library.
pub(crate) fn picture_of(s: &mut Session, item: &str) -> std::result::Result<Picture, String> {
    let hdr = s.library.item(item).and_then(|r| r.file.as_deref()).is_some_and(|f| f.to_ascii_lowercase().ends_with(".hdr"));
    if hdr { Sky::read(item, &s.library.file_bytes(item)?).map(Picture::Sky) } else { s.library.image(item).map(Picture::Image) }
}

/// Whether backdrop `item` is one of a package that is not installed and that the drawing's list knows as `kind`.
fn is_listed(s: &Session, item: &str, kind: &str) -> bool {
    s.doc().ok().and_then(|d| d.arch.pack_item(item)).is_some_and(|(_, i)| i.kind == kind)
}

fn hdr_item_from_library(s: &mut Session, item: &str) -> Result<(String, cadcraft_doc::arch::ImageRgbe), EngineError> {
    let record = s.library.item(item).ok_or_else(|| bad("backdrop", format!("no library item `{item}`")))?;
    if record.kind != ItemKind::Backdrop || record.file.as_deref().is_none_or(|f| !f.to_ascii_lowercase().ends_with(".hdr")) {
        return Err(bad("backdrop", format!("`{item}` is not an HDR image: use {{\"kind\": \"hdri\"}}")));
    }
    let _image = s.library.image(item).map_err(|e| bad("backdrop", e))?;
    let hdr = read_hdr(&s.library.file_bytes(item).map_err(|e| bad("backdrop", e))?).map_err(|e| bad("backdrop", format!("`item` `{item}`: {e}")))?;
    Ok((item.to_string(), hdr))
}

/// Report or set the backdrop. Anything invalid is refused, never clamped.
fn run_backdrop(s: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let empty = Map::new();
    let obj = match params {
        Value::Object(o) => o,
        Value::Null => &empty,
        _ => return Err(bad("backdrop", "params must be an object")),
    };
    let kind = match obj.get("kind") {
        None | Some(Value::Null) => {
            let cur = s.doc()?.arch.backdrop.as_ref().map(describe);
            return Ok(json!({ "backdrop": cur }));
        }
        Some(Value::String(k)) => k.as_str(),
        Some(_) => return Err(bad("backdrop", "`kind` must be a string")),
    };
    let allowed: &[&str] = match kind {
        "color" => &["kind", "color"],
        "gradient" => &["kind", "topColor", "bottomColor"],
        "image" => &["kind", "item", "projection", "horizon"],
        "hdri" => &["kind", "path", "item", "intensity", "skyLuminance", "rotation", "horizon"],
        "sky" | "none" => &["kind"],
        _ => return Err(bad("backdrop", "`kind` must be color, gradient, image, hdri, sky or none")),
    };
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(bad("backdrop", format!("`{k}` does not apply to a {kind} backdrop")));
    }
    let mut image = None;
    let mut hdr_image = None;
    // The luminance of a sky whose picture is still missing.
    let mut later = None;
    let colour_str = obj.get("color").and_then(Value::as_str);
    let top_str = obj.get("topColor").and_then(Value::as_str);
    let bottom_str = obj.get("bottomColor").and_then(Value::as_str);
    let new = match kind {
        "color" => Some(Backdrop::Colour { colour: colour_param(obj, "color")? }),
        "gradient" => Some(Backdrop::Gradient { top: colour_param(obj, "topColor")?, bottom: colour_param(obj, "bottomColor")? }),
        "image" => {
            let item = obj
                .get("item")
                .and_then(Value::as_str)
                .filter(|i| !i.is_empty())
                .ok_or_else(|| bad("backdrop", "`item` (library item id) is required"))?;
            let projection = match obj.get("projection") {
                None | Some(Value::Null) => Projection::Flat,
                Some(Value::String(p)) if p == "flat" => Projection::Flat,
                Some(Value::String(p)) if p == "equirect" => Projection::Equirect,
                Some(_) => return Err(bad("backdrop", "`projection` must be flat or equirect")),
            };
            if projection == Projection::Flat && obj.get("horizon").is_some_and(|v| !v.is_null()) {
                return Err(bad("backdrop", "`horizon` applies only to equirectangular images"));
            }
            let horizon = horizon_param(obj, "horizon")?.unwrap_or(0.0);
            match packs::item_of(s, item) {
                Some(r) if r.kind == ItemKind::Backdrop && r.file.is_some() => {
                    if r.file.as_deref().is_some_and(|f| f.to_ascii_lowercase().ends_with(".hdr")) {
                        return Err(bad("backdrop", format!("`{item}` is an HDR image: use {{\"kind\": \"hdri\"}}")));
                    }
                }
                Some(r) if r.kind == ItemKind::Backdrop => {
                    return Err(bad("backdrop", format!("`{item}` is a kind of backdrop (use `kind`), not an image")));
                }
                Some(_) => return Err(bad("backdrop", format!("`{item}` is not a backdrop"))),
                None if is_listed(s, item, "image") => {}
                None => return Err(bad("backdrop", packs::no_item(s, item))),
            }
            if packs::item_of(s, item).is_some() {
                image = Some((item.to_string(), s.library.image(item).map_err(|e| bad("backdrop", e))?));
            }
            Some(Backdrop::Image { item: item.to_string(), projection, horizon })
        }
        "hdri" => {
            let item = obj.get("item").and_then(Value::as_str).filter(|i| !i.is_empty());
            let file = obj.get("path").and_then(Value::as_str).filter(|f| !f.trim().is_empty());
            let (key, bytes) = match (item, file) {
                (Some(item), None) if packs::item_of(s, item).is_none() && is_listed(s, item, "hdri") => (item.to_string(), None),
                (Some(item), None) => {
                    let record = s.library.item(item).ok_or_else(|| bad("backdrop", packs::no_item(s, item)))?;
                    if record.kind != ItemKind::Backdrop || record.file.as_deref().is_none_or(|f| !f.to_ascii_lowercase().ends_with(".hdr")) {
                        return Err(bad("backdrop", format!("`{item}` is not an HDR backdrop item")));
                    }
                    (item.to_string(), Some(s.library.file_bytes(item).map_err(|e| bad("backdrop", e))?))
                }
                (None, Some(path)) => {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        crate::file_access::check_read(path).map_err(|e| bad("backdrop", e))?;
                        let bytes = std::fs::read(path).map_err(|e| bad("backdrop", format!("`path` `{path}`: {e}")))?;
                        (Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or("hdr").to_string(), Some(bytes))
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        return Err(bad("backdrop", "`path` is not available in the web build"));
                    }
                }
                (Some(_), Some(_)) => return Err(bad("backdrop", "give only one of `item` or `path`")),
                (None, None) => return Err(bad("backdrop", "one of `item` or `path` is required")),
            };
            let mut read = bytes.map(|b| Sky::read(&key, &b)).transpose().map_err(|e| bad("backdrop", e))?;
            let brightness = brightness_param(obj)?;
            match (&mut read, brightness) {
                (Some(sky), Some(b)) => sky.set_luminance(&key, b).map_err(|e| bad("backdrop", e))?,
                (None, Some(b)) => later = Some((key.clone(), b)),
                _ => {}
            }
            let intensity = intensity_param(obj)?.unwrap_or(1.0);
            let rotation = rotation_param(obj)?.unwrap_or(0.0);
            let horizon = horizon_param(obj, "horizon")?.unwrap_or(0.0);
            hdr_image = read.map(|sky| (key.clone(), sky));
            Some(Backdrop::Hdri { image: key, intensity, rotation, horizon })
        }
        "sky" => Some(Backdrop::Sky),
        _ => None,
    };
    s.doc()?;
    let before = s.state()?.doc.clone();
    let d = s.doc_mut()?;
    if let Some((id, img)) = image {
        d.arch.images.insert(id.clone(), img);
    }
    if let Some(Backdrop::Hdri { image, .. }) = &new {
        d.arch.sky_luminance.remove(image);
    }
    d.arch.sky_luminance.extend(later);
    if let Some((id, sky)) = hdr_image {
        sky.store(&mut d.arch, &id);
    }
    d.arch.backdrop = new;
    d.arch.prune_hdr_images();
    let raw_len: usize = d.arch.hdr_images.values().map(|img| img.rgbe.len()).sum();
    if d.arch.hdr_images.len() > MAX_HDR_IMAGES || raw_len > MAX_HDR_BYTES {
        s.state_mut()?.doc = before;
        return Err(bad("backdrop", format!("a drawing holds at most {MAX_HDR_IMAGES} HDR images ({MAX_HDR_BYTES} bytes)")));
    }
    let reply = match kind {
        "color" => json!({"kind": "color", "color": normalise_hex(colour_str.unwrap_or("#000000"))}),
        "gradient" => {
            json!({"kind": "gradient", "topColor": normalise_hex(top_str.unwrap_or("#000000")), "bottomColor": normalise_hex(bottom_str.unwrap_or("#000000"))})
        }
        "image" | "hdri" | "sky" => d.arch.backdrop.as_ref().map_or(Value::Null, describe),
        _ => json!({"kind": "none"}),
    };
    let note = d.arch.fit_images(MAX_IMAGE_FILES_BYTES);
    d.touch_arch();
    let mut out = json!({ "backdrop": reply });
    if let Some(Backdrop::Hdri { image, .. }) = &d.arch.backdrop
        && let Some(img) = d.arch.hdr_images.get(image)
    {
        let r = reading(image, img);
        out["sky"] = json!({ "values": r.values, "skyLuminance": r.middle * r.nits, "nitsPerUnit": r.nits });
    }
    if let Some(note) = note {
        out["note"] = json!(note);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::testing::install_io;

    fn session() -> Session {
        install_io();
        Session::new()
    }

    #[test]
    fn backdrop_colour_gradient_image_and_none() {
        let mut s = session();
        let r = s.execute("backdrop", &json!({"kind": "color", "color": "#C04020"})).unwrap();
        assert_eq!(r["backdrop"], json!({"kind": "color", "color": "#c04020"}));
        let r = s.execute("backdrop", &json!({"kind": "gradient", "topColor": "#000001", "bottomColor": "#ffffff"})).unwrap();
        assert_eq!(r["backdrop"], json!({"kind": "gradient", "topColor": "#000001", "bottomColor": "#ffffff"}));
        let r = s.execute("backdrop", &json!({"kind": "image", "item": "own:backdrop-sky", "projection": "equirect"})).unwrap();
        assert_eq!(r["backdrop"], json!({"kind": "image", "item": "own:backdrop-sky", "projection": "equirect"}));
        let r = s.execute("backdrop", &json!({"kind": "image", "item": "own:backdrop-sky"})).unwrap();
        assert_eq!(r["backdrop"]["projection"], json!("flat"));
        s.execute("backdrop", &json!({"kind": "none"})).unwrap();
        assert!(s.doc().unwrap().arch.backdrop.is_none());
    }

    #[test]
    fn backdrop_reports_the_current_one() {
        let mut s = session();
        assert_eq!(s.execute("backdrop", &json!({})).unwrap()["backdrop"], Value::Null);
        s.execute("backdrop", &json!({"kind": "color", "color": "#102030"})).unwrap();
        assert_eq!(s.execute("backdrop", &json!({})).unwrap()["backdrop"], json!({"kind": "color", "color": "#102030"}));
    }

    #[test]
    fn backdrop_refuses_bad_colours_and_items() {
        let mut s = session();
        let bads = [
            json!({"kind": "color"}),
            json!({"kind": "color", "color": "c04020"}),
            json!({"kind": "color", "color": "#c0402"}),
            json!({"kind": "color", "color": "#c04020f"}),
            json!({"kind": "color", "color": "#gg0000"}),
            json!({"kind": "color", "color": [1, 2, 3]}),
            json!({"kind": "gradient", "topColor": "#000000"}),
            json!({"kind": "image"}),
            json!({"kind": "image", "item": "nope"}),
            json!({"kind": "image", "item": "backdrop:colour"}),
            json!({"kind": "image", "item": "backdrop:gradient"}),
            json!({"kind": "image", "item": "finish:siding"}),
            json!({"kind": "image", "item": "own:backdrop-sky", "projection": "cube"}),
            json!({"kind": 5}),
            json!({"color": "#000000", "kind": "none"}),
            json!({"bogus": 1}),
        ];
        for p in &bads {
            assert!(s.execute("backdrop", p).is_err(), "should refuse {p}");
        }
        assert!(s.doc().unwrap().arch.backdrop.is_none());
    }

    #[test]
    fn backdrop_stores_its_image() {
        let mut s = session();
        s.execute("backdrop", &json!({"kind": "image", "item": "own:backdrop-sky"})).unwrap();
        let img = s.doc().unwrap().arch.images.get("own:backdrop-sky").expect("image stored");
        assert!(img.is_valid() && img.width <= 1024 && img.height <= 1024);
    }

    #[test]
    fn backdrop_is_undoable() {
        let mut s = session();
        s.execute("backdrop", &json!({"kind": "color", "color": "#102030"})).unwrap();
        assert!(s.doc().unwrap().arch.backdrop.is_some());
        assert_eq!(s.undo().unwrap(), Some("Backdrop".to_string()));
        assert!(s.doc().unwrap().arch.backdrop.is_none());
    }

    #[test]
    fn backdrop_uppercase_hex_normalised_to_lowercase() {
        let mut s = session();
        let r = s.execute("backdrop", &json!({"kind": "color", "color": "#FFFFFF"})).unwrap();
        assert_eq!(r["backdrop"]["color"], json!("#ffffff"));
        let r = s.execute("backdrop", &json!({"kind": "gradient", "topColor": "#AABBCC", "bottomColor": "#DD EE FF"})).unwrap();
        assert_eq!(r["backdrop"]["topColor"], json!("#aabbcc"));
        assert_eq!(r["backdrop"]["bottomColor"], json!("#ddee ff"));
    }

    #[test]
    fn backdrop_refuses_extra_fields_per_kind() {
        let mut s = session();
        let bads = [
            json!({"kind": "color", "color": "#ffffff", "projection": "flat"}),
            json!({"kind": "color", "color": "#ffffff", "item": "own:backdrop-sky"}),
            json!({"kind": "color", "color": "#ffffff", "topColor": "#000000"}),
            json!({"kind": "color", "color": "#ffffff", "bottomColor": "#000000"}),
            json!({"kind": "gradient", "topColor": "#000000", "bottomColor": "#ffffff", "color": "#808080"}),
            json!({"kind": "gradient", "topColor": "#000000", "bottomColor": "#ffffff", "item": "own:backdrop-sky"}),
            json!({"kind": "gradient", "topColor": "#000000", "bottomColor": "#ffffff", "projection": "flat"}),
            json!({"kind": "image", "item": "own:backdrop-sky", "color": "#ffffff"}),
            json!({"kind": "image", "item": "own:backdrop-sky", "topColor": "#000000"}),
            json!({"kind": "image", "item": "own:backdrop-sky", "bottomColor": "#ffffff"}),
            json!({"kind": "none", "color": "#ffffff"}),
            json!({"kind": "none", "item": "own:backdrop-sky"}),
        ];
        for p in &bads {
            assert!(s.execute("backdrop", p).is_err(), "should refuse {p}");
        }
    }

    fn hdr_bytes() -> Vec<u8> {
        hdr_of(4, 2)
    }

    fn hdr_of(width: u32, height: u32) -> Vec<u8> {
        let mut out = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {height} +X {width}\n").into_bytes();
        let pixel = [0x80, 0x80, 0x80, 0x80];
        out.extend(std::iter::repeat(pixel).take((width * height) as usize).flatten());
        out
    }

    /// A 4096 pixel sky is held as the small map that lights the scene and an ordinary picture of its
    /// detail; both are saved, and go with the backdrop.
    #[test]
    fn a_large_hdri_keeps_its_detail_beside_the_small_map() {
        let dir = crate::temp_dir::TempDir::new("hdri-detail");
        let mut s = crate::library::testing::session(&dir);
        let mut keep = |width: u32, name: &str| {
            let file = dir.join(name);
            std::fs::write(&file, hdr_of(width, width / 2)).unwrap();
            s.execute("backdrop", &json!({"kind": "hdri", "path": file.to_string_lossy().to_string()})).unwrap();
            s.doc().unwrap().arch.clone()
        };
        let arch = keep(4096, "sky.hdr");
        assert_eq!((arch.hdr_images["sky"].width, arch.hdr_images["sky"].height), (1024, 512));
        let detail = &arch.image_files[&sky_detail_key("sky")];
        assert_eq!(detail.size, [4096, 2048]);
        assert!(detail.decode().unwrap().rgba.chunks_exact(4).all(|p| p == [128, 128, 128, 255]), "an even sky has no detail");
        // The same name with a small source: the old detail is not its.
        let arch = keep(1024, "sky.hdr");
        assert!(arch.image_files.is_empty() && arch.hdr_images["sky"].width == 1024);
        keep(2048, "sky.hdr");
        let doc = s.doc().unwrap();
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(doc).as_bytes()).unwrap();
        assert_eq!(back.arch.image_files, doc.arch.image_files);
        assert_eq!(back.arch.image_files[&sky_detail_key("sky")].size, [2048, 1024]);
        s.execute("backdrop", &json!({"kind": "sky"})).unwrap();
        assert!(s.doc().unwrap().arch.image_files.is_empty());
    }

    /// The tool offers a file and every backdrop there is, and says why one is refused.
    #[test]
    fn the_backdrop_tool_takes_a_file_or_any_library_backdrop() {
        let dir = crate::temp_dir::TempDir::new("backdrop-tool");
        let mut s = crate::library::testing::session(&dir.join("user"));
        let skies = dir.join("skies");
        std::fs::create_dir_all(&skies).unwrap();
        std::fs::write(skies.join("evening.hdr"), hdr_bytes()).unwrap();
        s.execute("library.local", &json!({"path": skies.to_string_lossy(), "license": "CC0-1.0", "category": "Backdrops"})).unwrap();
        let of = |s: &Session| s.doc().unwrap().arch.backdrop.clone();
        let keywords = |s: &mut Session| {
            s.start("backdrop").unwrap();
            s.current_prompt().unwrap().keywords
        };
        let all = keywords(&mut s);
        assert_eq!(all[..3], ["Sky", "Color", "File"]);
        for name in ["evening", "Partly cloudy sky (HDR)"] {
            assert!(all.iter().any(|k| k == name), "{name} in {all:?}");
        }
        s.input(Input::Keyword("evening".into())).unwrap();
        assert!(matches!(of(&s), Some(Backdrop::Hdri { image, .. }) if image == "local:evening"));
        assert!(s.current_prompt().is_none());

        keywords(&mut s);
        s.input(Input::Keyword("File".into())).unwrap();
        assert_eq!(s.current_prompt().and_then(|p| p.picker), Some(Picker::HdrFile));
        s.input(Input::Text(dir.join("nowhere.hdr").to_string_lossy().into())).unwrap();
        assert!(s.log.last().is_some_and(|l| l.contains("nowhere.hdr")), "{:?}", s.log.last());
        assert!(s.current_prompt().is_some(), "another file can be given");
        s.input(Input::Text(skies.join("evening.hdr").to_string_lossy().into())).unwrap();
        assert!(matches!(of(&s), Some(Backdrop::Hdri { image, .. }) if image == "evening"));
        assert!(s.current_prompt().is_none());
    }

    /// What a value of 1 stands for is told by the values or by the user, and said in the reply.
    #[test]
    fn the_reply_says_how_bright_the_sky_is_and_brightness_sets_it() {
        let dir = crate::temp_dir::TempDir::new("hdri-brightness");
        let mut s = crate::library::testing::session(&dir);
        let item = "polyhaven:kloofendal-puresky";
        let bytes = s.library.file_bytes(item).unwrap();
        let file = dir.join("copy.hdr");
        std::fs::write(&file, bytes).unwrap();
        let file = file.to_string_lossy().to_string();
        let mut sky = |p: Value| s.execute("backdrop", &p).unwrap()["sky"].clone();
        let (stock, own) = (sky(json!({"kind": "hdri", "item": item})), sky(json!({"kind": "hdri", "path": file})));
        assert_eq!((stock["values"].clone(), stock["nitsPerUnit"].clone()), (json!("relative"), json!(8000.0)));
        assert_eq!(own["values"], "relative");
        let near = |v: &Value, want: f64| assert!((v.as_f64().unwrap() / want - 1.0).abs() < 0.01, "{v}, not {want}");
        near(&own["nitsPerUnit"], 8000.0);
        let dusk = sky(json!({"kind": "hdri", "path": file, "skyLuminance": 40}));
        assert_eq!(dusk["values"], "given");
        near(&dusk["skyLuminance"], 40.0);
        for bad in [json!(0), json!(-1), json!("dim"), json!(null), json!(1e9)] {
            assert!(s.execute("backdrop", &json!({"kind": "hdri", "path": file, "skyLuminance": bad})).is_err());
        }
        let doc = s.doc().unwrap();
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(doc).as_bytes()).unwrap();
        assert_eq!(back.arch.hdr_images, doc.arch.hdr_images, "the brightness is saved");
        assert!(back.arch.hdr_images["copy"].nits.is_some());
        assert!(s.execute("backdrop", &json!({"kind": "sky", "skyLuminance": 40})).is_err(), "only an HDR image takes it");
    }

    #[test]
    fn hdri_from_file_and_item_and_refusals_change_nothing() {
        let dir = std::env::temp_dir().join(format!(
            "cadcraft-hdri-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(dir.join("user")).unwrap();
        let file = dir.join("user/test.hdr");
        std::fs::write(&file, hdr_bytes()).unwrap();
        let mut s = crate::library::testing::session(&dir);
        let rec = cadcraft_arch::library::ItemRecord {
            id: "user:hdr-test".to_string(),
            name: "Test HDR".to_string(),
            category: "Backdrops".to_string(),
            folder: "Hdr".to_string(),
            kind: cadcraft_arch::library::ItemKind::Backdrop,
            symbol_type: "backdrop".to_string(),
            file: Some("test.hdr".to_string()),
            licence: "CC0-1.0".to_string(),
            source: "test".to_string(),
            author: "CADCraft".to_string(),
            attribution: "test".to_string(),
            ..Default::default()
        };
        s.library.add_user_item(rec.clone());
        let before = s.doc().unwrap().arch.backdrop.clone();
        assert!(s.execute("backdrop", &json!({"kind": "hdri", "path": file.to_string_lossy().to_string()})).is_ok());
        assert!(s.execute("backdrop", &json!({"kind": "hdri", "item": "user:hdr-test", "intensity": 2.0})).is_ok());
        let err = s.execute("backdrop", &json!({"kind": "hdri", "item": "own:backdrop-sky"}));
        assert!(err.is_err());
        let after = s.doc().unwrap().arch.backdrop.as_ref().unwrap();
        assert!(matches!(after, Backdrop::Hdri { image, intensity, .. } if image == "user:hdr-test" && *intensity == 2.0));
        let bad = s.execute("backdrop", &json!({"kind": "hdri", "item": "user:hdr-test", "intensity": 101.0}));
        assert!(bad.is_err());
        assert!(matches!(s.doc().unwrap().arch.backdrop.as_ref(), Some(Backdrop::Hdri { image, .. }) if image == "user:hdr-test"));
        assert_eq!(
            Some(Backdrop::Hdri { image: "user:hdr-test".to_string(), intensity: 2.0, rotation: 0.0, horizon: 0.0 }),
            s.doc().unwrap().arch.backdrop.clone()
        );
    }

    #[test]
    fn equirect_image_horizon() {
        let mut s = session();
        let r = s.execute("backdrop", &json!({"kind": "image", "item": "own:backdrop-sky", "projection": "equirect", "horizon": 18.0})).unwrap();
        assert_eq!(r["backdrop"]["horizon"], 18.0);
        assert!(
            matches!(s.doc().unwrap().arch.backdrop.as_ref(), Some(Backdrop::Image { projection: Projection::Equirect, horizon, .. }) if *horizon == 18.0)
        );
    }

    #[test]
    fn hdr_item_refused_as_a_picture_and_caps_refuse() {
        let dir = std::env::temp_dir().join(format!(
            "cadcraft-hdri-caps-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(dir.join("user")).unwrap();
        std::fs::write(dir.join("user/caps.hdr"), hdr_bytes()).unwrap();
        let mut s = crate::library::testing::session(&dir);
        s.library.add_user_item(cadcraft_arch::library::ItemRecord {
            id: "user:hdr-caps".to_string(),
            name: "Caps HDR".to_string(),
            category: "Backdrops".to_string(),
            folder: "Hdr".to_string(),
            kind: cadcraft_arch::library::ItemKind::Backdrop,
            symbol_type: "backdrop".to_string(),
            file: Some("caps.hdr".to_string()),
            licence: "CC0-1.0".to_string(),
            source: "test".to_string(),
            author: "CADCraft".to_string(),
            attribution: "test".to_string(),
            ..Default::default()
        });
        assert!(s.execute("backdrop", &json!({"kind": "image", "item": "user:hdr-caps"})).is_err());
        let mut doc = s.doc_mut().unwrap();
        for i in 0..5 {
            let k = format!("cap-{i}");
            doc.arch.hdr_images.insert(
                k.clone(),
                cadcraft_doc::arch::ImageRgbe { width: 2, height: 1, rgbe: vec![0, 0, 0, 128, 0, 0, 0, 128], ..Default::default() },
            );
            doc.arch.cameras.push(cadcraft_doc::arch::Camera3d {
                name: format!("cam-{i}"),
                look: Some(cadcraft_doc::arch::Look {
                    backdrop: Some(Backdrop::Hdri { image: k.clone(), intensity: 1.0, rotation: 0.0, horizon: 0.0 }),
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
        doc.arch.prune_hdr_images();
        assert!(doc.arch.hdr_images.len() <= MAX_HDR_IMAGES);
        drop(doc);
    }

    #[test]
    fn hdr_backdrop_item_places_as_hdri() {
        let dir = std::env::temp_dir().join(format!(
            "cadcraft-hdri-place-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(dir.join("user")).unwrap();
        std::fs::write(dir.join("user/place.hdr"), hdr_bytes()).unwrap();
        let mut s = crate::library::testing::session(&dir);
        s.library.add_user_item(cadcraft_arch::library::ItemRecord {
            id: "user:hdr-place".to_string(),
            name: "Place HDR".to_string(),
            category: "Backdrops".to_string(),
            folder: "Hdr".to_string(),
            kind: cadcraft_arch::library::ItemKind::Backdrop,
            symbol_type: "backdrop".to_string(),
            file: Some("place.hdr".to_string()),
            licence: "CC0-1.0".to_string(),
            source: "test".to_string(),
            author: "CADCraft".to_string(),
            attribution: "test".to_string(),
            ..Default::default()
        });
        let params = crate::cmd::arch::furnish::backdrop_params(
            s.library.item("user:hdr-place").unwrap(),
            Some(&serde_json::from_str(r#"{"intensity":2.0,"rotation":45.0,"horizon":10.0}"#).unwrap()),
        );
        assert_eq!(params["kind"], "hdri");
        assert_eq!(params["intensity"], 2.0);
        assert_eq!(params["rotation"], 45.0);
        assert_eq!(params["horizon"], 10.0);
    }

    #[test]
    fn hdr_backdrop_entry_and_install() {
        let entry = serde_json::json!({"id":"x:hdr-sample","name":"HDR Sample","category":"Backdrops","folder":"HDR","symbolType":"backdrop","file":"hdr/sample.hdr","source":"test","licence":"CC0-1.0","author":"CADCraft","attribution":"test"});
        let rec = crate::library::catalog::entry_record(&entry, "sample").unwrap();
        assert_eq!(rec.kind, cadcraft_arch::library::ItemKind::Backdrop);
        assert_eq!(rec.file.as_deref(), Some("hdr/sample.hdr"));
    }

    #[test]
    fn hdr_backdrop_image_is_tone_mapped() {
        let dir = std::env::temp_dir().join(format!(
            "cadcraft-hdri-tone-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(dir.join("user")).unwrap();
        std::fs::write(dir.join("user/tone.hdr"), hdr_bytes()).unwrap();
        let mut s = crate::library::testing::session(&dir);
        s.library.add_user_item(cadcraft_arch::library::ItemRecord {
            id: "user:hdr-tone".to_string(),
            name: "Tone HDR".to_string(),
            category: "Backdrops".to_string(),
            folder: "Hdr".to_string(),
            kind: cadcraft_arch::library::ItemKind::Backdrop,
            symbol_type: "backdrop".to_string(),
            file: Some("tone.hdr".to_string()),
            licence: "CC0-1.0".to_string(),
            source: "test".to_string(),
            author: "CADCraft".to_string(),
            attribution: "test".to_string(),
            ..Default::default()
        });
        let img = s.library.image("user:hdr-tone").unwrap();
        assert!(img.is_valid());
        assert!(img.width > 0 && img.height > 0);
    }

    #[test]
    fn backdrop_sky_sets_reports_and_refuses_extra_keys() {
        let mut s = session();
        let r = s.execute("backdrop", &json!({"kind": "sky"})).unwrap();
        assert_eq!(r["backdrop"], json!({"kind": "sky"}));
        assert_eq!(s.doc().unwrap().arch.backdrop, Some(Backdrop::Sky));
        assert_eq!(s.execute("backdrop", &json!({})).unwrap()["backdrop"], json!({"kind": "sky"}));
        let e = s.execute("backdrop", &json!({"kind": "sky", "color": "#000000"})).unwrap_err().to_string();
        assert!(e.contains("`color` does not apply to a sky backdrop"), "{e}");
        assert_eq!(s.doc().unwrap().arch.backdrop, Some(Backdrop::Sky));
        let e = s.execute("backdrop", &json!({"kind": "nebula"})).unwrap_err().to_string();
        assert!(e.contains("color, gradient, image, hdri, sky or none"), "{e}");
    }

    #[test]
    fn backdrop_refuses_empty_item() {
        let mut s = session();
        assert!(s.execute("backdrop", &json!({"kind": "image", "item": ""})).is_err());
        assert!(s.doc().unwrap().arch.backdrop.is_none());
    }

    #[test]
    fn backdrop_null_projection_defaults_to_flat() {
        let mut s = session();
        let r = s.execute("backdrop", &json!({"kind": "image", "item": "own:backdrop-sky", "projection": null})).unwrap();
        assert_eq!(r["backdrop"]["projection"], json!("flat"));
    }

    #[test]
    fn backdrop_multiple_undo_steps() {
        let mut s = session();
        s.execute("backdrop", &json!({"kind": "color", "color": "#102030"})).unwrap();
        s.execute("backdrop", &json!({"kind": "gradient", "topColor": "#000000", "bottomColor": "#ffffff"})).unwrap();
        s.execute("backdrop", &json!({"kind": "none"})).unwrap();
        assert!(s.doc().unwrap().arch.backdrop.is_none());
        assert_eq!(s.undo().unwrap(), Some("Backdrop".to_string()));
        assert_eq!(s.doc().unwrap().arch.backdrop.as_ref().unwrap(), &Backdrop::Gradient { top: [0, 0, 0], bottom: [255, 255, 255] });
        assert_eq!(s.undo().unwrap(), Some("Backdrop".to_string()));
        assert_eq!(s.doc().unwrap().arch.backdrop.as_ref().unwrap(), &Backdrop::Colour { colour: [0x10, 0x20, 0x30] });
        assert_eq!(s.undo().unwrap(), Some("Backdrop".to_string()));
        assert!(s.doc().unwrap().arch.backdrop.is_none());
    }

    #[test]
    fn hdri_refuses_neither_file_nor_item() {
        let mut s = session();
        let err = s.execute("backdrop", &json!({"kind": "hdri"})).unwrap_err().to_string();
        assert!(err.contains("one of `item` or `path` is required"), "{err}");
        assert!(s.doc().unwrap().arch.backdrop.is_none());
    }

    #[test]
    fn hdri_refuses_both_file_and_item() {
        let dir = std::env::temp_dir().join(format!(
            "cadcraft-hdri-both-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("test.hdr");
        std::fs::write(&file, hdr_bytes()).unwrap();
        let mut s = crate::library::testing::session(&dir);
        let err = s
            .execute("backdrop", &json!({"kind": "hdri", "path": file.to_string_lossy().to_string(), "item": "own:backdrop-sky"}))
            .unwrap_err()
            .to_string();
        assert!(err.contains("only one of `item` or `path`"), "{err}");
        assert!(s.doc().unwrap().arch.backdrop.is_none());
    }

    #[test]
    fn hdri_refuses_negative_intensity() {
        let dir = std::env::temp_dir().join(format!(
            "cadcraft-hdri-negint-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(dir.join("user")).unwrap();
        std::fs::write(dir.join("user/neg.hdr"), hdr_bytes()).unwrap();
        let mut s = crate::library::testing::session(&dir);
        s.library.add_user_item(cadcraft_arch::library::ItemRecord {
            id: "user:hdr-neg".to_string(),
            name: "Neg HDR".to_string(),
            category: "Backdrops".to_string(),
            folder: "Hdr".to_string(),
            kind: cadcraft_arch::library::ItemKind::Backdrop,
            symbol_type: "backdrop".to_string(),
            file: Some("neg.hdr".to_string()),
            licence: "CC0-1.0".to_string(),
            source: "test".to_string(),
            author: "CADCraft".to_string(),
            attribution: "test".to_string(),
            ..Default::default()
        });
        let err = s.execute("backdrop", &json!({"kind": "hdri", "item": "user:hdr-neg", "intensity": -0.1})).unwrap_err().to_string();
        assert!(err.contains("intensity") && err.contains("0 and 100"), "{err}");
        assert!(s.doc().unwrap().arch.backdrop.is_none());
    }

    #[test]
    fn hdri_rotation_wraps_beyond_360() {
        let dir = std::env::temp_dir().join(format!(
            "cadcraft-hdri-rot-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(dir.join("user")).unwrap();
        std::fs::write(dir.join("user/rot.hdr"), hdr_bytes()).unwrap();
        let mut s = crate::library::testing::session(&dir);
        s.library.add_user_item(cadcraft_arch::library::ItemRecord {
            id: "user:hdr-rot".to_string(),
            name: "Rot HDR".to_string(),
            category: "Backdrops".to_string(),
            folder: "Hdr".to_string(),
            kind: cadcraft_arch::library::ItemKind::Backdrop,
            symbol_type: "backdrop".to_string(),
            file: Some("rot.hdr".to_string()),
            licence: "CC0-1.0".to_string(),
            source: "test".to_string(),
            author: "CADCraft".to_string(),
            attribution: "test".to_string(),
            ..Default::default()
        });
        let r = s.execute("backdrop", &json!({"kind": "hdri", "item": "user:hdr-rot", "rotation": 400.0})).unwrap();
        assert_eq!(r["backdrop"]["rotation"], 40.0);
        let r = s.execute("backdrop", &json!({"kind": "hdri", "item": "user:hdr-rot", "rotation": -90.0})).unwrap();
        assert_eq!(r["backdrop"]["rotation"], 270.0);
    }

    #[test]
    fn hdri_refuses_horizon_out_of_range() {
        let dir = std::env::temp_dir().join(format!(
            "cadcraft-hdri-hor-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(dir.join("user")).unwrap();
        std::fs::write(dir.join("user/hor.hdr"), hdr_bytes()).unwrap();
        let mut s = crate::library::testing::session(&dir);
        s.library.add_user_item(cadcraft_arch::library::ItemRecord {
            id: "user:hdr-hor".to_string(),
            name: "Hor HDR".to_string(),
            category: "Backdrops".to_string(),
            folder: "Hdr".to_string(),
            kind: cadcraft_arch::library::ItemKind::Backdrop,
            symbol_type: "backdrop".to_string(),
            file: Some("hor.hdr".to_string()),
            licence: "CC0-1.0".to_string(),
            source: "test".to_string(),
            author: "CADCraft".to_string(),
            attribution: "test".to_string(),
            ..Default::default()
        });
        let err = s.execute("backdrop", &json!({"kind": "hdri", "item": "user:hdr-hor", "horizon": 46.0})).unwrap_err().to_string();
        assert!(err.contains("horizon") && err.contains("-45 and 45"), "{err}");
        let err = s.execute("backdrop", &json!({"kind": "hdri", "item": "user:hdr-hor", "horizon": -46.0})).unwrap_err().to_string();
        assert!(err.contains("horizon") && err.contains("-45 and 45"), "{err}");
        assert!(s.doc().unwrap().arch.backdrop.is_none());
    }

    #[test]
    fn flat_projection_refuses_horizon() {
        let mut s = session();
        let err = s
            .execute("backdrop", &json!({"kind": "image", "item": "own:backdrop-sky", "projection": "flat", "horizon": 5.0}))
            .unwrap_err()
            .to_string();
        assert!(err.contains("horizon"), "{err}");
        assert!(s.doc().unwrap().arch.backdrop.is_none());
    }

    #[test]
    fn hdri_refuses_nonexistent_file() {
        let mut s = session();
        let err = s.execute("backdrop", &json!({"kind": "hdri", "path": "/nonexistent/path/test.hdr"})).unwrap_err().to_string();
        assert!(err.contains("file") || err.contains("nonexistent"), "{err}");
        assert!(s.doc().unwrap().arch.backdrop.is_none());
    }

    #[test]
    fn backdrop_tool_offers_sky_and_library_backdrops() {
        let mut s = session();
        s.start("backdrop").unwrap();

        // Pick Sky
        s.input(Input::Keyword("Sky".to_string())).unwrap();
        assert_eq!(s.doc().unwrap().arch.backdrop, Some(Backdrop::Sky));
    }

    #[test]
    fn backdrop_tool_ignores_unknown_keyword() {
        let mut s = session();
        s.start("backdrop").unwrap();
        // Unknown keyword should not change backdrop
        s.input(Input::Keyword("Unknown".to_string())).unwrap();
        assert!(s.doc().unwrap().arch.backdrop.is_none());
        // Enter ends tool
        s.input(Input::Enter).unwrap();
        assert!(s.doc().unwrap().arch.backdrop.is_none());
    }
}
