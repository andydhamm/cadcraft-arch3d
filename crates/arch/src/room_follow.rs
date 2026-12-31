//! Rooms keep to the walls round them: when walls move or change thickness, every room that filled
//! a face of the old walls takes the face it became, and stays the same room (id, name, type,
//! heights, finishes).

use cadcraft_doc::arch::{ArchId, ArchModel, Room, RoomType};
use cadcraft_geom::{Mat3, Vec2, point_in_polygon};

use crate::room::{detect_rooms_at_level, wall_on_level};

/// How closely a room's outline must match a face of the walls to be that face, in metres.
const SAME: f64 = 1e-6;
/// Sample points across a face when faces are compared.
const GRID: usize = 16;
/// How far from a wall's face an edge's middle may lie to run along that wall (a curved wall's
/// face is drawn as chords).
const ALONG: f64 = 0.02;

/// Whether two closed rings have the same corners, wherever each one starts and whichever way it runs.
pub fn same_ring(a: &[Vec2], b: &[Vec2]) -> bool {
    let n = a.len();
    let at = |ring: &[Vec2], i: usize| ring.get(i % n.max(1)).copied().unwrap_or(Vec2::ZERO);
    let turned = |s: usize, back: bool| (0..n).all(|i| at(a, i).near(at(b, if back { s + n - i } else { s + i }), SAME));
    n > 2 && n == b.len() && (0..n).any(|s| turned(s, false) || turned(s, true))
}

/// Whether `room` fills a face of the walls on its level (Room Detect made it, or could have).
/// A stored room may have been detected from the walls as drawn, demolished ones included, or
/// from the walls that stay (the `After` copy): it fills a face in either picture.
pub fn fills_a_face(model: &ArchModel, room: &Room) -> bool {
    if detect_rooms_at_level(model, room.level).iter().any(|f| same_ring(&f.polygon, &room.polygon)) {
        return true;
    }
    crate::stage::at_stage(model, crate::stage::Stage::After)
        .is_some_and(|after| detect_rooms_at_level(&after, room.level).iter().any(|f| same_ring(&f.polygon, &room.polygon)))
}

/// The walls whose faces `room`'s outline runs along, in either picture: the walls as drawn,
/// and the walls that stay (the `After` copy). A room detected from the walls as drawn is
/// bounded by a demolished wall the `After` picture does not have, and one detected after the
/// mark is not; asking both pictures keeps the two questions — [`fills_a_face`] and this —
/// answered the same way.
pub fn bounding_walls(model: &ArchModel, room: &Room) -> Vec<ArchId> {
    let mut out = bounding_walls_in(model, room);
    if let Some(after) = crate::stage::at_stage(model, crate::stage::Stage::After) {
        for w in bounding_walls_in(&after, room) {
            if !out.contains(&w) {
                out.push(w);
            }
        }
    }
    out
}

/// The walls of `model` whose faces `room`'s outline runs along, in that picture alone.
fn bounding_walls_in(model: &ArchModel, room: &Room) -> Vec<ArchId> {
    let n = room.polygon.len();
    let mids: Vec<Vec2> = (0..n).filter_map(|i| Some(room.polygon.get(i)?.lerp(*room.polygon.get((i + 1) % n)?, 0.5))).collect();
    let along = |w: &cadcraft_doc::Wall| {
        w.path().is_some_and(|path| mids.iter().any(|p| path.point(path.project(*p).0, 0.0).dist(*p) <= w.thickness / 2.0 + ALONG))
    };
    model.walls.iter().filter(|w| wall_on_level(model, w, room.level) && along(w)).map(|w| w.id).collect()
}

fn inside(room: &Room, p: Vec2) -> bool {
    point_in_polygon(&room.polygon, p) && !room.holes.iter().any(|h| point_in_polygon(h, p))
}

fn area(room: &Room) -> f64 {
    crate::area::interior_area(room)
}

/// Points spread over `room`.
fn samples(room: &Room) -> Vec<Vec2> {
    let (mut lo, mut hi) = (Vec2::new(f64::INFINITY, f64::INFINITY), Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY));
    for p in &room.polygon {
        lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
    }
    let step = |i: usize| (i as f64 + 0.5) / GRID as f64;
    let grid = (0..GRID * GRID).map(|i| Vec2::new(lo.x + (hi.x - lo.x) * step(i % GRID), lo.y + (hi.y - lo.y) * step(i / GRID)));
    grid.filter(|p| inside(room, *p)).chain(crate::label::label_point(&room.polygon, &room.holes)).collect()
}

/// How much of `now` and the area `pts` cover (`was`) is shared: 0 to 1.
fn overlap(pts: &[Vec2], was: f64, now: &Room) -> f64 {
    let shared = pts.iter().filter(|p| inside(now, **p)).count() as f64 / pts.len().max(1) as f64 * was;
    let all = was + area(now) - shared;
    if shared > 0.0 && all > 0.0 { shared / all } else { 0.0 }
}

/// One picture of the walls: the drawing as it stands, or the `After` copy of it.
struct Picture<'a> {
    before: &'a ArchModel,
    faces: Vec<Room>,
    now_faces: Vec<Room>,
}

/// Fit the rooms of `model` to its walls, which were those of `before`. `moved` tells the walls that
/// went as one piece by a transform, so a room inside them is looked for where they took it.
///
/// A room drawn free of the walls, an Open Below room, and a room whose face is gone stay as they are.
/// The rooms' areas are worked out again. Returns the rooms whose outline changed.
pub fn rooms_follow(model: &mut ArchModel, before: &ArchModel, moved: Option<(&[ArchId], &Mat3)>) -> Vec<ArchId> {
    // A stored room fills a face in either picture of `before`: the walls as drawn (a room
    // detected before the mark, divided by a demolished wall) or the After copy (a room
    // roomdetect made after it, divided by the walls that stay). It follows the face it
    // becomes in that same picture of `model`. The stored rooms themselves are written
    // back into `model`, as before.
    let before_stage = crate::stage::at_stage(before, crate::stage::Stage::After);
    let model_stage = crate::stage::at_stage(model, crate::stage::Stage::After);
    let mut levels: Vec<u32> = before.rooms.iter().map(|r| r.level).collect();
    levels.sort_unstable();
    levels.dedup();
    // Faces first, while `model` is borrowed for its own After copy; the rooms are
    // then written back into it.
    let mut pics: Vec<(u32, Vec<Picture<'_>>)> = Vec::new();
    for &level in &levels {
        let mut level_pics = vec![Picture { before, faces: detect_rooms_at_level(before, level), now_faces: detect_rooms_at_level(model, level) }];
        if let (Some(before_after), Some(model_after)) = (&before_stage, &model_stage) {
            level_pics.push(Picture {
                before: before_after,
                faces: detect_rooms_at_level(before_after, level),
                now_faces: detect_rooms_at_level(model_after, level),
            });
        }
        pics.push((level, level_pics));
    }
    let mut changed = Vec::new();
    for (level, level_pics) in &pics {
        changed.extend(follow_on(model, before, level_pics, *level, moved));
    }
    crate::area::refresh_areas(model);
    changed
}

fn follow_on(model: &mut ArchModel, before: &ArchModel, pics: &[Picture<'_>], level: u32, moved: Option<(&[ArchId], &Mat3)>) -> Vec<ArchId> {
    // How well each room fits each new face, best first: a room that fills a face in a
    // picture of `before` is matched only against the faces of that picture in `model`.
    let mut fits: Vec<(f64, ArchId, usize, usize)> = Vec::new();
    for room in before.rooms.iter().filter(|r| r.level == level && r.room_type != RoomType::OpenBelow) {
        if model.room(room.id).is_none_or(|r| r.polygon != room.polygon) {
            continue;
        }
        for (pi, pic) in pics.iter().enumerate() {
            if !pic.faces.iter().any(|f| same_ring(&f.polygon, &room.polygon)) {
                continue;
            }
            let mut pts = samples(room);
            if let Some((walls, m)) = moved
                && bounding_walls_in(pic.before, room).iter().all(|w| walls.contains(w))
            {
                pts.iter_mut().for_each(|p| *p = m.apply(*p));
            }
            let was = area(room);
            fits.extend(pic.now_faces.iter().enumerate().map(|(i, f)| (overlap(&pts, was, f), room.id, pi, i)).filter(|(fit, ..)| *fit > 0.0));
        }
    }
    fits.sort_by(|a, b| b.0.total_cmp(&a.0));
    let wells: Vec<Vec<Vec2>> =
        model.rooms.iter().filter(|r| r.level == level && r.room_type == RoomType::OpenBelow).map(|r| r.polygon.clone()).collect();
    let (mut rooms_done, mut faces_done, mut changed) = (Vec::new(), Vec::new(), Vec::new());
    for (_, id, pi, i) in fits {
        if rooms_done.contains(&id) || faces_done.contains(&(pi, i)) {
            continue;
        }
        rooms_done.push(id);
        faces_done.push((pi, i));
        let (Some(face), Some(room)) = (pics.get(pi).and_then(|p| p.now_faces.get(i)), model.rooms.iter_mut().find(|r| r.id == id)) else { continue };
        // The holes of stair wells are the wells', wherever they are now, not the walls'.
        let in_face = |w: &&Vec<Vec2>| cadcraft_geom::region::interior_point(w).is_some_and(|p| point_in_polygon(&face.polygon, p));
        let mut holes: Vec<Vec<Vec2>> = wells.iter().filter(in_face).cloned().collect();
        holes.extend(face.holes.iter().filter(|h| !wells.iter().any(|w| same_ring(w, h))).cloned());
        if !same_ring(&room.polygon, &face.polygon) {
            room.polygon = face.polygon.clone();
            changed.push(id);
        } else if room.holes.len() == holes.len() && holes.iter().all(|h| room.holes.iter().any(|o| same_ring(h, o))) {
            continue;
        } else {
            changed.push(id);
        }
        room.holes = holes;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::Wall;

    fn v(x: f64, y: f64) -> Vec2 {
        Vec2::new(x, y)
    }

    /// A 10 by 8 box with a wall across it at `x`: rooms Left and Right.
    fn two_rooms(x: f64) -> ArchModel {
        let mut m = ArchModel::default();
        m.ensure_ground_level();
        for (a, b, t) in [
            (v(0.0, 0.0), v(10.0, 0.0), 0.2),
            (v(10.0, 0.0), v(10.0, 8.0), 0.2),
            (v(10.0, 8.0), v(0.0, 8.0), 0.2),
            (v(0.0, 8.0), v(0.0, 0.0), 0.2),
            (v(x, 0.0), v(x, 8.0), 0.1),
        ] {
            m.push_wall(Wall::new(a, b, t));
        }
        for mut r in detect_rooms_at_level(&m, 0) {
            r.name = if inside(&r, v(0.5, 1.0)) { "Left".into() } else { "Right".into() };
            r.ceiling_height = Some(3.0);
            m.push_room(r);
        }
        assert_eq!(m.rooms.len(), 2);
        m
    }

    fn area_of(m: &ArchModel, name: &str) -> f64 {
        area(m.rooms.iter().find(|r| r.name == name).unwrap())
    }

    #[test]
    fn rooms_stay_themselves_when_the_wall_between_them_passes_the_middle_of_one() {
        let was = two_rooms(5.0);
        let mut m = was.clone();
        for w in m.walls.iter_mut().filter(|w| w.id == ArchId(4)) {
            (w.start.x, w.end.x) = (1.5, 1.5);
        }
        assert_eq!(rooms_follow(&mut m, &was, None).len(), 2);
        assert!((area_of(&m, "Left") - 1.35 * 7.8).abs() < 1e-6, "{}", area_of(&m, "Left"));
        assert!((area_of(&m, "Right") - 8.35 * 7.8).abs() < 1e-6, "{}", area_of(&m, "Right"));
        assert_eq!(
            m.rooms.iter().map(|r| (r.id, r.ceiling_height)).collect::<Vec<_>>(),
            was.rooms.iter().map(|r| (r.id, r.ceiling_height)).collect::<Vec<_>>()
        );
        assert!((m.rooms[0].interior_area - area(&m.rooms[0])).abs() < 1e-9, "the stored areas follow");
    }

    #[test]
    fn a_thicker_wall_takes_from_both_rooms_and_a_free_room_stays() {
        let mut was = two_rooms(5.0);
        was.push_room(Room { name: "Free".into(), polygon: vec![v(20.0, 0.0), v(22.0, 0.0), v(22.0, 2.0)], ..Room::default() });
        let mut m = was.clone();
        m.walls[4].thickness = 0.3;
        assert_eq!(rooms_follow(&mut m, &was, None).len(), 2);
        assert!((area_of(&m, "Left") - 4.75 * 7.8).abs() < 1e-6);
        assert_eq!(m.rooms[2].polygon, was.rooms[2].polygon);
    }

    #[test]
    fn rooms_go_with_walls_moved_right_past_where_they_were() {
        let was = two_rooms(4.0);
        let mut m = was.clone();
        let all: Vec<ArchId> = m.walls.iter().map(|w| w.id).collect();
        let shift = Mat3::translate(v(6.5, 0.0));
        for w in &mut m.walls {
            (w.start, w.end) = (shift.apply(w.start), shift.apply(w.end));
        }
        assert_eq!(rooms_follow(&mut m, &was, Some((&all, &shift))).len(), 2);
        for (r, o) in m.rooms.iter().zip(&was.rooms) {
            let want: Vec<Vec2> = o.polygon.iter().map(|p| shift.apply(*p)).collect();
            assert!(same_ring(&r.polygon, &want), "{} went elsewhere", r.name);
        }
    }

    #[test]
    fn nothing_changes_when_no_wall_did_and_a_stair_well_stays_a_hole() {
        let mut was = two_rooms(5.0);
        let well = vec![v(7.0, 3.0), v(8.0, 3.0), v(8.0, 5.0), v(7.0, 5.0)];
        was.push_room(Room { name: "Open Below".into(), room_type: RoomType::OpenBelow, polygon: well.clone(), ..Room::default() });
        for r in was.rooms.iter_mut().filter(|r| r.name == "Right") {
            r.holes.push(well.clone());
        }
        let mut m = was.clone();
        assert_eq!(rooms_follow(&mut m, &was, None), Vec::new());
        m.walls[4].thickness = 0.2;
        rooms_follow(&mut m, &was, None);
        assert_eq!(m.rooms.iter().find(|r| r.name == "Right").unwrap().holes, vec![well]);
    }

    #[test]
    fn rooms_detected_before_a_demolish_mark_follow_in_the_walls_as_drawn() {
        // Rooms made while the divider stood, then the divider marked demolish: the rooms
        // fill faces of the walls as drawn, not of the After copy, and follow from there.
        let mut was = two_rooms(4.0);
        was.set_status("wall", ArchId(4), Some(cadcraft_doc::arch::ObjectStatus::Demolish));
        let mut m = was.clone();
        let all: Vec<ArchId> = m.walls.iter().map(|w| w.id).collect();
        let shift = Mat3::translate(v(6.5, 0.0));
        for w in &mut m.walls {
            (w.start, w.end) = (shift.apply(w.start), shift.apply(w.end));
        }
        assert_eq!(rooms_follow(&mut m, &was, Some((&all, &shift))).len(), 2);
        for (r, o) in m.rooms.iter().zip(&was.rooms) {
            let want: Vec<Vec2> = o.polygon.iter().map(|p| shift.apply(*p)).collect();
            assert!(same_ring(&r.polygon, &want), "{} went elsewhere", r.name);
        }
        // A small move needs no `moved` hint: the raw faces still overlap.
        let mut m = was.clone();
        m.walls[1].start.x -= 1.0;
        m.walls[1].end.x -= 1.0;
        m.walls[0].end.x -= 1.0;
        m.walls[2].start.x -= 1.0;
        assert_eq!(rooms_follow(&mut m, &was, None).len(), 1, "only the east room takes the wall");
        assert!((area_of(&m, "Right") - (area_of(&was, "Right") - 7.8)).abs() < 1e-6, "the east room takes the wall: {}", area_of(&m, "Right"));
        assert_eq!(area_of(&m, "Left"), area_of(&was, "Left"), "the west room is untouched");
    }

    #[test]
    fn a_room_whose_walls_are_gone_and_odd_rings_are_left_alone() {
        let was = two_rooms(5.0);
        let mut m = was.clone();
        m.walls.clear();
        assert_eq!(rooms_follow(&mut m, &was, None), Vec::new());
        assert_eq!(m.rooms[0].polygon, was.rooms[0].polygon);
        assert!(!same_ring(&[], &[]));
        assert!(!same_ring(&[v(0.0, 0.0); 3], &[v(f64::NAN, 0.0); 3]));
        let ring = [v(0.0, 0.0), v(1.0, 0.0), v(0.0, 1.0)];
        assert!(same_ring(&ring, &[v(0.0, 1.0), v(1.0, 0.0), v(0.0, 0.0)]));
    }
}
