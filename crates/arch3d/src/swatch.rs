//! Swatches (phase 45): a small picture and the average colour of the material a surface shows, and the pictures and
//! symbols in the cells of schedules.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use cadcraft_arch::legend::{LegendRow, picture_column, rows_in};
use cadcraft_doc::arch::{ArchModel, ImageRgba, LINK_SCHEDULE, Schedule, Surface, fnv1a64_hex, read_link, schedule_label};
use cadcraft_doc::{CellDrawing, Drawing, EntityKind, Raster, Rasters};

use crate::{MaterialDef, Scene3d};

/// The side of a swatch's picture, in pixels.
const SIDE: u32 = 96;
/// Most pictures kept made.
const MAX_KEPT: usize = 512;

/// The average colour (sRGB) of a material and its picture, `None` for a plain colour.
type Made = ([u8; 3], Option<Arc<Raster>>);

fn kept() -> &'static Mutex<BTreeMap<String, Made>> {
    static KEPT: OnceLock<Mutex<BTreeMap<String, Made>>> = OnceLock::new();
    KEPT.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// The cell of `surface`'s material: its colour, and its picture under a name in `rasters`. A material whose picture is
/// missing keeps the colour that stands in for it in the 3D view.
fn cell(model: &ArchModel, rasters: &mut Rasters, surface: &Surface) -> CellDrawing {
    let quick = quick_key(model, surface);
    let known = quick.as_ref().and_then(|q| keys().lock().unwrap_or_else(PoisonError::into_inner).get(q).cloned());
    let held = known.and_then(|key| Some((kept().lock().unwrap_or_else(PoisonError::into_inner).get(&key).cloned()?, key)));
    if let Some((made, key)) = held {
        return shown(made, key, rasters);
    }
    let def = crate::paint::surface_def(model, None, surface);
    let files = def.texture.as_deref().map(|k| k.strip_prefix("item:").unwrap_or(k)).and_then(|k| model.image_files.get(k));
    let what = format!("{:?}|{:?}|{:?}|{}", def.texture, def.base_color, def.mean_color, files.map_or(0, |f| f.bytes().len()));
    let key = format!("swatch:{}", fnv1a64_hex(what.as_bytes()));
    let held = kept().lock().unwrap_or_else(PoisonError::into_inner).get(&key).cloned();
    let (fill, picture) = held.unwrap_or_else(|| {
        let made = make(model, &def);
        let mut kept = kept().lock().unwrap_or_else(PoisonError::into_inner);
        if kept.len() >= MAX_KEPT {
            kept.clear();
        }
        kept.insert(key.clone(), made.clone());
        made
    });
    if let Some(q) = quick {
        let mut keys = keys().lock().unwrap_or_else(PoisonError::into_inner);
        if keys.len() >= MAX_KEPT {
            keys.clear();
        }
        keys.insert(q, key.clone());
    }
    shown((fill, picture), key, rasters)
}

/// The names of the pictures made, by what is known of a material without making it.
fn keys() -> &'static Mutex<BTreeMap<String, String>> {
    static KEYS: OnceLock<Mutex<BTreeMap<String, String>>> = OnceLock::new();
    KEYS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// What tells the painted material of a surface from every other, without drawing its pattern: a list of materials looks after
/// every command. `None` for one nobody painted.
fn quick_key(model: &ArchModel, surface: &Surface) -> Option<String> {
    let paint = model.paints.get(&surface.key())?;
    let material = paint.material.as_ref()?;
    let spec = match material {
        cadcraft_doc::arch::MaterialRef::Item(id) => model.materials.get(id),
        _ => None,
    };
    let texture = spec.and_then(|s| s.texture.as_ref());
    let file = texture.and_then(|t| model.image_files.get(t)).map(|f| fnv1a64_hex(f.bytes()));
    let image = texture.and_then(|t| model.images.get(t)).map(|i| (i.width, i.height, fnv1a64_hex(&i.rgba)));
    Some(format!("{surface:?}|{paint:?}|{spec:?}|{file:?}|{image:?}"))
}

/// A cell with this colour and picture, the picture under its name in `rasters`.
fn shown((fill, picture): Made, key: String, rasters: &mut Rasters) -> CellDrawing {
    let picture = picture.map(|p| {
        if rasters.get(&key).is_none() {
            rasters.insert(&key, p);
        }
        key
    });
    CellDrawing { fill: Some(fill), picture, ..CellDrawing::default() }
}

fn make(model: &ArchModel, def: &MaterialDef) -> Made {
    let plain = || srgb([def.base_color[0], def.base_color[1], def.base_color[2]]);
    let Some(key) = &def.texture else { return (plain(), None) };
    let mut scene = Scene3d::default();
    crate::paint::add_images(model, &mut scene, &MaterialDef { texture: Some(key.clone()), ..Default::default() });
    let Some(image) = scene.image(key).filter(|i| i.is_valid()) else { return (plain(), None) };
    let mut small = crate::icon::thumbnail(&square(&image), SIDE);
    let tint = [def.base_color[0], def.base_color[1], def.base_color[2]];
    if tint != [1.0; 3] {
        for px in small.rgba.chunks_exact_mut(4) {
            if let [r, g, b, _] = px {
                [*r, *g, *b] = srgb(std::array::from_fn(|i| linear([*r, *g, *b][i]) * tint[i]));
            }
        }
    }
    let mean = small.mean_srgb();
    (mean, Raster::new(small.width, small.height, small.rgba).map(Arc::new))
}

/// The middle of a picture, as wide as it is high, so that a swatch has no empty margins.
fn square(i: &ImageRgba) -> ImageRgba {
    let (w, h) = (i.width as usize, i.height as usize);
    let n = w.min(h);
    let (x0, y0) = ((w - n) / 2, (h - n) / 2);
    let rows = i.rgba.chunks_exact(w.max(1) * 4).skip(y0).take(n);
    let rgba = rows.flat_map(|row| row.iter().skip(x0 * 4).take(n * 4).copied()).collect();
    let side = u32::try_from(n).unwrap_or(0);
    ImageRgba { width: side, height: side, rgba, ..Default::default() }
}

fn linear(v: u8) -> f32 {
    let v = f32::from(v) / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn srgb(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    })
}

/// What the picture cell of a schedule's `row` shows: a legend's symbol or a material's swatch.
pub fn cell_drawing(model: &ArchModel, rasters: &mut Rasters, row: &LegendRow) -> Option<CellDrawing> {
    match &row.swatch {
        Some(surface) => Some(cell(model, rasters, surface)),
        None => {
            let mut drawing = cadcraft_arch::legend::symbol_drawing(&row.lines)?;
            drawing.ink = row.ink;
            drawing.fill = row.fill;
            drawing.fill_own = row.fill_own;
            Some(drawing)
        }
    }
}

/// Draw the symbols and swatches into the tables of the drawing's legends and lists of materials. A file keeps a
/// table's texts but not what we draw in its cells, so a reader calls this once the model is there.
pub fn draw_cells(d: &mut Drawing) {
    let pictured: Vec<(Schedule, usize)> = d.arch.schedules.iter().filter_map(|s| picture_column(&s.columns).map(|c| (s.clone(), c))).collect();
    let mut rasters = d.rasters.clone();
    for (s, column) in pictured {
        let label = schedule_label(s.id);
        let rows = rows_in(d, &s);
        // A copy of the table has the link too.
        let linked = |e: &cadcraft_doc::Entity| {
            matches!(e.kind, EntityKind::Table(_)) && read_link(&e.common.xdata).is_some_and(|(r, k, _)| r == LINK_SCHEDULE && k == label)
        };
        let tables: Vec<_> = d.model.iter().filter(|e| linked(e)).map(|e| (**e).clone()).collect();
        for mut entity in tables {
            if let EntityKind::Table(t) = &mut entity.kind {
                // The title and the headers come first. Only a table that still has these rows gets their pictures.
                let head = usize::from(t.title) + usize::from(t.header);
                if t.cells.len() != rows.len() + head {
                    continue;
                }
                for (cells, row) in t.cells.iter_mut().skip(head).zip(&rows) {
                    if let Some(cell) = cells.get_mut(column).filter(|c| c.text == row.row.number) {
                        cell.drawing = cell_drawing(&d.arch, &mut rasters, row);
                    }
                }
            }
            d.model.replace(entity);
        }
    }
    d.rasters = rasters;
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{ArchId, MaterialRef, MaterialSpec, Paint, Room};

    fn floor(material: MaterialRef, tint: Option<[u8; 3]>) -> (ArchModel, Surface) {
        let mut m = ArchModel::default();
        m.push_room(Room::default());
        let s = Surface::RoomFloor(ArchId(0));
        let mut paint = Paint { tint, ..Paint::default() };
        paint.material = Some(material);
        m.paints.insert(s.key(), paint);
        (m, s)
    }

    #[test]
    fn a_colour_is_flat_and_a_picture_has_its_own_average_with_the_tint_in_it() {
        let mut rasters = Rasters::default();
        let (m, s) = floor(MaterialRef::Colour([192, 64, 32]), None);
        let c = cell(&m, &mut rasters, &s);
        assert_eq!((c.fill, c.picture), (Some([192, 64, 32]), None));

        let half = [vec![200, 0, 0, 255].repeat(8), vec![100, 0, 0, 255].repeat(8)].concat();
        let (mut m, s) = floor(MaterialRef::Item("x".into()), None);
        m.images.insert("x".into(), ImageRgba::new(4, 4, half));
        let c = cell(&m, &mut rasters, &s);
        assert_eq!(c.fill, Some([150, 0, 0]));
        let picture = rasters.get(c.picture.as_deref().unwrap()).unwrap();
        assert!(picture.width() <= 128 && picture.rgba()[0] == 200);
        m.paints.get_mut(&s.key()).unwrap().tint = Some([128, 128, 128]);
        let tinted = cell(&m, &mut rasters, &s);
        assert!(tinted.fill.unwrap()[0] < 90 && tinted.picture != c.picture, "{:?}", tinted.fill);
    }

    #[test]
    fn a_material_without_its_picture_shows_the_colour_that_stands_in_for_it() {
        let (mut m, s) = floor(MaterialRef::Item("oak".into()), None);
        let mut rasters = Rasters::default();
        assert!(cell(&m, &mut rasters, &s).picture.is_none());
        m.materials
            .insert("oak".into(), MaterialSpec { name: "Oak".into(), colour: [120, 90, 60], texture: Some("lost".into()), ..Default::default() });
        let c = cell(&m, &mut rasters, &s);
        assert_eq!((c.fill, c.picture), (Some([120, 90, 60]), None));
    }
}
