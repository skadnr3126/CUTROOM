use super::super::{asset_filename::filename, drop_tree::DropFolder};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Folder {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FolderEntry {
    pub id: Uuid,
    pub shared_source_id: Uuid,
    pub folder_id: Option<Uuid>,
    pub name: String,
}

impl FolderEntry {
    pub(super) fn legacy(id: Uuid, name: String) -> Self {
        Self {
            id,
            shared_source_id: id,
            name,
            folder_id: None,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Hierarchy {
    pub folders: Vec<Folder>,
    pub entries: Vec<FolderEntry>,
    // A numbered collision still maps to its original incoming name on subsequent drops.
    #[serde(
        default,
        rename = "importedNames",
        skip_serializing_if = "HashMap::is_empty"
    )]
    imported_names: HashMap<Uuid, String>,
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Organize {
    CreateFolder {
        id: Uuid,
        parent_id: Option<Uuid>,
        name: String,
    },
    RenameFolder {
        id: Uuid,
        name: String,
    },
    MoveFolder {
        id: Uuid,
        parent_id: Option<Uuid>,
    },
    RemoveFolder {
        id: Uuid,
    },
    MoveEntries {
        entry_ids: Vec<Uuid>,
        folder_id: Option<Uuid>,
    },
    RenameEntry {
        id: Uuid,
        name: String,
    },
}

fn name_key(value: &str) -> String {
    value.to_lowercase()
}

fn checked_name(value: &str) -> Result<&str, String> {
    let value = value.trim();
    if matches!(value, "" | "." | "..")
        || value.contains(['/', '\\'])
        || value.chars().any(char::is_control)
    {
        return Err("폴더 또는 소스 이름을 확인해 주세요.".into());
    }
    Ok(value)
}

impl Hierarchy {
    pub fn from_root_entries(entries: Vec<FolderEntry>) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }

    fn folder_index(&self, id: Uuid) -> Result<usize, String> {
        self.folders
            .iter()
            .position(|f| f.id == id)
            .ok_or_else(|| "공용 폴더를 찾을 수 없습니다.".into())
    }

    pub fn require_folder(&self, id: Option<Uuid>) -> Result<(), String> {
        if let Some(id) = id {
            self.folder_index(id)?;
        }
        Ok(())
    }

    fn name_used(&self, parent: Option<Uuid>, name: &str, except: Option<Uuid>) -> bool {
        let key = name_key(name);
        self.folders
            .iter()
            .any(|f| Some(f.id) != except && f.parent_id == parent && name_key(&f.name) == key)
            || self
                .entries
                .iter()
                .any(|e| Some(e.id) != except && e.folder_id == parent && name_key(&e.name) == key)
    }

    fn require_name(
        &self,
        parent: Option<Uuid>,
        name: &str,
        except: Option<Uuid>,
    ) -> Result<String, String> {
        let name = checked_name(name)?;
        if self.name_used(parent, name, except) {
            return Err(format!("해당 위치에 ‘{name}’ 이름이 이미 있습니다."));
        }
        Ok(name.to_owned())
    }

    fn move_entry(&mut self, index: usize, parent: Option<Uuid>) {
        let entry = &self.entries[index];
        if entry.folder_id == parent {
            return;
        }
        let base = &entry.name;
        let mut name = base.clone();
        let mut suffix = 2;
        while self.name_used(parent, &name, None) {
            name = filename(base, suffix);
            suffix += 1;
        }
        let entry = &mut self.entries[index];
        if name != entry.name {
            self.imported_names
                .entry(entry.id)
                .or_insert_with(|| entry.name.clone());
        }
        entry.name = name;
        entry.folder_id = parent;
    }

    fn remove_folder(&mut self, index: usize) {
        let removed = self.folders.remove(index);
        let parent = removed.parent_id;
        for i in 0..self.folders.len() {
            if self.folders[i].parent_id != Some(removed.id) {
                continue;
            }
            let base = &self.folders[i].name;
            let mut name = base.clone();
            let mut suffix = 2;
            while self.name_used(parent, &name, None) {
                name = format!("{base} ({suffix})");
                suffix += 1;
            }
            self.folders[i].name = name;
            self.folders[i].parent_id = parent;
        }
        for i in 0..self.entries.len() {
            if self.entries[i].folder_id == Some(removed.id) {
                self.move_entry(i, parent);
            }
        }
    }

    pub fn apply(&mut self, action: Organize) -> Result<(), String> {
        match action {
            Organize::CreateFolder {
                id,
                parent_id,
                name,
            } => {
                self.require_folder(parent_id)?;
                if self.folders.iter().any(|f| f.id == id)
                    || self.entries.iter().any(|e| e.id == id)
                {
                    return Err("이미 사용된 공용 항목 ID입니다.".into());
                }
                let name = self.require_name(parent_id, &name, None)?;
                self.folders.push(Folder {
                    id,
                    parent_id,
                    name,
                });
            }
            Organize::RenameFolder { id, name } => {
                let index = self.folder_index(id)?;
                self.folders[index].name =
                    self.require_name(self.folders[index].parent_id, &name, Some(id))?;
            }
            Organize::MoveFolder { id, parent_id } => {
                let index = self.folder_index(id)?;
                let mut cursor = parent_id;
                let mut seen = HashSet::new();
                while let Some(ancestor) = cursor {
                    if ancestor == id || !seen.insert(ancestor) {
                        return Err("폴더를 자기 자신이나 하위 폴더에 넣을 수 없습니다.".into());
                    }
                    cursor = self.folders[self.folder_index(ancestor)?].parent_id;
                }
                self.require_name(parent_id, &self.folders[index].name, Some(id))?;
                self.folders[index].parent_id = parent_id;
            }
            Organize::RemoveFolder { id } => self.remove_folder(self.folder_index(id)?),
            Organize::MoveEntries {
                entry_ids,
                folder_id,
            } => {
                self.require_folder(folder_id)?;
                let ids: HashSet<_> = entry_ids.into_iter().collect();
                let indexes: Vec<_> = self
                    .entries
                    .iter()
                    .enumerate()
                    .filter_map(|(i, e)| ids.contains(&e.id).then_some(i))
                    .collect();
                if ids.is_empty() || ids.len() != indexes.len() {
                    return Err("이동할 공용 소스를 다시 선택해 주세요.".into());
                }
                for index in indexes {
                    self.move_entry(index, folder_id);
                }
            }
            Organize::RenameEntry { id, name } => {
                let index = self
                    .entries
                    .iter()
                    .position(|e| e.id == id)
                    .ok_or("공용 항목을 찾을 수 없습니다.")?;
                let name = self.require_name(self.entries[index].folder_id, &name, Some(id))?;
                let entry = &mut self.entries[index];
                entry.name = name;
                self.imported_names.remove(&id);
            }
        }
        Ok(())
    }
}

// A per-import index keeps large Explorer drops linear when most sibling names are distinct.
pub(super) struct TreeImport<'a> {
    tree: &'a mut Hierarchy,
    folder_names: HashMap<(Option<Uuid>, String), Uuid>,
    entry_names: HashMap<(Option<Uuid>, String), usize>,
    original_names: HashMap<(Option<Uuid>, Uuid, String), usize>,
}

impl<'a> TreeImport<'a> {
    pub fn new(tree: &'a mut Hierarchy) -> Self {
        let folder_names = tree
            .folders
            .iter()
            .map(|f| ((f.parent_id, name_key(&f.name)), f.id))
            .collect();
        let entry_names = tree
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| ((e.folder_id, name_key(&e.name)), i))
            .collect();
        let original_names = tree
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                tree.imported_names
                    .get(&e.id)
                    .map(|name| ((e.folder_id, e.shared_source_id, name_key(name)), i))
            })
            .collect();
        Self {
            tree,
            folder_names,
            entry_names,
            original_names,
        }
    }

    pub fn folders(
        &mut self,
        folders: &[DropFolder],
        destination: Option<Uuid>,
    ) -> Result<Vec<Uuid>, String> {
        let mut ids = Vec::with_capacity(folders.len());
        for folder in folders {
            let parent = folder.parent_index.map(|i| ids[i]).or(destination);
            let name = checked_name(&folder.name)?;
            let key = (parent, name_key(name));
            if self.entry_names.contains_key(&key) {
                return Err(format!(
                    "‘{name}’ 폴더를 가져올 위치에 같은 이름의 파일이 있습니다."
                ));
            }
            let id = *self.folder_names.entry(key).or_insert_with(|| {
                let id = Uuid::new_v4();
                self.tree.folders.push(Folder {
                    id,
                    parent_id: parent,
                    name: name.to_owned(),
                });
                id
            });
            ids.push(id);
        }
        Ok(ids)
    }

    pub fn file(&mut self, folder_id: Option<Uuid>, source: Uuid, base: &str) -> &str {
        let base = filename(base, 1);
        let base_key = name_key(&base);
        if let Some(&i) = self
            .original_names
            .get(&(folder_id, source, base_key.clone()))
        {
            return &self.tree.entries[i].name;
        }
        let mut number = 1;
        loop {
            let name = filename(&base, number);
            let key = (folder_id, name_key(&name));
            if let Some(&i) = self.entry_names.get(&key) {
                if number == 1 && self.tree.entries[i].shared_source_id == source {
                    return &self.tree.entries[i].name;
                }
            } else if !self.folder_names.contains_key(&key) {
                let i = self.tree.entries.len();
                self.entry_names.insert(key, i);
                let id = Uuid::new_v4();
                if number > 1 {
                    self.tree.imported_names.insert(id, base);
                    self.original_names.insert((folder_id, source, base_key), i);
                }
                self.tree.entries.push(FolderEntry {
                    id,
                    shared_source_id: source,
                    folder_id,
                    name,
                });
                return &self.tree.entries[i].name;
            }
            number += 1;
        }
    }
}
