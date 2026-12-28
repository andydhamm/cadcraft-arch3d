//! Grip editing: dragging an object's grips (the points from [`EntityKind::grips`]) the way
//! AutoCAD does, plus the multi-functional grip modes (move, rotate, scale, mirror about a grip).
//!
//! The UI calls [`Session::grip_edit`]; every edit runs through a `grip.*` command so it is
//! undoable and reachable from scripts, the control channel and MCP.

use cadcraft_doc::arch::ROOM_HANDLE_OFFSET;
use cadcraft_doc::arch::{
    CONNECTION_HANDLE_OFFSET, ELECTRICAL_HANDLE_OFFSET, Opening, is_connection_handle, is_countertop_handle, is_electrical_handle,
};
use cadcraft_doc::{
    ARCH_HANDLE_BASE, ArchId, DimKind, Drawing, Entity, EntityKind, Handle, LwPolyline, OPENING_HANDLE_OFFSET, is_arch_handle, is_opening_handle,
    is_room_handle,
};
use cadcraft_geom::{Arc, EPS, Mat3, Polyline, Vec2, Vec3, norm_angle};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{EngineError, Result, Session};

/// What dragging a hot grip does (AutoCAD's grip modes, cycled with Space/Enter).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GripMode {
    /// Move the grip itself (the object's shape changes).
    #[default]
    Stretch,
    /// Move the whole object by the grip displacement.
    Move,
    /// Rotate the object about the grip; the angle is from the grip to the new point.
    Rotate,
    /// Scale the object about the grip; the factor is the distance from the grip to the new point.
    Scale,
    /// Mirror the object about the line from the grip to the new point.
    Mirror,
}

fn set_xy(p: &mut Vec3, q: Vec2) {
    p.x = q.x;
    p.y = q.y;
}

fn translated(k: &EntityKind, d: Vec2) -> EntityKind {
    let mut k = k.clone();
    k.transform(&Mat3::translate(d));
    k
}

/// What a polyline grip index refers to (matches the order of `EntityKind::grips`).
enum PolyGrip {
    Vertex(usize),
    /// Midpoint of the segment starting at this vertex.
    Mid(usize),
}

fn poly_grip(p: &LwPolyline, index: usize) -> Option<PolyGrip> {
    let n = p.vertices.len();
    // Start vertices of the non-degenerate segments, in the same order as Polyline::segments().
    let count = if p.closed { n } else { n.saturating_sub(1) };
    let mut seg_starts = Vec::with_capacity(count);
    for i in 0..count {
        let (Some(v), Some(w)) = (p.vertices.get(i), p.vertices.get((i + 1) % n.max(1))) else { continue };
        if v.p.near(w.p, EPS) && v.bulge.abs() < 1e-12 {
            continue;
        }
        seg_starts.push(i);
    }
    let mut k = 0usize;
    for i in 0..n {
        if k == index {
            return Some(PolyGrip::Vertex(i));
        }
        k += 1;
        if let Some(start) = seg_starts.get(i) {
            if k == index {
                return Some(PolyGrip::Mid(*start));
            }
            k += 1;
        }
    }
    None
}

/// The shape after dragging grip `index` to `to` (STRETCH mode). `None` when the grip does not
/// exist or the result would be degenerate.
pub fn stretch_grip(kind: &EntityKind, index: usize, to: Vec2) -> Option<EntityKind> {
    if !to.is_finite() {
        return None;
    }
    let grips = kind.grips();
    let from = *grips.get(index)?;
    let delta = to - from;
    let mut k = kind.clone();
    // The further parts of a broken table move on their own.
    if index > 0
        && let EntityKind::Table(t) = &mut k
        && let Some(b) = &mut t.breaks
    {
        let i = index - 1;
        if b.offsets.len() <= i {
            b.offsets.resize(i + 1, Vec2::ZERO);
        }
        if let Some(o) = b.offsets.get_mut(i) {
            *o += delta;
        }
        return Some(k);
    }
    match &mut k {
        EntityKind::Line(l) => match index {
            0 => set_xy(&mut l.a, to),
            1 => return Some(translated(kind, delta)),
            _ => set_xy(&mut l.b, to),
        },
        EntityKind::Point(_) | EntityKind::Text(_) | EntityKind::MText(_) | EntityKind::AttDef(_) | EntityKind::Image(_) | EntityKind::Table(_) => {
            return Some(translated(kind, delta));
        }
        EntityKind::Hatch(_) | EntityKind::Tolerance(_) => return Some(translated(kind, delta)),
        EntityKind::Circle(c) => {
            if index == 0 {
                return Some(translated(kind, delta));
            }
            let r = c.center.xy().dist(to);
            if r <= EPS {
                return None;
            }
            c.radius = r;
        }
        EntityKind::Arc(a) => {
            return stretch_arc(kind, a, index, to, delta);
        }
        EntityKind::Ellipse(e) => {
            if e.major.xy().len() <= EPS {
                return None;
            }
            if index == 0 {
                return Some(translated(kind, delta));
            }
            stretch_ellipse(e, index, to)?;
        }
        EntityKind::LwPolyline(p) => {
            stretch_polyline(p, index, to, delta)?;
        }
        EntityKind::Polyline3d(p) => set_xy(p.points.get_mut(index)?, to),
        EntityKind::Spline(sp) => {
            if sp.fit.is_empty() {
                // A closed spline's repeats of the control vertex move with it (#3566).
                let copies = sp.control_copies(index);
                if copies.is_empty() {
                    return None;
                }
                for i in copies {
                    *sp.control.get_mut(i)? = to;
                }
            } else {
                let mut fit = sp.fit.clone();
                *fit.get_mut(index)? = to;
                *sp = sp.refit(&fit, sp.closed);
            }
        }
        // Centre, base radius (and start angle), top radius.
        EntityKind::Helix(h) => match index {
            0 => return Some(translated(kind, delta)),
            1 => {
                let r = h.center.xy().dist(to);
                if r <= EPS {
                    return None;
                }
                h.base_radius = r;
                h.start_angle = h.center.xy().angle_to(to);
            }
            _ => h.top_radius = h.center.xy().dist(to),
        },
        EntityKind::Ray(r) | EntityKind::XLine(r) => {
            if index == 0 {
                return Some(translated(kind, delta));
            }
            let d = (to - r.base.xy()).normalized();
            let run = r.dir.xy().len();
            if d == Vec2::ZERO || run == 0.0 {
                return None;
            }
            // A direction grip turns the ray in plan, keeping its rise and run.
            r.dir = (d * run).to3(r.dir.z);
        }
        EntityKind::Insert(i) => {
            if index == 0 {
                return Some(translated(kind, delta));
            }
            let k = i.grip_attribs().nth(index - 1).map(|(k, _)| k)?;
            let a = i.attribs.get_mut(k)?;
            let ip = a.text.insert.xy() + delta;
            set_xy(&mut a.text.insert, ip);
            if let Some(al) = &mut a.text.align_pt {
                let q = al.xy() + delta;
                set_xy(al, q);
            }
            // A multiline attribute is drawn from its multiline text: it moves too.
            a.transform_multiline(&Mat3::translate(delta));
        }
        EntityKind::Dimension(d) => {
            match index {
                0 => set_xy(&mut d.p13, to),
                1 => set_xy(&mut d.p14, to),
                2 => {
                    set_xy(&mut d.defpt, to);
                    if matches!(d.kind, DimKind::Radius | DimKind::Diameter) {
                        d.user_text_pos = false;
                    }
                }
                _ => {
                    set_xy(&mut d.text_mid, to);
                    d.user_text_pos = true;
                }
            }
            d.block = None;
        }
        EntityKind::Leader(l) => set_xy(l.vertices.get_mut(index)?, to),
        EntityKind::MLine(m) => set_xy(&mut m.vertices.get_mut(index)?.p, to),
        EntityKind::MLeader(m) => {
            let mut idx = 0usize;
            let mut done = false;
            'outer: for l in &mut m.leaders {
                for v in l.iter_mut() {
                    if idx == index {
                        set_xy(v, to);
                        done = true;
                        break 'outer;
                    }
                    idx += 1;
                }
            }
            if !done {
                // The landing grip moves the landing and its content.
                let ld = m.landing.xy() + delta;
                set_xy(&mut m.landing, ld);
                if let Some(t) = &mut m.text {
                    let q = t.insert.xy() + delta;
                    set_xy(&mut t.insert, q);
                }
                if let Some(b) = &mut m.block {
                    let q = b.insert.xy() + delta;
                    set_xy(&mut b.insert, q);
                }
            }
        }
        EntityKind::Solid(s) | EntityKind::Trace(s) => set_xy(s.corners.get_mut(index)?, to),
        EntityKind::Face3d(f) => set_xy(f.corners.get_mut(index)?, to),
        EntityKind::PolyfaceMesh(m) => set_xy(m.vertices.get_mut(index)?, to),
        EntityKind::Region(_) => return Some(translated(kind, delta)),
        EntityKind::Viewport(v) => {
            let opposite = *grips.get((index + 2) % 4)?;
            let w = (to.x - opposite.x).abs();
            let h = (to.y - opposite.y).abs();
            if w <= EPS || h <= EPS {
                return None;
            }
            let c = to.mid(opposite);
            set_xy(&mut v.center, c);
            v.width = w;
            v.height = h;
        }
        EntityKind::Wipeout(w) => w.set_vertex(index, to)?,
        EntityKind::Unknown(_) => return None,
    }
    Some(k)
}

fn stretch_arc(kind: &EntityKind, arc: &cadcraft_doc::Arc, index: usize, to: Vec2, delta: Vec2) -> Option<EntityKind> {
    let geometry = Arc::new(arc.center.xy(), arc.radius, arc.start, arc.end);
    let (mut start, mut mid, mut end) = (geometry.start_point(), geometry.mid_point(), geometry.end_point());
    match index {
        0 => start = to,
        1 => mid = to,
        2 => end = to,
        _ => return Some(translated(kind, delta)),
    }
    let adjusted = Arc::from_3_points(start, mid, end)?;
    Some(crate::cmd::helpers::arc(&adjusted))
}

fn stretch_ellipse(ellipse: &mut cadcraft_doc::Ellipse, index: usize, to: Vec2) -> Option<()> {
    let center = ellipse.center.xy();
    let major = ellipse.major.xy();
    let major_len = major.len();
    if major_len <= EPS {
        return None;
    }
    let minor_len = major_len * ellipse.ratio;
    match index {
        1 | 3 => stretch_ellipse_major(ellipse, index, to, center, minor_len)?,
        _ => stretch_ellipse_minor(ellipse, to, center, major, major_len)?,
    }
    Some(())
}

fn stretch_ellipse_major(ellipse: &mut cadcraft_doc::Ellipse, index: usize, to: Vec2, center: Vec2, minor_len: f64) -> Option<()> {
    let axis = if index == 1 { to - center } else { center - to };
    let len = axis.len();
    if len <= EPS {
        return None;
    }
    if len >= minor_len {
        ellipse.major = axis.to3(0.0);
        ellipse.ratio = (minor_len / len).clamp(1e-9, 1.0);
    } else {
        ellipse.major = (axis.normalized().perp() * minor_len).to3(0.0);
        ellipse.ratio = (len / minor_len).clamp(1e-9, 1.0);
        shift_params(ellipse, -std::f64::consts::FRAC_PI_2);
    }
    Some(())
}

fn stretch_ellipse_minor(ellipse: &mut cadcraft_doc::Ellipse, to: Vec2, center: Vec2, major: Vec2, major_len: f64) -> Option<()> {
    let unit = major / major_len;
    let minor_len = (to - center).dot(unit.perp()).abs();
    if minor_len <= EPS {
        return None;
    }
    if minor_len <= major_len {
        ellipse.ratio = (minor_len / major_len).clamp(1e-9, 1.0);
    } else {
        ellipse.major = (unit.perp() * minor_len).to3(0.0);
        ellipse.ratio = (major_len / minor_len).clamp(1e-9, 1.0);
        shift_params(ellipse, -std::f64::consts::FRAC_PI_2);
    }
    Some(())
}

fn stretch_polyline(polyline: &mut LwPolyline, index: usize, to: Vec2, delta: Vec2) -> Option<()> {
    let count = polyline.vertices.len();
    match poly_grip(polyline, index)? {
        PolyGrip::Vertex(i) => polyline.vertices.get_mut(i)?.p = to,
        PolyGrip::Mid(i) => {
            let next = (i + 1) % count.max(1);
            let (start, end) = (polyline.vertices.get(i)?.p, polyline.vertices.get(next)?.p);
            if polyline.vertices.get(i)?.bulge.abs() > 1e-12 {
                // Arc segment: reshape through the dragged midpoint.
                polyline.vertices.get_mut(i)?.bulge = crate::cmd::curves::bulge_through(start, to, end);
            } else {
                polyline.vertices.get_mut(i)?.p = start + delta;
                polyline.vertices.get_mut(next)?.p = end + delta;
            }
        }
    }
    Some(())
}

fn shift_params(e: &mut cadcraft_doc::Ellipse, by: f64) {
    let full = (cadcraft_geom::ccw_sweep(e.start, e.end) - cadcraft_geom::TAU).abs() < 1e-9;
    if !full {
        e.start = norm_angle(e.start + by);
        e.end = norm_angle(e.end + by);
    }
}

/// A multifunctional grip option besides Stretch (the menu a polyline, line or arc grip shows).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GripAction {
    /// Polyline: insert a vertex after this vertex, or on this segment.
    AddVertex,
    /// Polyline: remove this vertex.
    RemoveVertex,
    /// Polyline: make this straight segment an arc through a picked point.
    ToArc,
    /// Polyline: make this arc segment straight.
    ToLine,
    /// Line or arc end: lengthen or shorten the object along itself.
    Lengthen,
    /// Arc midpoint: change the radius, keeping the center and angles.
    Radius,
}

impl GripAction {
    /// The command-line keyword at the hot-grip prompt.
    pub fn keyword(self) -> &'static str {
        match self {
            GripAction::AddVertex => "Add vertex",
            GripAction::RemoveVertex => "Remove vertex",
            GripAction::ToArc => "conVert to arc",
            GripAction::ToLine => "conVert to line",
            GripAction::Lengthen => "Lengthen",
            GripAction::Radius => "Radius",
        }
    }
    /// The grip menu label.
    pub fn label(self) -> &'static str {
        match self {
            GripAction::AddVertex => "Add Vertex",
            GripAction::RemoveVertex => "Remove Vertex",
            GripAction::ToArc => "Convert to Arc",
            GripAction::ToLine => "Convert to Line",
            GripAction::Lengthen => "Lengthen",
            GripAction::Radius => "Radius",
        }
    }
    /// The mode name on the command line ("** ADD VERTEX **").
    pub fn title(self) -> &'static str {
        match self {
            GripAction::AddVertex => "** ADD VERTEX **",
            GripAction::RemoveVertex => "** REMOVE VERTEX **",
            GripAction::ToArc => "** CONVERT TO ARC **",
            GripAction::ToLine => "** CONVERT TO LINE **",
            GripAction::Lengthen => "** LENGTHEN **",
            GripAction::Radius => "** RADIUS **",
        }
    }
    /// Whether the option needs a point (or value); the others act at once.
    pub fn needs_point(self) -> bool {
        !matches!(self, GripAction::RemoveVertex | GripAction::ToLine)
    }
}

/// The multifunctional options of grip `index` of `kind` (empty when it has only Stretch):
/// polyline vertices Add/Remove Vertex, polyline segment midpoints Add Vertex and Convert to
/// Arc/Line, line and arc ends Lengthen, the arc midpoint Radius.
pub fn grip_actions(kind: &EntityKind, index: usize) -> Vec<GripAction> {
    match kind {
        EntityKind::LwPolyline(p) => match poly_grip(p, index) {
            Some(PolyGrip::Vertex(_)) if p.vertices.len() > 2 => vec![GripAction::AddVertex, GripAction::RemoveVertex],
            Some(PolyGrip::Vertex(_)) => vec![GripAction::AddVertex],
            Some(PolyGrip::Mid(i)) => {
                let arc = p.vertices.get(i).is_some_and(|v| v.bulge.abs() > 1e-12);
                vec![GripAction::AddVertex, if arc { GripAction::ToLine } else { GripAction::ToArc }]
            }
            None => Vec::new(),
        },
        EntityKind::Line(_) if index == 0 || index == 2 => vec![GripAction::Lengthen],
        EntityKind::Arc(_) if index == 0 || index == 2 => vec![GripAction::Lengthen],
        EntityKind::Arc(_) if index == 1 => vec![GripAction::Radius],
        _ => Vec::new(),
    }
}

/// What to do instead when [`grip_action`] refuses, where there is something better to say than
/// that the option doesn't work: a point given to Lengthen on a vertical line.
pub(crate) fn grip_action_hint(kind: &EntityKind, index: usize, action: GripAction, to: Option<Vec2>, value: Option<f64>) -> Option<&'static str> {
    use crate::cmd::curves::{LineRun, VERTICAL_LINE};
    match (kind, action, to, value) {
        (EntityKind::Line(l), GripAction::Lengthen, Some(p), None) if p.is_finite() && grip_actions(kind, index).contains(&action) => {
            LineRun::new(l.a, l.b)?.len_to(p).is_none().then_some(VERTICAL_LINE)
        }
        _ => None,
    }
}

/// The object after the multifunctional `action` on grip `index`, with the picked point `to`
/// (Add Vertex: the new vertex; Convert to Arc: a point on the arc; Lengthen: the new end,
/// projected onto the object; Radius: a point on the new circle) or the typed `value` (Lengthen:
/// the change in length; Radius: the new radius). `None` when the option doesn't apply or the
/// result would be degenerate.
pub fn grip_action(kind: &EntityKind, index: usize, action: GripAction, to: Option<Vec2>, value: Option<f64>) -> Option<EntityKind> {
    if !grip_actions(kind, index).contains(&action) || to.is_some_and(|p| !p.is_finite()) || value.is_some_and(|v| !v.is_finite()) {
        return None;
    }
    let mut k = kind.clone();
    match (&mut k, action) {
        (EntityKind::LwPolyline(p), GripAction::AddVertex) => {
            let to = to?;
            let at = match poly_grip(p, index)? {
                PolyGrip::Vertex(i) | PolyGrip::Mid(i) => i,
            };
            if at >= p.vertices.len() {
                return None;
            }
            let v = p.vertices.get_mut(at)?;
            // The segment is split in two straight ones.
            v.bulge = 0.0;
            let nv = cadcraft_geom::PolyVertex { p: to, bulge: 0.0, ..*v };
            p.vertices.insert(at + 1, nv);
        }
        (EntityKind::LwPolyline(p), GripAction::RemoveVertex) => {
            let PolyGrip::Vertex(i) = poly_grip(p, index)? else { return None };
            if p.vertices.len() <= 2 || i >= p.vertices.len() {
                return None;
            }
            p.vertices.remove(i);
            // The segment into the removed vertex now runs to the next one: straight.
            let n = p.vertices.len();
            let prev = if i == 0 { if p.closed { n - 1 } else { return Some(k) } } else { i - 1 };
            p.vertices.get_mut(prev)?.bulge = 0.0;
        }
        (EntityKind::LwPolyline(p), GripAction::ToArc) => {
            let PolyGrip::Mid(i) = poly_grip(p, index)? else { return None };
            let j = (i + 1) % p.vertices.len().max(1);
            let (a, b) = (p.vertices.get(i)?.p, p.vertices.get(j)?.p);
            let bulge = crate::cmd::curves::bulge_through(a, to?, b);
            if bulge.abs() < 1e-12 || !bulge.is_finite() {
                return None;
            }
            p.vertices.get_mut(i)?.bulge = bulge;
        }
        (EntityKind::LwPolyline(p), GripAction::ToLine) => {
            let PolyGrip::Mid(i) = poly_grip(p, index)? else { return None };
            p.vertices.get_mut(i)?.bulge = 0.0;
        }
        (EntityKind::Line(l), GripAction::Lengthen) => {
            let (fixed, end) = if index == 0 { (l.b, l.a) } else { (l.a, l.b) };
            let run = crate::cmd::curves::LineRun::new(fixed, end)?;
            let new_len = match (value, to) {
                (Some(d), _) => run.len + d,
                (None, Some(p)) => run.len_to(p)?,
                _ => return None,
            };
            if !(new_len > EPS && new_len.is_finite()) {
                return None;
            }
            *(if index == 0 { &mut l.a } else { &mut l.b }) = run.end_at(new_len)?;
        }
        (EntityKind::Arc(a), GripAction::Lengthen) => {
            let c = a.center.xy();
            let ang = match (value, to) {
                (Some(d), _) if a.radius > EPS => {
                    let da = d / a.radius;
                    if index == 0 { a.start - da } else { a.end + da }
                }
                (None, Some(p)) if !p.near(c, EPS) => c.angle_to(p),
                _ => return None,
            };
            let ang = norm_angle(ang);
            if index == 0 {
                a.start = ang;
            } else {
                a.end = ang;
            }
            let sweep = cadcraft_geom::ccw_sweep(a.start, a.end);
            if !(sweep > 1e-9 && sweep < cadcraft_geom::TAU - 1e-9) {
                return None;
            }
        }
        (EntityKind::Arc(a), GripAction::Radius) => {
            let r = match (value, to) {
                (Some(r), _) => r,
                (None, Some(p)) => a.center.xy().dist(p),
                _ => return None,
            };
            if !(r > EPS && r.is_finite()) {
                return None;
            }
            a.radius = r;
        }
        _ => return None,
    }
    Some(k)
}

/// The transform for a multi-functional grip mode about `base` with the dragged point `to`.
pub fn mode_matrix(mode: GripMode, base: Vec2, to: Vec2) -> Option<Mat3> {
    match mode {
        GripMode::Stretch => None,
        GripMode::Move => Some(Mat3::translate(to - base)),
        GripMode::Rotate => Some(Mat3::rotate_about(base, base.angle_to(to))),
        GripMode::Scale => {
            let f = base.dist(to);
            (f > EPS && f.is_finite()).then(|| Mat3::scale_about(base, f))
        }
        GripMode::Mirror => (!base.near(to, EPS)).then(|| Mat3::mirror(base, to)),
    }
}

/// The arch object a proxy handle points at. Walls and openings are stored in separate
/// lists, so a wall id and an opening id may be the same number. The handle range alone
/// (not the id) tells which list to look up: opening ranges sit `OPENING_HANDLE_OFFSET`
/// above `ARCH_HANDLE_BASE`; the remainder of the arch range is walls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchTarget {
    /// A wall, resolved through `ArchModel::wall`.
    Wall(ArchId),
    /// An opening, resolved through `ArchModel::opening`.
    Opening(ArchId),
    /// A countertop, resolved through `ArchModel::countertop`.
    Countertop(ArchId),
    /// A room, resolved through `ArchModel::room`.
    Room(ArchId),
    /// An electrical device, resolved through `ArchModel::electrical`.
    Electrical(ArchId),
    /// A switch connection, resolved through `ArchModel::connections`.
    Connection(ArchId),
    /// A view, resolved through `ArchModel::view`.
    View(ArchId),
}

/// Resolve an arch proxy handle to its target, or `None` if `h` is not an arch proxy handle.
///
/// Electrical and connection ranges are disambiguated before the generic wall range so their ids do
/// not collide with wall handles. Other ranges resolve to their corresponding arch target.
pub fn arch_id_from_handle(h: Handle) -> Option<ArchTarget> {
    if cadcraft_doc::arch::is_view_handle(h) {
        return Some(ArchTarget::View(ArchId((h.0 - ARCH_HANDLE_BASE - cadcraft_doc::arch::VIEW_HANDLE_OFFSET) as u32)));
    }
    if is_opening_handle(h) {
        return Some(ArchTarget::Opening(ArchId((h.0 - ARCH_HANDLE_BASE - OPENING_HANDLE_OFFSET) as u32)));
    }
    if is_room_handle(h) {
        return Some(ArchTarget::Room(ArchId((h.0 - ARCH_HANDLE_BASE - ROOM_HANDLE_OFFSET) as u32)));
    }
    if is_electrical_handle(h) {
        return Some(ArchTarget::Electrical(ArchId((h.0 - ARCH_HANDLE_BASE - ELECTRICAL_HANDLE_OFFSET) as u32)));
    }
    if is_connection_handle(h) {
        return Some(ArchTarget::Connection(ArchId((h.0 - ARCH_HANDLE_BASE - CONNECTION_HANDLE_OFFSET) as u32)));
    }
    if is_countertop_handle(h) {
        return Some(ArchTarget::Countertop(ArchId((h.0 - ARCH_HANDLE_BASE - cadcraft_doc::arch::COUNTERTOP_HANDLE_OFFSET) as u32)));
    }
    if is_arch_handle(h) {
        return Some(ArchTarget::Wall(ArchId((h.0 - ARCH_HANDLE_BASE) as u32)));
    }
    None
}

/// Whether `h` is a cabinet or fixture proxy handle (no grips).
fn is_casework_handle(h: Handle) -> bool {
    cadcraft_doc::arch::is_cabinet_handle(h) || cadcraft_doc::arch::is_fixture_handle(h)
}

impl Session {
    /// Drag grip `grip_index` of `handle` to `new_point` in `mode` (one undo step).
    /// The base point of the rotate/scale/mirror modes is the grip itself. As in AutoCAD the edit
    /// covers the selection: a stretch drags the grips of other selected objects that sit on the
    /// same point, and the other modes transform every selected object.
    pub fn grip_edit(&mut self, handle: Handle, grip_index: usize, new_point: Vec2, mode: GripMode) -> Result<()> {
        if is_casework_handle(handle) {
            // Cabinets and fixtures have no grips yet; a drag is a silent no-op.
            return Ok(());
        }
        if let Some(target) = arch_id_from_handle(handle) {
            if matches!(target, ArchTarget::Room(_) | ArchTarget::View(_) | ArchTarget::Electrical(_) | ArchTarget::Connection(_)) {
                // Rooms and electrical proxy handles are not drag-editable yet; a grip drag is a silent no-op for every mode.
                return Ok(());
            }
            if mode != GripMode::Stretch {
                return match target {
                    ArchTarget::Room(_) | ArchTarget::View(_) | ArchTarget::Electrical(_) | ArchTarget::Connection(_) => Ok(()),
                    ArchTarget::Opening(_) => Err(EngineError::Other("arch openings support only the stretch grip".into())),
                    ArchTarget::Wall(_) => Err(EngineError::Other("arch walls support only the stretch grip".into())),
                    ArchTarget::Countertop(_) => Err(EngineError::Other("arch countertops support only the stretch grip".into())),
                };
            }
            let d = self.doc()?;
            return match target {
                ArchTarget::Room(_) | ArchTarget::View(_) | ArchTarget::Electrical(_) | ArchTarget::Connection(_) => Ok(()),
                ArchTarget::Countertop(id) => {
                    if !new_point.is_finite() {
                        return Err(EngineError::Other("non-finite point".into()));
                    }
                    let ct = d.arch.countertop(id).ok_or_else(|| EngineError::Other("no such countertop".into()))?;
                    if d.layer(&ct.layer).is_some_and(|l| l.locked) {
                        return Err(EngineError::Other("The object is on a locked layer.".into()));
                    }
                    if grip_index >= ct.polygon.len() * 2 {
                        return Err(EngineError::Other("countertop grip index out of range".into()));
                    }
                    if grip_index < ct.polygon.len() {
                        let to = [new_point.x, new_point.y];
                        let cmd = json!({"id": ct.id, "vertex": grip_index, "to": to });
                        return self.execute("countertop.edit", &cmd).map(|_| ());
                    }
                    let edge = grip_index - ct.polygon.len();
                    let a = ct.polygon[edge];
                    let b = ct.polygon[(edge + 1) % ct.polygon.len()];
                    let dag = b - a;
                    let dir = if dag.len() > 1e-12 { dag / dag.len() } else { Vec2::ZERO };
                    let outward = Vec2::new(dir.y, -dir.x);
                    let mid = (a + b) * 0.5;
                    let move_amt = (new_point - mid).dot(outward);
                    let cmd = json!({"id": ct.id, "edge": edge, "move": move_amt});
                    if ct.edge(edge).sagitta.abs() > 1e-12 {
                        let chord_mid = (a + b) * 0.5;
                        let sag = (new_point - chord_mid).dot(outward);
                        return self.execute("countertop.edit", &json!({"id": ct.id, "edge": edge, "sagitta": sag})).map(|_| ());
                    }
                    self.execute("countertop.edit", &cmd).map(|_| ())
                }
                ArchTarget::Opening(id) => {
                    if !new_point.is_finite() {
                        return Err(EngineError::Other("non-finite point".into()));
                    }
                    if grip_index > 2 {
                        return Err(EngineError::Other("an arch opening has three grips: 0 (center), 1 (hinge), 2 (far)".into()));
                    }
                    let o = d.arch.opening(id).ok_or_else(|| EngineError::Other("no such opening".into()))?;
                    if d.arch.wall(o.host).is_none() {
                        return Err(EngineError::Other("no such wall".into()));
                    }
                    if d.layer(&o.layer).is_some_and(|l| l.locked) {
                        return Err(EngineError::Other("The object is on a locked layer.".into()));
                    }
                    let off = cadcraft_arch::opening::project_to_wall(&d.arch, o.host, new_point)
                        .ok_or_else(|| EngineError::Other("could not project point to wall".into()))?;
                    self.execute(
                        "arch.opening.move",
                        &json!({
                            "id": format!("o{}", id.0),
                            "offset": off,
                        }),
                    )
                    .map(|_| ())
                }
                ArchTarget::Wall(id) => {
                    if !new_point.is_finite() {
                        return Err(EngineError::Other("non-finite point".into()));
                    }
                    let end = match grip_index {
                        0 => "start",
                        1 => "end",
                        _ => return Err(EngineError::Other("an arch wall has two grips: 0 (start) and 1 (end)".into())),
                    };
                    if d.layer("A-WALL").is_some_and(|l| l.locked) {
                        return Err(EngineError::Other("The object is on a locked layer.".into()));
                    }
                    self.execute(
                        "arch.wall.stretch",
                        &json!({
                            "id": format!("w{}", id.0),
                            "end": end,
                            "to": [new_point.x, new_point.y],
                        }),
                    )
                    .map(|_| ())
                }
            };
        }
        let to = [new_point.x, new_point.y];
        let hs: Vec<String> = std::iter::once(handle).chain(self.selection().into_iter().filter(|h| *h != handle)).map(|h| h.hex()).collect();
        let r = match mode {
            GripMode::Stretch => self.execute("grip.move", &json!({ "handle": handle.hex(), "handles": hs, "index": grip_index, "to": to })),
            GripMode::Move => {
                self.execute("grip.move", &json!({ "handles": hs, "baseHandle": handle.hex(), "index": grip_index, "to": to, "mode": "move" }))
            }
            GripMode::Rotate => self.execute("grip.rotate", &json!({ "handles": hs, "baseHandle": handle.hex(), "index": grip_index, "to": to })),
            GripMode::Scale => self.execute("grip.scale", &json!({ "handles": hs, "baseHandle": handle.hex(), "index": grip_index, "to": to })),
            GripMode::Mirror => self.execute("grip.mirror", &json!({ "handles": hs, "baseHandle": handle.hex(), "index": grip_index, "to": to })),
        };
        r.map(|_| ())
    }

    /// Grip points of an object (the indices `grip_edit` takes).
    pub fn grips_of(&self, handle: Handle) -> Result<Vec<Vec2>> {
        if is_casework_handle(handle) {
            return Ok(Vec::new());
        }
        if let Some(target) = arch_id_from_handle(handle) {
            let d = self.doc()?;
            return match target {
                ArchTarget::Opening(id) => {
                    let o = d.arch.opening(id).ok_or_else(|| EngineError::Other("no such object".into()))?;
                    let w = d.arch.wall(o.host).ok_or_else(|| EngineError::Other("no such wall".into()))?;
                    let dir = (w.end - w.start).normalized();
                    let perp = dir.perp();
                    let centre = w.start + dir * o.offset;
                    let half_w = o.width / 2.0;
                    let half_t = w.thickness / 2.0;
                    let hinge = centre + perp * half_t - dir * half_w;
                    let far = centre + perp * half_t + dir * half_w;
                    Ok(vec![centre, hinge, far])
                }
                ArchTarget::Room(id) => {
                    let room = d.arch.room(id).ok_or_else(|| EngineError::Other("no such object".into()))?;
                    Ok(cadcraft_arch::label::label_point(&room.polygon, &room.holes).into_iter().collect())
                }
                ArchTarget::Electrical(_) | ArchTarget::Connection(_) => Ok(Vec::new()),
                ArchTarget::View(id) => {
                    let v = d.arch.view(id).ok_or_else(|| EngineError::Other("no such object".into()))?;
                    Ok(vec![Vec2::new(v.insert[0], v.insert[1])])
                }
                ArchTarget::Wall(id) => match d.arch.wall(id) {
                    Some(w) => Ok(vec![w.start, w.end]),
                    None => Err(EngineError::Other("no such object".into())),
                },
                ArchTarget::Countertop(id) => {
                    let ct = d.arch.countertop(id).ok_or_else(|| EngineError::Other("no such object".into()))?;
                    let mut out = ct.polygon.clone();
                    let mut midpoints = Vec::new();
                    for i in 0..ct.polygon.len() {
                        let a = ct.polygon[i];
                        let b = ct.polygon[(i + 1) % ct.polygon.len()];
                        let mid = (a + b) * 0.5;
                        if ct.edge(i).sagitta.abs() > 1e-12 {
                            let chord = b - a;
                            let dir = chord / chord.len();
                            let sag = ct.edge(i).sagitta;
                            let ring = cadcraft_arch::countertop_edit::sampled_ring(&[a, b], &[sag]);
                            let pt = ring.get(ring.len().saturating_sub(1) / 2).copied().unwrap_or(mid);
                            midpoints.push(pt);
                        } else {
                            midpoints.push(mid);
                        }
                    }
                    out.extend(midpoints);
                    Ok(out)
                }
            };
        }
        let d = self.doc()?;
        d.entity(handle).map(|e| shown_grips(d, e, self.anno_view())).ok_or_else(|| EngineError::Other("no such object".into()))
    }
}

/// The grip points of `e` as it shows (the indices `grip_edit` takes): an annotative object's at
/// the annotation scale it shows at and its position there. `view`: the active viewport's scale
/// in MSPACE ([`crate::DocState::anno_view`]), else the current annotation scale applies.
pub fn shown_grips(d: &Drawing, e: &Entity, view: Option<f64>) -> Vec<Vec2> {
    let mut g = d.anno_shown_in(e, view).grips();
    // A clipped reference's boundary vertices follow its own grips.
    g.extend(clip::vertex_grips(d, e));
    g
}

/// The grips of [`shown_grips`] without a clipped reference's boundary vertices: the ones another
/// object's grip drags along when they sit on the same point (connected objects stay connected).
/// A boundary vertex is only edited when it is itself the grip dragged, never by sharing a point
/// with another object's grip. The indices are those of [`shown_grips`].
pub fn shown_own_grips(d: &Drawing, e: &Entity, view: Option<f64>) -> Vec<Vec2> {
    d.anno_shown_in(e, view).grips()
}

/// `e` with grip `index` of [`shown_grips`] moved to `to`, or `None` when that grip can't move
/// there. An annotative object's position grip moves it at the scale it shows at only when it
/// supports several scales; its other grips change its shape at every scale (the edit is taken
/// back to paper size).
pub fn stretch_shown(d: &Drawing, e: &Entity, index: usize, to: Vec2, view: Option<f64>) -> Option<Entity> {
    let with = |kind: EntityKind| Some(Entity { kind, ..e.clone() });
    // A boundary grip of a clipped reference comes after the reference's own grips.
    if let Some(i) = index.checked_sub(e.kind.grips().len()).filter(|_| matches!(e.kind, EntityKind::Insert(_))) {
        return clip::stretch(d, e, &[(i, to)]);
    }
    let (Some(scale), cadcraft_doc::AnnoDraw::Scaled { factor, by }) = (d.anno_shown_scale_in(e, view), d.anno_draw_in(e, view)) else {
        return with(stretch_grip(&e.kind, index, to)?);
    };
    let shown = d.anno_placed(e, factor, by).kind;
    let from = *shown.grips().get(index)?;
    let delta = to - from;
    if !delta.is_finite() {
        return None;
    }
    if cadcraft_doc::is_position_grip(&e.kind, index) {
        // A position grip moves the object at the scale it shows at only when it supports
        // several; with one scale the move belongs to the object itself.
        if e.common.anno_scales.len() > 1 {
            let mut out = e.clone();
            out.common.move_at(&scale.name, delta);
            return Some(out);
        }
        let stored = *e.kind.grips().get(index)?;
        return with(stretch_grip(&e.kind, index, stored + delta)?);
    }
    // A shape grip: stretch the object as it shows, then take it back to paper size.
    let mut k = stretch_grip(&shown, index, to)?;
    cadcraft_doc::shift_position(&mut k, -by);
    let k = match (k, &e.kind) {
        (EntityKind::Dimension(mut dm), EntityKind::Dimension(old)) => {
            // A dimension's geometry isn't scaled: only its style scale was.
            dm.overrides = old.overrides.clone();
            if by != Vec2::ZERO {
                dm.user_text_pos = old.user_text_pos;
            }
            EntityKind::Dimension(dm)
        }
        (k, _) => {
            let mut back = cadcraft_doc::anno_scaled(&Entity { kind: k.clone(), ..e.clone() }, 1.0 / factor).kind;
            keep_unedited_heights(&mut back, &e.kind, &shown, &k);
            back
        }
    };
    with(k)
}

/// Heights the stretch left as they were take their stored value back when the object goes to
/// paper size. A multileader's text or a block attribute stored at 0 is drawn at its resolved
/// height ([`Drawing::text_height`], [`Drawing::mtext_height`]); that height scaled back to paper
/// would store a real height the user never set. Only a height the edit changed (`edited` differs
/// from `shown`) is written back from the resolved one. A TEXT or MTEXT has no height grip, so its
/// stretch never reaches this helper (`cadcraft_doc::is_position_grip`).
fn keep_unedited_heights(back: &mut EntityKind, stored: &EntityKind, shown: &EntityKind, edited: &EntityKind) {
    match (back, stored, shown, edited) {
        (EntityKind::MLeader(b), EntityKind::MLeader(s), EntityKind::MLeader(sh), EntityKind::MLeader(k)) => {
            if let (Some(bt), Some(st), Some(sht), Some(kt)) = (b.text.as_mut(), s.text.as_ref(), sh.text.as_ref(), k.text.as_ref())
                && kt.height == sht.height
            {
                bt.height = st.height;
            }
        }
        (EntityKind::Insert(b), EntityKind::Insert(s), EntityKind::Insert(sh), EntityKind::Insert(k)) => {
            for (i, ba) in b.attribs.iter_mut().enumerate() {
                let (Some(sa), Some(sha), Some(ka)) = (s.attribs.get(i), sh.attribs.get(i), k.attribs.get(i)) else {
                    continue;
                };
                if ka.text.height == sha.text.height {
                    ba.text.height = sa.text.height;
                }
                if let (Some(bm), Some(sm), Some(shm), Some(km)) =
                    (ba.multiline.as_mut(), sa.multiline.as_ref(), sha.multiline.as_ref(), ka.multiline.as_ref())
                    && km.mtext.height == shm.mtext.height
                {
                    bm.mtext.height = sm.mtext.height;
                }
            }
        }
        _ => {}
    }
}

/// Polyline helper kept public for the UI: segment midpoints are grips too.
pub fn polyline_grip_count(p: &LwPolyline) -> usize {
    p.vertices.len() + Polyline { vertices: p.vertices.clone(), closed: p.closed }.segments().len().min(p.vertices.len())
}

mod clip;
pub use clip::{ClipArrow, clip_arrow};

/// `e` (a clipped reference) with several boundary grips moved at once: `moves` are
/// `(index, to)` with `index` counted from the first boundary grip, `to` in drawing coordinates.
/// All apply to the boundary as it is now, so two hot corners of one rectangle keep their
/// meaning. `None` when a move is impossible or the result is not a boundary XCLIP accepts.
pub fn stretch_boundary_grips(d: &Drawing, e: &Entity, moves: &[(usize, Vec2)]) -> Option<Entity> {
    clip::stretch(d, e, moves)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod arch_grips_tests {
    use super::*;
    use crate::Session;
    use cadcraft_doc::arch::countertop_handle;
    use cadcraft_doc::{ArchId, Handle, arch_handle, opening_handle, room_handle};
    use cadcraft_geom::Vec2;
    use serde_json::json;

    /// Build a session with the standard L-shaped wall
    /// (w0: (0,0)-(10,0), w1: (10,0)-(10,10)).
    fn setup() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0], [10, 10]]})).unwrap();
        s
    }

    #[test]
    fn arch_wall_grips_are_its_endpoints() {
        let s = setup();
        let grips = s.grips_of(arch_handle(ArchId(0))).unwrap();
        assert_eq!(grips, vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)]);
        assert!(s.grips_of(arch_handle(ArchId(99))).is_err());
    }

    #[test]
    fn grip_drag_of_arch_wall_stretches_neighbours() {
        let mut s = setup();
        s.grip_edit(arch_handle(ArchId(0)), 1, Vec2::new(12.0, 0.0), GripMode::Stretch).unwrap();
        let d = s.doc().unwrap();
        let w1 = d.arch.wall(ArchId(1)).unwrap();
        assert_eq!(w1.start, Vec2::new(12.0, 0.0));
    }

    #[test]
    fn arch_wall_grip_drag_is_undoable() {
        let mut s = setup();
        s.grip_edit(arch_handle(ArchId(0)), 1, Vec2::new(12.0, 0.0), GripMode::Stretch).unwrap();
        s.undo().unwrap();
        let d = s.doc().unwrap();
        let w0 = d.arch.wall(ArchId(0)).unwrap();
        let w1 = d.arch.wall(ArchId(1)).unwrap();
        assert_eq!(w0.end, Vec2::new(10.0, 0.0));
        assert_eq!(w1.start, Vec2::new(10.0, 0.0));
    }

    #[test]
    fn normal_entity_grips_still_work() {
        let mut s = setup();
        s.execute("line", &json!({"points": [[0, 0], [10, 0]]})).unwrap();
        let d = s.doc().unwrap();
        let h = d.model.iter().find(|e| matches!(&e.kind, EntityKind::Line(_))).map(|e| e.handle).unwrap();
        let grips = s.grips_of(h).unwrap();
        assert!(grips.len() >= 2);
        s.grip_edit(h, 0, Vec2::new(1.0, 1.0), GripMode::Stretch).unwrap();
        assert!(s.grip_edit(arch_handle(ArchId(0)), 0, Vec2::new(1.0, 1.0), GripMode::Move).is_err());
    }

    /// Build a session with one wall and one door on it.
    fn setup_opening() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0, "width": 0.9})).unwrap();
        s
    }

    #[test]
    fn opening_grips_are_on_the_host_wall() {
        let s = setup_opening();
        let d = s.doc().unwrap();
        let o = d.arch.opening(ArchId(0)).unwrap();
        let grips = s.grips_of(opening_handle(ArchId(0))).unwrap();
        assert_eq!(grips.len(), 3);
        // Centre grip sits on the wall centre line at the opening offset.
        assert_eq!(grips[0], Vec2::new(5.0, 0.0));
        // Hinge and far grips are offset by half the wall thickness.
        let w = d.arch.wall(o.host).unwrap();
        let half_t = w.thickness / 2.0;
        assert_eq!(grips[1].y, half_t);
        assert_eq!(grips[2].y, half_t);
    }

    #[test]
    fn grip_drag_moves_an_opening_along_its_wall() {
        let mut s = setup_opening();
        s.grip_edit(opening_handle(ArchId(0)), 0, Vec2::new(7.0, 0.0), GripMode::Stretch).unwrap();
        let d = s.doc().unwrap();
        let o = d.arch.opening(ArchId(0)).unwrap();
        assert_eq!(o.offset, 7.0);
    }

    #[test]
    fn opening_grip_drag_is_undoable() {
        let mut s = setup_opening();
        s.grip_edit(opening_handle(ArchId(0)), 0, Vec2::new(7.0, 0.0), GripMode::Stretch).unwrap();
        s.undo().unwrap();
        let d = s.doc().unwrap();
        let o = d.arch.opening(ArchId(0)).unwrap();
        assert_eq!(o.offset, 5.0);
    }

    #[test]
    fn opening_grip_rejects_the_move_mode() {
        let s = setup_opening();
        let mut s = s;
        assert!(s.grip_edit(opening_handle(ArchId(0)), 0, Vec2::new(7.0, 0.0), GripMode::Move).is_err());
    }

    #[test]
    fn wall_grips_still_work() {
        let mut s = setup_opening();
        let grips = s.grips_of(arch_handle(ArchId(0))).unwrap();
        assert_eq!(grips, vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)]);
        s.grip_edit(arch_handle(ArchId(0)), 1, Vec2::new(12.0, 0.0), GripMode::Stretch).unwrap();
        let d = s.doc().unwrap();
        let w = d.arch.wall(ArchId(0)).unwrap();
        assert_eq!(w.end, Vec2::new(12.0, 0.0));
    }

    #[test]
    fn opening_hinge_grip_drag_moves_opening() {
        let mut s = setup_opening();
        s.grip_edit(opening_handle(ArchId(0)), 1, Vec2::new(7.0, 0.0), GripMode::Stretch).unwrap();
        let d = s.doc().unwrap();
        let o = d.arch.opening(ArchId(0)).unwrap();
        assert_eq!(o.offset, 7.0);
    }

    #[test]
    fn opening_far_grip_drag_moves_opening() {
        let mut s = setup_opening();
        s.grip_edit(opening_handle(ArchId(0)), 2, Vec2::new(3.0, 0.0), GripMode::Stretch).unwrap();
        let d = s.doc().unwrap();
        let o = d.arch.opening(ArchId(0)).unwrap();
        assert_eq!(o.offset, 3.0);
    }

    #[test]
    fn opening_grips_on_vertical_wall() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [0, 10]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 5.0, "width": 0.9})).unwrap();
        let d = s.doc().unwrap();
        let o = d.arch.opening(ArchId(0)).unwrap();
        let w = d.arch.wall(o.host).unwrap();
        let dir = (w.end - w.start).normalized();
        let perp = dir.perp();
        let centre = w.start + dir * o.offset;
        let half_w = o.width / 2.0;
        let half_t = w.thickness / 2.0;
        let grips = s.grips_of(opening_handle(ArchId(0))).unwrap();
        assert_eq!(grips.len(), 3);
        assert_eq!(grips[0], centre);
        assert_eq!(grips[1], centre + perp * half_t - dir * half_w);
        assert_eq!(grips[2], centre + perp * half_t + dir * half_w);
        s.grip_edit(opening_handle(ArchId(0)), 0, Vec2::new(0.0, 7.0), GripMode::Stretch).unwrap();
        let d2 = s.doc().unwrap();
        let o2 = d2.arch.opening(ArchId(0)).unwrap();
        assert_eq!(o2.offset, 7.0);
    }

    #[test]
    fn opening_grips_of_missing_opening_errors() {
        let s = setup_opening();
        assert!(s.grips_of(opening_handle(ArchId(99))).is_err());
    }

    #[test]
    fn opening_grip_drag_locked_layer_errors() {
        let mut s = setup_opening();
        let layer_name = {
            let d = s.doc().unwrap();
            let o = d.arch.opening(ArchId(0)).unwrap();
            o.layer.clone()
        };
        {
            let d = s.doc_mut().unwrap();
            if let Some(l) = d.layers.iter_mut().find(|l| l.name == layer_name) {
                l.locked = true;
            }
        }
        let result = s.grip_edit(opening_handle(ArchId(0)), 0, Vec2::new(7.0, 0.0), GripMode::Stretch);
        assert!(result.is_err());
    }

    #[test]
    fn opening_grip_rejects_rotate_scale_mirror() {
        let mut s = setup_opening();
        assert!(s.grip_edit(opening_handle(ArchId(0)), 0, Vec2::new(7.0, 0.0), GripMode::Rotate).is_err());
        assert!(s.grip_edit(opening_handle(ArchId(0)), 0, Vec2::new(7.0, 0.0), GripMode::Scale).is_err());
        assert!(s.grip_edit(opening_handle(ArchId(0)), 0, Vec2::new(7.0, 0.0), GripMode::Mirror).is_err());
    }

    #[test]
    fn opening_grip_drag_non_finite_point_errors() {
        let mut s = setup_opening();
        let nan = Vec2::new(f64::NAN, f64::NAN);
        let inf = Vec2::new(f64::INFINITY, f64::NEG_INFINITY);
        assert!(s.grip_edit(opening_handle(ArchId(0)), 0, nan, GripMode::Stretch).is_err());
        assert!(s.grip_edit(opening_handle(ArchId(0)), 0, inf, GripMode::Stretch).is_err());
    }

    #[test]
    fn opening_grip_drag_perpendicular_to_wall() {
        let mut s = setup_opening();
        s.grip_edit(opening_handle(ArchId(0)), 0, Vec2::new(5.0, 100.0), GripMode::Stretch).unwrap();
        let d = s.doc().unwrap();
        let o = d.arch.opening(ArchId(0)).unwrap();
        assert_eq!(o.offset, 5.0);
    }

    /// An opening's proxy handle must resolve to the opening, never to the wall that
    /// shares the same id number; the handle range (not the id) is what disambiguates.
    #[test]
    fn opening_handles_resolve_to_openings_not_walls() {
        let s = setup_opening();

        // In this fixture the wall and opening both carry id 0, so the only thing
        // that separates them is their respective handle ranges.
        assert_eq!(arch_id_from_handle(opening_handle(ArchId(0))), Some(ArchTarget::Opening(ArchId(0))));
        assert_eq!(arch_id_from_handle(arch_handle(ArchId(0))), Some(ArchTarget::Wall(ArchId(0))));

        // Picking the opening handle must return the three opening grips on the host
        // wall, not the two endpoint grips of the wall.
        assert_eq!(s.grips_of(opening_handle(ArchId(0))).unwrap().len(), 3);
        assert_eq!(s.grips_of(arch_handle(ArchId(0))).unwrap().len(), 2);
    }

    /// Dragging an opening's grip slides the opening along its host wall; the host
    /// wall stays put and the opening offset tracks the dragged point.
    #[test]
    fn opening_grips_drag_along_the_host_wall() {
        let mut s = setup_opening();
        s.grip_edit(opening_handle(ArchId(0)), 0, Vec2::new(3.0, 0.0), GripMode::Stretch).unwrap();
        let d = s.doc().unwrap();
        let o = d.arch.opening(ArchId(0)).unwrap();
        assert_eq!(o.offset, 3.0);
        assert_eq!(o.host, ArchId(0));
    }

    /// Build a session with a 4 × 3 room pushed directly into the arch model —
    /// do not depend on the `room` command.
    fn setup_room() -> Session {
        let mut s = Session::new();
        {
            let d = s.doc_mut().unwrap();
            d.arch.push_room(cadcraft_arch::Room {
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
                ..Default::default()
            });
        }
        s
    }

    #[test]
    fn room_handle_resolves_to_a_room_target() {
        let _s = setup_room();
        assert_eq!(arch_id_from_handle(room_handle(ArchId(0))), Some(ArchTarget::Room(ArchId(0))));
    }

    #[test]
    fn room_grips_of_returns_the_label_point() {
        let s = setup_room();
        let grips = s.grips_of(room_handle(ArchId(0))).unwrap();
        assert_eq!(grips.len(), 1);
        // A single label grip inside the 4×3 polygon.
        assert!(grips[0].x > 0.0 && grips[0].x < 4.0);
        assert!(grips[0].y > 0.0 && grips[0].y < 3.0);
    }

    #[test]
    fn room_grip_drag_is_a_no_op() {
        let mut s = setup_room();
        let h = room_handle(ArchId(0));
        // Every mode must be a silent no-op (Ok), for both existing and missing rooms.
        assert!(s.grip_edit(h, 0, Vec2::new(10.0, 10.0), GripMode::Stretch).is_ok());
        assert!(s.grip_edit(h, 0, Vec2::new(10.0, 10.0), GripMode::Move).is_ok());
        assert!(s.grip_edit(h, 0, Vec2::new(10.0, 10.0), GripMode::Rotate).is_ok());
        assert!(s.grip_edit(h, 0, Vec2::new(10.0, 10.0), GripMode::Scale).is_ok());
        assert!(s.grip_edit(h, 0, Vec2::new(10.0, 10.0), GripMode::Mirror).is_ok());
    }

    #[test]
    fn room_grip_drag_on_a_missing_room_does_not_panic() {
        let mut s = setup_room();
        let result = s.grip_edit(room_handle(ArchId(9999)), 0, Vec2::new(10.0, 10.0), GripMode::Stretch);
        assert!(result.is_ok());
    }

    #[test]
    fn room_grips_of_on_missing_room_returns_error() {
        let s = setup_room();
        // grips_of must error for a missing room (unlike grip_edit which is a silent no-op).
        assert!(s.grips_of(room_handle(ArchId(9999))).is_err());
    }

    #[test]
    fn multiple_rooms_resolve_independently() {
        let mut s = Session::new();
        {
            let d = s.doc_mut().unwrap();
            d.arch.push_room(cadcraft_arch::Room {
                polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
                ..Default::default()
            });
            d.arch.push_room(cadcraft_arch::Room {
                polygon: vec![Vec2::new(10.0, 0.0), Vec2::new(14.0, 0.0), Vec2::new(14.0, 3.0), Vec2::new(10.0, 3.0)],
                ..Default::default()
            });
        }
        assert_eq!(arch_id_from_handle(room_handle(ArchId(0))), Some(ArchTarget::Room(ArchId(0))));
        assert_eq!(arch_id_from_handle(room_handle(ArchId(1))), Some(ArchTarget::Room(ArchId(1))));
        let grips0 = s.grips_of(room_handle(ArchId(0))).unwrap();
        let grips1 = s.grips_of(room_handle(ArchId(1))).unwrap();
        assert_eq!(grips0.len(), 1);
        assert_eq!(grips1.len(), 1);
        // The two label points should be in different rooms (far apart).
        assert!(grips0[0].dist(grips1[0]) > 1.0);
    }

    #[test]
    fn room_grip_edit_with_non_finite_point_is_no_op() {
        let mut s = setup_room();
        let h = room_handle(ArchId(0));
        let nan = Vec2::new(f64::NAN, f64::NAN);
        let inf = Vec2::new(f64::INFINITY, f64::NEG_INFINITY);
        // Non-finite points are accepted because the edit is a no-op.
        assert!(s.grip_edit(h, 0, nan, GripMode::Stretch).is_ok());
        assert!(s.grip_edit(h, 0, inf, GripMode::Stretch).is_ok());
        assert!(s.grip_edit(h, 0, nan, GripMode::Move).is_ok());
        assert!(s.grip_edit(h, 0, inf, GripMode::Rotate).is_ok());
    }

    #[test]
    fn grip_stretch_command_on_room_is_no_op() {
        let mut s = setup_room();
        let h = room_handle(ArchId(0));
        // The grip.stretch command path must also be a silent no-op for rooms.
        let result = s.execute(
            "grip.stretch",
            &json!({
                "handle": h.hex(),
                "index": 0,
                "to": [10.0, 10.0],
            }),
        );
        assert!(result.is_ok());
        assert!(result.unwrap().is_null());
    }

    #[test]
    fn countertop_grips_are_vertices_then_edge_midpoints() {
        let mut s = Session::new();
        s.execute("countertop", &json!({"polygon": [[0, 0], [2, 0], [2, 1], [0, 1]], "top": 0.9, "thickness": 0.04})).unwrap();
        let h = countertop_handle(ArchId(0));
        let grips = s.grips_of(h).unwrap();
        // 4 vertices + 4 edge midpoints = 8 grips
        assert_eq!(grips.len(), 8);
        // First 4 are vertices
        assert_eq!(grips[0], Vec2::new(0.0, 0.0));
        assert_eq!(grips[1], Vec2::new(2.0, 0.0));
        assert_eq!(grips[2], Vec2::new(2.0, 1.0));
        assert_eq!(grips[3], Vec2::new(0.0, 1.0));
        // Next 4 are edge midpoints
        assert_eq!(grips[4], Vec2::new(1.0, 0.0));
        assert_eq!(grips[5], Vec2::new(2.0, 0.5));
        assert_eq!(grips[6], Vec2::new(1.0, 1.0));
        assert_eq!(grips[7], Vec2::new(0.0, 0.5));
    }

    #[test]
    fn dragging_a_straight_edge_midpoint_moves_the_edge() {
        let mut s = Session::new();
        s.execute("countertop", &json!({"polygon": [[0, 0], [2, 0], [2, 1], [0, 1]], "top": 0.9, "thickness": 0.04})).unwrap();
        let h = countertop_handle(ArchId(0));
        // Drag edge 0 midpoint (grip 4) outward (down)
        s.grip_edit(h, 4, Vec2::new(1.0, -0.2), GripMode::Stretch).unwrap();
        let d = s.doc().unwrap();
        let ct = d.arch.countertop(ArchId(0)).unwrap();
        // Edge 0 moved down by 0.2
        assert!((ct.polygon[0].y - (-0.2)).abs() < 1e-9);
        assert!((ct.polygon[1].y - (-0.2)).abs() < 1e-9);
    }

    #[test]
    fn dragging_an_arc_midpoint_sets_its_sagitta() {
        let mut s = Session::new();
        s.execute("countertop", &json!({"polygon": [[0, 0], [2, 0], [2, 1], [0, 1]], "top": 0.9, "thickness": 0.04})).unwrap();
        // First set edge 0 to an arc
        s.execute("countertop.edit", &json!({"id": "ct0", "edge": 0, "sagitta": 0.1})).unwrap();
        let h = countertop_handle(ArchId(0));
        // Drag the arc midpoint (grip 4) to change sagitta
        s.grip_edit(h, 4, Vec2::new(1.0, -0.2), GripMode::Stretch).unwrap();
        let d = s.doc().unwrap();
        let ct = d.arch.countertop(ArchId(0)).unwrap();
        // Sagitta should now be 0.2
        assert!((ct.edge(0).sagitta - 0.2).abs() < 1e-9);
    }

    #[test]
    fn hostile_grip_indices_and_points_refused() {
        let mut s = Session::new();
        s.execute("countertop", &json!({"polygon": [[0, 0], [2, 0], [2, 1], [0, 1]], "top": 0.9, "thickness": 0.04})).unwrap();
        let h = countertop_handle(ArchId(0));
        // Index out of range
        assert!(s.grip_edit(h, 100, Vec2::new(1.0, 0.0), GripMode::Stretch).is_err());
        // Non-finite point
        assert!(s.grip_edit(h, 0, Vec2::new(f64::NAN, 0.0), GripMode::Stretch).is_err());
        // Non-stretch mode refused
        assert!(s.grip_edit(h, 0, Vec2::new(1.0, 0.0), GripMode::Move).is_err());
    }

    #[test]
    fn room_handle_range_does_not_overlap_wall_range() {
        // room_handle(0) and arch_handle(0) must be distinct handles.
        let rh = room_handle(ArchId(0));
        let wh = arch_handle(ArchId(0));
        assert_ne!(rh, wh);
        // And they must resolve to different target types.
        assert_eq!(arch_id_from_handle(rh), Some(ArchTarget::Room(ArchId(0))));
        assert_eq!(arch_id_from_handle(wh), Some(ArchTarget::Wall(ArchId(0))));
    }

    /// A non-finite drag point is refused for a wall: hostile input (NaN/Inf) must
    /// never reach the join solver (unlike a room, whose edit is a silent no-op).
    #[test]
    fn arch_wall_grip_edit_non_finite_point_errors() {
        let mut s = setup();
        let nan = Vec2::new(f64::NAN, 0.0);
        let inf = Vec2::new(f64::INFINITY, 0.0);
        assert!(s.grip_edit(arch_handle(ArchId(0)), 1, nan, GripMode::Stretch).is_err());
        assert!(s.grip_edit(arch_handle(ArchId(0)), 1, inf, GripMode::Stretch).is_err());
    }

    /// A wall exposes exactly two grips (0 = start, 1 = end). Any other index is
    /// refused in every mode, so the join solver never receives a bad endpoint index.
    #[test]
    fn arch_wall_grip_edit_out_of_range_index_errors() {
        let mut s = setup();
        for idx in [2, 3, 100] {
            assert!(s.grip_edit(arch_handle(ArchId(0)), idx, Vec2::new(12.0, 0.0), GripMode::Stretch).is_err());
            assert!(s.grip_edit(arch_handle(ArchId(0)), idx, Vec2::new(12.0, 0.0), GripMode::Move).is_err());
            assert!(s.grip_edit(arch_handle(ArchId(0)), idx, Vec2::new(12.0, 0.0), GripMode::Rotate).is_err());
            assert!(s.grip_edit(arch_handle(ArchId(0)), idx, Vec2::new(12.0, 0.0), GripMode::Scale).is_err());
        }
    }

    /// Arch walls support only the stretch grip: Rotate, Scale and Mirror are refused,
    /// not silently transformed (refusal independent of grip index).
    #[test]
    fn arch_wall_grip_edit_non_stretch_modes_error() {
        let mut s = setup();
        assert!(s.grip_edit(arch_handle(ArchId(0)), 0, Vec2::new(12.0, 0.0), GripMode::Rotate).is_err());
        assert!(s.grip_edit(arch_handle(ArchId(0)), 0, Vec2::new(12.0, 0.0), GripMode::Scale).is_err());
        assert!(s.grip_edit(arch_handle(ArchId(0)), 1, Vec2::new(12.0, 0.0), GripMode::Mirror).is_err());
    }

    /// A locked `A-WALL` layer refuses the drag and leaves the model untouched
    /// (mirrors the `d.layer("A-WALL")` locked check in `Session::grip_edit`).
    #[test]
    fn arch_wall_grip_edit_locked_layer_errors() {
        let mut s = setup();
        {
            let d = s.doc_mut().unwrap();
            if let Some(l) = d.layers.iter_mut().find(|l| l.name == "A-WALL") {
                l.locked = true;
            }
        }
        assert!(s.grip_edit(arch_handle(ArchId(0)), 1, Vec2::new(12.0, 0.0), GripMode::Stretch).is_err());
        // Locked: the wall stays put (drag refused, model untouched).
        assert_eq!(s.doc().unwrap().arch.wall(ArchId(0)).unwrap().end, Vec2::new(10.0, 0.0));
    }

    /// Direct command path (`grip.stretch` in `gripcmds.rs::stretch`): a wall drag
    /// routes through `arch.wall.stretch` as one undoable step, so the join solver
    /// fires and the neighbour wall's end moves with it (the existing tests only
    /// drive `Session::grip_edit`).
    #[test]
    fn grip_stretch_command_on_arch_wall_stretches() {
        let mut s = setup();
        let r = s.execute(
            "grip.stretch",
            &json!({
                "handle": arch_handle(ArchId(0)).hex(),
                "index": 1,
                "to": [12.0, 0.0],
            }),
        );
        assert!(r.is_ok());
        let d = s.doc().unwrap();
        assert_eq!(d.arch.wall(ArchId(0)).unwrap().end, Vec2::new(12.0, 0.0));
        assert_eq!(d.arch.wall(ArchId(1)).unwrap().start, Vec2::new(12.0, 0.0));
    }

    /// The direct command path is a single undo step that fully restores the join.
    #[test]
    fn grip_stretch_command_on_arch_wall_is_undoable() {
        let mut s = setup();
        s.execute(
            "grip.stretch",
            &json!({
                "handle": arch_handle(ArchId(0)).hex(),
                "index": 1,
                "to": [12.0, 0.0],
            }),
        )
        .unwrap();
        s.undo().unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.wall(ArchId(0)).unwrap().end, Vec2::new(10.0, 0.0));
        assert_eq!(d.arch.wall(ArchId(1)).unwrap().start, Vec2::new(10.0, 0.0));
    }

    /// "An arch handle not in the model is an error, not a no-op": through the
    /// command path, a missing wall's grip must refuse (the `wall` body errors),
    /// never panic and never silently no-op.
    #[test]
    fn grip_stretch_command_on_missing_arch_wall_errors() {
        let mut s = setup();
        let r = s.execute(
            "grip.stretch",
            &json!({
                "handle": arch_handle(ArchId(99)).hex(),
                "index": 0,
                "to": [5.0, 0.0],
            }),
        );
        assert!(r.is_err());
    }

    /// Round trip: stretch, undo, stretch must re-solve the join each time, so the
    /// neighbour tracks the wall end at every value (not just the first).
    #[test]
    fn arch_wall_grip_stretch_round_trip() {
        let mut s = setup();
        s.grip_edit(arch_handle(ArchId(0)), 1, Vec2::new(12.0, 0.0), GripMode::Stretch).unwrap();
        let d1 = s.doc().unwrap();
        assert_eq!(d1.arch.wall(ArchId(0)).unwrap().end, Vec2::new(12.0, 0.0));
        s.undo().unwrap();
        let d2 = s.doc().unwrap();
        assert_eq!(d2.arch.wall(ArchId(0)).unwrap().end, Vec2::new(10.0, 0.0));
        s.grip_edit(arch_handle(ArchId(0)), 1, Vec2::new(14.0, 0.0), GripMode::Stretch).unwrap();
        let d3 = s.doc().unwrap();
        assert_eq!(d3.arch.wall(ArchId(0)).unwrap().end, Vec2::new(14.0, 0.0));
        assert_eq!(d3.arch.wall(ArchId(1)).unwrap().start, Vec2::new(14.0, 0.0));
    }
}
