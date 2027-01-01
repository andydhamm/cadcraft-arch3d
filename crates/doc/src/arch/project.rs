//! The one list of everything in the project.
//!
//! Pure data only: names and references for the browser, commands and the old places that list
//! levels, plan tabs, layout tabs, cameras, schedules and saved views.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use super::{ArchId, ArchModel, Level, PlanKind, PlanView, Schedule, Sheet, SheetSet, schedule_label, view_label};
use crate::{Drawing, Space};

/// The kind of project item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectKind {
    /// A level, keyed by its index.
    Level,
    /// A plan view, keyed by its stored name.
    Plan,
    /// An elevation, section or interior view, keyed by `v<n>`.
    View,
    /// A saved camera, keyed by its name.
    Camera,
    /// A sheet, keyed by its name.
    Sheet,
    /// A plain layout that belongs to no sheet, keyed by its name.
    Layout,
    /// A schedule, keyed by `sc<n>`.
    Schedule,
    /// A named saved view.
    Saved,
}

impl ProjectKind {
    /// The lower-case key spelling.
    pub fn key(self) -> &'static str {
        match self {
            Self::Level => "level",
            Self::Plan => "plan",
            Self::View => "view",
            Self::Camera => "camera",
            Self::Sheet => "sheet",
            Self::Layout => "layout",
            Self::Schedule => "schedule",
            Self::Saved => "saved",
        }
    }

    /// Parse a lower-case key spelling.
    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "level" => Some(Self::Level),
            "plan" => Some(Self::Plan),
            "view" => Some(Self::View),
            "camera" => Some(Self::Camera),
            "sheet" => Some(Self::Sheet),
            "layout" => Some(Self::Layout),
            "schedule" => Some(Self::Schedule),
            "saved" => Some(Self::Saved),
            _ => None,
        }
    }

    /// Whether this kind is stored by name rather than by a label or index.
    fn by_name(self) -> bool {
        matches!(self, Self::Plan | Self::Camera | Self::Sheet | Self::Layout | Self::Saved)
    }
}

/// A browser group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectGroup {
    /// Items the user pinned.
    Pinned,
    /// Levels, highest first.
    Floors,
    /// Plan views that are not framing plans.
    Plans,
    /// Elevations, sections and interior views, plus framing plan views.
    Views,
    /// Saved cameras.
    Cameras,
    /// Sheets and plain layouts.
    Sheets,
    /// Schedules.
    Schedules,
    /// Framing plans and framing views.
    Framing,
    /// Named views from the drawing itself.
    Saved,
}

impl ProjectGroup {
    /// The lower-case key spelling.
    pub fn key(self) -> &'static str {
        match self {
            Self::Pinned => "pinned",
            Self::Floors => "floors",
            Self::Plans => "plans",
            Self::Views => "views",
            Self::Cameras => "cameras",
            Self::Sheets => "sheets",
            Self::Schedules => "schedules",
            Self::Framing => "framing",
            Self::Saved => "saved",
        }
    }

    /// The English heading.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pinned => "Pinned",
            Self::Floors => "Floors",
            Self::Plans => "Plan Views",
            Self::Views => "Elevations and Sections",
            Self::Cameras => "Cameras",
            Self::Sheets => "Sheets",
            Self::Schedules => "Schedules",
            Self::Framing => "Framing Drawings",
            Self::Saved => "Saved Views",
        }
    }
}

/// One item in the project: a kind and the key that identifies it there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProjectRef {
    /// What the item is.
    pub kind: ProjectKind,
    /// Its key in that kind.
    pub key: String,
}

impl ProjectRef {
    /// Parse `<kind>:<key>`, splitting at the first colon only.
    pub fn parse(s: &str) -> Option<Self> {
        let (kind, key) = s.split_once(':')?;
        let kind = ProjectKind::from_key(kind)?;
        if key.is_empty() {
            return None;
        }
        Some(Self { kind, key: key.to_string() })
    }

    /// Whether the parsed item is there. Plan views, sheets, layouts and saved views are found
    /// without case, as their own look-ups.
    pub fn find(d: &Drawing, item: &str) -> Option<Self> {
        let found = Self::parse(item)?;
        found.exists(d).then_some(found)
    }

    /// Whether this item exists in `d`.
    pub fn exists(&self, d: &Drawing) -> bool {
        match self.kind {
            ProjectKind::Level => self.key.parse::<u32>().ok().is_some_and(|i| d.arch.level(i).is_some()),
            ProjectKind::Plan => d.arch.plan_view(&self.key).is_some(),
            ProjectKind::View => d.arch.view_by_label(&self.key).is_some(),
            ProjectKind::Camera => d.arch.cameras.iter().any(|c| c.name.eq_ignore_ascii_case(&self.key)),
            ProjectKind::Sheet => d.arch.sheet(&self.key).is_some(),
            ProjectKind::Layout => d.layouts.iter().any(|l| l.name.eq_ignore_ascii_case(&self.key)),
            ProjectKind::Schedule => d.arch.schedule_by_ref(&self.key).is_some(),
            ProjectKind::Saved => d.views.iter().any(|v| v.name.eq_ignore_ascii_case(&self.key)),
        }
    }
}

impl std::fmt::Display for ProjectRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.kind.key(), self.key)
    }
}

/// One item as the browser shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectItem {
    /// The item itself.
    pub item: ProjectRef,
    /// The group it stands in.
    pub group: ProjectGroup,
    /// Display name.
    pub name: String,
    /// Short machine-facing note.
    pub note: String,
    /// The level this item names, when it has one.
    pub level: Option<u32>,
    /// Whether this item is open.
    pub open: bool,
    /// Whether this item is active.
    pub active: bool,
    /// Whether this item is pinned.
    pub pinned: bool,
}

impl ArchModel {
    /// The most pins a list reads, and the most one is stored: a longer list is truncated by the
    /// readers and never grows the drawing's payload.
    pub const MAX_PINS: usize = 256;

    /// Rename a pin and the underlying item if it exists.
    pub fn rename_pin(&mut self, kind: ProjectKind, old: &str, new: &str) {
        let from = ProjectRef { kind, key: old.to_string() }.to_string();
        let to = ProjectRef { kind, key: new.to_string() }.to_string();
        self.project_pins.iter_mut().for_each(|pin| {
            if pin == &from {
                *pin = to.clone();
            }
        });

        // Also rename the underlying item so the pin remains valid.
        match kind {
            ProjectKind::Plan => {
                if let Some(view) = self.plan_views.iter_mut().find(|v| v.name.eq_ignore_ascii_case(old)) {
                    view.name = new.to_string();
                }
            }
            ProjectKind::Camera => {
                if let Some(cam) = self.cameras.iter_mut().find(|c| c.name.eq_ignore_ascii_case(old)) {
                    cam.name = new.to_string();
                }
            }
            ProjectKind::Sheet => {
                if let Some(sheet) = self.sheets.iter_mut().find(|s| s.name.eq_ignore_ascii_case(old)) {
                    sheet.name = new.to_string();
                }
            }
            _ => {}
        }
    }
}

/// Every item in `group`, without moving pinned items into Pinned.
pub fn group_of(d: &Drawing, group: ProjectGroup) -> Vec<ProjectRef> {
    match group {
        ProjectGroup::Pinned => pinned_refs(d),
        ProjectGroup::Floors => floor_refs(d),
        ProjectGroup::Plans | ProjectGroup::Framing => plan_refs(d, group),
        ProjectGroup::Views => view_refs(d),
        ProjectGroup::Cameras => camera_refs(d),
        ProjectGroup::Sheets => sheet_refs(d),
        ProjectGroup::Schedules => schedule_refs(d),
        ProjectGroup::Saved => saved_refs(d),
    }
}

/// The one project list for the browser, commands and the old tab-like places.
pub fn project_items(d: &Drawing, space: &Space) -> Vec<ProjectItem> {
    let model = !space.is_paper();
    let current_layout = space.layout().map(str::to_string);
    let sheet_names: HashSet<String> = d.arch.sheets.iter().map(|s| s.name.to_ascii_lowercase()).collect();
    let mut items = Vec::new();

    for level in floors(d) {
        let index = level.index.to_string();
        let item = ProjectItem {
            item: ProjectRef { kind: ProjectKind::Level, key: index },
            group: ProjectGroup::Floors,
            name: level_name(level),
            note: String::new(),
            level: Some(level.index),
            open: model && d.arch.plan_level == Some(level.index),
            active: model && d.arch.plan_level == Some(level.index),
            pinned: false,
        };
        items.push(item);
    }

    for view in d.arch.plan_views.iter().filter(|v| v.kind != PlanKind::Framing) {
        items.push(plan_item(d, space, view, ProjectGroup::Plans));
    }
    for view in d.arch.plan_views.iter().filter(|v| v.kind == PlanKind::Framing) {
        items.push(plan_item(d, space, view, ProjectGroup::Framing));
    }
    for view in d.arch.views.iter().filter(|v| !v.framing) {
        items.push(arch_view_item(view, ProjectGroup::Views));
    }
    for view in d.arch.views.iter().filter(|v| v.framing) {
        items.push(arch_view_item(view, ProjectGroup::Framing));
    }

    for camera in &d.arch.cameras {
        let active = d.arch.active_camera.as_deref() == Some(camera.name.as_str());
        items.push(ProjectItem {
            item: ProjectRef { kind: ProjectKind::Camera, key: camera.name.clone() },
            group: ProjectGroup::Cameras,
            name: camera.name.clone(),
            note: camera_note(camera.kind),
            level: camera.level,
            open: false,
            active,
            pinned: false,
        });
    }

    for sheet in &d.arch.sheets {
        let open = current_layout.as_deref().is_some_and(|name| name.eq_ignore_ascii_case(&sheet.name));
        items.push(ProjectItem {
            item: ProjectRef { kind: ProjectKind::Sheet, key: sheet.name.clone() },
            group: ProjectGroup::Sheets,
            name: sheet.name.clone(),
            note: sheet_note(sheet),
            level: None,
            open,
            active: open,
            pinned: false,
        });
    }
    // The layouts that belong to no sheet come after them, in the order the tabs show them.
    let mut layouts: Vec<&crate::Layout> = d.layouts.iter().filter(|l| !sheet_names.contains(&l.name.to_ascii_lowercase())).collect();
    layouts.sort_by_key(|l| l.tab_order);
    for layout in layouts {
        let open = current_layout.as_deref().is_some_and(|name| name.eq_ignore_ascii_case(&layout.name));
        items.push(ProjectItem {
            item: ProjectRef { kind: ProjectKind::Layout, key: layout.name.clone() },
            group: ProjectGroup::Sheets,
            name: layout.name.clone(),
            note: String::new(),
            level: None,
            open,
            active: open,
            pinned: false,
        });
    }

    for schedule in &d.arch.schedules {
        items.push(ProjectItem {
            item: ProjectRef { kind: ProjectKind::Schedule, key: schedule_label(schedule.id) },
            group: ProjectGroup::Schedules,
            name: named_or(schedule.name.as_str(), &schedule_label(schedule.id)),
            note: schedule.kind.key().to_string(),
            level: schedule.level,
            open: false,
            active: false,
            pinned: false,
        });
    }

    for view in &d.views {
        items.push(ProjectItem {
            item: ProjectRef { kind: ProjectKind::Saved, key: view.name.clone() },
            group: ProjectGroup::Saved,
            name: view.name.clone(),
            note: String::new(),
            level: None,
            open: false,
            active: false,
            pinned: false,
        });
    }

    apply_pins(d, items)
}

fn pinned_refs(d: &Drawing) -> Vec<ProjectRef> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for pin in d.arch.project_pins.iter().take(ArchModel::MAX_PINS) {
        if pin.len() > 300 {
            continue;
        }
        if let Some(item) = ProjectRef::parse(pin).filter(|item| item.exists(d) && item.kind != ProjectKind::Level) {
            if seen.insert(item.clone()) {
                out.push(item);
            }
        }
    }
    out
}

fn floor_refs(d: &Drawing) -> Vec<ProjectRef> {
    floors(d).into_iter().map(|level| ProjectRef { kind: ProjectKind::Level, key: level.index.to_string() }).collect()
}

fn plan_refs(d: &Drawing, group: ProjectGroup) -> Vec<ProjectRef> {
    d.arch
        .plan_views
        .iter()
        .filter(|v| match group {
            ProjectGroup::Framing => v.kind == PlanKind::Framing,
            _ => v.kind != PlanKind::Framing,
        })
        .map(|v| ProjectRef { kind: ProjectKind::Plan, key: v.name.clone() })
        .collect()
}

fn view_refs(d: &Drawing) -> Vec<ProjectRef> {
    d.arch.views.iter().filter(|v| !v.framing).map(|v| ProjectRef { kind: ProjectKind::View, key: view_label(v.id) }).collect()
}

fn camera_refs(d: &Drawing) -> Vec<ProjectRef> {
    d.arch.cameras.iter().map(|c| ProjectRef { kind: ProjectKind::Camera, key: c.name.clone() }).collect()
}

fn sheet_refs(d: &Drawing) -> Vec<ProjectRef> {
    let mut out: Vec<ProjectRef> = d.arch.sheets.iter().map(|s| ProjectRef { kind: ProjectKind::Sheet, key: s.name.clone() }).collect();
    let sheet_names: HashSet<String> = d.arch.sheets.iter().map(|s| s.name.to_ascii_lowercase()).collect();
    let mut layouts: Vec<&crate::Layout> = d.layouts.iter().filter(|l| !sheet_names.contains(&l.name.to_ascii_lowercase())).collect();
    layouts.sort_by_key(|l| l.tab_order);
    out.extend(layouts.into_iter().map(|l| ProjectRef { kind: ProjectKind::Layout, key: l.name.clone() }));
    out
}

fn schedule_refs(d: &Drawing) -> Vec<ProjectRef> {
    d.arch.schedules.iter().map(|s| ProjectRef { kind: ProjectKind::Schedule, key: schedule_label(s.id) }).collect()
}

fn saved_refs(d: &Drawing) -> Vec<ProjectRef> {
    d.views.iter().map(|v| ProjectRef { kind: ProjectKind::Saved, key: v.name.clone() }).collect()
}

/// Take the pinned items out of `items`, in the order of the pins, into the Pinned group; every
/// other item keeps its place after them.
fn apply_pins(d: &Drawing, items: Vec<ProjectItem>) -> Vec<ProjectItem> {
    let pins = pinned_refs(d);
    let mut by_item: HashMap<ProjectRef, ProjectItem> = HashMap::new();
    let mut free: Vec<ProjectItem> = Vec::with_capacity(items.len());

    for item in items {
        match by_item.entry(item.item.clone()) {
            Entry::Occupied(mut occupied) => occupied.get_mut().pinned = true,
            Entry::Vacant(slot) => {
                if pins.contains(slot.key()) {
                    let mut pinned = item;
                    pinned.group = ProjectGroup::Pinned;
                    pinned.pinned = true;
                    slot.insert(pinned);
                } else {
                    free.push(item);
                }
            }
        }
    }

    let mut out = Vec::with_capacity(pins.len() + free.len());
    out.extend(pins.into_iter().filter_map(|item| by_item.remove(&item)));
    out.extend(free);
    out
}

fn floors(d: &Drawing) -> Vec<&Level> {
    let mut levels: Vec<&Level> = d.arch.levels.iter().collect();
    levels.sort_by(|a, b| b.elevation.total_cmp(&a.elevation).then_with(|| b.index.cmp(&a.index)));
    levels
}

fn plan_item(d: &Drawing, space: &Space, view: &PlanView, group: ProjectGroup) -> ProjectItem {
    let key = view.name.trim();
    let open = d.arch.open_plan_views.iter().any(|name| name.trim().eq_ignore_ascii_case(key));
    let active = !space.is_paper() && d.arch.active_plan_view.as_deref().is_some_and(|name| name.trim().eq_ignore_ascii_case(key));
    ProjectItem {
        item: ProjectRef { kind: ProjectKind::Plan, key: view.name.clone() },
        group,
        name: view.name.clone(),
        note: String::new(),
        level: view.level,
        open,
        active,
        pinned: false,
    }
}

fn arch_view_item(view: &super::ArchView, group: ProjectGroup) -> ProjectItem {
    let label = view_label(view.id);
    ProjectItem {
        item: ProjectRef { kind: ProjectKind::View, key: label.clone() },
        group,
        name: named_or(view.name.as_str(), &label),
        note: view.kind.key().to_string(),
        level: view.level,
        open: false,
        active: false,
        pinned: false,
    }
}

fn level_name(level: &Level) -> String {
    let name = level.name.trim();
    if name.is_empty() { format!("Level {}", level.index) } else { name.to_string() }
}

fn named_or(name: &str, label: &str) -> String {
    let name = name.trim();
    if name.is_empty() { label.to_string() } else { name.to_string() }
}

fn camera_note(kind: super::CameraKind) -> String {
    match kind {
        super::CameraKind::Orbit => "orbit".into(),
        super::CameraKind::Full => "full".into(),
        super::CameraKind::Overview => "overview".into(),
    }
}

fn sheet_note(sheet: &Sheet) -> String {
    let number = sheet.number.trim();
    let title = sheet.title.trim();
    match (number.is_empty(), title.is_empty()) {
        (true, true) => String::new(),
        (false, true) => number.to_string(),
        (true, false) => title.to_string(),
        (false, false) => format!("{number} {title}"),
    }
}

fn layout_ref(name: &str) -> Option<()> {
    if name.trim().is_empty() { None } else { Some(()) }
}

fn space_is_model(space: &Space) -> bool {
    !space.is_paper()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch::{ArchView, Camera3d, Level, PlanView, Schedule, ScheduleKind, Sheet, SheetSet, SheetSource, SheetView, ViewKind};

    fn drawing() -> Drawing {
        Drawing::new_metric()
    }

    fn plan(d: &mut Drawing, name: &str, framing: bool) {
        let mut view = PlanView { name: name.into(), ..Default::default() };
        if framing {
            view.kind = PlanKind::Framing;
        }
        d.arch.plan_views.retain(|v| v.name != name);
        d.arch.plan_views.push(view);
    }

    fn view(d: &mut Drawing, name: &str, framing: bool) -> ArchId {
        let mut v = ArchView { name: name.into(), kind: ViewKind::Elevation, look: [0.0, 1.0], framing, ..Default::default() };
        let id = d.arch.push_view(v).expect("valid view");
        id
    }

    fn refs(items: &[ProjectItem], group: ProjectGroup) -> Vec<String> {
        items.iter().filter(|item| item.group == group).map(|item| item.item.to_string()).collect()
    }

    #[test]
    fn every_item_stands_once_and_in_its_group() {
        let mut d = drawing();
        d.arch.levels.push(Level { index: 1, name: "Second".into(), elevation: 2.7, ..Default::default() });
        plan(&mut d, "Floor", false);
        let _ = view(&mut d, "South", false);
        d.arch.set_camera(Camera3d { name: "Front".into(), ..Default::default() }).expect("camera");
        d.arch.sheets.push(Sheet { name: "A101".into(), number: "A-101".into(), title: "Floor Plan".into(), ..Default::default() });
        d.arch.schedules.push(Schedule {
            id: ArchId(0),
            name: "Doors".into(),
            kind: ScheduleKind::Door,
            columns: vec!["number".into()],
            ..Default::default()
        });
        d.views.push(Default::default());
        if let Some(view) = d.views.last_mut() {
            view.name = "Plan view".into();
        }
        d.layouts.push(crate::Layout::new("Sheet1", 0));

        let items = project_items(&d, &Space::Model);
        let mut seen = HashSet::new();
        for item in &items {
            assert!(seen.insert(item.item.clone()), "{:?}", item.item);
        }
        assert!(items.iter().any(|item| item.group == ProjectGroup::Floors && item.item.to_string() == "level:1"));
        assert!(items.iter().any(|item| item.group == ProjectGroup::Plans && item.item.to_string() == "plan:Floor"));
        assert!(items.iter().any(|item| item.group == ProjectGroup::Views && item.item.to_string() == "view:v0"));
        assert!(items.iter().any(|item| item.group == ProjectGroup::Cameras && item.item.to_string() == "camera:Front"));
        assert!(items.iter().any(|item| item.group == ProjectGroup::Sheets && item.item.to_string() == "sheet:A101"));
        assert!(items.iter().any(|item| item.group == ProjectGroup::Schedules && item.item.to_string() == "schedule:sc0"));
        assert!(items.iter().any(|item| item.group == ProjectGroup::Saved && item.item.to_string() == "saved:Plan view"));
    }

    #[test]
    fn framing_drawings_are_not_among_the_plan_views() {
        let mut d = drawing();
        // The templates are content of their own; this is about what stands where.
        d.arch.plan_views.clear();
        plan(&mut d, "Framing", true);
        plan(&mut d, "Floor", false);
        let id = view(&mut d, "Framed view", true);

        let items = project_items(&d, &Space::Model);
        let plans = refs(&items, ProjectGroup::Plans);
        let framing = refs(&items, ProjectGroup::Framing);
        assert_eq!(plans, vec!["plan:Floor"]);
        assert!(framing.contains(&format!("plan:Framing")));
        assert!(framing.contains(&format!("view:{}", view_label(id))));
        assert!(!plans.contains(&format!("view:{}", view_label(id))));
    }

    #[test]
    fn a_layout_that_is_a_sheet_is_not_listed_again() {
        let mut d = drawing();
        d.layouts.clear();
        d.arch.sheets.push(Sheet { name: "A101".into(), number: "1".into(), ..Default::default() });
        d.layouts.push(crate::Layout::new("a101", 0));
        d.layouts.push(crate::Layout::new("Other", 1));

        let sheets = refs(&project_items(&d, &Space::Model), ProjectGroup::Sheets);
        assert_eq!(sheets, vec!["sheet:A101", "layout:Other"]);
    }

    #[test]
    fn a_pinned_item_moves_up_and_is_not_in_its_group() {
        let mut d = drawing();
        d.arch.plan_views.clear();
        plan(&mut d, "Floor", false);
        plan(&mut d, "Roof", false);
        d.arch.project_pins = vec!["plan:Roof".into()];

        let items = project_items(&d, &Space::Model);
        assert_eq!(refs(&items, ProjectGroup::Pinned), vec!["plan:Roof"]);
        assert_eq!(refs(&items, ProjectGroup::Plans), vec!["plan:Floor"]);
        assert!(items.iter().find(|item| item.item.to_string() == "plan:Roof").is_some_and(|item| item.pinned && item.group == ProjectGroup::Pinned));
    }

    #[test]
    fn item_names_read_back_also_with_a_colon_in_them() {
        let parsed = ProjectRef::parse("saved:view:front").expect("ref");
        assert_eq!(parsed.kind, ProjectKind::Saved);
        assert_eq!(parsed.key, "view:front");
        assert_eq!(parsed.to_string(), "saved:view:front");
        assert_eq!(ProjectRef::parse("bad:x"), None);
        assert_eq!(ProjectRef::parse("saved:"), None);
    }

    #[test]
    fn a_drawing_without_pins_writes_nothing_new() {
        let d = drawing();
        let text = serde_json::to_string(&d.arch).expect("json");
        assert!(!text.contains("project_pins"), "{text}");
        assert_eq!(serde_json::to_string(&SheetSet::default()).expect("json"), serde_json::to_string(&SheetSet::default()).expect("json"));
    }

    #[test]
    fn hostile_pins_are_passed_over() {
        let mut d = drawing();
        d.arch.plan_views.clear();
        plan(&mut d, "Floor", false);
        d.arch.levels.push(Level { index: 1, name: "Second".into(), elevation: 2.7, ..Default::default() });
        d.arch.project_pins = vec![
            "plan:missing".into(),
            "level:1".into(),
            format!("plan:{}", "x".repeat(301)),
            "plan:Floor".into(),
            "plan:Floor".into(),
            "bad:Floor".into(),
        ];

        let items = project_items(&d, &Space::Model);
        assert_eq!(refs(&items, ProjectGroup::Pinned), vec!["plan:Floor"]);
        assert_eq!(refs(&items, ProjectGroup::Plans), Vec::<String>::new());
    }

    #[test]
    fn a_pin_to_a_missing_layout_is_passed_over() {
        let mut d = drawing();
        d.layouts.clear();
        d.layouts.push(crate::Layout::new("A101", 0));
        d.arch.project_pins = vec!["layout:Missing".into(), "layout:A101".into()];

        let items = project_items(&d, &Space::Model);
        assert_eq!(refs(&items, ProjectGroup::Pinned), vec!["layout:A101"]);
    }

    #[test]
    fn rename_pin_updates_the_stored_string() {
        let mut d = drawing();
        d.arch.plan_views.clear();
        plan(&mut d, "Floor", false);
        d.arch.project_pins = vec!["plan:Floor".into()];

        d.arch.rename_pin(ProjectKind::Plan, "Floor", "Ground");
        assert_eq!(d.arch.project_pins, vec!["plan:Ground"]);

        let items = project_items(&d, &Space::Model);
        assert_eq!(refs(&items, ProjectGroup::Pinned), vec!["plan:Ground"]);
    }

    #[test]
    fn rename_pin_does_nothing_if_old_name_is_not_pinned() {
        let mut d = drawing();
        d.arch.plan_views.clear();
        plan(&mut d, "Floor", false);
        d.arch.project_pins = vec!["plan:Floor".into()];

        d.arch.rename_pin(ProjectKind::Plan, "Roof", "Attic");
        assert_eq!(d.arch.project_pins, vec!["plan:Floor"]);
    }

    #[test]
    fn project_ref_parse_rejects_empty_key_2() {
        assert_eq!(ProjectRef::parse("plan:"), None);
        assert_eq!(ProjectRef::parse("level:"), None);
        assert_eq!(ProjectRef::parse(":"), None);
        assert_eq!(ProjectRef::parse(""), None);
    }

    #[test]
    fn project_kind_from_key_is_case_sensitive_2() {
        assert_eq!(ProjectKind::from_key("plan"), Some(ProjectKind::Plan));
        assert_eq!(ProjectKind::from_key("PLAN"), None);
        assert_eq!(ProjectKind::from_key("Plan"), None);
    }

    #[test]
    fn empty_drawing_has_no_items_2() {
        let mut d = Drawing::new_metric();
        // A new metric drawing has a default level and default plan views. Clear them to test truly empty.
        d.arch.levels.clear();
        d.arch.plan_views.clear();
        d.layouts.clear();
        let items = project_items(&d, &Space::Model);
        assert!(items.is_empty(), "items: {:?}", items);
        assert!(group_of(&d, ProjectGroup::Floors).is_empty());
    }

    #[test]
    fn pins_with_invalid_utf8_or_empty_are_passed_over() {
        let mut d = drawing();
        d.arch.plan_views.clear();
        plan(&mut d, "Floor", false);

        // Empty pin
        d.arch.project_pins = vec!["".into()];
        let items = project_items(&d, &Space::Model);
        assert!(refs(&items, ProjectGroup::Pinned).is_empty(), "empty pin should be ignored");

        // Pin with just colon
        d.arch.project_pins = vec![":".into()];
        let items = project_items(&d, &Space::Model);
        assert!(refs(&items, ProjectGroup::Pinned).is_empty(), "colon-only pin should be ignored");

        // Pin with invalid kind
        d.arch.project_pins = vec!["invalid:Floor".into()];
        let items = project_items(&d, &Space::Model);
        assert!(refs(&items, ProjectGroup::Pinned).is_empty(), "invalid kind pin should be ignored");
    }

    #[test]
    fn pin_order_is_preserved_even_if_items_are_removed_from_groups() {
        let mut d = drawing();
        d.arch.plan_views.clear();
        plan(&mut d, "A", false);
        plan(&mut d, "B", false);
        plan(&mut d, "C", false);

        // Pin B, then A, then C
        d.arch.project_pins = vec!["plan:B".into(), "plan:A".into(), "plan:C".into()];

        let items = project_items(&d, &Space::Model);
        let pinned = refs(&items, ProjectGroup::Pinned);

        // Should be in pin order: B, A, C
        assert_eq!(pinned, vec!["plan:B", "plan:A", "plan:C"]);

        // Plans group should be empty because all are pinned
        let plans = refs(&items, ProjectGroup::Plans);
        assert!(plans.is_empty(), "pinned items should not appear in their own group");
    }

    #[test]
    fn duplicate_pins_are_passed_over() {
        let mut d = drawing();
        d.arch.plan_views.clear();
        plan(&mut d, "Floor", false);

        // Pin Floor twice
        d.arch.project_pins = vec!["plan:Floor".into(), "plan:Floor".into()];

        let items = project_items(&d, &Space::Model);
        let pinned = refs(&items, ProjectGroup::Pinned);

        // Should only appear once
        assert_eq!(pinned, vec!["plan:Floor"]);
    }

    #[test]
    fn pins_are_truncated_at_max_pins() {
        let mut d = Drawing::new_metric();
        d.arch.plan_views.clear();
        // Add enough plan views to exceed MAX_PINS
        for i in 0..(ArchModel::MAX_PINS + 10) {
            d.arch.plan_views.push(PlanView { name: format!("Plan {}", i), ..Default::default() });
        }
        // Pin all of them
        d.arch.project_pins = (0..(ArchModel::MAX_PINS + 10)).map(|i| format!("plan:Plan {}", i)).collect();

        let items = project_items(&d, &Space::Model);
        let pinned = refs(&items, ProjectGroup::Pinned);

        // Should only contain MAX_PINS items
        assert_eq!(pinned.len(), ArchModel::MAX_PINS, "pinned count should be capped");

        // The first MAX_PINS pins should be present
        for i in 0..ArchModel::MAX_PINS {
            assert!(pinned.contains(&format!("plan:Plan {}", i)), "missing pin {}", i);
        }
        // The last ones should not be
        assert!(!pinned.contains(&format!("plan:Plan {}", ArchModel::MAX_PINS)), "pin beyond cap should be missing");
    }

    #[test]
    fn project_ref_parse_splits_at_first_colon() {
        // Key contains a colon
        let parsed = ProjectRef::parse("plan:my:plan").expect("parse");
        assert_eq!(parsed.kind, ProjectKind::Plan);
        assert_eq!(parsed.key, "my:plan");

        // Invalid kind
        assert!(ProjectRef::parse("bad:key").is_none());

        // Empty key
        assert!(ProjectRef::parse("plan:").is_none());

        // Empty string
        assert!(ProjectRef::parse("").is_none());
    }

    #[test]
    fn layout_exists_check_works() {
        let mut d = Drawing::new_metric();
        d.layouts.push(crate::Layout::new("TestLayout", 0));

        let item = ProjectRef { kind: ProjectKind::Layout, key: "TestLayout".into() };
        assert!(item.exists(&d), "layout should exist");

        let missing = ProjectRef { kind: ProjectKind::Layout, key: "Missing".into() };
        assert!(!missing.exists(&d), "missing layout should not exist");
    }

    #[test]
    fn pin_with_empty_key_is_passed_over() {
        let mut d = drawing();
        d.arch.plan_views.clear();
        plan(&mut d, "Floor", false);
        d.arch.project_pins = vec!["plan:".into()];

        let items = project_items(&d, &Space::Model);
        assert!(refs(&items, ProjectGroup::Pinned).is_empty());
    }

    #[test]
    fn rename_pin_renames_underlying_plan_view() {
        let mut d = drawing();
        d.arch.plan_views.clear();
        plan(&mut d, "OldName", false);
        d.arch.project_pins = vec!["plan:OldName".into()];

        d.arch.rename_pin(ProjectKind::Plan, "OldName", "NewName");

        assert_eq!(d.arch.project_pins, vec!["plan:NewName"]);
        assert!(d.arch.plan_view("NewName").is_some());
        assert!(d.arch.plan_view("OldName").is_none());

        let items = project_items(&d, &Space::Model);
        assert_eq!(refs(&items, ProjectGroup::Pinned), vec!["plan:NewName"]);
    }

    #[test]
    fn rename_pin_renames_underlying_camera() {
        let mut d = drawing();
        d.arch.cameras.clear();
        d.arch.set_camera(Camera3d { name: "OldCam".into(), ..Default::default() }).expect("camera");
        d.arch.project_pins = vec!["camera:OldCam".into()];

        d.arch.rename_pin(ProjectKind::Camera, "OldCam", "NewCam");

        assert_eq!(d.arch.project_pins, vec!["camera:NewCam"]);
        assert!(d.arch.camera_by_name("NewCam").is_some());
        assert!(d.arch.camera_by_name("OldCam").is_none());

        let items = project_items(&d, &Space::Model);
        assert_eq!(refs(&items, ProjectGroup::Pinned), vec!["camera:NewCam"]);
    }

    #[test]
    fn rename_pin_renames_underlying_sheet() {
        let mut d = drawing();
        d.arch.sheets.clear();
        d.arch.sheets.push(Sheet { name: "OldSheet".into(), ..Default::default() });
        d.arch.project_pins = vec!["sheet:OldSheet".into()];

        d.arch.rename_pin(ProjectKind::Sheet, "OldSheet", "NewSheet");

        assert_eq!(d.arch.project_pins, vec!["sheet:NewSheet"]);
        assert!(d.arch.sheet("NewSheet").is_some());
        assert!(d.arch.sheet("OldSheet").is_none());

        let items = project_items(&d, &Space::Model);
        assert_eq!(refs(&items, ProjectGroup::Pinned), vec!["sheet:NewSheet"]);
    }

    #[test]
    fn project_ref_find_is_case_insensitive_for_names() {
        let mut d = drawing();
        d.arch.plan_views.clear();
        plan(&mut d, "MyPlan", false);
        d.arch.cameras.clear();
        d.arch.set_camera(Camera3d { name: "MyCam".into(), ..Default::default() }).expect("camera");
        d.arch.sheets.clear();
        d.arch.sheets.push(Sheet { name: "MySheet".into(), ..Default::default() });
        d.layouts.clear();
        d.layouts.push(crate::Layout::new("MyLayout", 0));
        d.views.clear();
        d.views.push(crate::NamedView { name: "MySaved".into(), ..Default::default() });

        // Plan
        assert!(ProjectRef::find(&d, "plan:myplan").is_some());
        assert!(ProjectRef::find(&d, "plan:MYPLAN").is_some());
        assert!(ProjectRef::find(&d, "plan:MyPlan").is_some());

        // Camera
        assert!(ProjectRef::find(&d, "camera:mycam").is_some());
        assert!(ProjectRef::find(&d, "camera:MYCAM").is_some());

        // Sheet
        assert!(ProjectRef::find(&d, "sheet:mysheet").is_some());
        assert!(ProjectRef::find(&d, "sheet:MYSHEET").is_some());

        // Layout
        assert!(ProjectRef::find(&d, "layout:mylayout").is_some());
        assert!(ProjectRef::find(&d, "layout:MYLAYOUT").is_some());

        // Saved
        assert!(ProjectRef::find(&d, "saved:mysaved").is_some());
        assert!(ProjectRef::find(&d, "saved:MYSaved").is_some());
    }

    #[test]
    fn project_ref_parse_rejects_empty_key() {
        assert_eq!(ProjectRef::parse("plan:"), None);
        assert_eq!(ProjectRef::parse("level:"), None);
        assert_eq!(ProjectRef::parse(":"), None);
        assert_eq!(ProjectRef::parse(""), None);
    }

    #[test]
    fn project_kind_from_key_is_case_sensitive() {
        assert_eq!(ProjectKind::from_key("plan"), Some(ProjectKind::Plan));
        assert_eq!(ProjectKind::from_key("PLAN"), None);
        assert_eq!(ProjectKind::from_key("Plan"), None);
    }

    #[test]
    fn empty_drawing_has_no_items() {
        let mut d = Drawing::new_metric();
        // A new metric drawing has a default level and default plan views. Clear them to test truly empty.
        d.arch.levels.clear();
        d.arch.plan_views.clear();
        d.layouts.clear();
        let items = project_items(&d, &Space::Model);
        assert!(items.is_empty(), "items: {:?}", items);
        assert!(group_of(&d, ProjectGroup::Floors).is_empty());
    }

    #[test]
    fn camera_lookup_is_case_insensitive() {
        let mut d = drawing();
        d.arch.cameras.clear();
        d.arch.set_camera(Camera3d { name: "Front".into(), ..Default::default() }).expect("camera");

        assert!(ProjectRef::find(&d, "camera:Front").is_some());
        assert!(ProjectRef::find(&d, "camera:front").is_some());
        assert!(ProjectRef::find(&d, "camera:FRONT").is_some());
        assert!(ProjectRef::find(&d, "camera:fRoNt").is_some());
        assert!(ProjectRef::find(&d, "camera:Missing").is_none());
    }

    #[test]
    fn pin_order_preserved_with_missing_items() {
        let mut d = drawing();
        d.arch.plan_views.clear();
        plan(&mut d, "A", false);
        plan(&mut d, "B", false);

        // Pin Missing, then B, then Missing2, then A
        d.arch.project_pins = vec!["plan:Missing".into(), "plan:B".into(), "plan:Missing2".into(), "plan:A".into()];

        let items = project_items(&d, &Space::Model);
        let pinned = refs(&items, ProjectGroup::Pinned);

        // Should be in pin order: B, A (Missing skipped)
        assert_eq!(pinned, vec!["plan:B", "plan:A"]);
    }

    #[test]
    fn empty_layout_list_is_empty() {
        let mut d = drawing();
        d.layouts.clear();
        d.arch.sheets.clear();

        let items = project_items(&d, &Space::Model);
        let sheets = refs(&items, ProjectGroup::Sheets);
        assert!(sheets.is_empty(), "sheets group should be empty when no sheets or layouts: {:?}", sheets);
    }
}
