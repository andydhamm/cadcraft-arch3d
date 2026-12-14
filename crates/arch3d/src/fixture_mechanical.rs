//! Mechanical and electrical fixture meshes (phase 30): water heaters, HVAC, panels.

use crate::Mesh;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::Fixture;

/// Mesh for a mechanical or electrical fixture. Returns `None` until the mesh is implemented.
pub fn mesh(model: &ArchModel, f: &Fixture) -> Option<Mesh> {
    let _ = (model, f);
    None
}
