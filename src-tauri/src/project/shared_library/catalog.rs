use super::super::{
    drop_tree::{self, DropFolder},
    files,
    model::{Asset, Kind},
    shared_groups,
};
use super::{
    hierarchy::{Folder, FolderEntry, Hierarchy, Organize, TreeImport},
    media_dir,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
struct Entry {
    sha256: String,
    asset: Asset,
}

#[derive(Default, Serialize, Deserialize)]
struct Catalog {
    sources: Vec<Entry>,
    #[serde(flatten)]
    hierarchy: Hierarchy,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StoredCatalog {
    Current(Catalog),
    Flat(Vec<Entry>),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Inventory {
    pub(crate) group_id: Uuid,
    pub(crate) media_dir: PathBuf,
    pub(crate) sources: Vec<Asset>,
    pub(crate) folders: Vec<Folder>,
    pub(crate) entries: Vec<FolderEntry>,
}

fn catalog_path(data: &Path, group_id: Uuid) -> PathBuf {
    shared_groups::storage_dir(data, group_id).join("shared-library/catalog.json")
}

fn save(data: &Path, group_id: Uuid, catalog: &Catalog) -> Result<(), String> {
    let path = catalog_path(data, group_id);
    fs::create_dir_all(path.parent().expect("catalog directory")).map_err(|e| e.to_string())?;
    files::atomic_json(&path, catalog)
}

fn load(data: &Path, group_id: Uuid) -> Result<Catalog, String> {
    let bytes = match fs::read(catalog_path(data, group_id)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Catalog::default()),
        Err(e) => return Err(format!("공용 소스 목록을 열 수 없습니다. {e}")),
    };
    match serde_json::from_slice(&bytes).map_err(|_| "공용 소스 목록을 읽을 수 없습니다.")?
    {
        StoredCatalog::Current(catalog) => Ok(catalog),
        StoredCatalog::Flat(sources) => {
            let entries = sources
                .iter()
                .map(|e| FolderEntry::legacy(e.asset.id, e.asset.name.clone()))
                .collect();
            Ok(Catalog {
                sources,
                hierarchy: Hierarchy::from_root_entries(entries),
            })
        }
    }
}

fn catalog_lock(data: &Path) -> Result<fs::File, String> {
    // All group catalogs publish into one immutable media directory.
    let library = data.join("shared-library");
    fs::create_dir_all(&library).map_err(|e| e.to_string())?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(library.join("catalog.lock"))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|_| "공용 보관함을 잠글 수 없습니다.")?;
    Ok(lock)
}

fn resolve_entry(root: &Path, entry: Entry) -> Result<Asset, String> {
    let mut asset = entry.asset;
    if Kind::from_extension(&asset.extension) != Some(asset.kind)
        || asset.shared_source_id != Some(asset.id)
    {
        return Err("공용 소스 정보가 올바르지 않습니다.".into());
    }
    asset.shared_media_dir = Some(root.to_path_buf());
    asset.missing = !asset.expected_path(root).is_file();
    Ok(asset)
}

pub(in super::super) fn source(data: &Path, group_id: Uuid, id: Uuid) -> Result<Asset, String> {
    let entry = load(data, group_id)?
        .sources
        .into_iter()
        .find(|e| e.asset.id == id)
        .ok_or("현재 공유 그룹의 보관함에서 소스를 찾을 수 없습니다.")?;
    let asset = resolve_entry(&media_dir(data), entry)?;
    if asset.missing {
        return Err("공용 원본 파일을 찾을 수 없습니다.".into());
    }
    Ok(asset)
}

fn inventory(data: &Path, group_id: Uuid, catalog: Catalog) -> Result<Inventory, String> {
    let root = media_dir(data);
    let sources = catalog
        .sources
        .into_iter()
        .map(|entry| resolve_entry(&root, entry))
        .collect::<Result<_, _>>()?;
    Ok(Inventory {
        group_id,
        media_dir: root,
        sources,
        folders: catalog.hierarchy.folders,
        entries: catalog.hierarchy.entries,
    })
}

pub(in super::super) fn list(data: &Path, group_id: Uuid) -> Result<Inventory, String> {
    inventory(data, group_id, load(data, group_id)?)
}

pub(in super::super) fn organize(
    data: &Path,
    group_id: Uuid,
    action: Organize,
) -> Result<Inventory, String> {
    let lock = catalog_lock(data)?;
    let mut catalog = load(data, group_id)?;
    catalog.hierarchy.apply(action)?;
    save(data, group_id, &catalog)?;
    drop(lock);
    inventory(data, group_id, catalog)
}

struct Pending {
    staged: NamedTempFile,
    asset: Asset,
    digest: String,
}

fn prepare(path: &Path, name: &str, dir: &Path, probe: Option<&Path>) -> Result<Pending, String> {
    if !path.is_absolute() || name.contains(['/', '\\']) || !path.is_file() {
        return Err("공용 보관함에 넣을 파일을 확인해 주세요.".into());
    }
    let mut staged = NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    let mut input = fs::File::open(path).map_err(|e| e.to_string())?;
    let (hash, _) =
        files::copy_and_hash(&mut input, staged.as_file_mut()).map_err(|e| e.to_string())?;
    let mut bytes = [0u8; 16];
    // Include the extension: a still and a video container must not share an asset ID.
    let mut identity = Sha256::new();
    let mut asset = files::inspect_asset(staged.path(), name, probe)?;
    identity.update(hash);
    identity.update(asset.extension.as_bytes());
    bytes.copy_from_slice(&identity.finalize()[..16]);
    asset.id = uuid::Builder::from_random_bytes(bytes).into_uuid();
    asset.shared_source_id = Some(asset.id);
    asset.shared_media_dir = Some(dir.to_path_buf());
    Ok(Pending {
        staged,
        asset,
        digest: hash.iter().map(|byte| format!("{byte:02x}")).collect(),
    })
}

pub(in super::super) fn import_tree(
    data: &Path,
    group_id: Uuid,
    destination: Option<Uuid>,
    folders: &[DropFolder],
    inputs: &[(&Path, &str, Option<usize>)],
) -> Result<Inventory, String> {
    if inputs.is_empty() && folders.is_empty() {
        return Err("공용 보관함에 넣을 소스 또는 폴더를 선택해 주세요.".into());
    }
    drop_tree::validate(folders)?;
    if inputs
        .iter()
        .any(|(_, _, index)| index.is_some_and(|i| i >= folders.len()))
    {
        return Err("가져올 파일의 폴더 위치를 확인해 주세요.".into());
    }
    let root = media_dir(data);
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let probe = files::find_tool(data, "ffprobe");
    let pending = inputs
        .iter()
        .map(|(path, name, folder)| {
            prepare(path, name, &root, probe.as_deref()).map(|p| (p, *folder))
        })
        .collect::<Result<Vec<_>, _>>()?;

    let lock = catalog_lock(data)?;
    let mut catalog = load(data, group_id)?;
    catalog.hierarchy.require_folder(destination)?;
    let old_sizes = (
        catalog.hierarchy.folders.len(),
        catalog.hierarchy.entries.len(),
        catalog.sources.len(),
    );
    let mut import = TreeImport::new(&mut catalog.hierarchy);
    let ids = import.folders(folders, destination)?;
    let mut known: HashMap<_, _> = catalog
        .sources
        .iter()
        .enumerate()
        .map(|(i, e)| (e.asset.id, i))
        .collect();
    for (
        Pending {
            staged,
            mut asset,
            digest,
        },
        folder,
    ) in pending
    {
        let source_id = asset.id;
        let folder_id = folder.map(|i| ids[i]).or(destination);
        let name = import.file(folder_id, source_id, &asset.name);
        let previous = known.get(&source_id).copied();
        if previous.is_some_and(|i| catalog.sources[i].sha256 != digest) {
            return Err("다른 내용의 공용 소스와 ID가 겹칩니다.".into());
        }
        if !asset.expected_path(&root).is_file() {
            files::persist_asset(staged, &root, &asset)?;
        }
        if previous.is_none() {
            asset.name = name.to_owned();
            known.insert(source_id, catalog.sources.len());
            catalog.sources.push(Entry {
                sha256: digest,
                asset,
            });
        }
    }
    // Publish the hierarchy only after all immutable media exists. A retry can reuse orphaned blobs.
    if old_sizes
        != (
            catalog.hierarchy.folders.len(),
            catalog.hierarchy.entries.len(),
            catalog.sources.len(),
        )
    {
        save(data, group_id, &catalog)?;
    }
    drop(lock);
    inventory(data, group_id, catalog)
}
