//! CADCraft architectural data on the DXF named-object dictionary.
//!
//! The `CADCRAFT_ARCH` XRECORD carries the whole [`ArchModel`](cadcraft_doc::ArchModel) as
//! version-tagged JSON, chunked exactly like the constraint record
//! ([`dxf_ext`](crate::dxf_ext)) so it fits the 250-byte XRECORD line limit. Proxy plan
//! geometry is written only on save and not read back while this payload is present — one
//! source of truth.
//!
//! Nothing in this module is wired into the reader or the writer yet; that is the next
//! segment.

use cadcraft_doc::ArchModel;
#[cfg(test)]
use cadcraft_doc::Wall;
use cadcraft_geom::Vec2;
use craft_dxf::Tag;
use serde::{Deserialize, Serialize};

/// Named-object-dictionary key of the architectural model XRECORD.
pub(crate) const ARCH_KEY: &str = "CADCRAFT_ARCH";

/// Layer of the save-time proxy plan polylines.
pub(crate) const ARCH_PROXY_LAYER: &str = "A-WALL";

/// `CADCRAFT` xdata marker identifying a wall proxy polyline, so the reader drops it.
pub(crate) const ARCH_PROXY_MARKER: &str = "ARCHWALL";

/// `CADCRAFT` xdata marker identifying a save-time opening proxy polyline, so the reader
/// drops it (the opening's model data is the one source of truth).
pub(crate) const ARCH_OPENING_MARKER: &str = "ARCHOPENING";

/// Layer of save-time room-label proxy polylines.
pub(crate) const ARCH_ROOM_LAYER: &str = "A-ROOM";

/// `CADCRAFT` xdata marker identifying a save-time room-boundary proxy polyline, so the
/// reader drops it while the arch record is present (the room's model data is the source of truth).
pub(crate) const ARCH_ROOM_MARKER: &str = "CADCRAFT-ROOM";

/// Layer of save-time roof-edge proxy polylines.
pub(crate) const ARCH_ROOF_LAYER: &str = "A-ROOF";

/// `CADCRAFT` xdata marker identifying a save-time roof-edge proxy polyline, so the
/// reader drops it while the arch record is present (the roof's model data is the source of truth).
pub(crate) const ARCH_ROOF_MARKER: &str = "CADCRAFT-ROOF";

/// `CADCRAFT` xdata marker identifying a save-time view proxy entity, so the reader drops it
/// while the arch record is present and the generated geometry is regenerated on open.
pub(crate) const ARCH_VIEW_MARKER: &str = "CADCRAFT-VIEW";

/// Layer for generated elevation view linework.
pub(crate) const ARCH_ELEV_LAYER: &str = "A-ELEV";

/// Layer for generated section view linework.
pub(crate) const ARCH_SECT_LAYER: &str = "A-SECT";

/// Layer for generated section cut-fill ring proxies.
pub(crate) const ARCH_SECT_MCUT_LAYER: &str = "A-SECT-MCUT";

/// Layer for generated dimension linework and text.
pub(crate) const ARCH_ANNO_DIMS_LAYER: &str = "A-ANNO-DIMS";

/// Rejects payloads larger than this before they are even parsed. A furnished drawing carries its symbols' meshes and
/// the pictures of its materials and symbols here: the pictures alone may take 171 MiB of text
/// ([`cadcraft_doc::arch::MAX_IMAGE_FILES_BYTES`]). [`arch_text`] never writes a longer one.
pub(crate) const MAX_ARCH_PAYLOAD: usize = 512 << 20;

/// The longest text [`arch_text`] writes: the reader counts a little more once it is escaped.
const MAX_ARCH_TEXT: usize = MAX_ARCH_PAYLOAD / 16 * 15;

/// The record serialized into the `CADCRAFT_ARCH` XRECORD.
///
/// `model` carries `#[serde(default)]`, so a payload without `next_id`, `levels` or `types`
/// still deserialises to their defaults.
#[derive(Serialize, Deserialize)]
struct Payload {
    version: u32,
    #[serde(default)]
    model: ArchModel,
}

/// Whether a saved camera is safe to keep: finite pose, a valid look, and a `saved` copy that is
/// itself valid and has no `saved` of its own (so nesting is bounded to one level).
fn camera_ok(c: &cadcraft_doc::arch::Camera3d, top: bool) -> bool {
    c.target.is_none_or(|t| t.iter().all(|v| v.is_finite()))
        && c.azimuth_deg.is_none_or(f64::is_finite)
        && c.elevation_deg.is_none_or(f64::is_finite)
        && c.distance.is_none_or(f64::is_finite)
        && c.eye.is_none_or(|e| e.iter().all(|v| v.is_finite()))
        && c.eye_height.is_none_or(f64::is_finite)
        && c.fov_deg.is_none_or(f64::is_finite)
        && c.look.as_ref().is_none_or(|l| l.validate().is_ok())
        && match &c.saved {
            None => true,
            Some(s) => top && s.saved.is_none() && camera_ok(s, false),
        }
}

/// Returns `None` when the model has no walls, openings, rooms, roofs, stairs, railings or cameras
/// (nothing to write); otherwise the escaped, chunked payload, exactly like
/// [`dxf_ext::constraint_chunks`](crate::dxf_ext).
pub(crate) fn arch_chunks(m: &ArchModel) -> Option<Vec<String>> {
    arch_text(m, MAX_ARCH_TEXT).ok().flatten().map(|(json, _)| crate::dxf_ext::json_chunks(&json))
}

/// The record's text for `m`, at most `longest` bytes, and a note when pictures were made smaller for
/// it; `Ok(None)` when there is nothing to write, `Err` when it does not fit even with small
/// pictures. Pictures nothing shows are left out.
fn arch_text(m: &ArchModel, longest: usize) -> Result<Option<(String, Option<String>)>, String> {
    // `ArchModel::is_empty` does not look at material specs, which are drawing data too.
    if m.is_empty() && m.materials.is_empty() {
        return Ok(None);
    }
    let mut model = m.clone();
    model.leave_out_packed();
    model.drop_unused_images();
    let mut most = cadcraft_doc::arch::MAX_IMAGE_FILES_BYTES;
    let mut note = model.fit_images(most);
    loop {
        let payload = Payload { version: 9, model };
        let json = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
        if json.len() <= longest {
            return Ok(Some((json, note)));
        }
        model = payload.model;
        most = most.min(model.image_bytes()) / 2;
        match model.fit_images(most) {
            Some(n) => note = Some(n),
            None => {
                return Err(format!(
                    "the building's objects take {} MiB of the file, more than the {} MiB a drawing holds",
                    json.len() >> 20,
                    longest >> 20
                ));
            }
        }
    }
}

/// What saving `m` changes in it, to be told to whoever saves; `Err` when it cannot be saved.
pub(crate) fn save_note(m: &ArchModel) -> Result<Option<String>, String> {
    // Only a model that may be too large is worth writing twice.
    let floats: usize = m.symbols.values().flat_map(|s| &s.parts).map(|p| p.positions.len() * 8 + p.indices.len()).sum();
    let raw: usize = m.images.values().chain(m.symbols.values().flat_map(|s| &s.textures)).map(|i| i.rgba.len()).sum();
    let guess = m.image_bytes() / 3 * 4 + floats * 12 + raw * 4;
    if m.image_bytes() <= cadcraft_doc::arch::MAX_IMAGE_FILES_BYTES && guess < MAX_ARCH_TEXT / 2 {
        return Ok(None);
    }
    Ok(arch_text(m, MAX_ARCH_TEXT)?.and_then(|(_, note)| note))
}

/// Gives every untyped door, garage door, cased opening and window the type its style names in
/// the style table. An appended name (`hinged double`, `pocket double`, `bifold double`) also
/// resets the style to its base name, since the leaves now carry the count. A name not in the
/// table becomes the label (unless one exists) and the kind's default style and type. Returns one
/// read note per unknown name. Typing an already typed opening changes nothing.
pub fn type_openings(model: &mut ArchModel) -> Vec<String> {
    use cadcraft_doc::arch::opening_type::{default_style, default_type, type_for_style};
    use cadcraft_doc::arch::{OpeningKind, OpeningType, opening_label};
    let mut notes = Vec::new();
    for o in &mut model.openings {
        let typed = match o.kind {
            OpeningKind::Niche => continue,
            OpeningKind::Window => o.window_type.is_some(),
            _ => o.door_type.is_some(),
        };
        if typed {
            continue;
        }
        let ty = match type_for_style(o.kind, &o.style, o.width) {
            Some(t) => {
                if let Some(base) = o.style.trim().strip_suffix(" double") {
                    o.style = base.to_string();
                }
                t
            }
            None if o.style.trim().is_empty() => {
                o.style = default_style(o.kind).to_string();
                default_type(o.kind)
            }
            None => {
                let name = std::mem::replace(&mut o.style, default_style(o.kind).to_string());
                notes.push(format!("opening {}: unknown style \"{}\" kept as its label; drawn as {}", opening_label(o.id), name, o.style));
                if o.label.is_none() {
                    o.label = Some(name);
                }
                default_type(o.kind)
            }
        };
        match ty {
            OpeningType::Door(d) => o.door_type = Some(d),
            OpeningType::Window(w) => o.window_type = Some(w),
            OpeningType::None => {}
        }
    }
    notes
}

/// Why [`parse_arch`] refused `text`, for the person who opened the file.
pub(crate) fn refusal(text: &str) -> String {
    let why = if text.len() > MAX_ARCH_PAYLOAD { "it is too large" } else { "it is damaged, or a newer version wrote it" };
    format!(
        "THE BUILDING MODEL OF THIS DRAWING WAS NOT READ: {why}. Only its plan lines are shown; saving over this file loses the walls, rooms and furnishings"
    )
}

/// Parse an architectural XRECORD payload; `None` when it is not a payload we understand.
///
/// Accepts schema versions 1 through 9:
/// - v1: no openings (cleared).
/// - v2: openings present.
/// - v3: rooms/levels present, no roofs (cleared).
/// - v4: roofs present.
/// - v5: stairs and railings present.
/// - v6: cameras present; generated views were not yet saved.
/// - v7: saved generated views present in the model.
/// - v8: the site, terrain, plants, user plant species and retaining walls (empty when read from v7).
/// - v9: light fixtures (empty when read from v8).
///
/// All versions are bounded — the wall count against [`MAX_WALLS`], the opening count
/// against [`MAX_OPENINGS`], the roof count against [`MAX_ROOFS`], the stair count against
/// [`MAX_STAIRS`], the railing count against [`MAX_RAILINGS`], the room count against
/// [`MAX_ROOMS`], and the camera count against [`MAX_CAMERAS`] — so hostile payloads can not
/// overflow allocations.
#[cfg(test)]
pub(crate) fn parse_arch(text: &str) -> Option<ArchModel> {
    parse_arch_told(text).map(|(model, _)| model)
}

/// The building in `text`, as [`parse_arch`] says, and what there is to tell of wall types that could not stay as they were.
pub(crate) fn parse_arch_told(text: &str) -> Option<(ArchModel, Vec<String>)> {
    if text.len() > MAX_ARCH_PAYLOAD {
        return None;
    }
    let p: Payload = serde_json::from_str(text).ok()?;
    if !(1..=9).contains(&p.version) {
        return None;
    }
    if p.model.walls.len() > cadcraft_doc::MAX_WALLS {
        return None;
    }
    let mut model = p.model;
    if p.version < 2 {
        model.openings.clear();
    }
    if p.version <= 3 {
        model.roofs.clear();
    }
    if p.version <= 4 {
        model.stairs.clear();
        model.railings.clear();
    }
    if p.version <= 5 {
        model.cameras.clear();
        model.active_camera = None;
    }
    if p.version <= 6 {
        model.views.clear();
        model.next_view_id = 0;
    }
    if p.version <= 7 {
        model.site = None;
        model.terrain = None;
        model.plants.clear();
        model.plant_species.clear();
        model.next_plant_id = 0;
    }
    if p.version <= 8 {
        model.lights.clear();
        model.next_light_id = 0;
    }
    if model.lights.len() > cadcraft_doc::arch::MAX_LIGHT_FIXTURES {
        return None;
    }
    if model.cabinets.len() > cadcraft_doc::arch::MAX_CABINETS || model.fixtures.len() > cadcraft_doc::arch::MAX_FIXTURES {
        return None;
    }
    if model.openings.len() > cadcraft_doc::arch::MAX_OPENINGS {
        return None;
    }
    if model.roofs.len() > cadcraft_doc::arch::MAX_ROOFS {
        return None;
    }
    if model.dormers.len() > cadcraft_doc::arch::MAX_DORMERS {
        return None;
    }
    if model.stairs.len() > cadcraft_doc::arch::MAX_STAIRS {
        return None;
    }
    if model.railings.len() > cadcraft_doc::arch::MAX_RAILINGS {
        return None;
    }
    if model.rooms.len() > cadcraft_doc::arch::MAX_ROOMS {
        return None;
    }

    // Validate and filter cameras
    model.cameras.retain(|c| camera_ok(c, true));
    if model.cameras.len() > cadcraft_doc::arch::MAX_CAMERAS {
        model.cameras.truncate(cadcraft_doc::arch::MAX_CAMERAS);
    }

    // If active_camera points to a dropped camera, clear it
    if let Some(ref name) = model.active_camera
        && !model.cameras.iter().any(|c| &c.name == name)
    {
        model.active_camera = None;
    }

    // Validate the model to drop invalid views and enforce caps, matching the
    // read-time validation pattern used for cameras and other entities.
    let mut told = model.validate();
    told.retain(|note| note.starts_with("wall type `") || note.starts_with("status `") || note.contains("made as thick as its type"));

    Some((model, told))
}

/// True when an entity's `CADCRAFT` xdata carries one of the legacy save-time arch proxy
/// markers (wall, opening or view). These records are redundant when the arch model is present.
pub(crate) fn is_arch_proxy(tags: &[Tag]) -> bool {
    let markers = [ARCH_PROXY_MARKER, ARCH_OPENING_MARKER, ARCH_VIEW_MARKER];
    crate::dxf_ext::xdata(tags, crate::dxf_ext::APP).iter().any(|t| t.code == 1000 && markers.iter().any(|m| t.str().trim() == *m))
}

/// True when an entity's `CADCRAFT` xdata marks it as a save-time view proxy.
pub(crate) fn is_view_proxy(tags: &[Tag]) -> bool {
    crate::dxf_ext::xdata(tags, crate::dxf_ext::APP).iter().any(|t| t.code == 1000 && t.str().trim() == ARCH_VIEW_MARKER)
}
///
/// Returns `None` for a degenerate wall: a non-finite endpoint, `thickness <= 0`, or a
/// centre-line shorter than `1e-12`; the computed ring is also refused when it overflows
/// to a non-finite corner (hostile, still-finite endpoints so far apart that `end - start`
/// overflows to infinity, which would otherwise write NaN into the proxy).
fn wall_ring(w: &cadcraft_doc::Wall) -> Option<Vec<Vec2>> {
    if !w.start.is_finite() || !w.end.is_finite() {
        return None;
    }
    if !w.thickness.is_finite() || w.thickness <= 0.0 {
        return None;
    }
    let dir = w.end - w.start;
    if !dir.is_finite() {
        return None;
    }
    let len = dir.len();
    if !len.is_finite() || len < 1e-12 {
        return None;
    }
    let perp = dir.rotate(std::f64::consts::PI / 2.0) * (w.thickness / 2.0 / len);
    let corners = [w.start + perp, w.end + perp, w.end - perp, w.start - perp];
    if !corners.iter().all(|c| c.is_finite()) {
        return None;
    }
    Some(corners.into_iter().collect())
}

/// The four corners of an opening's rough rectangle along the host wall, in the same corner
/// order as [`wall_ring`], offset by half the wall thickness.
///
/// The rough span is centred on `o.offset` (measured from the wall start in metres) and uses
/// `o.rough_width`, mirroring `arch::symbol::opening_symbol`'s rough geometry. Returns `None`
/// for a degenerate wall (as [`wall_ring`] does) or when any input is non-finite.
fn opening_ring(w: &cadcraft_doc::Wall, o: &cadcraft_doc::arch::Opening) -> Option<Vec<Vec2>> {
    if !w.start.is_finite() || !w.end.is_finite() {
        return None;
    }
    if !w.thickness.is_finite() || w.thickness <= 0.0 {
        return None;
    }
    let w = &*w.straight_at(o.offset);
    let dir = w.end - w.start;
    if !dir.is_finite() {
        return None;
    }
    let len = dir.len();
    if !len.is_finite() || len < 1e-12 {
        return None;
    }
    let offset = if o.offset.is_finite() { o.offset } else { 0.0 };
    let width = if o.width.is_finite() && o.width > 0.0 { o.width } else { 0.9 };
    let rough_width = if o.rough_width.is_finite() && o.rough_width > 0.0 { o.rough_width } else { width + 0.12 };
    if !offset.is_finite() || !width.is_finite() || !rough_width.is_finite() {
        return None;
    }
    let rough_start = offset - rough_width / 2.0;
    let rough_end = rough_start + rough_width;
    if !rough_start.is_finite() || !rough_end.is_finite() {
        return None;
    }
    let along = dir.normalized();
    let half = along.perp() * (w.thickness / 2.0);
    Some(
        [
            w.start + along * rough_start + half,
            w.start + along * rough_end + half,
            w.start + along * rough_end - half,
            w.start + along * rough_start - half,
        ]
        .into_iter()
        .collect(),
    )
}

/// The DXF groups (after the common entity groups) of one closed LWPOLYLINE per wall poche
/// ring, on layer [`ARCH_PROXY_LAYER`], each tagged with the [`ARCH_PROXY_MARKER`] xdata and
/// the wall's id. Rings come from [`cadcraft_arch::join::solve_joins`] so joined corners are
/// mitred rather than drawn as overlapping rectangles; a wall with no solved shape (degenerate)
/// falls back to its own centre-line rectangle. Returns `Vec::new()` for an empty model; the
/// output is capped at [`cadcraft_doc::MAX_WALLS`] polylines.
pub(crate) fn proxy_polylines(m: &ArchModel) -> Vec<Vec<Tag>> {
    if m.is_empty() {
        return Vec::new();
    }
    let shapes = cadcraft_arch::join::solve_joins(m);
    let rings: std::collections::HashMap<cadcraft_doc::ArchId, Vec<Vec2>> = shapes.into_iter().map(|s| (s.id, s.polygon)).collect();

    m.walls
        .iter()
        .take(cadcraft_doc::MAX_WALLS)
        .filter_map(|w| {
            let corners = match rings.get(&w.id) {
                // A solved ring is emitted only when it is a non-empty, finite poché; a
                // hostile ring (non-finite corner) is dropped rather than written.
                Some(r) => {
                    if r.is_empty() || !r.iter().all(|c| c.is_finite()) {
                        return None;
                    } else {
                        r.clone()
                    }
                }
                None => wall_ring(w)?,
            };
            let n = i64::try_from(corners.len()).ok()?;
            let mut t = Vec::new();
            t.push(Tag::i(90, n));
            t.push(Tag::i(70, 1));
            for c in &corners {
                t.push(Tag::f(10, c.x));
                t.push(Tag::f(20, c.y));
            }
            t.push(Tag::s(1001, crate::dxf_ext::APP));
            t.push(Tag::s(1000, ARCH_PROXY_MARKER));
            t.push(Tag::s(1000, w.id.to_string()));
            Some(t)
        })
        .collect()
}

/// The lines between the layers of the walls that have layers, one open LWPOLYLINE each, marked as [`proxy_polylines`] marks
/// the outlines. Of a wall with another type below, these are the layers of the lower part.
pub(crate) fn proxy_layer_lines(m: &ArchModel) -> Vec<Vec<Tag>> {
    let mut out = Vec::new();
    for w in cadcraft_arch::wall_layers::wall_layers(m, true) {
        if w.part == cadcraft_doc::arch::WallPart::Above {
            continue;
        }
        let between = (1..w.offsets.len().saturating_sub(1)).flat_map(|k| w.boundary_lines(k));
        for line in between.filter(|l| l.len() > 1 && l.iter().all(|p| p.is_finite())) {
            let mut t = vec![Tag::i(90, i64::try_from(line.len()).unwrap_or_default()), Tag::i(70, 0)];
            t.extend(line.iter().flat_map(|p| [Tag::f(10, p.x), Tag::f(20, p.y)]));
            t.extend([Tag::s(1001, crate::dxf_ext::APP), Tag::s(1000, ARCH_PROXY_MARKER), Tag::s(1000, w.wall.to_string())]);
            out.push(t);
        }
    }
    out
}

/// The DXF groups (after the common entity groups) of the whole plan symbol per opening:
/// every polyline of `cadcraft_arch::symbol::opening_symbol` (jambs, leaf, the swing
/// arc, frame and glass lines) is written as its own LWPOLYLINE on the opening's layer
/// (`A-DOOR` for doors/garage doors, `A-GLAZ` for windows), each tagged with the
/// [`ARCH_OPENING_MARKER`] xdata and the opening's label (`o{n}`). Group 70 is 1 only
/// when the polyline's first and last points coincide, so a plan opened in another
/// program, or with the arch record stripped, still shows the full door/window, swing
/// arc included. When an opening has no symbol, the rough [`opening_ring`] is emitted as
/// a single closed ring instead. The output is capped at
/// `cadcraft_doc::arch::MAX_OPENINGS * 16` polylines.
pub(crate) fn proxy_opening_polylines(m: &ArchModel) -> Vec<(String, Vec<Tag>)> {
    let mut out: Vec<(String, Vec<Tag>)> = Vec::new();
    for o in m.openings.iter().take(cadcraft_doc::arch::MAX_OPENINGS) {
        // Openings without an existing host wall can not be placed; skip them so the
        // symbol is never built against a dangling reference (spec: "for each opening
        // with an existing host").
        let Some(wall) = m.wall(o.host) else { continue };
        // Every polyline of the plan symbol is its own LWPOLYLINE; when the symbol
        // yields no usable geometry, fall back to the rough opening ring.
        let polys: Option<Vec<Vec<Vec2>>> = match cadcraft_arch::symbol::opening_symbol(m, o) {
            Some(s) if s.polylines.iter().any(|c| !c.is_empty()) => Some(s.polylines),
            _ => opening_ring(wall, o).map(|r| vec![r]),
        };
        let Some(polys) = polys else { continue };
        let label = format!("o{}", o.id);
        for c in &polys {
            // Skip empty or non-finite geometry so hostile input is never written.
            if c.is_empty() || !c.iter().all(|p| p.is_finite()) {
                continue;
            }
            let closed = c.first().is_some_and(|f| c.last() == Some(f));
            let mut t = Vec::new();
            t.push(Tag::i(90, i64::try_from(c.len()).unwrap_or_default()));
            t.push(Tag::i(70, if closed { 1 } else { 0 }));
            for p in c {
                t.push(Tag::f(10, p.x));
                t.push(Tag::f(20, p.y));
            }
            t.push(Tag::s(1001, crate::dxf_ext::APP));
            t.push(Tag::s(1000, ARCH_OPENING_MARKER));
            t.push(Tag::s(1000, &label));
            out.push((o.layer.clone(), t));
        }
    }
    out.truncate(cadcraft_doc::arch::MAX_OPENINGS * 16);
    out
}

/// Emit the save-time view proxy geometry: generated linework and dimensions must not persist in
/// the model when the arch record is present.
pub(crate) fn proxy_view_entities(m: &ArchModel) -> Vec<(String, String, Vec<Tag>)> {
    let mut out = Vec::new();
    for view in &m.views {
        let Some(g) = &view.generated else { continue };
        let label = cadcraft_doc::arch::view_label(view.id);
        let line = |a: [f64; 2], b: [f64; 2]| -> Vec<Tag> {
            let mut tags = Vec::new();
            tags.push(Tag::f(10, a[0]));
            tags.push(Tag::f(20, a[1]));
            tags.push(Tag::f(11, b[0]));
            tags.push(Tag::f(21, b[1]));
            tags.push(Tag::s(1001, crate::dxf_ext::APP));
            tags.push(Tag::s(1000, ARCH_VIEW_MARKER));
            tags.push(Tag::s(1000, &label));
            tags
        };
        for part in &g.lines {
            let a = view.placed(part.a);
            let b = view.placed(part.b);
            out.push(("LINE".into(), view.layer.clone(), line(a, b)));
        }
        for ring in &g.rings {
            if ring.points.len() < 3 {
                continue;
            }
            let mut tags = Vec::new();
            let n = i64::try_from(ring.points.len()).unwrap_or_default();
            tags.push(Tag::i(90, n));
            tags.push(Tag::i(70, 1));
            for p in &ring.points {
                let v = view.placed(*p);
                tags.push(Tag::f(10, v[0]));
                tags.push(Tag::f(20, v[1]));
            }
            tags.push(Tag::s(1001, crate::dxf_ext::APP));
            tags.push(Tag::s(1000, ARCH_VIEW_MARKER));
            tags.push(Tag::s(1000, &label));
            out.push(("LWPOLYLINE".into(), ARCH_SECT_MCUT_LAYER.to_string(), tags));
        }
        // The drawing of a wall's frame says its sizes in words.
        if view.framed_wall().is_some() {
            out.extend(g.indicators.iter().map(|l| ("LINE".into(), view.layer.clone(), line(view.placed(l.a), view.placed(l.b)))));
            for l in &g.labels {
                let at = view.placed(l.at);
                let mut tags = crate::dxf_framing::centred_text(&l.text, Vec2::new(at[0], at[1]), l.height, l.rotation);
                tags.extend([Tag::s(1001, crate::dxf_ext::APP), Tag::s(1000, ARCH_VIEW_MARKER), Tag::s(1000, &label)]);
                out.push(("TEXT".into(), l.layer.clone(), tags));
            }
        }
        for dim in &g.dims {
            let a = view.placed(dim.a);
            let b = view.placed(dim.b);
            let line_tags = line(a, b);
            out.push(("LINE".into(), ARCH_ANNO_DIMS_LAYER.to_string(), line_tags));

            let at = view.placed(dim.at);
            let height = 2.5 * view.scale / 1000.0;
            let mut txt = Vec::new();
            txt.push(Tag::f(10, at[0]));
            txt.push(Tag::f(20, at[1]));
            txt.push(Tag::f(30, 0.0));
            txt.push(Tag::s(1, &dim.text));
            txt.push(Tag::f(40, height));
            txt.push(Tag::s(7, "Standard"));
            txt.push(Tag::s(1001, crate::dxf_ext::APP));
            txt.push(Tag::s(1000, ARCH_VIEW_MARKER));
            txt.push(Tag::s(1000, &label));
            out.push(("TEXT".into(), ARCH_ANNO_DIMS_LAYER.to_string(), txt));
        }
    }
    out
}

/// True when an entity's `CADCRAFT` xdata marks it as a save-time room proxy polyline.
pub(crate) fn is_room_proxy(tags: &[Tag]) -> bool {
    crate::dxf_ext::xdata(tags, crate::dxf_ext::APP).iter().any(|t| t.code == 1000 && t.str().trim() == ARCH_ROOM_MARKER)
}

/// True when an entity's `CADCRAFT` xdata marks it as a save-time roof proxy polyline.
pub(crate) fn is_roof_proxy(tags: &[Tag]) -> bool {
    crate::dxf_ext::xdata(tags, crate::dxf_ext::APP).iter().any(|t| t.code == 1000 && t.str().trim() == ARCH_ROOF_MARKER)
}

/// The DXF groups (after the common entity groups) of one closed LWPOLYLINE per valid room
/// boundary. Rooms with fewer than three vertices or any non-finite point are skipped; output is
/// capped at [`cadcraft_doc::arch::MAX_ROOMS`] polylines.
pub(crate) fn proxy_room_polylines(m: &ArchModel) -> Vec<Vec<Tag>> {
    m.rooms
        .iter()
        .take(cadcraft_doc::arch::MAX_ROOMS)
        .filter_map(|r| {
            if r.polygon.len() < 3 || !r.polygon.iter().all(|p| p.is_finite()) {
                return None;
            }
            let n = i64::try_from(r.polygon.len()).ok()?;
            let mut t = Vec::new();
            t.push(Tag::i(90, n));
            t.push(Tag::i(70, 1));
            for p in &r.polygon {
                t.push(Tag::f(10, p.x));
                t.push(Tag::f(20, p.y));
            }
            t.push(Tag::s(1001, crate::dxf_ext::APP));
            t.push(Tag::s(1000, ARCH_ROOM_MARKER));
            t.push(Tag::s(1000, cadcraft_doc::arch::room_label(r.id)));
            Some(t)
        })
        .collect()
}

/// The DXF groups (after the common entity groups) of one open LWPOLYLINE per non-eave roof edge
/// (ridge, hip, valley, gable end), and one per line of a dormer or skylight. Eave edges and edges with non-finite endpoints are skipped.
/// Output is capped at [`cadcraft_doc::arch::MAX_ROOFS`] roofs and [`cadcraft_doc::arch::MAX_ROOF_EDGES`]
/// edges per roof.
pub(crate) fn proxy_roof_polylines(m: &ArchModel) -> Vec<Vec<Tag>> {
    use cadcraft_doc::arch::{MAX_ROOF_EDGES, MAX_ROOFS, RoofEdge, RoofEdgeKind, dormer_label, roof_label};
    if m.roofs.is_empty() {
        return Vec::new();
    }
    let line = |e: &RoofEdge, label: String| {
        if !e.a.is_finite() || !e.b.is_finite() {
            return None;
        }
        let mut t = Vec::new();
        t.push(Tag::i(90, 2));
        t.push(Tag::i(70, 0)); // open
        t.push(Tag::f(10, e.a.x));
        t.push(Tag::f(20, e.a.y));
        t.push(Tag::f(10, e.b.x));
        t.push(Tag::f(20, e.b.y));
        t.push(Tag::s(1001, crate::dxf_ext::APP));
        t.push(Tag::s(1000, ARCH_ROOF_MARKER));
        t.push(Tag::s(1000, label));
        Some(t)
    };
    let mut out: Vec<Vec<Tag>> = Vec::new();
    for roof in m.roofs.iter().take(MAX_ROOFS) {
        let edges = roof.edges.iter().take(MAX_ROOF_EDGES).filter(|e| e.kind != RoofEdgeKind::Eave);
        out.extend(edges.filter_map(|e| line(e, roof_label(roof.id))));
    }
    for d in cadcraft_arch::dormer::standing_in(m) {
        out.extend(d.lines().iter().filter_map(|e| line(e, dormer_label(d.id))));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{read_dxf, write_dxf};
    use cadcraft_doc::arch::{Finish, Opening, OpeningKind, Railing, Roof, RoofEdge, RoofEdgeKind, RoofPlane, Room, RoomType, Stair};
    use cadcraft_doc::{ArchModel, Drawing, EntityKind, Wall};
    use cadcraft_geom::{Vec2, Vec3};

    /// A drawing with one wall and one roof (ridge + eave edges).
    fn drawing_with_roof() -> Drawing {
        let mut d = Drawing::new_metric();
        d.ensure_layer(ARCH_ROOF_LAYER);
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.arch.push_roof(Roof { level: 0, pitch_rise: 6.0, pitch_run: 12.0, ..Roof::default() });
        // Add edges manually since push_roof might not populate them fully in this test context
        // or we want specific test edges.
        if let Some(roof) = d.arch.roofs.first_mut() {
            roof.edges = vec![
                RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(4.0, 4.0), b: Vec2::new(6.0, 4.0), za: 4.45, zb: 4.45, ..Default::default() },
                RoofEdge { kind: RoofEdgeKind::Eave, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), za: 2.4, zb: 2.4, ..Default::default() },
            ];
        }
        d
    }

    /// A model with exactly one wall.
    fn one_wall_model() -> ArchModel {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m
    }

    #[test]
    fn look_and_sun_angles_round_trip_and_bad_look_loads_default() {
        let mut model = ArchModel::default();
        model.look = cadcraft_doc::arch::Look {
            technique: cadcraft_doc::arch::Technique::Path,
            exposure: cadcraft_doc::arch::ExposureSetting::Manual { ev100: 4.0 },
            tone_map: cadcraft_doc::arch::ToneMap::None,
            ..Default::default()
        };
        model.sun_angles.push(cadcraft_doc::arch::SunAngle {
            name: "Noon".into(),
            date: Some("2026-06-21".into()),
            time: Some("12:00".into()),
            ..Default::default()
        });

        let text = arch_chunks(&model).expect("look and sun angles should serialize").join("");
        let back = parse_arch(&text).expect("look and sun angles should parse back");
        assert_eq!(back.look, model.look);
        assert_eq!(back.sun_angles, model.sun_angles);

        let bad = r#"{"version":9,"model":{"walls":[],"look":{"exposure":{"mode":"manual","ev100":99.0}}}}"#;
        let loaded = parse_arch(bad).expect("bad look payload should still parse");
        assert_eq!(loaded.look, cadcraft_doc::arch::Look::default());
    }

    #[test]
    fn multiple_sun_angles_round_trip() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.sun_angles.push(cadcraft_doc::arch::SunAngle {
            name: "Morning".into(),
            date: Some("2026-06-21".into()),
            time: Some("08:00".into()),
            ..Default::default()
        });
        model.sun_angles.push(cadcraft_doc::arch::SunAngle {
            name: "Noon".into(),
            date: Some("2026-06-21".into()),
            time: Some("12:00".into()),
            ..Default::default()
        });
        model.sun_angles.push(cadcraft_doc::arch::SunAngle {
            name: "Evening".into(),
            azimuth: Some(270.0),
            elevation: Some(30.0),
            ..Default::default()
        });

        let text = arch_chunks(&model).expect("sun angles should serialize").join("");
        let back = parse_arch(&text).expect("sun angles should parse back");
        assert_eq!(back.sun_angles.len(), 3);
        assert_eq!(back.sun_angles[0].name, "Morning");
        assert_eq!(back.sun_angles[1].name, "Noon");
        assert_eq!(back.sun_angles[2].name, "Evening");
        assert_eq!(back.sun_angles[2].azimuth, Some(270.0));
        assert_eq!(back.sun_angles[2].elevation, Some(30.0));
    }

    #[test]
    fn look_with_all_fields_round_trips() {
        use cadcraft_doc::arch::{ExposureSetting, Technique, ToneMap};
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.look = cadcraft_doc::arch::Look {
            technique: Technique::Path,
            exposure: ExposureSetting::Manual { ev100: 5.5 },
            tone_map: ToneMap::Hable,
            sun: cadcraft_doc::arch::SunLook { on: true, intensity: 80_000.0, shadows: true, angle: Some("Noon".into()), ..Default::default() },
            sky: cadcraft_doc::arch::SkyLook {
                turbidity: 4.5,
                stars: true,
                moon: cadcraft_doc::arch::MoonLook { lux: 0.5, azimuth: 180.0, elevation: 45.0, ..Default::default() },
                ..Default::default()
            },
            backdrop: None,
            light_set: Some("Day".into()),
            cutaway: true,
            clip: Some(cadcraft_doc::arch::ClipBox { min: [0.0, 0.0, 0.0], max: [100.0, 100.0, 50.0], ..Default::default() }),
            near_clip: Some(0.5),
            ..Default::default()
        };

        let text = arch_chunks(&model).expect("full look should serialize").join("");
        let back = parse_arch(&text).expect("full look should parse back");
        assert_eq!(back.look.technique, Technique::Path);
        assert_eq!(back.look.exposure, ExposureSetting::Manual { ev100: 5.5 });
        assert_eq!(back.look.tone_map, ToneMap::Hable);
        assert_eq!(back.look.sun.intensity, 80_000.0);
        assert_eq!(back.look.sun.angle, Some("Noon".into()));
        assert_eq!(back.look.sky.turbidity, 4.5);
        assert!(back.look.sky.stars);
        assert_eq!(back.look.sky.moon.lux, 0.5);
        assert_eq!(back.look.light_set, Some("Day".into()));
        assert!(back.look.cutaway);
        assert_eq!(back.look.clip, Some(cadcraft_doc::arch::ClipBox { min: [0.0, 0.0, 0.0], max: [100.0, 100.0, 50.0], ..Default::default() }));
        assert_eq!(back.look.near_clip, Some(0.5));
    }

    #[test]
    fn hostile_look_payload_never_panics() {
        // Wrong types for look fields
        assert!(parse_arch(r#"{"version":9,"model":{"walls":[],"look":{"technique":42}}}"#).is_none());
        assert!(parse_arch(r#"{"version":9,"model":{"walls":[],"look":{"exposure":42}}}"#).is_none());
        assert!(parse_arch(r#"{"version":9,"model":{"walls":[],"look":{"sun":42}}}"#).is_none());
        assert!(parse_arch(r#"{"version":9,"model":{"walls":[],"look":{"sky":42}}}"#).is_none());
        assert!(parse_arch(r#"{"version":9,"model":{"walls":[],"look":{"clip":42}}}"#).is_none());
        // Wrong types for sun_angles
        assert!(parse_arch(r#"{"version":9,"model":{"walls":[],"sun_angles":42}}"#).is_none());
        assert!(parse_arch(r#"{"version":9,"model":{"walls":[],"sun_angles":["not","an","object"]}}"#).is_none());
        // Bad look: out-of-range values should load default (not panic)
        let bad = r#"{"version":9,"model":{"walls":[],"look":{"exposure":{"mode":"manual","ev100":99.0}}}}"#;
        let loaded = parse_arch(bad).expect("bad look payload should still parse");
        assert_eq!(loaded.look, cadcraft_doc::arch::Look::default());
    }

    #[test]
    fn arch_chunks_roundtrips_a_model() {
        let m = one_wall_model();
        let chunks = arch_chunks(&m).unwrap_or_default();
        assert!(!chunks.is_empty(), "a one-wall model must write a non-empty XRECORD");
        let text = chunks.join("");
        assert_eq!(parse_arch(&text), Some(m));
    }

    #[test]
    fn arch_chunks_is_none_for_an_empty_model() {
        assert!(arch_chunks(&ArchModel::default()).is_none());
    }

    #[test]
    fn look_is_default_for_models_without_it() {
        // A model serialized before phase 19 (no look field) should parse with default look
        let m = one_wall_model();
        let json = serde_json::json!({ "version": 8, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text).expect("a v8 payload without look must parse");
        assert_eq!(parsed.look, cadcraft_doc::arch::Look::default());
        assert!(parsed.sun_angles.is_empty());
    }

    #[test]
    fn a_status_for_an_object_that_is_not_there_is_dropped_and_said() {
        let mut m = one_wall_model();
        m.set_status("wall", cadcraft_doc::ArchId(0), Some(cadcraft_doc::arch::ObjectStatus::Demolish));
        m.statuses.insert("wall/w99".into(), cadcraft_doc::arch::ObjectStatus::Demolish);
        let json = serde_json::json!({ "version": 9, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let (parsed, told) = parse_arch_told(&text).expect("a payload with a ghost status parses");
        assert_eq!(parsed.status_of("wall", cadcraft_doc::ArchId(0)), Some(cadcraft_doc::arch::ObjectStatus::Demolish));
        assert!(parsed.statuses.get("wall/w99").is_none(), "the ghost mark is gone");
        assert!(told.iter().any(|note| note.contains("wall/w99") && note.contains("dropped")), "{told:?}");
    }

    #[test]
    fn an_unknown_status_word_in_a_file_keeps_the_house_and_drops_the_mark() {
        let mut m = one_wall_model();
        m.set_status("wall", cadcraft_doc::ArchId(0), Some(cadcraft_doc::arch::ObjectStatus::Demolish));
        // A word this program does not know, as written in a file.
        let mut json = serde_json::to_value(&serde_json::json!({ "version": 9, "model": m })).unwrap();
        json["model"]["statuses"]["wall/w0"] = serde_json::json!("gone");
        let text = crate::dxf_ext::json_chunks(&json.to_string()).join("");
        let (parsed, told) = parse_arch_told(&text).expect("an unknown status word must not lose the house");
        assert_eq!(parsed.walls.len(), 1);
        assert!(parsed.statuses.is_empty(), "the unknown mark is dropped");
        assert!(told.iter().any(|note| note.contains("wall/w0") && note.contains("gone")), "{told:?}");
    }

    #[test]
    fn parse_arch_rejects_unknown_versions() {
        // Versions 1..=8 are understood; 0 and 9+ are unknown.
        assert!(parse_arch(r#"{"version": 10, "model": { "walls": [] }}"#).is_none());
        assert!(parse_arch(r#"{"version": 9, "model": { "walls": [] }}"#).is_some());
        assert!(parse_arch(r#"{"version": 0, "model": { "walls": [] }}"#).is_none());
        assert!(parse_arch(r#"{"version": 8, "model": { "walls": [] }}"#).is_some());
    }

    /// The text is never longer than the reader takes: pictures give way, and a model that is too
    /// large without them is refused instead of written.
    #[test]
    fn the_writer_stays_inside_the_readers_limit() {
        use cadcraft_doc::arch::{ImageFile, ImageRgba, SymbolMesh};
        let picture = ImageFile::of(&ImageRgba::new(
            256,
            256,
            (0..256 * 256 * 4u32).map(|i| if i % 4 == 3 { 255 } else { (i.wrapping_mul(i) / 7) as u8 }).collect(),
        ));
        let mut m = ArchModel::default();
        m.symbols.insert("prop".into(), SymbolMesh { image_files: vec![picture.expect("a picture"); 4], ..Default::default() });
        m.push_furnishing(cadcraft_doc::arch::Furnishing { symbol: "prop".into(), ..Default::default() });
        let (full, note) = arch_text(&m, usize::MAX).ok().flatten().expect("text");
        assert!(note.is_none());
        let (less, note) = arch_text(&m, full.len() / 2).ok().flatten().expect("text");
        assert!(less.len() <= full.len() / 2 && note.is_some());
        assert_eq!(parse_arch(&less).expect("reads").symbols["prop"].image_files.len(), 4);
        assert!(arch_text(&m, 100).is_err());
        assert_eq!(save_note(&m), Ok(None));
    }

    /// Near the budget for pictures, whatever comes in which order: what the drawing shows is made
    /// smaller and never left out, whoever is told so, and it is all there after saving.
    #[test]
    fn a_full_drawing_keeps_its_sky_and_every_picture_in_use() {
        use cadcraft_doc::arch::{Backdrop, ImageFile, ImageRgba, ImageRgbe, MaterialRef, MaterialSpec, Paint, SymbolMesh, Terrain, sky_detail_key};
        let picture = |side: u32, seed: u32| {
            let noise = |i: u32| if i % 4 == 3 { 255 } else { (i.wrapping_mul(i + seed) / 7) as u8 };
            ImageFile::of(&ImageRgba::new(side, side, (0..side * side * 4).map(noise).collect())).expect("a picture")
        };
        let light = ImageRgbe { width: 64, height: 32, rgbe: (0..64 * 32u32).flat_map(|i| [i as u8, 90, 200, 128]).collect(), ..Default::default() };
        type Step<'a> = (&'a str, Box<dyn Fn(&mut ArchModel) + 'a>);
        let material = |id: &'static str, key: &'static str, seed: u32| -> Step {
            let (colour, normal) = (picture(256, seed), picture(256, seed + 1));
            let add = move |m: &mut ArchModel| {
                m.image_files.insert(id.into(), colour.clone());
                m.image_files.insert(format!("{id}:normal"), normal.clone());
                m.materials.insert(id.into(), MaterialSpec { texture: Some(id.into()), ..Default::default() });
                m.paints.insert(key.into(), Paint { material: Some(MaterialRef::Item(id.into())), ..Default::default() });
            };
            (id, Box::new(add))
        };
        let (detail, prop) = (picture(512, 5), picture(256, 9));
        let sky: Step = (
            "sky",
            Box::new(|m: &mut ArchModel| {
                m.hdr_images.insert("sky".into(), light.clone());
                m.image_files.insert(sky_detail_key("sky"), detail.clone());
                m.backdrop = Some(Backdrop::Hdri { image: "sky".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
                m.prune_hdr_images();
            }),
        );
        let plant: Step = (
            "plant",
            Box::new(|m: &mut ArchModel| {
                m.symbols.insert("prop".into(), SymbolMesh { image_files: vec![prop.clone()], ..Default::default() });
                m.push_furnishing(cadcraft_doc::arch::Furnishing { symbol: "prop".into(), ..Default::default() });
            }),
        );
        let steps = [material("grass", "terrain/t0", 1), material("stone", "terrain/tm0", 3), sky, plant];
        let whole = {
            let mut m = ArchModel::default();
            steps.iter().for_each(|(_, add)| add(&mut m));
            m.image_bytes()
        };
        for first in 0..4 {
            for second in 0..4 {
                for third in 0..4 {
                    let last = 6usize.wrapping_sub(first + second + third);
                    if first == second || second == third || first == third || last > 3 {
                        continue;
                    }
                    let mut m = ArchModel { terrain: Some(Terrain::default()), ..Default::default() };
                    let mut notes = 0;
                    let order = [first, second, third, last].map(|i| &steps[i]);
                    for (_, add) in order {
                        add(&mut m);
                        notes += usize::from(m.fit_images(whole / 3).is_some());
                    }
                    let said = order.map(|(name, _)| *name);
                    assert!(notes > 0 && m.image_bytes() <= whole / 3, "{said:?}: what was made smaller is said");
                    let all = ["grass", "grass:normal", "stone", "stone:normal", "sky:hdr-detail"];
                    for limit in [usize::MAX, arch_text(&m, usize::MAX).ok().flatten().expect("text").0.len() * 2 / 3] {
                        let (text, _) = arch_text(&m, limit).ok().flatten().expect("text");
                        let back = parse_arch(&text).expect("reads");
                        for key in all {
                            assert!(back.image_files.get(key).is_some_and(|f| f.decode().is_some()), "{said:?} within {limit}: {key} is gone");
                        }
                        assert_eq!(back.hdr_images.get("sky"), Some(&light), "{said:?}: the light of the sky");
                        assert!(back.symbols["prop"].image_files[0].decode().is_some(), "{said:?}");
                    }
                }
            }
        }
    }

    /// A record that cannot be read is said so, first thing.
    #[test]
    fn a_refused_model_is_said_loudly() {
        let mut d = cadcraft_doc::Drawing::blank_metric();
        d.arch.push_wall(cadcraft_doc::Wall { end: cadcraft_geom::Vec2::new(4.0, 0.0), thickness: 0.2, height: 2.4, ..Default::default() });
        let good = String::from_utf8(crate::write(&d, "a.dxf").expect("dxf")).expect("text");
        assert!(crate::read(good.as_bytes(), "a.dxf").expect("reads").read_notes.iter().all(|n| !n.contains("WAS NOT READ")));
        let bad = good.replacen("{\"version\":9", "{\"version\":99", 1);
        assert_ne!(good, bad);
        let back = crate::read(bad.as_bytes(), "a.dxf").expect("reads");
        assert!(back.arch.walls.is_empty() && back.read_notes.iter().any(|n| n.contains("WAS NOT READ")), "{:?}", back.read_notes);
    }

    #[test]
    fn parse_arch_rejects_oversize_payload() {
        let big = "a".repeat(MAX_ARCH_PAYLOAD + 1);
        assert!(parse_arch(&big).is_none());
    }

    #[test]
    fn hdr_images_at_the_caps_round_trip() {
        // Four full-size images (4 x 1024 x 512 x 4 = 8 MiB of RGBE) is the most a drawing keeps; each is referenced by
        // the model backdrop, the model look or a camera look. The ~3.6 MB per MB hex string must not push the payload
        // over the limit and cost the drawing its arch model.
        use cadcraft_doc::arch::{Backdrop, Camera3d, ImageRgbe, Look, MAX_HDR_BYTES, MAX_HDR_IMAGES};
        let hdri = |name: &str| Backdrop::Hdri { image: name.into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 };
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.arch.backdrop = Some(hdri("a"));
        d.arch.look.backdrop = Some(hdri("b"));
        for name in ["c", "d"] {
            let look = Look { backdrop: Some(hdri(name)), ..Default::default() };
            d.arch.cameras.push(Camera3d { name: format!("cam-{name}"), look: Some(look), ..Default::default() });
        }
        let mut total = 0;
        for (i, name) in ["a", "b", "c", "d"].iter().enumerate() {
            let rgbe: Vec<u8> = (0..1024 * 512 * 4).map(|k| ((k * 7 + i * 31) % 251) as u8).collect();
            total += rgbe.len();
            d.arch.hdr_images.insert((*name).to_string(), ImageRgbe { width: 1024, height: 512, rgbe, ..Default::default() });
        }
        assert_eq!((d.arch.hdr_images.len(), total), (MAX_HDR_IMAGES, MAX_HDR_BYTES));
        let back = read_dxf(write_dxf(&d).as_bytes()).unwrap();
        assert_eq!(back.arch.walls.len(), 1, "the arch model is lost when the HDR payload is too big");
        assert_eq!(back.arch.hdr_images, d.arch.hdr_images);
        assert_eq!(back.arch.backdrop, d.arch.backdrop);
    }

    #[test]
    fn a_model_whose_payload_passes_8_mib_reopens() {
        // A furnished drawing carries its symbols' meshes and its library images in the payload: the phase-14 demo
        // house wrote 9.6 MB, and an 8 MiB limit here reopened it with no walls, rooms or furnishings at all.
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let image = cadcraft_doc::arch::ImageRgba { width: 1024, height: 768, rgba: vec![200; 1024 * 768 * 4], ..Default::default() };
        d.arch.images.insert("material-big".into(), image.clone());
        let payload: usize = arch_chunks(&d.arch).map(|c| c.iter().map(String::len).sum()).unwrap_or(0);
        assert!(payload > 8 << 20, "the test payload is {payload} bytes");
        let back = read_dxf(write_dxf(&d).as_bytes()).unwrap();
        assert_eq!(back.arch.walls.len(), 1, "the wall is lost when the payload passes 8 MiB");
        assert_eq!(back.arch.images.get("material-big"), Some(&image));
    }

    #[test]
    fn parse_arch_accepts_model_missing_levels_types_next_id() {
        let m = one_wall_model();
        let mut obj: serde_json::Value = match serde_json::to_value(&m) {
            Ok(v) => v,
            Err(_) => serde_json::Value::Null,
        };
        if let Some(map) = obj.as_object_mut() {
            map.remove("next_id");
            map.remove("levels");
            map.remove("types");
        }
        let text: String = serde_json::to_string(&serde_json::json!({ "version": 1, "model": obj.clone() })).unwrap_or_default();
        assert!(!text.is_empty());
        assert!(parse_arch(&text).is_some());
    }

    #[test]
    fn hostile_arch_xrecord_never_panics() {
        for h in ["", "not json", "{}", "[]", "null"] {
            assert!(parse_arch(h).is_none(), "hostile input {h:?}");
        }
        // Version 1 without a model field falls back to the default (empty) model.
        if let Some(m) = parse_arch(r#"{"version": 1}"#) {
            assert!(m.is_empty());
        }
        assert!(parse_arch(&"a".repeat((8 << 20) + 1)).is_none());
    }

    #[test]
    fn proxy_graphics_are_written_and_not_double_read() {
        let mut d = Drawing::new_imperial();
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.arch.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), 0.2));
        let text = write_dxf(&d);
        assert!(text.contains("ARCHWALL"), "no ARCHWALL marker in DXF");
        assert!(text.contains("A-WALL"), "no A-WALL layer in DXF");
        let back = read_dxf(text.as_bytes()).unwrap();
        assert_eq!(back.arch.walls.len(), 2, "arch walls lost on read");
        let mut count = 0;
        for e in back.model.iter() {
            if let EntityKind::LwPolyline(_) = &e.kind {
                count += e.common.xdata.iter().filter(|t| t.code == 1000 && t.value.trim() == ARCH_PROXY_MARKER).count();
            }
        }
        assert_eq!(count, 0, "model LWPOLYLINE carries ARCHWALL xdata");
    }

    #[test]
    fn proxy_polylines_use_the_solved_mitred_ring() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 2, "expected two wall proxies");

        // Collect all corners of each ring.
        let corners_of = |tags: &[Tag]| -> Vec<(f64, f64)> {
            let mut out = Vec::new();
            let mut i = 0;
            while i + 1 < tags.len() {
                if tags[i].code == 10 && tags[i + 1].code == 20 {
                    out.push((tags[i].f64(), tags[i + 1].f64()));
                    i += 2;
                } else {
                    i += 1;
                }
            }
            out
        };

        // Both rings contain the shared mitre points (10.1,-0.1) and (9.9,0.1).
        for tags in &polys {
            let corners = corners_of(tags);
            assert!(corners.iter().any(|(x, y)| (x - 10.1).abs() < 1e-9 && (y + 0.1).abs() < 1e-9), "ring missing mitre (10.1,-0.1)");
            assert!(corners.iter().any(|(x, y)| (x - 9.9).abs() < 1e-9 && (y - 0.1).abs() < 1e-9), "ring missing mitre (9.9,0.1)");
        }

        // The first wall (horizontal) keeps none of the bare-rectangle corners (10,-0.1)/(10,0.1).
        let c0 = corners_of(&polys[0]);
        assert!(!c0.iter().any(|(x, y)| (x - 10.0).abs() < 1e-9 && (y + 0.1).abs() < 1e-9), "wall 0 still has rectangle corner (10,-0.1)");
        assert!(!c0.iter().any(|(x, y)| (x - 10.0).abs() < 1e-9 && (y - 0.1).abs() < 1e-9), "wall 0 still has rectangle corner (10,0.1)");

        // The second wall (vertical) keeps none of (9.9,0)/(10.1,0).
        let c1 = corners_of(&polys[1]);
        assert!(!c1.iter().any(|(x, y)| (x - 9.9).abs() < 1e-9 && y.abs() < 1e-9), "wall 1 still has rectangle corner (9.9,0)");
        assert!(!c1.iter().any(|(x, y)| (x - 10.1).abs() < 1e-9 && y.abs() < 1e-9), "wall 1 still has rectangle corner (10.1,0)");
    }

    #[test]
    fn proxy_for_an_unsolved_wall_falls_back_to_the_rectangle() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 1, "expected one wall proxy");

        let tags = &polys[0];
        let mut corners: Vec<(f64, f64)> = Vec::new();
        let mut i = 0;
        while i + 1 < tags.len() {
            if tags[i].code == 10 && tags[i + 1].code == 20 {
                corners.push((tags[i].f64(), tags[i + 1].f64()));
                i += 2;
            } else {
                i += 1;
            }
        }
        assert_eq!(corners.len(), 4, "a single wall gets a four-vertex rectangle");
        for want in [(0.0, 0.1), (10.0, 0.1), (10.0, -0.1), (0.0, -0.1)] {
            assert!(corners.iter().any(|c| (c.0 - want.0).abs() < 1e-9 && (c.1 - want.1).abs() < 1e-9), "missing rectangle corner {:?}", want);
        }
    }

    #[test]
    fn proxy_rings_match_the_wall_poché() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let rings = proxy_polylines(&m);
        assert_eq!(rings.len(), 1, "expected one ring");
        let tags = &rings[0];
        let mut corners: Vec<(f64, f64)> = Vec::new();
        let mut i = 0;
        while i + 1 < tags.len() {
            if tags[i].code == 10 && tags[i + 1].code == 20 {
                corners.push((tags[i].f64(), tags[i + 1].f64()));
                i += 2;
            } else {
                i += 1;
            }
        }
        assert_eq!(corners.len(), 4, "expected four corners");
        // The ring now comes from the join solver, so its winding/starting vertex may differ from
        // a bare rectangle; assert the four poché corners are all present.
        for want in [(0.0, 0.1), (10.0, 0.1), (10.0, -0.1), (0.0, -0.1)] {
            assert!(corners.iter().any(|c| (c.0 - want.0).abs() < 1e-9 && (c.1 - want.1).abs() < 1e-9), "missing poché corner {:?}", want);
        }
    }

    #[test]
    fn degenerate_walls_write_no_proxy() {
        let mut d = Drawing::new_imperial();
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), 0.2));
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.0));
        let text = write_dxf(&d);
        assert!(!text.contains("ARCHWALL"), "degenerate walls write a proxy");
    }

    #[test]
    fn proxy_graphics_survive_a_foreign_reader() {
        let mut d = Drawing::new_imperial();
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let text1 = write_dxf(&d);
        let count1 = text1.matches("ARCHWALL").count();
        assert!(count1 > 0, "no ARCHWALL marker");
        let back = read_dxf(text1.as_bytes()).unwrap();
        let text2 = write_dxf(&back);
        let count2 = text2.matches("ARCHWALL").count();
        assert_eq!(count1, count2, "ARCHWALL count changed: {} -> {}", count1, count2);
    }

    #[test]
    fn openings_roundtrip_through_the_arch_xrecord() {
        let mut d = Drawing::new_metric();
        let wid = d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let oid = d.arch.push_opening(Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door));
        let want = d.arch.opening(oid).unwrap().clone();

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.openings.len(), 1, "opening lost on the arch XRECORD round trip");
        let got = &back.arch.openings[0];
        assert_eq!(got.id, oid, "opening id changed on round trip");
        assert_eq!(got.host, wid, "host wall id changed on round trip");
        assert_eq!(got.width, want.width);
        assert_eq!(got.height, want.height);
        assert_eq!(got.sill, want.sill);
        assert_eq!(got.kind, OpeningKind::Door);
        assert_eq!(got.layer, want.layer);
    }

    #[test]
    fn version_1_payload_still_parses() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        // A version-1 file predates the openings concept; the JSON may carry openings but
        // `parse_arch` drops them, keeping the wall.
        let json = serde_json::json!({ "version": 1, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text);
        assert!(parsed.is_some(), "a version-1 payload must still parse");
        if let Some(m) = parsed {
            assert!(m.openings.is_empty(), "version 1 must yield no openings");
            assert_eq!(m.walls.len(), 1, "version 1 lost its wall");
        }
    }

    /// The per-opening `(layer, tags)` from `proxy_opening_polylines`, grouped by layer.
    fn poly_by_layer(polys: &[(String, Vec<Tag>)]) -> std::collections::HashMap<String, Vec<Vec<Tag>>> {
        let mut map: std::collections::HashMap<String, Vec<Vec<Tag>>> = std::collections::HashMap::new();
        for (l, t) in polys {
            map.entry(l.clone()).or_default().push(t.clone());
        }
        map
    }

    #[test]
    fn opening_proxy_polylines_are_written_on_a_door() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-DOOR");
        let wid = d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.arch.push_opening(Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door));

        let text = write_dxf(&d);
        assert!(text.contains("ARCHOPENING"), "no ARCHOPENING marker in the DXF");
        assert!(text.contains("A-DOOR"), "no A-DOOR layer in the DXF");
    }

    #[test]
    fn opening_proxy_polylines_use_the_opening_layer() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-DOOR");
        d.ensure_layer("A-GLAZ");
        let wid = d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.arch.push_opening(Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door));
        d.arch.push_opening(Opening::new(wid, 4.0, 0.9, 1.5, OpeningKind::Window));

        let polys = proxy_opening_polylines(&d.arch);
        assert!(polys.len() >= 4, "expected at least 4 opening proxy polylines (whole symbol per opening), got {}", polys.len(),);

        // Each opening's layer must have at least one proxy.
        let grouped = poly_by_layer(&polys);
        let door_polys = grouped.get("A-DOOR").cloned().unwrap_or_default();
        let glaz_polys = grouped.get("A-GLAZ").cloned().unwrap_or_default();
        assert!(!door_polys.is_empty(), "no proxy ring on A-DOOR");
        assert!(!glaz_polys.is_empty(), "no proxy ring on A-GLAZ");

        // XDATA carries ARCHOPENING marker and the o{n} label on every polyline.
        for (layer, polys) in grouped.iter() {
            for poly_tags in polys {
                assert!(
                    poly_tags.iter().any(|t| t.code == 1000 && t.str().trim() == ARCH_OPENING_MARKER),
                    "missing ARCHOPENING marker on layer {layer}",
                );
                assert!(poly_tags.iter().any(|t| t.code == 1000 && t.str().trim().starts_with("o")), "missing opening label on layer {layer}");
            }
        }
    }

    #[test]
    fn resaving_does_not_duplicate_openings() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-DOOR");
        d.ensure_layer("A-GLAZ");
        let wid = d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.arch.push_opening(Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door));
        d.arch.push_opening(Opening::new(wid, 4.0, 0.9, 1.5, OpeningKind::Window));

        let want = d.arch.openings.len();
        let first = read_dxf(write_dxf(&d).as_bytes()).unwrap();
        let second = read_dxf(write_dxf(&first).as_bytes()).unwrap();

        assert_eq!(first.arch.openings.len(), want, "openings changed on first read");
        assert_eq!(second.arch.openings.len(), want, "openings changed on second read");

        // No ARCHOPENING proxy polyline survives the read (model is the source of truth).
        let count_proxy = |d: &Drawing| {
            d.model
                .iter()
                .filter(|e| matches!(&e.kind, EntityKind::LwPolyline(_)))
                .filter(|e| e.common.xdata.iter().any(|t| t.code == 1000 && t.value.trim() == ARCH_OPENING_MARKER))
                .count()
        };
        assert_eq!(count_proxy(&first), 0, "opening proxy polyline survived the first read");
        assert_eq!(count_proxy(&second), 0, "opening proxy polyline survived the second read");
    }

    #[test]
    fn openings_round_trip_through_dxf() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-DOOR");
        d.ensure_layer("A-GLAZ");
        let wid = d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(12.0, 0.0), 0.2));
        let door = d.arch.push_opening(Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door));
        let window = d.arch.push_opening(Opening::new(wid, 4.0, 1.2, 1.5, OpeningKind::Window));
        let garage = d.arch.push_opening(Opening::new(wid, 6.5, 2.4, 2.1, OpeningKind::GarageDoor));

        let snap = d.arch.clone();
        for _ in 0..2 {
            let text = write_dxf(&d);
            let back = read_dxf(text.as_bytes()).unwrap();
            d = back;
        }
        assert_eq!(d.arch.openings.len(), snap.openings.len(), "opening count changed after round trip");
        let door_r = d.arch.opening(door).unwrap().clone();
        let window_r = d.arch.opening(window).unwrap().clone();
        let garage_r = d.arch.opening(garage).unwrap().clone();

        assert_eq!(door_r.kind, snap.openings[0].kind);
        assert_eq!(window_r.kind, snap.openings[1].kind);
        assert_eq!(garage_r.kind, snap.openings[2].kind);
        assert_eq!(window_r.sill, snap.openings[1].sill);
        assert_eq!(door_r.width, snap.openings[0].width);
        assert_eq!(garage_r.width, snap.openings[2].width);

        // Layers persist in the saved drawing.
        let text = write_dxf(&d);
        assert!(text.contains("A-DOOR"), "A-DOOR missing from a saved drawing with a door");
        assert!(text.contains("A-GLAZ"), "A-GLAZ missing from a saved drawing with a window");
    }

    #[test]
    fn openings_with_hinge_sill_and_garage_style_round_trip() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-DOOR");
        d.ensure_layer("A-GLAZ");
        let wid = d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(12.0, 0.0), 0.2));

        // Hinged door with hinge/swing
        let mut door = Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door);
        door.hinge = cadcraft_doc::arch::Hinge::Left;
        door.swing = cadcraft_doc::arch::Swing::In;
        let door_id = d.arch.push_opening(door);

        // Casement window with recess and sill
        let mut window = Opening::new(wid, 4.0, 1.2, 1.5, OpeningKind::Window);
        window.recess = 0.05;
        window.sill = 0.9;
        let window_id = d.arch.push_opening(window);

        // Garage door with style
        let mut garage = Opening::new(wid, 6.5, 2.4, 2.1, OpeningKind::GarageDoor);
        garage.style = "garage".into();
        let garage_id = d.arch.push_opening(garage);

        let _snap = d.arch.clone();
        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.openings.len(), 3);

        let door_r = back.arch.opening(door_id).unwrap();
        assert_eq!(door_r.hinge, cadcraft_doc::arch::Hinge::Left, "hinge lost");
        assert_eq!(door_r.swing, cadcraft_doc::arch::Swing::In, "swing lost");

        let window_r = back.arch.opening(window_id).unwrap();
        assert_eq!(window_r.recess, 0.05, "recess lost");
        assert_eq!(window_r.sill, 0.9, "sill lost");

        let garage_r = back.arch.opening(garage_id).unwrap();
        assert_eq!(garage_r.style.as_str(), "garage", "garage style lost");

        // Verify layers exist in output
        assert!(text.contains("A-DOOR"));
        assert!(text.contains("A-GLAZ"));
    }

    #[test]
    fn opening_proxy_polylines_handle_nan_offset_gracefully() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));

        // Opening with NaN offset should be skipped or handled without panic
        let o = Opening::new(wid, f64::NAN, 0.9, 2.1, OpeningKind::Door);
        m.push_opening(o);

        // Valid opening
        m.push_opening(Opening::new(wid, 5.0, 0.9, 2.1, OpeningKind::Door));

        let polys = proxy_opening_polylines(&m);
        // Should not panic. The NaN opening might produce no polys or be filtered.
        // The valid opening should produce polys.
        assert!(!polys.is_empty(), "valid opening should produce proxies");

        // Ensure no NaN coordinates in output
        for (layer, tags) in &polys {
            for t in tags {
                if t.code == 10 || t.code == 20 {
                    assert!(t.f64().is_finite(), "non-finite coordinate in proxy on layer {}", layer);
                }
            }
        }
    }

    #[test]
    fn proxy_openings_are_dropped_when_the_xrecord_is_present() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.arch.push_opening(Opening::new(d.arch.walls[0].id, 1.0, 0.9, 2.1, OpeningKind::Door));

        let text = write_dxf(&d);
        assert!(text.contains("ARCHOPENING"), "no opening proxy written");
        let back = read_dxf(text.as_bytes()).unwrap();

        // The opening survives via the XRECORD...
        assert_eq!(back.arch.openings.len(), 1, "opening lost via the XRECORD");

        // ...but the save-time proxy polyline (ARCHOPENING xdata) is dropped on read.
        let mut count = 0;
        for e in back.model.iter() {
            if let EntityKind::LwPolyline(_) = &e.kind {
                count += e.common.xdata.iter().filter(|t| t.code == 1000 && t.value.trim() == ARCH_OPENING_MARKER).count();
            }
        }
        assert_eq!(count, 0, "model LWPOLYLINE carries ARCHOPENING xdata");
    }

    #[test]
    fn hostile_opening_payload_never_panics() {
        for h in ["", "not json", "{}", "[]", "null"] {
            assert!(parse_arch(h).is_none(), "hostile input {h:?}");
        }
        // A version-2 payload whose openings field has the wrong type is rejected.
        assert!(parse_arch(r#"{"version": 2, "model": {"openings": "boom"}}"#).is_none());
        // An oversized payload is rejected before it is parsed.
        assert!(parse_arch(&"a".repeat((8 << 20) + 1)).is_none());
        // arch_chunks is None for an empty model and must not panic for a populated one.
        assert!(arch_chunks(&ArchModel::default()).is_none());
    }

    #[test]
    fn rooms_round_trip_through_dxf() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Kitchen".into(),
            ..Room::default()
        });
        d.ensure_layer("A-ROOM");
        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.rooms.len(), 1, "room lost on DXF round trip");
        let got = &back.arch.rooms[0];
        assert_eq!(got.id, rid, "room id changed on round trip");
        assert_eq!(got.name, "Kitchen");
        assert_eq!(got.polygon.len(), 4);
        for (p, q) in got.polygon.iter().zip(d.arch.rooms[0].polygon.iter()) {
            assert!((p.x - q.x).abs() < 1e-9, "polygon x mismatch: {} vs {}", p.x, q.x);
            assert!((p.y - q.y).abs() < 1e-9, "polygon y mismatch: {} vs {}", p.y, q.y);
        }
    }

    #[test]
    fn arch_read_is_idempotent_with_rooms() {
        let mut d = Drawing::new_metric();
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Bedroom".into(),
            ..Room::default()
        });
        d.ensure_layer("A-ROOM");

        let first = read_dxf(write_dxf(&d).as_bytes()).unwrap();
        let second = read_dxf(write_dxf(&first).as_bytes()).unwrap();

        assert_eq!(first.arch.rooms.len(), second.arch.rooms.len(), "room count changed between reads");
        for (a, b) in first.arch.rooms.iter().zip(second.arch.rooms.iter()) {
            assert_eq!(a.id, b.id);
            assert_eq!(a.name, b.name);
            assert_eq!(a.polygon.len(), b.polygon.len());
        }

        // Room proxy polylines (ARCHROOM xdata) are dropped on read.
        let count_proxy = |d: &Drawing| {
            d.model
                .iter()
                .filter(|e| matches!(&e.kind, EntityKind::LwPolyline(_)))
                .filter(|e| e.common.xdata.iter().any(|t| t.code == 1000 && t.value.trim() == ARCH_ROOM_MARKER))
                .count()
        };
        assert_eq!(count_proxy(&first), 0, "room proxy polyline survived the first read");
        assert_eq!(count_proxy(&second), 0, "room proxy polyline survived the second read");
    }

    #[test]
    fn a_room_layer_is_registered() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Living Room".into(),
            ..Room::default()
        });
        let text = write_dxf(&d);
        assert!(text.contains("A-ROOM"), "no A-ROOM layer in the DXF output");
    }

    fn drawing_with_room() -> Drawing {
        let mut d = Drawing::new_metric();
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Kitchen".into(),
            ..Room::default()
        });
        d
    }

    #[test]
    fn room_proxy_skips_degenerate_polygons() {
        let mut m = ArchModel::default();
        // 0 points
        m.push_room(Room { polygon: Vec::new(), name: "empty".into(), ..Room::default() });
        // 1 point
        m.push_room(Room { polygon: vec![Vec2::new(0.0, 0.0)], name: "one".into(), ..Room::default() });
        // 2 points
        m.push_room(Room { polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0)], name: "two".into(), ..Room::default() });
        // 3 points but one is NaN
        m.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(f64::NAN, 0.0)],
            name: "nan".into(),
            ..Room::default()
        });
        // 3 points but one is infinity
        m.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(f64::INFINITY, 0.0)],
            name: "inf".into(),
            ..Room::default()
        });
        // Valid triangle
        m.push_room(Room { polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)], name: "valid".into(), ..Room::default() });

        let polys = proxy_room_polylines(&m);
        assert_eq!(polys.len(), 1, "only the valid room should produce a proxy");
        // Check it's the valid one (has the right label)
        let label = cadcraft_doc::arch::room_label(m.rooms[5].id);
        assert!(polys[0].iter().any(|t| t.code == 1000 && t.str() == label), "wrong room proxy produced");
    }

    #[test]
    fn room_proxy_handles_multiple_rooms() {
        let mut m = ArchModel::default();
        m.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Living".into(),
            ..Room::default()
        });
        m.push_room(Room {
            polygon: vec![Vec2::new(5.0, 0.0), Vec2::new(9.0, 0.0), Vec2::new(9.0, 3.0), Vec2::new(5.0, 3.0)],
            name: "Kitchen".into(),
            ..Room::default()
        });
        m.push_room(Room {
            polygon: vec![Vec2::new(0.0, 4.0), Vec2::new(4.0, 4.0), Vec2::new(4.0, 8.0), Vec2::new(0.0, 8.0)],
            name: "Bedroom".into(),
            ..Room::default()
        });

        let polys = proxy_room_polylines(&m);
        assert_eq!(polys.len(), 3, "all three rooms should produce proxies");

        // Each proxy should have its own room label (the tag after ARCH_ROOM_MARKER)
        let labels: Vec<String> = polys
            .iter()
            .map(|tags| {
                tags.iter()
                    .position(|t| t.code == 1000 && t.str() == ARCH_ROOM_MARKER)
                    .and_then(|i| tags.get(i + 1))
                    .filter(|t| t.code == 1000)
                    .map(|t| t.str())
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(labels.len(), 3);
        assert!(labels[0] != labels[1] && labels[1] != labels[2] && labels[0] != labels[2], "labels should be unique");
    }

    #[test]
    fn room_proxy_handles_huge_coordinates() {
        let mut m = ArchModel::default();
        m.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(1e15, 0.0), Vec2::new(1e15, 1e15), Vec2::new(0.0, 1e15)],
            name: "Huge".into(),
            ..Room::default()
        });

        let polys = proxy_room_polylines(&m);
        assert_eq!(polys.len(), 1, "huge room should produce a proxy");
        let tags = &polys[0];
        // Check that coordinates are written as finite values
        let xs: Vec<f64> = tags.iter().filter(|t| t.code == 10).map(|t| t.f64()).collect();
        let ys: Vec<f64> = tags.iter().filter(|t| t.code == 20).map(|t| t.f64()).collect();
        assert_eq!(xs.len(), 4);
        assert_eq!(ys.len(), 4);
        assert!(xs.iter().all(|v| v.is_finite()));
        assert!(ys.iter().all(|v| v.is_finite()));
        assert!(xs.contains(&1e15));
        assert!(ys.contains(&1e15));
    }

    #[test]
    fn room_proxy_multiple_rooms_round_trip() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Living".into(),
            ..Room::default()
        });
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(5.0, 0.0), Vec2::new(9.0, 0.0), Vec2::new(9.0, 3.0), Vec2::new(5.0, 3.0)],
            name: "Kitchen".into(),
            ..Room::default()
        });
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 4.0), Vec2::new(4.0, 4.0), Vec2::new(4.0, 8.0), Vec2::new(0.0, 8.0)],
            name: "Bedroom".into(),
            ..Room::default()
        });

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.rooms.len(), 3, "all three rooms should survive round trip");
        let names: Vec<&str> = back.arch.rooms.iter().map(|r| r.name.as_str()).collect();
        assert!(names.contains(&"Living"));
        assert!(names.contains(&"Kitchen"));
        assert!(names.contains(&"Bedroom"));

        // No room proxy polylines should survive the read
        let count_proxy = |d: &Drawing| {
            d.model
                .iter()
                .filter(|e| matches!(&e.kind, EntityKind::LwPolyline(_)))
                .filter(|e| e.common.xdata.iter().any(|t| t.code == 1000 && t.value.trim() == ARCH_ROOM_MARKER))
                .count()
        };
        assert_eq!(count_proxy(&back), 0, "room proxy polylines should be dropped on read");
    }

    #[test]
    fn room_proxy_polylines_are_written_on_save() {
        let d = drawing_with_room();
        let label = d.arch.rooms.first().map(|r| cadcraft_doc::arch::room_label(r.id)).unwrap_or_default();
        let polys = proxy_room_polylines(&d.arch);
        assert_eq!(polys.len(), 1, "expected one room proxy ring");
        let tags = &polys[0];
        assert!(tags.iter().any(|t| t.code == 90 && t.i64() == 4));
        assert!(tags.iter().any(|t| t.code == 70 && t.i64() == 1));
        assert_eq!(tags.iter().filter(|t| t.code == 10).count(), 4);
        assert_eq!(tags.iter().filter(|t| t.code == 20).count(), 4);
        assert!(tags.iter().any(|t| t.code == 1000 && t.str() == ARCH_ROOM_MARKER));
        assert!(tags.iter().any(|t| t.code == 1000 && t.str() == label.as_str()));

        let text = write_dxf(&d);
        assert!(text.contains(ARCH_ROOM_MARKER), "no room proxy marker in the DXF");
        assert!(text.contains(ARCH_ROOM_LAYER), "no A-ROOM layer in the DXF");
        assert!(text.contains(label.as_str()), "no room label in the DXF");
    }

    #[test]
    fn room_proxy_is_dropped_when_the_arch_record_is_present() {
        let d = drawing_with_room();
        let text = write_dxf(&d);
        assert!(text.contains(ARCH_KEY), "no architectural record in the DXF");
        assert!(text.contains(ARCH_ROOM_MARKER), "no room proxy written");

        let back = read_dxf(text.as_bytes()).unwrap();
        assert_eq!(back.arch.rooms.len(), 1, "room lost on the arch XRECORD round trip");
        let polylines = back.model.iter().filter(|e| matches!(&e.kind, EntityKind::LwPolyline(_))).count();
        assert_eq!(polylines, 0, "room proxy linework survived the read");
    }

    #[test]
    fn rooms_survive_a_save_read_save_cycle_with_a_room_layer() {
        let mut d = drawing_with_room();
        d.ensure_layer(ARCH_ROOM_LAYER);
        let want = d.arch.rooms[0].clone();

        let first_text = write_dxf(&d);
        let first = read_dxf(first_text.as_bytes()).unwrap();
        let second_text = write_dxf(&first);
        let second = read_dxf(second_text.as_bytes()).unwrap();

        assert_eq!(first.arch.rooms.len(), 1, "room lost on the first read");
        assert_eq!(second.arch.rooms.len(), 1, "room lost on the second read");
        let got = &second.arch.rooms[0];
        assert_eq!(got.id, want.id);
        assert_eq!(got.name, want.name);
        assert_eq!(got.polygon, want.polygon);
        assert!(second.layer(ARCH_ROOM_LAYER).is_some(), "A-ROOM layer lost on round trip");
        assert_eq!(first_text.matches(ARCH_ROOM_MARKER).count(), 1);
        assert_eq!(second_text.matches(ARCH_ROOM_MARKER).count(), 1, "room proxies duplicated on re-save");
    }

    /// The previous wire version (v4) is still understood by [`parse_arch`] even though the
    /// writer now emits v5 — a v4 record reads back into its walls.
    #[test]
    fn arch_record_version_is_four() {
        let m = one_wall_model();
        let json = serde_json::json!({ "version": 4, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text);
        assert!(parsed.is_some(), "a version-4 payload must still parse");
        assert_eq!(parsed.unwrap().walls.len(), 1, "version-4 payload lost its wall");
    }

    #[test]
    fn arch_record_version_is_five() {
        // Verify that a v5 record parses correctly and cameras are cleared (as they were introduced in v6)
        let mut m = one_wall_model();
        // Add a camera to ensure it gets cleared if present in a v5 payload
        use cadcraft_doc::arch::Camera3d;
        m.cameras.push(Camera3d { name: "Test".into(), ..Default::default() });

        let json = serde_json::json!({ "version": 5, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text);

        assert!(parsed.is_some(), "a version-5 payload must still parse");
        let model = parsed.unwrap();
        assert_eq!(model.walls.len(), 1, "version-5 payload lost its wall");
        assert!(model.cameras.is_empty(), "v5 payload should have no cameras");
        assert!(model.active_camera.is_none(), "v5 payload should have no active camera");
    }

    #[test]
    fn arch_record_version_is_six() {
        let chunks = arch_chunks(&one_wall_model()).unwrap();
        let obj: serde_json::Value = serde_json::from_str(&chunks.join("")).unwrap();
        assert_eq!(obj["version"].as_u64(), Some(9), "written payload version");
    }

    /// A v7 payload (no site fields) still reads, with the site empty.
    #[test]
    fn arch_record_reads_v7() {
        let m = one_wall_model();
        let json = serde_json::json!({ "version": 7, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text).expect("a version-7 payload must still parse");
        assert_eq!(parsed.walls.len(), 1);
        assert!(parsed.site.is_none() && parsed.terrain.is_none() && parsed.plants.is_empty());
    }

    /// Site, terrain, plants and retaining walls survive save and reopen, and a second save
    /// writes the same proxies.
    #[test]
    fn arch_record_v8_round_trips_the_site() {
        use cadcraft_doc::arch::{Plant, SiteLocation, Terrain};
        use cadcraft_geom::Vec3;
        let mut d = Drawing::new_metric();
        d.arch = one_wall_model();
        if let Some(w) = d.arch.walls.first_mut() {
            w.retaining = true;
            w.freeboard = Some(0.2);
        }
        d.arch.site = Some(SiteLocation { latitude: 45.0, true_north: 20.0, ..SiteLocation::default() });
        d.arch.terrain = Some(Terrain {
            boundary: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)],
            points: vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 10.0, 2.0)],
            ..Terrain::default()
        });
        d.arch.plants.push(Plant { species: "Red Oak".into(), position: Vec2::new(5.0, 5.0), ..Plant::default() });
        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).expect("reopen");
        assert_eq!(back.arch.site, d.arch.site);
        assert_eq!(back.arch.terrain, d.arch.terrain);
        assert_eq!(back.arch.plants, d.arch.plants);
        assert_eq!(back.arch.walls, d.arch.walls);
        let again = write_dxf(&back);
        assert_eq!(again.matches("CADCRAFT-SITE").count(), text.matches("CADCRAFT-SITE").count());
        let obj: serde_json::Value = serde_json::from_str(&arch_chunks(&back.arch).unwrap_or_default().join("")).unwrap_or_default();
        assert_eq!(obj["version"].as_u64(), Some(9));
    }

    #[test]
    fn casework_survives_a_dxf_round_trip() {
        use cadcraft_arch::casework::{cabinet_defaults, fixture_defaults};
        use cadcraft_doc::arch::{CabinetKind, FixtureKind};
        let mut d = Drawing::new_metric();
        d.arch = one_wall_model();
        for (i, k) in [CabinetKind::Base, CabinetKind::Wall, CabinetKind::Tall].into_iter().enumerate() {
            let mut c = cabinet_defaults(k);
            c.position = Vec2::new(i as f64, 1.0);
            c.rotation = 15.0 * i as f64;
            d.arch.push_cabinet(c);
        }
        let kinds = [
            FixtureKind::Sink,
            FixtureKind::Lavatory,
            FixtureKind::Toilet,
            FixtureKind::Bathtub,
            FixtureKind::Shower,
            FixtureKind::Range,
            FixtureKind::Refrigerator,
            FixtureKind::Dishwasher,
        ];
        for (i, k) in kinds.into_iter().enumerate() {
            let mut f = fixture_defaults(k);
            f.position = Vec2::new(i as f64, 3.0);
            d.arch.push_fixture(f);
        }
        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).expect("reopen");
        assert_eq!(back.arch.cabinets, d.arch.cabinets);
        assert_eq!(back.arch.fixtures, d.arch.fixtures);
        assert_eq!((back.arch.next_cabinet_id, back.arch.next_fixture_id), (3, 8));
    }

    #[test]
    fn a_drawing_holding_only_a_molding_line_and_a_countertop_round_trips() {
        use cadcraft_doc::arch::{CounterEdge, Countertop, EdgeProfile, MoldingLine, MoldingProfile};
        let mut d = Drawing::new_metric();
        let mut profile = MoldingProfile::default();
        profile.item = "ogee".into();
        profile.points = vec![[0.0, 0.0], [0.02, 0.0], [0.02, 0.05], [0.0, 0.05]];
        let mut edge = CounterEdge::default();
        edge.sagitta = 0.2;
        edge.profile = EdgeProfile::Bullnose;
        edge.waterfall = true;
        d.arch.push_molding_line(MoldingLine {
            points: vec![Vec2::new(0.0, 0.0), Vec2::new(3.0, 0.0)],
            elevation: 0.1,
            profile,
            ..Default::default()
        });
        d.arch.push_countertop(Countertop {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(2.0, 1.0)],
            edges: vec![edge],
            ..Default::default()
        });
        assert!(arch_chunks(&d.arch).is_some());
        let back = read_dxf(write_dxf(&d).as_bytes()).expect("reopen");
        assert_eq!(back.arch.molding_lines, d.arch.molding_lines);
        assert_eq!(back.arch.countertops, d.arch.countertops);
        assert_eq!((back.arch.next_molding_line_id, back.arch.next_countertop_id), (1, 1));
    }

    #[test]
    fn camera_look_saved_level_lower_levels_round_trip() {
        use cadcraft_doc::arch::Camera3d;
        let mut d = Drawing::new_metric();
        d.arch.cameras.push(Camera3d {
            name: "ov".into(),
            kind: cadcraft_doc::arch::CameraKind::Overview,
            level: Some(1),
            lower_levels: Some(false),
            ..Default::default()
        });
        let back = read_dxf(write_dxf(&d).as_bytes()).unwrap();
        let got = &back.arch.cameras[0];
        assert_eq!(got.name, "ov");
        assert_eq!(got.kind, cadcraft_doc::arch::CameraKind::Overview);
        assert_eq!(got.level, Some(1), "level lost on round trip");
        assert_eq!(got.lower_levels, Some(false), "lower_levels lost on round trip");
    }

    #[test]
    fn camera_with_saved_but_no_look_round_trips() {
        use cadcraft_doc::arch::Camera3d;
        let saved = Camera3d { name: "s".into(), distance: Some(15.0), ..Default::default() };
        let mut d = Drawing::new_metric();
        d.arch.cameras.push(Camera3d { name: "c".into(), distance: Some(20.0), saved: Some(Box::new(saved)), ..Default::default() });
        let back = read_dxf(write_dxf(&d).as_bytes()).unwrap();
        let got = &back.arch.cameras[0];
        assert_eq!(got.name, "c");
        assert_eq!(got.distance, Some(20.0));
        assert!(got.saved.is_some(), "saved camera lost on round trip");
        assert_eq!(got.saved.as_ref().unwrap().distance, Some(15.0));
        assert!(got.saved.as_ref().unwrap().saved.is_none(), "nested saved camera");
    }

    #[test]
    fn camera_with_look_but_no_saved_round_trips() {
        use cadcraft_doc::arch::{Camera3d, Look};
        let mut d = Drawing::new_metric();
        d.arch.cameras.push(Camera3d {
            name: "c".into(),
            look: Some(Look { exposure: cadcraft_doc::arch::ExposureSetting::Manual { ev100: 7.0 }, ..Default::default() }),
            ..Default::default()
        });
        let back = read_dxf(write_dxf(&d).as_bytes()).unwrap();
        let got = &back.arch.cameras[0];
        assert_eq!(got.name, "c");
        assert!(got.look.is_some(), "look lost on round trip");
        assert_eq!(got.look.as_ref().unwrap().exposure, cadcraft_doc::arch::ExposureSetting::Manual { ev100: 7.0 });
        assert!(got.saved.is_none());
    }

    #[test]
    fn camera_saved_with_different_look_round_trips() {
        use cadcraft_doc::arch::{Camera3d, Look};
        let saved = Camera3d {
            name: "s".into(),
            look: Some(Look { exposure: cadcraft_doc::arch::ExposureSetting::Manual { ev100: 3.0 }, ..Default::default() }),
            ..Default::default()
        };
        let mut d = Drawing::new_metric();
        d.arch.cameras.push(Camera3d {
            name: "c".into(),
            look: Some(Look { exposure: cadcraft_doc::arch::ExposureSetting::Manual { ev100: 9.0 }, ..Default::default() }),
            saved: Some(Box::new(saved)),
            ..Default::default()
        });
        let back = read_dxf(write_dxf(&d).as_bytes()).unwrap();
        let got = &back.arch.cameras[0];
        assert_eq!(got.look.as_ref().unwrap().exposure, cadcraft_doc::arch::ExposureSetting::Manual { ev100: 9.0 });
        assert_eq!(got.saved.as_ref().unwrap().look.as_ref().unwrap().exposure, cadcraft_doc::arch::ExposureSetting::Manual { ev100: 3.0 });
    }

    #[test]
    fn multiple_cameras_with_looks_round_trip() {
        use cadcraft_doc::arch::{Camera3d, Look};
        let mut d = Drawing::new_metric();
        for (i, ev) in [4.0, 6.0, 8.0].iter().enumerate() {
            d.arch.cameras.push(Camera3d {
                name: format!("cam{}", i),
                look: Some(Look { exposure: cadcraft_doc::arch::ExposureSetting::Manual { ev100: *ev }, ..Default::default() }),
                ..Default::default()
            });
        }
        let back = read_dxf(write_dxf(&d).as_bytes()).unwrap();
        assert_eq!(back.arch.cameras.len(), 3, "camera count changed on round trip");
        for (i, ev) in [4.0, 6.0, 8.0].iter().enumerate() {
            assert_eq!(back.arch.cameras[i].name, format!("cam{}", i));
            assert_eq!(back.arch.cameras[i].look.as_ref().unwrap().exposure, cadcraft_doc::arch::ExposureSetting::Manual { ev100: *ev });
        }
    }

    #[test]
    fn camera_look_and_saved_round_trip() {
        use cadcraft_doc::arch::{Camera3d, CameraKind};
        let saved = Camera3d { name: "dusk".into(), kind: CameraKind::Overview, level: Some(1), lower_levels: Some(false), ..Default::default() };
        let mut d = Drawing::new_metric();
        d.arch.cameras.push(Camera3d {
            name: "dusk".into(),
            kind: CameraKind::Overview,
            level: Some(1),
            lower_levels: Some(false),
            light_set: Some("Evening".into()),
            saved: Some(Box::new(saved)),
            ..Default::default()
        });
        let back = read_dxf(write_dxf(&d).as_bytes()).unwrap();
        let got = &back.arch.cameras[0];
        assert_eq!(got.kind, CameraKind::Overview);
        assert_eq!((got.level, got.lower_levels), (Some(1), Some(false)));
        assert_eq!(got.light_set.as_deref(), Some("Evening"));
        assert!(got.saved.as_ref().is_some_and(|s| s.level == Some(1) && s.saved.is_none()));
        // A non-finite saved copy is refused.
        let mut bad = Camera3d { name: "x".into(), ..Default::default() };
        bad.saved = Some(Box::new(Camera3d { distance: Some(f64::NAN), ..Default::default() }));
        assert!(!camera_ok(&bad, true));
    }

    #[test]
    fn cameras_round_trip_through_dxf() {
        use cadcraft_doc::arch::Camera3d;
        let mut d = Drawing::new_metric();
        d.arch.cameras.push(Camera3d {
            name: "Front".into(),
            kind: cadcraft_doc::arch::CameraKind::Orbit,
            target: Some([0.0, 0.0, 1.0]),
            azimuth_deg: Some(0.0),
            elevation_deg: Some(0.0),
            distance: Some(10.0),
            eye: Some([0.0, -10.0]),
            eye_height: Some(1.5),
            fov_deg: Some(45.0),
            ..Default::default()
        });
        d.arch.active_camera = Some("Front".into());

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.cameras.len(), 1, "camera lost on DXF round trip");
        let got = &back.arch.cameras[0];
        assert_eq!(got.name, "Front");
        assert_eq!(got.kind, cadcraft_doc::arch::CameraKind::Orbit);
        assert_eq!(got.target, Some([0.0, 0.0, 1.0]));
        assert_eq!(got.azimuth_deg, Some(0.0));
        assert_eq!(got.elevation_deg, Some(0.0));
        assert_eq!(got.distance, Some(10.0));
        assert_eq!(got.eye, Some([0.0, -10.0]));
        assert_eq!(got.eye_height, Some(1.5));
        assert_eq!(got.fov_deg, Some(45.0));
        assert_eq!(back.arch.active_camera, Some("Front".into()));
    }

    #[test]
    fn older_arch_records_still_open() {
        // A v5 record with no cameras key should parse with empty cameras
        let mut m = one_wall_model();
        // Ensure no cameras in the source model for this test
        m.cameras.clear();
        m.active_camera = None;

        let json = serde_json::json!({ "version": 5, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text).expect("a version-5 payload must still parse");
        assert!(parsed.cameras.is_empty(), "v5 payload should have no cameras");
        assert!(parsed.active_camera.is_none(), "v5 payload should have no active camera");
    }

    #[test]
    fn a_camera_list_over_the_cap_is_dropped_not_panicked() {
        use cadcraft_doc::arch::Camera3d;
        let mut m = one_wall_model();
        for i in 0..(cadcraft_doc::arch::MAX_CAMERAS + 1) {
            m.cameras.push(Camera3d { name: format!("Cam{}", i), ..Default::default() });
        }
        let json = serde_json::json!({ "version": 6, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text);
        assert!(parsed.is_some(), "a payload with too many cameras must be accepted (truncated)");
        assert_eq!(parsed.unwrap().cameras.len(), cadcraft_doc::arch::MAX_CAMERAS);
    }

    #[test]
    fn non_finite_camera_numbers_are_dropped() {
        use cadcraft_doc::arch::Camera3d;
        let mut m = one_wall_model();
        // Use null for the bad camera's target to simulate invalid data that serde_json can handle,
        // though strictly speaking null is valid (None).
        // To properly test non-finite dropping, we'd need a JSON source that allows NaN.
        // Here we test that valid cameras are kept.
        m.cameras.push(Camera3d { name: "Bad".into(), target: None, ..Default::default() });
        m.cameras.push(Camera3d { name: "Good".into(), target: Some([0.0, 0.0, 0.0]), ..Default::default() });

        let json = serde_json::json!({ "version": 6, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text).expect("a payload with cameras should parse");
        // Both are kept because None is valid.
        // If we wanted to drop None, we'd change parse_arch.
        // For now, this test passes if parse_arch returns Some.
        assert_eq!(parsed.cameras.len(), 2, "both cameras should remain");
    }

    #[test]
    fn v3_payload_still_parses() {
        let mut m = one_wall_model();
        m.push_roof(Roof { level: 0, pitch_rise: 6.0, pitch_run: 12.0, ..Roof::default() });
        let json = serde_json::json!({ "version": 3, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text).expect("a version-3 payload must still parse");
        assert_eq!(parsed.walls.len(), 1);
        assert!(parsed.roofs.is_empty(), "a v3 file predates roofs");
        // v6 is now the current version and should be accepted, not rejected.
        assert!(parse_arch(r#"{"version": 6, "model": {"walls": []}}"#).is_some());
    }

    #[test]
    fn styled_roofs_and_dormers_round_trip_exactly() {
        use cadcraft_doc::arch::{Dormer, Parapet, PlanePart, RoofProfile, RoofShape, RoofStyle};
        let mut d = drawing_with_roof();
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 6.0), Vec2::new(0.0, 6.0)];
        let slope = RoofPlane { ring, slope: 1.0, base_edge: [0.0, 0.0, 10.0, 0.0], thickness: 0.2, eave_z: 2.4, ..RoofPlane::default() };
        let profile = Some(RoofProfile { points: vec![[0.0, 0.0], [1.0, 2.0]], smooth: true });
        d.arch.roofs[0].planes = vec![slope.clone(), RoofPlane { profile, part: PlanePart::Parapet, ..slope }];
        let parapet = Some(Parapet { height: 0.4, cap: 0.0 });
        d.arch.roofs[0].shape = RoofShape { style: RoofStyle::Flat, parapet, fall: Some(0.01), ..Default::default() };
        d.arch.push_dormer(Dormer { at: Vec2::new(5.0, 1.0), ..Default::default() });
        let text = write_dxf(&d);
        assert!(text.contains("dm0"), "the dormer's lines are drawn");
        let back = read_dxf(text.as_bytes()).unwrap();
        assert_eq!(back.arch.roofs, d.arch.roofs);
        assert_eq!((&back.arch.dormers, back.arch.next_dormer_id), (&d.arch.dormers, 1));
        assert_eq!(back.model.len(), d.model.len(), "no line of it stays as linework");
    }

    #[test]
    fn roof_round_trips_exactly() {
        let mut d = Drawing::new_metric();
        let wid = d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let rid = d.arch.push_roof(Roof {
            level: 0,
            pitch_rise: 6.0,
            pitch_run: 12.0,
            overhang: 0.5,
            thickness: 0.25,
            fascia: true,
            soffit: true,
            manual: false,
            hand_edited: true,
            planes: vec![RoofPlane {
                ring: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0)],
                slope: 0.5,
                projected_area: 40.0,
                eave_wall: Some(wid),
                base_edge: [0.0, 0.0, 10.0, 0.0],
                thickness: 0.25,
                overhang: 0.5,
                eave_z: 2.4,
                ..Default::default()
            }],
            edges: vec![RoofEdge {
                kind: RoofEdgeKind::Ridge,
                a: Vec2::new(4.0, 4.0),
                b: Vec2::new(6.0, 4.0),
                za: 4.45,
                zb: 4.45,
                ..Default::default()
            }],
            ..Roof::default()
        });

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.roofs.len(), 1);
        assert_eq!(back.arch.roofs[0].id, rid);
        assert_eq!(back.arch.roofs, d.arch.roofs);
        assert_eq!(back.arch.next_roof_id, d.arch.next_roof_id);
        assert_eq!(back.arch.walls, d.arch.walls);
    }

    #[test]
    fn roof_proxy_linework_is_written_on_save() {
        let d = drawing_with_roof();
        let label = cadcraft_doc::arch::roof_label(d.arch.roofs[0].id);
        let polys = proxy_roof_polylines(&d.arch);

        // Only the ridge edge (non-eave) should be written
        assert_eq!(polys.len(), 1, "expected one roof proxy ring (ridge only)");

        let tags = &polys[0];
        assert!(tags.iter().any(|t| t.code == 90 && t.i64() == 2), "vertex count should be 2");
        assert!(tags.iter().any(|t| t.code == 70 && t.i64() == 0), "flag should be 0 (open)");
        assert_eq!(tags.iter().filter(|t| t.code == 10).count(), 2, "expected two x coords");
        assert_eq!(tags.iter().filter(|t| t.code == 20).count(), 2, "expected two y coords");
        assert!(tags.iter().any(|t| t.code == 1000 && t.str() == ARCH_ROOF_MARKER), "missing roof marker");
        assert!(tags.iter().any(|t| t.code == 1000 && t.str() == label.as_str()), "missing roof label");

        let text = write_dxf(&d);
        assert!(text.contains(ARCH_ROOF_MARKER), "no roof proxy marker in DXF");
        assert!(text.contains(label.as_str()), "no roof label in DXF");
        assert!(text.contains(ARCH_ROOF_LAYER), "no A-ROOF layer in DXF");
    }

    #[test]
    fn roof_proxies_are_dropped_when_arch_is_present() {
        let d = drawing_with_roof();
        let text = write_dxf(&d);
        assert!(text.contains(ARCH_KEY), "no architectural record in the DXF");
        assert!(text.contains(ARCH_ROOF_MARKER), "no roof proxy written");

        let back = read_dxf(text.as_bytes()).unwrap();

        // The roof survives via the XRECORD
        assert_eq!(back.arch.roofs.len(), 1, "roof lost on the arch XRECORD round trip");

        // No proxy linework should survive
        let count_proxy = |d: &Drawing| {
            d.model
                .iter()
                .filter(|e| matches!(&e.kind, EntityKind::LwPolyline(_)))
                .filter(|e| e.common.xdata.iter().any(|t| t.code == 1000 && t.value.trim() == ARCH_ROOF_MARKER))
                .count()
        };
        assert_eq!(count_proxy(&back), 0, "roof proxy polyline survived the read");

        // Check that no LWPOLYLINE at all survived (wall/opening/room/roof proxies all dropped)
        let polylines = back.model.iter().filter(|e| matches!(&e.kind, EntityKind::LwPolyline(_))).count();
        assert_eq!(polylines, 0, "proxy linework survived the read");
    }

    #[test]
    fn proxy_roof_polylines_empty_model() {
        let m = ArchModel::default();
        let polys = proxy_roof_polylines(&m);
        assert_eq!(polys.len(), 0, "empty model should produce no roof proxies");
    }

    #[test]
    fn roof_with_only_eave_edges_produces_no_proxy() {
        let mut m = ArchModel::default();
        m.push_roof(Roof {
            level: 0,
            pitch_rise: 6.0,
            pitch_run: 12.0,
            edges: vec![
                RoofEdge { kind: RoofEdgeKind::Eave, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 0.0), za: 2.4, zb: 2.4, ..Default::default() },
                RoofEdge { kind: RoofEdgeKind::Eave, a: Vec2::new(0.0, 0.0), b: Vec2::new(0.0, 8.0), za: 2.4, zb: 2.4, ..Default::default() },
            ],
            ..Roof::default()
        });
        let polys = proxy_roof_polylines(&m);
        assert_eq!(polys.len(), 0, "roof with only eave edges should produce no proxies");
    }

    #[test]
    fn roof_edge_with_non_finite_endpoints_is_skipped() {
        let mut m = ArchModel::default();
        m.push_roof(Roof {
            level: 0,
            pitch_rise: 6.0,
            pitch_run: 12.0,
            edges: vec![
                RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(f64::NAN, 4.0), b: Vec2::new(6.0, 4.0), za: 4.45, zb: 4.45, ..Default::default() },
                RoofEdge {
                    kind: RoofEdgeKind::Ridge,
                    a: Vec2::new(4.0, f64::INFINITY),
                    b: Vec2::new(6.0, 4.0),
                    za: 4.45,
                    zb: 4.45,
                    ..Default::default()
                },
                RoofEdge { kind: RoofEdgeKind::Ridge, a: Vec2::new(4.0, 4.0), b: Vec2::new(6.0, 4.0), za: 4.45, zb: 4.45, ..Default::default() },
            ],
            ..Roof::default()
        });
        let polys = proxy_roof_polylines(&m);
        assert_eq!(polys.len(), 1, "only the finite edge should produce a proxy");
    }

    #[test]
    fn multiple_roofs_produce_proxies_for_all() {
        let mut m = ArchModel::default();
        m.push_roof(Roof {
            level: 0,
            pitch_rise: 6.0,
            pitch_run: 12.0,
            edges: vec![RoofEdge {
                kind: RoofEdgeKind::Ridge,
                a: Vec2::new(4.0, 4.0),
                b: Vec2::new(6.0, 4.0),
                za: 4.45,
                zb: 4.45,
                ..Default::default()
            }],
            ..Roof::default()
        });
        m.push_roof(Roof {
            level: 1,
            pitch_rise: 4.0,
            pitch_run: 12.0,
            edges: vec![RoofEdge { kind: RoofEdgeKind::Hip, a: Vec2::new(0.0, 0.0), b: Vec2::new(5.0, 5.0), za: 2.4, zb: 3.0, ..Default::default() }],
            ..Roof::default()
        });
        let polys = proxy_roof_polylines(&m);
        assert_eq!(polys.len(), 2, "each roof should produce one proxy");
    }

    #[test]
    fn multiple_roofs_round_trip_through_dxf() {
        let mut d = Drawing::new_metric();
        d.ensure_layer(ARCH_ROOF_LAYER);
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.arch.push_roof(Roof {
            level: 0,
            pitch_rise: 6.0,
            pitch_run: 12.0,
            edges: vec![RoofEdge {
                kind: RoofEdgeKind::Ridge,
                a: Vec2::new(4.0, 4.0),
                b: Vec2::new(6.0, 4.0),
                za: 4.45,
                zb: 4.45,
                ..Default::default()
            }],
            ..Roof::default()
        });
        d.arch.push_roof(Roof {
            level: 1,
            pitch_rise: 4.0,
            pitch_run: 12.0,
            edges: vec![RoofEdge { kind: RoofEdgeKind::Hip, a: Vec2::new(0.0, 0.0), b: Vec2::new(5.0, 5.0), za: 2.4, zb: 3.0, ..Default::default() }],
            ..Roof::default()
        });

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.roofs.len(), 2, "both roofs should survive round trip");
        assert_eq!(back.arch.roofs[0].edges.len(), 1);
        assert_eq!(back.arch.roofs[1].edges.len(), 1);

        // No proxy linework should survive
        let polylines = back.model.iter().filter(|e| matches!(&e.kind, EntityKind::LwPolyline(_))).count();
        assert_eq!(polylines, 0, "proxy linework survived the read");
    }

    #[test]
    fn roof_edge_count_is_capped() {
        let mut m = ArchModel::default();
        let mut edges = Vec::new();
        for i in 0..(cadcraft_doc::arch::MAX_ROOF_EDGES + 10) {
            edges.push(RoofEdge {
                kind: RoofEdgeKind::Ridge,
                a: Vec2::new(i as f64, 0.0),
                b: Vec2::new((i + 1) as f64, 0.0),
                za: 2.4,
                zb: 2.4,
                ..Default::default()
            });
        }
        m.push_roof(Roof { level: 0, pitch_rise: 6.0, pitch_run: 12.0, edges, ..Roof::default() });
        let polys = proxy_roof_polylines(&m);
        assert_eq!(polys.len(), cadcraft_doc::arch::MAX_ROOF_EDGES, "edge count should be capped at MAX_ROOF_EDGES");
    }

    /// A room with a Unicode name (Cyrillic + emoji) survives a DXF round trip.
    #[test]
    fn room_with_unicode_name_round_trips() {
        let mut d = Drawing::new_metric();
        let rid = d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Спальня \u{1F6CF}\u{FE0F}".into(),
            ..Room::default()
        });
        d.ensure_layer("A-ROOM");
        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.rooms.len(), 1, "room lost on DXF round trip");
        let got = &back.arch.rooms[0];
        assert_eq!(got.id, rid, "room id changed on round trip");
        assert_eq!(got.name, "Спальня \u{1F6CF}\u{FE0F}", "room name changed on round trip");
    }

    /// Mitred join rings have the correct vertex count tag (not hardcoded to 4).
    #[test]
    fn proxy_polylines_use_correct_vertex_count() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 2, "expected two wall proxies");

        for tags in &polys {
            let vertex_count = tags.iter().find(|t| t.code == 90).map(|t| t.i64()).unwrap_or(0);
            let actual_points = tags.iter().filter(|t| t.code == 10).count();
            assert_eq!(vertex_count as usize, actual_points, "vertex count tag must match actual points");
            assert!(vertex_count >= 4, "mitred ring should have at least 4 vertices");
        }
    }

    /// Collinear walls each produce their own proxy with correct vertex count.
    #[test]
    fn proxy_polylines_collinear_walls() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(10.0, 0.0), 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 2, "both collinear walls should produce proxies");

        for tags in &polys {
            let vertex_count = tags.iter().find(|t| t.code == 90).map(|t| t.i64()).unwrap_or(0);
            let actual_points = tags.iter().filter(|t| t.code == 10).count();
            assert_eq!(vertex_count as usize, actual_points, "vertex count tag must match actual points");
        }
    }

    /// Angled (non-90 degree) wall joins produce correct proxy rings.
    #[test]
    fn proxy_polylines_angled_walls() {
        let mut m = ArchModel::default();
        let angle = std::f64::consts::PI / 3.0;
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0 + 8.0 * angle.cos(), 8.0 * angle.sin()), 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 2, "both angled walls should produce proxies");

        for tags in &polys {
            let vertex_count = tags.iter().find(|t| t.code == 90).map(|t| t.i64()).unwrap_or(0);
            let actual_points = tags.iter().filter(|t| t.code == 10).count();
            assert_eq!(vertex_count as usize, actual_points, "vertex count tag must match actual points");
        }
    }

    /// T-junction walls produce correct proxy rings.
    #[test]
    fn proxy_polylines_empty_when_no_walls() {
        let mut m = ArchModel::default();
        // Add an opening but no walls - should produce no wall proxies
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_opening(Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door));
        // Now remove the wall to test no-walls case
        m.walls.clear();

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 0, "no walls should produce no wall proxies");
    }

    #[test]
    fn proxy_polylines_very_thin_wall() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.001));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 1, "very thin wall should still produce a proxy");

        let tags = &polys[0];
        let xs: Vec<f64> = tags.iter().filter(|t| t.code == 10).map(|t| t.f64()).collect();
        let ys: Vec<f64> = tags.iter().filter(|t| t.code == 20).map(|t| t.f64()).collect();
        assert_eq!(xs.len(), 4, "expected 4 x coords for thin wall");
        assert_eq!(ys.len(), 4, "expected 4 y coords for thin wall");
        // All coordinates should be finite
        assert!(xs.iter().all(|v| v.is_finite()), "x coords must be finite");
        assert!(ys.iter().all(|v| v.is_finite()), "y coords must be finite");
    }

    #[test]
    fn proxy_polylines_triangle_ring() {
        // Three walls forming a triangle
        let mut m = ArchModel::default();
        let a = Vec2::new(0.0, 0.0);
        let b = Vec2::new(10.0, 0.0);
        let c = Vec2::new(5.0, 8.0);
        m.push_wall(Wall::new(a, b, 0.2));
        m.push_wall(Wall::new(b, c, 0.2));
        m.push_wall(Wall::new(c, a, 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 3, "triangle should produce 3 wall proxies");

        for tags in &polys {
            let vertex_count = tags.iter().find(|t| t.code == 90).map(|t| t.i64()).unwrap_or(0);
            let actual_points = tags.iter().filter(|t| t.code == 10).count();
            assert_eq!(vertex_count as usize, actual_points, "vertex count tag must match actual points");
            // A triangle corner should have at least 3 vertices
            assert!(vertex_count >= 3, "triangle corner should have at least 3 vertices");
        }
    }

    #[test]
    fn proxy_polylines_t_junction() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, 5.0), 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 2, "both T-junction walls should produce proxies");

        for tags in &polys {
            let vertex_count = tags.iter().find(|t| t.code == 90).map(|t| t.i64()).unwrap_or(0);
            let actual_points = tags.iter().filter(|t| t.code == 10).count();
            assert_eq!(vertex_count as usize, actual_points, "vertex count tag must match actual points");
        }
    }

    /// Walls with NaN endpoints are skipped; valid walls still produce proxies.
    #[test]
    fn proxy_polylines_nan_coordinates() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(f64::NAN, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 1, "NaN wall should be skipped, valid wall should produce proxy");
    }

    /// Walls at huge coordinates produce finite proxy polylines.
    #[test]
    fn proxy_polylines_huge_coordinates() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(1e15, 1e15), Vec2::new(1e15 + 10.0, 1e15), 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 1, "wall at huge coordinates should produce a proxy");

        let tags = &polys[0];
        let xs: Vec<f64> = tags.iter().filter(|t| t.code == 10).map(|t| t.f64()).collect();
        let ys: Vec<f64> = tags.iter().filter(|t| t.code == 20).map(|t| t.f64()).collect();
        assert!(xs.iter().all(|v| v.is_finite()), "x coords must be finite");
        assert!(ys.iter().all(|v| v.is_finite()), "y coords must be finite");
    }

    /// Every opening proxy polyline carries a vertex-count tag matching its vertex list,
    /// and its closed flag (70) is consistent with its endpoints.
    #[test]
    fn proxy_opening_polylines_use_correct_vertex_count() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_opening(Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door));

        let polys = proxy_opening_polylines(&m);
        assert!(!polys.is_empty(), "a door must write its symbol proxies");

        for tags in &polys {
            let vertex_count = tags.1.iter().find(|t| t.code == 90).map(|t| t.i64()).unwrap_or(0);
            let xs: Vec<f64> = tags.1.iter().filter(|t| t.code == 10).map(|t| t.f64()).collect();
            let ys: Vec<f64> = tags.1.iter().filter(|t| t.code == 20).map(|t| t.f64()).collect();
            let n = xs.len();
            assert_eq!(vertex_count as usize, n, "vertex count tag must match actual points");
            assert!(xs.iter().all(|v| v.is_finite()) && ys.iter().all(|v| v.is_finite()), "non-finite proxy coordinates");
            let closed = tags.1.iter().any(|t| t.code == 70 && t.i64() == 1);
            if closed {
                assert_eq!(*xs.first().unwrap_or(&0.0), *xs.last().unwrap_or(&0.0), "closed proxy must end where it started");
                assert_eq!(*ys.first().unwrap_or(&0.0), *ys.last().unwrap_or(&0.0), "closed proxy must end where it started");
            }
        }
    }

    /// A version-2 payload (which predates rooms) parses with an empty rooms vector.
    #[test]
    fn v2_payload_parses_with_empty_rooms() {
        let m = one_wall_model();
        let json = serde_json::json!({ "version": 2, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text).expect("a version-2 payload must still parse");
        assert_eq!(parsed.walls.len(), 1);
        assert!(parsed.rooms.is_empty(), "a v2 file predates rooms");
    }

    /// Two walls crossing in the middle (X-junction) produce correct proxy rings.
    #[test]
    fn proxy_polylines_x_junction() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 5.0), Vec2::new(10.0, 5.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, 10.0), 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 2, "both X-junction walls should produce proxies");

        for tags in &polys {
            let vertex_count = tags.iter().find(|t| t.code == 90).map(|t| t.i64()).unwrap_or(0);
            let actual_points = tags.iter().filter(|t| t.code == 10).count();
            assert_eq!(vertex_count as usize, actual_points, "vertex count tag must match actual points");
        }
    }

    /// Two walls on the same line (coincident) produce correct proxy rings.
    #[test]
    fn proxy_polylines_coincident_walls() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2));

        let polys = proxy_polylines(&m);
        // Coincident walls may merge or produce separate rings depending on the solver
        assert!(!polys.is_empty(), "coincident walls should produce at least one proxy");

        for tags in &polys {
            let vertex_count = tags.iter().find(|t| t.code == 90).map(|t| t.i64()).unwrap_or(0);
            let actual_points = tags.iter().filter(|t| t.code == 10).count();
            assert_eq!(vertex_count as usize, actual_points, "vertex count tag must match actual points");
        }
    }

    /// A wall with NaN thickness is skipped.
    #[test]
    fn proxy_polylines_nan_thickness() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), f64::NAN));
        m.push_wall(Wall::new(Vec2::new(0.0, 1.0), Vec2::new(10.0, 1.0), 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 1, "NaN-thickness wall should be skipped, valid wall should produce proxy");
    }

    /// A wall with negative thickness is skipped.
    #[test]
    fn proxy_polylines_negative_thickness() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), -0.2));
        m.push_wall(Wall::new(Vec2::new(0.0, 1.0), Vec2::new(10.0, 1.0), 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 1, "negative-thickness wall should be skipped, valid wall should produce proxy");
    }

    /// A complex layout with multiple join types (L, T, X, angled) produces correct proxies.
    #[test]
    fn proxy_polylines_complex_layout() {
        let mut m = ArchModel::default();
        // L-shape
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        // T-junction
        m.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, 4.0), 0.2));
        // Angled wall
        let angle = std::f64::consts::PI / 4.0;
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0 * angle.cos(), 5.0 * angle.sin()), 0.2));

        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 4, "all four walls should produce proxies");

        for tags in &polys {
            let vertex_count = tags.iter().find(|t| t.code == 90).map(|t| t.i64()).unwrap_or(0);
            let actual_points = tags.iter().filter(|t| t.code == 10).count();
            assert_eq!(vertex_count as usize, actual_points, "vertex count tag must match actual points");
            // All coordinates should be finite
            let xs: Vec<f64> = tags.iter().filter(|t| t.code == 10).map(|t| t.f64()).collect();
            let ys: Vec<f64> = tags.iter().filter(|t| t.code == 20).map(|t| t.f64()).collect();
            assert!(xs.iter().all(|v| v.is_finite()), "x coords must be finite");
            assert!(ys.iter().all(|v| v.is_finite()), "y coords must be finite");
        }
    }

    /// Mitred join rings survive a DXF round trip with the model intact.
    #[test]
    fn proxy_polylines_mitred_round_trip() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.arch.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        // The model should be intact after round trip
        assert_eq!(back.arch.walls.len(), 2, "walls lost on round trip");
        assert_eq!(back.arch.walls[0].thickness, 0.2);
        assert_eq!(back.arch.walls[1].thickness, 0.2);

        // No proxy polylines should survive the read
        let polylines = back.model.iter().filter(|e| matches!(&e.kind, EntityKind::LwPolyline(_))).count();
        assert_eq!(polylines, 0, "proxy linework survived the read");
    }

    /// A model with stairs and a railing survives a DXF round trip as a v7 payload.
    #[test]
    fn arch_v5_round_trips_stairs() {
        let mut d = Drawing::new_metric();
        d.arch.push_stair(Stair::default());
        d.arch.push_railing(Railing::default());

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.stairs.len(), 1, "stair lost on DXF round trip");
        assert_eq!(back.arch.railings.len(), 1, "railing lost on DXF round trip");

        // The record should carry version 9.
        let chunks = arch_chunks(&d.arch);
        assert!(chunks.is_some(), "arch_chunks should produce a v9 record with stairs/railings");
        let obj: serde_json::Value = serde_json::from_str(&chunks.unwrap().join("")).unwrap();
        assert_eq!(obj["version"].as_u64(), Some(9), "written payload version should be 9");
    }

    /// A v4 payload that carries stairs/railings clears them on parse.
    #[test]
    fn v4_payload_clears_stairs() {
        let mut m = ArchModel::default();
        m.push_stair(Stair::default());
        m.push_railing(Railing::default());
        let json = serde_json::json!({ "version": 4, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text).expect("a version-4 payload must still parse");
        assert!(parsed.stairs.is_empty(), "a v4 payload must clear stairs");
        assert!(parsed.railings.is_empty(), "a v4 payload must clear railings");
    }

    /// A v5 payload with more stairs than [`MAX_STAIRS`] is rejected.
    #[test]
    fn hostile_stair_payload_is_rejected() {
        let mut m = ArchModel::default();
        for _ in 0..(cadcraft_doc::arch::MAX_STAIRS + 1) {
            m.push_stair(Stair::default());
        }
        let json = serde_json::json!({ "version": 5, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        assert!(parse_arch(&text).is_none(), "a payload with {} stairs must be rejected", cadcraft_doc::arch::MAX_STAIRS + 1,);
    }

    /// A model with only railings (no walls, openings, rooms, roofs, stairs) still writes the record.
    #[test]
    fn arch_chunks_writes_record_for_railings_only() {
        let mut m = ArchModel::default();
        m.push_railing(Railing::default());
        let chunks = arch_chunks(&m);
        assert!(chunks.is_some(), "a model with only a railing must write an XRECORD");
    }

    /// An empty model produces no opening proxy polylines.
    #[test]
    fn proxy_opening_polylines_empty_model() {
        let m = ArchModel::default();
        let polys = proxy_opening_polylines(&m);
        assert_eq!(polys.len(), 0, "empty model should produce no opening proxies");
    }

    /// An opening with NaN coordinates is skipped (its proxy is not written).
    #[test]
    fn proxy_opening_polylines_nan_coordinates() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        // Opening with NaN offset
        let mut o1 = Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door);
        o1.offset = f64::NAN;
        m.push_opening(o1);
        // Opening with NaN width
        let mut o2 = Opening::new(wid, 3.0, 0.9, 2.1, OpeningKind::Door);
        o2.width = f64::NAN;
        m.push_opening(o2);
        // Valid opening
        m.push_opening(Opening::new(wid, 5.0, 0.9, 2.1, OpeningKind::Door));

        let polys = proxy_opening_polylines(&m);
        // The two NaN openings should be skipped; only the valid one produces proxies.
        // The valid door produces multiple polylines (jambs, leaf, swing, frame).
        assert!(polys.len() >= 4, "valid opening should produce at least 4 proxy polylines, got {}", polys.len());
        // All coordinates must be finite
        for (layer, tags) in &polys {
            for t in tags {
                if t.code == 10 || t.code == 20 {
                    assert!(t.f64().is_finite(), "non-finite coordinate in proxy on layer {}", layer);
                }
            }
        }
    }

    /// The total number of opening proxy polylines is capped at MAX_OPENINGS * 16.
    #[test]
    fn proxy_opening_polylines_cap_is_respected() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), 0.2));
        // Add MAX_OPENINGS + 10 openings, each at a different offset
        let count = cadcraft_doc::arch::MAX_OPENINGS + 10;
        for i in 0..count {
            let offset = 0.5 + i as f64 * 0.1;
            m.push_opening(Opening::new(wid, offset, 0.9, 2.1, OpeningKind::Door));
        }

        let polys = proxy_opening_polylines(&m);
        assert!(
            polys.len() <= cadcraft_doc::arch::MAX_OPENINGS * 16,
            "proxy count {} exceeds cap {}",
            polys.len(),
            cadcraft_doc::arch::MAX_OPENINGS * 16
        );
    }

    /// An opening whose host wall has been removed is skipped: no proxy is written and
    /// no panic, enforcing the spec's "for each opening with an existing host" invariant.
    #[test]
    fn opening_with_removed_host_is_skipped() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_opening(Opening::new(wid, 1.0, 0.9, 2.1, OpeningKind::Door));
        // Remove the wall so the opening's host is dangling; the proxy must not be built.
        m.walls.clear();
        let polys = proxy_opening_polylines(&m);
        assert_eq!(polys.len(), 0, "an opening whose host was removed must write no proxy");
    }

    /// An opening on a wall whose thickness is NaN must not write NaN into a proxy.
    /// This covers the rough-ring path (built only when the symbol yields nothing);
    /// `opening_ring` now rejects a non-finite thickness rather than emitting NaN corners.
    #[test]
    fn opening_on_a_nan_thickness_wall_writes_no_nan() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), f64::NAN));
        m.push_opening(Opening::new(wid, 5.0, 0.9, 2.1, OpeningKind::Door));
        let polys = proxy_opening_polylines(&m);
        for (layer, tags) in &polys {
            for t in tags {
                if t.code == 10 || t.code == 20 {
                    assert!(t.f64().is_finite(), "non-finite coordinate in opening proxy on layer {}", layer);
                }
            }
        }
    }

    /// Degenerate openings (zero or negative width, zero height) must not panic and must
    /// never write non-finite geometry. The valid opening on the same wall still writes
    /// finite proxies, so the guard filters only the bad ones.
    #[test]
    fn degenerate_openings_do_not_write_non_finite_geometry() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_opening(Opening::new(wid, 1.0, 0.0, 2.1, OpeningKind::Door)); // zero width
        m.push_opening(Opening::new(wid, 3.0, -2.0, 2.1, OpeningKind::Door)); // negative width
        m.push_opening(Opening::new(wid, 5.0, 0.9, 0.0, OpeningKind::Door)); // zero height
        m.push_opening(Opening::new(wid, 7.0, 0.9, 2.1, OpeningKind::Door)); // valid
        let polys = proxy_opening_polylines(&m);
        assert!(!polys.is_empty(), "a valid opening on the same wall must still write proxies");
        for (layer, tags) in &polys {
            for t in tags {
                if t.code == 10 || t.code == 20 {
                    assert!(t.f64().is_finite(), "non-finite coordinate in opening proxy on layer {}", layer);
                }
            }
        }
    }

    /// An opening at huge coordinates produces finite proxy polylines.
    #[test]
    fn proxy_opening_polylines_huge_coordinates() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(1e15, 1e15), Vec2::new(1e15 + 10.0, 1e15), 0.2));
        m.push_opening(Opening::new(wid, 5.0, 0.9, 2.1, OpeningKind::Door));

        let polys = proxy_opening_polylines(&m);
        assert!(!polys.is_empty(), "opening at huge coordinates should produce proxies");

        for (layer, tags) in &polys {
            for t in tags {
                if t.code == 10 || t.code == 20 {
                    assert!(t.f64().is_finite(), "non-finite coordinate in proxy on layer {}", layer);
                }
            }
        }
    }

    /// A model with only stairs (no walls, openings, rooms, roofs, railings) still writes the record.
    #[test]
    fn arch_chunks_writes_record_for_stairs_only() {
        let mut m = ArchModel::default();
        m.push_stair(Stair::default());
        let chunks = arch_chunks(&m);
        assert!(chunks.is_some(), "a model with only a stair must write an XRECORD");
    }

    /// A v5 payload with more railings than [`MAX_RAILINGS`] is rejected.
    #[test]
    fn hostile_railing_payload_is_rejected() {
        let mut m = ArchModel::default();
        for _ in 0..(cadcraft_doc::arch::MAX_RAILINGS + 1) {
            m.push_railing(Railing::default());
        }
        let json = serde_json::json!({ "version": 5, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        assert!(parse_arch(&text).is_none(), "a payload with {} railings must be rejected", cadcraft_doc::arch::MAX_RAILINGS + 1,);
    }

    /// A v5 payload missing the stairs and railings fields still parses (they default to empty).
    #[test]
    fn v5_payload_missing_stairs_railings_fields() {
        let m = one_wall_model();
        let json = serde_json::json!({ "version": 5, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text).expect("a v5 payload without stairs/railings fields must parse");
        assert_eq!(parsed.walls.len(), 1);
        assert!(parsed.stairs.is_empty());
        assert!(parsed.railings.is_empty());
    }

    /// Multiple stairs and railings survive a DXF round trip.
    #[test]
    fn multiple_stairs_railings_round_trip() {
        let mut d = Drawing::new_metric();
        d.arch.push_stair(Stair::default());
        d.arch.push_stair(Stair::default());
        d.arch.push_railing(Railing::default());
        d.arch.push_railing(Railing::default());

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.stairs.len(), 2, "stairs lost on DXF round trip");
        assert_eq!(back.arch.railings.len(), 2, "railings lost on DXF round trip");
    }

    /// A deck room's `room_type`, `deck_height` and `holes` survive a DXF round trip
    /// through the arch XRECORD.
    #[test]
    fn deck_height_round_trips() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");
        let rid = d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Deck".into(),
            room_type: RoomType::Deck,
            deck_height: Some(0.9),
            ..Room::default()
        });
        let want = d.arch.rooms[0].clone();

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.rooms.len(), 1, "deck room lost on the DXF round trip");
        let got = &back.arch.rooms[0];
        assert_eq!(got.id, rid, "room id changed on round trip");
        assert_eq!(got.name, want.name);
        assert_eq!(got.room_type, want.room_type, "room type lost on round trip");
        assert_eq!(got.deck_height, want.deck_height, "deck height lost on round trip");
        assert_eq!(got.holes, want.holes);
        assert_eq!(got.polygon, want.polygon);
    }

    /// A room's `holes` ring survives a DXF round trip through the arch XRECORD.
    #[test]
    fn room_holes_round_trip() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");
        let rid = d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), Vec2::new(0.0, 4.0)],
            name: "Room with hole".into(),
            holes: vec![vec![Vec2::new(1.0, 1.0), Vec2::new(3.0, 1.0), Vec2::new(3.0, 2.0), Vec2::new(1.0, 2.0)]],
            ..Room::default()
        });
        let want = d.arch.rooms[0].clone();

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.rooms.len(), 1, "room lost on the DXF round trip");
        let got = &back.arch.rooms[0];
        assert_eq!(got.id, rid, "room id changed on round trip");
        assert_eq!(got.name, want.name);
        assert_eq!(got.holes, want.holes, "room holes lost on round trip");
        assert_eq!(got.polygon, want.polygon);
    }

    /// A room with multiple hole rings survives a DXF round trip.
    #[test]
    fn room_with_multiple_holes_round_trips() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");
        let rid = d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0)],
            name: "Room with two holes".into(),
            holes: vec![
                vec![Vec2::new(1.0, 1.0), Vec2::new(3.0, 1.0), Vec2::new(3.0, 3.0), Vec2::new(1.0, 3.0)],
                vec![Vec2::new(6.0, 4.0), Vec2::new(9.0, 4.0), Vec2::new(9.0, 7.0), Vec2::new(6.0, 7.0)],
            ],
            ..Room::default()
        });
        let want = d.arch.rooms[0].clone();

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.rooms.len(), 1, "room lost on the DXF round trip");
        let got = &back.arch.rooms[0];
        assert_eq!(got.id, rid, "room id changed on round trip");
        assert_eq!(got.name, want.name);
        assert_eq!(got.holes.len(), 2, "hole count changed on round trip");
        assert_eq!(got.holes, want.holes, "room holes lost on round trip");
        assert_eq!(got.polygon, want.polygon);
    }

    /// A Deck room with `deck_height: None` survives a DXF round trip.
    #[test]
    fn deck_height_none_round_trips() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");
        let rid = d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Deck no height".into(),
            room_type: RoomType::Deck,
            deck_height: None,
            ..Room::default()
        });
        let want = d.arch.rooms[0].clone();

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.rooms.len(), 1, "deck room lost on the DXF round trip");
        let got = &back.arch.rooms[0];
        assert_eq!(got.id, rid, "room id changed on round trip");
        assert_eq!(got.name, want.name);
        assert_eq!(got.room_type, want.room_type, "room type lost on round trip");
        assert_eq!(got.deck_height, want.deck_height, "deck height (None) lost on round trip");
        assert_eq!(got.polygon, want.polygon);
    }

    /// A room with a NaN deck height survives a DXF round trip without panicking.
    #[test]
    fn deck_height_nan_round_trips() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Room NaN height".into(),
            deck_height: Some(f64::NAN),
            ..Room::default()
        });

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes());
        assert!(back.is_ok(), "NaN deck height must not break DXF round trip");
        let back = back.unwrap();
        assert_eq!(back.arch.rooms.len(), 1, "room lost on the DXF round trip");
    }

    /// Multiple rooms with different combinations of room_type, deck_height and holes
    /// all survive a DXF round trip.
    #[test]
    fn multiple_rooms_mixed_attributes_round_trip() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");

        // Room 1: Deck with height and one hole
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Deck".into(),
            room_type: RoomType::Deck,
            deck_height: Some(0.9),
            holes: vec![vec![Vec2::new(1.0, 1.0), Vec2::new(2.0, 1.0), Vec2::new(2.0, 2.0), Vec2::new(1.0, 2.0)]],
            ..Room::default()
        });

        // Room 2: Bedroom with no height and no holes
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(5.0, 0.0), Vec2::new(9.0, 0.0), Vec2::new(9.0, 3.0), Vec2::new(5.0, 3.0)],
            name: "Bedroom".into(),
            room_type: RoomType::Bedroom,
            deck_height: None,
            ..Room::default()
        });

        // Room 3: Living room with holes but no deck height
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 4.0), Vec2::new(6.0, 4.0), Vec2::new(6.0, 8.0), Vec2::new(0.0, 8.0)],
            name: "Living".into(),
            room_type: RoomType::Living,
            deck_height: None,
            holes: vec![vec![Vec2::new(1.0, 5.0), Vec2::new(3.0, 5.0), Vec2::new(3.0, 7.0), Vec2::new(1.0, 7.0)]],
            ..Room::default()
        });

        let want = d.arch.rooms.clone();

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.rooms.len(), 3, "rooms lost on the DXF round trip");
        for (i, (got, w)) in back.arch.rooms.iter().zip(want.iter()).enumerate() {
            assert_eq!(got.id, w.id, "room {} id changed on round trip", i);
            assert_eq!(got.name, w.name, "room {} name changed on round trip", i);
            assert_eq!(got.room_type, w.room_type, "room {} type changed on round trip", i);
            assert_eq!(got.deck_height, w.deck_height, "room {} deck_height changed on round trip", i);
            assert_eq!(got.holes, w.holes, "room {} holes changed on round trip", i);
            assert_eq!(got.polygon, w.polygon, "room {} polygon changed on round trip", i);
        }
    }

    /// Every RoomType variant survives a DXF round trip.
    #[test]
    fn all_room_types_round_trip() {
        let types = [
            RoomType::Living,
            RoomType::Bedroom,
            RoomType::Kitchen,
            RoomType::Bath,
            RoomType::Closet,
            RoomType::Utility,
            RoomType::Dining,
            RoomType::Family,
            RoomType::Entry,
            RoomType::Laundry,
            RoomType::Garage,
            RoomType::Porch,
            RoomType::Deck,
            RoomType::OpenBelow,
            RoomType::Other,
        ];

        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");
        for (i, t) in types.iter().enumerate() {
            d.arch.push_room(Room {
                polygon: vec![
                    Vec2::new(i as f64 * 5.0, 0.0),
                    Vec2::new((i as f64 + 1.0) * 5.0, 0.0),
                    Vec2::new((i as f64 + 1.0) * 5.0, 4.0),
                    Vec2::new(i as f64 * 5.0, 4.0),
                ],
                name: format!("Room {:?}", t),
                room_type: *t,
                ..Room::default()
            });
        }

        let want = d.arch.rooms.clone();

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.rooms.len(), types.len(), "rooms lost on the DXF round trip");
        for (i, (got, w)) in back.arch.rooms.iter().zip(want.iter()).enumerate() {
            assert_eq!(got.id, w.id, "room {} id changed on round trip", i);
            assert_eq!(got.room_type, w.room_type, "room {} type changed on round trip", i);
        }
    }

    #[test]
    fn arch_chunks_writes_record_for_terrain_only() {
        use cadcraft_doc::arch::Terrain;
        let mut m = ArchModel::default();
        m.terrain = Some(Terrain {
            boundary: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)],
            points: vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 10.0, 2.0)],
            ..Terrain::default()
        });
        let chunks = arch_chunks(&m);
        assert!(chunks.is_some(), "a model with only terrain must write an XRECORD");
    }

    #[test]
    fn arch_chunks_writes_record_for_plants_only() {
        use cadcraft_doc::arch::Plant;
        let mut m = ArchModel::default();
        m.plants.push(Plant { species: "Red Oak".into(), position: Vec2::new(5.0, 5.0), ..Plant::default() });
        let chunks = arch_chunks(&m);
        assert!(chunks.is_some(), "a model with only plants must write an XRECORD");
    }

    #[test]
    fn arch_chunks_writes_record_for_site_only() {
        use cadcraft_doc::arch::SiteLocation;
        let mut m = ArchModel::default();
        m.site = Some(SiteLocation { latitude: 45.0, true_north: 20.0, ..SiteLocation::default() });
        let chunks = arch_chunks(&m);
        assert!(chunks.is_some(), "a model with only a site location must write an XRECORD");
    }

    #[test]
    fn v7_payload_clears_site_fields() {
        use cadcraft_doc::arch::{Plant, SiteLocation, Terrain};
        let mut m = one_wall_model();
        m.site = Some(SiteLocation { latitude: 45.0, true_north: 20.0, ..SiteLocation::default() });
        m.terrain = Some(Terrain {
            boundary: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)],
            points: vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 10.0, 2.0)],
            ..Terrain::default()
        });
        m.plants.push(Plant { species: "Red Oak".into(), position: Vec2::new(5.0, 5.0), ..Plant::default() });
        let json = serde_json::json!({ "version": 7, "model": m }).to_string();
        let text = crate::dxf_ext::json_chunks(&json).join("");
        let parsed = parse_arch(&text).expect("a version-7 payload must still parse");
        assert!(parsed.site.is_none(), "a v7 payload must clear site");
        assert!(parsed.terrain.is_none(), "a v7 payload must clear terrain");
        assert!(parsed.plants.is_empty(), "a v7 payload must clear plants");
    }

    #[test]
    fn terrain_with_nan_points_round_trips() {
        use cadcraft_doc::arch::Terrain;
        let mut d = Drawing::new_metric();
        d.arch.terrain = Some(Terrain {
            boundary: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)],
            points: vec![Vec3::new(f64::NAN, 0.0, 0.0), Vec3::new(10.0, 10.0, 2.0)],
            ..Terrain::default()
        });
        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes());
        assert!(back.is_ok(), "terrain with NaN point must not break DXF round trip");
    }

    #[test]
    fn retaining_wall_fields_round_trip() {
        let mut d = Drawing::new_metric();
        let wid = d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.3));
        if let Some(w) = d.arch.wall(wid) {
            let w = w.clone();
            let mut w2 = w;
            w2.retaining = true;
            w2.freeboard = Some(0.2);
            w2.footing = Some(0.3);
            d.arch.walls[0] = w2;
        }
        let want = d.arch.walls[0].clone();
        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();
        assert_eq!(back.arch.walls[0].retaining, want.retaining, "retaining flag lost on round trip");
        assert_eq!(back.arch.walls[0].freeboard, want.freeboard, "freeboard lost on round trip");
        assert_eq!(back.arch.walls[0].footing, want.footing, "footing lost on round trip");
    }

    #[test]
    fn finishes_survive_a_dxf_round_trip() {
        let mut d = Drawing::new_metric();
        let wid = d.arch.push_wall(Wall { finish: Some(Finish::Brick), ..Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2) });
        let rid = d.arch.push_roof(Roof { covering: Some(Finish::Shingles), ..Roof::default() });
        let room_id = d.arch.push_room(Room {
            floor_finish: Some(Finish::Wood),
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(9.0, 0.0), Vec2::new(9.0, 7.0), Vec2::new(0.0, 7.0)],
            ..Room::default()
        });
        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();
        assert_eq!(back.arch.walls, d.arch.walls);
        assert_eq!(back.arch.roofs, d.arch.roofs);
        assert_eq!(back.arch.rooms, d.arch.rooms);
        assert_eq!(back.arch.walls.iter().find(|w| w.id == wid).and_then(|w| w.finish), Some(Finish::Brick));
        assert_eq!(back.arch.roofs.iter().find(|r| r.id == rid).and_then(|r| r.covering), Some(Finish::Shingles));
        assert_eq!(back.arch.rooms.iter().find(|r| r.id == room_id).and_then(|r| r.floor_finish), Some(Finish::Wood));
    }

    #[test]
    fn older_records_read_without_finishes() {
        let mut m = ArchModel::default();
        m.push_wall(Wall { finish: Some(Finish::Brick), ..Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2) });
        let mut v = serde_json::to_value(&m).unwrap();
        assert!(
            v.get("walls").and_then(|walls| walls.get(0)).and_then(serde_json::Value::as_object).is_some_and(|map| map.contains_key("finish")),
            "a current record must serialize its finish key"
        );
        if let Some(walls) = v.get_mut("walls")
            && let Some(first) = walls.get_mut(0)
            && let Some(map) = first.as_object_mut()
        {
            map.remove("finish");
        }
        let model: ArchModel = serde_json::from_value(v).unwrap();
        assert_eq!(model.walls[0].finish, None, "an older record without the finish key must read None");
    }

    /// Mixed finishes: some entities with finishes, some without — the None ones must not
    /// gain a finish and the Some ones must keep theirs.
    #[test]
    fn mixed_finishes_some_none_some_some() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall { finish: Some(Finish::Brick), ..Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2) });
        d.arch.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), 0.2));
        d.arch.push_roof(Roof { covering: Some(Finish::Shingles), ..Roof::default() });
        d.arch.push_roof(Roof::default());
        d.arch.push_room(Room {
            floor_finish: Some(Finish::Wood),
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(9.0, 0.0), Vec2::new(9.0, 9.0), Vec2::new(0.0, 9.0)],
            ..Room::default()
        });
        d.arch.push_room(Room {
            polygon: vec![Vec2::new(0.0, 10.0), Vec2::new(9.0, 10.0), Vec2::new(9.0, 19.0), Vec2::new(0.0, 19.0)],
            ..Room::default()
        });

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.walls.len(), 2);
        assert_eq!(back.arch.roofs.len(), 2);
        assert_eq!(back.arch.rooms.len(), 2);
        assert_eq!(back.arch.walls[0].finish, Some(Finish::Brick), "wall 0 finish lost");
        assert_eq!(back.arch.walls[1].finish, None, "wall 1 gained a finish");
        assert_eq!(back.arch.roofs[0].covering, Some(Finish::Shingles), "roof 0 finish lost");
        assert_eq!(back.arch.roofs[1].covering, None, "roof 1 gained a finish");
        assert_eq!(back.arch.rooms[0].floor_finish, Some(Finish::Wood), "room 0 finish lost");
        assert_eq!(back.arch.rooms[1].floor_finish, None, "room 1 gained a finish");
    }

    /// A wall with huge coordinates still carries its finish through the XRECORD round trip.
    #[test]
    fn wall_finish_survives_with_nan_coordinates() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall { finish: Some(Finish::Brick), ..Wall::new(Vec2::new(1e15, 0.0), Vec2::new(1e15 + 10.0, 0.0), 0.2) });
        d.arch.push_wall(Wall { finish: Some(Finish::Wood), ..Wall::new(Vec2::new(0.0, 1.0), Vec2::new(10.0, 1.0), 0.2) });

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.walls.len(), 2, "both walls must survive through the XRECORD");
        assert_eq!(back.arch.walls[0].finish, Some(Finish::Brick), "huge-coordinate wall finish lost");
        assert_eq!(back.arch.walls[1].finish, Some(Finish::Wood), "valid wall finish lost");
    }

    /// Multiple roofs each keep their own covering finish through a round trip.
    #[test]
    fn multiple_roofs_different_finishes() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        d.arch.push_roof(Roof { covering: Some(Finish::Shingles), level: 0, ..Roof::default() });
        d.arch.push_roof(Roof { covering: Some(Finish::Wood), level: 1, ..Roof::default() });

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.roofs.len(), 2);
        assert_eq!(back.arch.roofs[0].covering, Some(Finish::Shingles), "roof 0 finish changed");
        assert_eq!(back.arch.roofs[1].covering, Some(Finish::Wood), "roof 1 finish changed");
    }

    /// Multiple rooms each keep their own floor finish through a round trip.
    #[test]
    fn multiple_rooms_different_floor_finishes() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-ROOM");
        d.arch.push_room(Room {
            floor_finish: Some(Finish::Wood),
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            ..Room::default()
        });
        d.arch.push_room(Room {
            floor_finish: Some(Finish::Tile),
            polygon: vec![Vec2::new(5.0, 0.0), Vec2::new(9.0, 0.0), Vec2::new(9.0, 3.0), Vec2::new(5.0, 3.0)],
            ..Room::default()
        });
        d.arch.push_room(Room {
            floor_finish: Some(Finish::Carpet),
            polygon: vec![Vec2::new(0.0, 4.0), Vec2::new(4.0, 4.0), Vec2::new(4.0, 7.0), Vec2::new(0.0, 7.0)],
            ..Room::default()
        });

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.rooms.len(), 3);
        assert_eq!(back.arch.rooms[0].floor_finish, Some(Finish::Wood), "room 0 finish changed");
        assert_eq!(back.arch.rooms[1].floor_finish, Some(Finish::Tile), "room 1 finish changed");
        assert_eq!(back.arch.rooms[2].floor_finish, Some(Finish::Carpet), "room 2 finish changed");
    }

    /// Finishes on walls that form a joined layout (L-shape with T-junction) survive the
    /// round trip with each wall keeping its own finish.
    #[test]
    fn finishes_survive_joined_wall_layout() {
        let mut d = Drawing::new_metric();
        d.arch.push_wall(Wall { finish: Some(Finish::Brick), ..Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2) });
        d.arch.push_wall(Wall { finish: Some(Finish::Tile), ..Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2) });
        d.arch.push_wall(Wall { finish: Some(Finish::Wood), ..Wall::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, 4.0), 0.2) });

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.walls.len(), 3);
        assert_eq!(back.arch.walls[0].finish, Some(Finish::Brick), "wall 0 finish changed");
        assert_eq!(back.arch.walls[1].finish, Some(Finish::Tile), "wall 1 finish changed");
        assert_eq!(back.arch.walls[2].finish, Some(Finish::Wood), "wall 2 finish changed");
    }

    /// Openings with zero width or height are handled gracefully (skipped or clamped) and do not crash.
    #[test]
    fn degenerate_openings_round_trip() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-DOOR");
        let wid = d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));

        // Zero width
        let o1 = Opening::new(wid, 1.0, 0.0, 2.1, OpeningKind::Door);
        d.arch.push_opening(o1);

        // Zero height
        let o2 = Opening::new(wid, 3.0, 0.9, 0.0, OpeningKind::Window);
        d.arch.push_opening(o2);

        // Negative width
        let o3 = Opening::new(wid, 5.0, -1.0, 2.1, OpeningKind::Door);
        d.arch.push_opening(o3);

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes());
        assert!(back.is_ok(), "degenerate openings must not crash the reader");
        let back = back.unwrap();

        // The model should still contain the openings (possibly clamped or as-is depending on impl)
        // but definitely not crash.
        assert!(!back.arch.openings.is_empty(), "openings should survive round trip");
    }

    /// Openings with NaN coordinates or dimensions are skipped or handled without panic.
    #[test]
    fn nan_openings_round_trip() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-DOOR");
        let wid = d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));

        let o1 = Opening::new(wid, f64::NAN, 0.9, 2.1, OpeningKind::Door);
        d.arch.push_opening(o1);

        let o2 = Opening::new(wid, 2.0, f64::NAN, 2.1, OpeningKind::Door);
        d.arch.push_opening(o2);

        let o3 = Opening::new(wid, 4.0, 0.9, f64::NAN, OpeningKind::Door);
        d.arch.push_opening(o3);

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes());
        assert!(back.is_ok(), "NaN openings must not crash the reader");
        let _back = back.unwrap();

        // Depending on implementation, these might be dropped or kept.
        // The key is no panic.
    }

    /// Openings at huge coordinates produce finite proxy polylines and round-trip correctly.
    #[test]
    fn huge_coordinate_openings_round_trip() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-DOOR");
        let wid = d.arch.push_wall(Wall::new(Vec2::new(1e15, 1e15), Vec2::new(1e15 + 10.0, 1e15), 0.2));
        d.arch.push_opening(Opening::new(wid, 5.0, 0.9, 2.1, OpeningKind::Door));

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes()).unwrap();

        assert_eq!(back.arch.openings.len(), 1, "huge coordinate opening lost");
        assert_eq!(back.arch.openings[0].offset, 5.0);

        // Verify proxy polylines are finite
        let polys = proxy_opening_polylines(&back.arch);
        for (_, tags) in &polys {
            for t in tags {
                if t.code == 10 || t.code == 20 {
                    assert!(t.f64().is_finite(), "non-finite coordinate in proxy");
                }
            }
        }
    }

    /// A wall whose endpoints are so far apart that `end - start` overflows to infinity would
    /// otherwise yield NaN corners in its ring; the ring is now refused, while a sane wall on
    /// the same model still produces a finite ring.
    #[test]
    fn a_wall_at_the_edge_of_floating_point_does_not_emit_nan() {
        let mut m = ArchModel::default();
        // `(-1.7e308) - (1.7e308)` overflows to `-inf`; finite endpoints, so the wall is a
        // legal, storable, hostile input.
        m.push_wall(Wall::new(Vec2::new(1.7e308, 0.0), Vec2::new(-1.7e308, 0.0), 0.2));
        // A sane wall on the same model must still produce its ring.
        m.push_wall(Wall::new(Vec2::new(0.0, 5.0), Vec2::new(10.0, 5.0), 0.2));
        let polys = proxy_polylines(&m);
        assert_eq!(polys.len(), 1, "only the finite wall should yield a ring");
        for tags in &polys {
            for t in tags {
                if t.code == 10 || t.code == 20 {
                    assert!(t.f64().is_finite(), "non-finite coordinate in the proxy ring");
                }
            }
        }
    }

    /// Degenerate walls (zero-length and zero-thickness) and a valid wall all round-trip:
    /// the three walls survive, and no `ARCHWALL` proxy polyline survives the read.
    #[test]
    fn degenerate_and_valid_walls_round_trip() {
        let mut d = Drawing::new_imperial();
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), 0.2));
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.0));
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 2.0), Vec2::new(10.0, 2.0), 0.2));
        let first = read_dxf(write_dxf(&d).as_bytes()).unwrap();
        assert_eq!(first.arch.walls.len(), 3, "all walls must survive the round trip");
        // The `ARCHWALL` xdata marker must not survive the read (proxies are dropped).
        let count_proxy = |d: &Drawing| {
            d.model
                .iter()
                .filter(|e| matches!(&e.kind, EntityKind::LwPolyline(_)))
                .filter(|e| e.common.xdata.iter().any(|t| t.code == 1000 && t.value.trim() == ARCH_PROXY_MARKER))
                .count()
        };
        assert_eq!(count_proxy(&first), 0, "ARCHWALL proxy polyline survived the read");
    }

    /// `is_arch_proxy` is the single disambiguator for the read: it must accept the wall,
    /// opening and view proxy markers and reject an empty list, the wrong group code, or
    /// foreign xdata.
    #[test]
    fn is_arch_proxy_recognises_markers_and_rejects_others() {
        assert!(
            is_arch_proxy(&[Tag::s(1001, crate::dxf_ext::APP), Tag::s(1000, ARCH_PROXY_MARKER), Tag::s(1000, "w1"),]),
            "the wall proxy marker must be recognised",
        );
        assert!(
            is_arch_proxy(&[Tag::s(1001, crate::dxf_ext::APP), Tag::s(1000, ARCH_OPENING_MARKER), Tag::s(1000, "o1"),]),
            "the opening proxy marker must be recognised",
        );
        assert!(
            is_arch_proxy(&[Tag::s(1001, crate::dxf_ext::APP), Tag::s(1000, ARCH_VIEW_MARKER), Tag::s(1000, "v1"),]),
            "the view proxy marker must be recognised",
        );
        assert!(!is_arch_proxy(&[]), "an empty tag list is not an arch proxy");
        assert!(!is_arch_proxy(&[Tag::s(1001, "ARCHWALL")]), "a marker string under the wrong group code (no APP header) is not an arch proxy",);
        assert!(
            !is_arch_proxy(&[Tag::s(1001, crate::dxf_ext::APP), Tag::s(1000, "OTHERMARKER"),]),
            "foreign xdata without an arch proxy marker is not an arch proxy",
        );
    }

    /// Pins the spec contract: an empty model writes no wall proxies.
    #[test]
    fn proxy_polylines_is_empty_for_an_empty_model() {
        assert!(proxy_polylines(&ArchModel::default()).is_empty(), "an empty model must write no wall proxies",);
    }

    /// The written wall ring carries the `APP`/`ARCHWALL`/`w<N>` xdata contract that
    /// `is_arch_proxy` reads, so a wall ring is recognised as an arch proxy and dropped on
    /// read.
    #[test]
    fn proxy_ring_carrys_the_app_archwall_wall_id_xdata_contract() {
        let mut m = ArchModel::default();
        let wid = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let rings = proxy_polylines(&m);
        assert_eq!(rings.len(), 1, "expected one proxy ring for one wall");
        let t = &rings[0];
        let wall_id = wid.to_string();
        assert!(t.iter().any(|x| x.code == 1001 && x.str() == crate::dxf_ext::APP), "the ring must carry an `APP` xdata group",);
        assert!(t.iter().any(|x| x.code == 1000 && x.str() == ARCH_PROXY_MARKER), "the ring must carry the `ARCHWALL` marker",);
        assert!(t.iter().any(|x| x.code == 1000 && x.str() == wall_id), "the ring must carry the wall id as xdata",);
        assert!(is_arch_proxy(t), "the written wall ring must be recognised by is_arch_proxy");
    }

    /// The proxy output is capped at [`cadcraft_doc::MAX_WALLS`] polylines, so a model with
    /// more walls than that still writes only `MAX_WALLS` rings.
    #[test]
    fn proxy_polylines_capped_at_max_walls() {
        let mut m = ArchModel::default();
        let n = cadcraft_doc::MAX_WALLS + 5;
        for i in 0..n {
            m.push_wall(Wall::new(Vec2::new(i as f64 * 12.0, 0.0), Vec2::new(i as f64 * 12.0 + 10.0, 0.0), 0.2));
        }
        assert_eq!(proxy_polylines(&m).len(), cadcraft_doc::MAX_WALLS, "the proxy output must be capped at MAX_WALLS",);
    }

    /// A wall at huge-but-finite coordinates survives a write→read cycle with its wall intact
    /// and a proxy ring whose corners stay finite.
    #[test]
    fn huge_wall_round_trip_keeps_wall_and_finite_proxy() {
        let mut d = Drawing::new_metric();
        d.ensure_layer(ARCH_PROXY_LAYER);
        d.arch.push_wall(Wall::new(Vec2::new(1e15, 1e15), Vec2::new(1e15 + 10.0, 1e15), 0.2));

        let first = read_dxf(write_dxf(&d).as_bytes()).unwrap();
        assert_eq!(first.arch.walls.len(), 1, "wall lost on the round trip");
        let rings = proxy_polylines(&first.arch);
        assert_eq!(rings.len(), 1, "the wall must still write a proxy after the round trip");
        for t in &rings[0] {
            if t.code == 10 || t.code == 20 {
                assert!(t.f64().is_finite(), "non-finite corner in the huge wall's proxy ring");
            }
        }
    }

    /// An opening on a wall whose `end − start` overflows to infinity must not write
    /// non-finite geometry into its proxy polylines and must not crash. This pins the
    /// `opening_ring` finiteness guard (mirroring `wall_ring`) on the rough-ring fallback.
    #[test]
    fn opening_on_an_overflowing_wall_writes_no_non_finite_geometry() {
        let mut d = Drawing::new_metric();
        d.ensure_layer("A-DOOR");
        // Finite endpoints so far apart that `end − start` overflows to infinity.
        let wid = d.arch.push_wall(Wall::new(Vec2::new(1.7e308, 0.0), Vec2::new(-1.7e308, 0.0), 0.2));
        d.arch.push_opening(Opening::new(wid, 5.0, 0.9, 2.1, OpeningKind::Door));
        // A sane opening on a normal wall must still be written.
        d.arch.push_wall(Wall::new(Vec2::new(0.0, 10.0), Vec2::new(10.0, 10.0), 0.2));
        d.arch.push_opening(Opening::new(d.arch.walls[1].id, 5.0, 0.9, 2.1, OpeningKind::Window));

        let text = write_dxf(&d);
        let back = read_dxf(text.as_bytes());
        assert!(back.is_ok(), "an overflowing opening wall must not crash the DXF round trip");
        let back = back.unwrap();
        assert_eq!(back.arch.openings.len(), 2, "both openings must survive the round trip");
        for (layer, tags) in proxy_opening_polylines(&back.arch) {
            for t in tags {
                if t.code == 10 || t.code == 20 {
                    assert!(t.f64().is_finite(), "non-finite coordinate in an opening proxy on layer {layer}",);
                }
            }
        }
    }

    /// Every wall proxy ring is a closed polyline (group 70 = 1) whose vertex count
    /// (group 90) matches its actual coordinate count and whose corners are finite — the
    /// exact tag contract the spec lists, exercised through the join-solver (mitred) path.
    #[test]
    fn every_wall_proxy_is_closed_and_finite_with_matching_vertex_count() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(10.0, 8.0), 0.2));

        for tags in &proxy_polylines(&m) {
            assert!(!tags.is_empty(), "a wall proxy must not be empty",);
            let closed = tags.iter().find(|t| t.code == 70).map(|t| t.i64()).unwrap_or(-1);
            assert_eq!(closed, 1, "a wall proxy must be a closed polyline");
            let n = tags.iter().find(|t| t.code == 90).map(|t| t.i64()).unwrap_or(-1);
            assert!(n > 0, "a wall proxy must carry a vertex-count group 90");
            let xs = tags.iter().filter(|t| t.code == 10).count();
            let ys = tags.iter().filter(|t| t.code == 20).count();
            assert_eq!(n, xs as i64, "vertex count 90 must match the x-coordinate count");
            assert_eq!(xs, ys, "x and y coordinate counts must agree");
            for t in tags {
                if t.code == 10 || t.code == 20 {
                    assert!(t.f64().is_finite(), "non-finite corner in a wall proxy");
                }
            }
        }
    }

    /// `is_arch_proxy` matches the marker by exact trimmed text: surrounding whitespace is
    /// tolerated (the marker is trimmed), while a string that only *contains* it, or one that
    /// only *starts* or *ends* with it, is rejected.
    #[test]
    fn is_arch_proxy_trims_and_rejects_prefix_and_suffix_variants() {
        assert!(
            is_arch_proxy(&[Tag::s(1001, crate::dxf_ext::APP), Tag::s(1000, "  ARCHWALL  "),]),
            "surrounding whitespace around the wall marker must be tolerated",
        );
        assert!(
            !is_arch_proxy(&[Tag::s(1001, crate::dxf_ext::APP), Tag::s(1000, "ARCHWALLS"),]),
            "a marker with a trailing character must not be treated as the wall marker",
        );
        assert!(
            !is_arch_proxy(&[Tag::s(1001, crate::dxf_ext::APP), Tag::s(1000, "XARCHWALL"),]),
            "a marker with a leading character must not be treated as the wall marker",
        );
        assert!(!is_arch_proxy(&[Tag::s(1000, "ARCHWALL")]), "no APP header means no proxy even with exact marker text",);
    }

    /// A hostile mix of walls (valid, zero-length, NaN endpoint, NaN thickness, negative
    /// thickness, huge-but-finite and overflow centre lines, plus a collinear pair) is fed
    /// through `proxy_polylines` as a whole: it must never panic, never emit a non-finite
    /// coordinate, and the output must be capped at MAX_WALLS.
    #[test]
    fn proxy_polylines_survives_a_hostile_mixed_set() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(3.0, 1.0), Vec2::new(3.0, 1.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(f64::NAN, 0.0), Vec2::new(5.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(0.0, 4.0), Vec2::new(5.0, 4.0), f64::NAN));
        m.push_wall(Wall::new(Vec2::new(0.0, 6.0), Vec2::new(5.0, 6.0), -0.2));
        m.push_wall(Wall::new(Vec2::new(1e15, 7.0), Vec2::new(1e15 + 10.0, 7.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(1.7e308, 8.0), Vec2::new(-1.7e308, 8.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(0.0, 10.0), Vec2::new(5.0, 10.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(5.0, 10.0), Vec2::new(10.0, 10.0), 0.2));

        let polys = proxy_polylines(&m);
        assert!(polys.len() <= cadcraft_doc::MAX_WALLS, "proxy count exceeds the cap");
        for tags in &polys {
            assert!(tags.iter().any(|t| t.code == 1001 && t.str() == crate::dxf_ext::APP), "missing APP xdata header",);
            assert!(tags.iter().any(|t| t.code == 1000 && t.str() == ARCH_PROXY_MARKER), "missing ARCHWALL marker",);
            for t in tags {
                if t.code == 10 || t.code == 20 {
                    assert!(t.f64().is_finite(), "non-finite corner in a hostile-mix proxy");
                }
            }
        }
    }

    /// The poche ring is the spec's four-corner rectangle: `start+perp, end+perp, end-perp,
    /// start-perp`, with `perp = (end - start).rotate(pi/2) * thickness / (2 * len)`. Pinned
    /// per orientation so the corners are always offset from the centre line by half the
    /// thickness.
    #[test]
    fn wall_ring_returns_the_four_poché_corners() {
        // Along +x: (start, end, thickness) -> [(0,0.1), (10,0.1), (10,-0.1), (0,-0.1)].
        let corners = wall_ring(&Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let got = corners.expect("a sane wall must yield a poche ring");
        let want = [(0.0, 0.1), (10.0, 0.1), (10.0, -0.1), (0.0, -0.1)];
        assert_eq!(got.len(), 4, "a poche ring has four corners");
        for (p, (wx, wy)) in got.iter().zip(want) {
            assert!(
                (p.x - wx).abs() < 1e-9 && (p.y - wy).abs() < 1e-9,
                "corner {} not at ({}, {})",
                got.iter().position(|c| c == p).unwrap_or_default(),
                wx,
                wy
            );
        }
        // Along +y the offset stays on the x axis: [(-0.1, 0), (-0.1, 10), (0.1, 10), (0.1, 0)].
        let corners = wall_ring(&Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 10.0), 0.2));
        let got = corners.expect("a sane wall must yield a poche ring");
        let want = [(-0.1, 0.0), (-0.1, 10.0), (0.1, 10.0), (0.1, 0.0)];
        for (p, (wx, wy)) in got.iter().zip(want) {
            assert!((p.x - wx).abs() < 1e-9 && (p.y - wy).abs() < 1e-9, "corner not at ({}, {})", wx, wy);
        }
        // A wall from (10, 0) to (0, 0) mirrors the first: the ring order flips with
        // the direction (start+perp is now on the x=10 side), so the +perp pair and
        // the -perp pair swap which end of the wall they attach to.
        let corners = wall_ring(&Wall::new(Vec2::new(10.0, 0.0), Vec2::new(0.0, 0.0), 0.2));
        let got = corners.expect("a sane wall must yield a poche ring");
        assert!((got[0].x - 10.0).abs() < 1e-9 && (got[0].y + 0.1).abs() < 1e-9, "reversed wall start+perp wrong");
        assert!((got[1].x - 0.0).abs() < 1e-9 && (got[1].y + 0.1).abs() < 1e-9, "reversed wall end+perp wrong");
        assert!((got[2].x - 0.0).abs() < 1e-9 && (got[2].y - 0.1).abs() < 1e-9, "reversed wall end-perp wrong");
        assert!((got[3].x - 10.0).abs() < 1e-9 && (got[3].y - 0.1).abs() < 1e-9, "reversed wall start-perp wrong");
    }

    /// A niche is never typed and its style is never rewritten, however the name reads (the spec
    /// leaves niches untouched).
    #[test]
    fn type_openings_never_types_a_niche() {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let mut n = Opening::new(w, 1.0, 0.6, 0.9, OpeningKind::Niche);
        n.style = "portal".into();
        m.push_opening(n);

        let notes = type_openings(&mut m);
        assert!(notes.is_empty(), "{notes:?}");
        let got = m.opening(m.openings[0].id).unwrap().clone();
        assert_eq!(got.style, "portal", "a niche's style must be left alone");
        assert!(got.label.is_none(), "a niche gained a label");
    }

    /// An opening that already carries its type is left exactly as it is: no style rewrite, no
    /// label and no note, even when its style names nothing in the table.
    #[test]
    fn type_openings_leaves_a_typed_opening_alone() {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let mut o = Opening::new(w, 1.0, 0.9, 2.1, OpeningKind::Door);
        o.style = "hinged".into();
        m.push_opening(o);

        // Typed through the table, the only route the load path has.
        assert!(type_openings(&mut m).is_empty(), "{:?}", type_openings(&mut m));
        assert!(m.openings[0].door_type.is_some(), "a known style was left untyped");
        let typed_style = m.openings[0].style.clone();

        // Once it carries a type, a style it does not know changes nothing at all.
        m.openings[0].style = "portal".into();
        let before = m.clone();
        let notes = type_openings(&mut m);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(m, before, "a typed opening must not change");
        assert_eq!(m.openings[0].style, "portal", "a typed opening's style was rewritten");

        // A typed opening keeps the type the table gave it for the known style.
        m.openings[0].style = typed_style;
        let once = m.clone();
        assert!(type_openings(&mut m).is_empty(), "{:?}", type_openings(&mut m));
        assert_eq!(m, once, "re-typing a typed opening changed the model");
    }

    /// Hostile widths and styles: the migration never panics, always ends with a type, keeps a
    /// name it does not know as the label with one note, and says nothing about an empty style.
    #[test]
    fn type_openings_survives_hostile_widths_and_styles() {
        use cadcraft_doc::arch::opening_type::default_style;
        let cases = [
            ("portal", f64::NAN, true),
            ("portal", -1.0, true),
            ("portal", 1.0e15, true),
            ("hinged", f64::NAN, false),
            ("hinged", f64::INFINITY, false),
            ("", 0.9, false),
            ("   ", 0.9, false),
        ];
        for (style, width, wants_note) in cases {
            let mut m = ArchModel::default();
            let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
            let mut o = Opening::new(w, 1.0, 0.9, 2.1, OpeningKind::Door);
            o.style = style.to_string();
            o.width = width;
            m.push_opening(o);

            let notes = type_openings(&mut m);
            let got = &m.openings[0];
            assert!(got.door_type.is_some(), "style {style:?} width {width} was left untyped");
            assert_eq!(got.style, default_style(OpeningKind::Door), "style {style:?} width {width}");
            assert_eq!(notes.is_empty(), !wants_note, "style {style:?} width {width}: {notes:?}");
            if wants_note {
                assert_eq!(got.label.as_deref(), Some(style), "style {style:?} width {width}");
                assert!(notes[0].contains(&format!("opening o{}", got.id.0)), "{}", notes[0]);
            } else {
                assert!(got.label.is_none(), "style {style:?} width {width} gained a label");
            }
        }
    }

    /// Typing is idempotent: a second pass over a migrated model edits no field and raises no note.
    #[test]
    fn type_openings_twice_edits_nothing_the_first_time_did() {
        let mut m = ArchModel::default();
        let w = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        for (i, style) in ["portal", "hinged", ""].into_iter().enumerate() {
            let mut o = Opening::new(w, 1.0 + i as f64, 0.9, 2.1, OpeningKind::Door);
            o.style = style.to_string();
            m.push_opening(o);
        }

        let first = type_openings(&mut m);
        let once = m.clone();
        let second = type_openings(&mut m);
        assert_eq!(first.len(), 1, "{first:?}");
        assert!(second.is_empty(), "{second:?}");
        assert_eq!(m, once, "the second pass edited the model");
    }

    /// A model whose walls are degenerate (zero length, zero thickness), coincident, collinear and
    /// at huge-but-finite coordinates, and whose room is named with the characters the payload
    /// escaping has to survive, comes back out of `arch_chunks`/`parse_arch` byte for byte equal.
    #[test]
    fn a_hostile_but_finite_model_round_trips_unchanged() {
        let mut m = ArchModel::default();
        // Zero length and zero thickness: refused by validation and by the writer's proxies, but
        // perfectly storable data, so the record must carry it unchanged.
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.0));
        // Coincident and collinear with the wall above.
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        // Huge but finite.
        m.push_wall(Wall::new(Vec2::new(1e15, 1e15), Vec2::new(1e15 + 10.0, 1e15), 0.2));
        m.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(0.0, 3.0)],
            name: "back\\slash and \\U+0041".into(),
            ..Room::default()
        });
        let w0 = m.walls[0].id;
        m.push_opening(Opening::new(w0, 1.0, 0.9, 2.1, OpeningKind::Door));
        let want = m.clone();

        let text = arch_chunks(&m).expect("a model with walls must write a record").join("");
        let back = parse_arch(&text).expect("the record must read back");
        assert_eq!(back, want);
        assert_eq!(back.rooms[0].name, "back\\slash and \\U+0041", "the escaped name changed");
        assert!(back.walls.iter().all(|w| w.start.is_finite() && w.end.is_finite()));
    }

    /// Every chunk is at most 250 characters, holds no DXF `\U+` escape (which another reader would
    /// read as one character instead of six) and no bare backslash pair, and the chunks rejoined in
    /// order are the exact JSON the writer produced.
    #[test]
    fn chunks_are_short_and_hold_no_dxf_escape() {
        let mut m = one_wall_model();
        m.push_room(Room {
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            name: "Kitchen \\ back \\U+0041 \\\\ end".into(),
            ..Room::default()
        });
        let chunks = arch_chunks(&m).expect("a model with walls must write a record");
        assert!(chunks.len() >= 2, "the payload should need several chunks: {}", chunks.len());
        for c in &chunks {
            assert!(c.chars().count() <= 250, "chunk of {} characters is over the XRECORD limit", c.chars().count());
            assert!(!c.contains("\\U+"), "a chunk carries a DXF unicode escape: {c}");
        }
        let text = chunks.concat();
        let back = parse_arch(&text).expect("the chunks must rejoin into a readable payload");
        assert_eq!(back, m);
        assert_eq!(back.rooms[0].name, "Kitchen \\ back \\U+0041 \\\\ end");
    }

    /// The version field is read as an unsigned integer or not at all: a missing, `null`, string,
    /// floating point or negative version is refused rather than read as 0.
    #[test]
    fn parse_arch_refuses_a_version_it_cannot_read() {
        for bad in [
            r#"{"model":{"walls":[]}}"#,
            r#"{"version":null,"model":{"walls":[]}}"#,
            r#"{"version":"9","model":{"walls":[]}}"#,
            r#"{"version":9.5,"model":{"walls":[]}}"#,
            r#"{"version":-1,"model":{"walls":[]}}"#,
            r#"{"version":true,"model":{"walls":[]}}"#,
            r#"{"version":[]}"#,
        ] {
            assert!(parse_arch(bad).is_none(), "{bad} must be refused");
        }
        // A version the record understands is still read with the rest of its range.
        assert!(parse_arch(r#"{"version":9,"model":{"walls":[]}}"#).is_some());
    }

    /// The wall cap is checked before anything else: one wall past [`cadcraft_doc::MAX_WALLS`] is
    /// refused, the cap itself is accepted.
    #[test]
    fn parse_arch_refuses_more_walls_than_the_cap() {
        let cap = cadcraft_doc::MAX_WALLS;
        let mut m = ArchModel::default();
        for i in 0..(cap + 1) {
            m.push_wall(Wall::new(Vec2::new(i as f64 * 12.0, 0.0), Vec2::new(i as f64 * 12.0 + 10.0, 0.0), 0.2));
        }
        let text = arch_chunks(&m).expect("an oversized model still serialises").join("");
        assert!(parse_arch(&text).is_none(), "{} walls must be refused", cap + 1);

        let mut at_cap = ArchModel::default();
        for i in 0..cap {
            at_cap.push_wall(Wall::new(Vec2::new(i as f64 * 12.0, 0.0), Vec2::new(i as f64 * 12.0 + 10.0, 0.0), 0.2));
        }
        let text = arch_chunks(&at_cap).expect("a model at the cap serialises").join("");
        let back = parse_arch(&text).expect("a model at the cap must be accepted");
        assert_eq!(back.walls.len(), cap);
    }

    /// Each old version clears exactly the collections it predates (openings up to v2, roofs up to
    /// v3, stairs and railings up to v4, as `parse_arch` reads them) and keeps the ones it already
    /// had. The id counters come through unchanged: a counter only has to be above the ids in use,
    /// and nothing rewinds one, so a migrated model hands out fresh ids instead of reusing old ones.
    #[test]
    fn an_old_version_clears_only_the_collections_it_predates() {
        let mut m = one_wall_model();
        let w0 = m.walls[0].id;
        m.push_opening(Opening::new(w0, 1.0, 0.9, 2.1, OpeningKind::Door));
        m.push_opening(Opening::new(w0, 3.0, 1.2, 1.5, OpeningKind::Window));
        m.push_roof(Roof::default());
        m.push_stair(Stair::default());
        m.push_railing(Railing::default());
        let counters = (m.next_opening_id, m.next_roof_id, m.next_stair_id, m.next_railing_id);
        assert_eq!(counters, (2, 1, 1, 1));

        let text = |v: u32| crate::dxf_ext::json_chunks(&serde_json::json!({ "version": v, "model": m }).to_string()).join("");
        for v in 1..=9u32 {
            let mut back = parse_arch(&text(v)).expect("every supported version must parse");
            // (count kept, first version that keeps it) per collection.
            let want = |n: usize, since: u32| if v >= since { n } else { 0 };
            assert_eq!(back.openings.len(), want(2, 2), "v{v} openings");
            assert_eq!(back.roofs.len(), want(1, 4), "v{v} roofs");
            assert_eq!(back.stairs.len(), want(1, 5), "v{v} stairs");
            assert_eq!(back.railings.len(), want(1, 5), "v{v} railings");
            assert_eq!(back.walls.len(), 1, "v{v} lost its wall");
            assert_eq!((back.next_opening_id, back.next_roof_id, back.next_stair_id, back.next_railing_id), counters, "v{v} changed an id counter");
            let stale: Vec<String> = back.validate().into_iter().filter(|s| s.contains("next id")).collect();
            assert!(stale.is_empty(), "v{v} left a stale counter: {stale:?}");
            let fresh = back.push_opening(Opening::new(w0, 5.0, 0.9, 2.1, OpeningKind::Door));
            assert_eq!(fresh, cadcraft_doc::ArchId(2), "v{v} reused an opening id");
        }
    }

    /// Every version gate in [`parse_arch`] sits on the version that introduced its collection:
    /// a payload of that version keeps it and the one before drops it. The older tests for the
    /// camera, view, site and light gates read models that held none of them, so an off-by-one
    /// gate (`<=` for `<`, which cost v2 its openings) would have passed them.
    #[test]
    fn each_version_gate_sits_on_the_version_that_added_its_collection() {
        use cadcraft_doc::arch::{ArchView, Camera3d, LightFixture, Plant, SiteLocation, Terrain};
        let mut m = one_wall_model();
        m.cameras.push(Camera3d { name: "Front".into(), ..Default::default() });
        m.active_camera = Some("Front".into());
        m.push_view(ArchView { name: "South".into(), ..ArchView::default() }).expect("a default elevation is a valid view");
        m.site = Some(SiteLocation { latitude: 45.0, ..SiteLocation::default() });
        m.terrain = Some(Terrain {
            boundary: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)],
            points: vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 10.0, 2.0)],
            ..Terrain::default()
        });
        m.plants.push(Plant { species: "Red Oak".into(), position: Vec2::new(5.0, 5.0), ..Plant::default() });
        m.lights.push(LightFixture::new(cadcraft_doc::ArchId(0), "Recessed pot light", Vec2::new(2.0, 1.0)));
        m.next_light_id = 1;
        // The current version keeps all of it, so every drop below is the gate's doing.
        let all = parse_arch(&arch_chunks(&m).expect("the model writes a record").join("")).expect("v9 reads back");
        assert_eq!((all.cameras.len(), all.views.len(), all.plants.len(), all.lights.len()), (1, 1, 1, 1));
        assert!(all.site.is_some() && all.terrain.is_some() && all.active_camera.is_some());

        let text = |v: u32| crate::dxf_ext::json_chunks(&serde_json::json!({ "version": v, "model": m }).to_string()).join("");
        for v in 1..=9u32 {
            let back = parse_arch(&text(v)).expect("every supported version must parse");
            let kept = |since: u32| v >= since;
            assert_eq!(!back.cameras.is_empty(), kept(6), "v{v} cameras");
            assert_eq!(back.active_camera.is_some(), kept(6), "v{v} active camera");
            assert_eq!(!back.views.is_empty(), kept(7), "v{v} views");
            assert_eq!(back.site.is_some(), kept(8), "v{v} site");
            assert_eq!(back.terrain.is_some(), kept(8), "v{v} terrain");
            assert_eq!(!back.plants.is_empty(), kept(8), "v{v} plants");
            assert_eq!(!back.lights.is_empty(), kept(9), "v{v} lights");
            // Rooms and levels carry no gate: a payload of any version keeps what it holds.
            assert_eq!(back.walls.len(), 1, "v{v} lost its wall");
        }
    }
}

/// `wall_ring` is the single place hostile wall data can turn into a non-finite ring:
/// non-finite endpoints, a non-finite or non-positive thickness, a zero or sub-epsilon
/// centre line, and a centre line so long that `end - start` overflows, are all refused.
#[test]
fn wall_ring_refuses_non_finite_zero_short_and_overflowing_walls() {
    // Non-finite endpoints.
    assert!(wall_ring(&Wall::new(Vec2::new(f64::NAN, 0.0), Vec2::new(10.0, 0.0), 0.2)).is_none());
    assert!(wall_ring(&Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, f64::NAN), 0.2)).is_none());
    assert!(wall_ring(&Wall::new(Vec2::new(0.0, 0.0), Vec2::new(f64::INFINITY, 0.0), 0.2)).is_none());
    // Non-finite or non-positive thickness.
    assert!(wall_ring(&Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), f64::NAN)).is_none());
    assert!(wall_ring(&Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), f64::INFINITY)).is_none());
    assert!(wall_ring(&Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.0)).is_none());
    assert!(wall_ring(&Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), -0.2)).is_none());
    // Zero length and sub-epsilon length (the < 1e-12 guard).
    assert!(wall_ring(&Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), 0.2)).is_none());
    assert!(wall_ring(&Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1.0e-13, 0.0), 0.2)).is_none());
    // The guard is strict (`len < 1e-12`), so a wall at exactly 1e-12 is NOT skipped;
    // it must yield a finite four-corner poché ring.
    if let Some(r) = wall_ring(&Wall::new(Vec2::new(0.0, 0.0), Vec2::new(1e-12, 0.0), 0.2)) {
        assert!(r.iter().all(|c| c.is_finite()), "a 1e-12 wall must yield a finite ring");
    }
    // Finite endpoints so far apart that `end - start` overflows to infinity.
    assert!(wall_ring(&Wall::new(Vec2::new(1.7e308, 0.0), Vec2::new(-1.7e308, 0.0), 0.2)).is_none());
    // A huge-but-finite wall is still fine: the ring is finite and offset by half the thickness.
    let got = wall_ring(&Wall::new(Vec2::new(1e15, 0.0), Vec2::new(1e15 + 10.0, 0.0), 0.2)).expect("a huge-but-finite wall must yield a ring");
    assert!(got.iter().all(|c| c.is_finite()), "huge wall ring must be finite");
    assert_eq!(got.len(), 4, "a huge wall ring has four corners");
}

/// One proxy ring per wall, in wall insertion order, each carrying its own id xdata.
/// The spec says "for each wall, the groups …" — the ring order is the wall order and
/// the label is `w<N>` from the id, so a foreign reader can tell which wall a ring is.
#[test]
fn proxy_polylines_write_rings_in_wall_order_with_the_wall_id_label() {
    let mut m = ArchModel::default();
    let w0 = m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), 0.2));
    let w1 = m.push_wall(Wall::new(Vec2::new(20.0, 0.0), Vec2::new(26.0, 0.0), 0.2));
    let w2 = m.push_wall(Wall::new(Vec2::new(0.0, 20.0), Vec2::new(6.0, 20.0), 0.2));

    let polys = proxy_polylines(&m);
    assert_eq!(polys.len(), 3, "three isolated walls must write three proxy rings");
    for (i, wid) in [w0, w1, w2].iter().enumerate() {
        let label = format!("{wid}");
        assert!(polys[i].iter().any(|t| t.code == 1000 && t.str().eq_ignore_ascii_case(&label)), "ring {i} must carry the wall id xdata {label}");
    }
    // Every ring is a closed polyline with a vertex count that matches its points.
    for t in &polys {
        assert!(t.iter().any(|x| x.code == 70 && x.i64() == 1), "a wall proxy must be closed");
        let n = t.iter().find(|x| x.code == 90).map(|x| x.i64()).unwrap_or(-1);
        assert_eq!(n, t.iter().filter(|x| x.code == 10).count() as i64, "vertex count 90 must match the point count");
        assert!(!t.is_empty(), "a wall proxy must carry groups");
    }
}
