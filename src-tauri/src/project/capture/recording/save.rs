use super::{Prepared, ProjectStore};
use crate::project::{ProjectView, clip_media::seconds};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RecordingRange {
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedRecording {
    view: ProjectView,
    pub asset_ids: Vec<Uuid>,
}

fn validate(ranges: &[RecordingRange], duration_ms: u64) -> Result<(), String> {
    if ranges.is_empty() {
        return Err("저장할 녹화 구간을 하나 이상 지정해 주세요.".into());
    }
    let mut seen = HashMap::new();
    for (i, &range) in ranges.iter().enumerate() {
        let number = i + 1;
        if range.end_ms > duration_ms || range.start_ms >= range.end_ms {
            return Err(format!(
                "구간 {number}의 시작과 끝을 녹화 범위 안에서 다시 지정해 주세요."
            ));
        }
        if range.end_ms - range.start_ms < duration_ms.min(100) {
            return Err(format!(
                "구간 {number}은 0.1초 이상이어야 합니다. 더 짧은 녹화본은 전체를 선택해 주세요."
            ));
        }
        if let Some(previous) = seen.insert(range, number) {
            return Err(format!(
                "구간 {previous}과 구간 {number}의 시작과 끝이 같습니다."
            ));
        }
    }
    Ok(())
}

impl Prepared {
    pub(super) fn save(
        &self,
        store: &ProjectStore,
        folder_id: Option<Uuid>,
        ranges: &[RecordingRange],
        mut progress: impl FnMut(usize, usize),
    ) -> Result<SavedRecording, String> {
        validate(ranges, self.duration_ms)?;
        // Keep the input timebase and request order even for overlapping selections.
        // Only publish once every temporary output has been rendered successfully.
        let mut outputs = Vec::with_capacity(ranges.len());
        for (i, &range) in ranges.iter().enumerate() {
            let number = i + 1;
            progress(number, ranges.len());
            let (mut asset, input) = self
                .render_range(store, range)
                .map_err(|e| format!("구간 {number} 저장 실패 · {e}"))?;
            if ranges.len() > 1 {
                asset.name = format!(
                    "화면 녹화 {number:02} ({}–{}초).mp4",
                    seconds(range.start_ms),
                    seconds(range.end_ms)
                );
            }
            outputs.push((asset, input));
        }
        let asset_ids = outputs.iter().map(|(asset, _)| asset.id).collect();
        let view = super::super::register_prepared(store, outputs, folder_id)?;
        Ok(SavedRecording { view, asset_ids })
    }
}

#[test]
fn distinct_ranges_can_overlap_and_short_takes_can_be_saved_whole() {
    let range = |start_ms, end_ms| RecordingRange { start_ms, end_ms };
    assert!(validate(&[range(50, 150), range(0, 100)], 150).is_ok());
    assert!(validate(&[range(0, 80)], 80).is_ok());
    assert!(validate(&[range(1, 80)], 80).is_err());
    assert!(validate(&[range(0, 150), range(0, 150)], 150).is_err());
    assert!(validate(&[range(0, 100), range(50, 151)], 150).is_err());
    assert!(validate(&[], 150).is_err());
}
