//! One group-owned skill catalog. Both the editor and the local bridge execute this contract.
use super::{ProjectStore, files::atomic_json, run_io, shared_groups};
use catalog::{Catalog, Change, Version};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, io::ErrorKind, path::Path};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

mod catalog;
#[cfg(test)]
mod tests;

const FILE: &str = "shared-skills.json";

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Request {
    ListSkills {
        group_id: Uuid,
        #[serde(default)]
        include_deleted: bool,
    },
    GetSkill {
        group_id: Uuid,
        skill_id: Uuid,
        revision: Option<u32>,
    },
    CreateSkill {
        group_id: Uuid,
        skill_id: Uuid,
        name: String,
        description: String,
        text: String,
        enabled: bool,
    },
    UpdateSkill {
        group_id: Uuid,
        skill_id: Uuid,
        expected: u32,
        name: String,
        description: String,
        text: String,
        enabled: bool,
    },
    DeleteSkill {
        group_id: Uuid,
        skill_id: Uuid,
        expected: u32,
    },
    RestoreSkill {
        group_id: Uuid,
        skill_id: Uuid,
        expected: u32,
        revision: u32,
    },
}

impl Request {
    fn group_id(&self) -> Uuid {
        match self {
            Self::ListSkills { group_id, .. }
            | Self::GetSkill { group_id, .. }
            | Self::CreateSkill { group_id, .. }
            | Self::UpdateSkill { group_id, .. }
            | Self::DeleteSkill { group_id, .. }
            | Self::RestoreSkill { group_id, .. } => *group_id,
        }
    }
}

fn read(dir: &Path) -> Result<Catalog, String> {
    match fs::File::open(dir.join(FILE)) {
        Ok(file) => {
            let catalog: Catalog = serde_json::from_reader(file)
                .map_err(|e| format!("그룹 스킬을 읽을 수 없습니다. {e}"))?;
            catalog.check_history()?;
            Ok(catalog)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Catalog::default()),
        Err(e) => Err(e.to_string()),
    }
}

pub(crate) fn run(
    store: &ProjectStore,
    request: Request,
    expected_project_group: bool,
    notify: impl FnOnce(&str),
) -> Result<Value, String> {
    let group_id = request.group_id();
    let group = if expected_project_group {
        shared_groups::resolve(&store.app_data, store.id, Some(group_id))?
    } else {
        shared_groups::get(&store.app_data, group_id)?
    };
    let dir = shared_groups::storage_dir(&store.app_data, group_id);
    let save = |id, change| -> Result<Value, String> {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let guard = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("shared-skills.lock"))
            .map_err(|e| e.to_string())?;
        guard.lock().map_err(|e| e.to_string())?;
        if expected_project_group {
            // The editor may have switched groups while this request waited for a writer.
            shared_groups::resolve(&store.app_data, store.id, Some(group_id))?;
        }
        let mut catalog = read(&dir)?;
        let changed = catalog.apply(id, change)?;
        let result = catalog.detail(id, None)?;
        if changed {
            atomic_json(&dir.join(FILE), &catalog)?;
            drop(guard);
            notify("cutroom-shared-skills-changed");
        }
        Ok(result)
    };
    let mut result = match request {
        Request::ListSkills {
            include_deleted, ..
        } => read(&dir)?.list(include_deleted),
        Request::GetSkill {
            skill_id, revision, ..
        } => read(&dir)?.detail(skill_id, revision)?,
        Request::CreateSkill {
            skill_id,
            name,
            description,
            text,
            enabled,
            ..
        } => save(
            skill_id,
            Change::Create(Version::new(name, description, text, enabled)?),
        )?,
        Request::UpdateSkill {
            skill_id,
            expected,
            name,
            description,
            text,
            enabled,
            ..
        } => save(
            skill_id,
            Change::Update(expected, Version::new(name, description, text, enabled)?),
        )?,
        Request::DeleteSkill {
            skill_id, expected, ..
        } => save(skill_id, Change::Delete(expected))?,
        Request::RestoreSkill {
            skill_id,
            expected,
            revision,
            ..
        } => save(skill_id, Change::Restore(expected, revision))?,
    };
    result["groupId"] = json!(group.id);
    result["groupName"] = json!(group.name);
    Ok(result)
}

#[tauri::command]
pub(crate) async fn shared_skills(
    app: AppHandle,
    store: ProjectStore,
    request: Request,
    expected_project_group: bool,
) -> Result<Value, String> {
    run_io(move || {
        run(&store, request, expected_project_group, |event| {
            let _ = app.emit(event, ());
        })
    })
    .await
}
