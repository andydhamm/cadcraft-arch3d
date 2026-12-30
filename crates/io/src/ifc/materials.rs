//! Materials for the IFC export: a glass wall association and the material definitions it needs, and the layers of the
//! walls whose type rules them.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{LayerFunction, LayeredPart, WallLayer, WallPart};

use super::Ctx;
use crate::step::{P, Ref};

/// One glass material and one `IfcRelAssociatesMaterial` for every wall that is a glass wall or
/// has a glass upper split. The rest of the export stays byte-for-byte unchanged when there is no
/// glass in the model.
pub(super) fn emit(ctx: &mut Ctx) {
    let layered = emit_layers(ctx);
    let glass = ctx.model.walls.iter().filter(|w| (w.is_glass() || w.upper_is_glass()) && !layered.contains(&w.id.0));
    let refs: Vec<_> = glass.filter_map(|w| ctx.walls.get(&w.id.0).copied()).collect();
    if refs.is_empty() {
        return;
    }
    let material = ctx.w.add("IfcMaterial", vec![P::str("Glass"), P::Null, P::str("Glass")]);
    ctx.w.add("IfcRelAssociatesMaterial", vec![P::str("material/glass"), P::Null, P::Null, P::Null, P::refs(&refs), P::Ref(material)]);
}

/// The layers of the walls that have some: one `IfcMaterialLayerSet` for each type, from outside to inside, for its walls of
/// one type from floor to top; an `IfcMaterialConstituentSet` for the layers of both parts of each kind of split wall, as a
/// wall can have one set only. Answers the numbers of those walls. R-values are not in it: they are what someone typed in,
/// in a unit the drawing does not know.
fn emit_layers(ctx: &mut Ctx) -> Vec<u32> {
    let model = ctx.model;
    let mut whole: BTreeMap<&str, (LayeredPart, Vec<Ref>)> = BTreeMap::new();
    let mut parted: BTreeMap<String, (Vec<LayeredPart>, bool, Vec<Ref>)> = BTreeMap::new();
    let mut done = Vec::new();
    for w in &model.walls {
        let parts = model.layered_parts(w);
        let (Some(first), Some(r)) = (parts.first(), ctx.walls.get(&w.id.0).copied()) else { continue };
        done.push(w.id.0);
        if first.part == WallPart::Whole {
            whole.entry(first.ty.name.as_str()).or_insert_with(|| (*first, Vec::new())).1.push(r);
        } else {
            let kind = parts.iter().map(|p| format!("{}: {}", p.part.key(), p.ty.name)).chain(w.upper_is_glass().then(|| "glass".to_string()));
            parted.entry(kind.collect::<Vec<_>>().join(", ")).or_insert_with(|| (parts.clone(), w.upper_is_glass(), Vec::new())).2.push(r);
        }
    }
    let mut materials: BTreeMap<String, Ref> = BTreeMap::new();
    let mut material = |ctx: &mut Ctx, name: &str| {
        *materials.entry(name.to_string()).or_insert_with(|| ctx.w.add("IfcMaterial", vec![P::str(name), P::Null, P::Null]))
    };
    for (name, (part, walls)) in whole {
        let layers: Vec<Ref> = part
            .ty
            .layers
            .iter()
            .map(|l| {
                let of = material(ctx, &l.material);
                // Whether the air in a gap moves is not known.
                let ventilated = if l.role() == LayerFunction::Air { P::Enum("U") } else { P::Null };
                let label = if l.name.is_empty() { P::Null } else { P::str(l.name.as_str()) };
                let layer = vec![P::Ref(of), P::Real(l.thickness), ventilated, label, P::Null, P::str(category(l)), P::Null];
                ctx.w.add("IfcMaterialLayer", layer)
            })
            .collect();
        let set = ctx.w.add("IfcMaterialLayerSet", vec![P::refs(&layers), P::str(name), P::str("from outside to inside")]);
        ctx.rel("IfcRelAssociatesMaterial", &format!("rel/layers/{name}"), vec![P::refs(&walls), P::Ref(set)]);
    }
    for (name, (parts, glass, walls)) in parted {
        let mut pieces = Vec::new();
        for p in &parts {
            for (i, l) in p.ty.layers.iter().enumerate() {
                let of = material(ctx, &l.material);
                let label = format!("{} {}: {}, {} mm", p.part.key(), i + 1, l.label(), (l.thickness * 1e4).round() / 10.0);
                pieces.push(ctx.w.add("IfcMaterialConstituent", vec![P::str(label), P::Null, P::Ref(of), P::Null, P::str(category(l))]));
            }
        }
        if glass {
            let of = material(ctx, "Glass");
            pieces.push(ctx.w.add("IfcMaterialConstituent", vec![P::str("above: Glass"), P::Null, P::Ref(of), P::Null, P::Null]));
        }
        let set = ctx.w.add("IfcMaterialConstituentSet", vec![P::str(name.as_str()), P::str("each part from outside to inside"), P::refs(&pieces)]);
        ctx.rel("IfcRelAssociatesMaterial", &format!("rel/layers/{name}"), vec![P::refs(&walls), P::Ref(set)]);
    }
    done
}

/// What a layer is for, in the words the format suggests.
fn category(l: &WallLayer) -> &'static str {
    match l.role() {
        LayerFunction::Structure => "LoadBearing",
        LayerFunction::Insulation => "Insulation",
        LayerFunction::Finish => "Finish",
        LayerFunction::Sheathing => "Sheathing",
        LayerFunction::Air => "Air",
        LayerFunction::Board => "Inner finish",
    }
}

#[cfg(test)]
mod tests {
    use super::super::{IfcOptions, write_model};
    use cadcraft_arch3d::Scene3d;
    use cadcraft_doc::arch::{ArchModel, Wall};
    use cadcraft_geom::Vec2;

    #[test]
    fn glass_wall_has_an_ifcmaterial_glass_association() {
        let mut model = ArchModel::default();
        model.push_wall(Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(3.0, 0.0),
            thickness: 0.2,
            height: 2.4,
            wall_type: "Glass".into(),
            ..Wall::default()
        });
        let text = write_model(&model, &Scene3d::build(&model), &IfcOptions::default());
        assert!(text.contains("IFCMATERIAL('Glass'"), "{text}");
        assert!(text.contains("IFCRELASSOCIATESMATERIAL"), "{text}");
        assert!(text.contains("'material/glass'"), "{text}");
    }

    #[test]
    fn layers_go_out_as_one_set_for_each_type_and_both_parts_of_a_split_wall_as_constituents() {
        use cadcraft_doc::arch::{BelowPart, LayerFunction, WallLayer, WallType};
        let layer =
            |material: &str, thickness, function| WallLayer { material: material.into(), thickness, function: Some(function), ..Default::default() };
        let mut m = ArchModel::default();
        let studs =
            vec![layer("brick", 0.09, LayerFunction::Finish), layer("air", 0.02, LayerFunction::Air), layer("wood", 0.09, LayerFunction::Structure)];
        m.types.push(WallType { name: "Mine".into(), layers: studs.clone(), rules: true, ..Default::default() });
        m.types.push(WallType {
            name: "Base".into(),
            layers: vec![layer("concrete", 0.3, LayerFunction::Structure)],
            rules: true,
            ..Default::default()
        });
        let below = Some(BelowPart { wall_type: "Base".into(), height: 0.8 });
        m.types.push(WallType { name: "On a base".into(), layers: studs, rules: true, below, ..Default::default() });
        for (y, name) in [(0.0, "Mine"), (2.0, "Mine"), (4.0, "On a base"), (6.0, "Exterior")] {
            let mut w = Wall::new(Vec2::new(0.0, y), Vec2::new(4.0, y), 0.2);
            w.wall_type = name.into();
            m.follow_type(&mut w);
            m.push_wall(w);
        }
        let text = write_model(&m, &Scene3d::build(&m), &IfcOptions::default());
        let count = |what: &str| text.matches(what).count();
        assert_eq!((count("=IFCMATERIALLAYERSET("), count("=IFCMATERIALLAYER("), count("=IFCMATERIALCONSTITUENTSET(")), (1, 3, 1), "{text}");
        assert_eq!((count("=IFCMATERIALCONSTITUENT("), count("=IFCMATERIAL("), count("=IFCRELASSOCIATESMATERIAL(")), (4, 4, 2), "{text}");
        assert!(text.contains(",0.09,$,$,$,'Finish',$)") && text.contains(",0.02,.U.,$,$,'Air',$)"), "{text}");
        assert!(text.contains("'from outside to inside'"));
        m.types.iter_mut().for_each(|t| t.rules = false);
        assert!(!write_model(&m, &Scene3d::build(&m), &IfcOptions::default()).contains("IFCMATERIAL"));
    }
}
