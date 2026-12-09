use super::*;
use std::{sync::Barrier, thread};

fn shared_command(data: &std::path::Path, request: Value) -> Result<Value, String> {
    let command: shared::Command = serde_json::from_value(request).map_err(|e| e.to_string())?;
    command.run(&ProjectStore::new(data.to_owned()), |_| {})
}

#[test]
fn mcp_project_group_selects_the_catalog_and_brief_and_detects_stale_writes() {
    use super::super::library::Library;

    let temp = tempfile::tempdir().unwrap();
    let library = Library::open(temp.path().into()).unwrap();
    let project = library.current().unwrap().id;
    let groups = |request| {
        serde_json::from_value::<groups::Command>(request)
            .unwrap()
            .run(&library, || {})
    };
    let run = |request| shared_command(temp.path(), request);
    let list = || run(json!({"action":"list_shared_sources"})).unwrap();
    let read = || run(json!({"action":"get_shared_guidelines"})).unwrap();
    let assign = |id: &Value| {
        groups(json!({"action":"assign_shared_group","projectIds":[project],"groupId":id}))
    };
    let write = |group: &Value, expected, text| {
        run(json!({
            "action":"set_shared_guidelines", "groupId":group,"expected":expected,"text":text
        }))
    };
    let first = read()["groupId"].clone();
    let folder = Uuid::new_v4();
    run(json!({"action":"organize_shared_library","groupId":first,
        "edit":{"type":"createFolder","id":folder,"parentId":null,"name":"오프닝"}}))
    .unwrap();
    write(&first, 0, "브랜드 A").unwrap();

    let created = groups(json!({"action":"create_shared_group","name":"브랜드 B"})).unwrap();
    let second = created["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| group["name"] == "브랜드 B")
        .unwrap()["id"]
        .clone();
    assert!(groups(json!({"action":"assign_shared_group","projectIds":[project,Uuid::new_v4()],"groupId":second})).is_err());
    assert_eq!(read()["groupId"], first);
    assign(&second).unwrap();
    assert_eq!(list()["folders"], json!([]));
    assert_eq!(read()["text"], "");
    write(&second, 0, "다른 채널").unwrap();
    assert!(write(&first, 1, "잘못된 대상").is_err());
    assert!(
        run(json!({"action":"organize_shared_library","groupId":first,
        "edit":{"type":"createFolder","id":Uuid::new_v4(),"parentId":null,"name":"과거 요청"}}))
        .is_err()
    );
    assert_eq!(list()["groupId"], second);
    assert_eq!(list()["folders"], json!([]));
    assert_eq!(read()["text"], "다른 채널");
    groups(json!({"action":"rename_shared_group","groupId":second,"name":"두 번째 채널"})).unwrap();
    assert_eq!(read()["groupName"], "두 번째 채널");
    assign(&first).unwrap();
    assert_eq!(read()["text"], "브랜드 A");
    assert_eq!(list()["folders"][0]["folderId"], json!(folder));
}

#[test]
fn publish_shared_folder_checks_project_and_returns_paths_under_destination() {
    use std::fs;

    let temp = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(temp.path().into());
    let media = store.media_dir();
    fs::create_dir_all(media.join("원본/도입/빈 폴더")).unwrap();
    fs::write(
        media.join("원본/도입/로고.png"),
        include_bytes!("../../../icons/32x32.png"),
    )
    .unwrap();
    let project = store.sync_media().unwrap().0;
    let selected = project
        .folders
        .iter()
        .find(|f| f.name == "도입")
        .unwrap()
        .id;
    let destination = Uuid::new_v4();
    shared_command(
        temp.path(),
        json!({"action":"organize_shared_library","edit":{
            "type":"createFolder","id":destination,"parentId":null,"name":"브랜드"
        }}),
    )
    .unwrap();
    let publish = |project_id, dest: Option<Uuid>| -> Result<Value, String> {
        let request = json!({"action":"publish_shared_folder","projectId":project_id,
            "projectFolderId":selected,"destFolderId":dest});
        let Command::PublishSharedFolder(folder) = serde_json::from_value(request).unwrap() else {
            panic!("expected publish_shared_folder");
        };
        shared::inventory(folder.apply(&store)?)
    };
    assert!(publish(Uuid::new_v4(), Some(destination)).is_err());
    assert!(publish(store.id, Some(Uuid::new_v4())).is_err());
    let list = shared_command(temp.path(), json!({"action":"list_shared_sources"})).unwrap();
    assert_eq!(list["folders"].as_array().unwrap().len(), 1);
    assert_eq!(list["sources"], json!([]));
    let saved = publish(store.id, Some(destination)).unwrap();
    assert!(
        saved["folders"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "/브랜드/도입/빈 폴더")
    );
    assert_eq!(saved["sources"][0]["path"], "/브랜드/도입/로고.png");
    let root = publish(store.id, None).unwrap();
    assert!(
        root["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["path"] == "/도입/로고.png"
                && s["sharedSourceId"] == saved["sources"][0]["sharedSourceId"])
    );
}

#[test]
fn shared_commands_browse_and_organize_named_locations_after_directory_import() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use std::fs;

    let data = tempfile::tempdir().unwrap();
    let input = tempfile::tempdir().unwrap();
    let tree = input.path().join("Brand");
    let child = tree.join("음향");
    fs::create_dir_all(child.join("빈 폴더")).unwrap();
    let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jh1sAAAAASUVORK5CYII=").unwrap();
    fs::write(tree.join("Logo.png"), &png).unwrap();
    fs::write(child.join("다른 이름.png"), &png).unwrap();
    let run = |request| shared_command(data.path(), request);
    let organize = |edit| run(json!({"action":"organize_shared_library","edit":edit}));
    let list = |path, recursive| {
        run(json!({"action":"list_shared_sources","folderPath":path,"recursive":recursive}))
            .unwrap()
    };
    let assets = Uuid::new_v4();
    organize(json!({"type":"createFolder","id":assets,"parentId":null,"name":"자료"})).unwrap();
    let all = run(json!({"action":"import_shared_sources","paths":[tree],"destFolderId":assets}))
        .unwrap();
    assert_eq!(all["sources"].as_array().unwrap().len(), 2);
    assert_eq!(all["folders"].as_array().unwrap().len(), 4);
    let root = list("/", false);
    assert_eq!(root["folders"].as_array().unwrap().len(), 1);
    assert_eq!(root["sources"], json!([]));
    let brand = list(r"\자료\bRaNd\", false);
    assert_eq!(brand["folderPath"], "/자료/Brand");
    assert_eq!(brand["folders"].as_array().unwrap().len(), 1);
    assert_eq!(brand["sources"].as_array().unwrap().len(), 1);
    let logo = &brand["sources"][0];
    assert_eq!(logo["path"], "/자료/Brand/Logo.png");
    let audio = list("/자료/BRAND/음향", true);
    assert_eq!(audio["folders"][0]["path"], "/자료/Brand/음향/빈 폴더");
    let alias = &audio["sources"][0];
    assert_eq!(alias["sharedSourceId"], logo["sharedSourceId"]);
    assert_ne!(alias["entryId"], logo["entryId"]);
    organize(json!({"type":"createFolder","id":Uuid::new_v4(),"parentId":assets,"name":"Brand2"}))
        .unwrap();
    organize(json!({"type":"moveEntries","entryIds":[alias["entryId"]],"folderId":assets}))
        .unwrap();
    organize(json!({"type":"renameEntry","id":alias["entryId"],"name":"새 이름.png"})).unwrap();
    let hits = list("/자료/brand", true);
    assert_eq!(hits["sources"].as_array().unwrap().len(), 1);
    assert_eq!(hits["folders"].as_array().unwrap().len(), 2);
    assert_eq!(
        list("/자료", false)["sources"][0]["path"],
        "/자료/새 이름.png"
    );
    assert!(
        organize(json!({"type":"moveFolder","id":assets,"parentId":audio["folderId"]})).is_err()
    );
    organize(json!({"type":"removeFolder","id":brand["folderId"]})).unwrap();
    assert!(run(json!({"action":"list_shared_sources","folderPath":"자료/Brand"})).is_err());
    assert_eq!(
        list("자료/음향", false)["folders"][0]["path"],
        "/자료/음향/빈 폴더"
    );
}

fn create(store: &ProjectStore, request: Value) -> Result<Value, String> {
    let Command::AddScene { project_id, text } = serde_json::from_value(request).unwrap() else {
        panic!("expected add_scene");
    };
    add_scene(store, project_id, text)
}

#[test]
fn add_scene_supports_blank_sections_and_rejects_invalid_requests_before_appending() {
    let directory = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(directory.path().into());
    let blank = json!({"action":"add_scene", "projectId":store.id});
    let result = create(&store, blank.clone()).unwrap();
    let project = store.load().unwrap();
    let first = &project.scenes[0];
    assert_eq!(
        result,
        json!({
            "saved":true, "projectId":store.id, "sceneId":first.id, "revision":first.revision
        })
    );
    assert!(first.settings.text.is_empty());
    let mut wrong_project = blank.clone();
    wrong_project["projectId"] = json!(Uuid::new_v4());
    assert!(create(&store, wrong_project).is_err());
    let mut whitespace = blank;
    whitespace["text"] = json!(" \n ");
    assert!(create(&store, whitespace).is_err());
    assert_eq!(store.load().unwrap().scenes.len(), 1);
}

#[test]
fn concurrent_add_scene_replies_identify_each_clients_own_section() {
    let directory = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(directory.path().into());
    let start = Barrier::new(2);
    let append = |text: &str| {
        start.wait();
        create(
            &store,
            json!({"action":"add_scene", "projectId":store.id, "text":text}),
        )
        .unwrap()
    };
    let scripts = ["첫째 대본\n다음 줄", "둘째 대본"];
    let results = thread::scope(|scope| {
        let first = scope.spawn(|| append(scripts[0]));
        let second = append(scripts[1]);
        [first.join().unwrap(), second]
    });
    let project = store.load().unwrap();
    assert_eq!(project.scenes.len(), 2);
    for (result, text) in results.iter().zip(scripts) {
        let id = serde_json::from_value(result["sceneId"].clone()).unwrap();
        assert_eq!(
            project.scenes[project.scene_index(id).unwrap()]
                .settings
                .text,
            text
        );
    }
}

#[test]
fn shared_search_and_placement_return_distinct_library_and_project_ids() {
    use super::super::shared_library;
    use base64::{Engine, engine::general_purpose::STANDARD};

    let temp = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(temp.path().into());
    let view = store.edit(Edit::AddScene { text: None }).unwrap();
    let scene_id = view.project.scenes[0].id;
    let path = temp.path().join("Intro-로고.png");
    let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jh1sAAAAASUVORK5CYII=").unwrap();
    std::fs::write(&path, png).unwrap();
    shared_library::import_paths(temp.path(), &[path]).unwrap();
    let find = |kind| {
        shared_command(
            temp.path(),
            json!({
                "action":"list_shared_sources","query":"intro","kind":kind
            }),
        )
        .unwrap()
    };
    assert!(find("video")["sources"].as_array().unwrap().is_empty());
    let hits = find("image");
    let shared_id = &hits["sources"][0]["sharedSourceId"];
    let read = |request| -> Result<Value, String> {
        let Command::GetAsset(target) =
            serde_json::from_value(request).map_err(|e| e.to_string())?
        else {
            panic!("expected get_asset")
        };
        target.read(&store, &store.load()?)
    };
    let source = json!({"action":"get_asset","sharedSourceId":shared_id,"groupId":hits["groupId"]});
    let raw = read(source.clone()).unwrap();
    assert!(raw["assetId"].is_null());
    assert_eq!(raw["available"], true);
    assert!(
        read(json!({"action":"get_asset","sharedSourceId":shared_id,"groupId":Uuid::new_v4()}))
            .is_err()
    );
    assert!(
        read(json!({"action":"get_asset","sharedSourceId":shared_id,"assetId":Uuid::new_v4()}))
            .is_err()
    );
    let clip_id = Uuid::new_v4();
    let place = |project_id, expected| {
        let command = serde_json::from_value(json!({
            "action":"place_shared_source", "projectId":project_id, "sceneId":scene_id,
            "sharedSourceId":shared_id, "expected":expected, "atMs":0, "clipId":clip_id
        }))
        .unwrap();
        let Command::PlaceSharedSource(placement) = command else {
            panic!("expected placement")
        };
        placement.apply(&store)
    };
    assert!(place(Uuid::new_v4(), 0).is_err());
    let response = place(store.id, 0).unwrap();
    assert_eq!(response["sharedSourceId"], *shared_id);
    assert_ne!(response["assetId"], *shared_id);
    assert_eq!(response["clipId"], json!(clip_id));
    assert_eq!(read(source).unwrap()["assetId"], response["assetId"]);
    assert_eq!(
        read(json!({"action":"get_asset","assetId":response["assetId"]})).unwrap()["path"],
        raw["path"]
    );
    let project = store.load().unwrap();
    assert_eq!(
        json!(project.scenes[0].settings.clips[0].visual.source.asset_id),
        response["assetId"]
    );
    assert!(place(store.id, 0).is_err());
}

#[test]
fn shared_audio_response_identifies_the_saved_bgm_clip_or_the_scene_audio_slot() {
    use super::super::{model::Asset, shared_library};
    let tmp = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(tmp.path().into());
    let scene_id = store
        .edit(Edit::AddScene { text: None })
        .unwrap()
        .project
        .scenes[0]
        .id;
    let asset_id = Uuid::new_v4();
    // One second of 8-bit mono PCM. The existing project binding knows its
    // duration even on test machines without an installed FFprobe.
    let wave = tmp.path().join("voice.wav");
    let mut pcm = b"RIFF\x64\x1f\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x40\x1f\0\0".to_vec();
    pcm.resize(44 + 8000, 128);
    std::fs::write(&wave, pcm).unwrap();
    let shared_id = shared_library::import_paths(tmp.path(), &[wave])
        .unwrap()
        .sources[0]
        .id;
    store
        .mutate(|p, _, _| {
            let bound: Asset = serde_json::from_value(json!({
                "id": asset_id, "sharedSourceId": shared_id, "name":"voice.wav", "extension":"wav",
                "kind":"audio", "durationMs":1000, "hasAudio":true
            }))
            .unwrap();
            p.assets.push(bound);
            Ok(())
        })
        .unwrap();
    let place = |target, expected, clip_id| {
        let cmd = serde_json::from_value(json!({
            "action":"place_shared_source", "projectId":store.id, "sceneId":scene_id,
            "sharedSourceId":shared_id, "expected":expected, "atMs":0, "clipId":clip_id, "audioTarget":target
        })).unwrap();
        let Command::PlaceSharedSource(placement) = cmd else {
            panic!("expected placement")
        };
        placement.apply(&store).unwrap()
    };
    let voice = place("scene", 0, Uuid::new_v4());
    assert_eq!(voice.get("clipId"), Some(&Value::Null));
    let bgm_id = Uuid::new_v4();
    let music = place("bgm", 1, bgm_id);
    let project = store.load().unwrap();
    assert_eq!(music["clipId"], json!(project.bgm[0].id));
    assert_eq!(project.bgm[0].id, bgm_id);
    assert_eq!(
        voice["assetId"],
        json!(project.scenes[0].settings.audio.unwrap().asset_id)
    );
    assert_eq!(voice["assetId"], music["assetId"]);
}
