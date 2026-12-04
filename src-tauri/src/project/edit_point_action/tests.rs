use super::super::{Edit, ProjectStore, model::Asset};
use serde_json::{Value, json};
use uuid::Uuid;

#[test]
fn numbered_commands_resolve_again_after_a_concurrent_insertion_and_reject_lost_targets() {
    let directory = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(directory.path().into());
    let scene = Uuid::new_v4();
    let asset_id = Uuid::new_v4();
    store
        .mutate(|project, media, _| {
            let asset: Asset = serde_json::from_value(json!({
                "id": asset_id, "kind": "video", "name": "example.mp4", "extension": "mp4",
                "durationMs": 5000, "hasAudio": false
            }))
            .unwrap();
            std::fs::write(asset.path_in(media), b"test source with known duration").unwrap();
            project.assets.push(asset);
            project.scenes.push(serde_json::from_value(json!({
            "id":scene, "revision":0, "text":"", "caption":"", "audio":null, "durationMs":5000,
            "visual":{"assetId":asset_id, "inMs":0, "trim":{"offsetMs":0,"outMs":5000}}
        })).unwrap());
            Ok(())
        })
        .unwrap();
    let edit = |value: Value| store.edit(serde_json::from_value(value).unwrap());
    for at_ms in [1000, 2000, 3000] {
        edit(json!({"type":"addEditPoint", "sceneId":scene, "expected":0, "atMs":at_ms})).unwrap();
    }
    let at_point = |number, expected, action: Value| {
        edit(
            json!({"type":"applyAtEditPoint", "number":number, "expected":expected, "action":action}),
        )
    };
    // Insert another instance of the same media at #1. #2 and #3 must follow the original footage.
    let inserted = at_point(1, 0, json!({"type":"insertVideo", "assetId":asset_id})).unwrap();
    assert_eq!(inserted.edit_points[1].at_ms, Some(7000));
    assert_eq!(inserted.edit_points[1].clip_at_ms, Some(1000));
    let subtitle = json!({"type":"addCaption", "text":"두 번째 지점"});
    assert!(at_point(2, 0, subtitle.clone()).is_err());
    let captioned = at_point(2, inserted.edit_points[1].expected.unwrap(), subtitle).unwrap();
    let cue = &captioned.project.scenes[0].settings.caption_cues[0];
    assert_eq!((cue.start_ms, cue.text.as_str()), (7000, "두 번째 지점"));
    let split = at_point(
        3,
        captioned.edit_points[2].expected.unwrap(),
        json!({"type":"splitClip"}),
    )
    .unwrap();
    assert_eq!(split.edit_points[2].at_ms, Some(8000));
    assert_eq!(split.edit_points[2].clip_at_ms, Some(0));
    // Remove the footage around #2 and verify a fresh revision cannot redirect the edit.
    let cut = edit(json!({"type":"deleteTrackRange", "sceneId":scene, "expected":split.project.scenes[0].revision,
        "track":0, "startMs":6500, "endMs":7400})).unwrap();
    assert!(cut.edit_points[1].problem.is_some());
    assert!(
        at_point(
            2,
            cut.project.scenes[0].revision,
            json!({"type":"splitClip"})
        )
        .is_err()
    );
    let token = serde_json::to_value(cut.undo.unwrap()).unwrap()["token"].clone();
    let restored = edit(json!({"type":"undo", "token":token})).unwrap();
    assert_eq!(restored.edit_points[1].at_ms, Some(7000));
    store.edit(Edit::RemoveEditPoint { number: 2 }).unwrap();
    assert!(
        at_point(
            2,
            restored.project.scenes[0].revision,
            json!({"type":"splitClip"})
        )
        .is_err()
    );
}
