//! Dormers and skylights: what stands in a roof plane.
//!
//! Plain data on [`super::ArchModel`]. A dormer names a place in plan and its own sizes; the plane it
//! stands in is the one over that place, so it keeps its place when the roof is made again. Its walls,
//! its roof and the hole in the main roof are worked out in `cadcraft_arch::dormer`.

use super::{ArchId, ArchModel};
use crate::Handle;
use cadcraft_geom::Vec2;
use serde::{Deserialize, Serialize};

/// Offset within the arch-handle range reserved for dormer proxy handles (label `dm{n}`).
pub const DORMER_HANDLE_OFFSET: u64 = 0xA0000;
/// Most dormers and skylights in a drawing.
pub const MAX_DORMERS: usize = 512;
/// The layer they are drawn on.
pub const DORMER_LAYER: &str = "A-ROOF";

/// What a dormer's roof is like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DormerKind {
    /// A ridge from the middle of the front wall back to the main roof.
    #[default]
    Gable,
    /// A gable whose front slopes too.
    Hip,
    /// One slope, flatter than the main roof.
    Shed,
    /// A round arch over upright side walls.
    Arched,
    /// A wave rising out of the main roof, without side walls.
    Eyebrow,
    /// No walls and no roof: a framed pane in the slope.
    Skylight,
}

impl DormerKind {
    /// Every kind of dormer, in the order menus list them, then the skylight.
    pub const ALL: [DormerKind; 6] =
        [DormerKind::Gable, DormerKind::Hip, DormerKind::Shed, DormerKind::Arched, DormerKind::Eyebrow, DormerKind::Skylight];

    /// The JSON spelling.
    pub fn key(self) -> &'static str {
        match self {
            DormerKind::Gable => "gable",
            DormerKind::Hip => "hip",
            DormerKind::Shed => "shed",
            DormerKind::Arched => "arched",
            DormerKind::Eyebrow => "eyebrow",
            DormerKind::Skylight => "skylight",
        }
    }

    /// The kind spelled `s`, whatever its case.
    pub fn parse(s: &str) -> Option<DormerKind> {
        DormerKind::ALL.into_iter().find(|k| k.key().eq_ignore_ascii_case(s.trim()))
    }

    /// Whether its roof is a curve, which has a rise and no pitch.
    pub fn is_curved(self) -> bool {
        matches!(self, DormerKind::Arched | DormerKind::Eyebrow)
    }
}

/// A dormer or a skylight.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dormer {
    pub id: ArchId,
    /// The level whose roof it stands in.
    pub level: u32,
    /// The middle of the front wall's outer face in plan; of a skylight, the middle of its lower edge.
    pub at: Vec2,
    pub kind: DormerKind,
    /// Width over the side walls (m); of a skylight, its width.
    pub width: f64,
    /// Height of the side walls at the front, above the main roof (m). An eyebrow has none.
    pub wall_height: f64,
    /// Rise of its roof per 12 of run; a curved roof has none.
    pub pitch: f64,
    /// Rise of a curved roof from its eaves to its crown (m).
    pub rise: f64,
    /// How far its roof reaches past its walls (m).
    pub overhang: f64,
    /// Thickness of its walls (m).
    pub wall_thickness: f64,
    /// Width of the window in the front wall (m); 0: no window.
    pub window_width: f64,
    /// Height of the window; of a skylight, its length up the slope in plan (m).
    pub window_height: f64,
    pub layer: String,
}

impl Default for Dormer {
    fn default() -> Self {
        Dormer {
            id: ArchId(0),
            level: 0,
            at: Vec2::ZERO,
            kind: DormerKind::Gable,
            width: 1.8,
            wall_height: 1.2,
            pitch: 9.0,
            rise: 0.6,
            overhang: 0.2,
            wall_thickness: 0.15,
            window_width: 0.9,
            window_height: 0.8,
            layer: DORMER_LAYER.to_string(),
        }
    }
}

impl Dormer {
    /// A dormer of `kind` with the sizes that suit it.
    pub fn of(kind: DormerKind) -> Dormer {
        let d = Dormer { kind, ..Dormer::default() };
        match kind {
            DormerKind::Gable | DormerKind::Hip => d,
            DormerKind::Shed => Dormer { width: 2.4, wall_height: 1.4, pitch: 2.0, window_width: 1.6, ..d },
            DormerKind::Arched => Dormer { rise: 0.5, overhang: 0.05, ..d },
            DormerKind::Eyebrow => Dormer { width: 3.0, wall_height: 0.0, rise: 0.8, overhang: 0.15, window_width: 0.8, window_height: 0.3, ..d },
            DormerKind::Skylight => Dormer { width: 0.8, wall_height: 0.0, overhang: 0.0, window_width: 0.0, window_height: 1.2, ..d },
        }
    }

    /// What is wrong with the dormer's numbers, if anything.
    pub fn check(&self) -> Result<(), String> {
        let within = |name: &str, v: f64, lo: f64, hi: f64| {
            if v.is_finite() && (lo..=hi).contains(&v) { Ok(()) } else { Err(format!("`{name}` must be from {lo} to {hi}")) }
        };
        if !self.at.is_finite() || self.at.len() > 1e7 {
            return Err("`at` must be a point of the plan".to_string());
        }
        within("width", self.width, 0.2, 30.0)?;
        if self.kind == DormerKind::Skylight {
            return within("length", self.window_height, 0.2, 30.0);
        }
        within("wallHeight", self.wall_height, 0.0, 10.0)?;
        within("pitch", self.pitch, 0.0, 60.0)?;
        within("overhang", self.overhang, 0.0, 2.0)?;
        within("wallThickness", self.wall_thickness, 0.05, 0.6)?;
        within("windowWidth", self.window_width, 0.0, 30.0)?;
        within("windowHeight", self.window_height, 0.0, 10.0)?;
        if self.kind.is_curved() {
            within("rise", self.rise, 0.05, 15.0)?;
        }
        if self.width < 2.0 * self.wall_thickness + 0.3 {
            return Err("the dormer is too narrow for its walls".to_string());
        }
        Ok(())
    }
}

/// The synthetic proxy handle of a dormer.
pub fn dormer_handle(id: ArchId) -> Handle {
    Handle(super::ARCH_HANDLE_BASE.saturating_add(DORMER_HANDLE_OFFSET).saturating_add(u64::from(id.0)))
}

/// Whether `h` falls in the dormer-handle range.
pub fn is_dormer_handle(h: Handle) -> bool {
    let first = super::ARCH_HANDLE_BASE.saturating_add(DORMER_HANDLE_OFFSET);
    h.0 >= first && h.0 < first.saturating_add(1u64 << 15)
}

/// Human-readable label for a dormer id, e.g. `dm0`.
pub fn dormer_label(id: ArchId) -> String {
    format!("dm{}", id.0)
}

impl ArchModel {
    /// Add a dormer, giving it the next free id.
    pub fn push_dormer(&mut self, mut d: Dormer) -> ArchId {
        d.id = ArchId(self.next_dormer_id);
        self.next_dormer_id = self.next_dormer_id.saturating_add(1);
        let id = d.id;
        self.dormers.push(d);
        id
    }

    /// The dormer with id `id`.
    pub fn dormer(&self, id: ArchId) -> Option<&Dormer> {
        self.dormers.iter().find(|d| d.id == id)
    }

    /// What is wrong with the stored dormers.
    pub(super) fn check_dormers(&self, messages: &mut Vec<String>) {
        if self.dormers.len() > MAX_DORMERS {
            messages.push(format!("model has {} dormers, max {MAX_DORMERS}", self.dormers.len()));
        }
        let mut seen = std::collections::HashSet::new();
        for d in &self.dormers {
            if let Err(e) = d.check() {
                messages.push(format!("{}: {e}", dormer_label(d.id)));
            }
            if !seen.insert(d.id) {
                messages.push(format!("duplicate dormer id {}", dormer_label(d.id)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_starts_with_sizes_that_pass_the_check() {
        for k in DormerKind::ALL {
            assert_eq!(Dormer::of(k).check(), Ok(()), "{k:?}");
            assert_eq!(DormerKind::parse(k.key()), Some(k));
        }
        for bad in [
            Dormer { width: 0.5, ..Dormer::default() },
            Dormer { width: f64::NAN, ..Dormer::default() },
            Dormer { at: Vec2::new(f64::INFINITY, 0.0), ..Dormer::default() },
            Dormer { overhang: -0.1, ..Dormer::default() },
            Dormer { rise: 0.0, ..Dormer::of(DormerKind::Arched) },
            Dormer { window_height: 0.0, ..Dormer::of(DormerKind::Skylight) },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_model_without_dormers_stores_nothing_of_them() {
        let mut m = ArchModel::default();
        let json = serde_json::to_string(&m).unwrap_or_default();
        assert!(!json.contains("dormer"), "{json}");
        let id = m.push_dormer(Dormer::default());
        assert!(is_dormer_handle(dormer_handle(id)) && !m.is_empty());
        let back: ArchModel = serde_json::from_str(&serde_json::to_string(&m).unwrap_or_default()).unwrap_or_default();
        assert_eq!(back.dormers, m.dormers);
    }
}
