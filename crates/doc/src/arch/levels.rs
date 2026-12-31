//! Everything in an [`ArchModel`] that names a level, and keeping it right when one is put in or
//! taken out.

use super::{ArchId, ArchModel, Camera3d, CameraKind, LevelKind, SheetSource};
use cadcraft_geom::{Vec2, point_in_polygon};

/// What [`ArchModel::remove_level`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoneWithLevel {
    /// How many objects went with the level.
    pub objects: usize,
    /// How far the levels above came down (m).
    pub lowered: f64,
}

impl ArchModel {
    /// Call `f` with every reference to a level but the levels' own `index`.
    fn each_level_ref(&mut self, f: &mut impl FnMut(&mut u32)) {
        for w in &mut self.walls {
            f(&mut w.base_level);
            w.top_level.iter_mut().for_each(&mut *f);
        }
        for st in &mut self.stairs {
            f(&mut st.from_level);
            f(&mut st.to_level);
        }
        self.rooms.iter_mut().for_each(|x| f(&mut x.level));
        self.roofs.iter_mut().chain(&mut self.covered_roofs).for_each(|x| f(&mut x.level));
        self.railings.iter_mut().for_each(|x| f(&mut x.level));
        self.auto_dims.iter_mut().for_each(|x| f(&mut x.level));
        self.lights.iter_mut().for_each(|x| f(&mut x.level));
        self.electrical.iter_mut().for_each(|x| f(&mut x.level));
        self.cabinets.iter_mut().for_each(|x| f(&mut x.level));
        self.fixtures.iter_mut().for_each(|x| f(&mut x.level));
        self.furnishings.iter_mut().for_each(|x| f(&mut x.level));
        self.trays.iter_mut().for_each(|x| f(&mut x.level));
        self.soffits.iter_mut().for_each(|x| f(&mut x.level));
        self.foundations.iter_mut().for_each(|x| f(&mut x.level));
        self.posts.iter_mut().for_each(|x| f(&mut x.level));
        self.beams.iter_mut().for_each(|x| f(&mut x.level));
        self.dormers.iter_mut().for_each(|x| f(&mut x.level));
        self.countertops.iter_mut().for_each(|x| f(&mut x.level));
        self.backsplashes.iter_mut().for_each(|x| f(&mut x.level));
        self.molding_lines.iter_mut().for_each(|x| f(&mut x.level));
        for c in &mut self.cameras {
            c.level.iter_mut().for_each(&mut *f);
            c.saved.iter_mut().filter_map(|s| s.level.as_mut()).for_each(&mut *f);
        }
        self.views.iter_mut().filter_map(|x| x.level.as_mut()).for_each(&mut *f);
        self.schedules.iter_mut().filter_map(|x| x.level.as_mut()).for_each(&mut *f);
        self.plan_level.iter_mut().for_each(&mut *f);
        for v in &mut self.plan_views {
            v.level.iter_mut().for_each(&mut *f);
            v.reference.iter_mut().for_each(|r| f(&mut r.level));
        }
        for v in self.sheets.iter_mut().flat_map(|s| &mut s.views) {
            if let Some(c) = &mut v.taken {
                c.level.iter_mut().for_each(&mut *f);
                c.saved.iter_mut().filter_map(|s| s.level.as_mut()).for_each(&mut *f);
            }
            if let SheetSource::Plan { level: Some(level), .. } = &mut v.source {
                f(level);
            }
        }
    }

    /// Add one to every reference to a level whose index is `first` or higher: each level's own
    /// `index` and every object, view, sheet and camera that names a level. Call it before a new
    /// level is inserted at `first`, so everything stays on the level it was on.
    pub fn shift_level_refs_from(&mut self, first: u32) {
        let mut bump = |i: &mut u32| {
            if *i >= first {
                *i = i.saturating_add(1);
            }
        };
        self.levels.iter_mut().for_each(|l| bump(&mut l.index));
        self.each_level_ref(&mut bump);
    }

    /// Remove the level `index` and everything on it, with the stairs that reach or pass it, and
    /// renumber the levels after it. When a floor above the ground goes from under others they
    /// come down into its place, landings and cameras in their rooms included; a basement, a landing
    /// or one of two floors side by side leaves the others where they are. A wall that rises through
    /// the level from below loses that stretch, with the openings in it. The
    /// last level is replaced by an empty one. `None` when there is no such level.
    pub fn remove_level(&mut self, index: u32) -> Option<GoneWithLevel> {
        let level = self.level(index)?.clone();
        // Floors only: a landing part way up to the next floor is no floor to come down from.
        let floors = || self.levels.iter().filter(|l| l.index != index && l.kind == LevelKind::Floor).map(|l| l.elevation);
        let next = floors().filter(|z| *z > level.elevation + 1e-9).min_by(f64::total_cmp);
        let beside = floors().any(|z| (z - level.elevation).abs() <= 1e-9);
        let stacked = level.kind == LevelKind::Floor && level.elevation > -1e-9 && !beside;
        let lowered = next.filter(|_| stacked).map_or(0.0, |z| z - level.elevation);
        let had = self.object_count();
        self.move_cameras(index, level.elevation, lowered);

        self.shorten_walls(index, lowered);
        let elevation = |m: &Self, i: u32| m.level(i).map_or(f64::NAN, |l| l.elevation);
        let (reach, z) = (|s: &super::Stair| s.from_level == index || s.to_level == index, level.elevation);
        let passes = |s: &&super::Stair| reach(s) || (elevation(self, s.from_level) < z && elevation(self, s.to_level) > z);
        let stairs: Vec<ArchId> = self.stairs.iter().filter(passes).map(|s| s.id).collect();
        stairs.into_iter().for_each(|id| drop(self.remove_stair(id)));
        let rooms: Vec<ArchId> = self.rooms.iter().filter(|r| r.level == index).map(|r| r.id).collect();
        rooms.into_iter().for_each(|id| drop(self.remove_room(id)));
        let walls: Vec<ArchId> = self.walls.iter().filter(|w| w.base_level == index).map(|w| w.id).collect();
        self.remove_walls(&walls);
        let cabinets: Vec<ArchId> = self.cabinets.iter().filter(|c| c.level == index).map(|c| c.id).collect();
        cabinets.into_iter().for_each(|id| drop(self.remove_cabinet(id)));
        self.drop_loose_objects(index);

        self.levels.retain(|l| l.index != index);
        let mut above = Vec::new();
        for l in self.levels.iter_mut().filter(|l| l.elevation > z + 1e-9) {
            l.elevation -= lowered;
            above.push(l.index);
        }
        for r in self.roofs.iter_mut().filter(|r| above.contains(&r.level)) {
            r.planes.iter_mut().for_each(|p| p.eave_z -= lowered);
            for e in &mut r.edges {
                e.za -= lowered;
                e.zb -= lowered;
            }
        }
        let gone = GoneWithLevel { objects: had.saturating_sub(self.object_count()), lowered };
        let mut close = |i: &mut u32| {
            if *i > index || (*i == index && index > 0) {
                *i -= 1;
            }
        };
        self.levels.iter_mut().for_each(|l| close(&mut l.index));
        // Only the shown level can still name the one that went; the level below it is shown next.
        self.each_level_ref(&mut close);
        self.ensure_ground_level();
        Some(gone)
    }

    /// The objects a person can place.
    fn object_count(&self) -> usize {
        let built = self.walls.len() + self.openings.len() + self.rooms.len() + self.roofs.len() + self.stairs.len() + self.railings.len();
        let fitted = self.cabinets.len() + self.fixtures.len() + self.furnishings.len() + self.countertops.len() + self.backsplashes.len();
        let wired = self.lights.len() + self.electrical.len() + self.connections.len();
        let framed = self.trays.len() + self.soffits.len() + self.foundations.len() + self.posts.len() + self.beams.len() + self.dormers.len();
        built + fitted + wired + framed + self.molding_lines.len()
    }

    /// End the walls that rise from below through the level `index` as if it were not there and
    /// what is over it were `lowered`, with the openings above it lowered and those in it gone.
    fn shorten_walls(&mut self, index: u32, lowered: f64) {
        let Some(level) = self.level(index).cloned() else { return };
        let z = level.elevation;
        let end = z + lowered;
        let mut openings = std::mem::take(&mut self.openings);
        let mut walls = std::mem::take(&mut self.walls);
        let below = |base: f64| {
            let under = self.levels.iter().filter(|l| l.index != index && l.elevation < z && l.elevation >= base);
            under.max_by(|a, b| a.elevation.total_cmp(&b.elevation)).cloned()
        };
        for w in walls.iter_mut().filter(|w| w.base_level != index) {
            let (bottom, top) = (w.bottom_z(&self.levels), w.top_z(&self.levels));
            if bottom >= z || top <= z + 1e-9 {
                continue;
            }
            let new_top = match w.top_level.and_then(|t| self.level(t)) {
                Some(last) if last.index == index => {
                    let Some(now) = below(bottom) else { continue };
                    w.top_level = (now.index != w.base_level).then_some(now.index);
                    now.elevation + now.ceiling_height
                }
                // Up to the ceiling of a level that stays where it is.
                Some(last) if last.elevation < z => top,
                Some(_) => top - lowered,
                // A tall wall of its own height.
                None if lowered > 0.0 => {
                    if top >= end {
                        top - lowered
                    } else {
                        z
                    }
                }
                None => top,
            };
            if (new_top - top).abs() < 1e-9 {
                continue;
            }
            w.height = new_top - bottom;
            openings.retain_mut(|o| {
                let middle = bottom + o.sill + o.height / 2.0;
                if o.host == w.id && middle >= end {
                    o.sill -= lowered;
                }
                o.host != w.id || ((middle < z || middle >= end) && o.sill >= 0.0 && o.sill + o.height <= w.height + 1e-9)
            });
        }
        (self.walls, self.openings) = (walls, openings);
    }

    /// The level whose room the eye of a walk-in camera stands in.
    fn camera_level(&self, c: &Camera3d) -> Option<u32> {
        let (eye, z) = (c.eye.filter(|_| c.kind == CameraKind::Full)?, c.eye_height?);
        let under = self.levels.iter().filter(|l| l.elevation <= z + 1e-9).max_by(|a, b| a.elevation.total_cmp(&b.elevation))?;
        let at = Vec2::new(eye[0], eye[1]);
        self.rooms.iter().any(|r| r.level == under.index && point_in_polygon(&r.polygon, at)).then_some(under.index)
    }

    /// Drop the cameras standing in a room of the level `index`, and take those in rooms above it
    /// down by `lowered`. Cameras outside stay.
    fn move_cameras(&mut self, index: u32, z: f64, lowered: f64) {
        let floors: Vec<Option<u32>> = self.cameras.iter().map(|c| self.camera_level(c)).collect();
        // The cameras the images on sheets were taken with go along, so that their notes still find what they are about.
        let taken = self.sheets.iter().flat_map(|s| &s.views).filter_map(|v| v.taken.as_deref());
        let on: Vec<Option<u32>> = floors.iter().copied().chain(taken.map(|c| self.camera_level(c))).collect();
        let above: Vec<bool> = on.iter().map(|f| f.and_then(|f| self.level(f)).is_some_and(|l| l.elevation > z + 1e-9)).collect();
        let taken = self.sheets.iter_mut().flat_map(|s| &mut s.views).filter_map(|v| v.taken.as_deref_mut());
        for (c, _) in self.cameras.iter_mut().chain(taken).zip(&above).filter(|(_, up)| **up) {
            for c in [Some(&mut c.eye_height), c.saved.as_mut().map(|s| &mut s.eye_height)].into_iter().flatten().flatten() {
                *c -= lowered;
            }
            for t in [c.target.as_mut(), c.saved.as_mut().and_then(|s| s.target.as_mut())].into_iter().flatten() {
                t[2] -= lowered;
            }
        }
        let gone: Vec<String> = self.cameras.iter().zip(&floors).filter(|(_, f)| **f == Some(index)).map(|(c, _)| c.name.clone()).collect();
        gone.iter().for_each(|name| drop(self.remove_camera(name)));
    }

    /// Drop what stands on the level `index` and nothing else holds: all but walls, rooms, stairs
    /// and cabinets.
    fn drop_loose_objects(&mut self, index: u32) {
        let gone: Vec<ArchId> = self.electrical.iter().filter(|e| e.level == index).map(|e| e.id).collect();
        self.connections.retain(|c| !gone.contains(&c.from));
        self.electrical.retain(|e| e.level != index);
        let gone: Vec<ArchId> = self.lights.iter().filter(|l| l.level == index).map(|l| l.id).collect();
        self.lights.retain(|l| l.level != index);
        self.connections.retain_mut(|c| {
            c.to.retain(|l| !gone.contains(l));
            !c.to.is_empty()
        });
        self.roofs.retain(|x| x.level != index);
        self.covered_roofs.retain(|x| x.level != index);
        self.railings.retain(|x| x.level != index);
        self.fixtures.retain(|x| x.level != index);
        self.furnishings.retain(|x| x.level != index);
        self.trays.retain(|x| x.level != index);
        self.soffits.retain(|x| x.level != index);
        self.foundations.retain(|x| x.level != index);
        self.posts.retain(|x| x.level != index);
        self.beams.retain(|x| x.level != index);
        self.dormers.retain(|x| x.level != index);
        self.countertops.retain(|x| x.level != index);
        self.backsplashes.retain(|x| x.level != index);
        self.molding_lines.retain(|x| x.level != index);
        self.auto_dims.retain(|x| x.level != index);
        self.schedules.retain(|x| x.level != Some(index));
        self.views.retain(|x| x.level != Some(index));
        // A legend of a plan that goes has nothing left to list.
        let plans: Vec<String> = self.plan_views.iter().filter(|x| x.level == Some(index)).map(|x| x.name.trim().to_lowercase()).collect();
        self.schedules.retain(|x| x.view.as_ref().is_none_or(|v| !plans.contains(&v.trim().to_lowercase())));
        self.plan_views.retain(|x| x.level != Some(index));
        let cameras: Vec<String> = self.cameras.iter().filter(|c| c.level == Some(index)).map(|c| c.name.clone()).collect();
        cameras.iter().for_each(|name| drop(self.remove_camera(name)));
        for v in &mut self.plan_views {
            v.reference = v.reference.take().filter(|r| r.level != index);
        }
        for v in self.sheets.iter_mut().flat_map(|s| &mut s.views) {
            if let SheetSource::Plan { level, .. } = &mut v.source {
                *level = level.filter(|l| *l != index);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Level, Sheet, SheetView};
    use super::*;

    #[test]
    fn a_plan_on_a_sheet_follows_its_level_when_levels_come_and_go() {
        let mut m = ArchModel::default();
        m.levels = (0..2).map(|i| Level { index: i, name: format!("L{i}"), elevation: 2.7 * f64::from(i), ..Default::default() }).collect();
        let source = SheetSource::Plan { view: "Floor".into(), level: Some(1) };
        let view = SheetView { number: 1, source, ..Default::default() };
        m.sheets.push(Sheet { views: vec![view], ..Default::default() });
        let level = |m: &ArchModel| match &m.sheets[0].views[0].source {
            SheetSource::Plan { level, .. } => *level,
            _ => None,
        };
        m.shift_level_refs_from(0);
        m.levels.insert(0, Level { elevation: -2.7, name: "Basement".into(), ..Default::default() });
        assert_eq!(level(&m), Some(2));
        assert_eq!(m.remove_level(0), Some(GoneWithLevel::default()));
        assert_eq!(level(&m), Some(1));
        assert!(m.remove_level(1).is_some());
        assert_eq!((level(&m), m.levels.len()), (None, 1));
        assert_eq!(m.remove_level(7), None);
    }
}
