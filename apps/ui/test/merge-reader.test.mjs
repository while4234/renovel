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

function chapterNavigationSource(progressBundle) {
  const start = progressBundle.indexOf('Jn=ie({__name:"ChapterNavigation"');
  const end = progressBundle.indexOf("Zn=le(Jn", start);
  assert.ok(start >= 0, "the legacy progress bundle still contains chapter navigation");
  assert.ok(end > start, "the chapter navigation component has a bounded bundle section");
  return progressBundle.slice(start, end);
}

function expectedChapterPage(totalItems, rawPage) {
  const pageCount = Math.max(1, Math.ceil(totalItems / 10));
  const numericPage = Number(rawPage);
  const page = Number.isFinite(numericPage)
    ? Math.min(pageCount, Math.max(1, Math.trunc(numericPage)))
    : 1;
  const firstIndex = (page - 1) * 10;
  return {
    page,
    pageCount,
    visibleCount: Math.max(0, Math.min(10, totalItems - firstIndex)),
    canPrevious: page > 1,
    canNext: page < pageCount,
  };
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

function createAnnotationFixture({ activeChapterId = "chapter-0", titleText = "第1章", navigationTitleText = titleText, chapters, sourceByChapter, pendingProject = false } = {}) {
  const calls = [];
  const classNames = new WeakMap();
  const element = (text = "") => {
    const attributes = new Map();
    const node = {
      textContent: text,
      className: "",
      children: [],
      parentNode: null,
      appendChild(child) {
        child.parentNode = this;
        this.children.push(child);
      },
      insertBefore(child, before) {
        child.parentNode = this;
        const index = this.children.indexOf(before);
        if (index < 0) this.children.push(child);
        else this.children.splice(index, 0, child);
      },
      removeChild(child) {
        const index = this.children.indexOf(child);
        if (index >= 0) this.children.splice(index, 1);
        child.parentNode = null;
      },
      querySelector(selector) {
        const match = this.children.find((child) => {
          if (!child || typeof child !== "object") return false;
          if (selector === ".renovel-scene-label") return String(child.className || "").split(/\s+/).includes("renovel-scene-label");
          if (selector === ".source-tag") return String(child.className || "").split(/\s+/).includes("source-tag");
          return false;
        });
        return match || null;
      },
      querySelectorAll(selector) {
        const matches = [];
        const visit = (candidate) => {
          for (const child of candidate.children || []) {
            const classes = String(child.className || "").split(/\s+/);
            if (selector === ".renovel-scene-annotations" && classes.includes("renovel-scene-annotations")) matches.push(child);
            if (selector === ".renovel-scene-label" && classes.includes("renovel-scene-label")) matches.push(child);
            if (selector === ".renovel-scene-match" && classes.includes("renovel-scene-match")) matches.push(child);
            visit(child);
          }
        };
        visit(this);
        return matches;
      },
      setAttribute(name, value) { attributes.set(name, String(value)); },
      getAttribute(name) { return attributes.get(name) ?? null; },
      removeAttribute(name) { attributes.delete(name); },
    };
    classNames.set(node, new Set());
    node.classList = {
      add(name) {
        classNames.get(node).add(name);
        node.className = Array.from(classNames.get(node)).join(" ");
      },
      remove(name) {
        classNames.get(node).delete(name);
        node.className = Array.from(classNames.get(node)).join(" ");
      },
    };
    return node;
  };
  const parent = element();
  const prose = element();
  prose.parentNode = parent;
  const paragraphs = (sourceByChapter?.[activeChapterId] || "").split("\n").map((text) => element(text));
  prose.querySelectorAll = (selector) => selector === "p" ? paragraphs : [];
  parent.appendChild(prose);
  const title = element(titleText);
  const navigationTitle = element(navigationTitleText);
  const stageMain = element();
  const activeItem = element();
  activeItem.setAttribute("data-chapter-id", activeChapterId);
  const body = element();
  let projectResolvers = [];
  const document = {
    body,
    querySelector(selector) {
      if (selector === ".prose-content") return prose;
      if (selector === ".stage-main-view .chapter-title") return title;
      if (selector === ".chapter-title") return navigationTitle;
      if (selector === ".stage-main-view") return stageMain;
      if (selector.startsWith(".chapter-navigation")) return activeItem;
      return null;
    },
    createElement: () => element(),
    getElementById: () => null,
    addEventListener: () => {},
  };
  const context = {
    document,
    TextEncoder,
    TextDecoder,
    currentProjectId: () => "real-project",
    installSceneAnnotationStyles: () => {},
    markSceneAnnotationFlow: () => parent,
    bridge: () => ({ invoke: async (command, args) => {
      calls.push({ command, args });
      if (command === "get_project") {
        if (pendingProject) return new Promise((resolve) => projectResolvers.push(resolve));
        return { success: true, data: { chapters } };
      }
      const chapterId = args?.id || "";
      return { success: true, data: { content: sourceByChapter?.[chapterId] || "" } };
    } }),
  };
  return {
    context,
    calls,
    classNames,
    parent,
    prose,
    paragraphs,
    title,
    stageMain,
    activeItem,
    resolveProject(index, value) { projectResolvers[index]?.(value); },
    setActiveChapter(chapterId, nextTitle, nextSource) {
      activeItem.setAttribute("data-chapter-id", chapterId);
      title.textContent = nextTitle;
      if (paragraphs[0]) paragraphs[0].textContent = nextSource;
    },
  };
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
    querySelector: (selector) => selector === ".prose-content" ? prose : selector === ".stage-main-view .chapter-title" ? title : null,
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
  // Include the chapter identity and request-race helpers that sit between
  // the shared text helpers and the annotation hook. The production bridge
  // uses these helpers to reject a late response for a previously selected
  // chapter.
  const helpers = bridge.slice(bridge.indexOf("function plain("), bridge.indexOf("function addSceneAnnotations("));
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

test("scene annotations select the active chapter id and filter mixed marker payloads", async () => {
  const bridge = await read("apps/ui/public/workbench/bridge.js");
  const chapters = [
    {
      id: "chapter-a",
      title: "相同标题",
      rewriteReason: { markers: [{ chapterId: "chapter-a", categoryName: "A场景", source: { startQuote: "A正文" } }] },
    },
    {
      id: "chapter-b",
      title: "相同标题",
      // This mixed payload models the legacy project response that exposed
      // markers from more than one chapter under one selected reason.
      rewriteReason: {
        markers: [
          { chapterId: "chapter-a", categoryName: "A场景", source: { startQuote: "A正文" } },
          { chapterId: "chapter-b", categoryName: "B场景", source: { startQuote: "B正文" } },
        ],
      },
    },
  ];
  const fixture = createAnnotationFixture({
    activeChapterId: "chapter-b",
    titleText: "相同标题",
    chapters,
    sourceByChapter: { "chapter-b": "B正文" },
  });
  const helpers = bridge.slice(bridge.indexOf("function plain("), bridge.indexOf("function addSceneAnnotations("));
  runInNewContext(`${helpers}\n${annotationHookSource(bridge)}\naddSceneAnnotations();`, fixture.context);
  await new Promise((resolve) => setImmediate(resolve));

  const panel = fixture.parent.children[0];
  assert.equal(panel.children[0].children[0].textContent, "已匹配 1/1 个场景");
  assert.equal(panel.children[1].children[0].textContent, "B场景");
  assert.equal(panel.children[1].children[1].textContent, "B正文");
});

for (const hasMarkers of [true, false]) {
  test(`title-selected scene annotations stay settled across observer passes (${hasMarkers ? "with" : "without"} markers)`, async () => {
    const bridge = await read("apps/ui/public/workbench/bridge.js");
    const fixture = createAnnotationFixture({
      // The rewrite result selects its first chapter without a navigation
      // click. It exposes a title but no active chapter ID in the DOM.
      activeChapterId: "",
      titleText: "第一章 地图",
      navigationTitleText: "当前导航页上的其他章节",
      chapters: [{
        id: "chapter-a",
        title: "第一章 地图",
        rewriteReason: { markers: hasMarkers ? [{ categoryName: "地图", source: { startQuote: "整理地图。" } }] : [] },
      }],
      sourceByChapter: { "chapter-a": "整理地图。" },
    });
    const helpers = bridge.slice(bridge.indexOf("function plain("), bridge.indexOf("function addSceneAnnotations("));
    runInNewContext(`${helpers}\n${annotationHookSource(bridge)}\nglobalThis.refreshAnnotations = addSceneAnnotations;`, fixture.context);
    fixture.context.refreshAnnotations();
    await new Promise((resolve) => setImmediate(resolve));
    const settledCalls = fixture.calls.length;
    const settledPanel = fixture.parent.querySelectorAll(".renovel-scene-annotations")[0];
    assert.equal(Boolean(settledPanel), hasMarkers);

    for (let pass = 0; pass < 5; pass += 1) {
      fixture.context.refreshAnnotations();
      // Assert before the response: even a brief removal moves the reader.
      assert.equal(fixture.parent.querySelectorAll(".renovel-scene-annotations")[0], settledPanel);
      await new Promise((resolve) => setImmediate(resolve));
    }
    assert.equal(fixture.calls.length, settledCalls, "unchanged selection must not reload on DOM mutations");
  });
}

test("late scene annotation responses cannot repopulate a previously selected chapter", async () => {
  const bridge = await read("apps/ui/public/workbench/bridge.js");
  const chapters = [
    {
      id: "chapter-a",
      title: "章节A",
      rewriteReason: { markers: [{ chapterId: "chapter-a", categoryName: "A场景", source: { startQuote: "A正文" } }] },
    },
    {
      id: "chapter-b",
      title: "章节B",
      rewriteReason: { markers: [{ chapterId: "chapter-b", categoryName: "B场景", source: { startQuote: "B正文" } }] },
    },
  ];
  const fixture = createAnnotationFixture({
    activeChapterId: "chapter-a",
    titleText: "章节A",
    chapters,
    sourceByChapter: { "chapter-a": "A正文", "chapter-b": "B正文" },
    pendingProject: true,
  });
  const helpers = bridge.slice(bridge.indexOf("function plain("), bridge.indexOf("function addSceneAnnotations("));
  runInNewContext(`${helpers}\n${annotationHookSource(bridge)}\nglobalThis.__addSceneAnnotations = addSceneAnnotations;`, fixture.context);
  fixture.context.__addSceneAnnotations();
  fixture.setActiveChapter("chapter-b", "章节B", "B正文");
  fixture.context.__addSceneAnnotations();
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(fixture.calls.filter((call) => call.command === "get_project").length, 2);

  // Resolve B first, then deliver A's stale project response. The sequence
  // guard must keep A from adding a second panel or changing B's count.
  fixture.resolveProject(1, { success: true, data: { chapters } });
  await new Promise((resolve) => setImmediate(resolve));
  await new Promise((resolve) => setImmediate(resolve));
  fixture.resolveProject(0, { success: true, data: { chapters } });
  await new Promise((resolve) => setImmediate(resolve));

  const panels = fixture.parent.children.filter((child) => String(child.className || "").includes("renovel-scene-annotations"));
  assert.equal(panels.length, 1);
  assert.equal(panels[0].children[0].children[0].textContent, "已匹配 1/1 个场景");
  assert.equal(panels[0].children[1].children[0].textContent, "B场景");
  assert.equal(panels[0].children[1].children[1].textContent, "B正文");
  assert.equal(fixture.calls.filter((call) => call.command === "get_chapter_original_content").length, 1);
  assert.equal(fixture.calls.find((call) => call.command === "get_chapter_original_content").args.id, "chapter-b");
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

test("merge reader drives the visible pager before dispatching a cross-page jump", async () => {
  const bridge = await read("apps/ui/public/workbench/bridge.js");

  assert.match(bridge, /querySelector\("\[data-renovel-chapter-pagination\]\"\)\s*\|\|\s*navigation\.querySelector\("\[data-renovel-page-items\]\"\)/);
  assert.match(bridge, /data-renovel-page-input/);
  assert.match(bridge, /data-renovel-page-jump-button/);
  assert.match(bridge, /dispatchEvent\(new Event\("input"/);
  assert.match(bridge, /jump\.click\(\)/);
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

test("chapter navigation paginates ten chapters with accessible boundary and jump controls", async () => {
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const navigation = chapterNavigationSource(progress);

  // The chapter list is intentionally bounded. These data markers are the
  // cross-platform contract used by desktop and Android acceptance checks.
  for (const marker of [
    /data-renovel-chapter-pagination/,
    /data-renovel-page-items/,
    /data-renovel-page-prev/,
    /data-renovel-page-next/,
    /data-renovel-page-input/,
    /data-renovel-page-jump-button/,
    /chapter-page-.*currentPage/,
  ]) {
    assert.match(navigation, marker);
  }
  assert.match(navigation, /上一页/);
  assert.match(navigation, /下一页/);
  assert.match(navigation, /type\s*[:=]\s*["']button["']/);
  assert.match(navigation, /aria-label/);
  assert.match(navigation, /disabled/);
  assert.match(navigation, /(?:currentPage|pageIndex|pageNumber|totalPages|pageCount)/i);
  assert.match(navigation, /(?:slice|Math\.ceil|ceil)/);
  assert.match(navigation, /(?:pageSize|itemsPerPage|perPage|pageLimit)[^0-9]{0,32}10|10[^a-zA-Z]{0,32}(?:pageSize|itemsPerPage|perPage|pageLimit)/i);
  assert.match(navigation, /(?:inputmode|type\s*[:=]\s*["']number["'])/i);
  assert.match(navigation, /(?:jump|goToPage|pageInput|page-input|跳转|change|keydown)/i);
  assert.match(navigation, /(?:Math\.max|Math\.min|clamp|\?\?)/);
});

test("chapter pagination contract covers one, ten, eleven, last-page and invalid jumps", () => {
  const cases = [
    { total: 1, input: 1, page: 1, pageCount: 1, visibleCount: 1, canPrevious: false, canNext: false },
    { total: 10, input: 1, page: 1, pageCount: 1, visibleCount: 10, canPrevious: false, canNext: false },
    { total: 11, input: 1, page: 1, pageCount: 2, visibleCount: 10, canPrevious: false, canNext: true },
    { total: 11, input: 2, page: 2, pageCount: 2, visibleCount: 1, canPrevious: true, canNext: false },
    { total: 23, input: 99, page: 3, pageCount: 3, visibleCount: 3, canPrevious: true, canNext: false },
    { total: 23, input: "invalid", page: 1, pageCount: 3, visibleCount: 10, canPrevious: false, canNext: true },
  ];
  for (const expected of cases) {
    assert.deepEqual(expectedChapterPage(expected.total, expected.input), {
      page: expected.page,
      pageCount: expected.pageCount,
      visibleCount: expected.visibleCount,
      canPrevious: expected.canPrevious,
      canNext: expected.canNext,
    }, `unexpected pagination result for ${expected.total} chapters and input ${expected.input}`);
  }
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

test("merge reader persists the last chapter and restores it after a reopen", async () => {
  const bridge = await read("apps/ui/public/workbench/bridge.js");
  assert.match(bridge, /renovel\.merge-reader\.last-chapter\.v1/);
  assert.match(bridge, /mergeReaderSaveProgress\(currentProjectId\(\), renderedChapterId/);
  assert.match(bridge, /mergeReaderRestoreLastChapter/);
  assert.match(bridge, /mergeReaderSelectChapter\(index\)/);
  assert.match(bridge, /mergeReaderResolveProjectId/);
  assert.match(bridge, /get_current_project_id/);
  assert.match(bridge, /mergeReaderStorage/);
  assert.match(bridge, /!stageMain\s*\)\s*\{[\s\S]{0,500}\.stage-container/);
  assert.match(bridge, /!stageMain\.hasAttribute\("data-renovel-reading-view"\)/);
  assert.match(bridge, /storage\.getItem/);
  assert.match(bridge, /storage\.setItem/);
});

test("merge reader keeps the active chapter and scroll position across background refreshes", async () => {
  const bridge = await read("apps/ui/public/workbench/bridge.js");
  assert.match(bridge, /lastMismatchKey/);
  assert.match(bridge, /mergeReaderContentState\.loading/);
  assert.match(bridge, /function mergeReaderCaptureContentScroll/);
  assert.match(bridge, /function mergeReaderRestoreContentScroll/);
  assert.match(bridge, /mergeReaderScrollMemory/);
  assert.match(bridge, /installMergeReaderScrollMemory/);
  assert.match(bridge, /selector: entry\.selector/);
  assert.match(bridge, /previousChapterId && previousChapterId === renderedChapterId/);
  assert.match(bridge, /stage-content-scroll, \.stage-content-box, \.stage-main-view/);
});
