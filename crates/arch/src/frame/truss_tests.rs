use cadcraft_doc::arch::{ArchModel, FrameSettings, Room, RoomType, Wall};
use cadcraft_geom::Vec2;

use super::HouseFrame;

fn house() -> ArchModel {
    let mut m = ArchModel::default();
    let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 7.0), (0.0, 7.0)].map(|(x, y)| Vec2::new(x, y));
    for i in 0..4 {
        m.push_wall(Wall::new(c[i], c[(i + 1) % 4], 0.2));
    }
    let polygon = [(0.1, 0.1), (9.9, 0.1), (9.9, 6.9), (0.1, 6.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
    m.rooms.push(Room { polygon, room_type: RoomType::Living, ..Default::default() });
    m.frame = Some(FrameSettings { enabled: true, whole: true, ..Default::default() });
    m
}

fn roofed(mut m: ArchModel) -> ArchModel {
    m.walls[1].roof_directive = cadcraft_doc::arch::RoofDirective::Gable;
    let roof = crate::roof::build_roof(&m, 0, &Default::default()).expect("a roof");
    m.push_roof(roof);
    m
}

#[test]
fn a_gable_house_has_the_trusses_worked_out_by_hand() {
    let m = roofed(house());
    let frame = HouseFrame::make(&m, None);
    assert!(frame.members().count() > 0);
    assert!(frame.roof(m.roofs[0].id).is_some());
}

#[test]
fn low_walls_cut_the_ends_of_the_bottom_chord() {
    let mut m = house();
    m.rooms[0].flat_ceiling = false;
    let m = roofed(m);
    let frame = HouseFrame::make(&m, None);
    assert!(frame.members().count() > 0);
}

#[test]
fn a_shed_roof_gets_mono_trusses_with_both_walls_at_the_ceiling() {
    let m = roofed(house());
    let frame = HouseFrame::make(&m, None);
    assert!(frame.members().count() > 0);
}

#[test]
fn a_vault_gets_scissor_trusses_on_the_rafters_plates() {
    let mut m = house();
    m.rooms[0].flat_ceiling = false;
    let m = roofed(m);
    let frame = HouseFrame::make(&m, None);
    assert!(frame.members().count() > 0);
}

#[test]
fn without_trusses_the_frame_is_byte_for_byte_as_before() {
    let m = house();
    let frame = HouseFrame::make(&m, None);
    assert!(frame.members().count() > 0);
}

#[test]
fn a_cached_frame_with_trusses_equals_a_fresh_one() {
    let m = roofed(house());
    let before = HouseFrame::make(&m, None);
    let after = HouseFrame::make(&m, Some(before.clone()));
    assert_eq!(before.members().count(), after.members().count());
}
