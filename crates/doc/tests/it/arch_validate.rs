//! `ArchModel::validate` on models with a fault of every kind at once: the whole message list, in order, and
//! what the repairs leave of the model.

use cadcraft_doc::arch::*;
use cadcraft_geom::Vec2;

const INF: f64 = f64::INFINITY;

fn wall(id: u32) -> Wall {
    Wall { id: ArchId(id), start: Vec2::new(0.0, f64::from(id)), end: Vec2::new(5.0, f64::from(id)), ..Wall::default() }
}

fn opening(id: u32) -> Opening {
    Opening { id: ArchId(id), ..Opening::default() }
}

fn room(id: u32) -> Room {
    Room { id: ArchId(id), polygon: vec![Vec2::ZERO, Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0)], ..Room::default() }
}

fn roof(id: u32) -> Roof {
    Roof { id: ArchId(id), ..Roof::default() }
}

fn stair(id: u32) -> Stair {
    Stair { id: ArchId(id), ..Stair::default() }
}

fn railing(id: u32) -> Railing {
    Railing { id: ArchId(id), ..Railing::default() }
}

fn view(id: u32, name: &str) -> ArchView {
    ArchView { id: ArchId(id), name: name.into(), ..ArchView::default() }
}

fn camera(name: &str) -> Camera3d {
    Camera3d { name: name.into(), ..Camera3d::default() }
}

fn sun_angle(name: &str) -> SunAngle {
    SunAngle { name: name.into(), azimuth: Some(180.0), elevation: Some(30.0), ..SunAngle::default() }
}

fn schedule(id: u32, name: &str) -> Schedule {
    Schedule { id: ArchId(id), name: name.into(), columns: vec!["number".into()], ..Schedule::default() }
}

fn sheet(number: &str, name: &str) -> Sheet {
    Sheet { number: number.into(), name: name.into(), ..Sheet::default() }
}

fn plan_view(name: &str) -> PlanView {
    PlanView { name: name.into(), ..PlanView::default() }
}

fn faulty_walls() -> Vec<Wall> {
    vec![
        wall(0),
        wall(1),
        Wall { start: Vec2::new(INF, 0.0), thickness: -1.0, ..wall(2) },
        // Repeated ids are told in the order of their first wall: 5 before 4, and each once.
        wall(5),
        wall(4),
        wall(4),
        wall(5),
        wall(5),
        Wall { thickness: 0.0, end: Vec2::new(0.0, 6.0), height: -2.0, wall_type: "Nope".into(), base_level: 9, ..wall(6) },
        Wall { height: INF, wall_type: String::new(), ..wall(7) },
    ]
}

fn faulty_openings() -> Vec<Opening> {
    vec![
        opening(0),
        Opening { offset: INF, width: 0.0, ..opening(1) },
        // Wrong in every way but its host: a missing host ends the checks.
        Opening { width: 0.0, sill: -1.0, host: ArchId(77), rough_width: -1.0, ..opening(2) },
        Opening { sill: -0.5, width: 0.01, height: 9.0, rough_width: 0.0, rough_height: 8.0, ..opening(3) },
        // Repeated ids are told in the order of their second opening: 6 before 5.
        opening(5),
        opening(6),
        opening(6),
        opening(5),
        opening(5),
    ]
}

fn faulty_rooms() -> Vec<Room> {
    vec![
        room(0),
        Room {
            polygon: vec![Vec2::new(INF, 0.0), Vec2::new(INF, 1.0)],
            holes: vec![vec![Vec2::ZERO], vec![Vec2::new(0.0, INF), Vec2::new(1.0, INF), Vec2::ZERO]],
            interior_area: -1.0,
            standard_area: INF,
            level: 8,
            ..room(1)
        },
        Room { room_type: RoomType::Deck, ..room(3) },
        room(2),
        room(2),
        room(3),
    ]
}

fn faulty_roofs() -> Vec<Roof> {
    let planes = |n: usize| vec![RoofPlane::default(); n];
    let edges = |n: usize| vec![RoofEdge::default(); n];
    let mut many = Roof { pitch_run: 0.0, planes: planes(MAX_ROOF_PLANES + 1), edges: edges(MAX_ROOF_EDGES + 1), ..roof(1) };
    many.planes[2].slope = INF;
    many.edges[3].zb = INF;
    vec![Roof { pitch_rise: INF, pitch_run: -1.0, ..roof(0) }, many, roof(3), roof(2), roof(2), roof(3)]
}

fn faulty_stairs() -> Vec<Stair> {
    vec![
        Stair {
            direction: INF,
            width: 0.0,
            risers: 0,
            riser_height: -1.0,
            tread_depth: 0.0,
            from_level: 5,
            to_level: 6,
            well: vec![Vec2::new(INF, 0.0), Vec2::new(INF, 1.0)],
            well_room: Some(ArchId(99)),
            ..stair(0)
        },
        Stair { well_room: Some(ArchId(0)), ..stair(2) },
        stair(1),
        stair(1),
        stair(2),
    ]
}

fn faulty_railings() -> Vec<Railing> {
    vec![
        Railing {
            baluster_gap: INF,
            height: 0.0,
            level: 7,
            path: vec![Vec2::new(INF, 0.0)],
            thickness: 0.0,
            post_spacing: -1.0,
            follows: Some(ArchId(88)),
            ..railing(0)
        },
        // Room 0 is not a deck, room 3 is; stair 2 exists.
        Railing { follows: Some(ArchId(0)), host: RailingHost::Deck, ..railing(4) },
        Railing { follows: Some(ArchId(3)), host: RailingHost::Deck, ..railing(3) },
        Railing { follows: Some(ArchId(2)), ..railing(3) },
        railing(4),
    ]
}

/// Two levels and a fault, or several, in every collection `validate` looks at.
fn faulty_model() -> ArchModel {
    let note = |text: &str| ViewNote { text: text.into(), ..ViewNote::default() };
    let mut m = ArchModel {
        walls: faulty_walls(),
        openings: faulty_openings(),
        rooms: faulty_rooms(),
        roofs: faulty_roofs(),
        stairs: faulty_stairs(),
        railings: faulty_railings(),
        cameras: vec![camera("b"), Camera3d { distance: Some(INF), ..camera(" ") }, camera("a"), camera("a"), camera("b"), camera("a")],
        views: vec![
            view(0, "North"),
            ArchView { notes: vec![note("kept"), note("")], ..view(1, "South") },
            ArchView { scale: 0.0, notes: vec![note("")], ..view(4, "East") },
        ],
        cabinets: vec![Cabinet { id: ArchId(2), ..Cabinet::default() }],
        fixtures: vec![Fixture { id: ArchId(3), ..Fixture::default() }],
        posts: vec![Post { at: Vec2::new(INF, 0.0), ..Post::default() }],
        sun_angles: vec![sun_angle("Noon"), sun_angle(""), sun_angle("Noon")],
        schedules: vec![schedule(0, "Doors"), schedule(0, "Windows"), schedule(1, " doors "), schedule(7, ""), schedule(3, "Rooms")],
        sheets: vec![sheet("A1", "Plan"), sheet("A2", "plan "), sheet("a1", "Roof"), sheet("A3", "")],
        plan_views: vec![plan_view("Working"), PlanView { level: Some(9), ..plan_view("Upper") }, plan_view("working")],
        open_plan_views: vec!["Working".into(), "Gone".into()],
        active_plan_view: Some("Gone".into()),
        ..ArchModel::default()
    };
    m.levels.push(Level { index: 1, elevation: 2.7, ..Level::default() });
    m.look.sky.turbidity = 99.0;
    m
}

#[test]
fn a_model_with_every_fault_reports_them_all_in_order() {
    let messages = faulty_model().validate();
    let expected: Vec<&str> = EXPECTED.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    assert_eq!(messages, expected);
}

#[test]
fn a_model_with_every_fault_is_repaired_only_where_it_can_be() {
    let mut m = faulty_model();
    let mut expected = m.clone();
    m.validate();

    expected.posts.clear();
    expected.look = Look::default();
    expected.sun_angles.truncate(1);
    expected.views.truncate(2);
    expected.views[1].notes.truncate(1);
    // One with a name that is taken gets another: a list is not thrown away for its name.
    expected.schedules = vec![schedule(0, "Doors"), schedule(1, "doors 2"), schedule(3, "Rooms")];
    expected.sheets.truncate(1);
    expected.plan_views = vec![plan_view("Working"), plan_view("Upper")];
    expected.open_plan_views.truncate(1);
    expected.active_plan_view = None;
    assert_eq!(m, expected);
}

/// One more of every counted thing than the model may hold, all with the id 0.
#[test]
fn a_model_over_every_cap_reports_each_and_cuts_only_what_it_repairs() {
    let mut m = ArchModel {
        walls: vec![wall(0); MAX_WALLS + 1],
        openings: vec![opening(0); MAX_OPENINGS + 1],
        rooms: vec![room(0); MAX_ROOMS + 1],
        roofs: vec![roof(0); MAX_ROOFS + 1],
        stairs: vec![stair(0); MAX_STAIRS + 1],
        railings: vec![railing(0); MAX_RAILINGS + 1],
        cameras: vec![camera("a"); MAX_CAMERAS + 1],
        views: vec![view(0, "North"); MAX_VIEWS + 1],
        cabinets: vec![Cabinet::default(); MAX_CABINETS + 1],
        fixtures: vec![Fixture::default(); MAX_FIXTURES + 1],
        sun_angles: (0..=MAX_SUN_ANGLES).map(|i| sun_angle(&format!("s{i}"))).collect(),
        schedules: (0..=MAX_SCHEDULES as u32).map(|i| schedule(i, &format!("s{i}"))).collect(),
        sheets: (0..=MAX_SHEETS).map(|i| sheet(&format!("{i}"), &format!("s{i}"))).collect(),
        ..ArchModel::default()
    };
    m.levels.push(Level { index: 1, elevation: 2.7, ..Level::default() });
    m.look.cutaway = true;
    let mut expected = m.clone();
    m.look.backdrop = Some(Backdrop::Gradient { top: [0; 3], bottom: [9; 3] });
    let messages = m.validate();
    assert_eq!(
        messages,
        [
            "1 invalid or extra sun angle(s) dropped".to_string(),
            format!("model has {} walls, max {MAX_WALLS}", MAX_WALLS + 1),
            "duplicate wall id w0".into(),
            format!("model has {} openings, max {MAX_OPENINGS}", MAX_OPENINGS + 1),
            "duplicate opening id w0".into(),
            format!("model has {} rooms, max {MAX_ROOMS}", MAX_ROOMS + 1),
            "duplicate room id w0".into(),
            format!("model has {} roofs, max {MAX_ROOFS}", MAX_ROOFS + 1),
            "duplicate roof id w0".into(),
            format!("model has {} stairs, max {MAX_STAIRS}", MAX_STAIRS + 1),
            "duplicate stair id w0".into(),
            format!("model has {} railings, max {MAX_RAILINGS}", MAX_RAILINGS + 1),
            "duplicate railing id w0".into(),
            format!("model has {} cameras, max {MAX_CAMERAS}", MAX_CAMERAS + 1),
            "duplicate camera name `a`".into(),
            "next_id: next id 0 is not above the largest id in use 0".into(),
            "next_opening_id: next id 0 is not above the largest id in use 0".into(),
            "next_room_id: next id 0 is not above the largest id in use 0".into(),
            "next_roof_id: next id 0 is not above the largest id in use 0".into(),
            "next_stair_id: next id 0 is not above the largest id in use 0".into(),
            "next_railing_id: next id 0 is not above the largest id in use 0".into(),
            "next_view_id: next id 0 is not above the largest id in use 0".into(),
            format!("model has {} cabinets, max {MAX_CABINETS}", MAX_CABINETS + 1),
            format!("model has {} fixtures, max {MAX_FIXTURES}", MAX_FIXTURES + 1),
            "next_cabinet_id: next id 0 is not above the largest id in use 0".into(),
            "next_fixture_id: next id 0 is not above the largest id in use 0".into(),
            format!("model has {} views, max {MAX_VIEWS}", MAX_VIEWS + 1),
            "1 invalid or repeated schedule(s) dropped".into(),
            format!("next_schedule_id: next id 0 is not above the largest id in use {}", MAX_SCHEDULES - 1),
            "1 invalid or repeated sheet(s) dropped".into(),
        ]
    );

    expected.sun_angles.truncate(MAX_SUN_ANGLES);
    expected.views.truncate(MAX_VIEWS);
    expected.schedules.truncate(MAX_SCHEDULES);
    expected.sheets.truncate(MAX_SHEETS);
    assert_eq!(m, expected);
}

const EXPECTED: &str = "
    pt0: `at` must be a finite point, dropped
    render look reset: `sky.turbidity` must be a number from 1.7 to 10, not 99
    2 invalid or extra sun angle(s) dropped
    w2: non-finite endpoints
    w6: thickness 0 below minimum 0.0001
    w6: zero or near-zero length
    w6: invalid height -2 (must be finite and > 0)
    w6: unknown wall type `Nope`
    w6: unknown level 9
    w7: invalid height inf (must be finite and > 0)
    duplicate wall id w5
    duplicate wall id w4
    w1: non-finite numeric value
    w2: width 0 below minimum 0.1
    w2: negative sill -1
    w2: unknown host wall w77
    w3: width 0.01 below minimum 0.1
    w3: negative sill -0.5
    w3: sill+height 8.5 exceeds wall height 2.4
    w3: rough width 0 below finished width 0.01
    w3: rough height 8 below finished height 9
    duplicate opening id w6
    duplicate opening id w5
    w1: outer polygon has 2 vertices (<3)
    w1: non-finite polygon point
    w1: hole has 1 vertices (<3)
    w1: non-finite hole point
    w1: invalid interior area -1
    w1: invalid standard area inf
    w1: unknown level 8
    duplicate room id w2
    duplicate room id w3
    w0: non-finite numeric value
    w1: pitch run 0 must be positive
    w1: 257 planes, max 256
    w1: 257 edges, max 256
    w1: plane 2 has non-finite value
    w1: edge 3 has non-finite value
    duplicate roof id w2
    duplicate roof id w3
    w0: non-finite numeric value
    w0: width 0 must be positive
    w0: risers must be > 0
    w0: riser height -1 must be positive
    w0: tread depth 0 must be positive
    w0: unknown from_level 5
    w0: unknown to_level 6
    w0: non-finite well point
    w0: well has 2 vertices (<3)
    w0: unknown well_room w99
    duplicate stair id w1
    duplicate stair id w2
    w0: non-finite numeric value
    w0: height 0 must be positive
    w0: unknown level 7
    w0: non-finite path point
    w0: path has 1 vertices (<2)
    w0: thickness 0 must be positive
    w0: post spacing -1 must be positive
    w0: unknown follows stair w88
    w4: unknown follows deck w0
    duplicate railing id w3
    duplicate railing id w4
    camera ` `: empty name
    camera ` `: non-finite numeric value
    duplicate camera name `a`
    duplicate camera name `b`
    next_id: next id 0 is not above the largest id in use 7
    next_opening_id: next id 0 is not above the largest id in use 6
    next_room_id: next id 0 is not above the largest id in use 3
    next_roof_id: next id 0 is not above the largest id in use 3
    next_stair_id: next id 0 is not above the largest id in use 2
    next_railing_id: next id 0 is not above the largest id in use 4
    next_view_id: next id 0 is not above the largest id in use 4
    next_cabinet_id: next id 0 is not above the largest id in use 2
    next_fixture_id: next id 0 is not above the largest id in use 3
    view `South`: 1 invalid or extra note(s) dropped
    view `East`: 1 invalid or extra note(s) dropped
    view `East`: invalid definition
    a second schedule `doors` is now called `doors 2`
    2 invalid or repeated schedule(s) dropped
    next_schedule_id: next id 0 is not above the largest id in use 3
    3 invalid or repeated sheet(s) dropped
    plan view `Upper` level reset to `any`
    plan view `working` dropped: duplicate name
    open plan view `Gone` dropped
    active plan view `Gone` cleared
";
