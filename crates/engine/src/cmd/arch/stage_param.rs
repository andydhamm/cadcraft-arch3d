//! The `stage` parameter shared by the commands that show a remodel in one state: `"asBuilt"` for
//! the house as it stood before the first mark, `"after"` (the default) for the house as it will
//! be. Any other word, or a value that is not a word, is refused with the value in the message.

use cadcraft_arch::stage::Stage;
use serde_json::Value;

use crate::Result;
use crate::cmd::bad;

/// The stage a `stage` parameter names; absent or `null` is `After`.
pub fn parse_stage(command: &str, params: &Value) -> Result<Stage> {
    match params.get("stage") {
        None | Some(Value::Null) => Ok(Stage::After),
        Some(Value::String(word)) => match word.trim().to_ascii_lowercase().as_str() {
            "asbuilt" => Ok(Stage::AsBuilt),
            "after" => Ok(Stage::After),
            _ => Err(bad(command, format!("unknown stage `{word}` (asBuilt or after)"))),
        },
        Some(other) => Err(bad(command, format!("`stage` must be \"asBuilt\" or \"after\", not {other}"))),
    }
}

/// The word a stage is spelled with in replies.
pub fn stage_word(stage: Stage) -> &'static str {
    match stage {
        Stage::AsBuilt => "asBuilt",
        Stage::After => "after",
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use serde_json::json;

    #[test]
    fn stage_defaults_to_after_and_names_as_built() {
        assert_eq!(parse_stage("build3d", &json!({})).unwrap(), Stage::After);
        assert_eq!(parse_stage("build3d", &json!({"stage": null})).unwrap(), Stage::After);
        assert_eq!(parse_stage("build3d", &json!({"stage": "asBuilt"})).unwrap(), Stage::AsBuilt);
        assert_eq!(parse_stage("build3d", &json!({"stage": "ASBUILT"})).unwrap(), Stage::AsBuilt);
        assert_eq!(parse_stage("build3d", &json!({"stage": "after"})).unwrap(), Stage::After);
        assert_eq!(stage_word(Stage::AsBuilt), "asBuilt");
    }

    #[test]
    fn an_unknown_stage_word_or_kind_is_refused() {
        for p in [json!({"stage": "demolished"}), json!({"stage": 3}), json!({"stage": true}), json!({"stage": ["asBuilt"]})] {
            let e = parse_stage("build3d", &p).unwrap_err().to_string();
            assert!(e.contains("stage"), "{e}");
        }
        assert!(parse_stage("build3d", &json!({"stage": "demolished"})).unwrap_err().to_string().contains("demolished"));
    }
}
