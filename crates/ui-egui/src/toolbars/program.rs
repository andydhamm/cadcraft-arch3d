//! The program's own bars, made from the tables the program draws from, and what a command looks like on a bar.
//! Nothing here is stored and nothing here draws.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use cadcraft_engine::find_command;

use super::bars::{Bar, Button, Group, Place};
use crate::chrome::TOOLBAR;
use crate::edit_actions;
use crate::icons::Icon;
use crate::menus::UI_COMMANDS;
use crate::palettes::{DRAFTING, MODELING, Tool, architecture::ARCHITECTURE};

/// The program's bar of `place` as it comes.
pub(crate) fn program_bar(place: Place) -> &'static Bar {
    static BARS: LazyLock<[Bar; 5]> = LazyLock::new(|| Place::ALL.map(made));
    &BARS[place as usize]
}

fn button(command: &str, large: bool) -> Button {
    Button { command: command.to_string(), label: None, large }
}

fn made(place: Place) -> Bar {
    let groups = match place {
        Place::Toolbar => {
            TOOLBAR.iter().map(|group| Group { name: String::new(), buttons: group.iter().map(|(_, id, ..)| button(id, false)).collect() }).collect()
        }
        Place::Edit => {
            let mut seen = BTreeSet::new();
            let once = edit_actions::table().filter(|action| seen.insert(action.id));
            vec![Group { name: String::new(), buttons: once.map(|action| button(action.id, false)).collect() }]
        }
        Place::Architecture | Place::Drafting | Place::Modeling => tool_set(place)
            .iter()
            .map(|(name, large, small)| Group {
                name: name.to_string(),
                buttons: large.iter().map(|(_, id, _)| button(id, true)).chain(small.iter().map(|(_, id, _)| button(id, false))).collect(),
            })
            .collect(),
    };
    let name = match place {
        Place::Toolbar => "Tool Bar",
        Place::Architecture => "Architecture",
        Place::Drafting => "Drafting",
        Place::Modeling => "Modeling",
        Place::Edit => "Edit Toolbar",
    };
    Bar { place, name: name.to_string(), program: true, groups, left_out: Vec::new() }
}

/// The table of a tab of the Tool Sets; empty for the other places.
fn tool_set(place: Place) -> &'static [(&'static str, &'static [Tool], &'static [Tool])] {
    match place {
        Place::Architecture => ARCHITECTURE,
        Place::Drafting => DRAFTING,
        Place::Modeling => MODELING,
        Place::Toolbar | Place::Edit => &[],
    }
}

/// What a button of a command shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look {
    pub icon: Option<Icon>,
    /// In English; the command itself when this version does not have it.
    pub label: String,
    pub shortcut: Option<&'static str>,
    /// This version has the command.
    pub known: bool,
}

/// How `command` looks on the bar of `place`: as the program's own table of that place has it, else as any of them has
/// it, else by the name it has in the menus, without a picture.
pub(crate) fn look(place: Place, command: &str) -> Look {
    let of = |place: Place| -> Option<(Icon, &'static str, Option<&'static str>)> {
        match place {
            Place::Toolbar => TOOLBAR.iter().copied().flatten().find(|t| t.1 == command).map(|t| (t.0, t.2, t.3)),
            Place::Edit => edit_actions::table().find(|a| a.id == command).map(|a| (a.icon, a.label, None)),
            _ => tool_set(place).iter().flat_map(|(_, large, small)| large.iter().chain(*small)).find(|t| t.1 == command).map(|t| (t.0, t.2, None)),
        }
    };
    let (spec, ui) = (find_command(command), UI_COMMANDS.iter().find(|c| c.0 == command));
    // Some of the program's own buttons run a short form (`u`) or what only the window does (`export`).
    let own = Place::ALL.into_iter().filter(|p| *p != Place::Edit || place == Place::Edit).any(|p| of(p).is_some());
    let known = spec.is_some() || ui.is_some() || own;
    let named = spec.map(|c| (c.label, c.shortcut)).or_else(|| ui.map(|c| (c.1, c.3)));
    let table = of(place).or_else(|| Place::ALL.into_iter().find_map(of));
    let label = table.map(|t| t.1).or(named.map(|n| n.0)).filter(|label| !label.is_empty()).unwrap_or(command).to_string();
    Look { icon: table.map(|t| t.0), label, shortcut: table.and_then(|t| t.2).or(named.and_then(|n| n.1)), known }
}

/// What stands on a button without a picture: the first letters of the first two words of its label, or the first two
/// letters of the only one.
pub(crate) fn initials(label: &str) -> String {
    let mut words = label.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric));
    let letters = |word: &str, n: usize| -> String { word.chars().filter(|c| c.is_alphanumeric()).take(n).collect() };
    match (words.next(), words.next()) {
        (Some(a), Some(b)) => (letters(a, 1) + &letters(b, 1)).to_uppercase(),
        (Some(a), None) => {
            let two = letters(a, 2);
            two.chars().take(1).flat_map(char::to_uppercase).chain(two.chars().skip(1)).collect()
        }
        _ => label.trim().chars().take(2).collect(),
    }
}
