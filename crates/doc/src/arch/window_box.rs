//! A box under a window's sill, on the wall's outside face, with brackets and plants
//! from the library.
//!
//! Only the sizes (the frame's width, 0.2 deep and 0.2 high when not given), a material
//! and the plants' library item are stored, on the window they belong to; where the box
//! stands is worked out from the window and its wall in `crates/arch` and built in
//! `crates/arch3d`. A window without a box stores nothing. The plants are not furnishings
//! and not ground plants: they are the box's, and move and go with it.

use super::timber::within;
use serde::{Deserialize, Serialize};

/// The narrowest and widest a box of its own width may be (m).
const BOX_WIDTH: (f64, f64) = (0.1, 2.5);
/// How shallow and how deep a box may be (m).
const BOX_DEPTH: (f64, f64) = (0.05, 0.4);
/// How low and how high a box may be (m).
const BOX_HEIGHT: (f64, f64) = (0.05, 0.4);
/// The most plants a box carries.
pub const MAX_BOX_PLANTS: usize = 12;

/// The plants of a window box: `count` copies of the library item `item`, whose model
/// the drawing keeps as the symbol `symbol`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoxPlants {
    /// The library item's id, e.g. `local:Plants/herb`.
    pub item: String,
    /// The key of the symbol the drawing keeps for the item.
    pub symbol: String,
    /// How many plants stand in the box.
    pub count: usize,
}

impl Default for BoxPlants {
    fn default() -> Self {
        BoxPlants { item: String::new(), symbol: String::new(), count: 5 }
    }
}

impl BoxPlants {
    pub fn check(&self) -> Result<(), String> {
        if self.item.trim().is_empty() {
            return Err("`windowBox.plants.item` is empty".to_string());
        }
        if self.symbol.trim().is_empty() {
            return Err("`windowBox.plants.symbol` is empty".to_string());
        }
        if self.count == 0 || self.count > MAX_BOX_PLANTS {
            return Err(format!("`windowBox.plants.count` must be in 1..={MAX_BOX_PLANTS}"));
        }
        Ok(())
    }
}

/// The box under a window: a planter as wide as the frame, 0.2 deep and 0.2 high, its
/// top at the sill's underside.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowBox {
    /// Width (m); `None` is as wide as the frame (`width` plus `frame_width`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// Depth out from the wall's outside face (m); `None` is 0.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    /// Height (m); `None` is 0.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    pub material: Option<String>,
    pub plants: Option<BoxPlants>,
}

impl Default for WindowBox {
    fn default() -> Self {
        WindowBox { width: None, depth: None, height: None, material: None, plants: None }
    }
}

impl WindowBox {
    /// The width of a box on an opening `opening_width` wide with a frame `frame_width` thick.
    pub fn effective_width(&self, opening_width: f64, frame_width: f64) -> f64 {
        self.width.unwrap_or(opening_width + frame_width)
    }

    pub fn effective_depth(&self) -> f64 {
        self.depth.unwrap_or(0.2)
    }

    pub fn effective_height(&self) -> f64 {
        self.height.unwrap_or(0.2)
    }

    pub fn check(&self) -> Result<(), String> {
        if let Some(w) = self.width {
            within("windowBox.width", w, BOX_WIDTH.0, BOX_WIDTH.1)?;
        }
        if let Some(d) = self.depth {
            within("windowBox.depth", d, BOX_DEPTH.0, BOX_DEPTH.1)?;
        }
        if let Some(h) = self.height {
            within("windowBox.height", h, BOX_HEIGHT.0, BOX_HEIGHT.1)?;
        }
        if let Some(m) = &self.material
            && m.trim().is_empty()
        {
            return Err("`windowBox.material` is empty".to_string());
        }
        if let Some(p) = &self.plants {
            p.check()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch::{Opening, OpeningKind};

    #[test]
    fn a_window_without_a_box_stores_none_and_the_default_is_the_frame() {
        let v = serde_json::to_value(Opening::default()).expect("json");
        assert!(v.get("windowBox").is_none());
        assert!((WindowBox::default().effective_width(1.2, 0.06) - 1.26).abs() < 1e-12);
        assert!((WindowBox::default().effective_depth() - 0.2).abs() < 1e-12);
        assert!((WindowBox::default().effective_height() - 0.2).abs() < 1e-12);
    }

    #[test]
    fn unusable_boxes_are_dropped_on_load() {
        let mut m = crate::arch::ArchModel::default();
        m.push_opening(Opening {
            kind: OpeningKind::Window,
            window_box: Some(WindowBox { width: Some(0.0), ..Default::default() }),
            ..Default::default()
        });
        m.push_opening(Opening { kind: OpeningKind::Door, window_box: Some(WindowBox::default()), ..Default::default() });
        assert!(m.validate().iter().any(|t| t.contains("windowBox dropped")));
        assert!(m.openings.iter().all(|o| o.window_box.is_none()));
    }
}
