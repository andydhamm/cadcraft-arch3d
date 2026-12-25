//! The Properties rows of a post's and a beam's parts: only the ones the object has, with the row
//! that adds or takes away each kind of part always there.

use cadcraft_doc::arch::{Beam, Post};
use serde_json::{Value, json};

use super::arch_fields::{
    ArchField,
    Input::{self, Bool, Choice, Length, Text},
};

type Row = (&'static str, &'static str, Value, Input);

fn rows(command: &'static str, list: Vec<Row>) -> Vec<ArchField> {
    list.into_iter().map(|(key, label, value, input)| ArchField { key, label, value, input, command: Some(command) }).collect()
}

pub(super) fn post_rows(p: &Post) -> Vec<ArchField> {
    let parts = &p.parts;
    let style = if parts.is_plain() { json!("plain") } else { Value::Null };
    let mut list = vec![
        ("style", "Post style", style, Choice(&["plain", "craftsman", "round", "boxed", "paired"])),
        ("topSize", "Size at the top", json!(parts.top_size), Length),
        ("base", "Base trim height", json!(parts.base), Length),
        ("capital", "Capital height", json!(parts.capital), Length),
        ("pair", "Second post at", json!(parts.pair), Length),
        ("pierHeight", "Pier height", json!(parts.pier.as_ref().map_or(0.0, |p| p.height)), Length),
    ];
    if parts.base > 0.0 || parts.capital > 0.0 {
        list.push(("projection", "Trim projection", json!(parts.projection), Length));
        list.push(("trimMaterial", "Trim material", json!(parts.trim_material), Text));
    }
    if let Some(pier) = &parts.pier {
        list.push(("pierWidth", "Pier width", json!(pier.width), Length));
        list.push(("pierCap", "Pier cap", json!(pier.cap), Length));
        list.push(("capOverhang", "Cap overhang", json!(pier.cap_overhang), Length));
        list.push(("pierMaterial", "Pier material", json!(pier.material), Text));
        list.push(("capMaterial", "Cap material", json!(pier.cap_material), Text));
    }
    rows("post.edit", list)
}

pub(super) fn beam_rows(b: &Beam) -> Vec<ArchField> {
    if b.curve.is_some() {
        return Vec::new();
    }
    let parts = &b.parts;
    let arch = parts.arch.as_ref().map_or("none", |a| a.shape.key());
    let brace = parts.brace.as_ref().map_or("none", |b| b.shape.key());
    let mut list = vec![
        ("ends", "Beam ends", json!(parts.ends.key()), Choice(&["square", "bevel", "cloudLift", "scroll"])),
        ("overhang", "End overhang", json!(parts.overhang), Length),
        ("arch", "Arch below", json!(arch), Choice(&["none", "segment", "round", "ellipse", "tudor"])),
        ("brace", "Braces", json!(brace), Choice(&["none", "straight", "curved", "bracket", "corbel"])),
    ];
    if let Some(a) = &parts.arch {
        list.push(("archRise", "Arch rise", json!(a.rise), Length));
        list.push(("archDepth", "Arch depth", json!(a.depth), Length));
        list.push(("archOpen", "Open corners", json!(a.open), Bool));
        list.push(("keystone", "Keystone width", json!(a.keystone), Length));
        list.push(("archMaterial", "Arch material", json!(a.material), Text));
        list.push(("keystoneMaterial", "Keystone material", json!(a.keystone_material), Text));
    }
    if let Some(b) = &parts.brace {
        list.push(("braceReach", "Brace reach", json!(b.reach), Length));
        list.push(("braceDrop", "Brace drop", json!(b.drop), Length));
        list.push(("braceSize", "Brace thickness", json!(b.size), Length));
        list.push(("braceWidth", "Brace width", json!(b.width), Length));
        list.push(("braceMaterial", "Brace material", json!(b.material), Text));
    }
    rows("beam.edit", list)
}

#[cfg(test)]
mod tests {
    use super::super::arch_fields::{describe, edit_call};
    use crate::{CadApp, Services};
    use cadcraft_doc::arch::{ArchId, beam_handle, post_handle};
    use cadcraft_engine::Session;
    use serde_json::json;

    #[test]
    fn posts_and_beams_show_and_change_the_parts_they_have() {
        let mut app = CadApp::new(Session::default(), Services::default());
        for x in [0, 3] {
            app.run("post", json!({ "at": [x, 0] })).unwrap();
        }
        app.run("beam", json!({ "from": [0, 0], "to": [3, 0] })).unwrap();
        let show = |app: &CadApp, h| describe(&app.session.doc().unwrap().arch, h).unwrap();
        let (post, beam) = (post_handle(ArchId(0)), beam_handle(ArchId(0)));
        assert!(!show(&app, post).fields.iter().any(|f| f.key == "pierWidth"));
        for (h, key, value, shows) in [
            (post, "style", json!("craftsman"), "pierWidth"),
            (post, "pierWidth", json!(0.7), "pierWidth"),
            (beam, "arch", json!("tudor"), "archRise"),
            (beam, "archRise", json!(0.7), "archRise"),
        ] {
            let (cmd, params) = edit_call(&show(&app, h), key, value).unwrap();
            app.run(cmd, params).unwrap();
            assert!(show(&app, h).fields.iter().any(|f| f.key == shows), "{key}");
        }
        let arch = &app.session.doc().unwrap().arch;
        assert_eq!(arch.posts[0].parts.pier.as_ref().map(|p| p.width), Some(0.7));
        assert_eq!(arch.beams[0].parts.arch.as_ref().map(|a| a.rise), Some(0.7));
    }
}
