import { useEffect } from "react";
import { DestinationPicker } from "./BinFolders";
import type { SourceFolder } from "./project";
import { useCutroomEvent } from "./useCutroomEvent";
import type { SharedLibrary } from "./useSharedLibrary";

export function PublishFolderPicker({ folder, library, busy, close }: {
  folder: SourceFolder; library: SharedLibrary; busy: boolean; close: () => void;
}) {
  const { refresh, loading, error } = library;
  useCutroomEvent("cutroom-shared-sources-changed", () => void refresh());
  useEffect(() => { void refresh(); }, [refresh]);

  if (!library.group || loading || error) return <div className="folder-form">
    {!library.group || loading ? <span role="status">공용 폴더 불러오는 중…</span> : <>
      <span role="alert">{error}</span>
      <button type="button" className="text-button" onClick={() => void refresh()}>다시 불러오기</button>
    </>}
    <button type="button" className="text-button" disabled={busy} onClick={close}>취소</button>
  </div>;

  return <DestinationPicker folders={library.folders} rootName={library.group.name + " · 공용 보관함 (최상위)"}
    prompt={`‘${folder.name}’ 폴더를 보낼 위치`} busy={busy} close={close}
    onChoose={async id => {
      if (await library.publishFolder(folder, id)) close();
      else await refresh();
    }} />;
}
