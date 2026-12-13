//! Phase-15 cover plates for outlets and switches.

use std::collections::BTreeSet;

use cadcraft_doc::arch::{ElectricalDevice, ElectricalKind};
use cadcraft_doc::{ArchId, ArchModel};
use cadcraft_geom::{Vec2, Vec3};

use crate::{MaterialDef, Mesh, Scene3d};

/// The plate's standard size: width along the wall, depth proud of the face, height.
pub const PLATE: [f64; 3] = [0.07, 0.006, 0.115];

/// Width of one gang bay.
const GANG_WIDTH: f64 = 0.046;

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
    let half_width = cadcraft_arch::electrical::plate_size(d) / 2.0;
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
    let half_width = cadcraft_arch::electrical::plate_size(d) / 2.0;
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

    // Build per-gang features
    let gangs = d.gangs.max(1);
    for i in 0..gangs {
        let center_u = (i as f64 - (gangs as f64 - 1.0) / 2.0) * GANG_WIDTH;
        let center = base + place.along * center_u + place.normal * depth;
        build_gang_feature(&mut mesh, d, center, place, z0, z1, half_height);
    }

    if mesh.indices.is_empty() { Vec::new() } else { vec![mesh] }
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
        ElectricalKind::Toggle | ElectricalKind::Switch => {
            // Toggle switch: small lever box 10 x 24 mm standing 10 mm proud
            let w = 0.010;
            let h = 0.024;
            let proud = 0.010;
            let ring = [
                center + place.along * -w / 2.0 + place.normal * depth,
                center + place.along * w / 2.0 + place.normal * depth,
                center + place.along * w / 2.0 + place.normal * (depth + proud),
                center + place.along * -w / 2.0 + place.normal * (depth + proud),
            ];
            mesh.push_prism(&ring, center_z - h / 2.0, center_z + h / 2.0);
        }
        ElectricalKind::Decorator => {
            // Decorator switch: rocker 33 x 67 mm standing 3 mm proud
            let w = 0.033;
            let h = 0.067;
            let proud = 0.003;
            let ring = [
                center + place.along * -w / 2.0 + place.normal * depth,
                center + place.along * w / 2.0 + place.normal * depth,
                center + place.along * w / 2.0 + place.normal * (depth + proud),
                center + place.along * -w / 2.0 + place.normal * (depth + proud),
            ];
            mesh.push_prism(&ring, center_z - h / 2.0, center_z + h / 2.0);
        }
        ElectricalKind::Duplex | ElectricalKind::Outlet => {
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
        ElectricalKind::TwentyFourty => {
            // 240V: one large round face
            let r = 0.020;
            let proud = 0.002;
            let ring = [
                center + place.along * -r + place.normal * depth,
                center + place.along * r + place.normal * depth,
                center + place.along * r + place.normal * (depth + proud),
                center + place.along * -r + place.normal * (depth + proud),
            ];
            mesh.push_prism(&ring, center_z - r, center_z + r);
        }
        _ => {
            // Low-voltage ports: one jack face per port
            build_port_features(mesh, d, center, place, depth, z0, z1, half_height);
        }
    }
}

/// Build jack faces for low-voltage ports.
fn build_port_features(
    mesh: &mut Mesh,
    d: &ElectricalDevice,
    center: Vec2,
    place: &cadcraft_arch::electrical::DevicePlace,
    depth: f64,
    z0: f64,
    z1: f64,
    half_height: f64,
) {
    let center_z = (z0 + z1) / 2.0;
    let ports = &d.ports;
    if ports.is_empty() {
        return;
    }

    // Spread ports across gangs in rows
    let gangs = d.gangs.max(1);
    let ports_per_row = ports.len();
    let row_height = 0.025;

    for (i, port) in ports.iter().enumerate() {
        let gang_idx = i / ports_per_row;
        if gang_idx >= gangs {
            break;
        }
        let port_idx = i % ports_per_row;
        let center_u = (gang_idx as f64 - (gangs as f64 - 1.0) / 2.0) * GANG_WIDTH;
        let pc = center + place.along * center_u;
        let pz = center_z + (port_idx as f64 - (ports_per_row as f64 - 1.0) / 2.0) * row_height;

        match port {
            cadcraft_doc::arch::PortKind::Data => {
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
            cadcraft_doc::arch::PortKind::Phone => {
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
            cadcraft_doc::arch::PortKind::Coax => {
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
            cadcraft_doc::arch::PortKind::Hdmi => {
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
            cadcraft_doc::arch::PortKind::Usb => {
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
    use cadcraft_doc::arch::{ElectricalDevice, ElectricalKind, WallSide};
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
        assert!((bounds.max[0] - bounds.min[0] - 0.07).abs() < 1e-6);
        assert!((bounds.max[1] - bounds.min[1] - 0.006).abs() < 1e-6);
        assert!((bounds.max[2] - bounds.min[2] - 0.115).abs() < 1e-6);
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
        assert!((bounds.max[0] - bounds.min[0] - 0.006).abs() < 1e-6, "depth should be along x for y-oriented wall");
        assert!((bounds.max[1] - bounds.min[1] - 0.07).abs() < 1e-6, "width should be along y for y-oriented wall");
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
        assert!((bounds.max[1] - bounds.min[1] - 0.006).abs() < 1e-6);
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
        assert!((bounds.max[1] - bounds.min[1] - 0.006).abs() < 1e-6);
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
        assert_ne!(toggle_mesh.vertices.len(), decorator_mesh.vertices.len(), "toggle and decorator should have different geometry");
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
            ports: vec![cadcraft_doc::arch::PortKind::Data, cadcraft_doc::arch::PortKind::Phone, cadcraft_doc::arch::PortKind::Coax],
            ..Default::default()
        };

        let place = place_device(&model, &d).unwrap();
        let meshes = plate_meshes(&d, Some(&place));
        assert_eq!(meshes.len(), 1);
        let mesh = &meshes[0];
        assert!(mesh.is_manifold());

        // Plate body (12 faces) + 3 port jacks (each 6 faces) = 30 faces total
        // Each prism adds 2 caps + 4 sides = 6 faces
        let face_count = mesh.indices.len() / 3 / 2;
        assert!(face_count >= 12 + 3 * 6, "should have plate + 3 jacks");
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

        for v in &mesh.vertices {
            let u = (v.x - place.at.x) * place.along.x + (v.y - place.at.y) * place.along.y;
            let n = (v.x - place.at.x) * place.normal.x + (v.y - place.at.y) * place.normal.y;
            assert!(u.abs() <= half_width + 1e-6, "vertex outside plate width: u={}", u);
            assert!(n >= -1e-6 && n <= depth + 0.012 + 1e-6, "vertex outside plate depth: n={}", n);
            assert!(v.z >= z0 - 1e-6 && v.z <= z1 + 1e-6, "vertex outside plate height: z={}", v.z);
        }
    }
}
