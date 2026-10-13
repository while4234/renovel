import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const read = (file) => readFile(path.join(root, file), "utf8");

function mergeStageSource(progressBundle) {
  const start = progressBundle.indexOf('Rn=ie({__name:"StageDetailMerge"');
  const end = progressBundle.indexOf("Mn=le(Rn", start);
  assert.ok(start >= 0, "the legacy progress bundle still contains the merge reader");
  assert.ok(end > start, "the merge reader component has a bounded bundle section");
  return progressBundle.slice(start, end);
}

function annotationHookSource(bridge) {
  const start = bridge.indexOf("function addSceneAnnotations");
  const end = bridge.indexOf("var annotationTimer", start);
  assert.ok(start >= 0, "the bridge still exposes its scene annotation hook");
  assert.ok(end > start, "the scene annotation hook has a bounded bridge section");
  return bridge.slice(start, end);
}

function readerNavigationSource(mergeSource, bridge) {
  const combined = `${mergeSource}\n${bridge}`;
  const functionStart = combined.indexOf("function mergeReaderNavigation");
  if (functionStart >= 0) {
    const functionEnd = combined.indexOf("function syncMergeReader", functionStart);
    return combined.slice(functionStart, functionEnd > functionStart ? functionEnd : functionStart + 7000);
  }
  const marker = /chapter-reader-nav|merge-chapter-nav|data-renovel-chapter-nav/;
  const start = combined.search(marker);
  assert.ok(start >= 0, "merge output exposes a dedicated chapter navigation hook");
  return combined.slice(start, start + 7000);
}

test("merge output is an annotation-free reader surface", async () => {
  const [progress, bridge] = await Promise.all([
    read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js"),
    read("apps/ui/public/workbench/bridge.js"),
  ]);
  const merge = mergeStageSource(progress);
  const annotations = annotationHookSource(bridge);

  // The merge stage needs an explicit marker, or a bridge-owned stage hook,
  // so it can be distinguished from review/identification when the legacy
  // shell reuses the same .prose-content node.
  const mergeMarker = /data-renovel-reading-view\s*[:=]\s*["']merge["']/;
  const bridgeOwnedMergeHook = /isMergeOutputView[\s\S]*source-tag|source-tag[\s\S]*合并输出/;
  assert.ok(mergeMarker.test(merge) || bridgeOwnedMergeHook.test(bridge), "merge reader exposes a stable stage marker");
  assert.doesNotMatch(merge, /renovel-scene-annotations|场景识别批注/);

  // Scene markers may still be used by the review stage. They must be skipped
  // or removed when the merge reader marker is present, rather than merely
  // hidden with CSS after they have changed the prose DOM.
  assert.match(annotations, /(?:data-renovel-reading-view|isMergeOutputView)/);
  assert.match(annotations, /(?:merge|reading)/i);
  assert.match(annotations, /(?:return|removeChild|remove\s*\()/);
});

test("scene annotations hydrate compact chapters before matching source markers", async () => {
  const bridge = await read("apps/ui/public/workbench/bridge.js");
  const annotations = annotationHookSource(bridge);

  // get_project intentionally uses the compact workspace, whose chapter text
  // is empty. The annotation layer must load the selected chapter body before
  // computing the matched count and the visible source snippet.
  assert.match(annotations, /get_chapter_original_content/);
  assert.match(annotations, /chapterId/);
  assert.match(annotations, /sceneMarkerText\(item, original\)/);
  assert.match(bridge, /function utf8RangeText/);
  assert.match(bridge, /source\.startQuote/);
  assert.match(bridge, /marker\.startByte \?\?/);
});

test("compact chapter annotations display quotes and match UTF-8 ranges after hydration", async () => {
  const bridge = await read("apps/ui/public/workbench/bridge.js");
  const source = "第1章 地图🙂\n林舟整理地图。\n周宁在门外等候。";
  const firstQuote = "林舟整理地图。";
  const secondQuote = "周宁在门外等候。";
  const secondStart = new TextEncoder().encode(source.slice(0, source.indexOf(secondQuote))).length;
  const markers = [
    { categoryName: "地图", source: { startQuote: firstQuote }, highlightText: "" },
    { categoryName: "等候", startByte: secondStart, endByte: secondStart + new TextEncoder().encode(secondQuote).length, highlightText: "" },
  ];
  const calls = [];
  const classNames = new WeakMap();
  const element = (text = "") => {
    const attributes = new Map();
    const node = {
      textContent: text, children: [],
      appendChild(child) { this.children.push(child); },
      insertBefore(child) { this.children.unshift(child); },
      querySelector() { return null; },
      setAttribute(name, value) { attributes.set(name, value); },
      getAttribute(name) { return attributes.get(name) ?? null; },
      removeAttribute(name) { attributes.delete(name); },
    };
    classNames.set(node, new Set());
    node.classList = { add: (name) => classNames.get(node).add(name) };
    return node;
  };
  const parent = element();
  parent.querySelectorAll = () => [];
  const paragraphs = source.split("\n").map((text) => element(text));
  const prose = element();
  prose.parentNode = parent;
  prose.querySelectorAll = () => paragraphs;
  const title = element("第1章 地图🙂");
  const document = {
    querySelector: (selector) => selector === ".prose-content" ? prose : title,
    createElement: () => element(),
  };
  const context = {
    document, TextEncoder, TextDecoder,
    currentProjectId: () => "real-project",
    isMergeOutputView: () => false,
    installSceneAnnotationStyles: () => {},
    markSceneAnnotationFlow: () => parent,
    bridge: () => ({ invoke: async (command, args) => {
      calls.push({ command, args });
      return command === "get_project"
        ? { success: true, data: { chapters: [{ id: "chapter-0", title: title.textContent, originalContent: "", content: "", rewriteReason: { markers } }] } }
        : { success: true, data: { content: source } };
    } }),
  };
  const helpers = bridge.slice(bridge.indexOf("function plain("), bridge.indexOf("function markSceneAnnotationFlow("));
  runInNewContext(`${helpers}\n${annotationHookSource(bridge)}\naddSceneAnnotations();`, context);
  // The bridge resolves metadata, then the immutable chapter body.
  await new Promise((resolve) => setImmediate(resolve));

  assert.deepEqual(calls.map((call) => call.command), ["get_project", "get_chapter_original_content"]);
  assert.equal(calls[1].args.id, "chapter-0");
  assert.equal(calls[1].args.projectId, "real-project");
  const panel = parent.children[0];
  assert.equal(panel.children[0].children[0].textContent, "已匹配 2/2 个场景");
  assert.equal(panel.children[1].children[1].textContent, firstQuote);
  assert.equal(panel.children[2].children[1].textContent, secondQuote);
  assert.equal(classNames.get(paragraphs[1]).has("renovel-scene-match"), true);
  assert.equal(classNames.get(paragraphs[2]).has("renovel-scene-match"), true);
});

test("merge output provides previous and next chapter controls", async () => {
  const [progress, bridge] = await Promise.all([
    read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js"),
    read("apps/ui/public/workbench/bridge.js"),
  ]);
  const merge = mergeStageSource(progress);
  const navigation = readerNavigationSource(merge, bridge);

  assert.match(navigation, /上一章/);
  assert.match(navigation, /下一章/);
  assert.match(navigation, /button/);
  assert.match(navigation, /(?:onClick|onclick|chapterSelect|previous|next)/i);
});

test("merge chapter navigation keeps boundary and keyboard semantics", async () => {
  const [progress, bridge] = await Promise.all([
    read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js"),
    read("apps/ui/public/workbench/bridge.js"),
  ]);
  const merge = mergeStageSource(progress);
  const navigation = readerNavigationSource(merge, bridge);

  // A reader control is a real button with an accessible name. `disabled`
  // must be driven by the first/last chapter boundary so keyboard and touch
  // users cannot navigate beyond the available chapter list.
  assert.match(navigation, /type\s*[:=]\s*["']button["']/);
  assert.match(navigation, /aria-label/);
  assert.match(navigation, /disabled/);
  assert.match(navigation, /(?:index|first|last|chapter|selected|current)/i);
});

test("merge reader loads a deterministic original-or-rewrite body through the parent bridge", async () => {
  const bridge = await read("apps/ui/public/workbench/bridge.js");
  const source = await read("apps/ui/src/workbench-bridge.ts");

  assert.match(bridge, /get_chapter_reader_content/);
  assert.match(bridge, /mergeReaderRenderContent/);
  assert.match(bridge, /mergeReaderEnsureStageMain/);
  assert.match(bridge, /mergeReaderLoadChapter/);
  assert.match(source, /case "get_chapter_reader_content"/);
  assert.match(source, /const useRewrite = rewriteStatus === "completed"/);
  assert.match(source, /source: useRewrite \? "rewrite" : "original"/);
});
