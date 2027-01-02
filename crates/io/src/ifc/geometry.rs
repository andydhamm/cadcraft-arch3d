//! Shapes for the IFC export: a product's body is one `IfcTriangulatedFaceSet` made of the
//! [`Scene3d`] meshes that belong to it, in its storey's coordinates (z less the storey's
//! elevation), so the IFC geometry is the 3D view's geometry.

use crate::step::{P, Ref, StepWriter};
use cadcraft_arch3d::{Mesh, Scene3d};
use cadcraft_doc::arch::ArchId;
use std::collections::BTreeMap;

/// The kind of object a mesh's material belongs to: `wall`, `opening` (every `window-…` and
/// `door-…` part), `floor`, `ceiling`, `roof` (roof planes), `fascia`, `soffit`, `stair`,
/// `railing`, `deck`, `terrain`, `plant` (crown and trunk), `path` (`path-…`), `light` (`light-…`),
/// `cabinet` (`cabinet-…`, `counter`), `fixture` (`fixture-…`), `furnishing` (a furnishing's symbol
/// parts `sym:…` and its painted parts `paint:furnishing/…`), `electrical` (`electrical:…`, the plate of
/// an outlet or switch), else `other`.
pub(crate) fn kind_of(material: &str) -> &'static str {
    if let Some(key) = material.strip_prefix("paint:") {
        return painted_kind(key);
    }
    if let Some(kind) = timber_kind(material) {
        return kind;
    }
    match material {
        "wall" => "wall",
        "floor" => "floor",
        "ceiling" | "ceiling-layer" => "ceiling",
        "slab" => "slab",
        "foundation" => "foundation",
        "footing" => "footing",
        m if m == "soffit-box" || m.starts_with("soffit-box:") => "isoffit",
        "roof" => "roof",
        "fascia-cap" => "roofcap",
        "fascia-rake" => "rake",
        "fascia-edge" => "fascia",
        "fascia-deck" => "soffit",
        m if m.starts_with("fascia-dormer") => "dormertrim",
        m if m.starts_with("fascia-") => "rooftrim",
        m if m == "wall-roof" || m.starts_with("wall-roof:") => "roofwall",
        m if m.starts_with("roof-dormer") => "dormerroof",
        m if m.starts_with("wall-dormer") => "dormerwall",
        m if m.starts_with("window-") && m.ends_with("-dormer") => "dormerwindow",
        "fascia" => "fascia",
        "soffit" => "soffit",
        "stair" => "stair",
        "railing" => "railing",
        "deck" => "deck",
        "deck-ledger" | "deck-joist" | "deck-rim" | "deck-beam" => "deck-member",
        "deck-post" => "deck-post",
        "deck-footing" => "deck-pier",
        "molding-line" => "moldingline",
        m if m.starts_with("molding-room-") => "molding",
        "countertop" | "countertop-waterfall" => "countertop",
        "backsplash" => "backsplash",
        "glass-wall" | "niche-back:" => "wall",
        m if m.starts_with("niche-back:") => "wall",
        m if m.starts_with("glass-shower") || m.starts_with("door-leaf-hardware") => "opening",
        m if m.starts_with("stair-") => "stair",
        m if m.starts_with("railing-") => "railing",
        "terrain" => "terrain",
        m if m.starts_with("wall-") && crate::glb::finish_of(m).is_some() => "wall",
        m if m.starts_with("wall-face:") => "wall",
        m if m.starts_with("roof-") && crate::glb::finish_of(m).is_some() => "roof",
        m if m.starts_with("floor-") && crate::glb::finish_of(m).is_some() => "floor",
        m if m.starts_with("window-") || m.starts_with("door-") => "opening",
        m if m.starts_with("plant-") => "plant",
        m if m.starts_with("path-") => "path",
        m if m.starts_with("light-") => "light",
        m if m.starts_with("cabinet-") || m == "counter" => "cabinet",
        m if m.starts_with("fixture-") => "fixture",
        m if m.starts_with("sym:") || m.starts_with("paint:furnishing/") => "furnishing",
        m if m.starts_with("electrical:") => "electrical",
        _ => "other",
    }
}

/// The kind of a painted part by the surface its paint is on.
fn painted_kind(key: &str) -> &'static str {
    use cadcraft_doc::arch::{RoofPart, Surface};
    match Surface::parse(key) {
        Some(Surface::Countertop(_)) => "countertop",
        Some(Surface::Backsplash(_)) => "backsplash",
        Some(Surface::Terrain) => "terrain",
        Some(Surface::Path(_)) => "path",
        Some(Surface::Roof(_)) => "roof",
        Some(Surface::RoofPart { part, .. }) => match part {
            RoofPart::Fascia => "fascia",
            RoofPart::Rake => "rake",
            RoofPart::Soffit => "soffit",
            RoofPart::Gutter | RoofPart::Timber => "rooftrim",
        },
        Some(Surface::Casing(_) | Surface::Opening { .. }) => "opening",
        _ if key.starts_with("furnishing/") => "furnishing",
        _ => "other",
    }
}

/// The kind of a post's, a beam's, a framing member's or a board's material, by what it starts with.
fn timber_kind(material: &str) -> Option<&'static str> {
    use cadcraft_arch::frame::{Framed, of_mesh};
    if let Some((framed, _)) = of_mesh(material) {
        return Some(match framed {
            Framed::Wall => "wallframe",
            Framed::Floor => "floorframe",
            Framed::Level => "levelframe",
            Framed::Ceiling => "ceilingframe",
            Framed::Roof => "roofframe",
            Framed::Dormer => "dormerframe",
        });
    }
    const KINDS: [(&str, &str); 6] = [
        ("column", "post"),
        ("girder", "beam"),
        ("wall-trim-", "walltrim"),
        ("wall-cast", "walltrim"),
        ("wainscot-", "wainscot"),
        ("ceiling-beam", "ceilingbeam"),
    ];
    KINDS.iter().find(|(start, _)| material.starts_with(start)).map(|(_, kind)| *kind)
}

/// The scene's meshes by (kind, object), in scene order.
pub(crate) struct Pieces<'s> {
    by: BTreeMap<(&'static str, u32), Vec<&'s Mesh>>,
}

impl<'s> Pieces<'s> {
    pub(crate) fn new(scene: &'s Scene3d) -> Pieces<'s> {
        let mut by: BTreeMap<(&'static str, u32), Vec<&'s Mesh>> = BTreeMap::new();
        for m in &scene.meshes {
            by.entry((kind_of(&m.material), m.object.0)).or_default().push(m);
        }
        Pieces { by }
    }

    /// The meshes of object `id` of `kind` (empty when it built none).
    pub(crate) fn get(&self, kind: &str, id: ArchId) -> &[&'s Mesh] {
        self.by.iter().find(|((k, n), _)| *k == kind && *n == id.0).map_or(&[], |(_, v)| v.as_slice())
    }

    /// The objects of `kind` that built meshes, in id order.
    pub(crate) fn ids(&self, kind: &str) -> Vec<ArchId> {
        self.by.keys().filter(|(k, _)| *k == kind).map(|&(_, n)| ArchId(n)).collect()
    }
}

/// An `IfcTriangulatedFaceSet` over `points` (x, y, z in metres) and `triangles` (0-based indices
/// into `points`; written 1-based as IFC wants). `None` without a triangle, or when an index is out
/// of range or a coordinate is not finite (nothing invalid is ever written).
pub(crate) fn faceset(w: &mut StepWriter, points: &[[f64; 3]], triangles: &[[u32; 3]]) -> Option<Ref> {
    if triangles.is_empty() || points.iter().flatten().any(|c| !c.is_finite()) || triangles.iter().flatten().any(|&i| i as usize >= points.len()) {
        return None;
    }
    let list = w.add("IfcCartesianPointList3D", vec![P::List(points.iter().map(|p| P::reals(p)).collect())]);
    let coord_index = P::List(triangles.iter().map(|t| P::List(t.iter().map(|&i| P::Int(i64::from(i) + 1)).collect())).collect());
    // Closed is left unknown ($): not every mesh of the 3D build is a closed shell.
    Some(w.add("IfcTriangulatedFaceSet", vec![P::Ref(list), P::Null, P::Null, coord_index, P::Null]))
}

/// The `IfcProductDefinitionShape` of a product whose body is `meshes` (one face set for all of
/// them), with z measured from `z0` (its storey's elevation), in the `Body` context `body_context`.
/// `None` when the meshes hold no triangle.
pub(crate) fn body(w: &mut StepWriter, body_context: Ref, meshes: &[&Mesh], z0: f64) -> Option<Ref> {
    let shape = representation(w, body_context, meshes, z0)?;
    Some(w.add("IfcProductDefinitionShape", vec![P::Null, P::Null, P::refs(&[shape])]))
}

/// The `IfcShapeRepresentation` of `meshes` alone, with z measured from `z0`, in the `Body` context
/// `body_context`; `None` when they hold no triangle. Pieces of one kind of geometry share one of these, so
/// an `IfcProductDefinitionShape` of each of them refers to it.
pub(crate) fn representation(w: &mut StepWriter, body_context: Ref, meshes: &[&Mesh], z0: f64) -> Option<Ref> {
    let mut points = Vec::new();
    let mut triangles = Vec::new();
    for m in meshes {
        let base = u32::try_from(points.len()).ok()?;
        points.extend(m.positions.iter().map(|p| [exact(p[0]), exact(p[1]), to_nm(exact(p[2]) - z0)]));
        for t in m.indices.chunks_exact(3) {
            triangles.push([base + t[0], base + t[1], base + t[2]]);
        }
    }
    let set = faceset(w, &points, &triangles)?;
    Some(w.add("IfcShapeRepresentation", vec![P::Ref(body_context), P::str("Body"), P::str("Tessellation"), P::refs(&[set])]))
}

/// A piece of the frame in its own frame: its mesh moved to its lowest corner and turned to run along +X, the
/// point it was moved from, and the three axes that turn it back where it stands.
#[derive(Clone, Debug)]
pub(crate) struct Local {
    pub mesh: Mesh,
    pub origin: [f64; 3],
    pub axes: [[f64; 3]; 3],
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let long = v.iter().fold(0.0, |s, c| s + c * c).sqrt();
    (long.is_finite() && long > 1e-9).then(|| [v[0] / long, v[1] / long, v[2] / long])
}

/// The mesh `mesh`, its z measured from `z0`, in its own frame: turned so that it runs along `run` and moved to
/// its lowest corner. `None` where the run has no direction or the mesh holds nothing.
pub(crate) fn local(mesh: &Mesh, z0: f64, run: [f64; 3]) -> Option<Local> {
    let a1 = unit(run)?;
    let guess = if a1[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let a2 = unit(cross(guess, a1))?;
    let a3 = cross(a1, a2);
    let turn = |p: [f64; 3]| [dot(p, a1), dot(p, a2), dot(p, a3)];
    let mut low = [f64::INFINITY; 3];
    let mut positions = Vec::with_capacity(mesh.positions.len());
    for p in &mesh.positions {
        let v = turn([f64::from(p[0]), f64::from(p[1]), f64::from(p[2]) - z0]);
        for i in 0..3 {
            low[i] = low[i].min(v[i]);
        }
        positions.push(v);
    }
    let mut mesh = mesh.clone();
    mesh.positions = positions.iter().map(|p| p.map(|v| (v as f32))).collect();
    mesh.normals = mesh.normals.iter().map(|n| turn([f64::from(n[0]), f64::from(n[1]), f64::from(n[2])]).map(|v| v as f32)).collect();
    for p in &mut mesh.positions {
        for i in 0..3 {
            p[i] -= low[i] as f32;
        }
    }
    if !low.iter().all(|v| v.is_finite()) {
        return None;
    }
    let origin = [
        low[0] * a1[0] + low[1] * a2[0] + low[2] * a3[0],
        low[0] * a1[1] + low[1] * a2[1] + low[2] * a3[1],
        low[0] * a1[2] + low[1] * a2[2] + low[2] * a3[2],
    ];
    Some(Local { mesh, origin, axes: [a1, a2, a3] })
}

/// The key that says two pieces hold the same shape: their corners in their own frame, to a tenth of a
/// millimetre, and their triangles.
pub(crate) fn shape_key(mesh: &Mesh) -> String {
    // Not "-0".
    let round = |v: f64| (v * 1e4).round() / 1e4 + 0.0;
    let mut out = String::new();
    for p in &mesh.positions {
        out.push_str(&format!("{} {} {};", round(f64::from(p[0])), round(f64::from(p[1])), round(f64::from(p[2]))));
    }
    out.push('|');
    for t in mesh.indices.chunks_exact(3) {
        out.push_str(&format!("{}/{}/{};", t[0], t[1], t[2]));
    }
    out
}

/// A mesh coordinate (f32) as the f64 of its shortest decimal: 2.55f32 is written 2.55, not the
/// 2.549999952316284 that widening gives.
fn exact(v: f32) -> f64 {
    v.to_string().parse().unwrap_or(f64::from(v))
}

/// A difference of two such values kept to the nanometre, so 5.25 - 2.7 is written 2.55.
fn to_nm(v: f64) -> f64 {
    (v * 1e9).round() / 1e9
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::step::StepHeader;

    fn square(material: &str, object: u32, z: f32) -> Mesh {
        Mesh {
            positions: vec![[0.0, 0.0, z], [1.0, 0.0, z], [1.0, 1.0, z], [0.0, 1.0, z]].into(),
            indices: vec![0, 1, 2, 0, 2, 3].into(),
            material: material.into(),
            object: ArchId(object),
            ..Mesh::default()
        }
    }

    #[test]
    fn materials_map_to_their_objects_kind() {
        assert_eq!(kind_of("wall"), "wall");
        assert_eq!(kind_of("wall-face:finish:brick"), "wall");
        assert_eq!(kind_of("window-glass"), "opening");
        assert_eq!(kind_of("door-leaf"), "opening");
        assert_eq!(kind_of("plant-trunk"), "plant");
        assert_eq!(kind_of("path-asphalt-driveway"), "path");
        assert_eq!(kind_of("light-lens-lit"), "light");
        assert_eq!(kind_of("roof"), "roof");
        assert_eq!(kind_of("fascia"), "fascia");
        assert_eq!(kind_of("terrain"), "terrain");
        assert_eq!(kind_of("sym:0123456789abcdef:1"), "furnishing");
        assert_eq!(kind_of("sym:missing:0"), "furnishing");
        assert_eq!(kind_of("paint:furnishing/f2/0"), "furnishing");
        assert_eq!(kind_of("something"), "other");
        // The pieces beside a skylight are the roof's, the ones beside a door the wall's.
        for (material, kind, name) in [
            ("frame-trimmer", "wallframe", "wall-w2-frame-trimmer"),
            ("frame-joist", "floorframe", "floor-r2-frame-joist"),
            ("frame-roof-trimmer:finish:wood", "roofframe", "roof-r2-frame-trimmer"),
        ] {
            assert_eq!((kind_of(material), crate::glb::board_name(material, ArchId(2)).as_deref()), (kind, Some(name)));
        }
    }

    #[test]
    fn kind_of_phase18_materials() {
        assert_eq!(kind_of("molding-room-base-2"), "molding");
        assert_eq!(kind_of("molding-room-crown-2"), "molding");
        assert_eq!(kind_of("molding-line"), "moldingline");
        assert_eq!(kind_of("countertop"), "countertop");
        assert_eq!(kind_of("countertop-waterfall"), "countertop");
        assert_eq!(kind_of("backsplash"), "backsplash");
        assert_eq!(kind_of("glass-wall"), "wall");
        assert_eq!(kind_of("niche-back:o3"), "wall");
        assert_eq!(kind_of("cabinet-crown"), "cabinet");
        assert_eq!(kind_of("cabinet-frame"), "cabinet");
        assert_eq!(kind_of("paint:countertop/ct3"), "countertop");
        assert_eq!(kind_of("paint:backsplash/bs2"), "backsplash");
        assert_eq!(kind_of("paint:furnishing/f0/0"), "furnishing");
        assert_eq!(kind_of("paint:wall/w0/left"), "other");
        for part in ["leaf", "frame", "casing"] {
            assert_eq!(kind_of(&format!("paint:opening/o0/{part}")), "opening", "{part}");
        }
    }

    #[test]
    fn electrical_materials_are_their_own_kind() {
        assert_eq!(kind_of("electrical:duplex"), "electrical");
        assert_eq!(kind_of("electrical:dimmer"), "electrical");
        assert_eq!(kind_of("electrical"), "other");
    }

    #[test]
    fn pieces_group_a_scene_by_object() {
        let scene = Scene3d {
            meshes: vec![square("wall", 1, 0.0), square("window-glass", 0, 1.0), square("window-frame", 0, 1.0), square("wall", 0, 0.0)],
            ..Scene3d::default()
        };
        let pieces = Pieces::new(&scene);
        assert_eq!(pieces.ids("wall"), vec![ArchId(0), ArchId(1)]);
        assert_eq!(pieces.get("opening", ArchId(0)).len(), 2);
        assert!(pieces.get("opening", ArchId(1)).is_empty());
    }

    #[test]
    fn ifc_wall_body_includes_its_exterior_face() {
        assert_eq!(kind_of("wall-brick"), "wall");
        assert_eq!(kind_of("roof-shingles"), "roof");
        assert_eq!(kind_of("floor-wood"), "floor");
        assert_eq!(kind_of("wall-bogus"), "other");
        let scene =
            Scene3d { meshes: vec![square("wall", 1, 0.0), square("wall-brick", 1, 0.0), square("floor-wood", 2, 0.0)], ..Scene3d::default() };
        let pieces = Pieces::new(&scene);
        assert_eq!(pieces.get("wall", ArchId(1)).len(), 2);
        assert_eq!(pieces.get("floor", ArchId(2)).len(), 1);
    }

    #[test]
    fn a_body_is_one_face_set_in_storey_coordinates() {
        let (a, b) = (square("wall", 0, 3.0), square("wall", 0, 5.5));
        let mut w = StepWriter::new();
        let ctx = w.add("IfcGeometricRepresentationSubContext", vec![]);
        assert!(body(&mut w, ctx, &[&a, &b], 3.0).is_some());
        let text = w.finish(&StepHeader::default());
        assert!(text.contains("#2=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(1.,0.,0.),(1.,1.,0.),(0.,1.,0.),(0.,0.,2.5),"), "{text}");
        assert!(text.contains("#3=IFCTRIANGULATEDFACESET(#2,$,$,((1,2,3),(1,3,4),(5,6,7),(5,7,8)),$);"), "{text}");
        assert!(text.contains("#4=IFCSHAPEREPRESENTATION(#1,'Body','Tessellation',(#3));"), "{text}");
        assert!(text.contains("#5=IFCPRODUCTDEFINITIONSHAPE($,$,(#4));"), "{text}");
    }

    #[test]
    fn coordinates_are_written_as_the_decimals_the_model_holds() {
        // 2.55f32 widened to f64 is 2.549999952316284, and 5.25 - 2.7 in f64 is 2.5499999999999998.
        let (a, b) = (square("space", 0, 2.55), square("space", 0, 5.25));
        let mut w = StepWriter::new();
        let ctx = w.add("IfcGeometricRepresentationSubContext", vec![]);
        assert!(body(&mut w, ctx, &[&a], 0.0).is_some());
        assert!(body(&mut w, ctx, &[&b], 2.7).is_some());
        let text = w.finish(&StepHeader::default());
        assert!(text.contains("#2=IFCCARTESIANPOINTLIST3D(((0.,0.,2.55),(1.,0.,2.55),"), "{text}");
        assert!(text.contains("IFCCARTESIANPOINTLIST3D(((0.,0.,2.55),(1.,0.,2.55),(1.,1.,2.55),(0.,1.,2.55)));\n#7="), "{text}");
        assert!(!text.contains("2.54999"), "{text}");
    }

    #[test]
    fn nothing_invalid_is_written() {
        let mut w = StepWriter::new();
        assert!(faceset(&mut w, &[[0.0; 3]], &[]).is_none(), "no triangle");
        assert!(faceset(&mut w, &[[0.0; 3]], &[[0, 0, 1]]).is_none(), "an index past the points");
        assert!(faceset(&mut w, &[[f64::NAN, 0.0, 0.0], [0.0; 3], [0.0; 3]], &[[0, 1, 2]]).is_none(), "a NaN");
        assert!(w.is_empty());
    }

    #[test]
    fn pieces_include_finished_faces_in_their_object_body() {
        let scene = Scene3d {
            meshes: vec![
                square("wall", 1, 0.0),
                square("wall-brick", 1, 0.0),
                square("roof", 0, 0.0),
                square("roof-shingles", 0, 0.0),
                square("floor", 2, 0.0),
                square("floor-wood", 2, 0.0),
            ],
            ..Scene3d::default()
        };
        let pieces = Pieces::new(&scene);
        assert_eq!(pieces.get("wall", ArchId(1)).len(), 2);
        assert_eq!(pieces.get("roof", ArchId(0)).len(), 2);
        assert_eq!(pieces.get("floor", ArchId(2)).len(), 2);
        assert_eq!(pieces.ids("wall"), vec![ArchId(1)]);
        assert_eq!(pieces.ids("roof"), vec![ArchId(0)]);
        assert_eq!(pieces.ids("floor"), vec![ArchId(2)]);
    }

    #[test]
    fn kind_of_maps_stair_railing_and_deck_parts() {
        for m in ["stair-tread", "stair-riser", "stair-stringer", "stair-skirt", "stair-landing"] {
            assert_eq!(kind_of(m), "stair", "{m}");
        }
        assert_eq!(kind_of("railing-post"), "railing");
        assert_eq!(kind_of("railing-baluster"), "railing");
        for m in ["deck-ledger", "deck-joist", "deck-rim", "deck-beam"] {
            assert_eq!(kind_of(m), "deck-member", "{m}");
        }
        assert_eq!(kind_of("deck-post"), "deck-post");
        assert_eq!(kind_of("deck-footing"), "deck-pier");
        assert_eq!(kind_of("deck"), "deck");
        assert_eq!(kind_of("window-grille"), "opening");
        assert_eq!(kind_of("door-grille"), "opening");
    }

    #[test]
    fn kind_of_bogus_finish_is_other() {
        assert_eq!(kind_of("wall-notafinish"), "other");
        assert_eq!(kind_of("roof-notafinish"), "other");
        assert_eq!(kind_of("floor-notafinish"), "other");
    }

    #[test]
    fn pieces_group_phase17_meshes_by_kind_and_object() {
        let scene = Scene3d {
            meshes: vec![
                square("stair-tread", 1, 0.0),
                square("stair-riser", 1, 0.0),
                square("stair-tread", 2, 0.0),
                square("railing-post", 1, 0.0),
                square("deck-joist", 3, 0.0),
                square("deck-joist", 3, 0.0),
                square("deck-post", 3, 0.0),
            ],
            ..Scene3d::default()
        };
        let pieces = Pieces::new(&scene);
        assert_eq!(pieces.ids("stair"), vec![ArchId(1), ArchId(2)]);
        assert_eq!(pieces.get("stair", ArchId(1)).len(), 2);
        assert_eq!(pieces.get("stair", ArchId(2)).len(), 1);
        assert_eq!(pieces.ids("railing"), vec![ArchId(1)]);
        assert_eq!(pieces.get("railing", ArchId(1)).len(), 1);
        assert_eq!(pieces.ids("deck-member"), vec![ArchId(3)]);
        assert_eq!(pieces.get("deck-member", ArchId(3)).len(), 2);
        assert_eq!(pieces.ids("deck-post"), vec![ArchId(3)]);
        assert_eq!(pieces.get("deck-post", ArchId(3)).len(), 1);
    }
}
