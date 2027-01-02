//! The tables of the house commands against the code: every name in a table is read by its command, and every name a
//! command reads is in its table. A test binary of its own, because the render hook is process-wide.
//!
//! No name is looked up in the source. Each command is run in a house that has one of everything, first as [`CALLS`]
//! gives it and then with one name more, less or other: a name that is read changes the reply, the refusal or the
//! drawing for at least one value. A name that is not in the table must change nothing, so those are run past the check.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::LazyLock;

use cadcraft_engine::cmd::param_paths;
use cadcraft_engine::library::Library;
use cadcraft_engine::{IlluminanceRequest, RenderHooks, RenderRequest, RenderStats, Session, command_specs, find_command, set_render_hooks};
use serde_json::{Map, Value, json};

mod support {
    pub mod house;
}
use support::house::house;

thread_local! {
    /// Stands in for the drawing in what is said of a request. Each thread has its own: of two that write out the
    /// same one at once, one finds a lock of the drawing taken and says so.
    static NOTHING: std::cell::Cell<&'static cadcraft_engine::doc::Drawing> = std::cell::Cell::new(Box::leak(Box::default()));
    /// What the renderer was asked for since the last look.
    static ASKED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Instead of a render: a grey picture where one is written, and what was asked for in [`ASKED`].
fn rendered(r: &RenderRequest) -> Result<Value, String> {
    if let Some(out) = &r.out {
        let (w, h) = r.size;
        let png = cadcraft_io::png::encode_rgba8(w, h, &vec![200; (w * h * 4) as usize]).map_err(|e| e.to_string())?;
        std::fs::write(out, png).map_err(|e| e.to_string())?;
    }
    // The picture of a sheet goes through a file with a name of its own each time.
    let out = r.out.clone().filter(|p| !p.display().to_string().contains("sheet-camera"));
    let asked = format!("{:?}", RenderRequest { drawing: NOTHING.get(), out, ..r.clone() });
    ASKED.with_borrow_mut(|a| a.push(asked));
    Ok(json!({}))
}

fn lit(r: &IlluminanceRequest) -> Result<Value, String> {
    let asked = IlluminanceRequest { drawing: NOTHING.get(), ..r.clone() };
    Ok(json!({"asked": format!("{asked:?}")}))
}

fn temp() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cadcraft-house-tables-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The handle of a dimension in [`house`]; every house has it.
fn dimension() -> String {
    static FIRST: LazyLock<String> = LazyLock::new(|| {
        let dims = house().execute("arch.inspect", &json!({"autoDims": true})).unwrap();
        dims["autoDims"][0]["handles"][0].as_str().unwrap_or_else(|| panic!("{}", dims["autoDims"])).to_string()
    });
    FIRST.clone()
}

/// Calls that work in [`house`], one or more per command: together they read every name of its table.
fn calls() -> Vec<(&'static str, Value)> {
    let ring = json!([[1, 1], [3, 1], [3, 3], [1, 3], [1, 1]]);
    let out = temp().join("a.png").display().to_string();
    let sun = temp().join("sun").display().to_string();
    vec![
        // Walls.
        ("wall", json!({"points": [[20, 0], [24, 0], [24, 3]]})),
        ("wall", json!({"points": [[20, 0], [24, 0]]})),
        ("wall", json!({"points": [[20, 0], [24, 0]], "retaining": true, "arc": {"through": [22, 1]}})),
        ("wall", json!({"points": [[20, 0]], "arc": {"center": [22, 0], "side": [22, 1], "sweep": 120}})),
        ("wall.edit", json!({"id": "w0", "thickness": 0.25})),
        ("wall.edit", json!({"thickness": 0.25})),
        ("wall.split", json!({"id": "w4", "height": 1.0, "upper": "glass", "lower": "interior"})),
        ("wall.split", json!({"id": "w4", "at": [3, 4]})),
        (
            "walltype",
            json!({"name": "New", "layers": [
                {"material": "brick", "thickness": 0.09, "function": "finish"},
                {"material": "wood", "thickness": 0.14, "function": "structure"},
            ]}),
        ),
        ("walltype.edit", json!({"name": "Mine", "studSpacing": 0.6})),
        (
            "walltype.edit",
            json!({"name": "Mine", "below": {"type": "Low", "height": 0.8}, "layers": [{"material": "wood", "thickness": 0.14, "function": "structure"}]}),
        ),
        ("walltype.add", json!({"item": "user:my-wall"})),
        ("walltype.delete", json!({"name": "Mine"})),
        ("walltype.list", json!({})),
        ("walltype.use", json!({"name": "Mine"})),
        ("arch.wall.stretch", json!({"id": "w4", "end": "end", "to": [5, 4]})),
        ("wall.length", json!({"id": "w4", "length": 4.2})),
        ("arch.wall.move", json!({"id": "w4", "distance": 0.1})),
        ("arch.wall.move", json!({"id": "w4", "distance": 0.1})),
        ("arch.wall.stretch", json!({"id": "w4", "end": "end", "to": [5, 4]})),
        ("wall.trim", json!({"id": "w0"})),
        ("opening.trim", json!({"id": "o0"})),
        ("opening.frame", json!({"id": "o1", "style": "metal"})),
        ("room.wainscot", json!({"id": "r0"})),
        ("room.beams", json!({"id": "r0"})),
        ("wall.cast", json!({"id": "w0"})),
        ("wall.trim", json!({"ids": ["w0"], "style": "belted", "waterTableHeight": 0.1, "baseHeight": 0.3, "baseCapThickness": 0.05})),
        ("opening.trim", json!({"ids": ["o0", "o1"], "style": "classic", "keystoneWidth": 0.1, "apronHeight": 0.1})),
        ("opening.frame", json!({"ids": ["o1"], "style": "metal"})),
        ("room.wainscot", json!({"ids": ["r0"], "style": "raised"})),
        ("room.beams", json!({"ids": ["r0"], "style": "coffers", "moldingSize": 0.05})),
        ("wall.cast", json!({"ids": ["w0"], "style": "boards"})),
        ("wall.cast", json!({"ids": ["w0"], "style": "smooth"})),
        ("canopy", json!({"wall": "w0"})),
        ("framing", json!({"show": "house"})),
        ("framing", json!({"polygon": [[1, 1], [3, 1], [3, 3], [1, 3]]})),
        ("framing", json!({"standard": "metric"})),
        ("wall.framing", json!({"ids": ["w0"]})),
        ("wall.framing", json!({"id": "w0", "studSize": "2x4"})),
        ("opening.framing", json!({"ids": ["o0"]})),
        ("opening.framing", json!({"id": "o0", "headerSize": "2x6"})),
        ("room.framing", json!({"ids": ["r0"]})),
        ("room.framing", json!({"id": "r0", "joistSize": "2x8"})),
        ("room.framing", json!({"id": "r0", "ceilingJoistSize": "2x8"})),
        ("roof.framing", json!({"ids": ["r0"]})),
        ("roof.framing", json!({"id": "r0p0", "rafterSize": "2x6"})),
        ("member", json!({"on": "w0", "role": "stud", "at": 0.55, "size": "2x4"})),
        ("member.edit", json!({"id": "w0/stud@1.166", "offset": 0.1})),
        ("member.delete", json!({"id": "w0/stud@1.166"})),
        ("framing.reset", json!({"ids": ["w0"]})),
        ("framing.reset", json!({"asleep": true})),
        ("framing.plan", json!({})),
        ("framing.plan", json!({"ceiling": true})),
        ("framing.ceilings", json!({})),
        ("framing.roofs", json!({})),
        ("framing.walls", json!({"ids": ["w0"]})),
        ("framing.walls", json!({"id": "w0"})),
        ("post", json!({"at": [22, 4]})),
        ("post", json!({"at": [22, 4], "style": "craftsman", "pairSpacing": 0.4, "pierHeight": 0.6})),
        ("post.edit", json!({"id": "pt0", "style": "craftsman", "pierHeight": 0.6})),
        ("post.delete", json!({"id": "pt0"})),
        ("beam", json!({"from": [20, 4], "to": [24, 4], "arch": "segment", "keystoneWidth": 0.1})),
        ("beam", json!({"from": [20, 8], "to": [23, 8], "brace": "curved"})),
        ("beam.edit", json!({"id": "bm0", "arch": "segment", "keystoneWidth": 0.1})),
        ("beam.edit", json!({"id": "bm0", "brace": "curved"})),
        ("beam.delete", json!({"id": "bm0"})),
        ("railing", json!({"points": [[20, 0], [24, 0]], "style": "balusters"})),
        ("archdetect", json!({"dryRun": true})),
        ("archdetect", json!({"accept": "all"})),
        ("arch.sample", json!({"walls": 4})),
        ("arch.sample", json!({"walls": 8, "openings": 2})),
        ("arch.each", json!({"command": "wall.edit", "ids": ["w0"], "params": {"thickness": 0.2}})),
        ("arch.demolition", json!({})),
        ("arch.status", json!({"ids": ["w0"], "status": "demolish"})),
        ("arch.status", json!({"ids": "all", "status": "new"})),
        ("arch.status", json!({"ids": ["w0"], "status": "none"})),
        // Openings.
        ("door", json!({"wall": "w1", "at": [8, 2]})),
        ("window", json!({"wall": "w1", "at": [8, 2]})),
        ("garagedoor", json!({"wall": "w3", "at": [0, 2]})),
        ("casedopening", json!({"wall": "w4", "at": [4, 4]})),
        ("arch.opening.move", json!({"id": "o0", "at": [2.2, 0]})),
        ("niche", json!({"wall": "w0", "at": [4, 0]})),
        ("outlet", json!({"kind": "duplex", "wall": "w4", "side": "left", "at": [3, 4]})),
        ("switch", json!({"kind": "single-pole", "wall": "w4", "side": "left", "at": [3, 4]})),
        ("door", json!({"wall": "w0", "offset": 7.8, "fit": true})),
        ("window", json!({"wall": "w0", "offset": 7.8, "fit": true})),
        ("garagedoor", json!({"wall": "w3", "offset": 6.8, "fit": true})),
        ("casedopening", json!({"wall": "w0", "offset": 7.8, "fit": true})),
        ("door", json!({"wall": "w1", "offset": 2})),
        ("door", json!({"wall": "w1", "offset": 2, "hardware": {"handle": "lever", "deadbolt": true}, "grille": {"across": 2, "down": 2}})),
        ("window", json!({"wall": "w1", "offset": 2})),
        ("window", json!({"wall": "w1", "offset": 2, "projection": "bay", "grille": {"across": 2, "down": 2}})),
        ("window", json!({"wall": "w1", "offset": 2, "topShape": "segment"})),
        ("window", json!({"wall": "w6", "offset": 2, "topShape": "roof"})),
        ("garagedoor", json!({"wall": "w3", "offset": 2, "grille": {"across": 2, "down": 2}})),
        ("casedopening", json!({"wall": "w4", "offset": 4})),
        ("casedopening", json!({"wall": "w4", "offset": 4, "topShape": "segment"})),
        ("casedopening", json!({"wall": "w6", "offset": 2, "topShape": "roof"})),
        ("arch.opening.move", json!({"id": "o0", "offset": 2.2})),
        ("opening.center", json!({"id": "o0", "on": "wall"})),
        ("opening.center", json!({"id": "o0", "on": "room"})),
        ("opening.join", json!({"ids": ["o0", "o0"]})),
        ("opening.join", json!({"ids": ["o0", "o1"]})),
        ("opening.unjoin", json!({"id": "o0"})),
        ("opening.corner", json!({"ids": ["o0", "o0"]})),
        ("opening.corner", json!({"ids": ["o0", "o1"], "post": 0.05})),
        ("opening.uncorner", json!({"id": "o0"})),
        ("opening.edit", json!({"id": "o0", "hardware": {"handle": "lever"}})),
        ("opening.edit", json!({"id": "o1", "grille": {"across": 2, "down": 2}})),
        ("opening.edit", json!({"id": "o1", "projection": "bay", "sashes": 3})),
        ("niche", json!({"wall": "w0", "offset": 4})),
        ("dormer", json!({"at": [2.5, 0.4], "width": 0.8, "wallHeight": 0.5, "windowWidth": 0.3, "windowHeight": 0.2})),
        (
            "dormer",
            json!({"at": [2.5, 0.4], "kind": "arched", "width": 0.8, "wallHeight": 0.5, "rise": 0.2, "windowWidth": 0.3, "windowHeight": 0.2}),
        ),
        ("skylight", json!({"at": [5.5, 6.1]})),
        ("dormer.edit", json!({"id": "dm0"})),
        (
            "dormer.edit",
            json!({"id": "dm0", "kind": "arched", "width": 0.8, "wallHeight": 0.5, "rise": 0.2, "windowWidth": 0.3, "windowHeight": 0.2}),
        ),
        ("dormer.edit", json!({"id": "dm1"})),
        ("dormer.delete", json!({"id": "dm0"})),
        // Rooms and levels.
        ("room", json!({"polygon": [[21, 1], [23, 1], [23, 3], [21, 3], [21, 1]]})),
        ("room.edit", json!({"id": "r0", "ceilingStack": [{"name": "board", "material": "drywall", "thickness": 0.01}]})),
        ("room.moldings", json!({"id": "r0", "moldings": [{"kind": "base"}]})),
        ("moldingline", json!({"points": [[1, 1], [3, 1], [3, 3]], "elevation": 1})),
        ("moldingline.edit", json!({"id": "ml0"})),
        ("moldingline.delete", json!({"id": "ml0"})),
        ("roomdetect", json!({})),
        ("room.furnish", json!({"room": "r0", "set": "bath-shower", "level": 0, "turn": 90, "mirrored": true, "replace": true})),
        ("room.furnish.list", json!({})),
        ("room.label", json!({"id": "r0", "labelArea": "standard"})),
        ("level", json!({"above": 1})),
        ("level", json!({"below": 0})),
        ("level.edit", json!({"level": 1})),
        ("level", json!({"elevation": 9, "name": "Loft"})),
        ("level.edit", json!({"level": 1})),
        ("level.delete", json!({"level": 1})),
        ("level.show", json!({"level": 1})),
        ("level.up", json!({})),
        ("level.down", json!({})),
        ("stair", json!({"start": [6, 1], "direction": 90, "fromLevel": 0, "toLevel": 1})),
        ("stair", json!({"start": [6, 1], "direction": 90, "fromLevel": 0, "toLevel": 1, "shape": "l"})),
        ("stair", json!({"start": [6, 1], "direction": 90, "totalRise": 2.7, "arc": {"radius": 3}})),
        ("stair.edit", json!({"id": "s0"})),
        ("stair.edit", json!({"id": "s0", "shape": "l"})),
        ("deck", json!({"polygon": [[20, 0], [24, 0], [24, 3], [20, 3], [20, 0]]})),
        ("deck.edit", json!({"id": "r5", "height": 0.4})),
        ("tray", json!({"room": "r3", "depth": 0.1, "inset": 0.8})),
        ("tray", json!({"tray": "tr0", "depth": 0.05, "inset": 0.3})),
        ("tray", json!({"polygon": [[1, 5], [2, 5], [2, 6], [1, 6], [1, 5]], "depth": 0.1, "level": 1})),
        ("tray.edit", json!({"id": "tr0"})),
        ("tray.delete", json!({"id": "tr0"})),
        ("soffit", json!({"rect": [[1, 1], [2, 2]], "depth": 0.3})),
        ("soffit", json!({"polygon": [[1, 1], [2, 1], [2, 2], [1, 2], [1, 1]], "bottom": 2.1})),
        ("soffit", json!({"over": ["cb1"]})),
        ("soffit.edit", json!({"id": "sf0"})),
        ("soffit.delete", json!({"id": "sf0"})),
        ("foundation", json!({"kind": "slab"})),
        ("foundation.edit", json!({"id": "fd0"})),
        ("foundation.delete", json!({"id": "fd0"})),
        ("outlets.auto", json!({"room": "r0"})),
        ("outlet", json!({"kind": "duplex", "wall": "w4", "offset": 3, "side": "left"})),
        ("outlet", json!({"kind": "combo", "wall": "w4", "offset": 3, "side": "left", "ports": ["data"]})),
        ("switch", json!({"kind": "single-pole", "wall": "w4", "offset": 3, "side": "left"})),
        ("electrical.edit", json!({"id": "el0"})),
        ("electrical.edit", json!({"id": "el0", "kind": "combo", "ports": ["data"]})),
        ("electrical.delete", json!({"id": "el0"})),
        ("view.electrical", json!({})),
        ("connection", json!({"from": "el1", "to": ["lf1"]})),
        ("connection.edit", json!({"id": "cn0"})),
        ("connection.delete", json!({"id": "cn0"})),
        ("circuit.brightness", json!({"switch": "el1", "brightness": 0.5})),
        ("wall.delete", json!({"id": "w4"})),
        ("opening.delete", json!({"id": "o0"})),
        ("room.delete", json!({"id": "r0"})),
        ("roof.delete", json!({"id": "r0"})),
        ("stair.delete", json!({"id": "s0"})),
        ("railing.delete", json!({"id": "ra0"})),
        ("plant.delete", json!({"id": "pl0"})),
        // Roofs.
        ("roofauto", json!({"level": 1})),
        ("roofauto", json!({"level": 1, "style": "gambrel"})),
        ("roofauto", json!({"level": 1, "style": "shed", "lowWall": "w5"})),
        ("roofauto", json!({"level": 1, "style": "flat", "fall": 0.02, "parapetHeight": 0.4})),
        ("roofauto", json!({"level": 1, "style": "arched"})),
        ("roofauto", json!({"level": 1, "style": "curved", "curvePoints": [[0, 0], [2, 1.5]]})),
        ("roofauto", json!({"level": 1, "style": "gable", "gableTrim": "truss", "rafterTailSpacing": 0.6})),
        ("roofauto", json!({"level": 1, "walls": [{"wall": "w5", "roof": "gable"}]})),
        ("wall.gable", json!({"id": "w5", "gable": true})),
        ("roofplane", json!({"polygon": [[20, 0], [24, 0], [24, 3], [20, 3]], "baseEdge": [20, 0, 24, 0]})),
        ("roofplane", json!({"polygon": [[20, 0], [24, 0], [24, 3], [20, 3]], "baseEdge": [20, 0, 24, 0], "curve": "arc", "rise": 0.5})),
        ("roofplane.edit", json!({"id": "r0p0"})),
        ("roof.edit", json!({"id": "r0"})),
        ("roof.edit", json!({"id": "r0", "style": "gambrel"})),
        ("roof.edit", json!({"id": "r0", "style": "shed", "lowWall": "w5"})),
        ("roof.edit", json!({"id": "r0", "style": "flat", "fall": 0.02, "parapetHeight": 0.4})),
        ("roof.edit", json!({"id": "r0", "style": "arched"})),
        ("roof.edit", json!({"id": "r0", "style": "curved", "curvePoints": [[0, 0], [2, 1.5]]})),
        ("roof.edit", json!({"id": "r0", "style": "gable", "gableTrim": "truss", "rafterTailSpacing": 0.6})),
        ("wall.roof", json!({"id": "w5", "roof": "hip"})),
        // Kitchen.
        ("cabinet", json!({"kind": "base", "wall": "w2", "offset": 6})),
        ("cabinet", json!({"kind": "wall", "at": [22, 22]})),
        ("cabinet", json!({"kind": "base", "wall": "w2", "offset": 5, "widths": [0.6, 0.6]})),
        ("cabinet.edit", json!({"id": "cb0"})),
        ("cabinet.edit", json!({"id": "cb1"})),
        ("cabinet.delete", json!({"id": "cb0"})),
        ("cabinet.face", json!({"id": "cb0", "rows": [{"kind": "drawer", "height": 0.2}, {"kind": "door"}]})),
        ("cabinet.face", json!({"id": "cb0", "row": 0, "split": "down", "count": 2})),
        ("cabinet.face", json!({"id": "cb0", "row": 0, "kind": "drawer"})),
        ("cabinet.face", json!({"id": "cb0", "row": 0, "appliance": null})),
        ("cabinet.face", json!({"id": "cb0", "equalize": true})),
        ("cabinet.face", json!({"id": "cb0", "doors": "double"})),
        ("cabinet.face", json!({"id": "cb0", "reset": true})),
        ("cabinet.fill", json!({"id": "cb0"})),
        ("fixture", json!({"kind": "toilet", "wall": "w2", "offset": 6})),
        ("fixture", json!({"kind": "toilet", "at": [22, 22]})),
        ("fixture.edit", json!({"id": "fx0"})),
        ("fixture.delete", json!({"id": "fx0"})),
        ("fixture.types", json!({})),
        ("countertop", json!({"polygon": ring, "top": 0.9, "thickness": 0.04})),
        ("countertop.detach", json!({"cabinet": "cb0"})),
        ("countertop.edit", json!({"id": "ct0"})),
        ("countertop.edit", json!({"id": "ct0", "edge": 0})),
        ("countertop.edit", json!({"id": "ct0", "edge": 0, "sagitta": 0.1})),
        ("countertop.edit", json!({"id": "ct0", "edge": 0, "radius": 3})),
        ("countertop.edit", json!({"id": "ct0", "vertex": 0, "to": [1.1, 1.1]})),
        ("countertop.delete", json!({"id": "ct0"})),
        ("backsplash", json!({"counter": "cb0"})),
        ("backsplash", json!({"wall": "w0"})),
        ("backsplash.edit", json!({"id": "bs0"})),
        ("backsplash.delete", json!({"id": "bs0"})),
        ("arch.default", json!({"id": "cb0"})),
        // Lights and the sun.
        ("lightfixture", json!({"at": [2, 2]})),
        ("lightfixture", json!({"at": [2, 2], "kind": "spot"})),
        ("lightfixture", json!({"at": [2, 2], "kind": "area", "width": 0.5, "length": 0.5})),
        ("lightfixture", json!({"type": "LED strip", "points": [[1, 1], [3, 1]]})),
        ("lightfixture", json!({"type": "LED strip", "room": "r0", "inset": 0.3})),
        ("lightfixture", json!({"type": "LED strip", "tray": "tr0", "inset": 0.1})),
        ("lightfixture", json!({"type": "LED strip", "under": ["cb1"]})),
        ("lightfixture", json!({"room": "r0", "rows": 2, "cols": 2})),
        ("lightfixture.edit", json!({"id": "lf0"})),
        ("lightfixture.edit", json!({"id": "lf0", "kind": "spot"})),
        ("lightfixture.edit", json!({"id": "lf0", "kind": "area", "width": 0.5, "length": 0.5})),
        ("lightfixture.edit", json!({"id": "lf2"})),
        ("lightfixture.delete", json!({"id": "lf0"})),
        ("lightfixture.types", json!({})),
        ("lightset", json!({"name": "Evening", "lights": {"lf0": {"on": false}}})),
        ("lightset.list", json!({})),
        ("lightset.delete", json!({"name": "Dim"})),
        ("illuminance", json!({"at": [2, 2, 0]})),
        ("illuminance", json!({"at": [2, 2, 0], "method": "path", "sun": {"on": true}})),
        ("illuminance", json!({"at": [2, 2, 0], "method": "path", "sky": {"on": true, "moon": {"lux": 0.2}}})),
        ("sun", json!({"date": "2026-06-21", "time": "12:00"})),
        ("sunangle", json!({"name": "Low", "azimuth": 200, "elevation": 10})),
        ("sunangle", json!({"name": "Noon", "date": "2026-06-21", "time": "12:00"})),
        ("sunangle.list", json!({})),
        ("sunangle", json!({"name": "June", "azimuth": 200, "elevation": 10, "replace": true})),
        ("sunangle.delete", json!({"name": "June"})),
        ("sunstudy", json!({"date": "2026-06-21", "from": "11:00", "to": "12:00", "path": sun})),
        (
            "sunstudy",
            json!({"date": "2026-06-21", "from": "12:00", "to": "12:00", "path": sun, "kind": "full", "eye": [9, 9, 2], "target": [0, 0, 1]}),
        ),
        (
            "sunstudy",
            json!({"date": "2026-06-21", "from": "12:00", "to": "12:00", "path": sun, "kind": "orbit", "azimuth": 9, "elevation": 9, "distance": 9,
            "target": [0, 0, 1]}),
        ),
        // Library.
        ("library", json!({"text": "chair"})),
        ("library", json!({"chips": [{"kind": "category", "value": "Furniture"}]})),
        ("library.item", json!({"item": "fixture:toilet"})),
        ("library.tag", json!({"item": "fixture:toilet", "tag": "mine"})),
        ("library.filter", json!({"name": "chairs"})),
        ("library.filter.apply", json!({"name": "kept"})),
        ("library.filter.delete", json!({"name": "kept"})),
        ("library.install", json!({"path": temp().join("none").display().to_string()})),
        (
            "library.install",
            json!({"path": temp().join("none").display().to_string(), "address": "https://packs.example.com/a.zip", "bytes": 9, "sha256": "ab".repeat(32), "version": "1", "license": "CC0-1.0"}),
        ),
        ("library.packs", json!({})),
        (
            "library.pack",
            json!({"name": "garden-set", "address": "https://packs.example.com/a.zip", "bytes": 9, "sha256": "ab".repeat(32), "version": "1", "license": "CC0-1.0", "leaveOut": true,
            "items": {"g:bench": {"kind": "symbol", "name": "Bench", "category": "Furniture", "symbolType": "chair", "placement": "floor", "size": [1.6, 0.5, 0.8], "elevation": 0.1,
                "cutout": [0.2, 0.2], "outline": [[-0.8, 0], [0.8, 0], [0, 0.2]], "color": "#123456", "standIn": "walls", "kept": true,
                "light": {"kind": "spot", "lumens": 700, "kelvin": 3000, "cone": 60, "falloff": 40, "on": true}}}}),
        ),
        ("library.pack.delete", json!({"name": "garden-set"})),
        ("library.local", json!({"path": temp().join("none").display().to_string(), "license": "CC0-1.0"})),
        ("library.local", json!({"path": models(), "license": "CC0-1.0", "category": "Furniture"})),
        ("library.add", json!({"objects": ["f0"], "name": "My chair"})),
        ("library.add", json!({"kind": "wallType", "objects": ["Mine"], "name": "Another wall"})),
        ("library.copy", json!({"item": "fixture:toilet"})),
        ("library.edit", json!({"item": "user:fixture-toilet"})),
        ("library.edit", json!({"item": "user:material-marble", "material": {"pattern": {"grout": {}}}})),
        ("library.edit", json!({"item": "user:device-duplex", "device": {}})),
        ("library.edit", json!({"item": "user:hardware-door-entry-lever", "hardware": {}})),
        ("library.edit", json!({"item": "user:light-pendant", "light": {"kind": "spot"}})),
        ("library.delete", json!({"item": "user:fixture-toilet"})),
        ("library.trash", json!({"action": "list"})),
        ("library.trash", json!({"action": "restore", "item": "user:armchair"})),
        ("library.icon", json!({"item": "fixture:toilet", "size": 32, "cache": false})),
        ("library.icon", json!({"object": "o0", "size": 32, "cache": false})),
        ("library.icon", json!({"category": "Furniture", "size": 32, "cache": false})),
        ("library.place", json!({"item": "armchair", "at": [2, 2]})),
        ("library.place", json!({"item": "backdrop:colour", "at": [2, 2], "color": "#123456"})),
        ("library.place", json!({"item": "backdrop:gradient", "at": [2, 2], "topColor": "#123456", "bottomColor": "#abcdef"})),
        ("library.place", json!({"item": "own:backdrop-sky", "at": [2, 2]})),
        ("library.place", json!({"item": "polyhaven:kloofendal-puresky", "at": [2, 2]})),
        ("furnishing.edit", json!({"id": "f0", "light": {"kind": "spot"}})),
        ("furnishing.edit", json!({"id": "f0", "rotation": 5})),
        ("furnishing.delete", json!({"id": "f0"})),
        ("furnishing.center", json!({"id": "f0", "on": "room"})),
        ("material", json!({"walls": ["w0"], "finish": "brick"})),
        ("material", json!({"roofs": ["r0"], "finish": "wood"})),
        ("material", json!({"rooms": ["r0"], "finish": "wood"})),
        ("material.new", json!({"name": "Paint", "color": "#aabbcc"})),
        (
            "material.new",
            json!({"name": "Tile", "pattern": {
            "shape": "square", "layout": "grid", "tile": [0.2, 0.2], "colors": ["#ffffff"], "grout": {"width": 0.003, "color": "#cccccc"}}}),
        ),
        ("paint.material", json!({"material": "brick", "target": "wall/w0/left", "scope": "component"})),
        ("paint.object", json!({"item": "own:pull-knob-32", "target": "cabinet/cb0/pull", "scope": "object"})),
        ("paint.pick", json!({"target": "wall/w0/left"})),
        // Site.
        ("site", json!({"latitude": 51})),
        ("site", json!({"reference": {"point": [0, 0], "easting": 1, "northing": 2, "crs": "EPSG:32612"}})),
        (
            "terrain",
            json!({"boundary": [[-30, -30], [30, -30], [30, 30], [-30, 30]], "points": [[0, 0, 1], [5, 5, 2], [9, 1, 3]],
            "lines": [{"points": [[-9, -9], [9, -9], [9, 9]], "elevation": 1}]}),
        ),
        ("terrain", json!({"boundary": [[-30, -30], [30, -30], [30, 30], [-30, 30]], "csvText": "0,0,1\n5,5,2\n9,1,3\n"})),
        ("terrain", json!({"boundary": [[-30, -30], [30, -30], [30, 30], [-30, 30]], "pad": true})),
        ("terrain.delete", json!({})),
        ("terrain.modify", json!({"flat": {"polygon": [[1, 20], [4, 20], [4, 24], [1, 24]], "elevation": 1}})),
        ("terrain.modify", json!({"hill": {"center": [20, 20], "height": 1, "radius": 3}})),
        ("terrain.modify", json!({"valley": {"center": [20, 20], "depth": 1, "radius": 3}})),
        ("terrain.modify", json!({"path": {"kind": "sidewalk", "points": [[20, 20], [25, 20]], "width": 1.2}})),
        ("terrain.modify", json!({"path": {"kind": "bed", "polygon": [[20, 20], [25, 20], [25, 24]]}})),
        ("terrain.modify.delete", json!({"id": "tm0"})),
        ("terrain.query", json!({"points": [[20, 20]]})),
        ("terrain.contours", json!({})),
        ("terrain.volumes", json!({})),
        ("plant", json!({"species": "Sugar Maple", "at": [20, 20]})),
        ("plant.delete", json!({"id": "pl0"})),
        ("plant.edit", json!({"id": "pl0", "at": [21, 21]})),
        (
            "plant.species",
            json!({"add": [{"name": "Odd", "form": "shrub", "crown": "cone", "matureHeight": 5, "matureSpread": 3,
            "plantedHeight": 1, "yearsToMature": 20}]}),
        ),
        (
            "plant.species",
            json!({"add": [{"name": "Odd", "form": "shrub", "crown": "cone", "matureHeight": 5, "matureSpread": 3,
            "plantedHeight": 1, "yearsToMature": 20}]}),
        ),
        // Views and sheets.
        ("elevation", json!({"side": "south"})),
        ("elevation", json!({"room": "r0", "side": "south"})),
        ("elevation", json!({"wall": "w4", "side": "south"})),
        ("elevations", json!({})),
        ("elevation", json!({"wall": "w0", "framing": true})),
        ("arch.inspect", json!({"framing": true})),
        ("section", json!({"from": [4, -1], "to": [4, 8]})),
        ("view.edit", json!({"id": "v0"})),
        ("view.delete", json!({"id": "v0"})),
        ("arch.next", json!({"at": [8, 2]})),
        ("arch.next", json!({"at": [8, 2], "reach": 0.2})),
        ("view.note", json!({"view": "v0", "text": "Note", "at": [1, 1]})),
        ("view.note", json!({"view": "v0", "text": "Note", "attach": {"object": "o0", "corner": "topLeft"}})),
        ("view.dim", json!({"view": "v0", "from": [0, 0], "to": [2, 0]})),
        ("view.dim", json!({"view": "v0", "from": {"object": "o0", "corner": "topLeft"}, "to": {"object": "o0", "corner": "topRight"}})),
        ("view.note.delete", json!({"view": "v0", "id": "n0"})),
        (
            "planview",
            json!({"name": "Plan A", "layers": {"rules": [{"pattern": "A-*", "on": true}]}, "annotation": {}, "labels": {},
            "reference": {"level": 0}, "zoom": {"center": [1, 1], "width": 5, "height": 5}}),
        ),
        (
            "planview.edit",
            json!({"name": "Extra", "layers": {"rules": [{"pattern": "A-*", "on": true}]}, "annotation": {}, "labels": {},
            "reference": {"level": 0}, "zoom": {"center": [1, 1], "width": 5, "height": 5}}),
        ),
        ("planview.delete", json!({"name": "Extra"})),
        ("project.open", json!({"item": "level:0"})),
        ("project.rename", json!({"item": "level:0", "name": "Ground"})),
        ("project.delete", json!({"item": "plan:Extra"})),
        ("planview.open", json!({"name": "Extra"})),
        ("planview.close", json!({"name": "Floor Plan"})),
        ("planview.list", json!({})),
        ("project.list", json!({})),
        ("planview", json!({"name": "Staged", "stage": "demolition"})),
        ("planview.stages", json!({})),
        ("viewsheet", json!({"views": ["v0"], "paper": "ISO A0"})),
        ("view.note", json!({"sheet": "P1", "picture": 1, "text": "Note", "at": [0.5, 0.5]})),
        ("view.note.delete", json!({"sheet": "P1", "picture": 1, "id": "n0"})),
        ("sheet.picture", json!({"sheet": "P1", "picture": 1, "width": 100, "pixels": [64, 32]})),
        ("sheet", json!({"name": "A2", "views": [{"view": "Extra", "scale": 200}]})),
        ("sheet", json!({"name": "A2", "views": [{"camera": "Front"}]})),
        ("sheet", json!({"name": "A2", "view": "v0", "scale": 200})),
        ("sheet", json!({"name": "A2", "view": "Extra", "scale": 200})),
        ("sheet", json!({"name": "A2", "camera": "Front"})),
        ("sheet.edit", json!({"name": "A1", "add": [{"view": "v0", "scale": 200}]})),
        ("sheet.edit", json!({"name": "A1", "add": [{"camera": "Front"}]})),
        ("sheet.delete", json!({"name": "A1"})),
        ("sheet.list", json!({})),
        ("project.place", json!({"item": "plan:Floor Plan", "sheet": "P1"})),
        ("sheet.open", json!({"name": "A1"})),
        ("project.info", json!({"name": "House"})),
        ("schedule", json!({"kind": "door", "at": [20, 20]})),
        ("schedule", json!({"kind": "window", "status": "new", "at": [25, 20]})),
        ("schedule.edit", json!({"id": "sc0"})),
        ("schedule.delete", json!({"id": "sc0"})),
        ("schedule", json!({"kind": "legend", "view": "all", "at": [20, 20]})),
        ("project.info", json!({"name": "House"})),
        ("project.order", json!({"item": "plan:Floor Plan", "before": "plan:Working"})),
        ("project.order", json!({"item": "plan:Working", "before": null})),
        ("project.pin", json!({"item": "plan:Floor Plan", "on": true})),
        ("project.pin", json!({"item": "plan:Floor Plan", "on": false})),
        ("schedule", json!({"kind": "material", "room": "all", "at": [30, 20]})),
        ("project.info", json!({"name": "House"})),
        ("dimauto", json!({})),
        ("dimdrive", json!({"dimension": dimension(), "value": 2.5, "object": "o0"})),
        ("dimdrive", json!({"dimension": dimension(), "value": 2.5, "object": "o0"})),
        ("arch.inspect", json!({})),
        ("arch.inspect", json!({"openings": true})),
        ("arch.inspect", json!({"rooms": true})),
        // Pictures.
        ("view3d", json!({})),
        (
            "camera",
            json!({"name": "Side", "kind": "full", "eye": [20, 0, 2], "target": [0, 0, 1], "exposure": {"ev100": 9}, "sky": {"moon": {}},
            "clip": {"min": [0, 0, 0], "max": [9, 9, 9]}, "film": {}, "sun": {}}),
        ),
        ("camera", json!({"name": "Side", "kind": "orbit", "azimuth": 30, "elevation": 10, "distance": 20, "target": [0, 0, 1]})),
        ("camera", json!({"name": "Side", "kind": "overview", "level": 0})),
        ("camera", json!({"name": "Fine", "azimuth": 30, "size": [160, 90], "spp": 4, "bounces": 1, "denoise": "filter"})),
        ("camera.edit", json!({"name": "Front", "size": [160, 90], "spp": 4, "bounces": 1, "denoise": false})),
        ("camera.list", json!({})),
        ("camera.use", json!({"name": "Front"})),
        ("camera.delete", json!({"name": "Front"})),
        ("camera.reset", json!({"name": "Front"})),
        ("camera.orbit", json!({"name": "Front"})),
        (
            "camera.edit",
            json!({"name": "Front", "exposure": {"ev100": 9}, "sky": {"moon": {}}, "clip": {"min": [0, 0, 0], "max": [9, 9, 9]}, "film": {}, "sun": {}}),
        ),
        ("camera.edit", json!({"name": "Eye"})),
        ("camera.edit", json!({"name": "Over"})),
        ("walkthrough", json!({"eye": [20, 0, 1.6], "yaw": 0})),
        ("walkthrough", json!({"eye": [20, 0, 1.6], "yaw": 0, "forward": 1})),
        ("look", json!({"exposure": {"ev100": 9}, "sky": {"moon": {}}, "clip": {"min": [0, 0, 0], "max": [9, 9, 9]}, "film": {}, "sun": {}})),
        (
            "render",
            json!({"path": out, "camera": {}, "exposure": {"ev100": 9}, "sky": {"moon": {}}, "clip": {"min": [0, 0, 0], "max": [9, 9, 9]}, "film": {}, "sun": {}}),
        ),
        ("render", json!({"final": "path", "style": "duotone", "furnace": {"albedo": 0.5, "emission": 1}, "edges": {"radius": 0.01}})),
        (
            "render",
            json!({"final": "path", "calibrate": {"objects": [{"shape": "sphere", "at": [0, 0, 1], "size": 1, "material": {"variation": {}}}],
            "lights": [{"at": [0, 0, 3]}]}}),
        ),
        ("render.ladder", json!({"camera": "Front", "path": temp().join("ladder").display().to_string()})),
        (
            "pick3d",
            json!({"camera": {"kind": "full", "eye": [20, 3, 2], "target": [0, 3, 1]}, "size": [64, 64], "pixel": [32, 32],
            "exposure": {"ev100": 9}, "sky": {"moon": {}}, "clip": {"min": [0, 0, 0], "max": [9, 9, 9]}, "film": {}, "sun": {}}),
        ),
        (
            "pick3d",
            json!({"camera": {"kind": "orbit", "azimuth": 90, "elevation": 10, "distance": 20, "target": [4, 3, 1]}, "size": [64, 64], "pixel": [32, 32]}),
        ),
        ("pick3d", json!({"camera": {"kind": "full", "eye": [20, 3], "eyeHeight": 1.5, "target": [0, 3, 1]}, "size": [64, 64], "pixel": [32, 32]})),
        ("build3d", json!({"probe": [[0, 0, 1]], "ceiling": [[2, 2]]})),
        ("denoiser.info", json!({})),
        ("backdrop", json!({"kind": "color", "color": "#123456"})),
        ("backdrop", json!({"kind": "gradient", "topColor": "#123456", "bottomColor": "#abcdef"})),
        ("backdrop", json!({"kind": "image", "item": "own:backdrop-sky"})),
        ("backdrop", json!({"kind": "hdri", "item": "polyhaven:kloofendal-puresky"})),
    ]
}

/// A folder with one model.
fn models() -> String {
    // Once: another thread may be reading it.
    static MADE: LazyLock<String> = LazyLock::new(|| {
        let dir = temp().join("models");
        std::fs::create_dir_all(&dir).unwrap();
        let samples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/library/sample");
        std::fs::copy(samples.join("pull-bar.glb"), dir.join("pull-bar.glb")).unwrap();
        dir.display().to_string()
    });
    MADE.clone()
}

/// Take out what differs from one call to the next: how long it took and handles, which are
/// never given out twice.
fn forget(v: &mut Value) {
    match v {
        Value::Object(o) => {
            o.retain(|k, _| !["ms", "rebuildMs", "handle", "handles", "viewport", "table"].contains(&k.as_str()));
            o.values_mut().for_each(forget);
        }
        Value::Array(a) => a.iter_mut().for_each(forget),
        _ => {}
    }
}

/// What `id` did with `p`, past the check: the reply or the refusal, and the drawing after. The drawing is as before
/// again when it returns.
fn outcome(s: &mut Session, id: &str, p: &Value) -> String {
    let before = s.doc().unwrap().clone();
    // What ran before must not decide what this call answers: a command that sets the selection
    // (arch.next) would otherwise read back its own last answer.
    let selected = s.state().map(|state| state.selection.clone()).unwrap_or_default();
    let run = find_command(id).unwrap().run;
    let mut reply = run(s, p).map_err(|e| e.to_string());
    if let Ok(v) = &mut reply {
        forget(v);
    }
    let doc = s.doc().unwrap();
    let mut arch = serde_json::to_value(&doc.arch).unwrap();
    forget(&mut arch);
    let after = (arch.to_string(), doc.entity_count());
    let library = library(s);
    *s.doc_mut().unwrap() = before;
    s.set_selection(selected);
    if id.starts_with("library") || id.starts_with("material.") {
        fill_library(s);
    }
    format!("{reply:?} {after:?} {library:?} {:?}", ASKED.take())
}

/// The user's own items.
fn library(s: &Session) -> Vec<Value> {
    s.library.items().iter().filter(|r| !["builtin", "sample"].contains(&r.catalog.as_str())).map(|r| serde_json::to_value(r).unwrap()).collect()
}

/// Values of every kind, and the words of the name's own help.
fn values(is: &str) -> Vec<Value> {
    let mut out = vec![
        json!("no such thing"),
        json!(-12345.5),
        json!({}),
        json!([]),
        json!(true),
        json!(false),
        json!(0.37),
        json!(2),
        json!(45),
        json!([0.3, 0.4]),
        json!([1.5, 1.5, 1.5]),
        json!([[2, 2], [3, 2], [3, 3]]),
        json!("#123456"),
        json!(1),
        json!("w0"),
        json!("lf0"),
        Value::Null,
    ];
    let words = is.split(['|', ' ', '"', '[', ']', ',']).map(str::trim).filter(|w| w.len() > 1);
    out.extend(words.map(|w| json!(w)));
    out
}

/// `p` with `v` at `path`, the objects on the way made when they are not there.
fn with(p: &Value, path: &str, v: Option<&Value>) -> Value {
    fn put(at: &mut Value, path: &[&str], v: Option<&Value>) {
        let (step, rest) = (path[0], &path[1..]);
        let (key, list) = step.strip_suffix("[]").map_or((step, false), |k| (k, true));
        if !at.is_object() {
            *at = json!({});
        }
        let o = at.as_object_mut().unwrap();
        // An object under any label: the first there is, or a light.
        let key = if key == "*" { o.keys().next().cloned().unwrap_or_else(|| "lf0".to_string()) } else { key.to_string() };
        if rest.is_empty() {
            match v {
                Some(v) => o.insert(key, v.clone()),
                None => o.remove(&key),
            };
            return;
        }
        let mut below = o.entry(key).or_insert(Value::Null);
        if list {
            if !below.as_array().is_some_and(|a| !a.is_empty()) {
                *below = json!([{}]);
            }
            below = &mut below[0];
        }
        put(below, rest, v);
    }
    let mut out = p.clone();
    put(&mut out, &path.split('.').collect::<Vec<_>>(), v);
    out
}

fn session() -> Session {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut hooks = RenderHooks::new(rendered, RenderStats::default);
        hooks.illuminance = Some(lit);
        set_render_hooks(hooks);
        cadcraft_engine::cmd::file::set_image_decoder(|b| cadcraft_io::raster::decode(b).map_err(|e| e.to_string()));
    });
    let mut s = house();
    for (name, thickness) in [("Mine", 0.2), ("Low", 0.3)] {
        s.execute("walltype", &json!({"name": name, "layers": [{"material": "wood", "thickness": thickness, "function": "structure"}]})).unwrap();
    }
    fill_library(&mut s);
    s.execute("sheet", &json!({"name": "P1", "views": [{"camera": "Front", "width": 90, "pixels": [48, 32]}]})).unwrap();
    s.execute("view.note", &json!({"sheet": "P1", "text": "Old", "at": [0.2, 0.2]})).unwrap();
    s
}

/// The user's library folder as it was: a copy of an item of each kind that can be edited.
fn fill_library(s: &mut Session) {
    thread_local! {
        static FULL: PathBuf = {
            let dir = temp().join(format!("library-{:?}", std::thread::current().id()).replace(['(', ')'], ""));
            let _ = std::fs::remove_dir_all(&dir);
            dir
        };
    }
    let dir = FULL.with(Clone::clone);
    let (now, kept) = (dir.join("now"), dir.join("kept"));
    let copy = |from: &std::path::Path, to: &std::path::Path| {
        let _ = std::fs::remove_dir_all(to);
        copy_dir(from, to);
    };
    if kept.exists() {
        copy(&kept, &now);
        s.library = Library::with_user_dir(Some(now));
        return;
    }
    std::fs::create_dir_all(&now).unwrap();
    s.library = Library::with_user_dir(Some(now.clone()));
    for item in ["fixture:toilet", "material-marble", "device:duplex", "own:pull-knob-32", "hardware:door-entry-lever", "light-pendant", "armchair"] {
        s.execute("library.copy", &json!({"item": item})).unwrap_or_else(|e| panic!("{item}: {e}"));
    }
    s.execute("library.add", &json!({"kind": "wallType", "objects": ["Mine"], "name": "My wall"})).unwrap();
    s.execute("library.delete", &json!({"item": "user:armchair"})).unwrap();
    s.execute("library.filter", &json!({"name": "kept"})).unwrap();
    copy(&now, &kept);
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let to = to.join(e.file_name());
        if e.path().is_dir() { copy_dir(&e.path(), &to) } else { std::fs::copy(e.path(), to).map(|_| ()).unwrap() }
    }
}

/// Every house command there is.
fn house_commands() -> Vec<&'static str> {
    command_specs().iter().map(|c| c.id).filter(|id| param_paths(id).is_some()).collect()
}

/// What `find` finds for each command, four commands at a time.
fn for_every_command(find: impl Fn(&mut Session, &str) -> Vec<String> + Sync) -> Vec<String> {
    let commands = house_commands();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        let mut s = session();
        let mut found = Vec::new();
        while let Some(id) = commands.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            found.extend(find(&mut s, id));
        }
        found
    };
    let mut found: Vec<String> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    found.sort();
    found.dedup();
    found
}

/// The calls of `id`, and what each does.
fn calls_of(s: &mut Session, id: &str) -> Vec<(Value, String)> {
    let calls: Vec<Value> = calls().into_iter().filter(|(c, _)| *c == id).map(|(_, p)| p).collect();
    assert!(!calls.is_empty(), "{id} has no call in this test");
    calls
        .into_iter()
        .map(|p| {
            let does = outcome(s, id, &p);
            (p, does)
        })
        .collect()
}

#[test]
fn every_name_in_a_table_is_read() {
    let unread = for_every_command(|s, id| {
        let calls = calls_of(s, id);
        let names = param_paths(id).unwrap().into_iter();
        names
            .filter(|(path, is)| {
                let values = values(is);
                let given = || std::iter::once(None).chain(values.iter().map(Some));
                !calls.iter().any(|(p, does)| given().any(|v| outcome(s, id, &with(p, path, v)) != *does))
            })
            .map(|(path, _)| format!("{id} {path}"))
            .collect()
    });
    assert!(unread.is_empty(), "{} names change nothing:\n{}", unread.len(), unread.join("\n"));
}

/// Names a command's code reads and its table leaves out on purpose, because they mean nothing there.
const SHARED: &[(&str, &[&str])] = &[
    // One reader serves the four openings.
    ("door", &["topShape", "topRise", "roofOffset"]),
    ("window", &["hinge", "swing", "hardware"]),
    ("garagedoor", &["hinge", "swing", "hardware", "topShape", "topRise", "roofOffset"]),
    ("casedopening", &["hinge", "swing", "hardware", "grille", "leaf", "leaves", "operation", "sillSides", "styleNumber"]),
    // It uses the reader of a look, but a point has no lens and no film.
    (
        "illuminance",
        &[
            "aperture",
            "clip",
            "compression",
            "cutaway",
            "exposure",
            "film",
            "focus",
            "nearClip",
            "projection",
            "shift",
            "technique",
            "toneMap",
            "windowStops",
            "bounceLight",
        ],
    ),
    // Read only to say that they are the outlet's, or a new cabinet's.
    ("switch", &["counter", "ports"]),
    ("cabinet.edit", &["widths"]),
    // `arch.next` answers with what lies under the point and reads nothing else; these names mean
    // nothing to it.
    (
        "arch.next",
        &[
            "above",
            "add",
            "across",
            "arc",
            "archDepth",
            "archWidth",
            "capOverhang",
            "capitalHeight",
            "casingWidth",
            "clear",
            "clearcoatRoughness",
            "closed",
            "lowWall",
            "lowerLevels",
            "lumensPerMeter",
            "memberDepth",
            "members",
            "method",
            "parapetHeight",
            "path",
            "pfmStage",
            "planCutHeight",
            "plantedHeight",
            "poche",
        ],
    ),
];

/// The lookup of a material in the library reads every name of this ending, whatever the command.
const MATERIAL: &str = "Material";

#[test]
fn every_name_that_is_read_is_in_a_table() {
    let last = |path: String| path.rsplit('.').next().unwrap_or_default().to_string();
    let all: BTreeSet<String> = house_commands().into_iter().flat_map(|id| param_paths(id).unwrap()).map(|(p, _)| last(p)).collect();
    let missing = for_every_command(|s, id| {
        let known: BTreeSet<String> = param_paths(id).unwrap().into_iter().map(|(p, _)| p).collect();
        let shared = SHARED.iter().find(|(c, _)| *c == id).map_or(&[][..], |(_, n)| n);
        let strange: Vec<&String> = all.iter().filter(|n| !known.contains(*n) && !shared.contains(&n.as_str()) && !n.ends_with(MATERIAL)).collect();
        let mut missing = Vec::new();
        for (p, _) in calls_of(s, id) {
            // Against a word no command can know: a command may ask whether it was given anything at all.
            for v in [json!("no such thing"), json!(-12345.5), json!(true), json!([]), json!({}), json!(1)] {
                let given = |s: &mut Session, names: &[&String]| {
                    let mut q: Map<String, Value> = names.iter().map(|n| ((*n).clone(), v.clone())).collect();
                    q.extend(p.as_object().unwrap().clone());
                    outcome(s, id, &Value::Object(q))
                };
                let nonsense = given(s, &[&"qqqq".to_string()]);
                // All of them at once, and the halves of them while that changes something.
                let mut left = vec![strange.clone()];
                while let Some(names) = left.pop().filter(|_| missing.len() < 40) {
                    let now = if names.is_empty() { nonsense.clone() } else { given(s, &names) };
                    if now == nonsense {
                        continue;
                    }
                    if let [one] = names.as_slice() {
                        // A refusal may quote the word.
                        if now.replace(&format!("`{one}`"), "`qqqq`") != nonsense {
                            missing.push(format!("{id} {one}"));
                        }
                        continue;
                    }
                    let (a, b) = names.split_at(names.len() / 2);
                    left.extend([a.to_vec(), b.to_vec()]);
                }
            }
        }
        missing
    });
    assert!(missing.is_empty(), "{} names are read and in no table:\n{}", missing.len(), missing.join("\n"));
}

/// One of everything on the upper level, where a height above the drawing's zero is not one above the floor.
fn upstairs() -> Session {
    let mut s = session();
    let steps = [
        ("door", json!({"wall": "w5", "offset": 2, "width": 0.9, "height": 2.1})),
        ("window", json!({"wall": "w5", "offset": 6, "width": 1.2, "height": 1.2, "sill": 0.9, "topShape": "segment"})),
        ("post", json!({"at": [2, 6], "level": 1})),
        ("post", json!({"at": [5, 6], "level": 1})),
        ("beam", json!({"from": [2, 6], "to": [5, 6], "bottom": 2.0, "level": 1})),
        ("cabinet", json!({"kind": "base", "wall": "w7", "offset": 1.5, "level": 1})),
        ("cabinet", json!({"kind": "wall", "wall": "w7", "offset": 1.5, "level": 1})),
        ("fixture", json!({"kind": "toilet", "wall": "w7", "offset": 4, "level": 1})),
        ("countertop", json!({"polygon": [[5, 5], [6, 5], [6, 6], [5, 6], [5, 5]], "top": 0.9, "thickness": 0.04, "level": 1})),
        ("backsplash", json!({"counter": "cb2"})),
        ("moldingline", json!({"points": [[1, 1], [3, 1], [3, 3]], "elevation": 1, "level": 1})),
        ("deck", json!({"polygon": [[8.1, 0], [11, 0], [11, 3], [8.1, 3], [8.1, 0]], "height": 0.3, "level": 1})),
        ("soffit", json!({"rect": [[6, 5], [7, 6]], "bottom": 2.0, "level": 1})),
        ("outlet", json!({"kind": "duplex", "wall": "w9", "offset": 1, "side": "left", "height": 0.4, "level": 1})),
        ("lightfixture", json!({"at": [2, 2], "height": 2.0, "level": 1})),
        ("lightfixture", json!({"type": "LED strip", "points": [[1, 5], [3, 5]], "height": 1.9, "level": 1})),
        ("library.place", json!({"item": "armchair", "at": [2, 2.5], "elevation": 0.2, "level": 1})),
        ("camera", json!({"name": "Upstairs", "kind": "full", "eye": [1, 1, 4.6], "target": [4, 3, 4], "fov": 60, "exposure": {"ev100": 8}})),
    ];
    for (cmd, p) in steps {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
    }
    s
}

/// The commands that change a thing, and the part of `arch.inspect` that lists the things.
const EDITS: &[(&str, &str)] = &[
    ("wall.edit", "walls"),
    ("opening.edit", "openings"),
    ("post.edit", "posts"),
    ("beam.edit", "beams"),
    ("cabinet.edit", "cabinets"),
    ("fixture.edit", "fixtures"),
    ("countertop.edit", "countertops"),
    ("backsplash.edit", "backsplashes"),
    ("moldingline.edit", "moldingLines"),
    ("stair.edit", "stairs"),
    ("deck.edit", "decks"),
    ("tray.edit", "trays"),
    ("soffit.edit", "soffits"),
    ("foundation.edit", "foundations"),
    ("electrical.edit", "electrical"),
    ("lightfixture.edit", "lights"),
    ("furnishing.edit", "furnishings"),
    ("dormer.edit", "dormers"),
    ("roof.edit", "roofs"),
    ("schedule.edit", "schedules"),
    ("plant.edit", "plants"),
    ("room.edit", "rooms"),
    ("level.edit", "levels"),
    ("camera.edit", "cameras"),
    ("planview.edit", "planViews"),
    ("view.edit", "views"),
];

/// The parameter that says which thing `cmd` changes, and the name of its value in the thing's row.
fn which(cmd: &str) -> (&'static str, &'static str) {
    match cmd {
        "level.edit" => ("level", "index"),
        "camera.edit" | "planview.edit" => ("name", "name"),
        _ => ("id", "id"),
    }
}

/// Values that are read and cannot be given back, with the words of the refusal: the row says something about the thing
/// that is not its own to set.
const REFUSED: &[(&str, &str, &str)] = &[
    // A square head has no rise, and only a door has a hinge.
    ("opening.edit", "topRise", "must be a number above 0"),
    ("opening.edit", "hinge", "belongs to a door"),
    // A cabinet goes to a wall with both.
    ("cabinet.edit", "wall", "`offset` is required with `wall`"),
    ("cabinet.edit", "sinkBase", "is only for base cabinets"),
    // The counter of a cabinet is listed with the others and set on the cabinet.
    ("countertop.edit", "", "unknown countertop `cb"),
    ("backsplash.edit", "material", "no library item `default:"),
    // How many layers were captured: `capture` takes them anew.
    ("planview.edit", "layers", "`layers.snapshot` is not a parameter"),
    ("soffit.edit", "over", "must list 1 to 256 cabinets"),
    ("electrical.edit", "ports", "is only valid for the `combo` kind"),
    // The points say where a strip is.
    ("lightfixture.edit", "at", "a strip's position follows its"),
    ("lightfixture.edit", "kind", "a strip's `kind` cannot change"),
    // Nothing would change, and it says so.
    ("schedule.edit", "", "no changes specified"),
];

/// Values that say how the thing is held as well as where it is, and what else of the row goes with them.
const LETS_GO: &[(&str, &str, &[&str])] = &[
    // A beam with a height of its own rests on no posts, and a soffit with one hangs at no depth from the ceiling.
    ("beam.edit", "bottom", &["restsOnPosts"]),
    ("soffit.edit", "bottom", &["depth"]),
    // A place in the plan takes it off its wall, and with that its turn, and puts it on the shown level.
    ("cabinet.edit", "at", &["alongWall", "wall", "rotation", "level", "counterTop"]),
    ("fixture.edit", "at", &["rotation", "level"]),
];

/// A value read back under the name it is set with, and measured from the same place, can be given back: the thing
/// stays as it was.
#[test]
fn what_is_read_can_be_given_back() {
    let mut s = upstairs();
    let mut wrong = Vec::new();
    for (cmd, part) in EDITS {
        let read = |s: &mut Session| {
            let mut v = s.execute("arch.inspect", &json!({*part: true})).unwrap()[*part].take();
            forget(&mut v);
            v
        };
        let (by, key) = which(cmd);
        let before = read(&mut s);
        let rows = before.as_array().unwrap_or_else(|| panic!("{part}: {before}"));
        assert!(!rows.is_empty(), "the house has no {part}");
        let names: Vec<String> = param_paths(cmd).unwrap().into_iter().map(|(p, _)| p).filter(|p| p != by && !p.contains(['.', '['])).collect();
        for row in rows {
            for name in names.iter().filter(|n| row.get(n.as_str()).is_some_and(|v| !v.is_null())) {
                let kept = s.doc().unwrap().clone();
                let p = json!({by: row[key], name.as_str(): row[name.as_str()]});
                match s.execute(cmd, &p) {
                    Err(e) => {
                        let e = e.to_string();
                        if !REFUSED.iter().any(|(c, n, why)| c == cmd && (n.is_empty() || n == name) && e.contains(why)) {
                            wrong.push(format!("{cmd} {p}: {e}"));
                        }
                    }
                    Ok(_) => {
                        let after = read(&mut s);
                        let now = after.as_array().and_then(|a| a.iter().find(|r| r[key] == row[key])).cloned().unwrap_or_default();
                        let goes = LETS_GO.iter().find(|(c, n, _)| c == cmd && n == name).map_or(&[][..], |(_, _, keys)| keys);
                        let differs = row.as_object().unwrap().iter().filter(|(k, v)| !goes.contains(&k.as_str()) && !same(v, &now[k.as_str()]));
                        wrong.extend(differs.map(|(k, v)| format!("{cmd} {p} made `{k}` {} of {v}", now[k.as_str()])));
                    }
                }
                *s.doc_mut().unwrap() = kept;
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Equal, but for the last digits of a number.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => (a.as_f64().unwrap_or(0.0) - b.as_f64().unwrap_or(1.0)).abs() < 1e-9,
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Object(a), Value::Object(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}
