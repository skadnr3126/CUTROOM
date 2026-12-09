use super::{Inventory, catalog, import_tree};
use crate::project::{
    ProjectStore, drop_tree::DropFolder, folders::SourceFolder, media_tree, model::Project,
    shared_groups,
};
use std::{collections::HashMap, path::Path};
use uuid::Uuid;

#[cfg(test)]
mod tests;

enum Selection<'a> {
    Sources(&'a [Uuid]),
    Folder(Uuid),
}

pub(in crate::project) fn publish_into(
    store: &ProjectStore,
    ids: &[Uuid],
    destination: Option<Uuid>,
    expected_group_id: Option<Uuid>,
) -> Result<Inventory, String> {
    publish(
        store,
        Selection::Sources(ids),
        destination,
        expected_group_id,
    )
}

pub(in crate::project) fn publish_folder(
    store: &ProjectStore,
    folder_id: Uuid,
    destination: Option<Uuid>,
    expected_group_id: Option<Uuid>,
) -> Result<Inventory, String> {
    publish(
        store,
        Selection::Folder(folder_id),
        destination,
        expected_group_id,
    )
}

// Project folder IDs locate the selection. Drop indexes describe paths relative to the shared destination.
fn collect_folders(
    project: &Project,
    root_id: Uuid,
    folders: &mut Vec<DropFolder>,
) -> Result<HashMap<Uuid, usize>, String> {
    let root = project
        .folders
        .iter()
        .find(|f| f.id == root_id)
        .ok_or("보낼 프로젝트 폴더를 찾을 수 없습니다.")?;
    let mut children: HashMap<Uuid, Vec<&SourceFolder>> = HashMap::new();
    for folder in &project.folders {
        if let Some(parent) = folder.parent_id {
            children.entry(parent).or_default().push(folder);
        }
    }
    let mut indexes = HashMap::new();
    let mut stack = vec![(root, None)];
    while let Some((folder, parent_index)) = stack.pop() {
        let index = folders.len();
        if indexes.insert(folder.id, index).is_some() {
            return Err("프로젝트 폴더 구조를 확인해 주세요.".into());
        }
        folders.push(DropFolder {
            name: folder.name.clone(),
            parent_index,
        });
        if let Some(branch) = children.get(&folder.id) {
            stack.extend(branch.iter().rev().map(|&child| (child, Some(index))));
        }
    }
    Ok(indexes)
}

fn publish(
    store: &ProjectStore,
    selection: Selection<'_>,
    destination: Option<Uuid>,
    expected_group_id: Option<Uuid>,
) -> Result<Inventory, String> {
    // Hold the same lock as edits until the importer has read all selected files.
    let _lock = store.lock_project()?;
    let group = shared_groups::resolve(&store.app_data, store.id, expected_group_id)?;
    let project = store.load()?;
    let directory = store.directory();
    media_tree::recover(&directory, project.media_transaction)?;
    let mut folders = Vec::new();
    let assets: Vec<_> = match selection {
        Selection::Sources(ids) => ids
            .iter()
            .map(|&id| project.asset(id).map(|a| (a, None)))
            .collect::<Result<_, _>>()?,
        Selection::Folder(id) => {
            let indexes = collect_folders(&project, id, &mut folders)?;
            project
                .assets
                .iter()
                .filter(|a| !a.removed_from_bin && a.shared_source_id.is_none())
                .filter_map(|asset| {
                    indexes
                        .get(&asset.folder_id?)
                        .map(|&index| (asset, Some(index)))
                })
                .collect()
        }
    };
    let mut files = Vec::with_capacity(assets.len());
    for (asset, parent) in assets {
        let path = if let Some(id) = asset.shared_source_id {
            catalog::source(&store.app_data, group.id, id)?.path_in(&store.media_dir())
        } else {
            media_tree::checked(&directory, &asset.project_relative_file())?
        };
        if asset.missing || asset.removed_from_bin || !path.is_file() {
            return Err(format!(
                "프로젝트 보관함에서 ‘{}’ 원본 파일을 확인해 주세요.",
                asset.name
            ));
        }
        let name = if Path::new(&asset.name)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(&asset.extension))
        {
            asset.name.clone()
        } else {
            format!("{}.{}", asset.name, asset.extension)
        };
        files.push((path, name, parent));
    }
    let inputs = files
        .iter()
        .map(|(path, name, parent)| (path.as_path(), name.as_str(), *parent))
        .collect::<Vec<_>>();
    import_tree(&store.app_data, group.id, destination, &folders, &inputs)
}
