//! Placing a user copy of a stock light fixture: run the stock `lightfixture` command, then edit
//! the placed light with the copy's light settings.

use cadcraft_arch::library::ItemRecord;
use serde_json::{Value, json};

use crate::{Result, Session};

fn stock_light_name(item: &ItemRecord) -> Option<&str> {
    if item.catalog == "user" {
        let source = item.source_item.as_deref()?;
        let name = source.strip_prefix("lightfixture:").or_else(|| source.strip_prefix("light:"))?;
        if !name.trim().is_empty() {
            return Some(name);
        }
    }
    item.id.strip_prefix("lightfixture:").filter(|name| !name.trim().is_empty())
}

fn is_stock_reply(reply: &Value) -> bool {
    reply.get("via").and_then(Value::as_str) == Some("lightfixture")
}

fn edit_params(id: &str, item: &ItemRecord) -> Value {
    let Some(light) = item.light.as_ref() else {
        return json!({ "id": id });
    };
    let mut params = json!({ "id": id, "lumens": light.lumens, "kelvin": light.kelvin });
    if let Some(cone) = light.cone
        && let Some(obj) = params.as_object_mut()
    {
        obj.insert("cone".to_string(), json!(cone));
    }
    if let Some(falloff) = light.falloff
        && let Some(obj) = params.as_object_mut()
    {
        obj.insert("falloff".to_string(), json!(falloff));
    }
    params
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

fn stock_reply(session: &mut Session, item: &ItemRecord, p: &Value) -> Result<Option<Value>> {
    let mut params = p.as_object().cloned().unwrap_or_default();
    params.insert("type".to_string(), json!(stock_light_name(item)?));
    let reply = session.execute("lightfixture", &Value::Object(params))?;
    Ok(Some(with_via(reply)))
}

/// The reply for placing `item` when it is a light, else `None`.
pub(crate) fn place(session: &mut Session, item: &ItemRecord, p: &Value) -> Result<Option<Value>> {
    let Some(name) = stock_light_name(item) else {
        return Ok(None);
    };
    if item.catalog != "user" || item.source_item.is_none() {
        return Ok(None);
    }

    let mut params = p.as_object().cloned().unwrap_or_default();
    params.insert("type".to_string(), json!(name));
    let reply = session.execute("lightfixture", &Value::Object(params))?;
    let id = reply
        .get("lights")
        .and_then(Value::as_array)
        .and_then(|lights| lights.first())
        .and_then(Value::as_str)
        .ok_or_else(|| crate::bad("library.place", "`lightfixture` placed no light for the copy"))?
        .to_string();
    session.execute("lightfixture.edit", &edit_params(&id, item))?;
    let _ = (stock_reply, is_stock_reply);
    Ok(Some(with_via(reply)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use cadcraft_arch::library::{Category, ItemKind, LightSettings};
    use cadcraft_doc::arch::LightKind;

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
            source_item: Some("lightfixture:Pendant".into()),
            of: Some("lightFixture".into()),
            light: Some(LightSettings { kind: LightKind::Point, lumens: 1234.0, kelvin: 2700.0, cone: None, falloff: None, ies: None }),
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
        item.source_item = None;
        item.of = None;
        item.light = None;
        assert!(place(&mut session, &item, &json!({"at": [1.0, 2.0]})).expect("stock").is_none());
        assert!(session.doc().expect("doc").arch.lights.is_empty());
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
