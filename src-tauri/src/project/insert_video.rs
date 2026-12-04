use super::{
    files,
    model::{Asset, Kind, Placement, Project, SceneClip, VideoTrim, VisualPlacement},
    split_clip,
    undo::Inverse,
};
use std::path::Path;
use uuid::Uuid;

pub(super) fn source_duration(asset: &Asset, media: &Path, app_data: &Path) -> Result<u64, String> {
    if asset.kind != Kind::Video || asset.missing || asset.removed_from_bin {
        return Err("소스 보관함에 있는 영상을 선택해 주세요.".into());
    }
    let path = asset.path_in(media);
    if !path.is_file() {
        return Err("영상 파일을 찾을 수 없습니다.".into());
    }
    if let Some(duration) = asset.duration_ms {
        return Ok(duration);
    }
    let probe =
        files::find_tool(app_data, "ffprobe").ok_or("영상 길이 확인에 FFprobe가 필요합니다.")?;
    files::inspect(&path, Kind::Video, Some(&probe))
        .ok()
        .and_then(|(duration, _)| duration)
        .ok_or_else(|| "영상 길이를 확인할 수 없습니다.".into())
}

pub(super) fn apply(
    project: &mut Project,
    scene_id: Uuid,
    expected: u32,
    asset_id: Uuid,
    at_ms: u64,
    clip_id: Uuid,
    duration_ms: u64,
) -> Result<Inverse, String> {
    let index = project.scene_index(scene_id)?;
    let scene = &project.scenes[index];
    if scene.revision != expected {
        return Err("구간이 변경되었습니다. 최신 내용을 확인해 주세요.".into());
    }
    let before = scene.settings.clone();
    let mut settings = before.clone();
    let clips = &mut settings.clips;
    if clips.is_empty()
        && let Some(visual) = settings.visual.take()
    {
        clips.push(SceneClip {
            id: scene_id,
            visual,
            gap_ms: 0,
            duration_ms: settings.duration_ms,
        });
    }
    let mut previous_end = 0;
    let mut pos = 0;
    while let Some(clip) = clips.get(pos) {
        let start = previous_end + clip.gap_ms;
        let end = start + clip.duration_ms;
        if at_ms <= start {
            break;
        }
        if at_ms < end {
            split_clip::split_main(project, clips, pos, at_ms - start)?;
            previous_end = at_ms;
            pos += 1;
            break;
        }
        previous_end = end;
        pos += 1;
    }
    let gap_ms = at_ms - previous_end;
    if let Some(next) = clips.get_mut(pos) {
        next.gap_ms -= gap_ms;
    }
    // Consume existing gaps before moving clips that already start far enough away.
    let mut shift = duration_ms;
    for clip in &mut clips[pos..] {
        let absorbed = shift.min(clip.gap_ms);
        clip.gap_ms -= absorbed;
        shift -= absorbed;
        if shift == 0 {
            break;
        }
    }
    let trim = (project.asset(asset_id)?.kind == Kind::Video).then_some(VideoTrim {
        offset_ms: 0,
        out_ms: duration_ms,
    });
    clips.insert(
        pos,
        SceneClip {
            id: clip_id,
            gap_ms,
            duration_ms,
            visual: VisualPlacement {
                source: Placement::new(asset_id, 0),
                frame: None,
                muted: false,
                trim,
            },
        },
    );
    project.edit_scene(scene_id, expected, settings)?;
    Ok(Inverse::Settings {
        id: scene_id,
        before,
        after: project.scenes[index].settings.clone(),
    })
}
