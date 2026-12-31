use cadcraft_doc::arch::transform::Placed;
use cadcraft_doc::arch::{
    ArchId, Furnishing, FurnishingHost, MAX_FURNISHINGS, Surface, arch_object, furnishing_handle, furnishing_id_of_handle, object_handle,
};
use cadcraft_doc::{Drawing, EntityKind, MText};
use cadcraft_geom::{Vec2, Vec3};

use super::mirror_attribs::{justified_left, keep_readable, turned_over_by};
use super::{Entity, Handle, Mat3, Result, Session, Value, bad, bool_or, erase_kept, f64_req, json, point_param, point_req, targets};

// ---------------- core operations ----------------

/// Move, copy, rotate or mirror `hs` by `m`. Furnishings are arch data, not entities: their handles are split off and
/// edited in the same command (so in its one undo step); the rest go through `edit_entities` as before.
pub(crate) fn transform_entities(s: &mut Session, hs: &[Handle], m: &Mat3, copy: bool) -> Result<Vec<Handle>> {
    let done = transform_entities_quiet(s, hs, m, copy)?;
    say_skipped(s, hs, copy);
    Ok(done)
}

/// Run `f`, and put the drawing back as it was when it refuses part way: a failed command keeps
/// what it changed, and gets an undo step for it.
pub(crate) fn all_or_nothing<T>(s: &mut Session, f: impl FnOnce(&mut Session) -> Result<T>) -> Result<T> {
    let before = s.state()?.doc.clone();
    let out = f(s);
    if out.is_err()
        && let Ok(st) = s.state_mut()
    {
        st.restore_drawing(before);
    }
    out
}

/// [`transform_entities`] without the command line note about the objects left out, for a caller
/// that makes several copies of the same objects and says it once ([`say_skipped`]).
pub(crate) fn transform_entities_quiet(s: &mut Session, hs: &[Handle], m: &Mat3, copy: bool) -> Result<Vec<Handle>> {
    let pairs = clip_pairs(s, hs);
    let sizes = mirror_sizes(s.doc()?, hs, &pairs, m);
    apply_transform(s, hs, m, copy, |e| {
        // Of the callers, only grip MIRROR reflects.
        transform_reading_forward(&mut e.kind, m, sizes.get(&e.handle));
    })
}

/// The shared transform for an entity list: split off furnishings (arch data, edited in the
/// same undo step) and hand the remaining ordinary entities to `edit` (which may apply the
/// hatch fill-direction policy). Returns the handles edited or made.
fn apply_transform(s: &mut Session, hs: &[Handle], m: &Mat3, copy: bool, edit: impl Fn(&mut Entity)) -> Result<Vec<Handle>> {
    all_or_nothing(s, |s| transform_each(s, hs, m, copy, edit))
}

fn transform_each(s: &mut Session, hs: &[Handle], m: &Mat3, copy: bool, edit: impl Fn(&mut Entity)) -> Result<Vec<Handle>> {
    // A direct image placement edit (MOVE, ROTATE, SCALE, MIRROR, ALIGN, MOCORO and the grip
    // modes) refuses the whole edit when an image's position is locked; COPY places new objects
    // and is allowed. Preflight, so a mixed selection changes nothing.
    crate::image_lock::refuse_moved(s, hs, copy)?;
    refuse_ole_frames(s, hs, m, copy)?;
    let building = building::Plan::of(s, hs, copy)?;
    let mut furnishings = furnishings_of(s, hs)?;
    for id in building.furnishings(s)? {
        if !furnishings.iter().any(|(_, have)| *have == id) {
            furnishings.push((furnishing_handle(id), id));
        }
    }
    if copy {
        room_for_furnishings(s, furnishings.len())?;
    }
    let framing = framing::of(s, hs, copy)?;
    let ordinary: Vec<Handle> = hs.iter().copied().filter(|h| arch_object(*h).is_none()).collect();
    let placed = if building.is_empty() { Placed::default() } else { building::apply(s, &building, m, copy)? };
    let mut out = if ordinary.is_empty() {
        Vec::new()
    } else {
        let pairs = clip_pairs(s, &ordinary);
        edit_entities(s, &ordinary, copy, &pairs, |e| {
            edit(e);
            e.common.transform_moves(m);
        })?
    };
    if !framing.is_empty() {
        out.extend(framing::apply(s, &framing, m, copy)?);
    }
    out.extend(placed.made.iter().filter(|(was, _)| building.names(*was)).filter_map(|(_, (kind, id))| object_handle(kind, *id)));
    if !furnishings.is_empty() {
        let (handles, hosts) = moved_furnishings(s, &furnishings, m, copy)?;
        out.extend(handles);
        if !out.is_empty() {
            let mut d = s.doc_mut()?;
            building::keep_hosts(&mut d.arch, &hosts, &placed);
            d.touch_arch();
        }
    }
    Ok(out)
}

/// The handles in `hs` naming a furnishing of the active drawing, each once, with its id.
fn furnishings_of(s: &Session, hs: &[Handle]) -> Result<Vec<(Handle, ArchId)>> {
    let d = s.doc()?;
    let mut out: Vec<(Handle, ArchId)> = Vec::new();
    for h in hs {
        if let Some(id) = furnishing_id_of_handle(*h).filter(|id| d.arch.furnishing(*id).is_some())
            && !out.iter().any(|(fh, _)| fh == h)
        {
            out.push((*h, id));
        }
    }
    Ok(out)
}

/// Refuse a command that would take the drawing past `MAX_FURNISHINGS`, before it changes anything.
fn room_for_furnishings(s: &Session, more: usize) -> Result<()> {
    if more > 0 && s.doc()?.arch.furnishings.len().saturating_add(more) > MAX_FURNISHINGS {
        return Err(bad("copy", format!("at most {MAX_FURNISHINGS} furnishings are allowed")));
    }
    Ok(())
}

/// Move or copy the furnishings `furnishings` holds by `m`: their place, rotation and mirrored
/// flag, with their host cleared (a moved copy has no host of its own), and their paints carried
/// over to the copy. Also, for each, the furnishing, the one it became and the host it was on
/// before, which [`building::keep_hosts`] puts back on what went with it.
fn moved_furnishings(
    s: &mut Session,
    furnishings: &[(Handle, ArchId)],
    m: &Mat3,
    copy: bool,
) -> Result<(Vec<Handle>, Vec<(ArchId, ArchId, FurnishingHost)>)> {
    // The angle of m's x axis, and whether m mirrors (then the image of the x axis is at twice
    // the mirror line's angle).
    let turn = m.rotation().to_degrees();
    let mirror = m.is_mirroring();
    let mut out = Vec::new();
    let mut hosts = Vec::new();
    let d = s.doc_mut()?;
    for (_, id) in furnishings {
        let Some(f) = d.arch.furnishing(*id).cloned() else { continue };
        let p = m.apply(Vec2::new(f.at[0], f.at[1]));
        let at = [p.x, p.y];
        let rotation = norm_degrees(if mirror { turn - f.rotation } else { f.rotation + turn });
        let mirrored = f.mirrored != mirror;
        if copy {
            let fresh = Furnishing { at, rotation, mirrored, host: FurnishingHost::None, ..f.clone() };
            let paints: Vec<_> = d
                .arch
                .paints
                .iter()
                .filter_map(|(key, paint)| match Surface::parse(key)? {
                    Surface::Furnishing { furnishing, part } if furnishing == *id => Some((part, paint.clone())),
                    _ => None,
                })
                .collect();
            let nid = d.arch.push_furnishing(fresh);
            hosts.push((*id, nid, f.host.clone()));
            out.push(furnishing_handle(nid));
            for (part, paint) in paints {
                d.arch.paints.insert(Surface::Furnishing { furnishing: nid, part }.key(), paint);
            }
        } else if let Some(f) = d.arch.furnishing_mut(*id) {
            let host = std::mem::replace(&mut f.host, FurnishingHost::None);
            f.at = at;
            f.rotation = rotation;
            f.mirrored = mirrored;
            hosts.push((*id, *id, host));
            out.push(furnishing_handle(*id));
        }
    }
    Ok((out, hosts))
}

/// `deg` in [0, 360); 0 when not finite.
fn norm_degrees(deg: f64) -> f64 {
    let r = if deg.is_finite() { deg.rem_euclid(360.0) } else { 0.0 };
    if r >= 360.0 { 0.0 } else { r + 0.0 }
}

/// [`transform_entities_quiet`] reusing pairs a caller computed once for a whole
/// command: discovering partners scans every entity, so a copy loop must not
/// pay it per copy.
pub(crate) fn transform_entities_paired(s: &mut Session, hs: &[Handle], m: &Mat3, copy: bool, pairs: &[(Handle, Handle)]) -> Result<Vec<Handle>> {
    crate::image_lock::refuse_moved(s, hs, copy)?;
    refuse_ole_frames(s, hs, m, copy)?;
    edit_entities(s, hs, copy, pairs, |e| {
        e.kind.transform(m);
        e.common.transform_moves(m);
    })
}

/// Like [`transform_entities`] but without viewport/boundary coupling: stretch
/// moves whole objects through here, and a stretch that moves a clipping
/// boundary whole must not drag its unselected viewport along. (Grip edits go
/// through the coupled paths, like MOVE.)
pub(crate) fn transform_entities_uncoupled(s: &mut Session, hs: &[Handle], m: &Mat3, copy: bool) -> Result<Vec<Handle>> {
    crate::image_lock::refuse_moved(s, hs, copy)?;
    refuse_ole_frames(s, hs, m, copy)?;
    edit_entities(s, hs, copy, &[], |e| {
        e.kind.transform(m);
        e.common.transform_moves(m);
    })
}

/// The clipped-viewport pairs (viewport, boundary) touching `hs`: the scan
/// edit_entities couples by. Only seeds still in the drawing discover
/// partners (as `coupled_count` counts): an erased boundary's handle must not
/// drag its live viewport into an edit. A live viewport seed keeps its pair
/// even when the boundary it names is missing.
pub(crate) fn clip_pairs(s: &Session, hs: &[Handle]) -> Vec<(Handle, Handle)> {
    let Ok(d) = s.doc() else { return Vec::new() };
    let seeds: std::collections::HashSet<Handle> = hs.iter().copied().filter(|h| d.entity(*h).is_some()).collect();
    d.model
        .iter()
        .chain(d.layouts.iter().flat_map(|l| l.entities.iter()))
        .chain(d.blocks.values().flat_map(|b| b.entities.iter()))
        .filter_map(|e| {
            if let EntityKind::Viewport(v) = &e.kind
                && let Some(clip) = v.clip
                && (seeds.contains(&e.handle) || seeds.contains(&clip))
            {
                Some((e.handle, clip))
            } else {
                None
            }
        })
        .collect()
}

/// Every handle an edit of `hs` touches: the unique seeds plus the clipped-viewport/boundary
/// partners `pairs` couples to them, skipping a partner on a locked layer for an in-place edit.
fn expanded_handles(s: &Session, hs: &[Handle], copy: bool, pairs: &[(Handle, Handle)]) -> Vec<Handle> {
    // Each handle once: a repeated target would be edited (or copied) twice, and on a copy
    // the source-to-copy map could keep only one destination, leaving the other copy
    // pointing at the original.
    let mut seen0: std::collections::HashSet<Handle> = std::collections::HashSet::new();
    let deduped: Vec<Handle> = hs.iter().copied().filter(|h| seen0.insert(*h)).collect();
    let mut expanded: Vec<Handle> = deduped.clone();
    {
        // A partner on a locked layer is not added: an explicit edit of the
        // unlocked side must not drag a locked partner along.
        let partner_locked =
            |p: Handle| -> bool { !copy && s.doc().ok().and_then(|d| d.entity(p).and_then(|e| d.layer(&e.common.layer))).is_some_and(|l| l.locked) };
        // A seed on a locked layer is skipped below, so its pair is dropped too:
        // moving only the unlocked partner would misalign the two.
        let seed_locked =
            |p: Handle| -> bool { !copy && s.doc().ok().and_then(|d| d.entity(p).and_then(|e| d.layer(&e.common.layer))).is_some_and(|l| l.locked) };
        let mut seen: std::collections::HashSet<Handle> = expanded.iter().copied().collect();
        for h in &deduped {
            if seed_locked(*h) {
                continue;
            }
            for (vp, clip) in pairs {
                let partner = if *vp == *h {
                    Some(*clip)
                } else if *clip == *h {
                    Some(*vp)
                } else {
                    None
                };
                if let Some(p) = partner
                    && !partner_locked(p)
                    && seen.insert(p)
                {
                    expanded.push(p);
                }
            }
        }
    }
    expanded
}

/// Refuse before any write when an edit that would touch `hs` (including their viewport partners)
/// moves a locked image. A copy-only edit places new objects and is allowed.
pub(crate) fn refuse_coupled_moved(s: &Session, hs: &[Handle], copy: bool) -> Result<()> {
    let pairs = clip_pairs(s, hs);
    let expanded = expanded_handles(s, hs, copy, &pairs);
    crate::image_lock::refuse_moved(s, &expanded, copy)
}

/// How many objects one coupled copy of `hs` makes: the deduplicated live handles plus
/// the clipped-viewport partners they carry with them (the expansion `edit_entities`
/// performs). Array preflight counts with this, so MAXARRAY cannot be exceeded through
/// an unselected partner.
pub(crate) fn coupled_count(s: &Session, hs: &[Handle]) -> usize {
    let Ok(d) = s.doc() else { return hs.len() };
    let wanted: std::collections::HashSet<Handle> = hs.iter().copied().filter(|h| d.entity(*h).is_some()).collect();
    let mut seen = wanted.clone();
    for e in d.model.iter().chain(d.layouts.iter().flat_map(|l| l.entities.iter())).chain(d.blocks.values().flat_map(|b| b.entities.iter())) {
        if let EntityKind::Viewport(v) = &e.kind
            && let Some(clip) = v.clip
            && (wanted.contains(&e.handle) || wanted.contains(&clip))
        {
            seen.insert(e.handle);
            if d.entity(clip).is_some() {
                seen.insert(clip);
            }
        }
    }
    seen.len()
}

/// MIRROR's default hatch policy retains the fill direction while reflecting its boundary.
/// Keep this in the command layer: a reflection of an entire inserted block still transforms
/// all of its contents, rather than applying the policy for individually selected hatches.
pub(super) fn mirror_kind(k: &mut EntityKind, m: &Mat3, size: Option<&MirrorSize>) {
    // The file-defined line families are part of the hatch's fill direction too, so keep them.
    let retained = match k {
        EntityKind::Hatch(h) => Some((h.angle, h.gradient.as_ref().map(|g| g.angle), std::mem::take(&mut h.pattern_lines))),
        _ => None,
    };
    transform_reading_forward(k, m, size);
    if let (EntityKind::Hatch(h), Some((angle, gradient_angle, pattern_lines))) = (k, retained) {
        h.angle = angle;
        h.pattern_lines = pattern_lines;
        if let (Some(g), Some(angle)) = (&mut h.gradient, gradient_angle) {
            g.angle = angle;
        }
    }
}

/// `k` moved by `m` as MIRROR and grip MIRROR move an object: MTEXT has no backwards or
/// upside-down flags, so a reflection keeps its angle and it reads forward like a TEXT (#1169).
/// A reflected block reference is another matter: its contents turn with it (EXPLODE), so this
/// belongs to the commands and not to `EntityKind::transform`. The reference's own attributes stay
/// readable where that puts them (#4395). `size` is what [`mirror_size`] measured of `k`.
pub(crate) fn transform_reading_forward(k: &mut EntityKind, m: &Mat3, size: Option<&MirrorSize>) {
    if !m.is_mirroring() {
        return k.transform(m);
    }
    match k {
        EntityKind::MText(t) => {
            let angle = t.rotation;
            k.transform(m);
            if let EntityKind::MText(t) = k {
                t.rotation = angle;
                let span = if let Some(MirrorSize::Columns(w)) = size { Some(*w) } else { None };
                keep_mirrored_mtext_box(t, m, span);
            }
        }
        EntityKind::Insert(i) if !i.attribs.is_empty() => {
            let was = i.attribs.clone();
            k.transform(m);
            if let (EntityKind::Insert(i), Some(MirrorSize::Attribs(sizes))) = (k, size) {
                for ((a, was), (by, justified_left)) in i.attribs.iter_mut().zip(&was).zip(sizes) {
                    keep_readable(a, was, m, *by, *justified_left);
                }
            }
        }
        _ => k.transform(m),
    }
}

/// What a reflection has to know of an object's text as it is laid out.
pub(crate) enum MirrorSize {
    /// The width of an MTEXT's columns ([`mtext_span`]), for [`keep_mirrored_mtext_box`].
    Columns(f64),
    /// [`turned_over_by`] and [`justified_left`] of each attribute of a block reference.
    Attribs(Vec<(f64, bool)>),
}

/// The [`MirrorSize`] of `k`, for the reflection `m` to be given to [`transform_reading_forward`];
/// `None` for other objects and other transforms, which lay nothing out.
pub(crate) fn mirror_size(d: &Drawing, k: &EntityKind, m: &Mat3) -> Option<MirrorSize> {
    match k {
        _ if !m.is_mirroring() => None,
        EntityKind::MText(_) => mtext_span(d, k).map(MirrorSize::Columns),
        EntityKind::Insert(i) if !i.attribs.is_empty() => {
            Some(MirrorSize::Attribs(i.attribs.iter().map(|a| (turned_over_by(d, &a.text), justified_left(d, a))).collect()))
        }
        _ => None,
    }
}

/// The width an MTEXT with columns spans, as it is laid out: dynamic columns make as many columns
/// as the text needs, which the column count does not know. `None` for other objects and for an
/// MTEXT without columns, which spans its defined width.
fn mtext_span(d: &Drawing, k: &EntityKind) -> Option<f64> {
    let EntityKind::MText(t) = k else { return None };
    let columns = t.columns.as_ref()?;
    // The width does not depend on the angle, so lay the text out unturned: its column boxes are
    // then axis-aligned.
    let unturned = MText { rotation: 0.0, ..t.clone() };
    let (lo, hi) = cadcraft_render::layout_mtext_entity(d, &unturned)
        .column_bounds
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), b| (lo.min(b.min.x), hi.max(b.max.x)));
    Some(if lo <= hi { hi - lo } else { columns.total_width(t.width) })
}

/// The [`mirror_size`] of each object among `hs`, and of the partners `pairs` couples to them
/// (a viewport's boundary, which a malformed file may make a block reference), that a reflection `m`
/// moves, by handle. Read before an edit takes the drawing for writing, for the edit's closure to
/// look up.
fn mirror_sizes(d: &Drawing, hs: &[Handle], pairs: &[(Handle, Handle)], m: &Mat3) -> std::collections::HashMap<Handle, MirrorSize> {
    if !m.is_mirroring() {
        return std::collections::HashMap::new();
    }
    let partners = pairs.iter().flat_map(|(vp, clip)| [*vp, *clip]);
    hs.iter().copied().chain(partners).filter_map(|h| Some((h, mirror_size(d, &d.entity(h)?.kind, m)?))).collect()
}

/// After MIRROR's matrix `m` moved `t` and its angle was kept: when the mirror line crosses the
/// text's direction at right angles (a vertical line for horizontal text), move the insertion point
/// across the width of its columns (`span`, else the defined width), so the copy fills the box its
/// mirror image would. A left-attached copy then ends where the mirror image ends instead of running
/// back over the mirror line; the attachment stays.
///
/// The shift is `(dir - m·dir) / 2`, which is `dir`'s component along the mirror line's normal times
/// that normal. A reflection negates a vector along its normal, so mirroring the same line again
/// negates the shift and gives the insertion point back exactly, at any admitted angle. Along `dir`
/// itself the shift would not cancel: it would drift by the width times the angle off perpendicular.
///
/// A line along the text or at any other angle keeps the mirrored insertion point, and so does an
/// MTEXT without a defined width: only the font can measure that width.
fn keep_mirrored_mtext_box(t: &mut MText, m: &Mat3, span: Option<f64>) {
    if !(t.width.is_finite() && t.width > 0.0) {
        return;
    }
    let dir = Vec2::from_angle(t.rotation);
    let mirrored = m.apply_vec(dir);
    if mirrored.normalized().dot(dir) > -1.0 + 1e-9 {
        return;
    }
    let width = span.unwrap_or_else(|| t.columns.as_ref().map_or(t.width, |c| c.total_width(t.width)));
    // Attachment 1-9 runs left, centre, right along each row: the copy's insertion point moves by
    // a whole width for a left or right attachment and stays for a centred one.
    let column = f64::from((t.attach.clamp(1, 9) - 1) % 3);
    let across = (dir - mirrored) * 0.5;
    let shift = across * (width * (column - 1.0));
    t.insert.x += shift.x;
    t.insert.y += shift.y;
}

/// Reflect selected entities with the command policy that retains individual hatch fill directions.
/// Furnishings are arch data, not entities, so they are split off and edited in the same
/// command (its one undo step), like the move/copy/rotate paths.
pub(super) fn mirror_entities(s: &mut Session, hs: &[Handle], m: &Mat3, copy: bool) -> Result<Vec<Handle>> {
    let pairs = clip_pairs(s, hs);
    let sizes = mirror_sizes(s.doc()?, hs, &pairs, m);
    let done = apply_transform(s, hs, m, copy, |e| mirror_kind(&mut e.kind, m, sizes.get(&e.handle)))?;
    say_skipped(s, hs, copy);
    Ok(done)
}

/// Scale `hs` by `f` about `base` in 3D, as AutoCAD 2024's SCALE does: about the base point's XY,
/// and every height of the objects about its Z, their thickness too.
pub(crate) fn scale_entities(s: &mut Session, hs: &[Handle], base: Vec3, f: f64, copy: bool) -> Result<Vec<Handle>> {
    if hs.iter().any(|h| cadcraft_doc::arch::is_furnishing_handle(*h)) {
        return Err(bad("scale", "scale a furnishing with furnishing.edit size"));
    }
    if hs.iter().any(|h| cadcraft_doc::arch::is_post_handle(*h) || cadcraft_doc::arch::is_beam_handle(*h)) {
        return Err(bad("scale", "size a post or a beam with post.edit or beam.edit"));
    }
    if hs.iter().any(|h| arch_object(*h).is_some()) {
        return Err(bad("scale", "building parts keep their size: change it with the part's own edit command"));
    }
    let m = Mat3::scale_about(base.xy(), f);
    crate::image_lock::refuse_moved(s, hs, copy)?;
    refuse_ole_frames(s, hs, &m, copy)?;
    say_skipped(s, hs, copy);
    let pairs = clip_pairs(s, hs);
    let originals = if copy { Some(s.state()?.doc.clone()) } else { None };
    edit_entities(s, hs, copy, &pairs, |e| {
        e.kind.transform(&m);
        e.common.transform_moves(&m);
        // The elevation of a polyline or hatch runs along its normal: for one facing down it is the
        // height's negative, so the base point's height is negated too.
        let down = e.common.extrusion.z < 0.0 && matches!(e.kind, EntityKind::LwPolyline(_) | EntityKind::Hatch(_));
        e.kind.scale_heights(if down { -base.z } else { base.z }, f);
        e.common.thickness *= f;
        if let Some(d) = &originals {
            crate::assoc::refresh_copy(e, d);
        }
    })
}

/// The objects among `hs`, each once, that a transform cannot move (a 3D solid or proxy object
/// kept only as the tags read from the file, or a part of a building that only follows another): they
/// are left out of every transform and its count. `copy`: a copy leaves out other parts than a move.
pub(crate) fn skipped(s: &Session, hs: &[Handle], copy: bool) -> Vec<Handle> {
    let Ok(d) = s.doc() else { return Vec::new() };
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<Handle> = hs.iter().copied().filter(|h| d.entity(*h).is_some_and(|e| !e.kind.transforms()) && seen.insert(*h)).collect();
    if let Ok(plan) = building::Plan::of(s, hs, copy) {
        out.extend(plan.left_out().map(|(h, _)| h));
    }
    out
}

/// The `skipped` answer of a transform command: the handles of the objects it left out.
pub(crate) fn skipped_json(s: &Session, hs: &[Handle], copy: bool) -> Value {
    json!(skipped(s, hs, copy).iter().map(|h| h.hex()).collect::<Vec<_>>())
}

/// The `leftOut` answer of a transform command: the arch objects left out with their reasons.
pub(crate) fn left_out_json(s: &Session, hs: &[Handle], copy: bool) -> Value {
    let Ok(plan) = building::Plan::of(s, hs, copy) else { return Value::Null };
    let items: Vec<Value> =
        plan.left_out().map(|(h, why)| json!({ "id": arch_object(h).map_or_else(|| h.hex(), |o| o.label), "why": why })).collect();
    if items.is_empty() { Value::Null } else { json!(items) }
}

/// Tell on the command line how many of `hs` a transform leaves out ([`skipped`]).
pub(crate) fn say_skipped(s: &mut Session, hs: &[Handle], copy: bool) {
    let Ok(plan) = building::Plan::of(s, hs, copy) else { return };
    let left: Vec<(Handle, String)> = plan.left_out().collect();
    let entity_skipped = hs.iter().filter(|h| s.doc().ok().and_then(|d| d.entity(**h)).is_some_and(|e| !e.kind.transforms())).count();
    let total = entity_skipped + left.len();
    if total == 0 {
        return;
    }
    if total <= 3 {
        for (h, why) in &left {
            let label = arch_object(*h).map_or(h.hex(), |o| o.label);
            s.echo(format!("{label} was left out: {why}."));
        }
        if entity_skipped > 0 {
            s.echo(format!(
                "{entity_skipped} object{} this command cannot work on {} left out.",
                if entity_skipped == 1 { "" } else { "s" },
                if entity_skipped == 1 { "was" } else { "were" }
            ));
        }
    } else {
        s.echo(format!("{total} objects this command cannot work on were left out."));
    }
}

/// An OLE2FRAME only translates or scales uniformly (its corners stay axis aligned): refuse any other `m` before anything
/// changes, instead of reporting success and leaving the frame where it was.
pub(crate) fn refuse_ole_frames(s: &Session, hs: &[Handle], m: &Mat3, copy: bool) -> Result<()> {
    if cadcraft_doc::ole_frame_accepts(m) || !holds_ole_frame(s, hs, copy)? {
        return Ok(());
    }
    Err(ole_refusal())
}

/// The refusal for a transform an OLE2FRAME cannot take.
pub(crate) fn ole_refusal() -> crate::EngineError {
    crate::EngineError::Other(
        "An OLE object can only be moved, copied or scaled uniformly; other transforms (rotation, mirroring, non-uniform scale, alignment) are not supported.".into(),
    )
}

/// Whether `hs` holds an OLE2FRAME a transform would touch. An in-place edit (`copy` false) skips
/// an object on a locked layer (see edit_entities), so such a frame cannot be refused.
pub(crate) fn holds_ole_frame(s: &Session, hs: &[Handle], copy: bool) -> Result<bool> {
    let d = s.doc()?;
    Ok(hs.iter().any(|h| {
        d.entity(*h).is_some_and(|e| {
            let locked = !copy && d.layer(&e.common.layer).is_some_and(|l| l.locked);
            !locked && matches!(&e.kind, cadcraft_doc::EntityKind::Unknown(u) if u.is_ole_frame())
        })
    }))
}

/// `p` at the current elevation (ELEVATION), the Z AutoCAD gives a point entered without one.
pub(crate) fn at_elevation(s: &Session, p: Vec2) -> Vec3 {
    let z = s.try_doc().map(|d| d.header.f64("ELEVATION", 0.0)).filter(|z| z.is_finite());
    Vec3::new(p.x, p.y, z.unwrap_or(0.0))
}

/// Apply `edit` to each of `hs` still in the drawing, or to a copy of each when `copy`; an object
/// on a locked layer is left alone unless it is copied. The handles edited or made.
pub(super) fn edit_entities(
    s: &mut Session,
    hs: &[Handle],
    copy: bool,
    pairs: &[(Handle, Handle)],
    edit: impl Fn(&mut Entity),
) -> Result<Vec<Handle>> {
    // A clipped viewport and its boundary transform together (F15): transforming either
    // carries the other (`pairs`, gathered by the caller before any edit; on a copy, the
    // copied viewport is repointed at the copied boundary below). Stretch passes no
    // pairs and keeps unselected partners where they are.
    let expanded = expanded_handles(s, hs, copy, pairs);
    let hs: &[Handle] = &expanded;
    // Coupling can add a partner the caller did not name (a viewport's boundary entity, whose
    // handle a malformed file may name an IMAGE through). Refuse the whole edit if any object
    // that will actually move is a locked image, before any write.
    crate::image_lock::refuse_moved(s, hs, copy)?;
    // Nothing to edit leaves the drawing untouched, so the command records no empty undo step.
    let any = {
        let d = s.doc()?;
        hs.iter().any(|h| {
            d.space_of(*h).is_some()
                && d.entity(*h).is_some_and(|e| e.kind.transforms() && (copy || !d.layer(&e.common.layer).is_some_and(|l| l.locked)))
        })
    };
    if !any {
        return Ok(Vec::new());
    }
    // The copies are made and checked before any is added: a copy with infinite or undefined
    // numbers (a scaled length, a measurement with DIMLFAC applied) is refused with the drawing
    // untouched, instead of being seen in it until the command ends. The edit runs while the
    // copy still has its original's handle.
    let mut candidates: Vec<(Handle, cadcraft_doc::Space, Entity)> = Vec::new();
    if copy {
        let d = s.doc()?;
        let mut cache = cadcraft_doc::BlockBoundsCache::default();
        for h in hs {
            let Some(sp) = d.space_of(*h) else { continue };
            let Some(e) = d.entity(*h).filter(|e| e.kind.transforms()).map(|e| (**e).clone()) else { continue };
            let mut ne = e;
            crate::cmd::blocks::roomtag::cut(&mut ne);
            edit(&mut ne);
            if !crate::finite::entity_is_finite(d, &ne, &mut cache) {
                return Err(crate::EngineError::Other(crate::finite::too_large(*h)));
            }
            candidates.push((*h, sp, ne));
        }
    }
    let d = s.doc_mut()?;
    let had = d.groups.len();
    let mut out = Vec::new();
    let mut copies = Vec::new();
    for (h, sp, mut ne) in candidates {
        let nh = d.new_handle();
        ne.handle = nh;
        if let Some(st) = d.space_mut(&sp) {
            st.push(ne);
            out.push(nh);
            copies.push((h, nh));
        }
    }
    for h in hs.iter().filter(|_| !copy) {
        if d.space_of(*h).is_none() || d.entity(*h).is_some_and(|e| !e.kind.transforms()) {
            continue;
        }
        let locked = d.entity(*h).and_then(|e| d.layer(&e.common.layer)).is_some_and(|l| l.locked);
        if locked {
            continue;
        }
        d.modify_entity(*h, &edit)?;
        out.push(*h);
    }
    if copy && !copies.is_empty() {
        let map: std::collections::HashMap<Handle, Handle> = copies.iter().copied().collect();
        // A hatch copied together with its boundary follows the copied boundary.
        for (_, h) in &copies {
            let Some(EntityKind::Hatch(mut x)) = d.entity(*h).map(|e| e.kind.clone()) else { continue };
            if crate::cmd::hatch::remap_copied_sources(&mut x, &map) {
                d.modify_entity(*h, |e| e.kind = EntityKind::Hatch(x))?;
            }
        }
        for (vp, clip) in pairs {
            if let (Some(&new_vp), Some(&new_clip)) = (map.get(vp), map.get(clip)) {
                d.modify_entity(new_vp, |e| {
                    if let EntityKind::Viewport(v) = &mut e.kind {
                        v.clip = Some(new_clip);
                    }
                })?;
            }
        }
        crate::cmd::groups::replicate_groups_for_copies(d, &copies);
        crate::cmd::blocks::roomtag::relink(d, &copies);
        let picked = read_records(&d.foreign, &copies);
        keep_read_records(d, picked);
        crate::cmd::groups::tell_added(s, had);
    }
    Ok(out)
}

/// Read-time text records for copies, under the copies' handles ([`read_records`]).
pub(crate) struct ReadRecords {
    fits: Vec<(Handle, Vec<(cadcraft_doc::Text, std::sync::Arc<cadcraft_doc::TextStyle>)>)>,
    tags: Vec<(Handle, String)>,
}

/// The read-time text records `records` holds (a drawing's own, or those the clipboard took
/// with the objects) for the originals of `copies` (`(original, copy)`).
pub(crate) fn read_records(records: &cadcraft_doc::foreign::Foreign, copies: &[(Handle, Handle)]) -> ReadRecords {
    ReadRecords {
        fits: copies.iter().filter_map(|(from, to)| records.text_fits.get(from).map(|r| (*to, r.clone()))).collect(),
        tags: copies.iter().filter_map(|(from, to)| records.text_fit_tags.get(from).map(|t| (*to, t.clone()))).collect(),
    }
}

/// Give the copies in `d` their originals' read-time text records, so the writer takes a copied
/// text from a file as read, and keeps its stored baseline start, until it differs from how its
/// original was read. Without them a copy was judged by distance alone, and one whose string
/// grew by a letter kept the stale start (#3729). The records are picked before this call, so
/// nothing else holds the drawing's own while they are added: COPY with a count comes here once
/// for each copy, and must not copy all of them each time.
pub(crate) fn keep_read_records(d: &mut cadcraft_doc::Drawing, picked: ReadRecords) {
    if picked.fits.is_empty() && picked.tags.is_empty() {
        return;
    }
    let f = std::sync::Arc::make_mut(&mut d.foreign);
    f.text_fits.extend(picked.fits);
    f.text_fit_tags.extend(picked.tags);
}

pub(super) fn erase(s: &mut Session, hs: &[Handle]) -> Result<usize> {
    let d = s.doc()?;
    let free: Vec<Handle> = hs.iter().copied().filter(|h| !d.entity(*h).and_then(|e| d.layer(&e.common.layer)).is_some_and(|l| l.locked)).collect();
    let arch = crate::cmd::arch::delete::erase(s, &free)?;
    let n = erase_kept(s, &free)? + arch;
    s.set_selection(Vec::new());
    Ok(n)
}

pub(super) fn run_erase(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = targets(s, p)?;
    let n = erase(s, &hs)?;
    Ok(json!({ "erased": n }))
}

pub(super) fn delta_of(cmd: &str, p: &Value) -> Result<Vec2> {
    if let Some(d) = point_param(p, "delta") {
        return Ok(d);
    }
    let a = point_req(cmd, p, "from")?;
    let b = point_req(cmd, p, "to")?;
    Ok(b - a)
}

pub(super) fn run_move(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = targets(s, p)?;
    let d = delta_of("move", p)?;
    let skipped = skipped_json(s, &hs, false);
    let left_out = left_out_json(s, &hs, false);
    let moved = transform_entities(s, &hs, &Mat3::translate(d), false)?;
    let mut r = json!({ "moved": moved.len(), "skipped": skipped });
    if !left_out.is_null() {
        r["leftOut"] = left_out;
    }
    Ok(r)
}

pub(super) fn run_copy(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = targets(s, p)?;
    let d = delta_of("copy", p)?;
    let n = match p.get("count") {
        None => 1,
        Some(v) => v.as_u64().filter(|n| (1..=10_000).contains(n)).ok_or_else(|| bad("copy", "`count` must be an integer from 1 to 10000"))?,
    };
    let skipped = skipped_json(s, &hs, true);
    let left_out = left_out_json(s, &hs, true);
    say_skipped(s, &hs, true);
    let out = all_or_nothing(s, |s| {
        let mut out = Vec::new();
        for k in 1..=n {
            out.extend(transform_entities_quiet(s, &hs, &Mat3::translate(d * k as f64), true)?.into_iter().map(|h| h.hex()));
        }
        Ok(out)
    })?;
    let mut r = json!({ "handles": out, "skipped": skipped });
    if !left_out.is_null() {
        r["leftOut"] = left_out;
    }
    Ok(r)
}

pub(super) fn run_rotate(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = targets(s, p)?;
    let base = point_req("rotate", p, "base")?;
    let a = f64_req("rotate", p, "angle")?.to_radians();
    let copy = bool_or(p, "copy", false);
    let skipped = skipped_json(s, &hs, copy);
    let left_out = left_out_json(s, &hs, copy);
    let r = transform_entities(s, &hs, &Mat3::rotate_about(base, a), copy)?;
    let mut v = json!({ "handles": r.iter().map(|h| h.hex()).collect::<Vec<_>>(), "skipped": skipped });
    if !left_out.is_null() {
        v["leftOut"] = left_out;
    }
    Ok(v)
}

pub(super) fn run_scale(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = targets(s, p)?;
    let base = point_req("scale", p, "base")?;
    if p.get("x").is_some() || p.get("y").is_some() {
        if p.get("factor").is_some() {
            return Err(bad("scale", "Use either factor or both X and Y"));
        }
        // XY works in the UCS plane, but a Z that is not a number is still a bad base point.
        if p.get("base").and_then(|b| b.get(2)).is_some_and(|z| z.as_f64().is_none()) {
            return Err(bad("scale", "`base` Z must be a number"));
        }
        let copy = match p.get("copy") {
            None => false,
            Some(v) => v.as_bool().ok_or_else(|| bad("scale", "`copy` must be a boolean"))?,
        };
        return super::scale_xy::apply(s, &hs, base, f64_req("scale", p, "x")?, f64_req("scale", p, "y")?, copy);
    }
    let f = f64_req("scale", p, "factor")?;
    if f <= 0.0 {
        return Err(bad("scale", "factor must be positive"));
    }
    // A Z given with the base point, as AutoCAD takes one; without one, the current elevation.
    let base = match p.get("base").and_then(|b| b.get(2)) {
        Some(z) => z.as_f64().map(|z| Vec3::new(base.x, base.y, z)).ok_or_else(|| bad("scale", "`base` Z must be a number"))?,
        None => at_elevation(s, base),
    };
    let copy = bool_or(p, "copy", false);
    let skipped = skipped_json(s, &hs, copy);
    let left_out = left_out_json(s, &hs, copy);
    let r = scale_entities(s, &hs, base, f, copy)?;
    let mut v = json!({ "handles": r.iter().map(|h| h.hex()).collect::<Vec<_>>(), "skipped": skipped });
    if !left_out.is_null() {
        v["leftOut"] = left_out;
    }
    Ok(v)
}

/// Validate MIRROR parameters and apply the reflection, optionally replacing the source entities.
pub(super) fn run_mirror(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = targets(s, p)?;
    let a = point_req("mirror", p, "p1")?;
    let b = point_req("mirror", p, "p2")?;
    if a.near(b, cadcraft_geom::EPS) {
        return Err(bad("mirror", "mirror line points coincide"));
    }
    let erase_src = bool_or(p, "erase", false);
    let skipped = skipped_json(s, &hs, !erase_src);
    let left_out = left_out_json(s, &hs, !erase_src);
    let r = mirror_entities(s, &hs, &Mat3::mirror(a, b), !erase_src)?;
    let mut v = json!({ "handles": r.iter().map(|h| h.hex()).collect::<Vec<_>>(), "skipped": skipped });
    if !left_out.is_null() {
        v["leftOut"] = left_out;
    }
    Ok(v)
}

mod building;
mod framing;

#[cfg(test)]
mod tests {
    use cadcraft_doc::arch::{Furnishing, furnishing_handle};

    use super::*;

    fn add_furnishing(s: &mut Session, at: [f64; 2], rotation: f64) -> ArchId {
        s.doc_mut().unwrap().arch.push_furnishing(Furnishing {
            item: "armchair".into(),
            symbol: "sym".into(),
            name: "Armchair".into(),
            category: "Seating".into(),
            symbol_type: "chair".into(),
            at,
            rotation,
            size: [1.0, 1.0, 0.9],
            ..Default::default()
        })
    }

    #[test]
    fn the_move_tool_moves_a_selected_furnishing() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [1.0, 2.0], 15.0);
        s.set_selection(vec![furnishing_handle(id)]);
        let moved = s.execute("move", &json!({ "handles": [furnishing_handle(id).hex()], "delta": [3.0, 4.0] })).unwrap();
        assert_eq!(moved["moved"], 1);
        assert_eq!(s.doc().unwrap().arch.furnishing(id).unwrap().at, [4.0, 6.0]);
    }

    #[test]
    fn move_moves_a_furnishing() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [1.0, 2.0], 15.0);
        let moved = transform_entities(&mut s, &[furnishing_handle(id)], &Mat3::translate(Vec2::new(3.0, 4.0)), false).unwrap();
        assert_eq!(moved, vec![furnishing_handle(id)]);
        assert_eq!(s.doc().unwrap().arch.furnishing(id).unwrap().at, [4.0, 6.0]);
    }

    #[test]
    fn the_rotate_tool_turns_a_selected_furnishing() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [2.0, 3.0], 15.0);
        s.set_selection(vec![furnishing_handle(id)]);
        let h = furnishing_handle(id);
        let rotated = s.execute("rotate", &json!({ "handles": [h.hex()], "base": [0.0, 0.0], "angle": 90.0 })).unwrap();
        assert_eq!(rotated["handles"].as_array().unwrap().len(), 1);
        let f = s.doc().unwrap().arch.furnishing(id).unwrap();
        assert!((f.rotation - 105.0).abs() < 1e-9, "rotation={}", f.rotation);
    }

    #[test]
    fn a_hosted_furnishing_copied_or_moved_has_no_host() {
        let mut s = Session::new();
        let id = s.doc_mut().unwrap().arch.push_furnishing(Furnishing {
            item: "armchair".into(),
            symbol: "sym".into(),
            name: "Armchair".into(),
            category: "Seating".into(),
            symbol_type: "chair".into(),
            at: [2.0, 3.0],
            rotation: 15.0,
            size: [1.0, 1.0, 0.9],
            host: FurnishingHost::Wall { wall: ArchId(7) },
            ..Default::default()
        });
        let h = furnishing_handle(id);
        transform_entities(&mut s, &[h], &Mat3::translate(Vec2::new(1.0, 2.0)), false).unwrap();
        assert_eq!(s.doc().unwrap().arch.furnishing(id).unwrap().host, FurnishingHost::None);

        let copy = transform_entities(&mut s, &[h], &Mat3::translate(Vec2::new(4.0, 0.0)), true).unwrap();
        let copied = furnishing_id_of_handle(copy[0]).unwrap();
        assert_eq!(s.doc().unwrap().arch.furnishing(copied).unwrap().host, FurnishingHost::None);
    }

    #[test]
    fn moving_a_furnishing_is_one_undo_step() {
        let mut s = Session::new();
        let line_handle = s
            .doc_mut()
            .unwrap()
            .add(
                &cadcraft_doc::Space::Model,
                cadcraft_doc::Common::default(),
                cadcraft_doc::EntityKind::Line(cadcraft_doc::Line { a: Vec3::new(0.0, 0.0, 0.0), b: Vec3::new(1.0, 0.0, 0.0) }),
            )
            .unwrap();
        let id = add_furnishing(&mut s, [2.0, 3.0], 15.0);
        let original_at = s.doc().unwrap().arch.furnishing(id).unwrap().at;
        s.set_selection(vec![line_handle, furnishing_handle(id)]);
        let moved = s.execute("move", &json!({ "handles": [line_handle.hex(), furnishing_handle(id).hex()], "delta": [2.0, 3.0] })).unwrap();
        assert_eq!(moved["moved"], 2);
        let before = s.doc().unwrap().arch.furnishing(id).unwrap().at;
        assert_eq!(before, [4.0, 6.0]);
        assert!(s.undo().unwrap().is_some());
        assert_eq!(s.doc().unwrap().arch.furnishing(id).unwrap().at, original_at);
        assert!(s.undo().unwrap().is_none());
    }

    #[test]
    fn a_line_and_a_furnishing_move_together_in_one_undo_step() {
        let mut s = Session::new();
        let line_handle = s
            .doc_mut()
            .unwrap()
            .add(
                &cadcraft_doc::Space::Model,
                cadcraft_doc::Common::default(),
                cadcraft_doc::EntityKind::Line(cadcraft_doc::Line { a: Vec3::new(0.0, 0.0, 0.0), b: Vec3::new(1.0, 0.0, 0.0) }),
            )
            .unwrap();
        let id = add_furnishing(&mut s, [2.0, 3.0], 15.0);
        let original_at = s.doc().unwrap().arch.furnishing(id).unwrap().at;
        s.set_selection(vec![line_handle, furnishing_handle(id)]);
        let moved = s.execute("move", &json!({ "handles": [line_handle.hex(), furnishing_handle(id).hex()], "delta": [2.0, 3.0] })).unwrap();
        assert_eq!(moved["moved"], 2);
        let before = s.doc().unwrap().arch.furnishing(id).unwrap().at;
        assert_eq!(before, [4.0, 6.0]);
        assert!(s.undo().unwrap().is_some());
        assert_eq!(s.doc().unwrap().arch.furnishing(id).unwrap().at, original_at);
        assert!(s.undo().unwrap().is_none());
    }

    #[test]
    fn copy_count_makes_copies_at_the_interval() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [1.0, 2.0], 0.0);
        s.set_selection(vec![furnishing_handle(id)]);
        let p = json!({ "handle": furnishing_handle(id).hex(), "delta": [3.0, 0.0], "count": 3 });
        let r = run_copy(&mut s, &p).unwrap();
        assert_eq!(r["handles"].as_array().unwrap().len(), 3);
        let at = s.doc().unwrap().arch.furnishings.iter().map(|f| f.at).collect::<Vec<_>>();
        assert_eq!(at.iter().filter(|x| **x == [1.0, 2.0]).count(), 1);
        assert_eq!(at.iter().filter(|x| **x == [4.0, 2.0]).count(), 1);
        assert_eq!(at.iter().filter(|x| **x == [7.0, 2.0]).count(), 1);
        assert_eq!(at.iter().filter(|x| **x == [10.0, 2.0]).count(), 1);
    }

    #[test]
    fn copy_past_the_furnishing_cap_is_refused_and_changes_nothing() {
        let mut s = Session::new();
        for i in 0..MAX_FURNISHINGS {
            s.doc_mut().unwrap().arch.push_furnishing(Furnishing {
                id: ArchId(i as u32),
                item: format!("item-{i}"),
                symbol: "sym".into(),
                name: format!("Item {i}"),
                category: "Seating".into(),
                symbol_type: "chair".into(),
                at: [i as f64 * 0.1, 0.0],
                size: [1.0, 1.0, 0.9],
                ..Default::default()
            });
        }
        let id = ArchId(0);
        let before = s.doc().unwrap().arch.furnishings.len();
        let err = transform_entities(&mut s, &[furnishing_handle(id)], &Mat3::translate(Vec2::new(1.0, 0.0)), true).unwrap_err();
        assert!(err.to_string().contains("at most"));
        assert_eq!(s.doc().unwrap().arch.furnishings.len(), before);
    }

    #[test]
    fn mirror_reflects_and_marks_mirrored() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [3.0, 0.0], 30.0);
        let moved = transform_entities(&mut s, &[furnishing_handle(id)], &Mat3::mirror(Vec2::ZERO, Vec2::new(0.0, 1.0)), false).unwrap();
        assert_eq!(moved, vec![furnishing_handle(id)]);
        let f = s.doc().unwrap().arch.furnishing(id).unwrap();
        assert_eq!(f.at, [-3.0, 0.0]);
        assert!(f.mirrored);
    }

    #[test]
    fn rotate_about_a_base_turns_a_furnishing() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [3.0, 0.0], 30.0);
        let moved =
            transform_entities(&mut s, &[furnishing_handle(id)], &Mat3::rotate_about(Vec2::ZERO, std::f64::consts::FRAC_PI_2), false).unwrap();
        assert_eq!(moved, vec![furnishing_handle(id)]);
        let f = s.doc().unwrap().arch.furnishing(id).unwrap();
        assert!((f.at[0]).abs() < 1e-9);
        assert!((f.at[1] - 3.0).abs() < 1e-9);
        assert!((0.0..360.0).contains(&f.rotation));
    }

    #[test]
    fn rotating_clockwise_keeps_the_rotation_in_0_to_360() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [0.0, 0.0], 350.0);
        transform_entities(&mut s, &[furnishing_handle(id)], &Mat3::rotate_about(Vec2::ZERO, -std::f64::consts::FRAC_PI_2), false).unwrap();
        let f = s.doc().unwrap().arch.furnishing(id).unwrap();
        assert!(f.rotation >= 0.0 && f.rotation < 360.0);
    }

    #[test]
    fn scale_refuses_furnishings() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [1.0, 2.0], 0.0);
        let err = scale_entities(&mut s, &[furnishing_handle(id)], Vec3::ZERO, 2.0, false).unwrap_err();
        assert!(err.to_string().contains("scale a furnishing"));
    }

    #[test]
    fn transforms_are_one_undo_step() {
        let mut s = Session::new();
        let line_handle = s
            .doc_mut()
            .unwrap()
            .add(
                &cadcraft_doc::Space::Model,
                cadcraft_doc::Common::default(),
                cadcraft_doc::EntityKind::Line(cadcraft_doc::Line { a: Vec3::new(0.0, 0.0, 0.0), b: Vec3::new(1.0, 0.0, 0.0) }),
            )
            .unwrap();
        let id = add_furnishing(&mut s, [2.0, 3.0], 15.0);
        let original = s.doc().unwrap().arch.furnishing(id).unwrap().at;
        s.set_selection(vec![line_handle, furnishing_handle(id)]);
        s.execute("move", &json!({ "handles": [line_handle.hex(), furnishing_handle(id).hex()], "delta": [2.0, 3.0] })).unwrap();
        assert_eq!(s.doc().unwrap().arch.furnishing(id).unwrap().at, [4.0, 6.0]);
        assert!(s.undo().unwrap().is_some());
        assert_eq!(s.doc().unwrap().arch.furnishing(id).unwrap().at, original);
        assert!(s.undo().unwrap().is_none());
    }

    #[test]
    fn rotating_clockwise_keeps_the_rotation_in_0_to_360_old_name() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [0.0, 0.0], 350.0);
        transform_entities(&mut s, &[furnishing_handle(id)], &Mat3::rotate_about(Vec2::ZERO, -std::f64::consts::FRAC_PI_2), false).unwrap();
        let f = s.doc().unwrap().arch.furnishing(id).unwrap();
        assert!(f.rotation >= 0.0 && f.rotation < 360.0);
    }

    #[test]
    fn mirror_reflects_and_marks_mirrored_old_name() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [3.0, 0.0], 30.0);
        transform_entities(&mut s, &[furnishing_handle(id)], &Mat3::mirror(Vec2::ZERO, Vec2::new(0.0, 1.0)), false).unwrap();
        let f = s.doc().unwrap().arch.furnishing(id).unwrap();
        assert_eq!(f.at, [-3.0, 0.0]);
        assert!(f.mirrored);
    }

    #[test]
    fn move_moves_a_furnishing_old_name() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [1.0, 2.0], 15.0);
        let moved = transform_entities(&mut s, &[furnishing_handle(id)], &Mat3::translate(Vec2::new(3.0, 4.0)), false).unwrap();
        assert_eq!(moved, vec![furnishing_handle(id)]);
        assert_eq!(s.doc().unwrap().arch.furnishing(id).unwrap().at, [4.0, 6.0]);
    }

    #[test]
    fn rotate_about_a_base_turns_a_furnishing_old_name() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [3.0, 0.0], 30.0);
        let moved =
            transform_entities(&mut s, &[furnishing_handle(id)], &Mat3::rotate_about(Vec2::ZERO, std::f64::consts::FRAC_PI_2), false).unwrap();
        assert_eq!(moved, vec![furnishing_handle(id)]);
        let f = s.doc().unwrap().arch.furnishing(id).unwrap();
        assert!((f.at[0]).abs() < 1e-9);
        assert!((f.at[1] - 3.0).abs() < 1e-9);
        assert!((0.0..360.0).contains(&f.rotation));
    }

    #[test]
    fn copy_preserves_paints() {
        use cadcraft_doc::arch::{MaterialRef, Paint, Surface};
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [1.0, 2.0], 0.0);
        let d = s.doc_mut().unwrap();
        d.arch.paints.insert(
            Surface::Furnishing { furnishing: id, part: 0 }.key(),
            Paint { material: Some(MaterialRef::Item("oak".into())), ..Default::default() },
        );
        let copy = transform_entities(&mut s, &[furnishing_handle(id)], &Mat3::translate(Vec2::new(3.0, 0.0)), true).unwrap();
        let copied = furnishing_id_of_handle(copy[0]).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.paints.contains_key(&Surface::Furnishing { furnishing: id, part: 0 }.key()));
        assert!(d.arch.paints.contains_key(&Surface::Furnishing { furnishing: copied, part: 0 }.key()));
    }

    #[test]
    fn duplicate_handles_transformed_once() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [1.0, 2.0], 0.0);
        let h = furnishing_handle(id);
        let moved = transform_entities(&mut s, &[h, h], &Mat3::translate(Vec2::new(3.0, 4.0)), false).unwrap();
        assert_eq!(moved, vec![h]);
        assert_eq!(s.doc().unwrap().arch.furnishing(id).unwrap().at, [4.0, 6.0]);
    }

    #[test]
    fn rotation_normalization_edge_cases() {
        assert_eq!(norm_degrees(0.0), 0.0);
        assert_eq!(norm_degrees(360.0), 0.0);
        assert_eq!(norm_degrees(720.0), 0.0);
        assert_eq!(norm_degrees(-360.0), 0.0);
        assert_eq!(norm_degrees(-0.0), 0.0);
        assert_eq!(norm_degrees(359.9), 359.9);
        assert_eq!(norm_degrees(0.1), 0.1);
        assert_eq!(norm_degrees(f64::NAN), 0.0);
        assert_eq!(norm_degrees(f64::INFINITY), 0.0);
        assert_eq!(norm_degrees(f64::NEG_INFINITY), 0.0);
    }

    #[test]
    fn empty_selection_is_noop() {
        let mut s = Session::new();
        let moved = transform_entities(&mut s, &[], &Mat3::translate(Vec2::new(1.0, 2.0)), false).unwrap();
        assert!(moved.is_empty());
    }

    #[test]
    fn mirror_across_diagonal_line() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [3.0, 0.0], 0.0);
        let m = Mat3::mirror(Vec2::ZERO, Vec2::new(1.0, 1.0));
        let moved = transform_entities(&mut s, &[furnishing_handle(id)], &m, false).unwrap();
        assert_eq!(moved, vec![furnishing_handle(id)]);
        let f = s.doc().unwrap().arch.furnishing(id).unwrap();
        assert!((f.at[0]).abs() < 1e-9);
        assert!((f.at[1] - 3.0).abs() < 1e-9);
        assert!(f.mirrored);
        assert!((f.rotation - 90.0).abs() < 1e-9);
    }

    #[test]
    fn mirror_twice_returns_to_original() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [3.0, 2.0], 45.0);
        let m = Mat3::mirror(Vec2::ZERO, Vec2::new(1.0, 1.0));
        transform_entities(&mut s, &[furnishing_handle(id)], &m, false).unwrap();
        transform_entities(&mut s, &[furnishing_handle(id)], &m, false).unwrap();
        let f = s.doc().unwrap().arch.furnishing(id).unwrap();
        assert!((f.at[0] - 3.0).abs() < 1e-9);
        assert!((f.at[1] - 2.0).abs() < 1e-9);
        assert!(!f.mirrored);
        assert!((f.rotation - 45.0).abs() < 1e-9);
    }

    #[test]
    fn rotate_360_returns_to_original() {
        let mut s = Session::new();
        let id = add_furnishing(&mut s, [3.0, 2.0], 45.0);
        let m = Mat3::rotate_about(Vec2::ZERO, 2.0 * std::f64::consts::PI);
        let moved = transform_entities(&mut s, &[furnishing_handle(id)], &m, false).unwrap();
        assert_eq!(moved, vec![furnishing_handle(id)]);
        let f = s.doc().unwrap().arch.furnishing(id).unwrap();
        assert!((f.at[0] - 3.0).abs() < 1e-9);
        assert!((f.at[1] - 2.0).abs() < 1e-9);
        assert!((f.rotation - 45.0).abs() < 1e-9);
    }
}
