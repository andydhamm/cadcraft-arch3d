//! What a post or a beam may carry beyond its plain prism: a pier, a tapered or paired shaft, base
//! and capital trim; shaped ends, an arch below the beam and braces at its ends.
//!
//! Every size is stored; the meshes are worked out in `crates/arch3d`. A post or a beam without
//! any of it stores nothing and is built as before.

use super::framing::FRAMING_SECTION;
use serde::{Deserialize, Serialize};

/// The largest distance a trim or a cap may stand out (m).
const MAX_PROJECTION: f64 = 0.5;
/// The tallest pier, and the longest overhang, rise, reach or drop of a beam's parts (m).
const MAX_PART: f64 = 20.0;

pub(crate) fn within(name: &str, v: f64, lo: f64, hi: f64) -> Result<(), String> {
    if v.is_finite() && v >= lo && v <= hi { Ok(()) } else { Err(format!("`{name}` must be between {lo} and {hi} m")) }
}

/// Zero, or within the sizes a post or a beam may have.
fn section_or_none(name: &str, v: f64) -> Result<(), String> {
    if v == 0.0 { Ok(()) } else { within(name, v, FRAMING_SECTION.0, FRAMING_SECTION.1) }
}

/// The square pier a post stands on, with its cap.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pier {
    /// The side of the pier across the post (m). Under paired posts it is longer by their spacing.
    pub width: f64,
    /// Its height without the cap (m).
    pub height: f64,
    /// Thickness of the cap on it (m); 0 for none.
    pub cap: f64,
    /// How far the cap stands out over the pier (m).
    pub cap_overhang: f64,
    pub material: Option<String>,
    pub cap_material: Option<String>,
}

impl Default for Pier {
    fn default() -> Self {
        Pier { width: 0.5, height: 0.8, cap: 0.07, cap_overhang: 0.04, material: None, cap_material: None }
    }
}

/// The parts of a post beyond its plain shaft.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PostParts {
    /// The side or diameter of the shaft at its top (m); 0 keeps the post's size all the way up.
    pub top_size: f64,
    pub pier: Option<Pier>,
    /// Height of the trim round the foot of the shaft (m); 0 for none.
    pub base: f64,
    /// Height of the trim round the head of the shaft (m); 0 for none.
    pub capital: f64,
    /// How far the base and the capital stand out (m).
    pub projection: f64,
    pub trim_material: Option<String>,
    /// Distance between the centres of two shafts, along the post's own x axis (m); 0 for one shaft.
    pub pair: f64,
}

impl PostParts {
    /// Whether the post is a plain prism.
    pub fn is_plain(&self) -> bool {
        *self == PostParts::default()
    }

    /// The height below the shaft: the pier and its cap.
    pub fn stand(&self) -> f64 {
        self.pier.as_ref().map_or(0.0, |p| p.height + p.cap)
    }

    /// What is wrong with the parts on a post of `size` and `height`, if anything.
    pub fn check(&self, size: f64, height: f64) -> Result<(), String> {
        section_or_none("topSize", self.top_size)?;
        within("baseHeight", self.base, 0.0, MAX_PART)?;
        within("capitalHeight", self.capital, 0.0, MAX_PART)?;
        within("projection", self.projection, 0.0, MAX_PROJECTION)?;
        within("pairSpacing", self.pair, 0.0, MAX_PART)?;
        let widest = size.max(self.top_size);
        let trimmed = widest + if self.base > 0.0 || self.capital > 0.0 { 2.0 * self.projection } else { 0.0 };
        if self.pair > 0.0 && self.pair < trimmed {
            return Err(format!("paired posts must stand at least {trimmed:.3} m apart (`pairSpacing`)"));
        }
        if let Some(p) = &self.pier {
            within("pierWidth", p.width, FRAMING_SECTION.0, FRAMING_SECTION.1)?;
            within("pierHeight", p.height, 0.01, MAX_PART)?;
            within("pierCapThickness", p.cap, 0.0, 1.0)?;
            within("capOverhang", p.cap_overhang, 0.0, MAX_PROJECTION)?;
            if p.width < size {
                return Err("`pierWidth` must not be less than the post's size".to_string());
            }
        }
        let used = self.stand() + self.base + self.capital;
        if used + 0.05 > height {
            return Err(format!("the pier, base and capital take {used:.3} m, which leaves no shaft in a post of {height:.3} m"));
        }
        Ok(())
    }
}

/// How the ends of a beam are cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BeamEnd {
    #[default]
    Square,
    /// The lower half cut back at a slope.
    Bevel,
    /// The underside lifted by a third in a soft step.
    CloudLift,
    /// A hollow and a round, one above the other.
    Scroll,
}

impl BeamEnd {
    pub const ALL: [BeamEnd; 4] = [BeamEnd::Square, BeamEnd::Bevel, BeamEnd::CloudLift, BeamEnd::Scroll];

    pub fn key(self) -> &'static str {
        match self {
            BeamEnd::Square => "square",
            BeamEnd::Bevel => "bevel",
            BeamEnd::CloudLift => "cloudLift",
            BeamEnd::Scroll => "scroll",
        }
    }

    pub fn parse(s: &str) -> Option<BeamEnd> {
        BeamEnd::ALL.into_iter().find(|e| e.key().eq_ignore_ascii_case(s.trim()))
    }
}

/// The curve of an arch's underside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArchShape {
    /// Part of a circle, of a set rise.
    #[default]
    Segment,
    /// Half a circle: its rise is half the clear width.
    Round,
    /// Half an ellipse.
    Ellipse,
    /// Four-centred, with a low point at the crown.
    Tudor,
}

impl ArchShape {
    pub const ALL: [ArchShape; 4] = [ArchShape::Segment, ArchShape::Round, ArchShape::Ellipse, ArchShape::Tudor];

    pub fn key(self) -> &'static str {
        match self {
            ArchShape::Segment => "segment",
            ArchShape::Round => "round",
            ArchShape::Ellipse => "ellipse",
            ArchShape::Tudor => "tudor",
        }
    }

    pub fn parse(s: &str) -> Option<ArchShape> {
        ArchShape::ALL.into_iter().find(|e| e.key().eq_ignore_ascii_case(s.trim()))
    }
}

/// A timber arch under a beam, between the posts at its ends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BeamArch {
    pub shape: ArchShape,
    /// From the springing to the crown of the underside (m). A round arch takes half its width.
    pub rise: f64,
    /// Thickness of the timber over the crown (m).
    pub depth: f64,
    /// Its width across the beam (m); 0 takes the beam's.
    pub width: f64,
    /// Only a bent timber of `depth`, with the corners above it open; else it is solid up to the beam.
    pub open: bool,
    /// Width of the block at the crown (m); 0 for none.
    pub keystone: f64,
    pub material: Option<String>,
    pub keystone_material: Option<String>,
}

impl Default for BeamArch {
    fn default() -> Self {
        BeamArch { shape: ArchShape::Segment, rise: 0.3, depth: 0.1, width: 0.0, open: false, keystone: 0.0, material: None, keystone_material: None }
    }
}

/// The form of the piece in the corner between a beam and its post.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BraceShape {
    /// A straight strut.
    #[default]
    Straight,
    /// A strut bent to a quarter of an ellipse.
    Curved,
    /// A solid piece with a curved underside.
    Bracket,
    /// A block with a hollow and a round.
    Corbel,
}

impl BraceShape {
    pub const ALL: [BraceShape; 4] = [BraceShape::Straight, BraceShape::Curved, BraceShape::Bracket, BraceShape::Corbel];

    pub fn key(self) -> &'static str {
        match self {
            BraceShape::Straight => "straight",
            BraceShape::Curved => "curved",
            BraceShape::Bracket => "bracket",
            BraceShape::Corbel => "corbel",
        }
    }

    pub fn parse(s: &str) -> Option<BraceShape> {
        BraceShape::ALL.into_iter().find(|e| e.key().eq_ignore_ascii_case(s.trim()))
    }
}

/// The braces at both ends of a beam.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Brace {
    pub shape: BraceShape,
    /// How far it reaches along the beam from the post's face (m).
    pub reach: f64,
    /// How far it reaches down the post (m).
    pub drop: f64,
    /// Thickness of a strut (m).
    pub size: f64,
    /// Its width across the beam (m).
    pub width: f64,
    pub material: Option<String>,
}

impl Default for Brace {
    fn default() -> Self {
        Brace { shape: BraceShape::Straight, reach: 0.6, drop: 0.6, size: 0.1, width: 0.09, material: None }
    }
}

/// The parts of a beam beyond its plain prism.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BeamParts {
    /// How both ends are cut.
    pub ends: BeamEnd,
    /// How far the beam runs on past its two end points (m).
    pub overhang: f64,
    pub arch: Option<BeamArch>,
    pub brace: Option<Brace>,
}

impl BeamParts {
    /// Whether the beam is a plain prism.
    pub fn is_plain(&self) -> bool {
        *self == BeamParts::default()
    }

    /// What is wrong with the parts, if anything. `curved`: the beam follows an arc in plan.
    pub fn check(&self, curved: bool) -> Result<(), String> {
        if curved && !self.is_plain() {
            return Err("a beam curved in plan takes no shaped ends, arch or braces".to_string());
        }
        within("overhang", self.overhang, 0.0, MAX_PART)?;
        if let Some(a) = &self.arch {
            if a.shape != ArchShape::Round {
                within("archRise", a.rise, 0.01, MAX_PART)?;
            }
            within("archDepth", a.depth, FRAMING_SECTION.0, FRAMING_SECTION.1)?;
            section_or_none("archWidth", a.width)?;
            section_or_none("keystoneWidth", a.keystone)?;
        }
        if let Some(b) = &self.brace {
            within("braceReach", b.reach, 0.05, MAX_PART)?;
            within("braceDrop", b.drop, 0.05, MAX_PART)?;
            within("braceThickness", b.size, FRAMING_SECTION.0, FRAMING_SECTION.1)?;
            within("braceWidth", b.width, FRAMING_SECTION.0, FRAMING_SECTION.1)?;
            if matches!(b.shape, BraceShape::Straight | BraceShape::Curved) && b.size > 0.6 * b.reach.min(b.drop) {
                return Err("`braceThickness` must not pass 0.6 of the brace's reach or drop".to_string());
            }
        }
        if self.arch.is_some() && self.brace.is_some() {
            return Err("a beam takes an arch or braces, not both".to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ArchModel, Beam, Post};
    use super::*;
    use cadcraft_geom::Vec2;

    #[test]
    fn plain_posts_and_beams_store_no_parts() {
        let post = serde_json::to_value(Post::default()).expect("json");
        let beam = serde_json::to_value(Beam::default()).expect("json");
        assert!(post.get("parts").is_none() && beam.get("parts").is_none());
        let parts = PostParts { pier: Some(Pier::default()), ..Default::default() };
        let post = Post { parts, ..Default::default() };
        let back: Post = serde_json::from_value(serde_json::to_value(&post).expect("json")).expect("loads");
        assert_eq!(back, post);
    }

    #[test]
    fn parts_that_do_not_fit_are_refused_and_dropped() {
        let bad = [
            PostParts { top_size: f64::NAN, ..Default::default() },
            PostParts { pair: 0.1, ..Default::default() },
            PostParts { base: 1.5, capital: 1.0, ..Default::default() },
            PostParts { pier: Some(Pier { width: 0.05, ..Default::default() }), ..Default::default() },
            PostParts { pier: Some(Pier { height: 1e300, ..Default::default() }), ..Default::default() },
        ];
        let mut m = ArchModel::default();
        for parts in bad {
            let post = Post { parts, ..Default::default() };
            assert!(post.check().is_err(), "{post:?}");
            m.push_post(post);
        }
        let brace = Some(Brace::default());
        for parts in [
            BeamParts { overhang: -1.0, ..Default::default() },
            BeamParts { arch: Some(BeamArch { rise: f64::INFINITY, ..Default::default() }), ..Default::default() },
            BeamParts { arch: Some(BeamArch::default()), brace: brace.clone(), ..Default::default() },
            BeamParts { brace: Some(Brace { size: 0.5, ..Default::default() }), ..Default::default() },
        ] {
            let beam = Beam { parts, ..Default::default() };
            assert!(beam.check().is_err(), "{beam:?}");
            m.push_beam(beam);
        }
        assert!(BeamParts { brace, ..Default::default() }.check(true).is_err(), "not on a curved beam");
        assert_eq!(m.validate().len(), 9);
        assert!(m.posts.is_empty() && m.beams.is_empty());
    }

    #[test]
    fn the_plan_shows_the_pier_and_both_shafts_and_a_beam_runs_past_its_ends() {
        let parts = PostParts { pier: Some(Pier::default()), pair: 0.3, ..Default::default() };
        let post = Post { parts, size: 0.14, ..Default::default() };
        let rings = post.plan_rings();
        let wide = |r: &[Vec2]| r.iter().fold(f64::NEG_INFINITY, |m, p| m.max(p.x)) * 2.0;
        assert_eq!(rings.len(), 3);
        assert!((wide(&rings[0]) - 0.8).abs() < 1e-9, "the pier is as much longer as the shafts are apart");
        assert!((wide(&rings[2]) - 0.44).abs() < 1e-9);
        assert_eq!(Post::default().plan_rings(), vec![Post::default().outline()]);
        let beam = Beam { parts: BeamParts { overhang: 0.3, ..Default::default() }, ..Default::default() };
        let xs: Vec<f64> = beam.outline().iter().map(|p| p.x).collect();
        assert!(xs.iter().all(|x| (x + 0.3).abs() < 1e-9 || (x - 1.3).abs() < 1e-9), "{xs:?}");
        assert!((beam.length() - 1.0).abs() < 1e-12);
    }
}
