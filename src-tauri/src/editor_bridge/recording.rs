use crate::project::{
    ProjectStore,
    capture::recording::{RecordingInbox, RecordingRange, pending, save_with_progress},
    control::check_open_project,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Command {
    GetPendingRecording {
        project_id: Uuid,
    },
    SaveRecording {
        project_id: Uuid,
        recording_id: Uuid,
        start_ms: u64,
        end_ms: u64,
        folder_id: Option<Uuid>,
    },
    SaveRecordingRanges {
        project_id: Uuid,
        recording_id: Uuid,
        ranges: Vec<RecordingRange>,
        folder_id: Option<Uuid>,
    },
}

impl Command {
    pub(super) fn execute(self, app: &AppHandle, store: &ProjectStore) -> Result<Value, String> {
        let inbox = app.state::<RecordingInbox>();
        let single = matches!(&self, Self::SaveRecording { .. });
        let (project_id, recording_id, folder_id, ranges) = match self {
            Self::GetPendingRecording { project_id } => {
                check_open_project(store, project_id)?;
                return Ok(json!({"projectId":project_id,"recording":pending(store, &inbox)?}));
            }
            Self::SaveRecording {
                project_id,
                recording_id,
                start_ms,
                end_ms,
                folder_id,
            } => (
                project_id,
                recording_id,
                folder_id,
                vec![RecordingRange { start_ms, end_ms }],
            ),
            Self::SaveRecordingRanges {
                project_id,
                recording_id,
                folder_id,
                ranges,
            } => (project_id, recording_id, folder_id, ranges),
        };
        check_open_project(store, project_id)?;
        let saved = save_with_progress(app, store, &inbox, recording_id, folder_id, &ranges)?;
        let _ = app.emit("cutroom-recording-saved", recording_id);
        let _ = app.emit("cutroom-project-changed", ());
        let mut result = json!({"saved":true,"projectId":project_id,"recordingId":recording_id});
        if single {
            result["assetId"] = json!(saved.asset_ids.first());
        } else {
            result["assetIds"] = json!(saved.asset_ids);
            result["ranges"] = json!(ranges);
        }
        Ok(result)
    }
}
