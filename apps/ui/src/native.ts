import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

type NativeWindow = Window & { __TAURI_INTERNALS__?: unknown };

export function isNativeRuntime(): boolean {
  return typeof window !== "undefined" && Boolean((window as NativeWindow).__TAURI_INTERNALS__);
}

let apiBasePromise: Promise<string> | null = null;

async function nativeApiBase(): Promise<string> {
  if (!isNativeRuntime()) return "";
  if (!apiBasePromise) {
    apiBasePromise = invoke<string>("native_api_base").catch(() => "");
  }
  return apiBasePromise;
}

export async function appFetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  const base = await nativeApiBase();
  if (!base || typeof input !== "string" || /^https?:\/\//u.test(input)) {
    return fetch(input, init);
  }
  return fetch(`${base}${input}`, init);
}

export function nativeInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isNativeRuntime()) {
    return Promise.reject(new Error("native command is only available in the desktop app"));
  }
  return invoke<T>(command, args);
}

export function listenNativeClose(
  handler: (notice: { activeTasks: boolean; message: string }) => void,
): Promise<UnlistenFn> {
  if (!isNativeRuntime()) return Promise.resolve(() => undefined);
  return listen("native-close-requested", (event) => {
    handler(event.payload as { activeTasks: boolean; message: string });
  });
}
