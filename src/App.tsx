import { SharedGuidelines } from "./editor/SharedGuidelines";
import { SharedSkills } from "./editor/SharedSkills";
import { useSharedLibrary } from "./editor/useSharedLibrary";
import { useProjectGroup } from "./editor/sharedGroups";
import { captureExternalDrop, type ExternalDrop } from "./editor/dropTree";
import { useEffect, useRef, useState } from "react";
import { useSceneRename } from "./editor/SceneTitleInput";
import { ScriptPanel, type ScriptJump } from "./editor/ScriptPanel";
import { Stage } from "./editor/Stage";
import { CaptureControls } from "./editor/CaptureControls";
import { EditorLayout } from "./editor/EditorLayout";
import { emptyProject, mediaTrack, sceneClips, sceneLabel, sceneSettings, withClips, useProject, videoDuration, type MediaTrack, type Project, type Scene, type SceneSettings } from "./editor/project";
import { useTimelineUndoKey } from "./editor/useTimelineUndoKey";
import { useImagePaste } from "./editor/useImagePaste";
import { Brand, ProjectHome } from "./editor/ProjectHome";
import { openSession, type EditorSeek, type ProjectSession } from "./editor/projectSession";
import { useScriptDraft } from "./editor/scriptDraft";
import { useSceneScriptAutosave } from "./editor/useSceneScriptAutosave";
import "./App.css";

type NoteDraft = { original: string; notes: string };

export default function App() {
  const [session,setSession] = useState<ProjectSession | null>(null);
  const [error,setError] = useState("");
  const [editing, setEditing] = useState(() => new URLSearchParams(location.search).get("view") === "editor");
  const [initialSeek, setInitialSeek] = useState<EditorSeek>();
  useEffect(() => { void openSession().then(setSession).catch(e => setError(String(e))); }, []);
  if (!session) return <main role="status">{error || "프로젝트 여는 중…"}{error && <button onClick={() => location.reload()}>다시 열기</button>}</main>;
  if (!editing) return <ProjectHome session={session} resume={seek => {setInitialSeek(seek); setEditing(true);}} />;
  return <Editor session={session} initialSeek={initialSeek}/>;
}

function Editor({session, initialSeek}: {session:ProjectSession; initialSeek?:EditorSeek}) {
  const [leaving, setLeaving] = useState(false);
  const [captureBusy,setCaptureBusy] = useState(false);
  const { view, task, relinkSource, notice, setNotice, load, edit, saveSceneScript, importMedia, captureRegion, saveRecording, readScriptFile, exportMp4, saveClip } = useProject();
  const [sceneId, setSceneId] = useState<string | null>(null);
  const [recordingTrack, setRecordingTrack] = useState<MediaStreamTrack | null>(null);
  const [folderView, setFolderView] = useState<string | null>(null);
  const [sourceSelection, setSourceSelection] = useState<{ id: string; groupId?: string } | null>(null);
  const [mode, setMode] = useState<"timeline" | "source">("timeline");
  const [selectionVersion, bumpSelection] = useState(0);
  const [timelineJump, setTimelineJump] = useState<ScriptJump | null>(null);
  const [drafts, setDrafts] = useState<Record<string, NoteDraft>>({});
  const confirmingRemoval = useRef(false);
  const project = view?.project ?? emptyProject;
  const { value: group, error: groupError, refresh: refreshGroup } = useProjectGroup();
  const shared = useSharedLibrary(group, view?.mediaExtensions ?? [], setNotice);
  const folders = project.folders ?? [];
  const activeFolder = folders.some(f => f.id === folderView) ? folderView : null;
  const script = useScriptDraft(project.scenes, session);
  const writing = useSceneScriptAutosave(session.id, project.scenes, !!view, saveSceneScript);
  const scene = project.scenes.find((entry) => entry.id === sceneId) ?? project.scenes[0] ?? null;
  const selectionGroupId = shared.scope === "shared" ? group?.id : undefined;
  const source = sourceSelection?.groupId === selectionGroupId
    ? (shared.scope === "shared" ? shared.entries : project.assets).find(entry => entry.id === sourceSelection?.id && !entry.removedFromBin) ?? null
    : null;
  const scriptStatus = writing.failures.size ? "대본 저장 확인 필요" : writing.drafts.size ? "대본 저장 대기 중" : null;
  const activity = [task ?? scriptStatus, shared.activity, recordingTrack && "화면 녹화 중"].filter(Boolean).join(" · ");
  useEffect(() => { if (session.notice) setNotice({text:session.notice}); }, [session]);
  const busy = !!task || !!shared.activity || !view || leaving;
  const note = scene && draftFor(scene);
  const scriptSaving = task === "대본 저장 중";

  async function goHome() {
    if (leaving || (task && !scriptSaving) || captureBusy || shared.activity) return;
    if (project.scenes.some(target => draftFor(target))) {
      setNotice({text:"수정 중인 기타 특이 사항을 저장한 뒤 홈으로 돌아가 주세요."});
      return;
    }
    setLeaving(true);
    try {
      if (!await writing.flush()) throw new Error("구간 대본의 자동 저장 상태를 확인해 주세요.");
      await script.flush();
      window.location.replace(window.location.pathname);
    } catch (error) {
      setLeaving(false);
      setNotice({text:String(error), error:true});
    }
  }

  function draftFor(target: Scene) {
    const pending = drafts[target.id];
    return pending?.original === (target.notes ?? "") ? pending : undefined;
  }

  function chooseScene(id: string, showEditor = true) {
    setSceneId(id);
    setMode("timeline");
    if (showEditor) bumpSelection((version) => version + 1);
  }

  function chooseSource(id: string) {
    setSourceSelection({ id, groupId: selectionGroupId });
    setMode("source");
  }

  const rename = useSceneRename(async ({ id, original, value }) => {
    const target = project.scenes.find(s => s.id === id);
    if (!target || (target.name ?? "") !== original) {
      setNotice({ text: "구간 이름이 변경되었습니다. Esc를 누르고 새 이름을 확인해 주세요." });
      return false;
    }
    const next = await edit({ type: "renameScene", id, expected: target.revision, name: value });
    if (!next) return false;
    return true;
  });

  async function importSources(files?: File[] | ExternalDrop, folderId: string | null = null) {
    const existing = new Set(project.assets.map(asset => asset.id));
    const next = await importMedia(files, folderId);
    return next?.assets.filter(asset => !existing.has(asset.id)).map(asset => asset.id) ?? [];
  }

  async function importToBin(files?: File[] | ExternalDrop, folderId = activeFolder) {
    const [first] = await importSources(files, folderId);
    if (first) chooseSource(first);
  }

  useImagePaste(images => {
    if (busy) setNotice({ text: "현재 작업이 끝난 뒤 이미지를 다시 붙여넣어 주세요." });
    else if (shared.scope === "shared") void shared.importFiles(images);
    else void importToBin(images);
  });

  function updateDraft(field: "text" | "notes", value: string) {
    if (!scene) return;
    if (field === "text") {
      if (!busy || (scriptSaving && !leaving)) writing.update(scene, value);
      return;
    }
    if (busy) return;
    setDrafts(current => {
      const next = { ...current };
      const original = scene.notes ?? "";
      if (value === original) delete next[scene.id];
      else next[scene.id] = { original, notes: value };
      return next;
    });
  }

  function forgetDraft(id: string) {
    setDrafts((current) => {
      const next = { ...current };
      delete next[id];
      return next;
    });
  }

  function showAddedScene(next: Project | null, showEditor = true) {
    const added = next?.scenes.find((candidate) => !project.scenes.some((old) => old.id === candidate.id));
    if (added) chooseScene(added.id, showEditor);
    return added?.id ?? null;
  }

  async function saveScene(target: Scene, settings: SceneSettings) {
    const next = await edit({ type: "updateScene", id: target.id, expected: target.revision, settings });
    if (next) {
      forgetDraft(target.id);
      chooseScene(target.id);
    }
  }

  async function moveScene(id: string, targetId: string, after: boolean) {
    const next = await edit({ type: "moveScene", id, targetId, after });
    if (next) chooseScene(id);
  }

  async function changePlacement(id: string, track: MediaTrack, assetId: string | null, clipId?: string) {
    const target = project.scenes.find((entry) => entry.id === id);
    if (!target || !view || busy) return;
    const asset = project.assets.find((candidate) => candidate.id === assetId);
    const settings = sceneSettings(target);
    if (track === "audio") {
      await storePlacement(target, { ...settings, audio: assetId ? { assetId, inMs: 0 } : null });
      return;
    }
    const clips = sceneClips(target);
    if (asset && asset.kind !== "audio") {
      const durationMs = asset.kind === "video" ? Math.min(await videoDuration(view.mediaDir, asset) ?? target.durationMs, 86_400_000)
        : clips.length ? 3000 : target.durationMs;
      await storePlacement(target, withClips(settings, [...clips, {
        id: crypto.randomUUID(), assetId: asset.id, inMs: 0, durationMs,
        trim: asset.kind === "video" ? { offsetMs: 0, outMs: durationMs } : undefined,
      }]));
    } else if (!assetId && clipId) {
      await storePlacement(target, withClips(settings, clips.filter((clip) => clip.id !== clipId)));
    }
  }

  async function storePlacement(target: Scene, settings: SceneSettings) {
    const { id } = target;
    const next = await edit({ type: "updateScene", id, expected: target.revision, settings });
    const saved = next?.scenes.find((entry) => entry.id === id);
    if (!saved) return;
    setMode("timeline");
  }

  async function undoTimeline() {
    const target = view?.undo;
    if (!target || busy || confirmingRemoval.current) return;
    const before = project.scenes.find(entry => entry.id === target.sceneId);
    if (target.removesScene && before && (draftFor(before) || writing.drafts.has(before.id))) {
      setNotice({ text: "구간을 되돌리기 전에 대본과 기타 특이 사항의 저장을 확인해 주세요." });
      return;
    }
    const next = await edit({ type: "undo", token: target.token });
    if (!next) return;
    const restored = next.scenes.find(entry => entry.id === target.sceneId);
    if (restored) chooseScene(restored.id, scene?.id !== restored.id);
    else if (before) forgetDraft(before.id);
  }

  useTimelineUndoKey(undoTimeline);

  async function removeScene(target: Scene) {
    if (busy || confirmingRemoval.current) return;
    confirmingRemoval.current = true;
    try {
      const index = project.scenes.findIndex((entry) => entry.id === target.id);
      if (!(await window.confirm(`‘${sceneLabel(target, index)}’ 구간과 타임라인 배치를 삭제할까요?`))) return;
      const next = await edit({ type: "removeScene", id: target.id, expected: target.revision });
      if (next) {
        forgetDraft(target.id);
        const neighbor = next.scenes[Math.min(index, next.scenes.length - 1)];
        setSceneId((current) => (current ?? project.scenes[0]?.id) === target.id ? neighbor?.id ?? null : current);
      }
    } catch {
      setNotice({ text: "구간 삭제 확인창을 열 수 없습니다.", error: true });
    } finally {
      confirmingRemoval.current = false;
    }
  }

  return (
    <main className="studio" onDragOver={(event) => {
      if (!event.dataTransfer.types.includes("Files")) return;
      event.preventDefault();
      event.stopPropagation();
      event.dataTransfer.dropEffect = busy ? "none" : "copy";
    }} onDrop={(event) => {
      if (!event.dataTransfer.types.includes("Files")) return;
      event.preventDefault();
      event.stopPropagation();
      if (busy) setNotice({ text: "현재 작업이 끝난 뒤 파일을 다시 놓아 주세요." });
      else if (shared.scope === "shared") void shared.importFiles(captureExternalDrop(event.dataTransfer));
      else void importToBin(captureExternalDrop(event.dataTransfer));
    }}>
      <header className="studio-header">
        <button className="brand" aria-label="컷룸 프로젝트 홈" title="프로젝트 홈으로 돌아가기" disabled={leaving || (!!task && !scriptSaving) || captureBusy || !!shared.activity} onClick={() => void goHome()}><Brand /></button>
        <div className="project-heading">
          <span>프로젝트</span>
          <form onSubmit={(event) => { event.preventDefault(); event.currentTarget.querySelector("input")?.blur(); }}>
            <input key={project.title} aria-label="프로젝트 이름" defaultValue={project.title} disabled={busy} onBlur={(event) => {
              const title = event.currentTarget.value.trim();
              if (title && title !== project.title) {
                const field = event.currentTarget;
                void edit({ type: "rename", title }).then((next) => { if (!next) field.value = project.title; });
              } else {
                event.currentTarget.value = project.title;
              }
            }} />
          </form>
        </div>
        <div className="studio-actions">
          {groupError && <button className="button compact" title={groupError} onClick={() => void refreshGroup()}>공유 그룹 다시 불러오기</button>}
          <SharedGuidelines group={group} expectedProjectGroup />
          <SharedSkills group={group} expectedProjectGroup />
          <span className={"local-state" + (activity ? " working" : "")} role="status" aria-live="polite" aria-atomic="true">
            <i aria-hidden="true" />{activity || (view ? "이 기기에 저장" : "프로젝트 열기")}
          </span>
          <button className="button compact" disabled={busy || !view?.undo} aria-keyshortcuts="Control+Z"
            title="마지막 타임라인 편집 되돌리기 (Ctrl+Z)" onClick={() => void undoTimeline()}>되돌리기</button>
          <button className="button export-button primary" disabled={busy || !project.scenes.length || !view?.exportAvailable}
            title={view?.exportAvailable ? "영상·자막·음성이 합쳐진 MP4 저장" : "FFmpeg를 설치하고 앱을 다시 열어 주세요."}
            onClick={() => void exportMp4()}>MP4 내보내기 <span aria-hidden="true">↗</span></button>
        </div>
      </header>
      {notice && <div className={`studio-notice ${notice.error ? "error" : ""}`} role="status">
        <span>{notice.text}</span>
        {!view && <button className="button compact" onClick={() => void load()}>다시 열기</button>}
        <button className="text-button" aria-label="알림 닫기" onClick={() => setNotice(null)}>×</button>
      </div>}
      <EditorLayout>
        <Stage sharedLibrary={shared} onPlaceShared={async (target, asset, atMs, track, audioTarget) => {
          if (!asset.sharedSourceId || !group) return false;
          const result = await edit({ type:"placeSharedSource", groupId:group.id, sharedSourceId:asset.sharedSourceId, sceneId:target.id,
            expected:target.revision, atMs:Math.round(atMs), track, audioTarget, clipId:crypto.randomUUID() });
          if (result) setMode("timeline");
          return !!result;
        }} initialSeek={initialSeek} folderControls={{ folders, active: activeFolder, open: setFolderView, edit: async action => !!await edit(action),
          importFiles: (files, id) => void importToBin(files, id) }} recordingTrack={recordingTrack} project={project} mediaDir={view?.mediaDir ?? ""} scene={scene} selectionVersion={selectionVersion} source={source} mode={source ? mode : "timeline"} onMode={setMode}
          editPoints={view?.editPoints ?? []} onEditPoint={action => { void edit(action); }}
          onBgmChange={clips => { void edit({type:"setBgm", expected:project.bgm ?? [], clips}); }}
          captureActive={captureBusy} captureControls={<CaptureControls onActivity={setCaptureBusy} onPreview={setRecordingTrack} busy={busy} ffmpegAvailable={!!view?.exportAvailable}
            saveError={notice?.error ? notice.text : undefined} onSave={(id, ranges) => saveRecording(id, ranges, activeFolder)}
            onCapture={() => void captureRegion(activeFolder).then(id => { if (id) chooseSource(id); })} />}
          onChooseScene={(id) => { chooseScene(id, false); setTimelineJump({ sceneId: id }); }} onChooseSource={chooseSource} busy={busy}
          onChangePlacement={changePlacement}
          onRemoveScene={removeScene} onMoveScene={moveScene}
          sceneRename={rename}
          onSaveClip={(id, revision, clipId) => void saveClip(id, revision, clipId, activeFolder).then((saved) => { if (saved) chooseSource(saved); })}
          onSceneTool={async (target, tool) => {
            const next = await edit({ type: "sceneTool", sceneId: target.id, expected: target.revision, tool });
            return next?.scenes.find(s=>s.id===target.id)?.revision ?? null;
          }}
          onVisualChange={storePlacement}
          onClipEdit={async (target, operation) => {
            const request = operation.type === "cutClipRange" && operation.disposition === "library"
              ? { ...operation, folderId: activeFolder } : operation;
            const next = await edit({ ...request, sceneId: target.id, expected: target.revision });
            if (!next) return false;
            setMode("timeline");
            if (operation.type === "cutClipRange" || operation.type === "deleteTrackRange") {
              setNotice({ text: operation.type === "cutClipRange" && operation.disposition === "library"
                ? "선택 범위를 잘라내고 소스 보관함에 저장했습니다." : "선택 범위를 타임라인에서 삭제했습니다." });
            }
            return true;
          }}
          onRenameSource={async (id, name) => !!await edit({ type: "renameSource", id, name })}
          onRelinkSource={relinkSource}
          onRemoveSources={async (ids) => {
            if (!await edit({ type: "removeSources", ids })) return false;
            setSourceSelection(current => current && !current.groupId && ids.includes(current.id) ? null : current);
            return true;
          }}
          onImport={() => void importToBin()}
          onLink={() => {
            if (scene && source) void changePlacement(scene.id, mediaTrack(source), source.id);
          }} />
        <ScriptPanel script={script} scenes={project.scenes} scene={scene} writing={writing} scriptBusy={busy && (!scriptSaving || leaving)}
          draftNotes={note?.notes ?? scene?.notes ?? ""} dirty={!!note} busy={busy}
          timelineJump={timelineJump} onChoose={chooseScene} rename={rename}
          onCreate={() => void edit({ type: "addScene" }).then(showAddedScene)}
          onReadText={readScriptFile}
          onAddSelection={async (text) => showAddedScene(await edit({ type: "addScene", text }), false)}
          onEdit={updateDraft}
          onSave={() => { if (scene && note) void saveScene(scene, { ...sceneSettings(scene), notes: note.notes }); }}
          onMove={moveScene}
          onRemove={removeScene} />
      </EditorLayout>
    </main>
  );
}
