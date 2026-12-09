//! Capture the composed editor viewport, including hardware video and subtitle layers.
use super::super::{ProjectStore, model::Project};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{sync::mpsc, time::Duration};
use tauri::{AppHandle, Emitter, Listener, WebviewWindow};
use uuid::Uuid;

pub(crate) fn request(
    app: &AppHandle,
    store: &ProjectStore,
    project: &Project,
    scene_id: Option<Uuid>,
    at_ms: Option<u64>,
) -> Result<Value, String> {
    let target = match (scene_id, at_ms) {
        (None, None) => None,
        (Some(id), Some(ms)) => {
            let scene = &project.scenes[project.scene_index(id)?];
            if ms >= scene.settings.duration_ms {
                return Err("재생 위치가 구간 밖입니다.".into());
            }
            Some(json!({"sceneId":id, "atMs":ms, "revision":scene.revision}))
        }
        _ => return Err("sceneId와 atMs를 함께 지정해 주세요.".into()),
    };
    let nonce = Uuid::new_v4();
    let (tx, rx) = mpsc::channel();
    let listener = app.listen(format!("cutroom-preview-{nonce}"), move |event| {
        let _ = tx.send(event.payload().to_owned());
    });
    // sync_media can have reported a file change just before this request.
    let stamps: Vec<_> = project
        .assets
        .iter()
        .filter_map(|a| a.disk.as_ref().map(|disk| (a.id, disk)))
        .collect();
    let result = app
        .emit_to(
            "main",
            "cutroom-preview-request",
            json!({
                "nonce":nonce, "session":store.session, "target":target, "stamps":stamps
            }),
        )
        .map_err(|e| e.to_string())
        .and_then(|()| {
            rx.recv_timeout(Duration::from_secs(16)).map_err(|_| {
                "미리보기 응답 시간이 초과되었습니다. 편집 화면을 확인해 주세요.".to_owned()
            })
        });
    app.unlisten(listener);
    let mut reply: Value = serde_json::from_str(&result?).map_err(|e| e.to_string())?;
    if reply["session"] != json!(store.session) {
        return Err("편집 중인 프로젝트가 바뀌었습니다.".into());
    }
    if let Some(error) = reply["error"].as_str() {
        return Err(error.to_owned());
    }
    if let Some(target) = target {
        for key in ["sceneId", "atMs", "revision"] {
            if reply[key] != target[key] {
                return Err("캡처 중 재생 위치나 구간이 바뀌었습니다.".into());
            }
        }
    }
    reply.as_object_mut().unwrap().remove("session");
    reply["projectId"] = json!(store.id);
    Ok(reply)
}

#[derive(Deserialize)]
pub(crate) struct PreviewRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[tauri::command]
pub(crate) async fn capture_preview_frame(
    window: WebviewWindow,
    store: ProjectStore,
    rect: PreviewRect,
) -> Result<String, String> {
    if window.label() != "main"
        || rect.x < 0.0
        || rect.y < 0.0
        || rect.width < 1.0
        || rect.height < 1.0
    {
        return Err("편집본 미리보기 영역이 보이지 않습니다.".into());
    }
    let _ = store; // The ProjectStore command argument verifies the editor session.
    super::super::run_io(move || screenshot(window, rect)).await
}

#[cfg(windows)]
fn screenshot(window: WebviewWindow, rect: PreviewRect) -> Result<String, String> {
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows_core::{HSTRING, w};

    let params = json!({
        "format":"png", "fromSurface":true, "captureBeyondViewport":false,
        "clip":{"x":rect.x, "y":rect.y, "width":rect.width, "height":rect.height, "scale":1}
    })
    .to_string();
    let (tx, rx) = mpsc::channel();
    window
        .with_webview(move |webview| {
            let done = tx.clone();
            let callback = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |status, reply| {
                    let _ = done.send(status.map(|()| reply).map_err(|e| e.to_string()));
                    Ok(())
                },
            ));
            // Access the COM controller only on the webview thread. The waiter runs off it.
            let result = unsafe {
                webview.controller().CoreWebView2().and_then(|core| {
                    core.CallDevToolsProtocolMethod(
                        w!("Page.captureScreenshot"),
                        &HSTRING::from(params),
                        &callback,
                    )
                })
            };
            if let Err(error) = result {
                let _ = tx.send(Err(error.to_string()));
            }
        })
        .map_err(|e| e.to_string())?;
    let reply = rx
        .recv_timeout(Duration::from_secs(6))
        .map_err(|_| "WebView 미리보기 캡처 시간이 초과되었습니다.".to_owned())??;
    #[derive(Deserialize)]
    struct Screenshot {
        data: String,
    }
    serde_json::from_str::<Screenshot>(&reply)
        .map(|image| image.data)
        .map_err(|_| "WebView에서 미리보기 PNG를 받지 못했습니다.".to_owned())
}

#[cfg(not(windows))]
fn screenshot(_: WebviewWindow, _: PreviewRect) -> Result<String, String> {
    Err("미리보기 캡처는 Windows 컷룸에서 지원됩니다.".into())
}
