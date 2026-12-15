//! Previews of cabinets, fixtures and front styles (a later segment fills this in).

use cadcraft_arch::library::ItemRecord;

use super::Preview;
use crate::library::Library;

/// No preview scene yet.
pub fn preview(_lib: &mut Library, _item: &ItemRecord) -> Result<Option<Preview>, String> {
    Ok(None)
}
