//! Snapping to architectural objects (walls, openings).

use super::SnapHit;
use super::mode;
use cadcraft_arch::{join::face_lines, wall::wall_dir};
use cadcraft_doc::arch::Opening;
use cadcraft_doc::{Drawing, Wall};
use cadcraft_geom::{Segment, Vec2};

/// Maximum walls scanned by a single arch-snap query.
const MAX_ARCH_WALLS: usize = 4096;
/// Maximum openings scanned by a single arch-snap query.
const MAX_ARCH_OPENINGS: usize = 8192;

/// Snap to architectural objects (walls, openings).
///
/// Returns the closest hit among, in priority order:
/// 1. Wall face-line endpoints (`mode::END`, name `"wall end"`).
/// 2. Wall face-line midpoints (`mode::MID`, name `"wall mid"`).
/// 3. Opening rough-opening edges on both wall faces (`mode::END`, name `"opening edge"`).
/// 4. Nearest point on a wall face line (`mode::NEA`, name `"wall end"`).
///
/// Only `END`, `MID`, `NEA` OSMODE bits are respected; `OFF` disables everything.
/// Non-finite points are skipped. Returns `None` when no candidate is within `aperture`.
pub fn arch_snap(d: &Drawing, cursor: Vec2, aperture: f64, osmode: u32) -> Option<SnapHit> {
    if osmode == 0 || osmode & mode::OFF != 0 || !cursor.is_finite() || !(aperture.is_finite() && aperture > 0.0) {
        return None;
    }

    let model = &d.arch;
    // Only walls that span the shown level are candidates; with no shown level
    // (None) every wall is considered, as before. If the shown level index does
    // not exist in the model, nothing is kept (fail closed).
    let keep_all = model.plan_level.is_none();
    let shown = model.plan_level.and_then(|i| model.levels.iter().find(|l| l.index == i));
    let walls: Vec<&Wall> = model
        .walls
        .iter()
        .filter(|w| {
            if keep_all {
                true
            } else if let Some(lvl) = shown {
                w.spans_level(lvl, &model.levels)
            } else {
                false
            }
        })
        .take(MAX_ARCH_WALLS)
        .collect();

    let mut cands: Vec<(f64, u8, u32, Vec2, &'static str)> = Vec::with_capacity(256);
    // (dist, priority, osmode, point, name)

    // 1. Wall face-line endpoints.
    if osmode & mode::END != 0 {
        for w in &walls {
            if let Some([(s1, e1), (s2, e2)]) = face_lines(w) {
                for p in [s1, e1, s2, e2] {
                    if p.is_finite() && p.dist(cursor) <= aperture {
                        cands.push((p.dist(cursor), 0, mode::END, p, "wall end"));
                    }
                }
            }
        }
    }

    // 2. Wall face-line midpoints.
    if osmode & mode::MID != 0 {
        for w in &walls {
            if let Some([(s1, e1), (s2, e2)]) = face_lines(w) {
                for (s, e) in [(s1, e1), (s2, e2)] {
                    let m = (s + e) * 0.5;
                    if m.is_finite() && m.dist(cursor) <= aperture {
                        cands.push((m.dist(cursor), 1, mode::MID, m, "wall mid"));
                    }
                }
            }
        }
    }

    // 3. Opening rough-opening edges on both wall faces.
    if osmode & mode::END != 0 {
        for op in model.openings.iter().take(MAX_ARCH_OPENINGS) {
            if !op.offset.is_finite() || !op.width.is_finite() {
                continue;
            }
            let Some(wl) = walls.iter().find(|w| w.id == op.host) else {
                continue;
            };
            let start = wl.start;
            let Some(dir) = wall_dir(wl) else {
                continue;
            };
            let perp = Vec2::new(-dir.y, dir.x);
            let half_t = wl.thickness / 2.0;
            let o1 = op.offset;
            let o2 = o1 + op.width;
            for o in [o1, o2] {
                if !o.is_finite() {
                    continue;
                }
                for sign in [1.0f64, -1.0f64] {
                    let p = start + dir * o + perp * (half_t * sign);
                    if p.is_finite() && p.dist(cursor) <= aperture {
                        cands.push((p.dist(cursor), 2, mode::END, p, "opening edge"));
                    }
                }
            }
        }
    }

    // 4. Nearest point on any wall face line.
    if osmode & mode::NEA != 0 {
        for w in &walls {
            if let Some([(s1, e1), (s2, e2)]) = face_lines(w) {
                for (s, e) in [(s1, e1), (s2, e2)] {
                    let seg = Segment::Line(cadcraft_geom::Line::new(s, e));
                    let closest = seg.closest(cursor);
                    if closest.is_finite() && closest.dist(cursor) <= aperture {
                        cands.push((closest.dist(cursor), 3, mode::NEA, closest, "wall nearest"));
                    }
                }
            }
        }
    }

    // Pick the closest, breaking ties by lower priority index (wall end > wall mid >
    // opening edge > nearest).
    let best = cands.iter().min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));

    best.map(|(_, _, m, point, name)| SnapHit { point: *point, mode: *m, name: *name, viewport: None, deferred: None, source: None })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snap::osnap;
    use cadcraft_doc::arch::Opening;
    use cadcraft_doc::{Common, Drawing, EntityKind, Level, Line, Space};
    use cadcraft_geom::{Vec2, Vec3};

    /// A drawing with one wall (0,0)→(10,0), thickness 0.3.
    fn wall_drawing() -> Drawing {
        let mut d = Drawing::new_imperial();
        let wall = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.3,
            ..Default::default()
        };
        d.arch.walls.push(wall);
        d
    }

    /// A drawing with one wall and one opening (offset 2.0, width 1.0).
    fn opening_drawing() -> Drawing {
        let mut d = wall_drawing();
        let opening = Opening { id: cadcraft_arch::ArchId(100), host: cadcraft_arch::ArchId(1), offset: 2.0, width: 1.0, ..Default::default() };
        d.arch.openings.push(opening);
        d
    }

    #[test]
    fn snaps_to_a_wall_endpoint() {
        let d = wall_drawing();
        // Top face-line endpoint at (10.0, 0.15).
        let hit = arch_snap(&d, Vec2::new(10.0, 0.15), 0.1, mode::END).unwrap();
        assert_eq!(hit.name, "wall end");
        assert!((hit.point - Vec2::new(10.0, 0.15)).len() < 0.01);
    }

    #[test]
    fn snaps_to_a_wall_face_midpoint() {
        let d = wall_drawing();
        // Top face-line midpoint at (5.0, 0.15).
        let hit = arch_snap(&d, Vec2::new(5.0, 0.15), 0.1, mode::MID).unwrap();
        assert_eq!(hit.name, "wall mid");
        assert!((hit.point - Vec2::new(5.0, 0.15)).len() < 0.01);
    }

    #[test]
    fn snaps_to_an_opening_edge() {
        let d = opening_drawing();
        // Opening edge on top face at offset 2.0: (2.0, 0.15).
        let hit = arch_snap(&d, Vec2::new(2.0, 0.15), 0.1, mode::END).unwrap();
        assert_eq!(hit.name, "opening edge");
        assert!((hit.point - Vec2::new(2.0, 0.15)).len() < 0.01);
    }

    #[test]
    fn arch_snap_ignores_non_finite_walls() {
        let mut d = Drawing::new_imperial();
        let bad_wall = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(f64::NAN, 0.0),
            end: Vec2::new(f64::INFINITY, 0.0),
            thickness: f64::NAN,
            ..Default::default()
        };
        d.arch.walls.push(bad_wall);
        assert!(arch_snap(&d, Vec2::new(0.0, 0.0), 1.0, mode::END | mode::MID | mode::NEA).is_none());
    }

    #[test]
    fn entity_snapping_is_unchanged() {
        let mut d = Drawing::new_imperial();
        let line = Line { a: Vec3::new(0.0, 0.0, 0.0), b: Vec3::new(10.0, 0.0, 0.0) };
        d.add(&Space::Model, Common::default(), EntityKind::Line(line)).unwrap();
        // Arch objects far away – must not affect entity snap results.
        let wall = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(100.0, 100.0),
            end: Vec2::new(110.0, 100.0),
            thickness: 0.3,
            ..Default::default()
        };
        d.arch.walls.push(wall);

        let hit = osnap(&d, &Space::Model, Vec2::new(9.8, 0.1), 0.5, mode::END, None, false).unwrap();
        assert!((hit.point - Vec2::new(10.0, 0.0)).len() < 1e-9);
        assert_eq!(hit.name, "Endpoint");
    }

    #[test]
    fn empty_drawing_no_snap() {
        let d = Drawing::new_imperial();
        assert!(arch_snap(&d, Vec2::new(0.0, 0.0), 1.0, mode::END | mode::MID | mode::NEA).is_none());
    }

    #[test]
    fn off_mode_disables_arch_snap() {
        let d = wall_drawing();
        assert!(arch_snap(&d, Vec2::new(10.0, 0.15), 0.1, mode::END | mode::OFF).is_none());
    }

    #[test]
    fn wall_end_beats_opening_edge_at_same_point() {
        let mut d = wall_drawing();
        // Opening at offset 0: its left edge coincides with the wall's start endpoint.
        let opening = Opening { id: cadcraft_arch::ArchId(100), host: cadcraft_arch::ArchId(1), offset: 0.0, width: 1.0, ..Default::default() };
        d.arch.openings.push(opening);
        // Cursor at the wall's top-face start endpoint (0.0, 0.15).
        let hit = arch_snap(&d, Vec2::new(0.0, 0.15), 0.1, mode::END).unwrap();
        // Wall end (priority 0) must win over opening edge (priority 2).
        assert_eq!(hit.name, "wall end");
        assert!((hit.point - Vec2::new(0.0, 0.15)).len() < 0.01);
    }

    #[test]
    fn nearest_point_on_wall_face() {
        let d = wall_drawing();
        // Cursor above the middle of the top face line; NEA should snap to the face line.
        let hit = arch_snap(&d, Vec2::new(5.0, 0.5), 0.5, mode::NEA).unwrap();
        assert_eq!(hit.name, "wall nearest");
        // Closest point on the top face line (y = 0.15) is (5.0, 0.15).
        assert!((hit.point - Vec2::new(5.0, 0.15)).len() < 0.01);
    }

    #[test]
    fn aperture_boundary_is_inclusive() {
        let d = wall_drawing();
        // Wall endpoint at (10.0, 0.15); cursor exactly 0.1 away.
        let hit = arch_snap(&d, Vec2::new(10.0, 0.25), 0.1, mode::END);
        assert!(hit.is_some(), "point exactly at aperture distance must snap");
        assert_eq!(hit.unwrap().name, "wall end");
    }

    #[test]
    fn opening_on_missing_host_is_skipped() {
        let mut d = Drawing::new_imperial();
        // Opening whose host wall does not exist.
        let opening = Opening { id: cadcraft_arch::ArchId(100), host: cadcraft_arch::ArchId(999), offset: 2.0, width: 1.0, ..Default::default() };
        d.arch.openings.push(opening);
        assert!(arch_snap(&d, Vec2::new(2.0, 0.15), 0.1, mode::END).is_none());
    }

    #[test]
    fn closest_of_two_walls_wins() {
        let mut d = Drawing::new_imperial();
        let w1 = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.3,
            ..Default::default()
        };
        let w2 = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(2),
            start: Vec2::new(0.0, 10.0),
            end: Vec2::new(10.0, 10.0),
            thickness: 0.3,
            ..Default::default()
        };
        d.arch.walls.push(w1);
        d.arch.walls.push(w2);
        // Cursor closer to w1's endpoint (10.0, 0.15) than w2's (10.0, 9.85).
        let hit = arch_snap(&d, Vec2::new(10.0, 0.15), 2.0, mode::END).unwrap();
        assert_eq!(hit.name, "wall end");
        assert!((hit.point - Vec2::new(10.0, 0.15)).len() < 0.01);
    }

    #[test]
    fn arch_snap_ignores_walls_of_other_levels() {
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(cadcraft_doc::Level {
            index: 0,
            name: "Lower".into(),
            elevation: 0.0,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });
        d.arch.levels.push(cadcraft_doc::Level {
            index: 1,
            name: "Upper".into(),
            elevation: 2.7,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });

        let w0 = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(16.0, 5.0),
            thickness: 0.2,
            base_level: 0,
            ..Default::default()
        };
        let w1 = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(2),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(16.0, 5.0),
            thickness: 0.2,
            base_level: 1,
            ..Default::default()
        };

        d.arch.walls.push(w0.clone());
        d.arch.plan_level = Some(1);
        d.arch.walls.push(w1.clone());
        assert!(arch_snap(&d, Vec2::new(8.0, 5.0), 0.1, mode::END).is_some());

        d.arch.walls.clear();
        d.arch.walls.push(w0);
        assert!(arch_snap(&d, Vec2::new(8.0, 5.0), 0.1, mode::END).is_none());
    }

    /// MID and NEA snaps honour the shown level: the lower (level 0) wall is
    /// invisible when level 1 is shown, even at its own midpoint and nearest
    /// face, while the shown (level 1) wall's own mid and near points are
    /// returned.
    #[test]
    fn arch_snap_mid_nea_honour_the_shown_level() {
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(Level { index: 0, name: "Lower".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        let w_lower = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(10.0, 5.0),
            thickness: 0.2,
            base_level: 0,
            ..Default::default()
        };
        let w_upper = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(2),
            start: Vec2::new(8.0, 9.0),
            end: Vec2::new(10.0, 9.0),
            thickness: 0.2,
            base_level: 1,
            ..Default::default()
        };
        d.arch.walls.push(w_lower.clone());
        d.arch.walls.push(w_upper);
        d.arch.plan_level = Some(1);
        // At the lower wall's own midpoint / nearest face the shown-level snap must not find it.
        assert!(arch_snap(&d, Vec2::new(9.0, 5.1), 0.1, mode::MID).is_none());
        assert!(arch_snap(&d, Vec2::new(9.0, 5.2), 0.2, mode::NEA).is_none());
        // The shown (level 1) wall's own points are reachable.
        let hit_mid = arch_snap(&d, Vec2::new(9.0, 9.1), 0.1, mode::MID).unwrap();
        assert_eq!(hit_mid.name, "wall mid");
        assert!((hit_mid.point - Vec2::new(9.0, 9.1)).len() < 0.01);
        let hit_nea = arch_snap(&d, Vec2::new(9.0, 9.3), 0.5, mode::NEA).unwrap();
        assert_eq!(hit_nea.name, "wall nearest");
        assert!((hit_nea.point - Vec2::new(9.0, 9.1)).len() < 0.01);
    }

    /// An opening hosted on a wall that spans the shown level still snaps, while an
    /// opening on a wall that does not span the shown level does not: openings drop
    /// out with their host wall. (Spec: "Openings hosted on other levels drop out
    /// with their walls.")
    #[test]
    fn arch_snap_excludes_openings_on_other_levels() {
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(cadcraft_doc::Level {
            index: 0,
            name: "Lower".into(),
            elevation: 0.0,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });
        d.arch.levels.push(cadcraft_doc::Level {
            index: 1,
            name: "Upper".into(),
            elevation: 2.7,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });

        let w_shown = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(100),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(16.0, 5.0),
            thickness: 0.2,
            base_level: 1,
            ..Default::default()
        };
        let w_other = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(200),
            start: Vec2::new(100.0, 5.0),
            end: Vec2::new(108.0, 5.0),
            thickness: 0.2,
            base_level: 0,
            ..Default::default()
        };
        // Opening on the shown-level wall: top-face left edge at (10.0, 5.1).
        let op_shown = Opening { id: cadcraft_arch::ArchId(1000), host: cadcraft_arch::ArchId(100), offset: 2.0, width: 1.0, ..Default::default() };
        // Opening on the other-level wall: top-face left edge at (102.0, 5.1).
        let op_other = Opening { id: cadcraft_arch::ArchId(1001), host: cadcraft_arch::ArchId(200), offset: 2.0, width: 1.0, ..Default::default() };

        d.arch.walls.push(w_shown);
        d.arch.walls.push(w_other);
        d.arch.openings.push(op_shown);
        d.arch.openings.push(op_other);
        d.arch.plan_level = Some(1);

        // The shown-level opening's edge snaps.
        let hit = arch_snap(&d, Vec2::new(10.0, 5.1), 0.1, mode::END).unwrap();
        assert_eq!(hit.name, "opening edge");
        assert!((hit.point - Vec2::new(10.0, 5.1)).len() < 0.01);

        // The other-level opening's edge must not snap.
        assert!(arch_snap(&d, Vec2::new(102.0, 5.1), 0.1, mode::END).is_none());
    }

    /// When `plan_level` names an index that does not exist in the model, arch_snap
    /// keeps no walls (fail closed) rather than falling back to every wall.
    #[test]
    fn arch_snap_fails_closed_when_shown_level_missing() {
        let mut d = wall_drawing();
        // `plan_level` names index 99, which does not exist.
        d.arch.plan_level = Some(99);
        assert!(arch_snap(&d, Vec2::new(10.0, 0.15), 0.5, mode::END).is_none());
        assert!(arch_snap(&d, Vec2::new(5.0, 0.15), 0.5, mode::MID).is_none());
        assert!(arch_snap(&d, Vec2::new(5.0, 0.5), 0.5, mode::NEA).is_none());
    }

    /// With no level shown (`None`), every wall is a candidate, regardless of its
    /// level, as before the shown-level filter.
    #[test]
    fn arch_snap_keeps_all_walls_when_no_level_shown() {
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(cadcraft_doc::Level {
            index: 0,
            name: "Lower".into(),
            elevation: 0.0,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });
        d.arch.levels.push(cadcraft_doc::Level {
            index: 1,
            name: "Upper".into(),
            elevation: 2.7,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });
        let w_low = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(16.0, 5.0),
            thickness: 0.2,
            base_level: 0,
            ..Default::default()
        };
        let w_up = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(2),
            start: Vec2::new(8.0, 15.0),
            end: Vec2::new(16.0, 15.0),
            thickness: 0.2,
            base_level: 1,
            ..Default::default()
        };
        d.arch.walls.push(w_low);
        d.arch.walls.push(w_up);
        assert_eq!(d.arch.plan_level, None);

        // The level-0 wall's top-face end snaps.
        assert!(arch_snap(&d, Vec2::new(8.0, 5.1), 0.1, mode::END).is_some());
        // The level-1 wall's top-face end snaps too.
        assert!(arch_snap(&d, Vec2::new(8.0, 15.1), 0.1, mode::END).is_some());
    }

    /// A wall spanning several levels (base 0, top 1) is a candidate on the shown
    /// level 0 and level 1, but not on a level it does not span.
    #[test]
    fn arch_snap_multi_level_wall_is_a_candidate_on_both_shown_levels() {
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(cadcraft_doc::Level {
            index: 0,
            name: "Lower".into(),
            elevation: 0.0,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });
        d.arch.levels.push(cadcraft_doc::Level {
            index: 1,
            name: "Upper".into(),
            elevation: 2.7,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });
        d.arch.walls.push(cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(16.0, 5.0),
            thickness: 0.2,
            base_level: 0,
            top_level: Some(1),
            ..Default::default()
        });

        // Shown level 1 (the wall's top level): a candidate.
        d.arch.plan_level = Some(1);
        assert!(arch_snap(&d, Vec2::new(8.0, 5.1), 0.1, mode::END).is_some());
        // Shown level 0 (the wall's base level): a candidate.
        d.arch.plan_level = Some(0);
        assert!(arch_snap(&d, Vec2::new(8.0, 5.1), 0.1, mode::END).is_some());
        // Shown level 2: the wall does not span it.
        d.arch.levels.push(cadcraft_doc::Level {
            index: 2,
            name: "Roof".into(),
            elevation: 5.4,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });
        d.arch.plan_level = Some(2);
        assert!(arch_snap(&d, Vec2::new(8.0, 5.1), 0.1, mode::END).is_none());
    }

    /// A wall with a non-finite endpoint is never a candidate, even when it spans
    /// the shown level (the non-finite-point invariant).
    #[test]
    fn arch_snap_skips_non_finite_walls_on_the_shown_level() {
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(cadcraft_doc::Level {
            index: 0,
            name: "Lower".into(),
            elevation: 0.0,
            ceiling_height: 2.4,
            structure: 0.3,
            ..Default::default()
        });
        d.arch.walls.push(cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(f64::NAN, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.2,
            base_level: 0,
            ..Default::default()
        });
        d.arch.plan_level = Some(0);
        assert!(arch_snap(&d, Vec2::new(5.0, 0.15), 0.5, mode::END | mode::MID | mode::NEA).is_none());
    }

    /// With no level shown (`plan_level = None`), openings on walls at every
    /// level remain snap candidates, as with the wall filter.
    #[test]
    fn arch_snap_no_level_shown_keeps_openings_on_all_levels() {
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(Level { index: 0, name: "Lower".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        let w_low = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(16.0, 5.0),
            thickness: 0.2,
            base_level: 0,
            ..Default::default()
        };
        let w_up = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(2),
            start: Vec2::new(8.0, 15.0),
            end: Vec2::new(16.0, 15.0),
            thickness: 0.2,
            base_level: 1,
            ..Default::default()
        };
        d.arch.walls.push(w_low);
        d.arch.walls.push(w_up);
        // Opening on the level-0 wall: top-face left edge at (10.0, 5.1).
        d.arch.openings.push(Opening {
            id: cadcraft_arch::ArchId(1000),
            host: cadcraft_arch::ArchId(1),
            offset: 2.0,
            width: 1.0,
            ..Default::default()
        });
        // Opening on the level-1 wall: top-face left edge at (10.0, 15.1).
        d.arch.openings.push(Opening {
            id: cadcraft_arch::ArchId(2000),
            host: cadcraft_arch::ArchId(2),
            offset: 2.0,
            width: 1.0,
            ..Default::default()
        });
        assert_eq!(d.arch.plan_level, None);
        let hit_low = arch_snap(&d, Vec2::new(10.0, 5.1), 0.1, mode::END).unwrap();
        assert_eq!(hit_low.name, "opening edge");
        assert!((hit_low.point - Vec2::new(10.0, 5.1)).len() < 0.01);
        let hit_up = arch_snap(&d, Vec2::new(10.0, 15.1), 0.1, mode::END).unwrap();
        assert_eq!(hit_up.name, "opening edge");
        assert!((hit_up.point - Vec2::new(10.0, 15.1)).len() < 0.01);
    }

    /// A shown-level wall with three openings: every opening edge on both
    /// face-lines is a distinct, reachable snap candidate within the aperture.
    #[test]
    fn arch_snap_multiple_openings_on_shown_wall_each_edge_reachable() {
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(Level { index: 0, name: "Lower".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        let w = cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(16.0, 5.0),
            thickness: 0.2,
            base_level: 1,
            ..Default::default()
        };
        for (id, offset) in [(1000u32, 1.0f64), (2000u32, 4.0f64), (3000u32, 7.0f64)] {
            d.arch.openings.push(Opening { id: cadcraft_arch::ArchId(id), host: cadcraft_arch::ArchId(1), offset, width: 1.0, ..Default::default() });
        }
        d.arch.walls.push(w);
        d.arch.plan_level = Some(1);
        // Top-face edges (y = 5.1) at x = 9, 10, 12, 13, 15 (x = 16 coincides
        // with the wall's end-face endpoint, which has higher snap priority).
        for x in [9.0f64, 10.0f64, 12.0f64, 13.0f64, 15.0f64] {
            let hit = arch_snap(&d, Vec2::new(x, 5.1), 0.1, mode::END).unwrap();
            assert_eq!(hit.name, "opening edge");
            assert!((hit.point - Vec2::new(x, 5.1)).len() < 0.01);
        }
        // Bottom-face edges (y = 4.9) at the same x values.
        for x in [9.0f64, 10.0f64, 12.0f64, 13.0f64, 15.0f64] {
            let hit = arch_snap(&d, Vec2::new(x, 4.9), 0.1, mode::END).unwrap();
            assert_eq!(hit.name, "opening edge");
            assert!((hit.point - Vec2::new(x, 4.9)).len() < 0.01);
        }
    }

    /// When `plan_level` names a missing level, arch_snap keeps nothing: the
    /// openings drop out with their walls (fail closed), not just the wall
    /// face-line candidates.
    #[test]
    fn arch_snap_fails_closed_excludes_openings_when_shown_level_missing() {
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(Level { index: 0, name: "Lower".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.walls.push(cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(16.0, 5.0),
            thickness: 0.2,
            base_level: 0,
            ..Default::default()
        });
        // Opening at offset 2: top-face left edge at (10.0, 5.1).
        d.arch.openings.push(Opening {
            id: cadcraft_arch::ArchId(100),
            host: cadcraft_arch::ArchId(1),
            offset: 2.0,
            width: 1.0,
            ..Default::default()
        });
        d.arch.plan_level = Some(99);
        // No snap from the wall endpoints or the opening edge.
        assert!(arch_snap(&d, Vec2::new(8.0, 5.1), 0.1, mode::END).is_none());
        assert!(arch_snap(&d, Vec2::new(16.0, 5.1), 0.1, mode::END).is_none());
        assert!(arch_snap(&d, Vec2::new(10.0, 5.1), 0.1, mode::END).is_none());
        // A nearest-face snap is out too.
        assert!(arch_snap(&d, Vec2::new(9.0, 5.0), 0.5, mode::NEA).is_none());
        // With no level shown, the same point snaps again (as before the filter).
        d.arch.plan_level = None;
        let hit = arch_snap(&d, Vec2::new(10.0, 5.1), 0.1, mode::END).unwrap();
        assert_eq!(hit.name, "opening edge");
        assert!((hit.point - Vec2::new(10.0, 5.1)).len() < 0.01);
    }

    /// An opening on a wall that spans the shown level (base 0, top 1) still
    /// snaps when level 1 is shown, and drops out when a level the wall does
    /// not span is shown.
    #[test]
    fn arch_snap_opening_on_multilevel_shown_wall() {
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(Level { index: 0, name: "L0".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 1, name: "L1".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 2, name: "L2".into(), elevation: 5.4, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.walls.push(cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(16.0, 5.0),
            thickness: 0.2,
            base_level: 0,
            top_level: Some(1),
            ..Default::default()
        });
        d.arch.openings.push(Opening {
            id: cadcraft_arch::ArchId(100),
            host: cadcraft_arch::ArchId(1),
            offset: 2.0,
            width: 1.0,
            ..Default::default()
        });
        d.arch.plan_level = Some(1);
        let hit = arch_snap(&d, Vec2::new(10.0, 5.1), 0.1, mode::END).unwrap();
        assert_eq!(hit.name, "opening edge");
        d.arch.plan_level = Some(2);
        assert!(arch_snap(&d, Vec2::new(10.0, 5.1), 0.1, mode::END).is_none());
        assert!(arch_snap(&d, Vec2::new(8.0, 5.1), 0.1, mode::END).is_none());
    }

    /// An opening at offset 0: its left edge coincides with the wall start
    /// endpoint, so a snap at that point returns "wall end" (priority 0),
    /// not "opening edge" (priority 2). The opening edge is still a valid
    /// candidate but the higher-priority wall end wins.
    #[test]
    fn arch_snap_opening_at_wall_start_coincides_with_wall_end() {
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(Level { index: 0, name: "L0".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.walls.push(cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(16.0, 5.0),
            thickness: 0.2,
            base_level: 0,
            ..Default::default()
        });
        d.arch.openings.push(Opening {
            id: cadcraft_arch::ArchId(100),
            host: cadcraft_arch::ArchId(1),
            offset: 0.0,
            width: 1.0,
            ..Default::default()
        });
        d.arch.plan_level = Some(0);
        // The wall start top-face endpoint (8.0, 5.1) is both a wall end and
        // the left opening edge; the wall end (priority 0) must win.
        let hit = arch_snap(&d, Vec2::new(8.0, 5.1), 0.1, mode::END).unwrap();
        assert_eq!(hit.name, "wall end");
        assert!((hit.point - Vec2::new(8.0, 5.1)).len() < 0.01);
    }

    /// With the shown level being a level that no wall spans, arch_snap returns
    /// None even though openings exist on other levels. Fail-closed behaviour.
    #[test]
    fn arch_snap_no_walls_on_shown_level_returns_none() {
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(Level { index: 0, name: "L0".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 1, name: "L1".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        // All walls are on level 0.
        d.arch.walls.push(cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(16.0, 5.0),
            thickness: 0.2,
            base_level: 0,
            ..Default::default()
        });
        d.arch.openings.push(Opening {
            id: cadcraft_arch::ArchId(100),
            host: cadcraft_arch::ArchId(1),
            offset: 2.0,
            width: 1.0,
            ..Default::default()
        });
        // Show level 1: no wall spans it.
        d.arch.plan_level = Some(1);
        assert!(arch_snap(&d, Vec2::new(10.0, 5.1), 0.1, mode::END).is_none());
        assert!(arch_snap(&d, Vec2::new(10.0, 5.0), 0.5, mode::NEA).is_none());
        assert!(arch_snap(&d, Vec2::new(12.0, 5.1), 0.1, mode::MID).is_none());
    }
        let mut d = Drawing::new_imperial();
        d.arch.levels.push(Level { index: 0, name: "Lower".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.levels.push(Level { index: 2, name: "Roof".into(), elevation: 5.4, ceiling_height: 2.4, structure: 0.3, ..Default::default() });
        d.arch.walls.push(cadcraft_doc::Wall {
            id: cadcraft_arch::ArchId(1),
            start: Vec2::new(8.0, 5.0),
            end: Vec2::new(16.0, 5.0),
            thickness: 0.2,
            base_level: 0,
            top_level: Some(1),
            ..Default::default()
        });
        d.arch.openings.push(Opening {
            id: cadcraft_arch::ArchId(100),
            host: cadcraft_arch::ArchId(1),
            offset: 2.0,
            width: 1.0,
            ..Default::default()
        });

        // Level 1 shown (the wall's top level): the opening edge at (10.0, 5.1) snaps.
        d.arch.plan_level = Some(1);
        let hit = arch_snap(&d, Vec2::new(10.0, 5.1), 0.1, mode::END).unwrap();
        assert_eq!(hit.name, "opening edge");
        // Level 2 shown (not spanned): nothing snaps.
        d.arch.plan_level = Some(2);
        assert!(arch_snap(&d, Vec2::new(10.0, 5.1), 0.1, mode::END).is_none());
        assert!(arch_snap(&d, Vec2::new(8.0, 5.1), 0.1, mode::END).is_none());
    }
}
