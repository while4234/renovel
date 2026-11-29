import { isAndroidRuntime, isNativeRuntime, mobileCreateDocument, mobileWriteDocument, nativeApiBase, nativeInvoke } from "./native";
import { WebImageCache } from "./web-image-cache";

type RequestJson = <T>(url: string, init?: RequestInit) => Promise<T>;
type AuthFetch = (url: string, init?: RequestInit) => Promise<Response>;
const MAX_IMAGE_BYTES = 20 * 1024 * 1024;

/** Restrict the iframe's generic illustration adapter to this feature's routes. */
export function illustrationApiPath(value: unknown): string {
  const path = String(value ?? "");
  if (!/^\/api\/(illustration-(?:capabilities|jobs(?:\/delete)?)(?:\?|$)|video-jobs(?:\/(?:notifications|cleanup))?(?:\?|$)|projects\/[a-f0-9-]+\/(illustrations(?:\/|\?|$)|illustration-prompt-drafts(?:\/|\?|$)|illustration-batches(?:\/|\?|$)|videos(?:\/|\?|$)))/i.test(path)
    || /[\\#]/.test(path) || /%2f|%5c|%2e|\.\./i.test(path)) throw new Error("无效的插图接口路径");
  return path;
}

function toBase64(bytes: Uint8Array): string {
  let binary = "";
  for (let offset = 0; offset < bytes.length; offset += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + 0x8000));
  }
  return btoa(binary);
}

async function pickImageFile(): Promise<File | null> {
  // WebView's native file chooser also uses Android SAF, with a reliable FileList callback.
  const file = await new Promise<File | null>((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = "image/png,image/jpeg,image/webp";
    input.style.cssText = "position:fixed;width:1px;height:1px;opacity:.01;top:50%;left:50%";
    document.body.append(input);
    input.onchange = () => { const selected = input.files?.[0] ?? null; input.remove(); resolve(selected); };
    input.oncancel = () => { input.remove(); resolve(null); };
    input.click();
  });
  if (!file) return null;
  if (file.size > MAX_IMAGE_BYTES) throw new Error("图片不能超过 20 MiB");
  if (!["image/png", "image/jpeg", "image/webp"].includes(file.type)) throw new Error("仅支持 PNG、JPEG 和 WebP 图片");
  return file;
}

async function pickImage(): Promise<unknown> {
  const file = await pickImageFile();
  if (!file) return null;
  return { name: file.name, mimeType: file.type, contentBase64: toBase64(new Uint8Array(await file.arrayBuffer())) };
}

export function createIllustrationBridge(requestJson: RequestJson, authFetch: AuthFetch) {
  const urls = new Map<string, { url: string; users: number }>();
  const content = async (args: Record<string, unknown>): Promise<Blob> => {
    const projectId = encodeURIComponent(String(args.projectId ?? ""));
    const assetId = encodeURIComponent(String(args.assetId ?? ""));
    const path = illustrationApiPath(`/api/projects/${projectId}/illustrations/assets/${assetId}/content${args.thumbnail ? "?thumbnail=true" : ""}`);
    const response = await authFetch(path);
    if (!response.ok) throw new Error(`读取图片失败（${response.status}）`);
    return response.blob();
  };
  const webCache = isNativeRuntime() ? null : new WebImageCache(content);
  const imageKey = (args: Record<string, unknown>) => ({ projectId: String(args.projectId ?? ""), assetId: String(args.assetId ?? ""), thumbnail: Boolean(args.thumbnail) });
  return {
    async request(args: Record<string, unknown>): Promise<unknown> {
      const path = illustrationApiPath(args.path);
      const method = String(args.method ?? "GET").toUpperCase();
      if (!["GET", "POST", "PUT", "PATCH", "DELETE"].includes(method)) throw new Error("无效的插图请求方法");
      const response = await requestJson(path, { method, ...(args.body === undefined ? {} : { body: JSON.stringify(args.body) }) });
      const deletedAsset = method === "DELETE" && path.match(/^\/api\/projects\/([^/]+)\/(?:illustrations\/assets|videos\/first-frames)\/([^/?]+)$/);
      if (deletedAsset) webCache?.invalidate(deletedAsset[1], deletedAsset[2]);
      return response;
    },
    invalidateProject(projectId: string): void { webCache?.invalidate(projectId); },
    pickImage,
    async uploadVideoFrame(pathValue: unknown): Promise<unknown> {
      const path = illustrationApiPath(pathValue);
      if (!/^\/api\/projects\/[a-f0-9-]+\/videos\/(?:first-frames|frames\/[^/?]+)$/i.test(path)) throw new Error("无效的首帧上传地址");
      const file = await pickImageFile();
      if (!file) return null;
      const response = await authFetch(path, { method: "POST", headers: { "Content-Type": file.type }, body: file });
      if (!response.ok) {
        const result = await response.json().catch(() => null);
        throw new Error(result?.error || "无法保存首帧图片（" + response.status + "）");
      }
      return response.json();
    },
    async videoMediaUrl(pathValue: unknown): Promise<string> {
      const path = illustrationApiPath(pathValue);
      if (!/^\/api\/projects\/[a-f0-9-]+\/videos\/(?:jobs\/[a-f0-9-]+\/(?:content|first-frame)|frames\/[a-f0-9-]+\/content)$/i.test(path)) throw new Error("无效的视频媒体地址");
      return new URL(path, await nativeApiBase() || location.origin).href;
    },
    async saveVideoAsset(args: Record<string, unknown>): Promise<{ saved: boolean }> {
      const id = encodeURIComponent(String(args.jobId ?? ""));
      const project = encodeURIComponent(String(args.projectId ?? ""));
      const path = illustrationApiPath("/api/projects/" + project + "/videos/jobs/" + id + "/content?download=true");
      const name = "renovel-video-" + id + ".mp4";
      if (!isNativeRuntime()) {
        const anchor = document.createElement("a");
        anchor.href = path;
        anchor.download = name;
        anchor.click();
        return { saved: true };
      }
      const response = await authFetch(path);
      if (!response.ok) throw new Error("下载视频失败（" + response.status + "）");
      if (isAndroidRuntime()) {
        try {
          const document = await mobileCreateDocument(name, "video/mp4");
          await mobileWriteDocument(document.uri, new Uint8Array(await response.arrayBuffer()));
        } catch (error) {
          if (/cancelled|canceled|取消/i.test(String(error))) return { saved: false };
          throw error;
        }
      } else {
        const selected = await nativeInvoke<{ path?: string } | null>("native_choose_save_file", { title: "保存视频", defaultPath: name, fileName: name });
        if (!selected?.path) return { saved: false };
        await nativeInvoke("native_write_file", { path: selected.path, bytes: Array.from(new Uint8Array(await response.arrayBuffer())) });
      }
      return { saved: true };
    },
    async assetUrl(args: Record<string, unknown>): Promise<{ url: string }> {
      if (webCache) return webCache.assetUrl(imageKey(args));
      const key = `${args.projectId}/${args.assetId}/${Boolean(args.thumbnail)}`;
      const previous = urls.get(key);
      if (previous) { previous.users += 1; return { url: previous.url }; }
      const url = URL.createObjectURL(await content(args));
      const concurrent = urls.get(key);
      if (concurrent) { URL.revokeObjectURL(url); concurrent.users += 1; return {url:concurrent.url}; }
      urls.set(key, { url, users: 1 });
      return { url };
    },
    releaseAssetUrl(args: Record<string, unknown>): void {
      if (webCache) { webCache.release({ ...imageKey(args), url: typeof args.url === "string" ? args.url : undefined }); return; }
      const key = `${args.projectId}/${args.assetId}/${Boolean(args.thumbnail)}`;
      const entry = urls.get(key);
      if (!entry || (args.url && entry.url !== args.url)) return;
      if (--entry.users === 0) { URL.revokeObjectURL(entry.url); urls.delete(key); }
    },
    async saveAsset(args: Record<string, unknown>): Promise<{ saved: boolean }> {
      const blob = webCache ? await webCache.content(imageKey(args)) : await content(args);
      const extension = blob.type === "image/jpeg" ? "jpg" : blob.type === "image/webp" ? "webp" : "png";
      const name = `renovel-${String(args.assetId)}.${extension}`;
      const bytes = new Uint8Array(await blob.arrayBuffer());
      if (isAndroidRuntime()) {
        try {
          const document = await mobileCreateDocument(name, blob.type);
          await mobileWriteDocument(document.uri, bytes);
        } catch (error) {
          if (/cancelled|canceled|取消/i.test(String(error))) return { saved: false };
          throw error;
        }
      } else if (isNativeRuntime()) {
        const selected = await nativeInvoke<{ path?: string } | null>("native_choose_save_file", { title: "保存图片", defaultPath: name, fileName: name });
        if (!selected?.path) return { saved: false };
        await nativeInvoke("native_write_file", { path: selected.path, bytes: Array.from(bytes) });
      } else {
        const url = URL.createObjectURL(blob);
        const link = document.createElement("a");
        link.href = url; link.download = name; link.click();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
      }
      return { saved: true };
    },
  };
}
