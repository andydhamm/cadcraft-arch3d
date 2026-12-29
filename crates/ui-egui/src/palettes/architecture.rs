//! The Architecture tab of the Tool Sets: the placing command of each building family.

use super::Tool;
use crate::icons::Icon;

/// Architecture groups: (name, first row, more). Every command id is registered by the engine.
pub const ARCHITECTURE: &[(&str, &[Tool], &[Tool])] = &[
    (
        "Walls",
        &[(Icon::ArchWall, "wall", "Wall"), (Icon::ArchNiche, "niche", "Niche")],
        &[
            (Icon::ArchSplit, "wall.split", "Split Wall"),
            (Icon::ArchDetect, "archdetect", "Detect from Linework"),
            (Icon::ArchPost, "post", "Post"),
            (Icon::ArchBeam, "beam", "Beam"),
            (Icon::ArchSplit, "wall.trim", "Exterior Trim"),
            (Icon::ArchWall, "framing", "Framing"),
        ],
    ),
    (
        "Doors and Windows",
        &[
            (Icon::ArchDoor, "door", "Door"),
            (Icon::ArchWindow, "window", "Window"),
            (Icon::ArchGarage, "garagedoor", "Garage Door"),
            (Icon::ArchCased, "casedopening", "Cased Opening"),
        ],
        &[
            (Icon::ArchOpening, "opening.edit", "Edit Opening"),
            (Icon::ArchMove, "arch.opening.move", "Move Opening"),
            (Icon::ArchCased, "opening.trim", "Door and Window Trim"),
            (Icon::ArchWindow, "opening.frame", "Window Frame"),
        ],
    ),
    (
        "Rooms and Levels",
        &[(Icon::ArchRoom, "room", "Room"), (Icon::ArchLevel, "level", "Level")],
        &[
            (Icon::ArchRoom, "roomdetect", "Room Detect"),
            (Icon::ArchLabel, "room.label", "Room Label"),
            (Icon::ArchLevels, "level.show", "Show Level"),
            (Icon::ArchMolding, "room.moldings", "Room Moldings"),
            (Icon::ArchMolding, "room.wainscot", "Wainscot"),
        ],
    ),
    ("Stairs and Railings", &[(Icon::ArchStair, "stair", "Stair"), (Icon::ArchRailing, "railing", "Railing")], &[]),
    (
        "Roof and Ceilings",
        &[(Icon::ArchRoof, "roofauto", "Roof Automatic"), (Icon::ArchRoof, "roofplane", "Roof Plane")],
        &[
            (Icon::ArchCeiling, "tray", "Tray Ceiling"),
            (Icon::ArchSoffit, "soffit", "Soffit"),
            (Icon::ArchBeam, "room.beams", "Ceiling Beams"),
            (Icon::ArchDormer, "dormer", "Dormer"),
            (Icon::ArchSkylight, "skylight", "Skylight"),
        ],
    ),
    (
        "Foundation and Deck",
        &[(Icon::ArchFoundation, "foundation", "Foundation"), (Icon::ArchDeck, "deck", "Deck")],
        &[
            (Icon::ArchWall, "wall.framing", "Wall Framing"),
            (Icon::ArchCased, "opening.framing", "Opening Framing"),
            (Icon::ArchBeam, "room.framing", "Room Framing"),
            (Icon::ArchBeam, "roof.framing", "Roof Framing"),
            (Icon::ArchWall, "wall.cast", "Cast Concrete Wall"),
            (Icon::ArchSoffit, "canopy", "Canopy"),
        ],
    ),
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
        &[
            (Icon::ArchView3d, "view3d", "3D View"),
            (Icon::ArchWalk, "walkthrough", "Walkthrough"),
            (Icon::ArchSheet, "sheet", "Sheet"),
            (Icon::ArchPlanView, "framing.plan", "Framing Plan"),
            (Icon::ArchPlanView, "framing.ceilings", "Ceiling Framing Plan"),
            (Icon::ArchPlanView, "framing.roofs", "Roof Framing Plan"),
            (Icon::ArchElevation, "framing.walls", "Wall Framing Drawings"),
        ],
    ),
    (
        "Render",
        &[(Icon::ArchRender, "render", "Render 3D"), (Icon::ArchLook, "look", "Render Look"), (Icon::ArchSun, "sun", "Sun")],
        &[
            (Icon::ArchSunStudy, "sunstudy", "Sun Study"),
            (Icon::ArchLadder, "render.ladder", "Realism Ladder"),
            (Icon::ArchPaint, "paint.material", "Material Painter"),
        ],
    ),
];

/// The Architecture tool set as `workspace.catalog` reports it.
pub fn tool_set_json() -> serde_json::Value {
    let groups: Vec<_> = ARCHITECTURE
        .iter()
        .map(|(name, large, small)| {
            let tools: Vec<_> =
                large.iter().chain(small.iter()).map(|(_, cmd, label)| serde_json::json!({ "command": cmd, "label": label })).collect();
            serde_json::json!({ "name": name, "tools": tools })
        })
        .collect();

    serde_json::json!({ "tab": "Architecture", "groups": groups })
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
    fn workspace_catalog_has_the_tool_set_and_the_menu_bar_tree() {
        let v = crate::menus::architecture_catalog_json(&crate::CadApp::new(cadcraft_engine::Session::new(), crate::Services::default()));
        assert_eq!(v["toolSet"]["tab"], "Architecture");
        assert_eq!(v["toolSet"]["groups"].as_array().map(Vec::len), Some(ARCHITECTURE.len()));
        assert_eq!(v["toolSet"]["groups"][0]["tools"][0]["command"], "wall");
        assert!(v["toolSet"]["groups"][0]["tools"][0]["label"].is_string());
    }

    #[test]
    fn workspace_catalog_menu_groups_follow_the_tool_set_then_library_and_detect() {
        let v = crate::menus::architecture_catalog_json(&crate::CadApp::new(cadcraft_engine::Session::new(), crate::Services::default()));
        let menu = v["menu"].clone();
        let names = menu["items"].as_array().unwrap().iter().map(|entry| entry["name"].as_str().unwrap()).collect::<Vec<_>>();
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
                "Library",
                "Detect",
            ]
        );
    }

    #[test]
    fn workspace_catalog_menu_reaches_every_architecture_command_within_two_levels() {
        let v = crate::menus::architecture_catalog_json(&crate::CadApp::new(cadcraft_engine::Session::new(), crate::Services::default()));
        let registered = v["architectureCommands"].as_array().unwrap();
        let menu = v["menu"]["items"].as_array().unwrap();
        let mut reach = Vec::new();
        fn walk(node: &serde_json::Value, depth: usize, reach: &mut Vec<String>) {
            let items = node["items"].as_array().unwrap();
            assert!(items.len() <= 16, "menu level has too many items: {node:?}");
            for item in items {
                if item.get("items").is_some() {
                    assert!(depth < 2, "submenu deeper than two levels: {item:?}");
                    walk(item, depth + 1, reach);
                } else {
                    reach.push(item["command"].as_str().unwrap().to_string());
                }
            }
        }
        for entry in menu {
            walk(entry, 0, &mut reach);
        }
        let reach_set = reach.iter().map(String::as_str).collect::<std::collections::HashSet<_>>();
        let registered_set = registered.iter().map(|v| v.as_str().unwrap()).collect::<std::collections::HashSet<_>>();
        let missing = registered_set.difference(&reach_set).copied().collect::<Vec<_>>();
        assert!(missing.is_empty(), "architectureCommands missing from menu: {missing:?}");
    }

    #[test]
    fn workspace_catalog_lists_the_tool_set() {
        let v = crate::menus::architecture_catalog_json(&crate::CadApp::new(cadcraft_engine::Session::new(), crate::Services::default()));
        assert_eq!(v["toolSet"]["tab"], "Architecture");
        let groups = v["toolSet"]["groups"].as_array().unwrap();
        assert_eq!(groups.len(), ARCHITECTURE.len());
        assert_eq!(groups[0]["name"], "Walls");
        assert_eq!(groups[0]["tools"][0]["command"], "wall");
        assert!(groups[0]["tools"][0]["label"].is_string());
    }

    #[test]
    fn workspace_catalog_lists_every_architecture_command_within_two_submenu_levels() {
        let v = crate::menus::architecture_catalog_json(&crate::CadApp::new(cadcraft_engine::Session::new(), crate::Services::default()));
        let registered = v["architectureCommands"].as_array().unwrap();
        let menu = v["menu"]["items"].as_array().unwrap();
        let mut reach = Vec::new();
        fn walk(node: &serde_json::Value, depth: usize, reach: &mut Vec<String>) {
            let items = node["items"].as_array().unwrap();
            assert!(items.len() <= 16, "menu level has too many items: {node:?}");
            for item in items {
                if item.get("items").is_some() {
                    assert!(depth < 2, "submenu deeper than two levels: {item:?}");
                    walk(item, depth + 1, reach);
                } else {
                    reach.push(item["command"].as_str().unwrap().to_string());
                }
            }
        }
        for entry in menu {
            walk(entry, 0, &mut reach);
        }
        let reach_set = reach.iter().map(String::as_str).collect::<std::collections::HashSet<_>>();
        let registered_set = registered.iter().map(|v| v.as_str().unwrap()).collect::<std::collections::HashSet<_>>();
        let missing = registered_set.difference(&reach_set).copied().collect::<Vec<_>>();
        assert!(missing.is_empty(), "architectureCommands missing from menu: {missing:?}");
    }

    #[test]
    fn architecture_menu_groups_follow_the_tool_set_then_library_and_detect() {
        let v = crate::menus::architecture_catalog_json(&crate::CadApp::new(cadcraft_engine::Session::new(), crate::Services::default()));
        let names = v["menu"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|entry| entry.get("items").map(|_| entry["name"].as_str().unwrap()))
            .collect::<Vec<_>>();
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
                "Library",
                "Detect",
            ]
        );
    }

    #[test]
    fn architecture_menu_shows_in_both_workspaces() {
        let v = crate::menus::architecture_catalog_json(&crate::CadApp::new(cadcraft_engine::Session::new(), crate::Services::default()));
        assert_eq!(v["menu"]["name"], "Architecture");
        let app = crate::CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        let tree = crate::menus::tree(&app);
        assert!(tree.iter().any(|(name, _)| name == "Architecture"));
        assert!(tree.iter().any(|(name, _)| name == "File"));
    }

    #[test]
    fn tool_set_json_has_correct_structure() {
        let json = tool_set_json();
        assert_eq!(json["tab"], "Architecture");
        let groups = json["groups"].as_array().expect("groups should be an array");
        assert_eq!(groups.len(), ARCHITECTURE.len());

        for (i, group) in ARCHITECTURE.iter().enumerate() {
            let (name, large, small) = group;
            let json_group = &groups[i];
            assert_eq!(json_group["name"], *name);

            let tools = json_group["tools"].as_array().expect("tools should be an array");
            let expected_count = large.len() + small.len();
            assert_eq!(tools.len(), expected_count, "Group {name} tool count mismatch");

            for (j, (_, cmd, label)) in large.iter().chain(small.iter()).enumerate() {
                assert_eq!(tools[j]["command"], *cmd);
                assert_eq!(tools[j]["label"], *label);
            }
        }
    }

    #[test]
    fn tool_set_commands_are_unique_within_group() {
        for (name, large, small) in ARCHITECTURE {
            let mut seen = std::collections::HashSet::new();
            for (_, cmd, _) in large.iter().chain(small.iter()) {
                assert!(seen.insert(cmd), "Duplicate command {cmd} in group {name}");
            }
        }
    }

    #[test]
    fn tool_set_labels_are_non_empty() {
        for (name, large, small) in ARCHITECTURE {
            for (_, cmd, label) in large.iter().chain(small.iter()) {
                assert!(!label.is_empty(), "Empty label for command {cmd} in group {name}");
            }
        }
    }

    /// The opening and casework tools the phase-31 spec names are all on the tab, in the groups a
    /// user finds them in.
    #[test]
    fn the_tab_offers_the_opening_and_casework_tools() {
        let commands: Vec<&str> = ARCHITECTURE.iter().flat_map(|(_, large, small)| large.iter().chain(small.iter()).map(|(_, id, _)| *id)).collect();
        for id in ["door", "window", "garagedoor", "casedopening", "opening.edit", "cabinet", "niche"] {
            assert!(commands.contains(&id), "the tab offers {id}");
        }
    }

    /// No group name is repeated, so the menu and the Tool Sets can key a group by its name.
    #[test]
    fn every_architecture_group_name_is_unique() {
        let mut seen = std::collections::HashSet::new();
        for (name, _, _) in ARCHITECTURE {
            assert!(seen.insert(name), "the group {name} is named twice");
        }
    }
}
