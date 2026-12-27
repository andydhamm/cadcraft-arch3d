//! `view3d.see`: whether a click at an object's projected place strikes it in the 3D panel's
//! current view. It only reads: no command, selection or camera change.

use cadcraft_arch3d::incremental::{ObjectKind, object_key};
use cadcraft_arch3d::lens::{LensView, project_point_lens};
use cadcraft_arch3d::mesh::Mesh;
use cadcraft_doc::arch::{LensProjection, Surface, tray_label};
use cadcraft_doc::{ArchId, ArchModel};
use cadcraft_geom::{Vec2, point_in_polygon};
use serde_json::{Value, json};

use crate::CadApp;
use crate::pane3d::{Click, surface_of};

/// How many of the largest triangles are tried after the area-weighted centroid.
const LARGEST: usize = 16;
/// Pick pixels per point. Fine enough that rounding the picture size does not move the ray.
const SCALE: f32 = 16.0;
/// How close the area-weighted centroid must be to a triangle to count as lying on it.
const ON_TRIANGLE: f64 = 1e-6;

/// What the caller asked about.
enum Target {
    /// A surface key, `wall/w0/right`.
    Surface(Surface),
    /// An object: every mesh of `kind`, of the one `id` or (for the terrain `t0`) of any.
    Object { kind: Option<ObjectKind>, id: Option<ArchId> },
    /// A tray (`tr0`). It has no mesh of its own: it is the part of its room's ceiling (`ceiling`)
    /// that lies inside its outline.
    Tray { ceiling: Surface, outline: Vec<Vec2> },
}

impl Target {
    /// The surface the target's triangles and strikes must belong to.
    fn surface(&self) -> Option<&Surface> {
        match self {
            Target::Surface(surface) | Target::Tray { ceiling: surface, .. } => Some(surface),
            Target::Object { .. } => None,
        }
    }

    /// Whether a plan point lies where the target is: inside a tray's outline; anywhere for the rest.
    fn covers(&self, x: f64, y: f64) -> bool {
        match self {
            Target::Tray { outline, .. } => point_in_polygon(outline, Vec2::new(x, y)),
            _ => true,
        }
    }
}

/// One triangle of the target.
struct Triangle {
    corners: [[f64; 3]; 3],
    area: f64,
}

/// Whether `target` (a surface key or an arch object id) is what a click strikes at its own
/// projected centre in the 3D panel: `{"visible", "at", "struck", "target"}`.
///
/// # Errors
/// No drawing, the 3D panel is closed or has no scene, or the target is unknown or malformed.
pub fn see(app: &CadApp, target: &str) -> Result<Value, String> {
    let model = &app.session.state().map_err(|_| "no drawing is open".to_owned())?.doc.arch;
    if !app.view3d_open() {
        return Err("the 3D panel is closed".to_owned());
    }
    let pane = &app.pane3d;
    let (Some(scene), Some(rect)) = (pane.scene(), pane.picture_rect()) else {
        return Err("the 3D panel has no scene".to_owned());
    };
    let wanted = parse_target(model, target)?;
    let reply =
        |visible: bool, at: Option<[f32; 2]>, struck: Option<String>| json!({"visible": visible, "at": at, "struck": struck, "target": target});

    let size = ((rect.width() * SCALE).round(), (rect.height() * SCALE).round());
    if !(size.0.is_finite() && size.1.is_finite() && size.0 >= 1.0 && size.1 >= 1.0 && rect.min.x.is_finite() && rect.min.y.is_finite()) {
        return Ok(reply(false, None, None));
    }
    let size = (size.0 as u32, size.1 as u32);

    // The projection that matches the pane's pick ray, lens included.
    let camera = pane.camera();
    let saved = model.active_camera.as_deref().and_then(|n| model.camera_by_name(n));
    let lens = cadcraft_engine::effective_look(model, saved).lens;
    let view =
        LensView { panini: lens.projection == LensProjection::Panini, compression: lens.compression, shift: lens.shift, ..LensView::default() };

    let mut first: Option<([f32; 2], Option<String>)> = None;
    for point in candidates(triangles(model, &scene.meshes, &wanted)) {
        let Some(pixel) = project_point_lens(&camera, &view, size, point) else { continue };
        if !(pixel[0] >= 0.0 && pixel[0] <= size.0 as f32 && pixel[1] >= 0.0 && pixel[1] <= size.1 as f32) {
            continue;
        }
        let at = [rect.min.x + pixel[0] / SCALE, rect.min.y + pixel[1] / SCALE];
        let click = pane.click_at(size, pixel);
        if click.as_ref().is_some_and(|c| strikes(model, c, &wanted)) {
            return Ok(reply(true, Some(at), Some(target.to_owned())));
        }
        if first.is_none() {
            first = Some((at, click.map(|c| struck_name(model, &c, &wanted))));
        }
    }
    let (at, struck) = first.map_or((None, None), |(at, struck)| (Some(at), struck));
    Ok(reply(false, at, struck))
}

/// Read `target`, and check that the model holds what it names.
fn parse_target(model: &ArchModel, target: &str) -> Result<Target, String> {
    let unknown = || format!("unknown target `{}`", target.chars().take(64).collect::<String>());
    if target.contains('/') {
        let surface = Surface::parse(target).ok_or_else(unknown)?;
        let found = match &surface {
            Surface::WallSide { wall, .. } => exists(model, ObjectKind::Wall, *wall),
            Surface::RoomFloor(r) | Surface::RoomCeiling(r) | Surface::RoomMolding { room: r, .. } => exists(model, ObjectKind::Room, *r),
            Surface::MoldingLine(l) => exists(model, ObjectKind::MoldingLine, *l),
            Surface::Casing(o) | Surface::Opening { opening: o, .. } => exists(model, ObjectKind::Opening, *o),
            Surface::Roof(r) | Surface::RoofPart { roof: r, .. } => exists(model, ObjectKind::Roof, *r),
            Surface::Cabinet { cabinet, .. } => exists(model, ObjectKind::Cabinet, *cabinet),
            Surface::Fixture(f) => exists(model, ObjectKind::Fixture, *f),
            Surface::Furnishing { furnishing, .. } => exists(model, ObjectKind::Furnishing, *furnishing),
            Surface::Countertop(c) => exists(model, ObjectKind::Countertop, *c),
            Surface::Backsplash(b) => exists(model, ObjectKind::Backsplash, *b),
            Surface::Electrical(e) => exists(model, ObjectKind::Electrical, *e),
            Surface::Terrain => model.terrain.is_some(),
            Surface::Path(id) => cadcraft_arch::paint::path_material(model, *id).is_some(),
        };
        return found.then_some(Target::Surface(surface)).ok_or_else(unknown);
    }
    let label = target.trim().to_ascii_lowercase();
    if label == "t0" && model.terrain.is_some() {
        return Ok(Target::Object { kind: Some(ObjectKind::Terrain), id: None });
    }
    let digits = label.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let id = ArchId(digits.parse().map_err(|_| unknown())?);
    // A tray has no mesh of its own: it is seen where its room's ceiling, inside its outline, is.
    if label == tray_label(id)
        && let Some(tray) = model.trays.iter().find(|t| t.id == id)
    {
        let outline = cadcraft_arch::ceiling::tray::outline(model, tray).map_err(|e| format!("{target} cannot be seen: {e}"))?;
        return Ok(Target::Tray { ceiling: Surface::RoomCeiling(tray.room), outline });
    }
    use ObjectKind as K;
    [
        K::Wall,
        K::Opening,
        K::Room,
        K::Roof,
        K::Stair,
        K::Railing,
        K::Terrain,
        K::Path,
        K::Plant,
        K::Light,
        K::Cabinet,
        K::Fixture,
        K::Furnishing,
        K::Electrical,
        K::Soffit,
        K::Foundation,
        K::Countertop,
        K::Backsplash,
        K::MoldingLine,
    ]
    .into_iter()
    .find(|kind| kind.label(id) == label && exists(model, *kind, id))
    .map(|kind| Target::Object { kind: Some(kind), id: Some(id) })
    .ok_or_else(unknown)
}

/// Whether the model holds the object `id` of `kind`.
fn exists(model: &ArchModel, kind: ObjectKind, id: ArchId) -> bool {
    use ObjectKind as K;
    match kind {
        K::Wall => model.walls.iter().any(|x| x.id == id),
        K::Opening => model.openings.iter().any(|x| x.id == id),
        K::Room => model.rooms.iter().any(|x| x.id == id),
        K::Roof => model.roofs.iter().any(|x| x.id == id),
        K::Stair => model.stairs.iter().any(|x| x.id == id),
        K::Railing => model.railings.iter().any(|x| x.id == id),
        K::Terrain => model.terrain.is_some(),
        K::Path => cadcraft_arch::paint::path_material(model, id.0).is_some(),
        K::Plant => model.plants.iter().any(|x| x.id == id),
        K::Light => model.lights.iter().any(|x| x.id == id),
        K::Cabinet => model.cabinets.iter().any(|x| x.id == id),
        K::Fixture => model.fixtures.iter().any(|x| x.id == id),
        K::Furnishing => model.furnishings.iter().any(|x| x.id == id),
        K::Electrical => model.electrical.iter().any(|x| x.id == id),
        K::Soffit => model.soffits.iter().any(|x| x.id == id),
        K::Foundation => model.foundations.iter().any(|x| x.id == id),
        K::Post => model.posts.iter().any(|x| x.id == id),
        K::Beam => model.beams.iter().any(|x| x.id == id),
        K::Dormer => model.dormers.iter().any(|x| x.id == id),
        K::Countertop => model.countertops.iter().any(|x| x.id == id),
        K::Backsplash => model.backsplashes.iter().any(|x| x.id == id),
        K::MoldingLine => model.molding_lines.iter().any(|x| x.id == id),
        K::Level => model.level(id.0).is_some(),
    }
}

/// The target's triangles in scene order; degenerate and non-finite ones are left out.
fn triangles(model: &ArchModel, meshes: &[Mesh], wanted: &Target) -> Vec<Triangle> {
    let mut out = Vec::new();
    for mesh in meshes {
        let key = object_key(mesh);
        if let Target::Object { kind, id } = wanted
            && !(*kind == Some(key.kind) && id.is_none_or(|id| id == key.id))
        {
            continue;
        }
        let part = cadcraft_arch3d::probe::pick_part(mesh);
        for t in mesh.indices.chunks_exact(3) {
            let at = |k: usize| t.get(k).and_then(|&i| mesh.positions.get(i as usize)).map(|p| p.map(f64::from));
            let (Some(a), Some(b), Some(c)) = (at(0), at(1), at(2)) else { continue };
            let n = cross(sub(b, a), sub(c, a));
            let area = dot(n, n).sqrt() * 0.5;
            if !(area.is_finite() && area > 1e-12) {
                continue;
            }
            if !wanted.covers((a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0) {
                continue;
            }
            if let Some(surface) = wanted.surface() {
                // The vertex normals face out of the solid; the winding is the fallback.
                let mut normal = [0.0; 3];
                for &i in t {
                    if let Some(v) = mesh.normals.get(i as usize) {
                        normal = [normal[0] + f64::from(v[0]), normal[1] + f64::from(v[1]), normal[2] + f64::from(v[2])];
                    }
                }
                let len = dot(normal, normal).sqrt();
                let normal = if len.is_finite() && len > 1e-9 { normal.map(|v| v / len) } else { n.map(|v| v / (2.0 * area)) };
                if surface_of(model, mesh.object, part, &mesh.material, normal).as_ref() != Some(surface) {
                    continue;
                }
                // A floor is the face walked on: its slab's edges show outside the house.
                if matches!(surface, Surface::RoomFloor(_)) && normal[2] <= 0.5 {
                    continue;
                }
            }
            out.push(Triangle { corners: [a, b, c], area });
        }
    }
    out
}

/// The points to try: the area-weighted centroid when it lies on a triangle, then the centroids
/// of the largest triangles, largest first.
fn candidates(mut triangles: Vec<Triangle>) -> Vec<[f64; 3]> {
    let centroid = |t: &Triangle| {
        let [a, b, c] = t.corners;
        [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0]
    };
    let mut sum = [0.0; 3];
    let mut total = 0.0;
    for t in &triangles {
        let c = centroid(t);
        sum = [sum[0] + c[0] * t.area, sum[1] + c[1] * t.area, sum[2] + c[2] * t.area];
        total += t.area;
    }
    let mut out = Vec::new();
    if total > 0.0 {
        let middle = sum.map(|v| v / total);
        if triangles.iter().any(|t| lies_on(middle, t)) {
            out.push(middle);
        }
    }
    // A stable sort: equal areas keep scene order.
    triangles.sort_by(|a, b| b.area.total_cmp(&a.area));
    out.extend(triangles.iter().take(LARGEST).map(centroid));
    out
}

/// Whether `p` is within [`ON_TRIANGLE`] of the triangle's plane and inside its edges.
fn lies_on(p: [f64; 3], t: &Triangle) -> bool {
    let [a, b, c] = t.corners;
    let (e1, e2, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let n = cross(e1, e2);
    let len = dot(n, n).sqrt();
    let (d11, d12, d22, d1p, d2p) = (dot(e1, e1), dot(e1, e2), dot(e2, e2), dot(e1, ap), dot(e2, ap));
    let den = d11 * d22 - d12 * d12;
    if !(len > 0.0 && den > 0.0) {
        return false;
    }
    let u = (d22 * d1p - d12 * d2p) / den;
    let w = (d11 * d2p - d12 * d1p) / den;
    dot(n, ap).abs() / len <= ON_TRIANGLE && u >= -ON_TRIANGLE && w >= -ON_TRIANGLE && u + w <= 1.0 + ON_TRIANGLE
}

/// Whether the click struck the target.
fn strikes(model: &ArchModel, click: &Click, wanted: &Target) -> bool {
    match wanted {
        Target::Surface(surface) | Target::Tray { ceiling: surface, .. } => {
            surface_of(model, click.object, &click.part, &click.material, click.normal).as_ref() == Some(surface)
                && wanted.covers(click.point.x, click.point.y)
        }
        Target::Object { kind, id } => *kind == Some(click.owner) && id.is_none_or(|id| id == click.object),
    }
}

/// What the click struck, in the target's own terms: a surface key for a surface or tray target
/// (when the struck face is a surface), else the object id.
fn struck_name(model: &ArchModel, click: &Click, wanted: &Target) -> String {
    let surface = wanted.surface().and_then(|_| surface_of(model, click.object, &click.part, &click.material, click.normal));
    surface.map_or_else(|| click.owner.label(click.object), |s| s.key())
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;

    /// Home Design with an 8 m square house, drawn counterclockwise so each wall's right side is
    /// outside, and its room detected.
    fn house() -> Harness<'static, CadApp> {
        let app = CadApp::new(cadcraft_engine::Session::default(), crate::Services::default());
        let mut h = Harness::builder().with_size(egui::vec2(1600.0, 900.0)).with_context_setup(crate::framework::install_headless).build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app,
        );
        h.run_steps(2);
        run(&mut h, "ui.workspace.home", json!({}));
        run(&mut h, "home.new", json!({}));
        run(&mut h, "wall", json!({"points": [[0, 0], [8, 0], [8, 8], [0, 8], [0, 0]]}));
        run(&mut h, "roomdetect", json!({}));
        settle(&mut h);
        h
    }

    fn run(h: &mut Harness<'static, CadApp>, id: &str, params: Value) {
        let result = h.state_mut().run(id, params);
        assert!(result.is_ok(), "{id}: {result:?}");
        h.run_steps(2);
    }

    /// Run frames until the 3D scene has the drawing's revision.
    fn settle(h: &mut Harness<'static, CadApp>) {
        for _ in 0..60 {
            h.run_steps(1);
            let view = crate::workspaces::view(h.state());
            let view = &view["view3d"];
            if view["revision"].is_u64() && view["revision"] == view["docRevision"] {
                h.run_steps(3);
                return;
            }
        }
        assert!(h.state().pane3d.scene().is_some(), "the 3D scene never caught up");
    }

    fn ask(h: &Harness<'static, CadApp>, target: &str) -> Value {
        let result = see(h.state(), target);
        assert!(result.is_ok(), "{target}: {result:?}");
        result.unwrap_or_default()
    }

    fn assert_inside_picture(h: &Harness<'static, CadApp>, reply: &Value) {
        let rect = h.state().pane3d.picture_rect();
        let at = reply["at"][0].as_f64().zip(reply["at"][1].as_f64());
        assert!(rect.zip(at).is_some_and(|(r, (x, y))| r.contains(egui::pos2(x as f32, y as f32))), "{reply} in {rect:?}");
    }

    #[test]
    fn a_floor_under_its_ceiling_is_not_visible() {
        let h = house();
        let reply = ask(&h, "room/r0/floor");
        assert_eq!(reply["visible"], false, "{reply}");
        assert!(reply["struck"].is_string(), "{reply}");
        assert_ne!(reply["struck"], "room/r0/floor", "{reply}");
    }

    #[test]
    fn the_floor_is_visible_in_the_floor_overview() {
        let mut h = house();
        run(&mut h, "camera", json!({"save": "Floor overview", "kind": "overview", "level": 0, "lowerLevels": true, "cutaway": true}));
        settle(&mut h);
        let reply = ask(&h, "room/r0/floor");
        assert_eq!(reply["visible"], true, "{reply}");
        assert_eq!(reply["struck"], "room/r0/floor", "{reply}");
        assert_inside_picture(&h, &reply);
    }

    #[test]
    fn the_wall_face_towards_the_camera_is_visible_and_the_other_is_not() {
        let h = house();
        let outer = ask(&h, "wall/w0/right");
        assert_eq!(outer["visible"], true, "{outer}");
        assert_inside_picture(&h, &outer);
        let inner = ask(&h, "wall/w0/left");
        assert_eq!(inner["visible"], false, "{inner}");
        assert!(inner["at"].is_array(), "{inner}");
        let wall = ask(&h, "w0");
        assert_eq!(wall["visible"], true, "{wall}");
    }

    /// The house with a tray in its room (0.5 m in from the walls, 0.3 m deep) under a gable roof.
    fn house_with_tray_under_roof() -> Harness<'static, CadApp> {
        let mut h = house();
        // A tray is recessed up under the roof, so the roof comes first.
        run(&mut h, "roofauto", json!({"pitchRise": 6, "pitchRun": 12, "overhang": 0.5}));
        run(&mut h, "tray", json!({"room": "r0", "inset": 0.5, "depth": 0.3}));
        settle(&mut h);
        h
    }

    #[test]
    fn a_tray_is_seen_from_a_camera_under_it() {
        let mut h = house_with_tray_under_roof();
        run(&mut h, "camera", json!({"save": "in the room", "kind": "full", "eye": [0.5, 0.5, 1.6], "target": [4, 4, 1.6]}));
        settle(&mut h);
        let reply = ask(&h, "tr0");
        assert_eq!(reply["visible"], true, "{reply}");
        assert_eq!(reply["struck"], "tr0", "{reply}");
        assert_inside_picture(&h, &reply);
    }

    #[test]
    fn a_tray_under_the_roof_is_not_seen_from_outside() {
        let h = house_with_tray_under_roof();
        let reply = ask(&h, "tr0");
        assert_eq!(reply["visible"], false, "{reply}");
        assert!(reply["struck"].is_string(), "{reply}");
        assert_ne!(reply["struck"], "tr0", "{reply}");
    }

    #[test]
    fn a_tray_covers_its_room_ceiling_inside_its_outline_only() {
        let h = house_with_tray_under_roof();
        let model = &h.state().session.state().expect("drawing").doc.arch;
        let target = parse_target(model, "tr0").expect("tr0");
        assert!(matches!(target.surface(), Some(Surface::RoomCeiling(ArchId(0)))));
        // The middle of the room is under the tray; the band 0.25 m from a wall is not.
        assert!(target.covers(4.0, 4.0) && !target.covers(4.0, 0.25) && !target.covers(0.25, 4.0));
        assert!(parse_target(model, "tr1").is_err(), "no second tray");
    }

    #[test]
    fn an_unknown_target_is_an_error() {
        let mut h = house();
        for target in ["w99", "wall/w99/left", "wall/w0/top", "banana", "", "7", "w99999999999999999999"] {
            assert!(see(h.state(), target).is_err(), "{target}");
        }
        run(&mut h, "ui.dock", json!({"operation": "close", "panel": "view3d"}));
        assert!(see(h.state(), "w0").is_err(), "the panel is closed");
    }

    #[test]
    fn seeing_changes_neither_selection_nor_camera() {
        let mut h = house();
        h.state_mut().session.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(1))]);
        h.run_steps(2);
        let snapshot = |h: &Harness<'static, CadApp>| {
            let app = h.state();
            let revision = app.session.state().ok().map(|s| s.doc.arch_revision);
            (app.session.selection(), format!("{:?}", app.pane3d.camera()), revision)
        };
        let before = snapshot(&h);
        for target in ["w0", "wall/w0/left", "room/r0/floor"] {
            let first = ask(&h, target);
            assert_eq!(first, ask(&h, target), "the answer is the same twice");
        }
        h.run_steps(2);
        assert_eq!(before, snapshot(&h));
    }
}
