//! Phase-15 cover plates for outlets and switches.

use std::collections::BTreeSet;

use cadcraft_doc::arch::{ElectricalDevice, ElectricalKind, Port};
use cadcraft_doc::{ArchId, ArchModel};
use cadcraft_geom::{Vec2, Vec3};

/// A low-voltage port kind on a combination plate.
pub type PortKind = Port;

use crate::solid::{Frame, push_profile};
use crate::{MaterialDef, Mesh, Scene3d};

/// The plate's standard size: width along the wall, depth proud of the face, height.
pub const PLATE: [f64; 3] = [0.07, 0.006, 0.115];

/// Width of one gang bay.
const GANG_WIDTH: f64 = 0.046;

/// Preferred vertical spacing of two jacks in one row of a gang.
const ROW_HEIGHT: f64 = 0.025;

const BOX_EPS: f64 = 1e-9;

/// The plate's placed box used for probing before a mesh is built.
#[derive(Clone, Debug, PartialEq)]
pub struct PlateBox {
    pub id: ArchId,
    pub at: [f64; 2],
    pub along: [f64; 2],
    pub normal: [f64; 2],
    pub half: [f64; 2],
    pub depth: f64,
    pub z: [f64; 2],
    pub level: f64,
}

impl PlateBox {
    /// Whether `p` is inside the plate box: its sides and wall face count as inside, its outer
    /// face does not.
    pub fn contains(&self, p: Vec3) -> bool {
        if !p.is_finite() {
            return false;
        }
        let u = (p.x - self.at[0]) * self.along[0] + (p.y - self.at[1]) * self.along[1];
        let v = (p.x - self.at[0]) * self.normal[0] + (p.y - self.at[1]) * self.normal[1];
        u.abs() <= self.half[0] + BOX_EPS && v >= -BOX_EPS && v <= self.depth + BOX_EPS && p.z >= self.z[0] - BOX_EPS && p.z < self.z[1]
    }
}

/// The material key a plate uses in the scene.
pub fn plate_material(kind: ElectricalKind) -> String {
    format!("electrical:{}", kind.key())
}

/// The placed plate box on a level, exact and symbol-free for probing.
pub fn plate_box(d: &ElectricalDevice, place: &cadcraft_arch::electrical::DevicePlace, level: f64) -> PlateBox {
    let size = cadcraft_arch::electrical::plate_size(d);
    let half_width = size[0] / 2.0;
    PlateBox {
        id: d.id,
        at: [place.at.x, place.at.y],
        along: [place.along.x, place.along.y],
        normal: [place.normal.x, place.normal.y],
        half: [half_width, PLATE[2] / 2.0],
        depth: PLATE[1],
        z: [place.z - PLATE[2] / 2.0, place.z + PLATE[2] / 2.0],
        level,
    }
}

/// Build the plate mesh for `d` at `place`; an absent place or an invalid location returns no mesh.
pub fn plate_meshes(d: &ElectricalDevice, place: Option<&cadcraft_arch::electrical::DevicePlace>) -> Vec<Mesh> {
    let Some(place) = place else {
        return Vec::new();
    };
    // A device whose placement carries a non-finite number builds nothing rather than NaN vertices.
    if !place.at.is_finite() || !place.along.is_finite() || !place.normal.is_finite() || !place.z.is_finite() {
        return Vec::new();
    }
    let size = cadcraft_arch::electrical::plate_size(d);
    let half_width = size[0] / 2.0;
    let depth = PLATE[1];
    let half_height = PLATE[2] / 2.0;
    let base = Vec2::new(place.at.x, place.at.y);
    let z0 = place.z - half_height;
    let z1 = place.z + half_height;

    // Build the plate body
    let ring = [
        base + place.along * -half_width + place.normal * 0.0,
        base + place.along * half_width + place.normal * 0.0,
        base + place.along * half_width + place.normal * depth,
        base + place.along * -half_width + place.normal * depth,
    ];
    let mut mesh = Mesh::new(&plate_material(d.kind), d.id);
    mesh.push_prism(&ring, z0, z1);

    // Build the per-gang features, then the low-voltage ports once for the whole device.
    // A single low-voltage plate lists no ports, so it carries one jack of its own kind.
    let own_port: Vec<Port> = own_port(d.kind).into_iter().collect();
    let ports: &[Port] = if d.ports.is_empty() { &own_port } else { &d.ports };
    // The plate body is `plate_size` wide, so the features are spread over the gangs that width
    // carries: a count the data model does not carry builds no face off the plate.
    let gangs = plate_gang_capacity(size[0]).min(d.gangs.max(1));
    for i in 0..gangs {
        let center_u = (i as f64 - (gangs as f64 - 1.0) / 2.0) * GANG_WIDTH;
        let center = base + place.along * center_u + place.normal * depth;
        build_gang_feature(&mut mesh, d, center, place, z0, z1, half_height);
    }
    build_port_features(&mut mesh, gangs, ports, base, place, depth, z0, z1, half_height);

    if mesh.indices.is_empty() { Vec::new() } else { vec![mesh] }
}

/// The jack a single-purpose low-voltage plate carries; `None` for every other kind.
fn own_port(kind: ElectricalKind) -> Option<Port> {
    match kind {
        ElectricalKind::Data => Some(Port::Data),
        ElectricalKind::Phone => Some(Port::Phone),
        ElectricalKind::Coax => Some(Port::Coax),
        ElectricalKind::Hdmi => Some(Port::Hdmi),
        ElectricalKind::Usb => Some(Port::Usb),
        _ => None,
    }
}

/// How many gangs the plate's `width` carries at one gang bay each, never fewer than one.
fn plate_gang_capacity(width: f64) -> u8 {
    if !width.is_finite() {
        return 1;
    }
    let bays = ((width - PLATE[0]).max(0.0) / GANG_WIDTH).round().max(0.0);
    u8::try_from(bays as i64 + 1).unwrap_or(u8::MAX)
}

/// A box face `width` along the wall and `height` high, centred on `center` (on the plate face)
/// at `center_z`, standing `proud` of the plate.
fn push_face(mesh: &mut Mesh, center: Vec2, place: &cadcraft_arch::electrical::DevicePlace, width: f64, height: f64, proud: f64, center_z: f64) {
    let face = center + place.normal * proud;
    let half = place.along * (width / 2.0);
    let ring = [center - half, center + half, face + half, face - half];
    mesh.push_prism(&ring, center_z - height / 2.0, center_z + height / 2.0);
}

/// A 16-sided round face of `diameter` lying on the plate face, standing `proud` of it.
fn push_round_face(mesh: &mut Mesh, center: Vec2, place: &cadcraft_arch::electrical::DevicePlace, diameter: f64, proud: f64, center_z: f64) {
    const SIDES: u32 = 16;
    let Some(frame) = Frame::new(center, place.along, center_z) else {
        return;
    };
    let ring: Vec<Vec2> =
        (0..SIDES).map(|i| Vec2::polar(Vec2::new(0.0, 0.0), diameter / 2.0, std::f64::consts::TAU * f64::from(i) / f64::from(SIDES))).collect();
    // The frame's `t` runs left of `along`, which is into the wall on one of its two sides.
    let out = if frame.left().dot(place.normal) < 0.0 { -proud } else { proud };
    push_profile(mesh, &ring, out.min(0.0), out.max(0.0), &frame);
}

/// Build the feature (switch lever, receptacle, jack, etc.) for one gang.
fn build_gang_feature(
    mesh: &mut Mesh,
    d: &ElectricalDevice,
    center: Vec2,
    place: &cadcraft_arch::electrical::DevicePlace,
    z0: f64,
    z1: f64,
    half_height: f64,
) {
    let depth = PLATE[1];
    let center_z = (z0 + z1) / 2.0;

    match d.kind {
        ElectricalKind::Duplex => {
            if d.style == cadcraft_doc::arch::PlateStyle::Decorator {
                // Decorator outlet: rectangular insert 33 x 67 mm with two receptacles
                let w = 0.033;
                let h = 0.067;
                let proud = 0.001;
                let ring = [
                    center + place.along * -w / 2.0 + place.normal * depth,
                    center + place.along * w / 2.0 + place.normal * depth,
                    center + place.along * w / 2.0 + place.normal * (depth + proud),
                    center + place.along * -w / 2.0 + place.normal * (depth + proud),
                ];
                mesh.push_prism(&ring, center_z - h / 2.0, center_z + h / 2.0);
                push_decorator_receptacles(mesh, center, place, depth + proud, center_z);
            } else {
                // Toggle-style outlet: two receptacle recess faces stacked
                let w = 0.028;
                let h = 0.022;
                let proud = 0.001;
                let gap = 0.008;
                for dy in [-1.0, 1.0] {
                    let cz = center_z + dy * (h / 2.0 + gap / 2.0);
                    let ring = [
                        center + place.along * -w / 2.0 + place.normal * depth,
                        center + place.along * w / 2.0 + place.normal * depth,
                        center + place.along * w / 2.0 + place.normal * (depth + proud),
                        center + place.along * -w / 2.0 + place.normal * (depth + proud),
                    ];
                    mesh.push_prism(&ring, cz - h / 2.0, cz + h / 2.0);
                }
            }
        }
        ElectricalKind::Gfci => {
            if d.style == cadcraft_doc::arch::PlateStyle::Decorator {
                // Decorator GFCI: insert with two receptacles and two buttons
                let w = 0.033;
                let h = 0.067;
                let proud = 0.001;
                let ring = [
                    center + place.along * -w / 2.0 + place.normal * depth,
                    center + place.along * w / 2.0 + place.normal * depth,
                    center + place.along * w / 2.0 + place.normal * (depth + proud),
                    center + place.along * -w / 2.0 + place.normal * (depth + proud),
                ];
                mesh.push_prism(&ring, center_z - h / 2.0, center_z + h / 2.0);
                push_decorator_receptacles(mesh, center, place, depth + proud, center_z);
                // Two small buttons between receptacles
                let bw = 0.008;
                let bh = 0.006;
                let bp = 0.002;
                for dx in [-1.0, 1.0] {
                    let bx = center + place.along * (dx * 0.006);
                    let ring = [
                        bx + place.along * -bw / 2.0 + place.normal * (depth + proud),
                        bx + place.along * bw / 2.0 + place.normal * (depth + proud),
                        bx + place.along * bw / 2.0 + place.normal * (depth + proud + bp),
                        bx + place.along * -bw / 2.0 + place.normal * (depth + proud + bp),
                    ];
                    mesh.push_prism(&ring, center_z - bh / 2.0, center_z + bh / 2.0);
                }
            } else {
                // Toggle-style GFCI: two receptacle faces plus two buttons
                let w = 0.028;
                let h = 0.022;
                let proud = 0.001;
                let gap = 0.008;
                for dy in [-1.0, 1.0] {
                    let cz = center_z + dy * (h / 2.0 + gap / 2.0);
                    let ring = [
                        center + place.along * -w / 2.0 + place.normal * depth,
                        center + place.along * w / 2.0 + place.normal * depth,
                        center + place.along * w / 2.0 + place.normal * (depth + proud),
                        center + place.along * -w / 2.0 + place.normal * (depth + proud),
                    ];
                    mesh.push_prism(&ring, cz - h / 2.0, cz + h / 2.0);
                }
                // Two small buttons between
                let bw = 0.008;
                let bh = 0.006;
                let bp = 0.002;
                for dx in [-1.0, 1.0] {
                    let bx = center + place.along * (dx * 0.006);
                    let ring = [
                        bx + place.along * -bw / 2.0 + place.normal * (depth + proud),
                        bx + place.along * bw / 2.0 + place.normal * (depth + proud),
                        bx + place.along * bw / 2.0 + place.normal * (depth + proud + bp),
                        bx + place.along * -bw / 2.0 + place.normal * (depth + proud + bp),
                    ];
                    mesh.push_prism(&ring, center_z - bh / 2.0, center_z + bh / 2.0);
                }
            }
        }
        k if k.is_switch() => match d.style {
            // A small lever box, or a wide decorator rocker.
            cadcraft_doc::arch::PlateStyle::Toggle => push_face(mesh, center, place, 0.010, 0.024, 0.010, center_z),
            cadcraft_doc::arch::PlateStyle::Decorator => push_face(mesh, center, place, 0.033, 0.067, 0.003, center_z),
        },
        ElectricalKind::Outlet240 => push_round_face(mesh, center, place, 0.040, 0.001, center_z),
        // Low-voltage ports are built once for the whole device by `build_port_features`,
        // which spreads them over the gangs; a combo plate otherwise carries no switch face.
        _ => {}
    }
}

/// Two stacked receptacle faces on a decorator insert, standing `proud` out of it.
fn push_decorator_receptacles(mesh: &mut Mesh, center: Vec2, place: &cadcraft_arch::electrical::DevicePlace, face: f64, center_z: f64) {
    let w = 0.028;
    let h = 0.022;
    let proud = 0.001;
    let gap = 0.008;
    for dy in [-1.0, 1.0] {
        let cz = center_z + dy * (h / 2.0 + gap / 2.0);
        let ring = [
            center + place.along * -w / 2.0 + place.normal * face,
            center + place.along * w / 2.0 + place.normal * face,
            center + place.along * w / 2.0 + place.normal * (face + proud),
            center + place.along * -w / 2.0 + place.normal * (face + proud),
        ];
        mesh.push_prism(&ring, cz - h / 2.0, cz + h / 2.0);
    }
}

/// Build one jack face per low-voltage port, spread over the gangs in rows.
///
/// The jacks stay inside the plate: the row spacing shrinks when there are so many of
/// them that a 25 mm stack would run past the plate's top or bottom edge.
#[allow(clippy::too_many_arguments)]
fn build_port_features(
    mesh: &mut Mesh,
    gangs: u8,
    ports: &[Port],
    base: Vec2,
    place: &cadcraft_arch::electrical::DevicePlace,
    depth: f64,
    z0: f64,
    z1: f64,
    half_height: f64,
) {
    if ports.is_empty() {
        return;
    }
    let center_z = (z0 + z1) / 2.0;
    // Rows share the ports: `per_gang` jacks in each bay.
    let per_gang = ports.len().div_ceil(gangs as usize);
    let room = (half_height - 0.006).max(0.0);
    let row_height = if per_gang > 1 { (2.0 * room / (per_gang as f64 - 1.0)).min(ROW_HEIGHT) } else { 0.0 };

    for (i, port) in ports.iter().enumerate() {
        let gang_idx = i / per_gang;
        let port_idx = i % per_gang;
        let center_u = (gang_idx as f64 - (gangs as f64 - 1.0) / 2.0) * GANG_WIDTH;
        let pc = base + place.along * center_u;
        let pz = center_z + (port_idx as f64 - (per_gang as f64 - 1.0) / 2.0) * row_height;

        match port {
            Port::Data => {
                let w = 0.012;
                let h = 0.010;
                let proud = 0.001;
                let ring = [
                    pc + place.along * -w / 2.0 + place.normal * depth,
                    pc + place.along * w / 2.0 + place.normal * depth,
                    pc + place.along * w / 2.0 + place.normal * (depth + proud),
                    pc + place.along * -w / 2.0 + place.normal * (depth + proud),
                ];
                mesh.push_prism(&ring, pz - h / 2.0, pz + h / 2.0);
            }
            Port::Phone => {
                let w = 0.010;
                let h = 0.008;
                let proud = 0.001;
                let ring = [
                    pc + place.along * -w / 2.0 + place.normal * depth,
                    pc + place.along * w / 2.0 + place.normal * depth,
                    pc + place.along * w / 2.0 + place.normal * (depth + proud),
                    pc + place.along * -w / 2.0 + place.normal * (depth + proud),
                ];
                mesh.push_prism(&ring, pz - h / 2.0, pz + h / 2.0);
            }
            Port::Coax => {
                let r = 0.0045;
                let proud = 0.008;
                let ring = [
                    pc + place.along * -r + place.normal * depth,
                    pc + place.along * r + place.normal * depth,
                    pc + place.along * r + place.normal * (depth + proud),
                    pc + place.along * -r + place.normal * (depth + proud),
                ];
                mesh.push_prism(&ring, pz - r, pz + r);
            }
            Port::Hdmi => {
                let w = 0.015;
                let h = 0.006;
                let proud = 0.001;
                let ring = [
                    pc + place.along * -w / 2.0 + place.normal * depth,
                    pc + place.along * w / 2.0 + place.normal * depth,
                    pc + place.along * w / 2.0 + place.normal * (depth + proud),
                    pc + place.along * -w / 2.0 + place.normal * (depth + proud),
                ];
                mesh.push_prism(&ring, pz - h / 2.0, pz + h / 2.0);
            }
            Port::Usb => {
                let w = 0.013;
                let h = 0.006;
                let proud = 0.001;
                let ring = [
                    pc + place.along * -w / 2.0 + place.normal * depth,
                    pc + place.along * w / 2.0 + place.normal * depth,
                    pc + place.along * w / 2.0 + place.normal * (depth + proud),
                    pc + place.along * -w / 2.0 + place.normal * (depth + proud),
                ];
                mesh.push_prism(&ring, pz - h / 2.0, pz + h / 2.0);
            }
        }
    }
}

/// The placed box of `d` in `model`, on the level's elevation.
pub fn plate_box_of(model: &ArchModel, d: &ElectricalDevice) -> Option<PlateBox> {
    let place = cadcraft_arch::electrical::place_device(model, d).ok()?;
    Some(plate_box(d, &place, crate::level_for(model, d.level).elevation))
}

/// Add a material definition for each distinct plate kind in the scene.
pub fn plate_materials(model: &ArchModel, scene: &mut Scene3d) {
    let keys: BTreeSet<String> = model.electrical.iter().map(|d| plate_material(d.kind)).collect();
    let base = srgb_to_linear([0xf2, 0xf0, 0xea]);
    for key in keys {
        scene.materials.insert(key.clone(), MaterialDef { base_color: [base[0], base[1], base[2], 1.0], roughness: 0.6, ..Default::default() });
    }
}

fn srgb_to_linear(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    })
}

#[cfg(test)]
mod tests {
    use cadcraft_arch::electrical::place_device;
    use cadcraft_doc::arch::{ElectricalDevice, ElectricalKind, PlateStyle, Port, WallSide};
    use cadcraft_doc::{ArchId, ArchModel, Wall};
    use cadcraft_geom::{Vec2, Vec3};

    use super::*;

    fn wall(model: &mut ArchModel, id: u32, start: Vec2, end: Vec2) -> ArchId {
        model.push_wall(Wall { id: ArchId(id), start, end, thickness: 0.2, height: 2.4, ..Wall::default() })
    }

    #[test]
    fn a_plate_is_a_closed_box_on_the_wall_face() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.5,
            height: 0.3,
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let meshes = plate_meshes(&d, Some(&place));
        assert_eq!(meshes.len(), 1);
        let mesh = &meshes[0];
        assert!(mesh.is_manifold());
        assert_eq!(mesh.material, "electrical:duplex");
        let bounds = mesh.bounds();
        assert!((bounds.max[0] - bounds.min[0] - 0.07).abs() < 1e-6, "width should stay within a single-gang plate");
        assert!(bounds.max[1] - bounds.min[1] <= 0.006 + 0.012 + 1e-6, "device profile should stay within the plate face plus 12 mm proud");
        assert!((bounds.max[2] - bounds.min[2] - 0.115).abs() < 1e-6, "height should be the plate height");
        assert!((bounds.min[1] - place.at.y).abs() < 1e-6, "back face should sit on the wall face plane");
        let box_ = plate_box(&d, &place, 0.0);
        let center = Vec3::new(place.at.x, place.at.y, place.z);
        assert!(box_.contains(center));
        assert!(box_.contains(Vec3::new(place.at.x, place.at.y + 0.003, place.z)));
        assert!(!box_.contains(Vec3::new(place.at.x, place.at.y + 0.007, place.z)));
        assert!(!box_.contains(Vec3::new(place.at.x + 0.04, place.at.y, place.z)));
        assert!(!box_.contains(Vec3::new(place.at.x, place.at.y, place.z + 0.06)));
    }

    #[test]
    fn a_plate_that_cannot_be_placed_builds_nothing() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let bad = ElectricalDevice { id: ArchId(0), wall: w, side: WallSide::Left, offset: 4.1, ..Default::default() };
        assert!(place_device(&model, &bad).is_err());
        assert!(plate_meshes(&bad, None).is_empty());
        assert!(plate_box_of(&model, &bad).is_none());

        let missing = ElectricalDevice { id: ArchId(1), wall: ArchId(123), side: WallSide::Right, offset: 1.5, ..Default::default() };
        assert!(place_device(&model, &missing).is_err());
        assert!(plate_box_of(&model, &missing).is_none());
    }

    #[test]
    fn plate_materials_are_off_white_and_rough() {
        let mut model = ArchModel::default();
        let mut scene = Scene3d::default();
        plate_materials(&model, &mut scene);
        assert!(scene.materials.is_empty());

        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        model.push_electrical(ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.5,
            height: 0.3,
            ..Default::default()
        });

        scene = Scene3d::default();
        plate_materials(&model, &mut scene);
        let def = scene.materials.get("electrical:duplex").unwrap();
        assert!((def.roughness - 0.6).abs() < 1e-9);
        assert_eq!(def.metallic, 0.0);
        assert_eq!(def.base_color[3], 1.0);
        let expected = srgb_to_linear([0xf2, 0xf0, 0xea]);
        for i in 0..3 {
            assert!((def.base_color[i] - expected[i]).abs() < 1e-3, "offset at {i}: {} vs {}", def.base_color[i], expected[i]);
        }
    }

    #[test]
    fn a_plate_on_a_y_oriented_wall() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(0.0, 4.0));
        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let meshes = plate_meshes(&d, Some(&place));
        assert_eq!(meshes.len(), 1);
        let mesh = &meshes[0];
        assert!(mesh.is_manifold());
        let bounds = mesh.bounds();
        assert!(
            (bounds.max[0] - bounds.min[0]).abs() <= 0.006 + 0.012 + 1e-6,
            "device depth should stay within the plate thickness plus 12 mm proud"
        );
        assert!((bounds.max[1] - bounds.min[1] - 0.07).abs() < 1e-6, "width should be along the wall direction");
        assert!((bounds.max[2] - bounds.min[2] - 0.115).abs() < 1e-6);
    }

    #[test]
    fn plate_materials_deduplicates_kinds() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        model.push_electrical(ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.0,
            height: 0.3,
            ..Default::default()
        });
        model.push_electrical(ElectricalDevice {
            id: ArchId(1),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            ..Default::default()
        });

        let mut scene = Scene3d::default();
        plate_materials(&model, &mut scene);
        assert_eq!(scene.materials.len(), 1, "two devices of the same kind should add one material");
        assert!(scene.materials.contains_key("electrical:duplex"));
    }

    #[test]
    fn plate_materials_adds_one_per_kind() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        model.push_electrical(ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.0,
            height: 0.3,
            ..Default::default()
        });
        model.push_electrical(ElectricalDevice {
            id: ArchId(1),
            kind: ElectricalKind::Gfci,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            ..Default::default()
        });

        let mut scene = Scene3d::default();
        plate_materials(&model, &mut scene);
        assert_eq!(scene.materials.len(), 2, "two different kinds should add two materials");
        assert!(scene.materials.contains_key("electrical:duplex"));
        assert!(scene.materials.contains_key("electrical:gfci"));
    }

    #[test]
    fn plate_box_contains_rejects_nan_point() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.5,
            height: 0.3,
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let box_ = plate_box(&d, &place, 0.0);
        assert!(!box_.contains(Vec3::new(f64::NAN, 0.0, 0.0)));
        assert!(!box_.contains(Vec3::new(0.0, f64::NAN, 0.0)));
        assert!(!box_.contains(Vec3::new(0.0, 0.0, f64::NAN)));
    }

    #[test]
    fn plate_box_contains_rejects_huge_point() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.5,
            height: 0.3,
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let box_ = plate_box(&d, &place, 0.0);
        assert!(!box_.contains(Vec3::new(1e300, 0.0, 0.0)));
        assert!(!box_.contains(Vec3::new(0.0, 1e300, 0.0)));
        assert!(!box_.contains(Vec3::new(0.0, 0.0, 1e300)));
    }

    #[test]
    fn plate_meshes_returns_exactly_one_mesh() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.5,
            height: 0.3,
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let meshes = plate_meshes(&d, Some(&place));
        assert_eq!(meshes.len(), 1, "plate_meshes should return exactly one mesh");
    }

    #[test]
    fn a_plate_at_the_wall_start() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 0.06,
            height: 0.3,
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let meshes = plate_meshes(&d, Some(&place));
        assert_eq!(meshes.len(), 1);
        let mesh = &meshes[0];
        assert!(mesh.is_manifold());
        let bounds = mesh.bounds();
        assert!((bounds.max[0] - bounds.min[0] - 0.07).abs() < 1e-6);
        assert!((bounds.max[1] - bounds.min[1]).abs() <= 0.006 + 0.012 + 1e-6);
        assert!((bounds.max[2] - bounds.min[2] - 0.115).abs() < 1e-6);
    }

    #[test]
    fn a_plate_at_the_wall_end() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 3.94,
            height: 0.3,
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let meshes = plate_meshes(&d, Some(&place));
        assert_eq!(meshes.len(), 1);
        let mesh = &meshes[0];
        assert!(mesh.is_manifold());
        let bounds = mesh.bounds();
        assert!((bounds.max[0] - bounds.min[0] - 0.07).abs() < 1e-6);
        assert!((bounds.max[1] - bounds.min[1]).abs() <= 0.006 + 0.012 + 1e-6);
        assert!((bounds.max[2] - bounds.min[2] - 0.115).abs() < 1e-6);
    }

    #[test]
    fn one_gang_toggle_plate_box_is_unchanged() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.5,
            height: 0.3,
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let box_ = plate_box(&d, &place, 0.0);
        // One gang: half width should be 0.07/2 = 0.035
        assert!((box_.half[0] - 0.035).abs() < 1e-9, "half width should be 0.035 for one gang");
        assert!((box_.half[1] - 0.0575).abs() < 1e-9, "half height should be 0.0575");
        assert!((box_.depth - 0.006).abs() < 1e-9, "depth should be 0.006");
    }

    #[test]
    fn plate_width_follows_gangs() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        // 1 gang
        let d1 = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.0,
            height: 0.3,
            gangs: 1,
            ..Default::default()
        };
        let place1 = place_device(&model, &d1).unwrap();
        let box1 = plate_box(&d1, &place1, 0.0);

        // 2 gangs
        let d2 = ElectricalDevice {
            id: ArchId(1),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            gangs: 2,
            ..Default::default()
        };
        let place2 = place_device(&model, &d2).unwrap();
        let box2 = plate_box(&d2, &place2, 0.0);

        // 3 gangs
        let d3 = ElectricalDevice {
            id: ArchId(2),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 3.0,
            height: 0.3,
            gangs: 3,
            ..Default::default()
        };
        let place3 = place_device(&model, &d3).unwrap();
        let box3 = plate_box(&d3, &place3, 0.0);

        // Width should increase with gangs
        assert!(box1.half[0] < box2.half[0], "2-gang plate should be wider than 1-gang");
        assert!(box2.half[0] < box3.half[0], "3-gang plate should be wider than 2-gang");
        // Each additional gang adds 46mm
        assert!((box2.half[0] - box1.half[0] - 0.023).abs() < 1e-9, "each gang adds 23mm to half width");
        assert!((box3.half[0] - box2.half[0] - 0.023).abs() < 1e-9, "each gang adds 23mm to half width");
    }

    #[test]
    fn decorator_and_toggle_meshes_differ() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        let toggle = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.0,
            height: 0.3,
            style: cadcraft_doc::arch::PlateStyle::Toggle,
            ..Default::default()
        };
        let decorator = ElectricalDevice {
            id: ArchId(1),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            style: cadcraft_doc::arch::PlateStyle::Decorator,
            ..Default::default()
        };

        let place_toggle = place_device(&model, &toggle).unwrap();
        let place_decorator = place_device(&model, &decorator).unwrap();

        let meshes_toggle = plate_meshes(&toggle, Some(&place_toggle));
        let meshes_decorator = plate_meshes(&decorator, Some(&place_decorator));

        assert_eq!(meshes_toggle.len(), 1);
        assert_eq!(meshes_decorator.len(), 1);

        // Toggle has two receptacle faces, decorator has one insert
        let toggle_mesh = &meshes_toggle[0];
        let decorator_mesh = &meshes_decorator[0];

        // They should have different vertex counts (different geometry)
        assert_ne!(toggle_mesh.positions.len(), decorator_mesh.positions.len(), "toggle and decorator should have different geometry");
    }

    #[test]
    fn combo_builds_one_jack_per_port() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Combo,
            wall: w,
            side: WallSide::Left,
            offset: 1.5,
            height: 0.3,
            gangs: 2,
            ports: vec![Port::Data, Port::Phone, Port::Coax],
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let meshes = plate_meshes(&d, Some(&place));
        assert_eq!(meshes.len(), 1);
        let mesh = &meshes[0];
        assert!(mesh.is_manifold());

        // Each closed prism contributes six quad faces: the plate plus three jack faces.
        let face_count = mesh.indices.len() / 3 / 2;
        assert_eq!(face_count, 6 + 3 * 6, "should have plate + 3 jacks");
    }

    #[test]
    fn device_meshes_stay_inside_the_plate_outline() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Gfci,
            wall: w,
            side: WallSide::Left,
            offset: 1.5,
            height: 0.3,
            gangs: 2,
            style: cadcraft_doc::arch::PlateStyle::Decorator,
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let box_ = plate_box(&d, &place, 0.0);
        let meshes = plate_meshes(&d, Some(&place));
        assert_eq!(meshes.len(), 1);
        let mesh = &meshes[0];
        let bounds = mesh.bounds();

        // All vertices should be within the plate outline
        let half_width = box_.half[0];
        let half_height = box_.half[1];
        let depth = box_.depth;
        let z0 = box_.z[0];
        let z1 = box_.z[1];

        for v in &mesh.positions {
            let u = (v[0] as f64 - place.at.x) * place.along.x + (v[1] as f64 - place.at.y) * place.along.y;
            let n = (v[0] as f64 - place.at.x) * place.normal.x + (v[1] as f64 - place.at.y) * place.normal.y;
            assert!(u.abs() <= half_width + 1e-6, "vertex outside plate width: u={}", u);
            assert!(n >= -1e-6 && n <= depth + 0.012 + 1e-6, "vertex outside plate depth: n={}", n);
            assert!(v[2] as f64 >= z0 - 1e-6 && v[2] as f64 <= z1 + 1e-6, "vertex outside plate height: z={}", v[2]);
        }
    }

    /// Every vertex of a device's meshes lies inside the plate's box, proud by at most 12 mm.
    fn assert_inside_plate(d: &ElectricalDevice, place: &cadcraft_arch::electrical::DevicePlace) {
        let meshes = plate_meshes(d, Some(place));
        assert_eq!(meshes.len(), 1, "a placed device builds one mesh");
        let box_ = plate_box(d, place, 0.0);
        for v in &meshes[0].positions {
            let u = (v[0] as f64 - place.at.x) * place.along.x + (v[1] as f64 - place.at.y) * place.along.y;
            let n = (v[0] as f64 - place.at.x) * place.normal.x + (v[1] as f64 - place.at.y) * place.normal.y;
            assert!(u.abs() <= box_.half[0] + 1e-6, "vertex outside the plate width: u={u}");
            assert!(n >= -1e-6 && n <= box_.depth + 0.012 + 1e-6, "vertex outside the plate depth: n={n}");
            assert!(v[2] as f64 >= box_.z[0] - 1e-6 && v[2] as f64 <= box_.z[1] + 1e-6, "vertex outside the plate height: z={}", v[2]);
        }
    }

    #[test]
    fn combo_ports_are_built_once_for_the_device() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let ports = || vec![Port::Data, Port::Phone, Port::Coax];

        let one = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Combo,
            wall: w,
            side: WallSide::Left,
            offset: 1.0,
            height: 0.3,
            gangs: 1,
            ports: ports(),
            ..Default::default()
        };
        let two = ElectricalDevice {
            id: ArchId(1),
            kind: ElectricalKind::Combo,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            gangs: 2,
            ports: ports(),
            ..Default::default()
        };

        let p1 = place_device(&model, &one).unwrap();
        let p2 = place_device(&model, &two).unwrap();
        let m1 = plate_meshes(&one, Some(&p1));
        let m2 = plate_meshes(&two, Some(&p2));
        assert_eq!(m1.len(), 1);
        assert_eq!(m2.len(), 1);
        assert_eq!(m1[0].positions.len(), m2[0].positions.len(), "the jacks are built once for the device, so a wider plate adds no jacks");
        assert!(m2[0].is_manifold());
    }

    #[test]
    fn many_ports_stay_inside_the_plate() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        for n in 1..=8usize {
            let d = ElectricalDevice {
                id: ArchId(0),
                kind: ElectricalKind::Combo,
                wall: w,
                side: WallSide::Left,
                offset: 1.5,
                height: 0.3,
                gangs: 1,
                ports: vec![Port::Data; n],
                ..Default::default()
            };
            let place = place_device(&model, &d).unwrap();
            assert_inside_plate(&d, &place);
        }
    }

    #[test]
    fn a_decorator_outlet_carries_its_two_receptacles() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        let toggle = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.0,
            height: 0.3,
            style: cadcraft_doc::arch::PlateStyle::Toggle,
            ..Default::default()
        };
        let decorator = ElectricalDevice {
            id: ArchId(1),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            style: cadcraft_doc::arch::PlateStyle::Decorator,
            ..Default::default()
        };

        let p_toggle = place_device(&model, &toggle).unwrap();
        let p_decorator = place_device(&model, &decorator).unwrap();
        let m_toggle = plate_meshes(&toggle, Some(&p_toggle));
        let m_decorator = plate_meshes(&decorator, Some(&p_decorator));
        assert_inside_plate(&decorator, &p_decorator);

        assert_eq!(m_decorator[0].indices.len(), 12 * 4 * 3, "plate, insert and two receptacles");
        assert!(m_decorator[0].indices.len() > m_toggle[0].indices.len(), "the decorator insert carries its receptacles");
    }

    /// The plate's width in the wall plane is exactly `plate_size`, whatever the style or ports.
    #[test]
    fn the_mesh_width_is_the_plate_size_width() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        for gangs in [1_u8, 2, 3] {
            let d = ElectricalDevice {
                id: ArchId(0),
                kind: ElectricalKind::Duplex,
                wall: w,
                side: WallSide::Left,
                offset: 1.5,
                height: 0.3,
                gangs,
                ports: vec![Port::Usb],
                ..Default::default()
            };
            let place = place_device(&model, &d).unwrap();
            let size = cadcraft_arch::electrical::plate_size(&d);
            let box_ = plate_box(&d, &place, 0.0);
            assert!((box_.half[0] * 2.0 - size[0]).abs() < 1e-12, "the box width is the plate width");

            let meshes = plate_meshes(&d, Some(&place));
            assert_eq!(meshes.len(), 1);
            let bounds = meshes[0].bounds();
            // A wall along +x, so the plate's width is measured in x and its depth in y.
            assert!(((bounds.max[0] - bounds.min[0]) - size[0]).abs() < 1e-6, "{gangs} gangs: the mesh spans the plate's width, not more");
            assert!((bounds.max[1] - bounds.min[1]) <= PLATE[1] + 0.012 + 1e-6, "{gangs} gangs: the mesh stays proud of the plate by at most 12 mm");
        }
    }

    /// More gangs than ports: the spare bays carry nothing and nothing leaves the plate.
    #[test]
    fn more_gangs_than_ports_stays_inside_the_plate() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Combo,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            gangs: 5,
            ports: vec![Port::Data],
            ..Default::default()
        };
        let place = place_device(&model, &d).unwrap();
        assert_inside_plate(&d, &place);
        assert!(place_device(&model, &d).is_ok());

        // One port on a single gang sits at the plate's centre height.
        let one = ElectricalDevice { gangs: 1, ports: vec![Port::Data], ..d.clone() };
        let p1 = place_device(&model, &one).unwrap();
        assert_inside_plate(&one, &p1);
    }

    /// Every port kind, alone and all together on one and on several gangs, stays in the plate.
    #[test]
    fn every_port_kind_stays_inside_the_plate() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let all = [Port::Data, Port::Phone, Port::Coax, Port::Hdmi, Port::Usb];

        for gangs in [1_u8, 2, 3] {
            for (i, port) in all.iter().enumerate() {
                let alone = ElectricalDevice {
                    id: ArchId(i as u32),
                    kind: ElectricalKind::Combo,
                    wall: w,
                    side: WallSide::Left,
                    offset: 1.5,
                    height: 0.3,
                    gangs,
                    ports: vec![*port],
                    ..Default::default()
                };
                let place = place_device(&model, &alone).unwrap();
                assert_inside_plate(&alone, &place);

                let stacked = ElectricalDevice { ports: all.to_vec(), ..alone.clone() };
                let place = place_device(&model, &stacked).unwrap();
                assert_inside_plate(&stacked, &place);
            }
        }
    }

    /// The material key names the kind, so a scene groups one material per device kind.
    #[test]
    fn the_material_key_names_the_device_kind() {
        assert_eq!(plate_material(ElectricalKind::Duplex), "electrical:duplex");
        assert_eq!(plate_material(ElectricalKind::Gfci), "electrical:gfci");
        assert_eq!(plate_material(ElectricalKind::Combo), "electrical:combo");
        for kind in [ElectricalKind::Duplex, ElectricalKind::Gfci, ElectricalKind::Combo] {
            assert!(plate_material(kind).starts_with("electrical:"), "the prefix carries the GLB node name");
        }
    }

    #[test]
    fn plate_meshes_are_deterministic() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Combo,
            wall: w,
            side: WallSide::Left,
            offset: 1.5,
            height: 0.3,
            gangs: 2,
            ports: vec![Port::Usb, Port::Hdmi],
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let first = plate_meshes(&d, Some(&place));
        let second = plate_meshes(&d, Some(&place));
        assert_eq!(first.len(), second.len());
        for (a, b) in first.iter().zip(second.iter()) {
            assert_eq!(a.material, b.material);
            assert_eq!(a.positions, b.positions, "the same device builds the same vertices");
            assert_eq!(a.indices, b.indices);
        }
    }

    #[test]
    fn a_combo_with_more_ports_builds_more_jacks() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        let one = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Combo,
            wall: w,
            side: WallSide::Left,
            offset: 1.0,
            height: 0.3,
            gangs: 1,
            ports: vec![Port::Data],
            ..Default::default()
        };
        let three = ElectricalDevice {
            id: ArchId(1),
            kind: ElectricalKind::Combo,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            gangs: 1,
            ports: vec![Port::Data, Port::Phone, Port::Coax],
            ..Default::default()
        };

        let p1 = place_device(&model, &one).unwrap();
        let p3 = place_device(&model, &three).unwrap();
        let m1 = plate_meshes(&one, Some(&p1));
        let m3 = plate_meshes(&three, Some(&p3));
        assert_eq!(m1.len(), 1);
        assert_eq!(m3.len(), 1);
        assert!(m3[0].positions.len() > m1[0].positions.len(), "more ports build more jack geometry");
        assert_inside_plate(&one, &p1);
        assert_inside_plate(&three, &p3);
    }

    #[test]
    fn zero_gangs_uses_the_one_gang_plate() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        // Both devices sit at the same offset, so their vertices are comparable: the test judges
        // the geometry of `gangs: 0` against `gangs: 1`, not a translation along the wall.
        let zero = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            gangs: 0,
            ..Default::default()
        };
        let one = ElectricalDevice {
            id: ArchId(1),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            gangs: 1,
            ..Default::default()
        };

        let p0 = place_device(&model, &zero).unwrap();
        let p1 = place_device(&model, &one).unwrap();
        let b0 = plate_box(&zero, &p0, 0.0);
        let b1 = plate_box(&one, &p1, 0.0);
        assert!((b0.half[0] - b1.half[0]).abs() < 1e-12, "zero gangs must not widen or narrow the plate");
        let m0 = plate_meshes(&zero, Some(&p0));
        let m1 = plate_meshes(&one, Some(&p1));
        assert_eq!(m0[0].positions, m1[0].positions, "zero gangs builds the same plate as one gang");
    }

    /// The plate box carries the level it was given and is centred on the device's height.
    #[test]
    fn plate_box_tracks_the_device_height_and_the_level() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 2.7, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.5,
            height: 1.2,
            gangs: 2,
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let box_ = plate_box(&d, &place, 2.7);
        assert!((box_.level - 2.7).abs() < 1e-12, "the level is the one the caller passed");
        assert!((box_.z[1] - box_.z[0] - PLATE[2]).abs() < 1e-12, "the box spans the plate height");
        let mid = (box_.z[0] + box_.z[1]) / 2.0;
        assert!((mid - place.z).abs() < 1e-9, "the box is centred on the placed height");
        assert!(box_.contains(Vec3::new(place.at.x, place.at.y + PLATE[1] / 2.0, place.z)));
        assert!(!box_.contains(Vec3::new(place.at.x, place.at.y + PLATE[1] + 1e-4, place.z)));
    }

    /// A decorator device of any gang count is one closed mesh, inside its plate.
    #[test]
    fn a_decorator_device_stays_inside_its_plate_for_every_gang_count() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        for gangs in 1..=4u8 {
            let d = ElectricalDevice {
                id: ArchId(0),
                kind: ElectricalKind::Gfci,
                wall: w,
                side: WallSide::Left,
                offset: 1.5,
                height: 0.3,
                gangs,
                style: cadcraft_doc::arch::PlateStyle::Decorator,
                ..Default::default()
            };
            let place = place_device(&model, &d).unwrap();
            let meshes = plate_meshes(&d, Some(&place));
            assert_eq!(meshes.len(), 1, "{gangs} gangs: one mesh");
            assert!(meshes[0].is_manifold(), "{gangs} gangs: the mesh is closed");
            assert_inside_plate(&d, &place);
        }
    }

    /// Every kind in both styles at every gang count is one closed mesh, inside its plate.
    #[test]
    fn every_kind_and_style_stays_inside_its_plate() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        for kind in ElectricalKind::ALL {
            for style in [PlateStyle::Toggle, PlateStyle::Decorator] {
                for gangs in 1..=4u8 {
                    let d = ElectricalDevice { wall: w, kind, style, gangs, side: WallSide::Left, offset: 1.5, height: 0.3, ..Default::default() };
                    let place = place_device(&model, &d).unwrap();
                    assert!(plate_meshes(&d, Some(&place))[0].is_manifold(), "{kind:?} {style:?} {gangs}: the mesh is closed");
                    assert_inside_plate(&d, &place);
                }
            }
        }
    }

    #[test]
    fn switch_decorator_and_toggle_meshes_differ() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        for kind in [ElectricalKind::SinglePole, ElectricalKind::ThreeWay, ElectricalKind::Dimmer] {
            let toggle = ElectricalDevice { wall: w, kind, side: WallSide::Left, offset: 1.5, height: 1.2, ..Default::default() };
            let decorator = ElectricalDevice { style: PlateStyle::Decorator, ..toggle.clone() };
            let place = place_device(&model, &toggle).unwrap();
            let mt = plate_meshes(&toggle, Some(&place));
            let md = plate_meshes(&decorator, Some(&place));
            assert_ne!(mt[0].positions, md[0].positions, "{kind:?}: the styles build different plates");

            // The wall runs along +x, so the normal coordinate is y; positions are f32.
            for (mesh, proud) in [(&mt[0], 0.016), (&md[0], 0.009)] {
                let expected = f64::from((place.at.y + proud) as f32);
                assert!((mesh.bounds().max[1] - expected).abs() < 1e-9, "{kind:?}: face stands {proud} proud of the wall");
            }
        }
    }

    #[test]
    fn outlet_240_and_single_jack_outlets_have_a_face() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let build = |kind| {
            let d = ElectricalDevice { wall: w, kind, side: WallSide::Left, offset: 1.5, height: 0.3, ..Default::default() };
            let place = place_device(&model, &d).unwrap();
            plate_meshes(&d, Some(&place)).remove(0)
        };

        // A combo with no ports is the bare plate prism.
        let bare = build(ElectricalKind::Combo).positions.len();
        let data = build(ElectricalKind::Data);
        let coax = build(ElectricalKind::Coax);
        for mesh in [&build(ElectricalKind::Outlet240), &data, &coax] {
            assert!(mesh.positions.len() > bare, "{}: the plate carries a face", mesh.material);
        }
        assert_ne!(data.positions, coax.positions, "each jack is its own kind");
    }

    /// Five ports spread over one to three gangs each stay inside the plate.
    #[test]
    fn five_ports_spread_over_the_gangs_stay_inside_the_plate() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let ports = || vec![Port::Data, Port::Phone, Port::Coax, Port::Hdmi, Port::Usb];

        for gangs in 1..=3u8 {
            let d = ElectricalDevice {
                id: ArchId(0),
                kind: ElectricalKind::Combo,
                wall: w,
                side: WallSide::Left,
                offset: 1.5,
                height: 0.3,
                gangs,
                ports: ports(),
                ..Default::default()
            };
            let place = place_device(&model, &d).unwrap();
            let meshes = plate_meshes(&d, Some(&place));
            assert_eq!(meshes.len(), 1, "{gangs} gangs: one mesh");
            assert!(meshes[0].is_manifold(), "{gangs} gangs: the mesh is closed");
            assert_inside_plate(&d, &place);
        }
    }

    #[test]
    fn decorator_and_toggle_meshes_are_deterministic() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        let toggle = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.0,
            height: 0.3,
            style: cadcraft_doc::arch::PlateStyle::Toggle,
            ..Default::default()
        };
        let decorator = ElectricalDevice {
            id: ArchId(1),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            style: cadcraft_doc::arch::PlateStyle::Decorator,
            ..Default::default()
        };

        let pt = place_device(&model, &toggle).unwrap();
        let pd = place_device(&model, &decorator).unwrap();
        let first_toggle = plate_meshes(&toggle, Some(&pt));
        let second_toggle = plate_meshes(&toggle, Some(&pt));
        let first_decorator = plate_meshes(&decorator, Some(&pd));
        let second_decorator = plate_meshes(&decorator, Some(&pd));

        assert_eq!(first_toggle[0].positions, second_toggle[0].positions);
        assert_eq!(first_toggle[0].indices, second_toggle[0].indices);
        assert_eq!(first_decorator[0].positions, second_decorator[0].positions);
        assert_eq!(first_decorator[0].indices, second_decorator[0].indices);
    }

    #[test]
    fn gfci_decorator_carries_more_parts_than_duplex_decorator() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        let duplex = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.0,
            height: 0.3,
            style: cadcraft_doc::arch::PlateStyle::Decorator,
            ..Default::default()
        };
        let gfci = ElectricalDevice {
            id: ArchId(1),
            kind: ElectricalKind::Gfci,
            wall: w,
            side: WallSide::Left,
            offset: 2.0,
            height: 0.3,
            style: cadcraft_doc::arch::PlateStyle::Decorator,
            ..Default::default()
        };

        let pd = place_device(&model, &duplex).unwrap();
        let pg = place_device(&model, &gfci).unwrap();
        assert_inside_plate(&duplex, &pd);
        assert_inside_plate(&gfci, &pg);

        let md = plate_meshes(&duplex, Some(&pd));
        let mg = plate_meshes(&gfci, Some(&pg));
        assert!(mg[0].indices.len() > md[0].indices.len(), "GFCI adds its two buttons to the decorator outlet");
    }

    /// A switch style is built on every gang: one face per gang, the plate centred on the device,
    /// and nothing leaves the plate.
    #[test]
    fn switch_faces_repeat_on_every_gang() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        for kind in [ElectricalKind::SinglePole, ElectricalKind::ThreeWay, ElectricalKind::Dimmer] {
            for style in [PlateStyle::Toggle, PlateStyle::Decorator] {
                let mut previous = 0;
                for gangs in 1..=3u8 {
                    let d = ElectricalDevice {
                        id: ArchId(0),
                        kind,
                        style,
                        wall: w,
                        side: WallSide::Left,
                        offset: 1.5,
                        height: 1.2,
                        gangs,
                        ..Default::default()
                    };
                    let place = place_device(&model, &d).unwrap();
                    let meshes = plate_meshes(&d, Some(&place));
                    assert_eq!(meshes.len(), 1, "{kind:?} {style:?} {gangs} gangs: one mesh");
                    assert!(meshes[0].is_manifold(), "{kind:?} {style:?} {gangs} gangs: the mesh is closed");
                    assert_inside_plate(&d, &place);

                    let count = meshes[0].positions.len();
                    assert!(count > previous, "{kind:?} {style:?}: {gangs} gangs build more than {} gangs", gangs - 1);
                    previous = count;

                    // The wall runs along +x, so the plate and its faces span it symmetrically.
                    let bounds = meshes[0].bounds();
                    let mid = (bounds.max[0] + bounds.min[0]) / 2.0;
                    assert!((mid - place.at.x).abs() < 1e-6, "{kind:?} {style:?} {gangs} gangs: the face is centred on the device");
                }
            }
        }
    }

    /// A single low-voltage outlet builds the jack of its own kind, which is the geometry the same
    /// port builds on a combo plate, and no other kind's jack.
    #[test]
    fn single_low_voltage_outlets_build_their_own_jack() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));

        let bare = {
            let d = ElectricalDevice {
                wall: w,
                kind: ElectricalKind::Combo,
                side: WallSide::Left,
                offset: 1.5,
                height: 0.3,
                gangs: 1,
                ..Default::default()
            };
            let place = place_device(&model, &d).unwrap();
            plate_meshes(&d, Some(&place)).remove(0).positions
        };
        let kinds = [
            (ElectricalKind::Data, Port::Data),
            (ElectricalKind::Phone, Port::Phone),
            (ElectricalKind::Coax, Port::Coax),
            (ElectricalKind::Hdmi, Port::Hdmi),
            (ElectricalKind::Usb, Port::Usb),
        ];
        let mut seen: Vec<_> = Vec::new();
        for (kind, port) in kinds {
            let d = ElectricalDevice { id: ArchId(0), kind, wall: w, side: WallSide::Left, offset: 1.5, height: 0.3, gangs: 1, ..Default::default() };
            assert!(d.ports.is_empty(), "{kind:?}: a single low-voltage outlet lists no ports");
            let place = place_device(&model, &d).unwrap();
            let meshes = plate_meshes(&d, Some(&place));
            assert_eq!(meshes.len(), 1);
            assert!(meshes[0].positions.len() > bare.len(), "{kind:?}: the plate carries one jack of its own kind");
            assert_inside_plate(&d, &place);
            for other in &seen {
                assert_ne!(meshes[0].positions, *other, "{kind:?}: every jack is its own kind");
            }
            seen.push(meshes[0].positions.clone());

            // The own-kind jack is the port jack: the same geometry a combo plate builds.
            let combo = ElectricalDevice { kind: ElectricalKind::Combo, ports: vec![port], ..d.clone() };
            let combo_place = place_device(&model, &combo).unwrap();
            assert_eq!(
                plate_meshes(&combo, Some(&combo_place))[0].positions,
                meshes[0].positions,
                "{kind:?}: the own-kind jack is the matching port's jack"
            );
        }
    }

    /// A 240v outlet's round face is built on every gang, centred on the device, and differs from
    /// every low-voltage jack.
    #[test]
    fn outlet_240_face_repeats_per_gang_and_differs_from_a_jack() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let build = |id, gangs| {
            let d = ElectricalDevice {
                id: ArchId(id),
                kind: ElectricalKind::Outlet240,
                wall: w,
                side: WallSide::Left,
                offset: 1.5,
                height: 0.3,
                gangs,
                ..Default::default()
            };
            let place = place_device(&model, &d).unwrap();
            let meshes = plate_meshes(&d, Some(&place));
            assert_eq!(meshes.len(), 1);
            assert!(meshes[0].is_manifold(), "{gangs} gangs: the mesh is closed");
            assert_inside_plate(&d, &place);
            let bounds = meshes[0].bounds();
            let mid = (bounds.max[0] + bounds.min[0]) / 2.0;
            assert!((mid - place.at.x).abs() < 1e-6, "{gangs} gangs: the face is centred on the device");
            meshes[0].positions.clone()
        };

        let one = build(0, 1);
        let two = build(1, 2);
        assert!(two.len() > one.len(), "a 2-gang 240v plate carries two round faces");

        let data = {
            let d = ElectricalDevice {
                id: ArchId(2),
                kind: ElectricalKind::Data,
                wall: w,
                side: WallSide::Left,
                offset: 1.5,
                height: 0.3,
                gangs: 1,
                ..Default::default()
            };
            let place = place_device(&model, &d).unwrap();
            plate_meshes(&d, Some(&place)).remove(0).positions
        };
        assert_ne!(one, data, "the 240v round face is not a low-voltage jack");
    }

    /// Garbage wall geometry is refused, or never reaches the mesh as a non-finite vertex.
    #[test]
    fn garbage_wall_geometry_never_reaches_the_mesh() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let cases = [
            (Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0)),
            (Vec2::new(f64::NAN, 0.0), Vec2::new(4.0, 0.0)),
            (Vec2::new(f64::INFINITY, 0.0), Vec2::new(4.0, 0.0)),
        ];
        for (n, (start, end)) in cases.iter().enumerate() {
            let w = wall(&mut model, n as u32, *start, *end);
            for kind in ElectricalKind::ALL {
                let d = ElectricalDevice { id: ArchId(0), kind, wall: w, side: WallSide::Left, offset: 1.5, height: 0.3, ..Default::default() };
                assert!(plate_meshes(&d, None).is_empty(), "{kind:?}: an unplaced device builds no mesh");
                match place_device(&model, &d) {
                    Err(_) => {}
                    Ok(place) => {
                        for mesh in plate_meshes(&d, Some(&place)) {
                            for v in &mesh.positions {
                                assert!(v.iter().all(|c| c.is_finite()), "{kind:?}: a non-finite vertex reached the mesh: {v:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// The widest plate the data model can ask for still builds one closed mesh inside its own box.
    #[test]
    fn the_widest_plate_stays_inside_its_own_box() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
        let d = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: w,
            side: WallSide::Left,
            offset: 1.5,
            height: 0.3,
            gangs: u8::MAX,
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let size = cadcraft_arch::electrical::plate_size(&d);
        let box_ = plate_box(&d, &place, 0.0);
        assert!((box_.half[0] * 2.0 - size[0]).abs() < 1e-12, "the box width is the plate width");
        let meshes = plate_meshes(&d, Some(&place));
        assert_eq!(meshes.len(), 1);
        assert!(meshes[0].is_manifold(), "the widest plate is still one closed mesh");
        assert_inside_plate(&d, &place);
        let bounds = meshes[0].bounds();
        assert!(((bounds.max[0] - bounds.min[0]) - size[0]).abs() < 1e-4, "the widest plate spans its own width, not more");
        assert!(box_.contains(Vec3::new(place.at.x, place.at.y, place.z)));
    }

    /// The gang capacity is read off the plate's own width: one bay each, never fewer than one.
    #[test]
    fn plate_gang_capacity_counts_the_bays_a_width_holds() {
        assert_eq!(plate_gang_capacity(PLATE[0]), 1, "one gang is the plate's own width");
        assert_eq!(plate_gang_capacity(PLATE[0] + 3.0 * GANG_WIDTH), 4);
        assert_eq!(plate_gang_capacity(PLATE[0] + 0.4 * GANG_WIDTH), 1, "less than half a bay holds no extra gang");
        assert_eq!(plate_gang_capacity(0.0), 1, "a plate narrower than one bay holds one gang");
        assert_eq!(plate_gang_capacity(-1.0), 1, "a negative width holds one gang");
        assert_eq!(plate_gang_capacity(f64::NAN), 1, "a non-finite width holds one gang");
        assert_eq!(plate_gang_capacity(f64::INFINITY), 1, "an infinite width holds one gang");
    }

    /// Every gang count the data model can store, including the widest, builds on its own plate.
    #[test]
    fn every_gang_count_builds_inside_its_own_plate() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(20.0, 0.0));

        for gangs in 0..=u8::MAX {
            let d = ElectricalDevice {
                id: ArchId(0),
                kind: ElectricalKind::Combo,
                wall: w,
                side: WallSide::Left,
                offset: 10.0,
                height: 1.2,
                gangs,
                ports: vec![Port::Data, Port::Coax],
                ..Default::default()
            };
            let place = place_device(&model, &d).unwrap();
            assert_inside_plate(&d, &place);
        }
    }

    /// A request wider than the plate builds the plate the width carries, and nothing more.
    #[test]
    fn a_gang_count_past_the_plate_width_builds_nothing_more() {
        let mut model = ArchModel::default();
        model.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ..Default::default() });
        let w = wall(&mut model, 0, Vec2::new(0.0, 0.0), Vec2::new(20.0, 0.0));

        let widest = ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Gfci,
            wall: w,
            side: WallSide::Left,
            offset: 10.0,
            height: 1.2,
            gangs: u8::MAX,
            style: PlateStyle::Decorator,
            ..Default::default()
        };
        let held = plate_gang_capacity(cadcraft_arch::electrical::plate_size(&widest)[0]);
        assert!(held < u8::MAX, "the widest request is past what the plate carries");
        let at_capacity = ElectricalDevice { gangs: held, ..widest.clone() };

        let p_wide = place_device(&model, &widest).unwrap();
        let p_cap = place_device(&model, &at_capacity).unwrap();
        let m_wide = plate_meshes(&widest, Some(&p_wide));
        let m_cap = plate_meshes(&at_capacity, Some(&p_cap));
        assert_eq!(m_wide.len(), 1);
        assert_eq!(m_wide[0].positions, m_cap[0].positions, "a request past the plate width adds no geometry");
        assert_eq!(m_wide[0].indices, m_cap[0].indices);
    }
}
