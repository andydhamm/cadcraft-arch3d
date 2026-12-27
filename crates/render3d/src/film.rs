//! The still's film (phase 22): white balance, bloom, vignette and grade on display-linear values
//! (radiance times exposure) before the tone curve. Pure CPU code, so the result is deterministic
//! and the same on every adapter.

use cadcraft_doc::arch::Film;

/// Box blurs that stand for one Gaussian.
const PASSES: usize = 6;
/// Bloom's three Gaussian widths in pixels at a 480-pixel short side.
const BLOOM_SIGMAS: [f64; 3] = [2.0, 6.0, 18.0];

/// Apply the still's film to linear RGB pixels (row-major, `size.0 x size.1`) before the tone curve.
///
/// In order: white balance, bloom, vignette, grade. A neutral film leaves every value untouched;
/// otherwise non-finite values become 0 first. A `pixels` slice whose length is not `w * h` only
/// gets the per-pixel steps (white balance and grade).
pub fn apply(film: &Film, pixels: &mut [[f32; 3]], size: (u32, u32)) {
    if film.is_neutral() || pixels.is_empty() {
        return;
    }
    for px in pixels.iter_mut() {
        for c in px.iter_mut() {
            if !c.is_finite() {
                *c = 0.0;
            }
        }
    }
    let (w, h) = (size.0 as usize, size.1 as usize);
    let shaped = w.checked_mul(h) == Some(pixels.len());

    if let Some(k) = film.white_balance {
        let rgb = cadcraft_arch::light::kelvin_to_rgb(k);
        let g = if rgb[1] > 0.0 { rgb[1] } else { 1.0 };
        let div = rgb.map(|c| if c > 0.0 { (c / g) as f32 } else { 1.0 });
        for px in pixels.iter_mut() {
            for (c, d) in px.iter_mut().zip(div) {
                *c /= d;
            }
        }
    }
    if shaped && film.bloom > 0.0 {
        bloom(pixels, w, h, film.bloom as f32, film.bloom_threshold as f32);
    }
    if shaped && film.vignette != 0.0 {
        vignette(pixels, w, h, film.vignette as f32);
    }
    grade(film, pixels);
}

/// The box one pass of a blur averages over: `whole` pixels to either side, and `part` of the next one out.
#[derive(Clone, Copy)]
struct Reach {
    whole: usize,
    part: f64,
}

impl Reach {
    /// The box whose [`PASSES`] passes have the variance of a Gaussian of `sigma` pixels.
    fn of(sigma: f64) -> Reach {
        let each = sigma * sigma / PASSES as f64;
        let whole = (0.5 * (12.0 * each + 1.0).sqrt() - 0.5).floor().max(0.0);
        let next = (whole + 1.0) * (whole + 1.0);
        let part = (2.0 * whole + 1.0) * (whole * (whole + 1.0) - 3.0 * each) / (6.0 * (each - next));
        Reach { whole: whole as usize, part: part.clamp(0.0, 1.0) }
    }

    /// Blur `line` in place, one pass. Beyond its ends the line is mirrored, so no light is lost there;
    /// `wide` is working space. The cost does not depend on the width of the box.
    fn pass(self, line: &mut [[f32; 3]], wide: &mut Vec<[f32; 3]>) {
        let n = line.len();
        let margin = self.whole + 1;
        wide.clear();
        wide.extend((0..n + 2 * margin).map(|i| {
            // `i - margin` in the line and its mirror image, over and over.
            let at = (i + 2 * n * margin - margin) % (2 * n);
            line.get(if at < n { at } else { 2 * n - 1 - at }).copied().unwrap_or_default()
        }));
        let total = 1.0 / (2.0 * self.whole as f64 + 1.0 + 2.0 * self.part);
        for c in 0..3 {
            let value = |i: usize| wide.get(i).map_or(0.0, |v| f64::from(v[c]));
            let mut sum: f64 = (1..=2 * self.whole + 1).map(value).sum();
            for (i, out) in line.iter_mut().enumerate() {
                let (before, after) = (value(i), value(i + 2 * margin));
                out[c] = ((sum + self.part * (before + after)) * total) as f32;
                sum += after - value(i + 1);
            }
        }
    }
}

/// Blur `n` values of `pixels`, `step` apart from `from` on, with [`PASSES`] passes of `reach`.
fn blur_line(pixels: &mut [[f32; 3]], (from, step, n): (usize, usize, usize), reach: Reach, line: &mut Vec<[f32; 3]>, wide: &mut Vec<[f32; 3]>) {
    line.clear();
    line.extend(pixels.iter().skip(from).step_by(step).take(n));
    if line.iter().all(|v| *v == [0.0; 3]) {
        return;
    }
    for _ in 0..PASSES {
        reach.pass(line, wide);
    }
    for (p, v) in pixels.iter_mut().skip(from).step_by(step).zip(line.iter()) {
        *p = *v;
    }
}

/// Spread `strength` of the light above `threshold` over three Gaussians, a third of it each. Each one is
/// blurred by itself: along rows and then columns that is round, which their sum would not be.
fn bloom(pixels: &mut [[f32; 3]], w: usize, h: usize, strength: f32, threshold: f32) {
    let threshold = threshold.max(0.0);
    let share = 1.0 / BLOOM_SIGMAS.len() as f32;
    let mut src = vec![[0.0f32; 3]; pixels.len()];
    for (p, s) in pixels.iter_mut().zip(src.iter_mut()) {
        for c in 0..3 {
            let excess = (p[c] - threshold).max(0.0) * strength;
            p[c] -= excess;
            s[c] = excess * share;
        }
    }
    let scale = (w.min(h) as f64 / 480.0).max(1.0e-3);
    let (mut line, mut wide) = (Vec::new(), Vec::new());
    for sigma in BLOOM_SIGMAS {
        let reach = Reach::of(sigma * scale);
        let mut glow = src.clone();
        for y in 0..h {
            blur_line(&mut glow, (y * w, 1, w), reach, &mut line, &mut wide);
        }
        for x in 0..w {
            blur_line(&mut glow, (x, w, h), reach, &mut line, &mut wide);
        }
        for (p, g) in pixels.iter_mut().zip(glow) {
            for c in 0..3 {
                p[c] += g[c];
            }
        }
    }
}

fn vignette(pixels: &mut [[f32; 3]], w: usize, h: usize, v: f32) {
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let corner2 = cx * cx + cy * cy;
    if corner2 <= 0.0 {
        return;
    }
    for (i, p) in pixels.iter_mut().enumerate() {
        let dx = (i % w) as f32 + 0.5 - cx;
        let dy = (i / w) as f32 + 0.5 - cy;
        let f = 1.0 - v * (dx * dx + dy * dy) / corner2;
        for c in p.iter_mut() {
            *c *= f;
        }
    }
}

fn grade(film: &Film, pixels: &mut [[f32; 3]]) {
    let (contrast, saturation, lift) = (film.contrast as f32, film.saturation as f32, film.lift as f32);
    if contrast == 1.0 && saturation == 1.0 && lift == 0.0 {
        return;
    }
    for p in pixels.iter_mut() {
        for c in p.iter_mut() {
            *c = ((*c - 0.18) * contrast + 0.18).max(0.0);
        }
        let lum = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
        for c in p.iter_mut() {
            *c = lum + (*c - lum) * saturation + lift;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sum(p: &[[f32; 3]]) -> f64 {
        p.iter().flatten().map(|&c| f64::from(c)).sum()
    }

    #[test]
    fn neutral_film_touches_nothing() {
        let orig = vec![[0.5, f32::NAN, -2.0], [9.0, 0.1, 0.0], [f32::INFINITY, 1.0, 1.0], [0.2, 0.3, 0.4]];
        let mut p = orig.clone();
        apply(&Film::default(), &mut p, (2, 2));
        for (a, b) in p.iter().flatten().zip(orig.iter().flatten()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    #[test]
    fn bloom_conserves_energy_and_spreads() {
        let (w, h) = (96usize, 64usize);
        let mut p = vec![[0.1f32; 3]; w * h];
        p[5 * w + 3] = [50.0, 40.0, 30.0]; // near a corner
        p[32 * w + 48] = [80.0, 80.0, 80.0];
        let before = sum(&p);
        let film = Film { bloom: 0.8, bloom_threshold: 1.0, ..Film::default() };
        apply(&film, &mut p, (w as u32, h as u32));
        assert!((sum(&p) - before).abs() / before < 0.005);
        assert!(p[32 * w + 48][0] < 80.0);
        assert!(p[32 * w + 49][0] > 0.1 + 1.0e-4, "neighbour gains light");
        assert!(p[32 * w + 54][0] > 0.1, "light reaches further out");
    }

    /// A small bright light glows round and evenly: no cross, stripes or steps, whatever the size of the frame.
    #[test]
    fn bloom_is_round_and_smooth() {
        for (w, h) in [(700usize, 480usize), (1500, 1100)] {
            let mut p = vec![[0.0f32; 3]; w * h];
            let (cx, cy) = (w / 2, h / 2);
            p[cy * w + cx] = [1.0e6; 3];
            let film = Film { bloom: 0.5, bloom_threshold: 1.0, ..Film::default() };
            apply(&film, &mut p, (w as u32, h as u32));
            let at = |x: i32, y: i32| f64::from(p[(cy as i32 + y) as usize * w + (cx as i32 + x) as usize][0]);
            let scale = h as f64 / 480.0;
            // The same distance along the rows, the columns and (3, 4, 5) between them.
            for r in [5.0, 10.0, 20.0, 30.0, 40.0].map(|r: f64| (r * scale / 5.0).round() as i32) {
                let (row, col, between) = (at(5 * r, 0), at(0, 5 * r), at(3 * r, 4 * r));
                assert!((row - col).abs() < 0.01 * row, "{w}x{h}, {} pixels out: {row} along the row, {col} along the column", 5 * r);
                assert!((row - between).abs() < 0.2 * row, "{w}x{h}, {} pixels out: {row} along the row, {between} between", 5 * r);
            }
            // Every pixel further out along a row is a little darker than the one before.
            for x in 1..(40.0 * scale) as i32 {
                let (a, b) = (at(x, 0), at(x + 1, 0));
                assert!(b < a && b > 0.4 * a, "{w}x{h}: {a} then {b} at {x}");
            }
        }
    }

    #[test]
    fn vignette_is_one_minus_v_at_the_corner() {
        let (w, h) = (200usize, 100usize);
        let mut p = vec![[1.0f32; 3]; w * h];
        let film = Film { vignette: 0.5, ..Film::default() };
        apply(&film, &mut p, (w as u32, h as u32));
        assert!((p[0][0] - 0.5).abs() < 0.01, "corner {}", p[0][0]);
        assert!((p[h / 2 * w + w / 2][0] - 1.0).abs() < 1.0e-3);
    }

    #[test]
    fn white_balance_neutralises_its_kelvin() {
        for k in [3000.0, 4500.0, 9000.0] {
            let rgb = cadcraft_arch::light::kelvin_to_rgb(k);
            let g = rgb[1];
            let mut p = vec![[(rgb[0] / g) as f32 * 0.5, 0.5, (rgb[2] / g) as f32 * 0.5]];
            let film = Film { white_balance: Some(k), ..Film::default() };
            apply(&film, &mut p, (1, 1));
            for c in p[0] {
                assert!((c - 0.5).abs() < 1.0e-4, "{k}: {:?}", p[0]);
            }
        }
    }

    #[test]
    fn grade_pivots_on_mid_grey() {
        let film = Film { contrast: 1.5, ..Film::default() };
        let mut p = vec![[0.18; 3]];
        apply(&film, &mut p, (1, 1));
        assert!(p[0].iter().all(|c| (c - 0.18).abs() < 1.0e-6));
        let film = Film { contrast: 2.0, saturation: 0.0, lift: 0.05, ..Film::default() };
        let mut p = vec![[0.28, 0.18, 0.08]];
        apply(&film, &mut p, (1, 1));
        // contrast gives (0.38, 0.18, -0.02 -> 0); saturation 0 collapses to the luminance.
        let lum = 0.2126 * 0.38 + 0.7152 * 0.18;
        assert!(p[0].iter().all(|c| (c - (lum + 0.05)).abs() < 1.0e-5), "{:?}", p[0]);
    }

    #[test]
    fn bloom_on_single_pixel_conserves_energy() {
        let mut p = vec![[10.0f32, 8.0, 6.0]];
        let before = sum(&p);
        let film = Film { bloom: 0.5, bloom_threshold: 1.0, ..Film::default() };
        apply(&film, &mut p, (1, 1));
        assert!((sum(&p) - before).abs() / before < 0.005);
        assert!(p[0][0] > 0.0);
    }

    #[test]
    fn bloom_above_threshold_does_nothing() {
        let orig = vec![[0.5f32, 0.4, 0.3], [0.2, 0.1, 0.0]];
        let mut p = orig.clone();
        let film = Film { bloom: 1.0, bloom_threshold: 10.0, ..Film::default() };
        apply(&film, &mut p, (2, 1));
        for (a, b) in p.iter().flatten().zip(orig.iter().flatten()) {
            assert_eq!(a, b);
        }
    }

    #[test]
    fn grade_contrast_zero_gives_mid_grey() {
        let mut p = vec![[0.0f32, 0.5, 1.0]];
        let film = Film { contrast: 0.0, ..Film::default() };
        apply(&film, &mut p, (1, 1));
        for c in p[0] {
            assert!((c - 0.18).abs() < 1.0e-6, "{:?} is not 0.18", p[0]);
        }
    }
}
