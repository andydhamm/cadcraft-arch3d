//! The legend: each electrical and plan symbol a plan view really shows, once, with its name (phase 45).
//!
//! A legend is a schedule of the kind [`ScheduleKind::Legend`]. Its rows come from the objects the view draws, on the
//! layers the view shows. Each row carries the lines the plan's own symbol maker gives for the first such object, laid
//! the same way for every legend: a device on a wall below it, an opening in a wall from left to right.

use std::collections::BTreeMap;

use cadcraft_doc::arch::opening_type::{DoorOperation, OpeningType, Projection, WindowOperation};
use cadcraft_doc::arch::{
    ArchId, ArchModel, ElectricalDevice, ElectricalKind, FixtureShape, LightFixture, Opening, OpeningKind, PlanLayer, PlanView, PlateStyle, Schedule,
    ScheduleKind, Stair, Wall, WallSide,
};
use cadcraft_doc::{CellDrawing, Drawing, Layer};
use cadcraft_geom::Vec2;

use crate::schedule::{self, ScheduleRow};

/// The column that shows the drawn symbol. Its text is the symbol's code, for exports without pictures.
pub const SYMBOL_COLUMN: &str = "symbol";
/// The layer lights and the lines from a switch to its lights are drawn on.
const LAYER_LIGHT: &str = "E-LITE";
/// Most points a symbol's drawing may have.
const MAX_POINTS: usize = 4096;

type Lines = Vec<Vec<Vec2>>;

/// One row of a legend.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LegendRow {
    /// The texts, as every schedule has them.
    pub row: ScheduleRow,
    /// The symbol's lines, in metres as in the plan.
    pub lines: Lines,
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
/// the model alone.
pub fn rows_in(d: &Drawing, s: &Schedule) -> Vec<LegendRow> {
    if s.kind == ScheduleKind::Legend {
        return legend_rows(d, s);
    }
    schedule::rows(&d.arch, s).into_iter().map(|row| LegendRow { row, lines: Vec::new() }).collect()
}

/// The drawing of a legend row's symbol cell; `None` for a row without lines.
pub fn cell_drawing(lines: &Lines) -> Option<CellDrawing> {
    let points = lines.iter().map(Vec::len).sum::<usize>();
    if points == 0 || points > MAX_POINTS {
        return None;
    }
    CellDrawing::fitted(lines)
}

/// Draw the symbols into the tables of the drawing's legends. A file keeps a table's texts but not our lines in its
/// cells, so a reader calls this once the model is there.
pub fn draw_symbols(d: &mut Drawing) {
    use cadcraft_doc::arch::{LINK_SCHEDULE, read_link, schedule_label};
    let legends: Vec<Schedule> = d.arch.schedules.iter().filter(|s| s.kind == ScheduleKind::Legend).cloned().collect();
    for s in legends {
        let Some(column) = s.columns.iter().position(|c| c == SYMBOL_COLUMN) else { continue };
        let label = schedule_label(s.id);
        let rows = rows_in(d, &s);
        let table = d.model.iter().find(|e| {
            matches!(e.kind, cadcraft_doc::EntityKind::Table(_))
                && read_link(&e.common.xdata).is_some_and(|(r, k, _)| r == LINK_SCHEDULE && k == label)
        });
        let Some(mut entity) = table.map(|e| (**e).clone()) else { continue };
        if let cadcraft_doc::EntityKind::Table(t) = &mut entity.kind {
            // The title and the headers come first. Only a table that still has these rows gets their lines.
            let head = usize::from(t.title) + usize::from(t.header);
            if t.cells.len() != rows.len() + head {
                continue;
            }
            for (cells, row) in t.cells.iter_mut().skip(head).zip(&rows) {
                if let Some(cell) = cells.get_mut(column).filter(|c| c.text == row.row.number) {
                    cell.drawing = cell_drawing(&row.lines);
                }
            }
        }
        d.model.replace(entity);
    }
}

fn legend_rows(d: &Drawing, s: &Schedule) -> Vec<LegendRow> {
    let model = &d.arch;
    let view = match &s.view {
        // A legend of a view that is gone shows nothing: there is no such drawing to explain.
        Some(name) => match model.plan_view(name) {
            Some(v) => Some(v),
            None => return Vec::new(),
        },
        None => None,
    };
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
    out.0.into_values().map(|e| into_row(e, &s.columns)).collect()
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
    LegendRow { row: ScheduleRow { number: e.code.to_string(), count: e.members.len(), members: e.members, cells }, lines: e.lines }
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
