import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

type NativeWindow = Window & { __TAURI_INTERNALS__?: unknown };

export type MobileDocument = {
  uri: string;
  displayName: string;
  byteLen: number;
  persisted: boolean;
};

export type MobileDocumentContent = {
  uri: string;
  displayName: string;
  contentBase64: string;
  byteLen: number;
};

export type MobileDocumentWrite = {
  uri: string;
  byteLen: number;
  sha256: string;
};

export type MobileLifecycleState = "background" | "foreground" | "low_memory";

export function isNativeRuntime(): boolean {
  return typeof window !== "undefined" && Boolean((window as NativeWindow).__TAURI_INTERNALS__);
}

export function isAndroidRuntime(): boolean {
  return isNativeRuntime() && typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);
}

let apiBasePromise: Promise<string> | null = null;

async function nativeApiBase(): Promise<string> {
  if (!isNativeRuntime()) return "";
  if (!apiBasePromise) {
    apiBasePromise = invoke<string>("native_api_base").then((base) => {
      if (!base) throw new Error("本地运行时地址不可用");
      return base;
    });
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
    return Promise.reject(new Error("native command is only available in the native app"));
  }
  // Commands registered by a Tauri v2 plugin are addressed through the
  // plugin namespace. The desktop commands remain top-level, while the
  // Android bridge must use `plugin:renovel-mobile-bridge|...` or the
  // native runtime reports that the command does not exist.
  const nativeCommand = isAndroidRuntime() && command.startsWith("mobile_")
    ? `plugin:renovel-mobile-bridge|${command}`
    : command;
  return invoke<T>(nativeCommand, args);
}

export async function persistNativeCredential(credentialRef: string, secret: string): Promise<void> {
  if (!isNativeRuntime() || !credentialRef || !secret) return;
  const command = isAndroidRuntime() ? "mobile_set_credential" : "native_set_credential";
  await nativeInvoke<void>(command, { credentialRef, secret });
}

export async function loadNativeCredential(credentialRef: string): Promise<string | null> {
  if (!isNativeRuntime() || !credentialRef) return null;
  const command = isAndroidRuntime() ? "mobile_get_credential" : "native_get_credential";
  return nativeInvoke<string | null>(command, { credentialRef });
}

export async function removeNativeCredential(credentialRef: string): Promise<void> {
  if (!isNativeRuntime() || !credentialRef) return;
  const command = isAndroidRuntime() ? "mobile_delete_credential" : "native_delete_credential";
  await nativeInvoke<void>(command, { credentialRef });
}

function decodeBase64(value: string): Uint8Array {
  const binary = globalThis.atob(value);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) bytes[index] = binary.charCodeAt(index);
  return bytes;
}

function encodeBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunkSize = 0x8000;
  for (let offset = 0; offset < bytes.length; offset += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunkSize));
  }
  return globalThis.btoa(binary);
}

export async function mobilePickDocument(mimeType = "text/plain"): Promise<File> {
  const selected = await nativeInvoke<MobileDocument>("mobile_open_document", { mimeType });
  const content = await nativeInvoke<MobileDocumentContent>("mobile_read_document", { uri: selected.uri });
  const bytes = decodeBase64(content.contentBase64);
  return new File([bytes], selected.displayName || content.displayName || "source.txt", { type: "text/plain" });
}

export async function mobileCreateDocument(fileName: string, mimeType: string): Promise<MobileDocument> {
  return nativeInvoke<MobileDocument>("mobile_create_document", { fileName, mimeType });
}

export async function mobileWriteDocument(uri: string, bytes: Uint8Array): Promise<MobileDocumentWrite> {
  return nativeInvoke<MobileDocumentWrite>("mobile_write_document", { uri, contentBase64: encodeBase64(bytes) });
}

export function listenMobileLifecycle(
  handler: (state: MobileLifecycleState) => void,
): Promise<UnlistenFn> {
  if (!isNativeRuntime()) return Promise.resolve(() => undefined);
  return listen("mobile-lifecycle", (event) => {
    const payload = event.payload as { state?: unknown };
    if (payload.state === "background" || payload.state === "foreground" || payload.state === "low_memory") {
      handler(payload.state);
    }
  });
}

export function listenNativeClose(
  handler: (notice: { activeTasks: boolean; message: string }) => void,
): Promise<UnlistenFn> {
  if (!isNativeRuntime()) return Promise.resolve(() => undefined);
  return listen("native-close-requested", (event) => {
    handler(event.payload as { activeTasks: boolean; message: string });
  });
}
