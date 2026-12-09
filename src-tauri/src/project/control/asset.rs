use super::super::{ProjectStore, model::Project, shared_groups, shared_library};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(untagged, rename_all_fields = "camelCase", deny_unknown_fields)]
pub(crate) enum Target {
    Project {
        asset_id: Uuid,
    },
    Shared {
        shared_source_id: Uuid,
        group_id: Option<Uuid>,
    },
}

impl Target {
    pub(super) fn read(self, store: &ProjectStore, project: &Project) -> Result<Value, String> {
        let shared;
        let (asset, asset_id, group_id) = match self {
            Self::Project { asset_id } => (project.asset(asset_id)?, Some(asset_id), None),
            Self::Shared {
                shared_source_id,
                group_id,
            } => {
                let group = shared_groups::resolve(&store.app_data, store.id, group_id)?;
                shared = shared_library::source(&store.app_data, group.id, shared_source_id)?;
                let binding = project
                    .assets
                    .iter()
                    .find(|a| a.shared_source_id == Some(shared_source_id));
                (&shared, binding.map(|a| a.id), Some(group.id))
            }
        };
        let path = asset.path_in(&store.media_dir());
        Ok(json!({
            "projectId":store.id, "assetId":asset_id, "groupId":group_id,
            "sharedSourceId":asset.shared_source_id, "name":asset.name, "kind":asset.kind,
            "durationMs":asset.duration_ms, "hasAudio":asset.has_audio, "available":path.is_file(), "path":path
        }))
    }
}
