//! IFC export round-trip: every instance parses and has IFC4's attribute count.
//!
//! This test builds the phase-12 demo house, exports it to IFC via the real product path,
//! and checks the file against the ISO 10303-21 grammar and IFC4's attribute counts.

use cadcraft_doc::Drawing;
use cadcraft_engine::Session;
use cadcraft_engine::cmd::file::IoHooks;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

/// Setup: install the real writer once per test.
fn setup_io() {
    cadcraft_engine::cmd::file::set_io(IoHooks {
        read: |b, name| cadcraft_io::read(b, name).map_err(|e| e.to_string()),
        write: |d, name| cadcraft_io::write(d, name).map_err(|e| e.to_string()),
        plot: None,
    });
}

/// Build the phase-12 demo house in a session.
fn build_demo_house() -> Session {
    setup_io();
    let mut session = Session::new();
    // Start with a metric drawing
    session.execute("new", &json!({ "metric": true })).unwrap();

    let commands = [
        ("site", json!({"latitude": 51.05, "longitude": -114.07, "elevation": 1045.0, "trueNorth": 0})),
        ("wall", json!({"points": [[0,0],[10,0],[10,8],[0,8],[0,0]], "thickness": 0.2, "height": 2.7, "exterior": true})),
        ("wall", json!({"points": [[0,3],[10,3]], "thickness": 0.1, "height": 2.7, "exterior": false})),
        ("door", json!({"wall": "w0", "offset": 2.0, "width": 0.9, "height": 2.1, "style": "hinged"})),
        ("window", json!({"wall": "w0", "offset": 6.5, "width": 1.6, "sill": 0.9, "height": 1.2})),
        ("window", json!({"wall": "w2", "offset": 5.0, "width": 1.2, "sill": 0.9, "height": 1.2})),
        ("roomdetect", json!({})),
        ("level", json!({"above": 0})),
        ("wall", json!({"points": [[0,0],[10,0],[10,8],[0,8],[0,0]], "thickness": 0.2, "level": "Level 2", "exterior": true})),
        ("roomdetect", json!({"level": 1})),
        ("stair", json!({"start": [6.5,4.0], "direction": 0, "width": 1.0, "fromLevel": 0, "toLevel": 1})),
        ("roofauto", json!({"pitch": 6, "overhang": 0.5, "level": "Level 2"})),
        ("railing", json!({"points": [[1,7.5],[4,7.5]]})),
        ("lightfixture", json!({"room": "r1", "rows": 2, "cols": 2})),
        ("terrain", json!({"boundary": [[-10,-10],[20,-10],[20,18],[-10,18]], "points": [[-10,-10,0],[20,-10,0],[20,18,0],[-10,18,0]]})),
        ("plant", json!({"species": "Sugar Maple", "at": [15,13], "age": 20})),
        ("plant", json!({"species": "Common Lilac", "at": [-4,2], "age": 4})),
        ("cabinet", json!({"wall": "w0", "offset": 1.5, "kind": "base", "height": 0.914, "depth": 0.6})),
        ("cabinet", json!({"wall": "w0", "offset": 1.5, "kind": "wall", "height": 0.7, "depth": 0.3, "elevation": 1.5})),
        ("fixture", json!({"kind": "sink", "at": [2.0, 0.3], "level": 0})),
        ("fixture", json!({"kind": "range", "at": [2.5, 0.3], "level": 0})),
        ("fixture", json!({"kind": "toilet", "at": [9.0, 7.0], "level": 0})),
    ];

    for (cmd, params) in commands {
        if let Err(e) = session.execute(cmd, &params) {
            panic!("Failed to execute command {}: {}", cmd, e);
        }
    }

    add_furnishings(session.doc_mut().expect("a drawing"));
    session
}

/// Phase 14: one library furnishing of each IFC class (a sofa, a toilet, a refrigerator, a ceiling
/// light on the upper level), all of one two-part symbol, plus one whose symbol is missing (built as
/// a box). Added to the model directly: placing them needs only the furnishing records.
fn add_furnishings(d: &mut Drawing) {
    use cadcraft_doc::arch::{Furnishing, SymbolMesh, SymbolPart};
    let part = |z: f32| SymbolPart {
        positions: vec![[-0.5, -0.5, z], [0.5, -0.5, z], [0.5, 0.5, z + 0.5], [-0.5, 0.5, z + 0.5]],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
        ..Default::default()
    };
    let key = "0123456789abcdef";
    d.arch.symbols.insert(key.into(), SymbolMesh { key: key.into(), parts: vec![part(0.0), part(0.5)], ..Default::default() });
    let items = [
        ("sofa-futon", "Furniture", "sofa", 0, [5.0, 6.0], 0.0),
        ("toilet", "Appliances and plumbing fixtures", "toilet", 0, [8.5, 1.0], 0.0),
        ("refrigerator-small", "Appliances and plumbing fixtures", "refrigerator", 0, [1.0, 1.0], 0.0),
        ("light-ceiling", "Lighting and electrical", "light", 1, [5.0, 5.0], 2.2),
        ("armchair", "Furniture", "chair/stool", 0, [3.0, 6.0], 0.0),
    ];
    for (item, category, symbol_type, level, at, elevation) in items {
        let symbol = if item == "armchair" { "missing".to_string() } else { key.to_string() };
        d.arch.push_furnishing(Furnishing {
            item: item.into(),
            symbol,
            name: item.into(),
            category: category.into(),
            symbol_type: symbol_type.into(),
            level,
            at,
            elevation,
            size: [0.8, 0.8, 0.9],
            ..Default::default()
        });
    }
}

/// Export the session's drawing to a temporary IFC file and return its contents.
fn export_ifc(session: &mut Session) -> String {
    let mut path = std::env::temp_dir();
    // Use a unique filename per test to avoid race conditions in parallel execution
    let unique_id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    // Two tests running at once can ask for the same nanosecond and so name one file, which
    // another thread then removes before this one reads it. A per-process counter goes with the clock.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    path.push(format!("cadcraft_ifc_test_{}_{}_{seq}.ifc", std::process::id(), unique_id));

    // Ensure the file is removed if it exists from a previous run
    let _ = fs::remove_file(&path);

    // Use the io layer directly to ensure the IFC writer is tested,
    // as the engine's export command may have side effects or dependencies.
    let drawing = session.doc().expect("No drawing in session");
    let opts = cadcraft_io::ifc::IfcOptions::from_env(&path.to_string_lossy());
    let text = cadcraft_io::ifc::write_drawing(drawing, &opts);

    // Write to file to match the "export" behavior if needed,
    // but the test reads the string directly from write_drawing?
    // No, the test expects a file path. Let's write it.
    fs::write(&path, &text).expect("Failed to write IFC file");

    let text = fs::read_to_string(&path).expect("Failed to read exported IFC file");
    let _ = fs::remove_file(&path);
    text
}

/// A simple STEP parser for validation.
struct StepParser<'a> {
    text: &'a str,
    pos: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Ref(u32),
    Dollar,
    Star,
    String(String),
    Enum(String),
    Int(i64),
    Real(f64),
    List(Vec<Token>),
    Typed(String, Box<Token>),
}

impl<'a> StepParser<'a> {
    fn new(text: &'a str) -> Self {
        StepParser { text, pos: 0 }
    }

    fn skip_whitespace(&mut self) {
        while self.pos < self.text.len() && self.text.as_bytes()[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn parse_params(&mut self) -> Result<Vec<Token>, String> {
        self.skip_whitespace();
        if !self.eat(b'(') {
            return Err("expected (".into());
        }
        let mut params = Vec::new();
        loop {
            self.skip_whitespace();
            if self.eat(b')') {
                break;
            }
            if !params.is_empty() {
                self.skip_whitespace();
                if !self.eat(b',') {
                    return Err("expected ,".into());
                }
                self.skip_whitespace();
            }
            let token = self.parse_token()?;
            params.push(token);
        }
        Ok(params)
    }

    fn parse_token(&mut self) -> Result<Token, String> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'$') => {
                self.pos += 1;
                Ok(Token::Dollar)
            }
            Some(b'*') => {
                self.pos += 1;
                Ok(Token::Star)
            }
            Some(b'#') => {
                self.pos += 1;
                let start = self.pos;
                while self.pos < self.text.len() && self.text.as_bytes()[self.pos].is_ascii_digit() {
                    self.pos += 1;
                }
                if start == self.pos {
                    return Err("expected number after #".into());
                }
                let n: u32 = self.text[start..self.pos].parse().map_err(|_| "invalid ref")?;
                Ok(Token::Ref(n))
            }
            Some(b'\'') => {
                self.pos += 1;
                let mut s = String::new();
                while self.pos < self.text.len() {
                    let c = self.text.as_bytes()[self.pos];
                    if c == b'\'' {
                        if self.pos + 1 < self.text.len() && self.text.as_bytes()[self.pos + 1] == b'\'' {
                            s.push('\'');
                            self.pos += 2;
                        } else {
                            self.pos += 1;
                            return Ok(Token::String(s));
                        }
                    } else {
                        s.push(c as char);
                        self.pos += 1;
                    }
                }
                Err("unterminated string".into())
            }
            Some(b'.') => {
                self.pos += 1;
                let start = self.pos;
                while self.pos < self.text.len() {
                    let c = self.text.as_bytes()[self.pos];
                    if c == b'.' {
                        self.pos += 1;
                        return Ok(Token::Enum(self.text[start..self.pos - 1].to_string()));
                    }
                    if !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_') {
                        return Err(format!("invalid enum char {}", c as char));
                    }
                    self.pos += 1;
                }
                Err("unterminated enum".into())
            }
            Some(b'(') => {
                let list = self.parse_params()?;
                Ok(Token::List(list))
            }
            Some(c) if c.is_ascii_digit() || c == b'-' || c == b'+' || c == b'.' => {
                let start = self.pos;
                let mut is_real = false;
                if self.eat(b'-') || self.eat(b'+') {}
                while self.pos < self.text.len() {
                    let c = self.text.as_bytes()[self.pos];
                    if c.is_ascii_digit() {
                        self.pos += 1;
                    } else if c == b'.' {
                        is_real = true;
                        self.pos += 1;
                    } else if c == b'e' || c == b'E' {
                        is_real = true;
                        self.pos += 1;
                        if self.eat(b'-') || self.eat(b'+') {}
                    } else {
                        break;
                    }
                }
                let s = &self.text[start..self.pos];
                if is_real {
                    let v: f64 = s.parse().map_err(|_| format!("invalid real {}", s))?;
                    Ok(Token::Real(v))
                } else {
                    let v: i64 = s.parse().map_err(|_| format!("invalid int {}", s))?;
                    Ok(Token::Int(v))
                }
            }
            Some(c) if c.is_ascii_alphabetic() => {
                let start = self.pos;
                while self.pos < self.text.len() {
                    let c = self.text.as_bytes()[self.pos];
                    if c == b'(' || c.is_ascii_whitespace() {
                        break;
                    }
                    if !(c.is_ascii_alphanumeric() || c == b'_') {
                        return Err(format!("unexpected char in typed value: {}", c as char));
                    }
                    self.pos += 1;
                }
                let name = self.text[start..self.pos].to_string();
                self.skip_whitespace();
                if self.eat(b'(') {
                    let token = self.parse_token()?;
                    self.skip_whitespace();
                    if !self.eat(b')') {
                        return Err("expected ) after typed value".into());
                    }
                    Ok(Token::Typed(name, Box::new(token)))
                } else {
                    Err(format!("expected ( after type name {}", name))
                }
            }
            _ => Err(format!("unexpected character {}", self.peek().map_or("EOF".to_string(), |c| c.to_string()))),
        }
    }
}

/// Parse the DATA section of an IFC file into instances.
fn parse_data(text: &str) -> Result<BTreeMap<u32, (String, Vec<Token>)>, String> {
    let mut instances = BTreeMap::new();
    let mut in_data = false;

    for line in text.lines() {
        if line.starts_with("DATA;") {
            in_data = true;
            continue;
        }
        if line.starts_with("ENDSEC;") {
            in_data = false;
            continue;
        }
        if !in_data || line.is_empty() {
            continue;
        }

        // #n=NAME(params);
        if !line.starts_with('#') {
            continue;
        }
        let (num_str, rest) = line[1..].split_once('=').ok_or("invalid instance line")?;
        let n: u32 = num_str.parse().map_err(|_| "invalid instance number")?;

        let (name, params_str) = rest.split_once('(').ok_or("invalid instance format")?;
        // params_str contains everything after the first '(' including the trailing ');'
        // We need to pass the full parameter list including parentheses to parse_params
        // The original line ended with ");" so we just need to ensure we pass "(...)"
        let full_params = format!("({params_str}");

        let mut parser = StepParser::new(&full_params);
        let params = parser.parse_params()?;

        instances.insert(n, (name.to_string(), params));
    }
    Ok(instances)
}

/// FNV-1a (64-bit) over the export's bytes: a pinned hash needs no old program
/// and no checksum crate, and any moved instance number changes it.
fn fnv1a(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[test]
fn an_unmarked_demo_house_export_is_the_bytes_it_wrote_before_phase_39() {
    // `SOURCE_DATE_EPOCH=1793556000` (2026-11-01T18:00:00) and a fixed file
    // name, so the header is fixed too. A drawing without marks must export
    // exactly as before phase 39: property sets where they are asked for, in
    // the same order, so every instance number is the old one.
    let mut session = build_demo_house();
    let drawing = session.doc().expect("a drawing");
    let opts = cadcraft_io::ifc::IfcOptions { timestamp: 1_793_556_000, file_name: "demo.ifc".into(), ..Default::default() };
    let text = cadcraft_io::ifc::write_drawing(drawing, &opts);
    assert!(!text.contains("Status"), "the demo house has no marks");
    assert_eq!(format!("{:#018x}", fnv1a(&text)), "0x94830869065e7785", "actual hash: {:#018x}", fnv1a(&text));
}

#[test]
fn every_instance_of_the_demo_house_ifc_parses() {
    let mut session = build_demo_house();
    let text = export_ifc(&mut session);

    assert!(text.contains("FILE_SCHEMA(('IFC4'));"), "Missing IFC4 schema");

    let instances = parse_data(&text).expect("Failed to parse DATA section");
    check_typed_and_enumerated(&instances).expect("typed and enumerated values follow the standard");

    let defined: BTreeSet<u32> = instances.keys().copied().collect();
    let mut max_n = 0;

    for (n, (name, params)) in &instances {
        if *n > max_n {
            max_n = *n;
        }

        // Check references
        check_refs(params, &defined, *n, name);
    }

    // Check for gaps in instance numbers (1..N)
    for i in 1..=max_n {
        assert!(defined.contains(&i), "Missing instance #{}", i);
    }
}

fn check_refs(params: &[Token], defined: &BTreeSet<u32>, n: u32, name: &str) {
    for p in params {
        match p {
            Token::Ref(r) => {
                assert!(defined.contains(r), "#{} {} refers to undefined #{}", n, name, r);
            }
            Token::List(l) => check_refs(l, defined, n, name),
            Token::Typed(_, t) => check_refs(&[*t.clone()], defined, n, name),
            _ => {}
        }
    }
}

#[test]
fn the_demo_house_furnishings_are_ifc_elements() {
    let mut session = build_demo_house();
    let text = export_ifc(&mut session);
    let instances = parse_data(&text).expect("Failed to parse DATA section");
    let mut found: Vec<(String, String)> = instances
        .values()
        .filter_map(|(name, params)| match params.get(2) {
            Some(Token::String(s)) if s.starts_with("furnishing-") => Some((s.clone(), name.clone())),
            _ => None,
        })
        .collect();
    found.sort();
    let want = [
        ("furnishing-f0", "IFCFURNITURE"),
        ("furnishing-f1", "IFCSANITARYTERMINAL"),
        ("furnishing-f2", "IFCELECTRICAPPLIANCE"),
        ("furnishing-f3", "IFCLIGHTFIXTURE"),
        ("furnishing-f4", "IFCFURNITURE"),
    ];
    let want: Vec<(String, String)> = want.iter().map(|(n, e)| (n.to_string(), e.to_string())).collect();
    assert_eq!(found, want);
}

#[test]
fn cartesian_points_and_directions_are_coordinate_lists() {
    let mut session = build_demo_house();
    let text = export_ifc(&mut session);
    let instances = parse_data(&text).expect("Failed to parse DATA section");

    for (n, (name, params)) in &instances {
        match name.as_str() {
            "IFCCARTESIANPOINT" | "IFCDIRECTION" => {
                assert_eq!(params.len(), 1, "#{} {} has {} params, expected 1", n, name, params.len());
                if let Token::List(l) = &params[0] {
                    assert!(l.len() == 2 || l.len() == 3, "#{} {} has {} coords, expected 2 or 3", n, name, l.len());
                    for c in l {
                        assert!(matches!(c, Token::Real(_) | Token::Int(_)), "#{} {} has non-numeric coord", n, name);
                    }
                } else {
                    panic!("#{} {} param 1 is not a list", n, name);
                }
            }
            "IFCCARTESIANPOINTLIST3D" => {
                assert_eq!(params.len(), 1, "#{} {} has {} params, expected 1", n, name, params.len());
                if let Token::List(l) = &params[0] {
                    assert!(!l.is_empty(), "#{} {} has empty point list", n, name);
                    for p in l {
                        if let Token::List(coords) = p {
                            assert_eq!(coords.len(), 3, "#{} {} has point with {} coords", n, name, coords.len());
                        } else {
                            panic!("#{} {} has non-list point", n, name);
                        }
                    }
                } else {
                    panic!("#{} {} param 1 is not a list", n, name);
                }
            }
            "IFCTRIANGULATEDFACESET" => {
                assert_eq!(params.len(), 5, "#{} {} has {} params, expected 5", n, name, params.len());
                // 1st param: point list ref
                // 4th param: indices
                if let (Token::Ref(_), Token::List(indices)) = (&params[0], &params[3]) {
                    // We need to find the point list to check index bounds.
                    // This is complex to do fully without a full resolver, so we just check structure.
                    for idx_list in indices {
                        if let Token::List(idx_vals) = idx_list {
                            assert_eq!(idx_vals.len(), 3, "#{} {} has triangle with {} indices", n, name, idx_vals.len());
                            for idx in idx_vals {
                                assert!(matches!(idx, Token::Int(_)), "#{} {} has non-int index", n, name);
                            }
                        } else {
                            panic!("#{} {} has non-list index", n, name);
                        }
                    }
                } else {
                    panic!("#{} {} has wrong param types", n, name);
                }
            }
            _ => {}
        }
    }
}

#[test]
fn entities_have_ifc4_attribute_counts() {
    let mut session = build_demo_house();
    let text = export_ifc(&mut session);
    let instances = parse_data(&text).expect("Failed to parse DATA section");

    // IFC4 attribute counts (ISO 16739-1:2018)
    let mut expected_counts: BTreeMap<&str, usize> = BTreeMap::new();
    expected_counts.insert("IFCPROJECT", 9);
    expected_counts.insert("IFCSITE", 14);
    expected_counts.insert("IFCBUILDING", 12);
    expected_counts.insert("IFCBUILDINGSTOREY", 10);
    expected_counts.insert("IFCSPACE", 11);
    expected_counts.insert("IFCWALL", 9);
    expected_counts.insert("IFCSLAB", 9);
    expected_counts.insert("IFCROOF", 9);
    expected_counts.insert("IFCSTAIR", 9);
    expected_counts.insert("IFCRAILING", 9);
    expected_counts.insert("IFCCOVERING", 9);
    expected_counts.insert("IFCOPENINGELEMENT", 9);
    expected_counts.insert("IFCDOOR", 13);
    expected_counts.insert("IFCWINDOW", 13);
    expected_counts.insert("IFCLIGHTFIXTURE", 9);
    expected_counts.insert("IFCGEOGRAPHICELEMENT", 9);
    expected_counts.insert("IFCCARTESIANPOINT", 1);
    expected_counts.insert("IFCDIRECTION", 1);
    expected_counts.insert("IFCAXIS2PLACEMENT3D", 3);
    expected_counts.insert("IFCLOCALPLACEMENT", 2);
    expected_counts.insert("IFCCARTESIANPOINTLIST3D", 1);
    expected_counts.insert("IFCTRIANGULATEDFACESET", 5);
    expected_counts.insert("IFCSHAPEREPRESENTATION", 4);
    expected_counts.insert("IFCPRODUCTDEFINITIONSHAPE", 3);
    expected_counts.insert("IFCRELAGGREGATES", 6);
    expected_counts.insert("IFCRELCONTAINEDINSPATIALSTRUCTURE", 6);
    expected_counts.insert("IFCRELVOIDSELEMENT", 6);
    expected_counts.insert("IFCRELFILLSELEMENT", 6);
    expected_counts.insert("IFCRELDEFINESBYPROPERTIES", 6);
    expected_counts.insert("IFCPROPERTYSET", 5);
    expected_counts.insert("IFCPROPERTYSINGLEVALUE", 4);
    expected_counts.insert("IFCPROPERTYENUMERATEDVALUE", 4);
    expected_counts.insert("IFCELEMENTQUANTITY", 6);
    expected_counts.insert("IFCQUANTITYAREA", 5);
    expected_counts.insert("IFCFURNITURE", 9);
    expected_counts.insert("IFCSANITARYTERMINAL", 9);
    expected_counts.insert("IFCELECTRICAPPLIANCE", 9);

    // Additional entities likely present in the export
    expected_counts.insert("IFCUNITASSIGNMENT", 1);
    expected_counts.insert("IFCSIUNIT", 4);
    expected_counts.insert("IFCGEOMETRICREPRESENTATIONCONTEXT", 6);
    expected_counts.insert("IFCGEOMETRICREPRESENTATIONSUBCONTEXT", 10);

    for (n, (name, params)) in &instances {
        if let Some(&count) = expected_counts.get(name.as_str()) {
            assert_eq!(params.len(), count, "#{} {} has {} params, expected {}", n, name, params.len(), count);
        } else {
            // If it's a known entity but not in the table, fail
            if name.starts_with("IFC") {
                panic!("Entity {} (#{}) not in attribute count table. Add it.", name, n);
            }
        }
    }
}

#[test]
fn rooted_entities_have_unique_global_ids() {
    let mut session = build_demo_house();
    let text = export_ifc(&mut session);
    let instances = parse_data(&text).expect("Failed to parse DATA section");

    let mut ids: BTreeSet<String> = BTreeSet::new();

    for (n, (name, params)) in &instances {
        // Rooted entities usually have GlobalId as first param
        // We check if the first param is a string of 22 chars matching base64-like alphabet
        if let Some(Token::String(s)) = params.first() {
            if s.len() == 22 && is_global_id(s) {
                if !ids.insert(s.clone()) {
                    panic!("Duplicate GlobalId '{}' found in #{} {}", s, n, name);
                }
            }
        }
    }
}

// Spec: every IFCTRIANGULATEDFACESET's 4th parameter is a list of 3-integer
// lists, each index in 1..=the point count of the point list its 1st parameter
// references. The existing cartesian test only checked structure; this pins the
// bound check that was left as a TODO there.
#[test]
fn triangulated_facesets_reference_valid_point_indices() {
    let mut session = build_demo_house();
    let text = export_ifc(&mut session);
    let instances = parse_data(&text).expect("Failed to parse DATA section");

    let mut saw_face_set = false;
    for (n, (name, params)) in &instances {
        if name != "IFCTRIANGULATEDFACESET" {
            continue;
        }
        saw_face_set = true;
        // 1st param: the point list the face set indexes into; its point count is the bound.
        let point_list_count = match params.first() {
            Some(Token::Ref(r)) => match instances.get(r).map(|(_, p)| p.first()) {
                Some(Some(Token::List(pts))) => pts.len(),
                _ => 0,
            },
            _ => 0,
        };
        // 4th param: the index list, a list of 3-integer lists.
        match params.get(3) {
            Some(Token::List(indices)) => {
                assert!(!indices.is_empty(), "#{} {} has an empty index list", n, name);
                for tri in indices {
                    if let Token::List(vals) = tri {
                        assert_eq!(vals.len(), 3, "#{} {} triangle has {} indices", n, name, vals.len());
                        for v in vals {
                            match v {
                                Token::Int(i) => {
                                    assert!(
                                        *i >= 1 && *i <= point_list_count as i64,
                                        "#{} {} index {} is out of 1..{} (point list has {} pts)",
                                        n,
                                        name,
                                        i,
                                        point_list_count,
                                        point_list_count
                                    );
                                }
                                _ => panic!("index {v:?} is not an integer in #{} {}", n, name),
                            }
                        }
                    } else {
                        panic!("#{} {} index triangle is not a list of three", n, name);
                    }
                }
            }
            _ => panic!("#{n} {name} 4th param is not a list of index lists"),
        }
    }
    assert!(saw_face_set, "no IFCTRIANGULATEDFACESET found; the demo house should have bodies");
}

// Spec: a string is '...' with '' as an escaped quote and \Xhh / \X2...\X0\
// sequences staying inside the string. Those must land in one String token and
// never break the enclosing list.
#[test]
fn step_string_tokens_keep_escaped_quotes_and_hex_sequences_inside() {
    // 'a''b' -> a'b ; 'x\X41y' -> x\X41y (the \Xhh stays inside the string).
    let mut p = StepParser::new("('a''b','x\\X41y',7)");
    match p.parse_params() {
        Ok(v) => {
            assert_eq!(v.len(), 3, "{v:?}");
            assert_eq!(v[0], Token::String("a'b".into()), "escaped quote broke the string: {v:?}");
            assert_eq!(v[1], Token::String("x\\X41y".into()), "hex escape left the string: {v:?}");
            assert_eq!(v[2], Token::Int(7));
        }
        Err(e) => panic!("parser rejected a valid escaped-string list: {e}"),
    }
}

// Spec: "Any other character sequence is a parse error." The parser must actually
// reject malformed STEP rather than silently accept it.
#[test]
fn step_parser_rejects_malformed_parameter_lists() {
    // Each input is a malformed parameter list: an unterminated string, a
    // missing closing paren, and a dangling '#'. None may parse to a valid token list.
    let malformed = ["('unterminated", "(1, 2, 3", "(#"];
    for bad in malformed {
        let mut p = StepParser::new(bad);
        match p.parse_params() {
            Err(_) => {}
            Ok(v) => panic!("parser accepted malformed list {bad:?} as {v:?}"),
        }
    }
}

// Spec token set: #n ref, $, *, string, .enum., int, real, list (...) and a typed
// value IFCNAME(token). A well-formed list exercising each kind in order must
// parse to exactly those tokens.
#[test]
fn step_parser_accepts_the_full_token_set_in_order() {
    let mut p = StepParser::new("('name',.ENUM.,7,3.5,(1,2),#2,$,*,IFCNAME(1.5))");
    match p.parse_params() {
        Ok(v) => {
            assert_eq!(v.len(), 9, "{v:?}");
            assert_eq!(v[0], Token::String("name".into()));
            assert_eq!(v[1], Token::Enum("ENUM".to_string()));
            assert_eq!(v[2], Token::Int(7));
            assert_eq!(v[3], Token::Real(3.5));
            assert_eq!(v[4], Token::List(vec![Token::Int(1), Token::Int(2)]));
            assert_eq!(v[5], Token::Ref(2));
            assert_eq!(v[6], Token::Dollar);
            assert_eq!(v[7], Token::Star);
            assert_eq!(v[8], Token::Typed("IFCNAME".to_string(), Box::new(Token::Real(1.5))));
        }
        Err(e) => panic!("parser rejected a valid token list: {e}"),
    }
}

// Spec: an empty list `()` with no tokens must parse to an empty vec, not an error.
#[test]
fn step_parser_empty_list_is_empty() {
    let mut p = StepParser::new("()");
    match p.parse_params() {
        Ok(v) => assert_eq!(v, vec![], "{v:?}"),
        Err(e) => panic!("parser rejected an empty list: {e}"),
    }
}

// Spec: `''` is an escaped quote that stays inside the string. A string whose body is
// x'y' (two `''` escapes) must land in one String token.
#[test]
fn step_parser_string_of_escaped_quotes() {
    // ' x '' y '' '  ->  body is x'y'.
    let mut p = StepParser::new("('x''y''')");
    match p.parse_params() {
        Ok(v) => {
            assert_eq!(v.len(), 1, "{v:?}");
            assert_eq!(v[0], Token::String("x'y'".into()), "{v:?}");
        }
        Err(e) => panic!("parser rejected a valid escaped-quote string: {e}"),
    }
}

// Spec: signs and exponents in reals, and bare integers, are distinct token kinds.
#[test]
fn step_parser_exponent_and_signs() {
    let mut p = StepParser::new("(-1.5e3, 2.0, -7, +4)");
    match p.parse_params() {
        Ok(v) => {
            assert_eq!(v.len(), 4, "{v:?}");
            assert_eq!(v[0], Token::Real(-1500.0), "{v:?}");
            assert_eq!(v[1], Token::Real(2.0), "{v:?}");
            assert_eq!(v[2], Token::Int(-7), "{v:?}");
            assert_eq!(v[3], Token::Int(4), "{v:?}");
        }
        Err(e) => panic!("parser rejected a valid signed/exponent list: {e}"),
    }
}

/// Every typed value names an IFC defined type (its name starts with `IFC`, in capitals as STEP
/// writes it), and every `IfcPropertyEnumeratedValue` names the `IfcPropertyEnumeration` its
/// values come from and stays inside that enumeration's values. `PEnum_ElementStatus` is the
/// enumeration's *name*, not a type: `PEnum_ElementStatus(.EXISTING.)` is no IFC value.
#[test]
fn a_marked_demo_house_export_carries_status_in_the_standard_form() {
    use cadcraft_doc::arch::{ArchId, ObjectStatus};
    let mut session = build_demo_house();
    session.doc_mut().expect("a drawing").arch.set_status("wall", ArchId(0), Some(ObjectStatus::New));
    let text = export_ifc(&mut session);
    assert!(text.contains("=IFCPROPERTYENUMERATION("), "a marked export writes the Status enumeration: {text}");
    let instances = parse_data(&text).expect("the marked export parses");
    check_typed_and_enumerated(&instances).expect("a marked export's Status follows the standard");
}

fn check_typed_and_enumerated(instances: &BTreeMap<u32, (String, Vec<Token>)>) -> Result<(), String> {
    fn walk(tokens: &[Token]) -> Result<(), String> {
        for t in tokens {
            match t {
                Token::Typed(name, inner) => {
                    if !name.starts_with("IFC") {
                        return Err(format!("typed value {name} does not name an IFC type"));
                    }
                    walk(&[*inner.clone()])?;
                }
                Token::List(items) => walk(items)?,
                _ => {}
            }
        }
        Ok(())
    }
    for (n, (_name, params)) in instances {
        walk(params).map_err(|e| format!("#{n}: {e}"))?;
    }
    let mut enumerations: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for (n, (name, params)) in instances {
        if name != "IFCPROPERTYENUMERATION" {
            continue;
        }
        if params.len() != 3 {
            return Err(format!("#{n} IFCPROPERTYENUMERATION has {} params, expected 3", params.len()));
        }
        let Token::List(values) = &params[1] else {
            return Err(format!("#{n} IFCPROPERTYENUMERATION values are not a list"));
        };
        let mut words = Vec::new();
        for v in values {
            let Token::Typed(tname, inner) = v else {
                return Err(format!("#{n} enumeration value {v:?} is not a typed value"));
            };
            if tname != "IFCLABEL" {
                return Err(format!("#{n} enumeration value is {tname}, not IFCLABEL"));
            }
            let Token::String(word) = inner.as_ref() else {
                return Err(format!("#{n} enumeration value is not a string"));
            };
            words.push(word.clone());
        }
        enumerations.insert(*n, words);
    }
    for (n, (name, params)) in instances {
        if name != "IFCPROPERTYENUMERATEDVALUE" {
            continue;
        }
        if params.len() != 4 {
            return Err(format!("#{n} IFCPROPERTYENUMERATEDVALUE has {} params, expected 4", params.len()));
        }
        let Token::Ref(enumeration) = params[3] else {
            return Err(format!("#{n} IFCPROPERTYENUMERATEDVALUE has no enumeration reference"));
        };
        let Some(words) = enumerations.get(&enumeration) else {
            return Err(format!("#{n} IFCPROPERTYENUMERATEDVALUE refers to #{enumeration}, which is no enumeration"));
        };
        let Token::List(values) = &params[2] else {
            return Err(format!("#{n} IFCPROPERTYENUMERATEDVALUE value is not a list"));
        };
        if values.is_empty() {
            return Err(format!("#{n} IFCPROPERTYENUMERATEDVALUE has no value"));
        }
        for v in values {
            let Token::Typed(tname, inner) = v else {
                return Err(format!("#{n} enumerated value {v:?} is not a typed value"));
            };
            if tname != "IFCLABEL" {
                return Err(format!("#{n} enumerated value is {tname}, not IFCLABEL"));
            }
            let Token::String(word) = inner.as_ref() else {
                return Err(format!("#{n} enumerated value is not a string"));
            };
            if !words.contains(word) {
                return Err(format!("#{n} enumerated value {word} is not in enumeration #{enumeration}"));
            }
        }
    }
    Ok(())
}

#[test]
fn enumerated_status_names_its_enumeration_and_stays_inside_it() {
    let good = "DATA;\n#1=IFCPROPERTYENUMERATION('PEnum_ElementStatus',(IFCLABEL('NEW'),IFCLABEL('EXISTING'),IFCLABEL('DEMOLISH'),IFCLABEL('TEMPORARY'),IFCLABEL('OTHER'),IFCLABEL('NOTKNOWN'),IFCLABEL('UNSET')),$);\n#2=IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('EXISTING')),#1);\nENDSEC;\n";
    let instances = parse_data(good).expect("the standard's Status form parses");
    assert!(check_typed_and_enumerated(&instances).is_ok(), "the standard's Status form is valid");

    let bad = [
        (
            "the enumeration's name as a type, with no reference",
            "DATA;\n#1=IFCPROPERTYENUMERATEDVALUE('Status',$,(PEnum_ElementStatus(.EXISTING.)),$);\nENDSEC;\n",
        ),
        (
            "a value with no enumeration reference",
            "DATA;\n#1=IFCPROPERTYENUMERATION('PEnum_ElementStatus',(IFCLABEL('EXISTING')),$);\n#2=IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('EXISTING')),$);\nENDSEC;\n",
        ),
        (
            "a value not in its enumeration",
            "DATA;\n#1=IFCPROPERTYENUMERATION('PEnum_ElementStatus',(IFCLABEL('EXISTING')),$);\n#2=IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('NEW')),#1);\nENDSEC;\n",
        ),
        ("a reference to something that is no enumeration", "DATA;\n#1=IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('EXISTING')),#9);\nENDSEC;\n"),
    ];
    for (what, text) in bad {
        let instances = parse_data(text).unwrap_or_else(|e| panic!("{what}: the bad form should still parse: {e}"));
        assert!(check_typed_and_enumerated(&instances).is_err(), "{what}: refused");
    }
}

fn is_global_id(s: &str) -> bool {
    if s.len() != 22 {
        return false;
    }
    let first = s.as_bytes()[0];
    if !(first.is_ascii_digit() && first >= b'0' && first <= b'3') {
        return false;
    }
    s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'$')
}
