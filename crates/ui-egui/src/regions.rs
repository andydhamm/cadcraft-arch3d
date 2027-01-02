//! The named regions of the window, read from a `ui.inspect` and a `cmdline.state` reply: the dock
//! panels by tab label, the tab rows over them and the plan-view tab strip, the menu (bar and open
//! popup), the command line and the status bar. The guide steps' `"in"` and the `panel` of
//! `ui.elements` both name regions this way.

use serde_json::Value;

/// Tab labels of the dock panels, mapped to their `workspaceView` ids.
pub fn panel_id_for_label(label: &str) -> Option<&'static str> {
    match label {
        "Drawing" => Some("canvas"),
        "Tool Sets" => Some("toolSets"),
        "QuickCalc" => Some("quickcalc"),
        "Layers" => Some("layers"),
        "Properties" => Some("properties"),
        "External References" => Some("externalRefs"),
        "Detection Review" => Some("detectionReview"),
        "Library" => Some("library"),
        "Blocks" => Some("blocks"),
        "3D View" => Some("view3d"),
        "Project Browser" => Some("project"),
        _ => None,
    }
}

/// The id-to-label reverse map, for reporting which panel a point is in.
pub fn panel_label_for_id(id: &str) -> &str {
    match id {
        "canvas" => "Drawing",
        "toolSets" => "Tool Sets",
        "quickcalc" => "QuickCalc",
        "layers" => "Layers",
        "properties" => "Properties",
        "externalRefs" => "External References",
        "detectionReview" => "Detection Review",
        "library" => "Library",
        "blocks" => "Blocks",
        "view3d" => "3D View",
        "project" => "Project Browser",
        other => other,
    }
}

/// `[x, y, w, h]` of finite numbers as a rect.
pub fn rect_of(v: &Value) -> Option<egui::Rect> {
    let a = v.as_array()?;
    let n = |i: usize| a.get(i).and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| x as f32);
    Some(egui::Rect::from_min_size(egui::pos2(n(0)?, n(1)?), egui::vec2(n(2)?, n(3)?)))
}

/// The regions of one frame.
#[derive(Clone, Debug, Default)]
pub struct Regions {
    /// Every open panel from `workspaceView.panels`: (id, label, rect, floating), rect `None`
    /// when it has none.
    panels: Vec<(String, String, Option<egui::Rect>, bool)>,
    plan_tabs: Option<egui::Rect>,
    menu_bar: Option<egui::Rect>,
    popup: Option<egui::Rect>,
    /// The open right-click menu, which may reach over the toolbars.
    context_menu: Option<egui::Rect>,
    command_line: Option<egui::Rect>,
    /// The edit toolbars that lie over the plan and the 3D view.
    edit_bars: Vec<egui::Rect>,
    size: [f32; 2],
}

impl Regions {
    /// From a `ui.inspect` reply, a `cmdline.state` reply and the window size in points.
    pub fn new(inspect: &Value, cmdline: &Value, size: [f32; 2]) -> Self {
        let panels = inspect["workspaceView"]["panels"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|p| p["open"] == true)
                    .map(|p| {
                        let id = p["id"].as_str().unwrap_or("?").to_owned();
                        let label = p["label"].as_str().map_or_else(|| panel_label_for_id(&id).to_owned(), str::to_owned);
                        (id, label, rect_of(&p["rect"]), p["floating"] == true)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            panels,
            plan_tabs: rect_of(&inspect["planTabsRect"]),
            menu_bar: rect_of(&inspect["menuBar"]),
            popup: rect_of(&inspect["popupRect"]),
            context_menu: rect_of(&inspect["contextMenuRect"]),
            command_line: rect_of(&cmdline["rect"]),
            edit_bars: inspect["editBar"].as_array().map(|bars| bars.iter().filter_map(|bar| rect_of(&bar["rect"])).collect()).unwrap_or_default(),
            size,
        }
    }

    /// Whether `at` is on an edit toolbar.
    pub fn on_edit_bar(&self, at: egui::Pos2) -> bool {
        self.edit_bars.iter().any(|bar| bar.contains(at))
    }

    /// The open dock panels with a drawn rect, by label.
    pub fn docks(&self) -> Vec<(String, egui::Rect)> {
        self.panels.iter().filter_map(|(_, label, rect, _)| Some((label.clone(), (*rect)?))).collect()
    }

    /// The strips drawn outside any panel body: the plan-view tab strip, and the 24-point tab row
    /// over each docked panel (named for the shown panel).
    pub fn tab_rows(&self) -> Vec<(String, egui::Rect)> {
        let mut out = Vec::new();
        if let Some(r) = self.plan_tabs {
            out.push(("plan tabs".to_owned(), r));
        }
        for (_, label, rect, floating) in &self.panels {
            if let (Some(r), false) = (rect, floating) {
                out.push((label.clone(), egui::Rect::from_min_max(egui::pos2(r.left(), r.top() - 24.0), egui::pos2(r.right(), r.top()))));
            }
        }
        out
    }

    /// The menu bar and the open popup together; the top 22 points when neither is known.
    pub fn menu(&self) -> egui::Rect {
        [self.menu_bar, self.popup]
            .into_iter()
            .flatten()
            .reduce(|a, b| a.union(b))
            .unwrap_or_else(|| egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(self.size[0], 22.0)))
    }

    pub fn status_bar(&self) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(0.0, self.size[1] - 22.0), egui::vec2(self.size[0], 22.0))
    }

    /// The visible rect of a named region: a dock panel by tab label or id, `menu`, `command line`
    /// or `status bar`.
    pub fn panel_rect(&self, panel: &str) -> Result<egui::Rect, String> {
        match panel {
            "menu" => Ok(self.menu()),
            "command line" => self.command_line.ok_or_else(|| "the command line is not shown".to_owned()),
            "status bar" => Ok(self.status_bar()),
            _ => self
                .panels
                .iter()
                .filter(|(id, label, _, _)| label == panel || id == panel || panel_id_for_label(panel) == Some(id.as_str()))
                .find_map(|(_, _, rect, _)| *rect)
                .ok_or_else(|| format!("no open panel is labelled {panel:?}")),
        }
    }

    /// The region that holds `point`, or `None` when no panel, tab row, menu, command line or
    /// status bar does.
    pub fn of(&self, point: egui::Pos2) -> Option<String> {
        if let Some((name, _)) = self.docks().into_iter().find(|(_, r)| r.contains(point)) {
            return Some(name);
        }
        if let Some(name) = self.tab_rows().into_iter().find_map(|(n, r)| r.contains(point).then_some(n)) {
            return Some(name);
        }
        if self.menu().contains(point) || self.context_menu.is_some_and(|r| r.contains(point)) {
            return Some("menu".to_owned());
        }
        if self.command_line.is_some_and(|r| r.contains(point)) {
            return Some("command line".to_owned());
        }
        self.status_bar().contains(point).then(|| "status bar".to_owned())
    }

    /// The window in points.
    pub fn window(&self) -> egui::Rect {
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(self.size[0], self.size[1]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn regions() -> Regions {
        let inspect = json!({
            "workspaceView": {"panels": [
                {"id": "toolSets", "open": true, "rect": [0, 60, 200, 700]},
                {"id": "library", "label": "Library", "open": true, "rect": [1400, 60, 200, 700]},
                {"id": "layers", "open": false, "rect": [1400, 60, 200, 700]},
            ]},
            "menuBar": [0, 0, 1600, 20],
        });
        Regions::new(&inspect, &json!({"rect": [200, 820, 1200, 50]}), [1600.0, 900.0])
    }

    #[test]
    fn a_point_is_named_by_the_panel_its_tab_row_the_menu_command_line_or_status_bar() {
        let r = regions();
        assert_eq!(r.of(egui::pos2(100.0, 300.0)).as_deref(), Some("Tool Sets"));
        assert_eq!(r.of(egui::pos2(1500.0, 50.0)).as_deref(), Some("Library"));
        assert_eq!(r.of(egui::pos2(800.0, 10.0)).as_deref(), Some("menu"));
        assert_eq!(r.of(egui::pos2(800.0, 840.0)).as_deref(), Some("command line"));
        assert_eq!(r.of(egui::pos2(800.0, 890.0)).as_deref(), Some("status bar"));
        assert_eq!(r.of(egui::pos2(800.0, 400.0)), None);
    }

    #[test]
    fn a_closed_panel_has_no_rect_and_is_never_a_region() {
        let r = regions();
        assert!(r.panel_rect("Layers").is_err());
        assert!(r.panel_rect("Library").is_ok_and(|p| p.contains(egui::pos2(1500.0, 300.0))));
    }
}
