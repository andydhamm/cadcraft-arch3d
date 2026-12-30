//! Wall types of the drawing's own: what each layer is for, which one is the main layer, and how the walls of a type take
//! their thickness from it.
//!
//! A type *rules* its walls once the `walltype` commands made or changed it ([`WallType::rules`]). The types a drawing
//! starts with, and all types of older drawings, don't: their walls keep the thickness they were drawn with.

use serde::{Deserialize, Serialize};

use super::{ArchModel, LumberSize, RefSide, Side, Wall, WallLayer, WallSplit, WallType, is_glass_type};

/// Most layers in one type.
pub const MAX_WALL_LAYERS: usize = 24;
/// Most wall types in a drawing.
pub const MAX_WALL_TYPES: usize = 512;
/// The thinnest and the thickest layer (m).
pub const LAYER_THICKNESS: (f64, f64) = (1e-4, 1.5);
/// The thickest wall a type may make (m).
pub const MAX_TYPE_THICKNESS: f64 = 1.5;
/// The longest name of a type, a layer or its material, in characters.
pub const MAX_TYPE_NAME: usize = 80;
/// The heaviest line between layers (mm).
pub const MAX_LAYER_LINE: f64 = 2.11;
/// The largest R-value one can type in.
pub const MAX_R_VALUE: f64 = 1000.0;
/// The least height of the part below, and what must be left over it (m).
pub const MIN_PONY: f64 = 0.1;
/// Two thicknesses this near are the same (m).
const SAME: f64 = 1e-9;

/// What a layer of a wall is for. It says which layers run on where walls meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LayerFunction {
    Finish,
    Sheathing,
    Structure,
    Insulation,
    Air,
    Board,
}

impl LayerFunction {
    pub const ALL: [LayerFunction; 6] = [
        LayerFunction::Finish,
        LayerFunction::Sheathing,
        LayerFunction::Structure,
        LayerFunction::Insulation,
        LayerFunction::Air,
        LayerFunction::Board,
    ];

    pub fn key(self) -> &'static str {
        match self {
            LayerFunction::Finish => "finish",
            LayerFunction::Sheathing => "sheathing",
            LayerFunction::Structure => "structure",
            LayerFunction::Insulation => "insulation",
            LayerFunction::Air => "air",
            LayerFunction::Board => "board",
        }
    }

    pub fn from_key(key: &str) -> Option<LayerFunction> {
        LayerFunction::ALL.into_iter().find(|f| f.key() == key)
    }

    /// Where two walls meet, a layer runs on through the ones that are weaker than it: studs through everything, tiles
    /// and other finishes only through an air gap.
    pub fn strength(self) -> u8 {
        match self {
            LayerFunction::Structure => 6,
            LayerFunction::Sheathing => 5,
            LayerFunction::Insulation => 4,
            LayerFunction::Board => 3,
            LayerFunction::Finish => 2,
            LayerFunction::Air => 1,
        }
    }

    /// How a layer of this kind is filled in a plan or a section when it says nothing itself: a hatch pattern, or nothing.
    pub fn fill(self) -> &'static str {
        match self {
            LayerFunction::Structure => "ANSI31",
            LayerFunction::Insulation => "ZIGZAG",
            _ => NO_FILL,
        }
    }
}

/// The fill of a layer that is only its outline.
pub const NO_FILL: &str = "none";
/// The fill of a layer that is all ink.
pub const SOLID_FILL: &str = "solid";

/// Where dimensions of a wall measure to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DimensionTo {
    /// Its two faces.
    #[default]
    Surface,
    /// The two faces of its main layer.
    MainLayer,
    /// The middle between its faces.
    Center,
}

impl DimensionTo {
    pub const ALL: [DimensionTo; 3] = [DimensionTo::Surface, DimensionTo::MainLayer, DimensionTo::Center];

    pub fn key(self) -> &'static str {
        match self {
            DimensionTo::Surface => "surface",
            DimensionTo::MainLayer => "mainLayer",
            DimensionTo::Center => "center",
        }
    }

    pub fn from_key(key: &str) -> Option<DimensionTo> {
        DimensionTo::ALL.into_iter().find(|d| d.key() == key)
    }
}

/// A wall is thicker than this (m).
const MIN_TOTAL: f64 = 1e-4;

/// Another type under the wall's own, up to a height: a pony wall.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BelowPart {
    pub wall_type: String,
    /// From the wall's bottom (m).
    pub height: f64,
}

/// Which part of a wall layers belong to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WallPart {
    #[default]
    Whole,
    Below,
    Above,
}

impl WallPart {
    pub fn key(self) -> &'static str {
        match self {
            WallPart::Whole => "whole",
            WallPart::Below => "below",
            WallPart::Above => "above",
        }
    }
}

/// A part of a wall with the type that rules it.
#[derive(Clone, Copy, Debug)]
pub struct LayeredPart<'a> {
    pub part: WallPart,
    pub ty: &'a WallType,
    /// Where it starts and ends above the wall's bottom (m); `None`: at the wall's own top.
    pub from: f64,
    pub to: Option<f64>,
    /// How far its middle lies out of the wall's line, to the outside (m): the upper part of a pony wall stands with the
    /// outer face of its main layer over that of the lower one, studs over studs.
    pub out: f64,
}

impl LayeredPart<'_> {
    /// How far its middle lies to the left of the wall's line, where `outer` is the wall's outer side.
    pub fn left(&self, outer: Side) -> f64 {
        if outer == Side::Right { -self.out } else { self.out }
    }

    /// The offsets of its boundaries left of the wall's line, from the outside face in.
    pub fn offsets(&self, outer: Side) -> Vec<f64> {
        ArchModel::boundary_offsets(self.ty, outer).into_iter().map(|n| n + self.left(outer)).collect()
    }
}

impl RefSide {
    /// The face of a wall that stays when its type gets thicker, as the commands spell it. A type is drawn with its outside
    /// on the right, so its left face is the inside one.
    pub fn key(self) -> &'static str {
        match self {
            RefSide::Right => "outside",
            RefSide::Left => "inside",
            RefSide::Centre => "center",
        }
    }

    pub fn from_key(key: &str) -> Option<RefSide> {
        [RefSide::Right, RefSide::Left, RefSide::Centre].into_iter().find(|r| r.key() == key)
    }
}

impl WallLayer {
    /// What it is for: what it says, or for a layer of an older type what its name tells.
    pub fn role(&self) -> LayerFunction {
        self.function.unwrap_or_else(|| match self.name.trim().to_ascii_lowercase().as_str() {
            "siding" => LayerFunction::Finish,
            "sheathing" => LayerFunction::Sheathing,
            "drywall" => LayerFunction::Board,
            _ => LayerFunction::Structure,
        })
    }

    /// How it is filled: `none`, `solid` or the name of a hatch pattern.
    pub fn filling(&self) -> &str {
        self.fill.as_deref().unwrap_or(self.role().fill())
    }

    fn check(&self, n: usize) -> Result<(), String> {
        let (least, most) = LAYER_THICKNESS;
        if !(self.thickness.is_finite() && self.thickness >= least && self.thickness <= most) {
            return Err(format!("layer {n}: `thickness` must be from {least} to {most} m"));
        }
        checked_name(&format!("layer {n}: `material`"), &self.material)?;
        if !self.name.trim().is_empty() {
            checked_name(&format!("layer {n}: `name`"), &self.name)?;
        }
        if let Some(fill) = &self.fill
            && fill != NO_FILL
            && fill != SOLID_FILL
            && crate::library::pattern(fill).is_none()
        {
            return Err(format!("layer {n}: unknown fill `{fill}`: none, solid or a hatch pattern such as ANSI31 or ZIGZAG"));
        }
        if self.line.is_some_and(|v| !(v.is_finite() && (0.0..=MAX_LAYER_LINE).contains(&v))) {
            return Err(format!("layer {n}: `line` must be from 0 to {MAX_LAYER_LINE} mm"));
        }
        if self.r_value.is_some_and(|v| !(v.is_finite() && (0.0..=MAX_R_VALUE).contains(&v))) {
            return Err(format!("layer {n}: `rValue` must be from 0 to {MAX_R_VALUE}"));
        }
        Ok(())
    }
}

/// `text` says something and is not too long to be the name `what`.
fn checked_name(what: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err(format!("{what} is empty"));
    }
    if text.chars().count() > MAX_TYPE_NAME {
        return Err(format!("{what} is longer than {MAX_TYPE_NAME} characters"));
    }
    if text.chars().any(char::is_control) {
        return Err(format!("{what} holds a character that can't be shown"));
    }
    Ok(())
}

impl WallType {
    /// All its layers together (m).
    pub fn total(&self) -> f64 {
        self.layers.iter().map(|l| l.thickness).sum()
    }

    /// The sum of the R-values its layers were given; `None` when none has one.
    pub fn r_total(&self) -> Option<f64> {
        let given: Vec<f64> = self.layers.iter().filter_map(|l| l.r_value).collect();
        (!given.is_empty()).then(|| given.iter().sum())
    }

    /// Its main layer, counted from 0 from outside: the one it names, else its structure, else its thickest layer.
    pub fn main(&self) -> Option<usize> {
        if let Some(n) = self.main_layer.and_then(|n| usize::try_from(n).ok()).filter(|n| (1..=self.layers.len()).contains(n)) {
            return Some(n - 1);
        }
        let thickest = |only: bool| {
            let of = self.layers.iter().enumerate().filter(|(_, l)| !only || l.role() == LayerFunction::Structure);
            of.fold(None, |best: Option<(usize, f64)>, (i, l)| if best.is_some_and(|b| b.1 >= l.thickness) { best } else { Some((i, l.thickness)) })
        };
        thickest(true).or_else(|| thickest(false)).map(|(i, _)| i)
    }

    /// The boundaries of its layers from the outside face: 0, then the end of each layer (m).
    pub fn boundaries(&self) -> Vec<f64> {
        let mut at = 0.0;
        std::iter::once(0.0)
            .chain(self.layers.iter().map(|l| {
                at += l.thickness;
                at
            }))
            .collect()
    }

    /// How far the outer face of the main layer lies out of the middle of the type (m).
    fn main_out(&self) -> f64 {
        self.total() / 2.0 - self.main_band().0
    }

    /// Whether a wall of this type is an outside one when nobody says: its layers have an outer and an inner side. That is
    /// so with sheathing or an air gap on one side of the main layer alone, that being the outer one, and with a finish
    /// outside and none inside. The same on both sides is a partition; a main layer that is bare outside makes an outside
    /// wall when it is masonry.
    pub fn is_outside(&self) -> bool {
        let Some(main) = self.main() else { return false };
        let (outer, inner) = (self.layers.get(..main).unwrap_or_default(), self.layers.get(main + 1..).unwrap_or_default());
        let has = |side: &[WallLayer], f: LayerFunction| side.iter().any(|l| l.role() == f);
        let weather = |side: &[WallLayer]| has(side, LayerFunction::Sheathing) || has(side, LayerFunction::Air);
        match (outer, inner) {
            ([], _) if !weather(inner) => self.layers.get(main).is_some_and(|l| super::foundation::is_masonry(&l.material)),
            _ if weather(outer) != weather(inner) => weather(outer),
            _ => has(outer, LayerFunction::Finish) && !has(inner, LayerFunction::Finish),
        }
    }

    /// Where its main layer starts and ends, from the outside face (m).
    pub fn main_band(&self) -> (f64, f64) {
        let at = self.boundaries();
        let of = |i: usize| Some((*at.get(i)?, *at.get(i + 1)?));
        self.main().and_then(of).unwrap_or((0.0, self.total()))
    }

    /// What is wrong with the type by itself, if anything.
    pub fn check(&self) -> Result<(), String> {
        checked_name("`name`", &self.name)?;
        if self.layers.is_empty() {
            return Err("a wall type needs at least one layer".into());
        }
        if self.layers.len() > MAX_WALL_LAYERS {
            return Err(format!("`layers` holds {}: at most {MAX_WALL_LAYERS} layers", self.layers.len()));
        }
        self.layers.iter().enumerate().try_for_each(|(i, l)| l.check(i + 1))?;
        let total = self.total();
        if total > MAX_TYPE_THICKNESS + SAME {
            return Err(format!("the layers are {total:.3} m together: at most {MAX_TYPE_THICKNESS} m"));
        }
        let n = self.layers.len();
        if self.main_layer.is_some_and(|m| m == 0 || usize::try_from(m).map_or(true, |m| m > n)) {
            return Err(format!("`mainLayer` must be the number of a layer, from 1 (outside) to {n}"));
        }
        let structure = self.layers.iter().filter(|l| l.role() == LayerFunction::Structure).count();
        if self.main_layer.is_none() && structure > 1 {
            return Err(format!("{structure} layers are structure: say with `mainLayer` which one is the main layer"));
        }
        if self.total() <= MIN_TOTAL {
            return Err(format!("the layers are {:.4} m thick together: a wall must be more than {MIN_TOTAL} m", self.total()));
        }
        self.stud.as_ref().map_or(Ok(()), |s| s.check("studSize"))?;
        if let Some(v) = self.stud_spacing {
            if !(v.is_finite() && (0.1..=5.0).contains(&v)) {
                return Err("`studSpacing` must be from 0.1 to 5 m".into());
            }
        }
        if let Some(below) = &self.below {
            if below.wall_type.trim().eq_ignore_ascii_case(self.name.trim()) {
                return Err(format!("`{}` can't be below itself", self.name));
            }
            if !(below.height.is_finite() && below.height >= MIN_PONY && below.height <= 100.0) {
                return Err(format!("`below.height` must be from {MIN_PONY} to 100 m"));
            }
        }
        Ok(())
    }
}

/// A stud asked for by a wall type.
pub struct TypeStud<'a> {
    pub size: Option<&'a LumberSize>,
    pub spacing: Option<f64>,
}

impl ArchModel {
    /// The type `name` when it rules its walls.
    pub fn ruling_type(&self, name: &str) -> Option<&WallType> {
        if name.is_empty() {
            return None;
        }
        self.wall_type(name).filter(|t| t.rules && !t.layers.is_empty())
    }

    /// Whether any wall may take its layers from a type.
    pub fn has_ruling_types(&self) -> bool {
        self.types.iter().any(|t| t.rules)
    }

    /// The type that rules `w` as a whole, and so its thickness. A room divider has no body, and a retaining wall is one of
    /// its own: neither has layers.
    pub fn wall_ruler(&self, w: &Wall) -> Option<&WallType> {
        if w.divider || w.retaining { None } else { self.ruling_type(&w.wall_type) }
    }

    /// The type under `t`, when `t` is a pony wall's.
    pub fn type_below<'a>(&'a self, t: &'a WallType) -> Option<(&'a WallType, f64)> {
        let below = t.below.as_ref()?;
        self.ruling_type(&below.wall_type).map(|b| (b, below.height))
    }

    /// Whether walls of the type `t` are outside ones when nobody says: it says so itself, or what is below it does.
    pub fn is_outside_type(&self, t: &WallType) -> bool {
        t.is_outside() || self.type_below(t).is_some_and(|(b, _)| b.is_outside())
    }

    /// The parts of `w` that have layers, from the floor up: none for a wall no type rules, nor for a part that is not as
    /// thick as its type (another command made it with a thickness of its own).
    pub fn layered_parts<'a>(&'a self, w: &Wall) -> Vec<LayeredPart<'a>> {
        if w.divider || w.retaining || !self.has_ruling_types() {
            return Vec::new();
        }
        let fits = |t: &WallType, thickness: f64| (t.total() - thickness).abs() < 1e-6;
        let own = self.ruling_type(&w.wall_type);
        let Some(split) = &w.split else {
            return own
                .filter(|t| fits(t, w.thickness))
                .map(|ty| LayeredPart { part: WallPart::Whole, ty, from: 0.0, to: None, out: 0.0 })
                .into_iter()
                .collect();
        };
        // The type of a pony wall is that of its upper part; one split by hand has the lower one's.
        let (low, high) = match own.and_then(|t| self.type_below(t).map(|(b, _)| (b, t))) {
            Some((b, t)) => (Some(b), Some(t)),
            None => (own, self.ruling_type(&split.upper)),
        };
        let low =
            low.filter(|t| fits(t, w.thickness)).map(|ty| LayeredPart { part: WallPart::Below, ty, from: 0.0, to: Some(split.height), out: 0.0 });
        let below = low.map(|p| p.ty);
        let high = high.filter(|t| fits(t, split.upper_thickness)).map(|ty| {
            let out = below.map_or(0.0, |low| low.main_out() - ty.main_out());
            LayeredPart { part: WallPart::Above, ty, from: split.height, to: None, out }
        });
        low.into_iter().chain(high).collect()
    }

    /// The part of `w` its framing, and what else measures to its structure, goes by: the upper one of a pony wall.
    pub fn framed_part<'a>(&'a self, w: &Wall) -> Option<&'a WallType> {
        self.layered_parts(w).last().map(|p| p.ty)
    }

    /// What the type of `w` says about its studs.
    pub fn type_stud<'a>(&'a self, w: &Wall) -> Option<TypeStud<'a>> {
        self.framed_part(w).map(|t| TypeStud { size: t.stud.as_ref(), spacing: t.stud_spacing })
    }

    /// From where to where the main layer of `w` lies, left of the wall's line, where `outer` is its outer side; that of
    /// its lowest part, or of its framed one. `None` for a wall no type rules.
    pub fn main_layer(&self, w: &Wall, outer: Side, lowest: bool) -> Option<(f64, f64)> {
        let parts = self.layered_parts(w);
        let part = if lowest { parts.first() } else { parts.last() }?;
        let i = part.ty.main()?;
        let at = part.offsets(outer);
        let (a, b) = (*at.get(i)?, *at.get(i + 1)?);
        Some((a.min(b), a.max(b)))
    }

    /// `w` as its frame sees it: with the studs of its type where it says nothing itself.
    pub fn framed_wall<'a>(&self, w: &'a Wall) -> std::borrow::Cow<'a, Wall> {
        let Some(t) = self.type_stud(w).filter(|t| t.size.is_some() || t.spacing.is_some()) else { return std::borrow::Cow::Borrowed(w) };
        let mut framing = w.framing.as_deref().cloned().unwrap_or_default();
        framing.stud = framing.stud.or_else(|| t.size.cloned());
        framing.stud_spacing = framing.stud_spacing.or(t.spacing);
        std::borrow::Cow::Owned(Wall { framing: Some(Box::new(framing)), ..w.clone() })
    }

    /// Whether the wall `was` of `before` was split by hand and gets a lower part by its type as `now` here.
    pub fn loses_split(&self, before: &ArchModel, was: &Wall, now: &Wall) -> bool {
        let below = |m: &ArchModel, w: &Wall| m.wall_ruler(w).is_some_and(|t| m.type_below(t).is_some());
        was.split.is_some() && !below(before, was) && below(self, now)
    }

    /// Give `w` the thickness, the layers and the lower part of the type that rules it. The line of the wall stays. A wall
    /// no type rules keeps what it has, but for the upper part of one split by hand.
    pub fn follow_type(&self, w: &mut Wall) {
        let Some(t) = self.wall_ruler(w) else {
            if let Some(split) = &mut w.split
                && let Some(upper) = self.wall_type(&split.upper).filter(|t| t.rules)
            {
                split.upper_thickness = upper.total();
            }
            return;
        };
        let bands = |t: &WallType| t.layers.iter().map(|l| (l.label().to_string(), l.thickness)).collect::<Vec<_>>();
        match self.type_below(t) {
            Some((below, height)) => {
                w.thickness = below.total();
                w.layers = bands(below);
                w.split = Some(WallSplit::new(height, t.name.clone(), t.total()));
            }
            None => {
                w.thickness = t.total();
                w.layers = bands(t);
                // What stood under it by the type is gone with it; a split made by hand stays.
                if w.split.as_ref().is_some_and(|s| s.upper.eq_ignore_ascii_case(&t.name)) {
                    w.split = None;
                }
                if let Some(split) = &mut w.split
                    && let Some(upper) = self.types.iter().find(|u| u.rules && u.name.eq_ignore_ascii_case(&split.upper))
                {
                    split.upper_thickness = upper.total();
                }
            }
        }
    }

    /// The walls that are made of the type `name`, in whole or in part, in their order.
    pub fn walls_of_type(&self, name: &str) -> Vec<&Wall> {
        let is = |n: &str| n.trim().eq_ignore_ascii_case(name.trim());
        let through = |n: &str| self.ruling_type(n).and_then(|t| t.below.as_ref()).is_some_and(|b| is(&b.wall_type));
        self.walls
            .iter()
            .filter(|w| !w.divider && !w.retaining && (is(&w.wall_type) || through(&w.wall_type) || w.split.as_ref().is_some_and(|s| is(&s.upper))))
            .collect()
    }

    /// The types that have the type `name` below them.
    pub fn types_over(&self, name: &str) -> Vec<&WallType> {
        self.types.iter().filter(|t| t.below.as_ref().is_some_and(|b| b.wall_type.trim().eq_ignore_ascii_case(name.trim()))).collect()
    }

    /// What is wrong with the type `t` among the other types of the model, if anything.
    pub fn check_type(&self, t: &WallType) -> Result<(), String> {
        t.check()?;
        let Some(below) = &t.below else { return Ok(()) };
        let Some(b) = self.wall_type(below.wall_type.trim()).filter(|b| !is_glass_type(&b.name)) else {
            return Err(format!("unknown wall type `{}` below `{}`", below.wall_type, t.name));
        };
        if !b.rules {
            return Err(format!(
                "the walls of `{}` have thicknesses of their own: change it once, or make a type of your own, to put it below `{}`",
                b.name, t.name
            ));
        }
        if b.below.is_some() {
            return Err(format!("`{}` has a type below it itself, so it can't be below `{}`", b.name, t.name));
        }
        if let Some(over) = self.types_over(&t.name).first() {
            return Err(format!("`{}` is below `{}`, so it can't have a type below it", t.name, over.name));
        }
        if b.total() + SAME < t.total() {
            return Err(format!(
                "`{}` is {:.3} m thick: the part below must be at least as thick as `{}`, {:.3} m",
                b.name,
                b.total(),
                t.name,
                t.total()
            ));
        }
        Ok(())
    }

    /// The outside of a layer, by where the wall's outer side is: the offsets of the boundaries of `t` left of the wall's
    /// line, from the outside face in.
    pub fn boundary_offsets(t: &WallType, outer: Side) -> Vec<f64> {
        let half = t.total() / 2.0;
        let sign = if outer == Side::Right { 1.0 } else { -1.0 };
        t.boundaries().into_iter().map(|d| sign * (d - half)).collect()
    }
}

impl WallLayer {
    /// What it is called: its name, else its material.
    pub fn label(&self) -> &str {
        if self.name.trim().is_empty() { &self.material } else { &self.name }
    }
}

#[cfg(test)]
mod tests;
