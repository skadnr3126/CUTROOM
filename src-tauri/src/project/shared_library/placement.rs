use super::super::{
    ProjectStore,
    bgm::{Anchor, Clip},
    insert_video,
    model::{Asset, Kind, Overlay, Placement as MediaPlacement, Project},
    shared_groups,
    undo::Inverse,
};
use super::catalog;
use serde::Deserialize;
use std::path::Path;
use uuid::Uuid;

#[derive(Deserialize, Copy, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) enum AudioTarget {
    Scene,
    Bgm,
}

fn bind(project: &mut Project, data: &Path, group_id: Uuid, id: Uuid) -> Result<Asset, String> {
    let mut shared = catalog::source(data, group_id, id)?;
    if let Some(asset) = project
        .assets
        .iter_mut()
        .find(|a| a.shared_source_id == Some(id))
    {
        asset.missing = false;
        asset.removed_from_bin = false;
        return Ok(asset.clone());
    }
    shared.id = Uuid::new_v4();
    project.assets.push(shared.clone());
    Ok(shared)
}

#[derive(Copy, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Placement {
    pub(crate) group_id: Option<Uuid>,
    pub(crate) shared_source_id: Uuid,
    pub(crate) scene_id: Uuid,
    pub(crate) expected: u32,
    pub(crate) at_ms: u64,
    pub(crate) clip_id: Uuid,
    pub(crate) track: Option<u32>,
    pub(crate) duration_ms: Option<u64>,
    pub(crate) audio_target: Option<AudioTarget>,
}

impl Placement {
    fn duration(&self, asset: &Asset) -> Result<u64, String> {
        let duration = match asset.kind {
            Kind::Image => self.duration_ms.unwrap_or(3000),
            _ => {
                let measured = asset
                    .duration_ms
                    .filter(|ms| *ms > 0)
                    .ok_or("공용 소스의 재생 시간을 확인할 수 없습니다.")?;
                self.duration_ms.unwrap_or(measured).min(measured)
            }
        };
        if duration == 0 {
            return Err("사용할 길이는 0보다 커야 합니다.".into());
        }
        Ok(duration)
    }

    fn place_bgm(
        &self,
        project: &mut Project,
        asset: &Asset,
        duration: u64,
    ) -> Result<Option<Inverse>, String> {
        let start = Anchor {
            scene_id: self.scene_id,
            offset_ms: Some(self.at_ms),
        };
        let start_abs = project
            .anchor_time(start)
            .ok_or("BGM 시작점을 찾을 수 없습니다.")?;
        let timeline_end = project
            .scenes
            .iter()
            .fold(0u64, |n, s| n.saturating_add(s.settings.duration_ms));
        let end =
            project.bgm_anchor_at(start_abs.saturating_add(duration).min(timeline_end), true)?;
        let before = project.bgm.clone();
        let mut clips = before.clone();
        clips.push(Clip {
            id: self.clip_id,
            asset_id: asset.id,
            start,
            end,
            volume: 35,
            fade_in_ms: 0,
            fade_out_ms: 0,
            source_range: None,
            source_duration_ms: asset.duration_ms,
        });
        project.edit_bgm(before, clips)
    }

    pub(in crate::project) fn apply(
        self,
        project: &mut Project,
        store: &ProjectStore,
    ) -> Result<Option<Inverse>, String> {
        let index = project.scene_index(self.scene_id)?;
        let scene = &project.scenes[index];
        if scene.revision != self.expected {
            return Err("구간이 변경되었습니다. 최신 구간에서 다시 배치해 주세요.".into());
        }
        if self.at_ms > scene.settings.duration_ms {
            return Err("배치할 위치가 구간을 벗어났습니다.".into());
        }
        if project.bgm.iter().any(|c| c.id == self.clip_id)
            || project.scenes.iter().any(|s| {
                s.id == self.clip_id
                    || s.settings.clips.iter().any(|c| c.id == self.clip_id)
                    || s.settings.overlays.iter().any(|c| c.id == self.clip_id)
            })
        {
            return Err(
                "이미 사용 중인 클립 ID입니다. 타임라인에서 배치 여부를 확인해 주세요.".into(),
            );
        }
        let group = shared_groups::resolve(&store.app_data, store.id, self.group_id)?;
        let asset = bind(project, &store.app_data, group.id, self.shared_source_id)?;
        let before = project.scenes[index].settings.clone();
        let mut settings = before.clone();
        match asset.kind {
            Kind::Audio => {
                if self.track.is_some() {
                    return Err("오디오는 BGM 또는 구간 음성에 배치해 주세요.".into());
                }
                if !matches!(self.audio_target, Some(AudioTarget::Scene)) {
                    return self.place_bgm(project, &asset, self.duration(&asset)?);
                }
                if self.at_ms != 0 || self.duration_ms.is_some() {
                    return Err("구간 음성은 구간 시작에 배치해 주세요.".into());
                }
                settings.audio = Some(MediaPlacement::new(asset.id, 0));
            }
            _ => {
                if self.audio_target.is_some() {
                    return Err("음성 트랙에는 오디오 파일을 선택해 주세요.".into());
                }
                let duration = self.duration(&asset)?;
                let track = self.track.unwrap_or(0);
                if track == 0 {
                    return insert_video::apply(
                        project,
                        self.scene_id,
                        self.expected,
                        asset.id,
                        self.at_ms,
                        self.clip_id,
                        duration,
                    )
                    .map(Some);
                }
                if self
                    .at_ms
                    .checked_add(duration)
                    .is_none_or(|end| end > 86_400_000)
                {
                    return Err("영상 트랙의 배치 길이가 24시간을 넘습니다.".into());
                }
                settings.overlays.push(Overlay {
                    id: self.clip_id,
                    asset_id: asset.id,
                    track: Some(track),
                    sound: asset.has_audio,
                    volume: Default::default(),
                    start_ms: self.at_ms,
                    in_ms: 0,
                    duration_ms: duration,
                    size: 100,
                    x: 50,
                    y: 50,
                });
            }
        }
        project.edit_scene(self.scene_id, self.expected, settings)?;
        Ok(Some(Inverse::Settings {
            id: self.scene_id,
            before,
            after: project.scenes[index].settings.clone(),
        }))
    }
}
