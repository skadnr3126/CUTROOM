use super::super::{
    Edit, ProjectStore, model::Kind, shared_groups, shared_guidelines, shared_library,
};
use super::check_open_project;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

mod search;

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Command {
    ListSharedSources {
        group_id: Option<Uuid>,
        query: Option<String>,
        kind: Option<Kind>,
        folder_path: Option<String>,
        recursive: Option<bool>,
    },
    ImportSharedSources {
        group_id: Option<Uuid>,
        paths: Vec<PathBuf>,
        dest_folder_id: Option<Uuid>,
    },
    OrganizeSharedLibrary {
        group_id: Option<Uuid>,
        edit: shared_library::Organize,
    },
    GetSharedGuidelines {
        group_id: Option<Uuid>,
    },
    SetSharedGuidelines {
        group_id: Option<Uuid>,
        expected: u32,
        text: String,
    },
}

impl Command {
    pub(crate) fn execute(self, app: &AppHandle, store: &ProjectStore) -> Result<Value, String> {
        self.run(store, |event| {
            let _ = app.emit(event, ());
        })
    }

    pub(super) fn run(
        self,
        store: &ProjectStore,
        notify: impl FnOnce(&str),
    ) -> Result<Value, String> {
        let expected_group = match &self {
            Self::ListSharedSources { group_id, .. }
            | Self::ImportSharedSources { group_id, .. }
            | Self::OrganizeSharedLibrary { group_id, .. }
            | Self::GetSharedGuidelines { group_id }
            | Self::SetSharedGuidelines { group_id, .. } => *group_id,
        };
        let data = &store.app_data;
        let group = shared_groups::resolve(data, store.id, expected_group)?;
        let mut result = match self {
            Self::ListSharedSources {
                query,
                kind,
                folder_path,
                recursive,
                ..
            } => search::sources(
                shared_library::list(data, group.id)?,
                query.as_deref(),
                kind,
                folder_path.as_deref(),
                recursive.unwrap_or(true),
            ),
            Self::ImportSharedSources {
                paths,
                dest_folder_id,
                ..
            } => {
                let result =
                    shared_library::import_paths_into(data, group.id, &paths, dest_folder_id)?;
                notify("cutroom-shared-sources-changed");
                inventory(result)
            }
            Self::OrganizeSharedLibrary { edit, .. } => {
                let result = shared_library::organize(data, group.id, edit)?;
                notify("cutroom-shared-sources-changed");
                inventory(result)
            }
            Self::GetSharedGuidelines { .. } => Ok(json!(shared_guidelines::get(
                &shared_groups::storage_dir(data, group.id)
            )?)),
            Self::SetSharedGuidelines { expected, text, .. } => {
                let result = shared_guidelines::save(
                    &shared_groups::storage_dir(data, group.id),
                    expected,
                    text,
                )?;
                notify("cutroom-shared-guidelines-changed");
                Ok(json!(result))
            }
        }?;
        result["groupId"] = json!(group.id);
        result["groupName"] = json!(group.name);
        Ok(result)
    }
}

pub(super) fn inventory(inventory: shared_library::Inventory) -> Result<Value, String> {
    search::sources(inventory, None, None, None, true)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PublishFolder {
    project_id: Uuid,
    group_id: Option<Uuid>,
    project_folder_id: Uuid,
    dest_folder_id: Option<Uuid>,
}

impl PublishFolder {
    pub(super) fn apply(self, store: &ProjectStore) -> Result<shared_library::Inventory, String> {
        check_open_project(store, self.project_id)?;
        shared_library::publish_folder(
            store,
            self.project_folder_id,
            self.dest_folder_id,
            self.group_id,
        )
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Placement {
    project_id: Uuid,
    #[serde(flatten)]
    edit: shared_library::Placement,
}

impl Placement {
    pub(super) fn apply(self, store: &ProjectStore) -> Result<Value, String> {
        check_open_project(store, self.project_id)?;
        let edit = self.edit;
        let view = store.edit(Edit::PlaceSharedSource(edit))?;
        let scene = &view.project.scenes[view.project.scene_index(edit.scene_id)?];
        let asset = view
            .project
            .assets
            .iter()
            .find(|asset| asset.shared_source_id == Some(edit.shared_source_id))
            .ok_or("타임라인에 배치한 공용 소스를 찾을 수 없습니다.")?;
        // Dedicated scene audio has a single slot and stores no timeline clip ID.
        let clip_id = (!matches!(edit.audio_target, Some(shared_library::AudioTarget::Scene)))
            .then_some(edit.clip_id);
        Ok(json!({
            "saved":true, "projectId":self.project_id, "sceneId":edit.scene_id,
            "sharedSourceId":edit.shared_source_id, "assetId":asset.id, "clipId":clip_id,
            "revision":scene.revision
        }))
    }
}
