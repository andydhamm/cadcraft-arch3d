//! The legend: each electrical and plan symbol a plan view really shows, once, with its name (phase 45).
//!
//! A legend is a schedule of the kind [`ScheduleKind::Legend`]. Its rows come from the objects the view draws, on the
//! layers the view shows. Each row carries the lines the plan's own symbol maker gives for the first such object, laid
//! the same way for every legend: a device on a wall below it, an opening in a wall from left to right.

use std::collections::BTreeMap;

use cadcraft_doc::arch::opening_type::{DoorOperation, OpeningType, Projection, WindowOperation};
use cadcraft_doc::arch::{
    ArchId, ArchModel, ElectricalDevice, ElectricalKind, FixtureShape, LightFixture, Opening, OpeningKind, PlanLayer, PlanView, PlateStyle, Schedule,
    ScheduleKind, Stair, Surface, Wall, WallSide,
};
use cadcraft_doc::{CellDrawing, Drawing, Layer};
use cadcraft_geom::Vec2;

use crate::schedule::{self, ScheduleRow};

/// The column that shows the drawn symbol. Its text is the symbol's code, for exports without pictures.
pub const SYMBOL_COLUMN: &str = "symbol";
/// The column that shows a material's picture. Its text is the material's key.
pub const SWATCH_COLUMN: &str = "swatch";
/// The layer lights and the lines from a switch to its lights are drawn on.
const LAYER_LIGHT: &str = "E-LITE";
/// Most points a symbol's drawing may have.
const MAX_POINTS: usize = 4096;

type Lines = Vec<Vec<Vec2>>;

/// One row of a schedule with what its picture cell shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LegendRow {
    /// The texts, as every schedule has them.
    pub row: ScheduleRow,
    /// The symbol's lines, in metres as in the plan.
    pub lines: Lines,
    /// A surface that shows the row's material.
    pub swatch: Option<Surface>,
    /// The ink of the sample's lines, when it is not the table's own: grey for what stays.
    /// What goes or is built keeps the object's own ink in the plan, so its sample takes
    /// the table's own ink (`None`), white on a dark background and black on paper.
    pub ink: Option<[u8; 3]>,
    /// The fill of the sample's closed shape, when it is filled: new work only.
    pub fill: Option<[u8; 3]>,
    /// The sample is filled in the table's own ink, as its lines are: new work only.
    pub fill_own: bool,
}

/// Which of `columns` shows symbols or swatches.
pub fn picture_column(columns: &[String]) -> Option<usize> {
    columns.iter().position(|c| c == SYMBOL_COLUMN || c == SWATCH_COLUMN)
}

/// What tells one symbol from another, in the order of the rows: electrical, lights, doors and windows, stairs.
type Key = (u8, usize, u8);

struct Entry {
    code: &'static str,
    name: String,
    lines: Lines,
    members: Vec<String>,
}

#[derive(Default)]
struct Legend(BTreeMap<Key, Entry>);

impl Legend {
    /// Count `member` under `key`; the first of its kind gives the row its name and its lines.
    fn add(&mut self, key: Key, code: &'static str, member: String, name: impl FnOnce() -> String, lines: impl FnOnce() -> Lines) {
        self.0.entry(key).or_insert_with(|| Entry { code, name: name(), lines: lines(), members: Vec::new() }).members.push(member);
    }
}

/// The rows of any schedule of a drawing. A legend asks the drawing which layers its view shows; the other kinds go by
/// the model alone. Schedules count with existing and new objects only: the drawing is staged once here,
/// and the staged drawing's rows are the same rows the unmarked drawing gives.
pub fn rows_in(d: &Drawing, s: &Schedule) -> Vec<LegendRow> {
    // A schedule filtered to what is to be demolished lists the demolished objects, so it
    // reads the drawing as stored; every other schedule lists what will stand.
    if s.status == Some(cadcraft_doc::arch::ObjectStatus::Demolish) {
        return match s.kind {
            ScheduleKind::Legend => legend_rows(d, s),
            ScheduleKind::Material => crate::material_rows::rows(&d.arch, s),
            _ => schedule::rows(&d.arch, s).into_iter().map(|row| LegendRow { row, ..LegendRow::default() }).collect(),
        };
    }
    // A demolition list reads the drawing as stored: staging to what will stand would take
    // everything it lists out of it.
    if s.kind == ScheduleKind::Demolition {
        return schedule::rows(&d.arch, s).into_iter().map(|row| LegendRow { row, ..LegendRow::default() }).collect();
    }
    // A legend stages itself by its view, so it must see the drawing as stored.
    if s.kind != ScheduleKind::Legend
        && let Some(arch) = crate::stage::at_stage(&d.arch, crate::stage::Stage::After)
    {
        let mut staged = d.clone();
        staged.arch = arch;
        return rows_in(&staged, s);
    }
    match s.kind {
        ScheduleKind::Legend => legend_rows(d, s),
        ScheduleKind::Material => crate::material_rows::rows(&d.arch, s),
        _ => schedule::rows(&d.arch, s).into_iter().map(|row| LegendRow { row, ..LegendRow::default() }).collect(),
    }
}

/// The drawing of a legend row's symbol cell; `None` for a row without lines.
pub fn symbol_drawing(lines: &Lines) -> Option<CellDrawing> {
    let points = lines.iter().map(Vec::len).sum::<usize>();
    if points == 0 || points > MAX_POINTS {
        return None;
    }
    CellDrawing::fitted(lines)
}

fn legend_rows(d: &Drawing, s: &Schedule) -> Vec<LegendRow> {
    let original = &d.arch;
    let view = match &s.view {
        // A legend of a view that is gone shows nothing: there is no such drawing to explain.
        Some(name) => match original.plan_view(name) {
            Some(v) => Some(v),
            None => return Vec::new(),
        },
        None => None,
    };
    // The symbols are those of the model the view draws: its stage's model when it has one,
    // else what will stand, as `rows_in` used to stage for every legend.
    let staged = match view.and_then(|v| v.stage) {
        Some(stage) => Some(crate::stage::view_model(original, stage)),
        None => crate::stage::at_stage(original, crate::stage::Stage::After),
    };
    let model = staged.as_ref().unwrap_or(original);
    let layers = layers_of(d, view);
    let shown = |name: &str| layers.iter().find(|l| l.name.eq_ignore_ascii_case(name)).is_none_or(|l| l.on && !l.frozen);
    let level = s.level.or_else(|| view.and_then(|v| v.level));
    let on = |l: u32| level.is_none_or(|want| want == l);

    let mut out = Legend::default();
    for device in model.electrical.iter().filter(|x| on(x.level) && shown(x.kind.layer())) {
        add_device(&mut out, device);
    }
    if shown(LAYER_LIGHT) {
        add_connections(&mut out, model, &on);
        for light in model.lights.iter().filter(|l| on(l.level)) {
            add_light(&mut out, light);
        }
    }
    for o in model.openings.iter().filter(|o| shown(&o.layer)) {
        if model.wall(o.host).is_some_and(|w| on(w.base_level)) {
            add_opening(&mut out, model, o);
        }
    }
    for stair in model.stairs.iter().filter(|x| shown(if x.layer.is_empty() { "A-STAIR" } else { &x.layer })) {
        add_stair(&mut out, model, stair, level);
    }
    let mut rows: Vec<LegendRow> = out.0.into_values().map(|e| into_row(e, &s.columns)).collect();
    // The stage's own rows come last: one for each status the view really shows, with the
    // sample the stage look draws. As Built draws both its statuses in the normal ink, so
    // it gets none; a view without a stage draws as today, so it gets none either.
    if let Some(view) = view {
        rows.extend(status_rows(original, view, &s.columns));
    }
    rows
}

/// One row for each status a demolition or new-work view really shows, in the order the
/// plan draws them: what stays, then what goes or is built.
fn status_rows(model: &cadcraft_doc::arch::ArchModel, view: &PlanView, columns: &[String]) -> Vec<LegendRow> {
    use cadcraft_doc::arch::{ObjectStatus, PlanViewStage};
    let (staged, statuses) = match view.stage {
        Some(PlanViewStage::Demolition) => (crate::stage::as_built_model(model), [ObjectStatus::Existing, ObjectStatus::Demolish]),
        Some(PlanViewStage::NewWork) => {
            (crate::stage::at_stage(model, crate::stage::Stage::After).unwrap_or_else(|| model.clone()), [ObjectStatus::Existing, ObjectStatus::New])
        }
        _ => return Vec::new(),
    };
    let mut rows = Vec::new();
    for status in statuses {
        let members: Vec<String> = staged
            .status_objects()
            .into_iter()
            .filter(|&(kind, id)| model.effective_status(kind, id).filter(|s| s.is_known()).unwrap_or(ObjectStatus::Existing) == status)
            .filter_map(|(kind, id)| ArchModel::status_key(kind, id))
            .collect();
        if members.is_empty() {
            continue;
        }
        let (code, name, lines, ink, fill, fill_own) = match status {
            ObjectStatus::Existing => {
                ("EX", status.display(), vec![vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0)]], Some([128, 128, 128]), None, false)
            }
            ObjectStatus::Demolish => (
                "DE",
                status.display(),
                vec![
                    vec![Vec2::new(0.0, 0.0), Vec2::new(0.6, 0.0)],
                    vec![Vec2::new(0.9, 0.0), Vec2::new(1.5, 0.0)],
                    vec![Vec2::new(1.8, 0.0), Vec2::new(2.4, 0.0)],
                ],
                // Dashed in the object's own ink, hollow: the table's own ink, not black.
                None,
                None,
                false,
            ),
            ObjectStatus::New => (
                "NW",
                status.display(),
                vec![vec![Vec2::new(-0.5, -0.5), Vec2::new(0.5, -0.5), Vec2::new(0.5, 0.5), Vec2::new(-0.5, 0.5), Vec2::new(-0.5, -0.5)]],
                // Filled in the object's own ink, as in the plan: the table's own ink, not black.
                None,
                None,
                true,
            ),
            ObjectStatus::Unknown(_) => continue,
        };
        let cells = columns
            .iter()
            .map(|c| match c.as_str() {
                SYMBOL_COLUMN | "code" => code.to_string(),
                "name" => name.to_string(),
                "count" => members.len().to_string(),
                _ => String::new(),
            })
            .collect();
        rows.push(LegendRow { row: ScheduleRow::new(code.to_string(), members, cells), lines, ink, fill, fill_own, ..Default::default() });
    }
    rows
}

fn into_row(e: Entry, columns: &[String]) -> LegendRow {
    let cells = columns
        .iter()
        .map(|c| match c.as_str() {
            // The text under a drawn symbol: what an export without pictures says.
            SYMBOL_COLUMN | "code" => e.code.to_string(),
            "name" => e.name.clone(),
            "count" => e.members.len().to_string(),
            _ => String::new(),
        })
        .collect();
    LegendRow { row: ScheduleRow::new(e.code.to_string(), e.members, cells), lines: e.lines, ..Default::default() }
}

/// The layers as a sheet shows them for `view`: as they were before any plan view was opened, then by its rules.
fn layers_of(d: &Drawing, view: Option<&PlanView>) -> Vec<Layer> {
    let mut layers: Vec<Layer> = d.layers.iter().cloned().collect();
    PlanLayer::give_back_all(&d.arch.plan_layers, &mut layers);
    let Some(view) = view else { return layers };
    for name in crate::plan::layers_in_use(&d.arch, view.kind) {
        if !layers.iter().any(|l| l.name.eq_ignore_ascii_case(&name)) {
            layers.push(Layer::new(&name));
        }
    }
    view.apply_layers(&mut layers);
    layers
}

/// A model with one wall along x, for the symbol of an object as it stands in that wall.
fn one_wall(from: &Wall, length: f64) -> ArchModel {
    let mut m = ArchModel::default();
    m.push_wall(Wall {
        start: Vec2::new(0.0, 0.0),
        end: Vec2::new(length, 0.0),
        thickness: from.thickness,
        height: from.height.max(3.0),
        exterior: from.exterior,
        ..Wall::default()
    });
    m
}

fn first_wall(m: &ArchModel) -> ArchId {
    m.walls.first().map(|w| w.id).unwrap_or_default()
}

fn device_name(kind: ElectricalKind) -> &'static str {
    match kind {
        ElectricalKind::Duplex => "Duplex outlet",
        ElectricalKind::Gfci => "GFCI outlet",
        ElectricalKind::Outlet240 => "240 V outlet",
        ElectricalKind::SinglePole => "Single-pole switch",
        ElectricalKind::ThreeWay => "Three-way switch",
        ElectricalKind::Dimmer => "Dimmer switch",
        ElectricalKind::Data => "Data outlet",
        ElectricalKind::Phone => "Phone outlet",
        ElectricalKind::Coax => "Coax outlet",
        ElectricalKind::Hdmi => "HDMI outlet",
        ElectricalKind::Usb => "USB outlet",
        ElectricalKind::Combo => "Combination outlet",
    }
}

fn add_device(out: &mut Legend, d: &ElectricalDevice) {
    let decorator = d.style == PlateStyle::Decorator;
    let place = ElectricalKind::ALL.iter().position(|k| *k == d.kind).unwrap_or(ElectricalKind::ALL.len());
    let name = || format!("{}{}", device_name(d.kind), if decorator { ", decorator plate" } else { "" });
    let lines = || {
        let m = one_wall(&Wall::default(), 2.0);
        let d = ElectricalDevice { wall: first_wall(&m), side: WallSide::Left, offset: 1.0, height: 1.0, counter: false, level: 0, ..d.clone() };
        crate::electrical::device_symbol(&m, &d)
    };
    let member = cadcraft_doc::arch::electrical_label(d.id);
    out.add((0, place, u8::from(decorator)), crate::electrical::symbol_code(d.kind), member, name, lines);
}

/// The dashed line from a switch to the lights it works.
fn add_connections(out: &mut Legend, model: &ArchModel, on: &dyn Fn(u32) -> bool) {
    for c in &model.connections {
        if !model.electrical.iter().any(|x| x.id == c.from && on(x.level)) {
            continue;
        }
        let lines = || {
            let arc: Vec<Vec2> = (0..=18)
                .map(|i| {
                    let t = f64::from(i) / 18.0;
                    Vec2::new(t, 0.8 * t * (1.0 - t))
                })
                .collect();
            // Six dashes of two steps with gaps of one.
            arc.chunks(3).map(<[Vec2]>::to_vec).filter(|d| d.len() == 3).collect()
        };
        out.add((1, 0, 0), "SL", cadcraft_doc::arch::connection_label(c.id), || "Switch to light".into(), lines);
    }
}

fn add_light(out: &mut Legend, f: &LightFixture) {
    let (order, code, name) = match f.shape {
        FixtureShape::RecessedCan => (0, "RC", "Recessed light"),
        FixtureShape::Pendant => (1, "PL", "Pendant light"),
        FixtureShape::SurfaceDome => (2, "CL", "Ceiling light"),
        FixtureShape::Sconce => (3, "WL", "Wall light"),
        FixtureShape::FloorLamp => (4, "FL", "Floor lamp"),
        FixtureShape::Panel => (5, "PN", "Light panel"),
        FixtureShape::Strip => (6, "LS", "Light strip"),
    };
    let lines = || {
        let mut f = f.clone();
        (f.position, f.rotation) = (Vec2::new(0.0, 0.0), 0.0);
        if f.shape == FixtureShape::Strip {
            (f.path, f.closed) = (vec![Vec2::new(0.0, 0.0), Vec2::new(1.5, 0.0)], false);
        }
        crate::light_symbol::plan_symbol(&f)
    };
    out.add((2, order, 0), code, cadcraft_doc::arch::light_label(f.id), || name.into(), lines);
}

/// What an opening's symbol looks like, whatever its style is called: windows that are drawn alike share a row.
fn opening_kind(o: &Opening) -> Option<(usize, &'static str, &'static str)> {
    let door = |op: DoorOperation, leaves: u8| match (op, leaves > 1) {
        (DoorOperation::Swing, false) => (0, "D", "Hinged door"),
        (DoorOperation::Swing, true) => (1, "DD", "Hinged double door"),
        (DoorOperation::DualSwing, false) => (2, "DA", "Door that swings both ways"),
        (DoorOperation::DualSwing, true) => (3, "DDA", "Double door that swings both ways"),
        (DoorOperation::Sliding, _) => (4, "DS", "Sliding door"),
        (DoorOperation::Pocket, false) => (5, "DP", "Pocket door"),
        (DoorOperation::Pocket, true) => (6, "DDP", "Double pocket door"),
        (DoorOperation::Bifold, _) => (7, "DB", "Bifold door"),
        (DoorOperation::Shower, _) => (8, "DW", "Shower door"),
        (DoorOperation::Fixed, _) => (9, "DF", "Fixed glass panel"),
        (DoorOperation::Overhead, _) => (10, "DO", "Garage door"),
        (DoorOperation::None, _) => (11, "CO", "Opening without a door"),
    };
    Some(match (o.kind, o.opening_type()) {
        (OpeningKind::Niche, _) => return None,
        (OpeningKind::GarageDoor, _) => door(DoorOperation::Overhead, 1),
        (OpeningKind::CasedOpening, _) => door(DoorOperation::None, 0),
        (OpeningKind::Door, OpeningType::Door(t)) => door(t.operation, t.leaves),
        (OpeningKind::Door, _) => door(DoorOperation::Swing, 1),
        (OpeningKind::Window, OpeningType::Window(w)) => match (w.projection, w.operation) {
            (Projection::Bay, _) => (22, "WY", "Bay window"),
            (Projection::Box, _) => (23, "WX", "Box window"),
            (Projection::Bow, _) => (24, "WB", "Bow window"),
            (Projection::Flat, WindowOperation::Casement | WindowOperation::Awning | WindowOperation::Hopper) if w.sashes > 1 => {
                (21, "WH", "Window with hinged sashes side by side")
            }
            (Projection::Flat, _) => (20, "W", "Window"),
        },
        (OpeningKind::Window, _) => (20, "W", "Window"),
    })
}

fn add_opening(out: &mut Legend, model: &ArchModel, o: &Opening) {
    let Some((order, code, name)) = opening_kind(o) else { return };
    let Some(symbol) = crate::symbol::opening_symbol(model, o) else { return };
    let lines = || {
        // The same opening in a straight wall from left to right. An opening that doesn't stand there keeps its own lines.
        let Some(wall) = model.wall(o.host) else { return symbol.polylines };
        let length = o.width.max(0.1) * 4.0;
        let m = one_wall(wall, length);
        let alone = Opening { host: first_wall(&m), offset: length / 2.0, ..o.clone() };
        crate::symbol::opening_symbol(&m, &alone).map_or(symbol.polylines, |s| s.polylines)
    };
    out.add((3, order, 0), code, format!("o{}", o.id.0), || name.into(), lines);
}

fn add_stair(out: &mut Legend, model: &ArchModel, s: &Stair, level: Option<u32>) {
    let Some(symbol) = crate::stair_symbol::stair_symbol(model, s, level) else { return };
    let down = level.is_some_and(|l| l == s.to_level && l != s.from_level);
    let (code, name) = if down { ("DN", "Stairs down") } else { ("UP", "Stairs up") };
    let lines = || symbol.lines.into_iter().map(|l| l.points).collect();
    out.add((4, usize::from(down), 0), code, cadcraft_doc::arch::stair_label(s.id), || name.into(), lines);
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::template_plan_views;

    fn house() -> Drawing {
        let mut d = Drawing::new_metric();
        let w = d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(0.0, 8.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        for (i, kind) in [ElectricalKind::ThreeWay, ElectricalKind::SinglePole, ElectricalKind::Duplex, ElectricalKind::SinglePole].iter().enumerate()
        {
            let offset = 1.0 + i as f64;
            d.arch.electrical.push(ElectricalDevice { id: ArchId(i as u32), wall: w, kind: *kind, offset, height: 1.0, ..Default::default() });
        }
        d.arch.lights.push(LightFixture { shape: FixtureShape::SurfaceDome, ..LightFixture::new(ArchId(0), "Dome", Vec2::new(1.0, 1.0)) });
        d.arch.plan_views = template_plan_views();
        d
    }

    fn legend(view: Option<&str>) -> Schedule {
        let columns = ["symbol", "name", "count"].map(String::from).to_vec();
        Schedule { kind: ScheduleKind::Legend, columns, view: view.map(String::from), ..Schedule::default() }
    }

    fn names(d: &Drawing, s: &Schedule) -> Vec<String> {
        rows_in(d, s).into_iter().map(|r| r.row.cells[1].clone()).collect()
    }

    #[test]
    fn each_symbol_is_there_once_and_in_the_same_order_whatever_the_order_of_the_objects() {
        let mut d = house();
        let want = ["Duplex outlet", "Single-pole switch", "Three-way switch", "Ceiling light"];
        assert_eq!(names(&d, &legend(None)), want);
        d.arch.electrical.reverse();
        assert_eq!(names(&d, &legend(None)), want);
        assert_eq!(rows_in(&d, &legend(None))[1].row.count, 2);
    }

    #[test]
    fn a_view_that_hides_the_electrical_layers_has_none_of_their_symbols() {
        let d = house();
        assert_eq!(names(&d, &legend(Some("electrical"))).len(), 4);
        assert!(names(&d, &legend(Some("Floor Plan"))).is_empty());
        let ceiling = names(&d, &legend(Some("Reflected Ceiling")));
        assert_eq!(ceiling, ["Single-pole switch", "Three-way switch", "Ceiling light"], "it shows E-LITE, and with it the switches");
        assert!(names(&d, &legend(Some("no such view"))).is_empty());
    }

    #[test]
    fn a_stage_legend_has_a_row_for_each_status_the_view_shows() {
        use cadcraft_doc::arch::{ObjectStatus, PlanView, PlanViewStage};
        let mut d = house();
        // A second wall, demolished, and a cabinet, new: the kinds differ, the rows do not.
        let w2 = d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(8.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });
        d.arch.set_status("wall", w2, Some(ObjectStatus::Demolish));
        d.arch.cabinets.push(cadcraft_doc::arch::Cabinet::default());
        d.arch.set_status("cabinet", ArchId(0), Some(ObjectStatus::New));
        d.arch.plan_views.push(PlanView { name: "Demolition".into(), stage: Some(PlanViewStage::Demolition), ..PlanView::default() });
        d.arch.plan_views.push(PlanView { name: "New Work".into(), stage: Some(PlanViewStage::NewWork), ..PlanView::default() });
        let rows = rows_in(&d, &legend(Some("Demolition")));
        let status: Vec<_> = rows.iter().filter(|r| ["Existing", "To be demolished"].contains(&r.row.cells[1].as_str())).collect();
        assert_eq!(status.len(), 2);
        assert_eq!(status[0].ink, Some([128, 128, 128]));
        assert_eq!(status[0].fill, None);
        assert_eq!(status[0].lines.len(), 1, "existing is one solid line");
        assert_eq!(status[1].ink, None, "demolished takes the table's own ink, not fixed black");
        assert!(!status[1].fill_own, "demolished is hollow");
        assert!(status[1].lines.len() > 1, "demolished is dashed");
        let rows = rows_in(&d, &legend(Some("New Work")));
        let status: Vec<_> = rows.iter().filter(|r| ["Existing", "New"].contains(&r.row.cells[1].as_str())).collect();
        assert_eq!(status.len(), 2);
        assert_eq!(status[1].ink, None, "new work takes the table's own ink, not fixed black");
        assert!(status[1].fill_own, "new work is filled in the table's own ink");
        // A view without a stage gets no status row.
        assert!(rows_in(&d, &legend(Some("Floor Plan"))).iter().all(|r| !["Existing", "New", "To be demolished"].contains(&r.row.cells[1].as_str())));
    }

    #[test]
    fn a_symbol_has_the_lines_of_the_plan_laid_the_same_way() {
        let d = house();
        let rows = rows_in(&d, &legend(None));
        let plan = crate::electrical::device_symbol(&d.arch, &d.arch.electrical[0]);
        let row = rows.iter().find(|r| r.row.number == "S3").unwrap();
        let lengths = |l: &Lines| l.iter().map(|p| p.windows(2).map(|s| s[0].dist(s[1])).sum::<f64>()).collect::<Vec<_>>();
        assert_eq!(plan.len(), row.lines.len());
        for (a, b) in lengths(&plan).iter().zip(lengths(&row.lines)) {
            assert!((a - b).abs() < 1e-9, "{a} {b}");
        }
        // The wall is below the symbol, though the switch in the plan is on a wall that runs up.
        assert!(row.lines.iter().flatten().all(|p| p.y > 0.0));
    }
}
