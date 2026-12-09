use super::{Inventory, catalog::import_tree};
use crate::project::{drop_tree::DropFolder, media_tree::linked, model::Kind};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

/// Expand a filesystem selection into the same parent-first tree used by Explorer drops.
pub(in crate::project) fn import_paths_into(
    data: &Path,
    group_id: Uuid,
    paths: &[PathBuf],
    folder_id: Option<Uuid>,
) -> Result<Inventory, String> {
    let mut folders = Vec::new();
    let mut files = Vec::new();
    let mut pending: Vec<_> = paths
        .iter()
        .rev()
        .cloned()
        .map(|path| (path, None))
        .collect();
    while let Some((path, parent_index)) = pending.pop() {
        if !path.is_absolute() {
            return Err(format!("절대 경로를 입력해 주세요. {}", path.display()));
        }
        let metadata = fs::symlink_metadata(&path)
            .map_err(|e| format!("소스를 열 수 없습니다. {} ({e})", path.display()))?;
        // Do not descend into directory junctions. Explicit file links are valid media inputs.
        if linked(&metadata) && path.is_dir() {
            if parent_index.is_none() {
                return Err(format!(
                    "연결이 가리키는 원본을 선택해 주세요. {}",
                    path.display()
                ));
            }
            continue;
        }
        let supported = path
            .extension()
            .and_then(|v| v.to_str())
            .and_then(|ext| Kind::from_extension(&ext.to_ascii_lowercase()))
            .is_some();
        if !metadata.is_dir() && !(supported && (metadata.is_file() || path.is_file())) {
            if parent_index.is_none() {
                return Err(format!(
                    "지원하는 소스 형식이 아닙니다. ({})",
                    path.display()
                ));
            }
            continue;
        }
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or_else(|| format!("폴더나 파일 이름을 확인해 주세요. {}", path.display()))?
            .to_owned();
        if metadata.is_dir() {
            let index = folders.len();
            folders.push(DropFolder { name, parent_index });
            let read = fs::read_dir(&path).and_then(|entries| {
                entries
                    .map(|entry| entry.map(|v| v.path()))
                    .collect::<Result<Vec<_>, _>>()
            });
            let mut children =
                read.map_err(|e| format!("폴더를 읽을 수 없습니다. {} ({e})", path.display()))?;
            children.sort();
            pending.extend(children.into_iter().rev().map(|path| (path, Some(index))));
        } else {
            files.push((path, name, parent_index));
        }
    }
    let inputs = files
        .iter()
        .map(|(path, name, parent)| (path.as_path(), name.as_str(), *parent))
        .collect::<Vec<_>>();
    import_tree(data, group_id, folder_id, &folders, &inputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_native_folder_import_keeps_paths_empty_folders_and_one_copy() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("app");
        let input = dir.path().join("방송");
        fs::create_dir_all(input.join("시작/빈 폴더")).unwrap();
        fs::create_dir(input.join("마무리")).unwrap();
        for sub in ["시작", "마무리"] {
            fs::write(
                input.join(sub).join("로고.PNG"),
                include_bytes!("../../../icons/32x32.png"),
            )
            .unwrap();
        }
        fs::write(input.join("시작/메모.txt"), "촬영 메모").unwrap();
        let import =
            || import_paths_into(&data, Uuid::nil(), std::slice::from_ref(&input), None).unwrap();
        let before = import();
        let after = import();
        assert_eq!(after.sources.len(), 1);
        assert_eq!(after.sources[0].id, before.sources[0].id);
        assert_eq!(after.folders.len(), 4);
        let folder = |parent, name| {
            after
                .folders
                .iter()
                .find(|f| f.parent_id == parent && f.name == name)
                .unwrap()
                .id
        };
        let root = folder(None, "방송");
        let start = folder(Some(root), "시작");
        let end = folder(Some(root), "마무리");
        folder(Some(start), "빈 폴더");
        assert_eq!(after.entries.len(), 2);
        for id in [start, end] {
            let entry = after
                .entries
                .iter()
                .find(|e| e.folder_id == Some(id))
                .unwrap();
            assert_eq!(entry.name, "로고.PNG");
            assert_eq!(entry.shared_source_id, before.sources[0].id);
            assert!(before.entries.iter().any(|old| old.id == entry.id));
        }
        assert_eq!(fs::read_dir(after.media_dir).unwrap().count(), 1);
    }
}
