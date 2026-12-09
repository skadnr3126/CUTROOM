import { useLayoutEffect, useRef } from "react";
import { emit } from "@tauri-apps/api/event";
import { mediaVersion, type Asset } from "./project";
import { invoke, openSession } from "./projectSession";
import { useCutroomEvent } from "./useCutroomEvent";

type Position = { sceneId: string; revision: number; atMs: number };
export type CaptureRequest = {
  nonce: string; session: string; target: Position | null;
  stamps: [string, NonNullable<Asset["disk"]>][];
};
type Monitor = {
  position: Position | null;
  playing: boolean;
  assets: Map<string, Asset>;
  move: (sceneId: string, atMs: number) => void;
  pause: () => void;
};

function ready(frame: HTMLElement) {
  const error = frame.querySelector(".preview-error");
  if (error) throw new Error(error.textContent || "미리보기 오류");
  if (frame.querySelector("[data-preview-pending], video[data-slot=held]")) return false;
  return Array.from(frame.querySelectorAll<HTMLVideoElement>("video[data-slot=current]"))
    .every(video => !video.seeking && video.paused && video.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA);
}

function viewport(frame: HTMLElement) {
  const { left, top, right, bottom } = frame.getBoundingClientRect();
  if (left < 0 || top < 0 || right > innerWidth || bottom > innerHeight || !frame.clientWidth) {
    throw new Error("편집본 미리보기 전체가 보이도록 창 크기를 조절해 주세요.");
  }
  const x = Math.ceil(left), y = Math.ceil(top);
  return { x, y, width: Math.floor(right) - x, height: Math.floor(bottom) - y };
}

export function usePreviewCapture(monitor: Monitor) {
  const frame = useRef<HTMLDivElement>(null);
  const latest = useRef(monitor);
  const capturing = useRef(false);
  useLayoutEffect(() => { latest.current = monitor; });

  async function capture(request?: CaptureRequest) {
    if (capturing.current) throw new Error("다른 미리보기 캡처가 진행 중입니다.");
    const target = request?.target ?? latest.current.position;
    if (!target) throw new Error("편집본 미리보기에서 구간을 선택해 주세요.");
    capturing.current = true;
    try {
      if (request?.target) latest.current.move(target.sceneId, target.atMs);
      else latest.current.pause();
      const deadline = performance.now() + 7500;
      // A seek commits before the decoder, overlays and ASS sheet finish loading.
      let stable: HTMLElement | null = null;
      while (performance.now() < deadline) {
        await new Promise(resolve => setTimeout(resolve, 35));
        if (!frame.current && !request?.target) throw new Error("편집본이 닫혔습니다.");
        const { position, assets, playing } = latest.current;
        const element = frame.current;
        if (document.hidden) throw new Error("컷룸 창을 복원한 뒤 다시 시도해 주세요.");
        if (!element || playing || position?.sceneId !== target.sceneId ||
            position.atMs !== target.atMs || position.revision !== target.revision ||
            !ready(element) || request?.stamps.some(([id, disk]) => {
              const asset = assets.get(id);
              return !asset || mediaVersion(asset) !== mediaVersion({ disk });
            })) {
          stable = null;
          continue;
        }
        if (stable !== element) {
          stable = element;
          continue;
        }
        const rect = viewport(element);
        const png = await invoke<string>("capture_preview_frame", { rect });
        const current = latest.current;
        if (frame.current !== element || current.playing || current.assets !== assets ||
            current.position?.sceneId !== target.sceneId || current.position.atMs !== target.atMs ||
            current.position.revision !== target.revision || !ready(element) ||
            JSON.stringify(viewport(element)) !== JSON.stringify(rect)) {
          throw new Error("캡처 중 미리보기가 바뀌었습니다. 다시 시도해 주세요.");
        }
        return { ...target, png };
      }
      throw new Error("요청한 구간과 미디어가 준비되지 않았습니다. 재생 위치와 소스를 확인해 주세요.");
    } finally {
      capturing.current = false;
    }
  }

  async function reply(request: CaptureRequest) {
    const { session } = await openSession();
    const event = "cutroom-preview-" + request.nonce;
    try {
      if (request.session !== session) throw new Error("열린 프로젝트가 바뀌었습니다.");
      const result = await capture(request);
      await emit(event, { session, ...result });
    } catch (error) {
      await emit(event, { session, error: String(error) });
    }
  }
  useCutroomEvent<CaptureRequest>("cutroom-preview-request", reply);

  async function save() {
    try {
      const { atMs, png } = await capture();
      const link = document.createElement("a");
      link.download = "컷룸 미리보기 " + atMs + "ms.png";
      link.href = "data:image/png;base64," + png;
      link.click();
    } catch (error) {
      window.alert(String(error));
    }
  }
  return { frame, save, reply };
}
