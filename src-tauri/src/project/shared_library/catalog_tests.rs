use super::{Organize, import_tree, list, organize};
use crate::project::drop_tree::DropFolder;
use serde_json::{Value, json};
use std::{fs, path::Path, sync::Barrier, thread};
use uuid::Uuid;

fn folder(name: &str, parent_index: Option<usize>) -> DropFolder {
    DropFolder {
        name: name.to_owned(),
        parent_index,
    }
}

fn png_file(root: &Path) -> std::path::PathBuf {
    let path = root.join("sample.png");
    fs::write(&path, include_bytes!("../../../icons/32x32.png")).unwrap();
    path
}

#[test]
fn concurrent_imports_into_distinct_groups_publish_one_blob_and_separate_folders() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path();
    let image = png_file(data);
    let group = crate::project::shared_groups::create(data, "인터뷰".into())
        .unwrap()
        .id;
    let ready = Barrier::new(2);
    let import = |id, name| {
        ready.wait();
        import_tree(
            data,
            id,
            None,
            &[folder(name, None)],
            &[(&image, "사진.png", Some(0))],
        )
        .unwrap()
    };
    let (first, second) = thread::scope(|scope| {
        let default = scope.spawn(|| import(Uuid::nil(), "기본 자료"));
        let interview = scope.spawn(|| import(group, "촬영 자료"));
        (default.join().unwrap(), interview.join().unwrap())
    });
    assert_eq!(first.sources[0].id, second.sources[0].id);
    assert_eq!(first.media_dir, second.media_dir);
    assert_eq!(fs::read_dir(first.media_dir).unwrap().count(), 1);
    assert_eq!(list(data, group).unwrap().folders[0].name, "촬영 자료");
    assert_eq!(
        list(data, Uuid::nil()).unwrap().folders[0].name,
        "기본 자료"
    );
    assert!(
        import_tree(
            data,
            group,
            Some(first.folders[0].id),
            &[folder("하위", None)],
            &[]
        )
        .is_err()
    );
    assert_eq!(list(data, group).unwrap().folders.len(), 1);
}

#[test]
fn flat_catalog_migrates_with_stable_references_and_aliases_reuse_one_blob() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path();
    let path = png_file(data);
    let first = import_tree(data, Uuid::nil(), None, &[], &[(&path, "기존.png", None)]).unwrap();
    let source = first.sources[0].id;
    let catalog_file = data.join("shared-library/catalog.json");
    let current: Value = serde_json::from_slice(&fs::read(&catalog_file).unwrap()).unwrap();
    fs::write(
        &catalog_file,
        serde_json::to_vec(&current["sources"]).unwrap(),
    )
    .unwrap();
    let old = list(data, Uuid::nil()).unwrap();
    assert_eq!(
        (
            old.sources[0].id,
            old.entries[0].id,
            old.entries[0].shared_source_id
        ),
        (source, source, source)
    );
    assert!(old.entries[0].folder_id.is_none());

    let folders = [
        folder("프로젝트", None),
        folder("배경", Some(0)),
        folder("빈 폴더", Some(0)),
    ];
    let files = [
        (&*path, "기존.png", Some(1)),
        (&*path, "다른 이름.png", Some(1)),
    ];
    let first = import_tree(data, Uuid::nil(), None, &folders, &files).unwrap();
    let second = import_tree(
        data,
        Uuid::nil(),
        None,
        &[
            folder("프로젝트", None),
            folder("배경", Some(0)),
            folder("빈 폴더", Some(0)),
        ],
        &files,
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(&first).unwrap(),
        serde_json::to_value(&second).unwrap()
    );
    assert_eq!(second.folders[2].parent_id, Some(second.folders[0].id));
    assert_eq!(second.entries.len(), 3);
    assert!(second.entries.iter().all(|e| e.shared_source_id == source));
    assert!(
        second.entries[1..]
            .iter()
            .all(|e| e.folder_id == Some(second.folders[1].id))
    );
    assert_eq!(second.sources.len(), 1);
    assert_eq!(fs::read_dir(second.media_dir).unwrap().count(), 1);
    assert_eq!(list(data, Uuid::nil()).unwrap().entries[0].id, source);
}

#[test]
fn invalid_batch_moves_and_cycles_do_not_commit_and_removal_keeps_children() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path();
    let path = png_file(data);
    let folders = [
        folder("작업", None),
        folder("사진", Some(0)),
        folder("사진", None),
    ];
    let items = [(&*path, "샷.png", None), (&*path, "샷.png", Some(0))];
    let view = import_tree(data, Uuid::nil(), None, &folders, &items).unwrap();
    let a = view.folders[0].id;
    let child = view.folders[1].id;
    let entry = view.entries[1].id;
    let file = data.join("shared-library/catalog.json");
    let before = fs::read(&file).unwrap();
    let action = |request| organize(data, Uuid::nil(), serde_json::from_value(request).unwrap());
    assert!(
        action(json!({"type":"moveEntries","entryIds":[entry,Uuid::new_v4()],"folderId":child}))
            .is_err()
    );
    assert!(action(json!({"type":"moveFolder","id":a,"parentId":child})).is_err());
    assert!(action(json!({"type":"renameFolder","id":a,"name":"../escaped"})).is_err());
    assert!(
        import_tree(
            data,
            Uuid::nil(),
            None,
            &[folder("잘못된 참조", Some(0))],
            &items
        )
        .is_err()
    );
    assert!(
        import_tree(
            data,
            Uuid::nil(),
            None,
            &folders,
            &[(&*path, "실패.png", Some(4))]
        )
        .is_err()
    );
    assert_eq!(before, fs::read(&file).unwrap());
    let after = action(json!({"type":"removeFolder","id":a})).unwrap();
    let promoted = after.folders.iter().find(|f| f.id == child).unwrap();
    assert_eq!((&*promoted.name, promoted.parent_id), ("사진 (2)", None));
    let promoted = after.entries.iter().find(|e| e.id == entry).unwrap();
    assert_eq!((&*promoted.name, promoted.folder_id), ("샷 (2).png", None));
    assert_eq!(promoted.shared_source_id, view.sources[0].id);
}

#[test]
fn concurrent_writers_keep_both_folder_and_import_changes() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path();
    let path = png_file(data);
    let ready = Barrier::new(2);
    thread::scope(|s| {
        s.spawn(|| {
            ready.wait();
            organize(
                data,
                Uuid::nil(),
                Organize::CreateFolder {
                    id: Uuid::new_v4(),
                    parent_id: None,
                    name: "새 폴더".into(),
                },
            )
            .unwrap();
        });
        s.spawn(|| {
            ready.wait();
            import_tree(
                data,
                Uuid::nil(),
                None,
                &[folder("샘플", None)],
                &[(&path, "이미지.png", Some(0))],
            )
            .unwrap();
        });
    });
    let view = list(data, Uuid::nil()).unwrap();
    assert_eq!(view.folders.len(), 2);
    let parent = view.folders.iter().find(|f| f.name == "샘플").unwrap().id;
    assert_eq!(view.entries[0].folder_id, Some(parent));
}

#[test]
fn colliding_original_names_reimport_the_same_entry_after_the_first_file_moves() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path();
    let image = png_file(data);
    let first = import_tree(data, Uuid::nil(), None, &[], &[(&image, "item.png", None)]).unwrap();
    let original = first.entries[0].id;
    let mut revised = fs::read(&image).unwrap();
    revised.extend_from_slice(b"new revision");
    fs::write(&image, revised).unwrap();
    let sources = [(&*image, "item (2).png", None), (&*image, "item.png", None)];
    let next = import_tree(data, Uuid::nil(), None, &[folder("보관", None)], &sources).unwrap();
    assert_eq!(next.entries.len(), 3);
    assert_eq!(next.entries[2].name, "item (3).png");
    assert_eq!(
        next.entries[1].shared_source_id,
        next.entries[2].shared_source_id
    );
    organize(
        data,
        Uuid::nil(),
        Organize::MoveEntries {
            entry_ids: vec![original],
            folder_id: Some(next.folders[0].id),
        },
    )
    .unwrap();
    let repeated = import_tree(data, Uuid::nil(), None, &[], &sources).unwrap();
    assert_eq!(repeated.entries.len(), 3);
    assert_eq!(repeated.entries[2].id, next.entries[2].id);
    assert_eq!(repeated.sources.len(), 2);
}
