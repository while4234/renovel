import { useEffect, useRef, type MouseEvent } from "react";
import { createWorkbenchBridge, type WorkbenchBridge } from "./workbench-bridge";
import { isAndroidRuntime, isNativeRuntime, nativeInvoke } from "./native";
import { workbenchEntry } from "./workbench-entry";
import { listen } from "@tauri-apps/api/event";
import { installWebTaskStatus } from "./web-task-status";

type RequestJson = <T>(url: string, init?: RequestInit) => Promise<T>;
type AuthFetch = (url: string, init?: RequestInit) => Promise<Response>;

declare global {
  interface Window {
    __RENOVEL_WORKBENCH__?: WorkbenchBridge;
  }
}

/** The novel workbench owns the complete visual/navigation layer. */
export function NovelWorkbench({ requestJson, authFetch }: { requestJson: RequestJson; authFetch: AuthFetch }) {
  const frameRef = useRef<HTMLIFrameElement>(null);
  const entryRef = useRef(workbenchEntry(window.location.hash, !isNativeRuntime()));
  const bridgeRef = useRef<WorkbenchBridge | undefined>(undefined);
  useEffect(() => {
    if (isNativeRuntime()) return;
    const frame = frameRef.current;
    if (!frame) return;
    let stop: (() => void) | undefined;
    const load = () => {
      stop?.();
      stop = installWebTaskStatus(frame, requestJson, activity => {
        bridgeRef.current?.observeWebActivity(activity?.projectId ?? "", activity?.tasks);
        if (activity) bridgeRef.current?.ensureWebExecution(activity.projectId, activity.runStatus, activity.processingMode ?? "", activity.tasks);
      });
    };
    frame.addEventListener("load", load);
    if (frame.contentDocument?.readyState === "complete") load();
    return () => { frame.removeEventListener("load", load); stop?.(); };
  }, [requestJson]);
  useEffect(() => {
    if (!isNativeRuntime()) return;
    let disposed = false;
    let unsubscribe: (() => void) | undefined;
    void listen("app-update-state", event => {
      frameRef.current?.contentWindow?.postMessage({ type: "renovel-app-update", status: event.payload }, window.location.origin);
    }).then(stop => { if (disposed) stop(); else unsubscribe = stop; });
    const timer = window.setTimeout(() => {
      void bridgeRef.current?.invoke("app_update_check", { background: true });
    }, 10_000);
    return () => { disposed = true; unsubscribe?.(); window.clearTimeout(timer); };
  }, []);
  useEffect(() => {
    if ((isNativeRuntime() && !isAndroidRuntime()) || !window.visualViewport) return;
    const viewport = window.visualViewport;
    const frame = frameRef.current;
    if (!frame) return;
    const host = frame.parentElement;
    const root = document.getElementById("root");
    // Some Android browsers keep an iframe's 100dvh at the layout viewport
    // while the browser toolbar occupies the visual viewport's lower edge.
    // Follow the visible viewport for Web as well as Android IME resizes so
    // the final controls remain inside the tappable area.
    const resize = () => {
      const height = viewport.scale === 1
        ? Math.min(window.innerHeight, viewport.height)
        : window.innerHeight;
      frame.style.height = `${height}px`;
      frame.style.minHeight = "0";
      host?.style.setProperty("height", `${height}px`);
      host?.style.setProperty("min-height", "0");
      root?.style.setProperty("height", `${height}px`);
      root?.style.setProperty("min-height", "0");
    };
    resize();
    viewport.addEventListener("resize", resize);
    window.addEventListener("resize", resize);
    return () => {
      viewport.removeEventListener("resize", resize);
      window.removeEventListener("resize", resize);
      frame.style.removeProperty("height");
      frame.style.removeProperty("min-height");
      host?.style.removeProperty("height");
      host?.style.removeProperty("min-height");
      root?.style.removeProperty("height");
      root?.style.removeProperty("min-height");
    };
  }, []);
  if (!bridgeRef.current) {
    bridgeRef.current = createWorkbenchBridge({
      requestJson,
      authFetch,
      iframe: () => frameRef.current,
    });
    if (!isNativeRuntime()) {
      Object.defineProperty(bridgeRef.current, "allocationModeBridgeVersion", { value: 1 });
    }
    window.__RENOVEL_WORKBENCH__ = bridgeRef.current;
  }
  const supportsWindowDrag = isNativeRuntime() && !isAndroidRuntime();
  const startWindowDrag = (event: MouseEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    void nativeInvoke<void>("native_window_start_dragging").catch(() => undefined);
  };
  return (
    <div className="novel-workbench-host">
      <iframe ref={frameRef} title="RENovel 小说工作台" src={entryRef.current} className="novel-workbench-frame" allow="clipboard-read; clipboard-write; fullscreen" allowFullScreen />
      {supportsWindowDrag ? <div className="native-window-drag-region" data-tauri-drag-region aria-hidden="true" onMouseDown={startWindowDrag} /> : null}
    </div>
  );
}
