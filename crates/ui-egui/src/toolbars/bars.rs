//! What a toolbar is, and what can be done with one.
//!
//! A bar belongs to the program or to the user. Only what differs from the program is stored, so
//! someone who changed nothing has no new line in the settings file and sees what they saw.
//! Nothing here draws and nothing here touches a file: this is the data, and it is tested without
//! a window.

use std::borrow::Cow;
use std::collections::BTreeMap;

use super::program;

/// How many of the user's own bars there may be.
pub(crate) const OWN_BARS: usize = 32;
/// How many groups one bar may hold.
pub(crate) const GROUPS: usize = 40;
/// How many buttons one bar may hold.
pub(crate) const BUTTONS: usize = 300;
/// How long a command id may be.
pub(crate) const COMMAND_CHARS: usize = 128;
/// How long a label may be.
pub(crate) const LABEL_CHARS: usize = 200;
/// How long a bar's name may be.
pub(crate) const NAME_CHARS: usize = 64;

/// The five places a bar can live in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Place {
    Toolbar,
    Architecture,
    Drafting,
    Modeling,
    Edit,
}

impl Place {
    /// Every place, in the order they are shown.
    pub(crate) const ALL: [Place; 5] = [
        Place::Toolbar,
        Place::Architecture,
        Place::Drafting,
        Place::Modeling,
        Place::Edit,
    ];

    /// The name this place goes by in a settings file or a toolbar file.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Place::Toolbar => "toolbar",
            Place::Architecture => "architecture",
            Place::Drafting => "drafting",
            Place::Modeling => "modeling",
            Place::Edit => "edit",
        }
    }

    /// The place a name stands for, or `None` when there is no such place.
    pub(crate) fn parse(name: &str) -> Option<Place> {
        Place::ALL.into_iter().find(|place| place.id() == name)
    }
}

/// One button on a bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Button {
    pub command: String,
    pub label: Option<String>,
    pub large: bool,
}

/// A group of buttons on a bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Group {
    pub name: String,
    pub buttons: Vec<Button>,
}

/// One toolbar. `program` says whose it is; `left_out` names the commands taken off a program's
/// bar, so a later version does not put them back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Bar {
    pub place: Place,
    pub name: String,
    pub program: bool,
    pub groups: Vec<Group>,
    pub left_out: Vec<String>,
}

/// The user's toolbars. Empty here: only what differs from the program's bars is stored, and a
/// tool a later version adds turns up on a changed program's bar, never on an own one.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Bars {
    /// A program's bar the user changed, by place.
    changed: BTreeMap<Place, Bar>,
    /// The program's bar as it stood when it was changed, by place, so a later version's new
    /// tools can be found by diffing against it.
    shown: BTreeMap<Place, Bar>,
    /// The user's own bars.
    own: Vec<Bar>,
}

/// Which button a `Remove` means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Which {
    At(usize),
    Command(String),
}

/// What can be done to a bar. `bar: None` means the one that shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    Show { bar: Option<String> },
    New { name: String },
    Copy { bar: Option<String>, name: String },
    Rename { bar: Option<String>, name: String },
    Delete { bar: Option<String> },
    Reset { bar: Option<String> },
    ResetAll,
    Add {
        bar: Option<String>,
        command: String,
        label: Option<String>,
        large: bool,
        group: Option<usize>,
        at: Option<usize>,
    },
    Remove { bar: Option<String>, which: Which },
    Move { bar: Option<String>, at: usize, to: usize },
}

/// A bar as it stands: the program's, or one of the user's own.
enum Found<'a> {
    Program(&'a Bar),
    Own(usize, &'a Bar),
}

impl Bars {
    /// Whether nothing differs from the program.
    pub fn is_default(&self) -> bool {
        self.changed.is_empty() && self.own.is_empty()
    }

    /// The bar that shows in a place: the program's, or the changed one with a later version's
    /// new tools put on it.
    pub fn shown(&self, place: Place) -> Cow<'_, Bar> {
        match self.changed.get(&place) {
            Some(bar) => Cow::Owned(self.grown(place, bar)),
            None => Cow::Borrowed(program::program_bar(place)),
        }
    }

    /// The names of the bars in a place, the program's first.
    pub fn names(&self, place: Place) -> Vec<String> {
        let mut out = vec![program::program_bar(place).name.clone()];
        out.extend(
            self.own
                .iter()
                .filter(|bar| bar.place == place)
                .map(|bar| bar.name.clone()),
        );
        out
    }

    /// Do one thing to one bar.
    pub fn apply(&mut self, place: Place, op: Op) -> Result<(), String> {
        match op {
            Op::Show { bar } => self.show(place, bar),
            Op::New { name } => self.new_bar(place, &name),
            Op::Copy { bar, name } => self.copy(place, bar.as_deref(), &name),
            Op::Rename { bar, name } => self.rename(place, bar.as_deref(), &name),
            Op::Delete { bar } => self.delete(place, bar.as_deref()),
            Op::Reset { bar } => self.reset(place, bar.as_deref()),
            Op::ResetAll => self.reset_all(),
            Op::Add { bar, command, label, large, group, at } => {
                self.add(place, bar.as_deref(), &command, label.as_deref(), large, group, at)
            }
            Op::Remove { bar, which } => self.remove(place, bar.as_deref(), which),
            Op::Move { bar, at, to } => self.move_button(place, bar.as_deref(), at, to),
        }
    }

    /// The program's bar of a place as it stands, changed or not.
    fn standing(&self, place: Place) -> &Bar {
        match self.changed.get(&place) {
            Some(bar) => bar,
            None => program::program_bar(place),
        }
    }

    /// A changed program's bar with the tools a later version added put on it.
    fn grown(&self, place: Place, bar: &Bar) -> Bar {
        let had = match self.shown.get(&place) {
            Some(had) => had,
            None => return bar.clone(),
        };
        let mut out = bar.clone();
        for group in &program::program_bar(place).groups {
            for button in &group.buttons {
                let on_bar = out
                    .groups
                    .iter()
                    .any(|g| g.buttons.iter().any(|b| b.command == button.command));
                if on_bar || bar.left_out.iter().any(|c| *c == button.command) {
                    continue;
                }
                let at = out
                    .groups
                    .iter()
                    .position(|g| g.name == group.name)
                    .unwrap_or_else(|| out.groups.len().saturating_sub(1));
                if at >= out.groups.len() {
                    out.groups.push(Group { name: String::new(), buttons: Vec::new() });
                }
                out.groups[at].buttons.push(button.clone());
            }
        }
        out
    }

    /// Change one bar and store it: a program's bar goes to `changed`, and out of there again when
    /// it is the program's bar once more; an own bar is changed where it stands.
    fn change(
        &mut self,
        place: Place,
        name: Option<&str>,
        f: impl FnOnce(&mut Bar) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut bar = match self.find(place, name)? {
            Found::Program(_) => Bar {
                place,
                name: program::program_bar(place).name.to_string(),
                program: true,
                groups: Vec::new(),
                left_out: Vec::new(),
            },
            Found::Own(i, _) => Bar {
                place,
                name: self.own[i].name.clone(),
                program: false,
                groups: Vec::new(),
                left_out: Vec::new(),
            },
        };
        f(&mut bar)?;
        if bar.program {
            if bar == *program::program_bar(place) {
                self.changed.remove(&place);
                self.shown.remove(&place);
            } else {
                self.shown
                    .entry(place)
                    .or_insert_with(|| program::program_bar(place).clone());
                self.changed.insert(place, bar);
            }
        } else if let Some(i) = self
            .own
            .iter()
            .position(|b| b.place == place && eq_name(&b.name, &bar.name))
        {
            self.own[i] = bar;
        }
        Ok(())
    }

    fn find(&self, place: Place, name: Option<&str>) -> Result<Found<'_>, String> {
        let want = match name {
            None => return Ok(Found::Program(self.standing(place))),
            Some(want) => want.trim(),
        };
        if let Some(i) = self
            .own
            .iter()
            .position(|bar| bar.place == place && eq_name(&bar.name, want))
        {
            return Ok(Found::Own(i, &self.own[i]));
        }
        if eq_name(&program::program_bar(place).name, want) {
            return Ok(Found::Program(self.standing(place)));
        }
        Err(format!("`bar`: there is no bar `{want}`"))
    }

    fn show(&mut self, place: Place, bar: Option<String>) -> Result<(), String> {
        match bar {
            None => {
                self.own.retain(|b| b.place != place);
                Ok(())
            }
            Some(name) => {
                self.find(place, Some(&name))?;
                self.own.retain(|b| b.place != place);
                self.own.push(Bar {
                    place,
                    name: name.clone(),
                    program: false,
                    groups: Vec::new(),
                    left_out: Vec::new(),
                });
                Ok(())
            }
        }
    }

    fn new_bar(&mut self, place: Place, name: &str) -> Result<(), String> {
        let name = check_name(name)?;
        self.take_slot(place)?;
        if self.own.iter().any(|bar| bar.place == place && eq_name(&bar.name, &name)) {
            return Err(format!("`name`: there is a bar `{name}` already"));
        }
        self.own.push(Bar {
            place,
            name: name.clone(),
            program: false,
            groups: vec![Group { name: String::new(), buttons: Vec::new() }],
            left_out: Vec::new(),
        });
        Ok(())
    }

    fn copy(&mut self, place: Place, bar: Option<&str>, name: &str) -> Result<(), String> {
        let name = check_name(name)?;
        let found = self.find(place, bar)?;
        let source = match found {
            Found::Program(bar) => bar.clone(),
            Found::Own(_, bar) => bar.clone(),
        };
        self.take_slot(place)?;
        if self.own.iter().any(|b| b.place == place && eq_name(&b.name, &name)) {
            return Err(format!("`name`: there is a bar `{name}` already"));
        }
        self.own.push(Bar {
            place,
            name: name.clone(),
            program: false,
            groups: source.groups,
            left_out: Vec::new(),
        });
        Ok(())
    }

    fn rename(&mut self, place: Place, bar: Option<&str>, name: &str) -> Result<(), String> {
        let name = check_name(name)?;
        let found = self.find(place, bar)?;
        if let Found::Program(_) = found {
            let program = program::program_bar(place);
            return Err(format!(
                "`bar`: {} belongs to the program: copy it and change the copy",
                program.name
            ));
        }
        if self.own.iter().any(|b| b.place == place && eq_name(&b.name, &name)) {
            return Err(format!("`name`: there is a bar `{name}` already"));
        }
        if let Found::Own(i, _) = found {
            self.own[i].name = name;
        }
        Ok(())
    }

    fn delete(&mut self, place: Place, bar: Option<&str>) -> Result<(), String> {
        let found = self.find(place, bar)?;
        if let Found::Program(_) = found {
            let program = program::program_bar(place);
            return Err(format!(
                "`bar`: {} belongs to the program: copy it and change the copy",
                program.name
            ));
        }
        if let Found::Own(i, _) = found {
            self.own.remove(i);
        }
        Ok(())
    }

    fn reset(&mut self, place: Place, bar: Option<&str>) -> Result<(), String> {
        let found = self.find(place, bar)?;
        match found {
            Found::Program(_) => {
                self.changed.remove(&place);
                self.shown.remove(&place);
            }
            Found::Own(i, _) => {
                self.own[i].groups = program::program_bar(place).groups.clone();
                self.own[i].left_out.clear();
            }
        }
        Ok(())
    }

    fn reset_all(&mut self) -> Result<(), String> {
        self.changed.clear();
        self.shown.clear();
        self.own.clear();
        Ok(())
    }

    fn add(
        &mut self,
        place: Place,
        bar: Option<&str>,
        command: &str,
        label: Option<&str>,
        large: bool,
        group: Option<usize>,
        at: Option<usize>,
    ) -> Result<(), String> {
        if !program::look(place, command).known {
            return Err(format!("`command`: there is no command `{command}`"));
        }
        if command.len() > COMMAND_CHARS {
            return Err(format!("`command`: too long"));
        }
        if let Some(l) = label {
            if l.len() > LABEL_CHARS {
                return Err(format!("`label`: too long"));
            }
        }
        self.change(place, bar, |b| {
            let total = b.groups.iter().map(|g| g.buttons.len()).sum();
            let at = at.unwrap_or(total);
            if at > total {
                return Err(format!("`at` must be from 0 to {total}"));
            }
            if total >= BUTTONS {
                return Err(format!("there are already {BUTTONS} buttons on the bar"));
            }
            if b.groups.is_empty() {
                b.groups.push(Group { name: String::new(), buttons: Vec::new() });
            }
            if b.groups.len() >= GROUPS {
                return Err(format!("there are already {GROUPS} groups on the bar"));
            }
            let g = match group {
                Some(g) => g,
                None => group_of(b, at),
            };
            let slot = b
                .groups
                .get_mut(g)
                .ok_or_else(|| format!("`group`: there is no group {g}"))?;
            slot.buttons.push(Button {
                command: command.to_string(),
                label: label.map(|l| l.to_string()),
                large,
            });
            if b.program {
                b.left_out.retain(|c| c != command);
            }
            Ok(())
        })
    }

    fn remove(&mut self, place: Place, bar: Option<&str>, which: Which) -> Result<(), String> {
        self.change(place, bar, |b| {
            let total = b.groups.iter().map(|g| g.buttons.len()).sum();
            let at = match &which {
                Which::At(i) => *i,
                Which::Command(c) => {
                    let mut hits = 0;
                    let mut found = None;
                    for (gi, g) in b.groups.iter().enumerate() {
                        for (bi, button) in g.buttons.iter().enumerate() {
                            if button.command == *c {
                                hits += 1;
                                found = Some((gi, bi));
                            }
                        }
                    }
                    if hits > 1 {
                        return Err(format!("`command`: table is on the bar twice: say `at`"));
                    }
                    match found {
                        Some((gi, bi)) => {
                            let mut left = 0;
                            for g in b.groups.iter().take(gi) {
                                left += g.buttons.len();
                            }
                            left + bi
                        }
                        None => return Err("`command`: there is no command on the bar".to_string()),
                    }
                }
            };
            if at >= total {
                return Err(format!("`at` must be from 0 to {total}"));
            }
            let mut left = at;
            let mut gone = None;
            for g in b.groups.iter_mut() {
                if left < g.buttons.len() {
                    gone = g.buttons.remove(left);
                    break;
                }
                left -= g.buttons.len();
            }
            let gone = gone.ok_or_else(|| format!("`at` must be from 0 to {total}"))?;
            if b.program {
                b.left_out.push(gone.command);
            }
            if b.groups.len() > 1 {
                b.groups.retain(|g| !g.buttons.is_empty());
            }
            Ok(())
        })
    }

    fn move_button(
        &mut self,
        place: Place,
        bar: Option<&str>,
        at: usize,
        to: usize,
    ) -> Result<(), String> {
        self.change(place, bar, |b| {
            let total = b.groups.iter().map(|g| g.buttons.len()).sum();
            if at >= total {
                return Err(format!("`at` must be from 0 to {total}"));
            }
            let mut left = at;
            let mut gone = None;
            for g in b.groups.iter_mut() {
                if left < g.buttons.len() {
                    gone = g.buttons.remove(left);
                    break;
                }
                left -= g.buttons.len();
            }
            let button = gone.ok_or_else(|| format!("`at` must be from 0 to {total}"))?;
            let left_over = total - 1;
            if to > left_over {
                return Err(format!("`to` must be from 0 to {left_over}"));
            }
            let mut rest = to;
            let mut put = false;
            for g in b.groups.iter_mut() {
                if rest <= g.buttons.len() {
                    g.buttons.insert(rest, button.clone());
                    put = true;
                    break;
                }
                rest -= g.buttons.len();
            }
            if !put {
                return Err(format!("`to` must be from 0 to {left_over}"));
            }
            if b.groups.len() > 1 {
                b.groups.retain(|g| !g.buttons.is_empty());
            }
            Ok(())
        })
    }

    fn take_slot(&mut self, _place: Place) -> Result<(), String> {
        if self.own.len() >= OWN_BARS {
            return Err(format!("there are already {OWN_BARS} bars of your own"));
        }
        Ok(())
    }
}

/// The group a flat position stands in, or the last one when the position is past the end.
fn group_of(bar: &Bar, at: usize) -> usize {
    let mut left = at;
    for (i, g) in bar.groups.iter().enumerate() {
        if left < g.buttons.len() {
            return i;
        }
        left -= g.buttons.len();
    }
    bar.groups.len().saturating_sub(1)
}

fn eq_name(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn check_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("`name`: there is no name".to_string());
    }
    if trimmed.len() > NAME_CHARS {
        return Err(format!("`name`: too long"));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("`name`: it has a control character".to_string());
    }
    Ok(trimmed.to_string())
}
