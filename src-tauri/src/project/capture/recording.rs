//! A completed recording stays private to its project session until its selections are saved.
mod encode;
mod save;
#[cfg(test)]
mod tests;

use super::super::{ProjectStore, files, run_io};
pub(crate) use encode::{Audio, Container};
use encode::{Prepared, Recording};
pub(crate) use save::{RecordingRange, SavedRecording};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
};
use tauri::{
    AppHandle, Emitter, State,
    ipc::{InvokeBody, Request},
};
use uuid::Uuid;

enum Stage {
    Capturing(Recording),
    Ready(Prepared),
}

struct Entry {
    session: Uuid,
    stage: Stage,
}

#[derive(Clone, Default)]
pub(crate) struct RecordingInbox(Arc<Mutex<HashMap<Uuid, Entry>>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecordingPreview {
    id: Uuid,
    path: PathBuf,
    duration_ms: u64,
}

impl Prepared {
    fn preview(&self, id: Uuid) -> RecordingPreview {
        RecordingPreview {
            id,
            path: self.mp4.path().to_owned(),
            duration_ms: self.duration_ms,
        }
    }
}

impl RecordingInbox {
    fn lock(&self) -> Result<MutexGuard<'_, HashMap<Uuid, Entry>>, String> {
        self.0
            .lock()
            .map_err(|_| "녹화 파일을 열 수 없습니다.".into())
    }

    // Removing the entry claims it exclusively while FFmpeg runs, without blocking the UI
    // or allowing a second save from MCP. On failure the same input is put back.
    fn take(&self, store: &ProjectStore, id: Uuid) -> Result<Entry, String> {
        let mut entries = self.lock()?;
        if entries
            .get(&id)
            .is_some_and(|entry| entry.session != store.session)
        {
            return Err("다른 프로젝트에서 시작한 녹화입니다.".into());
        }
        entries
            .remove(&id)
            .ok_or_else(|| "이미 처리 중이거나 종료된 녹화입니다.".into())
    }

    fn prepare(&self, store: &ProjectStore, id: Uuid) -> Result<RecordingPreview, String> {
        let ffmpeg =
            files::find_tool(&store.app_data, "ffmpeg").ok_or("FFmpeg를 찾을 수 없습니다.")?;
        let mut entry = self.take(store, id)?;
        let result = match &entry.stage {
            Stage::Ready(ready) => Ok(ready.preview(id)),
            Stage::Capturing(raw) => raw.prepare(store, &ffmpeg).map(|ready| {
                let preview = ready.preview(id);
                entry.stage = Stage::Ready(ready);
                preview
            }),
        };
        self.lock()?.insert(id, entry);
        result
    }
}

#[tauri::command]
pub(crate) fn begin_recording(
    store: ProjectStore,
    inbox: State<'_, RecordingInbox>,
    container: Container,
    audio: Audio,
) -> Result<Uuid, String> {
    files::find_tool(&store.app_data, "ffmpeg")
        .ok_or("녹화에 필요한 FFmpeg를 찾을 수 없습니다.")?;
    let id = Uuid::new_v4();
    let stage = Stage::Capturing(Recording::new(&store, container, audio)?);
    inbox.lock()?.insert(
        id,
        Entry {
            session: store.session,
            stage,
        },
    );
    Ok(id)
}

#[tauri::command]
pub(crate) fn append_recording(
    store: ProjectStore,
    inbox: State<'_, RecordingInbox>,
    request: Request<'_>,
) -> Result<(), String> {
    let header = |key: &str| request.headers().get(key).and_then(|v| v.to_str().ok());
    let id = header("x-recording-id")
        .and_then(|s| s.parse::<Uuid>().ok())
        .ok_or("녹화 번호를 읽을 수 없습니다.")?;
    let offset = header("x-recording-offset")
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or("녹화 위치를 읽을 수 없습니다.")?;
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("녹화 데이터를 읽을 수 없습니다.".into());
    };
    let mut entries = inbox.lock()?;
    match entries.get_mut(&id) {
        Some(Entry {
            session,
            stage: Stage::Capturing(raw),
        }) if *session == store.session => raw.append(offset, bytes),
        _ => Err("종료된 녹화입니다.".into()),
    }
}

#[tauri::command]
pub(crate) async fn prepare_recording(
    store: ProjectStore,
    inbox: State<'_, RecordingInbox>,
    id: Uuid,
) -> Result<RecordingPreview, String> {
    let inbox = inbox.inner().clone();
    run_io(move || inbox.prepare(&store, id)).await
}

pub(crate) fn pending(
    store: &ProjectStore,
    inbox: &RecordingInbox,
) -> Result<Option<RecordingPreview>, String> {
    let entries = inbox.lock()?;
    Ok(entries.iter().find_map(|(&id, entry)| match &entry.stage {
        Stage::Ready(ready) if entry.session == store.session => Some(ready.preview(id)),
        _ => None,
    }))
}

#[tauri::command]
pub(crate) fn pending_recording(
    store: ProjectStore,
    inbox: State<'_, RecordingInbox>,
) -> Result<Option<RecordingPreview>, String> {
    pending(&store, &inbox)
}

fn save_pending(
    store: &ProjectStore,
    inbox: &RecordingInbox,
    id: Uuid,
    folder_id: Option<Uuid>,
    ranges: &[RecordingRange],
    progress: impl FnMut(usize, usize),
) -> Result<SavedRecording, String> {
    let entry = inbox.take(store, id)?;
    let result = match &entry.stage {
        Stage::Ready(ready) => ready.save(store, folder_id, ranges, progress),
        Stage::Capturing(_) => Err("녹화 미리보기를 준비한 후 저장해 주세요.".into()),
    };
    if result.is_err() {
        inbox.lock()?.insert(id, entry);
    }
    result
}

pub(crate) fn save_with_progress(
    app: &AppHandle,
    store: &ProjectStore,
    inbox: &RecordingInbox,
    id: Uuid,
    folder_id: Option<Uuid>,
    ranges: &[RecordingRange],
) -> Result<SavedRecording, String> {
    let mut started = false;
    save_pending(store, inbox, id, folder_id, ranges, |current, total| {
        started = true;
        let _ = app.emit(
            "cutroom-recording-progress",
            serde_json::json!({ "id":id, "current":current, "total":total }),
        );
    })
    .inspect_err(|error| {
        // A competing request rejected before claiming the take must not unlock the dialog.
        if started {
            let _ = app.emit(
                "cutroom-recording-save-failed",
                serde_json::json!({ "id":id, "error":error }),
            );
        }
    })
}

#[tauri::command]
pub(crate) async fn finish_recording(
    app: AppHandle,
    store: ProjectStore,
    inbox: State<'_, RecordingInbox>,
    id: Uuid,
    folder_id: Option<Uuid>,
    ranges: Vec<RecordingRange>,
) -> Result<SavedRecording, String> {
    let inbox = inbox.inner().clone();
    run_io(move || save_with_progress(&app, &store, &inbox, id, folder_id, &ranges)).await
}

#[tauri::command]
pub(crate) fn discard_recording(
    store: ProjectStore,
    inbox: State<'_, RecordingInbox>,
    id: Uuid,
) -> Result<(), String> {
    inbox.take(&store, id)?;
    Ok(())
}
