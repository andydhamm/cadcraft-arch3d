//! Plan symbols of light fixtures (phase 10), drawn on `E-LITE`. Filled by `p10-arch-light-symbol`.

use cadcraft_doc::arch::{FixtureShape, LightFixture, StripFacing};
use cadcraft_geom::Vec2;

/// Plan symbol polylines (metres; a closed ring repeats its first point) of the fixture's shape at
/// its position, sized by `crate::light::housing_diameter`.
pub fn plan_symbol(f: &LightFixture) -> Vec<Vec<Vec2>> {
    if f.shape == FixtureShape::Strip {
        return strip_symbol(f);
    }
    let c = f.position;
    let d = crate::light::housing_diameter(f);
    let r = d / 2.0;
    if !c.is_finite() || !r.is_finite() {
        return Vec::new();
    }
    match f.shape {
        FixtureShape::RecessedCan => vec![circle(c, r), circle(c, r / 2.0)],
        FixtureShape::Pendant => {
            let u45 = unit(45.0);
            let u135 = unit(135.0);
            vec![circle(c, r), line(c, u45, r), line(c, u135, r)]
        }
        FixtureShape::SurfaceDome => {
            let mut rings = vec![circle(c, r)];
            for k in 0..8 {
                let u = unit(k as f64 * 45.0);
                rings.push(vec![c + u * r, c + u * (r + 0.05)]);
            }
            rings
        }
        FixtureShape::Sconce => {
            let mut ring = Vec::with_capacity(14);
            for k in 0..=12 {
                let a = f.rotation - 90.0 + k as f64 * 15.0;
                ring.push(c + unit(a) * r);
            }
            ring.push(ring[0].clone());
            vec![ring]
        }
        FixtureShape::FloorLamp => vec![circle(c, r), circle(c, 0.075)],
        FixtureShape::Panel => panel_symbol(f),
        FixtureShape::Strip => strip_symbol(f),
    }
}

/// The strip's plan symbol: its path as a polyline, with tick marks every 0.3 m on the emitting
/// side (the right of each segment) when facing out.
fn strip_symbol(f: &LightFixture) -> Vec<Vec<Vec2>> {
    if f.path.len() < 2 || f.path.iter().any(|p| !p.is_finite()) {
        return Vec::new();
    }
    let mut polys: Vec<Vec<Vec2>> = Vec::new();
    let mut path_poly = f.path.clone();
    // A closed path closes only from three points, as `crate::light::strip_segments` and the
    // housing's segments do: two points closed would be a ring with no area.
    if f.closed && f.path.len() > 2 {
        path_poly.push(f.path[0].clone());
    }
    polys.push(path_poly);

    if f.facing == StripFacing::Out {
        const TICK_LEN: f64 = 0.02;
        const TICK_SPACING: f64 = 0.3;
        /// Most ticks one segment draws. A path is drawn before it is validated, so a segment past
        /// the legal 100 m would ask for millions of ticks (and `as usize` saturates past any
        /// memory); a legal segment needs at most 334.
        const MAX_TICKS: f64 = 4096.0;
        let mut segments: Vec<(Vec2, Vec2)> = f.path.windows(2).map(|w| (w[0], w[1])).collect();
        if f.closed && f.path.len() > 2 {
            segments.push((f.path[f.path.len() - 1], f.path[0]));
        }
        for (a, b) in segments {
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            let seg_len = (dx * dx + dy * dy).sqrt();
            if !seg_len.is_finite() || seg_len < 0.01 {
                continue;
            }
            let count = (seg_len / TICK_SPACING).ceil();
            if !(count.is_finite() && count <= MAX_TICKS) {
                continue;
            }
            for k in 1..=count as usize {
                let t = (k as f64) * TICK_SPACING / seg_len;
                if t >= 1.0 {
                    break;
                }
                let px = a.x + t * dx;
                let py = a.y + t * dy;
                let rx = dy / seg_len;
                let ry = -dx / seg_len;
                polys.push(vec![Vec2::new(px, py), Vec2::new(px + rx * TICK_LEN, py + ry * TICK_LEN)]);
            }
        }
    }
    polys
}

/// The catalogue panel's side (m), used for a side the fixture stores as 0 (or not finite).
const DEFAULT_PANEL_SIDE: f64 = 0.6;

/// A panel's plan symbol: its `width` x `length` rectangle centred at the position, the width along
/// `rotation` (degrees CCW), as a closed 5-point ring (corners in the order (-w,-l), (+w,-l),
/// (+w,+l), (-w,+l) along and across the rotation) followed by its two diagonals (corner 0 to 2,
/// then 1 to 3). A side that is 0 or not finite is the catalogue's 0.6 m.
fn panel_symbol(f: &LightFixture) -> Vec<Vec<Vec2>> {
    let side = |v: f64| if v.is_finite() && v > 0.0 { v } else { DEFAULT_PANEL_SIDE };
    let half_w = side(f.width) / 2.0;
    let half_l = side(f.length) / 2.0;
    let rot = if f.rotation.is_finite() { f.rotation } else { 0.0 };
    let along = unit(rot);
    let across = unit(rot + 90.0);
    let c = f.position;
    let corner = |sw: f64, sl: f64| c + along * (sw * half_w) + across * (sl * half_l);
    let corners = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
    vec![vec![corners[0], corners[1], corners[2], corners[3], corners[0]], vec![corners[0], corners[2]], vec![corners[1], corners[3]]]
}

/// Unit vector at `deg` degrees (CCW from +X).
fn unit(deg: f64) -> Vec2 {
    let rad = deg * std::f64::consts::PI / 180.0;
    Vec2::new(rad.cos(), rad.sin())
}

/// 25-point circle centred at `c` with radius `r` (last point repeats the first).
fn circle(c: Vec2, r: f64) -> Vec<Vec2> {
    let mut pts = Vec::with_capacity(25);
    for k in 0..=24 {
        let rad = (k as f64 / 24.0) * 2.0 * std::f64::consts::PI;
        pts.push(c + Vec2::new(rad.cos() * r, rad.sin() * r));
    }
    pts
}

/// Two-point line centred at `c` along unit direction `u`, length `2r`.
fn line(c: Vec2, u: Vec2, r: f64) -> Vec<Vec2> {
    vec![c - u * r, c + u * r]
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::FixtureShape;

    #[test]
    fn strip_symbol_is_the_path() {
        let mut f = make(0, FixtureShape::Strip);
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];
        let down = plan_symbol(&f);
        assert_eq!(down, vec![f.path.clone()]);
        // Out adds ticks every 0.3 m on the right (-y when heading +x).
        f.facing = StripFacing::Out;
        let out = plan_symbol(&f);
        assert_eq!(out[0], f.path);
        assert_eq!(out.len(), 1 + 6);
        assert!(out[1..].iter().all(|t| t.len() == 2 && t[1].y < t[0].y && (t[1].x - t[0].x).abs() < 1e-9));
        // A closed path repeats its first point.
        f.closed = true;
        f.path = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0)];
        assert_eq!(plan_symbol(&f)[0].len(), 4);
        assert!(plan_symbol(&LightFixture { path: vec![Vec2::new(0.0, 0.0)], ..f }).is_empty());
    }

    /// A closed path of two points is not a ring: the symbol is the path itself, exactly as the
    /// model's own segments and the housing are (a closed path closes from three points).
    #[test]
    fn strip_symbol_closes_a_ring_from_three_points_only() {
        let mut f = make(0, FixtureShape::Strip);
        f.path = vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0)];
        f.closed = true;
        assert_eq!(plan_symbol(&f), vec![f.path.clone()]);
        f.path.push(Vec2::new(2.0, 2.0));
        let ring = plan_symbol(&f);
        assert_eq!(ring[0].len(), 4);
        assert_eq!(ring[0].first(), ring[0].last());
        // Facing out adds ticks, never a closing point of its own.
        f.facing = StripFacing::Out;
        assert_eq!(plan_symbol(&f)[0].len(), 4);
    }

    fn make(id: u32, shape: FixtureShape) -> LightFixture {
        let mut f = LightFixture::new(cadcraft_doc::ArchId(id), "pot-light", Vec2::new(5.0, 3.0));
        f.shape = shape;
        f
    }

    fn all_finite(pts: &[Vec2]) -> bool {
        pts.iter().all(|p| p.is_finite())
    }

    fn is_closed(ring: &[Vec2]) -> bool {
        !ring.is_empty() && ring[0] == *ring.last().unwrap()
    }

    #[test]
    fn plan_symbol_counts_per_shape() {
        let f0 = make(0, FixtureShape::RecessedCan);
        let s0 = plan_symbol(&f0);
        assert_eq!(s0.len(), 2);
        for ring in &s0 {
            assert_eq!(ring.len(), 25);
        }

        let f1 = make(1, FixtureShape::Pendant);
        let s1 = plan_symbol(&f1);
        assert_eq!(s1.len(), 3);
        assert_eq!(s1[0].len(), 25);
        assert_eq!(s1[1].len(), 2);
        assert_eq!(s1[2].len(), 2);

        let f2 = make(2, FixtureShape::SurfaceDome);
        let s2 = plan_symbol(&f2);
        assert_eq!(s2.len(), 9);
        assert_eq!(s2[0].len(), 25);
        for tick in &s2[1..] {
            assert_eq!(tick.len(), 2);
        }

        let f3 = make(3, FixtureShape::Sconce);
        let s3 = plan_symbol(&f3);
        assert_eq!(s3.len(), 1);
        assert_eq!(s3[0].len(), 14);

        let f4 = make(4, FixtureShape::FloorLamp);
        let s4 = plan_symbol(&f4);
        assert_eq!(s4.len(), 2);
        for ring in &s4 {
            assert_eq!(ring.len(), 25);
        }

        for f in [f0, f1, f2, f3, f4] {
            assert!(!plan_symbol(&f).is_empty());
        }
    }

    #[test]
    fn plan_symbol_rings_are_closed_and_sized() {
        // RecessedCan: two closed 25-point circles, outer peak at +r from centre.
        let f = make(0, FixtureShape::RecessedCan);
        let r = crate::light::housing_diameter(&f) / 2.0;
        for ring in &plan_symbol(&f) {
            assert!(is_closed(ring));
            assert!(all_finite(ring));
        }
        assert!((plan_symbol(&f)[0][0].x - (f.position.x + r)).abs() < 1e-6);

        // Pendant: closed circle + two 2-point diagonal lines at 45/135 degrees.
        let fp = make(1, FixtureShape::Pendant);
        let pp = plan_symbol(&fp);
        assert!(is_closed(&pp[0]));
        assert!(all_finite(&pp[0]));
        assert!(all_finite(&pp[1]) && all_finite(&pp[2]));
        let c = fp.position;
        let u45 = unit(45.0);
        let u135 = unit(135.0);
        for (i, polyline) in pp[1..].iter().enumerate() {
            let u = if i == 0 { u45 } else { u135 };
            assert!((polyline[0].x - (c.x - u.x * r)).abs() < 1e-6);
            assert!((polyline[0].y - (c.y - u.y * r)).abs() < 1e-6);
            assert!((polyline[1].x - (c.x + u.x * r)).abs() < 1e-6);
            assert!((polyline[1].y - (c.y + u.y * r)).abs() < 1e-6);
        }

        // SurfaceDome: closed 25-point circle + 8 two-point radial ticks.
        let fs = make(2, FixtureShape::SurfaceDome);
        for ring in &plan_symbol(&fs) {
            assert!(all_finite(ring));
            if ring.len() != 2 {
                assert!(is_closed(ring));
            }
        }

        // FloorLamp: two closed 25-point circles.
        let ff = make(4, FixtureShape::FloorLamp);
        for ring in &plan_symbol(&ff) {
            assert!(is_closed(ring));
            assert!(all_finite(ring));
        }
    }

    #[test]
    fn sconce_symbol_faces_its_rotation() {
        let mut f = make(10, FixtureShape::Sconce);
        f.rotation = 0.0;
        let sc = plan_symbol(&f);
        assert_eq!(sc.len(), 1);
        let ring = &sc[0];
        assert_eq!(ring.len(), 14);
        assert!(all_finite(ring));
        // The arc should peak at +X (facing the fixture rotation of 0 degrees).
        assert!((ring[6].x - (f.position.x + crate::light::housing_diameter(&f) / 2.0)).abs() < 1e-6);
        // The chord endpoints are at -90 and +90 degrees (vertical, at x = centre).
        assert!((ring[0].x - f.position.x).abs() < 1e-6);
        assert!((ring[13].x - f.position.x).abs() < 1e-6);
    }

    #[test]
    fn plan_symbol_of_a_non_finite_fixture_is_empty() {
        let f = LightFixture::new(cadcraft_doc::ArchId(0), "pot-light", Vec2::new(f64::NAN, 3.0));
        assert!(plan_symbol(&f).is_empty());
        let f = LightFixture::new(cadcraft_doc::ArchId(1), "pot-light", Vec2::new(5.0, f64::INFINITY));
        assert!(plan_symbol(&f).is_empty());
    }

    #[test]
    fn sconce_symbol_at_various_rotations() {
        for rot in [0.0, 90.0, 180.0, 270.0] {
            let mut f = make(20, FixtureShape::Sconce);
            f.rotation = rot;
            let sc = plan_symbol(&f);
            assert_eq!(sc.len(), 1);
            let ring = &sc[0];
            assert_eq!(ring.len(), 14);
            assert!(is_closed(ring));
            assert!(all_finite(ring));
            // The arc should peak in the direction of rotation
            let r = crate::light::housing_diameter(&f) / 2.0;
            let u = unit(rot);
            let expected_x = f.position.x + u.x * r;
            let expected_y = f.position.y + u.y * r;
            assert!((ring[6].x - expected_x).abs() < 1e-6);
            assert!((ring[6].y - expected_y).abs() < 1e-6);
        }
    }

    #[test]
    fn plan_symbol_with_huge_position() {
        let mut f = make(30, FixtureShape::RecessedCan);
        f.position = Vec2::new(1e10, 1e10);
        let s = plan_symbol(&f);
        assert_eq!(s.len(), 2);
        for ring in &s {
            assert!(all_finite(ring));
        }
        // The first point of the outer circle is at (c.x + r, c.y)
        let r = crate::light::housing_diameter(&f) / 2.0;
        assert!((s[0][0].x - (1e10 + r)).abs() < 1e-6);
        assert!((s[0][0].y - 1e10).abs() < 1e-6);
    }

    #[test]
    fn all_shapes_produce_finite_non_empty_points() {
        let shapes = [FixtureShape::RecessedCan, FixtureShape::Pendant, FixtureShape::SurfaceDome, FixtureShape::Sconce, FixtureShape::FloorLamp];
        for (i, shape) in shapes.iter().enumerate() {
            let f = make(100 + i as u32, *shape);
            let s = plan_symbol(&f);
            assert!(!s.is_empty(), "shape {:?} produced no symbol", shape);
            for ring in &s {
                assert!(!ring.is_empty(), "shape {:?} produced empty ring", shape);
                assert!(all_finite(ring), "shape {:?} produced non-finite point", shape);
            }
        }
    }

    #[test]
    fn pendant_diagonal_lines_are_correct() {
        let f = make(40, FixtureShape::Pendant);
        let s = plan_symbol(&f);
        assert_eq!(s.len(), 3);
        let r = crate::light::housing_diameter(&f) / 2.0;
        let c = f.position;
        // Line 1: 45 degrees
        let u45 = unit(45.0);
        assert!((s[1][0].x - (c.x - u45.x * r)).abs() < 1e-6);
        assert!((s[1][0].y - (c.y - u45.y * r)).abs() < 1e-6);
        assert!((s[1][1].x - (c.x + u45.x * r)).abs() < 1e-6);
        assert!((s[1][1].y - (c.y + u45.y * r)).abs() < 1e-6);
        // Line 2: 135 degrees
        let u135 = unit(135.0);
        assert!((s[2][0].x - (c.x - u135.x * r)).abs() < 1e-6);
        assert!((s[2][0].y - (c.y - u135.y * r)).abs() < 1e-6);
        assert!((s[2][1].x - (c.x + u135.x * r)).abs() < 1e-6);
        assert!((s[2][1].y - (c.y + u135.y * r)).abs() < 1e-6);
    }

    #[test]
    fn surface_dome_ticks_at_correct_angles() {
        let f = make(50, FixtureShape::SurfaceDome);
        let s = plan_symbol(&f);
        assert_eq!(s.len(), 9);
        let r = crate::light::housing_diameter(&f) / 2.0;
        let c = f.position;
        // Check each tick is at the correct angle
        for k in 0..8 {
            let u = unit(k as f64 * 45.0);
            let tick = &s[k + 1];
            assert_eq!(tick.len(), 2);
            // Inner point at r
            assert!((tick[0].x - (c.x + u.x * r)).abs() < 1e-6);
            assert!((tick[0].y - (c.y + u.y * r)).abs() < 1e-6);
            // Outer point at r + 0.05
            assert!((tick[1].x - (c.x + u.x * (r + 0.05))).abs() < 1e-6);
            assert!((tick[1].y - (c.y + u.y * (r + 0.05))).abs() < 1e-6);
        }
    }

    #[test]
    fn panel_symbol_is_its_rectangle_and_diagonals() {
        // The catalogue panel (0.6 x 0.6) at rotation 0.
        let t = crate::light::find_type("LED panel 600").unwrap();
        let mut f = crate::light::fixture_from_type(cadcraft_doc::ArchId(0), &t, Vec2::new(5.0, 3.0));
        let s = plan_symbol(&f);
        assert_eq!(s.len(), 3);
        assert_eq!((s[0].len(), s[1].len(), s[2].len()), (5, 2, 2));
        assert!(is_closed(&s[0]));
        for line in &s {
            assert!(all_finite(line));
        }
        let near = |a: Vec2, x: f64, y: f64| (a.x - x).abs() < 1e-9 && (a.y - y).abs() < 1e-9;
        assert!(near(s[0][0], 4.7, 2.7) && near(s[0][1], 5.3, 2.7) && near(s[0][2], 5.3, 3.3) && near(s[0][3], 4.7, 3.3));
        // The diagonals join opposite corners.
        assert_eq!((s[1][0], s[1][1]), (s[0][0], s[0][2]));
        assert_eq!((s[2][0], s[2][1]), (s[0][1], s[0][3]));

        // 90 degrees CCW turns the corners about the centre: (+0.3, -0.3) -> (+0.3, +0.3), ...
        f.rotation = 90.0;
        let s = plan_symbol(&f);
        assert!(near(s[0][0], 5.3, 2.7) && near(s[0][1], 5.3, 3.3) && near(s[0][2], 4.7, 3.3) && near(s[0][3], 4.7, 2.7));

        // A 45 degree rotation puts the corners on the axes, 0.3 * sqrt(2) from the centre.
        f.rotation = 45.0;
        let s = plan_symbol(&f);
        let d = 0.3 * std::f64::consts::SQRT_2;
        assert!(near(s[0][0], 5.0, 3.0 - d) && near(s[0][1], 5.0 + d, 3.0) && near(s[0][2], 5.0, 3.0 + d) && near(s[0][3], 5.0 - d, 3.0));

        // The width runs along the rotation, the length across it (1.2 x 0.4 at 90 degrees).
        f.rotation = 90.0;
        f.width = 1.2;
        f.length = 0.4;
        let s = plan_symbol(&f);
        assert!(near(s[0][0], 5.2, 2.4) && near(s[0][1], 5.2, 3.6) && near(s[0][2], 4.8, 3.6) && near(s[0][3], 4.8, 2.4));

        // A panel stored without a size draws the catalogue's 0.6 x 0.6.
        f.rotation = 0.0;
        f.width = 0.0;
        f.length = 0.0;
        let s = plan_symbol(&f);
        assert!(near(s[0][0], 4.7, 2.7) && near(s[0][2], 5.3, 3.3));

        // A non-finite position gives no symbol.
        f.position = Vec2::new(f64::NAN, 3.0);
        assert!(plan_symbol(&f).is_empty());
    }

    #[test]
    fn panel_symbol_with_huge_dimensions() {
        let t = crate::light::find_type("LED panel 600").unwrap();
        let mut f = crate::light::fixture_from_type(cadcraft_doc::ArchId(0), &t, Vec2::new(5.0, 3.0));
        f.width = 4.0;
        f.length = 4.0;
        let s = plan_symbol(&f);
        assert_eq!(s.len(), 3);
        let near = |a: Vec2, x: f64, y: f64| (a.x - x).abs() < 1e-9 && (a.y - y).abs() < 1e-9;
        assert!(near(s[0][0], 3.0, 1.0));
        assert!(near(s[0][1], 7.0, 1.0));
        assert!(near(s[0][2], 7.0, 5.0));
        assert!(near(s[0][3], 3.0, 5.0));
    }

    #[test]
    fn panel_symbol_with_non_finite_dimensions_defaults_to_catalogue() {
        let t = crate::light::find_type("LED panel 600").unwrap();
        let mut f = crate::light::fixture_from_type(cadcraft_doc::ArchId(0), &t, Vec2::new(5.0, 3.0));
        f.width = f64::NAN;
        f.length = f64::INFINITY;
        let s = plan_symbol(&f);
        assert_eq!(s.len(), 3);
        let near = |a: Vec2, x: f64, y: f64| (a.x - x).abs() < 1e-9 && (a.y - y).abs() < 1e-9;
        assert!(near(s[0][0], 4.7, 2.7));
        assert!(near(s[0][2], 5.3, 3.3));
    }

    #[test]
    fn panel_symbol_at_180_degree_rotation() {
        let t = crate::light::find_type("LED panel 600").unwrap();
        let mut f = crate::light::fixture_from_type(cadcraft_doc::ArchId(0), &t, Vec2::new(5.0, 3.0));
        f.rotation = 180.0;
        let s = plan_symbol(&f);
        assert_eq!(s.len(), 3);
        let near = |a: Vec2, x: f64, y: f64| (a.x - x).abs() < 1e-9 && (a.y - y).abs() < 1e-9;
        assert!(near(s[0][0], 5.3, 3.3));
        assert!(near(s[0][1], 4.7, 3.3));
        assert!(near(s[0][2], 4.7, 2.7));
        assert!(near(s[0][3], 5.3, 2.7));
    }

    /// A path no legal command could have stored (a segment far past [`crate::light::MAX_STRIP_LENGTH`])
    /// still draws its path and no ticks: the tick count of a very long segment is capped, so the
    /// symbol is quick and finite rather than a loop bound past memory.
    #[test]
    fn strip_symbol_caps_its_ticks_on_a_segment_past_the_legal_length() {
        let mut f = make(0, FixtureShape::Strip);
        f.facing = StripFacing::Out;
        f.path = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0e6, 0.0)];
        let symbol = plan_symbol(&f);
        assert_eq!(symbol.len(), 1, "the path and nothing else");
        assert_eq!(symbol[0], f.path);
        assert!(all_finite(&symbol[0]));
        // A legal segment on the same fixture still ticks.
        f.path = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0)];
        assert_eq!(plan_symbol(&f).len(), 4, "the path and three ticks");
    }

    /// A zero-length segment carries no tick, and a closed ring's ticks run on the emitting (right)
    /// side of every side that has one. Heading +x the right side is −y, so a tick lies under its
    /// segment; every point stays finite.
    #[test]
    fn strip_symbol_skips_a_zero_length_segment_and_ticks_every_side_of_a_closed_ring() {
        let mut f = make(0, FixtureShape::Strip);
        f.facing = StripFacing::Out;
        // The first segment is a point, so only the 2 m one gets ticks: 0.3, 0.6, … m along it.
        f.path = vec![Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0)];
        let flat = plan_symbol(&f);
        assert_eq!(flat.len(), 1 + 6, "the path and its ticks");
        for tick in &flat[1..] {
            assert_eq!(tick.len(), 2);
            assert!(all_finite(tick));
            assert!(tick[0].y.abs() < 1e-12 && tick[1].y < tick[0].y, "{tick:?}");
            assert!(tick[0].x > 0.0 && tick[0].x < 2.0, "{tick:?}");
        }
        // A closed 2 m, 2 m and 2.83 m ring: 6 + 6 + 9 ticks, one path, every point finite.
        f.path = vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(2.0, 2.0)];
        f.closed = true;
        let ring = plan_symbol(&f);
        assert_eq!(ring.len(), 1 + 6 + 6 + 9);
        assert_eq!(ring[0].len(), 4);
        assert!(ring.iter().all(|polyline| all_finite(polyline)));
        // Facing down a ring draws only its path.
        f.facing = StripFacing::Down;
        assert_eq!(plan_symbol(&f), vec![vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(2.0, 2.0), Vec2::new(0.0, 0.0)]]);
    }
}
