//! Door leaves built from members: slab, panelled, glazed and half-glazed.
//!
//! Pure geometry with no model access: a [`LeafFrame`] places the leaf in space and
//! [`leaf_meshes`] returns closed boxes grouped by material. Stiles and rails run the full
//! thickness; panel fields are recessed from each face; glass sits on the mid-plane. Every
//! member is its own closed solid, so each mesh passes [`Mesh::is_manifold`].

use cadcraft_doc::ArchId;
use cadcraft_doc::arch::LeafKind;
use cadcraft_geom::Vec3;

use crate::mesh::Mesh;

/// Width of a stile and of the top rail, in metres.
const STILE: f64 = 0.12;
/// Height of the bottom rail.
const BOTTOM_RAIL: f64 = 0.20;
/// Height of a mid rail.
const MID_RAIL: f64 = 0.12;
/// How far a panel field sits back from each face. Crate-internal so the opening's tests can read
/// the recess the leaf meshes must honour in the model.
pub(crate) const RECESS: f64 = 0.008;
/// Thickness of a glass pane.
const GLASS: f64 = 0.006;
/// A panelled leaf taller than this gets a mid rail.
const MID_RAIL_ABOVE: f64 = 1.5;
/// Where the mid rail of a tall panelled leaf is centred, as a fraction of the height.
const MID_RAIL_AT: f64 = 0.45;
/// The smallest field or pane worth building; a leaf with less room is a slab.
const MIN_FIELD: f64 = 0.05;

/// Where a door leaf stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeafFrame {
    /// The bottom of the leaf's hinge-side edge, on its mid-plane.
    pub origin: Vec3,
    /// Unit vector across the leaf.
    pub along: Vec3,
    /// Unit vector through the leaf.
    pub normal: Vec3,
    /// Size across the leaf.
    pub width: f64,
    /// Size up the leaf.
    pub height: f64,
    /// Size through the leaf.
    pub thickness: f64,
}

/// A glass pane of a leaf: a thin box on the leaf's mid-plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    /// The bottom of the pane's hinge-side edge, on the mid-plane.
    pub origin: Vec3,
    /// Unit vector across the pane.
    pub along: Vec3,
    /// Unit vector through the pane.
    pub normal: Vec3,
    /// Size across the pane.
    pub width: f64,
    /// Size up the pane.
    pub height: f64,
    /// Size through the pane.
    pub thickness: f64,
}

/// A rectangle in leaf coordinates: `u` across, `v` up.
#[derive(Clone, Copy)]
struct Rect {
    u0: f64,
    u1: f64,
    v0: f64,
    v1: f64,
}

/// The members, recessed fields and glass of one leaf, in leaf coordinates.
#[derive(Default)]
struct Layout {
    members: Vec<Rect>,
    fields: Vec<Rect>,
    glass: Vec<Rect>,
}

impl LeafFrame {
    /// A leaf box standing at `origin` — the bottom of its hinge-side edge, on the leaf's mid-plane
    /// — with `along` across it, `normal` through it, and the given size in metres.
    pub fn new(origin: Vec3, along: Vec3, normal: Vec3, width: f64, height: f64, thickness: f64) -> Self {
        LeafFrame { origin, along, normal, width, height, thickness }
    }

    /// The up direction, or `None` when the frame is degenerate or not finite.
    fn up(&self) -> Option<Vec3> {
        let ok = self.origin.is_finite()
            && self.along.is_finite()
            && self.normal.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.thickness.is_finite()
            && self.width > 1e-6
            && self.height > 1e-6
            && self.thickness > 1e-6
            && self.along.len() > 0.5
            && self.normal.len() > 0.5;
        if !ok {
            return None;
        }
        // A zero cross (along parallel to normal) must be rejected before normalising: a zero
        // vector normalises to NaN, which every length guard below would silently accept.
        let cross = self.along.cross(self.normal);
        if cross.len() < 0.5 {
            return None;
        }
        let up = cross.normalized();
        Some(if up.z < 0.0 { -up } else { up })
    }

    /// The point at `u` across, `v` up and `w` through the leaf.
    fn at(&self, up: Vec3, u: f64, v: f64, w: f64) -> Vec3 {
        self.origin + self.along * u + up * v + self.normal * w
    }
}

/// A rectangle of `[u0, u1] x [v0, v1]`, or `None` when it is thinner than [`MIN_FIELD`].
fn rect(u0: f64, u1: f64, v0: f64, v1: f64) -> Option<Rect> {
    (u1 - u0 >= MIN_FIELD && v1 - v0 >= MIN_FIELD).then_some(Rect { u0, u1, v0, v1 })
}

/// A rail spanning the band `[v0, v1]` between the stiles.
fn member(f: &LeafFrame, v0: f64, v1: f64) -> Rect {
    Rect { u0: STILE, u1: f.width - STILE, v0, v1 }
}

/// How the leaf divides into members, fields and glass. `None` means build a plain slab.
fn layout(f: &LeafFrame, leaf: LeafKind) -> Option<Layout> {
    let (w, h) = (f.width, f.height);
    let top = h - STILE;
    let (iu0, iu1) = (STILE, w - STILE);
    let mut l = Layout::default();
    l.members.push(Rect { u0: 0.0, u1: STILE, v0: 0.0, v1: h });
    l.members.push(Rect { u0: w - STILE, u1: w, v0: 0.0, v1: h });
    l.members.push(member(f, 0.0, BOTTOM_RAIL));
    l.members.push(member(f, top, h));
    match leaf {
        LeafKind::Panelled => {
            if h > MID_RAIL_ABOVE {
                let (m0, m1) = (MID_RAIL_AT * h - MID_RAIL / 2.0, MID_RAIL_AT * h + MID_RAIL / 2.0);
                l.members.push(member(f, m0, m1));
                l.fields.push(rect(iu0, iu1, BOTTOM_RAIL, m0)?);
                l.fields.push(rect(iu0, iu1, m1, top)?);
            } else {
                l.fields.push(rect(iu0, iu1, BOTTOM_RAIL, top)?);
            }
        }
        LeafKind::Glazed => l.glass.push(rect(iu0, iu1, BOTTOM_RAIL, top)?),
        LeafKind::HalfGlazed => {
            // The mid rail is centred on half the leaf's height. A leaf too short to hold a band
            // between the bottom rail and the top rail has no room for it: its members would
            // overlap and the bottom rail would not stand at the full thickness, so the leaf is a
            // slab instead.
            let (m0, m1) = (0.5 * h - MID_RAIL / 2.0, 0.5 * h + MID_RAIL / 2.0);
            if m0 < BOTTOM_RAIL || m1 > top {
                return None;
            }
            l.members.push(member(f, m0, m1));
            l.fields.push(rect(iu0, iu1, BOTTOM_RAIL, m0)?);
            l.glass.push(rect(iu0, iu1, m1, top)?);
        }
        _ => return None,
    }
    Some(l)
}

/// Append a closed box with its own flat-shaded faces. `u`, `v` and `w` are the ranges across,
/// up and through the leaf. Nothing is added for an empty or non-finite box.
fn push_box(mesh: &mut Mesh, f: &LeafFrame, up: Vec3, u: (f64, f64), v: (f64, f64), w: (f64, f64)) {
    let r = [u, v, w];
    if r.iter().any(|(a, b)| !a.is_finite() || !b.is_finite() || b - a <= 1e-9) {
        return;
    }
    let dirs = [f.along, up, f.normal];
    for axis in 0..3 {
        let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
        for hi in [false, true] {
            let fixed = if hi { r[axis].1 } else { r[axis].0 };
            let corner = |pb: f64, pc: f64| {
                let mut t = [0.0; 3];
                t[axis] = fixed;
                t[b] = pb;
                t[c] = pc;
                f.at(up, t[0], t[1], t[2])
            };
            let mut quad = [corner(r[b].0, r[c].0), corner(r[b].1, r[c].0), corner(r[b].1, r[c].1), corner(r[b].0, r[c].1)];
            let want = if hi { dirs[axis] } else { -dirs[axis] };
            if (quad[1] - quad[0]).cross(quad[2] - quad[0]).dot(want) < 0.0 {
                quad.reverse();
            }
            let n = [want.x as f32, want.y as f32, want.z as f32];
            let base = mesh.positions.len() as u32;
            for p in quad {
                mesh.positions.push([p.x as f32, p.y as f32, p.z as f32]);
                mesh.normals.push(n);
                mesh.uvs.push([p.x as f32, p.z as f32]);
            }
            mesh.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
}

/// The meshes of one door leaf, as `(material, mesh)`: `{prefix}-leaf` for the wood and
/// `{prefix}-glass` for any glass. Each mesh is a set of closed boxes. [`LeafKind::None`] gives
/// nothing; the overhead kinds and a leaf too small for its fields give a slab; a frame that is
/// not finite or has no size gives nothing.
pub fn leaf_meshes(f: &LeafFrame, leaf: LeafKind, prefix: &str, id: u32) -> Vec<(String, Mesh)> {
    let Some(up) = f.up() else { return Vec::new() };
    if leaf == LeafKind::None {
        return Vec::new();
    }
    let leaf_name = format!("{prefix}-leaf");
    let mut wood = Mesh::new(&leaf_name, ArchId(id));
    let half = f.thickness / 2.0;
    let Some(l) = layout(f, leaf) else {
        push_box(&mut wood, f, up, (0.0, f.width), (0.0, f.height), (-half, half));
        return vec![(leaf_name, wood)];
    };
    for m in &l.members {
        push_box(&mut wood, f, up, (m.u0, m.u1), (m.v0, m.v1), (-half, half));
    }
    // A leaf thinner than twice the recess would give its fields a negative thickness and they
    // would vanish without a trace; keep them positive and inside the leaf's own thickness so a
    // panel field is always a closed box.
    let field_half = ((f.thickness - 2.0 * RECESS) / 2.0).max(GLASS / 2.0).min(f.thickness / 2.0);
    for r in &l.fields {
        push_box(&mut wood, f, up, (r.u0, r.u1), (r.v0, r.v1), (-field_half, field_half));
    }
    let mut out = vec![(leaf_name, wood)];
    if !l.glass.is_empty() {
        let glass_name = format!("{prefix}-glass");
        let mut glass = Mesh::new(&glass_name, ArchId(id));
        for r in &l.glass {
            push_box(&mut glass, f, up, (r.u0, r.u1), (r.v0, r.v1), (-GLASS / 2.0, GLASS / 2.0));
        }
        out.push((glass_name, glass));
    }
    out
}

/// The glass panes of a leaf, so inspection agrees with [`leaf_meshes`].
pub fn leaf_panes(f: &LeafFrame, leaf: LeafKind) -> Vec<Pane> {
    let Some(up) = f.up() else { return Vec::new() };
    let Some(l) = layout(f, leaf) else { return Vec::new() };
    l.glass
        .iter()
        .map(|r| Pane {
            origin: f.at(up, r.u0, r.v0, 0.0),
            along: f.along,
            normal: f.normal,
            width: r.u1 - r.u0,
            height: r.v1 - r.v0,
            thickness: GLASS,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(height: f64) -> LeafFrame {
        LeafFrame {
            origin: Vec3::new(1.0, 2.0, 0.0),
            along: Vec3::new(1.0, 0.0, 0.0),
            normal: Vec3::new(0.0, 1.0, 0.0),
            width: 0.9,
            height,
            thickness: 0.04,
        }
    }

    fn mesh_of<'a>(parts: &'a [(String, Mesh)], material: &str) -> Option<&'a Mesh> {
        parts.iter().find(|(m, _)| m == material).map(|(_, mesh)| mesh)
    }

    #[test]
    fn slab_leaf_is_one_closed_box() {
        let f = frame(2.1);
        let parts = leaf_meshes(&f, LeafKind::Slab, "door", 7);
        assert_eq!(parts.len(), 1);
        let (material, mesh) = &parts[0];
        assert_eq!(material, "door-leaf");
        assert_eq!(mesh.triangle_count(), 12);
        assert!(mesh.is_manifold());
        let b = mesh.bounds();
        assert!((b.max[0] - b.min[0] - 0.9).abs() < 1e-4);
        assert!((b.max[1] - b.min[1] - 0.04).abs() < 1e-4);
        assert!((b.max[2] - b.min[2] - 2.1).abs() < 1e-4);
    }

    #[test]
    fn panelled_leaf_fields_are_recessed_on_both_faces() {
        let f = frame(2.1);
        let parts = leaf_meshes(&f, LeafKind::Panelled, "door", 1);
        assert_eq!(parts.len(), 1, "no glass in a panelled leaf");
        let mesh = &parts[0].1;
        let y = |p: &[f32; 3]| p[1] - 2.0;
        let face = mesh.positions.iter().map(|p| y(p).abs()).fold(0.0f32, f32::max);
        assert!((face - 0.02).abs() < 1e-4, "members are full thickness");
        let recessed = |sign: f32| mesh.positions.iter().any(|p| (y(p) - sign * 0.012).abs() < 1e-4);
        assert!(recessed(1.0) && recessed(-1.0), "fields sit 0.008 back from each face");
        // Members at full thickness plus fields: more than the four frame boxes.
        assert!(mesh.triangle_count() > 4 * 12);
        assert!(mesh.is_manifold());
        // A tall leaf has a mid rail and a second field; a short one does not.
        let short = leaf_meshes(&frame(1.4), LeafKind::Panelled, "door", 1);
        assert!(mesh.triangle_count() > short[0].1.triangle_count());
    }

    #[test]
    fn glazed_leaf_has_one_pane_in_a_frame() {
        let f = frame(2.1);
        let parts = leaf_meshes(&f, LeafKind::Glazed, "door", 1);
        let glass = mesh_of(&parts, "door-glass").expect("glass");
        assert_eq!(glass.triangle_count(), 12, "one pane");
        let g = glass.bounds();
        assert!((g.max[1] - g.min[1] - 0.006).abs() < 1e-4);
        assert!(((g.min[1] + g.max[1]) / 2.0 - 2.0).abs() < 1e-4, "on the mid-plane");
        let wood = mesh_of(&parts, "door-leaf").expect("frame");
        assert_eq!(wood.triangle_count(), 4 * 12, "two stiles and two rails");
        assert!(g.min[0] >= 1.0 + 0.12 - 1e-4 && g.max[0] <= 1.9 - 0.12 + 1e-4, "inside the stiles");
        assert!(g.min[2] >= 0.2 - 1e-4 && g.max[2] <= 2.1 - 0.12 + 1e-4, "between the rails");
        assert_eq!(leaf_panes(&f, LeafKind::Glazed).len(), 1);
    }

    #[test]
    fn half_glazed_leaf_has_glass_only_above_the_middle() {
        let f = frame(2.1);
        let parts = leaf_meshes(&f, LeafKind::HalfGlazed, "door", 1);
        let glass = mesh_of(&parts, "door-glass").expect("glass");
        assert!(glass.bounds().min[2] >= 0.5 * 2.1, "glass starts above the middle");
        let wood = mesh_of(&parts, "door-leaf").expect("wood");
        let field_below = wood.positions.iter().any(|p| (p[1] - 2.0).abs() < 0.0121 && (p[1] - 2.0).abs() > 0.0119 && p[2] < 1.0);
        assert!(field_below, "a recessed field fills the lower half");
        let panes = leaf_panes(&f, LeafKind::HalfGlazed);
        assert_eq!(panes.len(), 1);
        assert!(panes[0].origin.z >= 0.5 * 2.1);
    }

    #[test]
    fn every_leaf_mesh_is_closed() {
        let kinds = [LeafKind::Slab, LeafKind::Panelled, LeafKind::Glazed, LeafKind::HalfGlazed, LeafKind::Sectional, LeafKind::OnePiece];
        let slanted = LeafFrame {
            origin: Vec3::new(3.3, -1.7, 0.4),
            along: Vec3::new(0.6, 0.8, 0.0),
            normal: Vec3::new(-0.8, 0.6, 0.0),
            width: 0.813,
            height: 2.032,
            thickness: 0.045,
        };
        for f in [frame(2.1), frame(1.2), slanted] {
            for kind in kinds {
                let parts = leaf_meshes(&f, kind, "d", 3);
                assert!(!parts.is_empty(), "{kind:?}");
                for (material, mesh) in &parts {
                    assert!(mesh.is_manifold(), "{kind:?} {material}");
                    assert!(!mesh.positions.is_empty());
                }
                let again = leaf_meshes(&f, kind, "d", 3);
                for ((_, a), (_, b)) in parts.iter().zip(&again) {
                    assert!(a.positions == b.positions && a.indices == b.indices, "deterministic");
                }
            }
        }
        assert!(leaf_meshes(&frame(2.1), LeafKind::None, "d", 3).is_empty());
        let bad = LeafFrame { width: f64::NAN, ..frame(2.1) };
        assert!(leaf_meshes(&bad, LeafKind::Slab, "d", 3).is_empty());
    }

    /// `along` parallel to `normal` leaves no up direction: the cross product is zero and must be
    /// rejected, never normalised to NaN.
    #[test]
    fn a_leaf_with_parallel_or_zero_axes_gives_no_meshes() {
        let parallel = LeafFrame { along: Vec3::new(1.0, 0.0, 0.0), normal: Vec3::new(1.0, 0.0, 0.0), ..frame(2.1) };
        let anti = LeafFrame { along: Vec3::new(1.0, 0.0, 0.0), normal: Vec3::new(-1.0, 0.0, 0.0), ..frame(2.1) };
        let zero = LeafFrame { normal: Vec3::new(0.0, 0.0, 0.0), ..frame(2.1) };
        let kinds = [LeafKind::Slab, LeafKind::Panelled, LeafKind::Glazed, LeafKind::HalfGlazed];
        for f in [parallel, anti, zero] {
            for kind in kinds {
                let parts = leaf_meshes(&f, kind, "door", 11);
                assert!(parts.is_empty(), "{kind:?} must be rejected, not built from NaN");
                assert!(leaf_panes(&f, kind).is_empty(), "{kind:?} panes");
            }
        }
    }

    /// Hostile sizes: non-finite, negative and zero dimensions are rejected outright.
    #[test]
    fn hostile_sizes_give_no_meshes_and_no_panes() {
        let cases = [
            LeafFrame { origin: Vec3::new(f64::NAN, 0.0, 0.0), ..frame(2.1) },
            LeafFrame { along: Vec3::new(f64::INFINITY, 0.0, 0.0), ..frame(2.1) },
            LeafFrame { width: f64::INFINITY, ..frame(2.1) },
            LeafFrame { height: f64::NEG_INFINITY, ..frame(2.1) },
            LeafFrame { thickness: f64::NAN, ..frame(2.1) },
            LeafFrame { width: -0.9, height: -2.1, ..frame(2.1) },
            LeafFrame { thickness: 0.0, ..frame(2.1) },
        ];
        for f in cases {
            for kind in [LeafKind::Slab, LeafKind::Panelled, LeafKind::Glazed] {
                let parts = leaf_meshes(&f, kind, "door", 12);
                assert!(parts.is_empty(), "{kind:?} with a hostile frame");
                assert!(leaf_panes(&f, kind).is_empty(), "{kind:?} panes");
            }
        }
    }

    /// A leaf thinner than twice the recess must still build its panel fields as closed boxes
    /// rather than dropping them, and the field stays inside the leaf's own thickness.
    #[test]
    fn a_leaf_thinner_than_the_recess_keeps_its_panel_fields() {
        let thin = LeafFrame { thickness: 0.01, ..frame(2.1) };
        let parts = leaf_meshes(&thin, LeafKind::Panelled, "door", 13);
        assert_eq!(parts.len(), 1, "no glass in a panelled leaf");
        let mesh = &parts[0].1;
        assert!(mesh.triangle_count() > 4 * 12, "the panel fields must be built, got {}", mesh.triangle_count());
        assert!(mesh.is_manifold());
        let reach = mesh.positions.iter().map(|p| (p[1] - 2.0).abs()).fold(0.0f32, f32::max);
        assert!((reach - 0.005).abs() < 1e-4, "nothing sticks out past the leaf faces: {reach}");
    }

    /// The panes `leaf_panes` reports are the glass mesh `leaf_meshes` builds: same size, same
    /// bottom hinge-side corner, on the leaf's mid-plane.
    #[test]
    fn panes_match_the_glass_mesh() {
        let f = frame(2.1);

        let glazed = leaf_meshes(&f, LeafKind::Glazed, "door", 14);
        let glass = mesh_of(&glazed, "door-glass").expect("glass");
        let panes = leaf_panes(&f, LeafKind::Glazed);
        assert_eq!(panes.len(), 1);
        let b = glass.bounds();
        let p = panes[0];
        assert!((p.width - (b.max[0] - b.min[0])).abs() < 1e-4, "width {} vs {}", p.width, b.max[0] - b.min[0]);
        assert!((p.height - (b.max[2] - b.min[2])).abs() < 1e-4, "height {} vs {}", p.height, b.max[2] - b.min[2]);
        assert!((p.thickness - GLASS).abs() < 1e-9, "pane thickness {}", p.thickness);
        assert!(
            (p.origin.x - b.min[0]).abs() < 1e-4 && (p.origin.z - b.min[2]).abs() < 1e-4,
            "pane origin {} {} vs {} {}",
            p.origin.x,
            p.origin.z,
            b.min[0],
            b.min[2]
        );
        assert!((p.origin.y - 2.0).abs() < 1e-9, "the pane sits on the mid-plane");
        assert!((b.min[2] - 0.20).abs() < 1e-4, "glass starts at the bottom rail");

        let half = leaf_meshes(&f, LeafKind::HalfGlazed, "door", 15);
        let glass = mesh_of(&half, "door-glass").expect("glass");
        let panes = leaf_panes(&f, LeafKind::HalfGlazed);
        assert_eq!(panes.len(), 1);
        let b = glass.bounds();
        let p = panes[0];
        assert!((p.width - (b.max[0] - b.min[0])).abs() < 1e-4);
        assert!((p.height - (b.max[2] - b.min[2])).abs() < 1e-4);
        assert!((b.min[2] - (0.5 * 2.1 + MID_RAIL / 2.0)).abs() < 1e-4, "glass starts above the mid rail");
    }

    /// Legal but awkward sizes: a leaf narrower than two stiles falls back to a slab, and a very
    /// large but finite leaf stays closed and deterministic.
    #[test]
    fn awkward_sizes_stay_closed_and_deterministic() {
        let narrow = LeafFrame { width: 0.2, ..frame(2.1) };
        for kind in [LeafKind::Panelled, LeafKind::Glazed, LeafKind::HalfGlazed] {
            let parts = leaf_meshes(&narrow, kind, "door", 16);
            assert_eq!(parts.len(), 1, "{kind:?} has no room for a field or a pane, so it is a slab");
            assert!(!parts[0].1.positions.is_empty(), "{kind:?}");
            assert!(parts[0].1.is_manifold(), "{kind:?}");
        }

        let big = LeafFrame { width: 1.2e6, height: 2.4e6, thickness: 0.06, ..frame(2.1) };
        let parts = leaf_meshes(&big, LeafKind::Panelled, "door", 17);
        assert!(!parts.is_empty());
        for (_, mesh) in &parts {
            assert!(mesh.is_manifold());
            assert!(mesh.positions.iter().all(|p| p.iter().all(|v| v.is_finite())), "every position finite");
        }
        let b = parts[0].1.bounds();
        assert!((b.max[0] - b.min[0] - 1.2e6).abs() < 1.0, "width {}", b.max[0] - b.min[0]);
        assert!((b.max[2] - b.min[2] - 2.4e6).abs() < 1.0, "height {}", b.max[2] - b.min[2]);

        let again = leaf_meshes(&big, LeafKind::Panelled, "door", 17);
        for ((_, a), (_, c)) in parts.iter().zip(&again) {
            assert_eq!(a.positions, c.positions);
            assert_eq!(a.indices, c.indices);
        }
    }

    /// The materials are named from the prefix the caller passed and every mesh carries the id it
    /// was asked for, so two leaves of the same opening never share a material or an object.
    #[test]
    fn a_custom_prefix_names_the_materials_and_carries_the_id() {
        let f = frame(2.1);
        let glazed = leaf_meshes(&f, LeafKind::Glazed, "swing-left", 42);
        let names: Vec<&str> = glazed.iter().map(|(m, _)| m.as_str()).collect();
        assert_eq!(names, vec!["swing-left-leaf", "swing-left-glass"]);
        for (_, mesh) in &glazed {
            assert_eq!(mesh.object, ArchId(42));
            assert!(!mesh.positions.is_empty());
        }

        let half = leaf_meshes(&f, LeafKind::HalfGlazed, "swing", 43);
        assert_eq!(half.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(), vec!["swing-leaf", "swing-glass"]);
        assert_eq!(half[0].1.object, ArchId(43));

        // A slab has no glass mesh whatever the prefix.
        let slab = leaf_meshes(&f, LeafKind::Slab, "swing", 44);
        assert_eq!(slab.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(), vec!["swing-leaf"]);
        assert_eq!(slab[0].1.object, ArchId(44));
    }

    /// A recessed panel field stays inside the stiles and rails: the members alone set the leaf's
    /// outline, so a field never reaches past the frame it is hung in.
    #[test]
    fn panelled_fields_stay_inside_the_stiles_and_rails() {
        let f = frame(2.1);
        let parts = leaf_meshes(&f, LeafKind::Panelled, "door", 21);
        let mesh = &parts[0].1;
        let recessed: Vec<&[f32; 3]> = mesh.positions.iter().filter(|p| ((p[1] - 2.0).abs() - 0.012).abs() < 1e-4).collect();
        assert!(!recessed.is_empty(), "both panel fields must be built");
        // The mesh positions are f32, so the frame bounds are brought to f32 for the comparison.
        let (u0, u1) = ((f.origin.x + STILE) as f32, (f.origin.x + f.width - STILE) as f32);
        let (v0, v1) = (BOTTOM_RAIL as f32, (f.height - STILE) as f32);
        let slack = 1e-3f32;
        for p in recessed {
            assert!(p[0] >= u0 - slack && p[0] <= u1 + slack, "field past a stile: {}", p[0]);
            assert!(p[2] >= v0 - slack && p[2] <= v1 + slack, "field past a rail: {}", p[2]);
        }
        let b = mesh.bounds();
        assert!((b.max[0] - b.min[0] - f.width).abs() < 1e-4, "outline width {}", b.max[0] - b.min[0]);
        assert!((b.max[2] - b.min[2] - f.height).abs() < 1e-4, "outline height {}", b.max[2] - b.min[2]);
    }

    /// A leaf whose size sits exactly on the frame's acceptance limit is rejected outright, and one
    /// just above it has no room for a field or a pane and falls back to a single closed box.
    #[test]
    fn a_leaf_at_the_acceptance_limit_is_rejected_and_just_above_it_is_a_slab() {
        let kinds = [LeafKind::Slab, LeafKind::Panelled, LeafKind::Glazed, LeafKind::HalfGlazed];
        let limit = LeafFrame { width: 1e-6, ..frame(2.1) };
        for kind in kinds {
            assert!(leaf_meshes(&limit, kind, "door", 31).is_empty(), "{kind:?} at the width limit");
            assert!(leaf_panes(&limit, kind).is_empty(), "{kind:?} panes at the width limit");
        }
        let short = LeafFrame { height: 1e-6, ..frame(2.1) };
        for kind in kinds {
            assert!(leaf_meshes(&short, kind, "door", 31).is_empty(), "{kind:?} at the height limit");
        }

        let above = LeafFrame { width: 1.001e-6, ..frame(2.1) };
        let parts = leaf_meshes(&above, LeafKind::Panelled, "door", 32);
        assert_eq!(parts.len(), 1, "no room for a field, so a slab");
        let mesh = &parts[0].1;
        assert_eq!(mesh.triangle_count(), 12, "one closed box: {}", mesh.triangle_count());
        assert!(mesh.positions.iter().all(|p| p.iter().all(|v| v.is_finite())));
    }

    /// Only the glazed kinds report panes, and every reported pane stands for exactly one glass
    /// box in the mesh `leaf_meshes` builds.
    #[test]
    fn panes_are_reported_only_for_the_glazed_kinds() {
        let f = frame(2.1);
        for kind in [LeafKind::None, LeafKind::Slab, LeafKind::Panelled, LeafKind::Sectional, LeafKind::OnePiece] {
            assert!(leaf_panes(&f, kind).is_empty(), "{kind:?} has no glass");
        }
        for kind in [LeafKind::Glazed, LeafKind::HalfGlazed] {
            let panes = leaf_panes(&f, kind);
            assert_eq!(panes.len(), 1, "{kind:?}");
            let p = panes[0];
            assert!(p.width > 0.0 && p.height > 0.0, "{kind:?} pane size");
            assert!((p.thickness - GLASS).abs() < 1e-12, "{kind:?} pane thickness");
            assert!(p.origin.is_finite() && p.along.is_finite() && p.normal.is_finite());
            let glass = leaf_meshes(&f, kind, "door", 33);
            let boxes = glass.iter().find(|(m, _)| m == "door-glass").map(|(_, mesh)| mesh.triangle_count() / 12);
            assert_eq!(boxes, Some(panes.len()), "{kind:?} glass boxes vs panes");
        }
    }

    /// A leaf on a mirrored frame (the across vector reversed) has the same extents as the same leaf
    /// on the plain frame: mirroring flips the up direction and the direction across the leaf, never
    /// the sizes, and the meshes stay closed.
    #[test]
    fn a_mirrored_leaf_frame_gives_the_same_extents() {
        let plain = frame(2.1);
        let mirrored = LeafFrame { along: Vec3::new(-1.0, 0.0, 0.0), normal: Vec3::new(0.0, 1.0, 0.0), ..plain };
        let a = leaf_meshes(&plain, LeafKind::Glazed, "door", 34);
        let b = leaf_meshes(&mirrored, LeafKind::Glazed, "door", 34);
        assert_eq!(a.len(), b.len(), "one wood mesh and one glass mesh either way");
        for ((name, am), (_, bm)) in a.iter().zip(&b) {
            let (ba, bb) = (am.bounds(), bm.bounds());
            for axis in 0..3 {
                let (ea, eb) = (ba.max[axis] - ba.min[axis], bb.max[axis] - bb.min[axis]);
                assert!((ea - eb).abs() < 1e-4, "{name} extent {axis}: {ea} vs {eb}");
            }
            assert!(bm.positions.iter().all(|p| p.iter().all(|v| v.is_finite())), "{name} finite");
            assert!(bm.is_manifold(), "{name} closed");
        }
    }

    /// The heights at which a ray straight up through (`x`, `z`) crosses a triangle of `mesh`.
    fn crossings(mesh: &Mesh, x: f64, z: f64) -> Vec<f64> {
        let p = |k: u32| {
            let v = mesh.positions[k as usize];
            [v[0] as f64, v[1] as f64, v[2] as f64]
        };
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let d = [0.0f64, 1.0, 0.0];
        let mut out = Vec::new();
        for tri in mesh.indices.chunks(3) {
            let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
            let (e1, e2) = (sub(b, a), sub(c, a));
            let pv = cross(d, e2);
            let det = dot(e1, pv);
            if det.abs() < 1e-12 {
                continue;
            }
            let tv = sub([x, 0.0, z], a);
            let u = dot(tv, pv) / det;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let qv = cross(tv, e1);
            let v = dot(d, qv) / det;
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            // `t` is measured along the ray from its origin, which stands at y = 0, so the
            // crossing height is `t` itself: adding the triangle vertex's y reports every crossing
            // about twice as high as the face it came from.
            out.push(dot(e2, qv) / det);
        }
        out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    /// Wood or air at a point, settled by the parity of the crossings of a ray straight up: a
    /// closed solid is entered and left the same number of times, so an odd count below the point
    /// means it stands in material.
    fn in_wood(mesh: &Mesh, point: [f64; 3]) -> bool {
        crossings(mesh, point[0], point[2]).iter().filter(|h| **h < point[1]).count() % 2 == 1
    }

    /// A probe 3 mm inside either face of a panelled leaf finds wood over the stiles and rails and
    /// air over the recessed fields: the fields sit [`RECESS`] back from each face, so the leaf's
    /// face is not flat.
    #[test]
    fn a_panelled_leaf_face_has_recessed_fields_on_both_sides() {
        let f = frame(2.1);
        let parts = leaf_meshes(&f, LeafKind::Panelled, "door", 41);
        let wood = mesh_of(&parts, "door-leaf").expect("the wood mesh");
        // 3 mm inside either face: inside the full-thickness members, and outside the fields,
        // which sit RECESS back from each face.
        let inset = 0.003;
        let field_face = (f.thickness - 2.0 * RECESS) / 2.0;
        assert!(f.thickness / 2.0 - inset > field_face, "a probe 3 mm inside the face must clear the recessed fields at {field_face}");
        // Leaf coordinates: u across from the origin, v up, and `side` through the leaf.
        let at = |u: f64, v: f64, side: f64| [f.origin.x + u, f.origin.y + side * (f.thickness / 2.0 - inset), f.origin.z + v];

        // A grid over the whole leaf, read 3 mm inside each face.
        let probe = |side: f64| {
            let (across, up) = (f.width / 15.0, f.height / 9.0);
            let mut wood = 0;
            let mut air = 0;
            for i in 0..15 {
                for j in 0..9 {
                    let u = across * (i as f64 + 0.5);
                    let v = up * (j as f64 + 0.5);
                    if in_wood(wood_mesh(&parts), at(u, v, side)) {
                        wood += 1;
                    } else {
                        air += 1;
                    }
                }
            }
            (wood, air)
        };
        let (wood_low, air_low) = probe(-1.0);
        let (wood_high, air_high) = probe(1.0);
        assert_eq!((wood_low, air_low), (wood_high, air_high), "both faces are recessed alike");
        assert!(wood_low > 0, "the stiles and the rails stand at the full thickness");
        assert!(air_low > 0, "the panel fields are not flush with the face");
        assert_eq!(wood_low + air_low, 135, "15 by 9 points on each face");

        // Where each region is, in leaf coordinates: the stiles run the whole height, the rails
        // span the band between them, and the two fields sit between the rails.
        let top = f.height - STILE;
        let (m0, m1) = (MID_RAIL_AT * f.height - MID_RAIL / 2.0, MID_RAIL_AT * f.height + MID_RAIL / 2.0);
        let members = [
            (STILE / 2.0, 0.5 * f.height),           // the left stile
            (f.width - STILE / 2.0, 0.5 * f.height), // the right stile
            (0.5 * f.width, 0.5 * BOTTOM_RAIL),      // the bottom rail
            (0.5 * f.width, MID_RAIL_AT * f.height), // the mid rail
            (0.5 * f.width, top + STILE / 2.0),      // the top rail
        ];
        let fields = [(0.5 * f.width, 0.5 * (BOTTOM_RAIL + m0)), (0.5 * f.width, 0.5 * (m1 + top))];
        for side in [-1.0, 1.0] {
            for (u, v) in members {
                assert!(in_wood(wood_mesh(&parts), at(u, v, side)), "leaf over a member at {u} {v}");
            }
            for (u, v) in fields {
                assert!(!in_wood(wood_mesh(&parts), at(u, v, side)), "air over a field at {u} {v}");
            }
        }
    }

    /// A half-glazed leaf too short for its mid rail keeps its bottom rail solid: a mid rail that
    /// would reach past the bottom rail or the top rail is refused, so the leaf is one closed box
    /// and a probe over the bottom rail's band, 3 mm inside the face, finds leaf.
    #[test]
    fn a_half_glazed_leaf_too_short_for_its_mid_rail_is_a_slab() {
        let inset = 0.003;
        for height in [0.30f64, 0.35, 0.40, 0.45] {
            let f = LeafFrame { height, ..frame(2.1) };
            let parts = leaf_meshes(&f, LeafKind::HalfGlazed, "door", 51);
            assert_eq!(parts.len(), 1, "{height}: a half-glazed leaf with no room for a mid rail");
            assert_eq!(parts[0].0, "door-leaf", "{height}: no glass mesh");
            let wood = mesh_of(&parts, "door-leaf").expect("the wood mesh");
            assert_eq!(wood.triangle_count(), 12, "{height}: one closed box");
            assert!(wood.is_manifold(), "{height}");
            // Leaf coordinates: u across from the origin, v up. v = 0.10 is inside the bottom rail.
            let at = |u: f64, v: f64| [f.origin.x + u, f.origin.y + (f.thickness / 2.0 - inset), f.origin.z + v];
            assert!(in_wood(wood, at(0.45, 0.10)), "{height}: the bottom rail stands at the full thickness");
            assert!(in_wood(wood, at(STILE / 2.0, 0.75 * height)), "{height}: the left stile stands at the full thickness");
        }
    }

    /// A panelled leaf keeps the leaf's outer box whatever it is made of, and gains its recessed
    /// fields only where a field is at least [`MIN_FIELD`] across: narrower than that and the leaf
    /// is a slab, which is the same box.
    #[test]
    fn a_panelled_leaf_keeps_its_outer_box_and_fields_only_where_they_fit() {
        let f = frame(2.1);
        let slab = leaf_meshes(&f, LeafKind::Slab, "door", 52);
        let panel = leaf_meshes(&f, LeafKind::Panelled, "door", 52);
        assert_eq!(slab.len(), 1);
        assert_eq!(panel.len(), 1);
        let (bs, bp) = (slab[0].1.bounds(), panel[0].1.bounds());
        for axis in 0..3 {
            let (ea, eb) = (bs.max[axis] - bs.min[axis], bp.max[axis] - bp.min[axis]);
            assert!((ea - eb).abs() < 1e-4, "axis {axis}: panel {} vs slab {ea}", eb);
            assert!((bs.min[axis] - bp.min[axis]).abs() < 1e-4, "axis {axis}: the outline does not move");
        }

        // Across the leaf: a field narrower than MIN_FIELD is refused, so the members are all
        // there is, and with room for both fields the leaf is five members and two fields.
        let inside = |width: f64| width - 2.0 * STILE >= MIN_FIELD;
        for width in [0.24f64, 0.34] {
            let leaf = LeafFrame { width, ..f };
            let parts = leaf_meshes(&leaf, LeafKind::Panelled, "door", 53);
            assert_eq!(parts.len(), 1);
            assert_eq!(
                parts[0].1.triangle_count(),
                if inside(width) { 7 * 12 } else { 12 },
                "width {width}: five members and two fields, or one slab box"
            );
        }
    }

    /// The panel fields never come further forward than the recess the leaf's thickness allows and
    /// never stick out past a face, however thin the leaf is; the members always stand at the full
    /// thickness.
    #[test]
    fn panel_fields_stay_inside_the_leaf_s_own_thickness_at_every_thickness() {
        for thickness in [0.016f64, 0.018, 0.025, 0.045] {
            let f = LeafFrame { thickness, ..frame(2.1) };
            let parts = leaf_meshes(&f, LeafKind::Panelled, "door", 54);
            let wood = mesh_of(&parts, "door-leaf").expect("the wood mesh");
            let face = thickness / 2.0;
            let field_half = ((thickness - 2.0 * RECESS) / 2.0).max(GLASS / 2.0).min(face);
            let reach = wood.positions.iter().map(|p| (p[1] - 2.0).abs()).fold(0.0f32, f32::max);
            assert!(reach <= face as f32 + 1e-4, "{thickness}: nothing past a face: {reach} vs {face}");
            assert!(reach >= field_half as f32 - 1e-4, "{thickness}: the fields are built: {reach} vs {field_half}");
            assert!((reach - face as f32).abs() < 1e-4, "{thickness}: the members stand at the full thickness");
            assert!(wood.is_manifold(), "{thickness}");
        }
    }

    /// A panelled leaf on a slanted frame keeps the same invariants: every vertex lies inside the
    /// leaf's own thickness, the fields sit back from both faces alike, and the outer box is the
    /// slab of the same leaf's.
    #[test]
    fn a_panelled_leaf_on_a_slanted_frame_stays_inside_its_thickness() {
        let f = LeafFrame {
            origin: Vec3::new(-2.5, 0.75, 1.0),
            along: Vec3::new(0.6, 0.8, 0.0),
            normal: Vec3::new(-0.8, 0.6, 0.0),
            width: 0.9,
            height: 2.1,
            thickness: 0.045,
        };
        let panel = leaf_meshes(&f, LeafKind::Panelled, "door", 55);
        let slab = leaf_meshes(&f, LeafKind::Slab, "door", 55);
        assert!(!panel.is_empty() && !slab.is_empty());
        let wood = mesh_of(&panel, "door-leaf").expect("the wood mesh");
        assert!(wood.is_manifold());
        let (bs, bp) = (slab[0].1.bounds(), wood.bounds());
        for axis in 0..3 {
            let (ea, eb) = (bs.max[axis] - bs.min[axis], bp.max[axis] - bp.min[axis]);
            assert!((ea - eb).abs() < 1e-4, "axis {axis}: panel {eb} vs slab {ea}");
        }
        // Through the leaf: the signed distance of a vertex from the mid-plane, along `normal`.
        let depth = |p: &[f32; 3]| {
            let d = [p[0] as f64 - f.origin.x, p[1] as f64 - f.origin.y, p[2] as f64 - f.origin.z];
            d[0] * f.normal.x + d[1] * f.normal.y + d[2] * f.normal.z
        };
        let half = f.thickness / 2.0;
        let field_half = (half - RECESS).max(GLASS / 2.0).min(half);
        for p in &wood.positions {
            let t = depth(p);
            assert!(t.is_finite() && t.abs() <= half + 1e-3, "vertex {t:?} is past a face");
        }
        let reach = wood.positions.iter().map(|p| depth(p).abs()).fold(0.0f64, f64::max);
        assert!((reach - half).abs() < 1e-3, "the members stand at the full thickness: {reach}");
        assert!(wood.positions.iter().any(|p| (depth(p).abs() - field_half).abs() < 2e-3), "the fields sit {RECESS} back from each face");
    }

    /// A panelled leaf is exactly the members its layout defines plus its fields: two stiles, three
    /// rails and two fields on a leaf tall enough for a mid rail, two stiles, two rails and one
    /// field on a shorter one, and one box when there is no room for a field at all.
    #[test]
    fn a_panelled_leaf_is_exactly_its_members_and_fields() {
        let tall = leaf_meshes(&frame(2.1), LeafKind::Panelled, "door", 61);
        assert_eq!(tall.len(), 1);
        assert_eq!(tall[0].1.triangle_count(), 7 * 12, "two stiles, three rails, two fields");

        let short = leaf_meshes(&frame(1.2), LeafKind::Panelled, "door", 61);
        assert_eq!(short.len(), 1);
        assert_eq!(short[0].1.triangle_count(), 5 * 12, "two stiles, two rails, one field");

        let no_room = leaf_meshes(&LeafFrame { width: 0.2, ..frame(2.1) }, LeafKind::Panelled, "door", 61);
        assert_eq!(no_room.len(), 1);
        assert_eq!(no_room[0].1.triangle_count(), 12, "no room for a field, so one slab box");

        for parts in [tall, short, no_room] {
            let wood = wood_mesh(&parts);
            assert!(wood.is_manifold(), "every member and field is a closed box");
            assert!(wood.positions.iter().all(|p| p.iter().all(|v| v.is_finite())));
        }
    }

    /// On a leaf thick enough to hold the recess on both faces the panel field sits back from each
    /// face by exactly [`RECESS`] and nothing else: every vertex lies on a face or on a recessed
    /// field, and a probe just inside either face finds leaf over a member and air over a field.
    #[test]
    fn the_panel_recess_is_the_stated_recess_on_a_leaf_that_can_hold_it() {
        for thickness in [0.024f64, 0.032, 0.045] {
            let f = LeafFrame { thickness, ..frame(2.1) };
            let parts = leaf_meshes(&f, LeafKind::Panelled, "door", 62);
            let wood = wood_mesh(&parts);
            let face = thickness / 2.0;
            let field_face = face - RECESS;
            assert!(field_face > GLASS / 2.0, "{thickness}: the recess fits inside the leaf");
            let depth = |y: f32| (y as f64 - 2.0).abs();
            for p in &wood.positions {
                let d = depth(p[1]);
                assert!(
                    (d - face).abs() < 1e-6 || (d - field_face).abs() < 1e-6,
                    "{thickness}: a vertex at depth {d} is neither the face nor the recessed field"
                );
            }
            let reach = wood.positions.iter().map(|p| depth(p[1])).fold(0.0f64, f64::max);
            assert!((reach - face).abs() < 1e-6, "{thickness}: the members stand at the face");

            // A probe 3 mm inside either face: leaf over a member, air over a field.
            let inset = 0.003;
            assert!(face - inset > field_face, "{thickness}: the probe clears the recessed field");
            let (u_member, v_member) = (STILE / 2.0, 0.5 * f.height);
            let (u_field, v_field) = (0.5 * f.width, 0.5 * (BOTTOM_RAIL + (MID_RAIL_AT * f.height - MID_RAIL / 2.0)));
            for side in [-1.0f64, 1.0] {
                let at = |u: f64, v: f64| [f.origin.x + u, f.origin.y + side * (face - inset), f.origin.z + v];
                assert!(in_wood(wood, at(u_member, v_member)), "{thickness}: leaf over the member at {side}");
                assert!(!in_wood(wood, at(u_field, v_field)), "{thickness}: air over the field at {side}");
            }
        }
    }

    /// The spec keeps the leaf's outer box unchanged: a panelled leaf and the slab of the same leaf
    /// have the same extents and the same minimum corner, at every size that has room for a field.
    #[test]
    fn a_panelled_leaf_keeps_the_slabs_outer_box_at_every_size_that_fits() {
        for width in [0.30f64, 0.9, 1.2] {
            for height in [0.40f64, 1.2, 2.1, 2.0e6] {
                let f = LeafFrame { width, height, ..frame(2.1) };
                let panel = leaf_meshes(&f, LeafKind::Panelled, "door", 63);
                let slab = leaf_meshes(&f, LeafKind::Slab, "door", 63);
                assert_eq!(panel.len(), 1, "{width} x {height}: a panelled leaf");
                assert_eq!(slab.len(), 1);
                let (bp, bs) = (panel[0].1.bounds(), slab[0].1.bounds());
                for axis in 0..3 {
                    let (ea, eb) = (bs.max[axis] - bs.min[axis], bp.max[axis] - bp.min[axis]);
                    assert!((ea - eb).abs() < 1e-3, "{width} x {height} axis {axis}: panel {eb} vs slab {ea}");
                    assert!((bp.min[axis] - bs.min[axis]).abs() < 1e-3, "{width} x {height} axis {axis}: the outline does not move");
                }
                assert!(panel[0].1.is_manifold(), "{width} x {height}");
            }
        }
    }

    /// Degenerate and hostile sizes never leave a mesh that is not closed: a frame with no size, a
    /// negative size, NaN or infinity is rejected outright, and every frame that passes is built
    /// from closed boxes with finite positions and no glass at all.
    #[test]
    fn a_sweep_of_degenerate_and_hostile_panelled_sizes() {
        let rejected = [(0.0f64, 2.1), (-0.9, 2.1), (0.9, 0.0), (0.9, -2.1), (f64::NAN, 2.1), (0.9, f64::INFINITY)];
        for (width, height) in rejected {
            let f = LeafFrame { width, height, ..frame(2.1) };
            assert!(leaf_meshes(&f, LeafKind::Panelled, "door", 64).is_empty(), "{width} x {height}");
            assert!(leaf_panes(&f, LeafKind::Panelled).is_empty(), "{width} x {height}");
        }

        let built = [(0.001f64, 2.1), (0.24, 0.32), (0.30, 0.40), (1.0e6, 2.0e6)];
        for (width, height) in built {
            let f = LeafFrame { width, height, ..frame(2.1) };
            let parts = leaf_meshes(&f, LeafKind::Panelled, "door", 64);
            assert!(!parts.is_empty(), "{width} x {height}");
            for (_, mesh) in &parts {
                assert!(mesh.is_manifold(), "{width} x {height}");
                assert!(!mesh.positions.is_empty());
                assert!(mesh.positions.iter().all(|p| p.iter().all(|v| v.is_finite())), "{width} x {height}");
            }
            assert!(leaf_panes(&f, LeafKind::Panelled).is_empty(), "{width} x {height}: a panelled leaf has no glass");
        }
    }

    /// The wood mesh of the leaf, for the probes above.
    fn wood_mesh(parts: &[(String, Mesh)]) -> &Mesh {
        mesh_of(parts, "door-leaf").expect("the wood mesh")
    }
}
