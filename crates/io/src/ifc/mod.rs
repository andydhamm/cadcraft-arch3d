//! IFC4 export (phase 12): ISO 16739 (`FILE_SCHEMA(('IFC4'))`) as ISO 10303-21 text from our own
//! writer ([`crate::step`]). The spatial structure is `IfcProject` → `IfcSite` → `IfcBuilding` →
//! one `IfcBuildingStorey` per level (placed at its elevation). Each element is a product whose
//! body is the 3D view's geometry ([`geometry::body`]), contained in its level's storey; ids come
//! from [`guid::global_id`], so two exports of one model are byte-identical given one timestamp
//! (`SOURCE_DATE_EPOCH`). The elements are written by one module each, in this order: walls,
//! openings (which need the walls), slabs, deck structure, roofs, stairs, spaces, site, lights, casework (cabinets
//! and fixtures), furnishings (library items, phase 14), electrical (outlets and switches,
//! phase 15).

mod boards;
mod casework;
mod decks;
mod electrical;
mod foundations;
mod framing;
mod furnishing;
pub mod geometry;
pub mod guid;
mod lights;
mod materials;
mod moldings;
mod openings;
mod roofs;
mod site;
mod slabs;
mod spaces;
mod stairs;
mod walls;

use crate::step::{P, Ref, StepHeader, StepWriter, iso_timestamp, source_date_epoch};
use cadcraft_arch3d::{Mesh, Scene3d};
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{ArchModel, Level};
use geometry::Pieces;
use guid::global_id;
use std::collections::BTreeMap;

/// What an IFC export needs besides the model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IfcOptions {
    /// Seconds since 1970-01-01 for the header's time stamp.
    pub timestamp: i64,
    /// The file name written in the header (`FILE_NAME`), e.g. `house.ifc`.
    pub file_name: String,
    /// Keep demolished objects in the file, marked `DEMOLISH`, instead of exporting the house
    /// as it will be. The rooms and other stored data stay as the drawing holds them.
    pub include_demolished: bool,
}

impl IfcOptions {
    /// `SOURCE_DATE_EPOCH` when set, else the current time (0 in the web build, which has no clock).
    pub fn from_env(file_name: &str) -> IfcOptions {
        IfcOptions { timestamp: source_date_epoch().unwrap_or_else(now), file_name: file_name.to_string(), ..Default::default() }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

#[cfg(target_arch = "wasm32")]
fn now() -> i64 {
    0
}

/// The drawing's arch model as an IFC4 file.
pub fn write_drawing(d: &Drawing, opts: &IfcOptions) -> String {
    write_model(&d.arch, &Scene3d::build(&d.arch), opts)
}

/// `model` (with `scene`, its 3D build) as an IFC4 file.
pub fn write_model(model: &ArchModel, scene: &Scene3d, opts: &IfcOptions) -> String {
    if opts.include_demolished {
        // The house as it stands, demolished objects included and marked; the scene is built
        // unstaged to match, so their bodies are there too.
        let scene = Scene3d::build_unstaged(model);
        let mut ctx = Ctx::new(model, &scene);
        emit_all(&mut ctx);
        return ctx.finish(opts);
    }
    // The export holds the house as it will be: existing and new only.
    let staged = cadcraft_arch::stage::at_stage(model, cadcraft_arch::stage::Stage::After);
    let model = staged.as_ref().unwrap_or(model);
    let mut ctx = Ctx::new(model, scene);
    emit_all(&mut ctx);
    ctx.finish(opts)
}

fn emit_all(ctx: &mut Ctx) {
    walls::emit(ctx);
    materials::emit(ctx);
    openings::emit(ctx);
    slabs::emit(ctx);
    decks::emit(ctx);
    foundations::emit(ctx);
    framing::emit(ctx);
    roofs::emit(ctx);
    stairs::emit(ctx);
    spaces::emit(ctx);
    site::emit(ctx);
    lights::emit(ctx);
    moldings::emit(ctx);
    boards::emit(ctx);
    casework::emit(ctx);
    furnishing::emit(ctx);
    electrical::emit(ctx);
}

/// A storey of the export: the level it stands for and its entities.
#[allow(dead_code)]
pub(crate) struct Storey {
    /// The level's `index`.
    pub(crate) level: u32,
    /// The level's elevation (m): the storey's placement and its products' z origin.
    pub(crate) elevation: f64,
    pub(crate) entity: Ref,
    pub(crate) placement: Ref,
}

/// The export in progress: the writer, the model, the scene's meshes by object, the spatial
/// structure, and what each storey and the site contain.
#[allow(dead_code)]
pub(crate) struct Ctx<'a> {
    pub(crate) w: StepWriter,
    pub(crate) model: &'a ArchModel,
    pub(crate) pieces: Pieces<'a>,
    /// The `Body` representation subcontext every shape is in.
    pub(crate) body_context: Ref,
    pub(crate) site: Ref,
    pub(crate) site_placement: Ref,
    pub(crate) building: Ref,
    /// One per level in index order (one for a default level when the model has none).
    pub(crate) storeys: Vec<Storey>,
    /// Each wall's `IfcWall`, by `ArchId` number: written by `walls`, read by `openings`.
    pub(crate) walls: BTreeMap<u32, Ref>,
    /// The frame of the model, laid out once for the whole export (one piece per member, not one mesh per host).
    pub(crate) frame: cadcraft_arch::frame::HouseFrame,
    /// The shape representation of every different piece geometry, by [`geometry::shape_key`]: equal pieces hold
    /// one shape between them.
    pub(crate) shapes: BTreeMap<String, Ref>,
    /// The representation map of every different piece geometry, by [`geometry::shape_key`]: equal framing pieces
    /// share one map and place it through `IfcMappedItem`.
    pub(crate) piece_maps: BTreeMap<String, Ref>,
    /// Framing-member products by their written length, for one quantity set per distinct length.
    pub(crate) member_lengths: BTreeMap<String, Vec<Ref>>,
    /// The one `IfcPropertyEnumeration` named `PEnum_ElementStatus`, written at the first
    /// `Status` and reused by every one after it; `None` until a marked drawing asks for it.
    status_enumeration: Option<Ref>,
    contained: BTreeMap<usize, Vec<Ref>>,
    site_contained: Vec<Ref>,
    spaces: BTreeMap<usize, Vec<Ref>>,
}

// The element modules (filled by the phase-12 segments) call every helper here.
#[allow(dead_code)]
impl<'a> Ctx<'a> {
    fn new(model: &'a ArchModel, scene: &'a Scene3d) -> Ctx<'a> {
        let mut w = StepWriter::new();
        let origin = w.add("IfcCartesianPoint", vec![P::reals(&[0.0, 0.0, 0.0])]);
        let z = w.add("IfcDirection", vec![P::reals(&[0.0, 0.0, 1.0])]);
        let x = w.add("IfcDirection", vec![P::reals(&[1.0, 0.0, 0.0])]);
        let world = w.add("IfcAxis2Placement3D", vec![P::Ref(origin), P::Ref(z), P::Ref(x)]);
        // True north in the drawing's XY: the site's `true_north` degrees counter-clockwise from +Y.
        let tn = model.site.as_ref().map_or(0.0, |s| s.true_north).to_radians();
        let north = w.add("IfcDirection", vec![P::reals(&[-tn.sin(), tn.cos()])]);
        let context =
            w.add("IfcGeometricRepresentationContext", vec![P::Null, P::str("Model"), P::Int(3), P::Real(1.0e-5), P::Ref(world), P::Ref(north)]);
        let body_context = w.add(
            "IfcGeometricRepresentationSubContext",
            vec![
                P::str("Body"),
                P::str("Model"),
                P::Derived,
                P::Derived,
                P::Derived,
                P::Derived,
                P::Ref(context),
                P::Null,
                P::Enum("MODEL_VIEW"),
                P::Null,
            ],
        );
        let units: Vec<Ref> = [("LENGTHUNIT", "METRE"), ("AREAUNIT", "SQUARE_METRE"), ("VOLUMEUNIT", "CUBIC_METRE"), ("PLANEANGLEUNIT", "RADIAN")]
            .iter()
            .map(|(kind, name)| w.add("IfcSIUnit", vec![P::Derived, P::Enum(kind), P::Null, P::Enum(name)]))
            .collect();
        let unit_assignment = w.add("IfcUnitAssignment", vec![P::refs(&units)]);
        let project = w.add(
            "IfcProject",
            vec![
                P::str(global_id("project")),
                P::Null,
                P::str("CADCraft project"),
                P::Null,
                P::Null,
                P::Null,
                P::Null,
                P::refs(&[context]),
                P::Ref(unit_assignment),
            ],
        );
        let site_placement = w.add("IfcLocalPlacement", vec![P::Null, P::Ref(world)]);
        let [lat, lon, elev] = site::references(model);
        let site = w.add(
            "IfcSite",
            vec![
                P::str(global_id("site")),
                P::Null,
                P::str("Site"),
                P::Null,
                P::Null,
                P::Ref(site_placement),
                P::Null,
                P::Null,
                P::Enum("ELEMENT"),
                lat,
                lon,
                elev,
                P::Null,
                P::Null,
            ],
        );
        let building_placement = w.add("IfcLocalPlacement", vec![P::Ref(site_placement), P::Ref(world)]);
        let building = w.add(
            "IfcBuilding",
            vec![
                P::str(global_id("building")),
                P::Null,
                P::str("Building"),
                P::Null,
                P::Null,
                P::Ref(building_placement),
                P::Null,
                P::Null,
                P::Enum("ELEMENT"),
                P::Null,
                P::Null,
                P::Null,
            ],
        );
        let mut levels: Vec<Level> = model.levels.clone();
        // Storeys run bottom to top by their own elevation (landings sit between floors); a tie, or
        // a non-finite elevation, falls back to the index so the order stays deterministic.
        levels.sort_by(|a, b| a.elevation.total_cmp(&b.elevation).then(a.index.cmp(&b.index)));
        if levels.is_empty() {
            levels.push(Level::default());
        }
        let mut storeys = Vec::with_capacity(levels.len());
        for l in &levels {
            let at = w.add("IfcCartesianPoint", vec![P::reals(&[0.0, 0.0, l.elevation])]);
            let axes = w.add("IfcAxis2Placement3D", vec![P::Ref(at), P::Ref(z), P::Ref(x)]);
            let placement = w.add("IfcLocalPlacement", vec![P::Ref(building_placement), P::Ref(axes)]);
            let name = if l.name.trim().is_empty() { format!("Level {}", l.index) } else { l.name.clone() };
            let entity = w.add(
                "IfcBuildingStorey",
                vec![
                    P::str(global_id(&format!("storey/{}", l.index))),
                    P::Null,
                    P::Str(name),
                    P::Null,
                    P::Null,
                    P::Ref(placement),
                    P::Null,
                    P::Null,
                    P::Enum("ELEMENT"),
                    P::Real(l.elevation),
                ],
            );
            storeys.push(Storey { level: l.index, elevation: l.elevation, entity, placement });
        }
        let mut ctx = Ctx {
            w,
            model,
            pieces: Pieces::new(scene),
            body_context,
            site,
            site_placement,
            building,
            storeys,
            walls: BTreeMap::new(),
            frame: cadcraft_arch::frame::HouseFrame::make(model, None),
            shapes: BTreeMap::new(),
            piece_maps: BTreeMap::new(),
            member_lengths: BTreeMap::new(),
            status_enumeration: None,
            contained: BTreeMap::new(),
            site_contained: Vec::new(),
            spaces: BTreeMap::new(),
        };
        ctx.rel("IfcRelAggregates", "rel/aggregates/project", vec![P::Ref(project), P::refs(&[site])]);
        ctx.rel("IfcRelAggregates", "rel/aggregates/site", vec![P::Ref(site), P::refs(&[building])]);
        let storey_refs: Vec<Ref> = ctx.storeys.iter().map(|s| s.entity).collect();
        ctx.rel("IfcRelAggregates", "rel/aggregates/building", vec![P::Ref(building), P::refs(&storey_refs)]);
        ctx
    }

    /// The storey (its slot in [`Ctx::storeys`]) of level `index`: the storey of that level, else
    /// the last one, as the 3D build places an object whose level is gone.
    pub(crate) fn storey_for(&self, index: u32) -> usize {
        self.storeys.iter().position(|s| s.level == index).unwrap_or(self.storeys.len().saturating_sub(1))
    }

    /// A placement in storey `slot` at its origin (products' coordinates are the storey's).
    pub(crate) fn placement_in_storey(&mut self, slot: usize) -> Ref {
        let parent = self.storeys.get(slot).map_or(self.site_placement, |s| s.placement);
        let axes = self.world_axes();
        self.w.add("IfcLocalPlacement", vec![P::Ref(parent), P::Ref(axes)])
    }

    /// A placement in the site at its origin (the site's coordinates are the model's).
    pub(crate) fn placement_in_site(&mut self) -> Ref {
        let axes = self.world_axes();
        self.w.add("IfcLocalPlacement", vec![P::Ref(self.site_placement), P::Ref(axes)])
    }

    /// The placement of a piece of geometry in its own frame: its origin and the two axes that turn it back where
    /// it stands, in storey `slot`.
    pub(crate) fn piece_placement(&mut self, slot: usize, local: &geometry::Local) -> Ref {
        let [a1, a2] = local.axes;
        let origin = self.w.add("IfcCartesianPoint", vec![P::reals(&local.origin)]);
        let first = self.w.add("IfcDirection", vec![P::reals(&a1)]);
        let second = self.w.add("IfcDirection", vec![P::reals(&a2)]);
        let axes = self.w.add("IfcAxis2Placement3D", vec![P::Ref(origin), P::Ref(first), P::Ref(second)]);
        let parent = self.storeys.get(slot).map_or(self.site_placement, |s| s.placement);
        self.w.add("IfcLocalPlacement", vec![P::Ref(parent), P::Ref(axes)])
    }

    /// The transformation that places a piece's locally laid-out geometry back in its storey's coordinates.
    pub(crate) fn piece_transform(&mut self, local: &geometry::Local) -> Ref {
        let [a1, a2] = local.axes;
        let origin = self.w.add("IfcCartesianPoint", vec![P::reals(&local.origin)]);
        let first = self.w.add("IfcDirection", vec![P::reals(&a1)]);
        let second = self.w.add("IfcDirection", vec![P::reals(&a2)]);
        self.w.add("IfcCartesianTransformationOperator3D", vec![P::Null, P::Ref(first), P::Ref(second), P::Ref(origin), P::Real(1.0)])
    }

    /// The body of a piece of geometry in its own frame. Equal geometry shares one representation map; each piece
    /// refers to that map through an `IfcMappedItem` and places it with its own transformation.
    /// `None` where the mesh holds no triangle.
    pub(crate) fn piece_body(&mut self, local: &geometry::Local) -> Option<Ref> {
        let key = geometry::shape_key(&local.mesh);
        if let Some(r) = self.shapes.get(&key) {
            return Some(*r);
        }
        let mesh = &local.mesh;
        let rep = geometry::representation(&mut self.w, self.body_context, std::slice::from_ref(&mesh), 0.0)?;
        self.shapes.insert(key, rep);
        Some(self.w.add("IfcProductDefinitionShape", vec![P::Null, P::Null, P::refs(&[rep])]))
    }

    /// The body of a piece of geometry in its own frame. Equal geometry shares one representation map map; each piece
    /// refers to that map through an `IfcMappedItem` and places it with its own transformation.
    /// `None` where the mesh holds no triangle.
    pub(crate) fn mapped_piece_body(&mut self, local: &geometry::Local) -> Option<Ref> {
        let key = geometry::shape_key(&local.mesh);
        if let Some(&map) = self.piece_maps.get(&key) {
            let transform = self.piece_transform(&local);
            let mapped = self.w.add("IfcMappedItem", vec![P::Ref(map), P::Ref(transform)]);
            return Some(self.w.add("IfcProductDefinitionShape", vec![P::Null, P::Null, P::refs(&[mapped])]));
        }
        let mesh = &local.mesh;
        let rep = geometry::representation(&mut self.w, self.body_context, std::slice::from_ref(&mesh), 0.0)?;
        // `IfcRepresentationMap(MappingOrigin, MappingTarget)`: the origin is left unknown.
        let map = self.w.add("IfcRepresentationMap", vec![P::Null, P::Ref(rep)]);
        self.piece_maps.insert(key, map);
        let transform = self.piece_transform(&local);
        let mapped = self.w.add("IfcMappedItem", vec![P::Ref(map), P::Ref(transform)]);
        Some(self.w.add("IfcProductDefinitionShape", vec![P::Null, P::Null, P::refs(&[mapped])]))
    }

    fn world_axes(&mut self) -> Ref {
        let origin = self.w.add("IfcCartesianPoint", vec![P::reals(&[0.0, 0.0, 0.0])]);
        self.w.add("IfcAxis2Placement3D", vec![P::Ref(origin), P::Null, P::Null])
    }

    /// The body of `meshes` with z measured from `z0` ([`geometry::body`]).
    pub(crate) fn body(&mut self, meshes: &[&Mesh], z0: f64) -> Option<Ref> {
        geometry::body(&mut self.w, self.body_context, meshes, z0)
    }

    /// Write an element of storey `slot`: `entity(GlobalId of key, $, name, $, $, placement, body,
    /// …tail)` where `tail` is everything after `IfcProduct`'s seven attributes (for `IfcElement`s
    /// the `Tag` first), and contain it in the storey.
    pub(crate) fn element(&mut self, entity: &str, key: &str, name: &str, slot: usize, meshes: &[&Mesh], tail: Vec<P>) -> Ref {
        self.element_described(entity, key, [P::str(name), P::Null, P::Null], slot, meshes, tail)
    }

    /// [`Ctx::element`] with its `Name`, `Description` and `ObjectType` given (`text`, in that order).
    pub(crate) fn element_described(&mut self, entity: &str, key: &str, text: [P; 3], slot: usize, meshes: &[&Mesh], tail: Vec<P>) -> Ref {
        let placement = self.placement_in_storey(slot);
        let z0 = self.storeys.get(slot).map_or(0.0, |s| s.elevation);
        let body = self.body(meshes, z0).map_or(P::Null, P::Ref);
        let [name, description, object_type] = text;
        let mut params = vec![P::str(global_id(key)), P::Null, name, description, object_type, P::Ref(placement), body];
        params.extend(tail);
        let r = self.w.add(entity, params);
        self.contain(slot, r);
        r
    }

    /// Contain `product` in storey `slot` (one `IfcRelContainedInSpatialStructure` per storey).
    pub(crate) fn contain(&mut self, slot: usize, product: Ref) {
        self.contained.entry(slot).or_default().push(product);
    }

    /// Contain `product` in the site (geographic elements).
    pub(crate) fn contain_in_site(&mut self, product: Ref) {
        self.site_contained.push(product);
    }

    /// Aggregate the `IfcSpace` `space` in storey `slot` (spaces decompose a storey).
    pub(crate) fn aggregate_space(&mut self, slot: usize, space: Ref) {
        self.spaces.entry(slot).or_default().push(space);
    }

    /// Write a relationship `entity(GlobalId of key, $, $, $, …rest)`.
    pub(crate) fn rel(&mut self, entity: &str, key: &str, rest: Vec<P>) -> Ref {
        let mut params = vec![P::str(global_id(key)), P::Null, P::Null, P::Null];
        params.extend(rest);
        self.w.add(entity, params)
    }

    /// A property set `name` of single values on `related`: `IfcPropertySingleValue`s, the
    /// `IfcPropertySet` (id `pset/<name>/<owner>`) and its `IfcRelDefinesByProperties`
    /// (`rel/props/<name>/<owner>`), written where asked for. A module that needs more
    /// than one kind of value in one set asks once through [`Ctx::pset_mixed`], so no
    /// write ever has to be brought together with a later one.
    /// `owner` names the object, e.g. `wall/3`.
    pub(crate) fn pset(&mut self, name: &str, owner: &str, props: Vec<(&str, P)>, related: &[Ref]) -> Ref {
        self.pset_mixed(name, owner, props, Vec::new(), related)
    }

    /// A property set `name` with single values and enumerated values (`enums` are
    /// `(property, IfcLabel)` pairs, e.g. `("Status", "EXISTING")`), written where asked
    /// for, in one `IfcPropertySet`. `PEnum_ElementStatus` is the enumeration's *name*, not
    /// a type: its values are `IfcLabel`s, written once, and an `IfcPropertyEnumeratedValue`'s
    /// fourth parameter refers to it.
    pub(crate) fn pset_mixed(&mut self, name: &str, owner: &str, singles: Vec<(&str, P)>, enums: Vec<(&str, &'static str)>, related: &[Ref]) -> Ref {
        let enumeration = if enums.is_empty() { None } else { Some(self.ensure_status_enumeration()) };
        let mut values: Vec<Ref> =
            singles.into_iter().map(|(n, v)| self.w.add("IfcPropertySingleValue", vec![P::str(n), P::Null, v, P::Null])).collect();
        values.extend(enums.into_iter().map(|(n, word)| {
            let value = P::List(vec![P::typed("IFCLABEL", P::str(word))]);
            self.w.add("IfcPropertyEnumeratedValue", vec![P::str(n), P::Null, value, enumeration.map_or(P::Null, P::Ref)])
        }));
        let set =
            self.w.add("IfcPropertySet", vec![P::str(global_id(&format!("pset/{name}/{owner}"))), P::Null, P::str(name), P::Null, P::refs(&values)]);
        self.rel("IfcRelDefinesByProperties", &format!("rel/props/{name}/{owner}"), vec![P::refs(related), P::Ref(set)]);
        set
    }

    /// The one `IfcPropertyEnumeration` named `PEnum_ElementStatus`, written at the first
    /// enumerated value and reused by every one after it.
    fn ensure_status_enumeration(&mut self) -> Ref {
        if let Some(r) = self.status_enumeration {
            return r;
        }
        let values: Vec<P> = ["NEW", "EXISTING", "DEMOLISH", "TEMPORARY", "OTHER", "NOTKNOWN", "UNSET"]
            .iter()
            .map(|word| P::typed("IFCLABEL", P::str(*word)))
            .collect();
        let r = self.w.add("IfcPropertyEnumeration", vec![P::str("PEnum_ElementStatus"), P::List(values), P::Null]);
        self.status_enumeration = Some(r);
        r
    }

    /// The `PEnum_ElementStatus` word the object `id` of `kind` reads as in the export model,
    /// or `None` when the drawing has no marks at all (then no Status is written, and an
    /// unmarked export is the same bytes as before). An unmarked opening follows its wall.
    pub(crate) fn status_word(&self, kind: &str, id: cadcraft_doc::arch::ArchId) -> Option<&'static str> {
        match self.model.effective_status(kind, id)? {
            cadcraft_doc::arch::ObjectStatus::Existing => Some("EXISTING"),
            cadcraft_doc::arch::ObjectStatus::Demolish => Some("DEMOLISH"),
            cadcraft_doc::arch::ObjectStatus::New => Some("NEW"),
            cadcraft_doc::arch::ObjectStatus::Unknown(_) => None,
        }
    }

    /// A property set `name` holding only the `Status` of the object `id` of `kind`, when the
    /// drawing has marks. Nothing is written for an unmarked drawing.
    pub(crate) fn status_pset(&mut self, name: &str, kind: &str, id: cadcraft_doc::arch::ArchId, owner: &str, related: &[Ref]) {
        if let Some(word) = self.status_word(kind, id) {
            self.pset_mixed(name, owner, Vec::new(), vec![("Status", word)], related);
        }
    }

    /// Write one `Qto_MemberBaseQuantities` for each distinct framing-member length, related to every product of
    /// that length.
    fn write_member_quantities(&mut self) {
        for (length, members) in std::mem::take(&mut self.member_lengths) {
            let value = self.w.add("IfcQuantityLength", vec![P::str("Length"), P::Null, P::Null, P::Real(length.parse().unwrap_or(0.0))]);
            // `IfcElementQuantity(Name, Description, UsageType, LengthUnits, VolumeUnits, AreaUnits, Quantities)`.
            let set = self
                .w
                .add("IfcElementQuantity", vec![P::str("Qto_MemberBaseQuantities"), P::Null, P::Null, P::Null, P::Null, P::Null, P::refs(&[value])]);
            self.rel("IfcRelDefinesByProperties", &format!("rel/props/qto-member-length/{length}"), vec![P::refs(&members), P::Ref(set)]);
        }
    }

    fn finish(mut self, opts: &IfcOptions) -> String {
        self.write_member_quantities();
        for (slot, spaces) in std::mem::take(&mut self.spaces) {
            if let Some(s) = self.storeys.get(slot) {
                let (level, storey) = (s.level, s.entity);
                self.rel("IfcRelAggregates", &format!("rel/aggregates/storey/{level}"), vec![P::Ref(storey), P::refs(&spaces)]);
            }
        }
        for (slot, products) in std::mem::take(&mut self.contained) {
            if let Some(s) = self.storeys.get(slot) {
                let (level, storey) = (s.level, s.entity);
                self.rel("IfcRelContainedInSpatialStructure", &format!("rel/contains/storey/{level}"), vec![P::refs(&products), P::Ref(storey)]);
            }
        }
        let site_products = std::mem::take(&mut self.site_contained);
        if !site_products.is_empty() {
            let site = self.site;
            self.rel("IfcRelContainedInSpatialStructure", "rel/contains/site", vec![P::refs(&site_products), P::Ref(site)]);
        }
        let header = StepHeader {
            description: vec!["ViewDefinition [ReferenceView_V1.2]".into()],
            name: opts.file_name.clone(),
            time_stamp: iso_timestamp(opts.timestamp),
            author: vec![String::new()],
            organization: vec![String::new()],
            preprocessor_version: "CADCraft arch3d".into(),
            originating_system: "CADCraft".into(),
            schema: vec!["IFC4".into()],
            ..StepHeader::default()
        };
        self.w.finish(&header)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn export(model: &ArchModel) -> String {
        write_model(model, &Scene3d::build(model), &IfcOptions { timestamp: 1_793_556_000, file_name: "t.ifc".into(), ..Default::default() })
    }

    /// (entity name, raw parameter text) by instance number, from the DATA section.
    fn instances(text: &str) -> BTreeMap<u32, (String, String)> {
        let mut out = BTreeMap::new();
        for line in text.lines().filter(|l| l.starts_with('#')) {
            let (n, rest) = line[1..].split_once('=').unwrap_or_default();
            let (name, params) = rest.split_once('(').unwrap_or_default();
            out.insert(n.parse().unwrap_or(0), (name.to_string(), params.trim_end_matches(");").to_string()));
        }
        out
    }

    fn refs_in(params: &str) -> Vec<u32> {
        let mut out = Vec::new();
        let b = params.as_bytes();
        let mut i = 0;
        let mut quoted = false;
        while i < b.len() {
            if b[i] == b'\'' {
                quoted = !quoted;
            } else if !quoted && b[i] == b'#' {
                let start = i + 1;
                i = start;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                out.push(params[start..i].parse().unwrap_or(0));
                continue;
            }
            i += 1;
        }
        out
    }

    fn count(inst: &BTreeMap<u32, (String, String)>, name: &str) -> usize {
        inst.values().filter(|(n, _)| n == name).count()
    }

    #[test]
    fn include_demolished_keeps_a_demolished_wall_marked_demolish() {
        use cadcraft_doc::arch::{ArchId, ObjectStatus, Wall};
        let mut model = ArchModel::default();
        model.push_wall(Wall {
            start: cadcraft_geom::Vec2::new(0.0, 0.0),
            end: cadcraft_geom::Vec2::new(10.0, 0.0),
            thickness: 0.2,
            height: 2.4,
            ..Wall::default()
        });
        model.push_wall(Wall {
            start: cadcraft_geom::Vec2::new(10.0, 0.0),
            end: cadcraft_geom::Vec2::new(10.0, 8.0),
            thickness: 0.2,
            height: 2.4,
            ..Wall::default()
        });
        model.set_status("wall", ArchId(1), Some(ObjectStatus::Demolish));
        let scene = Scene3d::build(&model);
        let plain = write_model(&model, &scene, &IfcOptions::default());
        assert_eq!(plain.matches("=IFCWALL(").count(), 1, "demolished walls are out by default");
        let mut opts = IfcOptions::default();
        opts.include_demolished = true;
        let all = write_model(&model, &scene, &opts);
        assert_eq!(all.matches("=IFCWALL(").count(), 2, "both walls with the choice");
        assert!(all.contains("IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('DEMOLISH')),#"), "{all}");
        assert!(all.contains("IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('EXISTING')),#"), "{all}");
        // Every reference is defined, with and without the choice.
        for (name, text) in [("default", &plain), ("with demolished", &all)] {
            let inst = instances(text);
            let defined: BTreeSet<u32> = inst.keys().copied().collect();
            for (n, (_e, params)) in &inst {
                for r in refs_in(params) {
                    assert!(defined.contains(&r), "{name}: #{n} refers to #{r}, which is not defined");
                }
            }
        }
    }

    #[test]
    fn a_property_set_is_written_where_it_is_asked_for() {
        // The old order: a set, its values and its relation go straight after the
        // element that asked for them, before anything written later. (A module
        // needing two kinds of value in one set asks once, through `pset_mixed`:
        // see the wall's `Pset_WallCommon`.)
        let model = ArchModel::default();
        let scene = Scene3d::default();
        let mut ctx = Ctx::new(&model, &scene);
        let r = ctx.w.add("IfcWall", vec![]);
        ctx.pset("Pset_Test", "x/0", vec![("A", P::Int(1))], &[r]);
        let after = ctx.w.add("IfcWall", vec![]);
        let text = ctx.finish(&IfcOptions::default());
        let set_at = text.find("IFCPROPERTYSET").expect("a property set");
        let after_at = text.find(&format!("#{}=", after.0)).expect("the later wall");
        assert!(set_at < after_at, "the set precedes what was written after it: {text}");
        assert_eq!(text.matches("=IFCPROPERTYSET(").count(), 1, "{text}");
        assert_eq!(text.matches("IFCRELDEFINESBYPROPERTIES").count(), 1, "{text}");
    }

    #[test]
    fn a_model_where_everything_is_demolished_still_writes_a_file() {
        use cadcraft_doc::arch::{ArchId, ObjectStatus, Wall};
        let mut model = ArchModel::default();
        model.push_wall(Wall {
            start: cadcraft_geom::Vec2::new(0.0, 0.0),
            end: cadcraft_geom::Vec2::new(10.0, 0.0),
            thickness: 0.2,
            height: 2.4,
            ..Wall::default()
        });
        model.set_status("wall", ArchId(0), Some(ObjectStatus::Demolish));
        let scene = Scene3d::build(&model);
        let text = write_model(&model, &scene, &IfcOptions::default());
        assert!(text.contains("FILE_SCHEMA(('IFC4'));"), "{text}");
        assert_eq!(text.matches("=IFCWALL(").count(), 0);
        let inst = instances(&text);
        assert!(!inst.is_empty());
        let defined: BTreeSet<u32> = inst.keys().copied().collect();
        for (_n, (_e, params)) in &inst {
            for r in refs_in(params) {
                assert!(defined.contains(&r), "a reference to #{r} is not defined");
            }
        }
    }

    #[test]
    fn an_empty_model_is_a_project_site_building_and_one_storey() {
        let text = export(&ArchModel::default());
        assert!(text.contains("FILE_SCHEMA(('IFC4'));"), "{text}");
        assert!(text.contains("FILE_NAME('t.ifc','2026-11-01T18:00:00',"), "{text}");
        let inst = instances(&text);
        for (name, n) in
            [("IFCPROJECT", 1), ("IFCSITE", 1), ("IFCBUILDING", 1), ("IFCBUILDINGSTOREY", 1), ("IFCRELAGGREGATES", 3), ("IFCUNITASSIGNMENT", 1)]
        {
            assert_eq!(count(&inst, name), n, "{name}");
        }
        assert_eq!(count(&inst, "IFCRELCONTAINEDINSPATIALSTRUCTURE"), 0, "nothing to contain");
    }

    #[test]
    fn every_reference_is_defined_and_every_id_is_unique() {
        let mut model = ArchModel::default();
        model.levels = vec![Level { index: 0, name: "Ground".into(), ..Level::default() }, Level { index: 1, elevation: 2.7, ..Level::default() }];
        let text = export(&model);
        let inst = instances(&text);
        let defined: BTreeSet<u32> = inst.keys().copied().collect();
        for (n, (name, params)) in &inst {
            for r in refs_in(params) {
                assert!(defined.contains(&r), "#{n} {name} refers to #{r}, which is not defined");
            }
        }
        let ids: Vec<&str> = inst.values().filter_map(|(_, p)| p.strip_prefix('\'').and_then(|p| p.get(..22))).collect();
        assert_eq!(ids.len(), ids.iter().collect::<BTreeSet<_>>().len(), "GlobalIds repeat");
        assert!(text.contains("IFCBUILDINGSTOREY('") && text.contains(",'Ground',$,$,"), "{text}");
        assert!(text.contains(",'Level 1',$,$,") && text.contains(",.ELEMENT.,2.7);"), "the second storey is named for its index and at 2.7: {text}");
    }

    #[test]
    fn two_exports_of_one_model_are_byte_identical() {
        let mut model = ArchModel::default();
        model.levels = vec![Level::default()];
        assert_eq!(export(&model), export(&model));
    }

    /// Ground, a landing at 1.5 m and an upper floor at 4.2 m, listed out of order.
    fn split_levels() -> Vec<Level> {
        vec![
            Level { index: 2, name: "Upper".into(), elevation: 4.2, ..Level::default() },
            Level { index: 0, name: "Ground".into(), elevation: 0.0, ..Level::default() },
            Level { index: 1, name: "Landing".into(), elevation: 1.5, kind: cadcraft_doc::arch::LevelKind::Landing, ..Level::default() },
        ]
    }

    fn spanning_model() -> ArchModel {
        let mut model = ArchModel::default();
        model.levels = split_levels();
        model.push_wall(cadcraft_doc::arch::Wall {
            start: cadcraft_geom::Vec2::new(0.0, 0.0),
            end: cadcraft_geom::Vec2::new(5.0, 0.0),
            thickness: 0.2,
            height: 2.4,
            base_level: 0,
            top_level: Some(2),
            ..cadcraft_doc::arch::Wall::default()
        });
        model
    }

    #[test]
    fn ifc_storeys_sit_at_their_level_elevations() {
        let text = export(&ArchModel { levels: split_levels(), ..ArchModel::default() });
        let inst = instances(&text);
        let storeys: Vec<&String> = inst.values().filter(|(n, _)| n == "IFCBUILDINGSTOREY").map(|(_, p)| p).collect();
        assert_eq!(storeys.len(), 3);
        for (p, (name, elevation)) in storeys.iter().zip([("Ground", "0."), ("Landing", "1.5"), ("Upper", "4.2")]) {
            assert!(p.contains(&format!(",'{name}',$,$,")), "{name} in order: {p}");
            assert!(p.ends_with(&format!(",.ELEMENT.,{elevation}")), "{name} at {elevation}: {p}");
        }
    }

    #[test]
    fn a_spanning_wall_is_one_ifc_wall() {
        let model = spanning_model();
        let scene = Scene3d::build(&model);
        let text = write_model(&model, &scene, &IfcOptions::default());
        assert_eq!(text.matches("=IFCWALL(").count(), 1, "{text}");
        assert_eq!(text.matches("=IFCRELCONTAINEDINSPATIALSTRUCTURE(").count(), 1);
        let inst = instances(&text);
        let storey_of = |level: u32| {
            inst.iter()
                .find(|(_, (e, p))| e == "IFCBUILDINGSTOREY" && p.starts_with(&format!("'{}'", global_id(&format!("storey/{level}")))))
                .map(|(n, _)| *n)
        };
        let wall = inst.iter().find(|(_, (e, _))| e == "IFCWALL").map(|(n, _)| *n);
        let holder = inst.values().find(|(e, _)| e == "IFCRELCONTAINEDINSPATIALSTRUCTURE").map(|(_, p)| refs_in(p));
        let (Some(wall), Some(base), Some(holder)) = (wall, storey_of(0), holder) else {
            panic!("missing wall, storey or containment");
        };
        assert!(holder.contains(&wall) && holder.contains(&base), "the wall is contained in its base level's storey");
        // Its body runs from the base floor (0) to the upper ceiling (4.2 + 2.4).
        let top =
            scene.meshes.iter().filter(|m| m.material == "wall").flat_map(|m| m.positions.iter().map(|p| f64::from(p[2]))).fold(f64::MIN, f64::max);
        assert!((top - 6.6).abs() < 1e-3, "extrusion top {top}");
    }

    #[test]
    fn a_spanning_walls_glb_box_reaches_the_upper_ceiling() {
        let model = spanning_model();
        let bytes = crate::glb::write(&Scene3d::build(&model));
        let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
        let json: serde_json::Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap_or_default();
        let meshes = json["meshes"].as_array().cloned().unwrap_or_default();
        let at = meshes.iter().position(|m| m["name"] == "wall-w0" || m["name"] == "wall-w1");
        let Some(at) = at else { panic!("no wall node: {json}") };
        let acc = meshes[at]["primitives"][0]["attributes"]["POSITION"].as_u64().unwrap_or(u64::MAX) as usize;
        let max_z = json["accessors"][acc]["max"][2].as_f64().unwrap_or(f64::NAN);
        assert!((max_z - 6.6).abs() < 1e-3, "GLB wall box top {max_z}");
    }

    #[test]
    fn a_level_without_a_storey_falls_back_to_the_last() {
        let mut model = ArchModel::default();
        model.levels = vec![Level { index: 0, ..Level::default() }, Level { index: 3, elevation: 3.0, ..Level::default() }];
        let scene = Scene3d::default();
        let ctx = Ctx::new(&model, &scene);
        assert_eq!((ctx.storey_for(0), ctx.storey_for(3), ctx.storey_for(7)), (0, 1, 1));
    }

    #[test]
    fn a_wall_on_an_upper_level_goes_to_that_level_storey() {
        let mut model = ArchModel::default();
        model.levels = vec![
            Level { index: 0, name: "Ground".into(), elevation: 0.0, ..Level::default() },
            Level { index: 1, name: "Upper".into(), elevation: 3.0, ..Level::default() },
        ];
        model.push_wall(cadcraft_doc::arch::Wall {
            start: cadcraft_geom::Vec2::new(0.0, 0.0),
            end: cadcraft_geom::Vec2::new(3.0, 0.0),
            thickness: 0.2,
            height: 2.4,
            base_level: 1,
            top_level: Some(1),
            ..cadcraft_doc::arch::Wall::default()
        });
        let text = export(&model);
        let inst = instances(&text);
        let wall = inst.iter().find(|(_, (e, _))| e == "IFCWALL").map(|(n, _)| *n);
        let upper_storey =
            inst.iter().find(|(_, (e, p))| e == "IFCBUILDINGSTOREY" && p.starts_with(&format!("'{}'", global_id("storey/1")))).map(|(n, _)| *n);
        let (Some(wall), Some(upper)) = (wall, upper_storey) else {
            panic!("missing wall or upper storey");
        };
        let containment = inst.values().find(|(e, _)| e == "IFCRELCONTAINEDINSPATIALSTRUCTURE").map(|(_, p)| refs_in(p));
        let Some(c) = containment else { panic!("no containment") };
        assert!(c.contains(&wall) && c.contains(&upper), "the wall is contained in the upper storey");
    }

    #[test]
    fn a_zero_length_wall_produces_no_ifcwall() {
        let mut model = ArchModel::default();
        model.push_wall(cadcraft_doc::arch::Wall {
            start: cadcraft_geom::Vec2::new(1.0, 1.0),
            end: cadcraft_geom::Vec2::new(1.0, 1.0),
            thickness: 0.2,
            height: 2.4,
            ..cadcraft_doc::arch::Wall::default()
        });
        let text = export(&model);
        assert_eq!(text.matches("=IFCWALL(").count(), 0, "a zero-length wall has no mesh and no IFC entity");
    }

    #[test]
    fn a_basement_level_sorts_before_ground() {
        let mut model = ArchModel::default();
        model.levels = vec![
            Level { index: 1, name: "Ground".into(), elevation: 0.0, ..Level::default() },
            Level { index: 0, name: "Basement".into(), elevation: -2.5, ..Level::default() },
        ];
        let text = export(&model);
        let inst = instances(&text);
        let storeys: Vec<&String> = inst.values().filter(|(n, _)| n == "IFCBUILDINGSTOREY").map(|(_, p)| p).collect();
        assert_eq!(storeys.len(), 2);
        assert!(storeys[0].contains(",'Basement',$,$,") && storeys[0].ends_with(",.ELEMENT.,-2.5"), "basement first: {}", storeys[0]);
        assert!(storeys[1].contains(",'Ground',$,$,") && storeys[1].ends_with(",.ELEMENT.,0."), "ground second: {}", storeys[1]);
    }

    #[test]
    fn a_wall_spanning_from_an_upper_level() {
        let mut model = ArchModel::default();
        model.levels = vec![
            Level { index: 0, name: "Ground".into(), elevation: 0.0, ..Level::default() },
            Level { index: 1, name: "Mid".into(), elevation: 3.0, ..Level::default() },
            Level { index: 2, name: "Top".into(), elevation: 6.0, ..Level::default() },
        ];
        model.push_wall(cadcraft_doc::arch::Wall {
            start: cadcraft_geom::Vec2::new(0.0, 0.0),
            end: cadcraft_geom::Vec2::new(4.0, 0.0),
            thickness: 0.2,
            height: 2.4,
            base_level: 1,
            top_level: Some(2),
            ..cadcraft_doc::arch::Wall::default()
        });
        let text = export(&model);
        assert_eq!(text.matches("=IFCWALL(").count(), 1, "one spanning wall");
        let inst = instances(&text);
        let wall = inst.iter().find(|(_, (e, _))| e == "IFCWALL").map(|(n, _)| *n);
        let mid_storey =
            inst.iter().find(|(_, (e, p))| e == "IFCBUILDINGSTOREY" && p.starts_with(&format!("'{}'", global_id("storey/1")))).map(|(n, _)| *n);
        let (Some(wall), Some(mid)) = (wall, mid_storey) else {
            panic!("missing wall or mid storey");
        };
        let containment = inst.values().find(|(e, _)| e == "IFCRELCONTAINEDINSPATIALSTRUCTURE").map(|(_, p)| refs_in(p));
        let Some(c) = containment else { panic!("no containment") };
        assert!(c.contains(&wall) && c.contains(&mid), "the wall is contained in its base level's storey (mid)");
    }

    #[test]
    fn a_level_with_nan_elevation_sorts_last() {
        let mut model = ArchModel::default();
        model.levels = vec![
            Level { index: 0, name: "Ground".into(), elevation: 0.0, ..Level::default() },
            Level { index: 1, name: "Float".into(), elevation: f64::NAN, ..Level::default() },
        ];
        let text = export(&model);
        let inst = instances(&text);
        let storeys: Vec<&String> = inst.values().filter(|(n, _)| n == "IFCBUILDINGSTOREY").map(|(_, p)| p).collect();
        assert_eq!(storeys.len(), 2);
        assert!(storeys[0].contains(",'Ground',$,$,"), "ground first: {}", storeys[0]);
        assert!(storeys[1].contains(",'Float',$,$,"), "nan level last: {}", storeys[1]);
    }

    #[test]
    fn every_new_product_has_a_body() {
        use cadcraft_doc::arch::{ArchId, ArchModel, Backsplash, Cabinet, CabinetKind, CounterRef, Countertop, Level, Wall};
        use cadcraft_geom::Vec2;

        let mut model = ArchModel::default();
        model.levels.push(Level { index: 0, ..Level::default() });

        // Wall
        model.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(5.0, 0.0), thickness: 0.2, height: 2.4, ..Wall::default() });

        // Cabinet
        let cabinet = model.push_cabinet(Cabinet {
            id: ArchId(0),
            kind: CabinetKind::Base,
            position: Vec2::new(1.0, 0.1),
            width: 0.6,
            depth: 0.6,
            height: 0.9,
            ..Cabinet::default()
        });

        // Countertop owned by the cabinet
        model.countertops.push(Countertop { id: ArchId(1), cabinets: vec![cabinet], level: 0, ..Countertop::default() });

        // Backsplash for the countertop
        model.backsplashes.push(Backsplash { id: ArchId(2), counter: Some(CounterRef::Countertop(ArchId(1))), level: 0, ..Backsplash::default() });

        let scene = Scene3d::build(&model);
        let text = write_model(&model, &scene, &IfcOptions { timestamp: 1_793_556_000, file_name: "t.ifc".into(), ..Default::default() });

        // The wall should be exported
        assert!(text.contains("IFCWALL("), "wall missing: {text}");
        // The cabinet (with countertop and backsplash merged) should be one IfcFurniture
        assert!(text.contains("IFCFURNITURE("), "cabinet furniture missing: {text}");
        // Count the furniture entities - should be 1 (the cabinet with merged ct/bs)
        let furniture_count = text.matches("=IFCFURNITURE(").count();
        assert_eq!(furniture_count, 1, "expected 1 furniture (cabinet with ct/bs), got {furniture_count}: {text}");
    }
}
