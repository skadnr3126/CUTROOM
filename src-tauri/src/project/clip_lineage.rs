use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

// Only a split or cut that actually produced a new piece records a parent.
// Duplicated or reimported media is a different timeline placement.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Parent {
    pub clip_id: Uuid,
    pub offset_ms: u64,
}

pub(super) fn offset_from(
    lineage: &BTreeMap<Uuid, Parent>,
    mut candidate: Uuid,
    ancestor: Uuid,
) -> Option<u64> {
    let mut offset = 0u64;
    for _ in 0..=lineage.len() {
        if candidate == ancestor {
            return Some(offset);
        }
        let parent = lineage.get(&candidate)?;
        offset = offset.checked_add(parent.offset_ms)?;
        candidate = parent.clip_id;
    }
    None
}
