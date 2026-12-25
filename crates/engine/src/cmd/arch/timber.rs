//! The parameters and inspect fields of what a post or a beam carries beyond its plain prism:
//! piers, taper, trim and pairs; shaped ends, arches and braces.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{ArchShape, Beam, BeamArch, BeamEnd, BeamParts, Brace, BraceShape, Pier, Post, PostParts, PostShape};
use serde_json::{Map, Value, json};

use super::framing::{material_key, number};
use crate::Result;
use crate::cmd::bad;

/// The ready-made posts `style` names.
pub(super) const POST_STYLES: [&str; 5] = ["plain", "craftsman", "round", "boxed", "paired"];

/// The parameters of a post's parts, for the command list.
macro_rules! post_parts_doc {
    () => {
        "style?: plain | craftsman | round | boxed | paired, topSize?: m, base?: m, capital?: m, projection?: m, trimMaterial?: key | null, pair?: m (between two shafts), pierHeight?: m (0: none), pierWidth?: m, pierCap?: m, capOverhang?: m, pierMaterial?: key | null, capMaterial?: key | null"
    };
}
/// The parameters of a beam's parts, for the command list.
macro_rules! beam_parts_doc {
    () => {
        "ends?: square | bevel | cloudLift | scroll, overhang?: m, arch?: none | segment | round | ellipse | tudor, archRise?: m, archDepth?: m, archWidth?: m (0: the beam's), archOpen?: bool, keystone?: m, archMaterial?: key | null, keystoneMaterial?: key | null, brace?: none | straight | curved | bracket | corbel, braceReach?: m, braceDrop?: m, braceSize?: m, braceWidth?: m, braceMaterial?: key | null"
    };
}
pub(super) use {beam_parts_doc, post_parts_doc};

fn set(cmd: &str, p: &Value, key: &str, slot: &mut f64) -> Result<()> {
    *slot = number(cmd, p, key)?.unwrap_or(*slot);
    Ok(())
}

fn set_material(cmd: &str, p: &Value, key: &str, slot: &mut Option<String>) -> Result<()> {
    if let Some(m) = material_key(cmd, p, key)? {
        *slot = m;
    }
    Ok(())
}

/// The word under `key`, or `None` when it is not given.
fn word<'a>(cmd: &str, p: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => v.as_str().map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a word"))),
    }
}

/// Whether any of `keys` is given a value.
fn any(p: &Value, keys: &[&str]) -> bool {
    keys.iter().any(|k| p.get(*k).is_some_and(|v| !v.is_null()))
}

/// Give `post` the shape, sizes and materials of the ready-made post `style`.
fn apply_style(cmd: &str, style: &str, post: &mut Post) -> Result<()> {
    let own = |key: &str| Some(key.to_string());
    let pier = |width: f64, height: f64| Pier {
        width,
        height: height.min(0.35 * post.height),
        cap: 0.08,
        cap_overhang: 0.05,
        material: own("finish:brick"),
        cap_material: own("finish:concrete"),
    };
    let trim = |base: f64, capital: f64, projection: f64| PostParts { base, capital, projection, ..Default::default() };
    let plain = Post::default();
    let (shape, size, parts) = match style.trim().to_ascii_lowercase().as_str() {
        "plain" => (PostShape::Square, plain.size, PostParts::default()),
        "craftsman" => (PostShape::Square, 0.34, PostParts { pier: Some(pier(0.55, 0.8)), top_size: 0.22, ..trim(0.0, 0.12, 0.03) }),
        "round" => (PostShape::Round, 0.26, PostParts { top_size: 0.22, ..trim(0.12, 0.12, 0.04) }),
        "boxed" => (PostShape::Square, 0.2, trim(0.22, 0.16, 0.02)),
        "paired" => (PostShape::Square, 0.14, PostParts { pier: Some(pier(0.45, 0.8)), pair: 0.28, ..trim(0.1, 0.1, 0.02) }),
        _ => return Err(bad(cmd, format!("`style` must be one of {}", POST_STYLES.join(", ")))),
    };
    (post.shape, post.size, post.parts) = (shape, size, parts);
    Ok(())
}

/// Fill the parts of `post` from the params.
pub(super) fn post_parts(cmd: &str, p: &Value, post: &mut Post) -> Result<()> {
    if let Some(style) = word(cmd, p, "style")? {
        apply_style(cmd, style, post)?;
    }
    let parts = &mut post.parts;
    set(cmd, p, "topSize", &mut parts.top_size)?;
    set(cmd, p, "base", &mut parts.base)?;
    set(cmd, p, "capital", &mut parts.capital)?;
    set(cmd, p, "projection", &mut parts.projection)?;
    set(cmd, p, "pair", &mut parts.pair)?;
    set_material(cmd, p, "trimMaterial", &mut parts.trim_material)?;
    if number(cmd, p, "pierHeight")? == Some(0.0) {
        parts.pier = None;
    } else if parts.pier.is_some() || any(p, &["pierHeight", "pierWidth", "pierCap", "capOverhang", "pierMaterial", "capMaterial"]) {
        let pier = parts.pier.get_or_insert_with(Pier::default);
        set(cmd, p, "pierWidth", &mut pier.width)?;
        set(cmd, p, "pierHeight", &mut pier.height)?;
        set(cmd, p, "pierCap", &mut pier.cap)?;
        set(cmd, p, "capOverhang", &mut pier.cap_overhang)?;
        set_material(cmd, p, "pierMaterial", &mut pier.material)?;
        set_material(cmd, p, "capMaterial", &mut pier.cap_material)?;
    }
    Ok(())
}

const ARCH_KEYS: [&str; 7] = ["archRise", "archDepth", "archWidth", "archOpen", "keystone", "archMaterial", "keystoneMaterial"];
const BRACE_KEYS: [&str; 5] = ["braceReach", "braceDrop", "braceSize", "braceWidth", "braceMaterial"];

/// Fill the parts of `beam` from the params. `arch` and `brace` are `none` or a shape; their sizes
/// need one of them to be there.
pub(super) fn beam_parts(cmd: &str, p: &Value, beam: &mut Beam) -> Result<()> {
    let parts = &mut beam.parts;
    if let Some(w) = word(cmd, p, "ends")? {
        parts.ends = BeamEnd::parse(w).ok_or_else(|| bad(cmd, "`ends` must be square, bevel, cloudLift or scroll"))?;
    }
    set(cmd, p, "overhang", &mut parts.overhang)?;
    match word(cmd, p, "arch")? {
        Some(w) if w.trim().eq_ignore_ascii_case("none") => parts.arch = None,
        Some(w) => {
            let shape = ArchShape::parse(w).ok_or_else(|| bad(cmd, "`arch` must be none, segment, round, ellipse or tudor"))?;
            parts.arch.get_or_insert_with(BeamArch::default).shape = shape;
        }
        None => {}
    }
    match word(cmd, p, "brace")? {
        Some(w) if w.trim().eq_ignore_ascii_case("none") => parts.brace = None,
        Some(w) => {
            let shape = BraceShape::parse(w).ok_or_else(|| bad(cmd, "`brace` must be none, straight, curved, bracket or corbel"))?;
            parts.brace.get_or_insert_with(Brace::default).shape = shape;
        }
        None => {}
    }
    match &mut parts.arch {
        Some(a) => {
            set(cmd, p, "archRise", &mut a.rise)?;
            set(cmd, p, "archDepth", &mut a.depth)?;
            set(cmd, p, "archWidth", &mut a.width)?;
            set(cmd, p, "keystone", &mut a.keystone)?;
            if let Some(v) = p.get("archOpen").filter(|v| !v.is_null()) {
                a.open = v.as_bool().ok_or_else(|| bad(cmd, "`archOpen` must be true or false"))?;
            }
            set_material(cmd, p, "archMaterial", &mut a.material)?;
            set_material(cmd, p, "keystoneMaterial", &mut a.keystone_material)?;
        }
        None if any(p, &ARCH_KEYS) => return Err(bad(cmd, "the beam has no arch: give `arch` a shape first")),
        None => {}
    }
    match &mut parts.brace {
        Some(b) => {
            set(cmd, p, "braceReach", &mut b.reach)?;
            set(cmd, p, "braceDrop", &mut b.drop)?;
            set(cmd, p, "braceSize", &mut b.size)?;
            set(cmd, p, "braceWidth", &mut b.width)?;
            set_material(cmd, p, "braceMaterial", &mut b.material)?;
        }
        None if any(p, &BRACE_KEYS) => return Err(bad(cmd, "the beam has no braces: give `brace` a shape first")),
        None => {}
    }
    Ok(())
}

/// Refuse an arch or braces that do not fit between the posts of `beam`.
pub(super) fn check_fit(cmd: &str, model: &ArchModel, beam: &Beam) -> Result<()> {
    if beam.parts.arch.is_none() && beam.parts.brace.is_none() {
        return Ok(());
    }
    cadcraft_arch::timber::check_parts(model, beam).map_err(|e| bad(cmd, e))
}

fn add(row: &mut Value, more: Value) {
    if let (Some(row), Value::Object(more)) = (row.as_object_mut(), more) {
        row.extend::<Map<String, Value>>(more);
    }
}

/// Add the parts of a post that has any to its inspect row.
pub(super) fn post_fields(row: &mut Value, parts: &PostParts) {
    if parts.is_plain() {
        return;
    }
    add(
        row,
        json!({
            "topSize": parts.top_size, "base": parts.base, "capital": parts.capital, "projection": parts.projection,
            "trimMaterial": parts.trim_material, "pair": parts.pair,
        }),
    );
    if let Some(p) = &parts.pier {
        add(
            row,
            json!({
                "pierWidth": p.width, "pierHeight": p.height, "pierCap": p.cap, "capOverhang": p.cap_overhang,
                "pierMaterial": p.material, "capMaterial": p.cap_material,
            }),
        );
    }
}

/// Add the parts of a beam that has any to its inspect row.
pub(super) fn beam_fields(row: &mut Value, parts: &BeamParts) {
    if parts.is_plain() {
        return;
    }
    let arch = parts.arch.as_ref().map_or("none", |a| a.shape.key());
    let brace = parts.brace.as_ref().map_or("none", |b| b.shape.key());
    add(row, json!({ "ends": parts.ends.key(), "overhang": parts.overhang, "arch": arch, "brace": brace }));
    if let Some(a) = &parts.arch {
        add(
            row,
            json!({
                "archRise": a.rise, "archDepth": a.depth, "archWidth": a.width, "archOpen": a.open, "keystone": a.keystone,
                "archMaterial": a.material, "keystoneMaterial": a.keystone_material,
            }),
        );
    }
    if let Some(b) = &parts.brace {
        add(
            row,
            json!({
                "braceReach": b.reach, "braceDrop": b.drop, "braceSize": b.size, "braceWidth": b.width, "braceMaterial": b.material,
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use crate::prompt::Input;
    use cadcraft_doc::arch::{ArchId, beam_handle, post_handle};
    use cadcraft_geom::Vec2;
    use serde_json::{Value, json};

    fn porch() -> Session {
        let mut s = Session::new();
        for x in [0.0, 3.0] {
            s.execute("post", &json!({ "at": [x, 0.0], "style": "craftsman" })).unwrap();
        }
        s.execute("beam", &json!({ "from": [0.0, 0.0], "to": [3.0, 0.0], "arch": "tudor", "archRise": 0.5, "keystone": 0.15 })).unwrap();
        s
    }

    fn rows(s: &mut Session) -> Value {
        s.execute("arch.inspect", &json!({ "posts": true, "beams": true })).unwrap()
    }

    #[test]
    fn a_style_fills_the_parts_and_a_number_beside_it_wins() {
        let mut s = porch();
        s.execute("post", &json!({ "at": [6.0, 0.0], "style": "craftsman", "pierHeight": 0.6, "capMaterial": null })).unwrap();
        let v = rows(&mut s);
        assert_eq!(v["posts"][0]["pierMaterial"], "finish:brick");
        assert_eq!((&v["posts"][2]["pierHeight"], &v["posts"][2]["capMaterial"]), (&json!(0.6), &Value::Null));
        assert_eq!(v["beams"][0]["arch"], "tudor");
        // Back to a plain post: no part is left.
        s.execute("post.edit", &json!({ "id": "pt0", "style": "plain" })).unwrap();
        assert!(rows(&mut s)["posts"][0].get("pierHeight").is_none());
        assert!(s.doc().unwrap().arch.posts[0].parts.is_plain());
        s.execute("post.edit", &json!({ "id": "pt1", "pierHeight": 0 })).unwrap();
        assert!(s.doc().unwrap().arch.posts[1].parts.pier.is_none());
    }

    #[test]
    fn what_does_not_fit_is_refused_and_changes_nothing() {
        let mut s = porch();
        let before = s.doc().unwrap().arch.clone();
        for (cmd, p) in [
            ("post", json!({ "at": [1, 1], "style": "gothic" })),
            ("post", json!({ "at": [1, 1], "style": "craftsman", "pierHeight": 3 })),
            ("post", json!({ "at": [1, 1], "pair": 0.05 })),
            ("post.edit", json!({ "id": "pt0", "topSize": -1 })),
            ("beam.edit", json!({ "id": "bm0", "archRise": 1.4 })),
            ("beam.edit", json!({ "id": "bm0", "brace": "curved" })),
            ("beam.edit", json!({ "id": "bm0", "braceReach": 0.2 })),
            ("beam.edit", json!({ "id": "bm0", "arch": "none", "brace": "curved", "braceReach": 1.5 })),
            ("beam.edit", json!({ "id": "bm0", "ends": "round" })),
            ("beam.edit", json!({ "id": "bm0", "through": [1.5, 1.0] })),
            ("beam", json!({ "from": [0, 5], "to": [4, 5], "arch": "round" })),
        ] {
            assert!(s.execute(cmd, &p).is_err(), "{cmd} {p}");
            assert_eq!(s.doc().unwrap().arch, before, "{cmd} {p}");
        }
        s.execute("beam.edit", &json!({ "id": "bm0", "arch": "none", "brace": "curved", "ends": "scroll", "overhang": 0.3 })).unwrap();
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch, before, "one undo step");
    }

    #[test]
    fn copies_and_mirrors_carry_the_parts() {
        let mut s = porch();
        let hs = json!([post_handle(ArchId(0)).hex(), post_handle(ArchId(1)).hex(), beam_handle(ArchId(0)).hex()]);
        s.execute("copy", &json!({ "handles": hs, "delta": [0.0, 4.0] })).unwrap();
        s.execute("mirror", &json!({ "handles": hs, "p1": [0.0, -1.0], "p2": [1.0, -1.0] })).unwrap();
        let arch = &s.doc().unwrap().arch;
        assert_eq!((arch.posts.len(), arch.beams.len()), (6, 3));
        assert!(arch.posts.iter().all(|p| p.parts == arch.posts[0].parts) && arch.beams.iter().all(|b| b.parts == arch.beams[0].parts));
        assert!((arch.posts[4].at.y + 2.0).abs() < 1e-9);
    }

    #[test]
    fn the_tools_take_a_style_an_arch_and_braces() {
        let mut s = Session::new();
        s.start("post").unwrap();
        for t in ["sTyle", "Craftsman"] {
            s.input(Input::Text(t.into())).unwrap();
        }
        for x in [0.0, 3.0, 6.0] {
            s.input(Input::Point(Vec2::new(x, 0.0))).unwrap();
        }
        s.input(Input::Enter).unwrap();
        s.start("beam").unwrap();
        for t in ["Under", "Ellipse"] {
            s.input(Input::Text(t.into())).unwrap();
        }
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(3.0, 0.0))).unwrap();
        for t in ["Under", "Curved"] {
            s.input(Input::Text(t.into())).unwrap();
        }
        s.input(Input::Point(Vec2::new(6.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let v = rows(&mut s);
        assert_eq!(v["posts"][2]["pierMaterial"], "finish:brick");
        assert_eq!((&v["beams"][0]["arch"], &v["beams"][1]["arch"], &v["beams"][1]["brace"]), (&json!("ellipse"), &json!("none"), &json!("curved")));
    }
}
