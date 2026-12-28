//! Placing a user copy of a stock light fixture: run the stock `lightfixture` command once with
//! the copy's light settings in its parameters, so the placement is one undo step.

use cadcraft_arch::library::{ItemKind, ItemRecord};
use serde_json::{Value, json};

use crate::{Result, Session};

const DEFAULT_STOCK_LIGHT: &str = "Recessed pot light";

fn stock_light_name(item: &ItemRecord) -> Option<&str> {
    if item.catalog == "user"
        && let Some(source) = item.of.as_deref()
    {
        if let Some(name) = stock_light_name_from_source(source) {
            return Some(name);
        }
        if is_light_family(source) {
            return Some(DEFAULT_STOCK_LIGHT);
        }
    }
    item.id.strip_prefix("lightfixture:").filter(|name| !name.trim().is_empty())
}

fn is_light_family(value: &str) -> bool {
    value.eq_ignore_ascii_case("lightfixture") || value.eq_ignore_ascii_case("light")
}

fn stock_light_name_from_source(value: &str) -> Option<&str> {
    let name = value.strip_prefix("lightfixture:").or_else(|| value.strip_prefix("light:"))?;
    (!name.trim().is_empty()).then_some(name)
}

/// Put the copy's light settings into the `lightfixture` parameters. The stock type supplies the
/// geometry; the settings replace its lumens, colour temperature and photometry.
fn apply_light_settings(obj: &mut serde_json::Map<String, Value>, item: &ItemRecord) {
    let Some(light) = item.light.as_ref() else {
        return;
    };
    obj.insert("lumens".to_string(), json!(light.lumens));
    obj.insert("kelvin".to_string(), json!(light.kelvin));
    if let Some(cone) = light.cone {
        obj.insert("cone".to_string(), json!(cone));
    }
    if let Some(falloff) = light.falloff {
        obj.insert("falloff".to_string(), json!(falloff));
    }
    if let Some(ies) = &light.ies {
        obj.insert("ies".to_string(), json!(ies));
    }
}

/// Where `library.place` puts the light, in `lightfixture`'s names. The rest of what it takes is not a light's.
fn placement(p: &Value) -> serde_json::Map<String, Value> {
    let given = |from: &str, to: &str| p.get(from).filter(|v| !v.is_null()).map(|v| (to.to_string(), v.clone()));
    [("at", "at"), ("level", "level"), ("rotation", "rotation")].iter().filter_map(|(f, t)| given(f, t)).collect()
}

fn with_via(reply: Value) -> Value {
    match reply {
        Value::Object(mut map) => {
            map.insert("via".to_string(), json!("lightfixture"));
            Value::Object(map)
        }
        other => other,
    }
}

/// The reply for placing `item` when it is a light, else `None`.
pub(crate) fn place(session: &mut Session, item: &ItemRecord, p: &Value) -> Result<Option<Value>> {
    if let Some((copy, Some(source))) = session.library.resolved(&item.id) {
        if source.kind != ItemKind::LightFixture {
            return Ok(None);
        }
        let Some(name) = source.id.strip_prefix("lightfixture:").filter(|n| !n.trim().is_empty()) else {
            return Ok(None);
        };
        let mut params = placement(p);
        params.insert("type".to_string(), json!(name));
        apply_light_settings(&mut params, &copy);
        let reply = session.execute("lightfixture", &Value::Object(params))?;
        return Ok(Some(with_via(reply)));
    }

    let Some(name) = stock_light_name(item) else {
        return Ok(None);
    };
    if item.catalog != "user" {
        return Ok(None);
    }

    let mut params = placement(p);
    params.insert("type".to_string(), json!(name));
    apply_light_settings(&mut params, item);
    let reply = session.execute("lightfixture", &Value::Object(params))?;
    Ok(Some(with_via(reply)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use cadcraft_arch::library::{Category, ItemKind, LightSettings};

    fn copy() -> ItemRecord {
        ItemRecord {
            id: "user:my-light".into(),
            name: "My light".into(),
            category: Category::LightingAndElectrical.name().to_string(),
            folder: "Light fixtures".into(),
            kind: ItemKind::LightFixture,
            symbol_type: "light".into(),
            source: "user copy".into(),
            licence: "CC0-1.0".into(),
            author: "CADCraft".into(),
            catalog: "user".into(),
            read_only: false,
            redistributable: true,
            of: Some("lightFixture".into()),
            light: Some(LightSettings { kind: "point".to_string(), lumens: 1234.0, ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn placing_a_user_copy_makes_a_fixture_with_its_lumens() {
        let mut session = Session::new();
        let reply = place(&mut session, &copy(), &json!({"at": [1.0, 2.0]})).expect("place").expect("reply");
        assert_eq!(reply["via"], "lightfixture");
        let doc = session.doc().expect("doc");
        assert_eq!(doc.arch.lights.len(), 1);
        assert_eq!(doc.arch.lights[0].lumens, 1234.0);
        assert_eq!(doc.arch.lights[0].kelvin, 2700.0);
    }

    #[test]
    fn placing_the_stock_fixture_is_unchanged() {
        let mut session = Session::new();
        let mut item = copy();
        item.id = "lightfixture:Pendant".into();
        item.catalog = "builtin".into();
        item.of = None;
        item.light = None;
        assert!(place(&mut session, &item, &json!({"at": [1.0, 2.0]})).expect("stock").is_none());
        assert!(session.doc().expect("doc").arch.lights.is_empty());
    }

    #[test]
    fn placing_a_pendant_copy_places_a_pendant() {
        crate::library::testing::install_io();
        let dir = crate::temp_dir::TempDir::new("place-pendant-copy");
        let mut session = crate::library::testing::session(&dir);
        let copy = session.execute("library.copy", &json!({"item": "lightfixture:Pendant"})).expect("copy")["item"].clone();
        session.execute("library.place", &json!({"item": copy, "at": [1.0, 2.0]})).expect("place");
        let doc = session.doc().expect("doc");
        assert_eq!(doc.arch.lights.len(), 1);
        assert_eq!(doc.arch.lights[0].fixture, "Pendant");
    }

    #[test]
    fn one_undo_removes_the_placed_copy() {
        let mut session = Session::new();
        place(&mut session, &copy(), &json!({"at": [1.0, 2.0]})).expect("place").expect("reply");
        assert_eq!(session.doc().expect("doc").arch.lights.len(), 1);
        session.undo().expect("undo");
        assert!(session.doc().expect("doc").arch.lights.is_empty());
    }
}
