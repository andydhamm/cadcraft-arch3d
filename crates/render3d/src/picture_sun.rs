//! The sun in a picture of the sky. Beside the sun light it gives everything a second shadow, unless the
//! two stand in one place: it can be found, to say so, and be taken out.

use crate::environment::Environment;
use cadcraft_doc::arch::{ImageFile, ImageRgba};
use std::f32::consts::PI;

/// How far around its middle the light of a sun is summed (radians): its disc and the glare a lens adds.
const DISC: f32 = 3.0 * PI / 180.0;
/// How far around it the sky is freed of its glare, and up to where the sky beside it is looked at.
const GLARE: f32 = 12.0 * PI / 180.0;
const BESIDE: f32 = 16.0 * PI / 180.0;

/// The sun of a sky picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PictureSun {
    /// Toward it, as the sky is turned.
    pub dir: [f32; 3],
    /// Its light on a surface facing it.
    pub lux: f32,
}

fn luminance(c: &[f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// Azimuth and elevation of the middle of texel `i` in the map's own frame (radians).
fn angles(env: &Environment, i: usize) -> [f32; 2] {
    let (w, h) = (env.width as usize, env.height as usize);
    [((i % w) as f32 + 0.5) / w as f32 * 2.0 * PI - PI, PI / 2.0 - ((i / w) as f32 + 0.5) / h as f32 * PI]
}

fn direction([az, el]: [f32; 2]) -> [f32; 3] {
    [el.cos() * az.cos(), el.cos() * az.sin(), el.sin()]
}

/// Toward the middle of the map's sun, in its own frame, and its light; `None` where nothing stands out as one does: far brighter
/// than the sky, and a good part of all its light.
fn middle(env: &Environment) -> Option<([f32; 3], f32)> {
    let (at, most) = env.rgb.iter().map(luminance).enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let sun = direction(angles(env, at));
    let texel = 2.0 * PI / env.width as f32 * PI / env.height as f32;
    let (mut disc, mut sky, mut whole, mut toward) = (0.0f64, 0.0f64, 0.0f64, [0.0f64; 3]);
    for (i, c) in env.rgb.iter().enumerate().take(env.rgb.len() / 2) {
        let at = angles(env, i);
        let (l, solid, d) = (f64::from(luminance(c)), f64::from(texel * at[1].cos()), direction(at));
        if near(d, sun, DISC) {
            disc += l * solid;
            (0..3).for_each(|k| toward[k] += l * solid * f64::from(d[k]));
        } else {
            sky += l * solid;
            whole += solid;
        }
    }
    let mean = sky / whole.max(1e-9);
    let is_sun = mean > 0.0 && f64::from(most) > 100.0 * mean && disc > 0.2 * mean * std::f64::consts::PI;
    let long = toward.iter().map(|v| v * v).sum::<f64>().sqrt();
    is_sun.then(|| (toward.map(|v| (v / long) as f32), disc as f32))
}

fn near(a: [f32; 3], b: [f32; 3], angle: f32) -> bool {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] > angle.cos()
}

/// The sun of the picture `env`, when it has one.
pub fn find(env: &Environment) -> Option<PictureSun> {
    let (sun, lux) = env.is_valid().then(|| middle(env)).flatten()?;
    let (az, el) = (sun[1].atan2(sun[0]), sun[2].clamp(-1.0, 1.0).asin());
    let dir = direction([az + env.rotation_deg.to_radians(), (el + env.horizon_deg.to_radians()).min(PI / 2.0)]);
    Some(PictureSun { dir, lux: lux * env.intensity })
}

/// Make the sun of `env`, and its glare, as bright as the sky beside it. True when it had one.
pub fn take_out(env: &mut Environment) -> bool {
    let Some((sun, _)) = env.is_valid().then(|| middle(env)).flatten() else { return false };
    let around =
        |env: &Environment, angle: f32| -> Vec<usize> { (0..env.rgb.len()).filter(|i| near(direction(angles(env, *i)), sun, angle)).collect() };
    let glare = around(env, GLARE);
    let inside: std::collections::BTreeSet<usize> = glare.iter().copied().collect();
    let mut beside: Vec<f32> =
        around(env, BESIDE).into_iter().filter(|i| !inside.contains(i)).filter_map(|i| env.rgb.get(i)).map(luminance).collect();
    beside.sort_by(f32::total_cmp);
    let Some(&limit) = beside.get(beside.len() * 9 / 10) else { return false };
    let mut cut = Vec::new();
    for i in glare {
        if let Some(c) = env.rgb.get_mut(i)
            && luminance(c) > limit
        {
            let by = limit / luminance(c);
            *c = c.map(|v| v * by);
            cut.push(i);
        }
    }
    if let Some(detail) = env.detail.take() {
        env.detail = without_detail(&detail, [env.width, env.height], &cut).or(Some(detail));
    }
    env.key = env.compute_key();
    true
}

/// `detail` with nothing to add to the texels `cut` of the map of `size` it belongs to.
fn without_detail(detail: &ImageFile, size: [u32; 2], cut: &[usize]) -> Option<ImageFile> {
    let mut picture: ImageRgba = detail.decode()?;
    let marked: std::collections::BTreeSet<usize> = cut.iter().copied().collect();
    let (w, h) = (picture.width as usize, picture.height as usize);
    let [mw, mh] = size.map(|s| s as usize);
    for y in 0..h {
        for x in 0..w {
            if marked.contains(&(y * mh / h * mw + x * mw / w)) {
                let at = (y * w + x) * 4;
                picture.rgba.get_mut(at..at + 3)?.fill(128);
            }
        }
    }
    ImageFile::of(&picture).ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A sky of 4000 nits, 1500 below the horizon, with a sun of `nits` over 2 x 2 texels at azimuth 90 and
    /// elevation 45 degrees.
    fn sky(nits: f32) -> Environment {
        let mut e = Environment::uniform([4000.0; 3], 256, 128);
        e.rgb.iter_mut().skip(256 * 64).for_each(|c| *c = [1500.0; 3]);
        for (x, y) in (191..193).flat_map(|x| (31..33).map(move |y| (x, y))) {
            e.rgb[y * 256 + x] = [nits; 3];
        }
        e.key = e.compute_key();
        e
    }

    #[test]
    fn a_sun_is_found_where_it_stands() {
        let mut e = sky(2.0e7);
        let s = find(&e).unwrap();
        assert!((s.dir[1] - 0.707).abs() < 0.03 && (s.dir[2] - 0.707).abs() < 0.03 && s.dir[0].abs() < 0.03, "{s:?}");
        // Four texels of 1.4 degrees a side.
        let solid = 4.0 * (PI / 128.0) * (PI / 128.0) * (PI / 4.0).cos();
        assert!((s.lux - 2.0e7 * solid).abs() < 0.05 * s.lux, "{s:?}");
        (e.rotation_deg, e.intensity) = (90.0, 0.5);
        let turned = find(&e).unwrap();
        assert!(turned.dir[0] < -0.7 && (turned.lux - s.lux / 2.0).abs() < 1.0, "{turned:?}");
        // A bright cloud and an even sky are no suns.
        assert_eq!((find(&sky(40_000.0)), find(&sky(4000.0))), (None, None));
        assert_eq!(find(&Environment::uniform([0.0; 3], 16, 8)), None);
    }

    #[test]
    fn a_sun_is_taken_out_and_the_sky_stays() {
        let mut e = sky(2.0e7);
        e.detail = Some(ImageFile::of(&ImageRgba::new(512, 256, [200, 200, 200, 255].repeat(512 * 256))).unwrap());
        assert!(take_out(&mut e));
        assert!((e.rgb[32 * 256 + 192][1] - 4000.0).abs() < 1.0);
        assert_eq!((find(&e), e.is_valid()), (None, true));
        let detail = e.detail.as_ref().unwrap().decode().unwrap();
        let byte = |x: usize, y: usize| detail.rgba[(y * 512 + x) * 4];
        assert!((i32::from(byte(385, 65)) - 128).abs() < 12 && byte(20, 20) > 190, "{} {}", byte(385, 65), byte(20, 20));
        let before = e.clone();
        assert!(!take_out(&mut e) && e == before, "nothing left to take out");
    }
}
