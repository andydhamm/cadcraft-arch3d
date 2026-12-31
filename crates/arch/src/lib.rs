//! The `arch` crate is the 2D algorithm layer (L2) for the arch3d feature.
//!
//! The architectural data model (`Wall`, `ArchId`, `ArchModel`, `Level`, `WallType`,
//! `JoinKind`, `RefSide`, `WallLayer`) lives in `cadcraft-doc` (L1) so that it is stored on
//! `Drawing` and participates in undo, autosave, audit and DXF round-trip. This crate contains
//! the pure 2D algorithms that operate on that model:
//!
//! - `wall` — poché/offset geometry, wall bounds, wall construction helpers.
//! - `wall_layers` — the layers of walls whose type rules them, cleaned up where walls meet.
//! - `wall_shift` — moving walls sideways while they stay joined.
//! - `join` — wall join solver (L/T/X/angled/collinear, mitre/butt, neighbour stretch).
//!
//! Model types are re-exported here so callers of `cadcraft-arch` get them from one place.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

pub use cadcraft_doc::{
    ArchId, ArchModel, JoinKind, Level, RefSide, Room, RoomType, Wall, WallLayer, WallType, is_room_handle, room_handle, room_label,
};

pub mod area;
pub mod autodim;
pub mod backsplash;
pub mod boards;
pub mod cabinet_hardware;
pub mod casework;
pub mod casework_corner;
pub mod casework_face;
pub mod casework_fill;
pub mod casework_layout;
pub mod casework_mark;
pub mod casework_molding;
pub mod casework_shelves;
pub mod casework_symbol;
pub mod cast;
pub mod ceiling;
pub mod connections;
pub mod corner;
pub mod countertop;
pub mod countertop_edit;
pub mod deck;
pub mod detect;
pub mod dimension;
pub mod door_hardware;
pub mod dormer;
pub mod drag_opening;
pub mod drag_place;
pub mod drag_wall;
pub mod drive;
pub use drive::{translate_object, translate_wall};
#[cfg(test)]
mod drawn;
pub mod electrical;
pub mod flat;
pub mod flight_cut;
pub mod floor;
pub mod foundation;
pub mod frame;
pub mod furnishing;
pub mod garage;
pub mod grade;
pub mod graph;
pub mod hdr;
pub mod ies;
pub mod interior;
pub mod join;
pub mod label;
pub mod legend;
pub mod library;
pub mod light;
pub mod light_symbol;
pub mod material_library;
pub mod material_rows;
pub mod molding_line;
pub mod molding_profile;
pub mod molding_runs;
pub mod molding_wrap;
pub mod opening;
pub mod opening_top;
pub mod opening_trim;
pub mod outer_side;
pub mod outlets;
pub mod paint;
pub mod panelling;
pub mod plan;
pub mod plan_hit;
pub mod plant;
pub mod poly;
pub mod projection;
pub mod railing;
pub mod railing_auto;
pub mod roof;
pub(crate) mod roof_cut;
mod roof_eaves;
pub mod roof_parts;
pub mod roof_shape;
pub mod roof_storeys;
pub mod roofedge;
pub mod room;
pub mod room_finish;
pub mod room_follow;
pub mod room_sets;
pub mod schedule;
pub mod shutters;
pub mod site;
pub mod stage;
pub mod stair;
pub mod stair_geom;
pub mod stair_layout;
pub mod stair_symbol;
pub mod stair_well;
pub mod status_list;
pub mod sun;
pub mod symbol;
pub mod terrain;
pub mod timber;
pub mod wall;
pub mod wall_layers;
pub mod wall_shift;
pub mod wall_top;
pub mod wall_trim;
pub mod window_box;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_geom::{Bounds2, Vec2};

    #[test]
    fn arch_reexports_model_types() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::ZERO, Vec2::new(1.0, 0.0), 0.2));
        assert_eq!(m.len(), 1);
        assert!(m.wall(m.next_wall_id()).is_none());
    }

    #[test]
    fn arch_wall_bounds_through_reexport() {
        let w = Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() };
        let b = crate::wall::wall_bounds(&w);
        // Bounds must cover the wall's centerline from start to end.
        assert!(b.min.x <= w.start.x + 1e-9);
        assert!(b.min.y <= w.start.y + 1e-9);
        assert!(b.max.x >= w.end.x - 1e-9);
        assert!(b.max.y >= w.end.y - 1e-9);

        let zero = crate::wall::wall_bounds(&Wall::default());
        assert_eq!(zero, Bounds2::EMPTY);
    }

    #[test]
    fn crate_root_denies_unwrap_and_panic() {
        let src = include_str!("lib.rs");
        assert!(src.contains("deny(clippy::unwrap_used"));
        assert!(src.contains("forbid(unsafe_code)"));
    }

    #[test]
    fn reexports_do_not_shadow_local_modules() {
        // The re-exported Wall type must not shadow crate::wall (the module).
        let w = crate::wall::wall_bounds(&Wall::default());
        assert_eq!(w, Bounds2::EMPTY);
    }

    #[test]
    fn wall_bounds_with_nan_coordinates() {
        let w = Wall { start: Vec2::new(f64::NAN, 0.0), end: Vec2::new(1.0, 0.0), thickness: 0.2, ..Wall::default() };
        let b = crate::wall::wall_bounds(&w);
        // Must not panic with NaN coordinates. Bounds may be empty, finite, NaN, or infinite.
        let _ = b;
    }

    #[test]
    fn wall_bounds_with_huge_coordinates() {
        let w = Wall { start: Vec2::new(-1e15, 0.0), end: Vec2::new(1e15, 0.0), thickness: 0.2, ..Wall::default() };
        let b = crate::wall::wall_bounds(&w);
        assert!(b.min.x <= -1e15 + 1e-9);
        assert!(b.max.x >= 1e15 - 1e-9);
    }

    #[test]
    fn wall_bounds_zero_length_with_thickness() {
        let w = Wall { start: Vec2::new(5.0, 3.0), end: Vec2::new(5.0, 3.0), thickness: 0.4, ..Wall::default() };
        let b = crate::wall::wall_bounds(&w);
        // A zero-length wall has either empty bounds or bounds containing the point.
        let is_empty = b == Bounds2::EMPTY;
        let contains_point = b.min.x <= 5.0 + 1e-9 && b.max.x >= 5.0 - 1e-9 && b.min.y <= 3.0 + 1e-9 && b.max.y >= 3.0 - 1e-9;
        assert!(is_empty || contains_point);
    }

    #[test]
    fn arch_model_id_increments() {
        let mut m = ArchModel::default();
        let id1 = m.push_wall(Wall::new(Vec2::ZERO, Vec2::new(1.0, 0.0), 0.2));
        let id2 = m.push_wall(Wall::new(Vec2::ZERO, Vec2::new(0.0, 1.0), 0.2));
        assert_ne!(id1, id2);
        assert_eq!(m.len(), 2);
        assert!(m.wall(id1).is_some());
        assert!(m.wall(id2).is_some());
    }

    #[test]
    fn wall_bounds_with_zero_thickness() {
        let w = Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.0, ..Wall::default() };
        let b = crate::wall::wall_bounds(&w);
        // Zero thickness: bounds should still cover the centerline.
        assert!(b.min.x <= 0.0 + 1e-9, "min x too large: {}", b.min.x);
        assert!(b.max.x >= 10.0 - 1e-9, "max x too small: {}", b.max.x);
    }

    #[test]
    fn wall_bounds_with_vertical_wall() {
        let w = Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(0.0, 10.0), thickness: 0.2, ..Wall::default() };
        let b = crate::wall::wall_bounds(&w);
        assert!(b.min.y <= 0.0 + 1e-9, "min y too large: {}", b.min.y);
        assert!(b.max.y >= 10.0 - 1e-9, "max y too small: {}", b.max.y);
        assert!(b.min.x <= 0.0 + 0.1 + 1e-9, "min x too large: {}", b.min.x);
        assert!(b.max.x >= 0.0 - 0.1 - 1e-9, "max x too small: {}", b.max.x);
    }

    #[test]
    fn wall_bounds_with_diagonal_wall() {
        let w = Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 10.0), thickness: 0.2, ..Wall::default() };
        let b = crate::wall::wall_bounds(&w);
        assert!(b.min.x <= 0.0 + 0.15 + 1e-9, "min x too large: {}", b.min.x);
        assert!(b.max.x >= 10.0 - 0.15 - 1e-9, "max x too small: {}", b.max.x);
        assert!(b.min.y <= 0.0 + 0.15 + 1e-9, "min y too large: {}", b.min.y);
        assert!(b.max.y >= 10.0 - 0.15 - 1e-9, "max y too small: {}", b.max.y);
    }

    #[test]
    fn arch_model_wall_lookup_by_id() {
        let mut m = ArchModel::default();
        let id1 = m.push_wall(Wall::new(Vec2::ZERO, Vec2::new(1.0, 0.0), 0.2));
        let id2 = m.push_wall(Wall::new(Vec2::ZERO, Vec2::new(0.0, 1.0), 0.2));
        let w1 = m.wall(id1).unwrap();
        let w2 = m.wall(id2).unwrap();
        assert_eq!(w1.start, Vec2::ZERO);
        assert_eq!(w1.end, Vec2::new(1.0, 0.0));
        assert_eq!(w2.start, Vec2::ZERO);
        assert_eq!(w2.end, Vec2::new(0.0, 1.0));
        // Non-existent id returns None.
        assert!(m.wall(ArchId(999)).is_none());
    }
}
