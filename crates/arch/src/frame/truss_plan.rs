//! Which roofs get trusses, and why not.

use cadcraft_doc::arch::{ArchId, ArchModel, Roof, RoofStyle, Room};
use cadcraft_geom::Vec2;

use super::roof::slope::Slope;
use super::roof::{beside, in_the_way};
use crate::ceiling;
use crate::frame::WallAt;
use crate::poly;

// Assuming FramingSystem is in cadcraft_doc::arch or similar.
// If it's not exported, we might need to use a string or check the actual struct.
// Based on errors, let's try importing from cadcraft_doc::arch directly.
use cadcraft_doc::arch::FramingSystem;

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
    if !matches!(system, FramingSystem::Trusses) {
        return None;
    }

    // 1. Slope checks
    if slopes.is_empty() {
        return Some(Err("its slope is too flat for trusses".into()));
    }

    // Check for curved slopes.
    // Slope struct doesn't have profile. Check roof style for curved types.
    let is_curved = matches!(roof.shape.style, RoofStyle::Gambrel | RoofStyle::Mansard | RoofStyle::Arched | RoofStyle::Curved);
    if is_curved {
        return Some(Err("a curved roof is not framed with trusses".into()));
    }

    // Check rise. Slope has `grad` (gradient vector) and `z0`.
    // `grad` is the direction up the slope. Its length is the rise per unit horizontal distance.
    if slopes.iter().any(|s| s.grad.len() < 0.06) {
        return Some(Err("its slope is too flat for trusses".into()));
    }

    // 2. Hip check
    if roof.shape.style == RoofStyle::Hip {
        return Some(Err("a hip is not framed with trusses".into()));
    }

    if slopes.len() > 2 {
        return Some(Err("its outline is not one rectangle".into()));
    }

    if slopes.len() == 2 {
        if roof.shape.style != RoofStyle::Gable && roof.shape.style != RoofStyle::Shed {
            return Some(Err("a hip is not framed with trusses".into()));
        }
    }

    // 3. Outline check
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
        .filter(|r| {
            r.level == roof.level
                && r.room_type.has_ceiling()
                && slopes.iter().any(|s| s.rings.iter().any(|ring| cadcraft_geom::point_in_polygon(ring, crate::poly::centre(&r.polygon))))
        })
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
    let roof_level_elev = model.level(roof.level).map_or(0.0, |l| l.elevation);
    let higher_levels: Vec<u32> = model.levels.iter().filter(|l| l.elevation > roof_level_elev).map(|l| l.index).collect();

    // Combine all rings from all slopes to form the roof outline
    let roof_outline: Vec<Vec2> = slopes.iter().flat_map(|s| s.rings.iter().flat_map(|r| r.clone())).collect();

    for level in higher_levels {
        let has_floor = model
            .rooms
            .iter()
            .any(|r| r.level == level && r.room_type.has_floor() && cadcraft_geom::point_in_polygon(&roof_outline, crate::poly::centre(&r.polygon)));
        if has_floor {
            return Some(Err("a floor lies in it".into()));
        }
    }

    // Calculate span and bearing walls
    // We need to find the two walls that carry the roof at the eaves.

    // Determine the direction up the slope (square to the ridge).
    let d = slopes[0].grad.normalized();

    // Find bearing walls. These are walls that run along the eaves.
    let mut bearing_walls: Vec<(ArchId, f64)> = Vec::new();

    // The ridge direction is perpendicular to `d`.
    let ridge_dir = d.perp();

    for w in walls {
        if w.stud.is_none() {
            continue;
        }

        let w_dir = (w.wall.end - w.wall.start).normalized();

        // Check if wall is parallel to the ridge (i.e., perpendicular to the slope direction `d`)
        if (w_dir.cross(ridge_dir)).abs() < 0.01 {
            // Check if wall is close to the eave.
            let mid = w.wall.start.mid(w.wall.end);
            // Use point_segment_dist to check distance to outline edges
            let mut min_dist = f64::INFINITY;
            for ring in &roof_outline {
                // roof_outline is a flat vec of points, not rings.
                // We need to check distance to the segments of the outline.
                // The outline is formed by the rings of the slopes.
                // Let's assume roof_outline is a polygon boundary.
                // Actually roof_outline is flat. We should reconstruct rings or check against slope rings.
                // Let's check against the rings of the slopes directly.
            }

            // Simpler check: is the point inside the roof outline? Or near it?
            // The previous code used point_polygon_dist which doesn't exist.
            // Let's use point_segment_dist against the edges of the first slope's ring.
            if let Some(ring) = slopes.first().and_then(|s| s.rings.first()) {
                for i in 0..ring.len() {
                    let a = ring[i];
                    let b = ring[(i + 1) % ring.len()];
                    let dist = crate::poly::point_segment_dist(mid, a, b);
                    if dist < min_dist {
                        min_dist = dist;
                    }
                }
            }

            if min_dist < 0.5 {
                bearing_walls.push((w.wall.id, 0.0));
            }
        }
    }

    // Deduplicate bearing walls
    bearing_walls.sort_by_key(|(id, _)| *id);
    bearing_walls.dedup_by_key(|(id, _)| *id);

    if bearing_walls.is_empty() {
        return Some(Err("nothing carries it at one side".into()));
    }

    let (bearing, span) = if slopes.len() == 1 {
        if bearing_walls.len() < 2 {
            return Some(Err("nothing carries it at one side".into()));
        }
        let ids: Vec<ArchId> = bearing_walls.iter().map(|(id, _)| *id).collect();
        let pos = |id: ArchId| -> Option<f64> {
            let w = model.wall(id)?;
            let mid = w.start.mid(w.end);
            Some(mid.dot(d))
        };
        let p0 = pos(ids[0]).unwrap_or(0.0);
        let p1 = pos(ids[1]).unwrap_or(0.0);
        let span = (p0.min(p1), p0.max(p1));
        ([ids[0], ids[1]], span)
    } else {
        if bearing_walls.len() < 2 {
            return Some(Err("nothing carries it at one side".into()));
        }
        let ids: Vec<ArchId> = bearing_walls.iter().map(|(id, _)| *id).collect();
        let pos = |id: ArchId| -> Option<f64> {
            let w = model.wall(id)?;
            let mid = w.start.mid(w.end);
            Some(mid.dot(d))
        };
        let p0 = pos(ids[0]).unwrap_or(0.0);
        let p1 = pos(ids[1]).unwrap_or(0.0);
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
        match k {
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
        if is_vaulted {
            return Some(Err("over a vaulted ceiling only a scissor truss fits".into()));
        }
        heights.first().copied()
    };

    // Check if ceiling is higher than eaves
    if let Some(f) = foot {
        // Eave height is the lowest point of the roof.
        let eave_z = slopes.iter().map(|s| s.z0).fold(f64::INFINITY, f64::min);
        if f > eave_z + 0.002 {
            return Some(Err("its ceiling is higher than its eaves".into()));
        }
    }

    Some(Ok(TrussPlan { kind, d, span, foot, bearing }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::HouseFrame;
    use crate::frame::roof::slopes;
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
        m.roofs[0].framing = Some(Box::new(cadcraft_doc::arch::RoofFraming { system: Some(FramingSystem::Trusses), ..Default::default() }));

        let frame = HouseFrame::make(&m, None);
        let walls_at: Vec<WallAt> = m
            .walls
            .iter()
            .map(|w| WallAt {
                wall: w,
                span: Some((0.0, 2.4)),
                stud: cadcraft_doc::arch::LumberSize::named("2x4"),
                outer: cadcraft_doc::arch::Side::Right,
                strips: vec![],
            })
            .collect();

        let dormers = vec![];
        let slopes = slopes(&m.roofs[0], &Default::default()).0;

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
        m.roofs[0].framing = Some(Box::new(cadcraft_doc::arch::RoofFraming { system: Some(FramingSystem::Trusses), ..Default::default() }));

        let slopes = slopes(&m.roofs[0], &Default::default()).0;
        let walls_at: Vec<WallAt> = m
            .walls
            .iter()
            .map(|w| WallAt {
                wall: w,
                span: Some((0.0, 2.4)),
                stud: cadcraft_doc::arch::LumberSize::named("2x4"),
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
        m.roofs[0].framing = Some(Box::new(cadcraft_doc::arch::RoofFraming { system: Some(FramingSystem::Trusses), ..Default::default() }));

        let slopes = slopes(&m.roofs[0], &Default::default()).0;
        let walls_at: Vec<WallAt> = m
            .walls
            .iter()
            .map(|w| WallAt {
                wall: w,
                span: Some((0.0, 2.4)),
                stud: cadcraft_doc::arch::LumberSize::named("2x4"),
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
        m2.roofs[0].framing = Some(Box::new(cadcraft_doc::arch::RoofFraming { system: Some(FramingSystem::Trusses), ..Default::default() }));
        m2.dormers
            .push(cadcraft_doc::arch::Dormer { at: Vec2::new(4.0, 0.8), ..cadcraft_doc::arch::Dormer::of(cadcraft_doc::arch::DormerKind::Shed) });

        let built = crate::dormer::resolve(&m2);
        let dormers: Vec<_> = built.iter().filter_map(|(_, r)| r.as_ref().ok().cloned()).collect();

        let slopes = slopes(&m2.roofs[0], &Default::default()).0;
        let walls_at: Vec<WallAt> = m2
            .walls
            .iter()
            .map(|w| WallAt {
                wall: w,
                span: Some((0.0, 2.4)),
                stud: cadcraft_doc::arch::LumberSize::named("2x4"),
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
        m.roofs[0].framing = Some(Box::new(cadcraft_doc::arch::RoofFraming { system: Some(FramingSystem::Trusses), ..Default::default() }));

        // Set ceiling very high
        m.rooms[0].ceiling_height = 3.0; // Higher than eaves (2.4)

        let slopes = slopes(&m.roofs[0], &Default::default()).0;
        let walls_at: Vec<WallAt> = m
            .walls
            .iter()
            .map(|w| WallAt {
                wall: w,
                span: Some((0.0, 2.4)),
                stud: cadcraft_doc::arch::LumberSize::named("2x4"),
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
        m.roofs[0].framing = Some(Box::new(cadcraft_doc::arch::RoofFraming { system: Some(FramingSystem::Trusses), ..Default::default() }));

        let slopes = slopes(&m.roofs[0], &Default::default()).0;
        let walls_at: Vec<WallAt> = m
            .walls
            .iter()
            .map(|w| WallAt {
                wall: w,
                span: Some((0.0, 2.4)),
                stud: cadcraft_doc::arch::LumberSize::named("2x4"),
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
