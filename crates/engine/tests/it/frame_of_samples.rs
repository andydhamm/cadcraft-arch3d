//! The frames of the walls and the floors of every sample house: no piece stands in another one or in an opening, every
//! upright stands on something and every joist rests on something at both ends, and every wall has a frame or a reason
//! for none.

use std::path::Path;

use cadcraft_arch::frame::{Framed, HouseFrame, Member, MemberRole};
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{FrameSettings, LumberStandard, OpeningTop};
use cadcraft_engine::Session;
use cadcraft_geom::Vec2;
use serde_json::Value;

/// The house a list of commands builds; `None` for a file that holds something else.
fn built(path: &Path) -> Option<ArchModel> {
    let file: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut s = Session::new();
    for step in file.as_array()? {
        let id = step["cmd"].as_str().unwrap_or_default();
        // Pictures and files are no part of the house.
        if !["render", "export", "sunstudy", "illuminance", "build3d"].contains(&id) {
            let _ = s.execute(id, &step["params"]);
        }
    }
    Some(s.doc().unwrap().arch.clone())
}

/// The foot and the top of `x` over `p`.
fn heights(x: &Member, p: Vec2) -> (f64, f64) {
    let z = |[a, b, c]: [f64; 3]| a * p.x + b * p.y + c;
    x.board.tilt.map_or(x.board.z, |[foot, top]| (z(foot), z(top)))
}

/// What the rings `a` and `b` have in common.
fn common(a: &[Vec2], b: &[Vec2]) -> Vec<Vec2> {
    let mut out = a.to_vec();
    for (p, q) in b.iter().zip(b.iter().cycle().skip(1)) {
        let off = |v: Vec2| (*q - *p).normalized().cross(v - *p);
        let from = std::mem::take(&mut out);
        for (v, w) in from.iter().zip(from.iter().cycle().skip(1)) {
            let (d, e) = (off(*v), off(*w));
            if d >= 0.0 {
                out.push(*v);
            }
            if (d >= 0.0) != (e >= 0.0) {
                out.push(v.lerp(*w, d / (d - e)));
            }
        }
    }
    out
}

/// How thick what two members have in common is, in plan and upright.
fn shared(a: &Member, b: &Member) -> (f64, f64) {
    let ring = common(&a.board.ring, &b.board.ring);
    if ring.len() < 3 {
        return (0.0, 0.0);
    }
    let round: f64 = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(p, q)| p.dist(*q)).sum();
    let twice: f64 = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(p, q)| p.cross(*q)).sum();
    let mid = ring.iter().fold(Vec2::ZERO, |s, p| s + *p) / ring.len() as f64;
    let deep = |p: Vec2| {
        let ((f, t), (g, u)) = (heights(a, p), heights(b, p));
        t.min(u) - f.max(g)
    };
    (twice.abs() / round.max(1e-9), ring.iter().copied().chain([mid]).map(deep).fold(f64::NEG_INFINITY, f64::max))
}

/// A member with the corners of the box round it in plan.
fn boxed(x: Member) -> (Member, Vec2, Vec2) {
    let corner = |f: fn(f64, f64) -> f64, from: f64| x.board.ring.iter().fold(Vec2::new(from, from), |a, p| Vec2::new(f(a.x, p.x), f(a.y, p.y)));
    let (lo, hi) = (corner(f64::min, f64::MAX), corner(f64::max, f64::MIN));
    (x, lo, hi)
}

/// The last centimetres of a joist at both its ends and a little past them, in plan.
fn ends(x: &Member) -> [Vec<Vec2>; 2] {
    let d = x.board.along;
    let extent = |d: Vec2| x.board.ring.iter().map(|p| p.dot(d)).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    let ((u, v), (s, t)) = (extent(d), extent(d.perp()));
    let cut = |a: f64, b: f64| [(a, s), (b, s), (b, t), (a, t)].map(|(u, s)| d * u + d.perp() * s).to_vec();
    [cut(u - 2e-3, u + 0.02), cut(v - 0.02, v + 2e-3)]
}

/// Whether the end of the joist `a` lies on `b` or against it.
fn touches(end: &[Vec2], a: &Member, (b, r, s): (&Member, Vec2, Vec2)) -> bool {
    if end.iter().all(|p| p.x < r.x - 0.01 || p.x > s.x + 0.01 || p.y < r.y - 0.01 || p.y > s.y + 0.01) {
        return false;
    }
    let ((f, t), (g, u)) = (a.board.z, b.board.z);
    ((u - f).abs() < 2e-3 || t.min(u) - f.max(g) > 0.01) && common(end, &b.board.ring).len() >= 3
}

fn problems(name: &str, m: &ArchModel) -> Vec<String> {
    let frame = HouseFrame::make(m, None);
    let mut out = Vec::new();
    let mut all: Vec<(Member, Vec2, Vec2)> = Vec::new();
    for w in &m.walls {
        let list = frame.wall(w.id).map(|f| f.to_vec()).unwrap_or_default();
        let why = frame.unframed(m, w);
        if list.is_empty() == why.is_none() || why == Some("covered") {
            out.push(format!("{name}: w{} has {} pieces, reason {why:?}", w.id.0, list.len()));
        }
        let dir = (w.end - w.start).normalized();
        for x in &list {
            let on = x.board.ring.iter().map(|p| (*p - w.start).dot(dir)).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
            let mid = heights(x, w.start + dir * ((on.0 + on.1) / 2.0));
            for o in m.openings.iter().filter(|o| o.host == w.id && o.top != OpeningTop::Roof) {
                let foot = m.levels.iter().find(|l| l.index == w.base_level).map_or(0.0, |l| l.elevation)
                    + o.sill
                    + cadcraft_arch::floor::opening_offset(m, w, o);
                let wide = on.1.min(o.offset + o.width / 2.0) - on.0.max(o.offset - o.width / 2.0);
                let high = mid.1.min(foot + o.height) - mid.0.max(foot);
                if wide > 1e-3 && high > 1e-3 {
                    out.push(format!("{name}: {} stands {wide:.3} by {high:.3} in o{}", x.key, o.id.0));
                }
            }
        }
        all.extend(list.into_iter().map(boxed));
    }
    let of_floors = frame.members().filter(|x| matches!(x.key.host.framed, Framed::Floor | Framed::Level));
    all.extend(of_floors.cloned().map(boxed));
    for (i, (a, p, q)) in all.iter().enumerate() {
        let in_a_wall = a.key.host.framed == Framed::Wall;
        let upright =
            in_a_wall && !matches!(a.key.role, MemberRole::Plate | MemberRole::Header | MemberRole::Filler | MemberRole::Sill | MemberRole::Blocking);
        let mut stands = false;
        for (j, (b, r, s)) in all.iter().enumerate() {
            if i == j || p.x > s.x || r.x > q.x || p.y > s.y || r.y > q.y {
                continue;
            }
            let (thick, deep) = shared(a, b);
            if j > i && thick > 1e-3 && deep > 1e-3 {
                out.push(format!("{name}: {} is {thick:.3} by {deep:.3} in {}", a.key, b.key));
            }
            stands |= upright && thick > 1e-3 && a.board.ring.iter().any(|p| (heights(a, *p).0 - heights(b, *p).1).abs() < 1.5e-3);
        }
        if upright && !stands {
            out.push(format!("{name}: {} stands on nothing", a.key));
        }
        if a.key.role == MemberRole::Joist {
            let bare = ends(a).iter().filter(|e| !all.iter().any(|(b, r, s)| b.key != a.key && touches(e, a, (b, *r, *s)))).count();
            let hung = |b: &cadcraft_doc::arch::Beam| ends(a).iter().any(|e| common(e, &b.outline()).len() >= 3);
            if bare > 0 && !m.beams.iter().any(hung) {
                out.push(format!("{name}: {bare} ends of {} rest on nothing", a.key));
            }
        }
    }
    out
}

#[test]
fn every_sample_house_has_a_frame_without_faults() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/arch3d/showcase");
    let mut files: Vec<_> =
        std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    let mut found = Vec::new();
    let mut framed = 0;
    for path in &files {
        let Some(mut m) = built(path) else { continue };
        for standard in [LumberStandard::NorthAmerican, LumberStandard::Metric] {
            m.frame = Some(FrameSettings { enabled: true, standard, ..Default::default() });
            // A few of each house are enough to see what is wrong with it.
            found.extend(problems(&path.file_stem().unwrap().to_string_lossy(), &m).into_iter().take(8));
            framed += HouseFrame::make(&m, None).members().count();
        }
    }
    assert!(found.is_empty(), "{} faults: {:#?}", found.len(), &found[..found.len().min(60)]);
    assert!(files.len() >= 8 && framed > 5000, "{framed} pieces in {} houses", files.len());
}

/// A lower roof leans on the wall under an upper storey: that wall ends where the storey stands on it, not up at the
/// roof beside it.
#[test]
fn a_wall_under_another_storey_ends_at_its_foot() {
    let mut s = Session::new();
    let ring = serde_json::json!([[0, 0], [8, 0], [8, 6], [0, 6]]);
    for (id, params) in [
        ("wall", serde_json::json!({ "points": ring, "closed": true, "exterior": true, "height": 2.7 })),
        ("level", serde_json::json!({ "above": 0, "name": "Upper" })),
        ("wall", serde_json::json!({ "points": ring, "closed": true, "exterior": true, "height": 2.7, "level": "Upper" })),
        ("wall", serde_json::json!({ "points": [[8, 0], [14, 0], [14, 6], [8, 6]], "exterior": true, "height": 2.7, "level": 0 })),
        ("roofauto", serde_json::json!({ "level": "Upper" })),
        (
            "roofplane",
            serde_json::json!({ "polygon": [[8.1, -0.4], [14.4, -0.4], [14.4, 3], [8.1, 3]], "baseEdge": [8.1, -0.4, 14.4, -0.4], "pitch": 6, "level": 0 }),
        ),
        ("framing", serde_json::json!({ "enabled": true })),
    ] {
        s.execute(id, &params).unwrap();
    }
    let m = &s.doc().unwrap().arch;
    let top = |w: usize| HouseFrame::make(m, None).wall(m.walls[w].id).unwrap().iter().map(|x| x.board.z.1).fold(0.0, f64::max);
    let foot = cadcraft_arch::wall_top::wall_span(m, &m.walls[4]).unwrap().0;
    let joists = HouseFrame::make(m, None).joists(1).unwrap().z.0;
    assert!(joists < foot && (top(1) - joists).abs() < 1e-6, "{} {foot}", top(1));
    let found = problems("annex", m);
    assert!(found.is_empty(), "{found:#?}");
}
