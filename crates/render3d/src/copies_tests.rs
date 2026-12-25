//! A scene whose copies share one geometry looks as it does with every copy drawn from its own.

use crate::camera::{Camera, FullCamera};
use crate::light::Light;
use crate::lit_frame::Lighting;
use crate::offscreen::{Offscreen, RenderOptions, Style};
use crate::types::{ArchId, Scene3d};
use cadcraft_arch3d::copies::Copies;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Furnishing, ImageRgba, MaterialRef, Paint, SymbolMesh, SymbolPart};
use cadcraft_geom::Vec3;

/// A bush: a stem and `leaves` slanting leaves around it, whose picture has a hole in each corner.
fn bush(leaves: u32) -> SymbolMesh {
    let mut crown = SymbolPart { texture: Some(0), name: "leaves".into(), roughness: 0.8, base_color: [1.0; 4], ..Default::default() };
    for k in 0..leaves {
        let (turn, up) = (k as f32 * 2.4, 0.3 + 1.2 * k as f32 / leaves as f32);
        let r = 0.15 + 0.45 * (1.6 - up);
        let at = |along: f32, side: f32, z: f32| {
            let (s, c) = turn.sin_cos();
            [c * along - s * side, s * along + c * side, z]
        };
        let base = crown.positions.len() as u32;
        crown.positions.extend([at(0.05, -0.08, up), at(r, -0.08, up + 0.1), at(r, 0.08, up + 0.13), at(0.05, 0.08, up + 0.02)]);
        crown.normals.extend([[0.0, 0.0, 1.0]; 4]);
        crown.uvs.extend([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        crown.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
    }
    let mut stem = SymbolPart { name: "stem".into(), roughness: 0.9, base_color: [0.4, 0.2, 0.1, 1.0], ..Default::default() };
    for k in 0..8u32 {
        let (s, c) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        stem.positions.extend([[0.06 * c, 0.06 * s, 0.0], [0.03 * c, 0.03 * s, 1.4]]);
        stem.normals.extend([[c, s, 0.0]; 2]);
        let (a, b) = (2 * k, 2 * ((k + 1) % 8));
        stem.indices.extend([a, b, b + 1, a, b + 1, a + 1]);
    }
    let texels = (0..64u32).flat_map(|i| if (i % 8 < 2) && i / 8 < 2 { [0, 0, 0, 0] } else { [60 + (i % 8) as u8 * 20, 160, 50, 255] });
    let picture = ImageRgba { width: 8, height: 8, rgba: texels.collect(), ..Default::default() };
    SymbolMesh { key: "bush".into(), parts: vec![stem, crown], textures: vec![picture], ..Default::default() }
}

/// Ten bushes of three sizes, turned and mirrored, one of them painted.
pub(crate) fn garden(leaves: u32) -> Scene3d {
    let mut m = ArchModel::default();
    let bush = bush(leaves);
    let e = bush.extents();
    m.symbols.insert("bush".into(), bush);
    for k in 0..10u32 {
        let size = [[1.0, 1.0, 1.0], [1.3, 0.9, 1.1], [0.8, 0.8, 1.5]][k as usize % 3];
        m.furnishings.push(Furnishing {
            id: ArchId(k),
            symbol: "bush".into(),
            name: "Bush".into(),
            at: [f64::from(k % 5) * 1.1 - 2.2, f64::from(k / 5) * 1.6],
            rotation: f64::from(k) * 37.0,
            size: [0, 1, 2].map(|i| e[i] * size[i]),
            mirrored: k % 4 == 1,
            ..Default::default()
        });
    }
    m.paints.insert("furnishing/f3/0".into(), Paint { material: Some(MaterialRef::Colour([200, 40, 40])), ..Default::default() });
    Scene3d::build(&m)
}

pub(crate) fn garden_camera() -> Camera {
    Camera::Full(FullCamera::new(Vec3::new(1.5, -5.0, 2.2), Vec3::new(0.0, 0.6, 0.6), 50.0))
}

/// The share of pixels whose largest channel difference is above `more`, and the largest of all.
pub(crate) fn differing(a: &[u8], b: &[u8], more: u8) -> (f64, u8) {
    assert_eq!(a.len(), b.len());
    let most = |(p, q): (&[u8], &[u8])| p.iter().zip(q).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
    let all: Vec<u8> = a.chunks_exact(4).zip(b.chunks_exact(4)).map(most).collect();
    (all.iter().filter(|d| **d > more).count() as f64 / all.len() as f64, all.iter().copied().max().unwrap_or(0))
}

/// The view of `scene` with a geometry shared when that saves `worth` triangles, and the vertices held.
fn view(scene: &Scene3d, worth: usize, style: Style, sun: bool) -> Option<(Vec<u8>, u32)> {
    let (device, queue) = crate::gputest::shared_device()?;
    let mut off = Offscreen::with_device(device, queue, (320, 240));
    off.worth_sharing = worth;
    let camera = garden_camera();
    let light = Light { dir: [0.4, -0.5, 0.77], ..Light::DEFAULT };
    let lighting = Lighting { sun: Some(light), sun_shadow: sun, ..Default::default() };
    let frame = if sun { off.lit_frame(scene, 1, [1.5, -5.0, 2.2], &lighting, true) } else { None };
    off.render_with(scene, 1, &camera, &light, &RenderOptions { lit: frame.as_ref(), style, ground: true, ..Default::default() });
    let vertices = off.meshes.as_ref().map(|(_, m)| m.vertex_count)?;
    Some((off.read_rgba().unwrap(), vertices))
}

#[test]
fn shared_copies_look_like_their_own_in_every_style() {
    let scene = garden(60);
    assert_eq!(Copies::of(&scene, 1).copies.len(), 10);
    for (style, sun) in [
        (Style::Shaded, true),
        (Style::Shaded, false),
        (Style::ShadedEdges, true),
        (Style::HiddenLine, false),
        (Style::GlassHouse, false),
        (Style::Clay, true),
        (Style::Technical, false),
    ] {
        let Some((own, all)) = view(&scene, usize::MAX, style, sun) else { return };
        let Some((shared, once)) = view(&scene, 1, style, sun) else { return };
        assert_eq!(all - 4, 10 * (once - 4), "the ground's four corners and one bush instead of ten");
        assert!(!crate::offscreen::pixels_are_uniform(&own));
        let (share, most) = differing(&own, &shared, 2);
        eprintln!("{style:?} sun {sun}: {share:.5} of the pixels differ, by {most} at most");
        assert!(share < 0.002, "{style:?}: {share} of the pixels differ, by {most} at most");
    }
}

#[test]
fn shared_copies_look_like_their_own_in_a_final_still() {
    let mut scene = garden(60);
    scene.lights = Vec::new();
    let Some((device, queue)) = crate::gputest::shared_device() else { return };
    let mut still = |worth: usize| {
        let mut off = Offscreen::with_device(device.clone(), queue.clone(), (16, 16));
        off.worth_sharing = worth;
        let light = Light { dir: [0.4, -0.5, 0.77], ..Light::DEFAULT };
        let lighting = Lighting { sun: Some(light), sun_shadow: true, ..Default::default() };
        let png = crate::final_render::render_final(&mut off, &scene, 1, &garden_camera(), &lighting, true, (160, 120)).unwrap();
        crate::offscreen::png_rgba(&png).unwrap()
    };
    let (share, most) = differing(&still(usize::MAX), &still(1), 2);
    assert!(share < 0.002, "{share} of the pixels differ, by {most} at most");
}
