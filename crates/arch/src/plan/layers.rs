//! The layers a plan can draw a model's objects on. A drawing read from a file (or one made by
//! commands that create no layer) may lack them, and a plan view's layer rules can only hide a
//! layer that exists, so opening a view creates every one of these first.

use cadcraft_doc::arch::{ArchModel, FOUNDATION_LAYER, FRAME_LAYERS, LAYER_CALLOUT, MOLDING_LAYER, OpeningKind, Placement, PlanKind};

use crate::casework::{cabinet_layer, fixture_layer};
use crate::furnishing::furnishing_layer;
use crate::plan::tags::{LAYER_CASE_TAG, LAYER_DOOR_TAG, LAYER_WINDOW_TAG};
use crate::site::north_arrow;

/// Most names returned.
const MAX_NAMES: usize = 4096;

/// Every layer the plan can draw `model`'s objects on, for a plan of `kind`: deduplicated without
/// regard to case (the first spelling is kept), sorted, at most 4096. Empty names are skipped.
///
/// A plan tag is written on its own tag layer, not on the object's layer, so the tag layers are
/// listed beside the objects that carry a tag: without them a view whose layers were created before
/// the tags could show has no layer to draw them on, and the tag is in the data and not on the plan.
pub fn layers_in_use(model: &ArchModel, kind: PlanKind) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        if !name.is_empty() {
            out.push(name.to_string());
        }
    };
    building_layers(model, &mut add);
    fitting_layers(model, &mut add);
    kind_layers(model, kind, &mut add);
    out.sort_by_key(|n| n.to_ascii_lowercase());
    out.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    out.sort();
    out.truncate(MAX_NAMES);
    out
}

/// The layers of the building itself: its walls, openings, rooms, roofs, stairs and structure.
fn building_layers(model: &ArchModel, add: &mut dyn FnMut(&str)) {
    if !model.walls.is_empty() {
        add("A-WALL");
    }
    for o in &model.openings {
        add(&o.layer);
        match o.kind {
            OpeningKind::Window => add(LAYER_WINDOW_TAG),
            // A niche carries no tag at all.
            OpeningKind::Niche => {}
            _ => add(LAYER_DOOR_TAG),
        }
    }
    if !model.rooms.is_empty() {
        add("A-ROOM");
    }
    if !model.roofs.is_empty() {
        add("A-ROOF");
    }
    for d in &model.dormers {
        add(&d.layer);
    }
    for s in &model.stairs {
        add(if s.layer.is_empty() { "A-STAIR" } else { &s.layer });
    }
    if !model.railings.is_empty() {
        add("A-RAIL");
    }
    if !model.trays.is_empty() || !model.soffits.is_empty() {
        add("A-CLNG");
    }
    for t in &model.trays {
        add(&t.layer);
    }
    for s in &model.soffits {
        add(&s.layer);
    }
    for f in &model.foundations {
        add(if f.layer.is_empty() { FOUNDATION_LAYER } else { &f.layer });
    }
    for p in &model.posts {
        add(&p.layer);
    }
    for b in &model.beams {
        add(&b.layer);
    }
}

/// The layers of the site, of what stands in the rooms, and of the views and their callouts.
fn fitting_layers(model: &ArchModel, add: &mut dyn FnMut(&str)) {
    if model.terrain.is_some() {
        for n in ["C-TOPO-BNDY", "C-TOPO-MINR", "C-TOPO-MAJR", "C-TOPO-TEXT", "C-TOPO-GRAD", "C-ROAD"] {
            add(n);
        }
    }
    if north_arrow(model).is_some() {
        add("A-ANNO-NRTH");
    }
    if !model.plants.is_empty() {
        add("L-PLNT");
    }
    if !model.lights.is_empty() {
        add("E-LITE");
    }
    for e in &model.electrical {
        add(e.kind.layer());
    }
    for c in &model.cabinets {
        add(cabinet_layer(c.kind));
    }
    if !model.cabinets.is_empty() {
        add(LAYER_CASE_TAG);
    }
    for f in &model.fixtures {
        add(fixture_layer(f.kind));
    }
    for c in &model.countertops {
        add(&c.layer);
    }
    if !model.backsplashes.is_empty() {
        add("A-FLOR-CASE");
    }
    for f in &model.furnishings {
        add(furnishing_layer(f));
    }
    if !model.molding_lines.is_empty() {
        add(MOLDING_LAYER);
    }
    if !model.connections.is_empty() {
        add("E-LITE");
    }
    // Elevations and sections lie beside the plan, and their callouts on it.
    for v in &model.views {
        v.layers().into_iter().for_each(&mut *add);
    }
    if !model.sheets.is_empty() {
        add(LAYER_CALLOUT);
    }
}

/// The layers only a plan of `kind` draws on, and those of the frame of a house that has one.
fn kind_layers(model: &ArchModel, kind: PlanKind, add: &mut dyn FnMut(&str)) {
    if kind == PlanKind::Framing || crate::frame::settings(model).is_some() {
        FRAME_LAYERS.iter().for_each(|l| add(l));
    }
    match kind {
        PlanKind::Roof if !model.roofs.is_empty() => {
            add("A-ROOF-OTLN");
            add("A-ROOF-ANNO");
        }
        PlanKind::ReflectedCeiling => {
            let ceiling_items = model.furnishings.iter().any(|f| f.placement == Placement::Ceiling);
            if !model.rooms.is_empty() || !model.trays.is_empty() || !model.soffits.is_empty() || ceiling_items {
                add("A-CLNG");
            }
            if !model.trays.is_empty() {
                add("A-CLNG-ANNO");
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{Plant, Room, Terrain, Tray, Wall};
    use cadcraft_geom::Vec2;

    fn has(v: &[String], n: &str) -> bool {
        v.iter().any(|x| x == n)
    }

    #[test]
    fn layers_in_use_follows_the_objects_present() {
        let mut m = ArchModel::default();
        assert!(layers_in_use(&m, PlanKind::Floor).is_empty());
        m.walls.push(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        m.rooms.push(Room::default());
        assert_eq!(layers_in_use(&m, PlanKind::Floor), vec!["A-ROOM".to_string(), "A-WALL".to_string()]);
        m.terrain = Some(Terrain::default());
        let l = layers_in_use(&m, PlanKind::Floor);
        for n in ["C-TOPO-BNDY", "C-TOPO-MINR", "C-TOPO-MAJR", "C-TOPO-TEXT", "C-TOPO-GRAD", "C-ROAD", "A-ANNO-NRTH"] {
            assert!(has(&l, n), "{n} in {l:?}");
        }
        m.plants.push(Plant::default());
        assert!(has(&layers_in_use(&m, PlanKind::Floor), "L-PLNT"));

        let mut m = ArchModel::default();
        m.trays.push(Tray::default());
        assert!(has(&layers_in_use(&m, PlanKind::Floor), "A-CLNG"));
        assert!(!has(&layers_in_use(&m, PlanKind::Floor), "A-CLNG-ANNO"));
        assert!(has(&layers_in_use(&m, PlanKind::ReflectedCeiling), "A-CLNG-ANNO"));

        let mut m = ArchModel::default();
        m.roofs.push(cadcraft_doc::arch::Roof::default());
        let roof = layers_in_use(&m, PlanKind::Roof);
        assert_eq!(roof, vec!["A-ROOF".to_string(), "A-ROOF-ANNO".to_string(), "A-ROOF-OTLN".to_string()]);
        assert_eq!(layers_in_use(&m, PlanKind::Floor), vec!["A-ROOF".to_string()]);

        // Case-insensitive de-duplication keeps the first spelling.
        let mut m = ArchModel::default();
        m.walls.push(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        m.trays.push(Tray { layer: "a-wall".into(), ..Tray::default() });
        let l = layers_in_use(&m, PlanKind::Floor);
        assert_eq!(l.iter().filter(|n| n.eq_ignore_ascii_case("a-wall")).count(), 1);
    }

    #[test]
    fn layers_in_use_all_object_types() {
        let mut m = ArchModel::default();
        m.walls.push(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        m.rooms.push(Room::default());
        m.roofs.push(cadcraft_doc::arch::Roof::default());
        m.stairs.push(cadcraft_doc::arch::Stair::default());
        m.railings.push(cadcraft_doc::arch::Railing::default());
        m.trays.push(Tray::default());
        m.soffits.push(cadcraft_doc::arch::Soffit::default());
        m.foundations.push(cadcraft_doc::arch::Foundation::default());
        m.terrain = Some(Terrain::default());
        m.plants.push(Plant::default());
        m.lights.push(cadcraft_doc::arch::LightFixture::new(cadcraft_doc::ArchId(0), "test", cadcraft_geom::Vec2::ZERO));
        m.electrical.push(cadcraft_doc::arch::ElectricalDevice::default());
        m.cabinets.push(cadcraft_doc::arch::Cabinet::default());
        m.fixtures.push(cadcraft_doc::arch::Fixture::default());
        m.views.push(cadcraft_doc::arch::ArchView::default());

        let l = layers_in_use(&m, PlanKind::Floor);
        assert!(has(&l, "A-WALL"));
        assert!(has(&l, "A-ROOM"));
        assert!(has(&l, "A-ROOF"));
        assert!(has(&l, "A-STAIR"));
        assert!(has(&l, "A-RAIL"));
        assert!(has(&l, "A-CLNG"));
        assert!(has(&l, "C-TOPO-BNDY"));
        assert!(has(&l, "C-ROAD"));
        assert!(has(&l, "L-PLNT"));
        assert!(has(&l, "E-LITE"));
    }

    /// A plan tag is written on its own tag layer, so the layer is created with the objects that
    /// carry a tag: a door and a cabinet, and no glazing tag for a door.
    #[test]
    fn layers_in_use_carries_the_tag_layers() {
        let mut m = ArchModel::default();
        assert!(!has(&layers_in_use(&m, PlanKind::Floor), "A-DOOR-IDEN"));
        m.openings.push(cadcraft_doc::arch::Opening {
            id: cadcraft_doc::ArchId(0),
            host: cadcraft_doc::ArchId(0),
            offset: 1.0,
            width: 0.9,
            height: 2.1,
            kind: OpeningKind::Door,
            ..Default::default()
        });
        m.cabinets.push(cadcraft_doc::arch::Cabinet::default());
        let l = layers_in_use(&m, PlanKind::Floor);
        for n in ["A-DOOR-IDEN", "A-FLOR-CASE-IDEN"] {
            assert!(has(&l, n), "{n} in {l:?}");
        }
        assert!(!has(&l, "A-GLAZ-IDEN"), "a door draws no glazing tag");
    }

    #[test]
    fn layers_in_use_roof_kind_no_roofs() {
        let m = ArchModel::default();
        let l = layers_in_use(&m, PlanKind::Roof);
        assert!(!has(&l, "A-ROOF"));
        assert!(!has(&l, "A-ROOF-OTLN"));
        assert!(!has(&l, "A-ROOF-ANNO"));
    }

    #[test]
    fn layers_in_use_reflected_ceiling_no_trays() {
        let mut m = ArchModel::default();
        m.rooms.push(Room::default());
        let l = layers_in_use(&m, PlanKind::ReflectedCeiling);
        assert!(has(&l, "A-CLNG"));
        assert!(!has(&l, "A-CLNG-ANNO"));
    }
}
