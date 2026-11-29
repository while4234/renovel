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

export async function nativeApiBase(): Promise<string> {
  if (!isNativeRuntime()) return "";
  if (!apiBasePromise) {
    const request = (async () => {
      let lastError: unknown;
      // Android can deliver the first WebView effect while Tauri is still
      // registering NativeAppState in setup. Retry only that transient state
      // error so the first sync-page load does not poison the session.
      for (let attempt = 0; attempt < 40; attempt += 1) {
        try {
          // A command sent while the Android plugin is still attaching can
          // remain pending instead of rejecting. Bound that wait so one
          // early WebView request cannot permanently poison apiBasePromise.
          const base = await Promise.race([
            invoke<string>("native_api_base"),
            new Promise<never>((_, reject) => {
              setTimeout(() => reject(new Error("native api base timed out")), 1_000);
            }),
          ]);
          if (!base) throw new Error("本地运行时地址不可用");
          return base;
        } catch (error) {
          lastError = error;
          const message = error instanceof Error ? error.message : String(error);
          if (!/state not managed|must call .*manage\(\)|timed out|timeout/iu.test(message) || attempt === 39) throw error;
          await new Promise((resolve) => setTimeout(resolve, 250));
        }
      }
      throw lastError instanceof Error ? lastError : new Error(String(lastError));
    })();
    // NativeAppState is registered during Tauri setup.  A request made by
    // the first React effect can race that registration; do not cache the
    // transient failure and poison every later API request in this session.
    apiBasePromise = request.catch((error) => {
      apiBasePromise = null;
      throw error;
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
  if (isAndroidRuntime()) {
    return new Promise<File>((resolve, reject) => {
      const input = document.createElement("input");
      input.type = "file";
      input.accept = mimeType === "*/*" ? "*/*" : mimeType;
      input.style.position = "fixed";
      input.style.left = "50%";
      input.style.top = "50%";
      input.style.width = "1px";
      input.style.height = "1px";
      input.style.opacity = "0.01";
      const cleanup = () => input.remove();
      input.oncancel = () => { cleanup(); reject(new Error("用户取消选择文件")); };
      input.onchange = () => {
        const file = input.files?.[0];
        cleanup();
        if (file) resolve(file);
        else reject(new Error("未选择文件"));
      };
      document.body.appendChild(input);
      input.click();
    });
  }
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
