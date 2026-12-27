//! A house with a dormer of every kind and a trimmed roof in every export.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch3d::Scene3d;
use cadcraft_doc::arch::{Dormer, DormerKind, GableTrim, Level, Roof, RoofShape, RoofStyle, RoofTrim, Wall};
use cadcraft_doc::{ArchId, Drawing};
use cadcraft_geom::Vec2;
use cadcraft_io::ifc::IfcOptions;

/// A 34 x 12 m house under a 12/12 gable roof, its six dormers in a row on the south slope.
fn house() -> Drawing {
    let mut d = Drawing::new_metric();
    d.arch.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    let c = [(0.0, 0.0), (34.0, 0.0), (34.0, 12.0), (0.0, 12.0)].map(|(x, y)| Vec2::new(x, y));
    for i in 0..4 {
        d.arch.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
    }
    let trim = RoofTrim { tails: 0.6, returns: 0.4, gable: GableTrim::Truss, gutters: true, ..Default::default() };
    let shape = RoofShape { style: RoofStyle::Gable, ..Default::default() };
    let seed = Roof { pitch_rise: 12.0, overhang: 0.4, thickness: 0.2, shape, trim, ..Roof::default() };
    let roof = cadcraft_arch::roof::build_roof(&d.arch, 0, &seed).unwrap();
    d.arch.push_roof(roof);
    for (i, kind) in DormerKind::ALL.into_iter().enumerate() {
        let usual = Dormer { at: Vec2::new(3.0 + 5.5 * i as f64, 1.0), ..Dormer::of(kind) };
        let walled = !matches!(kind, DormerKind::Skylight | DormerKind::Eyebrow);
        d.arch.push_dormer(if walled { Dormer { pitch: 5.0, wall_height: 0.9, window_height: 0.6, ..usual } } else { usual });
    }
    assert_eq!(
        cadcraft_arch::dormer::standing_in(&d.arch).len(),
        6,
        "{:?}",
        cadcraft_arch::dormer::resolve(&d.arch).iter().map(|(_, b)| b.as_ref().err()).collect::<Vec<_>>()
    );
    d
}

#[test]
fn every_export_has_every_dormer_and_all_of_the_roof() {
    let d = house();
    let scene = Scene3d::build(&d.arch);
    let ifc = cadcraft_io::ifc::write_drawing(&d, &IfcOptions::default());
    let glb = String::from_utf8_lossy(&cadcraft_io::glb::write_drawing(&d)).into_owned();
    for k in 0..6 {
        let name = if k == 5 { format!("'skylight-dm{k}'") } else { format!("'dormer-dm{k}'") };
        assert!(ifc.contains(&name), "IFC: {name}");
        let name = if k == 5 { format!("dormer-dm{k}-glass") } else { format!("\"dormer-dm{k}\"") };
        assert!(glb.contains(&name), "GLB: {name}");
    }
    for name in ["roof-r0-tails", "roof-r0-returns", "roof-r0-timber", "roof-r0-gutter"] {
        assert!(ifc.contains(name) && glb.contains(name), "{name}");
    }
    assert!(ifc.contains("'roof-r0-rake'") && ifc.contains("'dormer-dm0-trim'"));
    assert!(glb.contains("\"dormer-dm0-rake\""));
    // Every reference in the IFC names a line there is.
    let lines: std::collections::HashSet<&str> = ifc.lines().filter_map(|l| l.split_once('=')).map(|(id, _)| id).collect();
    for line in ifc.lines().filter(|l| l.starts_with('#')) {
        let text: String = line.split('\'').step_by(2).collect();
        for r in text.split(|c: char| !(c == '#' || c.is_ascii_digit())).filter(|r| r.starts_with('#') && r.len() > 1) {
            assert!(lines.contains(r), "{r} in {line}");
        }
    }
    let obj = cadcraft_io::obj::write_obj(&scene, "house.mtl");
    let faces = obj.lines().filter(|l| l.starts_with("f ")).count();
    assert!(faces >= scene.meshes.iter().map(|m| m.triangle_count()).sum::<usize>() && !obj.contains("NaN"), "{faces}");
}

/// Paint changes what the parts of a roof look like in an export, not what they are.
#[test]
fn a_painted_roof_keeps_its_parts() {
    use cadcraft_doc::arch::{MaterialRef, Paint};
    let mut d = house();
    // Returns are part of the fascia once it is painted.
    d.arch.roofs[0].trim.returns = 0.0;
    let count = |d: &Drawing, what: &str| cadcraft_io::ifc::write_drawing(d, &IfcOptions::default()).matches(what).count();
    let names = ["IFCSLAB", "IFCCOVERING", "IFCMEMBER", "IFCBUILDINGELEMENTPROXY", "'roof-r0-rake'", "'roof-r0-gutter'"];
    let plain = names.map(|n| count(&d, n));
    for key in ["roof/r0", "roof/r0/fascia", "roof/r0/rake", "roof/r0/soffit", "roof/r0/gutter", "roof/r0/timber"] {
        d.arch.paints.insert(key.into(), Paint { material: Some(MaterialRef::Colour([250, 250, 250])), ..Default::default() });
    }
    assert_eq!(names.map(|n| count(&d, n)), plain);
}

#[test]
fn a_dormered_house_comes_back_from_dxf_as_the_same_building() {
    let d = house();
    let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(&d).as_bytes()).unwrap();
    assert_eq!((&back.arch.roofs, &back.arch.dormers), (&d.arch.roofs, &d.arch.dormers));
    assert_eq!(Scene3d::build(&back.arch).digest(), Scene3d::build(&d.arch).digest());
    assert_eq!(back.arch.roofs[0].id, ArchId(0));
}
