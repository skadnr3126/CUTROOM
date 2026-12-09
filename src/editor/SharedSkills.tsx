import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { SharedGroup } from "./sharedGroups";
import { useSharedSkills } from "./useSharedSkills";
import "./SharedSkills.css";

type Props = { group: SharedGroup | null; expectedProjectGroup?: boolean };

export function SharedSkills({ group, expectedProjectGroup = false }: Props) {
  const [opened, setOpened] = useState<SharedGroup | null>(null);
  return <>
    <button type="button" className="button compact" disabled={!group}
      title={group ? group.name + " · 스킬 관리" : undefined} onClick={() => setOpened(group)}>스킬 관리</button>
    {opened && createPortal(<SkillDialog group={opened.id === group?.id ? group : opened}
      changed={opened.id !== group?.id} expectedProjectGroup={expectedProjectGroup}
      close={() => setOpened(null)} />, document.body)}
  </>;
}

type DialogProps = { group: SharedGroup; expectedProjectGroup: boolean; changed: boolean; close: () => void };

function SkillDialog({ group, expectedProjectGroup, changed, close }: DialogProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const state = useSharedSkills(group.id, expectedProjectGroup, changed);
  const { skills, id, locked, creating, dirty, saving, conflict, current, detail, preview, error } = state;
  const live = skills?.filter(s => !s.deleted);
  const deleted = skills?.filter(s => s.deleted);
  const archived = detail?.skill.deleted && !conflict;
  const showRestore = !!(preview || archived);
  const [showDeleted, setShowDeleted] = useState(false);
  useEffect(() => { dialog.current?.showModal(); }, []);
  useEffect(() => { if (archived) setShowDeleted(true); }, [archived]);
  async function dismiss() { if (await state.canLeave()) close(); }

  function rows(items: NonNullable<typeof skills>) {
    return items.map(item => <button type="button" key={item.id} disabled={locked}
      className="skill-item" aria-pressed={item.id === id} title={item.description}
      onClick={() => { if (item.id !== id || preview) void state.open(item.id); }}>
      <strong>{item.name}</strong>
      <span>{item.deleted ? "삭제됨" : item.enabled ? "사용 중" : "사용 안 함"} · 버전 {item.revision}</span>
    </button>);
  }

  return <dialog className="skill-manager" ref={dialog} aria-labelledby="skill-title"
    onCancel={event => { event.preventDefault(); void dismiss(); }}
    onDrop={event => event.stopPropagation()} onDragOver={event => event.stopPropagation()}
    onKeyDown={event => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
        event.preventDefault();
        if (!event.nativeEvent.isComposing) state.save();
      }
    }}>
    <header>
      <h2 id="skill-title">스킬 관리</h2>
      <span title={group.name}>{group.name}</span>
      <button type="button" className="button compact" disabled={locked || !skills}
        onClick={() => void state.open()}>＋ 새 스킬</button>
    </header>
    {changed && <p className="skill-warning" role="alert">공유 그룹이 바뀌었습니다. 필요한 초안을 복사한 뒤 새 그룹에서 다시 열어 주세요.</p>}
    {error && <div className="skill-warning" role="alert">{error}
      {!locked && <button className="button compact" onClick={state.reload}>다시 불러오기</button>}
    </div>}
    <div className="skill-workspace">
      <nav aria-label="그룹 스킬 목록">
        <div className="skill-section-label">그룹 스킬 {live?.length}</div>
        {creating && <div className="skill-item" aria-current="true"><strong>{current?.name || "새 스킬"}</strong><span>작성 중</span></div>}
        {live && rows(live)}
        {!live?.length && skills && !creating && <p>등록된 스킬이 없습니다.</p>}
        {!!deleted?.length && <>
          <button type="button" className="skill-archive" aria-expanded={showDeleted}
            onClick={() => setShowDeleted(!showDeleted)}>삭제한 스킬 {deleted.length} {showDeleted ? "▴" : "▾"}</button>
          {showDeleted && rows(deleted)}
        </>}
      </nav>
      {current ? <SkillEditor key={id} state={state} /> :
        <div className="skill-empty">
          {error ? "스킬을 불러올 수 없습니다." : !skills || id ? "스킬을 불러오는 중…" :
            <><strong>반복하는 편집 작업을 스킬로 등록하세요.</strong>
              <span>Codex가 요청에 맞는 스킬을 골라 이 그룹의 프로젝트에 적용합니다.</span>
              <button type="button" className="button" disabled={locked} onClick={() => void state.open()}>새 스킬 만들기</button></>}
        </div>}
    </div>
    <footer>
      {detail && !showRestore && !conflict && <button type="button" className="button danger" disabled={locked || dirty}
        onClick={() => void state.remove()}>삭제</button>}
      <span role="status">{saving ? "저장 중…" : dirty ? "저장하지 않은 변경 사항" : preview ? "이전 버전 미리보기" :
        archived ? "삭제한 스킬" : detail ? "버전 " + detail.currentRevision + " 저장됨" : ""}</span>
      {dirty && !creating && !conflict && <button type="button" className="button" disabled={locked} onClick={state.reset}>변경 취소</button>}
      <button type="button" className="button" disabled={saving} onClick={() => void dismiss()}>닫기</button>
      {showRestore ? <button type="button" className="button primary" disabled={locked || !state.restoreVersion}
        onClick={() => void state.restore()}>버전 {state.restoreVersion} 복원</button>
        : <button type="button" className="button primary" disabled={!state.canSave} title="저장 (Ctrl+S)"
          onClick={state.save}>{creating ? "스킬 만들기" : "저장"}</button>}
    </footer>
  </dialog>;
}

function SkillEditor({ state }: { state: ReturnType<typeof useSharedSkills> }) {
  const { detail, current, dirty, conflict, locked, editable, preview, edit } = state;
  if (!current) return null;
  return <div className="skill-editor">
    <div className="skill-settings">
      <label><input type="checkbox" checked={current.enabled} disabled={!editable}
        onChange={e => edit({ enabled: e.target.checked })} /> 이 그룹에서 사용</label>
      {detail && <label>수정 이력
        <select disabled={locked || dirty} value={preview ?? detail.currentRevision}
          onChange={e => {
            const revision = Number(e.target.value);
            void state.open(state.id, revision === detail.currentRevision ? undefined : revision);
          }}>
          {detail.history.map(v => <option key={v.revision} value={v.revision} disabled={v.deleted && v.revision !== detail.currentRevision}>
            버전 {v.revision}{v.revision === detail.currentRevision ? " (현재)" : ""}{v.deleted ? " · 삭제" : v.enabled ? "" : " · 사용 안 함"}
          </option>)}
        </select>
      </label>}
    </div>
    {conflict && detail && <div className="skill-warning" role="alert">
      <strong>{detail.skill.deleted ? "다른 곳에서 이 스킬을 삭제했습니다." : "다른 곳에서 이 스킬을 수정했습니다."}</strong>
      <details><summary>최신 버전 {detail.currentRevision} 확인</summary>
        <pre>{[detail.skill.name, detail.skill.enabled ? "사용 중" : "사용 안 함", detail.skill.description, detail.skill.text].join("\n\n")}</pre>
      </details>
      <button className="button compact" disabled={locked} onClick={state.reset}>최신 내용 사용</button>
      <button className="button compact" disabled={locked} onClick={state.keepDraft}>
        {detail.skill.deleted ? "초안을 새 스킬로 편집" : "내 초안으로 계속 편집"}
      </button>
    </div>}
    <label>스킬 이름
      <input autoFocus={state.creating} value={current.name} readOnly={!editable} placeholder="예) BGM 선곡과 배치"
        onChange={e => edit({ name: e.target.value })} />
    </label>
    <label>언제 사용하나요?
      <textarea rows={2} value={current.description} readOnly={!editable} placeholder="예) 브금을 넣거나 비슷한 분위기의 곡을 이어 달라고 할 때"
        onChange={e => edit({ description: e.target.value })} />
    </label>
    <label className="skill-body">작업 지침
      <textarea spellCheck={false} value={current.text} readOnly={!editable} placeholder="작업 순서, 지켜야 할 기준과 확인할 내용을 적어 주세요."
        onChange={e => edit({ text: e.target.value })} />
    </label>
  </div>;
}
