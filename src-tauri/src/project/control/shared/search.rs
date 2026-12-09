use super::{Kind, Uuid, Value, json, shared_library::Inventory};
use std::collections::HashMap;

fn child_path(parent: &str, name: &str) -> String {
    format!("{}/{}", parent.trim_end_matches('/'), name)
}

fn requested_path(path: &str) -> Result<String, String> {
    let components: Vec<_> = path
        .trim()
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .collect();
    if components.iter().any(|s| matches!(*s, "." | "..")) {
        return Err("공용 보관함 루트부터 폴더 이름을 입력해 주세요.".into());
    }
    Ok(format!("/{}", components.join("/")).to_lowercase())
}

pub(super) fn sources(
    inventory: Inventory,
    query: Option<&str>,
    kind: Option<Kind>,
    folder_path: Option<&str>,
    recursive: bool,
) -> Result<Value, String> {
    let by_id: HashMap<_, _> = inventory.folders.iter().map(|f| (f.id, f)).collect();
    let mut paths = HashMap::from([(None, String::from("/"))]);
    for folder in &inventory.folders {
        let mut parent = Some(folder.id);
        let mut pending = Vec::new();
        while !paths.contains_key(&parent) {
            let current = parent
                .and_then(|id| by_id.get(&id))
                .ok_or("공용 상위 폴더를 찾을 수 없습니다.")?;
            pending.push(*current);
            if pending.len() > by_id.len() {
                return Err("공용 폴더 경로가 순환합니다.".into());
            }
            parent = current.parent_id;
        }
        let mut path = paths[&parent].clone();
        for item in pending.into_iter().rev() {
            path = child_path(&path, &item.name);
            paths.insert(Some(item.id), path.clone());
        }
    }

    let requested = requested_path(folder_path.unwrap_or("/"))?;
    let (scope_id, scope_path) = paths
        .iter()
        .find(|(_, path)| path.to_lowercase() == requested)
        .ok_or_else(|| format!("공용 보관함에 해당 폴더가 없습니다. {requested}"))?;
    let prefix = if scope_id.is_none() {
        String::from("/")
    } else {
        format!("{scope_path}/")
    };
    let in_scope = |parent: Option<Uuid>| {
        parent == *scope_id
            || (recursive
                && paths
                    .get(&parent)
                    .is_some_and(|path| path.starts_with(&prefix)))
    };
    let folders: Vec<_> = inventory
        .folders
        .iter()
        .filter(|f| in_scope(f.parent_id))
        .map(|f| {
            json!({
                "folderId":f.id, "parentId":f.parent_id, "name":f.name, "path":paths[&Some(f.id)]
            })
        })
        .collect();

    let assets: HashMap<_, _> = inventory
        .sources
        .iter()
        .map(|asset| (asset.id, asset))
        .collect();
    let query = query.unwrap_or_default().trim().to_lowercase();
    let mut sources = Vec::new();
    for entry in inventory
        .entries
        .iter()
        .filter(|entry| in_scope(entry.folder_id))
    {
        let asset = assets
            .get(&entry.shared_source_id)
            .ok_or("공용 소스 정보를 찾을 수 없습니다.")?;
        if kind.is_some_and(|kind| kind != asset.kind)
            || !entry.name.to_lowercase().contains(&query)
        {
            continue;
        }
        let folder = paths
            .get(&entry.folder_id)
            .ok_or("공용 소스의 폴더를 찾을 수 없습니다.")?;
        sources.push(json!({
            "sharedSourceId":asset.id, "entryId":entry.id, "folderId":entry.folder_id,
            "name":entry.name, "folderPath":folder, "path":child_path(folder, &entry.name),
            "kind":asset.kind, "durationMs":asset.duration_ms, "hasAudio":asset.has_audio, "missing":asset.missing
        }));
    }
    Ok(json!({"groupId":inventory.group_id,"folderId":scope_id,"folderPath":scope_path,"folders":folders,"sources":sources}))
}
