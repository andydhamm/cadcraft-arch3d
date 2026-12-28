//! `packs`: the catalogs a drawing or a script needs, and their download when the person who runs this says so with
//! `--download`. `run --download-packs` does the same for its drawings and steps.
//!
//! Nothing else in this program downloads: not a drawing, not a command, not the agent server.

use std::sync::Arc;

use cadcraft_engine::Session;
use cadcraft_engine::doc::arch::{PlanPack, licence_names, shown_name};
use cadcraft_engine::library::packs::{PackStatus, fill_stand_ins, missing_in_script, missing_note, pack_status};
use cadcraft_packs::{HttpsTransport, Progress, Shelf, Transport, fetch, replaces};
use serde_json::{Value, json};

use super::args::PacksArgs;
use super::error::{CliError, Result};
use super::open;
use super::output::Streams;

/// How a missing catalog is got from here.
const HOW: &str = "to download, use `cadcraft-cli packs FILE --download`, or add `--download-packs` to `cadcraft-cli run`";

pub(crate) fn packs(a: &PacksArgs, io: &mut Streams) -> Result {
    packs_with(a, io, &|| Arc::new(HttpsTransport::new()))
}

/// [`packs`] with what asks the servers.
fn packs_with(a: &PacksArgs, io: &mut Streams, transport: &dyn Fn() -> Arc<dyn Transport>) -> Result {
    let mut s = Session::empty();
    let script = a.file.extension().is_some_and(|e| e.eq_ignore_ascii_case("scr"));
    let missing = if script {
        s.new_drawing(true);
        s.library.sync_io();
        let text = std::fs::read_to_string(&a.file)?;
        missing_in_script(&text, &s.library)
    } else {
        open(&mut s, &a.file)?;
        missing_of(&s)
    };
    if a.download {
        download(&mut s, missing, &a.replace, transport, io)?;
    }
    if script {
        // The list of a script is in its lines; what is left of it is what matters.
        let text = std::fs::read_to_string(&a.file)?;
        let left: Vec<Value> = missing_in_script(&text, &s.library).iter().map(|p| json!({ "pack": p.pack, "state": p.state.name() })).collect();
        io.json(&json!({ "missing": left }), a.compact);
    } else {
        let mut v = s.execute("library.packs", &json!({}))?;
        v.as_object_mut().map(|o| o.remove("howToGet"));
        // How many items is enough here; `library.packs` in a run lists them.
        for pack in v["packs"].as_array_mut().into_iter().flatten().map(|p| &mut p["pack"]) {
            pack["items"] = json!(pack["items"].as_object().map_or(0, serde_json::Map::len));
        }
        io.json(&v, a.compact);
        say_missing(&s, io);
    }
    Ok(())
}

/// The catalogs the open drawings need and that are not installed, each once.
fn missing_of(s: &Session) -> Vec<PackStatus> {
    let mut out: Vec<PackStatus> = Vec::new();
    for p in s.docs.iter().flat_map(|st| pack_status(&st.doc.arch, &s.library)).filter(PackStatus::is_needed) {
        if !out.iter().any(|o| o.pack.name == p.pack.name) {
            out.push(p);
        }
    }
    out
}

/// Take out of the log what opening the drawings said is missing: [`say_missing`] says it at the end, as it is then.
pub(crate) fn forget_missing(s: &mut Session) {
    let notes: Vec<String> = s.docs.iter().filter_map(|st| missing_note(&st.doc.arch, &s.library)).collect();
    s.log.retain(|l| !notes.contains(l));
}

/// Say on standard error which catalogs the open drawings lack.
pub(crate) fn say_missing(s: &Session, io: &mut Streams) {
    let notes: Vec<String> = s.docs.iter().filter_map(|st| missing_note(&st.doc.arch, &s.library)).collect();
    for note in &notes {
        io.errln(format_args!("note: {note}"));
    }
    if !notes.is_empty() {
        io.errln(format_args!("note: {HOW}"));
    }
}

/// `run --download-packs`: the catalogs of the open drawings, and those the steps list with `library.pack`.
pub(crate) fn download_for_run(s: &mut Session, scripts: Vec<String>, entries: &[Value], io: &mut Streams) -> Result {
    download_for_run_with(s, scripts, entries, io, &|| Arc::new(HttpsTransport::new()))
}

/// [`download_for_run`] with what asks the servers.
fn download_for_run_with(
    s: &mut Session,
    mut scripts: Vec<String>,
    entries: &[Value],
    io: &mut Streams,
    transport: &dyn Fn() -> Arc<dyn Transport>,
) -> Result {
    let named = !entries.is_empty()
        || scripts.iter().flat_map(|t| t.lines()).any(|l| l.trim_start().starts_with("library.pack "))
        || s.docs.iter().any(|st| !st.doc.arch.packs.is_empty());
    if !named {
        io.errln(format_args!("note: no drawing and no step here names a catalog (`library.pack`), so there is nothing to download"));
        return Ok(());
    }
    s.library.sync_io();
    let mut missing = missing_of(s);
    scripts.push(entries.iter().map(|p| format!("library.pack {p}\n")).collect());
    for text in &scripts {
        for p in missing_in_script(text, &s.library) {
            if !missing.iter().any(|m| m.pack.name == p.pack.name) {
                missing.push(p);
            }
        }
    }
    download(s, missing, &[], transport, io)
}

/// Fetch `missing`, one after the other; the first that fails ends it. `replace` names the catalogs that may take the
/// place of one from another address.
fn download(s: &mut Session, missing: Vec<PackStatus>, replace: &[String], transport: &dyn Fn() -> Arc<dyn Transport>, io: &mut Streams) -> Result {
    if missing.is_empty() {
        io.errln(format_args!("you already have every catalog this file needs"));
        return Ok(());
    }
    let transport = transport();
    for PackStatus { pack, .. } in &missing {
        fetch_one(s, pack, replace.contains(&pack.name), &transport, io)?;
    }
    fill_stand_ins(s);
    Ok(())
}

fn fetch_one(s: &mut Session, pack: &PlanPack, replace: bool, transport: &Arc<dyn Transport>, io: &mut Streams) -> Result {
    let failed = |why: String| CliError::Packs { name: pack.name.clone(), why };
    let address = pack.check().map_err(failed)?;
    if replaces(&s.library, pack).is_some() && !replace {
        return Err(failed(format!("you already have a different catalog with this name; add `--replace {}` to replace it", pack.name)));
    }
    let license = if pack.license.is_empty() {
        "license not stated".to_string()
    } else {
        licence_names(&pack.license).unwrap_or_else(|| "license: see the catalog".into())
    };
    io.errln(format_args!("downloading {} {} ({} bytes, {license}) from {}", pack.name, pack.version, pack.bytes, address.host()));
    let shelf = Shelf::of(&s.library, &pack.name).map_err(|e| failed(e.to_string()))?;
    let done = fetch(transport, &shelf, pack, replace, &Progress::default()).map_err(|e| failed(e.to_string()))?;
    s.library.reload();
    io.errln(format_args!(
        "downloaded {} from {}: {} things, {} that cannot be used, {} MB on this computer",
        pack.name,
        done.host,
        done.items,
        done.skipped.len(),
        done.unpacked.div_ceil(1_000_000)
    ));
    if let Some(first) = done.skipped.first() {
        io.errln(format_args!("the first that cannot be used: {}: {}", shown_name(&first.file, 60), shown_name(&first.reason, 200)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_engine::doc::arch::PackAddress;
    use cadcraft_packs::Answer;
    use clap::Parser;

    struct Nobody;

    impl Transport for Nobody {
        fn get(&self, address: &PackAddress, _: u64) -> std::result::Result<Answer, String> {
            Err(format!("asked for {}", address.as_str()))
        }
    }

    fn run(args: &[&str]) -> (Result, String, String) {
        crate::install_io();
        let cli = crate::args::Cli::parse_from(std::iter::once("cadcraft-cli").chain(args.iter().copied()));
        let crate::args::Command::Packs(a) = &cli.command else { panic!("not packs") };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let r = {
            let mut io = Streams::new(&mut out, &mut err);
            let r = packs_with(a, &mut io, &|| Arc::new(Nobody));
            io.finish();
            r
        };
        (r, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    /// Without the flag nobody is asked and the reply says what is missing; with it the address in the file is.
    #[test]
    fn only_the_flag_downloads() {
        let dir = std::env::temp_dir().join(format!("cadcraft-cli-packs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.scr");
        let line = json!({"name": "garden-set-nowhere", "address": "https://packs.example.com/a.zip", "bytes": 9, "sha256": "ab".repeat(32)});
        std::fs::write(&file, format!("library.pack {line}\n")).unwrap();
        let path = file.to_str().unwrap();
        let (r, out, _) = run(&["packs", path]);
        assert!(r.is_ok() && out.contains("garden-set-nowhere") && out.contains("missing"), "{out}");
        let (r, _, err) = run(&["packs", path, "--download"]);
        let e = r.unwrap_err().to_string();
        assert!(e.contains("asked for https://packs.example.com/a.zip") || e.contains("no library folder"), "{e}");
        assert!(err.contains("packs.example.com"), "the host is said first: {err}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The commands on the samples' page that say `--download-packs` ask for the samples' catalog on a machine without it.
    #[test]
    fn the_commands_of_the_samples_page_ask_for_their_catalog() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let page = std::fs::read_to_string(root.join("docs/arch3d/samples/README.md")).unwrap().replace("\\\n", " ");
        let lines: Vec<&str> = page.lines().filter(|l| l.contains("--download-packs") && l.starts_with("cargo run")).collect();
        assert_eq!(lines.len(), 2, "one renders and one saves: {lines:?}");
        for line in lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            let files = words.windows(2).filter(|w| w[0] == "--cmd-file").map(|w| w[1]);
            let read = |f: &str| serde_json::from_str::<Vec<Value>>(&std::fs::read_to_string(root.join(f)).unwrap()).unwrap();
            let steps: Vec<Value> = files.flat_map(read).collect();
            assert_eq!(steps[0]["cmd"], json!("library.pack"), "a plan is built with stand-ins when the catalog is not there: {line}");
            let entries: Vec<Value> = steps.iter().filter(|s| s["cmd"] == json!("library.pack")).map(|s| s["params"].clone()).collect();
            let asked = asks_for(&entries);
            assert!(asked.contains(&format!("asked for {}", entries[0]["address"].as_str().unwrap())), "{asked}");
        }
        assert!(asks_for(&[]).contains("no step here names a catalog"));
    }

    /// What `run --download-packs` says with steps that list `entries`, on a machine without catalogs.
    fn asks_for(entries: &[Value]) -> String {
        crate::install_io();
        let mut s = Session::empty();
        let dir = std::env::temp_dir().join(format!("cadcraft-cli-samples-{}", std::process::id()));
        s.library = cadcraft_engine::library::Library::with_user_dir(Some(dir.clone()));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let r = {
            let mut io = Streams::new(&mut out, &mut err);
            let r = download_for_run_with(&mut s, Vec::new(), entries, &mut io, &|| Arc::new(Nobody));
            io.finish();
            r
        };
        let _ = std::fs::remove_dir_all(dir);
        r.err().map(|e| e.to_string()).unwrap_or_default() + &String::from_utf8(err).unwrap()
    }
}
