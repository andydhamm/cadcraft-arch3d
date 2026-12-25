//! Junction snapping.

use super::{Evidence, MAX_THICKNESS, MIN_THICKNESS, WallRun};
use cadcraft_geom::Vec2;

const L_TOL_EXTRA: f64 = 0.05;
const T_TOL_EXTRA: f64 = 0.05;
const CROSS_TOL: f64 = 0.017; // ~1 degree
const ANGLE_L_T: f64 = 10.0 * std::f64::consts::PI / 360.0;
const ANGLE_T_T: f64 = 10.0 * std::f64::consts::PI / 360.0;
const ANGLE_COLLINAR: f64 = 0.5 * std::f64::consts::PI / 180.0;
const OFFSET_TOL: f64 = 0.01;
const GAP_MERGE_TOL: f64 = 0.01;
const MAX_MOVE: f64 = 0.6;
const CONF_BUMP: f64 = 0.1;
const THICKNESS_REL_TOL: f64 = 0.1;

fn dir_of(r: &WallRun) -> Vec2 {
    let d = r.end - r.start;
    if d.len() <= MIN_THICKNESS {
        return Vec2::ZERO;
    }
    d.normalized()
}

fn angle_between(a: Vec2, b: Vec2) -> f64 {
    let dot = a.dot(b).clamp(-1.0, 1.0);
    dot.acos()
}

fn line_intersection(a_start: Vec2, a_dir: Vec2, b_start: Vec2, b_dir: Vec2) -> Option<Vec2> {
    let denom = a_dir.cross(b_dir);
    if denom.abs() < CROSS_TOL {
        return None;
    }
    let d = b_start - a_start;
    let t = d.cross(b_dir) / denom;
    Some(a_start + a_dir * t)
}

fn point_near_line(p: Vec2, start: Vec2, dir: Vec2, tol: f64) -> bool {
    if dir == Vec2::ZERO {
        return p.near(start, tol);
    }
    ((p - start).cross(dir)).abs() <= tol
}

fn within_end_bounds(p: Vec2, run: &WallRun, tol: f64) -> bool {
    let dir = dir_of(run);
    if dir == Vec2::ZERO {
        return p.near(run.start, tol) || p.near(run.end, tol);
    }
    let s = (p - run.start).dot(dir);
    let l = (run.end - run.start).len();
    s >= -tol && s <= l + tol
}

fn add_junction_confidence(r: &mut WallRun) {
    r.confidence = (r.confidence + CONF_BUMP).min(1.0);
    if !r.evidence.rules.iter().any(|rule| rule == "junction") {
        r.evidence.rules.push("junction".to_string());
    }
}

fn shift_gaps(r: &mut WallRun, shift: f64) {
    for g in r.gaps.iter_mut() {
        g.0 += shift;
        g.1 += shift;
    }
}

/// A run's centre line as it was read, before the pass moves its ends.
#[derive(Clone, Copy)]
struct CentreLine {
    start: Vec2,
    end: Vec2,
    dir: Vec2,
    thickness: f64,
}

impl CentreLine {
    fn of(r: &WallRun) -> Self {
        CentreLine { start: r.start, end: r.end, dir: dir_of(r), thickness: r.thickness }
    }
}

/// The end of a run the pass is looking at: run `i`, its start or its end.
#[derive(Clone, Copy)]
struct RunEnd {
    i: usize,
    at_start: bool,
    line: CentreLine,
}

impl RunEnd {
    fn pos(&self) -> Vec2 {
        if self.at_start { self.line.start } else { self.line.end }
    }

    /// Move this end to `p`; the gaps, measured from the start, follow a moved start.
    fn move_to(&self, runs: &mut [WallRun], p: Vec2) {
        if self.at_start {
            let shift = (self.pos() - p).dot(self.line.dir);
            shift_gaps(&mut runs[self.i], shift);
            runs[self.i].start = p;
        } else {
            runs[self.i].end = p;
        }
    }
}

pub fn snap_junctions(runs: &mut Vec<WallRun>) {
    while snap_pass(runs) {}
}

/// Snap every run end to the runs it meets. True as soon as two runs were merged into one, which
/// ends the pass.
fn snap_pass(runs: &mut Vec<WallRun>) -> bool {
    let n = runs.len();
    for i in 0..n {
        for at_start in [true, false] {
            let e = RunEnd { i, at_start, line: CentreLine::of(&runs[i]) };
            if e.line.dir == Vec2::ZERO {
                continue;
            }
            for j in 0..n {
                if i == j {
                    continue;
                }
                let f = CentreLine::of(&runs[j]);
                if f.dir == Vec2::ZERO {
                    continue;
                }
                let angle = angle_between(e.line.dir, f.dir);
                let non_parallel = angle > ANGLE_L_T && angle < std::f64::consts::PI - ANGLE_L_T;
                if non_parallel && !snap_corner(runs, &e, j, &f) {
                    snap_tee(runs, &e, &f);
                }
                if merge_collinear(runs, &e, j, &f) {
                    return true;
                }
            }
        }
    }
    false
}

/// L case: an end of run `j` (centre line `f`) is near `e`; move both to the shared intersection so
/// the two centre-line ends coincide bit-for-bit. True when they were moved.
fn snap_corner(runs: &mut [WallRun], e: &RunEnd, j: usize, f: &CentreLine) -> bool {
    let e_pos = e.pos();
    let tol = e.line.thickness.max(f.thickness) + L_TOL_EXTRA;
    let f_end_pos = if e_pos.near(f.start, tol) {
        f.start
    } else if e_pos.near(f.end, tol) {
        f.end
    } else {
        return false;
    };
    let Some(p) = line_intersection(e.line.start, e.line.dir, f.start, f.dir) else {
        return false;
    };
    if !(p.near(e_pos, tol) && p.near(f_end_pos, tol) && (p - e_pos).len() <= MAX_MOVE) {
        return false;
    }
    e.move_to(runs, p);
    if f_end_pos == f.start {
        runs[j].start = p;
    } else {
        runs[j].end = p;
    }
    add_junction_confidence(&mut runs[e.i]);
    add_junction_confidence(&mut runs[j]);
    true
}

/// T case: `e` sits on another run's centre line `f`; slide it to the intersection so the T end
/// lands exactly on the centre line.
fn snap_tee(runs: &mut [WallRun], e: &RunEnd, f: &CentreLine) {
    let e_pos = e.pos();
    let tol = e.line.thickness / 2.0 + f.thickness / 2.0 + T_TOL_EXTRA;
    let s = (e_pos - f.start).dot(f.dir);
    let l = (f.end - f.start).len();
    let within_bounds = s >= -f.thickness / 2.0 && s <= l + f.thickness / 2.0;
    if !(point_near_line(e_pos, f.start, f.dir, tol) && within_bounds) {
        return;
    }
    let Some(p) = line_intersection(e.line.start, e.line.dir, f.start, f.dir) else {
        return;
    };
    let move_dist = (p - e_pos).len();
    if p.near(e_pos, tol) && move_dist > 0.0 && move_dist <= MAX_MOVE {
        e.move_to(runs, p);
        add_junction_confidence(&mut runs[e.i]);
    }
}

/// Collinear merge: run `j` (centre line `f`) continues `e`'s line with a small gap; splice them into
/// one run (gaps concatenated, evidence unioned) and remove run `j`. True when they were merged.
fn merge_collinear(runs: &mut Vec<WallRun>, e: &RunEnd, j: usize, f: &CentreLine) -> bool {
    let angle_collin = angle_between(e.line.dir, f.dir);
    let collinear = angle_collin < ANGLE_COLLINAR || angle_collin > std::f64::consts::PI - ANGLE_COLLINAR;
    if !(collinear
        && e.line.thickness > 0.0
        && (e.line.thickness - f.thickness).abs() <= THICKNESS_REL_TOL * e.line.thickness
        && point_near_line(f.start, e.line.start, e.line.dir, OFFSET_TOL))
    {
        return false;
    }
    // f must extend e (not overlap it): the near end of f is the one
    // opposite to the end of e we are processing.
    let e_pos = e.pos();
    let f_near_end = if e_pos.near(f.start, GAP_MERGE_TOL) {
        f.start
    } else if e_pos.near(f.end, GAP_MERGE_TOL) {
        f.end
    } else {
        return false;
    };
    let extends = if e.at_start { f_near_end == f.end } else { f_near_end == f.start };
    if !extends {
        return false;
    }
    let other = runs[j].clone();
    let run = &mut runs[e.i];
    // The gaps of the run whose start is kept stay; the other's shift by the distance between the starts.
    let (mut merged_gaps, moved_gaps, shift) = if e.at_start {
        (other.gaps, std::mem::take(&mut run.gaps), (e.line.start - f.start).len())
    } else {
        (std::mem::take(&mut run.gaps), other.gaps, (f.start - e.line.start).len())
    };
    merged_gaps.extend(moved_gaps.iter().map(|g| (g.0 + shift, g.1 + shift)));
    run.gaps = merged_gaps;
    run.confidence = (run.confidence + other.confidence).min(1.0);
    merge_evidence(&mut run.evidence, other.evidence);
    if e.at_start {
        run.start = f.start;
    } else {
        run.end = f.end;
    }
    runs.remove(j);
    true
}

/// Add to `into` what `from` holds and it does not.
fn merge_evidence(into: &mut Evidence, from: Evidence) {
    for rule in from.rules {
        if !into.rules.contains(&rule) {
            into.rules.push(rule);
        }
    }
    for layer in from.layers {
        if !into.layers.contains(&layer) {
            into.layers.push(layer);
        }
    }
    for handle in from.handles {
        if !into.handles.contains(&handle) {
            into.handles.push(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wr(start: Vec2, end: Vec2, thickness: f64) -> WallRun {
        let mut w = WallRun::new(start, end, thickness);
        w.confidence = 0.5;
        w
    }

    #[test]
    fn an_l_corner_meets_exactly() {
        let mut runs = vec![wr(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2), wr(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), 0.2)];
        snap_junctions(&mut runs);
        assert_eq!(runs[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(runs[0].end, Vec2::new(10.0, 0.0));
        assert_eq!(runs[1].start, Vec2::new(10.0, 0.0));
        assert_eq!(runs[1].end, Vec2::new(10.0, 10.0));
        assert!(runs[0].evidence.rules.iter().any(|r| r == "junction"));
        assert!(runs[1].evidence.rules.iter().any(|r| r == "junction"));
    }

    #[test]
    fn a_t_end_lands_on_the_centre_line() {
        let mut runs = vec![wr(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2), wr(Vec2::new(5.0, 0.1), Vec2::new(5.0, 5.0), 0.1)];
        snap_junctions(&mut runs);
        assert_eq!(runs[1].start, Vec2::new(5.0, 0.0));
        assert_eq!(runs[1].end, Vec2::new(5.0, 5.0));
        assert_eq!(runs[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(runs[0].end, Vec2::new(10.0, 0.0));
    }

    #[test]
    fn an_x_crossing_is_left_alone() {
        let mut runs = vec![wr(Vec2::new(-5.0, 0.0), Vec2::new(5.0, 0.0), 0.2), wr(Vec2::new(0.0, -5.0), Vec2::new(0.0, 5.0), 0.2)];
        snap_junctions(&mut runs);
        assert_eq!(runs[0].start, Vec2::new(-5.0, 0.0));
        assert_eq!(runs[0].end, Vec2::new(5.0, 0.0));
        assert_eq!(runs[1].start, Vec2::new(0.0, -5.0));
        assert_eq!(runs[1].end, Vec2::new(0.0, 5.0));
    }

    #[test]
    fn a_45_degree_corner_meets_exactly() {
        let mut runs = vec![
            wr(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2),
            wr(Vec2::new(10.0, 0.0), Vec2::new(10.0 + 5.0 * std::f64::consts::PI.cos() as f64, 5.0 * std::f64::consts::PI.sin() as f64), 0.2),
        ];
        // Simplified: use a 45-degree corner
        let mut runs = vec![
            wr(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2),
            wr(Vec2::new(10.0, 0.0), Vec2::new(10.0 + 5.0 / std::f64::consts::SQRT_2, 5.0 / std::f64::consts::SQRT_2), 0.2),
        ];
        snap_junctions(&mut runs);
        // The corner should be at (10.0, 0.0)
        assert_eq!(runs[0].end, Vec2::new(10.0, 0.0));
        assert_eq!(runs[1].start, Vec2::new(10.0, 0.0));
    }

    #[test]
    fn collinear_runs_merge() {
        let mut runs = vec![wr(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2), wr(Vec2::new(5.01, 0.0), Vec2::new(10.0, 0.0), 0.2)];
        snap_junctions(&mut runs);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(runs[0].end, Vec2::new(10.0, 0.0));
    }

    #[test]
    fn gaps_follow_a_moved_start() {
        let mut runs = vec![wr(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2), wr(Vec2::new(0.0, 0.1), Vec2::new(0.0, 10.0), 0.2)];
        runs[0].gaps = vec![(2.0, 3.0)];
        snap_junctions(&mut runs);
        // Start moved from (0.0, 0.0) to (0.0, 0.0) - no move in this case
        // Let's use a case where the start actually moves
        let mut runs = vec![wr(Vec2::new(0.1, 0.0), Vec2::new(10.0, 0.0), 0.2), wr(Vec2::new(0.0, 0.0), Vec2::new(0.0, 10.0), 0.2)];
        runs[0].gaps = vec![(1.0, 2.0)];
        snap_junctions(&mut runs);
        // Start moved from (0.1, 0.0) to (0.0, 0.0), shift = 0.1
        assert_eq!(runs[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(runs[0].gaps, vec![(1.1, 2.1)]);
    }

    #[test]
    fn empty_run_list_is_fine() {
        let mut runs = vec![];
        snap_junctions(&mut runs);
        assert!(runs.is_empty());
    }

    #[test]
    fn zero_length_run_is_skipped() {
        let mut runs = vec![wr(Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), 0.2), wr(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2)];
        snap_junctions(&mut runs);
        assert_eq!(runs[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(runs[0].end, Vec2::new(0.0, 0.0));
    }

    #[test]
    fn confidence_is_capped_at_one() {
        let mut runs = vec![wr(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2), wr(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), 0.2)];
        runs[0].confidence = 0.95;
        runs[1].confidence = 0.95;
        snap_junctions(&mut runs);
        assert_eq!(runs[0].confidence, 1.0);
        assert_eq!(runs[1].confidence, 1.0);
    }

    #[test]
    fn junction_rule_added_once_per_run() {
        let mut runs = vec![
            wr(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2),
            wr(Vec2::new(0.0, 0.0), Vec2::new(0.0, 10.0), 0.2),
            wr(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), 0.2),
        ];
        snap_junctions(&mut runs);
        let count = runs[0].evidence.rules.iter().filter(|r| *r == "junction").count();
        assert_eq!(count, 1);
    }

    #[test]
    fn collinear_merge_at_start_shifts_gaps() {
        let mut runs = vec![wr(Vec2::new(5.0, 0.0), Vec2::new(10.0, 0.0), 0.2), wr(Vec2::new(0.0, 0.0), Vec2::new(4.99, 0.0), 0.2)];
        runs[0].gaps = vec![(2.0, 3.0)];
        runs[1].gaps = vec![(1.0, 1.5)];
        snap_junctions(&mut runs);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(runs[0].end, Vec2::new(10.0, 0.0));
        assert!(runs[0].gaps.contains(&(1.0, 1.5)));
        assert!(runs[0].gaps.contains(&(7.0, 8.0)));
    }

    /// A merged run keeps the gaps, the confidence and the evidence of both, each rule, layer and handle once; a
    /// run that then meets it snaps to the whole.
    #[test]
    fn a_merged_run_keeps_what_both_runs_were_found_by() {
        let mut runs = vec![
            wr(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2),
            wr(Vec2::new(7.0, 0.1), Vec2::new(7.0, 4.0), 0.2),
            wr(Vec2::new(5.005, 0.0), Vec2::new(10.0, 0.0), 0.2),
        ];
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        runs[0].gaps = vec![(1.0, 2.0)];
        runs[0].confidence = 0.25;
        runs[0].evidence.layers = words(&["A"]);
        runs[0].evidence.handles = vec![cadcraft_doc::Handle(1), cadcraft_doc::Handle(2)];
        runs[0].evidence.rules = words(&["pair"]);
        runs[2].gaps = vec![(0.5, 1.5)];
        runs[2].confidence = 0.25;
        runs[2].evidence.layers = words(&["B", "A"]);
        runs[2].evidence.handles = vec![cadcraft_doc::Handle(2), cadcraft_doc::Handle(3)];
        runs[2].evidence.rules = words(&["solid", "pair"]);
        snap_junctions(&mut runs);

        assert_eq!(runs.len(), 2);
        assert_eq!((runs[0].start, runs[0].end), (Vec2::ZERO, Vec2::new(10.0, 0.0)));
        assert_eq!(runs[0].gaps, vec![(1.0, 2.0), (5.505, 6.505)]);
        assert_eq!(runs[0].confidence, 0.5);
        assert_eq!(runs[0].evidence.layers, ["A", "B"]);
        assert_eq!(runs[0].evidence.handles, [1, 2, 3].map(cadcraft_doc::Handle));
        assert_eq!(runs[0].evidence.rules, ["pair", "solid"]);
        assert_eq!(runs[1].start, Vec2::new(7.0, 0.0));
        assert_eq!(runs[1].evidence.rules, ["junction"]);
    }

    #[test]
    fn an_end_moves_at_most_zero_point_six_metres() {
        let mut runs = vec![wr(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2), wr(Vec2::new(10.7, 0.0), Vec2::new(10.7, 10.0), 0.2)];
        snap_junctions(&mut runs);
        assert_eq!(runs[0].end, Vec2::new(10.0, 0.0));
    }

    #[test]
    fn three_collinear_runs_merge_into_one() {
        let mut runs = vec![
            wr(Vec2::new(0.0, 0.0), Vec2::new(3.0, 0.0), 0.2),
            wr(Vec2::new(3.01, 0.0), Vec2::new(6.0, 0.0), 0.2),
            wr(Vec2::new(6.01, 0.0), Vec2::new(10.0, 0.0), 0.2),
        ];
        snap_junctions(&mut runs);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(runs[0].end, Vec2::new(10.0, 0.0));
    }

    #[test]
    fn apartment_runs_end_on_the_truth_centre_lines() {
        let mut runs = vec![
            // Bottom
            wr(Vec2::new(0.2, 0.1), Vec2::new(11.8, 0.1), 0.2),
            // Top
            wr(Vec2::new(0.2, 7.9), Vec2::new(11.8, 7.9), 0.2),
            // Left
            wr(Vec2::new(0.1, 0.2), Vec2::new(0.1, 7.8), 0.2),
            // Right
            wr(Vec2::new(11.9, 0.2), Vec2::new(11.9, 7.8), 0.2),
            // Partition
            wr(Vec2::new(7.05, 0.2), Vec2::new(7.05, 7.8), 0.2),
            // Interior horizontal
            wr(Vec2::new(7.05, 5.05), Vec2::new(11.8, 5.05), 0.2),
        ];
        snap_junctions(&mut runs);
        // Check the three truth centre lines
        // Bottom: (0.1, 0.1)-(11.9, 0.1)
        assert!(runs.iter().any(|r| r.start.near(Vec2::new(0.1, 0.1), 1e-6) && r.end.near(Vec2::new(11.9, 0.1), 1e-6)));
        // Partition: (7.05, 0.1)-(7.05, 7.9)
        assert!(runs.iter().any(|r| r.start.near(Vec2::new(7.05, 0.1), 1e-6) && r.end.near(Vec2::new(7.05, 7.9), 1e-6)));
        // Interior horizontal: (7.05, 5.05)-(11.9, 5.05)
        assert!(runs.iter().any(|r| r.start.near(Vec2::new(7.05, 5.05), 1e-6) && r.end.near(Vec2::new(11.9, 5.05), 1e-6)));
    }
}
