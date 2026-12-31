//! Dormers and skylights in 3D, from what [`cadcraft_arch::dormer`] works out: side walls, a front wall
//! with its window, and one closed roof over them.

use cadcraft_arch::dormer::{Built, Facet, Frame, Front, Linear, Piece};
use cadcraft_arch::roof_shape::shared;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{DormerKind, RoofPart};
use cadcraft_geom::Vec2;

use crate::exits::{Exit, PAST};
use crate::mesh::{Mesh, triangulate_simple, triangulate_with_holes};
use crate::planar::PlaneZ;
use crate::roof_board::{self, EdgeFinish, Kind, Lining, Slab};
use crate::roof_edge::{Edge, Side};
use crate::roof_skin::{DORMER_FASCIA, DORMER_RAKE, DORMER_ROOF, DORMER_SOFFIT, DORMER_WALL, Skin};
use crate::roof_solid::{self, Height, RoofBlock, merged};
use crate::solid::{self, push_profile};

/// Width and depth of the window's frame, and how far it stands in from the wall's outer face (metres).
const FRAME: (f64, f64, f64) = (0.05, 0.07, 0.03);
/// A window wider than this gets a post every so far (metres).
const LIGHT: f64 = 1.0;

/// Everything a dormer's meshes are made from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DormerIn {
    pub built: Built,
    /// The frame of its roof, when the house has one: shown in place of the roof.
    pub frame: Vec<cadcraft_arch::frame::Member>,
    /// The covering of the main roof, and of the outside of the wall below.
    pub roof: Skin,
    pub wall: Skin,
    /// The paint of its fascia, its rake boards and its soffit, where the main roof has them.
    pub boards: Option<[Skin; 2]>,
    pub soffit: Option<Skin>,
    /// The elevation of its level.
    pub level: f64,
}

impl DormerIn {
    pub(crate) fn new(model: &ArchModel, built: &Built, frame: Vec<cadcraft_arch::frame::Member>) -> DormerIn {
        let roof = model.roof(built.roof);
        let part = |r, part| Skin::of_part(model, r, part);
        DormerIn {
            boards: roof.filter(|r| r.fascia).map(|r| [part(r, RoofPart::Fascia), part(r, RoofPart::Rake)]),
            soffit: roof.filter(|r| r.soffit || r.trim.tails > 0.0).map(|r| part(r, RoofPart::Soffit)),
            built: built.clone(),
            frame,
            roof: roof.map(|r| Skin::of_roof(model, r)).unwrap_or_default(),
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
        if i.frame.is_empty() {
            out.extend(roof(i));
        } else {
            out.extend(crate::boards::frame_meshes(b.id, i.level, &i.frame));
        }
        // The cheeks and the end walls as one mesh: where a cheek meets an
        // end wall their faces lie in one plane, and as one mesh the joint
        // is smooth and draws no line down the cheek.
        let mut walls: Vec<Mesh> = Vec::new();
        if b.back.is_some() {
            // On a flat deck the cheek butts against the end wall's inner face:
            // the cheek's own front and back faces would stand inside the wall,
            // back to back with it. The cheek keeps only its outer and inner
            // faces, and the end wall's inner face is split where they meet,
            // so the walls are one closed shell.
            walls.extend(b.cheeks.iter().filter_map(|c| cheek_solid(b, c)));
            if let Some(f) = &b.front {
                walls.extend(flat_end_wall(b, f));
                out.extend(f.window.iter().flat_map(|w| window(b, *w)));
            }
            if let Some(f) = &b.back {
                walls.extend(flat_end_wall(b, f));
            }
        } else {
            for left in [true, false] {
                let side: Vec<Piece> = b.cheeks.iter().filter(|c| c.ring.iter().any(|p| (p.x < 0.0) == left && p.x != 0.0)).cloned().collect();
                walls.extend(merged(&over_plan(&b.frame, &side), DORMER_WALL, b.id));
            }
            if let Some(f) = &b.front {
                walls.extend(front_wall(b, f));
                out.extend(f.window.iter().flat_map(|w| window(b, *w)));
            }
            if let Some(f) = &b.back {
                walls.extend(front_wall(b, f));
            }
        }
        let mut walls = std::mem::take(&mut walls).into_iter();
        if let Some(mut all) = walls.next() {
            for m in walls {
                crate::boards::append(&mut all, m);
            }
            out.push(i.wall.dress(all, DORMER_WALL));
        }
    }
    out.retain(|m| !m.indices.is_empty());
    for m in &mut out {
        m.level_elevation = i.level;
    }
    out
}

/// The dormer's roof with its boards and its soffit; the plain slab where they find no room.
fn roof(i: &DormerIn) -> Vec<Mesh> {
    let b = &i.built;
    finished_roof(i).unwrap_or_else(|| {
        let lifted = |z: &Linear| Linear { c: z.c + b.lift, ..*z };
        let slabs = b.facets.iter().map(|f| Piece::new(f.ring.clone(), f.under, lifted(&f.under))).chain(b.tips.iter().cloned()).collect::<Vec<_>>();
        merged(&over_plan(&b.frame, &slabs), DORMER_ROOF, b.id).map(|m| i.roof.dress(m, DORMER_ROOF)).into_iter().collect()
    })
}

/// One size of board over all the facets, so that the board over the front has no step.
fn finished_roof(i: &DormerIn) -> Option<Vec<Mesh>> {
    roof_board::SCALES.into_iter().find_map(|scale| finished_at(i, scale))
}

fn finished_at(i: &DormerIn, scale: f64) -> Option<Vec<Mesh>> {
    let b = &i.built;
    // The boards end flush with the slab, so that none comes through the main roof where the two meet.
    let board = |s: &Side| i.boards.as_ref().map(|_| (if s.edge == Edge::Rake { Kind::Rake } else { Kind::Fascia }, 0.0));
    let lining = |_: &Side| if i.soffit.is_some() { Lining::Sloped } else { Lining::None };
    let finish = EdgeFinish::new(&board, &lining);
    let (mut slab, mut fascia, mut rake, mut soffit): (Vec<RoofBlock>, Vec<RoofBlock>, Vec<RoofBlock>, Vec<RoofBlock>) = Default::default();
    for (k, f) in b.facets.iter().enumerate() {
        let sides = facet_sides(b, k)?;
        let under = plane_of(&b.frame, &f.under);
        let thickness = b.lift / under.a.hypot(under.b).hypot(1.0);
        let made = roof_board::at_scale(&Slab::new(&sides, Height::Plane(under), thickness), &finish, scale)?;
        slab.extend(made.slab);
        soffit.extend(made.soffit.into_iter().flatten());
        for (kind, blocks) in made.boards {
            if kind == Kind::Rake { rake.extend(blocks) } else { fascia.extend(blocks) }
        }
    }
    slab.extend(over_plan(&b.frame, &b.tips).into_iter().map(|(ring, under, top)| RoofBlock::new(ring, Height::Plane(under), Height::Plane(top))));
    let mut out = vec![i.roof.dress(roof_solid::solid(&slab, DORMER_ROOF, b.id)?, DORMER_ROOF)];
    let mut add = |blocks: &[RoofBlock], skin: Option<&Skin>, name: &str| {
        out.extend(roof_solid::solid(blocks, name, b.id).zip(skin).map(|(m, skin)| skin.dress(m, name)));
    };
    let [level, sloping] = i.boards.as_ref().map_or([None, None], |[f, r]| [Some(f), Some(r)]);
    add(&fascia, level, DORMER_FASCIA);
    add(&rake, sloping, DORMER_RAKE);
    add(&soffit, i.soffit.as_ref(), DORMER_SOFFIT);
    Some(out)
}

/// The sides of facet `k` over the plan: closed where another facet goes on or the main roof is met.
fn facet_sides(b: &Built, k: usize) -> Option<Vec<Side>> {
    let Facet { ring, under: z } = b.facets.get(k)?;
    let ring = cadcraft_arch::poly::ensure_ccw(ring);
    // The walls stand at the front line, and so far from the middle.
    let half = b.front.as_ref().map_or(0.0, |f| f.outer.iter().map(|p| p.x.abs()).fold(0.0, f64::max));
    // The board over the front of a curved roof goes on over the crown, where it is level.
    let arched = matches!(b.kind, DormerKind::Arched | DormerKind::Eyebrow);
    let sides = ring.iter().zip(ring.iter().cycle().skip(1)).filter(|(p, q)| p.dist(**q) > 1e-6).map(|(p, q)| {
        let line = [*p, *q];
        let others = b.facets.iter().enumerate().filter(|(j, _)| *j != k);
        let met: f64 = others.flat_map(|(_, o)| shared(&line, &o.ring)).filter(|(r, s)| (*s - *r).dot(*q - *p) > 0.0).map(|(r, s)| r.dist(s)).sum();
        // It stands clear of the main roof where neither its underside nor its top meets that.
        let over = |c: Vec2| z.at(c) > b.main_at_local(c) + 1e-4 && z.at(c) + b.lift > b.main_top_at(c) + 1e-4;
        let clear = [p, q].iter().any(|c| over(**c));
        let (len, d) = (p.dist(*q), *q - *p);
        let edge = if met > len * 0.5 || !clear {
            Edge::Closed
        } else if (z.at(*p) - z.at(*q)).abs() < 0.05 * len && !(arched && d.y.abs() < 1e-6) {
            Edge::Eave
        } else {
            Edge::Rake
        };
        let room = if d.y.abs() < 1e-6 && p.y <= 1e-6 {
            Some(-p.y)
        } else if d.x.abs() < 1e-6 && half > 0.0 {
            Some(p.x.abs() - half)
        } else {
            None
        };
        Side { from: b.frame.world(*p), edge, room: room.filter(|r| *r >= -1e-3).map(|r| r.max(0.0)), floor: None }
    });
    Some(sides.collect())
}

/// One vertex of a wall, with its normal.
fn push_vertex(mesh: &mut Mesh, p: [f32; 3], normal: [f32; 3]) {
    mesh.positions.push(p);
    mesh.normals.push(normal);
    mesh.uvs.push([p[0] + p[1], p[2]]);
}

/// `ring` cut to where `side` is on or above zero, by Sutherland–Hodgman.
fn clip_ring(ring: &[Vec2], side: impl Fn(Vec2) -> f64) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::new();
    for (a, b) in ring.iter().copied().zip(ring.iter().copied().cycle().skip(1)) {
        let (da, db) = (side(a), side(b));
        if da >= 0.0 {
            out.push(a);
        }
        if (da < 0.0) != (db < 0.0) {
            out.push(a.lerp(b, da / (da - db)));
        }
    }
    out
}

/// An end wall: its outline at the outer and at the inner face, joined point to point, with the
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
    for (ring, v, sign) in [(&f.outer, f.outer_v, -1.0f32), (&f.inner, f.inner_v, 1.0)] {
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
        push_quad(&mut mesh, [at(a, f.outer_v), at(p, f.inner_v), at(q, f.inner_v), at(c, f.outer_v)]);
    }
    for ring in &hole {
        for (a, c) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            push_quad(&mut mesh, [at(*a, f.outer_v), at(*a, f.inner_v), at(*c, f.inner_v), at(*c, f.outer_v)]);
        }
    }
    Some(mesh)
}

/// The height of an end wall's outline at its base.
fn base_of(outline: &[Vec2]) -> f64 {
    outline.first().map_or(0.0, |p| p.y)
}

/// The top of an end wall's outline as a polyline in `u`, from the least to the greatest `u`.
fn top_polyline(outline: &[Vec2]) -> Vec<Vec2> {
    let mut top: Vec<Vec2> = outline.get(2..).unwrap_or(&[]).to_vec();
    top.sort_by(|a, b| a.x.total_cmp(&b.x));
    top
}

/// The height of `polyline` at `u`, interpolated along it.
fn at_u(polyline: &[Vec2], u: f64) -> f64 {
    let Some(first) = polyline.first() else { return 0.0 };
    if u <= first.x {
        return first.y;
    }
    for w in polyline.windows(2) {
        if u <= w[1].x + 1e-12 {
            if (w[1].x - w[0].x).abs() < 1e-12 {
                return w[1].y;
            }
            return w[0].y + (w[1].y - w[0].y) * (u - w[0].x) / (w[1].x - w[0].x);
        }
    }
    polyline.last().map_or(first.y, |p| p.y)
}

/// An end wall of a flat dormer, as part of the one shell round it: the outer face,
/// the inner face between the cheeks only, and the faces between them split at the
/// cheeks' inner faces, so that every face meets a cheek edge to edge. The parts
/// of the inner face behind the cheeks are left out: they stand inside the wall.
fn flat_end_wall(b: &Built, f: &Front) -> Option<Mesh> {
    let half = f.outer.iter().map(|p| p.x.abs()).fold(0.0, f64::max);
    let s = half - b.wall_thickness;
    let hole: Vec<Vec<Vec2>> =
        f.window.iter().map(|[l, s, r, h]| vec![Vec2::new(*l, *s), Vec2::new(*l, *h), Vec2::new(*r, *h), Vec2::new(*r, *s)]).collect();
    let mut mesh = Mesh::new(DORMER_WALL, b.id);
    let up = [b.frame.up.x as f32, b.frame.up.y as f32, 0.0];
    let at = |u: f64, z: f64, v: f64| {
        let q = b.frame.world(Vec2::new(u, v));
        [q.x as f32, q.y as f32, z as f32]
    };
    let mut face = |mesh: &mut Mesh, ring: &[Vec2], v: f64, sign: f32| {
        let ring = cadcraft_arch::roof_shape::clean(ring.to_vec());
        let cut = if hole.is_empty() { None } else { triangulate_with_holes(&ring, &hole) };
        let (ring, tris) = cut.unwrap_or_else(|| (ring.clone(), triangulate_simple(&ring)));
        let first = mesh.positions.len() as u32;
        for p in &ring {
            mesh.positions.push(at(p.x, p.y, v));
            mesh.normals.push(up.map(|c| c * sign));
            mesh.uvs.push([p.x as f32, p.y as f32]);
        }
        for [i, j, k] in tris {
            let t = if sign < 0.0 { [i, j, k] } else { [i, k, j] };
            mesh.indices.extend(t.map(|n| first + n));
        }
    };
    // The outer face with vertices at the cheeks' lines, so its bottom and top
    // edges pair with the quads between the faces.
    let mut outer_refined: Vec<Vec2> = vec![f.outer[0], Vec2::new(-s, base_of(&f.outer)), Vec2::new(s, base_of(&f.outer)), f.outer[1]];
    let mut top_desc: Vec<Vec2> = top_polyline(&f.outer);
    top_desc.reverse();
    for u in [s, -s] {
        if !top_desc.iter().any(|p| (p.x - u).abs() < 1e-9) {
            let z = at_u(&top_polyline(&f.outer), u);
            let pos = top_desc.iter().position(|p| p.x < u).unwrap_or(top_desc.len());
            top_desc.insert(pos, Vec2::new(u, z));
        }
    }
    outer_refined.extend(top_desc);
    // On the back wall the inner face stands before the outer one, so every
    // winding between them runs the other way round.
    let back = f.inner_v < f.outer_v;
    face(&mut mesh, &outer_refined, f.outer_v, if back { 1.0 } else { -1.0 });
    let middle = clip_ring(&clip_ring(&f.inner, |p| p.x + s), |p| s - p.x);
    face(&mut mesh, &middle, f.inner_v, if back { -1.0 } else { 1.0 });
    // Bottom and top faces between the two faces, in bands split at the cheeks.
    let (base_o, base_i) = (f.outer.first()?.y, f.inner.first()?.y);
    for (a, c) in [(-half, -s), (-s, s), (s, half)] {
        if back {
            push_quad(&mut mesh, [at(c, base_o, f.outer_v), at(c, base_i, f.inner_v), at(a, base_i, f.inner_v), at(a, base_o, f.outer_v)]);
        } else {
            push_quad(&mut mesh, [at(a, base_o, f.outer_v), at(a, base_i, f.inner_v), at(c, base_i, f.inner_v), at(c, base_o, f.outer_v)]);
        }
    }
    let (outer_top, inner_top) = (top_polyline(&f.outer), top_polyline(&f.inner));
    let mut us: Vec<f64> = outer_top.iter().chain(&inner_top).map(|p| p.x).chain([-s, s]).collect();
    us.sort_by(f64::total_cmp);
    us.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    for w in if back { us.windows(2).collect::<Vec<_>>() } else { us.windows(2).rev().collect::<Vec<_>>() } {
        let (a, c) = if back { (w[0], w[1]) } else { (w[1], w[0]) };
        push_quad(
            &mut mesh,
            [
                at(a, at_u(&outer_top, a), f.outer_v),
                at(a, at_u(&inner_top, a), f.inner_v),
                at(c, at_u(&inner_top, c), f.inner_v),
                at(c, at_u(&outer_top, c), f.outer_v),
            ],
        );
    }
    // The sides at the wall's ends, between the faces, along the outline's ends.
    for u in [-half, half] {
        let pts = if (u < 0.0) != back {
            [at(u, at_u(&outer_top, u), f.outer_v), at(u, at_u(&inner_top, u), f.inner_v), at(u, base_i, f.inner_v), at(u, base_o, f.outer_v)]
        } else {
            [at(u, base_o, f.outer_v), at(u, base_i, f.inner_v), at(u, at_u(&inner_top, u), f.inner_v), at(u, at_u(&outer_top, u), f.outer_v)]
        };
        push_quad(&mut mesh, pts);
    }
    for ring in &hole {
        for (a, c) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            push_quad(&mut mesh, [at(a.x, a.y, f.outer_v), at(a.x, a.y, f.inner_v), at(c.x, c.y, f.inner_v), at(c.x, c.y, f.outer_v)]);
        }
    }
    Some(mesh)
}

/// A cheek of a flat dormer: its top and underside and its outer and inner faces.
/// Its front and back faces are left out: they would stand inside the end walls,
/// back to back with their inner faces, and the end walls' inner faces are split
/// where the cheek's inner face meets them instead.
fn cheek_solid(b: &Built, c: &Piece) -> Option<Mesh> {
    let mut ring: Vec<Vec2> = c.ring.iter().map(|p| b.frame.world(*p)).collect();
    let area: f64 = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.x * b.y - b.x * a.y).sum();
    if area < 0.0 {
        ring.reverse();
    }
    let under = plane_of(&b.frame, &c.under);
    let top = plane_of(&b.frame, &c.top);
    let mut mesh = Mesh::new(DORMER_WALL, b.id);
    let at = |p: Vec2, plane: &PlaneZ| [p.x as f32, p.y as f32, plane.z_at(p) as f32];
    let face = |mesh: &mut Mesh, plane: &PlaneZ, up: bool| {
        let normal = [-(plane.a as f32), -(plane.b as f32), 1.0];
        let len = normal.iter().map(|v| v * v).sum::<f32>().sqrt();
        let normal = normal.map(|v| if up { v / len } else { -v / len });
        for t in triangulate_simple(&ring) {
            let first = mesh.positions.len() as u32;
            for k in t {
                push_vertex(mesh, at(ring[k as usize], plane), normal);
            }
            if up {
                mesh.indices.extend([first, first + 1, first + 2]);
            } else {
                mesh.indices.extend([first, first + 2, first + 1]);
            }
        }
    };
    face(&mut mesh, &top, true);
    face(&mut mesh, &under, false);
    // The even edges of the ring are the outer and the inner faces; the odd ones
    // run into the end walls.
    for i in (0..ring.len()).step_by(2) {
        let j = (i + 1) % ring.len();
        let (a, bb, d, e) = (at(ring[i], &under), at(ring[j], &under), at(ring[j], &top), at(ring[i], &top));
        let (u, v) = ([bb[0] - a[0], bb[1] - a[1], bb[2] - a[2]], [d[0] - a[0], d[1] - a[1], d[2] - a[2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = n.iter().map(|x| x * x).sum::<f32>().sqrt();
        if !(len > 0.0) {
            continue;
        }
        let normal = n.map(|x| x / len);
        let first = mesh.positions.len() as u32;
        for p in [a, bb, d, e] {
            push_vertex(&mut mesh, p, normal);
        }
        mesh.indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
    (!mesh.indices.is_empty()).then_some(mesh)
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
