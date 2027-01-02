use super::*;
use crate::edit_actions;
use crate::palettes::{DRAFTING, MODELING, architecture::ARCHITECTURE};
use crate::toolbars::program::initials;

fn commands(bar: &Bar) -> Vec<&str> {
    bar.buttons().map(|b| b.command.as_str()).collect()
}

/// The lengths of the groups.
fn sizes(bar: &Bar) -> Vec<usize> {
    bar.groups.iter().map(|g| g.buttons.len()).collect()
}

fn named(name: &str) -> Option<String> {
    Some(name.to_string())
}

fn add(command: &str, group: Option<usize>, at: Option<usize>) -> Op {
    Op::Add { bar: None, command: command.into(), label: None, large: false, group, at }
}

fn remove(at: usize) -> Op {
    Op::Remove { bar: None, which: Which::At(at) }
}

/// Every refusal changes nothing.
fn refused(bars: &mut Bars, place: Place, op: Op) -> String {
    let before = bars.clone();
    let why = bars.apply(place, op.clone()).expect_err(&format!("{op:?} was done"));
    assert!(*bars == before, "{op:?} was refused and changed something");
    why
}

#[test]
fn the_program_has_the_bars_it_had() {
    let bars = Bars::default();
    assert!(bars.is_default());
    let tool_bar = bars.shown(Place::Toolbar);
    assert_eq!((tool_bar.name.as_str(), sizes(&tool_bar)), ("Tool Bar", crate::chrome::TOOLBAR.iter().map(|g| g.len()).collect()));
    assert_eq!(commands(&tool_bar), crate::chrome::TOOLBAR.iter().copied().flatten().map(|t| t.1).collect::<Vec<_>>());
    for (place, name, table) in
        [(Place::Architecture, "Architecture", ARCHITECTURE), (Place::Drafting, "Drafting", DRAFTING), (Place::Modeling, "Modeling", MODELING)]
    {
        let bar = bars.shown(place);
        assert_eq!((bar.name.as_str(), bar.groups.len()), (name, table.len()));
        for (group, (name, large, small)) in bar.groups.iter().zip(table) {
            assert_eq!(group.name, *name);
            let want: Vec<(&str, bool)> = large.iter().map(|t| (t.1, true)).chain(small.iter().map(|t| (t.1, false))).collect();
            assert_eq!(group.buttons.iter().map(|b| (b.command.as_str(), b.large)).collect::<Vec<_>>(), want);
        }
        for tool in table.iter().flat_map(|(_, large, small)| large.iter().chain(*small)) {
            let seen = look(place, tool.1);
            assert_eq!((seen.icon, seen.label.as_str()), (Some(tool.0), tool.2), "{}", tool.1);
        }
    }
    let edit = bars.shown(Place::Edit);
    assert_eq!((edit.name.as_str(), edit.groups.len()), ("Edit Toolbar", 1));
    let mut once = commands(&edit);
    assert!(edit_actions::table().all(|a| once.contains(&a.id)));
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), edit.buttons().count(), "an action stands there twice");
    for place in Place::ALL {
        let bar = bars.shown(place);
        assert!(bar.program && bar.place == place && bar.left_out.is_empty() && Place::of(place.id()) == Some(place));
        assert_eq!(bars.names(place), [bar.name.clone()]);
        let nothing: Vec<&Button> = bar.buttons().filter(|b| !look(place, &b.command).known).collect();
        assert!(nothing.is_empty(), "{} has buttons of nothing: {nothing:?}", bar.name);
        assert!(bar.groups.len() <= MOST_GROUPS && bar.buttons().count() <= MOST_BUTTONS);
    }
    // What is on no bar goes by its name in the menus and has no picture; what is nowhere goes by its command.
    let seen = look(Place::Drafting, "qsave");
    assert_eq!((seen.label.as_str(), seen.shortcut, seen.icon.is_some()), ("Save", Some("Cmd+S"), true));
    let seen = look(Place::Toolbar, "ui.dialog.toolbars");
    assert_eq!((seen.label.as_str(), seen.icon, seen.known), ("Customize Toolbars...", None, true));
    let seen = look(Place::Toolbar, "wall.fly");
    assert_eq!((seen.label.as_str(), seen.icon, seen.known), ("wall.fly", None, false));
    assert!(look(Place::Edit, "all.settings").known && !look(Place::Toolbar, "all.settings").known);
    assert_eq!(["Split Wall", "Line", "3D Mouse...", "& x", "Über alles", "…", ""].map(initials), ["SW", "Li", "3M", "X", "ÜA", "…", ""]);
}

#[test]
fn a_change_touches_one_bar_only() {
    let mut bars = Bars::default();
    bars.apply(Place::Drafting, remove(0)).unwrap();
    assert!(!bars.shown(Place::Drafting).has("line"));
    for place in Place::ALL.into_iter().filter(|p| *p != Place::Drafting) {
        assert_eq!(*bars.shown(place), *program_bar(place));
    }
    bars.apply(Place::Drafting, Op::New { name: " Mine ".into() }).unwrap();
    assert_eq!((bars.shown(Place::Drafting).name.as_str(), bars.shown(Place::Drafting).groups.len()), ("Mine", 0));
    bars.apply(Place::Drafting, add("wall", None, None)).unwrap();
    bars.apply(Place::Drafting, Op::Copy { bar: named("drafting"), name: "Second".into() }).unwrap();
    assert!(!bars.shown(Place::Drafting).has("line"), "the copy is one of the bar as it is now");
    bars.apply(Place::Drafting, add("circle", None, Some(0))).unwrap();
    assert_eq!(bars.names(Place::Drafting), ["Drafting", "Mine", "Second"]);
    assert_eq!(bars.names(Place::Modeling), ["Modeling"]);
    bars.apply(Place::Drafting, Op::Show { bar: named("MINE") }).unwrap();
    let mine = bars.shown(Place::Drafting).into_owned();
    assert_eq!((mine.groups[0].name.as_str(), commands(&mine), mine.program), ("My Tools", vec!["wall"], false));
    // One that does not show is changed by its name, and the one that shows stays.
    bars.apply(Place::Drafting, Op::Remove { bar: named("Second"), which: Which::At(0) }).unwrap();
    assert_eq!(*bars.shown(Place::Drafting), mine);
    bars.apply(Place::Drafting, Op::Rename { bar: None, name: "mine".into() }).unwrap();
    assert_eq!(bars.shown(Place::Drafting).name, "mine", "the same name in other letters is no other bar");
    // Reset gives an own bar the program's buttons, also those that were taken off the program's.
    bars.apply(Place::Drafting, Op::Reset { bar: None }).unwrap();
    assert_eq!(bars.shown(Place::Drafting).groups, program_bar(Place::Drafting).groups);
    bars.apply(Place::Drafting, Op::Delete { bar: None }).unwrap();
    assert!(bars.shown(Place::Drafting).program && !bars.shown(Place::Drafting).has("line"), "the program's shows, as it was changed");
    bars.apply(Place::Modeling, Op::ResetAll).unwrap();
    assert!(bars.is_default());
}

#[test]
fn changed_back_is_not_changed() {
    let mut bars = Bars::default();
    let here = Place::Toolbar;
    // Taken off and put back where it was.
    bars.apply(here, Op::Remove { bar: None, which: Which::Command("open".into()) }).unwrap();
    assert!(!bars.is_default() && bars.shown(here).left_out == ["open"]);
    bars.apply(here, add("open", None, Some(1))).unwrap();
    assert!(bars.is_default());
    // Put on and taken off again: of a tool that never was the program's nothing is remembered.
    bars.apply(here, add("wall", Some(1), None)).unwrap();
    assert_eq!(commands(&bars.shown(here))[4..7], ["u", "redo", "wall"]);
    bars.apply(here, remove(6)).unwrap();
    assert!(bars.is_default());
    // A second one of a tool, and the first again: one is still there.
    bars.apply(here, add("new", None, Some(0))).unwrap();
    bars.apply(here, remove(1)).unwrap();
    assert!(bars.is_default());
    bars.apply(here, Op::Move { bar: None, at: 0, to: 2 }).unwrap();
    assert_eq!(commands(&bars.shown(here))[..4], ["open", "qsave", "new", "saveas"]);
    bars.apply(here, Op::Move { bar: None, at: 2, to: 0 }).unwrap();
    assert!(bars.is_default());
    // The last of a group stays in it when it goes nowhere.
    bars.apply(here, Op::Move { bar: None, at: 3, to: 3 }).unwrap();
    assert!(bars.is_default());
    bars.apply(here, remove(0)).unwrap();
    bars.apply(here, Op::Reset { bar: None }).unwrap();
    assert!(bars.is_default());
    // The label the program gives it anyway is not another one.
    bars.apply(here, remove(0)).unwrap();
    bars.apply(here, Op::Add { bar: None, command: "NEW".into(), label: named("New Drawing"), large: true, group: None, at: Some(0) }).unwrap();
    assert!(bars.is_default());
}

#[test]
fn positions_count_through_the_groups() {
    let mut bars = Bars::default();
    let here = Place::Toolbar;
    let all = program_bar(here).buttons().count();
    // Before the first of the second group: it is the first of that group then.
    bars.apply(here, add("wall", None, Some(4))).unwrap();
    assert_eq!(sizes(&bars.shown(here))[..2], [4, 3]);
    // The same place, in the first group, when that is said.
    bars.apply(here, add("door", Some(0), Some(4))).unwrap();
    assert_eq!((sizes(&bars.shown(here))[..2].to_vec(), commands(&bars.shown(here))[3..6].to_vec()), (vec![5, 3], vec!["saveas", "door", "wall"]));
    bars.apply(here, add("window", None, Some(all + 2))).unwrap();
    assert_eq!(commands(&bars.shown(here)).last(), Some(&"window"));
    assert_eq!(refused(&mut bars, here, add("line", None, Some(all + 4))), format!("`at` must be from 0 to {}", all + 3));
    assert_eq!(refused(&mut bars, here, remove(all + 3)), format!("`at` must be from 0 to {}", all + 2));
    assert_eq!(refused(&mut bars, here, Op::Move { bar: None, at: all + 3, to: 0 }), format!("`at` must be from 0 to {}", all + 2));
    assert_eq!(refused(&mut bars, here, Op::Move { bar: None, at: 0, to: all + 3 }), format!("`to` must be from 0 to {}", all + 2));
    assert_eq!(refused(&mut bars, here, add("line", Some(0), Some(6))), "`at` must be from 0 to 5 in group 0");
    assert_eq!(refused(&mut bars, here, add("line", Some(99), None)), format!("`group` must be from 0 to {}", sizes(&bars.shown(here)).len() - 1));

    bars.apply(here, Op::New { name: "Mine".into() }).unwrap();
    assert_eq!(refused(&mut bars, here, remove(0)), "`at`: there is no button on the bar");
    for (at, command) in ["table", "line", "table", "arc"].into_iter().enumerate() {
        bars.apply(here, add(command, None, Some(at))).unwrap();
    }
    let by_command = |command: &str| Op::Remove { bar: None, which: Which::Command(command.into()) };
    assert_eq!(refused(&mut bars, here, by_command("table")), "`command`: table is on the bar twice: say `at`");
    assert_eq!(refused(&mut bars, here, by_command("circle")), "`command`: circle is not on the bar");
    // Taken out first, then counted in what is left.
    bars.apply(here, Op::Move { bar: None, at: 0, to: 3 }).unwrap();
    assert_eq!(commands(&bars.shown(here)), ["line", "table", "arc", "table"]);
    for _ in 0..4 {
        bars.apply(here, remove(0)).unwrap();
    }
    assert_eq!(sizes(&bars.shown(here)), [0], "the only group stays");
    // A group that is emptied goes, by taking off and by moving.
    bars.apply(here, Op::Copy { bar: named("Tool Bar"), name: "Two".into() }).unwrap();
    let groups = bars.shown(here).groups.len();
    bars.apply(here, Op::Reset { bar: None }).unwrap();
    for to in [0, 0] {
        bars.apply(here, Op::Move { bar: None, at: 4 + usize::from(to > 0), to }).unwrap();
        bars.apply(here, Op::Move { bar: None, at: 5, to }).unwrap();
    }
    assert!(bars.shown(here).groups.len() < groups && bars.shown(here).groups.iter().all(|g| !g.buttons.is_empty()));
}

#[test]
fn the_programs_bar_is_not_renamed_or_deleted() {
    let mut bars = Bars::default();
    let here = Place::Toolbar;
    let whose = "`bar`: Tool Bar belongs to the program: copy it and change the copy";
    for bar in [None, named("tool bar")] {
        assert_eq!(refused(&mut bars, here, Op::Rename { bar: bar.clone(), name: "Mine".into() }), whose);
        assert_eq!(refused(&mut bars, here, Op::Delete { bar }), whose);
    }
    bars.apply(here, Op::Copy { bar: None, name: "Mine".into() }).unwrap();
    assert_eq!(refused(&mut bars, here, Op::New { name: "MINE".into() }), "`name`: there is a bar `Mine` already");
    assert_eq!(refused(&mut bars, here, Op::New { name: "tool bar".into() }), "`name`: there is a bar `Tool Bar` already");
    assert_eq!(refused(&mut bars, here, Op::Rename { bar: None, name: "Tool Bar".into() }), "`name`: there is a bar `Tool Bar` already");
    assert_eq!(refused(&mut bars, here, Op::Show { bar: named("His") }), "`bar`: there is no bar `His`");
    for name in ["", "   ", "a\nb", &"x".repeat(65)] {
        assert_eq!(refused(&mut bars, here, Op::New { name: name.into() }), "`name` must be 1 to 64 characters without control characters");
    }
    // Letters count, not bytes; and the same name at another place is another bar.
    bars.apply(here, Op::New { name: "ж".repeat(64) }).unwrap();
    bars.apply(Place::Edit, Op::New { name: "Mine".into() }).unwrap();
    assert_eq!(refused(&mut bars, here, add("no.such", None, None)), "`command`: there is no command `no.such`");
    assert!(refused(&mut bars, here, add(&"x".repeat(129), None, None)).contains("128"));
    let long = Op::Add { bar: None, command: "wall".into(), label: Some("x".repeat(201)), large: false, group: None, at: None };
    assert!(refused(&mut bars, here, long).contains("200"));
    for n in bars.own.len()..MOST_BARS {
        bars.apply(here, Op::New { name: format!("Bar {n}") }).unwrap();
    }
    assert!(refused(&mut bars, here, Op::New { name: "One more".into() }).contains("32"));
    for _ in 0..MOST_BUTTONS {
        bars.apply(here, add("wall", None, None)).unwrap();
    }
    assert!(refused(&mut bars, here, add("wall", None, None)).contains("300"));
    bars.apply(here, Op::Delete { bar: None }).unwrap();
    assert_eq!(bars.shown(here).name, "Tool Bar");
}

#[test]
fn a_tool_of_a_later_version_turns_up_and_one_taken_off_does_not() {
    let here = Place::Drafting;
    let mut bars = Bars::default();
    bars.apply(here, Op::Remove { bar: None, which: Which::Command("circle".into()) }).unwrap();
    bars.apply(here, Op::Copy { bar: None, name: "Mine".into() }).unwrap();
    // As an earlier version would have written it: that one had no arc, and no group "Modify".
    let gone = program_bar(here).groups[1].clone();
    let old = bars.changed.get_mut(&here).unwrap();
    old.groups.remove(1);
    old.groups[0].buttons.retain(|b| b.command != "arc");
    bars.own[0].groups.clone_from(&old.groups);

    assert!(!bars.shown(here).has("arc"), "an own bar never changes by itself");
    bars.apply(here, Op::Show { bar: named("Drafting") }).unwrap();
    let bar = bars.shown(here).into_owned();
    assert_eq!(bar.groups[0].buttons.last().map(|b| b.command.as_str()), Some("arc"), "at the end of the group it has in the program");
    assert!(!bar.has("circle"), "what was taken off stays off");
    let last = &bar.groups[bar.groups.len() - 1].buttons;
    assert!(last.ends_with(&gone.buttons), "a group that is not there: at the end of the last one");
    assert_eq!(bar.buttons().count(), program_bar(here).buttons().count() - 1);
    // Positions count on what is seen, and it is kept as it was seen.
    bars.apply(here, remove(bar.buttons().count() - 1)).unwrap();
    assert_eq!(bars.shown(here).buttons().count(), bar.buttons().count() - 1);
    // Put on again it is no longer left out.
    bars.apply(here, add("circle", None, Some(0))).unwrap();
    assert!(!bars.shown(here).left_out.iter().any(|c| c == "circle"));
}
