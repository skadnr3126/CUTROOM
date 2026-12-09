import { useEffect, useRef, useState } from "react";
import { invoke } from "./projectSession";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { register, unregister } from "@tauri-apps/plugin-global-shortcut";
import { captureError, startScreenRecording } from "./screenRecording";
import { useRecordingRegionPicker } from "./RecordingRegionPicker";
import { recordingFormat, type RecordingAudioMode } from "./recordingFormat";
import { RecordingTrimDialog } from "./RecordingTrimDialog";
import type { RecordingRange } from "./project";
import { useCutroomEvent } from "./useCutroomEvent";

type Props = {
  onActivity: (active:boolean) => void;
  busy: boolean;
  ffmpegAvailable: boolean;
  onCapture: () => void;
  onPreview: (track: MediaStreamTrack | null) => void;
  onSave: (id: string, ranges: RecordingRange[]) => Promise<boolean>;
  saveError?: string;
};
type Phase = "idle" | "choosing" | "recording" | "preparing" | "review" | "saving" | "failed";
type Preview = { id: string; path: string; durationMs: number };
type SaveProgress = { id: string; current: number; total: number };
const shortcut = "Ctrl+Shift+F9";

export function CaptureControls({ onActivity, busy, ffmpegAvailable, onCapture, onPreview, onSave, saveError }: Props) {
  const [options, setOptions] = useState(false);
  const [regionMode, setRegionMode] = useState(false);
  const region = useRecordingRegionPicker();
  const [systemAudio, setSystemAudio] = useState(true);
  const [microphone, setMicrophone] = useState(false);
  const [audioMode, setAudioMode] = useState<RecordingAudioMode>(() => recordingFormat("pcm") ? "pcm" : "compressed");
  const [phase, setPhase] = useState<Phase>("idle");
  useEffect(() => { onActivity(phase !== "idle"); }, [phase, onActivity]);
  const [hint, setHint] = useState("");
  const [preview, setPreview] = useState<Preview | null>(null);
  const [reviewError, setReviewError] = useState("");
  const [progress, setProgress] = useState<SaveProgress>();
  const processing = useRef(false);
  const [seconds, setSeconds] = useState(0);
  const [hotkey, setHotkey] = useState(false);
  const stopCapture = useRef<(() => void) | null>(null);
  const unsaved = useRef<string | null>(null);
  const started = useRef(0);
  const session = useRef<AbortController | null>(null);

  function clearPending() {
    unsaved.current = null;
    setProgress(undefined);
    setPreview(null);
    setReviewError("");
    setHint("");
    setPhase("idle");
  }

  useCutroomEvent<SaveProgress>("cutroom-recording-progress", value => {
    if (unsaved.current !== value.id) return;
    setReviewError("");
    setProgress(value);
  });

  useCutroomEvent<{ id: string; error: string }>("cutroom-recording-save-failed", value => {
    if (unsaved.current !== value.id) return;
    setProgress(undefined);
    setReviewError(value.error);
  });

  useCutroomEvent<string>("cutroom-recording-saved", id => {
    if (unsaved.current === id) {
      clearPending();
      setHint(progress ? `녹화 영상 ${progress.total}개를 소스 보관함에 저장했습니다.` : "녹화본을 소스 보관함에 저장했습니다.");
    }
  });

  useEffect(() => {
    let active = true;
    void invoke<Preview | null>("pending_recording").then(value => {
      if (!active || !value || unsaved.current || session.current) return;
      unsaved.current = value.id;
      setPreview(value);
      setPhase("review");
    }).catch(error => { if (active) setHint(captureError(error)); });
    return () => { active = false; };
  }, []);

  useEffect(() => {
    const release = () => session.current?.abort();
    window.addEventListener("pagehide", release);
    return () => { window.removeEventListener("pagehide", release); release(); };
  }, []);

  function stop() {
    if (!stopCapture.current) return;
    onPreview(null);
    stopCapture.current();
    stopCapture.current = null;
    setPhase("preparing");
    setHint("");
  }

  useEffect(() => {
    if (phase !== "recording") return;
    const timer = window.setInterval(() => setSeconds(Math.floor((Date.now() - started.current) / 1000)), 250);
    let active = true;
    const registered = register(shortcut, event => { if (active && event.state === "Pressed") stop(); })
      .then(() => { if (active) setHotkey(true); return true; }).catch(() => false);
    return () => {
      active = false;
      clearInterval(timer);
      void registered.then(ok => { if (ok) return unregister(shortcut); }).catch(() => {});
    };
  }, [phase]);

  useEffect(() => {
    if (phase === "idle") return;
    const listener = getCurrentWindow().onCloseRequested(event => {
      event.preventDefault();
      if (stopCapture.current) stop();
      else if (phase === "choosing") session.current?.abort();
      else if (phase === "review" || phase === "failed") setHint("녹화본을 저장하거나 버린 뒤 창을 닫아 주세요.");
    });
    return () => { void listener.then(remove => remove()).catch(() => {}); };
  }, [phase]);

  async function prepare(id: string) {
    if (processing.current) return;
    processing.current = true;
    unsaved.current = id;
    setPhase("preparing");
    setReviewError("");
    try {
      const value = await invoke<Preview>("prepare_recording", { id });
      if (unsaved.current !== id) return;
      setPreview(value);
      setPhase("review");
    } catch (error) {
      setReviewError(captureError(error));
      setPhase("failed");
    } finally { processing.current = false; }
  }

  async function save(ranges: RecordingRange[]) {
    if (!preview || processing.current || progress) return;
    processing.current = true;
    setPhase("saving");
    setReviewError("");
    try {
      const saved = await onSave(preview.id, ranges);
      if (unsaved.current !== preview.id) return;
      if (saved) clearPending();
      else {
        setPhase("review");
        setReviewError("저장에 실패했습니다. 구간을 확인한 뒤 다시 시도해 주세요.");
      }
    } catch (error) {
      if (unsaved.current === preview.id) {
        setPhase("review");
        setReviewError(captureError(error));
      }
    } finally { processing.current = false; }
  }

  async function discard() {
    const id = unsaved.current;
    if (!id || processing.current || progress) return;
    processing.current = true;
    try {
      if (!(await window.confirm("저장하지 않은 녹화본을 버릴까요?")) || unsaved.current !== id) return;
      await invoke("discard_recording", { id });
      clearPending();
    } catch (error) { setReviewError(captureError(error)); }
    finally { processing.current = false; }
  }

  async function start() {
    setOptions(false);
    setHint("");
    setHotkey(false);
    setPhase("choosing");
    const controller = new AbortController();
    session.current = controller;
    try {
      const capture = await startScreenRecording({ systemAudio, microphone, audioMode,
        selectRegion: regionMode ? region.choose : undefined }, controller.signal, result => {
        onPreview(null);
        session.current = null;
        stopCapture.current = null;
        if ("id" in result) {
          setHint(result.notice ?? "");
          void prepare(result.id);
        }
        else { setHint(result.error); setPhase("idle"); }
      });
      onPreview(capture.previewTrack);
      stopCapture.current = capture.stop;
      started.current = Date.now();
      setSeconds(0);
      setPhase("recording");
    } catch (error) { session.current = null; setHint(captureError(error)); setPhase("idle"); setOptions(true); }
  }

  return <div className="capture-controls">
    <div className="capture-actions">
      <button className="button compact" disabled={busy} onClick={onCapture}>영역 캡처</button>
      {phase === "idle" && <button className="button compact" disabled={busy || !ffmpegAvailable}
        title={ffmpegAvailable ? "화면 녹화 설정" : "녹화하려면 FFmpeg가 필요합니다."}
        aria-expanded={options} onClick={() => setOptions(!options)}>화면 녹화</button>}
      {phase === "recording" && <button className="button compact recording-stop" onClick={stop}
        title={hotkey ? `녹화 중지 (${shortcut})` : "녹화 중지"}>
        ■ 중지 {Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, "0")}
      </button>}
      {phase === "recording" && hotkey && <small>{shortcut}</small>}
      {phase === "choosing" && <small role="status">녹화 대상 선택 중…</small>}
      {phase === "preparing" && <small role="status">녹화본 미리보기 준비 중…</small>}
      {phase === "saving" && <small role="status">MP4 저장 중…</small>}
      {phase === "failed" && <>
        <small role="alert">{reviewError}</small>
        <button className="button compact" disabled={busy} onClick={() => { if (unsaved.current) void prepare(unsaved.current); }}>미리보기 다시 시도</button>
        <button className="button compact" onClick={() => void discard()}>녹화본 버리기</button>
      </>}
    </div>
    {options && phase === "idle" && <div className="capture-actions">
      <label>녹화 범위 <select aria-label="녹화 범위" value={regionMode ? "region" : "full"}
        onChange={e => setRegionMode(e.target.value === "region")}>
        <option value="full">전체 화면 또는 창</option><option value="region">영역 지정</option>
      </select></label>
      <label><input type="checkbox" checked={systemAudio} onChange={e => setSystemAudio(e.target.checked)} />컴퓨터 소리</label>
      <label><input type="checkbox" checked={microphone} onChange={e => setMicrophone(e.target.checked)} />마이크</label>
      {(systemAudio || microphone) && <label>오디오 방식 <select value={audioMode}
        onChange={e => setAudioMode(e.target.value === "pcm" ? "pcm" : "compressed")}>
        <option value="pcm" disabled={!recordingFormat("pcm")}>원음 캡처 (PCM)</option>
        <option value="compressed" disabled={!recordingFormat("compressed")}>압축 캡처</option>
      </select></label>}
      <button className="button compact primary" disabled={busy} onClick={() => void start()}>녹화 시작</button>
    </div>}
    {hint && !preview && <small role="status">{hint}</small>}
    {preview && <RecordingTrimDialog key={preview.id} path={preview.path} durationMs={preview.durationMs}
      saving={phase === "saving" || !!progress} progress={progress} notice={hint} error={reviewError ? saveError || reviewError : ""}
      onSave={save} onDiscard={discard} />}
    {region.picker}
  </div>;
}
