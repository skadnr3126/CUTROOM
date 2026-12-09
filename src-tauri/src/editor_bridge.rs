use crate::project::{control, library::Library, shared_skills};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

mod recording;

#[derive(Deserialize)]
struct Request {
    token: String,
    command: Operation,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Operation {
    Project(control::Command),
    Shared(control::shared::Command),
    Skills(shared_skills::Request),
    Groups(control::groups::Command),
    Recording(recording::Command),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_requests_require_the_group_and_cannot_override_project_scope() {
        let group = Uuid::new_v4();
        let id = Uuid::new_v4();
        let parse = |command: Value| {
            serde_json::from_value::<Request>(json!({"token":"test","command":command}))
                .map(|r| r.command)
        };
        for request in [
            json!({"action":"list_skills","groupId":group,"includeDeleted":true}),
            json!({"action":"get_skill","groupId":group,"skillId":id,"revision":1}),
            json!({"action":"create_skill","groupId":group,"skillId":id,"name":"음악",
                "description":"선곡","text":"첫 곡","enabled":true}),
            json!({"action":"update_skill","groupId":group,"skillId":id,"expected":1,
                "name":"음악","description":"선곡","text":"다음 곡","enabled":false}),
            json!({"action":"delete_skill","groupId":group,"skillId":id,"expected":2}),
            json!({"action":"restore_skill","groupId":group,"skillId":id,"expected":3,"revision":1}),
        ] {
            assert!(matches!(parse(request.clone()), Ok(Operation::Skills(_))));
            let mut invalid = request.clone();
            invalid.as_object_mut().unwrap().remove("groupId");
            assert!(parse(invalid).is_err());
            let mut invalid = request.clone();
            invalid["expectedProjectGroup"] = json!(false);
            assert!(parse(invalid).is_err());
            if request.get("expected").is_some() {
                let mut invalid = request;
                invalid.as_object_mut().unwrap().remove("expected");
                assert!(parse(invalid).is_err());
            }
        }
    }

    #[test]
    fn request_routes_project_and_shared_commands_without_changing_the_wire_format() {
        let parse = |command: Value| {
            serde_json::from_value::<Request>(json!({
                "token":"test", "command":command
            }))
            .map(|request| request.command)
        };
        assert!(matches!(
            parse(json!({"action":"timeline"})),
            Ok(Operation::Project(control::Command::Timeline))
        ));
        assert!(matches!(
            parse(json!({"action":"list_shared_sources","kind":"image"})),
            Ok(Operation::Shared(
                control::shared::Command::ListSharedSources { .. }
            ))
        ));
        assert!(matches!(
            parse(json!({"action":"set_shared_guidelines","expected":2,"text":"새 방향"})),
            Ok(Operation::Shared(
                control::shared::Command::SetSharedGuidelines { .. }
            ))
        ));
        let id = Uuid::new_v4();
        assert!(matches!(
            parse(
                json!({"action":"place_shared_source","projectId":id,"sceneId":id,
            "sharedSourceId":id,"clipId":id,"expected":0,"atMs":125})
            ),
            Ok(Operation::Project(control::Command::PlaceSharedSource(_)))
        ));
        assert!(
            parse(json!({"action":"set_shared_guidelines","text":"missing revision"})).is_err()
        );
        assert!(parse(json!({"action":"list_shared_sources","kind":"unknown"})).is_err());
        assert!(matches!(
            parse(json!({"action":"assign_shared_group","projectIds":[id],"groupId":id})),
            Ok(Operation::Groups(control::groups::Command::AssignSharedGroup { .. }))
        ));
        assert!(matches!(
            parse(json!({"action":"get_pending_recording","projectId":id})),
            Ok(Operation::Recording(recording::Command::GetPendingRecording { .. }))
        ));
        let mut save = json!({"action":"save_recording", "projectId":id,
            "recordingId":Uuid::new_v4(), "startMs":300, "endMs":900});
        assert!(matches!(
            parse(save.clone()),
            Ok(Operation::Recording(recording::Command::SaveRecording { .. }))
        ));
        save["path"] = json!("unrelated.mp4");
        assert!(parse(save).is_err());
        let mut batch = json!({"action":"save_recording_ranges", "projectId":id,
            "recordingId":Uuid::new_v4(), "folderId":Uuid::new_v4(), "ranges":[
                {"startMs":300, "endMs":900}, {"startMs":100, "endMs":500}
            ]});
        assert!(matches!(
            parse(batch.clone()),
            Ok(Operation::Recording(recording::Command::SaveRecordingRanges { ranges, .. }))
                if ranges.len() == 2 && ranges[0].start_ms == 300 && ranges[1].start_ms == 100
        ));
        batch["ranges"][1]["startMs"] = json!(-1);
        assert!(parse(batch).is_err());
    }
}

fn handle(socket: &mut TcpStream, app: &AppHandle, token: &str) -> Result<Value, String> {
    socket
        .set_read_timeout(Some(Duration::from_secs(4)))
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    BufReader::new(&mut *socket)
        .take(1_048_577)
        .read_until(b'\n', &mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 1_048_576 || bytes.last() != Some(&b'\n') {
        return Err("잘못된 요청 길이입니다.".into());
    }
    let request: Request =
        serde_json::from_slice(&bytes).map_err(|_| "요청 형식이 잘못되었습니다.")?;
    if request.token != token {
        return Err("인증에 실패했습니다.".into());
    }
    match request.command {
        Operation::Project(command) => {
            let library = app.state::<Library>();
            let store = match &command {
                control::Command::RegisterOutput { project_id, .. } => {
                    library.by_id(*project_id)?
                }
                _ => library.current()?,
            };
            control::execute(app, &store, command)
        }
        Operation::Shared(command) => command.execute(app, &app.state::<Library>().current()?),
        Operation::Skills(request) => {
            let store = app.state::<Library>().current()?;
            shared_skills::run(&store, request, true, |event| {
                let _ = app.emit(event, ());
            })
        }
        Operation::Recording(command) => command.execute(app, &app.state::<Library>().current()?),
        Operation::Groups(command) => command.run(&app.state::<Library>(), || {
            let _ = app.emit("cutroom-shared-groups-changed", ());
        }),
    }
}

pub(crate) fn start(app: AppHandle, data: &Path) -> io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let token = Uuid::new_v4().to_string();
    std::fs::create_dir_all(data)?;
    let mut file = tempfile::NamedTempFile::new_in(data)?;
    serde_json::to_writer(
        &mut file,
        &json!({"port":listener.local_addr()?.port(),"token":token}),
    )?;
    file.persist(data.join("editor-control.json"))?;
    std::thread::Builder::new()
        .name("editor-control".into())
        .spawn(move || {
            // One worker owns each request so that reading the timeline remains possible during export.
            for stream in listener.incoming().flatten() {
                let app = app.clone();
                let token = token.clone();
                std::thread::spawn(move || {
                    let mut stream = stream;
                    let response = match handle(&mut stream, &app, &token) {
                        Ok(value) => json!({"result":value}),
                        Err(error) => json!({"error":error}),
                    };
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                    let _ = serde_json::to_writer(&mut stream, &response);
                    let _ = stream.write_all(b"\n");
                });
            }
        })?;
    Ok(())
}
