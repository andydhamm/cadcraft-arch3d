//! Set as Default: the parameters a command uses when a call leaves them out, kept in the
//! drawing's `defaults` by kind ("cabinet.base", "door", "furnishing.<item id>", ...).

use cadcraft_doc::arch::opening_type::{OpeningType, canonical_style};
use cadcraft_doc::arch::{ArchId, CabinetKind, Fronts, OpeningKind};
use serde_json::{Map, Value, json};

use crate::cmd::{CommandSpec, bad};
use crate::{Result, Session};

/// The commands of this module.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec::new("arch.default", "Set as Default", run_default).menu(&["Architecture", "Library", "Set as Default"])]
}

/// `p` with the drawing's defaults for `kind` filled in where `p` leaves them out.
pub(crate) fn merged(s: &Session, kind: &str, p: &Value) -> Value {
    let Ok(doc) = s.doc() else { return p.clone() };
    let Some(Value::Object(def)) = doc.arch.defaults.get(kind) else { return p.clone() };
    let mut out: Map<String, Value> = match p {
        Value::Object(m) => m.clone(),
        Value::Null => Map::new(),
        _ => return p.clone(),
    };
    for (k, v) in def {
        if !out.contains_key(k) {
            out.insert(k.clone(), v.clone());
        }
    }
    Value::Object(out)
}

fn parse_id(raw: &str, prefix: &str) -> Option<ArchId> {
    let t = raw.trim().to_ascii_lowercase();
    t.strip_prefix(prefix)?.parse::<u32>().ok().map(ArchId)
}

fn fronts_name(f: Fronts) -> &'static str {
    match f {
        Fronts::Doors => "doors",
        Fronts::Drawers => "drawers",
        Fronts::DrawerOverDoor => "drawerOverDoor",
        Fronts::Open => "open",
    }
}

const REFUSED: &str = "Set as Default works on cabinets, doors, windows and furnishings";

fn run_default(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "arch.default";
    let raw = p.get("id").and_then(Value::as_str).ok_or_else(|| bad(CMD, "`id` is required"))?;
    let doc = s.doc()?;
    let (kind, def): (String, Value) = if let Some(id) = parse_id(raw, "cb") {
        let c = doc.arch.cabinets.iter().find(|c| c.id == id).ok_or_else(|| bad(CMD, format!("unknown cabinet `{raw}`")))?;
        let k = match c.kind {
            CabinetKind::Base => "base",
            CabinetKind::Wall => "wall",
            CabinetKind::Tall => "tall",
        };
        let mut m = json!({
            "depth": c.depth,
            "height": c.height,
            "elevation": c.elevation,
            "fronts": fronts_name(c.fronts),
            "doors": c.doors,
            "drawers": c.drawers,
            "counter": c.counter,
            "doorStyle": c.door_style.name(),
            "drawerStyle": c.drawer_style.name(),
        });
        if let (Some(pull), Some(o)) = (&c.pull, m.as_object_mut()) {
            o.insert("pull".into(), json!(pull));
        }
        (format!("cabinet.{k}"), m)
    } else if let Some(id) = parse_id(raw, "o") {
        let o = doc.arch.openings.iter().find(|o| o.id == id).ok_or_else(|| bad(CMD, format!("unknown opening `{raw}`")))?;
        match o.kind {
            OpeningKind::Door => {
                let ty = o.opening_type();
                // The default stores the type's plain style name, not an appended `double` name:
                // the leaf count is carried by `leaves` below.
                let mut m = json!({ "width": o.width, "height": o.height, "style": canonical_style(&ty) });
                // A default carries the type and the label, not only the style name: the style is
                // the table's name, the operation and the leaf count are the type's own.
                if let Some(label) = &o.label {
                    if let Some(obj) = m.as_object_mut() {
                        obj.insert("label".into(), json!(label));
                    }
                }
                match ty {
                    OpeningType::Door(dt) => {
                        if let Some(obj) = m.as_object_mut() {
                            obj.insert("operation".into(), json!(dt.operation.name()));
                            obj.insert("leaves".into(), json!(dt.leaves));
                            obj.insert("leaf".into(), json!(dt.leaf.name()));
                            obj.insert("styleNumber".into(), json!(dt.style_no));
                        }
                    }
                    OpeningType::Window(_) | OpeningType::None => {}
                }
                if let (Some(h), Some(obj)) = (&o.hardware, m.as_object_mut()) {
                    obj.insert("hardware".into(), super::hardware_param::hardware_json(h));
                }
                ("door".to_string(), m)
            }
            OpeningKind::Window => {
                let ty = o.opening_type();
                let mut m = json!({ "width": o.width, "height": o.height, "style": canonical_style(&ty), "sill": o.sill });
                if let Some(obj) = m.as_object_mut() {
                    if let Some(label) = &o.label {
                        obj.insert("label".into(), json!(label));
                    }
                }
                if let OpeningType::Window(wt) = ty {
                    if let Some(obj) = m.as_object_mut() {
                        obj.insert("operation".into(), json!(wt.operation.name()));
                        obj.insert("projection".into(), json!(wt.projection.name()));
                        obj.insert("sashes".into(), json!(wt.lights()));
                        obj.insert("styleNumber".into(), json!(wt.style_no));
                        obj.insert("projectionDepth".into(), json!(wt.projection_depth));
                        obj.insert("sideAngle".into(), json!(wt.side_angle));
                    }
                }
                ("window".to_string(), m)
            }
            _ => return Err(bad(CMD, REFUSED)),
        }
    } else if let Some(id) = parse_id(raw, "f") {
        let f = doc.arch.furnishings.iter().find(|f| f.id == id).ok_or_else(|| bad(CMD, format!("unknown furnishing `{raw}`")))?;
        (format!("furnishing.{}", f.item), json!({ "size": f.size, "elevation": f.elevation }))
    } else {
        return Err(bad(CMD, REFUSED));
    };
    let d = s.doc_mut()?;
    d.arch.defaults.insert(kind.clone(), def.clone());
    d.touch_arch();
    Ok(json!({ "kind": kind, "default": def }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{Cabinet, Furnishing, Opening};

    /// A session whose `execute` takes the parameters by value.
    struct S(Session);

    impl std::ops::Deref for S {
        type Target = Session;
        fn deref(&self) -> &Session {
            &self.0
        }
    }

    impl std::ops::DerefMut for S {
        fn deref_mut(&mut self) -> &mut Session {
            &mut self.0
        }
    }

    impl S {
        fn execute(&mut self, cmd: &str, p: Value) -> Result<Value> {
            self.0.execute(cmd, &p)
        }
    }

    fn session() -> S {
        S(Session::new())
    }

    #[test]
    fn merged_fills_only_missing_keys() {
        let mut s = session();
        if let Ok(d) = s.doc_mut() {
            d.arch.defaults.insert("door".into(), json!({ "width": 1.0, "style": "slider" }));
        }
        let out = merged(&s, "door", &json!({ "width": 0.8, "wall": "w0" }));
        assert_eq!(out, json!({ "width": 0.8, "style": "slider", "wall": "w0" }));
        let p = json!({ "a": 1 });
        assert_eq!(merged(&s, "window", &p), p);
    }

    #[test]
    fn set_as_default_on_a_cabinet() {
        let mut s = session();
        let r = s.execute("cabinet", json!({ "kind": "base", "at": [0.0, 0.0], "depth": 0.5, "doorStyle": "shaker" }));
        assert!(r.is_ok(), "{r:?}");
        let r = s.execute("arch.default", json!({ "id": "cb0" })).unwrap_or_default();
        assert_eq!(r["kind"], "cabinet.base");
        assert_eq!(r["default"]["depth"], 0.5);
        assert_eq!(r["default"]["doorStyle"], "shaker");
        assert!(r["default"].get("width").is_none());
        // A later cabinet takes it.
        let _ = s.execute("cabinet", json!({ "kind": "base", "at": [2.0, 0.0] }));
        let doc = s.doc().map(|d| d.arch.cabinets.clone()).unwrap_or_default();
        let second: Option<&Cabinet> = doc.get(1);
        assert_eq!(second.map(|c| c.depth), Some(0.5));
        assert_eq!(second.map(|c| c.door_style.name()), Some("shaker"));
    }

    #[test]
    fn a_wall_cabinet_keeps_its_own_defaults() {
        let mut s = session();
        let _ = s.execute("cabinet", json!({ "kind": "base", "at": [0.0, 0.0], "depth": 0.5 }));
        let _ = s.execute("arch.default", json!({ "id": "cb0" }));
        let _ = s.execute("cabinet", json!({ "kind": "wall", "at": [2.0, 0.0] }));
        let doc = s.doc().map(|d| d.arch.cabinets.clone()).unwrap_or_default();
        let wall = doc.get(1);
        assert_ne!(wall.map(|c| c.depth), Some(0.5));
    }

    #[test]
    fn set_as_default_on_a_door() {
        let mut s = session();
        let _ = s.execute("wall", json!({ "points": [[0.0, 0.0], [6.0, 0.0]] }));
        let _ = s.execute("door", json!({ "wall": "w0", "offset": 1.0, "width": 1.1 }));
        let _ = s.execute("window", json!({ "wall": "w0", "offset": 4.0, "width": 1.5 }));
        let r = s.execute("arch.default", json!({ "id": "o0" })).unwrap_or_default();
        assert_eq!(r["kind"], "door");
        assert_eq!(r["default"]["width"], 1.1);
        let r = s.execute("arch.default", json!({ "id": "o1" })).unwrap_or_default();
        assert_eq!(r["kind"], "window");
        assert!(r["default"].get("sill").is_some());
        let _ = s.execute("door", json!({ "wall": "w0", "offset": 2.5 }));
        let o: Option<Opening> =
            s.doc().ok().and_then(|d| d.arch.openings.iter().find(|o| o.kind == OpeningKind::Door && o.offset > 2.0 && o.offset < 3.0).cloned());
        assert_eq!(o.map(|o| o.width), Some(1.1));
    }

    #[test]
    fn set_as_default_carries_hardware_to_the_next_door() {
        let mut s = session();
        let _ = s.execute("wall", json!({ "points": [[0.0, 0.0], [6.0, 0.0]] }));
        let _ = s.execute("door", json!({ "wall": "w0", "offset": 1.0, "hardware": { "handle": "knob", "finish": "bronze", "hinges": 4 } }));
        let r = s.execute("arch.default", json!({ "id": "o0" })).unwrap_or_default();
        assert_eq!(r["default"]["hardware"]["finish"], "bronze");
        let _ = s.execute("door", json!({ "wall": "w0", "offset": 3.0 }));
        let _ = s.execute("door", json!({ "wall": "w0", "offset": 5.0, "style": "sliding" }));
        let ds = s.doc().map(|d| d.arch.openings.clone()).unwrap_or_default();
        let h = ds.get(1).and_then(|o| o.hardware.clone());
        assert_eq!(h.as_ref().map(|h| (h.hinges, h.finish.as_str())), Some((4, "bronze")));
        assert_eq!(ds.len(), 3, "the sliding door is still added");
        assert!(ds[2].hardware.is_none(), "a default's hardware never reaches a sliding door");
    }

    #[test]
    fn set_as_default_on_a_furnishing() {
        let mut s = session();
        if let Ok(d) = s.doc_mut() {
            d.arch.furnishings.push(Furnishing {
                id: ArchId(0),
                item: "armchair".into(),
                size: [0.9, 0.8, 0.85],
                elevation: 0.1,
                ..Default::default()
            });
        }
        let r = s.execute("arch.default", json!({ "id": "f0" })).unwrap_or_default();
        assert_eq!(r["kind"], "furnishing.armchair");
        assert_eq!(r["default"]["size"], json!([0.9, 0.8, 0.85]));
        assert_eq!(r["default"]["elevation"], 0.1);
        let stored = s.doc().ok().and_then(|d| d.arch.defaults.get("furnishing.armchair").cloned());
        assert_eq!(stored, Some(r["default"].clone()));
    }

    #[test]
    fn set_as_default_refuses_walls() {
        let mut s = session();
        let _ = s.execute("wall", json!({ "points": [[0.0, 0.0], [6.0, 0.0]] }));
        let e = s.execute("arch.default", json!({ "id": "w0" }));
        assert!(e.is_err());
        assert!(format!("{e:?}").contains("Set as Default works on"));
        assert!(s.doc().map(|d| d.arch.defaults.is_empty()).unwrap_or(false));
    }

    #[test]
    fn defaults_survive_a_dxf_round_trip() {
        let mut s = session();
        if let Ok(d) = s.doc_mut() {
            d.arch.defaults.insert("door".into(), json!({ "width": 1.1, "style": "slider" }));
            d.touch_arch();
        }
        let want = s.doc().map(|d| d.arch.defaults.clone()).unwrap_or_default();
        let dxf = s.doc().ok().map(cadcraft_io::write_dxf);
        let back = dxf.and_then(|t| cadcraft_io::read_dxf(t.as_bytes()).ok());
        assert_eq!(back.map(|d| d.arch.defaults), Some(want));
    }

    #[test]
    fn merged_with_null_params_returns_defaults() {
        let mut s = session();
        if let Ok(d) = s.doc_mut() {
            d.arch.defaults.insert("door".into(), json!({ "width": 1.0, "style": "slider" }));
        }
        let out = merged(&s, "door", &Value::Null);
        assert_eq!(out, json!({ "width": 1.0, "style": "slider" }));
    }

    #[test]
    fn merged_with_non_object_params_returns_params() {
        let mut s = session();
        if let Ok(d) = s.doc_mut() {
            d.arch.defaults.insert("door".into(), json!({ "width": 1.0 }));
        }
        let p = json!(42);
        assert_eq!(merged(&s, "door", &p), p);
        let p2 = json!("hello");
        assert_eq!(merged(&s, "door", &p2), p2);
        let p3 = json!([1, 2, 3]);
        assert_eq!(merged(&s, "door", &p3), p3);
    }

    #[test]
    fn merged_with_null_value_in_default_applies_null() {
        let mut s = session();
        if let Ok(d) = s.doc_mut() {
            d.arch.defaults.insert("door".into(), json!({ "width": null, "style": "slider" }));
        }
        let out = merged(&s, "door", &json!({}));
        assert_eq!(out, json!({ "width": null, "style": "slider" }));
    }

    #[test]
    fn merged_with_non_object_default_returns_params() {
        let mut s = session();
        if let Ok(d) = s.doc_mut() {
            d.arch.defaults.insert("door".into(), json!(42));
        }
        let p = json!({ "wall": "w0" });
        assert_eq!(merged(&s, "door", &p), p);
    }

    #[test]
    fn arch_default_on_window_includes_sill() {
        let mut s = session();
        let _ = s.execute("wall", json!({ "points": [[0.0, 0.0], [6.0, 0.0]] }));
        let _ = s.execute("window", json!({ "wall": "w0", "offset": 1.0, "width": 1.5, "sill": 1.2 }));
        let r = s.execute("arch.default", json!({ "id": "o0" })).unwrap_or_default();
        assert_eq!(r["kind"], "window");
        assert_eq!(r["default"]["width"], 1.5);
        assert_eq!(r["default"]["sill"], 1.2);
    }

    #[test]
    fn arch_default_with_uppercase_id() {
        let mut s = session();
        let _ = s.execute("cabinet", json!({ "kind": "base", "at": [0.0, 0.0] }));
        let r = s.execute("arch.default", json!({ "id": "CB0" })).unwrap_or_default();
        assert_eq!(r["kind"], "cabinet.base");
    }

    #[test]
    fn arch_default_with_whitespace_in_id() {
        let mut s = session();
        let _ = s.execute("cabinet", json!({ "kind": "base", "at": [0.0, 0.0] }));
        let r = s.execute("arch.default", json!({ "id": "  cb0  " })).unwrap_or_default();
        assert_eq!(r["kind"], "cabinet.base");
    }

    #[test]
    fn arch_default_on_door_with_fit_stores_actual_width() {
        let mut s = session();
        let _ = s.execute("wall", json!({ "points": [[0.0, 0.0], [6.0, 0.0]] }));
        let _ = s.execute("door", json!({ "wall": "w0", "offset": 3.0, "width": 10.0, "fit": true }));
        let r = s.execute("arch.default", json!({ "id": "o0" })).unwrap_or_default();
        assert_eq!(r["kind"], "door");
        assert!(r["default"]["width"].as_f64().unwrap() < 10.0);
    }

    #[test]
    fn cabinet_uses_defaults_when_kind_is_provided() {
        let mut s = session();
        if let Ok(d) = s.doc_mut() {
            d.arch.defaults.insert("cabinet.base".into(), json!({ "depth": 0.5, "height": 0.9 }));
        }
        let _ = s.execute("cabinet", json!({ "kind": "base", "at": [0.0, 0.0] }));
        let doc = s.doc().map(|d| d.arch.cabinets.clone()).unwrap_or_default();
        let first = doc.first();
        assert_eq!(first.map(|c| c.depth), Some(0.5));
        assert_eq!(first.map(|c| c.height), Some(0.9));
    }

    #[test]
    fn door_uses_defaults() {
        let mut s = session();
        let _ = s.execute("wall", json!({ "points": [[0.0, 0.0], [6.0, 0.0]] }));
        if let Ok(d) = s.doc_mut() {
            d.arch.defaults.insert("door".into(), json!({ "width": 1.1, "height": 2.2 }));
        }
        let _ = s.execute("door", json!({ "wall": "w0", "offset": 1.0 }));
        let doc = s.doc().map(|d| d.arch.openings.clone()).unwrap_or_default();
        let first = doc.first();
        assert_eq!(first.map(|o| o.width), Some(1.1));
        assert_eq!(first.map(|o| o.height), Some(2.2));
    }

    #[test]
    fn window_uses_defaults() {
        let mut s = session();
        let _ = s.execute("wall", json!({ "points": [[0.0, 0.0], [6.0, 0.0]] }));
        if let Ok(d) = s.doc_mut() {
            d.arch.defaults.insert("window".into(), json!({ "width": 1.5, "sill": 1.0 }));
        }
        let _ = s.execute("window", json!({ "wall": "w0", "offset": 1.0 }));
        let doc = s.doc().map(|d| d.arch.openings.clone()).unwrap_or_default();
        let first = doc.first();
        assert_eq!(first.map(|o| o.width), Some(1.5));
        assert_eq!(first.map(|o| o.sill), Some(1.0));
    }

    /// The menu paths of the Library group and the Detect group: `library` and the other
    /// Library commands sit under `Architecture → Library`, the five
    /// `library.add`/`copy`/`edit`/`delete`/`trash` commands under the `User Catalog` submenu,
    /// and `archdetect` under `Architecture → Detect`.
    #[test]
    fn library_and_detect_commands_sit_in_their_menu_groups() {
        let table: &[(&str, &[&str])] = &[
            ("library", &["Architecture", "Library", "Library"]),
            ("library.item", &["Architecture", "Library", "Library Item"]),
            ("library.tag", &["Architecture", "Library", "Tag Library Item"]),
            ("library.filter", &["Architecture", "Library", "Library Filters"]),
            ("library.install", &["Architecture", "Library", "Install Catalog"]),
            ("library.packs", &["Architecture", "Library", "Catalogs of This Drawing", "Catalog List"]),
            ("library.pack", &["Architecture", "Library", "Catalogs of This Drawing", "Edit Catalog Entry"]),
            ("library.pack.delete", &["Architecture", "Library", "Catalogs of This Drawing", "Delete Catalog Entry"]),
            ("library.local", &["Architecture", "Library", "Local Catalog"]),
            ("library.icon", &["Architecture", "Library", "Library Icon"]),
            ("library.place", &["Architecture", "Library", "Place From Library"]),
            ("furnishing.edit", &["Architecture", "Library", "Edit Furnishing"]),
            ("furnishing.delete", &["Architecture", "Library", "Delete Furnishing"]),
            ("furnishing.center", &["Architecture", "Library", "Center Furnishing"]),
            ("arch.default", &["Architecture", "Library", "Set as Default"]),
            ("library.add", &["Architecture", "Library", "User Catalog", "Add to User Catalog"]),
            ("library.copy", &["Architecture", "Library", "User Catalog", "Copy to User Catalog"]),
            ("library.edit", &["Architecture", "Library", "User Catalog", "Edit Library Item"]),
            ("library.delete", &["Architecture", "Library", "User Catalog", "Delete Library Item"]),
            ("library.trash", &["Architecture", "Library", "User Catalog", "Library Trash"]),
            ("archdetect", &["Architecture", "Detect", "Detect from Linework"]),
        ];
        for (id, expected) in table {
            let Some(spec) = crate::cmd::command_specs().iter().find(|c| c.id == *id) else {
                panic!("command `{id}` is not registered in `command_specs()`");
            };
            let expected: Vec<String> = expected.iter().copied().map(String::from).collect();
            assert_eq!(spec.menu, expected, "the menu of command `{id}`");
        }
    }
}
