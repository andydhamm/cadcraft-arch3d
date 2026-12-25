//! A cabinet's counter: its run's counter when it owns the run, else a lone counter.

use cadcraft_arch::casework_corner::merged_outline_of;
use cadcraft_arch::casework_layout::CounterRun;
use cadcraft_arch::countertop::CounterKey;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::Cabinet;

use crate::Mesh;
use crate::casework::{cabinet_floor, level_elevation, push_box, run_counter};

/// The counter meshes of `c`: the counter of its run when it owns the run (the cabinet with the
/// lowest u), a lone counter for a counter cabinet in no run, and nothing for a cabinet a custom
/// countertop claims.
pub fn counter_meshes(model: &ArchModel, c: &Cabinet, runs: &[CounterRun]) -> Vec<Mesh> {
    let mut meshes = Vec::new();
    // A counter that runs round a corner is one polygon: the cabinet that owns it builds the one mesh.
    // Only a run's owner can build a counter, so only it asks (the merge costs a pass over the model).
    if runs.iter().any(|r| r.owner == c.id)
        && let Some(o) = merged_outline_of(model, c)
    {
        if o.key == Some(CounterKey::Auto(c.id)) {
            let floor = cabinet_floor(model, c);
            let mut counter = Mesh::new("counter", c.id);
            counter.level_elevation = level_elevation(model, c.level);
            counter.push_prism_with_holes(&o.ring, &o.holes, floor + o.top - o.thickness, floor + o.top);
            if !counter.indices.is_empty() {
                meshes.push(counter);
            }
        }
        return meshes;
    }
    let level_z = cabinet_floor(model, c) + c.elevation;
    let run = runs.iter().find(|r| r.cabinets.contains(&c.id));
    match run {
        Some(run) => {
            if run.owner == c.id
                && let Some(counter) = run_counter(model, run)
            {
                meshes.push(counter);
            }
        }
        None if c.counter && !cadcraft_arch::countertop::claimed_cabinets(model).contains(&c.id) => {
            let mut counter = Mesh::new("counter", c.id);
            push_box(
                &mut counter,
                c.position,
                c.rotation,
                -c.width / 2.0,
                c.width / 2.0,
                0.0,
                c.depth + c.counter_overhang,
                level_z + c.height,
                level_z + c.height + c.counter_thickness,
            );
            if !counter.indices.is_empty() {
                meshes.push(counter);
            }
        }
        None => {}
    }
    meshes
}
