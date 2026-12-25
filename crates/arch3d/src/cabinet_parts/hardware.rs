//! Cabinet hinges and latches (phase 30): a copy of the cabinet's hinge symbol on every door leaf's
//! hinge edge, and of its latch symbol at the top of the leaf's opening edge. Doors only: drawers,
//! false fronts and appliances take none.

use crate::Mesh;
use crate::casework::{Frame, cabinet_floor, level_elevation};
use crate::furnishing::symbol_for;
use cadcraft_arch::casework_layout::{FrontInfo, FrontKind, Hinge};
use cadcraft_doc::arch::{Cabinet, MAX_SYMBOL_TRIANGLES, SymbolPart};
use cadcraft_doc::{ArchId, ArchModel};

/// Leaves taller than this (metres) take three hinges.
const THREE_HINGES_ABOVE: f64 = 1.0;
/// How far a hinge's centre is from the leaf's top and bottom (metres).
const HINGE_INSET: f64 = 0.1;
/// How far a latch's top is below the leaf's top (metres).
const LATCH_DROP: f64 = 0.02;

/// The mesh material of part `part` of hinge symbol `key`: `hinge:<key>:<part>`.
pub fn hinge_material(key: &str, part: usize) -> String {
    format!("hinge:{key}:{part}")
}

/// The mesh material of part `part` of latch symbol `key`: `latch:<key>:<part>`.
pub fn latch_material(key: &str, part: usize) -> String {
    format!("latch:{key}:{part}")
}

/// How many hinges a door leaf of `leaf_height` metres takes: 2, or 3 above 1.0 m.
pub fn hinge_count(leaf_height: f64) -> usize {
    if leaf_height > THREE_HINGES_ABOVE { 3 } else { 2 }
}

/// The hinge and latch meshes of `c` on the door leaves of `layout`: one mesh per hinge and per
/// latch per symbol part (the generated items have one part), owner the cabinet.
pub(crate) fn hardware_meshes(model: &ArchModel, c: &Cabinet, layout: &[FrontInfo]) -> Vec<Mesh> {
    let mut out = Vec::new();
    let mut budget = MAX_SYMBOL_TRIANGLES;
    let floor = cabinet_floor(model, c);
    let fr = Frame { position: c.position, rotation: c.rotation };
    let inner = crate::cabinet_parts::frame::front_plane(c).0;
    for (key, is_hinge) in [(c.hinge.as_deref(), true), (c.latch.as_deref(), false)] {
        let Some(key) = key else { continue };
        let Some(symbol) = symbol_for(model, key) else { continue };
        let ext = symbol.extents();
        if !ext.iter().all(|e| e.is_finite() && *e >= 0.0) {
            continue;
        }
        for f in layout.iter().filter(|f| f.kind == FrontKind::Door) {
            let [u0, v0, u1, v1] = f.rect;
            if !(u0.is_finite() && u1.is_finite() && v0.is_finite() && v1.is_finite()) || u1 <= u0 || v1 <= v0 {
                continue;
            }
            // The hinge edge: a left-hinged door's hinges are at its u0 edge.
            let left = f.hinge != Some(Hinge::Right);
            let mut spots: Vec<(f64, f64, f64)> = Vec::new(); // (u, y, v) of the symbol's centre
            if is_hinge {
                let u = if left { u0 + ext[0] / 2.0 } else { u1 - ext[0] / 2.0 };
                let y = inner - ext[1] / 2.0;
                let n = hinge_count(v1 - v0);
                for k in 0..n {
                    let v = match (n, k) {
                        (_, 0) => v0 + HINGE_INSET,
                        (2, _) => v1 - HINGE_INSET,
                        (_, 1) => (v0 + v1) / 2.0,
                        _ => v1 - HINGE_INSET,
                    };
                    spots.push((u, y, v));
                }
            } else {
                let u = if left { u1 - ext[0] / 2.0 } else { u0 + ext[0] / 2.0 };
                spots.push((u, inner - ext[1] / 2.0, v1 - LATCH_DROP - ext[2] / 2.0));
            }
            for (u, y, v) in spots {
                for (i, part) in symbol.parts.iter().enumerate() {
                    let name = if is_hinge { hinge_material(key, i) } else { latch_material(key, i) };
                    if let Some(m) = place(&fr, part, name, c.id, [u, y, floor + v], ext[2], &mut budget) {
                        out.push(m);
                    }
                }
            }
        }
    }
    for m in &mut out {
        m.level_elevation = level_elevation(model, c.level);
    }
    out
}

/// One copy of `part` centred at `at` (frame u, y and world z of the symbol's middle).
fn place(fr: &Frame, part: &SymbolPart, name: String, owner: ArchId, at: [f64; 3], height: f64, budget: &mut usize) -> Option<Mesh> {
    let n = part.positions.len();
    // A hostile symbol must not put a non-finite vertex in the scene (it would poison the mesh's
    // bounds and the scene digest).
    let ok = n > 0
        && part.normals.len() == n
        && (part.uvs.is_empty() || part.uvs.len() == n)
        && part.indices.len().is_multiple_of(3)
        && part.indices.iter().all(|&i| usize::try_from(i).is_ok_and(|i| i < n))
        && part.positions.iter().all(|p| p.iter().all(|v| v.is_finite()))
        && part.normals.iter().all(|nrm| nrm.iter().all(|v| v.is_finite()));
    let tris = part.indices.len() / 3;
    if !ok || tris > *budget {
        return None;
    }
    *budget -= tris;
    let mut mesh = Mesh::new(&name, owner);
    for (p, nrm) in part.positions.iter().zip(&part.normals) {
        mesh.positions.push(fr.point(at[0] + f64::from(p[0]), at[1] + f64::from(p[1]), at[2] + f64::from(p[2]) - height / 2.0));
        mesh.normals.push(fr.dir([f64::from(nrm[0]), f64::from(nrm[1]), f64::from(nrm[2])]));
    }
    if part.uvs.is_empty() {
        mesh.uvs.extend(std::iter::repeat_n([0.0, 0.0], n));
    } else {
        mesh.uvs.extend(part.uvs.iter().copied());
    }
    mesh.indices.extend(part.indices.iter().copied());
    Some(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{CabinetKind, Fronts, SymbolMesh};
    use cadcraft_geom::Vec2;

    fn symbol(key: &str) -> SymbolMesh {
        let (hx, hy, hz) = (0.01_f32, 0.005_f32, 0.02_f32);
        let mut positions = Vec::new();
        for z in [0.0, hz] {
            for (x, y) in [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)] {
                positions.push([x, y, z]);
            }
        }
        let indices = vec![0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7];
        SymbolMesh {
            key: key.into(),
            parts: vec![SymbolPart {
                name: key.into(),
                positions,
                normals: vec![[0.0, 0.0, 1.0]; 8],
                indices,
                base_color: [0.5; 4],
                ..SymbolPart::default()
            }],
            ..Default::default()
        }
    }

    fn model(fronts: Fronts, height: f64, hinge: bool, latch: bool) -> ArchModel {
        let mut m = ArchModel::default();
        m.cabinets.push(Cabinet {
            id: ArchId(0),
            kind: CabinetKind::Tall,
            width: 0.9,
            depth: 0.6,
            height,
            fronts,
            doors: 2,
            drawers: 2,
            toe_kick: false,
            position: Vec2::new(0.0, 0.0),
            hinge: hinge.then(|| "h".into()),
            latch: latch.then(|| "l".into()),
            ..Cabinet::default()
        });
        m.symbols.insert("h".into(), symbol("h"));
        m.symbols.insert("l".into(), symbol("l"));
        m
    }

    fn count(m: &ArchModel, prefix: &str) -> usize {
        crate::casework::cabinet_meshes(m, &m.cabinets[0]).iter().filter(|x| x.material.starts_with(prefix)).count()
    }

    /// One small box part named `name`.
    fn part(name: &str) -> SymbolPart {
        let (hx, hy, hz) = (0.01_f32, 0.005_f32, 0.02_f32);
        let mut positions = Vec::new();
        for z in [0.0, hz] {
            for (x, y) in [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)] {
                positions.push([x, y, z]);
            }
        }
        let indices = vec![0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7];
        SymbolPart { name: name.into(), positions, normals: vec![[0.0, 0.0, 1.0]; 8], indices, base_color: [0.5; 4], ..SymbolPart::default() }
    }

    /// `symbol(key)` with no parts at all: there is nothing to place.
    fn empty_symbol(key: &str) -> SymbolMesh {
        SymbolMesh { key: key.into(), ..Default::default() }
    }

    /// An empty hardware symbol builds no hardware of either kind, and leaves the rest of the
    /// cabinet exactly as a cabinet with no hardware builds it.
    #[test]
    fn an_empty_hardware_symbol_builds_no_hardware() {
        let mut m = model(Fronts::Doors, 0.9, true, true);
        m.symbols.insert("h".into(), empty_symbol("h"));
        m.symbols.insert("l".into(), empty_symbol("l"));
        assert_eq!(count(&m, "hinge:"), 0);
        assert_eq!(count(&m, "latch:"), 0);
        let mut plain = m.clone();
        plain.cabinets[0].hinge = None;
        plain.cabinets[0].latch = None;
        assert_eq!(crate::casework::cabinet_meshes(&m, &m.cabinets[0]).len(), crate::casework::cabinet_meshes(&plain, &plain.cabinets[0]).len());
    }

    /// Every door leaf carries every part of its symbol. A mesh is built per hinge, per latch and
    /// per symbol part (the spec: one mesh per hinge and per latch), so a 0.9 m cabinet with two
    /// leaves, two hinges on each leaf, two hinge parts and one latch part builds eight hinge
    /// meshes and two latch meshes, all owned by the cabinet and all carrying triangles.
    #[test]
    fn every_leaf_carries_every_symbol_part() {
        let mut m = model(Fronts::Doors, 0.9, true, true);
        m.symbols.insert("h".into(), SymbolMesh { key: "h".into(), parts: vec![part("hinge"), part("hinge-cap")], ..Default::default() });
        m.symbols.insert("l".into(), SymbolMesh { key: "l".into(), parts: vec![part("latch")], ..Default::default() });
        let meshes = crate::casework::cabinet_meshes(&m, &m.cabinets[0]);
        let hinges: Vec<&Mesh> = meshes.iter().filter(|x| x.material.starts_with("hinge:")).collect();
        let latches: Vec<&Mesh> = meshes.iter().filter(|x| x.material.starts_with("latch:")).collect();
        // Two leaves, two parts, two hinges of 2 on a 0.9 m leaf.
        assert_eq!(hinges.len(), 8, "two leaves x two parts x two hinges: {:?}", hinges.iter().map(|x| x.material.clone()).collect::<Vec<_>>());
        assert_eq!(latches.len(), 2, "{:?}", latches.iter().map(|x| x.material.clone()).collect::<Vec<_>>());
        // Every leaf carries both hinge parts: the two part names appear twice each per leaf.
        for name in ["hinge:h:0", "hinge:h:1"] {
            assert_eq!(hinges.iter().filter(|x| x.material == name).count(), 4, "{name}");
        }
        for x in hinges.iter().chain(&latches) {
            assert_eq!(x.object, m.cabinets[0].id, "{} is owned by the cabinet", x.material);
            assert!(!x.indices.is_empty(), "{} carries triangles", x.material);
        }
    }

    /// Hardware sits on the level its cabinet is on: its meshes carry that level's elevation and
    /// lie within the cabinet's own height above it.
    #[test]
    fn hardware_carries_its_level_elevation() {
        let mut m = model(Fronts::Doors, 0.9, true, true);
        m.levels.push(cadcraft_doc::arch::Level { index: 0, name: "Level 1".into(), elevation: 2.5, ..cadcraft_doc::arch::Level::default() });
        m.cabinets[0].level = 0;
        let built = crate::casework::cabinet_meshes(&m, &m.cabinets[0]);
        let hw: Vec<&Mesh> = built.iter().filter(|x| x.material.starts_with("hinge:") || x.material.starts_with("latch:")).collect();
        assert!(!hw.is_empty(), "the cabinet has hardware");
        for x in hw {
            assert!((x.level_elevation - 2.5).abs() < 1e-9, "{} level {}", x.material, x.level_elevation);
            for p in &x.positions {
                let z = f64::from(p[2]);
                assert!(z >= 2.5 - 1e-9 && z <= 3.4 + 1e-9, "{} vertex z {z} is outside the cabinet", x.material);
            }
        }
    }

    /// `symbol(key)` with one of its vertices not finite.
    fn nan_symbol(key: &str) -> SymbolMesh {
        let mut s = symbol(key);
        s.parts[0].positions[0] = [f32::NAN, 0.0, 0.0];
        s
    }

    /// `symbol(key)` whose normals do not match its positions.
    fn short_normal_symbol(key: &str) -> SymbolMesh {
        let mut s = symbol(key);
        s.parts[0].normals.truncate(4);
        s
    }

    fn hardware_free(m: &ArchModel) -> bool {
        let meshes = crate::casework::cabinet_meshes(m, &m.cabinets[0]);
        assert!(meshes.iter().all(|x| x.positions.iter().all(|p| p.iter().all(|v| v.is_finite()))), "non-finite vertex");
        meshes.iter().filter(|x| x.material.starts_with("hinge:") || x.material.starts_with("latch:")).count() == 0
    }

    /// `symbol(key)` whose normals are all zero: degenerate, but finite.
    fn zero_normal_symbol(key: &str) -> SymbolMesh {
        let mut s = symbol(key);
        for n in &mut s.parts[0].normals {
            *n = [0.0, 0.0, 0.0];
        }
        s
    }

    /// `symbol(key)` whose vertices all coincide at the origin.
    fn zero_extreme_symbol(key: &str) -> SymbolMesh {
        let mut s = symbol(key);
        for p in &mut s.parts[0].positions {
            *p = [0.0, 0.0, 0.0];
        }
        s
    }

    /// Zero normals are degenerate shading data, not hostile geometry: hardware is still built and
    /// every vertex remains finite.
    #[test]
    fn hardware_with_zero_normals_stays_finite() {
        let mut m = model(Fronts::Doors, 0.9, true, true);
        m.symbols.insert("h".into(), zero_normal_symbol("h"));
        m.symbols.insert("l".into(), zero_normal_symbol("l"));
        assert!(count(&m, "hinge:") >= 1);
        assert!(count(&m, "latch:") >= 1);
        assert!(crate::casework::cabinet_meshes(&m, &m.cabinets[0]).iter().all(|x| x.positions.iter().all(|p| p.iter().all(|v| v.is_finite()))));
    }

    /// A collapsed symbol has zero extents and zero size; placing it must not create non-finite
    /// vertices or drop the rest of the cabinet.
    #[test]
    fn a_zero_extreme_hardware_symbol_stays_finite() {
        let mut m = model(Fronts::Doors, 0.9, true, true);
        m.symbols.insert("h".into(), zero_extreme_symbol("h"));
        m.symbols.insert("l".into(), zero_extreme_symbol("l"));
        assert!(count(&m, "hinge:") >= 1);
        assert!(count(&m, "latch:") >= 1);
        assert!(crate::casework::cabinet_meshes(&m, &m.cabinets[0]).iter().all(|x| x.positions.iter().all(|p| p.iter().all(|v| v.is_finite()))));
    }

    /// A very tall finite cabinet still gets the spec's hinge and latch counts, and every hardware
    /// vertex stays finite.
    #[test]
    fn hardware_on_a_large_finite_cabinet_stays_finite() {
        let m = model(Fronts::Doors, 1.0e3, true, true);
        assert_eq!(count(&m, "hinge:"), 6);
        assert_eq!(count(&m, "latch:"), 2);
        assert!(crate::casework::cabinet_meshes(&m, &m.cabinets[0]).iter().all(|x| x.positions.iter().all(|p| p.iter().all(|v| v.is_finite()))));
    }

    /// Every hardware vertex lies at or behind the front plane's inner face: hardware never stands
    /// proud of the front, whichever side of the leaf it is on.
    #[test]
    fn hardware_stays_inside_the_front_plane() {
        let m = model(Fronts::Doors, 0.9, true, true);
        let c = &m.cabinets[0];
        let inner = crate::cabinet_parts::frame::front_plane(c).0;
        let meshes = crate::casework::cabinet_meshes(&m, c);
        let hw: Vec<&Mesh> = meshes.iter().filter(|x| x.material.starts_with("hinge:") || x.material.starts_with("latch:")).collect();
        assert!(!hw.is_empty(), "the cabinet has hardware");
        for x in hw {
            for p in &x.positions {
                let y = f64::from(p[1]);
                assert!(y <= inner + 1e-6, "{} vertex y {y} is in front of the front plane {inner}", x.material);
                assert!(inner - y < 0.02, "{} vertex y {y} is far inside the carcass", x.material);
            }
        }
    }

    /// The latch of a door leaf sits above its top hinge, and both are inside the leaf.
    #[test]
    fn latch_sits_above_the_top_hinge() {
        let m = model(Fronts::Doors, 0.9, true, true);
        let meshes = crate::casework::cabinet_meshes(&m, &m.cabinets[0]);
        let z_span = |prefix: &str| {
            let z: Vec<f64> =
                meshes.iter().filter(|x| x.material.starts_with(prefix)).flat_map(|x| x.positions.iter()).map(|p| f64::from(p[2])).collect();
            let lo = z.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = z.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            (lo, hi, z.len())
        };
        let (h_lo, h_hi, n_h) = z_span("hinge:");
        let (l_lo, _l_hi, n_l) = z_span("latch:");
        assert!(n_h > 0 && n_l > 0, "both a hinge and a latch are built");
        assert!(h_hi > h_lo, "the hinges span a height");
        assert!(l_lo > h_hi, "the latch is above the top hinge: {l_lo} vs {h_hi}");
    }

    /// A symbol carrying more triangles than one cabinet's budget builds no hardware of its own and
    /// leaves the rest of the cabinet untouched.
    #[test]
    fn a_symbol_over_the_triangle_budget_builds_no_hardware() {
        let mut m = model(Fronts::Doors, 0.9, true, true);
        // More triangles than one cabinet's budget, in a whole number of triangles, so the part is
        // otherwise well formed.
        let over = MAX_SYMBOL_TRIANGLES + 1;
        m.symbols.insert(
            "h".into(),
            SymbolMesh {
                parts: vec![SymbolPart {
                    positions: vec![[0.0, 0.0, 0.0]],
                    normals: vec![[0.0, 0.0, 1.0]],
                    indices: vec![0u32; over * 3],
                    ..SymbolPart::default()
                }],
                ..Default::default()
            },
        );
        assert_eq!(count(&m, "hinge:"), 0, "{over} triangles are over the budget of {MAX_SYMBOL_TRIANGLES}");
        assert!(count(&m, "latch:") > 0, "the latch's own symbol is still built");
    }

    /// A door leaf of `Fronts::Doors` at any width keeps its hinges on the leaf's hinge edge: every
    /// hinge mesh lies within the width of the cabinet it belongs to.
    #[test]
    fn hinges_stay_within_the_cabinet_width() {
        let m = model(Fronts::Doors, 0.9, true, false);
        let c = &m.cabinets[0];
        let xs: Vec<f64> = crate::casework::cabinet_meshes(&m, c)
            .iter()
            .filter(|x| x.material.starts_with("hinge:"))
            .flat_map(|x| x.positions.iter())
            .map(|p| f64::from(p[0]))
            .collect();
        assert!(!xs.is_empty());
        let half = c.width / 2.0;
        assert!(xs.iter().all(|x| x.abs() <= half + 1e-6), "a hinge is outside the cabinet: {xs:?}");
    }

    /// A symbol with a NaN vertex builds no hardware, and what is built is finite.
    #[test]
    fn a_symbol_with_a_nan_vertex_builds_no_hardware() {
        let mut m = model(Fronts::Doors, 0.9, true, true);
        m.symbols.insert("h".into(), nan_symbol("h"));
        m.symbols.insert("l".into(), nan_symbol("l"));
        assert!(hardware_free(&m));
    }

    /// A symbol whose normals do not match its positions is refused, not written out.
    #[test]
    fn a_symbol_with_mismatched_normals_builds_no_hardware() {
        let mut m = model(Fronts::Doors, 2.0, true, true);
        m.symbols.insert("h".into(), short_normal_symbol("h"));
        m.symbols.insert("l".into(), short_normal_symbol("l"));
        assert!(hardware_free(&m));
    }

    #[test]
    fn two_hinges_per_leaf_three_above_one_metre() {
        assert_eq!((hinge_count(0.7), hinge_count(1.0), hinge_count(1.01), hinge_count(2.0)), (2, 2, 3, 3));
        // Two leaves of a 0.7 m door cabinet: four hinges; of a 2.0 m tall one: six.
        assert_eq!(count(&model(Fronts::Doors, 0.7, true, false), "hinge:"), 4);
        assert_eq!(count(&model(Fronts::Doors, 2.0, true, false), "hinge:"), 6);
    }

    #[test]
    fn one_latch_per_door_leaf_none_for_drawers() {
        assert_eq!(count(&model(Fronts::Doors, 0.7, false, true), "latch:"), 2);
        assert_eq!(count(&model(Fronts::Drawers, 0.7, true, true), "latch:"), 0);
        assert_eq!(count(&model(Fronts::Drawers, 0.7, true, true), "hinge:"), 0);
        // Drawer over door: the door leaves only.
        assert_eq!(count(&model(Fronts::DrawerOverDoor, 0.9, false, true), "latch:"), 2);
    }

    #[test]
    fn cabinet_without_hardware_builds_as_before() {
        let with = model(Fronts::Doors, 0.9, true, true);
        let mut without = with.clone();
        without.cabinets[0].hinge = None;
        without.cabinets[0].latch = None;
        let plain = crate::casework::cabinet_meshes(&without, &without.cabinets[0]);
        let full = crate::casework::cabinet_meshes(&with, &with.cabinets[0]);
        let rest: Vec<&Mesh> = full.iter().filter(|m| !m.material.starts_with("hinge:") && !m.material.starts_with("latch:")).collect();
        assert_eq!(plain.len(), rest.len());
        assert!(plain.iter().zip(rest).all(|(a, b)| a.material == b.material && a.positions == b.positions && a.indices == b.indices));
    }

    /// A cabinet with no door leaves (`Fronts::Open`) carries neither a hinge nor a latch, whatever
    /// its items say, and keeps building the rest of its meshes.
    #[test]
    fn open_fronts_carry_no_hardware() {
        let m = model(Fronts::Open, 0.9, true, true);
        assert_eq!(count(&m, "hinge:"), 0);
        assert_eq!(count(&m, "latch:"), 0);
        assert!(m.cabinets[0].hinge.is_some() && m.cabinets[0].latch.is_some(), "the items are data");
        assert!(crate::casework::cabinet_meshes(&m, &m.cabinets[0]).iter().all(|x| x.positions.iter().all(|p| p.iter().all(|v| v.is_finite()))));
    }

    /// Two builds of one drawing give the same hardware in the same order: a saved and reloaded
    /// drawing (or a rebuild after an unrelated edit) reproduces every mesh exactly.
    #[test]
    fn hardware_is_deterministic_across_builds() {
        let m = model(Fronts::Doors, 1.4, true, true);
        let a = crate::casework::cabinet_meshes(&m, &m.cabinets[0]);
        let b = crate::casework::cabinet_meshes(&m, &m.cabinets[0]);
        assert_eq!(a.len(), b.len(), "{} vs {}", a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.material, y.material);
            assert_eq!(x.positions, y.positions);
            assert_eq!(x.normals, y.normals);
            assert_eq!(x.indices, y.indices);
        }
        // One symbol used as both a hinge and a latch builds both kinds under their own names.
        let mut both = m.clone();
        both.cabinets[0].latch = Some("h".into());
        let meshes = crate::casework::cabinet_meshes(&both, &both.cabinets[0]);
        assert!(meshes.iter().any(|x| x.material.starts_with("hinge:")) && meshes.iter().any(|x| x.material.starts_with("latch:")));
        assert!(meshes.iter().all(|x| x.object == both.cabinets[0].id));
    }

    /// A symbol whose vertices reach 1e30 keeps finite extents, so the hardware it places is built
    /// from finite vertices and the cabinet's other meshes are untouched.
    #[test]
    fn a_huge_hardware_symbol_stays_finite() {
        let mut m = model(Fronts::Doors, 0.9, true, true);
        let huge = |key: &str| {
            let mut s = symbol(key);
            for p in &mut s.parts[0].positions {
                p[0] = 1e30;
                p[1] = -1e30;
            }
            s
        };
        m.symbols.insert("h".into(), huge("h"));
        m.symbols.insert("l".into(), huge("l"));
        assert!(count(&m, "hinge:") >= 1 && count(&m, "latch:") >= 1);
        let built = crate::casework::cabinet_meshes(&m, &m.cabinets[0]);
        assert!(built.iter().all(|x| x.positions.iter().all(|p| p.iter().all(|v| v.is_finite()))), "a hardware vertex left the finite range");
        let mut plain = m.clone();
        plain.cabinets[0].hinge = None;
        plain.cabinets[0].latch = None;
        let rest: Vec<&Mesh> = built.iter().filter(|x| !x.material.starts_with("hinge:") && !x.material.starts_with("latch:")).collect();
        assert_eq!(crate::casework::cabinet_meshes(&plain, &plain.cabinets[0]).len(), rest.len());
    }

    /// Every hinge and latch vertex lies inside the door leaf it belongs to: hardware never hangs
    /// over a leaf's edges and never lands on another leaf's face.
    #[test]
    fn hardware_stays_inside_its_door_leaf() {
        let m = model(Fronts::Doors, 0.9, true, true);
        let layout = cadcraft_arch::casework_layout::fronts(&m, &m.cabinets[0]);
        let leaves: Vec<[f64; 4]> = layout.iter().filter(|f| f.kind == FrontKind::Door).map(|f| f.rect).collect();
        assert_eq!(leaves.len(), 2, "{leaves:?}");
        let meshes = hardware_meshes(&m, &m.cabinets[0], &layout);
        assert!(!meshes.is_empty(), "the cabinet has hardware");
        for x in &meshes {
            for p in &x.positions {
                let (u, z) = (f64::from(p[0]), f64::from(p[2]));
                let inside = leaves.iter().any(|[u0, v0, u1, v1]| u >= u0 - 1e-6 && u <= u1 + 1e-6 && z >= v0 - 1e-6 && z <= v1 + 1e-6);
                assert!(inside, "{} vertex ({u}, {z}) is outside every door leaf {leaves:?}", x.material);
            }
        }
    }

    /// A leaf shorter than twice the hinge inset is degenerate: its two hinges may cross, but the
    /// hardware it builds stays finite and takes the symbol's own triangles.
    #[test]
    fn a_leaf_shorter_than_the_hinge_inset_stays_finite() {
        let m = model(Fronts::Doors, 0.15, true, true);
        let layout = cadcraft_arch::casework_layout::fronts(&m, &m.cabinets[0]);
        let meshes = hardware_meshes(&m, &m.cabinets[0], &layout);
        assert!(meshes.iter().all(|x| x.positions.iter().all(|p| p.iter().all(|v| v.is_finite()))), "a hardware vertex left the finite range");
        assert!(meshes.iter().all(|x| !x.indices.is_empty()), "every hardware mesh carries triangles");
    }

    /// `hinge_count` never panics and always answers the spec's two counts, whatever the leaf
    /// height it is handed: a hostile height is data, not a crash.
    #[test]
    fn hinge_count_answers_for_hostile_heights() {
        assert_eq!((hinge_count(0.0), hinge_count(f64::NAN), hinge_count(-1.0), hinge_count(f64::MIN)), (2, 2, 2, 2));
        assert_eq!((hinge_count(f64::INFINITY), hinge_count(f64::MAX)), (3, 3));
    }

    /// The triangle budget is inclusive: a part of exactly `MAX_SYMBOL_TRIANGLES` triangles is
    /// placed once, spends the whole budget, and no further copy of the cabinet's hardware is
    /// built — not of the hinge kind and not of the latch kind.
    #[test]
    fn a_symbol_of_exactly_the_budget_builds_one_copy() {
        let mut m = model(Fronts::Doors, 0.9, true, true);
        m.symbols.insert(
            "h".into(),
            SymbolMesh {
                parts: vec![SymbolPart {
                    positions: vec![[0.0, 0.0, 0.0]],
                    normals: vec![[0.0, 0.0, 1.0]],
                    indices: vec![0u32; MAX_SYMBOL_TRIANGLES * 3],
                    ..SymbolPart::default()
                }],
                ..Default::default()
            },
        );
        assert_eq!(count(&m, "hinge:"), 1, "one copy fills the budget");
        assert_eq!(count(&m, "latch:"), 0, "the spent budget builds no latch");
    }

    /// Two cabinets holding the same hardware symbol each build their own: one mesh per hinge and
    /// per leaf of each of them, each owned by its own cabinet and each with its own budget.
    #[test]
    fn two_cabinets_share_a_symbol_not_a_budget() {
        let mut m = model(Fronts::Doors, 0.9, true, true);
        let mut second = m.cabinets[0].clone();
        second.id = ArchId(1);
        second.position = Vec2::new(2.0, 0.0);
        m.cabinets.push(second);
        for c in &m.cabinets {
            let built = crate::casework::cabinet_meshes(&m, c);
            let hinges = built.iter().filter(|x| x.material.starts_with("hinge:")).count();
            let latches = built.iter().filter(|x| x.material.starts_with("latch:")).count();
            assert_eq!((hinges, latches), (4, 2), "cabinet {}: {} hinges, {} latches", c.id.0, hinges, latches);
            for x in built.iter().filter(|x| x.material.starts_with("hinge:") || x.material.starts_with("latch:")) {
                assert_eq!(x.object, c.id, "{} is owned by cabinet {}", x.material, c.id.0);
            }
        }
    }
}
