//! The author's production notes apply to all projects on this installation.
use super::{files::atomic_json, run_io};
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::Path};
use tauri::{AppHandle, Emitter, Manager};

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

#[tauri::command]
pub(crate) async fn shared_guidelines_get(app: AppHandle) -> Result<Guidelines, String> {
    let data = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    run_io(move || get(&data)).await
}

#[tauri::command]
pub(crate) async fn shared_guidelines_save(
    app: AppHandle,
    expected: u32,
    text: String,
) -> Result<Guidelines, String> {
    let data = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let saved = run_io(move || save(&data, expected, text)).await?;
    let _ = app.emit("cutroom-shared-guidelines-changed", ());
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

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
