//! The model as one stage of a remodel: the house as built, or as it will be after it.
//!
//! [`at_stage`] is the one place that reads remodel statuses to decide what counts. It clones the
//! model and takes the objects of the stage's other side out of the copy with the model's own
//! remove functions, so a demolished wall also takes its openings, electrical devices and
//! backsplashes, and the walls that met it join without it. Callers take the copy once at their
//! entrance (rooms, roofs, the 3D scene, the plan, schedules, exports) and pass it down; nothing
//! below them knows about statuses. The drawing's own model is never touched: a demolished object
//! stays in it and comes back when its status changes.
//!
//! `None` when nothing would be taken out — a drawing without marks, or marks that all keep their
//! objects in this stage — so ordinary drawings pay nothing and come out as before.

use cadcraft_doc::arch::{ArchId, ArchModel, ObjectStatus, PlanViewStage, RoomType};

/// One stage of a remodel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// As built: existing and demolished objects; new ones are not there yet.
    AsBuilt,
    /// As it will be after the remodel: existing and new objects; demolished ones are gone.
    After,
}

impl Stage {
    /// Whether an object of `status` is taken out of this stage.
    fn takes_out(&self, status: ObjectStatus) -> bool {
        match self {
            Stage::AsBuilt => status == ObjectStatus::New,
            Stage::After => status == ObjectStatus::Demolish,
        }
    }

    /// Whether the object `id` of `kind` reads as taken out of this stage in `model`.
    fn takes_out_id(&self, model: &ArchModel, kind: &str, id: ArchId) -> bool {
        model.effective_status(kind, id).is_some_and(|status| self.takes_out(status))
    }
}

/// `model` as `stage`, or `None` when nothing would be taken out.
///
/// The ids to take out are read from `model` before anything is removed, because an opening
/// without a mark of its own follows its wall. Walls go first, with what hangs on them; the
/// openings, roofs, stairs, cabinets, fixtures, posts and deck rooms that are left go by their
/// own marks.
pub fn at_stage(model: &ArchModel, stage: Stage) -> Option<ArchModel> {
    let walls: Vec<ArchId> = model.walls.iter().map(|w| w.id).filter(|&id| stage.takes_out_id(model, "wall", id)).collect();
    let openings: Vec<ArchId> = model.openings.iter().map(|o| o.id).filter(|&id| stage.takes_out_id(model, "opening", id)).collect();
    let roofs: Vec<ArchId> = model.roofs.iter().map(|r| r.id).filter(|&id| stage.takes_out_id(model, "roof", id)).collect();
    let covered: Vec<ArchId> = model.covered_roofs.iter().map(|r| r.id).filter(|&id| stage.takes_out_id(model, "roof", id)).collect();
    let stairs: Vec<ArchId> = model.stairs.iter().map(|s| s.id).filter(|&id| stage.takes_out_id(model, "stair", id)).collect();
    let cabinets: Vec<ArchId> = model.cabinets.iter().map(|c| c.id).filter(|&id| stage.takes_out_id(model, "cabinet", id)).collect();
    let fixtures: Vec<ArchId> = model.fixtures.iter().map(|f| f.id).filter(|&id| stage.takes_out_id(model, "fixture", id)).collect();
    let posts: Vec<ArchId> = model.posts.iter().map(|p| p.id).filter(|&id| stage.takes_out_id(model, "post", id)).collect();
    let decks: Vec<ArchId> = model
        .rooms
        .iter()
        .map(|r| r.id)
        .filter(|&id| model.room(id).is_some_and(|r| r.room_type == RoomType::Deck) && stage.takes_out_id(model, "room", id))
        .collect();
    if walls.is_empty()
        && openings.is_empty()
        && roofs.is_empty()
        && covered.is_empty()
        && stairs.is_empty()
        && cabinets.is_empty()
        && fixtures.is_empty()
        && posts.is_empty()
        && decks.is_empty()
    {
        return None;
    }
    let mut out = model.clone();
    if !walls.is_empty() {
        out.remove_walls(&walls);
    }
    // The kept part belongs to the house as built, not to either stage of the live model.
    out.as_built = None;
    for id in openings {
        out.remove_opening(id);
    }
    for id in roofs {
        out.remove_roof(id);
    }
    if !covered.is_empty() {
        out.covered_roofs.retain(|r| !covered.contains(&r.id));
        for id in covered {
            if let Some(key) = ArchModel::status_key("roof", id) {
                out.statuses.remove(&key);
            }
        }
    }
    for id in stairs {
        out.remove_stair(id);
    }
    for id in cabinets {
        out.remove_cabinet(id);
    }
    if !fixtures.is_empty() {
        out.fixtures.retain(|f| !fixtures.contains(&f.id));
        for id in fixtures {
            if let Some(key) = ArchModel::status_key("fixture", id) {
                out.statuses.remove(&key);
            }
        }
    }
    if !posts.is_empty() {
        out.posts.retain(|p| !posts.contains(&p.id));
        for id in posts {
            if let Some(key) = ArchModel::status_key("post", id) {
                out.statuses.remove(&key);
            }
        }
    }
    for id in decks {
        out.remove_room(id);
    }
    Some(out)
}

/// `model` as the stage a plan view shows. As Built and Demolition both draw the house as it
/// stood (the look is the renderer's, not the model's); New Work draws the After house.
/// Objects with no stage of their own (furnishings, lights, trays and dormers) stay as they
/// are in the drawing, as in [`as_built_model`].
pub fn view_model(model: &ArchModel, stage: PlanViewStage) -> ArchModel {
    match stage {
        PlanViewStage::AsBuilt | PlanViewStage::Demolition => as_built_model(model),
        PlanViewStage::NewWork => at_stage(model, Stage::After).unwrap_or_else(|| model.clone()),
    }
}

/// `model` as the house as built: existing and demolished objects, with the kept rooms and roofs
/// (names, finishes and hand edits) substituted for the live ones. When nothing is new, the walls
/// are the drawing's own and only the kept rooms and roofs differ; when there is no kept part, it
/// is the drawing as it stands. The result carries no marks, so a builder that stages `After` on it
/// leaves it alone.
pub fn as_built_model(model: &ArchModel) -> ArchModel {
    let mut out = at_stage(model, Stage::AsBuilt).unwrap_or_else(|| model.clone());
    if let Some(kept) = &model.as_built {
        out.rooms = kept.rooms.clone();
        out.roofs = kept.roofs.clone();
        out.covered_roofs = kept.covered_roofs.clone();
        // The kept rooms and roofs take their paints with them, not the live ones: the
        // same `room/` and `roof/` keys name the After rooms and roofs in `out`.
        out.paints.retain(|key, _| !key.starts_with("room/") && !key.starts_with("roof/"));
        out.paints.extend(kept.paints.iter().map(|(key, paint)| (key.clone(), paint.clone())));
    }
    out.statuses.clear();
    out.as_built = None;
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use cadcraft_doc::arch::{Opening, Wall};
    use cadcraft_geom::Vec2;

    fn house() -> ArchModel {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(6.0, 0.0), Vec2::new(6.0, 8.0), 0.2));
        m
    }

    #[test]
    fn no_marks_means_no_copy() {
        let m = house();
        assert!(at_stage(&m, Stage::After).is_none());
        assert!(at_stage(&m, Stage::AsBuilt).is_none());
    }

    #[test]
    fn a_demolished_wall_leaves_after_but_not_as_built() {
        let mut m = house();
        m.set_status("wall", ArchId(2), Some(ObjectStatus::Demolish));
        let after = at_stage(&m, Stage::After).expect("a demolished wall leaves After");
        assert_eq!(after.walls.len(), 2);
        assert!(after.wall(ArchId(2)).is_none());
        assert!(at_stage(&m, Stage::AsBuilt).is_none(), "demolish is in AsBuilt");
        assert_eq!(m.walls.len(), 3, "the drawing's own model is untouched");
    }

    #[test]
    fn a_new_wall_leaves_as_built_but_not_after() {
        let mut m = house();
        m.set_status("wall", ArchId(2), Some(ObjectStatus::New));
        let as_built = at_stage(&m, Stage::AsBuilt).expect("a new wall leaves AsBuilt");
        assert_eq!(as_built.walls.len(), 2);
        assert!(at_stage(&m, Stage::After).is_none(), "new is in After");
    }

    #[test]
    fn an_existing_mark_alone_takes_nothing_out() {
        let mut m = house();
        m.set_status("wall", ArchId(2), Some(ObjectStatus::Existing));
        assert!(at_stage(&m, Stage::After).is_none());
        assert!(at_stage(&m, Stage::AsBuilt).is_none());
    }

    #[test]
    fn an_opening_follows_its_wall_and_a_new_one_in_an_existing_wall_stays() {
        let mut m = house();
        m.push_opening(Opening { host: ArchId(2), ..Opening::default() });
        m.push_opening(Opening { host: ArchId(0), ..Opening::default() });
        m.set_status("wall", ArchId(2), Some(ObjectStatus::Demolish));
        let after = at_stage(&m, Stage::After).expect("the demolished wall leaves After");
        assert_eq!(after.openings.len(), 1, "the opening on the demolished wall goes with it");
        assert_eq!(after.openings[0].host, ArchId(0));
        assert_eq!(m.openings.len(), 2, "the drawing keeps both openings");
    }

    #[test]
    fn as_built_keeps_the_kept_rooms_and_roofs_and_drops_new_walls() {
        use cadcraft_doc::arch::{Finish, Room};
        let mut m = house();
        let mut room = Room { name: "A".into(), interior_area: 45.24, ..Room::default() };
        room.floor_finish = Some(Finish::Wood);
        m.rooms.push(room.clone());
        m.set_status("wall", ArchId(2), Some(ObjectStatus::Demolish));
        m.snapshot_as_built();
        // The remodel: a new wall, and the live room replaced by an After one.
        m.push_wall(Wall::new(Vec2::new(3.0, 0.0), Vec2::new(3.0, 8.0), 0.2));
        m.set_status("wall", ArchId(3), Some(ObjectStatus::New));
        m.rooms[0].name = "New".into();
        m.rooms[0].interior_area = 21.84;
        let built = as_built_model(&m);
        assert_eq!(built.walls.len(), 3, "the new wall is not there yet");
        assert_eq!(built.rooms.len(), 1);
        assert_eq!(
            (built.rooms[0].name.as_str(), built.rooms[0].interior_area, built.rooms[0].floor_finish),
            ("A", 45.24, Some(Finish::Wood)),
            "the kept room, not the live one"
        );
        assert!(built.statuses.is_empty(), "a staged model carries no marks");
        assert!(built.as_built.is_none());
    }

    #[test]
    fn as_built_model_takes_the_kept_paints_not_the_live_ones() {
        use cadcraft_doc::arch::{Finish, MaterialRef, Paint, Room};
        let mut m = house();
        m.rooms.push(Room { id: ArchId(0), name: "A".into(), ..Room::default() });
        let red = Paint { material: Some(MaterialRef::Colour([255, 0, 0])), ..Paint::default() };
        m.paints.insert("room/r0/floor".into(), red.clone());
        m.paints.insert("wall/w0/left".into(), Paint { material: Some(MaterialRef::Finish(Finish::Wood)), ..Paint::default() });
        m.set_status("wall", ArchId(2), Some(ObjectStatus::Demolish));
        m.snapshot_as_built();
        // The live room is repainted green after the mark.
        m.paints.insert("room/r0/floor".into(), Paint { material: Some(MaterialRef::Colour([0, 255, 0])), ..Paint::default() });
        let built = as_built_model(&m);
        assert_eq!(built.paints.get("room/r0/floor"), Some(&red), "the kept paint, not the live one");
        assert_eq!(built.paints.get("wall/w0/left"), m.paints.get("wall/w0/left"), "other paints stay live");
    }

    #[test]
    fn as_built_without_a_kept_part_is_the_drawing_as_it_stands() {
        let mut m = house();
        m.set_status("wall", ArchId(2), Some(ObjectStatus::New));
        let built = as_built_model(&m);
        assert_eq!(built.walls.len(), 2, "the new wall is out");
        assert_eq!(built.rooms, m.rooms);
    }

    #[test]
    fn view_model_stages_as_built_demolition_and_new_work() {
        use cadcraft_doc::arch::PlanViewStage;
        let mut m = house();
        m.push_wall(Wall::new(Vec2::new(3.0, 0.0), Vec2::new(3.0, 8.0), 0.2));
        m.set_status("wall", ArchId(2), Some(ObjectStatus::Demolish));
        m.set_status("wall", ArchId(3), Some(ObjectStatus::New));
        assert_eq!(view_model(&m, PlanViewStage::AsBuilt).walls.len(), 3, "demolished stays, new goes");
        assert_eq!(view_model(&m, PlanViewStage::Demolition).walls.len(), 3);
        assert_eq!(view_model(&m, PlanViewStage::NewWork).walls.len(), 3, "new stays, demolished goes");
        assert!(view_model(&m, PlanViewStage::AsBuilt).wall(ArchId(2)).is_some());
        assert!(view_model(&m, PlanViewStage::NewWork).wall(ArchId(3)).is_some());
    }

    #[test]
    fn an_opening_with_its_own_mark_leaves_though_its_wall_stays() {
        let mut m = house();
        m.push_opening(Opening { host: ArchId(0), ..Opening::default() });
        m.set_status("opening", ArchId(0), Some(ObjectStatus::Demolish));
        let after = at_stage(&m, Stage::After).expect("a demolished opening leaves After");
        assert!(after.openings.is_empty());
        assert_eq!(after.walls.len(), 3);
    }
}
