import { sourceDragType } from "./project";

export const binSelectionType = "application/x-cutroom-bin-selection";
export const folderDragType = "application/x-cutroom-folder";
export const sharedFolderDragType = "application/x-cutroom-shared-folder";
export const sharedEntriesDragType = "application/x-cutroom-shared-entries";

export function draggedSharedEntries(data: DataTransfer): string[] {
  try {
    const ids: unknown = JSON.parse(data.getData(sharedEntriesDragType));
    if (Array.isArray(ids) && ids.every(id => typeof id === "string")) return ids;
  } catch { /* The drag did not originate from a shared catalog entry. */ }
  return [];
}

export function draggedSourceIds(data: DataTransfer): string[] {
  const primary = data.getData(sourceDragType);
  if (!primary) return [];
  try {
    const group: unknown = JSON.parse(data.getData(binSelectionType) || "null");
    if (Array.isArray(group) && group.includes(primary) && group.every(id => typeof id === "string")) return group;
  } catch { /* Single-source drags only need the primary ID. */ }
  return [primary];
}
