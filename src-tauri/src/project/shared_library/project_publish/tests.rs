use super::publish_folder;
use crate::project::{
    ProjectStore,
    shared_library::{Organize, list, organize},
};
use serde_json::json;
use std::fs;
use uuid::Uuid;

const PNG: &[u8] = include_bytes!("../../../../icons/32x32.png");

#[test]
fn publishes_project_subtree_to_existing_shared_folder_without_changing_sources() {
    let temp = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(temp.path().into());
    let media = store.media_dir();
    fs::create_dir_all(media.join("현장/선택/스틸/빈 폴더")).unwrap();
    for path in [
        "현장/선택/표지.png",
        "현장/선택/스틸/표지.png",
        "현장/다른.png",
    ] {
        fs::write(media.join(path), PNG).unwrap();
    }
    let (project, _) = store.sync_media().unwrap();
    let folder = project
        .folders
        .iter()
        .find(|f| f.name == "선택")
        .unwrap()
        .id;
    let original = fs::read(store.directory().join("project.json")).unwrap();
    let destination = Uuid::new_v4();
    organize(
        temp.path(),
        Uuid::nil(),
        Organize::CreateFolder {
            id: destination,
            parent_id: None,
            name: "공통".into(),
        },
    )
    .unwrap();
    let first = publish_folder(&store, folder, Some(destination), None).unwrap();
    let imported = |parent, name| {
        first
            .folders
            .iter()
            .find(|f| f.parent_id == Some(parent) && f.name == name)
            .unwrap()
            .id
    };
    let selected = imported(destination, "선택");
    let stills = imported(selected, "스틸");
    imported(stills, "빈 폴더");
    assert_eq!(first.folders.len(), 4);
    assert_eq!(first.entries.len(), 2);
    assert_eq!(first.sources.len(), 1);
    for id in [selected, stills] {
        let file = first
            .entries
            .iter()
            .find(|e| e.folder_id == Some(id))
            .unwrap();
        assert_eq!(file.name, "표지.png");
        assert_eq!(file.shared_source_id, first.sources[0].id);
    }
    let next = publish_folder(&store, folder, Some(destination), None).unwrap();
    assert_eq!(
        serde_json::to_value(first).unwrap(),
        serde_json::to_value(next).unwrap()
    );
    assert_eq!(
        fs::read(store.directory().join("project.json")).unwrap(),
        original
    );
    assert_eq!(
        fs::read(media.join("현장/선택/스틸/표지.png")).unwrap(),
        PNG
    );
}

#[test]
fn publishes_empty_and_legacy_folders_and_rejects_incomplete_publication() {
    let temp = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(temp.path().into());
    fs::create_dir_all(store.media_dir()).unwrap();
    let root = Uuid::new_v4();
    let empty = Uuid::new_v4();
    let id = Uuid::new_v4();
    let project = json!({
        "title":"기존 프로젝트", "scenes":[], "folders":[{"id":root,"name":"자료"},{"id":empty,"parentId":root,"name":"빈 폴더"}],
        "assets":[
            {"id":id,"folderId":root,"name":"표시 이름","kind":"image","extension":"png","hasAudio":false},
            {"id":Uuid::new_v4(),"folderId":root,"name":"삭제된 카드","kind":"image","extension":"png","hasAudio":false,"removedFromBin":true}
        ]
    });
    fs::write(store.directory().join("project.json"), project.to_string()).unwrap();
    let only_empty = publish_folder(&store, empty, None, None).unwrap();
    assert!(only_empty.entries.is_empty());
    assert_eq!(only_empty.folders.len(), 1);
    let before = serde_json::to_value(only_empty).unwrap();
    assert!(
        publish_folder(&store, root, None, None)
            .err()
            .unwrap()
            .contains("표시 이름")
    );
    fs::write(store.media_dir().join(format!("{id}.png")), PNG).unwrap();
    assert!(publish_folder(&store, root, Some(Uuid::new_v4()), None).is_err());
    assert!(publish_folder(&store, Uuid::new_v4(), None, None).is_err());
    assert_eq!(
        before,
        serde_json::to_value(list(temp.path(), Uuid::nil()).unwrap()).unwrap()
    );
    let after = publish_folder(&store, root, None, None).unwrap();
    assert_eq!(after.folders.len(), 3);
    assert_eq!(after.entries.len(), 1);
    assert_eq!(after.entries[0].name, "표시 이름.png");
}
