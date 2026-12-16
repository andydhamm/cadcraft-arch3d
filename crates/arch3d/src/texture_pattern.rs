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
            let off = match layout {
                TileLayout::Brick => {
                    if row.rem_euclid(2) == 1 {
                        w * 0.5
                    } else {
                        0.0
                    }
                }
                TileLayout::Third => row.rem_euclid(3) as f64 * w / 3.0,
                _ => 0.0,
            };
            let col = ((x - off) / w).floor() as i64;
            let lx = x - off - col as f64 * w;
            let ly = y - row as f64 * h;
            let dist = lx.min(w - lx).min(ly).min(h - ly);
            let colour = match layout {
                TileLayout::Grid => (col + row).rem_euclid(n),
                _ => col.rem_euclid(n),
            };
            // The identity is the plank's own column and row: the colour it cycles to must
            // not collapse the index (one colour would give every plank the same shade).
            Some(Hit { colour: colour as usize, id: (col, row, 0), dist })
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

    /// Every pixel of `img` is one of `p`'s colours (within `tol`, for the plank shading) or the
    /// grout colour, opaque: nothing is left uninitialised and no layout invents a colour.
    fn pixels_are_known(img: &ImageRgba, p: &TilePattern, tol: u8) {
        let near = |v: [u8; 3], c: [u8; 3]| (0..3).all(|i| v[i].abs_diff(c[i]) <= tol);
        let known = |v: [u8; 3]| (0..3).all(|i| v[i] == p.grout_colour[i]) || p.colours.iter().any(|c| near(v, *c));
        assert!(!img.rgba.is_empty(), "empty picture");
        assert_eq!(img.rgba.len(), (img.width * img.height * 4) as usize, "ragged picture");
        for y in 0..img.height {
            for x in 0..img.width {
                let v = px(img, x, y);
                assert!(known(v), "unknown pixel {} at {},{}", v[0], x, y);
            }
        }
    }

    #[test]
    fn every_pixel_is_a_tile_colour_or_the_grout() {
        let shapes = [TileShape::Square, TileShape::Hexagon, TileShape::Plank];
        let layouts = [TileLayout::Grid, TileLayout::Brick, TileLayout::Third, TileLayout::Herringbone];
        for shape in shapes {
            for layout in layouts {
                let p = TilePattern {
                    shape,
                    layout,
                    tile: [0.25, 0.2],
                    colours: vec![LIGHT, DARK],
                    grout_width: 0.008,
                    grout_colour: GROUT,
                    ..TilePattern::default()
                };
                let img = pattern_image(&p);
                // A plank's colour is shaded by up to 6 %, every other pattern's is exact.
                let tol = if shape == TileShape::Plank { 14 } else { 0 };
                pixels_are_known(&img, &p, tol);
                for a in img.rgba.chunks(4) {
                    assert_eq!(a[3], 255, "{shape:?} {layout:?}: a pixel is not opaque");
                }
            }
        }
    }

    #[test]
    fn plank_shading_exists_and_stays_within_six_percent() {
        // Two colours, so the repeat spans more than one plank and there is a variation to see.
        let p = TilePattern {
            shape: TileShape::Plank,
            layout: TileLayout::Grid,
            tile: [0.2, 0.1],
            colours: vec![LIGHT, LIGHT],
            grout_width: 0.0,
            grout_colour: GROUT,
            ..TilePattern::default()
        };
        let img = pattern_image(&p);
        assert_eq!(img.width, LONG_SIDE);
        let bound = (f64::from(LIGHT[0]) * 0.06).ceil() as u8 + 1;
        let mut shades: std::collections::BTreeSet<[u8; 3]> = std::collections::BTreeSet::new();
        for y in 0..img.height {
            for x in 0..img.width {
                let v = px(&img, x, y);
                for i in 0..3 {
                    assert!(v[i].abs_diff(LIGHT[i]) <= bound, "plank shade {} is past +-6 % of {}", v[i], LIGHT[i]);
                }
                shades.insert(v);
            }
        }
        assert!(shades.len() > 1, "every plank drew the same colour: no variation");
    }

    /// A plank's index is its own column and row, not the colour it cycles to: a
    /// single-colour pattern still gives every plank its own identity and its own shade.
    #[test]
    fn plank_index_follows_the_plank_not_the_colour_count() {
        let p = TilePattern {
            shape: TileShape::Plank,
            layout: TileLayout::Grid,
            tile: [0.2, 0.1],
            colours: vec![LIGHT],
            grout_width: 0.0,
            grout_colour: GROUT,
            ..TilePattern::default()
        };
        let ids: Vec<(i64, i64, i64)> =
            [(0.05, 0.05), (0.25, 0.05), (0.05, 0.15), (0.25, 0.15)].into_iter().filter_map(|(x, y)| sample(&p, x, y).map(|h| h.id)).collect();
        assert_eq!(ids.len(), 4, "{ids:?}");
        let unique: std::collections::BTreeSet<(i64, i64, i64)> = ids.iter().copied().collect();
        assert_eq!(unique.len(), 4, "planks must each have their own index: {ids:?}");
        let mut shades: Vec<f64> = ids.iter().copied().map(plank_factor).collect();
        shades.sort_by(f64::total_cmp);
        shades.dedup();
        assert_eq!(shades.len(), 4, "every plank index shades differently: {shades:?}");
    }

    /// Grid colours by (column + row) mod n, measured on the lattice rather than in pixels.
    #[test]
    fn grid_colour_cycles_by_column_and_row() {
        let p = TilePattern { layout: TileLayout::Grid, tile: [0.3, 0.3], colours: vec![LIGHT, DARK], grout_width: 0.0, ..TilePattern::default() };
        let colour = |x: f64, y: f64| sample(&p, x, y).map(|h| h.colour);
        assert_eq!(colour(0.05, 0.05), Some(0), "(0 + 0) mod 2");
        assert_eq!(colour(0.35, 0.05), Some(1), "(1 + 0) mod 2");
        assert_eq!(colour(0.05, 0.35), Some(1), "(0 + 1) mod 2");
        assert_eq!(colour(0.35, 0.35), Some(0), "(1 + 1) mod 2");
        assert_eq!(colour(0.95, 0.65), Some(1), "(3 + 2) mod 2");
    }

    /// Brick offsets every other course by half a tile, so a point just past a joint in an
    /// even course lies mid-tile in the next one, and vice versa.
    #[test]
    fn brick_joint_moves_half_a_tile_on_odd_courses() {
        let p = TilePattern { layout: TileLayout::Brick, tile: [0.3, 0.15], colours: vec![LIGHT, DARK], grout_width: 0.04, ..TilePattern::default() };
        let half_joint = 0.02;
        let dist = |x: f64, y: f64| sample(&p, x, y).map(|h| h.dist);
        assert!(dist(0.31, 0.05).is_some_and(|d| d < half_joint), "even course: the joint is at x = 0.3");
        assert!(dist(0.31, 0.2).is_some_and(|d| d > half_joint), "odd course: that point is mid-tile");
        assert!(dist(0.16, 0.2).is_some_and(|d| d < half_joint), "odd course: the joint moved to x = 0.15");
        assert!(dist(0.16, 0.05).is_some_and(|d| d > half_joint), "even course: that point is mid-tile");
    }

    /// A wider joint eats into the tiles, so the share of tile pixels falls as `grout_width`
    /// grows, while the repeat's pixel size stays put.
    #[test]
    fn wider_grout_covers_less_tile() {
        let share = |grout_width: f64| {
            let p = TilePattern { tile: [0.3, 0.3], colours: vec![LIGHT, DARK], grout_width, grout_colour: GROUT, ..TilePattern::default() };
            let img = pattern_image(&p);
            let total = (img.width * img.height) as f64;
            let grout = (0..img.height).flat_map(|y| (0..img.width).map(move |x| (x, y))).filter(|&(x, y)| px(&img, x, y) == GROUT).count() as f64;
            (img.width, img.height, 1.0 - grout / total)
        };
        let (w1, h1, narrow) = share(0.002);
        let (w2, h2, wide) = share(0.03);
        assert_eq!((w1, h1), (w2, h2), "the joint must not change the repeat's size");
        assert!(narrow > 0.8, "a 2 mm joint leaves {narrow} tile");
        assert!(wide < narrow, "a 30 mm joint leaves {wide} tile, past {narrow}");
    }

    #[test]
    fn hexagons_ignore_the_layout() {
        let layouts = [TileLayout::Grid, TileLayout::Brick, TileLayout::Third, TileLayout::Herringbone];
        for layout in layouts {
            let p = TilePattern {
                shape: TileShape::Hexagon,
                layout,
                tile: [0.2, 0.15],
                colours: vec![LIGHT, DARK],
                grout_width: 0.004,
                ..TilePattern::default()
            };
            let grid = TilePattern { layout: TileLayout::Grid, ..p.clone() };
            assert_eq!(pattern_image(&p), pattern_image(&grid), "{layout:?} must draw the same hexagons");
        }
    }

    #[test]
    fn image_sides_follow_the_repeats_proportion() {
        // A repeat four times wider than tall: 512 across the long side, a quarter of it down.
        let p = TilePattern { tile: [2.0, 0.5], colours: vec![LIGHT], grout_width: 0.0, ..TilePattern::default() };
        let img = pattern_image(&p);
        assert_eq!(img.width, LONG_SIDE);
        assert_eq!(img.height, 128, "512 * 0.5 / 2.0");
    }

    #[test]
    fn pattern_key_covers_every_field() {
        let p = checker();
        let key = pattern_key(&p);
        assert_eq!(key.len(), 16, "{key}");
        assert!(key.chars().all(|c| c.is_ascii_hexdigit()), "{key}");
        assert_eq!(key, pattern_key(&checker()), "the key is not stable");
        assert_ne!(key, pattern_key(&TilePattern { shape: TileShape::Hexagon, ..p.clone() }), "shape");
        assert_ne!(key, pattern_key(&TilePattern { layout: TileLayout::Brick, ..p.clone() }), "layout");
        assert_ne!(key, pattern_key(&TilePattern { tile: [0.31, 0.3], ..p.clone() }), "tile");
        assert_ne!(key, pattern_key(&TilePattern { colours: vec![DARK, LIGHT], ..p.clone() }), "colour order");
        assert_ne!(key, pattern_key(&TilePattern { grout_width: 0.005, ..p.clone() }), "grout width");
        assert_ne!(key, pattern_key(&TilePattern { grout_colour: [1, 2, 3], ..p.clone() }), "grout colour");
    }

    #[test]
    fn hostile_patterns_give_either_nothing_or_a_bounded_image() {
        let patterns = [
            TilePattern { tile: [-1.0, 1.0], ..TilePattern::default() },
            TilePattern { tile: [0.0, 0.0], ..TilePattern::default() },
            TilePattern { tile: [1e9, 1e-9], ..TilePattern::default() },
            TilePattern { tile: [f64::NAN, 1.0], ..TilePattern::default() },
            TilePattern { grout_width: -0.01, ..TilePattern::default() },
            TilePattern { grout_width: 10.0, ..TilePattern::default() },
            TilePattern { colours: Vec::new(), ..TilePattern::default() },
            TilePattern { colours: vec![LIGHT; 4], grout_width: 0.5, ..TilePattern::default() },
        ];
        for p in patterns {
            let img = pattern_image(&p);
            if img == ImageRgba::default() {
                continue;
            }
            assert!(img.width >= MIN_SIDE && img.width <= LONG_SIDE, "width {}", img.width);
            assert!(img.height >= MIN_SIDE && img.height <= LONG_SIDE, "height {}", img.height);
            assert_eq!(img.rgba.len(), (img.width * img.height * 4) as usize, "ragged picture");
            for a in img.rgba.chunks(4) {
                assert_eq!(a[3], 255);
            }
        }
    }

    /// The plank hash is a mixer over the plank's own index: every index gives a finite factor
    /// inside 1 +- 6 %, and the factors are not all the same.
    #[test]
    fn plank_factor_stays_within_six_percent_of_one() {
        let ids: Vec<(i64, i64, i64)> = (0..512)
            .map(|i| (i as i64, (i as i64).wrapping_mul(7919), -(i as i64)))
            .chain([(0, 0, 0), (-1, -1, -1), (i64::MIN, i64::MIN, 0), (i64::MAX, i64::MAX, i64::MAX)].into_iter())
            .collect();
        let factors: Vec<f64> = ids.iter().copied().map(plank_factor).collect();
        for f in &factors {
            assert!(f.is_finite(), "factor {f} is not finite");
            assert!((f - 1.0).abs() <= 0.06 + 1e-12, "factor {f} is outside 1 +- 6 %");
        }
        assert!(factors.iter().any(|f| (*f - 1.0).abs() > 1e-9), "every plank shades the same");
    }

    /// `shade` keeps a factor inside the byte range: zero and negative factors are black, a large
    /// one saturates every channel at 255.
    #[test]
    fn shade_clamps_extreme_factors_to_the_byte_range() {
        let c = [200u8, 100, 50];
        assert_eq!(shade(c, 0.0), [0, 0, 0]);
        assert_eq!(shade(c, -1.0), [0, 0, 0]);
        assert_eq!(shade(c, 1.0), [200, 100, 50]);
        assert_eq!(shade(c, 2.0), [255, 200, 100]);
        assert_eq!(shade(c, 3.0), [255, 255, 150]);
        assert_eq!(shade(c, 10.0), [255, 255, 255]);
    }

    /// The Third layout offsets each course by a third of a tile, cycling 0, a third, two thirds,
    /// so the column under a fixed point moves as the courses go by.
    #[test]
    fn third_layout_shifts_each_course_by_a_third_of_a_tile() {
        let p = TilePattern { layout: TileLayout::Third, tile: [0.3, 0.1], colours: vec![LIGHT, DARK], grout_width: 0.0, ..TilePattern::default() };
        let colour = |x: f64, y: f64| sample(&p, x, y).map(|h| h.colour);
        assert_eq!(colour(0.05, 0.05), Some(0), "course 0, first column");
        assert_eq!(colour(0.35, 0.05), Some(1), "course 0, second column");
        assert_eq!(colour(0.35, 0.15), Some(0), "course 1 is a third along, so that pixel is back in column 0");
        assert_eq!(colour(0.35, 0.25), Some(0), "course 2 is two thirds along, still column 0");
        assert_eq!(colour(0.35, 0.35), Some(1), "course 3 starts the cycle again");
    }

    /// A hexagon's centre is a full apothem from every edge, and a point on an edge is where the
    /// joint starts: the measurement the picture draws its joints from.
    #[test]
    fn hex_centre_is_a_full_apothem_from_its_edges() {
        let w = 0.2;
        let p = TilePattern { shape: TileShape::Hexagon, tile: [w, w * 0.8], colours: vec![LIGHT], grout_width: 0.004, ..TilePattern::default() };
        let apothem = 3.0f64.sqrt() * 0.25 * w;
        let centre = sample(&p, 0.0, 0.0).map(|h| h.dist);
        assert!(centre.is_some(), "a hexagon covers the plane");
        assert!((centre.unwrap_or(f64::NAN) - apothem).abs() < 1e-12, "centre distance {}", centre.unwrap_or(f64::NAN));
        let edge = sample(&p, 0.0, apothem).map(|h| h.dist);
        assert!(edge.is_some(), "the hexagon covers its own edge");
        assert!(edge.unwrap_or(f64::NAN).abs() < 1e-12, "the hexagon's edge is where the joint starts");
    }
}
