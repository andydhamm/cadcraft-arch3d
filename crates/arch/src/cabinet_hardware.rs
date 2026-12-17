//! Cabinet hardware and door sets (phase 30): pulls, knobs, hinges, latches and door sets as
//! small procedural symbol meshes with a finish.
//!
//! The local axes are the ones a cabinet front uses when it places a pull symbol: x along the
//! pull and centred, y through the front with the back of the item at `+d/2` (the placer turns it
//! so the back sits on the face and the front stands proud), z up from 0 to the height.

use cadcraft_doc::arch::{SymbolMesh, SymbolPart, finish_colour, fnv1a64_hex};

/// The cabinet hardware items: id, name, folder, size (width x depth x height, metres).
pub const ITEMS: [(&str, &str, &str, [f64; 3]); 11] = [
    ("hardware:pull-bar-96", "Bar pull, 96 mm", "Pulls", [0.126, 0.035, 0.012]),
    ("hardware:pull-bar-128", "Bar pull, 128 mm", "Pulls", [0.158, 0.035, 0.012]),
    ("hardware:pull-bar-160", "Bar pull, 160 mm", "Pulls", [0.19, 0.035, 0.012]),
    ("hardware:pull-cup", "Cup pull", "Pulls", [0.096, 0.025, 0.04]),
    ("hardware:knob-round", "Round knob", "Knobs", [0.032, 0.032, 0.032]),
    ("hardware:knob-square", "Square knob", "Knobs", [0.028, 0.028, 0.028]),
    ("hardware:knob-t", "T knob", "Knobs", [0.06, 0.03, 0.012]),
    ("hardware:hinge-concealed", "Concealed hinge", "Hinges", [0.035, 0.012, 0.07]),
    ("hardware:hinge-butt", "Butt hinge", "Hinges", [0.05, 0.008, 0.05]),
    ("hardware:latch-magnetic", "Magnetic latch", "Latches", [0.04, 0.015, 0.012]),
    ("hardware:latch-roller", "Roller latch", "Latches", [0.03, 0.02, 0.02]),
];

/// The door hardware sets: id and name.
pub const DOOR_SETS: [(&str, &str); 8] = [
    ("hardware:door-passage-knob", "Passage knob set"),
    ("hardware:door-privacy-knob", "Privacy knob set"),
    ("hardware:door-entry-knob", "Entry knob set"),
    ("hardware:door-passage-lever", "Passage lever set"),
    ("hardware:door-privacy-lever", "Privacy lever set"),
    ("hardware:door-entry-lever", "Entry lever set"),
    ("hardware:door-entry-handleset", "Handleset"),
    ("hardware:door-deadbolt", "Deadbolt"),
];

/// The default size of a door set's mesh (width x depth x height), `None` for an unknown id.
pub fn door_set_size(id: &str) -> Option<[f64; 3]> {
    DOOR_SETS.iter().find(|(i, _)| *i == id)?;
    Some(if id == "hardware:door-entry-handleset" { [0.08, 0.07, 0.26] } else { [0.14, 0.07, 0.07] })
}

/// Sides of every cylinder.
const SIDES: usize = 12;
/// Largest size on any side (metres), the same bound the library settings use.
const MAX_SIZE: f64 = 5.0;

/// Collects one part's triangles.
#[derive(Default)]
struct Builder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

impl Builder {
    fn vertex(&mut self, p: [f64; 3], n: [f64; 3]) -> u32 {
        let at = self.positions.len() as u32;
        self.positions.push([p[0] as f32, p[1] as f32, p[2] as f32]);
        self.normals.push([n[0] as f32, n[1] as f32, n[2] as f32]);
        at
    }

    /// An axis-aligned box from `lo` to `hi`.
    fn boxed(&mut self, lo: [f64; 3], hi: [f64; 3]) {
        for axis in 0..3 {
            let (iu, iv) = ((axis + 1) % 3, (axis + 2) % 3);
            for up in [false, true] {
                let w = if up { hi[axis] } else { lo[axis] };
                let mut n = [0.0; 3];
                n[axis] = if up { 1.0 } else { -1.0 };
                let corners = [(lo[iu], lo[iv]), (hi[iu], lo[iv]), (hi[iu], hi[iv]), (lo[iu], hi[iv])];
                let order: [usize; 4] = if up { [0, 1, 2, 3] } else { [0, 3, 2, 1] };
                let mut ids = [0u32; 4];
                for (slot, k) in order.iter().enumerate() {
                    let mut p = [0.0; 3];
                    p[axis] = w;
                    p[iu] = corners[*k].0;
                    p[iv] = corners[*k].1;
                    ids[slot] = self.vertex(p, n);
                }
                self.indices.extend([ids[0], ids[1], ids[2], ids[0], ids[2], ids[3]]);
            }
        }
    }

    /// A 12-sided cylinder along `axis` through `centre`, from `a0` to `a1` on that axis.
    fn cylinder(&mut self, axis: usize, centre: [f64; 3], r: f64, a0: f64, a1: f64) {
        let (iu, iv) = ((axis + 1) % 3, (axis + 2) % 3);
        let ring = |k: usize, w: f64| {
            let a = std::f64::consts::TAU * (k % SIDES) as f64 / SIDES as f64;
            let mut p = centre;
            p[iu] += r * a.cos();
            p[iv] += r * a.sin();
            p[axis] = w;
            (p, a)
        };
        let normal = |a: f64| {
            let mut n = [0.0; 3];
            n[iu] = a.cos();
            n[iv] = a.sin();
            n
        };
        let mut lo = Vec::with_capacity(SIDES);
        let mut hi = Vec::with_capacity(SIDES);
        for k in 0..SIDES {
            let (p, a) = ring(k, a0);
            lo.push(self.vertex(p, normal(a)));
            let (p, a) = ring(k, a1);
            hi.push(self.vertex(p, normal(a)));
        }
        for k in 0..SIDES {
            let k1 = (k + 1) % SIDES;
            self.indices.extend([lo[k], lo[k1], hi[k1], lo[k], hi[k1], hi[k]]);
        }
        for (w, sign) in [(a1, 1.0), (a0, -1.0)] {
            let mut n = [0.0; 3];
            n[axis] = sign;
            let mut c = centre;
            c[axis] = w;
            let c = self.vertex(c, n);
            let rim: Vec<u32> = (0..SIDES).map(|k| self.vertex(ring(k, w).0, n)).collect();
            for k in 0..SIDES {
                let (a, b) = (rim[k], rim[(k + 1) % SIDES]);
                self.indices.extend(if sign > 0.0 { [c, a, b] } else { [c, b, a] });
            }
        }
    }
}

/// The shape of cabinet hardware `id` filling `size`, `None` for an unknown id.
fn shape(id: &str, [w, d, h]: [f64; 3]) -> Option<Builder> {
    let mut b = Builder::default();
    let (y0, y1) = (-d / 2.0, d / 2.0);
    match id {
        "hardware:pull-bar-96" | "hardware:pull-bar-128" | "hardware:pull-bar-160" => {
            // A bar across the front on two posts at the ends.
            let bar = (d / 2.0).min(0.012);
            b.boxed([-w / 2.0, y0, 0.0], [w / 2.0, y0 + bar, h]);
            let inset = (w / 2.0).min(0.015);
            // No wider than the inset, so a tall pull's posts stay within its length.
            let r = (h / 2.0).min(inset);
            for x in [-(w / 2.0 - inset), w / 2.0 - inset] {
                b.cylinder(1, [x, 0.0, h / 2.0], r, y0 + bar, y1);
            }
        }
        "hardware:pull-cup" => {
            // A shell: the back plate and a cup in front of it.
            let plate = (d * 0.2).min(0.004);
            b.boxed([-w / 2.0, y1 - plate, 0.0], [w / 2.0, y1, h]);
            b.boxed([-w / 2.0, y0, 0.0], [w / 2.0, y1 - plate, h * 0.7]);
        }
        "hardware:knob-round" => {
            b.cylinder(1, [0.0, 0.0, h / 2.0], w.min(h) * 0.15, 0.0, y1);
            b.cylinder(1, [0.0, 0.0, h / 2.0], w.min(h) / 2.0, y0, 0.0);
        }
        "hardware:knob-square" => {
            b.cylinder(1, [0.0, 0.0, h / 2.0], w.min(h) * 0.15, 0.0, y1);
            b.boxed([-w / 2.0, y0, 0.0], [w / 2.0, 0.0, h]);
        }
        "hardware:knob-t" => {
            b.cylinder(1, [0.0, 0.0, h / 2.0], h / 2.0, 0.0, y1);
            b.boxed([-w / 2.0, y0, 0.0], [w / 2.0, 0.0, h]);
        }
        "hardware:hinge-concealed" => {
            // The cup at the bottom and the arm reaching up from it.
            let r = (w / 2.0).min(h / 2.0);
            b.cylinder(1, [0.0, 0.0, r], r, y0, y1);
            b.boxed([-w * 0.2, y0, r], [w * 0.2, y1, h]);
        }
        "hardware:hinge-butt" => {
            // Two leaves on a pin.
            let r = d / 2.0;
            let leaf = d * 0.3;
            b.cylinder(2, [0.0, 0.0, 0.0], r, 0.0, h);
            b.boxed([-w / 2.0, y1 - leaf, 0.0], [-r, y1, h]);
            b.boxed([r, y1 - leaf, 0.0], [w / 2.0, y1, h]);
        }
        "hardware:latch-magnetic" => {
            b.boxed([-w / 2.0, 0.0, 0.0], [w / 2.0, y1, h]);
            b.boxed([-w * 0.3, y0, h * 0.1], [w * 0.3, 0.0, h * 0.9]);
        }
        "hardware:latch-roller" => {
            b.boxed([-w / 2.0, 0.0, 0.0], [w / 2.0, y1, h]);
            b.cylinder(0, [0.0, y0 / 2.0, h / 2.0], (-y0 / 2.0).min(h / 2.0), -w * 0.4, w * 0.4);
        }
        _ => return None,
    }
    Some(b)
}

/// The shape of door set `id` filling `size`: a rose on the door and a knob, lever or thumbturn.
fn door_shape(id: &str, [w, d, h]: [f64; 3]) -> Option<Builder> {
    let mut b = Builder::default();
    let (y0, y1) = (-d / 2.0, d / 2.0);
    let rose = (w.min(h) / 2.0).min(0.03);
    match id {
        "hardware:door-passage-knob" | "hardware:door-privacy-knob" | "hardware:door-entry-knob" => {
            b.cylinder(1, [0.0, 0.0, h / 2.0], rose, y1 - 0.01_f64.min(d / 3.0), y1);
            b.cylinder(1, [0.0, 0.0, h / 2.0], rose * 0.3, y0 / 2.0, y1);
            b.cylinder(1, [0.0, 0.0, h / 2.0], rose * 0.8, y0, y0 / 2.0);
        }
        "hardware:door-passage-lever" | "hardware:door-privacy-lever" | "hardware:door-entry-lever" => {
            b.cylinder(1, [0.0, 0.0, h / 2.0], rose, y1 - 0.01_f64.min(d / 3.0), y1);
            b.cylinder(1, [0.0, 0.0, h / 2.0], rose * 0.3, y0 / 2.0, y1);
            b.boxed([-rose * 0.3, y0, h / 2.0 - rose * 0.2], [w / 2.0, y0 / 2.0, h / 2.0 + rose * 0.2]);
        }
        "hardware:door-entry-handleset" => {
            b.boxed([-w / 2.0, y1 - 0.01_f64.min(d / 3.0), 0.0], [w / 2.0, y1, h]);
            b.boxed([-w * 0.12, y0, h * 0.25], [w * 0.12, y1, h * 0.8]);
            b.cylinder(1, [0.0, 0.0, h * 0.12], w * 0.18, y1 - 0.02_f64.min(d / 2.0), y1);
        }
        "hardware:door-deadbolt" => {
            b.cylinder(1, [0.0, 0.0, h / 2.0], rose, y1 - 0.01_f64.min(d / 3.0), y1);
            b.boxed([-rose * 0.5, y0, h / 2.0 - rose * 0.2], [rose * 0.5, y1, h / 2.0 + rose * 0.2]);
        }
        _ => return None,
    }
    Some(b)
}

/// The finished mesh: one part named `id`, the finish colour (linear), metallic 1, roughness 0.35.
fn finished(id: &str, finish: &str, size: [f64; 3], b: Builder) -> Option<SymbolMesh> {
    let rgb = finish_colour(finish)?;
    let lin = |c: u8| {
        let s = f32::from(c) / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    let part = SymbolPart {
        name: id.to_string(),
        positions: b.positions,
        normals: b.normals,
        indices: b.indices,
        base_color: [lin(rgb[0]), lin(rgb[1]), lin(rgb[2]), 1.0],
        metallic: 1.0,
        roughness: 0.35,
        ..Default::default()
    };
    let key = fnv1a64_hex(format!("{id}|{finish}|{size:?}").as_bytes());
    Some(SymbolMesh { key, parts: vec![part], ..Default::default() })
}

/// Whether `size` is a usable size: every side finite, positive and at most [`MAX_SIZE`].
fn size_ok(size: [f64; 3]) -> bool {
    size.iter().all(|v| v.is_finite() && *v > 0.0 && *v <= MAX_SIZE)
}

/// The mesh of cabinet hardware item `id` in `finish`, scaled to `size` (its listed size when
/// `None`). `None` for an unknown id or finish, or an unusable size.
pub fn mesh(id: &str, finish: &str, size: Option<[f64; 3]>) -> Option<SymbolMesh> {
    let listed = ITEMS.iter().find(|(i, ..)| *i == id)?.3;
    let size = size.unwrap_or(listed);
    if !size_ok(size) {
        return None;
    }
    finished(id, finish, size, shape(id, size)?)
}

/// The mesh of door set `id` in `finish` (a rose and a grip, for the icon). `None` for an unknown
/// id or finish.
pub fn door_set_mesh(id: &str, finish: &str) -> Option<SymbolMesh> {
    let size = door_set_size(id)?;
    finished(id, finish, size, door_shape(id, size)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eleven_cabinet_hardware_items_and_seven_door_sets_are_listed() {
        assert_eq!(ITEMS.len(), 11);
        assert_eq!(DOOR_SETS.len(), 8);
        let mut ids: Vec<&str> = ITEMS.iter().map(|i| i.0).chain(DOOR_SETS.iter().map(|d| d.0)).collect();
        assert!(ids.iter().all(|id| id.starts_with("hardware:")));
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 19, "ids are unique");
        // Every listed item and door set has a mesh in the satin nickel finish.
        for (id, _, _, size) in ITEMS {
            let m = mesh(id, "satin-nickel", None).expect(id);
            assert_eq!(m.parts.len(), 1);
            assert!(!m.parts[0].indices.is_empty(), "{id}");
            assert!(size.iter().all(|v| *v > 0.0));
        }
        for (id, _) in DOOR_SETS {
            let m = door_set_mesh(id, "satin-nickel").expect(id);
            assert_eq!(m.parts.len(), 1);
            assert!(!m.parts[0].indices.is_empty(), "{id}");
        }
        assert!(door_set_mesh("hardware:door-nothing", "chrome").is_none());
    }

    #[test]
    fn door_set_ids_follow_the_contract() {
        use cadcraft_doc::arch::{DoorFunction, DoorHandle};

        let ids: Vec<&str> = DOOR_SETS.iter().map(|d| d.0).collect();
        assert_eq!(
            ids,
            [
                "hardware:door-passage-knob",
                "hardware:door-privacy-knob",
                "hardware:door-entry-knob",
                "hardware:door-passage-lever",
                "hardware:door-privacy-lever",
                "hardware:door-entry-lever",
                "hardware:door-entry-handleset",
                "hardware:door-deadbolt",
            ]
        );
        // Every set but the deadbolt reads `door-<function>-<handle>`, matching its name.
        for (id, name) in DOOR_SETS.iter().filter(|d| d.0 != "hardware:door-deadbolt") {
            let words = id.strip_prefix("hardware:door-").and_then(|w| w.split_once('-'));
            let (function, handle) = words.expect(id);
            assert_eq!(DoorFunction::parse(function).map(|f| f.key()), Some(function), "{id}");
            assert_eq!(DoorHandle::parse(handle).map(|h| h.key()), Some(handle), "{id}");
            assert!(name.to_lowercase().contains(handle), "{id}: {name}");
        }
    }

    #[test]
    fn hardware_mesh_takes_finish_colour_and_size() {
        let nickel = mesh("hardware:pull-bar-128", "satin-nickel", None).expect("nickel");
        let black = mesh("hardware:pull-bar-128", "black", None).expect("black");
        let part = &nickel.parts[0];
        assert_eq!(part.name, "hardware:pull-bar-128");
        assert_eq!((part.metallic, part.roughness), (1.0, 0.35));
        assert_ne!(part.base_color, black.parts[0].base_color);
        assert!(black.parts[0].base_color[0] < part.base_color[0], "black is darker");
        // Linear: the sRGB 176 of satin nickel is darker as a linear value.
        assert!(part.base_color[0] < 176.0 / 255.0);
        // The listed size, then a given one.
        let listed = ITEMS.iter().find(|i| i.0 == "hardware:pull-bar-128").map(|i| i.3).unwrap_or_default();
        let ext = nickel.extents();
        for i in 0..3 {
            assert!((ext[i] - listed[i]).abs() < 1e-4, "axis {i}: {} vs {}", ext[i], listed[i]);
        }
        let big = mesh("hardware:pull-bar-128", "satin-nickel", Some([0.3, 0.05, 0.02])).expect("sized");
        let ext = big.extents();
        assert!(ext[0] > listed[0] && ext[1] > listed[1] && ext[2] > listed[2]);
        // Unknown id, finish or size: nothing.
        assert!(mesh("hardware:nothing", "chrome", None).is_none());
        assert!(mesh("hardware:pull-cup", "gold-leaf", None).is_none());
        assert!(mesh("hardware:pull-cup", "chrome", Some([0.0, 0.02, 0.02])).is_none());
        assert!(mesh("hardware:pull-cup", "chrome", Some([f64::NAN, 0.02, 0.02])).is_none());
    }

    #[test]
    fn bar_pull_fills_its_size_when_tall() {
        let fills = |id: &str, finish: &str, size: Option<[f64; 3]>, want: [f64; 3]| {
            let ext = mesh(id, finish, size).expect(id).extents();
            for i in 0..3 {
                assert!((ext[i] - want[i]).abs() < 1e-6, "{id} axis {i}: {} vs {}", ext[i], want[i]);
            }
        };
        let tall = [0.2, 0.012, 0.035];
        fills("hardware:pull-bar-128", "black", Some(tall), tall);
        // Narrower than two post insets.
        let narrow = [0.02, 0.03, 0.05];
        fills("hardware:pull-bar-160", "chrome", Some(narrow), narrow);
        for (id, _, _, listed) in ITEMS.into_iter().filter(|i| i.0.starts_with("hardware:pull-bar-")) {
            fills(id, "satin-nickel", None, listed);
        }
    }

    #[test]
    fn bar_pull_fills_size_at_height_boundary() {
        // At h = 2 * inset (0.03), the post radius switches from h/2 to inset.
        // The mesh must still fill the size exactly at this boundary.
        let fills = |id: &str, size: Option<[f64; 3]>, want: [f64; 3]| {
            let ext = mesh(id, "chrome", size).expect(id).extents();
            for i in 0..3 {
                assert!((ext[i] - want[i]).abs() < 1e-6, "{id} axis {i}: {} vs {}", ext[i], want[i]);
            }
        };
        // Exactly at the boundary: h = 2 * 0.015 = 0.03.
        fills("hardware:pull-bar-128", Some([0.2, 0.012, 0.03]), [0.2, 0.012, 0.03]);
        // Just below the boundary: h/2 < inset, radius = h/2.
        fills("hardware:pull-bar-96", Some([0.15, 0.012, 0.028]), [0.15, 0.012, 0.028]);
        // Just above the boundary: h/2 > inset, radius = inset.
        fills("hardware:pull-bar-160", Some([0.25, 0.012, 0.032]), [0.25, 0.012, 0.032]);
    }

    #[test]
    fn bar_pull_fills_size_at_width_boundary() {
        // At w = 2 * 0.015 = 0.03, the inset switches from w/2 to 0.015.
        // Narrower than that, inset = w/2 and posts meet at the centre.
        let fills = |id: &str, size: Option<[f64; 3]>, want: [f64; 3]| {
            let ext = mesh(id, "chrome", size).expect(id).extents();
            for i in 0..3 {
                assert!((ext[i] - want[i]).abs() < 1e-6, "{id} axis {i}: {} vs {}", ext[i], want[i]);
            }
        };
        // Exactly at the width boundary: w = 0.03.
        fills("hardware:pull-bar-128", Some([0.03, 0.012, 0.035]), [0.03, 0.012, 0.035]);
        // Narrower: inset = w/2, posts touch at the centre.
        fills("hardware:pull-bar-96", Some([0.025, 0.012, 0.035]), [0.025, 0.012, 0.035]);
        // Wider: inset = 0.015.
        fills("hardware:pull-bar-160", Some([0.1, 0.012, 0.035]), [0.1, 0.012, 0.035]);
    }

    #[test]
    fn bar_pull_rejects_out_of_range_sizes() {
        let id = "hardware:pull-bar-128";
        // Negative on any axis.
        assert!(mesh(id, "chrome", Some([-0.1, 0.012, 0.012])).is_none());
        assert!(mesh(id, "chrome", Some([0.1, -0.012, 0.012])).is_none());
        assert!(mesh(id, "chrome", Some([0.1, 0.012, -0.012])).is_none());
        // Larger than MAX_SIZE on any axis.
        assert!(mesh(id, "chrome", Some([5.1, 0.012, 0.012])).is_none());
        assert!(mesh(id, "chrome", Some([0.1, 5.1, 0.012])).is_none());
        assert!(mesh(id, "chrome", Some([0.1, 0.012, 5.1])).is_none());
        // Infinity on any axis.
        assert!(mesh(id, "chrome", Some([f64::INFINITY, 0.012, 0.012])).is_none());
        assert!(mesh(id, "chrome", Some([0.1, f64::INFINITY, 0.012])).is_none());
        assert!(mesh(id, "chrome", Some([0.1, 0.012, f64::INFINITY])).is_none());
        // Exactly MAX_SIZE is allowed.
        assert!(mesh(id, "chrome", Some([5.0, 0.012, 0.012])).is_some());
    }

    #[test]
    fn bar_pull_extremes_fill_their_size() {
        let fills = |id: &str, size: [f64; 3]| {
            let ext = mesh(id, "chrome", Some(size)).expect(id).extents();
            for i in 0..3 {
                assert!((ext[i] - size[i]).abs() < 1e-6, "{id} axis {i}: {} vs {}", ext[i], size[i]);
            }
        };
        // Very large pull.
        fills("hardware:pull-bar-160", [4.0, 0.1, 0.5]);
        // Very small pull (but above the zero threshold).
        fills("hardware:pull-bar-96", [0.05, 0.005, 0.01]);
        // Deep pull: the bar box caps at 0.012, posts fill the rest.
        fills("hardware:pull-bar-128", [0.2, 0.08, 0.04]);
    }
}
