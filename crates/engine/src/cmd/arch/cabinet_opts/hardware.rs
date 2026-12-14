//! Cabinet hardware options (phase 30): `hinge` and `latch` (a library item id of that symbol
//! type, or null to clear) and `hardwareFinish` (one of the finish names, or null). `parse` checks
//! them; `apply` sets the fields; [`resolve`] works out the symbol meshes the drawing must hold.

use crate::cmd::bad;
use crate::{Result, Session};
use cadcraft_arch::cabinet_hardware as hw;
use cadcraft_doc::arch::{Cabinet, SymbolMesh, finish_colour};
use serde_json::Value;

/// One option: absent (keep), `Some(None)` (clear) or `Some(Some(v))` (set).
type Slot = Option<Option<String>>;

/// The parsed options of this group.
#[derive(Clone, Debug, Default)]
pub(crate) struct Opts {
    pub hinge: Slot,
    pub latch: Slot,
    pub finish: Slot,
}

/// A string (set), null (clear) or nothing (keep) for `key`.
fn slot(cmd: &str, p: &Value, key: &str) -> Result<Slot> {
    match p.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(Some(Some(s.trim().to_string()))),
        Some(_) => Err(bad(cmd, format!("`{key}` must be a library item id or null"))),
    }
}

/// An item id whose symbol type is `kind` ("hinge" or "latch").
fn item_of(cmd: &str, s: &Session, key: &str, id: &str) -> Result<()> {
    match s.library.item(id) {
        None => Err(bad(cmd, format!("`{key}`: unknown item `{id}`"))),
        Some(r) if r.symbol_type != key => Err(bad(cmd, format!("`{key}`: `{id}` is not a {key} item"))),
        Some(_) => Ok(()),
    }
}

/// Parse this group's keys of `p`.
pub(crate) fn parse(cmd: &str, s: &Session, p: &Value) -> Result<Opts> {
    let hinge = slot(cmd, p, "hinge")?;
    let latch = slot(cmd, p, "latch")?;
    let finish = slot(cmd, p, "hardwareFinish").map_err(|_| bad(cmd, "`hardwareFinish` must be a finish name or null"))?;
    if let Some(Some(id)) = &hinge {
        item_of(cmd, s, "hinge", id)?;
    }
    if let Some(Some(id)) = &latch {
        item_of(cmd, s, "latch", id)?;
    }
    if let Some(Some(f)) = &finish {
        if finish_colour(f).is_none() {
            return Err(bad(cmd, format!("`hardwareFinish` must be a known finish name; got `{f}`")));
        }
    }
    Ok(Opts { hinge, latch, finish })
}

impl Opts {
    /// Apply the options to the cabinet being created or edited.
    pub(crate) fn apply(&self, _cmd: &str, c: &mut Cabinet) -> Result<()> {
        if let Some(v) = &self.hinge {
            c.hinge = v.clone();
        }
        if let Some(v) = &self.latch {
            c.latch = v.clone();
        }
        if let Some(v) = &self.finish {
            c.hardware_finish = v.clone();
        }
        Ok(())
    }
}

/// The meshes to store in the drawing and the pull's new symbol key, if it changed.
#[derive(Default)]
pub(crate) struct Resolved {
    /// Meshes to insert into `arch.symbols` under their keys.
    pub symbols: Vec<SymbolMesh>,
    /// The cabinet's new `pull_symbol` when the finish changed it.
    pub pull_symbol: Option<Option<String>>,
}

/// Add `hinge`, `latch`, `hardwareFinish`, `hinges` and `latches` (counts as built) to the
/// `cabinets` rows already in `out`. Read-only.
pub(crate) fn inspect(model: &cadcraft_doc::arch::ArchModel, out: &mut serde_json::Map<String, Value>) {
    let Some(Value::Array(rows)) = out.get_mut("cabinets") else { return };
    for (row, c) in rows.iter_mut().zip(model.cabinets.iter()) {
        let Value::Object(obj) = row else { continue };
        let built = if c.hinge.is_some() || c.latch.is_some() { cadcraft_arch3d::casework::cabinet_meshes(model, c) } else { Vec::new() };
        let n = |prefix: &str| built.iter().filter(|m| m.material.starts_with(prefix)).count();
        obj.insert("hinge".to_string(), serde_json::json!(c.hinge));
        obj.insert("latch".to_string(), serde_json::json!(c.latch));
        obj.insert("hardwareFinish".to_string(), serde_json::json!(c.hardware_finish));
        obj.insert("hinges".to_string(), serde_json::json!(n("hinge:")));
        obj.insert("latches".to_string(), serde_json::json!(n("latch:")));
    }
}

/// The mesh of item `id` in `finish`: regenerated when `id` is (or copies) a `hardware:` item, else
/// the library's own mesh.
fn finished(cmd: &str, s: &mut Session, id: &str, finish: Option<&str>) -> Result<SymbolMesh> {
    if let Some(f) = finish {
        let rec = s.library.item(id);
        let size = rec.and_then(|r| r.hardware.as_ref()).and_then(|h| h.size);
        let base = if id.starts_with("hardware:") {
            Some(id.to_string())
        } else {
            rec.filter(|r| r.catalog == "user")
                .and_then(|r| [r.of.as_deref(), Some(r.source.as_str())].into_iter().flatten().find(|x| x.starts_with("hardware:")))
                .map(String::from)
        };
        if let Some(base) = base.filter(|b| hw::ITEMS.iter().any(|i| i.0 == b)) {
            return hw::mesh(&base, f, size).ok_or_else(|| bad(cmd, format!("`{id}` has no mesh in finish `{f}`")));
        }
    }
    s.library.symbol(id).map_err(|e| bad(cmd, format!("could not read `{id}`: {e}")))
}

/// Work out the symbols the cabinet `cur` (before `opts` apply) needs: its hinge and latch under their
/// item ids, and its pull again when the finish changes.
pub(crate) fn resolve(cmd: &str, s: &mut Session, opts: &Opts, cur: &Cabinet) -> Result<Resolved> {
    let pick = |new: &Slot, old: &Option<String>| new.clone().unwrap_or_else(|| old.clone());
    let finish = pick(&opts.finish, &cur.hardware_finish);
    let mut out = Resolved::default();
    for id in [pick(&opts.hinge, &cur.hinge), pick(&opts.latch, &cur.latch)].into_iter().flatten() {
        let mut mesh = finished(cmd, s, &id, finish.as_deref())?;
        mesh.key = id;
        out.symbols.push(mesh);
    }
    if opts.finish.is_some() {
        if let Some(pull) = &cur.pull {
            let mesh = finished(cmd, s, pull, finish.as_deref())?;
            out.pull_symbol = Some(Some(mesh.key.clone()));
            out.symbols.push(mesh);
        }
    }
    Ok(out)
}
