type RequestJson = <T>(url: string, init?: RequestInit) => Promise<T>;
import { WebRevisionCache } from "./web-revision-cache";
type Entry = { value: unknown; at: number; bytes: number };

/** Short-lived projections; immutable reader bodies are additionally bound to
 * the source/split/result hashes returned by the most recent project index. */
export function createWorkbenchReadCache(request: RequestJson, now = Date.now, web = false) {
  const webChapters = web ? new WebRevisionCache(now) : null;
  const clone = <T>(value: T): T => {
    if (typeof globalThis.structuredClone === "function") return globalThis.structuredClone(value);
    return JSON.parse(JSON.stringify(value)) as T;
  };
  const entries = new Map<string, Entry>();
  const pending = new Map<string, Promise<unknown>>();
  const bindings = new Map<string, string>();
  let generation = 0;
  let bytes = 0;
  const remove = (key: string) => {
    const entry = entries.get(key);
    if (entry) bytes -= entry.bytes;
    entries.delete(key);
  };
  const invalidate = (projectId?: string) => {
    webChapters?.clear();
    generation += 1;
    const prefix = projectId ? `/api/projects/${encodeURIComponent(projectId)}/` : "";
    for (const key of entries.keys()) if (!prefix || key.startsWith(prefix) || key === "/api/projects/catalog") remove(key);
    for (const key of pending.keys()) if (!prefix || key.startsWith(prefix) || key === "/api/projects/catalog") pending.delete(key);
    for (const key of bindings.keys()) if (!prefix || key.startsWith(prefix)) bindings.delete(key);
  };
  const read: RequestJson = async <T>(url: string, init?: RequestInit): Promise<T> => {
    if (init?.method && init.method !== "GET") {
      invalidate();
      try { return await request<T>(url, init); } finally { invalidate(); }
    }
    if (webChapters && /\/chapters\/[^/]+\/reader(?:\?includeOriginal=true)?$/.test(url) && !init?.signal) {
      return await webChapters.read(url, () => request<Record<string, unknown>>(url, init)) as T;
    }
    const webIndex = web && /\/workspace\?/.test(url) && new URLSearchParams(url.split("?")[1]).get("view") === "index";
    const ttl = url === "/api/projects/catalog" ? 5000 : (url.endsWith("workspace?view=index") || webIndex) ? 350 : url.includes("/reader") ? 5000 : 0;
    if (!ttl || init?.signal) return request<T>(url, init);
    const key = url + (url.includes("/reader") ? `#${bindings.get(url.split("?")[0]) ?? "unbound"}` : "");
    const entry = entries.get(key);
    if (entry && now() - entry.at < ttl) return clone(entry.value) as T;
    const existing = pending.get(key);
    if (existing) return clone(await existing) as T;
    const fence = generation;
    const loading = request<T>(url, init).then((value) => {
      if (generation === fence) {
        if (url.endsWith("workspace?view=index") || webIndex) {
          const workspace = value as { chapters?: Array<{ id: string; sourceHash?: string; currentRewrite?: { resultHash?: string } }>; source?: { hash?: string }; split?: { revision?: number; inputHash?: string } };
          const prefix = url.slice(0, url.indexOf("workspace?"));
          for (const chapter of workspace.chapters ?? []) {
            const readerPath = `${prefix}chapters/${encodeURIComponent(chapter.id)}/reader`;
            const version = [workspace.source?.hash, workspace.split?.revision, workspace.split?.inputHash, chapter.sourceHash, chapter.currentRewrite?.resultHash].join("|");
            bindings.set(readerPath, version);
            webChapters?.observe(readerPath, version);
            webChapters?.observe(`${readerPath}?includeOriginal=true`, version);
          }
          // Index bindings are hints, bounded separately from body storage.
          while (bindings.size > 4000) bindings.delete(bindings.keys().next().value!);
        }
        const size = JSON.stringify(value).length * 2;
        remove(key);
        if (size <= 8 * 1024 * 1024) {
          while (entries.size && (entries.size >= 128 || bytes + size > 8 * 1024 * 1024)) remove(entries.keys().next().value!);
          entries.set(key, { value: clone(value), at: now(), bytes: size });
          bytes += size;
        }
      }
      return value;
    }).finally(() => { if (pending.get(key) === loading) pending.delete(key); });
    pending.set(key, loading);
    return clone(await loading);
  };
  return { read, invalidate };
}
