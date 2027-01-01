//! Where a scene is indoors. The sky's light does not reach a room as it does the open air; the raster
//! view gives a room a small, nearly colourless share of it, about what windows let in. The path tracer
//! finds this by itself. The rooms are the document's ([`cadcraft_arch3d::spaces`]), not guessed from
//! what is drawn.

use crate::types::{ArchId, Scene3d};
use cadcraft_arch3d::probe::part_of;
use std::collections::{BTreeMap, BTreeSet};

/// The most spaces and outline edges a frame carries (`RoomsU` in lit.wgsl): within the 16 KiB every
/// adapter gives a uniform block.
pub const MAX_ROOMS: usize = 128;
pub const MAX_EDGES: usize = 512;
/// Bytes of the `RoomsU` block.
pub const ROOMS_UNIFORM_SIZE: u64 = 16 * (1 + 3 * MAX_ROOMS + MAX_EDGES) as u64;
/// How far a room reaches into the walls around it, so that what stands in a thin wall is indoors.
const INTO_WALLS: f32 = 0.10;
/// The share of the sky's light that reaches a surface in a room, with what walls and floors pass on of
/// it and of the sun, which the raster view does not follow.
pub const SHARE: f32 = 0.2;

/// The spaces of a scene that have a ceiling in the picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Indoors {
    /// `[lowest, first edge, edges, the box of the whole room]` of each space.
    rooms: Vec<[f32; 4]>,
    /// The plan box of each, `[x0, y0, x1, y1]`, then those of the rooms that are more than one space.
    boxes: Vec<[f32; 4]>,
    /// The ceiling of each: how it rises along x and y, and its height at the box's first corner.
    ceilings: Vec<[f32; 4]>,
    /// The outlines, `[ax, ay, bx, by]`, in no order: a place is inside where a line from it crosses an
    /// odd number of them.
    edges: Vec<[f32; 4]>,
    /// The room of each space, in the order of `rooms`: the probe texture's first row maps a
    /// space index (`room_at` in lit.wgsl) to its room's grid by this.
    room_of: Vec<ArchId>,
}

/// The rooms of `drawn` that are open to whoever looks from `eye`: a wall that `whole` has round them is cut away, and
/// `eye` is outside. Such a room is a model one looks into, by the light that falls in where the wall was; the light of
/// the closed room beside the sun on its floor would be black.
pub fn opened(drawn: &Scene3d, whole: &Scene3d, eye: [f64; 3]) -> Vec<ArchId> {
    let wall = |m: &&crate::types::Mesh| cadcraft_arch3d::probe::part_of(m) == "wall";
    let there: std::collections::HashSet<ArchId> = drawn.meshes.iter().filter(wall).map(|m| m.object).collect();
    let gone: Vec<_> = whole.meshes.iter().filter(wall).filter(|m| !there.contains(&m.object)).map(crate::types::Mesh::bounds).collect();
    let within = eye_room(drawn, eye);
    let mut out: Vec<ArchId> = Vec::new();
    for space in drawn.spaces.iter().filter(|s| Some(s.room) != within) {
        // Along a part of an edge, not only at a corner.
        let beside = |b: &cadcraft_arch3d::Bounds3, e: &[f64; 4]| {
            let shared = |k: usize| (e[k].max(e[k + 2]).min(b.max[k] + BESIDE) - e[k].min(e[k + 2]).max(b.min[k] - BESIDE)).max(-1.0);
            let (x, y) = (shared(0), shared(1));
            x >= 0.0 && y >= 0.0 && x.hypot(y) > 2.0 * BESIDE + 0.1 && b.max[2] > space.low + 0.3
        };
        if !out.contains(&space.room) && gone.iter().any(|b| space.edges.iter().any(|e| beside(b, e))) {
            out.push(space.room);
        }
    }
    out
}

/// How near to the edge of a room the box of a wall beside it is (m).
const BESIDE: f64 = 0.06;

/// The room that `eye` is in.
pub fn eye_room(scene: &Scene3d, eye: [f64; 3]) -> Option<ArchId> {
    let [x, y, z] = eye;
    scene.spaces.iter().find(|s| s.holds(cadcraft_geom::Vec2::new(x, y), z)).map(|s| s.room)
}

impl Indoors {
    /// The spaces of `scene` whose room has a ceiling in it that `clip` leaves in the picture, the largest
    /// first where there are more than a frame carries.
    pub fn of(scene: &Scene3d, clip: Option<[[f32; 3]; 2]>) -> Self {
        Self::at_most(scene, clip, [MAX_ROOMS, MAX_EDGES])
    }

    /// All spaces of `scene` whose room has a ceiling in it, however many: for [`Indoors::holds`], not for a frame.
    pub fn all(scene: &Scene3d) -> Self {
        Self::at_most(scene, None, [usize::MAX; 2])
    }

    fn at_most(scene: &Scene3d, clip: Option<[[f32; 3]; 2]>, [rooms, edges]: [usize; 2]) -> Self {
        let shows = |m: &&crate::types::Mesh| part_of(m) == "ceiling" && clip.is_none_or(|[_, hi]| f64::from(hi[2]) >= f64::from(m.bounds().min[2]));
        let ceiled: BTreeSet<_> =
            if scene.spaces.is_empty() { BTreeSet::new() } else { scene.meshes.iter().filter(shows).map(|m| m.object).collect() };
        let mut found = Vec::new();
        for s in scene.spaces.iter().filter(|s| ceiled.contains(&s.room)) {
            let ends = || s.edges.iter().flat_map(|e| [[e[0], e[1]], [e[2], e[3]]]);
            let least = |k: usize| ends().map(|p| p[k]).fold(f64::INFINITY, f64::min) - f64::from(INTO_WALLS);
            let most = |k: usize| ends().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) + f64::from(INTO_WALLS);
            let plan = [least(0), least(1), most(0), most(1)];
            let [a, b, c] = s.ceiling;
            found.push((s, plan, [a, b, a * plan[0] + b * plan[1] + c, 0.0]));
        }
        let area = |p: &[f64; 4]| (p[2] - p[0]) * (p[3] - p[1]);
        found.sort_by(|a, b| area(&b.1).total_cmp(&area(&a.1)));
        let mut out = Self::default();
        // The slopes of one ceiling begin at one floor; the passages through a room's walls do not.
        let mut whole: BTreeMap<(ArchId, u64), ([f64; 4], Vec<usize>)> = BTreeMap::new();
        for (s, plan, ceiling) in found {
            if out.rooms.len() < rooms && out.edges.len() + s.edges.len() <= edges {
                let of_room = whole.entry((s.room, s.low.to_bits())).or_insert((plan, Vec::new()));
                let [a, b] = [of_room.0, plan];
                of_room.0 = [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
                of_room.1.push(out.rooms.len());
                out.rooms.push([s.low as f32, out.edges.len() as f32, s.edges.len() as f32, out.rooms.len() as f32]);
                out.room_of.push(s.room);
                out.boxes.push(plan.map(|v| v as f32));
                out.ceilings.push(ceiling.map(|v| v as f32));
                out.edges.extend(s.edges.iter().map(|e| e.map(|v| v as f32)));
            }
        }
        for (plan, parts) in whole.into_values().filter(|(_, parts)| parts.len() > 1) {
            if out.boxes.len() < rooms {
                for part in parts {
                    if let Some(room) = out.rooms.get_mut(part) {
                        room[3] = out.boxes.len() as f32;
                    }
                }
                out.boxes.push(plan.map(|v| v as f32));
            }
        }
        out
    }

    /// True when `p` is in a room. The same test as `indoors` in lit.wgsl.
    pub fn holds(&self, p: [f32; 3]) -> bool {
        self.rooms.iter().zip(&self.boxes).zip(&self.ceilings).any(|((r, b), c)| {
            if p[2] < r[0] || p[0] < b[0] || p[1] < b[1] || p[0] > b[2] || p[1] > b[3] || p[2] > c[0] * (p[0] - b[0]) + c[1] * (p[1] - b[1]) + c[2] {
                return false;
            }
            let mut inside = false;
            for e in self.edges.iter().skip(r[1] as usize).take(r[2] as usize) {
                let (dx, dy) = (e[2] - e[0], e[3] - e[1]);
                let t = (((p[0] - e[0]) * dx + (p[1] - e[1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
                if (p[0] - e[0] - t * dx).hypot(p[1] - e[1] - t * dy) < INTO_WALLS {
                    return true;
                }
                if (e[1] > p[1]) != (e[3] > p[1]) && p[0] < e[0] + (p[1] - e[1]) / dy * dx {
                    inside = !inside;
                }
            }
            inside
        })
    }

    /// Whether `room` is indoors here, with a ceiling over it.
    pub fn has(&self, room: ArchId) -> bool {
        self.room_of.contains(&room)
    }

    /// The room of space `index` (the index `room_at` in lit.wgsl returns), or `None`.
    pub fn room_of(&self, index: usize) -> Option<ArchId> {
        self.room_of.get(index).copied()
    }

    /// The `RoomsU` block: how many spaces, then the arrays of spaces, boxes, ceilings and edges.
    pub fn words(&self) -> Vec<f32> {
        let mut out = vec![self.rooms.len() as f32, SHARE, INTO_WALLS, 0.0];
        for (list, most) in [(&self.rooms, MAX_ROOMS), (&self.boxes, MAX_ROOMS), (&self.ceilings, MAX_ROOMS), (&self.edges, MAX_EDGES)] {
            out.extend(list.iter().flatten());
            out.extend(std::iter::repeat_n(0.0, (most - list.len()) * 4));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{ArchId, ArchModel, Level, Opening, OpeningKind, Room, RoomType, Wall};
    use cadcraft_geom::Vec2;

    fn ring(r: [f64; 4]) -> Vec<Vec2> {
        [(0, 1), (2, 1), (2, 3), (0, 3)].map(|(x, y)| Vec2::new(r[x], r[y])).to_vec()
    }

    fn room(id: u32, level: u32, r: [f64; 4]) -> Room {
        Room { id: ArchId(id), level, polygon: ring(r), ..Default::default() }
    }

    fn model(rooms: Vec<Room>) -> ArchModel {
        ArchModel { rooms, levels: vec![Level::default()], ..Default::default() }
    }

    fn lamp(m: &mut ArchModel, name: &str, at: [f64; 2]) {
        let kind = cadcraft_arch::light::find_type(name).expect("a lamp of the catalogue");
        let id = ArchId(m.lights.len() as u32);
        m.lights.push(cadcraft_arch::light::fixture_from_type(id, &kind, Vec2::new(at[0], at[1])));
    }

    fn rooms_of(m: &ArchModel) -> Indoors {
        Indoors::of(&Scene3d::build(m), None)
    }

    /// The slopes of one ceiling are one room for what mirrors it; a passage through its wall is not.
    #[test]
    fn slopes_of_a_ceiling_share_the_box_of_their_room() {
        let space = |room: u32, x: [f64; 2], low: f64| {
            let edges = vec![[x[0], 0.0, x[1], 0.0], [x[1], 0.0, x[1], 4.0], [x[1], 4.0, x[0], 4.0], [x[0], 4.0, x[0], 0.0]];
            cadcraft_arch3d::spaces::Space { room: ArchId(room), edges, low, ..Default::default() }
        };
        let ceiling = |id: u32| crate::types::Mesh::new("ceiling", ArchId(id));
        let scene = Scene3d {
            meshes: vec![ceiling(1), ceiling(2)],
            spaces: vec![space(1, [0.0, 3.0], 0.0), space(1, [3.0, 5.0], 0.0), space(1, [5.0, 5.4], 0.85), space(2, [6.0, 7.0], 0.0)],
            ..Default::default()
        };
        let rooms = Indoors::of(&scene, None);
        let boxes: Vec<[f32; 4]> = rooms.rooms.iter().map(|r| rooms.boxes[r[3] as usize]).collect();
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);
        assert_eq!((rooms.rooms.len(), rooms.boxes.len()), (4, 5));
        assert!(near(boxes[0], [-0.1, -0.1, 5.1, 4.1]) && boxes[0] == boxes[1], "{boxes:?}");
        assert!(near(boxes[2], [5.9, -0.1, 7.1, 4.1]) && near(boxes[3], [4.9, -0.1, 5.5, 4.1]), "{boxes:?}");
        assert_eq!(rooms.words().len() as u64 * 4, ROOMS_UNIFORM_SIZE);
    }

    #[test]
    fn a_room_is_what_is_under_its_ceiling() {
        let mut m = model(vec![room(1, 0, [0.0, 0.0, 8.0, 8.0])]);
        m.rooms[0].polygon = [[4.0, 4.0], [4.0, 8.0], [0.0, 8.0], [0.0, 0.0], [8.0, 0.0], [8.0, 4.0]].map(|[x, y]| Vec2::new(x, y)).to_vec();
        let rooms = rooms_of(&m);
        assert_eq!(rooms.edges.len(), 6);
        for (p, want) in [
            ([1.0, 1.0, 1.0], true),
            ([1.0, 7.0, 1.0], true),
            ([7.0, 1.0, 2.35], true),
            ([6.0, 6.0, 1.0], false),
            ([-0.05, 2.0, 1.0], true),
            ([-0.2, 2.0, 1.0], false),
            ([1.0, 1.0, 2.6], false),
            ([1.0, 1.0, -0.5], false),
        ] {
            assert_eq!(rooms.holds(p), want, "{p:?}");
        }
        assert_eq!(rooms.words().len() as u64 * 4, ROOMS_UNIFORM_SIZE);
        const { assert!(ROOMS_UNIFORM_SIZE <= 16_384) };
        // Looked into from above, with the ceiling cut away, it is lit by the sky; so is a deck.
        assert_eq!(Indoors::of(&Scene3d::build(&m), Some([[-9.0; 3], [9.0, 9.0, 1.5]])), Indoors::default());
        m.rooms[0].room_type = RoomType::Deck;
        assert_eq!(rooms_of(&m), Indoors::default());
    }

    /// Lamps cut holes in ceilings: they leave no outdoor column under them and cost no room its place.
    #[test]
    fn the_holes_of_lamps_do_not_open_a_ceiling() {
        let mut m = model((0..12).map(|k| room(k, 0, [f64::from(k) * 5.0, 0.0, f64::from(k) * 5.0 + 4.8, 5.0])).collect());
        for k in 0..60u32 {
            let name = if k % 5 == 0 { "LED panel 600" } else { "Recessed pot light" };
            lamp(&mut m, name, [f64::from(k / 5) * 5.0 + 0.8 + 0.8 * f64::from(k % 5), 2.5]);
        }
        let scene = Scene3d::build(&m);
        let most = scene.meshes.iter().filter(|m| cadcraft_arch3d::probe::part_of(m) == "ceiling").map(|m| m.triangle_count()).max().unwrap_or(0);
        assert!(most > 60, "the ceilings do have holes: {most} triangles");
        let rooms = rooms_of(&m);
        assert_eq!((rooms.rooms.len(), rooms.edges.len()), (12, 48));
        for l in &m.lights {
            assert!(rooms.holds([l.position.x as f32, l.position.y as f32, 0.05]), "under the lamp at {:?}", l.position);
        }
    }

    /// Three layers of finish are one room, and more than 128 rooms leave out the smallest.
    #[test]
    fn rooms_are_counted_and_not_their_ceilings_parts() {
        let mut m = model((0..150).map(|k| room(k, 0, [f64::from(k) * 5.0, 0.0, f64::from(k) * 5.0 + 1.0 + f64::from(k) * 0.02, 5.0])).collect());
        m.rooms[149].ceiling_stack = cadcraft_arch::ceiling::stack::template("drywall").unwrap_or_default();
        let rooms = rooms_of(&m);
        assert_eq!(rooms.rooms.len(), MAX_ROOMS);
        assert!(rooms.holds([149.0 * 5.0 + 0.5, 2.0, 1.0]) && !rooms.holds([0.5, 2.0, 1.0]));
        assert!(Indoors::all(&Scene3d::build(&m)).holds([0.5, 2.0, 1.0]), "without a frame to fit in, all are there");
        // Outlines past the edges a frame carries: the largest rooms stay whole.
        let round = |k: u32, r: f64| {
            (0..200).map(|i| Vec2::new(f64::from(k) * 50.0, 0.0) + Vec2::from_angle(f64::from(i) * std::f64::consts::TAU / 200.0) * r).collect()
        };
        for (k, r) in [(0, 3.0), (1, 9.0), (2, 6.0)] {
            m.rooms[k as usize].polygon = round(k, r);
        }
        m.rooms.truncate(3);
        let rooms = rooms_of(&m);
        assert_eq!((rooms.rooms.len(), rooms.edges.len()), (2, 400));
        assert!(rooms.holds([50.0, 0.0, 1.0]) && rooms.holds([100.0, 0.0, 1.0]) && !rooms.holds([0.0, 0.0, 1.0]));
    }

    /// A room of 10 x 8 m at `at` whose ceiling follows a gable roof, its ridge along x.
    fn vaulted(at: [f64; 2]) -> ArchModel {
        let on = |x: f64, y: f64| Vec2::new(at[0] + x, at[1] + y);
        let mut m = model(vec![room(1, 0, [at[0] + 0.1, at[1] + 0.1, at[0] + 9.9, at[1] + 7.9])]);
        let corners = [on(0.0, 0.0), on(10.0, 0.0), on(10.0, 8.0), on(0.0, 8.0)];
        for k in 0..4 {
            let mut w = Wall::new(corners[k], corners[(k + 1) % 4], 0.2);
            (w.height, w.exterior) = (2.4, true);
            if k % 2 == 1 {
                w.roof_directive = cadcraft_doc::arch::RoofDirective::Gable;
            }
            m.push_wall(w);
        }
        m.rooms[0].flat_ceiling = false;
        let seed = cadcraft_doc::arch::Roof { pitch_rise: 6.0, pitch_run: 12.0, overhang: 0.5, thickness: 0.2, ..Default::default() };
        let roof = cadcraft_arch::roof::build_roof(&m, 0, &seed).expect("the gable builds");
        m.push_roof(roof);
        m
    }

    /// What a sloping ceiling costs depends neither on its lamps nor on where the house stands, and it
    /// takes no other room's place.
    #[test]
    fn lamps_and_distance_cost_a_sloping_ceiling_nothing() {
        let build = |at: [f64; 2], lamps: u32| {
            let mut m = vaulted(at);
            m.rooms
                .extend((0..4).map(|k| room(10 + k, 0, [at[0] + 20.0 + f64::from(k) * 4.0, at[1], at[0] + 23.0 + f64::from(k) * 4.0, at[1] + 3.0])));
            for k in 0..lamps {
                lamp(&mut m, "Recessed pot light", [at[0] + 0.9 + 2.0 * f64::from(k % 5), at[1] + 0.8 + 1.9 * f64::from(k / 5)]);
            }
            let scene = Scene3d::build(&m);
            (scene.meshes.iter().filter(|m| part_of(m) == "ceiling").map(|m| m.triangle_count()).sum::<usize>(), Indoors::of(&scene, None))
        };
        let (bare, plain) = build([0.0, 0.0], 0);
        assert!(plain.rooms.len() <= 6 && plain.edges.len() <= 24, "{} spaces, {} edges", plain.rooms.len(), plain.edges.len());
        for at in [[0.0, 0.0], [500.0, 700.0], [3000.0, -5000.0], [40_000.0, 60_000.0]] {
            for lamps in [0, 20] {
                let (triangles, rooms) = build(at, lamps);
                assert!(lamps == 0 || triangles > bare + 200, "the lamps do cut the ceiling");
                assert_eq!((rooms.rooms.len(), rooms.edges.len()), (plain.rooms.len(), plain.edges.len()), "{lamps} lamps at {at:?}");
                for k in 0..4 {
                    assert!(
                        rooms.holds([(at[0] + 21.5 + f64::from(k) * 4.0) as f32, (at[1] + 1.5) as f32, 1.0]),
                        "flat room {k}, {lamps} lamps at {at:?}"
                    );
                }
                // The slope rises 0.5 a metre from the walls at y 0 and 8 to the ridge at 4.
                for (y, z, want) in [(1.0, 2.4, true), (4.0, 3.9, true), (7.0, 2.4, true), (1.0, 3.6, false), (7.0, 3.6, false), (4.0, 5.0, false)] {
                    for x in [0.9, 2.9, 5.0] {
                        let p = [(at[0] + x) as f32, (at[1] + y) as f32, z];
                        assert_eq!(rooms.holds(p), want, "{x} {y} {z}, {lamps} lamps at {at:?}");
                    }
                }
            }
        }
    }

    /// The room under a skylight is indoors up to the glass, whatever the skylight's size, for the edges
    /// of the opening and of the glass.
    #[test]
    fn a_room_under_a_skylight_is_indoors() {
        use cadcraft_doc::arch::{Dormer, DormerKind};
        let plain = rooms_of(&vaulted([0.0, 0.0]));
        for size in [0.8, 2.0] {
            let mut m = vaulted([0.0, 0.0]);
            m.push_dormer(Dormer {
                at: Vec2::new(5.0, 2.0),
                width: size,
                window_width: size,
                window_height: size,
                ..Dormer::of(DormerKind::Skylight)
            });
            let scene = Scene3d::build(&m);
            let glass = scene.meshes.iter().find(|m| m.material.starts_with("window-glass")).expect("the skylight's glass").bounds();
            let rooms = Indoors::of(&scene, None);
            assert!(rooms.edges.len() <= plain.edges.len() + 8, "{size} m: {} edges, {} without", rooms.edges.len(), plain.edges.len());
            let [x, y, pane] = [0, 1, 2].map(|k| ((glass.min[k] + glass.max[k]) / 2.0) as f32);
            for z in [0.05, 1.0, 2.5, pane - 0.1] {
                assert!(rooms.holds([x, y, z]), "{size} m, at {z} of {pane}");
            }
            assert!(!rooms.holds([x, y, pane + 0.1]), "{size} m");
            assert!(rooms.holds([2.0, 2.0, 3.4]) && !rooms.holds([2.0, 2.0, 3.6]), "beside it the ceiling is where it was");
        }
    }

    /// A hole in a room under a sloping ceiling is outside it whatever its size, and what a room above
    /// looks down through is indoors.
    #[test]
    fn a_real_opening_in_a_sloping_ceiling_stays() {
        for half in [0.5, 1.5] {
            let mut m = vaulted([0.0, 0.0]);
            m.rooms[0].holes = vec![ring([5.0 - half, 2.0 - half, 5.0 + half, 2.0 + half])];
            let rooms = rooms_of(&m);
            assert!(!rooms.holds([5.0, 2.0, 1.0]) && rooms.holds([5.0, 6.0, 1.0]) && rooms.holds([2.0, 2.0, 1.0]), "a hole {half} m to each side");
        }
        let mut m = vaulted([0.0, 0.0]);
        m.levels.push(Level { index: 1, elevation: 2.7, ..Default::default() });
        m.rooms.push(room(2, 1, [3.0, 3.0, 6.0, 5.0]));
        m.rooms[1].room_type = RoomType::OpenBelow;
        let rooms = rooms_of(&m);
        for k in 0..48 {
            assert!(rooms.holds([4.5, 4.0, 0.05 + 0.1 * k as f32]), "at {}", 0.05 + 0.1 * k as f32);
        }
    }

    /// A door in a thick wall on a curve makes its passage on the curve.
    #[test]
    fn a_doorway_in_a_curved_wall_is_on_the_curve() {
        use std::f64::consts::PI;
        let on = |r: f64, a: f64| Vec2::from_angle(a) * r;
        let arc = |r: f64| (0..=24).map(move |k| on(r, PI * f64::from(k) / 24.0));
        let mut m = model(vec![room(1, 0, [0.0; 4]), room(2, 0, [0.0; 4])]);
        m.rooms[0].polygon = arc(3.8).collect();
        m.rooms[1].polygon = arc(4.2).chain([[-8.0, 0.0], [-8.0, 8.0], [8.0, 8.0], [8.0, 0.0]].map(|[x, y]| Vec2::new(x, y))).collect();
        let mut w = Wall::new(on(4.0, 0.0), on(4.0, PI), 0.4);
        (w.id, w.height) = (ArchId(1), 2.4);
        let curve = cadcraft_doc::arch::curve::OvalArc::through(on(4.0, 0.0), on(4.0, PI / 2.0), on(4.0, PI)).expect("an arc");
        assert!(w.set_arc(&curve));
        m.walls.push(w);
        m.openings.push(Opening {
            id: ArchId(1),
            host: ArchId(1),
            offset: PI,
            width: 0.9,
            height: 2.0,
            kind: OpeningKind::Door,
            ..Default::default()
        });
        let rooms = rooms_of(&m);
        for k in 0..=20 {
            let p = on(3.7 + 0.03 * f64::from(k), PI / 4.0);
            assert!(rooms.holds([p.x as f32, p.y as f32, 0.05]), "{} m from the middle", p.len());
        }
        let wall = on(4.0, PI / 2.0);
        assert!(!rooms.holds([wall.x as f32, wall.y as f32, 1.0]), "elsewhere the wall is a wall");
    }

    /// Under a sloping ceiling it is indoors as high as the ceiling is there; the roof above is outside.
    #[test]
    fn a_room_with_a_sloping_ceiling_ends_at_the_slope() {
        let mut m = vaulted([0.0, 0.0]);
        lamp(&mut m, "Recessed pot light", [5.0, 2.0]);
        let scene = Scene3d::build(&m);
        let rooms = Indoors::of(&scene, None);
        assert!(rooms.rooms.len() >= 2 && rooms.edges.len() < 40, "{rooms:?}");
        let mut slopes = 0;
        for mesh in scene.meshes.iter().filter(|m| matches!(cadcraft_arch3d::probe::part_of(m), "roof" | "ceiling")) {
            let under = cadcraft_arch3d::probe::part_of(mesh) == "ceiling";
            for t in mesh.indices.chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|k| mesh.positions[t[k] as usize]);
                let middle = [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0);
                let n = mesh.normals[t[0] as usize];
                if !(1.0..9.0).contains(&middle[0]) || !(1.0..7.0).contains(&middle[1]) || n[2].abs() < 0.3 || (n[2] < 0.0) != under {
                    continue;
                }
                slopes += 1;
                let off = [0, 1, 2].map(|k| middle[k] + n[k] * 0.05);
                assert_eq!(rooms.holds(off), under, "{} at {off:?}", mesh.material);
            }
        }
        assert!(slopes > 8, "{slopes}");
    }

    /// A hall open to the storey above is indoors from its floor to the upper ceiling.
    #[test]
    fn a_hall_two_storeys_high_is_indoors_all_the_way() {
        let mut m = model(vec![room(1, 0, [0.0, 0.0, 10.0, 8.0]), room(2, 1, [2.0, 2.0, 8.0, 6.0])]);
        m.levels.push(Level { index: 1, elevation: 2.7, ..Default::default() });
        m.rooms[1].room_type = RoomType::OpenBelow;
        m.rooms[1].ceiling_height = Some(3.2);
        let rooms = rooms_of(&m);
        for k in 0..58 {
            assert!(rooms.holds([5.0, 4.0, 0.05 + 0.1 * k as f32]), "at {}", 0.05 + 0.1 * k as f32);
        }
        assert!(!rooms.holds([5.0, 4.0, 6.1]));
    }

    /// A doorway is indoors through a thick inner wall and turns outdoors in the middle of an outer one.
    #[test]
    fn a_doorway_is_indoors_as_far_as_its_wall_is_inside() {
        for t in [0.115, 0.2, 0.25, 0.4, 0.6] {
            let half = t / 2.0;
            let mut m = model(vec![room(1, 0, [0.0, 0.0, 5.0 - half, 8.0]), room(2, 0, [5.0 + half, 0.0, 10.0, 8.0])]);
            m.walls.push(Wall {
                id: ArchId(1),
                start: Vec2::new(5.0, 0.0),
                end: Vec2::new(5.0, 8.0),
                thickness: t,
                height: 2.4,
                ..Default::default()
            });
            m.walls.push(Wall {
                id: ArchId(2),
                start: Vec2::new(-half, 0.0),
                end: Vec2::new(-half, 8.0),
                thickness: t,
                height: 2.4,
                exterior: true,
                ..Default::default()
            });
            for host in [1, 2] {
                m.openings.push(Opening {
                    id: ArchId(host),
                    host: ArchId(host),
                    offset: 4.0,
                    width: 0.9,
                    height: 2.0,
                    kind: OpeningKind::Door,
                    ..Default::default()
                });
            }
            let rooms = rooms_of(&m);
            let lit = (0..200).map(|k| 4.0 + k as f32 * 0.01).filter(|x| !rooms.holds([*x, 4.0, 0.05])).count();
            assert_eq!(lit, 0, "{t} m: {lit} cm of the inner doorway outdoors");
            assert!(!rooms.holds([-(t as f32) - 0.05, 4.0, 1.0]), "{t} m: the outer face");
            assert!(!rooms.holds([-(t as f32) * 0.5 - 0.11, 4.0, 1.0]) && rooms.holds([-0.05, 4.0, 1.0]), "{t} m: the outer door");
            if t > 0.25 {
                assert!(!rooms.holds([5.0, 6.0, 1.0]), "{t} m: the wall itself is no room");
            }
        }
    }
}
