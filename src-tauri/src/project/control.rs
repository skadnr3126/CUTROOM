//! Local editing commands share the editor's revision checks, history and renderer.
use super::{
    Edit, ProjectStore, bgm, caption_track::CaptionCue,
    clip_volume::{ClipVolume, ClipVolumeTarget},
    cut_range::{ClipRange, CutDisposition},
    files, scene_tools::SceneTool,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Listener};
use uuid::Uuid;

#[cfg(test)]
mod tests;
mod asset;
pub(crate) mod shared;
pub(crate) mod groups;

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Command {
    Timeline,
    AddScene {
        project_id: Uuid,
        text: Option<String>,
    },
    ListEditPoints {
        project_id: Uuid,
    },
    ResolveEditPoint {
        project_id: Uuid,
        number: u32,
    },
    AddEditPoint {
        project_id: Uuid,
        scene_id: Uuid,
        expected: u32,
        at_ms: u64,
        clip_id: Option<Uuid>,
    },
    RemoveEditPoint {
        project_id: Uuid,
        number: u32,
    },
    ApplyAtEditPoint {
        project_id: Uuid,
        number: u32,
        expected: u32,
        edit: super::edit_point_action::Action,
    },
    ListBinVideos,
    ListBinSources,
    PublishSharedSources {
        project_id: Uuid,
        group_id: Option<Uuid>,
        asset_ids: Vec<Uuid>,
        dest_folder_id: Option<Uuid>,
    },
    PublishSharedFolder(shared::PublishFolder),
    PlaceSharedSource(shared::Placement),
    RemoveBinSources {
        project_id: Uuid,
        asset_ids: Vec<Uuid>,
    },
    InsertVideo {
        project_id: Uuid,
        scene_id: Uuid,
        expected: u32,
        asset_id: Uuid,
        at_ms: u64,
    },
    ListBgm,
    SetBgm {
        project_id: Uuid,
        clip: bgm::Clip,
        expected: Option<bgm::Clip>,
    },
    DeleteBgm {
        project_id: Uuid,
        expected: bgm::Clip,
    },
    CapturePreview {
        scene_id: Option<Uuid>,
        at_ms: Option<u64>,
    },
    GetSelection,
    GetAsset(asset::Target),
    Scene {
        scene_id: Uuid,
    },
    SetSceneScript {
        scene_id: Uuid,
        expected: u32,
        text: String,
    },
    GetClipVolume {
        project_id: Uuid,
        scene_id: Uuid,
        target: ClipVolumeTarget,
    },
    SetClipVolume {
        project_id: Uuid,
        scene_id: Uuid,
        expected: u32,
        target: ClipVolumeTarget,
        volume: ClipVolume,
    },
    SplitClip {
        project_id: Uuid,
        scene_id: Uuid,
        expected: u32,
        clip_id: Uuid,
        at_ms: u64,
    },
    CutClipRange {
        project_id: Uuid,
        scene_id: Uuid,
        expected: u32,
        range: ClipRange,
        disposition: CutDisposition,
        folder_id: Option<Uuid>,
    },
    DeleteTrackRange {
        project_id: Uuid,
        scene_id: Uuid,
        expected: u32,
        track: u32,
        start_ms: u64,
        end_ms: u64,
    },
    RenameScene {
        scene_id: Uuid,
        expected: u32,
        name: String,
    },
    MoveScene {
        scene_id: Uuid,
        target_id: Uuid,
        after: bool,
    },
    Captions {
        scene_id: Uuid,
        expected: u32,
        cues: Vec<CaptionCue>,
        at_ms: Option<u64>,
    },
    AddCaption {
        scene_id: Uuid,
        expected: u32,
        at_ms: u64,
        text: String,
    },
    DeleteCaption {
        scene_id: Uuid,
        expected: u32,
        start_ms: u64,
        end_ms: u64,
    },
    Seek {
        scene_id: Uuid,
        at_ms: u64,
    },
    ImportAss {
        scene_id: Uuid,
        expected: u32,
        path: PathBuf,
    },
    RegisterOutput {
        project_id: Uuid,
        job_id: Uuid,
        path: PathBuf,
        title: Option<String>,
        folder_id: Option<Uuid>,
    },
    ImportVideo {
        path: PathBuf,
    },
    ReplaceVideo {
        scene_id: Uuid,
        expected: u32,
        asset_id: Uuid,
    },
    ExportScene {
        scene_id: Uuid,
        expected: u32,
        path: PathBuf,
    },
}

fn selection(app: &AppHandle, store: &ProjectStore) -> Result<Value, String> {
    let nonce = Uuid::new_v4().to_string();
    let response = format!("cutroom-selection-{nonce}");
    let (send, recv) = std::sync::mpsc::channel();
    let listener = app.listen(response, move |event| {
        let _ = send.send(event.payload().to_owned());
    });
    let result = app
        .emit_to("main", "cutroom-selection-request", nonce)
        .map_err(|e| e.to_string())
        .and_then(|()| {
            recv.recv_timeout(std::time::Duration::from_secs(4))
                .map_err(|_| "편집 화면의 선택 상태를 확인할 수 없습니다.".to_owned())
        });
    app.unlisten(listener);
    let mut value: Value =
        serde_json::from_str(&result?).map_err(|_| "선택 상태를 읽을 수 없습니다.")?;
    if value.as_object_mut().and_then(|v| v.remove("session")) != Some(json!(store.session)) {
        return Err("열린 프로젝트가 바뀌었습니다. 다시 조회해 주세요.".into());
    }
    Ok(value)
}

pub(crate) fn check_open_project(store: &ProjectStore, project_id: Uuid) -> Result<(), String> {
    if store.id != project_id {
        return Err("열린 프로젝트가 바뀌었습니다. 타임라인을 다시 조회해 주세요.".into());
    }
    Ok(())
}

fn add_scene(store: &ProjectStore, project_id: Uuid, text: Option<String>) -> Result<Value, String> {
    check_open_project(store, project_id)?;
    let view = store.edit(Edit::AddScene { text })?;
    let scene = view.project.scenes.last().ok_or("생성한 구간을 찾을 수 없습니다.")?;
    Ok(json!({
        "saved": true, "projectId": project_id, "sceneId": scene.id, "revision": scene.revision
    }))
}

fn edit_clip(
    app: &AppHandle,
    store: &ProjectStore,
    project_id: Uuid,
    scene_id: Uuid,
    edit: Edit,
) -> Result<Value, String> {
    check_open_project(store, project_id)?;
    let (view, saved_cuts) = store.edit_with_saved_cuts(edit)?;
    let scene = &view.project.scenes[view.project.scene_index(scene_id)?];
    let _ = app.emit("cutroom-project-changed", ());
    Ok(json!({
        "saved": true, "sceneId": scene.id, "revision": scene.revision,
        "savedAssetId": saved_cuts.first()
    }))
}

pub(crate) fn execute(
    app: &AppHandle,
    store: &ProjectStore,
    command: Command,
) -> Result<Value, String> {
    let (project, changed) = store.sync_media()?;
    if changed {
        let _ = app.emit("cutroom-project-changed", ());
    }
    let (edited, focus) = match command {
        Command::ListEditPoints { project_id } => {
            check_open_project(store, project_id)?;
            return Ok(json!({"projectId":project_id, "editPoints":project.edit_point_views()}));
        }
        Command::ResolveEditPoint { project_id, number } => {
            check_open_project(store, project_id)?;
            let point = project.resolve_edit_point(number)?;
            return Ok(json!({"projectId":project_id, "editPoint":point}));
        }
        Command::AddEditPoint { project_id, scene_id, expected, at_ms, clip_id } => {
            check_open_project(store, project_id)?;
            let view = store.edit(Edit::AddEditPoint { scene_id, expected, at_ms, clip_id })?;
            let _ = app.emit("cutroom-project-changed", ());
            let point = view.edit_points.last().ok_or("저장한 편집점을 찾을 수 없습니다.")?;
            return Ok(json!({"projectId":project_id, "saved":true, "editPoint":point}));
        }
        Command::RemoveEditPoint { project_id, number } => {
            check_open_project(store, project_id)?;
            (Some(store.edit(Edit::RemoveEditPoint { number })?), None)
        }
        Command::ApplyAtEditPoint { project_id, number, expected, edit } => {
            check_open_project(store, project_id)?;
            let scene_id = project.resolve_edit_point(number)?.scene_id;
            let view = store.edit(Edit::ApplyAtEditPoint { number, expected, action: edit })?;
            let _ = app.emit("cutroom-project-changed", ());
            let revision = view.project.scenes[view.project.scene_index(scene_id)?].revision;
            return Ok(json!({"projectId":project_id, "number":number, "sceneId":scene_id,
                "revision":revision, "saved":true}));
        }
        Command::PlaceSharedSource(placement) => {
            let result = placement.apply(store)?;
            let _ = app.emit("cutroom-project-changed", ());
            return Ok(result);
        }
        Command::PublishSharedSources { project_id, group_id, asset_ids, dest_folder_id } => {
            check_open_project(store, project_id)?;
            let result = super::shared_library::publish_into(store, &asset_ids, dest_folder_id, group_id)?;
            let _ = app.emit("cutroom-shared-sources-changed", ());
            return shared::inventory(result);
        }
        Command::PublishSharedFolder(request) => {
            let result = request.apply(store)?;
            let _ = app.emit("cutroom-shared-sources-changed", ());
            return shared::inventory(result);
        }
        Command::ListBinSources => {
            let sources: Vec<_> = project.assets.iter().filter(|asset| !asset.removed_from_bin && asset.shared_source_id.is_none())
                .map(|asset| json!({
                    "assetId": asset.id, "name": asset.name, "kind": asset.kind,
                    "folderId": asset.folder_id, "missing": asset.missing,
                }))
                .collect();
            return Ok(json!({"projectId": store.id, "sources": sources}));
        }
        Command::RemoveBinSources { project_id, asset_ids } => {
            check_open_project(store, project_id)?;
            (Some(store.edit(Edit::RemoveSources { ids: asset_ids })?), None)
        }
        Command::ListBinVideos => {
            let videos: Vec<_> = project.assets.iter()
                .filter(|a| a.kind == super::model::Kind::Video && !a.removed_from_bin && !a.missing && a.shared_source_id.is_none())
                .map(|a| json!({"assetId":a.id,"name":a.name,"folderId":a.folder_id,"durationMs":a.duration_ms}))
                .collect();
            return Ok(json!({"projectId":store.id,"videos":videos}));
        }
        Command::InsertVideo { project_id, scene_id, expected, asset_id, at_ms } => {
            let clip_id = Uuid::new_v4();
            let mut result = edit_clip(app, store, project_id, scene_id, Edit::InsertVideo {
                scene_id, expected, asset_id, at_ms, clip_id,
            })?;
            result["clipId"] = json!(clip_id);
            return Ok(result);
        }
        Command::ListBgm => return Ok(bgm::inventory(&project, store.id)),
        Command::SetBgm { project_id, clip, expected } => {
            let view = bgm::save_clip(store, &project, project_id, expected.as_ref(), Some(clip))?;
            (Some(view), None)
        }
        Command::DeleteBgm { project_id, expected } => {
            let view = bgm::save_clip(store, &project, project_id, Some(&expected), None)?;
            (Some(view), None)
        }
        Command::CapturePreview { scene_id, at_ms } => {
            return super::capture::preview::request(app, store, &project, scene_id, at_ms);
        }
        Command::GetSelection => return selection(app, store),
        Command::GetAsset(target) => return target.read(store, &project),
        Command::Timeline => {
            return Ok(
                json!({"projectId":store.id,"title":project.title,"sharedGroup":super::shared_groups::for_project(&store.app_data, store.id)?,"mediaDirectory":store.media_dir(),"generatedVideoDirectory":store.media_dir(),"folders":project.folders,"scenes":project.scenes.iter().map(|s|
            json!({"id":s.id,"revision":s.revision,"name":s.settings.name,"durationMs":s.settings.duration_ms})).collect::<Vec<_>>()}),
            );
        }
        Command::AddScene { project_id, text } => {
            let result = add_scene(store, project_id, text)?;
            let _ = app.emit("cutroom-project-changed", ());
            return Ok(result);
        }
        Command::Scene { scene_id } => {
            let scene = &project.scenes[project.scene_index(scene_id)?];
            return Ok(json!(scene));
        }
        Command::SetSceneScript { scene_id, expected, text } => {
            let view = store.edit(Edit::SceneTool {
                scene_id, expected, tool: SceneTool::SetScript { text },
            })?;
            (Some(view), None)
        }
        Command::GetClipVolume { project_id, scene_id, target } => {
            check_open_project(store, project_id)?;
            let scene = &project.scenes[project.scene_index(scene_id)?];
            let info = target.get(&project, scene)?;
            return Ok(json!({
                "projectId": project_id, "sceneId": scene_id, "revision": scene.revision,
                "target": target, "assetId": info.asset_id, "volume": info.volume, "muted": info.muted,
                "overriddenBySceneAudio": scene.settings.audio.is_some() && matches!(target, ClipVolumeTarget::Clip { .. })
            }));
        }
        Command::SetClipVolume { project_id, scene_id, expected, target, volume } => {
            return edit_clip(app, store, project_id, scene_id, Edit::SceneTool {
                scene_id, expected, tool: SceneTool::SetClipVolume { target, volume },
            });
        }
        Command::SplitClip { project_id, scene_id, expected, clip_id, at_ms } => {
            return edit_clip(app, store, project_id, scene_id, Edit::SplitClip {
                scene_id, expected, clip_id, at_ms,
            });
        }
        Command::CutClipRange { project_id, scene_id, expected, range, disposition, folder_id } => {
            return edit_clip(app, store, project_id, scene_id, Edit::CutClipRange {
                scene_id, expected, range, disposition, folder_id,
            });
        }
        Command::DeleteTrackRange { project_id, scene_id, expected, track, start_ms, end_ms } => {
            return edit_clip(app, store, project_id, scene_id, Edit::DeleteTrackRange {
                scene_id, expected, track, start_ms, end_ms,
            });
        }
        Command::RenameScene {
            scene_id,
            expected,
            name,
        } => {
            let view = store.edit(Edit::RenameScene {
                id: scene_id,
                expected,
                name,
            })?;
            (Some(view), None)
        }
        Command::MoveScene {
            scene_id,
            target_id,
            after,
        } => {
            let view = store.edit(Edit::MoveScene {
                id: scene_id,
                target_id,
                after,
            })?;
            (Some(view), None)
        }
        Command::Seek { scene_id, at_ms } => {
            let scene = &project.scenes[project.scene_index(scene_id)?];
            if at_ms >= scene.settings.duration_ms {
                return Err("재생 위치가 구간 밖입니다.".into());
            }
            (None, Some((scene_id, at_ms)))
        }
        Command::Captions {
            scene_id,
            expected,
            cues,
            at_ms,
        } => {
            let scene = &project.scenes[project.scene_index(scene_id)?];
            if at_ms.is_some_and(|t| t >= scene.settings.duration_ms) {
                return Err("재생 위치가 구간 밖입니다.".into());
            }
            let view = store.edit(Edit::SceneTool {
                scene_id,
                expected,
                tool: SceneTool::SetCaptionCues { cues },
            })?;
            (Some(view), at_ms.map(|t| (scene_id, t)))
        }
        Command::AddCaption {
            scene_id,
            expected,
            at_ms,
            text,
        } => {
            let view = store.edit(Edit::SceneTool {
                scene_id,
                expected,
                tool: SceneTool::AddCaption { at_ms, text },
            })?;
            (Some(view), Some((scene_id, at_ms)))
        }
        Command::DeleteCaption {
            scene_id,
            expected,
            start_ms,
            end_ms,
        } => {
            let view = store.edit(Edit::SceneTool {
                scene_id,
                expected,
                tool: SceneTool::DeleteCaption { start_ms, end_ms },
            })?;
            (Some(view), None)
        }
        Command::ImportAss {
            scene_id,
            expected,
            path,
        } => {
            let track = super::ass_files::read_path(&path)?;
            let view = store.edit(Edit::SceneTool {
                scene_id,
                expected,
                tool: SceneTool::SetAssTrack {
                    name: track.name,
                    source: track.source,
                },
            })?;
            (Some(view), None)
        }
        Command::RegisterOutput {
            project_id,
            job_id,
            path,
            title,
            folder_id,
        } => {
            if project_id != store.id {
                return Err("대상 프로젝트가 일치하지 않습니다.".into());
            }
            let asset = store.register_output(job_id, &path, title.as_deref(), folder_id)?;
            let _ = app.emit("cutroom-project-changed", ());
            return Ok(
                json!({"projectId":store.id,"assetId":asset.id,"title":asset.name,"folderId":asset.folder_id,"path":asset.path_in(&store.media_dir())}),
            );
        }
        Command::ImportVideo { path } => {
            if !path.is_absolute()
                || path
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_none_or(|s| !s.eq_ignore_ascii_case("mp4"))
            {
                return Err("MP4 절대 경로가 필요합니다.".into());
            }
            let probe = files::find_tool(&store.app_data, "ffprobe")
                .ok_or("ffprobe를 찾을 수 없습니다.")?;
            let mut imported = None;
            store.mutate(|p, media, added| {
                if let Some(asset) = super::media_tree::registered_file(p, media, &path)? {
                    imported = Some(asset.id);
                    return Ok(());
                }
                let asset = files::copy_asset(&path, media, Some(&probe))?;
                added.push(asset.path_in(media));
                imported = Some(asset.id);
                p.assets.push(asset);
                Ok(())
            })?;
            let _ = app.emit("cutroom-project-changed", ());
            return Ok(json!({"assetId":imported}));
        }
        Command::ReplaceVideo {
            scene_id,
            expected,
            asset_id,
        } => {
            let mut settings = project.scenes[project.scene_index(scene_id)?]
                .settings
                .clone();
            let asset = project
                .assets
                .iter()
                .find(|a| a.id == asset_id && a.kind == super::model::Kind::Video)
                .ok_or("영상 소스가 없습니다.")?;
            let placement = match settings.clips.as_mut_slice() {
                [] => settings.visual.as_mut().ok_or("교체할 영상이 없습니다.")?,
                [clip] => &mut clip.visual,
                _ => return Err("영상 하나로 된 구간만 교체할 수 있습니다.".into()),
            };
            let old = project
                .assets
                .iter()
                .find(|a| a.id == placement.source.asset_id)
                .ok_or("기존 소스가 없습니다.")?;
            if old.kind != super::model::Kind::Video
                || asset.duration_ms.is_none()
                || old.duration_ms != asset.duration_ms
            {
                return Err("시간을 유지하려면 기존 영상과 같은 길이의 소스가 필요합니다.".into());
            }
            placement.source.asset_id = asset_id;
            (
                Some(store.edit(Edit::UpdateScene {
                    id: scene_id,
                    expected,
                    settings,
                    title_card: None,
                })?),
                None,
            )
        }
        Command::ExportScene {
            scene_id,
            expected,
            path,
        } => {
            let index = project.scene_index(scene_id)?;
            if project.scenes[index].revision != expected {
                return Err("구간이 변경되었습니다.".into());
            }
            if !path.is_absolute()
                || path
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_none_or(|s| !s.eq_ignore_ascii_case("mp4"))
                || path.exists()
            {
                return Err("새 MP4 파일의 절대 경로를 지정하세요.".into());
            }
            let report = store.export_mp4(&project, &path, index..index + 1, &[])?;
            return Ok(json!({"path":path,"revision":expected,"render":report}));
        }
    };
    if edited.is_some() {
        let _ = app.emit("cutroom-project-changed", ());
    }
    if let Some((id, t)) = focus {
        app.emit(
            "cutroom-seek",
            json!({"session":store.session,"sceneId":id,"atMs":t}),
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(json!({"saved":edited.is_some(),"focus":focus}))
}
