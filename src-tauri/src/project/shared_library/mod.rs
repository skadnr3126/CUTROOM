//! Shared media is immutable. Projects store a managed source ID and keep their own placements.
mod catalog;
#[cfg(test)]
mod catalog_tests;
mod hierarchy;
mod native_import;
mod placement;
mod project_publish;
#[cfg(test)]
mod tests;

pub(crate) use catalog::Inventory;
pub(super) use catalog::{import_tree, list, organize, source};
pub(crate) use hierarchy::Organize;
pub(super) use native_import::import_paths_into;
pub(crate) use placement::{AudioTarget, Placement};
pub(super) use project_publish::{publish_folder, publish_into};

use super::{ProjectStore, files, model::Project, run_io, shared_groups};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

#[cfg(test)]
pub(super) fn import_paths(data: &Path, paths: &[PathBuf]) -> Result<Inventory, String> {
    import_paths_into(data, Uuid::nil(), paths, None)
}

pub(crate) fn media_dir(data: &Path) -> PathBuf {
    data.join("shared-library").join("media")
}

pub(super) fn resolve_paths(project: &mut Project, data: &Path) {
    let root = media_dir(data);
    for asset in &mut project.assets {
        if asset.shared_source_id.is_some() {
            asset.shared_media_dir = Some(root.clone());
        }
    }
}

#[tauri::command]
pub(crate) async fn shared_library_list(
    store: ProjectStore,
    group_id: Option<Uuid>,
) -> Result<Inventory, String> {
    run_io(move || {
        let group = shared_groups::resolve(&store.app_data, store.id, group_id)?;
        list(&store.app_data, group.id)
    })
    .await
}

#[tauri::command]
pub(crate) async fn shared_library_import(
    app: AppHandle,
    store: ProjectStore,
    folder_id: Option<Uuid>,
    group_id: Option<Uuid>,
) -> Result<Inventory, String> {
    run_io(move || {
        let group = shared_groups::resolve(&store.app_data, store.id, group_id)?;
        let Some(selected) = app
            .dialog()
            .file()
            .add_filter("영상, 이미지, 음성", files::MEDIA_EXTENSIONS)
            .blocking_pick_files()
        else {
            return list(&store.app_data, group.id);
        };
        let paths = selected
            .into_iter()
            .map(|entry| {
                entry
                    .into_path()
                    .map_err(|_| "이 기기에 있는 소스 파일을 선택해 주세요.".to_string())
            })
            .collect::<Result<Vec<_>, _>>()?;
        shared_groups::resolve(&store.app_data, store.id, Some(group.id))?;
        let inventory = import_paths_into(&store.app_data, group.id, &paths, folder_id)?;
        let _ = app.emit("cutroom-shared-sources-changed", ());
        Ok(inventory)
    })
    .await
}

#[tauri::command]
pub(crate) async fn shared_library_publish(
    app: AppHandle,
    store: ProjectStore,
    asset_ids: Vec<Uuid>,
    folder_id: Option<Uuid>,
    group_id: Option<Uuid>,
) -> Result<Inventory, String> {
    run_io(move || {
        let inventory = publish_into(&store, &asset_ids, folder_id, group_id)?;
        let _ = app.emit("cutroom-shared-sources-changed", ());
        Ok(inventory)
    })
    .await
}

#[tauri::command]
pub(crate) async fn shared_library_publish_folder(
    app: AppHandle,
    store: ProjectStore,
    project_folder_id: Uuid,
    dest_folder_id: Option<Uuid>,
    group_id: Option<Uuid>,
) -> Result<Inventory, String> {
    run_io(move || {
        let inventory = publish_folder(&store, project_folder_id, dest_folder_id, group_id)?;
        let _ = app.emit("cutroom-shared-sources-changed", ());
        Ok(inventory)
    })
    .await
}

#[tauri::command]
pub(crate) async fn shared_library_organize(
    app: AppHandle,
    store: ProjectStore,
    action: Organize,
    group_id: Option<Uuid>,
) -> Result<Inventory, String> {
    run_io(move || {
        let group = shared_groups::resolve(&store.app_data, store.id, group_id)?;
        let inventory = organize(&store.app_data, group.id, action)?;
        let _ = app.emit("cutroom-shared-sources-changed", ());
        Ok(inventory)
    })
    .await
}
