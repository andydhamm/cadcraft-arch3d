//! Cabinet and fixture catalogue (phase 13): default sizes, validation, wall placement and
//! layers. The data lives in `cadcraft_doc::arch::casework`.

use crate::join::ArchError;
use cadcraft_doc::arch::{
    Cabinet, CabinetKind, DOOR_PAIR_WIDTH, FaceLayout, FaceRow, Fixture, FixtureKind, Fronts, MAX_ACROSS, MAX_FACE_ROWS, MAX_FILLER_WIDTH,
    MAX_SHELVES,
};
use cadcraft_doc::{ArchId, ArchModel};
use cadcraft_geom::Vec2;

pub use crate::casework_symbol::{cabinet_symbol, fixture_symbol};

/// Highest a cabinet may reach above the floor (m).
const MAX_TOP: f64 = 3.0;
/// Position coordinate limit (m).
const MAX_COORD: f64 = 1e6;

fn bad<T>(msg: impl Into<String>) -> Result<T, ArchError> {
    Err(ArchError::Invalid(msg.into()))
}

/// The default cabinet of `kind`: a base cabinet is 0.6 x 0.6 x 0.876 with a 38 mm counter (top
/// at 0.914), a wall cabinet 0.6 x 0.305 x 0.762 hung at 1.372, a tall one 0.6 x 0.6 x 2.134.
pub fn cabinet_defaults(kind: CabinetKind) -> Cabinet {
    let mut c = Cabinet {
        kind,
        width: 0.6,
        depth: 0.6,
        height: 0.876,
        fronts: Fronts::Doors,
        doors: 1,
        counter_thickness: 0.038,
        counter_overhang: 0.025,
        ..Cabinet::default()
    };
    match kind {
        CabinetKind::Base => {
            c.fronts = Fronts::DrawerOverDoor;
            c.drawers = 1;
            c.counter = true;
            c.toe_kick = true;
        }
        CabinetKind::Wall => {
            c.depth = 0.305;
            c.height = 0.762;
            c.elevation = 1.372;
        }
        CabinetKind::Tall => {
            c.height = 2.134;
            c.toe_kick = true;
        }
    }
    if c.width > DOOR_PAIR_WIDTH {
        c.doors = 2;
    }
    c
}

/// The default fixture of `kind` (width x depth x height at an elevation).
pub fn fixture_defaults(kind: FixtureKind) -> Fixture {
    let (width, depth, height, elevation) = match kind {
        FixtureKind::Sink => (0.8, 0.55, 0.02, 0.914),
        FixtureKind::Lavatory => (0.5, 0.45, 0.85, 0.0),
        FixtureKind::Toilet => (0.45, 0.7, 0.76, 0.0),
        FixtureKind::Bathtub => (1.52, 0.76, 0.51, 0.0),
        FixtureKind::Shower => (0.9, 0.9, 0.05, 0.0),
        FixtureKind::Range => (0.76, 0.65, 0.914, 0.0),
        FixtureKind::Refrigerator => (0.76, 0.76, 1.78, 0.0),
        FixtureKind::Dishwasher => (0.6, 0.6, 0.876, 0.0),
        FixtureKind::UtilitySink => (0.60, 0.55, 0.85, 0.0),
        FixtureKind::LaundrySink => (0.56, 0.50, 0.85, 0.0),
        FixtureKind::FaucetBath => (0.15, 0.14, 0.15, 0.85),
        FixtureKind::FaucetKitchen => (0.20, 0.22, 0.40, 0.90),
        FixtureKind::FaucetBar => (0.12, 0.16, 0.30, 0.90),
        FixtureKind::ShowerValve => (0.15, 0.08, 0.15, 1.10),
        FixtureKind::TubFiller => (0.20, 0.25, 0.90, 0.0),
        FixtureKind::WaterHeater => (0.56, 0.56, 1.50, 0.0),
        FixtureKind::WaterHeaterTankless => (0.36, 0.23, 0.70, 1.20),
        FixtureKind::Furnace => (0.45, 0.72, 1.20, 0.0),
        FixtureKind::AirHandler => (0.55, 0.55, 1.30, 0.0),
        FixtureKind::HeatPump => (0.90, 0.90, 0.90, 0.0),
        FixtureKind::WaterSoftener => (0.35, 0.50, 1.10, 0.0),
        FixtureKind::SumpPump => (0.45, 0.45, 0.15, 0.0),
        FixtureKind::ElectricalPanel => (0.37, 0.10, 0.76, 1.10),
    };
    Fixture { kind, width, depth, height, elevation, ..Fixture::default() }
}

fn in_range(v: f64, lo: f64, hi: f64) -> bool {
    v.is_finite() && v >= lo && v <= hi
}

fn check_position(p: Vec2) -> Result<(), ArchError> {
    if !in_range(p.x, -MAX_COORD, MAX_COORD) || !in_range(p.y, -MAX_COORD, MAX_COORD) {
        return bad("position must be finite and within 1e6 m");
    }
    Ok(())
}

/// Refuse (never clamp) a cabinet with out-of-range or inconsistent values.
pub fn validate_cabinet(c: &Cabinet) -> Result<(), ArchError> {
    check_position(c.position)?;
    if !c.rotation.is_finite() {
        return bad("rotation must be finite");
    }
    if c.filler {
        if !(c.width.is_finite() && c.width > 0.0 && c.width <= MAX_FILLER_WIDTH) {
            return bad(format!("a filler's width must be above 0 and at most {MAX_FILLER_WIDTH} m"));
        }
    } else if !in_range(c.width, 0.2, 1.5) {
        return bad("cabinet width must be 0.2..=1.5 m");
    }
    if !in_range(c.depth, 0.2, 0.9) {
        return bad("cabinet depth must be 0.2..=0.9 m");
    }
    if !in_range(c.height, 0.2, 2.6) {
        return bad("cabinet height must be 0.2..=2.6 m");
    }
    if !in_range(c.elevation, 0.0, 2.6) {
        return bad("cabinet elevation must be 0..=2.6 m");
    }
    if c.doors > 4 {
        return bad("a cabinet has at most 4 doors");
    }
    if c.drawers > 6 {
        return bad("a cabinet has at most 6 drawers");
    }
    if c.kind == CabinetKind::Wall && c.counter {
        return bad("a wall cabinet has no counter");
    }
    if !in_range(c.counter_thickness, 0.01, 0.1) {
        return bad("counter thickness must be 0.01..=0.1 m");
    }
    if !in_range(c.counter_overhang, 0.0, 0.1) {
        return bad("counter overhang must be 0..=0.1 m");
    }
    if c.elevation + c.height > MAX_TOP {
        return bad("cabinet top must not exceed 3.0 m");
    }
    let ok = match c.fronts {
        Fronts::Doors => c.doors >= 1,
        Fronts::Drawers => c.drawers >= 1,
        Fronts::DrawerOverDoor => c.doors >= 1 && c.drawers >= 1,
        Fronts::Open => true,
    };
    // A filler's front is one panel whatever its fronts say.
    if !ok && !c.filler {
        return bad("fronts do not match the door and drawer counts");
    }
    if c.shelves.is_some_and(|n| n > MAX_SHELVES) {
        return bad(format!("a cabinet has at most {MAX_SHELVES} shelves"));
    }
    if let Some(face) = &c.face {
        if face.rows.len() > MAX_FACE_ROWS {
            return bad(format!("a face layout has at most {MAX_FACE_ROWS} rows"));
        }
        for row in &face.rows {
            if row.across > MAX_ACROSS {
                return bad(format!("a face row has at most {MAX_ACROSS} fronts across"));
            }
            if row.height.is_some_and(|h| !in_range(h, f64::MIN_POSITIVE, 3.0)) {
                return bad("a face row height must be above 0 and at most 3 m");
            }
        }
    }
    Ok(())
}

/// Refuse (never clamp) a fixture with out-of-range values.
pub fn validate_fixture(f: &Fixture) -> Result<(), ArchError> {
    check_position(f.position)?;
    if !f.rotation.is_finite() {
        return bad("rotation must be finite");
    }
    if !in_range(f.width, 0.05, 2.5) || !in_range(f.depth, 0.05, 2.5) {
        return bad("fixture width and depth must be 0.05..=2.5 m");
    }
    if !in_range(f.height, 0.01, 2.5) {
        return bad("fixture height must be 0.01..=2.5 m");
    }
    if !in_range(f.elevation, 0.0, 2.0) {
        return bad("fixture elevation must be 0..=2.0 m");
    }
    Ok(())
}

/// Place an item against a wall's LEFT face (left of start -> end; the inside of a
/// counter-clockwise ring). Its centre is `offset` along the centre line from the start.
/// Returns `(position, rotation in degrees, level)`; the position is the centre of the back
/// edge. Refuses an unknown wall, a non-finite offset or size, or an item past either wall end.
pub fn on_wall(model: &ArchModel, wall: ArchId, offset: f64, width: f64, depth: f64) -> Result<(Vec2, f64, u32), ArchError> {
    let w = model.wall(wall).ok_or(ArchError::NoSuchWall(wall))?;
    if !offset.is_finite() || !width.is_finite() || !depth.is_finite() {
        return Err(ArchError::NotFinite);
    }
    let dir = crate::wall::wall_dir(w).ok_or_else(|| ArchError::Invalid("wall has no length".into()))?;
    let length = w.start.dist(w.end);
    if offset - width / 2.0 < 0.0 || offset + width / 2.0 > length {
        return bad("item extends past the end of the wall");
    }
    let left = dir.perp();
    let position = w.start + dir * offset + left * (w.thickness / 2.0);
    Ok((position, dir.y.atan2(dir.x).to_degrees(), w.base_level))
}

/// The wall a cabinet stands against, and the distances of its two ends from that
/// wall's start: `(wall, s0, s1)`. `None` for a free-standing cabinet (`at` placement),
/// a non-finite placement, or when no wall's left face carries its back edge.
pub fn host_wall(model: &ArchModel, c: &Cabinet) -> Option<(ArchId, f64, f64)> {
    if !c.position.is_finite() || !c.rotation.is_finite() || !c.width.is_finite() {
        return None;
    }
    let mut best: Option<(f64, ArchId, f64, f64)> = None;
    for w in &model.walls {
        if !crate::room::wall_on_level(model, w, c.level) {
            continue;
        }
        if !w.start.is_finite() || !w.end.is_finite() || !w.thickness.is_finite() {
            continue;
        }
        let length = w.start.dist(w.end);
        if length <= 0.0 {
            continue;
        }
        let Some(dir) = crate::wall::wall_dir(w) else { continue };
        let left = dir.perp();
        let d = (c.position - (w.start + left * (w.thickness / 2.0))).dot(left);
        if !(d.abs() <= 1e-4) {
            continue;
        }
        let turn = (c.rotation - dir.y.atan2(dir.x).to_degrees() + 180.0).rem_euclid(360.0) - 180.0;
        if !(turn.abs() <= 1e-4) {
            continue;
        }
        let s = (c.position - w.start).dot(dir);
        let (s0, s1) = (s - c.width / 2.0, s + c.width / 2.0);
        if !(s0 >= -1e-9 && s1 <= length + 1e-9) {
            continue;
        }
        let better = match best {
            None => true,
            Some((bd, bid, _, _)) => d.abs() < bd || (d.abs() == bd && w.id < bid),
        };
        if better {
            best = Some((d.abs(), w.id, s0, s1));
        }
    }
    best.map(|(_, id, s0, s1)| (id, s0, s1))
}

/// The layer a cabinet draws on.
pub fn cabinet_layer(kind: CabinetKind) -> &'static str {
    match kind {
        CabinetKind::Base | CabinetKind::Tall => "A-FLOR-CASE",
        CabinetKind::Wall => "A-FLOR-CASE-UPPR",
    }
}

/// The layer a fixture draws on.
pub fn fixture_layer(kind: FixtureKind) -> &'static str {
    kind.layer()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_doc::Wall;

    #[test]
    fn cabinet_defaults_door_pairs_above_0_686() {
        // The defaults are 0.6 wide: one door; a pair needs a width above 0.686.
        assert_eq!(cabinet_defaults(CabinetKind::Wall).doors, 1);
        assert!(DOOR_PAIR_WIDTH > 0.6 && (DOOR_PAIR_WIDTH - 0.686).abs() < 1e-12);
    }

    #[test]
    fn base_cabinet_counter_top_is_0_914() {
        let c = cabinet_defaults(CabinetKind::Base);
        assert!(c.counter && c.toe_kick);
        assert!((c.elevation + c.height + c.counter_thickness - 0.914).abs() < 1e-9);
        assert!(validate_cabinet(&c).is_ok());
        assert!(validate_cabinet(&cabinet_defaults(CabinetKind::Wall)).is_ok());
        assert!(validate_cabinet(&cabinet_defaults(CabinetKind::Tall)).is_ok());
        for k in [
            FixtureKind::Sink,
            FixtureKind::Lavatory,
            FixtureKind::Toilet,
            FixtureKind::Bathtub,
            FixtureKind::Shower,
            FixtureKind::Range,
            FixtureKind::Refrigerator,
            FixtureKind::Dishwasher,
        ] {
            assert!(validate_fixture(&fixture_defaults(k)).is_ok());
        }
        assert_eq!(cabinet_layer(CabinetKind::Wall), "A-FLOR-CASE-UPPR");
        assert_eq!(fixture_layer(FixtureKind::Range), "A-FLOR-APPL");
    }

    #[test]
    fn validate_open_cabinet() {
        let mut c = cabinet_defaults(CabinetKind::Wall);
        c.fronts = Fronts::Open;
        c.doors = 0;
        c.drawers = 0;
        assert!(validate_cabinet(&c).is_ok());
        c.shelves = Some(MAX_SHELVES);
        assert!(validate_cabinet(&c).is_ok());
        c.shelves = Some(MAX_SHELVES + 1);
        assert!(validate_cabinet(&c).is_err());
        c.shelves = None;
        let row = |across: u32, height: Option<f64>| FaceRow { across, height, ..Default::default() };
        let mut layout = FaceLayout::default();
        layout.rows = vec![row(MAX_ACROSS, Some(0.3)), row(0, None)];
        c.face = Some(layout);
        assert!(validate_cabinet(&c).is_ok());
        for bad_rows in [
            vec![row(MAX_ACROSS + 1, None)],
            vec![row(1, Some(0.0))],
            vec![row(1, Some(f64::NAN))],
            vec![row(1, Some(3.1))],
            vec![row(1, None); MAX_FACE_ROWS + 1],
        ] {
            let mut layout = FaceLayout::default();
            layout.rows = bad_rows;
            c.face = Some(layout);
            assert!(validate_cabinet(&c).is_err());
        }
    }

    #[test]
    fn validate_filler_widths() {
        for kind in [CabinetKind::Base, CabinetKind::Wall, CabinetKind::Tall] {
            let mut c = cabinet_defaults(kind);
            c.filler = true;
            c.fronts = Fronts::Open;
            for (w, ok) in [(0.05, true), (MAX_FILLER_WIDTH, true), (0.16, false), (0.0, false), (-0.05, false), (f64::NAN, false)] {
                c.width = w;
                assert_eq!(validate_cabinet(&c).is_ok(), ok, "{kind:?} {w}");
            }
            // A cabinet that is not a filler keeps 0.2..=1.5.
            c.filler = false;
            c.width = 0.05;
            assert!(validate_cabinet(&c).is_err());
        }
    }

    #[test]
    fn a_filler_skips_the_fronts_count_rule() {
        let mut c = cabinet_defaults(CabinetKind::Base);
        c.fronts = Fronts::Drawers;
        c.drawers = 0;
        assert!(validate_cabinet(&c).is_err());
        c.filler = true;
        c.width = 0.1;
        assert!(validate_cabinet(&c).is_ok());
    }

    #[test]
    fn wall_cabinet_with_counter_is_refused() {
        let mut c = cabinet_defaults(CabinetKind::Wall);
        c.counter = true;
        assert!(validate_cabinet(&c).is_err());
        let mut c = cabinet_defaults(CabinetKind::Base);
        c.width = f64::NAN;
        assert!(validate_cabinet(&c).is_err());
        let mut c = cabinet_defaults(CabinetKind::Base);
        c.fronts = Fronts::Drawers;
        c.drawers = 0;
        assert!(validate_cabinet(&c).is_err());
    }

    fn model_with_wall() -> (ArchModel, ArchId) {
        let mut m = ArchModel::default();
        let id = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        (m, id)
    }

    #[test]
    fn on_wall_puts_the_back_on_the_left_face() {
        let (m, id) = model_with_wall();
        let (p, rot, level) = on_wall(&m, id, 1.0, 0.6, 0.6).unwrap();
        assert!((p.x - 1.0).abs() < 1e-9 && (p.y - 0.1).abs() < 1e-9);
        assert!(rot.abs() < 1e-9);
        assert_eq!(level, 0);
    }

    fn cabinet_at(position: Vec2, rotation: f64) -> Cabinet {
        let mut c = cabinet_defaults(CabinetKind::Base);
        c.position = position;
        c.rotation = rotation;
        c
    }

    #[test]
    fn host_wall_finds_the_host_and_span() {
        let (m, id) = model_with_wall();
        let (p, rot, _) = on_wall(&m, id, 1.0, 0.6, 0.6).unwrap();
        let mut c = cabinet_at(p, rot);
        c.width = 0.6;
        let (wid, s0, s1) = host_wall(&m, &c).unwrap();
        assert_eq!(wid, id);
        assert!((s0 - 0.7).abs() < 1e-9 && (s1 - 1.3).abs() < 1e-9);
    }

    #[test]
    fn host_wall_is_none_for_a_free_standing_cabinet() {
        let (m, _) = model_with_wall();
        assert!(host_wall(&m, &cabinet_at(Vec2::new(2.0, 1.5), 0.0)).is_none());
        assert!(host_wall(&m, &cabinet_at(Vec2::new(f64::NAN, 0.1), 0.0)).is_none());
        assert!(host_wall(&m, &cabinet_at(Vec2::new(1.0, 0.1), 90.0)).is_none());
    }

    #[test]
    fn host_wall_refuses_a_cabinet_past_the_wall_end() {
        let (m, _) = model_with_wall();
        let mut c = cabinet_at(Vec2::new(3.9, 0.1), 0.0);
        c.width = 0.6;
        assert!(host_wall(&m, &c).is_none());
    }

    #[test]
    fn on_wall_refuses_an_item_past_the_wall_end() {
        let (m, id) = model_with_wall();
        assert!(on_wall(&m, id, 3.8, 0.6, 0.6).is_err());
        assert!(on_wall(&m, id, 0.2, 0.6, 0.6).is_err());
        assert!(on_wall(&m, id, f64::NAN, 0.6, 0.6).is_err());
        assert!(on_wall(&m, ArchId(99), 1.0, 0.6, 0.6).is_err());
        assert!(on_wall(&m, id, 0.3, 0.6, 0.6).is_ok());
    }

    #[test]
    fn host_wall_picks_closest_of_two_walls() {
        let mut m = ArchModel::default();
        let w1 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        let w2 = m.push_wall(Wall::new(Vec2::new(0.0, 2.0), Vec2::new(4.0, 2.0), 0.2));
        // Cabinet on w1's left face (y = 0.1), far from w2's left face (y = 2.1)
        let (p, rot, _) = on_wall(&m, w1, 1.0, 0.6, 0.6).unwrap();
        let c = cabinet_at(p, rot);
        let (wid, s0, s1) = host_wall(&m, &c).unwrap();
        assert_eq!(wid, w1);
        assert!((s0 - 0.7).abs() < 1e-9 && (s1 - 1.3).abs() < 1e-9);
    }

    #[test]
    fn host_wall_skips_zero_length_wall() {
        let mut m = ArchModel::default();
        let _zero = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), 0.2));
        let w1 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        let (p, rot, _) = on_wall(&m, w1, 1.0, 0.6, 0.6).unwrap();
        let c = cabinet_at(p, rot);
        let (wid, _, _) = host_wall(&m, &c).unwrap();
        assert_eq!(wid, w1);
    }

    #[test]
    fn host_wall_skips_non_finite_wall_endpoints() {
        let mut m = ArchModel::default();
        let nan_wall = Wall { start: Vec2::new(f64::NAN, 0.0), end: Vec2::new(4.0, 0.0), thickness: 0.2, ..Wall::default() };
        m.push_wall(nan_wall);
        let w1 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        let (p, rot, _) = on_wall(&m, w1, 1.0, 0.6, 0.6).unwrap();
        let c = cabinet_at(p, rot);
        let (wid, _, _) = host_wall(&m, &c).unwrap();
        assert_eq!(wid, w1);
    }

    #[test]
    fn host_wall_cabinet_at_wall_start_and_end() {
        let (m, id) = model_with_wall();
        // Cabinet exactly at the wall's start: offset = width/2 = 0.3
        let (p1, rot1, _) = on_wall(&m, id, 0.3, 0.6, 0.6).unwrap();
        let c1 = cabinet_at(p1, rot1);
        let (wid1, s01, s11) = host_wall(&m, &c1).unwrap();
        assert_eq!(wid1, id);
        assert!((s01 - 0.0).abs() < 1e-9 && (s11 - 0.6).abs() < 1e-9);
        // Cabinet exactly at the wall's end: offset = 4.0 - 0.3 = 3.7
        let (p2, rot2, _) = on_wall(&m, id, 3.7, 0.6, 0.6).unwrap();
        let c2 = cabinet_at(p2, rot2);
        let (wid2, s02, s12) = host_wall(&m, &c2).unwrap();
        assert_eq!(wid2, id);
        assert!((s02 - 3.4).abs() < 1e-9 && (s12 - 4.0).abs() < 1e-9);
    }

    #[test]
    fn host_wall_on_vertical_wall() {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 4.0), 0.2));
        let (p, rot, _) = on_wall(&m, w, 1.0, 0.6, 0.6).unwrap();
        // Left face of a wall going +Y is at x = -0.1
        assert!((p.x + 0.1).abs() < 1e-9 && (p.y - 1.0).abs() < 1e-9);
        let c = cabinet_at(p, rot);
        let (wid, s0, s1) = host_wall(&m, &c).unwrap();
        assert_eq!(wid, w);
        assert!((s0 - 0.7).abs() < 1e-9 && (s1 - 1.3).abs() < 1e-9);
    }

    #[test]
    fn host_wall_tie_breaks_by_smaller_id() {
        let mut m = ArchModel::default();
        // Two coincident walls, same direction
        let w1 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        let w2 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        let (p, rot, _) = on_wall(&m, w1, 1.0, 0.6, 0.6).unwrap();
        let c = cabinet_at(p, rot);
        let (wid, _, _) = host_wall(&m, &c).unwrap();
        // Both walls match exactly; the smaller ArchId wins
        assert_eq!(wid, w1);
        assert!(w1 < w2);
    }

    #[test]
    fn host_wall_refuses_cabinet_wider_than_wall() {
        let (m, id) = model_with_wall();
        // Wall is 4m; cabinet is 5m wide, placed at offset 2.0
        let mut c = cabinet_at(Vec2::new(2.0, 0.1), 0.0);
        c.width = 5.0;
        assert!(host_wall(&m, &c).is_none());
    }

    #[test]
    fn host_wall_with_spanning_wall() {
        let mut m = ArchModel::default();
        m.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        m.levels.push(cadcraft_doc::Level { index: 1, elevation: 2.7, ceiling_height: 2.4, ..Default::default() });
        // A spanning wall from level 0 to level 1
        let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        w.base_level = 0;
        w.top_level = Some(1);
        w.height = 5.1;
        let wall_id = m.push_wall(w);
        // A cabinet on level 0 against the wall
        let mut c = cabinet_defaults(CabinetKind::Base);
        c.position = Vec2::new(5.0, 0.1);
        c.rotation = 0.0;
        c.level = 0;
        let (wid, s0, s1) = host_wall(&m, &c).unwrap();
        assert_eq!(wid, wall_id);
        assert!((s0 - 4.7).abs() < 1e-9 && (s1 - 5.3).abs() < 1e-9);
    }

    #[test]
    fn host_wall_cabinet_on_level_one_ignores_level_zero_wall() {
        let mut m = ArchModel::default();
        m.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        m.levels.push(cadcraft_doc::Level { index: 1, elevation: 2.7, ceiling_height: 2.4, ..Default::default() });
        // Wall on level 0
        let mut w0 = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        w0.base_level = 0;
        m.push_wall(w0);
        // Wall on level 1
        let mut w1 = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        w1.base_level = 1;
        let wall_id = m.push_wall(w1);
        // Cabinet on level 1
        let mut c = cabinet_defaults(CabinetKind::Base);
        c.position = Vec2::new(5.0, 0.1);
        c.rotation = 0.0;
        c.level = 1;
        let (wid, _, _) = host_wall(&m, &c).unwrap();
        assert_eq!(wid, wall_id);
    }

    #[test]
    fn host_wall_diagonal_wall() {
        let mut m = ArchModel::default();
        // 45-degree wall from (0,0) to (4,4)
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 4.0), 0.2));
        let (p, rot, _) = on_wall(&m, w, 1.0, 0.6, 0.6).unwrap();
        let c = cabinet_at(p, rot);
        let (wid, s0, s1) = host_wall(&m, &c).unwrap();
        assert_eq!(wid, w);
        assert!((s0 - 0.7).abs() < 1e-9 && (s1 - 1.3).abs() < 1e-9);
    }

    #[test]
    fn validate_cabinet_top_exactly_at_max() {
        // elevation + height == 3.0 should be OK
        let mut c = cabinet_defaults(CabinetKind::Base);
        c.elevation = 0.4;
        c.height = 2.6;
        assert!(validate_cabinet(&c).is_ok(), "top exactly at 3.0 is allowed");
        // Just over should fail
        c.height = 2.601;
        assert!(validate_cabinet(&c).is_err(), "top above 3.0 is refused");
    }

    #[test]
    fn validate_cabinet_width_boundaries() {
        let mut c = cabinet_defaults(CabinetKind::Base);
        c.width = 0.2;
        assert!(validate_cabinet(&c).is_ok(), "width 0.2 should be valid");
        c.width = 1.5;
        assert!(validate_cabinet(&c).is_ok(), "width 1.5 should be valid");
        c.width = 0.199;
        assert!(validate_cabinet(&c).is_err(), "width 0.199 should be invalid");
        c.width = 1.501;
        assert!(validate_cabinet(&c).is_err(), "width 1.501 should be invalid");
    }

    #[test]
    fn validate_cabinet_shelves_boundary() {
        let mut c = cabinet_defaults(CabinetKind::Wall);
        c.shelves = Some(MAX_SHELVES);
        assert!(validate_cabinet(&c).is_ok(), "shelves at MAX_SHELVES should be valid");
        c.shelves = Some(MAX_SHELVES + 1);
        assert!(validate_cabinet(&c).is_err(), "shelves above MAX_SHELVES should be invalid");
    }

    #[test]
    fn on_wall_with_different_base_level() {
        let mut m = ArchModel::default();
        m.levels.push(cadcraft_doc::Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        m.levels.push(cadcraft_doc::Level { index: 1, elevation: 2.7, ceiling_height: 2.4, ..Default::default() });
        let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2);
        w.base_level = 1;
        let id = m.push_wall(w);
        let (p, rot, level) = on_wall(&m, id, 1.0, 0.6, 0.6).unwrap();
        assert_eq!(level, 1, "on_wall returns the wall's base level");
    }

    #[test]
    fn every_fixture_kind_has_key_defaults_layer_and_code() {
        assert_eq!(FixtureKind::ALL.len(), 23);
        let mut codes = std::collections::HashSet::new();
        for k in FixtureKind::ALL {
            assert_eq!(FixtureKind::parse(k.key()), Some(k));
            let d = fixture_defaults(k);
            assert!(d.width > 0.0 && d.depth > 0.0 && d.height > 0.0, "{} has a size", k.key());
            assert!(!k.layer().is_empty());
            assert!(!k.symbol_code().is_empty());
            assert!(codes.insert(k.symbol_code()), "{} code is distinct", k.key());
        }
    }

    #[test]
    fn old_fixture_kinds_keep_their_sizes_and_layers() {
        let want = [
            (FixtureKind::Sink, 0.8, 0.55, 0.02, 0.914, "P-FLOR-FIXT"),
            (FixtureKind::Lavatory, 0.5, 0.45, 0.85, 0.0, "P-FLOR-FIXT"),
            (FixtureKind::Toilet, 0.45, 0.7, 0.76, 0.0, "P-FLOR-FIXT"),
            (FixtureKind::Bathtub, 1.52, 0.76, 0.51, 0.0, "P-FLOR-FIXT"),
            (FixtureKind::Shower, 0.9, 0.9, 0.05, 0.0, "P-FLOR-FIXT"),
            (FixtureKind::Range, 0.76, 0.65, 0.914, 0.0, "A-FLOR-APPL"),
            (FixtureKind::Refrigerator, 0.76, 0.76, 1.78, 0.0, "A-FLOR-APPL"),
            (FixtureKind::Dishwasher, 0.6, 0.6, 0.876, 0.0, "A-FLOR-APPL"),
        ];
        for (k, w, d, h, e, layer) in want {
            let f = fixture_defaults(k);
            assert!((f.width - w).abs() < 1e-9 && (f.depth - d).abs() < 1e-9 && (f.height - h).abs() < 1e-9 && (f.elevation - e).abs() < 1e-9);
            assert_eq!(k.layer(), layer);
        }
    }

    #[test]
    fn mechanical_defaults_match_the_table() {
        let wh = fixture_defaults(FixtureKind::WaterHeater);
        assert!((wh.width - 0.56).abs() < 1e-9 && (wh.depth - 0.56).abs() < 1e-9 && (wh.height - 1.50).abs() < 1e-9 && wh.elevation.abs() < 1e-9);
        let twh = fixture_defaults(FixtureKind::WaterHeaterTankless);
        assert!(
            (twh.width - 0.36).abs() < 1e-9
                && (twh.depth - 0.23).abs() < 1e-9
                && (twh.height - 0.70).abs() < 1e-9
                && (twh.elevation - 1.20).abs() < 1e-9
        );
        let f = fixture_defaults(FixtureKind::Furnace);
        assert!((f.width - 0.45).abs() < 1e-9 && (f.depth - 0.72).abs() < 1e-9 && (f.height - 1.20).abs() < 1e-9);
        let ah = fixture_defaults(FixtureKind::AirHandler);
        assert!((ah.width - 0.55).abs() < 1e-9 && (ah.depth - 0.55).abs() < 1e-9 && (ah.height - 1.30).abs() < 1e-9);
        let hp = fixture_defaults(FixtureKind::HeatPump);
        assert!((hp.width - 0.90).abs() < 1e-9 && (hp.depth - 0.90).abs() < 1e-9 && (hp.height - 0.90).abs() < 1e-9);
        let ws = fixture_defaults(FixtureKind::WaterSoftener);
        assert!((ws.width - 0.35).abs() < 1e-9 && (ws.depth - 0.50).abs() < 1e-9 && (ws.height - 1.10).abs() < 1e-9);
        let sp = fixture_defaults(FixtureKind::SumpPump);
        assert!((sp.width - 0.45).abs() < 1e-9 && (sp.depth - 0.45).abs() < 1e-9 && (sp.height - 0.15).abs() < 1e-9);
        let ep = fixture_defaults(FixtureKind::ElectricalPanel);
        assert!(
            (ep.width - 0.37).abs() < 1e-9 && (ep.depth - 0.10).abs() < 1e-9 && (ep.height - 0.76).abs() < 1e-9 && (ep.elevation - 1.10).abs() < 1e-9
        );
        let us = fixture_defaults(FixtureKind::UtilitySink);
        assert!((us.width - 0.60).abs() < 1e-9 && (us.depth - 0.55).abs() < 1e-9 && (us.height - 0.85).abs() < 1e-9);
        let ls = fixture_defaults(FixtureKind::LaundrySink);
        assert!((ls.width - 0.56).abs() < 1e-9 && (ls.depth - 0.50).abs() < 1e-9 && (ls.height - 0.85).abs() < 1e-9);
        let fb = fixture_defaults(FixtureKind::FaucetBath);
        assert!(
            (fb.width - 0.15).abs() < 1e-9 && (fb.depth - 0.14).abs() < 1e-9 && (fb.height - 0.15).abs() < 1e-9 && (fb.elevation - 0.85).abs() < 1e-9
        );
        let fk = fixture_defaults(FixtureKind::FaucetKitchen);
        assert!(
            (fk.width - 0.20).abs() < 1e-9 && (fk.depth - 0.22).abs() < 1e-9 && (fk.height - 0.40).abs() < 1e-9 && (fk.elevation - 0.90).abs() < 1e-9
        );
        let fr = fixture_defaults(FixtureKind::FaucetBar);
        assert!(
            (fr.width - 0.12).abs() < 1e-9 && (fr.depth - 0.16).abs() < 1e-9 && (fr.height - 0.30).abs() < 1e-9 && (fr.elevation - 0.90).abs() < 1e-9
        );
        let sv = fixture_defaults(FixtureKind::ShowerValve);
        assert!(
            (sv.width - 0.15).abs() < 1e-9 && (sv.depth - 0.08).abs() < 1e-9 && (sv.height - 0.15).abs() < 1e-9 && (sv.elevation - 1.10).abs() < 1e-9
        );
        let tf = fixture_defaults(FixtureKind::TubFiller);
        assert!((tf.width - 0.20).abs() < 1e-9 && (tf.depth - 0.25).abs() < 1e-9 && (tf.height - 0.90).abs() < 1e-9);
    }

    #[test]
    fn fixture_defaults_have_positive_sizes() {
        for kind in FixtureKind::ALL {
            let f = fixture_defaults(kind);
            assert!(f.width > 0.0, "{:?} width must be positive", kind);
            assert!(f.depth > 0.0, "{:?} depth must be positive", kind);
            assert!(f.height > 0.0, "{:?} height must be positive", kind);
            assert!(f.elevation >= 0.0, "{:?} elevation must be non-negative", kind);
        }
    }
}
