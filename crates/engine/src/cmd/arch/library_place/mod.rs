//! Placing the library kinds that are not furnishings: devices, hardware and lights. Each file
//! answers `Ok(None)` for an item that is not its kind, so `library.place` falls through.

pub(crate) mod device;
pub(crate) mod hardware;
pub(crate) mod light;

use cadcraft_arch::library::ItemRecord;
use cadcraft_doc::arch::ArchModel;
use serde_json::Value;

use crate::{Result, Session};

/// The first reply of the device, hardware and light placers, or `None` when none takes the item.
pub(crate) fn place(s: &mut Session, item: &ItemRecord, p: &Value) -> Result<Option<Value>> {
    if let Some(v) = device::place(s, item, p)? {
        return Ok(Some(v));
    }
    if let Some(v) = hardware::place(s, item, p)? {
        return Ok(Some(v));
    }
    light::place(s, item, p)
}

/// The level `p` gives, else the one the plan shows.
fn level_or_shown(arch: &ArchModel, p: &Value) -> Result<u32> {
    let shown = || arch.plan_level.or_else(|| arch.levels.first().map(|l| l.index)).unwrap_or(0);
    Ok(super::level_ref::given_level("library.place", "level", arch, p)?.unwrap_or_else(shown))
}
