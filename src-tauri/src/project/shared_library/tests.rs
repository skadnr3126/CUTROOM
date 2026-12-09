use super::*;
use crate::project::{Edit, model::Project, save};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use std::fs;

fn project_store(data: &Path) -> ProjectStore {
    let id = Uuid::new_v4();
    let dir = data.join(id.to_string());
    fs::create_dir_all(dir.join("media")).unwrap();
    save(&dir, &Project::default()).unwrap();
    let store = ProjectStore::at(data.to_owned(), dir, id);
    store.edit(Edit::AddScene { text: None }).unwrap();
    store.sync_media().unwrap();
    store
}

#[test]
fn switching_groups_keeps_existing_clips_and_checks_new_placements_even_for_bound_ids() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path();
    let store = project_store(data);
    let peer = project_store(data);
    let group = shared_groups::create(data, "방송".into()).unwrap().id;
    let image = data.join("로고.png");
    fs::write(&image, include_bytes!("../../../icons/32x32.png")).unwrap();
    let catalog = import_paths(data, std::slice::from_ref(&image)).unwrap();
    let shared = catalog.sources[0].id;
    let scene_id = store.load().unwrap().scenes[0].id;
    let place = |group_id: Option<Uuid>, expected| {
        store.edit(
            serde_json::from_value(json!({
                "type":"placeSharedSource", "groupId":group_id, "sharedSourceId":shared,
                "sceneId":scene_id, "expected":expected, "atMs":0, "clipId":Uuid::new_v4()
            }))
            .unwrap(),
        )
    };
    let placed = place(Some(Uuid::nil()), 0).unwrap();
    let bound = placed.project.assets[0].id;
    shared_groups::assign(data, &[store.id, peer.id], group).unwrap();
    assert!(list(data, group).unwrap().sources.is_empty());
    assert!(place(None, 1).is_err());
    assert!(publish_into(&store, &[bound], None, Some(group)).is_err());
    let loaded = store.sync_media().unwrap().0;
    let source = loaded.asset(bound).unwrap();
    assert!(!source.missing);
    assert_eq!(
        source.path_in(&store.media_dir()),
        catalog.sources[0].path_in(&catalog.media_dir)
    );
    assert_eq!(
        loaded.scenes[0].settings.clips[0].visual.source.asset_id,
        bound
    );
    assert_eq!(loaded.scenes[0].revision, 1);

    fs::create_dir_all(peer.media_dir()).unwrap();
    fs::copy(&image, peer.media_dir().join("채널 로고.png")).unwrap();
    let local = peer.sync_media().unwrap().0.assets[0].id;
    assert!(publish_into(&peer, &[local], None, Some(Uuid::nil())).is_err());
    let scoped = publish_into(&peer, &[local], None, Some(group)).unwrap();
    assert_eq!(scoped.group_id, group);
    assert_eq!(scoped.entries[0].name, "채널 로고.png");
    assert_eq!(scoped.sources[0].id, shared);
    assert_eq!(list(data, Uuid::nil()).unwrap().entries[0].name, "로고.png");
    assert!(place(Some(Uuid::nil()), 1).is_err());
    let placed = place(Some(group), 1).unwrap();
    assert_eq!(placed.project.scenes[0].settings.clips.len(), 2);
    assert_eq!(placed.project.assets.len(), 1);
    assert_eq!(fs::read_dir(media_dir(data)).unwrap().count(), 1);
}

#[test]
fn one_shared_image_used_by_two_projects_survives_reopen_drag_and_undo_without_media_copies() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path();
    let path = data.join("그림.png");
    let png=STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jh1sAAAAASUVORK5CYII=").unwrap();
    fs::write(&path, &png).unwrap();
    let inventory = import_paths(data, std::slice::from_ref(&path)).unwrap();
    let shared = inventory.sources[0].id;
    let inventory = import_paths(data, std::slice::from_ref(&path)).unwrap();
    assert_eq!(inventory.sources.len(), 1);
    assert_eq!(inventory.sources[0].id, shared);
    fs::remove_file(path).unwrap();
    let original = inventory.sources[0].path_in(&inventory.media_dir);
    let entry_id = inventory.entries[0].id;
    let mut projects = vec![];
    for _ in 0..2 {
        let store = project_store(data);
        let scene_id = store.load().unwrap().scenes[0].id;
        let place = |expected, track| {
            store.edit(serde_json::from_value(json!({
            "type":"placeSharedSource", "sharedSourceId":shared, "sceneId":scene_id, "expected":expected,
            "atMs":0, "clipId":Uuid::new_v4(), "track":track
        })).unwrap())
        };
        assert!(place(1, 0).is_err());
        assert!(store.load().unwrap().assets.is_empty());
        place(0, 0).unwrap();
        let view = place(1, 1).unwrap();
        assert_eq!(view.project.assets.len(), 1);
        let token = serde_json::to_value(view.undo.unwrap()).unwrap()["token"].clone();
        store
            .edit(serde_json::from_value(json!({"type":"undo","token":token})).unwrap())
            .unwrap();
        let p = store.sync_media().unwrap().0;
        let a = &p.assets[0];
        assert_eq!(a.shared_source_id, Some(shared));
        assert_eq!(a.path_in(&store.media_dir()), original);
        assert_eq!(p.scenes[0].settings.clips[0].visual.source.asset_id, a.id);
        assert!(p.scenes[0].settings.overlays.is_empty());
        assert!(!a.missing);
        assert_eq!(fs::read_dir(store.media_dir()).unwrap().count(), 0);
        let disk = fs::read_to_string(store.directory().join("project.json")).unwrap();
        assert!(!disk.contains("shared-library"));
        projects.push((store, a.id));
    }
    assert_ne!(projects[0].1, projects[1].1);
    let folder = Uuid::new_v4();
    for action in [
        json!({"type":"createFolder", "id":folder, "parentId":null, "name":"방송"}),
        json!({"type":"moveEntries", "entryIds":[entry_id], "folderId":folder}),
        json!({"type":"renameFolder", "id":folder, "name":"방송 자료"}),
        json!({"type":"renameEntry", "id":entry_id, "name":"방송 로고.png"}),
    ] {
        organize(data, Uuid::nil(), serde_json::from_value(action).unwrap()).unwrap();
    }
    let catalog = list(data, Uuid::nil()).unwrap();
    assert_eq!(catalog.entries[0].shared_source_id, shared);
    assert_eq!(catalog.entries[0].folder_id, Some(folder));
    for (store, local_id) in projects {
        let p = store.sync_media().unwrap().0;
        let bound = p.asset(local_id).unwrap();
        assert_eq!(
            p.scenes[0].settings.clips[0].visual.source.asset_id,
            local_id
        );
        assert_eq!(bound.path_in(&store.media_dir()), original);
        assert!(!bound.missing);
        assert_eq!(fs::read_dir(store.media_dir()).unwrap().count(), 0);
    }
    assert_eq!(fs::read_dir(media_dir(data)).unwrap().count(), 1);
    assert_eq!(fs::read(original).unwrap(), png);
}

#[test]
fn earlier_shared_overlay_fits_before_a_later_clip_and_duplicate_or_overlapping_edits_do_not_commit()
 {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let image = data.join("picture.png");
    fs::write(&image,STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jh1sAAAAASUVORK5CYII=").unwrap()).unwrap();
    let shared = import_paths(data, std::slice::from_ref(&image))
        .unwrap()
        .sources[0]
        .id;
    let mut revised = fs::read(&image).unwrap();
    revised.extend_from_slice(b"updated metadata");
    fs::write(&image, revised).unwrap();
    let revisions = import_paths(data, std::slice::from_ref(&image))
        .unwrap()
        .sources;
    assert_ne!(revisions[0].id, revisions[1].id);
    assert_eq!(revisions[0].name, "picture.png");
    assert_eq!(revisions[1].name, "picture (2).png");
    assert_eq!(import_paths(data, &[image]).unwrap().sources.len(), 2);
    let store = project_store(data);
    let scene = store.load().unwrap().scenes[0].id;
    let place = |clip_id: Uuid, expected: u32, at_ms: u64| {
        store.edit(Edit::PlaceSharedSource(Placement {
            group_id: None,
            shared_source_id: shared,
            scene_id: scene,
            expected,
            at_ms,
            track: Some(1),
            duration_ms: Some(1000),
            audio_target: None,
            clip_id,
        }))
    };
    let later = Uuid::new_v4();
    place(later, 0, 2500).unwrap();
    let earlier = Uuid::new_v4();
    let result = place(earlier, 1, 0).unwrap();
    let clips = &result.project.scenes[0].settings.overlays;
    assert_eq!((clips[0].id, clips[1].id), (earlier, later));
    assert!(place(later, 2, 1000).is_err());
    assert!(place(Uuid::new_v4(), 2, 1900).is_err());
    let p = store.load().unwrap();
    assert_eq!(p.scenes[0].revision, 2);
    assert_eq!(p.scenes[0].settings.overlays.len(), 2);
}

#[test]
#[ignore = "Requires CUTROOM_TEST_TOOLS with FFmpeg and FFprobe"]
fn shared_audio_can_be_placed_on_voice_and_bgm_using_the_same_reference() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let installed = PathBuf::from(std::env::var_os("CUTROOM_TEST_TOOLS").unwrap());
    let probe_name = format!("ffprobe{}", std::env::consts::EXE_SUFFIX);
    let tools = data.join("tools");
    fs::create_dir_all(&tools).unwrap();
    let probe = installed.join(&probe_name);
    if fs::hard_link(&probe, tools.join(&probe_name)).is_err() {
        fs::copy(&probe, tools.join(&probe_name)).unwrap();
    }
    let audio = data.join("tone.wav");
    let ff = installed.join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    let run = files::media_command(&ff)
        .args(["-v", "error", "-f", "lavfi", "-i", "sine=duration=1"])
        .arg(&audio)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let shared = import_paths(data, std::slice::from_ref(&audio))
        .unwrap()
        .sources[0]
        .id;
    fs::remove_file(audio).unwrap();
    let store = project_store(data);
    let scene = store.load().unwrap().scenes[0].id;
    let place = |expected, at_ms, target, id| {
        store.edit(Edit::PlaceSharedSource(Placement {
            group_id: None,
            shared_source_id: shared,
            scene_id: scene,
            expected,
            at_ms,
            track: None,
            duration_ms: None,
            audio_target: Some(target),
            clip_id: id,
        }))
    };
    place(0, 0, AudioTarget::Scene, Uuid::new_v4()).unwrap();
    let bgm = Uuid::new_v4();
    let result = place(1, 500, AudioTarget::Bgm, bgm).unwrap();
    assert_eq!(result.project.assets.len(), 1);
    assert_eq!(
        result.project.bgm[0].asset_id,
        result.project.scenes[0].settings.audio.unwrap().asset_id
    );
    assert_eq!(result.project.bgm[0].start.offset_ms, Some(500));
    assert_eq!(result.project.bgm[0].end.offset_ms, Some(1500));
    assert!(place(1, 500, AudioTarget::Bgm, bgm).is_err());
    assert_eq!(store.load().unwrap().bgm.len(), 1);
    assert_eq!(fs::read_dir(store.media_dir()).unwrap().count(), 0);
}
