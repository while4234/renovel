import { useRef, type MouseEvent } from "react";
import { createWorkbenchBridge, type WorkbenchBridge } from "./workbench-bridge";
import { isAndroidRuntime, isNativeRuntime, nativeInvoke } from "./native";
import { workbenchEntry } from "./workbench-entry";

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
  const entryRef = useRef(workbenchEntry(window.location.hash));
  const bridgeRef = useRef<WorkbenchBridge | undefined>(undefined);
  if (!bridgeRef.current) {
    bridgeRef.current = createWorkbenchBridge({
      requestJson,
      authFetch,
      iframe: () => frameRef.current,
    });
    window.__RENOVEL_WORKBENCH__ = bridgeRef.current;
  }
  const supportsWindowDrag = isNativeRuntime() && !isAndroidRuntime();
  const startWindowDrag = (event: MouseEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    void nativeInvoke<void>("native_window_start_dragging").catch(() => undefined);
  };
  return (
    <div className="novel-workbench-host">
      <iframe ref={frameRef} title="RENovel 小说工作台" src={entryRef.current} className="novel-workbench-frame" allow="clipboard-read; clipboard-write" />
      {supportsWindowDrag ? <div className="native-window-drag-region" data-tauri-drag-region aria-hidden="true" onMouseDown={startWindowDrag} /> : null}
    </div>
  );
}
