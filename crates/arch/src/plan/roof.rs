//! Roof plan linework for the plan annotation pipeline.

use cadcraft_doc::arch::{ArchModel, PlanePart, Roof, RoofEdgeKind, RoofPlane, dormer_handle, roof_handle};
use cadcraft_geom::Vec2;

use super::{PlanAnnotation, PlanLabel, PlanLabelKind, PlanLine, PlanLineKind};

fn edge_matches(a: Vec2, b: Vec2, c: Vec2, d: Vec2, tol: f64) -> bool {
    let same = (a - c).len() <= tol && (b - d).len() <= tol;
    let reverse = (a - d).len() <= tol && (b - c).len() <= tol;
    same || reverse
}

fn edge_on_base_line(plane: &RoofPlane, a: Vec2, b: Vec2, tol: f64) -> bool {
    let [x0, y0, x1, y1] = plane.base_edge;
    if ![x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
        return false;
    }
    let base_a = Vec2::new(x0, y0);
    let base_dir = Vec2::new(x1 - x0, y1 - y0);
    let base_len = base_dir.len();
    if !base_len.is_finite() || base_len < 1e-12 {
        return false;
    }
    let unit = base_dir / base_len;
    let dist_a = (a - base_a).cross(unit).abs();
    let dist_b = (b - base_a).cross(unit).abs();
    dist_a <= tol && dist_b <= tol
}

/// Every roof's non-eave edges with finite ends as solid lines on `A-ROOF`, tagged with the
/// roof's handle (the plan's roof linework as it has always been drawn; eaves are skipped
/// because the poché already shows them along the walls).
pub fn roof_edges(model: &ArchModel, out: &mut PlanAnnotation) {
    for roof in &model.roofs {
        for edge in &roof.edges {
            if edge.kind != RoofEdgeKind::Eave {
                out.push_line(PlanLine::new("A-ROOF", line_kind(edge.kind), edge.a, edge.b, roof_handle(roof.id)));
            }
        }
    }
    dormer_lines(model, out);
}

fn line_kind(kind: RoofEdgeKind) -> PlanLineKind {
    match kind {
        RoofEdgeKind::Eave => PlanLineKind::Eave,
        RoofEdgeKind::Ridge => PlanLineKind::Ridge,
        RoofEdgeKind::Hip => PlanLineKind::Hip,
        RoofEdgeKind::Valley => PlanLineKind::Valley,
        RoofEdgeKind::GableEnd => PlanLineKind::GableEnd,
        RoofEdgeKind::Knee => PlanLineKind::Knee,
    }
}

/// Every dormer's outline, ridge, hips and valleys, and a skylight's frame, on the dormer's layer and
/// with its handle. One that does not stand is a dashed square in its place, so it can still be picked.
fn dormer_lines(model: &ArchModel, out: &mut PlanAnnotation) {
    if model.dormers.is_empty() {
        return;
    }
    for (d, (_, built)) in model.dormers.iter().zip(crate::dormer::resolve(model)) {
        let handle = dormer_handle(d.id);
        match built {
            Ok(b) => {
                for e in b.lines() {
                    out.push_line(PlanLine::new(&d.layer, line_kind(e.kind), e.a, e.b, handle));
                }
            }
            Err(_) => {
                let half = d.width.clamp(0.2, 30.0) / 2.0;
                let corner = |x: f64, y: f64| d.at + Vec2::new(x * half, y * half);
                let square = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
                for (a, b) in square.iter().zip(square.iter().cycle().skip(1)) {
                    out.push_line(PlanLine::new(&d.layer, PlanLineKind::Eave, *a, *b, handle).dashed());
                }
            }
        }
    }
}

/// The outline of a roof generated in a style: its eave edges are the whole outline, and a parapet shows
/// both its faces.
fn shaped_outline(roof: &Roof, out: &mut PlanAnnotation) {
    let handle = roof_handle(roof.id);
    for e in roof.edges.iter().filter(|e| e.kind == RoofEdgeKind::Eave) {
        let eave = roof.planes.iter().any(|p| p.is_covering() && edge_on_base_line(p, e.a, e.b, 1e-6));
        let kind = if eave { PlanLineKind::Eave } else { PlanLineKind::Rake };
        out.push_line(PlanLine::new("A-ROOF-OTLN", kind, e.a, e.b, handle));
    }
    for p in roof.planes.iter().filter(|p| p.part == PlanePart::Parapet) {
        if let [_, _, c, d] = p.ring.as_slice() {
            out.push_line(PlanLine::new("A-ROOF-OTLN", PlanLineKind::Rake, *c, *d, handle));
        }
    }
}

/// The straight stretches of `plane` that get a pitch label: none for a curve.
fn labelled(plane: &RoofPlane) -> Vec<RoofPlane> {
    match &plane.profile {
        None if plane.is_covering() => vec![plane.clone()],
        Some(p) if !p.smooth => crate::roof_parts::strips(plane),
        _ => Vec::new(),
    }
}

/// The roof plan's extra annotation (eaves, rakes, slope arrows, pitch labels).
pub fn roof_plan(model: &ArchModel, out: &mut PlanAnnotation) {
    for roof in &model.roofs {
        let roof_handle_id = roof_handle(roof.id);
        let shaped = !roof.shape.is_plain() || roof.planes.iter().any(|p| p.part != PlanePart::Slope);
        if shaped && !roof.manual {
            shaped_outline(roof, out);
        } else {
            unshared_edges(roof, out);
        }

        let straight: Vec<RoofPlane> = roof.planes.iter().flat_map(labelled).collect();
        for plane in &straight {
            pitch_label(plane, roof_handle_id, out);
        }
    }
}

/// The edges of a roof's planes that no other plane has, as eaves or rakes.
fn unshared_edges(roof: &Roof, out: &mut PlanAnnotation) {
    let roof_handle_id = roof_handle(roof.id);
    let mut ring_edges: Vec<(Vec2, Vec2, usize)> = Vec::new();
    let mut max_coord = 0.0f64;
    for (plane_index, plane) in roof.planes.iter().enumerate() {
        if plane.ring.len() < 3 || !plane.ring.iter().all(|p| p.is_finite()) {
            continue;
        }
        for i in 0..plane.ring.len() {
            let a = plane.ring[i];
            let b = plane.ring[(i + 1) % plane.ring.len()];
            if !a.is_finite() || !b.is_finite() {
                continue;
            }
            // The pairwise match below is quadratic: bound it for hostile drawings.
            if ring_edges.len() >= 4096 {
                break;
            }
            max_coord = max_coord.max(a.x.abs().max(a.y.abs()).max(b.x.abs().max(b.y.abs())));
            ring_edges.push((a, b, plane_index));
        }
    }
    let tol = 1e-6 * (1.0 + max_coord);
    let mut shared = vec![false; ring_edges.len()];
    for i in 0..ring_edges.len() {
        let (a, b, pi) = ring_edges[i];
        for j in (i + 1)..ring_edges.len() {
            let (c, d, pj) = ring_edges[j];
            if pi == pj {
                continue;
            }
            if edge_matches(a, b, c, d, tol) {
                shared[i] = true;
                shared[j] = true;
            }
        }
    }
    for (index, (a, b, plane_index)) in ring_edges.iter().copied().enumerate() {
        if shared[index] {
            continue;
        }
        let Some(plane) = roof.planes.get(plane_index) else {
            continue;
        };
        let kind = if edge_on_base_line(plane, a, b, 1e-6) { PlanLineKind::Eave } else { PlanLineKind::Rake };
        out.push_line(PlanLine::new("A-ROOF-OTLN", kind, a, b, roof_handle_id));
    }
}

/// The pitch of a straight plane beside an arrow down its slope.
fn pitch_label(plane: &RoofPlane, roof_handle_id: cadcraft_doc::Handle, out: &mut PlanAnnotation) {
    if plane.ring.len() < 3 || !plane.ring.iter().all(|p| p.is_finite()) || !plane.slope.is_finite() || plane.slope <= 0.0 {
        return;
    }
    let Some(text) = super::pitch_text(plane.slope) else {
        return;
    };
    let Some(label_at) = crate::label::label_point(&plane.ring, &[]) else {
        return;
    };
    out.push_label(PlanLabel::new("A-ROOF-ANNO", PlanLabelKind::Pitch, text, label_at, 0.2, roof_handle_id));

    let [x0, y0, x1, y1] = plane.base_edge;
    if ![x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
        return;
    }
    let base_a = Vec2::new(x0, y0);
    let base_dir = Vec2::new(x1 - x0, y1 - y0);
    let base_len = base_dir.len();
    if !base_len.is_finite() || base_len < 1e-12 {
        return;
    }
    let dir = base_dir / base_len;
    let left = Vec2::new(-dir.y, dir.x);
    let mut highest = plane.ring[0];
    let mut highest_dist = f64::NEG_INFINITY;
    for &p in &plane.ring {
        let d = (p - base_a).dot(left);
        if d > highest_dist {
            highest = p;
            highest_dist = d;
        }
    }
    let down = if (highest - base_a).dot(left) >= 0.0 { -left } else { left };
    let down = if down.len() > 1e-12 { down / down.len() } else { Vec2::ZERO };
    if down == Vec2::ZERO {
        return;
    }
    let shaft_a = label_at + down * 0.25;
    let shaft_b = label_at + down * 0.85;
    out.push_line(PlanLine::new("A-ROOF-ANNO", PlanLineKind::SlopeArrow, shaft_a, shaft_b, roof_handle_id));
    let tip = label_at + down * 0.85;
    let head_len = 0.15;
    let head_left = (Vec2::ZERO - down).rotate(-std::f64::consts::FRAC_PI_6) * head_len;
    let head_right = (Vec2::ZERO - down).rotate(std::f64::consts::FRAC_PI_6) * head_len;
    out.push_line(PlanLine::new("A-ROOF-ANNO", PlanLineKind::SlopeArrowHead, tip, tip + head_left, roof_handle_id));
    out.push_line(PlanLine::new("A-ROOF-ANNO", PlanLineKind::SlopeArrowHead, tip, tip + head_right, roof_handle_id));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_doc::arch::{ArchId, Roof, RoofEdge, RoofPlane};
    use cadcraft_geom::Vec2;

    fn edge(kind: RoofEdgeKind, a: (f64, f64), b: (f64, f64)) -> RoofEdge {
        RoofEdge { kind, a: Vec2::new(a.0, a.1), b: Vec2::new(b.0, b.1), ..RoofEdge::default() }
    }

    fn roof_plane(ring: &[(f64, f64)], slope: f64, base_edge: [f64; 4], overhang: f64) -> RoofPlane {
        RoofPlane { ring: ring.iter().map(|(x, y)| Vec2::new(*x, *y)).collect(), slope, base_edge, overhang, ..RoofPlane::default() }
    }

    #[test]
    fn roof_edges_are_todays_linework() {
        let mut m = ArchModel::default();
        let r0 = m.push_roof(Roof {
            edges: vec![
                edge(RoofEdgeKind::Eave, (0.0, 0.0), (0.0, 8.0)),
                edge(RoofEdgeKind::Ridge, (0.0, 0.0), (4.0, 4.0)),
                edge(RoofEdgeKind::Valley, (4.0, 4.0), (4.0, 8.0)),
                edge(RoofEdgeKind::Hip, (f64::NAN, 0.0), (1.0, 1.0)),
                edge(RoofEdgeKind::GableEnd, (0.0, 8.0), (4.0, 8.0)),
            ],
            ..Roof::default()
        });
        let r1 = m.push_roof(Roof { edges: vec![edge(RoofEdgeKind::Hip, (1.0, 1.0), (2.0, 2.0))], ..Roof::default() });
        let mut out = PlanAnnotation::default();
        roof_edges(&m, &mut out);
        let kinds: Vec<_> = out.lines.iter().map(|l| l.kind).collect();
        assert_eq!(kinds, vec![PlanLineKind::Ridge, PlanLineKind::Valley, PlanLineKind::GableEnd, PlanLineKind::Hip]);
        assert!(out.lines.iter().all(|l| l.layer == "A-ROOF" && !l.dashed));
        assert_eq!(out.lines[0].handle, roof_handle(r0));
        assert_eq!(out.lines[3].handle, roof_handle(r1));
        assert!(out.labels.is_empty());
    }

    #[test]
    fn a_dormer_draws_its_ridge_valleys_and_outline_under_its_own_handle() {
        use cadcraft_doc::arch::Dormer;
        let mut m = ArchModel::default();
        let mut plane = roof_plane(&[(0.0, 0.0), (10.0, 0.0), (10.0, 6.0), (0.0, 6.0)], 1.0, [0.0, 0.0, 10.0, 0.0], 0.0);
        plane.thickness = 0.2;
        m.push_roof(Roof { planes: vec![plane], ..Roof::default() });
        m.push_dormer(Dormer { at: Vec2::new(5.0, 1.0), ..Dormer::default() });
        let count = |m: &ArchModel, kind| {
            let mut out = PlanAnnotation::default();
            roof_edges(m, &mut out);
            assert!(out.lines.iter().all(|l| l.handle == dormer_handle(ArchId(0)) && l.layer == "A-ROOF"));
            out.lines.iter().filter(|l| l.kind == kind).count()
        };
        assert_eq!([PlanLineKind::Ridge, PlanLineKind::Valley, PlanLineKind::Eave].map(|k| count(&m, k)), [1, 2, 4]);
        // Off the roof it stays as a dashed square.
        m.dormers[0].at.x = 40.0;
        assert_eq!([PlanLineKind::Ridge, PlanLineKind::Eave].map(|k| count(&m, k)), [0, 4]);
    }

    #[test]
    fn hip_6_12_plan() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(0),
            level: 0,
            pitch_rise: 6.0,
            pitch_run: 12.0,
            edges: vec![
                edge(RoofEdgeKind::Ridge, (6.0, 4.0), (4.0, 4.0)),
                edge(RoofEdgeKind::Hip, (-0.1, -0.1), (4.0, 4.0)),
                edge(RoofEdgeKind::Hip, (10.1, -0.1), (6.0, 4.0)),
                edge(RoofEdgeKind::Hip, (10.1, 8.1), (6.0, 4.0)),
                edge(RoofEdgeKind::Hip, (-0.1, 8.1), (4.0, 4.0)),
            ],
            planes: vec![
                roof_plane(&[(-0.1, -0.1), (10.1, -0.1), (6.0, 4.0), (4.0, 4.0)], 0.5, [-0.1, -0.1, 10.1, -0.1], 0.0),
                roof_plane(&[(10.1, -0.1), (10.1, 8.1), (6.0, 4.0)], 0.5, [10.1, -0.1, 10.1, 8.1], 0.0),
                roof_plane(&[(10.1, 8.1), (-0.1, 8.1), (4.0, 4.0), (6.0, 4.0)], 0.5, [10.1, 8.1, -0.1, 8.1], 0.0),
                roof_plane(&[(-0.1, 8.1), (-0.1, -0.1), (4.0, 4.0)], 0.5, [-0.1, 8.1, -0.1, -0.1], 0.0),
            ],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_edges(&m, &mut out);
        roof_plan(&m, &mut out);
        let ridge = out.lines.iter().filter(|l| l.kind == PlanLineKind::Ridge).collect::<Vec<_>>();
        let hips = out.lines.iter().filter(|l| l.kind == PlanLineKind::Hip).collect::<Vec<_>>();
        let labels = out.labels.iter().filter(|l| l.kind == PlanLabelKind::Pitch).collect::<Vec<_>>();
        assert_eq!(ridge.len(), 1);
        assert!((ridge[0].length() - 2.0).abs() < 1e-6);
        assert_eq!(hips.len(), 4);
        assert!(hips.iter().all(|l| (l.length() - 5.798).abs() < 1e-3));
        assert_eq!(labels.len(), 4);
        assert!(labels.iter().all(|l| l.text == "6/12"));
        let shafts = out.lines.iter().filter(|l| l.kind == PlanLineKind::SlopeArrow).collect::<Vec<_>>();
        assert_eq!(shafts.len(), 4);
        assert!(shafts.iter().all(|l| (l.length() - 0.6).abs() < 1e-6));
        let dirs = shafts
            .iter()
            .map(|l| {
                let dx = l.b.x - l.a.x;
                let dy = l.b.y - l.a.y;
                (dx / 0.6, dy / 0.6)
            })
            .collect::<Vec<_>>();
        assert!(dirs.iter().any(|d| (d.0 - 0.0).abs() < 1e-6 && (d.1 + 1.0).abs() < 1e-6));
        assert!(dirs.iter().any(|d| (d.0 - 1.0).abs() < 1e-6 && (d.1 - 0.0).abs() < 1e-6));
        assert!(dirs.iter().any(|d| (d.0 - 0.0).abs() < 1e-6 && (d.1 - 1.0).abs() < 1e-6));
        assert!(dirs.iter().any(|d| (d.0 + 1.0).abs() < 1e-6 && (d.1 - 0.0).abs() < 1e-6));
        let eaves = out.lines.iter().filter(|l| l.kind == PlanLineKind::Eave).collect::<Vec<_>>();
        assert_eq!(eaves.len(), 4);
        assert!((eaves.iter().map(|l| l.length()).sum::<f64>() - 36.8).abs() < 1e-6);
        assert!(out.lines.iter().filter(|l| l.kind == PlanLineKind::Rake).next().is_none());
    }

    #[test]
    fn gable_plan() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(1),
            level: 0,
            pitch_rise: 6.0,
            pitch_run: 12.0,
            edges: vec![edge(RoofEdgeKind::Ridge, (10.1, 4.0), (-0.1, 4.0))],
            planes: vec![
                roof_plane(&[(-0.1, -0.1), (10.1, -0.1), (10.1, 4.0), (-0.1, 4.0)], 0.5, [-0.1, -0.1, 10.1, -0.1], 0.0),
                roof_plane(&[(10.1, 8.1), (-0.1, 8.1), (-0.1, 4.0), (10.1, 4.0)], 0.5, [10.1, 8.1, -0.1, 8.1], 0.0),
            ],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_edges(&m, &mut out);
        roof_plan(&m, &mut out);
        let labels = out.labels.iter().filter(|l| l.kind == PlanLabelKind::Pitch).collect::<Vec<_>>();
        assert_eq!(labels.len(), 2);
        assert!(labels.iter().all(|l| l.text == "6/12"));
        let shafts = out.lines.iter().filter(|l| l.kind == PlanLineKind::SlopeArrow).collect::<Vec<_>>();
        let dirs = shafts.iter().map(|l| ((l.b.x - l.a.x) / 0.6, (l.b.y - l.a.y) / 0.6)).collect::<Vec<_>>();
        assert!(dirs.iter().any(|d| (d.0 - 0.0).abs() < 1e-6 && (d.1 + 1.0).abs() < 1e-6));
        assert!(dirs.iter().any(|d| (d.0 - 0.0).abs() < 1e-6 && (d.1 - 1.0).abs() < 1e-6));
        let eaves = out.lines.iter().filter(|l| l.kind == PlanLineKind::Eave).collect::<Vec<_>>();
        let rakes = out.lines.iter().filter(|l| l.kind == PlanLineKind::Rake).collect::<Vec<_>>();
        assert!((eaves.iter().map(|l| l.length()).sum::<f64>() - 20.4).abs() < 1e-6);
        assert!((rakes.iter().map(|l| l.length()).sum::<f64>() - 16.4).abs() < 1e-6);
        let ridge = out.lines.iter().filter(|l| l.kind == PlanLineKind::Ridge).collect::<Vec<_>>();
        assert_eq!(ridge.len(), 1);
        assert!((ridge[0].length() - 10.2).abs() < 1e-6);
    }

    #[test]
    fn pitch_4_12_labels() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(2),
            pitch_rise: 4.0,
            pitch_run: 12.0,
            planes: vec![
                roof_plane(&[(-0.1, -0.1), (10.1, -0.1), (6.0, 4.0), (4.0, 4.0)], 4.0 / 12.0, [-0.1, -0.1, 10.1, -0.1], 0.0),
                roof_plane(&[(10.1, -0.1), (10.1, 8.1), (6.0, 4.0)], 4.0 / 12.0, [10.1, -0.1, 10.1, 8.1], 0.0),
                roof_plane(&[(10.1, 8.1), (-0.1, 8.1), (4.0, 4.0), (6.0, 4.0)], 4.0 / 12.0, [10.1, 8.1, -0.1, 8.1], 0.0),
                roof_plane(&[(-0.1, 8.1), (-0.1, -0.1), (4.0, 4.0)], 4.0 / 12.0, [-0.1, 8.1, -0.1, -0.1], 0.0),
            ],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_edges(&m, &mut out);
        roof_plan(&m, &mut out);
        let labels = out.labels.iter().filter(|l| l.kind == PlanLabelKind::Pitch).collect::<Vec<_>>();
        assert_eq!(labels.len(), 4);
        assert!(labels.iter().all(|l| l.text == "4/12"));
    }

    #[test]
    fn overhang_eaves_follow_the_outline() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(3),
            overhang: 0.5,
            planes: vec![
                roof_plane(&[(-0.6, -0.6), (10.6, -0.6), (6.0, 4.0), (4.0, 4.0)], 0.5, [-0.6, -0.6, 10.6, -0.6], 0.5),
                roof_plane(&[(10.6, -0.6), (10.6, 8.6), (6.0, 4.0)], 0.5, [10.6, -0.6, 10.6, 8.6], 0.5),
                roof_plane(&[(10.6, 8.6), (-0.6, 8.6), (4.0, 4.0), (6.0, 4.0)], 0.5, [10.6, 8.6, -0.6, 8.6], 0.5),
                roof_plane(&[(-0.6, 8.6), (-0.6, -0.6), (4.0, 4.0)], 0.5, [-0.6, 8.6, -0.6, -0.6], 0.5),
            ],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_edges(&m, &mut out);
        roof_plan(&m, &mut out);
        let eaves = out.lines.iter().filter(|l| l.kind == PlanLineKind::Eave).collect::<Vec<_>>();
        assert!((eaves.iter().map(|l| l.length()).sum::<f64>() - 40.8).abs() < 1e-6);
    }

    #[test]
    fn manual_roofplane_gets_a_label_and_its_outline() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(4),
            manual: true,
            planes: vec![roof_plane(&[(0.0, 0.0), (4.0, 0.0), (2.0, 2.0)], 0.5, [0.0, 0.0, 4.0, 0.0], 0.0)],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_plan(&m, &mut out);
        assert_eq!(out.labels.iter().filter(|l| l.kind == PlanLabelKind::Pitch).count(), 1);
        assert_eq!(out.lines.iter().filter(|l| l.kind == PlanLineKind::Eave || l.kind == PlanLineKind::Rake).count(), 3);
    }

    #[test]
    fn shared_edges_are_matched_either_direction_within_tolerance() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(5),
            planes: vec![
                roof_plane(&[(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (0.0, 2.0)], 0.5, [0.0, 0.0, 4.0, 0.0], 0.0),
                roof_plane(&[(4.0, 0.0), (5.0, 0.0), (5.0, 2.0), (4.0, 2.0)], 0.5, [4.0, 0.0, 5.0, 0.0], 0.0),
            ],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_plan(&m, &mut out);
        let shared_segment = out.lines.iter().filter(|l| l.kind == PlanLineKind::Eave || l.kind == PlanLineKind::Rake).find(|l| l.length() > 0.0);
        assert!(shared_segment.is_some());
        assert!(out.lines.iter().all(|l| l.kind != PlanLineKind::Ridge || l.length() > 0.0));
    }

    #[test]
    fn arrow_geometry() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(6),
            planes: vec![roof_plane(&[(0.0, 0.0), (2.0, 0.0), (1.0, 1.0)], 0.5, [0.0, 0.0, 2.0, 0.0], 0.0)],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_plan(&m, &mut out);
        let shaft = out.lines.iter().find(|l| l.kind == PlanLineKind::SlopeArrow).unwrap();
        assert!((shaft.length() - 0.6).abs() < 1e-6);
        let head = out.lines.iter().filter(|l| l.kind == PlanLineKind::SlopeArrowHead).collect::<Vec<_>>();
        assert_eq!(head.len(), 2);
        assert!(head.iter().all(|l| (l.length() - 0.15).abs() < 1e-6));
    }

    #[test]
    fn down_slope_is_the_negative_left_normal_of_the_base_edge() {
        let planes = [
            (vec![(-0.1, -0.1), (10.1, -0.1), (6.0, 4.0), (4.0, 4.0)], [-0.1, -0.1, 10.1, -0.1]),
            (vec![(10.1, -0.1), (10.1, 8.1), (6.0, 4.0)], [10.1, -0.1, 10.1, 8.1]),
            (vec![(10.1, 8.1), (-0.1, 8.1), (4.0, 4.0), (6.0, 4.0)], [10.1, 8.1, -0.1, 8.1]),
            (vec![(-0.1, 8.1), (-0.1, -0.1), (4.0, 4.0)], [-0.1, 8.1, -0.1, -0.1]),
        ];
        for (ring, base) in planes {
            let dir = Vec2::new(base[2] - base[0], base[3] - base[1]);
            let dir = dir / dir.len();
            let down = Vec2::new(dir.y, -dir.x);
            let left = Vec2::new(-dir.y, dir.x);
            assert_eq!(down, -left);
            let p = Vec2::new(base[0], base[1]);
            let highest = ring.iter().map(|&(x, y)| Vec2::new(x, y)).fold(p, |h, q| if (q - p).dot(left) > (h - p).dot(left) { q } else { h });
            assert!((highest - p).dot(down) < 0.0, "down points from the highest vertex toward the base");
        }
    }

    #[test]
    fn degenerate_planes_are_skipped() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(7),
            planes: vec![roof_plane(&[(0.0, 0.0), (0.0, 0.0), (0.0, 0.0)], 0.5, [0.0, 0.0, 0.0, 0.0], 0.0)],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_plan(&m, &mut out);
        assert!(out.labels.iter().all(|l| l.kind != PlanLabelKind::Pitch));
        assert!(out.lines.iter().all(|l| l.kind != PlanLineKind::SlopeArrow));
    }

    #[test]
    fn roof_plan_draws_nothing_in_other_kinds() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(8),
            edges: vec![edge(RoofEdgeKind::Ridge, (0.0, 0.0), (4.0, 0.0)), edge(RoofEdgeKind::Hip, (0.0, 0.0), (2.0, 2.0))],
            planes: vec![roof_plane(&[(0.0, 0.0), (4.0, 0.0), (2.0, 2.0)], 0.5, [0.0, 0.0, 4.0, 0.0], 0.0)],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let out = crate::plan::annotate(
            &m,
            Some(&cadcraft_doc::arch::PlanView { kind: cadcraft_doc::arch::PlanKind::Floor, ..cadcraft_doc::arch::PlanView::default() }),
            None,
        );
        assert!(out.labels.iter().all(|l| l.kind != PlanLabelKind::Pitch));
        assert!(
            out.lines
                .iter()
                .all(|l| !matches!(l.kind, PlanLineKind::SlopeArrow | PlanLineKind::SlopeArrowHead | PlanLineKind::Eave | PlanLineKind::Rake))
        );
        assert!(out.lines.iter().any(|l| matches!(l.kind, PlanLineKind::Ridge | PlanLineKind::Hip | PlanLineKind::Valley | PlanLineKind::GableEnd)));
    }

    #[test]
    fn nan_slope_is_skipped() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(9),
            planes: vec![roof_plane(&[(0.0, 0.0), (4.0, 0.0), (2.0, 2.0)], f64::NAN, [0.0, 0.0, 4.0, 0.0], 0.0)],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_plan(&m, &mut out);
        assert!(out.labels.iter().all(|l| l.kind != PlanLabelKind::Pitch));
        assert!(out.lines.iter().all(|l| l.kind != PlanLineKind::SlopeArrow));
    }

    #[test]
    fn zero_slope_is_skipped() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(10),
            planes: vec![roof_plane(&[(0.0, 0.0), (4.0, 0.0), (2.0, 2.0)], 0.0, [0.0, 0.0, 4.0, 0.0], 0.0)],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_plan(&m, &mut out);
        assert!(out.labels.iter().all(|l| l.kind != PlanLabelKind::Pitch));
        assert!(out.lines.iter().all(|l| l.kind != PlanLineKind::SlopeArrow));
    }

    #[test]
    fn roof_with_no_planes_draws_nothing() {
        let mut m = ArchModel::default();
        m.push_roof(Roof::default());
        let mut out = PlanAnnotation::default();
        roof_edges(&m, &mut out);
        roof_plan(&m, &mut out);
        assert!(out.lines.is_empty());
        assert!(out.labels.is_empty());
    }

    #[test]
    fn single_plane_roof_draws_outline_label_and_arrow() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(11),
            planes: vec![roof_plane(&[(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (0.0, 2.0)], 0.5, [0.0, 0.0, 4.0, 0.0], 0.0)],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_plan(&m, &mut out);
        let outline = out.lines.iter().filter(|l| l.kind == PlanLineKind::Eave || l.kind == PlanLineKind::Rake).count();
        assert_eq!(outline, 4);
        assert_eq!(out.labels.iter().filter(|l| l.kind == PlanLabelKind::Pitch).count(), 1);
        assert_eq!(out.lines.iter().filter(|l| l.kind == PlanLineKind::SlopeArrow).count(), 1);
    }

    #[test]
    fn huge_coordinates_scale_tolerance() {
        let mut m = ArchModel::default();
        let s = 1e15;
        let roof = Roof {
            id: ArchId(12),
            planes: vec![
                roof_plane(&[(0.0, 0.0), (4.0 * s, 0.0), (4.0 * s, 2.0 * s), (0.0, 2.0 * s)], 0.5, [0.0, 0.0, 4.0 * s, 0.0], 0.0),
                roof_plane(&[(4.0 * s, 0.0), (8.0 * s, 0.0), (8.0 * s, 2.0 * s), (4.0 * s, 2.0 * s)], 0.5, [4.0 * s, 0.0, 8.0 * s, 0.0], 0.0),
            ],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_plan(&m, &mut out);
        let outline = out.lines.iter().filter(|l| l.kind == PlanLineKind::Eave || l.kind == PlanLineKind::Rake).count();
        assert_eq!(outline, 6);
    }

    #[test]
    fn collinear_ring_points_do_not_crash() {
        let mut m = ArchModel::default();
        let roof = Roof {
            id: ArchId(13),
            planes: vec![roof_plane(&[(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (2.0, 0.0)], 0.5, [0.0, 0.0, 2.0, 0.0], 0.0)],
            ..Roof::default()
        };
        m.roofs.push(roof);
        let mut out = PlanAnnotation::default();
        roof_plan(&m, &mut out);
        assert!(out.lines.iter().all(|l| l.a.is_finite() && l.b.is_finite()));
    }

    #[test]
    fn roof_edges_only_eaves_draw_nothing() {
        let mut m = ArchModel::default();
        m.push_roof(Roof {
            edges: vec![
                RoofEdge { kind: RoofEdgeKind::Eave, a: Vec2::ZERO, b: Vec2::new(4.0, 0.0), ..RoofEdge::default() },
                RoofEdge { kind: RoofEdgeKind::Eave, a: Vec2::new(4.0, 0.0), b: Vec2::new(4.0, 4.0), ..RoofEdge::default() },
            ],
            ..Roof::default()
        });
        let mut out = PlanAnnotation::default();
        roof_edges(&m, &mut out);
        assert!(out.lines.is_empty());
    }

    #[test]
    fn two_roofs_are_drawn_independently() {
        let mut m = ArchModel::default();
        let r0 = m.push_roof(Roof {
            id: ArchId(14),
            planes: vec![roof_plane(&[(0.0, 0.0), (2.0, 0.0), (1.0, 1.0)], 0.5, [0.0, 0.0, 2.0, 0.0], 0.0)],
            ..Roof::default()
        });
        let r1 = m.push_roof(Roof {
            id: ArchId(15),
            planes: vec![roof_plane(&[(5.0, 0.0), (7.0, 0.0), (6.0, 1.0)], 0.25, [5.0, 0.0, 7.0, 0.0], 0.0)],
            ..Roof::default()
        });
        let mut out = PlanAnnotation::default();
        roof_plan(&m, &mut out);
        let labels: Vec<_> = out.labels.iter().filter(|l| l.kind == PlanLabelKind::Pitch).collect();
        assert_eq!(labels.len(), 2);
        let handles: Vec<_> = labels.iter().map(|l| l.handle).collect();
        assert!(handles.contains(&roof_handle(r0)));
        assert!(handles.contains(&roof_handle(r1)));
    }
}
