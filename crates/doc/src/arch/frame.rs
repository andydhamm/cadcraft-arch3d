//! The framing of the house: whether it has a frame, how its studs, joists and rafters are laid out, and which part
//! of it shows them in place of the finish. A drawing aid, not a structural design.
//!
//! Only these settings are stored; the members are worked out from the walls, rooms and roofs each
//! time they are built.

use super::timber::within;
use super::{LumberSize, LumberStandard, MemberEdit, edits_checked};
use cadcraft_geom::Vec2;
use serde::{Deserialize, Serialize};

/// Most areas that show their framing.
pub const MAX_FRAME_AREAS: usize = 64;
/// Most corners of one such area.
pub const MAX_FRAME_AREA_POINTS: usize = 256;

/// The usual thickness of the boards on the joists (m).
const DECK: f64 = 0.018;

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

/// The sizes and the distances a house is framed with.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameLayout {
    pub exterior_stud: LumberSize,
    pub interior_stud: LumberSize,
    /// The deepest joist a floor gets when no size is asked for.
    pub joist: LumberSize,
    pub rafter: LumberSize,
    /// The ridge board; `None` is the next deeper one than the rafters'.
    pub ridge: Option<LumberSize>,
    pub ceiling_joist: LumberSize,
    /// Distances between the centres of studs, joists and rafters (m).
    pub stud_spacing: f64,
    pub joist_spacing: f64,
    pub rafter_spacing: f64,
    pub ceiling_joist_spacing: f64,
    /// The thickness of the boards that lie on the joists (m).
    pub deck_thickness: f64,
}

impl Default for FrameLayout {
    fn default() -> Self {
        LumberStandard::default().layout()
    }
}

impl LumberStandard {
    /// What a house is framed with when nothing else is asked for: common starting points, worked out from no load.
    pub fn layout(self) -> FrameLayout {
        let named = |name: &str| LumberSize::named(name).unwrap_or_default();
        match self {
            LumberStandard::NorthAmerican => FrameLayout {
                exterior_stud: named("2x6"),
                interior_stud: named("2x4"),
                joist: named("2x12"),
                rafter: named("2x8"),
                ridge: None,
                ceiling_joist: named("2x6"),
                // 16 inches, and 24 for the rafters.
                stud_spacing: 0.4064,
                joist_spacing: 0.4064,
                rafter_spacing: 0.6096,
                ceiling_joist_spacing: 0.4064,
                deck_thickness: DECK,
            },
            LumberStandard::Metric => FrameLayout {
                exterior_stud: named("45x145"),
                interior_stud: named("45x95"),
                joist: named("45x245"),
                rafter: named("45x195"),
                ridge: None,
                ceiling_joist: named("45x145"),
                stud_spacing: 0.6,
                joist_spacing: 0.4,
                rafter_spacing: 0.6,
                ceiling_joist_spacing: 0.4,
                deck_thickness: DECK,
            },
        }
    }
}

/// The house's framing and where it shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "StoredFrame")]
pub struct FrameSettings {
    /// Whether the house has a frame at all.
    pub enabled: bool,
    /// The whole house shows its framing in place of its finish; else only `areas` do.
    pub whole: bool,
    /// A wall, a roof plane or a floor whose middle lies in one of them shows its framing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<FrameArea>,
    /// The kinds that show it.
    #[serde(skip_serializing_if = "is_yes")]
    pub walls: bool,
    #[serde(skip_serializing_if = "is_yes")]
    pub floors: bool,
    #[serde(skip_serializing_if = "is_yes")]
    pub roofs: bool,
    /// Whose sizes are used where none is set here.
    pub standard: LumberStandard,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exterior_stud: Option<LumberSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interior_stud: Option<LumberSize>,
    /// Joists and rafters are no deeper than the floor or roof they are in. Without a size of their own, joists are the
    /// deepest that fit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joist: Option<LumberSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rafter: Option<LumberSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ridge: Option<LumberSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ceiling_joist: Option<LumberSize>,
    /// Distances between centres (m).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stud_spacing: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joist_spacing: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rafter_spacing: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ceiling_joist_spacing: Option<f64>,
    /// The thickness of the boards on the joists (m).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deck_thickness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
}

impl Default for FrameSettings {
    fn default() -> Self {
        FrameSettings {
            enabled: false,
            whole: false,
            areas: Vec::new(),
            walls: true,
            floors: true,
            roofs: true,
            standard: LumberStandard::default(),
            exterior_stud: None,
            interior_stud: None,
            joist: None,
            rafter: None,
            ridge: None,
            ceiling_joist: None,
            stud_spacing: None,
            joist_spacing: None,
            rafter_spacing: None,
            ceiling_joist_spacing: None,
            deck_thickness: None,
            material: None,
        }
    }
}

/// Framing as a drawing holds it. One without `enabled` has a frame when it shows one, and has a single thickness
/// for all its lumber with the heights of joists and rafters beside it.
#[derive(Deserialize)]
#[serde(default)]
struct StoredFrame {
    enabled: Option<bool>,
    whole: bool,
    areas: Vec<FrameArea>,
    walls: bool,
    floors: bool,
    roofs: bool,
    standard: LumberStandard,
    exterior_stud: Option<LumberSize>,
    interior_stud: Option<LumberSize>,
    joist: Option<LumberSize>,
    rafter: Option<LumberSize>,
    ridge: Option<LumberSize>,
    ceiling_joist: Option<LumberSize>,
    stud_spacing: Option<f64>,
    joist_spacing: Option<f64>,
    rafter_spacing: Option<f64>,
    ceiling_joist_spacing: Option<f64>,
    deck_thickness: Option<f64>,
    stock: Option<f64>,
    joist_depth: Option<f64>,
    rafter_depth: Option<f64>,
    material: Option<String>,
}

impl Default for StoredFrame {
    fn default() -> Self {
        StoredFrame {
            enabled: None,
            whole: false,
            areas: Vec::new(),
            walls: true,
            floors: true,
            roofs: true,
            standard: LumberStandard::default(),
            exterior_stud: None,
            interior_stud: None,
            joist: None,
            rafter: None,
            ridge: None,
            ceiling_joist: None,
            stud_spacing: None,
            joist_spacing: None,
            rafter_spacing: None,
            ceiling_joist_spacing: None,
            deck_thickness: None,
            stock: None,
            joist_depth: None,
            rafter_depth: None,
            material: None,
        }
    }
}

impl From<StoredFrame> for FrameSettings {
    fn from(s: StoredFrame) -> FrameSettings {
        let base = s.standard.layout();
        let stock = s.stock.unwrap_or(base.joist.width);
        let deep = |own: Option<LumberSize>, depth: Option<f64>| own.or(depth.map(|d| LumberSize::new(stock, d)));
        // A thickness of one's own is the studs' too.
        let stud =
            |own: Option<LumberSize>, usual: LumberSize| own.or(s.stock.filter(|t| *t != usual.width).map(|t| LumberSize::new(t, usual.depth)));
        FrameSettings {
            enabled: s.enabled.unwrap_or(s.whole || !s.areas.is_empty()),
            whole: s.whole,
            walls: s.walls,
            floors: s.floors,
            roofs: s.roofs,
            standard: s.standard,
            exterior_stud: stud(s.exterior_stud, base.exterior_stud),
            interior_stud: stud(s.interior_stud, base.interior_stud),
            joist: deep(s.joist, s.joist_depth),
            rafter: deep(s.rafter, s.rafter_depth),
            ridge: s.ridge,
            ceiling_joist: s.ceiling_joist,
            stud_spacing: s.stud_spacing,
            joist_spacing: s.joist_spacing,
            rafter_spacing: s.rafter_spacing,
            ceiling_joist_spacing: s.ceiling_joist_spacing,
            deck_thickness: s.deck_thickness,
            material: s.material,
            areas: s.areas,
        }
    }
}

impl FrameSettings {
    /// Whether an object of `level` with its middle at `p` shows its framing.
    pub fn shows(&self, level: u32, p: Vec2) -> bool {
        self.enabled && (self.whole || self.areas.iter().any(|a| a.holds(level, p)))
    }

    /// The sizes and distances in use: the ones set here, and the standard's for the rest.
    pub fn layout(&self) -> FrameLayout {
        let base = self.standard.layout();
        let size = |own: &Option<LumberSize>, usual: LumberSize| own.clone().unwrap_or(usual);
        FrameLayout {
            exterior_stud: size(&self.exterior_stud, base.exterior_stud),
            interior_stud: size(&self.interior_stud, base.interior_stud),
            joist: size(&self.joist, base.joist),
            rafter: size(&self.rafter, base.rafter),
            ridge: self.ridge.clone().or(base.ridge),
            ceiling_joist: size(&self.ceiling_joist, base.ceiling_joist),
            stud_spacing: self.stud_spacing.unwrap_or(base.stud_spacing),
            joist_spacing: self.joist_spacing.unwrap_or(base.joist_spacing),
            rafter_spacing: self.rafter_spacing.unwrap_or(base.rafter_spacing),
            ceiling_joist_spacing: self.ceiling_joist_spacing.unwrap_or(base.ceiling_joist_spacing),
            deck_thickness: self.deck_thickness.unwrap_or(base.deck_thickness),
        }
    }

    pub fn check(&self) -> Result<(), String> {
        for (name, v) in [
            ("studSpacing", self.stud_spacing),
            ("joistSpacing", self.joist_spacing),
            ("rafterSpacing", self.rafter_spacing),
            ("ceilingJoistSpacing", self.ceiling_joist_spacing),
        ] {
            v.map_or(Ok(()), |v| spacing(name, v))?;
        }
        self.deck_thickness.map_or(Ok(()), |v| within("deckThickness", v, 0.005, 0.1))?;
        for (name, size) in [
            ("exteriorStudSize", &self.exterior_stud),
            ("interiorStudSize", &self.interior_stud),
            ("joistSize", &self.joist),
            ("rafterSize", &self.rafter),
            ("ridgeSize", &self.ridge),
            ("ceilingJoistSize", &self.ceiling_joist),
        ] {
            size.as_ref().map_or(Ok(()), |s| s.check(name))?;
        }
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

fn spacing(name: &str, v: f64) -> Result<(), String> {
    within(name, v, 0.1, 5.0)
}

/// Whether the count `v` lies in `range`, when there is one.
fn counted(name: &str, v: Option<u32>, range: std::ops::RangeInclusive<u32>) -> Result<(), String> {
    match v {
        Some(v) if !range.contains(&v) => Err(format!("`{name}` must be {} to {}", range.start(), range.end())),
        _ => Ok(()),
    }
}

/// How the studs meet where two walls make a corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CornerLayout {
    /// Three studs.
    Three,
    /// Two studs, the inner finish held by clips.
    TwoAndClips,
}

/// What a wall that runs into another one is fixed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JunctionLayout {
    /// A stud on each side of it.
    Pair,
    /// Short pieces lying between two studs.
    Ladder,
}

/// Where the studs of one wall differ from the house's; what is `None` is as in the house.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallFraming {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stud: Option<LumberSize>,
    /// Distance between the centres of the studs (m).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stud_spacing: Option<f64>,
    /// Plates on top of the studs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_plates: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner: Option<CornerLayout>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub junction: Option<JunctionLayout>,
    /// Whether short pieces stand between the studs at half height.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocking: Option<bool>,
    /// Whether the floor or the roof over it rests on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bearing: Option<bool>,
    /// Whether its studs run on through the floor over it, up to the top of the wall that stands on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balloon: Option<bool>,
    /// What was changed here by hand, laid on last.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<MemberEdit>,
}

impl WallFraming {
    pub fn check(&self) -> Result<(), String> {
        self.stud.as_ref().map_or(Ok(()), |s| s.check("studSize"))?;
        self.stud_spacing.map_or(Ok(()), |v| spacing("studSpacing", v))?;
        counted("topPlates", self.top_plates, 1..=3)?;
        edits_checked(&self.edits)
    }
}

/// Where the joists of one room, those under its floor and those over its flat ceiling, differ from the house's; what is `None` is as in the house.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoomFraming {
    /// The way its joists run, in degrees counter-clockwise from +x.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joist_direction: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joist: Option<LumberSize>,
    /// Distance between the centres of the joists (m).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joist_spacing: Option<f64>,
    /// Whether short pieces stand between the joists half way along them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocking: Option<bool>,
    /// The same for the joists over its ceiling.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ceiling_joist_direction: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ceiling_joist: Option<LumberSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ceiling_joist_spacing: Option<f64>,
    /// What was changed here by hand, laid on last.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<MemberEdit>,
}

impl RoomFraming {
    pub fn check(&self) -> Result<(), String> {
        for (name, way) in [("joistDirection", self.joist_direction), ("ceilingJoistDirection", self.ceiling_joist_direction)] {
            if way.is_some_and(|d| !d.is_finite()) {
                return Err(format!("`{name}` must be a finite angle"));
            }
        }
        for (name, size) in [("joistSize", &self.joist), ("ceilingJoistSize", &self.ceiling_joist)] {
            size.as_ref().map_or(Ok(()), |s| s.check(name))?;
        }
        for (name, v) in [("joistSpacing", self.joist_spacing), ("ceilingJoistSpacing", self.ceiling_joist_spacing)] {
            v.map_or(Ok(()), |v| spacing(name, v))?;
        }
        edits_checked(&self.edits)
    }

    /// Whether the joists under the floor differ, and not only those over the ceiling.
    pub fn is_of_floor(&self) -> bool {
        self.joist_direction.is_some() || self.joist.is_some() || self.joist_spacing.is_some() || self.blocking.is_some()
    }
}

/// Most slopes of one roof with rafters of their own.
pub const MAX_FRAMED_PLANES: usize = 256;

/// Whether a roof is framed with rafters or trusses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoofSystem {
    Rafters,
    Trusses,
}

impl RoofSystem {
    /// Every roof system.
    pub const ALL: [RoofSystem; 2] = [RoofSystem::Rafters, RoofSystem::Trusses];

    /// The JSON key of the system.
    pub fn key(self) -> &'static str {
        match self {
            RoofSystem::Rafters => "rafters",
            RoofSystem::Trusses => "trusses",
        }
    }

    /// Read a system by its key (ASCII case ignored).
    pub fn parse(s: &str) -> Option<RoofSystem> {
        match s.to_ascii_lowercase().as_str() {
            "rafters" => Some(RoofSystem::Rafters),
            "trusses" => Some(RoofSystem::Trusses),
            _ => None,
        }
    }
}

/// The kind of truss a roof uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrussKind {
    KingPost,
    Fink,
    Howe,
    Scissor,
    Mono,
}

impl TrussKind {
    /// Every truss kind.
    pub const ALL: [TrussKind; 5] = [TrussKind::KingPost, TrussKind::Fink, TrussKind::Howe, TrussKind::Scissor, TrussKind::Mono];

    /// The JSON key of the kind.
    pub fn key(self) -> &'static str {
        match self {
            TrussKind::KingPost => "kingPost",
            TrussKind::Fink => "fink",
            TrussKind::Howe => "howe",
            TrussKind::Scissor => "scissor",
            TrussKind::Mono => "mono",
        }
    }

    /// The label shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            TrussKind::KingPost => "king post",
            TrussKind::Fink => "fink",
            TrussKind::Howe => "howe",
            TrussKind::Scissor => "scissor",
            TrussKind::Mono => "mono",
        }
    }

    /// Read a kind by its key (ASCII case ignored).
    pub fn parse(s: &str) -> Option<TrussKind> {
        match s.to_ascii_lowercase().as_str() {
            "kingpost" => Some(TrussKind::KingPost),
            "fink" => Some(TrussKind::Fink),
            "howe" => Some(TrussKind::Howe),
            "scissor" => Some(TrussKind::Scissor),
            "mono" => Some(TrussKind::Mono),
            _ => None,
        }
    }
}

/// Where the rafters of one slope differ from those of its roof.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaneFraming {
    /// A point in it: a roof that is made again finds the slope by it.
    pub at: Vec2,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rafter: Option<LumberSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rafter_spacing: Option<f64>,
}

/// Where the rafters of one roof differ from the house's; what is `None` is as in the house.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoofFraming {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rafter: Option<LumberSize>,
    /// Distance between the centres of the rafters (m).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rafter_spacing: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ridge: Option<LumberSize>,
    /// Whether level pieces over the gable walls carry the roof past them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lookouts: Option<bool>,
    /// Whether pieces across the house tie the rafters together where its ceiling joists do not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ties: Option<bool>,
    /// Whether the roof is framed with rafters or trusses; `None` lays out rafters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<RoofSystem>,
    /// Which kind of truss to use; `None` is chosen by the span.
    #[serde(rename = "trussKind", alias = "truss_kind", skip_serializing_if = "Option::is_none")]
    pub truss_kind: Option<TrussKind>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub planes: Vec<PlaneFraming>,
    /// What was changed here by hand, laid on last.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<MemberEdit>,
}

impl RoofFraming {
    pub fn check(&self) -> Result<(), String> {
        let sizes = [("rafterSize", &self.rafter), ("ridgeSize", &self.ridge)];
        let of_planes = self.planes.iter().map(|p| ("rafterSize", &p.rafter));
        for (name, size) in sizes.into_iter().chain(of_planes) {
            size.as_ref().map_or(Ok(()), |s| s.check(name))?;
        }
        for v in self.planes.iter().map(|p| p.rafter_spacing).chain([self.rafter_spacing]).flatten() {
            spacing("rafterSpacing", v)?;
        }
        if self.planes.len() > MAX_FRAMED_PLANES || !self.planes.iter().all(|p| p.at.is_finite()) {
            return Err(format!("at most {MAX_FRAMED_PLANES} slopes of a roof can have rafters of their own, each at a finite point"));
        }
        edits_checked(&self.edits)
    }
}

/// How the header over an opening lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HeaderKind {
    /// Boards on edge, side by side.
    OnEdge,
    /// A board lying flat.
    Flat,
}

/// Which face of the studs a header thinner than the wall is flush with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HeaderSide {
    Outside,
    Inside,
    Middle,
}

/// Where the lumber round one opening differs from the house's; what is `None` is as in the house.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpeningFraming {
    /// The size of one board of the header.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<LumberSize>,
    /// Boards side by side in the header.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_plies: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_kind: Option<HeaderKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_side: Option<HeaderSide>,
    /// Full studs, and studs under the header, on each side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub king_studs: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trimmers: Option<u32>,
}

impl OpeningFraming {
    pub fn check(&self) -> Result<(), String> {
        self.header.as_ref().map_or(Ok(()), |s| s.check("headerSize"))?;
        counted("headerPlies", self.header_plies, 1..=6)?;
        counted("kingStuds", self.king_studs, 0..=6)?;
        counted("trimmers", self.trimmers, 0..=6)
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
        let f = FrameSettings { enabled: true, areas: vec![FrameArea { level: Some(1), ring: square(0.0) }], ..Default::default() };
        let p = Vec2::new(1.0, 1.0);
        assert!(f.shows(1, p) && !f.shows(0, p) && !f.shows(1, Vec2::new(5.0, 1.0)));
        let whole = FrameSettings { enabled: true, whole: true, ..Default::default() };
        assert!(whole.shows(3, p) && !FrameSettings { enabled: false, ..whole }.shows(3, p));
        assert!(!FrameSettings::default().shows(1, p));
    }

    #[test]
    fn a_model_without_framing_writes_none_and_unusable_settings_are_dropped() {
        let mut m = ArchModel::default();
        assert!(serde_json::to_value(&m).expect("json").get("frame").is_none());
        for bad in [
            FrameSettings { stud_spacing: Some(0.0), ..Default::default() },
            FrameSettings { joist: Some(LumberSize::new(f64::NAN, 0.2)), ..Default::default() },
            FrameSettings { areas: vec![FrameArea { ring: square(0.0)[..2].to_vec(), ..Default::default() }], ..Default::default() },
            FrameSettings { areas: vec![FrameArea { ring: square(1e300), ..Default::default() }], ..Default::default() },
        ] {
            m.frame = Some(bad);
            assert!(!m.validate().is_empty() && m.frame.is_none());
        }
        m.frame = Some(FrameSettings { enabled: true, whole: true, joist: LumberSize::named("2x10"), ..Default::default() });
        let back: ArchModel = serde_json::from_value(serde_json::to_value(&m).expect("json")).expect("loads");
        assert_eq!(back, m);
    }

    /// The framing of a drawing stored with one thickness for all its lumber.
    #[test]
    fn stored_thicknesses_and_heights_load_as_sizes_and_a_shown_frame_as_one_that_is_there() {
        let load = |json: &str| serde_json::from_str::<FrameSettings>(json).expect("loads");
        let old =
            r#""stud_spacing":0.4,"joist_spacing":0.5,"rafter_spacing":0.6,"stock":0.038,"joist_depth":0.24,"rafter_depth":0.19,"material":null"#;
        let f = load(&format!("{{\"whole\":true,{old}}}"));
        assert!(f.enabled && f.whole && f.walls);
        let now = f.layout();
        assert_eq!([now.joist.to_string(), now.rafter.to_string(), now.exterior_stud.to_string()], ["38x240", "38x190", "2x6"]);
        assert_eq!((now.stud_spacing, now.joist_spacing, now.rafter_spacing), (0.4, 0.5, 0.6));
        assert!(!load(&format!("{{\"whole\":false,{old}}}")).enabled, "sizes alone make no frame");
        assert!(load(r#"{"areas":[{"ring":[{"x":0,"y":0},{"x":1,"y":0},{"x":1,"y":1}]}]}"#).enabled);
        assert!(!load(r#"{"enabled":false,"whole":true}"#).enabled, "switched off, it stays off");
        let thick = load(r#"{"whole":true,"stock":0.05,"joist_depth":0.2}"#).layout();
        assert_eq!([thick.interior_stud.to_string(), thick.joist.to_string()], ["50x89", "50x200"]);
        // Loaded and stored again it stays the same.
        assert_eq!(load(&serde_json::to_string(&f).expect("json")), f);
    }

    #[test]
    fn a_standard_gives_the_sizes_that_are_not_set() {
        let f = FrameSettings { standard: LumberStandard::Metric, joist: LumberSize::named("2x10"), ..Default::default() };
        let (all, metric) = (f.layout(), LumberStandard::Metric.layout());
        assert_eq!((&all.joist, &all.rafter), (&LumberSize::named("2x10").expect("known"), &metric.rafter));
        assert_ne!(metric.exterior_stud, FrameSettings::default().layout().exterior_stud);
        for s in [LumberStandard::NorthAmerican, LumberStandard::Metric] {
            let l = s.layout();
            assert!(l.exterior_stud.depth > l.interior_stud.depth && l.joist.depth > l.rafter.depth, "{s:?}");
            assert!([&l.exterior_stud, &l.interior_stud, &l.joist, &l.rafter].iter().all(|z| z.check("size").is_ok()));
        }
    }

    #[test]
    fn a_roof_without_trusses_writes_none_of_the_new_words() {
        let f = RoofFraming::default();
        let json = serde_json::to_string(&f).expect("json");
        assert!(!json.contains("system") && !json.contains("trussKind"));
    }

    #[test]
    fn the_choice_of_trusses_reads_back() {
        let f = RoofFraming { system: Some(RoofSystem::Trusses), truss_kind: Some(TrussKind::Fink), ..Default::default() };
        let json = serde_json::to_string(&f).expect("json");
        let back: RoofFraming = serde_json::from_str(&json).expect("loads");
        assert_eq!(back.system, Some(RoofSystem::Trusses));
        assert_eq!(back.truss_kind, Some(TrussKind::Fink));
    }

    #[test]
    fn a_kind_is_read_by_its_key() {
        for k in TrussKind::ALL {
            assert_eq!(TrussKind::parse(k.key()), Some(k));
            assert_eq!(TrussKind::parse(k.key().to_ascii_uppercase().as_str()), Some(k));
        }
        assert_eq!(TrussKind::parse("unknown"), None);
    }

    #[test]
    fn system_and_kind_keys_are_stable_case_insensitive_and_unique() {
        let mut systems = Vec::new();
        for system in RoofSystem::ALL {
            let key = system.key();
            assert!(!key.is_empty());
            assert_eq!(RoofSystem::parse(key), Some(system));
            assert_eq!(RoofSystem::parse(key.to_ascii_uppercase().as_str()), Some(system));
            assert!(!systems.contains(&key), "{key} repeats");
            systems.push(key);
        }
        assert_eq!(systems.len(), RoofSystem::ALL.len());
        assert_eq!(RoofSystem::parse(""), None);
        assert_eq!(RoofSystem::parse("rafters trusses"), None);

        let mut kinds: Vec<(&str, &str)> = Vec::new();
        for kind in TrussKind::ALL {
            let (key, label) = (kind.key(), kind.label());
            assert!(!key.is_empty() && !label.is_empty());
            assert_eq!(TrussKind::parse(key), Some(kind));
            assert_eq!(TrussKind::parse(key.to_ascii_uppercase().as_str()), Some(kind));
            assert!(!kinds.iter().any(|entry| entry.0 == key || entry.1 == label), "{key} or {label} repeats");
            kinds.push((key, label));
        }
        assert_eq!(kinds.len(), TrussKind::ALL.len());
        assert_eq!(TrussKind::parse(""), None);
        assert_eq!(TrussKind::parse("king post"), None);
    }

    #[test]
    fn stored_system_and_truss_kind_are_camel_case_and_round_trip() {
        let f = RoofFraming { system: Some(RoofSystem::Trusses), truss_kind: Some(TrussKind::Howe), ..Default::default() };
        let json = serde_json::to_string(&f).expect("json");
        assert!(json.contains("\"system\":\"trusses\""), "{json}");
        assert!(json.contains("\"trussKind\":\"howe\""), "{json}");
        let back: RoofFraming = serde_json::from_str(&json).expect("loads");
        assert_eq!(back, f);

        let none = serde_json::to_string(&RoofFraming::default()).expect("json");
        assert!(!none.contains("system") && !none.contains("trussKind") && !none.contains("truss_kind"), "{none}");
    }

    #[test]
    fn hostile_system_and_truss_kind_json_is_refused() {
        for bad in [
            r#"{"system":""}"#,
            r#"{"system":"trusses "}"#,
            r#"{"system":1}"#,
            r#"{"trussKind":""}"#,
            r#"{"trussKind":"king post"}"#,
            r#"{"trussKind":["kingPost"]}"#,
            r#"{"trussKind":{"name":"fink"}}"#,
        ] {
            assert!(serde_json::from_str::<RoofFraming>(bad).is_err(), "{bad} accepted");
        }
    }

    #[test]
    fn null_system_and_truss_kind_load_as_no_choice_and_stay_out_of_json() {
        let f: RoofFraming = serde_json::from_str(r#"{"system":null,"trussKind":null}"#).expect("loads");
        assert_eq!(f, RoofFraming::default());
        assert_eq!(f.system, None);
        assert_eq!(f.truss_kind, None);
        let json = serde_json::to_string(&f).expect("json");
        assert!(!json.contains("system") && !json.contains("trussKind") && !json.contains("truss_kind"), "{json}");
    }

    #[test]
    fn roof_framing_with_a_truss_choice_refuses_a_non_finite_plane_point() {
        let mut f = RoofFraming { system: Some(RoofSystem::Trusses), truss_kind: Some(TrussKind::Mono), ..Default::default() };
        assert!(f.check().is_ok());
        f.planes.push(PlaneFraming { at: Vec2::new(f64::NAN, 0.0), rafter: None, rafter_spacing: None });
        assert!(f.check().is_err());
    }

    #[test]
    fn the_framing_of_one_object_is_stored_and_dropped_when_unusable() {
        use super::super::{Level, Opening, Room, Wall};
        let mut m = ArchModel { levels: vec![Level::default()], ..Default::default() };
        let host = m.push_wall(Wall::new(Vec2::ZERO, Vec2::new(4.0, 0.0), 0.2));
        m.push_opening(Opening { host, offset: 2.0, ..Default::default() });
        m.push_room(Room { polygon: square(0.0), ..Default::default() });
        let plain = serde_json::to_string(&m).expect("json");
        assert!(!plain.contains("framing"), "nothing is written for a wall like the house's");
        assert_eq!(serde_json::from_str::<ArchModel>(&plain).expect("loads"), m);
        let own = WallFraming { stud: LumberSize::named("2x8"), corner: Some(CornerLayout::TwoAndClips), bearing: Some(true), ..Default::default() };
        let round = OpeningFraming { header_plies: Some(3), header_side: Some(HeaderSide::Outside), ..Default::default() };
        m.walls[0].framing = Some(Box::new(own.clone()));
        m.openings[0].framing = Some(Box::new(round.clone()));
        let under = RoomFraming { joist_direction: Some(90.0), joist: LumberSize::named("2x8"), blocking: Some(true), ..Default::default() };
        m.rooms[0].framing = Some(Box::new(under.clone()));
        assert_eq!(m.validate(), Vec::<String>::new());
        let back: ArchModel = serde_json::from_str(&serde_json::to_string(&m).expect("json")).expect("loads");
        assert_eq!(back, m);
        m.walls[0].framing = Some(Box::new(WallFraming { stud_spacing: Some(f64::NAN), ..own }));
        m.openings[0].framing = Some(Box::new(OpeningFraming { trimmers: Some(u32::MAX), ..round }));
        m.rooms[0].framing = Some(Box::new(RoomFraming { joist_direction: Some(f64::NAN), ..under }));
        assert_eq!(m.validate().len(), 3);
        assert!(m.walls[0].framing.is_none() && m.openings[0].framing.is_none() && m.rooms[0].framing.is_none());
    }

    #[test]
    fn each_framing_check_refuses_too_many_changes_by_hand() {
        use super::super::{EditPlace, MAX_MEMBER_EDITS, MemberEdit, PieceRef};

        let many: Vec<MemberEdit> = (0..=MAX_MEMBER_EDITS)
            .map(|_| MemberEdit::Remove { on: PieceRef { role: "stud".into(), place: EditPlace::Along(1.0), nth: 0 } })
            .collect();
        let wall = WallFraming { edits: many.clone(), ..WallFraming::default() };
        let room = RoomFraming { edits: many.clone(), ..RoomFraming::default() };
        let roof = RoofFraming { edits: many, ..RoofFraming::default() };
        assert!(wall.check().is_err());
        assert!(room.check().is_err());
        assert!(roof.check().is_err());
    }
}
