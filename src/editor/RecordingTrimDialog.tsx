import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { timelineTime, type RecordingRange } from "./project";
import { TimeGrip } from "./TimeGrip";
import type { TrimEdge } from "./videoTrim";
import "./RecordingTrimDialog.css";

type Props = {
  path: string;
  durationMs: number;
  notice?: string;
  error?: string;
  saving: boolean;
  progress?: { current: number; total: number };
  onSave: (ranges: RecordingRange[]) => void;
  onDiscard: () => void;
};

function time(ms: number) {
  return timelineTime(ms) + "." + String(ms % 1000).padStart(3, "0");
}

// An untouched new selection displays the whole source for scrubbing, but
// never enters the save request until its range has been chosen.
function checkedRanges(parts: (RecordingRange | null)[]) {
  const ranges: RecordingRange[] = [];
  const seen = new Map<string, number>();
  for (const [index, part] of parts.entries()) {
    if (!part) return { message: `구간 ${index + 1}의 범위를 지정하거나 목록에서 빼세요.` };
    const key = part.startMs + "/" + part.endMs;
    const previous = seen.get(key);
    if (previous !== undefined) {
      return { message: `구간 ${previous + 1}과 구간 ${index + 1}의 시작과 끝이 같습니다. 범위를 바꾸거나 하나를 빼세요.` };
    }
    seen.set(key, index);
    ranges.push(part);
  }
  return { ranges };
}

// Pending recordings have no project asset ID. Sample the seekable preview with
// one decoder, independent of the player the user is scrubbing.
function RecordingFrames({ url }: { url: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const surface = canvas.current!;
    const context = surface.getContext("2d");
    if (!context) return;
    const count = Math.max(1, Math.ceil(surface.clientWidth / 88));
    surface.width = count * 144;
    surface.height = 81;
    const source = document.createElement("video");
    source.muted = true;
    source.preload = "metadata";
    let index = 0;
    function release() {
      source.onloadedmetadata = source.onseeked = source.onerror = null;
      source.removeAttribute("src");
      source.load();
    }
    function next() {
      if (index === count || !Number.isFinite(source.duration) || !source.duration) {
        release();
        return;
      }
      source.currentTime = source.duration * (index + 0.5) / count;
    }
    source.onloadedmetadata = next;
    source.onerror = release;
    source.onseeked = () => {
      const width = Math.min(source.videoWidth, source.videoHeight * 16 / 9);
      const height = width * 9 / 16;
      if (!width) { release(); return; }
      context.drawImage(source, (source.videoWidth - width) / 2, (source.videoHeight - height) / 2,
        width, height, index * 144, 0, 144, 81);
      index++;
      next();
    };
    source.src = url;
    return release;
  }, [url]);
  return <canvas aria-hidden="true" ref={canvas} />;
}

export function RecordingTrimDialog({ path, durationMs, notice, error, saving, progress, onSave, onDiscard }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const track = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const original = { startMs: 0, endMs: durationMs };
  const [parts, setParts] = useState<(RecordingRange | null)[]>([original]);
  const [selected, setSelected] = useState(0);
  const activePart = useRef<HTMLButtonElement>(null);
  const { startMs: start, endMs: end } = parts[selected] ?? original;
  const checked = useMemo(() => checkedRanges(parts), [parts]);
  const multiple = parts.length > 1;
  const [head, setHead] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [playbackError, setPlaybackError] = useState("");
  const url = convertFileSrc(path);
  const minimum = Math.min(100, durationMs);
  const full = start === 0 && end === durationMs;
  const position = (ms: number) => ms / durationMs * 100 + "%";

  useLayoutEffect(() => {
    const modal = dialog.current!;
    modal.showModal();
    const observer = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
    observer.observe(track.current!);
    return () => { observer.disconnect(); modal.close(); };
  }, []);

  useEffect(() => {
    const player = video.current!;
    player.src = url;
    return () => { player.removeAttribute("src"); player.load(); };
  }, [url]);

  useEffect(() => {
    if (saving) video.current?.pause();
  }, [saving]);

  useLayoutEffect(() => {
    activePart.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [selected, parts.length]);

  function seek(ms: number) {
    const player = video.current!;
    player.pause();
    player.currentTime = ms / 1000;
    setHead(ms);
  }

  function followPlayback() {
    const player = video.current!;
    if (player.paused || player.seeking) return;
    const ms = Math.round(player.currentTime * 1000);
    if (ms >= end) seek(end);
    else setHead(ms);
  }

  useEffect(() => {
    if (!playing) return;
    let frame: number;
    function tick() {
      followPlayback();
      if (video.current && !video.current.paused) frame = requestAnimationFrame(tick);
    }
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [playing, end]);

  function togglePlay() {
    const player = video.current!;
    if (!player.paused) { player.pause(); return; }
    if (head < start || head >= end || player.ended) seek(start);
    setPlaybackError("");
    void player.play().catch(reason => {
      if (reason.name !== "AbortError") setPlaybackError("녹화본을 재생할 수 없습니다.");
    });
  }

  function setRange(range: RecordingRange | null) {
    setParts(current => current.map((part, index) => index === selected ? range : part));
  }

  function addPart() {
    setSelected(parts.length);
    setParts([...parts, null]);
    seek(end < durationMs ? end : 0);
  }

  function removePart(index: number) {
    const next = parts.filter((_, i) => i !== index);
    const nextIndex = index < selected ? selected - 1 : Math.min(selected, next.length - 1);
    setParts(next);
    setSelected(nextIndex);
    if (index === selected) seek(next[nextIndex]?.startMs ?? 0);
  }

  function adjust(edge: TrimEdge, ms: number) {
    const point = edge === "start" ? Math.max(0, Math.min(ms, end - minimum))
      : Math.min(durationMs, Math.max(ms, start + minimum));
    const range = { startMs: edge === "start" ? point : start, endMs: edge === "end" ? point : end };
    const coversAll = range.startMs === 0 && range.endMs === durationMs;
    setRange(multiple && coversAll ? (full ? parts[selected] : null) : range);
    seek(point);
  }

  function grip(edge: TrimEdge) {
    const initial = edge === "start" ? start : end;
    return <TimeGrip className={"recording-trim-grip " + edge}
      label={edge === "start" ? "저장할 구간 시작점" : "저장할 구간 끝점"}
      style={{ left: position(initial) }} disabled={saving || !width || durationMs <= minimum}
      scale={width / durationMs} homeDelta={-initial} endDelta={durationMs - initial}
      onSelect={() => seek(initial)} onDelta={delta => adjust(edge, initial + delta)}
      onCancel={() => adjust(edge, initial)} />;
  }

  const canStart = head <= end - minimum;
  const canEnd = head >= start + minimum;
  return createPortal(<dialog className="recording-trim" ref={dialog} aria-labelledby="recording-trim-title"
    onCancel={event => { event.preventDefault(); video.current?.pause(); }}
    onKeyDown={event => {
      event.stopPropagation();
      if (saving || event.ctrlKey || event.altKey || event.metaKey || event.repeat) return;
      if (event.code === "Space" && !(event.target instanceof HTMLButtonElement)) {
        event.preventDefault();
        togglePlay();
      }
      if (event.code === "KeyI" && canStart) adjust("start", head);
      if (event.code === "KeyO" && canEnd) adjust("end", head);
    }}>
    <header>
      <h2 id="recording-trim-title">녹화본 자르기</h2>
      <span>양끝을 드래그한 뒤 구간을 추가하면 각각 별도 영상으로 저장됩니다.</span>
      <output>{multiple ? `구간 ${selected + 1}` : "선택"} 길이 <b>{parts[selected] ? time(end - start) : "—"}</b></output>
    </header>
    <video ref={video} playsInline preload="metadata" aria-label="녹화본 미리보기"
      onClick={() => { if (!saving) togglePlay(); }}
      onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)}
      onTimeUpdate={followPlayback} onEnded={() => { setPlaying(false); setHead(end); }}
      onError={() => setPlaybackError("녹화본 미리보기를 열 수 없습니다.")} />
    <div className="recording-trim-tools">
      <button type="button" className="button" disabled={saving} onClick={togglePlay}>
        {playing ? "Ⅱ 일시정지" : "▶ 구간 재생"}
      </button>
      <span className="recording-trim-clock">{time(head)} <span>/ {time(durationMs)}</span></span>
      <button type="button" className="button" disabled={saving || !canStart} onClick={() => adjust("start", head)}
        title="현재 위치를 시작점으로 (I)">여기서 시작</button>
      <button type="button" className="button" disabled={saving || !canEnd} onClick={() => adjust("end", head)}
        title="현재 위치를 끝점으로 (O)">여기서 끝</button>
      <button type="button" className="button" disabled={saving || full}
        onClick={() => { setRange(multiple ? null : original); seek(0); }}>구간 초기화</button>
    </div>
    <div className="recording-trim-track" ref={track}>
      <RecordingFrames url={url} />
      <div className="recording-trim-mask">
        <div style={{ left: position(start), right: position(durationMs - end) }} />
      </div>
      {parts.map((part, index) => part && index !== selected && (
        <span key={index} aria-hidden="true" className="recording-trim-mark"
          style={{ left: position(part.startMs), width: position(part.endMs - part.startMs) }} />
      ))}
      <input aria-label="녹화본 재생 위치" aria-valuetext={time(head)} disabled={saving}
        type="range" min={0} max={durationMs} step={1} value={head}
        onChange={event => seek(event.currentTarget.valueAsNumber)} />
      {grip("start")}
      {grip("end")}
    </div>
    <div className="recording-trim-bounds">
      <span>시작 <b>{time(start)}</b></span>
      {parts[selected] === null && <button className="text-button" type="button" disabled={saving}
        onClick={() => setRange(original)}>이 구간에 전체 영상 사용</button>}
      <span>끝 <b>{time(end)}</b></span>
    </div>
    <div className="recording-trim-parts">
      <div role="group" aria-label="저장할 구간">
        {parts.map((part, index) =>
          <div className="recording-trim-part" key={index}>
            <button type="button" disabled={saving} aria-pressed={selected === index}
              ref={selected === index ? activePart : undefined}
              onClick={() => { setSelected(index); seek(part?.startMs ?? 0); }}>
              <strong>구간 {index + 1}</strong>
              <span>{part ? `${time(part.startMs)} – ${time(part.endMs)}` : "범위 지정 중"}</span>
            </button>
            {multiple && <button type="button" disabled={saving} aria-label={`구간 ${index + 1} 빼기`}
              title="저장 목록에서 빼기" onClick={() => removePart(index)}>×</button>}
          </div>)}
      </div>
      <button type="button" className="button" disabled={saving || !checked.ranges || (!multiple && full)}
        title={!multiple && full ? "먼저 저장할 구간을 지정하세요." : "새 영상으로 저장할 구간 추가"}
        onClick={addPart}>＋ 구간 추가</button>
    </div>
    {checked.message && <p role="status">{checked.message}</p>}
    {notice && <p role="status">{notice}</p>}
    {(error || playbackError) && <p role="alert">{error || playbackError}</p>}
    <footer>
      <button type="button" className="button danger" disabled={saving}
        onClick={() => { video.current?.pause(); onDiscard(); }}>녹화본 버리기</button>
      {saving && <span role="status">MP4 저장 중{progress && ` ${progress.current}/${progress.total}`}…</span>}
      <button type="button" className="button primary" disabled={saving || !checked.ranges}
        onClick={() => { video.current?.pause(); if (checked.ranges) onSave(checked.ranges); }}>
        {multiple ? `${parts.length}개 영상으로 저장` : parts[selected] && full ? "전체 영상 저장" : "선택 구간만 저장"}
      </button>
    </footer>
  </dialog>, document.body);
}
