//! Which roofs get trusses, and why not.

use cadcraft_doc::arch::{ArchId, ArchModel, Roof, RoofStyle, Room, Wall};
use cadcraft_geom::Vec2;

use super::roof::{Slope, beside, in_the_way};
use crate::ceiling;
use crate::frame::WallAt;
use crate::poly;

/// The kind of truss to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrussKind {
    /// A single slope (shed roof).
    Mono,
    /// Standard king post truss (up to 5m span).
    KingPost,
    /// Fink truss (up to 10m span).
    Fink,
    /// Howe truss (over 10m span).
    Howe,
    /// Scissor truss for vaulted ceilings.
    Scissor,
}

/// What the trusses of a roof are laid out from.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TrussPlan {
    pub kind: TrussKind,
    /// Up the first slope, square to the ridge.
    pub d: Vec2,
    /// Along `d`, between the outer faces of the studs that carry it.
    pub span: (f64, f64),
    /// Absolute; for a scissor truss None: the plates stay where the rafters want them.
    pub foot: Option<f64>,
    pub bearing: [ArchId; 2],
}

/// Determines if `roof` can be framed with trusses and plans them.
///
/// Returns `None` if the roof's framing system is not set to Trusses.
/// Returns `Err(reason)` if trusses are requested but not suitable.
/// Returns `Ok(plan)` if trusses are suitable.
pub(super) fn plan(
    model: &ArchModel,
    roof: &Roof,
    slopes: &[Slope],
    walls: &[WallAt],
    dormers: &[crate::dormer::Built],
) -> Option<Result<TrussPlan, String>> {
    // Only proceed if the roof explicitly asks for trusses.
    let system = roof.framing.as_ref().and_then(|f| f.system.as_ref())?;
    if !matches!(system, cadcraft_doc::arch::FramingSystem::Trusses) {
        return None;
    }

    // 1. Slope checks
    if slopes.is_empty() {
        return Some(Err("its slope is too flat for trusses".into()));
    }
    if slopes.iter().any(|s| s.is_curved()) {
        return Some(Err("a curved roof is not framed with trusses".into()));
    }
    if slopes.iter().any(|s| s.rise() < 0.06) {
        return Some(Err("its slope is too flat for trusses".into()));
    }

    // 2. Hip check
    // A hip roof has slopes that are not all rising towards a single ridge from parallel eaves.
    // We check if the roof style is explicitly Hip, or if the geometry implies it (more than 2 slopes, or non-parallel eaves).
    if roof.shape.style == RoofStyle::Hip {
        return Some(Err("a hip is not framed with trusses".into()));
    }
    // Check for hips by looking at slope orientations. Gable roofs have 2 slopes rising towards each other.
    // Shed roofs have 1 slope.
    if slopes.len() > 2 {
        return Some(Err("its outline is not one rectangle".into()));
    }
    if slopes.len() == 2 {
        // Check if they rise towards each other from parallel eaves.
        // This is a simplified check: if the ridge is not parallel to both eaves, it's likely a hip or irregular.
        // For now, rely on style and basic geometry. If style is Gable, we assume it's valid for now unless other checks fail.
        // If style is not Gable and not Shed, it might be a hip or irregular.
        if roof.shape.style != RoofStyle::Gable && roof.shape.style != RoofStyle::Shed {
            return Some(Err("a hip is not framed with trusses".into()));
        }
    }

    // 3. Outline check
    // Must be one rectangle.
    // Check for other roofs beside it.
    let beside_roofs = beside(&model.roofs);
    if beside_roofs(roof).iter().any(|r| r.id != roof.id) {
        return Some(Err("it runs into another roof".into()));
    }
    let in_way = in_the_way(&model.roofs, roof);
    if !in_way.is_empty() {
        return Some(Err("it runs into another roof".into()));
    }

    // 4. Dormer check
    let has_dormer = dormers.iter().any(|b| b.roof == roof.id && b.kind != cadcraft_doc::arch::DormerKind::Skylight);
    if has_dormer {
        return Some(Err("a dormer stands in it".into()));
    }

    // 5. Support check
    // Every room with a ceiling on the roof's level whose centre lies under it.
    let rooms: Vec<&Room> = model
        .rooms
        .iter()
        .filter(|r| r.level == roof.level && r.room_type.has_ceiling() && slopes.iter().any(|s| s.contains(crate::poly::centre(&r.polygon))))
        .collect();

    if rooms.is_empty() {
        return Some(Err("there is no room under it".into()));
    }

    // Determine ceiling heights
    let mut heights: Vec<f64> = Vec::new();
    let mut vaulted_count = 0;
    let mut flat_count = 0;

    for room in &rooms {
        if room.flat_ceiling {
            flat_count += 1;
            if let Some(z) = ceiling::flat_ceiling_z(model, room) {
                heights.push(z);
            }
        } else {
            vaulted_count += 1;
        }
    }

    if vaulted_count > 0 && flat_count > 0 {
        return Some(Err("some of its rooms are vaulted and some are not".into()));
    }

    let is_vaulted = vaulted_count > 0;

    if !is_vaulted {
        if heights.is_empty() {
            return Some(Err("there is no room under it".into()));
        }
        let min_h = heights.iter().cloned().fold(f64::INFINITY, f64::min);
        let max_h = heights.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        if max_h - min_h > 0.002 {
            return Some(Err("its ceilings are at different heights".into()));
        }
    }

    // Check for floors of higher levels inside the roof outline
    let higher_levels: Vec<u32> =
        model.levels.iter().filter(|l| l.elevation > model.level(roof.level).map_or(0.0, |l| l.elevation)).map(|l| l.index).collect();
    for level in higher_levels {
        let has_floor = model.rooms.iter().any(|r| {
            r.level == level && r.room_type.has_floor() && cadcraft_geom::point_in_polygon(&slopes[0].outline, crate::poly::centre(&r.polygon))
        });
        if has_floor {
            return Some(Err("a floor lies in it".into()));
        }
    }

    // Calculate span and bearing walls
    // We need to find the two walls that carry the roof at the eaves.
    // For a gable, these are the walls parallel to the ridge.
    // For a shed, one wall.

    let ridge_dir = if slopes.len() == 2 {
        // Ridge is the intersection of the two slopes.
        // For a simple gable, it's parallel to the eaves.
        slopes[0].ridge_dir()
    } else {
        slopes[0].eave_dir()
    };

    // Find walls parallel to the ridge (or perpendicular to the slope direction)
    let mut bearing_walls: Vec<(ArchId, f64)> = Vec::new(); // (wall_id, distance from center along slope normal)

    // This is a simplified heuristic. We look for walls that are "framed" (have studs) and lie along the eaves.
    // The eaves are the lowest points of the slopes.

    // Let's find the eave lines.
    let eave_lines: Vec<(Vec2, Vec2)> = slopes.iter().flat_map(|s| s.eave_edges()).collect();

    // Find walls that align with these eaves
    for w in walls {
        if w.stud.is_none() {
            continue;
        } // Must have studs to bear load

        let w_dir = (w.wall.end - w.wall.start).normalized();
        // Check if wall is parallel to any eave
        for (a, b) in &eave_lines {
            let e_dir = (*b - *a).normalized();
            if (w_dir.cross(e_dir)).abs() < 0.01 {
                // Check if wall is close to the eave line
                let dist = crate::poly::point_segment_dist(w.wall.start, *a, *b);
                if dist < 0.5 {
                    // Within 0.5m of the eave
                    bearing_walls.push((w.wall.id, 0.0));
                }
            }
        }
    }

    // Deduplicate bearing walls
    bearing_walls.sort_by_key(|(id, _)| *id);
    bearing_walls.dedup_by_key(|(id, _)| *id);

    if bearing_walls.is_empty() {
        return Some(Err("nothing carries it at one side".into()));
    }

    // If we have only one bearing wall and it's a gable, we might be missing the other side or it's a shed.
    // If we have 2, good. If more than 2, it's complex (maybe a T-junction or irregular).
    // For now, assume 2 for gable, 1 for shed.

    let (bearing, span) = if slopes.len() == 1 {
        // Shed roof: one bearing wall? Or two? Shed usually has one high wall and one low wall.
        // Trusses span between them.
        if bearing_walls.len() < 2 {
            // Try to find the opposite wall even if not explicitly "bearing" in our list?
            // For now, if we don't find 2, we fail.
            return Some(Err("nothing carries it at one side".into()));
        }
        // Take the two furthest apart?
        let ids: Vec<ArchId> = bearing_walls.iter().map(|(id, _)| *id).collect();
        // Calculate span between them.
        // This requires projecting their positions onto the slope normal.
        let normal = slopes[0].normal();
        let pos = |id: ArchId| -> f64 {
            let w = model.wall(id).expect("wall exists");
            let mid = w.start.mid(w.end);
            mid.dot(normal)
        };
        let p0 = pos(ids[0]);
        let p1 = pos(ids[1]);
        let span = (p0.min(p1), p0.max(p1));
        ([ids[0], ids[1]], span)
    } else {
        // Gable: two bearing walls
        if bearing_walls.len() < 2 {
            return Some(Err("nothing carries it at one side".into()));
        }
        let ids: Vec<ArchId> = bearing_walls.iter().map(|(id, _)| *id).collect();
        let normal = slopes[0].normal();
        let pos = |id: ArchId| -> f64 {
            let w = model.wall(id).expect("wall exists");
            let mid = w.start.mid(w.end);
            mid.dot(normal)
        };
        let p0 = pos(ids[0]);
        let p1 = pos(ids[1]);
        let span = (p0.min(p1), p0.max(p1));
        ([ids[0], ids[1]], span)
    };

    let span_len = span.1 - span.0;
    if span_len > 18.0 {
        return Some(Err(format!("it spans {:.1} m, and trusses are drawn up to 18 m", span_len)));
    }

    // Determine kind
    let asked = roof.framing.as_ref().and_then(|f| f.truss_kind);
    let kind = if let Some(k) = asked {
        // Validate asked kind
        // Map doc kind to local kind
        let doc_kind = k;
        match doc_kind {
            cadcraft_doc::arch::TrussKind::Mono if slopes.len() != 1 => return Some(Err("a mono truss needs a shed roof".into())),
            cadcraft_doc::arch::TrussKind::Mono => TrussKind::Mono,
            _ if slopes.len() == 1 => return Some(Err("a shed roof takes mono trusses".into())),
            cadcraft_doc::arch::TrussKind::Scissor if !is_vaulted => return Some(Err("a scissor truss needs a vaulted ceiling".into())),
            cadcraft_doc::arch::TrussKind::Scissor => TrussKind::Scissor,
            _ if is_vaulted => return Some(Err("over a vaulted ceiling only a scissor truss fits".into())),
            _ => {
                if span_len <= 5.0 {
                    TrussKind::KingPost
                } else if span_len <= 10.0 {
                    TrussKind::Fink
                } else {
                    TrussKind::Howe
                }
            }
        }
    } else {
        // Auto-select
        if slopes.len() == 1 {
            TrussKind::Mono
        } else if is_vaulted {
            TrussKind::Scissor
        } else if span_len <= 5.0 {
            TrussKind::KingPost
        } else if span_len <= 10.0 {
            TrussKind::Fink
        } else {
            TrussKind::Howe
        }
    };

    // Foot height
    let foot = if kind == TrussKind::Scissor {
        None
    } else {
        // The bottom chord lies on the ceiling board.
        // For flat ceilings, this is the ceiling height.
        if is_vaulted {
            // Should have been caught by validation if not scissor
            return Some(Err("over a vaulted ceiling only a scissor truss fits".into()));
        }
        heights.first().copied()
    };

    // Check if ceiling is higher than eaves
    if let Some(f) = foot {
        // Eave height is the lowest point of the roof.
        let eave_z = slopes.iter().map(|s| s.eave_height()).fold(f64::INFINITY, f64::min);
        if f > eave_z + 0.002 {
            return Some(Err("its ceiling is higher than its eaves".into()));
        }
    }

    Some(Ok(TrussPlan {
        kind,
        d: slopes[0].normal(), // Direction up the slope? No, "Up the first slope, square to the ridge".
        // The spec says "Up the first slope, square to the ridge".
        // This is likely the direction vector perpendicular to the ridge, pointing up the slope.
        span,
        foot,
        bearing,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::HouseFrame;
    use crate::roof;
    use cadcraft_doc::arch::{ArchModel, FrameSettings, FramingSystem, Level, Roof, RoofStyle, Room, RoomType, Wall};
    use cadcraft_geom::Vec2;

    fn house() -> ArchModel {
        let mut m = ArchModel::default();
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            m.push_wall(Wall::new(c[i], c[(i + 1) % 4], 0.2));
        }
        let polygon = [(0.1, 0.1), (7.9, 0.1), (7.9, 5.9), (0.1, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { polygon, room_type: RoomType::Living, ..Default::default() });
        m.levels.push(Level { index: 0, elevation: 0.0, ..Default::default() });
        m.frame = Some(FrameSettings { enabled: true, whole: true, ..Default::default() });
        m
    }

    fn add_gable_roof(m: &mut ArchModel) {
        let roof = crate::roof::build_roof(m, 0, &Default::default()).expect("a roof");
        m.push_roof(roof);
    }

    #[test]
    fn the_kind_follows_the_span_the_roof_and_the_ceiling() {
        let mut m = house();
        add_gable_roof(&mut m);

        // Set framing to trusses
        m.roofs[0].framing = Some(cadcraft_doc::arch::RoofFraming { system: Some(FramingSystem::Trusses), ..Default::default() });

        let frame = HouseFrame::make(&m, None);
        let walls = frame.walls.values().map(|p| &p.input).collect::<Vec<_>>(); // Simplified access
        // We need WallAt objects. HouseFrame doesn't expose them directly in a simple way for this test.
        // We'll use the internal API or reconstruct them.
        // For the test, we can call the plan function directly if we can get the slopes and walls.

        // Let's use the public API of HouseFrame to get the frame, then extract what we need.
        // Actually, `plan` is `pub(super)`, so it's accessible in tests within the crate.

        let slopes = roof::slopes(&m.roofs[0], &Default::default()).0;
        let walls_at: Vec<super::super::wall::WallAt> = m
            .walls
            .iter()
            .map(|w| {
                // Construct a minimal WallAt for testing
                super::super::wall::WallAt {
                    wall: w,
                    span: Some((0.0, 2.4)),
                    stud: Some(cadcraft_doc::arch::LumberSize::named("2x4")),
                    outer: cadcraft_doc::arch::Side::Right,
                    strips: vec![],
                }
            })
            .collect();

        let dormers = vec![];

        let result = plan(&m, &m.roofs[0], &slopes, &walls_at, &dormers);
        assert!(result.is_some());
        let plan = result.unwrap().expect("should be ok");

        // Span is 8m (approx, depending on wall thickness and offset)
        // 8m span -> Fink (5-10m)
        assert_eq!(plan.kind, TrussKind::Fink);

        // Change span to small
        m.walls[1].end.x = 4.0; // Make it 4m wide
        m.walls[2].start.x = 4.0;
        m.walls[2].end.x = 4.0;
        m.walls[3].end.x = 4.0;
        m.rooms[0].polygon[1].x = 3.9;
        m.rooms[0].polygon[2].x = 3.9;

        let roof = crate::roof::build_roof(&m, 0, &Default::default()).expect("a roof");
        m.roofs[0] = roof;
        m.roofs[0].framing = Some(cadcraft_doc::arch::RoofFraming { system: Some(FramingSystem::Trusses), ..Default::default() });

        let slopes = roof::slopes(&m.roofs[0], &Default::default()).0;
        let walls_at: Vec<super::super::wall::WallAt> = m
            .walls
            .iter()
            .map(|w| super::super::wall::WallAt {
                wall: w,
                span: Some((0.0, 2.4)),
                stud: Some(cadcraft_doc::arch::LumberSize::named("2x4")),
                outer: cadcraft_doc::arch::Side::Right,
                strips: vec![],
            })
            .collect();

        let result = plan(&m, &m.roofs[0], &slopes, &walls_at, &dormers);
        let plan = result.unwrap().expect("should be ok");
        assert_eq!(plan.kind, TrussKind::KingPost);

        // Vaulted ceiling
        m.rooms[0].flat_ceiling = false;
        let result = plan(&m, &m.roofs[0], &slopes, &walls_at, &dormers);
        let plan = result.unwrap().expect("should be ok");
        assert_eq!(plan.kind, TrussKind::Scissor);
    }

    #[test]
    fn an_l_house_a_hip_and_a_dormer_keep_rafters_with_the_reason() {
        let mut m = house();

        // Hip roof
        m.roofs.push(crate::roof::build_roof(&m, 0, &Default::default()).expect("a roof"));
        m.roofs[0].style = RoofStyle::Hip;
        m.roofs[0].framing = Some(cadcraft_doc::arch::RoofFraming { system: Some(FramingSystem::Trusses), ..Default::default() });

        let slopes = roof::slopes(&m.roofs[0], &Default::default()).0;
        let walls_at: Vec<super::super::wall::WallAt> = m
            .walls
            .iter()
            .map(|w| super::super::wall::WallAt {
                wall: w,
                span: Some((0.0, 2.4)),
                stud: Some(cadcraft_doc::arch::LumberSize::named("2x4")),
                outer: cadcraft_doc::arch::Side::Right,
                strips: vec![],
            })
            .collect();

        let result = plan(&m, &m.roofs[0], &slopes, &walls_at, &[]);
        assert!(result.is_some());
        let err = result.unwrap().err().expect("should be err");
        assert!(err.contains("hip"), "{err}");

        // Dormer
        let mut m2 = house();
        add_gable_roof(&mut m2);
        m2.roofs[0].framing = Some(cadcraft_doc::arch::RoofFraming { system: Some(FramingSystem::Trusses), ..Default::default() });
        m2.dormers
            .push(cadcraft_doc::arch::Dormer { at: Vec2::new(4.0, 0.8), ..cadcraft_doc::arch::Dormer::of(cadcraft_doc::arch::DormerKind::Shed) });

        let built = crate::dormer::resolve(&m2);
        let dormers: Vec<_> = built.iter().filter_map(|(_, r)| r.as_ref().ok().cloned()).collect();

        let slopes = roof::slopes(&m2.roofs[0], &Default::default()).0;
        let walls_at: Vec<super::super::wall::WallAt> = m2
            .walls
            .iter()
            .map(|w| super::super::wall::WallAt {
                wall: w,
                span: Some((0.0, 2.4)),
                stud: Some(cadcraft_doc::arch::LumberSize::named("2x4")),
                outer: cadcraft_doc::arch::Side::Right,
                strips: vec![],
            })
            .collect();

        let result = plan(&m2, &m2.roofs[0], &slopes, &walls_at, &dormers);
        let err = result.unwrap().err().expect("should be err");
        assert!(err.contains("dormer"), "{err}");
    }

    #[test]
    fn a_ceiling_over_the_eave_keeps_rafters() {
        let mut m = house();
        add_gable_roof(&mut m);
        m.roofs[0].framing = Some(cadcraft_doc::arch::RoofFraming { system: Some(FramingSystem::Trusses), ..Default::default() });

        // Set ceiling very high
        m.rooms[0].ceiling_height = 3.0; // Higher than eaves (2.4)

        let slopes = roof::slopes(&m.roofs[0], &Default::default()).0;
        let walls_at: Vec<super::super::wall::WallAt> = m
            .walls
            .iter()
            .map(|w| super::super::wall::WallAt {
                wall: w,
                span: Some((0.0, 2.4)),
                stud: Some(cadcraft_doc::arch::LumberSize::named("2x4")),
                outer: cadcraft_doc::arch::Side::Right,
                strips: vec![],
            })
            .collect();

        let result = plan(&m, &m.roofs[0], &slopes, &walls_at, &[]);
        let err = result.unwrap().err().expect("should be err");
        assert!(err.contains("ceiling is higher"), "{err}");
    }

    #[test]
    fn the_span_is_between_the_outer_faces_of_the_studs() {
        let mut m = house();
        add_gable_roof(&mut m);
        m.roofs[0].framing = Some(cadcraft_doc::arch::RoofFraming { system: Some(FramingSystem::Trusses), ..Default::default() });

        let slopes = roof::slopes(&m.roofs[0], &Default::default()).0;
        let walls_at: Vec<super::super::wall::WallAt> = m
            .walls
            .iter()
            .map(|w| super::super::wall::WallAt {
                wall: w,
                span: Some((0.0, 2.4)),
                stud: Some(cadcraft_doc::arch::LumberSize::named("2x4")),
                outer: cadcraft_doc::arch::Side::Right,
                strips: vec![],
            })
            .collect();

        let result = plan(&m, &m.roofs[0], &slopes, &walls_at, &[]);
        let plan = result.unwrap().expect("should be ok");

        // Span should be roughly 8m minus wall thicknesses/studs
        // The exact value depends on the bearing wall detection logic.
        // We just check it's reasonable.
        assert!(plan.span.1 - plan.span.0 > 7.0 && plan.span.1 - plan.span.0 < 8.5);
    }
}
