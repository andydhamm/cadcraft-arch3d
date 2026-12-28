//! The catalogs a drawing needs, in the window: the question about those that are not installed, their download, the
//! real things in place of the stand-ins afterwards, and the list of the drawing's catalogs.
//!
//! A drawing that lists missing catalogs opens at once, with stand-ins, and the question comes with it. Nothing is
//! contacted before a person has pressed Download. Input that a program made (the control channel, an agent, the guide's
//! player) cannot answer: every button and tick box that says something for a person goes through one [`Gate`], and a
//! program's press is answered with a sentence. Only Not Now is open to all, unless a script waits for the answer. No
//! command starts a download either.
//!
//! A script a person runs (SCRIPT) waits for the answer to its own list of catalogs and runs after it.

use std::collections::BTreeSet;

use cadcraft_doc::arch::{PackAddress, PlanPack, licence_names, shown_name};
use cadcraft_engine::HeldScript;
use cadcraft_engine::library::packs::{Filler, PackState, PackStatus, fillable, pack_status, private_items};
use egui::{RichText, vec2};
use serde_json::{Map, Value, json};

use crate::CadApp;
use crate::by_hand::Gate;
use crate::theme::Tokens;

#[cfg(not(target_arch = "wasm32"))]
mod download;

/// The window that lists the drawing's catalogs.
pub(crate) const DIALOG: &str = "catalogs";
/// Most drawings remembered as not to be asked about.
const MAX_QUIET: usize = 200;
/// Longest address shown in full; the middle of a longer one is left out, never its website.
const LONG_ADDRESS: usize = 90;
/// How long a frame may read models (ms).
const READ_MS: f64 = 25.0;
/// Frames that say what is coming before the models go into the drawings: one to measure, one to show, one to be sure.
const ANNOUNCED: u8 = 3;
/// How wide the question is (points).
const WIDTH: f32 = 520.0;

/// Everything about catalogs between frames.
#[derive(Default)]
pub struct State {
    /// The open drawings that were looked at, by uid.
    seen: BTreeSet<u64>,
    /// Drawings a person does not want to be asked about, by [`quiet_key`]; kept with the preferences.
    pub(crate) quiet: Vec<String>,
    question: Option<Question>,
    #[cfg(not(target_arch = "wasm32"))]
    job: Option<download::Job>,
    filler: Option<Filler>,
    /// How many frames have said that the 3D view is about to take the models in, which holds the window up.
    announced: u8,
    /// What came of the last download, until it is closed.
    outcome: Option<Vec<String>>,
    /// The entry being typed in the list.
    form: Option<Form>,
    /// Why the list refused the last change.
    refused: String,
    /// Whether what is pressed in the question is pressed by a person.
    gate: Gate,
}

/// The question about missing catalogs.
struct Question {
    /// The drawing or the script.
    title: String,
    /// What [`State::quiet`] calls it.
    key: String,
    rows: Vec<Row>,
    ask_again: bool,
    /// The script to run after the answer.
    script: Option<HeldScript>,
    /// The rows whose catalog would replace another one, still to be asked about, after Download was pressed.
    replacing: Option<Vec<usize>>,
    /// A program pressed something in it, which the window says.
    note: bool,
    /// A program asked for it, by a press in the list.
    by_program: bool,
    /// How high it was the last time without the part that scrolls, and that part.
    fixed: f32,
    scrolled: f32,
}

struct Row {
    status: PackStatus,
    /// Where it is downloaded, or why it cannot be.
    from: Result<PackAddress, String>,
    chosen: bool,
    /// A person's yes to replacing the catalog of its name.
    replace: bool,
}

/// What a press in the question means.
enum Answer {
    Download,
    NotNow,
    Replace(bool),
}

/// An entry as it is typed.
#[derive(Default)]
struct Form {
    /// The entry it changes; empty for a new one.
    of: String,
    name: String,
    version: String,
    address: String,
    bytes: String,
    sha256: String,
    license: String,
}

impl Form {
    fn of(p: &PlanPack) -> Form {
        Form {
            of: p.name.clone(),
            name: p.name.clone(),
            version: p.version.clone(),
            address: p.address.clone(),
            bytes: p.bytes.to_string(),
            sha256: p.sha256.clone(),
            license: p.license.clone(),
        }
    }

    /// The parameters of `library.pack`.
    fn params(&self) -> Value {
        let mut m = Map::new();
        for (key, text) in
            [("name", &self.name), ("version", &self.version), ("address", &self.address), ("sha256", &self.sha256), ("license", &self.license)]
        {
            m.insert(key.into(), json!(text.trim()));
        }
        let digits: String = self.bytes.chars().filter(|c| !c.is_whitespace() && *c != ',').collect();
        m.insert("bytes".into(), digits.parse::<u64>().map_or(json!(digits), |n| json!(n)));
        Value::Object(m)
    }
}

/// The name a drawing is remembered under: its file and the packages it lists. Another package is another question.
fn quiet_key(file: &str, packs: &[PackStatus]) -> String {
    let sums: Vec<String> = packs.iter().map(|p| p.pack.sha256.chars().take(16).collect()).collect();
    format!("{file}|{}", sums.join(","))
}

/// A size in the units of a download.
fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..1_000_000 => format!("{:.0} KB", (b / 1e3).max(1.0)),
        1_000_000..1_000_000_000 => format!("{:.0} MB", b / 1e6),
        _ => format!("{:.1} GB", b / 1e9),
    }
}

impl Question {
    fn new(title: String, key: String, missing: Vec<PackStatus>, script: Option<HeldScript>) -> Question {
        let title = cadcraft_doc::arch::shown_name(&title, 60);
        let row = |status: PackStatus| {
            let from = status.pack.check();
            // A catalog that would push out another one waits for a tick.
            Row { chosen: from.is_ok() && status.state != PackState::Other, replace: false, from, status }
        };
        Question {
            title,
            key,
            rows: missing.into_iter().map(row).collect(),
            ask_again: true,
            script,
            replacing: None,
            note: false,
            by_program: false,
            fixed: 190.0,
            scrolled: 0.0,
        }
    }

    fn stand_ins(&self) -> bool {
        self.rows.iter().any(|r| r.status.stand_ins > 0)
    }

    /// What is ticked: the wish not to be asked again, and each row.
    fn ticks(&self) -> Vec<bool> {
        std::iter::once(self.ask_again).chain(self.rows.iter().map(|r| r.chosen)).collect()
    }

    fn tick(&mut self, ticks: &[bool]) {
        let mut ticks = ticks.iter().copied();
        self.ask_again = ticks.next().unwrap_or(true);
        self.rows.iter_mut().zip(ticks).for_each(|(r, t)| r.chosen = t);
    }

    /// What tells it apart from any other question.
    fn identity(&self) -> impl std::hash::Hash {
        let rows: Vec<(String, String)> = self.rows.iter().map(|r| (r.status.pack.address.clone(), r.status.pack.sha256.clone())).collect();
        (self.key.clone(), rows, self.replacing.clone(), self.script.is_some())
    }

    /// The ticked rows that can be downloaded: how many, all their bytes, and the websites, each once.
    fn order(&self) -> (usize, u64, Vec<&str>) {
        let chosen: Vec<&Row> = self.rows.iter().filter(|r| r.chosen && r.from.is_ok()).collect();
        let sites: BTreeSet<&str> = chosen.iter().filter_map(|r| r.from.as_ref().ok()).map(PackAddress::host).collect();
        (chosen.len(), chosen.iter().map(|r| r.status.pack.bytes).sum(), sites.into_iter().collect())
    }
}

impl State {
    /// Whether the question is up.
    pub fn asks(&self) -> bool {
        self.question.is_some()
    }

    fn downloads(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        return self.job.is_some();
        #[cfg(target_arch = "wasm32")]
        false
    }

    /// End a download; its folder goes with it. For the program's last step.
    pub fn end_download(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        drop(self.job.take());
    }

    /// Whether anything is being downloaded or read.
    pub fn busy(&self) -> bool {
        self.downloads() || self.filler.is_some()
    }
}

/// Once per frame: look at drawings that were opened, take a script that waits, and go on with a download and with
/// reading models.
pub(crate) fn tick(app: &mut CadApp, ctx: &egui::Context) {
    // One question at a time, and none beside a download: what that brings may be the answer.
    let free = !app.catalogs.asks() && !app.catalogs.downloads();
    if free {
        look_at_drawings(app);
    }
    if free && let Some(script) = app.session.take_held_script() {
        let key = quiet_key(&script.name, &script.missing);
        if app.catalogs.quiet.contains(&key) {
            run_script(app, &script);
        } else {
            app.catalogs.question = Some(Question::new(script.name.clone(), key, script.missing.clone(), Some(script)));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    download::tick(app, ctx);
    fill(app);
    if app.catalogs.busy() {
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
    }
}

/// Ask about the active drawing the first time it is seen, and start reading what an installed catalog has for it.
fn look_at_drawings(app: &mut CadApp) {
    let Ok(st) = app.session.state() else { return };
    if app.catalogs.seen.contains(&st.uid) {
        return;
    }
    let uid = st.uid;
    let open: BTreeSet<u64> = app.session.docs.iter().map(|d| d.uid).collect();
    app.catalogs.seen.retain(|u| open.contains(u));
    app.catalogs.seen.insert(uid);
    if app.session.state().is_ok_and(|st| !fillable(&st.doc.arch, &app.session.library).is_empty()) {
        app.catalogs.filler = Some(Filler::new(&mut app.session));
    }
    ask(app, false);
}

/// Open the question about the active drawing's missing catalogs. `wanted`: a person asked for it, so a "do not ask
/// again" does not count. Whether there is anything to ask.
pub(crate) fn ask(app: &mut CadApp, wanted: bool) -> bool {
    let Ok(st) = app.session.state() else { return false };
    let which = if wanted { PackStatus::is_missing } else { PackStatus::is_needed };
    let missing: Vec<PackStatus> = pack_status(&st.doc.arch, &app.session.library).into_iter().filter(which).collect();
    if missing.is_empty() {
        return false;
    }
    let key = quiet_key(st.path.as_deref().unwrap_or(&st.title), &missing);
    if wanted || !app.catalogs.quiet.contains(&key) {
        let mut question = Question::new(st.title.clone(), key, missing, None);
        // Asked for by a press that was a program's.
        question.by_program = wanted && app.synthetic_injected;
        app.catalogs.question = Some(question);
    }
    true
}

/// The drawing the script made is not asked about when it misses only what the answer was about.
fn answered(app: &mut CadApp, script: &HeldScript) {
    let Ok(st) = app.session.state() else { return };
    let known = |p: &PackStatus| script.missing.iter().any(|m| m.pack.name == p.pack.name && m.pack.same_bytes(&p.pack));
    if pack_status(&st.doc.arch, &app.session.library).iter().filter(|p| p.is_needed()).all(known) {
        let uid = st.uid;
        app.catalogs.seen.insert(uid);
    }
}

fn run_script(app: &mut CadApp, script: &HeldScript) {
    if let Err(e) = app.session.script(&script.text) {
        let e = e.to_string();
        app.session.echo(e.clone());
        app.set_status(e);
    }
}

/// Read models and pictures for a moment, and put them into the drawings once all are read.
fn fill(app: &mut CadApp) {
    let Some(mut filler) = app.catalogs.filler.take() else { return };
    let start = crate::now_ms();
    while !filler.is_read() && crate::now_ms() - start < READ_MS {
        filler.step(&mut app.session);
    }
    if filler.is_read() && (filler.is_empty() || app.catalogs.announced >= ANNOUNCED) {
        app.catalogs.announced = 0;
        let n = filler.finish(&mut app.session);
        if n > 0 {
            let said = crate::i18n::with_language(app.language(), || {
                crate::i18n::count(
                    n as u64,
                    "{n} kind of thing from your catalogs is now in the plan.",
                    "{n} kinds of things from your catalogs are now in the plan.",
                )
            });
            app.session.echo(said);
        }
    } else {
        app.catalogs.announced += u8::from(filler.is_read());
        app.catalogs.filler = Some(filler);
    }
}

/// The question, the download, what came of it.
pub(crate) fn show(app: &mut CadApp, ctx: &egui::Context) {
    #[cfg(not(target_arch = "wasm32"))]
    download::show(app, ctx);
    // One card in the corner: what came of a download is said once its things are in place.
    if app.catalogs.busy() {
        show_filling(app, ctx);
    } else {
        show_outcome(app, ctx);
    }
    // One question at a time: saving and closing come first.
    if !app.shows_other_modal() {
        show_question(app, ctx);
    }
}

fn show_question(app: &mut CadApp, ctx: &egui::Context) {
    let Some(mut q) = app.catalogs.question.take() else {
        app.catalogs.gate = Gate::default();
        return;
    };
    let can = can_download(app);
    let mut gate = std::mem::take(&mut app.catalogs.gate);
    gate.look(ctx, app.synthetic_injected);
    let ripe = gate.is_ripe(ctx);
    let (mut answer, mut face) = (None, Vec::new());
    let before = q.ticks();
    crate::modal::instant(ctx, egui::Id::unique("cc_catalogs_question")).show(ctx, |ui| {
        ui.set_width(WIDTH.min(ctx.content_rect().width() - 48.0));
        let mut show = Shown { ripe, can, face: &mut face, answer: &mut answer };
        match q.replacing.as_ref().and_then(|left| left.first()).and_then(|i| q.rows.get(*i)) {
            Some(row) => replace_question(ui, row, &mut show),
            None => missing_question(ui, &mut q, &mut show),
        }
        if q.note {
            ui.label(
                RichText::new(crate::tl!(
                    "Another program pressed a button here, and nothing happened. Only you can answer. Press the button yourself if you want it."
                ))
                .color(Tokens::get().warn),
            );
        }
        q.fixed = (ui.min_rect().height() - q.scrolled).max(0.0);
        if crate::framework::escape_pressed(ui.ctx()) {
            answer = Some(if q.replacing.is_some() { Answer::Replace(false) } else { Answer::NotNow });
        }
    });
    // What a program ticked is as it was.
    if q.ticks() != before && !gate.by_hand() {
        q.tick(&before);
        q.note |= app.synthetic_injected;
    }
    gate.shows((face, q.identity()));
    let free = matches!(answer, Some(Answer::NotNow)) && q.script.is_none();
    if answer.is_some() && !free && !gate.by_hand() {
        answer = None;
        q.note |= app.synthetic_injected;
    }
    app.catalogs.gate = gate;
    match answer {
        Some(answer) => {
            ctx.request_repaint();
            take_answer(app, q, answer);
        }
        None => app.catalogs.question = Some(q),
    }
}

/// What the parts of the question share while they are drawn.
struct Shown<'a> {
    /// It can be answered now.
    ripe: bool,
    /// This program can download.
    can: bool,
    /// The buttons and their places: when those change, the question is another one ([`Gate::shows`]).
    face: &'a mut Vec<(String, [i32; 4])>,
    answer: &'a mut Option<Answer>,
}

impl Shown<'_> {
    /// A button that gives `answer`, grey until the question can be answered.
    fn button(&mut self, ui: &mut egui::Ui, button: egui::Button, text: &str, on: bool, answer: Answer) {
        let pressed = ui.add_enabled(on && self.ripe, button);
        let r = pressed.rect;
        self.face.push((format!("{text} {on}"), [r.left(), r.top(), r.right(), r.bottom()].map(|v| v.round() as i32)));
        if pressed.clicked() {
            *self.answer = Some(answer);
        }
    }
}

fn take_answer(app: &mut CadApp, mut q: Question, answer: Answer) {
    match answer {
        Answer::NotNow => {
            if !q.ask_again {
                app.catalogs.quiet.retain(|k| *k != q.key);
                app.catalogs.quiet.push(q.key);
                let over = app.catalogs.quiet.len().saturating_sub(MAX_QUIET);
                app.catalogs.quiet.drain(..over);
            }
            if let Some(script) = q.script {
                run_script(app, &script);
                answered(app, &script);
            }
            return;
        }
        Answer::Download => {
            let clash = |r: &Row| r.chosen && r.status.state == PackState::Other;
            q.replacing = Some(q.rows.iter().enumerate().filter(|(_, r)| clash(r)).map(|(i, _)| i).collect());
        }
        Answer::Replace(yes) => {
            if let Some(i) = q.replacing.as_mut().filter(|left| !left.is_empty()).map(|left| left.remove(0))
                && let Some(row) = q.rows.get_mut(i)
            {
                (row.replace, row.chosen) = (yes, yes);
            }
        }
    }
    if q.replacing.as_ref().is_some_and(|left| !left.is_empty()) {
        app.catalogs.question = Some(q);
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let orders = q.rows.into_iter().filter(|r| r.chosen && r.from.is_ok()).map(|r| (r.status.pack, r.replace)).collect();
        download::start(app, orders, q.script);
    }
}

/// Whether this program can download at all.
fn can_download(app: &CadApp) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return app.services.packs.is_some();
    #[cfg(target_arch = "wasm32")]
    {
        let _ = app;
        false
    }
}

/// The buttons under a question, the one that does it first from the right.
fn buttons(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(10.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.0), egui::Layout::right_to_left(egui::Align::Center), add);
}

fn main_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let t = Tokens::get();
    ui.add(egui::Button::new(RichText::new(text).color(t.text)).fill(t.accent).min_size(vec2(110.0, 24.0)))
}

fn plain_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(text).min_size(vec2(96.0, 24.0)))
}

fn missing_question(ui: &mut egui::Ui, q: &mut Question, show: &mut Shown) {
    let t = Tokens::get();
    ui.label(RichText::new(crate::tf!("{name} uses things you do not have yet", name = q.title)).strong().size(16.0));
    ui.add_space(4.0);
    if q.by_program {
        ui.label(RichText::new(crate::tl!("Another program opened this question. Nothing is downloaded unless you press Download.")).color(t.warn));
    }
    // The text and the rows move in what the window leaves them, so that the buttons are never out of reach.
    let most = (ui.ctx().content_rect().height() - 40.0 - q.fixed).max(80.0);
    let (script, stand_ins) = (q.script.is_some(), q.stand_ins());
    let rows = &mut q.rows;
    q.scrolled = solid_scroll(ui, "cc_catalogs_all", most, |ui| {
        ui.label(crate::tl!("Some of its furniture, plants, materials or skies do not come with the program. They are in a catalog. You download a catalog once and can then use it in all your plans."));
        ui.label(match (script, stand_ins) {
            (true, _) => crate::tl!("The script starts after you answer. Without the catalog you will see plain shapes in their place."),
            (_, true) => {
                crate::tl!("You can already use the plan. Until you download the catalog, you see plain shapes of the right size in their place.")
            }
            _ => crate::tl!("The plan already shows all of them. You need the catalog only to add more."),
        });
        ui.add_space(8.0);
        for (i, row) in rows.iter_mut().enumerate() {
            show_row(ui, i, row, show.can);
            ui.add_space(6.0);
        }
        if show.can {
            for text in [
                crate::tl!(
                    "Nothing is downloaded until you press Download. The file is checked before it is used, and it may contain only models, pictures and text, no programs."
                ),
                crate::tl!("A website can pass the download on to another one; afterwards you see which one it came from."),
                crate::tl!("You can also download it later. In the menu, choose Architecture > Library > Catalogs of This Drawing > Catalog List."),
            ] {
                ui.label(RichText::new(text).color(t.text_dim));
            }
        } else if cfg!(target_arch = "wasm32") {
            let text =
                crate::tl!("You cannot download catalogs in the browser. To download them, open the plan in the CADCraft program on your computer.");
            ui.label(RichText::new(text).strong());
        } else {
            ui.label(RichText::new(crate::tl!("This version of CADCraft cannot download catalogs.")).strong());
        }
    });
    ui.add_space(4.0);
    let mut quiet = !q.ask_again;
    ui.add_enabled(show.ripe, egui::Checkbox::new(&mut quiet, crate::tl!("Do not ask again for this plan")));
    q.ask_again = !quiet;
    let (files, bytes, sites) = q.order();
    let from = match sites.as_slice() {
        [one] => (*one).to_string(),
        many => crate::tf!("{count} websites", count = many.len()),
    };
    if show.can {
        ui.label(crate::tl!(
            "The check shows that it is the file this plan names. It does not show who made it, so download only from a website you trust."
        ));
    }
    if show.can && sites.len() > 1 {
        ui.label(crate::tf!("The files come from {sites}.", sites = sites.join(", ")));
    }
    let text = match files {
        0 => crate::tl!("Download").to_string(),
        1 => crate::tf!("Download 1 file from {site}, {size}", site = from, size = size_text(bytes)),
        n => crate::tf!("Download {count} files from {site}, {size}", count = n, site = from, size = size_text(bytes)),
    };
    let not_now = if show.can { crate::tl!("Not Now") } else { crate::tl!("Close") };
    let waits = q.script.is_some();
    buttons(ui, |ui| {
        if show.can {
            let button = egui::Button::new(RichText::new(&text).color(t.text)).fill(t.accent).min_size(vec2(110.0, 24.0)).wrap();
            // The other button keeps its place beside a long name.
            let width = (ui.available_width() - 130.0).max(110.0);
            ui.scope(|ui| {
                ui.set_max_width(width);
                show.button(ui, button, &text, files > 0, Answer::Download);
            });
        }
        let button = egui::Button::new(not_now).min_size(vec2(96.0, 24.0));
        // Where nothing waits for it, it only closes the question.
        if waits {
            show.button(ui, button, not_now, true, Answer::NotNow);
        } else if ui.add(button).clicked() {
            *show.answer = Some(Answer::NotNow);
        }
    });
}

/// What `add` draws, at most `most` high, with a scroll bar that is seen whenever there is more; the height it took.
fn solid_scroll(ui: &mut egui::Ui, id: &str, most: f32, add: impl FnOnce(&mut egui::Ui)) -> f32 {
    ui.scope(|ui| {
        let bar = egui::style::ScrollStyle { bar_width: 8.0, foreground_color: true, ..egui::style::ScrollStyle::solid() };
        ui.spacing_mut().scroll = bar;
        egui::ScrollArea::vertical().id_salt(id).max_height(most).auto_shrink([false, true]).show(ui, add).inner_rect.height()
    })
    .inner
}

/// An address as it is shown: whole, or with its middle left out when it is long. The website is always there.
fn shown_address(address: &PackAddress) -> String {
    let text = address.as_str();
    let start = "https://".len() + address.host().len() + 1;
    let (Some(site), Some(rest)) = (text.get(..start), text.get(start..)) else { return text.to_string() };
    // An address is plain ASCII, so a byte is a character.
    if rest.len() <= LONG_ADDRESS {
        return text.to_string();
    }
    let half = LONG_ADDRESS / 2;
    format!("{site}{}…{}", rest.get(..half).unwrap_or_default(), rest.get(rest.len() - half..).unwrap_or_default())
}

/// The licence line: names of licences, or where to look. The rest of what a plan says there is not repeated.
fn shown_licence(text: &str) -> String {
    let unknown = || if text.is_empty() { crate::tl!("not stated") } else { crate::tl!("see the catalog") };
    licence_names(text).unwrap_or_else(|| unknown().to_string())
}

/// One missing catalog: what it is, whose, how much, and how many things need it.
fn show_row(ui: &mut egui::Ui, i: usize, row: &mut Row, can: bool) {
    let t = Tokens::get();
    let st = &row.status;
    egui::Frame::NONE.fill(t.list_bg).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(4.0).inner_margin(8.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let title = RichText::new(st.title()).strong();
        if can && row.from.is_ok() {
            ui.checkbox(&mut row.chosen, title);
        } else {
            ui.add(egui::Label::new(title).wrap());
        }
        // A script has not placed anything yet.
        if st.used > 0 {
            ui.label(crate::i18n::count(st.used as u64, "{n} thing in this plan comes from it", "{n} things in this plan come from it"));
        }
        // A cell of a grid does not wrap by itself.
        let width = (ui.available_width() - 110.0).max(120.0);
        egui::Grid::new(("cc_catalog_row", i)).num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
            let mut line = |name: &str, value: RichText| {
                ui.label(RichText::new(name).color(t.text_dim));
                ui.scope(|ui| {
                    ui.set_max_width(width);
                    ui.add(egui::Label::new(value).wrap());
                });
                ui.end_row();
            };
            if let Ok(address) = &row.from {
                line(crate::tl!("Website"), RichText::new(address.host()).strong());
                line(crate::tl!("Size"), RichText::new(size_text(st.pack.bytes)));
            }
            let license = shown_licence(&st.pack.license);
            line(crate::tl!("Licenses"), RichText::new(license));
            if let Ok(address) = &row.from {
                line(crate::tl!("Address"), RichText::new(shown_address(address)).monospace().small());
            }
        });
        if !st.in_the_way.is_empty() {
            let names = st.in_the_way.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
            ui.label(
                RichText::new(crate::tf!("Your catalog {name} has things with the same names. They are not the ones this plan means, and as long as you have that catalog, this one cannot add its own.", name = names))
                    .color(t.warn),
            );
        }
        if row.from.as_ref().is_ok_and(PackAddress::has_foreign_letters) {
            ui.label(
                RichText::new(crate::tl!("The name of this website has letters that can be mistaken for others. It is written here so that it cannot be mistaken. Download only if you know this website."))
                    .color(t.warn),
            );
        }
        if st.state == PackState::Other {
            ui.label(
                RichText::new(crate::tl!("You already have a different catalog with this name. Tick the box if you want to replace yours. You will be asked again first."))
                    .color(t.warn),
            );
        }
        if let Err(why) = &row.from {
            ui.label(RichText::new(crate::tf!("It cannot be downloaded: {reason}. Ask the person who made the plan.", reason = why)).color(t.warn));
        }
    });
}

/// The question of its own before a catalog of the same name goes.
fn replace_question(ui: &mut egui::Ui, row: &Row, show: &mut Shown) {
    let t = Tokens::get();
    let pack = &row.status.pack;
    ui.label(RichText::new(crate::tf!("Replace your catalog {name}?", name = pack.name)).strong().size(16.0));
    ui.add_space(4.0);
    ui.label(crate::tl!(
        "You already have a different catalog with this name, and you can keep only one of them. If you replace yours, other plans that use it may show plain shapes."
    ));
    ui.add_space(6.0);
    let place = |ui: &mut egui::Ui, name: &str, address: &str| {
        ui.label(RichText::new(name).color(t.text_dim));
        ui.add(egui::Label::new(RichText::new(address).monospace()).wrap());
        ui.add_space(4.0);
    };
    let shown = |pack: &PlanPack| pack.check().map_or_else(|_| shown_name(&pack.address, LONG_ADDRESS), |a| shown_address(&a));
    let have = row
        .status
        .installed
        .as_ref()
        .filter(|_| !row.status.from_folder)
        .map_or_else(|| crate::tl!("a folder, or an unknown address").to_string(), shown);
    place(ui, crate::tl!("Your catalog comes from"), &have);
    place(ui, crate::tl!("The catalog for this plan comes from"), &shown(pack));
    buttons(ui, |ui| {
        let (yes, no) = (crate::tl!("Replace"), crate::tl!("Keep Mine"));
        show.button(ui, egui::Button::new(yes).min_size(vec2(96.0, 24.0)), yes, true, Answer::Replace(true));
        let keep = egui::Button::new(RichText::new(no).color(t.text)).fill(t.accent).min_size(vec2(110.0, 24.0));
        show.button(ui, keep, no, true, Answer::Replace(false));
    });
}

/// The corner where work that goes on beside the plan is shown.
fn corner(ctx: &egui::Context, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    let t = Tokens::get();
    egui::Area::new(egui::Id::new(id)).order(egui::Order::Foreground).anchor(egui::Align2::RIGHT_BOTTOM, vec2(-16.0, -48.0)).show(ctx, |ui| {
        egui::Frame::NONE.fill(t.panel).stroke(egui::Stroke::new(1.0, t.accent)).corner_radius(6.0).inner_margin(12.0).show(ui, |ui| {
            ui.set_width(300.0);
            add(ui);
        });
    });
}

fn show_filling(app: &CadApp, ctx: &egui::Context) {
    let Some(filler) = &app.catalogs.filler else { return };
    let (done, of) = filler.parts();
    let text = if filler.is_read() {
        crate::tl!("Putting the real things into your plan. CADCraft may stop responding for a minute or two. Please wait.").to_string()
    } else {
        crate::tf!("Loading things from your catalogs: {done} of {count}", done = done, count = of)
    };
    corner(ctx, "cc_catalogs_filling", |ui| {
        let line = ui.add(egui::Label::new(text).wrap());
        ui.add(egui::ProgressBar::new(done as f32 / of.max(1) as f32)).labelled_by(line.id);
    });
}

fn show_outcome(app: &mut CadApp, ctx: &egui::Context) {
    let Some(lines) = &app.catalogs.outcome else { return };
    let mut close = false;
    corner(ctx, "cc_catalogs_outcome", |ui| {
        for line in lines {
            let shown = ui.add(egui::Label::new(line).wrap());
            ui.ctx().accesskit_node_builder(shown.id, |node| node.set_live(egui::accesskit::Live::Polite));
        }
        buttons(ui, |ui| close = plain_button(ui, crate::tl!("Close")).clicked());
    });
    if close {
        app.catalogs.outcome = None;
    }
}

/// What a press in the list means.
enum Act {
    Edit(PlanPack),
    Remove(String),
    LeaveOut(String, bool),
    Add,
    Save,
    Discard,
    Get,
}

/// Catalogs of This Drawing: the list, with what can be changed in it.
pub(crate) fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let mut act = None;
    let list = app.session.doc().map(|d| pack_status(&d.arch, &app.session.library)).unwrap_or_default();
    let private: usize =
        app.session.doc().map(|d| private_items(&d.arch, &app.session.library)).unwrap_or_default().iter().map(|p| p.items.len()).sum();
    let mut form = app.catalogs.form.take();
    let t = Tokens::get();
    let title = crate::tl!("Catalogs of This Drawing");
    let window = egui::Window::new(title).id(egui::Id::unique("cc_catalogs")).open(open).collapsible(false).default_width(WIDTH);
    window.pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(ctx, |ui| {
        ui.label(crate::tl!("This drawing uses things from these catalogs. People who open the drawing without them are asked if they want to download them."));
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
            if list.is_empty() {
                ui.label(RichText::new(crate::tl!("None yet. When you use something from a catalog that can be downloaded, the catalog is added here.")).color(t.text_dim));
            }
            for (i, st) in list.iter().enumerate() {
                list_row(ui, i, st, &mut act);
                ui.add_space(6.0);
            }
        });
        if private > 0 {
            let said = crate::i18n::count(
                private as u64,
                "{n} kind of thing is from your own folder or from a catalog that cannot be downloaded. It is saved in the drawing, so other people can see it.",
                "{n} kinds of things are from your own folders or from catalogs that cannot be downloaded. They are saved in the drawing, so other people can see them.",
            );
            ui.label(RichText::new(said).color(t.text_dim));
        }
        match &mut form {
            Some(form) => edit_form(ui, form, &mut act),
            None => buttons(ui, |ui| {
                if !app.catalogs.downloads() && list.iter().any(PackStatus::is_missing) && main_button(ui, crate::tl!("Download...")).clicked() {
                    act = Some(Act::Get);
                }
                if plain_button(ui, crate::tl!("Add...")).clicked() {
                    act = Some(Act::Add);
                }
            }),
        }
        if !app.catalogs.refused.is_empty() {
            ui.label(RichText::new(&app.catalogs.refused).color(t.warn));
        }
    });
    app.catalogs.form = form;
    if let Some(act) = act {
        run_act(app, act);
    }
}

fn list_row(ui: &mut egui::Ui, i: usize, st: &PackStatus, act: &mut Option<Act>) {
    let t = Tokens::get();
    egui::Frame::NONE.fill(t.list_bg).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(4.0).inner_margin(8.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(st.title()).strong()).wrap());
        let state = match st.state {
            PackState::Installed => match st.other_version() {
                Some("") => crate::tl!("You have another version of it").to_string(),
                Some(v) => crate::tf!("You have version {version} of it", version = v),
                None if st.from_folder => crate::tl!("You have it, installed from a folder").to_string(),
                None => crate::tl!("You have it").to_string(),
            },
            PackState::Missing => crate::tl!("You do not have it").to_string(),
            PackState::Other if st.from_folder => crate::tl!("You have a different catalog with this name, installed from a folder").to_string(),
            PackState::Other => crate::tl!("You have a different catalog with this name").to_string(),
        };
        let used = crate::i18n::count(st.used as u64, "{n} thing in this plan comes from it", "{n} things in this plan come from it");
        ui.label(RichText::new(format!("{state}  ·  {used}  ·  {}", size_text(st.pack.bytes))).color(t.text_dim));
        let address = st.pack.check().map_or_else(|_| shown_name(&st.pack.address, LONG_ADDRESS), |a| shown_address(&a));
        ui.add(egui::Label::new(RichText::new(address).monospace().small()).wrap());
        if !st.in_the_way.is_empty() {
            let names = st.in_the_way.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
            ui.label(
                RichText::new(crate::tf!(
                    "Your catalog {name} has things with the same names, so the ones of this catalog are not shown.",
                    name = names
                ))
                .color(t.warn),
            );
        }
        if !st.pack.license.is_empty() {
            ui.add(egui::Label::new(RichText::new(shown_licence(&st.pack.license)).small()).wrap());
        }
        let mut leave_out = st.pack.leave_out;
        let label = crate::tl!("Do not save its models and pictures in the file");
        let hint = crate::tl!("The file becomes smaller. People who open it without the catalog see plain shapes.");
        if ui.checkbox(&mut leave_out, label).on_hover_text(hint).changed() {
            *act = Some(Act::LeaveOut(st.pack.name.clone(), leave_out));
        }
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                if ui.button(crate::tl!("Edit...")).clicked() {
                    *act = Some(Act::Edit(st.pack.clone()));
                }
                if ui.button(crate::tl!("Remove")).clicked() {
                    *act = Some(Act::Remove(st.pack.name.clone()));
                }
            });
        });
    });
}

fn edit_form(ui: &mut egui::Ui, form: &mut Form, act: &mut Option<Act>) {
    ui.separator();
    let new = form.of.is_empty();
    egui::Grid::new("cc_catalog_form").num_columns(2).show(ui, |ui| {
        let mut row = |name: &str, value: &mut String, on: bool| {
            let label = ui.label(name);
            ui.add_enabled(on, egui::TextEdit::singleline(value).desired_width(360.0)).labelled_by(label.id);
            ui.end_row();
        };
        row(crate::tl!("Name"), &mut form.name, new);
        row(crate::tl!("Version"), &mut form.version, true);
        row(crate::tl!("Address"), &mut form.address, true);
        row(crate::tl!("Size in bytes"), &mut form.bytes, true);
        row(crate::tl!("Checksum (SHA-256)"), &mut form.sha256, true);
        row(crate::tl!("Licenses"), &mut form.license, true);
    });
    buttons(ui, |ui| {
        if main_button(ui, crate::tl!("Save")).clicked() {
            *act = Some(Act::Save);
        }
        if plain_button(ui, crate::tl!("Cancel")).clicked() {
            *act = Some(Act::Discard);
        }
    });
}

/// Run command `id` of the list; why it was refused is shown in it.
fn change(app: &mut CadApp, id: &str, p: Value) -> bool {
    app.catalogs.refused = app.run(id, p).err().unwrap_or_default();
    app.catalogs.refused.is_empty()
}

fn run_act(app: &mut CadApp, act: Act) {
    match act {
        Act::Remove(name) => drop(change(app, "library.pack.delete", json!({ "name": name }))),
        Act::LeaveOut(name, on) => drop(change(app, "library.pack", json!({ "name": name, "leaveOut": on }))),
        Act::Edit(p) => app.catalogs.form = Some(Form::of(&p)),
        Act::Add => app.catalogs.form = Some(Form::default()),
        Act::Discard => {
            app.catalogs.form = None;
            app.catalogs.refused.clear();
        }
        Act::Save => {
            let Some(params) = app.catalogs.form.as_ref().map(Form::params) else { return };
            if change(app, "library.pack", params) {
                app.catalogs.form = None;
            }
        }
        Act::Get => {
            ask(app, true);
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
