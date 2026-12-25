//! The framing drawn in place of the finish: which part of the house shows its studs, joists and
//! rafters, and how they are laid out. A picture of a frame, not a structural design.
//!
//! Only these settings are stored; the members are worked out from the walls, rooms and roofs each
//! time they are built.

use super::timber::within;
use cadcraft_geom::Vec2;
use serde::{Deserialize, Serialize};

/// Most areas that show their framing.
pub const MAX_FRAME_AREAS: usize = 64;
/// Most corners of one such area.
pub const MAX_FRAME_AREA_POINTS: usize = 256;

fn yes() -> bool {
    true
}

fn is_yes(v: &bool) -> bool {
    *v
}

/// A part of the plan that shows its framing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FrameArea {
    /// The one level it is about; `None` is all of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    pub ring: Vec<Vec2>,
}

impl FrameArea {
    pub fn holds(&self, level: u32, p: Vec2) -> bool {
        self.level.is_none_or(|l| l == level) && cadcraft_geom::point_in_polygon(&self.ring, p)
    }
}

/// The house's framing and where it shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FrameSettings {
    /// The whole house shows its framing; else only `areas` do.
    pub whole: bool,
    /// A wall, a roof plane or a floor whose middle lies in one of them shows its framing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<FrameArea>,
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub walls: bool,
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub floors: bool,
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub roofs: bool,
    /// Distances between the centres of studs, joists and rafters (m).
    pub stud_spacing: f64,
    pub joist_spacing: f64,
    pub rafter_spacing: f64,
    /// Thickness of every piece of timber (m).
    pub stock: f64,
    /// Heights of joists and rafters (m), no more than the floor or roof they are in is thick.
    pub joist_depth: f64,
    pub rafter_depth: f64,
    pub material: Option<String>,
}

impl Default for FrameSettings {
    fn default() -> Self {
        FrameSettings {
            whole: false,
            areas: Vec::new(),
            walls: true,
            floors: true,
            roofs: true,
            stud_spacing: 0.4,
            joist_spacing: 0.4,
            rafter_spacing: 0.6,
            stock: 0.038,
            joist_depth: 0.24,
            rafter_depth: 0.19,
            material: None,
        }
    }
}

impl FrameSettings {
    /// Whether nothing shows its framing.
    pub fn is_hidden(&self) -> bool {
        !self.whole && self.areas.is_empty()
    }

    /// Whether an object of `level` with its middle at `p` shows its framing.
    pub fn shows(&self, level: u32, p: Vec2) -> bool {
        self.whole || self.areas.iter().any(|a| a.holds(level, p))
    }

    pub fn check(&self) -> Result<(), String> {
        for (name, v) in [("studSpacing", self.stud_spacing), ("joistSpacing", self.joist_spacing), ("rafterSpacing", self.rafter_spacing)] {
            within(name, v, 0.1, 5.0)?;
        }
        within("stock", self.stock, 0.015, 0.09)?;
        within("joistDepth", self.joist_depth, 0.05, 1.0)?;
        within("rafterDepth", self.rafter_depth, 0.05, 1.0)?;
        if self.areas.len() > MAX_FRAME_AREAS {
            return Err(format!("at most {MAX_FRAME_AREAS} areas can show their framing"));
        }
        for a in &self.areas {
            let good = |p: &Vec2| p.is_finite() && p.x.abs() <= 1e6 && p.y.abs() <= 1e6;
            if a.ring.len() < 3 || a.ring.len() > MAX_FRAME_AREA_POINTS || !a.ring.iter().all(good) {
                return Err(format!("an area needs 3 to {MAX_FRAME_AREA_POINTS} finite corners"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::ArchModel;
    use super::*;

    fn square(x: f64) -> Vec<Vec2> {
        [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(a, b)| Vec2::new(a + x, b)).to_vec()
    }

    #[test]
    fn an_area_shows_what_has_its_middle_in_it_on_its_level() {
        let f = FrameSettings { areas: vec![FrameArea { level: Some(1), ring: square(0.0) }], ..Default::default() };
        let p = Vec2::new(1.0, 1.0);
        assert!(f.shows(1, p) && !f.shows(0, p) && !f.shows(1, Vec2::new(5.0, 1.0)));
        assert!(FrameSettings { whole: true, ..Default::default() }.shows(3, p));
        assert!(FrameSettings::default().is_hidden() && !f.is_hidden());
    }

    #[test]
    fn a_model_without_framing_writes_none_and_unusable_settings_are_dropped() {
        let mut m = ArchModel::default();
        assert!(serde_json::to_value(&m).expect("json").get("frame").is_none());
        for bad in [
            FrameSettings { stud_spacing: 0.0, ..Default::default() },
            FrameSettings { stock: f64::NAN, ..Default::default() },
            FrameSettings { areas: vec![FrameArea { ring: square(0.0)[..2].to_vec(), ..Default::default() }], ..Default::default() },
            FrameSettings { areas: vec![FrameArea { ring: square(1e300), ..Default::default() }], ..Default::default() },
        ] {
            m.frame = Some(bad);
            assert!(!m.validate().is_empty() && m.frame.is_none());
        }
        m.frame = Some(FrameSettings { whole: true, ..Default::default() });
        let back: ArchModel = serde_json::from_value(serde_json::to_value(&m).expect("json")).expect("loads");
        assert_eq!(back, m);
    }
}
