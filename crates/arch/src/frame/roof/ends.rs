//! The upright ends of a roof: the little gable over the skirt of a Dutch gable, and the end that stands above a storey the
//! roof ends at. A plate is fixed to the side of what is there, studs stand on it, and a plate lies along the slope.

use cadcraft_geom::Vec2;

use super::cut::common;
use super::slope::Slope;
use super::{Lay, lines};
use crate::boards::Board;
use crate::frame::member::{MemberRole, Place};
use crate::poly::ring_area;

/// The depth of the studs (m).
const DEEP: f64 = 0.089;
/// The least height of a stud in it (m).
const LEAST: f64 = 0.08;

/// An upright end of a roof.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::frame) struct End {
    /// Along its face, the roof on the left.
    pub a: Vec2,
    pub b: Vec2,
    /// The foot of its lower plate.
    pub foot: f64,
    /// The underside of the roof over it: z = a x + b y + c.
    pub top: [f64; 3],
}

/// The ends of `roof` with the heights they go over.
pub(in crate::frame) fn of(model: &cadcraft_doc::ArchModel, roof: &cadcraft_doc::arch::Roof, plate: f64) -> Vec<End> {
    let over = crate::roof_storeys::faces_over_storeys(model, roof).into_iter().map(|f| (f, -plate));
    let gables = crate::roof_shape::gable_faces(&roof.planes).into_iter().map(|f| (f, 0.0));
    let one = |(f, off): (crate::roof_shape::GableFace, f64)| {
        let p = roof.planes.get(f.plane)?;
        let z = |q: Vec2| crate::ceiling::underside_z_of(p, q);
        let c = z(Vec2::ZERO)?;
        let inside = f.a.mid(f.b) + (f.b - f.a).normalized().perp() * 0.05;
        let (a, b) = if cadcraft_geom::point_in_polygon(&p.ring, inside) { (f.a, f.b) } else { (f.b, f.a) };
        let top = [z(Vec2::X)? - c, z(Vec2::Y)? - c, c];
        (f.a.dist(f.b) > 0.3 && top.iter().all(|v| v.is_finite())).then_some(End { a, b, foot: f.z + off, top })
    };
    gables.chain(over).filter_map(one).collect()
}

/// Lays the end `e` with studs `spacing` apart, out of the slopes `over` it; whether nothing is in the way of any of it.
pub(super) fn lay(lay: &mut Lay, e: &End, spacing: f64, over: &[Slope]) -> bool {
    let (d, n, len) = ((e.b - e.a).normalized(), (e.b - e.a).normalized().perp(), e.a.dist(e.b));
    let size = lines::named(lay.timber.standard, lay.timber.layout.interior_stud.width, DEEP);
    let (w, deep) = (size.width, size.depth);
    let at = |u: f64, v: f64| e.a + d * u + n * v;
    let under = |p: Vec2| e.top[0] * p.x + e.top[1] * p.y + e.top[2];
    let rise = Vec2::new(e.top[0], e.top[1]).dot(d);
    let plate = w * rise.hypot(1.0);
    // Across the plates the roof lies lowest at one of the faces.
    let low = |u: f64| under(at(u, 0.0)).min(under(at(u, deep)));
    let head = |u: f64| low(u) - plate;
    // Where there is room for a stud between the plates.
    let least = e.foot + w + LEAST;
    let reach = |u: f64| head(u) - least;
    let (from, to) = match (reach(0.0) > 0.0, reach(len) > 0.0) {
        (true, true) => (0.0, len),
        (false, true) => (len * reach(0.0) / (reach(0.0) - reach(len)), len),
        (true, false) => (0.0, len * reach(0.0) / (reach(0.0) - reach(len))),
        _ => return true,
    };
    // The ridge hangs lower than the rafters: the plates end at its sides.
    let mut on_a_ridge = |u: f64| {
        let ridges = lay.out.all().iter().filter(|m| m.key.role == MemberRole::Ridge);
        ridges.map(|m| (&m.board.ring, m.size.width)).find(|(r, _)| cadcraft_geom::point_in_polygon(r, at(u, deep / 2.0))).map(|(_, w)| w / 2.0)
    };
    let (from, to) = (from + on_a_ridge(from + 1e-3).unwrap_or(0.0), to - on_a_ridge(to - 1e-3).unwrap_or(0.0));
    if to - from < 0.2 {
        return true;
    }
    let base = low(0.0) - under(at(0.0, 0.0));
    let slope = |off: f64| {
        let g = d * rise;
        [g.x, g.y, under(e.a) + base - g.dot(e.a) + off]
    };
    let ring = |u: (f64, f64)| vec![at(u.0, 0.0), at(u.1, 0.0), at(u.1, deep), at(u.0, deep)];
    let material = lay.timber.material.clone();
    let mut whole = true;
    let mut put = |role: MemberRole, u: (f64, f64), planes: [[f64; 3]; 2], along: Vec2| {
        let ring = ring(u);
        let z = |plane: [f64; 3]| ring.iter().map(move |p| plane[0] * p.x + plane[1] * p.y + plane[2]);
        let (lo, hi) = (z(planes[0]).fold(f64::INFINITY, f64::min), z(planes[1]).fold(f64::NEG_INFINITY, f64::max));
        let into = |other: &[Vec2], [foot, top]: [[f64; 3]; 2]| {
            let on = common(other, &ring);
            let z = |plane: [f64; 3], p: &Vec2| plane[0] * p.x + plane[1] * p.y + plane[2];
            ring_area(&on) > 1e-5 && on.iter().any(|p| z(top, p).min(z(planes[1], p)) - z(foot, p).max(z(planes[0], p)) > 2e-3)
        };
        let clash = lay.rests.iter().any(|r| into(&r.ring, [[0.0, 0.0, r.foot], r.plane]))
            || over.iter().any(|s| {
                let g = [s.grad.x, s.grad.y];
                let slab = [[g[0], g[1], s.z0], [g[0], g[1], s.z0 + s.whole_depth()]];
                s.rings.first().is_some_and(|r| into(r, slab))
            })
            || lay.out.all().iter().any(|m| into(&m.board.ring, m.board.tilt.unwrap_or([[0.0, 0.0, m.board.z.0], [0.0, 0.0, m.board.z.1]])));
        // As deep as it is upright, wherever it rises to.
        let hi = if along == Vec2::ZERO { hi } else { lo + planes[1][2] - planes[0][2] };
        let level = planes.iter().all(|p| p[0].abs() + p[1].abs() < 1e-9);
        let place = Place::At(crate::poly::centre(&ring));
        let board = Board { ring, z: (lo, hi), along, tilt: (!level).then_some(planes), material: material.clone(), ..Default::default() };
        if clash {
            whole = false;
        } else {
            lay.out.add(role, place, size.clone(), board);
        }
    };
    let flat = |z: f64| [0.0, 0.0, z];
    put(MemberRole::Plate, (from, to), [flat(e.foot), flat(e.foot + w)], d);
    put(MemberRole::Plate, (from, to), [slope(-plate), slope(0.0)], d);
    let count = ((to - from - w) / spacing).ceil().max(1.0);
    for k in 0..=count as usize {
        let u = from + (to - from - w) * k as f64 / count;
        put(MemberRole::Stud, (u, u + w), [flat(e.foot + w), slope(-plate)], Vec2::ZERO);
    }
    whole
}
