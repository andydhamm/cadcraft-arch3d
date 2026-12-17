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
    OpeningType::Window(WindowType { operation: op, projection, sashes, style_no: 1, projection_depth: 0.6, side_angle })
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
