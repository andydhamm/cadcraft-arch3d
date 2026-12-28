//! LEVEL command: add a level above/below another, or edit a level's heights.
use super::delete::is_enclosed;
use super::roofauto::{Refreshed, refresh_auto_roofs_on};
use crate::cmd::{CommandSpec, Session, bad};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Step};
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{ArchModel, Level, LevelKind};
use serde_json::{Value, json};

fn ensure_ground(s: &mut Session) {
    if s.doc().is_ok_and(|d| d.arch.levels.is_empty())
        && let Ok(d) = s.doc_mut()
    {
        d.arch.ensure_ground_level();
    }
}

fn kind_key(k: LevelKind) -> &'static str {
    match k {
        LevelKind::Floor => "floor",
        LevelKind::Landing => "landing",
    }
}

/// Find a level by name (string) or index (number). Returns the position in the levels vec.
fn find_level(arch: &cadcraft_doc::arch::ArchModel, ref_val: &Value) -> Result<usize, crate::EngineError> {
    if let Some(n) = ref_val.as_str() {
        if let Some(i) = n.parse::<u64>().ok() {
            if i < arch.levels.len() as u64 {
                return Ok(i as usize);
            }
        }
        if let Some((i, _)) = arch.levels.iter().enumerate().find(|(_, l)| l.name.eq_ignore_ascii_case(n)) {
            return Ok(i);
        }
        return Err(crate::EngineError::Other(format!("level: unknown level '{n}'")));
    }
    if let Some(i) = ref_val.as_u64() {
        if i < arch.levels.len() as u64 {
            return Ok(i as usize);
        }
        return Err(crate::EngineError::Other(format!("level: unknown level index {i}")));
    }
    Err(crate::EngineError::Other("level: invalid level reference".into()))
}

/// True if `name` is an auto-generated level name (`Level <n>`, case-insensitive).
fn is_auto_level_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let lower = lower.trim();
    if !lower.starts_with("level") {
        return false;
    }
    let rest = &lower["level".len()..].trim();
    !rest.is_empty() && rest.parse::<i64>().is_ok()
}

/// Derives an auto-generated level name based on a neighbour's name or a fallback index.
///
/// If `neighbour` looks like `Level N`, the new name starts at `Level N+1`.
/// Otherwise it starts at `Level {fallback}`.
/// Collisions with existing names in `levels` are resolved by incrementing the number.
fn auto_level_name(levels: &[cadcraft_doc::arch::Level], neighbour: &str, fallback: usize) -> String {
    let mut n: i64 = if is_auto_level_name(neighbour) {
        let lower = neighbour.to_ascii_lowercase();
        let lower = lower.trim();
        let rest = &lower["level".len()..].trim();
        rest.parse::<i64>().unwrap_or(fallback as i64) + 1
    } else {
        fallback as i64
    };

    let mut name = format!("Level {n}");
    let mut count = 0;
    while levels.iter().any(|l| l.name.eq_ignore_ascii_case(&name)) {
        n += 1;
        name = format!("Level {n}");
        count += 1;
        if count > levels.len() + 2 {
            break;
        }
    }
    name
}

fn parse_level_kind(value: &Value) -> Result<LevelKind, crate::EngineError> {
    match value {
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "floor" => Ok(LevelKind::Floor),
            "landing" => Ok(LevelKind::Landing),
            _ => Err(bad("level", "level: `kind` must be \"floor\" or \"landing\"")),
        },
        _ => Err(bad("level", "level: `kind` must be \"floor\" or \"landing\"")),
    }
}

fn parse_finite_range(value: &Value, min: f64, max: f64, err: &str) -> Result<f64, crate::EngineError> {
    let n = value.as_f64().filter(|v| v.is_finite()).ok_or_else(|| bad("level", err))?;
    if !(min..=max).contains(&n) {
        return Err(bad("level", err));
    }
    Ok(n)
}

fn level_reply(level: &cadcraft_doc::arch::Level) -> Value {
    json!({
        "index": level.index,
        "name": level.name,
        "elevation": level.elevation,
        "kind": kind_key(level.kind),
    })
}

fn validate_duplicate_name(levels: &[cadcraft_doc::arch::Level], name: &str, skip_idx: Option<usize>) -> Result<(), crate::EngineError> {
    if levels.iter().enumerate().any(|(idx, other)| skip_idx != Some(idx) && other.name.eq_ignore_ascii_case(name)) {
        return Err(bad("level", format!("level: level name '{name}' already exists")));
    }
    Ok(())
}

/// Refuse raising level `idx`'s ceiling to `new_ceiling` when a flat-ceilinged room that takes its
/// height from the level would then rise above its roof underside. Keeping or lowering the ceiling
/// is never refused. The error names the room.
fn guard_level_ceiling(arch: &cadcraft_doc::arch::ArchModel, idx: usize, new_ceiling: f64) -> Result<(), crate::EngineError> {
    let Some(level) = arch.levels.get(idx) else { return Ok(()) };
    if new_ceiling <= level.ceiling_height + 1e-9 {
        return Ok(());
    }
    let mut edited = level.clone();
    edited.ceiling_height = new_ceiling;
    for room in arch.rooms.iter().filter(|r| r.level == level.index && r.flat_ceiling) {
        if room.ceiling_height.is_some_and(|h| h.is_finite() && h > 0.0) {
            continue;
        }
        if let Some(z) = cadcraft_arch::ceiling::flat_ceiling_z_with(room, Some(&edited)) {
            cadcraft_arch::ceiling::vault::check_flat_ceiling(arch, room, z).map_err(|m| bad("level", m))?;
        }
    }
    Ok(())
}

/// Run the `level` command.
///
/// JSON: `{above: "Level 1" | index}` — add a level above.
/// `{below: "Level 1" | index}` — add a level below (renumbers walls).
/// `{index: n, ceiling?, structure?}` or `{name: "Level 1", ceiling?, structure?}` — edit.
pub fn run_level(s: &mut Session, p: &Value) -> Result<Value, crate::EngineError> {
    let above = p.get("above");
    let below = p.get("below");
    let index = p.get("index");
    let name = p.get("name");
    let elevation = p.get("elevation");

    if above.is_none() && below.is_none() && index.is_none() && name.is_none() && elevation.is_none() {
        return Err(crate::EngineError::Other("level: specify above, below, index, name or elevation".into()));
    }

    ensure_ground(s);

    if above.is_none() && below.is_none() && elevation.is_some() {
        let doc = s.doc()?;
        let arch = &doc.arch;
        let free_elev =
            elevation.and_then(Value::as_f64).filter(|v| v.is_finite()).ok_or_else(|| bad("level", "level: `elevation` must be a finite number"))?;
        if let Some(name_val) = name.and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()) {
            validate_duplicate_name(&arch.levels, name_val, None)?;
        }
        if let Some(v) = p.get("ceiling") {
            parse_finite_range(v, 1.8, 6.0, "level: ceiling must be between 1.8 and 6 m")?;
        }
        if let Some(v) = p.get("structure") {
            parse_finite_range(v, 0.05, 1.5, "level: structure must be between 0.05 and 1.5 m")?;
        }
        let kind = p.get("kind").map(parse_level_kind).transpose()?.unwrap_or_default();
        let mut new_level = Level {
            index: arch.levels.len() as u32,
            name: name
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| auto_level_name(&arch.levels, "", arch.levels.len() + 1)),
            elevation: free_elev,
            kind,
            ..Default::default()
        };
        if let Some(v) = p.get("ceiling") {
            new_level.ceiling_height = parse_finite_range(v, 1.8, 6.0, "level: ceiling must be between 1.8 and 6 m")?;
        }
        if let Some(v) = p.get("structure") {
            new_level.structure = parse_finite_range(v, 0.05, 1.5, "level: structure must be between 0.05 and 1.5 m")?;
        }
        let reply = level_reply(&new_level);
        let mut doc = s.doc_mut()?;
        doc.arch.levels.push(new_level);
        doc.touch_arch();
        return Ok(reply);
    }

    if let Some(above_ref) = above {
        if elevation.is_some() {
            return Err(bad("level", "level: `elevation` cannot be given with `above` or `below`"));
        }
        let doc = s.doc()?;
        let arch = &doc.arch;
        let i = find_level(arch, above_ref)?;
        let base = &arch.levels[i];
        let new_elev = base.elevation + base.floor_to_floor();
        let name_val = name.and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty());
        if let Some(name_val) = name_val {
            validate_duplicate_name(&arch.levels, name_val, None)?;
        }
        if let Some(v) = p.get("ceiling") {
            parse_finite_range(v, 1.8, 6.0, "level: ceiling must be between 1.8 and 6 m")?;
        }
        if let Some(v) = p.get("structure") {
            parse_finite_range(v, 0.05, 1.5, "level: structure must be between 0.05 and 1.5 m")?;
        }
        let kind = p.get("kind").map(parse_level_kind).transpose()?.unwrap_or_default();
        let mut new_level = Level {
            index: arch.levels.len() as u32,
            name: name_val.map(str::to_string).unwrap_or_else(|| auto_level_name(&arch.levels, &base.name, arch.levels.len() + 1)),
            elevation: new_elev,
            kind,
            ..Default::default()
        };
        if let Some(v) = p.get("ceiling") {
            new_level.ceiling_height = parse_finite_range(v, 1.8, 6.0, "level: ceiling must be between 1.8 and 6 m")?;
        }
        if let Some(v) = p.get("structure") {
            new_level.structure = parse_finite_range(v, 0.05, 1.5, "level: structure must be between 0.05 and 1.5 m")?;
        }
        let reply = level_reply(&new_level);
        let mut doc = s.doc_mut()?;
        doc.arch.levels.push(new_level);
        doc.touch_arch();
        return Ok(reply);
    }

    if let Some(below_ref) = below {
        if elevation.is_some() {
            return Err(bad("level", "level: `elevation` cannot be given with `above` or `below`"));
        }
        let doc = s.doc()?;
        let arch = &doc.arch;
        let i = find_level(arch, below_ref)?;
        let base = &arch.levels[i];
        let new_elev = base.elevation - base.floor_to_floor();
        let name_val = name.and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty());
        if let Some(name_val) = name_val {
            validate_duplicate_name(&arch.levels, name_val, None)?;
        }
        if let Some(v) = p.get("ceiling") {
            parse_finite_range(v, 1.8, 6.0, "level: ceiling must be between 1.8 and 6 m")?;
        }
        if let Some(v) = p.get("structure") {
            parse_finite_range(v, 0.05, 1.5, "level: structure must be between 0.05 and 1.5 m")?;
        }
        let kind = p.get("kind").map(parse_level_kind).transpose()?.unwrap_or_default();
        let mut new_level = Level {
            index: i as u32,
            name: name_val
                .map(str::to_string)
                .unwrap_or_else(|| if i == 0 { "Basement".to_string() } else { auto_level_name(&arch.levels, &base.name, i + 1) }),
            elevation: new_elev,
            kind,
            ..Default::default()
        };
        if let Some(v) = p.get("ceiling") {
            new_level.ceiling_height = parse_finite_range(v, 1.8, 6.0, "level: ceiling must be between 1.8 and 6 m")?;
        }
        if let Some(v) = p.get("structure") {
            new_level.structure = parse_finite_range(v, 0.05, 1.5, "level: structure must be between 0.05 and 1.5 m")?;
        }
        let mut doc = s.doc_mut()?;
        let arch = &mut doc.arch;
        // Every level from `i` up moves one place, and so does everything that names one of them.
        arch.shift_level_refs_from(i as u32);
        arch.levels.insert(i, new_level);
        let reply = level_reply(&doc.arch.levels[i]);
        doc.touch_arch();
        return Ok(reply);
    }

    let doc = s.doc()?;
    let arch = &doc.arch;
    let target_index = if let Some(n) = name {
        find_level(arch, n)?
    } else if let Some(i) = index.and_then(Value::as_u64) {
        if i < arch.levels.len() as u64 {
            i as usize
        } else {
            return Err(crate::EngineError::Other(format!("level: unknown level index {i}")));
        }
    } else {
        return Err(crate::EngineError::Other("level: no level specified".into()));
    };

    if let Some(name_val) = name.and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()) {
        validate_duplicate_name(&arch.levels, name_val, Some(target_index))?;
    }
    if let Some(v) = p.get("ceiling") {
        parse_finite_range(v, 1.8, 6.0, "level: ceiling must be between 1.8 and 6 m")?;
    }
    if let Some(v) = p.get("structure") {
        parse_finite_range(v, 0.05, 1.5, "level: structure must be between 0.05 and 1.5 m")?;
    }
    if let Some(v) = p.get("elevation") {
        let _ = v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad("level", "level: `elevation` must be a finite number"))?;
    }
    if let Some(v) = p.get("kind") {
        parse_level_kind(v)?;
    }

    if let Some(v) = p.get("ceiling") {
        guard_level_ceiling(arch, target_index, parse_finite_range(v, 1.8, 6.0, "level: ceiling must be between 1.8 and 6 m")?)?;
    }
    let mut doc = s.doc_mut()?;
    let level = &mut doc.arch.levels[target_index];
    let was = level.clone();
    if let Some(name_val) = name.and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()) {
        level.name = name_val.to_string();
    }
    if let Some(v) = p.get("elevation") {
        level.elevation = v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad("level", "level: `elevation` must be a finite number"))?;
    }
    if let Some(v) = p.get("ceiling") {
        level.ceiling_height = parse_finite_range(v, 1.8, 6.0, "level: ceiling must be between 1.8 and 6 m")?;
    }
    if let Some(v) = p.get("structure") {
        level.structure = parse_finite_range(v, 0.05, 1.5, "level: structure must be between 0.05 and 1.5 m")?;
    }
    if let Some(v) = p.get("kind") {
        level.kind = parse_level_kind(v)?;
    }
    let mut reply = level_reply(&doc.arch.levels[target_index]);
    let roofs = roofs_follow(doc, &was);
    doc.touch_arch();
    roofs.tell(s, Some(&mut reply));
    Ok(reply)
}

/// An engine refusal as a re-prompt message (no `invalid parameters for …` lead).
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    }
}

/// The text a prompt input carries (keyword or typed text); `None` for Enter and clicks.
fn input_text(i: &Input) -> Option<String> {
    match i {
        Input::Text(t) | Input::Keyword(t) => Some(t.trim().to_string()),
        _ => None,
    }
}

/// Which prompt the Level tool is at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LevelStage {
    Main,
    Name,
    Elevation,
}

/// Interactive `level` machine: the name prompt, with `Name` and `Elevation` keywords. Enter makes
/// the level with the defaults (the next `Level <n>` name, the top of the highest level) through the
/// JSON `level` command, so validation, undo and the reply are the command's own.
pub struct LevelM {
    stage: LevelStage,
    name: Option<String>,
    elevation: Option<f64>,
}

impl Default for LevelM {
    fn default() -> Self {
        Self { stage: LevelStage::Main, name: None, elevation: None }
    }
}

impl LevelM {
    /// The default name and elevation for the next level.
    fn defaults(s: &Session) -> (String, f64) {
        let Some(doc) = s.try_doc() else { return ("Level 2".to_string(), Level::default().floor_to_floor()) };
        let levels = &doc.arch.levels;
        if levels.is_empty() {
            return ("Level 2".to_string(), Level::default().floor_to_floor());
        }
        let top = levels.iter().filter(|l| l.elevation.is_finite()).max_by(|a, b| a.elevation.total_cmp(&b.elevation));
        let elevation = top.map(|l| l.elevation + l.floor_to_floor()).unwrap_or(0.0);
        (auto_level_name(levels, "", levels.len() + 1), elevation)
    }

    fn finish(&mut self, s: &mut Session) -> crate::Result<Step> {
        let (dn, de) = Self::defaults(s);
        let params = json!({
            "name": self.name.clone().unwrap_or(dn),
            "elevation": self.elevation.unwrap_or(de),
        });
        s.execute("level", &params).map(|_| Step::Done).map_err(retry)
    }
}

impl Interactive for LevelM {
    fn name(&self) -> &'static str {
        "level"
    }

    fn prompt(&self, s: &Session) -> Prompt {
        let (dn, de) = Self::defaults(s);
        match self.stage {
            LevelStage::Main => {
                Prompt::new("Specify new level name or", Accept { point: false, number: false, text: true, select: false, enter: true })
                    .kw(&["Name", "Elevation"])
                    .default(self.name.clone().unwrap_or(dn))
            }
            LevelStage::Name => Prompt::new("Enter level name", Accept { point: false, number: false, text: true, select: false, enter: true })
                .default(self.name.clone().unwrap_or(dn)),
            LevelStage::Elevation => {
                Prompt::new("Specify level elevation in metres", Accept { point: false, number: true, text: true, select: false, enter: true })
                    .default(format!("{}", self.elevation.unwrap_or(de)))
            }
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> crate::Result<Step> {
        if matches!(i, Input::Cancel) {
            return Ok(Step::Cancel);
        }
        match self.stage {
            LevelStage::Main => match input_text(&i) {
                None if matches!(i, Input::Enter) => self.finish(s),
                None => Ok(Step::Continue),
                Some(t) if t.is_empty() => self.finish(s),
                Some(t) if t.eq_ignore_ascii_case("name") || t.eq_ignore_ascii_case("n") => {
                    self.stage = LevelStage::Name;
                    Ok(Step::Continue)
                }
                Some(t) if t.eq_ignore_ascii_case("elevation") || t.eq_ignore_ascii_case("e") => {
                    self.stage = LevelStage::Elevation;
                    Ok(Step::Continue)
                }
                Some(t) => {
                    self.name = Some(t);
                    self.finish(s)
                }
            },
            LevelStage::Name => {
                if let Some(t) = input_text(&i).filter(|t| !t.is_empty()) {
                    self.name = Some(t);
                }
                self.stage = LevelStage::Main;
                Ok(Step::Continue)
            }
            LevelStage::Elevation => {
                if let Some(t) = input_text(&i).filter(|t| !t.is_empty()) {
                    match t.parse::<f64>().ok().filter(|v| v.is_finite()) {
                        Some(v) => self.elevation = Some(v),
                        None => return Err(EngineError::Other("Elevation must be a number in metres.".into())),
                    }
                }
                self.stage = LevelStage::Main;
                Ok(Step::Continue)
            }
        }
    }
}

/// Interactive `level.show` machine: one keyword per level; a click on one, its name, or its number
/// (counting from 1) shows that level. With a single level it says so and ends.
#[derive(Default)]
pub struct ShowLevelM;

impl ShowLevelM {
    fn names(s: &Session) -> Vec<String> {
        s.try_doc().map(|d| d.arch.levels.iter().map(|l| l.name.clone()).collect()).unwrap_or_default()
    }
}

impl Interactive for ShowLevelM {
    fn name(&self) -> &'static str {
        "level.show"
    }

    fn begin(&mut self, s: &mut Session) -> crate::Result<Step> {
        if Self::names(s).len() <= 1 {
            s.echo("There is only one level.".to_string());
            return Ok(Step::Done);
        }
        Ok(Step::Continue)
    }

    fn prompt(&self, s: &Session) -> Prompt {
        let names = Self::names(s);
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        Prompt::new("Show which level", Accept { point: false, number: true, text: true, select: false, enter: false }).kw(&refs)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> crate::Result<Step> {
        if matches!(i, Input::Cancel) {
            return Ok(Step::Cancel);
        }
        let Some(t) = input_text(&i).filter(|t| !t.is_empty()) else { return Ok(Step::Continue) };
        let names = Self::names(s);
        let index = named_or_numbered(&names, &t)?;
        s.execute("level.show", &json!({ "level": index })).map(|_| Step::Done).map_err(retry)
    }
}

/// The position of the level typed at a prompt: its name, or its number counting from 1.
fn named_or_numbered(names: &[String], t: &str) -> Result<usize, EngineError> {
    let number = || t.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).filter(|n| *n < names.len());
    let found = names.iter().position(|n| n.eq_ignore_ascii_case(t)).or_else(number);
    found.ok_or_else(|| EngineError::Other(format!("No level '{t}'. Pick one of the listed levels.")))
}

/// Command specs for the level module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("level", "Level", run_level)
            .menu(&["Architecture", "Rooms and Levels", "Level"])
            .params("{above?: name|index, below?: name|index, index?: n, name?: s, elevation?: m, ceiling?: f, structure?: f, kind?: floor|landing}")
            .interactive(|_| Ok(Box::new(LevelM::default()))),
        CommandSpec::new("level.edit", "Edit Level", run_level_edit)
            .menu(&["Architecture", "Rooms and Levels", "Edit Level"])
            .params("{level: name|index, elevation?, ceiling?, structure?, name?, kind?}"),
        CommandSpec::new("level.delete", "Delete Level", run_level_delete)
            .menu(&["Architecture", "Rooms and Levels", "Delete Level"])
            .params("{level?: name|index (default: the shown level)} (deletes the level and everything on it)")
            .interactive(|_| Ok(Box::new(DeleteLevelM::default()))),
        CommandSpec::new("level.show", "Show Level", run_level_show)
            .menu(&["Architecture", "Rooms and Levels", "Show Level"])
            .params("{level: name|index|\"all\", keepView?: bool (default false: the plan view of that level becomes active)}")
            .interactive(|_| Ok(Box::new(ShowLevelM))),
        CommandSpec::new("level.up", "Up One Level", |s, _| step_level(s, true)).menu(&["Architecture", "Rooms and Levels", "Up One Level"]),
        CommandSpec::new("level.down", "Down One Level", |s, _| step_level(s, false)).menu(&["Architecture", "Rooms and Levels", "Down One Level"]),
    ]
}

/// The level `level.up` or `level.down` goes to: the next one by height. With every level shown it is the
/// ground level, the one nearest height 0. `None` at the top, at the bottom and with no levels.
pub fn next_level(arch: &cadcraft_doc::arch::ArchModel, up: bool) -> Option<u32> {
    let mut by_height: Vec<_> = arch.levels.iter().collect();
    by_height.sort_by(|a, b| a.elevation.total_cmp(&b.elevation).then(a.index.cmp(&b.index)));
    let Some(at) = arch.plan_level.and_then(|shown| by_height.iter().position(|l| l.index == shown)) else {
        return by_height.iter().min_by(|a, b| a.elevation.abs().total_cmp(&b.elevation.abs())).map(|l| l.index);
    };
    let next = if up { at.checked_add(1) } else { at.checked_sub(1) };
    next.and_then(|i| by_height.get(i)).map(|l| l.index)
}

fn step_level(s: &mut Session, up: bool) -> Result<Value, EngineError> {
    match next_level(&s.doc()?.arch, up) {
        Some(level) => run_level_show(s, &json!({ "level": level })),
        None => {
            s.echo(if up { "This is the top level." } else { "This is the bottom level." }.to_string());
            Ok(json!({ "level": s.doc()?.arch.plan_level }))
        }
    }
}

/// The automatic roofs after a level was edited that was as `was`: those of all levels when it moved, those of the
/// levels below when the storey on it did not but is higher or lower.
fn roofs_follow(d: &mut Drawing, was: &Level) -> Refreshed {
    let Some(now) = d.arch.level(was.index).cloned() else { return Refreshed::default() };
    let moved = now.elevation != was.elevation;
    if !moved && now.ceiling_height == was.ceiling_height && now.structure == was.structure {
        return Refreshed::default();
    }
    let follows = |l: &&Level| (moved || l.elevation < now.elevation) && is_enclosed(&d.arch, l.index);
    let on: Vec<u32> = d.arch.levels.iter().filter(follows).map(|l| l.index).collect();
    refresh_auto_roofs_on(d, |l| on.contains(&l))
}

fn run_level_edit(s: &mut Session, p: &Value) -> Result<Value, crate::EngineError> {
    let level_ref = p.get("level").ok_or_else(|| crate::EngineError::Other("level.edit: `level` is required".into()))?;
    ensure_ground(s);

    let doc = s.doc()?;
    let arch = &doc.arch;
    let idx = find_level(arch, level_ref)?;

    let new_name = p.get("name").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty());
    if let Some(name_val) = new_name {
        if arch.levels.iter().enumerate().any(|(other_idx, other)| other_idx != idx && other.name.eq_ignore_ascii_case(name_val)) {
            return Err(bad("level", format!("level: level name '{name_val}' already exists")));
        }
    }
    if let Some(v) = p.get("elevation") {
        let _ = v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad("level", "level: `elevation` must be a finite number"))?;
    }
    if let Some(v) = p.get("ceiling") {
        let c = v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad("level", "level: ceiling must be between 1.8 and 6 m"))?;
        if !(1.8..=6.0).contains(&c) {
            return Err(bad("level", "level: ceiling must be between 1.8 and 6 m"));
        }
    }
    if let Some(v) = p.get("structure") {
        let s = v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad("level", "level: structure must be between 0.05 and 1.5 m"))?;
        if !(0.05..=1.5).contains(&s) {
            return Err(bad("level", "level: structure must be between 0.05 and 1.5 m"));
        }
    }
    if let Some(v) = p.get("kind") {
        parse_level_kind(v)?;
    }

    if let Some(c) = p.get("ceiling").and_then(Value::as_f64) {
        guard_level_ceiling(arch, idx, c)?;
        let mut after = arch.clone();
        after.levels[idx].ceiling_height = c;
        super::room::guard_doors(arch, &after, "level")?;
    }
    let mut doc = s.doc_mut()?;
    let level = &mut doc.arch.levels[idx];
    let was = level.clone();
    if let Some(name_val) = new_name {
        level.name = name_val.to_string();
    }
    if let Some(v) = p.get("elevation") {
        level.elevation = v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad("level", "level: `elevation` must be a finite number"))?;
    }
    if let Some(v) = p.get("ceiling") {
        let c = v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad("level", "level: ceiling must be between 1.8 and 6 m"))?;
        if !(1.8..=6.0).contains(&c) {
            return Err(bad("level", "level: ceiling must be between 1.8 and 6 m"));
        }
        level.ceiling_height = c;
    }
    if let Some(v) = p.get("structure") {
        let s = v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad("level", "level: structure must be between 0.05 and 1.5 m"))?;
        if !(0.05..=1.5).contains(&s) {
            return Err(bad("level", "level: structure must be between 0.05 and 1.5 m"));
        }
        level.structure = s;
    }
    if let Some(v) = p.get("kind") {
        level.kind = parse_level_kind(v)?;
    }
    let mut reply = level_reply(&doc.arch.levels[idx]);
    let roofs = roofs_follow(doc, &was);
    doc.touch_arch();
    roofs.tell(s, Some(&mut reply));
    Ok(reply)
}

/// The level `level.delete` takes without a `level`: the one shown in the plan, or the only one.
fn level_to_delete(arch: &cadcraft_doc::arch::ArchModel) -> Option<usize> {
    let shown = arch.plan_level.map(|i| i as usize).filter(|i| *i < arch.levels.len());
    shown.or_else(|| (arch.levels.len() == 1).then_some(0))
}

/// Delete a level with everything on it: its objects, plan views, schedules, dimensions, saved
/// views and cameras, in one undo step.
fn run_level_delete(s: &mut Session, p: &Value) -> Result<Value, EngineError> {
    const CMD: &str = "level.delete";
    let arch = &s.doc()?.arch;
    let at = match p.get("level").filter(|v| !v.is_null()) {
        Some(v) => find_level(arch, v)?,
        None => level_to_delete(arch).ok_or_else(|| bad(CMD, "`level` is required: the plan shows every level"))?,
    };
    let level = arch.levels.get(at).cloned().ok_or_else(|| bad(CMD, "there is no level to delete"))?;
    let on = |l: Option<u32>| l == Some(level.index);
    // What the plan shows after: the same level as before, or the one below the level that goes.
    let shown = arch.plan_level.map(|l| if l < level.index { l } else { l.saturating_sub(1) });
    let dims = arch.auto_dims.iter().any(|d| on(Some(d.level)));
    let views: Vec<String> = arch.plan_views.iter().filter(|v| on(v.level)).map(|v| v.name.clone()).collect();
    let schedules: Vec<_> = arch.schedules.iter().filter(|c| on(c.level)).map(|c| cadcraft_doc::arch::schedule_label(c.id)).collect();
    // These own more than their record: dimensions, a table, the open tab.
    if dims {
        super::autodim::run_dimauto(s, &json!({ "level": level.index, "on": false }))?;
    }
    for name in views {
        super::planview::run_delete(s, &json!({ "name": name }))?;
    }
    for id in schedules {
        super::schedule::run_schedule_delete(s, &json!({ "id": id }))?;
    }
    let (gone, roofs) = super::delete::with_ceilings(s, |d| {
        let height = |m: &ArchModel, l: u32| m.level(l).map_or(f64::NEG_INFINITY, |l| l.elevation);
        // The roofs below ended at what stood on the level.
        let below: Vec<_> = d.arch.roofs.iter().filter(|r| height(&d.arch, r.level) < level.elevation).map(|r| r.id).collect();
        let gone = d.arch.remove_level(level.index);
        super::furnish::drop_unused_symbols(&mut d.arch);
        let on: Vec<u32> = d.arch.roofs.iter().filter(|r| below.contains(&r.id) && is_enclosed(&d.arch, r.level)).map(|r| r.level).collect();
        let roofs = refresh_auto_roofs_on(d, |l| on.contains(&l));
        cadcraft_arch::area::refresh_areas(&mut d.arch);
        (gone, roofs)
    })?;
    if let Some(now) = shown {
        run_level_show(s, &json!({ "level": now }))?;
    }
    s.set_selection(Vec::new());
    let gone = gone.unwrap_or_default();
    let left: Vec<Value> = s.doc()?.arch.levels.iter().map(level_reply).collect();
    let mut reply = json!({ "deleted": level.name, "objects": gone.objects, "lowered": gone.lowered, "levels": left });
    roofs.tell(s, Some(&mut reply));
    Ok(reply)
}

/// Interactive `level.delete`: which level, when the plan shows them all, then a yes or no.
#[derive(Default)]
struct DeleteLevelM {
    level: Option<usize>,
}

impl Interactive for DeleteLevelM {
    fn name(&self) -> &'static str {
        "level.delete"
    }

    fn begin(&mut self, s: &mut Session) -> crate::Result<Step> {
        ensure_ground(s);
        self.level = level_to_delete(&s.doc()?.arch);
        Ok(Step::Continue)
    }

    fn prompt(&self, s: &Session) -> Prompt {
        let names = ShowLevelM::names(s);
        let accept = Accept { point: false, number: true, text: true, select: false, enter: self.level.is_some() };
        match self.level.and_then(|i| names.get(i)) {
            Some(name) => Prompt::new(format!("Delete \"{name}\" and everything on it?"), accept).kw(&["Yes", "No"]).default("No"),
            None => {
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                Prompt::new("Delete which level", accept).kw(&refs)
            }
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> crate::Result<Step> {
        if matches!(i, Input::Cancel) {
            return Ok(Step::Cancel);
        }
        let text = input_text(&i).unwrap_or_default();
        let Some(level) = self.level else {
            if !text.is_empty() {
                self.level = Some(named_or_numbered(&ShowLevelM::names(s), &text)?);
            }
            return Ok(Step::Continue);
        };
        match text.to_ascii_lowercase().as_str() {
            "y" | "yes" => {
                let r = s.execute("level.delete", &json!({ "level": level })).map_err(retry)?;
                let (name, n) = (r["deleted"].as_str().unwrap_or_default().to_string(), r["objects"].clone());
                s.echo(format!("Deleted \"{name}\" and {n} objects on it."));
                Ok(Step::Done)
            }
            "" | "n" | "no" => Ok(Step::Done),
            _ => Ok(Step::Continue),
        }
    }
}

fn resolve_level_show(arch: &cadcraft_doc::arch::ArchModel, value: &Value) -> Result<Option<usize>, crate::EngineError> {
    match value {
        Value::String(n) if n.eq_ignore_ascii_case("all") => Ok(None),
        Value::String(n) => {
            if let Ok(i) = n.parse::<u64>() {
                if i < arch.levels.len() as u64 {
                    return Ok(Some(i as usize));
                }
                return Err(crate::EngineError::Other(format!("level.show: no level index {i}")));
            }
            arch.levels
                .iter()
                .position(|l| l.name.eq_ignore_ascii_case(n))
                .ok_or_else(|| crate::EngineError::Other(format!("level.show: no level named '{n}'")))
                .map(Some)
        }
        Value::Number(n) => {
            let i = n.as_u64().ok_or_else(|| crate::EngineError::Other("level.show: level index must be a whole number".to_string()))?;
            if i < arch.levels.len() as u64 {
                Ok(Some(i as usize))
            } else {
                Err(crate::EngineError::Other(format!("level.show: no level index {i}")))
            }
        }
        _ => Err(crate::EngineError::Other("level.show: `level` must be a name, index or \"all\"".into())),
    }
}

pub fn run_level_show(s: &mut Session, p: &Value) -> Result<Value, crate::EngineError> {
    let level = p.get("level").ok_or_else(|| crate::EngineError::Other("level.show: `level` is required".to_string()))?;
    let doc = s.doc_mut()?;
    let index = resolve_level_show(&doc.arch, level)?;
    let keep_view = match p.get("keepView") {
        None | Some(Value::Null) => false,
        Some(v) => v.as_bool().ok_or_else(|| crate::EngineError::Other("level.show: `keepView` must be true or false".to_string()))?,
    };
    doc.arch.plan_level = index.map(|i| i as u32);
    if let (Some(i), false) = (index, keep_view) {
        super::planview::activate_view_for_level(doc, i as u32)?;
    }
    Ok(serde_json::json!({ "shown": index.map(|i| i as u64), "planView": doc.arch.active_plan_view }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use cadcraft_doc::arch::{Level, Wall};
    use cadcraft_geom::Vec2;
    use serde_json::json;

    fn setup_session() -> Session {
        Session::new()
    }

    #[test]
    fn level_tool_enter_adds_a_level_above_with_defaults() {
        let mut s = setup_session();
        s.start("level").unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.levels.len(), 2);
        assert_eq!(doc.arch.levels[1].name, "Level 2");
        let g = &doc.arch.levels[0];
        assert!((doc.arch.levels[1].elevation - (g.elevation + g.floor_to_floor())).abs() < 1e-9);
    }

    #[test]
    fn level_tool_takes_a_name_and_an_elevation() {
        let mut s = setup_session();
        s.start("level").unwrap();
        s.input(Input::Keyword("Name".into())).unwrap();
        s.input(Input::Text("Attic".into())).unwrap();
        s.input(Input::Keyword("Elevation".into())).unwrap();
        s.input(Input::Text("3.1".into())).unwrap();
        s.input(Input::Enter).unwrap();
        let doc = s.doc().unwrap();
        let last = doc.arch.levels.last().unwrap();
        assert_eq!(last.name, "Attic");
        assert!((last.elevation - 3.1).abs() < 1e-9);
    }

    #[test]
    fn show_level_tool_offers_each_level_as_a_keyword() {
        let mut s = setup_session();
        s.execute("level", &json!({"name": "Upper", "elevation": 2.9})).unwrap();
        s.start("level.show").unwrap();
        let p = s.current_prompt().unwrap();
        assert_eq!(p.keywords.len(), s.doc().unwrap().arch.levels.len());
        assert!(p.keywords.iter().any(|k| k == "Upper"));
        s.input(Input::Keyword("Upper".into())).unwrap();
        assert_eq!(s.doc().unwrap().arch.plan_level, Some(1));
    }

    #[test]
    fn level_without_params_is_still_refused_from_json() {
        let mut s = setup_session();
        assert!(s.execute("level", &json!({})).is_err());
        assert!(s.execute("level.show", &json!({})).is_err());
    }

    #[test]
    fn level_above_uses_the_derived_floor_to_floor() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let result = s.execute("level", &json!({"above": "Level 1"})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        assert!((arch.levels[1].elevation - 2.7).abs() < 1e-9);
    }

    #[test]
    fn level_above_takes_the_default_ceiling_and_structure() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        s.execute("level", &json!({"above": "Level 1"})).unwrap();
        let doc = s.doc().unwrap();
        let added = &doc.arch.levels[1];
        assert!((added.ceiling_height - 2.4).abs() < 1e-9);
        assert!((added.structure - 0.3).abs() < 1e-9);
    }

    #[test]
    fn level_below_renumbers_walls() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
            doc.arch.levels.push(Level { index: 1, name: "Level 2".into(), elevation: 2.7, ..Default::default() });
            doc.arch.walls.push(Wall {
                start: Vec2::new(0.0, 0.0),
                end: Vec2::new(10.0, 0.0),
                base_level: 1,
                to_ceiling: true,
                ..Default::default()
            });
        }
        s.execute("level", &json!({"below": "Level 2"})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.walls[0].base_level, 2);
    }

    #[test]
    fn level_below_keeps_every_object_on_its_named_level() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            let arch = &mut doc.arch;
            arch.levels.clear();
            arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
            arch.levels.push(Level { index: 1, name: "Level 2".into(), elevation: 2.7, ..Default::default() });
            arch.walls.push(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), base_level: 0, top_level: Some(1), ..Default::default() });
            arch.rooms.push(cadcraft_doc::arch::Room { level: 1, ..Default::default() });
            arch.stairs.push(cadcraft_doc::arch::Stair { from_level: 0, to_level: 1, ..Default::default() });
            arch.plan_level = Some(1);
        }
        s.execute("level", &json!({"below": "Level 2"})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        let name = |i: u32| arch.level(i).map(|l| l.name.clone()).unwrap_or_default();
        assert_eq!(name(arch.walls[0].base_level), "Level 1");
        assert_eq!(name(arch.walls[0].top_level.unwrap()), "Level 2", "a wall up to Level 2 still reaches it");
        assert_eq!(name(arch.rooms[0].level), "Level 2", "a room stays on its level");
        assert_eq!(name(arch.stairs[0].from_level), "Level 1");
        assert_eq!(name(arch.stairs[0].to_level), "Level 2", "a stair still lands on Level 2");
        assert_eq!(name(arch.plan_level.unwrap()), "Level 2", "the plan stays on the level it showed");
        let indices: Vec<u32> = arch.levels.iter().map(|l| l.index).collect();
        assert_eq!(indices, (0..arch.levels.len() as u32).collect::<Vec<_>>(), "level indices stay in step with their places");
    }

    #[test]
    fn level_rejects_an_unknown_neighbour() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let result = s.execute("level", &json!({"above": "Level 99"}));
        assert!(result.is_err());
    }

    #[test]
    fn level_rejects_a_non_positive_ceiling() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let result = s.execute("level", &json!({"name": "Level 1", "ceiling": -1.0}));
        assert!(result.is_err());
    }

    #[test]
    fn level_below_uses_the_requested_name() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let _ = s.execute("level", &json!({"below": "Level 1", "name": "Basement"})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        assert_eq!(arch.levels[0].name, "Basement");
        assert_eq!(arch.levels[1].name, "Level 1");
    }

    #[test]
    fn level_above_names_the_new_level_by_position() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let _ = s.execute("level", &json!({"above": "Level 1"})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        assert_eq!(arch.levels[1].name, "Level 2");
    }

    #[test]
    fn level_above_names_the_new_level_after_a_basement() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        // Add a basement below Level 1
        s.execute("level", &json!({"name": "Basement", "below": "Level 1", "ceiling": 2.4, "structure": 0.3})).unwrap();
        // Add a level above Level 1
        s.execute("level", &json!({"above": "Level 1"})).unwrap();

        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 3);
        assert_eq!(arch.levels[0].name, "Basement");
        assert_eq!(arch.levels[1].name, "Level 1");
        assert_eq!(arch.levels[2].name, "Level 2");

        // Check elevations: Basement (-2.7), Level 1 (0.0), Level 2 (2.7)
        assert!((arch.levels[0].elevation - (-2.7)).abs() < 1e-9);
        assert!((arch.levels[1].elevation - 0.0).abs() < 1e-9);
        assert!((arch.levels[2].elevation - 2.7).abs() < 1e-9);
    }

    #[test]
    fn level_below_the_bottom_level_defaults_to_basement() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        // Add a level below Level 1 without specifying a name
        s.execute("level", &json!({"below": "Level 1"})).unwrap();

        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        assert_eq!(arch.levels[0].name, "Basement");
        assert_eq!(arch.levels[1].name, "Level 1");
    }

    #[test]
    fn level_auto_names_never_collide() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
            doc.arch.levels.push(Level { name: "Level 2".into(), elevation: 2.7, ..Default::default() });
        }
        // Add a level above Level 1. Auto name would try "Level 2", which collides.
        // It should increment to "Level 3".
        s.execute("level", &json!({"above": "Level 1"})).unwrap();

        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 3);
        assert_eq!(arch.levels[0].name, "Level 1");
        assert_eq!(arch.levels[1].name, "Level 2");
        assert_eq!(arch.levels[2].name, "Level 3");
    }

    #[test]
    fn level_auto_name_i32_max_neighbour() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 2147483647".into(), ..Default::default() });
        }
        s.execute("level", &json!({"above": "Level 2147483647"})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        assert_eq!(arch.levels[1].name, "Level 2147483648");
    }

    #[test]
    fn level_auto_name_non_auto_neighbour() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Ground".into(), ..Default::default() });
        }
        s.execute("level", &json!({"above": "Ground"})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        // Neighbour "Ground" is not auto-named, so fallback = levels.len() = 2
        assert_eq!(arch.levels[1].name, "Level 2");
    }

    #[test]
    fn level_auto_name_all_names_collide() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
            doc.arch.levels.push(Level { name: "Level 2".into(), elevation: 2.7, ..Default::default() });
            doc.arch.levels.push(Level { name: "Level 3".into(), elevation: 5.4, ..Default::default() });
        }
        s.execute("level", &json!({"above": "Level 1"})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 4);
        assert_eq!(arch.levels[3].name, "Level 4");
    }

    #[test]
    fn level_find_by_name_that_looks_like_index() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
            doc.arch.levels.push(Level { name: "Level 2".into(), elevation: 2.7, ..Default::default() });
        }
        // "1" as a string: try index 1 first (Level 2), not name "1"
        s.execute("level", &json!({"above": "1"})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 3);
        // Above Level 2 (index 1), so new level has elevation 2.7 + 2.7 = 5.4
        assert!((arch.levels[2].elevation - 5.4).abs() < 1e-9);
    }

    #[test]
    fn level_edit_with_both_index_and_name() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
            doc.arch.levels.push(Level { name: "Level 2".into(), elevation: 2.7, ..Default::default() });
        }
        // Both index 0 and name "Level 2" — name should win
        s.execute("level", &json!({"index": 0, "name": "Level 2", "ceiling": 3.0})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        // Level 2 (index 1) should have ceiling 3.0, Level 1 should be unchanged
        assert!((arch.levels[0].ceiling_height - 2.4).abs() < 1e-9);
        assert!((arch.levels[1].ceiling_height - 3.0).abs() < 1e-9);
    }

    #[test]
    fn level_rejects_nan_ceiling() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let mut map = serde_json::Map::new();
        map.insert("name".to_string(), Value::from("Level 1"));
        map.insert("ceiling".to_string(), Value::from(f64::NAN));
        let result = s.execute("level", &Value::Object(map));
        assert!(result.is_err());
    }

    #[test]
    fn is_auto_level_name_edge_cases() {
        assert!(!is_auto_level_name(""));
        assert!(!is_auto_level_name("Level"));
        assert!(is_auto_level_name("Level 0"));
        assert!(is_auto_level_name("Level 1"));
        assert!(is_auto_level_name("LEVEL 1"));
        assert!(is_auto_level_name("Level  1"));
        assert!(is_auto_level_name("Level -1"));
        assert!(!is_auto_level_name("Level 1.5"));
        assert!(!is_auto_level_name("Level 1abc"));
        assert!(!is_auto_level_name("Floor 1"));
    }

    #[test]
    fn level_above_uses_the_requested_name() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let _ = s.execute("level", &json!({"above": "Level 1", "name": "Second Floor"})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        assert_eq!(arch.levels[1].name, "Second Floor");
    }

    #[test]
    fn level_edit_rejects_nan_structure() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let mut map = serde_json::Map::new();
        map.insert("name".to_string(), Value::from("Level 1"));
        map.insert("structure".to_string(), Value::from(f64::NAN));
        let result = s.execute("level", &Value::Object(map));
        assert!(result.is_err());
    }

    #[test]
    fn level_edit_rejects_non_positive_structure() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let result = s.execute("level", &json!({"name": "Level 1", "structure": 0.0}));
        assert!(result.is_err());
    }

    #[test]
    fn level_below_with_explicit_ceiling_and_structure() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let _ = s.execute("level", &json!({"below": "Level 1", "ceiling": 2.0, "structure": 0.2})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        assert!((arch.levels[0].ceiling_height - 2.0).abs() < 1e-9);
        assert!((arch.levels[0].structure - 0.2).abs() < 1e-9);
    }

    #[test]
    fn level_no_args_errors() {
        let mut s = setup_session();
        let result = s.execute("level", &json!({}));
        assert!(result.is_err());
    }

    #[test]
    fn level_edit_unknown_index_errors() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let result = s.execute("level", &json!({"index": 99, "ceiling": 3.0}));
        assert!(result.is_err());
    }

    #[test]
    fn level_edit_unknown_name_errors() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let result = s.execute("level", &json!({"name": "Level 99", "ceiling": 3.0}));
        assert!(result.is_err());
    }

    #[test]
    fn level_above_by_index() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
            doc.arch.levels.push(Level { index: 1, name: "Level 2".into(), elevation: 2.7, ..Default::default() });
        }
        s.execute("level", &json!({"above": 0})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 3);
        // Above Level 1 (index 0), so elevation = 0.0 + 2.7 = 2.7
        assert!((arch.levels[1].elevation - 2.7).abs() < 1e-9);
    }

    #[test]
    fn level_below_by_index() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
            doc.arch.levels.push(Level { index: 1, name: "Level 2".into(), elevation: 2.7, ..Default::default() });
        }
        s.execute("level", &json!({"below": 1})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 3);
        // Below Level 2 (index 1), so elevation = 2.7 - 2.7 = 0.0
        assert!((arch.levels[1].elevation - 0.0).abs() < 1e-9);
    }

    #[test]
    fn level_rejects_infinite_ceiling() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let mut map = serde_json::Map::new();
        map.insert("name".to_string(), Value::from("Level 1"));
        map.insert("ceiling".to_string(), Value::from(f64::INFINITY));
        let result = s.execute("level", &Value::Object(map));
        assert!(result.is_err());
    }

    #[test]
    fn level_rejects_infinite_structure() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        let mut map = serde_json::Map::new();
        map.insert("name".to_string(), Value::from("Level 1"));
        map.insert("structure".to_string(), Value::from(f64::INFINITY));
        let result = s.execute("level", &Value::Object(map));
        assert!(result.is_err());
    }

    #[test]
    fn level_edit_no_changes_succeeds() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        // Edit with just the name, no ceiling or structure — should succeed as a no-op
        let result = s.execute("level", &json!({"name": "Level 1"}));
        assert!(result.is_ok());
    }

    #[test]
    fn level_below_multiple_times() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
        }
        s.execute("level", &json!({"below": 0})).unwrap();
        s.execute("level", &json!({"below": 0})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 3);
        // Elevations: -5.4, -2.7, 0.0
        assert!((arch.levels[0].elevation - (-5.4)).abs() < 1e-9);
        assert!((arch.levels[1].elevation - (-2.7)).abs() < 1e-9);
        assert!((arch.levels[2].elevation - 0.0).abs() < 1e-9);
    }

    #[test]
    fn level_above_custom_height_level() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            // Level with custom ceiling 3.0 and structure 0.5 -> floor_to_floor = 3.5
            doc.arch.levels.push(Level { name: "Level 1".into(), ceiling_height: 3.0, structure: 0.5, ..Default::default() });
        }
        s.execute("level", &json!({"above": "Level 1"})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        // New level elevation should be 0.0 + 3.5 = 3.5
        assert!((arch.levels[1].elevation - 3.5).abs() < 1e-9);
    }

    #[test]
    fn level_below_renumbers_multiple_walls() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { name: "Level 1".into(), ..Default::default() });
            doc.arch.levels.push(Level { index: 1, name: "Level 2".into(), elevation: 2.7, ..Default::default() });
            // Wall on level 0
            doc.arch.walls.push(Wall {
                start: Vec2::new(0.0, 0.0),
                end: Vec2::new(10.0, 0.0),
                base_level: 0,
                to_ceiling: true,
                ..Default::default()
            });
            // Wall on level 1
            doc.arch.walls.push(Wall {
                start: Vec2::new(0.0, 10.0),
                end: Vec2::new(10.0, 10.0),
                base_level: 1,
                to_ceiling: true,
                ..Default::default()
            });
        }
        s.execute("level", &json!({"below": 0})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        // Both walls should be incremented
        assert_eq!(arch.walls[0].base_level, 1);
        assert_eq!(arch.walls[1].base_level, 2);
    }

    #[test]
    fn level_above_empty_levels_errors() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
        }
        let result = s.execute("level", &json!({"above": 0}));
        assert!(result.is_ok());
        assert_eq!(s.doc().unwrap().arch.levels.len(), 2);
    }

    #[test]
    fn level_below_empty_levels_errors() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
        }
        let result = s.execute("level", &json!({"below": 0}));
        assert!(result.is_ok());
        assert_eq!(s.doc().unwrap().arch.levels.len(), 2);
    }

    #[test]
    fn level_show_sets_the_plan_level() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { index: 0, name: "Level 1".into(), ..Default::default() });
            doc.arch.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ..Default::default() });
        }

        let result = s.execute("level.show", &json!({ "level": "Upper" })).unwrap();
        assert_eq!(result["shown"], 1);
        assert_eq!(s.doc().unwrap().arch.plan_level, Some(1));

        s.execute("level.show", &json!({ "level": "all" })).unwrap();
        assert_eq!(s.doc().unwrap().arch.plan_level, None);
    }

    #[test]
    fn level_takes_a_free_elevation() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { index: 0, name: "Level 1".into(), elevation: 0.0, ..Default::default() });
        }

        let result = s.execute("level", &json!({"name":"Entry","elevation":1.35,"kind":"landing"})).unwrap();
        assert_eq!(result["index"], 1);
        assert_eq!(result["name"], "Entry");
        assert_eq!(result["elevation"], 1.35);
        assert_eq!(result["kind"], "landing");

        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        assert_eq!(arch.levels[1].index, 1);
        assert_eq!(arch.levels[1].name, "Entry");
        assert!((arch.levels[1].elevation - 1.35).abs() < 1e-9);
        assert_eq!(arch.levels[1].kind, cadcraft_doc::arch::LevelKind::Landing);

        s.execute("level", &json!({"name":"Entry 2","elevation":1.35})).unwrap();
        let err = s.execute("level", &json!({"name":"Entry","elevation":1.35}));
        assert!(err.is_err());
    }

    #[test]
    fn level_edit_moves_a_level() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { index: 0, name: "Level 1".into(), elevation: 0.0, ..Default::default() });
            doc.arch.levels.push(Level { index: 1, name: "Entry".into(), elevation: 1.35, ..Default::default() });
        }

        s.execute("level.edit", &json!({"level":"Entry","elevation":1.4})).unwrap();
        let doc = s.doc().unwrap();
        assert!((doc.arch.levels[1].elevation - 1.4).abs() < 1e-9);

        s.execute("level.edit", &json!({"level":0,"name":"Lower"})).unwrap();
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.levels[0].name, "Lower");

        s.execute("level.edit", &json!({"level":"Lower","name":"Lower"})).unwrap();
        let err = s.execute("level.edit", &json!({"level":"Lower","name":"Entry"}));
        assert!(err.is_err());
    }

    #[test]
    fn a_new_drawing_has_level_zero() {
        let mut s = Session::new();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
        }
        assert!(s.doc().unwrap().arch.levels.is_empty());
        s.execute("level", &json!({"name":"Main","elevation":2.7})).unwrap();
        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        assert_eq!(arch.levels[0].index, 0);
        assert_eq!(arch.levels[0].name, "Level 1");
        assert!((arch.levels[0].elevation - 0.0).abs() < 1e-9);
        assert_eq!(arch.levels[1].index, 1);
        assert_eq!(arch.levels[1].name, "Main");
        assert!((arch.levels[1].elevation - 2.7).abs() < 1e-9);
    }

    #[test]
    fn level_edit_refuses_bad_values_without_an_undo_step() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { index: 0, name: "Level 1".into(), elevation: 0.0, ..Default::default() });
        }

        for params in [
            json!({"level":9,"elevation":1.0}),
            json!({"level":0,"ceiling":-2.0}),
            json!({"level":0,"ceiling":7.0}),
            json!({"level":0,"structure":0.0}),
            json!({"level":0,"kind":"attic"}),
            json!({"level":0,"elevation":"1.5"}),
        ] {
            let before = s.state().unwrap().undo.len();
            let result = s.execute("level.edit", &params);
            assert!(result.is_err());
            assert_eq!(s.state().unwrap().undo.len(), before);
        }
    }

    #[test]
    fn level_free_elevation_is_refused_with_above() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { index: 0, name: "Level 1".into(), elevation: 0.0, ..Default::default() });
        }

        let result = s.execute("level", &json!({"above":0,"elevation":5.0}));
        assert!(result.is_err());
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.levels.len(), 1);
    }

    #[test]
    fn a_missing_level_is_refused() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { index: 0, name: "Level 1".into(), ..Default::default() });
        }

        let result = s.execute("level.show", &json!({ "level": "Attic" }));
        assert!(result.is_err());
    }

    #[test]
    fn level_free_elevation_with_below_is_refused() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { index: 0, name: "Level 1".into(), elevation: 0.0, ..Default::default() });
        }

        let result = s.execute("level", &json!({"below":0,"elevation":5.0}));
        assert!(result.is_err());
        let doc = s.doc().unwrap();
        assert_eq!(doc.arch.levels.len(), 1);
    }

    #[test]
    fn level_edit_rejects_nan_elevation() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { index: 0, name: "Level 1".into(), elevation: 0.0, ..Default::default() });
        }

        let mut map = serde_json::Map::new();
        map.insert("level".to_string(), Value::from(0));
        map.insert("elevation".to_string(), Value::from(f64::NAN));
        let result = s.execute("level.edit", &Value::Object(map));
        assert!(result.is_err());
    }

    #[test]
    fn level_free_elevation_auto_name() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { index: 0, name: "Level 1".into(), elevation: 0.0, ..Default::default() });
        }

        let result = s.execute("level", &json!({"elevation":1.5})).unwrap();
        assert_eq!(result["index"], 1);
        assert_eq!(result["name"], "Level 2");
        assert_eq!(result["elevation"], 1.5);
        assert_eq!(result["kind"], "floor");

        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        assert_eq!(arch.levels[1].name, "Level 2");
        assert!((arch.levels[1].elevation - 1.5).abs() < 1e-9);
    }

    #[test]
    fn level_free_elevation_negative() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { index: 0, name: "Level 1".into(), elevation: 0.0, ..Default::default() });
        }

        let result = s.execute("level", &json!({"name":"Basement","elevation":-1.2})).unwrap();
        assert_eq!(result["index"], 1);
        assert_eq!(result["name"], "Basement");
        assert_eq!(result["elevation"], -1.2);

        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        assert_eq!(arch.levels[1].name, "Basement");
        assert!((arch.levels[1].elevation - (-1.2)).abs() < 1e-9);
    }

    #[test]
    fn level_free_elevation_with_ceiling_and_structure() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { index: 0, name: "Level 1".into(), elevation: 0.0, ..Default::default() });
        }

        let result = s.execute("level", &json!({"name":"Entry","elevation":1.35,"ceiling":2.2,"structure":0.2})).unwrap();
        assert_eq!(result["index"], 1);
        assert_eq!(result["name"], "Entry");
        assert_eq!(result["elevation"], 1.35);

        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        assert_eq!(arch.levels[1].name, "Entry");
        assert!((arch.levels[1].elevation - 1.35).abs() < 1e-9);
        assert!((arch.levels[1].ceiling_height - 2.2).abs() < 1e-9);
        assert!((arch.levels[1].structure - 0.2).abs() < 1e-9);
    }

    #[test]
    fn level_free_elevation_with_index_is_ignored() {
        let mut s = setup_session();
        {
            let doc = s.doc_mut().unwrap();
            doc.arch.levels.clear();
            doc.arch.levels.push(Level { index: 0, name: "Level 1".into(), elevation: 0.0, ..Default::default() });
        }

        let result = s.execute("level", &json!({"index":0,"elevation":1.5})).unwrap();
        assert_eq!(result["index"], 1);
        assert_eq!(result["elevation"], 1.5);

        let doc = s.doc().unwrap();
        let arch = &doc.arch;
        assert_eq!(arch.levels.len(), 2);
        // Level 0 is unchanged
        assert_eq!(arch.levels[0].name, "Level 1");
        assert!((arch.levels[0].elevation - 0.0).abs() < 1e-9);
        // Level 1 is the new level
        assert!((arch.levels[1].elevation - 1.5).abs() < 1e-9);
    }

    /// A 10 x 8 house with room r0 (0.1..9.9 x 0.1..2.95) under a 6/12 gable whose underside is
    /// 2.5 m along y = 0.1.
    fn gabled_house() -> Session {
        let mut s = Session::new();
        s.execute("level.edit", &json!({"level": 0, "ceiling": 2.4})).ok();
        s.execute("wall", &json!({"points": [[0, 0], [10, 0], [10, 8], [0, 8], [0, 0]], "thickness": 0.2, "height": 2.4, "exterior": true})).unwrap();
        s.execute("room", &json!({"points": [[0.1, 0.1], [9.9, 0.1], [9.9, 2.95], [0.1, 2.95], [0.1, 0.1]]})).unwrap();
        s.execute(
            "roofauto",
            &json!({"pitchRise": 6, "pitchRun": 12, "walls": [{"wall": "w1", "directive": "gable"}, {"wall": "w3", "directive": "gable"}]}),
        )
        .unwrap();
        s
    }

    fn ground_ceiling(s: &Session) -> f64 {
        s.doc().unwrap().arch.levels[0].ceiling_height
    }

    #[test]
    fn level_edit_refuses_a_ceiling_above_the_roof() {
        let mut s = gabled_house();
        let e = s.execute("level.edit", &json!({"level": 0, "ceiling": 2.6})).unwrap_err().to_string();
        assert!(e.contains("room r") && e.contains("roof underside"), "{e}");
        assert!((ground_ceiling(&s) - 2.4).abs() < 1e-12);
        s.execute("level.edit", &json!({"level": 0, "ceiling": 2.45})).unwrap();
        assert!((ground_ceiling(&s) - 2.45).abs() < 1e-12);
    }

    #[test]
    fn level_command_edit_refuses_a_ceiling_above_the_roof() {
        let mut s = gabled_house();
        let e = s.execute("level", &json!({"index": 0, "ceiling": 2.6})).unwrap_err().to_string();
        assert!(e.contains("room r") && e.contains("roof underside"), "{e}");
        assert!((ground_ceiling(&s) - 2.4).abs() < 1e-12);
        let e = s.execute("level", &json!({"name": "Level 1", "ceiling": 2.6})).unwrap_err().to_string();
        assert!(e.contains("roof underside"), "{e}");
        assert!((ground_ceiling(&s) - 2.4).abs() < 1e-12);
    }

    /// A level ceiling edit is not refused for rooms that have their own ceiling height.
    #[test]
    fn level_ceiling_guard_skips_rooms_with_own_height() {
        let mut s = gabled_house();
        // Give room r0 its own ceiling height (2.45), so the level guard skips it.
        s.execute("room", &json!({"id": "r0", "ceiling": 2.45})).unwrap();
        // Now raise the level ceiling to 2.6; it should be accepted because r0 has its own height.
        s.execute("level.edit", &json!({"level": 0, "ceiling": 2.6})).unwrap();
        assert!((ground_ceiling(&s) - 2.6).abs() < 1e-12);
    }

    /// A level ceiling edit is not refused when there are no rooms on the level.
    #[test]
    fn level_ceiling_guard_with_no_rooms() {
        let mut s = Session::new();
        s.execute("level.edit", &json!({"level": 0, "ceiling": 2.4})).ok();
        // No rooms on the level; raising the ceiling should be accepted.
        s.execute("level.edit", &json!({"level": 0, "ceiling": 3.0})).unwrap();
        let doc = s.doc().unwrap();
        assert!((doc.arch.levels[0].ceiling_height - 3.0).abs() < 1e-12);
    }

    /// Raising the level ceiling to exactly the underside is accepted (touching is allowed).
    #[test]
    fn level_ceiling_at_underside_is_accepted() {
        let mut s = gabled_house();
        // The underside at y = 0.1 is 2.5 m. Raise the level ceiling to exactly 2.5.
        s.execute("level.edit", &json!({"level": 0, "ceiling": 2.5})).unwrap();
        assert!((ground_ceiling(&s) - 2.5).abs() < 1e-12);
    }

    #[test]
    fn level_ceiling_lowering_is_never_refused() {
        let mut s = gabled_house();
        s.execute("level.edit", &json!({"level": 0, "ceiling": 2.2})).unwrap();
        s.execute("level", &json!({"index": 0, "ceiling": 2.2})).unwrap();
        assert!((ground_ceiling(&s) - 2.2).abs() < 1e-12);
        // A vaulted room is never refused either.
        s.execute("room", &json!({"id": "r0", "flatCeiling": false})).unwrap();
        s.execute("level.edit", &json!({"level": 0, "ceiling": 3.0})).unwrap();
        assert!((ground_ceiling(&s) - 3.0).abs() < 1e-12);
    }

    #[test]
    fn level_show_activates_view_by_name() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Upper", "elevation": 2.7 })).unwrap();
        s.execute("planview", &json!({ "name": "Upper Plan", "level": 1, "open": false })).unwrap();

        let r = s.execute("level.show", &json!({ "level": "Upper" })).unwrap();
        assert_eq!(r["planView"], "Upper Plan");
        assert_eq!(s.doc().unwrap().arch.active_plan_view.as_deref(), Some("Upper Plan"));
    }

    #[test]
    fn level_show_creates_view_if_none_exists() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Attic", "elevation": 5.4 })).unwrap();

        let r = s.execute("level.show", &json!({ "level": "Attic" })).unwrap();
        assert_eq!(r["planView"], "Attic");
        assert_eq!(s.doc().unwrap().arch.active_plan_view.as_deref(), Some("Attic"));
        assert!(s.doc().unwrap().arch.plan_view("Attic").is_some());
    }

    #[test]
    fn level_show_keep_view_true_does_not_change_active_view() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Upper", "elevation": 2.7 })).unwrap();
        s.execute("planview", &json!({ "name": "Main View", "level": 0 })).unwrap();
        s.execute("planview", &json!({ "name": "Upper View", "level": 1 })).unwrap();

        // Main View is active
        assert_eq!(s.doc().unwrap().arch.active_plan_view.as_deref(), Some("Upper View"));

        s.execute("level.show", &json!({ "level": 0, "keepView": true })).unwrap();

        // Active view should remain Upper View
        assert_eq!(s.doc().unwrap().arch.active_plan_view.as_deref(), Some("Upper View"));
        // But plan_level should change
        assert_eq!(s.doc().unwrap().arch.plan_level, Some(0));
    }

    fn session_with_house() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({ "points": [[0, 0], [10, 0]], "thickness": 0.2 })).unwrap();
        s.execute("wall", &json!({ "points": [[10, 0], [10, 8]], "thickness": 0.2 })).unwrap();
        s.execute("wall", &json!({ "points": [[10, 8], [0, 8]], "thickness": 0.2 })).unwrap();
        s.execute("wall", &json!({ "points": [[0, 8], [0, 0]], "thickness": 0.2 })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s
    }

    #[test]
    fn level_show_invalid_level_errors() {
        let mut s = session_with_house();
        let err = s.execute("level.show", &json!({ "level": "NonExistent" })).unwrap_err();
        assert!(err.to_string().contains("no level named"));

        let err = s.execute("level.show", &json!({ "level": 99 })).unwrap_err();
        assert!(err.to_string().contains("no level index"));
    }

    #[test]
    fn level_show_activates_view_for_level_with_no_existing_views() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Attic", "elevation": 5.4 })).unwrap();

        // No views exist for Attic yet.
        let r = s.execute("level.show", &json!({ "level": "Attic" })).unwrap();

        assert_eq!(r["planView"], "Attic");
        assert_eq!(s.doc().unwrap().arch.active_plan_view.as_deref(), Some("Attic"));
        assert!(s.doc().unwrap().arch.plan_view("Attic").is_some());
        assert!(s.doc().unwrap().arch.open_plan_views.iter().any(|n| n == "Attic"));
    }

    #[test]
    fn level_show_keep_view_true_preserves_active_view_when_switching_levels() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Upper", "elevation": 2.7 })).unwrap();

        // Create views for both levels
        s.execute("planview", &json!({ "name": "Main View", "level": 0 })).unwrap();
        s.execute("planview", &json!({ "name": "Upper View", "level": 1 })).unwrap();

        // Main View is active initially (created last with open=true default)
        assert_eq!(s.doc().unwrap().arch.active_plan_view.as_deref(), Some("Upper View"));

        // Show Level 0 but keep view
        s.execute("level.show", &json!({ "level": 0, "keepView": true })).unwrap();

        // Active view should remain Upper View
        assert_eq!(s.doc().unwrap().arch.active_plan_view.as_deref(), Some("Upper View"));
        // But plan_level should change to 0
        assert_eq!(s.doc().unwrap().arch.plan_level, Some(0));
    }

    #[test]
    fn level_show_activates_view_for_level_with_multiple_views() {
        let mut s = session_with_house();
        s.execute("level", &json!({ "name": "Upper", "elevation": 2.7 })).unwrap();

        // Create two views for level 1
        s.execute("planview", &json!({ "name": "Upper A", "level": 1, "open": false })).unwrap();
        s.execute("planview", &json!({ "name": "Upper B", "level": 1, "open": true })).unwrap();

        // Upper B is active
        assert_eq!(s.doc().unwrap().arch.active_plan_view.as_deref(), Some("Upper B"));

        // Switch to level 0
        s.execute("level.show", &json!({ "level": 0 })).unwrap();

        // Switch back to level 1. Should activate Upper B (the open one) or create a new one if none open?
        // The logic in activate_view_for_level prefers open views.
        let r = s.execute("level.show", &json!({ "level": 1 })).unwrap();

        assert_eq!(r["planView"], "Upper B");
        assert_eq!(s.doc().unwrap().arch.active_plan_view.as_deref(), Some("Upper B"));
    }
}

#[cfg(test)]
mod step_tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn up_and_down_go_by_height_and_stop_at_the_ends() {
        let mut s = Session::new();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        s.execute("level", &json!({ "below": 0 })).unwrap();
        let shown = |s: &Session| {
            let m = &s.doc().unwrap().arch;
            m.plan_level.and_then(|i| m.level(i)).map(|l| l.elevation)
        };
        s.execute("level.show", &json!({ "level": "all" })).unwrap();
        s.execute("level.up", &json!({})).unwrap();
        assert_eq!(shown(&s), Some(0.0), "from every level to the ground level");
        s.execute("level.up", &json!({})).unwrap();
        let top = shown(&s).unwrap();
        assert!(top > 0.0);
        let before = s.doc().unwrap().clone();
        s.execute("level.up", &json!({})).unwrap();
        assert_eq!(shown(&s), Some(top));
        assert_eq!(s.doc().unwrap().arch, before.arch);
        s.execute("level.down", &json!({})).unwrap();
        s.execute("level.down", &json!({})).unwrap();
        assert!(shown(&s).unwrap() < 0.0);
        s.execute("level.down", &json!({})).unwrap();
        assert!(shown(&s).unwrap() < 0.0);
    }

    #[test]
    fn a_drawing_without_levels_has_nowhere_to_go() {
        let mut s = Session::new();
        s.doc_mut().unwrap().arch.levels.clear();
        assert_eq!(next_level(&s.doc().unwrap().arch, true), None);
        assert!(s.execute("level.down", &json!({})).is_ok());
    }
}

#[cfg(test)]
mod delete_tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use cadcraft_doc::arch::{ArchModel, RoofPlane};

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    fn arch(s: &Session) -> ArchModel {
        s.doc().unwrap().arch.clone()
    }

    /// Three floors 2.7 m apart, each with four walls, a window, a room and a cabinet; a stair
    /// between each two, dimensions on each and a roof on the top one.
    fn tower() -> Session {
        let mut s = Session::new();
        run(&mut s, "level", json!({ "above": 0 }));
        run(&mut s, "level", json!({ "above": 1 }));
        for l in 0..3 {
            run(
                &mut s,
                "wall",
                json!({ "points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2, "exterior": true, "level": l }),
            );
            run(&mut s, "window", json!({ "wall": format!("w{}", l * 4), "offset": 2.0, "width": 1.0, "height": 1.2 }));
            run(&mut s, "cabinet", json!({ "kind": "base", "wall": format!("w{}", l * 4 + 2), "offset": 2.0, "width": 0.6 }));
        }
        run(&mut s, "roomdetect", json!({}));
        for l in 0..2 {
            run(&mut s, "stair", json!({ "start": [2, 4], "direction": 0.0, "fromLevel": l, "toLevel": l + 1 }));
        }
        run(&mut s, "roofauto", json!({ "level": 2 }));
        for l in 0..3 {
            run(&mut s, "dimauto", json!({ "level": l }));
        }
        s
    }

    fn on_level(m: &ArchModel, l: u32) -> (usize, usize, usize) {
        let (w, r, c) = (m.walls.iter().filter(|w| w.base_level == l), m.rooms.iter().filter(|r| r.level == l), &m.cabinets);
        (w.count(), r.count(), c.iter().filter(|c| c.level == l).count())
    }

    #[test]
    fn a_middle_floor_goes_with_everything_on_it_and_the_ones_above_come_down() {
        let mut s = tower();
        let (was, entities) = (arch(&s), s.doc().unwrap().model.iter().count());
        let eave = |m: &ArchModel| m.roofs[0].planes.iter().map(|p: &RoofPlane| p.eave_z).fold(f64::NAN, f64::min);
        let r = run(&mut s, "level.delete", json!({ "level": 1 }));
        assert_eq!(r["deleted"], "Level 2");
        assert!((r["lowered"].as_f64().unwrap() - 2.7).abs() < 1e-9);
        let mut m = arch(&s);
        let levels: Vec<_> = m.levels.iter().map(|l| (l.index, l.name.as_str(), (l.elevation * 10.0).round())).collect();
        assert_eq!(levels, [(0, "Level 1", 0.0), (1, "Level 3", 27.0)]);
        assert_eq!((m.walls.len(), m.openings.len(), m.cabinets.len(), m.auto_dims.len()), (8, 2, 2, 2));
        assert!(m.stairs.is_empty() && m.railings.is_empty(), "both stairs reached the floor");
        assert!(m.rooms.iter().all(|r| r.holes.is_empty() && r.level < 2), "no well is left open");
        assert_eq!((on_level(&m, 0), on_level(&m, 1)), ((4, 1, 1), (4, 1, 1)));
        assert!((eave(&was) - eave(&m) - 2.7).abs() < 1e-9, "the roof comes down with its floor");
        assert!(s.doc().unwrap().model.iter().count() < entities, "the floor's dimensions are gone");
        assert_eq!(m.validate(), Vec::<String>::new());
        run(&mut s, "undo", json!({}));
        assert_eq!(arch(&s), was, "one undo step");
    }

    #[test]
    fn the_shown_floor_is_the_one_deleted_and_the_one_below_is_shown() {
        let mut s = tower();
        assert!(s.execute("level.delete", &json!({})).is_err(), "all levels are shown: say which");
        run(&mut s, "level.show", json!({ "level": 2 }));
        let r = run(&mut s, "level.delete", json!({}));
        assert_eq!((r["deleted"].as_str(), r["lowered"].as_f64()), (Some("Level 3"), Some(0.0)));
        let m = arch(&s);
        assert_eq!((m.plan_level, m.levels.len(), m.roofs.len(), m.stairs.len()), (Some(1), 2, 0, 1));
    }

    #[test]
    fn a_basement_leaves_the_house_where_it_is_and_the_last_floor_leaves_an_empty_one() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({ "points": [[0, 0], [5, 0]] }));
        run(&mut s, "level", json!({ "below": 0 }));
        run(&mut s, "wall", json!({ "points": [[0, 0], [5, 0]], "level": 0 }));
        run(&mut s, "level.delete", json!({ "level": "Basement" }));
        let m = arch(&s);
        assert_eq!((m.levels.len(), m.levels[0].elevation, m.walls.len(), m.walls[0].base_level), (1, 0.0, 1, 0));
        run(&mut s, "level.delete", json!({}));
        let m = arch(&s);
        assert!(m.walls.is_empty());
        assert_eq!((m.levels.len(), m.levels[0].index, m.levels[0].elevation), (1, 0, 0.0));
    }

    #[test]
    fn a_wall_through_the_floor_loses_that_stretch() {
        let mut s = Session::new();
        run(&mut s, "level", json!({ "above": 0 }));
        run(&mut s, "level", json!({ "above": 1 }));
        run(&mut s, "wall", json!({ "points": [[0, 0], [10, 0]], "level": 0, "topLevel": 2 }));
        run(&mut s, "wall", json!({ "points": [[0, 5], [10, 5]], "level": 0, "topLevel": 1 }));
        for (offset, sill) in [(1.0, 0.9), (4.0, 3.6), (7.0, 6.3)] {
            run(&mut s, "window", json!({ "wall": "w0", "offset": offset, "width": 1.0, "height": 1.0, "sill": sill }));
        }
        run(&mut s, "level.delete", json!({ "level": 1 }));
        let mut m = arch(&s);
        assert_eq!((m.walls[0].top_level, m.walls[1].top_level), (Some(1), None));
        assert!((m.walls[0].height - 5.1).abs() < 1e-9 && (m.walls[1].height - 2.4).abs() < 1e-9);
        let sills: Vec<f64> = m.openings.iter().map(|o| (o.sill * 10.0).round() / 10.0).collect();
        assert_eq!(sills, [0.9, 3.6], "the middle window goes and the top one comes down");
        assert_eq!(m.openings[1].offset, 7.0);
        assert_eq!(m.validate(), Vec::<String>::new());
    }

    #[test]
    fn the_level_below_is_shown_whichever_tabs_are_open() {
        let mut s = tower();
        for l in [0, 2, 1] {
            run(&mut s, "level.show", json!({ "level": l }));
        }
        run(&mut s, "level.delete", json!({}));
        assert_eq!(arch(&s).plan_level, Some(0));
        run(&mut s, "level.show", json!({ "level": 1 }));
        run(&mut s, "level.delete", json!({ "level": 0 }));
        assert_eq!(arch(&s).plan_level, Some(0), "the shown floor is still shown under its new number");
    }

    #[test]
    fn a_landing_neither_sets_the_drop_nor_takes_windows_with_it() {
        let mut s = Session::new();
        for (name, z, kind) in [("Two", 2.7, "floor"), ("Three", 5.4, "floor"), ("Half", 4.05, "landing")] {
            run(&mut s, "level", json!({ "name": name, "elevation": z, "kind": kind }));
        }
        run(&mut s, "wall", json!({ "points": [[0, 0], [10, 0]], "level": 0, "topLevel": 2 }));
        run(&mut s, "wall", json!({ "points": [[0, 5], [10, 5]], "level": 0, "height": 7.0 }));
        run(&mut s, "window", json!({ "wall": "w0", "offset": 2.0, "width": 1.0, "height": 1.2, "sill": 4.2 }));
        let was = arch(&s);
        run(&mut s, "level.delete", json!({ "level": "Half" }));
        assert_eq!((arch(&s).openings, arch(&s).walls), (was.openings, was.walls), "nothing of the wall went");
        run(&mut s, "undo", json!({}));
        run(&mut s, "level.delete", json!({ "level": "Two" }));
        let m = arch(&s);
        let z: Vec<_> = m.levels.iter().map(|l| (l.elevation * 100.0).round()).collect();
        assert_eq!(z, [0.0, 270.0, 135.0], "the top floor comes down a whole floor and the landing with it");
        assert!((m.walls[1].height - 4.3).abs() < 1e-9, "a tall wall loses the floor's height");
    }

    #[test]
    fn cameras_in_rooms_follow_their_floor() {
        let mut s = tower();
        for (name, z) in [("low", 1.6), ("mid", 4.3), ("top", 7.0)] {
            run(&mut s, "camera", json!({ "save": name, "kind": "full", "eye": [5, 4], "eyeHeight": z, "target": [5, 7, z] }));
        }
        run(&mut s, "camera", json!({ "save": "out", "kind": "full", "eye": [50, 4], "eyeHeight": 7.0, "target": [5, 4, 3] }));
        run(&mut s, "level.delete", json!({ "level": 1 }));
        let heights: Vec<_> = arch(&s).cameras.iter().map(|c| (c.name.clone(), (c.eye_height.unwrap() * 10.0).round())).collect();
        assert_eq!(heights, [("low".to_string(), 16.0), ("top".to_string(), 43.0), ("out".to_string(), 70.0)]);
    }

    #[test]
    fn the_tool_asks_first() {
        let mut s = tower();
        run(&mut s, "level.show", json!({ "level": 1 }));
        for (answer, left) in [("No", 3), ("Yes", 2)] {
            s.start("level.delete").unwrap();
            assert_eq!(s.current_prompt().unwrap().message, "Delete \"Level 2\" and everything on it?");
            s.input(Input::Keyword(answer.into())).unwrap();
            assert!(s.current_prompt().is_none());
            assert_eq!(arch(&s).levels.len(), left, "{answer}");
        }
        run(&mut s, "level.show", json!({ "level": "all" }));
        s.start("level.delete").unwrap();
        s.input(Input::Keyword("Level 3".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(arch(&s).levels.len(), 2, "Enter is No");
    }
}
