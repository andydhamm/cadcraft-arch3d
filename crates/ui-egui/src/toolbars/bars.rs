//! What a toolbar is, and what can be done with one. A bar belongs to the program or to the user; only what differs from
//! the program is kept. Nothing here draws and nothing here touches a file.

use std::borrow::Cow;
use std::collections::BTreeMap;

use cadcraft_engine::find_command;

use super::program::{look, program_bar};

/// The most bars of their own somebody can have.
pub(crate) const MOST_BARS: usize = 32;
/// The most groups and buttons on a bar.
pub(crate) const MOST_GROUPS: usize = 40;
pub(crate) const MOST_BUTTONS: usize = 300;
/// The most characters of a command, a label and a bar's name.
pub(crate) const LONGEST_COMMAND: usize = 128;
pub(crate) const LONGEST_LABEL: usize = 200;
pub(crate) const LONGEST_NAME: usize = 64;

/// Where a bar is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Place {
    Toolbar,
    Architecture,
    Drafting,
    Modeling,
    Edit,
}

impl Place {
    pub(crate) const ALL: [Place; 5] = [Place::Toolbar, Place::Architecture, Place::Drafting, Place::Modeling, Place::Edit];

    /// Its name in commands and files.
    pub(crate) fn id(self) -> &'static str {
        ["toolbar", "architecture", "drafting", "modeling", "edit"][self as usize]
    }

    pub(crate) fn of(id: &str) -> Option<Place> {
        Place::ALL.into_iter().find(|place| place.id() == id)
    }

    /// A tab of the Tool Sets: groups have names there, and tools are large or small.
    pub(crate) fn is_tool_set(self) -> bool {
        matches!(self, Place::Architecture | Place::Drafting | Place::Modeling)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Button {
    pub command: String,
    /// What it is called when the program does not know: kept for a command of another version.
    pub label: Option<String>,
    pub large: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Group {
    pub name: String,
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Bar {
    pub place: Place,
    pub name: String,
    /// It is the program's, perhaps changed.
    pub program: bool,
    pub groups: Vec<Group>,
    /// The commands that were taken off a bar of the program: they do not come back by themselves.
    pub left_out: Vec<String>,
}

/// Somebody's toolbars. Only what differs from the program: the default is what someone has who changed nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Bars {
    /// The program's bars that were changed.
    pub(super) changed: BTreeMap<Place, Bar>,
    pub(super) own: Vec<Bar>,
    /// The own bar that shows at a place; the program's where none is named.
    pub(super) shown: BTreeMap<Place, String>,
}

/// One thing done with a bar. Where `bar` is `None` the one that shows is meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    Show {
        bar: Option<String>,
    },
    New {
        name: String,
    },
    Copy {
        bar: Option<String>,
        name: String,
    },
    Rename {
        bar: Option<String>,
        name: String,
    },
    Delete {
        bar: Option<String>,
    },
    Reset {
        bar: Option<String>,
    },
    ResetAll,
    Add {
        bar: Option<String>,
        command: String,
        label: Option<String>,
        large: bool,
        group: Option<usize>,
        at: Option<usize>,
    },
    Remove {
        bar: Option<String>,
        which: Which,
    },
    Move {
        bar: Option<String>,
        at: usize,
        /// Counted in what is left when the button is taken out.
        to: usize,
    },
}

/// Which button: by its place, counted from 0 through all groups, or by its command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Which {
    At(usize),
    Command(String),
}

/// A bar that is there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Found {
    Program,
    Own(usize),
}

/// The same name to a person.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Bar {
    pub(crate) fn buttons(&self) -> impl Iterator<Item = &Button> {
        self.groups.iter().flat_map(|group| &group.buttons)
    }

    pub(crate) fn has(&self, command: &str) -> bool {
        self.buttons().any(|button| button.command == command)
    }

    /// The group and the place in it of the button that stands at `at`.
    fn place_of(&self, at: usize) -> Option<(usize, usize)> {
        let mut before = 0;
        for (g, group) in self.groups.iter().enumerate() {
            if at < before + group.buttons.len() {
                return Some((g, at - before));
            }
            before += group.buttons.len();
        }
        None
    }

    /// Take out the button at `at`. An empty group stays: whoever calls this ends with [`Bar::tidy`].
    fn take(&mut self, at: usize) -> Result<Button, String> {
        let Some((group, i)) = self.place_of(at) else {
            return Err(match self.buttons().count() {
                0 => "`at`: there is no button on the bar".to_string(),
                n => format!("`at` must be from 0 to {}", n - 1),
            });
        };
        Ok(self.groups[group].buttons.remove(i))
    }

    /// Put `button` where it will stand at `at`: in the group of the button that stands there now, at the end in the
    /// last one.
    fn put(&mut self, button: Button, at: usize) {
        if self.groups.is_empty() {
            let name = if self.place.is_tool_set() { "My Tools" } else { "" };
            self.groups.push(Group { name: name.to_string(), buttons: Vec::new() });
        }
        let last = self.groups.len() - 1;
        let (group, i) = self.place_of(at).unwrap_or((last, self.groups[last].buttons.len()));
        self.groups[group].buttons.insert(i, button);
    }

    /// Groups without buttons go, except the only one.
    fn tidy(&mut self) {
        if self.groups.iter().all(|group| group.buttons.is_empty()) {
            self.groups.truncate(1);
        } else {
            self.groups.retain(|group| !group.buttons.is_empty());
        }
    }

    fn add(&mut self, button: Button, group: Option<usize>, at: Option<usize>) -> Result<(), String> {
        let all = self.buttons().count();
        if all >= MOST_BUTTONS {
            return Err(format!("`bar`: a bar holds {MOST_BUTTONS} buttons at most"));
        }
        if at.is_some_and(|at| at > all) {
            return Err(format!("`at` must be from 0 to {all}"));
        }
        let command = button.command.clone();
        match group {
            None => self.put(button, at.unwrap_or(all)),
            Some(_) if self.groups.is_empty() => return Err("`group`: the bar has no groups".to_string()),
            Some(g) if g >= self.groups.len() => return Err(format!("`group` must be from 0 to {}", self.groups.len() - 1)),
            Some(g) => {
                let before: usize = self.groups[..g].iter().map(|group| group.buttons.len()).sum();
                let here = self.groups[g].buttons.len();
                let i = at.unwrap_or(before + here);
                if !(before..=before + here).contains(&i) {
                    return Err(format!("`at` must be from {before} to {} in group {g}", before + here));
                }
                self.groups[g].buttons.insert(i - before, button);
            }
        }
        self.left_out.retain(|c| *c != command);
        Ok(())
    }

    fn remove(&mut self, which: &Which) -> Result<(), String> {
        let at = match which {
            Which::At(at) => *at,
            Which::Command(command) => {
                let mut there = self.buttons().enumerate().filter(|(_, b)| b.command == *command).map(|(i, _)| i);
                match (there.next(), there.count()) {
                    (None, _) => return Err(format!("`command`: {command} is not on the bar")),
                    (Some(at), 0) => at,
                    (Some(_), more) => {
                        let times = if more == 1 { "twice".to_string() } else { format!("{} times", more + 1) };
                        return Err(format!("`command`: {command} is on the bar {times}: say `at`"));
                    }
                }
            }
        };
        let gone = self.take(at)?.command;
        self.tidy();
        // Only what the program would put back must be remembered.
        if self.program && !self.has(&gone) && program_bar(self.place).has(&gone) {
            self.left_out.push(gone);
        }
        Ok(())
    }

    fn shift(&mut self, at: usize, to: usize) -> Result<(), String> {
        let mut moved = self.clone();
        let button = moved.take(at)?;
        let left = moved.buttons().count();
        if to > left {
            return Err(format!("`to` must be from 0 to {left}"));
        }
        // Where it stands already it stays, also in its group, whose end that may be.
        if at != to {
            moved.put(button, to);
            moved.tidy();
            *self = moved;
        }
        Ok(())
    }

    /// The tools that `program` has and this changed copy of it neither has nor leaves out, each at the end of the group
    /// of its name, else of the last one: a later version brought them.
    fn grown(&mut self, program: &Bar) {
        for group in &program.groups {
            let new: Vec<Button> = group.buttons.iter().filter(|b| !self.has(&b.command) && !self.left_out.contains(&b.command)).cloned().collect();
            if new.is_empty() {
                continue;
            }
            let named = self.groups.iter().position(|g| !g.name.is_empty() && g.name == group.name);
            match named.or(self.groups.len().checked_sub(1)) {
                Some(i) => self.groups[i].buttons.extend(new),
                None => self.groups.push(Group { name: group.name.clone(), buttons: new }),
            }
        }
    }
}

impl Bars {
    /// Nothing differs from the program.
    pub(crate) fn is_default(&self) -> bool {
        self.changed.is_empty() && self.own.is_empty() && self.shown.is_empty()
    }

    /// The bar that shows at `place`.
    pub(crate) fn shown(&self, place: Place) -> Cow<'_, Bar> {
        self.bar(place, self.showing(place))
    }

    /// The names of the bars of `place`, the program's first.
    pub(crate) fn names(&self, place: Place) -> Vec<String> {
        std::iter::once(program_bar(place).name.clone()).chain(self.own.iter().filter(|b| b.place == place).map(|b| b.name.clone())).collect()
    }

    /// Do `op` at `place`. Refused, nothing is changed.
    pub(crate) fn apply(&mut self, place: Place, op: Op) -> Result<(), String> {
        match op {
            Op::Show { bar } => {
                match self.find(place, bar.as_deref())? {
                    Found::Program => self.shown.remove(&place),
                    Found::Own(i) => self.shown.insert(place, self.own[i].name.clone()),
                };
            }
            Op::New { name } => self.add_own(Bar { place, name, program: false, groups: Vec::new(), left_out: Vec::new() })?,
            Op::Copy { bar, name } => {
                let from = self.bar(place, self.find(place, bar.as_deref())?).into_owned();
                self.add_own(Bar { name, program: false, left_out: Vec::new(), ..from })?;
            }
            Op::Rename { bar, name } => {
                let i = self.find_own(place, bar.as_deref())?;
                let name = self.free_name(place, &name, Some(i))?;
                if self.showing(place) == Found::Own(i) {
                    self.shown.insert(place, name.clone());
                }
                self.own[i].name = name;
            }
            Op::Delete { bar } => {
                let i = self.find_own(place, bar.as_deref())?;
                if self.showing(place) == Found::Own(i) {
                    self.shown.remove(&place);
                }
                self.own.remove(i);
            }
            Op::Reset { bar } => match self.find(place, bar.as_deref())? {
                Found::Program => drop(self.changed.remove(&place)),
                Found::Own(i) => self.own[i].groups.clone_from(&program_bar(place).groups),
            },
            Op::ResetAll => *self = Bars::default(),
            Op::Add { bar, command, label, large, group, at } => {
                let button = button_of(place, command, label, large)?;
                self.change(place, bar.as_deref(), |bar| bar.add(button, group, at))?;
            }
            Op::Remove { bar, which } => self.change(place, bar.as_deref(), |bar| bar.remove(&which))?,
            Op::Move { bar, at, to } => self.change(place, bar.as_deref(), |bar| bar.shift(at, to))?,
        }
        Ok(())
    }

    fn showing(&self, place: Place) -> Found {
        self.shown.get(&place).and_then(|name| self.position(place, name)).map_or(Found::Program, Found::Own)
    }

    fn position(&self, place: Place, name: &str) -> Option<usize> {
        self.own.iter().position(|bar| bar.place == place && same(&bar.name, name))
    }

    /// The bar called `name` at `place`, the one that shows without a name.
    fn find(&self, place: Place, name: Option<&str>) -> Result<Found, String> {
        let Some(name) = name.map(str::trim) else { return Ok(self.showing(place)) };
        if same(name, &program_bar(place).name) {
            return Ok(Found::Program);
        }
        self.position(place, name).map(Found::Own).ok_or_else(|| format!("`bar`: there is no bar `{}`", name.escape_debug()))
    }

    fn find_own(&self, place: Place, name: Option<&str>) -> Result<usize, String> {
        match self.find(place, name)? {
            Found::Own(i) => Ok(i),
            Found::Program => Err(format!("`bar`: {} belongs to the program: copy it and change the copy", program_bar(place).name)),
        }
    }

    /// The bar as it is now, with what a later version brought.
    fn bar(&self, place: Place, found: Found) -> Cow<'_, Bar> {
        match found {
            Found::Own(i) => Cow::Borrowed(&self.own[i]),
            Found::Program => match self.changed.get(&place) {
                None => Cow::Borrowed(program_bar(place)),
                Some(changed) => {
                    let mut bar = changed.clone();
                    bar.grown(program_bar(place));
                    Cow::Owned(bar)
                }
            },
        }
    }

    fn change(&mut self, place: Place, name: Option<&str>, how: impl FnOnce(&mut Bar) -> Result<(), String>) -> Result<(), String> {
        let found = self.find(place, name)?;
        let mut bar = self.bar(place, found).into_owned();
        how(&mut bar)?;
        self.keep(found, bar);
        Ok(())
    }

    /// Keep a changed bar. One of the program that is as it came again is not kept.
    fn keep(&mut self, found: Found, bar: Bar) {
        match found {
            Found::Own(i) => self.own[i] = bar,
            Found::Program if bar == *program_bar(bar.place) => drop(self.changed.remove(&bar.place)),
            Found::Program => drop(self.changed.insert(bar.place, bar)),
        }
    }

    /// Take in a new own bar and show it.
    fn add_own(&mut self, mut bar: Bar) -> Result<(), String> {
        bar.name = self.free_name(bar.place, &bar.name, None)?;
        if self.own.len() >= MOST_BARS {
            return Err(format!("`name`: {MOST_BARS} bars of your own are the most there can be"));
        }
        self.shown.insert(bar.place, bar.name.clone());
        self.own.push(bar);
        Ok(())
    }

    /// `name` as a bar of `place` can be called, when no other than `but` is called so.
    fn free_name(&self, place: Place, name: &str, but: Option<usize>) -> Result<String, String> {
        let name = name.trim();
        if name.chars().any(char::is_control) || !(1..=LONGEST_NAME).contains(&name.chars().count()) {
            return Err(format!("`name` must be 1 to {LONGEST_NAME} characters without control characters"));
        }
        let there = match self.position(place, name).filter(|i| Some(*i) != but) {
            Some(i) => Some(&self.own[i].name),
            None => Some(&program_bar(place).name).filter(|program| same(program, name)),
        };
        there.map_or_else(|| Ok(name.to_string()), |there| Err(format!("`name`: there is a bar `{there}` already")))
    }
}

/// The button of a command this program has.
fn button_of(place: Place, command: String, label: Option<String>, large: bool) -> Result<Button, String> {
    if command.chars().count() > LONGEST_COMMAND {
        return Err(format!("`command` must be {LONGEST_COMMAND} characters at most"));
    }
    if label.as_ref().is_some_and(|l| l.chars().count() > LONGEST_LABEL || l.chars().any(char::is_control)) {
        return Err(format!("`label` must be {LONGEST_LABEL} characters at most, without control characters"));
    }
    // The engine takes its commands in any case; a bar has one way to write them.
    let command = find_command(&command).map_or(command, |spec| spec.id.to_string());
    let seen = look(place, &command);
    if !seen.known {
        return Err(format!("`command`: there is no command `{}`", command.escape_debug()));
    }
    Ok(Button { command, label: label.filter(|l| !l.trim().is_empty() && *l != seen.label), large: large && place.is_tool_set() })
}

#[cfg(test)]
#[path = "bars_tests.rs"]
mod tests;
