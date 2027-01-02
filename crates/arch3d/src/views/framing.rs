//! The frame of the house in views: inside the outlines of what a section cuts, in place of the finish of an elevation,
//! and the drawing of one wall's studs with their sizes and places.

use super::{Plane, failed, line_order};
use crate::hlr::{Before, Cap, Line2, OrthoView, merge_collinear, visible_lines, visible_lines_beyond};
use crate::section::{CutRing, SectionView, section_cut, section_view_behind};
use crate::{Mesh, Scene3d};
use cadcraft_arch::frame::{Framed, HouseFrame, Member, MemberKey, MemberRole, Truss};
use cadcraft_arch::garage::GarageDoors;
use cadcraft_arch::plan::framing::{NOTICE, named_sizes};
use cadcraft_arch::plan::place::{spread, text_width};
use cadcraft_doc::arch::{
    ArchKind, ArchView, DimKind, HeaderKind, LAYER_ELEV_TAG, LumberSize, Opening, ViewDim, ViewGeometry, ViewKind, ViewLabel, ViewLine, ViewRing,
    opening_label, wall_label,
};
use cadcraft_doc::{ArchId, ArchModel, Wall};
use cadcraft_geom::Vec2;
use std::collections::BTreeSet;

/// How far beyond the cut a section shows members where the house has no spacing of its own (m).
const BEYOND: f64 = 0.65;
/// Objects of the members while their lines are found: past every id a drawing has.
const TAG: u32 = u32::MAX / 2;
/// The height of the sizes in the drawing of a wall, on paper (m): 3.6 mm at the view's scale, half that at twice it.
const TEXT: f64 = 0.0036;
/// The height of the notice under a view, on paper (m).
const NOTICE_TEXT: f64 = 0.0025;
/// The heights the numbers under the studs are tried at, and those of the mark in a small opening, as parts of that.
const NUMBERS: [f64; 3] = [1.0, 0.85, 0.7];
const MARKS: [f64; 3] = [1.0, 0.7, 0.5];
/// The line from a stud to its number goes down at least this much for what it goes sideways.
const STEEP: f64 = 0.35;

/// The frame that views show, made once for all of them.
#[derive(Default)]
pub(super) struct Frames {
    pub house: HouseFrame,
    /// The house with its frame in place of its finish.
    pub open: Option<Scene3d>,
}

impl Frames {
    /// What `views` need: nothing when none of them shows framing.
    pub fn of<'a>(model: &ArchModel, views: impl Iterator<Item = &'a ArchView>) -> Frames {
        let framed: Vec<&ArchView> = views.filter(|v| v.framing).collect();
        if framed.is_empty() || cadcraft_arch::frame::settings(model).is_none() {
            return Frames::default();
        }
        let whole = framed.iter().any(|v| v.kind != ViewKind::Section && v.framed_wall().is_none());
        let open = whole.then(|| {
            let mut open = model.clone();
            if let Some(f) = &mut open.frame {
                (f.whole, f.walls, f.floors, f.roofs) = (true, true, true, true);
            }
            crate::build(&open)
        });
        Frames { house: HouseFrame::make(model, None), open }
    }
}

/// The scene of the finished `model`, whatever part of it shows its frame.
pub(super) fn finished(model: &mut ArchModel) -> Scene3d {
    let frame = model.frame.take();
    let scene = crate::build(model);
    model.frame = frame;
    scene
}

/// The kind of the object a member belongs to.
fn kind_of(m: &Member) -> ArchKind {
    match m.key.host.framed {
        Framed::Wall => ArchKind::Wall,
        Framed::Roof => ArchKind::Roof,
        Framed::Dormer => ArchKind::Dormer,
        Framed::Floor | Framed::Ceiling => ArchKind::Room,
        Framed::Level => ArchKind::Level,
    }
}

/// The mesh of one member, as the object `object`.
fn mesh_of(m: &Member, object: ArchId) -> Option<Mesh> {
    crate::boards::frame_meshes(object, f64::NAN, std::slice::from_ref(m)).pop()
}

/// The corners of a member, those at its foot first.
fn corners(m: &Member) -> Vec<[f64; 3]> {
    let b = &m.board;
    let [foot, top] = b.tilt.unwrap_or([[0.0, 0.0, b.z.0], [0.0, 0.0, b.z.1]]);
    [foot, top].iter().flat_map(|p| b.ring.iter().map(move |q| [q.x, q.y, p[0] * q.x + p[1] * q.y + p[2]])).collect()
}

/// The outline of a member on the sheet of `ov`, counter-clockwise.
fn outline(m: &Member, ov: &OrthoView) -> Vec<[f64; 2]> {
    let mut p: Vec<[f64; 2]> = corners(m).into_iter().map(|c| ov.project(c)).map(|q| [q[0], q[1]]).collect();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let half = |points: &mut dyn Iterator<Item = [f64; 2]>| {
        let mut out: Vec<[f64; 2]> = Vec::new();
        for q in points {
            while let [.., a, b] = out.as_slice()
                && (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]) <= 1e-12
            {
                out.pop();
            }
            out.push(q);
        }
        out.pop();
        out
    };
    let mut hull = half(&mut p.iter().copied());
    hull.extend(half(&mut p.iter().rev().copied()));
    hull
}

/// The four corners of `ring`, when it has no more, without the points that lie on its sides.
fn four(ring: &CutRing) -> Option<[[f64; 2]; 4]> {
    let p = &ring.points;
    let n = p.len();
    let turns = |k: &usize| {
        let (a, b, c) = (p[(k + n - 1) % n], p[*k], p[(k + 1) % n]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        (u[0] * v[1] - u[1] * v[0]).abs() > 1e-6 * u[0].hypot(u[1]) * v[0].hypot(v[1])
    };
    <[[f64; 2]; 4]>::try_from((0..n).filter(turns).map(|k| p[k]).collect::<Vec<_>>()).ok()
}

/// What of the house shows its frame where a section cuts it: those objects are drawn as an outline.
struct Hollow<'a> {
    model: &'a ArchModel,
    house: &'a HouseFrame,
    /// The levels whose floors have joists.
    floors: BTreeSet<u32>,
    garages: GarageDoors,
}

impl Hollow<'_> {
    fn holds(&self, r: &CutRing) -> bool {
        let framed = |id: ArchId| self.model.room(id).is_some_and(|r| self.floors.contains(&r.level) && !self.garages.is_garage(r));
        match r.kind {
            ArchKind::Wall => self.house.wall(r.object).is_some(),
            ArchKind::Roof => self.house.roof(r.object).is_some_and(|m| !m.is_empty()),
            ArchKind::Dormer => self.model.roofs.iter().any(|r| self.house.roof(r.id).is_some_and(|m| !m.is_empty())),
            // The board of a ceiling is thinner than its line.
            ArchKind::Room => !r.material.starts_with("ceiling") && framed(r.object),
            _ => false,
        }
    }
}

/// The section of the finished `scene` at `plane` with the frame `house` in it: what is cut as outlines, the members cut
/// across with a cross in them, and those just beyond the cut; and what the trusses among them are.
pub(super) fn section(
    model: &ArchModel,
    house: &HouseFrame,
    scene: &Scene3d,
    plane: &Plane,
    view: &ArchView,
) -> Option<(Vec<Line2>, Vec<ViewRing>, Option<String>)> {
    let up = [0.0, 0.0, 1.0];
    let ov = OrthoView::new(plane.normal(), up)?;
    // The finish closes the wall over a door or a window; here the header shows in its place.
    let framed: BTreeSet<ArchId> = model.openings.iter().filter(|o| house.wall(o.host).is_some()).map(|o| o.id).collect();
    let closes = |m: &Mesh| m.material.ends_with("-header") && framed.contains(&m.object);
    let concrete = crate::boards::concrete(model, house, false);
    let there = scene.meshes.iter().filter(|m| !closes(m)).cloned();
    let scene = &Scene3d { meshes: there.chain(concrete.iter().flat_map(|(_, i)| crate::boards::meshes(i))).collect(), ..Default::default() };
    let layout = cadcraft_arch::frame::settings(model).map(|f| f.layout());
    let usual = layout.map_or(BEYOND, |l| l.stud_spacing.max(l.joist_spacing).max(l.rafter_spacing) + 0.05);
    let reach = view.depth.unwrap_or(f64::INFINITY).min(usual);
    let off = |p: &Vec2| plane.distance([p.x, p.y, 0.0]);
    let in_scope = |m: &Member| {
        view.scope.is_none_or(|[a, b]| {
            let within = |p: &Vec2| p.x >= a[0].min(b[0]) && p.x <= a[0].max(b[0]) && p.y >= a[1].min(b[1]) && p.y <= a[1].max(b[1]);
            m.board.ring.iter().any(within)
        })
    };
    // The members the plane goes through, and those that begin just beyond it, with how far off that is.
    let mut near: Vec<(&Member, f64)> = Vec::new();
    let mut farthest = reach;
    for m in house.members().filter(|m| in_scope(m)) {
        let (lo, hi) = m.board.ring.iter().map(off).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), d| (a.min(d), b.max(d)));
        if hi > 1e-6 && lo < reach {
            near.push((m, lo));
            farthest = farthest.max(hi);
        }
    }
    let (mut rings, mut lines, mut caps): (Vec<ViewRing>, Vec<Line2>, Vec<Cap>) = (Vec::new(), Vec::new(), Vec::new());
    let depth = |d: f64| plane.distance([0.0; 3]) * -1.0 + d.max(0.0);
    let mut meshes: Vec<Mesh> = Vec::with_capacity(near.len());
    for (k, (m, lo)) in near.iter().enumerate() {
        let Some(mesh) = u32::try_from(k).ok().and_then(|k| mesh_of(m, ArchId(TAG + k))) else { continue };
        if *lo < 0.0 {
            let cut = section_cut(&Scene3d { meshes: vec![mesh.clone()], ..Default::default() }, plane, &ov);
            let (kind, id) = (kind_of(m), m.key.host.id);
            for r in cut.rings {
                let across = r.signed_area() < 1.5 * m.size.width * f64::from(m.size.plies.max(1)) * m.size.depth;
                if let Some([a, b, c, d]) = four(&r).filter(|_| across) {
                    lines.extend([(a, c), (b, d)].map(|(p, q)| Line2::new(p, q, kind, id)));
                }
                caps.push(Cap::new(vec![r.points.clone()], depth(0.0)));
                rings.push(ViewRing { kind, object: id, material: r.material, points: r.points, hollow: true, ..Default::default() });
            }
        }
        meshes.push(mesh);
    }
    // The finish that stands between the cut and a member hides it, and a member what stands behind it.
    let before = |m: &&Mesh| m.positions.iter().any(|p| plane.distance([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]) < farthest);
    let finish: Vec<Mesh> = scene.meshes.iter().filter(before).cloned().collect();
    let members = Scene3d { meshes, ..Default::default() };
    let hides = Before::new(caps, &finish);
    for l in visible_lines_beyond(&members, &ov, Some(plane), &hides) {
        let Some((m, _)) = l.object.0.checked_sub(TAG).and_then(|k| near.get(k as usize)) else { continue };
        lines.push(Line2 { kind: kind_of(m), object: m.key.host.id, ..l });
    }
    let hides = Before::new(hides.caps, &members.meshes);
    let SectionView { cut, beyond, .. } = section_view_behind(scene, plane, up, hides)?;
    let floors = house.members().filter_map(|m| cadcraft_arch::frame::floor_level(model, m)).collect();
    let hollow = Hollow { model, house, floors, garages: GarageDoors::of(model) };
    rings.extend(cut.rings.into_iter().map(|r| {
        let hollow = hollow.holds(&r);
        ViewRing { kind: r.kind, object: r.object, material: r.material, points: r.points, hollow, ..Default::default() }
    }));
    lines.extend(cut.lines);
    lines.extend(beyond);
    let trusses = named_trusses(house, |t| near.iter().any(|(m, _)| m.truss == Some(t.key)));
    Some((lines, rings, trusses))
}

/// What the trusses of `house` that `shown` picks are, each kind and span once: `fink truss, span 7.106 m`.
fn named_trusses(house: &HouseFrame, shown: impl Fn(&Truss) -> bool) -> Option<String> {
    let mut told: Vec<String> = Vec::new();
    for t in house.trusses().filter(|t| shown(t)) {
        let one = format!("{} truss, span {:.3} m", t.kind.label(), t.span);
        if !told.contains(&one) {
            told.push(one);
        }
    }
    (!told.is_empty()).then(|| told.join("; "))
}

/// The trusses that stand on the wall `w`, the top of whose frame is at `top`: those that run across it and reach it.
fn trusses_on(house: &HouseFrame, w: &Wall, top: f64) -> Option<String> {
    let run = w.end - w.start;
    let (d, long) = (run.normalized(), run.len());
    let reaches = |p: &Vec2| {
        let q = *p - w.start;
        q.dot(d) > 0.0 && q.dot(d) < long && q.dot(d.perp()).abs() < w.thickness / 2.0
    };
    let on: Vec<MemberKey> = house
        .members()
        .filter(|m| m.key.role == MemberRole::BottomChord && m.board.along.dot(d).abs() < 0.5 && m.board.ring.iter().any(reaches))
        .filter_map(|m| m.truss)
        .collect();
    named_trusses(house, |t| (t.foot - top).abs() < 0.05 && on.contains(&t.key))
}

/// A member on the sheet of its wall: the box round its outline.
struct Seen<'a> {
    m: &'a Member,
    u: (f64, f64),
    v: (f64, f64),
}

impl Seen<'_> {
    fn middle(&self) -> f64 {
        (self.u.0 + self.u.1) / 2.0
    }

    fn stands(&self) -> bool {
        self.m.board.along == Vec2::ZERO
    }
}

/// A size with how many boards of it lie side by side.
fn boards(size: &LumberSize) -> String {
    if size.plies > 1 { format!("({}) {size}", size.plies) } else { size.to_string() }
}

/// What is written on the drawing of a wall while it is laid out.
struct Sheet<'a> {
    seen: Vec<Seen<'a>>,
    /// The height of its letters.
    h: f64,
    wall: ArchId,
    base: f64,
    labels: Vec<ViewLabel>,
    marks: Vec<ViewLine>,
}

impl Sheet<'_> {
    fn label(&mut self, text: String, (at, height): ([f64; 2], f64), (kind, object): (ArchKind, ArchId), upright: bool) {
        let rotation = if upright { std::f64::consts::FRAC_PI_2 } else { 0.0 };
        self.labels.push(ViewLabel { text, at, height, layer: LAYER_ELEV_TAG.into(), kind, object, rotation, ..Default::default() });
    }

    fn mark(&mut self, a: [f64; 2], b: [f64; 2]) {
        self.marks.push(ViewLine { a, b, kind: ArchKind::Wall, object: self.wall, ..Default::default() });
    }

    /// The ends of the frame.
    fn ends(&self) -> (f64, f64) {
        self.seen.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), s| (a.min(s.u.0), b.max(s.u.1)))
    }

    fn top(&self) -> f64 {
        self.seen.iter().map(|s| s.v.1).fold(f64::NEG_INFINITY, f64::max)
    }

    /// What the members leave open round the point `p`: from, to, bottom and top.
    fn open(&self, p: [f64; 2]) -> [f64; 4] {
        let (from, to) = self.ends();
        let mut out = [from, to, self.base, self.top()];
        for s in &self.seen {
            if s.v.0 < p[1] && s.v.1 > p[1] {
                if s.u.1 <= p[0] {
                    out[0] = out[0].max(s.u.1);
                } else if s.u.0 >= p[0] {
                    out[1] = out[1].min(s.u.0);
                }
            }
            if s.u.0 < p[0] && s.u.1 > p[0] {
                if s.v.1 <= p[1] {
                    out[2] = out[2].max(s.v.1);
                } else if s.v.0 >= p[1] {
                    out[3] = out[3].min(s.v.0);
                }
            }
        }
        out
    }

    /// `lines` in the middle of an opening: across where they fit, else upright, else as many as do, the first of them
    /// smaller where it has to be. Whether any does.
    fn inside(&mut self, [from, to, bottom, top]: [f64; 4], lines: &[&str], opening: ArchId) -> bool {
        let all = (2..=lines.len()).rev().map(|n| (n, 1.0));
        for (n, h) in all.chain(MARKS.map(|part| (1, part))).map(|(n, part)| (n, part * self.h)) {
            // A small mark has less air round it.
            let air = if h < self.h { 0.5 * h } else { h };
            let (room, high, pitch) = (to - from - air, top - bottom - air, h * 1.6);
            let widest = lines.iter().take(n).map(|t| text_width(t, h)).fold(0.0, f64::max);
            let tall = pitch * (n as f64 - 1.0) + h;
            let upright = !(widest <= room && tall <= high);
            if upright && !(widest <= high && tall <= room) {
                continue;
            }
            for (k, text) in lines.iter().take(n).enumerate() {
                let down = (k as f64 - (n as f64 - 1.0) / 2.0) * pitch;
                let (u, v) = ((from + to) / 2.0, (bottom + top) / 2.0);
                let at = if upright { [u + down, v] } else { [u, v - down] };
                self.label((*text).to_string(), (at, h), (ArchKind::Opening, opening), upright);
            }
            return true;
        }
        false
    }

    /// Under each upright on the foot plate how far its middle is from the left end; where they stand close, the numbers
    /// move apart, are smaller where that takes them far, and hang low enough to follow their lines. The lowest place
    /// that takes.
    fn places(&mut self) -> f64 {
        let (from, _) = self.ends();
        let on_plate = |s: &&Seen| s.stands() && s.v.0 < self.base + 0.1;
        let mut at: Vec<f64> = self.seen.iter().filter(on_plate).map(Seen::middle).collect();
        at.sort_by(f64::total_cmp);
        at.dedup_by(|b, a| *b - *a < 5e-3);
        let texts: Vec<String> = at.iter().map(|u| format!("{:.0}", (u - from) * 1000.0)).collect();
        let (mut h, mut to, mut aside) = (self.h, Vec::new(), 0.0);
        for part in NUMBERS {
            h = part * self.h;
            to = spread(&at, h * 1.35);
            aside = at.iter().zip(&to).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            if aside * STEEP <= self.h {
                break;
            }
        }
        let longest = texts.iter().map(|t| text_width(t, h)).fold(0.0, f64::max);
        let down = self.h.max(aside * STEEP);
        let v = [0.3 * self.h, 0.9 * self.h, 0.9 * self.h + down, 1.3 * self.h + down].map(|k| self.base - k);
        for ((u, to), text) in at.iter().zip(to).zip(texts) {
            self.mark([*u, v[0]], [*u, v[1]]);
            self.mark([*u, v[1]], [to, v[2]]);
            let middle = v[3] - text_width(&text, h) / 2.0;
            self.label(text, ([to, middle], h), (ArchKind::Wall, self.wall), true);
        }
        v[3] - longest
    }

    /// `lines` one under the other from `top` down, from the left end on.
    fn notes(&mut self, top: f64, lines: Vec<String>) {
        let (from, _) = self.ends();
        for (k, text) in lines.into_iter().enumerate() {
            let at = [from + text_width(&text, self.h) / 2.0, top - self.h * (1.0 + 1.7 * k as f64)];
            self.label(text, (at, self.h), (ArchKind::Wall, self.wall), false);
        }
    }

    /// Whether some stud, or a short one over or under an opening, stands `spacing` or a multiple of it from an end.
    fn laid_out_at(&self, spacing: f64) -> bool {
        let uprights = || self.seen.iter().filter(|s| s.stands());
        let (from, to) = uprights().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), s| (a.min(s.u.0), b.max(s.u.1)));
        let on = |off: f64| off > spacing / 2.0 && (off / spacing - (off / spacing).round()).abs() * spacing < 2e-3;
        let of_layout = |s: &&Seen| matches!(s.m.key.role, MemberRole::Stud | MemberRole::Cripple);
        uprights().filter(of_layout).any(|s| on(s.middle() - from) || on(to - s.middle()))
    }

    /// How the studs, at the distance `spacing`, and the plates are, as they stand there.
    fn lumber(&self, stud: Option<&LumberSize>, spacing: Option<f64>) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(size) = stud {
            let gap = spacing.filter(|v| self.laid_out_at(*v)).map(|v| format!(" @ {:.0}", v * 1000.0)).unwrap_or_default();
            out.push(format!("Studs {size}{gap}"));
        }
        // Under a stud lies what ends at its foot; the plates up a gable start lower than the short studs over a header.
        let plates = |s: &Seen, over: bool| {
            let on = |p: &&Seen| p.m.key.role == MemberRole::Plate && p.u.0 < s.middle() && p.u.1 > s.middle();
            self.seen.iter().filter(on).filter(|p| if over { p.v.1 > s.v.1 } else { p.v.1 < s.v.0 + 1e-3 }).count()
        };
        let studs = || self.seen.iter().filter(|s| s.stands());
        let count = |over: bool| studs().map(|s| plates(s, over)).max().unwrap_or(0);
        if let Some(plate) = self.seen.iter().find(|s| s.m.key.role == MemberRole::Plate) {
            out.push(format!("Plates {}: {} below, {} above", plate.m.size, count(false), count(true)));
        }
        if let Some(b) = self.seen.iter().find(|s| s.m.key.role == MemberRole::Blocking) {
            out.push(format!("Blocking {}", b.m.size));
        }
        out
    }
}

/// The header over `o` in words.
fn header(house: &HouseFrame, o: &Opening) -> String {
    match house.round(o).and_then(|r| r.header.as_ref()) {
        Some((size, HeaderKind::Flat)) => format!("{} flat", boards(size)),
        Some((size, HeaderKind::OnEdge)) => boards(size),
        None => "no header".to_string(),
    }
}

fn better_piece(a: (u8, f64, f64), b: (u8, f64, f64)) -> bool {
    if a.0 != b.0 {
        return a.0 < b.0;
    }
    if a.0 == 0 { a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)).is_lt() } else { a.2.total_cmp(&b.2).then(a.1.total_cmp(&b.1)).is_lt() }
}

/// The shortest distance from `p` to the face box `[from, to, bottom, top]`.
fn face_distance(p: [f64; 2], bounds: [f64; 4]) -> f64 {
    let [from, to, bottom, top] = bounds;
    let dx = if p[0] < from {
        from - p[0]
    } else if p[0] > to {
        p[0] - to
    } else {
        0.0
    };
    let dy = if p[1] < bottom {
        bottom - p[1]
    } else if p[1] > top {
        p[1] - top
    } else {
        0.0
    };
    dx.hypot(dy)
}

/// The most pieces a pick looks at: one wall cannot hold more, and a pick is on the path of every click.
const MOST_PIECES: usize = 4096;

/// How the drawing `view` of a wall's frame looks at the wall.
fn sheet_of(model: &ArchModel, view: &ArchView) -> Option<OrthoView> {
    let wall = model.wall(view.framed_wall()?)?;
    let n = (wall.end - wall.start).normalized().perp();
    let look = if n.dot(Vec2::new(view.look[0], view.look[1])) < 0.0 { -n } else { n };
    OrthoView::elevation([look.x, look.y])
}

/// Where the point `p` of the drawing lies on the sheet of `view`: [`ArchView::placed`] undone.
fn on_sheet(view: &ArchView, p: Vec2) -> Option<Vec2> {
    let g = view.generated.as_ref()?;
    Some(Vec2::new(p.x - view.insert[0] + g.extent[0], p.y - view.insert[1] + g.extent[1]))
}

/// The piece under the point `p` of the drawing where it lies in the drawing of a wall's frame, and that drawing.
/// `None`: `p` is in no such drawing.
pub fn piece_drawn(model: &ArchModel, house: &HouseFrame, p: Vec2, reach: f64) -> Option<(ArchId, Option<MemberKey>)> {
    let holds =
        |v: &&ArchView| v.framed_wall().is_some() && v.bounds().is_some_and(|[x0, y0, x1, y1]| (x0..=x1).contains(&p.x) && (y0..=y1).contains(&p.y));
    // The last is drawn over the others.
    let view = model.views.iter().rev().find(holds)?;
    Some((view.id, on_sheet(view, p).and_then(|q| piece_in_view(model, house, view, q, reach))))
}

/// The face of `m` in the drawing `view` of its wall's frame, where that lies in the drawing.
pub fn face_drawn(model: &ArchModel, view: &ArchView, m: &Member) -> Option<Vec<Vec2>> {
    let ov = sheet_of(model, view)?;
    Some(outline(m, &ov).into_iter().map(|q| view.placed(q)).map(|[x, y]| Vec2::new(x, y)).collect())
}

/// How far along its wall the point `p` lies from the middle of `m` in the drawing `view` of that wall's frame, towards
/// the wall's end.
pub fn along_drawn(model: &ArchModel, view: &ArchView, m: &Member, p: Vec2) -> Option<f64> {
    let wall = model.wall(view.framed_wall()?)?;
    let right = sheet_of(model, view)?.right();
    let right = Vec2::new(right[0], right[1]);
    // The drawing may show the wall from behind, and then its end is on the left.
    let way = if right.dot(wall.end - wall.start) < 0.0 { -1.0 } else { 1.0 };
    Some((on_sheet(view, p)?.x - right.dot(m.board.middle())) * way)
}

/// The frame piece under `p` in the drawing of a wall's frame.
///
/// `p` is in the view's own plan coordinates, after the view's placing has been undone. The pieces are taken from the
/// house as it stands now and projected the same way `wall_drawing` draws them; of several faces over one another the
/// smallest face is taken, else the nearest face within `reach`.
pub fn piece_in_view(model: &ArchModel, house: &HouseFrame, view: &ArchView, p: Vec2, reach: f64) -> Option<MemberKey> {
    if !p.is_finite() || !reach.is_finite() || reach < 0.0 {
        return None;
    }
    let members = house.wall(view.framed_wall()?)?;
    let ov = sheet_of(model, view)?;
    let mut best: Option<(u8, f64, f64, MemberKey)> = None;
    for m in members.iter().take(MOST_PIECES) {
        let hull = outline(m, &ov);
        if hull.len() < 3 {
            continue;
        }
        let (from, to) = hull.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[0]), b.max(q[0])));
        let (bottom, top) = hull.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[1]), b.max(q[1])));
        if !(from.is_finite() && to.is_finite() && bottom.is_finite() && top.is_finite()) {
            continue;
        }
        let bounds = [from, to, bottom, top];
        let inside = p.x >= from && p.x <= to && p.y >= bottom && p.y <= top;
        let dist = if inside { 0.0 } else { face_distance([p.x, p.y], bounds) };
        let area = (to - from) * (top - bottom);
        let score = (u8::from(!inside), area, dist);
        if inside || dist <= reach {
            if best.as_ref().is_none_or(|b| better_piece(score, (b.0, b.1, b.2))) {
                best = Some((score.0, score.1, score.2, m.key));
            }
        }
    }
    best.map(|(_, _, _, key)| key)
}

/// The drawing of the frame of the wall `id`: its members seen square to it, the sizes in its openings, where each stud
/// stands under it, and the rest in words.
pub(super) fn wall_drawing(model: &ArchModel, house: &HouseFrame, view: &ArchView, id: ArchId, revision: u64) -> ViewGeometry {
    let scale = if view.scale.is_finite() && view.scale > 0.0 { view.scale } else { 50.0 };
    let none = |why: String| said(failed(revision, why), TEXT * scale, id);
    let Some(wall) = model.wall(id) else { return none(format!("{} is gone: this was the drawing of its frame", wall_label(id))) };
    let Some(members) = house.wall(id).filter(|m| !m.is_empty()) else { return none(no_frame(model, house, wall)) };
    let n = (wall.end - wall.start).normalized().perp();
    let look = if n.dot(Vec2::new(view.look[0], view.look[1])) < 0.0 { -n } else { n };
    let Some(ov) = OrthoView::elevation([look.x, look.y]) else { return failed(revision, "the look direction is not usable") };
    let meshes = members.iter().enumerate().filter_map(|(k, m)| mesh_of(m, ArchId(TAG.saturating_add(u32::try_from(k).ok()?)))).collect();
    let lines = visible_lines(&Scene3d { meshes, ..Default::default() }, &ov);
    let lines = merge_collinear(lines.into_iter().map(|l| Line2 { kind: ArchKind::Wall, object: id, ..l }).collect());
    let seen = members.iter().map(|m| {
        let hull = outline(m, &ov);
        let ends = |k: usize| hull.iter().map(|p| p[k]).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
        Seen { m, u: ends(0), v: ends(1) }
    });
    let seen: Vec<Seen> = seen.collect();
    let base = seen.iter().map(|s| s.v.0).fold(f64::INFINITY, f64::min);
    let mut sheet = Sheet { seen, h: TEXT * scale, wall: id, base, labels: Vec::new(), marks: Vec::new() };
    let mut notes = sheet.lumber(house.stud(id), house.stud_spacing(id));
    let numbers = cadcraft_arch::schedule::numbers(model);
    let mut openings: Vec<(f64, &Opening, [f64; 2])> = model
        .openings
        .iter()
        .filter(|o| o.host == id)
        .filter_map(|o| super::indicators::opening_box(model, o, None).map(|b| (o, ov.project(b.centre()))))
        .map(|(o, p)| (p[0], o, [p[0], p[1]]))
        .collect();
    openings.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
    for (_, o, middle) in openings {
        let hole = sheet.open(middle);
        let name = numbers.get(&(ArchKind::Opening, o.id)).cloned().unwrap_or_else(|| opening_label(o.id));
        let over = header(house, o);
        let mm = |v: f64| format!("{:.0}", v * 1000.0);
        let marked = sheet.inside(hole, &[&name, &over], o.id);
        let place = if marked { String::new() } else { format!(" at {} from the left", mm(middle[0] - sheet.ends().0)) };
        let up = if hole[2] - base > 1e-3 { format!(", {} up", mm(hole[2] - base)) } else { String::new() };
        notes.push(format!("{name}{place}: header {over}, hole {} x {}{up}", mm(hole[1] - hole[0]), mm(hole[3] - hole[2])));
    }
    let low = sheet.places();
    notes.push("Numbers: from the left end to the middle of a stud, mm".to_string());
    notes.extend(named_sizes(members.iter().map(|m| &m.size)));
    notes.extend(trusses_on(house, wall, sheet.top()));
    notes.push(NOTICE.to_string());
    sheet.notes(low - sheet.h, notes);
    let (from, to) = sheet.ends();
    let top = sheet.top();
    let mm = |v: f64| format!("{:.0}", v * 1000.0);
    let line = top + 3.0 * sheet.h;
    let mut dims = Vec::new();
    if view.dimensions {
        let (a, b) = ([from, top], [to, top]);
        dims.push(ViewDim { kind: DimKind::Width, a, b, at: [(from + to) / 2.0, line], value: to - from, text: mm(to - from), ..Default::default() });
        let (a, b) = ([from, base], [from, top]);
        let u = from - 3.0 * sheet.h;
        dims.push(ViewDim {
            kind: DimKind::Height,
            a,
            b,
            at: [u, (base + top) / 2.0],
            value: top - base,
            text: mm(top - base),
            ..Default::default()
        });
    }
    finish(revision, lines, sheet, dims)
}

/// The drawing that could not be made, with the reason in it `h` high: an empty one on a sheet says nothing.
fn said(mut g: ViewGeometry, h: f64, wall: ArchId) -> ViewGeometry {
    let text = g.error.clone().unwrap_or_default();
    let (width, layer) = (text_width(&text, h), LAYER_ELEV_TAG.to_string());
    g.extent = [0.0, 0.0, width, h];
    g.labels = vec![ViewLabel { text, at: [width / 2.0, h / 2.0], height: h, layer, kind: ArchKind::Wall, object: wall, ..Default::default() }];
    g
}

/// Puts under an elevation or a section that shows the frame what its `trusses` are and what every drawing of it says.
pub(super) fn notice(g: &mut ViewGeometry, view: &ArchView, trusses: Option<String>) {
    let h = NOTICE_TEXT * if view.scale.is_finite() && view.scale > 0.0 { view.scale } else { 50.0 };
    let [from, low, ..] = g.extent;
    if g.lines.is_empty() || !(from.is_finite() && low.is_finite()) {
        return;
    }
    // Clear of the line at the end of the width.
    let from = from + h;
    let mut line = low;
    for text in trusses.into_iter().chain([NOTICE.to_string()]) {
        let width = text_width(&text, h);
        let at = [from + width / 2.0, line - 1.5 * h];
        g.labels.push(ViewLabel { text, at, height: h, layer: LAYER_ELEV_TAG.to_string(), ..Default::default() });
        (g.extent[1], g.extent[2]) = (line - 2.0 * h, g.extent[2].max(from + width));
        line -= 1.5 * h;
    }
}

/// The drawing with the box round all of it, so that a sheet leaves room for its words.
fn finish(revision: u64, lines: Vec<Line2>, sheet: Sheet, dims: Vec<ViewDim>) -> ViewGeometry {
    let mut lines: Vec<ViewLine> =
        lines.into_iter().map(|l| ViewLine { a: l.a, b: l.b, kind: l.kind, object: l.object, ..Default::default() }).collect();
    lines.sort_by(line_order);
    let Sheet { h, labels, mut marks, .. } = sheet;
    marks.sort_by(line_order);
    let mut points: Vec<[f64; 2]> = lines.iter().chain(&marks).flat_map(|l| [l.a, l.b]).collect();
    points.extend(dims.iter().flat_map(|d| [[d.at[0] - h, d.at[1] - h], [d.at[0] + h, d.at[1] + h]]));
    for l in &labels {
        let (w, half) = (text_width(&l.text, l.height) / 2.0, l.height / 2.0);
        let (x, y) = if l.rotation == 0.0 { (w, half) } else { (half, w) };
        points.extend([[l.at[0] - x, l.at[1] - y], [l.at[0] + x, l.at[1] + y]]);
    }
    let extent = points.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |e, p| {
        [e[0].min(p[0]), e[1].min(p[1]), e[2].max(p[0]), e[3].max(p[1])]
    });
    ViewGeometry { revision, extent, lines, indicators: marks, labels, dims, ..Default::default() }
}

/// Why there is no drawing of the frame of `wall`.
pub fn no_frame(model: &ArchModel, house: &HouseFrame, wall: &Wall) -> String {
    if cadcraft_arch::frame::settings(model).is_none() {
        return "the house has no frame: `framing {enabled: true}` gives it one".to_string();
    }
    format!("{} has no studs: {}", wall_label(wall.id), house.unframed(model, wall).unwrap_or("nothing stands in it"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_point_on_a_stud_in_the_drawing_of_a_wall_finds_it() {
        let mut model = ArchModel::default();
        let wall = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2);
        let (start, end, id) = (wall.start, wall.end, wall.id);
        model.push_wall(wall);
        model.frame = Some(cadcraft_doc::arch::FrameSettings { enabled: true, ..Default::default() });
        let house = HouseFrame::make(&model, None);
        let stud = house.wall(id).and_then(|members| members.iter().find(|m| m.key.role == MemberRole::Stud)).expect("a stud");
        let view = ArchView { wall: Some(id), framing: true, ..Default::default() };
        let n = (end - start).normalized().perp();
        let ov = OrthoView::elevation([n.x, n.y]).expect("an elevation");
        let hull = outline(stud, &ov);
        let (from, to) = hull.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[0]), b.max(q[0])));
        let (bottom, top) = hull.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[1]), b.max(q[1])));
        let p = Vec2::new((from + to) / 2.0, (bottom + top) / 2.0);
        assert_eq!(piece_in_view(&model, &house, &view, p, 0.0), Some(stud.key));
    }

    #[test]
    fn a_piece_pick_refuses_hostile_inputs() {
        let mut model = ArchModel::default();
        let wall = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2);
        let id = wall.id;
        model.push_wall(wall);
        model.frame = Some(cadcraft_doc::arch::FrameSettings { enabled: true, ..Default::default() });
        let house = HouseFrame::make(&model, None);
        let view = ArchView { wall: Some(id), framing: true, ..Default::default() };
        let blank = ArchView { framing: true, ..Default::default() };

        assert_eq!(piece_in_view(&model, &house, &view, Vec2::new(f64::NAN, 0.0), 0.0), None);
        assert_eq!(piece_in_view(&model, &house, &view, Vec2::new(2.0, 1.0), f64::NAN), None);
        assert_eq!(piece_in_view(&model, &house, &view, Vec2::new(2.0, 1.0), -1.0), None);
        assert_eq!(piece_in_view(&model, &house, &blank, Vec2::new(2.0, 1.0), 1.0), None);
    }

    #[test]
    fn a_piece_score_prefers_inside_then_smaller_then_nearer() {
        assert_eq!(face_distance([5.0, 5.0], [0.0, 10.0, 0.0, 10.0]), 0.0);
        assert!((face_distance([-1.0, 5.0], [0.0, 10.0, 0.0, 10.0]) - 1.0).abs() < 1e-12);
        assert!((face_distance([5.0, -2.0], [0.0, 10.0, 0.0, 10.0]) - 2.0).abs() < 1e-12);
        assert!((face_distance([-1.0, -1.0], [0.0, 10.0, 0.0, 10.0]) - std::f64::consts::SQRT_2).abs() < 1e-12);

        assert!(better_piece((0, 1.0, 0.0), (0, 2.0, 2.0)));
        assert!(!better_piece((0, 1.0, 5.0), (0, 1.0, 2.0)));
        assert!(better_piece((0, 1.0, 2.0), (0, 1.0, 5.0)));
        assert!(!better_piece((1, 5.0, 0.0), (0, 100.0, 100.0)));
    }

    #[test]
    fn said_puts_the_reason_under_a_wall() {
        let g = said(ViewGeometry { error: Some("no studs".into()), extent: [1.0, 2.0, 3.0, 4.0], ..Default::default() }, 0.25, ArchId(7));
        assert_eq!(g.error.as_deref(), Some("no studs"));
        assert_eq!(g.labels.len(), 1);
        assert_eq!(g.labels[0].text, "no studs");
        assert_eq!(g.labels[0].layer, LAYER_ELEV_TAG.to_string());
        assert!(g.extent[3] > 0.0);
    }

    #[test]
    fn notice_waits_for_lines_and_then_adds_one() {
        let mut g = ViewGeometry::default();
        notice(&mut g, &ArchView::default(), Some("one".into()));
        assert!(g.labels.is_empty());

        g.lines.push(ViewLine { a: [0.0, 0.0], b: [1.0, 0.0], ..Default::default() });
        g.extent = [0.0, 0.0, 1.0, 0.0];
        notice(&mut g, &ArchView::default(), Some("one".into()));
        assert_eq!(g.labels.len(), 2);
        assert_eq!(g.labels[0].text, "one");
        assert_eq!(g.labels[1].text, NOTICE);
        assert!(g.extent[1] < 0.0);
    }
}
