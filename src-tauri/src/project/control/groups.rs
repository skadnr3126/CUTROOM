use super::super::library::Library;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Command {
    ListSharedGroups,
    CreateSharedGroup {
        name: String,
    },
    RenameSharedGroup {
        group_id: Uuid,
        name: String,
    },
    AssignSharedGroup {
        project_ids: Vec<Uuid>,
        group_id: Uuid,
    },
}

impl Command {
    pub(crate) fn run(self, library: &Library, on_changed: impl FnOnce()) -> Result<Value, String> {
        let view = match self {
            Self::ListSharedGroups => return Ok(json!(library.group_view()?)),
            Self::CreateSharedGroup { name } => library.create_group(name)?,
            Self::RenameSharedGroup { group_id, name } => library.rename_group(group_id, name)?,
            Self::AssignSharedGroup {
                project_ids,
                group_id,
            } => library.assign_group(&project_ids, group_id)?,
        };
        on_changed();
        Ok(json!(view))
    }
}
