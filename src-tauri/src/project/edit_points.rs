use super::{
    clip_lineage,
    model::{Kind, Project, Scene, SceneSettings, VisualPlacement},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct EditPoint {
    number: u32,
    scene_id: Uuid,
    anchor: Anchor,
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Anchor {
    Scene {
        at_ms: u64,
    },
    Clip {
        clip_id: Uuid,
        asset_id: Uuid,
        position: ClipPosition,
    },
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum ClipPosition {
    SourceMs(u64),
    ImageOffsetMs(u64),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct EditPointView {
    pub(super) number: u32,
    pub(super) scene_id: Uuid,
    pub(super) expected: Option<u32>,
    pub(super) at_ms: Option<u64>,
    pub(super) clip_id: Option<Uuid>,
    pub(super) asset_id: Option<Uuid>,
    pub(super) clip_at_ms: Option<u64>,
    pub(super) problem: Option<String>,
}

// A clip's placement may contain blank padding before or after its visible video.
// Clip tools use placement-local time, whereas a video anchor remembers source time.
struct Window {
    id: Uuid,
    asset: Uuid,
    track: u32,
    placement_start: u64,
    visible_start: u64,
    length: u64,
    source_in: u64,
}

impl Window {
    fn main(id: Uuid, start: u64, duration: u64, visual: VisualPlacement) -> Self {
        let (offset, length) = visual.trimmed_window(duration).unwrap_or((0, duration));
        Self {
            id,
            asset: visual.source.asset_id,
            track: 0,
            placement_start: start,
            visible_start: start.saturating_add(offset),
            length,
            source_in: visual.source.in_ms,
        }
    }

    fn contains(&self, at: u64) -> bool {
        at >= self.visible_start && at - self.visible_start < self.length
    }
}

fn windows(id: Uuid, scene: &SceneSettings) -> Vec<Window> {
    let mut items = Vec::with_capacity(scene.clips.len() + scene.overlays.len() + 1);
    if scene.clips.is_empty()
        && let Some(visual) = scene.visual
    {
        items.push(Window::main(id, 0, scene.duration_ms, visual));
    }
    let mut cursor: u64 = 0;
    for c in &scene.clips {
        let start = cursor.saturating_add(c.gap_ms);
        items.push(Window::main(c.id, start, c.duration_ms, c.visual));
        cursor = start.saturating_add(c.duration_ms);
    }
    for (index, c) in scene.overlays.iter().enumerate() {
        items.push(Window {
            id: c.id,
            asset: c.asset_id,
            track: c.track.unwrap_or(index as u32 + 1),
            placement_start: c.start_ms,
            visible_start: c.start_ms,
            length: c.duration_ms,
            source_in: c.in_ms,
        });
    }
    items
}

impl Project {
    pub(super) fn add_edit_point(
        &mut self,
        scene_id: Uuid,
        expected: u32,
        at_ms: u64,
        clip_id: Option<Uuid>,
    ) -> Result<(), String> {
        let scene = &self.scenes[self.scene_index(scene_id)?];
        if scene.revision != expected {
            return Err("구간이 변경되었습니다. 최신 구간에서 편집점을 지정해 주세요.".into());
        }
        if at_ms >= scene.settings.duration_ms {
            return Err("구간 안의 시점에 편집점을 지정해 주세요.".into());
        }
        let placements = windows(scene_id, &scene.settings);
        let mut visible = placements.iter().filter(|c| c.contains(at_ms));
        let clip = match clip_id {
            Some(id) => Some(
                visible
                    .find(|c| c.id == id)
                    .ok_or("지정한 시점에서 해당 클립을 찾을 수 없습니다.")?,
            ),
            None => visible.max_by_key(|c| c.track),
        };
        let anchor = if let Some(c) = clip {
            let position = match self.asset(c.asset)?.kind {
                Kind::Video => ClipPosition::SourceMs(
                    c.source_in
                        .checked_add(at_ms - c.visible_start)
                        .ok_or("원본 영상 위치를 확인할 수 없습니다.")?,
                ),
                Kind::Image => ClipPosition::ImageOffsetMs(at_ms - c.placement_start),
                Kind::Audio => return Err("영상 또는 이미지 클립을 지정해 주세요.".into()),
            };
            Anchor::Clip {
                clip_id: c.id,
                asset_id: c.asset,
                position,
            }
        } else {
            Anchor::Scene { at_ms }
        };
        let number = self
            .last_edit_point_number
            .checked_add(1)
            .ok_or("편집점 번호를 더 할당할 수 없습니다.")?;
        self.last_edit_point_number = number;
        self.edit_points.push(EditPoint {
            number,
            scene_id,
            anchor,
        });
        Ok(())
    }

    pub(super) fn remove_edit_point(&mut self, number: u32) -> Result<(), String> {
        let index = self
            .edit_points
            .iter()
            .position(|p| p.number == number)
            .ok_or("프로젝트에서 해당 편집점을 찾을 수 없습니다.")?;
        self.edit_points.remove(index);
        Ok(())
    }

    pub(super) fn edit_point_views(&self) -> Vec<EditPointView> {
        self.edit_points
            .iter()
            .map(|point| point.view(self))
            .collect()
    }

    pub(super) fn resolve_edit_point(&self, number: u32) -> Result<EditPointView, String> {
        let point = self
            .edit_points
            .iter()
            .find(|p| p.number == number)
            .ok_or("프로젝트에서 해당 편집점을 찾을 수 없습니다.")?;
        let mut view = point.view(self);
        if let Some(problem) = view.problem.take() {
            return Err(problem);
        }
        Ok(view)
    }
}

impl EditPoint {
    fn view(&self, project: &Project) -> EditPointView {
        let scene = project.scenes.iter().find(|s| s.id == self.scene_id);
        let mut view = EditPointView {
            number: self.number,
            scene_id: self.scene_id,
            expected: scene.map(|s| s.revision),
            at_ms: None,
            clip_id: None,
            asset_id: None,
            clip_at_ms: None,
            problem: None,
        };
        if let Anchor::Clip {
            clip_id, asset_id, ..
        } = self.anchor
        {
            view.clip_id = Some(clip_id);
            view.asset_id = Some(asset_id);
        }
        let resolved = scene
            .ok_or("대상 구간이 삭제되었습니다.")
            .and_then(|s| self.locate(project, s, &mut view));
        if let Err(reason) = resolved {
            view.problem = Some(reason.to_owned());
        }
        view
    }

    fn locate(
        &self,
        project: &Project,
        scene: &Scene,
        view: &mut EditPointView,
    ) -> Result<(), &'static str> {
        let (clip_id, asset_id, position) = match self.anchor {
            Anchor::Scene { at_ms } => {
                if at_ms >= scene.settings.duration_ms {
                    return Err("편집점이 현재 구간의 끝을 벗어났습니다.");
                }
                view.at_ms = Some(at_ms);
                return Ok(());
            }
            Anchor::Clip {
                clip_id,
                asset_id,
                position,
            } => (clip_id, asset_id, position),
        };
        let candidates = windows(scene.id, &scene.settings);
        let mut matches = candidates.iter().filter_map(|c| {
            if c.asset != asset_id {
                return None;
            }
            let ancestor_offset = clip_lineage::offset_from(&project.clip_lineage, c.id, clip_id)?;
            let at = match position {
                ClipPosition::SourceMs(ms) => {
                    c.visible_start.checked_add(ms.checked_sub(c.source_in)?)?
                }
                ClipPosition::ImageOffsetMs(ms) => c
                    .placement_start
                    .checked_add(ms.checked_sub(ancestor_offset)?)?,
            };
            (at < scene.settings.duration_ms && c.contains(at)).then_some((c, at))
        });
        let (clip, at) = matches
            .next()
            .ok_or("대상 클립 또는 표시 구간이 삭제되거나 교체되었습니다.")?;
        if matches.next().is_some() {
            return Err("편집점에 해당하는 클립을 하나로 식별할 수 없습니다.");
        }
        view.at_ms = Some(at);
        view.clip_id = Some(clip.id);
        view.clip_at_ms = Some(at - clip.placement_start);
        Ok(())
    }
}
