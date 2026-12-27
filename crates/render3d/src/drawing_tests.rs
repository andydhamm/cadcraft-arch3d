//! What the drawing styles promise, on small pictures of a box, a wall and a ground.

use crate::camera::{Camera, FullCamera, Orbit};
use crate::drawing::Inks;
use crate::lens::LensOptions;
use crate::light::Light;
use crate::lit_frame::Lighting;
use crate::offscreen::{Offscreen, RenderOptions, Style};
use crate::types::{ArchId, Bounds3, Mesh, Scene3d};
use cadcraft_arch3d::lens;
use cadcraft_geom::{Vec2, Vec3};

const SIZE: (u32, u32) = (240, 160);
const DRAWINGS: [Style; 4] = [Style::LineDrawing, Style::Vector, Style::Watercolor, Style::Duotone];
const OLDER: [Style; 6] = [Style::Shaded, Style::ShadedEdges, Style::HiddenLine, Style::GlassHouse, Style::Clay, Style::Technical];

fn block(material: &str, id: u32, lo: [f64; 3], hi: [f64; 3]) -> Mesh {
    let mut m = Mesh::new(material, ArchId(id));
    m.push_prism(&[Vec2::new(lo[0], lo[1]), Vec2::new(hi[0], lo[1]), Vec2::new(hi[0], hi[1]), Vec2::new(lo[0], hi[1])], lo[2], hi[2]);
    m
}

/// A wall 6 m wide seen from the front, a box before it and a floor; the bounds are fixed.
fn yard(more: Vec<Mesh>) -> Scene3d {
    let mut meshes = vec![
        block("floor-wood", 1, [-8.0, -8.0, -0.1], [8.0, 8.0, 0.0]),
        block("wall", 2, [-3.0, 1.0, 0.0], [3.0, 1.2, 2.7]),
        block("roof", 3, [-2.4, -1.4, 0.0], [-1.0, 0.0, 1.2]),
    ];
    meshes.extend(more);
    Scene3d { meshes, bounds: Bounds3::new([-8.0, -8.0, -0.1], [8.0, 8.0, 3.0]), ..Default::default() }
}

fn front() -> Camera {
    Camera::Full(FullCamera::new(Vec3::new(0.5, -7.0, 1.7), Vec3::new(0.0, 1.0, 1.2), 45.0))
}

/// From the camera's side and above, to its left: the wall and the ground before it are lit.
fn sunny() -> Lighting {
    let light = Light { dir: [-0.4, -0.6, 0.69], ..Light::DEFAULT };
    Lighting { sun: Some(light), sun_shadow: true, ..Default::default() }
}

fn renderer() -> Option<Offscreen> {
    let Some((device, queue)) = crate::gputest::shared_device() else {
        eprintln!("SKIP: no GPU adapter available");
        return None;
    };
    Some(Offscreen::with_device(device, queue, SIZE))
}

fn drawn(off: &mut Offscreen, scene: &Scene3d, key: u64, lighting: &Lighting, opts: &RenderOptions) -> Vec<u8> {
    drawn_from(off, scene, key, &front(), lighting, opts)
}

fn drawn_from(off: &mut Offscreen, scene: &Scene3d, key: u64, camera: &Camera, lighting: &Lighting, opts: &RenderOptions) -> Vec<u8> {
    let eye = camera.eye();
    let frame = off.lit_frame(scene, key, [eye.x, eye.y, eye.z], lighting, opts.ground);
    let light = lighting.sun.unwrap_or(Light::DEFAULT);
    off.render_with(scene, key, camera, &light, &RenderOptions { lit: frame.as_ref(), ..*opts });
    off.read_rgba().unwrap()
}

fn in_style(style: Style) -> RenderOptions<'static> {
    RenderOptions { style, ..Default::default() }
}

fn at(px: &[u8], x: u32, y: u32) -> [u8; 3] {
    let i = ((y * SIZE.0 + x) * 4) as usize;
    [px[i], px[i + 1], px[i + 2]]
}

/// How far a colour lies from the straight line between two others, and where along it (0..=1).
fn between(c: [u8; 3], a: [u8; 3], b: [u8; 3]) -> (f64, f64) {
    let v = |c: [u8; 3]| c.map(f64::from);
    let (c, a, b) = (v(c), v(a), v(b));
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let t = (0..3).map(|k| (c[k] - a[k]) * d[k]).sum::<f64>() / d.iter().map(|x| x * x).sum::<f64>();
    let off = (0..3).map(|k| (c[k] - a[k] - t * d[k]).abs()).fold(0.0, f64::max);
    (off, t)
}

fn colours(px: &[u8]) -> impl Iterator<Item = [u8; 3]> + '_ {
    px.chunks_exact(4).map(|p| [p[0], p[1], p[2]])
}

#[test]
fn a_line_drawing_is_ink_on_white_paper() {
    let Some(mut off) = renderer() else { return };
    let px = drawn(&mut off, &yard(vec![]), 1, &sunny(), &in_style(Style::LineDrawing));
    let ink = [0x20, 0x24, 0x2e];
    let mut tones = (0, 0);
    for c in colours(&px) {
        let (off, t) = between(c, ink, [255; 3]);
        assert!(off <= 2.0 && (-0.01..=1.01).contains(&t), "{c:?} is neither ink nor paper nor between them");
        tones.0 += u32::from(t < 0.35);
        tones.1 += u32::from(t > 0.99);
    }
    let all = SIZE.0 * SIZE.1;
    assert!(tones.0 > 150, "some of it is dark ink: {tones:?}");
    assert!(tones.1 > all * 7 / 10, "most of it is bare paper: {tones:?} of {all}");
}

#[test]
fn a_line_drawing_hides_what_is_hidden() {
    let Some(mut off) = renderer() else { return };
    let alone = drawn(&mut off, &yard(vec![]), 1, &sunny(), &in_style(Style::LineDrawing));
    let behind = yard(vec![block("steel", 4, [-1.0, 2.0, 0.1], [1.0, 3.0, 1.5])]);
    assert!(alone == drawn(&mut off, &behind, 2, &sunny(), &in_style(Style::LineDrawing)), "a box behind the wall draws nothing");
    let before = yard(vec![block("steel", 4, [0.4, -1.0, 0.1], [1.4, 0.0, 1.5])]);
    assert!(alone != drawn(&mut off, &before, 3, &sunny(), &in_style(Style::LineDrawing)), "one before it is drawn");
}

#[test]
fn an_outline_is_heavier_than_an_inner_edge() {
    let Some(mut off) = renderer() else { return };
    let px = drawn(&mut off, &yard(vec![]), 1, &sunny(), &in_style(Style::LineDrawing));
    // The darkness of the ink around a line, taken across it at several places along it.
    let ink = |points: [[f64; 3]; 8], across: [i32; 2]| {
        let sum: f64 = points
            .iter()
            .map(|p| {
                let q = crate::camera::project_point(&front(), SIZE, *p).unwrap();
                (-5..=5)
                    .map(|k| {
                        let c = at(&px, (q[0] as i32 + k * across[0]) as u32, (q[1] as i32 + k * across[1]) as u32);
                        255.0 - f64::from(c[0])
                    })
                    .sum::<f64>()
            })
            .sum();
        sum / 8.0
    };
    let steps = [0, 1, 2, 3, 4, 5, 6, 7].map(|k| f64::from(k) / 7.0);
    // Nothing but the lines is darker than the paper: not the wall under its top edge either.
    let q = crate::camera::project_point(&front(), SIZE, [1.4, 1.0, 1.9]).unwrap();
    assert_eq!(at(&px, q[0] as u32, q[1] as u32), [255; 3]);
    let top = ink(steps.map(|t| [0.2 + 2.4 * t, 1.0, 2.7]), [0, 1]);
    let foot = ink(steps.map(|t| [0.2 + 2.4 * t, 1.0, 0.0]), [0, 1]);
    assert!(top > 1.3 * foot && foot > 30.0, "against the sky {top:.0}, where the wall meets the floor {foot:.0}");
}

#[test]
fn a_flat_wall_is_one_flat_colour_in_the_vector_style() {
    let Some(mut off) = renderer() else { return };
    let vector = drawn(&mut off, &yard(vec![]), 1, &sunny(), &in_style(Style::Vector));
    // Inside the wall's outline, right of the box and its shadow.
    let wall: std::collections::BTreeSet<_> = (140..185).flat_map(|x| (55..85).map(move |y| (x, y))).map(|(x, y)| at(&vector, x, y)).collect();
    assert_eq!(wall.len(), 1, "{wall:?}");
    let all: std::collections::BTreeMap<[u8; 3], u32> = colours(&vector).fold(Default::default(), |mut m, c| {
        *m.entry(c).or_default() += 1;
        m
    });
    let broad = all.values().filter(|n| **n > SIZE.0 * SIZE.1 / 200).count();
    assert!((4..=9).contains(&broad), "{broad} broad colours: paper, floor in sun and shadow, wall, box in two tones");
    let flat: u32 = all.values().filter(|n| **n > SIZE.0 * SIZE.1 / 200).sum();
    assert!(flat > SIZE.0 * SIZE.1 * 9 / 10, "{flat} pixels are of a broad colour");
}

#[test]
fn a_vector_shadow_is_one_flat_tone_and_goes_with_the_shadows() {
    let Some(mut off) = renderer() else { return };
    let ground = |px: &[u8]| (90..150).map(|x| at(px, x, 128)).collect::<Vec<_>>();
    let with = drawn(&mut off, &yard(vec![]), 1, &sunny(), &in_style(Style::Vector));
    let without = drawn(&mut off, &yard(vec![]), 1, &Lighting { sun_shadow: false, ..sunny() }, &in_style(Style::Vector));
    assert!(with != without);
    let lit = ground(&without)[0];
    assert!(ground(&without).iter().all(|c| *c == lit), "no shadow: the floor is one colour");
    let dark: std::collections::BTreeMap<[u8; 3], usize> =
        colours(&with).zip(colours(&without)).filter(|(_, b)| *b == lit).fold(Default::default(), |mut m, (a, _)| {
            *m.entry(a).or_default() += 1;
            m
        });
    let mut most: Vec<_> = dark.into_iter().collect();
    most.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    assert!(most.len() >= 2 && most[0].0 == lit && most[1].1 > 50, "{most:?}");
    assert!(most[1].0.iter().zip(lit).all(|(a, b)| *a < b), "the shadow is darker: {most:?}");
    assert!(most[2..].iter().map(|(_, n)| n).sum::<usize>() < 2 * most[1].1, "and flat: {most:?}");
}

#[test]
fn a_duotone_lies_between_its_two_inks() {
    let Some(mut off) = renderer() else { return };
    for inks in [Inks::default(), Inks::new([120, 10, 30], [250, 240, 90]), Inks::new([255, 255, 255], [10, 60, 140])] {
        let px = drawn(&mut off, &yard(vec![]), 1, &sunny(), &RenderOptions { inks, ..in_style(Style::Duotone) });
        let mut tones = std::collections::BTreeSet::new();
        for c in colours(&px) {
            let (off, t) = between(c, inks.dark, inks.paper);
            assert!(off <= 2.0 && (-0.01..=1.01).contains(&t), "{c:?} does not lie between {inks:?}");
            tones.insert((t * 50.0).round() as i32);
        }
        let (low, high) = (tones.first().copied().unwrap_or(50), tones.last().copied().unwrap_or(0));
        assert!(low < 15 && high > 42, "good contrast: from {low} to {high} of 50");
    }
}

#[test]
fn a_watercolor_leaves_the_paper_bare_at_the_border() {
    let Some(mut off) = renderer() else { return };
    let scene = Scene3d {
        backdrop: Some(cadcraft_doc::arch::Backdrop::Colour { colour: [90, 130, 190] }),
        ..yard(vec![block("steel", 5, [-30.0, -8.0, -0.2], [30.0, 40.0, -0.1])])
    };
    let px = drawn(&mut off, &scene, 1, &sunny(), &in_style(Style::Watercolor));
    let mean = |inside: &dyn Fn(u32, u32) -> bool| {
        let some: Vec<_> = (0..SIZE.1).flat_map(|y| (0..SIZE.0).map(move |x| (x, y))).filter(|(x, y)| inside(*x, *y)).collect();
        some.iter().map(|(x, y)| at(&px, *x, *y).iter().map(|c| f64::from(*c)).sum::<f64>() / 3.0).sum::<f64>() / some.len() as f64
    };
    let border = mean(&|x, y| x < 3 || y < 3 || x >= SIZE.0 - 3 || y >= SIZE.1 - 3);
    let middle = mean(&|x, y| (60..180).contains(&x) && (40..120).contains(&y));
    assert!(border > 235.0, "the border is paper: {border:.0}");
    assert!(middle < border - 25.0, "the middle is painted: {middle:.0} against {border:.0}");
    let tones: std::collections::BTreeSet<_> = (140..185).flat_map(|x| (55..85).map(move |y| (x, y))).map(|(x, y)| at(&px, x, y)).collect();
    assert!(tones.len() > 20, "a wash is not flat: {} tones", tones.len());
}

#[test]
fn a_drawing_is_the_same_every_time() {
    let (Some(mut one), Some(mut other)) = (renderer(), renderer()) else { return };
    let scene = yard(vec![]);
    let first: Vec<_> = DRAWINGS.iter().map(|s| drawn(&mut one, &scene, 1, &sunny(), &in_style(*s))).collect();
    // Another renderer, the styles in another order, each twice.
    for (style, was) in DRAWINGS.iter().zip(&first).rev() {
        for _ in 0..2 {
            assert!(*was == drawn(&mut other, &scene, 1, &sunny(), &in_style(*style)), "{style:?}");
        }
    }
    for (i, a) in first.iter().enumerate() {
        assert!(first[i + 1..].iter().all(|b| a != b), "{:?} is a style of its own", DRAWINGS[i]);
    }
}

#[test]
fn the_older_styles_do_not_change_after_a_drawing() {
    let (Some(mut fresh), Some(mut used)) = (renderer(), renderer()) else { return };
    let scene = yard(vec![block("window-glass", 9, [1.0, -0.5, 0.0], [2.0, -0.45, 2.0])]);
    for (lit, style) in [true, false].into_iter().flat_map(|lit| OLDER.map(|s| (lit, s))) {
        for drawing in DRAWINGS {
            drawn(&mut used, &scene, 1, &sunny(), &in_style(drawing));
        }
        let picture = |off: &mut Offscreen| {
            if lit {
                return drawn(off, &scene, 1, &sunny(), &in_style(style));
            }
            off.render_with(&scene, 1, &front(), &Light::DEFAULT, &in_style(style));
            off.read_rgba().unwrap()
        };
        assert!(picture(&mut fresh) == picture(&mut used), "{style:?}, lit {lit}");
    }
}

#[test]
fn a_drawing_without_a_backdrop_is_on_paper() {
    let Some(mut off) = renderer() else { return };
    for style in DRAWINGS {
        let inks = Inks::default();
        let paper = match style {
            Style::Duotone => inks.paper,
            Style::Watercolor => [252, 249, 243],
            _ => [255; 3],
        };
        for scene in [Scene3d::default(), Scene3d { meshes: vec![block("wall", 1, [-0.5, 0.0, 0.8], [0.5, 0.2, 1.6])], ..yard(vec![]) }] {
            let key = scene.meshes.len() as u64;
            let px = drawn(&mut off, &scene, key, &sunny(), &in_style(style));
            for (x, y) in [(2, 2), (SIZE.0 - 3, 4), (30, 80), (SIZE.0 - 5, SIZE.1 - 5)] {
                let c = at(&px, x, y);
                assert!(c.iter().zip(paper).all(|(a, b)| a.abs_diff(b) <= 14), "{style:?}: {c:?} at {x},{y} is not the paper {paper:?}");
            }
        }
    }
}

#[test]
fn a_shifted_lens_shifts_a_drawing() {
    let Some(mut off) = renderer() else { return };
    let straight = drawn(&mut off, &yard(vec![]), 1, &sunny(), &in_style(Style::Vector));
    let lens = LensOptions { shift: 0.125, ..Default::default() };
    let shifted = drawn(&mut off, &yard(vec![]), 1, &Lighting { lens, ..sunny() }, &in_style(Style::Vector));
    // An eighth of the height is twenty rows.
    let rows = SIZE.1 / 8;
    let differ = (rows..SIZE.1)
        .flat_map(|y| (0..SIZE.0).map(move |x| (x, y)))
        .filter(|(x, y)| at(&straight, *x, *y - rows).iter().zip(at(&shifted, *x, *y)).any(|(a, b)| a.abs_diff(b) > 24))
        .count() as u32;
    assert!(differ < SIZE.0 * SIZE.1 / 50, "{differ} pixels are not where the shift puts them");
    let line = drawn(&mut off, &yard(vec![]), 1, &Lighting { lens, ..sunny() }, &in_style(Style::LineDrawing));
    let inked = colours(&line).filter(|c| c[0] < 200).count() as u32;
    assert!((200..SIZE.0 * SIZE.1 / 8).contains(&inked), "{inked} pixels of ink: no floor full of false lines");
}

/// The box and the side of it (its axis) seen in the middle of each pixel through `lens`; `None` for a pixel
/// within `margin` pixels of another side or the sky.
fn sides(boxes: &[Block], camera: &Camera, lens: &LensOptions, margin: i32) -> Vec<Option<(usize, usize)>> {
    let view = crate::warp::lens_view(lens);
    let (right, up, forward) = lens::camera_basis(camera);
    let tan_v = (camera.fov_deg().to_radians() / 2.0).tan();
    let tan_h = tan_v * f64::from(SIZE.0) / f64::from(SIZE.1);
    let eye = camera.eye();
    let eye = [eye.x, eye.y, eye.z];
    let hit = |x: i32, y: i32| {
        let n = [(f64::from(x) + 0.5) / f64::from(SIZE.0) * 2.0 - 1.0, 1.0 - (f64::from(y) + 0.5) / f64::from(SIZE.1) * 2.0];
        let d = lens::frame_to_dir(&view, tan_h, tan_v, n);
        let dir = [0, 1, 2].map(|k| right[k] * d[0] + up[k] * d[1] + forward[k] * d[2]);
        let enters = boxes.iter().enumerate().filter_map(|(i, (_, _, lo, hi))| {
            let at = |k: usize, v: f64| (v - eye[k]) / dir[k];
            let spans = [0, 1, 2].map(|k| (at(k, lo[k]).min(at(k, hi[k])), at(k, lo[k]).max(at(k, hi[k]))));
            let axis = (0..3).max_by(|a, b| spans[*a].0.total_cmp(&spans[*b].0))?;
            let leaves = spans.iter().map(|s| s.1).fold(f64::INFINITY, f64::min);
            (spans[axis].0 > 0.0 && spans[axis].0 < leaves).then_some((spans[axis].0, (i, axis)))
        });
        enters.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, side)| side)
    };
    let (w, h) = (SIZE.0 as i32, SIZE.1 as i32);
    // Kept where all around is the same, first along the rows, then along the columns.
    let around = |seen: &[Option<(usize, usize)>], way: [i32; 2]| {
        let of = |x: i32, y: i32| seen[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
        let kept = |x: i32, y: i32| of(x, y).filter(|s| (-margin..=margin).all(|k| of(x + k * way[0], y + k * way[1]) == Some(*s)));
        (0..w * h).map(|i| kept(i % w, i / w)).collect::<Vec<_>>()
    };
    let seen: Vec<_> = (0..w * h).map(|i| hit(i % w, i / w)).collect();
    around(&around(&seen, [1, 0]), [0, 1])
}

/// Lenses that bend or shift the picture, each with a camera: in a room and before a house.
fn bent_views() -> Vec<(Camera, LensOptions)> {
    let inside = Camera::Full(FullCamera::new(Vec3::new(0.6, 0.6, 1.6), Vec3::new(3.9, 5.0, 1.2), 85.0));
    let outside = Camera::Full(FullCamera::new(Vec3::new(-4.0, -5.0, 5.5), Vec3::new(3.0, 3.0, 1.5), 70.0));
    let panini = |compression| LensOptions { panini: true, compression, ..Default::default() };
    let shift = |shift| LensOptions { shift, ..Default::default() };
    let lenses = [panini(0.2), panini(0.7), panini(1.0), LensOptions { shift: 0.1, ..panini(0.7) }, shift(0.137), shift(-0.21)];
    [inside, outside].into_iter().flat_map(|c| lenses.map(|l| (c, l))).collect()
}

/// A box: its material, its object and two of its corners.
type Block = (&'static str, u32, [f64; 3], [f64; 3]);

/// A room of 6.4 x 5.4 m under a flat ceiling, whose other side is the roof, on a wide floor.
const HALL: [Block; 6] = [
    ("floor-wood", 1, [-20.0, -20.0, -0.1], [20.0, 20.0, 0.0]),
    ("ceiling", 2, [-0.2, -0.2, 2.7], [6.6, 5.6, 2.9]),
    ("wall", 3, [-0.2, -0.2, 0.0], [6.6, 0.0, 2.7]),
    ("wall", 4, [-0.2, 5.4, 0.0], [6.6, 5.6, 2.7]),
    ("wall", 5, [-0.2, 0.0, 0.0], [0.0, 5.4, 2.7]),
    ("wall", 6, [6.4, 0.0, 0.0], [6.6, 5.4, 2.7]),
];

/// A flat face is bare paper in a line drawing and one tone in the vector style, whatever the lens.
#[test]
fn a_bent_picture_draws_no_lines_on_flat_faces() {
    let Some(mut off) = renderer() else { return };
    let meshes = HALL.iter().map(|(material, id, lo, hi)| block(material, *id, *lo, *hi)).collect();
    let scene = Scene3d { meshes, bounds: Bounds3::new([-20.0, -20.0, -0.1], [20.0, 20.0, 2.9]), ..Default::default() };
    for (camera, lens) in bent_views() {
        let lighting = Lighting { lens, sun_shadow: false, ..sunny() };
        let faces = sides(&HALL, &camera, &lens, 5);
        let flat = faces.iter().filter(|f| f.is_some()).count();
        assert!(flat > faces.len() / 4, "{lens:?}: {flat} pixels lie on a face");
        let line = drawn_from(&mut off, &scene, 1, &camera, &lighting, &in_style(Style::LineDrawing));
        let inked = colours(&line).zip(&faces).filter(|(c, f)| f.is_some() && c[0] < 250).count();
        // A hand draws a little past a corner.
        assert!(inked * 200 < flat, "{lens:?}: {inked} of {flat} pixels on flat faces are inked");
        let vector = drawn_from(&mut off, &scene, 1, &camera, &lighting, &in_style(Style::Vector));
        let mut tones: std::collections::BTreeMap<_, std::collections::BTreeMap<[u8; 3], usize>> = Default::default();
        for (c, f) in colours(&vector).zip(&faces) {
            if let Some(f) = f {
                *tones.entry(*f).or_default().entry(c).or_default() += 1;
            }
        }
        for (face, tones) in tones {
            let (all, most) = (tones.values().sum::<usize>(), tones.values().max().copied().unwrap_or(0));
            assert!((all - most) * 100 <= all, "{lens:?}: {} of {all} pixels of {face:?} are of another tone", all - most);
        }
    }
}

/// The row where the ground begins in column `x`: where the colour changes most from one row to the next.
fn horizon(px: &[u8], x: u32) -> u32 {
    let step = |y: u32| at(px, x, y).iter().zip(at(px, x, y - 1)).map(|(a, b)| u32::from(a.abs_diff(b))).sum::<u32>();
    (1..SIZE.1).max_by_key(|y| (step(*y), std::cmp::Reverse(*y))).unwrap_or(0)
}

/// The flat ground of the vector style begins where that of the shaded picture does.
#[test]
fn the_flat_horizon_follows_the_lens() {
    let Some(mut off) = renderer() else { return };
    // Far to the side, so that the scene has something and the columns looked at have not.
    let scene = Scene3d { meshes: vec![block("wall", 1, [-0.2, 3.0, 0.0], [0.2, 3.4, 0.4])], ..yard(vec![]) };
    let looking = |down: f64| Camera::Full(FullCamera::new(Vec3::new(0.0, -7.0, 1.7), Vec3::new(0.0, 3.0, 1.7 - down), 45.0));
    let shift = |shift| LensOptions { shift, ..Default::default() };
    let panini = LensOptions { panini: true, compression: 0.7, ..Default::default() };
    for lens in [shift(0.0), shift(0.25), shift(-0.25), panini, LensOptions { shift: 0.2, ..panini }] {
        for (i, camera) in [looking(0.0), looking(1.0), looking(-1.2)].iter().enumerate() {
            let lighting = Lighting { lens, ..sunny() };
            let picture = |off: &mut Offscreen, style| {
                drawn_from(off, &scene, 1, camera, &lighting, &RenderOptions { sky_and_ground: true, ..in_style(style) })
            };
            let (vector, shaded) = (picture(&mut off, Style::Vector), picture(&mut off, Style::Shaded));
            for x in [4, 60, 180, 235] {
                let (is, wanted) = (horizon(&vector, x), horizon(&shaded, x));
                assert!(is.abs_diff(wanted) <= 1, "{lens:?}, camera {i}, column {x}: the ground begins at {is}, not at {wanted}");
            }
        }
    }
}

/// A space over a rectangle, from the ground to `top`.
fn space(room: u32, r: [f64; 4], top: f64) -> cadcraft_arch3d::spaces::Space {
    let ring = [(0, 1), (2, 1), (2, 3), (0, 3)].map(|(x, y)| Vec2::new(r[x], r[y]));
    cadcraft_arch3d::spaces::Space::new(ArchId(room), &[&ring], -0.3, [0.0, 0.0, top]).unwrap()
}

/// Through both sashes of a slider, one deeper in the wall than the other, the same shows.
#[test]
fn the_panes_of_a_window_are_alike_from_the_room() {
    let Some(mut off) = renderer() else { return };
    let mut scene = yard(vec![]);
    scene.meshes = vec![
        block("floor-wood", 1, [-60.0, -60.0, -0.1], [60.0, 60.0, 0.0]),
        // A ceiling over the room on this side of the window, which is all of the scene that is seen of it.
        block("ceiling", 7, [-3.0, -4.0, 2.7], [3.0, 0.0, 2.8]),
        block("window-glass", 8, [-1.5, 0.04, 0.0], [0.0, 0.045, 2.6]),
        block("window-glass", 8, [0.0, 0.17, 0.0], [1.5, 0.175, 2.6]),
    ];
    scene.spaces = vec![space(7, [-3.0, -4.0, 3.0, 0.0], 2.85)];
    let from = |y: f64| Camera::Full(FullCamera::new(Vec3::new(0.0, y, 1.6), Vec3::new(0.0, 0.1, 0.9), 45.0));
    for (y, name) in [(-3.0, "the room"), (3.2, "the street")] {
        let px = drawn_from(&mut off, &scene, 1, &from(y), &Lighting { sun_shadow: false, ..sunny() }, &in_style(Style::Vector));
        let (left, right) = (at(&px, 80, 120), at(&px, 160, 120));
        assert_eq!(left, right, "seen from {name}");
    }
}

/// The upper side of a ceiling with no roof over it is outdoors, all of it.
#[test]
fn the_top_of_a_bare_ceiling_is_one_tone_at_night() {
    let Some(mut off) = renderer() else { return };
    let top = 2.4384;
    let mut scene = Scene3d { meshes: vec![block("ceiling", 7, [0.0, 0.0, top - 0.0127], [6.4, 5.4, top])], ..yard(vec![]) };
    scene.spaces = vec![space(7, [0.0, 0.0, 6.4, 5.4], top + 0.05)];
    let camera = Camera::Full(FullCamera::new(Vec3::new(3.0, 2.0, 14.0), Vec3::new(3.3, 2.7, 0.0), 45.0));
    let night = Lighting { sun: None, ..Default::default() };
    let px = drawn_from(&mut off, &scene, 1, &camera, &night, &in_style(Style::Vector));
    let tones: std::collections::BTreeSet<_> = (90..150).flat_map(|x| (50..110).map(move |y| (x, y))).map(|(x, y)| at(&px, x, y)).collect();
    assert_eq!(tones.len(), 1, "{tones:?}");
    let [r, _, b] = tones.first().copied().unwrap_or_default();
    assert!(b > r, "it lies in the blue of the night, not in the light of the room: {tones:?}");
}

#[test]
fn a_raster_final_can_be_a_drawing() {
    let Some(mut off) = renderer() else { return };
    let mut still = |style: Style| {
        let start = crate::FinalRender::start(&mut off, &yard(vec![]), 1, &front(), &sunny(), false, SIZE);
        let png = crate::finish_raster(&mut off, start.in_style(style, Inks::default())).unwrap();
        crate::offscreen::png_rgba(&png).unwrap()
    };
    let shaded = still(Style::Shaded);
    assert!(still(Style::Clay) == shaded && still(Style::Technical) == shaded, "the older styles are none of a final still");
    let line = still(Style::LineDrawing);
    assert_eq!(line.len(), shaded.len());
    assert!(colours(&line).all(|c| between(c, [0x20, 0x24, 0x2e], [255; 3]).0 <= 2.0));
    assert!(colours(&line).any(|c| c[0] < 120));
    assert!(still(Style::Watercolor) != shaded && still(Style::Vector) != shaded && still(Style::Duotone) != shaded);
}

/// Without compute shaders a path-traced still is a raster one, and that one has the style of the view.
#[test]
fn a_path_final_without_compute_keeps_the_drawing_style() {
    let Some(mut off) = renderer() else { return };
    let scene = yard(vec![]);
    let inks = Inks::new([120, 10, 30], [250, 240, 90]);
    for style in [Style::Watercolor, Style::Duotone, Style::Technical] {
        let start = crate::FinalRender::start(&mut off, &scene, 1, &front(), &sunny(), false, SIZE).in_style(style, inks);
        let raster = crate::finish_raster(&mut off, start).unwrap();
        let opts = crate::pathtrace::PathOptions { fallback_style: (style, inks), ..Default::default() };
        let path = crate::final_render::render_final_with(&mut off, None, &scene, 1, &front(), &sunny(), false, SIZE, true, &opts, None).unwrap();
        assert!(path.0 == raster && path.2.is_some(), "{style:?}");
    }
}

#[test]
fn an_unlit_drawing_is_drawn_too() {
    let Some(mut off) = renderer() else { return };
    for style in DRAWINGS {
        off.render_with(&yard(vec![]), 1, &Camera::Orbit(Orbit::at_origin(-60.0, 25.0, 14.0, 45.0)), &Light::DEFAULT, &in_style(style));
        assert!(!crate::offscreen::pixels_are_uniform(&off.read_rgba().unwrap()), "{style:?}");
    }
}

/// Loose sheets are leaves, whatever the picture on them; furniture is not, however many pieces it has.
#[test]
fn leaves_are_told_from_furniture_by_their_shape() {
    let mut leaves = Mesh::new("green", ArchId(1));
    let mut slats = Mesh::new("green", ArchId(1));
    let mut cloth = Mesh::new("green", ArchId(1));
    for i in 0..60u32 {
        let at = f64::from(i);
        let base = leaves.positions.len() as u32;
        leaves.positions.extend([[at as f32, 0.0, 0.0], [at as f32 + 0.5, 0.0, 0.1], [at as f32 + 0.5, 0.6, 0.0], [at as f32, 0.5, 0.2]]);
        leaves.indices.extend([0, 1, 2, 0, 2, 3].map(|k| base + k));
        slats.push_prism(&[Vec2::new(at, 0.0), Vec2::new(at + 0.5, 0.0), Vec2::new(at + 0.5, 1.0), Vec2::new(at, 1.0)], 0.0, 0.1);
        let row = |k: u32| [at as f32, k as f32, 0.0];
        cloth.positions.extend((0..60).map(row));
        if i > 0 {
            let q = (i - 1) * 60;
            cloth.indices.extend((0..59).flat_map(|k| [q + k, q + k + 1, q + 60 + k, q + 61 + k, q + 60 + k, q + k + 1]));
        }
    }
    let mut trunk = Mesh::new("bark", ArchId(1));
    trunk.push_prism(&[Vec2::new(0.0, 0.0), Vec2::new(0.4, 0.0), Vec2::new(0.4, 0.4), Vec2::new(0.0, 0.4)], 0.0, 3.0);
    for plant in [false, true] {
        assert!(crate::drawing::many_loose_sheets(&leaves, plant));
        assert!(!crate::drawing::many_loose_sheets(&slats, plant), "closed pieces");
        assert!(!crate::drawing::many_loose_sheets(&cloth, plant), "one large sheet");
        assert!(!crate::drawing::many_loose_sheets(&trunk, plant), "one piece");
        assert!(!crate::drawing::many_loose_sheets(&Mesh::new("green", ArchId(1)), plant));
    }
    leaves.indices.truncate(12 * 6);
    assert!(crate::drawing::many_loose_sheets(&leaves, true), "a dozen fronds are a plant's leaves");
    assert!(!crate::drawing::many_loose_sheets(&leaves, false), "of anything else they may be its covers");
}
