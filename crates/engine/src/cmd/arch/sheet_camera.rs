//! A saved camera's render placed on a sheet (phase 21).

use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};

use cadcraft_arch3d::camera::{Camera, FullCamera, Orbit};
use cadcraft_doc::Handle;
use cadcraft_doc::arch::sheet::Sheet;
use cadcraft_doc::arch::{Camera3d, CameraKind, LINK_SHEET_IMAGE, SheetSource, SheetView, read_link, set_link};
use cadcraft_geom::Vec3;
use serde_json::{Value, json};

use crate::Session;
use crate::cmd::arch::look::{effective_look, effective_sun_dir};
use crate::cmd::arch::render::{FinalMode, PathParams, RenderRequest, SunChoice, render_hooks};
use crate::cmd::bad;
use crate::cmd::file::base64_encode;
use crate::error::Result;

fn sanitize_sheet_image_name(s: &str) -> String {
    let safe: String = s.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).collect();
    if safe.is_empty() { "sheet".to_string() } else { safe }
}

/// The name of the image of view `number` on a sheet.
pub(super) fn image_name(sheet: &str, number: u32) -> String {
    format!("sheet-{}-{number}.png", sanitize_sheet_image_name(sheet))
}

/// A name for the image of picture `number` of `sheet` that no other image has: the names of two sheets can come to the same
/// letters, and an image is one for all that name it.
pub(super) fn own_image_name(d: &cadcraft_doc::Drawing, sheet: &str, number: u32) -> String {
    let base = image_name(sheet, number);
    let mine = |e: &cadcraft_doc::Entity| {
        cadcraft_doc::arch::read_link(&e.common.xdata).is_some_and(|(r, k, n)| r == LINK_SHEET_IMAGE && n == number && k.eq_ignore_ascii_case(sheet))
    };
    let used: std::collections::BTreeSet<String> = d
        .layouts
        .iter()
        .flat_map(|l| l.entities.iter())
        .chain(d.model.iter())
        .filter(|e| !mine(e))
        .filter_map(|e| if let cadcraft_doc::EntityKind::Image(i) = &e.kind { Some(i.path.to_ascii_lowercase()) } else { None })
        .collect();
    let stem = base.trim_end_matches(".png");
    std::iter::once(base.clone())
        .chain((2..=used.len() + 2).map(|i| format!("{stem}-{i}.png")))
        .find(|n| !used.contains(&n.to_ascii_lowercase()))
        .unwrap_or_else(|| base.clone())
}

pub(super) fn camera_from_saved(c: &Camera3d) -> Result<Camera> {
    match c.kind {
        CameraKind::Orbit | CameraKind::Overview => {
            let target = c.target.unwrap_or([0.0; 3]);
            let azimuth = c.azimuth_deg.unwrap_or(0.0);
            let elevation = c.elevation_deg.unwrap_or(30.0);
            let distance = c.distance.unwrap_or(10.0);
            let fov = c.fov_deg.unwrap_or(45.0);
            let target_vec = Vec3::new(target[0], target[1], target[2]);
            Ok(Camera::Orbit(Orbit::new(target_vec, azimuth, elevation, distance, fov)))
        }
        CameraKind::Full => {
            let eye_x = c.eye.as_ref().map_or(0.0, |e| e[0]);
            let eye_y = c.eye.as_ref().map_or(0.0, |e| e[1]);
            let eye = Vec3::new(eye_x, eye_y, c.eye_height.unwrap_or(1.6));
            let target = c.target.unwrap_or([0.0; 3]);
            let fov = c.fov_deg.unwrap_or(45.0);
            let target_vec = Vec3::new(target[0], target[1], target[2]);
            Ok(Camera::Full(FullCamera::new(eye, target_vec, fov)))
        }
    }
}

fn render_request_for_camera<'a>(doc: &'a cadcraft_doc::Drawing, saved: &'a Camera3d, pixels: [u32; 2], out: PathBuf) -> Result<RenderRequest<'a>> {
    let camera = camera_from_saved(saved)?;
    let mut look = effective_look(&doc.arch, Some(saved));
    let sun_dir = effective_sun_dir(&doc.arch, &look, None);
    let sun = if !look.sun.on {
        SunChoice::Off
    } else {
        match sun_dir {
            Some(d) if d[2] > 0.0 => SunChoice::Dir(d),
            _ => SunChoice::Default,
        }
    };
    let req = RenderRequest::new(doc, Some(camera), (pixels[0], pixels[1]), Some(out), false, sun, "shaded".into(), false, 8, Vec::new())
        .with_light_set(look.light_set.clone())
        .with_final(FinalMode::default(), PathParams::default())
        .with_look(look, sun_dir);
    Ok(req)
}

/// Place the render of the camera view `view` on the sheet's layout; the image's name when one is made.
/// The temporary PNG a sheet camera renders into. The web build has no renderer for it: an error there.
#[cfg(not(target_arch = "wasm32"))]
fn render_target(sheet_name: &str, number: &str) -> Result<PathBuf> {
    // The clock alone can repeat for two renders at once, which would then share (and remove) one file.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let process = std::process::id();
    let mut path = std::env::temp_dir();
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    path.push(format!("cadcraft-sheet-camera-{sheet_name}-{stamp}-{process}-{serial}-{number}.png"));
    Ok(path)
}

#[cfg(target_arch = "wasm32")]
fn render_target(_sheet_name: &str, _number: &str) -> Result<PathBuf> {
    Err(bad("sheet-camera", "3D images on sheets need the desktop app or cadcraft-cli's renderer"))
}

pub(crate) fn place_camera_image(s: &mut Session, layout: &str, sheet: &str, view: &SheetView) -> Result<Option<String>> {
    let SheetSource::Camera { name, width, pixels } = &view.source else {
        return Ok(None);
    };
    let name = name.trim();
    if name.is_empty() {
        return Err(bad("sheet-camera", "`camera` is empty"));
    }
    if !width.is_finite() || *width <= 0.0 {
        return Err(bad("sheet-camera", "`camera.width` must be finite and greater than zero"));
    }
    let [w, h] = *pixels;
    if !(16..=4096).contains(&w) || !(16..=4096).contains(&h) {
        return Err(bad("sheet-camera", "`camera.pixels` must have each side between 16 and 4096"));
    }
    let hooks = render_hooks().ok_or_else(|| bad("sheet-camera", "3D images on sheets need the desktop app or cadcraft-cli's renderer"))?;
    let doc = s.doc()?;
    let saved = doc.arch.camera_by_name(name).ok_or_else(|| bad("sheet-camera", format!("no camera named `{name}`")))?;
    let sheet_name = sheet.trim();
    if sheet_name.is_empty() {
        return Err(bad("sheet-camera", "`sheet` is empty"));
    }
    // The layout exists before the sheet record does (`make_sheet` stores the record afterwards).
    if doc.layout(layout).is_none() {
        return Err(bad("sheet-camera", format!("no layout named `{layout}`")));
    }
    let unit = super::sheets::paper_unit(doc);

    let out = render_target(sheet_name, &view.number.to_string())?;

    let req = render_request_for_camera(doc, saved, [w, h], out.clone())?;
    let _ = (hooks.render)(&req).map_err(|e| bad("sheet-camera", e))?;
    let bytes = std::fs::read(&out).map_err(|e| bad("sheet-camera", format!("render failed to write `{}`: {e}", out.display())))?;
    let _ = std::fs::remove_file(&out);

    let render_width_mm = *width;
    let render_height_mm = render_width_mm * (f64::from(h) / f64::from(w));
    let image_name = own_image_name(doc, sheet_name, view.number);
    // `view.at` is the centre in paper mm; the layout works in drawing units of `unit` mm.
    let lower_left = [(view.at[0] - render_width_mm / 2.0) / unit, (view.at[1] - render_height_mm / 2.0) / unit];

    let previous_space = s.state()?.space.clone();
    s.state_mut()?.space = cadcraft_doc::Space::Paper(layout.to_string());
    let value = json!({
        // The image's path is its name: the pixels travel in `data`, the temporary file is gone.
        "path": image_name,
        "data": base64_encode(&bytes),
        "at": [lower_left[0], lower_left[1]],
        "width": render_width_mm / unit,
        "name": image_name,
    });
    let attach_result = crate::cmd::image::run_imageattach(s, &value);
    s.state_mut()?.space = previous_space;
    let image = attach_result?;
    let handle = image
        .get("handle")
        .and_then(Value::as_str)
        .and_then(Handle::parse_hex)
        .ok_or_else(|| bad("sheet-camera", "image attach did not return a handle"))?;
    s.doc_mut()?.modify_entity(handle, |e| {
        set_link(&mut e.common.xdata, LINK_SHEET_IMAGE, sheet_name, view.number);
    })?;

    // The image names a file that does not exist: the drawing carries the PNG, so a reopened sheet shows it.
    let in_use = crate::cmd::image::image_paths(s.doc()?);
    if !s.doc_mut()?.arch.store_sheet_image(&image_name, base64_encode(&bytes), &in_use) {
        s.echo(format!(
            "Sheet {sheet_name}: the drawing already holds {} MB of sheet images, so this one is not saved with it; make the sheet again after reopening",
            cadcraft_doc::arch::MAX_SHEET_IMAGE_TEXT / 4 * 3 >> 20
        ));
    }

    // No record yet while the sheet is being made: `make_sheet` stores the records `apply_views` returns.
    let mut doc = s.doc_mut()?;
    if let Some(sheet) = doc.arch.sheet_mut(sheet_name) {
        if let Some(view) = sheet.views.iter_mut().find(|v| v.number == view.number) {
            view.size = [render_width_mm, render_height_mm];
        }
    }

    Ok(Some(image_name))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cmd::file::set_image_decoder;
    use cadcraft_doc::Space;
    use cadcraft_doc::arch::{Sheet, SheetSource, SheetView};

    fn fake_render(req: &RenderRequest<'_>) -> std::result::Result<Value, String> {
        let out = req.out.as_ref().ok_or_else(|| "missing image path".to_string())?;
        let raster = cadcraft_doc::Raster::new(2, 1, vec![0, 0, 0, 255, 255, 255, 255, 255]).unwrap();
        let png = cadcraft_io::raster::encode_png(&raster).map_err(|e| format!("encode PNG: {e}"))?;
        std::fs::write(out, png).map_err(|e| format!("write PNG: {e}"))?;
        Ok(json!({"ok": true, "path": out.to_string_lossy()}))
    }

    fn fake_stats() -> crate::RenderStats {
        crate::RenderStats::default()
    }

    pub(crate) fn ensure_renderer() {
        if render_hooks().is_none() {
            crate::set_render_hooks(crate::RenderHooks::new(fake_render, fake_stats));
        }
        set_image_decoder(|b| cadcraft_io::raster::decode(b).map_err(|e| e.to_string()));
    }

    #[test]
    fn camera_image_lands_in_paper_space_linked() {
        ensure_renderer();
        let mut s = Session::new();
        s.new_drawing(true);
        s.state_mut().unwrap().space = Space::Model;
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("Cover", 3));
        d.arch.sheets.push(Sheet { name: "Cover".into(), number: "1".into(), title: "Cover".into(), ..Sheet::default() });
        d.arch.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }).unwrap();
        d.arch.sheet_mut("Cover").unwrap().views.push(SheetView {
            number: 1,
            source: SheetSource::Camera { name: "front".into(), width: 200.0, pixels: [200, 100] },
            scale: 0.0,
            at: [0.0, 0.0],
            size: [0.0, 0.0],
            ..Default::default()
        });
        let view = s.doc().unwrap().arch.sheet("Cover").unwrap().views[0].clone();
        let image = place_camera_image(&mut s, "Cover", "Cover", &view).unwrap().unwrap();
        assert_eq!(image, "sheet-Cover-1.png");
        let sheet = s.doc().unwrap().arch.sheet("Cover").unwrap();
        assert_eq!(sheet.views[0].size, [200.0, 100.0]);
        let paper = s.doc().unwrap().space(&Space::Paper("Cover".into())).unwrap();
        let found = paper.iter().find(|e| read_link(&e.common.xdata) == Some((LINK_SHEET_IMAGE.to_string(), "Cover".to_string(), 1))).unwrap();
        assert!(matches!(found.kind, cadcraft_doc::EntityKind::Image(_)));
        assert_eq!(s.state().unwrap().space, Space::Model);
    }

    fn cover_with_a_camera_view(s: &mut Session) -> SheetView {
        s.new_drawing(true);
        s.state_mut().unwrap().space = Space::Model;
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("Cover", 3));
        d.arch.sheets.push(Sheet { name: "Cover".into(), number: "1".into(), title: "Cover".into(), ..Sheet::default() });
        d.arch.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }).unwrap();
        let view =
            SheetView { number: 1, source: SheetSource::Camera { name: "front".into(), width: 200.0, pixels: [200, 100] }, ..Default::default() };
        d.arch.sheet_mut("Cover").unwrap().views.push(view.clone());
        view
    }

    #[test]
    fn camera_image_is_still_there_after_save_and_reopen() {
        ensure_renderer();
        let mut s = Session::new();
        let view = cover_with_a_camera_view(&mut s);
        place_camera_image(&mut s, "Cover", "Cover", &view).unwrap().unwrap();
        let shown = s.doc().unwrap().rasters.get("sheet-Cover-1.png").cloned().expect("the image is shown in the session that made it");

        // The saved file, opened in a new session: no `sheet-Cover-1.png` exists on any disk.
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc().unwrap()).as_bytes()).unwrap();
        let mut s2 = Session::new();
        let i = s2.open_drawing(back, "reopened.dxf", None);
        crate::cmd::image::after_open(&mut s2, i);
        let reopened = s2.doc().unwrap().rasters.get("sheet-Cover-1.png").cloned().expect("the sheet's camera image is lost on reopen");
        assert_eq!(reopened.rgba(), shown.rgba());
        assert!(!s2.state().unwrap().is_dirty(), "loading the image is not a change to the drawing");
    }

    #[test]
    fn a_remade_camera_image_replaces_the_stored_one_and_orphans_are_dropped() {
        ensure_renderer();
        let mut s = Session::new();
        let view = cover_with_a_camera_view(&mut s);
        s.doc_mut().unwrap().arch.sheet_images.insert("sheet-Gone-9.png".into(), "AAAA".to_string());
        place_camera_image(&mut s, "Cover", "Cover", &view).unwrap().unwrap();
        let stored: Vec<String> = s.doc().unwrap().arch.sheet_images.keys().cloned().collect();
        assert_eq!(stored, ["sheet-Cover-1.png"]);
    }

    #[test]
    fn a_camera_image_past_the_drawing_budget_is_not_stored() {
        ensure_renderer();
        let mut s = Session::new();
        let view = cover_with_a_camera_view(&mut s);
        // Another sheet's image, still placed, already fills the budget.
        let filler = "A".repeat(cadcraft_doc::arch::MAX_SHEET_IMAGE_TEXT);
        s.doc_mut().unwrap().arch.sheet_images.insert("sheet-Other-1.png".into(), filler);
        let raster = std::sync::Arc::new(cadcraft_doc::Raster::new(1, 1, vec![0, 0, 0, 255]).unwrap());
        s.doc_mut().unwrap().rasters.insert("sheet-Other-1.png", raster);
        let other = cadcraft_doc::Image { path: "sheet-Other-1.png".into(), name: "other".into(), ..Default::default() };
        s.add_entity(cadcraft_doc::EntityKind::Image(other)).unwrap();
        place_camera_image(&mut s, "Cover", "Cover", &view).unwrap().unwrap();
        let arch = &s.doc().unwrap().arch;
        assert!(arch.sheet_images.contains_key("sheet-Other-1.png"));
        assert!(!arch.sheet_images.contains_key("sheet-Cover-1.png"), "the budget was passed");
        assert!(s.doc().unwrap().rasters.get("sheet-Cover-1.png").is_some(), "the image is still shown in this session");
    }

    #[test]
    fn unknown_camera_is_refused() {
        ensure_renderer();
        let mut s = Session::new();
        s.new_drawing(true);
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("Cover", 3));
        d.arch.sheets.push(Sheet { name: "Cover".into(), number: "1".into(), title: String::new(), ..Sheet::default() });
        d.arch.sheet_mut("Cover").unwrap().views.push(SheetView {
            number: 1,
            source: SheetSource::Camera { name: "missing".into(), width: 200.0, pixels: [200, 100] },
            scale: 0.0,
            at: [0.0, 0.0],
            size: [0.0, 0.0],
            ..Default::default()
        });
        let view = s.doc().unwrap().arch.sheet("Cover").unwrap().views[0].clone();
        let err = place_camera_image(&mut s, "Cover", "Cover", &view).unwrap_err().to_string();
        assert!(err.contains("no camera named"), "{err}");
    }

    #[test]
    fn no_renderer_is_a_clear_error() {
        let mut s = Session::new();
        s.new_drawing(true);
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("Cover", 3));
        d.arch.sheets.push(Sheet { name: "Cover".into(), number: "1".into(), title: String::new(), ..Sheet::default() });
        d.arch.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }).unwrap();
        d.arch.sheet_mut("Cover").unwrap().views.push(SheetView {
            number: 1,
            source: SheetSource::Camera { name: "front".into(), width: 200.0, pixels: [200, 100] },
            scale: 0.0,
            at: [0.0, 0.0],
            size: [0.0, 0.0],
            ..Default::default()
        });
        let view = s.doc().unwrap().arch.sheet("Cover").unwrap().views[0].clone();
        if render_hooks().is_some() {
            return;
        }
        let err = place_camera_image(&mut s, "Cover", "Cover", &view).unwrap_err().to_string();
        assert!(err.contains("desktop app or cadcraft-cli's renderer"), "{err}");
    }

    #[test]
    fn image_size_follows_width_and_pixels() {
        ensure_renderer();
        let mut s = Session::new();
        s.new_drawing(true);
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("Cover", 3));
        d.arch.sheets.push(Sheet { name: "Cover".into(), number: "1".into(), title: String::new(), ..Sheet::default() });
        d.arch.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }).unwrap();
        d.arch.sheet_mut("Cover").unwrap().views.push(SheetView {
            number: 1,
            source: SheetSource::Camera { name: "front".into(), width: 200.0, pixels: [200, 100] },
            scale: 0.0,
            at: [10.0, 20.0],
            size: [0.0, 0.0],
            ..Default::default()
        });
        let view = s.doc().unwrap().arch.sheet("Cover").unwrap().views[0].clone();
        place_camera_image(&mut s, "Cover", "Cover", &view).unwrap();
        let sheet = s.doc().unwrap().arch.sheet("Cover").unwrap();
        assert_eq!(sheet.views[0].size, [200.0, 100.0]);
    }

    #[test]
    fn nan_width_is_refused() {
        ensure_renderer();
        let mut s = Session::new();
        s.new_drawing(true);
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("Cover", 3));
        d.arch.sheets.push(Sheet { name: "Cover".into(), number: "1".into(), title: String::new(), ..Sheet::default() });
        d.arch.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }).unwrap();
        d.arch.sheet_mut("Cover").unwrap().views.push(SheetView {
            number: 1,
            source: SheetSource::Camera { name: "front".into(), width: f64::NAN, pixels: [200, 100] },
            scale: 0.0,
            at: [0.0, 0.0],
            size: [0.0, 0.0],
            ..Default::default()
        });
        let view = s.doc().unwrap().arch.sheet("Cover").unwrap().views[0].clone();
        let err = place_camera_image(&mut s, "Cover", "Cover", &view).unwrap_err().to_string();
        assert!(err.contains("finite"), "{err}");
    }

    #[test]
    fn zero_width_is_refused() {
        ensure_renderer();
        let mut s = Session::new();
        s.new_drawing(true);
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("Cover", 3));
        d.arch.sheets.push(Sheet { name: "Cover".into(), number: "1".into(), title: String::new(), ..Sheet::default() });
        d.arch.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }).unwrap();
        d.arch.sheet_mut("Cover").unwrap().views.push(SheetView {
            number: 1,
            source: SheetSource::Camera { name: "front".into(), width: 0.0, pixels: [200, 100] },
            scale: 0.0,
            at: [0.0, 0.0],
            size: [0.0, 0.0],
            ..Default::default()
        });
        let view = s.doc().unwrap().arch.sheet("Cover").unwrap().views[0].clone();
        let err = place_camera_image(&mut s, "Cover", "Cover", &view).unwrap_err().to_string();
        assert!(err.contains("greater than zero"), "{err}");
    }

    #[test]
    fn pixels_out_of_range_are_refused() {
        ensure_renderer();
        let mut s = Session::new();
        s.new_drawing(true);
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("Cover", 3));
        d.arch.sheets.push(Sheet { name: "Cover".into(), number: "1".into(), title: String::new(), ..Sheet::default() });
        d.arch.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }).unwrap();
        d.arch.sheet_mut("Cover").unwrap().views.push(SheetView {
            number: 1,
            source: SheetSource::Camera { name: "front".into(), width: 200.0, pixels: [15, 100] },
            scale: 0.0,
            at: [0.0, 0.0],
            size: [0.0, 0.0],
            ..Default::default()
        });
        let view = s.doc().unwrap().arch.sheet("Cover").unwrap().views[0].clone();
        let err = place_camera_image(&mut s, "Cover", "Cover", &view).unwrap_err().to_string();
        assert!(err.contains("between 16 and 4096"), "{err}");
    }

    #[test]
    fn image_name_sanitizes_special_chars() {
        ensure_renderer();
        let mut s = Session::new();
        s.new_drawing(true);
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("Cover Sheet!", 3));
        d.arch.sheets.push(Sheet { name: "Cover Sheet!".into(), number: "1".into(), title: String::new(), ..Sheet::default() });
        d.arch.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }).unwrap();
        d.arch.sheet_mut("Cover Sheet!").unwrap().views.push(SheetView {
            number: 1,
            source: SheetSource::Camera { name: "front".into(), width: 200.0, pixels: [200, 100] },
            scale: 0.0,
            at: [0.0, 0.0],
            size: [0.0, 0.0],
            ..Default::default()
        });
        let view = s.doc().unwrap().arch.sheet("Cover Sheet!").unwrap().views[0].clone();
        let image = place_camera_image(&mut s, "Cover Sheet!", "Cover Sheet!", &view).unwrap().unwrap();
        assert_eq!(image, "sheet-CoverSheet-1.png");
    }

    #[test]
    fn camera_image_at_specific_position() {
        ensure_renderer();
        let mut s = Session::new();
        s.new_drawing(true);
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("Cover", 3));
        d.arch.sheets.push(Sheet { name: "Cover".into(), number: "1".into(), title: String::new(), ..Sheet::default() });
        d.arch.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }).unwrap();
        d.arch.sheet_mut("Cover").unwrap().views.push(SheetView {
            number: 1,
            source: SheetSource::Camera { name: "front".into(), width: 200.0, pixels: [200, 100] },
            scale: 0.0,
            at: [100.0, 200.0],
            size: [0.0, 0.0],
            ..Default::default()
        });
        let view = s.doc().unwrap().arch.sheet("Cover").unwrap().views[0].clone();
        place_camera_image(&mut s, "Cover", "Cover", &view).unwrap();
        let paper = s.doc().unwrap().space(&Space::Paper("Cover".into())).unwrap();
        let img = paper.iter().find(|e| matches!(e.kind, cadcraft_doc::EntityKind::Image(_))).unwrap();
        if let cadcraft_doc::EntityKind::Image(i) = &img.kind {
            let unit = super::super::sheets::paper_unit(s.doc().unwrap());
            let w = i.u.x.hypot(i.u.y) * i.size.x * unit;
            let h = i.v.x.hypot(i.v.y) * i.size.y * unit;
            let cx = (i.insert.x + w / 2.0 / unit) * unit;
            let cy = (i.insert.y + h / 2.0 / unit) * unit;
            assert!((cx - 100.0).abs() < 1e-6, "centre x {cx}");
            assert!((cy - 200.0).abs() < 1e-6, "centre y {cy}");
        }
    }

    #[test]
    fn empty_camera_name_is_refused() {
        ensure_renderer();
        let mut s = Session::new();
        s.new_drawing(true);
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("Cover", 3));
        d.arch.sheets.push(Sheet { name: "Cover".into(), number: "1".into(), title: String::new(), ..Sheet::default() });
        d.arch.sheet_mut("Cover").unwrap().views.push(SheetView {
            number: 1,
            source: SheetSource::Camera { name: "  ".into(), width: 200.0, pixels: [200, 100] },
            scale: 0.0,
            at: [0.0, 0.0],
            size: [0.0, 0.0],
            ..Default::default()
        });
        let view = s.doc().unwrap().arch.sheet("Cover").unwrap().views[0].clone();
        let err = place_camera_image(&mut s, "Cover", "Cover", &view).unwrap_err().to_string();
        assert!(err.contains("camera") && err.contains("empty"), "{err}");
    }

    #[test]
    fn layout_differs_from_sheet_name() {
        ensure_renderer();
        let mut s = Session::new();
        s.new_drawing(true);
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("MyLayout", 3));
        d.arch.sheets.push(Sheet { name: "MySheet".into(), number: "1".into(), title: String::new(), ..Sheet::default() });
        d.arch.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }).unwrap();
        d.arch.sheet_mut("MySheet").unwrap().views.push(SheetView {
            number: 1,
            source: SheetSource::Camera { name: "front".into(), width: 200.0, pixels: [200, 100] },
            scale: 0.0,
            at: [0.0, 0.0],
            size: [0.0, 0.0],
            ..Default::default()
        });
        let view = s.doc().unwrap().arch.sheet("MySheet").unwrap().views[0].clone();
        let image = place_camera_image(&mut s, "MyLayout", "MySheet", &view).unwrap().unwrap();
        assert_eq!(image, "sheet-MySheet-1.png");
        let layout = s.doc().unwrap().space(&Space::Paper("MyLayout".into())).unwrap();
        assert!(layout.iter().any(|e| matches!(e.kind, cadcraft_doc::EntityKind::Image(_))));
    }

    #[test]
    fn tall_aspect_ratio_height_is_correct() {
        ensure_renderer();
        let mut s = Session::new();
        s.new_drawing(true);
        let d = s.doc_mut().unwrap();
        d.arch.sheets.clear();
        d.layouts.push(cadcraft_doc::Layout::new("Cover", 3));
        d.arch.sheets.push(Sheet { name: "Cover".into(), number: "1".into(), title: String::new(), ..Sheet::default() });
        d.arch.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }).unwrap();
        d.arch.sheet_mut("Cover").unwrap().views.push(SheetView {
            number: 1,
            source: SheetSource::Camera { name: "front".into(), width: 200.0, pixels: [100, 200] },
            scale: 0.0,
            at: [0.0, 0.0],
            size: [0.0, 0.0],
            ..Default::default()
        });
        let view = s.doc().unwrap().arch.sheet("Cover").unwrap().views[0].clone();
        place_camera_image(&mut s, "Cover", "Cover", &view).unwrap();
        let sheet = s.doc().unwrap().arch.sheet("Cover").unwrap();
        // width 200mm, pixels 100x200, so height = 200 * (200/100) = 400mm
        assert_eq!(sheet.views[0].size, [200.0, 400.0]);
    }
}
