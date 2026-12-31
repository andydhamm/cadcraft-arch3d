//! Stairs and railings (phase 12).

use super::Ctx;
use crate::step::P;
use cadcraft_doc::arch::{Railing, RailingHost, StairShape};

/// One `IfcStair` (key `stair/<n>`, `PredefinedType` from the stair's shape) per stair in its
/// `from_level` storey, and one `IfcRailing` (`.HANDRAIL.` for a stair's own rail, else
/// `.GUARDRAIL.`; key `railing/<n>`) per railing in its level storey, bodies from `ctx.pieces`.
pub(super) fn emit(ctx: &mut Ctx) {
    for stair in &ctx.model.stairs {
        let meshes = ctx.pieces.get("stair", stair.id).to_vec();
        if meshes.is_empty() {
            continue;
        }
        let n = stair.id.0;
        let slot = ctx.storey_for(stair.from_level);
        let r = ctx.element(
            "IfcStair",
            &format!("stair/{n}"),
            &format!("stair-s{n}"),
            slot,
            &meshes,
            vec![
                P::Null,
                match stair.shape {
                    StairShape::Straight => P::Enum("STRAIGHT_RUN_STAIR"),
                    StairShape::L => P::Enum("QUARTER_TURN_STAIR"),
                    StairShape::U => P::Enum("HALF_TURN_STAIR"),
                },
            ],
        );
        ctx.status_pset("Pset_StairCommon", "stair", stair.id, &format!("stair/{n}"), &[r]);
    }
    for railing in &ctx.model.railings {
        let meshes = ctx.pieces.get("railing", railing.id).to_vec();
        if meshes.is_empty() {
            continue;
        }
        let n = railing.id.0;
        let slot = ctx.storey_for(railing.level);
        let _ = ctx.element(
            "IfcRailing",
            &format!("railing/{n}"),
            &format!("railing-ra{n}"),
            slot,
            &meshes,
            vec![P::Null, P::Enum(predefined_type(railing))],
        );
    }
}

/// `HANDRAIL` for a railing on a stair (its sides and well guard), `GUARDRAIL` for a deck's
/// railing and for one that follows nothing.
fn predefined_type(railing: &Railing) -> &'static str {
    match (railing.follows, railing.host) {
        (Some(_), RailingHost::Well | RailingHost::StairLeft | RailingHost::StairRight) => "HANDRAIL",
        _ => "GUARDRAIL",
    }
}

#[cfg(test)]
mod tests {
    use super::super::{IfcOptions, write_model};
    use cadcraft_arch3d::Scene3d;
    use cadcraft_doc::arch::{ArchModel, Railing, RailingHost, Stair, StairShape};
    use cadcraft_geom::Vec2;

    /// A model with one stair of each `StairShape` (straight, L, U).
    fn stairs_model() -> ArchModel {
        let mut m = ArchModel::default();
        m.push_stair(Stair { shape: StairShape::Straight, ..Stair::default() });
        m.push_stair(Stair { shape: StairShape::L, ..Stair::default() });
        m.push_stair(Stair { shape: StairShape::U, ..Stair::default() });
        m
    }

    #[test]
    fn a_stair_is_an_ifcstair_by_shape() {
        let m = stairs_model();
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert_eq!(text.matches("=IFCSTAIR(").count(), 3, "{text}");
        assert!(text.contains(".STRAIGHT_RUN_STAIR."), "straight stair");
        assert!(text.contains(".QUARTER_TURN_STAIR."), "L stair");
        assert!(text.contains(".HALF_TURN_STAIR."), "U stair");
    }

    #[test]
    fn railings_are_handrails_or_guardrails() {
        let mut m = stairs_model();
        let stair_id = m.stairs[0].id;
        // A rail that follows a stair (handrail) and one that doesn't (guardrail).
        m.push_railing(Railing { path: vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0)], follows: Some(stair_id), ..Railing::default() });
        m.push_railing(Railing { path: vec![Vec2::new(0.0, 1.0), Vec2::new(2.0, 1.0)], follows: None, ..Railing::default() });
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert_eq!(text.matches("=IFCRAILING(").count(), 2, "{text}");
        assert!(text.contains(".HANDRAIL."), "stair rail is a handrail");
        assert!(text.contains(".GUARDRAIL."), "free-standing rail is a guardrail");
    }

    #[test]
    fn railing_types_follow_the_host() {
        let mut m = stairs_model();
        let stair = m.stairs[0].id;
        let path = || vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0)];
        for host in [RailingHost::StairLeft, RailingHost::StairRight, RailingHost::Well] {
            m.push_railing(Railing { path: path(), follows: Some(stair), host, ..Railing::default() });
        }
        m.push_railing(Railing { path: path(), follows: Some(stair), host: RailingHost::Deck, ..Railing::default() });
        m.push_railing(Railing { path: path(), follows: None, ..Railing::default() });
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert_eq!(text.matches("=IFCRAILING(").count(), 5, "{text}");
        assert_eq!(text.matches(",$,.HANDRAIL.);").count(), 3, "{text}");
        assert_eq!(text.matches(",$,.GUARDRAIL.);").count(), 2, "{text}");
    }

    #[test]
    fn stair_body_holds_every_stair_part() {
        let mut m = ArchModel::default();
        m.push_stair(Stair { shape: StairShape::Straight, open_risers: true, ..Stair::default() });
        let scene = Scene3d::build(&m);
        let parts: Vec<_> = scene.meshes.iter().filter(|x| x.material == "stair" || x.material.starts_with("stair-")).collect();
        assert!(parts.len() > 1, "the stair builds several parts: {}", parts.len());
        let triangles: usize = parts.iter().map(|x| x.indices.len() / 3).sum();
        let text = write_model(&m, &scene, &IfcOptions::default());
        assert_eq!(text.matches("=IFCSTAIR(").count(), 1, "{text}");
        let sets: Vec<&str> = text.lines().filter(|l| l.contains("=IFCTRIANGULATEDFACESET(")).collect();
        assert_eq!(sets.len(), 1, "one body");
        assert_eq!(sets[0].matches("),(").count() + 1, triangles, "every part's triangles are in the body");
    }

    #[test]
    fn a_turned_stairs_body_has_its_shape() {
        use cadcraft_doc::arch::StairTurn;
        // The far reach of each body in y: the L climbs away to the right, to the back of its last riser board, and the U
        // comes back beside itself.
        for (shape, least) in [(StairShape::L, -0.5 - 7.0 * 0.254 - 0.019), (StairShape::U, -1.6)] {
            let mut m = ArchModel::default();
            m.push_stair(Stair { turn: StairTurn::Right, ..Stair::default() }.with_shape(shape));
            let scene = Scene3d::build(&m);
            let triangles: usize = scene.meshes.iter().filter(|x| x.material.starts_with("stair-")).map(|x| x.indices.len() / 3).sum();
            let text = write_model(&m, &scene, &IfcOptions::default());
            let list = text.lines().find(|l| l.contains("=IFCCARTESIANPOINTLIST3D(")).expect("a body");
            let points = list.split_once("((").and_then(|(_, t)| t.split_once("))")).map(|(t, _)| t).expect("points");
            let y = points.split("),(").filter_map(|p| p.split(',').nth(1)?.parse::<f64>().ok()).fold(f64::INFINITY, f64::min);
            assert!((y - least).abs() < 1e-3, "{shape:?}: {y}");
            let set = text.lines().find(|l| l.contains("=IFCTRIANGULATEDFACESET(")).expect("one face set");
            assert_eq!(set.matches("),(").count() + 1, triangles);
        }
    }

    #[test]
    fn a_marked_stair_carries_its_status() {
        use cadcraft_doc::arch::ObjectStatus;
        let mut m = stairs_model();
        m.set_status("stair", cadcraft_doc::arch::ArchId(1), Some(ObjectStatus::New));
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert!(text.contains("'Pset_StairCommon'"), "{text}");
        assert!(text.contains("IFCPROPERTYENUMERATEDVALUE('Status',$,(PEnum_ElementStatus(.NEW.)),$)"), "{text}");
        assert!(text.contains("IFCPROPERTYENUMERATEDVALUE('Status',$,(PEnum_ElementStatus(.EXISTING.)),$)"), "the unmarked stairs read existing");
    }

    #[test]
    fn empty_model_exports_no_stairs_or_railings() {
        let m = ArchModel::default();
        let scene = Scene3d::build(&m);
        let text = write_model(&m, &scene, &IfcOptions::default());
        assert_eq!(text.matches("=IFCSTAIR(").count(), 0, "no stairs in empty model: {text}");
        assert_eq!(text.matches("=IFCRAILING(").count(), 0, "no railings in empty model: {text}");
    }

    #[test]
    fn multiple_stairs_get_unique_keys() {
        let mut m = ArchModel::default();
        m.push_stair(Stair { shape: StairShape::Straight, ..Stair::default() });
        m.push_stair(Stair { shape: StairShape::L, ..Stair::default() });
        m.push_stair(Stair { shape: StairShape::U, ..Stair::default() });
        let scene = Scene3d::build(&m);
        let text = write_model(&m, &scene, &IfcOptions::default());
        assert_eq!(text.matches("=IFCSTAIR(").count(), 3, "{text}");
        assert!(text.contains("stair-s0"), "first stair key");
        assert!(text.contains("stair-s1"), "second stair key");
        assert!(text.contains("stair-s2"), "third stair key");
    }

    #[test]
    fn multiple_railings_get_unique_keys() {
        let mut m = ArchModel::default();
        m.push_railing(Railing { path: vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0)], follows: None, ..Railing::default() });
        m.push_railing(Railing { path: vec![Vec2::new(0.0, 1.0), Vec2::new(2.0, 1.0)], follows: None, ..Railing::default() });
        let scene = Scene3d::build(&m);
        let text = write_model(&m, &scene, &IfcOptions::default());
        assert_eq!(text.matches("=IFCRAILING(").count(), 2, "{text}");
        assert!(text.contains("railing-ra0"), "first railing key");
        assert!(text.contains("railing-ra1"), "second railing key");
    }

    #[test]
    fn stairs_and_railings_coexist_in_one_model() {
        let mut m = ArchModel::default();
        m.push_stair(Stair { shape: StairShape::Straight, ..Stair::default() });
        let stair_id = m.stairs[0].id;
        m.push_railing(Railing { path: vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0)], follows: Some(stair_id), ..Railing::default() });
        m.push_railing(Railing { path: vec![Vec2::new(0.0, 1.0), Vec2::new(2.0, 1.0)], follows: None, ..Railing::default() });
        let scene = Scene3d::build(&m);
        let text = write_model(&m, &scene, &IfcOptions::default());
        assert_eq!(text.matches("=IFCSTAIR(").count(), 1, "one stair: {text}");
        assert_eq!(text.matches("=IFCRAILING(").count(), 2, "two railings: {text}");
        assert!(text.contains(".HANDRAIL."), "stair rail is a handrail");
        assert!(text.contains(".GUARDRAIL."), "free-standing rail is a guardrail");
    }

    #[test]
    fn all_three_stair_shapes_in_one_model() {
        let mut m = ArchModel::default();
        m.push_stair(Stair { shape: StairShape::Straight, ..Stair::default() });
        m.push_stair(Stair { shape: StairShape::L, ..Stair::default() });
        m.push_stair(Stair { shape: StairShape::U, ..Stair::default() });
        let scene = Scene3d::build(&m);
        let text = write_model(&m, &scene, &IfcOptions::default());
        assert_eq!(text.matches("=IFCSTAIR(").count(), 3, "{text}");
        assert_eq!(text.matches(".STRAIGHT_RUN_STAIR.").count(), 1, "one straight stair");
        assert_eq!(text.matches(".QUARTER_TURN_STAIR.").count(), 1, "one L stair");
        assert_eq!(text.matches(".HALF_TURN_STAIR.").count(), 1, "one U stair");
    }

    #[test]
    fn a_stair_with_no_railings_exports_only_the_stair() {
        let mut m = ArchModel::default();
        m.push_stair(Stair { shape: StairShape::Straight, ..Stair::default() });
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert_eq!(text.matches("=IFCSTAIR(").count(), 1, "one stair: {text}");
        assert_eq!(text.matches("=IFCRAILING(").count(), 0, "no railings: {text}");
    }

    #[test]
    fn a_railing_with_a_very_small_path() {
        let mut m = ArchModel::default();
        m.push_railing(Railing { path: vec![Vec2::new(0.0, 0.0), Vec2::new(0.01, 0.0)], follows: None, ..Railing::default() });
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert_eq!(text.matches("=IFCRAILING(").count(), 1, "one railing: {text}");
        assert!(text.contains(".GUARDRAIL."), "free-standing rail is a guardrail");
    }
}
