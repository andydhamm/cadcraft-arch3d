//! Window sash construction: frames, meeting rails and stiles, mullions and panes.
//!
//! Takes an opening and its glass rectangle and produces the sash frame members,
//! glass panes and grille bars as a list of boxes to build.

use cadcraft_doc::arch::{Opening, OpeningType, WindowOperation, WindowType};

use crate::openings::{GlassRect, grille_bars};

/// One box to build, in the opening's (u, z) coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct SashBox {
    /// Material name (e.g. "window-sash", "window-glass", "window-mullion", "window-grille").
    pub material: String,
    /// Left edge (u).
    pub u0: f64,
    /// Right edge (u).
    pub u1: f64,
    /// Bottom edge (z).
    pub z0: f64,
    /// Top edge (z).
    pub z1: f64,
    /// Offset from the wall center plane.
    pub off: f64,
    /// Depth through the wall.
    pub depth: f64,
}

/// One glass pane, in the opening's (u, z) coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SashPane {
    /// Center u.
    pub centre_u: f64,
    /// Center z.
    pub centre_z: f64,
    /// Width along the wall.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Offset from the wall center plane.
    pub off: f64,
}

/// Sash frame member width (metres).
pub(crate) const MEMBER: f64 = 0.05;
/// Sash frame depth (metres).
pub(crate) const SASH_DEPTH: f64 = 0.04;
/// Mullion width (metres).
const MULLION_W: f64 = 0.06;
/// Track spacing (metres).
const TRACK: f64 = 0.045;
/// Glass thickness (metres).
const GLASS_T: f64 = 0.006;

/// The style names phase 31 gives a window an operation by. Anything else — the legacy generic
/// `"window"`, an empty style, or a free-text label — builds the plain pane of phases 17 to 30.
const SASH_STYLES: [&str; 8] = ["single-hung", "double-hung", "slider", "casement", "awning", "hopper", "picture", "fixed"];

/// The operation the 3D builder uses.
///
/// Read through the document accessor, which returns the opening's stored type or the table's entry
/// for its style, so a window built by a command (no stored type) and the same window after the
/// load migration build identically and a deferred view cannot differ from a fresh one. A style
/// text outside [`SASH_STYLES`] — the legacy generic `"window"`, an empty style, a free-text label —
/// stays plain glass, so older drawings keep their phase-17 shape.
/// The window type an opening reads its operation and its sashes from: the type it stores when it
/// carries one, else the type [`Opening::opening_type`] infers for it from its style and kind.
///
/// The stored type wins so a unit built by a command, the same unit read back from a drawing and one
/// whose host wall was split all read the same numbers; [`None`] when the opening carries no window
/// type and infers none, which is the plain pane of phases 17 to 30.
fn window_type_of(o: &Opening) -> Option<WindowType> {
    if let Some(w) = &o.window_type {
        return Some(w.clone());
    }
    match o.opening_type() {
        OpeningType::Window(w) => Some(w),
        _ => None,
    }
}

/// The operation the 3D builder uses.
///
/// Read through [`window_type_of`], so a window built by a command (no stored type) and the same
/// window after the load migration build identically and a deferred view cannot differ from a fresh
/// one. A style text outside [`SASH_STYLES`] — the legacy generic `"window"`, an empty style, a
/// free-text label — stays plain glass, so older drawings keep their phase-17 shape whatever the
/// stored type says.
fn builder_operation(o: &Opening) -> WindowOperation {
    builder_type(o).map_or(WindowOperation::Fixed, |w| w.operation)
}

/// The window type the 3D builder follows; `None` for the plain pane of a legacy style.
fn builder_type(o: &Opening) -> Option<WindowType> {
    let style = o.style.trim();
    if !SASH_STYLES.iter().any(|s| style.eq_ignore_ascii_case(s)) {
        return None;
    }
    window_type_of(o)
}

/// One panel of a unit's glass, side by side or stacked, with the depth gap between its track and
/// today's glass plane.
#[derive(Clone, Copy, Debug)]
struct Panel {
    rect: GlassRect,
    off: f64,
}

/// The glass rectangles of `glass` for `op`, as many as the type's `sashes`: side by side on two
/// tracks in turn for a slider, in units of two stacked ones for a hung window (the lower one
/// first; a single-hung's upper light is fixed, see [`build`]), and side by side for everything else.
fn panels(o: &Opening, glass: &GlassRect, glass_off: f64) -> Vec<Panel> {
    let at = |rect: GlassRect, off: f64| Panel { rect, off };
    match builder_operation(o) {
        WindowOperation::SingleHung | WindowOperation::DoubleHung => {
            let mid = (glass.z0 + glass.z1) / 2.0;
            // The lower sash stays on today's glass plane, the upper one rides the outer track.
            let unit = |p: Panel| {
                let (u0, u1) = (p.rect.u0, p.rect.u1);
                [at(GlassRect::new(u0, u1, glass.z0, mid), glass_off), at(GlassRect::new(u0, u1, mid, glass.z1), glass_off - TRACK)]
            };
            panels_of(o, glass, glass_off).into_iter().flat_map(unit).collect()
        }
        WindowOperation::Slider => {
            let n = panel_count(o);
            let step = (glass.u1 - glass.u0) / n as f64;
            let edge = |i: usize| if i == n { glass.u1 } else { glass.u0 + step * i as f64 };
            // The sash nearest the host wall's start keeps today's plane, the next the inner track, and so on.
            let track = |i: usize| if i % 2 == 0 { glass_off } else { glass_off + TRACK };
            (0..n).map(|i| at(GlassRect::new(edge(i), edge(i + 1), glass.z0, glass.z1), track(i))).collect()
        }
        _ => panel_panels(o, glass, glass_off),
    }
}

/// How many glass panels a window has side by side.
///
/// The type's `sashes` ([`WindowType::lights`]) decides it and nothing else — the glass width does not — so a one-sash
/// casement stays one panel however wide its glass is, and a wide one-sash unit is not cut in two.
/// Read through [`Opening::opening_type`], the same accessor [`builder_operation`] uses, so a window
/// built by a command and the same window read back from a drawing split identically, and the kind
/// of the opening never enters it. Clamped to what the operation can have: a slider 2 to 4 sashes,
/// a hung window units of two, anything else 1 to 9. A window whose style names no operation is one
/// plain pane.
fn panel_count(o: &Opening) -> usize {
    let Some(window) = builder_type(o) else { return 1 };
    let sashes = window.lights();
    match window.operation {
        WindowOperation::Slider => usize::from(sashes.clamp(2, 4)),
        WindowOperation::SingleHung | WindowOperation::DoubleHung => usize::from((sashes.min(9) / 2).max(1)),
        _ => usize::from(sashes.clamp(1, 9)),
    }
}

/// The panel rectangles of a window that opens: side by side with a mullion between them when the
/// glass is wide enough for two, otherwise a single panel. Panels with no usable area are dropped,
/// so a narrow opening never carries members around an empty pane.
fn panel_panels(o: &Opening, glass: &GlassRect, glass_off: f64) -> Vec<Panel> {
    let at = |rect: GlassRect| Panel { rect, off: glass_off };
    let usable = |rect: &GlassRect| rect.u1 - rect.u0 > 1e-9 && rect.z1 - rect.z0 > 1e-9;
    let panels = panels_of(o, glass, glass_off);
    return panels.into_iter().filter(|p| usable(&p.rect)).collect();
}

/// Whether a panel can hold a pane at all: [`build_sash`] insets every edge by [`MEMBER`], so a
/// panel no wider or no taller than twice the member width builds neither a member nor a glass. A
/// mullion is built only where a panel like this is, never beside a panel of area alone.
fn panel_has_room(rect: &GlassRect) -> bool {
    rect.u1 - rect.u0 > 2.0 * MEMBER && rect.z1 - rect.z0 > 2.0 * MEMBER
}

/// The panel rectangles of a window that opens, before the usable-area filter: the glass divided
/// into `panel_count` equal panels along the wall, each stopping `MULLION_W / 2.0` short of every
/// neighbour, so the mullion of [`mullion_us`] fits between them. One panel keeps the whole glass.
fn panels_of(o: &Opening, glass: &GlassRect, glass_off: f64) -> Vec<Panel> {
    let at = |rect: GlassRect| Panel { rect, off: glass_off };
    let n = panel_count(o);
    let step = (glass.u1 - glass.u0) / n as f64;
    let mut panels = Vec::new();
    for i in 0..n {
        let left = if i == 0 { glass.u0 } else { glass.u0 + step * i as f64 + MULLION_W / 2.0 };
        let right = if i + 1 == n { glass.u1 } else { glass.u0 + step * (i + 1) as f64 - MULLION_W / 2.0 };
        panels.push(at(GlassRect::new(left, right, glass.z0, glass.z1)));
    }
    panels
}

/// The u coordinate of every mullion between neighbouring panels of a window that opens: one at
/// each internal panel boundary, and none at all for a single panel.
fn mullion_us(o: &Opening, glass: &GlassRect) -> Vec<f64> {
    let n = panel_count(o);
    if n < 2 {
        return Vec::new();
    }
    let step = (glass.u1 - glass.u0) / n as f64;
    (1..n).map(|i| glass.u0 + step * i as f64).collect()
}

/// Build the sash members, panes and grille bars for a window.
///
/// `o` is the opening. `glass` is the glass rectangle in the opening's (u, z)
/// coordinates. `prefix` is the material prefix (usually "window").
/// `glass_off` is the glass plane offset from the wall center.
///
/// The operation is always read through [`Opening::opening_type`], which infers a type from the
/// style when the opening stores none, so a window built by a command and the same window read back
/// from a drawing build identically (a deferred view and a fresh one cannot differ).
///
/// A single-hung is glazed as one sash under a fixed light: the lower sash carries members and the
/// light above it is glazed straight in the frame, which is what tells the two styles apart.
///
/// Returns (boxes, panes).
pub fn build(o: &Opening, glass: &GlassRect, prefix: &str, glass_off: f64) -> (Vec<SashBox>, Vec<SashPane>) {
    let operation = builder_operation(o);
    // A glass plane that is not finite cannot position a solid, so nothing is built at all rather
    // than a member or a pane carrying a poisoned offset into the scene.
    if !glass_off.is_finite() {
        return (Vec::new(), Vec::new());
    }
    // A glass rectangle that is not finite, or has no real area, builds nothing at all: every
    // member and pane below would otherwise be emitted with non-finite or degenerate coordinates.
    let (gw, gh) = (glass.u1 - glass.u0, glass.z1 - glass.z0);
    if !(glass.u0.is_finite()
        && glass.u1.is_finite()
        && glass.z0.is_finite()
        && glass.z1.is_finite()
        && gw.is_finite()
        && gh.is_finite()
        && gw > 1e-9
        && gh > 1e-9
        && glass.u0 < glass.u1
        && glass.z0 < glass.z1)
    {
        return (Vec::new(), Vec::new());
    }
    // A hung unit needs a meeting rail: a glass with no room for the two sashes' members — their
    // stiles and rails would overlap — is not a hung window, so it builds neither sash nor pane.
    if matches!(operation, WindowOperation::SingleHung | WindowOperation::DoubleHung) && !(gw > 2.0 * MEMBER && gh > 2.0 * MEMBER) {
        return (Vec::new(), Vec::new());
    }
    // Fixed and picture windows: the glass is set straight in the frame, with no sash members.
    // A picture window is glazed edge to edge — its glass reaches the frame line, a fixed
    // window's stops inside it — so the two styles build different geometry.
    if matches!(operation, WindowOperation::Fixed | WindowOperation::Picture) {
        let glass = match operation {
            WindowOperation::Picture => picture_glass(o, glass),
            _ => *glass,
        };
        let mut boxes = Vec::new();
        let mut panes = Vec::new();
        for p in panel_panels(o, &glass, glass_off) {
            build_fixed(o, &p.rect, prefix, glass_off, &mut boxes, &mut panes);
        }
        if !panes.is_empty() && o.frame_depth.is_finite() && o.frame_depth > 0.0 {
            boxes.extend(mullion_us(o, &glass).into_iter().map(|u| mullion(u, &glass, glass_off, o.frame_depth, prefix)));
        }
        return (boxes, panes);
    }

    let mut boxes = Vec::new();
    let mut panes = Vec::new();
    // A panel that cannot hold a pane carries neither members nor glass, so a narrow opening never
    // gains the members of a sash that would have no glass. `kept` counts the panels that really
    // can be built, so the mullions below are emitted only where a panel stands to be divided.
    let all_panels = panels(o, glass, glass_off);
    let kept = all_panels.iter().filter(|p| panel_has_room(&p.rect)).count();
    for (k, p) in all_panels.into_iter().enumerate() {
        if p.rect.u1 - p.rect.u0 <= 1e-9 || p.rect.z1 - p.rect.z0 <= 1e-9 {
            continue;
        }
        // A single-hung's upper light is fixed in the frame: it is glazed straight in with no
        // sash members, so a single-hung carries one sash and a double-hung carries two.
        if k % 2 == 1 && matches!(operation, WindowOperation::SingleHung) {
            build_fixed(o, &p.rect, prefix, p.off, &mut boxes, &mut panes);
        } else {
            build_sash(o, &p.rect, prefix, p.off, &mut boxes, &mut panes);
        }
    }
    // A mullion between every pair of neighbouring panels, full frame depth; a slider's sashes meet
    // on their tracks with none.
    // How many there are follows the type's `sashes`, never the glass width. A frame depth that is
    // not usable cannot build a closed solid, so the mullions are omitted rather than emitted with
    // poisoned depth.
    if operation != WindowOperation::Slider && o.frame_depth.is_finite() && o.frame_depth > 0.0 {
        // A unit whose panels were all dropped by the usable-area filter carries no mullion either:
        // the glass is not there to be divided, so the members would float with nothing between them.
        for u in mullion_us(o, glass) {
            if kept == 0 {
                break;
            }
            boxes.push(mullion(u, glass, glass_off, o.frame_depth, prefix));
        }
    }

    (boxes, panes)
}

/// The mullion at `u` between two panels: `MULLION_W` wide, spanning the glass height, `depth`
/// through the wall on today's glass plane.
fn mullion(u: f64, glass: &GlassRect, glass_off: f64, depth: f64, prefix: &str) -> SashBox {
    SashBox {
        material: format!("{}-mullion", prefix),
        u0: u - MULLION_W / 2.0,
        u1: u + MULLION_W / 2.0,
        z0: glass.z0,
        z1: glass.z1,
        off: glass_off,
        depth,
    }
}

/// The glass rectangle of a picture window: [`glass`] widened by the frame width back to the
/// frame line, so the glazing runs edge to edge with no sash around it. A non-finite or empty
/// rectangle is returned unchanged.
fn picture_glass(o: &Opening, glass: &GlassRect) -> GlassRect {
    let fw = o.frame_width;
    if !(fw.is_finite() && fw > 0.0) {
        return *glass;
    }
    let (u0, u1) = (glass.u0 - fw, glass.u1 + fw);
    let (z0, z1) = (glass.z0 - fw, glass.z1 + fw);
    if !u0.is_finite() || !u1.is_finite() || !z0.is_finite() || !z1.is_finite() || u1 <= u0 || z1 <= z0 {
        return *glass;
    }
    GlassRect::new(u0, u1, z0, z1)
}

/// Glass set straight in its frame with no sash members and the grille inside it: a fixed or
/// picture window's whole glass rectangle, and the fixed upper light of a single-hung.
fn build_fixed(o: &Opening, glass: &GlassRect, prefix: &str, glass_off: f64, boxes: &mut Vec<SashBox>, panes: &mut Vec<SashPane>) {
    // A glass rectangle with no real area builds nothing at all: a zero-sized, inverted or
    // non-finite rectangle would otherwise emit a degenerate solid and report a pane nobody can
    // draw, which is what a narrow or hostile opening must not do.
    let (w, h) = (glass.u1 - glass.u0, glass.z1 - glass.z0);
    let usable = glass.u0.is_finite() && glass.u1.is_finite() && glass.z0.is_finite() && glass.z1.is_finite() && w > 1e-9 && h > 1e-9;
    if !usable {
        return;
    }
    let pane = SashPane {
        centre_u: (glass.u0 + glass.u1) / 2.0,
        centre_z: (glass.z0 + glass.z1) / 2.0,
        width: glass.u1 - glass.u0,
        height: glass.z1 - glass.z0,
        off: glass_off,
    };
    panes.push(pane);

    // The bars go in before the glass, as [`crate::openings`] has always built them, so a probe on
    // the pane counts the grille before the pane.
    if o.grille.is_some() {
        for [u0, u1, z0, z1] in grille_bars(o, glass) {
            boxes.push(SashBox { material: format!("{}-grille", prefix), u0, u1, z0, z1, off: glass_off, depth: 0.02 });
        }
    }
    boxes.push(SashBox {
        material: format!("{}-glass", prefix),
        u0: glass.u0,
        u1: glass.u1,
        z0: glass.z0,
        z1: glass.z1,
        off: glass_off,
        depth: GLASS_T,
    });
}

/// Build one sash: frame members and glass pane.
fn build_sash(o: &Opening, sash: &GlassRect, prefix: &str, off: f64, boxes: &mut Vec<SashBox>, panes: &mut Vec<SashPane>) {
    // Stiles and rails only exist around a pane: when the member width leaves no glass, this panel
    // contributes nothing at all rather than four overlapping boxes with no pane.
    let (pane_u0, pane_u1) = (sash.u0 + MEMBER, sash.u1 - MEMBER);
    let (pane_z0, pane_z1) = (sash.z0 + MEMBER, sash.z1 - MEMBER);
    if pane_u1 <= pane_u0 || pane_z1 <= pane_z0 {
        return;
    }
    let mat = format!("{}-sash", prefix);

    // Stiles.
    boxes.push(SashBox { material: mat.clone(), u0: sash.u0, u1: sash.u0 + MEMBER, z0: sash.z0, z1: sash.z1, off, depth: SASH_DEPTH });
    boxes.push(SashBox { material: mat.clone(), u0: sash.u1 - MEMBER, u1: sash.u1, z0: sash.z0, z1: sash.z1, off, depth: SASH_DEPTH });

    // Rails.
    boxes.push(SashBox {
        material: mat.clone(),
        u0: sash.u0 + MEMBER,
        u1: sash.u1 - MEMBER,
        z0: sash.z1 - MEMBER,
        z1: sash.z1,
        off,
        depth: SASH_DEPTH,
    });
    boxes.push(SashBox { material: mat, u0: sash.u0 + MEMBER, u1: sash.u1 - MEMBER, z0: sash.z0, z1: sash.z0 + MEMBER, off, depth: SASH_DEPTH });

    // Glass pane.
    if pane_u1 > pane_u0 && pane_z1 > pane_z0 {
        panes.push(SashPane {
            centre_u: (pane_u0 + pane_u1) / 2.0,
            centre_z: (pane_z0 + pane_z1) / 2.0,
            width: pane_u1 - pane_u0,
            height: pane_z1 - pane_z0,
            off,
        });

        boxes.push(SashBox { material: format!("{}-glass", prefix), u0: pane_u0, u1: pane_u1, z0: pane_z0, z1: pane_z1, off, depth: GLASS_T });

        if o.grille.is_some() {
            let pane_rect = GlassRect::new(pane_u0, pane_u1, pane_z0, pane_z1);
            for [u0, u1, z0, z1] in grille_bars(o, &pane_rect) {
                boxes.push(SashBox { material: format!("{}-grille", prefix), u0, u1, z0, z1, off, depth: 0.02 });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scene3d;
    use crate::probe::probe;
    use cadcraft_doc::arch::{Grille, Opening, OpeningKind, WindowOperation, WindowType};
    use cadcraft_doc::{ArchId, Wall};
    use cadcraft_geom::Vec2;

    fn model() -> cadcraft_doc::ArchModel {
        let mut m = cadcraft_doc::ArchModel::default();
        m.walls.push(Wall {
            id: ArchId(1),
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.3,
            height: 2.5,
            ..Default::default()
        });
        m
    }

    fn window(style: &str, width: f64, height: f64, sill: f64, op: WindowOperation) -> Opening {
        Opening {
            id: ArchId(100),
            host: ArchId(1),
            offset: 5.0,
            width,
            height,
            sill,
            frame_width: 0.05,
            frame_depth: 0.1,
            casing_width: 0.05,
            casing_depth: 0.02,
            style: style.to_string(),
            kind: OpeningKind::Window,
            window_type: Some(WindowType { operation: op, ..Default::default() }),
            ..Default::default()
        }
    }

    /// An opening whose window type's `sashes` is `sashes` — the number of glass panels the unit has.
    fn window_with_sashes(style: &str, width: f64, height: f64, sill: f64, op: WindowOperation, sashes: u32) -> Opening {
        let mut o = window(style, width, height, sill, op);
        let count = sashes as _;
        if let Some(w) = o.window_type.as_mut() {
            w.sashes = count;
            w.sashes_set = true;
        }
        o
    }

    fn scene_with(m: &cadcraft_doc::ArchModel, o: Opening) -> Scene3d {
        let mut m = m.clone();
        m.openings.push(o);
        Scene3d::build(&m)
    }

    /// The glass plane of a square window's glass rectangle, from the same numbers the builder uses.
    fn glass_off(o: &Opening, m: &cadcraft_doc::ArchModel) -> f64 {
        let wall = &m.walls[0];
        let (base, top) = crate::wall_span(m, wall).unwrap_or((0.0, wall.height));
        crate::openings::flat_glass(o, wall.thickness, base, top).1
    }

    /// A probe at a pane's own centre reports that pane's glass.
    fn probe_pane(scene: &Scene3d, p: &crate::opening_parts::Pane) -> Option<String> {
        probe(scene, cadcraft_geom::Vec3::new(p.centre[0], p.centre[1], p.centre[2])).map(|h| h.part.to_string())
    }

    #[test]
    fn a_double_hung_has_two_stacked_panes_and_a_meeting_rail() {
        let m = model();
        let o = window("double-hung", 1.2, 1.5, 0.9, WindowOperation::DoubleHung);
        let scene = scene_with(&m, o.clone());

        // Both sashes merge into one `window-sash` mesh and one `window-glass` mesh.
        let sash_count = scene.meshes.iter().filter(|x| x.material == "window-sash").count();
        assert_eq!(sash_count, 1, "expected 1 merged sash mesh, got {}", sash_count);
        let glass_count = scene.meshes.iter().filter(|x| x.material == "window-glass").count();
        assert_eq!(glass_count, 1, "expected 1 merged glass mesh, got {}", glass_count);

        // Two stacked panes: the lower on today's glass plane, the upper on the outer track.
        let panes = crate::opening_parts::panes(&m, &o);
        assert_eq!(panes.len(), 2, "a double-hung carries two sashes");
        let (lower, upper) = (panes[0], panes[1]);
        let off = glass_off(&o, &m);
        assert!((lower.centre[1] - off).abs() < 1e-9, "lower sash left today's plane: {}", lower.centre[1]);
        assert!((upper.centre[1] - (off - TRACK)).abs() < 1e-9, "upper sash is not one track out: {}", upper.centre[1]);

        // The meeting rail: each sash's rail towards the mid-height, `MEMBER` wide, both at it.
        let mid = o.sill + o.height / 2.0;
        assert!((lower.centre[2] + lower.height / 2.0 + MEMBER - mid).abs() < 1e-9, "lower meeting rail at {}", lower.centre[2]);
        assert!((upper.centre[2] - upper.height / 2.0 - MEMBER - mid).abs() < 1e-9, "upper meeting rail at {}", upper.centre[2]);

        assert_eq!(probe_pane(&scene, &lower).as_deref(), Some("glass"), "lower sash pane");
        assert_eq!(probe_pane(&scene, &upper).as_deref(), Some("glass"), "upper sash pane");
    }

    #[test]
    fn a_single_hung_fixes_the_light_above_its_sash() {
        let m = model();
        let hung = crate::sash::build(
            &window("single-hung", 1.2, 1.5, 0.9, WindowOperation::SingleHung),
            &GlassRect::new(-0.55, 0.55, 0.95, 2.35),
            "window",
            0.0,
        );
        let double = crate::sash::build(
            &window("double-hung", 1.2, 1.5, 0.9, WindowOperation::DoubleHung),
            &GlassRect::new(-0.55, 0.55, 0.95, 2.35),
            "window",
            0.0,
        );

        // One sash (the lower one) and one fixed light: two panes either way.
        assert_eq!(hung.1.len(), 2, "a single-hung carries a sash and a fixed light");
        assert_eq!(hung.1.iter().filter(|p| p.width > 1.0).count(), 1, "the fixed light takes no members");
        assert!(
            hung.1[1].width > double.1[1].width,
            "the fixed light is wider than a double-hung's upper sash pane: {} vs {}",
            hung.1[1].width,
            double.1[1].width
        );
        // The single sash keeps its four members; a double-hung has twice as many.
        let members = |v: &Vec<SashBox>| v.iter().filter(|b| b.material == "window-sash").count();
        assert_eq!(members(&hung.0), 4, "a single-hung carries one sash of four members");
        assert_eq!(members(&double.0), 8, "a double-hung carries two sashes");
    }

    #[test]
    fn a_slider_has_a_meeting_stile_and_two_tracks() {
        let m = model();
        let o = window("slider", 1.8, 1.5, 0.9, WindowOperation::Slider);
        let scene = scene_with(&m, o.clone());

        let sash_count = scene.meshes.iter().filter(|x| x.material == "window-sash").count();
        assert_eq!(sash_count, 1, "expected 1 merged sash mesh, got {}", sash_count);

        // Two sashes side by side: the one nearer the wall's START keeps today's glass plane and
        // the other runs on the inner track, `TRACK` apart in depth.
        let panes = crate::opening_parts::panes(&m, &o);
        assert_eq!(panes.len(), 2, "a slider carries two sashes");
        let (left, right) = (panes[0], panes[1]);
        let off = glass_off(&o, &m);
        assert!(left.centre[0] < right.centre[0], "the sash nearer the wall start is first");
        assert!((left.centre[1] - off).abs() < 1e-9, "left sash left today's plane: {}", left.centre[1]);
        assert!((right.centre[1] - (off + TRACK)).abs() < 1e-9, "right sash is not one track in: {}", right.centre[1]);

        // Meeting stile: each sash's stile towards the centre line, `MEMBER` wide, both at it. The
        // glass rectangle is centred on the opening's centre line, so both stiles meet there.
        assert!((left.centre[0] - o.offset + left.width / 2.0 + MEMBER).abs() < 1e-9, "left meeting stile");
        assert!((right.centre[0] - o.offset - right.width / 2.0 - MEMBER).abs() < 1e-9, "right meeting stile");

        assert_eq!(probe_pane(&scene, &left).as_deref(), Some("glass"), "left sash pane");
        assert_eq!(probe_pane(&scene, &right).as_deref(), Some("glass"), "right sash pane");
    }

    #[test]
    fn a_two_panel_casement_has_a_mullion() {
        let m = model();
        let o = window_with_sashes("casement", 1.2, 1.5, 0.9, WindowOperation::Casement, 2);
        let scene = scene_with(&m, o);

        let mullion = scene.meshes.iter().find(|x| x.material == "window-mullion");
        assert!(mullion.is_some(), "expected a mullion for a two-panel casement");

        let sash_count = scene.meshes.iter().filter(|x| x.material == "window-sash").count();
        assert!(sash_count >= 1, "expected sash meshes");
    }

    #[test]
    fn a_picture_window_has_one_pane_and_no_sash() {
        let m = model();
        let o = window("picture", 1.2, 1.5, 0.9, WindowOperation::Picture);
        let scene = scene_with(&m, o.clone());

        let sash_count = scene.meshes.iter().filter(|x| x.material == "window-sash").count();
        assert_eq!(sash_count, 0, "picture window should have no sash members");

        let glass_count = scene.meshes.iter().filter(|x| x.material == "window-glass").count();
        assert_eq!(glass_count, 1, "expected 1 glass mesh");

        // Its glass reaches the frame line, so a picture window is wider than a fixed one.
        let wide = crate::opening_parts::panes(&m, &o);
        let fixed = crate::opening_parts::panes(&m, &window("fixed", 1.2, 1.5, 0.9, WindowOperation::Fixed));
        assert_eq!(wide.len(), 1);
        assert_eq!(fixed.len(), 1);
        assert!(wide[0].width > fixed[0].width, "the picture window's glass is wider: {} vs {}", wide[0].width, fixed[0].width);
    }

    #[test]
    fn grilles_stay_inside_each_pane() {
        let m = model();
        let mut o = window("double-hung", 1.2, 1.5, 0.9, WindowOperation::DoubleHung);
        o.grille = Some(Grille { across: 2, down: 2, top_only: false, ..Default::default() });
        let scene = scene_with(&m, o);

        let grille = scene.meshes.iter().find(|x| x.material == "window-grille");
        assert!(grille.is_some(), "expected grille mesh");

        let glass = scene.meshes.iter().find(|x| x.material == "window-glass");
        assert!(glass.is_some(), "expected glass mesh");

        let g = grille.unwrap();
        let gl = glass.unwrap();
        let g_min_x = gl.positions.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        let g_max_x = gl.positions.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
        let g_min_z = gl.positions.iter().map(|p| p[2]).fold(f32::INFINITY, f32::min);
        let g_max_z = gl.positions.iter().map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);

        for p in &g.positions {
            assert!(p[0] >= g_min_x - 1e-3 && p[0] <= g_max_x + 1e-3, "grille x out of bounds: {}", p[0]);
            assert!(p[2] >= g_min_z - 1e-3 && p[2] <= g_max_z + 1e-3, "grille z out of bounds: {}", p[2]);
        }
    }

    /// A window built by a command carries no stored `window_type`; the operation must come from
    /// [`Opening::opening_type`], which infers it from the style, so an untyped window and the same
    /// window read back from a drawing build identically (decision: handle chaining).
    #[test]
    fn an_untyped_window_builds_the_sashes_its_style_names() {
        let m = model();
        let typed = window("double-hung", 1.2, 1.5, 0.9, WindowOperation::DoubleHung);
        let mut untyped = typed.clone();
        untyped.window_type = None;
        assert!(untyped.window_type.is_none(), "the command-built window stores no type");

        let (a_boxes, a_panes) = crate::sash::build(&typed, &GlassRect::new(-0.6, 0.6, 0.95, 2.35), "window", 0.0);
        let (b_boxes, b_panes) = crate::sash::build(&untyped, &GlassRect::new(-0.6, 0.6, 0.95, 2.35), "window", 0.0);
        assert_eq!(a_boxes.len(), b_boxes.len(), "an untyped double-hung builds the same members");
        assert_eq!(a_panes.len(), b_panes.len(), "an untyped double-hung carries the same panes");
        for (a, b) in a_panes.iter().zip(&b_panes) {
            assert_eq!(a, b, "an untyped double-hung pane differs from the typed one");
        }

        let scene = scene_with(&m, untyped.clone());
        assert_eq!(scene.meshes.iter().filter(|x| x.material == "window-sash").count(), 1, "the sash members are built");
        let panes = crate::opening_parts::panes(&m, &untyped);
        assert_eq!(panes.len(), 2, "a double-hung by style carries two panes");
    }

    /// An awning or hopper is a casement family panel: the type's `sashes` decides how many panels
    /// the glass is split into, whatever its width.
    #[test]
    fn an_awning_and_a_hopper_split_by_their_sash_count() {
        for op in [WindowOperation::Awning, WindowOperation::Hopper] {
            let style = if op == WindowOperation::Awning { "awning" } else { "hopper" };
            let m = model();
            let two = window_with_sashes(style, 2.4, 1.5, 0.9, op, 2);
            let scene = scene_with(&m, two.clone());
            let panes = crate::opening_parts::panes(&m, &two);
            assert_eq!(panes.len(), 2, "{style} splits its glass by the type's sashes");
            assert!(panes[0].centre[0] < panes[1].centre[0], "{style} panels are side by side");
            for p in &panes {
                assert_eq!(p.centre[1], panes[0].centre[1], "{style} panels share one glass plane");
                assert_eq!(probe_pane(&scene, p).as_deref(), Some("glass"), "{style} panel is glass");
            }
            assert!(scene.meshes.iter().any(|x| x.material == "window-mullion"), "{style} carries a mullion");

            let one = window_with_sashes(style, 0.9, 1.5, 0.9, op, 1);
            let narrow = scene_with(&m, one.clone());
            let n_panes = crate::opening_parts::panes(&m, &one);
            assert_eq!(n_panes.len(), 1, "{style} keeps one panel for one sash");
            assert!(!narrow.meshes.iter().any(|x| x.material == "window-mullion"), "{style} has no mullion for one panel");
        }
    }

    /// An awning or a hopper splits its glass by the type's `sashes` and never by its width: two
    /// sashes cut a wide glass side by side with a mullion between them, and one sash keeps the whole
    /// glass whether it is narrow or wide.
    #[test]
    fn an_awning_and_a_hopper_split_wide_glass_and_not_narrow() {
        for op in [WindowOperation::Awning, WindowOperation::Hopper] {
            let style = if op == WindowOperation::Awning { "awning" } else { "hopper" };
            let m = model();
            let glass = GlassRect::new(-1.15, 1.15, 0.95, 2.35);

            // Two sashes on the wide glass: two panels side by side and one mullion between them.
            let wide = window_with_sashes(style, 2.4, 1.4, 0.95, op, 2);
            let scene = scene_with(&m, wide.clone());
            let (boxes, panes) = crate::sash::build(&wide, &glass, "window", 0.0);
            assert_eq!(panes.len(), 2, "{style} splits its wide glass into two panels");
            assert_eq!(panes[0].centre_z, panes[1].centre_z, "{style} panels are side by side");
            assert!(panes[0].centre_u < panes[1].centre_u, "{style} panels run along the wall");
            assert_eq!(boxes.iter().filter(|b| b.material == "window-mullion").count(), 1, "{style} carries one mullion");
            let reported = crate::opening_parts::panes(&m, &wide);
            assert_eq!(reported.len(), 2, "{style} reports two panes");
            for p in &reported {
                assert_eq!(probe_pane(&scene, p).as_deref(), Some("glass"), "{style} panel is glass");
            }

            // One sash: the same wide glass stays one panel, so the count is the type's data and not
            // the width, and a narrow glass keeps one panel of its own.
            let wide_one = window_with_sashes(style, 2.4, 1.4, 0.95, op, 1);
            let (wide_one_boxes, one_panes) = crate::sash::build(&wide_one, &glass, "window", 0.0);
            assert_eq!(one_panes.len(), 1, "{style} keeps one panel for one sash at any width");
            assert!(!wide_one_boxes.iter().any(|b| b.material == "window-mullion"), "{style} has no mullion for one panel");
            assert!(one_panes[0].width > panes[0].width, "the one-sash {style} takes the whole glass");

            let narrow = window_with_sashes(style, 0.9, 1.4, 0.95, op, 1);
            let (narrow_boxes, narrow_panes) = crate::sash::build(&narrow, &GlassRect::new(-0.4, 0.4, 0.95, 2.35), "window", 0.0);
            assert_eq!(narrow_panes.len(), 1, "{style} keeps one panel for narrow glass");
            assert!(!narrow_boxes.iter().any(|b| b.material == "window-mullion"), "{style} has no mullion for one panel");
        }
    }

    /// A window that opens carries one panel per sash of its type, whatever the glass is wide: the
    /// panel count is the type's data, so a wide one-sash casement is not cut in two.
    #[test]
    fn a_one_sash_casement_has_one_pane_at_any_width() {
        let m = model();
        for width in [0.8, 1.0, 1.2, 2.4, 3.6] {
            let o = window_with_sashes("casement", width, 1.5, 0.9, WindowOperation::Casement, 1);
            let scene = scene_with(&m, o.clone());
            let glass = GlassRect::new(-width / 2.0 + 0.05, width / 2.0 - 0.05, 0.95, 2.35);
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.0);
            assert!(!boxes.iter().any(|b| b.material == "window-mullion"), "a {width} m casement with one sash carries no mullion");
            assert_eq!(panes.len(), 1, "a {width} m casement with one sash carries one pane");
            let reported = crate::opening_parts::panes(&m, &o);
            assert_eq!(reported.len(), 1, "the {width} m casement reports one pane");
            assert_eq!(probe_pane(&scene, &reported[0]).as_deref(), Some("glass"), "the one pane of the {width} m casement is glass");
        }
    }

    /// Two sashes at 1.2 m — the unit phase-31 check 02 places — give two panes and one mullion
    /// between them, and both panes probe as glass.
    #[test]
    fn a_two_sash_casement_has_two_panes_and_a_mullion() {
        let m = model();
        let o = window_with_sashes("casement", 1.2, 1.5, 0.9, WindowOperation::Casement, 2);
        let scene = scene_with(&m, o.clone());
        let reported = crate::opening_parts::panes(&m, &o);
        assert_eq!(reported.len(), 2, "two sashes, two panes");
        assert!(reported[0].centre[0] < reported[1].centre[0], "the two panels are side by side");
        for p in &reported {
            assert_eq!(probe_pane(&scene, p).as_deref(), Some("glass"), "each pane is glass");
        }

        let glass = GlassRect::new(-0.55, 0.55, 0.95, 2.35);
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.0);
        let mullions = boxes.iter().filter(|b| b.material == "window-mullion").count();
        assert_eq!(mullions, 1, "one mullion between two panels");
        assert_eq!(panes.len(), 2, "one pane per panel");
        let m = boxes.iter().find(|b| b.material == "window-mullion");
        assert!(m.is_some(), "the mullion is built");
        assert!((m.map(|b| b.u1 - b.u0).unwrap_or(0.0) - MULLION_W).abs() < 1e-12, "the mullion is mullion-wide");
    }

    /// Three sashes give three panes and two mullions: the count is the type's data, so a three-sash
    /// awning is not split in two by a width rule.
    #[test]
    fn a_three_sash_awning_has_three_panes() {
        let m = model();
        let o = window_with_sashes("awning", 2.4, 1.5, 0.9, WindowOperation::Awning, 3);
        let scene = scene_with(&m, o.clone());
        let reported = crate::opening_parts::panes(&m, &o);
        assert_eq!(reported.len(), 3, "three sashes, three panes");
        for p in &reported {
            assert_eq!(probe_pane(&scene, p).as_deref(), Some("glass"), "each pane is glass");
        }

        let glass = GlassRect::new(-1.15, 1.15, 0.95, 2.35);
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.0);
        let mullions = boxes.iter().filter(|b| b.material == "window-mullion").count();
        assert_eq!(mullions, 2, "two mullions between three panels");
        assert_eq!(panes.len(), 3, "one pane per panel");
    }

    /// The width no longer decides the split. At the widths that used to mark the boundary — just
    /// below it, exactly at it and just above it — a one-sash casement keeps one panel and a two-sash
    /// one splits into two panels with a mullion, so the type's `sashes` is the only input.
    #[test]
    fn the_casement_panel_split_takes_strictly_above_the_split_width() {
        let m = model();
        for width in [0.98, 1.0, 1.02, 1.2, 2.4] {
            let glass = GlassRect::new(-width / 2.0 + 0.05, width / 2.0 - 0.05, 0.95, 2.35);

            let one = window_with_sashes("casement", width, 1.4, 0.95, WindowOperation::Casement, 1);
            let (one_boxes, one_panes) = crate::sash::build(&one, &glass, "window", 0.0);
            assert_eq!(one_panes.len(), 1, "a {width} m one-sash casement keeps one panel");
            assert!(!one_boxes.iter().any(|b| b.material == "window-mullion"), "a {width} m one-sash casement carries no mullion");

            let two = window_with_sashes("casement", width, 1.4, 0.95, WindowOperation::Casement, 2);
            let (two_boxes, two_panes) = crate::sash::build(&two, &glass, "window", 0.0);
            assert_eq!(two_panes.len(), 2, "a {width} m two-sash casement splits into two panels");
            assert!(two_panes[0].centre_u < two_panes[1].centre_u, "the {width} m panels are side by side");
            assert_eq!(two_boxes.iter().filter(|b| b.material == "window-mullion").count(), 1, "the {width} m unit carries one mullion");

            let scene = scene_with(&m, two.clone());
            let reported = crate::opening_parts::panes(&m, &two);
            assert_eq!(reported.len(), 2, "the {width} m unit reports two panes");
            for p in &reported {
                assert_eq!(probe_pane(&scene, p).as_deref(), Some("glass"), "each {width} m panel is glass");
            }
        }
    }

    /// A single-hung's upper light is fixed, so its pane is wider than a double-hung's upper sash
    /// pane: the two styles are told apart by geometry, and the member count says the same.
    #[test]
    fn a_single_hung_carries_one_sash_and_one_fixed_light() {
        let glass = GlassRect::new(-0.55, 0.55, 0.95, 2.35);
        let hung = crate::sash::build(&window("single-hung", 1.2, 1.5, 0.9, WindowOperation::SingleHung), &glass, "window", 0.0);
        let double = crate::sash::build(&window("double-hung", 1.2, 1.5, 0.9, WindowOperation::DoubleHung), &glass, "window", 0.0);
        assert_eq!(hung.1.len(), 2, "a single-hung carries a sash and a fixed light");
        assert_eq!(double.1.len(), 2, "a double-hung carries two sashes");
        let members = |v: &Vec<SashBox>| v.iter().filter(|b| b.material == "window-sash").count();
        assert_eq!(members(&hung.0), 4, "one sash of four members");
        assert_eq!(members(&double.0), 8, "two sashes of four members");
        assert!(hung.1[1].width >= double.1[1].width, "the fixed light takes no members");
        for (i, p) in hung.1.iter().enumerate() {
            assert!(p.centre_z.is_finite() && p.centre_u.is_finite(), "pane {i} is finite");
            assert!(p.height > 0.0 && p.width > 0.0, "pane {i} has a real area");
        }
    }

    /// Hostile glass rectangles give no members and no panes rather than degenerate boxes: a zero or
    /// non-finite pane must be dropped, never emitted as an overlapping or non-finite solid.
    #[test]
    fn hostile_glass_rectangles_build_nothing() {
        let cases = [
            ("zero height", GlassRect::new(-0.55, 0.55, 1.0, 1.0)),
            ("zero width", GlassRect::new(1.0, 1.0, 1.0, 2.0)),
            ("inverted", GlassRect::new(0.55, -0.55, 2.35, 0.95)),
            ("nan", GlassRect::new(f64::NAN, 0.55, 0.95, 2.35)),
            ("infinite", GlassRect::new(-0.55, f64::INFINITY, 0.95, 2.35)),
            ("members wider than the glass", GlassRect::new(-0.02, 0.02, 0.95, 2.35)),
        ];
        for (name, g) in &cases {
            for op in [WindowOperation::DoubleHung, WindowOperation::Slider, WindowOperation::Casement, WindowOperation::Fixed] {
                let (boxes, pane_list) = crate::sash::build(&window("window", 1.2, 1.5, 0.9, op), g, "window", 0.0);
                for b in &boxes {
                    assert!(
                        (b.u1 - b.u0).is_finite() && (b.z1 - b.z0).is_finite(),
                        "{name} {op:?} emitted a degenerate member {}-{}",
                        b.u1 - b.u0,
                        b.z1 - b.z0
                    );
                }
                for p in &pane_list {
                    assert!(p.width.is_finite() && p.height.is_finite() && p.width > 0.0 && p.height > 0.0, "{name} {op:?} pane");
                }
            }
        }
    }

    #[test]
    fn window_meshes_are_closed() {
        let m = model();
        let o = window("double-hung", 1.2, 1.5, 0.9, WindowOperation::DoubleHung);
        let scene = scene_with(&m, o);

        for mesh in &scene.meshes {
            if mesh.material.starts_with("window-") {
                assert!(mesh.is_manifold(), "window mesh {} is not closed", mesh.material);
            }
        }
    }

    /// The spec's meeting rail: the lower sash's top rail and the upper sash's bottom rail are both
    /// at the unit's mid-height, which the two reported panes say in numbers (each pane stops
    /// `MEMBER` short of it, because its meeting rail sits between it and the mid-height).
    #[test]
    fn the_two_hung_sashes_meet_at_the_units_mid_height() {
        let glass = GlassRect::new(-0.55, 0.55, 0.95, 2.35);
        let mid = (glass.z0 + glass.z1) / 2.0;
        let (boxes, panes) = crate::sash::build(&window("double-hung", 1.2, 1.5, 0.9, WindowOperation::DoubleHung), &glass, "window", 0.0);
        assert_eq!(panes.len(), 2, "a double-hung carries two sashes");
        let (lower, upper) = (panes[0], panes[1]);
        assert!((lower.centre_z + lower.height / 2.0 + MEMBER - mid).abs() < 1e-9, "lower meeting rail at {}", lower.centre_z);
        assert!((upper.centre_z - upper.height / 2.0 - MEMBER - mid).abs() < 1e-9, "upper meeting rail at {}", upper.centre_z);
        // The rails themselves meet there: a rail of each sash ends or starts at the mid-height.
        let meeting =
            |z0: f64, z1: f64| boxes.iter().filter(|b| b.material == "window-sash" && (b.z0 - z0).abs() < 1e-9 && (b.z1 - z1).abs() < 1e-9).count();
        assert!(meeting(mid - MEMBER, mid) >= 1, "the lower sash has a top rail under the mid-height");
        assert!(meeting(mid, mid + MEMBER) >= 1, "the upper sash has a bottom rail over the mid-height");
    }

    /// A style text outside [`SASH_STYLES`] names no operation, so the window glazes as one plain
    /// pane whatever the stored type says — and the same style with no stored type builds the same
    /// plain pane, which is what keeps a command-built window and a loaded one identical.
    #[test]
    fn an_unknown_style_builds_a_plain_pane_whatever_the_type_says() {
        let glass = GlassRect::new(-0.55, 0.55, 0.95, 2.35);
        let mut typed = window("kitchen window", 1.2, 1.5, 0.9, WindowOperation::DoubleHung);
        let (boxes, panes) = crate::sash::build(&typed, &glass, "window", 0.0);
        assert!(!boxes.iter().any(|b| b.material == "window-sash"), "a style that names no operation builds no members");
        assert_eq!(panes.len(), 1, "one plain pane");
        assert_eq!(
            panes[0],
            SashPane { centre_u: 0.0, centre_z: (glass.z0 + glass.z1) / 2.0, width: glass.u1 - glass.u0, height: glass.z1 - glass.z0, off: 0.0 }
        );

        typed.window_type = None;
        let (b_boxes, b_panes) = crate::sash::build(&typed, &glass, "window", 0.0);
        assert_eq!(b_boxes.len(), boxes.len(), "the same style stores no type either");
        assert_eq!(b_panes, panes);
    }

    /// A stored window type decides the operation for every style the sash table recognises, so a
    /// command-built unit and a loaded unit of the same type build identically.
    #[test]
    fn a_stored_operation_drives_every_known_sash_style() {
        let glass = GlassRect::new(-0.6, 0.6, 1.0, 2.4);
        let styles = [
            ("single-hung", WindowOperation::SingleHung),
            ("double-hung", WindowOperation::DoubleHung),
            ("slider", WindowOperation::Slider),
            ("casement", WindowOperation::Casement),
            ("awning", WindowOperation::Awning),
            ("hopper", WindowOperation::Hopper),
            ("fixed", WindowOperation::Fixed),
            ("picture", WindowOperation::Picture),
        ];
        for (style, operation) in styles {
            let typed = window(style, 1.2, 1.4, 1.0, operation);
            let mut untyped = typed.clone();
            untyped.window_type = None;
            let (typed_boxes, typed_panes) = crate::sash::build(&typed, &glass, "window", 0.02);
            let (untyped_boxes, untyped_panes) = crate::sash::build(&untyped, &glass, "window", 0.02);
            assert_eq!(typed_boxes, untyped_boxes, "{style} boxes differ from the stored type");
            assert_eq!(typed_panes, untyped_panes, "{style} panes differ from the stored type");
        }
    }

    /// A picture window widens its glass by the frame width only when that width is usable; hostile
    /// frame widths leave the supplied rectangle untouched rather than poisoning the pane.
    #[test]
    fn picture_glass_widens_only_for_a_usable_frame_width() {
        let glass = GlassRect::new(-0.4, 0.4, 1.0, 2.0);
        let mut o = window("picture", 1.0, 1.0, 1.0, WindowOperation::Picture);
        o.frame_width = f64::NAN;
        assert_eq!(picture_glass(&o, &glass), glass);

        o.frame_width = 0.05;
        let widened = picture_glass(&o, &glass);
        assert_eq!(widened, GlassRect::new(-0.45, 0.45, 0.95, 2.05));

        o.frame_width = -0.05;
        assert_eq!(picture_glass(&o, &glass), glass);
    }

    /// A picture window glazes edge to edge, but a frame width that cannot widen it (NaN, infinite,
    /// zero or negative) leaves the glass rectangle exactly as it came: widening it with such a
    /// value would poison the pane and every box built from it.
    #[test]
    fn a_picture_window_keeps_the_glass_it_was_given_when_the_frame_width_is_hostile() {
        let glass = GlassRect::new(-0.55, 0.55, 0.95, 2.35);
        for fw in [f64::NAN, f64::INFINITY, 0.0, -0.05] {
            let mut o = window("picture", 1.2, 1.5, 0.9, WindowOperation::Picture);
            o.frame_width = fw;
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.0);
            assert_eq!(panes.len(), 1, "{fw} frame width");
            assert!(panes[0].width.is_finite() && panes[0].width > 0.0, "{fw} frame width pane");
            assert!(panes[0].height.is_finite() && panes[0].height > 0.0, "{fw} frame width pane");
            for b in &boxes {
                assert!(b.u0.is_finite() && b.u1.is_finite() && b.z0.is_finite() && b.z1.is_finite(), "{fw} frame width box");
            }
        }
        let mut o = window("picture", 1.2, 1.5, 0.9, WindowOperation::Picture);
        o.frame_width = 0.05;
        let (_, panes) = crate::sash::build(&o, &glass, "window", 0.0);
        assert!((panes[0].width - (glass.u1 - glass.u0 + 0.1)).abs() < 1e-12, "the glass reaches the frame line");
    }

    /// A hung window whose glass is shorter than twice the member width has no pane in either
    /// sash: the stiles and rails would overlap, so neither sash contributes a member or a pane.
    #[test]
    fn a_hung_window_too_short_for_its_members_builds_nothing() {
        let glass = GlassRect::new(-0.55, 0.55, 1.0, 1.08);
        for style in ["double-hung", "single-hung"] {
            let o = window(style, 1.2, 0.08, 1.0, WindowOperation::DoubleHung);
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.0);
            assert!(boxes.is_empty(), "{style} built members around an unusable pane: {boxes:?}");
            assert!(panes.is_empty(), "{style} reported a pane it cannot glaze");
        }
    }

    /// The mullion of a wide casement spans the whole glass, is `MULLION_W` wide, runs the full
    /// frame depth on the glass plane, and leaves two usable panels either side of it.
    #[test]
    fn a_casement_mullion_spans_the_glass_over_the_full_frame_depth() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        let o = window_with_sashes("casement", 2.4, 1.4, 0.95, WindowOperation::Casement, 2);
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
        let mullion = boxes.iter().find(|b| b.material == "window-mullion").expect("a wide casement carries a mullion");
        assert!((mullion.u1 - mullion.u0 - MULLION_W).abs() < 1e-12, "mullion width: {}", mullion.u1 - mullion.u0);
        assert!((mullion.z0 - glass.z0).abs() < 1e-12 && (mullion.z1 - glass.z1).abs() < 1e-12, "the mullion spans the glass");
        assert!((mullion.depth - o.frame_depth).abs() < 1e-12, "mullion depth: {}", mullion.depth);
        assert!((mullion.off - 0.02).abs() < 1e-12, "mullion plane: {}", mullion.off);
        assert_eq!(panes.len(), 2, "one pane per panel");
        for p in &panes {
            assert!(p.width < (glass.u1 - glass.u0) / 2.0, "a panel pane stays inside its half: {}", p.width);
            assert!(p.height < glass.z1 - glass.z0, "the pane stays inside the glass height: {}", p.height);
        }
    }

    /// A casement-family window of one sash keeps one panel whatever its glass is wide, so it must
    /// not gain a mullion or a second pane.
    #[test]
    fn a_narrow_casement_family_window_has_no_mullion() {
        let glass = GlassRect::new(-0.4, 0.4, 1.0, 2.0);
        for op in [WindowOperation::Casement, WindowOperation::Awning, WindowOperation::Hopper] {
            let (boxes, panes) = crate::sash::build(&window_with_sashes("casement", 0.8, 1.0, 1.0, op, 1), &glass, "window", 0.0);
            assert!(!boxes.iter().any(|b| b.material == "window-mullion"), "{op:?} added a mullion to narrow glass");
            assert_eq!(panes.len(), 1, "{op:?} kept one panel for narrow glass");
        }
    }

    /// A picture window's glass reaches the frame line on every side, so the reported pane is the
    /// glass rectangle grown by the frame width up, down and both sides.
    #[test]
    fn a_picture_window_glass_reaches_the_frame_line_on_every_side() {
        let glass = GlassRect::new(-0.55, 0.55, 0.95, 2.35);
        let mut o = window("picture", 1.2, 1.4, 0.9, WindowOperation::Picture);
        o.frame_width = 0.05;
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.0);
        assert_eq!(panes.len(), 1);
        let p = panes[0];
        let fw = o.frame_width;
        assert!((p.width - (glass.u1 - glass.u0 + 2.0 * fw)).abs() < 1e-12, "pane width: {}", p.width);
        assert!((p.height - (glass.z1 - glass.z0 + 2.0 * fw)).abs() < 1e-12, "pane height: {}", p.height);
        assert!(p.centre_u.abs() < 1e-12, "the pane stays on the centre line: {}", p.centre_u);
        assert!(((p.centre_z - (glass.z0 + glass.z1) / 2.0).abs()) < 1e-12, "the pane stays on the mid-height");
        assert!(!boxes.iter().any(|b| b.material == "window-sash"), "a picture window has no sash members");
        assert!(boxes.iter().any(|b| b.material == "window-glass"), "the picture window is glazed");
    }

    #[test]
    fn a_fixed_window_with_a_grille_keeps_one_pane_and_grille_boxes() {
        let mut o = window("fixed", 1.2, 1.5, 0.9, WindowOperation::Fixed);
        o.grille = Some(Grille { across: 2, down: 2, top_only: false, ..Default::default() });
        let (boxes, panes) = crate::sash::build(&o, &GlassRect::new(-0.55, 0.55, 0.95, 2.35), "window", 0.02);
        assert_eq!(panes.len(), 1, "fixed glass is one pane");
        assert!(boxes.iter().any(|b| b.material == "window-grille"), "fixed glass carries its grille");
        assert!(boxes.iter().any(|b| b.material == "window-glass"), "fixed glass is glazed");
        assert!(!boxes.iter().any(|b| b.material == "window-sash"), "fixed glass has no sash members");
    }

    /// A mullion is built at the full frame depth, so a hostile frame depth must not leak a poisoned
    /// member descriptor into the opening builder.
    #[test]
    fn a_mullion_is_not_built_with_a_hostile_frame_depth() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        for depth in [f64::NAN, f64::INFINITY, 0.0, -0.1] {
            let mut o = window_with_sashes("casement", 2.4, 1.4, 0.95, WindowOperation::Casement, 2);
            o.frame_depth = depth;
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
            assert!(!boxes.iter().any(|b| b.material == "window-mullion"), "{depth} frame depth built a mullion");
            for b in &boxes {
                assert!(b.depth.is_finite() && b.depth > 0.0, "{depth} frame depth member {b:?}");
            }
            assert_eq!(panes.len(), 2, "{depth} frame depth keeps both panels");
        }

        let mut o = window_with_sashes("casement", 2.4, 1.4, 0.95, WindowOperation::Casement, 2);
        o.frame_depth = 0.1;
        let (boxes, _) = crate::sash::build(&o, &glass, "window", 0.02);
        assert!(boxes.iter().any(|b| b.material == "window-mullion"), "a usable frame depth carries the mullion");
    }

    /// A window shows as many panes as it reports sashes, whatever its style: a slider's meet on two tracks in turn,
    /// a hung window's stand in units of two, and the others have a mullion between them.
    #[test]
    fn every_style_draws_the_sashes_it_reports() {
        let glass = GlassRect::new(-1.5, 1.5, 0.95, 2.35);
        for (style, op, sashes, mullions) in [
            ("slider", WindowOperation::Slider, 3, 0),
            ("slider", WindowOperation::Slider, 4, 0),
            ("double-hung", WindowOperation::DoubleHung, 4, 1),
            ("single-hung", WindowOperation::SingleHung, 6, 2),
            ("casement", WindowOperation::Casement, 3, 2),
            ("fixed", WindowOperation::Fixed, 3, 2),
            ("picture", WindowOperation::Picture, 2, 1),
        ] {
            let o = window_with_sashes(style, 3.0, 1.4, 0.95, op, sashes);
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
            let count = |m: &str| boxes.iter().filter(|b| b.material == m).count();
            assert_eq!((panes.len(), count("window-glass")), (sashes as usize, sashes as usize), "{style} {sashes}");
            assert_eq!(count("window-mullion"), mullions, "{style} {sashes}");
            for (i, a) in panes.iter().enumerate() {
                assert!((a.width - panes[0].width).abs() < 2.0 * MEMBER + MULLION_W, "{style}: equal lights: {panes:?}");
                for b in &panes[i + 1..] {
                    let apart = (a.centre_u - b.centre_u).abs() >= (a.width + b.width) / 2.0
                        || (a.centre_z - b.centre_z).abs() >= (a.height + b.height) / 2.0;
                    assert!(apart, "{style}: panes overlap: {a:?} {b:?}");
                }
            }
            if style == "slider" {
                assert!(panes.windows(2).all(|p| (p[0].off - p[1].off).abs() > 0.04), "neighbours run on two tracks");
            }
            if style == "single-hung" {
                assert_eq!(count("window-sash"), 4 * 3, "three lower sashes under three fixed lights");
            }
        }
    }

    /// Every member and pane a sash unit reports stays inside the glass rectangle it was given.
    #[test]
    fn every_sash_member_and_pane_stays_inside_the_glass_it_was_given() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        let eps = 1e-12;
        let ops = [
            WindowOperation::SingleHung,
            WindowOperation::DoubleHung,
            WindowOperation::Slider,
            WindowOperation::Casement,
            WindowOperation::Awning,
            WindowOperation::Hopper,
            WindowOperation::Fixed,
            WindowOperation::Picture,
        ];
        for op in ops {
            let mut o = window("window", 2.4, 1.4, 0.95, op);
            o.frame_width = 0.0;
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
            assert!(!boxes.is_empty(), "{op:?} built no members");
            assert!(!panes.is_empty(), "{op:?} reported no panes");
            for b in &boxes {
                assert!(b.u1 > b.u0 && b.z1 > b.z0 && b.depth > 0.0, "{op:?} member has no extent: {b:?}");
                assert!(b.u0 >= glass.u0 - eps && b.u1 <= glass.u1 + eps, "{op:?} member leaves the glass along the wall: {b:?}");
                assert!(b.z0 >= glass.z0 - eps && b.z1 <= glass.z1 + eps, "{op:?} member leaves the glass vertically: {b:?}");
            }
            for p in &panes {
                let (u0, u1) = (p.centre_u - p.width / 2.0, p.centre_u + p.width / 2.0);
                let (z0, z1) = (p.centre_z - p.height / 2.0, p.centre_z + p.height / 2.0);
                assert!(p.width > 0.0 && p.height > 0.0, "{op:?} pane has no area");
                assert!(u0 >= glass.u0 - eps && u1 <= glass.u1 + eps, "{op:?} pane leaves the glass along the wall: {p:?}");
                assert!(z0 >= glass.z0 - eps && z1 <= glass.z1 + eps, "{op:?} pane leaves the glass vertically: {p:?}");
            }
        }
    }

    /// A top-only grille is built per pane, so every bar stays in the upper half of the pane it
    /// belongs to rather than crossing a meeting rail into the other sash.
    #[test]
    fn a_top_only_grille_stays_in_the_upper_half_of_each_hung_pane() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        let mut o = window("double-hung", 2.4, 1.4, 0.95, WindowOperation::DoubleHung);
        o.grille = Some(Grille { across: 2, down: 2, top_only: true, ..Default::default() });
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.0);
        let bars: Vec<&SashBox> = boxes.iter().filter(|b| b.material == "window-grille").collect();
        assert!(!bars.is_empty(), "a grille carries bars");
        assert_eq!(panes.len(), 2, "a double-hung carries two panes");
        for b in &bars {
            let inside = panes.iter().any(|p| {
                b.u0 >= p.centre_u - p.width / 2.0 - 1e-12
                    && b.u1 <= p.centre_u + p.width / 2.0 + 1e-12
                    && b.z0 >= p.centre_z - 1e-12
                    && b.z1 <= p.centre_z + p.height / 2.0 + 1e-12
            });
            assert!(inside, "a top-only grille bar left the upper half of its pane: {b:?}");
        }
    }

    #[test]
    fn a_casement_mullion_does_not_create_a_third_pane() {
        let o = window_with_sashes("casement", 2.4, 1.5, 0.9, WindowOperation::Casement, 2);
        let (boxes, panes) = crate::sash::build(&o, &GlassRect::new(-1.15, 1.15, 0.95, 2.35), "window", 0.01);
        assert_eq!(panes.len(), 2, "two panels, two panes");
        assert!(boxes.iter().any(|b| b.material == "window-mullion"), "wide casement carries a mullion");
        for p in &panes {
            assert!(p.width > 0.0 && p.height > 0.0, "every casement pane has area");
            assert!(p.centre_u.is_finite() && p.centre_z.is_finite(), "every casement pane is finite");
        }
    }

    /// An awning and a hopper are the casement family: given the same glass they build the same
    /// members on the same plane and report the same panes, so the two styles cannot drift apart.
    #[test]
    fn an_awning_and_a_hopper_build_the_same_members_and_panes() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        let awning = crate::sash::build(&window("awning", 2.4, 1.4, 0.95, WindowOperation::Awning), &glass, "window", 0.02);
        let hopper = crate::sash::build(&window("hopper", 2.4, 1.4, 0.95, WindowOperation::Hopper), &glass, "window", 0.02);
        assert_eq!(awning.0, hopper.0, "an awning and a hopper build the same members");
        assert_eq!(awning.1, hopper.1, "an awning and a hopper report the same panes");
    }

    /// The panel rectangles a hung or a sliding unit splits out of its glass: the two sashes meet at
    /// the unit's mid-height (or centre line), each on its own track, and both keep the glass's other
    /// edges. These are the numbers the meeting rail and the meeting stile are built from.
    #[test]
    fn the_sashes_of_a_hung_or_slider_unit_split_the_glass_at_the_unit_centre() {
        let glass = GlassRect::new(-0.6, 0.6, 1.0, 2.4);
        let off = 0.02;

        let hung = panels(&window("double-hung", 1.2, 1.4, 1.0, WindowOperation::DoubleHung), &glass, off);
        assert_eq!(hung.len(), 2, "a hung unit carries two sashes");
        let mid = (glass.z0 + glass.z1) / 2.0;
        assert_eq!(hung[0].rect, GlassRect::new(glass.u0, glass.u1, glass.z0, mid), "lower sash");
        assert_eq!(hung[1].rect, GlassRect::new(glass.u0, glass.u1, mid, glass.z1), "upper sash");
        assert!((hung[0].off - off).abs() < 1e-12, "the lower sash keeps today's plane");
        assert!((hung[1].off - (off - TRACK)).abs() < 1e-12, "the upper sash rides the outer track");

        let wmid = (glass.u0 + glass.u1) / 2.0;
        let slider = panels(&window("slider", 1.2, 1.4, 1.0, WindowOperation::Slider), &glass, off);
        assert_eq!(slider.len(), 2, "a slider carries two sashes");
        assert_eq!(slider[0].rect, GlassRect::new(glass.u0, wmid, glass.z0, glass.z1), "the sash nearer the wall start");
        assert_eq!(slider[1].rect, GlassRect::new(wmid, glass.u1, glass.z0, glass.z1), "the other sash");
        assert!((slider[0].off - off).abs() < 1e-12, "the near sash keeps today's plane");
        assert!((slider[1].off - (off + TRACK)).abs() < 1e-12, "the other sash runs on the inner track");
    }

    /// A slider whose glass is no wider than twice the member width leaves neither panel room for a
    /// pane: the unit builds no member and no pane rather than boxes that overlap themselves.
    #[test]
    fn a_slider_with_no_room_for_its_stiles_builds_nothing() {
        let glass = GlassRect::new(-MEMBER, MEMBER, 0.0, 1.4);
        let (boxes, panes) = crate::sash::build(&window("slider", 0.1, 1.4, 0.0, WindowOperation::Slider), &glass, "window", 0.0);
        assert!(boxes.is_empty(), "no members without room for them: {boxes:?}");
        assert!(panes.is_empty(), "no pane without room for one");
    }

    /// A glass rectangle far larger than any real window still gives finite members and panes with a
    /// real area, so a hostile size can never leak a non-finite or degenerate solid into the scene.
    #[test]
    fn a_huge_glass_rectangle_builds_finite_members_and_panes() {
        let glass = GlassRect::new(-0.5e6, 0.5e6, 0.0, 1.0e6);
        for op in [WindowOperation::DoubleHung, WindowOperation::Slider, WindowOperation::Casement, WindowOperation::Awning] {
            let (boxes, panes) = crate::sash::build(&window("window", 1.0e6, 1.0e6, 0.0, op), &glass, "window", 0.02);
            assert!(!boxes.is_empty(), "{op:?} built no members");
            for b in &boxes {
                assert!(
                    b.u0.is_finite() && b.u1.is_finite() && b.z0.is_finite() && b.z1.is_finite() && b.depth.is_finite() && b.off.is_finite(),
                    "{op:?} member {b:?}"
                );
                assert!(b.u1 > b.u0 && b.z1 > b.z0 && b.depth > 0.0, "{op:?} member has no extent: {b:?}");
            }
            for p in &panes {
                assert!(p.centre_u.is_finite() && p.centre_z.is_finite() && p.width.is_finite() && p.height.is_finite(), "{op:?} pane");
                assert!(p.width > 0.0 && p.height > 0.0, "{op:?} pane has no area");
            }
        }
    }

    /// A sash exactly twice the member width leaves no pane for its stiles and rails, so the unit
    /// carries neither member nor pane rather than four overlapping boxes around nothing.
    #[test]
    fn a_sash_exactly_the_size_of_its_members_builds_nothing() {
        let glass = GlassRect::new(-MEMBER, MEMBER, 0.0, 1.4);
        let (boxes, panes) = crate::sash::build(&window("casement", 0.1, 1.4, 0.0, WindowOperation::Casement), &glass, "window", 0.0);
        assert!(boxes.is_empty(), "no members without room for them: {boxes:?}");
        assert!(panes.is_empty(), "no pane without room for one");
    }

    /// The panel count is the type's `sashes` and nothing else: a wide glass with one sash stays one
    /// panel, and a count past the maximum is clamped to nine rather than refused.
    #[test]
    fn the_panel_count_follows_the_type_and_is_clamped() {
        let glass = GlassRect::new(-2.0, 2.0, 1.0, 2.4);
        let (boxes, panes) = crate::sash::build(&window_with_sashes("casement", 4.0, 1.4, 1.0, WindowOperation::Casement, 1), &glass, "window", 0.0);
        assert!(!boxes.iter().any(|b| b.material == "window-mullion"), "one sash carries no mullion");
        assert_eq!(panes.len(), 1, "one sash is one panel whatever the width");

        let (boxes, panes) = crate::sash::build(&window_with_sashes("casement", 4.0, 1.4, 1.0, WindowOperation::Casement, 12), &glass, "window", 0.0);
        let mullions = boxes.iter().filter(|b| b.material == "window-mullion").count();
        assert_eq!(mullions, 8, "a count past the maximum is clamped to nine panels");
        assert_eq!(panes.len(), 9, "one pane per clamped panel");
        for p in &panes {
            assert!(p.width > 0.0 && p.height > 0.0, "every clamped panel keeps a pane of a real area");
        }
    }

    /// A picture window glazes edge to edge only when its frame width can widen it. At zero, a
    /// negative, a NaN or an infinite frame width its glass is exactly the fixed window's, so the
    /// two styles build the same pane and neither emits a sash member.
    #[test]
    fn a_picture_window_with_no_usable_frame_width_glazes_what_a_fixed_window_glazes() {
        let glass = GlassRect::new(-0.55, 0.55, 0.95, 2.35);
        for fw in [0.0, -0.05, f64::NAN, f64::INFINITY] {
            let mut o = window("picture", 1.2, 1.5, 0.9, WindowOperation::Picture);
            o.frame_width = fw;
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.0);
            assert_eq!(panes.len(), 1, "{fw} frame width");
            assert!((panes[0].width - (glass.u1 - glass.u0)).abs() < 1e-12, "{fw} frame width pane width: {}", panes[0].width);
            assert!((panes[0].height - (glass.z1 - glass.z0)).abs() < 1e-12, "{fw} frame width pane height: {}", panes[0].height);
            assert!(!boxes.iter().any(|b| b.material == "window-sash"), "{fw} frame width: no sash members");
            assert!(boxes.iter().any(|b| b.material == "window-glass"), "{fw} frame width: the glass is built");
        }
    }

    /// Every pane a hung or a sliding unit reports stays inside the glass rectangle it was given,
    /// and neither unit carries a mullion: the panels are split at the unit's centre, not divided
    /// into columns.
    #[test]
    fn a_hung_and_a_slider_keep_every_pane_inside_the_glass_it_was_given() {
        let glass = GlassRect::new(-0.6, 0.6, 1.0, 2.4);
        for (style, op) in [("double-hung", WindowOperation::DoubleHung), ("slider", WindowOperation::Slider)] {
            let (boxes, panes) = crate::sash::build(&window(style, 1.2, 1.4, 1.0, op), &glass, "window", 0.02);
            assert_eq!(panes.len(), 2, "{style} carries two panes");
            for p in &panes {
                let (u0, u1) = (p.centre_u - p.width / 2.0, p.centre_u + p.width / 2.0);
                let (z0, z1) = (p.centre_z - p.height / 2.0, p.centre_z + p.height / 2.0);
                assert!(p.width <= glass.u1 - glass.u0 + 1e-12, "{style} pane is wider than its glass");
                assert!(p.height <= glass.z1 - glass.z0 + 1e-12, "{style} pane is taller than its glass");
                assert!(u0 >= glass.u0 - 1e-12 && u1 <= glass.u1 + 1e-12, "{style} pane leaves the glass along the wall: {u0}..{u1}");
                assert!(z0 >= glass.z0 - 1e-12 && z1 <= glass.z1 + 1e-12, "{style} pane leaves the glass vertically: {z0}..{z1}");
            }
            assert!(!boxes.iter().any(|b| b.material == "window-mullion"), "{style} carries no mullion");
        }
    }

    /// A grille is built per pane, so every bar stays inside the pane it was built for: no bar runs
    /// into the meeting rail, the meeting stile or past the glass of its own panel.
    #[test]
    fn every_grille_bar_stays_inside_the_pane_it_was_built_for() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        let mut o = window_with_sashes("casement", 2.4, 1.4, 0.95, WindowOperation::Casement, 2);
        o.grille = Some(Grille { across: 3, down: 3, top_only: false, ..Default::default() });
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.01);
        let bars: Vec<&SashBox> = boxes.iter().filter(|b| b.material == "window-grille").collect();
        assert!(!bars.is_empty(), "a grille carries bars");
        assert_eq!(panes.len(), 2, "one pane per panel");
        for b in &bars {
            let inside = panes.iter().any(|p| {
                b.u0 >= p.centre_u - p.width / 2.0 - 1e-12
                    && b.u1 <= p.centre_u + p.width / 2.0 + 1e-12
                    && b.z0 >= p.centre_z - p.height / 2.0 - 1e-12
                    && b.z1 <= p.centre_z + p.height / 2.0 + 1e-12
            });
            assert!(inside, "a grille bar left its pane: {b:?}");
        }
    }

    /// A casement family unit split into nine panels on glass too narrow to hold them leaves no
    /// member, no pane and no mullion: the usable-area filter drops every panel, and a mullion with
    /// no glass between it would be a member floating over nothing.
    #[test]
    fn a_nine_sash_unit_on_narrow_glass_carries_no_mullion() {
        let glass = GlassRect::new(-0.2, 0.2, 0.95, 2.35);
        let o = window_with_sashes("casement", 0.4, 1.4, 0.95, WindowOperation::Casement, 9);
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.0);
        assert!(panes.is_empty(), "no panel keeps glass at nine sashes on 0.4 m: {panes:?}");
        assert!(!boxes.iter().any(|b| b.material == "window-mullion"), "a mullion was built with no panel to divide");
        assert!(!boxes.iter().any(|b| b.material == "window-sash"), "no sash members without a pane");
    }

    /// `sashes: 0` is not a reading the type table produces, but hostile data carries it: the unit
    /// reads as one panel of the whole glass, with no mullion and one pane.
    #[test]
    fn a_zero_sash_count_reads_as_one_panel() {
        let glass = GlassRect::new(-0.55, 0.55, 0.95, 2.35);
        let one = panel_count(&window_with_sashes("casement", 1.1, 1.4, 0.95, WindowOperation::Casement, 0));
        assert_eq!(one, 1, "a zero sash count is one panel");
        assert!(
            mullion_us(&window_with_sashes("casement", 1.1, 1.4, 0.95, WindowOperation::Casement, 0), &glass).is_empty(),
            "one panel carries no mullion"
        );

        let (boxes, panes) = crate::sash::build(&window_with_sashes("casement", 1.1, 1.4, 0.95, WindowOperation::Casement, 0), &glass, "window", 0.0);
        assert_eq!(panes.len(), 1, "one panel is one pane");
        assert!(!boxes.iter().any(|b| b.material == "window-mullion"), "one panel carries no mullion box");
        assert!(panes[0].width > 0.0 && panes[0].height > 0.0, "the single panel has a real area");
    }

    /// The split geometry: every internal boundary of an `n`-sash unit carries a mullion, and each
    /// panel stops half a mullion width short of its neighbours, so the mullion fits exactly between
    /// them with no overlap on either side.
    #[test]
    fn every_panel_stops_half_a_mullion_short_of_its_neighbour() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        let step = (glass.u1 - glass.u0) / 3.0;
        for i in 1..3 {
            let b = glass.u0 + step * i as f64;
            let (left, right) = (b - MULLION_W / 2.0, b + MULLION_W / 2.0);
            let o = window_with_sashes("casement", 2.4, 1.4, 0.95, WindowOperation::Awning, 3);
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.0);
            assert_eq!(boxes.iter().filter(|x| x.material == "window-mullion").count(), 2, "two internal boundaries");
            assert_eq!(panes.len(), 3, "one pane per panel");
            // The panels reach the glass edges; their panes stop the member width inside them.
            let panels = panels_of(&o, &glass, 0.0);
            assert_eq!(panels.len(), 3, "one panel per sash");
            assert!((panels[0].rect.u0 - glass.u0).abs() < 1e-9, "the first panel starts at the glass's left edge");
            assert!((panels[2].rect.u1 - glass.u1).abs() < 1e-9, "the last panel ends at the glass's right edge");
            let first = &panes[0];
            assert!(
                (first.centre_u - first.width / 2.0 - (glass.u0 + MEMBER)).abs() < 1e-9,
                "the first pane stops one member inside its panel: {}",
                first.centre_u - first.width / 2.0
            );
            let last = &panes[2];
            assert!(
                (last.centre_u + last.width / 2.0 - (glass.u1 - MEMBER)).abs() < 1e-9,
                "the last pane stops one member inside its panel: {}",
                last.centre_u + last.width / 2.0
            );
            assert!(first.width > 0.0 && last.width > 0.0, "every panel keeps glass of a real width");
            // Every member stays inside the glass it was cut from.
            for b in &boxes {
                assert!(b.u0 >= glass.u0 - 1e-9 && b.u1 <= glass.u1 + 1e-9, "a member leaves the glass: {b:?}");
            }
            // A stile is a member that spans the whole glass height. One that does not stand on a
            // glass edge belongs to an inner panel face, so it sits on that face's mullion line: the
            // stile is matched against every boundary, since a panel's inner stile belongs to the
            // boundary beside it and not to the one this loop happens to be on.
            let boundaries: Vec<f64> = (1..3).map(|k| glass.u0 + step * k as f64).collect();
            let stile = |x: &SashBox| (x.z0 - glass.z0).abs() < 1e-9 && (x.z1 - glass.z1).abs() < 1e-9;
            for s in &boxes {
                if s.material == "window-sash" && stile(s) && s.u0 > glass.u0 + 1e-9 && s.u1 < glass.u1 - 1e-9 {
                    let on_face = boundaries.iter().any(|&k| {
                        let (l, r) = (k - MULLION_W / 2.0, k + MULLION_W / 2.0);
                        (s.u0 - l).abs() < 1e-9 || (s.u1 - l).abs() < 1e-9 || (s.u0 - r).abs() < 1e-9 || (s.u1 - r).abs() < 1e-9
                    });
                    assert!(on_face, "an inner stile sits off its mullion face: {s:?}");
                }
            }
            // And every mullion face carries a stile from one side or the other.
            for i in 1..3 {
                let on_face = |e: f64| boxes.iter().any(|x| x.material == "window-sash" && ((x.u0 - e).abs() < 1e-9 || (x.u1 - e).abs() < 1e-9));
                assert!(on_face(left) || on_face(right), "no stile sits on the mullion faces at {left}..{right} (boundary {i})");
            }
        }
        assert!((step * 3.0 - (glass.u1 - glass.u0)).abs() < 1e-12, "the panels span the glass");
    }

    /// The clamp's upper bound: nine panels are built with eight mullions between them, and a count
    /// past the bound (ten) clamps to the same unit, so the two cannot drift apart.
    #[test]
    fn nine_panels_are_the_clamp_bound_and_ten_clamps_to_the_same_unit() {
        let glass = GlassRect::new(-2.0, 2.0, 0.95, 2.35);
        let nine = window_with_sashes("casement", 4.0, 1.4, 0.95, WindowOperation::Casement, 9);
        let ten = window_with_sashes("casement", 4.0, 1.4, 0.95, WindowOperation::Casement, 10);
        let (nine_boxes, nine_panes) = crate::sash::build(&nine, &glass, "window", 0.0);
        let (ten_boxes, ten_panes) = crate::sash::build(&ten, &glass, "window", 0.0);
        assert_eq!(nine_panes.len(), 9, "nine sashes are nine panels");
        assert_eq!(nine_boxes.iter().filter(|b| b.material == "window-mullion").count(), 8, "eight mullions between nine panels");
        assert_eq!(ten_boxes, nine_boxes, "a count past the bound builds the clamped unit");
        assert_eq!(ten_panes, nine_panes, "a count past the bound reports the clamped panes");
        for p in &nine_panes {
            assert!(p.width > 0.0 && p.height > 0.0 && p.width.is_finite(), "every clamped panel keeps a pane of a real area");
        }
    }

    /// An inverted glass rectangle is degenerate, not merely zero-sized: no member and no pane is
    /// built, and in particular no mullion with its edges the wrong way round.
    #[test]
    fn an_inverted_glass_rectangle_builds_no_member_and_no_pane() {
        let glass = GlassRect::new(0.55, -0.55, 2.35, 0.95);
        for op in [WindowOperation::Casement, WindowOperation::Awning, WindowOperation::Hopper, WindowOperation::DoubleHung] {
            let o = window_with_sashes("casement", 2.4, 1.4, 0.95, op, 3);
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.0);
            assert!(boxes.is_empty(), "{op:?} built members from an inverted glass rectangle: {boxes:?}");
            assert!(panes.is_empty(), "{op:?} reported a pane from an inverted glass rectangle");
        }
    }

    /// A casement-family unit on huge glass keeps the invariants at nine panels: every member and
    /// pane is finite with a real extent, and all of them stay inside the glass it was given.
    #[test]
    fn nine_panels_on_huge_glass_stay_finite_and_inside_the_glass() {
        let glass = GlassRect::new(-1.0e6, 1.0e6, 0.0, 1.0e6);
        let o = window_with_sashes("casement", 2.0e6, 1.0e6, 0.0, WindowOperation::Casement, 9);
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
        assert_eq!(panes.len(), 9, "nine panels on huge glass");
        let eps = 1e-6 * (1.0 + glass.u1.abs());
        for b in &boxes {
            assert!(
                b.u0.is_finite() && b.u1.is_finite() && b.z0.is_finite() && b.z1.is_finite() && b.off.is_finite() && b.depth.is_finite(),
                "member {b:?} is not finite"
            );
            assert!(b.u1 > b.u0 && b.z1 > b.z0 && b.depth > 0.0, "member {b:?} has no extent");
            assert!(b.u0 >= glass.u0 - eps && b.u1 <= glass.u1 + eps, "member {b:?} leaves the glass along the wall");
            assert!(b.z0 >= glass.z0 - eps && b.z1 <= glass.z1 + eps, "member {b:?} leaves the glass vertically");
        }
        for p in &panes {
            let (u0, u1) = (p.centre_u - p.width / 2.0, p.centre_u + p.width / 2.0);
            assert!(p.width > 0.0 && p.height > 0.0, "pane {p:?} has no area");
            assert!(u0 >= glass.u0 - eps && u1 <= glass.u1 + eps, "pane {p:?} leaves the glass along the wall");
        }
    }

    /// A non-finite glass offset poisons no coordinate of a casement-family unit: every member and
    /// pane the builder emits stays finite, and the panel count still follows the type.
    #[test]
    fn a_non_finite_glass_offset_poisons_no_member_or_pane() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        for off in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let o = window_with_sashes("hopper", 2.4, 1.4, 0.95, WindowOperation::Hopper, 2);
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", off);
            assert_eq!(panel_count(&o), 2, "the panel count follows the type whatever the glass plane");
            assert!(boxes.is_empty(), "{off} glass plane built a member: {boxes:?}");
            assert!(panes.is_empty(), "{off} glass plane built a pane: {panes:?}");
        }

        // A finite glass plane still builds every panel it was given, even one at the largest
        // magnitude a finite number can carry: `f64::NEG_INFINITY + 1e300` is NaN, not a plane, so
        // the plane this part of the test tries is `f64::MIN` and it is checked to be finite.
        let off = f64::MIN;
        assert!(off.is_finite(), "the glass plane this round tries is finite");
        let o = window_with_sashes("hopper", 2.4, 1.4, 0.95, WindowOperation::Hopper, 2);
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", off);
        assert_eq!(panes.len(), 2, "a finite glass plane keeps both panels");
        for b in &boxes {
            assert!(b.u0.is_finite() && b.u1.is_finite() && b.z0.is_finite() && b.z1.is_finite(), "finite glass plane member {b:?}");
            assert!(b.off == off, "a finite glass plane keeps its own plane: {b:?}");
        }
        for p in &panes {
            assert!(p.off == off && p.width > 0.0 && p.height > 0.0, "a finite glass plane keeps both panes of a real area");
        }
    }

    /// The panel columns of an `n`-sash unit: every panel is inside the glass and on the glass
    /// plane, the outer ones reach the glass edges, every neighbour pair leaves exactly a mullion
    /// between them, and every panel spans the glass height — for every count a type may carry.
    #[test]
    fn every_panel_of_an_n_sash_unit_stays_inside_the_glass_on_its_plane() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        let off = 0.02;
        for n in 1..=9u32 {
            let o = window_with_sashes("casement", 2.4, 1.4, 0.95, WindowOperation::Casement, n);
            assert_eq!(panel_count(&o), n as usize, "{n} sashes read as {n} panels");
            let panels = panels_of(&o, &glass, off);
            assert_eq!(panels.len(), n as usize, "{n} sashes give {n} panels");
            assert!((panels[0].rect.u0 - glass.u0).abs() < 1e-9, "{n} sashes: the first panel starts at the glass edge");
            assert!((panels[n as usize - 1].rect.u1 - glass.u1).abs() < 1e-9, "{n} sashes: the last panel ends at the glass edge");
            for (i, p) in panels.iter().enumerate() {
                assert!((p.off - off).abs() < 1e-9, "{n} sashes panel {i} left the glass plane");
                assert!(p.rect.u1 > p.rect.u0, "{n} sashes panel {i} has no width: {p:?}");
                assert!(p.rect.u0 >= glass.u0 - 1e-9 && p.rect.u1 <= glass.u1 + 1e-9, "{n} sashes panel {i} leaves the glass: {p:?}");
                assert!((p.rect.z0 - glass.z0).abs() < 1e-9 && (p.rect.z1 - glass.z1).abs() < 1e-9, "{n} sashes panel {i} leaves the glass height");
                if i > 0 {
                    let gap = p.rect.u0 - panels[i - 1].rect.u1;
                    assert!((gap - MULLION_W).abs() < 1e-9, "{n} sashes: the pair {i} leaves no mullion gap: {gap}");
                    assert!(panel_has_room(&p.rect), "{n} sashes panel {i} has no room for its members: {p:?}");
                }
            }
        }
    }

    /// A casement-family unit whose glass is too narrow for the panels' own stiles and rails builds
    /// no member, no pane and no mullion: a mullion needs a panel with room for its members, not
    /// merely a sliver of area.
    #[test]
    fn a_mullion_needs_a_panel_with_room_for_its_members_not_merely_area() {
        for width in [0.1f64, 0.2, 0.4] {
            let glass = GlassRect::new(-width / 2.0, width / 2.0, 0.95, 2.35);
            let o = window_with_sashes("casement", width, 1.4, 0.95, WindowOperation::Casement, 9);
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
            assert!(panes.is_empty(), "{width} m glass keeps no pane at nine sashes: {panes:?}");
            assert!(!boxes.iter().any(|b| b.material == "window-mullion"), "{width} m glass built a mullion with no panel to divide: {boxes:?}");
            assert!(!boxes.iter().any(|b| b.material == "window-sash"), "{width} m glass built a sash member with no pane");
        }
    }

    /// Every pane a casement-family unit builds is the glass of its own panel column: centred on it,
    /// inside it by the member width, and on the panel's glass plane.
    #[test]
    fn every_pane_of_a_casement_unit_is_the_glass_of_its_own_panel_column() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        let off = 0.02;
        for n in [2usize, 3, 5] {
            let o = window_with_sashes("casement", 2.4, 1.4, 0.95, WindowOperation::Casement, n as u32);
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", off);
            assert_eq!(panes.len(), n, "{n} sashes give {n} panes");
            let panels = panels_of(&o, &glass, off);
            assert_eq!(panels.len(), n, "{n} sashes give {n} panels");
            for (i, (p, col)) in panes.iter().zip(&panels).enumerate() {
                assert!((p.off - off).abs() < 1e-12, "{n} sashes pane {i} left the glass plane");
                assert!(p.centre_u.is_finite() && p.centre_z.is_finite(), "{n} sashes pane {i} is finite");
                let (u0, u1) = (p.centre_u - p.width / 2.0, p.centre_u + p.width / 2.0);
                assert!(u0 >= col.rect.u0 - 1e-12 && u1 <= col.rect.u1 + 1e-12, "{n} sashes pane {i} leaves its column: {p:?}");
                assert!((p.centre_u - (col.rect.u0 + col.rect.u1) / 2.0).abs() < 1e-12, "{n} sashes pane {i} is not centred on its column");
                assert!((p.centre_z - (col.rect.z0 + col.rect.z1) / 2.0).abs() < 1e-12, "{n} sashes pane {i} is not centred in the glass height");
            }
            assert_eq!(boxes.iter().filter(|b| b.material == "window-mullion").count(), n - 1, "{n} sashes carry {n} minus 1 mullions");
        }
    }

    /// A stored count that a hung or a sliding window cannot have is drawn as the nearest one it can: pairs of sashes
    /// with a mullion between the pairs, or two to four sashes on their tracks with none.
    #[test]
    fn a_hung_and_a_slider_draw_only_the_sashes_they_can_have() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        for (style, op, sashes, drawn, mullions) in [
            ("double-hung", WindowOperation::DoubleHung, 1u32, 2, 0),
            ("double-hung", WindowOperation::DoubleHung, 3, 2, 0),
            ("double-hung", WindowOperation::DoubleHung, 9, 8, 3),
            ("slider", WindowOperation::Slider, 1, 2, 0),
            ("slider", WindowOperation::Slider, 3, 3, 0),
            ("slider", WindowOperation::Slider, 9, 4, 0),
        ] {
            let o = window_with_sashes(style, 2.4, 1.4, 0.95, op, sashes);
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.0);
            assert_eq!(panes.len(), drawn, "{style} {sashes}");
            assert_eq!(boxes.iter().filter(|b| b.material == "window-mullion").count(), mullions, "{style} {sashes}");
        }
    }

    /// The panel columns are cut by the type's `sashes` alone: three panels whatever the glass width,
    /// the outer ones reaching the glass edges and each inner face leaving exactly a mullion between
    /// neighbours, straddling the column boundary.
    #[test]
    fn panels_of_splits_by_sashes_alone_and_leaves_a_mullion_gap_between_neighbours() {
        let glass = GlassRect::new(-0.6, 0.6, 1.0, 2.4);
        let three = panels_of(&window_with_sashes("casement", 0.2, 1.4, 1.0, WindowOperation::Casement, 3), &glass, 0.02);
        assert_eq!(three.len(), 3, "three sashes are three panels whatever the glass width");
        let (first, middle, last) = (&three[0], &three[1], &three[2]);
        assert!((first.rect.u0 - glass.u0).abs() < 1e-12, "the first panel starts at the glass edge: {}", first.rect.u0);
        assert!((last.rect.u1 - glass.u1).abs() < 1e-12, "the last panel ends at the glass edge: {}", last.rect.u1);
        for p in &three {
            assert!(p.rect.u0 >= glass.u0 - 1e-12 && p.rect.u1 <= glass.u1 + 1e-12, "a panel leaves the glass: {p:?}");
            assert!((p.off - 0.02).abs() < 1e-12, "a panel left the glass plane: {}", p.off);
        }
        let gap = middle.rect.u0 - first.rect.u1;
        assert!((gap - MULLION_W).abs() < 1e-12, "the first pair does not leave a mullion gap: {}", gap);
        let gap = last.rect.u0 - middle.rect.u1;
        assert!((gap - MULLION_W).abs() < 1e-12, "the second pair does not leave a mullion gap: {}", gap);
        // Each gap straddles its own column boundary, so the mullion sits between the panels.
        let step = (glass.u1 - glass.u0) / 3.0;
        assert!(((first.rect.u1 + middle.rect.u0) / 2.0 - (glass.u0 + step)).abs() < 1e-12, "the first mullion is not on the first boundary");
        assert!(((middle.rect.u1 + last.rect.u0) / 2.0 - (glass.u0 + 2.0 * step)).abs() < 1e-12, "the second mullion is not on the second boundary");
    }

    /// The usable-area filter is what drops a panel, not a width rule: on glass too narrow for a
    /// three-sash unit every panel still keeps some glass, so all three are kept and the mullions are
    /// emitted between them.
    #[test]
    fn the_usable_filter_keeps_three_panels_on_narrow_glass_and_drops_only_what_has_no_area() {
        let narrow = GlassRect::new(-0.2, 0.2, 0.95, 2.35);
        let o = window_with_sashes("casement", 0.4, 1.4, 0.95, WindowOperation::Casement, 3);
        let kept = panel_panels(&o, &narrow, 0.0);
        assert_eq!(kept.len(), 3, "every panel of a three-sash unit keeps some glass at 0.4 m");
        for p in &kept {
            assert!(p.rect.u1 - p.rect.u0 > 1e-9 && p.rect.z1 - p.rect.z0 > 1e-9, "a kept panel has no area: {p:?}");
        }
        assert_eq!(mullion_us(&o, &narrow).len(), 2, "two mullions between three panels");

        // A panel with no area at all — glass narrower than one column — is dropped, and the whole
        // unit is dropped when no panel keeps glass.
        let sliver = GlassRect::new(-0.001, 0.001, 0.95, 2.35);
        assert!(panel_panels(&o, &sliver, 0.0).is_empty(), "a sliver keeps no panel");
        let (boxes, panes) = crate::sash::build(&o, &sliver, "window", 0.0);
        assert!(panes.is_empty(), "a sliver reports no pane: {panes:?}");
        assert!(!boxes.iter().any(|b| b.material == "window-mullion"), "a sliver builds no mullion");
    }

    /// A count past the maximum reads the same through the document accessor and the reported panes as
    /// the bound itself, and every clamped panel probes as glass in the built scene.
    #[test]
    fn a_count_past_the_maximum_reads_the_clamp_through_the_model() {
        let m = model();
        let nine = window_with_sashes("casement", 3.0, 1.4, 1.0, WindowOperation::Casement, 9);
        let many = window_with_sashes("casement", 3.0, 1.4, 1.0, WindowOperation::Casement, 40);
        assert_eq!(panel_count(&nine), panel_count(&many), "a count past the maximum reads as the bound");
        let scene = scene_with(&m, nine.clone());

        let reported = crate::opening_parts::panes(&m, &nine);
        assert_eq!(reported.len(), 9, "nine sashes are nine panels");
        assert_eq!(crate::opening_parts::panes(&m, &many).len(), 9, "a count past the bound reports the same panels");
        for p in &reported {
            assert!(p.width > 0.0 && p.height > 0.0 && p.width.is_finite(), "every clamped panel has area: {p:?}");
            assert_eq!(probe_pane(&scene, p).as_deref(), Some("glass"), "a clamped panel probes as glass");
        }
        assert!(scene.meshes.iter().any(|x| x.material == "window-mullion"), "the clamped unit carries its mullions");
    }

    /// A casement-family unit whose glass is narrower than its own mullion insets builds nothing at
    /// all: every column is then inverted or has no room for its members, so no member, no pane and
    /// no mullion may float over a sliver of glass.
    #[test]
    fn a_casement_unit_narrower_than_its_own_mullions_builds_nothing() {
        for n in 2..=9u32 {
            for width in [0.04f64, 0.06, 0.08] {
                let glass = GlassRect::new(-width / 2.0, width / 2.0, 0.95, 2.35);
                for op in [WindowOperation::Casement, WindowOperation::Awning, WindowOperation::Hopper] {
                    let o = window_with_sashes("casement", width, 1.4, 0.95, op, n);
                    let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
                    assert!(panes.is_empty(), "{op:?} at {n} sashes on {width} m glass reported a pane: {panes:?}");
                    assert!(boxes.is_empty(), "{op:?} at {n} sashes on {width} m glass built a member: {boxes:?}");
                }
            }
        }
    }

    /// A sash count the type table never produces and hostile data can carry — `u32::MAX` — clamps to
    /// the exact unit the bound builds, so the clamp is a bound and never an overflow or a wider cut.
    #[test]
    fn a_hostile_sash_count_of_the_maximum_clamps_to_nine_panels() {
        let glass = GlassRect::new(-2.0, 2.0, 0.95, 2.35);
        let top = window_with_sashes("casement", 4.0, 1.4, 0.95, WindowOperation::Casement, u32::MAX);
        let bound = window_with_sashes("casement", 4.0, 1.4, 0.95, WindowOperation::Casement, 9);
        assert_eq!(panel_count(&top), 9, "the largest count a hostile payload carries reads as the bound");
        let (top_boxes, top_panes) = crate::sash::build(&top, &glass, "window", 0.01);
        let (bound_boxes, bound_panes) = crate::sash::build(&bound, &glass, "window", 0.01);
        assert_eq!(top_boxes, bound_boxes, "the clamped unit builds the bound's members");
        assert_eq!(top_panes, bound_panes, "the clamped unit reports the bound's panes");
        assert_eq!(top_panes.len(), 9, "nine panels of glass");
        assert_eq!(top_boxes.iter().filter(|b| b.material == "window-mullion").count(), 8, "eight mullions between nine panels");
        for p in &top_panes {
            assert!(p.width > 0.0 && p.height > 0.0 && p.width.is_finite(), "every clamped panel keeps a pane of a real area: {p:?}");
            assert!(p.centre_u.is_finite() && p.centre_z.is_finite(), "every clamped panel is finite: {p:?}");
        }
    }

    /// A mullion is built only where it belongs: one per panel boundary exactly where a panel really
    /// has room for its members, none where it has not, and every one `MULLION_W` wide, inside the
    /// glass it divides, spanning the glass's height and running the frame's own depth.
    #[test]
    fn a_mullion_never_leaves_the_glass_it_divides() {
        for n in 1..=9u32 {
            for width in [0.1f64, 0.3, 0.5, 1.2, 2.4, 4.0] {
                let glass = GlassRect::new(-width / 2.0, width / 2.0, 0.95, 2.35);
                let o = window_with_sashes("casement", width, 1.4, 0.95, WindowOperation::Casement, n);
                let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
                let mullions: Vec<&SashBox> = boxes.iter().filter(|b| b.material == "window-mullion").collect();
                let room = panels_of(&o, &glass, 0.02).iter().any(|p| panel_has_room(&p.rect));
                if room {
                    assert_eq!(mullions.len(), n as usize - 1, "{n} sashes on {width} m glass: one mullion per panel boundary, not fewer");
                } else {
                    assert!(mullions.is_empty(), "{n} sashes on {width} m glass built a mullion with no panel to divide");
                    assert!(panes.is_empty(), "{n} sashes on {width} m glass reported a pane no panel can hold");
                }
                for m in &mullions {
                    assert!((m.u1 - m.u0 - MULLION_W).abs() < 1e-12, "{n} sashes on {width} m glass: mullion width {}", m.u1 - m.u0);
                    assert!(m.u0 >= glass.u0 - 1e-12 && m.u1 <= glass.u1 + 1e-12, "{n} sashes on {width} m glass: mullion leaves the glass: {m:?}");
                    assert!(
                        (m.z0 - glass.z0).abs() < 1e-12 && (m.z1 - glass.z1).abs() < 1e-12,
                        "{n} sashes on {width} m glass: mullion does not span the glass: {m:?}"
                    );
                    assert!((m.depth - 0.1).abs() < 1e-12, "{n} sashes on {width} m glass: mullion depth {}", m.depth);
                    assert!((m.off - 0.02).abs() < 1e-12, "{n} sashes on {width} m glass: mullion left the glass plane: {m:?}");
                }
            }
        }
    }

    /// The columns of a casement-family unit are cut in order and never overlap: the first starts at
    /// the glass's left edge, the last ends at its right edge, every column sits on the glass plane,
    /// and two columns that both hold glass never reach back over one another.
    #[test]
    fn the_columns_of_a_casement_unit_are_in_order_and_never_overlap() {
        for n in 2..=9u32 {
            for width in [0.3f64, 0.5, 1.2, 4.0] {
                let glass = GlassRect::new(-width / 2.0, width / 2.0, 0.95, 2.35);
                let o = window_with_sashes("casement", width, 1.4, 0.95, WindowOperation::Casement, n);
                let cols = panels_of(&o, &glass, 0.02);
                assert_eq!(cols.len(), n as usize, "{n} columns for {n} sashes at {width} m");
                assert!((cols[0].rect.u0 - glass.u0).abs() < 1e-9, "{n} sashes at {width} m: the first column starts at the glass edge");
                assert!((cols[n as usize - 1].rect.u1 - glass.u1).abs() < 1e-9, "{n} sashes at {width} m: the last column ends at the glass edge");
                for i in 1..cols.len() {
                    assert!(cols[i].rect.u0 >= cols[i - 1].rect.u0, "{n} sashes at {width} m: column {i} starts behind the column before it");
                    let holds_glass = |r: GlassRect| r.u1 - r.u0 > 1e-9;
                    if holds_glass(cols[i - 1].rect) && holds_glass(cols[i].rect) {
                        let gap = cols[i].rect.u0 - cols[i - 1].rect.u1;
                        assert!(gap.is_finite() && gap >= -1e-9, "{n} sashes at {width} m: column {i} overlaps its neighbour: {gap}");
                    }
                }
                for c in &cols {
                    assert!(c.off == 0.02, "{n} sashes at {width} m: a column left the glass plane: {c:?}");
                    assert!(c.rect.u0.is_finite() && c.rect.u1.is_finite(), "{n} sashes at {width} m: a column is not finite: {c:?}");
                }
            }
        }
    }

    /// The stored window type decides the split whatever the opening's kind says: a door-kind opening
    /// carrying a four-sash window type is still cut into four panels with three mullions, each on its
    /// own column boundary. The type is the data the split follows; the kind names the host.
    #[test]
    fn the_stored_type_decides_the_split_whatever_the_opening_kind_says() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        let mut o = window("casement", 2.4, 1.4, 0.95, WindowOperation::Casement);
        o.kind = OpeningKind::Door;
        o.window_type = Some(WindowType { operation: WindowOperation::Casement, sashes: 4, ..Default::default() });

        assert_eq!(panel_count(&o), 4, "the stored type carries four sashes");
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
        assert_eq!(panes.len(), 4, "four sashes give four panes whatever the kind says");
        let mullions: Vec<&SashBox> = boxes.iter().filter(|b| b.material == "window-mullion").collect();
        assert_eq!(mullions.len(), 3, "three mullions between four panels");
        let step = (glass.u1 - glass.u0) / 4.0;
        for (i, m) in mullions.iter().enumerate() {
            let boundary = glass.u0 + step * (i + 1) as f64;
            assert!(((m.u0 + m.u1) / 2.0 - boundary).abs() < 1e-12, "mullion {i} is off its column boundary: {m:?}");
            assert!(m.u0 >= glass.u0 && m.u1 <= glass.u1, "mullion {i} leaves the glass: {m:?}");
        }
        for p in &panes {
            assert!(p.width > 0.0 && p.height > 0.0, "every panel of the door-kind opening keeps glass: {p:?}");
            assert!(p.centre_u.is_finite() && p.centre_z.is_finite(), "every panel of the door-kind opening is finite: {p:?}");
        }
    }

    /// A stored window type decides the split even when the style names another operation: the type is
    /// the data, so a `double-hung` style carrying a three-sash casement type cuts three panels with
    /// two mullions on the panel boundaries, and the count is never overridden by the style.
    #[test]
    fn a_stored_window_type_decides_the_split_even_when_the_style_names_another_operation() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        let mut o = window("double-hung", 2.4, 1.4, 0.95, WindowOperation::Casement);
        if let Some(w) = o.window_type.as_mut() {
            w.sashes = 3;
        }
        assert_eq!(panel_count(&o), 3, "the stored type carries three sashes");
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
        assert_eq!(panes.len(), 3, "three sashes give three panes");
        let mullions: Vec<&SashBox> = boxes.iter().filter(|b| b.material == "window-mullion").collect();
        assert_eq!(mullions.len(), 2, "two mullions between three panels");
        let step = (glass.u1 - glass.u0) / 3.0;
        for (i, m) in mullions.iter().enumerate() {
            let boundary = glass.u0 + step * (i + 1) as f64;
            assert!(((m.u0 + m.u1) / 2.0 - boundary).abs() < 1e-12, "mullion {i} is off its boundary: {m:?}");
            assert!((m.u1 - m.u0 - MULLION_W).abs() < 1e-12, "mullion {i} is not mullion wide: {m:?}");
            assert!(m.u0 > glass.u0 && m.u1 < glass.u1, "mullion {i} leaves the glass: {m:?}");
        }
        for p in &panes {
            assert!(p.width > 0.0 && p.height > 0.0, "every panel keeps glass of a real area: {p:?}");
            assert!(p.centre_u.is_finite() && p.centre_z.is_finite(), "every panel is finite: {p:?}");
        }
        assert!(panes[0].centre_u < panes[1].centre_u, "the panels run along the wall");
        assert!(panes[1].centre_u < panes[2].centre_u, "the panels are in order");
    }

    /// A style outside [`SASH_STYLES`] names no operation, so a stored type never reaches the split:
    /// an empty style and a free-text label both glaze one plain pane however many sashes the type
    /// carries, which is what keeps an older drawing's window its phase-17 shape.
    #[test]
    fn a_style_outside_the_table_stays_plain_whatever_the_stored_type_says() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        for style in ["", "kitchen window", "picture window"] {
            let mut o = window(style, 2.4, 1.4, 0.95, WindowOperation::Casement);
            if let Some(w) = o.window_type.as_mut() {
                w.sashes = 3;
            }
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
            assert_eq!(panes.len(), 1, "{style:?} glazes one plain pane");
            assert!(!boxes.iter().any(|b| b.material == "window-mullion"), "{style:?} carries no mullion");
            assert!(!boxes.iter().any(|b| b.material == "window-sash"), "{style:?} carries no sash member");
            assert_eq!(
                panes[0],
                SashPane { centre_u: 0.0, centre_z: (glass.z0 + glass.z1) / 2.0, width: glass.u1 - glass.u0, height: glass.z1 - glass.z0, off: 0.02 }
            );
        }
    }

    /// A door-kind opening carrying a window type is still split by that type: the kind names the host
    /// and never the geometry, so three sashes cut three panels with two mullions, and the panels keep
    /// the whole glass height on one plane.
    #[test]
    fn a_door_kind_stored_type_carries_its_own_sashes_and_mullions() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        let mut o = window("casement", 2.4, 1.4, 0.95, WindowOperation::Casement);
        o.kind = OpeningKind::Door;
        if let Some(w) = o.window_type.as_mut() {
            w.sashes = 3;
        }
        assert_eq!(panel_count(&o), 3, "the stored type carries three sashes whatever the kind says");
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.01);
        assert_eq!(panes.len(), 3, "three sashes give three panes whatever the kind says");
        assert_eq!(boxes.iter().filter(|b| b.material == "window-mullion").count(), 2, "two mullions between three panels");
        for p in &panes {
            assert!((p.off - 0.01).abs() < 1e-12, "every panel is on the glass plane: {p:?}");
            assert!((p.height - (glass.z1 - glass.z0 - 2.0 * MEMBER)).abs() < 1e-12, "every panel keeps the glass height inside its members: {p:?}");
        }
        let panels = panels_of(&o, &glass, 0.01);
        assert_eq!(panels.len(), 3, "three panels");
        assert!((panels[0].rect.u0 - glass.u0).abs() < 1e-12, "the first panel starts at the glass edge");
        assert!((panels[2].rect.u1 - glass.u1).abs() < 1e-12, "the last panel ends at the glass edge");
        assert!((panels[1].rect.u0 - panels[0].rect.u1 - MULLION_W).abs() < 1e-12, "the first pair leaves a mullion gap");
        assert!((panels[2].rect.u0 - panels[1].rect.u1 - MULLION_W).abs() < 1e-12, "the second pair leaves a mullion gap");
    }

    /// Glass wider than a finite number carries an infinite width: the builder's finiteness guard
    /// rejects it before any member or pane is emitted, and the mullion lines it would cut are not
    /// finite either, so nothing poisoned reaches the scene.
    #[test]
    fn glass_wider_than_a_finite_number_builds_nothing() {
        let glass = GlassRect::new(-1.0e308, 1.0e308, 0.0, 1.0);
        let o = window_with_sashes("casement", f64::MAX, 1.0, 0.0, WindowOperation::Casement, 3);
        assert_eq!(panel_count(&o), 3, "the count still follows the type whatever the glass is wide");
        for u in mullion_us(&o, &glass) {
            assert!(!u.is_finite(), "a mullion line of glass of infinite width is not finite: {u}");
        }
        let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
        assert!(boxes.is_empty(), "no member from glass of infinite width: {boxes:?}");
        assert!(panes.is_empty(), "no pane from glass of infinite width: {panes:?}");
    }

    /// Every mullion sits exactly on the boundary between its two columns: one less than the sashes,
    /// each on the glass divided at that boundary, none leaving the glass, and one pane per panel.
    #[test]
    fn every_mullion_sits_on_the_boundary_of_its_two_columns() {
        let glass = GlassRect::new(-1.2, 1.2, 0.95, 2.35);
        for n in 2..=9u32 {
            let o = window_with_sashes("hopper", 2.4, 1.4, 0.95, WindowOperation::Hopper, n);
            let (boxes, panes) = crate::sash::build(&o, &glass, "window", 0.02);
            let mullions: Vec<&SashBox> = boxes.iter().filter(|b| b.material == "window-mullion").collect();
            assert_eq!(mullions.len(), n as usize - 1, "{n} sashes carry {n} minus 1 mullions");
            assert_eq!(panes.len(), n as usize, "{n} sashes give {n} panes");
            let step = (glass.u1 - glass.u0) / n as f64;
            for (i, m) in mullions.iter().enumerate() {
                let boundary = glass.u0 + step * (i + 1) as f64;
                assert!(((m.u0 + m.u1) / 2.0 - boundary).abs() < 1e-12, "{n} sashes mullion {i} is off its boundary: {m:?}");
                assert!((m.u1 - m.u0 - MULLION_W).abs() < 1e-12, "{n} sashes mullion {i} is not mullion wide: {m:?}");
                assert!(m.u0 > glass.u0 && m.u1 < glass.u1, "{n} sashes mullion {i} leaves the glass: {m:?}");
                assert!((m.off - 0.02).abs() < 1e-12, "{n} sashes mullion {i} left the glass plane: {m:?}");
            }
        }
    }
}
