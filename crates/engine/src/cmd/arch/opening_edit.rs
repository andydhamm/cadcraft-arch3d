use cadcraft_arch::opening::{project_to_wall, validate_placement};
use cadcraft_doc::ArchId;
use cadcraft_doc::arch::{Grille, Opening, OpeningKind, OpeningTop, Swing, opening_label};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, bad, size_param, str_param};
use crate::grips::{ArchTarget, arch_id_from_handle};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Session};

fn parse_opening_id(s: &str) -> Result<ArchId, String> {
    let s = s.trim();
    let bytes = s.as_bytes();
    if bytes.len() < 2 || (bytes[0] != b'o' && bytes[0] != b'O') {
        return Err("opening id must be like `o0`".to_string());
    }
    let digits = &s[1..];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("opening id `{s}` is not of the form `o<n>`"));
    }
    let n = digits.parse::<u32>().map_err(|_| format!("opening id `{s}` is not a valid `o<n>`"))?;
    Ok(ArchId(n))
}

fn valid_style_list(kind: OpeningKind) -> &'static [&'static str] {
    crate::cmd::arch::opening::valid_styles(kind)
}

fn run_opening_edit(s: &mut Session, p: &Value) -> Result<Value, crate::EngineError> {
    const CMD: &str = "opening.edit";

    let id_value = p.get("id").and_then(Value::as_str).ok_or_else(|| bad(CMD, "`id` (string opening label) is required"))?;
    let id = parse_opening_id(id_value).map_err(|e| bad(CMD, e))?;

    let any_change = ["width", "height", "sill", "swing", "style", "grille"].iter().any(|k| p.get(k).is_some_and(|v| !v.is_null()));
    if !any_change {
        return Err(bad(CMD, "`width`, `height`, `sill`, `swing`, `style` or `grille` is required"));
    }

    let mut edited = {
        let d = s.doc()?;
        let idx = d.arch.opening_index(id).ok_or_else(|| bad(CMD, format!("unknown opening `{id_value}`")))?;
        let base = d.arch.openings.get(idx).cloned().ok_or_else(|| bad(CMD, format!("unknown opening `{id_value}`")))?;

        let width_before = base.width;
        let height_before = base.height;
        let width = match p.get("width") {
            None | Some(Value::Null) => width_before,
            Some(_) => size_param(CMD, p, "width", false)?.ok_or_else(|| bad(CMD, "`width` must be positive"))?,
        };
        let height = match p.get("height") {
            None | Some(Value::Null) => height_before,
            Some(_) => size_param(CMD, p, "height", false)?.ok_or_else(|| bad(CMD, "`height` must be positive"))?,
        };
        let sill = match p.get("sill") {
            None | Some(Value::Null) => base.sill,
            Some(_) => size_param(CMD, p, "sill", true)?.ok_or_else(|| bad(CMD, "`sill` must be zero or positive"))?,
        };

        let mut edited = base;
        edited.width = width;
        edited.height = height;
        edited.sill = sill;

        if let Some(raw) = str_param(p, "style") {
            let lower = raw.trim().to_ascii_lowercase();
            let valid = valid_style_list(edited.kind);
            if !valid.iter().any(|item| *item == lower) {
                return Err(bad(CMD, format!("`style` must be one of {} for {:?}; got `{raw}`", valid.join(", "), edited.kind)));
            }
            edited.style = lower;
        }

        if let Some(raw) = str_param(p, "swing") {
            let lower = raw.trim().to_ascii_lowercase();
            edited.swing = match lower.as_str() {
                "in" => Swing::In,
                "out" => Swing::Out,
                _ => return Err(bad(CMD, format!("`swing` must be `in` or `out`; got `{raw}`"))),
            };
        }

        if let Some(v) = p.get("grille").filter(|v| !v.is_null()) {
            let grille = match v {
                Value::Object(obj) => {
                    let across = obj
                        .get("across")
                        .and_then(Value::as_u64)
                        .filter(|n| *n > 0 && *n <= u64::from(cadcraft_doc::arch::MAX_GRILLE_LITES))
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| bad(CMD, "`grille.across` must be an integer in 1..=64"))?;
                    let down = obj
                        .get("down")
                        .and_then(Value::as_u64)
                        .filter(|n| *n > 0 && *n <= u64::from(cadcraft_doc::arch::MAX_GRILLE_LITES))
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| bad(CMD, "`grille.down` must be an integer in 1..=64"))?;
                    let top_only = match obj.get("part").unwrap_or(&Value::String("whole".into())).as_str() {
                        Some("whole") | None => false,
                        Some("top") => true,
                        Some(_) => return Err(bad(CMD, "`grille.part` must be `whole` or `top`")),
                    };
                    Some(Grille { across, down, top_only, ..Default::default() })
                }
                Value::String(raw) => {
                    let lower = raw.trim().to_ascii_lowercase();
                    match lower.as_str() {
                        "plain" | "none" => None,
                        _ => return Err(bad(CMD, "`grille` must be null, an object like {\"across\":3,\"down\":3,\"part\":\"whole\"} or plain")),
                    }
                }
                _ => return Err(bad(CMD, "`grille` must be an object with across/down/part or null")),
            };
            edited.grille = grille;
        }

        let width_changed = (edited.width - width_before).abs() > 1e-9;
        let height_changed = (edited.height - height_before).abs() > 1e-9;
        if width_changed || height_changed {
            edited.rough_width = edited.width + 0.12;
            edited.rough_height = edited.height + 0.12;
        }

        let host = edited.host;
        let check_h = cadcraft_arch::opening::check_height(&d.arch, &edited);
        validate_placement(&d.arch, host, edited.offset, edited.width, edited.sill, check_h, edited.kind, &edited.style, Some(id))
            .map_err(|e| bad(CMD, e.to_string()))?;

        edited
    };

    let response = json!({
        "opening": opening_label(id),
        "width": edited.width,
        "height": edited.height,
        "sill": edited.sill,
        "style": edited.style,
        "swing": match edited.swing {
            Swing::In => "in",
            Swing::Out => "out",
        },
    });

    let mut d = s.doc_mut()?;
    let idx = d.arch.opening_index(id).ok_or_else(|| bad(CMD, format!("unknown opening `{id_value}`")))?;
    if let Some(opening) = d.arch.openings.get_mut(idx) {
        *opening = edited;
    }
    d.touch_arch();

    let mut out = response.as_object().cloned().unwrap_or_default();
    out.insert("revision".to_string(), serde_json::Value::from(d.arch_revision));
    Ok(Value::Object(out))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Width,
    Height,
    Sill,
    Swing,
    Style,
    Grille,
}

#[derive(Default)]
struct OpeningEditM {
    target: Option<ArchId>,
    field: Option<Field>,
}

impl OpeningEditM {
    fn resolve_selection(s: &Session) -> Option<ArchId> {
        let mut ids = s.selection().into_iter().filter_map(|h| match arch_id_from_handle(h) {
            Some(ArchTarget::Opening(id)) => Some(id),
            _ => None,
        });
        let first = ids.next()?;
        if ids.next().is_none() { Some(first) } else { None }
    }

    fn pick_opening(s: &Session, pt: Vec2) -> Option<ArchId> {
        let d = s.doc().ok()?;
        let mut best: Option<(f64, ArchId)> = None;
        for opening in &d.arch.openings {
            let wall = d.arch.wall(opening.host)?;
            let dir = wall.end - wall.start;
            let dir_len = dir.len();
            if dir_len < 1e-9 {
                continue;
            }
            let proj = pt - wall.start;
            let along = proj.x * dir.x + proj.y * dir.y;
            let denom = dir_len * dir_len;
            let center = wall.start + dir * (along / denom);
            let offset = (center - pt).len();
            let along_delta = ((opening.offset + opening.width / 2.0) - (along / dir_len)).abs();
            if offset <= (wall.thickness * 0.65 + 0.25) && along_delta <= opening.width.max(0.6) * 0.75 + 0.25 {
                let score = offset + along_delta;
                if best.map_or(true, |(best_score, _)| score < best_score) {
                    best = Some((score, opening.id));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    fn value_for(&self, s: &Session, field: Field) -> Option<String> {
        let id = self.target?;
        let d = s.doc().ok()?;
        let opening = d.arch.opening(id)?;
        match field {
            Field::Width => Some(format!("{}", opening.width)),
            Field::Height => Some(format!("{}", opening.height)),
            Field::Sill => Some(format!("{}", opening.sill)),
            Field::Swing => Some(match opening.swing {
                Swing::In => "in".to_string(),
                Swing::Out => "out".to_string(),
            }),
            Field::Style => Some(opening.style.clone()),
            Field::Grille => Some(
                opening
                    .grille
                    .as_ref()
                    .map(|g| format!("{{\"across\":{},\"down\":{},\"part\":\"{}\"}}", g.across, g.down, if g.top_only { "top" } else { "whole" }))
                    .unwrap_or_else(|| "plain".to_string()),
            ),
        }
    }

    fn apply_value(&mut self, s: &mut Session, field: Field, value: &str) -> Result<Step, crate::EngineError> {
        let Some(id) = self.target else {
            return Ok(Step::Continue);
        };
        let mut params = serde_json::Map::new();
        params.insert("id".to_string(), json!(opening_label(id)));
        match field {
            Field::Width => {
                let width = value.trim().parse::<f64>().map_err(|_| bad("opening.edit", "`width` must be a number"))?;
                if !width.is_finite() {
                    return Err(bad("opening.edit", "`width` must be finite"));
                }
                params.insert("width".to_string(), json!(width));
            }
            Field::Height => {
                let height = value.trim().parse::<f64>().map_err(|_| bad("opening.edit", "`height` must be a number"))?;
                if !height.is_finite() {
                    return Err(bad("opening.edit", "`height` must be finite"));
                }
                params.insert("height".to_string(), json!(height));
            }
            Field::Sill => {
                let sill = value.trim().parse::<f64>().map_err(|_| bad("opening.edit", "`sill` must be a number"))?;
                if !sill.is_finite() {
                    return Err(bad("opening.edit", "`sill` must be finite"));
                }
                params.insert("sill".to_string(), json!(sill));
            }
            Field::Swing => {
                let lower = value.trim().to_ascii_lowercase();
                if !matches!(lower.as_str(), "in" | "out") {
                    return Err(bad("opening.edit", "`swing` must be `in` or `out`"));
                }
                params.insert("swing".to_string(), json!(lower));
            }
            Field::Style => {
                let style = value.trim();
                params.insert("style".to_string(), json!(style.to_string()));
            }
            Field::Grille => {
                let raw = value.trim();
                if raw.is_empty() || raw.eq_ignore_ascii_case("plain") || raw.eq_ignore_ascii_case("none") {
                    params.insert("grille".to_string(), json!(null));
                } else if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) {
                    params.insert("grille".to_string(), v);
                } else {
                    return Err(bad("opening.edit", "`grille` must be a JSON object or `plain`"));
                }
            }
        }
        s.execute("opening.edit", &Value::Object(params)).map(|_| Step::Continue)
    }
}

impl Interactive for OpeningEditM {
    fn name(&self) -> &'static str {
        "opening.edit"
    }

    fn begin(&mut self, s: &mut Session) -> Result<Step, crate::EngineError> {
        self.target = Self::resolve_selection(s);
        Ok(Step::Continue)
    }

    fn prompt(&self, s: &Session) -> Prompt {
        if let Some(field) = self.field {
            let default = self.value_for(s, field).unwrap_or_default();
            let message = match field {
                Field::Width => "Specify width:".to_string(),
                Field::Height => "Specify height:".to_string(),
                Field::Sill => "Specify sill:".to_string(),
                Field::Swing => "Specify swing:".to_string(),
                Field::Style => "Specify style:".to_string(),
                Field::Grille => "Specify grille:".to_string(),
            };
            return Prompt::new(message, Accept::TEXT).default(default);
        }
        if let Some(id) = self.target {
            let message = format!("Edit opening {}:", opening_label(id));
            let is_window = match s.doc().ok().and_then(|d| d.arch.opening(id)) {
                None => true,
                Some(o) => o.kind == OpeningKind::Window,
            };
            let keywords: Vec<&'static str> = if is_window {
                vec!["Width", "Height", "Sill", "Swing", "Style", "Grille"]
            } else {
                vec!["Width", "Height", "Sill", "Swing", "Style"]
            };
            return Prompt::new(message, Accept::POINT).kw(&keywords);
        }
        Prompt::new("Select an opening:", Accept::POINT)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step, crate::EngineError> {
        match i {
            Input::Pick(handles) => {
                for h in &handles {
                    if let Some(ArchTarget::Opening(id)) = arch_id_from_handle(*h) {
                        self.target = Some(id);
                        return Ok(Step::Continue);
                    }
                }
                Ok(Step::Continue)
            }
            Input::Point(pt) if self.target.is_none() => {
                self.target = Self::pick_opening(s, pt);
                Ok(Step::Continue)
            }
            Input::Keyword(k) if self.field.is_none() => {
                let lower = k.trim().to_ascii_lowercase();
                let field = match lower.as_str() {
                    "width" => Some(Field::Width),
                    "height" => Some(Field::Height),
                    "sill" => Some(Field::Sill),
                    "swing" => Some(Field::Swing),
                    "style" => Some(Field::Style),
                    "grille" => Some(Field::Grille),
                    _ => None,
                };
                if let Some(f) = field {
                    self.field = Some(f);
                }
                Ok(Step::Continue)
            }
            Input::Text(txt) if self.field.is_some() => {
                let field = self.field.take().unwrap();
                let value = txt.trim();
                if value.is_empty() {
                    let v = match self.value_for(s, field) {
                        Some(v) => v,
                        None => return Ok(Step::Continue),
                    };
                    return self.apply_value(s, field, &v);
                }
                self.apply_value(s, field, value)
            }
            Input::Enter if self.field.is_some() => {
                let field = self.field.take().unwrap();
                let value = match self.value_for(s, field) {
                    Some(v) => v,
                    None => return Ok(Step::Continue),
                };
                self.apply_value(s, field, &value)
            }
            Input::Enter => Ok(Step::Done),
            Input::Cancel => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("opening.edit", "Edit Opening", run_opening_edit)
            .menu(&["Architecture", "Doors and Windows", "Edit Opening"])
            .params("{id: \"o0\", width?, height?, sill?, swing?, style?, grille?}")
            .interactive(|_| Ok(Box::new(OpeningEditM::default()))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EngineError;
    use crate::prompt::Input;
    use serde_json::json;

    fn with_wall() -> Session {
        let mut s = Session::new();
        let _ = s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).unwrap();
        s
    }

    fn with_door() -> Session {
        let mut s = with_wall();
        let _ = s.execute("door", &json!({"wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1})).unwrap();
        s
    }

    fn with_window() -> Session {
        let mut s = with_wall();
        let _ = s.execute("window", &json!({"wall": "w0", "offset": 3.0, "width": 1.2, "height": 1.2, "style": "single-hung"})).unwrap();
        s
    }

    #[test]
    fn edit_opening_tool_uses_the_selected_opening() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let result = s.start("opening.edit");
        assert!(result.is_ok());
        assert!(s.current_prompt().is_some());
        let width_prompt = s.current_prompt().unwrap();
        assert!(width_prompt.keywords.iter().any(|k| k == "Width"));
    }

    #[test]
    fn edit_opening_tool_asks_for_a_pick_when_nothing_is_selected() {
        let mut s = with_window();
        assert!(s.start("opening.edit").is_ok());
        let prompt = s.current_prompt().unwrap();
        assert_eq!(prompt.message, "Select an opening:");
    }

    #[test]
    fn edit_opening_tool_keywords_change_one_field_each() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        let prompt = s.current_prompt().unwrap();
        assert!(prompt.keywords.contains(&"Width".to_string()));
        assert!(prompt.keywords.contains(&"Height".to_string()));
        assert!(prompt.keywords.contains(&"Sill".to_string()));
        assert!(prompt.keywords.contains(&"Swing".to_string()));
        assert!(prompt.keywords.contains(&"Style".to_string()));
        assert!(prompt.keywords.contains(&"Grille".to_string()));
    }

    #[test]
    fn edit_opening_without_params_is_still_refused_from_json() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"id": "o0"})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
    }

    #[test]
    fn edit_width_regrows_the_rough_opening() {
        let mut s = with_window();
        let r = s.execute("opening.edit", &json!({"id": "o0", "width": 1.5})).unwrap();
        assert_eq!(r["opening"], json!("o0"));
        assert_eq!(r["width"], json!(1.5));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.rough_width - 1.62).abs() < 1e-9, "rough width {} != 1.62", opening.rough_width);
        assert!((opening.rough_height - 1.32).abs() < 1e-9, "rough height {} != 1.32", opening.rough_height);
    }

    #[test]
    fn edit_is_revalidated_on_the_wall() {
        let mut s = with_door();
        let before = s.doc().unwrap().arch.openings[0].clone();
        let err = s.execute("opening.edit", &json!({"id": "o0", "width": 8.0})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        assert_eq!(s.doc().unwrap().arch.openings[0], before);
    }

    #[test]
    fn edit_refusals_change_nothing() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.openings[0].clone();
        let err = s.execute("opening.edit", &json!({"id": "o0", "style": "hinged"})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        assert_eq!(s.doc().unwrap().arch.openings[0], before);

        let mut s2 = with_window();
        let err = s2.execute("opening.edit", &json!({"id": "o0", "style": "single-hung"})).unwrap();
        assert_eq!(err["style"], json!("single-hung"));

        let mut s3 = with_door();
        assert!(s3.execute("opening.edit", &json!({"width": 1.2})).is_err());
        assert_eq!(s3.doc().unwrap().arch.openings.len(), 1);
    }

    #[test]
    fn edit_is_one_undo_step() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.openings[0].clone();
        let _ = s.execute("opening.edit", &json!({"id": "o0", "width": 1.5})).unwrap();
        assert_ne!(s.doc().unwrap().arch.openings[0], before);
        assert_eq!(s.undo().unwrap(), Some("Edit Opening".to_string()));
        assert_eq!(s.doc().unwrap().arch.openings[0], before);
    }

    #[test]
    fn edit_needs_a_key() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"width": 1.5})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
    }

    #[test]
    fn edit_style_follows_the_kind_whitelist() {
        let mut s = with_window();
        let r = s.execute("opening.edit", &json!({"id": "o0", "style": "Single-Hung"})).unwrap();
        assert_eq!(r["style"], json!("single-hung"));

        let mut s2 = with_door();
        let err = s2.execute("opening.edit", &json!({"id": "o0", "style": "casement"})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        assert_eq!(s2.doc().unwrap().arch.openings[0].style, "hinged");
    }

    #[test]
    fn edit_unknown_opening_id_is_refused() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"id": "o99", "width": 1.5})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        assert_eq!(s.doc().unwrap().arch.openings.len(), 1);
    }

    #[test]
    fn edit_bad_id_format_is_refused() {
        let mut s = with_window();
        for id in ["x0", "o", "o1a", "0", "o-1", ""] {
            let err = s.execute("opening.edit", &json!({"id": id, "width": 1.5})).unwrap_err();
            assert!(matches!(err, EngineError::BadParams { .. }), "id `{id}` should be refused");
        }
        assert_eq!(s.doc().unwrap().arch.openings.len(), 1);
    }

    #[test]
    fn edit_multiple_keys_at_once() {
        let mut s = with_window();
        let r = s.execute("opening.edit", &json!({"id": "o0", "width": 1.5, "height": 1.0, "sill": 1.2, "style": "casement"})).unwrap();
        assert_eq!(r["width"], json!(1.5));
        assert_eq!(r["height"], json!(1.0));
        assert_eq!(r["sill"], json!(1.2));
        assert_eq!(r["style"], json!("casement"));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.5).abs() < 1e-9);
        assert!((opening.height - 1.0).abs() < 1e-9);
        assert!((opening.sill - 1.2).abs() < 1e-9);
        assert_eq!(opening.style, "casement");
        assert!((opening.rough_width - 1.62).abs() < 1e-9);
        assert!((opening.rough_height - 1.12).abs() < 1e-9);
    }

    #[test]
    fn edit_null_values_treated_as_not_provided() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"id": "o0", "width": null})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.2).abs() < 1e-9, "width should be unchanged");
    }

    #[test]
    fn edit_non_numeric_width_is_refused() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"id": "o0", "width": "abc"})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.2).abs() < 1e-9, "width should be unchanged");
    }

    #[test]
    fn edit_sill_only_keeps_rough_dimensions() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
        let _ = s.execute("opening.edit", &json!({"id": "o0", "sill": 1.4})).unwrap();
        let after = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((after.sill - 1.4).abs() < 1e-9);
        assert!((after.rough_width - before.rough_width).abs() < 1e-9, "rough_width should be unchanged");
        assert!((after.rough_height - before.rough_height).abs() < 1e-9, "rough_height should be unchanged");
    }

    #[test]
    fn edit_style_only_keeps_rough_dimensions() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
        let _ = s.execute("opening.edit", &json!({"id": "o0", "style": "casement"})).unwrap();
        let after = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(after.style, "casement");
        assert!((after.rough_width - before.rough_width).abs() < 1e-9, "rough_width should be unchanged");
        assert!((after.rough_height - before.rough_height).abs() < 1e-9, "rough_height should be unchanged");
    }

    #[test]
    fn edit_zero_width_is_refused() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"id": "o0", "width": 0.0})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.2).abs() < 1e-9, "width should be unchanged");
    }

    #[test]
    fn edit_negative_sill_is_refused() {
        let mut s = with_window();
        let err = s.execute("opening.edit", &json!({"id": "o0", "sill": -0.1})).unwrap_err();
        assert!(matches!(err, EngineError::BadParams { .. }));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.sill - 0.9).abs() < 1e-9, "sill should be unchanged");
    }

    #[test]
    fn edit_reply_includes_revision() {
        let mut s = with_window();
        let r = s.execute("opening.edit", &json!({"id": "o0", "width": 1.5})).unwrap();
        let rev = r["revision"].as_u64().expect("revision should be a number");
        let d = s.doc().unwrap();
        assert_eq!(rev, d.arch_revision, "revision in response should match doc revision");
    }

    /// A door (non‑window) must not offer the `Grille` field; only windows do.
    #[test]
    fn edit_opening_door_prompt_has_no_grille() {
        let mut s = with_door();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        let prompt = s.current_prompt().unwrap();
        assert_eq!(prompt.message, "Edit opening o0:");
        assert!(prompt.keywords.contains(&"Width".to_string()));
        assert!(prompt.keywords.contains(&"Style".to_string()));
        assert!(!prompt.keywords.contains(&"Grille".to_string()), "a door prompt must not offer Grille");
        let mut w = with_window();
        w.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        w.start("opening.edit").unwrap();
        assert!(w.current_prompt().unwrap().keywords.contains(&"Grille".to_string()), "a window prompt must offer Grille");
    }

    /// More than one opening in the selection means the tool falls back to
    /// asking for a click instead of auto‑starting.
    #[test]
    fn edit_opening_two_openings_asks_for_pick() {
        let mut s = with_door();
        let _ = s.execute("window", &json!({"wall": "w0", "offset": 7.0, "width": 1.0, "height": 1.0})).unwrap();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0)), cadcraft_doc::arch::opening_handle(ArchId(1))]);
        s.start("opening.edit").unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Select an opening:");
    }

    /// With nothing selected, a plan click on an opening starts the tool on it.
    #[test]
    fn edit_opening_point_pick_selects_opening() {
        let mut s = with_door();
        s.start("opening.edit").unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Select an opening:");
        // The door's centre is at offset = 3.0 on wall w0 ((0,0) -> (10,0)).
        s.input(Input::Point(cadcraft_geom::Vec2::new(3.0, 0.0)));
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:");
        assert!(s.current_prompt().unwrap().keywords.contains(&"Width".to_string()));
        assert!(!s.current_prompt().unwrap().keywords.contains(&"Grille".to_string()), "picking a door must not offer Grille");
    }

    /// A raw pick of an opening's handle also starts the tool on it.
    #[test]
    fn edit_opening_pick_handle_starts_on_opening() {
        let mut s = with_door();
        s.start("opening.edit").unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Select an opening:");
        s.input(Input::Pick(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]));
        assert_eq!(s.current_prompt().unwrap().message, "Edit opening o0:");
    }

    /// Typing a value applies it at once and Enter ends the tool.
    #[test]
    fn edit_opening_text_applies_and_enter_ends() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Width".to_string()));
        s.input(Input::Text("1.0".to_string()));
        s.input(Input::Enter);
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.0).abs() < 1e-9, "width {} != 1.0", opening.width);
        assert!(s.current_prompt().is_none(), "Enter must end the tool");
    }

    /// The tool's edit is one undo step that restores the original width.
    #[test]
    fn edit_opening_tool_round_trip_width() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Width".to_string()));
        s.input(Input::Text("1.5".to_string()));
        s.input(Input::Enter);
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.5).abs() < 1e-9, "width {} != 1.5", opening.width);
        assert_eq!(s.undo().unwrap(), Some("Edit Opening".to_string()));
        let restored = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((restored.width - 1.2).abs() < 1e-9, "width after undo {} != 1.2", restored.width);
    }

    /// Cancelling before typing a value leaves the model untouched.
    #[test]
    fn edit_opening_cancel_without_typing_leaves_nothing() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Width".to_string()));
        s.input(Input::Cancel);
        assert!(s.current_prompt().is_none(), "Cancel must end the tool");
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(opening.width, before.width);
        assert_eq!(opening.height, before.height);
        assert_eq!(opening.sill, before.sill);
        assert_eq!(opening.style, before.style);
        assert_eq!(opening.kind, before.kind);
    }

    /// A NaN value typed into a numeric field is refused and changes nothing.
    #[test]
    fn edit_opening_nan_width_is_refused() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        let _ = s.input(Input::Keyword("Width".to_string()));
        let _ = s.input(Input::Text("NaN".to_string()));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.2).abs() < 1e-9, "NaN width should not change width");
    }

    /// A non‑finite height is refused and changes nothing.
    #[test]
    fn edit_opening_inf_height_is_refused() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        let _ = s.input(Input::Keyword("Height".to_string()));
        let _ = s.input(Input::Text("inf".to_string()));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.height - 1.2).abs() < 1e-9, "inf height should not change height");
    }

    /// A huge value is refused by the command's placement limits and changes nothing.
    #[test]
    fn edit_opening_huge_width_is_refused() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        let _ = s.input(Input::Keyword("Width".to_string()));
        let _ = s.input(Input::Text("99999999999999999999.0".to_string()));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.width - 1.2).abs() < 1e-9, "huge width should not change width");
    }

    /// A keyword that is not a known field is ignored and the tool stays at its prompt.
    #[test]
    fn edit_opening_unknown_keyword_is_ignored() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("nonsense".to_string()));
        let prompt = s.current_prompt().unwrap();
        assert_eq!(prompt.message, "Edit opening o0:");
        assert!(prompt.keywords.contains(&"Width".to_string()));
    }

    /// The Swing field edits a door's swing, Enter ends the tool, and undo restores the
    /// exact previous swing value.
    #[test]
    fn edit_opening_door_swings_round_trip() {
        let mut s = with_door();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().swing;
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Swing".to_string()));
        s.input(Input::Text("out".to_string()));
        s.input(Input::Enter);
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!(matches!(opening.swing, Swing::Out), "swing should be out");
        assert!(s.current_prompt().is_none(), "Enter must end the tool");
        assert_eq!(s.undo().unwrap(), Some("Edit Opening".to_string()));
        let restored = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(restored.swing, before, "undo should restore the previous swing");
    }

    /// The window-only Grille field applies a grille and Enter ends the tool; undo restores
    /// the previous grille.
    #[test]
    fn edit_opening_window_grille_round_trip() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().grille.clone();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Grille".to_string()));
        s.input(Input::Text("{\"across\":2,\"down\":2,\"part\":\"top\"}".to_string()));
        s.input(Input::Enter);
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!(opening.grille.is_some(), "grille should be set");
        let g = opening.grille.as_ref().unwrap();
        assert_eq!(g.across, 2);
        assert_eq!(g.down, 2);
        assert_eq!(g.top_only, true);
        assert!(s.current_prompt().is_none(), "Enter must end the tool");
        assert_eq!(s.undo().unwrap(), Some("Edit Opening".to_string()));
        let restored = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(restored.grille, before, "undo should restore the previous grille");
    }

    /// Typing an empty value for a numeric field applies the field's current value (a
    /// no-op), Enter ends the tool, and nothing is changed.
    #[test]
    fn edit_opening_empty_text_applies_current_value() {
        let mut s = with_window();
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Width".to_string()));
        s.input(Input::Text("".to_string()));
        s.input(Input::Enter);
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert_eq!(opening.width, before.width, "empty width should keep the current width");
        assert_eq!(opening.height, before.height);
        assert_eq!(opening.sill, before.sill);
        assert_eq!(opening.style, before.style);
        assert_eq!(opening.kind, before.kind);
        assert_eq!(opening.style, before.style);
        assert!(s.current_prompt().is_none(), "Enter must end the tool");
    }

    /// A huge height is refused by the placement limits and changes nothing (mirrors the
    /// existing `edit_opening_huge_width_is_refused`).
    #[test]
    fn edit_opening_huge_height_is_refused() {
        let mut s = with_window();
        s.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let before = s.doc().unwrap().arch.opening(ArchId(0)).unwrap().clone();
        s.start("opening.edit").unwrap();
        s.input(Input::Keyword("Height".to_string()));
        s.input(Input::Text("99999999999999999999.0".to_string()));
        let opening = s.doc().unwrap().arch.opening(ArchId(0)).unwrap();
        assert!((opening.height - before.height).abs() < 1e-9, "huge height should not change height");
        assert_eq!(opening.width, before.width);
        assert_eq!(opening.sill, before.sill);
        assert_eq!(opening.style, before.style);
    }
}
