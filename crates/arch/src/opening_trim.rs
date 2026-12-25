//! Opening trim widths for molding breaks (phase 18).

use cadcraft_doc::arch::{ArchModel, Opening, OpeningKind, OpeningTrim, Side};
use cadcraft_geom::Vec2;

/// Whether the opening's casing is built on the given face of its host wall.
///
/// The face is the one named in `casing_sides` (default RIGHT: the wall's right face, the
/// exterior of a counter-clockwise ring). The width itself is passed through as it is — a
/// zero width adds nothing and a non-finite one reaches the caller, whose finiteness
/// guard refuses it (`trim_interval`); nothing here clamps.
pub fn casing_on_face(o: &Opening, side: Side) -> bool {
    match side {
        Side::Left => o.casing_sides.left,
        Side::Right => o.casing_sides.right,
    }
}

/// The trim interval along the host wall from its start: [s0, s1].
///
/// The jambs are centred on ±width/2 and `frame_width` wide; the casing adds
/// `casing_width` on the matching face. Returns None for non-finite input.
pub fn trim_interval(model: &ArchModel, o: &Opening, side: Side) -> Option<(f64, f64)> {
    let wall = model.wall(o.host)?;
    let w = o.width;
    if o.kind == OpeningKind::Niche {
        // A niche is open on its own face only.
        if o.face.unwrap_or(Side::Left) != side {
            return None;
        }
        let (s0, s1) = (o.offset - w / 2.0, o.offset + w / 2.0);
        return if s0.is_finite() && s1.is_finite() { Some((s0, s1)) } else { None };
    }
    let fw = if o.frame_width.is_finite() { o.frame_width.max(0.0) } else { 0.0 };
    let c = match dressed(o, side) {
        Some(t) => t.width + if t.plinth > 0.0 { PLINTH_PROUD } else { 0.0 },
        None if casing_on_face(o, side) => o.casing_width,
        None => 0.0,
    };
    let half = w / 2.0 + fw / 2.0 + c;
    let s0 = o.offset - half;
    let s1 = o.offset + half;
    if !s0.is_finite() || !s1.is_finite() {
        return None;
    }
    Some((s0, s1))
}

/// The top of the trim above the sill: height + casing width when built on that face.
///
/// A niche's trim is exactly its own opening, so its height never takes a casing.
pub fn trim_height(o: &Opening, side: Side) -> f64 {
    if o.kind == OpeningKind::Niche {
        return o.height;
    }
    if let Some(t) = dressed(o, side) {
        return o.height + t.head + t.cap;
    }
    let c = if casing_on_face(o, side) { o.casing_width } else { 0.0 };
    o.height + c
}

/// The line of the trim over a curved top, `half` wide to each side of the opening's middle: along the wall and up
/// from the sill, from right to left. Empty for a straight top.
pub fn trim_head(o: &Opening, side: Side, half: f64) -> Vec<Vec2> {
    use cadcraft_doc::arch::OpeningTop;
    if o.kind == OpeningKind::Niche || matches!(o.top, OpeningTop::Square | OpeningTop::Roof) {
        return Vec::new();
    }
    let outline = crate::opening_top::finished_outline(o, 0.0, None).unwrap_or_default();
    // A dressed door is a little wider over its plinths than over its boards.
    let proud = if dressed(o, side).is_some_and(|t| t.plinth > 0.0) { PLINTH_PROUD } else { 0.0 };
    outline.get(2..).map(|arch| crate::opening_top::around(arch, half - proud - o.width / 2.0)).unwrap_or_default()
}

/// How far the trim reaches below the sill: a dressed window's sill board and apron, or the board
/// that closes its frame at the foot.
pub fn trim_drop(o: &Opening, side: Side) -> f64 {
    match dressed(o, side) {
        Some(t) if o.kind == OpeningKind::Window => {
            if t.sill > 0.0 {
                t.sill + t.apron
            } else {
                t.width
            }
        }
        _ => 0.0,
    }
}

/// How much wider and thicker a plinth block is than the board on it (m).
pub const PLINTH_PROUD: f64 = 0.008;

/// The boards that stand in place of the plain casing on `side`, when the opening has them there.
pub fn dressed(o: &Opening, side: Side) -> Option<&OpeningTrim> {
    o.trim.as_ref().filter(|t| o.kind != OpeningKind::Niche && t.on(side == Side::Left) && t.check().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::OpeningSides;
    use cadcraft_doc::arch::{Opening, OpeningKind, Wall};
    use cadcraft_geom::Vec2;

    #[test]
    fn door_trim_is_width_plus_frame_plus_face_casings() {
        let mut model = ArchModel::default();
        let w = model.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() });
        let o = Opening {
            host: w,
            offset: 5.0,
            width: 0.9,
            height: 2.1,
            kind: OpeningKind::Door,
            frame_width: 0.06,
            casing_width: 0.05,
            casing_sides: OpeningSides { left: false, right: true, ..Default::default() },
            ..Opening::default()
        };
        model.push_opening(o.clone());

        // Right face: casing present
        let (s0, s1) = trim_interval(&model, &o, Side::Right).unwrap();
        assert!((s0 - (5.0 - 0.9 / 2.0 - 0.06 / 2.0 - 0.05)).abs() < 1e-9);
        assert!((s1 - (5.0 + 0.9 / 2.0 + 0.06 / 2.0 + 0.05)).abs() < 1e-9);
        assert!((s1 - s0 - (0.9 + 0.06 + 0.1)).abs() < 1e-9);

        // Left face: no casing
        let (s0, s1) = trim_interval(&model, &o, Side::Left).unwrap();
        assert!((s0 - (5.0 - 0.9 / 2.0 - 0.06 / 2.0)).abs() < 1e-9);
        assert!((s1 - (5.0 + 0.9 / 2.0 + 0.06 / 2.0)).abs() < 1e-9);
        assert!((s1 - s0 - (0.9 + 0.06)).abs() < 1e-9);
    }

    #[test]
    fn hostile_openings_have_no_trim() {
        let mut model = ArchModel::default();
        let w = model.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() });

        // NaN width
        let o = Opening { host: w, offset: 5.0, width: f64::NAN, height: 2.1, ..Opening::default() };
        assert!(trim_interval(&model, &o, Side::Right).is_none());

        // NaN offset
        let o = Opening { host: w, offset: f64::NAN, width: 0.9, height: 2.1, ..Opening::default() };
        assert!(trim_interval(&model, &o, Side::Right).is_none());

        // Negative frame width treated as 0
        let o = Opening { host: w, offset: 5.0, width: 0.9, height: 2.1, frame_width: -0.1, casing_width: 0.0, ..Opening::default() };
        let (s0, s1) = trim_interval(&model, &o, Side::Right).unwrap();
        assert!((s1 - s0 - 0.9).abs() < 1e-9);
    }

    #[test]
    fn niche_trim_is_the_exact_width_and_height_on_its_own_face() {
        let mut model = ArchModel::default();
        let w = model.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() });
        let o = Opening {
            host: w,
            offset: 4.0,
            width: 0.6,
            height: 0.9,
            sill: 1.0,
            kind: OpeningKind::Niche,
            depth: 0.1,
            face: None,
            frame_width: 0.06,
            casing_width: 0.05,
            casing_sides: OpeningSides::BOTH,
            ..Opening::default()
        };
        model.push_opening(o.clone());

        // No face is the left face, and neither the frame nor the casing widens a niche's trim.
        let (s0, s1) = trim_interval(&model, &o, Side::Left).unwrap();
        assert!((s0 - 3.7).abs() < 1e-9 && (s1 - 4.3).abs() < 1e-9, "trim {s0}..{s1}");
        assert!(trim_interval(&model, &o, Side::Right).is_none());
        assert!((trim_height(&o, Side::Left) - 0.9).abs() < 1e-9, "a niche's trim height is its own height");

        let right = Opening { face: Some(Side::Right), ..o.clone() };
        let (s0, s1) = trim_interval(&model, &right, Side::Right).unwrap();
        assert!((s0 - 3.7).abs() < 1e-9 && (s1 - 4.3).abs() < 1e-9);
        assert!(trim_interval(&model, &right, Side::Left).is_none());

        // Hostile numbers: a zero-width niche trims to a point, and non-finite input gives None.
        let zero = Opening { width: 0.0, ..o.clone() };
        let (s0, s1) = trim_interval(&model, &zero, Side::Left).unwrap();
        assert!((s1 - s0).abs() < 1e-12);
        for hostile in [Opening { width: f64::NAN, ..o.clone() }, Opening { offset: f64::INFINITY, ..o.clone() }] {
            assert!(trim_interval(&model, &hostile, Side::Left).is_none());
            assert!(trim_interval(&model, &hostile, Side::Right).is_none());
        }
    }

    /// A non-finite casing width is not clamped to zero: `trim_height` hands the caller the
    /// value it was given (so a NaN stays a NaN and a caller that sums can see it) and
    /// `trim_interval` refuses the opening outright. The casing is built on both faces here:
    /// a width the opening does not build reaches neither face and says nothing.
    #[test]
    fn a_non_finite_casing_width_reaches_the_caller() {
        let mut model = ArchModel::default();
        let w = model.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() });
        let nan = Opening { host: w, width: 0.9, height: 2.1, casing_width: f64::NAN, casing_sides: OpeningSides::BOTH, ..Opening::default() };
        assert!(trim_height(&nan, Side::Right).is_nan());
        assert!(trim_height(&nan, Side::Left).is_nan());
        assert!(trim_interval(&model, &nan, Side::Right).is_none());
        assert!(trim_interval(&model, &nan, Side::Left).is_none());

        let inf = Opening { host: w, casing_width: f64::INFINITY, casing_sides: OpeningSides::BOTH, ..Opening::default() };
        assert!(trim_interval(&model, &inf, Side::Right).is_none());
        assert!(trim_interval(&model, &inf, Side::Left).is_none());

        // A zero-width casing adds nothing on either face, whatever the sides say.
        let both = Opening { host: w, casing_width: 0.0, casing_sides: OpeningSides::BOTH, ..Opening::default() };
        assert!((trim_height(&both, Side::Left) - 2.1).abs() < 1e-12);
        assert!((trim_height(&both, Side::Right) - 2.1).abs() < 1e-12);
        let (s0, s1) = trim_interval(&model, &both, Side::Left).unwrap();
        assert!((s1 - s0 - (0.9 + 0.06)).abs() < 1e-12, "trim {s0}..{s1}");
    }

    /// A casing width that is merely wrong, not hostile, is used as it is: a zero width adds
    /// nothing and a negative one shortens the trim. Nothing here clamps (decision 12).
    #[test]
    fn a_negative_or_zero_casing_width_is_used_as_it_is() {
        let mut model = ArchModel::default();
        let w = model.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() });
        let base = Opening {
            host: w,
            offset: 5.0,
            width: 0.9,
            height: 2.1,
            frame_width: 0.06,
            casing_width: 0.05,
            casing_sides: OpeningSides::BOTH,
            ..Opening::default()
        };

        let mut thin = base.clone();
        thin.casing_width = -0.02;
        let (s0, s1) = trim_interval(&model, &thin, Side::Right).unwrap();
        assert!((s1 - s0 - (0.9 + 0.06 - 0.04)).abs() < 1e-9, "trim {s0}..{s1}");
        assert!((trim_height(&thin, Side::Right) - 2.08).abs() < 1e-9);
        assert!((trim_height(&thin, Side::Left) - 2.08).abs() < 1e-9);

        let none = Opening { casing_width: 0.0, ..base };
        let (s0, s1) = trim_interval(&model, &none, Side::Left).unwrap();
        assert!((s1 - s0 - (0.9 + 0.06)).abs() < 1e-9, "trim {s0}..{s1}");
        assert!((trim_height(&none, Side::Left) - 2.1).abs() < 1e-12);
    }

    /// An opening whose host wall is not in the model has no trim on either face, and a niche
    /// keeps its own exact span whatever its frame and casing widths say.
    #[test]
    fn a_missing_host_and_a_wide_frame_niche_trim() {
        use cadcraft_doc::ArchId;

        let empty = ArchModel::default();
        let orphan = Opening { host: ArchId(7), offset: 4.0, width: 0.6, ..Opening::default() };
        assert!(trim_interval(&empty, &orphan, Side::Left).is_none());
        assert!(trim_interval(&empty, &orphan, Side::Right).is_none());

        let mut model = ArchModel::default();
        let w = model.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() });
        let niche = Opening {
            host: w,
            offset: 4.0,
            width: 0.6,
            height: 0.9,
            kind: OpeningKind::Niche,
            frame_width: f64::INFINITY,
            casing_width: f64::INFINITY,
            casing_sides: OpeningSides::BOTH,
            ..Opening::default()
        };
        let (s0, s1) = trim_interval(&model, &niche, Side::Left).unwrap();
        assert!((s0 - 3.7).abs() < 1e-12 && (s1 - 4.3).abs() < 1e-12, "trim {s0}..{s1}");
        assert!((trim_height(&niche, Side::Left) - 0.9).abs() < 1e-12);
    }

    #[test]
    fn trim_height_adds_the_casing_only_where_it_is_built() {
        let mut model = ArchModel::default();
        let w = model.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() });
        let o = Opening { host: w, width: 0.9, height: 2.1, casing_width: 0.05, ..Opening::default() };
        assert!((trim_height(&o, Side::Right) - 2.15).abs() < 1e-9);
        assert!((trim_height(&o, Side::Left) - 2.1).abs() < 1e-9);
        // A hostile casing width is used as it is: the caller's finiteness guard, not a clamp.
        let nan = Opening { casing_width: f64::NAN, ..o };
        assert!(trim_height(&nan, Side::Right).is_nan());
    }

    #[test]
    fn niche_trim_on_its_face_only() {
        let mut model = ArchModel::default();
        let w = model.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() });
        let o = Opening { host: w, offset: 4.0, width: 0.6, kind: OpeningKind::Niche, depth: 0.1, face: Some(Side::Right), ..Opening::default() };
        let (s0, s1) = trim_interval(&model, &o, Side::Right).unwrap();
        assert!((s0 - 3.7).abs() < 1e-9 && (s1 - 4.3).abs() < 1e-9);
        assert!(trim_interval(&model, &o, Side::Left).is_none());
    }
}
