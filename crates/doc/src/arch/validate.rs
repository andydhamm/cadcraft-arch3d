//! Checking a whole [`ArchModel`], and repairing what can be repaired.

use super::{
    ArchModel, CeilingBeams, Look, MAX_CABINETS, MAX_CAMERAS, MAX_FIXTURES, MAX_OPENINGS, MAX_RAILINGS, MAX_ROOF_EDGES, MAX_ROOF_PLANES, MAX_ROOFS,
    MAX_ROOMS, MAX_SCHEDULES, MAX_SHEETS, MAX_STAIRS, MAX_SUN_ANGLES, MAX_VIEW_NOTES, MAX_VIEWS, MAX_WALLS, MIN_OPENING_WIDTH, MIN_WALL_LENGTH,
    MIN_WALL_THICKNESS, Opening, OpeningTrim, RailingHost, RoomType, Wainscot, WallTrim, is_builtin_wall_type, repair_plan_views, validate_note,
    validate_schedule, validate_sheet,
};

/// The values met more than once, each once, in the order of their second appearance.
fn repeated<T: Copy + Eq + std::hash::Hash>(values: impl Iterator<Item = T>) -> Vec<T> {
    let mut seen = std::collections::HashSet::new();
    let mut dupes = Vec::new();
    for value in values {
        if !seen.insert(value) && !dupes.contains(&value) {
            dupes.push(value);
        }
    }
    dupes
}

impl ArchModel {
    /// A message when `counter` is at or below the largest id already in use, or
    /// `None` when nothing is in use or the in-use ids are at [`u32::MAX`].
    fn stale_next_id(&self, counter_name: &str, counter: u32, max_in_use: Option<u32>) -> Option<String> {
        let max = max_in_use?;
        if max == u32::MAX || counter > max {
            return None;
        }
        Some(format!("{}: next id {} is not above the largest id in use {}", counter_name, counter, max))
    }

    /// Validate the model, returning a list of human-readable error messages.
    ///
    /// Checks:
    /// - Wall count does not exceed [`MAX_WALLS`].
    /// - Per-wall: finite endpoints, thickness above minimum, non-zero length,
    ///   a finite height above zero, a known wall type, and a known level.
    /// - Per-kind id caps and no duplicate ids per kind.
    /// - Each `next_*_id` counter is above the largest id already in use for
    ///   its kind (skipped when the in-use ids reach [`u32::MAX`]).
    pub fn validate(&mut self) -> Vec<String> {
        let mut messages = Vec::new();
        self.repair_statuses(&mut messages);
        if self.statuses.is_empty() && self.as_built.take().is_some() {
            messages.push("as_built dropped: no remodel marks".into());
        }
        messages.extend(self.validate_framing());
        self.repair_trim(&mut messages);
        self.repair_look(&mut messages);
        self.repair_roof_curves(&mut messages);
        self.repair_wall_types(&mut messages);
        self.check_walls(&mut messages);
        self.repair_joined_doors(&mut messages);
        self.check_openings(&mut messages);
        self.repair_corners(&mut messages);
        self.repair_floor_heights(&mut messages);
        self.check_rooms(&mut messages);
        self.check_roofs(&mut messages);
        if let Some(kept) = &self.as_built {
            self.check_room_list(&kept.rooms, "as_built", &mut messages);
            self.check_roof_list(&kept.roofs, &kept.covered_roofs, "as_built", &mut messages);
        }
        self.check_dormers(&mut messages);
        self.check_stairs(&mut messages);
        self.check_railings(&mut messages);
        self.check_cameras(&mut messages);
        self.check_counters(&mut messages);
        self.repair_views(&mut messages);
        self.repair_schedules(&mut messages);
        self.repair_sheets(&mut messages);
        messages.extend(repair_plan_views(self));
        messages
    }

    /// Trim, panelling and ceiling beams with unusable numbers, dropped from the object they are on.
    fn repair_trim(&mut self, messages: &mut Vec<String>) {
        if let Some(Err(e)) = self.frame.as_ref().map(super::FrameSettings::check) {
            self.frame = None;
            messages.push(format!("framing settings dropped: {e}"));
        }
        let mut drop = |label: String, what: &str, e: String| messages.push(format!("{label}: {what} dropped: {e}"));
        for w in &mut self.walls {
            if let Some(Err(e)) = w.trim.as_ref().map(WallTrim::check) {
                w.trim = None;
                drop(super::wall_label(w.id), "trim", e);
            }
            if let Some(Err(e)) = w.cast.as_ref().map(super::CastFace::check) {
                w.cast = None;
                drop(super::wall_label(w.id), "concrete face", e);
            }
            if let Some(Err(e)) = w.framing.as_ref().map(|f| f.check()) {
                w.framing = None;
                drop(super::wall_label(w.id), "framing", e);
            }
        }
        for o in &mut self.openings {
            if let Some(Err(e)) = o.trim.as_ref().map(OpeningTrim::check) {
                o.trim = None;
                drop(super::opening_label(o.id), "trim", e);
            }
            // Shutters only belong on a window or a door; an unusable pair goes with a message.
            if let Some(Err(e)) = o.shutters.as_ref().map(super::Shutters::check) {
                o.shutters = None;
                drop(super::opening_label(o.id), "shutters", e);
            } else if o.shutters.is_some() && !matches!(o.kind, super::OpeningKind::Window | super::OpeningKind::Door) {
                o.shutters = None;
                drop(super::opening_label(o.id), "shutters", "shutters belong to a window or an outside door".to_string());
            }
            if let Some(Err(e)) = o.window_box.as_ref().map(super::WindowBox::check) {
                o.window_box = None;
                drop(super::opening_label(o.id), "windowBox", e);
            } else if o.window_box.is_some() && o.kind != super::OpeningKind::Window {
                o.window_box = None;
                drop(super::opening_label(o.id), "windowBox", "a window box belongs to a window".to_string());
            }
            if let Some(Err(e)) = o.framing.as_ref().map(|f| f.check()) {
                o.framing = None;
                drop(super::opening_label(o.id), "framing", e);
            }
        }
        for r in &mut self.rooms {
            if let Some(Err(e)) = r.wainscot.as_ref().map(Wainscot::check) {
                r.wainscot = None;
                drop(super::room_label(r.id), "wainscot", e);
            }
            if let Some(Err(e)) = r.ceiling_beams.as_ref().map(CeilingBeams::check) {
                r.ceiling_beams = None;
                drop(super::room_label(r.id), "ceiling beams", e);
            }
            if let Some(Err(e)) = r.framing.as_ref().map(|f| f.check()) {
                r.framing = None;
                drop(super::room_label(r.id), "framing", e);
            }
        }
        for r in &mut self.roofs {
            if let Some(Err(e)) = r.framing.as_ref().map(|f| f.check()) {
                r.framing = None;
                drop(super::roof_label(r.id), "framing", e);
            }
        }
        if let Some(kept) = &mut self.as_built {
            for r in kept.roofs.iter_mut().chain(&mut kept.covered_roofs) {
                if let Some(Err(e)) = r.framing.as_ref().map(|f| f.check()) {
                    r.framing = None;
                    drop(super::roof_label(r.id), "framing", e);
                }
            }
        }
    }

    /// The render look (reset when invalid) and the sun angles (invalid, repeated and extra ones dropped).
    fn repair_look(&mut self, messages: &mut Vec<String>) {
        if let Err(e) = self.look.validate() {
            messages.push(format!("render look reset: {e}"));
            self.look = Look::default();
        }
        self.look.backdrop = None;
        let before = self.sun_angles.len();
        let mut seen_angles = std::collections::HashSet::new();
        self.sun_angles.retain(|a| a.validate().is_ok() && seen_angles.insert(a.name.clone()));
        self.sun_angles.truncate(MAX_SUN_ANGLES);
        if self.sun_angles.len() != before {
            messages.push(format!("{} invalid or extra sun angle(s) dropped", before - self.sun_angles.len()));
        }
    }

    /// The types that rule their walls, and that the walls are as their types say. A type that can't be is one like any
    /// other: its walls keep what they have.
    fn repair_wall_types(&mut self, messages: &mut Vec<String>) {
        if !self.has_ruling_types() {
            return;
        }
        // A second time for the types over one that turned out wrong.
        for _ in 0..2 {
            let mut seen = std::collections::HashSet::new();
            let mut ruling = 0;
            for i in 0..self.types.len() {
                let Some(t) = self.types.get(i) else { continue };
                let again = !seen.insert(t.name.trim().to_lowercase());
                if !t.rules {
                    continue;
                }
                ruling += 1;
                let wrong = match () {
                    () if again => Err("there is another type of that name".to_string()),
                    () if ruling > super::MAX_WALL_TYPES => Err(format!("there are more than {} types with layers", super::MAX_WALL_TYPES)),
                    () if super::is_glass_type(&t.name) => Err("glass has no layers".to_string()),
                    () => self.check_type(t),
                };
                if let Err(why) = wrong
                    && let Some(t) = self.types.get_mut(i)
                {
                    messages.push(format!("wall type `{}`: {why}; its walls keep their own thickness", t.name));
                    (t.rules, t.below) = (false, None);
                }
            }
        }
        let mut walls = std::mem::take(&mut self.walls);
        for w in &mut walls {
            let mut as_typed = w.clone();
            self.follow_type(&mut as_typed);
            // What is below its type would end over the wall: then it has none.
            let over = as_typed.split.as_ref().is_some_and(|s| s.height + super::MIN_PONY > as_typed.height + 1e-9);
            if let Some(t) = self.wall_ruler(&as_typed).filter(|t| over && t.below.is_some()) {
                (as_typed.split, as_typed.thickness) = (None, t.total());
                as_typed.layers = t.layers.iter().map(|l| (l.label().to_string(), l.thickness)).collect();
            }
            if (as_typed.thickness - w.thickness).abs() > 1e-9 || as_typed.split != w.split || as_typed.layers != w.layers {
                messages.push(format!("{}: made as thick as its type `{}`", w.id, w.wall_type));
                *w = as_typed;
            }
        }
        self.walls = walls;
    }

    /// The walls' count, values and ids.
    fn check_walls(&self, messages: &mut Vec<String>) {
        if self.walls.len() > MAX_WALLS {
            messages.push(format!("model has {} walls, max {MAX_WALLS}", self.walls.len()));
        }

        for w in &self.walls {
            let id = format!("{}", w.id);

            if !w.start.is_finite() || !w.end.is_finite() {
                messages.push(format!("{}: non-finite endpoints", id));
                continue;
            }

            if !w.thickness.is_finite() || !(w.thickness > MIN_WALL_THICKNESS) {
                messages.push(format!("{}: thickness {} below minimum {}", id, w.thickness, MIN_WALL_THICKNESS));
            }

            let length = w.start.dist(w.end);
            if !(length > MIN_WALL_LENGTH) {
                messages.push(format!("{}: zero or near-zero length", id));
            }

            if !w.height.is_finite() || w.height.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                messages.push(format!("{}: invalid height {} (must be finite and > 0)", id, w.height));
            }

            if !w.wall_type.is_empty() && !is_builtin_wall_type(&w.wall_type) && self.wall_type(&w.wall_type).is_none() {
                messages.push(format!("{}: unknown wall type `{}`", id, w.wall_type));
            }

            if self.level(w.base_level).is_none() {
                messages.push(format!("{}: unknown level {}", id, w.base_level));
            }
        }

        // Duplicate ids, one message each, in first-appearance order (walk the
        // walls twice: mark ids seen twice, then emit in wall order).
        let mut seen = std::collections::HashSet::new();
        let mut dupes = std::collections::HashSet::new();
        for w in &self.walls {
            if !seen.insert(w.id) {
                dupes.insert(w.id);
            }
        }
        for w in &self.walls {
            if dupes.remove(&w.id) {
                messages.push(format!("duplicate wall id {}", w.id));
            }
        }
    }

    /// A joined door whose parts are not doors, or whose numbers are not right, is taken apart: the
    /// opening keeps itself and forgets the two it was made of.
    fn repair_joined_doors(&mut self, messages: &mut Vec<String>) {
        let is_door = |o: &Opening| matches!(o.kind, super::OpeningKind::Door);
        let sound = |o: &Opening| {
            is_door(o) && o.width.is_finite() && o.width > 0.0 && o.height.is_finite() && o.height > 0.0 && o.offset.is_finite() && o.joined.is_none()
        };
        for o in &mut self.openings {
            if o.joined.is_none() {
                continue;
            }
            if o.joined.as_ref().is_some_and(|j| sound(&j.doors[0]) && sound(&j.doors[1])) {
                continue;
            }
            messages.push(format!("{}: its joined doors are not sound, taken apart", o.id));
            o.joined = None;
        }
    }

    /// The openings' count, values, hosts and ids.
    fn check_openings(&self, messages: &mut Vec<String>) {
        if self.openings.len() > MAX_OPENINGS {
            messages.push(format!("model has {} openings, max {MAX_OPENINGS}", self.openings.len()));
        }

        for o in &self.openings {
            let id = format!("{}", o.id);

            if !o.offset.is_finite()
                || !o.width.is_finite()
                || !o.height.is_finite()
                || !o.sill.is_finite()
                || !o.recess.is_finite()
                || !o.frame_width.is_finite()
                || !o.frame_depth.is_finite()
                || !o.casing_width.is_finite()
                || !o.casing_depth.is_finite()
                || !o.sill_depth.is_finite()
                || !o.rough_width.is_finite()
                || !o.rough_height.is_finite()
                || !o.swing_angle.is_finite()
                || !o.percent_open.is_finite()
            {
                messages.push(format!("{}: non-finite numeric value", id));
                continue;
            }

            if !(o.width >= MIN_OPENING_WIDTH) {
                messages.push(format!("{}: width {} below minimum {}", id, o.width, MIN_OPENING_WIDTH));
            }

            if o.sill < 0.0 {
                messages.push(format!("{}: negative sill {}", id, o.sill));
            }

            if let Some(host) = self.wall(o.host) {
                if o.sill + o.height > host.height {
                    messages.push(format!("{}: sill+height {} exceeds wall height {}", id, o.sill + o.height, host.height));
                }
            } else {
                messages.push(format!("{}: unknown host wall {}", id, o.host));
                continue;
            }

            if o.rough_width < o.width {
                messages.push(format!("{}: rough width {} below finished width {}", id, o.rough_width, o.width));
            }

            if o.rough_height < o.height {
                messages.push(format!("{}: rough height {} below finished height {}", id, o.rough_height, o.height));
            }
        }

        for id in repeated(self.openings.iter().map(|x| x.id)) {
            messages.push(format!("duplicate opening id {}", id));
        }
    }

    /// Drop a corner link that is not answered by the other window, or whose walls no longer
    /// meet at the named end: a window left at a corner it does not have is pulled back to the
    /// least distance from its wall's end, as when its partner is deleted.
    fn repair_corners(&mut self, messages: &mut Vec<String>) {
        use super::{ArchId, WallEnd};
        let answered = |o: &super::Opening, other: &super::Opening| -> bool {
            let (Some(c), Some(d)) = (&o.corner, &other.corner) else { return false };
            if d.other != o.id || (c.post - d.post).abs() > 1e-9 {
                return false;
            }
            let (Some(w), Some(w2)) = (self.wall(o.host), self.wall(other.host)) else { return false };
            let at = |w: &super::Wall, end: WallEnd| if end == WallEnd::Start { w.start } else { w.end };
            at(w, c.end).dist(at(w2, d.end)) <= 1e-6
        };
        let mut drop: Vec<(ArchId, WallEnd)> = Vec::new();
        for o in &self.openings {
            let Some(c) = &o.corner else { continue };
            let ok = self.openings.iter().find(|x| x.id == c.other).is_some_and(|other| answered(o, other));
            if !ok {
                messages.push(format!("{}: corner window dropped: its partner does not answer it", o.id));
                drop.push((o.id, c.end));
            }
        }
        for (id, end) in drop {
            if let Some(o) = self.openings.iter_mut().find(|o| o.id == id) {
                o.corner = None;
            }
            self.pull_back(id, end);
        }
    }

    /// Drop a room's floor height that is no number, or at or above the room's ceiling: no such floor can be built.
    fn repair_floor_heights(&mut self, messages: &mut Vec<String>) {
        for i in 0..self.rooms.len() {
            let Some(r) = self.rooms.get(i) else { continue };
            let Some(h) = r.floor_height else { continue };
            let ceiling = r.ceiling_height.or_else(|| self.level(r.level).map(|l| l.ceiling_height)).filter(|c| c.is_finite() && *c > 0.0);
            if h.is_finite() && ceiling.is_none_or(|c| h < c) {
                continue;
            }
            messages.push(format!("{}: floor height {h} dropped (it is not below the ceiling)", r.id));
            if let Some(r) = self.rooms.get_mut(i) {
                r.floor_height = None;
            }
        }
    }

    /// The rooms' count, rings, areas, levels and ids.
    fn check_rooms(&self, messages: &mut Vec<String>) {
        self.check_room_list(&self.rooms, "", messages);
    }

    /// The rooms of one list (`""` for the live rooms, `"as_built"` for the kept ones): the same
    /// checks as the live list, with duplicates counted inside the list only, so a kept room may
    /// share an id with a live room.
    fn check_room_list(&self, rooms: &[super::Room], prefix: &str, messages: &mut Vec<String>) {
        let said = |id: super::ArchId, what: String| {
            if prefix.is_empty() { format!("{id}: {what}") } else { format!("{prefix} room {id}: {what}") }
        };
        if rooms.len() > MAX_ROOMS {
            messages.push(format!("{}model has {} rooms, max {MAX_ROOMS}", if prefix.is_empty() { "" } else { "as_built " }, rooms.len()));
        }

        for r in rooms {
            let id = r.id;
            if r.polygon.len() < 3 {
                messages.push(said(id, format!("outer polygon has {} vertices (<3)", r.polygon.len())));
            }
            for p in &r.polygon {
                if !p.is_finite() {
                    messages.push(said(id, "non-finite polygon point".into()));
                    break;
                }
            }
            for hole in &r.holes {
                if hole.len() < 3 {
                    messages.push(said(id, format!("hole has {} vertices (<3)", hole.len())));
                }
                for p in hole {
                    if !p.is_finite() {
                        messages.push(said(id, "non-finite hole point".into()));
                        break;
                    }
                }
            }
            if !r.interior_area.is_finite() || r.interior_area < 0.0 {
                messages.push(said(id, format!("invalid interior area {}", r.interior_area)));
            }
            if !r.standard_area.is_finite() || r.standard_area < 0.0 {
                messages.push(said(id, format!("invalid standard area {}", r.standard_area)));
            }
            if self.level(r.level).is_none() {
                messages.push(said(id, format!("unknown level {}", r.level)));
            }
        }

        for id in repeated(rooms.iter().map(|x| x.id)) {
            messages.push(if prefix.is_empty() { format!("duplicate room id {id}") } else { format!("as_built: duplicate room id {id}") });
        }
    }

    /// The roofs' count, values, planes, edges and ids.
    fn check_roofs(&self, messages: &mut Vec<String>) {
        self.check_roof_list(&self.roofs, &self.covered_roofs, "", messages);
    }

    /// The roofs of one pair of lists, as [`check_room_list`](Self::check_room_list) does for rooms.
    fn check_roof_list(&self, roofs: &[super::Roof], covered: &[super::Roof], prefix: &str, messages: &mut Vec<String>) {
        let said = |id: super::ArchId, what: String| {
            if prefix.is_empty() { format!("{id}: {what}") } else { format!("{prefix} roof {id}: {what}") }
        };
        if roofs.len().max(covered.len()) > MAX_ROOFS {
            messages.push(format!("{}model has {} roofs, max {MAX_ROOFS}", if prefix.is_empty() { "" } else { "as_built " }, roofs.len()));
        }

        for r in roofs {
            if !r.pitch_rise.is_finite() || !r.pitch_run.is_finite() || !r.overhang.is_finite() || !r.thickness.is_finite() {
                messages.push(said(r.id, "non-finite numeric value".into()));
                continue;
            }

            if r.pitch_run <= 0.0 {
                messages.push(said(r.id, format!("pitch run {} must be positive", r.pitch_run)));
            }

            if let Err(e) = r.shape.check().and_then(|()| r.trim.check()) {
                messages.push(said(r.id, e.to_string()));
            }

            if r.planes.len() > MAX_ROOF_PLANES {
                messages.push(said(r.id, format!("{} planes, max {MAX_ROOF_PLANES}", r.planes.len())));
            }

            if r.edges.len() > MAX_ROOF_EDGES {
                messages.push(said(r.id, format!("{} edges, max {MAX_ROOF_EDGES}", r.edges.len())));
            }

            for (i, p) in r.planes.iter().enumerate() {
                if !p.slope.is_finite() || !p.projected_area.is_finite() || !p.thickness.is_finite() || !p.overhang.is_finite() {
                    messages.push(said(r.id, format!("plane {i} has non-finite value")));
                }
            }

            for (i, e) in r.edges.iter().enumerate() {
                if !e.a.is_finite() || !e.b.is_finite() || !e.za.is_finite() || !e.zb.is_finite() {
                    messages.push(said(r.id, format!("edge {i} has non-finite value")));
                }
            }
        }

        for id in repeated(roofs.iter().chain(covered).map(|x| x.id)) {
            messages.push(if prefix.is_empty() { format!("duplicate roof id {id}") } else { format!("as_built: duplicate roof id {id}") });
        }
    }

    /// A plane with a curve that cannot be used, or one with too many points, goes on straight.
    fn repair_roof_curves(&mut self, messages: &mut Vec<String>) {
        for r in &mut self.roofs {
            for (i, p) in r.planes.iter_mut().enumerate() {
                if p.profile.as_ref().is_some_and(|f| !f.is_valid()) {
                    messages.push(format!("roof {}: plane {} had an unusable profile, taken off", r.id, i));
                    p.profile = None;
                }
            }
        }
        if let Some(kept) = &mut self.as_built {
            for r in kept.roofs.iter_mut().chain(&mut kept.covered_roofs) {
                for (i, p) in r.planes.iter_mut().enumerate() {
                    if p.profile.as_ref().is_some_and(|f| !f.is_valid()) {
                        messages.push(format!("as_built roof {}: plane {} had an unusable profile, taken off", r.id, i));
                        p.profile = None;
                    }
                }
            }
        }
    }

    /// The stairs' count, values, levels, wells and ids.
    fn check_stairs(&self, messages: &mut Vec<String>) {
        if self.stairs.len() > MAX_STAIRS {
            messages.push(format!("model has {} stairs, max {MAX_STAIRS}", self.stairs.len()));
        }

        for s in &self.stairs {
            let id = format!("{}", s.id);
            if !s.start.is_finite()
                || !s.direction.is_finite()
                || !s.width.is_finite()
                || !s.rise.is_finite()
                || !s.riser_height.is_finite()
                || !s.tread_depth.is_finite()
                || !s.run.is_finite()
                || !s.landing_depth.is_finite()
            {
                messages.push(format!("{}: non-finite numeric value", id));
            }
            if s.width <= 0.0 {
                messages.push(format!("{}: width {} must be positive", id, s.width));
            }
            if s.risers == 0 {
                messages.push(format!("{}: risers must be > 0", id));
            }
            if s.riser_height <= 0.0 {
                messages.push(format!("{}: riser height {} must be positive", id, s.riser_height));
            }
            if s.tread_depth <= 0.0 {
                messages.push(format!("{}: tread depth {} must be positive", id, s.tread_depth));
            }
            if self.level(s.from_level).is_none() {
                messages.push(format!("{}: unknown from_level {}", id, s.from_level));
            }
            if self.level(s.to_level).is_none() {
                messages.push(format!("{}: unknown to_level {}", id, s.to_level));
            }
            for p in &s.well {
                if !p.is_finite() {
                    messages.push(format!("{}: non-finite well point", id));
                    break;
                }
            }
            if !s.well.is_empty() && s.well.len() < 3 {
                messages.push(format!("{}: well has {} vertices (<3)", id, s.well.len()));
            }
            if let Some(room_id) = s.well_room {
                if self.room(room_id).is_none() {
                    messages.push(format!("{}: unknown well_room {}", id, room_id));
                }
            }
        }

        for id in repeated(self.stairs.iter().map(|x| x.id)) {
            messages.push(format!("duplicate stair id {}", id));
        }
    }

    /// The railings' count, values, paths, hosts and ids.
    fn check_railings(&self, messages: &mut Vec<String>) {
        if self.railings.len() > MAX_RAILINGS {
            messages.push(format!("model has {} railings, max {MAX_RAILINGS}", self.railings.len()));
        }

        for r in &self.railings {
            let id = format!("{}", r.id);
            if !r.height.is_finite() || !r.thickness.is_finite() || !r.baluster_gap.is_finite() || !r.post_spacing.is_finite() {
                messages.push(format!("{}: non-finite numeric value", id));
            }
            if r.height <= 0.0 {
                messages.push(format!("{}: height {} must be positive", id, r.height));
            }
            if self.level(r.level).is_none() {
                messages.push(format!("{}: unknown level {}", id, r.level));
            }
            for p in &r.path {
                if !p.is_finite() {
                    messages.push(format!("{}: non-finite path point", id));
                    break;
                }
            }
            if !r.path.is_empty() && r.path.len() < 2 {
                messages.push(format!("{}: path has {} vertices (<2)", id, r.path.len()));
            }
            if r.thickness <= 0.0 {
                messages.push(format!("{}: thickness {} must be positive", id, r.thickness));
            }
            if r.post_spacing <= 0.0 {
                messages.push(format!("{}: post spacing {} must be positive", id, r.post_spacing));
            }
            if let Some(host_id) = r.follows {
                if r.host == RailingHost::Deck {
                    if !self.room(host_id).is_some_and(|rm| rm.room_type == RoomType::Deck) {
                        messages.push(format!("{}: unknown follows deck {}", id, host_id));
                    }
                } else if self.stair(host_id).is_none() {
                    messages.push(format!("{}: unknown follows stair {}", id, host_id));
                }
            }
        }

        for id in repeated(self.railings.iter().map(|x| x.id)) {
            messages.push(format!("duplicate railing id {}", id));
        }
    }

    /// The saved cameras' count, names and values.
    fn check_cameras(&self, messages: &mut Vec<String>) {
        // Deserialization bypasses set_camera(), so apply the same checks here.
        if self.cameras.len() > MAX_CAMERAS {
            messages.push(format!("model has {} cameras, max {MAX_CAMERAS}", self.cameras.len()));
        }

        for c in &self.cameras {
            if c.name.trim().is_empty() {
                messages.push(format!("camera `{}`: empty name", c.name));
            }
            if !Self::camera_is_finite(c) {
                messages.push(format!("camera `{}`: non-finite numeric value", c.name));
            }
        }
        for name in repeated(self.cameras.iter().map(|c| c.name.as_str())) {
            messages.push(format!("duplicate camera name `{name}`"));
        }
    }

    /// The next-id counters, and the cabinets' and fixtures' counts.
    fn check_counters(&self, messages: &mut Vec<String>) {
        // Stale id counters: the next id to assign must be above every id in use.
        messages.extend(
            [
                self.stale_next_id("next_id", self.next_id, self.walls.iter().map(|x| x.id.0).max()),
                self.stale_next_id("next_opening_id", self.next_opening_id, self.openings.iter().map(|x| x.id.0).max()),
                self.stale_next_id("next_room_id", self.next_room_id, self.rooms.iter().map(|x| x.id.0).max()),
                self.stale_next_id("next_roof_id", self.next_roof_id, self.roofs.iter().chain(&self.covered_roofs).map(|x| x.id.0).max()),
                self.stale_next_id("next_dormer_id", self.next_dormer_id, self.dormers.iter().map(|x| x.id.0).max()),
                self.stale_next_id("next_stair_id", self.next_stair_id, self.stairs.iter().map(|x| x.id.0).max()),
                self.stale_next_id("next_railing_id", self.next_railing_id, self.railings.iter().map(|x| x.id.0).max()),
                self.stale_next_id("next_view_id", self.next_view_id, self.views.iter().map(|x| x.id.0).max()),
            ]
            .into_iter()
            .flatten(),
        );
        if self.cabinets.len() > MAX_CABINETS {
            messages.push(format!("model has {} cabinets, max {MAX_CABINETS}", self.cabinets.len()));
        }
        if self.fixtures.len() > MAX_FIXTURES {
            messages.push(format!("model has {} fixtures, max {MAX_FIXTURES}", self.fixtures.len()));
        }
        messages.extend(
            [
                self.stale_next_id("next_cabinet_id", self.next_cabinet_id, self.cabinets.iter().map(|x| x.id.0).max()),
                self.stale_next_id("next_fixture_id", self.next_fixture_id, self.fixtures.iter().map(|x| x.id.0).max()),
            ]
            .into_iter()
            .flatten(),
        );
    }

    /// The views: invalid ones, invalid notes and what is past the caps are dropped.
    fn repair_views(&mut self, messages: &mut Vec<String>) {
        if self.views.len() > MAX_VIEWS {
            messages.push(format!("model has {} views, max {MAX_VIEWS}", self.views.len()));
            self.views.truncate(MAX_VIEWS);
        }
        let mut valid_views = Vec::new();
        for mut v in self.views.drain(..) {
            let notes_before = v.notes.len();
            v.notes.truncate(MAX_VIEW_NOTES);
            v.notes.retain(|n| validate_note(n).is_ok());
            if v.notes.len() != notes_before {
                messages.push(format!("view `{}`: {} invalid or extra note(s) dropped", v.name, notes_before - v.notes.len()));
            }
            if v.validate().is_ok() {
                valid_views.push(v);
            } else {
                messages.push(format!("view `{}`: invalid definition", v.name));
            }
        }
        self.views = valid_views;
    }

    /// `name`, or the first of `name 2`, `name 3` .. that no schedule has yet.
    pub fn free_schedule_name(&self, name: &str) -> String {
        let taken = |n: &str| self.schedules.iter().any(|s| s.name.trim().to_lowercase() == n.trim().to_lowercase());
        let mut free = name.to_string();
        let mut k = 2;
        while taken(&free) {
            free = format!("{name} {k}");
            k += 1;
        }
        free
    }

    /// The schedules: invalid and extra ones and those with an id that is taken are dropped; one with a name that is taken gets
    /// another (a program before phase 45 gave every list of a kind the same one).
    fn repair_schedules(&mut self, messages: &mut Vec<String>) {
        let level_count = self.levels.len();
        let before = self.schedules.len();
        let mut seen_ids = std::collections::BTreeSet::new();
        let mut seen_names = std::collections::BTreeSet::new();
        self.schedules.retain(|s| validate_schedule(s, level_count).is_ok() && seen_ids.insert(s.id));
        let again: Vec<usize> =
            (0..self.schedules.len()).filter(|i| self.schedules.get(*i).is_some_and(|s| !seen_names.insert(s.name.trim().to_lowercase()))).collect();
        for i in again {
            let Some(name) = self.schedules.get(i).map(|s| self.free_schedule_name(s.name.trim())) else { continue };
            if let Some(s) = self.schedules.get_mut(i) {
                messages.push(format!("a second schedule `{}` is now called `{name}`", s.name.trim()));
                s.name = name;
            }
        }
        self.schedules.truncate(MAX_SCHEDULES);
        if self.schedules.len() != before {
            messages.push(format!("{} invalid or repeated schedule(s) dropped", before - self.schedules.len()));
        }
        if let Some(msg) = self.stale_next_id("next_schedule_id", self.next_schedule_id, self.schedules.iter().map(|s| s.id.0).max()) {
            messages.push(msg);
        }
    }

    /// The sheets: invalid, repeated and extra ones are dropped.
    fn repair_sheets(&mut self, messages: &mut Vec<String>) {
        for v in self.sheets.iter_mut().flat_map(|s| &mut s.views) {
            let had = v.notes.len();
            v.notes.truncate(MAX_VIEW_NOTES);
            v.notes.retain(|n| validate_note(n).is_ok() && n.at.iter().all(|x| (0.0..=1.0).contains(x)));
            if v.notes.len() != had {
                messages.push(format!("{} invalid or extra note(s) on an image of a sheet dropped", had - v.notes.len()));
            }
            let mut ids = std::collections::BTreeSet::new();
            if !v.notes.iter().all(|n| ids.insert(n.id)) {
                (0..).zip(&mut v.notes).for_each(|(i, n)| n.id = i);
                v.next_note_id = 0;
            }
            // The link of a number has room for ids up to this.
            if v.notes.iter().any(|n| n.id > super::sheet::MAX_LINKED) {
                (0..).zip(&mut v.notes).for_each(|(i, n)| n.id = i);
                v.next_note_id = 0;
            }
            if let Some(max) = v.notes.iter().map(|n| n.id).max() {
                v.next_note_id = v.next_note_id.max(max.saturating_add(1));
            }
        }
        let level_count = self.levels.len();
        let before = self.sheets.len();
        let mut seen_names = std::collections::BTreeSet::new();
        let mut seen_numbers = std::collections::BTreeSet::new();
        self.sheets.retain(|s| {
            validate_sheet(s, level_count).is_ok()
                && seen_names.insert(s.name.trim().to_lowercase())
                && seen_numbers.insert(s.number.trim().to_lowercase())
        });
        self.sheets.truncate(MAX_SHEETS);
        if self.sheets.len() != before {
            messages.push(format!("{} invalid or repeated sheet(s) dropped", before - self.sheets.len()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch::{JoinedDoors, OpeningKind, Room, Wall};
    use cadcraft_geom::Vec2;

    #[test]
    fn a_floor_height_at_or_over_the_ceiling_is_dropped_on_load() {
        let mut m = ArchModel::default();
        for (h, ceiling) in [(0.3, None), (-0.4, None), (2.8, None), (2.8, Some(3.2)), (f64::NAN, None)] {
            m.push_room(Room { floor_height: Some(h), ceiling_height: ceiling, ..Room::default() });
        }
        let said = m.validate().iter().filter(|t| t.contains("floor height")).count();
        assert_eq!(said, 2);
        assert_eq!(m.rooms.iter().map(|r| r.floor_height).collect::<Vec<_>>(), [Some(0.3), Some(-0.4), None, Some(2.8), None]);
    }

    #[test]
    fn damaged_note_ids_are_put_right_and_the_sheet_stays() {
        use crate::arch::{Sheet, SheetSource, SheetView, ViewNote};
        let note = |id| ViewNote { id, text: "x".into(), at: [0.5, 0.5], height: 4.0, layer: "A-NOTE".into(), ..ViewNote::default() };
        let made = |ids: &[u32], next| {
            let source = SheetSource::Camera { name: "c".into(), width: 100.0, pixels: [200, 100] };
            let view = SheetView {
                number: 1,
                source,
                size: [100.0, 50.0],
                notes: ids.iter().map(|i| note(*i)).collect(),
                next_note_id: next,
                ..SheetView::default()
            };
            let sheet = Sheet { name: "P1".into(), number: "1".into(), views: vec![view], ..Sheet::default() };
            let mut m = ArchModel { sheets: vec![sheet], ..ArchModel::default() };
            m.validate();
            let v = m.sheets.first().unwrap().views[0].clone();
            (v.notes.iter().map(|n| n.id).collect::<Vec<_>>(), v.next_note_id)
        };
        assert_eq!(made(&[0], 0), (vec![0], 1));
        assert_eq!(made(&[3, 1], 7), (vec![3, 1], 7), "a sound one stays as it is");
        assert_eq!(made(&[70_000, 2], 70_001), (vec![0, 1], 2));
    }

    #[test]
    fn hostile_joined_doors_with_bad_numbers_are_dropped() {
        let mut m = ArchModel::default();
        let wall = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let mut top = Opening::new(wall, 1.0, 1.8, 2.1, OpeningKind::Door);
        let left = Opening::new(wall, 0.0, 0.9, 2.1, OpeningKind::Door);
        let mut right = left.clone();
        right.width = 0.0;
        top.joined = Some(Box::new(JoinedDoors { doors: [left, right], ..Default::default() }));
        let id = m.push_opening(top);

        let messages = m.validate();
        assert!(messages.iter().any(|s| s.contains("joined doors")), "bad joined doors not noted: {messages:?}");
        assert!(m.opening(id).is_some_and(|o| o.joined.is_none()));
    }

    #[test]
    fn joined_doors_with_huge_finite_sizes_and_offsets_are_kept() {
        let mut m = ArchModel::default();
        let wall = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let mut top = Opening::new(wall, 1.0, 1.8, 2.1, OpeningKind::Door);
        let first = Opening::new(wall, f64::MAX, f64::MAX, f64::MAX, OpeningKind::Door);
        let second = Opening::new(wall, -0.5, f64::MAX, f64::MAX, OpeningKind::Door);
        top.joined = Some(Box::new(JoinedDoors { doors: [first, second], ..Default::default() }));
        let id = m.push_opening(top);

        m.validate();
        assert!(m.opening(id).is_some_and(|o| o.joined.is_some()), "finite huge joined doors must stay: {:?}", m.opening(id));
    }

    /// A joined door that holds a joined door of its own is taken apart: the opening stays and keeps
    /// no two doors, with a message naming what was dropped.
    #[test]
    fn a_joined_door_that_holds_a_joined_door_is_taken_apart() {
        let mut m = ArchModel::default();
        let wall = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let left = Opening::new(wall, 0.0, 0.9, 2.1, OpeningKind::Door);
        let right = Opening::new(wall, 1.0, 0.9, 2.1, OpeningKind::Door);
        let mut nested = right.clone();
        nested.joined = Some(Box::new(JoinedDoors { doors: [left.clone(), right.clone()], ..Default::default() }));
        let mut top = Opening::new(wall, 0.0, 1.8, 2.1, OpeningKind::Door);
        top.joined = Some(Box::new(JoinedDoors { doors: [left, nested], ..Default::default() }));
        let id = m.push_opening(top);

        let messages = m.validate();
        assert!(messages.iter().any(|s| s.contains("joined doors")), "the nested part was not noted: {messages:?}");
        assert!(m.opening(id).is_some_and(|o| o.joined.is_none()), "the joined door must keep itself: {:?}", m.opening(id));
    }
}
