/** Share concurrent Web reads, never retain mutable server state after a request. */
export function createWebRequestLoader(request: <T>(url: string, init?: RequestInit) => Promise<T>, wait = (ms: number) => new Promise<void>(resolve => setTimeout(resolve, ms))) {
  const pending = new Map<string, Promise<unknown>>();
  async function read<T>(url: string, init: RequestInit): Promise<T> {
    for (let attempt = 0; ; attempt++) {
      try { return await request<T>(url, init); }
      catch (error) {
        const failure = error as { status?: number; code?: string; name?: string };
        const transient = error instanceof TypeError || failure.code === "INCOMPLETE_RESPONSE" || [502, 503, 504].includes(failure.status ?? 0);
        if (!transient || attempt === 2 || init.signal?.aborted) throw error;
        await wait(attempt === 0 ? 250 : 750);
      }
    }
  }
  return async function load<T>(url: string, init: RequestInit = {}): Promise<T> {
    const method = (init.method ?? "GET").toUpperCase();
    if (method !== "GET") {
      pending.clear();
      try { return await request<T>(url, init); }
      finally { pending.clear(); }
    }
    // Caller-owned cancellation and custom headers need independent requests.
    if (init.signal || init.headers || init.cache || !url.startsWith("/api/") || url.startsWith("/api/auth/")) return request<T>(url, init);
    let response = pending.get(url);
    if (!response) {
      response = read(url, init).finally(() => {
        if (pending.get(url) === response) pending.delete(url);
      });
      pending.set(url, response);
    }
    // Bridge consumers normalize/mutate their own response objects.
    return structuredClone(await response) as T;
  };
}
