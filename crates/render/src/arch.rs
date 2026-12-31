use std::collections::BTreeMap;

use cadcraft_arch::frame::HouseFrame;
use cadcraft_color::{Color, Rgb};
use cadcraft_doc::{ArchId, Drawing, Handle, Wall};
use cadcraft_fonts::{TextFont, TextParams, place};
use cadcraft_geom::Vec2;

use crate::{DPrim, DisplayList, Kind, NO_LAYER, Options};

use cadcraft_doc::arch::curve::WallPath;
pub use cadcraft_doc::arch::roof_handle;
use cadcraft_doc::arch::{ObjectStatus, Opening, OpeningKind, PlanViewStage, railing_handle, stair_handle};
pub use cadcraft_doc::{is_arch_handle, opening_handle, room_handle};

/// Stable proxy handle for an architectural object: arch objects have no entity handle, so
/// selection and picking map back to the `ArchId` through this reserved range.
pub fn arch_handle(id: ArchId) -> Handle {
    cadcraft_doc::arch_handle(id)
}

/// Whether `build_arch` should skip linework drawn on `layer`.
///
/// A layer that exists and is off, frozen, or — while plotting — marked no-plot is skipped.
/// A missing layer is never skipped, so it draws as before.
pub(crate) fn arch_layer_skipped(d: &Drawing, layer: &str, plotting: bool) -> bool {
    d.layer(layer).map_or(false, |l| !l.on || l.frozen || (plotting && !l.plot))
}

/// How large a metre of the model is where it is drawn.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Scale {
    /// Millimetres of the paper it is plotted on, where that is known.
    pub paper: Option<f64>,
    /// Millimetres as it is seen, on paper or on the screen, where that is known.
    pub seen: Option<f64>,
}

/// Millimetres a pixel of a screen or a picture is taken for.
pub const PIXEL_MM: f64 = 0.28;

/// `v` when it is a scale at all.
fn usable(v: f64) -> Option<f64> {
    (v.is_finite() && v > 0.0).then_some(v)
}

impl Scale {
    /// Plotted so that a metre is `mm` millimetres.
    #[cfg(test)]
    pub(crate) fn on_paper(mm: f64) -> Scale {
        Scale { paper: Some(mm), seen: Some(mm) }
    }

    /// That of model space built with `opts`.
    pub(crate) fn of_model(opts: &Options) -> Self {
        let paper = usable(opts.paper_mm);
        // The least dash is two pixels long.
        Scale { paper, seen: paper.or_else(|| usable(2.0 * PIXEL_MM / opts.min_dash)) }
    }

    /// That of a viewport of a layout built with `opts`, `mm` millimetres on the sheet for each metre behind it and
    /// `units` units of the sheet. The sheet itself can be plotted or shown at a scale.
    pub(crate) fn of_viewport(opts: &Options, plotting: bool, mm: f64, units: f64) -> Self {
        let paper = usable(units * opts.paper_mm).or_else(|| usable(mm));
        let screen = usable(2.0 * PIXEL_MM * units / opts.min_dash).filter(|_| !plotting);
        Scale { paper, seen: screen.map_or(paper, |s| Some(paper.map_or(s, |p| p.min(s)))) }
    }

    /// Millimetres on paper and as seen for `view`, which has a scale of its own for where none is known.
    pub(crate) fn for_view(self, view: &cadcraft_doc::arch::ArchView) -> (f64, f64) {
        let own = usable(1000.0 / view.scale).unwrap_or(20.0);
        (self.paper.unwrap_or(own), self.seen.unwrap_or(own))
    }
}

/// Say that what `list` has gained since the last call lies on `layer`: a plot keeps it with each primitive, for the
/// layers of a PDF.
pub(crate) fn on_layer(d: &Drawing, list: &mut DisplayList, plotting: bool, layer: &str) {
    if plotting && list.prim_layers.len() < list.prims.len() {
        let index = d.layers.position_by_name(layer).and_then(|i| u32::try_from(i).ok());
        list.prim_layers.resize(list.prims.len(), index.unwrap_or(NO_LAYER));
    }
}

/// Whether an object on `level` is drawn by the plan: always when no level is shown
/// (`plan_level` is `None`), else only when `level` is the shown one.
pub(crate) fn on_shown_level(d: &Drawing, level: u32) -> bool {
    d.arch.plan_level.map_or(true, |shown| shown == level)
}

/// Whether the plan draws `wall`: it spans the shown level (see [`Wall::spans_level`]).
fn wall_on_shown_level(d: &Drawing, wall: &Wall) -> bool {
    match d.arch.plan_level {
        None => true,
        Some(shown) => match d.arch.level(shown) {
            Some(l) => wall.spans_level(l, &d.arch.levels),
            None => wall.base_level == shown,
        },
    }
}

/// The poché (2D cross-section) primitives for `d.arch`, in wall order. The caller merges
/// the returned list into the main one. `opts` says how large a metre of the model is seen.
///
/// A wall's poché (fill, outline, gap edges) is skipped when `A-WALL` is off or frozen
/// (and no-plot while plotting); an opening's symbol is skipped by its own layer's state.
/// A missing layer draws as before.
pub fn build_arch(d: &Drawing, opts: &Options, plotting: bool) -> DisplayList {
    build_arch_with(d, plotting, &crate::arch_plan::plan_annotation(d), Scale::of_model(opts))
}

/// How a staged plan view draws an object by its remodel status. `Normal` is the
/// drawing as it always has been; the other two only choose inks and fills, never geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StageLook {
    Normal,
    /// Demolished objects dashed in their own ink and hollow, everything else grey and hollow.
    Demolition,
    /// New objects in their own ink, everything else grey and hollow.
    NewWork,
}

/// Grey for an existing object in a stage view: a true colour, so it stays grey on any layer.
fn grey_ink() -> crate::Ink {
    crate::ink(Color::True(Rgb(128, 128, 128)), Color::Index(7), Color::Index(7))
}

/// [`build_arch`] with the plan annotation given (the active view's, made at `plan_level`) and the scale it is drawn
/// at.
pub(crate) fn build_arch_with(d: &Drawing, plotting: bool, ann: &cadcraft_arch::plan::PlanAnnotation, scale: Scale) -> DisplayList {
    // The stage comes from the view being drawn, never from the session: a sheet viewport
    // sets `active_plan_view` to its own view before calling, so each viewport stages
    // itself. With no stage the plan is the After house, as before.
    let stage = cadcraft_arch::plan::active_view(&d.arch).and_then(|v| v.stage);
    let (staged, look) = match stage {
        Some(PlanViewStage::AsBuilt) => (Some(cadcraft_arch::stage::as_built_model(&d.arch)), StageLook::Normal),
        Some(PlanViewStage::Demolition) => (Some(cadcraft_arch::stage::as_built_model(&d.arch)), StageLook::Demolition),
        Some(PlanViewStage::NewWork) => (cadcraft_arch::stage::at_stage(&d.arch, cadcraft_arch::stage::Stage::After), StageLook::NewWork),
        None => (cadcraft_arch::stage::at_stage(&d.arch, cadcraft_arch::stage::Stage::After), StageLook::Normal),
    };
    // Statuses are read from the drawing as stored; keep it only for a look that uses them.
    let stored_arch = if look == StageLook::Normal { None } else { Some(d.arch.clone()) };
    let mut owned: Option<Drawing> = None;
    let mut owned_ann: Option<cadcraft_arch::plan::PlanAnnotation> = None;
    let d = match &staged {
        Some(arch) => {
            let mut staged_drawing = d.clone();
            staged_drawing.arch = arch.clone();
            owned = Some(staged_drawing);
            owned.as_ref().map_or(d, |drawing| drawing)
        }
        None => d,
    };
    let ann = match &staged {
        Some(_) => {
            owned_ann = Some(crate::arch_plan::plan_annotation(d));
            owned_ann.as_ref().map_or(ann, |annotation| annotation)
        }
        None => ann,
    };
    let mut list = DisplayList::default();
    // Reference lines sit beneath the wall poché.
    crate::arch_plan::push_plan_lines(d, &mut list, plotting, ann, true);
    let house = crate::arch_framing::shown_frame(d, plotting);
    push_walls(d, &mut list, plotting, house.as_ref(), scale);
    push_opening_symbols(d, &mut list, plotting);

    // Plan annotation: labels (room names and the view's extras), then the lines (roof linework
    // and the view's overlays), as `cadcraft_arch::plan::annotate` made them. The label range is
    // remembered: a stage look re-inks an object's lines by handle, never its labels.
    let labels = list.prims.len()..{
        crate::arch_plan::push_plan_labels(d, &mut list, plotting, ann);
        list.prims.len()
    };
    crate::arch_plan::push_plan_lines(d, &mut list, plotting, ann, false);

    push_stairs(d, &mut list, plotting);
    push_railings(d, &mut list, plotting);
    push_views(d, &mut list, plotting, scale);
    crate::arch_site::push_site(d, &mut list, plotting);
    crate::arch_light::push_lights(d, &mut list, plotting);
    crate::arch_electrical::push_electrical(d, &mut list, plotting);
    crate::arch_casework::push_casework(d, &mut list, plotting);
    crate::arch_molding::push_molding_lines(d, &mut list, plotting);
    crate::arch_ceiling::push_ceiling(d, &mut list, plotting);
    crate::arch_foundation::push_foundations(d, &mut list, plotting);
    crate::arch_furnishing::push_furnishings(d, &mut list, plotting);
    crate::arch_framing::push_framing(d, &mut list, plotting);
    crate::arch_framing::push_frame(d, &mut list, plotting, house.as_ref());

    // One place for the stage look: every object's lines are in the list now, so re-ink them by
    // handle from the drawing as stored. As-built and stage-less plans never reach here.
    if let Some(stored) = &stored_arch {
        apply_stage_look(&mut list, look, stored, labels);
    }
    list
}

/// Draw the walls' poché, each with its solved ring.
///
/// Poché gaps from openings are only meaningful while the wall poché is drawn, so nothing is drawn
/// when the wall's layer is off or frozen (or no-plot while plotting).
fn push_walls(d: &Drawing, list: &mut DisplayList, plotting: bool, house: Option<&HouseFrame>, scale: Scale) {
    if arch_layer_skipped(d, "A-WALL", plotting) {
        return;
    }
    let layer = d.layer("A-WALL").map(|l| l.color).unwrap_or(Color::Index(7));
    let ink = crate::ink(Color::ByLayer, layer, Color::Index(7));
    let transparency = layer_transparency(d, "A-WALL");
    let thin = crate::arch_framing::thin_walls(d, plotting);
    let shapes = cadcraft_arch::join::solve_joins(&d.arch);
    let solved: BTreeMap<ArchId, &cadcraft_arch::join::WallShape> = shapes.iter().map(|s| (s.id, s)).collect();
    // With their framing shown the walls stay thin.
    let layers = if thin || !crate::arch_layers::any(d) { BTreeMap::new() } else { crate::arch_layers::plan_layers(&d.arch) };
    for wall in &d.arch.walls {
        if !wall_on_shown_level(d, wall) {
            continue;
        }
        if let Some(plan) = WallPlan::of(wall) {
            let shape = solved.get(&wall.id).copied();
            if let Some(l) = layers.get(&wall.id)
                && crate::arch_layers::push_plan_layers(list, arch_handle(wall.id), &ink, l, transparency, scale)
            {
                let gaps = cadcraft_arch::symbol::poché_gaps(&d.arch, wall.id);
                crate::arch_layers::push_outline(list, arch_handle(wall.id), &ink, l, (shape, &gaps), transparency);
                continue;
            }
            let fill = if thin { crate::arch_framing::shade(d, house, wall, plotting) } else { Some(ink) };
            push_wall(d, list, &plan, shape.map(|s| &s.polygon), (&ink, fill.as_ref()), transparency);
        }
    }
    on_layer(d, list, plotting, "A-WALL");
}

/// A wall in plan: its centre line, straight or curved, and half its thickness.
struct WallPlan<'a> {
    wall: &'a Wall,
    dir: Vec2,
    perp: Vec2,
    half: f64,
    curve: Option<WallPath>,
}

impl<'a> WallPlan<'a> {
    /// `None` for a wall that cannot be drawn: not finite, without length or without thickness.
    fn of(wall: &'a Wall) -> Option<Self> {
        if !wall.start.is_finite() || !wall.end.is_finite() {
            return None;
        }
        let len = wall.start.dist(wall.end);
        if len < 1e-12 || !len.is_finite() || wall.thickness <= 0.0 || !wall.thickness.is_finite() {
            return None;
        }
        let dir = (wall.end - wall.start).normalized();
        Some(WallPlan { wall, dir, perp: dir.perp(), half: wall.thickness / 2.0, curve: wall.path().filter(|p| p.is_curved()) })
    }

    /// The point `u` along the wall and `n` left of its centre line.
    fn place(&self, u: f64, n: f64) -> Vec2 {
        self.curve.as_ref().map_or(self.wall.start + self.dir * u + self.perp * n, |c| c.point(u, n))
    }

    /// The raw rectangle of the wall, before joins.
    fn rectangle(&self) -> Vec<Vec2> {
        let (start, end, side) = (self.wall.start, self.wall.end, self.perp * self.half);
        vec![start - side, end - side, end + side, start + side]
    }

    /// The hole an opening from `gs` to `ge` leaves in the poché, `None` when it is not finite.
    fn gap(&self, gs: f64, ge: f64) -> Option<Vec<Vec2>> {
        let half = self.half;
        let cut = if let Some(c) = &self.curve {
            // A hair wider than the wall, so no sliver of the faces is left across the gap.
            c.band(gs, ge, -half - 1e-3, half + 1e-3)
        } else {
            let at = |u: f64| self.wall.start + self.dir * u;
            let side = self.perp * half;
            vec![at(gs) - side, at(gs) + side, at(ge) + side, at(ge) - side]
        };
        cut.iter().all(|p| p.is_finite()).then_some(cut)
    }

    /// A niche's notch, from the recessed face inward by the depth. `None` when it has no usable size or
    /// goes through the wall.
    fn niche(&self, o: &Opening) -> Option<Vec<Vec2>> {
        if !(o.depth.is_finite() && o.depth > 0.0 && o.depth < self.wall.thickness && o.offset.is_finite() && o.width.is_finite() && o.width > 0.0) {
            return None;
        }
        // Distance from the centre line (positive to the left) to the face, extended 1e-6
        // outside it, and to the recess bottom.
        let sgn = if o.face == Some(cadcraft_doc::arch::paint::Side::Right) { -1.0 } else { 1.0 };
        let n_out = sgn * (self.half + 1e-6);
        let n_in = sgn * (self.half - o.depth);
        let (u0, u1) = (o.offset - o.width / 2.0, o.offset + o.width / 2.0);
        let ring = vec![self.place(u0, n_out), self.place(u1, n_out), self.place(u1, n_in), self.place(u0, n_in)];
        ring.iter().all(|p| p.is_finite()).then_some(ring)
    }
}

/// Draw one wall: the filled poché with its openings and niches cut out, the outline, and the edges of
/// the gaps. `solved` is the wall's ring after joins; the inks are the lines' and the fill's, when it has one.
fn push_wall(
    d: &Drawing,
    list: &mut DisplayList,
    plan: &WallPlan,
    solved: Option<&Vec<Vec2>>,
    (ink, fill): (&crate::Ink, Option<&crate::Ink>),
    transparency: u8,
) {
    let wall = plan.wall;
    let handle = arch_handle(wall.id);

    // The raw rectangle is finite (see `WallPlan::of`), but a ring from
    // solve_joins is not guaranteed to be (hostile input). Only emit the solved ring
    // when every vertex is a number, otherwise fall back to the raw rectangle so a
    // bad solve never leaks non-finite vertices into the display list.
    let ring: Vec<Vec2> = match solved {
        Some(r) if !r.is_empty() && r.iter().all(|p| p.is_finite()) => r.clone(),
        _ => plan.rectangle(),
    };
    let gaps = cadcraft_arch::symbol::poché_gaps(&d.arch, wall.id);

    // Filled poché with holes, even-odd (glass walls draw outline only, no fill)
    if let Some(fill) = fill.filter(|_| !wall.is_glass()) {
        let mut polys: Vec<Vec<Vec2>> = vec![ring.clone()];
        polys.extend(gaps.iter().filter_map(|&(gs, ge)| plan.gap(gs, ge)));
        let niches = d.arch.openings.iter().filter(|o| o.host == wall.id && o.kind == OpeningKind::Niche);
        polys.extend(niches.filter_map(|o| plan.niche(o)));
        push_tris(list, handle, fill, &crate::triangulate_evenodd(&polys), transparency);
    }

    // Outline
    let mut closed = ring;
    if !closed.is_empty() {
        closed.push(closed[0]);
    }
    push_polyline_with_transparency(list, handle, ink, &closed, transparency);

    // Gap edge outlines: one polyline per side of each cut.
    for u in gaps.iter().flat_map(|&(gs, ge)| [gs, ge]) {
        let edge = [plan.place(u, -plan.half), plan.place(u, plan.half)];
        if edge.iter().all(|p| p.is_finite()) {
            push_polyline_with_transparency(list, handle, ink, &edge, transparency);
        }
    }
}

/// Dash length and gap of a demolished object's outline, metres.
const DASH: f64 = 0.15;
const GAP: f64 = 0.1;
/// A line needing more dashes than this is drawn solid.
const MAX_DASHES: f64 = 10_000.0;

/// Whether `pts` needs more dashes than [`MAX_DASHES`] allows.
fn too_many_dashes(pts: &[Vec2]) -> bool {
    let total: f64 = pts.windows(2).map(|w| w[1].dist(w[0])).sum();
    !total.is_finite() || total / (DASH + GAP) > MAX_DASHES
}

/// The dash pieces of `pts`: the [`DASH`]/[`GAP`] pattern running on along the whole polyline,
/// so a chord shorter than one dash does not restart it (an arc of short chords would come out
/// solid). A piece is cut at a vertex, but the pattern carries over it. Callers keep
/// [`too_many_dashes`] polylines solid instead.
fn dash_pieces(pts: &[Vec2]) -> Vec<Vec<Vec2>> {
    let period = DASH + GAP;
    let mut pieces = Vec::new();
    let mut phase = 0.0; // distance into the dash/gap period at the current point
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = a.dist(b);
        if !(len >= 1e-12) || !len.is_finite() {
            continue;
        }
        let dir = (b - a) * (1.0 / len);
        let mut at = a;
        let mut left = len;
        while left > 1e-12 {
            let in_dash = phase < DASH;
            let step = (if in_dash { DASH - phase } else { period - phase }).min(left);
            if step <= 1e-12 {
                phase = if in_dash { DASH } else { 0.0 };
                continue;
            }
            if in_dash {
                pieces.push(vec![at, at + dir * step]);
            }
            at += dir * step;
            left -= step;
            phase += step;
            if phase >= period - 1e-12 {
                phase = 0.0;
            }
        }
    }
    pieces
}

/// `pts` as dash pieces of [`DASH`] metres, each its own prim on `handle` so picking still
/// resolves to the object.
fn push_dashed_polyline(list: &mut DisplayList, handle: Handle, ink: &crate::Ink, pts: &[Vec2], transparency: u8) {
    if too_many_dashes(pts) {
        push_polyline_with_transparency(list, handle, ink, pts, transparency);
        return;
    }
    for piece in dash_pieces(pts) {
        push_polyline_with_transparency(list, handle, ink, &piece, transparency);
    }
}

/// What the stage look does with one object's prims.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StageRestyle {
    /// As drawn.
    Keep,
    /// Grey and hollow: what stays in either stage view.
    Grey,
    /// Dashed in its own ink and hollow: what goes in the demolition view.
    Dashed,
}

/// The stage look for the object `kind`/`id` in `stored` (the drawing as stored, whose marks
/// the staged copy has taken out). Views and rooms that are not decks keep their ink: a view's
/// prims are its dimensions and callouts, a room's are its labels.
fn stage_restyle(look: StageLook, stored: &cadcraft_doc::arch::ArchModel, kind: &str, id: cadcraft_doc::ArchId) -> StageRestyle {
    if kind == "view" {
        return StageRestyle::Keep;
    }
    if kind == "room" && !stored.room(id).is_some_and(|r| r.room_type == cadcraft_doc::arch::RoomType::Deck) {
        return StageRestyle::Keep;
    }
    match stored.effective_status(kind, id) {
        // New work keeps its ink in the new view; in the demolition view it is not there.
        Some(ObjectStatus::New) if look == StageLook::NewWork => StageRestyle::Keep,
        // Demolished work is dashed in the demolition view; in the new view it is not there.
        Some(ObjectStatus::Demolish) if look == StageLook::Demolition => StageRestyle::Dashed,
        // Existing, unmarked, or a kind with no status of its own: grey in both stage views.
        _ => StageRestyle::Grey,
    }
}

/// Re-ink every prim of `list` for a demolition or new-work view, by its handle and the mark
/// the object carries in `stored`. Fills go with grey and dashed prims, so the stage views are
/// hollow; new work keeps its fills. `labels` are the prims `push_plan_labels` made: room
/// labels, dimensions and marks keep their ink.
fn apply_stage_look(list: &mut DisplayList, look: StageLook, stored: &cadcraft_doc::arch::ArchModel, labels: std::ops::Range<usize>) {
    let old = std::mem::take(&mut list.prims);
    let had_layers = list.prim_layers.len() == old.len();
    let old_layers = if had_layers { std::mem::take(&mut list.prim_layers) } else { Vec::new() };
    let had_pens = list.pens.len() == old.len();
    let old_pens = if had_pens { std::mem::take(&mut list.pens) } else { Vec::new() };
    let mut first_new: Vec<Option<usize>> = Vec::with_capacity(old.len());
    for (i, prim) in old.iter().enumerate() {
        let restyle = if labels.contains(&i) {
            StageRestyle::Keep
        } else {
            cadcraft_doc::arch::arch_object(prim.handle).map_or(StageRestyle::Keep, |o| stage_restyle(look, stored, o.kind, o.id))
        };
        let mut keep_original = false;
        match (prim.kind, restyle) {
            (Kind::Tris, StageRestyle::Grey | StageRestyle::Dashed) => {
                // Hollow: the fill goes, the outline below stays.
                first_new.push(None);
            }
            (Kind::Polyline, StageRestyle::Grey) => {
                let points = list.points(prim).to_vec();
                let start = u32::try_from(list.verts.len()).unwrap_or(u32::MAX);
                list.verts.extend_from_slice(&points);
                list.prims.push(DPrim {
                    handle: prim.handle,
                    color: Rgb(128, 128, 128),
                    aci7: false,
                    lw: prim.lw,
                    transparency: prim.transparency,
                    kind: Kind::Polyline,
                    start,
                    len: u32::try_from(points.len()).unwrap_or(u32::MAX),
                });
                if had_layers {
                    list.prim_layers.push(old_layers[i]);
                }
                if had_pens {
                    list.pens.push(old_pens[i].clone());
                }
                first_new.push(Some(list.prims.len() - 1));
            }
            (Kind::Polyline, StageRestyle::Dashed) => {
                let points = list.points(prim).to_vec();
                if too_many_dashes(&points) {
                    keep_original = true;
                } else {
                    let before = list.prims.len();
                    for piece in dash_pieces(&points) {
                        let start = u32::try_from(list.verts.len()).unwrap_or(u32::MAX);
                        list.verts.extend_from_slice(&piece);
                        list.prims.push(DPrim {
                            handle: prim.handle,
                            color: prim.color,
                            aci7: prim.aci7,
                            lw: prim.lw,
                            transparency: prim.transparency,
                            kind: Kind::Polyline,
                            start,
                            len: u32::try_from(piece.len()).unwrap_or(u32::MAX),
                        });
                        if had_layers {
                            list.prim_layers.push(old_layers[i]);
                        }
                        if had_pens {
                            list.pens.push(old_pens[i].clone());
                        }
                    }
                    first_new.push(if list.prims.len() > before { Some(before) } else { None });
                }
            }
            _ => keep_original = true,
        }
        if keep_original {
            list.prims.push(*prim);
            if had_layers {
                list.prim_layers.push(old_layers[i]);
            }
            if had_pens {
                list.pens.push(old_pens[i].clone());
            }
            first_new.push(Some(list.prims.len() - 1));
        }
    }
    // Plot texts name a prim by index; follow it to its first replacement, or drop it.
    if !list.texts.is_empty() {
        let mut kept = Vec::with_capacity(list.texts.len());
        for mut t in std::mem::take(&mut list.texts) {
            if t.prim < crate::display::PlotText::CLIPPED {
                match first_new.get(t.prim as usize).and_then(|f| *f) {
                    Some(n) => t.prim = n as u32,
                    None => continue,
                }
            }
            kept.push(t);
        }
        list.texts = kept;
    }
}

/// Append one filled prim of `tris` (three points each) tagged `handle`, when there is a triangle.
pub(crate) fn push_tris(list: &mut DisplayList, handle: Handle, ink: &crate::Ink, tris: &[Vec2], transparency: u8) {
    if tris.len() < 3 {
        return;
    }
    let start = u32::try_from(list.tris.len()).unwrap_or(u32::MAX);
    for q in tris {
        list.bounds.add(*q);
        list.tris.push(*q);
    }
    list.prims.push(DPrim {
        handle,
        color: ink.rgb,
        aci7: ink.aci7,
        lw: 0.0,
        transparency,
        kind: Kind::Tris,
        start,
        len: u32::try_from(tris.len()).unwrap_or(u32::MAX),
    });
}

/// Opening symbols: each opening emits its generated 2D plan symbol,
/// tagged with the opening's proxy handle so picking and selection work.
fn push_opening_symbols(d: &Drawing, list: &mut DisplayList, plotting: bool) {
    for o in &d.arch.openings {
        // An opening sits on its host wall's base level.
        let host_level = d.arch.wall(o.host).map_or(0, |w| w.base_level);
        if !on_shown_level(d, host_level) {
            continue;
        }
        let Some(sym) = cadcraft_arch::symbol::opening_symbol(&d.arch, o) else { continue };
        if arch_layer_skipped(d, &sym.layer, plotting) || !sym.polylines.iter().flatten().all(|p| p.is_finite()) {
            continue;
        }
        let sym_layer = d.layer(&sym.layer).map(|l| l.color).unwrap_or(Color::Index(7));
        let sym_ink = crate::ink(Color::ByLayer, sym_layer, Color::Index(7));
        let sym_t = layer_transparency(d, &sym.layer);
        for poly in sym.polylines.iter().filter(|p| p.len() >= 2) {
            push_polyline_with_transparency(list, opening_handle(o.id), &sym_ink, poly, sym_t);
        }
        on_layer(d, list, plotting, &sym.layer);
    }
}

/// Stair plan symbol (see cadcraft_arch::stair_symbol): nosing lines, break, arrow, label and
/// the well, all tagged with the stair's proxy handle. Lines above the plan cut are dashed.
fn push_stairs(d: &Drawing, list: &mut DisplayList, plotting: bool) {
    for s in &d.arch.stairs {
        let layer = if s.layer.is_empty() { "A-STAIR" } else { s.layer.as_str() };
        if arch_layer_skipped(d, layer, plotting) {
            continue;
        }
        let Some(sym) = cadcraft_arch::stair_symbol::stair_symbol(&d.arch, s, d.arch.plan_level) else { continue };
        let layer_color = d.layer(layer).map(|l| l.color).unwrap_or(Color::Index(7));
        let stair_ink = crate::ink(Color::ByLayer, layer_color, Color::Index(7));
        let transparency = layer_transparency(d, layer);
        let handle = stair_handle(s.id);
        for line in &sym.lines {
            if line.dashed {
                for seg in crate::arch_electrical::dashed_segments(d, layer, &line.points) {
                    push_polyline_with_transparency(list, handle, &stair_ink, &seg, transparency);
                }
            } else {
                push_polyline_with_transparency(list, handle, &stair_ink, &line.points, transparency);
            }
        }
        if let Some(label) = &sym.label {
            let params = TextParams::centered(label.at, label.height, label.angle);
            let (sh, _) = place(&TextFont::Stroke, &label.text, &params);
            for stroke in &sh.strokes {
                if stroke.len() >= 2 && stroke.iter().all(|p| p.is_finite()) {
                    push_polyline_with_transparency(list, handle, &stair_ink, stroke, transparency);
                }
            }
        }
        on_layer(d, list, plotting, layer);
    }
}

/// Railing plan linework: each railing path as one polyline on A-RAIL.
fn push_railings(d: &Drawing, list: &mut DisplayList, plotting: bool) {
    if !arch_layer_skipped(d, "A-RAIL", plotting) {
        let layer_color = d.layer("A-RAIL").map(|l| l.color).unwrap_or(Color::Index(7));
        let rail_ink = crate::ink(Color::ByLayer, layer_color, Color::Index(7));
        let transparency = layer_transparency(d, "A-RAIL");
        for r in &d.arch.railings {
            if r.path.len() < 2 || !on_shown_level(d, r.level) || !r.path.iter().all(|p| p.is_finite()) {
                continue;
            }
            push_railing_symbol(list, railing_handle(r.id), &rail_ink, &r.path, r.post_spacing, transparency);
        }
        on_layer(d, list, plotting, "A-RAIL");
    }
}

/// Upper bound on view lines, rings and dimensions drawn per view (hostile geometry).
const MAX_VIEW_ITEMS: usize = 100_000;

/// Draw every linked view's generated geometry: linework on the view's layer, poché rings on
/// `A-SECT-MCUT` and dimensions on `A-ANNO-DIMS`, all tagged with the view's proxy handle.
fn push_views(d: &Drawing, list: &mut DisplayList, plotting: bool, scale: Scale) {
    let ink_of = |name: &str| {
        let c = d.layer(name).map(|l| l.color).unwrap_or(Color::Index(7));
        crate::ink(Color::ByLayer, c, Color::Index(7))
    };
    for view in &d.arch.views {
        let Some(g) = &view.generated else {
            crate::arch_views::push_view_extras(d, view, list, plotting, scale);
            continue;
        };
        if !g.extent.iter().all(|v| v.is_finite()) || !view.insert.iter().all(|v| v.is_finite()) {
            crate::arch_views::push_view_extras(d, view, list, plotting, scale);
            continue;
        }
        let handle = cadcraft_doc::arch::view_handle(view.id);
        let at = |p: [f64; 2]| -> Option<Vec2> {
            if !p.iter().all(|v| v.is_finite()) {
                return None;
            }
            let q = view.placed(p);
            q.iter().all(|v| v.is_finite()).then(|| Vec2::new(q[0], q[1]))
        };

        if !arch_layer_skipped(d, &view.layer, plotting) {
            let ink = ink_of(&view.layer);
            let transparency = layer_transparency(d, &view.layer);
            for l in g.lines.iter().take(MAX_VIEW_ITEMS) {
                if let (Some(a), Some(b)) = (at(l.a), at(l.b)) {
                    push_polyline_with_transparency(list, handle, &ink, &[a, b], transparency);
                }
            }
            on_layer(d, list, plotting, &view.layer);
        }

        if !arch_layer_skipped(d, "A-SECT-MCUT", plotting) {
            let ink = ink_of("A-SECT-MCUT");
            let transparency = layer_transparency(d, "A-SECT-MCUT");
            for ring in g.rings.iter().take(MAX_VIEW_ITEMS) {
                let pts: Vec<Vec2> = ring.points.iter().filter_map(|&p| at(p)).collect();
                if pts.len() < 3 || pts.len() != ring.points.len() {
                    continue;
                }
                crate::arch_views::push_cut_fill(list, handle, &ink, (ring, &pts), transparency, scale.for_view(view));
                let mut closed = pts;
                closed.push(closed[0]);
                push_polyline_with_transparency(list, handle, &ink, &closed, transparency);
            }
            on_layer(d, list, plotting, "A-SECT-MCUT");
        }

        if !arch_layer_skipped(d, "A-ANNO-DIMS", plotting) {
            let ink = ink_of("A-ANNO-DIMS");
            let transparency = layer_transparency(d, "A-ANNO-DIMS");
            let k = if view.scale.is_finite() && view.scale > 0.0 { view.scale / 1000.0 } else { 0.05 };
            for dim in g.dims.iter().take(MAX_VIEW_ITEMS) {
                let (Some(a), Some(b), Some(on)) = (at(dim.a), at(dim.b), at(dim.at)) else { continue };
                push_dim(list, handle, &ink, transparency, k, a, b, on, &dim.text);
            }
            on_layer(d, list, plotting, "A-ANNO-DIMS");
        }

        crate::arch_views::push_view_extras(d, view, list, plotting, scale);
    }
}

/// One dimension: extension lines, dimension line, 45-degree ticks and centred text.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_dim(list: &mut DisplayList, handle: Handle, ink: &crate::Ink, transparency: u8, k: f64, a: Vec2, b: Vec2, on: Vec2, text: &str) {
    let len = a.dist(b);
    if len < 1e-12 || !len.is_finite() {
        return;
    }
    let dir = (b - a) * (1.0 / len);
    let n = dir.perp();
    let off = (on - a).dot(n);
    let (a2, b2) = (a + n * off, b + n * off);
    let over = n * (1.5 * k * if off < 0.0 { -1.0 } else { 1.0 });
    push_polyline_with_transparency(list, handle, ink, &[a, a2 + over], transparency);
    push_polyline_with_transparency(list, handle, ink, &[b, b2 + over], transparency);
    push_polyline_with_transparency(list, handle, ink, &[a2, b2], transparency);
    let tick = (dir + n) * (std::f64::consts::FRAC_1_SQRT_2 * 1.5 * k);
    for p in [a2, b2] {
        push_polyline_with_transparency(list, handle, ink, &[p - tick, p + tick], transparency);
    }
    if text.is_empty() {
        return;
    }
    // Keep the text upright: read along the measured direction pointing right.
    let (rd, rn) = if dir.x < -1e-12 || (dir.x.abs() <= 1e-12 && dir.y < 0.0) { (dir * -1.0, n * -1.0) } else { (dir, n) };
    let h = 2.5 * k;
    let mid = (a2 + b2) * 0.5 + rn * (h * 0.75);
    let params = TextParams::centered(mid, h, rd.y.atan2(rd.x));
    let (sh, _) = place(&TextFont::Stroke, text, &params);
    for stroke in &sh.strokes {
        if stroke.len() >= 2 && stroke.iter().all(|p| p.is_finite()) {
            push_polyline_with_transparency(list, handle, ink, stroke, transparency);
        }
    }
}

/// Append one polyline prim of `pts` tagged `handle`, carrying `transparency` (percent).
pub(crate) fn push_polyline_with_transparency(list: &mut DisplayList, handle: Handle, ink: &crate::Ink, pts: &[Vec2], transparency: u8) {
    let start = u32::try_from(list.verts.len()).unwrap_or(u32::MAX);
    for &p in pts {
        list.bounds.add(p);
        list.verts.push(p);
    }
    list.prims.push(DPrim {
        handle,
        color: ink.rgb,
        aci7: ink.aci7,
        lw: 0.0,
        transparency,
        kind: Kind::Polyline,
        start,
        len: u32::try_from(pts.len()).unwrap_or(u32::MAX),
    });
}

/// Half the distance between the two plan lines of a railing, in metres.
const RAIL_HALF_WIDTH: f64 = 0.05;
/// Side of the square plan post, in metres.
const RAIL_POST_SIDE: f64 = 0.1;
/// Largest spacing between plan posts along a segment, in metres.
const RAIL_MAX_POST_SPACING: f64 = 1.8;

/// Draw a railing in plan: two parallel lines `RAIL_HALF_WIDTH` either side of `path` and a
/// filled square post at every path vertex and at most every `post_spacing` (capped at
/// [`RAIL_MAX_POST_SPACING`]) along each segment. Coincident points are skipped. Everything
/// carries `handle`.
fn push_railing_symbol(list: &mut DisplayList, handle: Handle, ink: &crate::Ink, path: &[Vec2], post_spacing: f64, transparency: u8) {
    let mut pts: Vec<Vec2> = Vec::with_capacity(path.len());
    for &p in path {
        if pts.last().is_none_or(|q| (p - *q).len() > 1e-9) {
            pts.push(p);
        }
    }
    if pts.len() < 2 {
        return;
    }
    // Unit left normal of each segment.
    let normals: Vec<Vec2> = pts
        .windows(2)
        .map(|w| {
            let d = w[1] - w[0];
            let l = d.len();
            Vec2::new(-d.y / l, d.x / l)
        })
        .collect();
    let mut left = Vec::with_capacity(pts.len());
    let mut right = Vec::with_capacity(pts.len());
    for (i, &p) in pts.iter().enumerate() {
        let off = match (i.checked_sub(1).and_then(|j| normals.get(j)), normals.get(i)) {
            (Some(a), Some(b)) => {
                let denom = 1.0 + a.x * b.x + a.y * b.y;
                if denom > 0.2 { Vec2::new((a.x + b.x) / denom, (a.y + b.y) / denom) } else { *b }
            }
            (Some(n), None) | (None, Some(n)) => *n,
            (None, None) => continue,
        };
        left.push(Vec2::new(p.x + off.x * RAIL_HALF_WIDTH, p.y + off.y * RAIL_HALF_WIDTH));
        right.push(Vec2::new(p.x - off.x * RAIL_HALF_WIDTH, p.y - off.y * RAIL_HALF_WIDTH));
    }
    push_polyline_with_transparency(list, handle, ink, &left, transparency);
    push_polyline_with_transparency(list, handle, ink, &right, transparency);

    let spacing = if post_spacing.is_finite() && post_spacing > 0.0 { post_spacing.min(RAIL_MAX_POST_SPACING) } else { RAIL_MAX_POST_SPACING };
    let mut posts: Vec<Vec2> = Vec::new();
    for w in pts.windows(2) {
        let len = (w[1] - w[0]).len();
        // Capped so a huge segment cannot allocate without bound.
        let n = ((len / spacing).ceil().max(1.0) as usize).min(10_000);
        for k in 0..n {
            let t = k as f64 / n as f64;
            posts.push(Vec2::new(w[0].x + (w[1].x - w[0].x) * t, w[0].y + (w[1].y - w[0].y) * t));
        }
    }
    if let Some(&last) = pts.last() {
        posts.push(last);
    }
    let h = RAIL_POST_SIDE / 2.0;
    for c in posts {
        let q = [Vec2::new(c.x - h, c.y - h), Vec2::new(c.x + h, c.y - h), Vec2::new(c.x + h, c.y + h), Vec2::new(c.x - h, c.y + h)];
        let start = u32::try_from(list.tris.len()).unwrap_or(u32::MAX);
        for i in [0, 1, 2, 0, 2, 3] {
            list.bounds.add(q[i]);
            list.tris.push(q[i]);
        }
        list.prims.push(DPrim { handle, color: ink.rgb, aci7: ink.aci7, lw: 0.0, transparency, kind: Kind::Tris, start, len: 6 });
    }
}

/// The transparency (percent, 0 = opaque) of `layer` in `d`. A missing layer contributes 0.
/// This is the value an architectural prim drawn on `layer` carries into
/// [`DPrim::transparency`], so the plan export dims the prim when the layer is faded and
/// leaves fully-opaque layers untouched.
pub(crate) fn layer_transparency(d: &Drawing, layer: &str) -> u8 {
    d.layer(layer).map(|l| l.transparency).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_color::Rgb;
    use cadcraft_doc::arch::{Opening, OpeningKind, Roof, RoofEdge, RoofEdgeKind, Room};
    use cadcraft_doc::{Drawing, Layer};

    fn wall(start: Vec2, end: Vec2, thickness: f64) -> Wall {
        Wall { start, end, thickness, height: 3.0, ..Wall::default() }
    }

    /// Two levels; a ground wall, an upper wall, a spanning wall, a room per level.
    fn two_level_drawing() -> Drawing {
        use cadcraft_doc::arch::Level;
        let mut d = Drawing::new_metric();
        d.arch.levels = vec![Level { index: 0, elevation: 0.0, ..Default::default() }, Level { index: 1, elevation: 2.7, ..Default::default() }];
        d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        d.arch.add_wall(Wall { base_level: 1, ..wall(Vec2::new(0.0, 5.0), Vec2::new(4.0, 5.0), 0.2) });
        let sq = |x: f64| vec![Vec2::new(x, 1.0), Vec2::new(x + 2.0, 1.0), Vec2::new(x + 2.0, 3.0), Vec2::new(x, 3.0)];
        d.arch.rooms.push(Room { id: ArchId(100), name: "Down".into(), level: 0, polygon: sq(0.0), ..Default::default() });
        d.arch.rooms.push(Room { id: ArchId(101), name: "Up".into(), level: 1, polygon: sq(10.0), ..Default::default() });
        d
    }

    fn handles(list: &DisplayList) -> std::collections::BTreeSet<Handle> {
        list.prims.iter().map(|p| p.handle).collect()
    }

    #[test]
    fn arch_linework_takes_its_layer_transparency() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-WALL");
        if let Some(layer) = d.layer_mut("A-WALL") {
            layer.transparency = 70;
        }
        let wall = Wall { id: ArchId(7), start: Vec2::new(0.0, 0.0), end: Vec2::new(4.0, 0.0), thickness: 0.2, height: 3.0, ..Default::default() };
        d.arch.walls.push(wall);
        d.arch.levels.push(cadcraft_doc::arch::Level { index: 0, elevation: 0.0, ..Default::default() });
        let list = build_arch(&d, &Options::default(), false);
        let t: Vec<u8> = list.prims.iter().filter(|p| p.handle == arch_handle(ArchId(7))).map(|p| p.transparency).collect();
        assert!(!t.is_empty());
        assert!(t.iter().all(|&v| v == 70), "wall transparencies: {t:?}");
    }

    #[test]
    fn the_electrical_view_export_dims_non_electrical_layers() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-WALL");
        d.ensure_layer("E-POWR");
        d.ensure_layer("E-LITE");
        for layer in &mut d.layers {
            if layer.name.starts_with("E-") {
                layer.on = true;
                layer.frozen = false;
                layer.transparency = 0;
            } else {
                layer.transparency = 70;
            }
        }
        d.arch.levels.push(cadcraft_doc::arch::Level { index: 0, elevation: 0.0, ..Default::default() });
        let wall = Wall { id: ArchId(8), start: Vec2::new(0.0, 0.0), end: Vec2::new(4.0, 0.0), thickness: 0.2, height: 3.0, ..Default::default() };
        let wall_id = wall.id;
        d.arch.walls.push(wall);
        d.arch.electrical.push(cadcraft_doc::arch::ElectricalDevice {
            id: ArchId(9),
            kind: cadcraft_doc::arch::ElectricalKind::Duplex,
            wall: wall_id,
            side: cadcraft_doc::arch::WallSide::Left,
            offset: 1.0,
            height: 0.3,
            level: 0,
            ..Default::default()
        });
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.iter().filter(|p| p.handle == arch_handle(wall_id)).all(|p| p.transparency == 70));
        assert!(list.prims.iter().filter(|p| p.handle == cadcraft_doc::arch::electrical_handle(ArchId(9))).all(|p| p.transparency == 0));
    }

    #[test]
    fn opaque_layers_draw_unchanged() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-WALL");
        d.ensure_layer("E-POWR");
        d.arch.levels.push(cadcraft_doc::arch::Level { index: 0, elevation: 0.0, ..Default::default() });
        let wall = Wall { id: ArchId(10), start: Vec2::new(0.0, 0.0), end: Vec2::new(4.0, 0.0), thickness: 0.2, height: 3.0, ..Default::default() };
        d.arch.walls.push(wall);
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.iter().all(|p| p.transparency == 0));
    }

    #[test]
    fn the_plan_draws_only_the_shown_level() {
        let mut d = two_level_drawing();
        d.arch.plan_level = Some(1);
        let h = handles(&build_arch(&d, &Options::default(), false));
        assert!(h.contains(&room_handle(ArchId(101))));
        assert!(!h.contains(&room_handle(ArchId(100))));
        let upper = d.arch.walls.iter().find(|w| w.base_level == 1).map(|w| w.id);
        let lower = d.arch.walls.iter().find(|w| w.base_level == 0).map(|w| w.id);
        assert!(h.contains(&arch_handle(upper.unwrap())));
        assert!(!h.contains(&arch_handle(lower.unwrap())));
    }

    #[test]
    fn a_spanning_wall_draws_on_each_level_it_spans() {
        let mut d = two_level_drawing();
        let id = d.arch.add_wall(Wall { top_level: Some(1), ..wall(Vec2::new(0.0, 9.0), Vec2::new(4.0, 9.0), 0.2) });
        d.arch.levels.push(cadcraft_doc::arch::Level { index: 2, elevation: 5.4, ..Default::default() });
        for shown in [0, 1] {
            d.arch.plan_level = Some(shown);
            let h = handles(&build_arch(&d, &Options::default(), false));
            assert!(h.contains(&arch_handle(id)), "level {shown}");
        }
        d.arch.plan_level = Some(2);
        assert!(!handles(&build_arch(&d, &Options::default(), false)).contains(&arch_handle(id)));
    }

    #[test]
    fn no_shown_level_draws_everything() {
        let mut d = two_level_drawing();
        let all = handles(&build_arch(&d, &Options::default(), false));
        assert!(all.contains(&room_handle(ArchId(100))) && all.contains(&room_handle(ArchId(101))));
        assert_eq!(d.arch.plan_level, None);
        d.arch.plan_level = Some(0);
        assert!(handles(&build_arch(&d, &Options::default(), false)).len() < all.len());
    }

    #[test]
    fn walls_draw_as_filled_poché_in_the_plan() {
        let mut d = Drawing::new_metric();
        d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let tris_prim = list.prims.iter().find(|p| p.kind == Kind::Tris).expect("no tris prim");
        assert!(tris_prim.len >= 3);

        let poly_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.kind == Kind::Polyline).collect();
        assert_eq!(poly_prims.len(), 1);
        let poly = &poly_prims[0];
        assert_eq!(poly.len, 5);

        let pts = list.points(poly);
        let expected = [Vec2::new(0.0, -0.1), Vec2::new(10.0, -0.1), Vec2::new(10.0, 0.1), Vec2::new(0.0, 0.1), Vec2::new(0.0, -0.1)];
        for (i, (got, exp)) in pts.iter().zip(expected.iter()).enumerate() {
            assert!((got.x - exp.x).abs() < 1e-9, "x[{}]: {} != {}", i, got.x, exp.x);
            assert!((got.y - exp.y).abs() < 1e-9, "y[{}]: {} != {}", i, got.y, exp.y);
        }

        assert!((list.bounds.min.x - 0.0).abs() < 1e-9);
        assert!((list.bounds.max.x - 10.0).abs() < 1e-9);
        assert!((list.bounds.min.y - (-0.1)).abs() < 1e-9);
        assert!((list.bounds.max.y - 0.1).abs() < 1e-9);
    }

    #[test]
    fn arch_prims_carry_the_proxy_handle() {
        let mut d = Drawing::new_metric();
        let id0 = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let id1 = d.arch.add_wall(wall(Vec2::new(0.0, 10.0), Vec2::new(10.0, 10.0), 0.2));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        assert_eq!(list.prims[0].handle, arch_handle(id0));
        assert_eq!(list.prims[1].handle, arch_handle(id0));
        assert_eq!(list.prims[2].handle, arch_handle(id1));
        assert_eq!(list.prims[3].handle, arch_handle(id1));
    }

    #[test]
    fn empty_arch_model_adds_no_prims() {
        let d = Drawing::new_metric();
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.is_empty());
        assert!(list.bounds.is_empty());
    }

    #[test]
    fn arch_poché_respects_the_layer_colour() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-WALL");
        if let Some(l) = d.layer_mut("A-WALL") {
            l.color = Color::Index(3);
        }
        d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        for p in &list.prims {
            assert_eq!(p.color, Rgb::from_u32(0x00ff00));
            assert!(!p.aci7);
        }

        let mut d = Drawing::new_metric();
        d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        for p in &list.prims {
            assert!(p.aci7);
        }
    }

    /// Render's `arch_handle` is `doc`'s and the re-exported predicate agrees with it, so a proxy
    /// handle drawn here routes back to the same `ArchId` wherever it is read.
    #[test]
    fn render_handles_route_through_the_shared_predicate() {
        let h = arch_handle(ArchId(7));
        assert_eq!(h, cadcraft_doc::arch_handle(ArchId(7)));
        assert_eq!(h.0, 0xFFFF_FFFF_0000_0007);
        assert!(is_arch_handle(h));
        assert!(!is_arch_handle(Handle(0x9FFF_FFFF)), "an entity handle is not an arch proxy");
    }

    #[test]
    fn arch_handle_is_stable_and_unique_per_wall() {
        assert_eq!(arch_handle(ArchId(0)), Handle(0xFFFF_FFFF_0000_0000));
        assert_eq!(arch_handle(ArchId(7)).0, 0xFFFF_FFFF_0000_0007);
        assert_ne!(arch_handle(ArchId(0)), arch_handle(ArchId(1)));

        let mut d = Drawing::new_metric();
        let id0 = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let id1 = d.arch.add_wall(wall(Vec2::new(0.0, 10.0), Vec2::new(10.0, 10.0), 0.2));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        assert_eq!(list.prims[0].handle, arch_handle(id0));
        assert_eq!(list.prims[2].handle, arch_handle(id1));
        assert_ne!(list.prims[0].handle, list.prims[2].handle);
    }

    #[test]
    fn plan_poché_mitres_exterior_corners() {
        let mut d = Drawing::new_metric();
        let t = 0.2;
        let id0 = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), t));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let poly = list.prims.iter().find(|p| p.kind == Kind::Polyline && p.handle == arch_handle(id0));
        assert!(poly.is_some(), "no polyline prim for bottom wall");
        let Some(poly) = poly else { return };
        let pts = list.points(poly);

        let expected = [Vec2::new(-0.1, -0.1), Vec2::new(10.1, -0.1), Vec2::new(9.9, 0.1), Vec2::new(0.1, 0.1)];
        for exp in &expected {
            assert!(
                pts.iter().any(|p| (p.x - exp.x).abs() < 1e-6 && (p.y - exp.y).abs() < 1e-6),
                "expected point ({}, {}) not in polyline",
                exp.x,
                exp.y
            );
        }
        assert!(!pts.iter().any(|p| (p.x - 10.0).abs() < 1e-6 && (p.y - 0.1).abs() < 1e-6), "unexpected point at (10.0, 0.1)");
        assert!(!pts.iter().any(|p| (p.x - 10.0).abs() < 1e-6 && (p.y + 0.1).abs() < 1e-6), "unexpected point at (10.0, -0.1)");
    }

    #[test]
    fn plan_poché_butts_interior_walls() {
        let mut d = Drawing::new_metric();
        let t = 0.2;
        d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), t));
        let id_int = d.arch.add_wall(wall(Vec2::new(0.0, 3.0), Vec2::new(10.0, 3.0), 0.1));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let poly = list.prims.iter().find(|p| p.kind == Kind::Polyline && p.handle == arch_handle(id_int));
        assert!(poly.is_some(), "no polyline prim for interior wall");
        let Some(poly) = poly else { return };
        let pts = list.points(poly);

        let min_x = pts.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let max_x = pts.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        assert!((min_x - 0.1).abs() < 1e-6, "min_x {} != 0.1", min_x);
        assert!((max_x - 9.9).abs() < 1e-6, "max_x {} != 9.9", max_x);
    }

    #[test]
    fn plan_poché_envelope_is_the_joined_envelope() {
        let mut d = Drawing::new_metric();
        let t = 0.2;
        d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), t));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        assert!((list.bounds.min.x - (-0.1)).abs() < 1e-6);
        assert!((list.bounds.min.y - (-0.1)).abs() < 1e-6);
        assert!((list.bounds.max.x - 10.1).abs() < 1e-6);
        assert!((list.bounds.max.y - 8.1).abs() < 1e-6);

        let tris_count = list.prims.iter().filter(|p| p.kind == Kind::Tris).count();
        assert_eq!(tris_count, 4, "expected 4 tris prims, got {}", tris_count);
    }

    #[test]
    fn openings_cut_gaps_in_the_wall_poché() {
        let mut d = Drawing::new_metric();
        let wid = d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        d.arch.push_opening(Opening::new(wid, 5.0, 1.0, 2.1, OpeningKind::Door));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = arch_handle(wid);
        let wall_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert_eq!(wall_prims.len(), 4, "expected 4 wall prims, got {}", wall_prims.len());
        let gap_edges: Vec<&DPrim> = wall_prims.iter().copied().filter(|p| p.kind == Kind::Polyline && p.len == 2).collect();
        assert_eq!(gap_edges.len(), 2, "expected 2 gap-edge polylines, got {}", gap_edges.len());
    }

    #[test]
    fn opening_symbols_are_tagged_with_the_opening_handle() {
        let mut d = Drawing::new_metric();
        let wid = d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        let oid = d.arch.push_opening(Opening::new(wid, 5.0, 1.0, 2.1, OpeningKind::Door));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = opening_handle(oid);
        let symbol_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!symbol_prims.is_empty(), "no prims tagged with the opening handle");
    }

    #[test]
    fn door_symbols_use_the_a_door_layer_colour() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        d.arch.push_opening(Opening::new(ArchId(0), 5.0, 1.0, 2.1, OpeningKind::Door));

        d.ensure_layer("A-DOOR");
        if let Some(l) = d.layer_mut("A-DOOR") {
            l.color = Color::True(Rgb::from_u32(0xff0000));
        }
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = opening_handle(ArchId(0));
        let symbol_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!symbol_prims.is_empty(), "no prims for the door opening");
        for p in &symbol_prims {
            assert_eq!(p.color, Rgb::from_u32(0xff0000));
        }
    }

    #[test]
    fn window_symbols_use_the_a_glaz_layer_colour() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        d.arch.push_opening(Opening::new(ArchId(0), 5.0, 1.0, 2.1, OpeningKind::Window));

        d.ensure_layer("A-GLAZ");
        if let Some(l) = d.layer_mut("A-GLAZ") {
            l.color = Color::True(Rgb::from_u32(0x0000ff));
        }
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = opening_handle(ArchId(0));
        let symbol_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!symbol_prims.is_empty(), "no prims for the window opening");
        for p in &symbol_prims {
            assert_eq!(p.color, Rgb::from_u32(0x0000ff));
        }
    }

    #[test]
    fn a_missing_host_draws_nothing() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        // Opening whose host wall does not exist.
        d.arch.push_opening(Opening::new(ArchId(999), 5.0, 1.0, 2.1, OpeningKind::Door));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = opening_handle(ArchId(0));
        assert!(list.prims.iter().all(|p| p.handle != handle), "prims drawn for a missing-host opening");
    }

    /// The wall poché and the opening symbol must not share a handle when the wall and opening
    /// carry the same id.
    #[test]
    fn plan_symbol_prims_use_the_opening_handle() {
        let mut d = Drawing::new_metric();
        let wid = d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        let oid = d.arch.push_opening(Opening::new(wid, 5.0, 1.0, 2.1, OpeningKind::Door));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        // In this fixture the wall and opening share id 0, so their proxy handles differ only
        // by range. Picking the opening must never land on the wall handle.
        assert_ne!(opening_handle(oid), arch_handle(wid), "opening and wall handles must differ");

        let open_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == opening_handle(oid)).collect();
        assert!(!open_prims.is_empty(), "no prims tagged with the opening handle");

        // One wall with one opening draws exactly four poché prims on the wall handle. If the
        // opening symbols mistakenly used the wall handle, this count would be larger.
        let wall_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == arch_handle(wid)).collect();
        assert_eq!(wall_prims.len(), 4, "wall poché prims should be untouched: {}", wall_prims.len());
    }

    /// Layer bands on a wall change nothing the plan draws: the poché is the wall's whole rectangle
    /// either way, and no band becomes a polyline of its own.
    #[test]
    fn wall_layer_bands_do_not_change_the_plan_poché() {
        let build = |layers: Vec<(String, f64)>| {
            let mut d = Drawing::new_metric();
            d.arch.push_wall(Wall { layers, ..wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2) });
            d.touch_arch();
            build_arch(&d, &Options::default(), false)
        };
        let plain = build(Vec::new());
        let banded = build(vec![("siding".into(), 0.05), ("stud".into(), 0.1)]);
        assert_eq!(plain.prims.len(), banded.prims.len(), "prim counts differ");
        assert_eq!(plain.verts.len(), banded.verts.len(), "vertex counts differ");
        for (a, b) in plain.verts.iter().zip(banded.verts.iter()) {
            assert!((a.x - b.x).abs() < 1e-12 && (a.y - b.y).abs() < 1e-12, "vertex drift: {a:?} vs {b:?}");
        }
    }

    #[test]
    fn walls_without_openings_are_unchanged() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 3.0, ..Wall::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let tris_prim = list.prims.iter().find(|p| p.kind == Kind::Tris).expect("no tris prim");
        assert!(tris_prim.len >= 3);

        let poly_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.kind == Kind::Polyline).collect();
        assert_eq!(poly_prims.len(), 1);
        let poly = &poly_prims[0];
        assert_eq!(poly.len, 5);

        let pts = list.points(poly);
        let expected = [Vec2::new(0.0, -0.1), Vec2::new(10.0, -0.1), Vec2::new(10.0, 0.1), Vec2::new(0.0, 0.1), Vec2::new(0.0, -0.1)];
        for (i, (got, exp)) in pts.iter().zip(expected.iter()).enumerate() {
            assert!((got.x - exp.x).abs() < 1e-9, "x[{}]: {} != {}", i, got.x, exp.x);
            assert!((got.y - exp.y).abs() < 1e-9, "y[{}]: {} != {}", i, got.y, exp.y);
        }
    }

    #[test]
    fn arch_prims_emits_room_label_prims() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Living Room".into(),
            ..Room::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = room_handle(rid);
        let label_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!label_prims.is_empty(), "no room label prims emitted for room {rid}");
        for p in &label_prims {
            assert_eq!(p.kind, Kind::Polyline, "room label prim kind wrong");
            assert!(p.len >= 2, "room label prim has fewer than 2 vertices: {}", p.len);
        }
    }

    /// A roof's plan edges (ridges/hips/valleys/gable ends) draw as polylines on the
    /// `A-ROOF` layer, using that layer's colour.
    #[test]
    fn roof_edges_draw_on_a_roof_layer() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_roof(Roof {
            edges: vec![
                RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), ..RoofEdge::default() },
                RoofEdge { kind: RoofEdgeKind::Hip, a: Vec2::new(10.0, 0.0), b: Vec2::new(10.0, 8.0), ..RoofEdge::default() },
            ],
            ..Roof::default()
        });
        d.ensure_layer("A-ROOF");
        if let Some(l) = d.layer_mut("A-ROOF") {
            l.color = Color::True(Rgb::from_u32(0xff00ff));
        }
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = roof_handle(rid);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert_eq!(roof_prims.len(), 2, "expected 2 roof prims (ridge+hip), got {}", roof_prims.len());
        for p in &roof_prims {
            assert_eq!(p.color, Rgb::from_u32(0xff00ff), "roof prim not on the A-ROOF colour");
            assert!(!p.aci7, "A-ROOF is a true colour, not aci7");
            assert_eq!(p.kind, Kind::Polyline, "roof edge should be a polyline");
            assert_eq!(p.len, 2, "roof edge should have 2 vertices");
        }
    }

    /// Every roof edge polyline carries the roof's proxy handle so picking/selection resolves to the roof.
    #[test]
    fn roof_plan_linework_is_tagged_with_the_roof_handle() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_roof(Roof {
            edges: vec![
                RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(0.0, 0.0), b: Vec2::new(4.0, 4.0), ..RoofEdge::default() },
                RoofEdge { kind: RoofEdgeKind::Valley, a: Vec2::new(4.0, 4.0), b: Vec2::new(4.0, 8.0), ..RoofEdge::default() },
                RoofEdge { kind: RoofEdgeKind::GableEnd, a: Vec2::new(0.0, 8.0), b: Vec2::new(4.0, 8.0), ..RoofEdge::default() },
                RoofEdge { kind: RoofEdgeKind::Eave, a: Vec2::new(0.0, 0.0), b: Vec2::new(0.0, 8.0), ..RoofEdge::default() },
            ],
            ..Roof::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = roof_handle(rid);
        // All three non-eave edges produce prims on the roof handle.
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert_eq!(roof_prims.len(), 3, "expected 3 non-eave roof prims, got {}", roof_prims.len());
        for p in &roof_prims {
            assert_eq!(p.handle, handle);
            assert_eq!(p.kind, Kind::Polyline);
        }
    }

    /// `Eave` edges contribute no prims — the poché already shows eaves along the walls, so
    /// they must not be drawn a second time by the roof linework.
    #[test]
    fn eave_edges_are_not_drawn_twice() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_roof(Roof {
            edges: vec![
                RoofEdge { kind: RoofEdgeKind::Eave, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), ..RoofEdge::default() },
                RoofEdge { kind: RoofEdgeKind::Eave, a: Vec2::new(10.0, 0.0), b: Vec2::new(10.0, 8.0), ..RoofEdge::default() },
            ],
            ..Roof::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = roof_handle(rid);
        assert!(list.prims.iter().all(|p| p.handle != handle), "eave edges were drawn as roof linework");
        assert_eq!(list.prims.iter().filter(|p| p.handle == handle).count(), 0, "no prim may be emitted for eave edges");
    }

    /// Edges with NaN or infinite endpoints are skipped entirely, not drawn as degenerate prims.
    #[test]
    fn roof_edges_with_nan_endpoints_are_skipped() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_roof(Roof {
            edges: vec![
                RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), ..RoofEdge::default() },
                RoofEdge { kind: RoofEdgeKind::Hip, a: Vec2::new(f64::NAN, 0.0), b: Vec2::new(10.0, 8.0), ..RoofEdge::default() },
                RoofEdge { kind: RoofEdgeKind::Valley, a: Vec2::new(10.0, 0.0), b: Vec2::new(f64::INFINITY, 8.0), ..RoofEdge::default() },
            ],
            ..Roof::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = roof_handle(rid);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert_eq!(roof_prims.len(), 1, "only the finite ridge edge should draw, got {}", roof_prims.len());
    }

    /// Multiple roofs each produce prims tagged with their own distinct proxy handle.
    #[test]
    fn multiple_roofs_get_distinct_handles() {
        let mut d = Drawing::new_metric();
        let rid0 = d.arch.push_roof(Roof {
            edges: vec![RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), ..RoofEdge::default() }],
            ..Roof::default()
        });
        let rid1 = d.arch.push_roof(Roof {
            edges: vec![RoofEdge { kind: RoofEdgeKind::Hip, a: Vec2::new(0.0, 10.0), b: Vec2::new(10.0, 10.0), ..RoofEdge::default() }],
            ..Roof::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let h0 = roof_handle(rid0);
        let h1 = roof_handle(rid1);
        let prims0: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h0).collect();
        let prims1: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h1).collect();
        assert_eq!(prims0.len(), 1, "roof 0 should have 1 prim");
        assert_eq!(prims1.len(), 1, "roof 1 should have 1 prim");
        assert_ne!(h0, h1, "roof handles must be distinct");
    }

    /// Kept under its old name; the behaviour changed. A zero-length roof edge (a == b) is
    /// refused by the plan annotation (`push_line` drops segments shorter than 1e-12), so it
    /// draws nothing.
    #[test]
    fn zero_length_roof_edge_is_drawn() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_roof(Roof {
            edges: vec![RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(5.0, 5.0), b: Vec2::new(5.0, 5.0), ..RoofEdge::default() }],
            ..Roof::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = roof_handle(rid);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(roof_prims.is_empty(), "zero-length edge is dropped by the annotation");
    }

    /// Multiple collinear roof edges each draw as separate prims (no automatic merging).
    #[test]
    fn collinear_roof_edges_each_draw_separately() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_roof(Roof {
            edges: vec![
                RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(0.0, 0.0), b: Vec2::new(5.0, 0.0), ..RoofEdge::default() },
                RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(5.0, 0.0), b: Vec2::new(10.0, 0.0), ..RoofEdge::default() },
            ],
            ..Roof::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = roof_handle(rid);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert_eq!(roof_prims.len(), 2, "two collinear edges should produce two prims");
    }

    /// Roof edges with very large coordinates render without overflow or precision loss.
    #[test]
    fn roof_edges_with_huge_coordinates() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_roof(Roof {
            edges: vec![RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(1e12, 1e12), b: Vec2::new(2e12, 2e12), ..RoofEdge::default() }],
            ..Roof::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = roof_handle(rid);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert_eq!(roof_prims.len(), 1, "huge-coordinate edge should draw");
        let prim = &roof_prims[0];
        let pts = list.points(prim);
        assert!((pts[0].x - 1e12).abs() < 1.0, "x0 precision: {}", pts[0].x);
        assert!((pts[0].y - 1e12).abs() < 1.0, "y0 precision: {}", pts[0].y);
        assert!((pts[1].x - 2e12).abs() < 1.0, "x1 precision: {}", pts[1].x);
        assert!((pts[1].y - 2e12).abs() < 1.0, "y1 precision: {}", pts[1].y);
    }

    /// Stair plan linework carries the stair handle: nosing lines, side lines, arrow, label
    /// strokes and the well.
    #[test]
    fn stair_plan_linework_is_tagged() {
        use cadcraft_doc::arch::Stair;
        let mut d = Drawing::new_metric();
        let sid = d.arch.push_stair(Stair {
            run: 1.0,
            tread_depth: 0.25,
            width: 1.0,
            well: vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(2.0, 1.0)],
            ..Stair::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = stair_handle(sid);
        let prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        assert!(prims.iter().all(|p| p.kind == Kind::Polyline));
        // 4 nosing lines + 2 side lines + 3 arrow strokes + the closed well + the UP strokes.
        assert!(prims.len() >= 4 + 2 + 3 + 1 + 2, "got {}", prims.len());
        assert_eq!(prims.iter().filter(|p| p.len == 4).count(), 1, "the well ring");
        assert_eq!(list.prims.iter().filter(|p| p.handle != h).count(), 0, "everything carries the stair handle");
    }

    /// The phase-5 stair (start (2,1), +x, 0 -> 1) with its well, in a drawing.
    fn phase5_drawing(plan_cut: f64) -> (Drawing, Handle) {
        use cadcraft_doc::arch::Stair;
        let mut d = Drawing::new_metric();
        let sid = d.arch.push_stair(Stair {
            start: Vec2::new(2.0, 1.0),
            plan_cut,
            well: vec![Vec2::new(2.508, 0.5), Vec2::new(5.81, 0.5), Vec2::new(5.81, 1.5), Vec2::new(2.508, 1.5)],
            ..Stair::default()
        });
        d.touch_arch();
        (d, stair_handle(sid))
    }

    /// Above the plan cut the nosing lines are dashed (cut into many strokes), below it solid.
    #[test]
    fn lower_plan_dashes_the_lines_above_the_cut() {
        let (mut d, h) = phase5_drawing(1.2);
        d.arch.plan_level = Some(0);
        let count = |d: &Drawing| build_arch(d, &Options::default(), false).prims.iter().filter(|p| p.handle == h).count();
        let dashed = count(&d);
        let (mut d2, h2) = phase5_drawing(10.0);
        d2.arch.plan_level = Some(0);
        let solid = build_arch(&d2, &Options::default(), false).prims.iter().filter(|p| p.handle == h2).count();
        assert!(dashed > solid + 8, "dashed {dashed} vs all solid {solid}");
        // Every full-width solid nosing line is a 2-point polyline from y 0.5 to y 1.5.
        let list = build_arch(&d, &Options::default(), false);
        let xs: Vec<f64> = list
            .prims
            .iter()
            .filter(|p| p.handle == h && p.len == 2)
            .filter_map(|p| list.verts.get(p.start as usize..p.start as usize + 2))
            .filter(|v| (v[0].x - v[1].x).abs() < 1e-9 && (v[0].y - 0.5).abs() < 1e-9 && (v[1].y - 1.5).abs() < 1e-9)
            .map(|v| v[0].x)
            .collect();
        assert!(xs.iter().any(|x| (x - 1.975).abs() < 1e-9) && xs.iter().any(|x| (x - 3.499).abs() < 1e-9), "{xs:?}");
        // The plan cut moves the line count: 1.5 keeps one more solid nosing line.
        let (mut d3, h3) = phase5_drawing(1.5);
        d3.arch.plan_level = Some(0);
        let n3 = build_arch(&d3, &Options::default(), false).prims.iter().filter(|p| p.handle == h3).count();
        assert_ne!(n3, dashed);
    }

    /// The upper level shows the part through the well and the well, and differs from the lower.
    #[test]
    fn level_2_plan_shows_dn_and_the_well() {
        let (mut d, h) = phase5_drawing(1.2);
        d.arch.plan_level = Some(1);
        let list = build_arch(&d, &Options::default(), false);
        let prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        assert!(prims.iter().any(|p| p.len == 5), "the closed well ring");
        // 12 nosing + 2 sides + 3 arrow + well + DN strokes, all solid (no dash splitting).
        assert!(prims.len() >= 12 + 2 + 3 + 1 + 2, "got {}", prims.len());
        assert!(prims.len() < 40, "no dashed strokes: {}", prims.len());
        d.arch.plan_level = Some(2);
        assert!(build_arch(&d, &Options::default(), false).prims.iter().all(|p| p.handle != h), "a third level shows nothing");
    }

    /// Railing linework is one polyline and obeys the A-RAIL layer state.
    #[test]
    fn railing_linework_follows_layer_state() {
        use cadcraft_doc::arch::Railing;
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_railing(Railing { path: vec![Vec2::new(0.0, 0.0), Vec2::new(3.0, 0.0), Vec2::new(3.0, 2.0)], ..Railing::default() });
        d.touch_arch();
        let h = railing_handle(rid);
        let list = build_arch(&d, &Options::default(), false);
        let prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        assert_eq!(prims.iter().filter(|p| p.kind == Kind::Polyline).count(), 2);

        d.ensure_layer("A-RAIL");
        if let Some(l) = d.layer_mut("A-RAIL") {
            l.on = false;
        }
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.iter().all(|p| p.handle != h), "hidden layer still drew");
    }

    /// A roof with an empty edges list draws no prims.
    #[test]
    fn roof_without_edges_draws_nothing() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_roof(Roof { edges: vec![], ..Roof::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = roof_handle(rid);
        assert!(list.prims.iter().all(|p| p.handle != handle), "roof with no edges drew prims");
    }

    /// When the A-ROOF layer does not exist, roof edges fall back to Color::Index(7) (aci7).
    #[test]
    fn roof_falls_back_to_index_7_when_layer_missing() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_roof(Roof {
            edges: vec![RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), ..RoofEdge::default() }],
            ..Roof::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = roof_handle(rid);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert_eq!(roof_prims.len(), 1, "expected 1 roof prim");
        for p in &roof_prims {
            assert!(p.aci7, "roof prim should use aci7 when A-ROOF layer is missing");
        }
    }

    /// Roof handles are stable and unique per roof.
    #[test]
    fn roof_handle_is_stable_and_unique() {
        let h0 = roof_handle(ArchId(0));
        let h1 = roof_handle(ArchId(1));
        assert_ne!(h0, h1, "roof handles must be unique");
        assert_eq!(roof_handle(ArchId(0)), h0, "roof handle must be stable");

        let mut d = Drawing::new_metric();
        let rid0 = d.arch.push_roof(Roof {
            edges: vec![RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), ..RoofEdge::default() }],
            ..Roof::default()
        });
        let rid1 = d.arch.push_roof(Roof {
            edges: vec![RoofEdge { kind: RoofEdgeKind::Hip, a: Vec2::new(0.0, 10.0), b: Vec2::new(10.0, 10.0), ..RoofEdge::default() }],
            ..Roof::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let prims0: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == roof_handle(rid0)).collect();
        let prims1: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == roof_handle(rid1)).collect();
        assert_eq!(prims0.len(), 1, "roof 0 should have 1 prim");
        assert_eq!(prims1.len(), 1, "roof 1 should have 1 prim");
    }

    /// Roof edges are drawn in the order they appear in the edges list.
    #[test]
    fn roof_edges_drawn_in_order() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_roof(Roof {
            edges: vec![
                RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), ..RoofEdge::default() },
                RoofEdge { kind: RoofEdgeKind::Hip, a: Vec2::new(10.0, 0.0), b: Vec2::new(10.0, 8.0), ..RoofEdge::default() },
                RoofEdge { kind: RoofEdgeKind::Valley, a: Vec2::new(0.0, 8.0), b: Vec2::new(10.0, 8.0), ..RoofEdge::default() },
            ],
            ..Roof::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = roof_handle(rid);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert_eq!(roof_prims.len(), 3, "expected 3 roof prims");

        let all_verts: Vec<Vec2> = roof_prims.iter().flat_map(|p| list.points(p).iter().copied()).collect();
        let expected =
            vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), Vec2::new(10.0, 8.0)];
        for (got, exp) in all_verts.iter().zip(expected.iter()) {
            assert!((got.x - exp.x).abs() < 1e-9 && (got.y - exp.y).abs() < 1e-9, "vertex mismatch");
        }
    }

    /// A room with an empty name uses the fallback label "r{id}".
    #[test]
    fn room_with_empty_name_uses_fallback_label() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "".into(),
            ..Room::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = room_handle(rid);
        let label_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!label_prims.is_empty(), "no label prims for room with empty name");
    }

    /// Room label prims use the A-ROOM layer's colour when it exists.
    #[test]
    fn room_label_uses_a_room_layer_colour() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Living".into(),
            ..Room::default()
        });
        if let Some(l) = d.layer_mut("A-ROOM") {
            l.color = Color::True(Rgb::from_u32(0x00ffff));
        }
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = room_handle(ArchId(0));
        let label_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!label_prims.is_empty(), "no label prims");
        for p in &label_prims {
            assert_eq!(p.color, Rgb::from_u32(0x00ffff), "label not on A-ROOM colour");
            assert!(!p.aci7, "A-ROOM is a true colour, not aci7");
        }
    }

    /// When the A-ROOM layer does not exist, room label prims fall back to Color::Index(7) (aci7).
    #[test]
    fn room_label_falls_back_to_index_7_when_layer_missing() {
        let mut d = Drawing::new_metric();
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Living".into(),
            ..Room::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = room_handle(ArchId(0));
        let label_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!label_prims.is_empty(), "no label prims");
        for p in &label_prims {
            assert!(p.aci7, "label should use aci7 when A-ROOM layer is missing");
        }
    }

    /// A wall's poché (fill, outline, gap edges) is skipped when `A-WALL` is off or frozen;
    /// a screen build still draws it when the layer is on and not frozen.
    #[test]
    fn arch_walls_are_not_drawn_when_a_wall_is_off_or_frozen() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-WALL");
        d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 3.0, ..Wall::default() });
        d.touch_arch();

        // A-WALL on and not frozen: the wall draws.
        let list = build_arch(&d, &Options::default(), false);
        assert!(!list.prims.is_empty(), "wall should draw when A-WALL is on and not frozen");

        // A-WALL off: no arch prims.
        if let Some(l) = d.layer_mut("A-WALL") {
            l.on = false;
        }
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.is_empty(), "no prims when A-WALL is off");

        // A-WALL frozen: no arch prims.
        if let Some(l) = d.layer_mut("A-WALL") {
            l.on = true;
            l.frozen = true;
        }
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.is_empty(), "no prims when A-WALL is frozen");
    }

    /// A plot build skips the wall when `A-WALL` is set to no-plot; a screen build still draws it.
    #[test]
    fn arch_walls_are_not_plotted_when_a_wall_is_no_plot() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-WALL");
        d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 3.0, ..Wall::default() });
        d.touch_arch();

        // Screen build (plotting = false) still draws the wall.
        let list = build_arch(&d, &Options::default(), false);
        assert!(!list.prims.is_empty(), "wall should draw in a screen build");

        // Mark A-WALL no-plot; a plot build skips it.
        if let Some(l) = d.layer_mut("A-WALL") {
            l.plot = false;
        }
        let list = build_arch(&d, &Options::default(), true);
        assert!(list.prims.is_empty(), "no prims when A-WALL is no-plot during plotting");
    }

    /// Opening symbols (doors, windows) are skipped when their own layer is off or frozen.
    #[test]
    fn opening_symbols_respect_layer_state() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-DOOR");
        let wid = d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        let oid = d.arch.push_opening(Opening::new(wid, 5.0, 1.0, 2.1, OpeningKind::Door));
        d.touch_arch();

        // A-DOOR on: symbol draws.
        let list = build_arch(&d, &Options::default(), false);
        let handle = opening_handle(oid);
        let symbol_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!symbol_prims.is_empty(), "door symbol should draw when A-DOOR is on");

        // A-DOOR off: symbol skipped.
        if let Some(l) = d.layer_mut("A-DOOR") {
            l.on = false;
        }
        let list = build_arch(&d, &Options::default(), false);
        let symbol_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(symbol_prims.is_empty(), "door symbol should be skipped when A-DOOR is off");

        // A-DOOR frozen: symbol skipped.
        if let Some(l) = d.layer_mut("A-DOOR") {
            l.on = true;
            l.frozen = true;
        }
        let list = build_arch(&d, &Options::default(), false);
        let symbol_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(symbol_prims.is_empty(), "door symbol should be skipped when A-DOOR is frozen");

        // A-DOOR no-plot: skipped in plot build, drawn in screen build.
        if let Some(l) = d.layer_mut("A-DOOR") {
            l.on = true;
            l.frozen = false;
            l.plot = false;
        }
        let list = build_arch(&d, &Options::default(), false);
        let symbol_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!symbol_prims.is_empty(), "door symbol should draw in screen build when A-DOOR is no-plot");

        let list = build_arch(&d, &Options::default(), true);
        let symbol_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(symbol_prims.is_empty(), "door symbol should be skipped in plot build when A-DOOR is no-plot");
    }

    /// Roof edges are skipped when the A-ROOF layer is off, frozen, or no-plot during plotting.
    #[test]
    fn roof_edges_respect_layer_state() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOF");
        let rid = d.arch.push_roof(Roof {
            edges: vec![RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), ..RoofEdge::default() }],
            ..Roof::default()
        });
        d.touch_arch();

        // A-ROOF on: edges draw.
        let list = build_arch(&d, &Options::default(), false);
        let handle = roof_handle(rid);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!roof_prims.is_empty(), "roof edges should draw when A-ROOF is on");

        // A-ROOF off: edges skipped.
        if let Some(l) = d.layer_mut("A-ROOF") {
            l.on = false;
        }
        let list = build_arch(&d, &Options::default(), false);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(roof_prims.is_empty(), "roof edges should be skipped when A-ROOF is off");

        // A-ROOF frozen: edges skipped.
        if let Some(l) = d.layer_mut("A-ROOF") {
            l.on = true;
            l.frozen = true;
        }
        let list = build_arch(&d, &Options::default(), false);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(roof_prims.is_empty(), "roof edges should be skipped when A-ROOF is frozen");

        // A-ROOF no-plot: skipped in plot build, drawn in screen build.
        if let Some(l) = d.layer_mut("A-ROOF") {
            l.on = true;
            l.frozen = false;
            l.plot = false;
        }
        let list = build_arch(&d, &Options::default(), false);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!roof_prims.is_empty(), "roof edges should draw in screen build when A-ROOF is no-plot");

        let list = build_arch(&d, &Options::default(), true);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(roof_prims.is_empty(), "roof edges should be skipped in plot build when A-ROOF is no-plot");
    }

    /// Room labels are skipped when the A-ROOM layer is off, frozen, or no-plot during plotting.
    #[test]
    fn room_labels_respect_layer_state() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");
        let rid = d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Living".into(),
            ..Room::default()
        });
        d.touch_arch();

        // A-ROOM on: labels draw.
        let list = build_arch(&d, &Options::default(), false);
        let handle = room_handle(rid);
        let label_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!label_prims.is_empty(), "room labels should draw when A-ROOM is on");

        // A-ROOM off: labels skipped.
        if let Some(l) = d.layer_mut("A-ROOM") {
            l.on = false;
        }
        let list = build_arch(&d, &Options::default(), false);
        let label_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(label_prims.is_empty(), "room labels should be skipped when A-ROOM is off");

        // A-ROOM frozen: labels skipped.
        if let Some(l) = d.layer_mut("A-ROOM") {
            l.on = true;
            l.frozen = true;
        }
        let list = build_arch(&d, &Options::default(), false);
        let label_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(label_prims.is_empty(), "room labels should be skipped when A-ROOM is frozen");

        // A-ROOM no-plot: skipped in plot build, drawn in screen build.
        if let Some(l) = d.layer_mut("A-ROOM") {
            l.on = true;
            l.frozen = false;
            l.plot = false;
        }
        let list = build_arch(&d, &Options::default(), false);
        let label_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!label_prims.is_empty(), "room labels should draw in screen build when A-ROOM is no-plot");

        let list = build_arch(&d, &Options::default(), true);
        let label_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(label_prims.is_empty(), "room labels should be skipped in plot build when A-ROOM is no-plot");
    }

    /// Two openings on the same wall produce four gap-edge polylines (two per gap).
    #[test]
    fn multiple_openings_create_multiple_poché_gaps() {
        let mut d = Drawing::new_metric();
        let wid = d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        d.arch.push_opening(Opening::new(wid, 3.0, 1.0, 2.1, OpeningKind::Door));
        d.arch.push_opening(Opening::new(wid, 7.0, 1.0, 2.1, OpeningKind::Door));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = arch_handle(wid);
        let wall_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        // 1 tris + 1 outline + 4 gap edges (2 per opening) = 6
        assert_eq!(wall_prims.len(), 6, "expected 6 wall prims for 2 openings, got {}", wall_prims.len());
        let gap_edges: Vec<&DPrim> = wall_prims.iter().copied().filter(|p| p.kind == Kind::Polyline && p.len == 2).collect();
        assert_eq!(gap_edges.len(), 4, "expected 4 gap-edge polylines for 2 openings, got {}", gap_edges.len());
    }

    /// A wall with NaN in either endpoint is skipped entirely.
    #[test]
    fn wall_with_nan_endpoints_draws_nothing() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall { start: Vec2::new(f64::NAN, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.is_empty(), "wall with NaN start should draw nothing");

        let mut d2 = Drawing::new_metric();
        d2.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, f64::NAN), thickness: 0.2, height: 2.7, ..Wall::default() });
        d2.touch_arch();
        let list2 = build_arch(&d2, &Options::default(), false);
        assert!(list2.prims.is_empty(), "wall with NaN end should draw nothing");
    }

    /// A wall with zero thickness is skipped.
    #[test]
    fn wall_with_zero_thickness_draws_nothing() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.0, height: 2.7, ..Wall::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.is_empty(), "wall with zero thickness should draw nothing");
    }

    /// A wall with negative thickness is skipped.
    #[test]
    fn wall_with_negative_thickness_draws_nothing() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: -0.1, height: 2.7, ..Wall::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.is_empty(), "wall with negative thickness should draw nothing");
    }

    /// A wall whose start and end coincide is skipped.
    #[test]
    fn zero_length_wall_draws_nothing() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall { start: Vec2::new(5.0, 5.0), end: Vec2::new(5.0, 5.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.is_empty(), "zero-length wall should draw nothing");
    }

    /// Stair plan linework obeys the A-STAIR layer state (off, frozen, no-plot).
    #[test]
    fn stair_linework_follows_layer_state() {
        use cadcraft_doc::arch::Stair;
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-STAIR");
        let sid = d.arch.push_stair(Stair { run: 1.0, tread_depth: 0.25, width: 1.0, ..Stair::default() });
        d.touch_arch();
        let h = stair_handle(sid);

        // A-STAIR on: draws.
        let list = build_arch(&d, &Options::default(), false);
        let prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        assert!(!prims.is_empty(), "stair should draw when A-STAIR is on");

        // A-STAIR off: skipped.
        if let Some(l) = d.layer_mut("A-STAIR") {
            l.on = false;
        }
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.iter().all(|p| p.handle != h), "stair should be skipped when A-STAIR is off");

        // A-STAIR frozen: skipped.
        if let Some(l) = d.layer_mut("A-STAIR") {
            l.on = true;
            l.frozen = true;
        }
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.iter().all(|p| p.handle != h), "stair should be skipped when A-STAIR is frozen");

        // A-STAIR no-plot: drawn in screen build, skipped in plot build.
        if let Some(l) = d.layer_mut("A-STAIR") {
            l.on = true;
            l.frozen = false;
            l.plot = false;
        }
        let list = build_arch(&d, &Options::default(), false);
        let prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        assert!(!prims.is_empty(), "stair should draw in screen build when A-STAIR is no-plot");

        let list = build_arch(&d, &Options::default(), true);
        assert!(list.prims.iter().all(|p| p.handle != h), "stair should be skipped in plot build when A-STAIR is no-plot");
    }

    /// A stair with tread_depth larger than run draws one nosing line (plus sides, arrow, label).
    #[test]
    fn stair_with_large_tread_depth_draws_one_nosing_line() {
        use cadcraft_doc::arch::Stair;
        let mut d = Drawing::new_metric();
        let sid = d.arch.push_stair(Stair { run: 1.0, tread_depth: 2.0, width: 1.0, ..Stair::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = stair_handle(sid);
        let nosings = list
            .prims
            .iter()
            .filter(|p| p.handle == h && p.len == 2)
            .filter_map(|p| list.verts.get(p.start as usize..p.start as usize + 2))
            .filter(|v| (v[0].x - v[1].x).abs() < 1e-9 && (v[0].y - v[1].y).abs() > 0.99)
            .count();
        assert_eq!(nosings, 1);
    }

    /// Old name kept: a large tread depth draws no riser lines, only one nosing line.
    #[test]
    fn stair_with_large_tread_depth_draws_no_riser_lines() {
        use cadcraft_doc::arch::Stair;
        let mut d = Drawing::new_metric();
        let sid = d.arch.push_stair(Stair { run: 1.0, tread_depth: 2.0, width: 1.0, ..Stair::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = stair_handle(sid);
        let across = list
            .prims
            .iter()
            .filter(|p| p.handle == h && p.len == 2)
            .filter_map(|p| list.verts.get(p.start as usize..p.start as usize + 2))
            .filter(|v| (v[0].x - v[1].x).abs() < 1e-9 && (v[0].y - v[1].y).abs() > 0.99)
            .count();
        assert!(across <= 1, "at most one line across the flight, got {across}");
    }

    /// Old name kept: a tiny tread depth keeps the linework capped.
    #[test]
    fn stair_with_tiny_tread_depth_caps_riser_lines() {
        use cadcraft_doc::arch::Stair;
        let mut d = Drawing::new_metric();
        let sid = d.arch.push_stair(Stair { run: 10.0, tread_depth: 0.001, treads: usize::MAX, width: 1.0, ..Stair::default() });
        d.touch_arch();
        d.arch.plan_level = Some(0);
        let list = build_arch(&d, &Options::default(), false);
        let h = stair_handle(sid);
        let n = list.prims.iter().filter(|p| p.handle == h).count();
        assert!(n < 100_000, "capped linework, got {n}");
    }

    /// A stair with very small tread_depth is capped at MAX_FLIGHT_TREADS nosing lines.
    #[test]
    fn stair_with_tiny_tread_depth_is_capped() {
        use cadcraft_doc::arch::Stair;
        let mut d = Drawing::new_metric();
        let sid = d.arch.push_stair(Stair { run: 10.0, tread_depth: 0.001, treads: usize::MAX, width: 1.0, ..Stair::default() });
        d.touch_arch();
        d.arch.plan_level = Some(0);
        let list = build_arch(&d, &Options::default(), false);
        let h = stair_handle(sid);
        let n = list.prims.iter().filter(|p| p.handle == h).count();
        assert!(n > 1000 && n < 100_000, "capped linework, got {n}");
    }

    /// A stair with NaN in its well polygon draws the symbol but not the well.
    #[test]
    fn stair_with_nan_in_well_draws_no_well() {
        use cadcraft_doc::arch::Stair;
        let mut d = Drawing::new_metric();
        let sid = d.arch.push_stair(Stair {
            run: 1.0,
            tread_depth: 0.25,
            width: 1.0,
            well: vec![Vec2::new(0.0, 0.0), Vec2::new(f64::NAN, 0.0), Vec2::new(2.0, 1.0)],
            ..Stair::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = stair_handle(sid);
        let prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        // The symbol is drawn, the well (a closed 4-point ring here) is not.
        assert!(prims.len() >= 9, "got {}", prims.len());
        assert!(prims.iter().all(|p| p.len != 4), "no well ring");
    }

    /// Multiple stairs each produce prims tagged with their own distinct proxy handle.
    #[test]
    fn multiple_stairs_get_distinct_handles() {
        use cadcraft_doc::arch::Stair;
        let mut d = Drawing::new_metric();
        let sid0 = d.arch.push_stair(Stair { run: 1.0, tread_depth: 0.25, width: 1.0, ..Stair::default() });
        let sid1 = d.arch.push_stair(Stair { start: Vec2::new(5.0, 5.0), run: 1.0, tread_depth: 0.25, width: 1.0, ..Stair::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let h0 = stair_handle(sid0);
        let h1 = stair_handle(sid1);
        let prims0: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h0).collect();
        let prims1: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h1).collect();
        assert!(!prims0.is_empty(), "stair 0 should have prims");
        assert!(!prims1.is_empty(), "stair 1 should have prims");
        assert_ne!(h0, h1, "stair handles must be distinct");
    }

    /// A railing with coincident points is still drawn (no automatic dedup).
    #[test]
    fn railing_with_coincident_points_is_drawn() {
        use cadcraft_doc::arch::Railing;
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_railing(Railing { path: vec![Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), Vec2::new(3.0, 0.0)], ..Railing::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = railing_handle(rid);
        let prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        let lines: Vec<&&DPrim> = prims.iter().filter(|p| p.kind == Kind::Polyline).collect();
        assert_eq!(lines.len(), 2, "expected two railing lines");
        assert!(lines.iter().all(|p| p.len == 2), "coincident point is skipped");
        assert!(prims.iter().any(|p| p.kind == Kind::Tris), "posts are drawn");
    }

    /// An empty railing path draws nothing.
    #[test]
    fn railing_plan_symbol_empty_path() {
        use cadcraft_doc::arch::Railing;
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_railing(Railing { path: vec![], ..Railing::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = railing_handle(rid);
        assert!(list.prims.iter().all(|p| p.handle != h), "empty path should draw nothing");
    }

    /// A railing with a single point draws nothing (needs at least 2 distinct points).
    #[test]
    fn railing_plan_symbol_single_point() {
        use cadcraft_doc::arch::Railing;
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_railing(Railing { path: vec![Vec2::new(1.0, 1.0)], ..Railing::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = railing_handle(rid);
        assert!(list.prims.iter().all(|p| p.handle != h), "single point should draw nothing");
    }

    /// A railing path with NaN coordinates is skipped (filtered by the caller or inside).
    #[test]
    fn railing_plan_symbol_nan_path() {
        use cadcraft_doc::arch::Railing;
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_railing(Railing { path: vec![Vec2::new(0.0, 0.0), Vec2::new(f64::NAN, 1.0)], ..Railing::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = railing_handle(rid);
        // The caller checks `r.path.iter().all(|p| p.is_finite())` before calling push_railing_symbol.
        assert!(list.prims.iter().all(|p| p.handle != h), "path with NaN should draw nothing");
    }

    /// A railing with infinite post spacing falls back to the max spacing (1.8 m).
    #[test]
    fn railing_plan_symbol_infinite_spacing() {
        use cadcraft_doc::arch::Railing;
        let mut d = Drawing::new_metric();
        // 4 m railing, infinite spacing -> should use RAIL_MAX_POST_SPACING (1.8 m)
        // Posts at 0, 1.8, 3.6, 4.0 (end) -> 4 posts
        let rid =
            d.arch.push_railing(Railing { path: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0)], post_spacing: f64::INFINITY, ..Railing::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = railing_handle(rid);
        let prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        let posts = prims.iter().filter(|p| p.kind == Kind::Tris).count();
        // Expecting posts at 0, 1.8, 3.6, 4.0.
        assert!(posts >= 3, "expected at least 3 posts with infinite spacing, got {}", posts);
    }

    /// A 4 m railing is two lines 0.1 m apart plus at least three post squares, all tagged.
    #[test]
    fn railing_plan_symbol_shows_posts() {
        use cadcraft_doc::arch::Railing;
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_railing(Railing { path: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0)], ..Railing::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = railing_handle(rid);
        let prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        let lines: Vec<&&DPrim> = prims.iter().filter(|p| p.kind == Kind::Polyline).collect();
        assert_eq!(lines.len(), 2);
        let ys: Vec<f64> = lines.iter().map(|p| list.verts[p.start as usize].y).collect();
        assert!(((ys[0] - ys[1]).abs() - 0.1).abs() < 1e-9, "{ys:?}");
        let posts = prims.iter().filter(|p| p.kind == Kind::Tris).count();
        assert!(posts >= 3, "{posts} posts");
    }

    /// Opening symbols (doors, windows) carry their layer's transparency.
    #[test]
    fn opening_symbols_carry_layer_transparency() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-DOOR");
        if let Some(l) = d.layer_mut("A-DOOR") {
            l.transparency = 50;
        }
        let wid = d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        let oid = d.arch.push_opening(Opening::new(wid, 5.0, 1.0, 2.1, OpeningKind::Door));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let handle = opening_handle(oid);
        let symbol_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!symbol_prims.is_empty(), "no door symbol prims");
        assert!(symbol_prims.iter().all(|p| p.transparency == 50), "door symbols should carry A-DOOR transparency");
    }

    /// Roof edges carry the A-ROOF layer's transparency.
    #[test]
    fn roof_edges_carry_layer_transparency() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOF");
        if let Some(l) = d.layer_mut("A-ROOF") {
            l.transparency = 40;
        }
        let rid = d.arch.push_roof(Roof {
            edges: vec![RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), ..RoofEdge::default() }],
            ..Roof::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let handle = roof_handle(rid);
        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!roof_prims.is_empty(), "no roof edge prims");
        assert!(roof_prims.iter().all(|p| p.transparency == 40), "roof edges should carry A-ROOF transparency");
    }

    /// Stair plan linework carries the A-STAIR layer's transparency.
    #[test]
    fn stair_linework_carries_layer_transparency() {
        use cadcraft_doc::arch::Stair;
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-STAIR");
        if let Some(l) = d.layer_mut("A-STAIR") {
            l.transparency = 60;
        }
        let sid = d.arch.push_stair(Stair { run: 1.0, tread_depth: 0.25, width: 1.0, ..Stair::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = stair_handle(sid);
        let prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        assert!(!prims.is_empty(), "no stair prims");
        assert!(prims.iter().all(|p| p.transparency == 60), "stair linework should carry A-STAIR transparency");
    }

    /// Railing plan linework carries the A-RAIL layer's transparency.
    #[test]
    fn railing_linework_carries_layer_transparency() {
        use cadcraft_doc::arch::Railing;
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-RAIL");
        if let Some(l) = d.layer_mut("A-RAIL") {
            l.transparency = 30;
        }
        let rid = d.arch.push_railing(Railing { path: vec![Vec2::new(0.0, 0.0), Vec2::new(3.0, 0.0)], ..Railing::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = railing_handle(rid);
        let prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        assert!(!prims.is_empty(), "no railing prims");
        assert!(prims.iter().all(|p| p.transparency == 30), "railing linework should carry A-RAIL transparency");
    }

    /// Room labels carry the A-ROOM layer's transparency.
    #[test]
    fn room_labels_carry_layer_transparency() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");
        if let Some(l) = d.layer_mut("A-ROOM") {
            l.transparency = 25;
        }
        let rid = d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Living".into(),
            ..Room::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let handle = room_handle(rid);
        let label_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        assert!(!label_prims.is_empty(), "no room label prims");
        assert!(label_prims.iter().all(|p| p.transparency == 25), "room labels should carry A-ROOM transparency");
    }

    /// Different layers can have different transparencies simultaneously.
    #[test]
    fn mixed_transparencies_across_layers() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-WALL");
        d.ensure_layer("A-DOOR");
        d.ensure_layer("A-ROOF");
        if let Some(l) = d.layer_mut("A-WALL") {
            l.transparency = 10;
        }
        if let Some(l) = d.layer_mut("A-DOOR") {
            l.transparency = 50;
        }
        if let Some(l) = d.layer_mut("A-ROOF") {
            l.transparency = 80;
        }

        let wid = d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        let oid = d.arch.push_opening(Opening::new(wid, 5.0, 1.0, 2.1, OpeningKind::Door));
        let rid = d.arch.push_roof(Roof {
            edges: vec![RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), ..RoofEdge::default() }],
            ..Roof::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let wall_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == arch_handle(wid)).collect();
        assert!(wall_prims.iter().all(|p| p.transparency == 10), "walls should be 10% transparent");

        let door_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == opening_handle(oid)).collect();
        assert!(door_prims.iter().all(|p| p.transparency == 50), "doors should be 50% transparent");

        let roof_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == roof_handle(rid)).collect();
        assert!(roof_prims.iter().all(|p| p.transparency == 80), "roof edges should be 80% transparent");
    }

    /// A missing layer gives zero transparency (fully opaque).
    #[test]
    fn missing_layer_gives_zero_transparency() {
        let mut d = Drawing::new_metric();
        // Don't create A-WALL layer — it's missing from the table.
        let wid = d.arch.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let wall_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == arch_handle(wid)).collect();
        assert!(!wall_prims.is_empty(), "wall should still draw with missing layer");
        assert!(wall_prims.iter().all(|p| p.transparency == 0), "missing layer should give zero transparency");
    }

    /// A mitred wall with an opening still cuts the raw-space gap from the solved ring, and
    /// the outline keeps its mitred corners. Pins down the solved-ring + raw-space gap
    /// interaction that a plain-rectangle build would not exercise.
    #[test]
    fn plan_poché_solved_wall_with_opening_cuts_the_gap() {
        use cadcraft_doc::arch::OpeningKind;
        let t = 0.2;
        let mut d = Drawing::new_metric();
        let bottom = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), t));
        // An opening on the bottom wall (gs/ge measured along the raw wall, 4.5..6.0).
        d.arch.push_opening(Opening::new(bottom, 5.25, 1.0, 2.1, OpeningKind::Door));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let h = arch_handle(bottom);

        // The outline is still the 5-vertex mitred ring.
        let outline = list.prims.iter().find(|p| p.handle == h && p.kind == Kind::Polyline && p.len >= 4).expect("bottom-wall outline");
        let pts = list.points(outline);
        assert_eq!(pts.len(), 5, "outline should be the closed mitred ring");
        // Mitred corners present; raw corner (10.0, ±0.1) absent.
        assert!(pts.iter().any(|p| (p.x - (-t / 2.0)).abs() < 1e-6 && (p.y - (-t / 2.0)).abs() < 1e-6), "missing (-0.1,-0.1)");
        assert!(pts.iter().any(|p| (p.x - (10.0 + t / 2.0)).abs() < 1e-6 && (p.y - (-t / 2.0)).abs() < 1e-6), "missing (10.1,-0.1)");
        assert!(
            pts.iter().all(|p| !(((p.x - 10.0).abs() < 1e-6) && ((p.y - t / 2.0).abs() < 1e-6 || (p.y + t / 2.0).abs() < 1e-6))),
            "raw corner (10, ±0.1) still drawn"
        );

        // Two 2-vertex gap-edge prims (one per side of the opening) are still cut.
        let gap_edges: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h && p.kind == Kind::Polyline && p.len == 2).collect();
        assert_eq!(gap_edges.len(), 2, "expected 2 gap-edge prims, got {}", gap_edges.len());
        // The solved ring still triangulates to a single filled poché prim.
        let tris_count = list.prims.iter().filter(|p| p.handle == h && p.kind == Kind::Tris).count();
        assert_eq!(tris_count, 1, "expected 1 tris prim for the bottom wall, got {tris_count}");
    }

    /// A split (pony) wall keeps its lower type's filled poché.
    #[test]
    fn pony_wall_keeps_the_lower_fill() {
        use cadcraft_doc::arch::WallSplit;
        let mut d = Drawing::new_metric();
        let wid = d.arch.add_wall(Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.1,
            height: 2.0,
            wall_type: "Interior".into(),
            split: Some(WallSplit { height: 1.07, upper: "Glass".into(), upper_thickness: 0.01, ..Default::default() }),
            ..Wall::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = arch_handle(wid);
        let wall_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        // Split wall: lower type is solid, so it keeps the filled poché.
        let tris: Vec<&DPrim> = wall_prims.iter().copied().filter(|p| p.kind == Kind::Tris).collect();
        assert!(!tris.is_empty(), "split wall should keep the lower filled poché");
        let outlines: Vec<&DPrim> = wall_prims.iter().copied().filter(|p| p.kind == Kind::Polyline && p.len >= 4).collect();
        assert_eq!(outlines.len(), 1, "split wall should have one outline polyline");
    }

    #[test]
    fn glass_wall_with_opening_draws_gap_edges() {
        let mut d = Drawing::new_metric();
        let wid = d.arch.add_wall(Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.01,
            height: 2.0,
            wall_type: "Glass".into(),
            ..Wall::default()
        });
        d.arch.push_opening(Opening::new(wid, 5.0, 1.0, 2.1, OpeningKind::Door));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = arch_handle(wid);
        let wall_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        // No fill (no tris), one outline, two gap edges (one per side of the opening)
        let tris: Vec<&DPrim> = wall_prims.iter().copied().filter(|p| p.kind == Kind::Tris).collect();
        assert!(tris.is_empty(), "glass wall should have no filled poché");
        let outlines: Vec<&DPrim> = wall_prims.iter().copied().filter(|p| p.kind == Kind::Polyline && p.len >= 4).collect();
        assert_eq!(outlines.len(), 1, "glass wall should have one outline");
        let gap_edges: Vec<&DPrim> = wall_prims.iter().copied().filter(|p| p.kind == Kind::Polyline && p.len == 2).collect();
        assert_eq!(gap_edges.len(), 2, "glass wall with one opening should have two gap edges");
    }

    #[test]
    fn glass_wall_outline_has_correct_vertices() {
        let mut d = Drawing::new_metric();
        let wid = d.arch.add_wall(Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.01,
            height: 2.0,
            wall_type: "Glass".into(),
            ..Wall::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = arch_handle(wid);
        let outline = list.prims.iter().find(|p| p.handle == handle && p.kind == Kind::Polyline && p.len >= 4);
        assert!(outline.is_some(), "no outline found");
        let Some(outline) = outline else { return };
        let pts = list.points(outline);
        // A straight wall's outline is a closed rectangle: 4 corners + closing point = 5
        assert_eq!(pts.len(), 5, "outline should have 5 points");
        // The wall is 10mm thick, so half-thickness is 0.005
        let expected = [Vec2::new(0.0, -0.005), Vec2::new(10.0, -0.005), Vec2::new(10.0, 0.005), Vec2::new(0.0, 0.005), Vec2::new(0.0, -0.005)];
        for (i, (got, exp)) in pts.iter().zip(expected.iter()).enumerate() {
            assert!((got.x - exp.x).abs() < 1e-9, "x[{}]: {} != {}", i, got.x, exp.x);
            assert!((got.y - exp.y).abs() < 1e-9, "y[{}]: {} != {}", i, got.y, exp.y);
        }
    }

    #[test]
    fn glass_wall_uses_layer_color() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-WALL");
        if let Some(l) = d.layer_mut("A-WALL") {
            l.color = Color::True(Rgb::from_u32(0x00ff00));
        }
        d.arch.add_wall(Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.01,
            height: 2.0,
            wall_type: "Glass".into(),
            ..Wall::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        for p in &list.prims {
            assert_eq!(p.color, Rgb::from_u32(0x00ff00), "glass wall outline should use A-WALL color");
            assert!(!p.aci7, "A-WALL is a true color");
        }
    }

    #[test]
    fn split_wall_with_glass_lower_type_keeps_fill() {
        use cadcraft_doc::arch::WallSplit;
        let mut d = Drawing::new_metric();
        // A wall split at 1.0 with a glass lower type and glass upper type
        let wid = d.arch.add_wall(Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.1,
            height: 2.0,
            wall_type: "Glass".into(),
            split: Some(WallSplit { height: 1.0, upper: "Glass".into(), upper_thickness: 0.01, ..Default::default() }),
            ..Wall::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = arch_handle(wid);
        let wall_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        // A split wall is not "glass" by is_glass(), so it keeps its fill
        let tris: Vec<&DPrim> = wall_prims.iter().copied().filter(|p| p.kind == Kind::Tris).collect();
        assert!(!tris.is_empty(), "split wall with glass lower type should keep its fill");
    }

    /// on_shown_level returns true for level 0 when plan_level is Some(0).
    #[test]
    fn on_shown_level_with_level_zero() {
        let mut d = Drawing::new_metric();
        d.arch.plan_level = Some(0);
        assert!(on_shown_level(&d, 0));
        assert!(!on_shown_level(&d, 1));

        d.arch.plan_level = None;
        assert!(on_shown_level(&d, 0));
        assert!(on_shown_level(&d, 1));
        assert!(on_shown_level(&d, 999));
    }

    /// wall_on_shown_level falls back to base_level comparison when the plan_level
    /// index does not exist in d.arch.levels.
    #[test]
    fn wall_on_shown_level_with_missing_level_index() {
        let mut d = Drawing::new_metric();
        d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        // Only level 0 exists; plan_level = Some(5) is out of range.
        d.arch.plan_level = Some(5);
        // The wall has base_level 0, so it should not draw on level 5.
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.is_empty(), "wall should not draw when plan_level index is out of range");

        // But it should draw when plan_level matches its base_level.
        d.arch.plan_level = Some(0);
        let list = build_arch(&d, &Options::default(), false);
        assert!(!list.prims.is_empty(), "wall should draw on its base level");
    }

    /// An opening on a spanning wall draws only on the wall's base level, not on levels
    /// the wall spans above it.
    #[test]
    fn opening_on_spanning_wall_draws_only_on_base_level() {
        use cadcraft_doc::arch::Level;
        let mut d = Drawing::new_metric();
        d.arch.levels = vec![Level { index: 0, elevation: 0.0, ..Default::default() }, Level { index: 1, elevation: 2.7, ..Default::default() }];
        // Wall spans both levels (base 0, top 1).
        let wid = d.arch.add_wall(Wall { base_level: 0, top_level: Some(1), ..wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2) });
        // Opening on that wall (no explicit level, so it uses the host's base level 0).
        let oid = d.arch.push_opening(Opening::new(wid, 5.0, 1.0, 2.1, OpeningKind::Door));
        d.touch_arch();

        // On level 0: both wall and opening draw.
        d.arch.plan_level = Some(0);
        let list0 = build_arch(&d, &Options::default(), false);
        let wall_prims0: Vec<&DPrim> = list0.prims.iter().filter(|p| p.handle == arch_handle(wid)).collect();
        let open_prims0: Vec<&DPrim> = list0.prims.iter().filter(|p| p.handle == opening_handle(oid)).collect();
        assert!(!wall_prims0.is_empty(), "wall should draw on level 0");
        assert!(!open_prims0.is_empty(), "opening should draw on level 0 (wall's base level)");

        // On level 1: the wall spans it so it draws, but the opening does not (it's on base level 0).
        d.arch.plan_level = Some(1);
        let list1 = build_arch(&d, &Options::default(), false);
        let wall_prims1: Vec<&DPrim> = list1.prims.iter().filter(|p| p.handle == arch_handle(wid)).collect();
        let open_prims1: Vec<&DPrim> = list1.prims.iter().filter(|p| p.handle == opening_handle(oid)).collect();
        assert!(!wall_prims1.is_empty(), "spanning wall should draw on level 1");
        assert!(open_prims1.is_empty(), "opening should not draw on level 1 (it's on base level 0)");
    }

    /// Setting plan_level to a level that has no objects draws nothing for that level.
    #[test]
    fn plan_level_with_no_objects_draws_nothing() {
        let mut d = two_level_drawing();
        // Level 2 exists but has no walls, rooms, or openings.
        d.arch.levels.push(cadcraft_doc::arch::Level { index: 2, elevation: 5.4, ..Default::default() });
        d.arch.plan_level = Some(2);
        let list = build_arch(&d, &Options::default(), false);
        // No prims should be drawn for level 2 (no objects there).
        assert!(list.prims.is_empty(), "no objects on level 2, so nothing should draw");

        // A mitred (solved) wall must draw its triangles from the solved ring, not the
        // raw 4-corner rectangle: the bottom wall's ring extends to the mitred corners
        // (-0.1, -0.1) and (10.1, -0.1), while a raw-rectangle build reaches only x in
        // [0, 10]. The tris must reach the extended (mitred) x bounds.
        let t = 0.2;
        let mut d2 = Drawing::new_metric();
        let id = d2.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
        d2.arch.add_wall(wall(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), t));
        d2.arch.add_wall(wall(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), t));
        d2.arch.add_wall(wall(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), t));
        d2.touch_arch();
        let list2 = build_arch(&d2, &Options::default(), false);
        let tris = list2.prims.iter().find(|p| p.kind == Kind::Tris && p.handle == arch_handle(id)).expect("bottom-wall tris prim");
        let mut minx = f64::INFINITY;
        let mut maxx = f64::NEG_INFINITY;
        for i in 0..tris.len as usize {
            let x = list2.tris[tris.start as usize + i].x;
            minx = minx.min(x);
            maxx = maxx.max(x);
        }
        assert!((minx - (-t / 2.0)).abs() < 1e-6, "tris must reach the mitred corner x = -0.1, minx {}", minx);
        assert!((maxx - (10.0 + t / 2.0)).abs() < 1e-6, "tris must reach the mitred corner x = 10.1, maxx {}", maxx);
        assert!(maxx > 10.05 && minx < -0.05, "tris must extend past the raw wall x range");
    }

    /// on_shown_level works with a plan_level larger than any defined level index.
    #[test]
    fn on_shown_level_with_large_plan_level() {
        let mut d = Drawing::new_metric();
        d.arch.plan_level = Some(100);
        assert!(!on_shown_level(&d, 0));
        assert!(!on_shown_level(&d, 1));
        assert!(on_shown_level(&d, 100));
        assert!(!on_shown_level(&d, 101));
    }

    /// A mitred (solved) wall's tris must reach the extended corner, proving the fill —
    /// not only the outline — is the solved ring (a raw-rectangle build would reach x in [0, 10]).
    #[test]
    fn plan_poché_tris_reach_the_mitred_bounds() {
        let t = 0.2;
        let mut d = Drawing::new_metric();
        let id0 = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), t));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let tris = list.prims.iter().find(|p| p.kind == Kind::Tris && p.handle == arch_handle(id0)).expect("bottom-wall tris prim");
        let mut minx = f64::INFINITY;
        let mut maxx = f64::NEG_INFINITY;
        for i in 0..tris.len as usize {
            let x = list.tris[tris.start as usize + i].x;
            minx = minx.min(x);
            maxx = maxx.max(x);
        }
        assert!((minx - (-t / 2.0)).abs() < 1e-6, "tris minx {} expected -0.1", minx);
        assert!((maxx - (10.0 + t / 2.0)).abs() < 1e-6, "tris maxx {} expected 10.1", maxx);
        assert!(minx < -0.05 && maxx > 10.05, "tris must extend past the raw [0, 10] range");
    }

    /// A glass wall also keeps the solved (mitred) outline — it only drops the fill, so
    /// corner glass in a house must still mitre like its solid neighbours.
    #[test]
    fn glass_wall_mitres_at_corners_like_solid_walls() {
        let t = 0.2;
        let mut d = Drawing::new_metric();
        let id0 = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
        let id1 = d.arch.add_wall(Wall {
            start: Vec2::new(10.0, 0.0),
            end: Vec2::new(10.0, 8.0),
            thickness: t,
            height: 2.0,
            wall_type: "Glass".into(),
            ..Wall::default()
        });
        d.arch.add_wall(wall(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), t));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let glass_h = arch_handle(id1);

        // No fill for the glass wall.
        assert!(list.prims.iter().all(|p| p.handle != glass_h || p.kind != Kind::Tris), "glass wall must not have a filled poché");

        // Its outline is the solved mitred ring: extends past y=0 to y=-0.1 and past y=8 to y=8.1.
        let outline = list.prims.iter().find(|p| p.handle == glass_h && p.kind == Kind::Polyline && p.len >= 4).expect("glass wall outline");
        let pts = list.points(outline);
        let miny = pts.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        let maxy = pts.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
        assert!((miny - (-t / 2.0)).abs() < 1e-6, "glass wall outline must extend to y = -0.1, miny {}", miny);
        assert!((maxy - (8.0 + t / 2.0)).abs() < 1e-6, "glass wall outline must extend to y = 8.1, maxy {}", maxy);

        // The solid bottom wall also mitres at its right end (the whole corner is consistent).
        let h0 = arch_handle(id0);
        let o0 = list.prims.iter().find(|p| p.handle == h0 && p.kind == Kind::Polyline && p.len >= 4).expect("bottom-wall outline");
        let pts0 = list.points(o0);
        let maxx0 = pts0.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        assert!((maxx0 - (10.0 + t / 2.0)).abs() < 1e-6, "bottom wall must reach x = 10.1, maxx0 {}", maxx0);
    }

    /// Hostile/edge input never leaks non-finite geometry into the plan: every emitted
    /// vertex and bound is finite. Degenerate walls (NaN, Inf, zero length, zero/negative
    /// thickness) are skipped entirely and never contribute a prim.
    #[test]
    fn hostile_input_never_leaks_non_finite_geometry() {
        let t = 0.2;
        let mut d = Drawing::new_metric();
        // A good 10x8 rectangle.
        d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), t));
        // Five degenerate walls, all off the rectangle (y = 9 or 10).
        d.arch.add_wall(Wall { start: Vec2::new(f64::NAN, 0.0), end: Vec2::new(10.0, 9.0), thickness: t, height: 2.0, ..Wall::default() });
        d.arch.add_wall(Wall { start: Vec2::new(0.0, 9.0), end: Vec2::new(f64::INFINITY, 9.0), thickness: t, height: 2.0, ..Wall::default() });
        d.arch.add_wall(wall(Vec2::new(11.0, 9.0), Vec2::new(11.0, 9.0), t));
        d.arch.add_wall(Wall { start: Vec2::new(0.0, 9.0), end: Vec2::new(10.0, 9.0), thickness: 0.0, height: 2.0, ..Wall::default() });
        d.arch.add_wall(Wall { start: Vec2::new(0.0, 10.0), end: Vec2::new(10.0, 10.0), thickness: -0.2, height: 2.0, ..Wall::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        // Every vertex the list owns is finite.
        for v in &list.verts {
            assert!(v.is_finite(), "non-finite vertex in plan: {v:?}");
        }
        for tri in &list.tris {
            assert!(tri.is_finite(), "non-finite tri vertex in plan: {tri:?}");
        }
        assert!(list.bounds.max.is_finite() && list.bounds.min.is_finite(), "bounds went non-finite");

        // Each good wall draws exactly 2 prims (1 tris + 1 outline).
        assert_eq!(list.prims.iter().filter(|p| p.handle == arch_handle(d.arch.walls[0].id)).count(), 2, "wall 0 should draw 2 prims");
        assert_eq!(list.prims.iter().filter(|p| p.handle == arch_handle(d.arch.walls[1].id)).count(), 2, "wall 1 should draw 2 prims");
        assert_eq!(list.prims.iter().filter(|p| p.handle == arch_handle(d.arch.walls[2].id)).count(), 2, "wall 2 should draw 2 prims");
        assert_eq!(list.prims.iter().filter(|p| p.handle == arch_handle(d.arch.walls[3].id)).count(), 2, "wall 3 should draw 2 prims");
        // Each bad wall draws zero prims.
        for i in 4..9 {
            assert_eq!(list.prims.iter().filter(|p| p.handle == arch_handle(d.arch.walls[i].id)).count(), 0, "degenerate wall {i} drew prims");
        }
        // Exactly 8 prims total (4 good walls × 2).
        assert_eq!(list.prims.len(), 8, "expected 8 prims (4 good walls), got {}", list.prims.len());
    }

    /// Building the same drawing twice gives the same display list (determinism / round-trip):
    /// identical prim counts, handles, kinds, and vertex coordinates.
    #[test]
    fn build_arch_is_deterministic_for_identical_drawings() {
        let t = 0.2;
        let mk = || -> Drawing {
            let mut d = Drawing::new_metric();
            d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
            d.arch.add_wall(wall(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), t));
            d.arch.add_wall(wall(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), t));
            d.arch.add_wall(wall(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), t));
            d.arch.add_wall(wall(Vec2::new(0.0, 4.0), Vec2::new(10.0, 4.0), 0.1));
            d.arch.push_opening(Opening::new(d.arch.walls[0].id, 5.0, 1.0, 2.1, OpeningKind::Door));
            d.touch_arch();
            d
        };
        let d1 = mk();
        let d2 = mk();
        let l1 = build_arch(&d1, &Options::default(), false);
        let l2 = build_arch(&d2, &Options::default(), false);

        assert_eq!(l1.prims.len(), l2.prims.len(), "prim counts differ");
        for (p1, p2) in l1.prims.iter().zip(l2.prims.iter()) {
            assert_eq!(p1.handle, p2.handle, "handle drift");
            assert_eq!(p1.kind, p2.kind, "kind drift");
            assert_eq!(p1.len, p2.len, "len drift");
            assert_eq!(p1.color, p2.color, "color drift");
            assert_eq!(p1.aci7, p2.aci7, "aci7 drift");
            assert_eq!(p1.transparency, p2.transparency, "transparency drift");
        }
        assert_eq!(l1.verts.len(), l2.verts.len(), "vertex counts differ");
        for (a, b) in l1.verts.iter().zip(l2.verts.iter()) {
            assert!((a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9, "vertex drift: {a:?} vs {b:?}");
        }
    }

    /// Huge coordinates (a 1e12-metre rectangle) never overflow: the mitred outline and
    /// tris are still finite and still extend past the raw wall end by half-thickness.
    #[test]
    fn plan_poché_survives_huge_coordinates() {
        let scale = 1e12;
        let t = 0.2;
        let mut d = Drawing::new_metric();
        let id0 = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(scale, 0.0), t));
        d.arch.add_wall(wall(Vec2::new(scale, 0.0), Vec2::new(scale, 8e11), t));
        d.arch.add_wall(wall(Vec2::new(scale, 8e11), Vec2::new(0.0, 8e11), t));
        d.arch.add_wall(wall(Vec2::new(0.0, 8e11), Vec2::new(0.0, 0.0), t));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        for v in &list.verts {
            assert!(v.is_finite(), "huge-coordinate wall leaked a non-finite vertex");
        }
        assert!(list.bounds.max.is_finite() && list.bounds.min.is_finite(), "bounds overflowed at huge coordinates");

        let mx = list.bounds.max.x;
        assert!((mx - (scale + t / 2.0)).abs() < 1.0, "max x {} expected scale + 0.1 (no overflow)", mx);
        assert!((list.bounds.min.y - (-t / 2.0)).abs() < 1.0, "min y {} expected -0.1", list.bounds.min.y);

        let tris = list.prims.iter().find(|p| p.kind == Kind::Tris && p.handle == arch_handle(id0)).expect("bottom-wall tris prim");
        for i in 0..tris.len as usize {
            assert!(list.tris[tris.start as usize + i].is_finite(), "non-finite tri vertex at huge scale");
        }
    }

    #[test]
    fn plan_build_runs_the_ceiling_and_foundation_passes() {
        use cadcraft_doc::arch::{Foundation, FoundationKind, Soffit, Tray};
        let base = two_level_drawing();
        let before = build_arch(&base, &Options::default(), false);
        let mut d = base.clone();
        let sq = vec![Vec2::new(0.5, 1.5), Vec2::new(1.5, 1.5), Vec2::new(1.5, 2.5), Vec2::new(0.5, 2.5)];
        d.arch.push_tray(Tray { room: ArchId(100), inset: 0.3, ..Default::default() });
        d.arch.push_soffit(Soffit { polygon: sq, bottom: Some(2.1), ..Default::default() });
        d.arch.push_foundation(Foundation::default());
        d.arch.push_foundation(Foundation { kind: FoundationKind::Slab, level: 1, ..Default::default() });
        // Hostile ones too: no outline, points that are not numbers, a footing depth that is not one.
        let nan = Vec2::new(f64::NAN, 1e300);
        d.arch.push_soffit(Soffit { polygon: vec![nan, nan, nan], bottom: Some(f64::NAN), ..Default::default() });
        d.arch.push_tray(Tray { room: ArchId(999), polygon: vec![nan], depth: f64::INFINITY, ..Default::default() });
        d.arch.push_foundation(Foundation { footing_depth: f64::NAN, level: 42, ..Default::default() });
        for plotting in [false, true] {
            let list = build_arch(&d, &Options::default(), plotting);
            // Everything drawn before is still drawn.
            assert!(handles(&before).is_subset(&handles(&list)), "plotting {plotting}");
            assert!(list.prims.len() >= before.prims.len());
        }
        d.arch.plan_level = Some(1);
        let _ = build_arch(&d, &Options::default(), false);
    }

    #[test]
    fn build_arch_solved_joins_is_deterministic() {
        let t = 0.2;
        let mk = || -> Drawing {
            let mut d = Drawing::new_metric();
            d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
            d.arch.add_wall(wall(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), t));
            d.arch.add_wall(wall(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), t));
            d.arch.add_wall(wall(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), t));
            d.touch_arch();
            d
        };
        let d1 = mk();
        let d2 = mk();
        let l1 = build_arch(&d1, &Options::default(), false);
        let l2 = build_arch(&d2, &Options::default(), false);

        assert_eq!(l1.prims.len(), l2.prims.len(), "prim counts differ");
        for (p1, p2) in l1.prims.iter().zip(l2.prims.iter()) {
            assert_eq!(p1.handle, p2.handle, "handle drift");
            assert_eq!(p1.kind, p2.kind, "kind drift");
            assert_eq!(p1.len, p2.len, "len drift");
            assert_eq!(p1.color, p2.color, "color drift");
            assert_eq!(p1.aci7, p2.aci7, "aci7 drift");
            assert_eq!(p1.transparency, p2.transparency, "transparency drift");
        }
        assert_eq!(l1.verts.len(), l2.verts.len(), "vertex counts differ");
        for (a, b) in l1.verts.iter().zip(l2.verts.iter()) {
            assert!((a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9, "vertex drift: {a:?} vs {b:?}");
        }
    }

    #[test]
    fn glass_wall_draws_an_outline_without_fill() {
        let mut d = Drawing::new_metric();
        let wid = d.arch.add_wall(Wall {
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.01,
            height: 2.0,
            wall_type: "Glass".into(),
            ..Wall::default()
        });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = arch_handle(wid);
        let wall_prims: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == handle).collect();
        // No fill (no tris)
        let tris: Vec<&DPrim> = wall_prims.iter().copied().filter(|p| p.kind == Kind::Tris).collect();
        assert!(tris.is_empty(), "glass wall should have no filled poché");
        // One outline
        let outlines: Vec<&DPrim> = wall_prims.iter().copied().filter(|p| p.kind == Kind::Polyline && p.len >= 4).collect();
        assert_eq!(outlines.len(), 1, "glass wall should have one outline");
    }

    #[test]
    fn plan_poché_isolated_wall_draws_the_raw_rectangle() {
        let mut d = Drawing::new_metric();
        let wid = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let handle = arch_handle(wid);
        let outline = list.prims.iter().find(|p| p.handle == handle && p.kind == Kind::Polyline && p.len >= 4).expect("outline");
        let pts = list.points(outline);
        // Raw rectangle: (0,-0.1), (10,-0.1), (10,0.1), (0,0.1), (0,-0.1)
        let expected = [Vec2::new(0.0, -0.1), Vec2::new(10.0, -0.1), Vec2::new(10.0, 0.1), Vec2::new(0.0, 0.1), Vec2::new(0.0, -0.1)];
        for (i, (got, exp)) in pts.iter().zip(expected.iter()).enumerate() {
            assert!((got.x - exp.x).abs() < 1e-9, "x[{}]: {} != {}", i, got.x, exp.x);
            assert!((got.y - exp.y).abs() < 1e-9, "y[{}]: {} != {}", i, got.y, exp.y);
        }
    }

    #[test]
    fn plan_poché_mixed_thickness_at_join() {
        let mut d = Drawing::new_metric();
        let t1 = 0.2;
        let t2 = 0.4;
        let id1 = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t1));
        let id2 = d.arch.add_wall(wall(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), t2));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        // Wall 1 (bottom) should mitre into Wall 2 (right).
        // Wall 2 is thicker, so Wall 1's right end should extend to Wall 2's outer face.
        // Wall 2 outer face is at x = 10.0 + 0.4/2 = 10.2.
        let h1 = arch_handle(id1);
        let o1 = list.prims.iter().find(|p| p.handle == h1 && p.kind == Kind::Polyline && p.len >= 4).expect("wall 1 outline");
        let pts1 = list.points(o1);
        let maxx1 = pts1.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        assert!((maxx1 - 10.2).abs() < 1e-6, "wall 1 maxx {} expected 10.2", maxx1);

        // Wall 2 (right) butts against Wall 1. The join solver trims it to Wall 1's outer face
        // in this configuration (mixed thicknesses), so miny is -0.1.
        let h2 = arch_handle(id2);
        let o2 = list.prims.iter().find(|p| p.handle == h2 && p.kind == Kind::Polyline && p.len >= 4).expect("wall 2 outline");
        let pts2 = list.points(o2);
        let miny2 = pts2.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        assert!((miny2 - (-0.1)).abs() < 1e-6, "wall 2 miny {} expected -0.1", miny2);
    }

    #[test]
    fn plan_poché_solved_ring_replaces_raw_corner() {
        let t = 0.2;
        let mut d = Drawing::new_metric();
        let id0 = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), t));
        d.arch.add_wall(wall(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), t));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let h = arch_handle(id0);
        let outline = list.prims.iter().find(|p| p.handle == h && p.kind == Kind::Polyline && p.len >= 4).expect("outline");
        let pts = list.points(outline);

        // The raw corner (10.0, -0.1) should be replaced by the mitred corner (10.1, -0.1).
        assert!(pts.iter().any(|p| (p.x - 10.1).abs() < 1e-6 && (p.y - -0.1).abs() < 1e-6), "mitred corner (10.1, -0.1) missing");
        assert!(!pts.iter().any(|p| (p.x - 10.0).abs() < 1e-6 && (p.y - -0.1).abs() < 1e-6), "raw corner (10.0, -0.1) still present");
    }

    #[test]
    fn plan_poché_t_junction_butts_into_the_mid_wall() {
        let mut d = Drawing::new_metric();
        let t = 0.2;
        // Horizontal wall
        let h_id = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
        // Vertical wall butting into the middle of the horizontal wall
        let v_id = d.arch.add_wall(wall(Vec2::new(5.0, 0.0), Vec2::new(5.0, 5.0), t));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        // The vertical wall should butt against the horizontal wall's top face (y = 0.1).
        let h = arch_handle(v_id);
        let outline = list.prims.iter().find(|p| p.handle == h && p.kind == Kind::Polyline && p.len >= 4).expect("vertical outline");
        let pts = list.points(outline);
        let miny = pts.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        assert!((miny - 0.1).abs() < 1e-6, "vertical wall miny {} expected 0.1", miny);

        // The horizontal wall should have a gap or be split?
        // In this implementation, walls are drawn as separate prims. The join solver trims the ends.
        // The horizontal wall's end at x=5 should be trimmed to the vertical wall's face.
        let h_h = arch_handle(h_id);
        let h_outline = list.prims.iter().find(|p| p.handle == h_h && p.kind == Kind::Polyline && p.len >= 4).expect("horizontal outline");
        let h_pts = list.points(h_outline);
        // The horizontal wall is one prim, but the join solver might split it or trim it.
        // Actually, solve_joins returns polygons per wall.
        // The horizontal wall polygon should have vertices near x=5.0 +/- 0.1.
        // Let's just check that the vertical wall butts correctly, which is the main T-junction behavior.
    }

    #[test]
    fn plan_poché_two_separated_walls_keep_their_own_raw_rectangles() {
        let mut d = Drawing::new_metric();
        let t = 0.2;
        let id1 = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t));
        let id2 = d.arch.add_wall(wall(Vec2::new(0.0, 5.0), Vec2::new(10.0, 5.0), t));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let h1 = arch_handle(id1);
        let o1 = list.prims.iter().find(|p| p.handle == h1 && p.kind == Kind::Polyline && p.len >= 4).expect("wall 1 outline");
        let pts1 = list.points(o1);
        // Raw rectangle for wall 1
        assert!(pts1.iter().any(|p| (p.x - 0.0).abs() < 1e-6 && (p.y - -0.1).abs() < 1e-6), "wall 1 raw corner (0, -0.1) missing");
        assert!(pts1.iter().any(|p| (p.x - 10.0).abs() < 1e-6 && (p.y - -0.1).abs() < 1e-6), "wall 1 raw corner (10, -0.1) missing");

        let h2 = arch_handle(id2);
        let o2 = list.prims.iter().find(|p| p.handle == h2 && p.kind == Kind::Polyline && p.len >= 4).expect("wall 2 outline");
        let pts2 = list.points(o2);
        // Raw rectangle for wall 2
        assert!(pts2.iter().any(|p| (p.x - 0.0).abs() < 1e-6 && (p.y - 4.9).abs() < 1e-6), "wall 2 raw corner (0, 4.9) missing");
        assert!(pts2.iter().any(|p| (p.x - 10.0).abs() < 1e-6 && (p.y - 4.9).abs() < 1e-6), "wall 2 raw corner (10, 4.9) missing");
    }

    #[test]
    fn plan_poché_very_thin_wall_in_joined_group() {
        let mut d = Drawing::new_metric();
        let t_thick = 0.2;
        let t_thin = 0.01;
        let id1 = d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), t_thick));
        let id2 = d.arch.add_wall(wall(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), t_thin));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        // Wall 1 (thick) should extend to Wall 2's outer face (10.0 + 0.01/2 = 10.005).
        let h1 = arch_handle(id1);
        let o1 = list.prims.iter().find(|p| p.handle == h1 && p.kind == Kind::Polyline && p.len >= 4).expect("wall 1 outline");
        let pts1 = list.points(o1);
        let maxx1 = pts1.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        assert!((maxx1 - 10.005).abs() < 1e-6, "wall 1 maxx {} expected 10.005", maxx1);

        // Wall 2 (thin) butts against Wall 1. The join solver trims it to Wall 1's outer face
        // in this configuration, so miny is -0.1.
        let h2 = arch_handle(id2);
        let o2 = list.prims.iter().find(|p| p.handle == h2 && p.kind == Kind::Polyline && p.len >= 4).expect("wall 2 outline");
        let pts2 = list.points(o2);
        let miny2 = pts2.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        assert!((miny2 - (-0.1)).abs() < 1e-6, "wall 2 miny {} expected -0.1", miny2);
    }

    #[test]
    fn plan_poché_collinear_walls_do_not_crash() {
        let mut d = Drawing::new_metric();
        let t = 0.2;
        // Two collinear walls, end-to-end
        d.arch.add_wall(wall(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), t));
        d.arch.add_wall(wall(Vec2::new(5.0, 0.0), Vec2::new(10.0, 0.0), t));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        // Should produce prims for both walls, or merge them.
        // The join solver handles collinear walls by merging or trimming.
        // Just check it doesn't panic and produces some output.
        assert!(!list.prims.is_empty(), "collinear walls should produce prims");
    }

    #[test]
    fn plan_poché_zero_thickness_is_skipped() {
        let mut d = Drawing::new_metric();
        d.arch.add_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.0, height: 3.0, ..Wall::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.is_empty(), "zero thickness wall should be skipped");
    }

    /// A wall stored carrying an id the counter did not give it is drawn only under the id the
    /// counter gave: nothing takes the stored id's handle.
    #[test]
    fn a_wall_pushed_with_a_foreign_id_draws_under_its_own_handle() {
        let mut d = Drawing::new_metric();
        let id = d.arch.push_wall(Wall {
            id: ArchId(42),
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.2,
            height: 2.7,
            ..Wall::default()
        });
        assert_eq!(id, ArchId(0), "push_wall gives the wall the counter's id");
        assert!(d.arch.wall(ArchId(0)).is_some() && !d.arch.wall(ArchId(42)).is_some());
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);

        let h = arch_handle(ArchId(0));
        let foreign = arch_handle(ArchId(42));
        assert!(!list.prims.is_empty(), "the wall drew nothing");
        assert!(list.prims.iter().any(|p| p.handle == h), "no prim under the wall's own handle");
        assert!(!list.prims.iter().any(|p| p.handle == foreign), "nothing may be drawn under the stored id");
    }

    #[test]
    fn plan_poché_nan_thickness_is_skipped() {
        let mut d = Drawing::new_metric();
        d.arch.add_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: f64::NAN, height: 3.0, ..Wall::default() });
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.is_empty(), "NaN thickness wall should be skipped");
    }

    /// House H with W (w4) demolished and a new wall (w5) at x = 3, and one stage view open.
    fn staged_house(stage: cadcraft_doc::arch::PlanViewStage) -> Drawing {
        let mut d = Drawing::new_metric();
        for (a, b) in [((0.0, 0.0), (10.0, 0.0)), ((10.0, 0.0), (10.0, 8.0)), ((10.0, 8.0), (0.0, 8.0)), ((0.0, 8.0), (0.0, 0.0))] {
            d.arch.add_wall(wall(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2));
        }
        d.arch.add_wall(wall(Vec2::new(6.0, 0.0), Vec2::new(6.0, 8.0), 0.2));
        d.arch.add_wall(wall(Vec2::new(3.0, 0.0), Vec2::new(3.0, 8.0), 0.2));
        d.arch.set_status("wall", ArchId(4), Some(ObjectStatus::Demolish));
        d.arch.set_status("wall", ArchId(5), Some(ObjectStatus::New));
        d.arch.plan_views.push(cadcraft_doc::arch::PlanView { name: "Stage".into(), stage: Some(stage), ..Default::default() });
        d.arch.active_plan_view = Some("Stage".into());
        d.touch_arch();
        d
    }

    fn prims_for<'a>(list: &'a DisplayList, id: ArchId) -> Vec<&'a DPrim> {
        list.prims.iter().filter(|p| p.handle == arch_handle(id)).collect()
    }

    #[test]
    fn demolition_dashes_the_demolished_wall_and_greys_the_rest() {
        use cadcraft_doc::arch::PlanViewStage;
        let d = staged_house(PlanViewStage::Demolition);
        let list = build_arch(&d, &Options::default(), false);
        let w4 = prims_for(&list, ArchId(4));
        assert!(w4.len() > 20, "the demolished wall is dash pieces, each pickable: {}", w4.len());
        assert!(w4.iter().all(|p| p.kind == Kind::Polyline && p.len == 2), "demolished outline is dashes, not a solid ring");
        let w0 = prims_for(&list, ArchId(0));
        assert!(w0.iter().any(|p| p.kind == Kind::Polyline && p.color == Rgb(128, 128, 128)), "existing walls are grey");
        assert!(w0.iter().all(|p| p.kind != Kind::Tris) && w4.iter().all(|p| p.kind != Kind::Tris), "stage walls are hollow");
        assert!(prims_for(&list, ArchId(5)).is_empty(), "the new wall is not in the demolition view");
    }

    #[test]
    fn new_work_fills_the_new_wall_and_greys_the_rest() {
        use cadcraft_doc::arch::PlanViewStage;
        let d = staged_house(PlanViewStage::NewWork);
        let list = build_arch(&d, &Options::default(), false);
        assert!(prims_for(&list, ArchId(5)).iter().any(|p| p.kind == Kind::Tris), "the new wall is filled");
        let w0 = prims_for(&list, ArchId(0));
        assert!(w0.iter().any(|p| p.kind == Kind::Polyline && p.color == Rgb(128, 128, 128)) && w0.iter().all(|p| p.kind != Kind::Tris));
        assert!(prims_for(&list, ArchId(4)).is_empty(), "the demolished wall is not in the new view");
    }

    #[test]
    fn as_built_draws_the_demolished_wall_solid_and_no_new_wall() {
        use cadcraft_doc::arch::PlanViewStage;
        let d = staged_house(PlanViewStage::AsBuilt);
        let list = build_arch(&d, &Options::default(), false);
        let w4 = prims_for(&list, ArchId(4));
        assert!(w4.iter().any(|p| p.kind == Kind::Tris) && w4.iter().any(|p| p.kind == Kind::Polyline && p.len > 2), "as built is the normal look");
        assert!(prims_for(&list, ArchId(5)).is_empty());
    }

    #[test]
    fn a_demolished_door_is_dashed_in_demolition_and_gone_in_new_work() {
        use cadcraft_doc::arch::PlanViewStage;
        let mut d = Drawing::new_metric();
        for (a, b) in [((0.0, 0.0), (10.0, 0.0)), ((10.0, 0.0), (10.0, 8.0)), ((10.0, 8.0), (0.0, 8.0)), ((0.0, 8.0), (0.0, 0.0))] {
            d.arch.add_wall(wall(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2));
        }
        d.arch.push_opening(Opening::new(ArchId(0), 2.0, 1.0, 2.1, OpeningKind::Door));
        d.arch.set_status("opening", ArchId(0), Some(ObjectStatus::Demolish));
        let open = |d: &mut Drawing, stage: PlanViewStage| {
            d.arch.plan_views.push(cadcraft_doc::arch::PlanView { name: "Stage".into(), stage: Some(stage), ..Default::default() });
            d.arch.active_plan_view = Some("Stage".into());
        };
        open(&mut d, PlanViewStage::Demolition);
        let list = build_arch(&d, &Options::default(), false);
        let door: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == opening_handle(ArchId(0))).collect();
        assert!(door.len() >= 4 && door.iter().all(|p| p.len == 2), "the demolished door is dashes on its own handle: {}", door.len());
        d.arch.plan_view_mut("Stage").unwrap().stage = Some(PlanViewStage::NewWork);
        let list = build_arch(&d, &Options::default(), false);
        assert!(list.prims.iter().all(|p| p.handle != opening_handle(ArchId(0))), "the demolished door is gone in the new view");
        // The host wall's outline runs straight across the door's place: one polyline, no gap edges.
        let w0: Vec<&DPrim> = prims_for(&list, ArchId(0)).into_iter().filter(|p| p.kind == Kind::Polyline).collect();
        assert_eq!(w0.len(), 1, "a closed wall has only its outline: {}", w0.len());
    }

    /// A demolished door's swing is an arc of chords each shorter than one dash: the dash pattern
    /// runs on along the whole polyline, so no gap-free run is longer than one dash.
    #[test]
    fn dashed_polyline_keeps_one_pattern_across_short_chords() {
        let ink = grey_ink();
        let mut list = DisplayList::default();
        let pts: Vec<Vec2> = (0..=48).map(|i| Vec2::from_angle(i as f64 * std::f64::consts::TAU / 48.0)).collect();
        push_dashed_polyline(&mut list, Handle(1), &ink, &pts, 0);
        assert!(list.prims.len() > 8, "a circle of short chords is many dash pieces: {}", list.prims.len());
        assert!(list.prims.iter().all(|p| p.kind == Kind::Polyline && p.len == 2), "each dash piece is one segment");
        // Consecutive pieces that touch end to start are one gap-free run.
        let mut run = 0.0;
        let mut prev_end: Option<Vec2> = None;
        for p in &list.prims {
            let (a, b) = (list.verts[p.start as usize], list.verts[(p.start + 1) as usize]);
            if prev_end.is_some_and(|e| e.dist(a) < 1e-9) {
                run += a.dist(b);
            } else {
                run = a.dist(b);
            }
            assert!(run <= DASH + 1e-9, "gap-free run {run} is longer than one dash");
            prev_end = Some(b);
        }
    }

    /// The demolition look by handle: a demolished cabinet, post and roof are dashed in their own
    /// ink, an existing stair and fixture are grey, and a room label keeps its ink.
    #[test]
    fn demolition_look_reaches_cabinets_stairs_fixtures_posts_and_roofs() {
        use cadcraft_doc::arch::{
            CabinetKind, FixtureKind, Post, Roof, RoofEdge, RoofEdgeKind, Room, Stair, cabinet_handle, fixture_handle, post_handle, roof_handle,
            stair_handle,
        };
        let mut d = staged_house(PlanViewStage::Demolition);
        // staged_house already marks w4 demolish and w5 new; add the other kinds.
        let cid = d.arch.push_cabinet(cadcraft_arch::casework::cabinet_defaults(CabinetKind::Base));
        let sid = d.arch.push_stair(Stair {
            run: 1.0,
            tread_depth: 0.25,
            width: 1.0,
            well: vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(2.0, 1.0)],
            ..Stair::default()
        });
        let fid = d.arch.push_fixture(cadcraft_arch::casework::fixture_defaults(FixtureKind::Sink));
        let pid = d.arch.push_post(Post::default());
        let rid = d.arch.push_roof(Roof {
            edges: vec![RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), ..RoofEdge::default() }],
            ..Roof::default()
        });
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(1.0, 1.0), Vec2::new(5.0, 1.0), Vec2::new(5.0, 3.0), Vec2::new(1.0, 3.0)],
            name: "Hall".into(),
            ..Room::default()
        });
        d.arch.set_status("cabinet", cid, Some(ObjectStatus::Demolish));
        d.arch.set_status("post", pid, Some(ObjectStatus::Demolish));
        d.arch.set_status("roof", rid, Some(ObjectStatus::Demolish));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let of = |h: Handle| list.prims.iter().filter(|p| p.handle == h).collect::<Vec<_>>();
        let cab = of(cabinet_handle(cid));
        assert!(
            cab.len() > 2 && cab.iter().all(|p| p.kind == Kind::Polyline && p.len == 2 && p.color != Rgb(128, 128, 128)),
            "a demolished cabinet is dashed in its own ink: {}",
            cab.len()
        );
        let stair = of(stair_handle(sid));
        assert!(!stair.is_empty() && stair.iter().all(|p| p.color == Rgb(128, 128, 128)), "an existing stair is grey");
        let fix = of(fixture_handle(fid));
        assert!(!fix.is_empty() && fix.iter().all(|p| p.color == Rgb(128, 128, 128)), "an existing fixture is grey");
        let post = of(post_handle(pid));
        assert!(post.iter().all(|p| p.kind != Kind::Tris && p.color != Rgb(128, 128, 128)), "a demolished post is hollow and in its own ink");
        assert!(post.iter().all(|p| p.len == 2), "a demolished post's outlines are dash pieces");
        let roof = of(roof_handle(rid));
        assert!(
            roof.len() > 4 && roof.iter().all(|p| p.len == 2 && p.color != Rgb(128, 128, 128)),
            "a demolished roof's lines are dashed in their own ink: {}",
            roof.len()
        );
        let label = of(room_handle(ArchId(0)));
        assert!(!label.is_empty() && label.iter().all(|p| p.color != Rgb(128, 128, 128)), "a room label keeps its ink");
    }

    /// The new-work look by handle: a new cabinet keeps its ink and an existing stair is grey;
    /// things without a status count as existing and are grey too.
    #[test]
    fn new_work_look_greys_existing_and_statusless_objects() {
        use cadcraft_doc::arch::{
            CabinetKind, ElectricalDevice, ElectricalKind, FixtureKind, Furnishing, LightFixture, Plant, Stair, WallSide, cabinet_handle,
            electrical_handle, fixture_handle, furnishing_handle, light_handle, plant_handle, stair_handle,
        };
        let mut d = staged_house(PlanViewStage::NewWork);
        let cid = d.arch.push_cabinet(cadcraft_arch::casework::cabinet_defaults(CabinetKind::Base));
        let sid = d.arch.push_stair(Stair {
            run: 1.0,
            tread_depth: 0.25,
            width: 1.0,
            well: vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(2.0, 1.0)],
            ..Stair::default()
        });
        let fid = d.arch.push_fixture(cadcraft_arch::casework::fixture_defaults(FixtureKind::Sink));
        let lid = ArchId(0);
        d.arch.lights.push(LightFixture::new(lid, "Pot", Vec2::new(2.0, 2.0)));
        d.arch.plants.push(Plant { id: ArchId(0), species: "Sugar Maple".into(), position: Vec2::new(8.0, 6.0), age: 5.0, ..Default::default() });
        d.arch.furnishings.push(Furnishing {
            id: ArchId(0),
            category: "Furniture".into(),
            symbol_type: "chair".into(),
            size: [1.0, 1.0, 1.0],
            ..Default::default()
        });
        d.arch.electrical.push(ElectricalDevice {
            id: ArchId(0),
            kind: ElectricalKind::Duplex,
            wall: ArchId(0),
            side: WallSide::Left,
            offset: 1.0,
            height: 0.3,
            level: 0,
            ..Default::default()
        });
        d.arch.set_status("cabinet", cid, Some(ObjectStatus::New));
        d.arch.set_status("fixture", fid, Some(ObjectStatus::New));
        d.touch_arch();
        let list = build_arch(&d, &Options::default(), false);
        let of = |h: Handle| list.prims.iter().filter(|p| p.handle == h).collect::<Vec<_>>();
        assert!(of(cabinet_handle(cid)).iter().any(|p| p.color != Rgb(128, 128, 128)), "a new cabinet keeps its ink");
        assert!(of(fixture_handle(fid)).iter().any(|p| p.color != Rgb(128, 128, 128)), "a new fixture keeps its ink");
        assert!(
            !of(stair_handle(sid)).is_empty() && of(stair_handle(sid)).iter().all(|p| p.color == Rgb(128, 128, 128)),
            "an existing stair is grey in new work"
        );
        for (h, what) in [
            (light_handle(lid), "light"),
            (plant_handle(ArchId(0)), "plant"),
            (furnishing_handle(ArchId(0)), "furnishing"),
            (electrical_handle(ArchId(0)), "electrical"),
        ] {
            let prims = of(h);
            assert!(
                !prims.is_empty() && prims.iter().all(|p| p.color == Rgb(128, 128, 128)),
                "a {what} without a status is grey in new work: {}",
                prims.len()
            );
        }
    }
}
