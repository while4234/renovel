type ImageKey = { projectId: string; assetId: string; thumbnail: boolean };
type Entry = ImageKey & { key: string; users: number; touched: number; removed: boolean; blob?: Blob; url?: string; ready: Promise<void> };

/** Session-local Web cache. Native object-URL lifetimes are deliberately unchanged. */
export class WebImageCache {
  private entries = new Map<string, Entry>();
  private clock = 0;
  private active = 0;
  private waiting: Array<() => void> = [];
  constructor(
    private readonly fetchImage: (image: ImageKey) => Promise<Blob>,
    private readonly maxBytes = 64 * 1024 * 1024,
    private readonly maxEntries = 128,
  ) {}

  private async fetch(image: ImageKey): Promise<Blob> {
    if (this.active >= 4) await new Promise<void>(resolve => this.waiting.push(resolve));
    else this.active++;
    try { return await this.fetchImage(image); }
    finally {
      const next = this.waiting.shift();
      if (next) next(); else this.active--;
    }
  }

  private async acquire(image: ImageKey): Promise<Entry> {
    const key = `${image.projectId}/${image.assetId}/${image.thumbnail}`;
    let entry = this.entries.get(key);
    if (!entry) {
      const created: Entry = { ...image, key, users: 0, touched: ++this.clock, removed: false, ready: Promise.resolve() };
      this.entries.set(key, created);
      created.ready = this.fetch(image).then(blob => {
        if (created.removed) throw new Error("图片已更新，请重新打开预览");
        created.blob = blob;
        created.url = URL.createObjectURL(blob);
      }).catch(error => { this.remove(created); throw error; });
      entry = created;
    }
    entry.users++;
    entry.touched = ++this.clock;
    try { await entry.ready; } catch (error) { entry.users--; throw error; }
    this.trim();
    return entry;
  }

  async assetUrl(image: ImageKey): Promise<{ url: string }> {
    return { url: (await this.acquire(image)).url! };
  }

  async content(image: ImageKey): Promise<Blob> {
    const entry = await this.acquire(image);
    try { return entry.blob!; }
    finally { this.release({ ...image, url: entry.url }); }
  }

  release(image: ImageKey & { url?: string }): void {
    const entry = this.entries.get(`${image.projectId}/${image.assetId}/${image.thumbnail}`);
    if (!entry || (image.url && entry.url !== image.url)) return;
    entry.users = Math.max(0, entry.users - 1);
    entry.touched = ++this.clock;
    this.trim();
  }

  invalidate(projectId: string, assetId?: string): void {
    for (const entry of this.entries.values()) {
      if (entry.projectId === projectId && (!assetId || entry.assetId === assetId)) this.remove(entry);
    }
  }

  private remove(entry: Entry): void {
    entry.removed = true;
    if (this.entries.get(entry.key) === entry) this.entries.delete(entry.key);
    if (entry.url) URL.revokeObjectURL(entry.url);
  }

  private trim(): void {
    let bytes = [...this.entries.values()].reduce((total, entry) => total + (entry.blob?.size ?? 0), 0);
    const idle = [...this.entries.values()].filter(entry => entry.users === 0 && entry.blob).sort((a, b) => a.touched - b.touched);
    for (const entry of idle) {
      if (bytes <= this.maxBytes && this.entries.size <= this.maxEntries) break;
      bytes -= entry.blob!.size;
      this.remove(entry);
    }
  }
}
