//! Furnishings whose meshes are made beside the caller. A garden can hold thousands of plants with millions of
//! triangles; making them takes seconds, while the walls, floors and roofs of the house are there at once.
//!
//! [`SceneCache::update_in_steps`] brings the scene up to an edited model and leaves the models that take long for later:
//! the scene then lacks them. [`SceneCache::orders`] hands them out, one [`Order`] for each symbol, [`Order::make`] makes the
//! meshes on any thread, and [`SceneCache::take_in`] puts them in their place. An order names all its meshes are made
//! from. So what arrives after another edit still fits where the edit changed nothing, and is dropped where it did: the
//! scene never shows anything but the model it was last brought up to, and with nothing missing it is the full build.

use std::collections::BTreeMap;
use std::sync::Arc;

use cadcraft_doc::{ArchId, ArchModel};

use crate::copies::Notes;
use crate::furnishing::Shared;
use crate::incremental::{FurnishingIn, Part, SceneCache, furnishing_part};
use crate::mesh::Bounds3;
use crate::{Mesh, furnishing};

/// Corners of furnishings a window makes while it waits: a few hundredths of a second.
pub const AT_ONCE: usize = 600_000;

/// Corners from which several threads share the work.
const HEAVY: usize = 100_000;

/// How far the meshes of a furnishing are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum State {
    #[default]
    Made,
    /// They are missing, and nobody makes them yet.
    Missing,
    /// They are missing and in an [`Order`].
    Ordered,
}

pub(crate) type FurnishingPart = Part<FurnishingIn, State>;

/// How many corners the model of `i` has. One with a number that is none in it is never equal to itself, so it could not
/// arrive: it counts for nothing and is made at once.
fn corners(model: &ArchModel, i: &FurnishingIn) -> usize {
    if !i.eq(i) {
        return 0;
    }
    furnishing::symbol_for(model, &i.furnishing.symbol).map_or(0, |s| s.parts.iter().map(|p| p.positions.len()).sum())
}

/// The parts of `items`, taken from `prev` where nothing changed. With `at_once` those with a
/// model are left out when they have more corners.
pub(crate) fn parts(model: &ArchModel, prev: Vec<FurnishingPart>, items: Vec<(ArchId, FurnishingIn)>, at_once: Option<usize>) -> Vec<FurnishingPart> {
    let mut parts = crate::incremental::parts_with(prev, items, |_| (Vec::new(), State::Missing));
    let is_new = |p: &&mut FurnishingPart| p.fresh || (at_once.is_none() && p.more != State::Made);
    let mut new: Vec<&mut FurnishingPart> = parts.iter_mut().filter(is_new).collect();
    let heavy: usize = new.iter().map(|p| corners(model, &p.input)).sum();
    if at_once.is_some_and(|most| heavy > most) {
        new.retain(|p| corners(model, &p.input) == 0);
    }
    let inputs: Vec<&FurnishingIn> = new.iter().map(|p| &p.input).collect();
    let shared = Shared::default();
    let made = crate::at_once::map(&inputs, heavy > HEAVY, |i| furnishing_part(model, i, &shared));
    for (part, meshes) in new.into_iter().zip(made) {
        (part.meshes, part.more, part.fresh) = (meshes, State::Made, true);
    }
    parts
}

/// The furnishings of one symbol whose meshes are to be made.
#[derive(Debug)]
pub struct Order {
    model: Arc<ArchModel>,
    items: Vec<(ArchId, FurnishingIn)>,
    /// The corners of all of them.
    pub corners: usize,
}

/// The meshes of an [`Order`].
#[derive(Debug)]
pub struct Arrival {
    model: Arc<ArchModel>,
    items: Vec<(ArchId, FurnishingIn, Vec<Mesh>)>,
    notes: Notes,
}

impl Order {
    /// Make the meshes, on several threads when they are many. What takes long to find out about them is found out here
    /// too.
    pub fn make(&self) -> Arrival {
        let shared = Shared::default();
        let meshes = crate::at_once::map(&self.items, self.corners > HEAVY, |(_, input)| self.meshes(input, &shared));
        self.with(meshes)
    }

    fn meshes(&self, input: &FurnishingIn, shared: &Shared) -> Vec<Mesh> {
        let meshes = furnishing_part(&self.model, input, shared);
        meshes.iter().for_each(Mesh::look_over);
        meshes
    }

    fn with(&self, meshes: Vec<Vec<Mesh>>) -> Arrival {
        let notes = Notes::of(meshes.iter().flatten().cloned().collect());
        let items = self.items.iter().zip(meshes).map(|((id, input), meshes)| (*id, input.clone(), meshes)).collect();
        Arrival { model: self.model.clone(), items, notes }
    }

    /// How many furnishings it is for.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Nothing in place of the meshes, for an order that cannot even be made as boxes.
    pub fn nothing(&self) -> Arrival {
        self.with(self.items.iter().map(|_| Vec::new()).collect())
    }

    /// Boxes of their sizes in place of the meshes, for an order that could not be made.
    pub fn boxes(&self) -> Arrival {
        let one = |(_, i): &(ArchId, FurnishingIn)| {
            let floor = i.level.elevation + i.floor;
            furnishing::missing_box(&i.furnishing, floor).into_iter().collect()
        };
        self.with(self.items.iter().map(one).collect())
    }
}

/// An [`Order`] that is made one furnishing at a time, where there are no threads.
pub struct Work {
    order: Order,
    shared: Shared,
    made: Vec<Vec<Mesh>>,
}

impl Work {
    pub fn new(order: Order) -> Self {
        Work { order, shared: Shared::default(), made: Vec::new() }
    }

    /// Make the next one; the arrival when all are made.
    pub fn step(&mut self) -> Option<Arrival> {
        if let Some((_, input)) = self.order.items.get(self.made.len()) {
            self.made.push(self.order.meshes(input, &self.shared));
        }
        (self.made.len() >= self.order.items.len()).then(|| self.order.with(std::mem::take(&mut self.made)))
    }
}

impl SceneCache {
    /// How many furnishings the scene still lacks, and how many it will have.
    pub fn missing(&self) -> (usize, usize) {
        let all = self.furnishings();
        (all.iter().filter(|p| p.more != State::Made).count(), all.len())
    }

    /// What is missing and not ordered yet, those of one symbol together, the smallest orders first.
    pub fn orders(&mut self) -> Vec<Order> {
        let model = self.model().clone();
        let mut by_symbol: BTreeMap<String, Order> = BTreeMap::new();
        for p in self.furnishings_mut().iter_mut().filter(|p| p.more == State::Missing) {
            p.more = State::Ordered;
            let of = by_symbol.entry(p.input.furnishing.symbol.clone());
            let order = of.or_insert_with(|| Order { model: model.clone(), items: Vec::new(), corners: 0 });
            order.corners += corners(&model, &p.input);
            order.items.push((p.id, p.input.clone()));
        }
        let mut out: Vec<Order> = by_symbol.into_values().collect();
        out.sort_by_key(|o| o.corners);
        out
    }

    /// `orders` that nobody began are taken back: what is still wanted of them is in the next [`SceneCache::orders`], and what
    /// an edit changed is not made for nothing.
    pub fn take_back(&mut self, orders: &[Order]) {
        let items: BTreeMap<ArchId, Vec<&FurnishingIn>> = orders.iter().flat_map(|o| &o.items).fold(BTreeMap::new(), |mut all, (id, input)| {
            all.entry(*id).or_insert_with(Vec::new).push(input);
            all
        });
        for p in self.furnishings_mut().iter_mut().filter(|p| p.more == State::Ordered) {
            if items.get(&p.id).is_some_and(|all| all.contains(&&p.input)) {
                p.more = State::Missing;
            }
        }
    }

    /// Put what arrived into the scene, but for what is no longer wanted as it was ordered. Whether the scene changed.
    pub fn take_in(&mut self, arrivals: impl IntoIterator<Item = Arrival>) -> bool {
        let mut by_id: BTreeMap<ArchId, Vec<(FurnishingIn, Vec<Mesh>)>> = BTreeMap::new();
        let mut notes = Notes::default();
        for a in arrivals {
            notes.add(a.notes);
            // A symbol may have gone and come back as another one of its name.
            let as_ordered = |i: &FurnishingIn| {
                let symbol = |m: &'_ Arc<ArchModel>| m.symbols.get(&i.furnishing.symbol).map(std::ptr::from_ref);
                let same = symbol(&a.model) == symbol(self.model());
                same || a.model.symbols.get(&i.furnishing.symbol) == self.model().symbols.get(&i.furnishing.symbol)
            };
            for (id, input, meshes) in a.items.into_iter().filter(|(_, i, _)| as_ordered(i)) {
                by_id.entry(id).or_default().push((input, meshes));
            }
        }
        let mut changed = false;
        for p in self.furnishings_mut().iter_mut().filter(|p| p.more != State::Made) {
            if let Some((_, meshes)) = by_id.get(&p.id).and_then(|all| all.iter().find(|(input, _)| *input == p.input)) {
                (p.meshes, p.more) = (meshes.clone(), State::Made);
                changed = true;
            }
        }
        if changed {
            self.add_notes(notes);
            self.assemble();
        }
        changed
    }
}

/// A box around the furnishings among `parts` that are still missing.
pub(crate) fn room_for(parts: &[FurnishingPart]) -> Option<Bounds3> {
    let missing = parts.iter().filter(|p| p.more != State::Made);
    let boxes = missing.filter_map(|p| furnishing::placed_box(&p.input.furnishing, p.input.level.elevation + p.input.floor));
    boxes.map(|b| b.bounds()).reduce(|mut all, b| {
        all.extend(&b);
        all
    })
}
