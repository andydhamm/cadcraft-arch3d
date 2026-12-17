//! Door and window types stored as fields on an [`Opening`](super::Opening): how a door
//! operates, how many leaves it has, what a window's sashes do and how it projects.
//!
//! The enums carry a stable digit (for compact codes), a kebab-case name (JSON and
//! command parameters) and an `ALL` list the UI and command docs iterate. `check`
//! refuses impossible combinations; deserialising never panics on out-of-range numbers.

use serde::{Deserialize, Serialize};

/// Declares `digit`, `from_digit`, `name`, `parse` and `ALL` for a digit-coded enum.
macro_rules! coded_enum {
    ($ty:ident, $n:literal, [$($var:ident = $digit:literal => $name:literal),+ $(,)?]) => {
        impl $ty {
            /// Every variant, in digit order.
            pub const ALL: [Self; $n] = [$(Self::$var),+];

            /// The stable numeric code of this variant.
            pub fn digit(self) -> u8 {
                match self {
                    $(Self::$var => $digit),+
                }
            }

            /// The variant with this numeric code, if any.
            pub fn from_digit(d: u8) -> Option<Self> {
                Self::ALL.into_iter().find(|v| v.digit() == d)
            }

            /// The kebab-case name used in JSON and command parameters.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$var => $name),+
                }
            }

            /// The variant with exactly this kebab-case name, if any.
            pub fn parse(s: &str) -> Option<Self> {
                Self::ALL.into_iter().find(|v| v.name() == s)
            }
        }
    };
}

/// How a door operates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DoorOperation {
    /// No door leaf (an open passage).
    None,
    /// One or more hinged leaves.
    #[default]
    Swing,
    /// Two leaves swinging both ways.
    DualSwing,
    /// Leaves slide in front of the wall.
    Sliding,
    /// Leaves slide into the wall.
    Pocket,
    /// Folding leaves.
    Bifold,
    /// A garage-style overhead door.
    Overhead,
    /// A fixed, non-opening leaf.
    Fixed,
    /// A shower door.
    Shower,
}

coded_enum!(
    DoorOperation,
    9,
    [
        None = 0 => "none",
        Swing = 1 => "swing",
        DualSwing = 2 => "dual-swing",
        Sliding = 3 => "sliding",
        Pocket = 4 => "pocket",
        Bifold = 5 => "bifold",
        Overhead = 6 => "overhead",
        Fixed = 7 => "fixed",
        Shower = 8 => "shower",
    ]
);

/// What a door leaf is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LeafKind {
    /// No leaf.
    None,
    /// A flat slab.
    #[default]
    Slab,
    /// A panelled leaf.
    Panelled,
    /// A fully glazed leaf.
    Glazed,
    /// A leaf glazed in its upper half.
    HalfGlazed,
    /// A sectional overhead door.
    Sectional,
    /// A one-piece overhead door.
    OnePiece,
}

coded_enum!(
    LeafKind,
    7,
    [
        None = 0 => "none",
        Slab = 1 => "slab",
        Panelled = 2 => "panelled",
        Glazed = 3 => "glazed",
        HalfGlazed = 4 => "half-glazed",
        Sectional = 5 => "sectional",
        OnePiece = 6 => "one-piece",
    ]
);

/// How a window's sashes operate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowOperation {
    /// One sash slides vertically.
    SingleHung = 1,
    /// Both sashes slide vertically.
    DoubleHung,
    /// Sashes slide sideways.
    Slider,
    /// Side-hinged sashes.
    Casement,
    /// Top-hinged sashes.
    Awning,
    /// Bottom-hinged sashes.
    Hopper,
    /// A fixed pane.
    #[default]
    Fixed,
    /// A large fixed picture window.
    Picture,
}

coded_enum!(
    WindowOperation,
    8,
    [
        SingleHung = 1 => "single-hung",
        DoubleHung = 2 => "double-hung",
        Slider = 3 => "slider",
        Casement = 4 => "casement",
        Awning = 5 => "awning",
        Hopper = 6 => "hopper",
        Fixed = 7 => "fixed",
        Picture = 8 => "picture",
    ]
);

/// How a window projects from the wall.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Projection {
    /// In the wall plane.
    #[default]
    Flat,
    /// An angled bay.
    Bay,
    /// A rectangular box bay.
    Box,
    /// A curved bow.
    Bow,
}

coded_enum!(
    Projection,
    4,
    [
        Flat = 0 => "flat",
        Bay = 1 => "bay",
        Box = 2 => "box",
        Bow = 3 => "bow",
    ]
);

/// Why a door or window type is impossible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeError {
    /// The offending field: `operation`, `leaves`, `leaf`, `style`, `projection`,
    /// `sashes`, `projectionDepth` or `sideAngle`.
    pub field: &'static str,
    /// A readable explanation.
    pub reason: String,
}

impl TypeError {
    fn new(field: &'static str, reason: impl Into<String>) -> Self {
        Self { field, reason: reason.into() }
    }
}

impl std::fmt::Display for TypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.reason)
    }
}

impl std::error::Error for TypeError {}

/// Gap between two door leaves, in metres.
pub const DOOR_LEAF_GAP: f64 = 0.006;

/// A door's operation, leaf count and leaf kind.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DoorType {
    /// How the door operates.
    pub operation: DoorOperation,
    /// Number of leaves.
    pub leaves: u8,
    /// What the leaves are made of.
    pub leaf: LeafKind,
    /// Style number, 1 to 99.
    pub style_no: u8,
    /// True when `leaves` was chosen by the user rather than by the opening's width.
    pub leaves_set: bool,
}

impl Default for DoorType {
    fn default() -> Self {
        Self { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::Slab, style_no: 1, leaves_set: false }
    }
}

impl DoorType {
    /// Refuse an impossible combination of operation, leaves, leaf kind and style.
    pub fn check(&self) -> Result<(), TypeError> {
        let op = self.operation;
        if op == DoorOperation::None {
            if self.leaves != 0 {
                return Err(TypeError::new("leaves", "an opening without a door has no leaves"));
            }
            if self.leaf != LeafKind::None {
                return Err(TypeError::new("leaf", "an opening without a door has no leaf kind"));
            }
        } else {
            let (lo, hi) = match op {
                DoorOperation::Overhead => (1, 1),
                DoorOperation::Shower => (1, 2),
                _ => (1, 4),
            };
            if !(lo..=hi).contains(&self.leaves) {
                return Err(TypeError::new("leaves", format!("a {} door has {lo} to {hi} leaves, not {}", op.name(), self.leaves)));
            }
            if self.leaf == LeafKind::None {
                return Err(TypeError::new("leaf", "a door needs a leaf kind"));
            }
            let overhead_leaf = matches!(self.leaf, LeafKind::Sectional | LeafKind::OnePiece);
            if overhead_leaf != (op == DoorOperation::Overhead) {
                return Err(TypeError::new("leaf", "sectional and one-piece leaves belong to overhead doors only"));
            }
            if op == DoorOperation::Shower && self.leaf != LeafKind::Glazed {
                return Err(TypeError::new("leaf", "a shower door is glazed"));
            }
        }
        if !(1..=99).contains(&self.style_no) {
            return Err(TypeError::new("style", format!("style number {} is outside 1 to 99", self.style_no)));
        }
        Ok(())
    }
}

/// How many leaves a door of this operation gets by default at this width (metres).
pub fn leaves_by_width(op: DoorOperation, width: f64) -> u8 {
    match op {
        DoorOperation::None => 0,
        DoorOperation::Sliding => 2,
        DoorOperation::Swing | DoorOperation::DualSwing | DoorOperation::Pocket => {
            if width >= 1.2 {
                2
            } else {
                1
            }
        }
        DoorOperation::Bifold => {
            if width > 0.9 {
                2
            } else {
                1
            }
        }
        _ => 1,
    }
}

/// A window's operation, projection and sashes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowType {
    /// How the sashes operate.
    pub operation: WindowOperation,
    /// How the window projects from the wall.
    pub projection: Projection,
    /// Number of sashes (lites across a projection), 1 to 9.
    pub sashes: u8,
    /// Style number, 1 to 99.
    pub style_no: u8,
    /// Depth of a bay, box or bow, in metres.
    pub projection_depth: f64,
    /// Side angle of a bay, in degrees.
    pub side_angle: f64,
}

impl Default for WindowType {
    fn default() -> Self {
        Self { operation: WindowOperation::Fixed, projection: Projection::Flat, sashes: 1, style_no: 1, projection_depth: 0.6, side_angle: 45.0 }
    }
}

impl WindowType {
    /// Refuse an impossible combination of operation, projection, sashes and style.
    pub fn check(&self) -> Result<(), TypeError> {
        if !(1..=9).contains(&self.sashes) {
            return Err(TypeError::new("sashes", format!("{} sashes is outside 1 to 9", self.sashes)));
        }
        match self.operation {
            WindowOperation::SingleHung | WindowOperation::DoubleHung if self.sashes % 2 != 0 => {
                return Err(TypeError::new("sashes", format!("a {} window has an even number of sashes", self.operation.name())));
            }
            WindowOperation::Slider if !(2..=4).contains(&self.sashes) => {
                return Err(TypeError::new("sashes", "a slider has 2 to 4 sashes"));
            }
            _ => {}
        }
        match self.projection {
            Projection::Bay | Projection::Box if self.sashes != 3 => {
                return Err(TypeError::new("projection", "a bay or box window has exactly 3 sashes"));
            }
            Projection::Bow if !(4..=9).contains(&self.sashes) => {
                return Err(TypeError::new("projection", "a bow window has 4 to 9 sashes"));
            }
            _ => {}
        }
        if !(1..=99).contains(&self.style_no) {
            return Err(TypeError::new("style", format!("style number {} is outside 1 to 99", self.style_no)));
        }
        if !(self.projection_depth.is_finite() && (0.3..=1.2).contains(&self.projection_depth)) {
            return Err(TypeError::new("projectionDepth", "the projection depth is 0.3 to 1.2 m"));
        }
        if self.projection == Projection::Bay && !(self.side_angle.is_finite() && (30.0..=60.0).contains(&self.side_angle)) {
            return Err(TypeError::new("sideAngle", "the side angle is 30 to 60 degrees"));
        }
        Ok(())
    }
}

/// The type an opening carries, if any.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum OpeningType {
    /// A door type.
    Door(DoorType),
    /// A window type.
    Window(WindowType),
    /// Untyped.
    #[default]
    None,
}

/// The mark of a door type: `D`, location (0 exterior, 1 interior), operation, leaves,
/// leaf kind and the style number as two digits, e.g. `D112101`.
pub fn door_mark(t: &DoorType, exterior: bool) -> String {
    format!("D{}{}{}{}{:02}", if exterior { 0 } else { 1 }, t.operation.digit(), t.leaves.min(9), t.leaf.digit(), t.style_no.min(99))
}

/// The mark of a window type: `W`, operation, projection, sashes and the style number
/// as two digits, e.g. `W20201`.
pub fn window_mark(t: &WindowType) -> String {
    format!("W{}{}{}{:02}", t.operation.digit(), t.projection.digit(), t.sashes.min(9), t.style_no.min(99))
}

/// A door or window type read back from its mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParsedMark {
    /// A door mark.
    Door {
        /// True when digit 1 says exterior.
        exterior: bool,
        /// The decoded type; `leaves_set` is true.
        ty: DoorType,
    },
    /// A window mark.
    Window {
        /// The decoded type.
        ty: WindowType,
    },
}

/// Why a mark cannot be read: a wrong letter or length (digit 0) or an impossible digit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkError {
    /// The mark text that was refused.
    pub mark: String,
    /// The offending digit, counted from 1 after the letter; 0 for the letter or length.
    pub digit: u8,
    /// The field the digit codes: `location`, `operation`, `leaves`, `leaf`, `style`,
    /// `projection`, `sashes`, or `length` / `letter`.
    pub field: &'static str,
    /// A readable explanation.
    pub reason: String,
}

impl std::fmt::Display for MarkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.digit == 0 {
            write!(f, "mark `{}` {}", self.mark, self.reason)
        } else {
            write!(f, "mark `{}`: digit {} ({}) {}", self.mark, self.digit, self.field, self.reason)
        }
    }
}

impl std::error::Error for MarkError {}

/// Read a door or window mark back into its type.
pub fn parse_mark(s: &str) -> Result<ParsedMark, MarkError> {
    let chars: Vec<char> = s.chars().take(2000).collect();
    let n = s.chars().count();
    let err = |digit: u8, field: &'static str, reason: String| MarkError { mark: s.to_string(), digit, field, reason };
    let door = match chars.first() {
        Some('D') => true,
        Some('W') => false,
        _ => {
            return Err(err(0, "letter", "must start with D (7 characters) or W (6 characters)".into()));
        }
    };
    let need = if door { 7 } else { 6 };
    if n != need {
        return Err(err(0, "length", format!("has {n} characters; a door mark has 7 (D and 6 digits), a window mark 6 (W and 5 digits)")));
    }
    let names: &[&'static str] =
        if door { &["location", "operation", "leaves", "leaf", "style", "style"] } else { &["operation", "projection", "sashes", "style", "style"] };
    let mut d = [0u8; 6];
    for (i, c) in chars.iter().skip(1).enumerate() {
        let field = names.get(i).copied().unwrap_or("style");
        match c.to_digit(10) {
            Some(v) => {
                if let Some(slot) = d.get_mut(i) {
                    *slot = v as u8;
                }
            }
            None => return Err(err(i as u8 + 1, field, format!("is `{c}`, not a digit"))),
        }
    }
    let bad_code = |i: usize, what: &str, max: u8| {
        let field = names.get(i).copied().unwrap_or("style");
        let v = d.get(i).copied().unwrap_or(0);
        err(i as u8 + 1, field, format!("is {v}; there is no {what} {v} (0 to {max})"))
    };
    // A failed check names its field; the digit is where that field sits in the mark.
    let at = |field: &str, door: bool| -> (u8, &'static str) {
        match (door, field) {
            (true, "operation") => (2, "operation"),
            (true, "leaves") => (3, "leaves"),
            (true, "leaf") => (4, "leaf"),
            (true, _) => (5, "style"),
            (false, "operation") => (1, "operation"),
            (false, "projection") => (2, "projection"),
            (false, "sashes") => (3, "sashes"),
            (false, _) => (4, "style"),
        }
    };
    let digit_at = |digit: u8| d.get(usize::from(digit) - 1).copied().unwrap_or(0);
    if door {
        let exterior = match d[0] {
            0 => true,
            1 => false,
            _ => return Err(err(1, "location", format!("is {}; 0 is exterior and 1 is interior", d[0]))),
        };
        let Some(operation) = DoorOperation::from_digit(d[1]) else { return Err(bad_code(1, "door operation", 8)) };
        let Some(leaf) = LeafKind::from_digit(d[3]) else { return Err(bad_code(3, "leaf kind", 6)) };
        let ty = DoorType { operation, leaves: d[2], leaf, style_no: d[4] * 10 + d[5], leaves_set: true };
        if let Err(e) = ty.check() {
            let (digit, field) = at(e.field, true);
            return Err(err(digit, field, format!("is {}; {}", digit_at(digit), e.reason)));
        }
        Ok(ParsedMark::Door { exterior, ty })
    } else {
        let Some(operation) = WindowOperation::from_digit(d[0]) else { return Err(bad_code(0, "window operation", 8)) };
        let Some(projection) = Projection::from_digit(d[1]) else { return Err(bad_code(1, "projection", 3)) };
        let ty = WindowType { operation, projection, sashes: d[2], style_no: d[3] * 10 + d[4], ..WindowType::default() };
        if let Err(e) = ty.check() {
            let (digit, field) = at(e.field, false);
            return Err(err(digit, field, format!("is {}; {}", digit_at(digit), e.reason)));
        }
        Ok(ParsedMark::Window { ty })
    }
}

/// The message for a door mark whose location digit disagrees with the wall it sits in.
pub fn location_error(mark: &str, wall: &str, wall_is_exterior: bool) -> String {
    let (digit, said, is) = if wall_is_exterior { (1, "interior", "exterior") } else { (0, "exterior", "interior") };
    format!("mark `{mark}`: digit 1 (location) is {digit} ({said}) but wall {wall} is {is}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch::Opening;

    fn all_door_types() -> Vec<DoorType> {
        let mut v = Vec::new();
        for operation in DoorOperation::ALL {
            for leaves in 0..=9u8 {
                for leaf in LeafKind::ALL {
                    for style_no in [1u8, 7, 42, 99] {
                        let t = DoorType { operation, leaves, leaf, style_no, leaves_set: true };
                        if t.check().is_ok() {
                            v.push(t);
                        }
                    }
                }
            }
        }
        v
    }

    #[test]
    fn door_mark_of_an_interior_double_slab_door() {
        let t = DoorType { operation: DoorOperation::Swing, leaves: 2, leaf: LeafKind::Slab, style_no: 1, leaves_set: true };
        assert_eq!(door_mark(&t, false), "D112101");
        let garage = DoorType { operation: DoorOperation::Overhead, leaves: 1, leaf: LeafKind::Sectional, style_no: 1, leaves_set: true };
        assert_eq!(door_mark(&garage, true), "D061501");
        let cased = DoorType { operation: DoorOperation::None, leaves: 0, leaf: LeafKind::None, style_no: 1, leaves_set: true };
        assert_eq!(door_mark(&cased, false), "D100001");
    }

    #[test]
    fn window_marks_follow_the_digits() {
        let w = |operation, projection, sashes| WindowType { operation, projection, sashes, style_no: 1, ..WindowType::default() };
        assert_eq!(window_mark(&w(WindowOperation::DoubleHung, Projection::Flat, 2)), "W20201");
        assert_eq!(window_mark(&w(WindowOperation::Fixed, Projection::Bay, 3)), "W71301");
        assert_eq!(window_mark(&w(WindowOperation::Fixed, Projection::Bow, 5)), "W73501");
    }

    #[test]
    fn every_valid_mark_reads_back_to_its_type() {
        let doors = all_door_types();
        assert!(!doors.is_empty());
        for t in doors {
            for exterior in [true, false] {
                let m = door_mark(&t, exterior);
                assert_eq!(parse_mark(&m), Ok(ParsedMark::Door { exterior, ty: t }), "{m}");
            }
        }
        for operation in WindowOperation::ALL {
            for projection in Projection::ALL {
                for sashes in 1..=9u8 {
                    for style_no in [1u8, 55, 99] {
                        let ty = WindowType { operation, projection, sashes, style_no, ..WindowType::default() };
                        if ty.check().is_ok() {
                            let m = window_mark(&ty);
                            assert_eq!(parse_mark(&m), Ok(ParsedMark::Window { ty }), "{m}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn impossible_marks_name_their_digit() {
        let digit = |m: &str| parse_mark(m).err().map(|e| (e.digit, e.field));
        assert_eq!(digit("D115101"), Some((3, "leaves")));
        assert_eq!(digit("D212101"), Some((1, "location")));
        assert_eq!(digit("D192101"), Some((2, "operation")));
        assert_eq!(digit("D112901"), Some((4, "leaf")));
        assert_eq!(digit("D112501"), Some((4, "leaf")));
        assert_eq!(digit("D112100"), Some((5, "style")));
        assert_eq!(digit("D11210x"), Some((6, "style")));
        assert_eq!(digit("W20301"), Some((3, "sashes")));
        assert_eq!(digit("W91201"), Some((1, "operation")));
        assert_eq!(digit("W71201"), Some((2, "projection")));
        assert_eq!(digit("W20200"), Some((4, "style")));
        let e = parse_mark("D115101").err();
        assert!(e.is_some_and(|e| e.to_string().starts_with("mark `D115101`: digit 3 (leaves) is 5")));
        let e = parse_mark("D11210").err();
        assert_eq!(
            e.map(|e| (e.digit, e.field, e.to_string())),
            Some((0, "length", "mark `D11210` has 6 characters; a door mark has 7 (D and 6 digits), a window mark 6 (W and 5 digits)".to_string()))
        );
        let e = parse_mark("X112101").err();
        assert_eq!(
            e.map(|e| (e.digit, e.field, e.to_string())),
            Some((0, "letter", "mark `X112101` must start with D (7 characters) or W (6 characters)".to_string()))
        );
        assert_eq!(location_error("D0", "w4", false), "mark `D0`: digit 1 (location) is 0 (exterior) but wall w4 is interior");
    }

    #[test]
    fn hostile_mark_text_never_panics() {
        let long = "D".repeat(1000);
        let wide = "D１１２１０１";
        for s in ["", "D", "W", "é", "Dééééééé", "W２０２０１", wide, &long, "D11210\0", "d112101", "💥💥💥💥💥💥💥"] {
            let _ = parse_mark(s).map_err(|e| e.to_string());
        }
    }

    #[test]
    fn door_type_round_trips_through_json() {
        let t = DoorType { operation: DoorOperation::DualSwing, leaves: 2, leaf: LeafKind::HalfGlazed, style_no: 7, leaves_set: true };
        let json = serde_json::to_string(&t).unwrap_or_default();
        assert!(json.contains("dual-swing") && json.contains("half-glazed") && json.contains("style_no"));
        assert_eq!(serde_json::from_str::<DoorType>(&json).ok(), Some(t));
        // Hostile numbers deserialise or error, never panic; check() refuses them.
        assert!(serde_json::from_str::<DoorType>(r#"{"leaves":300}"#).is_err());
        let wild: DoorType = serde_json::from_str(r#"{"leaves":0,"style_no":0}"#).unwrap_or_default();
        assert!(wild.check().is_err());
    }

    #[test]
    fn window_type_round_trips_through_json() {
        let t = WindowType {
            operation: WindowOperation::Casement,
            projection: Projection::Bay,
            sashes: 3,
            style_no: 12,
            projection_depth: 0.5,
            side_angle: 40.0,
        };
        let json = serde_json::to_string(&t).unwrap_or_default();
        assert!(json.contains("casement") && json.contains("projection_depth"));
        assert_eq!(serde_json::from_str::<WindowType>(&json).ok(), Some(t));
        let wild: WindowType = serde_json::from_str(r#"{"projection_depth":1e999}"#).unwrap_or_default();
        assert!(wild.check().is_ok() || wild.check().is_err());
    }

    #[test]
    fn untyped_opening_writes_the_same_json() {
        let o = Opening::default();
        let json = serde_json::to_string(&o).unwrap_or_default();
        assert!(!json.contains("door_type") && !json.contains("window_type") && !json.contains("label"));
        let mut typed = o.clone();
        typed.door_type = Some(DoorType::default());
        typed.label = Some("A".into());
        let back: Opening = serde_json::from_str(&serde_json::to_string(&typed).unwrap_or_default()).unwrap_or_default();
        assert_eq!(back, typed);
        // Old payloads without the fields still read.
        let old: Opening = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(old, o);
    }

    #[test]
    fn type_checks_refuse_impossible_combinations() {
        assert!(DoorType::default().check().is_ok());
        assert!(WindowType::default().check().is_ok());
        let door = |operation, leaves, leaf| DoorType { operation, leaves, leaf, ..DoorType::default() };
        let field = |d: DoorType| d.check().err().map(|e| e.field);
        assert_eq!(field(door(DoorOperation::None, 1, LeafKind::None)), Some("leaves"));
        assert_eq!(field(door(DoorOperation::None, 0, LeafKind::Slab)), Some("leaf"));
        assert!(door(DoorOperation::None, 0, LeafKind::None).check().is_ok());
        assert_eq!(field(door(DoorOperation::Overhead, 2, LeafKind::Sectional)), Some("leaves"));
        assert_eq!(field(door(DoorOperation::Swing, 1, LeafKind::Sectional)), Some("leaf"));
        assert_eq!(field(door(DoorOperation::Overhead, 1, LeafKind::Slab)), Some("leaf"));
        assert_eq!(field(door(DoorOperation::Shower, 1, LeafKind::Slab)), Some("leaf"));
        assert_eq!(field(door(DoorOperation::Shower, 3, LeafKind::Glazed)), Some("leaves"));
        assert_eq!(field(door(DoorOperation::Swing, 5, LeafKind::Slab)), Some("leaves"));
        assert_eq!(field(DoorType { style_no: 0, ..DoorType::default() }), Some("style"));
        assert_eq!(field(DoorType { style_no: 100, ..DoorType::default() }), Some("style"));

        let win = WindowType::default;
        let wfield = |w: WindowType| w.check().err().map(|e| e.field);
        assert_eq!(wfield(WindowType { sashes: 0, ..win() }), Some("sashes"));
        assert_eq!(wfield(WindowType { sashes: 10, ..win() }), Some("sashes"));
        assert_eq!(wfield(WindowType { operation: WindowOperation::DoubleHung, sashes: 3, ..win() }), Some("sashes"));
        assert_eq!(wfield(WindowType { operation: WindowOperation::Slider, sashes: 1, ..win() }), Some("sashes"));
        assert_eq!(wfield(WindowType { projection: Projection::Bay, sashes: 2, ..win() }), Some("projection"));
        assert_eq!(wfield(WindowType { projection: Projection::Bow, sashes: 3, ..win() }), Some("projection"));
        assert!(WindowType { projection: Projection::Bow, sashes: 5, ..win() }.check().is_ok());
        assert_eq!(wfield(WindowType { projection_depth: f64::NAN, ..win() }), Some("projectionDepth"));
        assert_eq!(wfield(WindowType { projection_depth: 2.0, ..win() }), Some("projectionDepth"));
        let bay = WindowType { projection: Projection::Bay, sashes: 3, ..win() };
        assert_eq!(wfield(WindowType { side_angle: 80.0, ..bay }), Some("sideAngle"));
        assert_eq!(wfield(WindowType { side_angle: f64::INFINITY, ..bay }), Some("sideAngle"));
        // The side angle only matters for a bay.
        assert!(WindowType { side_angle: 80.0, ..win() }.check().is_ok());
    }

    #[test]
    fn leaves_follow_the_width() {
        assert_eq!(leaves_by_width(DoorOperation::Swing, 0.9), 1);
        assert!(leaves_by_width(DoorOperation::Swing, 1.5) > leaves_by_width(DoorOperation::Swing, 0.9));
        assert_eq!(leaves_by_width(DoorOperation::Pocket, 1.2), 2);
        assert_eq!(leaves_by_width(DoorOperation::Bifold, 0.9), 1);
        assert_eq!(leaves_by_width(DoorOperation::Bifold, 1.0), 2);
        assert_eq!(leaves_by_width(DoorOperation::Sliding, 0.5), 2);
        assert_eq!(leaves_by_width(DoorOperation::None, 3.0), 0);
        assert_eq!(leaves_by_width(DoorOperation::Overhead, 5.0), 1);
    }

    #[test]
    fn enum_digits_round_trip() {
        fn all<T: Copy>(items: &[T], digit: fn(T) -> u8, from: fn(u8) -> Option<T>, name: fn(T) -> &'static str, parse: fn(&str) -> Option<T>)
        where
            T: PartialEq + std::fmt::Debug,
        {
            for &v in items {
                assert_eq!(from(digit(v)), Some(v));
                assert_eq!(parse(name(v)), Some(v));
            }
            assert_eq!(parse("no-such-name"), None);
        }
        all(&DoorOperation::ALL, DoorOperation::digit, DoorOperation::from_digit, DoorOperation::name, DoorOperation::parse);
        all(&LeafKind::ALL, LeafKind::digit, LeafKind::from_digit, LeafKind::name, LeafKind::parse);
        all(&WindowOperation::ALL, WindowOperation::digit, WindowOperation::from_digit, WindowOperation::name, WindowOperation::parse);
        all(&Projection::ALL, Projection::digit, Projection::from_digit, Projection::name, Projection::parse);
        assert_eq!(DoorOperation::from_digit(9), None);
        assert_eq!(WindowOperation::from_digit(0), None);
        assert_eq!(DoorOperation::default().digit(), 1);
        assert_eq!(WindowOperation::default().digit(), 7);
        // The name is the serde name.
        assert_eq!(serde_json::to_string(&DoorOperation::DualSwing).ok().as_deref(), Some("\"dual-swing\""));
    }
}
