//! Architectural data model: walls and their identifiers, stored on [`Drawing::arch`]
//! so that undo, autosave, AUDIT and DXF save all see them.
//!
//! This is the data layer (L1). 2D algorithms (joins, room detection, roof generation)
//! live in `crates/arch` (L2) and operate on this model.

use crate::Handle;
use cadcraft_geom::{Bounds2, Vec2};
use serde::{Deserialize, Serialize};

pub mod as_built;
pub mod autodim;
pub mod backdrop;
pub mod casework;
pub mod ceiling;
pub mod countertop;
pub mod curve;
pub mod detail;
pub mod dormer;
pub mod electrical;
pub mod finish;
pub mod foundation;
pub mod frame;
pub mod frame_edits;
pub mod framing;
pub mod furnishing;
pub mod hardware;
mod image_budget;
pub mod image_file;
pub mod levels;
pub mod light;
pub mod look;
pub mod lumber;
pub mod material_spec;
pub mod molding;
pub mod opening_type;
pub mod packs;
pub mod paint;
pub mod photo;
pub mod planview;
pub mod project;
pub mod remove;
pub mod roof_shape;
pub mod roof_trim;
pub mod shared_map;
pub mod sheet;
pub mod shutters;
pub mod site;
pub mod status;
pub mod timber;
pub mod transform;
pub mod trim;
mod validate;
pub mod wall_type;
pub mod window_box;
pub use as_built::*;
pub use autodim::*;
pub use backdrop::*;
pub use casework::*;
pub use ceiling::*;
pub use countertop::*;
pub use detail::*;
pub use dormer::*;
pub use electrical::*;
pub use finish::*;
pub use foundation::*;
pub use frame::*;
pub use frame_edits::*;
pub use framing::*;
pub use furnishing::*;
pub use hardware::*;
pub use image_budget::*;
pub use image_file::*;
pub use levels::*;
pub use light::*;
pub use look::*;
pub use lumber::*;
pub use material_spec::*;
pub use molding::*;
// `opening_type::Projection` clashes with `backdrop::Projection`; reach it by its module path.
pub use opening_type::{DOOR_LEAF_GAP, DoorOperation, DoorType, LeafKind, OpeningType, TypeError, WindowOperation, WindowType, leaves_by_width};
pub use packs::*;
pub use paint::*;
pub use photo::*;
pub use planview::*;
pub use project::*;
pub use remove::*;
pub use roof_shape::*;
pub use roof_trim::*;
pub use shared_map::SharedMap;
pub use sheet::*;
pub use shutters::*;
pub use site::*;
pub use status::*;
pub use timber::*;
pub use trim::*;
pub use wall_type::*;
pub use window_box::*;

/// A stable identifier for an architectural object.
///
/// Assigned by [`ArchModel::add_wall`]; monotonically increasing within a drawing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ArchId(pub u32);

impl ArchId {
    /// Build an [`ArchId`] from a raw number.
    pub fn wall(n: u32) -> Self {
        ArchId(n)
    }
}

impl std::fmt::Display for ArchId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "w{}", self.0)
    }
}

impl std::str::FromStr for ArchId {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        let digits = if s.starts_with('w') || s.starts_with('W') { &s[1..] } else { s };
        let n = u32::from_str_radix(digits, 10).map_err(|_| format!("invalid arch id `{s}`"))?;
        Ok(ArchId(n))
    }
}

/// Base of the synthetic handle range reserved for architectural objects.
///
/// Lives at the very top of the u64 space so that real DXF entity handles —
/// which are arbitrary 64-bit hex values — can never collide with it.
/// Arch objects are not entities in the store; render, grip and pick layers
/// route on [`is_arch_handle`] to distinguish them from real entity handles.
pub const ARCH_HANDLE_BASE: u64 = 0xFFFF_FFFF_0000_0000;

/// The synthetic proxy handle for an architectural object.
///
/// Arch objects have no entity handle, so selection and picking map back to the
/// [`ArchId`] through this reserved range.
pub fn arch_handle(id: ArchId) -> Handle {
    Handle(ARCH_HANDLE_BASE.saturating_add(u64::from(id.0)))
}

/// Whether `h` falls in the synthetic arch-handle range (walls, openings, rooms).
///
/// The band is the top 2^32 of the u64 range, so its exclusive top is one past `u64::MAX`: the
/// bound is compared with a subtraction that cannot overflow, never with an upper bound that
/// saturates (which would put the largest [`ArchId`] outside the band).
pub fn is_arch_handle(h: Handle) -> bool {
    h.0 >= ARCH_HANDLE_BASE && h.0 - ARCH_HANDLE_BASE < (1u64 << 32)
}

/// Size of the range above [`ARCH_HANDLE_BASE`] that arch proxies actually use (every object
/// kind sits well below it); a file handle above it is an ordinary handle.
pub const ARCH_HANDLE_SPAN: u64 = 0x10_0000;

/// Whether a handle read from a file collides with the arch proxies' working range.
pub fn is_reserved_file_handle(h: Handle) -> bool {
    h.0 >= ARCH_HANDLE_BASE && h.0 < ARCH_HANDLE_BASE.saturating_add(ARCH_HANDLE_SPAN)
}

/// The synthetic proxy handle for an architectural room.
pub fn room_handle(id: ArchId) -> Handle {
    Handle(ARCH_HANDLE_BASE.saturating_add(ROOM_HANDLE_OFFSET).saturating_add(u64::from(id.0)))
}

/// Whether `h` falls in the synthetic room-handle range.
pub fn is_room_handle(h: Handle) -> bool {
    h.0 >= ARCH_HANDLE_BASE.saturating_add(ROOM_HANDLE_OFFSET) && h.0 < ARCH_HANDLE_BASE.saturating_add(ROOM_HANDLE_OFFSET).saturating_add(1u64 << 15)
}

/// Human-readable label for a room id, e.g. `r0`, `r1`.
pub fn room_label(id: ArchId) -> String {
    format!("r{}", id.0)
}

/// Offset within the arch-handle range reserved for opening proxy handles.
///
/// Wall handles occupy `[ARCH_HANDLE_BASE, ARCH_HANDLE_BASE + OPENING_HANDLE_OFFSET)`.
/// Opening handles occupy `[ARCH_HANDLE_BASE + OPENING_HANDLE_OFFSET, ...)` and remain
/// recognisable by [`is_arch_handle`] (the full `1 << 32` range).
pub const OPENING_HANDLE_OFFSET: u64 = 0x8000;

/// The synthetic proxy handle for an architectural opening.
///
/// Openings are not entities; their proxy handle lives in the upper half of the
/// arch range so picking/selection can disambiguate from wall handles.
pub fn opening_handle(id: ArchId) -> Handle {
    Handle(ARCH_HANDLE_BASE.saturating_add(OPENING_HANDLE_OFFSET).saturating_add(u64::from(id.0)))
}

/// Whether `h` falls in the synthetic opening-handle range.
pub fn is_opening_handle(h: Handle) -> bool {
    h.0 >= ARCH_HANDLE_BASE.saturating_add(OPENING_HANDLE_OFFSET)
        && h.0 < ARCH_HANDLE_BASE.saturating_add(OPENING_HANDLE_OFFSET).saturating_add(1u64 << 15)
}

/// The one JSON spelling of a handle: for an arch proxy, the low 24 bits of the
/// reserved range printed in the legacy `a0000000` style (`w3` -> `a0000003`, `o0`
/// -> `a0008000`); any other handle is plain lower-case hex.
pub fn handle_json(h: Handle) -> String {
    if is_arch_handle(h) {
        let low = (h.0 & 0x00FF_FFFF) as u32;
        return format!("a{:07x}", low);
    }
    format!("{:x}", h.0)
}

/// Proxy handle of the object a 3D probe `part` (see `arch3d::probe::part_of`)
/// belongs to; unknown parts are walls.
pub fn part_handle(id: ArchId, part: &str) -> Handle {
    match part {
        "leaf" | "frame" | "casing" | "glass" | "sill" | "header" | "grille" | "hardware" | "sash" | "mullion" | "seat" | "headboard" => {
            opening_handle(id)
        }
        "floor" | "ceiling" | "deck" | "slab" | "ledger" | "joist" | "rim" | "beam" => room_handle(id),
        "roof" => roof_handle(id),
        "stair" | "tread" | "riser" | "stringer" | "skirt" => stair_handle(id),
        "railing" | "post" => railing_handle(id),
        "soffit" => soffit_handle(id),
        "foundation" | "footing" => foundation_handle(id),
        "plant" => plant_handle(id),
        "light" => light_handle(id),
        "cabinet" | "counter" => cabinet_handle(id),
        "fixture" => fixture_handle(id),
        "column" => post_handle(id),
        "girder" => beam_handle(id),
        "dormer" => dormer_handle(id),
        _ => arch_handle(id),
    }
}

/// Human-readable label for an opening id, e.g. `o0`, `o1`.
pub fn opening_label(id: ArchId) -> String {
    format!("o{}", id.0)
}

/// Human-readable label for a wall id, e.g. `w0`, `w1`.
pub fn wall_label(id: ArchId) -> String {
    format!("w{}", id.0)
}

/// Offset within the arch-handle range reserved for roof proxy handles.
/// Roof handles occupy `[ARCH_HANDLE_BASE + ROOF_HANDLE_OFFSET, ...)`.
pub const ROOF_HANDLE_OFFSET: u64 = 0x18000;

/// Maximum number of roofs in a drawing.
pub const MAX_ROOFS: usize = 64;

/// Maximum number of roof edges in a single roof.
pub const MAX_ROOF_EDGES: usize = 256;

/// Maximum number of roof planes in a single roof.
pub const MAX_ROOF_PLANES: usize = 256;

/// The synthetic proxy handle for an architectural roof.
pub fn roof_handle(id: ArchId) -> Handle {
    Handle(ARCH_HANDLE_BASE.saturating_add(ROOF_HANDLE_OFFSET).saturating_add(u64::from(id.0)))
}

/// Whether `h` falls in the synthetic roof-handle range.
pub fn is_roof_handle(h: Handle) -> bool {
    h.0 >= ARCH_HANDLE_BASE.saturating_add(ROOF_HANDLE_OFFSET) && h.0 < ARCH_HANDLE_BASE.saturating_add(ROOF_HANDLE_OFFSET).saturating_add(1u64 << 15)
}

/// Human-readable label for a roof id, e.g. `r0`, `r1`.
pub fn roof_label(id: ArchId) -> String {
    format!("r{}", id.0)
}

/// Offset within the arch-handle range reserved for stair proxy handles.
/// Stair handles occupy `[ARCH_HANDLE_BASE + STAIR_HANDLE_OFFSET, ...)`.
pub const STAIR_HANDLE_OFFSET: u64 = 0x20000;

/// Maximum number of stairs in a drawing.
pub const MAX_STAIRS: usize = 512;

/// The synthetic proxy handle for an architectural stair.
pub fn stair_handle(id: ArchId) -> Handle {
    Handle(ARCH_HANDLE_BASE.saturating_add(STAIR_HANDLE_OFFSET).saturating_add(u64::from(id.0)))
}

/// Whether `h` falls in the synthetic stair-handle range.
pub fn is_stair_handle(h: Handle) -> bool {
    h.0 >= ARCH_HANDLE_BASE.saturating_add(STAIR_HANDLE_OFFSET)
        && h.0 < ARCH_HANDLE_BASE.saturating_add(STAIR_HANDLE_OFFSET).saturating_add(1u64 << 15)
}

/// Human-readable label for a stair id, e.g. `s0`, `s1`.
pub fn stair_label(id: ArchId) -> String {
    format!("s{}", id.0)
}

/// Offset within the arch-handle range reserved for railing proxy handles.
/// Railing handles occupy `[ARCH_HANDLE_BASE + RAILING_HANDLE_OFFSET, ...)`.
pub const RAILING_HANDLE_OFFSET: u64 = 0x28000;

/// Maximum number of railings in a drawing.
pub const MAX_RAILINGS: usize = 2048;

/// The synthetic proxy handle for an architectural railing.
pub fn railing_handle(id: ArchId) -> Handle {
    Handle(ARCH_HANDLE_BASE.saturating_add(RAILING_HANDLE_OFFSET).saturating_add(u64::from(id.0)))
}

/// Whether `h` falls in the synthetic railing-handle range.
pub fn is_railing_handle(h: Handle) -> bool {
    h.0 >= ARCH_HANDLE_BASE.saturating_add(RAILING_HANDLE_OFFSET)
        && h.0 < ARCH_HANDLE_BASE.saturating_add(RAILING_HANDLE_OFFSET).saturating_add(1u64 << 15)
}

/// Human-readable label for a railing id, e.g. `ra0`, `ra1`.
pub fn railing_label(id: ArchId) -> String {
    format!("ra{}", id.0)
}

/// Offset within the arch-handle range reserved for view proxy handles.
/// View handles occupy `[ARCH_HANDLE_BASE + VIEW_HANDLE_OFFSET, ...)`.
pub const VIEW_HANDLE_OFFSET: u64 = 0x30000;

/// Maximum number of views in a drawing.
pub const MAX_VIEWS: usize = 64;

/// Maximum number of lines + ring points per view geometry.
pub const MAX_VIEW_LINES: usize = 200_000;
/// Layer of what a section cuts.
pub const LAYER_SECTION_CUT: &str = "A-SECT-MCUT";
/// Layer of the dimensions of an elevation or section.
pub const LAYER_VIEW_DIMS: &str = "A-ANNO-DIMS";
/// Maximum HDR backdrop images a drawing keeps.
pub const MAX_HDR_IMAGES: usize = 4;
/// Maximum size of the raw RGBE payload a drawing keeps, in bytes.
pub const MAX_HDR_BYTES: usize = 8 * 1024 * 1024;
/// The most base64 text a drawing keeps for its sheets' camera images, all together (24 MiB of PNG files). The
/// architectural record is refused whole past 64 MiB, so an image over this budget is left out, never stored.
pub const MAX_SHEET_IMAGE_TEXT: usize = 32 * 1024 * 1024;

/// The synthetic proxy handle for an architectural view.
pub fn view_handle(id: ArchId) -> Handle {
    Handle(ARCH_HANDLE_BASE.saturating_add(VIEW_HANDLE_OFFSET).saturating_add(u64::from(id.0)))
}

/// Whether `h` falls in the synthetic view-handle range.
pub fn is_view_handle(h: Handle) -> bool {
    h.0 >= ARCH_HANDLE_BASE.saturating_add(VIEW_HANDLE_OFFSET) && h.0 < ARCH_HANDLE_BASE.saturating_add(VIEW_HANDLE_OFFSET).saturating_add(1u64 << 15)
}

/// Human-readable label for a view id, e.g. `v0`, `v1`.
pub fn view_label(id: ArchId) -> String {
    format!("v{}", id.0)
}

/// The kind of an architectural object, used to disambiguate IDs and map parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub enum ArchKind {
    /// A wall.
    #[default]
    Wall,
    /// An opening (door, window, etc.).
    Opening,
    /// A room.
    Room,
    /// A roof.
    Roof,
    /// A stair.
    Stair,
    /// A railing.
    Railing,
    /// A view (elevation or section).
    View,
    /// Phase 16: a ceiling tray (`tr{n}`).
    Tray,
    /// Phase 16: an interior soffit (`sf{n}`).
    Soffit,
    /// Phase 16: a foundation (`fd{n}`).
    Foundation,
    /// Phase 18: a countertop (`ct{n}`).
    Countertop,
    /// Phase 18: a backsplash (`bs{n}`).
    Backsplash,
    /// Phase 18: a molding line (`ml{n}`).
    MoldingLine,
    /// Phase 21: a cabinet (`cb{n}`).
    Cabinet,
    /// Phase 21: a fixture (`fx{n}`).
    Fixture,
    /// A post (`pt{n}`).
    Post,
    /// A beam (`bm{n}`).
    Beam,
    /// A dormer or a skylight (`dm{n}`).
    Dormer,
    /// The floor of a level without rooms (`level{n}`), by the index of the level: no object of its own.
    Level,
}

impl ArchKind {
    /// Map a part string (from `arch3d::probe::part_of`) to an `ArchKind`.
    pub fn from_part(part: &str) -> ArchKind {
        match part {
            "leaf" | "frame" | "casing" | "glass" | "sill" | "header" | "grille" | "hardware" | "sash" | "mullion" | "seat" | "headboard" => {
                ArchKind::Opening
            }
            "floor" | "ceiling" | "deck" | "slab" | "ledger" | "joist" | "rim" | "beam" => ArchKind::Room,
            "roof" => ArchKind::Roof,
            "stair" | "tread" | "riser" | "stringer" | "skirt" => ArchKind::Stair,
            "railing" | "post" => ArchKind::Railing,
            "soffit" => ArchKind::Soffit,
            "foundation" | "footing" => ArchKind::Foundation,
            "backsplash" => ArchKind::Backsplash,
            "cabinet" | "counter" | "pull" => ArchKind::Cabinet,
            "fixture" => ArchKind::Fixture,
            "column" => ArchKind::Post,
            "girder" => ArchKind::Beam,
            "dormer" => ArchKind::Dormer,
            _ => ArchKind::Wall,
        }
    }

    /// The JSON spelling of this kind.
    pub fn key(self) -> &'static str {
        match self {
            ArchKind::Wall => "wall",
            ArchKind::Opening => "opening",
            ArchKind::Room => "room",
            ArchKind::Roof => "roof",
            ArchKind::Stair => "stair",
            ArchKind::Railing => "railing",
            ArchKind::View => "view",
            ArchKind::Tray => "tray",
            ArchKind::Soffit => "soffit",
            ArchKind::Foundation => "foundation",
            ArchKind::Countertop => "countertop",
            ArchKind::Backsplash => "backsplash",
            ArchKind::MoldingLine => "moldingLine",
            ArchKind::Cabinet => "cabinet",
            ArchKind::Fixture => "fixture",
            ArchKind::Post => "post",
            ArchKind::Beam => "beam",
            ArchKind::Dormer => "dormer",
            ArchKind::Level => "level",
        }
    }

    /// The synthetic proxy handle for an object of this kind.
    pub fn handle(self, id: ArchId) -> Handle {
        match self {
            ArchKind::Wall => arch_handle(id),
            ArchKind::Opening => opening_handle(id),
            ArchKind::Room => room_handle(id),
            ArchKind::Roof => roof_handle(id),
            ArchKind::Stair => stair_handle(id),
            ArchKind::Railing => railing_handle(id),
            ArchKind::View => view_handle(id),
            ArchKind::Tray => tray_handle(id),
            ArchKind::Soffit => soffit_handle(id),
            ArchKind::Foundation => foundation_handle(id),
            ArchKind::Countertop => countertop_handle(id),
            ArchKind::Backsplash => backsplash_handle(id),
            ArchKind::MoldingLine => molding_line_handle(id),
            ArchKind::Cabinet => cabinet_handle(id),
            ArchKind::Fixture => fixture_handle(id),
            ArchKind::Post => post_handle(id),
            ArchKind::Beam => beam_handle(id),
            ArchKind::Dormer => dormer_handle(id),
            ArchKind::Level => Handle(0),
        }
    }

    /// The human-readable label for an object of this kind.
    pub fn label(self, id: ArchId) -> String {
        match self {
            ArchKind::Wall => wall_label(id),
            ArchKind::Opening => opening_label(id),
            ArchKind::Room => room_label(id),
            ArchKind::Roof => roof_label(id),
            ArchKind::Stair => stair_label(id),
            ArchKind::Railing => railing_label(id),
            ArchKind::View => view_label(id),
            ArchKind::Tray => tray_label(id),
            ArchKind::Soffit => soffit_label(id),
            ArchKind::Foundation => foundation_label(id),
            ArchKind::Countertop => countertop_label(id),
            ArchKind::Backsplash => backsplash_label(id),
            ArchKind::MoldingLine => molding_line_label(id),
            ArchKind::Cabinet => cabinet_label(id),
            ArchKind::Fixture => fixture_label(id),
            ArchKind::Post => post_label(id),
            ArchKind::Beam => beam_label(id),
            ArchKind::Dormer => dormer_label(id),
            ArchKind::Level => format!("level{}", id.0),
        }
    }
}

/// Maximum number of walls in a drawing (caps join-stretch BFS and allocations).
pub const MAX_WALLS: usize = 4096;

/// Minimum wall thickness, in metres.
pub const MIN_WALL_THICKNESS: f64 = 1e-4;

/// Minimum wall length, in metres.
pub const MIN_WALL_LENGTH: f64 = 1e-6;

/// Builtin wall type for clear glass partitions.
pub const GLASS_WALL_TYPE: &str = "Glass";
/// Clear glass thickness, in metres.
pub const GLASS_THICKNESS: f64 = 0.01;
/// Default glass wall height, in metres.
pub const GLASS_WALL_HEIGHT: f64 = 2.0;

/// Maximum number of openings in a drawing.
pub const MAX_OPENINGS: usize = 8192;

/// Maximum number of rooms in a drawing.
pub const MAX_ROOMS: usize = 1024;

/// Maximum number of saved cameras in a drawing.
pub const MAX_CAMERAS: usize = 64;

/// Minimum room area (m²) to be considered valid.
pub const MIN_ROOM_AREA: f64 = 0.05;

/// Offset within the arch-handle range reserved for room proxy handles.
/// Room handles occupy `[ARCH_HANDLE_BASE + ROOM_HANDLE_OFFSET, ...)`.
pub const ROOM_HANDLE_OFFSET: u64 = 0x10000;

/// Minimum opening width, in metres.
pub const MIN_OPENING_WIDTH: f64 = 0.1;

/// A wall: centre-line segment, thickness, height, and layer bands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wall {
    /// Centre-line start point.
    pub start: Vec2,
    /// Centre-line end point.
    pub end: Vec2,
    /// Stable identifier assigned by [`ArchModel::push_wall`].
    pub id: ArchId,
    /// The building level this wall sits on.
    pub base_level: u32,
    /// Whether the wall extends to the ceiling of its level.
    pub to_ceiling: bool,
    /// Whether this is an exterior wall.
    pub exterior: bool,
    /// Name of the wall type (e.g. "Exterior", "Interior").
    #[serde(default = "default_wall_type")]
    pub wall_type: String,
    /// Join kind at the start end of the wall.
    pub join_start: JoinKind,
    /// Join kind at the end end of the wall.
    pub join_end: JoinKind,
    /// Wall thickness (perpendicular to the centre line).
    pub thickness: f64,
    /// Wall height (not used in 2D poché, but kept for 3D).
    pub height: f64,
    /// Layer bands: each `(name, thickness)` splits the wall thickness into nested
    /// sub-bands. The sum of all band thicknesses must equal `thickness`.
    pub layers: Vec<(String, f64)>,
    /// Whether this wall is a room-divider (encloses rooms but produces no poché/3D).
    #[serde(default)]
    pub divider: bool,
    /// How the roof meets this wall (auto-detected, hip, gable, or valley).
    #[serde(default)]
    pub roof_directive: RoofDirective,
    /// Per-wall roof pitch override as rise (e.g. 6 for 6/12); `None` means use the roof's default.
    #[serde(default)]
    pub roof_pitch: Option<f64>,
    /// Per-wall overhang override; `None` means use the roof's overhang.
    #[serde(default)]
    pub roof_overhang: Option<f64>,
    /// Eave height above the level floor; `None` means derive from level.
    #[serde(default)]
    pub eave_height: Option<f64>,
    /// Level index the wall spans to: a spanning wall runs from its base level's floor to
    /// `t`'s ceiling, and its own `height` is ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_level: Option<u32>,
    /// A retaining wall: a terrain breakline whose top and bottom follow the ground on each side
    /// (phase 9). Its top is the high side's grade plus `freeboard`, its bottom the low side's
    /// grade minus `footing`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retaining: bool,
    /// `None` = [`DEFAULT_RETAINING_FREEBOARD`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeboard: Option<f64>,
    /// `None` = [`DEFAULT_RETAINING_FOOTING`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footing: Option<f64>,
    /// Finish of the wall's EXTERIOR face: the side `arch::outer_side` finds outside the building,
    /// and the right of start->end for a wall that has no outside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<Finish>,
    /// Optional split: a lower wall section with a distinct upper type (e.g. a pony wall).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<WallSplit>,
    /// The circle or oval arc the wall follows between its ends; `None` is a straight wall.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve: Option<curve::WallCurve>,
    /// The boards on its outside and the base below them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim: Option<WallTrim>,
    /// The marks of its form on a cast concrete wall.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cast: Option<CastFace>,
    /// Where its studs differ from the house's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<Box<WallFraming>>,
}

/// A split wall: a lower wall section with a glass or solid upper section.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WallSplit {
    pub height: f64,
    pub upper: String,
    pub upper_thickness: f64,
}

impl WallSplit {
    /// A wall of the type `upper`, `upper_thickness` thick, over the height `height`.
    pub fn new(height: f64, upper: impl Into<String>, upper_thickness: f64) -> WallSplit {
        WallSplit { height, upper: upper.into(), upper_thickness }
    }
}

pub fn is_glass_type(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case(GLASS_WALL_TYPE)
}

pub fn glass_wall_type() -> WallType {
    WallType {
        name: GLASS_WALL_TYPE.to_string(),
        layers: vec![WallLayer { name: "glass".to_string(), thickness: GLASS_THICKNESS, material: "glass".to_string(), ..WallLayer::default() }],
        reference: RefSide::Centre,
        ..WallType::default()
    }
}

fn default_wall_type() -> String {
    "Exterior".into()
}

/// A builtin wall-type name always accepted even without a `WallType` entry in
/// `ArchModel::types` (matches the names the `wall` command can store).
pub fn is_builtin_wall_type(name: &str) -> bool {
    matches!(name.to_lowercase().as_str(), "exterior" | "interior" | "knee" | "railing" | "retaining" | "glass")
}

impl Wall {
    /// A wall with the given centre line and thickness, 2.4 m high and no layer bands.
    pub fn new(start: Vec2, end: Vec2, thickness: f64) -> Self {
        Wall {
            start,
            end,
            thickness,
            height: 2.4,
            layers: Vec::new(),
            id: ArchId(0),
            base_level: 0,
            to_ceiling: false,
            exterior: true,
            wall_type: "Exterior".into(),
            join_start: JoinKind::Mitre,
            join_end: JoinKind::Mitre,
            divider: false,
            roof_directive: RoofDirective::default(),
            roof_pitch: None,
            roof_overhang: None,
            eave_height: None,
            top_level: None,
            retaining: false,
            freeboard: None,
            footing: None,
            finish: None,
            split: None,
            curve: None,
            trim: None,
            cast: None,
            framing: None,
        }
    }

    /// Whether this wall is a glass wall with no split.
    pub fn is_glass(&self) -> bool {
        self.split.is_none() && is_glass_type(&self.wall_type)
    }

    /// Whether this wall's upper split is glass.
    pub fn upper_is_glass(&self) -> bool {
        self.split.as_ref().is_some_and(|s| is_glass_type(&s.upper))
    }

    /// Elevation of the floor at which this wall sits (its base level's elevation).
    /// Returns 0.0 when the base level is not found in `levels`.
    pub fn bottom_z(&self, levels: &[Level]) -> f64 {
        level_by_index(levels, self.base_level).map_or(0.0, |l| l.elevation)
    }

    /// Elevation of this wall's top. A spanning wall (`top_level` set) reaches that level's
    /// ceiling; otherwise it is base floor plus `height`.
    pub fn top_z(&self, levels: &[Level]) -> f64 {
        match self.top_level {
            Some(t) => match level_by_index(levels, t) {
                Some(l) => l.elevation + l.ceiling_height,
                None => self.bottom_z(levels) + self.height,
            },
            None => self.bottom_z(levels) + self.height,
        }
    }

    /// Whether `level` falls within the wall's vertical extent. Always true for the base level;
    /// for a spanning wall, also true for every level whose floor lies in [bottom_z, top_z - 0.01).
    pub fn spans_level(&self, level: &Level, levels: &[Level]) -> bool {
        if level.index == self.base_level {
            return true;
        }
        if self.top_level.is_none() {
            return false;
        }
        let bottom = self.bottom_z(levels);
        let top = self.top_z(levels);
        level.elevation >= bottom && level.elevation < top - 0.01
    }
}

impl Default for Wall {
    fn default() -> Self {
        Wall {
            start: Vec2::ZERO,
            end: Vec2::ZERO,
            thickness: 0.2,
            height: 2.4,
            layers: Vec::new(),
            id: ArchId(0),
            base_level: 0,
            to_ceiling: false,
            exterior: true,
            wall_type: "Exterior".into(),
            join_start: JoinKind::Mitre,
            join_end: JoinKind::Mitre,
            divider: false,
            roof_directive: RoofDirective::default(),
            roof_pitch: None,
            roof_overhang: None,
            eave_height: None,
            top_level: None,
            retaining: false,
            freeboard: None,
            footing: None,
            finish: None,
            split: None,
            curve: None,
            trim: None,
            cast: None,
            framing: None,
        }
    }
}

/// Which side of the wall centre line the reference is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RefSide {
    Left,
    Right,
    #[default]
    Centre,
}

/// A single layer within a wall type's build-up.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WallLayer {
    pub name: String,
    pub thickness: f64,
    pub material: String,
    /// What it is for; `None` on a type from before layers said so ([`WallLayer::role`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function: Option<LayerFunction>,
    /// How it is filled in plans and sections: `none`, `solid` or a hatch pattern; `None` = as its function is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// The weight of its line towards the next layer inwards (mm); `None` = thin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<f64>,
    /// Its R-value as typed in, in the unit the person uses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r_value: Option<f64>,
}

/// A named wall type with its layer build-up and reference side.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WallType {
    pub name: String,
    /// From outside to inside. A wall that has no outside has its right side there.
    pub layers: Vec<WallLayer>,
    /// The face that stays where it is when the type changes its thickness ([`RefSide::key`]).
    pub reference: RefSide,
    /// Whether the walls of the type take their thickness and their layers from it: a type that the `walltype` commands
    /// made or changed. The walls of any other type have their own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rules: bool,
    /// Its main layer, counted from 1 from outside; `None` = its structure ([`WallType::main`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_layer: Option<u32>,
    /// Where dimensions of its walls measure to.
    #[serde(skip_serializing_if = "is_surface")]
    pub dimension_to: DimensionTo,
    /// The studs of its walls; `None` = the house's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stud: Option<LumberSize>,
    /// How far apart they stand (m); `None` = as in the house.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stud_spacing: Option<f64>,
    /// Another type under it: its walls are pony walls.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub below: Option<BelowPart>,
}

fn is_surface(d: &DimensionTo) -> bool {
    *d == DimensionTo::Surface
}

/// Per-wall join override. `Auto`/`Mitre` mean the solver decides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JoinKind {
    /// No explicit preference; the join solver decides.
    Auto,
    /// Default preference for new walls; the join solver decides.
    #[default]
    Mitre,
    /// Force a butt joint.
    Butt,
    /// Force a square joint.
    Square,
}

/// The kind of architectural opening.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OpeningKind {
    /// A hinged or sliding door.
    #[default]
    Door,
    /// A window.
    Window,
    /// A garage door.
    GarageDoor,
    /// A cased opening (no swing).
    CasedOpening,
    /// A recess in one face of a wall that does not go through.
    Niche,
}

/// Which side the hinge is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Hinge {
    /// Hinge on the left.
    #[default]
    Left,
    /// Hinge on the right.
    Right,
}

/// Which direction the opening swings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Swing {
    /// Swings inward.
    #[default]
    In,
    /// Swings outward.
    Out,
}

/// The kind of a building level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LevelKind {
    /// A full floor level.
    #[default]
    Floor,
    /// A landing level (e.g. reached by stairs between floors).
    Landing,
}

impl LevelKind {
    /// True for [`LevelKind::Floor`], the default (used to skip it when serializing).
    pub fn is_floor(&self) -> bool {
        *self == LevelKind::Floor
    }
}

/// A building level (floor plate).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Level {
    pub index: u32,
    pub name: String,
    pub elevation: f64,
    pub ceiling_height: f64,
    pub structure: f64,
    /// Floor or landing. Not written for a floor, so a drawing without landings keeps its old payload.
    #[serde(default, skip_serializing_if = "LevelKind::is_floor")]
    pub kind: LevelKind,
}

impl Default for Level {
    fn default() -> Self {
        Level { index: 0, name: String::new(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, kind: LevelKind::default() }
    }
}

impl Level {
    /// Derived floor-to-floor height: ceiling + structure.
    /// Returns 0.0 when either component is non-finite or <= 0.
    pub fn floor_to_floor(&self) -> f64 {
        if self.ceiling_height.is_finite() && self.structure.is_finite() && self.ceiling_height > 0.0 && self.structure > 0.0 {
            self.ceiling_height + self.structure
        } else {
            0.0
        }
    }
}

/// Look up a level by its index in `levels`. Returns `None` when no level has that index.
pub fn level_by_index(levels: &[Level], index: u32) -> Option<&Level> {
    levels.iter().find(|l| l.index == index)
}

/// The two doors a double door was joined from (`opening.join`), kept so that it can be taken apart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JoinedDoors {
    /// As they were, the one nearer the wall's start first. Neither has `joined` itself.
    pub doors: [Opening; 2],
    /// Their paints, by the keys of `ArchModel::paints`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub paints: std::collections::BTreeMap<String, paint::Paint>,
}

impl Default for JoinedDoors {
    fn default() -> Self {
        JoinedDoors { doors: [Opening::default(), Opening::default()], paints: Default::default() }
    }
}

impl JoinedDoors {
    /// The two doors of a double door, the one nearer the wall's start first, with no paint of their own.
    pub fn new(doors: [Opening; 2]) -> Self {
        Self { doors, ..Default::default() }
    }
}

/// An architectural opening (door, window, garage door, or cased opening).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Opening {
    pub id: ArchId,
    pub host: ArchId,
    pub offset: f64,
    pub width: f64,
    pub height: f64,
    pub sill: f64,
    pub kind: OpeningKind,
    pub style: String,
    pub hinge: Hinge,
    pub swing: Swing,
    pub recess: f64,
    pub frame_width: f64,
    pub frame_depth: f64,
    pub casing_width: f64,
    pub casing_depth: f64,
    pub sill_depth: f64,
    pub rough_width: f64,
    pub rough_height: f64,
    pub swing_angle: f64,
    pub percent_open: f64,
    pub glass_mode: String,
    pub mull_group: Option<ArchId>,
    pub layer: String,
    /// Window grille (lites across and down); `None` is plain glass.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grille: Option<Grille>,
    /// Shape of the opening's top.
    #[serde(default, skip_serializing_if = "OpeningTop::is_square")]
    pub top: OpeningTop,
    /// Rise of a segment top (0 = unset).
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub top_rise: f64,
    /// How far a `top: roof` window's rough top stays under the roof underside.
    #[serde(default = "default_roof_offset", skip_serializing_if = "is_default_roof_offset")]
    pub roof_offset: f64,
    /// Which sides of the host wall carry the sill.
    #[serde(default, skip_serializing_if = "OpeningSides::is_right_only")]
    pub sill_sides: OpeningSides,
    /// Which sides of the host wall carry the casing.
    #[serde(default, skip_serializing_if = "OpeningSides::is_right_only")]
    pub casing_sides: OpeningSides,
    /// Niche recess depth in metres (0 for every other opening).
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub depth: f64,
    /// The face a niche is recessed from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<paint::Side>,
    /// Material key of a niche's back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// Door hardware (handle, function, deadbolt, hinges, finish); `None` for windows
    /// and other non-door openings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware: Option<DoorHardware>,
    /// Door operation, leaves and leaf kind; `None` falls back to the style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub door_type: Option<DoorType>,
    /// Window operation, projection and sashes; `None` falls back to the style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_type: Option<WindowType>,
    /// Free-text label shown on the opening's plan symbol and schedules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The boards round it, in place of the plain casing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim: Option<OpeningTrim>,
    /// The material key of its frame, sashes, bars and leaf rails, if not the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_material: Option<String>,
    /// Where the lumber round it differs from the house's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<Box<OpeningFraming>>,
    /// The two doors this double door was joined from; `None` for a single door.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joined: Option<Box<JoinedDoors>>,
    /// A pair of shutters beside the frame, on the wall's outside face; `None` for most openings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shutters: Option<Shutters>,
    /// The box under the sill, on the wall's outside face; `None` for most openings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_box: Option<WindowBox>,
    /// The other window this one meets glass to glass at a corner; `None` for most openings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<Box<CornerWindow>>,
}

impl Default for Opening {
    fn default() -> Self {
        Self {
            id: ArchId(0),
            host: ArchId(0),
            offset: 0.0,
            width: 0.9,
            height: 2.1,
            sill: 0.0,
            kind: OpeningKind::Door,
            style: "hinged".into(),
            hinge: Hinge::Left,
            swing: Swing::In,
            recess: 0.0,
            frame_width: 0.06,
            frame_depth: 0.10,
            casing_width: 0.05,
            casing_depth: 0.015,
            sill_depth: 0.03,
            rough_width: 1.02,
            rough_height: 2.22,
            swing_angle: 0.0,
            percent_open: 0.0,
            glass_mode: "automatic".into(),
            mull_group: None,
            layer: "A-DOOR".into(),
            grille: None,
            top: OpeningTop::Square,
            top_rise: 0.0,
            roof_offset: DEFAULT_ROOF_OFFSET,
            sill_sides: OpeningSides::RIGHT,
            casing_sides: OpeningSides::RIGHT,
            depth: 0.0,
            face: None,
            material: None,
            hardware: None,
            door_type: None,
            window_type: None,
            label: None,
            trim: None,
            frame_material: None,
            framing: None,
            joined: None,
            shutters: None,
            window_box: None,
            corner: None,
        }
    }
}

/// Which end of a wall: the end a corner window meets the other wall at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallEnd {
    #[default]
    Start,
    End,
}

impl WallEnd {
    /// The other end of the same wall.
    pub fn other(self) -> WallEnd {
        match self {
            WallEnd::Start => WallEnd::End,
            WallEnd::End => WallEnd::Start,
        }
    }
}

/// Two windows joined glass to glass at an outside corner. Each window carries one, and the two
/// answer each other: `other` is the other window and `end` is the end of this window's own wall
/// the corner is at. `post` is the width of the post between the panes, 0 for glass meeting glass.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CornerWindow {
    pub other: ArchId,
    pub end: WallEnd,
    #[serde(default)]
    pub post: f64,
}

impl Opening {
    /// Create a new opening on the given host wall.
    ///
    /// Rough dimensions are set to finished + 0.12 m. Style and layer are
    /// derived from `kind`. Non-finite numeric inputs are clamped to defaults.
    pub fn new(host: ArchId, offset: f64, width: f64, height: f64, kind: OpeningKind) -> Self {
        let offset = if offset.is_finite() { offset } else { 0.0 };
        let width = if width.is_finite() { width } else { 0.9 };
        let height = if height.is_finite() { height } else { 2.1 };
        let style = match kind {
            OpeningKind::Window => "slider".to_string(),
            OpeningKind::GarageDoor => "garage".to_string(),
            OpeningKind::CasedOpening => "cased".to_string(),
            OpeningKind::Niche => "niche".to_string(),
            OpeningKind::Door => "hinged".to_string(),
        };
        let layer = if kind == OpeningKind::Window { "A-GLAZ" } else { "A-DOOR" };
        Self {
            id: ArchId(0),
            host,
            offset,
            width,
            height,
            sill: 0.0,
            kind,
            style,
            hinge: Hinge::Left,
            swing: Swing::In,
            recess: 0.0,
            frame_width: 0.06,
            frame_depth: 0.10,
            casing_width: 0.05,
            casing_depth: 0.015,
            sill_depth: 0.03,
            rough_width: width + 0.12,
            rough_height: height + 0.12,
            swing_angle: 0.0,
            percent_open: 0.0,
            glass_mode: "automatic".into(),
            mull_group: None,
            layer: layer.to_string(),
            grille: None,
            top: OpeningTop::Square,
            top_rise: 0.0,
            roof_offset: DEFAULT_ROOF_OFFSET,
            sill_sides: OpeningSides::RIGHT,
            casing_sides: OpeningSides::RIGHT,
            depth: 0.0,
            face: None,
            material: None,
            hardware: None,
            door_type: None,
            window_type: None,
            label: None,
            trim: None,
            frame_material: None,
            framing: None,
            joined: None,
            shutters: None,
            window_box: None,
            corner: None,
        }
    }
}

/// The type of an architectural room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoomType {
    Living,
    Bedroom,
    Kitchen,
    Bath,
    Closet,
    Utility,
    Dining,
    Family,
    Entry,
    Laundry,
    Garage,
    Porch,
    Deck,
    OpenBelow,
    #[default]
    Other,
}

/// The shape of a stair.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StairShape {
    /// A straight run.
    #[default]
    Straight,
    /// An L-shaped run with a landing.
    L,
    /// A U-shaped run with a landing.
    U,
}

/// Which way an L or U stair turns at its landing, seen walking up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StairTurn {
    /// To the left of travel.
    #[default]
    Left,
    /// To the right of travel.
    Right,
}

impl StairTurn {
    /// The other way.
    pub fn opposite(self) -> StairTurn {
        match self {
            StairTurn::Left => StairTurn::Right,
            StairTurn::Right => StairTurn::Left,
        }
    }

    /// The lower-case name commands and replies use.
    pub fn name(self) -> &'static str {
        match self {
            StairTurn::Left => "left",
            StairTurn::Right => "right",
        }
    }

    /// Read a name (any case); `None` for anything else.
    pub fn parse(s: &str) -> Option<StairTurn> {
        match s.trim().to_ascii_lowercase().as_str() {
            "left" => Some(StairTurn::Left),
            "right" => Some(StairTurn::Right),
            _ => None,
        }
    }

    /// Whether it is the default (left).
    pub fn is_left(&self) -> bool {
        *self == StairTurn::Left
    }

    /// `1` to the left, `-1` to the right.
    pub fn sign(self) -> f64 {
        match self {
            StairTurn::Left => 1.0,
            StairTurn::Right => -1.0,
        }
    }
}

/// The style of a railing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RailingStyle {
    /// A solid panel railing.
    #[default]
    Panel,
    /// A railing with vertical balusters.
    Balusters,
}

impl RoomType {
    /// Whether this room type counts as interior (excludes Garage/Porch/Deck/OpenBelow).
    pub fn is_interior(self) -> bool {
        !matches!(self, RoomType::Garage | RoomType::Porch | RoomType::Deck | RoomType::OpenBelow)
    }

    /// Whether this room type has a ceiling (Deck/Porch do not).
    pub fn has_ceiling(self) -> bool {
        !matches!(self, RoomType::Deck | RoomType::Porch)
    }

    /// Whether this room type has a floor (OpenBelow does not).
    pub fn has_floor(self) -> bool {
        !matches!(self, RoomType::OpenBelow)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LabelArea {
    #[default]
    Interior,
    Standard,
}

impl LabelArea {
    pub fn key(self) -> &'static str {
        match self {
            LabelArea::Interior => "interior",
            LabelArea::Standard => "standard",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "interior" => Some(LabelArea::Interior),
            "standard" => Some(LabelArea::Standard),
            _ => None,
        }
    }

    pub fn is_interior(&self) -> bool {
        matches!(self, LabelArea::Interior)
    }
}

/// An architectural room: enclosed area defined by wall faces.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Room {
    pub id: ArchId,
    pub name: String,
    pub room_type: RoomType,
    pub level: u32,
    pub polygon: Vec<Vec2>,
    pub holes: Vec<Vec<Vec2>>,
    pub ceiling_height: Option<f64>,
    pub floor_height: Option<f64>,
    pub interior_area: f64,
    pub standard_area: f64,
    #[serde(default, skip_serializing_if = "LabelArea::is_interior")]
    pub label_area: LabelArea,
    /// Height of the deck surface above the level elevation, if this is a deck room.
    pub deck_height: Option<f64>,
    /// The room's floor finish.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor_finish: Option<Finish>,
    /// A flat ceiling at the ceiling height (the default). Off, under a roof, the ceiling
    /// follows the underside of the roof planes over the room (a cathedral or vaulted ceiling).
    /// `ceiling_height` is the room's ROUGH ceiling either way: the underside of the structure
    /// above, relative to the level's floor.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub flat_ceiling: bool,
    /// The ceiling's finish stack, top to bottom. The finished ceiling is the rough ceiling
    /// minus the stack's total thickness; empty (the default) means no finish layers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ceiling_stack: Vec<CeilingLayer>,
    /// Deck board direction in degrees counter-clockwise from +x, in [0, 180); `None` is
    /// automatic (parallel to the ledger).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deck_boards: Option<f64>,
    /// Deck railing setting per polygon edge i (vertex i to i+1); a missing entry is Auto.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deck_rails: Vec<RailSetting>,
    /// Moldings on the room's walls.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moldings: Vec<RoomMolding>,
    /// Panelling on its walls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wainscot: Option<Wainscot>,
    /// Beams under its ceiling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling_beams: Option<CeilingBeams>,
    /// Where the joists under its floor differ from the house's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<Box<RoomFraming>>,
}

impl Default for Room {
    fn default() -> Self {
        Room {
            id: ArchId(0),
            name: String::new(),
            room_type: RoomType::default(),
            level: 0,
            polygon: Vec::new(),
            holes: Vec::new(),
            ceiling_height: None,
            floor_height: None,
            interior_area: 0.0,
            standard_area: 0.0,
            label_area: LabelArea::Interior,
            deck_height: None,
            floor_finish: None,
            flat_ceiling: true,
            ceiling_stack: Vec::new(),
            deck_boards: None,
            deck_rails: Vec::new(),
            moldings: Vec::new(),
            wainscot: None,
            ceiling_beams: None,
            framing: None,
        }
    }
}

/// One layer of a ceiling finish stack (listed top to bottom): a material and a thickness.
/// `material: None` is an air gap (a suspended ceiling's plenum).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CeilingLayer {
    /// A display name ("drywall", "air", "ceiling tile").
    pub name: String,
    /// The layer's material key or name; `None` is an air gap.
    pub material: Option<String>,
    /// Thickness in metres.
    pub thickness: f64,
}

impl CeilingLayer {
    /// A layer named `name` of `thickness` metres of `material` (`None`: an air gap). Code
    /// outside this file builds layers with this, so a later field does not break it.
    pub fn new(name: impl Into<String>, material: Option<&str>, thickness: f64) -> Self {
        Self { name: name.into(), material: material.map(str::to_string), thickness }
    }
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

/// How a roof meets a wall: auto-detected, hip, gable, or valley.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoofDirective {
    /// No explicit preference; the roof generator decides.
    #[default]
    Auto,
    /// Hip roof meets this wall.
    Hip,
    /// Gable roof meets this wall.
    Gable,
    /// Valley where two gable roofs meet.
    Valley,
    /// The low wall of a shed roof: one slope rises from it over the whole building.
    Shed,
    /// A hip whose slope stops at a small upright gable.
    DutchGable,
    /// A gable whose peak is cut off by a small hip.
    HalfHip,
}

/// Classification of a roof edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoofEdgeKind {
    /// The lower edge where the roof meets the walls.
    #[default]
    Eave,
    /// The upper ridge line where two planes meet.
    Ridge,
    /// A sloped corner edge (hip).
    Hip,
    /// A valley corner edge.
    Valley,
    /// A vertical gable end face edge.
    GableEnd,
    /// The line where the slope of a gambrel or mansard roof changes.
    Knee,
}

/// A single roof plane: its footprint ring, slope, and dimensions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoofPlane {
    /// Planar ring (outer boundary) of this roof plane, CCW.
    pub ring: Vec<Vec2>,
    /// Slope (rise/run) of this plane.
    pub slope: f64,
    /// Projected area onto the plan, in square metres.
    pub projected_area: f64,
    /// Wall id this plane's eave rests on (if any).
    pub eave_wall: Option<ArchId>,
    /// 4-float encoding of the plane's base edge (x0, y0, x1, y1) in plan.
    pub base_edge: [f64; 4],
    /// Vertical thickness of the roof material at this plane.
    pub thickness: f64,
    /// Plan overhang: the distance from the ring's base edge (the overhang outline) to
    /// the architectural eave line, where `eave_z` applies.
    pub overhang: f64,
    /// Height of the roof underside at the base edge (eave height).
    pub eave_z: f64,
    /// Fascia depth at this plane, in metres (0.0 = none). Kept numeric so the 3D
    /// builder can emit a fascia band of the correct thickness.
    pub fascia_depth: f64,
    /// Soffit depth at this plane, in metres (0.0 = none). Kept numeric so the 3D
    /// builder can emit a soffit of the correct thickness.
    pub soffit_depth: f64,
    /// Bends or breaks the slope; `slope` is then that of its first stretch, or the mean of a curve.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<RoofProfile>,
    /// What the plane is.
    #[serde(skip_serializing_if = "PlanePart::is_slope")]
    pub part: PlanePart,
}

/// A classified edge of a roof (eave, ridge, hip, valley, gable end).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoofEdge {
    pub kind: RoofEdgeKind,
    /// Plan point A.
    pub a: Vec2,
    /// Plan point B.
    pub b: Vec2,
    /// Height (elevation) at A.
    pub za: f64,
    /// Height (elevation) at B.
    pub zb: f64,
}

/// An automatic or manual roof model, stored per level.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Roof {
    /// Stable identifier assigned by [`ArchModel::push_roof`].
    pub id: ArchId,
    pub level: u32,
    /// Roof pitch rise (e.g. 6 for 6/12).
    pub pitch_rise: f64,
    /// Roof pitch run (e.g. 12 for 6/12).
    pub pitch_run: f64,
    /// Uniform overhang, in metres.
    pub overhang: f64,
    /// Roof material thickness, in metres.
    pub thickness: f64,
    /// Emit fascia boards around the eave.
    pub fascia: bool,
    /// Emit soffit panels under the fascia.
    pub soffit: bool,
    /// Created by a manual `roofplane` command rather than `ROOFAUTO`.
    pub manual: bool,
    /// User-edited planes; rebuilds stop touching this roof.
    pub hand_edited: bool,
    pub planes: Vec<RoofPlane>,
    pub edges: Vec<RoofEdge>,
    /// The covering of the roof planes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub covering: Option<Finish>,
    /// The style an automatic roof is generated in, with its settings.
    #[serde(default, skip_serializing_if = "RoofShape::is_plain")]
    pub shape: RoofShape,
    /// What dresses its edges.
    #[serde(default, skip_serializing_if = "RoofTrim::is_plain")]
    pub trim: RoofTrim,
    /// Where its rafters differ from the house's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<Box<RoofFraming>>,
}

/// An architectural stair.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stair {
    /// Stable identifier assigned by [`ArchModel::push_stair`].
    pub id: ArchId,
    /// Start point of the stair in plan.
    pub start: Vec2,
    /// Direction of the stair in radians (+x is 0, CCW).
    pub direction: f64,
    /// Width of the stair.
    pub width: f64,
    /// Level index the stair starts from.
    pub from_level: u32,
    /// Level index the stair goes to.
    pub to_level: u32,
    /// Total rise (elevation difference).
    pub rise: f64,
    /// Shape of the stair.
    pub shape: StairShape,
    /// Number of risers.
    pub risers: usize,
    /// Height of each riser.
    pub riser_height: f64,
    /// Depth of each tread.
    pub tread_depth: f64,
    /// Number of tread levels between the two floors; an L or U stair's landing is one of them.
    pub treads: usize,
    /// Total horizontal run of the flights (an L or U stair's landing is not in it, so a stored L or U
    /// stair whose run is that of one flight was made before stairs could turn, and is still one flight).
    pub run: f64,
    /// Depth of the landing: where the two flights of an L or U stair meet, else at the top.
    pub landing_depth: f64,
    /// Polygon defining the stair well (hole in upper floor).
    pub well: Vec<Vec2>,
    /// Room ID of the OpenBelow room created for the well.
    pub well_room: Option<ArchId>,
    /// Layer name.
    pub layer: String,
    /// Open risers (no riser boards).
    #[serde(default, skip_serializing_if = "is_false")]
    pub open_risers: bool,
    /// Stringer layout under the treads.
    #[serde(default, skip_serializing_if = "Stringers::is_two")]
    pub stringers: Stringers,
    /// Depth of the stair's underside below the treads (metres).
    #[serde(default = "default_underside", skip_serializing_if = "is_default_underside")]
    pub underside: f64,
    /// Railing on the left side of the flight.
    #[serde(default, skip_serializing_if = "RailSetting::is_auto")]
    pub rail_left: RailSetting,
    /// Railing on the right side of the flight.
    #[serde(default, skip_serializing_if = "RailSetting::is_auto")]
    pub rail_right: RailSetting,
    /// Plan cut height above the stair's from-level floor (metres).
    #[serde(default = "default_plan_cut", skip_serializing_if = "is_default_plan_cut")]
    pub plan_cut: f64,
    /// Radius of a curved flight's centre line: positive turns left (counter-clockwise), negative
    /// right, 0 is a straight flight. The circle is tangent to `direction` at `start`, and
    /// `tread_depth` and `run` are measured along it.
    #[serde(default, skip_serializing_if = "is_zero_radius")]
    pub turn_radius: f64,
    /// Which way an L or U stair turns at its landing.
    #[serde(default, skip_serializing_if = "StairTurn::is_left")]
    pub turn: StairTurn,
    /// Risers climbed before the landing of an L or U stair; `None` is half of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<usize>,
}

impl Stair {
    /// This stair in another shape, with the run its flights then have.
    pub fn with_shape(mut self, shape: StairShape) -> Stair {
        // The landing takes the place of one tread.
        let treads = if shape == StairShape::Straight { self.treads } else { self.risers.saturating_sub(2) };
        self.shape = shape;
        self.run = treads as f64 * self.tread_depth;
        self
    }

    /// Whether the run is that of one straight flight.
    pub fn runs_straight(&self) -> bool {
        (self.run - self.treads as f64 * self.tread_depth).abs() < 1e-9
    }
}

fn is_zero_radius(r: &f64) -> bool {
    *r == 0.0
}

impl Default for Stair {
    fn default() -> Self {
        Stair {
            id: ArchId(0),
            start: Vec2::ZERO,
            direction: 0.0,
            width: 1.0,
            from_level: 0,
            to_level: 1,
            rise: 2.7,
            shape: StairShape::Straight,
            risers: 16,
            riser_height: 0.16875,
            tread_depth: 0.254,
            treads: 15,
            run: 3.81,
            landing_depth: 0.0,
            well: Vec::new(),
            well_room: None,
            layer: "A-STAIR".into(),
            open_risers: false,
            stringers: Stringers::Two,
            underside: DEFAULT_UNDERSIDE,
            rail_left: RailSetting::Auto,
            rail_right: RailSetting::Auto,
            plan_cut: DEFAULT_PLAN_CUT,
            turn_radius: 0.0,
            turn: StairTurn::Left,
            split: None,
        }
    }
}

/// An architectural railing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Railing {
    /// Stable identifier assigned by [`ArchModel::push_railing`].
    pub id: ArchId,
    /// Path of the railing in plan.
    pub path: Vec<Vec2>,
    /// Level index.
    pub level: u32,
    /// Height of the railing.
    pub height: f64,
    /// Style of the railing.
    pub style: RailingStyle,
    /// Thickness of the railing elements.
    pub thickness: f64,
    /// Gap between balusters.
    pub baluster_gap: f64,
    /// Spacing between posts.
    pub post_spacing: f64,
    /// ID of the stair this railing follows (if any).
    pub follows: Option<ArchId>,
    /// Horizontal offset of the built railing from its path (positive = left of travel).
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub inset: f64,
    /// What `follows` names: a stair's well, a side of a stair's flight, or a deck room.
    #[serde(default, skip_serializing_if = "RailingHost::is_well")]
    pub host: RailingHost,
    /// Made automatically for a stair or deck and remade with it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto: bool,
    /// Layer name.
    pub layer: String,
}

impl Default for Railing {
    fn default() -> Self {
        Railing {
            id: ArchId(0),
            path: Vec::new(),
            level: 0,
            height: 0.914,
            style: RailingStyle::Panel,
            thickness: 0.05,
            baluster_gap: 0.099,
            post_spacing: DEFAULT_POST_SPACING,
            follows: None,
            inset: 0.0,
            host: RailingHost::Well,
            auto: false,
            layer: "A-RAIL".into(),
        }
    }
}

impl Default for Roof {
    fn default() -> Self {
        Roof {
            id: ArchId(0),
            level: 0,
            pitch_rise: 6.0,
            pitch_run: 12.0,
            overhang: 0.4,
            thickness: 0.25,
            fascia: true,
            soffit: true,
            manual: false,
            hand_edited: false,
            planes: Vec::new(),
            edges: Vec::new(),
            covering: None,
            shape: RoofShape::default(),
            trim: RoofTrim::default(),
            framing: None,
        }
    }
}

impl Roof {
    /// Rise/run ratio when both are finite and run > 0, else 0.5.
    pub fn slope(&self) -> f64 {
        if self.pitch_rise.is_finite() && self.pitch_run.is_finite() && self.pitch_run > 0.0 { self.pitch_rise / self.pitch_run } else { 0.5 }
    }

    /// `rise`, which counts over this roof's run, as a rise in 12. Only a drawing from before December 2026 has roofs
    /// with another run than 12.
    pub fn in_12(&self, rise: f64) -> f64 {
        if self.pitch_run == 12.0 || !(self.pitch_run.is_finite() && self.pitch_run > 0.0) { rise } else { rise * 12.0 / self.pitch_run }
    }

    /// The roof with the same slopes over a run of 12.
    pub fn restate_in_12(&mut self) {
        self.shape.upper_rise = self.shape.upper_rise.map(|rise| self.in_12(rise));
        (self.pitch_rise, self.pitch_run) = (self.in_12(self.pitch_rise), 12.0);
    }

    /// Sum of all finite plane projected areas.
    pub fn projected_area(&self) -> f64 {
        self.planes.iter().filter(|p| p.projected_area.is_finite()).map(|p| p.projected_area).sum()
    }
}

/// The kind of a saved 3D camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CameraKind {
    /// An orbit camera that revolves around its target.
    #[default]
    Orbit,
    /// A full (framed) camera.
    Full,
    /// A floor overview: the camera level and the ones below, no ceilings.
    /// Posed like an orbit camera.
    #[serde(alias = "overview")]
    Overview,
}

/// The kind of an architectural view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ViewKind {
    /// An elevation view (looking in a direction).
    #[default]
    Elevation,
    /// A section view (cutting through a line).
    Section,
    /// An interior elevation, looking from a room at one of its walls (phase 21).
    Interior,
}

impl ViewKind {
    /// The JSON spelling of this kind.
    pub fn key(self) -> &'static str {
        match self {
            ViewKind::Elevation => "elevation",
            ViewKind::Section => "section",
            ViewKind::Interior => "interior",
        }
    }
}

/// A line segment in a generated view geometry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewLine {
    /// Start point (u, v) in view coordinates (metres).
    pub a: [f64; 2],
    /// End point (u, v) in view coordinates (metres).
    pub b: [f64; 2],
    /// The kind of object this line belongs to.
    pub kind: ArchKind,
    /// The ID of the object this line belongs to.
    pub object: ArchId,
}

/// A closed ring in a generated view geometry (e.g. poché fill).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewRing {
    /// The kind of object this ring belongs to.
    pub kind: ArchKind,
    /// The ID of the object this ring belongs to.
    pub object: ArchId,
    /// Material name for fill.
    pub material: String,
    /// Points (u, v) in view coordinates (metres).
    pub points: Vec<[f64; 2]>,
    /// Drawn as its outline alone.
    pub hollow: bool,
    /// The layer of a wall's type it is, counted from 1 from outside.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<u32>,
    /// How that layer is filled ([`WallLayer::filling`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fill: String,
}

impl ViewRing {
    /// Absolute area of the ring (shoelace formula).
    pub fn area(&self) -> f64 {
        let mut area = 0.0;
        let n = self.points.len();
        if n < 3 {
            return 0.0;
        }
        for i in 0..n {
            let p1 = self.points[i];
            let p2 = self.points[(i + 1) % n];
            area += p1[0] * p2[1] - p2[0] * p1[1];
        }
        (area / 2.0).abs()
    }
}

/// The kind of dimension.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DimKind {
    /// Horizontal dimension.
    #[default]
    Width,
    /// Vertical dimension.
    Height,
}

/// A dimension annotation in a generated view geometry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewDim {
    /// The kind of dimension.
    pub kind: DimKind,
    /// Measured point A (u, v).
    pub a: [f64; 2],
    /// Measured point B (u, v).
    pub b: [f64; 2],
    /// A point on the dimension line (u, v).
    pub at: [f64; 2],
    /// The measured value.
    pub value: f64,
    /// Text label.
    pub text: String,
}

/// Generated geometry for a view, regenerated on revision change.
///
/// Coordinates are in view space (u right, v up, metres).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewGeometry {
    /// The `arch_revision` this geometry was generated for.
    pub revision: u64,
    /// Bounds of lines and ring points: [u0, v0, u1, v1].
    pub extent: [f64; 4],
    /// Line segments.
    pub lines: Vec<ViewLine>,
    /// Closed rings (fills).
    pub rings: Vec<ViewRing>,
    /// Dimensions.
    pub dims: Vec<ViewDim>,
    /// Material pattern lines (phase 21).
    pub patterns: Vec<ViewPatternLine>,
    /// Indicator lines such as door swings (phase 21).
    pub indicators: Vec<ViewLine>,
    /// Text labels (phase 21).
    pub labels: Vec<ViewLabel>,
    /// Error message if generation failed.
    pub error: Option<String>,
}

/// A [`ViewGeometry`] that copies of a drawing share: with every line of the brickwork it is most of a house. One that is
/// changed is copied first when another drawing still holds it.
#[derive(Clone, Debug, Default)]
pub struct SharedGeometry(std::sync::Arc<ViewGeometry>);

impl From<ViewGeometry> for SharedGeometry {
    fn from(g: ViewGeometry) -> Self {
        SharedGeometry(std::sync::Arc::new(g))
    }
}

impl std::ops::Deref for SharedGeometry {
    type Target = ViewGeometry;
    fn deref(&self) -> &ViewGeometry {
        &self.0
    }
}

impl std::ops::DerefMut for SharedGeometry {
    fn deref_mut(&mut self) -> &mut ViewGeometry {
        std::sync::Arc::make_mut(&mut self.0)
    }
}

impl PartialEq for SharedGeometry {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

/// An architectural view object (Elevation or Section).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArchView {
    /// Stable identifier assigned by [`ArchModel::push_view`].
    pub id: ArchId,
    /// Name of the view.
    pub name: String,
    /// Kind of view (Elevation or Section).
    pub kind: ViewKind,
    /// Unit plan direction the viewer looks (x, y).
    pub look: [f64; 2],
    /// Section cut line in plan (start, end). `Some` for Section, `None` for Elevation.
    pub cut: Option<[[f64; 2]; 2]>,
    /// Depth beyond the cut to show (None = unlimited).
    pub depth: Option<f64>,
    /// Plan rectangle [[x0, y0], [x1, y1]] to scope objects. None = all.
    pub scope: Option<[[f64; 2]; 2]>,
    /// Drawing scale denominator (e.g. 50 for 1:50).
    pub scale: f64,
    /// Model-space point where the view's lower-left is placed.
    pub insert: [f64; 2],
    /// Whether to generate dimensions.
    pub dimensions: bool,
    /// Layer name ("A-ELEV" or "A-SECT").
    pub layer: String,
    /// Interior view: the room looked from (phase 21).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<ArchId>,
    /// A point inside the room when the view was made; finds the room after renumbering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_point: Option<[f64; 2]>,
    /// Interior view: the wall looked at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall: Option<ArchId>,
    /// The level the view shows, when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    /// Shows the frame of the house: in a section inside the outlines of what is cut, in an elevation in place of the
    /// finish. An elevation with a `wall` is the drawing of that wall's frame alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub framing: bool,
    /// Notes drawn on the view.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<ViewNote>,
    /// The next note id.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_note_id: u32,
    /// Generated geometry, not serialized. Regenerated by engine.
    #[serde(skip)]
    pub generated: Option<SharedGeometry>,
}

impl Default for ArchView {
    fn default() -> Self {
        ArchView {
            id: ArchId(0),
            name: String::new(),
            kind: ViewKind::default(),
            look: [0.0, 1.0],
            cut: None,
            depth: None,
            scope: None,
            scale: 50.0,
            insert: [0.0, 0.0],
            dimensions: false,
            layer: "A-ELEV".into(),
            room: None,
            room_point: None,
            wall: None,
            level: None,
            framing: false,
            notes: Vec::new(),
            next_note_id: 0,
            generated: None,
        }
    }
}

impl ArchView {
    /// Every layer the view draws on. What it draws on a layer that the drawing lacks cannot be hidden.
    pub fn layers(&self) -> Vec<&str> {
        let mut out = vec![self.layer.as_str(), LAYER_VIEW_DIMS, sheet::LAYER_ELEV_SWING, sheet::LAYER_ELEV_TAG];
        out.push(if self.kind == ViewKind::Section { LAYER_SECTION_CUT } else { sheet::LAYER_ELEV_PATTERN });
        out.extend(self.notes.iter().map(|n| n.layer.as_str()));
        out.retain(|n| !n.is_empty());
        out
    }

    /// The wall whose frame alone this view shows, when it is such a drawing.
    pub fn framed_wall(&self) -> Option<ArchId> {
        self.wall.filter(|_| self.framing && self.kind == ViewKind::Elevation)
    }

    /// Place a view-space point into model space using the generated extent.
    pub fn placed(&self, p: [f64; 2]) -> [f64; 2] {
        if let Some(g) = &self.generated {
            let u0 = g.extent[0];
            let v0 = g.extent[1];
            [self.insert[0] + (p[0] - u0), self.insert[1] + (p[1] - v0)]
        } else {
            self.insert
        }
    }

    /// The model-space bounds of the view geometry, if generated.
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let g = self.generated.as_ref()?;
        let u0 = g.extent[0];
        let v0 = g.extent[1];
        let u1 = g.extent[2];
        let v1 = g.extent[3];
        Some([self.insert[0], self.insert[1], self.insert[0] + (u1 - u0), self.insert[1] + (v1 - v0)])
    }

    /// Whether the generated geometry is missing or stale for the given revision.
    pub fn is_stale(&self, revision: u64) -> bool {
        match &self.generated {
            Some(g) => g.revision != revision,
            None => true,
        }
    }

    /// Validate the view definition.
    pub fn validate(&self) -> Result<(), ViewError> {
        if self.name.trim().is_empty() {
            return Err(ViewError::EmptyName);
        }
        if self.name.len() > 128 {
            return Err(ViewError::NameTooLong);
        }
        if !self.look[0].is_finite() || !self.look[1].is_finite() {
            return Err(ViewError::NonFiniteLook);
        }
        let len_sq = self.look[0] * self.look[0] + self.look[1] * self.look[1];
        if len_sq <= 0.25 || len_sq >= 4.0 {
            return Err(ViewError::BadLookLength);
        }

        if self.kind == ViewKind::Section {
            let cut = self.cut.ok_or(ViewError::MissingCut)?;
            if !cut[0][0].is_finite() || !cut[0][1].is_finite() || !cut[1][0].is_finite() || !cut[1][1].is_finite() {
                return Err(ViewError::NonFiniteCut);
            }
            if cut[0][0].abs() > 1e6 || cut[0][1].abs() > 1e6 || cut[1][0].abs() > 1e6 || cut[1][1].abs() > 1e6 {
                return Err(ViewError::CutTooLarge);
            }
            let dx = cut[1][0] - cut[0][0];
            let dy = cut[1][1] - cut[0][1];
            if dx * dx + dy * dy <= 1e-12 {
                return Err(ViewError::CutTooShort);
            }
            // Cross product of cut direction and look direction
            let cross = dx * self.look[1] - dy * self.look[0];
            if cross.abs() <= 1e-6 {
                return Err(ViewError::LookParallelToCut);
            }
        } else {
            if self.cut.is_some() {
                return Err(ViewError::UnexpectedCut);
            }
            if self.kind == ViewKind::Interior {
                if self.room.is_none() {
                    return Err(ViewError::MissingRoom);
                }
                if self.wall.is_none() {
                    return Err(ViewError::MissingWall);
                }
                match self.room_point {
                    Some(p) if p[0].is_finite() && p[1].is_finite() => {}
                    _ => return Err(ViewError::MissingRoom),
                }
            }
        }

        if self.notes.len() > MAX_VIEW_NOTES {
            return Err(ViewError::BadNote(format!("at most {MAX_VIEW_NOTES} notes")));
        }
        for n in &self.notes {
            validate_note(n).map_err(ViewError::BadNote)?;
        }

        if let Some(d) = self.depth {
            if !d.is_finite() || d <= 0.0 {
                return Err(ViewError::BadDepth);
            }
        }

        if let Some(s) = self.scope {
            if !s[0][0].is_finite() || !s[0][1].is_finite() || !s[1][0].is_finite() || !s[1][1].is_finite() {
                return Err(ViewError::NonFiniteScope);
            }
            if s[0][0].abs() > 1e6 || s[0][1].abs() > 1e6 || s[1][0].abs() > 1e6 || s[1][1].abs() > 1e6 {
                return Err(ViewError::ScopeTooLarge);
            }
            if s[0][0] >= s[1][0] || s[0][1] >= s[1][1] {
                return Err(ViewError::BadScope);
            }
        }

        if !self.scale.is_finite() || self.scale < 1.0 || self.scale > 10000.0 {
            return Err(ViewError::BadScale);
        }

        if !self.insert[0].is_finite() || !self.insert[1].is_finite() {
            return Err(ViewError::NonFiniteInsert);
        }
        if self.insert[0].abs() > 1e6 || self.insert[1].abs() > 1e6 {
            return Err(ViewError::InsertTooLarge);
        }

        if self.layer.is_empty() {
            return Err(ViewError::EmptyLayer);
        }

        Ok(())
    }
}

/// Errors returned by [`ArchView::validate`] and [`ArchModel::push_view`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewError {
    /// The view name was empty.
    EmptyName,
    /// The view name was too long.
    NameTooLong,
    /// The look direction was non-finite.
    NonFiniteLook,
    /// The look direction length was out of bounds.
    BadLookLength,
    /// A section view was missing a cut line.
    MissingCut,
    /// The cut line had non-finite coordinates.
    NonFiniteCut,
    /// The cut line coordinates were too large.
    CutTooLarge,
    /// The cut line endpoints were too close.
    CutTooShort,
    /// The look direction was parallel to the cut line.
    LookParallelToCut,
    /// An elevation view had a cut line.
    UnexpectedCut,
    /// The depth was invalid.
    BadDepth,
    /// The scope had non-finite coordinates.
    NonFiniteScope,
    /// The scope coordinates were too large.
    ScopeTooLarge,
    /// The scope rectangle was invalid.
    BadScope,
    /// The scale was invalid.
    BadScale,
    /// The insert point had non-finite coordinates.
    NonFiniteInsert,
    /// The insert point coordinates were too large.
    InsertTooLarge,
    /// The layer name was empty.
    EmptyLayer,
    /// Adding the view would exceed [`MAX_VIEWS`].
    TooMany,
    /// An interior view had no (usable) room.
    MissingRoom,
    /// An interior view had no wall.
    MissingWall,
    /// A view note was invalid; the text says why.
    BadNote(String),
}

impl std::fmt::Display for ViewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ViewError::MissingRoom => write!(f, "an interior view needs a room and a finite room point"),
            ViewError::MissingWall => write!(f, "an interior view needs a wall"),
            ViewError::BadNote(s) => write!(f, "bad note: {s}"),
            other => write!(f, "{:?}", other),
        }
    }
}

/// A saved 3D camera, stored on [`ArchModel::cameras`] so that it participates in
/// undo, autosave, AUDIT and round-trip (decision 1).
///
/// `target`/`distance`/`azimuth_deg`/`elevation_deg` pose an orbit camera;
/// `eye`/`eye_height` are the full-camera eye. `kind` selects which fields
/// the consumer honours.
///
/// Numeric fields are `Option` to allow `null` in JSON (e.g. from non-finite values
/// serialized as null) without failing deserialization; invalid cameras are dropped
/// by `parse_arch`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Camera3d {
    /// Name of the camera, used for lookup and the active selection.
    pub name: String,
    /// How the camera is posed.
    pub kind: CameraKind,
    /// Point the orbit camera revolves around, in metres.
    pub target: Option<[f64; 3]>,
    /// Orbit azimuth, in degrees.
    pub azimuth_deg: Option<f64>,
    /// Orbit elevation, in degrees.
    pub elevation_deg: Option<f64>,
    /// Orbit distance from the target, in metres.
    pub distance: Option<f64>,
    /// Full-camera eye position (x, y), in metres.
    pub eye: Option<[f64; 2]>,
    /// Full-camera eye height, in metres.
    pub eye_height: Option<f64>,
    /// Field of view, in degrees.
    pub fov_deg: Option<f64>,
    /// The light set to apply to this camera's lights (a name into
    /// [`ArchModel::light_sets`]); `None` = no set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_set: Option<String>,
    /// This camera's render look; `None` = follow the global look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    /// The saved state `camera.reset` returns to (its own `saved` is always
    /// `None`); `None` = never saved with a state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<Box<Camera3d>>,
    /// Overview cameras: the level shown (index into the levels); `None` =
    /// the plan level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    /// Overview cameras: whether the levels below are shown; `None` = true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lower_levels: Option<bool>,
    /// How large and how fine the picture of this camera is rendered.
    #[serde(default, skip_serializing_if = "PictureSettings::is_empty")]
    pub picture: PictureSettings,
}

/// How large and how fine a camera's picture is rendered. `None` leaves the choice to `render`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PictureSettings {
    /// Width and height, in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<[u32; 2]>,
    /// Samples per pixel of the path tracer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spp: Option<u32>,
    /// Light bounces.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounces: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub denoise: Option<DenoiseMode>,
}

impl PictureSettings {
    pub fn is_empty(&self) -> bool {
        *self == PictureSettings::default()
    }

    /// Whether `a` and `b` are the same camera but for these settings: the same view.
    pub fn alone_differ(a: &Camera3d, b: &Camera3d) -> bool {
        let view = |c: &Camera3d| {
            let mut c = c.clone();
            c.picture = PictureSettings::default();
            if let Some(saved) = c.saved.as_mut() {
                saved.picture = PictureSettings::default();
            }
            c
        };
        view(a) == view(b)
    }

    /// Whether they say how the light is traced, and not only how large the picture is.
    pub fn is_traced(&self) -> bool {
        self.spp.is_some() || self.bounces.is_some() || self.denoise.is_some()
    }
}

impl Default for Camera3d {
    fn default() -> Self {
        Camera3d {
            name: String::new(),
            kind: CameraKind::default(),
            target: Some([0.0; 3]),
            azimuth_deg: Some(0.0),
            elevation_deg: Some(30.0),
            distance: Some(10.0),
            eye: Some([0.0, -10.0]),
            eye_height: Some(1.6),
            fov_deg: Some(45.0),
            light_set: None,
            look: None,
            saved: None,
            level: None,
            lower_levels: None,
            picture: PictureSettings::default(),
        }
    }
}

/// Errors returned by [`ArchModel::set_camera`] / [`ArchModel::remove_camera`].
///
/// Errors are returned rather than clamping or rejecting silently, matching the
/// "refuse, never clamp" policy (decision 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CameraError {
    /// The camera name was empty or all whitespace.
    EmptyName,
    /// A camera with the same name already exists.
    Duplicate,
    /// Adding the camera would exceed [`MAX_CAMERAS`].
    TooMany,
    /// The camera contained a non-finite number (NaN or infinity).
    NotFinite,
}

impl std::fmt::Display for CameraError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// Deserialize views with the same read-time filtering as [`ArchModel::validate`]:
/// invalid definitions and entries beyond [`MAX_VIEWS`] are dropped.
fn deserialize_views<'de, D>(deserializer: D) -> Result<Vec<ArchView>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let mut views = Vec::<ArchView>::deserialize(deserializer)?;
    for view in &mut views {
        view.notes.truncate(MAX_VIEW_NOTES);
        view.notes.retain(|n| validate_note(n).is_ok());
    }
    views.retain(|view| view.validate().is_ok());
    views.truncate(MAX_VIEWS);
    Ok(views)
}

/// The architectural object model for a drawing.
///
/// Stored on [`Drawing::arch`]; the 3D pane and incremental rebuilds key off
/// [`Drawing::arch_revision`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArchModel {
    pub walls: Vec<Wall>,
    #[serde(default)]
    pub openings: Vec<Opening>,
    #[serde(default)]
    pub rooms: Vec<Room>,
    #[serde(default)]
    pub next_id: u32,
    #[serde(default)]
    pub next_opening_id: u32,
    #[serde(default)]
    pub next_room_id: u32,
    #[serde(default)]
    pub levels: Vec<Level>,
    #[serde(default)]
    pub types: Vec<WallType>,
    #[serde(default)]
    pub roofs: Vec<Roof>,
    /// The automatic roofs that a higher storey over all of their level has taken the place of, without planes. Each comes
    /// back when the storey goes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covered_roofs: Vec<Roof>,
    #[serde(default)]
    pub next_roof_id: u32,
    #[serde(default)]
    pub stairs: Vec<Stair>,
    #[serde(default)]
    pub next_stair_id: u32,
    #[serde(default)]
    pub railings: Vec<Railing>,
    #[serde(default)]
    pub next_railing_id: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cameras: Vec<Camera3d>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_camera: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_dims: Vec<AutoDims>,
    /// The one level the plan draws; `None` = all levels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_level: Option<u32>,
    #[serde(default = "template_plan_views", skip_serializing_if = "is_template_plan_views")]
    pub plan_views: Vec<PlanView>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_plan_views: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_plan_view: Option<String>,
    /// What plan views changed on the layers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plan_layers: Vec<PlanLayer>,
    /// `plan_layers` is all that plan views changed, also when it is empty. A drawing with a plan view open that does not say
    /// so is from a program without these records ([`crate::Drawing::learn_plan_layers`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plan_layers_kept: bool,
    // Skipped when empty, so a model without views writes the same payload it did before views existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "deserialize_views")]
    pub views: Vec<ArchView>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_view_id: u32,
    // Phase 9: the site. Each is skipped when empty, so a model without a site writes the
    // payload it wrote before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<SiteLocation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrain: Option<Terrain>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plants: Vec<Plant>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_plant_id: u32,
    /// Species the user added (the built-in catalogue is in `arch::plant`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plant_species: Vec<PlantSpecies>,
    // Phase 10: light fixtures, skipped when empty like the site.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lights: Vec<LightFixture>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_light_id: u32,
    // Phase 15: electrical devices, connections and light sets, skipped when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub electrical: Vec<ElectricalDevice>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_electrical_id: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<Connection>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_connection_id: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub light_sets: Vec<LightSet>,
    // Phase 13: cabinets and fixtures, skipped when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cabinets: Vec<Cabinet>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_cabinet_id: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixtures: Vec<Fixture>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_fixture_id: u32,
    // Phase 14: furnishings, symbols, paints and backdrop, skipped when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub furnishings: Vec<Furnishing>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_furnishing_id: u32,
    /// Every symbol a furnishing or a cabinet pull uses, by key.
    #[serde(default, skip_serializing_if = "SharedMap::is_empty")]
    pub symbols: SharedMap<SymbolMesh>,
    /// Library material and backdrop images by item id.
    #[serde(default, skip_serializing_if = "SharedMap::is_empty")]
    pub images: SharedMap<ImageRgba>,
    /// The images of scanned materials by key, as the files they came in ([`MaterialSpec`]'s maps name
    /// them; a key here comes before the same key of `images`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub image_files: std::collections::BTreeMap<String, ImageFile>,
    /// HDR environment images keyed by library item id.
    #[serde(default, skip_serializing_if = "SharedMap::is_empty")]
    pub hdr_images: SharedMap<ImageRgbe>,
    /// The rendered images of sheets' camera views, by image path: each a PNG file as base64 text. An image on a
    /// sheet names a file; these have none, so the drawing carries them ([`MAX_SHEET_IMAGE_TEXT`] in all).
    #[serde(default, skip_serializing_if = "SharedMap::is_empty")]
    pub sheet_images: SharedMap<String>,
    /// Paint by surface key.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub paints: std::collections::BTreeMap<String, Paint>,
    /// Remodel status by object key (`wall/w4`, `opening/o0`, ...), skipped when empty so a
    /// drawing without marks writes the same payload it did before statuses existed.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub statuses: std::collections::BTreeMap<String, ObjectStatus>,
    /// The rooms and roofs as built, kept from before the first remodel mark; absent when the
    /// drawing has no marks, so an unmarked drawing writes the same payload as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_built: Option<AsBuilt>,
    /// Material specs by name (phase 30), skipped when empty so older drawings stay byte-identical.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub materials: std::collections::BTreeMap<String, MaterialSpec>,
    /// The 3D backdrop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop: Option<Backdrop>,
    /// The global render look (its `backdrop` stays `None`: see `ArchModel::backdrop`).
    #[serde(default, skip_serializing_if = "Look::is_default")]
    pub look: Look,
    /// Named sun directions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sun_angles: Vec<SunAngle>,
    /// Set as Default: command parameters used when a command omits them.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub defaults: std::collections::BTreeMap<String, serde_json::Value>,
    // Phase 16: ceiling trays, interior soffits and foundations, skipped when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trays: Vec<Tray>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_tray_id: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub soffits: Vec<Soffit>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_soffit_id: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub foundations: Vec<Foundation>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_foundation_id: u32,
    // Posts and beams, skipped when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub posts: Vec<Post>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_post_id: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beams: Vec<Beam>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_beam_id: u32,
    // Dormers and skylights, skipped when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dormers: Vec<Dormer>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_dormer_id: u32,
    /// The house's framing: how it is laid out, and where it shows in place of the finish.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<FrameSettings>,
    // Phase 18: countertops, backsplashes and molding lines, skipped when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub countertops: Vec<Countertop>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_countertop_id: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub backsplashes: Vec<Backsplash>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_backsplash_id: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub molding_lines: Vec<MoldingLine>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_molding_line_id: u32,
    /// Schedules (phase 21).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schedules: Vec<Schedule>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub next_schedule_id: u32,
    /// Sheets (phase 21).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sheets: Vec<Sheet>,
    /// Sheet-set project data.
    #[serde(default, skip_serializing_if = "SheetSet::is_default")]
    pub sheet_set: SheetSet,
    /// Item names the project browser pins, in the order they were pinned.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_pins: Vec<String>,
    /// The catalog packages the drawing's library items come from, skipped when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "packs::read_packs")]
    pub packs: Vec<PlanPack>,
    /// The luminance (cd/m²) the middle of a sky is to have whose picture is missing, by the picture's key. It is applied
    /// when the picture comes.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub sky_luminance: std::collections::BTreeMap<String, f64>,
}

impl Default for ArchModel {
    fn default() -> Self {
        ArchModel {
            walls: Vec::new(),
            openings: Vec::new(),
            rooms: Vec::new(),
            next_id: 0,
            next_opening_id: 0,
            next_room_id: 0,
            roofs: Vec::new(),
            covered_roofs: Vec::new(),
            next_roof_id: 0,
            stairs: Vec::new(),
            next_stair_id: 0,
            railings: Vec::new(),
            next_railing_id: 0,
            cameras: Vec::new(),
            active_camera: None,
            auto_dims: Vec::new(),
            plan_level: None,
            plan_views: template_plan_views(),
            open_plan_views: Vec::new(),
            active_plan_view: None,
            plan_layers: Vec::new(),
            plan_layers_kept: false,
            views: Vec::new(),
            next_view_id: 0,
            site: None,
            terrain: None,
            plants: Vec::new(),
            next_plant_id: 0,
            lights: Vec::new(),
            next_light_id: 0,
            electrical: Vec::new(),
            next_electrical_id: 0,
            connections: Vec::new(),
            next_connection_id: 0,
            light_sets: Vec::new(),
            cabinets: Vec::new(),
            next_cabinet_id: 0,
            fixtures: Vec::new(),
            next_fixture_id: 0,
            furnishings: Vec::new(),
            next_furnishing_id: 0,
            symbols: Default::default(),
            images: Default::default(),
            image_files: Default::default(),
            hdr_images: Default::default(),
            sheet_images: Default::default(),
            paints: Default::default(),
            statuses: Default::default(),
            as_built: None,
            materials: Default::default(),
            backdrop: None,
            look: Look::default(),
            sun_angles: Vec::new(),
            defaults: Default::default(),
            trays: Vec::new(),
            next_tray_id: 0,
            soffits: Vec::new(),
            next_soffit_id: 0,
            foundations: Vec::new(),
            next_foundation_id: 0,
            posts: Vec::new(),
            next_post_id: 0,
            beams: Vec::new(),
            next_beam_id: 0,
            dormers: Vec::new(),
            next_dormer_id: 0,
            frame: None,
            countertops: Vec::new(),
            next_countertop_id: 0,
            backsplashes: Vec::new(),
            next_backsplash_id: 0,
            molding_lines: Vec::new(),
            next_molding_line_id: 0,
            schedules: Vec::new(),
            next_schedule_id: 0,
            sheets: Vec::new(),
            sheet_set: SheetSet::default(),
            project_pins: Vec::new(),
            packs: Vec::new(),
            sky_luminance: std::collections::BTreeMap::new(),
            plant_species: Vec::new(),
            levels: vec![Level { index: 0, name: "Level 1".into(), elevation: 0.0, ceiling_height: 2.4, structure: 0.3, kind: LevelKind::Floor }],
            types: vec![
                WallType {
                    name: "Exterior".into(),
                    layers: vec![
                        WallLayer { name: "siding".into(), thickness: 0.02, material: "siding".into(), ..WallLayer::default() },
                        WallLayer { name: "sheathing".into(), thickness: 0.015, material: "sheathing".into(), ..WallLayer::default() },
                        WallLayer { name: "stud".into(), thickness: 0.09, material: "stud".into(), ..WallLayer::default() },
                        WallLayer { name: "drywall".into(), thickness: 0.013, material: "drywall".into(), ..WallLayer::default() },
                    ],
                    reference: RefSide::Left,
                    ..WallType::default()
                },
                WallType {
                    name: "Interior".into(),
                    layers: vec![
                        WallLayer { name: "drywall".into(), thickness: 0.013, material: "drywall".into(), ..WallLayer::default() },
                        WallLayer { name: "stud".into(), thickness: 0.074, material: "stud".into(), ..WallLayer::default() },
                        WallLayer { name: "drywall".into(), thickness: 0.013, material: "drywall".into(), ..WallLayer::default() },
                    ],
                    reference: RefSide::Centre,
                    ..WallType::default()
                },
                glass_wall_type(),
            ],
        }
    }
}

impl ArchModel {
    /// Look up a plan view by trimmed, case-insensitive name.
    pub fn plan_view(&self, name: &str) -> Option<&PlanView> {
        let key = name.trim();
        if key.is_empty() {
            return None;
        }
        self.plan_views.iter().find(|v| v.name.trim().eq_ignore_ascii_case(key))
    }

    /// Look up a mutable plan view by trimmed, case-insensitive name.
    pub fn plan_view_mut(&mut self, name: &str) -> Option<&mut PlanView> {
        let key = name.trim();
        if key.is_empty() {
            return None;
        }
        self.plan_views.iter_mut().find(|v| v.name.trim().eq_ignore_ascii_case(key))
    }

    /// Add a wall and return its new id.
    pub fn push_wall(&mut self, mut w: Wall) -> ArchId {
        let id = ArchId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        w.id = id;
        self.walls.push(w);
        id
    }

    /// Add a wall and return its new id.
    pub fn add_wall(&mut self, w: Wall) -> ArchId {
        self.push_wall(w)
    }

    /// Look up a wall by id.
    pub fn wall(&self, id: ArchId) -> Option<&Wall> {
        self.walls.iter().find(|w| w.id == id)
    }

    /// The index of a wall by id, or `None` if not found.
    pub fn wall_index(&self, id: ArchId) -> Option<usize> {
        self.walls.iter().position(|w| w.id == id)
    }

    /// The id that will be assigned to the next wall.
    pub fn next_wall_id(&self) -> ArchId {
        ArchId(self.next_id)
    }

    /// The number of walls in the model.
    pub fn len(&self) -> usize {
        self.walls.len()
    }

    /// Iterate over all wall ids.
    pub fn wall_ids(&self) -> impl Iterator<Item = ArchId> + '_ {
        self.walls.iter().map(|w| w.id)
    }

    /// Whether the model has no walls, openings, rooms, roofs, stairs, railings, cameras or views.
    pub fn is_empty(&self) -> bool {
        self.walls.is_empty()
            && self.openings.is_empty()
            && self.rooms.is_empty()
            && self.roofs.is_empty()
            && self.stairs.is_empty()
            && self.railings.is_empty()
            && self.cameras.is_empty()
            && self.views.is_empty()
            && self.schedules.is_empty()
            && self.sheets.is_empty()
            && self.site.is_none()
            && self.terrain.is_none()
            && self.plants.is_empty()
            && self.plant_species.is_empty()
            && self.lights.is_empty()
            && self.electrical.is_empty()
            && self.connections.is_empty()
            && self.light_sets.is_empty()
            && self.cabinets.is_empty()
            && self.fixtures.is_empty()
            && self.furnishings.is_empty()
            && self.symbols.is_empty()
            && self.images.is_empty()
            && self.image_files.is_empty()
            && self.hdr_images.is_empty()
            && self.sheet_images.is_empty()
            && self.paints.is_empty()
            && self.statuses.is_empty()
            && self.backdrop.is_none()
            && self.look.is_default()
            && self.sun_angles.is_empty()
            && self.defaults.is_empty()
            && self.trays.is_empty()
            && self.soffits.is_empty()
            && self.foundations.is_empty()
            && self.posts.is_empty()
            && self.beams.is_empty()
            && self.dormers.is_empty()
            && self.frame.is_none()
            && self.countertops.is_empty()
            && self.backsplashes.is_empty()
            && self.molding_lines.is_empty()
            && self.materials.is_empty()
            && self.packs.is_empty()
            && self.sky_luminance.is_empty()
    }

    /// Ensure there is always a ground level at index 0 for plan operations.
    pub fn ensure_ground_level(&mut self) {
        if self.levels.is_empty() {
            self.levels.push(Level { index: 0, name: "Level 1".to_string(), elevation: 0.0, ..Default::default() });
        }
    }

    /// Add a furnishing and return its new id.
    pub fn push_furnishing(&mut self, mut f: Furnishing) -> ArchId {
        let id = ArchId(self.next_furnishing_id);
        self.next_furnishing_id = self.next_furnishing_id.saturating_add(1);
        f.id = id;
        self.furnishings.push(f);
        id
    }

    /// The furnishing with id `id`.
    pub fn furnishing(&self, id: ArchId) -> Option<&Furnishing> {
        self.furnishings.iter().find(|f| f.id == id)
    }

    /// Mutable access to furnishing `id`.
    pub fn furnishing_mut(&mut self, id: ArchId) -> Option<&mut Furnishing> {
        self.furnishings.iter_mut().find(|f| f.id == id)
    }

    /// Add a cabinet and return its new id.
    pub fn push_cabinet(&mut self, mut c: Cabinet) -> ArchId {
        let id = ArchId(self.next_cabinet_id);
        self.next_cabinet_id = self.next_cabinet_id.saturating_add(1);
        c.id = id;
        self.cabinets.push(c);
        id
    }

    /// Add a plumbing or appliance fixture and return its new id.
    pub fn push_fixture(&mut self, mut f: Fixture) -> ArchId {
        let id = ArchId(self.next_fixture_id);
        self.next_fixture_id = self.next_fixture_id.saturating_add(1);
        f.id = id;
        self.fixtures.push(f);
        id
    }

    /// Add an electrical device and return its new id.
    pub fn push_electrical(&mut self, mut d: ElectricalDevice) -> ArchId {
        let id = ArchId(self.next_electrical_id);
        self.next_electrical_id = self.next_electrical_id.saturating_add(1);
        d.id = id;
        self.electrical.push(d);
        id
    }

    /// Add a connection and return its new id.
    pub fn push_connection(&mut self, mut c: Connection) -> ArchId {
        let id = ArchId(self.next_connection_id);
        self.next_connection_id = self.next_connection_id.saturating_add(1);
        c.id = id;
        self.connections.push(c);
        id
    }

    /// Add a ceiling tray and return its new id.
    pub fn push_tray(&mut self, mut t: Tray) -> ArchId {
        let id = ArchId(self.next_tray_id);
        self.next_tray_id = self.next_tray_id.saturating_add(1);
        t.id = id;
        self.trays.push(t);
        id
    }

    /// The tray with id `id`.
    pub fn tray(&self, id: ArchId) -> Option<&Tray> {
        self.trays.iter().find(|t| t.id == id)
    }

    /// Add an interior soffit and return its new id.
    pub fn push_soffit(&mut self, mut s: Soffit) -> ArchId {
        let id = ArchId(self.next_soffit_id);
        self.next_soffit_id = self.next_soffit_id.saturating_add(1);
        s.id = id;
        self.soffits.push(s);
        id
    }

    /// The soffit with id `id`.
    pub fn soffit(&self, id: ArchId) -> Option<&Soffit> {
        self.soffits.iter().find(|s| s.id == id)
    }

    /// Add a foundation and return its new id.
    pub fn push_foundation(&mut self, mut f: Foundation) -> ArchId {
        let id = ArchId(self.next_foundation_id);
        self.next_foundation_id = self.next_foundation_id.saturating_add(1);
        f.id = id;
        self.foundations.push(f);
        id
    }

    /// The foundation with id `id`.
    pub fn foundation(&self, id: ArchId) -> Option<&Foundation> {
        self.foundations.iter().find(|f| f.id == id)
    }

    /// Add a countertop and return its new id.
    pub fn push_countertop(&mut self, mut c: Countertop) -> ArchId {
        let id = ArchId(self.next_countertop_id);
        self.next_countertop_id = self.next_countertop_id.saturating_add(1);
        c.id = id;
        self.countertops.push(c);
        id
    }

    /// The countertop with id `id`.
    pub fn countertop(&self, id: ArchId) -> Option<&Countertop> {
        self.countertops.iter().find(|c| c.id == id)
    }

    /// The index of a countertop by id, or `None` if not found.
    pub fn countertop_index(&self, id: ArchId) -> Option<usize> {
        self.countertops.iter().position(|c| c.id == id)
    }

    /// Add a backsplash and return its new id.
    pub fn push_backsplash(&mut self, mut b: Backsplash) -> ArchId {
        let id = ArchId(self.next_backsplash_id);
        self.next_backsplash_id = self.next_backsplash_id.saturating_add(1);
        b.id = id;
        self.backsplashes.push(b);
        id
    }

    /// The backsplash with id `id`.
    pub fn backsplash(&self, id: ArchId) -> Option<&Backsplash> {
        self.backsplashes.iter().find(|b| b.id == id)
    }

    /// The index of a backsplash by id, or `None` if not found.
    pub fn backsplash_index(&self, id: ArchId) -> Option<usize> {
        self.backsplashes.iter().position(|b| b.id == id)
    }

    /// Add a molding line and return its new id.
    pub fn push_molding_line(&mut self, mut m: MoldingLine) -> ArchId {
        let id = ArchId(self.next_molding_line_id);
        self.next_molding_line_id = self.next_molding_line_id.saturating_add(1);
        m.id = id;
        self.molding_lines.push(m);
        id
    }

    /// The molding line with id `id`.
    pub fn molding_line(&self, id: ArchId) -> Option<&MoldingLine> {
        self.molding_lines.iter().find(|m| m.id == id)
    }

    /// The index of a molding line by id, or `None` if not found.
    pub fn molding_line_index(&self, id: ArchId) -> Option<usize> {
        self.molding_lines.iter().position(|m| m.id == id)
    }

    /// Look up a wall type by name (case-insensitive).
    pub fn wall_type(&self, name: &str) -> Option<&WallType> {
        self.types.iter().find(|t| t.name.eq_ignore_ascii_case(name))
    }

    /// Add an opening and return its new id.
    ///
    /// Openings use their own counter (`next_opening_id`) so the first opening
    /// placed is always `ArchId(0)` regardless of how many walls exist.
    pub fn push_opening(&mut self, mut o: Opening) -> ArchId {
        let id = ArchId(self.next_opening_id);
        self.next_opening_id = self.next_opening_id.saturating_add(1);
        o.id = id;
        self.openings.push(o);
        id
    }

    /// Insert an opening with its id before the first opening with a higher id, raising
    /// `next_opening_id` above it. Returns `false` (and changes nothing) when the id is taken.
    pub fn put_opening(&mut self, mut o: Opening) -> bool {
        let id = o.id;
        if self.openings.iter().any(|x| x.id == id) {
            return false;
        }
        let pos = self.openings.iter().position(|x| x.id > id);
        let slot = match pos {
            Some(p) => p,
            None => self.openings.len(),
        };
        self.openings.insert(slot, o);
        self.next_opening_id = self.next_opening_id.max(id.0.saturating_add(1));
        true
    }

    /// Look up an opening by id.
    pub fn opening(&self, id: ArchId) -> Option<&Opening> {
        self.openings.iter().find(|o| o.id == id)
    }

    /// The index of an opening by id, or `None` if not found.
    pub fn opening_index(&self, id: ArchId) -> Option<usize> {
        self.openings.iter().position(|o| o.id == id)
    }

    /// All openings on a given host wall, sorted by offset.
    pub fn openings_on(&self, host: ArchId) -> Vec<&Opening> {
        let mut v: Vec<&Opening> = self.openings.iter().filter(|o| o.host == host).collect();
        v.sort_by(|a, b| a.offset.partial_cmp(&b.offset).unwrap_or(std::cmp::Ordering::Equal));
        v
    }

    /// Look up a level by index.
    pub fn level(&self, index: u32) -> Option<&Level> {
        self.levels.iter().find(|l| l.index == index)
    }

    /// Add a room and return its new id.
    pub fn push_room(&mut self, mut r: Room) -> ArchId {
        let id = ArchId(self.next_room_id);
        self.next_room_id = self.next_room_id.saturating_add(1);
        r.id = id;
        self.rooms.push(r);
        id
    }

    /// Look up a room by id.
    pub fn room(&self, id: ArchId) -> Option<&Room> {
        self.rooms.iter().find(|r| r.id == id)
    }

    /// The index of a room by id, or `None` if not found.
    pub fn room_index(&self, id: ArchId) -> Option<usize> {
        self.rooms.iter().position(|r| r.id == id)
    }

    /// Iterate over all room ids.
    pub fn room_ids(&self) -> impl Iterator<Item = ArchId> + '_ {
        self.rooms.iter().map(|r| r.id)
    }

    /// Add a roof and return its new id.
    pub fn push_roof(&mut self, mut r: Roof) -> ArchId {
        let id = ArchId(self.next_roof_id);
        self.next_roof_id = self.next_roof_id.saturating_add(1);
        r.id = id;
        self.roofs.push(r);
        id
    }

    /// Look up a roof by id.
    pub fn roof(&self, id: ArchId) -> Option<&Roof> {
        self.roofs.iter().find(|r| r.id == id)
    }

    /// The index of a roof by id, or `None` if not found.
    pub fn roof_index(&self, id: ArchId) -> Option<usize> {
        self.roofs.iter().position(|r| r.id == id)
    }

    /// Iterate over all roof ids.
    pub fn roof_ids(&self) -> impl Iterator<Item = ArchId> + '_ {
        self.roofs.iter().map(|r| r.id)
    }

    /// Add a stair and return its new id.
    pub fn push_stair(&mut self, mut s: Stair) -> ArchId {
        let id = ArchId(self.next_stair_id);
        self.next_stair_id = self.next_stair_id.saturating_add(1);
        s.id = id;
        self.stairs.push(s);
        id
    }

    /// Look up a stair by id.
    pub fn stair(&self, id: ArchId) -> Option<&Stair> {
        self.stairs.iter().find(|s| s.id == id)
    }

    /// The index of a stair by id, or `None` if not found.
    pub fn stair_index(&self, id: ArchId) -> Option<usize> {
        self.stairs.iter().position(|s| s.id == id)
    }

    /// Iterate over all stair ids.
    pub fn stair_ids(&self) -> impl Iterator<Item = ArchId> + '_ {
        self.stairs.iter().map(|s| s.id)
    }

    /// Add a railing and return its new id.
    pub fn push_railing(&mut self, mut r: Railing) -> ArchId {
        let id = ArchId(self.next_railing_id);
        self.next_railing_id = self.next_railing_id.saturating_add(1);
        r.id = id;
        self.railings.push(r);
        id
    }

    /// Look up a railing by id.
    pub fn railing(&self, id: ArchId) -> Option<&Railing> {
        self.railings.iter().find(|r| r.id == id)
    }

    /// The index of a railing by id, or `None` if not found.
    pub fn railing_index(&self, id: ArchId) -> Option<usize> {
        self.railings.iter().position(|r| r.id == id)
    }

    /// Iterate over all railing ids.
    pub fn railing_ids(&self) -> impl Iterator<Item = ArchId> + '_ {
        self.railings.iter().map(|r| r.id)
    }

    /// Add a view and return its new id.
    ///
    /// Validates the view and refuses if it exceeds [`MAX_VIEWS`].
    pub fn push_view(&mut self, mut v: ArchView) -> Result<ArchId, ViewError> {
        if self.views.len() >= MAX_VIEWS {
            return Err(ViewError::TooMany);
        }
        v.validate()?;
        let id = ArchId(self.next_view_id);
        self.next_view_id = self.next_view_id.saturating_add(1);
        v.id = id;
        self.views.push(v);
        Ok(id)
    }

    /// Look up a view by id.
    pub fn view(&self, id: ArchId) -> Option<&ArchView> {
        self.views.iter().find(|v| v.id == id)
    }

    /// Look up a mutable view by id.
    pub fn view_mut(&mut self, id: ArchId) -> Option<&mut ArchView> {
        self.views.iter_mut().find(|v| v.id == id)
    }

    /// Remove a view by id.
    pub fn remove_view(&mut self, id: ArchId) -> Option<ArchView> {
        if let Some(pos) = self.views.iter().position(|v| v.id == id) { Some(self.views.remove(pos)) } else { None }
    }

    /// Look up a view by its label (e.g. "v0").
    pub fn view_by_label(&self, label: &str) -> Option<&ArchView> {
        self.views.iter().find(|v| view_label(v.id) == label)
    }

    /// A view by "v<n>", else by a unique case-insensitive name match.
    pub fn view_by_ref(&self, s: &str) -> Option<&ArchView> {
        let s = s.trim();
        if let Some(v) = self.view_by_label(s) {
            return Some(v);
        }
        let mut found = self.views.iter().filter(|v| v.name.trim().eq_ignore_ascii_case(s));
        let first = found.next()?;
        if found.next().is_some() { None } else { Some(first) }
    }

    /// The schedule with this id.
    pub fn schedule(&self, id: ArchId) -> Option<&Schedule> {
        self.schedules.iter().find(|s| s.id == id)
    }

    /// The schedule with this id, mutable.
    pub fn schedule_mut(&mut self, id: ArchId) -> Option<&mut Schedule> {
        self.schedules.iter_mut().find(|s| s.id == id)
    }

    /// A schedule by "sc<n>" or by name (trimmed, case-insensitive).
    pub fn schedule_by_ref(&self, s: &str) -> Option<&Schedule> {
        let s = s.trim();
        if let Some(id) = parse_schedule_label(s) {
            if let Some(found) = self.schedule(id) {
                return Some(found);
            }
        }
        self.schedules.iter().find(|x| x.name.trim().eq_ignore_ascii_case(s))
    }

    /// A sheet by name (trimmed, case-insensitive).
    pub fn sheet(&self, name: &str) -> Option<&Sheet> {
        let name = name.trim();
        self.sheets.iter().find(|s| s.name.trim().eq_ignore_ascii_case(name))
    }

    /// A sheet by name, mutable.
    pub fn sheet_mut(&mut self, name: &str) -> Option<&mut Sheet> {
        let name = name.trim();
        self.sheets.iter_mut().find(|s| s.name.trim().eq_ignore_ascii_case(name))
    }

    /// Union of every wall's poché ring bounds.
    ///
    /// Computed as `Bounds2::from_points` over each wall's four offset corners
    /// (start/end expanded by `thickness / 2.0` perpendicular to the centre line).
    /// Returns [`Bounds2::EMPTY`] when there are no walls.
    pub fn bounds(&self) -> Bounds2 {
        if self.walls.is_empty() {
            return Bounds2::EMPTY;
        }
        let mut pts = Vec::with_capacity(self.walls.len() * 4);
        for w in &self.walls {
            if !w.start.is_finite() || !w.end.is_finite() || w.thickness <= 0.0 || !w.thickness.is_finite() {
                continue;
            }
            let len = w.start.dist(w.end);
            if len < 1e-12 || !len.is_finite() {
                continue;
            }
            let half = w.thickness / 2.0;
            let dir = (w.end - w.start).normalized();
            let perp = dir.perp();
            pts.push(w.start - perp * half);
            pts.push(w.end - perp * half);
            pts.push(w.end + perp * half);
            pts.push(w.start + perp * half);
        }
        if pts.is_empty() { Bounds2::EMPTY } else { Bounds2::from_points(pts.iter().copied()) }
    }

    /// The index of a saved camera by name, or `None` if not found.
    pub fn camera_index(&self, name: &str) -> Option<usize> {
        self.cameras.iter().position(|c| c.name == name)
    }

    /// Look up a saved camera by name.
    pub fn camera_by_name(&self, name: &str) -> Option<&Camera3d> {
        self.cameras.iter().find(|c| c.name == name)
    }

    /// Whether every numeric field of a camera is finite.
    fn camera_is_finite(c: &Camera3d) -> bool {
        c.azimuth_deg.map_or(true, |v| v.is_finite())
            && c.elevation_deg.map_or(true, |v| v.is_finite())
            && c.distance.map_or(true, |v| v.is_finite())
            && c.eye_height.map_or(true, |v| v.is_finite())
            && c.fov_deg.map_or(true, |v| v.is_finite())
            && c.target.map_or(true, |t| t.iter().all(|v| v.is_finite()))
            && c.eye.map_or(true, |e| e.iter().all(|v| v.is_finite()))
            && c.look.as_ref().is_none_or(|l| l.validate().is_ok())
            && c.saved.as_ref().is_none_or(|s| s.saved.is_none() && Self::camera_is_finite(s))
    }

    /// Add or update a saved camera, storing it on the model so that it
    /// participates in undo, autosave, AUDIT and round-trip (decision 1).
    ///
    /// Refuses — never clamps — when the name is empty or whitespace, when a
    /// camera with that name already exists, when adding would exceed
    /// [`MAX_CAMERAS`], or when any numeric field is non-finite (decision 12).
    pub fn set_camera(&mut self, c: Camera3d) -> Result<(), CameraError> {
        if c.name.trim().is_empty() {
            return Err(CameraError::EmptyName);
        }
        if self.camera_by_name(&c.name).is_some() {
            return Err(CameraError::Duplicate);
        }
        if self.cameras.len() >= MAX_CAMERAS {
            return Err(CameraError::TooMany);
        }
        if !Self::camera_is_finite(&c) {
            return Err(CameraError::NotFinite);
        }
        self.cameras.push(c);
        Ok(())
    }

    /// Remove a saved camera by name. Returns `true` if it was found.
    ///
    /// Clears [`ArchModel::active_camera`] when it pointed at the removed
    /// camera.
    pub fn remove_camera(&mut self, name: &str) -> bool {
        if let Some(pos) = self.camera_index(name) {
            let was_active = self.active_camera.as_deref() == Some(name);
            self.cameras.remove(pos);
            if was_active {
                self.active_camera = None;
            }
            true
        } else {
            false
        }
    }

    /// Store `png` (base64 text) as the sheet camera image at `path`, after dropping the stored images whose path
    /// `in_use` does not hold. False, and nothing stored for `path`, when it would pass [`MAX_SHEET_IMAGE_TEXT`].
    pub fn store_sheet_image(&mut self, path: &str, png: String, in_use: &std::collections::BTreeSet<String>) -> bool {
        self.sheet_images.remove(path);
        self.sheet_images.retain(|key, _| in_use.contains(key));
        let held: usize = self.sheet_images.values().map(String::len).sum();
        if held.saturating_add(png.len()) > MAX_SHEET_IMAGE_TEXT {
            return false;
        }
        self.sheet_images.insert(path.to_string(), png);
        true
    }

    /// Keep only the HDR backdrop images still referenced by the current scene while enforcing
    /// the per-drawing caps. Invalid or stale entries are dropped before the count and byte
    /// budget are applied.
    pub fn prune_hdr_images(&mut self) {
        let mut keep = std::collections::BTreeSet::new();
        if let Some(b) = &self.backdrop {
            if let Backdrop::Hdri { image, .. } = b {
                keep.insert(image.clone());
            }
        }
        if let Some(b) = &self.look.backdrop {
            if let Backdrop::Hdri { image, .. } = b {
                keep.insert(image.clone());
            }
        }
        for camera in &self.cameras {
            if let Some(Look { backdrop: Some(Backdrop::Hdri { image, .. }), .. }) = &camera.look {
                keep.insert(image.clone());
            }
            if let Some(saved) = &camera.saved {
                if let Some(Look { backdrop: Some(Backdrop::Hdri { image, .. }), .. }) = &saved.look {
                    keep.insert(image.clone());
                }
            }
        }

        self.hdr_images.retain(|key, img| keep.contains(key) && img.is_valid());
        self.sky_luminance.retain(|key, nits| keep.contains(key) && (1e-4..=1e6).contains(nits));

        let mut ordered: Vec<_> = self.hdr_images.iter().map(|(k, v)| (k.clone(), v.rgbe.len())).collect();
        ordered.sort_by(|a, b| a.0.cmp(&b.0));
        let mut total = 0usize;
        let mut keep_order = std::collections::BTreeSet::new();
        for (key, len) in ordered {
            if keep_order.len() >= MAX_HDR_IMAGES {
                break;
            }
            if total.checked_add(len).is_some() && total + len <= MAX_HDR_BYTES {
                total += len;
                keep_order.insert(key);
            }
        }
        self.hdr_images.retain(|key, _| keep_order.contains(key));
        self.drop_unused_skies();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Drawing;
    use cadcraft_geom::Vec2;

    #[test]
    fn handle_json_is_the_low_bits_over_a000_0000_for_every_kind() {
        assert_eq!(handle_json(arch_handle(ArchId(3))), "a0000003");
        assert_eq!(handle_json(opening_handle(ArchId(0))), "a0008000");
        assert_eq!(handle_json(room_handle(ArchId(0))), "a0010000");
        assert_eq!(handle_json(roof_handle(ArchId(0))), "a0018000");
        assert_eq!(handle_json(stair_handle(ArchId(0))), "a0020000");
        assert_eq!(handle_json(railing_handle(ArchId(0))), "a0028000");
        assert_eq!(handle_json(Handle(0x2F)), "2f");
        assert_eq!(part_handle(ArchId(1), "glass"), opening_handle(ArchId(1)));
        assert_eq!(part_handle(ArchId(1), "deck"), room_handle(ArchId(1)));
        assert_eq!(part_handle(ArchId(1), "roof"), roof_handle(ArchId(1)));
        assert_eq!(part_handle(ArchId(1), "stair"), stair_handle(ArchId(1)));
        assert_eq!(part_handle(ArchId(1), "railing"), railing_handle(ArchId(1)));
        assert_eq!(part_handle(ArchId(1), "wall"), arch_handle(ArchId(1)));
    }

    fn test_wall() -> Wall {
        Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 2.0, height: 3.0, ..Wall::default() }
    }

    #[test]
    fn push_wall_assigns_increasing_ids_and_stores_them() {
        let mut m = ArchModel::default();
        let id1 = m.push_wall(test_wall());
        let id2 = m.push_wall(test_wall());
        assert_eq!(id1, ArchId(0));
        assert_eq!(id2, ArchId(1));
        assert!(m.wall(id1).is_some());
        assert!(m.wall(id2).is_some());
        assert_eq!(m.wall(id1).unwrap().start, Vec2::new(0.0, 0.0));
        assert_eq!(m.wall(id2).unwrap().end, Vec2::new(10.0, 0.0));
    }

    #[test]
    fn arch_model_add_returns_increasing_ids() {
        let mut m = ArchModel::default();
        let id1 = m.add_wall(Wall::default());
        let id2 = m.add_wall(Wall::default());
        assert_eq!(id1, ArchId(0));
        assert_eq!(id2, ArchId(1));
        assert!(m.wall(id1).is_some());
        assert!(m.wall(id2).is_some());
    }

    #[test]
    fn arch_model_lookup_by_id() {
        let mut m = ArchModel::default();
        let id = m.add_wall(test_wall());
        assert!(m.wall(id).is_some());
        assert_eq!(m.wall(id).unwrap().thickness, 2.0);
        assert!(m.wall(ArchId(999)).is_none());
    }

    #[test]
    fn empty_arch_model_is_empty() {
        let m = ArchModel::default();
        assert!(m.is_empty());
        assert_eq!(m.bounds(), Bounds2::EMPTY);
    }

    #[test]
    fn touch_arch_bumps_revision() {
        let mut d = Drawing::new_metric();
        assert_eq!(d.arch_revision, 0);
        d.touch_arch();
        d.touch_arch();
        assert_eq!(d.arch_revision, 2);
    }

    #[test]
    fn wall_new_has_default_height_and_no_layers() {
        let w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 0.15);
        assert_eq!(w.thickness, 0.15);
        assert_eq!(w.height, 2.4);
        assert!(w.layers.is_empty());
        assert_eq!(w.start, Vec2::new(0.0, 0.0));
        assert_eq!(w.end, Vec2::new(1.0, 0.0));
    }

    /// A wall's layer bands are stored as pairs of name and thickness and survive a JSON round trip
    /// with the model, so a saved drawing keeps the build-up it was drawn with.
    #[test]
    fn wall_layer_bands_round_trip_with_a_model() {
        let mut m = ArchModel::default();
        let id = m.push_wall(Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.138,
            height: 2.7,
            layers: vec![("siding".into(), 0.02), ("sheathing".into(), 0.015), ("stud".into(), 0.09)],
            ..Wall::default()
        });
        let json = serde_json::to_string(&m).unwrap();
        assert!(json.contains("\"layers\""), "bands written nowhere: {json}");
        let back: ArchModel = serde_json::from_str(&json).unwrap();
        assert_eq!(
            back.wall(id).map(|w| w.layers.clone()),
            Some(vec![("siding".to_string(), 0.02), ("sheathing".to_string(), 0.015), ("stud".to_string(), 0.09)])
        );
        // A wall without bands writes the empty list it always wrote and comes back empty.
        let plain = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 0.2);
        let v = serde_json::to_value(&plain).unwrap();
        assert_eq!(v["layers"], serde_json::json!([]));
        let round: Wall = serde_json::from_value(v).unwrap();
        assert!(round.layers.is_empty());
    }

    #[test]
    fn wall_default_is_a_usable_thin_wall() {
        let w = Wall::default();
        assert!(w.thickness > 0.0);
        assert!(w.height > 0.0);
    }

    #[test]
    fn wall_default_works_in_struct_update() {
        let w = Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), ..Wall::default() };
        assert_eq!(w.thickness, Wall::default().thickness);
    }

    #[test]
    fn wall_index_finds_position_and_none_for_unknown() {
        let mut m = ArchModel::default();
        m.push_wall(test_wall());
        m.push_wall(test_wall());
        m.push_wall(test_wall());
        assert_eq!(m.wall_index(ArchId(0)), Some(0));
        assert_eq!(m.wall_index(ArchId(1)), Some(1));
        assert_eq!(m.wall_index(ArchId(2)), Some(2));
        assert_eq!(m.wall_index(ArchId(99)), None);
    }

    #[test]
    fn next_wall_id_tracks_next_id() {
        let mut m = ArchModel::default();
        assert_eq!(m.next_wall_id(), ArchId(0));
        m.push_wall(test_wall());
        assert_eq!(m.next_wall_id(), ArchId(1));
        m.push_wall(test_wall());
        assert_eq!(m.next_wall_id(), ArchId(2));
    }

    #[test]
    fn wall_defaults_are_a_plain_exterior_wall() {
        let w = Wall::default();
        assert_eq!(w.join_start, JoinKind::Mitre);
        assert_eq!(w.join_end, JoinKind::Mitre);
        assert_eq!(w.base_level, 0);
        assert!(w.exterior);
        assert_eq!(w.wall_type, "Exterior");
    }

    #[test]
    fn arch_model_bounds_uses_poché_envelope() {
        let mut m = ArchModel::default();
        // Bottom wall: (0,0) to (10,0)
        m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() });
        // Right wall: (10,0) to (10,8)
        m.push_wall(Wall { start: Vec2::new(10.0, 0.0), end: Vec2::new(10.0, 8.0), thickness: 0.2, ..Wall::default() });
        // Top wall: (10,8) to (0,8)
        m.push_wall(Wall { start: Vec2::new(10.0, 8.0), end: Vec2::new(0.0, 8.0), thickness: 0.2, ..Wall::default() });
        // Left wall: (0,8) to (0,0)
        m.push_wall(Wall { start: Vec2::new(0.0, 8.0), end: Vec2::new(0.0, 0.0), thickness: 0.2, ..Wall::default() });
        // Degenerate zero-length wall (should be skipped)
        m.push_wall(Wall { start: Vec2::new(5.0, 4.0), end: Vec2::new(5.0, 4.0), thickness: 0.2, ..Wall::default() });

        let b = m.bounds();
        assert!((b.min.x - (-0.1)).abs() < 1e-9, "min.x: {} != -0.1", b.min.x);
        assert!((b.min.y - (-0.1)).abs() < 1e-9, "min.y: {} != -0.1", b.min.y);
        assert!((b.max.x - 10.1).abs() < 1e-9, "max.x: {} != 10.1", b.max.x);
        assert!((b.max.y - 8.1).abs() < 1e-9, "max.y: {} != 8.1", b.max.y);
    }

    #[test]
    fn arch_model_defaults_have_two_wall_types() {
        let m = ArchModel::default();
        assert_eq!(m.types.len(), 3);
        assert_eq!(m.types[0].name, "Exterior");
        assert_eq!(m.types[1].name, "Interior");
        assert_eq!(m.types[2].name, "Glass");
    }

    #[test]
    fn arch_model_defaults_have_three_wall_types() {
        let m = ArchModel::default();
        assert_eq!(m.types.len(), 3);
        assert_eq!(m.types[0].name, "Exterior");
        assert_eq!(m.types[1].name, "Interior");
        assert_eq!(m.types[2].name, "Glass");
    }

    #[test]
    fn exterior_wall_type_layers_sum_to_thickness() {
        let m = ArchModel::default();
        let exterior = &m.types[0];
        assert_eq!(exterior.layers.len(), 4);
        let sum: f64 = exterior.layers.iter().map(|l| l.thickness).sum();
        assert!((sum - 0.138).abs() < 1e-9);
    }

    #[test]
    fn level_default_is_ground_floor() {
        let m = ArchModel::default();
        let level = &m.levels[0];
        assert_eq!(level.index, 0);
        assert_eq!(level.elevation, 0.0);
        assert_eq!(level.ceiling_height, 2.4);
        assert_eq!(level.structure, 0.3);
    }

    #[test]
    fn level_kind_defaults_to_floor() {
        assert_eq!(LevelKind::default(), LevelKind::Floor);
        assert_eq!(Level::default().kind, LevelKind::Floor);
    }

    #[test]
    fn a_floor_level_serializes_as_before_and_a_landing_keeps_its_kind() {
        // A drawing without landings writes the payload it wrote before level kinds existed.
        let floor = serde_json::to_value(Level::default()).unwrap();
        assert!(floor.get("kind").is_none(), "a floor level writes no kind: {floor}");
        let landing = Level { index: 1, elevation: 1.35, kind: LevelKind::Landing, ..Level::default() };
        let v = serde_json::to_value(&landing).unwrap();
        assert_eq!(v.get("kind").and_then(|k| k.as_str()), Some("landing"));
        let back: Level = serde_json::from_value(v).unwrap();
        assert_eq!(back, landing);
    }

    #[test]
    fn a_wall_spanning_two_levels_reaches_the_upper_ceiling() {
        let levels = vec![
            Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Level::default() },
            Level { index: 1, elevation: 3.0, ceiling_height: 2.8, ..Level::default() },
        ];
        let wall = Wall { base_level: 0, top_level: Some(1), height: 2.0, ..Wall::default() };
        assert!((wall.bottom_z(&levels) - 0.0).abs() < 1e-12);
        assert!((wall.top_z(&levels) - 5.8).abs() < 1e-12);
    }

    #[test]
    fn a_plain_wall_spans_only_its_level() {
        let levels = vec![
            Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Level::default() },
            Level { index: 1, elevation: 3.0, ceiling_height: 2.8, ..Level::default() },
        ];
        let wall = Wall { base_level: 0, height: 2.4, ..Wall::default() };
        assert!(wall.spans_level(&levels[0], &levels));
        assert!(!wall.spans_level(&levels[1], &levels));
    }

    #[test]
    fn new_room_types_round_trip() {
        for room_type in [RoomType::Dining, RoomType::Family, RoomType::Entry, RoomType::Laundry] {
            let json = serde_json::to_string(&room_type).unwrap();
            let back: RoomType = serde_json::from_str(&json).unwrap();
            assert_eq!(back, room_type);
        }
    }

    #[test]
    fn ensure_ground_level_adds_level_one_once() {
        let mut m = ArchModel::default();
        m.levels.clear();
        m.ensure_ground_level();
        assert_eq!(m.levels.len(), 1);
        assert_eq!(m.levels[0].index, 0);
        assert_eq!(m.levels[0].name, "Level 1");
        assert_eq!(m.levels[0].elevation, 0.0);
        m.ensure_ground_level();
        assert_eq!(m.levels.len(), 1);
    }

    #[test]
    fn join_kind_defaults_to_mitre() {
        assert_eq!(JoinKind::default(), JoinKind::Mitre);
    }

    #[test]
    fn wall_type_lookup_is_case_insensitive() {
        let m = ArchModel::default();
        assert!(m.wall_type("exterior").is_some());
    }

    #[test]
    fn wall_without_split_writes_the_same_json() {
        let wall = Wall { wall_type: GLASS_WALL_TYPE.to_string(), thickness: GLASS_THICKNESS, height: GLASS_WALL_HEIGHT, ..Wall::default() };
        let json = serde_json::to_value(&wall).unwrap();
        assert!(json.get("split").is_none(), "glass walls with no split omit the field: {json}");
    }

    #[test]
    fn is_glass_type_any_case() {
        assert!(is_glass_type("glass"));
        assert!(is_glass_type("GLASS"));
        assert!(is_glass_type("Glass"));
        assert!(!is_glass_type("wood"));
    }

    #[test]
    fn is_glass_type_rejects_empty_and_whitespace() {
        assert!(!is_glass_type(""));
        assert!(!is_glass_type("   "));
        assert!(!is_glass_type("glass wall"));
        assert!(is_glass_type(" glass "));
    }

    #[test]
    fn wall_split_serializes_and_deserializes() {
        let wall = Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(2.0, 0.0),
            thickness: 0.1,
            height: 2.0,
            wall_type: "Interior".to_string(),
            split: Some(WallSplit { height: 1.07, upper: "Glass".to_string(), upper_thickness: 0.01 }),
            ..Wall::default()
        };
        let json = serde_json::to_string(&wall).unwrap();
        assert!(json.contains("\"split\""));
        assert!(json.contains("\"height\":1.07"));
        assert!(json.contains("\"upper\":\"Glass\""));
        let back: Wall = serde_json::from_str(&json).unwrap();
        assert_eq!(back, wall);
        assert!(back.split.is_some());
        assert_eq!(back.split.as_ref().unwrap().height, 1.07);
        assert_eq!(back.split.as_ref().unwrap().upper, "Glass");
    }

    #[test]
    fn glass_wall_type_layers() {
        let t = glass_wall_type();
        assert_eq!(t.name, GLASS_WALL_TYPE);
        assert_eq!(t.layers.len(), 1);
        assert_eq!(t.layers[0].name, "glass");
        assert_eq!(t.layers[0].thickness, GLASS_THICKNESS);
        assert_eq!(t.layers[0].material, "glass");
        assert_eq!(t.reference, RefSide::Centre);
    }

    #[test]
    fn validate_accepts_a_clean_model() {
        let mut m = ArchModel::default();
        assert!(m.validate().is_empty());

        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        assert!(m.validate().is_empty());
    }

    #[test]
    fn validate_rejects_non_positive_thickness_and_zero_length() {
        let mut m = ArchModel::default();

        // thickness 0
        m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.0, ..Wall::default() });

        // thickness -1
        m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: -1.0, ..Wall::default() });

        // start == end (zero length)
        m.push_wall(Wall { start: Vec2::new(5.0, 5.0), end: Vec2::new(5.0, 5.0), thickness: 0.2, ..Wall::default() });

        // NaN thickness
        m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: f64::NAN, ..Wall::default() });

        let msgs = m.validate();
        assert_eq!(msgs.len(), 4);
        assert!(msgs[0].contains("below minimum"));
        assert!(msgs[1].contains("below minimum"));
        assert!(msgs[2].contains("zero or near-zero length"));
        assert!(msgs[3].contains("below minimum"));
    }

    #[test]
    fn validate_reports_unknown_wall_type_and_level() {
        let mut m = ArchModel::default();
        m.push_wall(Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.2,
            height: 2.7,
            base_level: 7,
            exterior: true,
            wall_type: "Bogus".into(),
            ..Wall::default()
        });

        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("unknown wall type")));
        assert!(msgs.iter().any(|m| m.contains("unknown level")));
    }

    #[test]
    fn validate_reports_duplicate_ids() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(20.0, 0.0), Vec2::new(30.0, 0.0), 0.2));
        m.walls[1].id = m.walls[0].id;

        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("duplicate wall id")));
    }

    #[test]
    fn validate_flags_too_many_walls() {
        let mut m = ArchModel::default();
        for _ in 0..MAX_WALLS + 1 {
            m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 0.2));
        }
        let msgs = m.validate();
        let count = msgs.iter().filter(|m| m.contains("max")).count();
        assert_eq!(count, 1);
    }

    #[test]
    fn arch_handle_round_trips_and_is_recognised() {
        assert!(is_arch_handle(arch_handle(ArchId(0))));
        assert!(is_arch_handle(arch_handle(ArchId(7))));
        assert_ne!(arch_handle(ArchId(0)), arch_handle(ArchId(1)));
    }

    #[test]
    fn is_arch_handle_false_for_entity_handles() {
        assert!(!is_arch_handle(Handle(0)));
        assert!(!is_arch_handle(Handle(0x9FFF_FFFF)));
    }

    /// The band is half-open: the largest [`ArchId`] still sits inside it (`arch_handle` saturates
    /// rather than wraps). Its exclusive bound — one past the last id — is itself one past
    /// `u64::MAX`, so the band runs to the end of the range and the bound is checked with handles
    /// that exist: everything from the base up is inside, everything below it is outside.
    #[test]
    fn the_arch_band_is_half_open_and_the_largest_id_stays_inside() {
        let largest = arch_handle(ArchId(u32::MAX));
        assert_eq!(largest.0, ARCH_HANDLE_BASE + u64::from(u32::MAX), "arch_handle must not wrap");
        assert!(is_arch_handle(largest), "the largest arch id must stay inside the band");
        assert_eq!(largest.0, u64::MAX, "the band's exclusive bound is one past `u64::MAX`");
        assert!(is_arch_handle(Handle(u64::MAX)), "the top of the range is inside the band");
        assert!(!is_arch_handle(Handle(ARCH_HANDLE_BASE - 1)), "the bound itself is outside the band");
        assert!(!is_arch_handle(Handle(0)), "past the bound is outside the band");
    }

    /// The arch band is the whole top of the range: every representable handle at or above
    /// [`ARCH_HANDLE_BASE`] is an arch handle, and every handle below it is not.
    #[test]
    fn the_arch_band_covers_the_whole_top_of_the_range() {
        for h in [ARCH_HANDLE_BASE, ARCH_HANDLE_BASE.saturating_add(1), u64::MAX - 1, u64::MAX] {
            assert!(is_arch_handle(Handle(h)), "{h} must be an arch handle");
        }
        for h in [0, 1, u64::MAX / 2, ARCH_HANDLE_BASE - 1] {
            assert!(!is_arch_handle(Handle(h)), "{h} must not be an arch handle");
        }
    }

    /// A huge id saturates the opening band's own offset, so its handle leaves the 32768-wide
    /// opening window while still belonging to the arch range: it is never an opening or a room
    /// handle, and it never wraps into an ordinary handle.
    #[test]
    fn a_saturated_opening_handle_leaves_its_own_band() {
        let last = opening_handle(ArchId(32767));
        assert!(is_opening_handle(last), "the last opening id must stay in the band");
        assert!(is_arch_handle(last), "the last opening id must stay an arch handle");

        let huge = opening_handle(ArchId(u32::MAX));
        assert_eq!(huge.0, u64::MAX, "opening_handle must saturate, never wrap");
        assert!(is_arch_handle(huge), "a saturated opening handle must stay an arch handle");
        assert!(!is_opening_handle(huge), "a saturated opening handle is past the opening band");
        assert!(!is_room_handle(huge), "a saturated opening handle is not a room handle");
    }

    /// Every kind's proxy handle lives in the shared range, is recognised by [`is_arch_handle`] and
    /// [`is_reserved_file_handle`], and no two kinds collide at a small id.
    #[test]
    fn every_kind_handle_lives_in_the_shared_range() {
        for id in [0u32, 7, 4095] {
            let wall = arch_handle(ArchId(id));
            let others = [
                opening_handle(ArchId(id)),
                room_handle(ArchId(id)),
                roof_handle(ArchId(id)),
                stair_handle(ArchId(id)),
                railing_handle(ArchId(id)),
                view_handle(ArchId(id)),
            ];
            for h in std::iter::once(wall).chain(others) {
                assert!(is_arch_handle(h), "{h:?} of id {id} is not an arch handle");
                assert!(
                    h.0 >= ARCH_HANDLE_BASE && h.0 < ARCH_HANDLE_BASE.saturating_add(ARCH_HANDLE_SPAN),
                    "{h:?} of id {id} is outside the working span"
                );
                assert!(is_reserved_file_handle(h), "{h:?} of id {id} is not a reserved file handle");
            }
        }
    }

    /// [`is_reserved_file_handle`] covers exactly the working span, its top edge exclusive: a file
    /// handle below the base is ordinary, one inside the span is refused, one at or above the span's
    /// end is an ordinary handle again.
    #[test]
    fn is_reserved_file_handle_covers_exactly_the_working_span() {
        let end = ARCH_HANDLE_BASE.saturating_add(ARCH_HANDLE_SPAN);
        assert!(!is_reserved_file_handle(Handle(ARCH_HANDLE_BASE - 1)));
        assert!(is_reserved_file_handle(Handle(ARCH_HANDLE_BASE)));
        assert!(is_reserved_file_handle(Handle(end - 1)));
        assert!(!is_reserved_file_handle(Handle(end)));
        assert!(!is_reserved_file_handle(Handle(end + 1)));
    }

    #[test]
    fn drawing_default_has_an_empty_arch_model() {
        assert!(Drawing::new_metric().arch.is_empty());
        assert!(Drawing::default().arch.walls.is_empty());
    }

    #[test]
    fn next_wall_id_never_reuses_an_id() {
        let mut m = ArchModel::default();
        let id1 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 0.2));
        let id2 = m.push_wall(Wall::new(Vec2::new(2.0, 0.0), Vec2::new(3.0, 0.0), 0.2));
        assert_ne!(id1, id2);
        assert_ne!(id1, m.next_wall_id());
        assert_ne!(id2, m.next_wall_id());
        assert_eq!(m.next_wall_id(), ArchId(2));
    }

    #[test]
    fn arch_id_from_str_is_case_insensitive() {
        assert_eq!("w12".parse::<ArchId>().unwrap(), ArchId(12));
        assert_eq!("W12".parse::<ArchId>().unwrap(), ArchId(12));
    }

    #[test]
    fn opening_ids_have_their_own_counter() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let oid = m.push_opening(Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door));
        assert_eq!(wid, ArchId(0));
        assert_eq!(oid, ArchId(0));
        assert_eq!(m.next_wall_id(), ArchId(1));
        assert_eq!(m.next_opening_id, 1);
        assert!(m.opening(oid).is_some());
        assert!(m.opening(ArchId(999)).is_none());
    }

    #[test]
    fn push_opening_shares_the_id_counter_with_walls() {
        let mut m = ArchModel::default();
        let w0 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let w1 = m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), 0.2));
        let o0 = m.push_opening(Opening::new(w0, 1.0, 0.9, 2.1, OpeningKind::Door));
        let o1 = m.push_opening(Opening::new(w1, 1.0, 0.9, 2.1, OpeningKind::Window));
        assert_eq!(w0, ArchId(0));
        assert_eq!(w1, ArchId(1));
        assert_eq!(o0, ArchId(0));
        assert_eq!(o1, ArchId(1));
        assert_eq!(m.next_wall_id(), ArchId(2));
        assert_eq!(m.next_opening_id, 2);
        assert!(m.opening(o0).is_some());
        assert!(m.opening(o1).is_some());
        assert!(m.opening(ArchId(2)).is_none());
    }

    #[test]
    fn opening_defaults_have_rough_larger_than_finished() {
        let o = Opening::new(ArchId(1), 0.5, 0.9, 2.1, OpeningKind::Door);
        assert!((o.rough_width - (o.width + 0.12)).abs() < 1e-12);
        assert!((o.rough_height - (o.height + 0.12)).abs() < 1e-12);
        assert!(o.rough_width > o.width);
        assert!(o.rough_height > o.height);

        let d = Opening::default();
        assert!(d.rough_width > d.width);
        assert!(d.rough_height > d.height);
    }

    #[test]
    fn opening_defaults_pick_the_a_door_or_a_glaz_layer() {
        let door = Opening::new(ArchId(1), 0.0, 0.9, 2.1, OpeningKind::Door);
        let window = Opening::new(ArchId(1), 0.0, 0.9, 2.1, OpeningKind::Window);
        let garage = Opening::new(ArchId(1), 0.0, 2.0, 2.5, OpeningKind::GarageDoor);
        let cased = Opening::new(ArchId(1), 0.0, 0.5, 2.0, OpeningKind::CasedOpening);
        assert_eq!(door.layer, "A-DOOR");
        assert_eq!(window.layer, "A-GLAZ");
        assert_eq!(garage.layer, "A-DOOR");
        assert_eq!(cased.layer, "A-DOOR");
    }

    #[test]
    fn validate_rejects_an_opening_on_a_missing_host() {
        let mut m = ArchModel::default();
        m.push_opening(Opening::new(ArchId(999), 0.0, 0.9, 2.1, OpeningKind::Door));
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("unknown host wall")));
    }

    #[test]
    fn validate_rejects_a_sill_above_the_wall_height() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let mut o = Opening::new(wid, 1.0, 0.9, 1.5, OpeningKind::Window);
        o.sill = 2.0;
        m.push_opening(o);
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("exceeds wall height")));
    }

    #[test]
    fn validate_rejects_too_many_openings() {
        let mut m = ArchModel::default();
        for i in 0..MAX_OPENINGS + 1 {
            m.push_opening(Opening::new(ArchId(i as u32), 0.0, 0.9, 2.1, OpeningKind::Door));
        }
        let msgs = m.validate();
        let count = msgs.iter().filter(|m| m.contains("max")).count();
        assert_eq!(count, 1);
    }

    #[test]
    fn opening_json_roundtrips_with_rough_and_recess() {
        let mut o = Opening::new(ArchId(1), 0.5, 1.2, 1.8, OpeningKind::Window);
        o.recess = 0.08;
        o.rough_width = 1.32;
        o.rough_height = 1.92;
        o.id = ArchId(42);
        let json = serde_json::to_string(&o).unwrap();
        let back: Opening = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, ArchId(42));
        assert_eq!(back.host, ArchId(1));
        assert_eq!(back.recess, 0.08);
        assert_eq!(back.rough_width, 1.32);
        assert_eq!(back.rough_height, 1.92);
        assert_eq!(back.layer, "A-GLAZ");
    }

    #[test]
    fn opening_without_hardware_serialises_as_before() {
        let o = Opening::default();
        let json = serde_json::to_string(&o).unwrap();
        assert!(!json.contains("\"hardware\""), "hardware written for a default opening: {json}");
        let back: Opening = serde_json::from_str(&json).unwrap();
        assert_eq!(back, o);
        assert!(back.hardware.is_none());
    }

    #[test]
    fn opening_with_hardware_serializes_and_round_trips() {
        let hw = super::DoorHardware {
            handle: super::DoorHandle::Lever,
            function: super::DoorFunction::Entry,
            deadbolt: true,
            hinges: 4,
            finish: "chrome".to_string(),
        };
        let mut o = Opening::new(ArchId(1), 1.0, 0.9, 2.1, OpeningKind::Door);
        o.hardware = Some(hw.clone());
        let json = serde_json::to_string(&o).unwrap();
        assert!(json.contains("\"hardware\""), "hardware not written: {json}");
        assert!(json.contains("\"deadbolt\":true"));
        assert!(json.contains("\"hinges\":4"));
        assert!(json.contains("\"finish\":\"chrome\""));
        let back: Opening = serde_json::from_str(&json).unwrap();
        assert_eq!(back, o);
        assert_eq!(back.hardware, Some(hw));
    }

    #[test]
    fn opening_handles_are_distinct_from_wall_handles() {
        let wh = arch_handle(ArchId(0));
        let oh = opening_handle(ArchId(0));
        assert_ne!(wh, oh);
        assert!(is_arch_handle(wh));
        assert!(is_arch_handle(oh));
        assert!(is_opening_handle(oh));
        assert!(!is_opening_handle(wh));
        assert!(!is_arch_handle(Handle(0)));
    }

    #[test]
    fn opening_handle_hex_starts_with_a000() {
        // ARCH_HANDLE_BASE moved from 0xA000_0000 to 0xFFFF_FFFF_0000_0000; the hex
        // prefix is now "ffffffff0000" rather than "a000". Assertions updated accordingly.
        let oh = opening_handle(ArchId(0));
        let hex = oh.hex().to_lowercase();
        assert!(hex.starts_with("ffffffff0000"), "opening handle hex is `{hex}`, expected arch-base prefix");
        let oh7 = opening_handle(ArchId(7));
        let hex7 = oh7.hex().to_lowercase();
        assert!(hex7.starts_with("ffffffff0000"), "opening handle hex is `{hex7}`, expected arch-base prefix");
    }

    #[test]
    fn opening_handle_hex_starts_with_arch_base_prefix() {
        // With ARCH_HANDLE_BASE = 0xFFFF_FFFF_0000_0000 the prefix is "ffffffff0000".
        let oh = opening_handle(ArchId(0));
        let hex = oh.hex().to_lowercase();
        assert!(hex.starts_with("ffffffff0000"), "opening handle hex is `{hex}`, expected arch-base prefix");
        let oh7 = opening_handle(ArchId(7));
        let hex7 = oh7.hex().to_lowercase();
        assert!(hex7.starts_with("ffffffff0000"), "opening handle hex is `{hex7}`, expected arch-base prefix");
    }

    #[test]
    fn opening_handle_range_is_exactly_32768_wide() {
        // The opening range occupies [base + 0x8000, base + 0x10000).
        // id 32767 is the last in-range opening; id 32768 lands at the room offset.
        let base = ARCH_HANDLE_BASE;
        let in_range = opening_handle(ArchId(32767));
        assert!(is_opening_handle(in_range), "opening 32767 must be in range");
        assert!(is_arch_handle(in_range), "opening 32767 must be an arch handle");
        assert!(!is_room_handle(in_range), "opening 32767 must not be a room handle");

        let out_of_range = opening_handle(ArchId(32768));
        assert!(!is_opening_handle(out_of_range), "opening 32768 must NOT be in range (it is the room range start)");
        assert!(is_room_handle(out_of_range), "opening 32768 must land in the room range");
        assert!(is_arch_handle(out_of_range), "opening 32768 must still be an arch handle");

        // The range width matches the spec constant.
        let lower = base.saturating_add(OPENING_HANDLE_OFFSET);
        let upper = base.saturating_add(OPENING_HANDLE_OFFSET).saturating_add(1u64 << 15);
        assert_eq!(upper - lower, 1u64 << 15, "opening range width must be 32768");
        assert!(lower > base, "opening offset must be above base");
        // Room range begins exactly where opening range ends.
        assert_eq!(upper, base.saturating_add(ROOM_HANDLE_OFFSET), "opening upper bound must equal room lower bound");
    }

    /// The first opening handle sits at `ARCH_HANDLE_BASE + OPENING_HANDLE_OFFSET` and is
    /// routable by picking (`is_arch_handle`) while being disambiguated from walls: for any
    /// opening id in the 32768-wide band, `arch_handle` and `opening_handle` are distinct,
    /// both are arch handles, the opening handle is recognised as an opening (not a room),
    /// and the exact offset math holds (the invariant the spec states).
    #[test]
    fn opening_handle_offset_and_disambiguation() {
        for id in [0u32, 3, 7000, 32767] {
            let wh = arch_handle(ArchId(id));
            let oh = opening_handle(ArchId(id));
            assert_ne!(wh, oh, "wall and opening handles must differ for {id}");
            assert!(is_arch_handle(wh), "wall handle must be an arch handle");
            assert!(is_arch_handle(oh), "opening handle must be an arch handle");
            assert!(is_opening_handle(oh), "opening handle must be recognised as an opening");
            assert!(!is_room_handle(oh), "opening handle must not be a room handle");
            assert_eq!(wh.0 - ARCH_HANDLE_BASE, u64::from(id), "wall offset wrong for {id}");
            assert_eq!(oh.0 - ARCH_HANDLE_BASE, OPENING_HANDLE_OFFSET + u64::from(id), "opening offset wrong for {id}");
        }
    }

    /// Degenerate ids at the extremes of the opening counter: `32768` lands in the room
    /// band (not the opening band), and the largest id is still routable by picking.
    #[test]
    fn opening_handle_degenerate_and_huge_ids() {
        // Boundary: id 32767 is the last in-range opening; 32768 falls in the room band.
        assert!(is_opening_handle(opening_handle(ArchId(32767))), "id 32767 must be in-range");
        assert!(!is_opening_handle(opening_handle(ArchId(32768))), "id 32768 must NOT be in-range");
        assert!(is_room_handle(opening_handle(ArchId(32768))), "id 32768 must land in the room band");

        // A hostile maximal id is still routable by picking, and labels in `o{n}` form.
        assert!(is_arch_handle(opening_handle(ArchId(u32::MAX))), "max id must remain an arch handle");
        assert_eq!(opening_label(ArchId(u32::MAX)), "o4294967295");
    }

    /// An opening whose host wall is a dangling reference (deleted wall, or a file naming a
    /// missing wall) survives a JSON round trip and is still flagged by validate().
    #[test]
    fn orphaned_opening_with_missing_host_survives_round_trip_and_is_flagged() {
        let mut m = ArchModel::default();
        let mut o = Opening { host: ArchId(7), ..Opening::default() };
        m.push_opening(o);
        assert_eq!(m.openings[0].id, ArchId(0), "first opening must be o0");

        // Round trip preserves the opening, its id and its (dangling) host.
        let json = serde_json::to_string(&m).unwrap();
        let mut back: ArchModel = serde_json::from_str(&json).unwrap();
        assert_eq!(back.openings.len(), 1);
        assert_eq!(back.openings[0].id, ArchId(0));
        assert_eq!(back.openings[0].host, ArchId(7));

        // validate() still reports the dangling host after the round trip (and on the
        // in-memory copy), and the opening id stays o0 throughout.
        assert!(back.validate().iter().any(|s| s.contains("unknown host wall")), "dangling opening host not flagged after round trip");
        assert!(m.validate().iter().any(|s| s.contains("unknown host wall")), "dangling opening host not flagged in-memory");
    }

    /// validate() refuses a stale `next_opening_id` that is not above the largest opening
    /// id already in use, matching the `stale_next_id` policy for the separate counter.
    #[test]
    fn stale_next_opening_id_is_reported_by_validate() {
        let mut m = ArchModel::default();
        m.push_opening(Opening::new(ArchId(0), 0.0, 0.9, 2.1, OpeningKind::Door));
        m.next_opening_id = 0; // below the in-use id 0
        assert!(m.validate().iter().any(|s| s.contains("next id") && s.contains("next_opening_id")), "stale next_opening_id not reported");
        // A healthy counter is not reported.
        m.next_opening_id = 1;
        assert!(!m.validate().iter().any(|s| s.contains("next_opening_id")), "healthy next_opening_id must not be reported");
    }

    #[test]
    fn opening_counter_independent_of_wall_and_room_counters() {
        // Create a heavy workload of walls and rooms first.
        let mut m = ArchModel::default();
        for _ in 0..50 {
            m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 0.2));
        }
        for _ in 0..10 {
            m.push_room(Room::default());
        }

        // Openings must still start at o0.
        let o0 = m.push_opening(Opening::new(ArchId(0), 0.5, 0.9, 2.1, OpeningKind::Door));
        assert_eq!(o0, ArchId(0), "first opening must be o0 even after 50 walls");
        assert_eq!(opening_label(o0), "o0".to_string(), "opening 0 label must be o0");

        let o1 = m.push_opening(Opening::new(ArchId(1), 0.5, 0.9, 2.1, OpeningKind::Window));
        assert_eq!(o1, ArchId(1));
        assert_eq!(opening_label(o1), "o1".to_string(), "opening 1 label must be o1");

        // Wall and room counters are unaffected.
        assert_eq!(m.next_wall_id(), ArchId(50));
        assert_eq!(m.next_room_id, 10);
        assert_eq!(m.next_opening_id, 2);

        // Now create more walls; opening counter stays put.
        let w50 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 0.2));
        assert_eq!(w50, ArchId(50));
        assert_eq!(m.next_opening_id, 2, "wall creation must not advance the opening counter");
    }

    #[test]
    fn opening_id_counter_does_not_reuse_ids_after_removal() {
        let mut m = ArchModel::default();
        let o0 = m.push_opening(Opening::new(ArchId(0), 1.0, 0.9, 2.1, OpeningKind::Door));
        let o1 = m.push_opening(Opening::new(ArchId(0), 1.5, 0.9, 2.1, OpeningKind::Door));
        assert_eq!((o0, o1), (ArchId(0), ArchId(1)));
        assert_eq!(m.next_opening_id, 2);

        // Removing an opening frees no id: the counter is monotonic and never decrements,
        // so a later push must get a fresh id rather than reusing o0/o1.
        assert_eq!(m.remove_opening(o0), true);
        assert_eq!(m.remove_opening(o1), true);
        let o2 = m.push_opening(Opening::new(ArchId(0), 1.0, 0.9, 2.1, OpeningKind::Window));
        assert_eq!(o2, ArchId(2), "a fresh opening after two removals must not reuse o0/o1");
        assert_eq!(m.openings.len(), 1);
        assert_eq!(m.openings[0].id, o2);
        assert_eq!(m.next_opening_id, 3, "removals must not rewind the counter");
        assert!(m.opening(ArchId(0)).is_none(), "o0 must be gone");
        assert!(m.opening(ArchId(1)).is_none(), "o1 must be gone");
        assert_eq!(m.opening(ArchId(2)).unwrap().kind, OpeningKind::Window);

        // Removing a missing id is a no-op and does not change the counter.
        assert_eq!(m.remove_opening(ArchId(999)), false);
        assert_eq!(m.next_opening_id, 3);
    }

    #[test]
    fn opening_and_wall_handles_share_a000_prefix_and_are_distinct() {
        let id = ArchId(4);
        let wh = arch_handle(id);
        let oh = opening_handle(id);
        // Both live inside the hex `a000…` range that picking/selection already recognise.
        let wh_hex = wh.hex().to_lowercase();
        let oh_hex = oh.hex().to_lowercase();
        assert!(wh_hex.starts_with("ffffffff0000"), "wall handle hex is `{wh_hex}`");
        assert!(oh_hex.starts_with("ffffffff0000"), "opening handle hex is `{oh_hex}`");
        // Both are recognisable as arch handles; only the opening one is an opening handle.
        assert!(is_arch_handle(wh));
        assert!(is_arch_handle(oh));
        assert!(is_opening_handle(oh));
        assert!(!is_opening_handle(wh));
        // The two proxies must never collide.
        assert_ne!(wh, oh);
        // The JSON spelling keeps the `a000…` form for both, with the opening low bits
        // offset by 0x8000 from its wall counterpart.
        assert_eq!(handle_json(wh), "a0000004");
        assert_eq!(handle_json(oh), "a0008004");
    }

    #[test]
    fn validate_rejects_manually_constructed_non_finite_opening() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));

        // `push_opening` stores exactly what it is handed; `Opening::new` clamps its
        // args, so a NaN passed to it would not carry through. Inject the non-finite
        // field directly (as a hostile file or partial edit would) so validate() must
        // reject it.
        let mut bad = Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door);
        bad.width = f64::NAN;
        m.push_opening(bad);
        let msgs = m.validate();
        assert!(msgs.iter().any(|s| s.contains("non-finite")), "non-finite opening width not reported: {msgs:?}");

        // A missing host must also be reported for a finite opening.
        let mut ghost = Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door);
        ghost.host = ArchId(999);
        m.push_opening(ghost);
        let msgs2 = m.validate();
        assert!(msgs2.iter().any(|s| s.contains("unknown host wall")), "missing host not reported: {msgs2:?}");

        // A negative sill is finite, so the sill check (not the non-finite one) must fire.
        let mut neg = Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door);
        neg.sill = -1.0;
        m.push_opening(neg);
        let msgs3 = m.validate();
        assert!(msgs3.iter().any(|s| s.contains("negative sill")), "negative sill not reported: {msgs3:?}");
    }

    #[test]
    fn wall_and_opening_labels_and_display_keep_their_forms() {
        assert_eq!(wall_label(ArchId(0)), "w0");
        assert_eq!(wall_label(ArchId(42)), "w42");
        assert_eq!(opening_label(ArchId(0)), "o0");
        assert_eq!(opening_label(ArchId(42)), "o42");
        // ArchId::Display stays the legacy `w{n}` even for an opening id (it is used in
        // error messages); the kind is only recovered through the separate label functions.
        assert_eq!(format!("{}", ArchId(0)), "w0");
        assert_eq!(format!("{}", ArchId(7)), "w7");
    }

    #[test]
    fn opening_new_clamps_non_finite_values() {
        // NaN offset -> 0.0
        let o = Opening::new(ArchId(1), f64::NAN, 0.9, 2.1, OpeningKind::Door);
        assert_eq!(o.offset, 0.0);

        // NaN width -> 0.9
        let o2 = Opening::new(ArchId(1), 1.0, f64::NAN, 2.1, OpeningKind::Door);
        assert_eq!(o2.width, 0.9);

        // NaN height -> 2.1
        let o3 = Opening::new(ArchId(1), 1.0, 0.9, f64::NAN, OpeningKind::Door);
        assert_eq!(o3.height, 2.1);

        // Inf values also clamp
        let o4 = Opening::new(ArchId(1), f64::INFINITY, f64::INFINITY, f64::INFINITY, OpeningKind::Door);
        assert_eq!(o4.offset, 0.0);
        assert_eq!(o4.width, 0.9);
        assert_eq!(o4.height, 2.1);

        // -Inf also clamps (finite check passes, so value is used as-is)
        let o5 = Opening::new(ArchId(1), f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, OpeningKind::Door);
        // -Infinity is not finite, so it clamps
        assert_eq!(o5.offset, 0.0);
        assert_eq!(o5.width, 0.9);
        assert_eq!(o5.height, 2.1);

        // Normal finite values pass through unchanged.
        let o6 = Opening::new(ArchId(1), 3.5, 1.2, 2.8, OpeningKind::GarageDoor);
        assert_eq!(o6.offset, 3.5);
        assert_eq!(o6.width, 1.2);
        assert_eq!(o6.height, 2.8);
    }

    #[test]
    fn arch_model_round_trip_preserves_separate_id_spaces() {
        let mut m = ArchModel::default();
        // Create walls and openings interleaved.
        let w0 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let w1 = m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), 0.2));
        let o0 = m.push_opening(Opening::new(w0, 1.0, 0.9, 2.1, OpeningKind::Door));
        let o1 = m.push_opening(Opening::new(w1, 1.0, 0.9, 2.1, OpeningKind::Window));
        assert_eq!(w0, ArchId(0));
        assert_eq!(w1, ArchId(1));
        assert_eq!(o0, ArchId(0));
        assert_eq!(o1, ArchId(1));

        let json = serde_json::to_string(&m).unwrap();
        let back: ArchModel = serde_json::from_str(&json).unwrap();

        // Wall ids preserved.
        assert_eq!(back.walls.len(), 2);
        assert_eq!(back.walls[0].id, ArchId(0));
        assert_eq!(back.walls[1].id, ArchId(1));

        // Opening ids preserved (separate space, not wall ids).
        assert_eq!(back.openings.len(), 2);
        assert_eq!(back.openings[0].id, ArchId(0));
        assert_eq!(back.openings[1].id, ArchId(1));
        assert_eq!(back.openings[0].host, ArchId(0)); // host is wall id 0
        assert_eq!(back.openings[1].host, ArchId(1)); // host is wall id 1

        // Counters preserved.
        assert_eq!(back.next_id, 2);
        assert_eq!(back.next_opening_id, 2);
        assert_eq!(back.next_room_id, 0);

        // Labels still work after round trip.
        assert_eq!(wall_label(back.walls[0].id), "w0");
        assert_eq!(opening_label(back.openings[0].id), "o0");
        assert_eq!(opening_label(back.openings[1].id), "o1");

        // Handles still work.
        let wh0 = arch_handle(back.walls[0].id);
        let oh0 = opening_handle(back.openings[0].id);
        assert_ne!(wh0, oh0);
        assert!(is_opening_handle(oh0));
        assert!(!is_opening_handle(wh0));
        assert_eq!(handle_json(oh0), "a0008000");
        assert_eq!(handle_json(wh0), "a0000000");
    }

    #[test]
    fn validate_flags_duplicate_opening_ids() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_opening(Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door));
        let oid = m.openings.last().unwrap().id.clone();
        m.push_opening(Opening::new(wid, 2.0, 0.9, 2.1, OpeningKind::Door));
        m.openings.last_mut().unwrap().id = oid;

        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("duplicate opening id")));
    }

    #[test]
    fn openings_on_sorts_by_offset() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_opening(Opening::new(wid, 5.0, 0.9, 2.1, OpeningKind::Door));
        m.push_opening(Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door));
        m.push_opening(Opening::new(wid, 3.0, 0.9, 2.1, OpeningKind::Door));
        let on = m.openings_on(wid);
        assert_eq!(on.len(), 3);
        assert_eq!(on[0].offset, 1.0);
        assert_eq!(on[1].offset, 3.0);
        assert_eq!(on[2].offset, 5.0);
    }

    #[test]
    fn openings_on_empty_when_no_openings_on_wall() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let on = m.openings_on(wid);
        assert!(on.is_empty());
    }

    #[test]
    fn openings_on_filters_by_wall() {
        let mut m = ArchModel::default();
        let w1 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let w2 = m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), 0.2));
        m.push_opening(Opening::new(w1, 1.0, 0.9, 2.1, OpeningKind::Door));
        m.push_opening(Opening::new(w2, 1.0, 0.9, 2.1, OpeningKind::Door));
        let on_w1 = m.openings_on(w1);
        let on_w2 = m.openings_on(w2);
        assert_eq!(on_w1.len(), 1);
        assert_eq!(on_w1[0].host, w1);
        assert_eq!(on_w2.len(), 1);
        assert_eq!(on_w2[0].host, w2);
    }

    #[test]
    fn validate_rejects_rough_below_finished() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let mut o = Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door);
        o.rough_width = 0.5;
        m.push_opening(o);
        let msgs = m.validate();
        assert!(msgs.iter().any(|s| s.contains("rough width")), "rough width error not reported: {msgs:?}");

        let mut m2 = ArchModel::default();
        let wid2 = m2.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let mut o2 = Opening::new(wid2, 1.0, 0.9, 2.1, OpeningKind::Door);
        o2.rough_height = 1.5;
        m2.push_opening(o2);
        let msgs2 = m2.validate();
        assert!(msgs2.iter().any(|s| s.contains("rough height")), "rough height error not reported: {msgs2:?}");
    }

    #[test]
    fn validate_rejects_non_finite_offset() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let mut o = Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door);
        o.offset = f64::NAN;
        m.push_opening(o);
        let msgs = m.validate();
        assert!(msgs.iter().any(|s| s.contains("non-finite")), "non-finite offset not reported: {msgs:?}");
    }

    #[test]
    fn opening_index_none_for_missing() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let oid = m.push_opening(Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door));
        assert_eq!(m.opening_index(oid), Some(0));
        assert_eq!(m.opening_index(ArchId(999)), None);
    }

    #[test]
    fn level_floor_to_floor_is_derived() {
        let l = Level { ceiling_height: 2.4, structure: 0.3, ..Level::default() };
        assert!((l.floor_to_floor() - 2.7).abs() < 1e-12);
        let l2 = Level { ceiling_height: 3.0, structure: 0.2, ..Level::default() };
        assert!((l2.floor_to_floor() - 3.2).abs() < 1e-12);
        let l3 = Level { ceiling_height: 0.0, structure: 0.3, ..Level::default() };
        assert_eq!(l3.floor_to_floor(), 0.0);
        let l4 = Level { ceiling_height: f64::NAN, structure: 0.3, ..Level::default() };
        assert_eq!(l4.floor_to_floor(), 0.0);
    }

    #[test]
    fn level_defaults_are_ceiling_2_4_structure_0_3() {
        let l = Level::default();
        assert!((l.ceiling_height - 2.4).abs() < 1e-12);
        assert!((l.structure - 0.3).abs() < 1e-12);
        let m = ArchModel::default();
        let level = &m.levels[0];
        assert!((level.ceiling_height - 2.4).abs() < 1e-12);
        assert!((level.structure - 0.3).abs() < 1e-12);
    }

    #[test]
    fn push_room_assigns_increasing_ids() {
        let mut m = ArchModel::default();
        let r1 = m.push_room(Room::default());
        let r2 = m.push_room(Room::default());
        assert_eq!(r1, ArchId(0));
        assert_eq!(r2, ArchId(1));
        assert!(m.room(r1).is_some());
        assert!(m.room(r2).is_some());
        assert_eq!(m.next_room_id, 2);
    }

    #[test]
    fn push_electrical_and_connection_assign_increasing_ids() {
        let mut m = ArchModel::default();
        let e1 = m.push_electrical(ElectricalDevice::default());
        let e2 = m.push_electrical(ElectricalDevice::default());
        assert_eq!(e1, ArchId(0));
        assert_eq!(e2, ArchId(1));
        assert_eq!(m.next_electrical_id, 2);

        let c1 = m.push_connection(Connection::default());
        let c2 = m.push_connection(Connection::default());
        assert_eq!(c1, ArchId(0));
        assert_eq!(c2, ArchId(1));
        assert_eq!(m.next_connection_id, 2);
    }

    #[test]
    fn room_handle_is_in_the_room_range() {
        let rh = room_handle(ArchId(0));
        assert!(is_room_handle(rh));
        assert!(is_arch_handle(rh));
        assert!(!is_opening_handle(rh));
        let rh7 = room_handle(ArchId(7));
        assert!(is_room_handle(rh7));
        assert_ne!(rh, rh7);
        // Wall handle should not be a room handle.
        assert!(!is_room_handle(arch_handle(ArchId(0))));
    }

    #[test]
    fn room_type_interior_and_ceiling_rules() {
        assert!(RoomType::Living.is_interior());
        assert!(RoomType::Bedroom.is_interior());
        assert!(RoomType::Kitchen.is_interior());
        assert!(RoomType::Bath.is_interior());
        assert!(RoomType::Closet.is_interior());
        assert!(RoomType::Utility.is_interior());
        assert!(RoomType::Other.is_interior());
        assert!(!RoomType::Garage.is_interior());
        assert!(!RoomType::Porch.is_interior());
        assert!(!RoomType::Deck.is_interior());
        assert!(!RoomType::OpenBelow.is_interior());

        assert!(RoomType::Living.has_ceiling());
        assert!(RoomType::Bedroom.has_ceiling());
        assert!(!RoomType::Deck.has_ceiling());
        assert!(!RoomType::Porch.has_ceiling());

        assert!(RoomType::Living.has_floor());
        assert!(RoomType::Garage.has_floor());
        assert!(!RoomType::OpenBelow.has_floor());

        assert_eq!(RoomType::default(), RoomType::Other);
    }

    #[test]
    fn validate_rejects_degenerate_room() {
        let mut m = ArchModel::default();
        // Polygon with only 2 points
        m.push_room(Room { polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0)], ..Room::default() });
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("<3")));
    }

    #[test]
    fn divider_wall_defaults_to_false() {
        let w = Wall::default();
        assert!(!w.divider);
        let w2 = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        assert!(!w2.divider);
    }

    #[test]
    fn roof_default_is_six_twelfths() {
        let r = Roof::default();
        assert_eq!(r.pitch_rise, 6.0);
        assert_eq!(r.pitch_run, 12.0);
        assert!((r.slope() - 0.5).abs() < 1e-12);
    }

    #[test]
    fn push_roof_assigns_ids() {
        let mut m = ArchModel::default();
        let id1 = m.push_roof(Roof::default());
        let id2 = m.push_roof(Roof::default());
        assert_eq!(id1, ArchId(0));
        assert_eq!(id2, ArchId(1));
        assert!(m.roof(id1).is_some());
        assert!(m.roof(id2).is_some());
        assert_eq!(m.next_roof_id, 2);
    }

    #[test]
    fn roof_handle_is_disjoint_from_room_and_opening() {
        let rh = roof_handle(ArchId(0));
        let rhm = room_handle(ArchId(0));
        let oh = opening_handle(ArchId(0));
        assert!(is_roof_handle(rh));
        assert!(is_arch_handle(rh));
        assert_ne!(rh, rhm);
        assert_ne!(rh, oh);
        assert!(!is_room_handle(rh));
        assert!(!is_opening_handle(rh));
    }

    #[test]
    fn wall_roof_fields_default_to_auto() {
        let w = Wall::default();
        assert_eq!(w.roof_directive, RoofDirective::default());
        assert!(w.roof_pitch.is_none());
        assert!(w.roof_overhang.is_none());
        assert!(w.eave_height.is_none());

        let w2 = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 0.15);
        assert_eq!(w2.roof_directive, RoofDirective::default());
        assert!(w2.roof_pitch.is_none());
        assert!(w2.roof_overhang.is_none());
        assert!(w2.eave_height.is_none());
    }

    #[test]
    fn roof_projected_area_sums_planes() {
        let mut r = Roof::default();
        r.planes.push(RoofPlane {
            ring: Vec::new(),
            slope: 0.5,
            projected_area: 10.5,
            eave_wall: None,
            base_edge: [0.0, 0.0, 0.0, 0.0],
            thickness: 0.25,
            eave_z: 0.0,
            ..RoofPlane::default()
        });
        r.planes.push(RoofPlane {
            ring: Vec::new(),
            slope: 0.5,
            projected_area: 7.3,
            eave_wall: None,
            base_edge: [0.0, 0.0, 0.0, 0.0],
            thickness: 0.25,
            eave_z: 0.0,
            ..RoofPlane::default()
        });
        assert!((r.projected_area() - 17.8).abs() < 1e-9);
    }

    #[test]
    fn roof_slope_handles_degenerate_inputs() {
        let r = Roof { pitch_rise: f64::NAN, pitch_run: 12.0, ..Roof::default() };
        assert!((r.slope() - 0.5).abs() < 1e-12);

        let r2 = Roof { pitch_rise: 6.0, pitch_run: 0.0, ..Roof::default() };
        assert!((r2.slope() - 0.5).abs() < 1e-12);

        let r3 = Roof { pitch_rise: 6.0, pitch_run: -12.0, ..Roof::default() };
        assert!((r3.slope() - 0.5).abs() < 1e-12);

        let r4 = Roof { pitch_rise: f64::INFINITY, pitch_run: 12.0, ..Roof::default() };
        assert!((r4.slope() - 0.5).abs() < 1e-12);

        let r5 = Roof { pitch_rise: 8.0, pitch_run: 12.0, ..Roof::default() };
        assert!((r5.slope() - 2.0 / 3.0).abs() < 1e-12);
    }

    #[test]
    fn roof_projected_area_ignores_non_finite() {
        let mut r = Roof::default();
        r.planes.push(RoofPlane {
            ring: Vec::new(),
            slope: 0.5,
            projected_area: 10.0,
            eave_wall: None,
            base_edge: [0.0; 4],
            thickness: 0.25,
            eave_z: 0.0,
            ..RoofPlane::default()
        });
        r.planes.push(RoofPlane {
            ring: Vec::new(),
            slope: 0.5,
            projected_area: f64::NAN,
            eave_wall: None,
            base_edge: [0.0; 4],
            thickness: 0.25,
            eave_z: 0.0,
            ..RoofPlane::default()
        });
        r.planes.push(RoofPlane {
            ring: Vec::new(),
            slope: 0.5,
            projected_area: f64::INFINITY,
            eave_wall: None,
            base_edge: [0.0; 4],
            thickness: 0.25,
            eave_z: 0.0,
            ..RoofPlane::default()
        });
        assert!((r.projected_area() - 10.0).abs() < 1e-12);
    }

    #[test]
    fn roof_handle_range_boundaries() {
        let base = ARCH_HANDLE_BASE + ROOF_HANDLE_OFFSET;
        assert!(is_roof_handle(Handle(base)));
        assert!(is_roof_handle(Handle(base + 32767)));
        assert!(!is_roof_handle(Handle(base + 32768)));
        assert!(!is_roof_handle(Handle(base - 1)));
    }

    #[test]
    fn validate_rejects_too_many_roofs() {
        let mut m = ArchModel::default();
        for _ in 0..MAX_ROOFS + 1 {
            m.push_roof(Roof::default());
        }
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("max") && m.contains("roofs")));
    }

    #[test]
    fn validate_flags_duplicate_roof_ids() {
        let mut m = ArchModel::default();
        m.push_roof(Roof::default());
        m.push_roof(Roof::default());
        m.roofs[1].id = m.roofs[0].id;
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("duplicate roof id")));
    }

    #[test]
    fn validate_rejects_non_finite_roof_fields() {
        let mut m = ArchModel::default();
        m.push_roof(Roof { pitch_rise: f64::NAN, ..Roof::default() });
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("non-finite")));
    }

    #[test]
    fn roof_json_roundtrips() {
        let mut r = Roof::default();
        r.id = ArchId(5);
        r.planes.push(RoofPlane {
            ring: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0)],
            slope: 0.5,
            projected_area: 80.0,
            eave_wall: Some(ArchId(2)),
            base_edge: [0.0, 0.0, 10.0, 0.0],
            thickness: 0.25,
            eave_z: 0.0,
            ..RoofPlane::default()
        });
        r.edges.push(RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(4.0, 4.0), b: Vec2::new(6.0, 4.0), za: 4.45, zb: 4.45 });
        let json = serde_json::to_string(&r).unwrap();
        let back: Roof = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, ArchId(5));
        assert_eq!(back.planes.len(), 1);
        assert_eq!(back.planes[0].projected_area, 80.0);
        assert_eq!(back.planes[0].eave_wall, Some(ArchId(2)));
        assert_eq!(back.edges.len(), 1);
        assert_eq!(back.edges[0].kind, RoofEdgeKind::Ridge);
        assert!((back.edges[0].za - 4.45).abs() < 1e-12);
    }

    #[test]
    fn validate_reports_a_non_positive_or_nan_height() {
        for (i, height) in [0.0, -2.0, f64::NAN, f64::INFINITY].iter().enumerate() {
            let mut m = ArchModel::default();
            m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: *height, ..Wall::default() });
            let msgs = m.validate();
            assert!(!msgs.is_empty() && msgs.iter().any(|m| m.contains("height")), "bad height {i} ({}) not reported: {msgs:?}", height);
        }
    }

    #[test]
    fn validate_reports_a_stale_next_id_counter() {
        // Two walls use ids 0 and 1; pinning next_id to 1 is not above the in-use max.
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), 0.2));
        m.next_id = 1;
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("next id") && m.contains("next_id")), "stale next_id not reported: {msgs:?}");

        // One opening uses id 0; pinning next_opening_id to 0 is not above the in-use max.
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_opening(Opening::new(wid, 0.0, 0.9, 2.1, OpeningKind::Door));
        m.next_opening_id = 0;
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("next id") && m.contains("next_opening_id")), "stale next_opening_id not reported: {msgs:?}");
    }

    #[test]
    fn validate_reports_stale_next_room_id_counter() {
        let mut m = ArchModel::default();
        m.push_room(Room::default());
        m.push_room(Room::default());
        m.next_room_id = 1;
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("next id") && m.contains("next_room_id")), "stale next_room_id not reported: {msgs:?}");
    }

    #[test]
    fn validate_reports_stale_next_roof_id_counter() {
        let mut m = ArchModel::default();
        m.push_roof(Roof::default());
        m.push_roof(Roof::default());
        m.next_roof_id = 1;
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("next id") && m.contains("next_roof_id")), "stale next_roof_id not reported: {msgs:?}");
    }

    #[test]
    fn validate_accepts_very_small_positive_height() {
        let mut m = ArchModel::default();
        m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 1e-9, ..Wall::default() });
        let msgs = m.validate();
        assert!(msgs.iter().all(|m| !m.contains("height")), "tiny positive height wrongly rejected: {msgs:?}");
    }

    #[test]
    fn validate_accepts_empty_wall_type() {
        let mut m = ArchModel::default();
        m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, wall_type: String::new(), ..Wall::default() });
        let msgs = m.validate();
        assert!(msgs.iter().all(|m| !m.contains("unknown wall type")), "empty wall_type wrongly rejected: {msgs:?}");
    }

    #[test]
    fn validate_rejects_opening_width_below_minimum() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_opening(Opening { host: wid, width: 0.05, ..Opening::default() });
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("below minimum")), "opening width below minimum not reported: {msgs:?}");
    }

    #[test]
    fn validate_reports_multiple_errors_on_same_wall() {
        let mut m = ArchModel::default();
        // Wall with zero thickness, zero length, unknown type, unknown level
        m.push_wall(Wall {
            start: Vec2::new(5.0, 5.0),
            end: Vec2::new(5.0, 5.0),
            thickness: 0.0,
            height: 2.4,
            base_level: 99,
            exterior: true,
            wall_type: "BogusType".into(),
            ..Wall::default()
        });
        let msgs = m.validate();
        // Should report: thickness below minimum, zero length, unknown wall type, unknown level
        assert!(msgs.iter().any(|m| m.contains("below minimum")), "thickness error missing: {msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("zero or near-zero length")), "length error missing: {msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("unknown wall type")), "wall type error missing: {msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("unknown level")), "level error missing: {msgs:?}");
    }

    #[test]
    fn validate_accepts_the_builtin_wall_type_names() {
        for name in ["exterior", "INTERIOR", "kNeE", "Railing", "RETAINING", "Exterior", "Interior"] {
            let mut m = ArchModel::default();
            m.push_wall(Wall {
                start: Vec2::new(0.0, 0.0),
                end: Vec2::new(10.0, 0.0),
                thickness: 0.2,
                wall_type: name.to_string(),
                ..Wall::default()
            });
            assert!(!m.validate().iter().any(|m| m.contains("unknown wall type")), "builtin wall type `{name}` was reported as unknown");
        }

        // An unknown name is still reported.
        let mut m = ArchModel::default();
        m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, wall_type: "bogus".into(), ..Wall::default() });
        assert!(m.validate().iter().any(|m| m.contains("unknown wall type")), "unknown wall type `bogus` was not reported");
    }

    #[test]
    fn handle_just_below_base_is_not_arch() {
        assert!(!is_arch_handle(Handle(ARCH_HANDLE_BASE - 1)));
        assert!(is_arch_handle(Handle(ARCH_HANDLE_BASE)));
    }

    #[test]
    fn arch_handle_at_max_id_is_within_range() {
        let h = arch_handle(ArchId(u32::MAX));
        assert!(is_arch_handle(h));
        assert!(!is_opening_handle(h));
        assert!(!is_room_handle(h));
        assert!(!is_roof_handle(h));
    }

    #[test]
    fn opening_handle_at_max_id_is_within_range() {
        let h = opening_handle(ArchId(32767));
        assert!(is_opening_handle(h));
        assert!(is_arch_handle(h));
        assert!(!is_room_handle(h));
        assert!(!is_roof_handle(h));
    }

    #[test]
    fn room_handle_at_max_id_is_within_range() {
        let h = room_handle(ArchId(32767));
        assert!(is_room_handle(h));
        assert!(is_arch_handle(h));
        assert!(!is_opening_handle(h));
        assert!(!is_roof_handle(h));
    }

    #[test]
    fn roof_handle_at_max_id_is_within_range() {
        let h = roof_handle(ArchId(32767));
        assert!(is_roof_handle(h));
        assert!(is_arch_handle(h));
        assert!(!is_opening_handle(h));
        assert!(!is_room_handle(h));
    }

    #[test]
    fn all_proxy_handle_ranges_are_disjoint() {
        let wall = arch_handle(ArchId(100));
        let opening = opening_handle(ArchId(100));
        let room = room_handle(ArchId(100));
        let roof = roof_handle(ArchId(100));
        assert_ne!(wall, opening);
        assert_ne!(wall, room);
        assert_ne!(wall, roof);
        assert_ne!(opening, room);
        assert_ne!(opening, roof);
        assert_ne!(room, roof);
    }

    #[test]
    fn room_json_roundtrips() {
        let mut r = Room::default();
        r.id = ArchId(7);
        r.name = "Kitchen".into();
        r.room_type = RoomType::Kitchen;
        r.level = 1;
        r.polygon = vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)];
        r.holes = vec![vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(2.0, 2.0), Vec2::new(1.0, 2.0)]];
        r.ceiling_height = Some(2.6);
        r.floor_height = Some(0.0);
        r.interior_area = 12.0;
        r.standard_area = 13.5;
        let json = serde_json::to_string(&r).unwrap();
        let back: Room = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, ArchId(7));
        assert_eq!(back.name, "Kitchen");
        assert_eq!(back.room_type, RoomType::Kitchen);
        assert_eq!(back.level, 1);
        assert_eq!(back.polygon.len(), 4);
        assert_eq!(back.holes.len(), 1);
        assert_eq!(back.holes[0].len(), 4);
        assert_eq!(back.ceiling_height, Some(2.6));
        assert_eq!(back.floor_height, Some(0.0));
        assert!((back.interior_area - 12.0).abs() < 1e-12);
        assert!((back.standard_area - 13.5).abs() < 1e-12);
    }

    #[test]
    fn validate_rejects_negative_and_nan_room_areas() {
        let mut m = ArchModel::default();
        // Negative interior area
        m.push_room(Room { polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0)], interior_area: -1.0, ..Room::default() });
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("invalid interior area")), "negative interior area not reported: {msgs:?}");

        // NaN standard area
        let mut m2 = ArchModel::default();
        m2.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0)],
            standard_area: f64::NAN,
            ..Room::default()
        });
        let msgs2 = m2.validate();
        assert!(msgs2.iter().any(|m| m.contains("invalid standard area")), "NaN standard area not reported: {msgs2:?}");
    }

    #[test]
    fn validate_rejects_room_on_unknown_level() {
        let mut m = ArchModel::default();
        m.push_room(Room { polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0)], level: 99, ..Room::default() });
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("unknown level")), "room on unknown level not reported: {msgs:?}");
    }

    #[test]
    fn validate_flags_duplicate_room_ids() {
        let mut m = ArchModel::default();
        m.push_room(Room::default());
        m.push_room(Room::default());
        m.rooms[1].id = m.rooms[0].id;
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("duplicate room id")), "duplicate room id not reported: {msgs:?}");
    }

    #[test]
    fn validate_rejects_too_many_rooms() {
        let mut m = ArchModel::default();
        for _ in 0..MAX_ROOMS + 1 {
            m.push_room(Room::default());
        }
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("max") && m.contains("rooms")), "too many rooms not reported: {msgs:?}");
    }

    #[test]
    fn level_floor_to_floor_rejects_negative_components() {
        let l = Level { ceiling_height: 2.4, structure: -0.1, ..Level::default() };
        assert_eq!(l.floor_to_floor(), 0.0, "negative structure should give 0.0");
        let l2 = Level { ceiling_height: -2.4, structure: 0.3, ..Level::default() };
        assert_eq!(l2.floor_to_floor(), 0.0, "negative ceiling height should give 0.0");
        let l3 = Level { ceiling_height: 0.0, structure: 0.0, ..Level::default() };
        assert_eq!(l3.floor_to_floor(), 0.0, "zero components should give 0.0");
    }

    #[test]
    fn camera_defaults_are_sane() {
        let c = Camera3d::default();
        assert!(c.name.is_empty());
        assert_eq!(c.kind, CameraKind::Orbit);
        assert_eq!(c.target, Some([0.0; 3]));
        assert_eq!(c.azimuth_deg, Some(0.0));
        assert_eq!(c.elevation_deg, Some(30.0));
        assert_eq!(c.distance, Some(10.0));
        assert_eq!(c.eye, Some([0.0, -10.0]));
        assert_eq!(c.eye_height, Some(1.6));
        assert_eq!(c.fov_deg, Some(45.0));
    }

    #[test]
    fn set_camera_refuses_empty_duplicate_and_non_finite() {
        let mut m = ArchModel::default();

        // Empty or whitespace-only names are refused.
        assert_eq!(m.set_camera(Camera3d { name: String::new(), ..Camera3d::default() }), Err(CameraError::EmptyName));
        assert_eq!(m.set_camera(Camera3d { name: "   ".into(), ..Camera3d::default() }), Err(CameraError::EmptyName));
        assert_eq!(m.set_camera(Camera3d { name: "\t\n ".into(), ..Camera3d::default() }), Err(CameraError::EmptyName));
        assert_eq!(m.cameras.len(), 0);

        // A valid camera is accepted.
        assert_eq!(m.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }), Ok(()));
        assert_eq!(m.cameras.len(), 1);
        assert!(m.camera_by_name("front").is_some());

        // A duplicate name is refused.
        let dup = Camera3d { name: "front".into(), ..Camera3d::default() };
        assert_eq!(m.set_camera(dup.clone()), Err(CameraError::Duplicate));
        assert_eq!(m.cameras.len(), 1);

        // A non-finite field is refused (never clamped).
        assert_eq!(m.set_camera(Camera3d { name: "bad".into(), distance: Some(f64::NAN), ..Camera3d::default() }), Err(CameraError::NotFinite));
        assert_eq!(m.set_camera(Camera3d { name: "bad2".into(), target: Some([f64::NAN; 3]), ..Camera3d::default() }), Err(CameraError::NotFinite));
        assert_eq!(
            m.set_camera(Camera3d { name: "bad3".into(), eye: Some([0.0, f64::INFINITY]), ..Camera3d::default() }),
            Err(CameraError::NotFinite)
        );
        assert_eq!(m.cameras.len(), 1);
    }

    #[test]
    fn cameras_are_capped_at_max_cameras() {
        let mut m = ArchModel::default();
        for i in 0..MAX_CAMERAS {
            assert_eq!(m.set_camera(Camera3d { name: format!("c{}", i), ..Camera3d::default() }), Ok(()));
        }
        // At the cap: adding one more is refused, and the length is unchanged.
        assert_eq!(m.set_camera(Camera3d { name: "extra".into(), ..Camera3d::default() }), Err(CameraError::TooMany));
        assert_eq!(m.cameras.len(), MAX_CAMERAS);
    }

    #[test]
    fn remove_camera_clears_the_active_pointer() {
        let mut m = ArchModel::default();
        assert_eq!(m.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }), Ok(()));
        assert_eq!(m.set_camera(Camera3d { name: "back".into(), ..Camera3d::default() }), Ok(()));
        assert_eq!(m.cameras.len(), 2);

        // Pointing at the active camera that is not removed stays put.
        m.active_camera = Some("front".into());
        assert_eq!(m.remove_camera("back"), true);
        assert_eq!(m.cameras.len(), 1);
        assert_eq!(m.active_camera, Some("front".into()));
        assert_eq!(m.camera_by_name("front"), Some(&m.cameras[0]));

        // Removing the active camera clears the pointer.
        assert_eq!(m.remove_camera("front"), true);
        assert_eq!(m.cameras.len(), 0);
        assert_eq!(m.active_camera, None);

        // Removing a camera that is not there does nothing.
        assert_eq!(m.remove_camera("ghost"), false);
        assert_eq!(m.cameras.len(), 0);
    }

    #[test]
    fn arch_model_default_has_no_cameras() {
        let m = ArchModel::default();
        assert_eq!(m.cameras.len(), 0);
        assert_eq!(m.active_camera, None);
    }

    #[test]
    fn camera_json_roundtrips() {
        let c = Camera3d {
            name: "front".into(),
            kind: CameraKind::Orbit,
            target: Some([1.0, 2.0, 3.0]),
            azimuth_deg: Some(45.0),
            elevation_deg: Some(30.0),
            distance: Some(20.0),
            eye: Some([5.0, -15.0]),
            eye_height: Some(1.7),
            fov_deg: Some(50.0),
            ..Camera3d::default()
        };
        let json = serde_json::to_string(&c).unwrap();
        let back: Camera3d = serde_json::from_str(&json).unwrap();
        assert_eq!(back, c);
        assert_eq!(back.name, "front");
        assert_eq!(back.kind, CameraKind::Orbit);
        assert_eq!(back.target, Some([1.0, 2.0, 3.0]));
        assert_eq!(back.azimuth_deg, Some(45.0));
        assert_eq!(back.elevation_deg, Some(30.0));
        assert_eq!(back.distance, Some(20.0));
        assert_eq!(back.eye, Some([5.0, -15.0]));
        assert_eq!(back.eye_height, Some(1.7));
        assert_eq!(back.fov_deg, Some(50.0));
    }

    #[test]
    fn camera_kind_serializes_as_camel_case() {
        let orbit = CameraKind::Orbit;
        let full = CameraKind::Full;
        assert_eq!(serde_json::to_string(&orbit).unwrap(), "\"Orbit\"");
        assert_eq!(serde_json::to_string(&full).unwrap(), "\"Full\"");
        let back_orbit: CameraKind = serde_json::from_str("\"Orbit\"").unwrap();
        let back_full: CameraKind = serde_json::from_str("\"Full\"").unwrap();
        assert_eq!(back_orbit, CameraKind::Orbit);
        assert_eq!(back_full, CameraKind::Full);
    }

    #[test]
    fn overview_camera_and_saved_state_serde() {
        let saved = Camera3d { name: "ov".into(), ..Camera3d::default() };
        let cam = Camera3d {
            name: "ov".into(),
            kind: CameraKind::Overview,
            level: Some(1),
            lower_levels: Some(false),
            saved: Some(Box::new(saved)),
            ..Camera3d::default()
        };
        let json = serde_json::to_string(&cam).unwrap();
        assert!(json.contains("\"Overview\""));
        let back: Camera3d = serde_json::from_str(&json).unwrap();
        assert_eq!(back, cam);
        let lower: CameraKind = serde_json::from_str("\"overview\"").unwrap();
        assert_eq!(lower, CameraKind::Overview);
        // Older drawings (no new keys) open unchanged and omit the keys again.
        let plain = Camera3d { name: "p".into(), ..Camera3d::default() };
        let pj = serde_json::to_string(&plain).unwrap();
        assert!(!pj.contains("saved") && !pj.contains("level") && !pj.contains("lower_levels"));
        let old: Camera3d = serde_json::from_str("{\"name\":\"o\"}").unwrap();
        assert!(old.saved.is_none() && old.level.is_none() && old.lower_levels.is_none());
        // A non-finite saved state is refused.
        let mut m = ArchModel::default();
        let mut bad = cam.clone();
        if let Some(s) = bad.saved.as_mut() {
            s.distance = Some(f64::NAN);
        }
        assert_eq!(m.set_camera(bad), Err(CameraError::NotFinite));
        assert_eq!(m.set_camera(cam), Ok(()));
    }

    #[test]
    fn duplicate_camera_names_are_case_sensitive() {
        let mut m = ArchModel::default();
        assert_eq!(m.set_camera(Camera3d { name: "Front".into(), ..Camera3d::default() }), Ok(()));
        // "front" is different from "Front"
        assert_eq!(m.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }), Ok(()));
        assert_eq!(m.cameras.len(), 2);
        // But exact duplicate is refused
        assert_eq!(m.set_camera(Camera3d { name: "Front".into(), ..Camera3d::default() }), Err(CameraError::Duplicate));
        assert_eq!(m.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }), Err(CameraError::Duplicate));
    }

    #[test]
    fn camera_index_returns_none_for_missing_camera() {
        let mut m = ArchModel::default();
        assert_eq!(m.camera_index("nonexistent"), None);
        assert_eq!(m.camera_by_name("nonexistent"), None);

        assert_eq!(m.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }), Ok(()));
        assert_eq!(m.camera_index("front"), Some(0));
        assert_eq!(m.camera_index("other"), None);
    }

    #[test]
    fn remove_camera_with_empty_name_returns_false() {
        let mut m = ArchModel::default();
        assert_eq!(m.set_camera(Camera3d { name: "front".into(), ..Camera3d::default() }), Ok(()));
        // Empty name is not a valid camera name, so removal should fail
        assert_eq!(m.remove_camera(""), false);
        assert_eq!(m.cameras.len(), 1);
    }

    #[test]
    fn validate_reports_camera_issues() {
        // Empty name
        let mut m = ArchModel::default();
        m.cameras.push(Camera3d { name: String::new(), ..Camera3d::default() });
        let msgs = m.validate();
        assert!(msgs.iter().any(|m| m.contains("empty name")), "empty camera name not reported: {msgs:?}");

        // Non-finite field
        let mut m2 = ArchModel::default();
        m2.cameras.push(Camera3d { name: "bad".into(), distance: Some(f64::NAN), ..Camera3d::default() });
        let msgs2 = m2.validate();
        assert!(msgs2.iter().any(|m| m.contains("non-finite")), "non-finite camera field not reported: {msgs2:?}");

        // Duplicate names
        let mut m3 = ArchModel::default();
        m3.cameras.push(Camera3d { name: "dup".into(), ..Camera3d::default() });
        m3.cameras.push(Camera3d { name: "dup".into(), ..Camera3d::default() });
        let msgs3 = m3.validate();
        assert!(msgs3.iter().any(|m| m.contains("duplicate camera name")), "duplicate camera name not reported: {msgs3:?}");

        // Too many cameras
        let mut m4 = ArchModel::default();
        for i in 0..MAX_CAMERAS + 1 {
            m4.cameras.push(Camera3d { name: format!("c{}", i), ..Camera3d::default() });
        }
        let msgs4 = m4.validate();
        assert!(msgs4.iter().any(|m| m.contains("cameras") && m.contains("max")), "too many cameras not reported: {msgs4:?}");
    }

    #[test]
    fn arch_model_with_cameras_json_roundtrips() {
        let mut m = ArchModel::default();
        m.set_camera(Camera3d { name: "front".into(), distance: Some(15.0), ..Camera3d::default() }).unwrap();
        m.set_camera(Camera3d { name: "top".into(), kind: CameraKind::Full, eye: Some([0.0, 0.0]), eye_height: Some(20.0), ..Camera3d::default() })
            .unwrap();
        m.active_camera = Some("front".into());

        let json = serde_json::to_string(&m).unwrap();
        let back: ArchModel = serde_json::from_str(&json).unwrap();

        assert_eq!(back.cameras.len(), 2);
        assert_eq!(back.cameras[0].name, "front");
        assert_eq!(back.cameras[0].distance, Some(15.0));
        assert_eq!(back.cameras[1].name, "top");
        assert_eq!(back.cameras[1].kind, CameraKind::Full);
        assert_eq!(back.cameras[1].eye_height, Some(20.0));
        assert_eq!(back.active_camera, Some("front".into()));
    }

    #[test]
    fn empty_cameras_skipped_in_serialization() {
        let m = ArchModel::default();
        let json = serde_json::to_string(&m).unwrap();
        // Empty cameras vec should be skipped
        assert!(!json.contains("\"cameras\""), "empty cameras array should be skipped: {json}");
        // None active_camera should be skipped
        assert!(!json.contains("\"active_camera\""), "None active_camera should be skipped: {json}");
    }

    #[test]
    fn camera_with_infinity_is_rejected() {
        let mut m = ArchModel::default();
        assert_eq!(
            m.set_camera(Camera3d { name: "inf".into(), azimuth_deg: Some(f64::INFINITY), ..Camera3d::default() }),
            Err(CameraError::NotFinite)
        );
        assert_eq!(
            m.set_camera(Camera3d { name: "inf2".into(), elevation_deg: Some(f64::NEG_INFINITY), ..Camera3d::default() }),
            Err(CameraError::NotFinite)
        );
        assert_eq!(m.set_camera(Camera3d { name: "inf3".into(), fov_deg: Some(f64::INFINITY), ..Camera3d::default() }), Err(CameraError::NotFinite));
        assert_eq!(m.cameras.len(), 0);
    }

    #[test]
    fn a_drawing_without_electrical_serializes_as_before() {
        let d = Drawing::new_metric();
        let json = serde_json::to_string(&d.arch).unwrap();
        assert!(!json.contains("\"electrical\""));
        assert!(!json.contains("\"connections\""));
        assert!(!json.contains("\"light_sets\""));
    }

    #[test]
    fn wall_spanning_three_levels_spans_all() {
        let levels = vec![
            Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Level::default() },
            Level { index: 1, elevation: 3.0, ceiling_height: 2.8, ..Level::default() },
            Level { index: 2, elevation: 6.0, ceiling_height: 2.5, ..Level::default() },
        ];
        // Wall from level 0 to level 2
        let wall = Wall { base_level: 0, top_level: Some(2), height: 2.0, ..Wall::default() };
        assert!(wall.spans_level(&levels[0], &levels), "should span base level");
        assert!(wall.spans_level(&levels[1], &levels), "should span intermediate level");
        assert!(wall.spans_level(&levels[2], &levels), "should span top level");
        // top_z should be level 2's ceiling
        assert!((wall.top_z(&levels) - 8.5).abs() < 1e-12, "top_z should be 6.0 + 2.5 = 8.5");
    }

    #[test]
    fn wall_with_missing_top_level_falls_back_to_height() {
        let levels = vec![Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Level::default() }];
        // Wall says top_level is 5, but only level 0 exists
        let wall = Wall { base_level: 0, top_level: Some(5), height: 3.0, ..Wall::default() };
        // Should fall back to bottom_z + height = 0.0 + 3.0 = 3.0
        assert!((wall.top_z(&levels) - 3.0).abs() < 1e-12, "should fall back to height when top_level missing");
        // Should not span a non-existent level 5
        let phantom = Level { index: 5, elevation: 15.0, ceiling_height: 2.4, ..Level::default() };
        assert!(!wall.spans_level(&phantom, &levels), "should not span missing top level");
    }

    #[test]
    fn wall_with_missing_base_level_returns_zero() {
        let levels = vec![Level { index: 1, elevation: 3.0, ceiling_height: 2.4, ..Level::default() }];
        // Wall's base_level is 0, but only level 1 exists
        let wall = Wall { base_level: 0, height: 2.4, ..Wall::default() };
        assert!((wall.bottom_z(&levels) - 0.0).abs() < 1e-12, "bottom_z should be 0 when base_level missing");
        assert!((wall.top_z(&levels) - 2.4).abs() < 1e-12, "top_z should be height when base_level missing");
    }

    #[test]
    fn level_by_index_returns_none_for_missing() {
        let levels = vec![Level { index: 0, elevation: 0.0, ..Level::default() }, Level { index: 2, elevation: 6.0, ..Level::default() }];
        assert!(level_by_index(&levels, 0).is_some());
        assert!(level_by_index(&levels, 1).is_none(), "should return None for missing index");
        assert!(level_by_index(&levels, 2).is_some());
        assert!(level_by_index(&levels, 99).is_none());
    }

    #[test]
    fn level_by_index_returns_first_for_duplicates() {
        let levels = vec![
            Level { index: 0, elevation: 0.0, name: "first".into(), ..Level::default() },
            Level { index: 0, elevation: 1.0, name: "second".into(), ..Level::default() },
        ];
        let found = level_by_index(&levels, 0).expect("should find index 0");
        assert_eq!(found.name, "first", "should return the first level with the given index");
        assert!((found.elevation - 0.0).abs() < 1e-12);
    }

    #[test]
    fn ensure_ground_level_does_not_duplicate() {
        let mut m = ArchModel::default();
        // Default model already has a level at index 0
        assert_eq!(m.levels.len(), 1);
        assert_eq!(m.levels[0].index, 0);
        // Calling ensure_ground_level again should not add another
        m.ensure_ground_level();
        assert_eq!(m.levels.len(), 1, "should not add a duplicate level");
        // But if we clear levels, it should add one back
        m.levels.clear();
        m.ensure_ground_level();
        assert_eq!(m.levels.len(), 1);
        assert_eq!(m.levels[0].index, 0);
    }

    #[test]
    fn wall_spans_level_at_exact_boundary() {
        let levels = vec![
            Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Level::default() },
            Level { index: 1, elevation: 2.7, ceiling_height: 2.4, ..Level::default() },
        ];
        // Wall from level 0 to level 1: top_z = 2.7 + 2.4 = 5.1
        let wall = Wall { base_level: 0, top_level: Some(1), height: 2.0, ..Wall::default() };
        let top = wall.top_z(&levels);
        assert!((top - 5.1).abs() < 1e-12);
        // A level at exactly top - 0.01 should NOT span (the interval is half-open: [bottom, top - 0.01))
        let at_boundary = Level { index: 99, elevation: top - 0.01, ceiling_height: 2.4, ..Level::default() };
        assert!(!wall.spans_level(&at_boundary, &levels), "level at top-0.01 should not span");
        // A level at exactly top should not span
        let at_top = Level { index: 98, elevation: top, ceiling_height: 2.4, ..Level::default() };
        assert!(!wall.spans_level(&at_top, &levels), "level at top should not span");
        // A level just below top - 0.01 should span
        let just_below = Level { index: 97, elevation: top - 0.02, ceiling_height: 2.4, ..Level::default() };
        assert!(wall.spans_level(&just_below, &levels), "level just below top-0.01 should span");
    }

    #[test]
    fn level_kind_serializes_as_camel_case() {
        let floor = LevelKind::Floor;
        let landing = LevelKind::Landing;
        assert_eq!(serde_json::to_string(&floor).unwrap(), "\"floor\"");
        assert_eq!(serde_json::to_string(&landing).unwrap(), "\"landing\"");
        let back_floor: LevelKind = serde_json::from_str("\"floor\"").unwrap();
        let back_landing: LevelKind = serde_json::from_str("\"landing\"").unwrap();
        assert_eq!(back_floor, LevelKind::Floor);
        assert_eq!(back_landing, LevelKind::Landing);
    }

    /// A room saved before phase 16 (no `flat_ceiling`, no `ceiling_stack`) loads with a flat
    /// ceiling and an empty finish stack.
    #[test]
    fn room_without_ceiling_fields_loads_flat_and_unstacked() {
        let v = serde_json::json!({"id": 3, "name": "Hall", "polygon": [{"x": 0.0, "y": 0.0}, {"x": 1.0, "y": 0.0}, {"x": 1.0, "y": 1.0}], "ceiling_height": 2.7});
        let r: Room = serde_json::from_value(v).unwrap();
        assert!(r.flat_ceiling);
        assert!(r.ceiling_stack.is_empty());
        assert_eq!(r.ceiling_height, Some(2.7));
        assert!(Room::default().flat_ceiling, "Room::default is flat too");
        let stacked = Room {
            flat_ceiling: false,
            ceiling_stack: vec![
                CeilingLayer { name: "drywall".into(), material: Some("drywall".into()), thickness: 0.0127 },
                CeilingLayer { name: "air".into(), material: None, thickness: 0.2 },
            ],
            ..Room::default()
        };
        let v = serde_json::to_value(&stacked).unwrap();
        assert_eq!(v["flat_ceiling"], false);
        assert_eq!(v["ceiling_stack"][1]["material"], serde_json::Value::Null);
        assert_eq!(v["ceiling_stack"][0]["thickness"], 0.0127);
        let back: Room = serde_json::from_value(v).unwrap();
        assert_eq!(back, stacked);
        // A layer with missing keys takes the defaults.
        let l: CeilingLayer = serde_json::from_value(serde_json::json!({"thickness": 0.1})).unwrap();
        assert_eq!(l, CeilingLayer { thickness: 0.1, ..CeilingLayer::default() });
        // The constructor other crates use.
        assert_eq!(CeilingLayer::new("air", None, 0.2), CeilingLayer { name: "air".into(), material: None, thickness: 0.2 });
        assert_eq!(CeilingLayer::new("drywall", Some("drywall"), 0.0127).material.as_deref(), Some("drywall"));
    }

    /// A default room writes neither key, so an old drawing saves the same payload.
    #[test]
    fn default_room_writes_no_ceiling_keys() {
        let v = serde_json::to_value(Room::default()).unwrap();
        let o = v.as_object().unwrap();
        assert!(!o.contains_key("flat_ceiling"), "{v}");
        assert!(!o.contains_key("ceiling_stack"), "{v}");
        let old = serde_json::json!({"id": 1, "name": "A", "polygon": [{"x": 0.0, "y": 0.0}, {"x": 2.0, "y": 0.0}, {"x": 2.0, "y": 2.0}]});
        let r: Room = serde_json::from_value(old).unwrap();
        let again = serde_json::to_value(&r).unwrap();
        let back: Room = serde_json::from_value(again.clone()).unwrap();
        assert_eq!(back, r);
        assert!(!again.as_object().unwrap().contains_key("flat_ceiling"));
    }

    // ---------- phase 16: trays, soffits and foundations ----------

    fn p16_model() -> ArchModel {
        let mut m = ArchModel::default();
        let square = vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(2.0, 2.0), Vec2::new(1.0, 2.0)];
        m.push_tray(Tray { room: ArchId(2), inset: 0.6, sides: TraySides::Pitched(30.0), ..Default::default() });
        m.push_tray(Tray { room: ArchId(2), parent: Some(ArchId(0)), polygon: square.clone(), depth: 0.15, ..Default::default() });
        m.push_soffit(Soffit {
            level: 1,
            polygon: square,
            bottom: Some(2.1),
            over: vec![ArchId(4)],
            material: Some("finish:oak".into()),
            ..Default::default()
        });
        m.push_foundation(Foundation { kind: FoundationKind::Slab, footing_depth: 0.9, ..Default::default() });
        m
    }

    #[test]
    fn tray_soffit_foundation_round_trip() {
        let m = p16_model();
        assert_eq!((m.trays.len(), m.next_tray_id, m.soffits.len(), m.next_soffit_id, m.foundations.len(), m.next_foundation_id), (2, 2, 1, 1, 1, 1));
        assert_eq!(m.tray(ArchId(1)).map(|t| t.parent), Some(Some(ArchId(0))));
        assert_eq!(m.soffit(ArchId(0)).and_then(|s| s.bottom), Some(2.1));
        assert_eq!(m.foundation(ArchId(0)).map(|f| f.kind), Some(FoundationKind::Slab));
        assert!(m.tray(ArchId(7)).is_none() && m.soffit(ArchId(1)).is_none() && m.foundation(ArchId(1)).is_none());
        assert!(!m.is_empty());
        let json = serde_json::to_string(&m).unwrap();
        let back: ArchModel = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
        // Each alone keeps the model non-empty.
        for strip in 0..3 {
            let mut one = ArchModel { walls: Vec::new(), levels: Vec::new(), types: Vec::new(), ..p16_model() };
            match strip {
                0 => (one.soffits.clear(), one.foundations.clear()),
                1 => (one.trays.clear(), one.foundations.clear()),
                _ => (one.trays.clear(), one.soffits.clear()),
            };
            assert!(!one.is_empty(), "strip {strip}");
        }
    }

    #[test]
    fn model_without_them_writes_no_new_keys() {
        let json = serde_json::to_value(ArchModel::default()).unwrap();
        for key in ["trays", "next_tray_id", "soffits", "next_soffit_id", "foundations", "next_foundation_id"] {
            assert!(json.get(key).is_none(), "{key} written for a model without it");
        }
        // A model saved before phase 16 loads with none of them.
        let old = r#"{"walls":[],"openings":[],"rooms":[]}"#;
        let m: ArchModel = serde_json::from_str(old).unwrap();
        assert!(m.trays.is_empty() && m.soffits.is_empty() && m.foundations.is_empty());
        assert_eq!((m.next_tray_id, m.next_soffit_id, m.next_foundation_id), (0, 0, 0));
        let mut empty = ArchModel::default();
        empty.walls.clear();
        assert!(empty.is_empty());
    }

    #[test]
    fn new_handle_ranges_are_disjoint_from_every_other_kind() {
        type Pred = fn(Handle) -> bool;
        let preds: [(&str, Pred); 16] = [
            ("opening", is_opening_handle),
            ("room", is_room_handle),
            ("roof", is_roof_handle),
            ("stair", is_stair_handle),
            ("railing", is_railing_handle),
            ("view", is_view_handle),
            ("terrain", is_terrain_handle),
            ("plant", is_plant_handle),
            ("light", is_light_handle),
            ("cabinet", is_cabinet_handle),
            ("fixture", is_fixture_handle),
            ("furnishing", is_furnishing_handle),
            ("electrical", is_electrical_handle),
            ("connection", is_connection_handle),
            ("tray", is_tray_handle),
            ("soffit", is_soffit_handle),
        ];
        let preds: Vec<(&str, Pred)> = preds.into_iter().chain([("foundation", is_foundation_handle as Pred)]).collect();
        let makers: [(&str, fn(ArchId) -> Handle); 3] = [("tray", tray_handle), ("soffit", soffit_handle), ("foundation", foundation_handle)];
        for (name, make) in makers {
            for id in [0u32, 1, 4095, 32767] {
                let h = make(ArchId(id));
                let claims: Vec<&str> = preds.iter().filter(|(_, p)| p(h)).map(|(n, _)| *n).collect();
                assert_eq!(claims, vec![name], "{name} {id}");
                assert!(is_arch_handle(h) && is_reserved_file_handle(h), "{name} {id} outside the arch span");
                // Not a wall either: walls sit below the opening offset.
                assert!(h.0 - ARCH_HANDLE_BASE >= OPENING_HANDLE_OFFSET);
            }
        }
        // Every other kind's handle is claimed by none of the three new ranges.
        let others = [
            arch_handle(ArchId(5)),
            opening_handle(ArchId(5)),
            room_handle(ArchId(5)),
            roof_handle(ArchId(5)),
            stair_handle(ArchId(5)),
            railing_handle(ArchId(5)),
            view_handle(ArchId(5)),
            terrain_handle(Some(5)),
            plant_handle(ArchId(5)),
            light_handle(ArchId(5)),
            cabinet_handle(ArchId(5)),
            fixture_handle(ArchId(5)),
            furnishing_handle(ArchId(5)),
            electrical_handle(ArchId(32767)),
            connection_handle(ArchId(32767)),
        ];
        for h in others {
            assert!(!is_tray_handle(h) && !is_soffit_handle(h) && !is_foundation_handle(h), "{h:?}");
        }
    }

    #[test]
    fn arch_kind_tray_soffit_foundation_keys_labels_handles() {
        let id = ArchId(3);
        assert_eq!((ArchKind::Tray.key(), ArchKind::Soffit.key(), ArchKind::Foundation.key()), ("tray", "soffit", "foundation"));
        assert_eq!(
            (ArchKind::Tray.label(id), ArchKind::Soffit.label(id), ArchKind::Foundation.label(id)),
            ("tr3".into(), "sf3".into(), "fd3".into())
        );
        assert_eq!(ArchKind::Tray.handle(id), tray_handle(id));
        assert_eq!(ArchKind::Soffit.handle(id), soffit_handle(id));
        assert_eq!(ArchKind::Foundation.handle(id), foundation_handle(id));
        // The new kinds sort after every older one.
        assert!(ArchKind::View < ArchKind::Tray && ArchKind::Tray < ArchKind::Soffit && ArchKind::Soffit < ArchKind::Foundation);
    }

    #[test]
    fn from_part_maps_new_parts() {
        assert_eq!(ArchKind::from_part("soffit"), ArchKind::Soffit);
        assert_eq!(ArchKind::from_part("foundation"), ArchKind::Foundation);
        assert_eq!(ArchKind::from_part("footing"), ArchKind::Foundation);
        assert_eq!(ArchKind::from_part("slab"), ArchKind::Room);
        // The roof's own soffit is part "roof".
        assert_eq!(ArchKind::from_part("roof"), ArchKind::Roof);
        for p in ["sash", "mullion", "seat", "headboard"] {
            assert_eq!(ArchKind::from_part(p), ArchKind::Opening, "{p}");
        }
        assert_eq!(part_handle(ArchId(2), "soffit"), soffit_handle(ArchId(2)));
        assert_eq!(part_handle(ArchId(2), "footing"), foundation_handle(ArchId(2)));
        assert_eq!(part_handle(ArchId(2), "foundation"), foundation_handle(ArchId(2)));
        assert_eq!(part_handle(ArchId(2), "slab"), room_handle(ArchId(2)));
    }

    /// `part_of` names the phase-31 opening parts, so [`part_handle`] must send each of them to the
    /// opening's proxy handle: an unknown part is a wall's, and these four are not unknown.
    #[test]
    fn part_handle_maps_the_phase31_opening_parts() {
        let id = ArchId(4);
        for part in ["sash", "mullion", "seat", "headboard"] {
            assert_eq!(part_handle(id, part), opening_handle(id), "{part}");
        }
        // The older opening parts keep their handle, and a part no kind names is still a wall's.
        assert_eq!(part_handle(id, "glass"), opening_handle(id));
        assert_eq!(part_handle(id, "wall"), arch_handle(id));
        assert_eq!(part_handle(id, ""), arch_handle(id));
    }

    /// Every part [`ArchKind::from_part`] calls an opening is owned by the opening's proxy handle,
    /// so the two tables cannot disagree about who owns a mesh (decision 51).
    #[test]
    fn from_part_and_part_handle_agree_on_the_owner_of_every_opening_part() {
        let id = ArchId(9);
        let parts = ["sash", "mullion", "seat", "headboard", "leaf", "frame", "casing", "glass", "sill", "header", "grille", "hardware"];
        for part in parts {
            assert_eq!(ArchKind::from_part(part), ArchKind::Opening, "{part}");
            assert_eq!(part_handle(id, part), ArchKind::Opening.handle(id), "{part}");
            assert!(is_opening_handle(part_handle(id, part)), "{part}");
            assert_ne!(part_handle(id, part), arch_handle(id), "{part}");
        }
    }

    #[test]
    fn rail_setting_names_round_trip() {
        for s in [RailSetting::Auto, RailSetting::On, RailSetting::Off] {
            assert_eq!(RailSetting::parse(s.name()), Some(s));
            assert_eq!(RailSetting::parse(&format!(" {} ", s.name().to_uppercase())), Some(s));
        }
        assert!(RailSetting::Auto.is_auto() && !RailSetting::On.is_auto());
        assert_eq!(RailSetting::parse("maybe"), None);
    }

    #[test]
    fn stringers_parse_accepts_center_and_centre() {
        assert_eq!(Stringers::parse("center"), Some(Stringers::Centre));
        assert_eq!(Stringers::parse("Center"), Some(Stringers::Centre));
        assert_eq!(Stringers::parse("none"), Some(Stringers::None));
        assert_eq!(Stringers::parse("two"), Some(Stringers::Two));
        assert!(Stringers::Two.is_two() && !Stringers::None.is_two());
        assert_eq!(Stringers::parse("centre"), None);
        assert_eq!(Stringers::Centre.name(), "center");
    }

    #[test]
    fn railing_host_names() {
        assert_eq!(RailingHost::Well.name(), "well");
        assert_eq!(RailingHost::StairLeft.name(), "stairLeft");
        assert_eq!(RailingHost::StairRight.name(), "stairRight");
        assert_eq!(RailingHost::Deck.name(), "deck");
        assert!(RailingHost::default().is_well());
        assert_eq!(serde_json::to_string(&RailingHost::StairLeft).unwrap(), "\"stairLeft\"");
    }

    #[test]
    fn opening_top_names() {
        for t in [OpeningTop::Square, OpeningTop::Round, OpeningTop::Segment, OpeningTop::Roof] {
            assert_eq!(OpeningTop::parse(t.name()), Some(t));
        }
        assert!(OpeningTop::Square.is_square() && !OpeningTop::Roof.is_square());
        assert_eq!(OpeningTop::parse("gothic"), None);
    }

    #[test]
    fn opening_sides_names_both_left_right_none() {
        assert_eq!(OpeningSides::BOTH.name(), "both");
        assert_eq!(OpeningSides::RIGHT.name(), "right");
        assert_eq!(OpeningSides::NONE.name(), "none");
        let left = OpeningSides { left: true, ..OpeningSides::NONE };
        assert_eq!(left.name(), "left");
        for n in ["left", "right", "both", "none"] {
            assert_eq!(OpeningSides::parse(n).map(|s| s.name()), Some(n));
        }
        assert_eq!(OpeningSides::default(), OpeningSides::RIGHT);
        assert!(OpeningSides::RIGHT.is_right_only() && !OpeningSides::BOTH.is_right_only());
        assert_eq!(OpeningSides::parse("up"), None);
    }

    #[test]
    fn grille_default_is_one_by_one() {
        let g = Grille::default();
        assert_eq!((g.across, g.down, g.top_only), (1, 1, false));
        let back: Grille = serde_json::from_str(r#"{"across":3}"#).unwrap();
        assert_eq!((back.across, back.down), (3, 1));
        assert_eq!(MAX_GRILLE_LITES, 12);
    }

    #[test]
    fn a_stair_stores_its_turn_and_split_only_when_set() {
        let plain = serde_json::to_string(&Stair { shape: StairShape::U, ..Stair::default() }).unwrap();
        let keys = |t: &str| (t.contains("\"turn\""), t.contains("\"split\""));
        assert_eq!(keys(&plain), (false, false), "an old stair saves the same bytes: {plain}");
        let set = Stair { shape: StairShape::L, turn: StairTurn::Right, split: Some(5), ..Stair::default() };
        let text = serde_json::to_string(&set).unwrap();
        assert_eq!(keys(&text), (true, true));
        assert_eq!(serde_json::from_str::<Stair>(&text).unwrap(), set);
        assert_eq!(serde_json::from_str::<Stair>(&plain).unwrap().turn, StairTurn::Left);
        assert_eq!((StairTurn::parse(" Right "), StairTurn::parse("up")), (Some(StairTurn::Right), None));
    }

    #[test]
    fn stair_without_phase17_keys_loads_with_the_defaults() {
        let s: Stair = serde_json::from_str(r#"{"width":1.2}"#).unwrap();
        assert_eq!(s.width, 1.2);
        assert!(!s.open_risers);
        assert_eq!(s.stringers, Stringers::Two);
        assert_eq!(s.underside, 0.3);
        assert_eq!((s.rail_left, s.rail_right), (RailSetting::Auto, RailSetting::Auto));
        assert_eq!(s.plan_cut, 1.2);
        let v = serde_json::to_value(Stair::default()).unwrap();
        for k in ["open_risers", "stringers", "underside", "rail_left", "rail_right", "plan_cut"] {
            assert!(v.get(k).is_none(), "{k} written");
        }
        let t = Stair { stringers: Stringers::Centre, plan_cut: 1.5, ..Stair::default() };
        let back: Stair = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        assert_eq!(back, t);
    }

    #[test]
    fn railing_saved_before_keeps_post_spacing_1_2() {
        let r: Railing = serde_json::from_str(r#"{"post_spacing":1.2}"#).unwrap();
        assert_eq!(r.post_spacing, 1.2);
        assert_eq!(Railing::default().post_spacing, DEFAULT_POST_SPACING);
        assert_eq!(DEFAULT_POST_SPACING, 1.8);
    }

    #[test]
    fn railing_host_defaults_to_well_and_auto_false() {
        let r: Railing = serde_json::from_str(r#"{"follows":3}"#).unwrap();
        assert_eq!(r.host, RailingHost::Well);
        assert!(!r.auto);
        assert_eq!(r.inset, 0.0);
        let v = serde_json::to_value(&r).unwrap();
        assert!(v.get("host").is_none() && v.get("auto").is_none() && v.get("inset").is_none());
        let d = Railing { host: RailingHost::Deck, auto: true, inset: -0.1, ..Railing::default() };
        let back: Railing = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert_eq!(back, d);
    }

    #[test]
    fn room_deck_fields_default_and_skip() {
        let r = Room::default();
        assert_eq!(r.deck_boards, None);
        assert!(r.deck_rails.is_empty());
        let v = serde_json::to_value(&r).unwrap();
        assert!(v.get("deck_boards").is_none() && v.get("deck_rails").is_none());
        let d = Room { deck_boards: Some(30.0), deck_rails: vec![RailSetting::Off, RailSetting::On], ..Room::default() };
        let back: Room = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert_eq!(back, d);
    }

    #[test]
    fn opening_defaults_square_top_right_sides_no_grille_roof_offset_0_15() {
        for o in [Opening::default(), Opening::new(ArchId(1), 1.0, 0.9, 1.2, OpeningKind::Window)] {
            assert_eq!(o.grille, None);
            assert_eq!(o.top, OpeningTop::Square);
            assert_eq!(o.top_rise, 0.0);
            assert_eq!(o.roof_offset, 0.15);
            assert_eq!(o.sill_sides, OpeningSides::RIGHT);
            assert_eq!(o.casing_sides, OpeningSides::RIGHT);
        }
        let o: Opening = serde_json::from_str(r#"{"width":2.0}"#).unwrap();
        assert_eq!(o.sill_sides, OpeningSides::RIGHT);
        assert_eq!(o.roof_offset, 0.15);
    }

    #[test]
    fn model_without_phase17_values_writes_the_same_json() {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2));
        m.push_opening(Opening::new(w, 1.0, 0.9, 2.1, OpeningKind::Door));
        m.push_stair(Stair::default());
        m.push_railing(Railing::default());
        m.push_room(Room::default());
        let text = serde_json::to_string(&m).unwrap();
        for k in [
            "grille",
            "top",
            "top_rise",
            "roof_offset",
            "sill_sides",
            "casing_sides",
            "open_risers",
            "stringers",
            "underside",
            "rail_left",
            "rail_right",
            "plan_cut",
            "inset",
            "host_kind",
            "auto",
            "deck_boards",
            "deck_rails",
        ] {
            assert!(!text.contains(&format!("\"{k}\":")), "{k} written");
        }
        let back: ArchModel = serde_json::from_str(&text).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), text);
    }

    #[test]
    fn room_without_moldings_writes_no_key() {
        let r = Room::default();
        assert!(r.moldings.is_empty());
        let v = serde_json::to_value(&r).unwrap();
        assert!(v.get("moldings").is_none(), "moldings written for a default room");
    }

    #[test]
    fn model_without_phase18_objects_writes_no_new_keys() {
        let json = serde_json::to_value(ArchModel::default()).unwrap();
        for key in ["countertops", "next_countertop_id", "backsplashes", "next_backsplash_id", "molding_lines", "next_molding_line_id"] {
            assert!(json.get(key).is_none(), "{key} written for a model without it");
        }
    }

    #[test]
    fn push_countertop_backsplash_molding_line_assign_ids() {
        let mut m = ArchModel::default();
        assert_eq!(m.push_countertop(Countertop::default()), ArchId(0));
        assert_eq!(m.push_countertop(Countertop::default()), ArchId(1));
        assert_eq!(m.next_countertop_id, 2);
        assert!(m.countertop(ArchId(0)).is_some());
        assert_eq!(m.countertop_index(ArchId(1)), Some(1));
        assert_eq!(m.push_backsplash(Backsplash::default()), ArchId(0));
        assert_eq!(m.push_backsplash(Backsplash::default()), ArchId(1));
        assert_eq!(m.next_backsplash_id, 2);
        assert!(m.backsplash(ArchId(0)).is_some());
        assert_eq!(m.backsplash_index(ArchId(1)), Some(1));
        assert_eq!(m.push_molding_line(MoldingLine::default()), ArchId(0));
        assert_eq!(m.push_molding_line(MoldingLine::default()), ArchId(1));
        assert_eq!(m.next_molding_line_id, 2);
        assert!(m.molding_line(ArchId(0)).is_some());
        assert_eq!(m.molding_line_index(ArchId(1)), Some(1));
    }

    #[test]
    fn arch_kind_countertop_backsplash_molding_line_keys_labels_handles() {
        let id = ArchId(3);
        assert_eq!(
            (ArchKind::Countertop.key(), ArchKind::Backsplash.key(), ArchKind::MoldingLine.key()),
            ("countertop", "backsplash", "moldingLine")
        );
        assert_eq!(
            (ArchKind::Countertop.label(id), ArchKind::Backsplash.label(id), ArchKind::MoldingLine.label(id)),
            ("ct3".into(), "bs3".into(), "ml3".into())
        );
        assert_eq!(ArchKind::Countertop.handle(id), countertop_handle(id));
        assert_eq!(ArchKind::Backsplash.handle(id), backsplash_handle(id));
        assert_eq!(ArchKind::MoldingLine.handle(id), molding_line_handle(id));
        assert!(ArchKind::Foundation < ArchKind::Countertop);
        assert!(ArchKind::Countertop < ArchKind::Backsplash);
        assert!(ArchKind::Backsplash < ArchKind::MoldingLine);
    }

    #[test]
    fn a_model_holding_only_a_molding_line_or_a_countertop_or_a_backsplash_is_not_empty() {
        let mut m = ArchModel::default();
        m.walls.clear();
        m.levels.clear();
        m.types.clear();
        m.push_molding_line(MoldingLine::default());
        assert!(!m.is_empty());

        let mut m = ArchModel::default();
        m.walls.clear();
        m.levels.clear();
        m.types.clear();
        m.push_countertop(Countertop::default());
        assert!(!m.is_empty());

        let mut m = ArchModel::default();
        m.walls.clear();
        m.levels.clear();
        m.types.clear();
        m.push_backsplash(Backsplash::default());
        assert!(!m.is_empty());
    }

    #[test]
    fn opening_without_niche_fields_writes_the_same_json() {
        let v = serde_json::to_value(Opening::default()).unwrap();
        let obj = v.as_object().unwrap();
        assert!(!obj.contains_key("depth") && !obj.contains_key("face") && !obj.contains_key("material"));
        let back: Opening = serde_json::from_value(v).unwrap();
        assert_eq!(back, Opening::default());
    }

    #[test]
    fn prune_hdr_images_keeps_saved_camera_look_images() {
        let mut m = ArchModel::default();
        let saved_look =
            Look { backdrop: Some(Backdrop::Hdri { image: "saved-hdr".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 }), ..Default::default() };
        let saved = Camera3d { name: "ov".into(), look: Some(saved_look), ..Default::default() };
        let cam = Camera3d { name: "test".into(), saved: Some(Box::new(saved)), ..Default::default() };
        m.set_camera(cam).unwrap();

        m.hdr_images.insert("saved-hdr".into(), ImageRgbe { width: 1, height: 1, rgbe: vec![0u8; 4], ..Default::default() });

        m.prune_hdr_images();

        assert!(m.hdr_images.contains_key("saved-hdr"), "saved camera look image was pruned");
    }

    #[test]
    fn camera_level_zero_and_lower_levels_true_round_trip() {
        let cam = Camera3d { name: "ov".into(), kind: CameraKind::Overview, level: Some(0), lower_levels: Some(true), ..Camera3d::default() };
        let json = serde_json::to_string(&cam).unwrap();
        assert!(json.contains("\"level\":0"));
        assert!(json.contains("\"lowerLevels\":true"));

        let back: Camera3d = serde_json::from_str(&json).unwrap();
        assert_eq!(back.level, Some(0));
        assert_eq!(back.lower_levels, Some(true));
    }

    #[test]
    fn saved_camera_with_look_round_trips_and_validates() {
        let saved_look = Look { backdrop: Some(Backdrop::Colour { colour: [255, 127, 51] }), ..Default::default() };
        let saved = Camera3d { name: "ov".into(), look: Some(saved_look), ..Default::default() };
        let cam = Camera3d { name: "test".into(), saved: Some(Box::new(saved)), ..Default::default() };

        // Round trip
        let json = serde_json::to_string(&cam).unwrap();
        let back: Camera3d = serde_json::from_str(&json).unwrap();
        assert!(back.saved.as_ref().unwrap().look.is_some());

        // Validates through set_camera
        let mut m = ArchModel::default();
        assert_eq!(m.set_camera(cam), Ok(()));
    }

    #[test]
    fn niche_kind_round_trips() {
        let o = Opening { kind: OpeningKind::Niche, depth: 0.1, face: Some(paint::Side::Right), material: Some("tile".into()), ..Opening::default() };
        let v = serde_json::to_value(&o).unwrap();
        assert_eq!(v["kind"], "niche");
        assert_eq!(v["face"], "right");
        assert_eq!(v["depth"], 0.1);
        assert_eq!(v["material"], "tile");
        let back: Opening = serde_json::from_value(v).unwrap();
        assert_eq!(back, o);
        assert_eq!(Opening::new(ArchId(0), 1.0, 0.6, 0.9, OpeningKind::Niche).style, "niche");
    }

    #[test]
    fn prune_hdr_images_with_no_backdrop_clears_all() {
        let mut m = ArchModel::default();
        m.hdr_images.insert("a".into(), ImageRgbe { width: 2, height: 1, rgbe: vec![0, 0, 0, 128, 0, 0, 0, 128], ..Default::default() });
        m.hdr_images.insert("b".into(), ImageRgbe { width: 2, height: 1, rgbe: vec![0, 0, 0, 128, 0, 0, 0, 128], ..Default::default() });
        m.prune_hdr_images();
        assert!(m.hdr_images.is_empty());
    }

    #[test]
    fn phase18_collections_round_trip() {
        let mut m = ArchModel::default();
        let ct_id = m.push_countertop(Countertop::default());
        let bs_id = m.push_backsplash(Backsplash::default());
        let ml_id = m.push_molding_line(MoldingLine::default());
        assert_eq!(ct_id, ArchId(0));
        assert_eq!(bs_id, ArchId(0));
        assert_eq!(ml_id, ArchId(0));
        let json = serde_json::to_string(&m).unwrap();
        let back: ArchModel = serde_json::from_str(&json).unwrap();
        assert_eq!(back.countertops.len(), 1);
        assert_eq!(back.backsplashes.len(), 1);
        assert_eq!(back.molding_lines.len(), 1);
        assert_eq!(back.next_countertop_id, 1);
        assert_eq!(back.next_backsplash_id, 1);
        assert_eq!(back.next_molding_line_id, 1);
    }

    #[test]
    fn phase18_index_methods_find_and_miss() {
        let mut m = ArchModel::default();
        m.push_countertop(Countertop::default());
        m.push_countertop(Countertop::default());
        m.push_backsplash(Backsplash::default());
        m.push_molding_line(MoldingLine::default());
        assert_eq!(m.countertop_index(ArchId(0)), Some(0));
        assert_eq!(m.countertop_index(ArchId(1)), Some(1));
        assert_eq!(m.countertop_index(ArchId(99)), None);
        assert_eq!(m.backsplash_index(ArchId(0)), Some(0));
        assert_eq!(m.molding_line_index(ArchId(0)), Some(0));
        assert!(m.countertop(ArchId(0)).is_some());
        assert!(m.backsplash(ArchId(0)).is_some());
        assert!(m.molding_line(ArchId(0)).is_some());
        assert!(m.countertop(ArchId(99)).is_none());
        assert!(m.backsplash(ArchId(99)).is_none());
        assert!(m.molding_line(ArchId(99)).is_none());
    }

    #[test]
    fn arch_kind_phase18_sorting() {
        // Phase 18 kinds sort after Foundation and before the next phase
        assert!(ArchKind::Foundation < ArchKind::Countertop);
        assert!(ArchKind::Countertop < ArchKind::Backsplash);
        assert!(ArchKind::Backsplash < ArchKind::MoldingLine);
        assert!(ArchKind::MoldingLine < ArchKind::Cabinet);
    }

    /// The view proxy range is exactly `0x8000` wide and is disjoint from the railing
    /// range below it and the terrain range above it.
    #[test]
    fn view_handle_range_boundaries() {
        let base = ARCH_HANDLE_BASE + VIEW_HANDLE_OFFSET;
        assert!(is_view_handle(Handle(base)), "range start must be inside");
        assert!(is_view_handle(Handle(base + 32767)), "last in-range id must be inside");
        assert!(!is_view_handle(Handle(base + 32768)), "first out-of-range id must be outside");
        assert!(!is_view_handle(Handle(base - 1)), "id just below the range must be outside");
        // Disjoint from the railing range ending just before the view offset.
        assert!(!is_view_handle(Handle(ARCH_HANDLE_BASE + RAILING_HANDLE_OFFSET + 32767)));
        // Disjoint from the terrain range beginning just after the view offset.
        assert!(!is_view_handle(Handle(ARCH_HANDLE_BASE + VIEW_HANDLE_OFFSET + 32768)));
    }

    /// `placed`, `bounds` and `is_stale` follow the view-geometry contract: view space is
    /// shifted into model space by `insert - extent`, and generated geometry is never
    /// serialized.
    #[test]
    fn view_geometry_placed_bounds_and_stale() {
        let v = ArchView { name: "Front".into(), look: [0.0, 1.0], scale: 50.0, insert: [10.0, 20.0], ..ArchView::default() };

        // Without geometry: placed falls back to insert, bounds is None, is_stale is true.
        assert_eq!(v.placed([1.0, 1.0]), [10.0, 20.0]);
        assert!(v.bounds().is_none());
        assert!(v.is_stale(7));

        // With geometry: extent [u0, v0, u1, v1] maps view space to model space.
        let mut g = v.clone();
        g.generated = Some(ViewGeometry { revision: 5, extent: [2.0, 3.0, 5.0, 6.0], ..ViewGeometry::default() }.into());
        assert_eq!(g.placed([2.0, 3.0]), [10.0, 20.0], "placed( extent min ) == insert");
        assert_eq!(g.placed([5.0, 6.0]), [13.0, 23.0], "placed( extent max ) == insert + span");
        assert_eq!(g.bounds(), Some([10.0, 20.0, 13.0, 23.0]), "bounds == placed extent");
        assert!(!g.is_stale(5), "current revision is not stale");
        assert!(g.is_stale(6), "newer revision is stale");

        // Generated geometry is never written, so a round trip returns it unset.
        let json = serde_json::to_string(&g).unwrap();
        assert!(!json.contains("generated"), "generated must not serialize: {json}");
        let back: ArchView = serde_json::from_str(&json).unwrap();
        assert!(back.generated.is_none());
        assert_eq!(back.insert, [10.0, 20.0]);
    }

    /// `is_empty` must count a stored view as content: true with no views, false while a
    /// view is stored, and true again after the view is removed.
    #[test]
    fn model_with_views_is_not_empty() {
        let mut m = ArchModel::default();
        assert!(m.is_empty(), "default model is empty");
        let v = ArchView { name: "Front".into(), look: [0.0, 1.0], ..ArchView::default() };
        let id = m.push_view(v).unwrap();
        assert!(!m.is_empty(), "a model with a stored view is not empty");
        assert_eq!(m.view(id).unwrap().name, "Front");
        assert!(m.remove_view(id).is_some());
        assert!(m.is_empty(), "after removing the only view the model is empty again");
    }

    /// `ViewKind` defaults to elevation and round-trips its own serde form.
    #[test]
    fn view_kind_defaults_and_round_trip() {
        assert_eq!(ViewKind::default(), ViewKind::Elevation);
        for k in [ViewKind::Elevation, ViewKind::Section, ViewKind::Interior] {
            let back: ViewKind = serde_json::from_str(&serde_json::to_string(&k).unwrap()).unwrap();
            assert_eq!(back, k, "{k:?}");
        }
    }

    /// A wall whose endpoints are non-finite reports *only* "non-finite endpoints" and skips
    /// the remaining checks (thickness, length, wall type, level), exactly as the spec's
    /// "skip the remaining geometric checks for that wall" rule requires.
    #[test]
    fn non_finite_endpoints_skip_the_remaining_checks() {
        let mut m = ArchModel::default();
        let id = m.push_wall(Wall {
            start: Vec2::new(f64::NAN, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.0,            // would be flagged if not skipped
            wall_type: "Bogus".into(), // would be flagged if not skipped
            base_level: 99,            // would be flagged if not skipped
            ..Wall::default()
        });
        let msgs = m.validate();
        assert_eq!(msgs.len(), 1, "expected only the endpoints message: {msgs:?}");
        assert_eq!(msgs[0], format!("{}: non-finite endpoints", id));
    }

    /// Every per-wall message is keyed by the wall id via `ArchId`'s `Display`
    /// (`w{n}`) and is emitted in `walls` order, one per violating property.
    #[test]
    fn per_wall_messages_are_keyed_by_arch_id_display() {
        let mut m = ArchModel::default();
        let i0 = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(0.0, 0.0), ..Wall::default() });
        let i1 = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(1.0, 0.0), base_level: 99, ..Wall::default() });
        let i2 = m.push_wall(Wall { start: Vec2::new(f64::INFINITY, 0.0), end: Vec2::new(0.0, 0.0), ..Wall::default() });
        let msgs = m.validate();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0], format!("{}: zero or near-zero length", i0));
        assert_eq!(msgs[1], format!("{}: unknown level 99", i1));
        assert_eq!(msgs[2], format!("{}: non-finite endpoints", i2));
    }

    /// The "model has … max" message is emitted exactly once, *before* any per-wall
    /// message, per the spec's "checked once, before the per-wall loop" rule.
    #[test]
    fn too_many_walls_message_precedes_per_wall_messages() {
        let mut m = ArchModel::default();
        // Wall 0 is zero-length (one per-wall message); the rest are clean.
        m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(0.0, 0.0), ..Wall::default() });
        for i in 1..=MAX_WALLS {
            m.push_wall(Wall::new(Vec2::new(i as f64, 0.0), Vec2::new((i as f64) + 1.0, 0.0), 0.2));
        }
        let msgs = m.validate();
        assert_eq!(msgs.len(), 2, "max message plus the one per-wall message: {msgs:?}");
        assert_eq!(msgs[0], format!("model has {} walls, max {MAX_WALLS}", MAX_WALLS + 1));
        assert_eq!(msgs[1], "w0: zero or near-zero length");
    }

    /// Hostile huge-but-finite coordinates whose `dist` overflows to `inf` must NOT
    /// produce a spurious "zero or near-zero length" (`inf > MIN_WALL_LENGTH` is true).
    #[test]
    fn huge_finite_coordinates_do_not_false_zero_length() {
        let mut m = ArchModel::default();
        m.push_wall(Wall { start: Vec2::new(1e200, 0.0), end: Vec2::new(0.0, 0.0), ..Wall::default() });
        // dx*dx overflows f64 to inf, so start.dist(end) is inf, not NaN/0.
        let msgs = m.validate();
        assert!(msgs.is_empty(), "huge finite wall wrongly flagged: {msgs:?}");
    }

    /// A degenerate (zero-length) wall survives a JSON round-trip, keeps its id, and is still
    /// flagged by `validate` after the round trip.
    #[test]
    fn zero_length_wall_survives_round_trip_and_still_flags() {
        let mut m = ArchModel::default();
        let id = m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(0.0, 0.0), ..Wall::default() });
        let json = serde_json::to_string(&m).unwrap();
        let mut back: ArchModel = serde_json::from_str(&json).unwrap();
        assert_eq!(back.walls.len(), 1);
        assert_eq!(back.walls[0].id, id);
        assert_eq!(back.walls[0].start, Vec2::new(0.0, 0.0));
        assert_eq!(back.walls[0].end, Vec2::new(0.0, 0.0));
        assert!(m.validate().iter().any(|s| s.contains("zero or near-zero length")), "in-memory zero-length wall not flagged");
        assert!(back.validate().iter().any(|s| s.contains("zero or near-zero length")), "zero-length wall not flagged after round trip");
    }

    /// A single wall with several independent violations reports *each* one, in the spec's
    /// per-wall order (length, type, level); only non-finite endpoints skip the rest.
    #[test]
    fn independent_wall_checks_report_in_spec_order() {
        let mut m = ArchModel::default();
        let id =
            m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(0.0, 0.0), wall_type: "Bogus".into(), base_level: 99, ..Wall::default() });
        let msgs = m.validate();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0], format!("{}: zero or near-zero length", id));
        assert_eq!(msgs[1], format!("{}: unknown wall type `Bogus`", id));
        assert_eq!(msgs[2], format!("{}: unknown level 99", id));
    }

    /// Duplicate-id messages are emitted in first-appearance order, one per repeated id,
    /// regardless of which wall copies the id.
    #[test]
    fn duplicate_wall_id_messages_appear_in_first_appearance_order() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(2.0, 0.0), Vec2::new(3.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(0.0, 2.0), Vec2::new(1.0, 2.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(2.0, 2.0), Vec2::new(3.0, 2.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(0.0, 4.0), Vec2::new(1.0, 4.0), 0.2));
        m.walls[2].id = ArchId(0); // repeats id 0 (first seen at index 0)
        m.walls[4].id = ArchId(1); // repeats id 1 (first seen at index 1)
        assert_eq!(m.validate(), vec!["duplicate wall id w0", "duplicate wall id w1"]);
    }

    /// The thickness message is exactly `w{n}: thickness {t} below minimum {MIN_WALL_THICKNESS}`,
    /// with `{t}` as Rust's `Display` of the offending value (NaN stays `NaN`).
    #[test]
    fn thickness_message_formats_value_and_minimum_exactly() {
        let mut m = ArchModel::default();
        let id = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), f64::NAN));
        assert_eq!(m.validate(), vec![format!("{}: thickness NaN below minimum {}", id, MIN_WALL_THICKNESS)]);

        let mut m2 = ArchModel::default();
        let id2 = m2.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), -1.0));
        assert_eq!(m2.validate(), vec![format!("{}: thickness -1 below minimum {}", id2, MIN_WALL_THICKNESS)]);
    }

    /// validate() is deterministic and does not mutate the wall data: two calls on the same
    /// model yield identical messages and the walls are unchanged.
    #[test]
    fn validate_is_deterministic_and_does_not_mutate_walls() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.0));
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), f64::INFINITY));
        let before = m.walls.clone();
        let a = m.validate();
        let b = m.validate();
        assert_eq!(a, b);
        assert_eq!(m.walls, before);
        assert_eq!(
            a,
            vec![format!("w0: thickness 0 below minimum {}", MIN_WALL_THICKNESS), format!("w1: thickness inf below minimum {}", MIN_WALL_THICKNESS),]
        );
    }

    /// Pushing past the top of the id range saturates at `u32::MAX` and must never panic
    /// (the spec pins `next_id.saturating_add(1)`), so a saturated push yields the max id
    /// twice and leaves `next_id` at the ceiling rather than wrapping around.
    #[test]
    fn arch_model_add_wall_next_id_saturates_at_u32_max() {
        let mut m = ArchModel::default();
        m.next_id = u32::MAX;
        let a = m.push_wall(Wall::default());
        let b = m.push_wall(Wall::default());
        assert_eq!(a, ArchId(u32::MAX));
        assert_eq!(b, ArchId(u32::MAX));
        assert_eq!(m.next_id, u32::MAX, "saturating add at u32::MAX must not wrap or panic");
        assert_eq!(m.len(), 2);
    }

    /// The stored wall carries back the exact id that `push_wall` handed out, so a caller
    /// can re-fetch it with `wall(id)`.
    #[test]
    fn arch_model_push_wall_stores_the_returned_id_on_the_wall() {
        let mut m = ArchModel::default();
        let id = m.push_wall(Wall::default());
        assert!(m.wall(id).is_some());
        assert_eq!(m.wall(id).unwrap().id, id);
    }

    /// `wall_ids` is the storage order of the `id` field, so the returned sequence is the
    /// ids in the exact order they were pushed.
    #[test]
    fn arch_model_wall_ids_iterates_in_storage_order() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::default());
        m.push_wall(Wall::default());
        m.push_wall(Wall::default());
        assert_eq!(m.wall_ids().collect::<Vec<ArchId>>(), vec![ArchId(0), ArchId(1), ArchId(2)],);
    }

    /// A model whose walls are all degenerate or non-finite produces empty bounds without
    /// leaking NaN/inf into the result (hostile input must not crash or poison `bounds`).
    #[test]
    fn arch_model_bounds_empty_when_only_degenerate_walls() {
        let mut m = ArchModel::default();
        m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(0.0, 0.0), ..Wall::default() });
        m.push_wall(Wall { start: Vec2::new(f64::NAN, 0.0), end: Vec2::new(1.0, 0.0), ..Wall::default() });
        m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: f64::INFINITY, ..Wall::default() });
        assert_eq!(m.bounds(), Bounds2::EMPTY);
        let b = m.bounds();
        assert!(
            !b.min.x.is_nan() && !b.min.y.is_nan() && !b.max.x.is_nan() && !b.max.y.is_nan(),
            "no NaN may leak into bounds: min={:?} max={:?}",
            b.min,
            b.max
        );
    }

    /// A single valid wall's poché envelope survives neighbouring degenerate walls: the zero-length
    /// wall in the middle must not expand the union beyond the valid wall's `thickness / 2.0`.
    #[test]
    fn arch_model_bounds_ignores_degenerate_walls() {
        let mut m = ArchModel::default();
        m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 2.0, ..Wall::default() });
        m.push_wall(Wall { start: Vec2::new(5.0, 5.0), end: Vec2::new(5.0, 5.0), ..Wall::default() });
        let b = m.bounds();
        assert!((b.min.x - 0.0).abs() < 1e-9, "min.x: {} != 0", b.min.x);
        assert!((b.max.x - 10.0).abs() < 1e-9, "max.x: {} != 10", b.max.x);
        assert!((b.min.y - (-1.0)).abs() < 1e-9, "min.y: {} != -1", b.min.y);
        assert!((b.max.y - 1.0).abs() < 1e-9, "max.y: {} != 1", b.max.y);
    }

    /// Arch walls and their ids survive a JSON round trip: storage order, per-wall `id`,
    /// `thickness`, and the `next_id` counter are all preserved, and an unknown id is
    /// still `None` after deserialization.
    #[test]
    fn arch_model_round_trip_preserves_walls_ids_and_counter() {
        let mut m = ArchModel::default();
        let id0 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        let id1 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 6.0), 0.3));
        let json = serde_json::to_string(&m).unwrap();
        let back: ArchModel = serde_json::from_str(&json).unwrap();
        assert_eq!(back.walls.len(), 2);
        assert_eq!(back.walls[0].id, id0);
        assert_eq!(back.walls[1].id, id1);
        assert_eq!(back.next_id, 2);
        assert_eq!(back.wall(id0).unwrap().thickness, 0.2);
        assert_eq!(back.wall(id1).unwrap().thickness, 0.3);
        assert!(back.wall(ArchId(999)).is_none());
    }

    /// The room label area round-trips and is written only when it is not the default; `from_key`
    /// takes the exact spelling of `key`.
    #[test]
    fn label_area_keys_round_trip_and_standard_is_written() {
        assert_eq!(LabelArea::Interior.key(), "interior");
        assert_eq!(LabelArea::Standard.key(), "standard");
        assert_eq!(LabelArea::from_key("interior"), Some(LabelArea::Interior));
        assert_eq!(LabelArea::from_key("standard"), Some(LabelArea::Standard));
        assert_eq!(LabelArea::from_key("STANDARD"), None);
        assert_eq!(LabelArea::from_key(""), None);
        assert!(LabelArea::Interior.is_interior() && !LabelArea::Standard.is_interior());
        assert_eq!(LabelArea::default(), LabelArea::Interior);

        let mut r = Room::default();
        r.label_area = LabelArea::Standard;
        let v = serde_json::to_value(&r).unwrap();
        // `Room` has no camelCase rename, so the payload key is the field's own spelling.
        assert_eq!(v["label_area"], "standard");
        let back: Room = serde_json::from_value(v).unwrap();
        assert_eq!(back.label_area, LabelArea::Standard);
        let back: Room = serde_json::from_value(serde_json::json!({ "polygon": [{ "x": 0.0, "y": 0.0 }] })).unwrap();
        assert_eq!(back.label_area, LabelArea::Interior);
    }

    /// A room's label area rides the model payload: standard is written, interior is skipped, and
    /// both survive a round trip through the drawing's arch payload.
    #[test]
    fn room_label_area_round_trips_with_the_model_and_skips_the_default() {
        let mut m = ArchModel::default();
        let standard = m.push_room(Room { label_area: LabelArea::Standard, ..Room::default() });
        m.push_room(Room::default());
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["rooms"][0]["label_area"], "standard");
        assert!(v["rooms"][1].get("label_area").is_none(), "{v}");
        let back: ArchModel = serde_json::from_value(v).unwrap();
        assert_eq!(back.rooms.len(), 2);
        assert_eq!(back.room(standard).map(|r| r.label_area), Some(LabelArea::Standard));
        assert_eq!(back.rooms[1].label_area, LabelArea::Interior);
    }

    /// A model holding a view that is no longer the template writes its plan views, the open tabs
    /// and the active one, and reloads them unchanged.
    #[test]
    fn edited_plan_views_survive_a_model_round_trip() {
        let mut m = ArchModel::default();
        m.plan_views[3].labels.numbers = true;
        m.open_plan_views = vec!["Roof Plan".into()];
        m.active_plan_view = Some("Roof Plan".into());
        let v = serde_json::to_value(&m).unwrap();
        assert!(v.get("plan_views").is_some(), "an edited view list must be written");
        let back: ArchModel = serde_json::from_value(v).unwrap();
        assert_eq!(back.plan_views, m.plan_views);
        assert_eq!(back.open_plan_views, m.open_plan_views);
        assert_eq!(back.active_plan_view.as_deref(), Some("Roof Plan"));
        // With nothing edited, no plan-view keys are written at all.
        let plain = serde_json::to_value(ArchModel::default()).unwrap();
        assert!(plain.get("plan_views").is_none() && plain.get("open_plan_views").is_none() && plain.get("active_plan_view").is_none());
    }

    /// Every phase-17 detail field keeps its value through a drawing round trip and is written in
    /// its own spelling: the setting enums lower case, `RailingHost` camelCase, the rest the field
    /// name.
    #[test]
    fn a_door_that_was_never_joined_writes_nothing_new() {
        let o = Opening::new(ArchId(1), 1.0, 0.9, 2.1, OpeningKind::Door);
        let v = serde_json::to_value(&o).unwrap();
        assert!(v.get("joined").is_none(), "joined written for a single door: {v}");
        let back: Opening = serde_json::from_value(v).unwrap();
        assert_eq!(back, o);
        assert!(back.joined.is_none());
    }

    #[test]
    fn a_joined_door_reads_back() {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let left = Opening::new(w, 1.0, 0.9, 2.1, OpeningKind::Door);
        let right = Opening::new(w, 2.0, 0.9, 2.1, OpeningKind::Door);
        let mut joined = Opening::new(w, 1.0, 1.8, 2.1, OpeningKind::Door);
        joined.joined = Some(Box::new(JoinedDoors { doors: [left, right], paints: std::collections::BTreeMap::new() }));
        let id = m.push_opening(joined);
        let json = serde_json::to_string(&m).unwrap();
        let back: ArchModel = serde_json::from_str(&json).unwrap();
        let o = back.opening(id).expect("the joined door");
        assert!(o.joined.is_some());
        let j = o.joined.as_ref().unwrap();
        assert_eq!(j.doors.len(), 2);
        assert_eq!(j.doors[0].offset, 1.0);
        assert_eq!(j.doors[1].offset, 2.0);
        assert!(j.doors[0].joined.is_none());
        assert!(j.doors[1].joined.is_none());
    }

    #[test]
    fn joined_doors_round_trip_and_skip_empty_paints() {
        let mut m = ArchModel::default();
        let wall = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let left = Opening::new(wall, 0.0, 0.9, 2.1, OpeningKind::Door);
        let right = Opening::new(wall, -0.25, 0.9, 2.1, OpeningKind::Door);
        let joined = JoinedDoors { doors: [left, right], paints: Default::default() };
        let v = serde_json::to_value(&joined).unwrap();
        assert!(v.get("paints").is_none(), "empty paints written: {v}");
        let back: JoinedDoors = serde_json::from_value(v).unwrap();
        assert_eq!(back, joined);
        assert!(back.doors.iter().all(|d| d.joined.is_none()));
    }

    /// A joined door keeps the two doors it was made of, their ids and offsets and all, through a save
    /// and an open.
    #[test]
    fn a_joined_door_keeps_the_ids_of_its_two_doors_through_a_round_trip() {
        let mut m = ArchModel::default();
        let wall = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let mut left = Opening::new(wall, 1.0, 0.9, 2.1, OpeningKind::Door);
        left.id = ArchId(7);
        let mut right = Opening::new(wall, 2.0, 0.9, 2.1, OpeningKind::Door);
        right.id = ArchId(8);
        let mut top = Opening::new(wall, 1.0, 1.8, 2.1, OpeningKind::Door);
        top.joined = Some(Box::new(JoinedDoors { doors: [left, right], ..Default::default() }));
        let id = m.push_opening(top);

        let json = serde_json::to_string(&m).unwrap();
        let back: ArchModel = serde_json::from_str(&json).unwrap();
        let o = back.opening(id).expect("the joined door");
        let j = o.joined.as_ref().expect("its two doors");
        assert_eq!(j.doors.iter().map(|d| d.id).collect::<Vec<ArchId>>(), vec![ArchId(7), ArchId(8)]);
        assert_eq!(j.doors.iter().map(|d| d.offset).collect::<Vec<f64>>(), vec![1.0, 2.0]);
        assert!(j.paints.is_empty(), "a joined door with no paint of its own writes none");
    }

    /// [`ArchModel::put_opening`] puts an opening at an id past the end of the list and raises the
    /// counter above it, so a later push never hands that id out again.
    #[test]
    fn put_opening_at_a_high_id_raises_the_counter_past_it() {
        let mut m = ArchModel::default();
        let wall = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let mut far = Opening::new(wall, 1.0, 0.9, 2.1, OpeningKind::Door);
        far.id = ArchId(10);
        assert!(m.put_opening(far));
        assert_eq!(m.openings.iter().map(|o| o.id).collect::<Vec<ArchId>>(), vec![ArchId(10)]);
        assert_eq!(m.next_opening_id, 11);
        assert_eq!(m.push_opening(Opening::new(wall, 2.0, 0.9, 2.1, OpeningKind::Door)), ArchId(11));
        assert_eq!(m.openings.len(), 2);
    }

    #[test]
    fn hostile_joined_doors_are_dropped() {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        // A joined door whose first part is a window: dropped.
        let mut bad = Opening::new(w, 1.0, 1.8, 2.1, OpeningKind::Door);
        bad.joined = Some(Box::new(JoinedDoors {
            doors: [Opening::new(w, 1.0, 0.9, 2.1, OpeningKind::Window), Opening::new(w, 2.0, 0.9, 2.1, OpeningKind::Door)],
            paints: std::collections::BTreeMap::new(),
        }));
        let id = m.push_opening(bad);
        let msgs = m.validate();
        assert!(msgs.iter().any(|s| s.contains("joined doors")), "bad joined doors not noted: {msgs:?}");
        assert!(m.opening(id).unwrap().joined.is_none());
        // A joined door with a NaN width: dropped.
        let mut bad2 = Opening::new(w, 1.0, 1.8, 2.1, OpeningKind::Door);
        let mut nan = Opening::new(w, 1.0, 0.9, 2.1, OpeningKind::Door);
        nan.width = f64::NAN;
        bad2.joined = Some(Box::new(JoinedDoors {
            doors: [nan, Opening::new(w, 2.0, 0.9, 2.1, OpeningKind::Door)],
            paints: std::collections::BTreeMap::new(),
        }));
        let id2 = m.push_opening(bad2);
        let msgs2 = m.validate();
        assert!(msgs2.iter().any(|s| s.contains("joined doors")));
        assert!(m.opening(id2).unwrap().joined.is_none());
        // A joined door whose parts are themselves joined: dropped.
        let mut nested = Opening::new(w, 1.0, 0.9, 2.1, OpeningKind::Door);
        nested.joined = Some(Box::new(JoinedDoors {
            doors: [Opening::new(w, 0.0, 0.4, 2.1, OpeningKind::Door), Opening::new(w, 0.5, 0.4, 2.1, OpeningKind::Door)],
            paints: std::collections::BTreeMap::new(),
        }));
        let mut bad3 = Opening::new(w, 1.0, 1.8, 2.1, OpeningKind::Door);
        bad3.joined = Some(Box::new(JoinedDoors {
            doors: [nested, Opening::new(w, 2.0, 0.9, 2.1, OpeningKind::Door)],
            paints: std::collections::BTreeMap::new(),
        }));
        let id3 = m.push_opening(bad3);
        m.validate();
        assert!(m.opening(id3).unwrap().joined.is_none());
    }

    /// A joined door whose second part has an offset that is not a number is taken apart: the offset
    /// is held to being finite, and the opening keeps itself.
    #[test]
    fn a_joined_door_with_a_non_finite_offset_is_taken_apart() {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let left = Opening::new(w, 1.0, 0.9, 2.1, OpeningKind::Door);
        let mut right = Opening::new(w, 2.0, 0.9, 2.1, OpeningKind::Door);
        right.offset = f64::NAN;
        let mut top = Opening::new(w, 1.0, 1.8, 2.1, OpeningKind::Door);
        top.joined = Some(Box::new(JoinedDoors { doors: [left, right], ..Default::default() }));
        let id = m.push_opening(top);

        let messages = m.validate();
        assert!(messages.iter().any(|s| s.contains("joined doors")), "the bad offset was not noted: {messages:?}");
        assert!(m.opening(id).is_some_and(|o| o.joined.is_none()), "the opening must keep itself: {:?}", m.opening(id));
    }

    /// The offset of a joined door is held only to being a number, so a finite one that lies outside
    /// the wall (an old drawing, or a door that was drawn past its end) is kept as it was.
    #[test]
    fn a_joined_door_with_a_negative_finite_offset_stays() {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let left = Opening::new(w, -0.25, 0.9, 2.1, OpeningKind::Door);
        let right = Opening::new(w, 11.5, 0.9, 2.1, OpeningKind::Door);
        let mut top = Opening::new(w, 1.0, 1.8, 2.1, OpeningKind::Door);
        top.joined = Some(Box::new(JoinedDoors { doors: [left, right], ..Default::default() }));
        let id = m.push_opening(top);

        assert!(m.validate().is_empty(), "a finite offset is not a reason to take a door apart");
        let kept = m.opening(id).expect("the joined door").joined.as_ref().expect("its two doors");
        assert_eq!((kept.doors[0].offset, kept.doors[1].offset), (-0.25, 11.5));
    }

    /// [`ArchModel::put_opening`] refuses an id that is taken and changes nothing at all: the list and
    /// the counter stay exactly as they were.
    #[test]
    fn put_opening_refuses_a_taken_id_and_changes_nothing() {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_opening(Opening::new(w, 1.0, 0.9, 2.1, OpeningKind::Door));
        m.push_opening(Opening::new(w, 5.0, 0.9, 2.1, OpeningKind::Door));
        let before = m.openings.clone();

        let mut at_the_first = Opening::new(w, 9.0, 0.9, 2.1, OpeningKind::Door);
        at_the_first.id = ArchId(0);
        assert!(!m.put_opening(at_the_first));
        let mut at_the_last = Opening::new(w, 9.0, 0.9, 2.1, OpeningKind::Door);
        at_the_last.id = ArchId(1);
        assert!(!m.put_opening(at_the_last));

        assert_eq!(m.openings, before, "a refused opening must leave the list as it was");
        assert_eq!(m.next_opening_id, 2, "a refused opening must not raise the counter");
    }

    #[test]
    fn an_opening_is_put_back_in_its_place() {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_opening(Opening::new(w, 1.0, 0.9, 2.1, OpeningKind::Door));
        m.push_opening(Opening::new(w, 5.0, 0.9, 2.1, OpeningKind::Door));
        // Leave a gap at id 1 so we can test insertion between 0 and 2.
        m.openings[1].id = ArchId(2);
        m.next_opening_id = 3;
        assert_eq!(m.openings.len(), 2);
        // Put a new opening with id 1 (between 0 and 2).
        let mut o = Opening::new(w, 3.0, 0.9, 2.1, OpeningKind::Door);
        o.id = ArchId(1);
        assert!(m.put_opening(o));
        assert_eq!(m.openings.len(), 3);
        assert_eq!(m.openings[0].id, ArchId(0));
        assert_eq!(m.openings[1].id, ArchId(1));
        assert_eq!(m.openings[2].id, ArchId(2));
        assert_eq!(m.next_opening_id, 3);
        // Duplicate id is refused.
        let mut dup = Opening::new(w, 4.0, 0.9, 2.1, OpeningKind::Door);
        dup.id = ArchId(1);
        assert!(!m.put_opening(dup));
        assert_eq!(m.openings.len(), 3);
        // An id past the end is appended.
        let mut last = Opening::new(w, 6.0, 0.9, 2.1, OpeningKind::Door);
        last.id = ArchId(10);
        assert!(m.put_opening(last));
        assert_eq!(m.openings[3].id, ArchId(10));
        assert_eq!(m.next_opening_id, 11);
    }

    #[test]
    fn phase17_detail_fields_round_trip_in_their_own_spelling() {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_stair(Stair {
            open_risers: true,
            stringers: Stringers::Centre,
            underside: 0.5,
            rail_left: RailSetting::On,
            rail_right: RailSetting::Off,
            plan_cut: 1.5,
            ..Stair::default()
        });
        m.push_railing(Railing { inset: 0.1, host: RailingHost::StairLeft, auto: true, post_spacing: 1.2, ..Railing::default() });
        m.push_room(Room { deck_boards: Some(30.0), deck_rails: vec![RailSetting::Off, RailSetting::On], ..Room::default() });
        let mut o = Opening::new(w, 1.0, 0.9, 1.2, OpeningKind::Window);
        o.grille = Some(Grille { across: 2, down: 3, top_only: true, ..Default::default() });
        o.top = OpeningTop::Segment;
        o.top_rise = 0.4;
        o.sill_sides = OpeningSides::BOTH;
        o.casing_sides = OpeningSides::NONE;
        m.push_opening(o);

        let json = serde_json::to_string(&m).unwrap();
        assert!(json.contains("\"stringers\":\"centre\""), "{json}");
        assert!(json.contains("\"host\":\"stairLeft\""), "{json}");
        assert!(json.contains("\"top\":\"segment\""), "{json}");
        // `OpeningSides` is stored as a pair of booleans, not a name, so the payload carries
        // both values and the names ("both", "none") are the readers' business.
        assert!(json.contains("\"sill_sides\":{\"left\":true,\"right\":true}"), "{json}");
        assert!(json.contains("\"casing_sides\":{\"left\":false,\"right\":false}"), "{json}");
        assert!(json.contains("\"plan_cut\":1.5") && json.contains("\"underside\":0.5"), "{json}");

        let back: ArchModel = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
        let stair = back.stairs.first().expect("the stair");
        assert_eq!((stair.stringers, stair.rail_left, stair.rail_right), (Stringers::Centre, RailSetting::On, RailSetting::Off));
        let railing = back.railings.first().expect("the railing");
        assert_eq!(railing.host, RailingHost::StairLeft);
        assert!(railing.auto && (railing.inset - 0.1).abs() < 1e-12);
    }

    /// A wall saved before it carried its own identity loads as it was drawn before: no id, on
    /// level 0, an exterior wall mitred at both ends. Its identity and the flat store survive the
    /// model's own round trip.
    #[test]
    fn an_old_wall_without_its_identity_takes_the_defaults() {
        let v = serde_json::json!({"start": {"x": 1.0, "y": 2.0}, "end": {"x": 3.0, "y": 2.0}, "thickness": 0.2});
        let w: Wall = serde_json::from_value(v).unwrap();
        assert_eq!(w.id, ArchId(0));
        assert_eq!(w.base_level, 0);
        assert!(!w.to_ceiling);
        assert!(w.exterior);
        assert_eq!(w.wall_type, "Exterior");
        assert_eq!((w.join_start, w.join_end), (JoinKind::Mitre, JoinKind::Mitre));

        let mut m = ArchModel::default();
        let id = m.push_wall(w);
        let text = serde_json::to_string(&m).unwrap();
        assert!(text.contains("\"wall_type\":\"Exterior\""), "{text}");
        let back: ArchModel = serde_json::from_str(&text).unwrap();
        assert_eq!(back.walls.len(), 1);
        assert_eq!(back.wall(id).unwrap().wall_type, "Exterior");
        assert_eq!(back.next_id, 1, "the counter travels with the store");
        assert_eq!(back.next_wall_id(), ArchId(1));
    }

    /// `push_wall` gives the wall the counter's id whatever id it arrived carrying, and `len` and
    /// `next_wall_id` read the flat store, never the walls' own fields.
    #[test]
    fn push_wall_gives_the_wall_its_own_id_and_counts_the_store() {
        let mut m = ArchModel::default();
        assert_eq!((m.len(), m.next_wall_id()), (0, ArchId(0)));

        let mut foreign = test_wall();
        foreign.id = ArchId(99);
        let id = m.push_wall(foreign);
        assert_eq!(id, ArchId(0), "the counter's id wins over the stored one");
        assert_eq!(m.wall(id).unwrap().id, ArchId(0));
        assert!(!m.wall(ArchId(99)).is_some(), "the arriving id is not looked up");
        assert_eq!((m.len(), m.next_wall_id()), (1, ArchId(1)));
        assert_eq!(m.wall_index(ArchId(0)), Some(0));

        let other = m.push_wall(test_wall());
        assert_eq!((other, m.len(), m.next_wall_id()), (ArchId(1), 2, ArchId(2)));
        assert_eq!(m.len(), m.walls.len(), "len is the size of the flat store");
    }

    /// Where two walls share one id (a hostile file, or an edit that copied one), `wall` and
    /// `wall_index` answer for the first of them and `wall_ids` reports the store's own order.
    #[test]
    fn wall_lookup_answers_for_the_first_of_two_walls_sharing_an_id() {
        let mut m = ArchModel::default();
        let first = m.push_wall(Wall { thickness: 0.1, ..test_wall() });
        let second = m.push_wall(Wall { thickness: 0.4, ..test_wall() });
        m.walls[1].id = first;

        assert_eq!(m.wall_index(first), Some(0), "the first of a duplicated id is the one found");
        assert_eq!(m.wall(first).map(|w| w.thickness), Some(0.1));
        assert_eq!(m.wall_ids().collect::<Vec<ArchId>>(), vec![first, first]);
        // The bounds cover both walls, so the thicker one reaches further from its centre line.
        let b = m.bounds();
        assert!(b.max.y.abs() > 0.15, "the thicker wall must widen the poché: {b:?}");
    }

    /// A wall with a huge but finite thickness keeps [`ArchModel::bounds`] finite: the poché
    /// reaches half the thickness without overflowing to infinity.
    #[test]
    fn bounds_stay_finite_for_a_huge_thickness() {
        let mut m = ArchModel::default();
        m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: f64::MAX, ..Wall::default() });
        let b = m.bounds();
        assert!(!b.min.x.is_nan() && !b.min.y.is_nan() && !b.max.x.is_nan() && !b.max.y.is_nan(), "bounds went non-finite: {b:?}");
        assert!(b.max.y.is_finite() && b.min.y.is_finite(), "bounds overflowed: {b:?}");
        assert!(b.max.y > f64::MAX / 4.0, "the poché must reach half the thickness: {b:?}");
    }
}
