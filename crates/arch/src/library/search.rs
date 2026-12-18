//! Library search and filtering.

use super::record::{ItemKind, ItemRecord};
use serde::{Deserialize, Serialize};

/// The kind of filter chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChipKind {
    #[default]
    Category,
    Folder,
    SymbolType,
    Placement,
    Source,
    Style,
    Tag,
}

impl ChipKind {
    /// Parse a chip kind from its camelCase name.
    pub fn parse(s: &str) -> Option<ChipKind> {
        match s {
            "category" => Some(ChipKind::Category),
            "folder" => Some(ChipKind::Folder),
            "symbolType" => Some(ChipKind::SymbolType),
            "placement" => Some(ChipKind::Placement),
            "source" => Some(ChipKind::Source),
            "style" => Some(ChipKind::Style),
            "tag" => Some(ChipKind::Tag),
            _ => None,
        }
    }
}

/// A filter chip.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Chip {
    pub kind: ChipKind,
    pub value: String,
}

/// A search query.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Query {
    pub text: String,
    pub chips: Vec<Chip>,
}

/// Check if an item matches a query.
pub fn matches(item: &ItemRecord, q: &Query) -> bool {
    let text_lower = q.text.to_lowercase();
    let words: Vec<&str> = text_lower.split_whitespace().collect();

    let name_lower = item.name.to_lowercase();
    let folder_lower = item.folder.to_lowercase();
    // A mark is searchable like any other word, so `D011101` finds the item it lists.
    let mark_lower = item.mark.as_deref().unwrap_or_default().to_lowercase();
    let keywords_lower: Vec<String> = item.keywords.iter().map(|k| k.to_lowercase()).collect();

    for word in &words {
        let found =
            name_lower.contains(word) || folder_lower.contains(word) || mark_lower.contains(word) || keywords_lower.iter().any(|k| k.contains(word));
        if !found {
            return false;
        }
    }

    for chip in &q.chips {
        let ok = match chip.kind {
            ChipKind::Category => item.category == chip.value,
            ChipKind::Folder => item.folder == chip.value,
            ChipKind::SymbolType => item.symbol_type == chip.value,
            ChipKind::Placement => item.placement.as_deref() == Some(&chip.value),
            ChipKind::Source => {
                if chip.value == "installed" {
                    item.catalog.starts_with("installed:")
                } else {
                    item.catalog == chip.value
                }
            }
            ChipKind::Style => item.style.as_deref() == Some(&chip.value),
            ChipKind::Tag => item.tags.contains(&chip.value),
        };
        if !ok {
            return false;
        }
    }

    true
}

/// Search items with a query, returning matches sorted by category, folder, name, id.
pub fn search<'a>(items: &'a [ItemRecord], q: &Query) -> Vec<&'a ItemRecord> {
    let mut matches: Vec<&ItemRecord> = items.iter().filter(|i| matches(i, q)).collect();
    matches.sort_by(|a, b| {
        let cat_a = Category::parse(&a.category).unwrap_or(Category::User);
        let cat_b = Category::parse(&b.category).unwrap_or(Category::User);
        // The parametric built-in materials list after the rest of their category.
        let param = |i: &ItemRecord| i.kind == ItemKind::Material && i.catalog == "builtin";
        cat_a
            .cmp(&cat_b)
            .then_with(|| param(a).cmp(&param(b)))
            .then_with(|| a.folder.cmp(&b.folder))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    matches
}

/// Get folders and counts from a list of items.
pub fn folders(items: &[&ItemRecord]) -> Vec<(String, usize)> {
    let mut map = std::collections::BTreeMap::new();
    for item in items {
        *map.entry(item.folder.clone()).or_insert(0) += 1;
    }
    map.into_iter().collect()
}

use super::record::Category;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::record::ItemRecord;

    fn make_item(id: &str, name: &str, category: &str, folder: &str, symbol_type: &str, keywords: &[&str]) -> ItemRecord {
        ItemRecord {
            id: id.to_string(),
            name: name.to_string(),
            category: category.to_string(),
            folder: folder.to_string(),
            symbol_type: symbol_type.to_string(),
            keywords: keywords.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn text_words_must_all_match_name_keyword_or_folder() {
        let items = vec![
            make_item("1", "Red Chair", "Furniture", "Chairs and stools", "chair", &["red", "seat"]),
            make_item("2", "Blue Sofa", "Furniture", "Sofas", "sofa", &["blue"]),
        ];
        let q = Query { text: "red chair".into(), chips: vec![] };
        let res = search(&items, &q);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id, "1");

        let q2 = Query { text: "blue sofa".into(), chips: vec![] };
        let res2 = search(&items, &q2);
        assert_eq!(res2.len(), 1);
        assert_eq!(res2[0].id, "2");

        let q3 = Query { text: "red sofa".into(), chips: vec![] };
        let res3 = search(&items, &q3);
        assert!(res3.is_empty());
    }

    #[test]
    fn chips_combine_with_and() {
        let items =
            vec![make_item("1", "Chair", "Furniture", "Chairs and stools", "chair", &[]), make_item("2", "Sofa", "Furniture", "Sofas", "sofa", &[])];
        let q = Query { text: "".into(), chips: vec![Chip { kind: ChipKind::SymbolType, value: "chair".into() }] };
        let res = search(&items, &q);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id, "1");

        let q2 = Query {
            text: "".into(),
            chips: vec![Chip { kind: ChipKind::SymbolType, value: "chair".into() }, Chip { kind: ChipKind::Folder, value: "Sofas".into() }],
        };
        let res2 = search(&items, &q2);
        assert!(res2.is_empty());
    }

    #[test]
    fn source_chip_matches_installed_catalogs() {
        let mut item = make_item("1", "Item", "Furniture", "Other", "chair", &[]);
        item.catalog = "installed:modern".into();
        let items = vec![item];
        let q = Query { text: "".into(), chips: vec![Chip { kind: ChipKind::Source, value: "installed".into() }] };
        let res = search(&items, &q);
        assert_eq!(res.len(), 1);
    }

    #[test]
    fn an_unmatched_chip_returns_nothing() {
        let items = vec![make_item("1", "Chair", "Furniture", "Chairs and stools", "chair", &[])];
        let q = Query { text: "".into(), chips: vec![Chip { kind: ChipKind::SymbolType, value: "table".into() }] };
        let res = search(&items, &q);
        assert!(res.is_empty());
    }

    #[test]
    fn folders_count_items() {
        let items = vec![
            make_item("1", "A", "Furniture", "Chairs and stools", "chair", &[]),
            make_item("2", "B", "Furniture", "Chairs and stools", "chair", &[]),
            make_item("3", "C", "Furniture", "Sofas", "sofa", &[]),
        ];
        let refs: Vec<&ItemRecord> = items.iter().collect();
        let res = folders(&refs);
        assert_eq!(res.len(), 2);
        assert_eq!(res[0].0, "Chairs and stools");
        assert_eq!(res[0].1, 2);
        assert_eq!(res[1].0, "Sofas");
        assert_eq!(res[1].1, 1);
    }

    #[test]
    fn empty_query_matches_all_items() {
        let items =
            vec![make_item("1", "Chair", "Furniture", "Chairs and stools", "chair", &[]), make_item("2", "Sofa", "Furniture", "Sofas", "sofa", &[])];
        let q = Query::default();
        let res = search(&items, &q);
        assert_eq!(res.len(), 2);
    }

    #[test]
    fn text_matching_is_case_insensitive() {
        let items = vec![make_item("1", "Red Chair", "Furniture", "Chairs and stools", "chair", &["RED"])];
        let q = Query { text: "RED chair".into(), chips: vec![] };
        let res = search(&items, &q);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id, "1");
    }

    #[test]
    fn search_with_empty_items_returns_empty() {
        let items: Vec<ItemRecord> = vec![];
        let q = Query::default();
        let res = search(&items, &q);
        assert!(res.is_empty());
    }

    #[test]
    fn folders_with_empty_items_returns_empty() {
        let items: Vec<&ItemRecord> = vec![];
        let res = folders(&items);
        assert!(res.is_empty());
    }

    #[test]
    fn search_with_nan_size_does_not_crash() {
        let mut item = make_item("1", "Chair", "Furniture", "Chairs and stools", "chair", &[]);
        item.size = Some([f64::NAN, 1.0, 1.0]);
        let items = vec![item];
        let q = Query::default();
        let res = search(&items, &q);
        assert_eq!(res.len(), 1);
    }

    /// A mark is matched as text, like a name or a keyword.
    #[test]
    fn search_finds_items_by_mark() {
        let mut item = make_item("door:hinged", "Hinged door", "Doors and windows", "Doors", "door", &["door"]);
        item.mark = Some("D011101".to_string());
        let items = vec![item];

        let q = Query { text: "D011101".into(), chips: vec![] };
        let res = search(&items, &q);
        assert_eq!(res.len(), 1, "{res:?}");
        assert_eq!(res[0].id, "door:hinged");

        // Case does not matter, and a part of the mark matches too.
        let q = Query { text: "d0111".into(), chips: vec![] };
        assert_eq!(search(&items, &q).len(), 1);

        // An item with no mark is found by nothing mark-shaped.
        let mut plain = make_item("door:shower", "Shower door", "Doors and windows", "Doors", "door", &["door"]);
        plain.mark = None;
        let items = vec![plain];
        assert!(search(&items, &Query { text: "D011101".into(), chips: vec![] }).is_empty());
    }

    #[test]
    fn chip_kind_parse_all_variants() {
        assert_eq!(ChipKind::parse("category"), Some(ChipKind::Category));
        assert_eq!(ChipKind::parse("folder"), Some(ChipKind::Folder));
        assert_eq!(ChipKind::parse("symbolType"), Some(ChipKind::SymbolType));
        assert_eq!(ChipKind::parse("placement"), Some(ChipKind::Placement));
        assert_eq!(ChipKind::parse("source"), Some(ChipKind::Source));
        assert_eq!(ChipKind::parse("style"), Some(ChipKind::Style));
        assert_eq!(ChipKind::parse("tag"), Some(ChipKind::Tag));
        assert_eq!(ChipKind::parse("unknown"), None);
        assert_eq!(ChipKind::parse("Category"), None);
    }

    #[test]
    fn search_by_mark_case_insensitive() {
        let mut item = make_item("door:hinged", "Hinged door", "Doors and windows", "Doors", "door", &["door"]);
        item.mark = Some("D011101".to_string());
        let items = vec![item];

        // Uppercase query matches
        let q = Query { text: "D011101".into(), chips: vec![] };
        assert_eq!(search(&items, &q).len(), 1);

        // Lowercase query matches
        let q = Query { text: "d011101".into(), chips: vec![] };
        assert_eq!(search(&items, &q).len(), 1);
    }

    #[test]
    fn search_by_mark_partial_match() {
        let mut item = make_item("door:hinged", "Hinged door", "Doors and windows", "Doors", "door", &["door"]);
        item.mark = Some("D011101".to_string());
        let items = vec![item];

        // Partial mark matches
        let q = Query { text: "D01".into(), chips: vec![] };
        assert_eq!(search(&items, &q).len(), 1);

        let q = Query { text: "101".into(), chips: vec![] };
        assert_eq!(search(&items, &q).len(), 1);

        // Non-matching partial
        let q = Query { text: "D02".into(), chips: vec![] };
        assert_eq!(search(&items, &q).len(), 0);
    }

    #[test]
    fn search_by_mark_edge_cases() {
        let mut item = make_item("door:hinged", "Hinged door", "Doors and windows", "Doors", "door", &["door"]);
        item.mark = Some("D011101".to_string());
        let items = vec![item];

        // Empty query matches
        let q = Query { text: "".into(), chips: vec![] };
        assert_eq!(search(&items, &q).len(), 1);

        // Query with only whitespace matches
        let q = Query { text: "   ".into(), chips: vec![] };
        assert_eq!(search(&items, &q).len(), 1);

        // Mark with special characters
        let mut item2 = make_item("door:sliding", "Sliding door", "Doors and windows", "Doors", "door", &["door"]);
        item2.mark = Some("D-2/A".to_string());
        let items2 = vec![item2];
        let q = Query { text: "D-2/A".into(), chips: vec![] };
        assert_eq!(search(&items2, &q).len(), 1);

        // Mark that is a substring of the name
        let mut item3 = make_item("door:hinged", "Hinged door", "Doors and windows", "Doors", "door", &["door"]);
        item3.mark = Some("hinged".to_string());
        let items3 = vec![item3];
        let q = Query { text: "hinged".into(), chips: vec![] };
        assert_eq!(search(&items3, &q).len(), 1);

        // Multiple words in query, one matches mark, one matches name
        let q = Query { text: "D011101 door".into(), chips: vec![] };
        assert_eq!(search(&items, &q).len(), 1);
    }
}
