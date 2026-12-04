import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import type { Scene } from "./project";

type Draft = { base: string; text: string };
type Save = (id: string, draft: Draft) => Promise<void>;

function recover(key: string): Map<string, Draft> {
  try {
    const entries = Object.entries(JSON.parse(localStorage.getItem(key) ?? "{}"));
    return new Map(entries.filter((entry): entry is [string, Draft] => {
      const value = entry[1] as Partial<Draft> | null;
      return typeof value?.base === "string" && typeof value.text === "string";
    }));
  } catch { return new Map(); }
}

export function useSceneScriptAutosave(projectId: string, scenes: Scene[], ready: boolean, save: Save) {
  const key = "cutroom.scene-script-drafts.v1." + projectId;
  const [drafts] = useState(() => recover(key));
  const [version, changed] = useReducer(n => n + 1, 0);
  const failed = useRef(new Map<string, string>());
  const composing = useRef<string | null>(null);
  const writing = useRef<string | null>(null);
  const queue = useRef<Promise<boolean> | null>(null);
  const latestSave = useRef(save);
  latestSave.current = save;

  const publish = useCallback(() => {
    try {
      if (drafts.size) localStorage.setItem(key, JSON.stringify(Object.fromEntries(drafts)));
      else localStorage.removeItem(key);
    } catch { /* The pending edit can still be saved to the project. */ }
    changed();
  }, [drafts, key]);

  const flush = useCallback((): Promise<boolean> => {
    if (queue.current) return queue.current;
    async function drain() {
      for (;;) {
        const entry = Array.from(drafts).find(([id]) => !failed.current.has(id) && composing.current !== id);
        if (!entry) return drafts.size === 0;
        const [id, snapshot] = entry;
        writing.current = id;
        try {
          await latestSave.current(id, snapshot);
          const next = drafts.get(id);
          if (next?.text === snapshot.text) drafts.delete(id);
          else if (next) drafts.set(id, { base: snapshot.text, text: next.text });
        } catch (error) {
          failed.current.set(id, error instanceof Error ? error.message : String(error));
        } finally {
          writing.current = null;
          publish();
        }
      }
    }
    queue.current = drain().finally(() => { queue.current = null; });
    return queue.current;
  }, [drafts, publish]);

  useEffect(() => {
    if (!ready) return;
    for (const id of drafts.keys()) {
      if (!scenes.some(scene => scene.id === id)) {
        drafts.delete(id);
        failed.current.delete(id);
        publish();
      }
    }
  }, [scenes, ready, drafts, publish]);

  useEffect(() => {
    if (!ready || !drafts.size) return;
    const timer = window.setTimeout(() => { void flush(); }, 600);
    return () => window.clearTimeout(timer);
  }, [version, drafts, ready, flush]);

  function update(scene: Scene, text: string) {
    const base = drafts.get(scene.id)?.base ?? scene.text;
    if (text === base && writing.current !== scene.id) drafts.delete(scene.id);
    else drafts.set(scene.id, { base, text });
    failed.current.delete(scene.id);
    publish();
  }

  function retry(scene: Scene) {
    const draft = drafts.get(scene.id);
    if (!draft) return;
    drafts.set(scene.id, { base: scene.text, text: draft.text });
    failed.current.delete(scene.id);
    publish();
    void flush();
  }

  function compose(id: string, active: boolean) {
    if (!active && composing.current !== id) return;
    composing.current = active ? id : null;
    changed();
  }

  return { drafts, failures: failed.current, flush, update, retry, compose };
}
