//! What a roof is shaped like beyond a plain pitch per wall: its style, a profile that bends or
//! breaks the slope of its planes, and the part each plane plays.

use super::{ArchId, RoofDirective, RoofPlane, is_false};
use cadcraft_geom::Vec2;
use serde::{Deserialize, Serialize};

/// The style an automatic roof is generated in. A wall with a roof directive of its own keeps it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoofStyle {
    /// A slope from every wall; the walls' own directives make the gables.
    #[default]
    Hip,
    /// Gables on the end walls.
    Gable,
    /// One slope, up from the low wall.
    Shed,
    /// A level deck with a small fall to the low wall, and a parapet if one is given.
    Flat,
    /// Two slopes on each side, the lower steeper, and gables on the end walls.
    Gambrel,
    /// Two slopes from every wall, the lower steeper.
    Mansard,
    /// A hip whose end slopes stop at a small upright gable.
    DutchGable,
    /// A gable whose peak is cut off by a small hip.
    HalfHip,
    /// A round arch between the side walls, open to the end walls.
    Arched,
    /// An S-curve from eave to ridge, or a curve through given points.
    Curved,
}

impl RoofStyle {
    /// Every style, in the order menus list them.
    pub const ALL: [RoofStyle; 10] = [
        RoofStyle::Hip,
        RoofStyle::Gable,
        RoofStyle::Shed,
        RoofStyle::Flat,
        RoofStyle::Gambrel,
        RoofStyle::Mansard,
        RoofStyle::DutchGable,
        RoofStyle::HalfHip,
        RoofStyle::Arched,
        RoofStyle::Curved,
    ];

    /// The JSON spelling.
    pub fn key(self) -> &'static str {
        match self {
            RoofStyle::Hip => "hip",
            RoofStyle::Gable => "gable",
            RoofStyle::Shed => "shed",
            RoofStyle::Flat => "flat",
            RoofStyle::Gambrel => "gambrel",
            RoofStyle::Mansard => "mansard",
            RoofStyle::DutchGable => "dutchGable",
            RoofStyle::HalfHip => "halfHip",
            RoofStyle::Arched => "arched",
            RoofStyle::Curved => "curved",
        }
    }

    /// The style spelled `s`, whatever its case, spaces or dashes.
    pub fn parse(s: &str) -> Option<RoofStyle> {
        let s = plain(s);
        RoofStyle::ALL.into_iter().find(|v| plain(v.key()) == s)
    }

    /// The rise per 12 of run this style takes when none is given.
    pub fn default_rise(self) -> f64 {
        match self {
            RoofStyle::Shed => 3.0,
            RoofStyle::Gambrel => 20.0,
            RoofStyle::Mansard => 30.0,
            _ => 6.0,
        }
    }

    /// Whether the slope of each plane follows a profile.
    pub fn has_profile(self) -> bool {
        matches!(self, RoofStyle::Gambrel | RoofStyle::Mansard | RoofStyle::Arched | RoofStyle::Curved)
    }
}

impl RoofDirective {
    /// Every directive, in the order menus list them.
    pub const ALL: [RoofDirective; 7] = [
        RoofDirective::Auto,
        RoofDirective::Hip,
        RoofDirective::Gable,
        RoofDirective::Valley,
        RoofDirective::Shed,
        RoofDirective::DutchGable,
        RoofDirective::HalfHip,
    ];

    /// The JSON spelling.
    pub fn key(self) -> &'static str {
        match self {
            RoofDirective::Auto => "auto",
            RoofDirective::Hip => "hip",
            RoofDirective::Gable => "gable",
            RoofDirective::Valley => "valley",
            RoofDirective::Shed => "shed",
            RoofDirective::DutchGable => "dutchGable",
            RoofDirective::HalfHip => "halfHip",
        }
    }

    /// The directive spelled `s`, whatever its case, spaces or dashes.
    pub fn parse(s: &str) -> Option<RoofDirective> {
        let s = plain(s);
        RoofDirective::ALL.into_iter().find(|v| plain(v.key()) == s)
    }

    /// Whether only the shaped roof generator knows this directive.
    pub fn is_shaped(self) -> bool {
        matches!(self, RoofDirective::Shed | RoofDirective::DutchGable | RoofDirective::HalfHip)
    }
}

/// `s` in lower case without spaces, dashes or underscores.
fn plain(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, ' ' | '-' | '_')).flat_map(char::to_lowercase).collect()
}

/// A low wall round a flat roof.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Parapet {
    /// Height above the highest point of the deck, in metres.
    pub height: f64,
    /// Thickness of the capping on top, in metres (0: none).
    pub cap: f64,
}

impl Default for Parapet {
    fn default() -> Self {
        Parapet { height: 0.3, cap: 0.05 }
    }
}

/// The settings of a roof's style. A setting left out takes a default that fits the building.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoofShape {
    #[serde(skip_serializing_if = "is_hip")]
    pub style: RoofStyle,
    /// The wall a shed or flat roof falls to; the longest one when not given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub low_wall: Option<ArchId>,
    /// Rise of the upper slope of a gambrel or mansard roof, over the roof's own run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upper_rise: Option<f64>,
    /// Height above the eave where the upper slope, the Dutch gable or the half hip starts (metres).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub break_height: Option<f64>,
    /// Height of an arched or S-curved roof from eave to crown (metres).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rise: Option<f64>,
    /// The points a curved roof goes through, `[run, height]` from the eave. Their run is stretched to
    /// the ridge.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub through: Vec<[f64; 2]>,
    /// Fall of a flat roof, rise over run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fall: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parapet: Option<Parapet>,
}

fn is_hip(s: &RoofStyle) -> bool {
    *s == RoofStyle::Hip
}

/// The fall of a flat roof when none is given: 1 in 50.
pub const FLAT_ROOF_FALL: f64 = 0.02;

/// Most points a roof curve goes through.
pub const MAX_ROOF_CURVE_POINTS: usize = 32;
/// Most points of a plane's stored profile; the longest one a command makes has half as many.
pub const MAX_ROOF_PROFILE_POINTS: usize = 512;

impl RoofShape {
    /// Whether the roof has nothing but its walls' pitches and directives.
    pub fn is_plain(&self) -> bool {
        *self == RoofShape::default()
    }

    /// Why the settings cannot be used, if they cannot.
    pub fn check(&self) -> Result<(), String> {
        let within = |v: Option<f64>, name: &str, lo: f64, hi: f64| match v {
            Some(v) if !(v.is_finite() && v > lo && v <= hi) => Err(format!("{name} must be above {lo} and at most {hi}")),
            _ => Ok(()),
        };
        within(self.upper_rise, "the upper pitch", 0.0, 1000.0)?;
        within(self.break_height, "the height where the slope changes", 0.0, 100.0)?;
        within(self.rise, "the rise of the curve", 0.0, 100.0)?;
        within(self.parapet.map(|p| p.height), "the parapet's height", 0.0, 10.0)?;
        if self.parapet.is_some_and(|p| !(p.cap.is_finite() && (0.0..=1.0).contains(&p.cap))) {
            return Err("the parapet's cap must be from 0 to 1 thick".to_string());
        }
        if self.fall.is_some_and(|f| !(f.is_finite() && (0.0..=0.25).contains(&f))) {
            return Err("the fall of a flat roof must be from 0 to 0.25".to_string());
        }
        check_through(&self.through)
    }
}

/// Whether a curve can go through `points`: their run rises from 0 and every number is in reach.
pub fn check_through(points: &[[f64; 2]]) -> Result<(), String> {
    if points.is_empty() {
        return Ok(());
    }
    if points.len() > MAX_ROOF_CURVE_POINTS {
        return Err(format!("a roof curve goes through at most {MAX_ROOF_CURVE_POINTS} points"));
    }
    if points.iter().flatten().any(|v| !v.is_finite() || v.abs() > 100.0) {
        return Err("the points of a roof curve must be numbers of at most 100".to_string());
    }
    let runs = std::iter::once(0.0).chain(points.iter().map(|p| p[0]).skip(usize::from(points[0][0] == 0.0)));
    let runs: Vec<f64> = runs.collect();
    if runs.len() < 2 || runs.windows(2).any(|w| w[1] - w[0] < 1e-3) {
        return Err("each point of a roof curve must lie further from the eave than the one before".to_string());
    }
    Ok(())
}

/// How the height of a plane changes with the distance from its eave line: straight from point to
/// point, and on in the same direction past the ends.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoofProfile {
    /// `[distance from the eave line, height above the eave]`, the distances rising.
    pub points: Vec<[f64; 2]>,
    /// The points lie on a curve: the roof is shaded round and shows no line at them.
    #[serde(skip_serializing_if = "is_false")]
    pub smooth: bool,
}

impl RoofProfile {
    /// The two points the profile runs between at distance `d`.
    fn span(&self, d: f64) -> Option<([f64; 2], [f64; 2])> {
        let last = self.points.len().checked_sub(2)?;
        let k = self.points.iter().skip(1).position(|p| d < p[0]).unwrap_or(last).min(last);
        Some((*self.points.get(k)?, *self.points.get(k + 1)?))
    }

    /// Height above the eave at distance `d` from the eave line.
    pub fn height(&self, d: f64) -> Option<f64> {
        let (a, b) = self.span(d)?;
        let run = b[0] - a[0];
        let z = if run > 1e-12 { a[1] + (b[1] - a[1]) / run * (d - a[0]) } else { a[1] };
        z.is_finite().then_some(z)
    }

    /// Whether the points can be a profile: from two to [`MAX_ROOF_PROFILE_POINTS`], finite, the distances rising.
    pub fn is_valid(&self) -> bool {
        (2..=MAX_ROOF_PROFILE_POINTS).contains(&self.points.len())
            && self.points.iter().flatten().all(|v| v.is_finite())
            && self.points.windows(2).all(|w| w[1][0] > w[0][0])
    }
}

/// What a roof plane is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanePart {
    /// A slope with an eave.
    #[default]
    Slope,
    /// One slope over the whole building, with an eave.
    Shed,
    /// A slope that may reach its eave on part of it only: the end slope under a Dutch gable, the small one
    /// of a half hip, and any slope of a roof whose walls have overhangs or eave heights of their own.
    Skirt,
    /// The deck of a flat roof.
    Deck,
    /// A length of parapet: the solid from the eave to its top.
    Parapet,
    /// The capping of a length of parapet.
    Cap,
    /// One straight strip of a plane with a profile (never stored).
    Strip,
}

impl PlanePart {
    pub(super) fn is_slope(&self) -> bool {
        *self == PlanePart::Slope
    }
}

impl RoofPlane {
    /// How far `p` lies from the line of the base edge, on its left; `None` without a base edge.
    pub fn distance(&self, p: Vec2) -> Option<f64> {
        let [x0, y0, x1, y1] = self.base_edge;
        let a = Vec2::new(x0, y0);
        let ab = Vec2::new(x1, y1) - a;
        let len = ab.len();
        let d = ab.cross(p - a) / len;
        (len >= 1e-12 && d.is_finite()).then_some(d)
    }

    /// The overhang, 0 when it is negative or not a number.
    pub fn eave_offset(&self) -> f64 {
        if self.overhang.is_finite() && self.overhang >= 0.0 { self.overhang } else { 0.0 }
    }

    /// Height of the underside of a plane with a profile above its eave at `p`; `None` for a straight
    /// plane.
    pub fn profile_height(&self, p: Vec2) -> Option<f64> {
        self.profile.as_ref()?.height(self.distance(p)? - self.eave_offset())
    }

    /// Whether the plane is part of what covers the building, and not a parapet or its capping.
    pub fn is_covering(&self) -> bool {
        !matches!(self.part, PlanePart::Parapet | PlanePart::Cap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_parse_their_own_spelling_in_any_case() {
        for s in RoofStyle::ALL {
            assert_eq!(RoofStyle::parse(s.key()), Some(s));
        }
        assert_eq!(RoofStyle::parse("Dutch gable"), Some(RoofStyle::DutchGable));
        assert_eq!(RoofStyle::parse("half-hip"), Some(RoofStyle::HalfHip));
        assert_eq!(RoofStyle::parse("dome"), None);
    }

    #[test]
    fn a_profile_is_straight_between_its_points_and_past_its_ends() {
        let p = RoofProfile { points: vec![[0.0, 0.0], [1.0, 2.0], [3.0, 3.0]], smooth: false };
        for (d, z) in [(-1.0, -2.0), (0.0, 0.0), (0.5, 1.0), (1.0, 2.0), (2.0, 2.5), (5.0, 4.0)] {
            assert!((p.height(d).unwrap_or(f64::NAN) - z).abs() < 1e-12, "{d}");
        }
        assert!(p.is_valid());
        assert_eq!(RoofProfile::default().height(1.0), None);
        assert!(!RoofProfile { points: vec![[1.0, 0.0], [1.0, 2.0]], smooth: false }.is_valid());
    }

    #[test]
    fn settings_out_of_reach_are_refused() {
        let ok = RoofShape { upper_rise: Some(6.0), parapet: Some(Parapet::default()), ..Default::default() };
        assert_eq!(ok.check(), Ok(()));
        for bad in [
            RoofShape { upper_rise: Some(0.0), ..Default::default() },
            RoofShape { break_height: Some(f64::NAN), ..Default::default() },
            RoofShape { rise: Some(-1.0), ..Default::default() },
            RoofShape { fall: Some(1.0), ..Default::default() },
            RoofShape { parapet: Some(Parapet { height: 0.0, cap: 0.0 }), ..Default::default() },
            RoofShape { through: vec![[2.0, 1.0], [1.0, 2.0]], ..Default::default() },
            RoofShape { through: vec![[0.0, 0.0]], ..Default::default() },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
        assert_eq!(check_through(&[[0.0, 0.0], [1.0, 1.0]]), Ok(()));
        assert_eq!(check_through(&[[1.0, 1.0]]), Ok(()));
    }
}
