import { request } from "./client";
import type { ListeningSnapshot } from "@renovel/contracts/listening";
export type ReaderContext = { projectId: string; chapterId: string };
declare global {
  interface Window { __RENOVEL_READER__?: { context(): Promise<ReaderContext | null>; open(projectId: string, chapterId: string): Promise<void> } }
}
type Mapping = { node: HTMLElement; start: number; end: number };
type HighlightApi = { highlights?: Map<string, unknown> };
type HighlightConstructor = new (...ranges: Range[]) => unknown;
let cached: { key: string; text: string; contentHash: string } | null = null;
let requestId = 0;
export function clearHighlight(): void { (CSS as HighlightApi).highlights?.delete("renovel-listening"); document.querySelectorAll(".rl-reading-paragraph").forEach(node => node.classList.remove("rl-reading-paragraph")); }

/** Monotonic source offsets disambiguate repeated paragraphs and exclude captions/controls. */
export function mapParagraphs(text: string, paragraphs: HTMLElement[]): Mapping[] {
  let cursor = 0; const mapped: Mapping[] = [];
  for (const node of paragraphs) {
    if (node.closest("figure,button,.renovel-illustration-controls")) continue;
    const value = node.textContent ?? "";
    if (!value) continue;
    const start = text.indexOf(value, cursor);
    if (start < 0 || text.slice(cursor, start).trim()) return [];
    cursor = start + value.length; mapped.push({ node, start, end: cursor });
  }
  return text.slice(cursor).trim() ? [] : mapped;
}
function boundary(node: HTMLElement, offset: number): [Node, number] {
  const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
  let last: Node = node, rest = offset;
  while (walker.nextNode()) { last = walker.currentNode; const length = last.textContent?.length ?? 0; if (rest <= length) return [last, rest]; rest -= length; }
  return [last, last.textContent?.length ?? 0];
}
function mappings(context: ReaderContext): Mapping[] {
  if (cached?.key !== `${context.projectId}/${context.chapterId}`) return [];
  const prose = document.querySelector("[data-renovel-reading-view=merge] .prose-content");
  return prose ? mapParagraphs(cached.text, [...prose.querySelectorAll<HTMLElement>("p.paragraph")]) : [];
}
export async function loadReaderText(context: ReaderContext): Promise<void> {
  const key = `${context.projectId}/${context.chapterId}`;
  if (cached?.key === key) return;
  const id = ++requestId;
  const data = await request<{ text: string; contentHash: string }>("listening_reader_text", context);
  if (id === requestId) cached = { key, ...data };
}
export function invalidateReader(): void { cached = null; requestId++; clearHighlight(); }
export function selectionOffset(context: ReaderContext): number | null {
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed || !selection.rangeCount) return null;
  const range = selection.getRangeAt(0);
  const paragraph = mappings(context).find(part => part.node.contains(range.startContainer));
  if (!paragraph) return null;
  const prefix = range.cloneRange(); prefix.selectNodeContents(paragraph.node); prefix.setEnd(range.startContainer, range.startOffset);
  return paragraph.start + prefix.toString().length;
}
export function highlightReader(context: ReaderContext, snapshot: ListeningSnapshot, scroll: boolean): boolean {
  clearHighlight();
  const sentence = snapshot.sentences[snapshot.sentenceIndex];
  if (!sentence || context.projectId !== snapshot.projectId || context.chapterId !== snapshot.chapterId || cached?.contentHash !== snapshot.contentHash) return false;
  const parts = mappings(context).filter(part => part.end > sentence.startUtf16 && part.start < sentence.endUtf16);
  if (!parts.length) return false;
  const ranges = parts.map(part => {
    const range = document.createRange(); range.setStart(...boundary(part.node, Math.max(0, sentence.startUtf16 - part.start))); range.setEnd(...boundary(part.node, Math.min(part.end, sentence.endUtf16) - part.start)); return range;
  });
  const Constructor = (window as unknown as { Highlight?: HighlightConstructor }).Highlight;
  if (Constructor && (CSS as HighlightApi).highlights) (CSS as HighlightApi).highlights!.set("renovel-listening", new Constructor(...ranges));
  else parts.forEach(part => part.node.classList.add("rl-reading-paragraph"));
  if (scroll) parts[0].node.scrollIntoView({ block: "center", behavior: "instant" });
  return true;
}
