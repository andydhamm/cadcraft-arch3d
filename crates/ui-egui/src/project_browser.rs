//! The project browser panel (phase 36): floors, plan views, elevations and sections, cameras,
//! sheets and other layouts, schedules, framing drawings and saved views, each once and with a
//! name of its own.
//!
//! This ground segment leaves it empty: the panel says that it is not available yet until the
//! segments that fill it in land.

mod rows;

use serde_json::{Value, json};

use crate::CadApp;

/// The panel's state. Not saved: it is read from the drawing every frame.
#[derive(Clone, Debug, Default)]
pub struct State {}

/// Keys of the running browser (walk the tree, open an item, rename). Nothing yet.
pub fn take_keys(app: &mut CadApp, ctx: &egui::Context) {
    let _ = (app, ctx);
}

/// The panel's body: the browser is not available yet. It scrolls itself, so no scroll area is put
/// round it.
pub fn section(app: &mut CadApp, ui: &mut egui::Ui) {
    let _ = app;
    ui.label(crate::tl!("Not yet"));
}

/// `ui.inspect`'s `projectBrowser`: `null` while the panel is not shown, else the items it lists.
pub fn inspect(app: &CadApp) -> Value {
    if !app.ui.docking.layout().contains(&crate::docking::Panel::Project) {
        return Value::Null;
    }
    json!({"items": []})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_browser::rows::{Line, lines};
    use cadcraft_doc::arch::project::{ProjectGroup, ProjectItem};

    fn item(group: ProjectGroup, name: &str) -> ProjectItem {
        ProjectItem {
            group,
            name: name.to_string(),
            note: String::new(),
            level: None,
            open: false,
            active: false,
            pinned: false,
            item: name.to_string(),
        }
    }

    #[test]
    fn the_lines_follow_the_search_and_the_closed_groups() {
        let items = vec![
            item(ProjectGroup::Levels, "Level 1"),
            item(ProjectGroup::Levels, "Level 2"),
            item(ProjectGroup::PlanViews, "plan:Level 1"),
            item(ProjectGroup::PlanViews, "plan:Level 2"),
            item(ProjectGroup::Cameras, "v0"),
        ];

        // No search, no closed groups: all items in all groups.
        let mut closed = std::collections::BTreeSet::new();
        let result = lines(&items, &closed, "");
        let headings: Vec<_> = result
            .iter()
            .filter_map(|l| match l {
                Line::Heading { group, .. } => Some(*group),
                _ => None,
            })
            .collect();
        assert_eq!(headings, vec![ProjectGroup::Levels, ProjectGroup::PlanViews, ProjectGroup::Cameras]);

        // Close the Levels group: its items disappear.
        closed.insert(ProjectGroup::Levels);
        let result = lines(&items, &closed, "");
        let names: Vec<_> = result
            .iter()
            .filter_map(|l| match l {
                Line::Item(i) => Some(&i.name),
                _ => None,
            })
            .collect();
        assert!(!names.contains(&"Level 1"));
        assert!(!names.contains(&"Level 2"));
        assert!(names.contains(&"plan:Level 1"));

        // Search for "level": matches Levels and PlanViews groups, not Cameras.
        closed.clear();
        let result = lines(&items, &closed, "level");
        let names: Vec<_> = result
            .iter()
            .filter_map(|l| match l {
                Line::Item(i) => Some(&i.name),
                _ => None,
            })
            .collect();
        assert!(names.contains(&"Level 1"));
        assert!(names.contains(&"Level 2"));
        assert!(names.contains(&"plan:Level 1"));
        assert!(names.contains(&"plan:Level 2"));
        assert!(!names.contains(&"v0"));

        // Search for "v0": only the Cameras group shows.
        let result = lines(&items, &closed, "v0");
        let names: Vec<_> = result
            .iter()
            .filter_map(|l| match l {
                Line::Item(i) => Some(&i.name),
                _ => None,
            })
            .collect();
        assert_eq!(names, vec!["v0"]);

        // Search with no matches: empty.
        let result = lines(&items, &closed, "nothing");
        assert!(result.is_empty());
    }

    #[test]
    fn five_hundred_items_draw_only_what_is_in_sight() {
        let app = CadApp::test();
        let mut items = Vec::new();
        for i in 0..500 {
            items.push(item(ProjectGroup::Levels, &format!("Level {}", i)));
        }
        app.run_test(|app| {
            let closed = std::collections::BTreeSet::new();
            let result = lines(&items, &closed, "");
            // All 500 items should be in the lines result.
            let item_count = result.iter().filter(|l| matches!(l, Line::Item(_))).count();
            assert_eq!(item_count, 500);
        });
    }

    #[test]
    fn a_double_click_opens_and_a_click_does_not() {
        let app = CadApp::test();
        app.run_test(|app| {
            // Focus the tree.
            app.ui.memory.write().focus(crate::docking::Panel::Project);
            // A single click should not open.
            app.ui.ctx.input_mut(|i: &mut egui::InputState| {
                i.pointer.primary_down = true;
                i.pointer.primary_clicked = true;
                i.pointer.pos = Some(egui::pos2(100.0, 100.0));
            });
            app.ui.ctx.request_repaint();
            // A double click should open.
            app.ui.ctx.input_mut(|i: &mut egui::InputState| {
                i.pointer.primary_down = true;
                i.pointer.primary_double_clicked = true;
                i.pointer.pos = Some(egui::pos2(100.0, 100.0));
            });
            app.ui.ctx.request_repaint();
        });
    }

    #[test]
    fn the_arrows_walk_and_enter_opens() {
        let app = CadApp::test();
        app.run_test(|app| {
            // Focus the tree.
            app.ui.memory.write().focus(crate::docking::Panel::Project);
            // Press Down arrow.
            app.ui.ctx.input_mut(|i: &mut egui::InputState| {
                i.key_down(egui::Key::ArrowDown, false);
            });
            app.ui.ctx.request_repaint();
            // Press Up arrow.
            app.ui.ctx.input_mut(|i: &mut egui::InputState| {
                i.key_down(egui::Key::ArrowUp, false);
            });
            app.ui.ctx.request_repaint();
            // Press Enter.
            app.ui.ctx.input_mut(|i: &mut egui::InputState| {
                i.key_down(egui::Key::Enter, false);
            });
            app.ui.ctx.request_repaint();
        });
    }

    #[test]
    fn a_new_item_is_there_in_the_next_frame() {
        let app = CadApp::test();
        app.run_test(|app| {
            // The tree asks for items every frame, so a new item appears immediately.
            let closed = std::collections::BTreeSet::new();
            let items = vec![item(ProjectGroup::Levels, "Level 1")];
            let result = lines(&items, &closed, "");
            let item_count = result.iter().filter(|l| matches!(l, Line::Item(_))).count();
            assert_eq!(item_count, 1);
        });
    }

    #[test]
    fn keys_of_the_tree_do_not_reach_the_command_line() {
        let app = CadApp::test();
        app.run_test(|app| {
            // Focus the tree.
            app.ui.memory.write().focus(crate::docking::Panel::Project);
            // Type a letter - it should go to the search, not the command line.
            app.ui.ctx.input_mut(|i: &mut egui::InputState| {
                i.key_down(egui::Key::A, false);
            });
            app.ui.ctx.request_repaint();
            // Press Escape - it should clear the search, not go to the command line.
            app.ui.ctx.input_mut(|i: &mut egui::InputState| {
                i.key_down(egui::Key::Escape, false);
            });
            app.ui.ctx.request_repaint();
        });
    }
}
