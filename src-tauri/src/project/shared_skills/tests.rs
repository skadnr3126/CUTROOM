use super::*;

fn create(group: Uuid, id: Uuid, name: &str) -> Value {
    json!({"action":"create_skill","groupId":group,"skillId":id,"name":name,
        "description":"브금 선곡과 배치","text":"  원본\n  지침\n","enabled":true})
}

fn send(store: &ProjectStore, json: Value) -> Result<Value, String> {
    run(store, serde_json::from_value(json).unwrap(), true, |_| {})
}

#[test]
fn writes_are_scoped_to_one_skill_and_history_survives_deletion() {
    let tmp = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(tmp.path().to_owned());
    let group = Uuid::nil();
    let id = Uuid::new_v4();
    let other = Uuid::new_v4();
    let first = create(group, id, " BGM ");
    let saved = run(
        &store,
        serde_json::from_value(first.clone()).unwrap(),
        true,
        |event| {
            assert_eq!(event, "cutroom-shared-skills-changed");
            assert!(tmp.path().join(FILE).exists());
        },
    )
    .unwrap();
    assert_eq!(saved["skill"]["name"], "BGM");
    assert_eq!(saved["skill"]["text"], first["text"]);
    assert_eq!(send(&store, first.clone()).unwrap(), saved);
    assert!(send(&store, create(group, other, "bgm")).is_err());
    send(&store, create(group, other, "대본")).unwrap();

    let mut edit = first.clone();
    edit["action"] = json!("update_skill");
    edit["expected"] = json!(1);
    edit["enabled"] = json!(false);
    edit["text"] = json!("새 지침");
    assert_eq!(send(&store, edit.clone()).unwrap()["currentRevision"], 2);
    edit["text"] = json!("다른 초안");
    assert!(send(&store, edit.clone()).is_err());
    edit["skillId"] = json!(other);
    edit["name"] = json!("대본");
    assert_eq!(send(&store, edit).unwrap()["currentRevision"], 2);
    let mut list = json!({"action":"list_skills","groupId":group});
    let before = send(&store, list.clone()).unwrap();
    assert_eq!(before["skills"][0]["enabled"], false);
    assert!(before["skills"][0].get("text").is_none());
    assert!(before["skills"][0].get("history").is_none());

    let delete = json!({"action":"delete_skill","groupId":group,"skillId":id,"expected":2});
    let deleted = send(&store, delete.clone()).unwrap();
    assert_eq!(deleted["skill"]["deleted"], true);
    assert!(send(&store, delete).is_err());
    assert_eq!(
        send(&store, list.clone()).unwrap()["skills"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    list["includeDeleted"] = json!(true);
    assert_eq!(send(&store, list).unwrap()["skills"][0]["deleted"], true);
    let previous = send(
        &store,
        json!({"action":"get_skill","groupId":group,
        "skillId":id,"revision":1}),
    )
    .unwrap();
    assert_eq!(previous["skill"], saved["skill"]);
    assert_eq!(previous["currentRevision"], 3);
    assert_eq!(previous["history"][0]["revision"], 3);
    assert!(previous["history"][0].get("text").is_none());
    let mut restore = json!({"action":"restore_skill","groupId":group,
        "skillId":id,"expected":3,"revision":3});
    assert!(send(&store, restore.clone()).is_err());
    restore["revision"] = json!(1);
    let restored = send(&store, restore.clone()).unwrap();
    assert_eq!(restored["currentRevision"], 4);
    assert_eq!(restored["history"].as_array().unwrap().len(), 4);
    assert_eq!(restored["skill"]["text"], first["text"]);
    assert_eq!(restored["skill"]["enabled"], true);
    assert_eq!(restored["skill"]["deleted"], false);
    assert!(send(&store, restore).is_err());
}

#[test]
fn home_and_editor_use_the_same_catalog_but_editor_cannot_cross_groups() {
    let tmp = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(tmp.path().to_owned());
    let group = shared_groups::create(tmp.path(), "가이드".into()).unwrap();
    let id = Uuid::new_v4();
    let command = create(group.id, id, "BGM");
    assert!(send(&store, command.clone()).is_err());
    let saved = run(
        &store,
        serde_json::from_value(command).unwrap(),
        false,
        |_| {},
    )
    .unwrap();
    send(&store, create(Uuid::nil(), id, "다른 그룹의 스킬")).unwrap();
    shared_groups::assign(tmp.path(), &[store.id], group.id).unwrap();
    let read = json!({"action":"get_skill","groupId":group.id,"skillId":id});
    assert_eq!(send(&store, read).unwrap(), saved);
    let stale = json!({"action":"delete_skill","groupId":Uuid::nil(),"skillId":id,"expected":1});
    assert!(send(&store, stale).is_err());
}

#[test]
fn failed_writes_do_not_emit_or_discard_data() {
    let tmp = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(tmp.path().to_owned());
    let group = Uuid::nil();
    let id = Uuid::new_v4();
    let mut command = create(group, id, "대본");
    for field in ["name", "description", "text"] {
        let mut empty = command.clone();
        empty[field] = json!("   ");
        assert!(send(&store, empty).is_err());
    }
    command["extra"] = json!("wrong");
    assert!(serde_json::from_value::<Request>(command).is_err());
    let corrupt = r#"{"skills":[{"id":"00000000-0000-0000-0000-000000000000","versions":[]}]}"#;
    fs::write(tmp.path().join(FILE), corrupt).unwrap();
    let request = serde_json::from_value(create(group, id, "대본")).unwrap();
    assert!(run(&store, request, true, |_| panic!("unexpected event")).is_err());
    assert_eq!(fs::read_to_string(tmp.path().join(FILE)).unwrap(), corrupt);
}
