type Row = { version: string; value: Record<string, unknown>; bytes: number };
/** Retain content only when a freshly read catalogue confirms its revision. */
export class WebRevisionCache {
  private versions = new Map<string, { version: string; checked: number }>();
  private rows = new Map<string, Row>();
  private bytes = 0;
  constructor(private readonly now = () => Date.now(), private readonly maxBytes = 8 * 1024 * 1024, private readonly maxEntries = 32) {}
  observe(key: string, version: string): void {
    this.versions.delete(key);
    this.versions.set(key, { version, checked: this.now() });
    while (this.versions.size > 2048) this.versions.delete(this.versions.keys().next().value!);
    if (this.rows.get(key)?.version !== version) this.remove(key);
  }
  private remove(key: string): void {
    const row = this.rows.get(key);
    if (row) { this.bytes -= row.bytes; this.rows.delete(key); }
  }
  clear(): void { this.rows.clear(); this.versions.clear(); this.bytes = 0; }
  async read(key: string, fetch: () => Promise<Record<string, unknown>>): Promise<Record<string, unknown>> {
    const observed = this.versions.get(key);
    const saved = this.rows.get(key);
    if (observed && this.now() - observed.checked < 10_000 && saved?.version === observed.version) {
      this.rows.delete(key); this.rows.set(key, saved);
      return structuredClone(saved.value);
    }
    const value = await fetch();
    // A write, newer index or stale index must not admit a late response.
    if (observed && observed === this.versions.get(key) && this.now() - observed.checked < 10_000) {
      const bytes = JSON.stringify(value).length * 2;
      this.remove(key);
      if (bytes <= this.maxBytes) {
        this.rows.set(key, { version: observed.version, value: structuredClone(value), bytes }); this.bytes += bytes;
        while (this.bytes > this.maxBytes || this.rows.size > this.maxEntries) this.remove(this.rows.keys().next().value!);
      }
    }
    return value;
  }
}
