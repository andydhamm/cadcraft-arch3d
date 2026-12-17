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

/// A niche keeps its style and stays untyped whatever the name says (the spec leaves niches
/// untouched).
#[test]
fn a_niche_keeps_its_style_and_gets_no_type() {
    let mut d = Drawing::default();
    d.arch.openings.push(Opening {
        id: ArchId(0),
        kind: OpeningKind::Niche,
        style: "portal".to_string(),
        width: 0.6,
        height: 0.9,
        ..Opening::default()
    });
    let text = cadcraft_io::write_dxf(&d);
    let back = cadcraft_io::read(text.as_bytes(), "a.dxf").unwrap();

    assert_eq!(back.arch.openings.len(), 1, "the niche was lost");
    let o = &back.arch.openings[0];
    assert_eq!(o.style, "portal", "a niche's style must be left alone");
    assert!(typed(o).is_none(), "a niche must not be typed");
    assert!(back.read_notes.iter().all(|n| !n.contains("unknown style")), "{:?}", back.read_notes);
}

/// One read note per unknown opening, each naming its own id and its own old style name.
#[test]
fn every_unknown_opening_gets_its_own_note() {
    let mut d = Drawing::default();
    for i in 0..3 {
        d.arch.openings.push(Opening { id: ArchId(i), kind: OpeningKind::Door, style: format!("portal{i}"), width: 0.9, ..Opening::default() });
    }
    let text = cadcraft_io::write_dxf(&d);
    let back = cadcraft_io::read(text.as_bytes(), "a.dxf").unwrap();

    assert_eq!(back.arch.openings.len(), 3, "openings were lost");
    for o in &back.arch.openings {
        assert_eq!(o.style, "hinged", "opening o{}", o.id.0);
        let want = format!("portal{}", o.id.0);
        assert_eq!(o.label.as_deref(), Some(want.as_str()), "opening o{}", o.id.0);
    }
    let notes: Vec<&String> = back.read_notes.iter().filter(|n| n.contains("unknown style")).collect();
    assert_eq!(notes.len(), 3, "{:?}", back.read_notes);
    for i in 0..3 {
        let (name, id) = (format!("opening o{i}"), format!("portal{i}"));
        assert!(notes.iter().any(|n| n.contains(&name) && n.contains(&id)), "no note for opening o{i} in {:?}", back.read_notes);
    }
}

/// A label already on the opening is kept; the unknown name only decides the style and the note.
#[test]
fn an_existing_label_is_kept_while_the_style_becomes_the_default() {
    let mut d = Drawing::default();
    d.arch.openings.push(Opening {
        id: ArchId(0),
        kind: OpeningKind::Door,
        style: "portal".to_string(),
        label: Some("Pantry door".to_string()),
        width: 0.9,
        ..Opening::default()
    });
    let text = cadcraft_io::write_dxf(&d);
    let back = cadcraft_io::read(text.as_bytes(), "a.dxf").unwrap();

    let o = &back.arch.openings[0];
    assert_eq!(o.label.as_deref(), Some("Pantry door"), "the label was replaced");
    assert_eq!(o.style, "hinged", "the style was not made the kind's default");
    assert_eq!(o.door_type.map(|t| t.operation), Some(cadcraft_doc::arch::DoorOperation::Swing));
    let notes: Vec<&String> = back.read_notes.iter().filter(|n| n.contains("unknown style")).collect();
    assert_eq!(notes.len(), 1, "{:?}", back.read_notes);
    assert!(notes[0].contains("\"portal\""), "{}", notes[0]);
}

/// A known style is written with its type, so a second read has nothing left to migrate.
#[test]
fn a_typed_opening_is_written_and_needs_no_second_migration() {
    let first = reopen(OpeningKind::Door, "hinged", 0.9);
    assert_eq!(first.arch.openings.len(), 1);
    assert!(typed(&first.arch.openings[0]).is_some());

    let text = cadcraft_io::write_dxf(&first);
    let second = cadcraft_io::read(text.as_bytes(), "b.dxf").unwrap();
    assert_eq!(second.arch.openings, first.arch.openings, "the openings changed on the second read");
    assert!(second.read_notes.iter().all(|n| !n.contains("unknown style")), "{:?}", second.read_notes);
}
