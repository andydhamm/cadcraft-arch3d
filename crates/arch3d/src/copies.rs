//! The copies in a scene: which placed objects are one geometry in several places.
//!
//! [`Scene3d::meshes`] holds every placed object in full, in scene space: probes, picks, digests and
//! exports read it as it stands. A furnishing's meshes also say what they were made from
//! ([`CopyOf`]), and [`Copies::of`] finds the objects of one symbol whose meshes really are one
//! geometry moved, turned, scaled or mirrored. Whoever pays for every triangle (a graphics card, a
//! tree of triangles) keeps that geometry once and a [`Place`] for each copy.
//!
//! [`CopyOf`] is a hint and is checked: an object counts as a copy only when its triangles and
//! texture coordinates are the source's and every corner of it lies where its place puts the
//! source's, within [`off_by`] (a few steps of a 32-bit float).

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;

use crate::{Held, Mesh, Scene3d};

/// The rows of an affine map from a symbol's own space to the scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place(pub [[f64; 4]; 3]);

impl Place {
    /// Where a mesh of the scene itself stands.
    pub const IDENTITY: Place = Place([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);

    /// The point `p` of the symbol in the scene.
    pub fn point(&self, p: [f64; 3]) -> [f64; 3] {
        self.0.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
    }

    /// The direction (and length) `v` of the symbol in the scene.
    pub fn vector(&self, v: [f64; 3]) -> [f64; 3] {
        self.0.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
    }

    /// The map back; `None` for one that flattens or is not finite.
    pub fn inverse(&self) -> Option<Place> {
        let [a, b, c] = self.0;
        let cross = |p: [f64; 4], q: [f64; 4]| [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]];
        let (bc, ca, ab) = (cross(b, c), cross(c, a), cross(a, b));
        let det = a[0] * bc[0] + a[1] * bc[1] + a[2] * bc[2];
        let row = |k: usize| {
            let r = [bc[k] / det, ca[k] / det, ab[k] / det];
            [r[0], r[1], r[2], -(r[0] * a[3] + r[1] * b[3] + r[2] * c[3])]
        };
        let out = [row(0), row(1), row(2)];
        out.iter().flatten().all(|v| v.is_finite()).then_some(Place(out))
    }

    /// This map after `first`.
    pub fn after(&self, first: &Place) -> Place {
        let column = |k: usize| [first.0[0][k], first.0[1][k], first.0[2][k]];
        let (x, y, z, o) = (self.vector(column(0)), self.vector(column(1)), self.vector(column(2)), self.point(column(3)));
        Place([0, 1, 2].map(|r| [x[r], y[r], z[r], o[r]]))
    }

    /// Whether it turns a right hand into a left one.
    pub fn mirrors(&self) -> bool {
        let [a, b, c] = self.0;
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]) < 0.0
    }

    /// Whether the two differ by a turn, a mirror image and a move alone: what is as long, and meets at
    /// the same angle, at one is so at the other.
    pub fn same_size(&self, other: &Place) -> bool {
        let gram = |p: &Place, i: usize, j: usize| p.0.iter().map(|r| r[i] * r[j]).sum::<f64>();
        let pairs = [(0, 0), (1, 1), (2, 2), (0, 1), (0, 2), (1, 2)];
        let most = pairs.map(|(i, j)| gram(self, i, j).abs()).into_iter().fold(0.0, f64::max);
        pairs.iter().all(|&(i, j)| (gram(self, i, j) - gram(other, i, j)).abs() <= 1e-9 * most)
    }

    /// The rows as a graphics card takes them.
    pub fn rows(&self) -> [[f32; 4]; 3] {
        self.0.map(|r| r.map(|v| v as f32))
    }

    /// The lengths unit vectors along the axes of the symbol get.
    fn lengths(&self) -> [f64; 3] {
        [0, 1, 2].map(|k| self.0.iter().map(|r| r[k] * r[k]).sum::<f64>().sqrt())
    }

    /// This map from a space whose unit is `1 / size` of the one it is from.
    fn from_size(&self, size: f64) -> Place {
        Place(self.0.map(|r| [r[0] / size, r[1] / size, r[2] / size, r[3]]))
    }
}

/// What a placed symbol is a copy of, and where it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// The symbol's key in the model.
    pub symbol: String,
    /// The symbol's space in the scene.
    pub place: Place,
    /// It is one of the library's plants.
    pub plant: bool,
}

impl Placed {
    pub fn new(symbol: &str, place: Place) -> Self {
        Placed { symbol: symbol.to_owned(), place, plant: false }
    }

    /// The same symbol as an item of the library's `category`.
    pub fn in_category(mut self, category: &str) -> Self {
        self.plant = category.trim().eq_ignore_ascii_case("plants");
        self
    }
}

/// A mesh made from part `part` of a placed symbol. The meshes of one object share their `placed`.
#[derive(Clone, Debug)]
pub struct CopyOf {
    pub placed: Arc<Placed>,
    pub part: u32,
}

impl CopyOf {
    pub fn new(placed: Arc<Placed>, part: u32) -> Self {
        CopyOf { placed, part }
    }
}

/// One part of a shared geometry in its own space: the symbol's, sized as the largest of the copies
/// stands in the scene, and wound as the symbol is. A symbol may be drawn in millimetres or in miles;
/// what is measured in metres (the least triangle a ray finds, how near two corners are one) holds here
/// as it does in the scene.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub positions: Held<[f32; 3]>,
    pub normals: Held<[f32; 3]>,
    pub uvs: Held<[f32; 2]>,
    pub indices: Held<u32>,
}

/// A geometry with several copies in the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// Its parts, in the order of each copy's meshes.
    pub parts: Arc<Vec<Shape>>,
    /// The first of its copies in [`Copies::copies`].
    pub first: usize,
}

impl Source {
    /// The triangles of all its parts.
    pub fn triangles(&self) -> usize {
        self.parts.iter().map(|p| p.indices.len() / 3).sum()
    }
}

/// One copy of a source.
#[derive(Clone, Debug, PartialEq)]
pub struct Copy {
    /// Its place in [`Copies::sources`].
    pub source: usize,
    /// Its meshes in [`Scene3d::meshes`], one for each part of the source.
    pub meshes: Range<usize>,
    /// The map from its source's space to the scene; it makes nothing longer.
    pub place: Place,
}

/// The shared geometries of a scene and their copies, in the scene's order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Copies {
    pub sources: Vec<Source>,
    pub copies: Vec<Copy>,
    /// The copy each mesh of the scene belongs to.
    of_mesh: Vec<Option<usize>>,
}

/// A geometry is shared when that saves at least this many triangles. A scene of a few pieces of
/// furniture is far below it and drawn as it stands.
pub const WORTH_SHARING: usize = 100_000;

/// How far a corner of a copy may lie from where its place puts the source's (m), for coordinates up to
/// `largest`: about eight steps of a 32-bit float that size.
pub fn off_by(largest: f64) -> f64 {
    8.0 * f64::from(f32::EPSILON) * largest.max(0.125)
}

/// One object of the scene that says it was made from a symbol.
struct Object {
    placed: Arc<Placed>,
    meshes: Range<usize>,
}

impl Object {
    fn parts<'a>(&self, scene: &'a Scene3d) -> &'a [Mesh] {
        scene.meshes.get(self.meshes.clone()).unwrap_or(&[])
    }

    fn addresses(&self, scene: &Scene3d) -> Vec<usize> {
        addresses(&self.placed, self.parts(scene))
    }

    fn lists(&self, scene: &Scene3d) -> Lists {
        (self.placed.clone(), self.parts(scene).iter().map(|m| (m.positions.clone(), m.uvs.clone(), m.indices.clone())).collect())
    }
}

/// What objects must have in common before their corners are compared: the symbol, and each part's
/// number, corners and indices.
type Kind = (String, Vec<(u32, usize, usize)>);

/// The objects of the scene by kind, in the scene's order.
fn objects(scene: &Scene3d) -> BTreeMap<Kind, Vec<Object>> {
    let mut out: BTreeMap<Kind, Vec<Object>> = BTreeMap::new();
    let mut at = 0;
    while let Some(mesh) = scene.meshes.get(at) {
        let Some(copy) = &mesh.copy_of else {
            at += 1;
            continue;
        };
        let same = |m: &&Mesh| m.copy_of.as_ref().is_some_and(|c| Arc::ptr_eq(&c.placed, &copy.placed));
        let run: Vec<&Mesh> = scene.meshes.iter().skip(at).take_while(same).collect();
        let kind = run.iter().filter_map(|m| Some((m.copy_of.as_ref()?.part, m.positions.len(), m.indices.len()))).collect();
        let object = Object { placed: copy.placed.clone(), meshes: at..at + run.len() };
        out.entry((copy.placed.symbol.clone(), kind)).or_default().push(object);
        at += run.len();
    }
    out
}

/// The largest coordinate of `meshes`, infinite when one is not finite.
fn largest(meshes: &[Mesh]) -> f64 {
    let far = |m: &Mesh| {
        if m.positions.is_finite() { m.positions.reach().into_iter().flatten().fold(0.0f32, |most, v| most.max(v.abs())) } else { f32::INFINITY }
    };
    meshes.iter().filter(|m| !m.positions.is_empty()).map(|m| f64::from(far(m))).fold(0.0, f64::max)
}

/// `indices` with every triangle wound the other way when `turned`.
fn wound(indices: &[u32], turned: bool) -> Vec<u32> {
    let mut out = indices.to_vec();
    if turned {
        out.as_chunks_mut::<3>().0.iter_mut().for_each(|t| t.swap(1, 2));
    }
    out
}

/// `meshes`, which stand at `place`, in the space it is a map from.
fn shapes(meshes: &[Mesh], place: &Place) -> Option<Vec<Shape>> {
    let back = place.inverse()?;
    // A normal goes back through the transpose of the way there.
    let [a, b, c] = place.0;
    let normal = |n: &[f32; 3]| {
        let n = n.map(f64::from);
        let v = [0, 1, 2].map(|k| a[k] * n[0] + b[k] * n[1] + c[k] * n[2]);
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if len > 0.0 { v.map(|x| (x / len) as f32) } else { [0.0, 0.0, 1.0] }
    };
    let shape = |m: &Mesh| Shape {
        positions: m.positions.iter().map(|p| back.point(p.map(f64::from)).map(|v| v as f32)).collect(),
        normals: m.normals.iter().map(normal).collect(),
        uvs: m.uvs.clone(),
        indices: wound(&m.indices, place.mirrors()).into(),
    };
    Some(meshes.iter().map(shape).collect())
}

/// Whether `mesh`, whose coordinates reach `largest`, is `shape` at `place`.
fn is_copy(mesh: &Mesh, shape: &Shape, place: &Place, largest: f64) -> bool {
    let turned = place.mirrors();
    let same_triangle = |(a, b): (&[u32; 3], &[u32; 3])| if turned { [a[0], a[2], a[1]] == *b } else { a == b };
    let (own, theirs) = (mesh.indices.as_chunks::<3>(), shape.indices.as_chunks::<3>());
    let rows = Place(place.rows().map(|r| r.map(f64::from)));
    let near = off_by(largest);
    let placed = |(p, q): (&[f32; 3], &[f32; 3])| {
        let at = rows.point(q.map(f64::from));
        (0..3).all(|k| (at[k] - f64::from(p[k])).abs() <= near)
    };
    mesh.uvs == shape.uvs
        && own.0.len() == theirs.0.len()
        && own.0.iter().zip(theirs.0).all(same_triangle)
        && mesh.positions.len() == shape.positions.len()
        && mesh.positions.iter().zip(&shape.positions).all(placed)
}

/// The lists of a placed object, held so that no other list takes their address in memory.
type Lists = (Arc<Placed>, Vec<(Held<[f32; 3]>, Held<[f32; 2]>, Held<u32>)>);

/// Where the lists of the placed object `meshes` are in memory: the same for an object that did not change.
fn addresses(placed: &Arc<Placed>, meshes: &[Mesh]) -> Vec<usize> {
    let lists = meshes.iter().flat_map(|m| [m.positions.address(), m.uvs.address(), m.indices.address()]);
    std::iter::once(Arc::as_ptr(placed) as usize).chain(lists).collect()
}

/// What was found out about the objects of one [`Kind`].
#[derive(Clone, Debug)]
struct Known {
    /// The largest copy's size, and the object the source was taken from.
    size: f64,
    from: Vec<usize>,
    source: Arc<Vec<Shape>>,
    /// Whether an object, by its [`addresses`], is the source at its place.
    is_one: HashMap<Vec<usize>, (bool, Lists)>,
}

/// What was found out about some objects when they were made, for the [`Finder`] of whoever draws them.
#[derive(Clone, Debug, Default)]
pub struct Notes(BTreeMap<Kind, Arc<Known>>);

impl Notes {
    /// Look at `meshes`, whole objects in the order they will have in a scene.
    pub fn of(meshes: Vec<Mesh>) -> Notes {
        let mut finder = Finder::default();
        finder.find(&Scene3d { meshes, ..Default::default() }, WORTH_SHARING);
        Notes(finder.known)
    }

    pub fn add(&mut self, other: Notes) {
        self.0.extend(other.0);
    }

    /// Keep those of the symbols `wanted` is true for.
    pub fn keep(&mut self, wanted: impl Fn(&str) -> bool) {
        self.0.retain(|(symbol, _), _| wanted(symbol));
    }
}

/// Finds [`Copies`] and remembers what it compared: after an edit only the objects that changed are looked at again. What
/// it finds in a scene does not depend on what it saw before.
#[derive(Clone, Debug, Default)]
pub struct Finder {
    known: BTreeMap<Kind, Arc<Known>>,
}

/// Corners to compare from which it is worth sharing the work out to several threads.
const HEAVY: usize = 200_000;

impl Finder {
    /// The copies of `scene` whose sharing saves at least `worth` triangles a source ([`WORTH_SHARING`]).
    pub fn find(&mut self, scene: &Scene3d, worth: usize) -> Copies {
        let mut before = std::mem::take(&mut self.known);
        let mut found: Vec<(Arc<Vec<Shape>>, Vec<(Range<usize>, Place)>)> = Vec::new();
        for (kind, list) in objects(scene) {
            let triangles: usize = kind.1.iter().map(|(_, _, indices)| indices / 3).sum();
            let saves = |n: usize| n > 1 && (n - 1).saturating_mul(triangles) >= worth.max(1);
            if !saves(list.len()) {
                continue;
            }
            let noted = before.remove(&kind).or_else(|| scene.notes.0.get(&kind).cloned());
            let Some(known) = compared(scene, &list, noted) else { continue };
            let place = |o: &Object| o.placed.place.from_size(known.size);
            let is_one = |o: &&Object| known.is_one.get(&o.addresses(scene)).is_some_and(|(is_one, _)| *is_one);
            let copies: Vec<_> = list.iter().filter(is_one).map(|o| (o.meshes.clone(), place(o))).collect();
            if saves(copies.len()) {
                found.push((known.source.clone(), copies));
            }
            self.known.insert(kind, known);
        }
        // By where they first stand in the scene, whatever their symbols are called.
        found.sort_by_key(|(_, copies)| copies.first().map_or(0, |(m, _)| m.start));
        let mut out = Copies { of_mesh: vec![None; scene.meshes.len()], ..Default::default() };
        for (parts, copies) in found {
            let source = out.sources.len();
            out.sources.push(Source { parts, first: out.copies.len() });
            for (meshes, place) in copies {
                if let Some(slots) = out.of_mesh.get_mut(meshes.clone()) {
                    slots.fill(Some(out.copies.len()));
                }
                out.copies.push(Copy { source, meshes, place });
            }
        }
        out
    }
}

/// `list`, the objects of one kind, against the one of them a source is taken from, using what was found out `before`.
fn compared(scene: &Scene3d, list: &[Object], before: Option<Arc<Known>>) -> Option<Arc<Known>> {
    let size = list.iter().flat_map(|o| o.placed.place.lengths()).fold(0.0, f64::max);
    if !(size.is_finite() && size > 0.0) {
        return None;
    }
    let place = |o: &Object| o.placed.place.from_size(size);
    let reach: Vec<f64> = list.iter().map(|o| largest(o.parts(scene))).collect();
    // The source is taken from the copy whose rounding is the least in the shared space.
    let rounding =
        |i: &usize| reach.get(*i).zip(list.get(*i)).map_or(f64::INFINITY, |(r, o)| r / place(o).lengths().into_iter().fold(f64::INFINITY, f64::min));
    let best = (0..list.len()).min_by(|a, b| rounding(a).total_cmp(&rounding(b))).filter(|i| rounding(i).is_finite())?;
    let best = list.get(best)?;
    let from = best.addresses(scene);
    let before = before.filter(|k| k.size == size && k.from == from);
    let source = match &before {
        Some(known) => known.source.clone(),
        None => Arc::new(shapes(best.parts(scene), &place(best))?),
    };
    let mut before = before.map(|k| Arc::try_unwrap(k).map_or_else(|k| k.is_one.clone(), |k| k.is_one)).unwrap_or_default();
    let mut is_one = HashMap::with_capacity(list.len());
    let mut new = Vec::new();
    for (o, reach) in list.iter().zip(&reach) {
        let at = o.addresses(scene);
        match before.remove(&at) {
            Some(was) => drop(is_one.insert(at, was)),
            None => new.push((at, o, *reach)),
        }
    }
    let corners: usize = new.iter().flat_map(|(_, o, _)| o.parts(scene)).map(|m| m.positions.len()).sum();
    let check = |(_, o, reach): &(Vec<usize>, &Object, f64)| o.parts(scene).iter().zip(source.iter()).all(|(m, s)| is_copy(m, s, &place(o), *reach));
    let checked = crate::at_once::map(&new, corners > HEAVY, check);
    is_one.extend(new.into_iter().zip(checked).map(|((at, o, _), is_one)| (at, (is_one, o.lists(scene)))));
    Some(Arc::new(Known { size, from, source, is_one }))
}

impl Copies {
    /// The copies of `scene` whose sharing saves at least `worth` triangles a source ([`WORTH_SHARING`]).
    pub fn of(scene: &Scene3d, worth: usize) -> Copies {
        Finder::default().find(scene, worth)
    }

    /// These copies in the scene without the meshes `kept` is false for. An object is kept whole or not at all.
    pub fn among(&self, kept: &[bool]) -> Copies {
        let mut out = Copies::default();
        let mut now: Vec<usize> = Vec::with_capacity(kept.len());
        for (copy, kept) in self.of_mesh.iter().zip(kept) {
            now.push(out.of_mesh.len());
            if *kept {
                out.of_mesh.push(copy.map(|_| usize::MAX));
            }
        }
        for (s, source) in self.sources.iter().enumerate() {
            let first = out.copies.len();
            for c in self.copies.iter().filter(|c| c.source == s && kept.get(c.meshes.start) == Some(&true)) {
                let start = now.get(c.meshes.start).copied().unwrap_or(0);
                let meshes = start..start + c.meshes.len();
                if let Some(slots) = out.of_mesh.get_mut(meshes.clone()) {
                    slots.fill(Some(out.copies.len()));
                }
                out.copies.push(Copy { source: out.sources.len(), meshes, place: c.place });
            }
            if out.copies.len() > first {
                out.sources.push(Source { parts: source.parts.clone(), first });
            }
        }
        out
    }

    /// The copy mesh `mesh` of the scene belongs to, and the part of its source it is.
    pub fn of_mesh(&self, mesh: usize) -> Option<(usize, usize)> {
        let copy = self.of_mesh.get(mesh).copied().flatten()?;
        Some((copy, mesh - self.copies.get(copy)?.meshes.start))
    }

    /// The triangles that must be kept for mesh `i`, `mesh`, of the scene: none for a copy but the
    /// first of its source.
    pub fn kept_triangles(&self, i: usize, mesh: &Mesh) -> usize {
        self.kept(i, mesh.triangle_count())
    }

    /// `n` for a mesh that is kept, 0 for a further copy.
    pub fn kept(&self, i: usize, n: usize) -> usize {
        let further =
            self.of_mesh(i).is_some_and(|(copy, _)| self.copies.get(copy).and_then(|c| self.sources.get(c.source)).is_some_and(|s| s.first != copy));
        if further { 0 } else { n }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{Furnishing, MaterialRef, Paint, SymbolMesh, SymbolPart};
    use cadcraft_doc::{ArchId, ArchModel};

    /// A lopsided tetrahedron, so that no turn or mirror image of it is itself.
    fn part(shift: f32) -> SymbolPart {
        let s = shift;
        SymbolPart {
            positions: vec![[s, 0.0, 0.0], [s + 1.0, 0.1, 0.0], [s, 0.7, 0.0], [s + 0.2, 0.2, 1.3]],
            normals: vec![[0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [0.5, 0.5]],
            indices: vec![0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3],
            ..Default::default()
        }
    }

    fn placed(id: u32, at: [f64; 2], rotation: f64, size: [f64; 3], mirrored: bool) -> Furnishing {
        Furnishing { id: ArchId(id), symbol: "s".into(), at, rotation, size, mirrored, ..Default::default() }
    }

    fn model(furnishings: Vec<Furnishing>) -> ArchModel {
        let mut m = ArchModel { furnishings, ..Default::default() };
        m.symbols.insert("s".into(), SymbolMesh { parts: vec![part(0.0), part(1.5)], ..Default::default() });
        m
    }

    fn garden() -> ArchModel {
        model(vec![
            placed(0, [40.0, -3.0], 12.0, [2.7, 0.7, 1.3], false),
            placed(1, [1.0, 2.0], 0.0, [2.7, 0.7, 1.3], true),
            placed(2, [-9.0, 200.0], 77.0, [1.0, 1.4, 5.0], false),
            placed(3, [3.0, 3.0], -30.0, [5.4, 1.4, 2.6], true),
        ])
    }

    #[test]
    fn a_place_and_its_inverse_undo_each_other() {
        let p = Place([[0.0, -2.0, 0.0, 5.0], [3.0, 0.0, 0.0, -1.0], [0.0, 0.0, 0.5, 2.0]]);
        let back = p.inverse().unwrap();
        for q in [[1.0, 2.0, 3.0], [-4.0, 0.5, 0.0]] {
            let r = back.point(p.point(q));
            assert!((0..3).all(|k| (r[k] - q[k]).abs() < 1e-12), "{r:?}");
            let through = p.after(&back).point(q);
            assert!((0..3).all(|k| (through[k] - q[k]).abs() < 1e-12), "{through:?}");
        }
        assert!(!p.mirrors() && Place([[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]).mirrors());
        assert_eq!(Place([[1.0, 0.0, 0.0, 0.0], [2.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]).inverse(), None);
    }

    #[test]
    fn copies_of_a_symbol_are_found_wherever_and_however_they_stand() {
        let scene = Scene3d::build(&garden());
        let c = Copies::of(&scene, 1);
        assert_eq!((c.sources.len(), c.copies.len()), (1, 4));
        assert_eq!(c.sources[0].triangles(), 8);
        // The source at each place is the scene's own mesh, corner by corner and wound alike.
        for copy in &c.copies {
            assert_eq!(copy.meshes.len(), 2);
            for (mesh, shape) in scene.meshes[copy.meshes.clone()].iter().zip(c.sources[0].parts.iter()) {
                for (p, q) in mesh.positions.iter().zip(&shape.positions) {
                    let at = copy.place.point(q.map(f64::from));
                    assert!((0..3).all(|k| (at[k] - f64::from(p[k])).abs() < off_by(200.0)), "{at:?} {p:?}");
                }
                assert_eq!(wound(&shape.indices, copy.place.mirrors()), mesh.indices);
            }
        }
        assert_eq!(c.of_mesh(3), Some((1, 1)));
        let kept: usize = scene.meshes.iter().enumerate().map(|(i, m)| c.kept_triangles(i, m)).sum();
        assert_eq!(kept, 8);
    }

    /// What a finder saw before never shows in what it finds: moves, erased and added objects, and a new largest copy.
    #[test]
    fn a_finder_that_saw_other_scenes_finds_the_same() {
        let mut finder = Finder::default();
        let mut m = garden();
        let (mut cache, _) = crate::SceneCache::new(&m);
        for step in 0..8 {
            match step {
                1 => m.furnishings[1].at[0] += 3.0,
                2 => drop(m.furnishings.remove(0)),
                3 => m.furnishings[0].size = [9.0, 3.0, 9.0],
                4 => drop(m.push_furnishing(placed(9, [100.0, 0.0], 45.0, [1.0, 1.0, 1.0], false))),
                5 => m.furnishings.reverse(),
                6 => m.furnishings.truncate(1),
                _ => {}
            }
            cache.update(&m);
            let found = finder.find(cache.scene(), 1);
            assert_eq!(found, Copies::of(cache.scene(), 1), "step {step}");
            assert_eq!(found, finder.find(cache.scene(), 1), "step {step}, again");
        }
    }

    #[test]
    fn the_copies_among_some_meshes_are_those_objects() {
        let scene = Scene3d::build(&garden());
        let all = Copies::of(&scene, 1);
        // Without the second object.
        let kept: Vec<bool> = (0..8).map(|i| !(2..4).contains(&i)).collect();
        let some = all.among(&kept);
        assert_eq!((some.sources.len(), some.copies.len()), (1, 3));
        let places: Vec<Place> = some.copies.iter().map(|c| c.place).collect();
        assert_eq!(places, [0, 2, 3].map(|i| all.copies[i].place));
        assert_eq!((some.of_mesh(2), some.of_mesh(5), some.of_mesh(6)), (Some((1, 0)), Some((2, 1)), None));
        assert_eq!(all.among(&[true; 8]), all);
        assert_eq!(all.among(&[false; 8]), Copies::default());
    }

    #[test]
    fn a_few_triangles_are_not_worth_sharing_and_one_object_has_no_copy() {
        let scene = Scene3d::build(&garden());
        assert_eq!(Copies::of(&scene, 24).copies.len(), 4);
        assert!(Copies::of(&scene, 25).copies.is_empty());
        let one = Scene3d::build(&model(vec![placed(0, [0.0; 2], 0.0, [1.0; 3], false)]));
        assert!(Copies::of(&one, 0).copies.is_empty());
        assert_eq!(Copies::of(&one, 0).of_mesh(0), None);
    }

    #[test]
    fn an_object_that_was_changed_is_no_copy() {
        let whole = Scene3d::build(&garden());
        let changes: [fn(&mut Mesh); 4] =
            [|m| m.positions[1][0] += 0.01, |m| m.uvs[0] = [0.5, 0.0], |m| m.indices.swap(0, 1), |m| m.positions[2][1] = f32::NAN];
        for change in changes {
            let mut scene = whole.clone();
            change(&mut scene.meshes[5]);
            let c = Copies::of(&scene, 1);
            assert_eq!(c.copies.len(), 3);
            assert!(c.of_mesh(4).is_none() && c.of_mesh(5).is_none() && c.of_mesh(6).is_some());
        }
        // One that lost a part is another kind of object.
        let mut scene = whole;
        scene.meshes.remove(2);
        assert_eq!(Copies::of(&scene, 1).copies.len(), 3);
    }

    #[test]
    fn a_painted_copy_is_still_one_unless_a_picture_is_laid_on_it() {
        let mut m = garden();
        let colour = Paint { material: Some(MaterialRef::Colour([200, 30, 30])), ..Default::default() };
        m.paints.insert("furnishing/f1/0".into(), colour);
        let scene = Scene3d::build(&m);
        assert!(scene.meshes.iter().any(|x| x.material == "paint:furnishing/f1/0"));
        assert_eq!(Copies::of(&scene, 1).copies.len(), 4);
        let brick = Paint { material: Some(MaterialRef::Finish(cadcraft_doc::arch::Finish::Brick)), ..Default::default() };
        m.paints.insert("furnishing/f1/0".into(), brick);
        let c = Copies::of(&Scene3d::build(&m), 1);
        assert_eq!(c.copies.len(), 3);
        assert!(c.of_mesh(2).is_none() && c.of_mesh(3).is_none());
    }

    #[test]
    fn sharing_leaves_the_scene_as_it_was() {
        let m = garden();
        let scene = Scene3d::build(&m);
        let mut bare = scene.clone();
        bare.meshes.iter_mut().for_each(|x| x.copy_of = None);
        assert_eq!((scene.digest(), &scene.meshes), (bare.digest(), &bare.meshes));
        let mut moved = m.clone();
        moved.furnishings[2].at = [0.0, 0.0];
        let (mut cache, _) = crate::SceneCache::new(&m);
        cache.update(&moved);
        assert_eq!(Copies::of(cache.scene(), 1), Copies::of(&Scene3d::build(&moved), 1));
    }

    #[test]
    fn a_geometry_is_held_in_metres_whatever_unit_its_symbol_is_drawn_in() {
        for unit in [1.0f32, 1000.0, 39.37, 0.001] {
            let mut m = garden();
            for part in m.symbols.get_mut("s").unwrap().parts.iter_mut() {
                part.positions.iter_mut().flatten().for_each(|v| *v *= unit);
            }
            let scene = Scene3d::build(&m);
            let c = Copies::of(&scene, 1);
            assert_eq!(c.copies.len(), 4, "unit {unit}");
            // The longest copy is 5.4 m; along that axis the geometry is as long as it.
            let xs = c.sources[0].parts.iter().flat_map(|p| &p.positions).map(|p| p[0]);
            let long = xs.clone().fold(f32::MIN, f32::max) - xs.fold(f32::MAX, f32::min);
            assert!(long >= 5.39, "unit {unit}: {long}");
            let longest = c.copies.iter().flat_map(|c| c.place.lengths()).fold(0.0, f64::max);
            assert!((longest - 1.0).abs() < 1e-9, "unit {unit}: {longest}");
        }
    }
}
