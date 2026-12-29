//! The downloads a person allowed, beside the window.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use cadcraft_doc::arch::{PlanPack, shown_name};
use cadcraft_engine::HeldScript;
use cadcraft_engine::library::packs::Filler;
use cadcraft_packs::{FetchError, Fetched, Progress, Shelf, Stage, Trouble, fetch};

use super::{buttons, corner, plain_button, run_script, size_text};
use crate::CadApp;

type Results = Vec<(String, Result<Fetched, FetchError>)>;

/// A download that goes on.
pub(super) struct Job {
    rx: Receiver<Results>,
    names: Vec<String>,
    /// Which of `names` it is at.
    at: Arc<AtomicUsize>,
    progress: Progress,
    script: Option<HeldScript>,
}

impl Drop for Job {
    /// Closing the program ends the download, and waits a moment for its folder to go.
    fn drop(&mut self) {
        self.progress.cancel();
        let _ = self.rx.recv_timeout(std::time::Duration::from_secs(2));
    }
}

/// Fetch `orders`, each a package and the yes to replacing another catalog of its name, one after the other.
pub(super) fn start(app: &mut CadApp, orders: Vec<(PlanPack, bool)>, script: Option<HeldScript>) {
    let ready: Result<Vec<_>, FetchError> =
        orders.into_iter().map(|(pack, replace)| Shelf::of(&app.session.library, &pack.name).map(|shelf| (shelf, pack, replace))).collect();
    let ready = match ready {
        Ok(r) => r,
        Err(e) => return finish(app, vec![(String::new(), Err(e))], script),
    };
    let Some(transport) = app.services.packs.clone() else { return finish(app, Vec::new(), script) };
    if ready.is_empty() {
        return finish(app, Vec::new(), script);
    }
    let names = ready.iter().map(|(_, p, _)| p.name.clone()).collect();
    let (tx, rx) = channel();
    let (progress, at) = (Progress::default(), Arc::new(AtomicUsize::new(0)));
    let (inner, turn) = (progress.clone(), Arc::clone(&at));
    let work = move || {
        let mut done = Vec::new();
        for (i, (shelf, pack, replace)) in ready.iter().enumerate() {
            turn.store(i, Ordering::Relaxed);
            let got = if inner.cancelled() { Err(FetchError::Cancelled) } else { fetch(&transport, shelf, pack, *replace, &inner) };
            done.push((pack.name.clone(), got));
        }
        let _ = tx.send(done);
    };
    match std::thread::Builder::new().name("cadcraft-packs".into()).spawn(work) {
        Ok(_) => app.catalogs.job = Some(Job { rx, names, at, progress, script }),
        Err(e) => finish(app, vec![(String::new(), Err(FetchError::Failed(e.to_string())))], script),
    }
}

/// Take the results once they are there.
pub(super) fn tick(app: &mut CadApp, ctx: &egui::Context) {
    let Some(job) = &app.catalogs.job else { return };
    let results = match job.rx.try_recv() {
        Ok(r) => r,
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => vec![(String::new(), Err(FetchError::Failed("the download stopped".into())))],
    };
    let script = app.catalogs.job.take().and_then(|mut job| job.script.take());
    finish(app, results, script);
    ctx.request_repaint();
}

/// Read the library again, run the script that waited, say what came of it, and start putting the real things in place.
fn finish(app: &mut CadApp, results: Results, script: Option<HeldScript>) {
    if results.iter().any(|(_, r)| r.is_ok()) {
        app.session.library.reload();
    }
    if let Some(script) = &script {
        run_script(app, script);
    }
    let lines: Vec<String> = crate::i18n::with_language(app.language(), || results.iter().flat_map(|(name, r)| said(name, r)).collect());
    for line in &lines {
        app.session.echo(line.clone());
    }
    app.catalogs.outcome = Some(lines).filter(|l| !l.is_empty());
    app.catalogs.filler = Some(Filler::new(&mut app.session)).filter(|f| !f.is_read());
}

fn said(name: &str, result: &Result<Fetched, FetchError>) -> Vec<String> {
    match result {
        Ok(done) => {
            let mut out = vec![
                crate::tf!("{name} is downloaded. You can use its {count} things in all your plans.", name = name, count = done.items),
                crate::tf!("The file came from {site}. It takes {size} on this computer.", site = done.host, size = size_text(done.unpacked)),
            ];
            if !done.skipped.is_empty() {
                out.push(crate::tf!(
                    "{count} of its things cannot be used. The first one: {reason}.",
                    count = done.skipped.len(),
                    reason = first(done)
                ));
            }
            out
        }
        Err(FetchError::Cancelled) => vec![crate::tf!("You cancelled the download of {name}. Nothing was saved.", name = name)],
        Err(e) if name.is_empty() => vec![crate::tf!("The download did not start: {reason}.", reason = e)],
        Err(FetchError::Connection { trouble, host, system }) => {
            log::warn!("catalogs: {host}: {system}");
            let said = [crate::tf!("{name} was not downloaded.", name = name), trouble_text(*trouble, host)];
            let help = crate::tl!("You can try again. In the menu, choose Architecture > Library > Catalogs of This Drawing > Catalog List.");
            vec![said.join(" "), help.to_string()]
        }
        Err(e) => {
            let help = if matches!(e, FetchError::Failed(_)) {
                crate::tl!("You can try again. In the menu, choose Architecture > Library > Catalogs of This Drawing > Catalog List.")
            } else {
                crate::tl!("Trying again will not help. Ask the person who made the plan.")
            };
            vec![crate::tf!("{name} was not downloaded: {reason}.", name = name, reason = e), help.to_string()]
        }
    }
}

/// What was wrong with the connection to `host`, and what to do about it. The command line says it with [`Trouble::says`].
fn trouble_text(trouble: Trouble, host: &str) -> String {
    match trouble {
        Trouble::Unreached => crate::tf!("{site} cannot be reached. Check your internet connection.", site = host),
        Trouble::TurnedAway => crate::tf!("{site} does not accept the connection. It may work later.", site = host),
        Trouble::Silent => crate::tf!("{site} did not answer in time. Check your internet connection, or wait a while.", site = host),
        Trouble::Insecure => {
            crate::tf!("There is no secure connection to {site}. Check your internet connection and the date and time of your computer.", site = host)
        }
        Trouble::Strange => crate::tf!(
            "{site} did not answer as expected. Check your internet connection and whether you have to sign in to the network.",
            site = host
        ),
        Trouble::Lost => crate::tf!("The connection to {site} was lost. Check your internet connection.", site = host),
    }
}

fn first(done: &Fetched) -> String {
    done.skipped.first().map(|s| format!("{}: {}", shown_name(&s.file, 60), shown_name(&s.reason, 200))).unwrap_or_default()
}

pub(super) fn show(app: &CadApp, ctx: &egui::Context) {
    let Some(job) = &app.catalogs.job else { return };
    let name = job.names.get(job.at.load(Ordering::Relaxed)).map_or("", String::as_str);
    let (done, of) = job.progress.parts();
    let stage = job.progress.stage();
    let text = match stage {
        Stage::Connecting => crate::tl!("Contacting the website").to_string(),
        Stage::Downloading => crate::tf!("{done} of {size}", done = size_text(done), size = size_text(of)),
        Stage::Checking => crate::tl!("Checking the file").to_string(),
        Stage::Unpacking => crate::tf!("Unpacking the file: {done} of {size}", done = size_text(done), size = size_text(of)),
        Stage::Installing => crate::tf!("Adding to your library: {done} of {count}", done = done, count = of),
    };
    let mut cancel = false;
    corner(ctx, "cc_catalogs_download", |ui| {
        ui.add(egui::Label::new(egui::RichText::new(crate::tf!("Downloading {name}", name = name)).strong()).wrap());
        let line = ui.label(if job.progress.cancelled() { crate::tl!("Cancelling...").to_string() } else { text });
        ui.add(egui::ProgressBar::new(done as f32 / of.max(1) as f32)).labelled_by(line.id);
        buttons(ui, |ui| cancel = plain_button(ui, crate::tl!("Cancel")).clicked());
    });
    if cancel {
        job.progress.cancel();
    }
}
