//! Posts and beams.

use super::Ctx;
use crate::step::P;

/// Per post one `IfcColumn` (`.COLUMN.`, key `post/<n>`, name `post-pt<n>`), then per beam one `IfcBeam`
/// (`.BEAM.`, key `beam/<n>`, name `beam-bm<n>`), each in its level's storey. One that built no mesh
/// is left out.
pub(super) fn emit(ctx: &mut Ctx) {
    let posts = ctx.model.posts.iter().map(|p| ("post", "pt", p.id, p.level));
    let beams = ctx.model.beams.iter().map(|b| ("beam", "bm", b.id, b.level));
    for (kind, prefix, id, level) in posts.chain(beams) {
        let meshes = ctx.pieces.get(kind, id).to_vec();
        if meshes.is_empty() {
            continue;
        }
        let (class, ty) = if kind == "post" { ("IfcColumn", "COLUMN") } else { ("IfcBeam", "BEAM") };
        let slot = ctx.storey_for(level);
        ctx.element(class, &format!("{kind}/{}", id.0), &format!("{kind}-{prefix}{}", id.0), slot, &meshes, vec![P::Null, P::Enum(ty)]);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{IfcOptions, write_model};
    use cadcraft_arch3d::Scene3d;
    use cadcraft_doc::arch::{ArchModel, Beam, Post};
    use cadcraft_geom::Vec2;

    #[test]
    fn posts_are_columns_and_beams_are_beams_in_ifc_and_named_in_gltf() {
        let mut m = ArchModel::default();
        m.push_post(Post::default());
        m.push_post(Post { at: Vec2::new(3.0, 0.0), material: Some("#804020".into()), ..Post::default() });
        m.push_beam(Beam { end: Vec2::new(3.0, 0.0), ..Beam::default() });
        // Too thin to build: it is not exported either.
        m.push_beam(Beam { width: 0.0, ..Beam::default() });
        let scene = Scene3d::build(&m);
        let text = write_model(&m, &scene, &IfcOptions::default());
        for (name, class, end) in
            [("post-pt0", "=IFCCOLUMN(", ",$,.COLUMN.);"), ("post-pt1", "=IFCCOLUMN(", ",$,.COLUMN.);"), ("beam-bm0", "=IFCBEAM(", ",$,.BEAM.);")]
        {
            let line = text.lines().find(|l| l.contains(&format!("'{name}'"))).unwrap_or_default();
            assert!(line.contains(class) && line.ends_with(end), "{name}: {line}");
        }
        assert_eq!((text.matches("=IFCCOLUMN(").count(), text.matches("=IFCBEAM(").count()), (2, 1));
        assert_eq!(crate::glb::node_names(&scene), ["post-pt0", "post-pt1", "beam-bm0"]);
    }
}
