//! The names that the parameters of the house commands had before December 2026. None of them is taken: a call with one
//! is refused, and told what the name is now.

/// The old name with the names it is in, what became of it, and the commands that took it.
const OLD: &[(&str, &str, &[&str])] = &[
    ("a", "is now `from`", &["view.dim"]),
    ("add[].mature_height", "is now `matureHeight`", &["plant.species"]),
    ("add[].mature_spread", "is now `matureSpread`", &["plant.species"]),
    ("add[].planted_height", "is now `plantedHeight`", &["plant.species"]),
    ("add[].years_to_mature", "is now `yearsToMature`", &["plant.species"]),
    ("apply", "is now the command `library.filter.apply` with `name`", &["library.filter"]),
    ("apron", "is now `apronHeight`", &["opening.trim"]),
    ("area", "is now `labelArea`", &["room.label"]),
    ("area", "is now `polygon`", &["framing"]),
    ("azimuth", "is now `azimuthBy`, degrees to turn by", &["camera.orbit"]),
    ("b", "is now `to`", &["view.dim"]),
    ("base", "is now `baseEdge`", &["roofplane"]),
    ("base", "is now `baseHeight`", &["post", "post.edit"]),
    ("baseCap", "is now `baseCapThickness`", &["wall.trim"]),
    ("belt", "is now `beltHeight`", &["wall.trim"]),
    ("boards", "is now `boardDirection`", &["deck", "deck.edit"]),
    ("bottom", "is now `bottomColor`", &["backdrop", "library.place"]),
    ("braceSize", "is now `braceThickness`", &["beam", "beam.edit"]),
    ("brightness", "is now `skyLuminance`, cd/m²", &["backdrop"]),
    ("calibrate.objects[].material.metallic", "is now `metalness`", &["render"]),
    ("cap", "is now `capThickness`", &["opening.trim", "room.wainscot"]),
    ("capital", "is now `capitalHeight`", &["post", "post.edit"]),
    ("casing", "is now `casingWidth`", &["casedopening", "door", "garagedoor", "window"]),
    ("ceiling", "is now `ceilingHeight`", &["room", "level", "level.edit", "room.edit"]),
    ("colour", "is now `color`", &["backdrop", "library.place", "material.new"]),
    ("corner", "is now `cornerWidth`", &["wall.trim"]),
    ("delete", "is now the command `camera.delete` with `name`", &["camera"]),
    ("delete", "is now the command `library.filter.delete` with `name`", &["library.filter"]),
    ("delete", "is now the command `lightset.delete` with `name`", &["lightset"]),
    ("delete", "is now the command `plant.delete` with `id`", &["plant"]),
    ("delete", "is now the command `sunangle.delete` with `name`", &["sunangle"]),
    ("delete", "is now the command `terrain.modify.delete` with `id`", &["terrain.modify"]),
    ("distance", "is now `distanceFactor`, the distance times this", &["camera.orbit"]),
    ("edit", "is now the command `roofplane.edit` with `id`", &["roofplane"]),
    ("elevation", "is now `elevationBy`, degrees to turn by", &["camera.orbit"]),
    ("elevation", "is now `top`", &["countertop"]),
    ("exposure.mode", "is gone: `exposure` is \"auto\" or {ev100}", &["camera", "camera.edit", "look", "render"]),
    ("face", "is now `side`", &["niche"]),
    ("fascia", "is now `fasciaDepth`", &["roofplane", "roofplane.edit"]),
    ("file", "is now `path`", &["backdrop", "plant.species"]),
    ("floor", "is now `floorHeight`", &["room", "room.edit"]),
    ("footing", "is now `footingDepth`", &["wall"]),
    ("frieze", "is now `friezeHeight`", &["wall.trim"]),
    ("from", "is now `path`", &["library.install"]),
    ("handle", "is now `dimension`", &["dimdrive"]),
    ("head", "is now `headBoardHeight`", &["opening.trim"]),
    ("height", "is now `bottom`", &["canopy"]),
    ("id", "is now `item`", &["library.item"]),
    ("id", "is now the command `room.edit` with `id`", &["room"]),
    ("index", "is now the command `level.edit` with `level`", &["level"]),
    ("insert", "is now `at`", &["elevation", "section", "view.edit"]),
    ("joistDepth", "is now `joistSize`, a name or thickness x depth in millimetres: \"2x10\" or \"38x240\"", &["framing"]),
    ("joint", "is now `jointWidth`", &["wall.cast"]),
    ("keystone", "is now `keystoneWidth`", &["opening.trim", "beam", "beam.edit"]),
    ("lat", "is now `latitude`", &["sun"]),
    ("licence", "is now `license`", &["library.local"]),
    ("list", "is now the command `camera.list`", &["camera"]),
    ("list", "is now the command `lightset.list`", &["lightset"]),
    ("list", "is now the command `sunangle.list`", &["sunangle"]),
    ("lumensPerMetre", "is now `lumensPerMeter`", &["lightfixture", "lightfixture.edit"]),
    ("material.colour", "is now `color`", &["library.edit"]),
    ("material.pattern.colours", "is now `colors`", &["library.edit"]),
    ("material.pattern.grout.colour", "is now `color`", &["library.edit"]),
    ("material.pattern.groutColour", "is now `grout.color`", &["library.edit"]),
    ("material.pattern.groutWidth", "is now `grout.width`", &["library.edit"]),
    ("maxRiser", "is now `maxRiserHeight`", &["stair", "stair.edit"]),
    ("minTread", "is now `minTreadDepth`", &["stair"]),
    ("molding", "is now `moldingSize`", &["room.beams"]),
    ("note", "is now `id`", &["view.note.delete"]),
    ("opening", "is now `id`", &["arch.opening.move"]),
    ("openings", "is now `ids`", &["opening.frame", "opening.trim"]),
    ("out", "is now `path`", &["render", "render.ladder", "sunstudy"]),
    ("pair", "is now `pairSpacing`", &["post", "post.edit"]),
    ("panel", "is now `panelSize`", &["room.wainscot"]),
    ("parapet", "is now `parapetHeight`", &["roof.edit", "roofauto"]),
    ("parapetCap", "is now `parapetCapThickness`", &["roof.edit", "roofauto"]),
    ("path", "is now `points`", &["lightfixture", "lightfixture.edit", "railing"]),
    ("path.polyline", "is now `points`", &["terrain.modify"]),
    ("pattern.colours", "is now `colors`", &["material.new"]),
    ("pattern.grout.colour", "is now `color`", &["material.new"]),
    ("pierCap", "is now `pierCapThickness`", &["post", "post.edit"]),
    ("pitchRise", "is now `pitch`, rise in 12", &["roofplane", "roof.edit", "roofauto", "roofplane.edit"]),
    ("pitchRun", "is gone: `pitch` is the rise in 12", &["roofauto", "roofplane", "roofplane.edit", "roof.edit"]),
    ("planCut", "is now `planCutHeight`", &["stair", "stair.edit"]),
    ("planView", "is now `view`", &["sheet"]),
    ("plinth", "is now `plinthHeight`", &["opening.trim"]),
    ("poché", "is now `poche`", &["arch.inspect"]),
    ("point", "is now `at`", &["arch.opening.move", "casedopening", "door", "garagedoor", "niche", "outlet", "switch", "window", "illuminance"]),
    ("points", "is now `polygon`", &["deck", "roofplane", "room"]),
    ("rafterTails", "is now `rafterTailSpacing`", &["roof.edit", "roofauto", "roofplane", "roofplane.edit"]),
    ("rafterDepth", "is now `rafterSize`, a name or thickness x depth in millimetres: \"2x8\" or \"38x190\"", &["framing"]),
    ("rail", "is now `railWidth`", &["room.wainscot"]),
    ("recess", "is now `recessDepth`", &["casedopening", "door", "garagedoor", "window"]),
    ("remove", "is now `removeAt`", &["framing"]),
    ("returns", "is now `returnLength`", &["roof.edit", "roofauto", "roofplane", "roofplane.edit"]),
    ("rise", "is now `totalRise`, the stair's whole height", &["stair", "stair.edit"]),
    ("room", "is now `id`", &["room.label"]),
    ("room", "is now `id` for one room, `ids` for several or \"all\"", &["room.moldings"]),
    ("rooms", "is now `ids`", &["room.beams", "room.wainscot"]),
    ("run", "is now `cabinet`", &["countertop.detach"]),
    ("run", "is now `counter`", &["backsplash"]),
    ("run", "is now `id`", &["cabinet.fill"]),
    ("samples", "is now `samplePoints`", &["render"]),
    ("save", "is now `name`", &["camera", "library.filter"]),
    ("sides", "is now `sideAngle`", &["tray", "tray.edit"]),
    ("sill", "is now `sillThickness`", &["opening.trim"]),
    ("size", "is now `paper`", &["sheet"]),
    ("soffit", "is now `soffitDepth`", &["roofplane", "roofplane.edit"]),
    ("split", "is now `risersToLanding`", &["stair", "stair.edit"]),
    ("stock", "is gone: a size gives the thickness too, as `exteriorStudSize` \"2x6\" or \"38x140\"", &["framing"]),
    ("structure", "is now `structureThickness`", &["level", "level.edit"]),
    ("through", "is now `curvePoints`", &["roofplane", "roof.edit", "roofauto", "roofplane.edit"]),
    ("top", "is now `toCeiling`, true or false", &["backsplash", "backsplash.edit"]),
    ("top", "is now `topColor`", &["backdrop", "library.place"]),
    ("top", "is now `topShape`", &["casedopening", "window"]),
    ("tread", "is now `treadDepth`", &["stair", "stair.edit"]),
    ("type", "is now `kind`", &["foundation", "foundation.edit"]),
    ("underside", "is now `undersideDepth`", &["stair", "stair.edit"]),
    ("upperRise", "is now `upperPitch`, rise in 12", &["roof.edit", "roofauto"]),
    ("use", "is now the command `camera.use` with `name`", &["camera"]),
    ("view", "is now `id`", &["view.delete"]),
    ("wall", "is now `id`", &["arch.wall.move", "arch.wall.stretch", "wall.gable", "wall.roof", "wall.edit"]),
    ("walls", "is now `ids`", &["wall.cast", "wall.trim"]),
    ("walls[].directive", "is now `roof`", &["roofauto"]),
    ("waterTable", "is now `waterTableHeight`", &["wall.trim"]),
];

/// What became of the name at `path`, such as `walls[0].directive`, of the command `id`.
pub(super) fn now(id: &str, path: &str) -> Option<&'static str> {
    // A place in a list is no part of the name: `walls[0]` is `walls[]`.
    let mut plain = String::new();
    for c in path.chars() {
        if !(plain.ends_with('[') && c.is_ascii_digit()) {
            plain.push(c);
        }
    }
    OLD.iter().find(|(old, _, ids)| *old == plain && ids.contains(&id)).map(|(_, now, _)| *now)
}

/// What a command that is gone is called now.
pub(crate) fn command(id: &str) -> Option<&'static str> {
    match id {
        "camera.update" => Some("camera.edit"),
        "furnishing.centre" => Some("furnishing.center"),
        "sheetset" => Some("project.info"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::param_paths;

    /// An old name is in no table, the name it points to is, and the commands it points to exist.
    #[test]
    fn the_old_names_point_to_names_that_are_taken() {
        let mut bad = Vec::new();
        for (old, now, ids) in OLD {
            for id in *ids {
                let Some(taken) = param_paths(id) else {
                    bad.push(format!("{id} has no table"));
                    continue;
                };
                let taken: Vec<&str> = taken.iter().map(|(path, _)| path.as_str()).collect();
                if taken.contains(old) {
                    bad.push(format!("{id} still takes `{old}`"));
                }
                // The words in backticks: commands, names, or a part of a name beside the old one.
                let base = old.rsplit_once('.').map(|(b, _)| format!("{b}."));
                for word in now.split('`').skip(1).step_by(2).filter(|w| w.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')) {
                    let beside = base.as_ref().map(|b| format!("{b}{word}"));
                    let elsewhere = now.split('`').skip(1).step_by(2).filter_map(param_paths).flatten().any(|(path, _)| path == word);
                    let known = taken.contains(&word) || beside.is_some_and(|b| taken.contains(&b.as_str())) || elsewhere;
                    if !known && crate::find_command(word).is_none() {
                        bad.push(format!("{id}: `{old}` {now}: `{word}` is unknown"));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
        for gone in ["camera.update", "furnishing.centre", "sheetset"] {
            assert!(crate::find_command(gone).is_none() && command(gone).is_some_and(|now| crate::find_command(now).is_some()), "{gone}");
        }
    }
}
