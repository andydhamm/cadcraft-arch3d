//! A pair of shutters beside a window or an outside door, on the wall's outside face.
//!
//! Only the kind, the width (half the opening's when not given), the material and whether hardware
//! is fitted are stored, on the opening they belong to; where they stand is worked out from the
//! opening and its wall in `crates/arch` and built in `crates/arch3d`. An opening without shutters
//! stores nothing.

use super::timber::within;
use serde::{Deserialize, Serialize};

/// The narrowest and widest a shutter of its own width may be (m).
const SHUTTER_WIDTH: (f64, f64) = (0.1, 2.0);

/// How a shutter is made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShutterKind {
    /// Horizontal slats in a frame.
    #[default]
    Louvred,
    /// A frame with recessed panels.
    Panelled,
    /// Vertical boards with battens over their joints.
    BoardAndBatten,
}

impl ShutterKind {
    pub const ALL: [ShutterKind; 3] = [ShutterKind::Louvred, ShutterKind::Panelled, ShutterKind::BoardAndBatten];

    /// The word commands and schedules use.
    pub fn key(self) -> &'static str {
        match self {
            ShutterKind::Louvred => "louvred",
            ShutterKind::Panelled => "panelled",
            ShutterKind::BoardAndBatten => "boardAndBatten",
        }
    }

    /// Read a word (any case); `None` for anything else.
    pub fn parse(s: &str) -> Option<ShutterKind> {
        ShutterKind::ALL.into_iter().find(|e| e.key().eq_ignore_ascii_case(s.trim()))
    }
}

/// The pair of shutters of one opening: one on each side of its frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shutters {
    pub kind: ShutterKind,
    /// Width of each shutter (m); `None` is half the opening's width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    pub material: Option<String>,
    /// Hinges and a holdback on each shutter.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hardware: bool,
}

impl Default for Shutters {
    fn default() -> Self {
        Shutters { kind: ShutterKind::Louvred, width: None, material: None, hardware: false }
    }
}

impl Shutters {
    /// The width of each shutter of an opening `opening_width` wide.
    pub fn effective_width(&self, opening_width: f64) -> f64 {
        self.width.unwrap_or(opening_width / 2.0)
    }

    pub fn check(&self) -> Result<(), String> {
        if let Some(w) = self.width {
            within("shutters.width", w, SHUTTER_WIDTH.0, SHUTTER_WIDTH.1)?;
        }
        if let Some(m) = &self.material
            && m.trim().is_empty()
        {
            return Err("`shutters.material` is empty".to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch::{Opening, OpeningKind};

    #[test]
    fn an_opening_without_shutters_stores_none_and_the_default_is_half_the_width() {
        let v = serde_json::to_value(Opening::default()).expect("json");
        assert!(v.get("shutters").is_none());
        assert!((Shutters::default().effective_width(1.2) - 0.6).abs() < 1e-12);
        assert!((Shutters { width: Some(0.4), ..Default::default() }.effective_width(1.2) - 0.4).abs() < 1e-12);
        assert_eq!(ShutterKind::parse("BoardAndBatten"), Some(ShutterKind::BoardAndBatten));
        assert_eq!(ShutterKind::parse("roller"), None);
    }

    #[test]
    fn unusable_shutters_are_dropped_on_load() {
        let mut m = crate::arch::ArchModel::default();
        m.push_opening(Opening {
            kind: OpeningKind::Window,
            shutters: Some(Shutters { width: Some(5.0), ..Default::default() }),
            ..Default::default()
        });
        m.push_opening(Opening { kind: OpeningKind::GarageDoor, shutters: Some(Shutters::default()), ..Default::default() });
        assert!(m.validate().iter().any(|t| t.contains("shutters dropped")));
        assert!(m.openings.iter().all(|o| o.shutters.is_none()));
    }
}
