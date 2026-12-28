//! Cabinets and fixtures in the plan (phase 13): each symbol on its layer, tagged with the item's
//! handle so the plan picks and selects it.

use cadcraft_arch::casework::{cabinet_layer, fixture_layer};
use cadcraft_arch::casework_symbol::{fixture_label, fixture_symbol};
use cadcraft_color::Color;
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{backsplash_handle, cabinet_handle, fixture_handle};

use crate::DisplayList;
use crate::arch::{arch_layer_skipped, layer_transparency, on_layer, on_shown_level, push_polyline_with_transparency};

fn ink_for(d: &Drawing, layer: &str) -> crate::Ink {
    crate::ink(Color::ByLayer, d.layer(layer).map(|l| l.color).unwrap_or(Color::Index(7)), Color::Index(7))
}

/// Append every cabinet's and fixture's plan symbol to `list`.
pub(crate) fn push_casework(d: &Drawing, list: &mut DisplayList, plotting: bool) {
    for c in &d.arch.cabinets {
        if !on_shown_level(d, c.level) {
            continue;
        }
        let layer = cabinet_layer(c.kind);
        if arch_layer_skipped(d, layer, plotting) {
            continue;
        }
        let ink = ink_for(d, layer);
        let transparency = layer_transparency(d, layer);
        for sym in cadcraft_arch::casework_symbol::cabinet_symbol_in(&d.arch, c) {
            if sym.len() >= 2 {
                push_polyline_with_transparency(list, cabinet_handle(c.id), &ink, &sym, transparency);
            }
        }
        on_layer(d, list, plotting, layer);
    }
    for ct in &d.arch.countertops {
        if !on_shown_level(d, ct.level) || arch_layer_skipped(d, &ct.layer, plotting) {
            continue;
        }
        let Some(o) = cadcraft_arch::countertop::custom_outline(&d.arch, ct) else { continue };
        let mut ring = cadcraft_arch::countertop_edit::sampled_ring(&o.ring, &o.sagittas);
        if let Some(first) = ring.first().copied() {
            ring.push(first);
        }
        if ring.len() >= 3 {
            push_polyline_with_transparency(
                list,
                cadcraft_doc::arch::countertop_handle(ct.id),
                &ink_for(d, &ct.layer),
                &ring,
                layer_transparency(d, &ct.layer),
            );
        }
        on_layer(d, list, plotting, &ct.layer);
    }
    for f in &d.arch.fixtures {
        if !on_shown_level(d, f.level) {
            continue;
        }
        let layer = fixture_layer(f.kind);
        if arch_layer_skipped(d, layer, plotting) {
            continue;
        }
        let ink = ink_for(d, layer);
        let transparency = layer_transparency(d, layer);
        for sym in fixture_symbol(f) {
            if sym.len() >= 2 {
                push_polyline_with_transparency(list, fixture_handle(f.id), &ink, &sym, transparency);
            }
        }
        on_layer(d, list, plotting, layer);
    }
    push_backsplashes(d, list, plotting);
}

/// Append every backsplash's plan symbol to `list`: a 0.05 m band from the wall face into the room,
/// outlined and hatched at 45 degrees, tagged with the backsplash's handle so the plan picks it.
pub(crate) fn push_backsplashes(d: &Drawing, list: &mut DisplayList, plotting: bool) {
    for bs in &d.arch.backsplashes {
        if !on_shown_level(d, bs.level) {
            continue;
        }
        let layer = "A-FLOR-CASE";
        if arch_layer_skipped(d, layer, plotting) {
            continue;
        }
        let ink = ink_for(d, layer);
        let transparency = layer_transparency(d, layer);
        let segments = cadcraft_arch::backsplash::segments(&d.arch, bs);
        let bands = cadcraft_arch::backsplash::plan_bands(&d.arch, bs);
        for (seg, band) in segments.iter().zip(bands.iter()) {
            push_polyline_with_transparency(list, backsplash_handle(bs.id), &ink, band, transparency);
            for line in backsplash_hatch(seg) {
                push_polyline_with_transparency(list, backsplash_handle(bs.id), &ink, &line, transparency);
            }
        }
        on_layer(d, list, plotting, layer);
    }
}

fn backsplash_hatch(seg: &cadcraft_arch::backsplash::BacksplashSegment) -> Vec<Vec<cadcraft_geom::Vec2>> {
    use cadcraft_geom::Vec2;
    let depth = 0.05;
    let spacing = 0.05;
    let dir = seg.b - seg.a;
    let length = dir.len();
    let unit = dir.normalized();
    let normal = Vec2::new(-unit.y, unit.x);
    let mut lines = Vec::new();
    let count = (length / spacing).ceil() as i32;
    for i in 0..=count {
        let t = i as f64 * spacing;
        if t > length + spacing {
            break;
        }
        let base = seg.a + unit * t.min(length);
        let end = base + normal * depth + unit * depth;
        lines.push(vec![base, end]);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_arch::casework::{cabinet_defaults, fixture_defaults};
    use cadcraft_doc::ArchId;
    use cadcraft_doc::arch::{CabinetKind, FixtureKind};

    #[test]
    fn custom_outline_drawn_and_claimed_cabinets_drop_their_counter_rect() {
        use cadcraft_doc::arch::{Cabinet, Countertop, countertop_handle};
        let mut d = Drawing::default();
        let base = Cabinet {
            kind: CabinetKind::Base,
            width: 0.9,
            depth: 0.6,
            counter: true,
            ..cadcraft_arch::casework::cabinet_defaults(CabinetKind::Base)
        };
        let cid = d.arch.push_cabinet(base);
        let prims = |d: &mut Drawing| {
            let mut list = DisplayList::default();
            push_casework(d, &mut list, false);
            list
        };
        let n_before = prims(&mut d).prims.iter().filter(|p| p.handle == cabinet_handle(cid)).count();
        let ct = Countertop {
            polygon: vec![
                cadcraft_geom::Vec2::new(0.0, 0.0),
                cadcraft_geom::Vec2::new(2.0, 0.0),
                cadcraft_geom::Vec2::new(2.0, 1.0),
                cadcraft_geom::Vec2::new(0.0, 1.0),
            ],
            cabinets: vec![cid],
            ..Default::default()
        };
        let tid = d.arch.push_countertop(ct);
        let list = prims(&mut d);
        assert_eq!(list.prims.iter().filter(|p| p.handle == countertop_handle(tid)).count(), 1, "one closed ring for the countertop");
        let n_after = list.prims.iter().filter(|p| p.handle == cabinet_handle(cid)).count();
        assert!(n_after < n_before, "the claimed cabinet drops its counter rectangle ({n_before} -> {n_after})");
    }

    #[test]
    fn backsplash_draws_in_plan() {
        use cadcraft_doc::arch::{Backsplash, CabinetKind, Wall};
        use cadcraft_geom::Vec2;

        let mut d = Drawing::default();
        d.ensure_layer("A-FLOR-CASE");

        // Wall along y = 8 m: the cabinet sits against the inside face at y = 8 + thickness/2.
        let wall = Wall { start: Vec2::new(0.0, 8.0), end: Vec2::new(10.0, 8.0), thickness: 0.15, ..Default::default() };
        let wall_id = d.arch.push_wall(wall);

        let mut c = cabinet_defaults(CabinetKind::Base);
        let cid = ArchId(1);
        c.id = cid;
        c.position = Vec2::new(2.0, 8.0 + 0.15 / 2.0);
        d.arch.cabinets.push(c);

        let bs = Backsplash { id: ArchId(2), level: 0, wall: Some(wall_id), ..Default::default() };
        let bsid = d.arch.push_backsplash(bs);

        let mut list = DisplayList::default();
        push_casework(&mut d, &mut list, false);
        let bs_prims: Vec<_> = list.prims.iter().filter(|p| p.handle == backsplash_handle(bsid)).collect();
        assert!(!bs_prims.is_empty(), "backsplash should produce plan primitives");

        let wall_face = 8.0 + 0.15 / 2.0;
        let points: Vec<Vec2> = bs_prims.iter().flat_map(|p| list.points(p).iter().copied()).collect();
        let min_y = points.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        let max_y = points.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
        assert!(max_y - wall_face <= 0.06, "backsplash bounds should stay within 0.06 m of the wall face: max_y={max_y} wall_face={wall_face}");
        assert!(min_y >= wall_face - 1e-6, "backsplash should sit on or beyond the wall face");

        let mut d2 = Drawing::default();
        d2.ensure_layer("A-FLOR-CASE");
        let mut list2 = DisplayList::default();
        push_casework(&mut d2, &mut list2, false);
        assert!(list2.prims.iter().filter(|p| p.handle == backsplash_handle(bsid)).count() == 0);
    }

    #[test]
    fn mechanical_fixtures_draw_on_m_eqpm() {
        use cadcraft_doc::arch::FixtureKind;
        let mut d = Drawing::default();
        d.ensure_layer("M-EQPM");
        let f = fixture_defaults(FixtureKind::WaterHeater);
        let fid = d.arch.push_fixture(f);
        let mut list = DisplayList::default();
        push_casework(&mut d, &mut list, false);
        let on_m_eqpm = list.prims.iter().filter(|p| p.handle == fixture_handle(fid)).count();
        assert!(on_m_eqpm > 0, "water heater should draw on M-EQPM");
    }

    #[test]
    fn fixture_on_hidden_level_does_not_draw() {
        use cadcraft_doc::arch::FixtureKind;
        let mut d = Drawing::default();
        d.ensure_layer("P-FLOR-FIXT");
        let mut f = fixture_defaults(FixtureKind::Sink);
        f.level = 1;
        d.arch.push_fixture(f);
        let mut list = DisplayList::default();
        push_casework(&mut d, &mut list, false);
        assert!(
            list.prims.iter().filter(|p| p.handle == fixture_handle(ArchId(1))).count() == 0,
            "fixture on level 1 should not draw when showing level 0"
        );
    }

    #[test]
    fn fixture_on_off_layer_does_not_draw() {
        use cadcraft_doc::arch::FixtureKind;
        let mut d = Drawing::default();
        d.ensure_layer("P-FLOR-FIXT");
        d.arch.push_fixture(fixture_defaults(FixtureKind::Sink));
        if let Some(l) = d.layers.iter_mut().find(|l| l.name == "P-FLOR-FIXT") {
            l.on = false;
        }
        let mut list = DisplayList::default();
        push_casework(&mut d, &mut list, false);
        assert!(list.prims.iter().filter(|p| p.handle == fixture_handle(ArchId(1))).count() == 0, "fixture on off layer should not draw");
    }

    #[test]
    fn casework_draws_on_its_layers_with_handles() {
        let mut d = Drawing::default();
        let mut c = cabinet_defaults(CabinetKind::Base);
        let (cid, fid) = (ArchId(1), ArchId(2));
        c.id = cid;
        let mut f = fixture_defaults(FixtureKind::Sink);
        f.id = fid;
        d.arch.cabinets.push(c);
        d.arch.fixtures.push(f);
        let mut list = DisplayList::default();
        push_casework(&mut d, &mut list, false);
        assert!(list.prims.iter().any(|p| p.handle == cabinet_handle(cid)));
        assert!(list.prims.iter().any(|p| p.handle == fixture_handle(fid)));

        let mut hidden = d.clone();
        hidden.ensure_layer("A-FLOR-CASE");
        if let Some(l) = hidden.layers.iter_mut().find(|l| l.name == "A-FLOR-CASE") {
            l.on = false;
        }
        let mut list = DisplayList::default();
        push_casework(&mut hidden, &mut list, false);
        assert!(!list.prims.iter().any(|p| p.handle == cabinet_handle(cid)));
        assert!(list.prims.iter().any(|p| p.handle == fixture_handle(fid)));
    }
}
