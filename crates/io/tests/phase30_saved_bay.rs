//! A drawing saved at the end of phase 30 — before door and window types existed — and its bay window
//! stand their full projection depth out.
//!
//! The fixture carries no `window_type`, so the opening takes its type from the one style table, as a
//! drawing loaded before types existed does: a bay is a 0.6 m depth at 45 degrees. On a 1.2 m unit
//! that run reaches the middle of the unit, where the two outer corners of the projection meet and
//! the centre panel collapses to a point — and the bay reported two panes half a depth out instead of
//! three with its centre one depth out. The numbers below are the fixture's own, read out of its
//! `CADCRAFT_ARCH` record, and the panes are the ones `cadcraft_arch3d::opening_parts` reports.
//!
//! The bay is in `phase-30-every-style.dxf` (every phase-30 style, one opening per style); the
//! showcase fixture holds hinged and shower doors and slider windows and no bay.

use std::path::PathBuf;

use serde_json::Value;

/// The projection depth the style table gives a bay, in metres.
const BAY_DEPTH: f64 = 0.6;

/// The workspace's `tests/fixtures/phase-30` folder.
fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/phase-30")
}

/// The arch model of the `CADCRAFT_ARCH` XRECORD. Its JSON is split into DXF group-code 1 chunks, so
/// the chunks are rejoined by dropping each `1` group code, exactly as the acceptance check reads it.
fn arch_model(text: &str) -> Value {
    let lines: Vec<&str> = text.lines().collect();
    let Some(at) = lines.iter().position(|l| l.trim_start().starts_with("{\"version\":")) else {
        panic!("the fixture holds no CADCRAFT_ARCH record");
    };
    let mut out = String::new();
    let mut i = at;
    while i < lines.len() {
        let line = lines[i];
        if line.trim() == "0" {
            break;
        }
        if line.trim() == "1" {
            i += 1;
            if i < lines.len() {
                out.push_str(lines[i].trim());
            }
        } else {
            out.push_str(line.trim());
        }
        i += 1;
    }
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("the arch record is not JSON: {e}"))
}

/// The saved bay window and its host wall, out of the fixture's arch record. The opening carries no
/// `window_type`, exactly as a drawing saved before types existed does, so it takes its type from the
/// style table when it is read.
fn saved_bay() -> (cadcraft_doc::Wall, cadcraft_doc::arch::Opening) {
    let path = fixtures().join("phase-30-every-style.dxf");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let model = arch_model(&text);
    let walls = model["model"]["walls"].as_array().cloned().unwrap_or_default();
    let openings = model["model"]["openings"].as_array().cloned().unwrap_or_default();
    let bay = openings.iter().find(|o| o["style"].as_str() == Some("bay")).cloned().unwrap_or_else(|| panic!("the fixture holds no bay window"));
    let host = bay["host"].as_u64().unwrap_or(u64::MAX);
    let wall =
        walls.iter().find(|w| w["id"].as_u64() == Some(host)).cloned().unwrap_or_else(|| panic!("the bay's host wall {host} is not in the record"));
    let point = |v: &Value| (v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0));
    let (sx, sy) = point(&wall["start"]);
    let (ex, ey) = point(&wall["end"]);
    // The fixture's own ids: the bay is o16 on w2, the north exterior wall.
    let wall_model = cadcraft_doc::Wall {
        id: cadcraft_doc::ArchId(2),
        start: cadcraft_geom::Vec2::new(sx, sy),
        end: cadcraft_geom::Vec2::new(ex, ey),
        thickness: wall["thickness"].as_f64().unwrap_or(0.2),
        height: wall["height"].as_f64().unwrap_or(2.7),
        ..Default::default()
    };
    let opening = cadcraft_doc::arch::Opening {
        id: cadcraft_doc::ArchId(16),
        host: wall_model.id,
        offset: bay["offset"].as_f64().unwrap_or(0.0),
        width: bay["width"].as_f64().unwrap_or(1.2),
        height: bay["height"].as_f64().unwrap_or(1.2),
        sill: bay["sill"].as_f64().unwrap_or(0.9),
        style: bay["style"].as_str().unwrap_or("bay").to_string(),
        kind: cadcraft_doc::arch::OpeningKind::Window,
        ..Default::default()
    };
    (wall_model, opening)
}

/// How far a pane's centre stands beyond the host wall's **exterior** face — the right side of
/// start → end, at `+thickness / 2` — in metres.
fn beyond_face(pane: &cadcraft_arch3d::opening_parts::Pane, wall: &cadcraft_doc::Wall, out: cadcraft_geom::Vec2) -> f64 {
    let p = cadcraft_geom::Vec2::new(pane.centre[0], pane.centre[1]);
    (p - wall.start).dot(out) - (wall.thickness / 2.0).abs()
}

/// A bay window saved before types existed stands its full depth out: it carries three panes and its
/// centre one is one projection depth (0.6 m) beyond the wall's exterior face — the right side of
/// start → end — running parallel to the wall.
#[test]
fn saved_phase30_bay_centre_pane_is_its_depth_out() {
    let (wall, opening) = saved_bay();
    println!(
        "saved bay o{} on w{}: {} {} -> {} {} thickness {}, width {} offset {}",
        opening.id.0, wall.id.0, wall.start.x, wall.start.y, wall.end.x, wall.end.y, wall.thickness, opening.width, opening.offset
    );

    let dir = (wall.end - wall.start).normalized();
    assert!(dir.is_finite(), "the host wall has a direction");
    // The exterior face's unit normal: the right side of start -> end.
    let out = cadcraft_geom::Vec2::new(dir.y, -dir.x);
    // The style table's bay: a 0.6 m depth at 45 degrees, so the side panels run 0.6 m along the
    // wall — on a 1.2 m unit that is the middle of the unit, where the centre panel collapses.
    let run = BAY_DEPTH / 45.0f64.to_radians().tan();
    println!("the side panels' run along the wall is {run:.4} m of the unit's {} m", opening.width);

    // The panes the builder reports, with the opening typed through the style table as it is.
    let mut model = cadcraft_doc::ArchModel::default();
    model.walls.push(wall.clone());
    let panes = cadcraft_arch3d::opening_parts::panes(&model, &opening);
    println!("the bay reports {} panes", panes.len());
    assert_eq!(panes.len(), 3, "a bay carries one pane per panel: {:?}", panes.iter().map(|p| p.centre).collect::<Vec<_>>());

    let beyond: Vec<f64> = panes.iter().map(|p| beyond_face(p, &wall, out)).collect();
    for (k, b) in beyond.iter().enumerate() {
        println!("pane {k} stands {b:.4} m beyond the exterior face");
        assert!(b.is_finite() && *b > 0.0, "pane {k} sits inside the exterior face: {b}");
    }
    let centre = &panes[1];
    assert!(
        (beyond[1] - BAY_DEPTH).abs() <= 0.01,
        "the centre pane of the saved bay stands {:?} m beyond the exterior face, not the projection depth {:?}",
        beyond[1],
        BAY_DEPTH
    );
    // The centre panel runs parallel to the wall, so its normal is across it, not along it.
    let normal = cadcraft_geom::Vec2::new(centre.normal[0], centre.normal[1]);
    assert!(normal.dot(dir).abs() < 1e-6, "the centre panel does not run parallel to the wall: {:?}", centre.normal);
    assert!(normal.dot(out) > 0.999, "the centre panel faces out of the wall: {:?}", centre.normal);
    // The two side panels are in by half the depth, which is what the check read as `[0.30, 0.30]`.
    for k in [0usize, 2] {
        assert!((beyond[k] - BAY_DEPTH / 2.0).abs() <= 0.01, "side panel {k} is not half the depth out: {}", beyond[k]);
    }
}
