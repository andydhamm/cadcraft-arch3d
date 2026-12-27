//! Light fixtures in the plan (phase 10): the symbol (`arch::light::plan_symbol`) of each fixture of the
//! shown level on the AIA/NCS electrical lighting layer `E-LITE`, tagged with the fixture's handle.

use cadcraft_color::Color;
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::light_handle;

use crate::DisplayList;
use crate::arch::{arch_layer_skipped, layer_transparency, on_layer, on_shown_level, push_polyline_with_transparency};

/// The layer fixture symbols are drawn on.
pub(crate) const LIGHT_LAYER: &str = "E-LITE";

/// Append the plan symbol of every fixture on the shown level to `list`.
pub(crate) fn push_lights(d: &Drawing, list: &mut DisplayList, plotting: bool) {
    if d.arch.lights.is_empty() || arch_layer_skipped(d, LIGHT_LAYER, plotting) {
        return;
    }
    // Colour 2 (yellow) when the drawing has no E-LITE layer of its own.
    let ink = crate::ink(Color::ByLayer, d.layer(LIGHT_LAYER).map(|l| l.color).unwrap_or(Color::Index(2)), Color::Index(2));
    let transparency = layer_transparency(d, LIGHT_LAYER);
    for f in d.arch.lights.iter().filter(|f| on_shown_level(d, f.level)) {
        for sym in cadcraft_arch::light::plan_symbol(f) {
            if sym.len() >= 2 && sym.iter().all(|p| p.is_finite()) {
                push_polyline_with_transparency(list, light_handle(f.id), &ink, &sym, transparency);
            }
        }
    }
    on_layer(d, list, plotting, LIGHT_LAYER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, build_arch};
    use cadcraft_doc::arch::{ArchId, LightFixture, LightKind};
    use cadcraft_geom::Vec2;

    #[test]
    fn a_plan_shows_the_lights_of_its_own_level() {
        let mut d = Drawing::new_metric();
        let strip = |id: u32, level: u32| LightFixture {
            level,
            kind: LightKind::Strip,
            path: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0)],
            ..LightFixture::new(ArchId(id), "LED strip", Vec2::new(0.0, 0.0))
        };
        let pot = |id: u32, level: u32| LightFixture { level, ..LightFixture::new(ArchId(id), "Recessed pot light", Vec2::new(1.0, 1.0)) };
        d.arch.lights = vec![strip(0, 0), strip(1, 1), pot(2, 0), pot(3, 1)];
        for (shown, want) in [(None, vec![0, 1, 2, 3]), (Some(0), vec![0, 2]), (Some(1), vec![1, 3]), (Some(2), vec![])] {
            d.arch.plan_level = shown;
            let list = build_arch(&d, &Options::default(), false);
            let drawn: Vec<u32> = (0..4).filter(|i| list.prims.iter().any(|p| p.handle == light_handle(ArchId(*i)))).collect();
            assert_eq!(drawn, want, "the plan of {shown:?}");
        }
    }
}
