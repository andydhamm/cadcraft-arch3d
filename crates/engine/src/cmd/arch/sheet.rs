//! View Sheet command: places arch views on a layout at their scale.

use crate::Session;
use crate::cmd::CommandSpec;
use crate::error::{EngineError, Result};
use cadcraft_doc::arch::ArchView;
use cadcraft_geom::{Bounds2, Vec2};
use serde_json::{Value, json};
use std::collections::HashSet;

/// Maximum number of views per sheet.
const MAX_VIEWS: usize = 16;

/// Margins in paper units (mm).
const MARGIN_MM: f64 = 25.0;
/// Gap between viewports in paper units (mm).
const GAP_MM: f64 = 20.0;
/// Growth of view bounds for dimensions (model units, m).
const DIM_MARGIN_M: f64 = 1.5;

/// Run the viewsheet command.
pub fn run_viewsheet(s: &mut Session, params: &Value) -> Result<Value> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("Views");
    let views_val = params.get("views").and_then(Value::as_array).ok_or_else(|| EngineError::Other("views required".into()))?;

    if views_val.is_empty() {
        return Err(EngineError::Other("views cannot be empty".into()));
    }
    if views_val.len() > MAX_VIEWS {
        return Err(EngineError::Other(format!("too many views, max {MAX_VIEWS}")));
    }

    let paper_name = params.get("paper").and_then(Value::as_str).unwrap_or("ARCH D");
    let landscape = params.get("landscape").and_then(Value::as_bool).unwrap_or(true);

    // Check layout name uniqueness
    if s.doc()?.layouts.iter().any(|l| l.name.eq_ignore_ascii_case(name)) {
        return Err(EngineError::Other(format!("layout name already in use: {name}")));
    }

    // Validate views and collect data
    let mut view_data = Vec::new();
    let mut seen = HashSet::new();

    let doc = s.doc()?;
    let arch = &doc.arch;

    for v in views_val {
        let v_name = v.as_str().ok_or_else(|| EngineError::Other("view name must be string".into()))?;
        if !seen.insert(v_name.to_string()) {
            return Err(EngineError::Other(format!("duplicate view: {v_name}")));
        }

        // Find view in ArchModel by its id label (e.g. "v0"); names are not a valid lookup key.
        let view = arch.view_by_label(v_name).ok_or_else(|| EngineError::Other(format!("unknown view: {v_name}")))?;

        if view.generated.is_none() {
            return Err(EngineError::Other(format!("view {v_name} has no generated geometry")));
        }

        // Validate scale is positive and finite.
        if !view.scale.is_finite() || view.scale <= 0.0 {
            return Err(EngineError::Other(format!("view {v_name} has an invalid scale: {}", view.scale)));
        }

        let bounds_opt = view.bounds();
        if bounds_opt.is_none() {
            return Err(EngineError::Other(format!("view {v_name} has invalid bounds")));
        }
        let bounds = bounds_opt.unwrap(); // Safe due to check above

        // bounds is [min_x, min_y, max_x, max_y]
        let min_x = bounds[0];
        let min_y = bounds[1];
        let max_x = bounds[2];
        let max_y = bounds[3];

        // Validate bounds are finite.
        if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
            return Err(EngineError::Other(format!("view {v_name} has non-finite bounds")));
        }

        if (max_x - min_x).abs() < 1e-9 || (max_y - min_y).abs() < 1e-9 {
            return Err(EngineError::Other(format!("view {v_name} has zero-size bounds")));
        }

        // Grown bounds for dimensions
        let grown_min = Vec2::new(min_x - DIM_MARGIN_M, min_y - DIM_MARGIN_M);
        let grown_max = Vec2::new(max_x + DIM_MARGIN_M, max_y + DIM_MARGIN_M);

        view_data.push((v_name.to_string(), view.scale, grown_min, grown_max));
    }

    // The layout is worked out in millimetres of paper, whatever the drawing's units:
    // k = millimetres of paper per model metre = 1000 / scale (1:50 gives 20 mm/m).
    // It is converted to the new layout's own paper units when the viewports are made.
    let mut viewports_info = Vec::new();

    struct ViewportInfo {
        name: String,
        scale: f64,
        k: f64,
        w_mm: f64,
        h_mm: f64,
        center_model: Vec2,
    }

    for (name, scale, gmin, gmax) in view_data {
        let k = 1000.0 / scale;

        let w_model = gmax.x - gmin.x;
        let h_model = gmax.y - gmin.y;

        let w_mm = w_model * k;
        let h_mm = h_model * k;

        let center_model = Vec2::new((gmin.x + gmax.x) / 2.0, (gmin.y + gmax.y) / 2.0);

        viewports_info.push(ViewportInfo { name, scale, k, w_mm, h_mm, center_model });
    }

    // The paper size, resolved by name the way pagesetup does, so the layout can be checked to fit.
    let ps = cadcraft_render::paper_size(paper_name).ok_or_else(|| EngineError::Other(format!("unknown paper: {paper_name}")))?;
    let (paper_w, paper_h) = if landscape {
        (ps.width_mm.max(ps.height_mm), ps.width_mm.min(ps.height_mm))
    } else {
        (ps.width_mm.min(ps.height_mm), ps.width_mm.max(ps.height_mm))
    };

    // Two views per row when they fit across the sheet, else one. Columns and rows are sized by
    // the viewports as drawn (grown for their dimensions), so no viewport overlaps its neighbour
    // or runs past the margin.
    let col_widths = |cols: usize| -> Vec<f64> {
        let mut w = vec![0.0_f64; cols];
        for (i, info) in viewports_info.iter().enumerate() {
            w[i % cols] = w[i % cols].max(info.w_mm);
        }
        w
    };
    let total_width = |w: &[f64]| 2.0 * MARGIN_MM + w.iter().sum::<f64>() + GAP_MM * (w.len().saturating_sub(1)) as f64;
    let mut widths = col_widths(2.min(viewports_info.len().max(1)));
    if total_width(&widths) > paper_w {
        widths = col_widths(1);
    }
    if total_width(&widths) > paper_w {
        return Err(EngineError::Other("views do not fit the sheet width".into()));
    }
    let cols = widths.len();
    let mut col_x = Vec::with_capacity(cols);
    let mut x = MARGIN_MM;
    for w in &widths {
        col_x.push(x + w / 2.0);
        x += w + GAP_MM;
    }

    // Rows from the top of the sheet down.
    let mut y_cursor = paper_h - MARGIN_MM;
    let mut placed_viewports = Vec::new();

    for chunk in viewports_info.chunks(cols) {
        let row_h = chunk.iter().map(|info| info.h_mm).fold(0.0_f64, f64::max);
        if y_cursor - row_h < MARGIN_MM {
            return Err(EngineError::Other("views do not fit the sheet height".into()));
        }
        let y_center = y_cursor - row_h / 2.0;
        for (c, info) in chunk.iter().enumerate() {
            let x_center = col_x.get(c).copied().unwrap_or(MARGIN_MM);
            placed_viewports.push((info.name.clone(), info.scale, Vec2::new(x_center, y_center), info.w_mm, info.h_mm, info.center_model));
        }
        y_cursor -= row_h + GAP_MM;
    }

    // Now execute the changes using helpers

    // 1. Create layout
    crate::cmd::layout::new_bare_layout(s, name, paper_name, landscape)?;
    // Millimetres per paper unit on that layout: 1 for a metric paper, 25.4 for ARCH or ANSI
    // paper in an imperial drawing (the page setup picks it from the paper).
    let unit_mm = {
        let doc = s.doc()?;
        let layout = doc.layouts.iter().find(|l| l.name == name).ok_or_else(|| EngineError::Other(format!("layout {name} was not made")))?;
        cadcraft_render::paper::page_unit_mm(doc, &layout.page)
    };

    // 2. Create viewports
    let mut resp = Vec::new();

    for (v_name, scale, center_paper, w_mm, h_mm, center_model) in placed_viewports {
        // The viewport rectangle, worked out in millimetres, in the layout's paper units.
        let (center_paper, w_mm, h_mm) = (center_paper / unit_mm, w_mm / unit_mm, h_mm / unit_mm);
        let rect = Bounds2::new(
            Vec2::new(center_paper.x - w_mm / 2.0, center_paper.y - h_mm / 2.0),
            Vec2::new(center_paper.x + w_mm / 2.0, center_paper.y + h_mm / 2.0),
        );

        // Paper units per model metre.
        let k = 1000.0 / scale / unit_mm;

        let h = crate::cmd::layout::add_scaled_viewport(s, name, rect, center_model, k)?;

        resp.push(json!({
            "handle": h.hex(),
            "view": v_name,
            "scale": k, // Return k (20.0 for 1:50)
            "center": [center_paper.x, center_paper.y],
            "width": w_mm,
            "height": h_mm
        }));
    }

    Ok(json!({
        "layout": name,
        "paper": paper_name,
        "landscape": landscape,
        "viewports": resp
    }))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("viewsheet", "View Sheet", run_viewsheet)
            .menu(&["Architecture", "Views and Sheets", "View Sheet"])
            .params("{name?, views: [...], paper?, landscape?}"),
    ]
}
