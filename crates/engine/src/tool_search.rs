//! Finding a tool by part of its name: the matching and the order behind the Tool Search window.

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
    let named = crate::cmd::resolve_alias(&words.join(" "));
    let exact = crate::cmd::find_command(&named).map(|c| c.id);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(id: &str, label: &str, place: &str) -> Found {
        Found { id: id.into(), label: label.into(), place: place.into(), shortcut: None, enabled: true }
    }

    #[test]
    fn the_nearest_name_comes_first_and_every_word_must_match() {
        let tools = [
            tool("x.hidden", "Wall", ""),
            tool("x.split", "Split Wall", "Architecture › Walls"),
            tool("x.wall", "Wall", "Architecture"),
            tool("x.wallpaper", "Wallpaper", "Finishes"),
            tool("x.wall", "Wall", "Favourites"),
            tool("x.line", "Line", "Draw"),
        ];
        let ids = |typed: &str| search(&tools, typed).into_iter().map(|f| f.id).collect::<Vec<_>>();
        assert_eq!(ids("wall"), ["x.wall", "x.hidden", "x.wallpaper", "x.split"]);
        assert_eq!(ids("WALL split"), ["x.split"]);
        assert_eq!(ids("arch spl"), ["x.split"], "its menu counts");
        assert!(ids("wall line").is_empty() && ids("  ").is_empty());
    }
}
