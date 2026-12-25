//! Tool Search: type part of a tool's name and run it. It finds everything the menus hold, plus every
//! command that has no menu entry.

use egui::{Key, Modifiers, RichText, vec2};

use crate::CadApp;
use crate::menus::Entry;

/// How many tools the list shows.
const SHOWN: usize = 12;

/// A tool the search can find.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The command it runs.
    pub id: String,
    /// Its name, in the interface language.
    pub label: String,
    /// Where it is in the menus; empty when it is in none.
    pub place: String,
    pub shortcut: Option<String>,
    pub enabled: bool,
}

/// Every tool: menu entries first, in menu order, then the commands without one.
pub fn tools(app: &CadApp) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for (menu, entries) in crate::menus::tree(app) {
        collect(&entries, crate::i18n::t(&menu), &mut out);
    }
    for c in cadcraft_engine::command_specs() {
        if !c.label.is_empty() && !out.iter().any(|f| f.id == c.id) {
            let shortcut = crate::keys::shown(&app.ui.shortcuts, c.id, c.shortcut);
            out.push(Found { id: c.id.into(), label: crate::i18n::t(c.label).into(), place: String::new(), shortcut, enabled: true });
        }
    }
    out
}

fn collect(entries: &[Entry], place: &str, out: &mut Vec<Found>) {
    for e in entries {
        match e {
            Entry::Sub { label, children } => collect(children, &format!("{place} › {}", crate::i18n::t(label)), out),
            Entry::Item { label, id, shortcut, enabled, .. } => out.push(Found {
                id: id.clone(),
                label: crate::i18n::t(label).into(),
                place: place.into(),
                shortcut: shortcut.clone(),
                enabled: *enabled,
            }),
        }
    }
}

/// How well `f` matches the words of `typed`, all of which must be somewhere in it; lower is better.
fn rank(f: &Found, words: &[String], aliases: &dyn Fn(&str) -> bool) -> Option<usize> {
    let (label, place) = (f.label.to_lowercase(), f.place.to_lowercase());
    let id = f.id.to_lowercase();
    let whole = words.join(" ");
    let all = |ok: &dyn Fn(&str) -> bool| words.iter().all(|w| ok(w));
    let starts = |text: &str, w: &str| text.split(|c: char| !c.is_alphanumeric()).any(|part| part.starts_with(w));
    if label == whole || aliases(&f.id) {
        Some(0)
    } else if label.starts_with(&whole) {
        Some(1)
    } else if all(&|w| starts(&label, w)) {
        Some(2)
    } else if all(&|w| label.contains(w)) {
        Some(3)
    } else if all(&|w| label.contains(w) || starts(&place, w) || starts(&id, w)) {
        Some(4)
    } else if all(&|w| label.contains(w) || place.contains(w) || id.contains(w)) {
        Some(5)
    } else {
        None
    }
}

/// The tools that match `typed`, best first; nothing for an empty search.
pub fn search(tools: &[Found], typed: &str) -> Vec<Found> {
    let words: Vec<String> = typed.to_lowercase().split_whitespace().map(str::to_string).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let named = cadcraft_engine::cmd::resolve_alias(&words.join(" "));
    let exact = cadcraft_engine::cmd::find_command(&named).map(|c| c.id);
    let mut found: Vec<(usize, usize, &Found)> =
        tools.iter().enumerate().filter_map(|(i, f)| rank(f, &words, &|id| Some(id) == exact).map(|r| (r, i, f))).collect();
    // A tool that is nowhere in the menus comes after the ones that are; shorter names first.
    found.sort_by_key(|(r, i, f)| (*r, f.place.is_empty(), f.label.chars().count(), *i));
    let mut out: Vec<Found> = Vec::new();
    for (_, _, f) in found {
        if !out.iter().any(|o| o.id == f.id) {
            out.push(f.clone());
        }
    }
    out
}

/// What the window keeps while it is open.
#[derive(Clone, Default)]
struct State {
    typed: String,
    chosen: usize,
    tools: std::sync::Arc<Vec<Found>>,
    /// The pass it was last drawn in: after a gap (another dialog took its place) it opens afresh.
    pass: u64,
}

/// The Tool Search window. Up and Down choose, Enter or a click runs, Esc closes.
pub fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let id = egui::Id::unique("Tool Search");
    let pass = ctx.cumulative_pass_nr();
    let kept: Option<State> = ctx.data(|d| d.get_temp(id)).filter(|s: &State| pass <= s.pass + 1);
    let first = kept.is_none();
    let mut state = kept.unwrap_or_else(|| State { tools: std::sync::Arc::new(tools(app)), ..State::default() });
    state.pass = pass;
    let mut run = None;
    let mut close = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    let (up, down) = ctx.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown)));
    let window = egui::Window::new(crate::tl!("Tool Search")).id(id).open(open).collapsible(false).resizable(false);
    window.anchor(egui::Align2::CENTER_TOP, vec2(0.0, 90.0)).show(ctx, |ui| {
        ui.set_width(460.0);
        let hint = crate::tl!("Type part of a tool's name");
        let field = ui.add(egui::TextEdit::singleline(&mut state.typed).hint_text(hint).desired_width(f32::INFINITY));
        crate::control::record_widget(ui, &field, "Tool Search", "text", None);
        if first {
            field.request_focus();
        }
        if field.changed() {
            state.chosen = 0;
        }
        let found = search(&state.tools, &state.typed);
        let shown = found.len().min(SHOWN);
        if down {
            state.chosen = (state.chosen + 1).min(shown.saturating_sub(1));
        }
        if up {
            state.chosen = state.chosen.saturating_sub(1);
        }
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        for (i, f) in found.iter().take(SHOWN).enumerate() {
            let shortcut = f.shortcut.as_deref().map(|s| crate::menus::shortcut_label(s, ctx.os().is_mac())).unwrap_or_default();
            let place = if f.place.is_empty() { f.id.to_ascii_uppercase() } else { f.place.clone() };
            let row = ui.add_enabled_ui(f.enabled, |ui| {
                ui.horizontal(|ui| {
                    let row = ui.selectable_label(i == state.chosen, &f.label);
                    ui.label(RichText::new(place).small().weak());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(shortcut).small()));
                    row
                })
                .inner
            });
            crate::control::record_widget(ui, &row.inner, &f.label, "button", None);
            if f.enabled && (row.inner.clicked() || enter && i == state.chosen) {
                run = Some(f.id.clone());
            }
        }
        if found.is_empty() && !state.typed.trim().is_empty() {
            ui.label(crate::tl!("No tool has that name."));
        }
        if enter && run.is_none() {
            field.request_focus();
        }
    });
    close |= run.is_some();
    if close {
        *open = false;
    }
    if *open {
        ctx.data_mut(|d| d.insert_temp(id, state));
    } else {
        ctx.data_mut(|d| d.remove_temp::<State>(id));
    }
    if let Some(command) = run {
        // Closed first: the tool may open a dialog of its own.
        app.ui.dialog = None;
        crate::menus::activate(app, &command);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_engine::Session;

    fn app() -> CadApp {
        CadApp::new(Session::new(), crate::Services::default())
    }

    fn ids(app: &CadApp, typed: &str) -> Vec<String> {
        search(&tools(app), typed).into_iter().map(|f| f.id).collect()
    }

    #[test]
    fn a_tool_is_found_by_any_part_of_its_name_its_menu_or_its_id() {
        let app = app();
        assert_eq!(ids(&app, "wall")[0], "wall");
        assert_eq!(ids(&app, "WALL split")[0], "wall.split");
        assert_eq!(ids(&app, "roof auto")[0], "roofauto");
        assert!(ids(&app, "detect").iter().take(4).any(|i| i == "roomdetect"), "{:?}", ids(&app, "detect"));
        assert_eq!(ids(&app, "co")[0], "copy", "a command alias");
        assert!(ids(&app, "level.dow").contains(&"level.down".to_string()));
        assert!(ids(&app, "properties insp").contains(&"ui.panel.properties".to_string()), "window items too");
    }

    #[test]
    fn nothing_typed_finds_nothing_and_no_tool_is_listed_twice() {
        let app = app();
        for typed in ["", "   ", "zzzz no such tool"] {
            assert_eq!(ids(&app, typed), Vec::<String>::new(), "{typed:?}");
        }
        let all = ids(&app, "e");
        let once: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(all.len(), once.len());
        assert!(!all.contains(&"ui.noop".to_string()));
    }

    fn frame(app: &mut CadApp, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input =
            egui::RawInput { events, screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1200.0, 800.0))), ..Default::default() };
        ctx.run_ui(input, |ui| crate::dialogs::show(app, ui.ctx())).textures_delta.clear();
    }

    fn press(key: Key) -> Vec<egui::Event> {
        [true, false].map(|pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }).to_vec()
    }

    #[test]
    fn typing_and_enter_run_the_chosen_tool_and_close_the_window() {
        let (mut app, ctx) = (app(), egui::Context::default());
        app.start("ui.dialog.toolsearch");
        assert_eq!(app.ui.dialog.as_deref(), Some("toolsearch"));
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![egui::Event::Text("tool b".into())]);
        let shown = app.ui.show_toolbar;
        frame(&mut app, &ctx, press(Key::Enter));
        assert_eq!(app.ui.dialog, None);
        assert_ne!(app.ui.show_toolbar, shown, "Tool Bar ran");
        // Opened again it starts empty, and Esc leaves it.
        app.start("ui.dialog.toolsearch");
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, press(Key::Enter));
        assert_eq!(app.ui.dialog.as_deref(), Some("toolsearch"), "nothing typed runs nothing");
        frame(&mut app, &ctx, press(Key::Escape));
        assert_eq!(app.ui.dialog, None);
    }

    #[test]
    fn after_another_dialog_took_its_place_it_opens_empty_and_with_the_keyboard() {
        let (mut app, ctx) = (CadApp::new(cadcraft_engine::Session::new(), crate::Services::default()), egui::Context::default());
        app.start("ui.dialog.toolsearch");
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![egui::Event::Text("wall".into())]);
        app.ui.dialog = None;
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        app.start("ui.dialog.toolsearch");
        frame(&mut app, &ctx, vec![]);
        assert!(ctx.memory(|m| m.focused()).is_some(), "the field has the keyboard");
        frame(&mut app, &ctx, vec![egui::Event::Text("x".into())]);
        let state: State = ctx.data(|d| d.get_temp(egui::Id::unique("Tool Search"))).unwrap();
        assert_eq!(state.typed, "x");
    }
}
