//! Changes by hand: what a person moved, removed or added on the framing of a house, stored on the
//! object it belongs to so that undo, autosave, AUDIT and round-trip all see it.
//!
//! A piece is named by the word its id has (`stud`, `ceiling-joist`, `roof-trimmer`) and by the place it was LAID OUT
//! at. One that was moved stores WHERE IT IS PUT, never an offset, so a new layout leaves it there.

use super::{ArchId, LumberSize};
use cadcraft_geom::Vec2;
use serde::{Deserialize, Serialize};

/// Most changes by hand one object holds.
pub const MAX_MEMBER_EDITS: usize = 5000;

/// Which side of an opening an edit is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditSide {
    /// The end nearer the start of the wall.
    #[default]
    Left,
    /// The end nearer its end.
    Right,
    /// Above the opening.
    Over,
    /// Below the opening.
    Under,
}

impl EditSide {
    /// The other end of the wall.
    pub fn opposite(self) -> EditSide {
        match self {
            EditSide::Left => EditSide::Right,
            EditSide::Right => EditSide::Left,
            other => other,
        }
    }
}

/// Where a piece sits: a distance along its wall, a plan point, or a place on an opening.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditPlace {
    /// A distance along the piece's wall, in metres from its start.
    Along(f64),
    /// A plan point, in metres.
    At([f64; 2]),
    /// A place on an opening of the wall the piece is in.
    Opening {
        /// The opening it is on.
        opening: ArchId,
        /// Which end or side of it.
        side: EditSide,
    },
}

impl EditPlace {
    /// The distance along a wall this place has, when it is one of those.
    pub fn along(self) -> Option<f64> {
        match self {
            EditPlace::Along(u) => Some(u),
            _ => None,
        }
    }

    /// This place with `by` added to its distance along a wall, and left as it is when it has none.
    /// The sum is stored as it is, so a hostile `by` can make a non-finite distance that `check` refuses.
    pub fn shifted(self, by: f64) -> EditPlace {
        match self {
            EditPlace::Along(u) => EditPlace::Along(u + by),
            other => other,
        }
    }

    /// This place with its distance along a wall measured back from `len`, and its ends exchanged.
    pub fn reversed(self, len: f64) -> EditPlace {
        match self {
            EditPlace::Along(u) => EditPlace::Along(len - u),
            EditPlace::Opening { opening, side } => EditPlace::Opening { opening, side: side.opposite() },
            other => other,
        }
    }
}

/// A piece as it was laid out: the word its id has and the place it was laid at.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceRef {
    /// The word the piece's id has, in lower case (`stud`, `ceiling-joist`, `roof-trimmer`).
    pub role: String,
    /// Where it was laid out.
    pub place: EditPlace,
    /// Which of the pieces of that role at that place, counting from 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub nth: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// One change by hand on the framing of an object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum MemberEdit {
    /// A piece that is not to be laid out.
    Remove {
        /// The piece taken out.
        on: PieceRef,
    },
    /// A piece laid where it is put instead of where the layout gives it.
    Change {
        /// The piece changed.
        on: PieceRef,
        /// Where it is put; `None` leaves the layout's own place.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<EditPlace>,
        /// Its size, when it differs from what the layout gives it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<LumberSize>,
    },
    /// A piece that is made where the layout makes none.
    Add {
        /// The id it is to be laid out under, chosen by whoever adds it.
        id: u32,
        /// The word its id has.
        role: String,
        /// Where it stands.
        at: EditPlace,
        /// Its size; `None` is the layout's own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<LumberSize>,
    },
}

impl MemberEdit {
    /// Whether this edit is usable: finite numbers within a million metres, a role of 1 to 40 lower-case letters and
    /// hyphens, and any size by its own rules.
    pub fn check(&self) -> Result<(), String> {
        match self {
            MemberEdit::Remove { on } => {
                role_checked(&on.role)?;
                place_checked(&on.place)?;
            }
            MemberEdit::Change { on, to, size } => {
                role_checked(&on.role)?;
                place_checked(&on.place)?;
                if let Some(to) = to {
                    place_checked(to)?;
                }
                size.as_ref().map_or(Ok(()), |s| s.check("size"))?;
            }
            MemberEdit::Add { role, at, size, .. } => {
                role_checked(role)?;
                place_checked(at)?;
                size.as_ref().map_or(Ok(()), |s| s.check("size"))?;
            }
        }
        Ok(())
    }

    /// Every place this edit holds.
    pub fn places(self) -> Vec<EditPlace> {
        let mut out = Vec::new();
        each_place(&self, |p| out.push(p));
        out
    }
}

/// Call `f` with every place an edit holds.
pub fn each_place(edit: &MemberEdit, mut f: impl FnMut(EditPlace)) {
    match edit {
        MemberEdit::Remove { on } => f(on.place),
        MemberEdit::Change { on, to, .. } => {
            f(on.place);
            if let Some(to) = to {
                f(*to);
            }
        }
        MemberEdit::Add { at, .. } => f(*at),
    }
}

/// Call `f` with every place an edit holds, in place.
pub fn each_place_mut(edit: &mut MemberEdit, mut f: impl FnMut(&mut EditPlace)) {
    match edit {
        MemberEdit::Remove { on } => f(&mut on.place),
        MemberEdit::Change { on, to, .. } => {
            f(&mut on.place);
            if let Some(to) = to {
                f(to);
            }
        }
        MemberEdit::Add { at, .. } => f(at),
    }
}

/// Add `by` to every distance along a wall of every edit, in `on`, in `to` and in `at` alike.
pub fn shift(edits: &mut Vec<MemberEdit>, by: f64) {
    for edit in edits.iter_mut() {
        each_place_mut(edit, |p| *p = p.shifted(by));
    }
}

/// Measure every distance along a wall back from `len`, and exchange the ends an opening place names.
pub fn reverse(edits: &mut Vec<MemberEdit>, len: f64) {
    for edit in edits.iter_mut() {
        each_place_mut(edit, |p| *p = p.reversed(len));
    }
}

/// Part an edit list at `at`, by where each piece is now (`to`, else `on`). Those of an opening go into both lists,
/// since a wall keeps the ones whose opening it hosts; the second list is shifted by `-at`. A piece that is now on an
/// opening keeps every place as it is, in both lists: it is one edit, and a distance along the wall it was laid out
/// on says nothing about either half of it.
pub fn split(edits: Vec<MemberEdit>, at: f64) -> (Vec<MemberEdit>, Vec<MemberEdit>) {
    let mut before = Vec::new();
    let mut after = Vec::new();
    for mut edit in edits {
        let now = match &edit {
            MemberEdit::Change { on, to: Some(to), .. } => *to,
            MemberEdit::Change { on, .. } => on.place,
            MemberEdit::Remove { on } => on.place,
            MemberEdit::Add { at, .. } => *at,
        };
        // Who the piece IS, not where it stands now: one of an opening keeps its opening when it is moved,
        // whether it names the opening in `on`, in `to` or in `at`.
        let on_opening = match &edit {
            MemberEdit::Change { on, to, .. } => matches!(on.place, EditPlace::Opening { .. }) || matches!(to, Some(EditPlace::Opening { .. })),
            MemberEdit::Remove { on } => matches!(on.place, EditPlace::Opening { .. }),
            MemberEdit::Add { at, .. } => matches!(at, EditPlace::Opening { .. }),
        };
        // A split point that is no number parts nothing: every edit stays on the first side, and none is
        // taken away from the walls that host an opening.
        let finite = at.is_finite();
        let past = finite && now.along().is_some_and(|u| u >= at);
        if !past || on_opening {
            before.push(edit.clone());
        }
        if finite && (past || on_opening) {
            if !matches!(now, EditPlace::Opening { .. }) {
                each_place_mut(&mut edit, |p| *p = p.shifted(-at));
            }
            after.push(edit);
        }
    }
    (before, after)
}

/// Map every plan point of every edit.
pub fn map_points(edits: &mut Vec<MemberEdit>, f: impl Fn(Vec2) -> Vec2) {
    for edit in edits.iter_mut() {
        each_place_mut(edit, |p| {
            if let EditPlace::At(v) = *p {
                let out = f(Vec2::new(v[0], v[1]));
                *p = EditPlace::At([out.x, out.y]);
            }
        });
    }
}

/// Whether a role word is usable.
fn role_checked(role: &str) -> Result<(), String> {
    if role.is_empty() || role.len() > 40 || !role.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
        return Err(format!("`{role}` is not a role: 1 to 40 lower-case letters and hyphens"));
    }
    Ok(())
}

/// Whether a place holds finite numbers within a million metres.
fn place_checked(place: &EditPlace) -> Result<(), String> {
    let far = |v: f64| v.is_finite() && v.abs() <= 1e6;
    match place {
        EditPlace::Along(u) if far(*u) => Ok(()),
        EditPlace::At(v) if far(v[0]) && far(v[1]) => Ok(()),
        EditPlace::Opening { .. } => Ok(()),
        _ => Err("a place needs finite numbers within a million metres".to_string()),
    }
}

/// Whether an object's edits are usable: at most [`MAX_MEMBER_EDITS`] of them, and each one in its own right.
pub fn edits_checked(edits: &[MemberEdit]) -> Result<(), String> {
    if edits.len() > MAX_MEMBER_EDITS {
        return Err(format!("at most {MAX_MEMBER_EDITS} changes by hand"));
    }
    for edit in edits {
        edit.check()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{RoofFraming, RoomFraming, WallFraming};
    use super::*;

    fn stud(place: EditPlace) -> PieceRef {
        PieceRef { role: "stud".into(), place, nth: 0 }
    }

    fn moved() -> MemberEdit {
        MemberEdit::Change { on: stud(EditPlace::Along(2.0)), to: Some(EditPlace::Along(3.0)), size: None }
    }

    #[test]
    fn edits_round_trip_and_an_empty_list_writes_nothing() {
        // A framing with no changes by hand writes no `edits`, as every drawing before this one did.
        let writes_none = |json: serde_json::Value| assert!(json.get("edits").is_none(), "an empty list is written: {json}");
        writes_none(serde_json::to_value(WallFraming::default()).expect("json"));
        writes_none(serde_json::to_value(RoomFraming::default()).expect("json"));
        writes_none(serde_json::to_value(RoofFraming::default()).expect("json"));
        // A framing whose only setting is a spacing writes none either.
        let spaced = WallFraming { stud_spacing: Some(0.5), ..WallFraming::default() };
        let json = serde_json::to_value(&spaced).expect("json");
        assert!(json.get("edits").is_none(), "{json}");

        // A change stores where the piece is PUT, and an add stores its place and id.
        let edits = vec![
            moved(),
            MemberEdit::Remove { on: stud(EditPlace::At([1.0, 2.0])) },
            MemberEdit::Add {
                id: 7,
                role: "ceiling-joist".into(),
                at: EditPlace::Opening { opening: ArchId(3), side: EditSide::Over },
                size: Some(LumberSize::new(0.038, 0.184)),
            },
        ];
        let wall = WallFraming { edits: edits.clone(), ..WallFraming::default() };
        let room = RoomFraming { edits: edits.clone(), ..RoomFraming::default() };
        let roof = RoofFraming { edits: edits.clone(), ..RoofFraming::default() };
        let json = serde_json::to_value(&wall).expect("json");
        assert_eq!(json["edits"].as_array().expect("the list").len(), 3);
        assert_eq!(json["edits"][0]["do"], "change");
        assert_eq!(json["edits"][1]["do"], "remove");
        assert_eq!(json["edits"][2]["do"], "add");
        // The `nth` of 0 is not written.
        assert!(json["edits"][0]["on"].get("nth").is_none(), "{json}");

        let wall_back = serde_json::from_value::<WallFraming>(json.clone()).expect("loads");
        assert_eq!(wall_back.edits, wall.edits);
        let room_json = serde_json::to_value(&room).expect("json");
        let room_back = serde_json::from_value::<RoomFraming>(room_json).expect("loads");
        assert_eq!(room_back.edits, room.edits);
        let roof_json = serde_json::to_value(&roof).expect("json");
        let roof_back = serde_json::from_value::<RoofFraming>(roof_json).expect("loads");
        assert_eq!(roof_back.edits, roof.edits);
        // A payload without the key loads an empty list.
        let old = serde_json::from_value::<WallFraming>(serde_json::json!({"studSpacing": 0.5})).expect("loads");
        assert!(old.edits.is_empty());
    }

    #[test]
    fn shift_reverse_and_split_keep_a_piece_where_it_is() {
        let mut edits = vec![
            moved(),
            MemberEdit::Add { id: 1, role: "stud".into(), at: EditPlace::Along(1.0), size: None },
            MemberEdit::Change {
                on: stud(EditPlace::Opening { opening: ArchId(2), side: EditSide::Left }),
                to: Some(EditPlace::Along(9.0)),
                size: None,
            },
        ];

        // Shift: every distance moves by the same amount, in `on`, in `to` and in `at` alike.
        shift(&mut edits, 1.0);
        assert_eq!(edits[0], MemberEdit::Change { on: stud(EditPlace::Along(3.0)), to: Some(EditPlace::Along(4.0)), size: None });
        assert_eq!(edits[1], MemberEdit::Add { id: 1, role: "stud".into(), at: EditPlace::Along(2.0), size: None });
        assert_eq!(
            edits[2],
            MemberEdit::Change {
                on: stud(EditPlace::Opening { opening: ArchId(2), side: EditSide::Left }),
                to: Some(EditPlace::Along(10.0)),
                size: None
            }
        );

        // Reverse: distances measured back from the length, and the ends of an opening exchanged.
        reverse(&mut edits, 10.0);
        assert_eq!(edits[0], MemberEdit::Change { on: stud(EditPlace::Along(7.0)), to: Some(EditPlace::Along(6.0)), size: None });
        assert_eq!(edits[1], MemberEdit::Add { id: 1, role: "stud".into(), at: EditPlace::Along(8.0), size: None });
        assert_eq!(
            edits[2],
            MemberEdit::Change {
                on: stud(EditPlace::Opening { opening: ArchId(2), side: EditSide::Right }),
                to: Some(EditPlace::Along(0.0)),
                size: None
            }
        );

        // Split: by where the piece is now (`to`, else `on`); those of an opening go into both.
        let (before, after) = split(edits, 6.5);
        assert_eq!(before.len(), 2, "the one of this side and the one of the opening: {before:?}");
        assert_eq!(after.len(), 2, "the one past it and the one of the opening: {after:?}");
        // The piece this side of the split keeps the place it is put at.
        assert_eq!(before[0], MemberEdit::Change { on: stud(EditPlace::Along(7.0)), to: Some(EditPlace::Along(6.0)), size: None });
        // The second list is shifted by -at.
        assert_eq!(after[0], MemberEdit::Add { id: 1, role: "stud".into(), at: EditPlace::Along(1.5), size: None });
        // The one of the opening is in both lists: unchanged before, shifted after, and its opening keeps its side.
        assert_eq!(before[1].to(), Some(EditPlace::Along(0.0)));
        assert_eq!(after[1].to(), Some(EditPlace::Along(-6.5)));
        assert_eq!(before[1].opening(), Some((ArchId(2), EditSide::Right)));
        assert_eq!(before[1].opening(), after[1].opening());
    }

    /// An add that stands on an opening goes into both halves of a split: which wall hosts the opening
    /// decides that afterwards, not where the piece lies.
    #[test]
    fn an_add_on_an_opening_goes_into_both_halves() {
        let edits =
            vec![MemberEdit::Add { id: 1, role: "stud".into(), at: EditPlace::Opening { opening: ArchId(2), side: EditSide::Left }, size: None }];
        let (before, after) = split(edits, 5.0);
        assert_eq!(before.len(), 1, "the first half keeps it: {before:?}");
        assert_eq!(after.len(), 1, "the second half keeps it: {after:?}");
        // It is unchanged: an opening place carries no distance along a wall to shift.
        assert_eq!(before[0], after[0]);
    }

    #[test]
    fn hostile_edits_are_refused_by_check() {
        assert!(moved().check().is_ok());
        let bad_role = |role: &str| MemberEdit::Add { id: 1, role: role.into(), at: EditPlace::Along(1.0), size: None };
        for role in ["", "STUD", "st ud", "roof_trim", &"s".repeat(41), "stud2"] {
            assert!(bad_role(role).check().is_err(), "role `{role}` was accepted");
        }
        for place in [
            EditPlace::Along(f64::NAN),
            EditPlace::Along(f64::INFINITY),
            EditPlace::Along(2e6),
            EditPlace::At([f64::NAN, 0.0]),
            EditPlace::At([1e7, 0.0]),
        ] {
            assert!(MemberEdit::Remove { on: stud(place) }.check().is_err(), "place {place:?} was accepted");
        }
        // A place on an opening is fine whatever the id.
        assert!(MemberEdit::Remove { on: stud(EditPlace::Opening { opening: ArchId(u32::MAX), side: EditSide::Under }) }.check().is_ok());
        // A size by its own rules.
        let big = MemberEdit::Change { on: stud(EditPlace::Along(1.0)), to: None, size: Some(LumberSize::new(f64::NAN, 0.2)) };
        assert!(big.check().is_err());
        // Too many of them is refused whole.
        let many: Vec<MemberEdit> = (0..=MAX_MEMBER_EDITS).map(|_| moved()).collect();
        assert!(super::edits_checked(&many).is_err());
        assert!(super::edits_checked(&[MemberEdit::Remove { on: stud(EditPlace::At([0.0, 0.0])) }]).is_ok());
    }

    #[test]
    fn shift_carries_a_hostile_distance_into_check() {
        let mut edits = vec![MemberEdit::Remove { on: stud(EditPlace::Along(1e308)) }];
        shift(&mut edits, 1e308);
        let places = edits[0].clone().places();
        assert!(matches!(places[0], EditPlace::Along(u) if !u.is_finite()));
        assert!(super::edits_checked(&edits).is_err());

        let mut nan = vec![moved()];
        shift(&mut nan, f64::NAN);
        assert!(super::edits_checked(&nan).is_err());
    }

    #[test]
    fn split_puts_a_piece_moved_onto_an_opening_into_both_halves() {
        let edits = vec![MemberEdit::Change {
            on: stud(EditPlace::Along(1.0)),
            to: Some(EditPlace::Opening { opening: ArchId(4), side: EditSide::Under }),
            size: None,
        }];
        let (before, after) = split(edits, 5.0);
        assert_eq!(before.len(), 1);
        assert_eq!(after.len(), 1);
        assert_eq!(before[0], after[0]);
        assert!(matches!(before[0], MemberEdit::Change { to: Some(EditPlace::Opening { side: EditSide::Under, .. }), .. }));
    }

    /// A piece that has been moved onto an opening is one edit in both halves, whatever distance it was laid out at.
    #[test]
    fn a_split_keeps_a_piece_on_an_opening_whole_wherever_it_was_laid_out() {
        let edits = vec![
            MemberEdit::Change {
                on: stud(EditPlace::Along(1.0)),
                to: Some(EditPlace::Opening { opening: ArchId(6), side: EditSide::Left }),
                size: None,
            },
            MemberEdit::Change { on: stud(EditPlace::Opening { opening: ArchId(6), side: EditSide::Over }), to: None, size: None },
        ];
        let (before, after) = split(edits.clone(), 5.0);
        assert_eq!(before, edits, "the first half keeps them as they were");
        assert_eq!(after, edits, "the second half keeps the same edit, unshifted");
        // A hostile split point leaves everything on the first side.
        let (before, after) = split(edits.clone(), f64::NAN);
        assert_eq!(before, edits);
        assert!(after.is_empty(), "{after:?}");
    }

    /// Reversing twice is the identity: a distance back along a wall and the ends of an opening.
    #[test]
    fn reversing_twice_puts_every_piece_back_where_it_was() {
        let edits = vec![
            MemberEdit::Change {
                on: PieceRef { role: "stud".into(), place: EditPlace::Along(2.0), nth: 0 },
                to: Some(EditPlace::Opening { opening: ArchId(3), side: EditSide::Right }),
                size: None,
            },
            MemberEdit::Remove { on: PieceRef { role: "roof-trimmer".into(), place: EditPlace::At([1.0, 2.0]), nth: 2 } },
        ];
        let mut both = edits.clone();
        reverse(&mut both, 12.0);
        assert_ne!(both, edits, "one reversal does move them");
        reverse(&mut both, 12.0);
        assert_eq!(both, edits);
    }

    /// An empty list survives every function that walks it, and splits into two empty lists.
    #[test]
    fn an_empty_list_of_edits_is_carried_untouched() {
        let mut none: Vec<MemberEdit> = Vec::new();
        shift(&mut none, 1.25);
        reverse(&mut none, 10.0);
        map_points(&mut none, |v| Vec2::new(v.x, v.y));
        assert!(none.is_empty());
        assert!(super::edits_checked(&none).is_ok());
        let (before, after) = split(none, 5.0);
        assert!(before.is_empty() && after.is_empty());
    }

    /// A split at a place that is no number leaves every edit on the first side and takes none away: the
    /// halves together still answer for what went in, and `edits_checked` still reads them.
    #[test]
    fn a_split_at_a_place_that_is_not_a_number_takes_no_edit_away() {
        let edits = vec![
            MemberEdit::Change { on: stud(EditPlace::Along(1.0)), to: Some(EditPlace::Along(4.0)), size: None },
            MemberEdit::Add { id: 3, role: "stud".into(), at: EditPlace::Opening { opening: ArchId(1), side: EditSide::Right }, size: None },
        ];
        for at in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let (before, after) = split(edits.clone(), at);
            assert_eq!(before, edits, "the first side keeps everything at {at}");
            assert!(after.is_empty(), "the second side takes nothing at {at}: {after:?}");
            assert!(super::edits_checked(&before).is_ok());
        }
        // A finite point still parts them: the one laid out past it goes on alone.
        let (before, after) = split(edits, 2.0);
        assert_eq!((before.len(), after.len()), (1, 2), "{before:?} {after:?}");
    }

    /// A distance at the top of the range is carried by `shift` and `reverse` as a number, and is refused
    /// once the sum leaves the range: nothing wraps and nothing is dropped.
    #[test]
    fn shift_and_reverse_carry_a_huge_distance_and_refuse_it_afterwards() {
        let mut edits = vec![MemberEdit::Remove { on: stud(EditPlace::Along(1e6)) }];
        shift(&mut edits, 0.5);
        assert_eq!(edits[0].clone().places(), vec![EditPlace::Along(1e6 + 0.5)]);
        assert!(super::edits_checked(&edits).is_err(), "a distance past a million metres must be refused");
        reverse(&mut edits, 1e6);
        assert_eq!(edits[0].clone().places(), vec![EditPlace::Along(1e6 - (1e6 + 0.5))]);

        // A place on an opening carries its side through a reversal, whatever the length, and no distance.
        let mut on_opening = vec![MemberEdit::Add {
            id: 2,
            role: "stud".into(),
            at: EditPlace::Opening { opening: ArchId(u32::MAX), side: EditSide::Left },
            size: None,
        }];
        reverse(&mut on_opening, f64::NAN);
        assert_eq!(
            on_opening,
            vec![MemberEdit::Add {
                id: 2,
                role: "stud".into(),
                at: EditPlace::Opening { opening: ArchId(u32::MAX), side: EditSide::Right },
                size: None
            }]
        );
        shift(&mut on_opening, f64::INFINITY);
        reverse(&mut on_opening, f64::NAN);
        assert_eq!(on_opening[0].clone().places(), vec![EditPlace::Opening { opening: ArchId(u32::MAX), side: EditSide::Left }]);
        assert!(super::edits_checked(&on_opening).is_ok());
    }

    /// An edit holding every kind of place round-trips through JSON with its `do` tag, its `nth` and its
    /// size, stays usable, and `map_points` reaches an `At` place in `to` as well as in `on`.
    #[test]
    fn an_edit_holding_every_kind_of_place_round_trips_and_stays_usable() {
        let edits = vec![MemberEdit::Change {
            on: PieceRef { role: "ceiling-joist".into(), place: EditPlace::At([-1e6, 1e6]), nth: 3 },
            to: Some(EditPlace::Opening { opening: ArchId(1), side: EditSide::Under }),
            size: Some(LumberSize::new(0.038, 0.235)),
        }];
        let wall = WallFraming { edits: edits.clone(), ..WallFraming::default() };
        let json = serde_json::to_value(&wall).expect("json");
        assert_eq!(json["edits"][0]["on"]["nth"], 3);
        let back = serde_json::from_value::<WallFraming>(json).expect("loads");
        assert_eq!(back.edits, edits);
        assert!(super::edits_checked(&edits).is_ok());

        let mut moved = edits;
        super::map_points(&mut moved, |v| Vec2::new(v.x + 1.0, v.y));
        assert_eq!(
            moved[0].clone().places(),
            vec![EditPlace::At([-1e6 + 1.0, 1e6]), EditPlace::Opening { opening: ArchId(1), side: EditSide::Under }]
        );
        assert!(super::edits_checked(&moved).is_ok());
    }

    /// A piece laid out past the split is in the second half alone, measured back from it.
    #[test]
    fn a_piece_laid_out_past_the_split_goes_to_the_second_half_only() {
        let edits = vec![MemberEdit::Add { id: 4, role: "ceiling-joist".into(), at: EditPlace::Along(6.0), size: None }];
        let (before, after) = split(edits, 5.0);
        assert!(before.is_empty(), "{before:?}");
        assert_eq!(after, vec![MemberEdit::Add { id: 4, role: "ceiling-joist".into(), at: EditPlace::Along(1.0), size: None }]);
    }

    #[test]
    fn map_points_visits_every_place_and_can_make_a_hostile_point() {
        let mut edits = vec![
            MemberEdit::Change { on: stud(EditPlace::Along(2.0)), to: Some(EditPlace::At([1.0, 2.0])), size: None },
            MemberEdit::Remove { on: stud(EditPlace::At([3.0, 4.0])) },
            MemberEdit::Add { id: 7, role: "stud".into(), at: EditPlace::Along(5.0), size: None },
        ];
        assert_eq!(edits[0].clone().places(), vec![EditPlace::Along(2.0), EditPlace::At([1.0, 2.0])]);
        assert_eq!(edits[1].clone().places(), vec![EditPlace::At([3.0, 4.0])]);
        assert_eq!(edits[2].clone().places(), vec![EditPlace::Along(5.0)]);

        map_points(&mut edits, |v| Vec2::new(v.x, f64::NAN));
        assert!(super::edits_checked(&edits).is_err());
        assert_eq!(edits[2], MemberEdit::Add { id: 7, role: "stud".into(), at: EditPlace::Along(5.0), size: None });
    }

    impl MemberEdit {
        /// Where this edit puts its piece, when it says so.
        fn to(&self) -> Option<EditPlace> {
            match self {
                MemberEdit::Change { on, to: Some(to), .. } => Some(*to),
                MemberEdit::Change { on, .. } => Some(on.place),
                MemberEdit::Remove { on } => Some(on.place),
                MemberEdit::Add { at, .. } => Some(*at),
            }
        }

        /// The opening of the piece named here, when it names one.
        fn opening(&self) -> Option<(ArchId, EditSide)> {
            match self {
                MemberEdit::Change { on, .. } | MemberEdit::Remove { on } => match on.place {
                    EditPlace::Opening { opening, side } => Some((opening, side)),
                    _ => None,
                },
                MemberEdit::Add { .. } => None,
            }
        }
    }
}
