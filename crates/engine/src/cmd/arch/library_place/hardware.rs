//! Placing a hardware item (not available yet: every item falls through).

use cadcraft_arch::library::ItemRecord;
use serde_json::Value;

use crate::{Result, Session};

/// The reply for placing `item` when it is hardware, else `None`.
pub(crate) fn place(_s: &mut Session, _item: &ItemRecord, _p: &Value) -> Result<Option<Value>> {
    Ok(None)
}
