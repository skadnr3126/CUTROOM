import { useMemo, useRef, useState, type MouseEvent } from "react";
import { BinFolders, DestinationPicker } from "./BinFolders";
import { BinThumbnail, type BinMode } from "./BinThumbnail";
import type { MenuAction } from "./ClipMenu";
import { SourceRename } from "./SourceRename";
import { sharedEntriesDragType } from "./binDrag";
import { assetLabels, sourceDragType, type Asset } from "./project";
import { folderPath } from "./sourceFolders";
import type { SharedLibrary } from "./useSharedLibrary";

type Props = {
  library: SharedLibrary; selected: Asset | null; mode: BinMode; busy: boolean; hasScene: boolean;
  choose: (id: string) => void; startDrag: (id: string) => void; endDrag: () => void; place: () => void;
  onMenu: (menu: MenuAction) => void;
};

export function SharedSourceList({ library, selected, mode, busy, hasScene, choose, startDrag, endDrag, place, onMenu }: Props) {
  const { activeFolder, folders, entries, organize } = library;
  const [query, setQuery] = useState("");
  const [folderSelection, setFolderSelection] = useState<string | null>(null);
  const [selection, setSelection] = useState<string[]>(() => selected ? [selected.id] : []);
  const [moving, setMoving] = useState<string[] | null>(null);
  const [renaming, setRenaming] = useState<Asset | null>(null);
  const anchor = useRef<string | null>(null);
  const search = query.trim().toLocaleLowerCase();
  const siblings = useMemo(() => entries.filter(entry => (entry.folderId ?? null) === activeFolder), [activeFolder, entries]);
  const rows = useMemo(() => {
    if (!search) return siblings.map(asset => ({ asset, path: "" }));
    const byId = new Map(folders.map(f => [f.id, f]));
    const paths = new Map(folders.map(f => [f.id, folderPath(f.id, byId).map(parent => parent.name).join("/")]));
    const words = search.split(/\s+/);
    return entries.flatMap(asset => {
      const path = (asset.folderId && paths.get(asset.folderId)) || "";
      const name = (path + "/" + asset.name).toLocaleLowerCase();
      return words.every(word => name.includes(word)) ? [{ asset, path }] : [];
    });
  }, [siblings, entries, folders, search]);
  const selectedIds = useMemo(() => {
    const wanted = new Set(selection);
    return rows.filter(({asset}) => wanted.has(asset.id)).map(({asset}) => asset.id);
  }, [rows, selection]);
  const single = selectedIds.length === 1 && selected?.id === selectedIds[0] ? selected : null;
  function selectEntries(ids: string[]) {
    setFolderSelection(null);
    setMoving(null);
    setRenaming(null);
    setSelection(ids);
  }
  function open(id: string | null) {
    selectEntries([]);
    anchor.current = null;
    setQuery("");
    library.openFolder(id);
  }
  function selectFile(event: MouseEvent, id: string) {
    const first = rows.findIndex(({asset}) => asset.id === anchor.current);
    if (event.shiftKey && first >= 0) {
      const last = rows.findIndex(({asset}) => asset.id === id);
      selectEntries(rows.slice(Math.min(first, last), Math.max(first, last) + 1).map(({asset}) => asset.id));
    } else {
      selectEntries(event.ctrlKey || event.metaKey
        ? selectedIds.includes(id) ? selectedIds.filter(key => key !== id) : [...selectedIds, id]
        : [id]);
      anchor.current = id;
    }
    choose(id);
  }
  async function move(entryIds: string[], folderId: string | null) {
    endDrag();
    if (await organize({ type: "moveEntries", entryIds, folderId })) selectEntries([]);
  }
  return <>
    <input className="shared-search" type="search" aria-label="공용 소스 검색" placeholder="이름 또는 폴더 경로로 검색"
      value={query} onChange={event => setQuery(event.target.value)} />
    {library.error && <div className="folder-form" role="alert">{library.error}
      <button className="button compact" onClick={() => void library.refresh()}>다시 불러오기</button></div>}
    {moving && <DestinationPicker folders={folders} rootName="공용 보관함" busy={busy}
      onChoose={id => void move(moving, id)} close={() => setMoving(null)} />}
    <BinFolders key={activeFolder ?? "root"} shared siblingFileNames={siblings.map(entry => entry.name)}
      controls={{ folders, active: activeFolder, open, edit: organize, importFiles: library.importFiles }}
      mode={mode} busy={busy} onMenu={onMenu} move={move} selected={folderSelection} select={id => {
        selectEntries([]); anchor.current = null; setFolderSelection(id);
      }} selectedSources={selectedIds} selectSources={selectEntries} finishSelection={ids => {
        selectEntries(ids);
        anchor.current = ids[0] ?? null;
        if (ids.length === 1) choose(ids[0]);
      }} showFolderCards={!search} empty={!search && !library.loading && !library.error && !rows.length}>
      {rows.map(({asset, path}) => <button key={asset.id} data-source-id={asset.id} type="button" draggable={!busy}
        className={"source-item" + (selectedIds.includes(asset.id) ? " selected" : "")}
        aria-pressed={selectedIds.includes(asset.id)} aria-label={assetLabels[asset.kind] + " · " + asset.name}
        title={path ? path + "/" + asset.name : asset.name} onClick={event => selectFile(event, asset.id)}
        onKeyDown={event => { if (!busy && event.key === "F2") { event.preventDefault(); setRenaming(asset); } }}
        onContextMenu={event => {
          event.preventDefault();
          if (busy) return;
          const ids = selectedIds.includes(asset.id) ? selectedIds : [asset.id];
          selectEntries(ids);
          choose(asset.id);
          onMenu({ x: event.clientX, y: event.clientY, items: [
            { label: "폴더로 이동", run: () => setMoving(ids) },
            { label: "이름 바꾸기", run: () => setRenaming(asset) },
          ] });
        }}
        onDragStart={event => {
          const ids = selectedIds.includes(asset.id) ? selectedIds : [asset.id];
          event.dataTransfer.setData(sharedEntriesDragType, JSON.stringify(ids));
          if (!asset.missing) {
            event.dataTransfer.setData(sourceDragType, asset.sharedSourceId);
            startDrag(asset.sharedSourceId);
          }
          event.dataTransfer.effectAllowed = "copyMove";
        }} onDragEnd={endDrag}>
        {asset.missing && <span className="home-error">파일 누락</span>}
        <BinThumbnail asset={asset} mediaDir="" mode={mode} catalog />
        <span className="bin-name">{asset.name}</span>
        {search && <small className="bin-name shared-entry-path">{path || "공용 보관함"}</small>}
      </button>)}
      {!rows.length && !library.error && (library.loading || search) && <p className="center-empty">
        {library.loading ? "공용 소스를 불러오는 중…" : "검색 결과가 없습니다."}</p>}
    </BinFolders>
    {renaming && <SourceRename key={renaming.id} asset={renaming} busy={busy}
      save={(id, name) => organize({ type: "renameEntry", id, name })} close={() => setRenaming(null)} />}
    {selectedIds.length > 0 && <footer className="source-footer">
      <button type="button" className="button compact" disabled={busy} onClick={() => setMoving(selectedIds)}>
        {selectedIds.length > 1 ? selectedIds.length + "개 이동" : "폴더로 이동"}</button>
      {single && <button type="button" className="button wide" disabled={!hasScene || busy || single.missing} onClick={place}>
        {hasScene ? single.kind === "audio" ? "선택한 구간에 음성 넣기" : "선택한 구간에 넣기" : "대본 구간을 먼저 선택하세요"}
      </button>}
    </footer>}
  </>;
}
