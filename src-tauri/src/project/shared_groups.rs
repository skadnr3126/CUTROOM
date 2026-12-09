//! Group identity and project membership are local installation settings. The default group
//! reads the original shared catalog and guidelines in place.
use super::files::atomic_json;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use uuid::Uuid;

const FILE: &str = "shared-groups.json";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Group {
    pub id: Uuid,
    pub name: String,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Registry {
    pub(super) groups: Vec<Group>,
    pub(super) memberships: HashMap<Uuid, Uuid>,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            groups: vec![Group {
                id: Uuid::nil(),
                name: "기본 그룹".into(),
            }],
            memberships: HashMap::new(),
        }
    }
}

impl Registry {
    fn get(&self, id: Uuid) -> Result<Group, String> {
        self.groups
            .iter()
            .find(|group| group.id == id)
            .cloned()
            .ok_or_else(|| "공유 그룹을 찾을 수 없습니다. 그룹 목록을 다시 확인해 주세요.".into())
    }

    fn name(&self, input: String, except: Option<Uuid>) -> Result<String, String> {
        let name = input.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err("공유 그룹 이름을 입력해 주세요.".into());
        }
        if self
            .groups
            .iter()
            .any(|g| Some(g.id) != except && g.name.to_lowercase() == name.to_lowercase())
        {
            return Err("같은 이름의 공유 그룹이 있습니다.".into());
        }
        Ok(name.to_owned())
    }
}

pub(super) fn read(data: &Path) -> Result<Registry, String> {
    match fs::File::open(data.join(FILE)) {
        Ok(file) => serde_json::from_reader(file)
            .map_err(|e| format!("공유 그룹 설정을 읽을 수 없습니다. {e}")),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(Registry::default()),
        Err(err) => Err(err.to_string()),
    }
}

fn update<T>(
    data: &Path,
    change: impl FnOnce(&mut Registry) -> Result<T, String>,
) -> Result<T, String> {
    fs::create_dir_all(data).map_err(|e| e.to_string())?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data.join("shared-groups.lock"))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let mut registry = read(data)?;
    let value = change(&mut registry)?;
    atomic_json(&data.join(FILE), &registry)?;
    Ok(value)
}

pub(super) fn storage_dir(data: &Path, group_id: Uuid) -> PathBuf {
    if group_id.is_nil() {
        data.to_owned()
    } else {
        data.join("shared-groups").join(group_id.to_string())
    }
}

pub(super) fn get(data: &Path, id: Uuid) -> Result<Group, String> {
    read(data)?.get(id)
}

pub(super) fn for_project(data: &Path, project_id: Uuid) -> Result<Group, String> {
    let registry = read(data)?;
    let id = registry
        .memberships
        .get(&project_id)
        .copied()
        .unwrap_or_default();
    registry.get(id)
}

pub(super) fn resolve(
    data: &Path,
    project_id: Uuid,
    expected: Option<Uuid>,
) -> Result<Group, String> {
    let group = for_project(data, project_id)?;
    if expected.is_some_and(|id| id != group.id) {
        return Err(
            "프로젝트의 공유 그룹이 바뀌었습니다. 현재 그룹에서 다시 시도해 주세요.".into(),
        );
    }
    Ok(group)
}

pub(super) fn create(data: &Path, name: String) -> Result<Group, String> {
    update(data, |registry| {
        let group = Group {
            id: Uuid::new_v4(),
            name: registry.name(name, None)?,
        };
        registry.groups.push(group.clone());
        Ok(group)
    })
}

pub(super) fn rename(data: &Path, id: Uuid, name: String) -> Result<(), String> {
    update(data, |registry| {
        let name = registry.name(name, Some(id))?;
        registry
            .groups
            .iter_mut()
            .find(|g| g.id == id)
            .ok_or("공유 그룹을 찾을 수 없습니다.")?
            .name = name;
        Ok(())
    })
}

pub(super) fn assign(data: &Path, project_ids: &[Uuid], group_id: Uuid) -> Result<(), String> {
    if project_ids.is_empty() {
        return Err("그룹을 지정할 프로젝트를 선택해 주세요.".into());
    }
    update(data, |registry| {
        registry.get(group_id)?;
        for id in project_ids {
            if group_id.is_nil() {
                registry.memberships.remove(id);
            } else {
                registry.memberships.insert(*id, group_id);
            }
        }
        Ok(())
    })
}
