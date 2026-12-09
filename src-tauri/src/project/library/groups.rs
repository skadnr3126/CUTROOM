use super::{Entry, Library, ProjectStore, run_io};
use crate::project::shared_groups::{self, Group};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

#[derive(Serialize)]
pub(crate) struct ProjectInfo {
    pub id: Uuid,
    path: PathBuf,
    title: Option<String>,
}

pub(super) fn project_info(data: &Path, entries: Vec<Entry>) -> Vec<ProjectInfo> {
    entries
        .into_iter()
        .map(|entry| {
            let store = ProjectStore::at(data.to_owned(), entry.path.clone(), entry.id);
            let title = store.load().ok().map(|project| project.title);
            ProjectInfo {
                id: entry.id,
                path: entry.path,
                title,
            }
        })
        .collect()
}

#[derive(Serialize)]
pub(crate) struct GroupView {
    pub groups: Vec<Group>,
    pub memberships: HashMap<Uuid, Uuid>,
    pub projects: Vec<ProjectInfo>,
}

impl Library {
    pub(crate) fn group_view(&self) -> Result<GroupView, String> {
        let entries = self.recent()?;
        let registry = shared_groups::read(&self.data)?;
        let memberships = entries
            .iter()
            .map(|entry| {
                (
                    entry.id,
                    registry
                        .memberships
                        .get(&entry.id)
                        .copied()
                        .unwrap_or_default(),
                )
            })
            .collect();
        Ok(GroupView {
            groups: registry.groups,
            memberships,
            projects: project_info(&self.data, entries),
        })
    }

    pub(crate) fn create_group(&self, name: String) -> Result<GroupView, String> {
        shared_groups::create(&self.data, name)?;
        self.group_view()
    }

    pub(crate) fn rename_group(&self, id: Uuid, name: String) -> Result<GroupView, String> {
        shared_groups::rename(&self.data, id, name)?;
        self.group_view()
    }

    pub(crate) fn assign_group(
        &self,
        project_ids: &[Uuid],
        group_id: Uuid,
    ) -> Result<GroupView, String> {
        {
            let state = self
                .inner
                .lock()
                .map_err(|_| "프로젝트 목록을 열 수 없습니다.")?;
            if !project_ids.iter().all(|id| {
                state
                    .recent
                    .iter()
                    .any(|entry| entry.id == *id && !entry.hidden)
            }) {
                return Err("선택한 프로젝트를 최근 목록에서 찾을 수 없습니다.".into());
            }
            shared_groups::assign(&self.data, project_ids, group_id)?;
        }
        self.group_view()
    }
}

#[tauri::command]
pub(crate) async fn shared_groups_list(app: AppHandle) -> Result<GroupView, String> {
    run_io(move || app.state::<Library>().group_view()).await
}

#[tauri::command]
pub(crate) async fn shared_group_current(store: ProjectStore) -> Result<Group, String> {
    run_io(move || shared_groups::for_project(&store.app_data, store.id)).await
}

async fn change(
    app: AppHandle,
    apply: impl FnOnce(&Library) -> Result<GroupView, String> + Send + 'static,
) -> Result<GroupView, String> {
    run_io(move || {
        let view = apply(&app.state::<Library>())?;
        let _ = app.emit("cutroom-shared-groups-changed", ());
        Ok(view)
    })
    .await
}

#[tauri::command]
pub(crate) async fn shared_group_create(app: AppHandle, name: String) -> Result<GroupView, String> {
    change(app, move |library| library.create_group(name)).await
}

#[tauri::command]
pub(crate) async fn shared_group_rename(
    app: AppHandle,
    id: Uuid,
    name: String,
) -> Result<GroupView, String> {
    change(app, move |library| library.rename_group(id, name)).await
}

#[tauri::command]
pub(crate) async fn shared_group_assign(
    app: AppHandle,
    project_ids: Vec<Uuid>,
    group_id: Uuid,
) -> Result<GroupView, String> {
    change(app, move |library| {
        library.assign_group(&project_ids, group_id)
    })
    .await
}
