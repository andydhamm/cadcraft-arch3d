//! `arch.inspect {materials: true}`: the material specs stored in the drawing.

use cadcraft_doc::arch::{ArchModel, MaterialSpec};
use serde_json::{Map as JsonMap, Value, json};

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// A material spec as command replies spell it: every colour `#rrggbb`, the grout as
/// `{width, colour}`. Storage (user catalog files, the drawing) keeps the serde form.
pub(crate) fn spec_json(m: &MaterialSpec) -> Value {
    let pattern = m.pattern.as_ref().map(|p| {
        json!({
            "shape": p.shape.key(),
            "layout": p.layout.key(),
            "tile": p.tile,
            "colours": p.colours.iter().map(|c| hex(*c)).collect::<Vec<_>>(),
            "grout": { "width": p.grout_width, "colour": hex(p.grout_colour) },
        })
    });
    let mut out = json!({
        "class": m.class,
        "colour": hex(m.colour),
        "texture": m.texture,
        "size": m.size,
        "roughness": m.roughness,
        "metalness": m.metalness,
        "transparency": m.transparency,
        "pattern": pattern,
    });
    if m.glow > 0.0 {
        out["glow"] = json!(m.glow);
    }
    for (kind, key) in m.maps.entries() {
        if let Some(key) = key {
            out[kind] = json!(key);
        }
    }
    if m.maps.normal_map.is_some() {
        out["normalStyle"] = json!(if m.maps.normal_down { "directx" } else { "opengl" });
    }
    if m.maps.grain_up {
        out["grain"] = json!("up");
    }
    out
}

fn row(id: &str, m: &MaterialSpec) -> Value {
    let mut out = spec_json(m);
    out["id"] = json!(id);
    out["name"] = json!(m.name);
    out
}

/// Add `materials` (every spec in the drawing, in id order) when the parameters ask for it.
pub(crate) fn inspect_materials(model: &ArchModel, p: &Value, out: &mut JsonMap<String, Value>) {
    if !p.get("materials").and_then(Value::as_bool).unwrap_or(false) {
        return;
    }
    let rows: Vec<Value> = model.materials.iter().map(|(id, m)| row(id, m)).collect();
    out.insert("materials".to_string(), Value::Array(rows));
}
