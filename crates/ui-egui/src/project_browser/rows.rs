//! The lines of the project browser: what stands in the tree, worked out without a window.

use std::borrow::Cow;
use std::collections::BTreeSet;

use cadcraft_doc::arch::project::{ProjectGroup, ProjectItem, ProjectKind, ProjectRef};

use crate::icons::Icon;

/// One line of the tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Line<'a> {
    Heading {
        group: ProjectGroup,
        /// How many items stand under it, those the search leaves out not counted.
        count: usize,
        closed: bool,
    },
    Item(&'a ProjectItem),
}

/// The line the keyboard is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    Heading(ProjectGroup),
    Item(ProjectRef),
}

impl Line<'_> {
    pub(super) fn spot(&self) -> Spot {
        match self {
            Line::Heading { group, .. } => Spot::Heading(*group),
            Line::Item(item) => Spot::Item(item.item.clone()),
        }
    }

    pub(super) fn is(&self, spot: &Spot) -> bool {
        match (self, spot) {
            (Line::Heading { group, .. }, Spot::Heading(at)) => group == at,
            (Line::Item(item), Spot::Item(at)) => item.item == *at,
            _ => false,
        }
    }
}

/// The lines of `items`, which stand group by group: a heading for every group that has something in it, and its items
/// when it is not in `closed`. While something is searched only what has every word of it counts, and no group is closed.
pub(super) fn lines<'a>(items: &'a [ProjectItem], closed: &BTreeSet<ProjectGroup>, search: &str) -> Vec<Line<'a>> {
    let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
    let mut out = Vec::with_capacity(items.len() + 9);
    for group in items.chunk_by(|a, b| a.group == b.group) {
        let at = out.len();
        out.push(Line::Heading { group: group[0].group, count: 0, closed: words.is_empty() && closed.contains(&group[0].group) });
        out.extend(group.iter().filter(|item| has(item, &words)).map(Line::Item));
        let hits = out.len() - at - 1;
        if let Line::Heading { count, closed, .. } = &mut out[at] {
            *count = hits;
            if *closed {
                out.truncate(at + 1);
            }
        }
        if hits == 0 {
            out.truncate(at);
        }
    }
    out
}

/// Whether every one of `words` (in small letters) is in the name of `item`, in its note or in the note as it is shown.
fn has(item: &ProjectItem, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let text = format!("{}\n{}\n{}", item.name, item.note, note(item)).to_lowercase();
    words.iter().all(|word| text.contains(word))
}

/// The note of `item` as it is shown: a word of the program in the language of the window, a sheet's number and title as
/// they are.
pub(super) fn note(item: &ProjectItem) -> Cow<'_, str> {
    if matches!(item.item.kind, ProjectKind::Sheet | ProjectKind::Layout) {
        return Cow::Borrowed(&item.note);
    }
    Cow::Borrowed(match item.note.as_str() {
        "elevation" => crate::tl!("elevation"),
        "section" => crate::tl!("section"),
        "interior" => crate::tl!("interior"),
        "orbit" => crate::tl!("orbit"),
        "full" => crate::tl!("full"),
        "overview" => crate::tl!("overview"),
        "door" => crate::tl!("door"),
        "window" => crate::tl!("window"),
        "cabinet" => crate::tl!("cabinet"),
        "room" => crate::tl!("room"),
        "electrical" => crate::tl!("electrical"),
        "fixture" => crate::tl!("fixture"),
        "sheet" => crate::tl!("sheet"),
        "legend" => crate::tl!("legend"),
        "material" => crate::tl!("material"),
        "demolition" => crate::tl!("demolition"),
        "framing" => crate::tl!("framing"),
        other => other,
    })
}

/// The picture of an item's kind.
pub(super) fn icon(item: &ProjectItem) -> Icon {
    match item.item.kind {
        ProjectKind::Level => Icon::ArchLevels,
        ProjectKind::Plan => Icon::ArchPlanView,
        ProjectKind::View if item.note == "section" => Icon::ArchSection,
        ProjectKind::View => Icon::ArchElevation,
        ProjectKind::Camera => Icon::ArchCamera,
        ProjectKind::Sheet => Icon::ArchSheet,
        ProjectKind::Layout => Icon::PageSetup,
        ProjectKind::Schedule => Icon::ArchSchedule,
        ProjectKind::Saved => Icon::Restore,
    }
}
