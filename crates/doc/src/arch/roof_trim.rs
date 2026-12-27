//! What dresses the edges of a roof: returns at the feet of its gables, rafter tails under its eaves,
//! beams or a small truss in its gables, and gutters.

use serde::{Deserialize, Serialize};

/// How the ends of rafter tails are cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TailEnd {
    /// Upright, as deep as the rafter.
    #[default]
    Plumb,
    /// Tapering to half the depth.
    Taper,
}

/// Timber shown in the gables.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GableTrim {
    #[default]
    None,
    /// Beam ends standing out of the wall under the roof's edge.
    Beams,
    /// Two rafters, a tie and a post in front of the peak.
    Truss,
}

/// The dressing of a roof; sizes in metres, 0 for what it does not have.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoofTrim {
    /// How far the eave turns the corner onto each gable wall.
    pub returns: f64,
    /// Spacing of the rafter tails under open eaves.
    pub tails: f64,
    pub tail_end: TailEnd,
    /// Whether the roof's fascia goes over the ends of the tails, which show under an open eave without it.
    #[serde(skip_serializing_if = "not")]
    pub tail_fascia: bool,
    pub gable: GableTrim,
    /// Spacing of the beam ends up a gable.
    pub beam_spacing: f64,
    /// Width and depth of tails, beam ends and truss members.
    pub width: f64,
    pub depth: f64,
    pub gutters: bool,
}

fn not(b: &bool) -> bool {
    !*b
}

impl Default for RoofTrim {
    fn default() -> Self {
        RoofTrim {
            returns: 0.0,
            tails: 0.0,
            tail_end: TailEnd::Plumb,
            tail_fascia: false,
            gable: GableTrim::None,
            beam_spacing: 1.2,
            width: 0.09,
            depth: 0.14,
            gutters: false,
        }
    }
}

impl TailEnd {
    pub fn key(self) -> &'static str {
        if self == TailEnd::Plumb { "plumb" } else { "taper" }
    }

    pub fn parse(s: &str) -> Option<TailEnd> {
        [TailEnd::Plumb, TailEnd::Taper].into_iter().find(|e| e.key().eq_ignore_ascii_case(s))
    }
}

impl GableTrim {
    pub fn key(self) -> &'static str {
        match self {
            GableTrim::None => "none",
            GableTrim::Beams => "beams",
            GableTrim::Truss => "truss",
        }
    }

    pub fn parse(s: &str) -> Option<GableTrim> {
        [GableTrim::None, GableTrim::Beams, GableTrim::Truss].into_iter().find(|e| e.key().eq_ignore_ascii_case(s))
    }
}

impl RoofTrim {
    /// Whether the roof has none of it.
    pub fn is_plain(&self) -> bool {
        *self == RoofTrim::default()
    }

    /// Why the settings cannot be used, if they cannot.
    pub fn check(&self) -> Result<(), String> {
        let within = |name: &str, v: f64, lo: f64, hi: f64| {
            if v.is_finite() && (lo..=hi).contains(&v) { Ok(()) } else { Err(format!("{name} must be from {lo} to {hi}")) }
        };
        within("the length of a roof return", self.returns, 0.0, 5.0)?;
        if self.tails != 0.0 {
            within("the spacing of the rafter tails", self.tails, 0.1, 10.0)?;
        }
        within("the spacing of the beams", self.beam_spacing, 0.2, 20.0)?;
        within("the width of the members", self.width, 0.02, 0.5)?;
        within("the depth of the members", self.depth, 0.02, 0.6)?;
        if self.tails != 0.0 && self.tails <= self.width {
            return Err("the rafter tails must be further apart than they are wide".to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A trim without a fascia over its tails is written as it always was.
    #[test]
    fn the_fascia_over_the_tails_is_written_only_when_there_is_one() {
        let plain = RoofTrim { tails: 0.6, ..Default::default() };
        let text = serde_json::to_string(&plain).unwrap_or_default();
        assert!(text.contains("tails") && !text.contains("tail_fascia"), "{text}");
        assert_eq!(serde_json::from_str::<RoofTrim>(&text).ok(), Some(plain));
        let with = RoofTrim { tail_fascia: true, ..plain };
        let text = serde_json::to_string(&with).unwrap_or_default();
        assert_eq!(serde_json::from_str::<RoofTrim>(&text).ok(), Some(with), "{text}");
    }

    #[test]
    fn sizes_out_of_reach_are_refused() {
        assert!(RoofTrim::default().is_plain() && RoofTrim::default().check().is_ok());
        for bad in [
            RoofTrim { returns: -0.1, ..Default::default() },
            RoofTrim { returns: f64::NAN, ..Default::default() },
            RoofTrim { tails: 0.05, ..Default::default() },
            RoofTrim { tails: 0.3, width: 0.4, ..Default::default() },
            RoofTrim { depth: 2.0, ..Default::default() },
            RoofTrim { beam_spacing: 0.0, ..Default::default() },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
        for e in [TailEnd::Plumb, TailEnd::Taper] {
            assert_eq!(TailEnd::parse(e.key()), Some(e));
        }
        for g in [GableTrim::None, GableTrim::Beams, GableTrim::Truss] {
            assert_eq!(GableTrim::parse(g.key()), Some(g));
        }
    }
}
