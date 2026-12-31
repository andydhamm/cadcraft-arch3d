//! Solids for timber and trim with texture coordinates in metres that run with the piece, so the
//! grain follows a post up, a beam along and an arch round.
//!
//! u is the way of the grain and v across it. Every function adds one closed solid, or nothing for
//! numbers that make none.

use cadcraft_geom::Vec2;

use crate::mesh::{Mesh, triangulate_simple};
use crate::solid::Frame;

/// Neighbouring faces turned less than this are shaded as one bent surface (cosine).
const SMOOTH: f64 = 0.9;

/// Which way u runs on a strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Grain {
    /// Straight on from one end of the piece to the other, as in a brace sawn out of one board.
    Chord,
    /// Along the strip, round its bends.
    #[default]
    Along,
    /// Along the frame's u axis: a piece sawn from a straight board.
    Straight,
}

fn push_tri(mesh: &mut Mesh, tri: [u32; 3]) {
    let [a, b, c] = tri;
    if a != b && b != c && a != c {
        mesh.indices.extend(tri);
    }
}

fn finite(points: &[Vec2]) -> bool {
    points.iter().all(|p| p.is_finite() && p.x.abs() < 1e7 && p.y.abs() < 1e7)
}

/// Unit normals (in the frame's u, v plane) at both ends of each segment of `line`, to the right of
/// travel: shared across a soft bend, each segment's own at a sharp one.
fn line_normals(line: &[Vec2]) -> Vec<[Vec2; 2]> {
    let own: Vec<Vec2> = line.windows(2).map(|w| (w[1] - w[0]).normalized()).map(|d| Vec2::new(d.y, -d.x)).collect();
    let meet = |a: Vec2, b: Option<&Vec2>| match b {
        Some(b) if a.dot(*b) > SMOOTH => (a + *b).normalized(),
        _ => a,
    };
    let before = |i: usize| i.checked_sub(1).and_then(|i| own.get(i));
    own.iter().enumerate().map(|(i, n)| [meet(*n, before(i)), meet(*n, own.get(i + 1))]).collect()
}

/// Append the solid between the lines `lower` and `upper` (points in pairs, in the frame's u, v
/// plane, along the piece), across `t0`..`t1` of the frame.
pub(crate) fn push_strip(mesh: &mut Mesh, lower: &[Vec2], upper: &[Vec2], (t0, t1): (f64, f64), frame: &Frame, grain: Grain) {
    let n = lower.len();
    if n < 2 || upper.len() != n || n > 4096 || !finite(lower) || !finite(upper) || !(t1 - t0 > 1e-9) || !t0.is_finite() || !t1.is_finite() {
        return;
    }
    let outline = lower.iter().chain(upper.iter().rev());
    let area: f64 = outline.clone().zip(outline.cycle().skip(1)).map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f64>() / 2.0;
    if !(area.abs() > 1e-10) {
        return;
    }
    let (lower, upper) = if area > 0.0 { (lower, upper) } else { (upper, lower) };
    // The way along the piece, at the middle of each pair.
    let mut way = vec![0.0; n];
    for i in 1..n {
        let mid = |k: usize| lower[k].lerp(upper[k], 0.5);
        way[i] = way[i - 1] + mid(i).dist(mid(i - 1));
    }
    let chord = (lower[n - 1].lerp(upper[n - 1], 0.5) - lower[0].lerp(upper[0], 0.5)).normalized();
    let left = frame.left();
    let side = [left.x as f32, left.y as f32, 0.0];
    let mut put = |mesh: &mut Mesh, p: Vec2, t: f64, normal: [f32; 3], uv: [f64; 2]| {
        mesh.positions.push(frame.world(p.x, t, p.y));
        mesh.normals.push(normal);
        mesh.uvs.push(uv.map(|v| v as f32));
    };
    // The two faces across the frame.
    for (t, normal, out) in [(t0, side.map(|v| -v), true), (t1, side, false)] {
        let base = mesh.positions.len() as u32;
        for (i, (l, u)) in lower.iter().zip(upper).enumerate() {
            let uv = |p: &Vec2, across: f64| match grain {
                Grain::Along => [way[i], across],
                Grain::Chord => [p.dot(chord), chord.cross(*p)],
                Grain::Straight => [p.x, p.y],
            };
            put(mesh, *l, t, normal, uv(l, 0.0));
            put(mesh, *u, t, normal, uv(u, l.dist(*u)));
        }
        for i in 0..n as u32 - 1 {
            let (l0, u0, l1, u1) = (base + 2 * i, base + 2 * i + 1, base + 2 * i + 2, base + 2 * i + 3);
            for [a, b, c] in [[l0, l1, u1], [l0, u1, u0]] {
                push_tri(mesh, if out { [a, b, c] } else { [a, c, b] });
            }
        }
    }
    let world = |v: Vec2| [(frame.dir.x * v.x) as f32, (frame.dir.y * v.x) as f32, v.y as f32];
    let mut quad = |mesh: &mut Mesh, ends: [Vec2; 2], normals: [Vec2; 2], uvs: [[f64; 2]; 4]| {
        if ends[0].dist(ends[1]) < 1e-9 {
            return;
        }
        let s = mesh.positions.len() as u32;
        let corners = [(0, t0), (1, t0), (1, t1), (0, t1)];
        for ((k, t), uv) in corners.into_iter().zip(uvs) {
            put(mesh, ends[k], t, world(normals[k]), uv);
        }
        push_tri(mesh, [s, s + 2, s + 1]);
        push_tri(mesh, [s, s + 3, s + 2]);
    };
    let along = |mesh: &mut Mesh, quad: &mut dyn FnMut(&mut Mesh, [Vec2; 2], [Vec2; 2], [[f64; 2]; 4]), line: Vec<Vec2>, at: Vec<f64>| {
        for ((p, w), normals) in line.windows(2).zip(at.windows(2)).zip(line_normals(&line)) {
            quad(mesh, [p[0], p[1]], normals, [[w[0], t0], [w[1], t0], [w[1], t1], [w[0], t1]]);
        }
    };
    // Each edge is measured along itself: round a bend the outer one is longer.
    let measured = |line: &[Vec2]| {
        let mut at = vec![0.0; line.len()];
        (1..line.len()).for_each(|i| at[i] = at[i - 1] + line[i].dist(line[i - 1]));
        at
    };
    let back = |at: Vec<f64>| at.into_iter().rev().collect();
    along(mesh, &mut quad, lower.to_vec(), measured(lower));
    along(mesh, &mut quad, upper.iter().rev().copied().collect(), back(measured(upper)));
    // The two ends of the piece.
    for (a, b) in [(lower[n - 1], upper[n - 1]), (upper[0], lower[0])] {
        let d = (b - a).normalized();
        let len = a.dist(b);
        quad(mesh, [a, b], [Vec2::new(d.y, -d.x); 2], [[t0, 0.0], [t0, len], [t1, len], [t1, 0.0]]);
    }
}

/// Append the solid through `stack`: plan rings (counter-clockwise, all of one length) at rising
/// heights. `round` shades the sides as one bent surface; `upright` runs the grain up, else it runs
/// round (the courses of a masonry pier lie level).
pub(crate) fn push_stack(mesh: &mut Mesh, stack: &[(Vec<Vec2>, f64)], round: bool, upright: bool) {
    let Some((first, _)) = stack.first() else { return };
    let n = first.len();
    let good = |(ring, z): &(Vec<Vec2>, f64)| ring.len() == n && finite(ring) && z.is_finite() && z.abs() < 1e7;
    if n < 3 || stack.len() < 2 || !stack.iter().all(good) || stack.windows(2).any(|w| w[1].1 < w[0].1) {
        return;
    }
    if !stack.last().is_some_and(|(_, z)| *z - stack[0].1 > 1e-9) {
        return;
    }
    let centre = |ring: &[Vec2]| ring.iter().fold(Vec2::ZERO, |s, p| s + *p) / n as f64;
    let uv = |across: f64, up: f64| if upright { [up as f32, across as f32] } else { [across as f32, up as f32] };
    // How far round the ring each side starts, on the widest ring.
    let girth = |ring: &[Vec2]| ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.dist(*b)).collect::<Vec<_>>();
    let widest = stack.iter().map(|(r, _)| girth(r)).max_by(|a, b| a.iter().sum::<f64>().total_cmp(&b.iter().sum::<f64>()));
    let mut from = vec![0.0; n + 1];
    for (i, len) in widest.iter().flatten().enumerate() {
        from[i + 1] = from[i] + len;
    }
    for w in stack.windows(2) {
        let ((low, z0), (high, z1)) = (&w[0], &w[1]);
        let (c0, c1) = (centre(low), centre(high));
        for i in 0..n {
            let j = (i + 1) % n;
            let (a0, b0, a1, b1) = (low[i], low[j], high[i], high[j]);
            if a0.dist(b0) < 1e-9 && a1.dist(b1) < 1e-9 {
                continue;
            }
            let flat = {
                let e = if a0.dist(b0) > a1.dist(b1) { b0 - a0 } else { b1 - a1 }.normalized();
                let out = Vec2::new(e.y, -e.x);
                let lean = (a1 - a0).dot(out);
                normal(out, z1 - z0, lean)
            };
            let bent = |p0: Vec2, p1: Vec2| {
                let out = if p0.dist(c0) > 1e-9 { p0 - c0 } else { p1 - c1 }.normalized();
                normal(out, z1 - z0, p1.dist(c1) - p0.dist(c0))
            };
            let (na, nb) = if round { (bent(a0, a1), bent(b0, b1)) } else { (flat, flat) };
            let mid = |e0: Vec2, e1: Vec2, p: Vec2| (p - e0.lerp(e1, 0.5)).dot((e1 - e0).normalized()) + (from[i] + from[i + 1]) / 2.0;
            let base = mesh.positions.len() as u32;
            for (p, z, normal, across) in
                [(a0, z0, na, mid(a0, b0, a0)), (b0, z0, nb, mid(a0, b0, b0)), (b1, z1, nb, mid(a1, b1, b1)), (a1, z1, na, mid(a1, b1, a1))]
            {
                mesh.positions.push([p.x as f32, p.y as f32, *z as f32]);
                mesh.normals.push(normal);
                mesh.uvs.push(uv(across, *z));
            }
            push_tri(mesh, [base, base + 1, base + 2]);
            push_tri(mesh, [base, base + 2, base + 3]);
        }
    }
    let ends = [(stack.first(), -1.0f32), (stack.last(), 1.0)];
    for ((ring, z), up) in ends.into_iter().filter_map(|(s, up)| s.map(|s| (s, up))) {
        let base = mesh.positions.len() as u32;
        let c = centre(ring);
        for p in ring {
            mesh.positions.push([p.x as f32, p.y as f32, *z as f32]);
            mesh.normals.push([0.0, 0.0, up]);
            mesh.uvs.push([(p.x - c.x) as f32, (p.y - c.y) as f32]);
        }
        for [a, b, c] in triangulate_simple(ring) {
            push_tri(mesh, if up > 0.0 { [base + a, base + b, base + c] } else { [base + a, base + c, base + b] });
        }
    }
}

/// The normal of a side facing `out` in plan that rises `rise` while moving `lean` outwards.
fn normal(out: Vec2, rise: f64, lean: f64) -> [f32; 3] {
    let len = rise.hypot(lean);
    if !(len > 1e-12) {
        return [out.x as f32, out.y as f32, 0.0];
    }
    [(out.x * rise / len) as f32, (out.y * rise / len) as f32, (-lean / len) as f32]
}

/// Texture coordinates in metres for a straight piece along the unit vector `axis`: u along it, v
/// across it on each face, down from u as in a picture, and the end faces as they lie.
pub(crate) fn along_axis(mesh: &mut Mesh, axis: [f64; 3]) {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    for ((p, n), uv) in mesh.positions.iter().zip(&mesh.normals).zip(mesh.uvs.iter_mut()) {
        let (p, n) = (p.map(f64::from), n.map(f64::from));
        let end = dot(n, axis).abs() > 0.9;
        // On an end face any two directions across the piece do.
        let way = if end { if axis[2].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] } } else { axis };
        // On a slanting face, along the slant.
        let lean = dot(way, n);
        let mut u = [0, 1, 2].map(|k| way[k] - lean * n[k]);
        let long = dot(u, u).sqrt().max(1e-9);
        let mut u = u.map(|c| c / long);
        let mut v = [u[1] * n[2] - u[2] * n[1], u[2] * n[0] - u[0] * n[2], u[0] * n[1] - u[1] * n[0]];
        // v runs down the face: turn the pair over where it runs up, and on
        // a vertical end face whose long way came out straight up, run u
        // across the face and v down it.
        if v[2] > 0.0 {
            u = [-u[0], -u[1], -u[2]];
            v = [-v[0], -v[1], -v[2]];
        }
        if n[2].abs() < 0.7 && u[2].abs() > 0.9 && v[2].abs() < 0.9 {
            std::mem::swap(&mut u, &mut v);
            v = [-v[0], -v[1], -v[2]];
        }
        *uv = [dot(p, u) as f32, dot(p, v) as f32];
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use cadcraft_doc::ArchId;

    /// The volume inside a closed mesh: above zero when its faces look outwards.
    pub(crate) fn volume(m: &Mesh) -> f64 {
        let p = |i: u32| m.positions[i as usize].map(f64::from);
        let det = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
            a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
        };
        m.indices.chunks(3).map(|t| det(p(t[0]), p(t[1]), p(t[2]))).sum::<f64>() / 6.0
    }

    /// Whether every triangle faces the way its vertices' normals do.
    pub(crate) fn normals_agree(m: &Mesh) -> bool {
        m.indices.chunks(3).all(|t| {
            let p = |k: usize| m.positions[t[k] as usize].map(f64::from);
            let (a, b, c) = (p(0), p(1), p(2));
            let (e, f) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let n = [e[1] * f[2] - e[2] * f[1], e[2] * f[0] - e[0] * f[2], e[0] * f[1] - e[1] * f[0]];
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            len < 1e-9 || t.iter().all(|i| m.normals[*i as usize].iter().zip(n).map(|(a, b)| f64::from(*a) * b / len).sum::<f64>() > 0.8)
        })
    }

    fn ring(half: f64) -> Vec<Vec2> {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| Vec2::new(x * half, y * half)).to_vec()
    }

    #[test]
    fn a_strip_is_closed_and_its_grain_runs_round_the_bend() {
        let frame = Frame::new(Vec2::new(1.0, 2.0), Vec2::new(0.0, 1.0), 0.5).expect("a frame");
        let turn = |r: f64| (0..=40).map(|i| Vec2::polar(Vec2::ZERO, r, std::f64::consts::PI * (1.0 - f64::from(i) / 40.0))).collect::<Vec<_>>();
        let (inner, outer) = (turn(1.0), turn(1.2));
        let mut m = Mesh::new("t", ArchId(0));
        push_strip(&mut m, &inner, &outer, (-0.1, 0.1), &frame, Grain::Along);
        assert!(m.is_manifold() && normals_agree(&m));
        let half_ring = std::f64::consts::PI / 2.0 * (1.44 - 1.0) * 0.2;
        assert!((volume(&m) - half_ring).abs() < 1e-3, "{} {half_ring}", volume(&m));
        let longest = m.uvs.iter().fold(0.0f32, |a, uv| a.max(uv[0]));
        assert!((f64::from(longest) - std::f64::consts::PI * 1.2).abs() < 5e-3, "metres along the outer edge: {longest}");
        let side = m
            .uvs
            .iter()
            .zip(&m.normals)
            .filter(|(_, n)| (f64::from(n[0]) * frame.left().x + f64::from(n[1]) * frame.left().y).abs() > 0.999)
            .fold(0.0f32, |a, (uv, _)| a.max(uv[0]));
        assert!((f64::from(side) - std::f64::consts::PI * 1.1).abs() < 5e-3, "metres along the middle on the arch's face: {side}");
        // The lines the other way round make the same solid.
        let mut swapped = Mesh::new("t", ArchId(0));
        push_strip(&mut swapped, &outer, &inner, (-0.1, 0.1), &frame, Grain::Straight);
        assert!(swapped.is_manifold() && normals_agree(&swapped) && (volume(&swapped) - volume(&m)).abs() < 1e-6);
    }

    #[test]
    fn a_stack_is_closed_and_faces_out_at_every_step() {
        let stack = [(ring(0.3), 0.0), (ring(0.3), 0.2), (ring(0.2), 0.2), (ring(0.1), 1.2)];
        for (round, upright) in [(false, true), (true, false)] {
            let mut m = Mesh::new("t", ArchId(0));
            push_stack(&mut m, &stack, round, upright);
            assert!(m.is_manifold());
            let frustum = (0.16 + 0.04 + 0.08) / 3.0;
            assert!((volume(&m) - (0.36 * 0.2 + frustum)).abs() < 1e-6, "{}", volume(&m));
            assert!(round || normals_agree(&m));
            // The grain axis covers the height of the piece.
            let k = usize::from(!upright);
            assert!(m.uvs.iter().any(|uv| (uv[k] - 1.2).abs() < 1e-6));
        }
    }

    #[test]
    fn hostile_numbers_add_nothing() {
        let frame = Frame::new(Vec2::ZERO, Vec2::X, 0.0).expect("a frame");
        let mut m = Mesh::new("t", ArchId(0));
        let line = |y: f64| vec![Vec2::new(0.0, y), Vec2::new(1.0, y)];
        push_strip(&mut m, &line(f64::NAN), &line(1.0), (0.0, 1.0), &frame, Grain::Along);
        push_strip(&mut m, &line(0.0), &line(1.0), (1.0, 0.0), &frame, Grain::Along);
        push_strip(&mut m, &line(0.0), &line(0.0), (0.0, 1.0), &frame, Grain::Along);
        push_strip(&mut m, &line(0.0)[..1], &line(1.0)[..1], (0.0, 1.0), &frame, Grain::Along);
        push_stack(&mut m, &[], false, true);
        push_stack(&mut m, &[(ring(0.1), 0.0), (ring(0.1), f64::INFINITY)], false, true);
        push_stack(&mut m, &[(ring(0.1), 1.0), (ring(0.1), 0.0)], false, true);
        assert!(m.positions.is_empty() && m.indices.is_empty());
    }
}
