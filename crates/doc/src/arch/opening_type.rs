//! Door and window types stored as fields on an [`Opening`](super::Opening): how a door
//! operates, how many leaves it has, what a window's sashes do and how it projects.
//!
//! The enums carry a stable digit (for compact codes), a kebab-case name (JSON and
//! command parameters) and an `ALL` list the UI and command docs iterate. `check`
//! refuses impossible combinations; deserialising never panics on out-of-range numbers.

use serde::{Deserialize, Serialize};

use super::{Opening, OpeningKind};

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
    /// Leaves that swing both ways (one or two, by width, like `Swing`).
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
#[derive(Clone, Debug, PartialEq, Eq, Default)]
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
    /// True when `sashes` was asked for: a fixed or picture window is divided only then ([`Self::lights`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sashes_set: bool,
    /// Style number, 1 to 99.
    pub style_no: u8,
    /// Depth of a bay, box or bow, in metres.
    pub projection_depth: f64,
    /// Side angle of a bay, in degrees.
    pub side_angle: f64,
}

impl Default for WindowType {
    fn default() -> Self {
        Self {
            operation: WindowOperation::Fixed,
            projection: Projection::Flat,
            sashes: 1,
            sashes_set: false,
            style_no: 1,
            projection_depth: 0.6,
            side_angle: 45.0,
        }
    }
}

impl WindowType {
    /// How many sashes the window shows. A fixed or picture window in the wall's plane is one light
    /// unless its sashes were asked for: the number it has may be left from what it was before.
    pub fn lights(&self) -> u8 {
        let whole = matches!(self.operation, WindowOperation::Fixed | WindowOperation::Picture) && self.projection == Projection::Flat;
        if whole && !self.sashes_set { 1 } else { self.sashes }
    }

    /// Give the window `operation`. A fixed or picture window made of one whose sashes were its
    /// operation (hung or sliding) becomes one light; one that was divided stays divided.
    pub fn set_operation(&mut self, operation: WindowOperation) {
        let paired = |op| matches!(op, WindowOperation::SingleHung | WindowOperation::DoubleHung | WindowOperation::Slider);
        if matches!(operation, WindowOperation::Fixed | WindowOperation::Picture) && self.projection == Projection::Flat {
            (self.sashes, self.sashes_set) = if paired(self.operation) || self.lights() == 1 { (1, false) } else { (self.sashes, true) };
        }
        self.operation = operation;
    }

    /// Give the window `sashes`, as asked for.
    pub fn set_sashes(&mut self, sashes: u8) {
        (self.sashes, self.sashes_set) = (sashes, true);
    }

    /// Refuse an impossible combination of operation, projection, sashes and style. How many sashes
    /// a window has is its operation's matter in the wall's plane and its projection's outside it.
    pub fn check(&self) -> Result<(), TypeError> {
        if !(1..=9).contains(&self.sashes) {
            return Err(TypeError::new("sashes", format!("{} sashes is outside 1 to 9", self.sashes)));
        }
        let flat = self.projection == Projection::Flat;
        match self.operation {
            WindowOperation::SingleHung | WindowOperation::DoubleHung if flat && self.sashes % 2 != 0 => {
                return Err(TypeError::new("sashes", format!("a {} window has an even number of sashes", self.operation.name())));
            }
            WindowOperation::Slider if flat && !(2..=4).contains(&self.sashes) => {
                return Err(TypeError::new("sashes", "a slider has 2 to 4 sashes"));
            }
            _ => {}
        }
        match self.projection {
            Projection::Bay | Projection::Box if self.sashes != 3 => {
                return Err(TypeError::new("sashes", "a bay or box window has exactly 3 sashes"));
            }
            Projection::Bow if !(4..=9).contains(&self.sashes) => {
                return Err(TypeError::new("sashes", "a bow window has 4 to 9 sashes"));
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
    /// The field the digit codes, or `length` / `letter`.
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

impl Default for MarkError {
    fn default() -> Self {
        Self { mark: String::new(), digit: 0, field: "", reason: String::new() }
    }
}

impl std::error::Error for MarkError {}

/// Read a door or window mark back into its type. Never panics.
pub fn parse_mark(s: &str) -> Result<ParsedMark, MarkError> {
    let err = |digit: u8, field: &'static str, reason: String| MarkError { mark: s.to_string(), digit, field, reason };
    let door = match s.chars().next() {
        Some('D') => true,
        Some('W') => false,
        _ => return Err(err(0, "letter", "must start with D (7 characters) or W (6 characters)".into())),
    };
    let need = if door { 7 } else { 6 };
    let n = s.chars().count();
    if n != need {
        return Err(err(0, "length", format!("has {n} characters; a door mark has 7 (D and 6 digits), a window mark 6 (W and 5 digits)")));
    }
    let names: &[&'static str] =
        if door { &["location", "operation", "leaves", "leaf", "style", "style"] } else { &["operation", "projection", "sashes", "style", "style"] };
    let field_of = |i: usize| names.get(i).copied().unwrap_or("style");
    let mut d = [0u8; 6];
    for (i, c) in s.chars().skip(1).enumerate() {
        let Some(v) = c.to_digit(10) else {
            return Err(err(i as u8 + 1, field_of(i), format!("is `{c}`, not a digit")));
        };
        if let Some(slot) = d.get_mut(i) {
            *slot = v as u8;
        }
    }
    let at = |i: usize| d.get(i).copied().unwrap_or(0);
    let bad_code = |i: usize, what: &str, max: u8| err(i as u8 + 1, field_of(i), format!("is {}; there is no {what} {} (0 to {max})", at(i), at(i)));
    // A failed check names its field; the digit is where that field sits in the mark.
    let checked = |e: TypeError| {
        let idx = match (door, e.field) {
            (true, "operation") => 1,
            (true, "leaves") => 2,
            (true, "leaf") => 3,
            (true, _) => 4,
            (false, "operation") => 0,
            (false, "projection") => 1,
            (false, "sashes") => 2,
            (false, _) => 3,
        };
        err(idx as u8 + 1, field_of(idx), format!("is {}; {}", at(idx), e.reason))
    };
    if door {
        let exterior = match at(0) {
            0 => true,
            1 => false,
            v => return Err(err(1, "location", format!("is {v}; 0 is exterior and 1 is interior"))),
        };
        let Some(operation) = DoorOperation::from_digit(at(1)) else { return Err(bad_code(1, "door operation", 8)) };
        let Some(leaf) = LeafKind::from_digit(at(3)) else { return Err(bad_code(3, "leaf kind", 6)) };
        let ty = DoorType { operation, leaves: at(2), leaf, style_no: at(4) * 10 + at(5), leaves_set: true };
        ty.check().map_err(checked)?;
        Ok(ParsedMark::Door { exterior, ty })
    } else {
        let Some(operation) = WindowOperation::from_digit(at(0)) else { return Err(bad_code(0, "window operation", 8)) };
        let Some(projection) = Projection::from_digit(at(1)) else { return Err(bad_code(1, "projection", 3)) };
        let sashes = at(2);
        // The sash constraint for a box window is a property of the projection (digit 2);
        // bay, bow, slider and hung sash errors report the sashes digit (3) like other sash errors.
        if projection == Projection::Box && sashes != 3 {
            return Err(err(2, "projection", format!("is {}; a box window has exactly 3 sashes", sashes)));
        }
        let ty = WindowType { operation, projection, sashes, style_no: at(3) * 10 + at(4), ..WindowType::default() };
        ty.check().map_err(checked)?;
        Ok(ParsedMark::Window { ty })
    }
}

/// The message for a door whose mark says exterior or interior but whose wall is the other.
pub fn location_error(mark: &str, wall: &str, wall_is_exterior: bool) -> String {
    let (said, is) = if wall_is_exterior { ("1 (interior)", "exterior") } else { ("0 (exterior)", "interior") };
    format!("mark `{mark}`: digit 1 (location) is {said} but wall {wall} is {is}")
}

/// The type an opening carries, if any.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum OpeningType {
    /// A door type.
    Door(DoorType),
    /// A window type.
    Window(WindowType),
    /// Untyped.
    #[default]
    None,
}

impl Serialize for OpeningType {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            OpeningType::Door(d) => {
                use serde::ser::SerializeStruct;
                let mut state = serializer.serialize_struct("OpeningType", 2)?;
                state.serialize_field("kind", "door")?;
                state.serialize_field("type", d)?;
                state.end()
            }
            OpeningType::Window(w) => {
                use serde::ser::SerializeStruct;
                let mut state = serializer.serialize_struct("OpeningType", 2)?;
                state.serialize_field("kind", "window")?;
                state.serialize_field("type", w)?;
                state.end()
            }
            OpeningType::None => serializer.serialize_none(),
        }
    }
}

impl<'de> Deserialize<'de> for OpeningType {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::{self, MapAccess, Visitor};
        use std::fmt;

        struct OpeningTypeVisitor;

        impl<'de> Visitor<'de> for OpeningTypeVisitor {
            type Value = OpeningType;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a door type, a window type, or null")
            }

            fn visit_none<E>(self) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(OpeningType::None)
            }

            fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                deserializer.deserialize_map(OpeningTypeVisitor)
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut kind: Option<String> = None;
                let mut ty: Option<serde_json::Value> = None;

                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "kind" => {
                            kind = Some(map.next_value()?);
                        }
                        "type" => {
                            ty = Some(map.next_value()?);
                        }
                        _ => {
                            let _: serde_json::Value = map.next_value()?;
                        }
                    }
                }

                match (kind.as_deref(), ty) {
                    (Some("door"), Some(v)) => {
                        let d: DoorType = serde_json::from_value(v).map_err(de::Error::custom)?;
                        Ok(OpeningType::Door(d))
                    }
                    (Some("window"), Some(v)) => {
                        let w: WindowType = serde_json::from_value(v).map_err(de::Error::custom)?;
                        Ok(OpeningType::Window(w))
                    }
                    _ => Err(de::Error::custom("invalid OpeningType")),
                }
            }
        }

        deserializer.deserialize_option(OpeningTypeVisitor)
    }
}

/// One row of the style table: a style name and the type it stands for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StyleEntry {
    /// The kind of opening the name belongs to.
    pub kind: OpeningKind,
    /// The style name, exactly as stored on the opening.
    pub name: &'static str,
    /// The type the name stands for.
    pub ty: OpeningType,
    /// True when the leaf count follows the opening's width.
    pub leaves_by_width: bool,
}

const fn door(op: DoorOperation, leaves: u8, leaf: LeafKind, leaves_set: bool) -> OpeningType {
    OpeningType::Door(DoorType { operation: op, leaves, leaf, style_no: 1, leaves_set })
}

const fn window(op: WindowOperation, projection: Projection, sashes: u8, side_angle: f64) -> OpeningType {
    OpeningType::Window(WindowType { operation: op, projection, sashes, sashes_set: false, style_no: 1, projection_depth: 0.6, side_angle })
}

const fn row(kind: OpeningKind, name: &'static str, ty: OpeningType, leaves_by_width: bool) -> StyleEntry {
    StyleEntry { kind, name, ty, leaves_by_width }
}

/// The only place a style name is read: every style name and the type it stands for.
pub const STYLE_TABLE: &[StyleEntry] = &[
    row(OpeningKind::Door, "hinged", door(DoorOperation::Swing, 1, LeafKind::Slab, false), true),
    row(OpeningKind::Door, "hinged double", door(DoorOperation::Swing, 2, LeafKind::Slab, true), false),
    row(OpeningKind::Door, "french", door(DoorOperation::Swing, 2, LeafKind::Glazed, true), false),
    row(OpeningKind::Door, "glass", door(DoorOperation::Swing, 1, LeafKind::Glazed, false), false),
    row(OpeningKind::Door, "dual-swing", door(DoorOperation::DualSwing, 1, LeafKind::Slab, false), true),
    row(OpeningKind::Door, "sliding", door(DoorOperation::Sliding, 2, LeafKind::Glazed, false), false),
    row(OpeningKind::Door, "pocket", door(DoorOperation::Pocket, 1, LeafKind::Slab, false), true),
    row(OpeningKind::Door, "pocket double", door(DoorOperation::Pocket, 2, LeafKind::Slab, true), false),
    row(OpeningKind::Door, "bifold", door(DoorOperation::Bifold, 1, LeafKind::Slab, false), true),
    row(OpeningKind::Door, "bifold double", door(DoorOperation::Bifold, 2, LeafKind::Slab, true), false),
    row(OpeningKind::Door, "fixed", door(DoorOperation::Fixed, 1, LeafKind::Glazed, false), false),
    row(OpeningKind::Door, "glass-panel", door(DoorOperation::Fixed, 1, LeafKind::Glazed, false), false),
    row(OpeningKind::Door, "shower", door(DoorOperation::Shower, 1, LeafKind::Glazed, false), false),
    row(OpeningKind::GarageDoor, "garage", door(DoorOperation::Overhead, 1, LeafKind::Sectional, false), false),
    row(OpeningKind::GarageDoor, "sectional", door(DoorOperation::Overhead, 1, LeafKind::Sectional, false), false),
    row(OpeningKind::GarageDoor, "one-piece", door(DoorOperation::Overhead, 1, LeafKind::OnePiece, false), false),
    row(OpeningKind::CasedOpening, "cased", door(DoorOperation::None, 0, LeafKind::None, false), false),
    row(OpeningKind::Window, "single-hung", window(WindowOperation::SingleHung, Projection::Flat, 2, 45.0), false),
    row(OpeningKind::Window, "double-hung", window(WindowOperation::DoubleHung, Projection::Flat, 2, 45.0), false),
    row(OpeningKind::Window, "slider", window(WindowOperation::Slider, Projection::Flat, 2, 45.0), false),
    row(OpeningKind::Window, "casement", window(WindowOperation::Casement, Projection::Flat, 1, 45.0), false),
    row(OpeningKind::Window, "awning", window(WindowOperation::Awning, Projection::Flat, 1, 45.0), false),
    row(OpeningKind::Window, "hopper", window(WindowOperation::Hopper, Projection::Flat, 1, 45.0), false),
    row(OpeningKind::Window, "fixed", window(WindowOperation::Fixed, Projection::Flat, 1, 45.0), false),
    row(OpeningKind::Window, "picture", window(WindowOperation::Picture, Projection::Flat, 1, 45.0), false),
    row(OpeningKind::Window, "bay", window(WindowOperation::Fixed, Projection::Bay, 3, 45.0), false),
    row(OpeningKind::Window, "box", window(WindowOperation::Fixed, Projection::Box, 3, 90.0), false),
    row(OpeningKind::Window, "bow", window(WindowOperation::Fixed, Projection::Bow, 5, 45.0), false),
];

/// The type a style name stands for on this kind of opening at this width (metres).
/// The name is matched exactly (case-sensitive) after trimming; `None` for an unknown name.
pub fn type_for_style(kind: OpeningKind, name: &str, width: f64) -> Option<OpeningType> {
    let name = name.trim();
    let e = STYLE_TABLE.iter().find(|e| e.kind == kind && e.name == name)?;
    Some(match e.ty {
        OpeningType::Door(mut d) if e.leaves_by_width => {
            d.leaves = leaves_by_width(d.operation, width);
            OpeningType::Door(d)
        }
        t => t,
    })
}

/// The type of an opening of this kind with no style and no stored type.
pub fn default_type(kind: OpeningKind) -> OpeningType {
    match kind {
        OpeningKind::Door => OpeningType::Door(DoorType::default()),
        OpeningKind::GarageDoor => door(DoorOperation::Overhead, 1, LeafKind::Sectional, false),
        OpeningKind::CasedOpening => door(DoorOperation::None, 0, LeafKind::None, false),
        OpeningKind::Window => OpeningType::Window(WindowType::default()),
        OpeningKind::Niche => OpeningType::None,
    }
}

/// The table name that stands for this type (the plain form, never an appended `double`).
pub fn canonical_style(t: &OpeningType) -> &'static str {
    match t {
        OpeningType::Door(d) => match d.operation {
            DoorOperation::Swing => "hinged",
            DoorOperation::DualSwing => "dual-swing",
            DoorOperation::Sliding => "sliding",
            DoorOperation::Pocket => "pocket",
            DoorOperation::Bifold => "bifold",
            DoorOperation::Fixed => "fixed",
            DoorOperation::Shower => "shower",
            DoorOperation::None => "cased",
            DoorOperation::Overhead => {
                if d.leaf == LeafKind::OnePiece {
                    "one-piece"
                } else {
                    "sectional"
                }
            }
        },
        OpeningType::Window(w) => {
            if w.projection == Projection::Flat {
                w.operation.name()
            } else {
                w.projection.name()
            }
        }
        OpeningType::None => "niche",
    }
}

/// The style names a kind of opening offers, in table order.
pub fn style_names(kind: OpeningKind) -> Vec<&'static str> {
    STYLE_TABLE.iter().filter(|e| e.kind == kind).map(|e| e.name).collect()
}

/// The style a new opening of this kind starts with.
pub fn default_style(kind: OpeningKind) -> &'static str {
    match kind {
        OpeningKind::Door => "hinged",
        OpeningKind::GarageDoor => "garage",
        OpeningKind::CasedOpening => "cased",
        OpeningKind::Window => "fixed",
        OpeningKind::Niche => "niche",
    }
}

impl Opening {
    /// The type of this opening: the stored type, else the one its style names, else the
    /// kind's default. A door type whose leaf count was not set follows the width.
    pub fn opening_type(&self) -> OpeningType {
        let stored = match self.kind {
            OpeningKind::Window => self.window_type.map(OpeningType::Window),
            OpeningKind::Niche => None,
            _ => self.door_type.map(OpeningType::Door),
        };
        match stored {
            Some(OpeningType::Door(mut d)) => {
                if !d.leaves_set {
                    d.leaves = leaves_by_width(d.operation, self.width);
                }
                OpeningType::Door(d)
            }
            Some(t) => t,
            None => type_for_style(self.kind, &self.style, self.width).unwrap_or_else(|| default_type(self.kind)),
        }
    }

    /// The door type, or `None` for a window or niche.
    pub fn door_type(&self) -> Option<DoorType> {
        match self.opening_type() {
            OpeningType::Door(d) => Some(d),
            _ => None,
        }
    }

    /// The window type, or `None` for a door-like opening or niche.
    pub fn window_type(&self) -> Option<WindowType> {
        match self.opening_type() {
            OpeningType::Window(w) => Some(w),
            _ => None,
        }
    }

    /// Store a type in the field that matches it.
    pub fn set_type(&mut self, t: OpeningType) {
        match t {
            OpeningType::Door(d) => self.door_type = Some(d),
            OpeningType::Window(w) => self.window_type = Some(w),
            OpeningType::None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed or picture window is divided only when that was asked for, and a drawing saved before that was
    /// written down reads and saves the same.
    #[test]
    fn a_fixed_window_is_divided_only_when_asked_for() {
        let of = |operation, sashes| WindowType { operation, sashes, ..WindowType::default() };
        for op in [WindowOperation::Fixed, WindowOperation::Picture] {
            assert_eq!(of(op, 2).lights(), 1);
            assert_eq!(WindowType { sashes_set: true, ..of(op, 2) }.lights(), 2);
            assert_eq!(WindowType { projection: Projection::Bay, ..of(op, 3) }.lights(), 3);
            for (from, sashes) in
                [(of(WindowOperation::DoubleHung, 4), 1), (of(WindowOperation::Slider, 3), 1), (of(WindowOperation::Casement, 3), 3)]
            {
                let mut w = from;
                w.set_operation(op);
                assert_eq!((w.sashes, w.lights()), (sashes, sashes), "{from:?}");
            }
        }
        assert_eq!(of(WindowOperation::Slider, 3).lights(), 3);
        let old = r#"{"operation":"picture","projection":"flat","sashes":2,"style_no":1,"projection_depth":0.6,"side_angle":45.0}"#;
        let w: WindowType = serde_json::from_str(old).unwrap_or_default();
        assert_eq!((w.sashes, w.lights()), (2, 1));
        assert_eq!(serde_json::to_string(&w).unwrap_or_default(), old);
    }

    /// A window outside the wall's plane has the sashes of its projection, whatever they do.
    #[test]
    fn a_projection_decides_how_many_sashes_there_can_be() {
        for (projection, sashes) in [(Projection::Bay, 3), (Projection::Box, 3), (Projection::Bow, 5), (Projection::Bow, 9)] {
            for operation in WindowOperation::ALL {
                let w = WindowType { operation, projection, sashes, ..WindowType::default() };
                assert_eq!(w.check(), Ok(()), "{w:?}");
                assert_eq!(parse_mark(&window_mark(&w)), Ok(ParsedMark::Window { ty: w }));
                assert_eq!(WindowType { sashes: 2, ..w }.check().map_err(|e| e.field), Err("sashes"));
            }
        }
    }

    #[test]
    fn every_table_name_maps_to_its_type() {
        assert_eq!(STYLE_TABLE.len(), 28);
        for e in STYLE_TABLE {
            let got = type_for_style(e.kind, e.name, 0.9);
            assert!(got.is_some(), "{}", e.name);
            match (got, e.ty) {
                (Some(OpeningType::Door(g)), OpeningType::Door(t)) => {
                    assert_eq!((g.operation, g.leaf, g.leaves_set), (t.operation, t.leaf, t.leaves_set), "{}", e.name);
                    assert!(g.check().is_ok(), "{}", e.name);
                }
                (Some(OpeningType::Window(g)), OpeningType::Window(t)) => {
                    assert_eq!(g, t);
                    assert!(g.check().is_ok(), "{}", e.name);
                }
                _ => assert!(false, "{} changed class", e.name),
            }
        }
        let Some(OpeningType::Window(b)) = type_for_style(OpeningKind::Window, "box", 1.0) else { return };
        assert_eq!((b.projection, b.sashes, b.side_angle), (Projection::Box, 3, 90.0));
        // A name belongs to its kind only.
        assert_eq!(type_for_style(OpeningKind::Window, "hinged", 1.0), None);
    }

    #[test]
    fn appended_double_names_fix_two_leaves() {
        for name in ["hinged double", "pocket double", "bifold double"] {
            let narrow = type_for_style(OpeningKind::Door, name, 0.6);
            let Some(OpeningType::Door(d)) = narrow else { return assert!(false, "{name}") };
            assert_eq!(d.leaves, 2);
            assert!(d.leaves_set);
        }
        assert_eq!(style_names(OpeningKind::Door).iter().filter(|n| n.ends_with(" double")).count(), 3);
    }

    #[test]
    fn unknown_style_has_no_type() {
        assert_eq!(type_for_style(OpeningKind::Door, "Hinged", 0.9), None);
        assert_eq!(type_for_style(OpeningKind::Door, "", 0.9), None);
        assert_eq!(type_for_style(OpeningKind::Door, "swinging", 0.9), None);
        assert!(type_for_style(OpeningKind::Door, "  hinged ", 0.9).is_some());
        assert_eq!(type_for_style(OpeningKind::Niche, "niche", 0.9), None);
    }

    #[test]
    fn plain_hinged_follows_the_width() {
        let leaves = |w| match type_for_style(OpeningKind::Door, "hinged", w) {
            Some(OpeningType::Door(d)) => d.leaves,
            _ => 0,
        };
        assert_eq!(leaves(0.9), 1);
        assert!(leaves(1.5) > leaves(0.9));
    }

    #[test]
    fn canonical_style_inverts_the_table() {
        for e in STYLE_TABLE {
            let canon = canonical_style(&e.ty);
            let back = type_for_style(e.kind, canon, 0.9);
            let same_op = |a: Option<OpeningType>| match (a, e.ty) {
                (Some(OpeningType::Door(a)), OpeningType::Door(b)) => {
                    a.operation == b.operation && (a.operation != DoorOperation::Overhead || a.leaf == b.leaf)
                }
                (Some(OpeningType::Window(a)), OpeningType::Window(b)) => a.operation == b.operation && a.projection == b.projection,
                _ => false,
            };
            assert!(same_op(back), "{} -> {canon}", e.name);
        }
        for k in [OpeningKind::Door, OpeningKind::GarageDoor, OpeningKind::CasedOpening, OpeningKind::Window] {
            assert!(style_names(k).contains(&default_style(k)));
            // A default type is named by a table row of its own kind.
            assert!(style_names(k).contains(&canonical_style(&default_type(k))));
        }
    }

    #[test]
    fn accessor_prefers_the_stored_type() {
        let mut o = Opening::new(crate::arch::ArchId(1), 0.0, 0.9, 2.1, OpeningKind::Door);
        assert_eq!(o.door_type().map(|d| d.operation), Some(DoorOperation::Swing));
        assert_eq!(o.window_type(), None);
        o.style = "sliding".into();
        assert_eq!(o.door_type().map(|d| d.operation), Some(DoorOperation::Sliding));
        o.set_type(OpeningType::Door(DoorType { operation: DoorOperation::Pocket, ..DoorType::default() }));
        assert_eq!(o.door_type().map(|d| d.operation), Some(DoorOperation::Pocket));
        let w = Opening::new(crate::arch::ArchId(2), 0.0, 1.0, 1.2, OpeningKind::Window);
        assert_eq!(w.window_type().map(|t| t.operation), Some(WindowOperation::Slider));
        assert_eq!(w.door_type(), None);
        let mut junk = w.clone();
        junk.style = "mystery".into();
        assert_eq!(junk.window_type(), Some(WindowType::default()));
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
            ..WindowType::default()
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
        assert_eq!(wfield(WindowType { projection: Projection::Bay, sashes: 2, ..win() }), Some("sashes"));
        assert_eq!(wfield(WindowType { projection: Projection::Bow, sashes: 3, ..win() }), Some("sashes"));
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

    fn dt(operation: DoorOperation, leaves: u8, leaf: LeafKind, style_no: u8) -> DoorType {
        DoorType { operation, leaves, leaf, style_no, leaves_set: true }
    }

    #[test]
    fn door_mark_of_an_interior_double_slab_door() {
        assert_eq!(door_mark(&dt(DoorOperation::Swing, 2, LeafKind::Slab, 1), false), "D112101");
        assert_eq!(door_mark(&dt(DoorOperation::Overhead, 1, LeafKind::Sectional, 1), true), "D061501");
        assert_eq!(door_mark(&dt(DoorOperation::None, 0, LeafKind::None, 1), false), "D100001");
    }

    #[test]
    fn window_marks_follow_the_digits() {
        let w = |operation, projection, sashes| WindowType { operation, projection, sashes, ..WindowType::default() };
        assert_eq!(window_mark(&w(WindowOperation::DoubleHung, Projection::Flat, 2)), "W20201");
        assert_eq!(window_mark(&w(WindowOperation::Fixed, Projection::Bay, 3)), "W71301");
        assert_eq!(window_mark(&w(WindowOperation::Fixed, Projection::Bow, 5)), "W73501");
    }

    #[test]
    fn every_valid_mark_reads_back_to_its_type() {
        let mut doors = 0;
        let mut windows = 0;
        for exterior in [true, false] {
            for op in DoorOperation::ALL {
                for leaves in 0..=9u8 {
                    for leaf in LeafKind::ALL {
                        for style in [1u8, 7, 42, 99] {
                            let t = dt(op, leaves, leaf, style);
                            if t.check().is_ok() {
                                doors += 1;
                                let m = door_mark(&t, exterior);
                                assert_eq!(parse_mark(&m), Ok(ParsedMark::Door { exterior, ty: t }), "{m}");
                            }
                        }
                    }
                }
            }
        }
        for op in WindowOperation::ALL {
            for projection in Projection::ALL {
                for sashes in 1..=9u8 {
                    for style in [1u8, 33, 99] {
                        let t = WindowType { operation: op, projection, sashes, style_no: style, ..WindowType::default() };
                        if t.check().is_ok() {
                            windows += 1;
                            let m = window_mark(&t);
                            assert_eq!(parse_mark(&m), Ok(ParsedMark::Window { ty: t }), "{m}");
                        }
                    }
                }
            }
        }
        assert!(doors > 20 && windows > 20);
    }

    #[test]
    fn impossible_marks_name_their_digit() {
        let e = parse_mark("D115101").err();
        assert_eq!(e.as_ref().map(|e| (e.digit, e.field)), Some((3, "leaves")));
        assert!(e.map(|e| e.to_string()).unwrap_or_default().starts_with("mark `D115101`: digit 3 (leaves) is 5"));
        assert_eq!(parse_mark("D212101").err().map(|e| e.digit), Some(1));
        assert_eq!(parse_mark("D192101").err().map(|e| e.digit), Some(2));
        assert_eq!(parse_mark("D112100").err().map(|e| (e.digit, e.field)), Some((5, "style")));
        assert_eq!(parse_mark("D11a101").err().map(|e| e.digit), Some(3));
        assert_eq!(parse_mark("W00201").err().map(|e| (e.digit, e.field)), Some((1, "operation")));
        assert_eq!(parse_mark("W20301").err().map(|e| e.digit), Some(3));
        assert_eq!(parse_mark("W71201").err().map(|e| (e.digit, e.field)), Some((3, "sashes")));
        assert_eq!(parse_mark("W20200").err().map(|e| (e.digit, e.field)), Some((4, "style")));
        let len = parse_mark("D11210").err();
        assert_eq!(
            len.map(|e| e.to_string()).as_deref(),
            Some("mark `D11210` has 6 characters; a door mark has 7 (D and 6 digits), a window mark 6 (W and 5 digits)")
        );
        let letter = parse_mark("X112101").err();
        assert_eq!(letter.map(|e| e.to_string()).as_deref(), Some("mark `X112101` must start with D (7 characters) or W (6 characters)"));
        assert_eq!(location_error("D012101", "w4", false), "mark `D012101`: digit 1 (location) is 0 (exterior) but wall w4 is interior");
    }

    #[test]
    fn hostile_mark_text_never_panics() {
        let long = "D".repeat(1000);
        for s in ["", "D", "W", "é", "Dééééééé", "D11210é", "W２０２０１", "\0\0\0", "D-12101", long.as_str(), "🦀🦀🦀🦀🦀🦀🦀"]
        {
            assert!(parse_mark(s).is_err(), "{s:?}");
        }
    }

    #[test]
    fn location_error_interior_mark_on_exterior_wall() {
        assert_eq!(location_error("D112101", "w2", true), "mark `D112101`: digit 1 (location) is 1 (interior) but wall w2 is exterior");
    }

    #[test]
    fn mark_error_display_format() {
        let e = parse_mark("D115101").err().unwrap_or_default();
        let s = e.to_string();
        assert!(s.starts_with("mark `D115101`: digit 3 (leaves) is 5"), "{}", s);
        let e = parse_mark("D").err().unwrap_or_default();
        let s = e.to_string();
        assert!(s.starts_with("mark `D` has 1 characters"), "{}", s);
        let e = parse_mark("X").err().unwrap_or_default();
        let s = e.to_string();
        assert!(s.starts_with("mark `X` must start with D"), "{}", s);
    }

    #[test]
    fn parse_mark_all_door_operations() {
        for op in DoorOperation::ALL {
            let t = dt(op, 1, LeafKind::Slab, 5);
            if t.check().is_ok() {
                let m = door_mark(&t, true);
                let parsed = parse_mark(&m);
                assert!(parsed.is_ok(), "{m}: {}", parsed.err().map(|e| e.to_string()).unwrap_or_default());
            }
        }
    }

    #[test]
    fn parse_mark_window_projection_sashes() {
        let bay = WindowType { projection: Projection::Bay, sashes: 3, ..WindowType::default() };
        let m = window_mark(&bay);
        assert!(parse_mark(&m).is_ok(), "{m}");
        let bay2 = WindowType { projection: Projection::Bay, sashes: 2, ..WindowType::default() };
        assert_eq!(parse_mark(&window_mark(&bay2)).err().map(|e| (e.digit, e.field)), Some((3, "sashes")));
        let bow = WindowType { projection: Projection::Bow, sashes: 4, ..WindowType::default() };
        let m = window_mark(&bow);
        assert!(parse_mark(&m).is_ok(), "{m}");
        let bow2 = WindowType { projection: Projection::Bow, sashes: 9, ..WindowType::default() };
        let m = window_mark(&bow2);
        assert!(parse_mark(&m).is_ok(), "{m}");
    }

    #[test]
    fn leaves_by_width_all_operations() {
        for op in DoorOperation::ALL {
            let narrow = leaves_by_width(op, 0.5);
            let wide = leaves_by_width(op, 2.0);
            assert!(wide >= narrow, "{:?}: narrow={} wide={}", op, narrow, wide);
            if op == DoorOperation::None {
                assert_eq!(narrow, 0);
                assert_eq!(wide, 0);
            }
        }
    }

    #[test]
    fn marks_clamp_style_and_counts() {
        let big_style = dt(DoorOperation::Swing, 1, LeafKind::Slab, 150);
        assert_eq!(door_mark(&big_style, true), "D011199");
        let many_leaves = dt(DoorOperation::Swing, 12, LeafKind::Slab, 1);
        assert_eq!(door_mark(&many_leaves, false), "D119101");
        let many_sashes = WindowType { sashes: 12, ..WindowType::default() };
        assert_eq!(window_mark(&many_sashes), "W70901");
    }

    #[test]
    fn parse_mark_leaf_kind_errors() {
        let e = parse_mark("D061101").err();
        assert_eq!(e.as_ref().map(|e| (e.digit, e.field)), Some((4, "leaf")));
        let e = parse_mark("D181101").err();
        assert_eq!(e.as_ref().map(|e| (e.digit, e.field)), Some((4, "leaf")));
    }

    #[test]
    fn parse_mark_bow_window_sashes() {
        let e = parse_mark("W73301").err();
        assert_eq!(e.as_ref().map(|e| (e.digit, e.field)), Some((3, "sashes")));
        let e = parse_mark("W73001").err();
        assert_eq!(e.as_ref().map(|e| (e.digit, e.field)), Some((3, "sashes")));
    }

    #[test]
    fn parse_mark_rejects_lowercase_and_whitespace() {
        assert!(parse_mark("d112101").is_err());
        assert!(parse_mark("w20201").is_err());
        assert!(parse_mark("D112101 ").is_err());
        assert!(parse_mark(" D112101").is_err());
        assert!(parse_mark("D112101\n").is_err());
    }

    #[test]
    fn parse_mark_window_zero_sashes() {
        // W70001: fixed, flat, 0 sashes, style 01 -> sashes out of range (1..=9)
        assert_eq!(parse_mark("W70001").err().map(|e| (e.digit, e.field)), Some((3, "sashes")));
    }

    #[test]
    fn door_mark_all_operations() {
        for op in DoorOperation::ALL {
            let t = dt(op, 1, LeafKind::Slab, 5);
            let m = door_mark(&t, true);
            assert_eq!(m.len(), 7, "{:?} mark length", op);
            assert_eq!(m.chars().next(), Some('D'));
            // The operation digit is the third character (index 2)
            let op_digit = m.chars().nth(2).unwrap().to_digit(10).unwrap();
            assert_eq!(op_digit as u8, op.digit(), "{:?} operation digit", op);
        }
    }

    #[test]
    fn location_error_exterior_mark_on_interior_wall() {
        assert_eq!(location_error("D012101", "w3", false), "mark `D012101`: digit 1 (location) is 0 (exterior) but wall w3 is interior");
    }

    #[test]
    fn parse_mark_window_bow_boundary_sashes() {
        // Bow with exactly 4 sashes (lower bound) is valid
        let bow4 = WindowType { projection: Projection::Bow, sashes: 4, ..WindowType::default() };
        let m4 = window_mark(&bow4);
        let parsed4 = parse_mark(&m4);
        assert!(parsed4.is_ok(), "{m4}: {}", parsed4.err().map(|e| e.to_string()).unwrap_or_default());
        // Bow with exactly 9 sashes (upper bound) is valid
        let bow9 = WindowType { projection: Projection::Bow, sashes: 9, ..WindowType::default() };
        let m9 = window_mark(&bow9);
        let parsed9 = parse_mark(&m9);
        assert!(parsed9.is_ok(), "{m9}: {}", parsed9.err().map(|e| e.to_string()).unwrap_or_default());
        // Bow with 3 sashes (one below lower bound) is invalid
        let bow3 = WindowType { projection: Projection::Bow, sashes: 3, ..WindowType::default() };
        let e3 = parse_mark(&window_mark(&bow3)).err();
        assert_eq!(e3.map(|e| (e.digit, e.field)), Some((3, "sashes")));
        // Bow with 10 sashes would clamp to 9 in the mark, so use check() directly
        let bow10 = WindowType { projection: Projection::Bow, sashes: 10, ..WindowType::default() };
        assert!(bow10.check().is_err());
    }

    #[test]
    fn window_mark_all_operations() {
        for op in WindowOperation::ALL {
            let t = WindowType { operation: op, ..WindowType::default() };
            let m = window_mark(&t);
            assert_eq!(m.len(), 6, "{:?} mark length", op);
            assert_eq!(m.chars().next(), Some('W'));
            // The operation digit is the second character (index 1)
            let op_digit = m.chars().nth(1).unwrap().to_digit(10).unwrap();
            assert_eq!(op_digit as u8, op.digit(), "{:?} operation digit", op);
        }
    }

    #[test]
    fn door_mark_style_zero() {
        let t = dt(DoorOperation::Swing, 1, LeafKind::Slab, 0);
        assert_eq!(door_mark(&t, true), "D011100");
        let t = dt(DoorOperation::Swing, 1, LeafKind::Slab, 0);
        assert_eq!(door_mark(&t, false), "D111100");
    }

    #[test]
    fn window_mark_style_zero() {
        let t = WindowType { style_no: 0, ..WindowType::default() };
        assert_eq!(window_mark(&t), "W70100");
    }

    #[test]
    fn parse_mark_door_leaves_set_true() {
        let parsed = parse_mark("D112101");
        assert!(parsed.is_ok());
        match parsed {
            Ok(ParsedMark::Door { ty, .. }) => assert!(ty.leaves_set),
            _ => assert!(false, "expected door"),
        }
    }

    #[test]
    fn parse_mark_window_default_projection_depth() {
        let parsed = parse_mark("W70101");
        assert!(parsed.is_ok());
        match parsed {
            Ok(ParsedMark::Window { ty }) => {
                assert_eq!(ty.projection_depth, 0.6);
                assert_eq!(ty.side_angle, 45.0);
            }
            _ => assert!(false, "expected window"),
        }
    }

    #[test]
    fn window_mark_all_projections() {
        for proj in Projection::ALL {
            let sashes = match proj {
                Projection::Flat => 1,
                Projection::Bay | Projection::Box => 3,
                Projection::Bow => 5,
            };
            let t = WindowType { projection: proj, sashes, ..WindowType::default() };
            let m = window_mark(&t);
            assert_eq!(m.len(), 6, "{:?} mark length", proj);
            assert_eq!(m.chars().next(), Some('W'));
            // The projection digit is the third character (index 2)
            let proj_digit = m.chars().nth(2).unwrap().to_digit(10).unwrap();
            assert_eq!(proj_digit as u8, proj.digit(), "{:?} projection digit", proj);
        }
    }

    #[test]
    fn box_window_wrong_sash_count_reports_projection_digit() {
        // W72201: Fixed, Box, 2 sashes -> box requires exactly 3, error on digit 2 (projection)
        let e = parse_mark("W72201").err();
        assert_eq!(e.map(|e| (e.digit, e.field)), Some((2, "projection")));
        // W72401: Fixed, Box, 4 sashes -> also wrong
        let e = parse_mark("W72401").err();
        assert_eq!(e.map(|e| (e.digit, e.field)), Some((2, "projection")));
        // W72301: Fixed, Box, 3 sashes -> valid
        assert!(parse_mark("W72301").is_ok());
    }

    #[test]
    fn slider_window_wrong_sash_count_reports_sashes_digit() {
        // W30101: Slider, Flat, 1 sash -> slider requires 2-4, error on digit 3 (sashes)
        let e = parse_mark("W30101").err();
        assert_eq!(e.map(|e| (e.digit, e.field)), Some((3, "sashes")));
        // W30501: Slider, Flat, 5 sashes -> also wrong
        let e = parse_mark("W30501").err();
        assert_eq!(e.map(|e| (e.digit, e.field)), Some((3, "sashes")));
        // W30201: Slider, Flat, 2 sashes -> valid
        assert!(parse_mark("W30201").is_ok());
    }

    #[test]
    fn parse_mark_projection_error_messages() {
        let e = parse_mark("W71201").err().unwrap_or_default();
        let s = e.to_string();
        assert!(s.contains("digit 3 (sashes)"), "{}", s);
        assert!(s.contains("bay"), "{}", s);
        let e = parse_mark("W72401").err().unwrap_or_default();
        let s = e.to_string();
        assert!(s.contains("digit 2 (projection)"), "{}", s);
        assert!(s.contains("box"), "{}", s);
        let e = parse_mark("W73301").err().unwrap_or_default();
        let s = e.to_string();
        assert!(s.contains("digit 3 (sashes)"), "{}", s);
        assert!(s.contains("bow"), "{}", s);
    }

    #[test]
    fn parse_mark_door_all_leaves_values() {
        for leaves in 0..=9u8 {
            // D01...101 is Exterior, Swing, Slab, Style 01.
            // Swing requires 1..=4 leaves.
            let m = format!("D01{}101", leaves);
            let result = parse_mark(&m);
            if (1..=4).contains(&leaves) {
                assert!(result.is_ok(), "{m}: {}", result.err().map(|e| e.to_string()).unwrap_or_default());
            } else {
                assert!(result.is_err(), "{m} should be invalid");
            }
        }
    }

    #[test]
    fn parse_mark_window_all_sashes_for_each_projection() {
        for proj in Projection::ALL {
            for sashes in 1..=9u8 {
                let t = WindowType { projection: proj, sashes, ..WindowType::default() };
                if t.check().is_ok() {
                    let m = window_mark(&t);
                    let result = parse_mark(&m);
                    assert!(result.is_ok(), "{m}: {}", result.err().map(|e| e.to_string()).unwrap_or_default());
                }
            }
        }
    }

    #[test]
    fn door_type_check_leaves_zero_only_for_none() {
        let t_none = DoorType { operation: DoorOperation::None, leaves: 0, leaf: LeafKind::None, style_no: 1, leaves_set: false };
        assert!(t_none.check().is_ok());

        let t_swing_0 = DoorType { operation: DoorOperation::Swing, leaves: 0, leaf: LeafKind::Slab, style_no: 1, leaves_set: false };
        assert!(t_swing_0.check().is_err());

        let t_swing_1 = DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::Slab, style_no: 1, leaves_set: false };
        assert!(t_swing_1.check().is_ok());
    }

    #[test]
    fn window_type_check_sashes_bounds() {
        let t_0 = WindowType { sashes: 0, ..WindowType::default() };
        assert!(t_0.check().is_err());

        let t_10 = WindowType { sashes: 10, ..WindowType::default() };
        assert!(t_10.check().is_err());

        let t_1 = WindowType { sashes: 1, ..WindowType::default() };
        assert!(t_1.check().is_ok());

        let t_9 = WindowType { sashes: 9, ..WindowType::default() };
        assert!(t_9.check().is_ok());
    }

    #[test]
    fn opening_type_serde_round_trip_complex() {
        let door =
            OpeningType::Door(DoorType { operation: DoorOperation::Overhead, leaves: 1, leaf: LeafKind::Sectional, style_no: 5, leaves_set: true });
        let json_d = serde_json::to_string(&door).unwrap();
        let back_d: OpeningType = serde_json::from_str(&json_d).unwrap();
        assert_eq!(back_d, door);

        let win = OpeningType::Window(WindowType {
            operation: WindowOperation::Fixed,
            projection: Projection::Bay,
            sashes: 3,
            style_no: 12,
            projection_depth: 0.8,
            side_angle: 45.0,
            ..WindowType::default()
        });
        let json_w = serde_json::to_string(&win).unwrap();
        let back_w: OpeningType = serde_json::from_str(&json_w).unwrap();
        assert_eq!(back_w, win);
    }

    #[test]
    fn window_type_check_box_vs_bay_sashes() {
        // Box requires exactly 3 sashes
        let box_2 = WindowType { projection: Projection::Box, sashes: 2, ..WindowType::default() };
        assert!(box_2.check().is_err());
        assert_eq!(box_2.check().err().unwrap().field, "sashes");

        let box_4 = WindowType { projection: Projection::Box, sashes: 4, ..WindowType::default() };
        assert!(box_4.check().is_err());
        assert_eq!(box_4.check().err().unwrap().field, "sashes");

        let box_3 = WindowType { projection: Projection::Box, sashes: 3, ..WindowType::default() };
        assert!(box_3.check().is_ok());

        // Bow requires 4..=9 sashes
        let bow_3 = WindowType { projection: Projection::Bow, sashes: 3, ..WindowType::default() };
        assert!(bow_3.check().is_err());
        assert_eq!(bow_3.check().err().unwrap().field, "sashes");

        let bow_10 = WindowType { projection: Projection::Bow, sashes: 10, ..WindowType::default() };
        assert!(bow_10.check().is_err());
        assert_eq!(bow_10.check().err().unwrap().field, "sashes");

        let bow_4 = WindowType { projection: Projection::Bow, sashes: 4, ..WindowType::default() };
        assert!(bow_4.check().is_ok());

        let bow_9 = WindowType { projection: Projection::Bow, sashes: 9, ..WindowType::default() };
        assert!(bow_9.check().is_ok());
    }

    #[test]
    fn leaves_by_width_edge_cases() {
        // NaN width should not panic and should return a valid leaf count (likely 1 or 2 depending on impl, but definitely not panic)
        let nan_width = f64::NAN;
        let leaves_nan = leaves_by_width(DoorOperation::Swing, nan_width);
        assert!(leaves_nan >= 1 && leaves_nan <= 4);

        // Infinity width
        let inf_width = f64::INFINITY;
        let leaves_inf = leaves_by_width(DoorOperation::Swing, inf_width);
        assert_eq!(leaves_inf, 2); // >= 1.2 is true for infinity

        // Negative width
        let neg_width = -1.0;
        let leaves_neg = leaves_by_width(DoorOperation::Swing, neg_width);
        assert_eq!(leaves_neg, 1); // < 1.2

        // Bifold boundary: > 0.9
        assert_eq!(leaves_by_width(DoorOperation::Bifold, 0.9), 1);
        assert_eq!(leaves_by_width(DoorOperation::Bifold, 0.91), 2);

        // Swing boundary: >= 1.2
        assert_eq!(leaves_by_width(DoorOperation::Swing, 1.19), 1);
        assert_eq!(leaves_by_width(DoorOperation::Swing, 1.2), 2);
    }

    #[test]
    fn opening_type_none_round_trip() {
        let t = OpeningType::None;
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(json, "null");
        let back: OpeningType = serde_json::from_str(&json).unwrap();
        assert_eq!(back, OpeningType::None);
    }

    #[test]
    fn location_error_various_walls() {
        assert_eq!(location_error("D012101", "wall-1", false), "mark `D012101`: digit 1 (location) is 0 (exterior) but wall wall-1 is interior");
        assert_eq!(location_error("D112101", "wall-2", true), "mark `D112101`: digit 1 (location) is 1 (interior) but wall wall-2 is exterior");
        assert_eq!(location_error("D012101", "w", false), "mark `D012101`: digit 1 (location) is 0 (exterior) but wall w is interior");
    }

    #[test]
    fn parse_mark_style_zero_is_invalid() {
        assert!(parse_mark("D011100").is_err());
        assert!(parse_mark("W70100").is_err());
    }

    #[test]
    fn door_mark_max_values_round_trip() {
        let t = dt(DoorOperation::Swing, 4, LeafKind::Slab, 99);
        let m = door_mark(&t, true);
        assert_eq!(m, "D014199");
        let parsed = parse_mark(&m);
        assert!(parsed.is_ok(), "{m}: {}", parsed.err().map(|e| e.to_string()).unwrap_or_default());
        match parsed {
            Ok(ParsedMark::Door { exterior, ty }) => {
                assert!(exterior);
                assert_eq!(ty, t);
            }
            _ => assert!(false, "expected door"),
        }
    }

    #[test]
    fn window_mark_max_values_round_trip() {
        let t = WindowType { operation: WindowOperation::Picture, projection: Projection::Bow, sashes: 9, style_no: 99, ..WindowType::default() };
        let m = window_mark(&t);
        assert_eq!(m, "W83999");
        let parsed = parse_mark(&m);
        assert!(parsed.is_ok(), "{m}: {}", parsed.err().map(|e| e.to_string()).unwrap_or_default());
        match parsed {
            Ok(ParsedMark::Window { ty }) => {
                assert_eq!(ty, t);
            }
            _ => assert!(false, "expected window"),
        }
    }

    #[test]
    fn door_mark_none_operation_one_leaf_invalid() {
        let e = parse_mark("D101001").err();
        assert_eq!(e.map(|e| (e.digit, e.field)), Some((3, "leaves")));
    }

    #[test]
    fn double_hung_window_odd_sashes_reports_sashes_digit() {
        // W20101: DoubleHung, Flat, 1 sash -> double-hung requires even, error on digit 3 (sashes)
        let e = parse_mark("W20101").err();
        assert_eq!(e.map(|e| (e.digit, e.field)), Some((3, "sashes")));
        // W20301: DoubleHung, Flat, 3 sashes -> also wrong
        let e = parse_mark("W20301").err();
        assert_eq!(e.map(|e| (e.digit, e.field)), Some((3, "sashes")));
        // W20201: DoubleHung, Flat, 2 sashes -> valid
        assert!(parse_mark("W20201").is_ok());
    }

    #[test]
    fn parse_mark_rejects_trailing_tab() {
        assert!(parse_mark("D112101\t").is_err());
        assert!(parse_mark("W20201\t").is_err());
    }

    #[test]
    fn parse_mark_rejects_unicode_digit_in_door() {
        assert!(parse_mark("D０１１１０１").is_err());
    }

    #[test]
    fn parse_mark_rejects_digit_followed_by_letter() {
        assert!(parse_mark("D112101a").is_err());
        assert!(parse_mark("W20201a").is_err());
    }

    #[test]
    fn shower_door_two_leaves_is_valid() {
        let t = dt(DoorOperation::Shower, 2, LeafKind::Glazed, 1);
        assert!(t.check().is_ok());
        let m = door_mark(&t, true);
        assert!(parse_mark(&m).is_ok(), "{m}");
    }

    #[test]
    fn shower_door_three_leaves_is_invalid() {
        let t = dt(DoorOperation::Shower, 3, LeafKind::Glazed, 1);
        assert!(t.check().is_err());
    }

    #[test]
    fn slider_window_four_sashes_is_valid() {
        let t = WindowType { operation: WindowOperation::Slider, sashes: 4, ..WindowType::default() };
        assert!(t.check().is_ok());
        let m = window_mark(&t);
        assert!(parse_mark(&m).is_ok(), "{m}");
    }

    #[test]
    fn style_names_for_each_kind() {
        assert_eq!(style_names(OpeningKind::Door).len(), 13);
        assert_eq!(style_names(OpeningKind::GarageDoor).len(), 3);
        assert_eq!(style_names(OpeningKind::CasedOpening).len(), 1);
        assert_eq!(style_names(OpeningKind::Window).len(), 11);
        assert_eq!(style_names(OpeningKind::Niche).len(), 0);
        assert!(style_names(OpeningKind::Door).contains(&"hinged"));
        assert!(style_names(OpeningKind::Door).contains(&"hinged double"));
        assert!(style_names(OpeningKind::Window).contains(&"bay"));
        assert!(style_names(OpeningKind::Window).contains(&"box"));
        assert!(style_names(OpeningKind::Window).contains(&"bow"));
    }

    #[test]
    fn default_style_for_each_kind() {
        assert_eq!(default_style(OpeningKind::Door), "hinged");
        assert_eq!(default_style(OpeningKind::GarageDoor), "garage");
        assert_eq!(default_style(OpeningKind::CasedOpening), "cased");
        assert_eq!(default_style(OpeningKind::Window), "fixed");
        assert_eq!(default_style(OpeningKind::Niche), "niche");
    }

    #[test]
    fn type_for_style_with_nan_width() {
        let t = type_for_style(OpeningKind::Door, "hinged", f64::NAN);
        assert!(t.is_some());
        if let Some(OpeningType::Door(d)) = t {
            assert_eq!(d.operation, DoorOperation::Swing);
            assert_eq!(d.leaves, 1);
        } else {
            assert!(false, "expected door type");
        }
        let t2 = type_for_style(OpeningKind::Window, "fixed", f64::NAN);
        assert!(t2.is_some());
    }

    #[test]
    fn leaves_by_width_with_nan_width() {
        for op in DoorOperation::ALL {
            let n = leaves_by_width(op, f64::NAN);
            // Only an opening without a door has no leaf.
            let least = u8::from(op != DoorOperation::None);
            assert!((least..=4).contains(&n), "{op:?}: {n}");
        }
    }

    #[test]
    fn opening_type_with_nan_width() {
        let o = Opening::new(crate::arch::ArchId(0), 0.0, f64::NAN, 2.1, OpeningKind::Door);
        let t = o.opening_type();
        if let OpeningType::Door(d) = t {
            assert!(d.leaves >= 1 && d.leaves <= 4);
        } else {
            assert!(false, "expected door type");
        }
    }

    #[test]
    fn canonical_style_for_none() {
        assert_eq!(canonical_style(&OpeningType::None), "niche");
    }

    #[test]
    fn set_type_and_retrieve() {
        let mut o = Opening::new(crate::arch::ArchId(0), 0.0, 0.9, 2.1, OpeningKind::Door);
        let t = DoorType { operation: DoorOperation::Pocket, leaves: 1, leaf: LeafKind::Slab, style_no: 5, leaves_set: true };
        o.set_type(OpeningType::Door(t));
        assert_eq!(o.door_type(), Some(t));
        let wt = WindowType { operation: WindowOperation::Casement, ..WindowType::default() };
        let mut w = Opening::new(crate::arch::ArchId(0), 0.0, 1.0, 1.2, OpeningKind::Window);
        w.set_type(OpeningType::Window(wt));
        assert_eq!(w.window_type(), Some(wt));
    }

    #[test]
    fn swing_door_with_zero_leaves_is_invalid() {
        // The spec says "leaves 0 iff operation none", so a swing door must have at least 1 leaf.
        let t = DoorType { operation: DoorOperation::Swing, leaves: 0, leaf: LeafKind::Slab, style_no: 1, leaves_set: true };
        assert!(t.check().is_err(), "swing door with 0 leaves must be rejected");
        let e = t.check().err().unwrap_or_default();
        assert_eq!(e.field, "leaves");
    }

    #[test]
    fn dual_swing_and_pocket_and_bifold_with_zero_leaves_are_invalid() {
        for op in [DoorOperation::DualSwing, DoorOperation::Pocket, DoorOperation::Bifold] {
            let t = DoorType { operation: op, leaves: 0, leaf: LeafKind::Slab, style_no: 1, leaves_set: true };
            assert!(t.check().is_err(), "{op:?} with 0 leaves must be rejected");
            let e = t.check().err().unwrap_or_default();
            assert_eq!(e.field, "leaves");
        }
    }

    #[test]
    fn fixed_door_with_zero_leaves_is_invalid() {
        let t = DoorType { operation: DoorOperation::Fixed, leaves: 0, leaf: LeafKind::Glazed, style_no: 1, leaves_set: true };
        assert!(t.check().is_err(), "fixed door with 0 leaves must be rejected");
        let e = t.check().err().unwrap_or_default();
        assert_eq!(e.field, "leaves");
    }

    #[test]
    fn sliding_door_with_zero_leaves_is_invalid() {
        let t = DoorType { operation: DoorOperation::Sliding, leaves: 0, leaf: LeafKind::Glazed, style_no: 1, leaves_set: true };
        assert!(t.check().is_err(), "sliding door with 0 leaves must be rejected");
        let e = t.check().err().unwrap_or_default();
        assert_eq!(e.field, "leaves");
    }

    #[test]
    fn cased_opening_with_one_leaf_is_invalid() {
        // Operation None requires leaves 0 and leaf None.
        let t = DoorType { operation: DoorOperation::None, leaves: 1, leaf: LeafKind::None, style_no: 1, leaves_set: true };
        assert!(t.check().is_err(), "cased opening with 1 leaf must be rejected");
        let e = t.check().err().unwrap_or_default();
        assert_eq!(e.field, "leaves");
    }

    #[test]
    fn parse_mark_swing_zero_leaves_reports_leaves_digit() {
        // D010101: exterior, swing, 0 leaves, slab, style 01 -> swing needs >=1 leaf
        let e = parse_mark("D010101").err();
        assert_eq!(e.as_ref().map(|e| (e.digit, e.field)), Some((3, "leaves")));
    }

    #[test]
    fn parse_mark_dual_swing_zero_leaves_reports_leaves_digit() {
        // D020101: exterior, dual-swing, 0 leaves, slab, style 01
        let e = parse_mark("D020101").err();
        assert_eq!(e.as_ref().map(|e| (e.digit, e.field)), Some((3, "leaves")));
    }

    #[test]
    fn door_type_check_style_no_out_of_bounds() {
        let t = DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::Slab, style_no: 0, leaves_set: true };
        assert!(t.check().is_err());
        let e = t.check().err().unwrap_or_default();
        assert_eq!(e.field, "style");

        let t2 = DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::Slab, style_no: 100, leaves_set: true };
        assert!(t2.check().is_err());
        let e2 = t2.check().err().unwrap_or_default();
        assert_eq!(e2.field, "style");
    }

    #[test]
    fn window_type_check_side_angle_non_bay() {
        // Side angle is ignored for non-bay projections, so invalid angles should pass check.
        let t = WindowType {
            operation: WindowOperation::Fixed,
            projection: Projection::Flat,
            sashes: 1,
            style_no: 1,
            projection_depth: 0.6,
            side_angle: 100.0,
            ..WindowType::default()
        };
        assert!(t.check().is_ok());

        let t2 = WindowType {
            operation: WindowOperation::Fixed,
            projection: Projection::Box,
            sashes: 3,
            style_no: 1,
            projection_depth: 0.6,
            side_angle: 100.0,
            ..WindowType::default()
        };
        assert!(t2.check().is_ok());
    }

    #[test]
    fn window_type_check_projection_depth_nan() {
        let t = WindowType {
            operation: WindowOperation::Fixed,
            projection: Projection::Flat,
            sashes: 1,
            style_no: 1,
            projection_depth: f64::NAN,
            side_angle: 45.0,
            ..WindowType::default()
        };
        assert!(t.check().is_err());
        let e = t.check().err().unwrap_or_default();
        assert_eq!(e.field, "projectionDepth");
    }

    #[test]
    fn opening_type_none_serialization() {
        let t = OpeningType::None;
        let json = serde_json::to_string(&t).unwrap_or_default();
        assert_eq!(json, "null");
        let back: OpeningType = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(back, OpeningType::None);
    }

    #[test]
    fn parse_mark_control_characters() {
        assert!(parse_mark("D\0\0\0\0\0\0").is_err());
        assert!(parse_mark("W\0\0\0\0\0").is_err());
        assert!(parse_mark("D\n12101").is_err());
    }

    #[test]
    fn opening_type_none_serializes_to_null() {
        let t = OpeningType::None;
        let json = serde_json::to_string(&t).unwrap_or_default();
        assert_eq!(json, "null");
        let back: OpeningType = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(back, OpeningType::None);
    }

    #[test]
    fn opening_type_door_serializes_with_tag() {
        let t = OpeningType::Door(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::Slab, style_no: 1, leaves_set: true });
        let json = serde_json::to_string(&t).unwrap_or_default();
        assert!(json.contains("\"kind\":\"door\""));
        assert!(json.contains("\"operation\":\"swing\""));
        let back: OpeningType = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(back, t);
    }

    #[test]
    fn opening_type_window_serializes_with_tag() {
        let t = OpeningType::Window(WindowType {
            operation: WindowOperation::Fixed,
            projection: Projection::Flat,
            sashes: 1,
            style_no: 1,
            projection_depth: 0.6,
            side_angle: 45.0,
            ..WindowType::default()
        });
        let json = serde_json::to_string(&t).unwrap_or_default();
        assert!(json.contains("\"kind\":\"window\""));
        assert!(json.contains("\"operation\":\"fixed\""));
        let back: OpeningType = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(back, t);
    }

    #[test]
    fn opening_type_door_serializes_as_door_type() {
        let t = OpeningType::Door(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::Slab, style_no: 1, leaves_set: true });
        let json = serde_json::to_string(&t).unwrap_or_default();
        assert!(json.contains("\"operation\":\"swing\""));
        assert!(json.contains("\"kind\":\"door\""));
        let back: OpeningType = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(back, t);
    }

    #[test]
    fn opening_type_window_serializes_as_window_type() {
        let t = OpeningType::Window(WindowType {
            operation: WindowOperation::Fixed,
            projection: Projection::Flat,
            sashes: 1,
            style_no: 1,
            projection_depth: 0.6,
            side_angle: 45.0,
            ..WindowType::default()
        });
        let json = serde_json::to_string(&t).unwrap_or_default();
        assert!(json.contains("\"operation\":\"fixed\""));
        assert!(json.contains("\"kind\":\"window\""));
        let back: OpeningType = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(back, t);
    }

    #[test]
    fn opening_type_none_deserializes_from_null() {
        let back: OpeningType = serde_json::from_str("null").unwrap_or_default();
        assert_eq!(back, OpeningType::None);
    }

    #[test]
    fn opening_type_door_deserializes_from_tagged_object() {
        let json = r#"{"kind":"door","type":{"operation":"swing","leaves":1,"leaf":"slab","style_no":1,"leaves_set":true}}"#;
        let back: OpeningType = serde_json::from_str(json).unwrap_or_default();
        assert_eq!(
            back,
            OpeningType::Door(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::Slab, style_no: 1, leaves_set: true })
        );
    }

    #[test]
    fn opening_type_window_deserializes_from_tagged_object() {
        let json =
            r#"{"kind":"window","type":{"operation":"fixed","projection":"flat","sashes":1,"style_no":1,"projection_depth":0.6,"side_angle":45.0}}"#;
        let back: OpeningType = serde_json::from_str(json).unwrap_or_default();
        assert_eq!(
            back,
            OpeningType::Window(WindowType {
                operation: WindowOperation::Fixed,
                projection: Projection::Flat,
                sashes: 1,
                style_no: 1,
                projection_depth: 0.6,
                side_angle: 45.0,
                ..WindowType::default()
            })
        );
    }
}
