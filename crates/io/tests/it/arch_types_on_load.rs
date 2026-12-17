//! Old drawings get their opening types through the style table on load; a style name the table
//! does not know becomes the opening's label, with one read note.

use cadcraft_doc::Drawing;
use cadcraft_doc::arch::opening_type::{default_style, type_for_style};
use cadcraft_doc::arch::{ArchId, Opening, OpeningKind, OpeningType};

fn typed(o: &Opening) -> Option<OpeningType> {
    match o.kind {
        OpeningKind::Niche => None,
        OpeningKind::Window => o.window_type.map(OpeningType::Window),
        _ => o.door_type.map(OpeningType::Door),
    }
}

/// A drawing whose model holds one untyped opening with this style, saved and read back.
fn reopen(kind: OpeningKind, style: &str, width: f64) -> Drawing {
    let mut d = Drawing::default();
    d.arch.openings.push(Opening { id: ArchId(0), kind, style: style.to_string(), width, ..Opening::default() });
    let text = cadcraft_io::write_dxf(&d);
    cadcraft_io::read(text.as_bytes(), "a.dxf").unwrap()
}

#[test]
fn phase30_every_style_drawing_opens_with_types() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/phase-30/phase-30-every-style.dxf");
    let bytes = std::fs::read(path).unwrap();
    let d = cadcraft_io::read(&bytes, "phase-30-every-style.dxf").unwrap();
    assert!(!d.arch.openings.is_empty());
    for o in &d.arch.openings {
        let ty = typed(o).unwrap_or_else(|| panic!("opening {} has no type", o.id.0));
        let expect = type_for_style(o.kind, &o.style, o.width).unwrap_or_else(|| panic!("style {:?} is not in the table", o.style));
        match (ty, expect) {
            // An appended name became its base style; the type keeps the chosen leaf count.
            (OpeningType::Door(a), OpeningType::Door(b)) if a.leaves_set => {
                assert_eq!(a.operation, b.operation, "opening {}", o.id.0);
                assert_eq!(a.leaves, 2, "opening {}", o.id.0);
            }
            (a, b) => assert_eq!(a, b, "opening {} style {}", o.id.0, o.style),
        }
    }
    assert!(d.read_notes.iter().all(|n| !n.contains("unknown style")), "{:?}", d.read_notes);
}

#[test]
fn unknown_style_becomes_the_label_with_a_note() {
    let d = reopen(OpeningKind::Door, "portal", 0.9);
    let o = &d.arch.openings[0];
    assert_eq!(o.label.as_deref(), Some("portal"));
    assert_eq!(o.style, default_style(OpeningKind::Door));
    assert_eq!(o.style, "hinged");
    assert_eq!(o.door_type.map(|t| t.operation), Some(cadcraft_doc::arch::DoorOperation::Swing));
    let notes: Vec<_> = d.read_notes.iter().filter(|n| n.contains("portal")).collect();
    assert_eq!(notes.len(), 1, "{:?}", d.read_notes);
    assert!(notes[0].contains(&format!("opening o{}", o.id.0)), "{}", notes[0]);
}

#[test]
fn appended_double_becomes_two_leaves() {
    for base in ["hinged", "pocket", "bifold"] {
        let d = reopen(OpeningKind::Door, &format!("{base} double"), 0.9);
        let o = &d.arch.openings[0];
        assert_eq!(o.style, base);
        assert_eq!(o.door_type.map(|t| t.leaves), Some(2), "{base}");
        assert!(d.read_notes.iter().all(|n| !n.contains("unknown style")), "{:?}", d.read_notes);
    }
}

#[test]
fn typing_twice_changes_nothing() {
    let first = reopen(OpeningKind::Door, "portal", 0.9);
    let text = cadcraft_io::write_dxf(&first);
    let second = cadcraft_io::read(text.as_bytes(), "a.dxf").unwrap();
    assert_eq!(first.arch.openings, second.arch.openings);
    assert!(second.read_notes.iter().all(|n| !n.contains("unknown style")), "{:?}", second.read_notes);
}
