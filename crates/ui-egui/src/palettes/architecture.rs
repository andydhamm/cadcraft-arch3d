//! The Architecture tab of the Tool Sets: the placing command of each building family.

use super::Tool;
use crate::icons::Icon;

/// Architecture groups: (name, first row, more). Every command id is registered by the engine.
pub const ARCHITECTURE: &[(&str, &[Tool], &[Tool])] = &[
    (
        "Walls",
        &[(Icon::ArchWall, "wall", "Wall"), (Icon::ArchNiche, "niche", "Niche")],
        &[(Icon::ArchSplit, "wall.split", "Split Wall"), (Icon::ArchDetect, "archdetect", "Detect from Linework")],
    ),
    (
        "Doors and Windows",
        &[(Icon::ArchDoor, "door", "Door"), (Icon::ArchWindow, "window", "Window"), (Icon::ArchGarage, "garagedoor", "Garage Door")],
        &[(Icon::ArchOpening, "opening.edit", "Edit Opening"), (Icon::ArchMove, "arch.opening.move", "Move Opening")],
    ),
    (
        "Rooms and Levels",
        &[(Icon::ArchRoom, "room", "Room"), (Icon::ArchLevel, "level", "Level")],
        &[
            (Icon::ArchRoom, "roomdetect", "Room Detect"),
            (Icon::ArchLabel, "room.label", "Room Label"),
            (Icon::ArchLevels, "level.show", "Show Level"),
            (Icon::ArchMolding, "room.moldings", "Room Moldings"),
        ],
    ),
    ("Stairs and Railings", &[(Icon::ArchStair, "stair", "Stair"), (Icon::ArchRailing, "railing", "Railing")], &[]),
    (
        "Roof and Ceilings",
        &[(Icon::ArchRoof, "roofauto", "Roof Automatic"), (Icon::ArchRoof, "roofplane", "Roof Plane")],
        &[(Icon::ArchCeiling, "tray", "Tray Ceiling"), (Icon::ArchSoffit, "soffit", "Soffit")],
    ),
    ("Foundation and Deck", &[(Icon::ArchFoundation, "foundation", "Foundation"), (Icon::ArchDeck, "deck", "Deck")], &[]),
    (
        "Kitchen and Bath",
        &[(Icon::ArchCabinet, "cabinet", "Cabinet"), (Icon::ArchCountertop, "countertop", "Countertop"), (Icon::ArchFixture, "fixture", "Fixture")],
        &[(Icon::ArchFill, "cabinet.fill", "Fill Cabinet Run"), (Icon::ArchBacksplash, "backsplash", "Backsplash")],
    ),
    (
        "Electrical and Lighting",
        &[(Icon::ArchLight, "lightfixture", "Light Fixture"), (Icon::ArchOutlet, "outlet", "Outlet"), (Icon::ArchSwitch, "switch", "Switch")],
        &[
            (Icon::ArchLightSet, "lightset", "Light Set"),
            (Icon::ArchWire, "connection", "Connection"),
            (Icon::ArchOutlet, "outlets.auto", "Auto Outlets"),
        ],
    ),
    (
        "Site and Terrain",
        &[(Icon::ArchSite, "site", "Site Location"), (Icon::ArchTerrain, "terrain", "Terrain"), (Icon::ArchPlant, "plant", "Plant")],
        &[(Icon::ArchContour, "terrain.contours", "Contours"), (Icon::ArchCutFill, "terrain.volumes", "Cut and Fill")],
    ),
    (
        "Dimensions and Schedules",
        &[(Icon::ArchDimension, "dimauto", "Auto Exterior Dimensions"), (Icon::ArchSchedule, "schedule", "Schedule")],
        &[(Icon::ArchDrive, "dimdrive", "Drive Dimension"), (Icon::ArchPlanView, "planview", "New Plan View")],
    ),
    (
        "Views and Sheets",
        &[(Icon::ArchElevation, "elevation", "Elevation"), (Icon::ArchSection, "section", "Section"), (Icon::ArchCamera, "camera", "Camera")],
        &[(Icon::ArchView3d, "view3d", "3D View"), (Icon::ArchWalk, "walkthrough", "Walkthrough"), (Icon::ArchSheet, "sheet", "Sheet")],
    ),
    (
        "Render",
        &[(Icon::ArchRender, "render", "Render 3D"), (Icon::ArchLook, "look", "Render Look"), (Icon::ArchSun, "sun", "Sun")],
        &[(Icon::ArchSunStudy, "sunstudy", "Sun Study"), (Icon::ArchLadder, "render.ladder", "Realism Ladder")],
    ),
];

/// The tool set as `workspace.catalog` reports it: `{"toolSet": {"tab", "groups": [{"name", "tools": [{"command", "label"}]}]}}`.
pub fn catalog_json() -> serde_json::Value {
    let groups: Vec<_> = ARCHITECTURE
        .iter()
        .map(|(name, large, small)| {
            let tools: Vec<_> =
                large.iter().chain(small.iter()).map(|(_, cmd, label)| serde_json::json!({"command": cmd, "label": crate::i18n::t(label)})).collect();
            serde_json::json!({"name": crate::i18n::t(name), "tools": tools})
        })
        .collect();
    serde_json::json!({"toolSet": {"tab": "Architecture", "groups": groups}})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palettes::{DRAFTING, MODELING};

    #[test]
    fn architecture_tab_has_the_twelve_groups_in_order() {
        let names: Vec<&str> = ARCHITECTURE.iter().map(|g| g.0).collect();
        assert_eq!(
            names,
            [
                "Walls",
                "Doors and Windows",
                "Rooms and Levels",
                "Stairs and Railings",
                "Roof and Ceilings",
                "Foundation and Deck",
                "Kitchen and Bath",
                "Electrical and Lighting",
                "Site and Terrain",
                "Dimensions and Schedules",
                "Views and Sheets",
                "Render",
            ]
        );
    }

    #[test]
    fn every_architecture_tool_is_a_registered_command() {
        for (group, large, small) in ARCHITECTURE {
            for (_, id, _) in large.iter().chain(small.iter()) {
                assert!(cadcraft_engine::find_command(id).is_some(), "{group}: {id} is not a registered command");
            }
        }
    }

    #[test]
    fn no_architecture_group_holds_more_than_eight_tools() {
        for (group, large, small) in ARCHITECTURE {
            let n = large.len() + small.len();
            assert!((1..=8).contains(&n), "{group} holds {n} tools");
        }
    }

    #[test]
    fn drafting_and_modeling_tabs_are_unchanged() {
        assert_eq!(DRAFTING.first().map(|g| g.0), Some("Draw"));
        assert!(DRAFTING.iter().flat_map(|g| g.1.iter()).any(|t| t.1 == "line"));
        assert_eq!(MODELING.first().map(|g| g.0), Some("Primitives"));
        assert!(MODELING.iter().flat_map(|g| g.1.iter()).any(|t| t.1 == "box"));
        assert!(ARCHITECTURE.iter().all(|a| DRAFTING.iter().chain(MODELING.iter()).all(|g| g.0 != a.0)));
    }

    #[test]
    fn workspace_catalog_lists_the_tool_set() {
        let v = catalog_json();
        assert_eq!(v["toolSet"]["tab"], "Architecture");
        assert_eq!(v["toolSet"]["groups"].as_array().map(Vec::len), Some(ARCHITECTURE.len()));
        assert_eq!(v["toolSet"]["groups"][0]["tools"][0]["command"], "wall");
        assert!(v["toolSet"]["groups"][0]["tools"][0]["label"].is_string());
    }
}
