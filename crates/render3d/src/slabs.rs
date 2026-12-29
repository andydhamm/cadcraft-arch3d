//! The geometry on the card, in slabs of a few megabytes that are never written again. A scene names the lists its
//! meshes are made of; what is on the card already for the scene before is used again, so after an edit only the meshes
//! that changed are sent. A slab can be made on any thread.

use std::collections::HashMap;
use std::sync::Arc;

use cadcraft_arch3d::Held;
use cadcraft_arch3d::copies::Shape;

use crate::faults::{Fault, Filled, Watch};
use crate::types::Mesh;

/// Bytes a slab takes about; a larger mesh has one of its own.
pub(crate) const SLAB: u64 = 8 << 20;
/// A slab with less than this share of it in use is given up, and what is left of it sent again.
const WORTH: f64 = 0.5;
/// So many slabs may be small ones, as single edits leave them; past it they are put together.
const SMALL_ONES: usize = 64;

/// Bytes of a vertex: position, normal and texture coordinates.
const VERTEX: u64 = 32;

/// The lists of one mesh.
#[derive(Clone, Debug)]
pub(crate) struct Lists {
    positions: Held<[f32; 3]>,
    normals: Held<[f32; 3]>,
    uvs: Held<[f32; 2]>,
    indices: Held<u32>,
}

/// Where in memory the lists of a mesh are: the same for a mesh that did not change.
pub(crate) type Key = [usize; 4];

impl Lists {
    pub fn of_mesh(m: &Mesh) -> Self {
        Lists { positions: m.positions.clone(), normals: m.normals.clone(), uvs: m.uvs.clone(), indices: m.indices.clone() }
    }

    pub fn of_shape(s: &Shape) -> Self {
        Lists { positions: s.positions.clone(), normals: s.normals.clone(), uvs: s.uvs.clone(), indices: s.indices.clone() }
    }

    pub fn key(&self) -> Key {
        [self.positions.address(), self.normals.address(), self.uvs.address(), self.indices.address()]
    }

    /// Bytes they take on the card.
    pub fn bytes(&self) -> u64 {
        self.positions.len() as u64 * VERTEX + self.indices.len() as u64 * 4
    }

    pub fn corners(&self) -> u32 {
        self.positions.len() as u32
    }

    /// The box around the corners, as `[min, max]`.
    pub fn reach(&self) -> [[f32; 3]; 2] {
        self.positions.reach()
    }
}

/// Some meshes on the card, their vertices interleaved: position, normal, texture coordinates.
#[derive(Debug)]
pub(crate) struct Slab {
    pub(crate) vertices: wgpu::Buffer,
    pub(crate) indices: wgpu::Buffer,
    bytes: u64,
}

/// Where a mesh is in its slab.
#[derive(Clone, Debug)]
pub(crate) struct Spot {
    pub slab: Arc<Slab>,
    pub first_index: u32,
    pub index_count: u32,
    /// The lists it was made from: while they are held nothing else takes their address.
    pub lists: Lists,
}

/// Put `all` into one slab.
pub(crate) fn make(device: &wgpu::Device, all: Vec<Lists>) -> Result<Vec<Spot>, Fault> {
    let mut vertices: Vec<f32> = Vec::with_capacity(all.iter().map(|l| l.positions.len() * 8).sum());
    let mut indices: Vec<u32> = Vec::with_capacity(all.iter().map(|l| l.indices.len()).sum());
    let mut places = Vec::with_capacity(all.len());
    for l in all {
        let first = indices.len() as u32;
        push(&l, &mut vertices, &mut indices);
        places.push((l, first, indices.len() as u32 - first));
    }
    let watch = Watch::on(device);
    let buffer = |label, contents: &[u8], usage| device.filled(&wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage });
    // Some backends take no empty buffer.
    let or_one = |bytes: &'static [u8], len: usize| (len == 0).then_some(bytes);
    let slab = Slab {
        vertices: buffer(
            "render3d vertex buffer",
            or_one(&[0; 32], vertices.len()).unwrap_or(bytemuck::cast_slice(&vertices)),
            wgpu::BufferUsages::VERTEX,
        ),
        indices: buffer("render3d index buffer", or_one(&[0; 4], indices.len()).unwrap_or(bytemuck::cast_slice(&indices)), wgpu::BufferUsages::INDEX),
        bytes: (vertices.len() + indices.len()) as u64 * 4,
    };
    if let Some(fault) = watch.end() {
        return Err(fault);
    }
    let slab = Arc::new(slab);
    Ok(places.into_iter().map(|(lists, first_index, index_count)| Spot { slab: slab.clone(), first_index, index_count, lists }).collect())
}

/// Slabs that are made at a time where a frame waits for them.
pub(crate) const AT_ONCE: usize = 4;

/// Have the card take what was written for it, and wait until it has. What it is written into first is a part of the little
/// memory the processor and the card share: a program that holds much of it leaves none for the path tracer's device, whose
/// pictures then take ten times as long.
pub(crate) fn send(device: &wgpu::Device, queue: &wgpu::Queue) {
    queue.submit([]);
    let _ = device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(5)) });
}

/// Append a mesh. Triangles that point past its vertices are dropped instead of reading another mesh's.
fn push(l: &Lists, vertices: &mut Vec<f32>, indices: &mut Vec<u32>) {
    let base = (vertices.len() / 8) as u32;
    for (i, position) in l.positions.iter().enumerate() {
        vertices.extend_from_slice(position);
        vertices.extend_from_slice(&l.normals.get(i).copied().unwrap_or([0.0, 0.0, 1.0]));
        vertices.extend_from_slice(&l.uvs.get(i).copied().unwrap_or([0.0, 0.0]));
    }
    let n = l.positions.len() as u32;
    for tri in l.indices.chunks_exact(3).filter(|t| t.iter().all(|&i| i < n)) {
        indices.extend(tri.iter().map(|&i| i + base));
    }
}

/// `all` in groups of about [`SLAB`] bytes, in their order.
pub(crate) fn in_slabs(all: Vec<Lists>) -> Vec<Vec<Lists>> {
    let mut out: Vec<Vec<Lists>> = Vec::new();
    let mut room = 0;
    for l in all {
        let bytes = l.bytes();
        match out.last_mut().filter(|_| bytes <= room) {
            Some(last) => last.push(l),
            None => {
                out.push(vec![l]);
                room = SLAB;
            }
        }
        room = room.saturating_sub(bytes);
    }
    out
}

/// What is on the card.
#[derive(Debug, Default)]
pub(crate) struct Stock(HashMap<Key, Spot>);

impl Stock {
    pub fn get(&self, key: &Key) -> Option<&Spot> {
        self.0.get(key)
    }

    pub fn add(&mut self, spots: Vec<Spot>) {
        self.0.extend(spots.into_iter().map(|s| (s.lists.key(), s)));
    }

    /// Keep what is among `wanted` and in a slab that is worth it; the others' memory is free once no frame uses it.
    pub fn keep(&mut self, wanted: &HashMap<Key, Lists>) {
        self.0.retain(|k, _| wanted.contains_key(k));
        let mut used: HashMap<*const Slab, u64> = HashMap::new();
        for s in self.0.values() {
            *used.entry(Arc::as_ptr(&s.slab)).or_default() += s.lists.bytes();
        }
        let small = |b: &Slab| b.bytes < SLAB / 8;
        let small_ones = self.0.values().filter(|s| small(&s.slab)).map(|s| Arc::as_ptr(&s.slab)).collect::<std::collections::HashSet<_>>();
        let too_many = small_ones.len() > SMALL_ONES;
        self.0.retain(|_, s| {
            let used = used.get(&Arc::as_ptr(&s.slab)).copied().unwrap_or(0);
            used as f64 >= s.slab.bytes as f64 * WORTH && !(too_many && small(&s.slab))
        });
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The slabs in use, and the bytes they take.
    #[cfg(test)]
    pub fn size(&self) -> (usize, u64) {
        let slabs: HashMap<_, _> = self.0.values().map(|s| (Arc::as_ptr(&s.slab), s.slab.bytes)).collect();
        (slabs.len(), slabs.values().sum())
    }
}
