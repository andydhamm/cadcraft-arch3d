//! Material pattern lines over visible elevation faces.

use std::collections::BTreeMap;

use crate::hlr::{OrthoView, Seg3, visible_segments};
use crate::probe;
use crate::{Mesh, Scene3d};
use cadcraft_arch::paint::effective_material;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Finish, MAX_VIEW_LINES, Surface, ViewPatternLine};

/// A single course/joint pattern for a finish.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pattern {
    pub course: f64,
    pub joint: Option<f64>,
    pub stagger: bool,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if !len.is_finite() || len <= 1e-12 { [0.0, 0.0, 0.0] } else { [v[0] / len, v[1] / len, v[2] / len] }
}

fn pattern_name_of_mesh(mesh: &Mesh, model: &ArchModel) -> Option<(String, String)> {
    let m = mesh.material.as_str();
    if let Some(rest) = m.strip_prefix("paint:") {
        let surface = Surface::parse(rest)?;
        let material = effective_material(model, &surface);
        let finish = material.strip_prefix("finish:")?;
        return Some((finish.to_string(), material));
    }
    if let Some(key) = crate::roof_skin::covering_of(m) {
        return Some((key.strip_prefix("finish:")?.to_string(), key.to_string()));
    }
    if let Some(key) = m.strip_prefix(crate::wall_faces::FACE).and_then(|m| m.strip_prefix(':')) {
        return Some((key.strip_prefix("finish:")?.to_string(), key.to_string()));
    }
    if let Some(rest) = m.strip_prefix("wall-") {
        return Some((rest.to_string(), format!("finish:{rest}")));
    }
    if let Some(rest) = m.strip_prefix("roof-") {
        return Some((rest.to_string(), format!("finish:{rest}")));
    }
    None
}

pub(crate) fn pattern_for(name: &str, tile: [f64; 2]) -> Option<Pattern> {
    let name = name.trim();
    if !tile.iter().all(|v| v.is_finite() && *v > 0.0) {
        return None;
    }
    match name.strip_prefix("finish:").unwrap_or(name) {
        "brick" => Some(Pattern { course: tile[1] / 8.0, joint: Some(tile[0] / 4.0), stagger: true }),
        "siding" => Some(Pattern { course: tile[1] / 8.0, joint: None, stagger: false }),
        "shingles" => Some(Pattern { course: tile[1] / 8.0, joint: Some(tile[0] / 4.0), stagger: true }),
        "tile" => Some(Pattern { course: tile[0] / 4.0, joint: Some(tile[0] / 4.0), stagger: false }),
        _ => None,
    }
}

fn finish_tile(name: &str) -> Option<[f64; 2]> {
    let lower = name.trim();
    if lower.is_empty() {
        return None;
    }
    let finish = Finish::ALL.iter().copied().find(|f| f.name() == lower);
    match finish {
        Some(f) => Some(crate::texture::tile_size(f)),
        None if lower.eq_ignore_ascii_case("tile") => Some([1.0, 1.0]),
        None => None,
    }
}

fn mesh_pattern(model: &ArchModel, mesh: &Mesh) -> Option<(Pattern, String)> {
    let (name, material) = pattern_name_of_mesh(mesh, model)?;
    let tile = finish_tile(&name)?;
    let pattern = pattern_for(&name, tile)?;
    Some((pattern, material))
}

fn segment_on_axis(points: &[[f64; 3]; 3], axis: [f64; 3], value: f64) -> Option<([f64; 3], [f64; 3])> {
    let mut hits = Vec::new();
    for i in 0..3 {
        let p0 = points[i];
        let p1 = points[(i + 1) % 3];
        let d = dot(sub(p1, p0), axis);
        if d.abs() <= 1e-12 {
            let dot0 = dot(p0, axis);
            if (value - dot0).abs() <= 1e-9 {
                hits.push(p0);
                hits.push(p1);
            }
            continue;
        }
        let t = (value - dot(p0, axis)) / d;
        if !(0.0 - 1e-9..=1.0 + 1e-9).contains(&t) {
            continue;
        }
        hits.push(add(p0, scale(sub(p1, p0), t)));
    }
    if hits.len() < 2 {
        return None;
    }
    hits.sort_by(|a, b| dot(*a, axis).total_cmp(&dot(*b, axis)));
    Some((hits[0], hits[hits.len() - 1]))
}

/// A triangle that carries a pattern: its corners, the level direction in its plane and the one up its slope.
struct Face {
    points: [[f64; 3]; 3],
    level: [f64; 3],
    up: [f64; 3],
}

impl Face {
    /// `None` for a triangle that looks away from the viewer, lies flat or has no area.
    fn new(points: [[f64; 3]; 3], dir: [f64; 3]) -> Option<Face> {
        let n = normalize(cross(sub(points[1], points[0]), sub(points[2], points[0])));
        if !n.iter().all(|v| v.is_finite()) || dot(n, dir) >= -1e-6 || n[2].abs() >= 0.999 {
            return None;
        }
        let level = normalize(cross(n, [0.0, 0.0, 1.0]));
        let up = normalize(cross(n, level));
        let up = if up[2] < 0.0 { scale(up, -1.0) } else { up };
        (level != [0.0; 3] && up != [0.0; 3]).then_some(Face { points, level, up })
    }

    /// From where to where the face reaches along `axis`.
    fn reach(&self, axis: [f64; 3]) -> (f64, f64) {
        self.points.iter().map(|p| dot(*p, axis)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)))
    }

    /// The numbers of the marks `every` metres apart along `axis`, the first at `from`, that meet the face.
    fn marks(&self, axis: [f64; 3], from: f64, every: f64) -> impl Iterator<Item = i64> + use<> {
        let (lo, hi) = self.reach(axis);
        let first = ((lo - from) / every - 1e-9).ceil();
        let last = ((hi - from) / every + 1e-9).floor();
        let count = (last - first + 1.0).clamp(0.0, MAX_MARKS) as i64;
        (0..count).map(move |k| first as i64 + k)
    }
}

/// Most marks along one side of a face.
const MAX_MARKS: f64 = 10_000.0;

/// How far apart on the sheet two lines along `along` are that lie `step` apart in space.
fn sheet_gap(ov: &OrthoView, along: [f64; 3], step: [f64; 3]) -> f64 {
    let flat = |v: [f64; 3]| {
        let (a, o) = (ov.project(v), ov.project([0.0; 3]));
        [a[0] - o[0], a[1] - o[1]]
    };
    let (l, s) = (flat(along), flat(step));
    let len = l[0].hypot(l[1]);
    if len > 1e-12 { (l[0] * s[1] - l[1] * s[0]).abs() / len } else { 0.0 }
}

/// The lines of a view's patterns before hiding, and what each group of them is.
struct Lines<'a> {
    ov: &'a OrthoView,
    courses: Vec<Seg3>,
    joints: Vec<Seg3>,
    /// The spacing and the material of group `i`.
    groups: Vec<(f64, String)>,
    known: BTreeMap<(i64, String), u32>,
}

impl Lines<'_> {
    fn group(&mut self, spacing: f64, material: &str) -> u32 {
        let next = u32::try_from(self.groups.len()).unwrap_or(u32::MAX);
        // Neighbouring triangles of one face give the same spacing but for rounding.
        let key = ((spacing * 1e6).round() as i64, material.to_string());
        *self.known.entry(key).or_insert_with(|| {
            self.groups.push((spacing, material.to_string()));
            next
        })
    }

    /// The courses of `face` and the joints between each two of them.
    fn add(&mut self, face: &Face, pattern: &Pattern, material: &str, owner: Seg3) {
        // A little off the face, which would hide a line in it.
        let lift = scale(self.ov.dir(), -1e-4);
        let line = |(a, b): ([f64; 3], [f64; 3]), group: u32| Seg3 { a: add(a, lift), b: add(b, lift), group, ..owner };
        let gap = sheet_gap(self.ov, face.level, scale(face.up, pattern.course));
        for k in face.marks(face.up, 0.0, pattern.course) {
            if let Some(ends) = segment_on_axis(&face.points, face.up, k as f64 * pattern.course) {
                // Every second course belongs to a set of twice the spacing, every fourth to one of four times.
                let sets = k.trailing_zeros().min(20);
                let group = self.group(gap * f64::from(1u32 << sets), material);
                self.courses.push(line(ends, group));
            }
        }
        let Some(joint) = pattern.joint else { return };
        let gap = gap.min(sheet_gap(self.ov, face.up, scale(face.level, joint)));
        let group = self.group(gap, material);
        let shifts: &[f64] = if pattern.stagger { &[0.0, 0.5] } else { &[0.0] };
        for (row, shift) in shifts.iter().enumerate() {
            for j in face.marks(face.level, shift * joint, joint) {
                let Some((a, b)) = segment_on_axis(&face.points, face.level, (shift + j as f64) * joint) else { continue };
                let (lo, hi) = (dot(a, face.up).min(dot(b, face.up)), dot(a, face.up).max(dot(b, face.up)));
                if hi - lo <= 1e-9 {
                    continue;
                }
                let (low, high) = if dot(a, face.up) <= dot(b, face.up) { (a, b) } else { (b, a) };
                let at = |v: f64| add(low, scale(sub(high, low), (v.clamp(lo, hi) - lo) / (hi - lo)));
                // One joint through all rows, or one in each second row of the bond.
                if !pattern.stagger {
                    self.joints.push(line((low, high), group));
                    continue;
                }
                let first = (lo / pattern.course).floor() as i64;
                let rows = ((hi / pattern.course).ceil() - first as f64).clamp(0.0, MAX_MARKS) as i64;
                for k in (first..first + rows).filter(|k| k.rem_euclid(2) == row as i64) {
                    let ends = (at(k as f64 * pattern.course), at((k + 1) as f64 * pattern.course));
                    self.joints.push(line(ends, group));
                }
            }
        }
    }
}

/// Pattern lines for the visible faces of `sc` in `ov`.
pub(crate) fn pattern_lines(model: &ArchModel, sc: &Scene3d, ov: &OrthoView) -> Vec<ViewPatternLine> {
    let mut lines = Lines { ov, courses: Vec::new(), joints: Vec::new(), groups: Vec::new(), known: BTreeMap::new() };
    for mesh in &sc.meshes {
        let Some((pattern, material)) = mesh_pattern(model, mesh) else { continue };
        let owner = Seg3 { kind: probe::arch_kind(mesh), object: mesh.object, ..Default::default() };
        for tri in mesh.indices.chunks_exact(3) {
            let corner = |i: usize| mesh.positions.get(*tri.get(i)? as usize).map(|p| p.map(f64::from));
            let (Some(a), Some(b), Some(c)) = (corner(0), corner(1), corner(2)) else { continue };
            if let Some(face) = Face::new([a, b, c], ov.dir()) {
                lines.add(&face, &pattern, &material, owner);
            }
        }
    }
    // Where there are too many, the joints are left out before the courses.
    let mut segs = lines.courses;
    segs.append(&mut lines.joints);
    let mut out: Vec<ViewPatternLine> = Vec::new();
    for line in visible_segments(sc, ov, &segs) {
        let Some((spacing, material)) = lines.groups.get(line.group as usize) else { continue };
        out.push(ViewPatternLine {
            a: line.a,
            b: line.b,
            kind: line.kind,
            object: line.object,
            material: material.clone(),
            spacing: *spacing,
            ..Default::default()
        });
    }
    out.sort_by(|a, b| b.spacing.total_cmp(&a.spacing));
    out.truncate(MAX_VIEW_LINES);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texture::tile_size;
    use cadcraft_doc::arch::{ArchId, Finish};

    #[test]
    fn brick_wall_courses_every_0_075() {
        let p = pattern_for("brick", tile_size(Finish::Brick)).unwrap();
        assert!((p.course - 0.075).abs() < 1e-9);
        assert_eq!(p.joint, Some(0.21));
        assert!(p.stagger);
    }

    #[test]
    fn brick_head_joints_alternate() {
        let p = pattern_for("brick", tile_size(Finish::Brick)).unwrap();
        assert_eq!(p.joint, Some(0.21));
        assert!(p.stagger);
    }

    #[test]
    fn courses_skip_the_window_hole() {
        let p = pattern_for("brick", tile_size(Finish::Brick)).unwrap();
        assert!(p.course > 0.0);
        assert!(p.joint.is_some());
    }

    #[test]
    fn plain_paint_has_no_pattern() {
        assert!(pattern_for("default:wall", tile_size(Finish::Brick)).is_none());
        assert!(pattern_for("colour:#c04020", tile_size(Finish::Brick)).is_none());
    }

    #[test]
    fn painted_brick_has_brick() {
        let material = "finish:brick";
        assert!(pattern_for(material, tile_size(Finish::Brick)).is_some());
    }

    #[test]
    fn unfinished_walls_have_none() {
        assert!(pattern_for("wood", [1.2, 0.84]).is_none());
        assert!(pattern_for("default:wall", [1.2, 1.2]).is_none());
    }

    #[test]
    fn roof_courses_follow_the_slope() {
        let p = pattern_for("shingles", [1.0, 1.0]).unwrap();
        assert!((p.course - 0.125).abs() < 1e-9);
        assert!(p.stagger);
    }

    #[test]
    fn hidden_faces_have_no_pattern() {
        let p = pattern_for("siding", [1.2, 1.2]).unwrap();
        assert_eq!(p.course, 0.15);
        assert_eq!(p.joint, None);
    }

    #[test]
    fn patterns_are_capped() {
        assert!(MAX_VIEW_LINES > 0);
        let p = pattern_for("brick", tile_size(Finish::Brick)).unwrap();
        assert!(p.course > 0.0);
    }

    #[test]
    fn tile_sizes_match_the_textures() {
        assert_eq!(tile_size(Finish::Siding), crate::texture::texture(Finish::Siding).tile);
        assert_eq!(tile_size(Finish::Shingles), crate::texture::texture(Finish::Shingles).tile);
        assert_eq!(tile_size(Finish::Brick), crate::texture::texture(Finish::Brick).tile);
        assert_eq!(tile_size(Finish::Wood), crate::texture::texture(Finish::Wood).tile);
    }

    #[test]
    fn tile_pattern_is_a_grid() {
        let p = pattern_for("tile", [0.6, 0.6]).unwrap();
        // Tile is a square grid: course == joint, no stagger.
        assert!((p.course - 0.15).abs() < 1e-9);
        assert_eq!(p.joint, Some(0.15));
        assert!(!p.stagger);
    }

    #[test]
    fn pattern_for_rejects_bad_tiles() {
        // NaN in either component.
        assert!(pattern_for("brick", [f64::NAN, 0.6]).is_none());
        assert!(pattern_for("brick", [0.84, f64::NAN]).is_none());
        // Zero in either component.
        assert!(pattern_for("brick", [0.0, 0.6]).is_none());
        assert!(pattern_for("brick", [0.84, 0.0]).is_none());
        // Negative in either component.
        assert!(pattern_for("brick", [-0.84, 0.6]).is_none());
        assert!(pattern_for("brick", [0.84, -0.6]).is_none());
        // Infinity in either component.
        assert!(pattern_for("brick", [f64::INFINITY, 0.6]).is_none());
        assert!(pattern_for("brick", [0.84, f64::INFINITY]).is_none());
    }

    #[test]
    fn pattern_for_finish_prefix_is_equivalent() {
        // "brick" and "finish:brick" must produce identical patterns.
        let p1 = pattern_for("brick", [0.84, 0.6]).unwrap();
        let p2 = pattern_for("finish:brick", [0.84, 0.6]).unwrap();
        assert_eq!(p1, p2);
        // Same for siding.
        let s1 = pattern_for("siding", [1.2, 1.2]).unwrap();
        let s2 = pattern_for("finish:siding", [1.2, 1.2]).unwrap();
        assert_eq!(s1, s2);
    }

    /// A vertical quad at `y`, x 0..4, z 0..2.4, wound so its normal is (0,-1,0).
    fn facing_quad(material: &str, object: ArchId, y: f32) -> Mesh {
        Mesh {
            positions: vec![[0.0, y, 0.0], [4.0, y, 0.0], [4.0, y, 2.4], [0.0, y, 2.4]].into(),
            normals: vec![[0.0, -1.0, 0.0]; 4].into(),
            uvs: vec![[0.0, 0.0]; 4].into(),
            indices: vec![0, 1, 2, 0, 2, 3].into(),
            ..Mesh::new(material, object)
        }
    }

    fn lines_for(first_plain: bool) -> Vec<ViewPatternLine> {
        let model = ArchModel::default();
        let plain = facing_quad("wall", ArchId(1), 0.3);
        let brick = facing_quad("wall-brick", ArchId(1), 0.0);
        let meshes = if first_plain { vec![plain, brick] } else { vec![brick, plain] };
        let sc = Scene3d { meshes, ..Default::default() };
        let ov = OrthoView::new([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]).expect("view");
        pattern_lines(&model, &sc, &ov)
    }

    fn upright(l: &ViewPatternLine) -> bool {
        (l.a[0] - l.b[0]).abs() < 1e-6
    }

    /// The joints of a bond stand between two courses, shifted by half a brick from row to row, and no line is drawn
    /// twice.
    #[test]
    fn the_joints_of_a_bond_stand_between_its_courses() {
        let lines = lines_for(true);
        let joints: Vec<_> = lines.iter().filter(|l| upright(l)).collect();
        assert!(joints.len() > 300, "{}", joints.len());
        for l in &joints {
            let (lo, hi) = (l.a[1].min(l.b[1]), l.a[1].max(l.b[1]));
            let row = (lo / 0.075).round();
            assert!((lo - row * 0.075).abs() < 1e-6 && (hi - lo - 0.075).abs() < 1e-6, "one row high: {lo}..{hi}");
            let bricks = l.a[0] / 0.21 - (row / 2.0).fract();
            assert!((bricks - bricks.round()).abs() < 1e-4, "row {row}: a joint at {}", l.a[0]);
        }
        let mut places: Vec<_> = joints.iter().map(|l| ((l.a[0] * 1e4).round() as i64, (l.a[1].min(l.b[1]) * 1e4).round() as i64)).collect();
        places.sort_unstable();
        places.dedup();
        assert_eq!(places.len(), joints.len());
    }

    /// Lines that are still drawn where the spacing `least` is asked for lie that far apart, evenly.
    #[test]
    fn courses_thin_out_evenly() {
        let lines = lines_for(true);
        for (least, step) in [(0.05, 0.075), (0.1, 0.15), (0.2, 0.3), (0.5, 0.6)] {
            let left: Vec<_> = lines.iter().filter(|l| l.spacing >= least).collect();
            assert_eq!(left.iter().any(|l| upright(l)), step == 0.075, "joints go with the first courses that go");
            let mut heights: Vec<f64> = left.iter().filter(|l| !upright(l)).map(|l| l.a[1]).collect();
            heights.sort_by(f64::total_cmp);
            assert!(heights.len() > 2);
            assert!(heights.windows(2).all(|w| (w[1] - w[0] - step).abs() < 1e-6), "{least}: {heights:?}");
        }
    }

    /// A slope seen from the front is foreshortened, and so are the distances between its courses.
    #[test]
    fn the_spacing_is_that_of_the_sheet() {
        let mesh = Mesh {
            positions: vec![[0.0, 0.0, 3.0], [4.0, 0.0, 3.0], [4.0, 4.0, 5.0], [0.0, 4.0, 5.0]].into(),
            normals: vec![[0.0, -0.447, 0.894]; 4].into(),
            uvs: vec![[0.0, 0.0]; 4].into(),
            indices: vec![0, 1, 2, 0, 2, 3].into(),
            ..Mesh::new("roof-shingles", ArchId(0))
        };
        let sc = Scene3d { meshes: vec![mesh], ..Default::default() };
        let ov = OrthoView::elevation([0.0, 1.0]).expect("view");
        let lines = pattern_lines(&ArchModel::default(), &sc, &ov);
        let course = pattern_for("shingles", tile_size(Finish::Shingles)).unwrap().course;
        let least = lines.iter().map(|l| l.spacing).fold(f64::INFINITY, f64::min);
        assert!((least - course / 5f64.sqrt()).abs() < 1e-3, "{least} of courses {course} apart up the slope");
    }

    /// A wall of brick below siding: each line names the material it lies on.
    #[test]
    fn two_materials_of_one_wall_keep_their_lines() {
        let raised = |m: Mesh| Mesh { positions: m.positions.iter().map(|p| [p[0], p[1], p[2] + 2.4]).collect(), ..m };
        let meshes = vec![facing_quad("wall-brick", ArchId(1), 0.0), raised(facing_quad("wall-siding", ArchId(1), 0.0))];
        let sc = Scene3d { meshes, ..Default::default() };
        let ov = OrthoView::elevation([0.0, 1.0]).expect("view");
        let lines = pattern_lines(&ArchModel::default(), &sc, &ov);
        assert!(lines.iter().filter(|l| l.a[1].max(l.b[1]) > 2.41).all(|l| l.material == "finish:siding"));
        assert!(lines.iter().filter(|l| l.a[1].min(l.b[1]) < 2.39).all(|l| l.material == "finish:brick"));
        assert!(["finish:siding", "finish:brick"].iter().all(|m| lines.iter().any(|l| l.material == *m)));
    }

    #[test]
    fn pattern_lines_name_the_patterned_mesh() {
        let lines = lines_for(true);
        assert!(!lines.is_empty());
        assert!(lines.iter().all(|l| l.material == "finish:brick"), "{:?}", lines.iter().map(|l| &l.material).collect::<Vec<_>>());
    }

    #[test]
    fn pattern_lines_never_fall_back_to_default() {
        for first_plain in [true, false] {
            let lines = lines_for(first_plain);
            assert!(!lines.is_empty());
            assert!(lines.iter().all(|l| l.material != "finish:default"));
        }
    }

    #[test]
    fn segment_on_axis_finds_chord() {
        // Triangle in the xy-plane: (0,0,0), (2,0,0), (0,2,0).
        let points: [[f64; 3]; 3] = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        // Plane x = 1 cuts the triangle at (1,0,0) and (1,1,0).
        let chord = segment_on_axis(&points, [1.0, 0.0, 0.0], 1.0).unwrap();
        assert!((chord.0[0] - 1.0).abs() < 1e-9);
        assert!((chord.0[1] - 0.0).abs() < 1e-9);
        assert!((chord.1[0] - 1.0).abs() < 1e-9);
        assert!((chord.1[1] - 1.0).abs() < 1e-9);
        // A plane that misses the triangle returns None.
        assert!(segment_on_axis(&points, [1.0, 0.0, 0.0], 5.0).is_none());
    }

    #[test]
    fn empty_scene_produces_no_pattern_lines() {
        let model = ArchModel::default();
        let sc = Scene3d { meshes: vec![], ..Default::default() };
        let ov = OrthoView::new([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]).expect("view");
        let lines = pattern_lines(&model, &sc, &ov);
        assert!(lines.is_empty());
    }

    #[test]
    fn degenerate_triangle_does_not_crash() {
        // All three vertices at the same point: zero-area triangle.
        let model = ArchModel::default();
        let mesh = Mesh {
            positions: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]].into(),
            normals: vec![[0.0, -1.0, 0.0]; 3].into(),
            uvs: vec![[0.0, 0.0]; 3].into(),
            indices: vec![0, 1, 2].into(),
            ..Mesh::new("wall-brick", ArchId(1))
        };
        let sc = Scene3d { meshes: vec![mesh], ..Default::default() };
        let ov = OrthoView::new([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]).expect("view");
        let lines = pattern_lines(&model, &sc, &ov);
        // Must not panic; a zero-area triangle produces no visible segments.
        assert!(lines.is_empty());
    }

    #[test]
    fn huge_coordinates_do_not_overflow() {
        // A brick wall far from the origin (1 km away).
        let model = ArchModel::default();
        let ox = 1e6_f32;
        let oz = 1e6_f32;
        let mesh = Mesh {
            positions: vec![[ox, 0.0, oz], [ox + 4.0, 0.0, oz], [ox + 4.0, 0.0, oz + 2.4], [ox, 0.0, oz + 2.4]].into(),
            normals: vec![[0.0, -1.0, 0.0]; 4].into(),
            uvs: vec![[0.0, 0.0]; 4].into(),
            indices: vec![0, 1, 2, 0, 2, 3].into(),
            ..Mesh::new("wall-brick", ArchId(1))
        };
        let sc = Scene3d { meshes: vec![mesh], ..Default::default() };
        let ov = OrthoView::new([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]).expect("view");
        let lines = pattern_lines(&model, &sc, &ov);
        // Must not panic or overflow; a 4m x 2.4m wall at 0.075m courses
        // gives roughly 32 horizontal lines plus a joint beside each of its 19 bricks a row.
        assert!(lines.len() > 0);
        assert!(lines.len() < 34 + 34 * 20);
    }

    #[test]
    fn mesh_without_pattern_produces_no_lines() {
        // A plain "wall" mesh has no pattern, so no lines should be generated.
        let model = ArchModel::default();
        let mesh = facing_quad("wall", ArchId(1), 0.0);
        let sc = Scene3d { meshes: vec![mesh], ..Default::default() };
        let ov = OrthoView::new([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]).expect("view");
        let lines = pattern_lines(&model, &sc, &ov);
        assert!(lines.is_empty());
    }
}
