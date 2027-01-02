//! Roofs (phase 12).

use super::Ctx;
use super::guid::global_id;
use crate::step::{P, Ref};
use cadcraft_arch::frame::Framed;
use cadcraft_arch::plan::framing::NOTICE;
use cadcraft_doc::arch::ArchId;

/// One `IfcRoof` (key `roof/<n>`, no body of its own) per roof, aggregating (`IfcRelAggregates`,
/// `rel/aggregates/roof/<n>`) one `IfcSlab` (`.ROOF.`, key `roofplane/<n>/<i>`) per roof-plane mesh
/// and one `IfcCovering` (`.CLADDING.`, keys `fascia/<n>`, `rake/<n>` and `soffit/<n>`) for its fascia, its
/// rake boards and its soffit, all in the roof's level storey (the `IfcRoof` is contained; its parts are not).
pub(super) fn emit(ctx: &mut Ctx) {
    let mut ids: Vec<ArchId> = ctx.pieces.ids("roof");
    for kind in ["fascia", "rake", "soffit"] {
        for id in ctx.pieces.ids(kind) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    for roof in &ctx.model.roofs {
        if !roof.planes.is_empty() && !ids.contains(&roof.id) {
            ids.push(roof.id);
        }
    }
    for id in ids {
        let n = id.0;
        let slot = match ctx.model.roofs.iter().find(|r| r.id == id) {
            Some(r) => ctx.storey_for(r.level),
            None => ctx.storeys.len().saturating_sub(1),
        };
        let z0 = ctx.storeys.get(slot).map_or(0.0, |s| s.elevation);
        let roof = ctx.element("IfcRoof", &format!("roof/{n}"), &format!("roof-r{n}"), slot, &[], vec![P::Null, P::Enum("NOTDEFINED")]);
        // Pset_RoofCommon carries Status for an IfcRoof.
        if ctx.model.roof(id).is_some() {
            ctx.status_pset("Pset_RoofCommon", "roof", id, &format!("roof/{n}"), &[roof]);
        }
        let mut parts: Vec<Ref> = Vec::new();
        let planes = ctx.pieces.get("roof", id).to_vec();
        for (i, mesh) in planes.iter().enumerate() {
            parts.push(part(ctx, "IfcSlab", &format!("roofplane/{n}/{i}"), &format!("roof-r{n}p{i}"), slot, z0, &[*mesh], "ROOF"));
        }
        for kind in ["fascia", "rake", "soffit"] {
            let meshes = ctx.pieces.get(kind, id).to_vec();
            if !meshes.is_empty() {
                parts.push(part(ctx, "IfcCovering", &format!("{kind}/{n}"), &format!("roof-r{n}-{kind}"), slot, z0, &meshes, "CLADDING"));
            }
        }
        // Parapets and the upright gables of a Dutch gable, then the parapets' capping.
        let parapet = ctx.model.roof(id).is_some_and(|r| r.shape.parapet.is_some());
        for (i, mesh) in ctx.pieces.get("roofwall", id).to_vec().into_iter().enumerate() {
            let kind = if parapet { "PARAPET" } else { "NOTDEFINED" };
            parts.push(part(ctx, "IfcWall", &format!("roofwall/{n}/{i}"), &format!("roof-r{n}-wall-{i}"), slot, z0, &[mesh], kind));
        }
        let caps = ctx.pieces.get("roofcap", id).to_vec();
        if !caps.is_empty() {
            parts.push(part(ctx, "IfcCovering", &format!("roofcap/{n}"), &format!("roof-r{n}-cap"), slot, z0, &caps, "CLADDING"));
        }
        for (i, mesh) in ctx.pieces.get("rooftrim", id).to_vec().into_iter().enumerate() {
            // A painted part is named after its paint: `paint:roof/r0/gutter`.
            let part_name = mesh.material.rsplit('/').next().unwrap_or(&mesh.material).trim_start_matches("fascia-");
            let name = format!("roof-r{n}-{part_name}");
            parts.push(part(ctx, "IfcMember", &format!("rooftrim/{n}/{i}"), &name, slot, z0, &[mesh], "NOTDEFINED"));
        }
        // One member per piece of the roof's frame, not one per merged mesh.
        let roof_members = if !ctx.pieces.get("roofframe", id).is_empty() { ctx.frame.roof(id).map(|m| m.to_vec()) } else { None };
        if let Some(members) = roof_members {
            parts.extend(super::boards::piece_members(ctx, "roofframe", Framed::Roof, id, slot, &members));
        }
        ctx.rel("IfcRelAggregates", &format!("rel/aggregates/roof/{n}"), vec![P::Ref(roof), P::refs(&parts)]);
    }
    dormers(ctx);
}

/// One `IfcRoof` (key `dormer/<n>`, name `dormer-dm<n>`) per dormer that stands, aggregating its roof
/// (`IfcSlab`), its walls (`IfcWall`) and its window (`IfcWindow`); a skylight is an `IfcWindow` of its own.
fn dormers(ctx: &mut Ctx) {
    let model = ctx.model;
    for d in &model.dormers {
        let n = d.id.0;
        let slot = ctx.storey_for(d.level);
        let z0 = ctx.storeys.get(slot).map_or(0.0, |s| s.elevation);
        let [roof, walls, window] = ["dormerroof", "dormerwall", "dormerwindow"].map(|k| ctx.pieces.get(k, d.id).to_vec());
        let size = |ctx: &mut Ctx, name: &str, key: &str, meshes: &[&cadcraft_arch3d::Mesh], contained: bool| {
            let numbers = [P::Null, P::Real(d.window_height), P::Real(if d.kind.key() == "skylight" { d.width } else { d.window_width })];
            let mut tail: Vec<P> = numbers.to_vec();
            tail.extend([P::Enum(if contained { "SKYLIGHT" } else { "WINDOW" }), P::Enum("NOTDEFINED"), P::Null]);
            if contained {
                return ctx.element("IfcWindow", key, name, slot, meshes, tail);
            }
            let placement = ctx.placement_in_storey(slot);
            let body = ctx.body(meshes, z0).map_or(P::Null, P::Ref);
            let mut params = vec![P::str(global_id(key)), P::Null, P::str(name), P::Null, P::Null, P::Ref(placement), body];
            params.extend(tail);
            ctx.w.add("IfcWindow", params)
        };
        let frame = ctx.pieces.get("dormerframe", d.id).to_vec();
        if roof.is_empty() && frame.is_empty() {
            if !window.is_empty() {
                size(ctx, &format!("skylight-dm{n}"), &format!("dormer/{n}"), &window, true);
            }
            continue;
        }
        let whole = ctx.element("IfcRoof", &format!("dormer/{n}"), &format!("dormer-dm{n}"), slot, &[], vec![P::Null, P::Enum("NOTDEFINED")]);
        let mut parts: Vec<Ref> = Vec::new();
        if !roof.is_empty() {
            parts.push(part(ctx, "IfcSlab", &format!("dormerroof/{n}"), &format!("dormer-dm{n}-roof"), slot, z0, &roof, "ROOF"));
        }
        let trim = ctx.pieces.get("dormertrim", d.id).to_vec();
        if !trim.is_empty() {
            parts.push(part(ctx, "IfcCovering", &format!("dormertrim/{n}"), &format!("dormer-dm{n}-trim"), slot, z0, &trim, "CLADDING"));
        }
        for (i, mesh) in walls.into_iter().enumerate() {
            let (key, name) = (format!("dormerwall/{n}/{i}"), format!("dormer-dm{n}-wall-{i}"));
            parts.push(part(ctx, "IfcWall", &key, &name, slot, z0, &[mesh], "SOLIDWALL"));
        }
        if !window.is_empty() {
            parts.push(size(ctx, &format!("dormer-dm{n}-window"), &format!("dormerwindow/{n}"), &window, false));
        }
        for (i, mesh) in frame.into_iter().enumerate() {
            let name = crate::glb::board_name(&mesh.material, d.id).unwrap_or_default();
            let ty = super::boards::member_type(&mesh.material);
            parts.push(part(ctx, "IfcMember", &format!("dormerframe/{n}/{i}"), &name, slot, z0, &[mesh], ty));
        }
        ctx.rel("IfcRelAggregates", &format!("rel/aggregates/dormer/{n}"), vec![P::Ref(whole), P::refs(&parts)]);
    }
}

/// A product that is a part (not contained in the storey): placement, body, `Tag $`, predefined type.
#[allow(clippy::too_many_arguments)]
fn part(ctx: &mut Ctx, entity: &str, key: &str, name: &str, slot: usize, z0: f64, meshes: &[&cadcraft_arch3d::Mesh], kind: &'static str) -> Ref {
    let placement = ctx.placement_in_storey(slot);
    let body = ctx.body(meshes, z0).map_or(P::Null, P::Ref);
    let about = if key.starts_with("roofframe/") || key.starts_with("dormerframe/") { P::str(NOTICE) } else { P::Null };
    let params = vec![P::str(global_id(key)), P::Null, P::str(name), about, P::Null, P::Ref(placement), body, P::Null, P::Enum(kind)];
    ctx.w.add(entity, params)
}

#[cfg(test)]
mod tests {
    use super::super::{IfcOptions, write_model};
    use cadcraft_arch3d::Scene3d;
    use cadcraft_doc::arch::{ArchModel, Roof, RoofPlane};
    use cadcraft_geom::Vec2;

    fn plane(y0: f64, y1: f64) -> RoofPlane {
        RoofPlane {
            base_edge: [0.0, y0, 10.0, y0],
            ring: vec![Vec2::new(0.0, y0), Vec2::new(10.0, y0), Vec2::new(10.0, y1), Vec2::new(0.0, y1)],
            slope: 0.5,
            eave_z: 2.4,
            thickness: 0.04,
            fascia_depth: 0.15,
            soffit_depth: 0.1,
            overhang: 0.4,
            ..Default::default()
        }
    }

    fn export(fascia: bool) -> String {
        let mut m = ArchModel::default();
        let mut roof = Roof { level: 0, fascia, soffit: fascia, ..Roof::default() };
        roof.planes.push(plane(0.0, 4.0));
        roof.planes.push(plane(8.0, 4.0));
        m.push_roof(roof);
        write_model(&m, &Scene3d::build(&m), &IfcOptions::default())
    }

    #[test]
    fn a_dormer_is_a_roof_with_its_walls_and_window() {
        use cadcraft_doc::arch::{Dormer, DormerKind};
        let mut m = ArchModel::default();
        let long = RoofPlane { slope: 1.0, overhang: 0.0, ..plane(0.0, 6.0) };
        m.push_roof(Roof { planes: vec![long], fascia: false, soffit: false, ..Roof::default() });
        m.push_dormer(Dormer { at: Vec2::new(3.0, 1.0), ..Dormer::default() });
        m.push_dormer(Dormer { at: Vec2::new(8.0, 1.0), ..Dormer::of(DormerKind::Skylight) });
        let scene = Scene3d::build(&m);
        let text = write_model(&m, &scene, &IfcOptions::default());
        // dm0's walls are three pieces (two cheeks and the front); the skylight has none.
        assert_eq!((text.matches("=IFCROOF(").count(), text.matches("=IFCWALL(").count(), text.matches("=IFCWINDOW(").count()), (2, 3, 2), "{text}");
        assert!(text.contains(",.SKYLIGHT.,.NOTDEFINED.,$);") && text.contains(",.WINDOW.,.NOTDEFINED.,$);"), "{text}");
        let names = crate::glb::node_names(&scene);
        for name in ["dormer-dm0", "dormer-dm0-wall-0", "dormer-dm0-glass", "dormer-dm1-frame"] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
        }
    }

    #[test]
    fn a_marked_roof_carries_its_status() {
        use cadcraft_doc::arch::ObjectStatus;
        let mut m = ArchModel::default();
        let mut roof = Roof { level: 0, fascia: false, soffit: false, ..Roof::default() };
        roof.planes.push(plane(0.0, 4.0));
        roof.planes.push(plane(8.0, 4.0));
        m.push_roof(roof);
        m.set_status("roof", cadcraft_doc::arch::ArchId(0), Some(ObjectStatus::New));
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert!(text.contains("'Pset_RoofCommon'"), "{text}");
        assert!(!text.contains("'CADCraft_Status'"), "a roof uses the standard set: {text}");
        assert!(text.contains("IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('NEW')),#"), "{text}");
    }

    #[test]
    fn a_roof_aggregates_one_slab_per_plane() {
        let text = export(false);
        assert_eq!(text.matches("=IFCROOF(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCSLAB(").count(), 2, "{text}");
        assert!(text.contains(",$,.ROOF.);"), "{text}");
        assert!(text.contains(",$,.NOTDEFINED.);"), "{text}");
        assert_eq!(text.matches("=IFCRELCONTAINEDINSPATIALSTRUCTURE(").count(), 1, "only the roof is contained");
    }

    #[test]
    fn roof_planes_are_named_like_the_glb_nodes() {
        let text = export(false);
        let n = text.split("'roof-r").nth(1).map(|s| s.chars().take_while(char::is_ascii_digit).collect::<String>()).unwrap_or_default();
        assert!(!n.is_empty(), "{text}");
        assert!(text.contains(&format!("'roof-r{n}p0'")) && text.contains(&format!("'roof-r{n}p1'")), "{text}");
    }

    #[test]
    fn fascia_and_soffit_are_cladding_parts() {
        let text = export(true);
        assert!(text.contains("-fascia'") && text.contains("-rake'") && text.contains("-soffit'"), "{text}");
        assert_eq!(text.matches("=IFCCOVERING(").count(), 3, "{text}");
        assert_eq!(text.matches(",$,.CLADDING.);").count(), 3, "{text}");
        assert_eq!(text.matches("=IFCRELCONTAINEDINSPATIALSTRUCTURE(").count(), 1, "{text}");
    }

    #[test]
    fn no_roofs_produces_no_roof_entities() {
        let m = ArchModel::default();
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert_eq!(text.matches("=IFCROOF(").count(), 0, "{text}");
        assert_eq!(text.matches("=IFCSLAB(").count(), 0, "{text}");
        assert_eq!(text.matches("=IFCCOVERING(").count(), 0, "{text}");
    }

    #[test]
    fn multiple_roofs_get_separate_ifc_entities() {
        let mut m = ArchModel::default();
        let mut roof1 = Roof { level: 0, ..Roof::default() };
        roof1.planes.push(plane(0.0, 4.0));
        m.push_roof(roof1);
        let mut roof2 = Roof { level: 0, ..Roof::default() };
        roof2.planes.push(plane(0.0, 4.0));
        m.push_roof(roof2);
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert_eq!(text.matches("=IFCROOF(").count(), 2, "{text}");
        assert_eq!(text.matches("=IFCSLAB(").count(), 2, "{text}");
        // 3 base aggregations (project->site, site->building, building->storey) + 2 roof aggregations
        assert_eq!(text.matches("=IFCRELAGGREGATES(").count(), 5, "{text}");
    }

    #[test]
    fn roof_with_no_planes_produces_no_mesh_entities() {
        let mut m = ArchModel::default();
        let roof = Roof { level: 0, ..Roof::default() };
        m.push_roof(roof);
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert_eq!(text.matches("=IFCROOF(").count(), 0, "{text}");
        assert_eq!(text.matches("=IFCSLAB(").count(), 0, "{text}");
    }

    #[test]
    fn single_plane_roof() {
        let mut m = ArchModel::default();
        let mut roof = Roof { level: 0, ..Roof::default() };
        roof.planes.push(plane(0.0, 4.0));
        m.push_roof(roof);
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert_eq!(text.matches("=IFCROOF(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCSLAB(").count(), 1, "{text}");
        // 3 base aggregations (project->site, site->building, building->storey) + 1 roof aggregation
        assert_eq!(text.matches("=IFCRELAGGREGATES(").count(), 4, "{text}");
    }

    #[test]
    fn roof_with_many_planes() {
        let mut m = ArchModel::default();
        let mut roof = Roof { level: 0, ..Roof::default() };
        for i in 0..10 {
            let y0 = i as f64 * 2.0;
            let y1 = y0 + 1.0;
            roof.planes.push(plane(y0, y1));
        }
        m.push_roof(roof);
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert_eq!(text.matches("=IFCROOF(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCSLAB(").count(), 10, "{text}");
    }

    #[test]
    fn roof_with_fascia_but_no_soffit() {
        let mut m = ArchModel::default();
        let mut roof = Roof { level: 0, fascia: true, soffit: false, ..Roof::default() };
        roof.planes.push(plane(0.0, 4.0));
        roof.planes.push(plane(8.0, 4.0));
        m.push_roof(roof);
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert_eq!(text.matches("=IFCCOVERING(").count(), 2, "{text}");
        assert!(text.contains("-fascia'"), "{text}");
        assert!(!text.contains("-soffit'"), "{text}");
    }

    #[test]
    fn roof_with_soffit_but_no_fascia() {
        let mut m = ArchModel::default();
        let mut roof = Roof { level: 0, fascia: false, soffit: true, ..Roof::default() };
        roof.planes.push(plane(0.0, 4.0));
        roof.planes.push(plane(8.0, 4.0));
        m.push_roof(roof);
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        assert_eq!(text.matches("=IFCCOVERING(").count(), 1, "{text}");
        assert!(text.contains("-soffit'"), "{text}");
        assert!(!text.contains("-fascia'"), "{text}");
    }
}
