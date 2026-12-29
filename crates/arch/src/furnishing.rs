//! Furnishings in the plan (phase 14): the top-down outline of a placed symbol.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Furnishing, SymbolMesh};
use cadcraft_geom::Vec2;

use crate::library::layer_for;

/// Most points a plan outline keeps before near-duplicates are merged.
const MAX_OUTLINE_POINTS: usize = 64;

/// The layer a furnishing's plan outline is drawn on.
pub fn furnishing_layer(f: &Furnishing) -> &'static str {
    layer_for(&f.category, &f.symbol_type)
}

/// The convex hull (counter-clockwise, no repeated or collinear points) of the furnishing's
/// placed symbol seen from above; a missing symbol gives the rotated size rectangle.
pub fn plan_outline(model: &ArchModel, f: &Furnishing) -> Vec<Vec2> {
    PlanOutlines::default().of(model, f)
}

/// [`plan_outline`] for many furnishings of one model. Seen from above, placing a symbol moves, turns and stretches it,
/// which keeps its hull: the points of a detailed symbol are read once, not once for each copy.
#[derive(Default)]
pub struct PlanOutlines<'a> {
    hulls: HashMap<&'a str, Arc<Hull>>,
}

impl<'a> PlanOutlines<'a> {
    /// The outline of `f`, a furnishing of `model`.
    pub fn of(&mut self, model: &'a ArchModel, f: &'a Furnishing) -> Vec<Vec2> {
        outline(model, f, &mut self.hulls)
    }
}

/// The size of a symbol and its hull seen from above, before it is placed.
type Hull = ([f64; 3], Vec<Vec2>);

/// The hulls of the symbols that are held somewhere, by where they are in memory: every plan that is drawn asks for all of
/// them again, and a detailed symbol has a hundred thousand points.
static HULLS: Mutex<BTreeMap<usize, (Weak<SymbolMesh>, Arc<Hull>)>> = Mutex::new(BTreeMap::new());

fn hull_of(symbol: &Arc<SymbolMesh>) -> Arc<Hull> {
    let at = Arc::as_ptr(symbol) as usize;
    let known = |hulls: &BTreeMap<usize, (Weak<SymbolMesh>, Arc<Hull>)>| {
        // One that is held cannot have given its place to another.
        let (of, hull) = hulls.get(&at)?;
        of.upgrade().is_some_and(|of| Arc::ptr_eq(&of, symbol)).then(|| hull.clone())
    };
    if let Some(hull) = known(&HULLS.lock().unwrap_or_else(PoisonError::into_inner)) {
        return hull;
    }
    // Not under the lock: several threads look at several symbols.
    let hull = Arc::new((symbol.extents(), symbol_hull(symbol)));
    let mut hulls = HULLS.lock().unwrap_or_else(PoisonError::into_inner);
    hulls.retain(|_, (of, _)| of.strong_count() > 0);
    hulls.insert(at, (Arc::downgrade(symbol), hull.clone()));
    hull
}

/// Find the outlines of the symbols of `model` now, where nobody waits for them: the first plan is then drawn at once.
pub fn look_over(model: &ArchModel) {
    model.symbols.all_shared().for_each(look_over_symbol);
}

/// [`look_over`] for one symbol.
pub fn look_over_symbol(symbol: &Arc<SymbolMesh>) {
    hull_of(symbol);
}

/// [`PlanOutlines::of`], with the size and the hull of the symbols met so far.
fn outline<'a>(model: &'a ArchModel, f: &'a Furnishing, hulls: &mut HashMap<&'a str, Arc<Hull>>) -> Vec<Vec2> {
    if !f.elevation.is_finite() {
        return Vec::new();
    }
    let mut pts: Vec<Vec2> = Vec::new();
    match model.symbols.shared(&f.symbol) {
        Some(sym) if sym.parts.iter().any(|p| !p.positions.is_empty()) => {
            let (ext, hull) = &**hulls.entry(f.symbol.as_str()).or_insert_with(|| hull_of(sym));
            for p in hull {
                let q = f.local_to_plan([p.x, p.y, 0.0], *ext);
                if q[0].is_finite() && q[1].is_finite() {
                    pts.push(Vec2::new(q[0], q[1]));
                }
            }
        }
        _ => {
            // What the drawing's list of packages knows of the item, else a rectangle of the size.
            let known = model.pack_item(&f.item).and_then(|(_, i)| i.size.filter(|_| i.outline.len() >= 3).map(|size| (i.outline.clone(), size)));
            let (hx, hy) = (f.size[0] / 2.0, f.size[1] / 2.0);
            // Extents equal to the size make the scale 1: the corners map to themselves.
            let (corners, ext) = known.unwrap_or_else(|| (vec![[-hx, -hy], [hx, -hy], [hx, hy], [-hx, hy]], f.size));
            for [x, y] in corners {
                let q = f.local_to_plan([x, y, 0.0], ext);
                if q[0].is_finite() && q[1].is_finite() {
                    pts.push(Vec2::new(q[0], q[1]));
                }
            }
        }
    }
    let mut hull = convex_hull(pts);
    if hull.len() > MAX_OUTLINE_POINTS {
        hull = merge_close(hull, 1e-4);
    }
    hull
}

/// The hull of a symbol seen from above, before it is placed.
fn symbol_hull(sym: &SymbolMesh) -> Vec<Vec2> {
    let points = sym.parts.iter().flat_map(|part| &part.positions);
    convex_hull(points.filter(|p| p[0].is_finite() && p[1].is_finite()).map(|p| Vec2::new(p[0].into(), p[1].into())).collect())
}

/// Andrew's monotone chain; counter-clockwise, strictly convex.
fn convex_hull(mut pts: Vec<Vec2>) -> Vec<Vec2> {
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    pts.dedup_by(|a, b| a.x == b.x && a.y == b.y);
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: Vec2, a: Vec2, b: Vec2| (a - o).cross(b - o);
    let mut hull: Vec<Vec2> = Vec::with_capacity(pts.len() * 2);
    for &p in &pts {
        while hull.len() >= 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 1e-12 {
            hull.pop();
        }
        hull.push(p);
    }
    let lower = hull.len() + 1;
    for &p in pts.iter().rev().skip(1) {
        while hull.len() >= lower && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 1e-12 {
            hull.pop();
        }
        hull.push(p);
    }
    hull.pop();
    hull
}

/// Drop points closer than `eps` to the previously kept one (and to the first).
fn merge_close(pts: Vec<Vec2>, eps: f64) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::with_capacity(pts.len());
    for p in pts {
        if out.last().is_none_or(|l| l.dist(p) >= eps) {
            out.push(p);
        }
    }
    while out.len() > 1 && out.first().zip(out.last()).is_some_and(|(a, b)| a.dist(*b) < eps) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{SymbolMesh, SymbolPart};

    /// A unit cube symbol (1 x 1 x 1, bottom-centred) under key "cube".
    fn cube_model() -> ArchModel {
        let mut positions = Vec::new();
        for z in [0.0f32, 1.0] {
            for (x, y) in [(-0.5f32, -0.5f32), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
                positions.push([x, y, z]);
            }
        }
        let part = SymbolPart { name: "cube".into(), positions, ..Default::default() };
        let mesh = SymbolMesh { key: "cube".into(), parts: vec![part], ..Default::default() };
        let mut m = ArchModel::default();
        m.symbols.insert("cube".into(), mesh);
        m
    }

    /// A symbol that becomes another one, under the same name or in the same place in memory, has another outline.
    #[test]
    fn an_outline_is_that_of_the_symbol_as_it_is() {
        let f = cube(|f| f.size = [2.0, 2.0, 1.0]);
        for wide in [1.0f32, 3.0, 5.0, 1.0] {
            let mut m = cube_model();
            let mut symbol = m.symbols.get("cube").unwrap().clone();
            symbol.parts[0].positions.push([wide, 0.0, 0.0]);
            m.symbols.insert("cube".into(), symbol);
            look_over(&m);
            let widest = |m: &ArchModel| plan_outline(m, &f).iter().map(|p| p.x).fold(f64::MIN, f64::max);
            let ext = f64::from(wide) + 0.5;
            assert!((widest(&m) - f64::from(wide) * 2.0 / ext).abs() < 1e-6, "{wide}");
            assert_eq!(widest(&m), widest(&m.clone()));
        }
    }

    fn cube(f: impl FnOnce(&mut Furnishing)) -> Furnishing {
        let mut x = Furnishing { symbol: "cube".into(), size: [1.0, 1.0, 1.0], ..Default::default() };
        f(&mut x);
        x
    }

    fn area(h: &[Vec2]) -> f64 {
        (0..h.len()).map(|i| h[i].cross(h[(i + 1) % h.len()])).sum::<f64>() / 2.0
    }

    fn span(h: &[Vec2], x: bool) -> f64 {
        let v = |p: &Vec2| if x { p.x } else { p.y };
        h.iter().map(v).fold(f64::MIN, f64::max) - h.iter().map(v).fold(f64::MAX, f64::min)
    }

    #[test]
    fn plan_outline_is_the_convex_hull_of_the_placed_mesh() {
        let m = cube_model();
        let f = cube(|f| {
            f.size = [2.0, 1.0, 1.0];
            f.at = [10.0, 5.0];
        });
        let h = plan_outline(&m, &f);
        assert_eq!(h.len(), 4);
        assert!((area(&h) - 2.0).abs() < 1e-9, "counter-clockwise, 2 x 1");
        assert!((span(&h, true) - 2.0).abs() < 1e-9 && (span(&h, false) - 1.0).abs() < 1e-9);
        let cx = h.iter().map(|p| p.x).sum::<f64>() / 4.0;
        let cy = h.iter().map(|p| p.y).sum::<f64>() / 4.0;
        assert!((cx - 10.0).abs() < 1e-9 && (cy - 5.0).abs() < 1e-9);
    }

    #[test]
    fn plan_outline_follows_rotation_and_mirror() {
        let m = cube_model();
        let f = cube(|f| {
            f.size = [2.0, 1.0, 1.0];
            f.rotation = 90.0;
        });
        let h = plan_outline(&m, &f);
        assert!((span(&h, true) - 1.0).abs() < 1e-9 && (span(&h, false) - 2.0).abs() < 1e-9);
        let h = plan_outline(&m, &cube(|f| f.rotation = 45.0));
        assert_eq!(h.len(), 4);
        let r = 0.5 * 2f64.sqrt();
        assert!(h.iter().any(|p| (p.x - r).abs() < 1e-9 && p.y.abs() < 1e-9));
        let h = plan_outline(&m, &cube(|f| f.mirrored = true));
        assert!(area(&h) > 0.99, "a mirrored outline stays counter-clockwise");
    }

    /// One hull for all copies gives what the hull of each copy's own points gives.
    #[test]
    fn copies_share_the_hull_of_their_symbol() {
        let positions: Vec<[f32; 3]> = (0..500u16)
            .map(|i| f32::from(i) * 2.4)
            .map(|a| [a.cos() * (a * 0.37).sin().abs(), a.sin() * 0.6 * (a * 0.53).cos().abs(), (a * 0.11).sin()])
            .collect();
        let mesh = SymbolMesh { key: "bush".into(), parts: vec![SymbolPart { positions, ..Default::default() }], ..Default::default() };
        let mut m = ArchModel::default();
        m.symbols.insert("bush".into(), mesh.clone());
        let copies: Vec<Furnishing> = (0..12u8)
            .map(|i| Furnishing {
                symbol: "bush".into(),
                size: [1.0 + f64::from(i) * 0.2, 0.7, 0.4],
                rotation: f64::from(i) * 37.0,
                mirrored: i % 2 == 1,
                at: [f64::from(i), -3.0],
                ..Default::default()
            })
            .collect();
        let mut outlines = PlanOutlines::default();
        for f in &copies {
            let every_point = mesh.parts[0].positions.iter().map(|p| f.local_to_plan([p[0].into(), p[1].into(), p[2].into()], mesh.extents()));
            let own = convex_hull(every_point.map(|q| Vec2::new(q[0], q[1])).collect());
            let shared = outlines.of(&m, f);
            assert_eq!(shared.len(), own.len());
            assert!(shared.iter().zip(&own).all(|(a, b)| a.dist(*b) < 1e-9));
        }
        assert_eq!(outlines.hulls.len(), 1);
    }

    #[test]
    fn a_missing_symbol_outlines_its_size() {
        let m = ArchModel::default();
        let f = Furnishing { size: [2.0, 1.0, 1.0], at: [1.0, 1.0], rotation: 90.0, ..Default::default() };
        let h = plan_outline(&m, &f);
        assert_eq!(h.len(), 4);
        assert!((area(&h) - 2.0).abs() < 1e-9);
        assert!((span(&h, true) - 1.0).abs() < 1e-9 && (span(&h, false) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn a_missing_symbol_outlines_what_its_package_said_of_it() {
        let round: Vec<[f64; 2]> = (0..16).map(|i| f64::from(i) * std::f64::consts::TAU / 16.0).map(|a| [a.cos() / 2.0, a.sin() / 2.0]).collect();
        let item = cadcraft_doc::arch::PackItem { size: Some([1.0, 1.0, 0.7]), outline: round, ..Default::default() };
        let pack = cadcraft_doc::arch::PlanPack { items: [("t".to_string(), item)].into(), ..Default::default() };
        let m = ArchModel { packs: vec![pack], ..Default::default() };
        let h = plan_outline(&m, &Furnishing { item: "t".into(), size: [2.0, 2.0, 0.7], ..Default::default() });
        assert_eq!(h.len(), 16);
        assert!((span(&h, true) - 2.0).abs() < 1e-9 && area(&h) < 3.2);
    }

    #[test]
    fn layers_follow_the_category() {
        let f = Furnishing { category: "Furniture".into(), ..Default::default() };
        assert_eq!(furnishing_layer(&f), "I-FURN");
    }

    #[test]
    fn nan_in_furnishing_fields_gives_empty_outline() {
        let m = cube_model();
        let f = cube(|f| f.at = [f64::NAN, 5.0]);
        assert!(plan_outline(&m, &f).is_empty(), "NaN in at");
        let f = cube(|f| f.size = [f64::NAN, 1.0, 1.0]);
        assert!(plan_outline(&m, &f).is_empty(), "NaN in size");
        let f = cube(|f| f.rotation = f64::NAN);
        assert!(plan_outline(&m, &f).is_empty(), "NaN in rotation");
        let f = cube(|f| f.elevation = f64::NAN);
        assert!(plan_outline(&m, &f).is_empty(), "NaN in elevation");
    }

    #[test]
    fn zero_size_furnishing_gives_empty_outline() {
        let m = cube_model();
        let f = cube(|f| f.size = [0.0, 0.0, 0.0]);
        let h = plan_outline(&m, &f);
        assert!(h.len() < 3, "zero-size furnishing should not produce a closed outline, got {} points", h.len());
    }

    #[test]
    fn collinear_vertices_produce_a_two_point_hull() {
        let mut positions = Vec::new();
        for x in [-0.5f32, -0.25, 0.0, 0.25, 0.5] {
            positions.push([x, 0.0, 0.0]);
        }
        let part = SymbolPart { name: "line".into(), positions, ..Default::default() };
        let mesh = SymbolMesh { key: "line".into(), parts: vec![part], ..Default::default() };
        let mut m = ArchModel::default();
        m.symbols.insert("line".into(), mesh);
        let f = Furnishing { symbol: "line".into(), size: [1.0, 1.0, 1.0], ..Default::default() };
        let h = plan_outline(&m, &f);
        assert_eq!(h.len(), 2, "collinear vertices should produce a 2-point hull, got {}", h.len());
    }

    #[test]
    fn multiple_symbol_parts_are_merged() {
        let mut positions1 = Vec::new();
        for (x, y) in [(-0.5f32, -0.5f32), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
            positions1.push([x, y, 0.0]);
        }
        let mut positions2 = Vec::new();
        for (x, y) in [(-0.3f32, -0.3f32), (0.3, -0.3), (0.3, 0.3), (-0.3, 0.3)] {
            positions2.push([x, y, 1.0]);
        }
        let part1 = SymbolPart { name: "bottom".into(), positions: positions1, ..Default::default() };
        let part2 = SymbolPart { name: "top".into(), positions: positions2, ..Default::default() };
        let mesh = SymbolMesh { key: "two".into(), parts: vec![part1, part2], ..Default::default() };
        let mut m = ArchModel::default();
        m.symbols.insert("two".into(), mesh);
        let f = Furnishing { symbol: "two".into(), size: [2.0, 2.0, 2.0], ..Default::default() };
        let h = plan_outline(&m, &f);
        assert!((area(&h) - 4.0).abs() < 1e-9, "hull should be the outer 2x2 square, got area {}", area(&h));
    }

    #[test]
    fn huge_coordinates_do_not_overflow() {
        let m = cube_model();
        let f = cube(|f| {
            f.at = [1e15, 1e15];
            f.size = [1e6, 1e6, 1e6];
        });
        let h = plan_outline(&m, &f);
        assert!(!h.is_empty(), "huge coordinates should still produce an outline");
        assert!(h.iter().all(|p| p.x.is_finite() && p.y.is_finite()), "all points should be finite");
    }

    #[test]
    fn empty_symbol_falls_back_to_size_rectangle() {
        let mesh = SymbolMesh { key: "empty".into(), parts: vec![], ..Default::default() };
        let mut m = ArchModel::default();
        m.symbols.insert("empty".into(), mesh);
        let f = Furnishing { symbol: "empty".into(), size: [2.0, 1.0, 1.0], ..Default::default() };
        let h = plan_outline(&m, &f);
        assert_eq!(h.len(), 4, "empty symbol should fall back to size rectangle");
        assert!((area(&h) - 2.0).abs() < 1e-9, "fallback rectangle should be 2x1");
    }

    #[test]
    fn negative_rotation_works() {
        let m = cube_model();
        let f = cube(|f| {
            f.size = [2.0, 1.0, 1.0];
            f.rotation = -90.0;
        });
        let h = plan_outline(&m, &f);
        assert!((span(&h, true) - 1.0).abs() < 1e-9 && (span(&h, false) - 2.0).abs() < 1e-9, "-90 should swap spans");
    }

    #[test]
    fn rotation_by_360_equals_zero() {
        let m = cube_model();
        let h0 = plan_outline(&m, &cube(|f| f.size = [2.0, 1.0, 1.0]));
        let h360 = plan_outline(
            &m,
            &cube(|f| {
                f.size = [2.0, 1.0, 1.0];
                f.rotation = 360.0;
            }),
        );
        assert_eq!(h0.len(), h360.len(), "360-degree rotation should produce the same point count");
        for (a, b) in h0.iter().zip(h360.iter()) {
            assert!((a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9, "360-degree rotation should equal 0");
        }
    }

    #[test]
    fn mirrored_with_rotation() {
        let m = cube_model();
        let f = cube(|f| {
            f.size = [2.0, 1.0, 1.0];
            f.rotation = 45.0;
            f.mirrored = true;
        });
        let h = plan_outline(&m, &f);
        assert_eq!(h.len(), 4, "mirrored + rotated should still produce a quadrilateral");
        assert!(area(&h) > 0.99, "outline should be counter-clockwise with positive area");
    }
}
