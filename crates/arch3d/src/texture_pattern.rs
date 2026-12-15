//! Tile and stone textures from parameters.
//!
//! [`pattern_image`] draws exactly one repeat of a [`TilePattern`] as an sRGB
//! image: tiles of the pattern's size, a joint of `grout_width` centred on every
//! tile edge, and tile colours cycling through the pattern's colour list. The
//! drawing is deterministic (no randomness source) and tiles at its edges.
//! [`pattern_key`] gives a stable text key for the pattern, for texture keys.

use cadcraft_doc::arch::{ImageRgba, TileLayout, TilePattern, TileShape};

/// Pixels across the wider side of the image.
const LONG_SIDE: u32 = 512;
/// The fewest pixels on the shorter side.
const MIN_SIDE: u32 = 8;
/// The most lattice cells examined for one herringbone sample.
const MAX_CELLS: i64 = 20_000;

/// A stable FNV-1a hex key of the pattern's fields, for texture keys.
pub fn pattern_key(p: &TilePattern) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for b in bytes {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    feed(p.shape.key().as_bytes());
    feed(&[0xff]);
    feed(p.layout.key().as_bytes());
    feed(&[0xff]);
    for v in p.tile {
        feed(&v.to_bits().to_le_bytes());
    }
    feed(&(p.colours.len() as u64).to_le_bytes());
    for c in &p.colours {
        feed(c);
    }
    feed(&p.grout_width.to_bits().to_le_bytes());
    feed(&p.grout_colour);
    format!("{h:016x}")
}

/// One sampled point: the tile's colour index, a tile identity for per-plank
/// variation, and the distance (metres) from the point to the tile's nearest edge.
struct Hit {
    colour: usize,
    id: (i64, i64, i64),
    dist: f64,
}

/// Draw one repeat of the pattern. An invalid pattern gives an empty image.
pub fn pattern_image(p: &TilePattern) -> ImageRgba {
    if p.validate().is_err() {
        return ImageRgba::default();
    }
    let [rx, ry] = p.repeat();
    if !(rx.is_finite() && ry.is_finite() && rx > 0.0 && ry > 0.0) {
        return ImageRgba::default();
    }
    let side = |v: f64, long: f64| -> u32 {
        if v >= long { LONG_SIDE } else { ((f64::from(LONG_SIDE) * v / long).round() as u32).clamp(MIN_SIDE, LONG_SIDE) }
    };
    let long = rx.max(ry);
    let (w, h) = (side(rx, long), side(ry, long));
    let half_joint = p.grout_width * 0.5;
    let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
    for py in 0..h {
        let y = (f64::from(py) + 0.5) / f64::from(h) * ry;
        for px in 0..w {
            let x = (f64::from(px) + 0.5) / f64::from(w) * rx;
            let colour = match sample(p, x, y) {
                Some(hit) if hit.dist >= half_joint => {
                    let base = p.colours.get(hit.colour).copied().unwrap_or(p.grout_colour);
                    if p.shape == TileShape::Plank { shade(base, plank_factor(hit.id)) } else { base }
                }
                _ => p.grout_colour,
            };
            rgba.extend_from_slice(&[colour[0], colour[1], colour[2], 255]);
        }
    }
    let mut image = ImageRgba::default();
    image.width = w;
    image.height = h;
    image.rgba = rgba;
    image
}

/// The brightness factor for a plank: 1 +- 6 % from a hash of its index.
fn plank_factor(id: (i64, i64, i64)) -> f64 {
    let mut z = (id.0 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (id.1 as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
        ^ (id.2 as u64).wrapping_mul(0x1656_67b1_9e37_79f9);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    let u = (z >> 11) as f64 / (1u64 << 53) as f64;
    1.0 + 0.06 * (2.0 * u - 1.0)
}

fn shade(c: [u8; 3], f: f64) -> [u8; 3] {
    [0, 1, 2].map(|i| (f64::from(c[i]) * f).round().clamp(0.0, 255.0) as u8)
}

/// Find the tile under the point (metres, inside one repeat).
fn sample(p: &TilePattern, x: f64, y: f64) -> Option<Hit> {
    let n = p.colours.len().max(1) as i64;
    let [w, h] = p.tile;
    if p.shape == TileShape::Hexagon {
        return hex_sample(w, n, x, y);
    }
    match p.layout {
        TileLayout::Herringbone => herringbone_sample(w, h, n, x, y),
        layout => {
            let row = (y / h).floor() as i64;
            let (off, row_period) = match layout {
                TileLayout::Brick => (if row.rem_euclid(2) == 1 { w * 0.5 } else { 0.0 }, 2),
                TileLayout::Third => (row.rem_euclid(3) as f64 * w / 3.0, 3),
                _ => (0.0, n),
            };
            let col = ((x - off) / w).floor() as i64;
            let lx = x - off - col as f64 * w;
            let ly = y - row as f64 * h;
            let dist = lx.min(w - lx).min(ly).min(h - ly);
            let colour = match layout {
                TileLayout::Grid => (col + row).rem_euclid(n),
                _ => col.rem_euclid(n),
            };
            Some(Hit { colour: colour as usize, id: (col.rem_euclid(n), row.rem_euclid(row_period), 0), dist })
        }
    }
}

/// Flat-topped hexagons of width `w` (corner to corner), packed in columns.
fn hex_sample(w: f64, n: i64, x: f64, y: f64) -> Option<Hit> {
    let col_w = 0.75 * w;
    let row_h = 3.0f64.sqrt() * 0.5 * w;
    let apothem = row_h * 0.5;
    let c0 = (x / col_w).floor() as i64;
    let mut best: Option<(f64, i64, i64, f64)> = None;
    for c in (c0 - 1)..=(c0 + 2) {
        let cx = c as f64 * col_w;
        let yoff = if c.rem_euclid(2) == 1 { row_h * 0.5 } else { 0.0 };
        let r0 = ((y - yoff) / row_h).floor() as i64;
        for r in r0..=(r0 + 1) {
            let (dx, dy) = (x - cx, y - (r as f64 * row_h + yoff));
            let d2 = dx * dx + dy * dy;
            if best.is_none_or(|b| d2 < b.0) {
                let k = 3.0f64.sqrt() * 0.5;
                let reach = dy.abs().max((dx * k + dy * 0.5).abs()).max((dx * k - dy * 0.5).abs());
                best = Some((d2, c, r, apothem - reach));
            }
        }
    }
    best.map(|(_, c, r, dist)| Hit { colour: c.rem_euclid(n) as usize, id: (c.rem_euclid(4 * n), r.rem_euclid(2), 0), dist })
}

/// Herringbone: horizontal `a x b` and vertical `b x a` tiles on the lattice
/// spanned by `(b, b)` and `(a, -a)`, the vertical tile hanging from the
/// horizontal tile's right end with its top edge level with the horizontal one's.
fn herringbone_sample(a: f64, b: f64, n: i64, x: f64, y: f64) -> Option<Hit> {
    // (origin offset, width, height) of the two tiles in a lattice cell.
    let kinds = [((0.0, 0.0), a, b), ((a, b - a), b, a)];
    for (kind, ((ox, oy), sw, sh)) in kinds.into_iter().enumerate() {
        // The tile origin lies in [x - sw, x] x [y - sh, y]; bound it in lattice coordinates.
        let (mut smin, mut smax, mut tmin, mut tmax) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for (cx, cy) in [(x - sw, y - sh), (x - sw, y), (x, y - sh), (x, y)] {
            let (dx, dy) = (cx - ox, cy - oy);
            let s = (dx + dy) / (2.0 * b);
            let t = (dx - dy) / (2.0 * a);
            smin = smin.min(s);
            smax = smax.max(s);
            tmin = tmin.min(t);
            tmax = tmax.max(t);
        }
        let (i0, i1, j0, j1) = (smin.floor() as i64, smax.ceil() as i64, tmin.floor() as i64, tmax.ceil() as i64);
        if (i1 - i0 + 1).saturating_mul(j1 - j0 + 1) > MAX_CELLS {
            return None;
        }
        for i in i0..=i1 {
            for j in j0..=j1 {
                let px = i as f64 * b + j as f64 * a + ox;
                let py = i as f64 * b - j as f64 * a + oy;
                let (lx, ly) = (x - px, y - py);
                if lx >= 0.0 && lx < sw && ly >= 0.0 && ly < sh {
                    let dist = lx.min(sw - lx).min(ly).min(sh - ly);
                    return Some(Hit { colour: (i + j).rem_euclid(n) as usize, id: (i, j, kind as i64), dist });
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIGHT: [u8; 3] = [220, 220, 210];
    const DARK: [u8; 3] = [40, 45, 50];
    const GROUT: [u8; 3] = [128, 120, 110];

    fn px(img: &ImageRgba, x: u32, y: u32) -> [u8; 3] {
        let i = (y as usize * img.width as usize + x as usize) * 4;
        [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]]
    }

    fn checker() -> TilePattern {
        TilePattern { tile: [0.3, 0.3], colours: vec![LIGHT, DARK], grout_width: 0.006, grout_colour: GROUT, ..TilePattern::default() }
    }

    #[test]
    fn grid_checker_has_half_light_half_dark_and_grout() {
        let img = pattern_image(&checker());
        assert_eq!((img.width, img.height), (512, 512));
        let total = (img.width * img.height) as f64;
        let count =
            |c: [u8; 3]| (0..img.height).flat_map(|y| (0..img.width).map(move |x| (x, y))).filter(|&(x, y)| px(&img, x, y) == c).count() as f64;
        let want = (0.294f64 / 0.3).powi(2) / 2.0;
        for c in [LIGHT, DARK] {
            let got = count(c) / total;
            assert!((got - want).abs() / want < 0.01, "tile share {got} vs {want}");
        }
        let grout = count(GROUT) / total;
        assert!((grout - (1.0 - 2.0 * want)).abs() < 0.01, "grout share {grout}");
    }

    #[test]
    fn brick_layout_offsets_alternate_courses() {
        let p = TilePattern { layout: TileLayout::Brick, tile: [0.3, 0.15], colours: vec![LIGHT, DARK], grout_width: 0.0, ..TilePattern::default() };
        let img = pattern_image(&p);
        assert_eq!((img.width, img.height), (512, 256));
        let first_change = |y: u32| (1..img.width).find(|&x| px(&img, x, y) != px(&img, 0, y));
        let (a, b) = (first_change(64), first_change(192));
        let (a, b) = (a.unwrap_or(0) as i32, b.unwrap_or(0) as i32);
        assert!(a > 0 && b > 0 && a != b, "courses must differ: {a} {b}");
        assert!((a - b).abs() as f64 - 128.0 <= 2.0 && ((a - b).abs() as f64 - 128.0).abs() <= 2.0, "offset is half a tile: {a} {b}");
    }

    #[test]
    fn pattern_image_is_deterministic() {
        let shapes = [TileShape::Square, TileShape::Hexagon, TileShape::Plank];
        let layouts = [TileLayout::Grid, TileLayout::Brick, TileLayout::Third, TileLayout::Herringbone];
        for shape in shapes {
            for layout in layouts {
                let p =
                    TilePattern { shape, layout, tile: [0.2, 0.1], colours: vec![LIGHT, DARK, GROUT], grout_width: 0.004, ..TilePattern::default() };
                let (a, b) = (pattern_image(&p), pattern_image(&p));
                assert!(!a.rgba.is_empty());
                assert_eq!(a, b, "{shape:?} {layout:?}");
                assert_eq!(pattern_key(&p), pattern_key(&p.clone()));
            }
        }
        let p = checker();
        assert_ne!(pattern_key(&p), pattern_key(&TilePattern { grout_width: 0.007, ..p.clone() }));
    }

    #[test]
    fn invalid_pattern_gives_an_empty_image() {
        for p in [
            TilePattern { tile: [0.0, 1.0], ..TilePattern::default() },
            TilePattern { colours: Vec::new(), ..TilePattern::default() },
            TilePattern { grout_width: f64::NAN, ..TilePattern::default() },
        ] {
            assert_eq!(pattern_image(&p), ImageRgba::default());
        }
    }

    #[test]
    fn image_tiles_seamlessly_at_its_edges() {
        let img = pattern_image(&checker());
        // The joint on the wrap seam is split between both edges; its total width
        // must equal that of an interior joint.
        let y = 10;
        let run = |range: Vec<u32>| range.into_iter().filter(|&x| px(&img, x, y) == GROUT).count();
        let seam = run((0..16).chain(img.width - 16..img.width).collect());
        let inner = run((img.width / 2 - 16..img.width / 2 + 16).collect());
        assert!(seam > 0 && (seam as i32 - inner as i32).abs() <= 1, "seam {seam} vs interior {inner}");
        // And the colour either side of the seam differs, as it does across a joint.
        assert_ne!(px(&img, 20, y), px(&img, img.width - 20, y));
    }

    #[test]
    fn large_tile_gives_small_image() {
        let p = TilePattern { tile: [10.0, 10.0], colours: vec![LIGHT], grout_width: 0.0, ..TilePattern::default() };
        let img = pattern_image(&p);
        assert!(img.width >= MIN_SIDE);
        assert!(img.height >= MIN_SIDE);
        assert!(img.width <= LONG_SIDE);
        assert!(img.height <= LONG_SIDE);
    }

    #[test]
    fn wide_tile_gives_wide_image() {
        let p = TilePattern { tile: [2.0, 0.5], colours: vec![LIGHT], grout_width: 0.0, ..TilePattern::default() };
        let img = pattern_image(&p);
        assert!(img.width > img.height);
    }
}
