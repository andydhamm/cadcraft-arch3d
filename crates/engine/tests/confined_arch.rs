//! The architecture commands that name files, under the automation roots. A test binary of its
//! own: the render hook is process-wide and the first one installed stays.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cadcraft_engine::file_access::{AutomationRoots, confine};
use cadcraft_engine::{RenderHooks, RenderRequest, RenderStats, Session, set_render_hooks};
use serde_json::{Value, json};

/// A read root, a write root and a folder outside both, with links in the roots that lead out.
struct Folders {
    base: PathBuf,
    roots: Arc<AutomationRoots>,
}

impl Folders {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("cc-confined-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for dir in ["read", "write", "outside"] {
            std::fs::create_dir_all(base.join(dir)).unwrap();
        }
        let roots = AutomationRoots::new(Some(&base.join("read")), Some(&base.join("write"))).unwrap().unwrap();
        Folders { base, roots }
    }

    fn path(&self, rest: &str) -> String {
        self.base.join(rest).to_string_lossy().into_owned()
    }

    /// Ways to name `outside/<file>` from a root: outright, with `..`, through a linked file and
    /// through a linked folder.
    fn escapes(&self, root: &str, file: &str) -> Vec<String> {
        let mut all = vec![self.path(&format!("outside/{file}")), self.path(&format!("{root}/../outside/{file}"))];
        #[cfg(unix)]
        {
            let target = self.base.join("outside").join(file);
            if target.exists() {
                let link = self.base.join(root).join(format!("link-{file}"));
                let _ = std::fs::remove_file(&link);
                std::os::unix::fs::symlink(&target, &link).unwrap();
                all.push(link.to_string_lossy().into_owned());
            }
            let folder = self.base.join(root).join("way-out");
            let _ = std::fs::remove_file(&folder);
            std::os::unix::fs::symlink(self.base.join("outside"), &folder).unwrap();
            all.push(self.path(&format!("{root}/way-out/{file}")));
        }
        all
    }

    fn run(&self, s: &mut Session, command: &str, params: &Value) -> Result<Value, String> {
        confine(Some(&self.roots), || s.execute(command, params).map_err(|e| e.to_string()))
    }

    fn rejected(&self, s: &mut Session, command: &str, params: &Value) {
        match self.run(s, command, params) {
            Ok(v) => panic!("{command} {params} ran: {v}"),
            Err(e) => assert!(e.contains("automation path rejected"), "{command} {params}: {e}"),
        }
    }

    /// `command` runs on a file inside a root and on none outside them.
    fn reads(&self, s: &mut Session, command: &str, file: &str, text: &[u8], params: impl Fn(&str) -> Value) {
        std::fs::write(self.base.join("outside").join(file), text).unwrap();
        std::fs::write(self.base.join("read").join(file), text).unwrap();
        for path in self.escapes("read", file) {
            self.rejected(s, command, &params(&path));
        }
        let inside = params(&self.path(&format!("read/{file}")));
        if let Err(e) = self.run(s, command, &inside) {
            panic!("{command} {inside}: {e}");
        }
    }
}

impl Drop for Folders {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn session() -> Session {
    let mut s = Session::new();
    s.new_drawing(true);
    s
}

/// A 1 x 1 Radiance picture.
fn hdr() -> Vec<u8> {
    let mut bytes = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 1\n".to_vec();
    bytes.extend([128, 128, 128, 129]);
    bytes
}

#[test]
fn backdrop_reads_its_hdr_file_inside_the_roots_only() {
    let f = Folders::new("backdrop");
    f.reads(&mut session(), "backdrop", "sky.hdr", &hdr(), |p| json!({"kind": "hdri", "path": p}));
}

/// `look` takes no file: a backdrop or a path among its keys is refused as unknown.
#[test]
fn look_runs_and_takes_no_file() {
    let f = Folders::new("look");
    let mut s = session();
    f.run(&mut s, "look", &json!({"sky": true})).unwrap();
    for key in ["backdrop", "file", "out"] {
        let mut params = serde_json::Map::new();
        params.insert(key.to_string(), json!(f.path("outside/x")));
        assert!(f.run(&mut s, "look", &Value::Object(params)).unwrap_err().contains("is not a parameter"), "{key}");
    }
}

#[test]
fn terrain_reads_its_csv_inside_the_roots_only() {
    let f = Folders::new("terrain");
    f.reads(
        &mut session(),
        "terrain",
        "ground.csv",
        b"1,1,0.5\n2,2,0.7\n",
        |p| json!({"boundary": [[0, 0], [10, 0], [10, 10], [0, 10]], "elevation": 0.0, "csv": p}),
    );
}

#[test]
fn plant_species_reads_its_file_inside_the_roots_only() {
    let f = Folders::new("species");
    let species = json!([{"name": "Test Shrub", "form": "shrub", "crown": "sphere", "matureHeight": 2.0,
        "matureSpread": 1.5, "plantedHeight": 0.5, "yearsToMature": 5.0}]);
    f.reads(&mut session(), "plant.species", "species.json", species.to_string().as_bytes(), |p| json!({"path": p}));
}

const IES: &str = "IESNA:LM-63-2002\nTILT=NONE\n1 1000 1 3 1 1 2 0 0 0\n1 1 10\n0 45 90\n0\n100 80 0\n";

#[test]
fn light_fixtures_read_ies_files_inside_the_roots_only() {
    let f = Folders::new("ies");
    let mut s = session();
    f.reads(&mut s, "lightfixture", "lamp.ies", IES.as_bytes(), |p| json!({"at": [1.0, 1.0], "ies": p}));
    f.reads(&mut s, "lightfixture.edit", "lamp.ies", IES.as_bytes(), |p| json!({"id": "lf0", "ies": p}));
    // The grid form reads the same parameter.
    f.run(&mut s, "wall", &json!({"points": [[0, 0], [4, 0], [4, 3], [0, 3], [0, 0]]})).unwrap();
    f.run(&mut s, "roomdetect", &json!({})).unwrap();
    for path in f.escapes("read", "lamp.ies") {
        f.rejected(&mut s, "lightfixture", &json!({"room": "r0", "ies": path}));
    }
}

/// `illuminance` takes no file; the `path` in its parameters is the path tracer.
#[test]
fn illuminance_runs_confined() {
    let f = Folders::new("illuminance");
    f.run(&mut session(), "illuminance", &json!({"at": [1.0, 1.0, 0.0]})).unwrap();
}

/// `library` only searches what the server already has; adding a folder stays refused.
#[test]
fn library_searches_confined_but_adds_no_folder() {
    let f = Folders::new("library");
    let mut s = session();
    f.run(&mut s, "library", &json!({"text": "chair"})).unwrap();
    for (command, params) in
        [("library.install", json!({"path": f.path("read")})), ("library.local", json!({"path": f.path("read"), "license": "CC0-1.0"}))]
    {
        assert!(f.run(&mut s, command, &params).unwrap_err().contains("automation command refused"), "{command}");
    }
}

/// Writes a small picture wherever it is told to, as a renderer would.
fn fake_render(req: &RenderRequest) -> Result<Value, String> {
    if let Some(out) = &req.out {
        let png = cadcraft_io::png::encode_rgba8(1, 1, &[0, 0, 0, 255]).map_err(|e| e.to_string())?;
        std::fs::write(out, png).map_err(|e| e.to_string())?;
    }
    Ok(json!({}))
}

fn stats() -> RenderStats {
    RenderStats::default()
}

fn renderer() -> Session {
    set_render_hooks(RenderHooks::new(fake_render, stats));
    let mut s = session();
    s.execute("wall", &json!({"points": [[0, 0], [4, 0]]})).unwrap();
    s
}

/// Nothing may appear outside the roots.
fn nothing_outside(f: &Folders, kept: &[&str]) {
    let found: Vec<String> =
        std::fs::read_dir(f.base.join("outside")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(found.iter().all(|n| kept.contains(&n.as_str())), "{found:?}");
}

#[test]
fn render_writes_inside_the_write_root_only() {
    let f = Folders::new("render");
    let mut s = renderer();
    std::fs::write(f.base.join("outside/a.png"), b"kept").unwrap();
    let inside = f.path("write/a.png");
    for path in f.escapes("write", "a.png") {
        f.rejected(&mut s, "render", &json!({"path": path}));
        f.rejected(&mut s, "render", &json!({"path": inside, "pfm": path}));
        f.rejected(&mut s, "render", &json!({"pfm": path}));
    }
    // The read root grants no writes.
    f.rejected(&mut s, "render", &json!({"path": f.path("read/a.png")}));
    // A snapshot's name is made from `out`, and may itself be a link leading out.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(f.base.join("outside/a.png"), f.base.join("write/a-spp1.png")).unwrap();
        f.rejected(&mut s, "render", &json!({"path": inside, "snapshots": [1]}));
    }
    assert_eq!(std::fs::read(f.base.join("outside/a.png")).unwrap(), b"kept");
    nothing_outside(&f, &["a.png"]);
    f.run(&mut s, "render", &json!({"path": inside})).unwrap();
    f.run(&mut s, "render", &json!({})).unwrap();
}

#[test]
fn render_ladder_writes_inside_the_write_root_only() {
    let f = Folders::new("ladder");
    let mut s = renderer();
    s.execute("camera", &json!({"name": "front", "azimuth": 30, "elevation": 20, "distance": 12})).unwrap();
    for folder in f.escapes("write", "rungs") {
        f.rejected(&mut s, "render.ladder", &json!({"camera": "front", "path": folder}));
    }
    nothing_outside(&f, &[]);
    // Any one of its files may be a link leading out, and then none is written.
    #[cfg(unix)]
    for name in ["rung-7.png", "ladder.png"] {
        let folder = f.base.join("write").join(name.replace('.', "-"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(f.base.join("outside").join(name), b"kept").unwrap();
        std::os::unix::fs::symlink(f.base.join("outside").join(name), folder.join(name)).unwrap();
        f.rejected(&mut s, "render.ladder", &json!({"camera": "front", "path": folder.to_string_lossy()}));
        assert_eq!(std::fs::read(f.base.join("outside").join(name)).unwrap(), b"kept");
        assert!(!folder.join("rung-0.png").exists(), "{name}");
    }
    f.run(&mut s, "render.ladder", &json!({"camera": "front", "path": f.path("write/ok")})).unwrap();
}

#[test]
fn sunstudy_writes_inside_the_write_root_only() {
    let f = Folders::new("sunstudy");
    let mut s = renderer();
    s.execute("site", &json!({"latitude": 51.05, "trueNorth": 0})).unwrap();
    let study = |out: &str| json!({"date": "2026-06-21", "from": "12:00", "to": "13:00", "step": "1h", "path": out});
    for prefix in f.escapes("write", "day") {
        f.rejected(&mut s, "sunstudy", &study(&prefix));
    }
    nothing_outside(&f, &[]);
    // A later frame that is a link leading out stops the study before its first.
    #[cfg(unix)]
    {
        std::fs::write(f.base.join("outside/late.png"), b"kept").unwrap();
        std::os::unix::fs::symlink(f.base.join("outside/late.png"), f.base.join("write/day-1300.png")).unwrap();
        f.rejected(&mut s, "sunstudy", &study(&f.path("write/day")));
        assert!(!f.base.join("write/day-1200.png").exists());
        assert_eq!(std::fs::read(f.base.join("outside/late.png")).unwrap(), b"kept");
    }
    f.run(&mut s, "sunstudy", &study(&f.path("write/ok"))).unwrap();
}
