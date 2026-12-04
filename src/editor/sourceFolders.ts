import type { SourceFolder } from "./project";

export function folderPath(id: string | null, byId: Map<string, SourceFolder>) {
  const path: SourceFolder[] = [];
  const seen = new Set<string>();
  let folder = id ? byId.get(id) : undefined;
  while (folder && !seen.has(folder.id)) {
    seen.add(folder.id);
    path.push(folder);
    folder = folder.parentId ? byId.get(folder.parentId) : undefined;
  }
  return path.reverse();
}
