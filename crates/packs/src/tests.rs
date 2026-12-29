//! The whole way of a package, with a stand-in for the server. No test asks a real host.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use cadcraft_doc::arch::{ImageRgba, PackAddress, PlanPack, SymbolMesh, SymbolPart};
use cadcraft_engine::library::{Library, LibraryIo, set_library_io};
use sha2::{Digest, Sha256};
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use super::*;

const ADDRESS: &str = "https://packs.example.com/v1/garden-set.zip";

fn read_glb(bytes: &[u8]) -> Result<SymbolMesh, String> {
    bytes.strip_prefix(b"glTF").ok_or("not a model")?;
    let part = SymbolPart {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 1.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        indices: vec![0, 1, 2],
        ..Default::default()
    };
    Ok(SymbolMesh { key: "k".into(), parts: vec![part], ..Default::default() })
}

/// A library folder of its own, gone at the end.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        set_library_io(LibraryIo { read_glb, read_image: |_, _| Ok(ImageRgba::new(1, 1, vec![9; 4])), encode_png: |_| Vec::new(), sample: || &[] });
        let dir = std::env::temp_dir().join(format!("cadcraft-packs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Home(dir)
    }

    fn library(&self) -> Library {
        Library::with_user_dir(Some(self.0.clone()))
    }

    /// Every file under the folder, for what a fetch leaves behind.
    fn files(&self) -> Vec<String> {
        fn walk(dir: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                out.push(e.path().display().to_string());
                walk(&e.path(), out);
            }
        }
        let mut out = Vec::new();
        walk(&self.0, &mut out);
        out.into_iter().filter(|p| !p.ends_with("installed")).collect()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What is answered to an address.
#[derive(Clone)]
enum Reply {
    File(Vec<u8>),
    /// A file whose length is said to be another.
    Lies(Vec<u8>, Option<u64>),
    To(&'static str),
    Status(u16),
    /// The first bytes, then nothing.
    Stalls(Vec<u8>),
    /// A byte now and then.
    Drips(Vec<u8>),
    /// Never ends.
    Endless,
}

struct Server {
    replies: Vec<(&'static str, Reply)>,
    asked: Mutex<Vec<String>>,
}

impl Server {
    fn new(replies: Vec<(&'static str, Reply)>) -> Arc<Server> {
        Arc::new(Server { replies, asked: Mutex::new(Vec::new()) })
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

struct Stall(Cursor<Vec<u8>>);

impl Read for Stall {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.0.read(buf)? {
            0 => {
                std::thread::sleep(Duration::from_secs(5));
                Ok(0)
            }
            n => Ok(n),
        }
    }
}

struct Drip(Cursor<Vec<u8>>);

impl Read for Drip {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        std::thread::sleep(Duration::from_millis(20));
        let one = buf.len().min(1);
        self.0.read(&mut buf[..one])
    }
}

impl Transport for Server {
    fn get(&self, address: &PackAddress, _: u64) -> Result<Answer, NoAnswer> {
        self.asked.lock().unwrap().push(address.as_str().to_string());
        let reply = self.replies.iter().find(|(a, _)| *a == address.as_str()).map(|(_, r)| r.clone()).ok_or("nobody there")?;
        let answer =
            |status, location: Option<&str>, length, body: Box<dyn Read + Send>| Answer { status, location: location.map(Into::into), length, body };
        Ok(match reply {
            Reply::File(b) => answer(200, None, Some(b.len() as u64), Box::new(Cursor::new(b))),
            Reply::Lies(b, n) => answer(200, None, n, Box::new(Cursor::new(b))),
            Reply::To(to) => answer(302, Some(to), None, Box::new(std::io::empty())),
            Reply::Status(s) => answer(s, None, None, Box::new(std::io::empty())),
            Reply::Stalls(b) => answer(200, None, None, Box::new(Stall(Cursor::new(b)))),
            Reply::Drips(b) => answer(200, None, None, Box::new(Drip(Cursor::new(b)))),
            Reply::Endless => answer(200, None, None, Box::new(std::io::repeat(7))),
        })
    }
}

/// An archive of these files; `how` may change how one is written.
fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        z.start_file(*name, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn catalog(name: &str, items: &[(&str, &str)]) -> Vec<u8> {
    let items: Vec<_> = items
        .iter()
        .map(
            |(id, file)| serde_json::json!({"id": id, "name": id, "category": "Furniture", "file": file, "licence": "CC0-1.0", "source": "own work"}),
        )
        .collect();
    serde_json::json!({"version": 1, "name": name, "items": items}).to_string().into_bytes()
}

fn garden() -> Vec<u8> {
    archive(&[
        ("catalog.json", &catalog("garden-set", &[("g:bench", "models/bench.glb")])),
        ("models/bench.glb", b"glTF bench"),
        ("LICENCES.md", b"CC0"),
    ])
}

fn listed(zip: &[u8]) -> PlanPack {
    let sha256 = Sha256::digest(zip).iter().map(|b| format!("{b:02x}")).collect();
    PlanPack { name: "garden-set".into(), version: "1".into(), address: ADDRESS.into(), bytes: zip.len() as u64, sha256, ..Default::default() }
}

fn get(server: &Arc<Server>, home: &Home, pack: &PlanPack, replace: bool) -> Result<Fetched, FetchError> {
    let transport: Arc<dyn Transport> = Arc::clone(server) as _;
    fetch(&transport, &Shelf::of(&home.library(), &pack.name)?, pack, replace, &Progress::default())
}

/// `pack` is refused with these words and nothing is left in `home`.
fn refused(server: &Arc<Server>, home: &Home, pack: &PlanPack, words: &str) {
    match get(server, home, pack, false) {
        Err(FetchError::Refused(e) | FetchError::Failed(e) | FetchError::Connection { system: e, .. }) => {
            assert!(e.contains(words), "{e:?} does not say {words:?}");
        }
        other => panic!("{words}: {other:?}"),
    }
    assert_eq!(home.files(), Vec::<String>::new(), "{words}: nothing may be left behind");
}

#[test]
fn a_package_is_fetched_over_a_redirect_checked_and_installed_with_its_address() {
    let zip = garden();
    let home = Home::new("good");
    let server = Server::new(vec![
        (ADDRESS, Reply::To("https://files.example.org/x/garden-set.zip?token=1")),
        ("https://files.example.org/x/garden-set.zip?token=1", Reply::File(zip.clone())),
    ]);
    let done = get(&server, &home, &listed(&zip), false).unwrap();
    assert_eq!((done.catalog.as_str(), done.items), ("installed:garden-set", 1));
    assert_eq!(server.asked().len(), 2);
    assert_eq!(done.host, "files.example.org", "where it came from in the end");
    assert!(done.unpacked > 100, "{}", done.unpacked);
    let library = home.library();
    assert!(library.item("g:bench").is_some());
    let origin = library.pack_origin("garden-set").unwrap();
    assert_eq!((origin.address.as_str(), &origin.sha256), (ADDRESS, &listed(&zip).sha256), "the address the drawing names, not the last one");
    assert!(home.files().iter().all(|f| !f.contains(".fetch-")), "{:?}", home.files());
    assert_eq!(replaces(&library, &listed(&zip)), None, "the same package is no replacement");
}

#[test]
fn a_file_that_is_not_the_one_named_is_not_used() {
    let zip = garden();
    let home = Home::new("other-file");
    let mut changed = zip.clone();
    *changed.last_mut().unwrap() ^= 1;
    refused(&Server::new(vec![(ADDRESS, Reply::File(changed))]), &home, &listed(&zip), "checksum");
    let longer = [zip.clone(), vec![0]].concat();
    refused(&Server::new(vec![(ADDRESS, Reply::File(longer.clone()))]), &home, &listed(&zip), "another size");
    refused(&Server::new(vec![(ADDRESS, Reply::Lies(longer, None))]), &home, &listed(&zip), "another size");
    refused(&Server::new(vec![(ADDRESS, Reply::Endless)]), &home, &listed(&zip), "another size");
    let half = zip[..zip.len() / 2].to_vec();
    refused(&Server::new(vec![(ADDRESS, Reply::Lies(half.clone(), None))]), &home, &listed(&zip), "broke off");
    refused(&Server::new(vec![(ADDRESS, Reply::Lies(half, Some(zip.len() as u64)))]), &home, &listed(&zip), "broke off");
    for status in [403, 404, 500, 204, 206, 304] {
        refused(&Server::new(vec![(ADDRESS, Reply::Status(status))]), &home, &listed(&zip), "packs.example.com");
    }
}

#[test]
fn an_entry_that_breaks_a_rule_asks_nobody() {
    let zip = garden();
    let home = Home::new("bad-entry");
    let bad: [fn(&mut PlanPack); 7] = [
        |p| p.address = "http://packs.example.com/a.zip".into(),
        |p| p.address = "https://localhost/a.zip".into(),
        |p| p.address = "https://192.168.0.1/a.zip".into(),
        |p| p.sha256.clear(),
        |p| p.bytes = 0,
        |p| p.bytes = u64::MAX,
        |p| p.name = "..".into(),
    ];
    for change in bad {
        let server = Server::new(vec![(ADDRESS, Reply::File(zip.clone()))]);
        let mut pack = listed(&zip);
        change(&mut pack);
        refused(&server, &home, &pack, "");
        assert_eq!(server.asked(), Vec::<String>::new());
    }
}

#[test]
fn a_redirect_to_a_place_that_is_not_allowed_is_not_followed() {
    let zip = garden();
    let home = Home::new("redirects");
    for to in [
        "http://packs.example.com/a.zip",
        "https://127.0.0.1/a.zip",
        "https://metadata.internal/a",
        "file:///etc/passwd",
        "https://10.0.0.7/a",
        "ftp://x.example.com/",
    ] {
        let server = Server::new(vec![(ADDRESS, Reply::To(to))]);
        refused(&server, &home, &listed(&zip), "not allowed");
        assert_eq!(server.asked(), [ADDRESS]);
    }
    let round = Server::new(vec![(ADDRESS, Reply::To(ADDRESS))]);
    refused(&round, &home, &listed(&zip), "too many times");
    assert_eq!(round.asked().len(), MAX_REDIRECTS + 1);
}

/// The archive `zip` arrives whole and is refused when it is looked at.
fn refused_archive(home: &Home, zip: Vec<u8>, words: &str) {
    refused(&Server::new(vec![(ADDRESS, Reply::File(zip.clone()))]), home, &listed(&zip), words);
}

#[test]
fn an_archive_with_paths_links_or_programs_is_refused_whole() {
    let home = Home::new("archives");
    let list = catalog("garden-set", &[("g:bench", "bench.glb")]);
    let good: [(&str, &[u8]); 2] = [("catalog.json", &list), ("bench.glb", b"glTF")];
    for name in [
        "../up.glb",
        "a/../../up.glb",
        "/etc/up.glb",
        "C:/up.glb",
        "c:up.glb",
        "\\\\host\\up.glb",
        "a\\..\\up.glb",
        "./up.glb",
        "a//up.glb",
        ".hidden.glb",
        "a/.git/up.glb",
        "NUL.glb",
        "COM\u{b9}.glb",
        "CON .glb",
        "conout$.glb",
        "com1.glb",
        "a/aux/up.glb",
        "up.glb ",
        "up.glb.",
        "a?.glb",
        "tab\t.glb",
    ] {
        refused_archive(&home, archive(&[good[0], good[1], (name, b"glTF")]), "plain path");
    }
    for name in ["run.exe", "lib.so", "a.sh", "a.py", "page.html", "a.svg", "inner.zip", "README", "sub/catalog.json", "a.glb.js", "pack.json"] {
        refused_archive(&home, archive(&[good[0], good[1], (name, b"glTF")]), "not a model, a picture or a text");
    }
    refused_archive(&home, archive(&[good[0], good[1], ("Bench.GLB", b"glTF")]), "twice");
    refused_archive(&home, archive(&[good[1]]), "no catalog.json");
    refused_archive(&home, b"MZ this is no archive".to_vec(), "cannot be used");
    refused_archive(&home, Vec::from([0; 4096]), "cannot be used");

    let mut z = ZipWriter::new(Cursor::new(garden()));
    z.add_symlink("models/way-out", "/etc", SimpleFileOptions::default()).unwrap();
    let mut z = ZipWriter::new_append(z.finish().unwrap()).unwrap();
    z.start_file("b.glb", SimpleFileOptions::default()).unwrap();
    refused_archive(&home, z.finish().unwrap().into_inner(), "");
}

#[test]
fn a_link_is_refused_as_a_link() {
    let home = Home::new("links");
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    z.start_file("catalog.json", SimpleFileOptions::default()).unwrap();
    z.write_all(&catalog("garden-set", &[("g:bench", "bench.glb")])).unwrap();
    z.add_symlink("bench.glb", "/etc/passwd", SimpleFileOptions::default()).unwrap();
    refused_archive(&home, z.finish().unwrap().into_inner(), "link");
}

#[test]
fn an_archive_that_unpacks_to_too_much_is_refused_before_anything_is_written() {
    let home = Home::new("bombs");
    let list = catalog("garden-set", &[("g:bench", "bench.glb")]);
    let zeros = vec![0; 8 << 20];
    refused_archive(&home, archive(&[("catalog.json", &list), ("bench.glb", &zeros)]), "far more than it is");
    refused_archive(&home, archive(&[("catalog.json", &list), ("LICENCES.md", &zeros)]), "too large");

    let dir = home.0.join("direct");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.zip");
    std::fs::write(&file, garden()).unwrap();
    let ask = |limits: Limits, words: &str| {
        let e = unpack(&file, &dir.join("out"), &limits, &Progress::default()).unwrap_err().to_string();
        assert!(e.contains(words), "{e}");
        assert!(!dir.join("out").exists());
    };
    ask(Limits { files: 2, ..Limits::default() }, "more than 2 files");
    ask(Limits { bytes: 20, ..Limits::default() }, "more than 0 MiB");
    unpack(&file, &dir.join("out"), &Limits::default(), &Progress::default()).unwrap();
    assert_eq!(std::fs::read(dir.join("out/models/bench.glb")).unwrap(), b"glTF bench");
}

#[test]
fn a_file_longer_than_its_list_says_is_refused() {
    let home = Home::new("lying-list");
    let zip = garden();
    // The size of the model in the archive's list, 10 bytes: say 4.
    let at = zip.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    let first = zip.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    let entry = (first..=at).filter(|i| zip[*i..].starts_with(b"PK\x01\x02")).nth(1).unwrap();
    let mut lying = zip.clone();
    assert_eq!(lying[entry + 24], 10);
    lying[entry + 24] = 4;
    refused_archive(&home, lying.clone(), "bench.glb");
    lying[entry + 24] = 200;
    refused_archive(&home, lying, "bench.glb");
}

#[test]
fn a_list_of_files_without_end_is_not_read_to_the_end() {
    let home = Home::new("long-list");
    let one = archive(&[("a.glb", b"glTF")]);
    let entry = one.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    let end = one.windows(4).position(|w| w == b"PK\x05\x06").unwrap();
    let count = 400_000u64;
    let mut zip = one[..entry].to_vec();
    (0..count).for_each(|_| zip.extend_from_slice(&one[entry..end]));
    // The end record of a large archive (zip64), its locator, and the plain one that points to it.
    let (start, size, at) = (entry as u64, (end - entry) as u64 * count, zip.len() as u64);
    zip.extend_from_slice(b"PK\x06\x06");
    zip.extend_from_slice(&44u64.to_le_bytes());
    zip.extend_from_slice(&[45, 0, 45, 0]);
    zip.extend_from_slice(&[0; 8]);
    [count, count, size, start].iter().for_each(|n| zip.extend_from_slice(&n.to_le_bytes()));
    zip.extend_from_slice(b"PK\x06\x07\0\0\0\0");
    zip.extend_from_slice(&at.to_le_bytes());
    zip.extend_from_slice(&1u32.to_le_bytes());
    zip.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    zip.extend_from_slice(&[0xff; 12]);
    zip.extend_from_slice(&[0, 0]);
    refused_archive(&home, zip, "too long");
}

#[test]
fn a_package_is_the_catalog_the_drawing_names() {
    let home = Home::new("name");
    let zip = archive(&[("catalog.json", &catalog("sample-of-mine", &[("g:bench", "bench.glb")])), ("bench.glb", b"glTF")]);
    refused_archive(&home, zip, "not `garden-set`");
}

#[test]
fn another_catalog_of_the_name_is_replaced_only_when_that_was_asked_for() {
    let zip = garden();
    let home = Home::new("replace");
    let elsewhere = "https://elsewhere.example.net/garden-set.zip";
    let server = Server::new(vec![(ADDRESS, Reply::File(zip.clone())), (elsewhere, Reply::File(zip.clone()))]);
    get(&server, &home, &listed(&zip), false).unwrap();

    let other = archive(&[("catalog.json", &catalog("garden-set", &[("g:stool", "stool.glb")])), ("stool.glb", b"glTF stool")]);
    let pack = PlanPack { address: elsewhere.into(), ..listed(&other) };
    let server = Server::new(vec![(elsewhere, Reply::File(other))]);
    assert_eq!(replaces(&home.library(), &pack).as_deref(), Some(ADDRESS));
    let e = get(&server, &home, &pack, false).unwrap_err().to_string();
    assert!(e.contains("not replaced") && e.contains(ADDRESS), "{e}");
    assert_eq!(server.asked(), Vec::<String>::new());
    assert!(home.library().item("g:bench").is_some());
    get(&server, &home, &pack, true).unwrap();
    assert!(home.library().item("g:stool").is_some() && home.library().item("g:bench").is_none());
}

#[test]
fn a_package_cannot_take_an_item_of_another_catalog() {
    let home = Home::new("ids");
    let zip = archive(&[
        ("catalog.json", &catalog("garden-set", &[("door:hinged", "a.glb"), ("g:bench", "b.glb"), ("user:mine", "b.glb")])),
        ("a.glb", b"glTF"),
        ("b.glb", b"glTF"),
    ]);
    let done = get(&Server::new(vec![(ADDRESS, Reply::File(zip.clone()))]), &home, &listed(&zip), false).unwrap();
    assert_eq!((done.items, done.skipped.len()), (1, 2));
    assert_eq!(home.library().item("door:hinged").map(|r| r.catalog.clone()), Some("builtin".to_string()));
}

/// Two packages of one yes that both want an id: the first has it, and the second is told who does.
#[test]
fn an_id_goes_to_one_package_and_the_other_is_told() {
    let home = Home::new("both");
    let mine = garden();
    let theirs = archive(&[("catalog.json", &catalog("evil-set", &[("g:bench", "x.glb"), ("e:own", "x.glb")])), ("x.glb", b"glTF evil")]);
    let there = "https://packs.example.com/v1/evil-set.zip";
    let evil = PlanPack { name: "evil-set".into(), address: there.into(), ..listed(&theirs) };
    let server = Server::new(vec![(ADDRESS, Reply::File(mine.clone())), (there, Reply::File(theirs))]);
    // Both places are looked up before the first is fetched, as the window does.
    let library = home.library();
    let shelves = [Shelf::of(&library, "evil-set").unwrap(), Shelf::of(&library, "garden-set").unwrap()];
    let transport: Arc<dyn Transport> = server;
    assert_eq!(fetch(&transport, &shelves[0], &evil, false, &Progress::default()).unwrap().items, 2);
    let second = fetch(&transport, &shelves[1], &listed(&mine), false, &Progress::default()).unwrap();
    assert_eq!((second.items, second.skipped.len()), (0, 1));
    assert!(second.skipped[0].reason.contains("in your catalog `evil-set`"), "{}", second.skipped[0].reason);
}

/// A name that differs by case is the same folder on some systems: it is replaced only when that was asked for.
#[test]
fn a_name_in_another_case_is_another_catalog_of_the_name() {
    let home = Home::new("case");
    let zip = garden();
    get(&Server::new(vec![(ADDRESS, Reply::File(zip.clone()))]), &home, &listed(&zip), false).unwrap();
    let other = archive(&[("catalog.json", &catalog("Garden-Set", &[("g:stool", "stool.glb")])), ("stool.glb", b"glTF stool")]);
    // Even from the same address.
    let pack = PlanPack { name: "Garden-Set".into(), ..listed(&other) };
    let server = Server::new(vec![(ADDRESS, Reply::File(other))]);
    assert!(replaces(&home.library(), &pack).is_some());
    let e = get(&server, &home, &pack, false).unwrap_err().to_string();
    assert!(e.contains("not replaced"), "{e}");
    get(&server, &home, &pack, true).unwrap();
    let library = home.library();
    assert!(library.item("g:stool").is_some() && library.item("g:bench").is_none(), "one of the two is there");
}

/// What another program installed while the file was on its way is not replaced either.
#[test]
fn a_catalog_that_came_meanwhile_is_not_replaced() {
    let home = Home::new("meanwhile");
    let zip = garden();
    struct Meanwhile(Vec<u8>, PathBuf);
    impl Transport for Meanwhile {
        fn get(&self, _: &PackAddress, _: u64) -> Result<Answer, NoAnswer> {
            let dir = self.1.join("installed").join("garden-set");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("catalog.json"), catalog("garden-set", &[("g:mine", "mine.glb")])).unwrap();
            std::fs::write(dir.join("mine.glb"), b"glTF mine").unwrap();
            Ok(Answer { status: 200, location: None, length: None, body: Box::new(Cursor::new(self.0.clone())) })
        }
    }
    let transport: Arc<dyn Transport> = Arc::new(Meanwhile(zip.clone(), home.0.clone()));
    let shelf = Shelf::of(&home.library(), "garden-set").unwrap();
    let e = fetch(&transport, &shelf, &listed(&zip), false, &Progress::default()).unwrap_err().to_string();
    assert!(e.contains("not replaced"), "{e}");
    assert!(home.library().item("g:mine").is_some());
    assert!(home.files().iter().all(|f| !f.contains("/installed/.")), "{:?}", home.files());
}

/// Thousands of entries that name one file cost that file once.
#[test]
fn a_file_that_many_entries_name_is_read_once() {
    static READS: AtomicUsize = AtomicUsize::new(0);
    let home = Home::new("many-entries");
    let io: &'static LibraryIo = Box::leak(Box::new(LibraryIo {
        read_glb: |b| {
            READS.fetch_add(1, Ordering::SeqCst);
            read_glb(b)
        },
        read_image: |_, _| Ok(ImageRgba::new(1, 1, vec![9; 4])),
        encode_png: |_| Vec::new(),
        sample: || &[],
    }));
    let from = home.0.join("source");
    std::fs::create_dir_all(&from).unwrap();
    let items: Vec<(String, &str)> = (0..5000).map(|i| (format!("g:{i}"), if i == 7 { "bad.glb" } else { "one.glb" })).collect();
    let names: Vec<(&str, &str)> = items.iter().map(|(a, b)| (a.as_str(), *b)).collect();
    std::fs::write(from.join("catalog.json"), catalog("many", &names)).unwrap();
    std::fs::write(from.join("one.glb"), b"glTF one").unwrap();
    std::fs::write(from.join("bad.glb"), b"no model").unwrap();
    let how = InstallHow { taken: &|_, _| None, origin: None, downloaded: false, name: None, go_on: &|_, _| true, replace: &|_| Ok(()) };
    let done = install(io, &home.0, &from, &how).unwrap();
    assert_eq!((done.items, done.skipped.len(), READS.load(Ordering::SeqCst)), (4999, 1, 2));
    let there = home.0.join("installed/many");
    assert!(there.join("one.glb").is_file() && !there.join("bad.glb").exists());
}

#[test]
fn a_server_that_drips_is_left() {
    let zip = garden();
    let home = Home::new("drips");
    let transport: Arc<dyn Transport> = Server::new(vec![(ADDRESS, Reply::Drips(zip.clone()))]);
    let mut shelf = Shelf::of(&home.library(), "garden-set").unwrap();
    shelf.pace = Pace { grace: Duration::from_millis(300), bytes_per_second: 1 << 30 };
    let t = Instant::now();
    let e = fetch(&transport, &shelf, &listed(&zip), false, &Progress::default()).unwrap_err();
    assert!(matches!(&e, FetchError::Failed(why) if why.contains("too slowly")), "{e}");
    assert!(t.elapsed() < Duration::from_secs(5));
    let usual = Pace::default();
    assert!(usual.for_bytes(200 << 20) > Duration::from_secs(3600), "200 MB on a slow line");
    assert!(usual.for_bytes(1 << 30) < Duration::from_secs(24 * 3600), "and never for days");
}

#[test]
fn a_cancel_is_quick_at_a_silent_server_and_leaves_nothing() {
    let zip = garden();
    let home = Home::new("cancel");
    let server = Server::new(vec![(ADDRESS, Reply::Stalls(zip[..40].to_vec()))]);
    let transport: Arc<dyn Transport> = server;
    let shelf = Shelf::of(&home.library(), "garden-set").unwrap();
    let progress = Progress::default();
    let stop = progress.clone();
    std::thread::spawn(move || {
        while stop.parts().0 < 40 {
            std::thread::sleep(Duration::from_millis(2));
        }
        stop.cancel();
    });
    let t = Instant::now();
    assert_eq!(fetch(&transport, &shelf, &listed(&zip), false, &progress), Err(FetchError::Cancelled));
    assert!(t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
    assert_eq!(progress.stage(), Stage::Downloading);
    assert_eq!(home.files(), Vec::<String>::new());
}

#[test]
fn a_cancel_during_the_install_leaves_the_catalog_that_was_there() {
    let home = Home::new("cancel-late");
    let zip = garden();
    get(&Server::new(vec![(ADDRESS, Reply::File(zip.clone()))]), &home, &listed(&zip), false).unwrap();
    let before = home.files();
    let items: Vec<(String, String)> = (0..50).map(|i| (format!("g:{i}"), format!("{i}.glb"))).collect();
    let names: Vec<(&str, &str)> = items.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let list = catalog("garden-set", &names);
    let mut files: Vec<(&str, &[u8])> = vec![("catalog.json", &list)];
    files.extend(names.iter().map(|(_, f)| (*f, b"glTF" as &[u8])));
    let next = archive(&files);
    static SEEN: AtomicUsize = AtomicUsize::new(0);
    let progress = Progress::default();
    let stop = progress.clone();
    let watch = std::thread::spawn(move || {
        while stop.stage() != Stage::Installing && SEEN.fetch_add(1, Ordering::Relaxed) < 5_000_000 {
            std::hint::spin_loop();
        }
        stop.cancel();
    });
    let server: Arc<dyn Transport> = Server::new(vec![(ADDRESS, Reply::File(next.clone()))]);
    let got = fetch(&server, &Shelf::of(&home.library(), "garden-set").unwrap(), &listed(&next), false, &progress);
    watch.join().unwrap();
    // The cancel can come after the last file was read: then it is installed, and whole.
    match got {
        Err(e) => {
            assert_eq!(e, FetchError::Cancelled);
            assert_eq!(home.files(), before);
        }
        Ok(done) => assert_eq!(done.items, 50),
    }
    assert!(home.files().iter().all(|f| !f.contains("/installed/.")), "{:?}", home.files());
}

/// Whoever shows the error gets a sentence, and the system's words apart from it.
#[test]
fn the_words_of_the_system_stay_out_of_the_sentence() {
    struct Offline;
    impl Transport for Offline {
        fn get(&self, _: &PackAddress, _: u64) -> Result<Answer, NoAnswer> {
            Err(NoAnswer::Trouble(Trouble::Unreached, "Temporary failure in name resolution".into()))
        }
    }
    let home = Home::new("offline");
    let transport: Arc<dyn Transport> = Arc::new(Offline);
    let pack = listed(&archive(&[("catalog.json", b"{}")]));
    let e = fetch(&transport, &Shelf::of(&home.library(), &pack.name).unwrap(), &pack, false, &Progress::default()).unwrap_err();
    assert_eq!(e.to_string(), "packs.example.com cannot be reached. Check your internet connection, then try again");
    assert!(matches!(e, FetchError::Connection { system, .. } if system.contains("name resolution")));
    assert_eq!(home.files(), Vec::<String>::new());
}
