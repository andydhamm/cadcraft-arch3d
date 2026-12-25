//! Posts and the beams that join them.
//!
//! Plain data on [`super::ArchModel`]; the meshes live in `crates/arch3d`, the plan drawing in
//! `crates/render` and the commands in `crates/engine`. They are not walls: they make no rooms,
//! joins or roof footprints.

use super::curve::WallCurve;
use super::timber::{BeamParts, PostParts};
use super::{ArchId, ArchModel, Wall};
use crate::Handle;
use cadcraft_geom::Vec2;
use serde::{Deserialize, Serialize};

/// Offset within the arch-handle range reserved for post proxy handles (label `pt{n}`).
pub const POST_HANDLE_OFFSET: u64 = 0x90000;
/// Offset within the arch-handle range reserved for beam proxy handles (label `bm{n}`).
pub const BEAM_HANDLE_OFFSET: u64 = 0x98000;
/// Most posts in a drawing.
pub const MAX_POSTS: usize = 4096;
/// Most beams in a drawing.
pub const MAX_BEAMS: usize = 4096;
/// The layer posts are drawn on.
pub const POST_LAYER: &str = "S-COLS";
/// The layer beams are drawn on.
pub const BEAM_LAYER: &str = "S-BEAM";
/// The smallest and largest cross-section of a post or a beam (m).
pub const FRAMING_SECTION: (f64, f64) = (0.01, 3.0);
/// The smallest and largest height of a post (m).
pub const POST_HEIGHT: (f64, f64) = (0.01, 100.0);
/// The shortest and longest beam (m).
pub const BEAM_LENGTH: (f64, f64) = (0.01, 1000.0);
/// Furthest a post or a beam end may be from the origin, in plan and in height (m).
const MAX_AT: f64 = 1e6;

/// The cross-section of a post.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PostShape {
    #[default]
    Square,
    Round,
}

/// Sides of a round post's outline.
const ROUND_SIDES: u32 = 32;

/// A square or round post standing on a level's floor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Post {
    pub id: ArchId,
    pub level: u32,
    /// The centre of the post in plan.
    pub at: Vec2,
    pub shape: PostShape,
    /// The side of its cross-section, or its diameter when round (m).
    pub size: f64,
    /// Its height above the level's floor (m).
    pub height: f64,
    /// Turn of its cross-section about its centre, in degrees counter-clockwise.
    pub rotation: f64,
    /// The material key of its faces, if not the default.
    pub material: Option<String>,
    pub layer: String,
    /// The pier, trim and taper it has beyond a plain prism.
    #[serde(skip_serializing_if = "PostParts::is_plain")]
    pub parts: PostParts,
}

impl Default for Post {
    fn default() -> Self {
        Post {
            id: ArchId(0),
            level: 0,
            at: Vec2::ZERO,
            shape: PostShape::Square,
            size: 0.14,
            height: 2.4,
            rotation: 0.0,
            material: None,
            layer: POST_LAYER.to_string(),
            parts: PostParts::default(),
        }
    }
}

impl Post {
    /// What is wrong with the post's numbers, if anything.
    pub fn check(&self) -> Result<(), String> {
        check_point("at", self.at)?;
        check_range("size", self.size, FRAMING_SECTION)?;
        check_range("height", self.height, POST_HEIGHT)?;
        if !self.rotation.is_finite() {
            return Err("`rotation` must be a finite angle".to_string());
        }
        if self.parts.is_plain() { Ok(()) } else { self.parts.check(self.size, self.height) }
    }

    /// The unit vector its paired shafts stand along.
    pub fn axis(&self) -> Vec2 {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        Vec2::new(cos, sin)
    }

    /// The centres of its shafts: one, or two a pair apart.
    pub fn shafts(&self) -> Vec<Vec2> {
        let half = self.axis() * (self.parts.pair / 2.0);
        if self.parts.pair > 0.0 { vec![self.at - half, self.at + half] } else { vec![self.at] }
    }

    /// Its footprint in plan: the pier, if it has one, then each shaft.
    pub fn plan_rings(&self) -> Vec<Vec<Vec2>> {
        let pier = self.parts.pier.as_ref().map(|p| self.pier_ring(p.width / 2.0));
        let shaft = |at| Post { at, ..self.clone() }.outline();
        pier.into_iter().chain(self.shafts().into_iter().map(shaft)).collect()
    }

    /// The rectangle `half` to each side of its shafts, counter-clockwise.
    pub fn pier_ring(&self, half: f64) -> Vec<Vec2> {
        let u = self.axis();
        let (a, b) = (u * (half + self.parts.pair / 2.0), u.perp() * half);
        vec![self.at - a - b, self.at + a - b, self.at + a + b, self.at - a + b]
    }

    /// How far the head of its shafts reaches from its centre along the unit vector `dir`.
    pub fn head_reach(&self, dir: Vec2) -> f64 {
        let u = self.axis();
        let (along, across) = (u.dot(dir).abs(), u.perp().dot(dir).abs());
        let half = if self.parts.top_size > 0.0 { self.parts.top_size } else { self.size } / 2.0;
        let own = if self.shape == PostShape::Round { half } else { half * (along + across) };
        self.parts.pair / 2.0 * along + own
    }

    /// The corners of the cross-section in plan, counter-clockwise.
    pub fn outline(&self) -> Vec<Vec2> {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let u = Vec2::new(cos, sin) * (self.size / 2.0);
        let v = u.perp();
        if self.shape == PostShape::Round {
            let turn = |i: u32| (std::f64::consts::TAU * f64::from(i) / f64::from(ROUND_SIDES)).sin_cos();
            return (0..ROUND_SIDES).map(turn).map(|(s, c)| self.at + u * c + v * s).collect();
        }
        vec![self.at - u - v, self.at + u - v, self.at + u + v, self.at - u + v]
    }

    /// Whether `p` lies on the post's cross-section (a circle round its corners).
    pub fn covers(&self, p: Vec2) -> bool {
        self.at.dist(p) <= self.size * std::f64::consts::FRAC_1_SQRT_2 + self.parts.pair / 2.0 + 0.01
    }
}

/// A beam between two points in plan: straight, or following an arc.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Beam {
    pub id: ArchId,
    pub level: u32,
    pub start: Vec2,
    pub end: Vec2,
    /// The arc it follows, in the frame of its ends; `None` is straight.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<WallCurve>,
    pub width: f64,
    pub depth: f64,
    /// The height of its underside above the level's floor (m); `None` rests it on the posts.
    pub bottom: Option<f64>,
    /// The material key of its faces, if not the default.
    pub material: Option<String>,
    pub layer: String,
    /// The shaped ends, the arch and the braces it has beyond a plain prism.
    #[serde(skip_serializing_if = "BeamParts::is_plain")]
    pub parts: BeamParts,
}

impl Default for Beam {
    fn default() -> Self {
        Beam {
            id: ArchId(0),
            level: 0,
            start: Vec2::ZERO,
            end: Vec2::new(1.0, 0.0),
            curve: None,
            width: 0.14,
            depth: 0.24,
            bottom: None,
            material: None,
            layer: BEAM_LAYER.to_string(),
            parts: BeamParts::default(),
        }
    }
}

impl Beam {
    /// What is wrong with the beam's numbers, if anything.
    pub fn check(&self) -> Result<(), String> {
        check_point("from", self.start)?;
        check_point("to", self.end)?;
        check_range("width", self.width, FRAMING_SECTION)?;
        check_range("depth", self.depth, FRAMING_SECTION)?;
        check_range("length", self.start.dist(self.end), BEAM_LENGTH)?;
        if let Some(c) = self.curve {
            let arc = c.is_valid().then(|| c.placed(self.start, self.end));
            let radius = arc.map(|a| a.min_radius()).filter(|r| r.is_finite());
            if radius.is_none_or(|r| r <= self.width / 2.0) {
                return Err("the arc is unusable or tighter than the beam is wide".to_string());
            }
            check_range("length", self.length(), BEAM_LENGTH)?;
        }
        self.parts.check(self.curve.is_some())?;
        match self.bottom {
            Some(z) => check_range("bottom", z, (-POST_HEIGHT.1, POST_HEIGHT.1)),
            None => Ok(()),
        }
    }

    /// The beam as a wall, for the curve's geometry.
    fn as_wall(&self) -> Wall {
        Wall { curve: self.curve, ..Wall::new(self.start, self.end, self.width) }
    }

    /// Length along the centre line.
    pub fn length(&self) -> f64 {
        if self.curve.is_some() { self.as_wall().length() } else { self.start.dist(self.end) }
    }

    /// The beam's footprint in plan, counter-clockwise; empty when its ends coincide.
    pub fn outline(&self) -> Vec<Vec2> {
        if self.curve.is_some() {
            let half = self.width / 2.0;
            return self.as_wall().path().map_or_else(Vec::new, |p| p.band(0.0, p.length(), -half, half));
        }
        let dir = (self.end - self.start).normalized();
        if !dir.is_finite() || dir == Vec2::ZERO {
            return Vec::new();
        }
        let n = dir.perp() * (self.width / 2.0);
        let (a, b) = (self.start - dir * self.parts.overhang, self.end + dir * self.parts.overhang);
        vec![a - n, b - n, b + n, a + n]
    }
}

fn check_range(name: &str, v: f64, (lo, hi): (f64, f64)) -> Result<(), String> {
    if v.is_finite() && v >= lo && v <= hi { Ok(()) } else { Err(format!("`{name}` must be between {lo} and {hi} m")) }
}

fn check_point(name: &str, p: Vec2) -> Result<(), String> {
    if p.is_finite() && p.x.abs() <= MAX_AT && p.y.abs() <= MAX_AT { Ok(()) } else { Err(format!("`{name}` must be a finite point")) }
}

/// The handle of post `id`.
pub fn post_handle(id: ArchId) -> Handle {
    Handle(super::ARCH_HANDLE_BASE.saturating_add(POST_HANDLE_OFFSET).saturating_add(u64::from(id.0)))
}

/// The handle of beam `id`.
pub fn beam_handle(id: ArchId) -> Handle {
    Handle(super::ARCH_HANDLE_BASE.saturating_add(BEAM_HANDLE_OFFSET).saturating_add(u64::from(id.0)))
}

fn id_in(h: Handle, offset: u64) -> Option<ArchId> {
    let low = h.0.checked_sub(super::ARCH_HANDLE_BASE.saturating_add(offset))?;
    u32::try_from(low).ok().filter(|n| *n < 1 << 15).map(ArchId)
}

/// The post behind proxy handle `h`.
pub fn post_id_of_handle(h: Handle) -> Option<ArchId> {
    id_in(h, POST_HANDLE_OFFSET)
}

/// The beam behind proxy handle `h`.
pub fn beam_id_of_handle(h: Handle) -> Option<ArchId> {
    id_in(h, BEAM_HANDLE_OFFSET)
}

/// Whether `h` falls in the post handle range.
pub fn is_post_handle(h: Handle) -> bool {
    post_id_of_handle(h).is_some()
}

/// Whether `h` falls in the beam handle range.
pub fn is_beam_handle(h: Handle) -> bool {
    beam_id_of_handle(h).is_some()
}

/// `pt{n}`.
pub fn post_label(id: ArchId) -> String {
    format!("pt{}", id.0)
}

/// `bm{n}`.
pub fn beam_label(id: ArchId) -> String {
    format!("bm{}", id.0)
}

impl ArchModel {
    /// Add a post and return its new id.
    pub fn push_post(&mut self, mut p: Post) -> ArchId {
        let id = ArchId(self.next_post_id);
        self.next_post_id = self.next_post_id.saturating_add(1);
        p.id = id;
        self.posts.push(p);
        id
    }

    /// The post with id `id`.
    pub fn post(&self, id: ArchId) -> Option<&Post> {
        self.posts.iter().find(|p| p.id == id)
    }

    /// Add a beam and return its new id.
    pub fn push_beam(&mut self, mut b: Beam) -> ArchId {
        let id = ArchId(self.next_beam_id);
        self.next_beam_id = self.next_beam_id.saturating_add(1);
        b.id = id;
        self.beams.push(b);
        id
    }

    /// The beam with id `id`.
    pub fn beam(&self, id: ArchId) -> Option<&Beam> {
        self.beams.iter().find(|b| b.id == id)
    }

    /// The height of `beam`'s underside above its level's floor: the one given, else the top of
    /// the taller post under its ends, else hung with its top at the level's ceiling.
    pub fn beam_bottom(&self, beam: &Beam) -> f64 {
        if let Some(z) = beam.bottom {
            return z;
        }
        let posts = self.posts.iter().filter(|p| p.level == beam.level && (p.covers(beam.start) || p.covers(beam.end)));
        posts.map(|p| p.height).reduce(f64::max).unwrap_or_else(|| {
            let ceiling = self.level(beam.level).map_or(2.4, |l| l.ceiling_height);
            (ceiling - beam.depth).max(0.0)
        })
    }

    /// Drop posts and beams with unusable numbers or a repeated id, cap both lists and keep the
    /// id counters ahead. Returns what was dropped.
    pub(super) fn validate_framing(&mut self) -> Vec<String> {
        let mut messages = Vec::new();
        let mut seen = std::collections::HashSet::new();
        self.posts.retain(|p| match p.check() {
            Ok(()) if seen.insert(p.id) => true,
            Ok(()) => {
                messages.push(format!("{}: duplicate id, dropped", post_label(p.id)));
                false
            }
            Err(e) => {
                messages.push(format!("{}: {e}, dropped", post_label(p.id)));
                false
            }
        });
        seen.clear();
        self.beams.retain(|b| match b.check() {
            Ok(()) if seen.insert(b.id) => true,
            Ok(()) => {
                messages.push(format!("{}: duplicate id, dropped", beam_label(b.id)));
                false
            }
            Err(e) => {
                messages.push(format!("{}: {e}, dropped", beam_label(b.id)));
                false
            }
        });
        if self.posts.len() > MAX_POSTS {
            messages.push(format!("model has {} posts, max {MAX_POSTS}", self.posts.len()));
            self.posts.truncate(MAX_POSTS);
        }
        if self.beams.len() > MAX_BEAMS {
            messages.push(format!("model has {} beams, max {MAX_BEAMS}", self.beams.len()));
            self.beams.truncate(MAX_BEAMS);
        }
        for p in &self.posts {
            self.next_post_id = self.next_post_id.max(p.id.0.saturating_add(1));
        }
        for b in &self.beams {
            self.next_beam_id = self.next_beam_id.max(b.id.0.saturating_add(1));
        }
        messages
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(x: f64, height: f64) -> Post {
        Post { at: Vec2::new(x, 0.0), height, ..Default::default() }
    }

    #[test]
    fn a_beam_rests_on_the_taller_post_under_its_ends() {
        let mut m = ArchModel::default();
        let beam = Beam { start: Vec2::ZERO, end: Vec2::new(3.0, 0.0), ..Default::default() };
        // No posts: its top is at the ceiling.
        assert!(m.beam_bottom(&beam) + beam.depth - m.levels[0].ceiling_height < 1e-9);
        m.push_post(post(0.0, 2.0));
        m.push_post(post(3.0, 2.2));
        m.push_post(post(1.5, 2.3));
        assert_eq!(m.beam_bottom(&beam), 2.2, "a post under the middle is not an end post");
        assert_eq!(m.beam_bottom(&Beam { bottom: Some(1.0), ..beam }), 1.0);
    }

    #[test]
    fn hostile_posts_and_beams_are_dropped_and_capped() {
        let mut m = ArchModel::default();
        m.push_post(post(0.0, 2.0));
        m.push_post(post(f64::NAN, 2.0));
        m.push_post(post(0.0, 1e300));
        m.posts.push(m.posts[0].clone());
        m.push_beam(Beam::default());
        m.push_beam(Beam { end: Vec2::ZERO, ..Default::default() });
        m.push_beam(Beam { width: -1.0, ..Default::default() });
        assert!(!m.validate().is_empty());
        assert_eq!((m.posts.len(), m.beams.len()), (1, 1));
        m.posts = (0..=MAX_POSTS as u32).map(|i| Post { id: ArchId(i), ..Default::default() }).collect();
        m.next_post_id = 0;
        m.validate();
        assert_eq!((m.posts.len(), m.next_post_id), (MAX_POSTS, MAX_POSTS as u32));
    }

    #[test]
    fn a_model_without_framing_writes_none_and_loads() {
        let m = ArchModel::default();
        let json = serde_json::to_value(&m).expect("serializes");
        for key in ["posts", "beams", "next_post_id", "next_beam_id"] {
            assert!(json.get(key).is_none(), "{key}");
        }
        assert!(m.is_empty());
        let mut with = m.clone();
        with.push_beam(Beam::default());
        assert!(!with.is_empty());
    }

    #[test]
    fn a_round_post_and_an_arc_beam_have_round_outlines() {
        let round = Post { shape: PostShape::Round, size: 0.2, ..Default::default() };
        assert!(round.outline().iter().all(|p| (p.dist(round.at) - 0.1).abs() < 1e-9));
        assert!(round.outline().len() > 8);
        let (a, b) = (Vec2::ZERO, Vec2::new(2.0, 0.0));
        let arc = super::super::curve::OvalArc::through(a, Vec2::new(1.0, 1.0), b).and_then(|arc| arc.to_curve());
        let beam = Beam { start: a, end: b, curve: arc, ..Default::default() };
        assert!(beam.check().is_ok() && (beam.length() - std::f64::consts::PI).abs() < 1e-3, "{}", beam.length());
        assert!(beam.outline().iter().any(|p| p.y > 1.0));
        assert!(Beam { width: 2.5, ..beam }.check().is_err(), "wider than the arc's diameter");
    }

    #[test]
    fn handles_are_their_own() {
        let id = ArchId(9);
        assert_eq!((post_id_of_handle(post_handle(id)), beam_id_of_handle(beam_handle(id))), (Some(id), Some(id)));
        assert!(!is_post_handle(beam_handle(id)) && !is_beam_handle(post_handle(id)));
        assert!(!is_post_handle(super::super::soffit_handle(id)) && !super::super::is_soffit_handle(post_handle(id)));
    }
}
