use super::{Project, media_tree, visit_tree};
use crate::project::generated::named;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub(super) struct SharedFile {
    source: PathBuf,
    member: String,
}

// An edit can be undone after introducing a shared binding. Only include media
// needed by the saved edit or one of its production styles in the portable copy.
fn used_sources(project: &Project) -> HashSet<Uuid> {
    let mut ids = HashSet::new();
    for scene in &project.scenes {
        let s = &scene.settings;
        ids.extend(s.visual.iter().map(|v| v.source.asset_id));
        ids.extend(s.clips.iter().map(|c| c.visual.source.asset_id));
        ids.extend(s.overlays.iter().map(|c| c.asset_id));
        ids.extend(s.audio.iter().map(|a| a.asset_id));
    }
    ids.extend(project.bgm.iter().map(|c| c.asset_id));
    ids.extend(
        project
            .guideline_styles
            .iter()
            .flat_map(|s| s.reference_ids.iter().copied()),
    );
    ids
}

// Only the in-memory export snapshot is rewritten. Scene and asset IDs remain
// valid on a computer with no shared library, and the live project keeps its link.
pub(super) fn prepare(project: &mut Project, root: &Path) -> Result<Vec<SharedFile>, String> {
    if !project.assets.iter().any(|a| a.shared_source_id.is_some()) {
        return Ok(Vec::new());
    }
    let used = used_sources(project);
    project
        .assets
        .retain(|a| a.shared_source_id.is_none() || used.contains(&a.id));
    let mut reserved: HashSet<_> = project
        .assets
        .iter()
        .filter(|a| a.shared_source_id.is_none())
        .map(|a| a.project_relative_file().to_lowercase())
        .collect();
    let mut files = Vec::new();
    for asset in project
        .assets
        .iter_mut()
        .filter(|a| a.shared_source_id.is_some())
    {
        let source = asset.expected_path(&root.join("media"));
        let member = (1..)
            .map(|n| format!("media/{}", named(&asset.name, &asset.extension, n)))
            .find(|rel| !reserved.contains(&rel.to_lowercase()) && !root.join(rel).exists())
            .ok_or("공용 소스의 패키지 파일 이름을 정할 수 없습니다.")?;
        reserved.insert(member.to_lowercase());
        asset.shared_source_id = None;
        asset.shared_media_dir = None;
        asset.project_file = Some(member.clone());
        asset.folder_id = None;
        asset.removed_from_bin = false;
        asset.missing = false;
        files.push(SharedFile { source, member });
    }
    Ok(files)
}

pub(super) fn visit_package_files(
    root: &Path,
    shared: &[SharedFile],
    visit: &mut impl FnMut(&Path, &str, &fs::Metadata) -> Result<(), String>,
) -> Result<(), String> {
    visit_tree(root, "", visit)?;
    for file in shared {
        let meta = fs::symlink_metadata(&file.source).map_err(|e| {
            format!(
                "공용 소스를 패키지에 넣을 수 없습니다. {} ({e})",
                file.member
            )
        })?;
        if !meta.is_file() || media_tree::linked(&meta) {
            return Err(format!("공용 소스 파일을 확인해 주세요. {}", file.member));
        }
        visit(&file.source, &file.member, &meta)?;
    }
    Ok(())
}
