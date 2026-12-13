//! Plumbing fixture meshes (phase 30): sinks, faucets, tub fillers, shower valves.

use crate::Mesh;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::Fixture;

/// Mesh for a plumbing fixture. Returns `None` until the mesh is implemented.
pub fn mesh(model: &ArchModel, f: &Fixture) -> Option<Mesh> {
    let _ = (model, f);
    None
}
