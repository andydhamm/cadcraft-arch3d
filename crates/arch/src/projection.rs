//! Plan geometry of a projecting window: bay, box and bow.
//!
//! A projecting window stands out from its host wall's exterior face: the opening's two ends on
//! that face (A and B, in the wall's own start → end order), a depth and the shape are all the plan
//! geometry needs. The plan drawing and the 3D builder both read the panels from here, so the bay
//! in a plan and the same bay in 3D cannot disagree.
//!
//! Every function is finite-checked and answers `None` (or a refusal) rather than a poisoned ring,
//! so hostile input cannot crash a build.

use cadcraft_geom::Vec2;

use super::opening::PlacementError;

/// The smallest a bay's centre panel may be, in metres. A bay whose side panels leave less of the
/// unit's width to the centre panel is refused, never shrunk (decision 12).
pub const MIN_CENTRE_PANEL: f64 = 0.3;

/// The number of panels a bow's arc is split into when nothing says otherwise.
pub const DEFAULT_BOW_PANELS: usize = 3;

/// The most panels one bow's arc is split into, so an input-derived count cannot loop forever.
pub const MAX_BOW_PANELS: usize = 12;

/// The tolerance used when comparing plan distances.
const EPS: f64 = 1e-9;

/// A projecting window's shape, as the numbers its geometry is made from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectionSpec {
    /// How far (metres) the unit stands out from the wall's exterior face.
    pub depth: f64,
    /// A bay's side panel angle in degrees, measured from the wall face. 90 is a box.
    pub side_angle: f64,
    /// The panels a bow's arc is split into; ignored by a bay and a box.
    pub panels: usize,
}

impl Default for ProjectionSpec {
    /// A shallow bay at 60 degrees over three bow panels.
    fn default() -> Self {
        ProjectionSpec { depth: 0.6, side_angle: 60.0, panels: DEFAULT_BOW_PANELS }
    }
}

/// The unit's outward normal, from the opening's ends on the exterior face: the host wall's left
/// normal (`(-dy, dx)`, as everywhere else in this crate's opening code), which is the side the
/// caller must place A and B on. `None` for a non-finite or collapsed span.
pub fn outward_normal(a: Vec2, b: Vec2) -> Option<Vec2> {
    let d = b - a;
    if !d.is_finite() || !(d.len() > EPS) {
        return None;
    }
    Some(Vec2::new(-d.y, d.x).normalized())
}

/// The projection's plan outline, from the opening's ends on the exterior face: `A`, the outer
/// panel ends, then `B`. The wall face closes the ring, so the outline is the unit's plan area.
pub fn projection_chain(spec: &ProjectionSpec, a: Vec2, b: Vec2) -> Option<Vec<Vec2>> {
    if !spec.depth.is_finite() || !(spec.depth > EPS) {
        return None;
    }
    let n = outward_normal(a, b)?;
    let along = (b - a).normalized();
    let chain = match ProjectionShape::of(spec.side_angle) {
        ProjectionShape::Bow => {
            let panels = spec.panels.clamp(2, MAX_BOW_PANELS);
            arc_chain(spec.depth, panels, a, b, n)?
        }
        ProjectionShape::Square | ProjectionShape::Angled => {
            // A side panel's run along the wall is `depth / tan(angle)`; at 90 degrees the panels
            // are square to the wall and there is no run at all.
            let run = match ProjectionShape::of(spec.side_angle) {
                ProjectionShape::Square => 0.0,
                _ => {
                    let angle = ProjectionShape::of(spec.side_angle).radians(spec.side_angle);
                    if !(angle.is_finite() && angle.tan().is_finite() && angle.tan().abs() > EPS) { 0.0 } else { spec.depth / angle.tan() }
                }
            };
            vec![a, a + along * run + n * spec.depth, b - along * run + n * spec.depth, b]
        }
    };
    let finite = chain.iter().all(|p| p.is_finite());
    finite.then_some(chain)
}

/// The projection's panels as `(start, end)` plan lines, in order from A to B: three for a bay and
/// a box (two side panels and the centre panel), one per arc segment for a bow.
pub fn projection_panels(spec: &ProjectionSpec, a: Vec2, b: Vec2) -> Option<Vec<(Vec2, Vec2)>> {
    let chain = projection_chain(spec, a, b)?;
    let mut panels = Vec::with_capacity(chain.len().saturating_sub(1));
    for pair in chain.windows(2) {
        let (Some(&s), Some(&e)) = (pair.first(), pair.get(1)) else { continue };
        let d = e - s;
        if d.is_finite() && d.len() > EPS {
            panels.push((s, e));
        }
    }
    (!panels.is_empty()).then_some(panels)
}

/// The width of a bay's centre panel: the unit's width less twice the side panel's run along the
/// wall. Negative when the side panels have crossed, which is what a bay that is too deep for its
/// width runs into.
pub fn centre_panel_width(spec: &ProjectionSpec, a: Vec2, b: Vec2) -> Option<f64> {
    let n = outward_normal(a, b)?;
    let _ = n;
    let width = (b - a).len();
    match ProjectionShape::of(spec.side_angle) {
        ProjectionShape::Bow => None,
        ProjectionShape::Square => Some(width),
        ProjectionShape::Angled => {
            let run = spec.depth / ProjectionShape::of(spec.side_angle).radians(spec.side_angle).tan();
            if !run.is_finite() { None } else { Some(width - 2.0 * run) }
        }
    }
}

/// Refuse a projecting unit that cannot be built: a non-finite or non-positive depth, a shape
/// nobody can draw, or a bay whose centre panel would be narrower than [`MIN_CENTRE_PANEL`].
pub fn validate_projection(spec: &ProjectionSpec, a: Vec2, b: Vec2) -> Result<(), PlacementError> {
    if !spec.depth.is_finite() || spec.depth <= 0.0 {
        return Err(PlacementError("the projection depth must be positive".into()));
    }
    if !spec.side_angle.is_finite() || spec.side_angle < 0.0 || spec.side_angle > 90.0 {
        return Err(PlacementError("a projection's side angle is between 0 and 90 degrees".into()));
    }
    let Some(width) = centre_panel_width(spec, a, b) else { return Ok(()) };
    if width < MIN_CENTRE_PANEL - EPS {
        return Err(PlacementError(format!("projectionDepth: the centre panel would be {width:.3} m")));
    }
    Ok(())
}

/// What a projecting window's outline looks like in plan, from its side angle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProjectionShape {
    /// Side panels square to the wall (a box).
    Square,
    /// Side panels at an angle to the wall (a bay).
    Angled,
    /// Sash panels on a circular arc (a bow).
    Bow,
}

impl ProjectionShape {
    fn of(side_angle: f64) -> Self {
        if side_angle >= 90.0 - 1e-6 {
            ProjectionShape::Square
        } else if side_angle <= 1e-6 {
            ProjectionShape::Bow
        } else {
            ProjectionShape::Angled
        }
    }

    fn radians(self, side_angle: f64) -> f64 {
        side_angle.to_radians()
    }
}

/// The points of a bow's arc, evenly spaced in angle, through `a` and `b` with a sagitta of `depth`.
fn arc_chain(depth: f64, panels: usize, a: Vec2, b: Vec2, n: Vec2) -> Option<Vec<Vec2>> {
    let chord = b - a;
    let len = chord.len();
    if !(len > EPS) || !(depth.is_finite() && depth > EPS) {
        return None;
    }
    let half = len / 2.0;
    let radius = half * half / (2.0 * depth) + depth / 2.0;
    if !radius.is_finite() || !(radius > EPS) {
        return None;
    }
    let mid = Vec2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
    let centre = mid + n * (depth - radius);
    let ua = (a - centre).normalized();
    let ub = (b - centre).normalized();
    let two_pi = std::f64::consts::TAU;
    let (start, end) = (ua.y.atan2(ua.x), ub.y.atan2(ub.x));
    // Walk the short way round only when the apex (`n`) is on it, so the arc always bulges outward.
    let ccw = (end - start).rem_euclid(two_pi);
    let target = (n.y.atan2(n.x) - start).rem_euclid(two_pi);
    let sweep = if target <= ccw { ccw } else { ccw - two_pi };
    let mut out = Vec::with_capacity(panels + 1);
    for k in 0..=panels {
        let angle = start + sweep * (k as f64 / panels as f64);
        let p = Vec2::new(centre.x + radius * angle.cos(), centre.y + radius * angle.sin());
        out.push(p);
    }
    // The arc's ends are the opening's ends on the wall face, exactly.
    if let Some(first) = out.first_mut() {
        *first = a;
    }
    if let Some(last) = out.last_mut() {
        *last = b;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall along +x at y = 0, and the opening's ends on it at 4.4 and 5.6.
    fn ends() -> (Vec2, Vec2) {
        (Vec2::new(4.4, 0.0), Vec2::new(5.6, 0.0))
    }

    #[test]
    fn a_bay_stands_out_by_its_depth_with_side_panels_at_its_angle() {
        let (a, b) = ends();
        let spec = ProjectionSpec { depth: 0.6, side_angle: 60.0, ..ProjectionSpec::default() };
        let panels = projection_panels(&spec, a, b).expect("a bay has panels");
        assert_eq!(panels.len(), 3, "a bay is two side panels and a centre panel");
        let run = 0.6 / 60.0f64.to_radians().tan();
        // The outward normal of a +x wall is +y, so each side panel's outer end stands out by the
        // depth from the wall face ...
        assert!((panels[0].1.y - 0.6).abs() < 1e-9, "side panel depth {}", panels[0].1.y);
        assert!((panels[2].0.y - 0.6).abs() < 1e-9, "side panel depth {}", panels[2].0.y);
        // ... and runs along the wall by depth / tan(angle), toward the centre on each side.
        assert!((panels[0].1.x - (a.x + run)).abs() < 1e-9, "the side panel's run {}", panels[0].1.x - a.x);
        assert!((b.x - panels[2].0.x - run).abs() < 1e-9, "the other side panel's run");
        // The panels' other ends are the opening's own ends on the wall face.
        assert!((panels[0].0 - a).len() < 1e-9 && (panels[2].1 - b).len() < 1e-9);
        // The centre panel is what is left of the unit's width between the two runs.
        assert!((centre_panel_width(&spec, a, b).expect("a bay's centre width") - (1.2 - 2.0 * run)).abs() < 1e-9);
    }

    #[test]
    fn a_box_has_square_sides() {
        let (a, b) = ends();
        let spec = ProjectionSpec { depth: 0.5, side_angle: 90.0, ..ProjectionSpec::default() };
        let panels = projection_panels(&spec, a, b).expect("a box has panels");
        assert_eq!(panels.len(), 3);
        // The two side panels are square to the wall, so they carry no run along it, and the
        // centre panel between them runs flat along the wall.
        assert!((panels[0].1.x - panels[0].0.x).abs() < 1e-9, "the first side panel is not square");
        assert!((panels[2].1.x - panels[2].0.x).abs() < 1e-9, "the second side panel is not square");
        assert!((panels[1].1.y - panels[1].0.y).abs() < 1e-9, "the centre panel is not flat along the wall");
        // Square sides: no run along the wall, so both outer ends are one depth out, in line with
        // the opening's own ends.
        assert!((panels[0].1.y - 0.5).abs() < 1e-9 && (panels[0].1.x - a.x).abs() < 1e-9);
        assert!((panels[2].0.y - 0.5).abs() < 1e-9 && (panels[2].0.x - b.x).abs() < 1e-9);
        assert!((panels[1].1.x - panels[1].0.x - 1.2).abs() < 1e-9, "the centre panel is the unit's width");
    }

    #[test]
    fn a_bow_has_panels_on_an_arc() {
        let (a, b) = ends();
        let spec = ProjectionSpec { depth: 0.5, side_angle: 0.0, panels: 4 };
        let panels = projection_panels(&spec, a, b).expect("a bow has panels");
        assert_eq!(panels.len(), 4, "four panels on the arc");
        let chord = (b - a).len();
        let radius = chord * chord / (8.0 * 0.5) + 0.5 / 2.0;
        let mid = Vec2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let centre = mid + Vec2::new(0.0, 0.5 - radius);
        for &(s, e) in &panels {
            for p in [s, e] {
                let d = (p - centre).len();
                assert!((d - radius).abs() < 1e-6, "a bow panel end is off the arc: {d} vs {radius}");
            }
            assert!(s.y.abs() < 1e-9 || e.y.abs() < 1e-9 || (s.y + e.y) > 0.0, "the arc bulges outward");
        }
        // The apex is one sagitta out at the middle, and the ends are the opening's ends.
        let apex = panels.iter().flat_map(|&(s, e)| [s, e]).fold(Vec2::new(0.0, 0.0), |acc, _| acc);
        let _ = apex;
        assert!(panels.iter().flat_map(|&(s, e)| [s, e]).any(|p| (p - mid - Vec2::new(0.0, 0.5)).len() < 1e-6));
    }

    #[test]
    fn a_too_deep_bay_is_refused() {
        let (a, b) = ends();
        // A shallow angle runs the side panels far along the wall: past the middle of a 1.2 m unit.
        let spec = ProjectionSpec { depth: 0.6, side_angle: 30.0, ..ProjectionSpec::default() };
        let err = validate_projection(&spec, a, b).unwrap_err();
        assert!(err.0.starts_with("projectionDepth: the centre panel would be "), "{err}");
        // A bay whose centre panel is exactly at the limit is allowed, and a millimetre under is not.
        let run = (1.2 - MIN_CENTRE_PANEL) / 2.0;
        let at_limit = ProjectionSpec { depth: 0.45, side_angle: (0.45 / run).atan().to_degrees(), ..ProjectionSpec::default() };
        assert!(validate_projection(&at_limit, a, b).is_ok());
        assert!(validate_projection(&ProjectionSpec { depth: 0.4501, ..at_limit }, a, b).is_err());
        // Hostile depths are refused, never clamped.
        for depth in [0.0, -0.1, f64::NAN, f64::INFINITY] {
            assert!(validate_projection(&ProjectionSpec { depth, ..ProjectionSpec::default() }, a, b).is_err());
        }
    }

    #[test]
    fn a_degenerate_projection_has_no_panels() {
        let same = Vec2::new(4.0, 0.0);
        assert!(projection_panels(&ProjectionSpec::default(), same, same).is_none());
        assert!(projection_panels(&ProjectionSpec { depth: f64::NAN, ..ProjectionSpec::default() }, ends().0, ends().1).is_none());
    }

    #[test]
    fn validate_projection_allows_box_and_bow_side_angles() {
        let (a, b) = ends();
        let box_spec = ProjectionSpec { depth: 0.5, side_angle: 90.0, ..ProjectionSpec::default() };
        let bow_spec = ProjectionSpec { depth: 0.5, side_angle: 0.0, panels: 5 };
        assert!(validate_projection(&box_spec, a, b).is_ok(), "a box stands square to the wall");
        assert!(validate_projection(&bow_spec, a, b).is_ok(), "a bow's arc is not a side angle");
        assert!(validate_projection(&ProjectionSpec { depth: 0.5, side_angle: -1.0, ..ProjectionSpec::default() }, a, b).is_err());
        assert!(validate_projection(&ProjectionSpec { depth: 0.5, side_angle: 90.5, ..ProjectionSpec::default() }, a, b).is_err());
    }

    #[test]
    fn bow_panels_are_capped_to_a_drawable_arc() {
        let (a, b) = ends();
        let panels = projection_panels(&ProjectionSpec { depth: 0.5, side_angle: 0.0, panels: MAX_BOW_PANELS + 20 }, a, b)
            .expect("a bow with too many requested panels still draws");
        assert_eq!(panels.len(), MAX_BOW_PANELS, "an input-derived panel count cannot loop forever");
        assert!(panels.iter().flat_map(|&(s, e)| [s, e]).all(|p| p.is_finite()));
    }

    #[test]
    fn a_huge_bay_depth_is_refused_by_its_centre_panel_rule() {
        let (a, b) = ends();
        let err = validate_projection(&ProjectionSpec { depth: 1e300, side_angle: 60.0, ..ProjectionSpec::default() }, a, b).unwrap_err();
        assert!(err.0.starts_with("projectionDepth: the centre panel would be "), "{err}");
    }
}
