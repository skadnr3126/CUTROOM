use super::super::{Edit, ProjectStore, model::Project};
use serde_json::json;
use uuid::Uuid;

#[test]
fn edit_point_numbers_survive_reopen_and_do_not_reuse_deleted_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(dir.path().into());
    let project = store
        .edit(Edit::AddScene {
            text: Some("편집점 테스트".into()),
        })
        .unwrap()
        .project;
    let scene = &project.scenes[0];
    let add = |at_ms| Edit::AddEditPoint {
        scene_id: scene.id,
        expected: scene.revision,
        at_ms,
        clip_id: None,
    };
    let first = store.edit(add(500)).unwrap();
    assert_eq!(first.edit_points[0].at_ms, Some(500));
    let second = store.edit(add(1500)).unwrap();
    assert_eq!(second.edit_points[1].number, 2);
    assert_eq!(second.project.scenes[0].revision, scene.revision);
    store.edit(Edit::RemoveEditPoint { number: 2 }).unwrap();
    let reopened = ProjectStore::new(dir.path().into());
    assert_eq!(
        reopened
            .load()
            .unwrap()
            .resolve_edit_point(1)
            .unwrap()
            .at_ms,
        Some(500)
    );
    assert!(reopened.load().unwrap().resolve_edit_point(2).is_err());
    let view = reopened.edit(add(2500)).unwrap();
    assert_eq!(view.edit_points.last().unwrap().number, 3);
    assert!(reopened.edit(add(scene.settings.duration_ms)).is_err());
}

#[test]
fn points_follow_the_original_placement_and_never_jump_to_a_duplicate() {
    let scene_id = Uuid::new_v4();
    let video = Uuid::new_v4();
    let overlay = Uuid::new_v4();
    let mut p: Project = serde_json::from_value(json!({
        "title":"test", "assets":[{"id":video,"kind":"video","name":"v.mp4","extension":"mp4","durationMs":10000,"hasAudio":false}],
        "scenes":[{"id":scene_id,"revision":0,"text":"","caption":"","audio":null,"durationMs":5000,
            "visual":{"assetId":video,"inMs":1000,"trim":{"offsetMs":100,"outMs":5900}},
            "overlays":[{"id":overlay,"assetId":video,"inMs":500,"durationMs":2000,"startMs":500,"track":2,"size":50,"x":50,"y":50}]}]
    })).unwrap();
    p.add_edit_point(scene_id, 0, 1500, None).unwrap();
    p.add_edit_point(scene_id, 0, 1500, Some(scene_id)).unwrap();
    assert!(p.add_edit_point(scene_id, 1, 1500, None).is_err());
    assert!(p.add_edit_point(scene_id, 0, 80, Some(scene_id)).is_err());
    p.scenes[0].settings.overlays[0].start_ms += 300;
    p.scenes[0].settings.overlays[0].in_ms += 100;
    let pt = p.resolve_edit_point(1).unwrap();
    assert_eq!(
        (pt.clip_id, pt.at_ms, pt.clip_at_ms),
        (Some(overlay), Some(1700), Some(900))
    );
    // Same media, different placement. Replacing the overlay must not redirect its point.
    p.scenes[0].settings.overlays[0].id = Uuid::new_v4();
    assert!(p.resolve_edit_point(1).is_err());
    assert!(p.edit_point_views()[0].at_ms.is_none());
    assert_eq!(p.resolve_edit_point(2).unwrap().clip_id, Some(scene_id));
    p.scenes.clear();
    assert!(p.resolve_edit_point(2).is_err());
}

#[test]
fn splitting_one_marker_preserves_the_later_markers_on_the_right_fragment() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(dir.path().into());
    let scene = Uuid::new_v4();
    let video = Uuid::new_v4();
    store.mutate(|p, _, _| {
        p.assets.push(serde_json::from_value(json!({"id":video,"kind":"video","name":"v.mp4","extension":"mp4","durationMs":10000,"hasAudio":false})).unwrap());
        p.scenes.push(serde_json::from_value(json!({"id":scene,"revision":0,"text":"","caption":"","durationMs":5000,"audio":null,
            "visual":{"assetId":video,"inMs":1000,"trim":{"offsetMs":0,"outMs":6000}}})).unwrap());
        Ok(())
    }).unwrap();
    for at_ms in [1000, 2000, 3000] {
        store
            .edit(Edit::AddEditPoint {
                scene_id: scene,
                expected: 0,
                at_ms,
                clip_id: None,
            })
            .unwrap();
    }
    let cut = store
        .edit(Edit::SplitClip {
            scene_id: scene,
            expected: 0,
            clip_id: scene,
            at_ms: 1000,
        })
        .unwrap();
    let right_id = cut.project.scenes[0].settings.clips[1].id;
    for (index, pt) in cut.edit_points.iter().enumerate() {
        assert_eq!(pt.clip_id, Some(right_id));
        assert_eq!(pt.at_ms, Some(1000 + index as u64 * 1000));
        assert_eq!(pt.clip_at_ms, Some(index as u64 * 1000));
    }
    let reopened = store.load().unwrap();
    assert_eq!(
        reopened.resolve_edit_point(3).unwrap().clip_id,
        Some(right_id)
    );
}
