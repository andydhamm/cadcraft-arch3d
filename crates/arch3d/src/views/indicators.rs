//! Opening indicators in elevations: the swing triangles of hinged and double doors, casement, awning and hopper
//! windows, and cabinet doors. They are placed on the face toward the viewer, then pass through hidden-line removal
//! so an object hidden by another loses its indicator.

use crate::Scene3d;
use crate::hlr::{OrthoView, Seg3, visible_segments};
use cadcraft_arch::casework_layout::{self, FrontKind, Hinge as FrontHinge};
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::opening_type::{DoorOperation, DoorType, OpeningType, WindowOperation, WindowType};
use cadcraft_doc::arch::{ArchKind, ArchView, Cabinet, Hinge, Opening, OpeningKind, ViewLine, Wall, level_by_index};

/// Most indicator lines in one view.
const MAX_INDICATOR_LINES: usize = 20_000;
/// Most lines one object contributes.
const MAX_PER_ITEM: usize = 8;
/// How far the indicators are lifted toward the viewer, metres.
const LIFT: f64 = 1e-4;
/// A face counts as facing the viewer when its normal is at least this much along the view.
const MIN_FACING: f64 = 0.2;

/// Where an opening sits in 3D: a point on the wall's viewer-side face and the unit along the wall.
pub(crate) struct OpeningBox {
    /// The viewer-side face point at the wall's start (z = 0).
    origin: [f64; 3],
    /// Unit along the wall.
    along: [f64; 2],
    /// Along-wall extent `s0..s1` and height `z0..z1`.
    pub s: [f64; 2],
    pub z: [f64; 2],
    /// The wall-centre start (for centres on the plan line).
    start: [f64; 2],
}

impl OpeningBox {
    /// The 3D point at `s` along the wall and height `z`, on the viewer-side face, lifted `lift` toward the viewer.
    fn point(&self, s: f64, z: f64) -> [f64; 3] {
        [self.origin[0] + self.along[0] * s, self.origin[1] + self.along[1] * s, z]
    }

    /// The centre of the box in the wall's centre plane.
    pub(crate) fn centre(&self) -> [f64; 3] {
        let s = (self.s[0] + self.s[1]) / 2.0;
        [self.start[0] + self.along[0] * s, self.start[1] + self.along[1] * s, (self.z[0] + self.z[1]) / 2.0]
    }
}

fn finite2(v: [f64; 2]) -> bool {
    v[0].is_finite() && v[1].is_finite()
}

/// The box of `o` on its host wall, `None` when the wall is missing or degenerate, or (when `ov` is given) seen
/// edge-on or from behind.
pub(crate) fn opening_box(model: &ArchModel, o: &Opening, ov: Option<&OrthoView>) -> Option<OpeningBox> {
    let wall: &Wall = model.walls.iter().find(|w| w.id == o.host)?;
    let (sx, sy, ex, ey) = (wall.start.x, wall.start.y, wall.end.x, wall.end.y);
    if !finite2([sx, sy]) || !finite2([ex, ey]) || !wall.thickness.is_finite() {
        return None;
    }
    let len = (ex - sx).hypot(ey - sy);
    if !(len > 1e-9) {
        return None;
    }
    if !(wall.thickness > 1e-9) {
        return None;
    }
    let along = [(ex - sx) / len, (ey - sy) / len];
    let normal = [-along[1], along[0]];
    let (mut face, mut lift) = (normal, 0.0);
    if let Some(ov) = ov {
        let d = ov.dir();
        let k = normal[0] * d[0] + normal[1] * d[1];
        if k.abs() < MIN_FACING {
            return None;
        }
        lift = LIFT;
        if k > 0.0 {
            // The viewer looks at the exterior face, the right side of start -> end. A bay, box or
            // bow window stands out on that side, so its indicators go in front of the whole
            // projection (its panels, seat, sill band and roof), not on the wall face behind it,
            // where the built projection would hide them. Their (s, z) stay a flat window's.
            face = [-normal[0], -normal[1]];
            lift += projection_reach(o, wall).unwrap_or(0.0);
        }
    }
    if !(o.offset.is_finite() && o.width.is_finite() && o.height.is_finite() && o.sill.is_finite()) || o.width <= 0.0 || o.height <= 0.0 {
        return None;
    }
    let off = wall.thickness / 2.0 + lift;
    let bottom = wall.bottom_z(&model.levels) + cadcraft_arch::floor::opening_offset(model, wall, o) + o.sill;
    Some(OpeningBox {
        origin: [sx + face[0] * off, sy + face[1] * off, 0.0],
        along,
        s: [o.offset - o.width / 2.0, o.offset + o.width / 2.0],
        z: [bottom, bottom + o.height],
        start: [sx, sy],
    })
}

/// How far (metres) the solids of a projecting window stand out past its host wall's exterior face,
/// measured from the solids [`crate::projecting::projecting_meshes`] builds for it, so the frontmost
/// panel, the sill band and the roof all count. `None` for an opening that does not project (a door,
/// a flat window) or whose projection builds nothing.
fn projection_reach(o: &Opening, wall: &Wall) -> Option<f64> {
    if o.kind != OpeningKind::Window {
        return None;
    }
    let spec = crate::opening_parts::projection_spec(o)?;
    let d = wall.end - wall.start;
    let len = d.len();
    if !(len.is_finite() && len > 1e-9) {
        return None;
    }
    // The exterior side: the right of start -> end, where `crate::projecting` builds the unit. Only
    // the plan position of the solids is read, so the base elevation does not matter here.
    let out = [d.y / len, -d.x / len];
    let reach = crate::projecting::projecting_meshes(o, Some(wall), &spec, 0.0, None)
        .iter()
        .flat_map(|m| m.positions.iter())
        .map(|p| (f64::from(p[0]) - wall.start.x) * out[0] + (f64::from(p[1]) - wall.start.y) * out[1])
        .filter(|v| v.is_finite())
        .fold(f64::NEG_INFINITY, f64::max);
    let past_face = reach - wall.thickness / 2.0;
    (past_face.is_finite() && past_face > 0.0).then_some(past_face)
}

/// The swing lines in `(s, z)` of a box `s0..s1 × z0..z1`: hinge jamb at `s0` when `hinge_start`.
fn triangle(apex: [f64; 2], a: [f64; 2], b: [f64; 2]) -> [([f64; 2], [f64; 2]); 2] {
    [(apex, a), (apex, b)]
}

/// Swing lines of an opening type in a rectangle, empty for types with no indicator.
fn swing_lines(t: &OpeningType, hinge_start: bool, s: [f64; 2], z: [f64; 2]) -> Vec<([f64; 2], [f64; 2])> {
    match t {
        OpeningType::Door(d) => match d.operation {
            DoorOperation::Swing | DoorOperation::DualSwing | DoorOperation::Shower => leaf_triangles(usize::from(d.leaves), hinge_start, s, z),
            DoorOperation::Sliding
            | DoorOperation::Pocket
            | DoorOperation::Bifold
            | DoorOperation::Overhead
            | DoorOperation::Fixed
            | DoorOperation::None => Vec::new(),
        },
        OpeningType::Window(w) => match w.operation {
            WindowOperation::Casement => leaf_triangles(usize::from(w.sashes), hinge_start, s, z),
            WindowOperation::Awning => sash_triangles(usize::from(w.sashes), s, z, true),
            WindowOperation::Hopper => sash_triangles(usize::from(w.sashes), s, z, false),
            WindowOperation::SingleHung
            | WindowOperation::DoubleHung
            | WindowOperation::Slider
            | WindowOperation::Fixed
            | WindowOperation::Picture => Vec::new(),
        },
        OpeningType::None => Vec::new(),
    }
}

/// One hinged triangle per leaf or sash, side by side across `s`. A pair hinges at both jambs; more leaves alternate
/// from `hinge_start`.
fn leaf_triangles(count: usize, hinge_start: bool, s: [f64; 2], z: [f64; 2]) -> Vec<([f64; 2], [f64; 2])> {
    let count = count.min(MAX_PER_ITEM / 2);
    if count == 0 {
        return Vec::new();
    }
    let [s0, s1] = s;
    let [z0, z1] = z;
    let zm = (z0 + z1) / 2.0;
    let leaf = (s1 - s0) / count as f64;
    (0..count)
        .flat_map(|i| {
            let a = s0 + i as f64 * leaf;
            let b = a + leaf;
            let hinge_left = if count == 2 {
                i == 0
            } else if hinge_start {
                i % 2 == 0
            } else {
                i % 2 == 1
            };
            if hinge_left { triangle([a, zm], [b, z0], [b, z1]) } else { triangle([b, zm], [a, z0], [a, z1]) }
        })
        .collect()
}

/// One triangle per sash for an awning (apex at the head) or hopper (apex at the sill).
fn sash_triangles(count: usize, s: [f64; 2], z: [f64; 2], apex_at_head: bool) -> Vec<([f64; 2], [f64; 2])> {
    let count = count.min(MAX_PER_ITEM / 2);
    if count == 0 {
        return Vec::new();
    }
    let [s0, s1] = s;
    let [z0, z1] = z;
    let sash = (s1 - s0) / count as f64;
    (0..count)
        .flat_map(|i| {
            let a = s0 + i as f64 * sash;
            let b = a + sash;
            let sm = (a + b) / 2.0;
            if apex_at_head { triangle([sm, z1], [a, z0], [b, z0]) } else { triangle([sm, z0], [a, z1], [b, z1]) }
        })
        .collect()
}

/// The cabinet's front frame: the point at `u` across (from the centre of the back edge) and height `z` on the front
/// plane, lifted toward the viewer when `lift`.
struct FrontFrame {
    centre: [f64; 2],
    width_dir: [f64; 2],
    front: [f64; 2],
    depth: f64,
    floor: f64,
}

impl FrontFrame {
    fn new(model: &ArchModel, c: &Cabinet) -> Option<Self> {
        if !(c.position.x.is_finite() && c.position.y.is_finite() && c.rotation.is_finite() && c.depth.is_finite() && c.width.is_finite()) {
            return None;
        }
        let r = c.rotation.to_radians();
        let width_dir = [r.cos(), r.sin()];
        let front = [-r.sin(), r.cos()];
        let floor = level_by_index(&model.levels, c.level).map_or(0.0, |l| l.elevation) + cadcraft_arch::floor::cabinet_offset(model, c);
        Some(FrontFrame { centre: [c.position.x, c.position.y], width_dir, front, depth: c.depth, floor })
    }

    fn point(&self, u: f64, z: f64, lift: f64) -> [f64; 3] {
        let d = self.depth + lift;
        [self.centre[0] + self.width_dir[0] * u + self.front[0] * d, self.centre[1] + self.width_dir[1] * u + self.front[1] * d, self.floor + z]
    }
}

/// The centre of the cabinet's front (in the face plane), `None` unless its front faces the viewer. The cabinet's
/// vertical extent runs from its bottom to its top.
pub(crate) fn cabinet_front_centre(model: &ArchModel, c: &Cabinet, ov: Option<&OrthoView>) -> Option<[f64; 3]> {
    let f = FrontFrame::new(model, c)?;
    if let Some(ov) = ov {
        let d = ov.dir();
        if f.front[0] * d[0] + f.front[1] * d[1] >= -0.7 {
            return None;
        }
    }
    if !c.height.is_finite() || !c.elevation.is_finite() {
        return None;
    }
    Some(f.point(0.0, c.elevation + c.height / 2.0, 0.0))
}

/// Indicator lines for `view`: the 3D indicators after hidden-line removal in `sc`.
pub(crate) fn indicator_lines(model: &ArchModel, sc: &Scene3d, _view: &ArchView, ov: &OrthoView) -> Vec<ViewLine> {
    let mut segs: Vec<Seg3> = Vec::new();
    for o in &model.openings {
        if segs.len() >= MAX_INDICATOR_LINES {
            break;
        }
        if !matches!(o.kind, OpeningKind::Door | OpeningKind::Window) {
            continue;
        }
        let Some(mut b) = opening_box(model, o, Some(ov)) else { continue };
        // A corner window's indicator runs to the wall's end at the corner.
        if o.corner.is_some() {
            if let Some(geo) = cadcraft_arch::corner::corner_geometry(model, o) {
                match geo.end {
                    cadcraft_doc::arch::WallEnd::End => b.s[1] = b.s[1].max(geo.len),
                    cadcraft_doc::arch::WallEnd::Start => b.s[0] = b.s[0].min(0.0),
                }
            }
        }
        for (p, q) in swing_lines(&o.opening_type(), o.hinge == Hinge::Left, b.s, b.z).into_iter().take(MAX_PER_ITEM) {
            segs.push(Seg3 { a: b.point(p[0], p[1]), b: b.point(q[0], q[1]), kind: ArchKind::Opening, object: o.id, ..Seg3::default() });
        }
    }
    for c in &model.cabinets {
        if segs.len() >= MAX_INDICATOR_LINES {
            break;
        }
        let Some(f) = FrontFrame::new(model, c) else { continue };
        if c.doors == 0 {
            continue;
        }
        let d = ov.dir();
        if f.front[0] * d[0] + f.front[1] * d[1] >= -0.7 {
            continue;
        }
        let mut n = 0;
        for fr in casework_layout::fronts(model, c) {
            if fr.kind != FrontKind::Door || n >= MAX_PER_ITEM {
                continue;
            }
            let Some(h) = fr.hinge else { continue };
            let [x0, z0, x1, z1] = fr.rect;
            if !(x0.is_finite() && x1.is_finite() && z0.is_finite() && z1.is_finite()) {
                continue;
            }
            let (zm, hs, ls) = ((z0 + z1) / 2.0, if h == FrontHinge::Left { x0 } else { x1 }, if h == FrontHinge::Left { x1 } else { x0 });
            for (p, q) in triangle([hs, zm], [ls, z0], [ls, z1]) {
                if n >= MAX_PER_ITEM {
                    break;
                }
                n += 1;
                segs.push(Seg3 {
                    a: f.point(p[0], p[1], LIFT),
                    b: f.point(q[0], q[1], LIFT),
                    kind: ArchKind::Cabinet,
                    object: c.id,
                    ..Seg3::default()
                });
            }
        }
    }
    segs.truncate(MAX_INDICATOR_LINES);
    let mut out: Vec<ViewLine> = visible_segments(sc, ov, &segs)
        .into_iter()
        .map(|l| ViewLine { a: l.a, b: l.b, kind: l.kind, object: l.object, ..ViewLine::default() })
        .collect();
    out.truncate(MAX_INDICATOR_LINES);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::ArchId;
    use cadcraft_geom::Vec2;

    fn base() -> ArchModel {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m
    }

    fn south() -> (ArchView, OrthoView) {
        (ArchView::default(), OrthoView::elevation([0.0, 1.0]).expect("view"))
    }

    fn lines_of(m: &ArchModel, ov: &OrthoView) -> Vec<ViewLine> {
        indicator_lines(m, &crate::build(m), &ArchView::default(), ov)
    }

    /// Each line whose apex the predicate accepts, as `(apex, far end)`; lines come back in either order.
    fn oriented(l: &[ViewLine], apex: impl Fn([f64; 2]) -> bool) -> Vec<([f64; 2], [f64; 2])> {
        l.iter()
            .filter_map(|x| {
                if apex(x.a) {
                    Some((x.a, x.b))
                } else if apex(x.b) {
                    Some((x.b, x.a))
                } else {
                    None
                }
            })
            .collect()
    }

    fn near(p: [f64; 2], x: f64, z: f64) -> bool {
        (p[0] - x).abs() < 1e-4 && (p[1] - z).abs() < 1e-4
    }

    fn door(m: &mut ArchModel, ty: DoorType, hinge: Hinge) -> ArchId {
        let mut o = Opening::new(ArchId(0), 3.0, 0.9, 2.1, OpeningKind::Door);
        o.style = "hinged".into();
        o.door_type = Some(ty);
        o.hinge = hinge;
        m.push_opening(o)
    }

    fn window(m: &mut ArchModel, ty: WindowType) -> ArchId {
        let mut o = Opening::new(ArchId(0), 7.0, 0.9, 1.2, OpeningKind::Window);
        o.style = "fixed".into();
        o.window_type = Some(ty);
        o.sill = 0.9;
        m.push_opening(o)
    }

    #[test]
    fn hinged_door_triangle_apex_on_the_hinge_jamb() {
        let (_, ov) = south();
        for (h, jamb, far) in [(Hinge::Left, 2.55, 3.45), (Hinge::Right, 3.45, 2.55)] {
            let mut m = base();
            door(&mut m, DoorType { operation: DoorOperation::Swing, leaves: 1, leaves_set: true, ..DoorType::default() }, h);
            let l = lines_of(&m, &ov);
            assert_eq!(l.len(), 2, "{l:?}");
            assert!(l.iter().all(|x| x.kind == ArchKind::Opening));
            let o = oriented(&l, |p| near(p, jamb, 1.05));
            assert_eq!(o.len(), 2, "{l:?}");
            for (a, b) in &o {
                assert!(near(*a, jamb, 1.05), "apex {a:?}");
                assert!((b[0] - far).abs() < 1e-6);
            }
            let mut ends: Vec<f64> = o.iter().map(|x| x.1[1]).collect();
            ends.sort_by(f64::total_cmp);
            assert!(ends[0].abs() < 1e-6 && (ends[1] - 2.1).abs() < 1e-6);
        }
    }

    #[test]
    fn a_two_leaf_swing_door_below_the_double_width_has_two_triangles() {
        let (_, ov) = south();
        let mut m = base();
        door(&mut m, DoorType { operation: DoorOperation::Swing, leaves: 2, leaves_set: true, ..DoorType::default() }, Hinge::Left);
        let l = lines_of(&m, &ov);
        assert_eq!(l.len(), 4, "{l:?}");
        let mid = |p: [f64; 2]| (p[0] - 3.0).abs() < 1e-6;
        assert!(l.iter().all(|x| mid(x.a) != mid(x.b)), "{l:?}");
    }

    /// A wide double door: two triangles meeting at the centre stile, each hinged at its own jamb.
    #[test]
    fn double_door_two_triangles() {
        let (_, ov) = south();
        let mut m = base();
        let mut o = Opening::new(ArchId(0), 3.0, 1.8, 2.1, OpeningKind::Door);
        o.style = "hinged".into();
        o.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 2, leaves_set: true, ..DoorType::default() });
        m.push_opening(o);
        let l = lines_of(&m, &ov);
        assert_eq!(l.len(), 4, "{l:?}");
        assert!(l.iter().all(|x| x.kind == ArchKind::Opening), "{l:?}");
        let left = oriented(&l, |p| near(p, 2.1, 1.05));
        let right = oriented(&l, |p| near(p, 3.9, 1.05));
        assert_eq!((left.len(), right.len()), (2, 2), "{l:?}");
        assert!(left.iter().chain(right.iter()).all(|(_, far)| (far[0] - 3.0).abs() < 1e-6), "{l:?}");
        let mut ends: Vec<f64> = left.iter().flat_map(|(_, b)| [b[1]]).collect();
        ends.sort_by(f64::total_cmp);
        assert!(ends[0].abs() < 1e-6 && (ends[1] - 2.1).abs() < 1e-6, "{l:?}");
    }

    /// Hinged double doors swing from either jamb; a sliding pair swings nowhere.
    #[test]
    fn only_a_hinged_double_door_swings_both_ways() {
        let (_, ov) = south();
        for hinge in [Hinge::Left, Hinge::Right] {
            let mut m = base();
            door(&mut m, DoorType { operation: DoorOperation::Swing, leaves: 2, leaves_set: true, ..DoorType::default() }, hinge);
            let l = lines_of(&m, &ov);
            assert_eq!(l.len(), 4, "{hinge:?} {l:?}");
            // One triangle hinges at each jamb, so both jambs carry an apex at mid height.
            let jamb = |x: f64| oriented(&l, |p| near(p, x, 1.05)).len();
            assert_eq!(jamb(2.55) + jamb(3.45), 4, "{hinge:?} {l:?}");
        }
        let mut m = base();
        door(&mut m, DoorType { operation: DoorOperation::Sliding, leaves: 2, ..DoorType::default() }, Hinge::Left);
        assert!(lines_of(&m, &ov).is_empty());
    }

    #[test]
    fn a_four_leaf_swing_door_has_four_triangles() {
        let (_, ov) = south();
        let mut m = base();
        let id = door(&mut m, DoorType { operation: DoorOperation::Swing, leaves: 4, leaves_set: true, ..DoorType::default() }, Hinge::Left);
        // Four leaves side by side across the 0.9 m opening, each hinged on its own side: four triangles, eight lines.
        let ty = match m.openings.iter().find(|o| o.id == id) {
            Some(o) => o.opening_type(),
            None => OpeningType::None,
        };
        // Four leaves of 0.225 m each across the 0.9 m opening, each hinged on its own side: four triangles, eight
        // lines. The two middle leaves hinge on the centre stile they meet at, so that apex carries four of them.
        let drawn = swing_lines(&ty, true, [2.55, 3.45], [0.0, 2.1]);
        assert_eq!(drawn.len(), 8, "{drawn:?}");
        // Each leaf's triangle runs from its hinge stile to that leaf's far stile, at the sill and at the head.
        for (hinge, far) in [(2.55, 2.775), (3.0, 2.775), (3.0, 3.225), (3.45, 3.225)] {
            let leaf: Vec<([f64; 2], [f64; 2])> = drawn.iter().copied().filter(|(a, b)| near(*a, hinge, 1.05) && (b[0] - far).abs() < 1e-6).collect();
            assert_eq!(leaf.len(), 2, "{drawn:?}");
            let mut ends: Vec<f64> = leaf.iter().map(|(_, b)| b[1]).collect();
            ends.sort_by(f64::total_cmp);
            assert!(ends[0].abs() < 1e-6 && (ends[1] - 2.1).abs() < 1e-6, "{drawn:?}");
        }
        // The elevation shows them: every kept line is the door's own and lies inside the opening's rectangle.
        let l = lines_of(&m, &ov);
        assert!(!l.is_empty(), "{l:?}");
        assert!(l.iter().all(|x| x.kind == ArchKind::Opening), "{l:?}");
        let in_opening = |p: [f64; 2]| p[0] >= 2.549_9 && p[0] <= 3.450_1 && p[1] >= -0.000_1 && p[1] <= 2.100_1;
        assert!(l.iter().flat_map(|x| [x.a, x.b]).all(|p| in_opening(p)), "{l:?}");
    }

    #[test]
    fn sliding_pocket_and_bifold_pairs_have_no_lines() {
        let (_, ov) = south();
        for op in [DoorOperation::Sliding, DoorOperation::Pocket, DoorOperation::Bifold] {
            let mut m = base();
            door(&mut m, DoorType { operation: op, leaves: 2, leaves_set: true, ..DoorType::default() }, Hinge::Left);
            assert!(lines_of(&m, &ov).is_empty(), "{op:?}");
        }
    }

    #[test]
    fn casement_and_awning_windows() {
        let (_, ov) = south();
        let mut m = base();
        window(&mut m, WindowType { operation: WindowOperation::Casement, ..WindowType::default() });
        let l = lines_of(&m, &ov);
        assert_eq!(l.len(), 2, "{l:?}");
        let casement = oriented(&l, |p| near(p, 6.55, 1.5));
        assert_eq!(casement.len(), 2, "{l:?}");
        assert!(casement.iter().all(|x| near(x.0, 6.55, 1.5) && (x.1[0] - 7.45).abs() < 1e-6), "{l:?}");
        let mut m = base();
        window(&mut m, WindowType { operation: WindowOperation::Awning, ..WindowType::default() });
        let l = lines_of(&m, &ov);
        assert_eq!(l.len(), 2, "{l:?}");
        let awning = oriented(&l, |p| near(p, 7.0, 2.1));
        assert_eq!(awning.len(), 2, "{l:?}");
        assert!(awning.iter().all(|x| near(x.0, 7.0, 2.1) && (x.1[1] - 0.9).abs() < 1e-6), "{l:?}");
    }

    #[test]
    fn a_double_hung_window_has_no_swing_lines() {
        let (_, ov) = south();
        let mut m = base();
        window(&mut m, WindowType { operation: WindowOperation::DoubleHung, sashes: 2, ..WindowType::default() });
        assert!(lines_of(&m, &ov).is_empty());
    }

    #[test]
    fn sliders_and_fixed_have_none() {
        let (_, ov) = south();
        for ty in [
            WindowType { operation: WindowOperation::SingleHung, sashes: 2, ..WindowType::default() },
            WindowType { operation: WindowOperation::DoubleHung, sashes: 2, ..WindowType::default() },
            WindowType { operation: WindowOperation::Slider, sashes: 2, ..WindowType::default() },
            WindowType { operation: WindowOperation::Fixed, ..WindowType::default() },
            WindowType { operation: WindowOperation::Picture, ..WindowType::default() },
        ] {
            let mut m = base();
            window(&mut m, ty);
            assert!(lines_of(&m, &ov).is_empty(), "{ty:?}");
        }
        for op in
            [DoorOperation::Sliding, DoorOperation::Pocket, DoorOperation::Bifold, DoorOperation::Overhead, DoorOperation::Fixed, DoorOperation::None]
        {
            let mut m = base();
            door(&mut m, DoorType { operation: op, ..DoorType::default() }, Hinge::Left);
            assert!(lines_of(&m, &ov).is_empty(), "{op:?}");
        }
    }

    #[test]
    fn a_hopper_apex_is_at_the_sill() {
        let (_, ov) = south();
        let mut m = base();
        window(&mut m, WindowType { operation: WindowOperation::Hopper, ..WindowType::default() });
        let l = lines_of(&m, &ov);
        assert_eq!(l.len(), 2, "{l:?}");
        let sill = oriented(&l, |p| near(p, 7.0, 0.9));
        assert_eq!(sill.len(), 2, "{l:?}");
        assert!(sill.iter().all(|x| near(x.0, 7.0, 0.9) && (x.1[1] - 2.1).abs() < 1e-6), "{l:?}");
    }

    #[test]
    fn a_label_never_changes_the_lines() {
        let (_, ov) = south();
        let mut m = base();
        let mut o = Opening::new(ArchId(0), 7.0, 0.9, 1.2, OpeningKind::Window);
        o.style = "fixed".into();
        o.window_type = Some(WindowType { operation: WindowOperation::Casement, ..WindowType::default() });
        o.sill = 0.9;
        o.label = Some("Glass Box Double Bay Fixed".into());
        m.push_opening(o);
        let l = lines_of(&m, &ov);
        assert_eq!(l.len(), 2, "{l:?}");
        let casement = oriented(&l, |p| near(p, 6.55, 1.5));
        assert_eq!(casement.len(), 2, "{l:?}");
        assert!(casement.iter().all(|x| near(x.0, 6.55, 1.5) && (x.1[0] - 7.45).abs() < 1e-6), "{l:?}");
    }

    #[test]
    fn cabinet_doors_swing_from_their_hinge() {
        let mut m = ArchModel::default();
        let c = Cabinet { position: Vec2::new(5.0, 2.0), width: 1.2, depth: 0.6, height: 0.9, doors: 2, ..Cabinet::default() };
        m.push_cabinet(c);
        let ov = OrthoView::elevation([0.0, -1.0]).expect("view");
        let l = lines_of(&m, &ov);
        assert!(l.len() >= 2 && l.len() <= MAX_PER_ITEM, "{l:?}");
        assert!(l.iter().all(|x| x.kind == ArchKind::Cabinet));
        // Seen from behind there are none.
        assert!(lines_of(&m, &OrthoView::elevation([0.0, 1.0]).expect("view")).is_empty());
    }

    #[test]
    fn walls_seen_edge_on_have_none() {
        let mut m = base();
        door(&mut m, DoorType { operation: DoorOperation::Swing, leaves: 1, leaves_set: true, ..DoorType::default() }, Hinge::Left);
        let ov = OrthoView::elevation([1.0, 0.0]).expect("view");
        assert!(lines_of(&m, &ov).is_empty());
    }

    #[test]
    fn hidden_indicators_are_removed() {
        let (_, ov) = south();
        let mut m = base();
        door(&mut m, DoorType { operation: DoorOperation::Swing, leaves: 1, leaves_set: true, ..DoorType::default() }, Hinge::Left);
        let mut w = Wall::new(Vec2::new(-5.0, -2.0), Vec2::new(15.0, -2.0), 0.2);
        w.height = 3.0;
        m.push_wall(w);
        assert!(lines_of(&m, &ov).is_empty());
    }

    #[test]
    fn hopper_window_triangle() {
        let (_, ov) = south();
        let mut m = base();
        window(&mut m, WindowType { operation: WindowOperation::Hopper, ..WindowType::default() });
        let l = lines_of(&m, &ov);
        assert_eq!(l.len(), 2, "{l:?}");
        // Apex at bottom centre (s=7.0, z=0.9), ends at top corners.
        let sill = oriented(&l, |p| near(p, 7.0, 0.9));
        assert_eq!(sill.len(), 2, "{l:?}");
        assert!(sill.iter().all(|x| near(x.0, 7.0, 0.9) && (x.1[1] - 2.1).abs() < 1e-6), "{l:?}");
    }

    #[test]
    fn zero_width_opening_has_no_indicator() {
        let (_, ov) = south();
        let mut m = base();
        let mut o = Opening::new(ArchId(0), 3.0, 0.0, 2.1, OpeningKind::Door);
        o.style = "hinged".into();
        o.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaves_set: true, ..DoorType::default() });
        m.push_opening(o);
        assert!(lines_of(&m, &ov).is_empty());
    }

    #[test]
    fn zero_height_opening_has_no_indicator() {
        let (_, ov) = south();
        let mut m = base();
        let mut o = Opening::new(ArchId(0), 3.0, 0.9, 0.0, OpeningKind::Window);
        o.style = "casement".into();
        o.window_type = Some(WindowType { operation: WindowOperation::Casement, ..WindowType::default() });
        m.push_opening(o);
        assert!(lines_of(&m, &ov).is_empty());
    }

    #[test]
    fn missing_host_wall_is_skipped() {
        let (_, ov) = south();
        let mut m = ArchModel::default();
        let mut o = Opening::new(ArchId(0), 3.0, 0.9, 2.1, OpeningKind::Door);
        o.style = "hinged".into();
        o.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaves_set: true, ..DoorType::default() });
        m.push_opening(o);
        assert!(lines_of(&m, &ov).is_empty());
    }

    #[test]
    fn cabinet_with_no_doors_has_no_indicator() {
        let mut m = ArchModel::default();
        let c = Cabinet { position: Vec2::new(5.0, 2.0), width: 1.2, depth: 0.6, height: 0.9, doors: 0, ..Cabinet::default() };
        m.push_cabinet(c);
        let ov = OrthoView::elevation([0.0, -1.0]).expect("view");
        assert!(lines_of(&m, &ov).is_empty());
    }

    #[test]
    fn wall_with_zero_thickness_is_skipped() {
        let (_, ov) = south();
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.0));
        let mut o = Opening::new(ArchId(0), 3.0, 0.9, 2.1, OpeningKind::Door);
        o.style = "hinged".into();
        o.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaves_set: true, ..DoorType::default() });
        m.push_opening(o);
        assert!(lines_of(&m, &ov).is_empty());
    }

    #[test]
    fn wall_with_coincident_endpoints_is_skipped() {
        let (_, ov) = south();
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, 0.0), 0.2));
        let mut o = Opening::new(ArchId(0), 0.0, 0.9, 2.1, OpeningKind::Door);
        o.style = "hinged".into();
        o.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaves_set: true, ..DoorType::default() });
        m.push_opening(o);
        assert!(lines_of(&m, &ov).is_empty());
    }

    #[test]
    fn a_three_leaf_swing_door_alternates_hinges() {
        let (_, ov) = south();
        let mut m = base();
        // 3 leaves, hinge_start = true (Left)
        // Leaf 0 (Left): Hinge Left, Apex Left, Far Right
        // Leaf 1 (Middle): Hinge Right, Apex Right, Far Left
        // Leaf 2 (Right): Hinge Left, Apex Left, Far Right
        door(&mut m, DoorType { operation: DoorOperation::Swing, leaves: 3, leaves_set: true, ..DoorType::default() }, Hinge::Left);
        let l = lines_of(&m, &ov);
        // The visible segments merge the middle and right leaf lines into a cross pattern, resulting in 4 lines.
        assert_eq!(l.len(), 4, "{l:?}");

        // Check hinges:
        // Leaf 0 (s 2.55..2.85): Hinge at 2.55
        // Leaf 1 (s 2.85..3.15): Hinge at 3.15
        // Leaf 2 (s 3.15..3.45): Hinge at 3.15

        // Leaf 0 apex at 2.55
        let left_apexes = oriented(&l, |p| near(p, 2.55, 1.05));
        assert_eq!(left_apexes.len(), 2, "Leaf 0 hinge left");

        // The other lines connect the outer corners of the middle/right section
        // We verify that lines exist connecting the expected points
        let has_line = |a: [f64; 2], b: [f64; 2]| {
            l.iter().any(|x| (near(x.a, a[0], a[1]) && near(x.b, b[0], b[1])) || (near(x.a, b[0], b[1]) && near(x.b, a[0], a[1])))
        };

        // Leaf 0 lines
        assert!(has_line([2.55, 1.05], [2.85, 0.0]), "Leaf 0 bottom");
        assert!(has_line([2.55, 1.05], [2.85, 2.1]), "Leaf 0 top");

        // The merged lines for leaves 1 and 2
        assert!(has_line([2.85, 2.1], [3.45, 0.0]), "Merged top-left to bottom-right");
        assert!(has_line([2.85, 0.0], [3.45, 2.1]), "Merged bottom-left to top-right");
    }

    #[test]
    fn a_shower_door_has_swing_lines() {
        let (_, ov) = south();
        let mut m = base();
        door(&mut m, DoorType { operation: DoorOperation::Shower, leaves: 1, leaves_set: true, ..DoorType::default() }, Hinge::Left);
        let l = lines_of(&m, &ov);
        assert_eq!(l.len(), 2, "{l:?}");
        let apex = oriented(&l, |p| near(p, 2.55, 1.05));
        assert_eq!(apex.len(), 2, "{l:?}");
    }

    #[test]
    fn window_projection_does_not_affect_swing_lines() {
        let (_, ov) = south();
        let mut m = base();
        // Casement window with a Bay projection
        let mut o = Opening::new(ArchId(0), 7.0, 0.9, 1.2, OpeningKind::Window);
        o.style = "casement".into();
        o.window_type = Some(WindowType {
            operation: WindowOperation::Casement,
            projection: cadcraft_doc::arch::opening_type::Projection::Bay,
            sashes: 1,
            ..WindowType::default()
        });
        o.sill = 0.9;
        m.push_opening(o);

        let l = lines_of(&m, &ov);
        // Should still have 2 lines for the casement sash
        assert_eq!(l.len(), 2, "{l:?}");
        let casement = oriented(&l, |p| near(p, 6.55, 1.5));
        assert_eq!(casement.len(), 2, "{l:?}");
    }

    /// A bay, a box and a bow are built in front of the wall's exterior face, so their indicators
    /// are placed in front of the whole projection: seen from outside, each casement keeps its two
    /// swing lines, at the same (s, z) as a flat casement's.
    #[test]
    fn projecting_casements_keep_their_swing_lines_in_front_of_the_projection() {
        let (_, ov) = south();
        for (style, depth) in [("bay", 0.6), ("box", 0.5), ("bow", 0.9)] {
            let from_table = match cadcraft_doc::arch::opening_type::type_for_style(OpeningKind::Window, style, 0.9) {
                Some(OpeningType::Window(w)) => w,
                _ => WindowType::default(),
            };
            let mut m = base();
            let mut o = Opening::new(ArchId(0), 7.0, 0.9, 1.2, OpeningKind::Window);
            o.style = style.into();
            o.window_type = Some(WindowType {
                operation: WindowOperation::Casement,
                projection: from_table.projection,
                projection_depth: depth,
                side_angle: from_table.side_angle,
                sashes: 1,
                ..WindowType::default()
            });
            o.sill = 0.9;
            m.push_opening(o.clone());
            let reach = projection_reach(&o, &m.walls[0]).expect("the projection builds solids");
            assert!(reach > 0.3, "{style}: the projection stands {reach} m out");
            let l = lines_of(&m, &ov);
            assert_eq!(l.len(), 2, "{style}: {l:?}");
            let casement = oriented(&l, |p| near(p, 6.55, 1.5));
            assert_eq!(casement.len(), 2, "{style}: {l:?}");
            assert!(casement.iter().all(|x| (x.1[0] - 7.45).abs() < 1e-6), "{style}: {l:?}");
        }
        // A flat window never reaches past its wall face.
        let flat = Opening::new(ArchId(0), 7.0, 0.9, 1.2, OpeningKind::Window);
        assert!(projection_reach(&flat, &base().walls[0]).is_none());
    }

    #[test]
    fn zero_leaves_swing_door_has_no_lines() {
        let (_, ov) = south();
        let mut m = base();
        door(&mut m, DoorType { operation: DoorOperation::Swing, leaves: 0, leaves_set: true, ..DoorType::default() }, Hinge::Left);
        let l = lines_of(&m, &ov);
        assert!(l.is_empty(), "{l:?}");
    }

    #[test]
    fn zero_sashes_casement_window_has_no_lines() {
        let (_, ov) = south();
        let mut m = base();
        window(&mut m, WindowType { operation: WindowOperation::Casement, sashes: 0, ..WindowType::default() });
        let l = lines_of(&m, &ov);
        assert!(l.is_empty(), "{l:?}");
    }

    #[test]
    fn huge_leaves_count_is_capped() {
        let (_, ov) = south();
        let mut m = base();
        // MAX_PER_ITEM is 8 lines. Each leaf is 2 lines. So max 4 leaves.
        // With 4 leaves (L, R, L, R), the lines of leaf 0 and leaf 1 are identical (drawn from opposite ends of the same segment),
        // so they are deduplicated by visible_segments. Leaves 2 and 3 are distinct.
        // Expected: 2 lines (leaf 0/1) + 2 lines (leaf 2) + 2 lines (leaf 3) = 6 lines.
        door(&mut m, DoorType { operation: DoorOperation::Swing, leaves: 100, leaves_set: true, ..DoorType::default() }, Hinge::Left);
        let l = lines_of(&m, &ov);
        assert_eq!(l.len(), 6, "{l:?}");
    }
}
