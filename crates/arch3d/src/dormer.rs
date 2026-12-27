//! Dormers and skylights in 3D, from what [`cadcraft_arch::dormer`] works out: side walls, a front wall
//! with its window, and one closed roof over them.

use cadcraft_arch::dormer::{Built, Frame, Front, Linear, Piece};
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::DormerKind;
use cadcraft_geom::Vec2;

use crate::exits::{Exit, PAST};
use crate::mesh::{Mesh, triangulate_simple, triangulate_with_holes};
use crate::planar::PlaneZ;
use crate::roof_skin::{DORMER_ROOF, DORMER_WALL, Skin};
use crate::roof_solid::merged;
use crate::solid::{self, push_profile};

/// Width and depth of the window's frame, and how far it stands in from the wall's outer face (metres).
const FRAME: (f64, f64, f64) = (0.05, 0.07, 0.03);
/// A window wider than this gets a post every so far (metres).
const LIGHT: f64 = 1.0;

/// Everything a dormer's meshes are made from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DormerIn {
    pub built: Built,
    /// The covering of the main roof, and of the outside of the wall below.
    pub roof: Skin,
    pub wall: Skin,
    /// The elevation of its level.
    pub level: f64,
}

impl DormerIn {
    pub(crate) fn new(model: &ArchModel, built: &Built) -> DormerIn {
        DormerIn {
            built: built.clone(),
            roof: model.roof(built.roof).map(|r| Skin::of_roof(model, r)).unwrap_or_default(),
            wall: Skin::of_wall(model, built.eave_wall),
            level: model.dormer(built.id).map_or(0.0, |d| crate::level_for(model, d.level).elevation),
        }
    }
}

/// `z` of the dormer's frame over the plan.
pub(crate) fn plane_of(frame: &Frame, z: &Linear) -> PlaneZ {
    let g = frame.along * z.a + frame.up * z.b;
    PlaneZ::new(g.x, g.y, z.c - g.dot(frame.origin))
}

/// `pieces` as rings and planes over the plan.
fn over_plan(frame: &Frame, pieces: &[Piece]) -> Vec<(Vec<Vec2>, PlaneZ, PlaneZ)> {
    let ring = |r: &[Vec2]| r.iter().map(|p| frame.world(*p)).collect();
    pieces.iter().map(|p| (ring(&p.ring), plane_of(frame, &p.under), plane_of(frame, &p.top))).collect()
}

pub(crate) fn dormer_meshes(i: &DormerIn) -> Vec<Mesh> {
    let b = &i.built;
    let mut out: Vec<Mesh> = Vec::new();
    if b.kind == DormerKind::Skylight {
        out.extend(merged(&over_plan(&b.frame, &b.curb), "window-frame-dormer", b.id));
        let pane: Vec<Piece> = b.pane.iter().cloned().collect();
        out.extend(merged(&over_plan(&b.frame, &pane), "window-glass-dormer", b.id));
    } else {
        let lifted = |z: &Linear| Linear { c: z.c + b.lift, ..*z };
        let slabs: Vec<Piece> = b.facets.iter().map(|(ring, z)| Piece::new(ring.clone(), *z, lifted(z))).collect();
        out.extend(merged(&over_plan(&b.frame, &slabs), DORMER_ROOF, b.id).map(|m| i.roof.dress(m, DORMER_ROOF)));
        for left in [true, false] {
            let side: Vec<Piece> = b.cheeks.iter().filter(|c| c.ring.iter().any(|p| (p.x < 0.0) == left && p.x != 0.0)).cloned().collect();
            out.extend(merged(&over_plan(&b.frame, &side), DORMER_WALL, b.id).map(|m| i.wall.dress(m, DORMER_WALL)));
        }
        if let Some(f) = &b.front {
            out.extend(front_wall(b, f).map(|m| i.wall.dress(m, DORMER_WALL)));
            out.extend(f.window.iter().flat_map(|w| window(b, *w)));
        }
    }
    out.retain(|m| !m.indices.is_empty());
    for m in &mut out {
        m.level_elevation = i.level;
    }
    out
}

/// The front wall: its outline at the outer and at the inner face, joined point to point, with the
/// window's opening through both.
fn front_wall(b: &Built, f: &Front) -> Option<Mesh> {
    let hole: Vec<Vec<Vec2>> =
        f.window.iter().map(|[l, s, r, h]| vec![Vec2::new(*l, *s), Vec2::new(*l, *h), Vec2::new(*r, *h), Vec2::new(*r, *s)]).collect();
    let mut mesh = Mesh::new(DORMER_WALL, b.id);
    let up = [b.frame.up.x as f32, b.frame.up.y as f32, 0.0];
    let at = |p: Vec2, v: f64| {
        let q = b.frame.world(Vec2::new(p.x, v));
        [q.x as f32, q.y as f32, p.y as f32]
    };
    // The faces, the outer one seen from in front and the inner one from behind.
    for (ring, v, sign) in [(&f.outer, 0.0, -1.0f32), (&f.inner, b.wall_thickness, 1.0)] {
        let ring = cadcraft_arch::roof_shape::clean(ring.clone());
        let cut = if hole.is_empty() { None } else { Some(triangulate_with_holes(&ring, &hole)?) };
        let (ring, tris) = cut.unwrap_or_else(|| (ring.clone(), triangulate_simple(&ring)));
        let first = mesh.positions.len() as u32;
        for p in &ring {
            mesh.positions.push(at(*p, v));
            mesh.normals.push(up.map(|c| c * sign));
            mesh.uvs.push([p.x as f32, p.y as f32]);
        }
        for [i, j, k] in tris {
            let t = if sign < 0.0 { [i, j, k] } else { [i, k, j] };
            mesh.indices.extend(t.map(|n| first + n));
        }
    }
    // The edges between them, then the sides of the opening.
    let n = f.outer.len();
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, c) = (*f.outer.get(i)?, *f.outer.get(j)?);
        let (p, q) = (*f.inner.get(i)?, *f.inner.get(j)?);
        push_quad(&mut mesh, [at(a, 0.0), at(p, b.wall_thickness), at(q, b.wall_thickness), at(c, 0.0)]);
    }
    for ring in &hole {
        for (a, c) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            push_quad(&mut mesh, [at(*a, 0.0), at(*a, b.wall_thickness), at(*c, b.wall_thickness), at(*c, 0.0)]);
        }
    }
    Some(mesh)
}

/// The flat face through `q`, without the corners that are one.
fn push_quad(mesh: &mut Mesh, q: [[f32; 3]; 4]) {
    let mut corners: Vec<[f32; 3]> = Vec::with_capacity(4);
    let same = |a: &[f32; 3], b: &[f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
    for p in q {
        if !corners.last().is_some_and(|c| same(c, &p)) {
            corners.push(p);
        }
    }
    while corners.len() > 1 && corners.first().zip(corners.last()).is_some_and(|(a, b)| same(a, b)) {
        corners.pop();
    }
    let [a, b, c, ..] = corners.as_slice() else { return };
    let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let len = n.iter().map(|x| x * x).sum::<f32>().sqrt();
    if !(len > 0.0) {
        return;
    }
    let first = mesh.positions.len() as u32;
    for p in &corners {
        mesh.positions.push(*p);
        mesh.normals.push(n.map(|x| x / len));
        mesh.uvs.push([p[0] + p[1], p[2]]);
    }
    for k in 1..corners.len() as u32 - 1 {
        mesh.indices.extend([first, first + k, first + k + 1]);
    }
}

/// How far the glass of a dormer's window stands in from the wall's outer face, and half its thickness.
fn glass_at(b: &Built) -> (f64, f64) {
    let (_, depth, inset) = FRAME;
    (inset + depth.min(b.wall_thickness - inset).max(0.02) / 2.0, 0.01)
}

/// Where one looks out of a dormer's window or through a skylight ([`crate::exits`]).
pub(crate) fn exit(b: &Built) -> Option<Exit> {
    if let Some(pane) = &b.pane {
        let ends = |of: fn(&Vec2) -> f64| pane.ring.iter().map(of).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let ((u0, u1), (v0, v1)) = (ends(|p| p.x), ends(|p| p.y));
        let at = |u: f64, v: f64| {
            let p = b.frame.world(Vec2::new(u, v));
            [p.x, p.y, pane.top.at(Vec2::new(u, v)) + PAST]
        };
        return Some(Exit::through(at(u0, v0), at(u1, v0), at(u0, v1)));
    }
    let [left, sill, right, head] = b.front.as_ref()?.window?;
    let (middle, half) = glass_at(b);
    let [a, c] = [left, right].map(|u| b.frame.world(Vec2::new(u, middle - half - PAST)));
    Some(Exit::through([a.x, a.y, sill], [c.x, c.y, sill], [a.x, a.y, head]))
}

/// The window's frame and glass in its opening.
fn window(b: &Built, [left, sill, right, head]: [f64; 4]) -> Vec<Mesh> {
    let Some(frame) = solid::Frame::new(b.frame.origin, b.frame.along, 0.0) else { return Vec::new() };
    let (w, depth, inset) = FRAME;
    let depth = depth.min(b.wall_thickness - inset).max(0.02);
    let rect = |l: f64, s: f64, r: f64, h: f64| [Vec2::new(l, s), Vec2::new(r, s), Vec2::new(r, h), Vec2::new(l, h)];
    let mut bars = Mesh::new("window-frame-dormer", b.id);
    let mut glass = Mesh::new("window-glass-dormer", b.id);
    let mut bar = |r: [Vec2; 4]| push_profile(&mut bars, &r, inset, inset + depth, &frame);
    bar(rect(left, sill, left + w, head));
    bar(rect(right - w, sill, right, head));
    let (middle, half) = glass_at(b);
    let lights = ((right - left) / LIGHT).ceil().clamp(1.0, 32.0);
    let step = (right - left - w) / lights;
    for i in 0..lights as usize {
        let l = left + w + step * i as f64;
        let r = l + step - w;
        bar(rect(l, sill, r, sill + w));
        bar(rect(l, head - w, r, head));
        if i > 0 {
            bar(rect(l - w, sill, l, head));
        }
        push_profile(&mut glass, &rect(l, sill + w, r, head - w), middle - half, middle + half, &frame);
    }
    vec![bars, glass]
}
