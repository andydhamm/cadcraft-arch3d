//! Pure logic for building the project browser's line list from items, closed groups and a search.

use std::collections::BTreeSet;

use cadcraft_doc::arch::project::{ProjectGroup, ProjectItem};

/// One line of the browser: a group heading or an item.
pub(super) enum Line<'a> {
    /// A group heading with its item count and closed state.
    Heading { group: ProjectGroup, count: usize, closed: bool },
    /// An item row.
    Item(&'a ProjectItem),
}

/// Build the visible lines from all items, the closed groups and the search text.
///
/// Groups without items are left out. While searching, closed groups are open and
/// headings without a hit are omitted.
pub(super) fn lines(items: &[ProjectItem], closed: &BTreeSet<ProjectGroup>, search: &str) -> Vec<Line<'_>> {
    let words: Vec<&str> = search.split_whitespace().collect();
    let searching = !words.is_empty();

    fn matches(name: &str, note: &str, words: &[&str]) -> bool {
        if words.is_empty() {
            return true;
        }
        let lower_name = name.to_lowercase();
        let lower_note = note.to_lowercase();
        words.iter().all(|w| {
            let lw = w.to_lowercase();
            lower_name.contains(&lw) || lower_note.contains(&lw)
        })
    }

    let mut result = Vec::new();
    let mut current_group: Option<ProjectGroup> = None;
    let mut group_items: Vec<&ProjectItem> = Vec::new();

    for item in items {
        if current_group != Some(item.group) {
            // Flush previous group
            if let Some(g) = current_group {
                let count = group_items.len();
                if !searching || count > 0 {
                    let is_closed = closed.contains(&g) && !searching;
                    result.push(Line::Heading { group: g, count, closed: is_closed });
                    if !is_closed {
                        for it in &group_items {
                            result.push(Line::Item(it));
                        }
                    }
                }
            }
            current_group = Some(item.group);
            group_items.clear();
        }

        if matches(&item.name, &item.note, &words) {
            group_items.push(item);
        }
    }

    // Flush last group
    if let Some(g) = current_group {
        let count = group_items.len();
        if !searching || count > 0 {
            let is_closed = closed.contains(&g) && !searching;
            result.push(Line::Heading { group: g, count, closed: is_closed });
            if !is_closed {
                for it in &group_items {
                    result.push(Line::Item(it));
                }
            }
        }
    }

    result
}
