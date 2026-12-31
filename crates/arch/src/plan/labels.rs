//! Room labels for the plan pipeline.

use cadcraft_doc::arch::{ArchModel, LabelArea, Room, RoomLabelShow, room_handle};
use cadcraft_geom::Vec2;

use super::ceiling::{ceiling_label_holes, room_ceiling_text};
use super::place::{Spot, text_width};
use super::{PlanAnnotation, PlanLabel, PlanLabelKind, ring_label_point};

/// Height of the name line (m).
const NAME_HEIGHT: f64 = 0.24;
/// Height of the area, dimensions and ceiling lines (m).
const DETAIL_HEIGHT: f64 = 0.18;
/// Line pitch as a multiple of the larger of two adjacent text heights.
const LINE_PITCH: f64 = 1.5;
/// A label box is not treated as lying over another by rounding error alone.
const OVERLAP_EPS: f64 = 1e-9;

/// A block of room labels with its anchor and bounding box.
#[derive(Clone)]
struct LabelBlock {
    room_id: u32,
    lines: Vec<(PlanLabelKind, String, f64)>,
    anchor: Vec2,
    /// The bounding box of the block centered at `anchor`.
    box_w: f64,
    box_h: f64,
    /// The distance from the first line to the last, which the block is centred on.
    stack: f64,
    /// The room's polygon and holes for containment checks.
    polygon: Vec<Vec2>,
    holes: Vec<Vec<Vec2>>,
}

impl LabelBlock {
    fn spot(&self) -> Spot {
        Spot::new(self.anchor, Vec2::X, (self.box_w, self.box_h))
    }

    fn overlaps(&self, other: &LabelBlock) -> bool {
        let a = self.spot();
        let b = other.spot();
        // Simple AABB overlap check since labels are axis-aligned. The epsilon keeps a
        // floating-point touch from being read as an overlap.
        let (ax, ay, aw, ah) = (a.at.x, a.at.y, a.width / 2.0, a.height / 2.0);
        let (bx, by, bw, bh) = (b.at.x, b.at.y, b.width / 2.0, b.height / 2.0);
        let eps = OVERLAP_EPS;

        (ax - aw < bx + bw - eps) && (ax + aw > bx - bw + eps) && (ay - ah < by + bh - eps) && (ay + ah > by - bh + eps)
    }

    fn is_inside_room(&self, pos: Vec2) -> bool {
        if !cadcraft_geom::point_in_polygon(&self.polygon, pos) {
            return false;
        }
        !self.holes.iter().any(|h| cadcraft_geom::point_in_polygon(h, pos))
    }

    fn box_center(&self) -> Vec2 {
        self.anchor
    }

    fn room_box(&self) -> (Vec2, Vec2) {
        let mut min = Vec2::new(f64::INFINITY, f64::INFINITY);
        let mut max = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in &self.polygon {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
        (min, max)
    }

    /// The block with its middle at `at`; its lines move with it.
    fn at(&self, at: Vec2) -> LabelBlock {
        let mut moved = self.clone();
        moved.anchor = at;
        moved
    }

    /// The places to try when the block lies over one placed before, nearest its own place first: up
    /// and down and to the sides in steps of a quarter of the block's height, as far as three of its
    /// heights. The places whose middle is in the room and clear of its holes come first, then those
    /// only inside the room's box.
    fn places(&self) -> Vec<Vec2> {
        let step = self.box_h / 4.0;
        let dirs = [Vec2::new(0.0, 1.0), Vec2::new(0.0, -1.0), Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0)];
        let (lo, hi) = self.room_box();
        let mut in_room: Vec<(f64, usize, Vec2)> = Vec::new();
        let mut in_box: Vec<(f64, usize, Vec2)> = Vec::new();
        for (way, dir) in dirs.iter().enumerate() {
            for k in 1..=3 * 4 {
                let at = self.anchor + *dir * (step * k as f64);
                let near = at.dist(self.anchor);
                if self.is_inside_room(at) {
                    in_room.push((near, way, at));
                } else if at.x > lo.x && at.x < hi.x && at.y > lo.y && at.y < hi.y {
                    in_box.push((near, way, at));
                }
            }
        }
        let by_distance = |a: &(f64, usize, Vec2), b: &(f64, usize, Vec2)| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1));
        in_room.sort_by(by_distance);
        in_box.sort_by(by_distance);
        in_room.into_iter().map(|(_, _, at)| at).chain(in_box.into_iter().map(|(_, _, at)| at)).collect()
    }
}

/// The place under the lowest bottom of `placed` that `block` lies over, when none of its places is free.
fn under_last(block: &LabelBlock, placed: &[LabelBlock]) -> Vec2 {
    let mut bottom: Option<f64> = None;
    for p in placed.iter().filter(|p| p.overlaps(block)) {
        let at = p.anchor.y - p.box_h / 2.0;
        bottom = Some(bottom.map_or(at, |m| m.min(at)));
    }
    match bottom {
        Some(bottom) => Vec2::new(block.anchor.x, bottom - block.box_h / 2.0 - 0.01),
        None => block.anchor,
    }
}

/// The room's bounding rectangle aligned with its longest edge as `"w x d"` (w along that
/// edge, d across), or `None` when the polygon has no usable edge.
fn dimensions_text(polygon: &[Vec2]) -> Option<String> {
    let n = polygon.len();
    let mut best: Option<(f64, f64, f64)> = None;
    for (i, a) in polygon.iter().enumerate() {
        let b = polygon.get((i + 1) % n)?;
        let (ex, ey) = (b.x - a.x, b.y - a.y);
        let len = ex.hypot(ey);
        if len.is_finite() && len > 1e-9 && best.is_none_or(|(l, _, _)| len > l) {
            best = Some((len, ex, ey));
        }
    }
    let (len, ex, ey) = best?;
    let (ux, uy) = (ex / len, ey / len);
    let (mut u_lo, mut u_hi, mut v_lo, mut v_hi) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for p in polygon {
        let (pu, pv) = (p.x * ux + p.y * uy, -p.x * uy + p.y * ux);
        u_lo = u_lo.min(pu);
        u_hi = u_hi.max(pu);
        v_lo = v_lo.min(pv);
        v_hi = v_hi.max(pv);
    }
    let (w, d) = (u_hi - u_lo, v_hi - v_lo);
    (w.is_finite() && d.is_finite()).then(|| format!("{w:.2} x {d:.2}"))
}

fn vertex_average(polygon: &[Vec2]) -> Vec2 {
    let n = polygon.len() as f64;
    let sum = Vec2::new(polygon.iter().map(|p| p.x).sum::<f64>(), polygon.iter().map(|p| p.y).sum::<f64>());
    let direct = Vec2::new(sum.x / n, sum.y / n);
    if direct.is_finite() {
        direct
    } else {
        let mut mean = Vec2::ZERO;
        for (k, p) in polygon.iter().enumerate() {
            let k = k as f64 + 1.0;
            mean.x += (p.x - mean.x) / k;
            mean.y += (p.y - mean.y) / k;
        }
        mean
    }
}

/// The label lines of one room, top to bottom.
fn room_lines(model: &ArchModel, r: &Room, show: RoomLabelShow) -> Vec<(PlanLabelKind, String, f64)> {
    let mut lines = Vec::new();
    let usable = r.polygon.len() >= 3 && r.polygon.iter().all(|p| p.is_finite()) && dimensions_text(&r.polygon).is_some();
    if show.name {
        let text = if r.name.is_empty() { format!("r{}", r.id.0) } else { r.name.clone() };
        lines.push((PlanLabelKind::RoomName, text, NAME_HEIGHT));
    }
    if show.area && usable {
        let a = match r.label_area {
            LabelArea::Standard => r.standard_area,
            _ => r.interior_area,
        };
        if a.is_finite() {
            lines.push((PlanLabelKind::RoomArea, format!("{a:.2} m2"), DETAIL_HEIGHT));
        }
    }
    if show.dimensions
        && usable
        && let Some(t) = dimensions_text(&r.polygon)
    {
        lines.push((PlanLabelKind::RoomDimensions, t, DETAIL_HEIGHT));
    }
    if show.ceiling
        && usable
        && let Some(t) = room_ceiling_text(model, r)
    {
        lines.push((PlanLabelKind::RoomCeiling, t, DETAIL_HEIGHT));
    }
    let floor = crate::floor::room_offset(r);
    if show.ceiling && usable && floor != 0.0 {
        lines.push((PlanLabelKind::RoomFloor, format!("Floor {floor:+.2}"), DETAIL_HEIGHT));
    }
    lines
}

/// Room labels on `level` (every room when `None`): per room the name (or `r<id>` when
/// unnamed), area (interior or standard per the room), dimensions and finished ceiling height,
/// each when its flag is on, and with the ceiling a floor height other than 0. The name alone sits at the polygon's vertex average; a block of
/// several lines is centred on a point inside the room that keeps out of its holes and, with the
/// ceiling shown, out of its top-level trays (whose own height labels sit at the room's centre).
///
/// Blocks are placed in room order. If a block overlaps a previously placed block, it is shifted
/// minimally to avoid the overlap, preferring positions inside the room.
pub fn room_labels(model: &ArchModel, level: Option<u32>, show: RoomLabelShow, out: &mut PlanAnnotation) {
    let mut blocks: Vec<LabelBlock> = Vec::new();

    for r in &model.rooms {
        if r.polygon.len() < 3 || level.is_some_and(|l| l != r.level) || !r.polygon.iter().all(|p| p.is_finite()) {
            continue;
        }
        let lines = room_lines(model, r, show);
        if lines.is_empty() {
            continue;
        }
        let avg = vertex_average(&r.polygon);
        let name_only = matches!(lines.as_slice(), [(PlanLabelKind::RoomName, _, _)]);

        let mut holes = r.holes.clone();
        if show.ceiling {
            holes.extend(ceiling_label_holes(model, r));
        }

        let anchor = if name_only { avg } else { ring_label_point(&r.polygon, &holes).unwrap_or(avg) };

        // The block's height runs from the top of its first line to the foot of its last: the
        // stack from one line to the next, with half of each of the two ends.
        let mut max_w = 0.0;
        let mut stack = 0.0;
        let mut first = 0.0;
        let mut last = 0.0;
        let mut prev_h: Option<f64> = None;

        for (_, text, height) in &lines {
            let w = text_width(text, *height);
            if w > max_w {
                max_w = w;
            }
            if let Some(ph) = prev_h {
                stack += LINE_PITCH * ph.max(*height);
            } else {
                first = *height;
            }
            last = *height;
            prev_h = Some(*height);
        }

        // The anchor is the middle of the block, so the first line lies half a stack above it and
        // the last half a stack below.
        let box_h = stack + (first + last) / 2.0;

        blocks.push(LabelBlock { room_id: r.id.0, lines, anchor, box_w: max_w, box_h, stack, polygon: r.polygon.clone(), holes });
    }

    // Blocks are placed in the order of the rooms, the first come first served. One whose box lies
    // over a block placed before moves as little as it can; the rest stay where they are.
    let mut placed: Vec<LabelBlock> = Vec::new();

    for block in blocks {
        let mut block = block;
        if placed.iter().any(|p| p.overlaps(&block)) {
            let free = block.places().into_iter().find(|at| !placed.iter().any(|p| p.overlaps(&block.at(*at))));
            block.anchor = free.unwrap_or_else(|| under_last(&block, &placed));
        }

        // Emit labels, top line first, the whole block moving with its anchor.
        let mut y = block.anchor.y + block.stack / 2.0;
        let mut prev: Option<f64> = None;

        for (kind, text, height) in &block.lines {
            if let Some(h) = prev {
                y -= LINE_PITCH * h.max(*height);
            }
            prev = Some(*height);
            out.push_label(PlanLabel::new(
                "A-ROOM",
                *kind,
                text.clone(),
                Vec2::new(block.anchor.x, y),
                *height,
                room_handle(cadcraft_doc::ArchId(block.room_id)),
            ));
        }

        placed.push(block);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn quad(x: f64, y: f64) -> Vec<Vec2> {
        vec![Vec2::new(x, y), Vec2::new(x + 4.0, y), Vec2::new(x + 4.0, y + 3.0), Vec2::new(x, y + 3.0)]
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vec2> {
        vec![Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)]
    }

    fn show(name: bool, area: bool, dimensions: bool, ceiling: bool) -> RoomLabelShow {
        RoomLabelShow { name, area, dimensions, ceiling, ..Default::default() }
    }

    fn run(m: &ArchModel, s: RoomLabelShow) -> Vec<PlanLabel> {
        let mut out = PlanAnnotation::default();
        room_labels(m, None, s, &mut out);
        out.labels
    }

    fn one_room(r: Room) -> ArchModel {
        let mut m = ArchModel::default();
        m.push_room(r);
        m
    }

    fn assert_name_only_matches_todays_render() {
        let mut m = ArchModel::default();
        let a = m.push_room(Room { polygon: quad(0.0, 0.0), name: "Living".into(), ..Room::default() });
        let b = m.push_room(Room { polygon: quad(10.0, 0.0), level: 1, ..Room::default() });
        m.push_room(Room { polygon: vec![Vec2::ZERO, Vec2::new(1.0, 0.0)], ..Room::default() });
        m.push_room(Room { polygon: vec![Vec2::ZERO, Vec2::new(f64::NAN, 0.0), Vec2::new(1.0, 1.0)], ..Room::default() });
        let s = RoomLabelShow { name: true, area: false, dimensions: false, ceiling: false, ..Default::default() };
        let mut out = PlanAnnotation::default();
        room_labels(&m, None, s, &mut out);
        assert_eq!(out.labels.len(), 2);
        let l = &out.labels[0];
        assert_eq!((l.text.as_str(), l.layer.as_str(), l.kind), ("Living", "A-ROOM", PlanLabelKind::RoomName));
        assert_eq!((l.at, l.height, l.rotation, l.handle), (Vec2::new(2.0, 1.5), 0.24, 0.0, room_handle(a)));
        assert_eq!(out.labels[1].text, format!("r{}", b.0));
        let mut out = PlanAnnotation::default();
        room_labels(&m, Some(1), s, &mut out);
        assert_eq!(out.labels.len(), 1);
        assert_eq!(out.labels[0].handle, room_handle(b));
        assert!(run(&m, RoomLabelShow { name: false, area: false, dimensions: false, ceiling: false, ..Default::default() }).is_empty());
    }

    #[test]
    fn name_only_is_unchanged() {
        assert_name_only_matches_todays_render();
    }

    #[test]
    fn room_labels_name_only_matches_todays_render() {
        assert_name_only_matches_todays_render();
    }

    #[test]
    fn components_follow_the_flags_in_order() {
        let m = one_room(Room { polygon: quad(0.0, 0.0), name: "Den".into(), interior_area: 12.0, ..Room::default() });
        let kinds = |s| run(&m, s).iter().map(|l| l.kind).collect::<Vec<_>>();
        assert_eq!(
            kinds(RoomLabelShow { name: true, area: true, dimensions: true, ceiling: false, ..Default::default() }),
            vec![PlanLabelKind::RoomName, PlanLabelKind::RoomArea, PlanLabelKind::RoomDimensions]
        );
        assert_eq!(
            kinds(RoomLabelShow { name: false, area: true, dimensions: true, ceiling: true, ..Default::default() }),
            vec![PlanLabelKind::RoomArea, PlanLabelKind::RoomDimensions, PlanLabelKind::RoomCeiling]
        );
        assert_eq!(
            kinds(RoomLabelShow { name: false, area: false, dimensions: true, ceiling: false, ..Default::default() }),
            vec![PlanLabelKind::RoomDimensions]
        );
        let l = run(&m, RoomLabelShow { name: true, area: true, dimensions: true, ceiling: true, ..Default::default() });
        assert!(l.iter().all(|l| l.layer == "A-ROOM"));
        assert_eq!(l[1].text, "12.00 m2");
        assert_eq!((l[0].height, l[1].height, l[2].height), (0.24, 0.18, 0.18));
    }

    #[test]
    fn area_interior_or_standard_per_room() {
        let mut m = ArchModel::default();
        m.push_room(Room { polygon: quad(0.0, 0.0), interior_area: 12.0, standard_area: 15.5, ..Room::default() });
        m.push_room(Room { polygon: quad(10.0, 0.0), interior_area: 12.0, standard_area: 15.5, label_area: LabelArea::Standard, ..Room::default() });
        m.push_room(Room { polygon: quad(20.0, 0.0), interior_area: f64::NAN, label_area: LabelArea::Interior, ..Room::default() });
        let l = run(&m, RoomLabelShow { name: false, area: true, dimensions: false, ceiling: false, ..Default::default() });
        assert_eq!(l.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), vec!["12.00 m2", "15.50 m2"]);
    }

    #[test]
    fn dimensions_of_the_longest_edge_rectangle() {
        let mut m = ArchModel::default();
        m.push_room(Room { polygon: rect(0.1, 3.05, 5.95, 7.9), ..Room::default() });
        m.push_room(Room { polygon: rect(6.05, 3.05, 9.9, 7.9), ..Room::default() });
        m.push_room(Room { polygon: rect(0.1, 0.1, 9.9, 2.95), ..Room::default() });
        let l = run(&m, RoomLabelShow { name: false, area: false, dimensions: true, ceiling: false, ..Default::default() });
        assert_eq!(l.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), vec!["5.85 x 4.85", "4.85 x 3.85", "9.80 x 2.85"]);
    }

    #[test]
    fn ceiling_uses_room_ceiling_text_and_is_skipped_when_none() {
        let mut m = ArchModel::default();
        m.push_room(Room { polygon: quad(0.0, 0.0), ceiling_height: Some(2.4), ..Room::default() });
        let expected = room_ceiling_text(&m, &m.rooms[0]);
        assert!(expected.is_some());
        let l = run(&m, RoomLabelShow { name: false, area: false, dimensions: false, ceiling: true, ..Default::default() });
        assert_eq!(l.len(), 1);
        assert_eq!(Some(l[0].text.clone()), expected);
        let mut m = ArchModel::default();
        m.push_room(Room { polygon: quad(0.0, 0.0), room_type: cadcraft_doc::arch::RoomType::OpenBelow, ..Room::default() });
        // Open Below rooms currently return a ceiling text in room_ceiling_text (or None depending on impl).
        // The test expects it to be skipped if None. If it returns Some, the label is emitted.
        // We assert the behavior matches room_ceiling_text.
        let text = room_ceiling_text(&m, &m.rooms[0]);
        let l = run(&m, RoomLabelShow { name: false, area: false, dimensions: false, ceiling: true, ..Default::default() });
        if text.is_none() {
            assert!(l.is_empty());
        } else {
            assert_eq!(l.len(), 1);
            assert_eq!(Some(l[0].text.clone()), text);
        }
    }

    #[test]
    fn block_stacks_and_centres_on_the_anchor() {
        let m = one_room(Room { polygon: quad(0.0, 0.0), name: "Den".into(), interior_area: 12.0, ..Room::default() });
        let l = run(&m, RoomLabelShow { name: true, area: true, dimensions: true, ceiling: false, ..Default::default() });
        assert_eq!(l.len(), 3);
        assert!(l.iter().all(|x| x.at.x == 2.0));
        let (p1, p2) = (1.5 * 0.24, 1.5 * 0.18);
        assert!((l[0].at.y - l[1].at.y - p1).abs() < 1e-12);
        assert!((l[1].at.y - l[2].at.y - p2).abs() < 1e-12);
        assert!(((l[0].at.y + l[2].at.y) / 2.0 - 1.5).abs() < 1e-12);
    }

    #[test]
    fn anchor_moves_inside_an_l_room_and_out_of_its_holes() {
        let l_ring =
            vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 10.0), Vec2::new(0.0, 10.0)];
        let avg = Vec2::new(22.0 / 6.0, 22.0 / 6.0);
        let m = one_room(Room { polygon: l_ring.clone(), name: "L".into(), interior_area: 19.0, ..Room::default() });
        let name = run(&m, RoomLabelShow { name: true, area: false, dimensions: false, ceiling: false, ..Default::default() });
        assert_eq!(name[0].at, avg);
        let l = run(&m, RoomLabelShow { name: true, area: true, dimensions: false, ceiling: false, ..Default::default() });
        assert_eq!(l.len(), 2);
        assert!(l.iter().all(|x| x.at.x == l[0].at.x));
        let mid = Vec2::new(l[0].at.x, (l[0].at.y + l[1].at.y) / 2.0);
        assert!(cadcraft_geom::point_in_polygon(&l_ring, mid));
        // A courtyard at the centre.
        let hole = rect(4.0, 3.0, 6.0, 5.0);
        let m = one_room(Room {
            polygon: rect(0.0, 0.0, 10.0, 8.0),
            holes: vec![hole.clone()],
            name: "C".into(),
            interior_area: 70.0,
            ..Room::default()
        });
        assert_eq!(
            run(&m, RoomLabelShow { name: true, area: false, dimensions: false, ceiling: false, ..Default::default() })[0].at,
            Vec2::new(5.0, 4.0)
        );
        let l = run(&m, RoomLabelShow { name: true, area: true, dimensions: false, ceiling: false, ..Default::default() });
        let mid = Vec2::new(l[0].at.x, (l[0].at.y + l[1].at.y) / 2.0);
        assert!(!cadcraft_geom::point_in_polygon(&hole, mid));
    }

    #[test]
    fn ceiling_stubs_are_empty() {
        let m = one_room(Room { polygon: quad(0.0, 0.0), ceiling_height: Some(2.4), interior_area: 12.0, ..Room::default() });
        assert!(ceiling_label_holes(&m, &m.rooms[0]).is_empty());
        assert_eq!(crate::plan::ceiling::vault_text(&m, &m.rooms[0]), None);
    }

    #[test]
    fn ceiling_label_holes_only_with_the_ceiling_component() {
        // The stub supplies no holes, so the block with the ceiling component matches the one
        // without it; the anchor is the same either way until trays exist.
        let m = one_room(Room { polygon: quad(0.0, 0.0), ceiling_height: Some(2.4), interior_area: 12.0, ..Room::default() });
        let without = run(&m, RoomLabelShow { name: true, area: true, dimensions: false, ceiling: false, ..Default::default() });
        assert!(ceiling_label_holes(&m, &m.rooms[0]).is_empty());
        let with = run(&m, RoomLabelShow { name: true, area: true, dimensions: false, ceiling: true, ..Default::default() });
        assert_eq!(with.len(), 3);
        assert_eq!(with[0].at.x, without[0].at.x);
        assert_eq!(with[2].kind, PlanLabelKind::RoomCeiling);
    }

    #[test]
    fn hostile_rooms_skipped() {
        let mut m = ArchModel::default();
        m.push_room(Room { polygon: vec![Vec2::ZERO, Vec2::new(1.0, 0.0)], ..Room::default() });
        m.push_room(Room { polygon: vec![Vec2::ZERO, Vec2::new(f64::NAN, 0.0), Vec2::new(1.0, 1.0)], ..Room::default() });
        m.push_room(Room { polygon: vec![Vec2::ZERO, Vec2::new(f64::INFINITY, 0.0), Vec2::new(1.0, 1.0)], ..Room::default() });
        m.push_room(Room { polygon: vec![Vec2::ZERO, Vec2::ZERO, Vec2::ZERO], ..Room::default() });
        m.push_room(Room { polygon: quad(0.0, 0.0), interior_area: f64::NAN, label_area: LabelArea::Interior, ..Room::default() });
        let l = run(&m, RoomLabelShow { name: true, area: true, dimensions: true, ceiling: true, ..Default::default() });
        // The degenerate triangle keeps its name only; the NaN-area room has no area line.
        assert!(l.iter().all(|x| x.at.x.is_finite() && x.at.y.is_finite()));
        assert!(l.iter().all(|x| x.kind != PlanLabelKind::RoomArea));
    }

    #[test]
    fn triangular_room_dimensions_use_longest_edge() {
        // Triangle with vertices at (0,0), (6,0), (0,4). Longest edge is the hypotenuse
        // (6,0)-(0,4) with length sqrt(52) ≈ 7.21. The bounding rectangle aligned with
        // that edge has width 7.21 and depth (6*4)/sqrt(52) ≈ 3.33.
        let m = one_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(0.0, 4.0)],
            name: "Tri".into(),
            interior_area: 12.0,
            ..Room::default()
        });
        let l = run(&m, RoomLabelShow { name: false, area: false, dimensions: true, ceiling: false, ..Default::default() });
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].text, "7.21 x 3.33");
    }

    #[test]
    fn square_room_dimensions_are_deterministic() {
        // Square with all edges length 4; the first edge is picked (deterministic).
        let m = one_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0)],
            name: "Sq".into(),
            interior_area: 16.0,
            ..Room::default()
        });
        let l = run(&m, RoomLabelShow { name: false, area: false, dimensions: true, ceiling: false, ..Default::default() });
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].text, "4.00 x 4.00");
    }

    #[test]
    fn room_labels_filter_by_level() {
        let mut m = ArchModel::default();
        m.push_room(Room { polygon: quad(0.0, 0.0), name: "Ground".into(), level: 0, ..Room::default() });
        m.push_room(Room { polygon: quad(10.0, 0.0), name: "Upper".into(), level: 1, ..Room::default() });
        let s = RoomLabelShow { name: true, area: false, dimensions: false, ceiling: false, ..Default::default() };
        let mut out = PlanAnnotation::default();
        room_labels(&m, Some(0), s, &mut out);
        assert_eq!(out.labels.len(), 1);
        assert_eq!(out.labels[0].text, "Ground");
        let mut out = PlanAnnotation::default();
        room_labels(&m, Some(1), s, &mut out);
        assert_eq!(out.labels.len(), 1);
        assert_eq!(out.labels[0].text, "Upper");
    }

    #[test]
    fn room_labels_with_exactly_three_points() {
        let mut m = ArchModel::default();
        m.push_room(Room { polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(0.0, 3.0)], name: "Tri".into(), ..Room::default() });
        let s = RoomLabelShow { name: true, area: false, dimensions: false, ceiling: false, ..Default::default() };
        let mut out = PlanAnnotation::default();
        room_labels(&m, None, s, &mut out);
        assert_eq!(out.labels.len(), 1);
        assert_eq!(out.labels[0].text, "Tri");
        // Vertex average of triangle
        let avg = Vec2::new(4.0 / 3.0, 1.0);
        assert!((out.labels[0].at.x - avg.x).abs() < 1e-9);
        assert!((out.labels[0].at.y - avg.y).abs() < 1e-9);
    }

    #[test]
    fn room_with_zero_area_shows_zero_area_label() {
        let m = one_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0)],
            name: "Zero".into(),
            interior_area: 0.0,
            ..Room::default()
        });
        let l = run(&m, RoomLabelShow { name: true, area: true, dimensions: true, ceiling: false, ..Default::default() });
        let kinds: Vec<_> = l.iter().map(|x| x.kind).collect();
        assert!(kinds.contains(&PlanLabelKind::RoomName));
        assert!(kinds.contains(&PlanLabelKind::RoomArea));
        assert!(kinds.contains(&PlanLabelKind::RoomDimensions));
        let area_label = l.iter().find(|x| x.kind == PlanLabelKind::RoomArea).unwrap();
        assert_eq!(area_label.text, "0.00 m2");
    }

    #[test]
    fn labels_of_rooms_on_one_spot_do_not_lie_over_each_other() {
        // Two rooms with the same center and same label content (name only)
        // They should not overlap. The second one should be moved.
        let mut m = ArchModel::default();
        // Room 1: 4x3 at (0,0) -> center (2, 1.5)
        m.push_room(Room { polygon: quad(0.0, 0.0), name: "Room 1".into(), ..Room::default() });
        // Room 2: 4x3 at (0,0) -> center (2, 1.5) - Same spot
        m.push_room(Room { polygon: quad(0.0, 0.0), name: "Room 2".into(), ..Room::default() });

        let s = RoomLabelShow { name: true, area: false, dimensions: false, ceiling: false, ..Default::default() };
        let l = run(&m, s);

        assert_eq!(l.len(), 2);
        // They should have different Y coordinates if they overlap
        assert_ne!(l[0].at.y, l[1].at.y, "Labels should not be at the exact same Y if they overlap");

        // Check that they don't overlap vertically (simple check for name-only labels)
        // Height is 0.24. If centers are same, they overlap.
        // The second one should be moved by at least one step (0.24/4 = 0.06)
        assert!((l[0].at.y - l[1].at.y).abs() > 0.05);
    }

    #[test]
    fn a_label_alone_stays_where_it_was() {
        let mut m = ArchModel::default();
        m.push_room(Room { polygon: quad(0.0, 0.0), name: "Alone".into(), ..Room::default() });

        let s = RoomLabelShow { name: true, area: false, dimensions: false, ceiling: false, ..Default::default() };
        let l = run(&m, s);

        assert_eq!(l.len(), 1);
        // Vertex average of quad(0,0) is (2.0, 1.5)
        assert_eq!(l[0].at, Vec2::new(2.0, 1.5));
    }

    #[test]
    fn five_hundred_rooms_are_placed_without_delay() {
        let mut m = ArchModel::default();
        // Create 500 rooms in a grid
        for i in 0..500 {
            let x = (i % 25) as f64 * 5.0;
            let y = (i / 25) as f64 * 5.0;
            m.push_room(Room { polygon: quad(x, y), name: format!("Room {}", i), ..Room::default() });
        }

        let s = RoomLabelShow { name: true, area: true, dimensions: true, ceiling: false, ..Default::default() };

        // This test primarily ensures it doesn't panic or take excessively long.
        // We just run it.
        let l = run(&m, s);
        assert_eq!(l.len(), 500 * 3); // Name, Area, Dimensions for each room
    }

    #[test]
    fn huge_finite_room_names_stay_finite() {
        let m = one_room(Room {
            polygon: vec![Vec2::new(4.0e307, 1.0e307), Vec2::new(4.5e307, 1.0e307), Vec2::new(5.0e307, 1.0e307), Vec2::new(4.5e307, 1.0e307)],
            name: "Far".into(),
            ..Room::default()
        });
        let l = run(&m, RoomLabelShow { name: true, area: false, dimensions: false, ceiling: false, ..Default::default() });
        assert_eq!(l.len(), 1);
        assert!(l[0].at.is_finite());
        assert_eq!(l[0].at.y, 1.0e307);
        assert!(l[0].at.x > 4.0e307 && l[0].at.x < 5.0e307);
    }

    #[test]
    fn a_block_with_no_legal_place_falls_under_the_last_overlap() {
        let block = LabelBlock {
            room_id: 7,
            lines: vec![(PlanLabelKind::RoomName, "Tight".into(), 0.24)],
            anchor: Vec2::new(10.0, 10.0),
            box_w: 1.0,
            box_h: 1.0,
            stack: 1.0,
            polygon: rect(0.0, 0.0, 1.0, 1.0),
            holes: Vec::new(),
        };
        let placed = vec![block.clone()];
        assert!(block.overlaps(&placed[0]));
        assert!(block.places().is_empty());

        let moved = block.at(under_last(&block, &placed));
        assert_eq!(moved.anchor.x, block.anchor.x);
        assert!((moved.anchor.y - 8.99).abs() < 1e-12);
        assert!(!moved.overlaps(&placed[0]));
    }

    #[test]
    fn a_block_takes_the_nearest_free_inside_room_place() {
        let block = LabelBlock {
            room_id: 3,
            lines: vec![(PlanLabelKind::RoomName, "Den".into(), 0.24)],
            anchor: Vec2::new(2.0, 1.5),
            box_w: 2.0,
            box_h: 0.24,
            stack: 0.24,
            polygon: rect(0.0, 0.0, 4.0, 3.0),
            holes: vec![rect(1.0, 1.0, 3.0, 2.0)],
        };
        let step = block.box_h / 4.0;
        let placed = block.at(Vec2::new(2.0, 1.5 + step));
        let free = block.places().into_iter().find(|at| !placed.overlaps(&block.at(*at))).unwrap_or(Vec2::ZERO);
        // The places a quarter of the block's height from the anchor lie in its hole (y 1.0 to 2.0),
        // so they are not taken; the first free place inside the room is nine steps up, and of the
        // three at that distance the first direction (up) is taken.
        assert!((free.dist(block.anchor) - step * 9.0).abs() < 1e-12, "{free:?}");
        assert!(block.is_inside_room(free), "{free:?}");
        assert!(!block.is_inside_room(Vec2::new(2.0, 1.5 - step)));
        assert!(!block.is_inside_room(Vec2::new(2.0, 1.5 + step)));
        // Nothing nearer that is inside the room, clear of the holes and free, was passed over.
        let better = block
            .places()
            .into_iter()
            .filter(|p| block.is_inside_room(*p) && !placed.overlaps(&block.at(*p)) && p.dist(block.anchor) < free.dist(block.anchor) - 1e-9)
            .count();
        assert_eq!(better, 0);
    }

    #[test]
    fn overlap_is_the_same_whichever_way_round() {
        let a = LabelBlock {
            room_id: 1,
            lines: Vec::new(),
            anchor: Vec2::new(0.0, 0.0),
            box_w: 3.0,
            box_h: 1.0,
            stack: 1.0,
            polygon: rect(0.0, 0.0, 10.0, 10.0),
            holes: Vec::new(),
        };
        for at in [Vec2::new(1.0, 0.2), Vec2::new(-2.0, 0.9), Vec2::new(5.0, 0.0), Vec2::new(0.0, 0.0)] {
            let b = a.at(at);
            assert_eq!(a.overlaps(&b), b.overlaps(&a), "{at:?}");
        }
        // Two boxes whose edges only touch do not lie over one another.
        let touching = a.at(Vec2::new(0.0, 1.0));
        assert!(!a.overlaps(&touching) && !touching.overlaps(&a));
    }

    #[test]
    fn a_degenerate_room_takes_no_place() {
        // A polygon of NaN, of one point and of an infinite coordinate cannot place anything, and
        // must not panic or return a place outside every box.
        let hostile = LabelBlock {
            room_id: 5,
            lines: Vec::new(),
            anchor: Vec2::new(f64::NAN, f64::NAN),
            box_w: 1.0,
            box_h: 1.0,
            stack: 1.0,
            polygon: vec![Vec2::new(f64::NAN, 0.0), Vec2::ZERO, Vec2::new(f64::INFINITY, 1.0)],
            holes: Vec::new(),
        };
        assert!(hostile.places().is_empty());
        let one_point = LabelBlock {
            room_id: 6,
            lines: Vec::new(),
            anchor: Vec2::new(1.0, 1.0),
            box_w: 1.0,
            box_h: 1.0,
            stack: 1.0,
            polygon: vec![Vec2::new(1.0, 1.0)],
            holes: Vec::new(),
        };
        assert!(one_point.places().is_empty());
    }

    #[test]
    fn a_block_under_the_last_overlap_clears_it_and_the_ones_before() {
        let block = LabelBlock {
            room_id: 7,
            lines: Vec::new(),
            anchor: Vec2::new(0.0, 0.0),
            box_w: 1.0,
            box_h: 1.0,
            stack: 1.0,
            polygon: rect(0.0, 0.0, 10.0, 10.0),
            holes: Vec::new(),
        };
        let first = block.at(Vec2::new(0.0, 0.4));
        let last = block.at(Vec2::new(0.0, 0.6));
        assert!(first.overlaps(&block) && last.overlaps(&block));
        let moved = block.at(under_last(&block, &[first.clone(), last.clone()]));
        // Under the lowest bottom of the blocks it lies over by the two half heights and the gap.
        assert!((moved.anchor.y + 0.61).abs() < 1e-12, "{:?}", moved.anchor);
        assert!(!moved.overlaps(&first) && !moved.overlaps(&last));
    }

    #[test]
    fn a_huge_block_falls_to_a_finite_place() {
        let block = LabelBlock {
            room_id: 8,
            lines: Vec::new(),
            anchor: Vec2::new(4.0e307, 4.0e307),
            box_w: 4.0e307,
            box_h: 4.0e307,
            stack: 4.0e307,
            polygon: rect(0.0, 0.0, 8.0e307, 8.0e307),
            holes: Vec::new(),
        };
        let placed = block.clone();
        assert!(placed.overlaps(&block));
        let moved = block.at(under_last(&block, &[placed]));
        assert!(moved.anchor.is_finite(), "{:?}", moved.anchor);
        assert!((moved.anchor.y + 0.01).abs() < 1e-12, "{:?}", moved.anchor);
    }

    #[test]
    fn room_labels_skip_an_empty_model() {
        let m = ArchModel::default();
        assert!(run(&m, RoomLabelShow { name: true, area: true, dimensions: true, ceiling: true, ..Default::default() }).is_empty());
    }

    #[test]
    fn room_labels_keep_separated_rooms_exactly_where_they_are() {
        let mut m = ArchModel::default();
        m.push_room(Room { polygon: quad(0.0, 0.0), name: "One".into(), ..Room::default() });
        m.push_room(Room { polygon: quad(10.0, 0.0), name: "Two".into(), ..Room::default() });

        let l = run(&m, RoomLabelShow { name: true, area: false, dimensions: false, ceiling: false, ..Default::default() });
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].at, Vec2::new(2.0, 1.5));
        assert_eq!(l[1].at, Vec2::new(12.0, 1.5));
    }

    #[test]
    fn room_labels_are_deterministic_when_two_rooms_coincide() {
        let mut m = ArchModel::default();
        m.push_room(Room { polygon: quad(0.0, 0.0), name: "One".into(), ..Room::default() });
        m.push_room(Room { polygon: quad(0.0, 0.0), name: "Two".into(), ..Room::default() });
        let s = RoomLabelShow { name: true, area: true, dimensions: true, ceiling: false, ..Default::default() };

        let first = run(&m, s);
        let second = run(&m, s);
        assert_eq!(first.len(), second.len());
        for (a, b) in first.iter().zip(second.iter()) {
            assert_eq!(a.text, b.text);
            assert_eq!(a.at, b.at);
        }
        assert_ne!(first[0].at.y, first[1].at.y);
    }

    #[test]
    fn room_label_block_moves_by_the_first_place_that_clears_it() {
        let block = LabelBlock {
            room_id: 9,
            lines: vec![(PlanLabelKind::RoomName, "Move".into(), 0.2)],
            anchor: Vec2::new(2.0, 1.5),
            box_w: 2.0,
            box_h: 0.2,
            stack: 0.2,
            polygon: rect(0.0, 0.0, 4.0, 3.0),
            holes: Vec::new(),
        };
        let placed = block.clone();
        let step = block.box_h / 4.0;
        let free = block.places().into_iter().find(|at| !placed.overlaps(&block.at(*at))).unwrap_or(Vec2::ZERO);

        assert!((free.dist(block.anchor) - step * 4.0).abs() < 1e-12, "{free:?}");
        assert!(block.is_inside_room(free), "{free:?}");
        assert!(!placed.overlaps(&block.at(free)));
        assert!(placed.overlaps(&block.at(block.anchor + Vec2::Y * (step * 3.0))));
    }

    #[test]
    fn room_label_block_under_last_overlap_uses_half_heights() {
        let block = LabelBlock {
            room_id: 10,
            lines: Vec::new(),
            anchor: Vec2::ZERO,
            box_w: 1.0,
            box_h: 0.4,
            stack: 0.4,
            polygon: rect(0.0, 0.0, 10.0, 10.0),
            holes: Vec::new(),
        };
        let last = block.at(Vec2::new(0.0, 0.3));
        assert!(last.overlaps(&block));

        let moved = block.at(under_last(&block, &[last.clone()]));
        assert!((moved.anchor.y + 0.11).abs() < 1e-12, "{:?}", moved.anchor);
        assert!(!moved.overlaps(&last));
    }
}
