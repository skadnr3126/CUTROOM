import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { readDropTree, type ExternalDrop } from "./dropTree";
import { importDroppedMedia } from "./mediaDrop";
import { type Asset, type FolderEdit, type SourceFolder, withSharedPath } from "./project";
import { invoke } from "./projectSession";
import { useCutroomEvent } from "./useCutroomEvent";
import type { SharedGroup } from "./sharedGroups";

type CatalogEntry = { id: string; sharedSourceId: string; name: string; folderId?: string | null };
type Inventory = { groupId: string; mediaDir: string; sources: Asset[]; folders: SourceFolder[]; entries: CatalogEntry[] };
const emptyInventory: Inventory = { groupId: "", mediaDir: "", sources: [], folders: [], entries: [] };
type CatalogEdit = Exclude<FolderEdit, { type: "moveSources" }>
  | { type: "moveEntries"; entryIds: string[]; folderId: string | null }
  | { type: "renameEntry"; id: string; name: string };
type Notice = { text: string; error?: boolean };
export type LibraryScope = "project" | "shared";
export type SharedLibrary = ReturnType<typeof useSharedLibrary>;

export function useSharedLibrary(group: SharedGroup | null, extensions: string[], notify: (notice: Notice) => void) {
  const groupId = group?.id;
  const currentGroup = useRef(groupId);
  currentGroup.current = groupId;
  const [scope, setScope] = useState<LibraryScope>("project");
  const [saved, setInventory] = useState<Inventory>(emptyInventory);
  const inventory = saved.groupId === groupId ? saved : emptyInventory;
  const [location, openFolder] = useState<string | null>(null);
  const { sources, entries } = useMemo(() => {
    const sources = inventory.sources.map(asset => withSharedPath(asset, inventory.mediaDir));
    const bySource = new Map(sources.map(asset => [asset.sharedSourceId, asset]));
    const entries = inventory.entries.flatMap(entry => {
      const asset = bySource.get(entry.sharedSourceId);
      return asset ? [{ ...asset, id: entry.id, sharedSourceId: entry.sharedSourceId, name: entry.name, folderId: entry.folderId ?? undefined }] : [];
    });
    return { sources, entries };
  }, [inventory]);
  const activeFolder = inventory.folders.some(folder => folder.id === location) ? location : null;
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [activity, setActivity] = useState("");
  const pending = useRef(false);
  const sequence = useRef(0);

  const show = useCallback((value: Inventory) => {
    if (value.groupId !== currentGroup.current) return;
    setInventory(value);
    setError("");
  }, []);
  const refresh = useCallback(async () => {
    if (!groupId || groupId !== currentGroup.current) return;
    const request = ++sequence.current;
    setLoading(true);
    try {
      const value = await invoke<Inventory>("shared_library_list", { groupId });
      if (request === sequence.current) show(value);
    } catch (e) {
      if (request === sequence.current && groupId === currentGroup.current) setError(String(e));
    } finally {
      if (request === sequence.current) setLoading(false);
    }
  }, [show, groupId]);
  useEffect(() => {
    openFolder(null);
    setError("");
    setInventory(emptyInventory);
  }, [groupId]);
  useEffect(() => { if (scope === "shared") void refresh(); }, [scope, refresh]);
  useCutroomEvent("cutroom-shared-sources-changed", () => { if (scope === "shared") void refresh(); });
  async function change(work: () => Promise<Inventory | null>, message?: string, status = "공용 소스 저장 중") {
    if (!groupId || groupId !== currentGroup.current) {
      notify({ text: "현재 프로젝트의 공유 그룹을 확인한 뒤 다시 시도해 주세요.", error: true });
      return false;
    }
    if (pending.current) return false;
    pending.current = true;
    setActivity(status);
    try {
      const value = await work();
      if (value && value.groupId === currentGroup.current) {
        show(value);
        if (message) notify({ text: message });
        await refresh();
        return true;
      }
    } catch (e) { notify({ text: String(e), error: true }); }
    finally { pending.current = false; setActivity(""); }
    return false;
  }

  function importFiles(input?: File[] | ExternalDrop, folderId = activeFolder) {
    return change(async () => {
      if (!input) return invoke<Inventory | null>("shared_library_import", { folderId, groupId });
      const batch = Array.isArray(input) ? input : await readDropTree(input, extensions);
      if (Array.isArray(batch) ? !batch.length : !batch.files.length && !batch.folders.length) {
        throw new Error("가져올 폴더 또는 미디어 파일이 없습니다.");
      }
      return importDroppedMedia<Inventory>(batch, undefined, folderId, "shared", groupId);
    });
  }
  function publish(assetIds: string[], folderId = activeFolder) {
    return change(() => invoke<Inventory>("shared_library_publish", { assetIds, folderId, groupId }), "선택한 소스를 공용 보관함에 저장했습니다.");
  }
  function publishFolder(folder: SourceFolder, destFolderId: string | null) {
    return change(() => invoke<Inventory>("shared_library_publish_folder", { projectFolderId: folder.id, destFolderId, groupId }),
      `공용 보관함에 ‘${folder.name}’ 폴더를 저장했습니다.`, "공용 보관함에 폴더 저장 중");
  }
  function organize(action: CatalogEdit) {
    return change(() => invoke<Inventory>("shared_library_organize", { action, groupId }));
  }
  return { group, scope, setScope, sources, folders: inventory.folders, entries, activeFolder, openFolder,
    loading, error, activity, refresh, importFiles, publish, publishFolder, organize };
}
