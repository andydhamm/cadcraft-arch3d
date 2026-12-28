//! The list of catalog packages in a drawing survives DXF and DWG, and a package that is left out leaves the file.

use std::collections::BTreeMap;

use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{Furnishing, PackItem, PlanPack, SymbolMesh, SymbolPart};

/// 3000 chairs from one package.
fn furnished(leave_out: bool) -> Drawing {
    let part = SymbolPart {
        positions: (0..3000).map(|i| [(i % 7) as f32 / 7.0, (i % 5) as f32 / 5.0, i as f32 / 3000.0]).collect(),
        normals: vec![[0.0, 0.0, 1.0]; 3000],
        indices: (0..3000).collect(),
        base_color: [1.0; 4],
        ..Default::default()
    };
    let mut d = Drawing::new_metric();
    d.arch.symbols.insert("k".into(), SymbolMesh { key: "k".into(), parts: vec![part], ..Default::default() });
    for i in 0..3000 {
        d.arch.push_furnishing(Furnishing {
            item: "x:chair".into(),
            symbol: "k".into(),
            name: "Chair".into(),
            at: [f64::from(i % 60), f64::from(i / 60)],
            size: [0.5, 0.55, 0.9],
            ..Default::default()
        });
    }
    let item = PackItem { kind: "symbol".into(), size: Some([0.5, 0.55, 0.9]), ..Default::default() };
    d.arch.packs.push(PlanPack {
        name: "garden-set".into(),
        version: "1.2.0".into(),
        address: "https://packs.example.com/garden-set.zip".into(),
        bytes: 1234,
        sha256: "ab".repeat(32),
        license: "CC0-1.0".into(),
        leave_out,
        items: BTreeMap::from([("x:chair".to_string(), item)]),
    });
    d
}

fn through(d: &Drawing, name: &str) -> (usize, Drawing) {
    cadcraft_io::dwg_worker::allow_in_process();
    let bytes = cadcraft_io::write(d, name).unwrap();
    (bytes.len(), cadcraft_io::read(&bytes, name).unwrap())
}

#[test]
fn the_list_survives_dxf_and_dwg() {
    let d = furnished(false);
    let names: &[&str] =
        if cfg!(any(target_arch = "wasm32", all(target_os = "freebsd", target_arch = "aarch64"))) { &["x.dxf"] } else { &["x.dxf", "x.dwg"] };
    for name in names {
        let (_, back) = through(&d, name);
        assert_eq!(back.arch.packs, d.arch.packs, "{name}");
        assert_eq!(back.arch.symbols, d.arch.symbols, "{name}");
        assert!(back.arch.stand_ins().is_empty(), "{name}");
    }
}

#[test]
fn a_package_left_out_leaves_stand_ins_of_the_right_size_and_a_smaller_file() {
    let (whole, light) = (furnished(false), furnished(true));
    let (large, _) = through(&whole, "x.dxf");
    let (small, back) = through(&light, "x.dxf");
    assert!(small < large, "{small} {large}");
    assert!(!light.arch.symbols.is_empty(), "the open drawing keeps its models");
    assert!(back.arch.symbols.is_empty());
    assert_eq!(back.arch.furnishings, light.arch.furnishings, "every place and size is there");
    assert_eq!(back.arch.stand_ins().into_iter().collect::<Vec<_>>(), ["x:chair"]);
}
