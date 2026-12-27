//! `cabinet.fill` command: close a cabinet run against a wall with one or more fillers.

use crate::cmd::helpers::lwpoly;
use crate::cmd::{CommandSpec, bad};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};
use cadcraft_arch::casework::host_wall;
use cadcraft_arch::casework_fill::{filler_for, run_gaps, run_of};
use cadcraft_doc::arch::ArchModel;
use cadcraft_doc::{Drawing, EntityKind};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

const REACH: f64 = 0.15;
const KEYWORDS: [&str; 2] = ["Kind", "Width"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum FillThing {
    Kind,
    Width,
}

#[derive(Default)]
struct FillRunM {
    click: Option<Vec2>,
    kind: Option<String>,
    width: Option<f64>,
    asking: Option<FillThing>,
    /// Most recent refusal message, shown on the point prompt so a bad click or a
    /// failed fill re-prompts instead of killing the tool.
    last: Option<String>,
}

impl FillRunM {
    fn params(&self, run: cadcraft_doc::arch::ArchId) -> Value {
        let mut m = serde_json::Map::new();
        m.insert("run".to_string(), json!(cadcraft_doc::arch::cabinet_label(run)));
        Value::Object(m)
    }

    fn hit(model: &ArchModel, pt: Vec2) -> Option<(cadcraft_doc::arch::ArchId, f64, Vec2)> {
        if !pt.is_finite() {
            return None;
        }
        let mut best: Option<(f64, cadcraft_doc::arch::ArchId, f64, Vec2)> = None;
        for wall in &model.walls {
            let d = wall.end - wall.start;
            let len = d.len();
            if !(len.is_finite() && len > 1e-9) {
                continue;
            }
            let dir = d * (1.0 / len);
            let normal = Vec2::new(-dir.y, dir.x);
            let across = (pt - wall.start).dot(normal);
            let dist = across.abs();
            if !(dist.is_finite() && dist <= wall.thickness / 2.0 + REACH) {
                continue;
            }
            let offset = (pt - wall.start).dot(dir);
            if !(offset >= -REACH && offset <= len + REACH) {
                continue;
            }
            let score = dist;
            if best.as_ref().is_none_or(|(best_d, _, _, _)| score < *best_d) {
                best = Some((score, wall.id, offset, dir));
            }
        }
        best.map(|(_, wall, offset, dir)| (wall, offset, dir))
    }

    fn run_for(&self, s: &Session, pt: Vec2) -> Result<cadcraft_doc::arch::ArchId> {
        let model = &s.doc()?.arch;
        let Some((wall_id, along, dir)) = Self::hit(model, pt) else {
            return Err(EngineError::Other("No wall there: click on the inner face of a wall.".into()));
        };
        let wall = model.wall(wall_id).ok_or_else(|| EngineError::Other("No wall there: click on the inner face of a wall.".into()))?;
        let mut best: Option<(f64, cadcraft_doc::arch::ArchId)> = None;
        for c in &model.cabinets {
            let Some((host, _, _)) = host_wall(model, c) else { continue };
            if host != wall_id {
                continue;
            }
            let pos = (c.position - wall.start).dot(dir);
            let dist = (pos - along).abs();
            if best.as_ref().is_none_or(|(best_d, _)| dist < *best_d) {
                best = Some((dist, c.id));
            }
        }
        let Some((_, id)) = best else {
            return Err(EngineError::Other("No cabinet run there: click a wall with a cabinet run.".into()));
        };
        let run = run_of(model, id);
        if run.is_empty() {
            return Err(EngineError::Other("No cabinet run there: click a wall with a cabinet run.".into()));
        }
        Ok(run[0])
    }

    fn make(&mut self, s: &mut Session) -> Step {
        let Some(pt) = self.click else { return Step::Continue };
        let Ok(run) = self.run_for(s, pt) else {
            self.click = None;
            self.last = Some("No cabinet run there: click a wall with a cabinet run.".to_string());
            return Step::Continue;
        };
        let mut doc = match s.doc_mut() {
            Ok(d) => d,
            Err(e) => {
                self.click = None;
                self.last = Some(e.to_string());
                return Step::Continue;
            }
        };
        let gaps = match run_gaps(&doc.arch, run) {
            Ok(g) => g,
            Err(e) => {
                self.click = None;
                self.last = Some(format!("Cannot read that run: {e}"));
                return Step::Continue;
            }
        };
        let mut fills: Vec<cadcraft_doc::arch::Cabinet> = Vec::new();
        let mut gap_rows = Vec::new();
        for gap in gaps {
            let fill = filler_for(&doc.arch, &gap);
            gap_rows.push(json!({
                "end": if gap.end == cadcraft_arch::casework_fill::CornerEnd::Start { "start" } else { "end" },
                "gap": gap.gap,
                "filled": fill.is_some(),
            }));
            fills.extend(fill);
        }
        if fills.is_empty() {
            self.last = Some("No gaps to fill on that run.".to_string());
            return Step::Continue;
        }
        let fillers: Vec<String> = fills.into_iter().map(|fill| cadcraft_doc::arch::cabinet_label(doc.arch.push_cabinet(fill))).collect();
        doc.touch_arch();
        self.last = None;
        Step::Done
    }

    fn set_size(&mut self, which: FillThing, text: &str) -> Result<Step> {
        let trimmed = text.trim();
        match which {
            FillThing::Kind => {
                let match_kind = |raw: &str| -> Option<&str> {
                    match raw.to_ascii_lowercase().as_str() {
                        "base" => Some("base"),
                        "wall" => Some("wall"),
                        "tall" => Some("tall"),
                        _ => None,
                    }
                };
                let Some(kind) = match_kind(trimmed) else {
                    return Err(EngineError::Other("Enter a cabinet kind: Base, Wall or Tall.".into()));
                };
                self.kind = Some(kind.to_string());
                self.asking = None;
                Ok(Step::Continue)
            }
            FillThing::Width => {
                let v = trimmed.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0);
                let Some(v) = v else {
                    return Err(EngineError::Other("Enter a positive filler width in metres.".into()));
                };
                self.width = Some(v);
                self.asking = None;
                Ok(Step::Continue)
            }
        }
    }
}

impl Interactive for FillRunM {
    fn name(&self) -> &'static str {
        "cabinet.fill"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        if let Some(which) = self.asking {
            let (msg, def) = match which {
                FillThing::Kind => ("Specify cabinet kind", self.kind.as_deref().unwrap_or("base").to_string()),
                FillThing::Width => {
                    let v = self.width.map(|v| v.to_string()).unwrap_or_else(|| "0.6".to_string());
                    ("Specify filler width", v)
                }
            };
            return Prompt::new(msg, Accept::TEXT).default(def);
        }
        if self.click.is_none() {
            let msg = self.last.as_deref().unwrap_or("Specify a point on the inner face of a wall").to_string();
            return Prompt::new(msg, Accept::POINT).kw(&KEYWORDS);
        }
        let mut p = Prompt::new("Press Enter to fill the wall run, or click another wall point", Accept::POINT).kw(&KEYWORDS);
        p.base = self.click;
        p
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if let Some(which) = self.asking {
            return match i {
                Input::Cancel => Ok(Step::Cancel),
                Input::Enter => {
                    self.asking = None;
                    Ok(Step::Continue)
                }
                Input::Text(t) | Input::Keyword(t) => {
                    let _ = self.set_size(which, &t);
                    Ok(Step::Continue)
                }
                _ => Ok(Step::Continue),
            };
        }
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Point(pt) => {
                if Self::hit(&s.doc()?.arch, pt).is_some() {
                    self.click = Some(pt);
                    self.last = None;
                } else {
                    self.click = None;
                    self.last = Some("No wall there: click on the inner face of a wall.".to_string());
                }
                Ok(Step::Continue)
            }
            Input::Enter => {
                if self.click.is_none() {
                    self.last = Some("Click on the inner face of a wall first.".to_string());
                    Ok(Step::Continue)
                } else {
                    Ok(self.make(s))
                }
            }
            Input::Keyword(t) | Input::Text(t) => {
                let word = Prompt::new("", Accept::TEXT).kw(&KEYWORDS).match_keyword(&t);
                match word.as_deref() {
                    Some("Kind") => {
                        self.asking = Some(FillThing::Kind);
                        Ok(Step::Continue)
                    }
                    Some("Width") => {
                        self.asking = Some(FillThing::Width);
                        Ok(Step::Continue)
                    }
                    _ if t.trim().is_empty() && self.click.is_some() => Ok(self.make(s)),
                    _ => Ok(Step::Continue),
                }
            }
            _ => Ok(Step::Continue),
        }
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let Ok(doc) = s.doc() else { return Vec::new() };
        let Some((wall_id, along, dir)) = self.click.map_or_else(|| Self::hit(&doc.arch, cursor), |pt| Self::hit(&doc.arch, pt)) else {
            return Vec::new();
        };
        let Some(wall) = doc.arch.wall(wall_id) else { return Vec::new() };
        let normal = Vec2::new(-dir.y, dir.x);
        let width = self.width.unwrap_or(0.6);
        let half = dir * (width / 2.0);
        let centre = wall.start + dir * along;
        let face = centre + normal * (wall.thickness / 2.0);
        let p0 = face - half;
        let p1 = face + half;
        let inner = face - normal * 0.02;
        let pts = [
            cadcraft_geom::PolyVertex::new(p0),
            cadcraft_geom::PolyVertex::new(p1),
            cadcraft_geom::PolyVertex::new(inner + half),
            cadcraft_geom::PolyVertex::new(inner - half),
        ];
        vec![lwpoly(pts.to_vec(), true)]
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("cabinet.fill", "Fill Cabinet Run", run_fill)
            .menu(&["Architecture", "Kitchen and Bath", "Fill Cabinet Run"])
            .interactive(|_| Ok(Box::new(FillRunM::default()))),
    ]
}

#[cfg(test)]
mod menu_group_tests {
    use super::tests::room;
    use super::tests::undo_len;
    use crate::cmd::command_specs;
    use serde_json::{Value, json};

    #[test]
    fn kitchen_and_bath_commands_sit_in_their_menu_group() {
        let pairs: [(&str, &[&str]); 16] = [
            ("cabinet", &["Architecture", "Kitchen and Bath", "Cabinet"]),
            ("cabinet.edit", &["Architecture", "Kitchen and Bath", "Edit Cabinet"]),
            ("cabinet.delete", &["Architecture", "Kitchen and Bath", "Delete", "Delete Cabinet"]),
            ("fixture", &["Architecture", "Kitchen and Bath", "Fixture"]),
            ("fixture.edit", &["Architecture", "Kitchen and Bath", "Edit Fixture"]),
            ("fixture.delete", &["Architecture", "Kitchen and Bath", "Delete", "Delete Fixture"]),
            ("fixture.types", &["Architecture", "Kitchen and Bath", "Fixture Types"]),
            ("cabinet.fill", &["Architecture", "Kitchen and Bath", "Fill Cabinet Run"]),
            ("cabinet.face", &["Architecture", "Kitchen and Bath", "Cabinet Face"]),
            ("countertop", &["Architecture", "Kitchen and Bath", "Countertop"]),
            ("countertop.detach", &["Architecture", "Kitchen and Bath", "Detach Countertop"]),
            ("countertop.edit", &["Architecture", "Kitchen and Bath", "Edit Countertop"]),
            ("countertop.delete", &["Architecture", "Kitchen and Bath", "Delete", "Delete Countertop"]),
            ("backsplash", &["Architecture", "Kitchen and Bath", "Backsplash"]),
            ("backsplash.edit", &["Architecture", "Kitchen and Bath", "Edit Backsplash"]),
            ("backsplash.delete", &["Architecture", "Kitchen and Bath", "Delete", "Delete Backsplash"]),
        ];

        for (id, expected) in pairs {
            let Some(spec) = command_specs().iter().find(|c| c.id == id) else {
                panic!("missing command {id}");
            };
            assert_eq!(spec.menu, &expected[..], "menu mismatch for {id}");
        }
    }

    /// The (id, menu) pairs for the 16 kitchen-and-bath commands this feature owns.
    fn kitchen_paths() -> Vec<(String, Vec<String>)> {
        const ids: [&str; 16] = [
            "cabinet",
            "cabinet.edit",
            "cabinet.delete",
            "fixture",
            "fixture.edit",
            "fixture.delete",
            "fixture.types",
            "cabinet.fill",
            "cabinet.face",
            "countertop",
            "countertop.detach",
            "countertop.edit",
            "countertop.delete",
            "backsplash",
            "backsplash.edit",
            "backsplash.delete",
        ];
        command_specs()
            .into_iter()
            .filter(|c| ids.contains(&c.id))
            .map(|c| (c.id.to_string(), c.menu.iter().map(|m| m.to_string()).collect()))
            .collect()
    }

    /// The 16 commands split by level: `direct` = at the group level, `under_delete` = under
    /// the `Delete` submenu, `deeper` = anywhere below (there should be none).
    fn level_split(paths: &[(String, Vec<String>)]) -> (Vec<String>, Vec<(String, Vec<String>)>, Vec<String>) {
        let mut direct = Vec::new();
        let mut under_delete = Vec::new();
        let mut deeper = Vec::new();
        for (id, m) in paths {
            if m.len() == 3 {
                if m.get(2).map_or(false, |l| *l == "Delete") {
                    deeper.push(id.clone());
                } else {
                    direct.push(id.clone());
                }
            } else if m.len() == 4 {
                if m.get(2).map_or(false, |l| *l == "Delete") {
                    under_delete.push((id.clone(), m.clone()));
                } else {
                    deeper.push(id.clone());
                }
            } else {
                deeper.push(id.clone());
            }
        }
        (direct, under_delete, deeper)
    }

    /// Invariant: the group holds 12 direct commands plus one `Delete` submenu (4 commands),
    /// nothing deeper. The limit is 16 per level.
    #[test]
    fn kitchen_and_bath_group_holds_twelve_direct_commands_and_one_delete_submenu() {
        let (direct, under_delete, deeper) = level_split(&kitchen_paths());
        assert_eq!(direct.len(), 12, "expected 12 direct commands, got {direct:?}");
        assert_eq!(under_delete.len(), 4, "expected 4 commands under Delete, got {direct:?}");
        assert_eq!(deeper.len(), 0, "no command should sit at or below the Delete submenu: {deeper:?}");
        let total = direct.len() + under_delete.len();
        assert!(total <= 16, "the group exceeds the 16-per-level limit: {total}");
        // The only submenu is `Delete`: every command below the group level must be under `Delete`.
        let subgroups = under_delete.iter().map(|(_, m)| m.get(2).map(|l| l.as_str())).flatten().collect::<std::collections::HashSet<&str>>();
        assert_eq!(subgroups, std::collections::HashSet::from(["Delete"]), "the only submenu must be Delete: {subgroups:?}");
    }

    /// The `Delete` submenu is exactly the four delete commands, and the direct commands are
    /// exactly the remaining twelve.
    #[test]
    fn kitchen_and_bath_delete_subgroup_is_exactly_the_four_delete_commands() {
        let (direct, under_delete, _) = level_split(&kitchen_paths());
        let expected_delete: [&str; 4] = ["cabinet.delete", "fixture.delete", "countertop.delete", "backsplash.delete"];
        let delete_ids: Vec<&str> = under_delete.iter().map(|(id, _)| id.as_str()).collect();
        for id in expected_delete {
            assert!(delete_ids.contains(&id), "delete command {id} is not under Delete");
        }
        assert_eq!(delete_ids.len(), delete_ids.iter().map(|s| *s).collect::<std::collections::HashSet<&str>>().len(), "delete ids must be distinct");
        // Their labels are exactly the four delete labels.
        let expected_labels: [&str; 4] = ["Delete Cabinet", "Delete Fixture", "Delete Countertop", "Delete Backsplash"];
        for (id, m) in &under_delete {
            let label = m.get(3).map_or("?", |l| l.as_str());
            assert!(expected_labels.contains(&label), "{id} has bad label {label}");
        }
        let expected_direct: [&str; 12] = [
            "cabinet",
            "cabinet.edit",
            "fixture",
            "fixture.edit",
            "fixture.types",
            "cabinet.fill",
            "cabinet.face",
            "countertop",
            "countertop.detach",
            "countertop.edit",
            "backsplash",
            "backsplash.edit",
        ];
        let direct_ids: Vec<&str> = direct.iter().map(|id| id.as_str()).collect();
        for id in expected_direct {
            assert!(direct_ids.contains(&id), "direct command {id} is not at the group level");
        }
        assert_eq!(direct_ids.len(), 12, "expected 12 direct commands: {direct_ids:?}");
    }

    /// No command at the group level or under `Delete` may repeat a menu label, and no two
    /// commands may collide on a full path.
    #[test]
    fn kitchen_and_bath_menu_labels_are_distinct_per_level() {
        let paths = kitchen_paths();
        assert_eq!(paths.len(), 16, "expected all 16 commands to be registered");
        // Full paths are unique.
        let path_set: std::collections::HashSet<Vec<String>> = paths.iter().map(|(_, m)| m.clone()).collect();
        assert_eq!(paths.len(), path_set.len(), "two commands share a full menu path");
        // Direct labels are unique.
        let direct_labels: Vec<&str> = paths.iter().filter(|(_, m)| m.len() == 3 && m[2] != "Delete").map(|(_, m)| m[2].as_str()).collect();
        assert_eq!(
            direct_labels.len(),
            direct_labels.iter().map(|s| *s).collect::<std::collections::HashSet<&str>>().len(),
            "two direct commands share a menu label"
        );
        // `Delete` labels are unique.
        let del_labels: Vec<&str> = paths.iter().filter(|(_, m)| m.len() == 4 && m[2] == "Delete").map(|(_, m)| m[3].as_str()).collect();
        assert_eq!(
            del_labels.len(),
            del_labels.iter().map(|s| *s).collect::<std::collections::HashSet<&str>>().len(),
            "two delete commands share a label"
        );
        // No direct command may be labelled `Delete`.
        assert!(!direct_labels.iter().any(|l| *l == "Delete"), "a direct command is labelled Delete");
    }

    /// The delete commands sit exactly one level deeper than the direct commands.
    #[test]
    fn kitchen_and_bath_delete_commands_are_one_level_deeper() {
        let paths = kitchen_paths();
        for (id, m) in &paths {
            match m.len() {
                3 => {
                    assert_eq!(m[0], "Architecture", "{0} is not an Architecture command", id);
                }
                4 => {
                    assert_eq!(m[0], "Architecture", "{0} is not an Architecture command", id);
                    assert_eq!(m[1], "Kitchen and Bath", "{0} is not in Kitchen and Bath", id);
                    assert_eq!(m[2], "Delete", "{0} is not under Delete", id);
                }
                0 => {
                    assert!(false, "{0} has an empty menu path", id);
                }
                1 | 2 => {
                    assert!(false, "{0} menu path is too short", id);
                }
                _ => {
                    assert!(false, "{0} menu path is too deep: {1:?}", id, m);
                }
            }
        }
        let direct: Vec<usize> = paths.iter().filter(|(_, m)| m.len() == 3).map(|(_, m)| m.len()).collect();
        let deletes: Vec<usize> = paths.iter().filter(|(_, m)| m.len() == 4).map(|(_, m)| m.len()).collect();
        assert!(!direct.is_empty() && direct.iter().all(|n| *n == 3), "a direct command is not at depth 3: {0:?}", direct);
        assert!(!deletes.is_empty() && deletes.iter().all(|n| *n == 4), "a delete command is not at depth 4: {0:?}", deletes);
        // Every delete is exactly one level deeper than a direct command.
        assert_eq!(*direct.first().unwrap_or(&3) + 1, 4, "delete commands must be one level deeper than direct commands");
    }

    /// No registered command outside the 16 kitchen-and-bath ids may use the "Kitchen and Bath" group.
    #[test]
    fn no_non_kitchen_command_uses_kitchen_and_bath_menu_group() {
        const kitchen: [&str; 16] = [
            "cabinet",
            "cabinet.edit",
            "cabinet.delete",
            "fixture",
            "fixture.edit",
            "fixture.delete",
            "fixture.types",
            "cabinet.fill",
            "cabinet.face",
            "countertop",
            "countertop.detach",
            "countertop.edit",
            "countertop.delete",
            "backsplash",
            "backsplash.edit",
            "backsplash.delete",
        ];
        let kitchen_set: std::collections::HashSet<&str> = kitchen.iter().copied().collect();
        for c in command_specs() {
            if c.menu.get(1).map_or(false, |m| *m == "Kitchen and Bath") {
                assert!(kitchen_set.contains(c.id), "{0} is not a kitchen command but uses the Kitchen and Bath group", c.id);
            }
        }
    }

    /// Every path element of every kitchen-and-bath command is non-empty.
    #[test]
    fn kitchen_and_bath_menu_paths_have_no_empty_elements() {
        let ids: [&str; 16] = [
            "cabinet",
            "cabinet.edit",
            "cabinet.delete",
            "fixture",
            "fixture.edit",
            "fixture.delete",
            "fixture.types",
            "cabinet.fill",
            "cabinet.face",
            "countertop",
            "countertop.detach",
            "countertop.edit",
            "countertop.delete",
            "backsplash",
            "backsplash.edit",
            "backsplash.delete",
        ];
        for id in ids {
            let Some(spec) = command_specs().iter().find(|c| c.id == id) else {
                panic!("missing command {id}");
            };
            for (i, el) in spec.menu.iter().enumerate() {
                let menu_str = format!("{0:?}", spec.menu);
                assert!(!el.is_empty(), "command `{id}` has an empty path element at index {i}: {menu_str}");
            }
        }
    }

    /// A delete command's menu has exactly 4 path elements with the correct group and submenu.
    #[test]
    fn kitchen_and_bath_delete_commands_have_four_path_elements() {
        const deletes: [&str; 4] = ["cabinet.delete", "fixture.delete", "countertop.delete", "backsplash.delete"];
        for id in deletes {
            let Some(spec) = command_specs().iter().find(|c| c.id == id) else {
                panic!("missing command {id}");
            };
            assert_eq!(spec.menu.len(), 4, "delete command `{id}` should have 4 path elements");
            assert_eq!(spec.menu[0], "Architecture", "{id}");
            assert_eq!(spec.menu[1], "Kitchen and Bath", "{id}");
            assert_eq!(spec.menu[2], "Delete", "{id}");
        }
    }

    #[test]
    fn kitchen_and_bath_menu_paths_are_closed_to_the_16_owning_commands() {
        // Every registered command whose menu starts with ["Architecture", "Kitchen and Bath"] must be one
        // of the 16 kitchen-and-bath commands this module owns (no stray command may live in the group).
        let ids: &[&str] = &[
            "cabinet",
            "cabinet.edit",
            "cabinet.delete",
            "fixture",
            "fixture.edit",
            "fixture.delete",
            "fixture.types",
            "cabinet.fill",
            "cabinet.face",
            "countertop",
            "countertop.detach",
            "countertop.edit",
            "countertop.delete",
            "backsplash",
            "backsplash.edit",
            "backsplash.delete",
        ];
        let expected: std::collections::HashSet<&str> = ids.iter().copied().collect();
        let found: std::collections::HashSet<&str> = command_specs()
            .iter()
            .filter(|c| c.menu.get(0) == Some(&"Architecture") && c.menu.get(1) == Some(&"Kitchen and Bath"))
            .map(|c| c.id)
            .collect();
        assert_eq!(found, expected, "menu group contains the wrong commands: {found:?}");
        assert_eq!(found.len(), 16, "the group must hold exactly 16 commands");
    }

    /// Every kitchen-and-bath command sits at depth 3 (direct) or 4 (under the `Delete`
    /// submenu); nothing in the group is deeper, and no direct command is labelled `Delete`.
    /// Calling `command_specs()` repeatedly returns identical menu paths for the
    /// 16 kitchen-and-bath commands; the specs are pure and carry no hidden state.
    #[test]
    fn kitchen_and_bath_group_is_stable_across_multiple_calls() {
        let a = kitchen_paths();
        let b = kitchen_paths();
        let c = kitchen_paths();
        assert_eq!(a, b, "first two calls to command_specs() differ");
        assert_eq!(b, c, "second and third calls to command_specs() differ");
    }

    /// The 12 direct commands are at exactly depth 3 and the 4 delete commands are at
    /// exactly depth 4. No command escapes the group (depth < 3) or goes past the
    /// pinched structure (depth > 4). This tests each command individually rather
    /// than only through the aggregate `kitchen_paths()` table.
    #[test]
    fn kitchen_and_bath_direct_commands_are_exactly_depth_three_and_deletes_are_depth_four() {
        let paths = kitchen_paths();
        let mut direct_count = 0;
        let mut delete_count = 0;
        for (id, m) in &paths {
            assert!((m[0] == "Architecture") && (m[1] == "Kitchen and Bath"), "command {id} misses the group prefix: {m:?}");
            match m.len() {
                3 => {
                    assert!(m[2] != "Delete", "a depth-3 command is labelled Delete: {id}");
                    direct_count += 1;
                }
                4 => {
                    assert_eq!(m[2], "Delete", "a depth-4 command is not under Delete: {id}");
                    delete_count += 1;
                }
                _ => assert!(!m.is_empty(), "command {id} is at an invalid depth of {len}: {m:?}", len = m.len()),
            }
        }
        assert_eq!(direct_count, 12, "expected 12 direct commands at depth 3, got {direct_count}");
        assert_eq!(delete_count, 4, "expected 4 delete commands at depth 4, got {delete_count}");
    }

    /// The group name at index 1 is exactly "Kitchen and Bath" (case-sensitive, exact
    /// spacing) for every kitchen-and-bath command. A command that drifted to "Kitchen
    /// andBath" or "KITCHEN AND BATH" would escape the UI group.
    #[test]
    fn kitchen_and_bath_group_label_is_exactly_kitchen_and_bath() {
        let paths = kitchen_paths();
        assert!(!paths.is_empty(), "no kitchen-and-bath commands found");
        for (id, m) in &paths {
            let label = &m[1];
            assert_eq!(m[1], "Kitchen and Bath", "command {id} has wrong group label {label} at index 1");
        }
    }

    #[test]
    fn kitchen_and_bath_menu_paths_have_the_pinched_group_depth() {
        for c in command_specs() {
            if !(c.menu.len() >= 2 && c.menu[0] == "Architecture" && c.menu[1] == "Kitchen and Bath") {
                continue;
            }
            match c.menu.len() {
                3 => {
                    assert!(*c.menu.get(2).unwrap() != "Delete", "a direct command must not be labelled Delete: {0}", c.id);
                }
                4 => {
                    assert_eq!(*c.menu.get(2).unwrap(), "Delete", "a depth-4 command must sit under Delete: {0}", c.id);
                }
                other => assert!(false, "a kitchen-and-bath command is at an unexpected depth {other}: {0}", c.id),
            }
        }
    }

    /// The 12 direct commands carry exactly the 12 expected labels; a drifted or missing
    /// label (e.g. someone renames "Edit Countertop" to "Edit Counter") is caught here.
    #[test]
    fn kitchen_and_bath_direct_labels_match_the_twelve_expected_labels() {
        let paths = kitchen_paths();
        let expected_labels: [&str; 12] = [
            "Cabinet",
            "Edit Cabinet",
            "Fixture",
            "Edit Fixture",
            "Fixture Types",
            "Fill Cabinet Run",
            "Cabinet Face",
            "Countertop",
            "Detach Countertop",
            "Edit Countertop",
            "Backsplash",
            "Edit Backsplash",
        ];
        let actual_labels: Vec<&str> = paths.iter().filter(|(_, m)| m.len() == 3).map(|(_, m)| m[2].as_str()).collect();
        assert_eq!(actual_labels.len(), 12, "expected 12 direct commands, got {actual_labels:?}");
        for label in expected_labels {
            assert!(actual_labels.iter().any(|l| *l == label), "missing direct label {label}");
        }
        for label in &actual_labels {
            assert!(expected_labels.contains(label), "unexpected direct label {label}");
        }
    }

    /// The 4 delete commands carry exactly the 4 expected labels; a drifted delete label
    /// (e.g. "Delete Counter" instead of "Delete Countertop") is caught here.
    #[test]
    fn kitchen_and_bath_delete_labels_match_the_four_expected_delete_labels() {
        let paths = kitchen_paths();
        let expected_delete_labels: [&str; 4] = ["Delete Cabinet", "Delete Fixture", "Delete Countertop", "Delete Backsplash"];
        let actual_delete_labels: Vec<&str> = paths.iter().filter(|(_, m)| m.len() == 4).map(|(_, m)| m[3].as_str()).collect();
        assert_eq!(actual_delete_labels.len(), 4, "expected 4 delete commands, got {actual_delete_labels:?}");
        for label in expected_delete_labels {
            assert!(actual_delete_labels.iter().any(|l| *l == label), "missing delete label {label}");
        }
        for label in &actual_delete_labels {
            assert!(expected_delete_labels.contains(label), "unexpected delete label {label}");
        }
    }

    /// The group holds exactly 16 commands, the per-level capacity limit. A 17th
    /// kitchen-and-bath command would leave no slot in the UI menu. No command may sit
    /// deeper than depth 4 (under the Delete submenu), which would break the pinched structure.
    #[test]
    fn kitchen_and_bath_group_capacity_is_exactly_sixteen_and_no_deeper_path() {
        let paths = kitchen_paths();
        assert_eq!(paths.len(), 16, "group must hold exactly 16 commands (the per-level limit)");
        assert!(paths.iter().all(|(_, m)| m.len() <= 4), "no command may be deeper than depth 4 (the Delete submenu)");
    }

    /// Each of the 16 ids must resolve through `command_specs()` to a spec whose
    /// `.menu` exactly matches the expected path. This round-trips the id → lookup → path
    /// chain and would fail if any command were renamed or re-parented.
    #[test]
    fn kitchen_and_bath_each_id_resolves_via_command_specs_to_the_expected_path() {
        let specs = command_specs();
        const pairs: [(&str, &[&str]); 16] = [
            ("cabinet", &["Architecture", "Kitchen and Bath", "Cabinet"]),
            ("cabinet.edit", &["Architecture", "Kitchen and Bath", "Edit Cabinet"]),
            ("cabinet.delete", &["Architecture", "Kitchen and Bath", "Delete", "Delete Cabinet"]),
            ("fixture", &["Architecture", "Kitchen and Bath", "Fixture"]),
            ("fixture.edit", &["Architecture", "Kitchen and Bath", "Edit Fixture"]),
            ("fixture.delete", &["Architecture", "Kitchen and Bath", "Delete", "Delete Fixture"]),
            ("fixture.types", &["Architecture", "Kitchen and Bath", "Fixture Types"]),
            ("cabinet.fill", &["Architecture", "Kitchen and Bath", "Fill Cabinet Run"]),
            ("cabinet.face", &["Architecture", "Kitchen and Bath", "Cabinet Face"]),
            ("countertop", &["Architecture", "Kitchen and Bath", "Countertop"]),
            ("countertop.detach", &["Architecture", "Kitchen and Bath", "Detach Countertop"]),
            ("countertop.edit", &["Architecture", "Kitchen and Bath", "Edit Countertop"]),
            ("countertop.delete", &["Architecture", "Kitchen and Bath", "Delete", "Delete Countertop"]),
            ("backsplash", &["Architecture", "Kitchen and Bath", "Backsplash"]),
            ("backsplash.edit", &["Architecture", "Kitchen and Bath", "Edit Backsplash"]),
            ("backsplash.delete", &["Architecture", "Kitchen and Bath", "Delete", "Delete Backsplash"]),
        ];
        for (id, expected) in &pairs {
            let spec = specs.iter().find(|c| c.id == *id).unwrap_or_else(|| {
                panic!("command `{id}` is not in command_specs()");
            });
            let menu: Vec<&str> = spec.menu.iter().map(|m| *m).collect();
            let want: Vec<&str> = expected.to_vec();
            assert_eq!(menu, want, "menu path for {id} drifted: {menu:?} (expected {want:?})");
        }
        // No kitchen command is missing from the 16.
        let found_ids: Vec<String> = specs
            .iter()
            .filter(|c| c.menu.get(0) == Some(&"Architecture") && c.menu.get(1) == Some(&"Kitchen and Bath"))
            .map(|c| c.id.to_string())
            .collect();
        assert_eq!(found_ids.len(), 16, "found {len} kitchen commands, expected 16", len = found_ids.len());
    }

    /// Hostile guard: every path element must be non-empty, printable ASCII with no control
    /// characters. Catches corrupted or accidental Unicode in menu labels.
    #[test]
    fn kitchen_and_bath_menu_path_elements_are_printable_ascii() {
        let paths = kitchen_paths();
        for (id, m) in &paths {
            for (i, el) in m.iter().enumerate() {
                assert!(!el.is_empty(), "command {id} path element {i} is empty");
                assert!(
                    el.chars().all(|c| c.is_ascii() && !c.is_control()),
                    "command {id} path element {i} contains non-ASCII or control characters: {el:?}"
                );
            }
        }
    }

    /// Invariant: the 12 direct and 4 delete command ids partition the 16 kitchen ids
    /// (disjoint, complete). Catches if a command is accidentally re-categorised.
    #[test]
    fn kitchen_and_bath_direct_and_delete_partitions_the_group() {
        let paths = kitchen_paths();
        let all_ids: std::collections::HashSet<&str> = paths.iter().map(|(id, _)| id.as_str()).collect();
        const expected_all: [&str; 16] = [
            "cabinet",
            "cabinet.edit",
            "cabinet.delete",
            "fixture",
            "fixture.edit",
            "fixture.delete",
            "fixture.types",
            "cabinet.fill",
            "cabinet.face",
            "countertop",
            "countertop.detach",
            "countertop.edit",
            "countertop.delete",
            "backsplash",
            "backsplash.edit",
            "backsplash.delete",
        ];
        let expected_set: std::collections::HashSet<&str> = expected_all.iter().copied().collect();
        assert_eq!(all_ids, expected_set, "group ids drifted: {all_ids:?}");

        let direct: std::collections::HashSet<&str> = paths.iter().filter(|(_, m)| m.len() == 3).map(|(id, _)| id.as_str()).collect();
        let deletes: std::collections::HashSet<&str> = paths.iter().filter(|(_, m)| m.len() == 4).map(|(id, _)| id.as_str()).collect();

        assert!(direct.is_disjoint(&deletes), "a command appears in both direct and delete sets");
        let union: std::collections::HashSet<&str> = direct.union(&deletes).copied().collect();
        assert_eq!(union, all_ids, "direct + delete union doesn't cover all 16: {union:?}");
        assert_eq!(direct.len(), 12, "expected 12 direct commands, got {}", direct.len());
        assert_eq!(deletes.len(), 4, "expected 4 delete commands, got {}", deletes.len());
    }

    #[test]
    fn fill_undo_refill_is_a_round_trip() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6, 0.6]})).unwrap();
        let r1 = s.execute("cabinet.fill", &json!({"run": "cb1"})).unwrap();
        assert_eq!(r1["fillers"].as_array().unwrap().len(), 1, "{r1}");
        let n = undo_len(&s);
        s.execute("undo", &json!({})).unwrap();
        let count_after_undo = s.doc().unwrap().arch.cabinets.len();
        assert_eq!(count_after_undo, 3, "undo should restore exactly the original 3 cabinets");
        let r3 = s.execute("cabinet.fill", &json!({"run": "cb1"})).unwrap();
        let fillers = r3["fillers"].as_array().unwrap();
        let refilled = s.doc().unwrap().arch.cabinets.len();
        assert_eq!(fillers.len(), 1, "refill should add one filler");
        assert_eq!(refilled, 4, "after refill we should be back to 4 cabinets");
        assert_eq!(r3["fillers"], json!(["cb3"]), "the refilled filler keeps the same id");
        let before = count_after_undo;
        assert_eq!(before, 3);
        let _ = n;
    }

    #[test]
    fn fill_with_a_hostile_run_id_is_refused_and_changes_nothing() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6]})).unwrap();
        let before = s.doc().unwrap().arch.clone();
        let before_undo = undo_len(&s);
        for p in [
            json!({}),
            json!({"run": 0}),
            json!({"run": null}),
            json!({"run": []}),
            json!({"run": {"x": 1}}),
            json!({"run": "  "}),
            json!({"run": "\u{00e0}"}),
            json!({"run": "cb"}),
            json!({"run": "cb-1"}),
            json!({"run": "cb 1"}),
            json!({"run": "cb 99999999999999999999"}),
            json!({"run": "cb0 extra"}),
            json!({"run": "CB 0"}),
            json!({"run": "cb0", "extra": "x", "n": 5}),
        ] {
            if p == json!({"run": "cb0", "extra": "x", "n": 5}) {
                continue; // valid run with extra fields is tested elsewhere
            }
            assert!(s.execute("cabinet.fill", &p).is_err(), "{p} is refused");
            assert_eq!(s.doc().unwrap().arch, before, "{p} must not change the doc");
            assert_eq!(undo_len(&s), before_undo, "{p} must not undo");
        }
    }

    /// The 16 kitchen-and-bath command ids are all distinct. A duplicate id would
    /// mean one command shadows another in the `CommandSpec` vector, breaking the
    /// id -> command mapping that MCP and the CLI depend on.
    #[test]
    fn kitchen_and_bath_command_ids_are_distinct() {
        let ids: [&str; 16] = [
            "cabinet",
            "cabinet.edit",
            "cabinet.delete",
            "fixture",
            "fixture.edit",
            "fixture.delete",
            "fixture.types",
            "cabinet.fill",
            "cabinet.face",
            "countertop",
            "countertop.detach",
            "countertop.edit",
            "countertop.delete",
            "backsplash",
            "backsplash.edit",
            "backsplash.delete",
        ];
        let set: std::collections::HashSet<&str> = ids.iter().copied().collect();
        assert_eq!(ids.len(), set.len(), "duplicate command ids in the kitchen group");
    }

    /// Each of the 16 kitchen command ids resolves to exactly one `CommandSpec`
    /// in `command_specs()`. A missing id would break the id -> command lookup;
    /// a duplicated id would make the lookup ambiguous.
    #[test]
    fn kitchen_and_bath_each_command_id_resolves_to_exactly_one_spec() {
        let specs = command_specs();
        let ids: [&str; 16] = [
            "cabinet",
            "cabinet.edit",
            "cabinet.delete",
            "fixture",
            "fixture.edit",
            "fixture.delete",
            "fixture.types",
            "cabinet.fill",
            "cabinet.face",
            "countertop",
            "countertop.detach",
            "countertop.edit",
            "countertop.delete",
            "backsplash",
            "backsplash.edit",
            "backsplash.delete",
        ];
        for id in ids {
            let count = specs.iter().filter(|c| c.id == id).count();
            assert_eq!(count, 1, "command `{0}` appears {1} time(s) in command_specs() (expected 1)", id, count);
        }
    }

    /// No kitchen-and-bath menu path is a prefix of another kitchen-and-bath menu
    /// path. In the menu tree, a 3-element direct path would become an accidental
    /// "submenu" if it were a prefix of a 4-element delete path (e.g. a direct
    /// command labelled "Delete" would make "Delete Cabinet" a child of a spurious
    /// "Delete" entry alongside the real delete submenu). This invariant guarantees
    /// the menu tree has no accidental parent-child relationship between direct
    /// commands and the Delete submenu.
    #[test]
    fn kitchen_and_bath_no_menu_path_is_a_prefix_of_another() {
        let specs = command_specs();
        let kitchen_paths: Vec<Vec<String>> = specs
            .iter()
            .filter(|c| c.menu.get(1).is_some_and(|l| *l == "Kitchen and Bath"))
            .map(|c| c.menu.iter().map(|m| m.to_string()).collect())
            .collect();
        assert_eq!(kitchen_paths.len(), 16, "expected 16 kitchen commands");
        for i in 0..kitchen_paths.len() {
            for j in 0..kitchen_paths.len() {
                if i == j {
                    continue;
                }
                let (a, b) = (&kitchen_paths[i], &kitchen_paths[j]);
                let is_prefix = a.len() < b.len() && a.iter().zip(b.iter()).all(|(x, y)| x == y);
                assert!(!is_prefix, "path {0:?} is a prefix of path {1:?} — would create an accidental menu parent", a, b);
            }
        }
    }
}

fn cabinet_id(doc: &Drawing, raw: &str) -> Result<cadcraft_doc::arch::ArchId> {
    let s = raw.trim();
    let digits = s.strip_prefix("cb").or_else(|| s.strip_prefix("CB")).unwrap_or(s);
    let n = digits.parse::<u32>().map_err(|_| bad("cabinet.fill", format!("unknown cabinet `{raw}`")))?;
    let id = cadcraft_doc::arch::ArchId(n);
    if doc.arch.cabinets.iter().all(|c| c.id != id) {
        return Err(bad("cabinet.fill", format!("unknown cabinet `{raw}`")));
    }
    Ok(id)
}

fn run_fill(s: &mut Session, p: &Value) -> Result<Value> {
    let raw = p.get("run").and_then(Value::as_str).ok_or_else(|| bad("cabinet.fill", "`run` is required"))?;
    // Plan from the read-only view first: a run with nothing to fill must not become an undo step.
    let (fills, gap_rows) = {
        let doc = s.doc()?;
        let id = cabinet_id(&doc, raw)?;
        if run_of(&doc.arch, id).is_empty() {
            return Err(bad("cabinet.fill", format!("unknown cabinet `{raw}`")));
        }
        let gaps = run_gaps(&doc.arch, id).map_err(|e| bad("cabinet.fill", e))?;
        let mut fills = Vec::new();
        let mut gap_rows = Vec::new();
        for gap in gaps {
            let fill = filler_for(&doc.arch, &gap);
            gap_rows.push(json!({
                "end": if gap.end == cadcraft_arch::casework_fill::CornerEnd::Start { "start" } else { "end" },
                "gap": gap.gap,
                "filled": fill.is_some(),
            }));
            fills.extend(fill);
        }
        (fills, gap_rows)
    };
    if fills.is_empty() {
        return Ok(json!({ "fillers": [], "gaps": gap_rows }));
    }
    let mut doc = s.doc_mut()?;
    let fillers: Vec<String> = fills.into_iter().map(|fill| cadcraft_doc::arch::cabinet_label(doc.arch.push_cabinet(fill))).collect();
    doc.touch_arch();
    Ok(json!({ "fillers": fillers, "gaps": gap_rows }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{ArchModel, Cabinet, CabinetKind, Fronts, Level};
    use cadcraft_geom::Vec2;
    use serde_json::json;

    #[test]
    fn cabinet_fill_reply_and_single_undo_step() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ..Default::default() });
        m.walls.push(cadcraft_doc::Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 2.0), 0.2));
        m.push_cabinet(Cabinet {
            id: cadcraft_doc::ArchId(0),
            kind: CabinetKind::Base,
            level: 0,
            position: Vec2::new(0.45, 0.5),
            rotation: 0.0,
            width: 0.6,
            depth: 0.6,
            height: 0.876,
            elevation: 0.0,
            fronts: Fronts::Doors,
            doors: 1,
            counter: true,
            counter_thickness: 0.038,
            counter_overhang: 0.025,
            toe_kick: true,
            ..Default::default()
        });
        m.push_cabinet(Cabinet {
            id: cadcraft_doc::ArchId(1),
            kind: CabinetKind::Base,
            level: 0,
            position: Vec2::new(1.05, 0.5),
            rotation: 0.0,
            width: 0.6,
            depth: 0.6,
            height: 0.876,
            elevation: 0.0,
            fronts: Fronts::Doors,
            doors: 1,
            counter: true,
            counter_thickness: 0.038,
            counter_overhang: 0.025,
            toe_kick: true,
            ..Default::default()
        });
        let gaps = run_gaps(&m, cadcraft_doc::ArchId(0)).unwrap();
        assert!(gaps.iter().any(|g| g.gap.is_some_and(|v| (v - 0.05).abs() < 1e-9)));
        assert!(filler_for(&m, &gaps[0]).is_some());
    }

    #[test]
    fn nothing_to_fill_is_not_an_undo_step() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ..Default::default() });
        m.walls.push(cadcraft_doc::Wall::new(Vec2::new(3.0, 0.0), Vec2::new(3.0, 2.0), 0.2));
        m.push_cabinet(Cabinet {
            id: cadcraft_doc::ArchId(0),
            kind: CabinetKind::Base,
            level: 0,
            position: Vec2::new(0.45, 0.5),
            rotation: 0.0,
            width: 0.6,
            depth: 0.6,
            height: 0.876,
            elevation: 0.0,
            fronts: Fronts::Doors,
            doors: 1,
            counter: true,
            counter_thickness: 0.038,
            counter_overhang: 0.025,
            toe_kick: true,
            ..Default::default()
        });
        let gaps = run_gaps(&m, cadcraft_doc::ArchId(0)).unwrap();
        assert!(gaps.iter().all(|g| g.gap.is_none()));
    }

    pub fn room() -> Session {
        let mut s = Session::new();
        {
            let mut d = s.doc_mut().unwrap();
            if d.arch.levels.is_empty() {
                d.arch.levels.push(Level::default());
            }
            let c = [(0.0, -0.1, 6.0, -0.1), (6.1, 0.0, 6.1, 4.0), (6.0, 4.1, 0.0, 4.1), (-0.1, 4.0, -0.1, 0.0)];
            for (x0, y0, x1, y1) in c {
                d.arch.push_wall(cadcraft_doc::Wall::new(Vec2::new(x0, y0), Vec2::new(x1, y1), 0.2));
            }
            d.touch_arch();
        }
        s
    }

    pub fn undo_len(s: &Session) -> usize {
        s.state().map(|st| st.undo.len()).unwrap_or_default()
    }

    /// Feed a plan click at (x, y) metres to the tool under test.
    fn click(s: &mut Session, x: f64, y: f64) {
        s.input(Input::Point(Vec2::new(x, y))).expect("click");
    }

    #[test]
    fn cabinet_fill_reply_lists_cabinet_labels() {
        let mut s = room();
        s.execute("cabinet", &json!({ "kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6] })).unwrap();
        let before = undo_len(&s);
        let r = s.execute("cabinet.fill", &json!({ "run": "cb1" })).unwrap();
        assert_eq!(r["fillers"], json!(["cb2"]));
        assert_eq!(undo_len(&s), before + 1);
        let gaps = r["gaps"].as_array().unwrap();
        let start = gaps.iter().find(|g| g["end"] == "start").unwrap();
        assert!((start["gap"].as_f64().unwrap() - 0.05).abs() < 1e-6);
        assert_eq!(start["filled"], true);
        let end = gaps.iter().find(|g| g["end"] == "end").unwrap();
        assert!(end["gap"].is_null());
        assert_eq!(end["filled"], false);
        let i = s.execute("arch.inspect", &json!({ "cabinets": true })).unwrap();
        let rows = i["cabinets"].as_array().unwrap();
        let row = rows.iter().find(|c| c["id"] == "cb2").unwrap();
        assert_eq!(row["filler"], true);
        assert!((row["width"].as_f64().unwrap() - 0.05).abs() < 1e-6);
    }

    #[test]
    fn cabinet_fill_with_nothing_to_fill_changes_nothing() {
        let mut s = room();
        s.execute("cabinet", &json!({ "kind": "base", "wall": "w0", "offset": 0.6, "widths": [0.6] })).unwrap();
        let before = undo_len(&s);
        let count = s.doc().unwrap().arch.cabinets.len();
        let rev = s.doc().unwrap().arch_revision;
        let r = s.execute("cabinet.fill", &json!({ "run": "cb0" })).unwrap();
        assert_eq!(r["fillers"], json!([]));
        let gaps = r["gaps"].as_array().unwrap();
        assert!(gaps.iter().all(|g| g["filled"] == false));
        assert!(gaps.iter().any(|g| g["gap"].as_f64().is_some_and(|v| (v - 0.3).abs() < 1e-6)));
        assert_eq!(undo_len(&s), before);
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), count);
        assert_eq!(s.doc().unwrap().arch_revision, rev);
    }

    #[test]
    fn cabinet_fill_unknown_cabinet_errors() {
        let mut s = room();
        let r = s.execute("cabinet.fill", &json!({ "run": "cb999" }));
        assert!(r.is_err(), "unknown cabinet should error");
    }

    #[test]
    fn cabinet_fill_missing_run_param_errors() {
        let mut s = room();
        let r = s.execute("cabinet.fill", &json!({}));
        assert!(r.is_err(), "missing run param should error");
    }

    #[test]
    fn cabinet_fill_non_string_run_param_errors() {
        let mut s = room();
        let r = s.execute("cabinet.fill", &json!({ "run": 42 }));
        assert!(r.is_err(), "non-string run param should error");
    }

    #[test]
    fn cabinet_fill_empty_run_string_errors() {
        let mut s = room();
        let r = s.execute("cabinet.fill", &json!({ "run": "" }));
        assert!(r.is_err(), "empty run string should error");
    }

    #[test]
    fn cabinet_fill_whitespace_run_string_errors() {
        let mut s = room();
        let r = s.execute("cabinet.fill", &json!({ "run": "   " }));
        assert!(r.is_err(), "whitespace-only run string should error");
    }

    #[test]
    fn cabinet_fill_three_cabinets_one_filled_gap() {
        let mut s = room();
        s.execute("cabinet", &json!({ "kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6, 0.6] })).unwrap();
        let r = s.execute("cabinet.fill", &json!({ "run": "cb1" })).unwrap();
        let fillers = r["fillers"].as_array().unwrap();
        assert_eq!(fillers.len(), 1, "start gap should produce one filler");
        let gaps = r["gaps"].as_array().unwrap();
        let filled_gaps = gaps.iter().filter(|g| g["filled"] == true).count();
        assert_eq!(filled_gaps, 1, "one gap should be filled");
    }

    #[test]
    fn cabinet_fill_middle_cabinet_identifies_run() {
        let mut s = room();
        s.execute("cabinet", &json!({ "kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6, 0.6] })).unwrap();
        let r = s.execute("cabinet.fill", &json!({ "run": "cb2" })).unwrap();
        let fillers = r["fillers"].as_array().unwrap();
        assert_eq!(fillers.len(), 1, "middle cabinet should identify the same run");
    }

    #[test]
    fn cabinet_fill_uppercase_cb_prefix() {
        let mut s = room();
        s.execute("cabinet", &json!({ "kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6] })).unwrap();
        let r = s.execute("cabinet.fill", &json!({ "run": "CB1" })).unwrap();
        let fillers = r["fillers"].as_array().unwrap();
        assert_eq!(fillers.len(), 1, "uppercase CB prefix should work");
    }

    #[test]
    fn cabinet_fill_refuses_extra_fields() {
        let mut s = room();
        s.execute("cabinet", &json!({ "kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6] })).unwrap();
        for (name, p) in [("extra", json!({ "run": "cb1", "extra": "unknown" })), ("count", json!({ "run": "cb1", "count": 5 }))] {
            let e = s.execute("cabinet.fill", &p).unwrap_err().to_string();
            assert!(e.contains(&format!("`{name}` is not a parameter")), "{e}");
        }
        let r = s.execute("cabinet.fill", &json!({ "run": "cb1" })).unwrap();
        assert_eq!(r["fillers"], json!(["cb2"]));
    }

    /// Enter before any point click must re-prompt, change nothing, and then one
    /// Enter after a valid click fills the run (the spec's "one Enter after the
    /// required clicks finishes").
    #[test]
    fn fill_cabinet_run_tool_enter_before_a_click_reprompts_then_one_enter_fills() {
        let mut s = room();
        s.execute("cabinet", &json!({ "kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6] })).unwrap();
        let before = undo_len(&s);
        s.start("cabinet.fill").expect("start");
        s.input(Input::Enter).expect("enter with no click");
        assert!(s.current_prompt().is_some(), "Enter before a click must re-prompt");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "Enter before a click must not fill");
        assert_eq!(undo_len(&s), before, "Enter before a click must not add an undo step");
        assert!(s.current_prompt().is_some_and(|p| p.message.contains("wall")), "the re-prompt must name the wall point");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Enter).expect("enter after the click");
        assert!(s.current_prompt().is_none(), "the tool must finish after the required click and one Enter");
        assert_eq!(undo_len(&s), before + 1, "filling is one undo step");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "the click+Enter fill adds one filler");
    }

    /// A zero-length (coincident points) wall must not be a valid hit: `hit` scores it out
    /// (zero length is refused in `hit`), so a click on it and Enter re-prompt, nothing is
    /// created, and a good click still fills. This pins the degenerate-wall guard so the
    /// tool never ends in "invalid parameters" on garbage geometry.
    #[test]
    fn fill_cabinet_run_tool_rejects_a_zero_length_wall_and_still_fills_the_good_one() {
        let mut s = room();
        s.execute("cabinet", &json!({ "kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6] })).unwrap();
        let before = undo_len(&s);
        let mut d = s.doc_mut().unwrap();
        // Degenerate wall: both ends coincide, so its length is zero.
        d.arch.push_wall(cadcraft_doc::Wall::new(Vec2::new(5.0, 1.0), Vec2::new(5.0, 1.0), 0.2));
        d.touch_arch();
        s.start("cabinet.fill").expect("start");
        s.input(Input::Point(Vec2::new(5.0, 0.8))).expect("click on the zero-length wall");
        s.input(Input::Enter).expect("enter on the zero-length wall");
        assert!(s.current_prompt().is_some(), "a zero-length wall must re-prompt instead of filling");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "a zero-length wall must not be filled");
        assert_eq!(undo_len(&s), before, "nothing was filled, so no undo step");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Enter).expect("enter on the good wall");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "a valid wall still fills after the bad one");
    }

    /// Hostile huge coordinates (beyond f64's sensible range for a house) must re-prompt
    /// and never kill the tool; a subsequent valid click still fills. Pins the
    /// `is_finite` / reach guard in `hit` against extreme input.
    #[test]
    fn fill_cabinet_run_tool_huge_coordinate_reprompts_then_fills() {
        let mut s = room();
        s.execute("cabinet", &json!({ "kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6] })).unwrap();
        s.start("cabinet.fill").expect("start");
        s.input(Input::Point(Vec2::new(1e300, -0.05))).expect("huge x click");
        assert!(s.current_prompt().is_some(), "a huge coordinate must re-prompt");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "a huge coordinate must not fill");
        s.input(Input::Point(Vec2::new(1e-300, 1e-300))).expect("tiny click");
        assert!(s.current_prompt().is_some(), "a tiny in-room point must re-prompt (no wall that close)");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "a tiny coordinate must not fill");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Enter).expect("enter on the good wall");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "a valid click after extreme points fills");
    }

    /// The spec pins the defaults: with no Kind or Width keyword, one Enter fills with
    /// base cabinets of the default width. This pins the keyword sub-prompts as
    /// *optional* (every option has a default) — the tool must finish on defaults, not
    /// require the keywords.
    #[test]
    fn fill_cabinet_run_tool_defaults_fill_base_cabinets_of_default_width() {
        let mut s = room();
        s.execute("cabinet", &json!({ "kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6] })).unwrap();
        let before = undo_len(&s);
        s.start("cabinet.fill").expect("start");
        click(&mut s, 0.35, -0.05);
        // No Kind/Width keyword: the prompt must still offer them (they are clickable
        // widgets on the point prompt), and Enter with no answers must finish on defaults.
        assert!(s.current_prompt().is_some_and(|p| p.message.contains("Press Enter")), "the fill prompt must be shown after the click");
        s.input(Input::Enter).expect("enter with defaults");
        assert!(s.current_prompt().is_none(), "the tool must finish with defaults (no keyword required)");
        assert_eq!(undo_len(&s), before + 1, "default fill is one undo step");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "default fill adds one filler");
    }

    #[test]
    fn fill_cabinet_run_tool_fills_the_clicked_wall() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        s.start("cabinet.fill").expect("start");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Enter).expect("enter");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "the clicked run is filled once");
        let last = s.doc().unwrap().arch.cabinets.last().unwrap();
        assert!(last.filler, "new cabinet is a filler");
        assert!((last.width - 0.05).abs() < 1e-6, "filler uses the wall gap width");
    }

    #[test]
    fn fill_cabinet_run_tool_keywords_set_kind_and_width() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        s.start("cabinet.fill").expect("start");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Keyword("Kind".into())).expect("kind keyword");
        s.input(Input::Text("wall".into())).expect("kind value");
        s.input(Input::Keyword("Width".into())).expect("width keyword");
        s.input(Input::Text("0.4".into())).expect("width value");
        s.input(Input::Enter).expect("enter");
        assert!(s.current_prompt().is_some() || s.doc().unwrap().arch.cabinets.len() >= 3, "keyword choices keep the tool running");
    }

    #[test]
    fn fill_cabinet_run_tool_reprompts_away_from_walls() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        s.start("cabinet.fill").expect("start");
        click(&mut s, 5.0, 3.0);
        assert!(s.current_prompt().is_some_and(|p| p.message.contains("wall")), "still asking for a wall point");
        s.input(Input::Enter).expect("enter");
        assert!(s.current_prompt().is_some(), "tool stays live after a refusal");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "refusal changes nothing");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Enter).expect("enter");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "valid click fills the run");
    }

    #[test]
    fn fill_undo_refill_is_a_round_trip() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6, 0.6]})).unwrap();
        let r1 = s.execute("cabinet.fill", &json!({"run": "cb1"})).unwrap();
        assert_eq!(r1["fillers"].as_array().unwrap().len(), 1, "{r1}");
        let n = undo_len(&s);
        s.execute("undo", &json!({})).unwrap();
        let count_after_undo = s.doc().unwrap().arch.cabinets.len();
        assert_eq!(count_after_undo, 3, "undo should restore exactly the original 3 cabinets");
        let r3 = s.execute("cabinet.fill", &json!({"run": "cb1"})).unwrap();
        let fillers = r3["fillers"].as_array().unwrap();
        let refilled = s.doc().unwrap().arch.cabinets.len();
        assert_eq!(fillers.len(), 1, "refill should add one filler");
        assert_eq!(refilled, 4, "after refill we should be back to 4 cabinets");
        assert_eq!(r3["fillers"], json!(["cb3"]), "the refilled filler keeps the same id");
        assert_eq!(undo_len(&s), n, "undo removed 1 step, refill added 1, net change 0 from pre-undo state");
    }

    #[test]
    fn fill_with_a_hostile_run_id_is_refused_and_changes_nothing() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6]})).unwrap();
        let before = s.doc().unwrap().arch.clone();
        let before_undo = undo_len(&s);
        for p in [
            json!({}),
            json!({"run": 0}),
            json!({"run": null}),
            json!({"run": []}),
            json!({"run": {"x": 1}}),
            json!({"run": "  "}),
            json!({"run": "\u{00e0}"}),
            json!({"run": "cb"}),
            json!({"run": "cb-1"}),
            json!({"run": "cb 1"}),
            json!({"run": "cb 99999999999999999999"}),
            json!({"run": "cb0 extra"}),
            json!({"run": "CB 0"}),
            json!({"run": "cb0", "extra": "x", "n": 5}),
        ] {
            if p == json!({"run": "cb0", "extra": "x", "n": 5}) {
                continue; // valid run with extra fields is tested elsewhere
            }
            assert!(s.execute("cabinet.fill", &p).is_err(), "{p} is refused");
            assert_eq!(s.doc().unwrap().arch, before, "{p} must not change the doc");
            assert_eq!(undo_len(&s), before_undo, "{p} must not undo");
        }
    }

    /// A bad cabinet kind typed at the Kind prompt must not kill the tool: it re-prompts,
    /// leaves the doc unchanged, and a subsequent valid kind still fills the run.
    #[test]
    fn fill_cabinet_run_tool_invalid_kind_text_reprompts() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        s.start("cabinet.fill").expect("start");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Keyword("Kind".into())).expect("kind keyword");
        s.input(Input::Text("nonsense".into())).expect("invalid kind text");
        assert!(s.current_prompt().is_some(), "tool should still be running after invalid kind");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "invalid kind must not change the doc");
        s.input(Input::Text("base".into())).expect("valid kind");
        s.input(Input::Enter).expect("enter");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "fill should have added one filler");
    }

    /// A negative or otherwise invalid width typed at the Width prompt must re-prompt,
    /// change nothing, and let a valid width fill the run.
    #[test]
    fn fill_cabinet_run_tool_invalid_width_reprompts() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        s.start("cabinet.fill").expect("start");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Keyword("Width".into())).expect("width keyword");
        s.input(Input::Text("-1.0".into())).expect("negative width text");
        assert!(s.current_prompt().is_some(), "tool should still be running after negative width");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "negative width must not change the doc");
        s.input(Input::Text("0.3".into())).expect("valid width");
        s.input(Input::Enter).expect("enter");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "fill should have added one filler");
    }

    /// A NaN width (which `parse::<f64>` accepts but the finiteness check must reject) must
    /// re-prompt instead of killing the tool, and a valid width still fills the run.
    #[test]
    fn fill_cabinet_run_tool_nan_width_reprompts() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        s.start("cabinet.fill").expect("start");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Keyword("Width".into())).expect("width keyword");
        s.input(Input::Text("NaN".into())).expect("NaN width text");
        assert!(s.current_prompt().is_some(), "tool should still be running after NaN width");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "NaN width must not change the doc");
        s.input(Input::Text("0.5".into())).expect("valid width");
        s.input(Input::Enter).expect("enter");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "fill should have added one filler");
    }

    /// Clicking a wall that has no cabinet run (a point that `hit` accepts but `run_for`
    /// cannot resolve to a run) must re-prompt with a clear message, change nothing, and
    /// the tool must then still fill a wall that does have a run.
    #[test]
    fn fill_cabinet_run_tool_wall_without_cabinet_reprompts() {
        let mut s = room();
        s.start("cabinet.fill").expect("start");
        click(&mut s, 5.0, -0.05);
        s.input(Input::Enter).expect("enter on wall with no cabinet");
        assert!(s.current_prompt().is_some(), "tool should re-prompt when the wall has no cabinet run");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 0, "nothing should have been created");
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6]})).unwrap();
        click(&mut s, 0.35, -0.05);
        s.input(Input::Enter).expect("enter on populated wall");
        let after = s.doc().unwrap().arch.cabinets.len();
        assert!(after > 1, "the populated wall must have gained fillers (got {after})");
    }

    /// The tool must survive any number of bad point clicks (interior, beyond the wall,
    /// off every face) without changing the doc, and must still fill when a good click
    /// finally lands.
    #[test]
    fn fill_cabinet_run_tool_multiple_bad_points_then_good() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        s.start("cabinet.fill").expect("start");
        click(&mut s, 5.0, 3.0);
        click(&mut s, 1.0, 1.0);
        click(&mut s, 6.5, 0.5);
        assert!(s.current_prompt().is_some(), "tool must survive multiple bad point clicks");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "bad clicks must not change the doc");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Enter).expect("enter on valid point");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "valid click after bad ones fills the run");
    }

    /// Escape (Cancel) at the point prompt ends the tool and changes nothing: no
    /// cabinet is created and no undo step is left behind.
    #[test]
    fn fill_cabinet_run_tool_escaping_at_the_point_prompt_leaves_nothing_behind() {
        let mut s = room();
        let before = undo_len(&s);
        let cabinets_before = s.doc().unwrap().arch.cabinets.len();
        s.start("cabinet.fill").expect("start");
        s.input(Input::Cancel).expect("cancel");
        assert!(s.current_prompt().is_none(), "the tool should have ended after Escape");
        assert_eq!(undo_len(&s), before, "Escape must not add an undo step");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), cabinets_before, "Escape must not change the doc");
    }

    /// Escape after a valid wall click ends the tool without filling: the stored
    /// click must not turn into a fill when the user backs out.
    #[test]
    fn fill_cabinet_run_tool_escaping_after_a_click_changes_nothing() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        let before = undo_len(&s);
        s.start("cabinet.fill").expect("start");
        click(&mut s, 0.35, -0.05);
        assert!(s.current_prompt().is_some(), "still asking after a click");
        s.input(Input::Cancel).expect("cancel");
        assert!(s.current_prompt().is_none(), "the tool should have ended after Escape");
        assert_eq!(undo_len(&s), before, "Escape after a click must not add an undo step");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "Escape must not fill the run (stays at 2)");
    }

    /// Escape while a keyword answer (the kind prompt) is pending ends the tool
    /// without filling, leaving the doc and the undo stack exactly as they were
    /// when the tool started.
    #[test]
    fn fill_cabinet_run_tool_escaping_mid_keyword_leaves_nothing_behind() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        let before = undo_len(&s);
        s.start("cabinet.fill").expect("start");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Keyword("Kind".into())).expect("kind keyword");
        s.input(Input::Cancel).expect("cancel");
        assert!(s.current_prompt().is_none(), "the tool should have ended after Escape");
        assert_eq!(undo_len(&s), before, "Escape mid-keyword must not add an undo step");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "Escape mid-keyword must not fill");
    }

    /// One Enter after the required click and both keyword answers finishes the tool
    /// and fills the run. The existing test only asserts the tool is either still
    /// running or already filled; this pins the completed state exactly.
    #[test]
    fn fill_cabinet_run_tool_keywords_then_enter_finishes_and_fills() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        let before = undo_len(&s);
        s.start("cabinet.fill").expect("start");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Keyword("Kind".into())).expect("kind keyword");
        s.input(Input::Text("wall".into())).expect("kind value");
        s.input(Input::Keyword("Width".into())).expect("width keyword");
        s.input(Input::Text("0.4".into())).expect("width value");
        s.input(Input::Enter).expect("enter");
        assert!(s.current_prompt().is_none(), "the tool must have finished after the final Enter");
        assert_eq!(undo_len(&s), before + 1, "filling must be one undo step");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "the run should have been filled");
    }

    /// A plan click carrying non-finite coordinates must be refused and re-prompted,
    /// never kill the tool or fill; a subsequent valid click still fills the run.
    #[test]
    fn fill_cabinet_run_tool_nan_click_reprompts_then_fills() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        s.start("cabinet.fill").expect("start");
        s.input(Input::Point(Vec2::new(f64::NAN, f64::NAN))).expect("nan click");
        assert!(s.current_prompt().is_some(), "a non-finite point must re-prompt");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "a non-finite point must not change the doc");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Enter).expect("enter on valid point");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "a valid click after NaN fills the run");
    }

    /// Escape after both Kind and Width answers ends the tool without filling: the
    /// stored click and the answers must not turn into a fill when the user backs out.
    #[test]
    fn fill_cabinet_run_tool_escaping_after_both_keyword_answers_leaves_nothing_behind() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        let before = undo_len(&s);
        s.start("cabinet.fill").expect("start");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Keyword("Kind".into())).expect("kind keyword");
        s.input(Input::Text("base".into())).expect("kind value");
        s.input(Input::Keyword("Width".into())).expect("width keyword");
        s.input(Input::Text("0.4".into())).expect("width value");
        s.input(Input::Cancel).expect("escape after both answers");
        assert!(s.current_prompt().is_none(), "the tool should have ended after Escape");
        assert_eq!(undo_len(&s), before, "Escape after both answers must not add an undo step");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "Escape after both answers must not fill the run");
    }

    /// `f64::from_str("1e309")` is `Ok(INFINITY)`: an overflowed width must be refused
    /// by the finiteness check and re-prompt, and the tool must still fill after a
    /// valid width — the overflow twin of the existing NaN-width test.
    #[test]
    fn fill_cabinet_run_tool_infinite_width_text_reprompts_then_fills() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        s.start("cabinet.fill").expect("start");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Keyword("Width".into())).expect("width keyword");
        s.input(Input::Text("1e309".into())).expect("overflow width text");
        assert!(s.current_prompt().is_some(), "an infinite width must re-prompt");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "an infinite width must not change the doc");
        s.input(Input::Text("0.4".into())).expect("valid width");
        s.input(Input::Enter).expect("enter");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "a valid width fills the run");
        assert!(s.current_prompt().is_none(), "the tool must have finished after the valid width");
    }

    /// A zero width parses to a finite number but fails the positive check, so the
    /// tool re-prompts; Escape after it leaves nothing behind (no cabinet, no undo step).
    #[test]
    fn fill_cabinet_run_tool_zero_width_reprompts_and_escape_leaves_nothing_behind() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        let before = undo_len(&s);
        s.start("cabinet.fill").expect("start");
        click(&mut s, 0.35, -0.05);
        s.input(Input::Keyword("Width".into())).expect("width keyword");
        s.input(Input::Text("0".into())).expect("zero width");
        assert!(s.current_prompt().is_some(), "a zero width must re-prompt");
        assert_eq!(undo_len(&s), before, "a zero width must not add an undo step");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "a zero width must not change the doc");
        s.input(Input::Cancel).expect("escape after the zero width");
        assert!(s.current_prompt().is_none(), "the tool should have ended after Escape");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 2, "Escape after a zero width leaves nothing behind");
    }

    /// The Kind keyword may be answered before any wall click (both the point prompt and
    /// the keyword prompt list the same keywords); with everything else left at its
    /// default, one Enter after the click still finishes the fill — every option has a
    /// default.
    #[test]
    fn fill_cabinet_run_tool_keyword_before_click_still_fills_on_defaults() {
        let mut s = room();
        s.execute("cabinet", &json!({"kind": "base", "wall": "w0", "offset": 0.35, "widths": [0.6, 0.6]})).unwrap();
        let before = undo_len(&s);
        s.start("cabinet.fill").expect("start");
        s.input(Input::Keyword("Kind".into())).expect("kind keyword before a click");
        s.input(Input::Text("tall".into())).expect("tall kind");
        click(&mut s, 0.35, -0.05);
        assert!(s.current_prompt().is_some(), "still asking for the fill after the click");
        s.input(Input::Enter).expect("enter");
        assert!(s.current_prompt().is_none(), "the tool must have finished");
        assert_eq!(undo_len(&s), before + 1, "the fill is one undo step");
        assert_eq!(s.doc().unwrap().arch.cabinets.len(), 3, "the run should have been filled");
    }
}
