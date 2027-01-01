//! The rule for sliding an opening along its host wall by dragging.
//!
//! Pure and panic-free: the pointer's travel goes in, the offset the opening takes (and what it
//! snapped to) comes out. The wall-end and separation limits are the ones `opening.rs` applies
//! when it places an opening; this module only narrows them by the neighbouring openings so a drag
//! never jumps over one.

use super::opening::{MIN_SEPARATION, ROUGH_ALLOWANCE, min_segment};
use super::{ArchId, ArchModel};

/// Pointer distance from the wall's centre line beyond which the drag leaves the wall, in metres.
pub const OFF_WALL: f64 = 1.5;

/// Distance from the wall's middle within which the opening snaps to the middle, in metres.
pub const CENTRE_SNAP: f64 = 0.1;

/// The grid the offset rounds to, in metres.
pub const STEP: f64 = 0.05;

/// What a slid opening snapped to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlideSnap {
    /// The middle of the wall.
    Centre,
    /// A multiple of [`STEP`].
    Step,
    /// The limit the wall's end sets.
    End,
    /// The limit a neighbouring opening sets.
    Opening,
}

/// Where a slid opening lands and how far it then is from each wall end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpeningSlide {
    /// The opening's centre along the wall, from its start, in metres.
    pub offset: f64,
    /// Distance from the wall's start to the opening's near edge.
    pub to_start: f64,
    /// Distance from the opening's far edge to the wall's end.
    pub to_end: f64,
    /// What the offset snapped to.
    pub snap: SlideSnap,
}

/// Why a slide gives no position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlideRefusal {
    /// The opening, its host wall, or the numbers are not usable.
    NoSuchOpening,
    /// The pointer is further than [`OFF_WALL`] from the wall.
    OffTheWall,
    /// No offset between the wall ends and the neighbours lets the opening fit.
    NoRoom,
}

/// Where opening `opening` goes when the pointer has travelled `along` the wall since the press
/// (the opening then sat at `start_offset`) and is `across` from the wall's centre line.
pub fn slide_opening(model: &ArchModel, opening: ArchId, start_offset: f64, along: f64, across: f64) -> Result<OpeningSlide, SlideRefusal> {
    if !(start_offset.is_finite() && along.is_finite() && across.is_finite()) {
        return Err(SlideRefusal::NoSuchOpening);
    }
    let o = model.opening(opening).ok_or(SlideRefusal::NoSuchOpening)?;
    let wall = model.wall(o.host).ok_or(SlideRefusal::NoSuchOpening)?;
    let length = wall.length();
    if !length.is_finite() || length < 1e-12 || !o.width.is_finite() || o.width <= 0.0 {
        return Err(SlideRefusal::NoSuchOpening);
    }
    if across.abs() > OFF_WALL {
        return Err(SlideRefusal::OffTheWall);
    }
    if let Some(corner) = &o.corner {
        // A corner window does not slide: it stays at the corner it is joined at.
        let want = match corner.end {
            cadcraft_doc::arch::WallEnd::End => length - o.width / 2.0,
            cadcraft_doc::arch::WallEnd::Start => o.width / 2.0,
        };
        return Ok(OpeningSlide {
            offset: want,
            to_start: want - (o.width + ROUGH_ALLOWANCE) / 2.0,
            to_end: length - want - (o.width + ROUGH_ALLOWANCE) / 2.0,
            snap: SlideSnap::End,
        });
    }
    let wanted = start_offset + along;
    if !wanted.is_finite() {
        return Err(SlideRefusal::NoSuchOpening);
    }

    // The limits of opening.rs: the rough span keeps its minimum segment clear of both ends.
    let half_rough = (o.width + ROUGH_ALLOWANCE) / 2.0;
    let seg = min_segment(&o.opening_type());
    let wall_lo = seg + half_rough;
    let wall_hi = length - seg - half_rough;

    // Narrow by the nearest neighbour on each side of where the drag began.
    let mut low = wall_lo;
    let mut high = wall_hi;
    let mut low_from_opening = false;
    let mut high_from_opening = false;
    for other in model.openings_on(o.host) {
        if other.id == o.id || !other.offset.is_finite() || !other.rough_width.is_finite() {
            continue;
        }
        let need = if other.mull_group.is_some() { 0.0 } else { MIN_SEPARATION };
        let reach = other.rough_width / 2.0 + need + half_rough;
        if other.offset <= start_offset {
            let l = other.offset + reach;
            if l > low {
                low = l;
                low_from_opening = true;
            }
        } else {
            let h = other.offset - reach;
            if h < high {
                high = h;
                high_from_opening = true;
            }
        }
    }
    if low > high {
        return Err(SlideRefusal::NoRoom);
    }

    let middle = length / 2.0;
    let (offset, snap) = if (wanted - middle).abs() <= CENTRE_SNAP && middle >= low && middle <= high {
        (middle, SlideSnap::Centre)
    } else {
        let rounded = (wanted / STEP).round() * STEP;
        if rounded < low {
            (low, if low_from_opening { SlideSnap::Opening } else { SlideSnap::End })
        } else if rounded > high {
            (high, if high_from_opening { SlideSnap::Opening } else { SlideSnap::End })
        } else {
            (rounded, SlideSnap::Step)
        }
    };
    Ok(OpeningSlide { offset, to_start: offset - o.width / 2.0, to_end: length - offset - o.width / 2.0, snap })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Wall;
    use cadcraft_doc::arch::{Opening, OpeningKind};
    use cadcraft_geom::Vec2;

    fn model_with(offsets: &[f64]) -> (ArchModel, Vec<ArchId>) {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() });
        let mut ids = Vec::new();
        for &off in offsets {
            let mut o = Opening::new(host, off, 1.0, 2.0, OpeningKind::Door);
            o.rough_width = 1.0 + ROUGH_ALLOWANCE;
            ids.push(m.push_opening(o));
        }
        (m, ids)
    }

    #[test]
    fn slide_snaps_to_five_centimetre_steps() {
        let (m, ids) = model_with(&[2.0]);
        let s = slide_opening(&m, ids[0], 2.0, 0.52, 0.0).unwrap();
        assert_eq!(s.snap, SlideSnap::Step);
        assert!((s.offset - 2.5).abs() < 1e-9);
        let s = slide_opening(&m, ids[0], 2.0, 0.58, 0.0).unwrap();
        assert!((s.offset - 2.6).abs() < 1e-9);
    }

    #[test]
    fn slide_snaps_to_the_wall_centre_within_a_decimetre() {
        let (m, ids) = model_with(&[2.0]);
        let s = slide_opening(&m, ids[0], 2.0, 3.06, 0.0).unwrap();
        assert_eq!(s.snap, SlideSnap::Centre);
        assert!((s.offset - 5.0).abs() < 1e-9);
        let s = slide_opening(&m, ids[0], 2.0, 3.3, 0.0).unwrap();
        assert_eq!(s.snap, SlideSnap::Step);
    }

    #[test]
    fn slide_stops_at_the_wall_end() {
        let (m, ids) = model_with(&[2.0]);
        let s = slide_opening(&m, ids[0], 2.0, 50.0, 0.0).unwrap();
        assert_eq!(s.snap, SlideSnap::End);
        assert!(s.to_end >= 0.0 && s.to_end < 1.0);
        let s = slide_opening(&m, ids[0], 2.0, -50.0, 0.0).unwrap();
        assert_eq!(s.snap, SlideSnap::End);
        assert!(s.to_start >= 0.0 && s.to_start < 1.0);
    }

    #[test]
    fn slide_stops_at_the_next_opening() {
        let (m, ids) = model_with(&[2.0, 6.0]);
        let s = slide_opening(&m, ids[0], 2.0, 3.0, 0.0).unwrap();
        assert_eq!(s.snap, SlideSnap::Opening);
        assert!(s.offset < 6.0 - 1.12 + 1e-9);
        let back = slide_opening(&m, ids[1], 6.0, -3.0, 0.0).unwrap();
        assert_eq!(back.snap, SlideSnap::Opening);
        assert!(back.offset > 2.0 + 1.12 - 1e-9);
    }

    #[test]
    fn slide_far_off_the_wall_is_refused() {
        let (m, ids) = model_with(&[2.0]);
        assert_eq!(slide_opening(&m, ids[0], 2.0, 0.5, 1.6), Err(SlideRefusal::OffTheWall));
        assert_eq!(slide_opening(&m, ids[0], 2.0, 0.5, -1.6), Err(SlideRefusal::OffTheWall));
        assert!(slide_opening(&m, ids[0], 2.0, 0.5, 1.0).is_ok());
    }

    #[test]
    fn slide_reports_distances_to_both_ends() {
        let (m, ids) = model_with(&[2.0]);
        let s = slide_opening(&m, ids[0], 2.0, 1.0, 0.0).unwrap();
        assert!((s.to_start - (s.offset - 0.5)).abs() < 1e-9);
        assert!((s.to_end - (10.0 - s.offset - 0.5)).abs() < 1e-9);
    }

    #[test]
    fn slide_rejects_non_finite_input() {
        let (m, ids) = model_with(&[2.0]);
        assert!(slide_opening(&m, ids[0], f64::NAN, 0.0, 0.0).is_err());
        assert!(slide_opening(&m, ids[0], 2.0, f64::INFINITY, 0.0).is_err());
        assert!(slide_opening(&m, ids[0], 2.0, 0.0, f64::NAN).is_err());
        assert!(slide_opening(&m, ArchId(9999), 2.0, 0.0, 0.0).is_err());
    }

    #[test]
    fn slide_zero_travel_keeps_original_offset() {
        let (m, ids) = model_with(&[2.0]);
        let s = slide_opening(&m, ids[0], 2.0, 0.0, 0.0).unwrap();
        assert!((s.offset - 2.0).abs() < 1e-9);
        assert_eq!(s.snap, SlideSnap::Step);
    }

    #[test]
    fn slide_across_exactly_at_off_wall_is_allowed() {
        let (m, ids) = model_with(&[2.0]);
        let s = slide_opening(&m, ids[0], 2.0, 0.5, 1.5).unwrap();
        assert!((s.offset - 2.5).abs() < 1e-9);
        let s = slide_opening(&m, ids[0], 2.0, 0.5, -1.5).unwrap();
        assert!((s.offset - 2.5).abs() < 1e-9);
    }

    #[test]
    fn slide_with_multiple_neighbours_stops_at_nearest() {
        let (m, ids) = model_with(&[2.0, 4.0, 6.0, 8.0]);
        let s = slide_opening(&m, ids[0], 2.0, 3.0, 0.0).unwrap();
        assert_eq!(s.snap, SlideSnap::Opening);
        assert!(s.offset < 4.0 - 1.12 + 1e-9);
        let s = slide_opening(&m, ids[3], 8.0, -3.0, 0.0).unwrap();
        assert_eq!(s.snap, SlideSnap::Opening);
        assert!(s.offset > 6.0 + 1.12 - 1e-9);
    }

    #[test]
    fn slide_round_trip_returns_to_start() {
        let (m, ids) = model_with(&[2.0]);
        let forward = slide_opening(&m, ids[0], 2.0, 1.0, 0.0).unwrap();
        let back = slide_opening(&m, ids[0], forward.offset, -1.0, 0.0).unwrap();
        assert!((back.offset - 2.0).abs() < 1e-9);
    }

    #[test]
    fn slide_on_huge_wall() {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { start: Vec2::ZERO, end: Vec2::new(1e15, 0.0), thickness: 0.2, ..Wall::default() });
        let mut o = Opening::new(host, 1e14, 1.0, 2.0, OpeningKind::Door);
        o.rough_width = 1.0 + ROUGH_ALLOWANCE;
        let id = m.push_opening(o);
        let s = slide_opening(&m, id, 1e14, 0.5, 0.0).unwrap();
        assert!((s.offset - 1e14 - 0.5).abs() < 1e-3);
        assert_eq!(s.snap, SlideSnap::Step);
    }

    #[test]
    fn slide_backwards_is_negative_along() {
        let (m, ids) = model_with(&[5.0]);
        let s = slide_opening(&m, ids[0], 5.0, -1.0, 0.0).unwrap();
        assert!((s.offset - 4.0).abs() < 1e-9);
        assert_eq!(s.snap, SlideSnap::Step);
    }
}
