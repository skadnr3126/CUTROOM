//! Each group shares a versioned production brief across its projects.
use super::{ProjectStore, files::atomic_json, run_io, shared_groups};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

const FILE: &str = "shared-production-guidelines.json";

#[derive(Default, Deserialize, Serialize)]
pub(crate) struct Guidelines {
    pub revision: u32,
    pub text: String,
}

pub(super) fn get(data: &Path) -> Result<Guidelines, String> {
    match fs::File::open(data.join(FILE)) {
        Ok(file) => serde_json::from_reader(file)
            .map_err(|e| format!("공용 제작 지침을 읽을 수 없습니다. {e}")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Guidelines::default()),
        Err(e) => Err(e.to_string()),
    }
}

pub(super) fn save(data: &Path, expected: u32, text: String) -> Result<Guidelines, String> {
    fs::create_dir_all(data).map_err(|e| e.to_string())?;
    let guard = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data.join("shared-production-guidelines.lock"))
        .map_err(|e| e.to_string())?;
    guard.lock().map_err(|e| e.to_string())?;
    let current = get(data)?;
    if current.text == text {
        return Ok(current);
    }
    if current.revision != expected {
        return Err(
            "공용 제작 지침이 다른 곳에서 변경되었습니다. 최신 지침을 확인해 주세요.".into(),
        );
    }
    let updated = Guidelines {
        revision: current
            .revision
            .checked_add(1)
            .ok_or("공용 제작 지침 버전을 갱신할 수 없습니다.")?,
        text,
    };
    atomic_json(&data.join(FILE), &updated)?;
    Ok(updated)
}

fn directory(
    store: &ProjectStore,
    group_id: Option<Uuid>,
    expected_project_group: bool,
) -> Result<PathBuf, String> {
    let data = &store.app_data;
    let group = match group_id {
        Some(id) if !expected_project_group => shared_groups::get(data, id)?,
        _ => shared_groups::resolve(data, store.id, group_id)?,
    };
    Ok(shared_groups::storage_dir(data, group.id))
}

#[tauri::command]
pub(crate) async fn shared_guidelines_get(
    store: ProjectStore,
    group_id: Option<Uuid>,
    expected_project_group: Option<bool>,
) -> Result<Guidelines, String> {
    run_io(move || {
        get(&directory(
            &store,
            group_id,
            expected_project_group.unwrap_or(false),
        )?)
    })
    .await
}

#[tauri::command]
pub(crate) async fn shared_guidelines_save(
    app: AppHandle,
    store: ProjectStore,
    group_id: Option<Uuid>,
    expected_project_group: Option<bool>,
    expected: u32,
    text: String,
) -> Result<Guidelines, String> {
    let saved = run_io(move || {
        let data = directory(&store, group_id, expected_project_group.unwrap_or(false))?;
        save(&data, expected, text)
    })
    .await?;
    let _ = app.emit("cutroom-shared-guidelines-changed", ());
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_brief_stays_in_default_and_editor_drafts_cannot_cross_groups() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let store = ProjectStore::new(data.to_owned());
        save(data, 0, "기존 작업 지침".into()).unwrap();
        let group = shared_groups::create(data, "가이드".into()).unwrap();
        let other = directory(&store, Some(group.id), false).unwrap();
        assert!(get(&other).unwrap().text.is_empty());
        save(&other, 0, "가이드 작업 지침".into()).unwrap();
        assert_eq!(
            get(&directory(&store, None, false).unwrap()).unwrap().text,
            "기존 작업 지침"
        );
        shared_groups::assign(data, &[store.id], group.id).unwrap();
        assert!(directory(&store, Some(Uuid::nil()), true).is_err());
        assert_eq!(
            get(&directory(&store, Some(group.id), true).unwrap())
                .unwrap()
                .text,
            "가이드 작업 지침"
        );
        assert_eq!(get(data).unwrap().revision, 1);
    }

    #[test]
    fn independent_editors_share_notes_and_cannot_overwrite_a_newer_draft() {
        let directory = tempfile::tempdir().unwrap();
        let data = directory.path();
        let a = get(data).unwrap();
        let b = get(data).unwrap();
        let body = "채널 소개\n\n말투와 예시";
        let saved = save(data, a.revision, body.into()).unwrap();
        assert_eq!(saved.revision, 1);
        assert_eq!(save(data, a.revision, body.into()).unwrap().revision, 1);
        assert!(save(data, b.revision, "늦은 수정".into()).is_err());
        assert_eq!(get(data).unwrap().text, body);
        assert_eq!(
            save(data, saved.revision, String::new()).unwrap().revision,
            2
        );
        assert!(get(data).unwrap().text.is_empty());
    }
}
