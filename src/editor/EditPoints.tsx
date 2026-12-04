import { useEffect, useRef, useState } from "react";
import { sceneLabel, type Asset, type EditPoint } from "./project";
import type { timelineSections } from "./timeline";
import { sourceTime } from "./videoTrim";
import "./EditPoints.css";

type PositionedPoint = { point: EditPoint; position: number | null; sceneName: string; assetName?: string };

export function positionEditPoints(points: EditPoint[], sections: ReturnType<typeof timelineSections>, assets: ReadonlyMap<string, Asset>): PositionedPoint[] {
  const byId = new Map(sections.map(section => [section.scene.id, section]));
  return points.map(point => {
    const section = byId.get(point.sceneId);
    const position = section && point.atMs !== null && !point.problem ? section.start + point.atMs : null;
    const assetName = point.assetId ? assets.get(point.assetId)?.name : undefined;
    return { point, position, sceneName: section ? sceneLabel(section.scene, section.index) : "삭제된 구간", assetName };
  });
}

type PointNavigation = { points: PositionedPoint[]; jump: (point: EditPoint) => void };

export function EditPointFlags({ points, start, end, pixelsPerMs, viewport, jump }: PointNavigation & {
  start: number; end: number; pixelsPerMs: number; viewport: { left: number; right: number };
}) {
  return points.map(({ point, position, sceneName }) => {
    if (position === null || position < start || position >= end) return null;
    const x = (position - start) * pixelsPerMs;
    if (x < viewport.left - 32 || x > viewport.right) return null;
    const name = "편집점 " + point.number;
    return <button key={point.number} type="button" className="edit-point-flag"
      style={{ left: x }} title={name + " · " + sceneName + " · " + sourceTime(position)}
      aria-label={name + " 위치로 이동"} onClick={() => jump(point)}>{point.number}</button>;
  });
}

export function EditPointControls({ points, busy, canAdd, add, jump, remove }: PointNavigation & {
  busy: boolean; canAdd: boolean; add: () => void; remove: (number: number) => void;
}) {
  const [open, setOpen] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { if (open && !dialog.current?.open) dialog.current?.showModal(); }, [open]);
  return <div className="edit-point-tools" role="group" aria-label="타임라인 편집점">
    <button type="button" className="button compact" disabled={!canAdd} onClick={add}
      title="편집본 재생 위치에 번호를 붙여 에이전트와 공유">＋ 편집점</button>
    <button type="button" className="button compact" aria-haspopup="dialog" disabled={!points.length}
      onClick={() => setOpen(true)}>편집점 목록 ({points.length})</button>
    {open && <dialog className="edit-point-dialog" ref={dialog} aria-labelledby="edit-point-title" onClose={() => setOpen(false)}>
      <header><h2 id="edit-point-title">편집점 목록</h2>
        <button type="button" className="button compact" onClick={() => dialog.current?.close()}>닫기</button></header>
      {points.length ? <ul>{points.map(({ point, position, sceneName, assetName }) => <li key={point.number}>
        <button type="button" disabled={position === null} className="edit-point-link"
          aria-label={"편집점 " + point.number + " 위치로 이동"} onClick={() => { jump(point); dialog.current?.close(); }}>
          <strong>편집점 {point.number}</strong><small>{sceneName}{position !== null && " · " + sourceTime(position)}{assetName && " · " + assetName}</small>
          {position === null && <small className="edit-point-error">{point.problem || "위치를 찾을 수 없습니다."}</small>}
        </button>
        <button type="button" className="button compact" disabled={busy} aria-label={"편집점 " + point.number + " 삭제"}
          onClick={() => remove(point.number)}>삭제</button>
      </li>)}</ul> : <p>저장된 편집점이 없습니다.</p>}
    </dialog>}
  </div>;
}
