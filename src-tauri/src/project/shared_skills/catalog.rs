//! Snapshots stay in ascending revision order, including deletions. Restores append a copy.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Catalog {
    skills: Vec<Skill>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Skill {
    id: Uuid,
    versions: Vec<Version>,
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Version {
    revision: u32,
    name: String,
    description: String,
    text: String,
    enabled: bool,
    deleted: bool,
}

pub(super) enum Change {
    Create(Version),
    Update(u32, Version),
    Delete(u32),
    Restore(u32, u32),
}

impl Version {
    pub(super) fn new(
        name: String,
        description: String,
        text: String,
        enabled: bool,
    ) -> Result<Self, String> {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err("스킬 이름을 확인해 주세요.".into());
        }
        if description.trim().is_empty() || text.trim().is_empty() {
            return Err("스킬 설명과 작업 지침을 입력해 주세요.".into());
        }
        Ok(Self {
            revision: 1,
            name: name.to_owned(),
            description: description.trim().to_owned(),
            text,
            enabled,
            deleted: false,
        })
    }
}

impl Skill {
    fn current(&self) -> &Version {
        self.versions.last().expect("validated skill history")
    }

    fn version(&self, revision: u32) -> Result<&Version, String> {
        self.versions
            .iter()
            .find(|v| v.revision == revision)
            .ok_or_else(|| "해당 스킬 버전을 찾을 수 없습니다.".into())
    }
}

impl Catalog {
    pub(super) fn check_history(&self) -> Result<(), String> {
        let mut ids = HashSet::new();
        for skill in &self.skills {
            if !ids.insert(skill.id)
                || skill.versions.is_empty()
                || skill
                    .versions
                    .iter()
                    .enumerate()
                    .any(|(i, v)| v.revision as usize != i + 1)
            {
                return Err("스킬의 ID 또는 버전 기록이 올바르지 않습니다.".into());
            }
        }
        Ok(())
    }

    fn find(&self, id: Uuid) -> Result<&Skill, String> {
        self.skills
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| "스킬을 찾을 수 없습니다. 목록을 다시 확인해 주세요.".into())
    }

    pub(super) fn list(&self, include_deleted: bool) -> Value {
        let skills: Vec<_> = self
            .skills
            .iter()
            .filter_map(|skill| {
                let v = skill.current();
                (include_deleted || !v.deleted).then(|| {
                    json!({
                        "id": skill.id, "name": v.name, "description": v.description,
                        "revision": v.revision, "enabled": v.enabled, "deleted": v.deleted
                    })
                })
            })
            .collect();
        json!({ "skills": skills })
    }

    pub(super) fn detail(&self, id: Uuid, revision: Option<u32>) -> Result<Value, String> {
        let skill = self.find(id)?;
        let current = skill.current();
        let selected = match revision {
            Some(number) => skill.version(number)?,
            None => current,
        };
        let history: Vec<_> = skill.versions.iter().rev().map(|v| json!({
            "revision": v.revision, "name": v.name, "enabled": v.enabled, "deleted": v.deleted
        })).collect();
        let mut snapshot = json!(selected);
        snapshot["id"] = json!(id);
        Ok(json!({ "skill": snapshot, "currentRevision": current.revision, "history": history }))
    }

    fn check_name(&self, id: Uuid, name: &str) -> Result<(), String> {
        let key = name.to_lowercase();
        if self
            .skills
            .iter()
            .any(|s| s.id != id && !s.current().deleted && s.current().name.to_lowercase() == key)
        {
            return Err("이 그룹에서 이미 사용 중인 스킬 이름입니다.".into());
        }
        Ok(())
    }

    pub(super) fn apply(&mut self, id: Uuid, change: Change) -> Result<bool, String> {
        let expected = match &change {
            Change::Create(first) => {
                if let Ok(existing) = self.find(id) {
                    if existing.current() == first {
                        return Ok(false);
                    }
                    return Err("이미 사용한 스킬 ID입니다. 목록을 다시 확인해 주세요.".into());
                }
                self.check_name(id, &first.name)?;
                self.skills.push(Skill {
                    id,
                    versions: vec![first.clone()],
                });
                return Ok(true);
            }
            Change::Update(n, _) | Change::Delete(n) | Change::Restore(n, _) => *n,
        };
        let skill = self.find(id)?;
        let current = skill.current();
        if current.revision != expected {
            return Err("다른 곳에서 스킬을 변경했습니다. 최신 버전을 확인해 주세요.".into());
        }
        let mut next = match change {
            Change::Restore(_, revision) => {
                let source = skill.version(revision)?;
                if source.deleted {
                    return Err("삭제되기 전 버전을 선택해 주세요.".into());
                }
                source.clone()
            }
            _ if current.deleted => return Err("삭제한 스킬은 먼저 복원해 주세요.".into()),
            Change::Update(_, mut version) => {
                version.revision = expected;
                if version == *current {
                    return Ok(false);
                }
                version
            }
            Change::Delete(_) => Version {
                deleted: true,
                enabled: false,
                ..current.clone()
            },
            Change::Create(_) => unreachable!(),
        };
        if !next.deleted {
            self.check_name(id, &next.name)?;
        }
        next.revision = expected
            .checked_add(1)
            .ok_or("스킬 버전 한도를 초과했습니다.")?;
        self.skills
            .iter_mut()
            .find(|s| s.id == id)
            .unwrap()
            .versions
            .push(next);
        Ok(true)
    }
}
