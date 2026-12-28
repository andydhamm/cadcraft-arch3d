//! Random edits: the list of the canvas, kept as the canvas keeps it, against full builds; picks and snaps with
//! warm caches against a drawing with no object in common; views and 3D against fresh ones.
#![allow(clippy::unwrap_used, clippy::panic)]
use std::collections::BTreeMap;
use std::sync::Arc;

use cadcraft_engine::cmd::file::{IoHooks, set_io};
use cadcraft_engine::doc::geom::{Bounds2, Vec2};
use cadcraft_engine::doc::{Drawing, EntityStore, Handle, Space};
use cadcraft_engine::{Input, Session, select, snap};
use cadcraft_render::{DisplayList, Options, Updated, build, rebuild_changed};
use serde_json::{Value, json};

struct Rng(u64);
impl Rng {
    fn n(&mut self, k: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % k.max(1)
    }
    fn f(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * (self.n(1000) as f64) / 1000.0
    }
    fn p(&mut self) -> [f64; 2] {
        [(self.f(-5.0, 16.0) * 4.0).round() / 4.0, (self.f(-5.0, 14.0) * 4.0).round() / 4.0]
    }
}

fn hooks() {
    cadcraft_io::dwg_worker::allow_in_process();
    set_io(IoHooks {
        read: |b, name| cadcraft_io::read(b, name).map_err(|e| e.to_string()),
        write: |d, name| cadcraft_io::write(d, name).map_err(|e| e.to_string()),
        plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
    });
}

fn house(s: &mut Session) {
    let mut r = |id: &str, p: Value| {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"));
    };
    r("new", json!({ "metric": true }));
    let outline = json!([[0, 0], [10, 0], [10, 8], [0, 8]]);
    r("wall", json!({ "points": outline, "closed": true, "thickness": 0.2 }));
    r("wall", json!({ "points": [[5, 0], [5, 8]], "thickness": 0.1 }));
    r("door", json!({ "wall": "w4", "offset": 3.0, "width": 0.9 }));
    r("window", json!({ "wall": "w0", "offset": 2.5, "width": 1.2 }));
    r("roomdetect", json!({}));
    r("dimauto", json!({}));
    r("level", json!({ "name": "Upper", "elevation": 3.0 }));
    r("wall", json!({ "points": outline, "closed": true, "thickness": 0.2, "level": "Upper" }));
    r("level.show", json!({ "level": 0 }));
    r("line", json!({ "points": [[-3, -3], [13, -3], [13, 11]] }));
    r("text", json!({ "at": [1, -2], "height": 0.3, "text": "North street" }));
    r("planview", json!({ "name": "Ground", "level": 0 }));
    r("planview", json!({ "name": "Up", "level": 1 }));
    r("elevation", json!({ "side": "south", "name": "South", "at": [0, 20], "scale": 50 }));
}

struct Canvas {
    list: DisplayList,
    doc: Arc<Drawing>,
    opts: Options,
    uid: u64,
    regens: u64,
}

fn same(got: &DisplayList, want: &DisplayList) -> bool {
    let whole = got.prims == want.prims && got.verts == want.verts && got.tris == want.tris && got.images == want.images;
    whole && got.bounds == want.bounds && (got.truncated, got.undashed) == (want.truncated, want.undashed)
}

fn opts(r: &mut Rng) -> Options {
    let view =
        [None, Some(Bounds2::new(Vec2::new(-20.0, -20.0), Vec2::new(40.0, 40.0))), Some(Bounds2::new(Vec2::new(1.0, 1.0), Vec2::new(6.0, 5.0)))]
            [r.n(3)];
    Options {
        tolerance: 0.005,
        min_dash: 0.01,
        view_height: 40.0,
        on_screen: true,
        transparency: true,
        lineweights: true,
        view,
        ..Options::default()
    }
}

/// The same drawing with none of its objects or blocks at the same address.
fn apart(d: &Drawing) -> Drawing {
    let mut o = d.clone();
    let again = |s: &EntityStore| {
        let mut n = EntityStore::new();
        s.iter().for_each(|e| n.push((**e).clone()));
        n
    };
    o.model = again(&d.model);
    let blocks: Vec<(String, _)> = d
        .blocks
        .iter()
        .map(|(k, b)| {
            let mut b2 = (**b).clone();
            b2.entities = again(&b.entities);
            (k.clone(), Arc::new(b2))
        })
        .collect();
    for (k, b) in blocks {
        o.blocks.insert(k.as_str().into(), b);
    }
    o
}

fn ids(d: &Drawing, kind: &str, r: &mut Rng) -> Option<String> {
    let v: Vec<String> = d.arch.objects().into_iter().filter(|(k, _)| *k == kind).map(|(_, i)| i.0.to_string()).collect();
    let p = match kind {
        "wall" => "w",
        "opening" => "o",
        "room" => "r",
        "roof" => "rf",
        _ => "",
    };
    (!v.is_empty()).then(|| format!("{p}{}", v[r.n(v.len())]))
}

fn step(s: &mut Session, r: &mut Rng, xref: &str) -> String {
    let d = s.state().unwrap().doc.clone();
    let hs: Vec<String> = d.model.handles().into_iter().map(|h: Handle| h.hex()).collect();
    let h = |r: &mut Rng| hs.get(r.n(hs.len())).cloned().unwrap_or_default();
    let w = ids(&d, "wall", r).unwrap_or_default();
    let o = ids(&d, "opening", r).unwrap_or_default();
    let rm = ids(&d, "room", r).unwrap_or_default();
    let layers: Vec<String> = d.layers.iter().map(|l| l.name.clone()).collect();
    let layer = layers[r.n(layers.len())].clone();
    let pv: Vec<String> = vec!["Ground".into(), "Up".into(), "Electrical".into(), "Reflected Ceiling".into()];
    let (a, b) = (r.p(), r.p());
    let lvl = r.n(2);
    let (id, p): (&str, Value) = match r.n(62) {
        0..=3 => ("line", json!({ "points": [a, b] })),
        4 => ("circle", json!({ "center": a, "radius": r.f(0.1, 2.0) })),
        5 => ("text", json!({ "at": a, "height": 0.3, "text": "abc" })),
        6 | 7 => ("move", json!({ "handles": [h(r)], "delta": [0.5, 0.25] })),
        8 => ("copy", json!({ "handles": [h(r)], "delta": [1.0, 0.5] })),
        9 | 10 => ("erase", json!({ "handles": [h(r)] })),
        11 => ("chprop", json!({ "handles": [h(r)], "color": r.n(8) })),
        12 | 13 => ("wall", json!({ "points": [a, b], "thickness": 0.1, "level": lvl })),
        14 => ("wall.edit", json!({ "id": w, "thickness": r.f(0.05, 0.4) })),
        15 | 16 => ("arch.wall.move", json!({ "id": w, "distance": r.f(-0.5, 0.5) })),
        17 => ("arch.wall.stretch", json!({ "id": w, "end": "end", "to": a })),
        18 => ("wall.delete", json!({ "id": w })),
        19 | 20 => ("window", json!({ "wall": w, "offset": r.f(1.0, 7.0), "width": 0.8 })),
        21 => ("door", json!({ "wall": w, "offset": r.f(1.0, 7.0), "width": 0.8 })),
        22 => ("arch.opening.move", json!({ "id": o, "offset": r.f(0.6, 7.0) })),
        23 => ("opening.edit", json!({ "id": o, "width": r.f(0.5, 1.5) })),
        24 => ("opening.delete", json!({ "id": o })),
        25 => ("room.edit", json!({ "id": rm, "name": format!("R{}", r.n(5)) })),
        26 => ("roomdetect", json!({})),
        27 => ("dimauto", json!({})),
        28 | 29 => ("level.show", json!({ "level": lvl })),
        30 | 31 => ("planview.open", json!({ "name": pv[r.n(4)] })),
        32 => ("planview.close", json!({ "name": pv[r.n(4)] })),
        33 => ("planview.edit", json!({ "name": pv[r.n(2)], "layers": { "rules": [{ "pattern": layer, "on": r.n(2) == 0 }] } })),
        34 => ("layer.set", json!({ "name": layer, "color": r.n(8) })),
        35 => ("layer.set", json!({ "name": layer, "on": r.n(2) == 0 })),
        36 => ("layer.set", json!({ "name": layer, "frozen": r.n(2) == 0 })),
        37 => ("layer.current", json!({ "name": layer })),
        38 => ("layiso", json!({ "handles": [h(r)] })),
        39 => ("layuniso", json!({})),
        40 => ("layerp", json!({})),
        41..=44 => ("undo", json!({ "count": 1 + r.n(3) })),
        45 | 46 => ("redo", json!({ "count": 1 + r.n(2) })),
        47 => ("roofauto", json!({ "pitch": 3 + r.n(6) })),
        48 => ("fixture", json!({ "kind": "sink", "at": a })),
        49 => ("plant", json!({ "species": "Sugar Maple", "at": a, "age": 4 })),
        50 => ("block", json!({ "name": format!("B{}", r.n(2)), "handles": [h(r), h(r)], "base": a })),
        51 => ("insert", json!({ "name": format!("B{}", r.n(2)), "at": b })),
        52 => ("xattach", json!({ "path": xref, "at": a })),
        53 => ("-xref", json!({ "option": (["reload", "unload", "detach"])[r.n(3)], "names": "*" })),
        54 => ("mirror", json!({ "handles": [h(r)], "p1": a, "p2": b, "erase": r.n(2) == 0 })),
        55 => ("purge", json!({})),
        56 => ("dimlinear", json!({ "p1": a, "p2": b, "at": [a[0], b[1] + 1.0] })),
        57 => ("level.delete", json!({ "level": 1 })),
        58 => ("draworder", json!({ "handles": [h(r)], "option": "front" })),
        59 => ("room.delete", json!({ "id": rm })),
        60 => ("sheet", json!({ "name": format!("A{}", r.n(4)), "views": [{ "view": pv[r.n(2)], "scale": 100 }] })),
        _ => {
            // Another drawing, with house parts of its own.
            s.active = r.n(s.docs.len());
            return format!("drawing {}", s.active);
        }
    };
    let ok = s.execute(id, &p);
    format!(
        "{id} {p} -> {}",
        match ok {
            Ok(_) => "ok".into(),
            Err(e) => format!("ERR {e}"),
        }
    )
}

struct Stats(BTreeMap<String, usize>);

fn check(s: &Session, c: &mut Option<Canvas>, r: &mut Rng, st: &mut Stats) -> Result<(), String> {
    let state = s.state().unwrap();
    if state.space != Space::Model {
        return Ok(());
    }
    let doc = s.shown_doc().unwrap();
    let mut done = Updated::No;
    if let Some(c) = c.as_mut().filter(|c| c.uid == state.uid && c.regens == state.regens) {
        done = rebuild_changed(&mut c.list, &c.doc, &doc, &state.space, &c.opts, 40.0);
        if done != Updated::No {
            c.doc = doc.clone();
        }
    }
    *st.0.entry(format!("{done:?}")).or_default() += 1;
    if done == Updated::No {
        let o = opts(r);
        *c = Some(Canvas { list: build(&doc, &state.space, &o), doc: doc.clone(), opts: o, uid: state.uid, regens: state.regens });
    }
    let c = c.as_ref().unwrap();
    let fresh_doc = apart(&doc);
    let want = build(&fresh_doc, &state.space, &c.opts);
    if !same(&c.list, &want) {
        return Err(format!("the plan is stale ({done:?})"));
    }
    // Picks and snaps with the caches the session has against none.
    let frozen: Vec<String> = Vec::new();
    for _ in 0..6 {
        let p = r.p();
        let p = Vec2::new(p[0], p[1]);
        let (x, y) = (select::pick_all_in(&doc, &Space::Model, &frozen, p, 0.4), select::pick_all_in(&fresh_doc, &Space::Model, &frozen, p, 0.4));
        if x != y {
            return Err(format!("pick at {p:?}: {x:?} / {y:?}"));
        }
        let sn = |d: &Drawing| {
            snap::osnap_all(d, &Space::Model, p, 0.5, 0x3fff, None, false).iter().map(|h| (h.point, h.mode, h.name)).collect::<Vec<_>>()
        };
        let (x, y) = (sn(&doc), sn(&fresh_doc));
        if x != y {
            return Err(format!("snap at {p:?}: {x:?} / {y:?}"));
        }
    }
    let q = r.p();
    let bx = Bounds2::new(Vec2::new(q[0], q[1]), Vec2::new(q[0] + 4.0, q[1] + 3.0));
    for crossing in [true, false] {
        let (x, y) = (select::select_window(&doc, &Space::Model, bx, crossing), select::select_window(&fresh_doc, &Space::Model, bx, crossing));
        if x != y {
            return Err(format!("window {bx:?}: {x:?} / {y:?}"));
        }
    }
    Ok(())
}

fn views(s: &Session) -> Result<(), String> {
    let d = &s.state().unwrap().doc;
    if d.arch.views.is_empty() {
        return Ok(());
    }
    let mut m = d.arch.clone();
    let rev = d.arch_revision;
    for v in m.views.iter_mut() {
        v.generated = None;
    }
    cadcraft_arch3d::views::refresh(&mut m, rev);
    for (a, b) in d.arch.views.iter().zip(&m.views) {
        if a.is_stale(rev) || format!("{:?}", a.generated) != format!("{:?}", b.generated) {
            return Err(format!("view {} is stale", a.name));
        }
    }
    Ok(())
}

fn scene(s: &mut Session) -> Result<(), String> {
    let Ok(warm) = s.execute("build3d", &json!({ "incremental": true, "digest": true })) else { return Ok(()) };
    let mut f = Session::empty();
    f.open_drawing((*s.state().unwrap().doc).clone(), "x", None);
    let cold = f.execute("build3d", &json!({ "digest": true })).unwrap();
    for k in ["meshes", "triangles", "bounds", "floors", "ceilings", "roofs", "openings", "parts", "digest"] {
        if warm[k] != cold[k] {
            return Err(format!("3D {k}: {} / {}", warm[k], cold[k]));
        }
    }
    Ok(())
}

fn round(seed: u64, steps: usize, xref: &str) -> Result<Stats, String> {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut s = Session::new();
    house(&mut s);
    if r.n(3) == 0 {
        house(&mut s);
    }
    let mut st = Stats(BTreeMap::new());
    let mut c = None;
    let mut log = Vec::new();
    for i in 0..steps {
        if r.n(9) == 0 {
            // A tool of the house, or LINE, with a check after every click, ended either way.
            let id = ["wall", "line", "window", "laywalk", "move"][r.n(5)];
            log.push(format!("tool {id}"));
            if s.start(id).is_ok() {
                for _ in 0..1 + r.n(5) {
                    let p = r.p();
                    let handles: Vec<Handle> = s.state().unwrap().doc.model.handles();
                    let input = match r.n(6) {
                        0 => Input::Enter,
                        1 => Input::Pick(handles.get(r.n(handles.len())).copied().into_iter().collect()),
                        2 => Input::Keyword(["U", "Undo", "S", "Single"][r.n(4)].into()),
                        _ => Input::Point(Vec2::new(p[0], p[1])),
                    };
                    log.push(format!("  {input:?}"));
                    let _ = s.input(input);
                    check(&s, &mut c, &mut r, &mut st).map_err(|e| format!("seed {seed} step {i}: {e}\n{}", log.join("\n")))?;
                    if s.running.is_none() {
                        break;
                    }
                }
                if s.running.is_some() {
                    let _ = s.input(if r.n(2) == 0 { Input::Cancel } else { Input::Enter });
                }
                s.cancel();
            }
        } else {
            let said = step(&mut s, &mut r, xref);
            *st.0.entry(if said.contains("ERR") { "refused".into() } else { "done".into() }).or_default() += 1;
            log.push(said);
        }
        let all = check(&s, &mut c, &mut r, &mut st).and_then(|()| views(&s)).and_then(|()| if i % 8 == 7 { scene(&mut s) } else { Ok(()) });
        all.map_err(|e| format!("seed {seed} step {i}: {e}\n{}", log.join("\n")))?;
    }
    Ok(st)
}

#[test]
fn random_edits_leave_nothing_stale() {
    hooks();
    let dir = std::env::temp_dir().join(format!("cadcraft-random-edits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("site.dxf");
    {
        let mut s = Session::new();
        house(&mut s);
        s.execute("circle", &json!({ "center": [3, 3], "radius": 2.0 })).unwrap();
        std::fs::write(&path, cadcraft_io::write(s.doc().unwrap(), &path).unwrap()).unwrap();
    }
    let steps = 40;
    let mut all: BTreeMap<String, usize> = BTreeMap::new();
    let mut bad = 0;
    std::thread::scope(|sc| {
        let hs: Vec<_> = (1..5u64)
            .map(|seed| {
                let p = path.to_string_lossy().to_string();
                sc.spawn(move || {
                    hooks();
                    round(seed, steps, &p)
                })
            })
            .collect();
        for h in hs {
            match h.join() {
                Ok(Ok(st)) => st.0.into_iter().for_each(|(k, v)| *all.entry(k).or_default() += v),
                Ok(Err(e)) => {
                    bad += 1;
                    eprintln!("FAIL {e}\n")
                }
                Err(_) => {
                    bad += 1;
                    eprintln!("a round panicked")
                }
            }
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(bad, 0);
}
