use super::{insert_video, model::Project, scene_tools::SceneTool, split_clip, undo::Inverse};
use serde::Deserialize;
use std::path::Path;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Action {
    AddCaption { text: String },
    InsertVideo { asset_id: Uuid },
    SplitClip {},
}

impl Action {
    // The project lock covers both resolving the point and applying its edit.
    pub(super) fn apply(
        self,
        project: &mut Project,
        number: u32,
        expected: u32,
        media: &Path,
        app_data: &Path,
    ) -> Result<Option<Inverse>, String> {
        let point = project.resolve_edit_point(number)?;
        if point.expected != Some(expected) {
            return Err(format!(
                "편집점 {number}의 구간이 변경되었습니다. 편집점을 다시 조회해 대상을 확인해 주세요."
            ));
        }
        let at_ms = point.at_ms.ok_or("편집점의 위치를 확인할 수 없습니다.")?;
        match self {
            Self::AddCaption { text } => {
                SceneTool::AddCaption { at_ms, text }.apply(project, point.scene_id, expected)
            }
            Self::InsertVideo { asset_id } => {
                let duration =
                    insert_video::source_duration(project.asset(asset_id)?, media, app_data)?;
                insert_video::apply(
                    project,
                    point.scene_id,
                    expected,
                    asset_id,
                    at_ms,
                    Uuid::new_v4(),
                    duration,
                )
                .map(Some)
            }
            Self::SplitClip {} => {
                let (clip_id, local) = point
                    .clip_id
                    .zip(point.clip_at_ms)
                    .ok_or("분할할 클립 위에 편집점을 지정해 주세요.")?;
                split_clip::apply(project, point.scene_id, expected, clip_id, local).map(Some)
            }
        }
    }
}

#[cfg(test)]
mod tests;
