import { useRef } from "react";
import { createFleshOutBridge, type FleshOutBridge } from "./fleshout-bridge";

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
  return (
    <iframe ref={frameRef} title="FleshOut 小说工作台" src="/fleshout/index.html?v=20261002k" className="recovered-fleshout-frame" allow="clipboard-read; clipboard-write" />
  );
}
