import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { readDropTree, type ExternalDrop } from "./dropTree";
import { importDroppedMedia } from "./mediaDrop";
import { type Asset, type FolderEdit, type SourceFolder, withSharedPath } from "./project";
import { invoke } from "./projectSession";
import { useCutroomEvent } from "./useCutroomEvent";

type CatalogEntry = { id: string; sharedSourceId: string; name: string; folderId?: string | null };
type Inventory = { mediaDir: string; sources: Asset[]; folders: SourceFolder[]; entries: CatalogEntry[] };
type CatalogEdit = Exclude<FolderEdit, { type: "moveSources" }>
  | { type: "moveEntries"; entryIds: string[]; folderId: string | null }
  | { type: "renameEntry"; id: string; name: string };
type Notice = { text: string; error?: boolean };
export type LibraryScope = "project" | "shared";
export type SharedLibrary = ReturnType<typeof useSharedLibrary>;

export function useSharedLibrary(extensions: string[], notify: (notice: Notice) => void) {
  const [scope, setScope] = useState<LibraryScope>("project");
  const [inventory, setInventory] = useState<Inventory>({ mediaDir: "", sources: [], folders: [], entries: [] });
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
    setInventory(value);
    setError("");
  }, []);
  const refresh = useCallback(async () => {
    const request = ++sequence.current;
    setLoading(true);
    try {
      const value = await invoke<Inventory>("shared_library_list");
      if (request === sequence.current) show(value);
    } catch (e) {
      if (request === sequence.current) setError(String(e));
    } finally {
      if (request === sequence.current) setLoading(false);
    }
  }, [show]);
  useEffect(() => { if (scope === "shared") void refresh(); }, [scope, refresh]);
  useCutroomEvent("cutroom-shared-sources-changed", () => { if (scope === "shared") void refresh(); });
  async function change(work: () => Promise<Inventory | null>, message?: string, status = "공용 소스 저장 중") {
    if (pending.current) return false;
    pending.current = true;
    setActivity(status);
    try {
      const value = await work();
      if (value) {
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
      if (!input) return invoke<Inventory | null>("shared_library_import", { folderId });
      const batch = Array.isArray(input) ? input : await readDropTree(input, extensions);
      if (Array.isArray(batch) ? !batch.length : !batch.files.length && !batch.folders.length) {
        throw new Error("가져올 폴더 또는 미디어 파일이 없습니다.");
      }
      return importDroppedMedia<Inventory>(batch, undefined, folderId, "shared");
    });
  }
  function publish(assetIds: string[], folderId = activeFolder) {
    return change(() => invoke<Inventory>("shared_library_publish", { assetIds, folderId }), "선택한 소스를 공용 보관함에 저장했습니다.");
  }
  function publishFolder(folder: SourceFolder, destFolderId: string | null) {
    return change(() => invoke<Inventory>("shared_library_publish_folder", { projectFolderId: folder.id, destFolderId }),
      `공용 보관함에 ‘${folder.name}’ 폴더를 저장했습니다.`, "공용 보관함에 폴더 저장 중");
  }
  function organize(action: CatalogEdit) {
    return change(() => invoke<Inventory>("shared_library_organize", { action }));
  }
  return { scope, setScope, sources, folders: inventory.folders, entries, activeFolder, openFolder,
    loading, error, activity, refresh, importFiles, publish, publishFolder, organize };
}
