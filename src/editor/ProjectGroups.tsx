import { useRef, useState } from "react";
import { SharedGuidelines } from "./SharedGuidelines";
import { SharedSkills } from "./SharedSkills";
import { invoke } from "./projectSession";
import { defaultGroupId, type GroupDirectory, type SharedGroup } from "./sharedGroups";

type Props = {
  directory: GroupDirectory; group: SharedGroup; choose: (id: string) => void;
  selected: string[]; clearSelection: () => void; update: (work: () => Promise<GroupDirectory>) => Promise<GroupDirectory>;
  busy: boolean; setBusy: (busy: boolean) => void;
};

export function ProjectGroups({ directory, group, choose, selected, clearSelection, update, busy, setBusy }: Props) {
  const [edit, setEdit] = useState<{ id?: string; name: string } | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const pending = useRef(false);
  const canAssign = selected.some(id => (directory.memberships[id] ?? defaultGroupId) !== group.id);

  async function change(action: () => Promise<void>) {
    if (pending.current || busy) return;
    pending.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try { await action(); }
    catch (e) { setError(String(e)); }
    finally { pending.current = false; setBusy(false); }
  }

  function submitName() {
    if (!edit || !edit.name.trim()) return;
    const name = edit.name.trim();
    void change(async () => {
      if (edit.id) {
        await update(() => invoke("shared_group_rename", { id: edit.id, name }));
      } else {
        const result = await update(() => invoke("shared_group_create", { name }));
        const created = result.groups.find(item => item.name === name);
        if (created) choose(created.id);
      }
      setEdit(null);
    });
  }

  function assign() {
    void change(async () => {
      await update(() => invoke("shared_group_assign", { projectIds: selected, groupId: group.id }));
      setNotice(`‘${group.name}’ 그룹에 프로젝트 ${selected.length}개를 배정했습니다.`);
      clearSelection();
    });
  }

  return <section className="home-groups" aria-labelledby="group-heading">
    <h2 id="group-heading">공유 그룹</h2>
    <div className="group-actions">
      <select aria-label="공유 그룹" value={group.id} disabled={busy || !!edit}
        onChange={event => { choose(event.target.value); setNotice(""); setError(""); }}>
        {directory.groups.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
      </select>
      <SharedGuidelines key={group.id} group={group} />
      <SharedSkills group={group} />
      <button className="text-button" disabled={busy || !!edit} onClick={() => { setError(""); setNotice(""); setEdit({ name: "" }); }}>새 그룹</button>
      <button className="text-button" disabled={busy || !!edit} onClick={() => { setError(""); setNotice(""); setEdit({ id: group.id, name: group.name }); }}>이름 바꾸기</button>
    </div>
    {edit && <form className="group-form" onSubmit={e => { e.preventDefault(); submitName(); }}>
      <label htmlFor="group-name">{edit.id ? "변경할 이름" : "새 그룹 이름"}</label>
      <input id="group-name" autoFocus required value={edit.name} disabled={busy}
        onFocus={e => e.target.select()} onChange={e => setEdit({ ...edit, name: e.target.value })}
        onKeyDown={e => { if (e.key === "Escape" && !busy) { e.preventDefault(); setEdit(null); setError(""); } }} />
      <button className="button compact primary" disabled={busy || !edit.name.trim()}>{edit.id ? "저장" : "만들기"}</button>
      <button type="button" className="text-button" disabled={busy} onClick={() => { setEdit(null); setError(""); }}>취소</button>
    </form>}
    <div className="group-assignment">
      <span>그룹에 속한 프로젝트는 소스 보관함, 제작 지침과 스킬을 공유합니다.</span>
      <button className="button compact" disabled={busy || !!edit || !canAssign} onClick={assign}>
        {selected.length ? `선택한 ${selected.length}개를 이 그룹에 배정` : "선택한 프로젝트를 이 그룹에 배정"}
      </button>
    </div>
    {error && <p className="home-error" role="alert">{error}</p>}
    {notice && <p className="home-notice" role="status">{notice}</p>}
  </section>;
}
