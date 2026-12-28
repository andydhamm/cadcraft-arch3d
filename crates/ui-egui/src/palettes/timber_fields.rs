//! The Properties rows of the woodwork on an object: the parts of a post or a beam, the trim and the
//! cast face of a wall, the casing and frame of an opening, a room's wainscot and ceiling beams.
//! Only the parts the object has show their sizes; the row that adds or takes away each kind is
//! always there.
//!
//! Where one object takes the same parameter of two commands, the key names the part before a colon
//! (`wainscot:style`); [`super::arch_fields::edit_call`] passes on what follows it.

use cadcraft_doc::arch::{Beam, CeilingBeamLayout, Opening, OpeningKind, Post, Room, Wall};
use serde_json::{Value, json};

use super::arch_fields::{
    ArchField,
    Input::{self, Bool, Choice, Length, Text},
};

type Row = (&'static str, &'static str, Value, Input);

pub(super) fn rows(command: &'static str, list: Vec<Row>) -> Vec<ArchField> {
    list.into_iter().map(|(key, label, value, input)| ArchField { key, label, value, input, command: Some(command) }).collect()
}

pub(super) fn post_rows(p: &Post) -> Vec<ArchField> {
    let parts = &p.parts;
    let style = if parts.is_plain() { json!("plain") } else { Value::Null };
    let mut list = vec![
        ("style", "Post style", style, Choice(&["plain", "craftsman", "round", "boxed", "paired"])),
        ("topSize", "Size at the top", json!(parts.top_size), Length),
        ("baseHeight", "Base trim height", json!(parts.base), Length),
        ("capitalHeight", "Capital height", json!(parts.capital), Length),
        ("pairSpacing", "Second post at", json!(parts.pair), Length),
        ("pierHeight", "Pier height", json!(parts.pier.as_ref().map_or(0.0, |p| p.height)), Length),
    ];
    if parts.base > 0.0 || parts.capital > 0.0 {
        list.push(("projection", "Trim projection", json!(parts.projection), Length));
        list.push(("trimMaterial", "Trim material", json!(parts.trim_material), Text));
    }
    if let Some(pier) = &parts.pier {
        list.push(("pierWidth", "Pier width", json!(pier.width), Length));
        list.push(("pierCapThickness", "Pier cap", json!(pier.cap), Length));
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
        list.push(("keystoneWidth", "Keystone width", json!(a.keystone), Length));
        list.push(("archMaterial", "Arch material", json!(a.material), Text));
        list.push(("keystoneMaterial", "Keystone material", json!(a.keystone_material), Text));
    }
    if let Some(b) = &parts.brace {
        list.push(("braceReach", "Brace reach", json!(b.reach), Length));
        list.push(("braceDrop", "Brace drop", json!(b.drop), Length));
        list.push(("braceThickness", "Brace thickness", json!(b.size), Length));
        list.push(("braceWidth", "Brace width", json!(b.width), Length));
        list.push(("braceMaterial", "Brace material", json!(b.material), Text));
    }
    rows("beam.edit", list)
}

/// The trim and the cast face of an outside wall.
pub(super) fn wall_rows(w: &Wall) -> Vec<ArchField> {
    if w.divider || w.is_curved() || w.is_glass() || !(w.exterior || w.trim.is_some() || w.cast.is_some()) {
        return Vec::new();
    }
    let none = |there: bool| if there { Value::Null } else { json!("none") };
    const STYLES: &[&str] = &["none", "simple", "craftsman", "belted", "slabEdge"];
    let mut list = vec![("trim:style", "Exterior trim", none(w.trim.is_some()), Choice(STYLES))];
    if let Some(t) = &w.trim {
        list.push(("trim:cornerWidth", "Corner boards", json!(t.corner), Length));
        list.push(("trim:friezeHeight", "Frieze board", json!(t.frieze), Length));
        list.push(("trim:waterTableHeight", "Water table", json!(t.water_table), Length));
        list.push(("trim:beltHeight", "Belt course", json!(t.belt), Length));
        // A belt along the wall's top is at no height of its own.
        list.extend((!t.belt_at_top).then(|| ("trim:beltAt", "Belt course at", json!(t.belt_at), Length)));
        list.push(("trim:beltProjection", "Belt projection", json!(t.belt_projection), Length));
        list.push(("trim:material", "Trim material", json!(t.material), Text));
        list.push(("trim:baseHeight", "Wall base height", json!(t.base.as_ref().map_or(0.0, |b| b.height)), Length));
        if let Some(b) = &t.base {
            list.push(("trim:baseMaterial", "Wall base material", json!(b.material), Text));
            list.push(("trim:capMaterial", "Cap material", json!(b.cap_material), Text));
        }
    }
    let mut out = rows("wall.trim", list);
    let mut list = vec![("cast:style", "Cast concrete", none(w.cast.is_some()), Choice(&["none", "smooth", "boards"]))];
    if let Some(c) = &w.cast {
        list.push(("cast:boardWidth", "Form board width", json!(c.board), Length));
        list.push(("cast:panelWidth", "Form panel width", json!(c.panel_width), Length));
        list.push(("cast:panelHeight", "Form panel height", json!(c.panel_height), Length));
        list.push(("cast:tieSpacing", "Tie hole spacing", json!(c.tie_spacing), Length));
    }
    out.extend(rows("wall.cast", list));
    out
}

/// The boards round an opening, and its frame.
pub(super) fn opening_rows(o: &Opening) -> Vec<ArchField> {
    if o.kind == OpeningKind::Niche {
        return Vec::new();
    }
    let style = if o.trim.is_some() { Value::Null } else { json!("none") };
    let mut list = vec![("trim:style", "Trim style", style, Choice(&["none", "flat", "craftsman", "classic"]))];
    if let Some(t) = &o.trim {
        list.push(("trim:sides", "Trim on", json!(t.sides.name()), Choice(&["left", "right", "both"])));
        list.push(("trim:width", "Trim width", json!(t.width), Length));
        list.push(("trim:headBoardHeight", "Head board height", json!(t.head), Length));
        list.push(("trim:capThickness", "Head cap", json!(t.cap), Length));
        if o.kind == OpeningKind::Window {
            list.push(("trim:sillThickness", "Sill board", json!(t.sill), Length));
            list.push(("trim:apronHeight", "Apron height", json!(t.apron), Length));
        } else {
            list.push(("trim:plinthHeight", "Plinth height", json!(t.plinth), Length));
        }
        if !o.top.is_square() {
            list.push(("trim:keystoneWidth", "Keystone width", json!(t.keystone), Length));
        }
        list.push(("trim:material", "Trim material", json!(t.material), Text));
    }
    let mut out = rows("opening.trim", list);
    out.extend(rows(
        "opening.frame",
        vec![
            ("frame:width", "Frame width", json!(o.frame_width), Length),
            ("frame:depth", "Frame depth", json!(o.frame_depth), Length),
            ("frame:material", "Frame material", json!(o.frame_material), Text),
        ],
    ));
    out
}

/// A room's wainscot and the beams under its ceiling.
pub(super) fn room_rows(r: &Room) -> Vec<ArchField> {
    let style = r.wainscot.as_ref().map_or("none", |w| w.style.key());
    let mut list = vec![("wainscot:style", "Wainscot", json!(style), Choice(&["none", "flat", "raised", "boardAndBatten", "shiplap"]))];
    if let Some(w) = &r.wainscot {
        list.push(("wainscot:height", "Wainscot height", json!(w.height), Length));
        list.push(("wainscot:panelSize", "Panel width", json!(w.panel), Length));
        list.push(("wainscot:material", "Wainscot material", json!(w.material), Text));
    }
    let mut out = rows("room.wainscot", list);
    if r.room_type.has_ceiling() {
        let style = r.ceiling_beams.as_ref().map_or("none", |c| if c.layout == CeilingBeamLayout::Coffers { "coffers" } else { "beams" });
        let mut list = vec![("beams:style", "Ceiling beams", json!(style), Choice(&["none", "beams", "coffers"]))];
        if let Some(c) = &r.ceiling_beams {
            list.push(("beams:spacing", "Beam spacing", json!(c.spacing), Length));
            list.push(("beams:width", "Beam width", json!(c.width), Length));
            list.push(("beams:depth", "Beam depth", json!(c.depth), Length));
            list.push(("beams:material", "Beam material", json!(c.material), Text));
        }
        out.extend(rows("room.beams", list));
    }
    out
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

    #[test]
    fn walls_openings_and_rooms_take_their_trim_from_properties() {
        use cadcraft_doc::arch::{arch_handle, opening_handle, room_handle};
        let mut app = CadApp::new(Session::default(), Services::default());
        app.run("wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "exterior": true })).unwrap();
        app.run("window", json!({ "wall": "w0", "offset": 4 })).unwrap();
        app.run("roomdetect", json!({})).unwrap();
        let id = ArchId(0);
        for (h, key, value) in [
            (arch_handle(id), "trim:style", json!("craftsman")),
            (arch_handle(id), "trim:friezeHeight", json!(0.3)),
            (arch_handle(id), "cast:style", json!("boards")),
            (opening_handle(id), "trim:style", json!("classic")),
            (opening_handle(id), "frame:width", json!(0.04)),
            (room_handle(id), "wainscot:style", json!("raised")),
            (room_handle(id), "beams:style", json!("coffers")),
            (room_handle(id), "wainscot:height", json!(1.2)),
        ] {
            let object = describe(&app.session.doc().unwrap().arch, h).unwrap();
            let (cmd, params) = edit_call(&object, key, value).unwrap_or_else(|| panic!("{key}"));
            app.run(cmd, params).unwrap();
        }
        let arch = &app.session.doc().unwrap().arch;
        assert_eq!(arch.walls[0].trim.as_ref().map(|t| t.frieze), Some(0.3));
        assert!(arch.walls[0].cast.is_some() && arch.walls[1].trim.is_none());
        assert!(arch.openings[0].trim.is_some() && (arch.openings[0].frame_width - 0.04).abs() < 1e-12);
        assert_eq!(arch.rooms[0].wainscot.as_ref().map(|w| w.height), Some(1.2));
        assert!(arch.rooms[0].ceiling_beams.is_some());
    }
}
