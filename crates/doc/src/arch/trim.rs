//! Boards and panels on walls, round openings and under ceilings: the exterior trim of a wall, the
//! dressed casing of an opening, a room's wainscot and the beams of its ceiling.
//!
//! Only sizes and materials are stored, on the wall, opening or room they belong to; the boards are
//! worked out in `crates/arch` and built in `crates/arch3d`. An object without them stores nothing.

use super::OpeningSides;
use super::timber::within;
use serde::{Deserialize, Serialize};

/// The widest or tallest board (m).
const MAX_BOARD: f64 = 2.0;
/// The furthest a board stands out of its wall (m).
const MAX_PROUD: f64 = 0.5;

/// The lower part of a wall's outside in a second material, with a sill cap on it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallBase {
    /// Its height above the foot of the wall, the cap included (m).
    pub height: f64,
    /// How far it stands out of the wall (m).
    pub thickness: f64,
    /// Thickness of the cap (m); 0 for none.
    pub cap: f64,
    /// How far the cap stands out over the base (m).
    pub cap_overhang: f64,
    pub material: Option<String>,
    pub cap_material: Option<String>,
}

impl Default for WallBase {
    fn default() -> Self {
        WallBase { height: 0.9, thickness: 0.08, cap: 0.06, cap_overhang: 0.03, material: None, cap_material: None }
    }
}

/// The boards on the outside of a wall (of a wall of no building, on its right). Each size is the
/// board's width, 0 for no such board.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallTrim {
    /// How far the boards stand out of the wall (m).
    pub thickness: f64,
    /// Boards up both ends of the wall, where its corners stand out.
    pub corner: f64,
    /// A board along the top.
    pub frieze: f64,
    /// A board along the foot, above the base.
    pub water_table: f64,
    /// A board across the wall, its foot `belt_at` above the wall's.
    pub belt: f64,
    pub belt_at: f64,
    /// The belt runs along the top of the wall, however high that is; `belt_at` is then 0.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub belt_at_top: bool,
    /// How much further the belt stands out than the other boards, as the edge of a floor slab does (m).
    #[serde(skip_serializing_if = "super::is_zero_f64")]
    pub belt_projection: f64,
    /// The belt's own material, when it is not that of the boards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub belt_material: Option<String>,
    pub material: Option<String>,
    pub base: Option<WallBase>,
}

impl Default for WallTrim {
    fn default() -> Self {
        WallTrim {
            thickness: 0.025,
            corner: 0.0,
            frieze: 0.0,
            water_table: 0.0,
            belt: 0.0,
            belt_at: 0.0,
            belt_at_top: false,
            belt_projection: 0.0,
            belt_material: None,
            material: None,
            base: None,
        }
    }
}

impl WallTrim {
    /// Whether the trim has no board at all.
    pub fn is_empty(&self) -> bool {
        self.corner == 0.0 && self.frieze == 0.0 && self.water_table == 0.0 && self.belt == 0.0 && self.base.is_none()
    }

    /// The height of the belt's foot on a wall `high` high.
    pub fn belt_foot(&self, high: f64) -> f64 {
        if self.belt_at_top { (high - self.belt).max(0.0) } else { self.belt_at }
    }

    pub fn check(&self) -> Result<(), String> {
        within("thickness", self.thickness, 0.002, MAX_PROUD)?;
        for (name, v) in
            [("cornerWidth", self.corner), ("friezeHeight", self.frieze), ("waterTableHeight", self.water_table), ("beltHeight", self.belt)]
        {
            within(name, v, 0.0, MAX_BOARD)?;
        }
        within("beltAt", self.belt_at, 0.0, 100.0)?;
        within("beltProjection", self.belt_projection, 0.0, 3.0)?;
        if let Some(b) = &self.base {
            within("baseHeight", b.height, 0.02, 20.0)?;
            within("baseThickness", b.thickness, 0.002, MAX_PROUD)?;
            within("baseCapThickness", b.cap, 0.0, 0.5)?;
            within("capOverhang", b.cap_overhang, 0.0, MAX_PROUD)?;
            if b.cap >= b.height {
                return Err("`baseCapThickness` must be less than `baseHeight`".to_string());
            }
        }
        Ok(())
    }
}

/// What the form of a cast concrete wall was made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CastForm {
    /// Smooth sheets.
    #[default]
    Smooth,
    /// Level boards, each leaving its mark.
    Boards,
}

/// A wall of cast concrete: its faces show the panels of the form, their joints and the tie holes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CastFace {
    pub form: CastForm,
    /// The faces of the wall that show it.
    pub sides: OpeningSides,
    /// Height of a form board (m).
    pub board: f64,
    /// The size a panel comes near (m).
    pub panel_width: f64,
    pub panel_height: f64,
    /// Width of the joints between the panels, and their depth, which is the ties' too (m).
    pub joint: f64,
    pub depth: f64,
    /// Distance between tie holes (m); 0 for none.
    pub tie_spacing: f64,
    pub tie_diameter: f64,
    pub material: Option<String>,
}

impl Default for CastFace {
    fn default() -> Self {
        CastFace {
            form: CastForm::Smooth,
            sides: OpeningSides::BOTH,
            board: 0.14,
            panel_width: 2.4,
            panel_height: 1.2,
            joint: 0.01,
            depth: 0.012,
            tie_spacing: 0.6,
            tie_diameter: 0.03,
            material: None,
        }
    }
}

impl CastFace {
    pub fn check(&self) -> Result<(), String> {
        within("boardWidth", self.board, 0.05, 1.0)?;
        within("panelWidth", self.panel_width, 0.3, 12.0)?;
        within("panelHeight", self.panel_height, 0.3, 12.0)?;
        within("jointWidth", self.joint, 0.0, 0.05)?;
        within("depth", self.depth, 0.003, 0.05)?;
        if self.tie_spacing != 0.0 {
            within("tieSpacing", self.tie_spacing, 0.2, 5.0)?;
        }
        within("tieDiameter", self.tie_diameter, 0.005, 0.1)
    }
}

/// The boards round an opening, standing on the wall's face, in place of its plain casing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpeningTrim {
    /// The faces of the wall that carry it.
    pub sides: OpeningSides,
    /// Width and thickness of the side boards (m).
    pub width: f64,
    pub thickness: f64,
    /// Height of the head board (m).
    pub head: f64,
    /// How far the head board runs past the side boards (m).
    pub head_overhang: f64,
    /// Thickness of the cap on the head board (m); 0 for none.
    pub cap: f64,
    /// Thickness of a window's sill board (m); 0 for none.
    pub sill: f64,
    /// How far the sill, and half as much the cap, stand out over the boards (m).
    pub projection: f64,
    /// Height of the board under the sill (m); 0 for none.
    pub apron: f64,
    /// Height of the blocks at the feet of a door's side boards (m); 0 for none.
    pub plinth: f64,
    /// Width of the block at the crown of an arched top (m); 0 for none.
    pub keystone: f64,
    pub material: Option<String>,
}

impl Default for OpeningTrim {
    fn default() -> Self {
        OpeningTrim {
            sides: OpeningSides { left: true, right: true, ..OpeningSides::NONE },
            width: 0.09,
            thickness: 0.02,
            head: 0.12,
            head_overhang: 0.0,
            cap: 0.0,
            sill: 0.0,
            projection: 0.0,
            apron: 0.0,
            plinth: 0.0,
            keystone: 0.0,
            material: None,
        }
    }
}

impl OpeningTrim {
    pub fn check(&self) -> Result<(), String> {
        within("width", self.width, 0.01, 0.5)?;
        within("thickness", self.thickness, 0.002, 0.2)?;
        // Less would show the rough opening over the frame.
        within("headBoardHeight", self.head, 0.12, 0.6)?;
        for (name, v) in
            [("headOverhang", self.head_overhang), ("capThickness", self.cap), ("sillThickness", self.sill), ("projection", self.projection)]
        {
            within(name, v, 0.0, 0.3)?;
        }
        within("apronHeight", self.apron, 0.0, 0.5)?;
        within("plinthHeight", self.plinth, 0.0, 1.0)?;
        within("keystoneWidth", self.keystone, 0.0, 0.5)
    }

    /// Whether it stands on the wall's left or right face.
    pub fn on(&self, left: bool) -> bool {
        if left { self.sides.left } else { self.sides.right }
    }
}

/// How a wainscot is made up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WainscotStyle {
    /// Rails and stiles round recessed flat panels.
    #[default]
    Flat,
    /// The same with a raised field in each panel.
    Raised,
    /// Flat boards with battens over the joints.
    BoardAndBatten,
    /// Level boards with a gap between them.
    Shiplap,
}

impl WainscotStyle {
    pub const ALL: [WainscotStyle; 4] = [WainscotStyle::Flat, WainscotStyle::Raised, WainscotStyle::BoardAndBatten, WainscotStyle::Shiplap];

    pub fn key(self) -> &'static str {
        match self {
            WainscotStyle::Flat => "flat",
            WainscotStyle::Raised => "raised",
            WainscotStyle::BoardAndBatten => "boardAndBatten",
            WainscotStyle::Shiplap => "shiplap",
        }
    }

    pub fn parse(s: &str) -> Option<WainscotStyle> {
        WainscotStyle::ALL.into_iter().find(|e| e.key().eq_ignore_ascii_case(s.trim()))
    }
}

/// Panelling on a room's walls from the floor up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wainscot {
    pub style: WainscotStyle,
    /// Its height above the floor, the cap included (m).
    pub height: f64,
    /// The width a panel, or the distance between battens, comes near (m); the height of a shiplap board.
    pub panel: f64,
    /// Width of the rails and stiles, or of a batten (m).
    pub rail: f64,
    /// How far its rails stand out of the wall (m).
    pub thickness: f64,
    /// Thickness of the cap rail (m); 0 for none.
    pub cap: f64,
    pub material: Option<String>,
}

impl Default for Wainscot {
    fn default() -> Self {
        Wainscot { style: WainscotStyle::Flat, height: 1.0, panel: 0.5, rail: 0.09, thickness: 0.024, cap: 0.03, material: None }
    }
}

impl Wainscot {
    pub fn check(&self) -> Result<(), String> {
        within("height", self.height, 0.1, 10.0)?;
        within("panelSize", self.panel, 0.05, 5.0)?;
        within("railWidth", self.rail, 0.01, 0.4)?;
        within("thickness", self.thickness, 0.006, 0.2)?;
        within("capThickness", self.cap, 0.0, 0.2)?;
        let framed = matches!(self.style, WainscotStyle::Flat | WainscotStyle::Raised | WainscotStyle::BoardAndBatten);
        if framed && self.rail * 2.0 + self.cap + 0.05 > self.height {
            return Err("two rails do not fit in `height`".to_string());
        }
        if framed && self.rail * 1.5 > self.panel {
            return Err("`panelSize` must be at least one and a half times `railWidth`".to_string());
        }
        Ok(())
    }
}

/// How a ceiling's beams lie.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CeilingBeamLayout {
    /// Side by side, one way.
    #[default]
    Beams,
    /// A grid with a border round the room.
    Coffers,
}

/// Beams under a room's flat ceiling.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CeilingBeams {
    pub layout: CeilingBeamLayout,
    /// The distance between beam centres they come near (m).
    pub spacing: f64,
    /// Cross-section of a beam (m).
    pub width: f64,
    pub depth: f64,
    /// The way the beams run, in degrees counter-clockwise from +x; `None` runs them across the
    /// room's short way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<f64>,
    /// Size of the molding in the corners of each coffer (m); 0 for none.
    pub molding: f64,
    pub material: Option<String>,
}

impl Default for CeilingBeams {
    fn default() -> Self {
        CeilingBeams { layout: CeilingBeamLayout::Beams, spacing: 1.2, width: 0.15, depth: 0.18, direction: None, molding: 0.0, material: None }
    }
}

impl CeilingBeams {
    pub fn check(&self) -> Result<(), String> {
        within("spacing", self.spacing, 0.2, 20.0)?;
        within("width", self.width, 0.02, 1.0)?;
        within("depth", self.depth, 0.02, 1.0)?;
        within("moldingSize", self.molding, 0.0, 0.3)?;
        if self.direction.is_some_and(|d| !d.is_finite()) {
            return Err("`direction` must be a finite angle".to_string());
        }
        if self.width * 1.5 > self.spacing {
            return Err("`spacing` must be at least one and a half times `width`".to_string());
        }
        if self.molding > self.depth || 2.0 * self.molding + self.width * 1.2 > self.spacing {
            return Err("`moldingSize` does not fit between the beams".to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ArchModel, Opening, Room, Wall};
    use super::*;
    use cadcraft_geom::Vec2;

    #[test]
    fn objects_without_trim_store_none_and_unusable_trim_is_dropped_on_load() {
        for v in [serde_json::to_value(Wall::default()), serde_json::to_value(Opening::default()), serde_json::to_value(Room::default())] {
            let v = v.expect("json");
            for key in ["trim", "wainscot", "ceiling_beams"] {
                assert!(v.get(key).is_none(), "{key}");
            }
        }
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::ZERO, Vec2::new(5.0, 0.0), 0.2));
        m.walls[0].trim = Some(WallTrim { corner: f64::NAN, ..Default::default() });
        m.push_opening(Opening { host: w, offset: 2.0, trim: Some(OpeningTrim { width: -1.0, ..Default::default() }), ..Default::default() });
        let polygon = vec![Vec2::ZERO, Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0)];
        m.rooms.push(Room {
            polygon,
            wainscot: Some(Wainscot { panel: 0.05, ..Default::default() }),
            ceiling_beams: Some(CeilingBeams { spacing: 1e300, ..Default::default() }),
            ..Default::default()
        });
        assert!(m.validate().len() >= 4);
        assert!(m.walls[0].trim.is_none() && m.openings[0].trim.is_none());
        assert!(m.rooms[0].wainscot.is_none() && m.rooms[0].ceiling_beams.is_none());
    }
}
