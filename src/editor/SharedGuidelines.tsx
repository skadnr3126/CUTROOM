import { useEffect, useRef, useState } from "react";
import { invoke } from "./projectSession";
import { useCutroomEvent } from "./useCutroomEvent";
import type { SharedGroup } from "./sharedGroups";
import "./SharedLibrary.css";

type Guidelines = { revision: number; text: string };
type Draft = { base: Guidelines; text: string; latest?: Guidelines };

type Scope = { group: SharedGroup; expectedProjectGroup?: boolean };

export function SharedGuidelines({ group, expectedProjectGroup = false }: {group: SharedGroup | null; expectedProjectGroup?: boolean}) {
  const [opened, setOpened] = useState<SharedGroup | null>(null);
  return <>
    <button type="button" className="button compact" disabled={!group} title={group ? group.name + " · 공용 제작 지침" : undefined} onClick={() => setOpened(group)}>공용 제작 지침</button>
    {opened && <GuidelineDialog group={opened.id === group?.id ? group : opened} changed={opened.id !== group?.id}
      expectedProjectGroup={expectedProjectGroup} close={() => setOpened(null)} />}
  </>;
}

function GuidelineDialog({ group, expectedProjectGroup, changed, close }: Scope & { changed: boolean; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [message, setMessage] = useState("");
  const [saving, setSaving] = useState(false);
  const savingRef = useRef(false);
  useEffect(() => { dialog.current?.showModal(); void refresh(); }, []);
  useCutroomEvent("cutroom-shared-guidelines-changed", () => { void refresh(); });

  async function refresh() {
    if (changed) return;
    try {
      const saved = await invoke<Guidelines>("shared_guidelines_get", { groupId: group.id, expectedProjectGroup });
      setDraft(current => {
        if (!current) return { base: saved, text: saved.text };
        if (saved.revision <= (current.latest ?? current.base).revision) return current;
        if (current.text === current.base.text || current.text === saved.text) return { base: saved, text: saved.text };
        return { ...current, latest: saved };
      });
    } catch (e) { setMessage(String(e)); }
  }
  async function save() {
    if (changed || !draft || draft.latest || savingRef.current || draft.text === draft.base.text) return;
    savingRef.current = true;
    setSaving(true);
    setMessage("");
    try {
      await invoke<Guidelines>("shared_guidelines_save", { groupId: group.id, expectedProjectGroup, expected: draft.base.revision, text: draft.text });
      close();
    } catch (e) {
      setMessage(String(e));
      await refresh();
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  }
  return <dialog className="shared-guidelines" ref={dialog} aria-labelledby="shared-guide-title"
    onCancel={event => { event.preventDefault(); if (!saving) close(); }}
    onKeyDown={event => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
        event.preventDefault(); void save();
      }
    }}>
    <header><h2 id="shared-guide-title">{group.name} · 공용 제작 지침</h2></header>
    <p>‘{group.name}’ 그룹의 프로젝트를 편집할 때 Codex가 참고할 작업물의 목적, 시청자, 영상 톤과 편집 기준을 적어 두세요.</p>
    <textarea aria-label="공용 제작 지침 내용" autoFocus spellCheck={false} value={draft?.text ?? ""}
      disabled={!draft || saving} readOnly={changed} placeholder="어떤 작업물을 만드는지 설명해 주세요."
      onChange={e => { const text = e.target.value; setDraft(prev => prev && { ...prev, text }); }} />
    {changed && <p role="alert">공유 그룹이 변경되었습니다. 보관할 초안을 복사한 후 새 그룹의 지침을 열어 주세요.</p>}
    {!changed && draft?.latest && <div className="shared-conflict" role="status">
      <strong>다른 곳에서 지침을 수정했습니다.</strong>
      <details><summary>최신 내용 보기</summary><pre>{draft.latest.text || "(빈 지침)"}</pre></details>
      <button className="button compact" onClick={() => { const latest = draft.latest!; setDraft({ base: latest, text: latest.text }); setMessage(""); }}>최신 내용 사용</button>
      <button className="button compact" onClick={() => { setDraft({ base: draft.latest!, text: draft.text }); setMessage(""); }}>내 초안으로 계속 편집</button>
    </div>}
    {message && <p role="alert">{message} {!draft && <button className="button compact" onClick={() => void refresh()}>다시 불러오기</button>}</p>}
    <footer>
      <button type="button" className="button" disabled={saving} onClick={close}>{draft && draft.text !== draft.base.text ? "취소" : "닫기"}</button>
      <button type="button" className="button primary" disabled={changed || !draft || saving || !!draft.latest || draft.text === draft.base.text}
        onClick={() => void save()} title="저장 (Ctrl+S)">{saving ? "저장 중…" : "저장"}</button>
    </footer>
  </dialog>;
}
