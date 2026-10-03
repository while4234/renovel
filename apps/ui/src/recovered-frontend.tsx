import { useRef, type MouseEvent } from "react";
import { createFleshOutBridge, type FleshOutBridge } from "./fleshout-bridge";
import { isAndroidRuntime, isNativeRuntime, nativeInvoke } from "./native";

type RequestJson = <T>(url: string, init?: RequestInit) => Promise<T>;
type AuthFetch = (url: string, init?: RequestInit) => Promise<Response>;

declare global {
  interface Window {
    __RENOVEL_FLESHOUT__?: FleshOutBridge;
  }
}

/** The recovered FleshOut shell owns the complete visual/navigation layer. */
export function RecoveredFleshOut({ requestJson, authFetch }: { requestJson: RequestJson; authFetch: AuthFetch }) {
  const frameRef = useRef<HTMLIFrameElement>(null);
  const bridgeRef = useRef<FleshOutBridge | undefined>(undefined);
  if (!bridgeRef.current) {
    bridgeRef.current = createFleshOutBridge({
      requestJson,
      authFetch,
      iframe: () => frameRef.current,
    });
    window.__RENOVEL_FLESHOUT__ = bridgeRef.current;
  }
  const supportsWindowDrag = isNativeRuntime() && !isAndroidRuntime();
  const startWindowDrag = (event: MouseEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    void nativeInvoke<void>("native_window_start_dragging").catch(() => undefined);
  };
  return (
    <div className="recovered-fleshout-host">
      <iframe ref={frameRef} title="FleshOut 小说工作台" src="/fleshout/index.html?v=20261003a" className="recovered-fleshout-frame" allow="clipboard-read; clipboard-write" />
      {supportsWindowDrag ? <div className="native-window-drag-region" data-tauri-drag-region aria-hidden="true" onMouseDown={startWindowDrag} /> : null}
    </div>
  );
}
