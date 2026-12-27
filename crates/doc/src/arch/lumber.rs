//! Sizes of lumber: the boards one buys by name, and any other section in millimetres.
//!
//! A size is what a board measures. It says nothing about what the board can carry.

use super::timber::within;
use serde::{Deserialize, Serialize};

/// The least and the greatest thickness of a board, and the depth of one (m).
const WIDTH: (f64, f64) = (0.015, 0.2);
const DEPTH: (f64, f64) = (0.03, 1.0);
/// Most boards side by side in one member.
const MAX_PLIES: u32 = 6;
/// Longest name of a size, in characters.
const MAX_NAME: usize = 40;

/// Whose lumber sizes a house is framed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LumberStandard {
    /// Sizes named in inches: a 2x6 measures 38 x 140 mm.
    #[default]
    NorthAmerican,
    /// Planed boards 45 mm thick, named by their size in millimetres.
    Metric,
}

/// The sizes with a name: the standard, the name, and thickness and depth in millimetres.
pub const LUMBER: [(LumberStandard, &str, f64, f64); 15] = [
    (LumberStandard::NorthAmerican, "2x4", 38.0, 89.0),
    (LumberStandard::NorthAmerican, "2x6", 38.0, 140.0),
    (LumberStandard::NorthAmerican, "2x8", 38.0, 184.0),
    (LumberStandard::NorthAmerican, "2x10", 38.0, 235.0),
    (LumberStandard::NorthAmerican, "2x12", 38.0, 286.0),
    (LumberStandard::NorthAmerican, "LVL 1-3/4x11-7/8", 44.0, 302.0),
    (LumberStandard::Metric, "45x70", 45.0, 70.0),
    (LumberStandard::Metric, "45x95", 45.0, 95.0),
    (LumberStandard::Metric, "45x120", 45.0, 120.0),
    (LumberStandard::Metric, "45x145", 45.0, 145.0),
    (LumberStandard::Metric, "45x170", 45.0, 170.0),
    (LumberStandard::Metric, "45x195", 45.0, 195.0),
    (LumberStandard::Metric, "45x220", 45.0, 220.0),
    (LumberStandard::Metric, "45x245", 45.0, 245.0),
    (LumberStandard::Metric, "LVL 45x300", 45.0, 300.0),
];

/// The section of a member.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LumberSize {
    /// The short side of one board and its long side (m).
    pub width: f64,
    pub depth: f64,
    /// Boards side by side.
    #[serde(skip_serializing_if = "is_one")]
    pub plies: u32,
    /// What it is called when it has a name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl LumberStandard {
    /// The header over an opening `width` wide in a wall that carries something, boards on edge side by side: a common
    /// starting point, worked out from no load.
    pub fn header(self, width: f64) -> LumberSize {
        // Up to 4, 8 and 12 feet, and past the last of them.
        let (bands, widest): (&[(f64, &str)], &str) = match self {
            LumberStandard::NorthAmerican => (&[(1.22, "2x8"), (2.44, "2x10"), (3.66, "2x12")], "LVL 1-3/4x11-7/8"),
            LumberStandard::Metric => (&[(1.2, "45x195"), (2.4, "45x220")], "LVL 45x300"),
        };
        let (name, plies) = bands.iter().find(|(most, _)| width <= most + 1e-6).map_or((widest, 3), |(_, name)| (*name, 2));
        LumberSize { plies, ..LumberSize::named(name).unwrap_or_default() }
    }

    /// Trimmers on each side of such an opening: a second one past 8 feet.
    pub fn trimmers(self, width: f64) -> u32 {
        let most = match self {
            LumberStandard::NorthAmerican => 2.44,
            LumberStandard::Metric => 2.4,
        };
        if width <= most + 1e-6 { 1 } else { 2 }
    }
}

fn is_one(n: &u32) -> bool {
    *n == 1
}

impl Default for LumberSize {
    fn default() -> Self {
        LumberSize { width: 0.038, depth: 0.14, plies: 1, name: None }
    }
}

/// `name` without its spaces, in small letters, with a plain x for a times sign.
fn plain(name: &str) -> String {
    name.chars().filter(|c| !c.is_whitespace()).map(|c| if c == '×' { 'x' } else { c.to_ascii_lowercase() }).collect()
}

impl LumberSize {
    /// One board without a name, `width` by `depth` (m).
    pub fn new(width: f64, depth: f64) -> LumberSize {
        LumberSize { width, depth, ..Default::default() }
    }

    /// The size called `name`, whatever its capitals and spaces.
    pub fn named(name: &str) -> Option<LumberSize> {
        let (_, name, w, d) = LUMBER.iter().find(|(_, n, ..)| plain(n) == plain(name))?;
        Some(LumberSize { name: Some((*name).to_string()), ..LumberSize::new(w / 1000.0, d / 1000.0) })
    }

    /// The board to use where at most `room` is there for its depth: this one when it fits, else the deepest plain board
    /// of `standard` that does; `None` when there is none.
    pub fn fitting(&self, standard: LumberStandard, room: f64) -> Option<LumberSize> {
        if self.depth <= room + 1e-6 {
            return Some(self.clone());
        }
        let boards = LUMBER.iter().filter(|(s, name, ..)| *s == standard && !name.starts_with("LVL"));
        let deepest = boards.filter(|(.., d)| d / 1000.0 <= room + 1e-6).max_by(|a, b| a.3.total_cmp(&b.3));
        deepest.and_then(|(_, name, ..)| LumberSize::named(name)).map(|size| LumberSize { plies: self.plies, ..size })
    }

    /// A size as one writes it: a name (`2x6`), or thickness and depth in millimetres (`38x140`).
    pub fn parse(text: &str) -> Result<LumberSize, String> {
        if let Some(size) = LumberSize::named(text) {
            return Ok(size);
        }
        let mm = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v / 1000.0);
        let text = plain(text);
        let size = text.split_once('x').and_then(|(w, d)| Some(LumberSize::new(mm(w)?, mm(d)?)));
        let known = || LUMBER.iter().filter(|(s, ..)| *s == LumberStandard::NorthAmerican).map(|(_, n, ..)| *n).collect::<Vec<_>>().join(", ");
        size.filter(|s| s.check("size").is_ok())
            .ok_or_else(|| format!("a size is a name ({}), or thickness x depth in millimetres, such as 38x140 or 45x145", known()))
    }

    /// Whether the numbers can be used; `name` is the size's own in the message.
    pub fn check(&self, name: &str) -> Result<(), String> {
        within(name, self.width, WIDTH.0, WIDTH.1)?;
        within(name, self.depth, DEPTH.0, DEPTH.1)?;
        if !(1..=MAX_PLIES).contains(&self.plies) {
            return Err(format!("`{name}` must have 1 to {MAX_PLIES} plies"));
        }
        if self.name.as_ref().is_some_and(|n| n.trim().is_empty() || n.chars().count() > MAX_NAME || n.chars().any(char::is_control)) {
            return Err(format!("the name of `{name}` must have 1 to {MAX_NAME} characters"));
        }
        Ok(())
    }
}

/// As [`LumberSize::parse`] reads it: the name, or the millimetres to a tenth.
impl std::fmt::Display for LumberSize {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mm = |v: f64| (v * 10_000.0).round() / 10.0;
        match &self.name {
            Some(name) => f.write_str(name),
            None => write!(f, "{}x{}", mm(self.width), mm(self.depth)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_read_by_its_name_or_in_millimetres_and_written_back_the_same_way() {
        for (_, name, w, d) in LUMBER {
            let size = LumberSize::parse(name).expect(name);
            assert_eq!((size.width, size.depth, size.to_string().as_str()), (w / 1000.0, d / 1000.0, name));
            assert!(size.check("size").is_ok());
        }
        let two_by_six = LumberSize::named("2x6");
        for text in ["2x6", " 2 X 6 ", "2×6"] {
            assert_eq!(LumberSize::parse(text).ok(), two_by_six, "{text}");
        }
        assert_eq!(LumberSize::parse("lvl 1-3/4 x 11-7/8").ok(), LumberSize::named("LVL 1-3/4x11-7/8"));
        let own = LumberSize::parse("38 x 240").expect("a size without a name");
        assert_eq!((own.name.as_ref(), own.to_string().as_str()), (None, "38x240"));
        assert_eq!(LumberSize::parse("38.1x139.7").expect("tenths").to_string(), "38.1x139.7");
    }

    #[test]
    fn a_board_too_deep_gives_way_to_the_deepest_one_that_fits() {
        let size = |n: &str| LumberSize::named(n).expect("known");
        let fit = |n: &str, standard, room| size(n).fitting(standard, room).map(|s| s.to_string());
        use LumberStandard::{Metric, NorthAmerican};
        assert_eq!(fit("2x6", NorthAmerican, 0.14).as_deref(), Some("2x6"));
        assert_eq!(fit("2x6", NorthAmerican, 0.139).as_deref(), Some("2x4"));
        assert_eq!(fit("LVL 1-3/4x11-7/8", NorthAmerican, 0.3).as_deref(), Some("2x12"));
        assert_eq!(fit("45x145", Metric, 0.1).as_deref(), Some("45x95"));
        assert_eq!(fit("2x6", NorthAmerican, 0.05), None);
        assert_eq!(LumberSize { plies: 3, ..size("2x10") }.fitting(NorthAmerican, 0.2).map(|s| s.plies), Some(3));
    }

    #[test]
    fn a_wider_opening_never_gets_a_smaller_header() {
        for standard in [LumberStandard::NorthAmerican, LumberStandard::Metric] {
            let sizes: Vec<LumberSize> = [0.6, 1.2, 1.8, 2.4, 3.0, 3.6, 4.9, 1e9].map(|w| standard.header(w)).to_vec();
            assert!(sizes.windows(2).all(|w| w[1].depth >= w[0].depth && w[1].plies >= w[0].plies), "{sizes:?}");
            assert!(sizes[0].depth < sizes[7].depth && sizes[7].plies == 3 && sizes.iter().all(|s| s.check("size").is_ok()));
        }
        // Four feet is the widest of the first band.
        let first = LumberStandard::NorthAmerican.header(0.9);
        assert_eq!(LumberStandard::NorthAmerican.header(1.2192), first);
        assert_ne!(LumberStandard::NorthAmerican.header(1.3), first);
    }

    #[test]
    fn what_is_no_size_is_refused_with_the_names_one_can_use() {
        for bad in ["", "2x7", "x", "2x", "38", "38x140x2", "0x0", "-38x140", "NaNxNaN", "infx140", "1e300x140", "38x99999", "oak"] {
            let e = LumberSize::parse(bad).expect_err(bad);
            assert!(e.contains("2x6") && e.contains("millimetres"), "{e}");
        }
        for bad in [
            LumberSize::new(f64::NAN, 0.14),
            LumberSize::new(0.038, f64::INFINITY),
            LumberSize { plies: 0, ..Default::default() },
            LumberSize { plies: u32::MAX, ..Default::default() },
            LumberSize { name: Some(String::new()), ..Default::default() },
            LumberSize { name: Some("x".repeat(1000)), ..Default::default() },
        ] {
            assert!(bad.check("studSize").is_err_and(|e| e.contains("studSize")), "{bad:?}");
        }
    }
}
