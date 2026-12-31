//! Numbered notes on the camera images of sheets, with their list (phase 45): `view.note` with `sheet`, and `sheet.picture`.
//!
//! The notes are the sheet view's ([`SheetView::notes`]); a number is a note's place in that list. What stands on the
//! layout, a number for each note and one text with all of them, is drawn from it after every command. What a person does to
//! these with the mouse goes the other way: a moved number moves its note, a deleted one takes its note along.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};

use cadcraft_arch3d::Scene3d;
use cadcraft_arch3d::incremental::ObjectKind;
use cadcraft_arch3d::lens::LensView;
use cadcraft_arch3d::pick::Bvh;
use cadcraft_arch3d::picture::Picture;
use cadcraft_arch3d::view_filter::ViewFilter;
use cadcraft_color::{Color, Rgb};
use cadcraft_doc::arch::sheet::{
    LINK_PICTURE_LIST, LINK_PICTURE_NOTE, LINK_SHEET_IMAGE, LINK_VIEW_TITLE, MAX_LINKED, MAX_VIEW_NOTES, SheetSource, SheetView, link_tags,
    picture_note_link, read_link,
};
use cadcraft_doc::arch::{ArchKind, ArchModel, Camera3d, Corner, LensProjection, NoteAttach, NoteKind, ViewNote, note_label, validate_note};
use cadcraft_doc::{
    Attrib, Block, Circle, Common, Drawing, Entity, EntityKind, HAlign, Handle, Image, Insert, LwPolyline, MText, Space, Text, VAlign,
};
use cadcraft_geom::{Bounds2, PolyVertex, Vec2, Vec3};

use crate::cmd::{CommandSpec, bad};
use crate::error::{EngineError, Result};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{Session, cmd::arch::look::effective_look};

/// The block of a number: a disc of radius [`DISC`] around the origin with a number 1 high in it.
const BLOCK: &str = "CADCRAFT_PICTURE_NOTE";
/// How far beside a picture the subject of a lost note is still remembered, in pictures.
const FARTHEST: f64 = 100.0;
/// The attribute with the number.
const TAG: &str = "NUMBER";
/// Radius of the disc for a number 1 high.
const DISC: f64 = 1.2;
/// Height of a number on the paper, mm.
const NUMBER_MM: f64 = 3.0;
/// Text height, width of the list and its distance from the image, mm.
const LIST_MM: f64 = 3.0;
const LIST_WIDTH_MM: f64 = 60.0;
const LIST_GAP_MM: f64 = 5.0;
/// Below an image there is its title first, mm.
const BELOW_MM: f64 = 14.0;
/// What the list says of a note whose object is gone.
const GONE: &str = "(no longer in the picture)";
/// Where a number counts as moved, as a part of the image.
const MOVED: f64 = 1e-7;
const LAYER: &str = "A-ANNO-NOTE";

/// Command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("sheet.picture", "Remake Picture", run_picture)
            .menu(&["Architecture", "Views and Sheets", "Remake Picture"])
            .interactive(|s| Ok(Box::new(PictureM::new(s)))),
    ]
}

fn present<'a>(p: &'a Value, key: &str) -> Option<&'a Value> {
    p.get(key).filter(|v| !v.is_null())
}

fn pictures(views: &[SheetView]) -> impl Iterator<Item = &SheetView> {
    views.iter().filter(|v| matches!(v.source, SheetSource::Camera { .. }))
}

/// The sheet's name as it is written, and the picture meant by `sheet` and `picture`.
fn find<'d>(d: &'d Drawing, cmd: &str, p: &Value) -> Result<(&'d str, &'d SheetView)> {
    let asked = present(p, "sheet").and_then(Value::as_str).ok_or_else(|| bad(cmd, "`sheet` (the sheet's name) is required"))?;
    let sheet = d.arch.sheet(asked.trim()).ok_or_else(|| bad(cmd, format!("no sheet `{asked}`")))?;
    let all: Vec<&SheetView> = pictures(&sheet.views).collect();
    let numbers = || all.iter().map(|v| v.number.to_string()).collect::<Vec<_>>().join(", ");
    let view = match (present(p, "picture"), all.as_slice()) {
        (_, []) => return Err(bad(cmd, format!("sheet `{}` has no picture", sheet.name))),
        (None, [one]) => one,
        (None, _) => return Err(bad(cmd, format!("sheet `{}` has several pictures: give `picture`, one of {}", sheet.name, numbers()))),
        (Some(n), _) => {
            let n = n.as_u64().ok_or_else(|| bad(cmd, "`picture` must be the number of a view on the sheet"))?;
            let found = all.iter().find(|v| u64::from(v.number) == n);
            found.ok_or_else(|| bad(cmd, format!("view {n} of sheet `{}` is not a picture; its pictures: {}", sheet.name, numbers())))?
        }
    };
    Ok((&sheet.name, view))
}

/// How an image lies on the layout.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    corner: Vec2,
    across: Vec2,
    up: Vec2,
}

impl Frame {
    fn of(i: &Image) -> Frame {
        Frame { corner: Vec2::new(i.insert.x, i.insert.y), across: Vec2::new(i.u.x, i.u.y) * i.size.x, up: Vec2::new(i.v.x, i.v.y) * i.size.y }
    }

    fn at(&self, p: [f64; 2]) -> Vec2 {
        self.corner + self.across * p[0] + self.up * p[1]
    }

    /// The place of a point, `None` for an image without an area.
    fn place(&self, p: Vec2) -> Option<[f64; 2]> {
        let (a, b, q) = (self.across, self.up, p - self.corner);
        let area = a.x * b.y - a.y * b.x;
        let at = [(q.x * b.y - q.y * b.x) / area, (a.x * q.y - a.y * q.x) / area];
        at.iter().all(|x| x.is_finite()).then_some(at)
    }

    fn bounds(&self) -> Bounds2 {
        let mut b = Bounds2::EMPTY;
        for p in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]] {
            b.add(self.at(p));
        }
        b
    }
}

/// What stands on the layout for one picture.
#[derive(Default)]
struct Drawn {
    image: Option<(Handle, Frame)>,
    numbers: BTreeMap<u32, (Handle, Vec2)>,
    list: Option<Handle>,
}

fn drawn(d: &Drawing, sheet: &str, view: u32) -> Drawn {
    let mut out = Drawn::default();
    let Some(layout) = d.layout(sheet) else { return out };
    for e in layout.entities.iter() {
        let Some((role, key, n)) = read_link(&e.common.xdata) else { continue };
        if !key.eq_ignore_ascii_case(sheet) {
            continue;
        }
        match (role.as_str(), &e.kind) {
            // Of two with the same link the later one is a copy made by hand: a picture of a number, and no note.
            (LINK_SHEET_IMAGE, EntityKind::Image(i)) if n == view => out.image = out.image.or(Some((e.handle, Frame::of(i)))),
            (LINK_PICTURE_LIST, EntityKind::MText(_)) if n == view => out.list = out.list.or(Some(e.handle)),
            (LINK_PICTURE_NOTE, EntityKind::Insert(i)) if n >> 16 == view => {
                out.numbers.entry(n & MAX_LINKED).or_insert((e.handle, Vec2::new(i.insert.x, i.insert.y)));
            }
            _ => {}
        }
    }
    out
}

fn has_object(m: &ArchModel, a: &NoteAttach) -> bool {
    match a.kind {
        ArchKind::Wall => m.wall(a.object).is_some(),
        ArchKind::Opening => m.opening(a.object).is_some(),
        ArchKind::Room => m.room(a.object).is_some(),
        ArchKind::Cabinet => m.cabinets.iter().any(|c| c.id == a.object),
        ArchKind::Fixture => m.fixtures.iter().any(|f| f.id == a.object),
        _ => false,
    }
}

fn object_kind(k: ArchKind) -> Option<ObjectKind> {
    Some(match k {
        ArchKind::Wall => ObjectKind::Wall,
        ArchKind::Opening => ObjectKind::Opening,
        ArchKind::Room => ObjectKind::Room,
        ArchKind::Cabinet => ObjectKind::Cabinet,
        ArchKind::Fixture => ObjectKind::Fixture,
        _ => return None,
    })
}

fn arch_kind(k: ObjectKind) -> Option<ArchKind> {
    [ArchKind::Wall, ArchKind::Opening, ArchKind::Room, ArchKind::Cabinet, ArchKind::Fixture].into_iter().find(|a| object_kind(*a) == Some(k))
}

/// The camera of a picture, and the model as it sees it.
struct Taken {
    picture: Picture,
    filter: ViewFilter,
}

impl Taken {
    fn new(m: &ArchModel, c: &Camera3d, pixels: [u32; 2]) -> Result<Taken> {
        let camera = super::sheet_camera::camera_from_saved(c)?;
        let look = effective_look(m, Some(c));
        let lens = LensView {
            panini: look.lens.projection == LensProjection::Panini,
            compression: look.lens.compression,
            shift: look.lens.shift,
            ..LensView::default()
        };
        let mut filter = ViewFilter::from_look(&look, m, &camera);
        if let Some((level, lower)) = crate::cmd::arch::render::overview_of(c, m) {
            filter = filter.with_overview(m, level, lower);
        }
        Ok(Taken { picture: Picture::new(camera, lens, pixels), filter })
    }

    fn scene(&self, m: &ArchModel) -> Scene3d {
        self.filter.apply(&Scene3d::build(m))
    }

    fn hit(&self, (scene, tree): &(Scene3d, Bvh), origin: Vec3, dir: Vec3) -> Option<cadcraft_arch3d::pick::PickHit> {
        scene.pick_filtered(tree, origin, dir, &|h| self.filter.accepts(h.point))
    }
}

fn camera_of<'a>(m: &'a ArchModel, v: &'a SheetView) -> Option<&'a Camera3d> {
    v.taken.as_deref().or_else(|| m.camera_by_name(v.source.name().trim()))
}

fn taken_of(m: &ArchModel, cmd: &str, v: &SheetView) -> Result<Taken> {
    let SheetSource::Camera { name, pixels, .. } = &v.source else { return Err(bad(cmd, "the view is not a picture")) };
    let c = camera_of(m, v).ok_or_else(|| bad(cmd, format!("the picture's camera `{name}` is gone")))?;
    Taken::new(m, c, *pixels)
}

/// A corner of a note's object in a picture.
fn corner_in(t: &Taken, scene: &Scene3d, a: &NoteAttach) -> Option<[f64; 2]> {
    t.picture.corner(scene, object_kind(a.kind)?, a.object, a.corner)
}

fn inside(at: [f64; 2]) -> [f64; 2] {
    at.map(|x| x.clamp(0.0, 1.0))
}

// ---------- view.note and view.note.delete on a picture ----------

fn place_of(cmd: &str, key: &str, v: &Value) -> Result<[f64; 2]> {
    let a: Vec<f64> = v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    match (a.as_slice(), v.as_array().map(Vec::len)) {
        ([x, y], Some(2)) if x.is_finite() && y.is_finite() => Ok([*x, *y]),
        _ => Err(bad(cmd, format!("`{key}` must be two numbers, parts of the picture's width and height"))),
    }
}

/// `view.note` with `sheet`.
pub(super) fn run_note(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "view.note";
    for (key, why) in [("view", "give `view` or `sheet`, not both"), ("kind", "`kind` belongs to `view`: notes on a picture are numbered")] {
        if present(p, key).is_some() {
            return Err(bad(CMD, why));
        }
    }
    let d = s.doc()?;
    let (sheet, view) = find(d, CMD, p)?;
    let (sheet, number) = (sheet.to_string(), view.number);
    if drawn(d, &sheet, number).image.is_none() {
        return Err(bad(CMD, format!("picture {number} is no longer on sheet `{sheet}`: make it again with `sheet.picture`")));
    }
    let text = present(p, "text").and_then(Value::as_str).map(str::trim).ok_or_else(|| bad(CMD, "`text` is required"))?;
    let offset = present(p, "offset").map(|v| place_of(CMD, "offset", v)).transpose()?;
    let (at, attach) = match (present(p, "at"), present(p, "attach")) {
        (Some(_), Some(_)) => return Err(bad(CMD, "give `at` or `attach`, not both")),
        (None, None) => return Err(bad(CMD, "`at` ([0..1, 0..1]) or `attach` ({object, corner}) is required")),
        (Some(_), None) if offset.is_some() => return Err(bad(CMD, "`offset` goes with `attach`")),
        (Some(at), None) => (place_of(CMD, "at", at)?, None),
        (None, Some(a)) => {
            let a = super::view_notes::attach_of(CMD, "attach", a)?;
            let t = taken_of(&d.arch, CMD, view)?;
            let c = corner_in(&t, &t.scene(&d.arch), &a)
                .ok_or_else(|| bad(CMD, format!("`attach`: {} is not in picture {number} of sheet `{sheet}`", a.kind.label(a.object))))?;
            let o = offset.unwrap_or_default();
            ([c[0] + o[0], c[1] + o[1]], Some(a))
        }
    };
    if !at.iter().all(|x| (0.0..=1.0).contains(x)) {
        return Err(bad(CMD, "the place is outside the picture: it runs from 0 to 1 from the lower left corner"));
    }
    if view.notes.len() >= MAX_VIEW_NOTES || view.next_note_id > MAX_LINKED || number > MAX_LINKED {
        return Err(bad(CMD, format!("a picture holds at most {MAX_VIEW_NOTES} notes")));
    }
    let note = ViewNote {
        id: view.next_note_id,
        kind: NoteKind::Marker,
        text: text.to_string(),
        at,
        attach,
        offset: offset.unwrap_or_default(),
        height: match present(p, "height") {
            None => NUMBER_MM,
            Some(h) => h.as_f64().ok_or_else(|| bad(CMD, "`height` must be in (0, 10], in mm on the paper"))?,
        },
        layer: match present(p, "layer") {
            None => LAYER.to_string(),
            Some(l) => super::view_notes::layer_of(CMD, l)?,
        },
        ..ViewNote::default()
    };
    validate_note(&note).map_err(|e| bad(CMD, e))?;
    let d = s.doc_mut()?;
    d.ensure_layer(&note.layer);
    let place = {
        let v = view_mut(d, &sheet, number).ok_or_else(|| bad(CMD, "the picture vanished"))?;
        v.notes.push(note.clone());
        v.next_note_id = note.id + 1;
        v.notes.len()
    };
    draw(d, &sheet, number)?;
    Ok(json!({ "sheet": sheet, "picture": number, "note": note_label(note.id), "number": place, "at": at }))
}

/// `view.note.delete` with `sheet`.
pub(super) fn run_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "view.note.delete";
    if present(p, "view").is_some() {
        return Err(bad(CMD, "give `view` or `sheet`, not both"));
    }
    let (sheet, view) = find(s.doc()?, CMD, p)?;
    let (sheet, number) = (sheet.to_string(), view.number);
    let label = present(p, "id").and_then(Value::as_str).ok_or_else(|| bad(CMD, "`id` (such as \"n0\") is required"))?;
    let id = view.notes.iter().find(|n| note_label(n.id) == label).map(|n| n.id);
    let id = id.ok_or_else(|| bad(CMD, format!("no note `{label}` on picture {number} of sheet `{sheet}`")))?;
    let d = s.doc_mut()?;
    if let Some(v) = view_mut(d, &sheet, number) {
        v.notes.retain(|n| n.id != id);
    }
    draw(d, &sheet, number)?;
    Ok(json!({ "deleted": label }))
}

fn view_mut<'a>(d: &'a mut Drawing, sheet: &str, number: u32) -> Option<&'a mut SheetView> {
    d.arch.sheet_mut(sheet)?.views.iter_mut().find(|v| v.number == number)
}

// ---------- drawing the numbers and the list ----------

fn text_of(value: String, at: Vec3, height: f64) -> Text {
    Text {
        insert: at,
        align_pt: Some(at),
        height,
        value,
        rotation: 0.0,
        width_factor: 1.0,
        oblique: 0.0,
        backwards: false,
        upside_down: false,
        style: "Standard".into(),
        halign: HAlign::Center,
        valign: VAlign::Middle,
    }
}

fn number_attrib(value: String, at: Vec3, height: f64) -> Attrib {
    Attrib {
        tag: TAG.into(),
        text: text_of(value, at, height),
        invisible: false,
        constant: false,
        prompt: "Number".into(),
        props: Default::default(),
        multiline: None,
        modes: Default::default(),
    }
}

fn ensure_block(d: &mut Drawing) {
    if d.block(BLOCK).is_some() {
        return;
    }
    let mut block = Block::new(BLOCK);
    let by_block = Common { layer: "0".into(), color: Color::ByBlock, ..Common::default() };
    // A line as wide as the disc's radius, halfway out all around: a disc of paper that the number can be read on.
    let paper = Common { color: Color::True(Rgb(254, 254, 254)), ..by_block.clone() };
    let turn = |x: f64| PolyVertex { p: Vec2::new(x, 0.0), bulge: 1.0, start_width: DISC, end_width: DISC };
    let disc = LwPolyline { vertices: vec![turn(DISC / 2.0), turn(-DISC / 2.0)], closed: true, const_width: DISC, elevation: 0.0, plinegen: false };
    let ring = Circle { center: Vec3::ZERO, radius: DISC };
    let number = number_attrib("1".into(), Vec3::ZERO, 1.0);
    for (common, kind) in
        [(paper, EntityKind::LwPolyline(disc)), (by_block.clone(), EntityKind::Circle(ring)), (by_block, EntityKind::AttDef(number))]
    {
        block.entities.push(Entity { handle: d.new_handle(), common, kind });
    }
    d.blocks.insert(BLOCK.to_string(), Arc::new(block));
}

/// The list's contents: a paragraph for each note, its number first.
fn list_text(notes: &[ViewNote]) -> String {
    let plain = |t: &str| t.replace('\\', "\\\\").replace('{', "\\{").replace('}', "\\}");
    let line = |(i, n): (usize, &ViewNote)| {
        let mark = if n.detached { format!(" {GONE}") } else { String::new() };
        format!("{}  {}{mark}", i + 1, plain(&n.text))
    };
    notes.iter().enumerate().map(line).collect::<Vec<_>>().join("\\P")
}

/// Where a new list goes: beside the image, or under it where there is no room. Its upper left corner.
fn list_place(d: &Drawing, sheet: &str, view: u32, frame: &Frame, unit: f64) -> Vec2 {
    let b = frame.bounds();
    let beside = Vec2::new(b.max.x + LIST_GAP_MM / unit, b.max.y);
    let below = Vec2::new(b.min.x, b.min.y - BELOW_MM / unit);
    let Some(sh) = d.arch.sheet(sheet) else { return beside };
    let right = super::sheets::drawing_right_mm(sh).map_or(f64::INFINITY, |r| r / unit);
    let end = beside.x + LIST_WIDTH_MM / unit;
    let taken = sh.views.iter().filter(|v| v.number != view).any(|v| {
        let (x, y, w, h) = (v.at[0] / unit, v.at[1] / unit, v.size[0] / unit, v.size[1] / unit);
        x - w / 2.0 < end && x + w / 2.0 > beside.x && y - h / 2.0 < b.max.y && y + h / 2.0 > b.min.y
    });
    if end > right || taken { below } else { beside }
}

/// Where the list goes when its picture was moved or made larger: along, unless somebody had put it elsewhere, and unless it was moved
/// by the same command.
fn list_follows(
    (before, was, old): (&Drawing, &Frame, Option<Handle>),
    (d, frame, list): (&Drawing, &Frame, Option<Handle>),
    (sheet, view): (&str, u32),
    unit: f64,
) -> Option<(Handle, Vec2)> {
    let at = |d: &Drawing, h: Handle| {
        d.layout(sheet)?.entities.iter().find(|e| e.handle == h).and_then(|e| match &e.kind {
            EntityKind::MText(m) => Some(Vec2::new(m.insert.x, m.insert.y)),
            _ => None,
        })
    };
    let (h, then) = (list?, at(before, old?)?);
    let near = |a: Vec2, b: Vec2| a.dist(b) * unit < 0.01;
    (near(then, list_place(before, sheet, view, was, unit)) && at(d, h).is_some_and(|now| near(now, then)))
        .then(|| (h, list_place(d, sheet, view, frame, unit)))
}

/// Bring the numbers and the list of a picture in line with its notes. Without the image there are none.
fn draw(d: &mut Drawing, sheet: &str, view: u32) -> Result<()> {
    let notes = view_mut(d, sheet, view).map(|v| v.notes.clone()).unwrap_or_default();
    let now = drawn(d, sheet, view);
    let frame = now.image.map(|(_, f)| f);
    let notes = if frame.is_some() { notes } else { Vec::new() };
    let unit = super::sheets::paper_unit(d);
    let gone: Vec<Handle> = now.numbers.iter().filter(|(id, _)| !notes.iter().any(|n| n.id == **id)).map(|(_, (h, _))| *h).collect();
    for h in gone {
        d.remove_entity(h);
    }
    let Some(frame) = frame.filter(|_| !notes.is_empty()) else {
        if let Some(h) = now.list {
            d.remove_entity(h);
        }
        return Ok(());
    };
    let space = Space::Paper(d.layout(sheet).map(|l| l.name.clone()).unwrap_or_else(|| sheet.to_string()));
    ensure_block(d);
    for (i, n) in notes.iter().enumerate() {
        let at = frame.at(n.at);
        let at = Vec3::new(at.x, at.y, 0.0);
        let h = n.height / unit;
        let insert = Insert {
            block: BLOCK.into(),
            insert: at,
            scale: Vec3::new(h, h, h),
            attribs: vec![number_attrib((i + 1).to_string(), at, h)],
            ..Insert::default()
        };
        let color = if n.detached { Color::Index(1) } else { Color::ByLayer };
        put(d, &space, now.numbers.get(&n.id).map(|x| x.0), &n.layer, color, (LINK_PICTURE_NOTE, sheet, picture_note_link(view, n.id)), |old| {
            let same = matches!(old, Some(EntityKind::Insert(o)) if o.insert == at && o.scale == insert.scale
                && o.attribs.first().map(|a| &a.text.value) == insert.attribs.first().map(|a| &a.text.value));
            (!same).then(|| EntityKind::Insert(insert.clone()))
        })?;
    }
    let contents = list_text(&notes);
    let corner = list_place(d, sheet, view, &frame, unit);
    put(d, &space, now.list, LAYER, Color::ByLayer, (LINK_PICTURE_LIST, sheet, view), |old| match old {
        // The list stays where it is, as large as it is: both can be changed by hand.
        Some(EntityKind::MText(o)) => (o.contents != contents).then(|| EntityKind::MText(MText { contents: contents.clone(), ..o.clone() })),
        _ => Some(EntityKind::MText(MText {
            insert: Vec3::new(corner.x, corner.y, 0.0),
            height: LIST_MM / unit,
            width: LIST_WIDTH_MM / unit,
            attach: 1,
            rotation: 0.0,
            style: "Standard".into(),
            contents: contents.clone(),
            line_spacing: 1.0,
            line_spacing_exact: false,
            columns: None,
            background: None,
        })),
    })
}

/// Change the entity `h`, or add one, when `kind` gives something new or its layer or color differ.
fn put(
    d: &mut Drawing,
    space: &Space,
    h: Option<Handle>,
    layer: &str,
    color: Color,
    link: (&str, &str, u32),
    kind: impl Fn(Option<&EntityKind>) -> Option<EntityKind>,
) -> Result<()> {
    d.ensure_layer(layer);
    let old = h.and_then(|h| d.space(space).and_then(|es| es.iter().find(|e| e.handle == h)).map(|e| (h, Entity::clone(e))));
    match old {
        Some((h, e)) => {
            let new = kind(Some(&e.kind));
            // Only a number is colored by us; a list keeps what it was given.
            let recolor = link.0 == LINK_PICTURE_NOTE && e.common.color != color;
            if new.is_some() || recolor {
                d.modify_entity(h, |e| {
                    if let Some(k) = new {
                        e.kind = k;
                    }
                    if recolor {
                        e.common.color = color;
                    }
                })?;
            }
        }
        None => {
            if let Some(k) = kind(None) {
                let common = Common { layer: layer.to_string(), color, xdata: link_tags(link.0, link.1, link.2), ..Common::default() };
                d.add(space, common, k)?;
            }
        }
    }
    Ok(())
}

// ---------- after every command ----------

/// Take over what was done to numbers by hand, mark the notes whose object is gone, and draw what changed.
pub(crate) fn refresh(s: &mut Session, before: Option<&Arc<Drawing>>) {
    if let Some(before) = before {
        keep_cameras(s, before);
    }
    let Ok(d) = s.doc() else { return };
    let mut changed: Vec<(String, u32, Option<Vec<ViewNote>>)> = Vec::new();
    let mut lists: Vec<(Handle, Vec2)> = Vec::new();
    let unit = super::sheets::paper_unit(d);
    for sheet in &d.arch.sheets {
        for v in pictures(&sheet.views).filter(|v| !v.notes.is_empty()) {
            let now = drawn(d, &sheet.name, v.number);
            let known = before.map(|b| drawn(b, &sheet.name, v.number)).unwrap_or_default();
            let frame = now.image.map(|(_, f)| f);
            let still = frame.is_some() && frame == known.image.map(|(_, f)| f);
            if let (Some(f), Some((_, was)), Some(b)) = (frame, known.image, before)
                && f != was
                && let Some(moved) = list_follows((b, &was, known.list), (d, &f, now.list), (&sheet.name, v.number), unit)
            {
                lists.push(moved);
            }
            let mut notes = v.notes.clone();
            if frame.is_some() {
                notes.retain(|n| now.numbers.contains_key(&n.id) || !known.numbers.contains_key(&n.id));
            }
            for n in &mut notes {
                if let Some(a) = &n.attach {
                    n.detached |= !has_object(&d.arch, a);
                }
                let (Some(f), true, Some((_, at))) = (frame, still, now.numbers.get(&n.id)) else { continue };
                let moved = known.numbers.get(&n.id).is_some_and(|(_, old)| old != at);
                let Some(place) = f.place(*at).filter(|_| moved) else { continue };
                let place = inside(place);
                let step = [place[0] - n.at[0], place[1] - n.at[1]];
                if step.iter().any(|x| x.abs() > MOVED) {
                    if n.attach.is_some() {
                        n.offset = [n.offset[0] + step[0], n.offset[1] + step[1]];
                    }
                    n.at = place;
                    // Put on its subject by hand, a free note is lost no more.
                    if n.attach.is_none() {
                        (n.detached, n.offset) = (false, [0.0; 2]);
                    }
                }
            }
            let differs = notes != v.notes;
            if differs || !agrees(d, &sheet.name, v, &now) {
                changed.push((sheet.name.clone(), v.number, differs.then_some(notes)));
            }
        }
    }
    if changed.is_empty() && lists.is_empty() {
        return;
    }
    let Ok(d) = s.doc_mut() else { return };
    for (h, at) in lists {
        let _ = d.modify_entity(h, |e| {
            if let EntityKind::MText(m) = &mut e.kind {
                m.insert = Vec3::new(at.x, at.y, 0.0);
            }
        });
    }
    for (sheet, number, notes) in changed {
        if let (Some(notes), Some(v)) = (notes, view_mut(d, &sheet, number)) {
            v.notes = notes;
        }
        let _ = draw(d, &sheet, number);
    }
}

/// A picture whose camera was changed or deleted remembers the one it was taken with. As long as the saved camera is that
/// one nothing is written, so a drawing whose cameras stay as they are is saved as it always was.
fn keep_cameras(s: &mut Session, before: &Drawing) {
    let Ok(d) = s.doc() else { return };
    // With a level that comes or goes the cameras are renumbered and moved together with the house.
    if d.arch.cameras == before.arch.cameras || d.arch.levels.len() != before.arch.levels.len() {
        return;
    }
    let mut old: Vec<(String, u32, Camera3d)> = Vec::new();
    for sheet in &d.arch.sheets {
        let Some(was) = before.arch.sheet(&sheet.name) else { continue };
        for v in pictures(&sheet.views).filter(|v| v.taken.is_none()) {
            let name = v.source.name();
            let name = name.trim();
            // A picture made again by this very command is of the camera as it is now.
            let same = was.views.iter().any(|w| w.number == v.number && w.source == v.source && w.taken.is_none())
                && drawn(before, &sheet.name, v.number).image.map(|(h, _)| h) == drawn(d, &sheet.name, v.number).image.map(|(h, _)| h);
            let Some(camera) = before.arch.camera_by_name(name).filter(|_| same) else { continue };
            if d.arch.camera_by_name(name) != Some(camera) {
                old.push((sheet.name.clone(), v.number, camera.clone()));
            }
        }
    }
    if old.is_empty() {
        return;
    }
    let Ok(d) = s.doc_mut() else { return };
    for (sheet, number, camera) in old {
        if let Some(v) = view_mut(d, &sheet, number) {
            v.taken = Some(Box::new(camera));
        }
    }
}

/// Whether the layout already shows the notes of `v` as they are.
fn agrees(d: &Drawing, sheet: &str, v: &SheetView, now: &Drawn) -> bool {
    let Some((_, frame)) = now.image else { return now.numbers.is_empty() && now.list.is_none() };
    let entity = |h: Handle| d.layout(sheet).and_then(|l| l.entities.iter().find(|e| e.handle == h));
    let list = now.list.and_then(entity).is_some_and(|e| matches!(&e.kind, EntityKind::MText(m) if m.contents == list_text(&v.notes)));
    list && now.numbers.len() == v.notes.len()
        && v.notes.iter().enumerate().all(|(i, n)| {
            now.numbers
                .get(&n.id)
                .and_then(|(h, at)| entity(*h).filter(|_| *at == frame.at(n.at)))
                .is_some_and(|e| matches!(&e.kind, EntityKind::Insert(x) if x.attribs.first().is_some_and(|a| a.text.value == (i + 1).to_string())))
        })
}

/// A copied layout of a sheet is a sheet of its own, with its own numbers, list and pictures. `to` is the new layout. False when an image of
/// it is too much for the drawing to be saved with.
pub(crate) fn copy_sheet(d: &mut Drawing, from: &str, to: &str) -> bool {
    use cadcraft_doc::arch::sheet::MAX_SHEETS;
    let Some(mut sheet) = d.arch.sheet(from).cloned() else { return true };
    if d.arch.sheets.len() >= MAX_SHEETS || d.arch.sheet(to).is_some() {
        return true;
    }
    let mut saved = true;
    let old = std::mem::replace(&mut sheet.name, to.to_string());
    sheet.number = super::sheets::next_tool_number(d);
    let Some(layout) = d.layout(to) else { return true };
    let linked: Vec<(Handle, String, u32, Option<String>)> = layout
        .entities
        .iter()
        .filter_map(|e| {
            let (role, key, n) = read_link(&e.common.xdata).filter(|(_, k, _)| k.eq_ignore_ascii_case(&old))?;
            let path = match &e.kind {
                EntityKind::Image(i) if role == LINK_SHEET_IMAGE => Some(i.path.clone()),
                _ => None,
            };
            let _ = key;
            Some((e.handle, role, n, path))
        })
        .collect();
    for (h, role, n, path) in linked {
        let _ = d.modify_entity(h, |e| cadcraft_doc::arch::set_link(&mut e.common.xdata, &role, to, n));
        // An image of its own: made again on one sheet it does not change on the other.
        let own = path.map(|p| (super::sheet_camera::own_image_name(d, to, n), p));
        if let Some((new, old)) = &own {
            if let Some(r) = d.rasters.get(old).cloned() {
                d.rasters.insert(new, r);
            }
            if let Some(data) = d.arch.sheet_images.get(old).cloned() {
                let mut used = d.arch.sheet_images.keys().cloned().collect::<Vec<_>>();
                used.push(new.clone());
                let used = used.into_iter().collect();
                saved &= d.arch.store_sheet_image(new, data, &used);
            }
        }
        let Some((new, _)) = own else { continue };
        let _ = d.modify_entity(h, |e| {
            if let EntityKind::Image(i) = &mut e.kind {
                i.path = new.clone();
                i.name = new;
            }
        });
    }
    d.arch.sheets.push(sheet);
    saved
}

// ---------- sheet.picture ----------

fn run_picture(s: &mut Session, p: &Value) -> Result<Value> {
    super::sheets::guarded(s, |s| remake(s, p))
}

/// Take a picture again, as large as asked, with the camera as it is now; its notes stay on what they are about.
fn remake(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "sheet.picture";
    let d = s.doc()?;
    let (sheet, old) = find(d, CMD, p)?;
    let (sheet, old) = (sheet.to_string(), old.clone());
    let SheetSource::Camera { name, width, pixels } = &old.source else { return Err(bad(CMD, "the view is not a picture")) };
    let camera = d.arch.camera_by_name(name.trim()).cloned().ok_or_else(|| bad(CMD, format!("no camera named `{name}`")))?;
    let now = drawn(d, &sheet, old.number);
    let unit = super::sheets::paper_unit(d);
    let bounds = now.image.map(|(_, f)| f.bounds());
    let width = match present(p, "width") {
        None => bounds.map_or(*width, |b| b.width() * unit),
        Some(v) => v.as_f64().filter(|w| w.is_finite() && *w > 0.0 && *w <= 2000.0).ok_or_else(|| bad(CMD, "`width` must be in (0, 2000] mm"))?,
    };
    let pixels = match present(p, "pixels") {
        None => *pixels,
        Some(v) => {
            let side = |i: usize| v.as_array().filter(|a| a.len() == 2)?.get(i)?.as_u64().filter(|n| (16..=4096).contains(n))?.try_into().ok();
            side(0).zip(side(1)).map(|(w, h)| [w, h]).ok_or_else(|| bad(CMD, "`pixels` must be [width, height], each 16 to 4096"))?
        }
    };
    let height = width * f64::from(pixels[1]) / f64::from(pixels[0]);
    // The upper left corner stays.
    let (left, top) = bounds.map_or((old.at[0] - old.size[0] / 2.0, old.at[1] + old.size[1] / 2.0), |b| (b.min.x * unit, b.max.y * unit));
    let at = [left + width / 2.0, top - height / 2.0];
    let paper = d.arch.sheet(&sheet).and_then(super::sheets::paper_mm);
    if let Some((w, h)) = paper.filter(|(w, _)| left + width > *w + 1e-6 || top - height < -1e-6) {
        return Err(bad(CMD, format!("a picture {width:.0} by {height:.0} mm does not fit there: the paper is {w:.0} by {h:.0} mm")));
    }
    let notes = if old.notes.is_empty() { Vec::new() } else { follow(&d.arch, &old, &camera, pixels)? };
    let mut view = old.clone();
    view.source = SheetSource::Camera { name: name.clone(), width, pixels };
    (view.at, view.size, view.notes, view.taken) = (at, [width, height], notes, None);
    super::sheet_camera::place_camera_image(s, &sheet, &sheet, &view)?;
    let d = s.doc_mut()?;
    if let Some((h, _)) = now.image {
        // The new image takes the place of the old one in the drawing order: the numbers stay on top of it.
        let link = |e: &&Arc<Entity>| read_link(&e.common.xdata).is_some_and(|(r, k, n)| r == LINK_SHEET_IMAGE && k == sheet && n == view.number);
        let new = d.layout(&sheet).and_then(|l| l.entities.iter().find(|e| e.handle != h && link(e))).map(|e| (e.handle, e.kind.clone()));
        if let Some((new, kind)) = new {
            d.remove_entity(new);
            d.modify_entity(h, |e| e.kind = kind)?;
        }
    }
    let title = |e: &Entity| read_link(&e.common.xdata).is_some_and(|(r, k, n)| r == LINK_VIEW_TITLE && k == sheet && n == view.number);
    let titles: Vec<Handle> = d.layout(&sheet).map(|l| l.entities.iter().filter(|e| title(e)).map(|e| e.handle).collect()).unwrap_or_default();
    let step = (at[1] - height / 2.0) / unit - bounds.map_or((old.at[1] - old.size[1] / 2.0) / unit, |b| b.min.y);
    for h in titles {
        d.modify_entity(h, |e| {
            if let EntityKind::Text(t) = &mut e.kind {
                t.insert.y += step;
            }
        })?;
    }
    if let Some(v) = view_mut(d, &sheet, old.number) {
        *v = view.clone();
    }
    draw(d, &sheet, old.number)?;
    let lost: Vec<String> = view.notes.iter().filter(|n| n.detached).map(|n| note_label(n.id)).collect();
    Ok(json!({ "sheet": sheet, "picture": view.number, "size": view.size, "pixels": pixels, "notes": view.notes.len(), "lost": lost }))
}

/// The notes of `old` on the picture `camera` takes now: attached ones at their objects, the others on the same subject.
fn follow(m: &ArchModel, old: &SheetView, camera: &Camera3d, pixels: [u32; 2]) -> Result<Vec<ViewNote>> {
    const CMD: &str = "sheet.picture";
    let new = Taken::new(m, camera, pixels)?;
    // The camera of a picture from an older drawing isn't known: it is taken to be where it was.
    let was = taken_of(m, CMD, old)?;
    let turned = was.picture.camera != new.picture.camera;
    let scene = old.notes.iter().any(|n| n.attach.is_some()).then(|| new.scene(m));
    // What a free note is about is what the old camera saw there, with what that one cut away.
    let free = old.notes.iter().any(|n| n.attach.is_none());
    let seen_then = (turned && free).then(|| {
        let scene = was.scene(m);
        let tree = Bvh::build(&scene);
        (scene, tree)
    });
    let ratio = |p: [u32; 2]| f64::from(p[0]) / f64::from(p[1]);
    let stretch = ratio(was.picture.pixels) / ratio(new.picture.pixels);
    let follow = |n: &ViewNote| {
        let mut n = n.clone();
        // A lost note keeps how far beside the picture its subject was, so that a wider one finds it again.
        let subject = [n.at[0] + n.offset[0], n.at[1] + n.offset[1]];
        let there = match (&n.attach, &scene) {
            (Some(a), Some(scene)) => {
                n.offset[0] *= stretch;
                corner_in(&new, scene, a).map(|c| [c[0] + n.offset[0], c[1] + n.offset[1]])
            }
            _ if n.detached && n.offset == [0.0, 0.0] => None,
            _ => was.picture.same_subject(subject, &new.picture, |o, d| seen_then.as_ref().and_then(|x| was.hit(x, o, d)).map(|h| h.distance)),
        };
        // An object that is not to be seen, or a subject beside the picture: the note keeps its place and says so.
        let seen = |at: &[f64; 2]| n.attach.is_some() || at.iter().all(|x| (-1e-6..=1.0 + 1e-6).contains(x));
        match there.filter(seen) {
            Some(at) => (n.at, n.detached) = (inside(at), false),
            None => n.detached = true,
        }
        if n.attach.is_none() {
            let beside = there.filter(|at| n.detached && at.iter().all(|x| x.is_finite() && x.abs() < FARTHEST));
            n.offset = beside.map_or([0.0; 2], |at| [at[0] - n.at[0], at[1] - n.at[1]]);
        }
        n
    };
    Ok(old.notes.iter().map(follow).collect())
}

// ---------- the tools ----------

/// What the tools say where there is nothing to click.
const NO_PICTURE: &str = "Open a sheet with a picture first";

/// The sheet on the screen, when it has a picture.
fn open_sheet(s: &Session) -> Option<String> {
    let d = s.try_doc()?;
    let sheet = match s.layout_space() {
        Space::Paper(l) => d.arch.sheet(&l),
        _ => None,
    };
    let sheet = sheet.filter(|x| pictures(&x.views).next().is_some());
    sheet.map(|x| x.name.clone())
}

fn sheet_or_say(sheet: &Option<String>) -> Result<&str> {
    sheet.as_deref().ok_or_else(|| EngineError::Other(format!("{NO_PICTURE}.")))
}

/// The picture under a point of the open sheet and the place in it.
fn picture_at(d: &Drawing, sheet: &str, p: Vec2) -> Option<(u32, [f64; 2])> {
    let views = &d.arch.sheet(sheet)?.views;
    pictures(views).find_map(|v| {
        let at = drawn(d, sheet, v.number).image?.1.place(p)?;
        at.iter().all(|x| (0.0..=1.0).contains(x)).then_some((v.number, at))
    })
}

/// Run a command as a part of the running tool, which makes the undo step itself.
pub(super) fn within(s: &mut Session, cmd: &str, p: &Value) -> Result<Value> {
    let before = s.state()?.doc.clone();
    let r = s.execute(cmd, p).map_err(super::sheets::retry)?;
    let st = s.state_mut()?;
    if st.undo.last().is_some_and(|u| Arc::ptr_eq(&u.doc, &before)) {
        st.undo.pop();
    }
    Ok(r)
}

/// Interactive `view.note` on a sheet: click a place, type the text, and so on until Enter.
pub(super) struct NoteM {
    sheet: Option<String>,
    /// Notes hang on the object that is clicked.
    object: bool,
    /// A clicked place that waits for its text.
    place: Option<(u32, [f64; 2])>,
}

impl NoteM {
    pub(super) fn new(s: &Session) -> NoteM {
        NoteM { sheet: open_sheet(s), object: false, place: None }
    }

    /// The object under a place, with the way from its middle to there.
    fn attach(&self, d: &Drawing, number: u32, at: [f64; 2]) -> Result<Value> {
        let none = || EngineError::Other("There is no wall, opening, room, cabinet or fixture. Click an object, or choose Place.".into());
        let view = d.arch.sheet(sheet_or_say(&self.sheet)?).and_then(|x| x.views.iter().find(|v| v.number == number)).ok_or_else(none)?;
        let t = taken_of(&d.arch, "view.note", view).map_err(super::sheets::retry)?;
        let scene = t.scene(&d.arch);
        let (origin, dir) = t.picture.ray(at).ok_or_else(none)?;
        let tree = Bvh::build(&scene);
        let seen = (scene, tree);
        let hit = t.hit(&seen, origin, dir).ok_or_else(none)?;
        let kind = arch_kind(hit.owner).ok_or_else(none)?;
        let a = NoteAttach { kind, object: hit.object, corner: Corner::Center, ..NoteAttach::default() };
        let c = corner_in(&t, &seen.0, &a).ok_or_else(none)?;
        Ok(json!({ "attach": {"object": kind.label(hit.object), "corner": "center"}, "offset": [at[0] - c[0], at[1] - c[1]] }))
    }
}

impl Interactive for NoteM {
    fn name(&self) -> &'static str {
        "view.note"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        if self.sheet.is_none() {
            return Prompt::new(NO_PICTURE, Accept::POINT);
        }
        match (self.place, self.object) {
            (Some(_), _) => Prompt::new("Enter the text of the note", Accept::TEXT),
            (None, false) => Prompt::new("Click the place of a note on the picture", Accept::POINT).kw(&["Object"]),
            (None, true) => Prompt::new("Click the object of a note on the picture", Accept::POINT).kw(&["Place"]),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match (i, self.place) {
            (Input::Cancel, _) => return Ok(Step::Cancel),
            (Input::Enter, None) => return Ok(Step::Done),
            (Input::Enter, Some(_)) => self.place = None,
            (Input::Point(p), None) => {
                let found = picture_at(s.doc()?, sheet_or_say(&self.sheet)?, p);
                self.place = Some(found.ok_or_else(|| EngineError::Other("Click on a picture of the sheet.".into()))?);
            }
            (Input::Keyword(k), None) => self.object = k.eq_ignore_ascii_case("object"),
            (Input::Text(t) | Input::Keyword(t), Some((number, at))) => {
                let mut p = if self.object { self.attach(s.doc()?, number, at)? } else { json!({ "at": at }) };
                if let Some(o) = p.as_object_mut() {
                    o.insert("sheet".into(), json!(self.sheet));
                    o.insert("picture".into(), json!(number));
                    o.insert("text".into(), json!(t));
                }
                within(s, "view.note", &p)?;
                self.place = None;
            }
            _ => {}
        }
        Ok(Step::Continue)
    }
}

/// Interactive `sheet.picture`: Enter takes the only picture, or the clicked one, again.
struct PictureM {
    sheet: Option<String>,
    picture: Option<u32>,
    width: Option<f64>,
    asks_width: bool,
}

impl PictureM {
    fn new(s: &Session) -> PictureM {
        let sheet = open_sheet(s);
        let record = sheet.as_ref().and_then(|x| s.try_doc()?.arch.sheet(x));
        let numbers: Vec<u32> = record.map(|x| pictures(&x.views).map(|v| v.number).collect()).unwrap_or_default();
        let picture = if let [one] = numbers.as_slice() { Some(*one) } else { None };
        PictureM { sheet, picture, width: None, asks_width: false }
    }
}

impl Interactive for PictureM {
    fn name(&self) -> &'static str {
        "sheet.picture"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        if self.sheet.is_none() {
            return Prompt::new(NO_PICTURE, Accept::POINT);
        }
        match (self.asks_width, self.picture) {
            (true, _) => Prompt::new("Enter the width of the picture on the paper, mm", Accept::TEXT),
            (_, None) => Prompt::new("Click a picture", Accept::POINT).kw(&["Width"]),
            (_, Some(_)) => Prompt::new("Press Enter to make the picture again", Accept::POINT).kw(&["Width"]),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter if self.asks_width => self.asks_width = false,
            Input::Enter if self.sheet.is_none() => return Ok(Step::Done),
            Input::Enter => {
                let number = self.picture.ok_or_else(|| EngineError::Other("Click a picture of the sheet.".into()))?;
                within(s, "sheet.picture", &json!({ "sheet": self.sheet, "picture": number, "width": self.width }))?;
                return Ok(Step::Done);
            }
            Input::Point(p) => {
                let found = picture_at(s.doc()?, sheet_or_say(&self.sheet)?, p)
                    .ok_or_else(|| EngineError::Other("Click on a picture of the sheet.".into()))?;
                self.picture = Some(found.0);
            }
            Input::Text(t) | Input::Keyword(t) if self.asks_width => {
                let w = t.trim().parse::<f64>().ok().filter(|w| *w > 0.0 && *w <= 2000.0);
                self.width = Some(w.ok_or_else(|| EngineError::Other("Enter a width in mm, up to 2000.".into()))?);
                self.asks_width = false;
            }
            Input::Keyword(_) => self.asks_width = true,
            _ => {}
        }
        Ok(Step::Continue)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    /// A room with a cabinet and a sheet with a picture of it, 200 by 100 mm with its middle at (150, 200).
    fn sheet() -> Session {
        super::super::sheet_camera::tests::ensure_renderer();
        let mut s = Session::new();
        s.new_drawing(true);
        run(&mut s, "wall", json!({"points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": true, "thickness": 0.2, "exterior": true, "height": 2.7}));
        run(&mut s, "cabinet", json!({"kind": "base", "at": [2.0, 3.0]}));
        run(&mut s, "camera", json!({"name": "Kitchen", "kind": "full", "eye": [3.0, 0.6], "eyeHeight": 1.5, "target": [3.0, 4.0, 1.1], "fov": 50}));
        let view = json!({"camera": "Kitchen", "width": 200, "pixels": [800, 400], "at": [150, 200]});
        run(&mut s, "sheet", json!({"name": "P1", "paper": "ISO A3", "views": [view]}));
        run(&mut s, "sheet.open", json!({"name": "P1"}));
        s
    }

    fn view(s: &Session) -> SheetView {
        s.doc().unwrap().arch.sheet("P1").unwrap().views[0].clone()
    }

    fn on_paper(s: &Session, at: [f64; 2]) -> Vec2 {
        let d = s.doc().unwrap();
        drawn(d, "P1", 1).image.unwrap().1.at(at)
    }

    #[test]
    fn the_tool_places_notes_by_click_and_one_undo_takes_them_away() {
        let mut s = sheet();
        let undo = s.state().unwrap().undo.len();
        s.start("view.note").unwrap();
        for (at, text) in [([0.25, 0.5], "Oak"), ([0.75, 0.25], "Steel")] {
            let p = on_paper(&s, at);
            s.input(Input::Point(p)).unwrap();
            assert!(s.input(Input::Text(String::new())).is_err() || view(&s).notes.iter().all(|n| !n.text.is_empty()), "a note has a text");
            s.input(Input::Text(text.into())).unwrap();
        }
        // Beside the picture there is nothing to number.
        let _ = s.input(Input::Point(Vec2::new(-500.0, -500.0)));
        s.input(Input::Enter).unwrap();
        let v = view(&s);
        assert_eq!(v.notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["Oak", "Steel"]);
        assert!((v.notes[0].at[0] - 0.25).abs() < 1e-9 && (v.notes[1].at[1] - 0.25).abs() < 1e-9, "{:?}", v.notes);
        assert_eq!(drawn(s.doc().unwrap(), "P1", 1).numbers.len(), 2);
        assert_eq!(s.state().unwrap().undo.len(), undo + 1);
        run(&mut s, "undo", json!({}));
        let now = drawn(s.doc().unwrap(), "P1", 1);
        assert!(view(&s).notes.is_empty() && now.numbers.is_empty() && now.list.is_none());
    }

    #[test]
    fn a_clicked_object_carries_its_note_from_where_it_was_clicked() {
        let mut s = sheet();
        let d = s.doc().unwrap();
        let t = taken_of(&d.arch, "test", &view(&s)).unwrap();
        let at = t.picture.place(Vec3::new(2.1, 3.6, 0.5)).unwrap();
        let p = on_paper(&s, at);
        s.start("view.note").unwrap();
        s.input(Input::Keyword("Object".into())).unwrap();
        s.input(Input::Point(p)).unwrap();
        s.input(Input::Text("Drawers".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let n = view(&s).notes[0].clone();
        assert_eq!(n.attach.map(|a| (a.kind, a.object.0)), Some((ArchKind::Cabinet, 0)));
        assert!((n.at[0] - at[0]).abs() < 1e-6 && (n.at[1] - at[1]).abs() < 1e-6, "{:?} {at:?}", n.at);
    }

    #[test]
    fn the_tool_makes_a_picture_again_with_the_width_typed() {
        let mut s = sheet();
        run(&mut s, "view.note", json!({"sheet": "P1", "text": "Oak", "at": [0.2, 0.3]}));
        let undo = s.state().unwrap().undo.len();
        s.start("sheet.picture").unwrap();
        s.input(Input::Keyword("Width".into())).unwrap();
        s.input(Input::Text("240".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let v = view(&s);
        assert_eq!((v.size, v.at), ([240.0, 120.0], [170.0, 190.0]), "the upper left corner stays");
        assert!((v.notes[0].at[0] - 0.2).abs() < 1e-6, "{:?}", v.notes);
        assert_eq!(s.state().unwrap().undo.len(), undo + 1);
    }

    #[test]
    fn the_tools_want_an_open_sheet_with_a_picture() {
        let mut s = Session::new();
        s.new_drawing(true);
        for id in ["view.note", "sheet.picture"] {
            s.start(id).unwrap();
            assert_eq!(s.current_prompt().unwrap().message, NO_PICTURE, "{id}");
            s.input(Input::Enter).unwrap();
            assert!(s.current_prompt().is_none(), "{id} has nothing to do there");
        }
    }

    #[test]
    fn a_moved_picture_takes_its_numbers_along_and_a_removed_one_leaves_none() {
        let mut s = sheet();
        run(&mut s, "view.note", json!({"sheet": "P1", "text": "Oak", "at": [0.2, 0.3]}));
        let image = drawn(s.doc().unwrap(), "P1", 1).image.unwrap().0;
        run(&mut s, "move", json!({"handles": [image.hex()], "delta": [10, 5]}));
        let now = drawn(s.doc().unwrap(), "P1", 1);
        assert_eq!(now.numbers[&0].1, now.image.unwrap().1.at([0.2, 0.3]));
        assert_eq!(view(&s).notes[0].at, [0.2, 0.3]);
        run(&mut s, "sheet.edit", json!({"name": "P1", "rename": "P7"}));
        assert_eq!(drawn(s.doc().unwrap(), "P7", 1).numbers.len(), 1, "a renamed sheet keeps its numbers");
        run(&mut s, "sheet.edit", json!({"name": "P7", "remove": [1]}));
        let left = s.doc().unwrap().layout("P7").unwrap().entities.iter().filter_map(|e| read_link(&e.common.xdata)).map(|l| l.0).collect::<Vec<_>>();
        assert!(!left.iter().any(|r| r == LINK_PICTURE_NOTE || r == LINK_PICTURE_LIST), "{left:?}");
    }

    #[test]
    fn a_picture_remembers_its_camera_only_once_that_one_changes() {
        let mut s = sheet();
        assert!(view(&s).taken.is_none(), "the saved camera is the one it was taken with");
        let was = s.doc().unwrap().arch.camera_by_name("Kitchen").unwrap().clone();
        run(&mut s, "cabinet", json!({"kind": "base", "at": [4.0, 3.0]}));
        assert!(view(&s).taken.is_none());
        run(&mut s, "camera.edit", json!({"name": "Kitchen", "eye": [1.0, 1.0], "eyeHeight": 1.5, "target": [3.0, 4.0, 1.1], "fov": 50}));
        assert_eq!(view(&s).taken.as_deref(), Some(&was));
        run(&mut s, "camera.edit", json!({"name": "Kitchen", "eye": [5.0, 1.0], "eyeHeight": 1.5, "target": [3.0, 4.0, 1.1], "fov": 50}));
        assert_eq!(view(&s).taken.as_deref(), Some(&was), "still the first");
        s.undo().unwrap();
        s.undo().unwrap();
        assert!(view(&s).taken.is_none(), "undone together with the camera");
        assert_eq!(s.doc().unwrap().arch.camera_by_name("Kitchen"), Some(&was));
        run(&mut s, "camera.edit", json!({"name": "Kitchen", "eye": [1.0, 1.0], "eyeHeight": 1.5, "target": [3.0, 4.0, 1.1], "fov": 50}));
        run(&mut s, "sheet.picture", json!({"sheet": "P1", "picture": 1}));
        assert!(view(&s).taken.is_none(), "made again with the camera as it is");
    }

    fn order(s: &Session, sheet: &str) -> Vec<&'static str> {
        let kind = |e: &Arc<Entity>| match read_link(&e.common.xdata)?.0.as_str() {
            LINK_SHEET_IMAGE => Some("image"),
            LINK_PICTURE_NOTE => Some("number"),
            _ => None,
        };
        s.doc().unwrap().layout(sheet).unwrap().entities.iter().filter_map(kind).collect()
    }

    fn image_path(s: &Session, sheet: &str) -> String {
        let l = s.doc().unwrap().layout(sheet).unwrap();
        l.entities.iter().find_map(|e| if let EntityKind::Image(i) = &e.kind { Some(i.path.clone()) } else { None }).unwrap()
    }

    #[test]
    fn a_picture_made_again_stays_under_its_numbers() {
        let mut s = sheet();
        run(&mut s, "view.note", json!({"sheet": "P1", "text": "A", "at": [0.5, 0.5]}));
        run(&mut s, "sheet.picture", json!({"sheet": "P1", "width": 150}));
        assert_eq!(order(&s, "P1"), ["image", "number"], "drawn over the numbers it would hide them on paper");
        assert!((view(&s).size[0] - 150.0).abs() < 1e-9);
    }

    #[test]
    fn a_copied_sheet_has_an_image_of_its_own_whatever_the_names() {
        let mut s = sheet();
        for (from, to) in [("P1", "\u{41a}\u{43e}\u{43f}\u{456}\u{44f}"), ("P1", "\u{41f}\u{43b}\u{430}\u{43d}"), ("P1", "P1!")] {
            run(&mut s, "layout.copy", json!({"from": from, "to": to}));
        }
        let names: Vec<String> = s.doc().unwrap().arch.sheets.iter().map(|x| x.name.clone()).collect();
        assert_eq!(names.len(), 4);
        for n in &names {
            run(&mut s, "sheet.picture", json!({"sheet": n}));
        }
        let paths: std::collections::BTreeSet<String> = names.iter().map(|n| image_path(&s, n)).collect();
        assert_eq!(paths.len(), 4, "{paths:?}");
        let d = s.doc().unwrap();
        assert!(paths.iter().all(|p| d.rasters.get(p).is_some() && d.arch.sheet_images.contains_key(p)), "{paths:?}");
    }

    fn list_at(s: &Session) -> Vec2 {
        let l = s.doc().unwrap().layout("P1").unwrap();
        let list = |e: &Arc<Entity>| match (&e.kind, read_link(&e.common.xdata)?.0.as_str()) {
            (EntityKind::MText(m), LINK_PICTURE_LIST) => Some(Vec2::new(m.insert.x, m.insert.y)),
            _ => None,
        };
        l.entities.iter().find_map(list).unwrap()
    }

    /// The list stands beside its picture and goes along with the edge of it, unless somebody has put it elsewhere.
    #[test]
    fn the_list_goes_along_with_a_larger_picture() {
        let mut s = sheet();
        run(&mut s, "view.note", json!({"sheet": "P1", "text": "A", "at": [0.5, 0.5]}));
        let (was, small) = (list_at(&s), view(&s).size[0]);
        run(&mut s, "sheet.picture", json!({"sheet": "P1", "width": small + 40.0}));
        let v = view(&s);
        let (d, unit) = (s.doc().unwrap(), super::super::sheets::paper_unit(s.doc().unwrap()));
        let right = drawn(d, "P1", v.number).image.unwrap().1.bounds();
        let now = list_at(&s);
        assert!(now != was && (now.x > right.max.x - 1e-9 || now.y < right.min.y + 1e-9), "{now:?} is over the picture {right:?} ({unit})");
        // By hand to another place: there it stays.
        let h = drawn(s.doc().unwrap(), "P1", v.number).list.unwrap();
        s.doc_mut()
            .unwrap()
            .modify_entity(h, |e| {
                if let EntityKind::MText(m) = &mut e.kind {
                    m.insert.y -= 5.0
                }
            })
            .unwrap();
        let put = list_at(&s);
        run(&mut s, "sheet.picture", json!({"sheet": "P1", "width": small}));
        assert_eq!(list_at(&s), put);
    }

    /// A narrow picture cuts the subject off; a wide one finds it where it was.
    #[test]
    fn a_note_that_fell_out_of_the_picture_comes_back_to_its_subject() {
        let mut s = sheet();
        run(&mut s, "view.note", json!({"sheet": "P1", "text": "A", "at": [0.05, 0.3]}));
        let SheetSource::Camera { pixels, .. } = view(&s).source else { panic!("a picture") };
        run(&mut s, "sheet.picture", json!({"sheet": "P1", "width": 60, "pixels": [pixels[1] / 2, pixels[1]]}));
        assert!(view(&s).notes[0].detached);
        run(&mut s, "sheet.picture", json!({"sheet": "P1", "pixels": [pixels[1] / 2, pixels[1] - 16]}));
        assert!(view(&s).notes[0].detached, "still beside it");
        run(&mut s, "sheet.picture", json!({"sheet": "P1", "width": 100, "pixels": pixels}));
        let n = view(&s).notes[0].clone();
        assert!(!n.detached && n.offset == [0.0, 0.0], "{n:?}");
        assert!((n.at[0] - 0.05).abs() < 2e-3 && (n.at[1] - 0.3).abs() < 2e-3, "{n:?}");
    }

    #[test]
    fn a_renamed_layout_keeps_its_sheet_and_notes() {
        let mut s = sheet();
        run(&mut s, "view.note", json!({"sheet": "P1", "text": "A", "at": [0.5, 0.5]}));
        assert_eq!(run(&mut s, "layout.rename", json!({"from": "P1", "to": "P2"})), json!({"from": "P1", "to": "P2"}));
        let d = s.doc().unwrap();
        let sheet = d.arch.sheet("P2").expect("the sheet goes by the new name");
        assert_eq!(sheet.views[0].notes.len(), 1);
        assert_eq!(drawn(d, "P2", 1).numbers.len(), 1);
        s.undo().unwrap();
        assert!(s.doc().unwrap().arch.sheet("P1").is_some());
    }

    #[test]
    fn a_level_put_below_changes_no_picture() {
        let mut s = sheet();
        run(&mut s, "level", json!({"above": 0}));
        run(&mut s, "camera.edit", json!({"name": "Kitchen", "fov": 60}));
        let was = view(&s).taken.unwrap();
        run(&mut s, "level.delete", json!({"level": 1}));
        assert_eq!(view(&s).taken.unwrap(), was);
    }
}
