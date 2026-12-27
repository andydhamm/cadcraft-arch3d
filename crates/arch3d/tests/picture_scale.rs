//! A picture is as large as its material says on every part that can show one: a repeat of 2 m by 0.5 m measures
//! that, whoever divides by it. It is not mirrored, and on anything upright its top is up.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch3d::{Mesh, Scene3d, SceneCache};
use cadcraft_doc::arch::{
    ArchModel, Beam, BeamArch, Brace, CastFace, CeilingBeams, Dormer, DormerKind, FrameSettings, ImageRgba, Level, MaterialRef, MaterialSpec,
    Opening, OpeningKind, OpeningTrim, Paint, Parapet, Pier, Post, Roof, RoofDirective, RoofShape, RoofStyle, Room, Wainscot, Wall, WallBase,
    WallTrim,
};
use cadcraft_geom::Vec2;

const REPEAT: [f64; 2] = [2.0, 0.5];

fn key() -> Option<String> {
    Some("item:m".into())
}

/// A house whose every part shows material `m`; `flat` puts a flat roof with a parapet on it.
fn model(class: &str, grain_up: bool, flat: bool) -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.7, ..Default::default() });
    m.images.insert("m".into(), ImageRgba::new(2, 2, [[255u8, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 0, 255]].concat()));
    let mut spec = MaterialSpec { class: class.into(), texture: Some("m".into()), size: REPEAT, ..Default::default() };
    spec.maps.grain_up = grain_up;
    m.materials.insert("m".into(), spec);
    let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)].map(|(x, y)| Vec2::new(x, y));
    let paint = || Paint { material: Some(MaterialRef::Item("m".into())), ..Default::default() };
    for i in 0..4 {
        let roof_directive = if i % 2 == 1 { RoofDirective::Gable } else { RoofDirective::Auto };
        let mut w = Wall { height: 2.7, exterior: true, roof_directive, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) };
        if i % 2 == 1 {
            w.cast = Some(CastFace { material: key(), ..Default::default() });
        } else {
            let base = Some(WallBase { height: 0.6, cap: 0.05, material: key(), cap_material: key(), ..Default::default() });
            w.trim = Some(WallTrim { corner: 0.1, frieze: 0.2, belt: 0.1, belt_at: 1.5, material: key(), base, ..Default::default() });
        }
        let id = m.push_wall(w);
        // One cast wall keeps its own material, one is painted.
        for side in ["left", "right"].into_iter().filter(|_| i != 1) {
            m.paints.insert(format!("wall/w{}/{side}", id.0), paint());
        }
    }
    let polygon = [(0.1, 0.1), (9.9, 0.1), (9.9, 7.9), (0.1, 7.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
    let wainscot = Some(Wainscot { material: key(), ..Default::default() });
    let ceiling_beams = Some(CeilingBeams { material: key(), ..Default::default() });
    m.push_room(Room { polygon, flat_ceiling: true, wainscot, ceiling_beams, ..Default::default() });
    let trim = Some(OpeningTrim { material: key(), ..Default::default() });
    m.push_opening(Opening { trim, frame_material: key(), ..Opening::new(m.walls[0].id, 3.0, 1.2, 1.2, OpeningKind::Window) });
    let mut post = Post { at: Vec2::new(2.0, -3.0), size: 0.3, height: 2.5, material: key(), ..Default::default() };
    post.parts.pier = Some(Pier { material: key(), cap_material: key(), ..Default::default() });
    post.parts.trim_material = key();
    m.push_post(post);
    let beam = |y: f64| Beam { start: Vec2::new(0.0, y), end: Vec2::new(4.0, y), bottom: Some(2.5), material: key(), ..Default::default() };
    let mut arched = beam(-3.0);
    arched.parts.arch = Some(BeamArch { rise: 0.4, keystone: 0.15, material: key(), keystone_material: key(), ..Default::default() });
    m.push_beam(arched);
    let mut braced = beam(-5.0);
    braced.parts.brace = Some(Brace { material: key(), ..Default::default() });
    m.push_beam(braced);
    let shape = if flat {
        RoofShape { style: RoofStyle::Flat, parapet: Some(Parapet { height: 0.5, cap: 0.05 }), ..Default::default() }
    } else {
        RoofShape::default()
    };
    let seed = Roof { pitch_rise: 8.0, overhang: if flat { 0.0 } else { 0.4 }, thickness: 0.2, shape, ..Default::default() };
    let roof = cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap();
    let id = m.push_roof(roof);
    m.paints.insert(format!("roof/r{}", id.0), paint());
    if !flat {
        m.push_dormer(Dormer {
            at: Vec2::new(5.0, 1.0),
            width: 2.0,
            wall_height: 0.8,
            pitch: 6.0,
            window_height: 0.5,
            ..Dormer::of(DormerKind::Gable)
        });
    }
    m
}

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The gradients of u and v (per metre) over every triangle of `m`, with its normal.
fn gradients(m: &Mesh) -> Vec<(V3, V3, V3)> {
    let mut out = Vec::new();
    for t in m.indices.chunks_exact(3) {
        let p = |k: usize| m.positions[t[k] as usize].map(f64::from);
        let uv = |k: usize| m.uvs[t[k] as usize].map(f64::from);
        let (e1, e2) = (sub(p(1), p(0)), sub(p(2), p(0)));
        let n = cross(e1, e2);
        let nn = dot(n, n);
        // Slivers have no direction worth the name in single precision.
        if nn.sqrt() < 2e-4 * dot(e1, e1).max(dot(e2, e2)).sqrt() || nn.sqrt() < 1e-5 {
            continue;
        }
        let (a, b) = (cross(e2, n), cross(n, e1));
        let grad = |c: usize| [0, 1, 2].map(|k| (a[k] * (uv(1)[c] - uv(0)[c]) + b[k] * (uv(2)[c] - uv(0)[c])) / nn);
        out.push((grad(0), grad(1), n.map(|v| v / nn.sqrt())));
    }
    out
}

/// Every part that shows the material, checked.
fn check(scene: &Scene3d, class: &str, bent: &[&str]) -> Vec<String> {
    let mut seen = Vec::new();
    for m in scene.meshes.iter().filter(|m| m.material.contains(":item:m") || m.material.starts_with("paint:")) {
        let name = &m.material;
        let def = scene.materials.get(name).unwrap_or_else(|| panic!("{class}: {name} has no definition"));
        assert_eq!(def.texture.as_deref(), Some("item:m"), "{class}: {name}");
        assert!(scene.textures.contains_key("item:m"), "{class}: {name}");
        // Round a bend the picture stretches a little on the outside.
        let give = if bent.iter().any(|b| name.starts_with(b)) { 0.35 } else { 2e-2 };
        for (u, v, n) in gradients(m) {
            for (g, k) in [(u, 0), (v, 1)] {
                let repeat = f64::from(def.tile[k]) / dot(g, g).sqrt();
                assert!((repeat / REPEAT[k] - 1.0).abs() < give, "{class}: {name}: a repeat of {} m measures {repeat:.3} m on {n:?}", REPEAT[k]);
            }
            // From the front u runs right and v down.
            assert!(dot(cross(u, v), n) < 0.0, "{class}: {name} is mirrored on {n:?}");
            if class == "other" && n[2].abs() < 0.7 {
                assert!(v[2] < 1e-3 && v[2] < -0.5 * dot(v, v).sqrt(), "{class}: {name} does not stand upright on {n:?}: {v:?}");
            }
        }
        seen.push(name.strip_suffix(":item:m").unwrap_or(name).to_string());
    }
    seen
}

#[test]
fn a_repeat_measures_what_its_material_says_on_every_part() {
    for (class, grain_up) in [("other", false), ("wood", false), ("wood", true)] {
        let bent = ["girder-arch"];
        let pitched = model(class, grain_up, false);
        let mut seen = check(&Scene3d::build(&pitched), class, &bent);
        let mut framed = model(class, grain_up, false);
        framed.frame = Some(FrameSettings { enabled: true, whole: true, material: key(), ..Default::default() });
        seen.extend(check(&Scene3d::build(&framed), class, &bent));
        seen.extend(check(&Scene3d::build(&model(class, grain_up, true)), class, &bent));
        for part in [
            "wall-trim-corner",
            "wall-trim-frieze",
            "wall-trim-belt",
            "wall-trim-base",
            "wall-trim-cap",
            "column",
            "column-pier",
            "column-cap",
            "girder",
            "girder-arch",
            "girder-key",
            "girder-brace",
            "wainscot-panel",
            "ceiling-beam",
            "wall-cast",
            "window-trim-right",
            "window-frame",
            "wall-roof",
            "wall-dormer",
            "roof-dormer",
            "frame-stud",
            "frame-joist",
            "frame-rafter",
            "paint:wall/w0/right",
            "paint:roof/r0",
        ] {
            assert!(seen.iter().any(|s| s == part), "{class}: {part} is not there: {seen:?}");
        }
    }
}

#[test]
fn a_cached_scene_lays_a_new_material_as_a_full_build_does() {
    let mut m = model("other", false, false);
    let mut cache = SceneCache::new(&m).0;
    for (class, grain_up) in [("wood", false), ("wood", true), ("other", false)] {
        if let Some(spec) = m.materials.get_mut("m") {
            spec.class = class.into();
            spec.maps.grain_up = grain_up;
        }
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest(), "{class}");
    }
}
