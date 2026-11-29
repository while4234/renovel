import { useEffect, useRef, useState } from "react";
import { isAndroidRuntime } from "../native";

export function VideoPlayer({ src, onClose, onError }: {
  src: string;
  onClose: () => void;
  onError: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const player = useRef<HTMLDivElement>(null);
  const [nativeFullscreen, setNativeFullscreen] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const fullscreen = nativeFullscreen || expanded;

  useEffect(() => {
    const update = () => setNativeFullscreen(document.fullscreenElement === player.current);
    document.addEventListener("fullscreenchange", update);
    return () => document.removeEventListener("fullscreenchange", update);
  }, []);

  const exitFullscreen = async () => {
    if (document.fullscreenElement === player.current) {
      await document.exitFullscreen();
    } else if (expanded) {
      const surface = dialog.current;
      if (surface?.close) {
        surface.close();
        surface.setAttribute("open", "");
      }
      setExpanded(false);
    }
  };

  const toggleFullscreen = async () => {
    if (fullscreen) {
      await exitFullscreen();
      return;
    }
    const target = player.current;
    // The Web workbench installs a Tauri compatibility shim. Only Android's
    // native WebView needs to bypass its unsupported custom fullscreen view.
    const web = (window as Window & { __RENOVEL_WEB_IMPORT__?: boolean }).__RENOVEL_WEB_IMPORT__;
    if ((!isAndroidRuntime() || web) && target?.requestFullscreen && document.fullscreenEnabled) {
      try {
        await target.requestFullscreen();
        return;
      } catch { /* A host can deny fullscreen. Open the same player in the app viewport. */ }
    }
    const surface = dialog.current;
    if (!surface) return;
    if (surface.showModal) {
      surface.close();
      try { surface.showModal(); } catch { surface.setAttribute("open", ""); }
    }
    setExpanded(true);
  };

  const leave = () => { void exitFullscreen().catch(() => {}); };
  return <dialog ref={dialog} className="ri-video-player-dialog" aria-label="视频播放器" open data-expanded={expanded || undefined}
    onCancel={event => { event.preventDefault(); leave(); }}>
    <div ref={player} className="ri-video-player" onKeyDown={event => {
      if (event.key !== "Escape" || !fullscreen) return;
      event.preventDefault();
      event.stopPropagation();
      leave();
    }}>
      <div className="ri-actions ri-video-player-actions">
        <button type="button" onClick={() => { void toggleFullscreen().catch(() => {}); }}>{fullscreen ? "退出全屏" : "全屏播放"}</button>
        <button type="button" onClick={onClose}>关闭播放</button>
      </div>
      <video src={src} controls controlsList="nofullscreen" playsInline preload="metadata" onError={onError} />
    </div>
  </dialog>;
}
