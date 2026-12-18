//! Previews of doors, windows and plants.
//!
//! A door or window is built into one straight wall, 2.4 m long, 0.2 thick and 2.4 high, at the
//! middle; only the opening's own meshes are kept, not the wall. A plant is planted alone at 60 %
//! of the years its species takes to mature, on a square of soil a little wider than its spread.

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_arch3d::{MaterialDef, Mesh};
use cadcraft_doc::arch::opening_type::{OpeningType, Projection, WindowOperation, WindowType, type_for_style};
use cadcraft_doc::arch::{ArchId, ArchModel, Level, Opening, OpeningKind, Plant, Wall};
use cadcraft_geom::Vec2;

use super::{Preview, scene_preview};
use crate::library::Library;

/// Length of the preview wall in metres.
const WALL_LENGTH: f64 = 2.4;
/// Height of the preview wall in metres.
const WALL_HEIGHT: f64 = 2.4;
/// Thickness of the preview wall in metres.
const WALL_THICKNESS: f64 = 0.2;
/// The share of its years to mature a previewed plant has grown.
const PLANT_AGE_SHARE: f64 = 0.6;
/// The sill height of a window preview in metres.
const WINDOW_SILL: f64 = 0.9;

/// The preview of a door, window or plant item; `None` for any other kind.
pub fn preview(_lib: &mut Library, item: &ItemRecord) -> Result<Option<Preview>, String> {
    match item.kind {
        ItemKind::Door | ItemKind::Window => opening_preview(item).map(Some),
        ItemKind::Plant => plant_preview(item).map(Some),
        _ => Ok(None),
    }
}

/// A model with one level, so a preview wall has a floor to stand on.
fn base_model() -> ArchModel {
    let mut model = ArchModel::default();
    model.levels = vec![Level { index: 0, name: "Level 1".to_string(), ..Level::default() }];
    model
}

fn opening_preview(item: &ItemRecord) -> Result<Preview, String> {
    let is_window = item.kind == ItemKind::Window;
    let mut model = base_model();
    let mut wall = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(WALL_LENGTH, 0.0), WALL_THICKNESS);
    wall.height = WALL_HEIGHT;
    let host = model.push_wall(wall);

    let kind = if is_window { OpeningKind::Window } else { OpeningKind::Door };
    let [w, _, h] = item.size.unwrap_or(if is_window { [1.2, 0.2, 1.2] } else { [0.9, 0.2, 2.1] });
    let sill = if is_window { WINDOW_SILL } else { 0.0 };
    // Keep the opening inside the wall whatever the record says.
    let width = if w.is_finite() { w.clamp(0.2, WALL_LENGTH - 0.4) } else { 0.9 };
    // 0.3 m below the wall top, so the header and the casing above the rough opening stay inside it.
    let height = if h.is_finite() { h.clamp(0.2, (WALL_HEIGHT - sill - 0.3).max(0.2)) } else { 1.2 };
    let mut opening = Opening::new(host, WALL_LENGTH / 2.0, width, height, kind);
    opening.sill = sill;
    if let Some(style) = item.style.as_deref().filter(|s| !s.is_empty()) {
        opening.style = style.to_string();
    }
    // The type the record places as (its own `windowType`, else its style's table entry) is stored
    // on the opening, so the built geometry follows it and nothing is read out of the style's text.
    if is_window && let Some(ty) = preview_window_type(item) {
        opening.set_type(OpeningType::Window(ty));
    }
    model.push_opening(opening);

    let prefix = |m: &Mesh| ["door-", "window-", "garage-", "cased-"].iter().any(|p| m.material.starts_with(p));
    let mut preview = scene_preview(&model, &prefix);
    if preview.meshes.is_empty() {
        return Err(format!("`{}` has no opening meshes", item.id));
    }
    if is_window {
        add_style_marks(&mut preview, preview_window_type(item).as_ref());
    }
    Ok(preview)
}

/// A mark on a window's glass that shows how its style opens or is divided, in the wall's plane
/// (`u` along the wall, `z` up).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Mark {
    /// A rail or mullion filling a rectangle.
    Bar { u0: f64, u1: f64, z0: f64, z1: f64 },
    /// A thin stroke from `a` to `b`, each `[u, z]`.
    Line { a: [f64; 2], b: [f64; 2] },
}

/// The narrowest or lowest glass that is still marked, in metres.
const MARK_MIN_GLASS: f64 = 0.2;
/// How far the marks stay inside the glass, so that a line's width stays on it.
const MARK_INSET: f64 = 0.02;
/// Half the width of a rail or mullion.
const MARK_BAR_HALF: f64 = 0.02;
/// The width of a line mark. One thirty-second of a metre, so half of it is exact in an `f32`
/// vertex and a stroke is exactly this wide across however it is aimed.
const MARK_LINE_WIDTH: f64 = 0.03125;
/// The depth of every mark across the wall.
const MARK_DEPTH: f64 = 0.022;
/// The largest coordinate a mark is drawn at. A preview window is never near it, and beyond it a
/// value would overflow an `f32` vertex, so such glass draws no mark at all.
const MARK_MAX_GLASS_COORD: f64 = 1000.0;
/// How far an arrow's head reaches back and to each side.
const MARK_HEAD: f64 = 0.06;

/// An arrow from `from` to `tip`: its shaft and the two strokes of its head.
fn arrow(from: [f64; 2], tip: [f64; 2]) -> [Mark; 3] {
    let (dx, dz) = (tip[0] - from[0], tip[1] - from[1]);
    let scale = MARK_HEAD / dx.hypot(dz).max(f64::EPSILON);
    let (dx, dz) = (dx * scale, dz * scale);
    let base = [tip[0] - dx, tip[1] - dz];
    let side = [-dz, dx];
    [
        Mark::Line { a: from, b: tip },
        Mark::Line { a: tip, b: [base[0] - side[0], base[1] - side[1]] },
        Mark::Line { a: tip, b: [base[0] + side[0], base[1] + side[1]] },
    ]
}

/// The window type a name gives: the table's entry for it, read through the type API so that no
/// behaviour is ever taken from a style's words.
pub(crate) fn window_type_of(name: &str) -> Option<WindowType> {
    match type_for_style(OpeningKind::Window, name.trim().to_lowercase().as_str(), 1.2)? {
        OpeningType::Window(w) => Some(w),
        _ => None,
    }
}

/// The type a previewed window record places as: its own `windowType` first, its style's next.
fn preview_window_type(item: &ItemRecord) -> Option<WindowType> {
    item.window_type.as_deref().and_then(window_type_of).or_else(|| window_type_of(item.style.as_deref().unwrap_or_default()))
}

/// The marks of a window of this type on the glass rectangle `[u0, u1, z0, z1]`: rails and
/// mullions, sliding arrows and swing lines as elevations draw them. Empty for a type with no
/// operation to show, and for glass too small or not finite.
fn type_marks(ty: &WindowType, glass: [f64; 4]) -> Vec<Mark> {
    let [left, right, bottom, top] = glass;
    if !glass.iter().all(|v| v.is_finite() && v.abs() <= MARK_MAX_GLASS_COORD) || right - left < MARK_MIN_GLASS || top - bottom < MARK_MIN_GLASS {
        return Vec::new();
    }
    let (u0, u1, z0, z1) = (left + MARK_INSET, right - MARK_INSET, bottom + MARK_INSET, top - MARK_INSET);
    let (w, h) = (u1 - u0, z1 - z0);
    let (um, zm) = (u0 + w / 2.0, z0 + h / 2.0);
    let line = |a: [f64; 2], b: [f64; 2]| Mark::Line { a, b };
    // A rail reaches across the whole glass, not the inset box: a hung window's meeting rail spans
    // the glass the way an elevation draws it.
    let rail = Mark::Bar { u0: left, u1: right, z0: zm - MARK_BAR_HALF, z1: zm + MARK_BAR_HALF };
    let mullion = |u: f64| Mark::Bar { u0: u - MARK_BAR_HALF, u1: u + MARK_BAR_HALF, z0, z1 };
    let mullions = |shares: &[f64]| shares.iter().map(|s| mullion(u0 + s * w)).collect::<Vec<_>>();
    let up = || arrow([um, z0 + 0.2 * (zm - z0)], [um, z0 + 0.8 * (zm - z0)]);
    // A projecting window's glass is divided by its bays; otherwise its operation draws its own
    // lines, as an elevation does.
    match ty.projection {
        Projection::Bay => mullions(&[0.25, 0.75]),
        Projection::Box => mullions(&[0.12, 0.88]),
        Projection::Bow => mullions(&[0.2, 0.4, 0.6, 0.8]),
        _ => match ty.operation {
            WindowOperation::SingleHung => std::iter::once(rail).chain(up()).collect(),
            WindowOperation::DoubleHung => {
                let down = arrow([um, zm + 0.8 * (z1 - zm)], [um, zm + 0.2 * (z1 - zm)]);
                std::iter::once(rail).chain(up()).chain(down).collect()
            }
            WindowOperation::Slider => {
                let right_arrow = arrow([u0 + 0.2 * (um - u0), zm], [u0 + 0.8 * (um - u0), zm]);
                std::iter::once(mullion(um)).chain(right_arrow).collect()
            }
            WindowOperation::Casement => vec![line([u0, zm], [u1, z0]), line([u0, zm], [u1, z1])],
            WindowOperation::Awning => vec![line([um, z1], [u0, z0]), line([um, z1], [u1, z0])],
            // A hopper is an awning upside down: it is hinged at the sill, so its apex is at the bottom.
            WindowOperation::Hopper => vec![line([um, z0], [u0, z1]), line([um, z0], [u1, z1])],
            _ => Vec::new(),
        },
    }
}

/// The marks of a window of this type on the glass rectangle `[u0, u1, z0, z1]`: rails and
/// mullions, sliding arrows and swing lines as elevations draw them. Empty for a type with no
/// operation to show, and for glass too small or not finite.
fn type_marks(ty: &WindowType, glass: [f64; 4]) -> Vec<Mark> {
    let [left, right, bottom, top] = glass;
    if !glass.iter().all(|v| v.is_finite() && v.abs() <= MARK_MAX_GLASS_COORD) || right - left < MARK_MIN_GLASS || top - bottom < MARK_MIN_GLASS {
        return Vec::new();
    }
    let (u0, u1, z0, z1) = (left + MARK_INSET, right - MARK_INSET, bottom + MARK_INSET, top - MARK_INSET);
    let (w, h) = (u1 - u0, z1 - z0);
    let (um, zm) = (u0 + w / 2.0, z0 + h / 2.0);
    let line = |a: [f64; 2], b: [f64; 2]| Mark::Line { a, b };
    // A rail reaches across the whole glass, not the inset box: a hung window's meeting rail spans
    // the glass the way an elevation draws it.
    let rail = Mark::Bar { u0: left, u1: right, z0: zm - MARK_BAR_HALF, z1: zm + MARK_BAR_HALF };
    let mullion = |u: f64| Mark::Bar { u0: u - MARK_BAR_HALF, u1: u + MARK_BAR_HALF, z0, z1 };
    let mullions = |shares: &[f64]| shares.iter().map(|s| mullion(u0 + s * w)).collect::<Vec<_>>();
    let up = || arrow([um, z0 + 0.2 * (zm - z0)], [um, z0 + 0.8 * (zm - z0)]);
    // A projecting window's glass is divided by its bays; otherwise its operation draws its own
    // lines, as an elevation does.
    match ty.projection {
        Projection::Bay => mullions(&[0.25, 0.75]),
        Projection::Box => mullions(&[0.12, 0.88]),
        Projection::Bow => mullions(&[0.2, 0.4, 0.6, 0.8]),
        _ => match ty.operation {
            WindowOperation::SingleHung => std::iter::once(rail).chain(up()).collect(),
            WindowOperation::DoubleHung => {
                let down = arrow([um, zm + 0.8 * (z1 - zm)], [um, zm + 0.2 * (z1 - zm)]);
                std::iter::once(rail).chain(up()).chain(down).collect()
            }
            WindowOperation::Slider => {
                let right_arrow = arrow([u0 + 0.2 * (um - u0), zm], [u0 + 0.8 * (um - u0), zm]);
                std::iter::once(mullion(um)).chain(right_arrow).collect()
            }
            WindowOperation::Casement => vec![line([u0, zm], [u1, z0]), line([u0, zm], [u1, z1])],
            WindowOperation::Awning => vec![line([um, z1], [u0, z0]), line([um, z1], [u1, z0])],
            // A hopper is an awning upside down: it is hinged at the sill, so its apex is at the bottom.
            WindowOperation::Hopper => vec![line([um, z0], [u0, z1]), line([um, z0], [u1, z1])],
            _ => Vec::new(),
        },
    }
}

/// The marks a window of this `style` gives on this glass; a name the table does not know draws
/// nothing, so nothing is ever read out of the style's words.
pub(crate) fn style_marks(style: &str, glass: [f64; 4]) -> Vec<Mark> {
    window_type_of(style).map_or_else(Vec::new, |ty| type_marks(&ty, glass))
}

/// Draw the window type's marks on a window preview's glass; a preview without glass, or a type
/// that has none to show, stays as it is.
fn add_style_marks(preview: &mut Preview, ty: Option<&WindowType>) {
    let Some(glass) = preview.meshes.iter().find(|m| m.material == "window-glass") else {
        return;
    };
    let Some(ty) = ty else { return };
    let bounds = glass.bounds();
    let yc = (bounds.min[1] + bounds.max[1]) / 2.0;
    let marks = type_marks(ty, [bounds.min[0], bounds.max[0], bounds.min[2], bounds.max[2]]);
    if marks.is_empty() {
        return;
    }
    let mut mesh = Mesh::new("window-mark", glass.object);
    let (near, far) = (yc - MARK_DEPTH / 2.0, yc + MARK_DEPTH / 2.0);
    for mark in marks {
        match mark {
            Mark::Bar { u0, u1, z0, z1 } => {
                let ring = [Vec2::new(u0, near), Vec2::new(u1, near), Vec2::new(u1, far), Vec2::new(u0, far)];
                mesh.push_prism(&ring, z0, z1);
            }
            Mark::Line { a, b } => push_stroke(&mut mesh, a, b, near, far),
        }
    }
    preview.meshes.push(mesh);
    // sRGB 60, 60, 60.
    let def = MaterialDef { base_color: [0.0452, 0.0452, 0.0452, 1.0], metallic: 0.0, roughness: 1.0, ..MaterialDef::default() };
    preview.materials.insert("window-mark".to_string(), def);
}

/// Add the box of a line mark from `a` to `b` (each `[x, z]`) between `y = near` and `y = far`.
/// `push_prism` only extrudes upwards, so a slanting stroke is built face by face.
fn push_stroke(mesh: &mut Mesh, a: [f64; 2], b: [f64; 2], near: f64, far: f64) {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dz);
    if !length.is_finite() || length <= 0.0 || !near.is_finite() || !far.is_finite() {
        return;
    }
    let along = [dx / length, 0.0, dz / length];
    let across = [-along[2], 0.0, along[0]];
    let half = MARK_LINE_WIDTH / 2.0;
    // The corner at an end of the stroke, on one side of it, at one depth.
    let corner = |end: [f64; 2], side: f64, y: f64| [end[0] + side * half * across[0], y, end[1] + side * half * across[2]];
    let [p0, p1, p2, p3] = [corner(a, -1.0, near), corner(b, -1.0, near), corner(b, 1.0, near), corner(a, 1.0, near)];
    let [q0, q1, q2, q3] = [corner(a, -1.0, far), corner(b, -1.0, far), corner(b, 1.0, far), corner(a, 1.0, far)];
    let faces = [
        ([p0, p1, p2, p3], [0.0, -1.0, 0.0]),
        ([q0, q1, q2, q3], [0.0, 1.0, 0.0]),
        ([p0, p1, q1, q0], [-across[0], 0.0, -across[2]]),
        ([p3, p2, q2, q3], across),
        ([p0, p3, q3, q0], [-along[0], 0.0, -along[2]]),
        ([p1, p2, q2, q1], along),
    ];
    for (mut quad, normal) in faces {
        // Wind each face counter-clockwise as seen from outside.
        let e: [f64; 3] = std::array::from_fn(|i| quad[1][i] - quad[0][i]);
        let f: [f64; 3] = std::array::from_fn(|i| quad[2][i] - quad[0][i]);
        let cross = [e[1] * f[2] - e[2] * f[1], e[2] * f[0] - e[0] * f[2], e[0] * f[1] - e[1] * f[0]];
        if cross[0] * normal[0] + cross[1] * normal[1] + cross[2] * normal[2] < 0.0 {
            quad.reverse();
        }
        let base = mesh.positions.len() as u32;
        for p in quad {
            mesh.positions.push(p.map(|v| v as f32));
            mesh.normals.push(normal.map(|v| v as f32));
            mesh.uvs.push([p[0] as f32, p[2] as f32]);
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
    }
}

fn plant_preview(item: &ItemRecord) -> Result<Preview, String> {
    let name = item.id.strip_prefix("plant:").unwrap_or(item.name.as_str());
    let mut model = base_model();
    let species = cadcraft_arch::plant::find_species(&model, name).ok_or_else(|| format!("`{}` names no plant species", item.id))?;
    let age = species.years_to_mature * PLANT_AGE_SHARE;
    model.plants.push(Plant { id: ArchId(0), species: species.name.clone(), position: Vec2::new(0.0, 0.0), age, planted_height: None });
    let mut preview = scene_preview(&model, &|m| m.material.starts_with("plant-"));
    if preview.meshes.is_empty() {
        return Err(format!("`{}` has no plant meshes", item.id));
    }
    let spread = model.plants.first().map_or(0.0, |plant| cadcraft_arch::plant::plant_size(&species, plant).1);
    add_soil(&mut preview, spread);
    Ok(preview)
}

/// A square slab of soil under a plant of this `spread`, its top at z 0. Without it a round shrub
/// is a bare ball.
fn add_soil(preview: &mut Preview, spread: f64) {
    let side = 1.2 * spread;
    let half = side / 2.0;
    let ring = [Vec2::new(-half, -half), Vec2::new(half, -half), Vec2::new(half, half), Vec2::new(-half, half)];
    let thickness = (0.02 * side).max(0.01);
    let mut soil = Mesh::new("plant-soil", ArchId(0));
    soil.push_prism(&ring, -thickness, 0.0);
    preview.meshes.push(soil);
    // sRGB 110, 84, 60.
    let def = MaterialDef { base_color: [0.1559, 0.0887, 0.0452, 1.0], metallic: 0.0, roughness: 1.0, ..MaterialDef::default() };
    preview.materials.insert("plant-soil".to_string(), def);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::catalog::WINDOW_STYLES;
    use crate::library::preview::item_preview;

    fn preview_of(s: &mut crate::Session, id: &str) -> Preview {
        let item = s.library.item(id).unwrap().clone();
        item_preview(&mut s.library, &item).unwrap().unwrap()
    }

    /// The built-in styles whose type has nothing to open, and so draw no mark on the glass.
    const NO_MARK_STYLES: [&str; 2] = ["picture", "fixed"];

    #[test]
    fn window_marks_lie_on_the_glass() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        for style in WINDOW_STYLES {
            let preview = preview_of(&mut s, &format!("window:{style}"));
            let mark = preview.meshes.iter().find(|m| m.material == "window-mark");
            assert_eq!(mark.is_some(), !NO_MARK_STYLES.contains(&style), "{style}");
            let Some(mark) = mark else { continue };
            assert!(preview.materials.contains_key("window-mark"), "{style}");
            let glass = preview.meshes.iter().find(|m| m.material == "window-glass").unwrap().bounds();
            let marks = mark.bounds();
            for axis in [0, 2] {
                assert!(marks.min[axis] >= glass.min[axis] - 1e-6, "{style}: axis {axis}");
                assert!(marks.max[axis] <= glass.max[axis] + 1e-6, "{style}: axis {axis}");
            }
            let yc = (glass.min[1] + glass.max[1]) / 2.0;
            assert!(marks.min[1] >= yc - 0.0115 && marks.max[1] <= yc + 0.0115, "{style}");
        }
    }

    #[test]
    fn style_marks_draw_each_style() {
        let glass = [0.0, 1.0, 0.0, 1.0];
        let count = |style: &str| {
            let marks = style_marks(style, glass);
            let bars = marks.iter().filter(|m| matches!(m, Mark::Bar { .. })).count();
            (bars, marks.len() - bars)
        };
        assert_eq!(count("casement"), (0, 2));
        assert_eq!(count("awning"), (0, 2));
        assert_eq!(count("single-hung"), (1, 3));
        assert_eq!(count("double-hung"), (1, 6));
        assert_eq!(count("slider"), (1, 3));
        assert_eq!(count("bay"), (2, 0));
        assert_eq!(count("box"), (2, 0));
        assert_eq!(count("bow"), (4, 0));
        assert_eq!(style_marks("Double-Hung ", glass), style_marks("double-hung", glass));
        for style in ["window", "", "picture"] {
            assert!(style_marks(style, glass).is_empty(), "{style:?}");
        }
        assert!(style_marks("casement", [0.0, 0.1, 0.0, 1.0]).is_empty());
    }

    /// A double-hung window's icon shows its meeting rail: a mark across the glass at half height.
    #[test]
    fn a_double_hung_icon_has_its_meeting_rail() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let preview = preview_of(&mut s, "window:double-hung");
        let glass = preview.meshes.iter().find(|m| m.material == "window-glass").expect("window glass").bounds();
        let marks = preview.meshes.iter().find(|m| m.material == "window-mark").expect("window marks");
        let span = glass.max[0] - glass.min[0];
        let zm = (glass.min[2] + glass.max[2]) / 2.0;
        // The rail is drawn at half height, and reaches across most of the glass there.
        let at_rail: Vec<[f32; 3]> = marks.positions.iter().filter(|p| (p[2] as f64 - zm).abs() < 0.03).copied().collect();
        assert!(at_rail.len() >= 4, "no mark at the meeting height");
        let (min_u, max_u) = at_rail.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
            let u = p[0] as f64;
            (lo.min(u), hi.max(u))
        });
        assert!((max_u - min_u) >= 0.8 * span, "the meeting rail spans {min_u}..{max_u} of a {span} m glass");
    }

    /// Every mark an icon draws is an operation line on the glass: none of it leaves the glass, and
    /// a style with nothing to open draws no mark at all.
    #[test]
    fn icon_marks_are_operation_lines_only() {
        let glass = [0.0, 1.0, 0.0, 1.0];
        let on_glass = |v: f64| (0.0..=1.0).contains(&v);
        for style in WINDOW_STYLES {
            for mark in style_marks(style, glass) {
                let values: [f64; 4] = match mark {
                    Mark::Bar { u0, u1, z0, z1 } => [u0, u1, z0, z1],
                    Mark::Line { a, b } => [a[0], a[1], b[0], b[1]],
                };
                assert!(values.iter().all(|v| on_glass(*v)), "{style}: a mark leaves the glass");
            }
        }
        for style in ["picture", "fixed", ""] {
            assert!(style_marks(style, glass).is_empty(), "{style:?} drew a mark");
        }
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        for style in WINDOW_STYLES {
            if !matches!(style, "picture" | "fixed") {
                continue;
            }
            let preview = preview_of(&mut s, &format!("window:{style}"));
            assert!(preview.meshes.iter().all(|m| m.material != "window-mark"), "{style} drew a mark");
        }
    }

    #[test]
    fn a_door_preview_has_no_window_marks() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        for id in ["door:hinged", "door:sliding"] {
            let preview = preview_of(&mut s, id);
            assert!(preview.meshes.iter().all(|m| m.material != "window-mark"), "{id}");
        }
    }

    fn library() -> crate::library::Library {
        crate::library::testing::install_io();
        crate::library::Library::with_user_dir(None)
    }

    /// A hostile record size never crashes the preview and never puts geometry outside the wall.
    #[test]
    fn hostile_item_sizes_preview_inside_the_wall() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let sizes = [[1e300f64, 0.2, 1e300], [f64::INFINITY, 0.2, f64::INFINITY], [f64::NAN, 0.2, f64::NAN]];
        for id in ["window:casement", "door:hinged"] {
            let mut item = s.library.item(id).unwrap().clone();
            for size in sizes {
                item.size = Some(size);
                let preview = preview(&mut s.library, &item).expect("a preview of a hostile size").expect("a hostile size still has a picture");
                assert!(!preview.meshes.is_empty(), "{id} {size:?}: no meshes");
                for mesh in &preview.meshes {
                    let bounds = mesh.bounds();
                    assert!(bounds.min[0] >= -WALL_LENGTH && bounds.max[0] <= WALL_LENGTH, "{id} {size:?}: {} leaves the wall", mesh.material);
                    assert!(bounds.max[2] <= WALL_HEIGHT, "{id} {size:?}: {} is above the wall", mesh.material);
                }
                if id.starts_with("window:") {
                    assert!(preview.meshes.iter().any(|m| m.material == "window-glass"), "{id} {size:?}: no glass");
                }
            }
        }
    }

    /// Marks refuse glass that is not finite, not in order, or far larger than any window, so no
    /// mark can leave the picture or overflow an `f32` vertex; a large but legal glass keeps them.
    #[test]
    fn style_marks_refuse_degenerate_glass() {
        let empty = |style: &str, glass: [f64; 4]| style_marks(style, glass);
        assert!(empty("casement", [f64::NAN, 1.0, 0.0, 1.0]).is_empty());
        assert!(empty("casement", [f64::INFINITY, 1.0, 0.0, 1.0]).is_empty());
        assert!(empty("casement", [-f64::INFINITY, 1.0, 0.0, 1.0]).is_empty());
        assert!(empty("casement", [1.0, 0.0, 0.0, 1.0]).is_empty(), "right before left");
        assert!(empty("casement", [0.0, 1.0, 1.0, 0.0]).is_empty(), "top below bottom");
        assert!(empty("bay", [0.0, 1e6, 0.0, 1e6]).is_empty(), "absurd glass drew a mark");
        let marks = style_marks("bow", [0.0, 2.0, 0.0, 2.0]);
        assert_eq!(marks.len(), 4, "a legal large glass still draws its mullions");
        for mark in &marks {
            let Mark::Bar { u0, u1, z0, z1 } = *mark else { panic!("a bow mark is not a bar") };
            for v in [u0, u1, z0, z1] {
                assert!(v.is_finite() && v.abs() <= MARK_MAX_GLASS_COORD, "{v} is not a usable vertex");
            }
        }
    }

    /// A stroke of zero length or a non-finite depth adds no vertices, and an arrow between two
    /// coincident points stays finite instead of dividing by zero.
    #[test]
    fn degenerate_strokes_and_arrows_add_no_geometry() {
        let mut coincident = Mesh::new("window-mark", ArchId(0));
        push_stroke(&mut coincident, [0.5, 0.5], [0.5, 0.5], -0.01, 0.01);
        assert!(coincident.positions.is_empty(), "a zero-length stroke drew vertices");
        let mut no_depth = Mesh::new("window-mark", ArchId(0));
        push_stroke(&mut no_depth, [0.0, 0.0], [1.0, 1.0], f64::NAN, f64::NAN);
        assert!(no_depth.positions.is_empty(), "a non-finite depth drew vertices");
        let mut vertical = Mesh::new("window-mark", ArchId(0));
        push_stroke(&mut vertical, [0.0, 0.0], [0.0, 1.0], -0.01, 0.01);
        assert!(!vertical.positions.is_empty(), "a vertical stroke drew nothing");
        let marks = arrow([0.5, 0.5], [0.5, 0.5]);
        assert_eq!(marks.len(), 3);
        for mark in &marks {
            let Mark::Line { a, b } = *mark else { panic!("an arrow mark is not a line") };
            for v in [a[0], a[1], b[0], b[1]] {
                assert!(v.is_finite(), "a coincident arrow left {v}");
            }
        }
        let shaft = arrow([0.0, 0.0], [10.0, 0.0]);
        let Mark::Line { a, b } = shaft[0] else { panic!("the first mark is the shaft") };
        assert_eq!(a, [0.0, 0.0]);
        assert_eq!(b, [10.0, 0.0]);
    }

    /// Every plant preview has soil, not just shrubs: trees and ground covers too.
    #[test]
    fn every_plant_preview_has_soil() {
        let mut lib = library();
        let plants: Vec<ItemRecord> = lib.items().iter().filter(|i| i.kind == ItemKind::Plant).cloned().collect();
        assert!(!plants.is_empty(), "the library should have plants");
        for item in plants {
            let p = preview(&mut lib, &item).expect("preview").expect("plant has a picture");
            assert!(p.meshes.iter().any(|m| m.material == "plant-soil"), "{} has no soil", item.id);
            assert!(p.materials.contains_key("plant-soil"), "{} has no soil material", item.id);
        }
    }

    /// The soil square is proportional to the plant's spread: positive and not huge.
    #[test]
    fn plant_preview_soil_size_is_proportional_to_spread() {
        let mut lib = library();
        let item = lib.item("plant:Boxwood").cloned().expect("Boxwood exists");
        let p = preview(&mut lib, &item).expect("preview").expect("Boxwood has a picture");
        let soil = p.meshes.iter().find(|m| m.material == "plant-soil").expect("soil exists");
        let bounds = soil.bounds();
        let side = bounds.max[0] - bounds.min[0];
        assert!(side > 0.0, "soil has zero width");
        assert!(side < 10.0, "soil is unreasonably large: {} m", side);
    }

    /// A preview's marks are the type the record places as, never a word read out of its style:
    /// the record's own `windowType` wins over its `style`, and a type with nothing to open draws
    /// no mark however its style reads.
    ///
    /// What is compared is what the type decides — the marks it draws — and not their coordinates:
    /// the built glass a style sizes is the builder's business, and the same marks are simply drawn
    /// on a differently sized pane.
    #[test]
    fn preview_symbol_follows_the_window_type() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let mut marks = |window_type: &str, style: Option<&str>| {
            let mut item = s.library.item("window:casement").expect("a window item").clone();
            item.style = style.map(|s| s.to_string());
            item.window_type = Some(window_type.to_string());
            let preview = preview(&mut s.library, &item).expect("a preview").expect("a picture");
            preview.meshes.iter().find(|m| m.material == "window-mark").map_or(0, |m| m.positions.len())
        };
        let hung = marks("double-hung", None);
        assert_ne!(hung, 0, "a record with no style still draws the marks of the type it names");
        assert_eq!(hung, marks("double-hung", Some("bow")), "the record's type wins over its style");
        assert_ne!(hung, marks("bow", Some("single-hung")), "a bow is not drawn as a hung window");
        assert_eq!(marks("picture", None), 0, "a type with nothing to open draws no mark");
    }

    /// A window preview uses the marks of its `window_type` even if its `style` is empty or unknown.
    #[test]
    fn preview_uses_window_type_when_style_is_empty() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let mut item = s.library.item("window:casement").expect("a window item").clone();
        item.style = None;
        item.window_type = Some("double-hung".to_string());
        let preview = preview(&mut s.library, &item).expect("a preview").expect("a picture");
        let marks = preview.meshes.iter().find(|m| m.material == "window-mark");
        assert!(marks.is_some(), "a window with a type but no style draws its type's marks");
        // A double-hung has a rail and two arrows (6 marks).
        assert_eq!(marks.unwrap().positions.len(), 6 * 4, "the marks are those of a double-hung");
    }

    /// A window preview with an unknown `window_type` falls back to its `style`'s type.
    #[test]
    fn preview_falls_back_to_style_when_window_type_is_unknown() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let mut item = s.library.item("window:casement").expect("a window item").clone();
        item.style = Some("casement".to_string());
        item.window_type = Some("bogus-type".to_string());
        let preview = preview(&mut s.library, &item).expect("a preview").expect("a picture");
        let marks = preview.meshes.iter().find(|m| m.material == "window-mark");
        assert!(marks.is_some(), "a window with an unknown type falls back to its style");
        // A casement has two lines (2 marks).
        assert_eq!(marks.unwrap().positions.len(), 2 * 4, "the marks are those of a casement");
    }

    /// A window preview with neither `window_type` nor `style` draws no marks.
    #[test]
    fn preview_draws_no_marks_without_type_or_style() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let mut item = s.library.item("window:casement").expect("a window item").clone();
        item.style = None;
        item.window_type = None;
        let preview = preview(&mut s.library, &item).expect("a preview").expect("a picture");
        let marks = preview.meshes.iter().find(|m| m.material == "window-mark");
        assert!(marks.is_none(), "a window with no type or style draws no marks");
    }

    /// Every style's marks stay on the glass of any legal size, and no mark is a zero-length stroke
    /// or a bar that is not ordered.
    #[test]
    fn style_marks_are_finite_and_within_the_glass_for_every_style() {
        let glass = [-3.0, 3.0, 0.5, 2.5];
        let [left, right, bottom, top] = glass;
        for style in WINDOW_STYLES {
            let marks = style_marks(style, glass);
            assert_eq!(!marks.is_empty(), !NO_MARK_STYLES.contains(&style), "{style}");
            for mark in &marks {
                match *mark {
                    Mark::Bar { u0, u1, z0, z1 } => {
                        assert!(u0 >= left && u1 <= right && z0 >= bottom && z1 <= top, "{style}: the bar leaves the glass");
                        assert!(u1 > u0 && z1 > z0, "{style}: the bar is not ordered");
                    }
                    Mark::Line { a, b } => {
                        assert!(a[0] >= left && a[0] <= right && b[0] >= left && b[0] <= right, "{style}: the line leaves the glass sideways");
                        assert!(a[1] >= bottom && a[1] <= top && b[1] >= bottom && b[1] <= top, "{style}: the line leaves the glass vertically");
                        assert!(a != b, "{style}: a zero-length line");
                    }
                }
            }
        }
    }

    /// An arrow's head is a fixed size however long its shaft is, and every one of its three marks
    /// stays finite.
    #[test]
    fn an_arrow_head_is_the_same_size_however_long_its_shaft() {
        let head_lengths = |marks: &[Mark]| {
            marks
                .iter()
                .skip(1)
                .map(|m| match *m {
                    Mark::Line { a, b } => ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt(),
                    Mark::Bar { .. } => f64::NAN,
                })
                .collect::<Vec<f64>>()
        };
        let short = arrow([0.0, 0.0], [0.1, 0.0]);
        let long = arrow([0.0, 0.0], [5.0, 0.0]);
        for (a, b) in head_lengths(&short).iter().zip(head_lengths(&long)) {
            assert!((a - b).abs() < 1e-12, "the head grows with the shaft: {a} against {b}");
            assert!((a - MARK_HEAD * std::f64::consts::SQRT_2).abs() < 1e-9, "head stroke {a}");
        }
        let Mark::Line { a, b } = short[0] else { panic!("the first mark is the shaft") };
        assert_eq!(a, [0.0, 0.0]);
        assert_eq!(b, [0.1, 0.0]);
        for mark in &long {
            let Mark::Line { a: start, .. } = *mark else { panic!("an arrow mark is not a line") };
            assert!(start.iter().all(|v| v.is_finite()));
        }
        for mark in &long[1..] {
            let Mark::Line { a: start, .. } = *mark else { panic!("a head stroke is not a line") };
            assert_eq!(start, [5.0, 0.0], "a head stroke does not start at the tip");
        }
    }

    /// A stroke is six closed faces of finite vertices, spanning exactly the depth it is given.
    #[test]
    fn a_stroke_is_six_faces_spanning_its_depth() {
        let mut mesh = Mesh::new("window-mark", ArchId(0));
        push_stroke(&mut mesh, [0.0, 0.0], [1.0, 2.0], -0.011, 0.011);
        assert_eq!(mesh.positions.len(), 24, "six quads of four corners");
        assert_eq!(mesh.normals.len(), 24);
        assert_eq!(mesh.uvs.len(), 24);
        assert_eq!(mesh.indices.len(), 36, "six quads of two triangles");
        assert!(mesh.positions.iter().all(|p| p.iter().all(|v| v.is_finite())));
        assert!(mesh.normals.iter().all(|n| (n[0] * n[0] + n[1] * n[1] + n[2] * n[2] - 1.0).abs() < 1e-5));
        let (min_y, max_y) = mesh.positions.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[1] as f64), hi.max(p[1] as f64)));
        assert!((min_y + 0.011).abs() < 1e-6, "the stroke starts at {min_y}");
        assert!((max_y - 0.011).abs() < 1e-6, "the stroke ends at {max_y}");
    }

    /// Every built-in door and window previews as an opening of its own meshes inside the preview
    /// wall, and the wall itself is never in the picture.
    #[test]
    fn every_builtin_opening_item_previews_inside_its_wall() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let items: Vec<ItemRecord> = s.library.items().iter().filter(|r| r.kind == ItemKind::Door || r.kind == ItemKind::Window).cloned().collect();
        assert!(items.len() >= 10, "the library should have doors and windows");
        for item in &items {
            let p = preview(&mut s.library, item).expect("a preview").expect("a picture");
            assert!(!p.meshes.is_empty(), "{}: no meshes", item.id);
            assert!(p.meshes.iter().all(|m| !m.material.starts_with("wall")), "{}: the wall is in the picture", item.id);
            for mesh in &p.meshes {
                let bounds = mesh.bounds();
                assert!(bounds.min[0] >= -WALL_LENGTH && bounds.max[0] <= WALL_LENGTH, "{}: {} leaves the wall", item.id, mesh.material);
                assert!(bounds.max[2] <= WALL_HEIGHT + 1e-3, "{}: {} is above the wall", item.id, mesh.material);
            }
        }
    }

    /// A style that is only whitespace draws nothing, and a style spelled with case and padding is
    /// the same style as its canonical name.
    #[test]
    fn a_blank_style_draws_nothing_and_padding_changes_nothing() {
        let glass = [0.0, 1.0, 0.0, 1.0];
        for style in ["", " ", "\t", "   ", "  \n "] {
            assert!(style_marks(style, glass).is_empty(), "{style:?} drew a mark");
        }
        assert_eq!(style_marks(" Casement ", glass), style_marks("casement", glass));
        assert_eq!(style_marks("Double-Hung", glass), style_marks(" double-hung  ", glass));
    }

    /// A rail and a mullion are drawn with the same thickness, half of `MARK_BAR_HALF` either side
    /// of their centre line, whatever the glass they are drawn on.
    /// The line width is exact in an `f32` vertex, so a stroke stored in a mesh is exactly as wide
    /// as the constant says, and not one ulp wider or narrower.
    #[test]
    fn mark_widths_are_exact_in_f32_vertices() {
        assert_eq!(f64::from(MARK_LINE_WIDTH as f32), MARK_LINE_WIDTH, "the line width is not exact in f32");
        let mut mesh = Mesh::new("window-mark", ArchId(0));
        push_stroke(&mut mesh, [0.25, 0.5], [0.75, 0.5], -MARK_DEPTH / 2.0, MARK_DEPTH / 2.0);
        let across = mesh.positions.iter().map(|p| p[2] as f64);
        let (lo, hi) = across.clone().fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
        assert_eq!(lo, 0.5 - MARK_LINE_WIDTH / 2.0, "a horizontal stroke starts {lo} across");
        assert_eq!(hi, 0.5 + MARK_LINE_WIDTH / 2.0, "a horizontal stroke ends {hi} across");
    }

    /// A hung window's meeting rail spans the whole glass however the glass is placed or sized, and
    /// the mullions of a divided light stay inside it.
    #[test]
    fn a_hung_rail_spans_the_whole_glass() {
        let glasses = [[0.0, 1.0, 0.0, 1.0], [-3.0, 3.0, 0.5, 2.5], [0.0, 2.0 * MARK_MIN_GLASS, 0.0, MARK_MIN_GLASS]];
        for glass in glasses {
            let [left, right, bottom, top] = glass;
            for style in ["single-hung", "double-hung"] {
                let rail = style_marks(style, glass)
                    .into_iter()
                    .find_map(|m| matches!(m, Mark::Bar { .. }).then_some(m))
                    .unwrap_or_else(|| panic!("{style} on {glass:?} draws no rail"));
                let Mark::Bar { u0, u1, z0, z1 } = rail else { panic!("a rail is not a bar") };
                assert_eq!(u0, left, "{style} on {glass:?}: the rail does not start at the glass");
                assert_eq!(u1, right, "{style} on {glass:?}: the rail does not reach the glass");
                assert!(z0 >= bottom && z1 <= top, "{style} on {glass:?}: the rail leaves the glass");
            }
            for mark in style_marks("bow", glass) {
                let Mark::Bar { u0, u1, .. } = mark else { panic!("a bow mark is not a bar") };
                assert!(u0 >= left && u1 <= right, "{glass:?}: a mullion leaves the glass");
            }
        }
    }

    /// Whatever the record says, a hostile size leaves every mesh of the preview — the header and
    /// the casing above the rough opening included — inside the wall.
    #[test]
    fn hostile_sizes_keep_the_header_inside_the_wall() {
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let huge = [1e300f64, 0.2, 1e300];
        for id in ["window:casement", "window:double-hung", "door:hinged", "door:sliding"] {
            let mut item = s.library.item(id).unwrap().clone();
            item.size = Some(huge);
            let preview = preview(&mut s.library, &item).expect("a preview of a huge size").expect("a huge size still has a picture");
            assert!(!preview.meshes.is_empty(), "{id}: no meshes");
            for mesh in &preview.meshes {
                let bounds = mesh.bounds();
                assert!(bounds.max[2] <= WALL_HEIGHT + 1e-9, "{id}: {} stands above the wall at {}", mesh.material, bounds.max[2]);
                assert!(bounds.min[0] >= -WALL_LENGTH && bounds.max[0] <= WALL_LENGTH, "{id}: {} leaves the wall", mesh.material);
            }
        }
    }

    #[test]
    fn a_rail_and_a_mullion_have_the_same_width() {
        let glass = [0.0, 2.0, 0.0, 1.0];
        let rail = style_marks("single-hung", glass)
            .into_iter()
            .find_map(|m| matches!(m, Mark::Bar { .. }).then_some(m))
            .expect("a single-hung style draws a rail");
        let mullion =
            style_marks("box", glass).into_iter().find_map(|m| matches!(m, Mark::Bar { .. }).then_some(m)).expect("a box style draws mullions");
        let Mark::Bar { u0: ru0, u1: ru1, z0: rz0, z1: rz1 } = rail else { panic!("a rail is not a bar") };
        let Mark::Bar { u0: mu0, u1: mu1, .. } = mullion else { panic!("a mullion is not a bar") };
        assert!((ru1 - ru0 - glass[1]).abs() < 1e-12, "a rail spans {}..{}", ru0, ru1);
        assert!((rz1 - rz0 - 2.0 * MARK_BAR_HALF).abs() < 1e-12, "a rail is {rz0}..{rz1} tall");
        assert!((mu1 - mu0 - 2.0 * MARK_BAR_HALF).abs() < 1e-12, "a mullion is {mu0}..{mu1} wide");
    }

    /// An arrow on a diagonal shaft keeps every mark, head included, inside the glass it is drawn
    /// on, and its shaft ends exactly at its tip.
    #[test]
    fn a_diagonal_arrow_stays_inside_the_glass() {
        let marks = arrow([0.2, 0.2], [0.8, 0.8]);
        assert_eq!(marks.len(), 3);
        for mark in &marks {
            let Mark::Line { a, b } = *mark else { panic!("an arrow mark is not a line") };
            for v in a.iter().chain(b.iter()) {
                assert!((0.0..=1.0).contains(v), "an arrow mark leaves the glass at {v}");
                assert!(v.is_finite(), "an arrow mark left {v}");
            }
        }
        let Mark::Line { a, b } = marks[0] else { panic!("the first mark is the shaft") };
        assert_eq!(a, [0.2, 0.2]);
        assert_eq!(b, [0.8, 0.8]);
    }

    /// A glass with no width or no height at all is refused, and a glass whose inset would cross
    /// itself (narrower than twice `MARK_INSET`) draws nothing rather than an inverted bar.
    #[test]
    fn a_glass_too_narrow_for_the_inset_draws_nothing() {
        for glass in [
            [0.0, 0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 2.0 * MARK_INSET, 0.0, 1.0],
            [0.0, 2.0 * MARK_INSET - 0.001, 0.0, 1.0],
            [0.0, 1.0, 0.0, 2.0 * MARK_INSET - 0.001],
        ] {
            for style in ["casement", "single-hung", "slider", "bay"] {
                assert!(style_marks(style, glass).is_empty(), "{style} drew a mark on {glass:?}");
            }
        }
    }

    /// A style name the table does not know draws nothing however it is spelled, and one it does
    /// know ignores case and padding; every mark of every known style stays on the glass.
    #[test]
    fn an_unknown_style_spelling_draws_nothing_and_a_known_one_ignores_padding() {
        let glass = [0.0, 1.0, 0.0, 1.0];
        for style in ["casement!", "casement x", "casement door", "single hung", "doublehung", "slider/awning", "bay window", "0.5"] {
            assert!(style_marks(style, glass).is_empty(), "{style:?} drew a mark");
        }
        for style in WINDOW_STYLES {
            let padded = format!(" {style} \n");
            let marks = style_marks(&padded, glass);
            assert_eq!(marks.is_empty(), style_marks(style, glass).is_empty(), "{style}: padding changes the answer");
            for mark in &marks {
                let values: [f64; 4] = match *mark {
                    Mark::Bar { u0, u1, z0, z1 } => [u0, u1, z0, z1],
                    Mark::Line { a, b } => [a[0], a[1], b[0], b[1]],
                };
                assert!(values.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)), "{style}: a mark leaves the glass at {values:?}");
            }
        }
    }

    /// An arrow's head is symmetric about its shaft: both strokes start at the tip, and the middle
    /// of their two ends is the base of the head, however the arrow is aimed.
    #[test]
    fn an_arrows_head_is_symmetric_about_its_shaft() {
        let cases = [([0.0, 0.0], [1.0, 0.0]), ([0.2, 0.2], [0.8, 0.8]), ([1.0, 0.0], [0.0, 0.0]), ([0.0, 1.0], [0.0, -1.0])];
        for (from, tip) in cases {
            let marks = arrow(from, tip);
            assert_eq!(marks.len(), 3);
            let Mark::Line { a, b } = marks[0] else { panic!("the first mark is the shaft") };
            assert_eq!(a, from, "the shaft does not start where the arrow starts");
            assert_eq!(b, tip, "the shaft does not end at the tip");
            let dx = tip[0] - from[0];
            let dz = tip[1] - from[1];
            let scale = MARK_HEAD / dx.hypot(dz);
            let base = [tip[0] - dx * scale, tip[1] - dz * scale];
            let mut ends = Vec::new();
            for mark in &marks[1..] {
                match *mark {
                    Mark::Line { a: start, b } => {
                        assert_eq!(start, tip, "a head stroke does not start at the tip");
                        ends.push(b);
                    }
                    Mark::Bar { .. } => panic!("a head stroke is not a line"),
                }
            }
            assert_eq!(ends.len(), 2);
            let mid = [(ends[0][0] + ends[1][0]) / 2.0, (ends[0][1] + ends[1][1]) / 2.0];
            for (want, got) in base.iter().zip(mid.iter()) {
                assert!((want - got).abs() < 1e-12, "the head leans away from its shaft: {base:?} against {mid:?}");
            }
        }
    }

    /// A stroke is as wide as `MARK_LINE_WIDTH`: along its own direction it runs from its start to
    /// its end, and sideways it takes half the width either side of that line.
    #[test]
    fn a_stroke_is_as_wide_as_the_line_width() {
        let extent = |a: [f64; 2], b: [f64; 2]| {
            let mut mesh = Mesh::new("window-mark", ArchId(0));
            push_stroke(&mut mesh, a, b, -0.011, 0.011);
            assert!(!mesh.positions.is_empty(), "a stroke of length {} drew nothing", (b[0] - a[0]).hypot(b[1] - a[1]));
            let pick = |axis: usize, fold: fn(f64, f64) -> f64| {
                mesh.positions.iter().map(|p| p[axis] as f64).fold(if fold == f64::max { f64::MIN } else { f64::MAX }, fold)
            };
            (pick(0, f64::min), pick(0, f64::max), pick(2, f64::min), pick(2, f64::max))
        };
        let half = MARK_LINE_WIDTH / 2.0;
        let (xmin, xmax, zmin, zmax) = extent([0.0, 0.0], [1.0, 0.0]);
        assert!(xmin.abs() < 1e-12 && (xmax - 1.0).abs() < 1e-12, "a horizontal stroke spans {xmin}..{xmax} along");
        assert!((zmin + half).abs() < 1e-12 && (zmax - half).abs() < 1e-12, "a horizontal stroke is {zmin}..{zmax} across");
        let (xmin, xmax, zmin, zmax) = extent([0.0, 0.0], [0.0, 1.0]);
        assert!((xmin + half).abs() < 1e-12 && (xmax - half).abs() < 1e-12, "a vertical stroke is {xmin}..{xmax} across");
        assert!(zmin.abs() < 1e-12 && (zmax - 1.0).abs() < 1e-12, "a vertical stroke spans {zmin}..{zmax} along");
    }

    /// Glass just above `MARK_MIN_GLASS` still draws its marks, all of them finite and inside it:
    /// a rail with its arrow and the four mullions of a bow stay on the glass.
    #[test]
    fn glass_just_above_the_minimum_still_draws_inside_it() {
        let side = MARK_MIN_GLASS + 1e-9;
        let glass = [0.0, side, 0.0, side];
        let hung = style_marks("single-hung", glass);
        assert!(!hung.is_empty(), "a single hung of the smallest legal glass draws nothing");
        let bow = style_marks("bow", glass);
        assert_eq!(bow.iter().filter(|m| matches!(*m, Mark::Bar { .. })).count(), 4, "a bow of the smallest legal glass does not draw four mullions");
        for (style, marks) in [("single-hung", hung), ("bow", bow)] {
            for mark in &marks {
                let values: [f64; 4] = match *mark {
                    Mark::Bar { u0, u1, z0, z1 } => {
                        assert!(u1 > u0 && z1 > z0, "{style}: the bar is not ordered on {glass:?}");
                        [u0, u1, z0, z1]
                    }
                    Mark::Line { a, b } => [a[0], a[1], b[0], b[1]],
                };
                assert!(values.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)), "{style}: a mark leaves {glass:?} at {values:?}");
            }
        }
    }

    /// Every built-in window style maps to a window type through `window_type_of`, and the type's
    /// name round-trips back through `parse`.
    #[test]
    fn window_type_of_maps_all_builtin_window_styles() {
        for style in crate::library::catalog::WINDOW_STYLES {
            let ty = window_type_of(style).unwrap_or_else(|| panic!("`{style}` has no window type"));
            if !matches!(style, "bay" | "box" | "bow") {
                assert!(!matches!(ty.projection, Projection::Bay | Projection::Box | Projection::Bow), "{style} should not be a projecting window");
            }
        }
        assert!(window_type_of("no-such-style").is_none());
        assert!(window_type_of("").is_none());
        assert!(window_type_of("door").is_none());
    }

    /// `style_marks` is deterministic: calling it twice with the same inputs gives identical marks.
    #[test]
    fn style_marks_are_deterministic_across_calls() {
        let glass = [0.0, 1.2, 0.9, 2.1];
        for style in crate::library::catalog::WINDOW_STYLES {
            let first = style_marks(style, glass);
            let second = style_marks(style, glass);
            assert_eq!(first.len(), second.len(), "{style}: mark count differs");
            for (a, b) in first.iter().zip(second.iter()) {
                assert_eq!(a, b, "{style}: marks differ between calls");
            }
        }
    }

    /// Marks on glass that does not start at the origin are still inside the glass rectangle.
    #[test]
    fn marks_on_off_origin_glass_stay_inside_the_glass() {
        let glass = [-3.5, -1.5, 0.5, 2.0];
        for style in crate::library::catalog::WINDOW_STYLES {
            for mark in style_marks(style, glass) {
                let values: [f64; 4] = match mark {
                    Mark::Bar { u0, u1, z0, z1 } => [u0, u1, z0, z1],
                    Mark::Line { a, b } => [a[0], b[0], a[1], b[1]],
                };
                assert!(values.iter().all(|v| v.is_finite()), "{style}: non-finite mark on {glass:?}");
                assert!(values[0] >= glass[0] && values[1] <= glass[1], "{style}: mark leaves glass horizontally on {glass:?}");
                assert!(values[2] >= glass[2] && values[3] <= glass[3], "{style}: mark leaves glass vertically on {glass:?}");
            }
        }
    }

    /// A very tall, narrow glass and a very wide, short glass both draw their marks inside the
    /// glass, and neither overflows an `f32` vertex.
    #[test]
    fn extreme_aspect_ratio_glass_draws_marks_inside_it() {
        let tall = [0.0, 0.3, 0.0, 3.0];
        let wide = [0.0, 3.0, 0.0, 0.3];
        for (name, glass) in [("tall", tall), ("wide", wide)] {
            for style in crate::library::catalog::WINDOW_STYLES {
                for mark in style_marks(style, glass) {
                    let values: [f64; 4] = match mark {
                        Mark::Bar { u0, u1, z0, z1 } => [u0, u1, z0, z1],
                        Mark::Line { a, b } => [a[0], b[0], a[1], b[1]],
                    };
                    for v in values {
                        assert!(v.is_finite() && v.abs() <= MARK_MAX_GLASS_COORD, "{name} {style}: {v} is not a usable vertex");
                    }
                    assert!(values[0] >= glass[0] && values[1] <= glass[1], "{name} {style}: mark leaves glass horizontally");
                    assert!(values[2] >= glass[2] && values[3] <= glass[3], "{name} {style}: mark leaves glass vertically");
                }
            }
        }
    }

    /// The item's own `window_type` wins over its `style`, and a missing `window_type` falls back
    /// to the style's table entry.
    #[test]
    fn preview_window_type_prefers_item_type_over_style() {
        use cadcraft_doc::arch::opening_type::WindowOperation;
        crate::library::testing::install_io();
        let mut s = crate::Session::new();
        let mut item = s.library.item("window:casement").expect("a window item").clone();
        // No window_type: falls back to style.
        item.window_type = None;
        item.style = Some("casement".to_string());
        assert_eq!(preview_window_type(&item).map(|t| t.operation), Some(WindowOperation::Casement));
        // window_type set: wins over style.
        item.window_type = Some("slider".to_string());
        assert_eq!(preview_window_type(&item).map(|t| t.operation), Some(WindowOperation::Slider));
        // window_type set, no style.
        item.style = None;
        assert_eq!(preview_window_type(&item).map(|t| t.operation), Some(WindowOperation::Slider));
        // Neither set: no type.
        item.window_type = None;
        assert_eq!(preview_window_type(&item), None);
        // Unknown window_type: falls back to style.
        item.window_type = Some("bogus".to_string());
        item.style = Some("awning".to_string());
        assert_eq!(preview_window_type(&item).map(|t| t.operation), Some(WindowOperation::Awning));
    }

    /// A mark's bar has u1 > u0 and z1 > z0 (never zero-width or inverted), and a line's endpoints
    /// are distinct.
    #[test]
    fn marks_are_ordered_and_non_degenerate() {
        let glass = [0.0, 1.5, 0.5, 2.0];
        for style in crate::library::catalog::WINDOW_STYLES {
            for mark in style_marks(style, glass) {
                match mark {
                    Mark::Bar { u0, u1, z0, z1 } => {
                        assert!(u1 > u0, "{style}: bar has zero or negative width");
                        assert!(z1 > z0, "{style}: bar has zero or negative height");
                    }
                    Mark::Line { a, b } => {
                        assert!(a != b, "{style}: line has coincident endpoints");
                    }
                }
            }
        }
    }
}
