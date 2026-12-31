use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::{Drawing, Entity, Layer, LayerRule, LayerState, MAX_LAYER_PATTERN, MAX_LAYER_RULES, Space, wildcard_match};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanKind {
    #[default]
    Floor,
    ReflectedCeiling,
    Roof,
    /// The lumber of a level: studs, joists or rafters inside thin walls.
    Framing,
}

/// The layers a plan draws the frame of the house on: its walls, its floors, the joists over its ceilings under a roof and
/// its roofs, and the sizes and the arrows beside them.
pub const LAYER_FRAME_WALL: &str = "S-FRAM-WALL";
pub const LAYER_FRAME_FLOOR: &str = "S-FRAM-FLOR";
pub const LAYER_FRAME_CEILING: &str = "S-FRAM-CLNG";
pub const LAYER_FRAME_ROOF: &str = "S-FRAM-ROOF";
pub const LAYER_FRAME_LABEL: &str = "S-FRAM-IDEN";
pub const FRAME_LAYERS: [&str; 5] = [LAYER_FRAME_WALL, LAYER_FRAME_FLOOR, LAYER_FRAME_CEILING, LAYER_FRAME_ROOF, LAYER_FRAME_LABEL];

/// The names of the two templates of kind framing.
pub const FRAMING_PLAN: &str = "Framing Plan";
pub const ROOF_FRAMING_PLAN: &str = "Roof Framing Plan";
/// The name of the plan of the joists over ceilings.
pub const CEILING_FRAMING_PLAN: &str = "Ceiling Framing Plan";

/// Whether `layer` is one of [`FRAME_LAYERS`].
pub fn is_frame_layer(layer: &str) -> bool {
    FRAME_LAYERS.iter().any(|l| l.eq_ignore_ascii_case(layer))
}

/// Which stage of a remodel a plan view shows: the house as built, the work to be demolished,
/// or the new work. A view without one draws as it always has: the After house when the drawing
/// has marks, the drawing as it stands when it has none. Only floor plans carry a stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanViewStage {
    /// Existing and demolished objects, with the rooms and roofs kept from before the first mark.
    #[default]
    AsBuilt,
    /// Existing and demolished objects, the demolished ones drawn dashed: what is to come out.
    Demolition,
    /// Existing and new objects, the demolished ones gone: what is to be built.
    NewWork,
}

impl PlanViewStage {
    pub fn key(self) -> &'static str {
        match self {
            PlanViewStage::AsBuilt => "asBuilt",
            PlanViewStage::Demolition => "demolition",
            PlanViewStage::NewWork => "new",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "asBuilt" => Some(Self::AsBuilt),
            "demolition" => Some(Self::Demolition),
            "new" => Some(Self::NewWork),
            _ => None,
        }
    }
}

impl PlanKind {
    pub fn key(self) -> &'static str {
        match self {
            PlanKind::Floor => "floor",
            PlanKind::ReflectedCeiling => "reflectedCeiling",
            PlanKind::Roof => "roof",
            PlanKind::Framing => "framing",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "floor" => Some(Self::Floor),
            "reflectedCeiling" | "reflected_ceiling" => Some(Self::ReflectedCeiling),
            "roof" => Some(Self::Roof),
            "framing" => Some(Self::Framing),
            _ => None,
        }
    }
}

/// How a view's kind is stored: a framing plan as a floor plan with `framing` beside it. A program that has no framing
/// plans reads it as a floor plan; a kind it does not know would cost it the whole building.
mod stored_kind {
    use super::PlanKind;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Default, Serialize, Deserialize)]
    #[serde(default)]
    struct Stored {
        kind: PlanKind,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        framing: bool,
    }

    pub fn serialize<S: Serializer>(kind: &PlanKind, s: S) -> Result<S::Ok, S::Error> {
        let framing = *kind == PlanKind::Framing;
        Stored { kind: if framing { PlanKind::Floor } else { *kind }, framing }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<PlanKind, D::Error> {
        Stored::deserialize(d).map(|v| if v.framing { PlanKind::Framing } else { v.kind })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AnnotationSet {
    pub layer: String,
    pub text_style: String,
    pub dim_style: String,
}

/// Which plan labels a view draws. Every flag has a default, so a partial object reads as the
/// defaults for the fields it leaves out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoomLabelShow {
    pub name: bool,
    pub area: bool,
    pub dimensions: bool,
    pub ceiling: bool,
    /// Schedule-number labels (phase 21); off by default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub numbers: bool,
    /// Type-mark labels (phase 31); off by default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub marks: bool,
}

impl Default for RoomLabelShow {
    fn default() -> Self {
        Self { name: true, area: false, dimensions: false, ceiling: false, numbers: false, marks: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceDisplay {
    pub level: u32,
    pub color: [u8; 3],
    pub transparency: u8,
}

impl Default for ReferenceDisplay {
    fn default() -> Self {
        Self { level: 0, color: [180, 180, 180], transparency: 50 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewZoom {
    pub center: [f64; 2],
    pub width: f64,
    pub height: f64,
}

impl Default for ViewZoom {
    fn default() -> Self {
        Self { center: [0.0, 0.0], width: 1.0, height: 1.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanView {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    #[serde(flatten, with = "stored_kind")]
    pub kind: PlanKind,
    pub layers: LayerState,
    pub annotation: AnnotationSet,
    pub labels: RoomLabelShow,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<ReferenceDisplay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom: Option<ViewZoom>,
    /// The remodel stage this view shows; left out when not set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<PlanViewStage>,
}

impl Default for PlanView {
    fn default() -> Self {
        Self {
            name: String::new(),
            level: None,
            kind: PlanKind::Floor,
            layers: LayerState { name: String::new(), layers: Vec::new(), rules: Vec::new(), ..LayerState::default() },
            annotation: AnnotationSet::default(),
            labels: RoomLabelShow::default(),
            reference: None,
            zoom: None,
            stage: None,
        }
    }
}

/// How visible a layer is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerLook {
    pub on: bool,
    pub frozen: bool,
    pub transparency: u8,
}

impl LayerLook {
    pub fn of(l: &Layer) -> Self {
        LayerLook { on: l.on, frozen: l.frozen, transparency: l.transparency }
    }

    /// Make `layer` so.
    pub fn give(self, layer: &mut Layer) {
        (layer.on, layer.frozen, layer.transparency) = (self.on, self.frozen, self.transparency);
    }
}

/// Which parts of a [`LayerLook`] are meant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LookParts {
    pub on: bool,
    pub frozen: bool,
    pub transparency: bool,
}

impl LookParts {
    pub const ALL: LookParts = LookParts { on: true, frozen: true, transparency: true };
    pub const ON: LookParts = LookParts { on: true, frozen: false, transparency: false };
    pub const FROZEN: LookParts = LookParts { on: false, frozen: true, transparency: false };

    pub const fn new(on: bool, frozen: bool, transparency: bool) -> LookParts {
        LookParts { on, frozen, transparency }
    }
}

/// A layer that a plan view changed. Its rules are about the plan: a sheet is drawn with the layer as it was found, and
/// so is the next plan view that opens, under its own rules.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanLayer {
    pub name: String,
    /// As it was before any plan view was opened.
    pub found: LayerLook,
    /// As the view made it.
    pub made: LayerLook,
}

impl PlanLayer {
    pub fn new(name: String, found: LayerLook, made: LayerLook) -> Self {
        PlanLayer { name, found, made }
    }

    /// How the layer, `now` in the layer list, was found, but for what was changed on it since the view was opened.
    pub fn found_of(&self, now: LayerLook) -> LayerLook {
        let (found, made) = (self.found, self.made);
        LayerLook {
            on: if now.on == made.on { found.on } else { now.on },
            frozen: if now.frozen == made.frozen { found.frozen } else { now.frozen },
            transparency: if now.transparency == made.transparency { found.transparency } else { now.transparency },
        }
    }

    /// Make `layer` as [`Self::found_of`] says.
    pub fn give_back(&self, layer: &mut Layer) {
        self.found_of(LayerLook::of(layer)).give(layer);
    }

    /// How the layer, `now` in the layer list, is on the sheets: as it was found. One of the frame of the house is there
    /// while a plan view shows it: nothing but what one drew on it oneself lies on it there.
    fn on_sheets(&self, now: LayerLook) -> LayerLook {
        let found = self.found_of(now);
        LayerLook { on: found.on || (now.on && is_frame_layer(&self.name)), ..found }
    }

    /// [`Self::give_back`] for every one of `changed` that is among `layers`.
    pub fn give_back_all(changed: &[PlanLayer], layers: &mut [Layer]) {
        let changed = by_layer(changed);
        for l in layers.iter_mut().filter(|_| !changed.is_empty()) {
            if let Some(c) = changed.get(&l.name.to_ascii_lowercase()) {
                c.give_back(l);
            }
        }
    }
}

/// `records` by the name of their layer in lower case.
fn by_layer(records: &[PlanLayer]) -> HashMap<String, &PlanLayer> {
    records.iter().map(|c| (c.name.to_ascii_lowercase(), c)).collect()
}

impl LookParts {
    /// `now` in these parts, `found` in the others.
    pub fn of(self, now: LayerLook, found: LayerLook) -> LayerLook {
        LayerLook {
            on: if self.on { now.on } else { found.on },
            frozen: if self.frozen { now.frozen } else { found.frozen },
            transparency: if self.transparency { now.transparency } else { found.transparency },
        }
    }

    /// The parts that are meant in both.
    pub fn and(self, o: LookParts) -> LookParts {
        LookParts::new(self.on && o.on, self.frozen && o.frozen, self.transparency && o.transparency)
    }

    /// These parts but for those of `o`.
    pub fn without(self, o: LookParts) -> LookParts {
        self.and(LookParts::new(!o.on, !o.frozen, !o.transparency))
    }
}

impl Drawing {
    /// Say how each layer is without the plan views, `found(layer, before)` of how that was until now.
    pub fn find_layers(&mut self, found: impl Fn(&Layer, LayerLook) -> LayerLook) {
        let before = by_layer(&self.arch.plan_layers);
        let record = |l: &Layer| {
            let now = LayerLook::of(l);
            let was = before.get(&l.name.to_ascii_lowercase()).map_or(now, |r| r.found_of(now));
            let found = found(l, was);
            (found != now).then(|| PlanLayer::new(l.name.clone(), found, now))
        };
        let records = self.layers.iter().filter_map(record).collect();
        self.arch.plan_layers = records;
    }

    /// Somebody set the parts of each layer that `set` names, be it to what they were already: these are one's own now, on
    /// the sheets and under the next plan view too. The drawing says so from then on, or a reader would have to guess whose
    /// doing they are ([`Self::learn_plan_layers`]).
    pub fn own_layers(&mut self, set: impl Fn(&Layer) -> LookParts) {
        self.arch.plan_layers_kept |= !self.arch.is_empty();
        if !self.arch.plan_layers.is_empty() {
            self.find_layers(|l, found| set(l).of(LayerLook::of(l), found));
        }
    }

    /// What a copy of the layers keeps of the plan views ([`crate::LayerState::plan_layers`]). In a drawing without a house
    /// there is nothing to say.
    pub fn plan_layers_for_copy(&self) -> Option<Vec<PlanLayer>> {
        (!self.arch.is_empty() || !self.arch.plan_layers.is_empty()).then(|| self.arch.plan_layers.clone())
    }

    /// Whether a plan view made one of these `parts` of the layer `name` what it is.
    pub fn is_plan_views_own(&self, name: &str, parts: LookParts) -> bool {
        self.arch.plan_layers.iter().any(|r| r.name.eq_ignore_ascii_case(name) && parts.of(r.made, r.found) != r.found)
    }

    /// Forget what plan views changed on the layers that `gone` names: a new one of that name has nothing to do with it.
    pub fn forget_plan_layers(&mut self, gone: impl Fn(&str) -> bool) {
        if self.arch.plan_layers.iter().any(|r| gone(&r.name)) {
            self.arch.plan_layers.retain(|r| !gone(&r.name));
        }
    }

    /// How what lies on a sheet is drawn on the layer `name`, where the open or the last plan view made that layer
    /// different.
    pub fn look_on_sheets(&self, name: &str) -> Option<LayerLook> {
        let record = self.arch.plan_layers.iter().find(|r| r.name.eq_ignore_ascii_case(name))?;
        let now = LayerLook::of(self.layer(name)?);
        Some(record.on_sheets(now)).filter(|look| *look != now)
    }

    /// The drawing with every layer as the plan views found it: how what lies on a sheet and is no plan is drawn. `None`
    /// when no plan view changed a layer.
    pub fn as_found(&self) -> Option<Drawing> {
        (!self.arch.plan_layers.is_empty()).then(|| {
            let mut found = self.clone();
            let records = std::mem::take(&mut found.arch.plan_layers);
            let records = by_layer(&records);
            for l in found.layers.iter_mut() {
                if let Some(r) = records.get(&l.name.to_ascii_lowercase()) {
                    r.on_sheets(LayerLook::of(l)).give(l);
                }
            }
            found
        })
    }

    /// The drawing as what lies in `space` is drawn there: on a layout with its layers [`Self::as_found`]. An object of the
    /// drawing itself knows that ([`Self::is_visible`]); whatever goes by the layers of what a block holds, or of an object
    /// that is not in the drawing yet, has to look here.
    pub fn shown_in(&self, space: &Space) -> Cow<'_, Drawing> {
        self.shown_on(space.is_paper())
    }

    /// [`Self::shown_in`] a layout (`paper`) or the model.
    pub fn shown_on(&self, paper: bool) -> Cow<'_, Drawing> {
        if paper { self.as_found().map_or(Cow::Borrowed(self), Cow::Owned) } else { Cow::Borrowed(self) }
    }

    /// How the layer of `e` is, for `e` itself: on a sheet as the plan views found it.
    pub(crate) fn look_for(&self, e: &Entity) -> LayerLook {
        let layer = &e.common.layer;
        let on_a_sheet = || !self.arch.plan_layers.is_empty() && self.layouts.iter().any(|l| l.entities.contains(e.handle));
        let found = if on_a_sheet() { self.look_on_sheets(layer) } else { None };
        found.or_else(|| self.layer(layer).map(LayerLook::of)).unwrap_or(LayerLook { on: true, ..Default::default() })
    }

    /// Work out what plan views changed on the layers, in a drawing of a program that keeps no record of it: the open one, or
    /// with none open the one that closed last, as its layers stay.
    pub fn learn_plan_layers(&mut self) {
        if self.arch.plan_layers_kept || !self.arch.plan_layers.is_empty() {
            return;
        }
        let open = self.arch.active_plan_view.as_deref().and_then(|v| self.arch.plan_view(v));
        let records = self.changes_under(open, &self.layers);
        if open.is_some() || !records.is_empty() {
            self.arch.plan_layers = records;
            self.arch.plan_layers_kept = true;
        }
    }

    /// What plan views had changed on `saved`, a copy of the layers that says nothing of it; nothing for a copy of one's own.
    pub fn plan_layers_in(&self, saved: &[Layer]) -> Vec<PlanLayer> {
        self.changes_under(None, saved)
    }

    /// What plan views had changed on the layers `saved` when `open` was the open one, or the view that explains them best
    /// ([`Self::view_behind`]). Each part of a layer that is as the view makes it is the view's doing, any other is one's own;
    /// whether one had turned off oneself what the view turns off as well nobody can tell. What the view leaves as it was is
    /// from the view before it, and so on: Electrical turns no layer on, and a roof plan leaves the layers it turns off as
    /// faded as they were.
    fn changes_under(&self, open: Option<&PlanView>, saved: &[Layer]) -> Vec<PlanLayer> {
        let now: Vec<LayerLook> = saved.iter().map(LayerLook::of).collect();
        let mut found = now.clone();
        let mut left = vec![LookParts::ALL; saved.len()];
        let mut view = open.or_else(|| self.view_behind(saved, &left));
        while let Some(v) = view {
            let looks = saved.iter().zip(v.looks_of(saved)).zip(v.sets(saved));
            for (((l, (plain, made)), sets), (found, left)) in looks.zip(found.iter_mut().zip(&mut left)) {
                let was = PlanLayer::new(l.name.clone(), plain, made).found_of(LayerLook::of(l));
                *found = left.and(sets).of(was, *found);
                *left = left.without(sets);
            }
            // It has changed something of what was left, so this ends.
            view = self.view_behind(saved, &left);
        }
        let changed = saved.iter().zip(found.into_iter().zip(now)).filter(|(_, (found, now))| found != now);
        changed.map(|(l, (found, now))| PlanLayer::new(l.name.clone(), found, now)).collect()
    }

    /// The plan view that explains these `parts` of the layers `saved` best, if more than half of the layers it changes there
    /// are as it makes them. Only a view that had been open by then counts: it made its annotation layer. A drawing without a
    /// house has had none.
    fn view_behind(&self, saved: &[Layer], parts: &[LookParts]) -> Option<&PlanView> {
        let plain = |(l, parts): (&Layer, &LookParts)| parts.of(LayerLook::of(l), plain_look(&l.name)) == plain_look(&l.name);
        if self.arch.is_empty() || saved.iter().zip(parts).all(plain) {
            return None;
        }
        let had = |name: &str| name.is_empty() || saved.iter().any(|l| l.name.eq_ignore_ascii_case(name));
        let mut best: Option<(usize, &PlanView)> = None;
        for v in self.arch.plan_views.iter().filter(|v| had(&v.annotation.layer)) {
            let (mut changes, mut kept, mut same) = (0usize, 0usize, 0usize);
            for (((l, (plain, made)), sets), parts) in saved.iter().zip(v.looks_of(saved)).zip(v.sets(saved)).zip(parts) {
                let is_so = |parts: LookParts| parts.of(LayerLook::of(l), made) == made;
                let changed = parts.and(LookParts::new(plain.on != made.on, plain.frozen != made.frozen, plain.transparency != made.transparency));
                // What the view leaves as it was says nothing against it.
                same += usize::from(is_so(parts.and(sets)));
                if changed != LookParts::default() {
                    changes += 1;
                    kept += usize::from(is_so(changed));
                }
            }
            if kept * 2 > changes && best.is_none_or(|(n, _)| same > n) {
                best = Some((same, v));
            }
        }
        best.map(|(_, v)| v)
    }
}

/// How the layer `name` is in a drawing where nobody touched it.
fn plain_look(name: &str) -> LayerLook {
    LayerLook { on: !is_frame_layer(name), ..Default::default() }
}

impl PlanView {
    /// Give `layers` the state this view keeps. Only a framing plan turns the frame of the house on by a rule for
    /// every layer: in any other view a rule or a saved layer has to name it, or it is off.
    pub fn apply_layers(&self, layers: &mut [Layer]) {
        self.layers.apply(layers);
        let named = |l: &Layer| {
            let rule = self.layers.rules.iter().rev().find(|r| wildcard_match(&r.pattern, &l.name));
            self.layers.layers.iter().any(|s| s.name.eq_ignore_ascii_case(&l.name))
                || rule.is_some_and(|r| !r.pattern.trim().chars().all(|c| c == '*'))
        };
        if self.kind != PlanKind::Framing {
            layers.iter_mut().filter(|l| is_frame_layer(&l.name) && !named(l)).for_each(|l| l.on = false);
        }
    }

    /// How each of `layers` is in a drawing where nobody touched it, and how this view makes it then.
    fn looks_of(&self, layers: &[Layer]) -> Vec<(LayerLook, LayerLook)> {
        let plain = |l: &Layer| plain_look(&l.name);
        layers.iter().map(plain).zip(self.made_of(layers, plain)).collect()
    }

    /// Which parts of each of `layers` this view sets, whatever they were.
    fn sets(&self, layers: &[Layer]) -> Vec<LookParts> {
        let one = self.made_of(layers, |_| LayerLook { on: true, frozen: false, transparency: 0 });
        let other = self.made_of(layers, |_| LayerLook { on: false, frozen: true, transparency: 1 });
        one.into_iter().zip(other).map(|(a, b)| LookParts::new(a.on == b.on, a.frozen == b.frozen, a.transparency == b.transparency)).collect()
    }

    /// How this view makes each of `layers` that is as `before` says.
    fn made_of(&self, layers: &[Layer], before: impl Fn(&Layer) -> LayerLook) -> Vec<LayerLook> {
        let mut made: Vec<Layer> = layers.iter().map(|l| Layer::new(&l.name)).collect();
        made.iter_mut().for_each(|l| before(l).give(l));
        self.apply_layers(&mut made);
        made.iter().map(LayerLook::of).collect()
    }
}

pub const MAX_PLAN_VIEWS: usize = 64;
pub const MAX_PLAN_VIEW_NAME: usize = 64;

fn valid_layer_name(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 255 && !s.chars().any(|c| c.is_control() || "<>/\\\":;?*|,=`".contains(c))
}

fn valid_style_name(s: &str) -> bool {
    s.chars().count() <= 255 && !s.chars().any(|c| c.is_control())
}

pub fn validate_plan_view(v: &PlanView, level_count: usize) -> Result<(), String> {
    let trimmed = v.name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_PLAN_VIEW_NAME || trimmed.chars().any(|c| c.is_control()) {
        return Err("plan view name must be 1..=64 chars without control characters".into());
    }
    if let Some(level) = v.level {
        if level as usize >= level_count {
            return Err(format!("plan view `{trimmed}` level `{level}` is out of range"));
        }
    }
    if v.layers.rules.len() > MAX_LAYER_RULES {
        return Err(format!("plan view `{trimmed}` has more than {MAX_LAYER_RULES} rules"));
    }
    for rule in &v.layers.rules {
        if rule.pattern.trim().is_empty() || rule.pattern.chars().count() > MAX_LAYER_PATTERN || rule.pattern.chars().any(|c| c.is_control()) {
            return Err(format!("plan view `{trimmed}` has a bad layer rule pattern"));
        }
        if let Some(t) = rule.transparency {
            if t > 90 {
                return Err(format!("plan view `{trimmed}` has transparency {t}, max 90"));
            }
        }
    }
    if !v.annotation.layer.is_empty() && !valid_layer_name(&v.annotation.layer) {
        return Err(format!("plan view `{trimmed}` has an invalid annotation layer"));
    }
    if !valid_style_name(&v.annotation.text_style) {
        return Err(format!("plan view `{trimmed}` has an invalid text style"));
    }
    if !valid_style_name(&v.annotation.dim_style) {
        return Err(format!("plan view `{trimmed}` has an invalid dimension style"));
    }
    if let Some(reference) = v.reference {
        if reference.level as usize >= level_count {
            return Err(format!("plan view `{trimmed}` reference level {} is out of range", reference.level));
        }
        if reference.transparency > 90 {
            return Err(format!("plan view `{trimmed}` reference transparency {} is above 90", reference.transparency));
        }
    }
    if let Some(zoom) = v.zoom {
        if !zoom.center.iter().all(|v| v.is_finite()) || !zoom.width.is_finite() || !zoom.height.is_finite() {
            return Err(format!("plan view `{trimmed}` zoom is not finite"));
        }
        if !(0.0 < zoom.width && zoom.width <= 1e9) || !(0.0 < zoom.height && zoom.height <= 1e9) {
            return Err(format!("plan view `{trimmed}` zoom width and height must be in (0, 1e9]"));
        }
    }
    if v.layers.layers.len() > 4096 {
        return Err(format!("plan view `{trimmed}` has more than 4096 saved layers"));
    }
    if v.stage.is_some() && v.kind != PlanKind::Floor {
        return Err(format!("plan view `{trimmed}` stage is only for floor plans, not {}", v.kind.key()));
    }
    Ok(())
}

fn rule(pattern: &str, on: Option<bool>, transparency: Option<u8>) -> LayerRule {
    LayerRule { pattern: pattern.to_string(), on, transparency }
}

pub fn template_plan_views() -> Vec<PlanView> {
    vec![
        PlanView {
            name: "Working".into(),
            level: None,
            kind: PlanKind::Floor,
            layers: LayerState { name: "Working".into(), layers: Vec::new(), rules: vec![rule("*", Some(true), Some(0))], ..LayerState::default() },
            annotation: AnnotationSet { layer: "A-ANNO-NOTE".into(), text_style: String::new(), dim_style: String::new() },
            labels: RoomLabelShow { name: true, area: true, dimensions: false, ceiling: false, numbers: true, marks: false },
            reference: None,
            zoom: None,
            stage: None,
        },
        PlanView {
            name: "Floor Plan".into(),
            level: None,
            kind: PlanKind::Floor,
            layers: LayerState {
                name: "Floor Plan".into(),
                layers: Vec::new(),
                rules: vec![
                    rule("*", Some(true), Some(0)),
                    rule("E-*", Some(false), None),
                    rule("A-ROOF*", Some(false), None),
                    rule("C-*", Some(false), None),
                    rule("L-*", Some(false), None),
                ],
                ..LayerState::default()
            },
            annotation: AnnotationSet { layer: "A-ANNO-NOTE".into(), text_style: String::new(), dim_style: String::new() },
            labels: RoomLabelShow { name: true, area: true, dimensions: true, ceiling: false, numbers: true, marks: false },
            reference: None,
            zoom: None,
            stage: None,
        },
        PlanView {
            name: "Electrical".into(),
            level: None,
            kind: PlanKind::Floor,
            layers: LayerState {
                name: "Electrical".into(),
                layers: Vec::new(),
                rules: vec![rule("*", None, Some(70)), rule("E-*", Some(true), Some(0))],
                ..LayerState::default()
            },
            annotation: AnnotationSet { layer: "E-ANNO-NOTE".into(), text_style: String::new(), dim_style: String::new() },
            labels: RoomLabelShow { name: true, area: false, dimensions: false, ceiling: false, numbers: false, marks: false },
            reference: None,
            zoom: None,
            stage: None,
        },
        PlanView {
            name: "Reflected Ceiling".into(),
            level: None,
            kind: PlanKind::ReflectedCeiling,
            layers: LayerState {
                name: "Reflected Ceiling".into(),
                layers: Vec::new(),
                rules: vec![
                    rule("*", Some(false), None),
                    rule("0", Some(true), Some(0)),
                    rule("A-WALL*", Some(true), Some(0)),
                    rule("A-GLAZ", Some(true), Some(0)),
                    rule("A-CLNG*", Some(true), Some(0)),
                    rule("E-LITE*", Some(true), Some(0)),
                    rule("A-ROOM*", Some(true), Some(0)),
                    rule("A-ANNO*", Some(true), Some(0)),
                    rule("A-ANNO-DIMS", Some(false), None),
                    rule("A-FLOR-CASE-UPPR", Some(true), Some(50)),
                ],
                ..LayerState::default()
            },
            annotation: AnnotationSet { layer: "A-CLNG-ANNO".into(), text_style: String::new(), dim_style: String::new() },
            labels: RoomLabelShow { name: true, area: false, dimensions: false, ceiling: true, numbers: false, marks: false },
            reference: None,
            zoom: None,
            stage: None,
        },
        PlanView {
            name: "Roof Plan".into(),
            level: None,
            kind: PlanKind::Roof,
            layers: LayerState {
                name: "Roof Plan".into(),
                layers: Vec::new(),
                rules: vec![
                    rule("*", Some(false), None),
                    rule("0", Some(true), Some(0)),
                    rule("A-ROOF*", Some(true), Some(0)),
                    rule("A-WALL", Some(true), Some(70)),
                    rule("A-ANNO*", Some(true), Some(0)),
                    rule("A-ANNO-DIMS", Some(false), None),
                ],
                ..LayerState::default()
            },
            annotation: AnnotationSet { layer: "A-ROOF-ANNO".into(), text_style: String::new(), dim_style: String::new() },
            labels: RoomLabelShow { name: false, area: false, dimensions: false, ceiling: false, numbers: false, marks: false },
            reference: None,
            zoom: None,
            stage: None,
        },
        PlanView {
            name: "Kitchen & Bath".into(),
            level: None,
            kind: PlanKind::Floor,
            layers: LayerState {
                name: "Kitchen & Bath".into(),
                layers: Vec::new(),
                rules: vec![
                    rule("*", Some(true), Some(0)),
                    rule("I-FURN*", Some(true), Some(70)),
                    rule("E-*", Some(false), None),
                    rule("A-ROOF*", Some(false), None),
                    rule("C-*", Some(false), None),
                    rule("L-*", Some(false), None),
                ],
                ..LayerState::default()
            },
            annotation: AnnotationSet { layer: "A-ANNO-NOTE".into(), text_style: String::new(), dim_style: String::new() },
            labels: RoomLabelShow { name: true, area: false, dimensions: true, ceiling: false, numbers: true, marks: false },
            reference: None,
            zoom: None,
            stage: None,
        },
        PlanView {
            name: "Site".into(),
            level: None,
            kind: PlanKind::Floor,
            layers: LayerState {
                name: "Site".into(),
                layers: Vec::new(),
                rules: vec![
                    rule("*", Some(false), None),
                    rule("0", Some(true), Some(0)),
                    rule("A-WALL", Some(true), Some(0)),
                    rule("A-ROOF*", Some(true), Some(0)),
                    rule("C-*", Some(true), Some(0)),
                    rule("L-*", Some(true), Some(0)),
                    rule("V-*", Some(true), Some(0)),
                    rule("A-ANNO*", Some(true), Some(0)),
                    rule("A-ANNO-DIMS", Some(false), None),
                ],
                ..LayerState::default()
            },
            annotation: AnnotationSet { layer: "C-ANNO-NOTE".into(), text_style: String::new(), dim_style: String::new() },
            labels: RoomLabelShow { name: false, area: false, dimensions: false, ceiling: false, numbers: false, marks: false },
            reference: None,
            zoom: None,
            stage: None,
        },
        framing_template(FRAMING_PLAN, &[LAYER_FRAME_WALL, LAYER_FRAME_FLOOR, "S-COLS", "S-BEAM", "A-STAIR"]),
        framing_template(ROOF_FRAMING_PLAN, &[LAYER_FRAME_ROOF]),
    ]
}

/// The plan of the joists over the ceilings of a level: no template of its own, `framing.plan` makes one.
pub fn ceiling_framing_plan() -> PlanView {
    framing_template(CEILING_FRAMING_PLAN, &[LAYER_FRAME_CEILING])
}

/// A framing plan that shows `parts` in the walls, with their sizes.
fn framing_template(name: &str, parts: &[&str]) -> PlanView {
    let on = |pattern: &str| rule(pattern, Some(true), Some(0));
    // The elevations and the drawings of walls lie beside the plan.
    let mut rules = vec![rule("*", Some(false), None), on("0"), on("A-WALL"), on("A-ELEV*"), on("A-SECT*")];
    rules.extend(parts.iter().map(|l| on(l)));
    rules.push(on(LAYER_FRAME_LABEL));
    PlanView {
        name: name.into(),
        kind: PlanKind::Framing,
        layers: LayerState { name: name.into(), layers: Vec::new(), rules, ..LayerState::default() },
        annotation: AnnotationSet { layer: LAYER_FRAME_LABEL.into(), ..Default::default() },
        labels: RoomLabelShow { name: false, ..Default::default() },
        ..Default::default()
    }
}

#[allow(clippy::ptr_arg)]
pub fn is_template_plan_views(v: &Vec<PlanView>) -> bool {
    *v == template_plan_views()
}

pub fn repair_plan_views(model: &mut super::ArchModel) -> Vec<String> {
    let mut notes = Vec::new();
    let mut kept = Vec::new();
    let mut seen = HashSet::new();

    for mut view in std::mem::take(&mut model.plan_views) {
        let name = view.name.trim().to_string();
        if name.is_empty() || name.chars().count() > MAX_PLAN_VIEW_NAME || name.chars().any(|c| c.is_control()) {
            notes.push(format!("plan view dropped: invalid name `{name}`"));
            continue;
        }
        if let Some(level) = view.level {
            if level as usize >= model.levels.len() {
                notes.push(format!("plan view `{name}` level reset to `any`"));
                view.level = None;
            }
        }
        if let Some(reference) = &mut view.reference {
            if reference.level as usize >= model.levels.len() {
                notes.push(format!("plan view `{name}` reference level reset"));
                *reference = ReferenceDisplay::default();
            }
        }
        let key = name.to_ascii_lowercase();
        if !seen.insert(key) {
            notes.push(format!("plan view `{name}` dropped: duplicate name"));
            continue;
        }
        if validate_plan_view(&view, model.levels.len()).is_err() {
            notes.push(format!("plan view `{name}` dropped: invalid definition"));
            continue;
        }
        kept.push(view);
    }
    if kept.len() > MAX_PLAN_VIEWS {
        notes.push(format!("model has {} plan views, max {MAX_PLAN_VIEWS}", kept.len()));
        kept.truncate(MAX_PLAN_VIEWS);
    }
    model.plan_views = kept;

    let mut open = Vec::new();
    let mut seen_open = HashSet::new();
    for name in std::mem::take(&mut model.open_plan_views) {
        let name = name.trim();
        if name.is_empty() || !model.plan_view(name).is_some() {
            notes.push(format!("open plan view `{name}` dropped"));
            continue;
        }
        let key = name.to_ascii_lowercase();
        if !seen_open.insert(key) {
            notes.push(format!("open plan view `{name}` dropped: duplicate"));
            continue;
        }
        open.push(name.to_string());
    }
    model.open_plan_views = open;

    if let Some(active) = &model.active_plan_view {
        // The open tabs are matched on their trimmed spelling, as `plan_view` reads the active one.
        let key = active.trim().to_ascii_lowercase();
        if model.plan_view(active).is_none() || !model.open_plan_views.iter().any(|n| n.trim().to_ascii_lowercase() == key) {
            notes.push(format!("active plan view `{active}` cleared"));
            model.active_plan_view = None;
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn layer_rule_serde_round_trip_and_defaults() {
        let rule = LayerRule { pattern: "*".into(), on: Some(true), transparency: Some(0) };
        let json = serde_json::to_value(&rule).unwrap();
        assert_eq!(json, json!({ "pattern": "*", "on": true, "transparency": 0 }));
        let roundtrip: LayerRule = serde_json::from_value(json).unwrap();
        assert_eq!(roundtrip, rule);
        assert_eq!(LayerRule::default(), LayerRule { pattern: String::new(), on: None, transparency: None });
    }

    #[test]
    fn layer_state_without_rules_serializes_as_before() {
        let state = LayerState { name: "Saved".into(), layers: vec![crate::Layer::new("0")], rules: Vec::new(), ..LayerState::default() };
        let text = serde_json::to_string(&state).unwrap();
        assert!(!text.contains("\"rules\""), "rules should not serialize when empty");
        assert!(serde_json::from_str::<LayerState>(&text).unwrap().rules.is_empty());
    }

    #[test]
    fn templates_in_order_with_their_rules_kinds_labels_and_annotation_layers() {
        let views = template_plan_views();
        assert_eq!(views.len(), 9);
        assert_eq!(
            views.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
            vec![
                "Working",
                "Floor Plan",
                "Electrical",
                "Reflected Ceiling",
                "Roof Plan",
                "Kitchen & Bath",
                "Site",
                "Framing Plan",
                "Roof Framing Plan"
            ]
        );
        assert_eq!(views[0].kind, PlanKind::Floor);
        assert_eq!(views[1].annotation.layer, "A-ANNO-NOTE");
        assert_eq!(views[3].labels.ceiling, true);
        assert_eq!(views[4].kind, PlanKind::Roof);
        assert_eq!(views[6].annotation.layer, "C-ANNO-NOTE");
        assert_eq!(views[0].layers.rules[0].pattern, "*");
        assert_eq!(views[1].layers.rules[3].pattern, "C-*");
    }

    #[test]
    fn template_views_are_not_serialized() {
        use crate::arch::ArchModel;
        let json = serde_json::to_value(ArchModel::default()).unwrap();
        assert!(json.get("plan_views").is_none(), "default model should omit the template view list");
    }

    #[test]
    fn deleted_templates_stay_deleted() {
        let mut model = super::super::ArchModel::default();
        model.plan_views.clear();
        let json = serde_json::to_value(&model).unwrap();
        assert_eq!(json["plan_views"], json!([]));
        assert!(serde_json::from_value::<super::super::ArchModel>(json).unwrap().plan_views.is_empty());
    }

    #[test]
    fn old_payload_loads_the_templates() {
        let json = json!({ "levels": [], "walls": [] });
        let model: super::super::ArchModel = serde_json::from_value(json).unwrap();
        assert_eq!(model.plan_views.len(), 9);
    }

    #[test]
    fn a_framing_plan_is_stored_with_a_kind_that_programs_without_one_can_read() {
        let mut model = super::super::ArchModel::default();
        model.plan_views.push(PlanView { name: "Mine".into(), ..Default::default() });
        let json = serde_json::to_value(&model).unwrap();
        let stored = json["plan_views"].as_array().unwrap();
        for v in stored {
            let framing = [FRAMING_PLAN, ROOF_FRAMING_PLAN].contains(&v["name"].as_str().unwrap());
            assert!(["floor", "reflectedCeiling", "roof"].contains(&v["kind"].as_str().unwrap()), "{v}");
            assert_eq!(v.get("framing"), framing.then_some(&json!(true)), "{v}");
        }
        assert_eq!(serde_json::from_value::<super::super::ArchModel>(json).unwrap().plan_views, model.plan_views);
        // The kind itself is read too, and a view that says nothing is a floor plan.
        let kind = |v: serde_json::Value| serde_json::from_value::<PlanView>(v).map(|v| v.kind);
        assert_eq!(kind(json!({ "name": "A", "kind": "framing" })).unwrap(), PlanKind::Framing);
        assert_eq!(kind(json!({ "name": "A" })).unwrap(), PlanKind::Floor);
        assert_eq!(kind(json!({ "name": "A", "kind": "roof", "framing": false })).unwrap(), PlanKind::Roof);
        assert!(kind(json!({ "name": "A", "kind": "basement" })).is_err());
    }

    #[test]
    fn only_a_framing_plan_or_a_rule_that_names_the_frame_turns_its_layers_on() {
        let on = |view: &PlanView| {
            let mut layers: Vec<Layer> = FRAME_LAYERS.iter().chain(&["A-WALL"]).map(|l| Layer::new(*l)).collect();
            view.apply_layers(&mut layers);
            layers.iter().filter(|l| l.on && is_frame_layer(&l.name)).map(|l| l.name.clone()).collect::<Vec<_>>()
        };
        for view in template_plan_views() {
            let want: &[&str] = match view.name.as_str() {
                FRAMING_PLAN => &[LAYER_FRAME_WALL, LAYER_FRAME_FLOOR, LAYER_FRAME_LABEL],
                ROOF_FRAMING_PLAN => &[LAYER_FRAME_ROOF, LAYER_FRAME_LABEL],
                _ => &[],
            };
            assert_eq!(on(&view), want, "{}", view.name);
        }
        // A view of one's own that says nothing about it, one that names it, and one that kept its state.
        assert!(on(&PlanView::default()).is_empty());
        let mut view = PlanView::default();
        view.layers.rules = vec![rule("*", Some(true), None), rule("s-fram-r*", Some(true), None)];
        assert_eq!(on(&view), [LAYER_FRAME_ROOF]);
        view.layers.rules.clear();
        view.layers.layers = vec![Layer::new(LAYER_FRAME_WALL)];
        assert_eq!(on(&view), [LAYER_FRAME_WALL]);
    }

    /// A copy of the layers from a program that keeps no records: a plan view explains it when it had been open and made
    /// most of its changes there. One of one's own, and any in a drawing without a house, is left alone.
    #[test]
    fn a_copy_without_records_is_explained_by_the_plan_view_that_was_open() {
        let mut d = Drawing::new_metric();
        for l in ["NOTES", "A-ELEV", "A-FURN", "A-ROOF-ANNO"] {
            d.ensure_layer(l);
        }
        let copy = |d: &Drawing, view: &str| {
            let mut layers = d.layers.to_vec();
            d.arch.plan_view(view).unwrap().apply_layers(&mut layers);
            layers
        };
        let names = |d: &Drawing, saved: &[Layer]| d.plan_layers_in(saved).into_iter().map(|r| (r.name, r.found.on)).collect::<Vec<_>>();
        let roof = copy(&d, "Roof Plan");
        assert!(names(&d, &roof).is_empty(), "no house");
        d.arch.push_view(crate::arch::ArchView { name: "South".into(), ..Default::default() }).unwrap();
        let mut found = names(&d, &roof);
        assert!(["NOTES", "A-ELEV", "A-FURN"].iter().all(|l| found.contains(&((*l).into(), true))), "{found:?}");
        // One of them that somebody turned on is no longer the view's.
        let mut mixed = roof.clone();
        mixed.iter_mut().filter(|l| l.name == "NOTES").for_each(|l| l.on = true);
        found = names(&d, &mixed);
        assert!(found.iter().any(|f| f.0 == "A-ELEV") && !found.iter().any(|f| f.0 == "NOTES"), "{found:?}");
        // The site plan was never open here: there is no layer for its notes.
        let mut site = copy(&d, "Site");
        site.retain(|l| l.name != "A-ROOF-ANNO");
        assert!(names(&d, &site).is_empty());
        // Two layers that somebody turned off.
        let mut own = d.layers.to_vec();
        own.iter_mut().filter(|l| ["NOTES", "A-FURN"].contains(&l.name.as_str())).for_each(|l| l.on = false);
        assert!(names(&d, &own).is_empty());
    }

    #[test]
    fn a_stage_is_left_out_unset_and_refused_off_floor_plans() {
        let plain = PlanView { name: "Plain".into(), ..Default::default() };
        let text = serde_json::to_string(&plain).unwrap();
        assert!(!text.contains("stage"), "an unset stage writes no field: {text}");
        let mut staged = plain.clone();
        staged.stage = Some(PlanViewStage::Demolition);
        assert_eq!(serde_json::to_value(&staged).unwrap()["stage"], "demolition");
        assert_eq!(serde_json::from_value::<PlanView>(serde_json::to_value(&staged).unwrap()).unwrap().stage, Some(PlanViewStage::Demolition));
        assert!(validate_plan_view(&staged, 1).is_ok());
        staged.kind = PlanKind::Roof;
        assert!(validate_plan_view(&staged, 1).is_err(), "a stage on a roof plan is refused");
        staged.kind = PlanKind::Framing;
        assert!(validate_plan_view(&staged, 1).is_err(), "a stage on a framing plan is refused");
        assert_eq!(PlanViewStage::from_key("asBuilt"), Some(PlanViewStage::AsBuilt));
        assert_eq!(PlanViewStage::from_key("new"), Some(PlanViewStage::NewWork));
        assert_eq!(PlanViewStage::from_key("after"), None);
    }

    #[test]
    fn validate_plan_view_refuses_bad_views() {
        let good = PlanView::default();
        assert!(validate_plan_view(&good, 1).is_err());

        let mut bad_name = PlanView::default();
        bad_name.name = "x".repeat(65);
        assert!(validate_plan_view(&bad_name, 1).is_err());

        let mut bad_level = PlanView::default();
        bad_level.name = "Bad level".into();
        bad_level.level = Some(1);
        assert!(validate_plan_view(&bad_level, 1).is_err());

        let mut too_many_rules = PlanView::default();
        too_many_rules.name = "Rules".into();
        too_many_rules.layers.rules = vec![LayerRule::default(); MAX_LAYER_RULES + 1];
        assert!(validate_plan_view(&too_many_rules, 1).is_err());

        let mut bad_pattern = PlanView::default();
        bad_pattern.name = "Pattern".into();
        bad_pattern.layers.rules = vec![LayerRule { pattern: "x".repeat(MAX_LAYER_PATTERN + 1), on: Some(true), transparency: None }];
        assert!(validate_plan_view(&bad_pattern, 1).is_err());

        let mut bad_transparency = PlanView::default();
        bad_transparency.name = "Trans".into();
        bad_transparency.layers.rules = vec![LayerRule { pattern: "*".into(), on: Some(true), transparency: Some(91) }];
        assert!(validate_plan_view(&bad_transparency, 1).is_err());

        let mut bad_annotation = PlanView::default();
        bad_annotation.name = "Anno".into();
        bad_annotation.annotation.layer = "bad/name".into();
        assert!(validate_plan_view(&bad_annotation, 1).is_err());

        let mut bad_zoom = PlanView::default();
        bad_zoom.name = "Zoom".into();
        bad_zoom.zoom = Some(ViewZoom { center: [0.0, 0.0], width: 0.0, height: 1.0 });
        assert!(validate_plan_view(&bad_zoom, 1).is_err());

        let mut out_ref = PlanView::default();
        out_ref.name = "Ref".into();
        out_ref.reference = Some(ReferenceDisplay { level: 99, color: [0, 0, 0], transparency: 0 });
        assert!(validate_plan_view(&out_ref, 1).is_err());
    }

    #[test]
    fn model_validate_repairs_plan_views() {
        let mut model = super::super::ArchModel::default();
        model.plan_views.clear();
        model.plan_views.push(PlanView { name: "Alpha".into(), ..Default::default() });
        model.plan_views.push(PlanView { name: "alpha".into(), ..Default::default() });
        for i in 0..70 {
            model.plan_views.push(PlanView { name: format!("V{i}"), ..Default::default() });
        }
        model.open_plan_views = vec!["Alpha".into(), "Nope".into(), "Alpha".into()];
        model.active_plan_view = Some("Nope".into());
        model.levels.clear();
        let notes = super::super::ArchModel::validate(&mut model);
        assert!(!notes.is_empty());
        assert!(model.plan_views.len() <= MAX_PLAN_VIEWS);
        assert!(!model.open_plan_views.iter().any(|n| n.eq_ignore_ascii_case("Nope")));
        assert!(model.active_plan_view.is_none());
    }

    #[test]
    fn templates_show_numbers_in_working_floor_plan_and_kitchen_bath() {
        let views = template_plan_views();
        let by_name: std::collections::HashMap<&str, &PlanView> = views.iter().map(|v| (v.name.as_str(), v)).collect();
        assert!(by_name["Working"].labels.numbers, "Working should show numbers");
        assert!(by_name["Floor Plan"].labels.numbers, "Floor Plan should show numbers");
        assert!(by_name["Kitchen & Bath"].labels.numbers, "Kitchen & Bath should show numbers");
        assert!(!by_name["Electrical"].labels.numbers, "Electrical should not show numbers");
        assert!(!by_name["Reflected Ceiling"].labels.numbers, "Reflected Ceiling should not show numbers");
        assert!(!by_name["Roof Plan"].labels.numbers, "Roof Plan should not show numbers");
        assert!(!by_name["Site"].labels.numbers, "Site should not show numbers");
    }

    #[test]
    fn room_label_area_defaults_interior_and_is_skipped() {
        let model = super::super::Room::default();
        assert_eq!(model.label_area, crate::arch::LabelArea::Interior);
        let text = serde_json::to_string(&model).unwrap();
        assert!(!text.contains("labelArea"), "default room label area should be skipped");
        let roundtrip: super::super::Room = serde_json::from_str(&text).unwrap();
        assert_eq!(roundtrip.label_area, crate::arch::LabelArea::Interior);
    }

    /// Every cap the spec states is accepted at its limit and refused one past it: the name, the
    /// level, the rule count, the pattern length, a rule's transparency, the snapshot layer count,
    /// the annotation and style names, the reference and a zoom whose width or height leaves
    /// (0, 1e9] or whose centre is not finite.
    #[test]
    fn validate_plan_view_accepts_the_stated_limits() {
        let mut v = PlanView { name: " View ".into(), ..Default::default() };
        assert!(validate_plan_view(&v, 1).is_ok(), "a name of spaces around a word is valid");
        v.name = "n".repeat(MAX_PLAN_VIEW_NAME);
        assert!(validate_plan_view(&v, 1).is_ok());
        v.name = "V".into();
        v.level = Some(2);
        assert!(validate_plan_view(&v, 3).is_ok(), "the last level index is in range");
        v.level = Some(3);
        assert!(validate_plan_view(&v, 3).is_err());
        v.level = None;

        // Exactly MAX_LAYER_RULES rules, the last one's pattern at MAX_LAYER_PATTERN characters.
        v.layers.rules = (0..MAX_LAYER_RULES - 1).map(|i| rule(&format!("A-{i}"), Some(true), Some(90))).collect();
        v.layers.rules.push(LayerRule { pattern: "p".repeat(MAX_LAYER_PATTERN), ..Default::default() });
        assert!(validate_plan_view(&v, 1).is_ok());
        v.layers.rules[0].transparency = Some(91);
        assert!(validate_plan_view(&v, 1).is_err());
        v.layers.rules[0].transparency = Some(90);
        v.layers.rules[0].pattern = "   ".into();
        assert!(validate_plan_view(&v, 1).is_err(), "a blank pattern is refused");
        v.layers.rules[0].pattern = "A-0".into();
        v.layers.rules.push(LayerRule { pattern: "one".into(), ..Default::default() });
        assert!(validate_plan_view(&v, 1).is_err(), "one rule past the cap is refused");
        v.layers.rules.truncate(MAX_LAYER_RULES);

        // The snapshot's own cap.
        v.layers.layers = vec![crate::Layer::new("A"); 4097];
        assert!(validate_plan_view(&v, 1).is_err());
        v.layers.layers.truncate(4096);
        assert!(validate_plan_view(&v, 1).is_ok());

        // Annotation layer and style names.
        for c in ['<', '>', '/', '\\', '"', ':', ';', '?', '*', '|', ',', '=', '`'] {
            let bad =
                PlanView { name: "V".into(), annotation: AnnotationSet { layer: format!("A-{c}"), ..Default::default() }, ..Default::default() };
            assert!(validate_plan_view(&bad, 1).is_err(), "{c}");
        }
        let mut styles =
            PlanView { name: "V".into(), annotation: AnnotationSet { text_style: "t".repeat(256), ..Default::default() }, ..Default::default() };
        assert!(validate_plan_view(&styles, 1).is_err());
        styles.annotation.text_style = "t".repeat(255);
        styles.annotation.dim_style = "d".repeat(255);
        assert!(validate_plan_view(&styles, 1).is_ok());

        // The reference display.
        let mut r =
            PlanView { name: "V".into(), reference: Some(ReferenceDisplay { level: 1, color: [1, 2, 3], transparency: 91 }), ..Default::default() };
        assert!(validate_plan_view(&r, 1).is_err(), "reference transparency above 90");
        r.reference = Some(ReferenceDisplay { level: 0, color: [0, 0, 0], transparency: 90 });
        assert!(validate_plan_view(&r, 1).is_ok());

        // The zoom.
        for (w, h) in [(0.0, 1.0), (1.0, 0.0), (-1.0, 1.0), (1e9 + 1.0, 1.0), (1.0, 1e9 + 1.0), (f64::NAN, 1.0), (1.0, f64::INFINITY)] {
            let z = PlanView { name: "V".into(), zoom: Some(ViewZoom { center: [0.0, 0.0], width: w, height: h }), ..Default::default() };
            assert!(validate_plan_view(&z, 1).is_err(), "zoom {w} x {h}");
        }
        let z = PlanView { name: "V".into(), zoom: Some(ViewZoom { center: [0.0, 0.0], width: 1e9, height: 1e-9 }), ..Default::default() };
        assert!(validate_plan_view(&z, 1).is_ok());
    }

    /// The seven templates validate against their own level count, carry their name as their layer
    /// state's name, save no snapshot layer, and differ from the template set as soon as one field
    /// of one view changes.
    #[test]
    fn template_views_validate_and_are_the_only_template_set() {
        let views = template_plan_views();
        let mut seen = HashSet::new();
        for v in &views {
            assert!(validate_plan_view(v, views.len()).is_ok(), "{}", v.name);
            assert!(v.level.is_none() && v.reference.is_none() && v.zoom.is_none(), "{}", v.name);
            assert!(v.layers.layers.is_empty(), "{}", v.name);
            assert_eq!(v.layers.name, v.name);
            assert!(v.annotation.text_style.is_empty() && v.annotation.dim_style.is_empty());
            assert!(seen.insert(v.name.to_ascii_lowercase()), "repeated template name {}", v.name);
        }
        assert!(is_template_plan_views(&views));
        assert!(is_template_plan_views(&template_plan_views()));
        for i in 0..views.len() {
            let mut edited = views.clone();
            edited[i].labels.area = !edited[i].labels.area;
            assert!(!is_template_plan_views(&edited), "view {i}");
            let mut moved = views.clone();
            moved[i].layers.rules[0].transparency = Some(1);
            assert!(!is_template_plan_views(&moved), "view {i}");
        }
    }

    /// Hostile views are dropped or refused, not clamped: a control-character or blank name, a
    /// non-finite zoom, a duplicate name in another case (the first kept, its name as stored).
    #[test]
    fn repair_plan_views_drops_invalid_views_and_keeps_the_first_name() {
        let mut model = super::super::ArchModel::default();
        model.plan_views.clear();
        model.plan_views.push(PlanView { name: " Alpha ".into(), ..Default::default() });
        model.plan_views.push(PlanView { name: "ALPHA".into(), ..Default::default() });
        model.plan_views.push(PlanView {
            name: "Zoom".into(),
            zoom: Some(ViewZoom { center: [0.0, 0.0], width: f64::NAN, height: 1.0 }),
            ..Default::default()
        });
        model.plan_views.push(PlanView { name: "\u{7}".into(), ..Default::default() });
        let notes = repair_plan_views(&mut model);
        assert_eq!(model.plan_views.len(), 1, "{notes:?}");
        assert_eq!(model.plan_views[0].name, " Alpha ", "a kept view's name is stored as it was");
        // The duplicate note names the view it dropped, which is the second spelling (`ALPHA`).
        assert!(notes.iter().any(|n| n.contains("duplicate") && n.contains("ALPHA")), "{notes:?}");
        assert!(notes.iter().any(|n| n.contains("Zoom")), "{notes:?}");
        assert_eq!(notes.iter().filter(|n| n.contains("invalid name")).count(), 1, "{notes:?}");
        // Repairing twice changes nothing more.
        let again = repair_plan_views(&mut model);
        assert!(again.is_empty(), "{again:?}");
        assert_eq!(model.plan_views.len(), 1);
    }

    /// An open tab is stored trimmed and de-duplicated without regard to case; the active view is
    /// matched on its trimmed spelling too, so a name stored with spaces around it stays active.
    #[test]
    fn open_and_active_plan_views_match_ignoring_surrounding_space() {
        let mut model = super::super::ArchModel::default();
        model.plan_views.clear();
        model.plan_views.push(PlanView { name: "Roof Plan".into(), ..Default::default() });
        model.open_plan_views = vec![" Roof Plan ".into(), "Nope".into(), "ROOF PLAN".into(), "  ".into()];
        model.active_plan_view = Some(" roof plan ".into());
        let notes = repair_plan_views(&mut model);
        assert_eq!(model.open_plan_views, vec!["Roof Plan".to_string()], "{notes:?}");
        assert_eq!(model.active_plan_view.as_deref(), Some(" roof plan "), "{notes:?}");
        assert_eq!(notes.len(), 3, "{notes:?}");
        // An active view that is not open at all is cleared.
        model.active_plan_view = Some("Roof Plan ".into());
        model.open_plan_views.clear();
        let notes = repair_plan_views(&mut model);
        assert!(model.active_plan_view.is_none());
        assert!(notes.iter().any(|n| n.contains("active plan view")), "{notes:?}");
    }

    /// `plan_view` and `plan_view_mut` read a name trimmed and without regard to case; a blank
    /// name never matches, even one that is all spaces.
    #[test]
    fn plan_view_lookup_ignores_case_and_surrounding_space() {
        let mut model = super::super::ArchModel::default();
        model.plan_views.clear();
        model.plan_views.push(PlanView { name: "Roof Plan".into(), ..Default::default() });
        assert!(model.plan_view(" roof plan ").is_some());
        assert!(model.plan_view("ROOF PLAN").is_some());
        assert_eq!(model.plan_view("Roof Plan").map(|v| v.name.as_str()), Some("Roof Plan"));
        assert!(model.plan_view("").is_none() && model.plan_view("   ").is_none());
        assert!(model.plan_view_mut("  rOOf Plan ").is_some());
        model.plan_view_mut("Roof Plan").unwrap().labels.area = true;
        assert!(model.plan_views[0].labels.area);
        assert!(model.plan_view_mut("").is_none());
    }

    /// A zoom whose width, height or centre cannot be read is refused, and its limits themselves
    /// are accepted; so are names carrying a control character and over-long annotation layers.
    #[test]
    fn validate_plan_view_refuses_non_finite_zoom_and_control_characters() {
        for (w, h) in [(0.0, 1.0), (-1.0, 1.0), (1e9, 0.0), (f64::NAN, 1.0), (1.0, f64::INFINITY), (f64::NEG_INFINITY, 1.0)] {
            let v = PlanView { name: "V".into(), zoom: Some(ViewZoom { center: [0.0, 0.0], width: w, height: h }), ..Default::default() };
            assert!(validate_plan_view(&v, 1).is_err(), "zoom {w} x {h}");
        }
        for center in [[f64::NAN, 0.0], [0.0, f64::INFINITY]] {
            let v = PlanView { name: "V".into(), zoom: Some(ViewZoom { center, width: 1.0, height: 1.0 }), ..Default::default() };
            assert!(validate_plan_view(&v, 1).is_err(), "centre {center:?}");
        }
        let at_limit = PlanView { name: "V".into(), zoom: Some(ViewZoom { center: [0.0, 0.0], width: 1e9, height: 1e-9 }), ..Default::default() };
        assert!(validate_plan_view(&at_limit, 1).is_ok());
        for name in ["\u{7}", "V\u{0}", "V\u{7f}"] {
            let v = PlanView { name: name.into(), ..Default::default() };
            assert!(validate_plan_view(&v, 1).is_err(), "name {name:?}");
        }
        let long_layer =
            PlanView { name: "V".into(), annotation: AnnotationSet { layer: "A".repeat(256), ..Default::default() }, ..Default::default() };
        assert!(validate_plan_view(&long_layer, 1).is_err());
    }

    /// Every template validates against one level, carries its own name into its layer state,
    /// holds its rules inside the caps, and survives a JSON round trip unchanged.
    #[test]
    fn templates_round_trip_with_their_rules_inside_the_caps() {
        let views = template_plan_views();
        for v in &views {
            assert_eq!(v.layers.name, v.name);
            assert!(v.layers.layers.is_empty(), "{}", v.name);
            assert!(v.layers.rules.len() <= MAX_LAYER_RULES, "{}", v.name);
            for r in &v.layers.rules {
                assert!(!r.pattern.trim().is_empty() && r.pattern.chars().count() <= MAX_LAYER_PATTERN, "{}: {:?}", v.name, r.pattern);
            }
            assert!(validate_plan_view(v, 1).is_ok(), "{}", v.name);
        }
        let text = serde_json::to_string(&views).unwrap();
        assert!(text.contains("\"rules\""), "the templates' rules must be written: {text}");
        let back: Vec<PlanView> = serde_json::from_str(&text).unwrap();
        assert_eq!(back, views);
        assert!(is_template_plan_views(&back));
    }

    /// A view dropped for an invalid name takes its open tab and the active view with it: each fix
    /// is one note, and the kept view's tab and name are left alone.
    #[test]
    fn repair_plan_views_clears_tabs_and_the_active_view_naming_a_dropped_view() {
        let mut model = super::super::ArchModel::default();
        model.plan_views.clear();
        model.plan_views.push(PlanView { name: "Keep".into(), ..Default::default() });
        model.plan_views.push(PlanView { name: "\u{7}".into(), ..Default::default() });
        model.open_plan_views = vec!["Keep".into(), "\u{7}".into(), "Ghost".into()];
        model.active_plan_view = Some("\u{7}".into());
        let notes = repair_plan_views(&mut model);
        assert_eq!(model.plan_views.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), vec!["Keep"], "{notes:?}");
        assert_eq!(model.open_plan_views, vec!["Keep".to_string()], "{notes:?}");
        assert_eq!(model.active_plan_view, None, "{notes:?}");
        assert!(notes.iter().any(|n| n.contains("invalid name")), "{notes:?}");
        // One note per fix: the view dropped, its tab dropped, the unknown tab dropped and the
        // active view cleared.
        assert_eq!(notes.len(), 4, "{notes:?}");
    }

    /// `PlanKind`'s key spelling round trips through `from_key`, which also takes the snake_case
    /// alias a file or a script may hold; an unknown, empty or differently cased key is `None`.
    #[test]
    fn plan_kind_keys_round_trip_and_from_key_takes_the_alias() {
        assert_eq!(PlanKind::Floor.key(), "floor");
        assert_eq!(PlanKind::ReflectedCeiling.key(), "reflectedCeiling");
        assert_eq!(PlanKind::Roof.key(), "roof");
        assert_eq!(PlanKind::default(), PlanKind::Floor);
        for k in [PlanKind::Floor, PlanKind::ReflectedCeiling, PlanKind::Roof, PlanKind::Framing] {
            assert_eq!(PlanKind::from_key(k.key()), Some(k), "{k:?}");
        }
        assert_eq!(PlanKind::from_key("reflected_ceiling"), Some(PlanKind::ReflectedCeiling));
        assert_eq!(PlanKind::from_key("  roof  "), None, "from_key reads the key as given");
        assert!(PlanKind::from_key("Floor").is_none() && PlanKind::from_key("").is_none());
        // The serialized form is the key, so a view written and read back keeps its kind.
        let json = serde_json::to_value(PlanKind::ReflectedCeiling).unwrap();
        assert_eq!(json, "reflectedCeiling");
        assert_eq!(serde_json::from_value::<PlanKind>(json).unwrap(), PlanKind::ReflectedCeiling);
    }

    /// The plan with no view open draws exactly what the defaults say (room name only), and every
    /// default and every template stays inside the caps the spec states.
    #[test]
    fn the_plan_with_no_view_open_draws_as_room_label_show_defaults() {
        let show = RoomLabelShow::default();
        assert!(show.name && !show.area && !show.dimensions && !show.ceiling && !show.numbers);
        let anno = AnnotationSet::default();
        assert!(anno.layer.is_empty() && anno.text_style.is_empty() && anno.dim_style.is_empty());
        let r = ReferenceDisplay::default();
        assert_eq!((r.level, r.color, r.transparency), (0, [180, 180, 180], 50));
        let z = ViewZoom::default();
        assert_eq!((z.center, z.width, z.height), ([0.0, 0.0], 1.0, 1.0));
        assert!(validate_plan_view(&PlanView { name: "V".into(), zoom: Some(z), ..Default::default() }, 1).is_ok());

        let v = PlanView::default();
        assert_eq!(v.kind, PlanKind::Floor);
        assert!(v.name.is_empty() && v.level.is_none() && v.reference.is_none() && v.zoom.is_none());
        assert!(v.layers.layers.is_empty() && v.layers.rules.is_empty());
        assert!(validate_plan_view(&v, 1).is_err(), "a default view has no name");

        for t in template_plan_views() {
            assert!(t.layers.name == t.name && t.layers.layers.is_empty(), "{}", t.name);
            assert!(t.level.is_none() && t.reference.is_none() && t.zoom.is_none());
            assert!(t.annotation.text_style.is_empty() && t.annotation.dim_style.is_empty(), "{}", t.name);
            for rule in &t.layers.rules {
                assert!(!rule.pattern.is_empty() && rule.pattern.chars().count() <= MAX_LAYER_PATTERN, "{}", t.name);
                assert!(rule.transparency.is_none_or(|t| t <= 90), "{}", t.name);
            }
            assert!(validate_plan_view(&t, 1).is_ok(), "{}", t.name);
        }
    }

    /// A view whose level and whose reference level are out of range is reset (level `None`, the
    /// reference to its default) with one note each, keeps its open tab and stays active, and a
    /// second repair pass has nothing left to do.
    #[test]
    fn repair_plan_views_resets_an_out_of_range_level_and_reference() {
        let mut model = super::super::ArchModel::default();
        assert_eq!(model.levels.len(), 1, "the default model holds one level");
        model.plan_views.clear();
        model.plan_views.push(PlanView {
            name: "High".into(),
            level: Some(3),
            reference: Some(ReferenceDisplay { level: 2, color: [1, 2, 3], transparency: 10 }),
            ..Default::default()
        });
        model.open_plan_views = vec!["High".into()];
        model.active_plan_view = Some("High".into());
        let notes = repair_plan_views(&mut model);
        assert_eq!(model.plan_views.len(), 1, "{notes:?}");
        assert!(model.plan_views[0].level.is_none(), "{notes:?}");
        assert_eq!(model.plan_views[0].reference, Some(ReferenceDisplay::default()), "{notes:?}");
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(notes.iter().any(|n| n.contains("level reset to `any`")), "{notes:?}");
        assert!(notes.iter().any(|n| n.contains("reference level reset")), "{notes:?}");
        assert_eq!(model.open_plan_views, vec!["High".to_string()], "{notes:?}");
        assert_eq!(model.active_plan_view.as_deref(), Some("High"), "{notes:?}");
        // Repairing twice changes nothing more.
        assert!(repair_plan_views(&mut model).is_empty());
        assert_eq!(model.plan_views.len(), 1);
    }

    #[test]
    fn room_label_show_marks_defaults_false_and_round_trips() {
        let show = RoomLabelShow::default();
        assert!(!show.marks);

        let json = serde_json::to_value(show).unwrap();
        assert_eq!(json, json!({ "name": true, "area": false, "dimensions": false, "ceiling": false }), "default marks are skipped");

        let back: RoomLabelShow = serde_json::from_value(json).unwrap();
        assert!(!back.marks);

        let shown = serde_json::from_value::<RoomLabelShow>(json!({ "name": true, "marks": true })).unwrap();
        assert!(shown.marks);
    }

    /// A label show reads from a partial object: the fields it leaves out take their defaults, and
    /// one that names nothing at all is the default show.
    #[test]
    fn room_label_show_reads_a_partial_object_with_defaults() {
        let show: RoomLabelShow = serde_json::from_value(json!({ "marks": true })).unwrap();
        assert!(show.marks, "the named flag is read");
        assert!(show.name, "fields not named in the object keep the phase-20 default");
        assert!(!show.area && !show.dimensions && !show.ceiling && !show.numbers);
        let empty: RoomLabelShow = serde_json::from_value(json!({})).unwrap();
        assert_eq!(empty, RoomLabelShow::default());
    }

    /// A show with marks on round trips unchanged and writes `marks` (the one field it does not
    /// skip when on).
    #[test]
    fn room_label_show_with_marks_round_trips() {
        let show = RoomLabelShow { marks: true, ..Default::default() };
        let json = serde_json::to_value(show).unwrap();
        assert_eq!(json["marks"], json!(true));
        assert_eq!(serde_json::from_value::<RoomLabelShow>(json).unwrap(), show);
    }

    /// A view that asks for marks keeps them through a save and a load, and its numbers stay off.
    #[test]
    fn a_view_with_marks_round_trips_through_the_model_payload() {
        let mut model = super::super::ArchModel::default();
        model.plan_views.push(PlanView { name: "Marks".into(), labels: RoomLabelShow { marks: true, ..Default::default() }, ..Default::default() });
        let back: super::super::ArchModel = serde_json::from_str(&serde_json::to_string(&model).unwrap()).unwrap();
        let view = back.plan_view("Marks").unwrap();
        assert!(view.labels.marks);
        assert!(view.labels.name, "the phase-20 name default is kept");
        assert!(!view.labels.numbers && !view.labels.area);
    }

    #[test]
    fn validate_plan_view_accepts_views_with_marks_on() {
        let mut v = PlanView { name: "Marks".into(), labels: RoomLabelShow { marks: true, ..Default::default() }, ..Default::default() };
        assert!(validate_plan_view(&v, 1).is_ok());

        v.labels.marks = false;
        assert!(validate_plan_view(&v, 1).is_ok());
    }

    #[test]
    fn room_label_show_partial_object_keeps_phase20_defaults_except_named_flags() {
        let show: RoomLabelShow = serde_json::from_value(json!({ "area": true })).unwrap();
        assert!(show.area);
        assert!(show.name && !show.dimensions && !show.ceiling && !show.numbers && !show.marks);
    }

    #[test]
    fn room_label_show_with_name_false_and_marks_true_round_trips() {
        let show = RoomLabelShow { name: false, marks: true, ..Default::default() };
        let json = serde_json::to_value(show).unwrap();
        assert_eq!(json["name"], json!(false));
        assert_eq!(json["marks"], json!(true));
        assert_eq!(serde_json::from_value::<RoomLabelShow>(json).unwrap(), show);
    }
}
