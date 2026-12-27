//! The frame of a wall: studs with their plates, and round each opening a header, trimmers, a sill and cripples.

use cadcraft_doc::arch::{ArchId, ArchModel, LumberSize, Opening, OpeningKind, Wall};
use cadcraft_geom::Vec2;

use super::member::{Around, Framed, Laid, Member, MemberRole, Place};
use super::{MOST, Timber};
use crate::boards::{Board, Patch};

/// What covers each side of a wall's studs (m).
const SKIN: f64 = 0.015;
/// The least and the greatest height of a header (m).
const HEADER: (f64, f64) = (0.14, 0.3);

/// Every wall as the ends of the others find it.
pub(super) struct Meetings<'a> {
    walls: Vec<(&'a Wall, Vec2)>,
}

impl<'a> Meetings<'a> {
    pub(super) fn new(model: &'a ArchModel) -> Meetings<'a> {
        Meetings { walls: model.walls.iter().filter(|o| !o.divider).map(|o| (o, (o.end - o.start).normalized())).collect() }
    }

    /// How far the frame of `w` runs on past its start and its end: through a corner or up to the
    /// wall it meets there.
    pub(super) fn ends(&self, w: &Wall) -> [f64; 2] {
        let dir = (w.end - w.start).normalized();
        [w.start, w.end].map(|p| {
            let mut reach = 0.0;
            for (o, way) in &self.walls {
                // Most walls are nowhere near.
                let beside = |v: f64, a: f64, b: f64| v < a.min(b) - 0.03 || v > a.max(b) + 0.03;
                if beside(p.x, o.start.x, o.end.x) || beside(p.y, o.start.y, o.end.y) || o.id == w.id || o.base_level != w.base_level {
                    continue;
                }
                if way.cross(dir).abs() < 0.3 || crate::poly::point_segment_dist(p, o.start, o.end) > 0.02 {
                    continue;
                }
                let half = (o.thickness / 2.0 - SKIN).max(0.0);
                let corner = p.dist(o.start) < 0.02 || p.dist(o.end) < 0.02;
                // One of two walls runs through their corner, the other stops at it.
                if corner && w.id < o.id && reach >= 0.0 {
                    reach = half;
                } else {
                    reach = -half;
                }
            }
            reach
        })
    }
}

/// Everything the frame of one wall is laid out from.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct WallIn {
    pub wall: Wall,
    /// The foot and the top of its solid.
    pub span: (f64, f64),
    /// Its top under a sloped roof, along the wall and up from its foot.
    pub roof_top: Option<Vec<Vec2>>,
    /// Their sills measured from its foot.
    pub openings: Vec<Opening>,
    /// From [`Meetings::ends`].
    pub ends: [f64; 2],
}

/// A wall's face while its members are laid out: u along it from its start, heights absolute.
struct Studs<'a> {
    wall: &'a Wall,
    timber: &'a Timber,
    /// The thickness of a stud, a plate and a sill.
    w: f64,
    base: f64,
    /// The underside of what the wall carries, as (u, height).
    top: Vec<Vec2>,
    out: Laid,
    /// The stretches full-height studs already stand in.
    taken: Vec<(f64, f64)>,
}

impl Studs<'_> {
    fn height(&self, u: f64) -> f64 {
        let at = |w: &[Vec2]| {
            (u <= w[1].x)
                .then(|| if w[1].x - w[0].x < 1e-9 { w[0].y.min(w[1].y) } else { w[0].y + (w[1].y - w[0].y) * (u - w[0].x) / (w[1].x - w[0].x) })
        };
        let (first, last) = (self.top.first().copied().unwrap_or_default(), self.top.last().copied().unwrap_or_default());
        if u <= first.x { first.y } else { self.top.windows(2).find_map(at).unwrap_or(last.y) }
    }

    /// The footprint over `u0`..`u1`, as deep as the wall's timber.
    fn ring(&self, u0: f64, u1: f64) -> Vec<Vec2> {
        let dir = (self.wall.end - self.wall.start).normalized();
        let n = dir.perp() * self.half();
        let (a, b) = (self.wall.start + dir * u0, self.wall.start + dir * u1);
        vec![a - n, b - n, b + n, a + n]
    }

    /// Half the depth of the wall's timber.
    fn half(&self) -> f64 {
        (self.wall.thickness / 2.0 - SKIN).max(0.02)
    }

    /// The place of a layout member over `u`.
    fn along((a, b): (f64, f64)) -> Place {
        Place::Along((a + b) / 2.0)
    }

    fn push(&mut self, (role, place): (MemberRole, Place), u: (f64, f64), foot: f64, head: (f64, f64), upright: bool) {
        let short = if upright { head.0.min(head.1) } else { head.0 } - foot;
        if u.1 - u.0 < 1e-3 || short < 5e-3 || self.out.len() > MOST {
            return;
        }
        let dir = (self.wall.end - self.wall.start).normalized();
        let mut board = Board { ring: self.ring(u.0, u.1), z: (foot, head.0), material: self.timber.material.clone(), ..Default::default() };
        if !upright {
            board.along = dir;
        }
        let rise = if (head.0 - head.1).abs() > 1e-9 { (head.1 - head.0) / (u.1 - u.0) } else { 0.0 };
        if rise != 0.0 {
            let plane = |z: f64, rise: f64| [dir.x * rise, dir.y * rise, z - rise * (self.wall.start.dot(dir) + u.0)];
            board.tilt = Some(if upright { [plane(foot, 0.0), plane(head.0, rise)] } else { [plane(foot, rise), plane(head.0, rise)] });
        }
        let thick = if upright { u.1 - u.0 } else { (head.0 - foot) / rise.hypot(1.0) };
        let deep = 2.0 * self.half();
        // A header is one solid as deep as the wall.
        let size = if role == MemberRole::Header { LumberSize::new(deep, thick) } else { LumberSize::new(thick, deep) };
        self.out.add(role, place, size, board);
    }

    /// An upright from `foot` to under the top plates.
    fn stud(&mut self, part: (MemberRole, Place), u0: f64, foot: f64, plates: f64) {
        let u1 = u0 + self.w;
        let (a, b) = (self.height(u0) - plates, self.height(u1) - plates);
        // Under a peak the shorter side counts: its top is cut level.
        let peak = self.height((u0 + u1) / 2.0) - plates > a.max(b) + 1e-6;
        let head = if peak { (a.min(b), a.min(b)) } else { (a, b) };
        self.push(part, (u0, u1), foot, head, true);
    }

    fn free(&self, u0: f64, u1: f64) -> bool {
        self.taken.iter().all(|(a, b)| u1 <= a + 1e-6 || u0 >= b - 1e-6)
    }

    fn full(&mut self, role: MemberRole, u0: f64, plates: f64) {
        let u = (u0, u0 + self.w);
        if self.free(u.0, u.1) {
            self.taken.push(u);
            self.stud((role, Self::along(u)), u0, self.base + self.w, plates);
        }
    }
}

/// The frame of the wall of `i`.
pub(super) fn lay(i: &WallIn, timber: &Timber) -> Vec<Member> {
    let (wall, (base, top)) = (&i.wall, i.span);
    let layout = &timber.layout;
    let w = if wall.exterior { layout.exterior_stud.width } else { layout.interior_stud.width };
    let len = wall.start.dist(wall.end);
    let (u0, u1) = (-i.ends[0], len + i.ends[1]);
    if !(u1 - u0 > 4.0 * w && top - base > 0.3 && len.is_finite()) {
        return Vec::new();
    }
    let line: Vec<Vec2> = match i.roof_top.as_deref() {
        Some(p) if p.len() >= 2 => p.iter().map(|p| Vec2::new(p.x, base + p.y)).collect(),
        _ => vec![Vec2::new(u0, top), Vec2::new(u1, top)],
    };
    let mut s = Studs { wall, timber, w, base, top: line, out: Laid::new(Framed::Wall, wall.id), taken: Vec::new() };
    // Two plates under whatever the wall carries, square to its slope.
    let steep = s.top.windows(2).map(|w| ((w[1].y - w[0].y) / (w[1].x - w[0].x).max(1e-9)).abs()).fold(0.0, f64::max).min(3.0);
    let plate = w * steep.hypot(1.0);
    let mut breaks: Vec<f64> = std::iter::once(u0).chain(s.top.iter().map(|p| p.x).filter(|x| *x > u0 + 1e-3 && *x < u1 - 1e-3)).collect();
    breaks.push(u1);
    for pair in breaks.windows(2) {
        let (a, b) = (s.height(pair[0] + 1e-9), s.height(pair[1] - 1e-9));
        for k in [1.0, 0.0] {
            let u = (pair[0], pair[1]);
            s.push((MemberRole::Plate, Studs::along(u)), u, a - (k + 1.0) * plate, (a - k * plate, b - k * plate), false);
        }
    }
    let plates = 2.0 * plate;

    let mut rough: Vec<(ArchId, [f64; 4])> = i
        .openings
        .iter()
        .filter(|o| o.kind != OpeningKind::Niche)
        .map(|o| {
            let half = (o.width + crate::opening::cut_allowance(o)) / 2.0;
            // One that runs on past the end of the frame is open up to it.
            let (sill, head) = (base + o.sill, base + o.sill + o.height + crate::opening::cut_allowance(o));
            (o.id, [(o.offset - half).max(u0), (o.offset + half).min(u1), sill, head])
        })
        .filter(|(_, r)| r.iter().all(|v| v.is_finite()) && r[1] - r[0] > w)
        .collect();
    rough.sort_by(|(_, a), (_, b)| a[0].total_cmp(&b[0]));
    // The foot plate, open where a door stands.
    let doors: Vec<Patch> =
        rough.iter().filter(|(_, r)| r[2] < base + 2.0 * w).map(|(_, r)| Patch::new(r[0], r[1], base - 1.0, base + 1.0)).collect();
    for p in Patch::new(u0, u1, base, base + w).minus(&doors) {
        let u = (p.u0, p.u1);
        s.push((MemberRole::Plate, Studs::along(u)), u, base, (base + w, base + w), false);
    }
    for (id, r) in &rough {
        opening_frame(&mut s, *id, *r, (u0, u1), plates);
        // The studs' layout passes over the opening itself.
        s.taken.push((r[0] - w, r[1] + w));
    }
    // Two studs at each end; where the wall runs through a corner, one more to fix the other wall to.
    for (from, way, reach) in [(u0, 1.0, i.ends[0]), (u1 - w, -1.0, i.ends[1])] {
        s.full(MemberRole::Corner, from, plates);
        s.full(MemberRole::Corner, from + way * w, plates);
        if reach > w {
            s.full(MemberRole::Corner, from + way * (2.0 * reach), plates);
        }
    }
    let count = (((u1 - u0 - w) / layout.stud_spacing).floor() as usize).min(MOST);
    for k in 1..=count {
        s.full(MemberRole::Stud, u0 + layout.stud_spacing * k as f64, plates);
    }
    s.out.done()
}

/// The studs beside a rough opening `[from, to, sill, head]`, its header, its sill, and the short
/// studs over and under them on the wall's own spacing. The frame runs between `ends`: where it ends beside the
/// opening there is only room for one stud, or none.
fn opening_frame(s: &mut Studs, id: ArchId, [from, to, sill, head]: [f64; 4], ends: (f64, f64), plates: f64) {
    let w = s.w;
    let at = |side: Around| Place::Opening(id, side);
    let low = s.base + w;
    let fits = |u: f64| u >= ends.0 - 1e-9 && u + w <= ends.1 + 1e-9;
    for u in [from - 2.0 * w, to + w].into_iter().filter(|u| fits(*u)) {
        s.full(MemberRole::Stud, u, plates);
    }
    let (left, right) = ((from - w).max(ends.0), (to + w).min(ends.1));
    let under = s.height(left).min(s.height(right)) - plates;
    let head = head.min(under);
    for (u, side) in [(from - w, Around::Left), (to, Around::Right)].into_iter().filter(|(u, _)| fits(*u)) {
        s.push((MemberRole::Trimmer, at(side)), (u, u + w), low, (head, head), true);
    }
    let deep = ((to - from) / 8.0).clamp(HEADER.0, HEADER.1).min(under - head);
    let lintel = head + deep.max(0.0);
    s.push((MemberRole::Header, at(Around::Over)), (left, right), head, (lintel, lintel), false);
    let window = sill > s.base + 2.0 * w;
    if window {
        s.push((MemberRole::Sill, at(Around::Under)), (from, to), sill - w, (sill, sill), false);
    }
    let step = s.timber.layout.stud_spacing;
    let count = (((to - from) / step).ceil() as usize).clamp(1, MOST);
    let gap = (to - from - w) / count as f64;
    for k in 0..=count {
        let u = from + gap * k as f64;
        if window {
            s.push((MemberRole::Cripple, at(Around::Under)), (u, u + w), low, (sill - w, sill - w), true);
        }
        s.stud((MemberRole::Cripple, at(Around::Over)), u, lintel, plates);
    }
}
