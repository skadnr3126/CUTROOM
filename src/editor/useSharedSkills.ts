import { useEffect, useRef, useState } from "react";
import { invoke } from "./projectSession";
import { useCutroomEvent } from "./useCutroomEvent";

type Fields = { name: string; description: string; text: string; enabled: boolean };
type Version = { name: string; revision: number; enabled: boolean; deleted: boolean };
type Summary = Version & { id: string; description: string };
type Detail = { skill: Summary & Fields; currentRevision: number; history: Version[] };
type Draft = { base: number; fields: Fields };
type Mutation =
  | ({ action: "create_skill" } & Fields)
  | ({ action: "update_skill"; expected: number } & Fields)
  | { action: "delete_skill"; expected: number }
  | { action: "restore_skill"; expected: number; revision: number };

function fields({ name, description, text, enabled }: Fields): Fields {
  return { name, description, text, enabled };
}

export function useSharedSkills(groupId: string, expectedProjectGroup: boolean, changed: boolean) {
  const [skills, setSkills] = useState<Summary[] | null>(null);
  const [id, setId] = useState("");
  const [preview, setPreview] = useState<number>();
  const [detail, setDetail] = useState<Detail>();
  const [draft, setDraft] = useState<Draft>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  const listing = useRef(0);
  const writing = useRef(false);

  function request<T>(args: { action: "list_skills"; includeDeleted: true } |
    { action: "get_skill"; skillId: string; revision?: number } | (Mutation & { skillId: string })) {
    return invoke<T>("shared_skills", { request: { groupId, ...args }, expectedProjectGroup });
  }

  async function refresh() {
    if (changed) return;
    const ticket = ++listing.current;
    try {
      const result = await request<{ skills: Summary[] }>({ action: "list_skills", includeDeleted: true });
      if (ticket !== listing.current) return;
      setSkills(result.skills);
      setId(current => current || result.skills.find(s => !s.deleted)?.id || "");
    } catch (e) { if (ticket === listing.current) setError(String(e)); }
  }
  useCutroomEvent("cutroom-shared-skills-changed", () => { void refresh(); });
  useEffect(() => {
    void refresh();
    return () => { listing.current++; };
  }, [changed]);

  const row = skills?.find(s => s.id === id);
  const creating = draft?.base === 0;
  // Read bodies only for the selected skill. An incoming revision never replaces local edits.
  useEffect(() => {
    if (changed || !id || creating || saving) return;
    let active = true;
    void request<Detail>({ action: "get_skill", skillId: id, revision: preview }).then(result => {
      if (active) setDetail(result);
    }).catch(e => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [id, preview, row?.revision, changed, creating, saving, retry]);

  const skill = detail?.skill;
  const conflict = !!draft && !creating && draft.base !== detail?.currentRevision;
  const current = draft?.fields ?? skill;
  const dirty = !!draft && (!creating || !!(draft.fields.name || draft.fields.description || draft.fields.text || !draft.fields.enabled));
  const locked = changed || saving;
  const editable = !locked && !preview && (!skill?.deleted || conflict);
  const canSave = editable && !conflict && dirty && !!current?.name.trim() &&
    !!current.description.trim() && !!current.text.trim();

  async function confirm(message: string) {
    try { return await window.confirm(message); }
    catch (e) { setError(String(e)); return false; }
  }

  async function canLeave() {
    return !writing.current && (!dirty || await confirm("저장하지 않은 변경 사항을 버릴까요?"));
  }

  async function open(skillId?: string, revision?: number) {
    if (locked || !await canLeave()) return;
    setError("");
    setId(skillId ?? crypto.randomUUID());
    setPreview(revision);
    setDetail(undefined);
    setDraft(skillId ? undefined : { base: 0, fields: { name: "", description: "", text: "", enabled: true } });
  }

  function edit(change: Partial<Fields>) {
    if (!current || !editable) return;
    const next = { ...fields(current), ...change };
    if (skill && !conflict && next.name === skill.name && next.description === skill.description &&
      next.text === skill.text && next.enabled === skill.enabled) setDraft(undefined);
    else setDraft({ base: draft?.base ?? detail!.currentRevision, fields: next });
  }

  async function write(mutation: Mutation) {
    if (locked || writing.current || conflict) return;
    writing.current = true;
    setSaving(true);
    setError("");
    try {
      const saved = await request<Detail>({ ...mutation, skillId: id });
      setDraft(undefined);
      setPreview(undefined);
      setDetail(saved);
    } catch (e) { setError(String(e)); }
    finally {
      writing.current = false;
      setSaving(false);
      void refresh();
    }
  }

  function save() {
    if (!canSave || !draft) return;
    void write(creating ? { action: "create_skill", ...draft.fields }
      : { action: "update_skill", expected: draft.base, ...draft.fields });
  }

  async function remove() {
    if (!detail || dirty || preview || detail.skill.deleted ||
      !await confirm("‘" + detail.skill.name + "’ 스킬을 삭제할까요? 삭제한 스킬 목록에서 복원할 수 있습니다.")) return;
    void write({ action: "delete_skill", expected: detail.currentRevision });
  }

  const restoreVersion = skill?.deleted
    ? detail?.history.find(v => !v.deleted && v.revision < skill.revision)?.revision
    : preview;
  async function restore() {
    if (!detail || dirty || !restoreVersion ||
      !await confirm("버전 " + restoreVersion + "의 내용과 사용 설정을 새 버전으로 복원할까요?")) return;
    void write({ action: "restore_skill", expected: detail.currentRevision, revision: restoreVersion });
  }

  function keepDraft() {
    if (!draft || !detail || locked) return;
    if (detail.skill.deleted) {
      setId(crypto.randomUUID());
      setDetail(undefined);
      setDraft({ ...draft, base: 0 });
    } else {
      setDraft({ ...draft, base: detail.currentRevision });
    }
    setError("");
  }

  return {
    skills, id, preview, detail, current, dirty, conflict, creating, saving, locked, editable, canSave,
    canLeave, open, edit, save, remove, restore, restoreVersion, keepDraft,
    reset: () => { setDraft(undefined); setError(""); },
    error, reload: () => { setError(""); setRetry(value => value + 1); void refresh(); },
  };
}
