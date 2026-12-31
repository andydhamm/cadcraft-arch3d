//! The `wall.length` command: set the length of a straight wall's middle line.
//!
//! JSON parameters:
//!
//! - `id`: required, a wall such as `"w0"`.
//! - `length`: required, metres for the wall's middle line; finite and at least 0.1.
//! - `end`: optional, `"start" | "end" | "both"`; default `"end"`.
//!
//! The named end moves along the wall's direction. `both` moves each end by half the difference in
//! one undo step. Joined walls come along as they do for `arch.wall.stretch`; openings keep their
//! places, and an opening that would stand past an end is refused before anything is written.

use cadcraft_doc::arch::ArchId;
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad};
use crate::{Result, Session};

const CMD: &str = "wall.length";
const MIN_LENGTH: f64 = 0.1;

/// Command specs for the wall length module.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new(CMD, "Wall Length", run_wall_length).menu(&["Architecture", "Walls", "Wall Length"])]
}

/// Which end of the wall moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Start,
    End,
    Both,
}

impl End {
    fn name(self) -> &'static str {
        match self {
            End::Start => "start",
            End::End => "end",
            End::Both => "both",
        }
    }

    fn parse(cmd: &str, p: &Value) -> Result<End> {
        let given = |key: &str| p.get(key).filter(|v| !v.is_null());
        match given("end").and_then(Value::as_str) {
            None => Ok(End::End),
            Some("start") => Ok(End::Start),
            Some("end") => Ok(End::End),
            Some("both") => Ok(End::Both),
            Some(word) => Err(bad(cmd, format!("`end` `{word}` must be start, end or both"))),
        }
    }
}

/// Parse a wall id: `"w3"` or the bare number (string or JSON number).
fn parse_wall_id(cmd: &str, p: &Value) -> Result<ArchId> {
    let err = || bad(cmd, "`id` must name a wall, like \"w0\"");
    let raw = match p.get("id") {
        Some(Value::String(t)) => t.trim().to_ascii_lowercase(),
        Some(Value::Number(n)) => n.as_u64().ok_or_else(err)?.to_string(),
        _ => return Err(err()),
    };
    let digits = raw.strip_prefix('w').unwrap_or(&raw);
    digits.parse::<u32>().map(ArchId).map_err(|_| err())
}

/// `length` in metres; refused before anything is written.
fn parse_length(cmd: &str, p: &Value) -> Result<f64> {
    let length = p
        .get("length")
        .filter(|v| !v.is_null())
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= MIN_LENGTH)
        .ok_or_else(|| bad(cmd, format!("`length` must be a finite number at least {MIN_LENGTH}")))?;
    Ok(length)
}

fn wall_label(id: ArchId) -> String {
    format!("w{}", id.0)
}

fn endpoint(label: ArchId) -> String {
    format!("`{}`", wall_label(label))
}

/// The two ends of a straight wall's middle line.
fn straight_points(w: &cadcraft_doc::arch::Wall) -> Result<[Vec2; 2]> {
    let [a, b] = [w.start, w.end];
    if !a.is_finite() || !b.is_finite() || a.dist(b) < 1e-9 {
        return Err(bad(CMD, "`id`: the wall has no measurable middle line"));
    }
    Ok([a, b])
}

/// Refuse an opening of the wall that would stand past either end of the new length.
fn check_openings(arch: &cadcraft_doc::arch::ArchModel, id: ArchId, length: f64) -> Result<()> {
    for o in arch.openings.iter().filter(|o| o.host == id) {
        let half = (o.width / 2.0).max(0.0);
        if o.offset < half - 1e-9 || o.offset > length - half + 1e-9 {
            return Err(bad(CMD, format!("`length`: {} would stand past the end of {}", format!("o{}", o.id.0), endpoint(id))));
        }
    }
    Ok(())
}

/// The new endpoint coordinates for the chosen end.
fn targets_for([a, b]: [Vec2; 2], length: f64, end: End) -> Vec<(End, Vec2)> {
    let dir = Vec2::new((b.x - a.x) / a.dist(b), (b.y - a.y) / a.dist(b));
    match end {
        End::End => vec![(End::End, Vec2::new(a.x + dir.x * length, a.y + dir.y * length))],
        End::Start => vec![(End::Start, Vec2::new(b.x - dir.x * length, b.y - dir.y * length))],
        End::Both => {
            let mid = Vec2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            vec![
                (End::Start, Vec2::new(mid.x - dir.x * length / 2.0, mid.y - dir.y * length / 2.0)),
                (End::End, Vec2::new(mid.x + dir.x * length / 2.0, mid.y + dir.y * length / 2.0)),
            ]
        }
    }
}

fn stretch_call(id: ArchId, end: End, to: Vec2) -> Value {
    json!({"id": wall_label(id), "end": end.name(), "to": [to.x, to.y]})
}

/// Move one end of the wall through `arch.wall.stretch`, so the walls joined there, the rooms and the
/// roof follow the way they do for a grip stretch. The shared function in `stretch.rs` is private to
/// that module; until it is shared this is the same route the grips take.
fn stretch_end(s: &mut Session, id: ArchId, end: End, to: Vec2) -> Result<()> {
    s.execute("arch.wall.stretch", &stretch_call(id, end, to)).map(|_| ())
}

/// Run `wall.length`.
fn run_wall_length(s: &mut Session, p: &Value) -> Result<Value> {
    let id = parse_wall_id(CMD, p)?;
    let length = parse_length(CMD, p)?;
    let end = End::parse(CMD, p)?;

    let targets = {
        let d = s.doc()?;
        let w = d.arch.walls.iter().find(|w| w.id == id).ok_or_else(|| bad(CMD, format!("`id`: unknown wall `{}`", wall_label(id))))?;
        let points = straight_points(w)?;
        check_openings(&d.arch, id, length)?;
        targets_for(points, length, end)
    };

    let before: Vec<(ArchId, [Vec2; 2])> = {
        let d = s.doc()?;
        d.arch.walls.iter().map(|w| (w.id, [w.start, w.end])).collect()
    };

    for (end, to) in targets {
        stretch_end(s, id, end, to)?;
    }

    let moved = {
        let d = s.doc()?;
        before
            .into_iter()
            .filter(|(old_id, old)| {
                d.arch.walls.iter().find(|w| w.id == *old_id).is_some_and(|w| {
                    [w.start, w.end].iter().zip(old).any(|(now, then)| (now.x - then.x).abs() > 1e-9 || (now.y - then.y).abs() > 1e-9)
                })
            })
            .map(|(id, _)| wall_label(id))
            .collect::<Vec<_>>()
    };

    let length = {
        let d = s.doc()?;
        let w = d.arch.walls.iter().find(|w| w.id == id).ok_or_else(|| bad(CMD, format!("`id`: unknown wall `{}`", wall_label(id))))?;
        let [a, b] = straight_points(w)?;
        a.dist(b)
    };

    Ok(json!({"wall": wall_label(id), "length": length, "moved": moved}))
}

#[allow(clippy::unwrap_used, clippy::panic)]
#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session::new()
    }

    #[test]
    fn a_wall_gets_its_length_at_the_end_named() {
        let mut s = session();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [8.0, 0.0]]})).unwrap();
        let r = s.execute("wall.length", &json!({"id": "w0", "length": 6.0})).unwrap();
        assert_eq!(r["wall"], json!("w0"));
        assert!((r["length"].as_f64().unwrap() - 6.0).abs() < 1e-9, "{r}");
    }

    /// The neighbour ends where the shortening end was, so the corner is still closed.
    #[test]
    fn the_corner_stays_closed() {
        let mut s = session();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [8.0, 0.0]]})).unwrap();
        s.execute("wall", &json!({"points": [[8.0, 0.0], [8.0, 4.0]]})).unwrap();
        s.execute("wall.length", &json!({"id": "w0", "length": 6.0})).unwrap();
        let d = s.doc().unwrap();
        let corner = d.arch.walls.iter().find(|w| w.id == ArchId(1)).unwrap();
        assert!((corner.start.x - 6.0).abs() < 1e-6 && (corner.start.y - 0.0).abs() < 1e-6, "{:?}", corner.start);
        assert!((corner.end.x - 8.0).abs() < 1e-6 && (corner.end.y - 4.0).abs() < 1e-6, "{:?}", corner.end);
    }

    #[test]
    fn a_door_past_the_end_refuses_the_length() {
        let mut s = session();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [4.0, 0.0]]})).unwrap();
        s.execute("door", &json!({"wall": "w0", "offset": 1.8})).unwrap();
        let e = s.execute("wall.length", &json!({"id": "w0", "length": 2.0})).unwrap_err().to_string();
        assert!(e.contains("o0 would stand past the end of w0"), "{e}");
        assert!(e.contains("`length`"), "{e}");
        let d = s.doc().unwrap();
        let wall = d.arch.walls.iter().find(|w| w.id == ArchId(0)).unwrap();
        assert!((wall.start.dist(wall.end) - 4.0).abs() < 1e-9);
    }
}
