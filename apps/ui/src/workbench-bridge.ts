import { beginCreationWorkflow } from "./background-creation";
import { DEFAULT_SUMMARY_PROMPT } from "./default-summary-prompt";
import { createWorkbenchReadCache } from "./workbench-read-cache";
import { WebRevisionCache } from "./web-revision-cache";
import { webFailureGroups, type WebTask } from "./web-task-monitor";
import { createIllustrationBridge } from "./illustration-bridge";
import { illustrationReaderHtml } from "./illustration-reader";
import { DESKTOP_BUNDLE_VERSION, VIDEO_BUNDLE_VERSION, VISION_BUNDLE_VERSION, encryptDesktopBundle, decryptDesktopBundle, resolveDesktopBundleDefaults, type DesktopBundleDefaults, type DesktopBundleModel, type DesktopBundleTemplate, type ImportedBundleModel } from "./desktop-bundle";
import { loadNativeCredential, persistNativeCredential, removeNativeCredential, mobileCreateDocument, mobileWriteDocument, nativeInvoke, isAndroidRuntime, isNativeRuntime } from "./native";
import { countGraphemesNonWhitespace, qualityMetricVersion } from "@renovel/contracts/quality";
import { sourceUploadHeaders } from "./source-upload";
import { inferModelCapability, normalizeReasoningSelection, normalizeServerCapability, reasoningLabels } from "./model-capabilities";
import { isLocalHttpProviderUrl, normalizeProviderBaseUrl } from "./provider-url";
import { createRequestId } from "./request-id";
import { downloadWebExport, downloadWebFile } from "./web-download";
import { createProjectArchives } from "./project-archives";

declare global {
  interface Window {
    __RENOVEL_MODEL_REASONING__?: string;
    __RENOVEL_MODEL_REASONING_CATALOG__?: unknown[];
  }
}

/**
 * Compatibility boundary for the novel workbench bundle.
 *
 * The workbench bundle remains an isolated asset in `public/workbench`; this
 * adapter translates its old Tauri command DTOs to reNovel's HTTP contracts,
 * including an explicit provider protocol. It never evaluates imported prompt
 * text and never returns a credential value to the bundle.
 */

type RequestJson = <T>(url: string, init?: RequestInit) => Promise<T>;
type AuthFetch = (url: string, init?: RequestInit) => Promise<Response>;

type LegacyResult = { success: boolean; data?: unknown; error?: { message: string; code?: string } };
type VirtualFile = { name: string; bytes: Uint8Array };
type StoredSource = { draftId: string; sourceId: string; sourceRevision: number; displayName: string; splitRevision?: number; preview?: Record<string, unknown>; previewOptions?: Record<string, unknown> };
type GlobalDefaults = {
  imageModelId?: string;
  videoModelId?: string;
  videoPromptTemplateId?: string;
  illustrationPromptModelId?: string;
  visionModelId?: string;
  illustrationPromptTemplateId?: string;
  summaryModelId?: string;
  rewriteModelId?: string;
  summaryTemplateId?: string;
  rewriteTemplateId?: string;
};
type LegacyTemplate = {
  id: string;
  name: string;
  isDefault: boolean;
  identifyTemplate: string;
  breakthroughTemplate: string;
  breakthroughTemplateAfter: string;
  rewriteTemplate: string;
  summaryTemplate: string;
  currentRevision: number;
  documentAvailable?: boolean;
};

const SAFE_COMMON_PROMPT = `请在不改变事实、人物关系、时间线和叙事视角的前提下润色章节。只补充与上下文一致的细节、动作、环境和情绪，保持原文语言风格。只输出改写后的正文，不要解释过程。`;
const SAFE_SYSTEM_PROMPT = `你是中文小说编辑。依据输入的原文和规则完成可追溯的摘要、场景识别或文学性润色。不得编造原文没有的事实，不得输出分析过程或 Markdown。`;

function id(): string {
  return createRequestId();
}

function record(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

/**
 * Serialize a JSON-shaped value independently of object insertion order.
 * Workspace DTOs come from more than one host (the desktop server, the
 * Android bridge and older compatibility adapters), so a structural resume
 * key must describe the value rather than the order in which a host emitted
 * its fields.
 */
function stableJson(value: unknown): string {
  if (value === null || typeof value !== "object") return JSON.stringify(value);
  if (Array.isArray(value)) return `[${value.map(stableJson).join(",")}]`;
  const item = record(value);
  return `{${Object.keys(item).sort().map((key) => `${JSON.stringify(key)}:${stableJson(item[key])}`).join(",")}}`;
}

/**
 * Identification payloads have existed in two wire shapes.  New summary
 * revisions store `{ scenes: [...] }`, while older workbench revisions may
 * return an array of `{ rewriteSuggestion: { markers: [...] } }` entries.
 * Normalize both shapes before the legacy bundle reads the chapter so every
 * identified scene remains visible after a rewrite is published.
 */
function normalizeRewriteReason(value: unknown): Record<string, unknown> {
  const parsed = typeof value === "string" ? parseJson(value) : value;
  const root = record(parsed);
  const candidates: Record<string, unknown>[] = [];
  const collect = (raw: unknown): void => {
    const item = typeof raw === "string" ? parseJson(raw) : record(raw);
    const suggestion = item.rewriteSuggestion ?? item.rewrite_suggestion;
    if (suggestion !== undefined) {
      if (Array.isArray(suggestion)) suggestion.forEach(collect);
      else collect(suggestion);
      return;
    }
    candidates.push(item);
  };
  if (Array.isArray(parsed)) parsed.forEach(collect);
  else collect(root);
  const markerSources = candidates.flatMap((item) => {
    if (Array.isArray(item.markers)) return item.markers;
    if (Array.isArray(item.scenes)) return item.scenes;
    return [];
  });
  const markers: unknown[] = [];
  const seen = new Set<string>();
  for (const marker of markerSources) {
    const key = JSON.stringify(marker);
    if (seen.has(key)) continue;
    seen.add(key);
    markers.push(marker);
  }
  if (markers.length === 0) return root;
  const categoryMap: Record<string, string> = {};
  const categories = new Set<string>();
  for (const candidate of candidates) {
    const map = record(candidate.categoryMap ?? candidate.category_map);
    for (const [categoryId, name] of Object.entries(map)) {
      if (typeof name === "string" && name.trim()) categoryMap[categoryId] = name;
    }
    if (Array.isArray(candidate.categories)) {
      candidate.categories.forEach((category) => {
        const categoryId = categoryEntryId(category) || stringValue(category).trim();
        if (categoryId) categories.add(categoryId);
      });
    }
  }
  for (const marker of markers) {
    const item = record(marker);
    const source = record(item.source);
    const categoryId = stringValue(
      source.categoryId ?? source.category_id ?? item.categoryId ?? item.category_id,
    ).trim();
    if (categoryId) categories.add(categoryId);
    const categoryName = categoryEntryName(item);
    if (categoryId && categoryName && !categoryMap[categoryId]) categoryMap[categoryId] = categoryName;
  }
  return {
    ...root,
    type: stringValue(root.type, "scene_identification"),
    scenes: markers,
    markers,
    ...(categories.size ? { categories: [...categories] } : {}),
    ...(Object.keys(categoryMap).length ? { categoryMap } : {}),
  };
}

function stringValue(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value : fallback;
}

function categoryEntryId(value: unknown): string {
  const item = record(value);
  const raw = item.id ?? item.categoryId ?? item.category_id;
  return (typeof raw === "string" ? raw : typeof raw === "number" ? String(raw) : "").trim();
}

function categoryEntryName(value: unknown, fallback = ""): string {
  const item = record(value);
  const raw = item.name ?? item.categoryName ?? item.category_name ?? item.label ?? item.displayName ?? item.display_name;
  return stringValue(raw, fallback).trim();
}

function categoryEntries(value: unknown): Record<string, unknown>[] {
  if (Array.isArray(value)) return value.map((raw) => {
    if (typeof raw === "string") return { id: raw.trim(), name: raw.trim() };
    return record(raw);
  }).filter((item) => Boolean(categoryEntryId(item) || categoryEntryName(item)));
  const map = record(value);
  return Object.entries(map).map(([id, raw]) => {
    const item = record(raw);
    const name = typeof raw === "string" ? raw.trim() : categoryEntryName(item);
    return {
      ...item,
      ...(categoryEntryId(item) ? {} : { id }),
      ...(categoryEntryName(item) || !name ? {} : { name }),
    };
  }).filter((item) => Boolean(categoryEntryId(item) || categoryEntryName(item)));
}

// Presentation only: persisted scene IDs and execution documents remain intact.
function webChapterCategoryLabels(chapter: Record<string, unknown>, config: Record<string, unknown>): Record<string, unknown> {
  const reason = normalizeRewriteReason(chapter.rewriteReason ?? chapter.rewrite_reason);
  const names = { ...record(config.categoryMap ?? config.category_map) };
  for (const category of categoryEntries(config.categories)) {
    const id = categoryEntryId(category);
    const name = categoryEntryName(category);
    if (id && name && name !== id) names[id] = name;
  }
  const historicalNames = record(reason.categoryMap ?? reason.category_map);
  const resolveName = (id: string, explicit: string): string => {
    const historical = stringValue(historicalNames[id]).trim();
    const configured = stringValue(names[id]).trim();
    return (explicit && explicit !== id ? explicit : "")
      || (historical && historical !== id ? historical : "")
      || (configured && configured !== id ? configured : "")
      || "未匹配分类";
  };
  const scenes = (Array.isArray(reason.scenes) ? reason.scenes : []).map((raw) => {
    const scene = record(raw);
    const source = record(scene.source);
    const id = stringValue(source.categoryId ?? source.category_id ?? scene.categoryId ?? scene.category_id).trim();
    return { ...scene, categoryName: resolveName(id, categoryEntryName(scene)) };
  });
  const counts = chapter.sceneCategoryCounts;
  return {
    ...chapter,
    rewriteReason: scenes.length ? {
      ...reason, scenes, markers: scenes,
    } : reason,
    ...(Array.isArray(counts) ? { sceneCategoryCounts: counts.map((raw) => {
      const entry = record(raw);
      return { ...entry, categoryName: resolveName(categoryEntryId(entry), categoryEntryName(entry)) };
    }) } : {}),
  };
}

export type ProcessingMode = "semi_automatic" | "automatic";

/**
 * Normalize the two processing-mode vocabularies used by the modern wizard
 * and the bundled legacy Android workbench. The legacy wizard submits
 * `defaultMode` as `auto` or `semi-auto`, while the HTTP wizard persists
 * `mode` as `automatic` or `semi_automatic`.
 */
export function normalizeProcessingMode(value: unknown, fallback: ProcessingMode = "semi_automatic"): ProcessingMode {
  const mode = stringValue(value).trim().toLowerCase().replace(/-/g, "_");
  if (mode === "automatic" || mode === "auto") return "automatic";
  if (mode === "semi_automatic" || mode === "semi_auto" || mode === "semiautomatic") return "semi_automatic";
  return fallback;
}

type ExportFormat = "txt" | "epub";

function normalizeExportFormat(value: unknown, fallback: ExportFormat = "txt"): ExportFormat {
  return String(value ?? "").trim().toLowerCase() === "epub" ? "epub" : fallback;
}

function numberValue(value: unknown, fallback = 0): number {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

/**
 * Build a sync transport request with one authoritative authentication path.
 * A trusted grant is short lived and already binds the peer endpoint, so old
 * pairing fields must not be replayed after a refresh or endpoint change.
 */
function syncTransportPayload(value: Record<string, unknown>, includePlan = false): Record<string, unknown> {
  const grantId = stringValue(value.grantId).trim();
  const payload: Record<string, unknown> = {
    peerDeviceId: stringValue(value.peerDeviceId).trim() || undefined,
    grantId: grantId || undefined,
    direction: stringValue(value.direction) || "send_to_peer",
    scopes: Array.isArray(value.scopes) ? value.scopes : [],
  };
  if (!grantId) {
    payload.address = stringValue(value.address).trim() || undefined;
    payload.port = numberValue(value.port) || undefined;
    payload.code = stringValue(value.code).trim() || undefined;
  }
  if (includePlan) payload.plan = value.plan;
  return payload;
}

function retryDelayMsFromConfig(config: Record<string, unknown>, fallbackSeconds = 5): number {
  const raw = config.retryDelaySeconds ?? config.retry_delay_seconds ?? config.retryDelay;
  const seconds = typeof raw === "number" && Number.isFinite(raw) ? raw : fallbackSeconds;
  return Math.round(Math.max(0, Math.min(3_600, seconds)) * 1_000);
}

// A published rewrite body is a usable checkpoint even when its measured
// growth is below the requested target. `too_short` is a quality warning that
// may be repaired explicitly; it is not a technical failure and must not
// consume the automatic retry budget.
const USABLE_REWRITE_QUALITY = new Set(["passed", "too_short", "too_long", "no_scene_skipped", "skipped_no_scene"]);
const REJECTED_REWRITE_QUALITY = new Set(["structural_invalid", "policy_blocked", "review_required", "rejected"]);

function chapterNeedsRewrite(chapter: Record<string, unknown>): boolean {
  if (typeof chapter.needsRewrite === "boolean") return chapter.needsRewrite;
  if (typeof chapter.needs_rewrite === "boolean") return chapter.needs_rewrite;
  const reason = normalizeRewriteReason(chapter.rewriteReason ?? chapter.rewrite_reason);
  const scenes = reason.scenes;
  return Array.isArray(scenes) && scenes.length > 0;
}

function chapterHasResumableRewrite(chapter: Record<string, unknown>): boolean {
  const original = stringValue(chapter.text);
  const rewrite = record(chapter.currentRewrite ?? chapter.current_rewrite);
  const rewritten = stringValue(rewrite.text);
  const rewriteTextAvailable = Boolean(
    rewrite.textAvailable
      ?? rewrite.text_available
      ?? chapter.rewriteTextAvailable
      ?? chapter.rewrite_text_available,
  ) || Boolean(rewritten);
  const qualityStatus = stringValue(rewrite.qualityStatus ?? rewrite.quality_status).toLowerCase();
  const rewriteStatus = stringValue(rewrite.status).toLowerCase();
  // A settings change can mark the quality assessment as based on an older
  // configuration while retaining the atomically published chapter revision.
  // That revision remains a completed checkpoint until the user explicitly
  // retries the chapter with the new configuration.
  const retainedPublishedRewrite = rewriteStatus === "current"
    && !REJECTED_REWRITE_QUALITY.has(qualityStatus);
  return Boolean(rewriteTextAvailable && (
    USABLE_REWRITE_QUALITY.has(qualityStatus)
    || retainedPublishedRewrite
  ));
}

function chapterRewriteIsUsable(chapter: Record<string, unknown>): boolean {
  if (!chapterNeedsRewrite(chapter)) return true;
  return chapterHasResumableRewrite(chapter);
}

function chapterRewriteIsTerminalFallback(chapter: Record<string, unknown>): boolean {
  const rewrite = record(chapter.currentRewrite ?? chapter.current_rewrite);
  const qualityStatus = stringValue(rewrite.qualityStatus ?? rewrite.quality_status).toLowerCase();
  const qualityConfigChanged = Boolean(rewrite.qualityConfigChanged ?? rewrite.quality_config_changed);
  const status = stringValue(rewrite.status).toLowerCase();
  const hasPublishedText = Boolean(
    rewrite.textAvailable
      ?? rewrite.text_available
      ?? chapter.rewriteTextAvailable
      ?? chapter.rewrite_text_available
      ?? stringValue(rewrite.text).trim(),
  );
  const retainedPublishedRewrite = hasPublishedText
    && (qualityConfigChanged || USABLE_REWRITE_QUALITY.has(qualityStatus));
  return ["failed", "error", "cancelled", "stale"].includes(status)
    && !retainedPublishedRewrite;
}

function workspaceRewriteIsReady(workspace: Record<string, unknown>, skippedChapterIds: ReadonlySet<string> = summarySkipChapterIdsFromWorkspace(workspace)): boolean {
  const chapters = (Array.isArray(workspace.chapters) ? workspace.chapters : []).map(record);
  return chapters.every((chapter) => skippedChapterIds.has(stringValue(chapter.id))
    || chapterRewriteIsUsable(chapter)
    || chapterRewriteIsTerminalFallback(chapter));
}

type RewriteAllocationBudget = { windowId: string; targetDelta: number };
type RewriteAllocationGroup = { windowIds: string[]; budgets: RewriteAllocationBudget[] };

function defaultRewriteAllocation(plan: Record<string, unknown>, windows: Record<string, unknown>[]): RewriteAllocationGroup[] {
  return windows.map((window) => {
    const windowId = stringValue(window.windowId);
    return { windowIds: [windowId], budgets: [{ windowId, targetDelta: numberValue(window.targetDelta, numberValue(plan.totalTargetDelta ?? plan.targetDelta, 0)) }] };
  });
}

/** Validate the provider's grouping result against the source-bound plan. */
function parseRewriteAllocation(plan: Record<string, unknown>, windows: Record<string, unknown>[], payload: unknown): RewriteAllocationGroup[] {
  const rawGroups = record(payload).groups;
  if (!Array.isArray(rawGroups) || rawGroups.length === 0) throw new Error("场景字数规划响应为空");
  const known = new Map(windows.map((window) => [stringValue(window.windowId), window]));
  const seen = new Set<string>();
  const groups = rawGroups.map((raw, index) => {
    const item = record(raw);
    const ids = Array.isArray(item.windowIds) ? item.windowIds.map((value) => stringValue(value)).filter(Boolean) : [];
    const rawBudgets = Array.isArray(item.budgets) ? item.budgets.map(record) : [];
    if (!ids.length || rawBudgets.length !== ids.length) throw new Error(`场景字数规划第 ${index + 1} 组窗口与预算数量不一致`);
    const local = new Set<string>();
    rawBudgets.forEach((budget) => {
      const windowId = stringValue(budget.windowId);
      const targetDelta = numberValue(budget.targetDelta, -1);
      if (!known.has(windowId) || local.has(windowId) || seen.has(windowId)) throw new Error(`场景字数规划包含重复或未知窗口：${windowId}`);
      if (!Number.isInteger(targetDelta) || targetDelta < 0) throw new Error(`场景字数规划窗口 ${windowId} 的预算无效`);
      local.add(windowId); seen.add(windowId);
    });
    const budgets = rawBudgets.map((budget) => ({ windowId: stringValue(budget.windowId), targetDelta: numberValue(budget.targetDelta, -1) }));
    if (local.size !== ids.length || ids.some((windowId) => !local.has(windowId))) throw new Error(`场景字数规划第 ${index + 1} 组未覆盖自身窗口`);
    return { windowIds: ids, budgets };
  });
  if (seen.size !== windows.length) throw new Error("场景字数规划没有覆盖全部已批准窗口");
  const target = numberValue(plan.totalTargetDelta ?? plan.targetDelta, 0);
  const total = groups.flatMap((group) => group.budgets).reduce((sum, budget) => sum + budget.targetDelta, 0);
  if (total !== target) throw new Error(`最终场景预算 ${total} 与章节预算 ${target} 不一致`);
  return groups;
}

function normalizeRewriteAllocationMode(value: unknown): "proportional" | "model" {
  return value === "model" ? "model" : "proportional";
}

function rewriteBudgetMatches(plan: Record<string, unknown>, target: number, minimum: number, maximum: number, allocationMode: "proportional" | "model"): boolean {
  const budget = record(plan.budget);
  const storedMode = budget.allocationMode === undefined ? "model" : budget.allocationMode;
  return budget.version === 3 && budget.requestedTargetDelta === target && budget.minSceneExpansionCharacters === minimum && budget.maxSceneExpansionCharacters === maximum && storedMode === allocationMode;
}

function readFinalRewritePlan(initial: Record<string, unknown>, payload: unknown, target: number, minimum: number, maximum: number, allocationMode: "proportional" | "model"): Record<string, unknown> {
  const plan = record(record(payload).plan);
  if (!rewriteBudgetMatches(plan, target, minimum, maximum, allocationMode)) throw new Error("字数分配缺少有效的最终预算，请更新服务端后重试");
  const initialWindows = new Map((Array.isArray(initial.windows) ? initial.windows : []).map(record).map((window) => [stringValue(window.windowId), window]));
  const windows = (Array.isArray(plan.windows) ? plan.windows : []).map(record);
  if (windows.length !== initialWindows.size || windows.some((window) => {
    const original = initialWindows.get(stringValue(window.windowId));
    return !original || window.expectedOriginalHash !== original.expectedOriginalHash || window.startByte !== original.startByte || window.endByte !== original.endByte;
  })) throw new Error("字数分配改变了原文场景范围");
  parseRewriteAllocation(plan, windows, payload);
  return plan;
}

function utf8RangeText(text: string, startValue: unknown, endValue: unknown): string {
  const start = numberValue(startValue, -1);
  const end = numberValue(endValue, -1);
  if (start < 0 || end <= start) return "";
  try {
    const bytes = new TextEncoder().encode(text);
    if (end > bytes.length) return "";
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes.slice(start, end));
  } catch {
    return "";
  }
}

function jsonString(value: unknown, fallback: unknown): string {
  try { return JSON.stringify(value ?? fallback); } catch { return JSON.stringify(fallback); }
}

function parseJson(value: unknown): Record<string, unknown> {
  if (typeof value !== "string") return record(value);
  try { return record(JSON.parse(value)); } catch { return {}; }
}

function globalDefaultsFromConfig(value: unknown): GlobalDefaults {
  const config = record(value);
  const provider = parseJson(config.providerJson ?? config.provider_json);
  const defaults = record(provider.defaults ?? provider.defaultConfig ?? provider.default_config);
  const models = record(defaults.models ?? defaults.model);
  const templates = record(defaults.templates ?? defaults.template);
  return {
    ...(stringValue(defaults.videoModelId).trim() ? { videoModelId: stringValue(defaults.videoModelId).trim() } : {}),
    ...(stringValue(defaults.videoPromptTemplateId).trim() ? { videoPromptTemplateId: stringValue(defaults.videoPromptTemplateId).trim() } : {}),
    ...(stringValue(defaults.imageModelId).trim() ? { imageModelId: stringValue(defaults.imageModelId).trim() } : {}),
    ...(stringValue(defaults.illustrationPromptModelId).trim() ? { illustrationPromptModelId: stringValue(defaults.illustrationPromptModelId).trim() } : {}),
    ...(stringValue(defaults.visionModelId).trim() ? { visionModelId: stringValue(defaults.visionModelId).trim() } : {}),
    ...(stringValue(defaults.illustrationPromptTemplateId).trim() ? { illustrationPromptTemplateId: stringValue(defaults.illustrationPromptTemplateId).trim() } : {}),
    summaryModelId: stringValue(defaults.summaryModelId ?? defaults.summary_model_id ?? models.summaryModelId ?? models.summary_model_id).trim() || undefined,
    rewriteModelId: stringValue(defaults.rewriteModelId ?? defaults.rewrite_model_id ?? models.rewriteModelId ?? models.rewrite_model_id).trim() || undefined,
    summaryTemplateId: stringValue(defaults.summaryTemplateId ?? defaults.summary_template_id ?? templates.summaryTemplateId ?? templates.summary_template_id).trim() || undefined,
    rewriteTemplateId: stringValue(defaults.rewriteTemplateId ?? defaults.rewrite_template_id ?? templates.rewriteTemplateId ?? templates.rewrite_template_id).trim() || undefined,
  };
}

type ModelProtocol = "openai_chat_completions" | "openai_responses" | "anthropic_messages" | "openai_images" | "linseek_queue";

function normalizeModelProtocol(value: unknown, provider: unknown): ModelProtocol {
  const protocol = stringValue(value).trim().toLowerCase().replace(/-/g, "_");
  if (protocol === "linseek_queue" || provider === "linseek_video") return "linseek_queue";
  if (protocol === "openai_images" || provider === "custom_image") return "openai_images";
  if (protocol === "anthropic_messages" || protocol === "anthropic") return "anthropic_messages";
  if (protocol === "openai_responses" || protocol === "responses") return "openai_responses";
  if (protocol === "openai_chat_completions" || protocol === "chat_completions") return "openai_chat_completions";
  const providerName = stringValue(provider).trim().toLowerCase().replace(/-/g, "_");
  if (providerName === "anthropic" || providerName === "anthropic_messages") return "anthropic_messages";
  if (providerName === "openai_responses" || providerName === "responses") return "openai_responses";
  return "openai_chat_completions";
}

function hasInlineApiKey(config: Record<string, unknown>): boolean {
  const apiKey = stringValue(config.apiKey).trim();
  return Boolean(apiKey && !apiKey.includes("•") && !apiKey.includes("*"));
}

function result(data: unknown): LegacyResult {
  return { success: true, data };
}

function failure(error: unknown, code?: string): LegacyResult {
  const message = error instanceof Error ? error.message : typeof error === "string" ? error : "操作失败";
  return { success: false, error: { message, ...(code ? { code } : {}) } };
}

function baseTemplate(name: string, templateId = id()): Record<string, unknown> {
  return {
    schemaVersion: 2,
    id: templateId,
    name,
    revision: 1,
    systemPrompt: SAFE_SYSTEM_PROMPT,
    systemPromptAfter: "",
    summaryPrompt: DEFAULT_SUMMARY_PROMPT,
    identification: {
      categories: [{
        id: "literary_scene",
        name: "叙事场景",
        conditions: "出现完整动作、环境或人物互动段落时标记；只引用原文连续范围。",
        enabled: true,
        order: 0,
      }],
    },
    rewriting: { commonPrompt: SAFE_COMMON_PROMPT, categoryPrompts: { literary_scene: SAFE_COMMON_PROMPT } },
  };
}

function legacyTemplate(document: Record<string, unknown>, metadata?: Record<string, unknown>): LegacyTemplate {
  const identification = record(document.identification);
  const rewriting = record(document.rewriting);
  const categories = categoryEntries(identification.categories);
  const categoryPrompts = record(rewriting.categoryPrompts ?? rewriting.category_prompts);
  return {
    id: stringValue(metadata?.id, stringValue(document.id, id())),
    name: stringValue(document.name, stringValue(metadata?.name, "未命名模板")),
    isDefault: Boolean(metadata?.isDefault ?? metadata?.is_default),
    identifyTemplate: jsonString({ categories }, { categories: [] }),
    breakthroughTemplate: stringValue(document.systemPrompt, ""),
    breakthroughTemplateAfter: stringValue(document.systemPromptAfter, ""),
    rewriteTemplate: jsonString({ commonPrompt: stringValue(rewriting.commonPrompt, ""), categoryPrompts }, { commonPrompt: "", categoryPrompts: {} }),
    summaryTemplate: stringValue(document.summaryPrompt, ""),
    currentRevision: numberValue(document.revision, numberValue(metadata?.currentRevision ?? metadata?.current_revision, 1)),
  };
}

function legacyTemplateFallback(metadata: Record<string, unknown>): LegacyTemplate {
  // Preserve catalog identity without inventing replacement prompt content.
  // The row stays deletable, while reading or saving still reports the fault.
  return {
    id: stringValue(metadata.id),
    name: stringValue(metadata.name, "未命名模板"),
    isDefault: Boolean(metadata.isDefault ?? metadata.is_default),
    identifyTemplate: "",
    breakthroughTemplate: "",
    breakthroughTemplateAfter: "",
    rewriteTemplate: "",
    summaryTemplate: "",
    currentRevision: numberValue(metadata.currentRevision ?? metadata.current_revision, 1),
    documentAvailable: false,
  };
}

function templateDocument(template: LegacyTemplate, data?: Record<string, unknown>): Record<string, unknown> {
  const identify = parseJson(data?.identifyTemplate ?? data?.identifyPrompt ?? template.identifyTemplate);
  const rewrite = parseJson(data?.rewriteTemplate ?? data?.rewritePrompt ?? template.rewriteTemplate);
  return {
    schemaVersion: 2,
    id: template.id,
    name: stringValue(data?.name, template.name),
    revision: template.currentRevision,
    systemPrompt: stringValue(data?.breakthroughTemplate ?? data?.breakthroughPrompt, template.breakthroughTemplate),
    systemPromptAfter: stringValue(data?.breakthroughTemplateAfter ?? data?.breakthroughPromptAfter ?? data?.systemPromptAfter, template.breakthroughTemplateAfter),
    summaryPrompt: stringValue(data?.summaryTemplate ?? data?.summaryPrompt, template.summaryTemplate),
    identification: { categories: categoryEntries(identify.categories) },
    rewriting: {
      commonPrompt: stringValue(rewrite.commonPrompt, SAFE_COMMON_PROMPT),
      categoryPrompts: record(rewrite.categoryPrompts ?? rewrite.category_prompts),
    },
  };
}

function customPromptsFromDocument(document: Record<string, unknown>): Record<string, string> {
  const template = legacyTemplate(document);
  return {
    identifyPrompt: template.identifyTemplate,
    breakthroughPrompt: template.breakthroughTemplate,
    breakthroughPromptAfter: template.breakthroughTemplateAfter,
    rewritePrompt: template.rewriteTemplate,
  };
}

type ProjectSettingsResponse = {
  settings: {
    revision: number;
    baseJson: string;
    aiJson: string;
    strategyJson: string;
    configJson: string;
  };
};

async function readProjectSettings(
  requestJson: RequestJson,
  projectId: string,
): Promise<ProjectSettingsResponse["settings"]> {
  const payload = await requestJson<ProjectSettingsResponse>(`/api/projects/${encodeURIComponent(projectId)}/settings`);
  return payload.settings;
}

function projectProcessingMode(
  settings: ProjectSettingsResponse["settings"] | undefined,
  fallback: unknown,
): ProcessingMode {
  const fallbackMode = normalizeProcessingMode(fallback);
  if (!settings) return fallbackMode;
  const strategy = parseJson(settings.strategyJson);
  const config = parseJson(settings.configJson);
  return normalizeProcessingMode(
    strategy.processingMode
      ?? strategy.processing_mode
      ?? config.processingMode
      ?? config.processing_mode
      ?? config.mode
      ?? fallback,
    fallbackMode,
  );
}

type ProjectSettingsPatch = {
  processingMode?: ProcessingMode;
  modelId?: string;
  summaryModelId?: string;
  rewriteModelId?: string;
  summarySkipChapterIds?: string[];
  rewriteKeepOriginalChapterIds?: string[];
  templateId?: string;
  templateRevision?: number;
  summaryTemplateId?: string;
  summaryTemplateRevision?: number;
  rewriteTemplateId?: string;
  rewriteTemplateRevision?: number;
  /**
   * The legacy bundled workbench sometimes sends a modelId-only project
   * update while it is merely refreshing/resetting a stage.  Once a project
   * has explicit role bindings, that compatibility field must not silently
   * overwrite the rewrite role.  A real role edit still sends one of the
   * explicit fields and bypasses this guard.
   */
  preserveExplicitRolesOnLegacyModel?: boolean;
  concurrency?: number;
  targetCharacters?: number;
  minSceneExpansionCharacters?: number;
  maxSceneExpansionCharacters?: number;
  rewriteAllocationMode?: "proportional" | "model";
  autoRetryCount?: number;
  exportFormat?: "txt" | "epub";
  templateDocument?: Record<string, unknown>;
  summaryTemplateDocument?: Record<string, unknown>;
  rewriteTemplateDocument?: Record<string, unknown>;
};

async function writeProjectSettings(
  requestJson: RequestJson,
  projectId: string,
  patch: ProjectSettingsPatch,
  knownSettings?: ProjectSettingsResponse["settings"],
): Promise<ProjectSettingsResponse["settings"]> {
  const settings = knownSettings ?? await readProjectSettings(requestJson, projectId);
  const ai = parseJson(settings.aiJson);
  const hasExplicitRoleBindings = Boolean(
    stringValue(ai.rewriteModelId ?? ai.rewrite_model_id).trim()
      || stringValue(ai.summaryModelId ?? ai.summary_model_id).trim(),
  );
  const rewriteModelId = patch.rewriteModelId
    || (!patch.preserveExplicitRolesOnLegacyModel || !hasExplicitRoleBindings ? patch.modelId : undefined);
  if (rewriteModelId) {
    const previousModelId = stringValue(ai.rewriteModelId ?? ai.rewrite_model_id ?? ai.modelId ?? ai.model_id).trim();
    ai.modelId = rewriteModelId;
    ai.rewriteModelId = rewriteModelId;
    if (previousModelId !== rewriteModelId) {
      // The rest of the binding belongs to the selected catalog record. Do
      // not let the previous model's endpoint/protocol/credential metadata
      // survive a model switch and get frozen into the next run.
      for (const key of ["modelRevision", "modelConfig", "provider", "modelName", "displayName", "credentialRef", "rewriteModelRevision", "rewriteModelConfig"]) delete ai[key];
    }
  }
  if (patch.summaryModelId) {
    const previousSummaryModelId = stringValue(ai.summaryModelId ?? ai.summary_model_id ?? ai.modelId ?? ai.model_id).trim();
    ai.summaryModelId = patch.summaryModelId;
    if (previousSummaryModelId !== patch.summaryModelId) {
      for (const key of ["summaryModelRevision", "summaryModelConfig"]) delete ai[key];
    }
  }
  const strategy = parseJson(settings.strategyJson);
  if (patch.templateDocument) strategy.templateDocument = patch.templateDocument;
  if (patch.summaryTemplateDocument) strategy.summaryTemplateDocument = patch.summaryTemplateDocument;
  if (patch.rewriteTemplateDocument) {
    strategy.rewriteTemplateDocument = patch.rewriteTemplateDocument;
    strategy.templateDocument = patch.rewriteTemplateDocument;
  }
  if (Number.isFinite(patch.concurrency)) strategy.concurrency = patch.concurrency;
  if (Number.isFinite(patch.targetCharacters)) strategy.targetCharacters = patch.targetCharacters;
  if (patch.minSceneExpansionCharacters !== undefined) strategy.minSceneExpansionCharacters = patch.minSceneExpansionCharacters;
  if (patch.maxSceneExpansionCharacters !== undefined) strategy.maxSceneExpansionCharacters = patch.maxSceneExpansionCharacters;
  if (patch.rewriteAllocationMode !== undefined) strategy.rewriteAllocationMode = normalizeRewriteAllocationMode(patch.rewriteAllocationMode);
  if (patch.processingMode !== undefined) strategy.processingMode = normalizeProcessingMode(patch.processingMode);
  if (Number.isFinite(patch.autoRetryCount)) strategy.autoRetryCount = Math.max(0, Math.min(10, Number(patch.autoRetryCount)));
  if (Array.isArray(patch.summarySkipChapterIds)) {
    strategy.summarySkipChapterIds = [...new Set(patch.summarySkipChapterIds.map((chapterId) => stringValue(chapterId).trim()).filter(Boolean))].sort();
  }
  if (patch.rewriteKeepOriginalChapterIds) strategy.rewriteKeepOriginalChapterIds = [...new Set(patch.rewriteKeepOriginalChapterIds)].sort();
  const config = parseJson(settings.configJson);
  if (patch.exportFormat === "txt" || patch.exportFormat === "epub") config.exportFormat = patch.exportFormat;
  if (patch.rewriteAllocationMode !== undefined) config.rewriteAllocationMode = normalizeRewriteAllocationMode(patch.rewriteAllocationMode);
  if (patch.processingMode !== undefined) {
    config.mode = normalizeProcessingMode(patch.processingMode);
    config.processingMode = normalizeProcessingMode(patch.processingMode);
  }
  const base = parseJson(settings.baseJson);
  if (patch.templateId?.trim()) base.templateId = patch.templateId.trim();
  if (Number.isFinite(patch.templateRevision)) base.templateRevision = patch.templateRevision;
  if (patch.rewriteTemplateId?.trim()) {
    base.rewriteTemplateId = patch.rewriteTemplateId.trim();
    base.templateId = patch.rewriteTemplateId.trim();
  }
  if (Number.isFinite(patch.rewriteTemplateRevision)) {
    base.rewriteTemplateRevision = patch.rewriteTemplateRevision;
    base.templateRevision = patch.rewriteTemplateRevision;
  }
  if (patch.summaryTemplateId?.trim()) base.summaryTemplateId = patch.summaryTemplateId.trim();
  if (Number.isFinite(patch.summaryTemplateRevision)) base.summaryTemplateRevision = patch.summaryTemplateRevision;
  const payload = await requestJson<ProjectSettingsResponse>(`/api/projects/${encodeURIComponent(projectId)}/settings`, {
    method: "PUT",
    body: JSON.stringify({
      expectedRevision: settings.revision,
      baseJson: JSON.stringify(base),
      aiJson: JSON.stringify(ai),
      strategyJson: JSON.stringify(strategy),
      configJson: JSON.stringify(config),
    }),
  });
  return payload.settings;
}

function summarySkipChapterIdsFromSettings(settings: ProjectSettingsResponse["settings"]): Set<string> {
  const strategy = parseJson(settings.strategyJson);
  const values = strategy.summarySkipChapterIds ?? strategy.summary_skip_chapter_ids;
  return new Set(Array.isArray(values) ? values.map((chapterId) => stringValue(chapterId).trim()).filter(Boolean) : []);
}

async function readSummarySkipChapterIds(
  requestJson: RequestJson,
  projectId: string,
): Promise<Set<string>> {
  return summarySkipChapterIdsFromSettings(await readProjectSettings(requestJson, projectId));
}

function sourceRevisionOf(payload: unknown): { sourceId: string; revision: number; displayName: string } {
  const outer = record(payload);
  const revision = record(outer.sourceRevision ?? outer.source_revision);
  return {
    sourceId: stringValue(revision.sourceId ?? revision.source_id ?? outer.sourceId ?? outer.source_id),
    revision: numberValue(revision.revision ?? outer.revision, 1),
    displayName: stringValue(outer.displayName ?? outer.display_name, "uploaded.txt"),
  };
}

function legacyProject(
  project: Record<string, unknown>,
  snapshot?: Record<string, unknown>,
  metadata?: Record<string, unknown>,
  settings?: ProjectSettingsResponse["settings"],
): Record<string, unknown> {
  const createdAt = numberValue(project.createdAt ?? project.created_at, Date.now());
  const updatedAt = numberValue(project.updatedAt ?? project.updated_at, createdAt);
  const frozenSnapshot = snapshot ?? {};
  // Project settings are persisted in the immutable execution snapshot. The
  // legacy project row keeps its creation-time model for compatibility, so
  // prefer the effective snapshot binding when hydrating the workbench. This
  // keeps the settings dialog aligned with the model used by the next run.
  const effectiveModelId = stringValue(frozenSnapshot.modelId ?? frozenSnapshot.model_id, stringValue(project.modelId ?? project.model_id));
  const effectiveTemplateId = stringValue(frozenSnapshot.templateId ?? frozenSnapshot.template_id);
  const effectiveTemplateRevision = numberValue(frozenSnapshot.templateRevision ?? frozenSnapshot.template_revision, 0);
  const snapshotConfig = parseJson(frozenSnapshot.configJson ?? frozenSnapshot.config_json);
  // The catalog endpoint intentionally returns a compact row. Older projects
  // may not have an immutable snapshot, so use the effective settings carried
  // by that row instead of silently treating every project as semi-automatic
  // with a single worker.
  const projectConfig = parseJson(project.configJson ?? project.config_json);
  const effectiveConfig = Object.keys(snapshotConfig).length ? snapshotConfig : projectConfig;
  const effectiveRewriteTemplateId = stringValue(effectiveConfig.rewriteTemplateId, effectiveTemplateId);
  const effectiveSummaryTemplateId = stringValue(effectiveConfig.summaryTemplateId, effectiveRewriteTemplateId);
  const effectiveRewriteTemplateRevision = numberValue(effectiveConfig.rewriteTemplateRevision, effectiveTemplateRevision);
  const effectiveSummaryTemplateRevision = numberValue(effectiveConfig.summaryTemplateRevision, effectiveRewriteTemplateRevision);
  const strategy = settings ? parseJson(settings.strategyJson) : {};
  const projectId = stringValue(project.id);
  // The legacy project dialog reads `project.customPrompts` before it asks
  // the global template catalog for a document.  A synced project keeps its
  // immutable prompt copy in project settings, so expose that copy here;
  // otherwise a missing global template blob makes the dialog render empty
  // prompt fields even though the project package contains the rules.
  const projectTemplateDocument = record(
    strategy.rewriteTemplateDocument
      ?? strategy.templateDocument
      ?? strategy.summaryTemplateDocument,
  );
  const projectCustomPrompts = Object.keys(projectTemplateDocument).length
    ? customPromptsFromDocument(projectTemplateDocument)
    : undefined;
  const settingsTargetCharacters = numberValue(
    strategy.targetCharacters ?? strategy.target_characters,
    Number.NaN,
  );
  const targetCharacters = Number.isFinite(settingsTargetCharacters)
    ? settingsTargetCharacters
    : numberValue(
        frozenSnapshot.targetCharacters ?? frozenSnapshot.target_characters,
        numberValue(project.targetCharacters ?? project.target_characters, 1000),
      );
  const concurrency = numberValue(
    frozenSnapshot.concurrency,
    numberValue(project.concurrency ?? project.maxConcurrency ?? project.max_concurrency, 1),
  );
  const processingMode = normalizeProcessingMode(
    strategy.processingMode
      ?? strategy.processing_mode
      ?? frozenSnapshot.mode
      ?? frozenSnapshot.processingMode
      ?? frozenSnapshot.processing_mode
      ?? effectiveConfig.processingMode
      ?? effectiveConfig.processing_mode
      ?? effectiveConfig.mode
      ?? project.processingMode
      ?? project.processing_mode
      ?? project.mode
      ?? project.defaultMode,
  );
  const defaultMode = processingMode === "automatic" ? "auto" : "semi-auto";
  return {
    ...project,
    id: stringValue(project.id),
    modelId: effectiveModelId,
    templateId: effectiveTemplateId || undefined,
    templateRevision: effectiveTemplateRevision || undefined,
    rewriteTemplateId: effectiveRewriteTemplateId || undefined,
    rewriteTemplateRevision: effectiveRewriteTemplateRevision || undefined,
    summaryTemplateId: effectiveSummaryTemplateId || undefined,
    summaryTemplateRevision: effectiveSummaryTemplateRevision || undefined,
    name: stringValue(project.name, "未命名项目"),
    createdAt: new Date(createdAt > 10_000_000_000 ? createdAt : createdAt * 1000).toISOString(),
    updatedAt: new Date(updatedAt > 10_000_000_000 ? updatedAt : updatedAt * 1000).toISOString(),
    status: "pending",
    // The wizard already confirms the source split before creating a project.
    // RENovel therefore opens on the first actionable stage, content summary.
    currentStage: 2,
    defaultMode,
    processingMode,
    autoRetryCount: Math.max(0, Math.min(10, numberValue(frozenSnapshot.autoRetryCount, numberValue(project.autoRetryCount ?? project.auto_retry_count, numberValue(effectiveConfig.autoRetryCount, 3))))),
    // The project list is intentionally compact and does not fetch settings
    // for every row.  The legacy dialog knows how to hydrate this marker by
    // calling get_project once it opens, so its scene categories and rewrite
    // rules come from the project's immutable settings copy instead of the
    // global template catalog.
    ...(projectCustomPrompts
      ? { customPrompts: projectCustomPrompts }
      : (projectId ? { customPromptsId: projectId } : {})),
    // The workbench UI reads these legacy names directly. Keep the
    // frozen project values visible so its quality badge and progress panel
    // use the same target that the rewrite bridge sends to the server.
    expandWordCount: targetCharacters,
    minSceneExpansionCharacters: numberValue(strategy.minSceneExpansionCharacters ?? effectiveConfig.minSceneExpansionCharacters, 150),
    maxSceneExpansionCharacters: numberValue(strategy.maxSceneExpansionCharacters ?? effectiveConfig.maxSceneExpansionCharacters, 0),
    rewriteAllocationMode: normalizeRewriteAllocationMode(strategy.rewriteAllocationMode ?? effectiveConfig.rewriteAllocationMode),
    concurrency,
    bookMetadata: metadata ?? { title: stringValue(project.name), totalChapters: 0, totalWords: 0 },
    snapshot: snapshot ?? null,
  };
}

// `succeeded_with_review` is deliberately excluded here.  It means the
// identification payload was saved but at least one source anchor could not
// be bound to the immutable chapter.  Treating it as complete lets the rewrite
// lane become the first place that discovers the bad coordinate.
const SUMMARY_SUCCESS_STATUSES = new Set(["completed", "succeeded"]);
const SUMMARY_FAILURE_STATUSES = new Set([
  "failed",
  "refused",
  "truncated",
  "empty",
  "json_error",
  "schema_error",
  "context_budget_exceeded",
  "provider_error",
  "timeout",
  "cancelled",
  "error",
]);

const TECHNICAL_REWRITE_FAILURE_STATUSES = new Set([
  "failed",
  "error",
  "cancelled",
  "stale",
]);

function rewriteSceneProgress(chapter: Record<string, unknown>): Record<string, unknown> {
  return record(chapter.rewriteScenes ?? chapter.rewrite_scenes);
}

function chapterHasDurableRewriteFailure(chapter: Record<string, unknown>): boolean {
  const scenes = rewriteSceneProgress(chapter);
  const failure = record(chapter.rewriteFailure ?? chapter.rewrite_failure);
  const failed = numberValue(scenes.failed ?? scenes.failedScenes ?? failure.failed, 0);
  if (failed > 0) return true;
  return TECHNICAL_REWRITE_FAILURE_STATUSES.has(stringValue(failure.status).toLowerCase());
}

function isTechnicalRewriteFailure(rewrite: Record<string, unknown>, chapter?: Record<string, unknown>): boolean {
  if (chapter && chapterHasDurableRewriteFailure(chapter)) return true;
  const status = stringValue(rewrite.status).toLowerCase();
  const qualityStatus = stringValue(rewrite.qualityStatus ?? rewrite.quality_status).toLowerCase();
  // Quality rejection is a completed model response. It belongs to the
  // quality-repair lane even though the legacy stage displays it as an error.
  return TECHNICAL_REWRITE_FAILURE_STATUSES.has(status) && qualityStatus !== "too_short";
}

type SummaryStageStatus = "completed" | "error" | "running" | "pending";

function toStageStatus(value: unknown): SummaryStageStatus {
  const status = stringValue(value).toLowerCase();
  if (SUMMARY_SUCCESS_STATUSES.has(status)) return "completed";
  if (SUMMARY_FAILURE_STATUSES.has(status)) return "error";
  if (["running", "processing"].includes(status)) return "running";
  return "pending";
}

function summaryField(summary: Record<string, unknown>, camelName: string): unknown {
  const snakeName = camelName.replace(/[A-Z]/g, (letter) => `_${letter.toLowerCase()}`);
  const revision = record(summary.summaryRevision ?? summary.summary_revision);
  // A workspace read model may deliberately publish `null` while recovery
  // clears a stale error. Null is authoritative here; falling through to a
  // historical revision would resurrect the old failure on the next poll.
  if (Object.prototype.hasOwnProperty.call(summary, camelName)) return summary[camelName];
  if (Object.prototype.hasOwnProperty.call(summary, snakeName)) return summary[snakeName];
  if (Object.prototype.hasOwnProperty.call(revision, camelName)) return revision[camelName];
  return revision[snakeName];
}

function hasStructuredPayload(value: unknown): boolean {
  if (typeof value === "string") {
    const parsed = parseJson(value);
    return Object.keys(parsed).length > 0;
  }
  return Object.keys(record(value)).length > 0;
}

function summaryStageStatus(summary: Record<string, unknown>, stage: "summary" | "identification"): SummaryStageStatus {
  const statusName = stage === "summary" ? "summaryStatus" : "identificationStatus";
  const payloadName = stage === "summary" ? "summaryJson" : "identificationJson";
  const status = summaryField(summary, statusName);
  if (stage === "identification" && stringValue(status).toLowerCase() === "succeeded_with_review") return "error";
  const fallbackStatus = summary.status;
  const mapped = toStageStatus(status ?? fallbackStatus);
  // A terminal task row without its stage payload is not a completed stage.
  // This protects recovery from stale/partially written read models.
  const payloadAvailableName = stage === "summary" ? "summaryPayloadAvailable" : "identificationPayloadAvailable";
  const payloadAvailable = summaryField(summary, payloadAvailableName);
  return mapped === "completed"
    && payloadAvailable !== true
    && !hasStructuredPayload(summaryField(summary, payloadName))
    ? "pending"
    : mapped;
}

type SummaryProgress = {
  chapterCount: number;
  summaryCompleted: number;
  identificationCompleted: number;
  summaryErrors: number;
  identificationErrors: number;
  // The aggregate run status can lag one polling cycle behind the chapter
  // read model. Keep an explicit phase-settled signal so a batch whose last
  // chapters have already become terminal (including failures) cannot leave
  // the legacy footer on a stale running frame.
  summarySettled: boolean;
  identificationSettled: boolean;
  summaryReady: boolean;
  identificationReady: boolean;
  nextStage: 2 | 3 | 4;
  failedChapterIds: string[];
  failureDetails: Array<{
    chapterId: string;
    chapterTitle: string;
    stage: 2 | 3;
    stageName: "内容总结" | "场景识别";
    status: string;
    errorCode?: string;
    message: string;
  }>;
};

type SummaryPhase = "all" | "summary" | "identification";

/**
 * Summary workers persist provider failures on the chapter row.  The legacy
 * workbench used to retry every error (or, when the /process request itself
 * rejected, none of them), which made transient gateway failures either waste
 * the retry budget on hard model responses or leave the footer stuck on
 * "processing".  Keep the retry policy close to the read-model contract:
 * transport/timeouts and gateway statuses are safe to retry; a refusal,
 * malformed response, authentication, or an unavailable model is not.
 */
function isRetryableSummaryFailure(failure: unknown): boolean {
  const value = record(failure);
  const text = [
    value.errorCode,
    value.error_kind,
    value.status,
    value.message,
    failure instanceof Error ? failure.message : undefined,
    typeof failure === "string" ? failure : undefined,
  ].filter((part): part is string => typeof part === "string").join(" ").toLowerCase();
  if (!text) return false;
  const hardFailureMarkers = [
    "refused",
    "empty response",
    "empty answer",
    "incomplete response",
    "context budget",
    "schema error",
    "json error",
    "evidence review",
    "source snapshot",
    "source revision",
    "split revision",
    "model not found",
    "model was not found",
    "unauthorized",
    "forbidden",
    "missing credential",
    "api key",
    "policy",
    "content_filter",
    "content filter",
    // The generic provider transport error means no response was received.
    // A transport detail that explicitly names a reset/network failure is
    // handled by the transient markers below.
    "provider transport failed",
  ];
  const transientMarkers = /timed? ?out|timeout|connection reset|network error|failed to fetch|temporarily unavailable|上游网关超时|提供商连接失败|请求连接中断|连接中断|响应体读取失败|连接建立失败/i;
  if (hardFailureMarkers.some((marker) => text.includes(marker))) {
    if (!transientMarkers.test(text)) return false;
  }
  return /provider returned http\s+(?:400|408|409|425|429|5\d{2})\b/i.test(text)
    || /http\s+5\d{2}\b/i.test(text)
    || transientMarkers.test(text);
}

function summarySkipChapterIdsFromWorkspace(workspace: Record<string, unknown>): Set<string> {
  const raw = workspace.summarySkipChapterIds ?? workspace.summary_skip_chapter_ids;
  return new Set(Array.isArray(raw) ? raw.map((chapterId) => stringValue(chapterId).trim()).filter(Boolean) : []);
}

function inspectSummaryProgress(
  workspace: Record<string, unknown>,
  skippedChapterIds: ReadonlySet<string> = summarySkipChapterIdsFromWorkspace(workspace),
): SummaryProgress {
  const chapters = Array.isArray(workspace.chapters) ? workspace.chapters.map(record) : [];
  let summaryCompleted = 0;
  let identificationCompleted = 0;
  let summaryErrors = 0;
  let identificationErrors = 0;
  const failedChapterIds: string[] = [];
  const failureDetails: SummaryProgress["failureDetails"] = [];
  for (const chapter of chapters) {
    const summary = record(chapter.summary);
    const summaryStatus = summaryStageStatus(summary, "summary");
    const identificationStatus = summaryStageStatus(summary, "identification");
    const chapterId = stringValue(chapter.id);
    const chapterTitle = stringValue(chapter.title, chapterId);
    if (chapterId && skippedChapterIds.has(chapterId)) {
      // A user-selected skip is a deliberate decision to keep this chapter's
      // original text. Treat both summary lanes as satisfied so the remaining
      // chapters can proceed into rewrite without re-running the failed task.
      summaryCompleted += 1;
      identificationCompleted += 1;
      continue;
    }
    const errorMessage = stringValue(summaryField(summary, "errorMessage"));
    const errorKind = stringValue(summaryField(summary, "errorKind"));
    if (summaryStatus === "completed") summaryCompleted += 1;
    if (identificationStatus === "completed") identificationCompleted += 1;
    if (summaryStatus === "error") summaryErrors += 1;
    if (identificationStatus === "error") identificationErrors += 1;
    const addFailure = (stage: 2 | 3, status: string): void => {
      if (chapterId && !failedChapterIds.includes(chapterId)) failedChapterIds.push(chapterId);
      failureDetails.push({
        chapterId,
        chapterTitle,
        stage,
        stageName: stage === 2 ? "内容总结" : "场景识别",
        status,
        ...(errorKind ? { errorCode: errorKind } : {}),
        message: errorMessage || `${chapterTitle}${stage === 2 ? "内容总结" : "场景识别"}未完成`,
      });
    };
    if (summaryStatus === "error") addFailure(2, summaryStatus);
    if (identificationStatus === "error") addFailure(3, identificationStatus);
  }
  const chapterCount = chapters.length;
  const summaryReady = chapterCount > 0 && summaryCompleted === chapterCount;
  const identificationReady = summaryReady && identificationCompleted === chapterCount;
  const summarySettled = chapterCount > 0 && summaryCompleted + summaryErrors === chapterCount;
  // Identification cannot settle while a summary failure still prevents its
  // prerequisite from running. Once summaries are terminal, identification
  // errors are terminal outcomes just like successful identifications.
  const identificationSettled = summarySettled
    && identificationCompleted + identificationErrors === chapterCount;
  return {
    chapterCount,
    summaryCompleted,
    identificationCompleted,
    summaryErrors,
    identificationErrors,
    summarySettled,
    identificationSettled,
    summaryReady,
    identificationReady,
    nextStage: !summaryReady ? 2 : !identificationReady ? 3 : 4,
    failedChapterIds,
    failureDetails,
  };
}

function inspectSelectedSummaryProgress(
  workspace: Record<string, unknown>,
  chapterIds: ReadonlySet<string>,
  skippedChapterIds: ReadonlySet<string> = summarySkipChapterIdsFromWorkspace(workspace),
): SummaryProgress {
  if (chapterIds.size === 0) return inspectSummaryProgress(workspace, skippedChapterIds);
  const chapters = (Array.isArray(workspace.chapters) ? workspace.chapters : [])
    .map(record)
    .filter((chapter) => chapterIds.has(stringValue(chapter.id)));
  return inspectSummaryProgress({ ...workspace, chapters }, skippedChapterIds);
}

function summaryProgressError(progress: SummaryProgress, phase: SummaryPhase = "all"): { stage: 2 | 3; message: string; chapterIds: string[]; failures: SummaryProgress["failureDetails"] } | null {
  const describeFailures = (stage: 2 | 3): string => {
    const details = progress.failureDetails.filter((failure) => failure.stage === stage);
    if (!details.length) return "";
    return `；失败章节：${details.map((failure) => `${failure.chapterTitle}（${failure.message}）`).join("、")}`;
  };
  if (!progress.summaryReady) {
    const suffix = progress.summaryErrors > 0
      ? `，其中 ${progress.summaryErrors} 章失败${describeFailures(2)}`
      : "，仍有章节未完成";
    return {
      stage: 2,
      message: `内容总结未完成：已完成 ${progress.summaryCompleted}/${progress.chapterCount} 章${suffix}`,
      chapterIds: progress.failureDetails.filter((failure) => failure.stage === 2).map((failure) => failure.chapterId).filter(Boolean),
      failures: progress.failureDetails,
    };
  }
  if (phase === "summary") return null;
  if (!progress.identificationReady) {
    const suffix = progress.identificationErrors > 0
      ? `，其中 ${progress.identificationErrors} 章失败${describeFailures(3)}`
      : "，仍有章节未完成";
    return {
      stage: 3,
      message: `场景识别未完成：已完成 ${progress.identificationCompleted}/${progress.chapterCount} 章${suffix}`,
      chapterIds: progress.failureDetails.filter((failure) => failure.stage === 3).map((failure) => failure.chapterId).filter(Boolean),
      failures: progress.failureDetails,
    };
  }
  return null;
}

function legacyChapter(
  chapter: Record<string, unknown>,
  categories: Record<string, unknown>[] = [],
  skippedChapterIds: ReadonlySet<string> = new Set(),
): Record<string, unknown> {
  const original = stringValue(chapter.text);
  const rewrite = record(chapter.currentRewrite ?? chapter.current_rewrite);
  const rewriteTextAvailable = Boolean(
    rewrite.textAvailable
      ?? rewrite.text_available
      ?? chapter.rewriteTextAvailable
      ?? chapter.rewrite_text_available,
  ) || Boolean(stringValue(rewrite.text));
  const text = stringValue(rewrite.text, original);
  const summary = record(chapter.summary);
  const summaryJson = parseJson(summaryField(summary, "summaryJson"));
  const identificationJson = parseJson(summaryField(summary, "identificationJson"));
  const summaryStatus = stringValue(summaryField(summary, "summaryStatus") ?? summary.status, "pending").toLowerCase();
  const identificationStatus = stringValue(summaryField(summary, "identificationStatus") ?? summary.status, "pending").toLowerCase();
  const summaryStage = summaryStageStatus(summary, "summary");
  const identificationStage = summaryStageStatus(summary, "identification");
  const summarySkipped = skippedChapterIds.has(stringValue(chapter.id));
  const errorMessage = stringValue(summaryField(summary, "errorMessage"));
  const errorKind = stringValue(summaryField(summary, "errorKind"));
  const stageCompleted = (status: string): boolean => status === "completed" || status === "succeeded" || status === "succeeded_with_review";
  const hasSummary = Object.keys(summaryJson).length > 0;
  const rawNeedsRewrite = chapter.needsRewrite;
  const rewriteReason = normalizeRewriteReason(chapter.rewriteReason ?? chapter.rewrite_reason);
  const hasRewriteReason = Array.isArray(rewriteReason.scenes) ? rewriteReason.scenes.length > 0 : Object.keys(rewriteReason).length > 0;
  // A fresh chapter has no rewrite decision yet. Keep the badge clear until
  // summary and scene identification have supplied an explicit decision.
  const qualityEvaluation = record(rewrite.qualityEvaluation ?? rewrite.quality_evaluation ?? rewrite.evaluation ?? rewrite.quality);
  const qualityStatus = stringValue(qualityEvaluation.status ?? rewrite.qualityStatus ?? rewrite.quality_status).toLowerCase();
  const rewriteScenes = rewriteSceneProgress(chapter);
  const rewriteFailure = record(chapter.rewriteFailure ?? chapter.rewrite_failure);
  const hasDurableRewriteFailure = chapterHasDurableRewriteFailure(chapter);
  const qualityConfigChanged = Boolean(
    qualityEvaluation.configChanged
      ?? qualityEvaluation.config_changed
      ?? rewrite.qualityConfigChanged
      ?? rewrite.quality_config_changed,
  );
  const qualityConfigChangeReason = stringValue(
    qualityEvaluation.configChangeReason
      ?? qualityEvaluation.config_change_reason
      ?? rewrite.qualityConfigChangeReason
      ?? rewrite.quality_config_change_reason,
  );
  const measuredStatus = stringValue(
    qualityEvaluation.measuredStatus
      ?? qualityEvaluation.measured_status,
    qualityStatus,
  ).toLowerCase();
  const originalCount = numberValue(
    qualityEvaluation.originalCount ?? qualityEvaluation.original_count ?? chapter.wordCount ?? chapter.word_count,
    countGraphemesNonWhitespace(original),
  );
  const resultCount = numberValue(qualityEvaluation.resultCount ?? qualityEvaluation.result_count, countGraphemesNonWhitespace(text));
  const actualDelta = numberValue(qualityEvaluation.actualDelta ?? qualityEvaluation.actual_delta ?? rewrite.actualDelta ?? rewrite.actual_delta, resultCount - originalCount);
  const targetDelta = numberValue(qualityEvaluation.targetDelta ?? qualityEvaluation.target_delta ?? rewrite.targetDelta ?? rewrite.target_delta, 0);
  const qualityMetric = stringValue(qualityEvaluation.metricVersion ?? qualityEvaluation.metric_version, qualityMetricVersion);
  const rewriteStatus = stringValue(rewrite.status).toLowerCase();
  const rewriteError = stringValue(
    rewrite.error ?? rewrite.errorInfo ?? rewrite.error_info,
    stringValue(rewriteFailure.message),
  );
  // A quality-rejected candidate is still a rewrite task that must remain in
  // the legacy queue. The bundle hides chapters without needsRewrite, so
  // deriving this only from scene identification made too-short candidates
  // disappear from the badge, statistics, and bulk retry action.
  const qualityShortfall = qualityStatus === "too_short";
  const needsRewrite = !summarySkipped && chapter.rewriteKeptOriginal !== true && (hasSummary
    ? ((typeof rawNeedsRewrite === "boolean" ? rawNeedsRewrite : hasRewriteReason)
      || qualityShortfall || hasDurableRewriteFailure)
    : ((typeof rawNeedsRewrite === "boolean" ? rawNeedsRewrite : false)
      || qualityShortfall || hasDurableRewriteFailure));
  const categoryById = new Map(
    categories
      .map((category) => [categoryEntryId(category), category] as const)
      .filter(([categoryId]) => Boolean(categoryId)),
  );
  const categoryMap = record(rewriteReason.categoryMap ?? rewriteReason.category_map);
  const scenes = Array.isArray(rewriteReason.scenes) ? rewriteReason.scenes : [];
  const markers = scenes.map((scene) => {
    const sceneRecord = record(scene);
    const source = record(sceneRecord.source);
    const categoryId = stringValue(
      source.categoryId ?? source.category_id ?? sceneRecord.categoryId ?? sceneRecord.category_id,
    ).trim();
    const category = categoryById.get(categoryId) ?? {};
    const categoryName = stringValue(
      sceneRecord.categoryName ?? sceneRecord.category_name,
      categoryEntryName(category, stringValue(categoryMap[categoryId], categoryId || "场景识别")),
    ).trim();
    const evidence = stringValue(
      source.evidence
        ?? sceneRecord.evidence
        ?? sceneRecord.expandDescription
        ?? sceneRecord.expand_description
        ?? sceneRecord.description,
      stringValue(category.conditions, "检测到需要改写的场景"),
    );
    const startByte = numberValue(sceneRecord.startByte ?? sceneRecord.start_byte, -1);
    const endByte = numberValue(sceneRecord.endByte ?? sceneRecord.end_byte, -1);
    return {
      categoryId,
      categoryName,
      expandDescription: evidence,
      source,
      startByte: startByte >= 0 ? startByte : null,
      endByte: endByte >= 0 ? endByte : null,
      startParagraphId: stringValue(source.startParagraphId ?? source.start_paragraph_id ?? sceneRecord.startParagraphId ?? sceneRecord.start_paragraph_id),
      endParagraphId: stringValue(source.endParagraphId ?? source.end_paragraph_id ?? sceneRecord.endParagraphId ?? sceneRecord.end_paragraph_id),
      highlightText: utf8RangeText(original, startByte, endByte),
      reviewRequired: Boolean(sceneRecord.reviewRequired ?? sceneRecord.review_required),
    };
  });
  const legacyRewriteReason = markers.length > 0 ? {
    type: "scene_identification",
    categories: [...new Set(markers.map((marker) => marker.categoryId).filter(Boolean))],
    categoryMap: Object.fromEntries(markers.filter((marker) => marker.categoryId).map((marker) => [marker.categoryId, marker.categoryName])),
    scenes: markers,
    markers,
  } : rewriteReason;
  const unresolvedMarkers = markers.filter((marker) => marker.reviewRequired);
  const locationError = unresolvedMarkers.length
    ? `${stringValue(chapter.title, stringValue(chapter.id))} 有 ${unresolvedMarkers.length} 个场景无法唯一匹配原文：${unresolvedMarkers.map((marker) => `${marker.categoryName}（${marker.startParagraphId || "无段落编号"} → ${marker.endParagraphId || "无段落编号"}）`).join("；")}`
    : "";
  const sceneCategoryCounts = Array.isArray(chapter.sceneCategoryCounts)
    ? chapter.sceneCategoryCounts.map((entry) => {
      const item = record(entry);
      const categoryId = stringValue(item.categoryId ?? item.category_id ?? item.id).trim();
      const category = categoryById.get(categoryId);
      const categoryName = categoryEntryName(item)
        || stringValue(categoryMap[categoryId]).trim()
        || categoryEntryName(category);
      return {
        ...item,
        ...(categoryId ? { categoryId } : {}),
        ...(categoryName ? { categoryName } : {}),
      };
    })
    : undefined;
  const stageStatus = {
    1: { status: "completed" },
    2: summarySkipped
      ? { status: "completed", ignored: true, skipReason: "summary_failed_keep_original" }
      : { status: stageCompleted(summaryStatus) && summaryStage === "completed" ? "completed" : summaryStage, ...(summaryStage === "error" && errorMessage ? { errorInfo: errorMessage, ...(errorKind ? { errorCode: errorKind } : {}) } : {}) },
    3: summarySkipped
      ? { status: "completed", ignored: true, skipReason: "summary_failed_keep_original" }
      : { status: unresolvedMarkers.length ? "error" : stageCompleted(identificationStatus) && identificationStage === "completed" ? "completed" : identificationStage, ...(locationError || identificationStage === "error" && errorMessage ? { errorInfo: locationError || errorMessage, errorCode: locationError ? "SCENE_LOCATION_REPAIR_REQUIRED" : errorKind } : {}) },
    4: {
      status: rewriteTextAvailable || text !== original ? "completed" : hasDurableRewriteFailure || ["failed", "error", "cancelled", "stale"].includes(rewriteStatus) ? "error" : "pending",
      ...(qualityStatus ? { qualityStatus } : {}),
      qualityMetricVersion: qualityMetric,
      originalCount,
      resultCount,
      actualDelta,
      targetDelta,
      ...(rewriteError ? { errorInfo: rewriteError } : {}),
    },
    5: { status: rewriteTextAvailable || text !== original ? "completed" : "pending", ...(qualityStatus ? { qualityStatus } : {}) },
  };
  return {
    ...chapter,
    id: stringValue(chapter.id),
    index: numberValue(chapter.order ?? chapter.index, 0) + 1,
    title: stringValue(chapter.title, `第 ${numberValue(chapter.order, 0) + 1} 章`),
    // Keep the legacy DTO's source count on the same versioned metric as the
    // Rust quality gate. The old `String.length` value included newlines and
    // UTF-16 code units, which made the bundle report a false deficit.
    wordCount: originalCount,
    content: original,
    originalContent: original,
    rewrittenContent: rewriteTextAvailable || text !== original ? text : null,
    qualityStatus: qualityStatus || null,
    qualityWarning: qualityShortfall,
    rewriteBudget: record(qualityEvaluation.budget),
    qualityConfigChanged,
    qualityConfigChangeReason: qualityConfigChangeReason || null,
    qualityMetricVersion: qualityMetric,
    qualityEvaluation: {
      metricVersion: qualityMetric,
      originalCount,
      resultCount,
      actualDelta,
      targetDelta,
      status: qualityStatus || "unchecked",
      measuredStatus,
      configChanged: qualityConfigChanged,
      configChangeReason: qualityConfigChangeReason || null,
    },
    rewriteStatus: rewriteStatus || null,
    rewriteScenes: Object.keys(rewriteScenes).length > 0 ? rewriteScenes : null,
    rewriteFailure: Object.keys(rewriteFailure).length > 0 ? rewriteFailure : null,
    ignored: summarySkipped || chapter.ignored === true,
    summarySkipped,
    summaryStatus,
    identificationStatus,
    summaryFailure: summaryStage === "error" ? { message: errorMessage, code: errorKind || null } : null,
    identificationFailure: identificationStage === "error" ? { message: errorMessage, code: errorKind || null } : null,
    // Keep the pending decision visible on a fresh project.  Once a summary
    // exists, this is replaced by the scene-identification decision above.
    needsRewrite,
    // StageDetailSummary in the workbench bundle treats this field as the
    // legacy JSON string and parses it before rendering plot/characters/events.
    // Keep the compatibility shape even when the server read model already
    // decoded summaryJson into an object.
    summary: Object.keys(summaryJson).length > 0 ? JSON.stringify(summaryJson) : null,
    identification: Object.keys(identificationJson).length > 0 ? identificationJson : null,
    rewriteReason: legacyRewriteReason,
    sceneCategoryCounts,
    stageStatus,
  };
}

function toSplitOptions(rules: unknown): Record<string, unknown> {
  const value = record(rules);
  const mode = stringValue(value.mode, "simple");
  // `additionalPattern` is the simple-mode hint for appendix/prologue labels.
  // The server's `custom_pattern` field means a complete custom matcher; if we
  // send the hint there, ordinary `第一章` headings are treated as one whole
  // document. Only the explicit custom-pattern field belongs in that DTO.
  const custom = mode === "custom" ? stringValue(value.customPattern, "").trim() : "";
  return {
    preset: mode === "custom" ? "custom" : "auto",
    custom_pattern: custom || null,
    max_input_bytes: 50 * 1024 * 1024,
    max_chapters: 20_000,
    max_nodes: 50_000,
    allow_short_numeric: false,
  };
}

function splitPreviewRecord(value: unknown): Record<string, unknown> {
  let current = record(value);
  for (let depth = 0; depth < 3; depth += 1) {
    const nested = current.data ?? current.preview ?? current.result;
    if (!nested || typeof nested !== "object" || Array.isArray(nested) || nested === current) break;
    current = record(nested);
  }
  return current;
}

function splitNodeKind(node: Record<string, unknown>): string {
  const raw = node.kind;
  if (typeof raw === "string") return raw.toLowerCase();
  const kindRecord = record(raw);
  const key = Object.keys(kindRecord)[0];
  return stringValue(kindRecord.type ?? kindRecord.name, key).toLowerCase();
}

function legacySplitChapters(preview: Record<string, unknown>): Record<string, unknown>[] {
  const normalized = splitPreviewRecord(preview);
  const nodes = Array.isArray(normalized.nodes) ? normalized.nodes : [];
  const chapterNodes = nodes.filter((node) => splitNodeKind(record(node)) === "chapter");
  // Older server builds serialized the enum as an object (for example
  // {kind:{Chapter:{}}}) or omitted kind for an otherwise valid chapter node.
  // Preserve the server order and still expose those nodes to the workbench UI.
  const selectedNodes = chapterNodes.length > 0 ? chapterNodes : nodes.filter((node) => {
    const item = record(node);
    return item.chapterIndex !== undefined || item.chapter_index !== undefined || typeof item.title === "string";
  });
  return selectedNodes.map((node, index) => {
    const n = record(node);
    return {
      index: index + 1,
      title: stringValue(n.title, `第 ${index + 1} 章`),
      lineNumber: numberValue(n.line_number ?? n.lineNumber, index + 1),
      wordCount: numberValue(n.word_count ?? n.wordCount, countGraphemesNonWhitespace(stringValue(n.text))),
    };
  });
}

function localChapterFallback(bytes: Uint8Array): Record<string, unknown>[] {
  const text = new TextDecoder("utf-8").decode(bytes);
  const lines = text.split(/\r?\n/);
  // This is only a compatibility path for an older workbench DTO. The Rust
  // splitter remains authoritative for source revisions and confirmations.
  const number = "[0-9０-９一二三四五六七八九十百千万零〇两廿卅壹贰叁肆伍陆柒捌玖]+";
  const chapter = `第\\s*${number}\\s*(?:章|回|话|节|幕|集)`;
  const collection = `(?:(?:短篇集|短篇|番外|外传)(?:\\s+[^\\r\\n]*?)?|(?:Another\\s+Side\\s+Story|Side\\s+Story|Extra\\s+Story)(?:\\s+[^\\r\\n]*?)?)${chapter}`;
  const special = "(?:序章|序幕|楔子|引子|尾声|终章|番外|外传)";
  const volume = `[卷部]\\s*${number}(?:\\s+[^\\r\\n]*?)?\\s+`;
  const english = "Chapter\\s+(?:\\d+|[IVXLCDM]+|One|Two|Three|Four|Five|Six|Seven|Eight|Nine|Ten)";
  const heading = new RegExp(`^\\s*\\uFEFF?(?:(?:${volume})?(?:${chapter}|${special})|${collection}|${english})(?:\\s|[：:—\\-_.、·]|$).*`, "i");
  const matches: Array<{ line: number; title: string; offset: number }> = [];
  let offset = 0;
  lines.forEach((line, lineIndex) => {
    if (heading.test(line)) matches.push({ line: lineIndex + 1, title: line.trim().replace(/^\uFEFF+/, ""), offset });
    offset += line.length + 1;
  });
  return matches.map((match, index) => ({
    index: index + 1,
    title: match.title || `第 ${index + 1} 章`,
    lineNumber: match.line,
    wordCount: Math.max(0, (matches[index + 1]?.offset ?? text.length) - match.offset),
  }));
}

type BridgeOptions = {
  requestJson: RequestJson;
  authFetch: AuthFetch;
  iframe?: () => HTMLIFrameElement | null;
};

export function createWorkbenchBridge(options: BridgeOptions) {
  const compactWebImport = !isNativeRuntime();
  // Node-based bridge tests intentionally provide a small `window` shim but
  // no DOM. Browser-only execution coordination must not make those fixtures
  // call the Web lease/activity endpoints; the real Web iframe always has a
  // document and keeps the lease path enabled.
  const webExecutionLeaseEnabled = compactWebImport && typeof document !== "undefined";
  const executionWorkspacePath = (projectId: string) => `/api/projects/${encodeURIComponent(projectId)}/workspace${compactWebImport ? "?view=execution" : ""}`;
  const networkRequest = options.requestJson;
  const readCache = createWorkbenchReadCache(options.requestJson, Date.now, !isNativeRuntime());
  const illustrationBridge = createIllustrationBridge(options.requestJson, options.authFetch);
  const catalogCoverUrls = new Map<string, { assetId: string; url: string }>();
  let readerRequestSequence = 0;
  let readerUrls = new Map<string, { projectId: string; assetId: string; url: string }>();
  options = { ...options, requestJson: readCache.read };
  const files = new Map<string, VirtualFile>();
  const pendingFiles = new Map<string, Promise<VirtualFile>>();
  let projectCatalogVersion = 0;
  let projectCatalogLoading: Promise<Record<string, unknown>[]> | null = null;
  const projectArchives = createProjectArchives(networkRequest, () => {
    projectCatalogVersion += 1;
    projectCatalogLoading = null;
    readCache.invalidate();
    webTemplateDocuments?.clear();
    emit("template-catalog-changed", { action: "import" });
  });
  const sources = new Map<string, StoredSource>();
  const sourceUploads = new Map<string, Promise<StoredSource>>();
  const splitPreviews = new Map<string, Promise<{ preview: Record<string, unknown>; options: Record<string, unknown> }>>();
  const templates = new Map<string, LegacyTemplate>();
  const webTemplateDocuments = compactWebImport ? new WebRevisionCache() : null;
  const state: { draftId: string; defaultModelId?: string; selectedTemplateId?: string; selectedSummaryTemplateId?: string; selectedRewriteTemplateId?: string; projectSources: Map<string, StoredSource> } = {
    draftId: id(),
    projectSources: new Map(),
  };
  // A wizard draft is an idempotency scope for one project creation. The
  // workbench bundle keeps this bridge alive while navigating back to the
  // project list, so a later wizard must not reuse the completed draft key.
  const completedDraftIds = new Set<string>();
  // Some legacy workbench commands carry only a chapter id. Chapter ids are
  // scoped by project in storage, so a single global id -> project mapping can
  // point at the wrong project when two books use the same chapter key. Keep
  // all candidates and prefer the currently opened project when resolving a
  // legacy command without an explicit project id.
  const chapterProjectIds = new Map<string, Set<string>>();
  let currentProjectId = "";
  const rememberChapterProject = (chapterId: string, projectId: string): void => {
    if (!chapterId || !projectId) return;
    const projects = chapterProjectIds.get(chapterId) ?? new Set<string>();
    projects.add(projectId);
    chapterProjectIds.set(chapterId, projects);
  };
  const resolveChapterProject = (chapterId: string, requestedProjectId?: string): string => {
    const explicit = stringValue(requestedProjectId).trim();
    if (explicit) return explicit;
    const candidates = chapterProjectIds.get(chapterId);
    if (currentProjectId && candidates?.has(currentProjectId)) return currentProjectId;
    if (candidates?.size === 1) return [...candidates][0];
    return "";
  };
  const chapterDetails = new Map<string, { version: string; chapter: Record<string, unknown> }>();
  const exportStatisticsLoading = new Map<string, Promise<Record<string, unknown>>>();
  const projectChapter = (projectId: string, workspace: Record<string, unknown>, raw: Record<string, unknown>, categories: Record<string, unknown>[], skipped: ReadonlySet<string>, full = false) => {
    hydrateRewriteResumeState(projectId);
    const rewrite = record(raw.currentRewrite);
    const summary = record(raw.summary);
    const version = JSON.stringify([record(workspace.source).hash, record(workspace.split).revision, raw.sourceHash, rewrite.id, rewrite.resultHash, rewrite.qualityStatus, rewrite.qualityConfigChanged, raw.needsRewrite, raw.rewriteKeptOriginal, raw.rewriteScenes, raw.rewriteFailure, summary.id, summary.revision, summary.summaryStatus, summary.identificationStatus, skipped.has(stringValue(raw.id))]);
    const key = `${projectId}:${stringValue(raw.id)}`;
    const chapter = applyRewriteOutcome(projectId, legacyChapter(raw, categories, skipped));
    const saved = chapterDetails.get(key);
    if (!full && saved?.version === version) return { ...saved.chapter, stageStatus: chapter.stageStatus };
    if (full) {
      chapterDetails.delete(key);
      while (chapterDetails.size >= 64) chapterDetails.delete(chapterDetails.keys().next().value!);
      chapterDetails.set(key, { version, chapter });
    }
    return chapter;
  };
  const projectStageOverrides = new Map<string, number>();
  const projectStatusOverrides = new Map<string, string>();
  // Stop is a generation boundary. A poll that was already in flight may
  // finish after the stop response and must not publish a stale running frame
  // over the paused state or repopulate the activity log.
  const projectCancellationFences = new Set<string>();
  // Every explicit Start/Stop advances the project execution epoch. Async
  // callbacks from a cancelled run carry their original epoch and are dropped
  // after a new run takes ownership of the project. Without this generation
  // fence, the old start command can finish after a pause/resume and publish a
  // stale pending stage, which hides Pause while the new workers are active.
  const projectExecutionEpochs = new Map<string, number>();
  const nextProjectExecutionEpoch = (projectId: string): number => {
    const next = (projectExecutionEpochs.get(projectId) ?? 0) + 1;
    projectExecutionEpochs.set(projectId, next);
    return next;
  };
  const isCurrentProjectExecution = (projectId: string, epoch: number): boolean => {
    const current = projectExecutionEpochs.get(projectId);
    return current === undefined ? epoch === 0 : current === epoch;
  };
  type RewriteExecution = {
    projectId: string;
    epoch: number;
    chapterIds?: Set<string>;
    controller: AbortController;
    cancelRequested: boolean;
    cancelledEventSent: boolean;
    planIds: Set<string>;
    automatic?: boolean;
    autoRetryCount?: number;
    maxConcurrency?: number;
    retryDelayMs?: number;
    rewriteAllocationMode?: "proportional" | "model";
    onChapterStarted?: (chapterId: string) => void;
    onChapterSettled?: (chapterId: string) => void;
    onSlotAvailable?: () => void;
    waitForSlot?: () => Promise<void>;
    pendingChapters?: Map<string, Record<string, unknown>>;
    onWorkAvailable?: () => void;
    waitForWork?: () => Promise<void>;
    acceptingWork?: boolean;
    /** Set before the worker closes its queue so late requests cannot append to a dead batch. */
    closing?: boolean;
    activeChapterIds: Set<string>;
    retryChapterIds: Set<string>;
    publishProgress?: () => void;
    pendingPriorities?: Set<string>;
    forceChapterIds?: Set<string>;
    rewritePriority?: 4 | 5 | 6;
    taskLogs?: Map<string, ActiveTaskLog>;
    /** Resolves only after the worker has released its project map entry. */
    completion?: Promise<boolean>;
    modelRequest?: <T>(
      priority: 2 | 3 | 4 | 5 | 6,
      operation: () => Promise<T>,
      onAdmitted?: () => void,
      onReleased?: () => void,
    ) => Promise<T>;
  };
  // The workbench bundle invokes commands concurrently (the stop
  // button is a second invoke while start_rewrite_stage is still awaiting the
  // provider).  Keep the run controller outside the command stack so cancel
  // can abort the in-flight HTTP request and fence any response that races
  // with the cancellation request.
  const rewriteExecutions = new Map<string, RewriteExecution>();
  type SummaryExecution = {
    projectId: string;
    epoch: number;
    runId?: string;
    phase: SummaryPhase;
    cancelRequested: boolean;
  };
  // Summary processing is owned by a server-side worker, so an in-flight
  // `/process` request cannot be aborted like a rewrite request. Keep a
  // client-side cancellation fence so the stop command releases the UI
  // immediately while the durable stop request drains the worker safely.
  const summaryExecutions = new Map<string, SummaryExecution>();
  const identificationExecutions = new Map<string, SummaryExecution>();
  // Web automatic execution is browser-owned, so a page reload can leave a
  // durable run marked `running` with no scheduler left to dispatch rewrite
  // work.  The server lease makes local and public Web tabs share one owner;
  // native hosts keep their existing in-process execution path.
  const webExecutionOwner = webExecutionLeaseEnabled ? id() : "";
  const webExecutionHeartbeats = new Map<string, ReturnType<typeof setInterval>>();
  const webExecutionLeaseRefs = new Map<string, number>();
  const webExecutionResumeCommands = new Map<string, Promise<void>>();
  const webExecutionResumeCooldown = new Map<string, number>();
  const webExecutionLeaseLost = new Set<string>();
  const requestWebExecutionLease = async (projectId: string, action: "acquire" | "heartbeat" | "release"): Promise<boolean> => {
    if (!webExecutionLeaseEnabled || !webExecutionOwner) return true;
    const response = await networkRequest<{ acquired?: boolean }>(`/api/projects/${encodeURIComponent(projectId)}/activity/lease`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ ownerId: webExecutionOwner, action }),
    });
    return response.acquired === true;
  };
  const markWebExecutionLeaseLost = (projectId: string): void => {
    webExecutionLeaseLost.add(projectId);
    const automatic = automaticExecutions.get(projectId);
    if (automatic) {
      automatic.cancelRequested = true;
      notifyManualRewriteDispatchWaiters(automatic);
    }
    const summary = summaryExecutions.get(projectId);
    if (summary) summary.cancelRequested = true;
    const identification = identificationExecutions.get(projectId);
    if (identification) identification.cancelRequested = true;
    const rewrite = rewriteExecutions.get(projectId);
    if (rewrite) rewrite.cancelRequested = true;
  };
  const startWebExecutionHeartbeat = (projectId: string): void => {
    if (!webExecutionLeaseEnabled || webExecutionHeartbeats.has(projectId)) return;
    const timer = setInterval(() => {
      void requestWebExecutionLease(projectId, "heartbeat")
        .then((active) => { if (!active) markWebExecutionLeaseLost(projectId); })
        .catch(() => markWebExecutionLeaseLost(projectId));
    }, 5_000) as ReturnType<typeof setInterval> & { unref?: () => void };
    // Browser timers must stay alive for the lease. Node-based bridge tests
    // should not keep the process open merely because a deliberately pending
    // execution is being observed.
    timer.unref?.();
    webExecutionHeartbeats.set(projectId, timer);
  };
  const stopWebExecutionHeartbeat = (projectId: string): void => {
    const timer = webExecutionHeartbeats.get(projectId);
    if (timer !== undefined) clearInterval(timer);
    webExecutionHeartbeats.delete(projectId);
  };
  const releaseWebExecutionLease = (projectId: string): void => {
    if (!webExecutionLeaseEnabled) return;
    const references = webExecutionLeaseRefs.get(projectId) ?? 0;
    if (references > 1) {
      webExecutionLeaseRefs.set(projectId, references - 1);
      return;
    }
    webExecutionLeaseRefs.delete(projectId);
    stopWebExecutionHeartbeat(projectId);
    webExecutionLeaseLost.delete(projectId);
    void requestWebExecutionLease(projectId, "release").catch(() => undefined);
  };
  // A manual chapter retry is a long-running request. Keep a small
  // project-level fence so a second click cannot submit the same chapter
  // while the first request still owns the server-side regeneration lock.
  const summaryRegenerationExecutions = new Map<string, Set<string>>();
  const summaryTerminalStatuses = new Set([
    "completed",
    "completed_with_issues",
    "succeeded",
    "succeeded_with_review",
    "failed",
    "cancelled",
  ]);
  const isTransientFetchError = (error: unknown): boolean => {
    const message = error instanceof Error ? error.message : String(error);
    const normalized = message.toLowerCase();
    return normalized.includes("failed to fetch")
      || normalized.includes("networkerror")
      || normalized.includes("network error")
      || normalized.includes("load failed")
      || normalized.includes("connection reset")
      || normalized.includes("connection refused")
      || normalized.includes("econn")
      // The native provider adapter reports a lost upstream socket as a
      // translated Chinese message. It is still a transport failure: the
      // server worker may have been admitted before the WebView received the
      // response, so the caller must keep observing the durable run.
      || normalized.includes("请求连接中断")
      || normalized.includes("连接建立失败")
      || normalized.includes("连接中断")
      || normalized.includes("provider transport failed")
      || normalized.includes("timed out")
      || normalized.includes("timeout");
  };
  const requestWithTransientRetry = async <T>(
    request: () => Promise<T>,
    attempts = 3,
  ): Promise<T> => {
    let lastError: unknown;
    for (let attempt = 0; attempt < attempts; attempt += 1) {
      try {
        return await request();
      } catch (error) {
        lastError = error;
        if (!isTransientFetchError(error) || attempt === attempts - 1) throw error;
        // Keep transient read retries sparse enough that an interrupted WebView
        // connection cannot turn one poll into a burst of requests.
        await new Promise((resolve) => setTimeout(resolve, Math.min(5_000, 500 * (2 ** attempt))));
      }
    }
    throw lastError instanceof Error ? lastError : new Error(String(lastError));
  };
  const requestUntilConnectionRecovers = async <T>(
    request: () => Promise<T>,
    shouldStop: () => boolean = () => false,
    timeoutMs = 15 * 60_000,
  ): Promise<T> => {
    const deadline = Date.now() + timeoutMs;
    let delayMs = 1_000;
    let lastError: unknown;
    while (Date.now() <= deadline && !shouldStop()) {
      try {
        return await requestWithTransientRetry(request);
      } catch (error) {
        lastError = error;
        if (!isTransientFetchError(error) || shouldStop()) throw error;
        await new Promise((resolve) => setTimeout(resolve, delayMs));
        delayMs = Math.min(10_000, Math.round(delayMs * 1.5));
      }
    }
    throw lastError instanceof Error ? lastError : new Error("连接恢复等待已超时");
  };
  const retryDelayForFailure = (
    configuredDelayMs: number,
    attempt: number,
    error?: unknown,
  ): number => {
    const message = error instanceof Error ? error.message : String(error ?? "");
    const transient = isTransientFetchError(error)
      || /连接|timeout|timed out|temporarily unavailable|503|429/i.test(message);
    if (!transient) return configuredDelayMs;
    return Math.min(120_000, Math.max(5_000, configuredDelayMs) * (2 ** Math.min(Math.max(0, attempt - 1), 4)));
  };
  const waitForProjectSettingsUnlock = async (projectId: string, timeoutMs = 30_000): Promise<boolean> => {
    let settings: ProjectSettingsResponse["settings"];
    try {
      settings = await readProjectSettings(options.requestJson, projectId);
    } catch {
      return false;
    }
    const body = JSON.stringify({
      expectedRevision: settings.revision,
      baseJson: settings.baseJson,
      aiJson: settings.aiJson,
      strategyJson: settings.strategyJson,
      configJson: settings.configJson,
    });
    const deadline = Date.now() + timeoutMs;
    while (Date.now() <= deadline) {
      try {
        const payload = await options.requestJson<{ preview?: { lock?: unknown } }>(
          `/api/projects/${encodeURIComponent(projectId)}/settings/impact`,
          { method: "POST", body },
        );
        if (!payload.preview?.lock) return true;
      } catch {
        // The stop request and the worker drain are separate requests. Keep
        // polling through transient reads; the final write re-reads the
        // settings revision before committing.
      }
      await new Promise((resolve) => setTimeout(resolve, 250));
    }
    return false;
  };
  const inspectDurablePipelineState = async (
    projectId: string,
  ): Promise<"running" | "settled" | "unknown"> => {
    try {
      const workspace = await requestWithTransientRetry(
        () => options.requestJson<Record<string, unknown>>(
          `/api/projects/${encodeURIComponent(projectId)}/workspace?summaryOnly=true`,
        ),
      );
      const project = record(workspace.project);
      const run = record(workspace.summaryRun ?? workspace.summary_run);
      const runStatus = stringValue(run.status).toLowerCase();
      if (["queued", "running", "processing", "stopping"].includes(runStatus)) {
        return "running";
      }
      // A stale project DTO can still say `running` for one refresh after the
      // summary run has published its terminal row. Prefer the run's durable
      // terminal status so a lost response does not leave Pause stuck forever.
      if (runStatus && (summaryTerminalStatuses.has(runStatus) || runStatus === "paused" || runStatus === "interrupted")) {
        return "settled";
      }
      if (stringValue(project.status).toLowerCase() === "running") return "running";
      return "settled";
    } catch {
      // A failed status read cannot prove that the worker ended. Keep the
      // visible project paused until a later refresh or an explicit Stop can
      // establish the durable state.
      return "unknown";
    }
  };
  const waitForSummaryRunToSettle = async (
    runId: string,
    projectId: string,
    timeoutMs = 30_000,
  ): Promise<string> => {
    const deadline = Date.now() + timeoutMs;
    let status = "";
    while (Date.now() <= deadline) {
      const payload = await options.requestJson<Record<string, unknown>>(`/api/summary-runs/${encodeURIComponent(runId)}`);
      const run = record(payload.run ?? payload);
      status = stringValue(run.status).toLowerCase();
      if (summaryTerminalStatuses.has(status) || status === "paused") break;
      await new Promise((resolve) => setTimeout(resolve, 250));
    }
    if (!summaryTerminalStatuses.has(status) && status !== "paused") {
      return (await waitForProjectSettingsUnlock(projectId)) ? "paused" : status;
    }
    // The durable run status can settle just before the worker guard drops.
    // Wait for the authoritative settings lock as well before allowing a
    // retry or configuration write to proceed.
    return (await waitForProjectSettingsUnlock(projectId)) ? status : "stopping";
  };
  const stopActiveSummaryRun = async (projectId: string): Promise<string> => {
    const runs = await options.requestJson<{ runs?: unknown[] }>(`/api/projects/${encodeURIComponent(projectId)}/summary-runs`);
    const run = record((runs.runs ?? []).at(-1));
    const runId = stringValue(run.id);
    const status = stringValue(run.status).toLowerCase();
    if (!runId) return status;
    if (summaryTerminalStatuses.has(status)) {
      // A worker can publish its terminal run row just before the operation
      // guard is dropped.  Treat that row as settled only after the settings
      // lock disappears; otherwise the first configuration write after Stop
      // races the guard and reports a misleading "summary is running" error.
      return (await waitForProjectSettingsUnlock(projectId)) ? status : "stopping";
    }
    const execution = summaryExecutions.get(projectId);
    if (execution) execution.cancelRequested = true;
    const identificationExecution = identificationExecutions.get(projectId);
    if (identificationExecution) identificationExecution.cancelRequested = true;
    const stopped = await options.requestJson<{ run?: unknown }>(
      `/api/summary-runs/${encodeURIComponent(runId)}/stop`,
      { method: "POST" },
    );
    const stoppedStatus = stringValue(record(stopped.run).status).toLowerCase();
    // New hosts cancel the provider transport and return a paused durable run
    // from the stop endpoint. Do not hold the UI command open for the old
    // worker-drain polling path; settings can be saved immediately now.
    if (stoppedStatus === "paused") return stoppedStatus;
    return waitForSummaryRunToSettle(runId, projectId);
  };
  const recoverProjectExecutionState = async (
    projectId: string,
    force = false,
    resetRetries = false,
  ): Promise<void> => {
    const params = new URLSearchParams();
    if (force) params.set("force", "true");
    if (resetRetries) params.set("resetRetries", "true");
    const suffix = params.toString() ? `?${params.toString()}` : "";
    await options.requestJson(
      `/api/projects/${encodeURIComponent(projectId)}/execution/recover${suffix}`,
      { method: "POST" },
    );
  };
  const persistWorkbenchStage = async (projectId: string, stage: number): Promise<void> => {
    const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?summaryOnly=true`);
    const source = record(workspace.source);
    const split = record(workspace.split);
    const sourceId = stringValue(source.id ?? source.sourceId ?? source.source_id);
    const sourceRevision = numberValue(source.revision ?? source.sourceRevision ?? source.source_revision, 0);
    const splitRevision = numberValue(split.revision ?? split.splitRevision ?? split.split_revision, 0);
    if (!sourceId || sourceRevision <= 0 || splitRevision <= 0) throw new Error("无法保存工作台阶段：项目源版本不完整");
    await options.requestJson(`/api/projects/${encodeURIComponent(projectId)}/workbench-checkpoint`, {
      method: "PUT",
      body: JSON.stringify({ sourceId, sourceRevision, splitRevision, stage }),
    });
  };
  function clearProjectRetryState(projectId: string, resetRetries = false): void {
    // A cancelled local execution may still be unwinding after the durable
    // recovery transaction fences its provider work. Remove only cancelled
    // fences so a new Start can allocate fresh retry maps without allowing an
    // old promise to block the project or consume its retry budget.
    const automaticExecution = automaticExecutions.get(projectId);
    if (automaticExecution?.cancelRequested) {
      automaticExecution.summaryRetries.clear();
      automaticExecution.identificationRetries.clear();
      automaticExecution.rewriteRetries.clear();
      automaticExecution.retrying.clear();
      automaticExecutions.delete(projectId);
    }
    const summaryExecution = summaryExecutions.get(projectId);
    if (summaryExecution?.cancelRequested) summaryExecutions.delete(projectId);
    const identificationExecution = identificationExecutions.get(projectId);
    if (identificationExecution?.cancelRequested) identificationExecutions.delete(projectId);
    const rewriteExecution = rewriteExecutions.get(projectId);
    if (rewriteExecution?.cancelRequested) rewriteExecutions.delete(projectId);
    summaryRegenerationExecutions.delete(projectId);
    if (resetRetries) {
      automaticFailureCounts.delete(projectId);
      rewriteRecoveryStages.delete(projectId);
      rewriteBatchTerminal.delete(projectId);
    }
  }
  const prepareProjectExecutionStart = async (projectId: string, resetRetries = true): Promise<void> => {
    // First remove locks that are already detached from a durable worker. If
    // a worker is still alive, request a graceful stop and wait for its
    // settings lock to disappear before fencing the remaining state.
    await recoverProjectExecutionState(projectId);
    try {
      const runs = await options.requestJson<{ runs?: unknown[] }>(`/api/projects/${encodeURIComponent(projectId)}/summary-runs`);
      const status = stringValue(record((runs.runs ?? []).at(-1)).status).toLowerCase();
      if (["queued", "running", "stopping"].includes(status)) {
        await stopActiveSummaryRun(projectId);
      }
    } catch {
      // Recovery is best-effort for older hosts; the durable endpoint below
      // remains the final fence before the new mode starts.
    }
    await recoverProjectExecutionState(projectId, true, resetRetries);
    clearProjectRetryState(projectId, resetRetries);
  };
  // A rewrite can be blocked before any provider call when the persisted scene
  // candidates still contain an unresolved source anchor.  Remember the stage
  // so the command response keeps the user on identification with a repair
  // action instead of falling through to a generic pipeline error.
  const rewriteRecoveryStages = new Map<string, 2 | 3>();
  const projectErrorOverrides = new Map<string, Record<string, unknown>>();
  // Provider failures do not create a rewrite revision, so retain the
  // chapter-level outcome for the current desktop session. This lets the
  // workbench UI keep the red failure dot and retry affordance after its
  // normal workspace refresh.
  const rewriteChapterOutcomes = new Map<string, Map<string, Record<string, unknown>>>();
  // Keep validated provider responses per scene until the chapter can be
  // published atomically. A retry then regenerates only failed scenes; the
  // source binding prevents stale output crossing a source or split revision.
  type RewriteChapterAttempt = {
    // Structural identity determines whether a plan, allocation, or scene
    // product can be resumed.  Provider model/template settings belong to
    // generationContext and must not invalidate successful scene products.
    binding: string;
    generationContext?: string;
    plan?: Record<string, unknown>;
    windows?: Record<string, unknown>[];
    allocationGroups?: RewriteAllocationGroup[];
    replacements: Map<string, string>;
    sceneGenerationContexts: Map<string, string>;
    retryCounts: Map<string, number>;
    sceneBudgets?: Map<string, number>;
  };
  type DurableRewriteCheckpoint = {
    chapterId: string;
    windowId: string;
    kind: "allocation" | "scene";
    status: string;
    retryCount: number;
    structuralFingerprint: string;
    allocation?: unknown;
    replacement?: string;
    expectedOriginalHash?: string;
    generationContext?: Record<string, unknown>;
  };
  const rewriteSceneResults = new Map<string, Map<string, RewriteChapterAttempt>>();
  const durableRewriteCheckpoints = new Map<string, Map<string, DurableRewriteCheckpoint>>();
  // Scene responses are valid source-bound work products even before the
  // chapter can be published atomically. Keep them in WebView storage so a
  // pause, route reload, or native resume can continue the failed chapter
  // without asking the provider for already successful scenes again.
  const rewriteResumeStorageHydrated = new Set<string>();
  // Automatic mode owns a second, chapter-level queue.  The rewrite worker is
  // local to the bridge, so a pause or native restart would otherwise lose the
  // order of chapters that were already admitted and rebuild it from the next
  // workspace snapshot.  Persist only chapter ids and ordering metadata; the
  // source-bound plans and scene products remain in the existing resume record.
  const automaticRewriteQueueOrder = new Map<string, string[]>();
  // Explicit chapter regeneration requests have their own FIFO lane. Keep
  // this order across a bridge restart so queued manual work is recoverable.
  const manualRewriteQueueOrder = new Map<string, string[]>();
  const rewriteResumeStorageKey = (projectId: string): string => `renovel.rewrite-resume.v1.${projectId}`;
  // Resume records contain every source-bound plan and successful scene for a
  // project. Re-serializing that growing record after every chapter makes a
  // long book quadratic in synchronous WebView work. Keep the first snapshot
  // and then checkpoint in bounded batches; the server-side per-scene
  // checkpoints remain the authoritative fine-grained recovery path.
  const rewriteResumePersistCounts = new Map<string, number>();
  const rewriteResumePersistBatchSize = 32;
  const normalizeRewriteBinding = (binding: unknown): string => {
    try {
      const parsed = typeof binding === "string" ? record(JSON.parse(binding)) : record(binding);
      // v1 stored the full execution snapshot in `binding`. Preserve only
      // the source-bound fields when reading that record so a model/template
      // switch can reuse already validated products.
      const snapshot = record(parsed.snapshot);
      const targetCharacters = numberValue(
        parsed.targetCharacters
          ?? parsed.target_characters
          ?? snapshot.targetCharacters
          ?? snapshot.target_characters,
        1000,
      );
      const scenes = Array.isArray(parsed.scenes)
        ? parsed.scenes.map(record).sort((left, right) => stableJson(left).localeCompare(stableJson(right)))
        : [];
      return stableJson({
        source: record(parsed.source),
        split: record(parsed.split),
        targetCharacters,
        minSceneExpansionCharacters: numberValue(parsed.minSceneExpansionCharacters, -1),
        maxSceneExpansionCharacters: numberValue(parsed.maxSceneExpansionCharacters, -1),
        rewriteAllocationMode: normalizeRewriteAllocationMode(parsed.rewriteAllocationMode),
        budgetVersion: numberValue(parsed.budgetVersion, 0),
        chapter: record(parsed.chapter),
        scenes,
      });
    } catch {
      return typeof binding === "string" ? binding : "";
    }
  };
  const rewriteBindingsMatch = (left: unknown, right: unknown): boolean => {
    const normalizedLeft = normalizeRewriteBinding(left);
    const normalizedRight = normalizeRewriteBinding(right);
    return Boolean(normalizedLeft) && normalizedLeft === normalizedRight;
  };
  const rewriteResumeStorage = (): Storage | null => {
    try {
      return typeof window !== "undefined" ? window.localStorage : null;
    } catch {
      return null;
    }
  };
  const hydrateAutomaticRewriteQueueOrder = (projectId: string): string[] => {
    const cached = automaticRewriteQueueOrder.get(projectId);
    if (cached) return [...cached];
    const storage = rewriteResumeStorage();
    if (!storage) {
      automaticRewriteQueueOrder.set(projectId, []);
      return [];
    }
    try {
      const parsed = record(JSON.parse(storage.getItem(rewriteResumeStorageKey(projectId)) ?? "{}"));
      const queue = [...new Set((Array.isArray(parsed.automaticRewriteQueue) ? parsed.automaticRewriteQueue : [])
        .map((chapterId) => stringValue(chapterId).trim())
        .filter(Boolean))];
      automaticRewriteQueueOrder.set(projectId, queue);
      return [...queue];
    } catch {
      automaticRewriteQueueOrder.set(projectId, []);
      return [];
    }
  };
  const persistAutomaticRewriteQueueOrder = (projectId: string, queue: string[]): void => {
    const normalized = [...new Set(queue.map((chapterId) => stringValue(chapterId).trim()).filter(Boolean))];
    automaticRewriteQueueOrder.set(projectId, normalized);
    const storage = rewriteResumeStorage();
    if (!storage) return;
    try {
      const parsed = record(JSON.parse(storage.getItem(rewriteResumeStorageKey(projectId)) ?? "{}"));
      storage.setItem(rewriteResumeStorageKey(projectId), JSON.stringify({
        ...parsed,
        version: 1,
        automaticRewriteQueue: normalized,
      }));
    } catch {
      // The in-memory queue remains authoritative until the next bridge turn.
    }
  };
  const removeAutomaticRewriteQueueChapter = (projectId: string, chapterId: string): void => {
    if (!chapterId) return;
    const current = automaticRewriteQueueOrder.get(projectId) ?? hydrateAutomaticRewriteQueueOrder(projectId);
    if (!current.includes(chapterId)) return;
    persistAutomaticRewriteQueueOrder(projectId, current.filter((id) => id !== chapterId));
  };
  const clearAutomaticRewriteQueueOrder = (projectId: string): void => {
    automaticRewriteQueueOrder.delete(projectId);
    try {
      const storage = rewriteResumeStorage();
      if (!storage) return;
      const parsed = record(JSON.parse(storage.getItem(rewriteResumeStorageKey(projectId)) ?? "{}"));
      delete parsed.automaticRewriteQueue;
      storage.setItem(rewriteResumeStorageKey(projectId), JSON.stringify(parsed));
    } catch {
      // Best effort; a later hydrate will safely discard a stale order once
      // the durable workspace shows the chapters as published.
    }
  };
  const hydrateManualRewriteQueueOrder = (projectId: string): string[] => {
    const cached = manualRewriteQueueOrder.get(projectId);
    if (cached) return [...cached];
    const storage = rewriteResumeStorage();
    if (!storage) {
      manualRewriteQueueOrder.set(projectId, []);
      return [];
    }
    try {
      const parsed = record(JSON.parse(storage.getItem(rewriteResumeStorageKey(projectId)) ?? "{}"));
      const queue = [...new Set((Array.isArray(parsed.manualRewriteQueue) ? parsed.manualRewriteQueue : [])
        .map((chapterId) => stringValue(chapterId).trim())
        .filter(Boolean))];
      manualRewriteQueueOrder.set(projectId, queue);
      return [...queue];
    } catch {
      manualRewriteQueueOrder.set(projectId, []);
      return [];
    }
  };
  const persistManualRewriteQueueOrder = (projectId: string, queue: string[]): void => {
    const normalized = [...new Set(queue.map((chapterId) => stringValue(chapterId).trim()).filter(Boolean))];
    manualRewriteQueueOrder.set(projectId, normalized);
    const storage = rewriteResumeStorage();
    if (!storage) return;
    try {
      const parsed = record(JSON.parse(storage.getItem(rewriteResumeStorageKey(projectId)) ?? "{}"));
      storage.setItem(rewriteResumeStorageKey(projectId), JSON.stringify({
        ...parsed,
        version: 1,
        manualRewriteQueue: normalized,
      }));
    } catch {
      // The in-memory queue remains authoritative until the next bridge turn.
    }
  };
  const hydrateRewriteResumeState = (projectId: string): void => {
    if (!projectId || rewriteResumeStorageHydrated.has(projectId)) return;
    rewriteResumeStorageHydrated.add(projectId);
    const storage = rewriteResumeStorage();
    if (!storage) return;
    try {
      const parsed = record(JSON.parse(storage.getItem(rewriteResumeStorageKey(projectId)) ?? "{}"));
      const attempts = new Map<string, RewriteChapterAttempt>();
      for (const raw of Array.isArray(parsed.attempts) ? parsed.attempts : []) {
        const item = record(raw);
        const chapterId = stringValue(item.chapterId);
        const binding = normalizeRewriteBinding(stringValue(item.binding ?? item.structuralBinding));
        if (!chapterId || !binding) continue;
        const replacements = new Map<string, string>();
        for (const rawReplacement of Array.isArray(item.replacements) ? item.replacements : []) {
          const pair = Array.isArray(rawReplacement) ? rawReplacement : [];
          const windowId = stringValue(pair[0]);
          const replacement = stringValue(pair[1]);
          if (windowId && replacement) replacements.set(windowId, replacement);
        }
        const sceneGenerationContexts = new Map<string, string>();
        for (const rawContext of Array.isArray(item.sceneGenerationContexts) ? item.sceneGenerationContexts : []) {
          const pair = Array.isArray(rawContext) ? rawContext : [];
          const windowId = stringValue(pair[0]);
          const context = stringValue(pair[1]);
          if (windowId && context) sceneGenerationContexts.set(windowId, context);
        }
        const retryCounts = new Map<string, number>();
        for (const rawRetry of Array.isArray(item.retryCounts) ? item.retryCounts : []) {
          const pair = Array.isArray(rawRetry) ? rawRetry : [];
          const retryKey = stringValue(pair[0]);
          const retryCount = numberValue(pair[1], 0);
          if (retryKey && retryCount > 0) retryCounts.set(retryKey, retryCount);
        }
        attempts.set(chapterId, {
          binding,
          ...(stringValue(item.generationContext) ? { generationContext: stringValue(item.generationContext) } : {}),
          ...(Object.keys(record(item.plan)).length ? { plan: record(item.plan) } : {}),
          ...(Array.isArray(item.windows) ? { windows: item.windows.map(record) } : {}),
          ...(Array.isArray(item.allocationGroups) ? { allocationGroups: item.allocationGroups.map(record) as RewriteAllocationGroup[] } : {}),
          replacements,
          sceneBudgets: new Map(Array.isArray(item.sceneBudgets) ? item.sceneBudgets as Array<[string, number]> : (Array.isArray(item.windows) ? item.windows.map(record).map((window) => [stringValue(window.windowId), numberValue(window.targetDelta, -1)] as [string, number]) : [])),
          sceneGenerationContexts,
          retryCounts,
        });
      }
      const outcomes = new Map<string, Record<string, unknown>>();
      for (const rawOutcome of Array.isArray(parsed.outcomes) ? parsed.outcomes : []) {
        const pair = Array.isArray(rawOutcome) ? rawOutcome : [];
        const chapterId = stringValue(pair[0]);
        if (chapterId) outcomes.set(chapterId, record(pair[1]));
      }
      const queue = [...new Set((Array.isArray(parsed.automaticRewriteQueue) ? parsed.automaticRewriteQueue : [])
        .map((chapterId) => stringValue(chapterId).trim())
        .filter(Boolean))];
      automaticRewriteQueueOrder.set(projectId, queue);
      const manualQueue = [...new Set((Array.isArray(parsed.manualRewriteQueue) ? parsed.manualRewriteQueue : [])
        .map((chapterId) => stringValue(chapterId).trim())
        .filter(Boolean))];
      manualRewriteQueueOrder.set(projectId, manualQueue);
      if (attempts.size) rewriteSceneResults.set(projectId, attempts);
      if (outcomes.size) rewriteChapterOutcomes.set(projectId, outcomes);
    } catch {
      // A corrupt or quota-truncated resume record must never block a fresh
      // explicit chapter rewrite.
    }
  };
  const persistRewriteResumeState = (projectId: string): void => {
    if (!projectId) return;
    const count = (rewriteResumePersistCounts.get(projectId) ?? 0) + 1;
    rewriteResumePersistCounts.set(projectId, count);
    if (count !== 1 && count % rewriteResumePersistBatchSize !== 0) return;
    persistRewriteResumeStateNow(projectId);
  };
  const persistRewriteResumeStateNow = (projectId: string): void => {
    if (!projectId) return;
    hydrateRewriteResumeState(projectId);
    const storage = rewriteResumeStorage();
    if (!storage) return;
    try {
      const attempts = [...(rewriteSceneResults.get(projectId)?.entries() ?? [])].map(([chapterId, attempt]) => ({
        chapterId,
        binding: attempt.binding,
        generationContext: attempt.generationContext,
        plan: attempt.plan,
        windows: attempt.windows,
        allocationGroups: attempt.allocationGroups,
        sceneBudgets: [...(attempt.sceneBudgets?.entries() ?? [])],
        replacements: [...attempt.replacements.entries()],
        sceneGenerationContexts: [...attempt.sceneGenerationContexts.entries()],
        retryCounts: [...attempt.retryCounts.entries()],
      }));
      const outcomes = [...(rewriteChapterOutcomes.get(projectId)?.entries() ?? [])];
      storage.setItem(rewriteResumeStorageKey(projectId), JSON.stringify({
        version: 2,
        attempts,
        outcomes,
        automaticRewriteQueue: automaticRewriteQueueOrder.get(projectId) ?? [],
        manualRewriteQueue: manualRewriteQueueOrder.get(projectId) ?? [],
      }));
    } catch {
      // The in-memory Map remains authoritative for the current run if the
      // WebView storage quota is unavailable.
    }
  };
  const flushRewriteResumeState = (projectId: string): void => {
    if (!projectId) return;
    rewriteResumePersistCounts.set(projectId, 0);
    persistRewriteResumeStateNow(projectId);
  };
  const clearPersistedRewriteResumeState = (projectId: string): void => {
    rewriteSceneResults.delete(projectId);
    rewriteChapterOutcomes.delete(projectId);
    automaticRewriteQueueOrder.delete(projectId);
    manualRewriteQueueOrder.delete(projectId);
    rewriteResumePersistCounts.delete(projectId);
    rewriteResumeStorageHydrated.add(projectId);
    try { rewriteResumeStorage()?.removeItem(rewriteResumeStorageKey(projectId)); } catch { /* best effort */ }
  };
  const clearRewriteRetryCounts = (projectId: string, chapterIds?: Set<string>): void => {
    const attempts = rewriteSceneResults.get(projectId);
    if (!attempts) return;
    let changed = false;
    for (const [chapterId, attempt] of attempts) {
      if (chapterIds && !chapterIds.has(chapterId)) continue;
      if (!attempt.retryCounts.size) continue;
      attempt.retryCounts.clear();
      changed = true;
    }
    if (changed) persistRewriteResumeState(projectId);
  };
  const rewriteFailureStatuses = new Set(["error", "failed", "cancelled", "stale"]);
  const resetRewriteFailureState = (projectId: string, chapterIds?: Set<string>): void => {
    const outcomes = rewriteChapterOutcomes.get(projectId);
    if (!outcomes) return;
    let changed = false;
    for (const [chapterId, outcome] of outcomes) {
      if (chapterIds && !chapterIds.has(chapterId)) continue;
      if (!rewriteFailureStatuses.has(stringValue(outcome.status).toLowerCase())) continue;
      const next: Record<string, unknown> = { ...outcome, status: "pending" };
      delete next.retryExhausted;
      delete next.failedWindowIds;
      delete next.retryCount;
      delete next.message;
      if (compactWebImport) { delete next.errorInfo; delete next.failedSceneCount; }
      outcomes.set(chapterId, next);
      changed = true;
    }
    if (changed) persistRewriteResumeState(projectId);
  };
  const clearDurableRewriteCheckpoints = async (
    projectId: string,
    chapterIds?: Set<string>,
    kind?: DurableRewriteCheckpoint["kind"],
  ): Promise<void> => {
    try {
      const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?view=index`);
      const source = record(workspace.source);
      const split = record(workspace.split);
      const sourceId = stringValue(source.id).trim();
      const sourceRevision = numberValue(source.revision);
      const splitRevision = numberValue(split.revision);
      if (!sourceId || !sourceRevision || !splitRevision) return;
      const targets = chapterIds?.size ? [...chapterIds] : [undefined];
      await Promise.all(targets.map(async (chapterId) => {
        const query = new URLSearchParams({
          projectId,
          sourceId,
          sourceRevision: String(sourceRevision),
          splitRevision: String(splitRevision),
        });
        if (chapterId) query.set("chapterId", chapterId);
        if (kind) query.set("kind", kind);
        await options.requestJson(`/api/rewrite/checkpoints?${query.toString()}`, { method: "DELETE" });
      }));
      const checkpoints = durableRewriteCheckpoints.get(projectId);
      if (!checkpoints) return;
      if (!kind && !chapterIds?.size) {
        durableRewriteCheckpoints.delete(projectId);
        return;
      }
      for (const [key, checkpoint] of checkpoints) {
        if (kind && checkpoint.kind !== kind) continue;
        if (chapterIds?.size && !chapterIds.has(checkpoint.chapterId)) continue;
        checkpoints.delete(key);
      }
    } catch {
      // Older hosts do not expose the optional durable checkpoint endpoint.
    }
  };
  const clearRewriteSceneProducts = (projectId: string, chapterIds?: Set<string>): void => {
    const attempts = rewriteSceneResults.get(projectId);
    if (!attempts) return;
    let changed = false;
    for (const [chapterId, attempt] of attempts) {
      if (chapterIds && !chapterIds.has(chapterId)) continue;
      if (attempt.replacements.size || attempt.sceneBudgets?.size || attempt.sceneGenerationContexts.size) {
        attempt.replacements.clear();
        attempt.sceneBudgets?.clear();
        attempt.sceneGenerationContexts.clear();
        changed = true;
      }
    }
    if (changed) persistRewriteResumeState(projectId);
  };
  const resetQualityRetryProducts = async (projectId: string, chapterIds: Set<string>): Promise<void> => {
    clearRewriteSceneProducts(projectId, chapterIds);
    await clearDurableRewriteCheckpoints(projectId, chapterIds, "scene");
  };
  // A rewrite batch is terminal after every scheduled job has settled, even
  // when one or more jobs failed or produced a too-short result.  Keep this
  // separate from the per-chapter outcome map: the former answers whether the
  // user may continue to merge, while the latter drives retry affordances.
  const rewriteBatchTerminal = new Map<string, boolean>();
  let webObservedProject = "";
  let webObservedOutcomes = new Map<string, Record<string, unknown>>();
  const resetWebRewriteActivity = async (projectId: string, chapterIds?: Set<string>): Promise<void> => {
    if (chapterIds?.size === 0) return;
    const epoch = projectExecutionEpochs.get(projectId);
    const response = await options.requestJson<{ chapterIds: string[] }>(`/api/projects/${encodeURIComponent(projectId)}/activity/retry`, {
      method: "POST", body: JSON.stringify({ ...(chapterIds ? { chapterIds: [...chapterIds] } : {}) }),
    });
    if (projectExecutionEpochs.get(projectId) !== epoch) throw new DOMException("重试已取消", "AbortError");
    const affected = new Set(response.chapterIds);
    if (webObservedProject === projectId) for (const chapterId of webObservedOutcomes.keys()) {
      if (chapterIds && !chapterIds.has(chapterId)) continue;
      affected.add(chapterId); webObservedOutcomes.delete(chapterId);
    }
    // Fence an activity GET already in flight before the reset. Other browsers
    // observe the same reset from durable metadata on their next poll.
    emit("web-rewrite-reset", { projectId, ...(chapterIds ? { chapterIds: [...chapterIds] } : {}) }, true);
    for (const chapterId of affected) emit("pipeline-chapter-status", { projectId, chapterId, stage: 4, status: "pending", errorInfo: "", message: "" }, true);
  };
  const observeWebActivity = (projectId: string, tasks: unknown[] = []): void => {
    if (!compactWebImport) return;
    const previous = projectId === webObservedProject ? webObservedOutcomes : new Map<string, Record<string, unknown>>();
    const next = new Map<string, Record<string, unknown>>();
    for (const { task, message, failedScenes } of webFailureGroups(tasks as WebTask[]).values()) {
      if (task.stage === 4 && task.chapterId) next.set(task.chapterId, { status: "error", message, errorInfo: message,
        failedSceneCount: failedScenes, chapterTitle: task.chapterTitle });
    }
    for (const raw of tasks) {
      const task = record(raw), chapterId = stringValue(task.chapterId);
      if (task.stage !== 4 || !chapterId || task.status !== "running") continue;
      next.set(chapterId, { ...next.get(chapterId), status: "running", chapterTitle: task.chapterTitle });
    }
    webObservedProject = projectId; webObservedOutcomes = next;
    for (const chapterId of new Set([...previous.keys(), ...next.keys()])) {
      const outcome = next.get(chapterId);
      if (JSON.stringify(previous.get(chapterId)) === JSON.stringify(outcome)) continue;
      emit("pipeline-chapter-status", { projectId, chapterId, stage: 4, status: outcome?.status ?? "pending", ...outcome }, true);
    }
  };
  const applyRewriteOutcome = (projectId: string, chapter: Record<string, unknown>): Record<string, unknown> => {
    const chapterId = stringValue(chapter.id);
    const local = rewriteChapterOutcomes.get(projectId)?.get(chapterId);
    const observed = projectId === webObservedProject ? webObservedOutcomes.get(chapterId) : undefined;
    const executing = rewriteExecutions.has(projectId) || automaticExecutions.has(projectId);
    const outcome = local && (["running", "queued"].includes(stringValue(local.status)) || executing && local.status === "pending") ? local : observed ?? local;
    if (!outcome) return chapter;
    const stageStatus = { ...record(chapter.stageStatus), 4: { ...record(record(chapter.stageStatus)[4]), ...outcome } };
    return { ...chapter, stageStatus, ...(outcome.budget ? { rewriteBudget: outcome.budget } : {}) };
  };
  const resetRunningRewriteChapters = (projectId: string): void => {
    const outcomes = rewriteChapterOutcomes.get(projectId);
    if (!outcomes) return;
    for (const [chapterId, outcome] of outcomes) {
      if (outcome.status !== "running" && outcome.status !== "queued") continue;
      outcomes.set(chapterId, { ...outcome, status: "pending" });
      persistRewriteResumeState(projectId);
      emit("pipeline-chapter-status", { projectId, chapterId, stage: 4, status: "pending" });
    }
  };
  /**
   * Clear the client-side execution fence before a legacy stage restart.
   *
   * The old workbench exposes stage rollback as a Tauri command, while the
   * HTTP bridge owns the actual execution controllers.  Leaving these maps
   * populated made a rollback look successful but allowed a late provider
   * response or an old error to put the project back into the previous stage.
   */
  const resetProjectExecutionState = async (projectId: string, stage: number): Promise<void> => {
    projectErrorOverrides.delete(projectId);
    rewriteRecoveryStages.delete(projectId);
    rewriteBatchTerminal.delete(projectId);

    const rewriteExecution = rewriteExecutions.get(projectId);
    if (rewriteExecution && stage <= 4) {
      rewriteExecution.cancelRequested = true;
      rewriteExecution.controller.abort();
      resetRunningRewriteChapters(projectId);
      await Promise.allSettled([...rewriteExecution.planIds].map((planId) => options.requestJson(
        `/api/rewrite/plans/${encodeURIComponent(planId)}/cancel`,
        { method: "POST" },
      )));
    }
    clearPersistedRewriteResumeState(projectId);
    const automaticExecution = automaticExecutions.get(projectId);
    if (automaticExecution) {
      automaticExecution.cancelRequested = true;
      notifyManualRewriteDispatchWaiters(automaticExecution);
    }

    if (stage <= 3) {
      const summaryExecution = summaryExecutions.get(projectId);
      if (summaryExecution) summaryExecution.cancelRequested = true;
      const identificationExecution = identificationExecutions.get(projectId);
      if (identificationExecution) identificationExecution.cancelRequested = true;
      let runId = summaryExecution?.runId;
      if (!runId) {
        try {
          const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace`);
          const run = record(workspace.summaryRun ?? workspace.summary_run);
          runId = stringValue(run.id);
        } catch {
          runId = undefined;
        }
      }
      if (runId) {
        await options.requestJson(`/api/summary-runs/${encodeURIComponent(runId)}/stop`, { method: "POST" }).catch(() => undefined);
      }
    }
  };
  const inferProjectProgress = (workspace: Record<string, unknown>, skippedChapterIds: ReadonlySet<string> = new Set()): { stage: number; status: string } => {
    const summaryRun = record(workspace.summaryRun ?? workspace.summary_run);
    const runStatus = stringValue(summaryRun.status).toLowerCase();
    const summaryProgress = inspectSummaryProgress(workspace, skippedChapterIds);
    const snapshot = record(workspace.snapshot);
    const snapshotConfig = parseJson(snapshot.configJson ?? snapshot.config_json);
    const checkpoint = record(workspace.workbenchCheckpoint ?? workspace.workbench_checkpoint);
    const checkpointStage = numberValue(checkpoint.stage, -1);
    const checkpointSourceRevision = numberValue(checkpoint.sourceRevision ?? checkpoint.source_revision, 0);
    const checkpointSplitRevision = numberValue(checkpoint.splitRevision ?? checkpoint.split_revision, 0);
    const sourceRevision = numberValue(record(workspace.source).revision, 0);
    const splitRevision = numberValue(record(workspace.split).revision, 0);
    const checkpointMatchesCurrentSource = checkpointStage >= 0
      && checkpointStage <= 5
      && checkpointSourceRevision === sourceRevision
      && checkpointSplitRevision === splitRevision;
    const mode = normalizeProcessingMode(
      snapshot.mode
        ?? snapshot.processingMode
        ?? snapshotConfig.processingMode
        ?? snapshotConfig.mode,
    );
    const durableStage = stringValue(
      summaryRun.processStage
        ?? summaryRun.process_stage
        ?? record(workspace.workspace).stage,
      "summary",
    ).toLowerCase() === "identification" ? 3 : 2;
    // A persisted rewrite result means the rewrite stage has work to review;
    // it does not mean the user has approved advancing to merge.  Stage 5 is
    // intentionally entered only by the explicit Continue action, so a
    // native restart cannot skip the rewrite checkpoint or remove rollback.
    if (["queued", "running", "processing", "paused", "stopping"].includes(runStatus)) {
      return {
        stage: checkpointMatchesCurrentSource && checkpointStage < 5
          ? checkpointStage
          : mode === "automatic" ? summaryProgress.nextStage : durableStage,
        status: runStatus === "processing" ? "running" : runStatus,
      };
    }
    if (["completed", "completed_with_issues", "succeeded", "succeeded_with_review"].includes(runStatus)) {
      if (checkpointMatchesCurrentSource) return { stage: checkpointStage, status: "pending" };
      if (mode === "automatic" && summaryProgress.identificationReady) return { stage: 4, status: "pending" };
      return { stage: mode === "automatic" ? summaryProgress.nextStage : durableStage, status: "pending" };
    }
    if (checkpointMatchesCurrentSource) return { stage: checkpointStage, status: "pending" };
    return { stage: summaryProgress.nextStage, status: "pending" };
  };
  const applyInferredProjectProgress = (project: Record<string, unknown>, workspace: Record<string, unknown>, skippedChapterIds: ReadonlySet<string> = new Set()): void => {
    const projectId = stringValue(project.id);
    if (!projectId || projectStageOverrides.has(projectId)) return;
    const progress = inferProjectProgress(workspace, skippedChapterIds);
    projectStageOverrides.set(projectId, progress.stage);
    projectStatusOverrides.set(projectId, progress.status);
  };
  const withProjectOverrides = (project: Record<string, unknown>): Record<string, unknown> => {
    const projectId = stringValue(project.id);
    const stage = projectStageOverrides.get(projectId);
    const automaticExecution = automaticExecutions.get(projectId);
    const status = automaticExecution && !automaticExecution.cancelRequested && !automaticExecution.terminal
      ? "running" : projectStatusOverrides.get(projectId);
    return {
      ...project,
      ...(stage === undefined ? {} : { currentStage: stage }),
      ...(status === undefined ? {} : { status }),
      ...(projectErrorOverrides.has(projectId) ? { errorInfo: projectErrorOverrides.get(projectId) } : {}),
    };
  };
  let lastCommand = "";
  let lastError = "";
  const commandHistory: string[] = [];

  const fetchDocument = async (templateId: string, init?: RequestInit): Promise<Record<string, unknown>> => {
    const payload = await options.requestJson<{ document?: unknown }>(`/api/templates/${encodeURIComponent(templateId)}/document`, init);
    return record(payload.document);
  };

  const fetchProjectTemplateDocument = async (
    projectId: string,
    snapshot?: Record<string, unknown>,
    init?: RequestInit,
    role: "summary" | "rewrite" = "rewrite",
    knownSettings?: ProjectSettingsResponse["settings"],
  ): Promise<Record<string, unknown>> => {
    try {
      const settings = knownSettings ?? (await options.requestJson<ProjectSettingsResponse>(`/api/projects/${encodeURIComponent(projectId)}/settings`, init)).settings;
      const strategy = parseJson(settings.strategyJson);
      const localDocument = record(strategy[role === "summary" ? "summaryTemplateDocument" : "rewriteTemplateDocument"] ?? strategy.templateDocument);
      if (stringValue(localDocument.systemPrompt) || stringValue(localDocument.name) || Object.keys(localDocument.identification ?? {}).length > 0) {
        return localDocument;
      }
    } catch {
      // Older projects may not have a project-settings row yet. Fall back to
      // their immutable creation template below.
    }
    const snapshotConfig = parseJson(snapshot?.configJson ?? snapshot?.config_json);
    const templateId = stringValue(
      snapshotConfig[role === "summary" ? "summaryTemplateId" : "rewriteTemplateId"]
        ?? snapshot?.templateId
        ?? snapshot?.template_id,
    );
    if (!templateId) return baseTemplate("项目规则");
    return fetchDocument(templateId, init);
  };

  const fetchWebCategoryDisplayConfig = async (
    workspace: Record<string, unknown>,
    settings: ProjectSettingsResponse["settings"],
  ): Promise<Record<string, unknown>> => {
    const strategy = parseJson(settings.strategyJson);
    const localDocument = record(strategy.summaryTemplateDocument ?? strategy.templateDocument);
    let identification = record(localDocument.identification);
    if (!categoryEntries(identification.categories).length
      && !Object.keys(record(identification.categoryMap ?? identification.category_map)).length) {
      // Empty project copies must not hide labels in their bound summary template.
      const base = parseJson(settings.baseJson);
      const snapshot = record(workspace.snapshot);
      const config = parseJson(snapshot.configJson ?? snapshot.config_json);
      const templateId = stringValue(base.summaryTemplateId ?? base.summary_template_id
        ?? config.summaryTemplateId ?? base.templateId ?? base.template_id
        ?? snapshot.templateId ?? snapshot.template_id).trim();
      if (templateId) identification = record((await fetchDocument(templateId)).identification);
    }
    const categories = categoryEntries(identification.categories);
    const categoryMap = { ...record(identification.categoryMap ?? identification.category_map) };
    const namedIds = new Set(categories.filter(category => categoryEntryName(category)
      && categoryEntryName(category) !== categoryEntryId(category)).map(categoryEntryId));
    for (const chapter of Array.isArray(workspace.chapters) ? workspace.chapters : []) {
      const counts = record(chapter).sceneCategoryCounts;
      for (const entry of Array.isArray(counts) ? counts : []) {
        const categoryId = categoryEntryId(entry);
        const mappedName = stringValue(categoryMap[categoryId]).trim();
        if (categoryId && !namedIds.has(categoryId) && (!mappedName || mappedName === categoryId)) {
          categoryMap[categoryId] = "未匹配分类";
        }
      }
    }
    return { ...identification, categories, categoryMap };
  };

  /**
   * Persist the conservative default review for the legacy automatic flow.
   *
   * The summary/identification stage already produces source-bound candidates;
   * leaving them as `unreviewed` until the rewrite button is pressed made a
   * completed identification stage look as if its scenes had disappeared.
   * Valid, uniquely located candidates are approved by default, while
   * candidates requiring manual source repair or disabled categories remain
   * rejected. The explicit review screen can still replace these decisions.
   */
  const persistDefaultSceneReview = async (
    projectId: string,
    runId: string,
    selectedChapterIds?: Set<string>,
    init?: RequestInit,
  ): Promise<{ candidateCount: number; approvedCount: number }> => {
    const workspace = await options.requestJson<Record<string, unknown>>(
      executionWorkspacePath(projectId),
      init,
    );
    const snapshot = record(workspace.snapshot);
    const source = record(workspace.source);
    const split = record(workspace.split);
    // A skipped summary/identification chapter deliberately keeps its source
    // text and never has a succeeded identification revision.  Do not send
    // it through the scene-review endpoint: the server correctly rejects a
    // review selection whose identification is still failed, which used to
    // make Continue at merge report SCENE_APPROVAL_FAILED for the skipped
    // chapter (for example, chapter-4).
    const skippedChapterIds = await readSummarySkipChapterIds(options.requestJson, projectId);
    const candidatesPayload = await options.requestJson<{ candidates?: unknown[] }>(
      `/api/summary-runs/${encodeURIComponent(runId)}/scene-candidates`,
      init,
    );
    let categories: Record<string, unknown>[] = [];
    try {
      const document = await fetchProjectTemplateDocument(projectId, snapshot, init, "summary");
      const identification = record(document.identification);
      categories = categoryEntries(identification.categories)
        .map((item) => {
          const categoryId = categoryEntryId(item);
          const categoryName = categoryEntryName(item, categoryId || "场景识别");
          const rule = stringValue(item.rule ?? item.conditions, "按原文证据范围进行安全改写").trim();
          return { id: categoryId, name: categoryName, rule: rule || "按原文证据范围进行安全改写", enabled: item.enabled !== false };
        })
        .filter((category) => categoryEntryId(category));
    } catch {
      categories = [];
    }
    const categoryIds = new Set(categories.map((category) => stringValue(category.id)));
    const categoryEnabled = new Map(categories.map((category) => [stringValue(category.id), category.enabled !== false]));
    const chapters = (Array.isArray(workspace.chapters) ? workspace.chapters : [])
      .map(record)
      .filter((chapter) => !skippedChapterIds.has(stringValue(chapter.id)))
      .filter((chapter) => !selectedChapterIds || selectedChapterIds.has(stringValue(chapter.id)));
    const candidates = (candidatesPayload.candidates ?? [])
      .map(record)
      .filter((candidate) => !skippedChapterIds.has(stringValue(candidate.chapterId ?? candidate.chapter_id)))
      .filter((candidate) => !selectedChapterIds || selectedChapterIds.has(stringValue(candidate.chapterId ?? candidate.chapter_id)));
    const decisions = candidates.map((candidate) => {
      const sourceRecord = record(candidate.source);
      const categoryId = stringValue(sourceRecord.categoryId ?? sourceRecord.category_id).trim() || "default";
      if (categoryId && !categoryIds.has(categoryId)) {
        categories.push({ id: categoryId, name: categoryId, rule: "按原文证据范围进行安全改写", enabled: true });
        categoryIds.add(categoryId);
        categoryEnabled.set(categoryId, true);
      }
      const reviewRequired = Boolean(candidate.reviewRequired ?? candidate.review_required);
      return {
        candidateId: stringValue(candidate.id),
        action: reviewRequired || categoryEnabled.get(categoryId) === false ? "reject" : "approve",
        ...(categoryId ? { categoryId } : {}),
      };
    });
    if (chapters.length > 0) {
      await options.requestJson(`/api/summary-runs/${encodeURIComponent(runId)}/approved-scenes`, {
        ...init,
        method: "POST",
        body: JSON.stringify({
          sourceRevision: numberValue(source.revision),
          splitRevision: numberValue(split.revision),
          chapterIds: chapters.map((chapter) => stringValue(chapter.id)),
          categories,
          decisions,
        }),
      });
    }
    return {
      candidateCount: candidates.length,
      approvedCount: decisions.filter((decision) => decision.action === "approve").length,
    };
  };

  const ensureSelectedTemplate = async (): Promise<LegacyTemplate> => {
    if (state.selectedTemplateId) {
      const cached = templates.get(state.selectedTemplateId);
      if (cached) return cached;
      const document = await fetchDocument(state.selectedTemplateId);
      const template = legacyTemplate(document);
      templates.set(template.id, template);
      return template;
    }
    const payload = await options.requestJson<{ templates?: unknown[] }>("/api/templates");
    const metadata = (payload.templates ?? []).map(record);
    const selected = metadata.find((item) => Boolean(item.isDefault ?? item.is_default)) ?? metadata[0];
    const templateId = stringValue(selected?.id);
    if (!templateId) throw new Error("请先创建一个通用模型规则，再创建项目");
    const document = await fetchDocument(templateId);
    const template = legacyTemplate(document, selected);
    templates.set(template.id, template);
    state.selectedTemplateId = template.id;
    return template;
  };

  const ensureTemplateById = async (templateId: string, fallback?: LegacyTemplate): Promise<LegacyTemplate> => {
    const normalized = templateId.trim();
    if (!normalized) return fallback ?? ensureSelectedTemplate();
    const cached = templates.get(normalized);
    if (cached) return cached;
    const document = await fetchDocument(normalized);
    const template = legacyTemplate(document, { id: normalized });
    templates.set(template.id, template);
    return template;
  };

  const ensureTemplateRole = async (
    role: "summary" | "rewrite",
    templateId?: string,
    fallback?: LegacyTemplate,
  ): Promise<LegacyTemplate> => {
    const selectedId = templateId?.trim()
      || (role === "summary" ? state.selectedSummaryTemplateId : state.selectedRewriteTemplateId)
      || state.selectedTemplateId;
    const template = selectedId
      ? await ensureTemplateById(selectedId, fallback)
      : await ensureSelectedTemplate();
    if (role === "summary") state.selectedSummaryTemplateId = template.id;
    else state.selectedRewriteTemplateId = template.id;
    return template;
  };

  const uploadSource = async (path: string): Promise<StoredSource> => {
    const file = await fileForPath(path);
    if (!file) throw new Error("所选文件已失效，请重新选择原文文件");
    await options.requestJson(`/api/project-wizard/drafts/${encodeURIComponent(state.draftId)}`, {
      method: "PUT",
      body: JSON.stringify({ id: state.draftId, step: 1, projectName: file.name.replace(/\.[^.]+$/, ""), parsedTitle: null, parsedAuthor: null, detectedEncoding: null, sourceId: null, sourceRevision: null, splitRevision: null, modelId: null, summaryModelId: null, rewriteModelId: null, templateId: null, templateRevision: null, mode: "semi_automatic", autoRetryCount: 3, concurrency: 3, targetCharacters: 1000, minSceneExpansionCharacters: 150, maxSceneExpansionCharacters: 0, idempotencyKey: `renovel-${state.draftId}`, createdAt: 0, updatedAt: 0, revision: 0 }),
    });
    const response = await options.authFetch(`/api/project-wizard/drafts/${encodeURIComponent(state.draftId)}/source${compactWebImport ? "?compact=true" : ""}`, {
      method: "POST",
      headers: sourceUploadHeaders(file.name),
      body: file.bytes.buffer.slice(file.bytes.byteOffset, file.bytes.byteOffset + file.bytes.byteLength),
    });
    const payload = await response.json().catch(() => ({}));
    if (!response.ok) throw new Error(stringValue(record(payload).error, `原文上传失败 (${response.status})`));
    const normalized = sourceRevisionOf(payload);
    const stored: StoredSource = { draftId: state.draftId, sourceId: normalized.sourceId, sourceRevision: normalized.revision, displayName: normalized.displayName || file.name };
    sources.set(path, stored);
    return stored;
  };

  const ensureSource = async (path: string): Promise<StoredSource> => {
    const existing = sources.get(path);
    if (existing) return existing;
    if (!compactWebImport) return uploadSource(path);
    const pending = sourceUploads.get(path);
    if (pending) return pending;
    const upload = uploadSource(path);
    sourceUploads.set(path, upload);
    try {
      return await upload;
    } finally {
      sourceUploads.delete(path);
    }
  };

  const loadSplitPreview = async (source: StoredSource, splitOptions: Record<string, unknown>): Promise<{ preview: Record<string, unknown>; options: Record<string, unknown> }> => {
    const previewPath = `/api/sources/${encodeURIComponent(source.sourceId)}/split/preview?source_revision=${source.sourceRevision}${compactWebImport ? "&compact=true" : ""}`;
    const preview = await options.requestJson<Record<string, unknown>>(previewPath, { method: "POST", body: JSON.stringify(splitOptions) });
    if (legacySplitChapters(preview).length > 0 || splitOptions.preset !== "custom") {
      source.preview = preview;
      source.previewOptions = splitOptions;
      source.splitRevision = undefined;
      return { preview, options: splitOptions };
    }
    // A stale custom rule must not make the legacy desktop workbench disagree
    // with the automatic parser used by the current Android wizard.
    const automaticOptions = toSplitOptions({});
    const automaticPreview = await options.requestJson<Record<string, unknown>>(previewPath, { method: "POST", body: JSON.stringify(automaticOptions) });
    source.preview = automaticPreview;
    source.previewOptions = automaticOptions;
    source.splitRevision = undefined;
    return { preview: automaticPreview, options: automaticOptions };
  };

  const requestSplitPreview = async (source: StoredSource, splitOptions: Record<string, unknown>) => {
    if (!compactWebImport) return loadSplitPreview(source, splitOptions);
    if (source.preview && JSON.stringify(source.previewOptions) === JSON.stringify(splitOptions)) {
      return { preview: source.preview, options: splitOptions };
    }
    const key = `${source.sourceId}:${source.sourceRevision}:${JSON.stringify(splitOptions)}`;
    const pending = splitPreviews.get(key);
    if (pending) return pending;
    const preview = loadSplitPreview(source, splitOptions);
    splitPreviews.set(key, preview);
    try {
      return await preview;
    } finally {
      splitPreviews.delete(key);
    }
  };

  const ensureSplit = async (path: string, rules: unknown): Promise<StoredSource> => {
    const source = await ensureSource(path);
    const splitOptions = toSplitOptions(rules);
    const hasMatchingPreview = source.preview && JSON.stringify(source.previewOptions) === JSON.stringify(splitOptions);
    if (source.splitRevision && hasMatchingPreview) return source;
    const requested = hasMatchingPreview ? { preview: source.preview!, options: splitOptions } : await requestSplitPreview(source, splitOptions);
    if (legacySplitChapters(requested.preview).length === 0) throw new Error("未识别到章节，请检查拆分规则");
    const saved = await options.requestJson<Record<string, unknown>>(`/api/sources/${encodeURIComponent(source.sourceId)}/split/confirm?source_revision=${source.sourceRevision}${compactWebImport ? "&compact=true" : ""}`, { method: "POST", body: JSON.stringify({ options: requested.options, preview: requested.preview }) });
    const savedSplit = record(saved.splitRevision ?? saved.split_revision ?? saved);
    source.splitRevision = numberValue(savedSplit.revision ?? saved.revision, 1);
    source.preview = requested.preview;
    return source;
  };

  const modelData = (raw: Record<string, unknown>): Record<string, unknown> => {
    const config = parseJson(raw.configJson ?? raw.config_json);
    const provider = stringValue(raw.provider, "custom");
    const modelId = stringValue(raw.modelId ?? raw.model_id);
    const protocol = normalizeModelProtocol(raw.protocol ?? config.protocol, provider);
    const capability = normalizeServerCapability(raw.capability, inferModelCapability(provider, modelId, protocol));
    const reasoning = normalizeReasoningSelection(raw.reasoning ?? config.reasoning ?? config.reasoningEffort ?? config.reasoning_effort);
    const timeoutSeconds = numberValue(raw.timeoutSeconds ?? raw.timeout_seconds ?? raw.timeout ?? config.timeoutSeconds ?? config.timeout_seconds, 300);
    const retryDelaySeconds = retryDelayMsFromConfig({
      retryDelaySeconds: raw.retryDelaySeconds
        ?? raw.retry_delay_seconds
        ?? raw.retryDelay
        ?? config.retryDelaySeconds
        ?? config.retry_delay_seconds
        ?? config.retryDelay,
    }) / 1000;
    return {
      id: stringValue(raw.id),
      name: stringValue(raw.displayName ?? raw.display_name, stringValue(raw.modelId ?? raw.model_id, "模型")),
      provider,
      protocol,
      apiKey: stringValue(raw.apiKeyMasked ?? raw.api_key_masked, raw.credentialRef ? "••••••••" : ""),
      baseUrl: normalizeProviderBaseUrl(stringValue(raw.baseUrl ?? raw.base_url, stringValue(config.baseUrl ?? config.base_url))),
      model: modelId,
      modelKind: protocol === "linseek_queue" ? "video" : protocol === "openai_images" ? "image" : "text",
      generationModelId: raw.generationModelId ?? config.generationModelId ?? modelId,
      editModelId: raw.editModelId ?? config.editModelId ?? "",
      editModelFollowsGeneration: raw.editModelFollowsGeneration ?? config.editModelFollowsGeneration,
      imageCapability: raw.imageCapability ?? record(raw.capability).image ?? config.imageCapability,
      temperature: numberValue(raw.temperature ?? config.temperature, 0.7),
      maxTokens: numberValue(raw.maxTokens ?? raw.max_tokens ?? config.maxTokens ?? config.max_tokens, 128_000),
      timeout: timeoutSeconds > 0 ? timeoutSeconds : 300,
      retryDelaySeconds,
      reasoning,
      reasoningSupported: capability.reasoningSupported,
      reasoningOptions: capability.reasoningOptions,
      reasoningLabel: capability.reasoningSupported ? reasoningLabels[reasoning] : "不可配置",
      credentialRef: stringValue(raw.credentialRef ?? raw.credential_ref),
      revision: numberValue(raw.revision, 1),
      isDefault: Boolean(raw.isDefault ?? raw.is_default),
    };
  };

  const syncLegacyReasoningCatalog = (models: unknown[]): void => {
    const frameWindow = options.iframe?.()?.contentWindow;
    if (!frameWindow) return;
    frameWindow.__RENOVEL_MODEL_REASONING_CATALOG__ = models.map((raw) => {
      const model = modelData(record(raw));
      return {
        id: model.id,
        provider: model.provider,
        model: model.model,
        reasoning: model.reasoning,
        reasoningSupported: model.reasoningSupported,
        reasoningOptions: model.reasoningOptions,
      };
    });
  };

  // The native shell owns the OS/Android credential store while the server
  // keeps only a process-local SecretStore.  The standalone workbench is
  // rendered directly in native mode, so its legacy iframe can bypass the
  // management and wizard pages that normally perform this hydration.  Sync
  // saved credentials at the bridge boundary before any legacy model call;
  // never expose the secret to the iframe or persist it in workbench state.
  const hydrateNativeModelCredentials = async (models: unknown[]): Promise<void> => {
    if (!isNativeRuntime()) return;
    await Promise.all(models.map(async (raw) => {
      const model = record(raw);
      const modelId = stringValue(model.id).trim();
      const credentialRef = stringValue(model.credentialRef ?? model.credential_ref).trim();
      if (!modelId || !credentialRef) return;
      try {
        const secret = await loadNativeCredential(credentialRef);
        if (!secret) return;
        await options.requestJson(`/api/models/${encodeURIComponent(modelId)}/test`, {
          method: "POST",
          body: JSON.stringify({ apiKey: secret, mode: "hydrate" }),
        });
      } catch {
        // Metadata and project navigation remain usable when a platform
        // credential is absent; the actual provider call reports the error.
      }
    }));
  };

  const loadModelCatalog = async (): Promise<unknown[]> => {
    const payload = await requestWithTransientRetry(
      () => options.requestJson<{ models?: unknown[] }>("/api/models", { cache: "no-store" }),
    );
    const models = payload.models ?? [];
    syncLegacyReasoningCatalog(models);
    await hydrateNativeModelCredentials(models);
    return models;
  };

  const loadGlobalDefaults = async (): Promise<GlobalDefaults> => {
    const payload = await options.requestJson<{ config?: unknown }>("/api/global-config");
    return globalDefaultsFromConfig(payload.config);
  };

  const saveGlobalDefaults = async (patch: GlobalDefaults): Promise<GlobalDefaults> => {
    const currentPayload = await options.requestJson<{ config?: unknown }>("/api/global-config");
    const current = record(currentPayload.config);
    const provider = parseJson(current.providerJson ?? current.provider_json);
    const previous = globalDefaultsFromConfig(current);
    const defaults = {
      ...(Object.hasOwn(patch, "videoModelId") ? { videoModelId: patch.videoModelId?.trim() || null } : previous.videoModelId ? { videoModelId: previous.videoModelId } : {}),
      ...(Object.hasOwn(patch, "videoPromptTemplateId") ? { videoPromptTemplateId: patch.videoPromptTemplateId?.trim() || null } : previous.videoPromptTemplateId ? { videoPromptTemplateId: previous.videoPromptTemplateId } : {}),
      ...(Object.hasOwn(patch, "imageModelId") ? { imageModelId: patch.imageModelId?.trim() || null } : previous.imageModelId ? { imageModelId: previous.imageModelId } : {}),
      ...(Object.hasOwn(patch, "illustrationPromptModelId") ? { illustrationPromptModelId: patch.illustrationPromptModelId?.trim() || null } : previous.illustrationPromptModelId ? { illustrationPromptModelId: previous.illustrationPromptModelId } : {}),
      ...(Object.hasOwn(patch, "visionModelId") ? { visionModelId: patch.visionModelId?.trim() || null } : previous.visionModelId ? { visionModelId: previous.visionModelId } : {}),
      ...(Object.hasOwn(patch, "illustrationPromptTemplateId") ? { illustrationPromptTemplateId: patch.illustrationPromptTemplateId?.trim() || null } : previous.illustrationPromptTemplateId ? { illustrationPromptTemplateId: previous.illustrationPromptTemplateId } : {}),
      summaryModelId: patch.summaryModelId?.trim() || previous.summaryModelId || null,
      rewriteModelId: patch.rewriteModelId?.trim() || previous.rewriteModelId || null,
      summaryTemplateId: patch.summaryTemplateId?.trim() || previous.summaryTemplateId || null,
      rewriteTemplateId: patch.rewriteTemplateId?.trim() || previous.rewriteTemplateId || null,
    };
    provider.defaults = defaults;
    const saved = await options.requestJson<{ config?: unknown }>("/api/global-config", {
      method: "PUT",
      body: JSON.stringify({
        expectedRevision: numberValue(current.revision, 1),
        providerJson: JSON.stringify(provider),
        credentialRefsJson: stringValue(current.credentialRefsJson ?? current.credential_refs_json, "[]"),
      }),
    });
    return globalDefaultsFromConfig(saved.config);
  };

  const reasoningFromLegacyEditor = (): string | undefined => {
    const frameWindow = options.iframe?.()?.contentWindow;
    const value = frameWindow?.__RENOVEL_MODEL_REASONING__;
    return typeof value === "string" && value.trim() ? value : undefined;
  };

  const modelCreate = async (data: Record<string, unknown>, modelId?: string): Promise<Record<string, unknown>> => {
    const provider = stringValue(data.provider, "custom").trim();
    const requestedModelId = stringValue(data.model, "").trim();
    const requestedDisplayName = stringValue(data.name, requestedModelId || "模型").trim();
    const baseUrl = normalizeProviderBaseUrl(stringValue(data.baseUrl));
    // Creation always creates an independent connection. Updates must target
    // the selected row UUID, never infer it from a shared remote model ID.
    const existing = modelId ? await options.requestJson<{ model?: unknown }>(`/api/models/${encodeURIComponent(modelId)}`) : null;
    const existingModel = record(existing?.model);
    const apiKey = stringValue(data.apiKey).trim();
    const existingConfig = parseJson(existingModel.configJson ?? existingModel.config_json);
    const unchangedProvider = provider === stringValue(existingModel.provider);
    const savedProtocol = unchangedProvider ? existingModel.protocol ?? existingConfig.protocol : undefined;
    const protocol = normalizeModelProtocol(data.protocol ?? savedProtocol, provider);
    const capability = inferModelCapability(provider, requestedModelId, protocol);
    const requestedReasoning = normalizeReasoningSelection(data.reasoning ?? existingModel.reasoning ?? existingConfig.reasoning ?? existingConfig.reasoningEffort ?? existingConfig.reasoning_effort);
    const reasoning = capability.reasoningOptions.includes(requestedReasoning) ? requestedReasoning : "default";
    const existingBaseUrl = normalizeProviderBaseUrl(stringValue(existingConfig.baseUrl ?? existingConfig.base_url));
    const allowInsecureHttp = Boolean(baseUrl)
      && (isLocalHttpProviderUrl(baseUrl)
        || (baseUrl === existingBaseUrl && existingConfig.allowInsecureHttp === true));
    const nextConfig = {
      ...existingConfig,
      protocol,
      temperature: numberValue(data.temperature, 0.7),
      maxTokens: numberValue(data.maxTokens, 128_000),
      timeoutSeconds: Math.max(1, numberValue(data.timeout, 300)),
      retryDelaySeconds: Math.max(0, Math.min(3_600, numberValue(data.retryDelaySeconds, Number(existingConfig.retryDelaySeconds ?? existingConfig.retry_delay_seconds ?? existingConfig.retryDelay ?? 5)))),
    } as Record<string, unknown>;
    if (protocol === "openai_images") {
      nextConfig.modelKind = "image";
      nextConfig.generationModelId = stringValue(data.generationModelId, requestedModelId);
      nextConfig.editModelId = stringValue(data.editModelId, stringValue(existingConfig.editModelId));
      if (typeof data.editModelFollowsGeneration === "boolean") nextConfig.editModelFollowsGeneration = data.editModelFollowsGeneration;
      if ("imageCapability" in data) {
        if (data.imageCapability && typeof data.imageCapability === "object") nextConfig.imageCapability = data.imageCapability;
        else delete nextConfig.imageCapability;
      }
      for (const key of ["temperature", "maxTokens", "max_tokens", "retryDelaySeconds", "retry_delay_seconds", "retryDelay", "reasoning", "reasoningEffort", "reasoning_effort"]) delete nextConfig[key];
    }
    if (baseUrl) {
      nextConfig.baseUrl = baseUrl;
      nextConfig.allowInsecureHttp = allowInsecureHttp;
    }
    delete nextConfig.reasoningEffort;
    delete nextConfig.reasoning_effort;
    if (capability.reasoningSupported && reasoning !== "default") nextConfig.reasoning = reasoning;
    else delete nextConfig.reasoning;
    const body: Record<string, unknown> = {
      provider,
      modelId: requestedModelId,
      displayName: requestedDisplayName,
      protocol,
      baseUrl: baseUrl || undefined,
      allowInsecureHttp: baseUrl ? allowInsecureHttp : undefined,
      reasoning: capability.reasoningSupported ? reasoning : undefined,
      credentialRef: stringValue(existingModel.credentialRef ?? existingModel.credential_ref) || undefined,
      expectedRevision: modelId ? numberValue(existingModel.revision, 1) : undefined,
      configJson: JSON.stringify(nextConfig),
    };
    const hasNewApiKey = hasInlineApiKey(data);
    if (hasNewApiKey) body.apiKey = apiKey;
    const payload = await options.requestJson<{ model?: unknown }>(modelId ? `/api/models/${encodeURIComponent(modelId)}` : "/api/models", { method: modelId ? "PUT" : "POST", body: JSON.stringify(body) });
    const savedModel = modelData(record(payload.model));
    const credentialRef = stringValue(savedModel.credentialRef);
    if (hasNewApiKey && credentialRef) await persistNativeCredential(credentialRef, apiKey);
    return savedModel;
  };

  const transferPassphrase = (mode: "export" | "import"): string => {
    if (typeof window === "undefined" || typeof window.prompt !== "function") {
      throw new Error("当前界面无法输入配置包密码");
    }
    const prompt = !isNativeRuntime()
      ? mode === "export" ? "为配置包设置密码（至少 8 个字符；导入其他端时使用同一密码）：" : "请输入配置包密码："
      : mode === "export"
      ? "为电脑配置包设置密码（至少 8 个字符；导入安卓端时需要同一密码）："
      : "请输入电脑配置包密码：";
    const passphrase = window.prompt(prompt)?.trim() ?? "";
    if (passphrase.length < 8) throw new Error("配置包密码至少需要 8 个字符");
    return passphrase;
  };

  const exportDesktopBundle = async (): Promise<{ path: string; modelCount: number; templateCount: number }> => {
    if (!isNativeRuntime()) {
      const exported = await options.requestJson<{ bundle: unknown; modelCount: number; templateCount: number }>("/api/config-bundle/export", {
        method: "POST", body: JSON.stringify({ passphrase: transferPassphrase("export") }),
      });
      const path = "browser-download://renovel-desktop-bundle.json";
      await fsWrite(new TextEncoder().encode(JSON.stringify(exported.bundle)), { headers: { path: encodeURIComponent(path) } });
      return { path, modelCount: exported.modelCount, templateCount: exported.templateCount };
    }
    const models = await loadModelCatalog();
    const bundleModels: DesktopBundleModel[] = [];
    for (const raw of models) {
      const model = record(raw);
      const modelId = stringValue(model.modelId ?? model.model_id).trim();
      if (!modelId) continue;
      const config = parseJson(model.configJson ?? model.config_json);
      const credentialRef = stringValue(model.credentialRef ?? model.credential_ref).trim();
      const secret = credentialRef ? await loadNativeCredential(credentialRef) : null;
      // Local models do not need a key. Remote models with a missing native
      // secret are rejected explicitly so a migration cannot look complete
      // while producing an unusable Android catalog.
      if (credentialRef && !secret) {
        throw new Error(`模型“${stringValue(model.displayName ?? model.display_name, modelId)}”的凭据不可用，请先在电脑端重新保存 API key`);
      }
      const protocol = normalizeModelProtocol(model.protocol ?? config.protocol, model.provider);
      bundleModels.push({
        sourceId: stringValue(model.id).trim(),
        provider: stringValue(model.provider, "custom"),
        modelId,
        displayName: stringValue(model.displayName ?? model.display_name, modelId),
        protocol,
        modelKind: protocol === "linseek_queue" ? "video" : protocol === "openai_images" ? "image" : "text",
        generationModelId: stringValue(model.generationModelId ?? config.generationModelId),
        editModelId: stringValue(model.editModelId ?? config.editModelId),
        ...(typeof (model.editModelFollowsGeneration ?? config.editModelFollowsGeneration) === "boolean" ? { editModelFollowsGeneration: (model.editModelFollowsGeneration ?? config.editModelFollowsGeneration) as boolean } : {}),
        imageCapability: (model.imageCapability ?? config.imageCapability) ? record(model.imageCapability ?? config.imageCapability) : undefined,
        baseUrl: stringValue(model.baseUrl ?? model.base_url, stringValue(config.baseUrl ?? config.base_url)),
        temperature: numberValue(model.temperature ?? config.temperature, 0.7),
        maxTokens: numberValue(model.maxTokens ?? model.max_tokens ?? config.maxTokens ?? config.max_tokens, 128_000),
        timeout: Math.max(1, numberValue(model.timeoutSeconds ?? model.timeout_seconds ?? model.timeout ?? config.timeoutSeconds ?? config.timeout_seconds, 300)),
        retryDelaySeconds: Math.max(0, Math.min(3_600, numberValue(model.retryDelaySeconds ?? model.retry_delay_seconds ?? model.retryDelay ?? config.retryDelaySeconds ?? config.retry_delay_seconds ?? config.retryDelay, 5))),
        reasoning: normalizeReasoningSelection(model.reasoning ?? config.reasoning ?? config.reasoningEffort ?? config.reasoning_effort),
        apiKey: secret ?? "",
      });
    }
    const templatePayload = await options.requestJson<{ templates?: unknown[] }>("/api/templates");
    const bundleTemplates: DesktopBundleTemplate[] = [];
    for (const raw of templatePayload.templates ?? []) {
      const metadata = record(raw);
      const templateId = stringValue(metadata.id).trim();
      if (!templateId) continue;
      const document = await fetchDocument(templateId);
      bundleTemplates.push({
        sourceId: templateId,
        name: stringValue(document.name, stringValue(metadata.name, "未命名模板")),
        content: JSON.stringify(document),
      });
    }
    const defaults = Object.fromEntries(Object.entries(await loadGlobalDefaults()).filter((entry): entry is [string, string] => typeof entry[1] === "string" && Boolean(entry[1].trim()))) as DesktopBundleDefaults;
    const passphrase = transferPassphrase("export");
    const hasVideoSettings = bundleModels.some(model => model.modelKind === "video") || defaults.videoPromptTemplateId;
    const version = defaults.visionModelId ? VISION_BUNDLE_VERSION : hasVideoSettings ? VIDEO_BUNDLE_VERSION : DESKTOP_BUNDLE_VERSION;
    const bytes = await encryptDesktopBundle({ version, models: bundleModels, templates: bundleTemplates, defaults }, passphrase);
    const selectedPath = await openFile(true, {
      title: "导出配置",
      defaultPath: "renovel-desktop-bundle.json",
      filters: [{ name: "RENovel 电脑配置包", extensions: ["json"] }],
    });
    if (typeof selectedPath !== "string" || !selectedPath) throw new Error("已取消导出");
    await fsWrite(bytes, { headers: { path: encodeURIComponent(selectedPath) } });
    return { path: selectedPath, modelCount: bundleModels.length, templateCount: bundleTemplates.length };
  };

  const importDesktopBundle = async (filePath = ""): Promise<{ path: string; models: Record<string, unknown>[]; templates: string[] }> => {
    const requestedPath = filePath.trim();
    const selectedPath = requestedPath || await openFile(false, {
      title: "导入配置",
      filters: [{ name: "RENovel 电脑配置包", extensions: ["json"] }],
    });
    if (typeof selectedPath !== "string" || !selectedPath) throw new Error("已取消导入");
    const file = await fileForPath(selectedPath);
    const payload = await decryptDesktopBundle(file.bytes, transferPassphrase("import"));
    const existingModels = (await loadModelCatalog()).map(record);
    const usedModelNames = new Set(existingModels.map(model => stringValue(model.displayName ?? model.display_name).trim()));
    const modelIds = new Map<string, ImportedBundleModel>();
    const templateIds = new Map<string, string>();
    const importedModels: Record<string, unknown>[] = [];
    for (const raw of payload.models) {
      const model = record(raw);
      const modelId = stringValue(model.modelId).trim();
      const provider = stringValue(model.provider, "custom").trim();
      if (!provider || !modelId) throw new Error("电脑配置包包含无效模型");
      const originalName = stringValue(model.displayName, modelId).trim() || modelId;
      let displayName = originalName;
      for (let suffix = 2; usedModelNames.has(displayName); suffix += 1) displayName = `${originalName}（导入 ${suffix}）`;
      usedModelNames.add(displayName);
      const protocol = normalizeModelProtocol(model.protocol, provider);
      const imported = await modelCreate({
        provider,
        model: modelId,
        name: displayName,
        protocol,
        generationModelId: stringValue(model.generationModelId, modelId),
        editModelId: stringValue(model.editModelId),
        ...(typeof model.editModelFollowsGeneration === "boolean" ? { editModelFollowsGeneration: model.editModelFollowsGeneration } : {}),
        imageCapability: model.imageCapability,
        baseUrl: stringValue(model.baseUrl),
        apiKey: stringValue(model.apiKey),
        temperature: numberValue(model.temperature, 0.7),
        maxTokens: numberValue(model.maxTokens, 128_000),
        timeout: numberValue(model.timeout, 300),
        retryDelaySeconds: numberValue(model.retryDelaySeconds ?? model.retry_delay_seconds ?? model.retryDelay, 5),
        reasoning: normalizeReasoningSelection(model.reasoning),
      });
      const importedId = stringValue(imported.id).trim();
      const modelKind = protocol === "linseek_queue" ? "video" : protocol === "openai_images" ? "image" : "text";
      if (!importedId || imported.modelKind !== modelKind) throw new Error("模型导入未返回有效 ID 或类型不匹配，原默认选择保持不变");
      importedModels.push(imported);
      const sourceId = stringValue(model.sourceId).trim();
      if (sourceId) modelIds.set(sourceId, { id: importedId, modelKind });
    }
    const importedTemplates: string[] = [];
    for (const raw of payload.templates) {
      const template = record(raw);
      const content = stringValue(template.content);
      if (!content.trim()) throw new Error("电脑配置包包含空模板");
      const response = await options.requestJson<{ template?: unknown; status?: unknown }>("/api/templates", {
        method: "POST",
        body: JSON.stringify({ content, conflictStrategy: "rename" }),
      });
      if (stringValue(response.status).toLowerCase() === "skipped") throw new Error("模板未完成导入，原默认选择保持不变");
      const metadata = record(response.template);
      const idValue = stringValue(metadata.id).trim();
      if (!idValue) throw new Error("模板导入成功但服务端没有返回模板 ID");
      importedTemplates.push(stringValue(metadata.name, stringValue(template.name, "未命名模板")));
      const document = await fetchDocument(idValue);
      templates.set(idValue, legacyTemplate(document, metadata));
      const sourceId = stringValue(template.sourceId).trim();
      if (sourceId) templateIds.set(sourceId, idValue);
    }
    // Commit defaults only after every resource and native credential is available.
    // Legacy bundles and omitted fields preserve the destination's choices.
    const defaults = resolveDesktopBundleDefaults(payload, modelIds, templateIds);
    if (Object.keys(defaults).length) await saveGlobalDefaults(defaults);
    return { path: selectedPath, models: importedModels, templates: importedTemplates };
  };

  const matchesModelConnection = (raw: unknown, config: Record<string, unknown>): boolean => {
    const model = modelData(record(raw));
    const selectedId = stringValue(config.id);
    const selectedModel = stringValue(config.model).trim();
    const selectedProvider = stringValue(config.provider).trim().toLowerCase();
    const selectedBaseUrl = normalizeProviderBaseUrl(stringValue(config.baseUrl)).replace(/\/+$/, "");
    const selectedProtocol = stringValue(config.protocol).trim();
    const selectedCredentialRef = stringValue(config.credentialRef).trim();
    // The workbench model page predates the protocol field and sends only
    // provider, model, and base URL. In that case the saved model's protocol
    // is authoritative (for example, AI2API's Responses endpoint). Only
    // compare protocols when the caller supplied one explicitly.
    const protocolMatches = !selectedProtocol
      || model.protocol === normalizeModelProtocol(selectedProtocol, config.provider);
    const providerMatches = !selectedProvider
      || stringValue(model.provider).trim().toLowerCase() === selectedProvider;
    // The legacy dialog sends `dummy` while the user is discovering models.
    // When editing a saved model it sends its actual model ID; use that ID to
    // disambiguate multiple saved credentials sharing one endpoint.
    const modelMatches = !selectedModel || selectedModel === "dummy" || model.model === selectedModel;
    const credentialMatches = !selectedCredentialRef || model.credentialRef === selectedCredentialRef;
    return (!selectedId || model.id === selectedId)
      && providerMatches
      && protocolMatches
      && modelMatches
      && credentialMatches
      && (!selectedBaseUrl || normalizeProviderBaseUrl(stringValue(model.baseUrl)).replace(/\/+$/, "") === selectedBaseUrl);
  };

  const previewModelRequest = (config: Record<string, unknown>, fallbackModel = "dummy"): Record<string, unknown> => {
    const provider = stringValue(config.provider, "custom");
    const model = stringValue(config.model, fallbackModel) || fallbackModel;
    const apiKey = stringValue(config.apiKey).trim();
    const baseUrl = normalizeProviderBaseUrl(stringValue(config.baseUrl));
    return {
      provider,
      modelId: model,
      displayName: stringValue(config.name, model),
      baseUrl: baseUrl || undefined,
      allowInsecureHttp: baseUrl ? isLocalHttpProviderUrl(baseUrl) : undefined,
      protocol: normalizeModelProtocol(config.protocol, provider),
      apiKey: hasInlineApiKey(config) ? apiKey : undefined,
      credentialRef: stringValue(config.credentialRef).trim() || undefined,
      configJson: JSON.stringify({
        protocol: normalizeModelProtocol(config.protocol, provider),
        temperature: numberValue(config.temperature, 0.7),
        maxTokens: numberValue(config.maxTokens, 128_000),
        timeoutSeconds: Math.max(1, numberValue(config.timeout, 300)),
      }),
    };
  };

  const attachSavedCredential = (config: Record<string, unknown>, models: unknown[]): Record<string, unknown> => {
    if (stringValue(config.credentialRef).trim() || hasInlineApiKey(config)) return config;
    if (config.id) {
      const selected = models.map(record).find(model => model.id === config.id && matchesModelConnection(model, config));
      if (selected) return { ...config, credentialRef: selected.credentialRef ?? selected.credential_ref };
      throw new Error("已保存的模型连接已变更，请重新填写凭据");
    }
    const provider = stringValue(config.provider).trim().toLowerCase();
    const baseUrl = normalizeProviderBaseUrl(stringValue(config.baseUrl)).replace(/\/+$/, "");
    const modelId = stringValue(config.model).trim();
    const candidates = models
      .map((raw) => record(raw))
      .filter((model) => stringValue(model.credentialRef ?? model.credential_ref).trim())
      .filter((model) => !provider || stringValue(model.provider).trim().toLowerCase() === provider)
      .filter((model) => !baseUrl || normalizeProviderBaseUrl(stringValue(model.baseUrl ?? model.base_url)).replace(/\/+$/, "") === baseUrl)
      .filter((model) => !modelId || modelId === "dummy" || stringValue(model.modelId ?? model.model_id) === modelId)
      .sort((left, right) => {
        const score = (model: Record<string, unknown>) => {
          let value = 0;
          if (provider && stringValue(model.provider).trim().toLowerCase() === provider) value += 4;
          if (baseUrl && normalizeProviderBaseUrl(stringValue(model.baseUrl ?? model.base_url)).replace(/\/+$/, "") === baseUrl) value += 2;
          if (modelId && modelId !== "dummy" && stringValue(model.modelId ?? model.model_id) === modelId) value += 1;
          return value;
        };
        return score(right) - score(left);
      });
    // Never guess between two credentials that intentionally share an
    // endpoint. A masked key may only be attached when the connection is
    // uniquely identified by provider, endpoint and model ID.
    const candidate = candidates.length === 1 ? candidates[0] : undefined;
    const credentialRef = stringValue(candidate?.credentialRef ?? candidate?.credential_ref).trim();
    return credentialRef ? { ...config, credentialRef } : config;
  };

  const createTemplateFromData = async (name: string, data?: Record<string, unknown>): Promise<LegacyTemplate> => {
    const document = templateDocument({ id: id(), name, isDefault: false, identifyTemplate: "", breakthroughTemplate: SAFE_SYSTEM_PROMPT, breakthroughTemplateAfter: "", rewriteTemplate: "", summaryTemplate: "", currentRevision: 1 }, data);
    const payload = await options.requestJson<{ template?: unknown }>("/api/templates", { method: "POST", body: JSON.stringify({ name, document, conflictStrategy: "rename" }) });
    const metadata = record(payload.template);
    const templateId = stringValue(metadata.id, stringValue(document.id));
    const template = legacyTemplate({ ...document, id: templateId }, metadata);
    templates.set(template.id, template);
    return template;
  };

  // Legacy workbench commands return {success,data}; the native window plugin
  // is called directly by Tauri's generated wrapper and must return its raw
  // boolean/null payload. Keep the small union explicit at this boundary.
  const invokeCore = async (command: string, args: unknown = {}, transportOptions?: Record<string, unknown>): Promise<LegacyResult | boolean | null> => {
    lastCommand = command;
    commandHistory.push(command);
    if (commandHistory.length > 24) commandHistory.shift();
    lastError = "";
    let commandEpoch: number | undefined;
    let releaseCreation: (() => Promise<void>) | undefined;
    try {
      if (isAndroidRuntime()) releaseCreation = await beginCreationWorkflow(command);
      const value = record(args);
      switch (command) {
        case "creation_background_status":
          return result(isAndroidRuntime() ? await nativeInvoke("native_creation_status") : { supported: false });
        case "creation_background_settings":
          await nativeInvoke("native_creation_settings", { kind: stringValue(value.kind) });
          return result(true);
        case "app_update_prepare": {
          if (!isNativeRuntime()) throw new Error("请在 Windows 或 Android 应用中更新");
          const projects = new Set([...automaticExecutions.keys(), ...summaryExecutions.keys(), ...identificationExecutions.keys(), ...rewriteExecutions.keys()]);
          if (projects.size && value.pause !== true) return result({ activeTasks: true });
          for (const projectId of projects) {
            const stopped = await invoke("cancel_pipeline", { projectId }) as LegacyResult;
            if (!stopped?.success) throw new Error(stopped?.error?.message || "任务暂停失败，请稍后再安装");
            flushRewriteResumeState(projectId);
          }
          return result({ activeTasks: false });
        }
        case "app_update_status":
        case "app_update_set_source":
        case "app_update_check":
        case "app_update_download":
        case "app_update_cancel":
        case "app_update_install": {
          if (!isNativeRuntime()) throw new Error("请在 Windows 或 Android 应用中更新");
          const args = command === "app_update_check" ? { background: value.background === true }
            : command === "app_update_set_source" ? { source: value.source } : {};
          return result(await nativeInvoke(command, args));
        }
        case "listening_reader_text": {
          const projectId = stringValue(value.projectId);
          const chapterId = stringValue(value.chapterId);
          const reader = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/chapters/${encodeURIComponent(chapterId)}/reader`);
          return result({ text: reader.displayText, contentHash: reader.contentHash });
        }
        case "listening_command":
        case "listening_snapshot":
        case "listening_history":
        case "listening_models":
        case "listening_open_source":
        case "listening_model_action": {
          if (!isNativeRuntime()) throw new Error("离线听书需要 Windows 或 Android 原生应用");
          return result(await nativeInvoke(command, value));
        }
        case "illustration_request": {
          const response = await illustrationBridge.request(value);
          if (String(value.method ?? "GET").toUpperCase() !== "GET") readCache.invalidate();
          return result(response);
        }
        case "illustration_asset_url": return result(await illustrationBridge.assetUrl(value));
        case "illustration_release_asset_url": illustrationBridge.releaseAssetUrl(value); return result(true);
        case "list_video_prompt_templates": return result(await options.requestJson("/api/templates"));
        case "upload_video_frame": return result(await illustrationBridge.uploadVideoFrame(value.path));
        case "video_media_url": return result(await illustrationBridge.videoMediaUrl(value.path));
        case "save_video_asset": return result(await illustrationBridge.saveVideoAsset(value));
        case "illustration_pick_image": return result(await illustrationBridge.pickImage());
        case "illustration_save_asset": return result(await illustrationBridge.saveAsset(value));
        case "list_ai_models": {
          const models = (await loadModelCatalog()).map((model) => modelData(record(model)));
          state.defaultModelId = models.find((model) => model.modelKind === "text" && Boolean(model.isDefault))?.id as string | undefined;
          const defaults = models.some(model => model.modelKind === "image" || model.modelKind === "video") ? await loadGlobalDefaults() : null;
          return result({ models: models.map(model => model.modelKind === "image"
            ? { ...model, isDefault: false, isDefaultImage: defaults?.imageModelId === model.id }
            : model.modelKind === "video" ? { ...model, isDefault: false, isDefaultVideo: defaults?.videoModelId === model.id } : model) });
        }
        case "get_global_defaults": {
          return result({ defaults: await loadGlobalDefaults() });
        }
        case "save_global_defaults": {
          const defaults = record(value.defaults);
          return result({ defaults: await saveGlobalDefaults({
            ...(Object.hasOwn(defaults, "videoModelId") ? { videoModelId: stringValue(defaults.videoModelId).trim() } : {}),
            ...(Object.hasOwn(defaults, "videoPromptTemplateId") ? { videoPromptTemplateId: stringValue(defaults.videoPromptTemplateId).trim() } : {}),
            ...(Object.hasOwn(defaults, "imageModelId") ? { imageModelId: stringValue(defaults.imageModelId).trim() } : {}),
            ...(Object.hasOwn(defaults, "illustrationPromptModelId") ? { illustrationPromptModelId: stringValue(defaults.illustrationPromptModelId).trim() } : {}),
            ...(Object.hasOwn(defaults, "visionModelId") ? { visionModelId: stringValue(defaults.visionModelId).trim() } : {}),
            ...(Object.hasOwn(defaults, "illustrationPromptTemplateId") ? { illustrationPromptTemplateId: stringValue(defaults.illustrationPromptTemplateId).trim() } : {}),
            summaryModelId: stringValue(defaults.summaryModelId).trim() || undefined,
            rewriteModelId: stringValue(defaults.rewriteModelId).trim() || undefined,
            summaryTemplateId: stringValue(defaults.summaryTemplateId).trim() || undefined,
            rewriteTemplateId: stringValue(defaults.rewriteTemplateId).trim() || undefined,
          }) });
        }
        case "get_config": {
          const models = (await loadModelCatalog()).map((model) => modelData(record(model))).filter(model => model.modelKind === "text");
          const defaults = await loadGlobalDefaults();
          return result({ config: { ai: { defaultModelId: defaults.rewriteModelId ?? state.defaultModelId ?? models.find((model) => Boolean(model.isDefault))?.id ?? models[0]?.id ?? null }, defaults } });
        }
        case "create_ai_model": {
          const data = { ...record(value.data) };
          const reasoning = reasoningFromLegacyEditor();
          if (reasoning && !Object.prototype.hasOwnProperty.call(data, "reasoning")) data.reasoning = reasoning;
          return result({ model: await modelCreate(data) });
        }
        case "update_ai_model": {
          const data = { ...record(value.data) };
          const reasoning = reasoningFromLegacyEditor();
          if (reasoning && !Object.prototype.hasOwnProperty.call(data, "reasoning")) data.reasoning = reasoning;
          return result({ model: await modelCreate(data, stringValue(value.id)) });
        }
        case "export_desktop_bundle": {
          const exported = await exportDesktopBundle();
          return result(exported);
        }
        case "import_desktop_bundle": {
          const imported = await importDesktopBundle(stringValue(value.filePath));
          return result(imported);
        }
        case "sync_state":
          return result(await options.requestJson("/api/sync/state"));
        case "sync_start_discovery":
          if (isAndroidRuntime()) await nativeInvoke("mobile_sync_multicast_lock", { acquire: true });
          return result(await options.requestJson("/api/sync/discovery/start", { method: "POST" }));
        case "sync_stop_discovery":
          if (isAndroidRuntime()) await nativeInvoke("mobile_sync_multicast_lock", { acquire: false });
          return result(await options.requestJson("/api/sync/discovery/stop", { method: "POST" }));
        case "sync_list_devices": {
          return result(await options.requestJson("/api/sync/devices"));
        }
        case "sync_pair":
          return result(await options.requestJson("/api/sync/pair", { method: "POST", body: JSON.stringify({
            address: stringValue(value.address),
            port: numberValue(value.port),
            code: stringValue(value.code),
            displayName: stringValue(value.displayName) || undefined,
          }) }));
        case "sync_connect":
          return result(await options.requestJson("/api/sync/connect", { method: "POST", body: JSON.stringify({
            peerDeviceId: stringValue(value.peerDeviceId),
            direction: stringValue(value.direction) || "send_to_peer",
            scopes: Array.isArray(value.scopes) ? value.scopes : [],
          }) }));
        case "sync_connection_requests":
          return result(await options.requestJson("/api/sync/connection-requests"));
        case "sync_decide_connection":
          return result(await options.requestJson(`/api/sync/connection-requests/${encodeURIComponent(stringValue(value.requestId))}/decision`, { method: "POST", body: JSON.stringify({ accept: Boolean(value.accept) }) }));
        case "sync_preview":
          return result(await options.requestJson("/api/sync/preview", { method: "POST", body: JSON.stringify(syncTransportPayload(value)) }));
        case "sync_execute": {
          const payload = await options.requestJson<Record<string, unknown>>("/api/sync/execute", { method: "POST", body: JSON.stringify(syncTransportPayload(value, true)) });
          // A completed transfer can add or replace projects on this device.
          // Drop the short catalog cache immediately so returning to the
          // project list cannot keep showing the pre-sync zero-project view.
          readCache.invalidate();
          return result(payload);
        }
        case "sync_transfer_state": {
          const transferId = encodeURIComponent(stringValue(value.transferId).trim());
          if (!transferId) throw new Error("缺少同步任务 ID");
          const payload = await options.requestJson<Record<string, unknown>>(`/api/sync/transfers/${transferId}`);
          const transfer = record(payload.transfer ?? payload.state ?? payload);
          const status = stringValue(transfer.status ?? transfer.state ?? transfer.phase).toLowerCase();
          if (["completed", "complete", "done", "succeeded", "success", "failed", "error", "cancelled", "canceled"].includes(status)) {
            readCache.invalidate();
          }
          return result(payload);
        }
        case "sync_transfer_events": {
          const transferId = encodeURIComponent(stringValue(value.transferId).trim());
          if (!transferId) throw new Error("缺少同步任务 ID");
          const afterSeq = Math.max(0, Math.floor(numberValue(value.afterSeq)));
          return result(await options.requestJson(`/api/sync/transfers/${transferId}/events?afterSeq=${afterSeq}`));
        }
        case "sync_transfer_cancel": {
          const transferId = encodeURIComponent(stringValue(value.transferId).trim());
          if (!transferId) throw new Error("缺少同步任务 ID");
          return result(await options.requestJson(`/api/sync/transfers/${transferId}/cancel`, { method: "POST" }));
        }
        case "sync_cancel":
          if (isAndroidRuntime()) await nativeInvoke("mobile_sync_multicast_lock", { acquire: false });
          return result(await options.requestJson("/api/sync/cancel", { method: "POST" }));
        case "sync_revoke_device":
          await options.requestJson(`/api/sync/devices/${encodeURIComponent(stringValue(value.deviceId))}`, { method: "DELETE" });
          return result(true);
        case "delete_ai_model": {
          const modelId = stringValue(value.id);
          const current = await options.requestJson<{ model?: unknown }>(`/api/models/${encodeURIComponent(modelId)}`);
          await options.requestJson(`/api/models/${encodeURIComponent(modelId)}?expectedRevision=${numberValue(record(current.model).revision, 1)}`, { method: "DELETE" });
          const credentialRef = stringValue(record(current.model).credentialRef ?? record(current.model).credential_ref);
          if (credentialRef) await removeNativeCredential(credentialRef);
          return result(true);
        }
        case "set_default_ai_model": {
          const selectedId = stringValue(value.id);
          const current = await options.requestJson<{ model?: unknown }>(`/api/models/${encodeURIComponent(selectedId)}`);
          if (modelData(record(current.model)).modelKind === "video") {
            await saveGlobalDefaults({ videoModelId: selectedId });
            return result(true);
          }
          if (modelData(record(current.model)).modelKind === "image") {
            await saveGlobalDefaults({ imageModelId: selectedId });
            return result(true);
          }
          const payload = await options.requestJson<{ model?: unknown }>(`/api/models/${encodeURIComponent(selectedId)}/default`, { method: "POST" });
          state.defaultModelId = stringValue(record(payload.model).id, selectedId);
          return result(true);
        }
        case "test_ai_image_input": {
          const modelId = stringValue(value.id).trim();
          if (!modelId) throw new Error("请先保存模型配置");
          return result(await options.requestJson(`/api/models/${encodeURIComponent(modelId)}/test`, {
            method: "POST", body: JSON.stringify({ mode: "vision" }),
          }));
        }
        case "test_ai_connection": {
          const config = record(value.config);
          const modelId = stringValue(config.model);
          const models = await loadModelCatalog();
          const savedModels = hasInlineApiKey(config)
            ? []
            : models.filter((model) => stringValue(record(model).modelId ?? record(model).model_id) === modelId && matchesModelConnection(model, config));
          const startedAt = performance.now();
          const payload = savedModels.length === 1
            ? await options.requestJson<Record<string, unknown>>(`/api/models/${encodeURIComponent(stringValue(record(savedModels[0]).id))}/test`, { method: "POST", body: JSON.stringify({ mode: "completion" }) })
            : await options.requestJson<Record<string, unknown>>("/api/models/preview/test", { method: "POST", body: JSON.stringify(previewModelRequest(attachSavedCredential(config, models), modelId || "dummy")) });
          // A successful local request can complete in under one millisecond on
          // a warm connection, but exposing `0ms` makes the test result look
          // broken. Keep the measured round-trip duration and clamp it to one
          // millisecond for a meaningful UI value.
          const latencyMs = Math.max(1, Math.round(performance.now() - startedAt));
          return result({ success: Boolean(payload.ok), latencyMs, message: stringValue(payload.message, payload.ok ? "连接成功" : "连接失败"), ...(payload.errorDetail ? { errorDetail: payload.errorDetail } : {}) });
        }
        case "get_ai_models": {
          const config = record(value.config);
          const models = await loadModelCatalog();
          // A newly entered key is authoritative. Calling a saved `/info`
          // route here would silently replace it with the first model sharing
          // the same base URL, which makes separate provider groups appear to
          // expose the same catalog.
          const sameConnection = hasInlineApiKey(config)
            ? undefined
            : models.find((model) => matchesModelConnection(model, config));
          const info = sameConnection
            ? await options.requestJson<{ models?: unknown[] }>(`/api/models/${encodeURIComponent(stringValue(record(sameConnection).id))}/info`)
            : await options.requestJson<{ models?: unknown[] }>("/api/models/preview/info", { method: "POST", body: JSON.stringify(previewModelRequest(attachSavedCredential(config, models))) });
          return result((info.models ?? []).map((model) => ({ id: stringValue(record(model).id), group: record(model).ownedBy ?? record(model).owned_by ?? "", ...(record(model).capabilities ? { imageCapability: record(model).capabilities } : {}) })));
        }
        case "list_prompt_templates": {
          const payload = await options.requestJson<{ templates?: unknown[] }>("/api/templates");
          const list: LegacyTemplate[] = [];
          const rows = payload.templates ?? [];
          const loadTemplate = async (raw: unknown, index: number) => {
            const meta = record(raw);
            const templateId = stringValue(meta.id);
            const revision = meta.currentRevision ?? meta.current_revision;
            if (revision !== undefined) webTemplateDocuments?.observe(templateId, String(revision));
            const document = await (webTemplateDocuments && revision !== undefined
              ? webTemplateDocuments.read(templateId, () => fetchDocument(templateId))
              : fetchDocument(templateId)).catch(() => null);
            const template = document ? legacyTemplate(document, meta) : legacyTemplateFallback(meta);
            templates.set(template.id, template);
            list[index] = template;
          };
          if (webTemplateDocuments) {
            let next = 0;
            await Promise.all(Array.from({ length: Math.min(4, rows.length) }, async () => {
              while (next < rows.length) { const index = next++; await loadTemplate(rows[index], index); }
            }));
          } else {
            for (let index = 0; index < rows.length; index++) await loadTemplate(rows[index], index);
          }
          return result({ templates: list });
        }
        case "get_prompt_template": {
          const templateId = stringValue(value.id);
          const cached = templates.get(templateId);
          const document = await fetchDocument(templateId).catch(() => null);
          const template = document
            ? legacyTemplate(document, cached)
            : legacyTemplateFallback({
              id: templateId,
              name: cached?.name ?? "未命名模板",
              currentRevision: cached?.currentRevision ?? 1,
            });
          templates.set(template.id, template);
          state.selectedTemplateId = template.id;
          return result({ template });
        }
        case "create_prompt_template": {
          const data = record(value.data);
          const template = await createTemplateFromData(stringValue(data.name, "新模板"));
          emit("template-catalog-changed", { action: "create", templateId: template.id });
          return result({ template });
        }
        case "update_prompt_template": {
          const templateId = stringValue(value.id);
          const template = templates.get(templateId) ?? legacyTemplate(await fetchDocument(templateId));
          if (template.documentAvailable === false) throw new Error("模板内容文件不可用，请重新导入或恢复后再保存");
          const data = record(value.data);
          const document = templateDocument(template, data);
          const payload = await options.requestJson<{ document?: unknown; template?: unknown }>(`/api/templates/${encodeURIComponent(templateId)}/document?expected_revision=${template.currentRevision}`, { method: "PUT", body: JSON.stringify({ expectedRevision: template.currentRevision, document }) });
          const updated = legacyTemplate(record(payload.document ?? document), record(payload.template));
          templates.set(templateId, updated);
          emit("template-catalog-changed", { action: "update", templateId });
          return result({ template: updated });
        }
        case "delete_prompt_template": {
          const templateId = stringValue(value.id);
          const template = templates.get(templateId) ?? legacyTemplate(await fetchDocument(templateId));
          await options.requestJson(`/api/templates/${encodeURIComponent(templateId)}?expectedRevision=${template.currentRevision}`, { method: "DELETE" });
          templates.delete(templateId);
          emit("template-catalog-changed", { action: "delete", templateId });
          return result(true);
        }
        case "export_prompt_template": {
          const templateId = stringValue(value.id);
          const response = await options.authFetch(`/api/templates/${encodeURIComponent(templateId)}/export?format=v1`);
          if (!response.ok) throw new Error(`模板导出失败 (${response.status})`);
          return result({ json: await response.text() });
        }
        case "import_prompt_template": {
          const path = stringValue(value.filePath ?? value.path).trim();
          if (!path) throw new Error("请选择要导入的模板文件");
          const file = await fileForPath(path);
          if (!file.bytes.byteLength) throw new Error("模板文件为空");
          let content: string;
          try {
            content = new TextDecoder("utf-8", { fatal: true }).decode(file.bytes);
          } catch {
            throw new Error("模板文件不是有效的 UTF-8 文本");
          }
          const parsed = parseJson(content);
          if (!Object.keys(parsed).length) throw new Error("模板文件不是有效 JSON 对象");
          if (!stringValue(parsed.name).trim()) throw new Error("模板名称不能为空");
          const payload = await options.requestJson<{ template?: unknown; status?: unknown }>("/api/templates", { method: "POST", body: JSON.stringify({ content, conflictStrategy: stringValue(value.strategy, "rename") }) });
          if (stringValue(payload.status).toLowerCase() === "skipped") {
            return failure("模板已存在，已跳过导入", "PROMPT_TEMPLATE_IMPORT_SKIPPED");
          }
          const meta = record(payload.template);
          const templateId = stringValue(meta.id).trim();
          if (!templateId) throw new Error("模板导入成功但服务端没有返回模板 ID");
          const document = await fetchDocument(templateId);
          const template = legacyTemplate(document, meta);
          templates.set(template.id, template);
          emit("template-catalog-changed", { action: "import", templateId });
          return result({ template });
        }
        case "list_projects": {
          const catalogVersion = projectCatalogVersion;
          if (!projectCatalogLoading) {
            const loading = options.requestJson<{ projects?: unknown[] }>("/api/projects/catalog")
              .then(async (payload) => {
                const projects = await Promise.all((payload.projects ?? []).map(async (rawProject) => {
                  const project = record(rawProject);
                  const projectId = stringValue(project.id);
                  const settings = projectId
                    ? await readProjectSettings(options.requestJson, projectId).catch(() => undefined)
                    : undefined;
                  const normalized = legacyProject(project, undefined, {
                    title: stringValue(project.name),
                    totalChapters: numberValue(project.chapterCount ?? project.chapter_count),
                    totalWords: numberValue(project.totalWords ?? project.total_words),
                  }, settings);
                  if (catalogVersion !== projectCatalogVersion) return normalized;
                  const cover = record(project.cover);
                  const previousCover = catalogCoverUrls.get(projectId);
                  if (previousCover && previousCover.assetId !== cover.id) {
                    illustrationBridge.releaseAssetUrl({ projectId, ...previousCover, thumbnail: true });
                    catalogCoverUrls.delete(projectId);
                  }
                  if (cover.id && !isNativeRuntime()) {
                    // Cookie-authenticated Web images can load independently of
                    // the catalogue. A slow/broken cover must not block projects.
                    const coverImage = `/api/projects/${encodeURIComponent(projectId)}/illustrations/assets/${encodeURIComponent(String(cover.id))}/content?thumbnail=true`;
                    normalized.bookMetadata = { ...record(normalized.bookMetadata), coverImage, thumbnailCrop: project.thumbnailCrop };
                  } else if (cover.id) {
                    let image = catalogCoverUrls.get(projectId);
                    if (!image) {
                      const acquired = await illustrationBridge.assetUrl({ projectId, assetId: cover.id, thumbnail: true });
                      image = { assetId: String(cover.id), url: acquired.url };
                      if (catalogVersion !== projectCatalogVersion) {
                        illustrationBridge.releaseAssetUrl({ projectId, ...image, thumbnail: true });
                        return normalized;
                      }
                      catalogCoverUrls.set(projectId, image);
                    }
                    normalized.bookMetadata = { ...record(normalized.bookMetadata), coverImage: image.url, thumbnailCrop: project.thumbnailCrop };
                  }
                  return withProjectOverrides({
                    ...normalized,
                    status: Boolean(project.hasRunningTask) ? "running" : project.runStatus === "paused" ? "paused" : "pending",
                    currentStage: numberValue(project.currentStage ?? project.current_stage, 2),
                    rewrittenChapterCount: numberValue(project.rewrittenChapterCount ?? project.rewritten_chapter_count),
                    summaryCompletedCount: numberValue(project.summaryCompletedCount ?? project.summary_completed_count),
                    identificationCompletedCount: numberValue(project.identificationCompletedCount ?? project.identification_completed_count),
                    hasRunningTask: Boolean(project.hasRunningTask ?? project.has_running_task),
                  });
                }));
                if (catalogVersion !== projectCatalogVersion) return projects;
                const liveIds = new Set(projects.map(project => project.id));
                for (const [projectId, image] of catalogCoverUrls) {
                  if (!liveIds.has(projectId)) {
                    illustrationBridge.releaseAssetUrl({ projectId, ...image, thumbnail: true });
                    catalogCoverUrls.delete(projectId);
                  }
                }
                return projects;
              })
              .catch(async () => {
                // Keep old desktop/Android servers usable while they are
                // upgraded. The fallback is intentionally one workspace
                // request per project and is never used by the new endpoint.
                const payload = await options.requestJson<{ projects?: unknown[] }>("/api/projects");
                return Promise.all((payload.projects ?? []).map(async (rawProject) => {
                  const project = record(rawProject);
                  try {
                    const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(stringValue(project.id))}/workspace?summaryOnly=true`);
                    const skipped = summarySkipChapterIdsFromWorkspace(workspace);
                    applyInferredProjectProgress(project, workspace, skipped);
                    const chapters = Array.isArray(workspace.chapters) ? workspace.chapters.map(record) : [];
                    return withProjectOverrides(legacyProject(project, record(workspace.snapshot), { title: stringValue(project.name), totalChapters: chapters.length }));
                  } catch {
                    return withProjectOverrides(legacyProject(project));
                  }
                }));
              })
              .finally(() => { if (projectCatalogLoading === loading) projectCatalogLoading = null; });
            projectCatalogLoading = loading;
          }
          const projects = await projectCatalogLoading;
          if (catalogVersion !== projectCatalogVersion) return invoke("list_projects");
          return result({ projects });
        }
        case "get_current_project_id": {
          // The legacy workbench is rendered inside a same-origin iframe and
          // its URL does not carry the selected project id. Reader features
          // that persist state therefore ask the host bridge for the current
          // project instead of guessing from the iframe route.
          return result({ projectId: currentProjectId || null });
        }
        case "get_project": {
          const projectId = stringValue(value.id);
          currentProjectId = projectId;
          const payload = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?view=index`);
          const skippedChapterIds = summarySkipChapterIdsFromWorkspace(payload);
          const rewriteStatistics = record(payload.rewriteStatistics ?? payload.rewrite_statistics);
          const chapters = Array.isArray(payload.chapters) ? payload.chapters.map((chapter) => projectChapter(projectId, payload, record(chapter), [], skippedChapterIds)) : [];
          for (const chapter of chapters) {
            const chapterId = stringValue(chapter.id);
            rememberChapterProject(chapterId, projectId);
          }
          applyInferredProjectProgress(record(payload.project), payload, skippedChapterIds);
          const snapshot = record(payload.snapshot);
          const projectSettings = await readProjectSettings(options.requestJson, projectId);
          const projectConfig = parseJson(projectSettings.configJson);
          const project = withProjectOverrides({
            ...legacyProject(record(payload.project), snapshot, { title: stringValue(record(payload.project).name), totalChapters: chapters.length, totalWords: chapters.reduce((sum, chapter) => sum + numberValue(record(chapter).wordCount ?? record(chapter).word_count, countGraphemesNonWhitespace(stringValue(record(chapter).text))), 0) }, projectSettings),
            ...(Object.keys(rewriteStatistics).length > 0 ? { rewriteStatistics } : {}),
            exportFormat: normalizeExportFormat(projectConfig.exportFormat),
          });
          return result({ project, chapters });
        }
        case "get_project_settings": {
          const projectId = stringValue(value.id);
          if (!projectId) throw new Error("项目 ID 不能为空");
          const settings = await readProjectSettings(options.requestJson, projectId);
          const ai = parseJson(settings.aiJson);
          const base = parseJson(settings.baseJson);
          const strategy = parseJson(settings.strategyJson);
          const config = parseJson(settings.configJson);
          const rewriteModelId = stringValue(ai.rewriteModelId ?? ai.rewrite_model_id ?? ai.modelId ?? ai.model_id).trim();
          const summaryModelId = stringValue(ai.summaryModelId ?? ai.summary_model_id ?? rewriteModelId).trim();
          const rewriteTemplateId = stringValue(base.rewriteTemplateId ?? base.templateId ?? base.rewrite_template_id ?? base.template_id).trim();
          const summaryTemplateId = stringValue(base.summaryTemplateId ?? base.summary_template_id ?? rewriteTemplateId).trim();
          const rewriteTemplateRevision = numberValue(base.rewriteTemplateRevision ?? base.templateRevision ?? base.rewrite_template_revision ?? base.template_revision, 0);
          const summaryTemplateRevision = numberValue(base.summaryTemplateRevision ?? base.summary_template_revision, rewriteTemplateRevision);
          return result({
            settings,
            summaryModelId: summaryModelId || null,
            rewriteModelId: rewriteModelId || null,
            summaryTemplateId: summaryTemplateId || null,
            rewriteTemplateId: rewriteTemplateId || null,
            summaryTemplateRevision: summaryTemplateRevision || null,
            rewriteTemplateRevision: rewriteTemplateRevision || null,
            rewriteAllocationMode: normalizeRewriteAllocationMode(strategy.rewriteAllocationMode ?? strategy.rewrite_allocation_mode ?? config.rewriteAllocationMode),
            processingMode: strategy.processingMode === "automatic" || strategy.processingMode === "semi_automatic"
              ? strategy.processingMode
              : null,
            exportFormat: normalizeExportFormat(config.exportFormat),
          });
        }
        case "list_chapters":
        case "get_chapter_page": {
          const projectId = stringValue(value.projectId);
          currentProjectId = projectId;
          const query = new URLSearchParams({ view: "index" });
          const page = numberValue(value.page);
          const pageSize = numberValue(value.pageSize ?? value.page_size);
          if (Number.isInteger(page) && page > 0) query.set("page", String(page));
          if (Number.isInteger(pageSize) && pageSize > 0) query.set("pageSize", String(pageSize));
          const stage = numberValue(value.stage);
          if (Number.isInteger(stage) && stage > 0) query.set("stage", String(stage));
          const mode = stringValue(value.mode).trim();
          if (mode) query.set("mode", mode);
          const payload = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?${query.toString()}`);
          const skippedChapterIds = summarySkipChapterIdsFromWorkspace(payload);
          const chapters = (Array.isArray(payload.chapters) ? payload.chapters : [])
            .map((chapter) => projectChapter(projectId, payload, record(chapter), [], skippedChapterIds));
          for (const chapter of chapters) {
            const chapterId = stringValue(chapter.id);
            rememberChapterProject(chapterId, projectId);
          }
          const pageInfo = record(payload.pageInfo ?? payload.page_info);
          const rewriteStatistics = record(payload.rewriteStatistics ?? payload.rewrite_statistics);
          return result({
            chapters,
            ...(Object.keys(pageInfo).length > 0 ? { pageInfo } : {}),
            ...(Object.keys(rewriteStatistics).length > 0 ? { rewriteStatistics } : {}),
          });
        }
        case "get_chapter": {
          const chapterId = stringValue(value.id ?? value.chapterId);
          if (!chapterId) throw new Error("章节 ID 不能为空");
          let projectId = resolveChapterProject(chapterId, stringValue(value.projectId));
          let payload: Record<string, unknown> | null = null;
          let rawChapter: Record<string, unknown> | null = null;

          if (projectId) {
            const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?chapterId=${encodeURIComponent(chapterId)}`);
            const chapters = Array.isArray(workspace.chapters) ? workspace.chapters.map(record) : [];
            rawChapter = chapters.find((chapter) => stringValue(chapter.id) === chapterId) ?? null;
            payload = workspace;
          } else {
            // A status event can arrive before the navigation list has
            // finished hydrating. Resolve the chapter once as a fallback and
            // cache the association for subsequent events. If the same legacy
            // id exists in multiple projects, fail explicitly instead of
            // returning a chapter from an arbitrary project.
            const projects = await options.requestJson<{ projects?: unknown[] }>("/api/projects");
            let ambiguousChapter = false;
            for (const rawProject of projects.projects ?? []) {
              const candidateId = stringValue(record(rawProject).id);
              if (!candidateId) continue;
              try {
                const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(candidateId)}/workspace`);
                const chapters = Array.isArray(workspace.chapters) ? workspace.chapters.map(record) : [];
                const candidate = chapters.find((chapter) => stringValue(chapter.id) === chapterId);
                if (candidate) {
                  if (projectId && projectId !== candidateId) {
                    ambiguousChapter = true;
                    break;
                  }
                  projectId = candidateId;
                  payload = workspace;
                  rawChapter = candidate;
                }
              } catch {
                // Ignore projects that disappear while the list is refreshed.
              }
            }
            if (ambiguousChapter) throw new Error("章节 ID 在多个工程中重复，请提供 projectId");
          }
          if (!payload || !rawChapter || !projectId) throw new Error("章节不存在");
          currentProjectId = projectId;
          rememberChapterProject(chapterId, projectId);
          if (compactWebImport) {
            const settings = await readProjectSettings(options.requestJson, projectId);
            const identification = await fetchWebCategoryDisplayConfig(payload, settings);
            return result(projectChapter(projectId, payload, webChapterCategoryLabels(rawChapter, identification),
              categoryEntries(identification.categories), summarySkipChapterIdsFromSettings(settings), true));
          }
          let categories: Record<string, unknown>[] = [];
          const snapshot = record(payload.snapshot);
          const projectTemplateDocument = await fetchProjectTemplateDocument(projectId, snapshot, undefined, "summary");
          const identification = record(projectTemplateDocument.identification);
          categories = categoryEntries(identification.categories);
          const skippedChapterIds = await readSummarySkipChapterIds(options.requestJson, projectId);
          return result(projectChapter(projectId, payload, rawChapter, categories, skippedChapterIds, true));
        }
        case "get_chapter_original_content": {
          const chapterId = stringValue(value.id ?? value.chapterId);
          if (!chapterId) throw new Error("章节 ID 不能为空");
          const reader = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(resolveChapterProject(chapterId, stringValue(value.projectId)))}/chapters/${encodeURIComponent(chapterId)}/reader?includeOriginal=true`);
          const content = stringValue(record(reader.source).text ?? reader.displayText);
          return result({ id: chapterId, chapterId, content, wordCount: countGraphemesNonWhitespace(content), qualityMetricVersion });
        }
        case "get_chapter_reader_illustrations":
        case "get_chapter_reader_content": {
          const requestSequence = ++readerRequestSequence;
          const chapterId = stringValue(value.id ?? value.chapterId);
          if (!chapterId) throw new Error("章节 ID 不能为空");
          const projectId = resolveChapterProject(chapterId, stringValue(value.projectId));
          const readerPath = `/api/projects/${encodeURIComponent(projectId)}/chapters/${encodeURIComponent(chapterId)}/reader`;
          const reader = command === "get_chapter_reader_illustrations" ? {} : value.force === true
            ? await networkRequest<Record<string, unknown>>(readerPath, { cache: "no-store" })
            : await options.requestJson<Record<string, unknown>>(readerPath);
          let illustrated: unknown = {};
          let illustrationWarning = "";
          if (value.textOnly !== true) {
            try {
              illustrated = await illustrationBridge.request({ path: `/api/projects/${encodeURIComponent(projectId)}/illustrations/chapters/${encodeURIComponent(chapterId)}/reader` });
            } catch {
              illustrationWarning = "插图加载失败，已保留正文；请重新选择章节重试。";
            }
          }
          const blocks = record(record(illustrated).reader).blocks;
          const acquiredUrls = new Map<string, { projectId: string; assetId: string; url: string }>();
          const illustratedHtml = Array.isArray(blocks) && blocks.some(block => record(block).type === "image")
            ? await illustrationReaderHtml(blocks, async assetId => {
                const key = `${projectId}/${assetId}`;
                let image = acquiredUrls.get(key);
                if (!image) {
                  image = { projectId, assetId, ...(await illustrationBridge.assetUrl({ projectId, assetId })) };
                  acquiredUrls.set(key, image);
                }
                return image.url;
              }, projectId) : "";
          if (requestSequence === readerRequestSequence) {
            const previousUrls = readerUrls;
            readerUrls = acquiredUrls;
            setTimeout(() => previousUrls.forEach(image => illustrationBridge.releaseAssetUrl(image)), 0);
          } else {
            acquiredUrls.forEach(image => illustrationBridge.releaseAssetUrl(image));
          }
          const content = stringValue(reader.displayText ?? reader.content);
          const source = stringValue(reader.sourceType ?? reader.source, "original");
          const rewriteStatus = source === "rewrite" ? "completed" : "pending";
          const useRewrite = rewriteStatus === "completed" && Boolean(content.trim());
          return result({
            id: chapterId,
            chapterId,
            title: stringValue(reader.title, chapterId),
            content,
            illustratedHtml,
            illustrationWarning,
            unresolvedPlacementIds: record(record(illustrated).reader).unresolvedPlacementIds ?? [],
            source: useRewrite ? "rewrite" : "original",
            originalContent: stringValue(record(reader.source).text),
            rewrittenContent: source === "rewrite" ? content : null,
            sourceHash: stringValue(reader.sourceHash),
            resultHash: stringValue(reader.resultHash),
            wordCount: numberValue(reader.wordCount, countGraphemesNonWhitespace(content)),
            qualityMetricVersion,
          });
        }
        case "get_chapter_context": {
          const chapterId = stringValue(value.id ?? value.chapterId);
          const loaded = await invoke("get_chapter", { id: chapterId, projectId: value.projectId });
          if (!loaded || typeof loaded !== "object" || !("success" in loaded)) throw new Error("读取章节响应无效");
          if (!loaded.success) return loaded;
          return loaded;
        }
        case "get_chapter_stage_status": {
          const chapterId = stringValue(value.id ?? value.chapterId);
          const loaded = await invoke("get_chapter", { id: chapterId, projectId: value.projectId });
          if (!loaded || typeof loaded !== "object" || !("success" in loaded)) throw new Error("读取章节响应无效");
          if (!loaded.success) return loaded;
          const chapter = record(loaded.data);
          const stage = String(numberValue(value.stage, 0));
          return result(record(record(chapter.stageStatus)[stage]));
        }
        case "get_txt_split_rules":
          return result({ id: "default", mode: "simple", useLinePrefix: true, linePrefix: "第", numberFormat: "mixed", chapterSuffix: compactWebImport ? "章回话卷节集部" : "章" });
        case "save_txt_split_rules":
          return result(value.rules ?? {});
        case "preview_txt_chapters": {
          const path = stringValue(value.filePath);
          const source = await ensureSource(path);
          const requested = await requestSplitPreview(source, toSplitOptions(value.rules));
          const chapters = legacySplitChapters(requested.preview);
          if (chapters.length === 0) {
            const file = await fileForPath(path);
            chapters.push(...localChapterFallback(file.bytes));
          }
          if (chapters.length === 0) throw new Error("未识别到章节，请检查拆分规则");
          return result({ chapters });
        }
        case "parse_book": {
          const path = stringValue(value.filePath);
          const source = await ensureSource(path);
          const preview = source.preview ?? (await requestSplitPreview(source, toSplitOptions({}))).preview;
          const parsed = legacySplitChapters(preview);
          const chapters = parsed.length > 0 ? parsed : localChapterFallback((await fileForPath(path)).bytes);
          if (chapters.length === 0) throw new Error("未识别到章节，请检查拆分规则");
          return result({ title: source.displayName.replace(/\.[^.]+$/, ""), language: "zh", totalChapters: chapters.length, totalWords: chapters.reduce((sum, chapter) => sum + numberValue(chapter.wordCount), 0), chapters });
        }
        case "create_project": {
          if (completedDraftIds.has(state.draftId)) {
            state.draftId = id();
            sources.clear();
          }
          const data = record(value.data);
          const source = await ensureSplit(stringValue(data.bookPath), data.txtSplitRules);
          const defaults = await loadGlobalDefaults();
          const rewriteModelId = stringValue(data.rewriteModelId).trim()
            || stringValue(data.modelId).trim()
            || defaults.rewriteModelId
            || state.defaultModelId;
          const summaryModelId = stringValue(data.summaryModelId).trim()
            || defaults.summaryModelId
            || rewriteModelId;
          const modelId = rewriteModelId;
          if (!modelId) throw new Error("请选择 AI 模型");
          const requestedRewriteTemplateId = stringValue(data.rewriteTemplateId, stringValue(data.templateId)).trim()
            || defaults.rewriteTemplateId;
          const requestedSummaryTemplateId = stringValue(data.summaryTemplateId).trim()
            || defaults.summaryTemplateId
            || requestedRewriteTemplateId;
          const rewriteTemplate = await ensureTemplateRole("rewrite", requestedRewriteTemplateId);
          const summaryTemplate = await ensureTemplateRole("summary", requestedSummaryTemplateId, rewriteTemplate);
          const custom = record(data.roleTemplatesOnly ? undefined : data.customPrompts);
          const rewriteTemplateDocument = templateDocument(rewriteTemplate, custom);
          const summaryTemplateDocument = templateDocument(summaryTemplate, custom);
          const exportFormat = normalizeExportFormat(data.exportFormat);
          const draftId = state.draftId;
          const payload = {
            id: draftId, step: 6,
            projectName: stringValue(data.name, source.displayName),
            parsedTitle: stringValue(record(data.metadata).title, stringValue(data.name)),
            parsedAuthor: record(data.metadata).author ?? null,
            detectedEncoding: "UTF-8",
            sourceId: source.sourceId, sourceRevision: source.sourceRevision, splitRevision: source.splitRevision,
            modelId, summaryModelId, rewriteModelId,
            templateId: rewriteTemplate.id, templateRevision: rewriteTemplate.currentRevision,
            summaryTemplateId: summaryTemplate.id, summaryTemplateRevision: summaryTemplate.currentRevision,
            rewriteTemplateId: rewriteTemplate.id, rewriteTemplateRevision: rewriteTemplate.currentRevision,
            mode: normalizeProcessingMode(data.mode ?? data.defaultMode),
            autoRetryCount: Math.max(0, Math.min(10, numberValue(data.autoRetryCount, 3))),
            concurrency: numberValue(data.concurrency, 3),
            targetCharacters: numberValue(data.expandWordCount, 1000),
            minSceneExpansionCharacters: data.minSceneExpansionCharacters ?? 150,
            maxSceneExpansionCharacters: data.maxSceneExpansionCharacters ?? 0,
            rewriteAllocationMode: normalizeRewriteAllocationMode(data.rewriteAllocationMode),
            idempotencyKey: "renovel-" + draftId,
            createdAt: 0, updatedAt: 0, revision: 0,
            options: { exportFormat, summaryTemplateDocument, rewriteTemplateDocument },
          };
          type Created = { project?: unknown; snapshot?: unknown };
          const mutation = new AbortController();
          const deadline = setTimeout(() => mutation.abort(), 20_000);
          let created: Created;
          try {
            created = await options.requestJson<Created>("/api/project-wizard/create", {
              method: "POST", body: JSON.stringify(payload), signal: mutation.signal,
            });
          } catch (error) {
            const status = (error as { status?: number }).status;
            if (status && status < 500 && status !== 408) throw error;
            const verification = new AbortController();
            const verifyDeadline = setTimeout(() => verification.abort(), 5_000);
            try {
              created = await networkRequest<Created>("/api/project-wizard/created/" + encodeURIComponent(draftId), {
                cache: "no-store", signal: verification.signal,
              });
            } catch {
              throw new Error("创建结果待确认。可先查看项目列表，或稍后在当前页面重试。");
            } finally {
              clearTimeout(verifyDeadline);
            }
          } finally {
            clearTimeout(deadline);
          }
          const project = legacyProject(record(created.project), record(created.snapshot), record(data.metadata));
          const projectId = stringValue(project.id);
          if (!projectId) throw new Error("项目创建响应缺少项目 ID");
          project.exportFormat = exportFormat;
          project.customPrompts = customPromptsFromDocument(rewriteTemplateDocument);
          projectCatalogVersion += 1;
          projectCatalogLoading = null;
          readCache.invalidate();
          projectStageOverrides.set(stringValue(project.id), 2);
          projectStatusOverrides.set(stringValue(project.id), "pending");
          state.projectSources.set(stringValue(project.id), source);
          completedDraftIds.add(state.draftId);
          return result(withProjectOverrides(project));
        }
        case "update_project": {
          const projectId = stringValue(value.id);
          if (!projectId) throw new Error("项目 ID 不能为空");
          const data = record(value.data);
          if (data.clearErrorInfo === true) {
            projectErrorOverrides.delete(projectId);
            return invoke("get_project", { id: projectId });
          }
          const workspacePath = `/api/projects/${encodeURIComponent(projectId)}/workspace${isNativeRuntime() ? "" : "?view=index"}`;
          const roleModelsOnly = data.roleModelsOnly === true;
          const [workspace, currentSettings] = roleModelsOnly
            ? await Promise.all([
              options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}`)
                .then((payload) => ({
                  project: payload.project,
                  snapshot: payload.snapshot,
                  chapters: [],
                })),
              readProjectSettings(options.requestJson, projectId),
            ])
            : isNativeRuntime()
              ? [await options.requestJson<Record<string, unknown>>(workspacePath), await readProjectSettings(options.requestJson, projectId)]
              : await Promise.all([options.requestJson<Record<string, unknown>>(workspacePath), readProjectSettings(options.requestJson, projectId)]);
          const currentProject = record(workspace.project);
          const currentBase = parseJson(currentSettings.baseJson);
          const nextProjectName = stringValue(data.name).trim();
          const currentProjectName = stringValue(currentProject.name).trim();
          const selectedRewriteTemplateId = stringValue(data.rewriteTemplateId, stringValue(data.templateId)).trim();
          const selectedSummaryTemplateId = stringValue(data.summaryTemplateId).trim()
            || (!stringValue(data.rewriteTemplateId).trim() ? stringValue(data.templateId).trim() : "");
          const currentRewriteTemplateId = stringValue(currentBase.rewriteTemplateId ?? currentBase.templateId).trim();
          const currentSummaryTemplateId = stringValue(currentBase.summaryTemplateId ?? currentRewriteTemplateId).trim();
          const currentRewriteDocument = roleModelsOnly ? {}
            : selectedRewriteTemplateId && selectedRewriteTemplateId !== currentRewriteTemplateId
            ? await fetchDocument(selectedRewriteTemplateId)
            : await fetchProjectTemplateDocument(projectId, record(workspace.snapshot), undefined, "rewrite", isNativeRuntime() ? undefined : currentSettings);
          const currentSummaryDocument = roleModelsOnly ? {}
            : selectedSummaryTemplateId && selectedSummaryTemplateId !== currentSummaryTemplateId
            ? await fetchDocument(selectedSummaryTemplateId)
            : await fetchProjectTemplateDocument(projectId, record(workspace.snapshot), undefined, "summary", isNativeRuntime() ? undefined : currentSettings);
          const selectedRewriteTemplateRevision = numberValue(
            data.rewriteTemplateRevision ?? (!stringValue(data.rewriteTemplateId).trim() ? data.templateRevision : undefined),
            selectedRewriteTemplateId && selectedRewriteTemplateId !== currentRewriteTemplateId
              ? numberValue(currentRewriteDocument.revision, NaN)
              : numberValue(currentBase.rewriteTemplateRevision ?? currentBase.templateRevision, NaN),
          );
          const selectedSummaryTemplateRevision = numberValue(
            data.summaryTemplateRevision,
            selectedSummaryTemplateId && selectedSummaryTemplateId !== currentSummaryTemplateId
              ? numberValue(currentSummaryDocument.revision, NaN)
              : numberValue(currentBase.summaryTemplateRevision ?? currentBase.templateRevision, NaN),
          );
          const custom = record(data.roleTemplatesOnly ? undefined : data.customPrompts);
          const nextRewriteDocument = Object.keys(custom).length ? templateDocument(legacyTemplate(currentRewriteDocument), custom) : currentRewriteDocument;
          const nextSummaryDocument = Object.keys(custom).length ? templateDocument(legacyTemplate(currentSummaryDocument), custom) : currentSummaryDocument;
          const hasExplicitRoleUpdate = Boolean(
            stringValue(data.summaryModelId).trim() || stringValue(data.rewriteModelId).trim(),
          );
          const settingsPatch: ProjectSettingsPatch = {
            modelId: stringValue(data.modelId).trim() || undefined,
            summaryModelId: stringValue(data.summaryModelId).trim() || undefined,
            rewriteModelId: stringValue(data.rewriteModelId).trim() || undefined,
            preserveExplicitRolesOnLegacyModel: !hasExplicitRoleUpdate,
            templateId: selectedRewriteTemplateId || undefined,
            templateRevision: Number.isFinite(selectedRewriteTemplateRevision) ? selectedRewriteTemplateRevision : undefined,
            rewriteTemplateId: selectedRewriteTemplateId || undefined,
            rewriteTemplateRevision: Number.isFinite(selectedRewriteTemplateRevision) ? selectedRewriteTemplateRevision : undefined,
            summaryTemplateId: selectedSummaryTemplateId || undefined,
            summaryTemplateRevision: Number.isFinite(selectedSummaryTemplateRevision) ? selectedSummaryTemplateRevision : undefined,
            concurrency: numberValue(data.concurrency, NaN),
            processingMode: data.processingMode === undefined && data.defaultMode === undefined
              ? undefined
              : normalizeProcessingMode(data.processingMode ?? data.defaultMode),
            targetCharacters: numberValue(data.expandWordCount, NaN),
            minSceneExpansionCharacters: data.minSceneExpansionCharacters === undefined ? undefined : numberValue(data.minSceneExpansionCharacters, NaN),
            maxSceneExpansionCharacters: data.maxSceneExpansionCharacters === undefined ? undefined : numberValue(data.maxSceneExpansionCharacters, NaN),
            rewriteAllocationMode: data.rewriteAllocationMode === undefined ? undefined : normalizeRewriteAllocationMode(data.rewriteAllocationMode),
            autoRetryCount: numberValue(data.autoRetryCount, NaN),
            exportFormat: data.exportFormat === undefined ? undefined : normalizeExportFormat(data.exportFormat),
            templateDocument: roleModelsOnly ? undefined : nextRewriteDocument,
            summaryTemplateDocument: roleModelsOnly ? undefined : nextSummaryDocument,
            rewriteTemplateDocument: roleModelsOnly ? undefined : nextRewriteDocument,
          };
          let savedSettings: ProjectSettingsResponse["settings"] | undefined;
          try {
            savedSettings = await writeProjectSettings(options.requestJson, projectId, settingsPatch, isNativeRuntime() ? undefined : currentSettings);
          } catch (error) {
            const message = error instanceof Error ? error.message : String(error);
            const summaryLock = /locked for summary|summary and scene identification are running/i.test(message);
            if (!summaryLock) throw error;
            // A stop click can race the final provider response. Reuse the
            // same durable stop waiter as retry actions, then rebuild the
            // settings payload from the latest revision before retrying once.
            const settledStatus = await stopActiveSummaryRun(projectId);
            if (settledStatus && !["paused", ...summaryTerminalStatuses].includes(settledStatus)) throw error;
            savedSettings = await writeProjectSettings(options.requestJson, projectId, settingsPatch);
          }
          projectCatalogVersion += 1;
          projectCatalogLoading = null;
          readCache.invalidate();
          if (nextProjectName && nextProjectName !== currentProjectName) {
            await options.requestJson(`/api/projects/${encodeURIComponent(projectId)}`, {
              method: "PUT",
              body: JSON.stringify({
                name: nextProjectName,
                expectedRevision: numberValue(currentProject.revision, 1),
              }),
            });
          }
          // Read the workspace only after the settings transaction succeeds.
          // This keeps a failed CAS/validation response from replacing the
          // in-memory project with a partial DTO and makes the returned
          // snapshot the exact binding used by the next run.
          // A confirmed settings write must not be reported as failed merely
          // because the optional Web read-back was interrupted by a proxy.
          const refreshed: Record<string, unknown> = await options.requestJson<Record<string, unknown>>(workspacePath).catch(error => {
            if (isNativeRuntime()) throw error;
            return { ...workspace, project: { ...currentProject, ...(nextProjectName ? { name: nextProjectName } : {}) } };
          });
          const project = legacyProject(record(refreshed.project), record(refreshed.snapshot), { title: stringValue(record(refreshed.project).name), totalChapters: Array.isArray(refreshed.chapters) ? refreshed.chapters.length : 0, totalWords: 0 }, savedSettings);
          // Settings refreshes are also issued immediately after the legacy
          // stage-5 Continue action. Keep the in-memory stage/status override
          // on the returned DTO; otherwise legacyProject's compatibility
          // defaults (stage 2 / pending) erase the explicit merge checkpoint
          // and make the previous-stage rollback control disappear.
          return result({ ...withProjectOverrides(project), customPrompts: customPromptsFromDocument(nextRewriteDocument) });
        }
        case "delete_project": {
          const projectId = stringValue(value.id);
          if (!projectId) throw new Error("项目 ID 不能为空");
          const path = `/api/projects/${encodeURIComponent(projectId)}`;
          const mutation = new AbortController();
          const deadline = setTimeout(() => mutation.abort(), 12_000);
          try {
            await options.requestJson(path, { method: "DELETE", signal: mutation.signal });
          } catch (error) {
            const status = (error as { status?: number }).status;
            if (status && status < 500 && status !== 404 && status !== 408) throw error;
            // After an interrupted write only an authoritative read can establish
            // whether its transaction committed. Leave the destructive command alone.
            const verification = new AbortController();
            const verifyDeadline = setTimeout(() => verification.abort(), 5_000);
            let absent = false;
            try {
              await networkRequest(path, { cache: "no-store", signal: verification.signal });
            } catch (readError) {
              absent = (readError as { status?: number }).status === 404;
            } finally {
              clearTimeout(verifyDeadline);
            }
            if (!absent) throw new Error("删除结果待确认，请刷新项目列表。");
          } finally {
            clearTimeout(deadline);
          }
          projectCatalogVersion += 1;
          projectCatalogLoading = null;
          readCache.invalidate();
          illustrationBridge.invalidateProject(projectId);
          const cover = catalogCoverUrls.get(projectId);
          if (cover) {
            illustrationBridge.releaseAssetUrl({ projectId, ...cover, thumbnail: true });
            catalogCoverUrls.delete(projectId);
          }
          if (currentProjectId === projectId) currentProjectId = "";
          return result(true);
        }
        case "cancel_wizard": {
          // RENovel's workbench wizard navigates away without owning the
          // Rust draft lifecycle.  Delete the current draft explicitly so a
          // cancelled import cannot leave a hidden __wizard project behind.
          if (state.draftId) {
            await options.requestJson(`/api/project-wizard/drafts/${encodeURIComponent(state.draftId)}`, { method: "DELETE" });
          }
          state.draftId = id();
          sources.clear();
          return result(true);
        }
        case "regenerate_summary": {
          const projectId = stringValue(value.projectId);
          const chapterIds = Array.isArray(value.chapterIds) ? value.chapterIds.map((chapterId) => stringValue(chapterId)).filter(Boolean) : [];
          if (!projectId || chapterIds.length === 0) throw new Error("缺少要重新生成的章节");
          // A manual retry is an explicit new execution boundary after a
          // cancellation. Allow its progress frames through the fence that
          // suppresses late events from the stopped run.
          projectCancellationFences.delete(projectId);
          const activeRegeneration = summaryRegenerationExecutions.get(projectId);
          if (activeRegeneration) {
            const activeIds = [...activeRegeneration];
            const activeStage: 2 | 3 = projectStageOverrides.get(projectId) === 3 ? 3 : 2;
            emit("pipeline-progress", {
              projectId,
              stage: activeStage,
              stageName: activeStage === 2 ? "内容总结" : "场景识别",
              operation: activeStage === 2 ? "summary" : "identification",
              status: "running",
              chapterId: activeIds[0] ?? "",
              chapterTitle: `${activeStage === 2 ? "正在重试总结" : "正在重试识别"}：${activeIds.join("、")}`,
              activeChapterTitles: activeIds,
            });
            return result({ success: true, alreadyRunning: true, chapterIds: activeIds });
          }
          const settledStatus = await stopActiveSummaryRun(projectId);
          if (settledStatus && !["paused", ...summaryTerminalStatuses].includes(settledStatus)) {
            return failure("上一轮总结仍在停止，请稍后再重试", "SUMMARY_BUSY");
          }
          await loadModelCatalog();
          const runs = await options.requestJson<{ runs?: unknown[] }>(`/api/projects/${encodeURIComponent(projectId)}/summary-runs`);
          const run = record((runs.runs ?? []).at(-1));
          const runId = stringValue(run.id);
          if (!runId) throw new Error("请先启动内容总结");
          if (["paused", "stopping"].includes(stringValue(run.status).toLowerCase())) {
            await options.requestJson(`/api/summary-runs/${encodeURIComponent(runId)}/continue`, { method: "POST" });
          }
          projectErrorOverrides.delete(projectId);
          summaryRegenerationExecutions.set(projectId, new Set(chapterIds));
          const retryChapterTitles = new Map<string, string>();
          const retryPhases = new Map<string, SummaryPhase>();
          const phasesRun = new Set<SummaryPhase>();
          const requestedRetryPhase: SummaryPhase | undefined = value.identificationOnly === true
            ? "identification"
            : value.summaryOnly === true || stringValue(value.stage) === "summary" ? "summary" : undefined;
          let retryMode: ProcessingMode = "semi_automatic";
          try {
            // Hydrate titles before the first request so the progress panel can
            // identify the chapter currently being retried instead of showing
            // only a generic running state. A refresh failure must not prevent
            // the retry itself; the chapter id remains a safe fallback label.
            try {
              const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?summaryOnly=true`);
              const snapshot = record(workspace.snapshot);
              const snapshotConfig = parseJson(snapshot.configJson ?? snapshot.config_json);
              retryMode = normalizeProcessingMode(
                snapshot.mode
                  ?? snapshot.processingMode
                  ?? snapshotConfig.processingMode
                  ?? snapshotConfig.mode,
              );
              for (const rawChapter of Array.isArray(workspace.chapters) ? workspace.chapters : []) {
                const chapter = record(rawChapter);
                const chapterId = stringValue(chapter.id);
                if (chapterId) {
                  retryChapterTitles.set(chapterId, stringValue(chapter.title, chapterId));
                  const summary = record(chapter.summary);
                  const summaryStatus = summaryStageStatus(summary, "summary");
                  const identificationStatus = summaryStageStatus(summary, "identification");
                  retryPhases.set(chapterId, requestedRetryPhase
                    ?? (summaryStatus === "completed" && identificationStatus !== "completed" ? "identification" : "summary"));
                }
              }
            } catch {
              // The regeneration endpoint remains authoritative. If this
              // optional title refresh races a workspace update, use IDs.
            }
            // Keep an identification retry on the identification review stage
            // from the first progress frame.  Setting stage 2 before reading
            // the chapter lanes made the legacy bundle render identification
            // failures in its summary statistics and hid the identification
            // retry action while the request was still in flight.
            const initialRetryStage: 2 | 3 = requestedRetryPhase === "identification"
              || chapterIds.some((chapterId) => retryPhases.get(chapterId) === "identification") ? 3 : 2;
            projectStageOverrides.set(projectId, initialRetryStage);
            projectStatusOverrides.set(projectId, "running");
            emit("pipeline-project-status", { projectId, status: "running", currentStage: initialRetryStage });
            // The server's stage worker owns the configured concurrency pool.
            // A multi-chapter retry must therefore be submitted as one
            // selected batch; calling the single-chapter regeneration endpoint
            // in a loop serialized every failed chapter and bypassed the
            // project's concurrency setting. Keep the one-chapter path below
            // for the detail card's truly isolated repair action.
            if (chapterIds.length > 1) {
              const grouped = new Map<SummaryPhase, string[]>();
              for (const chapterId of chapterIds) {
                const phase = retryPhases.get(chapterId) ?? requestedRetryPhase ?? "summary";
                const ids = grouped.get(phase) ?? [];
                ids.push(chapterId);
                grouped.set(phase, ids);
              }
              for (const [phase, ids] of grouped) {
                phasesRun.add(phase);
                const stage = phase === "identification" ? 3 : 2;
                const titles = ids.map((chapterId) => retryChapterTitles.get(chapterId) ?? chapterId);
                emit("pipeline-progress", {
                  projectId,
                  stage,
                  stageName: stage === 3 ? "场景识别" : "内容总结",
                  operation: stage === 3 ? "identification" : "summary",
                  status: "running",
                  chapterId: ids[0] ?? "",
                  chapterTitle: `${stage === 3 ? "正在批量重试识别" : "正在批量重试总结"}：${titles.join("、")}`,
                  activeChapterTitles: titles,
                  activeTaskLogs: ids.map((chapterId) => activeTaskLog(
                    stage,
                    chapterId,
                    retryChapterTitles.get(chapterId) ?? chapterId,
                  )),
                });
                projectStageOverrides.set(projectId, stage);
                await runSummary(projectId, phase, new Map(), true, new Set(ids));
              }
              return result(true);
            }
            for (const chapterId of chapterIds) {
              const chapterTitle = retryChapterTitles.get(chapterId) ?? chapterId;
              const phase = retryPhases.get(chapterId) ?? requestedRetryPhase ?? "summary";
              phasesRun.add(phase);
              const stage = phase === "identification" ? 3 : 2;
              emit("pipeline-progress", {
                projectId,
                stage,
                stageName: phase === "identification" ? "场景识别" : "内容总结",
                operation: phase === "identification" ? "identification" : "summary",
                status: "running",
                chapterId,
                chapterTitle: `${phase === "identification" ? "正在重试识别" : "正在重试总结"}：${chapterTitle}`,
                activeChapterTitles: [chapterTitle],
              });
              emit("pipeline-chapter-status", { projectId, chapterId, stage, stageName: phase === "identification" ? "场景识别" : "内容总结", operation: phase === "identification" ? "identification" : "summary", status: "running", chapterTitle });
              const response = await options.requestJson<{ chapter?: unknown }>(`/api/summary-runs/${encodeURIComponent(runId)}/chapters/${encodeURIComponent(chapterId)}/regenerate`, {
                method: "POST",
                headers: { "content-type": "application/json" },
                // Manual retry is an explicit recovery action. Resolve the
                // provider from current project settings while the server
                // keeps this run's source/split/template snapshot immutable.
                body: JSON.stringify({
                  useCurrentModel: true,
                  ...(retryMode === "automatic"
                    ? { identificationOnly: phase === "identification" }
                    : { stage: phase }),
                }),
              });
              const chapter = record(response.chapter);
              const responseTitle = stringValue(chapter.title ?? chapter.chapterTitle ?? chapter.chapter_title, chapterTitle);
              retryChapterTitles.set(chapterId, responseTitle);
              const summaryStatus = toStageStatus(chapter.summaryStatus ?? chapter.summary_status);
              const identificationStatus = stringValue(chapter.identificationStatus ?? chapter.identification_status) === "succeeded_with_review" ? "error" : toStageStatus(chapter.identificationStatus ?? chapter.identification_status);
              emit("pipeline-chapter-status", { projectId, chapterId, stage: 2, stageName: "内容总结", operation: "summary", status: summaryStatus, chapterTitle: responseTitle });
              emit("pipeline-chapter-status", { projectId, chapterId, stage: 3, stageName: "场景识别", operation: "identification", status: identificationStatus, chapterTitle: responseTitle });
              const phaseStatus = phase === "summary" ? summaryStatus : identificationStatus;
              if (phaseStatus !== "completed") {
                const failedStage = phase === "summary" ? 2 : 3;
                const message = `第${responseTitle}章${failedStage === 2 ? "内容总结" : "场景定位"}未完成：${stringValue(chapter.errorMessage ?? chapter.error_message, "场景引用无法唯一绑定到原文，请重新生成总结")}`;
                const detail = {
                  projectId,
                  stage: failedStage,
                  code: failedStage === 2 ? "SUMMARY_REPAIR_REQUIRED" : "SCENE_LOCATION_REPAIR_REQUIRED",
                  message,
                  retryable: true,
                  chapterIds: [chapterId],
                  timestamp: new Date().toISOString(),
                };
                projectErrorOverrides.set(projectId, detail);
                projectStageOverrides.set(projectId, failedStage);
                projectStatusOverrides.set(projectId, "pending");
                emit("pipeline-project-status", { projectId, status: "pending", currentStage: failedStage });
                emit("pipeline-error", detail);
                throw new Error(message);
              }
            }
            if (retryMode === "automatic") {
              await persistDefaultSceneReview(projectId, runId, new Set(chapterIds));
            }
            return result(true);
          } finally {
            if (summaryRegenerationExecutions.get(projectId)?.size === chapterIds.length) {
              summaryRegenerationExecutions.delete(projectId);
            }
            let nextStage: 2 | 3 | 4 = 2;
            try {
              const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace`);
              const skippedChapterIds = await readSummarySkipChapterIds(options.requestJson, projectId);
              nextStage = inspectSummaryProgress(workspace, skippedChapterIds).nextStage;
            } catch {
              // Keep the retry stage visible even if the final workspace read
              // races a provider publication or a transient network error.
            }
            if (retryMode !== "automatic" && nextStage === 4) nextStage = 3;
            // Apply the semi-automatic review boundary before persisting the
            // bridge override.  Previously the map retained stage 4 while the
            // emitted DTO said stage 3, so the next hydration jumped back to
            // the summary/rewrite path and dropped the identification retry
            // affordance.
            projectStageOverrides.set(projectId, nextStage);
            projectStatusOverrides.set(projectId, "pending");
            const terminalProgressStage: 2 | 3 = phasesRun.has("identification") ? 3 : 2;
            emit("pipeline-progress", {
              projectId,
              stage: terminalProgressStage,
              stageName: terminalProgressStage === 2 ? "内容总结" : "场景识别",
              operation: terminalProgressStage === 2 ? "summary" : "identification",
              status: "pending",
              chapterId: "",
              chapterTitle: "",
              activeChapterTitles: [],
            });
            emit("pipeline-project-status", { projectId, status: "pending", currentStage: nextStage });
            if (phasesRun.has("summary")) emit("pipeline-stage-complete", { projectId, stage: 2, stageName: "内容总结", operation: "summary" });
            if (phasesRun.has("identification")) emit("pipeline-stage-complete", { projectId, stage: 3, stageName: "场景识别", operation: "identification" });
          }
        }
        case "skip_summary_failures": {
          const projectId = stringValue(value.projectId);
          if (!projectId) throw new Error("项目 ID 不能为空");
          projectCancellationFences.delete(projectId);
          await prepareProjectExecutionStart(projectId, false);
          const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?summaryOnly=true`);
          const existingSkipped = await readSummarySkipChapterIds(options.requestJson, projectId);
          const progress = inspectSummaryProgress(workspace, existingSkipped);
          const requestedIds = Array.isArray(value.chapterIds)
            ? value.chapterIds.map((chapterId) => stringValue(chapterId).trim()).filter(Boolean)
            : progress.failedChapterIds;
          const chapterIds = [...new Set(requestedIds)].filter((chapterId) => !existingSkipped.has(chapterId));
          if (chapterIds.length === 0) return failure("当前没有可跳过的总结/识别失败章节", "NO_SUMMARY_FAILURES");
          const settledStatus = await stopActiveSummaryRun(projectId);
          if (settledStatus && !["paused", ...summaryTerminalStatuses].includes(settledStatus)) {
            return failure("上一轮总结仍在停止，请稍后再跳过", "SUMMARY_BUSY");
          }
          const nextSkipped = new Set(existingSkipped);
          chapterIds.forEach((chapterId) => nextSkipped.add(chapterId));
          const nextProgress = inspectSummaryProgress(workspace, nextSkipped);
          if (!nextProgress.summaryReady) {
            return failure("仍有未完成的内容总结章节，请等待当前批次结束后再跳过", "SUMMARY_INCOMPLETE");
          }
          const snapshot = record(workspace.snapshot);
          const snapshotConfig = parseJson(snapshot.configJson ?? snapshot.config_json);
          const mode = normalizeProcessingMode(
            snapshot.mode
              ?? snapshot.processingMode
              ?? snapshotConfig.processingMode
              ?? snapshotConfig.mode,
          );
          await writeProjectSettings(options.requestJson, projectId, { summarySkipChapterIds: [...nextSkipped] });
          projectErrorOverrides.delete(projectId);
          const nextStage = mode === "automatic" ? 4 : 3;
          projectStageOverrides.set(projectId, nextStage);
          projectStatusOverrides.set(projectId, "pending");
          for (const chapterId of chapterIds) {
            emit("pipeline-chapter-status", { projectId, chapterId, stage: 2, stageName: "内容总结", operation: "summary", status: "completed", ignored: true, skipReason: "summary_failed_keep_original" });
            emit("pipeline-chapter-status", { projectId, chapterId, stage: 3, stageName: "场景识别", operation: "identification", status: "completed", ignored: true, skipReason: "summary_failed_keep_original" });
          }
          emit("pipeline-project-status", { projectId, status: "pending", currentStage: nextStage });
          emit("pipeline-stage-complete", { projectId, stage: 2, stageName: "内容总结", operation: "summary", skippedChapterCount: chapterIds.length });
          if (mode === "automatic") {
            emit("pipeline-stage-complete", { projectId, stage: 3, stageName: "场景识别", operation: "identification", skippedChapterCount: chapterIds.length });
          }
          return result({ success: true, chapterIds, nextStage });
        }
        case "repair_scene_locations": {
          const projectId = stringValue(value.projectId);
          const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace`);
          const chapters = (Array.isArray(workspace.chapters) ? workspace.chapters : []).map(record);
          const requestedIds = Array.isArray(value.chapterIds) ? value.chapterIds.map((item) => stringValue(item)).filter(Boolean) : [];
          const chapterIds = requestedIds.length ? requestedIds : chapters
            .filter((chapter) => summaryStageStatus(record(chapter.summary), "identification") !== "completed")
            .map((chapter) => stringValue(chapter.id));
          if (!chapterIds.length) return result(true);
          const repaired = await invoke("regenerate_summary", { projectId, chapterIds });
          if (!record(repaired).success) return repaired;
          if (value.retryRewrite !== false) {
            return invoke("start_rewrite_stage", { projectId, chapterIds });
          }
          return result(true);
        }
        case "get_export_statistics": {
          const projectId = stringValue(value.projectId);
          if (value.force === true) exportStatisticsLoading.delete(projectId);
          let pending = exportStatisticsLoading.get(projectId);
          if (!pending) {
            pending = (async () => {
              const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?view=index`);
              const source = record(workspace.source);
              const split = record(workspace.split);
              const payload = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/exports/statistics`, {
                method: "POST",
                body: JSON.stringify({ projectId, sourceId: source.id, sourceRevision: source.revision, splitRevision: split.revision,
                  mode: "full_with_original_fallback", includeShortCandidates: true, mergedTxt: true, mergedEpub: false }),
              });
              if (!payload.statistics || typeof record(payload.statistics).total !== "number") throw new Error("导出统计响应无效，请重试");
              return record(payload.statistics);
            })().finally(() => {
              if (exportStatisticsLoading.get(projectId) === pending) exportStatisticsLoading.delete(projectId);
            });
            exportStatisticsLoading.set(projectId, pending);
          }
          return result(await pending);
        }
        case "export_manual_project":
          return result(await exportProject(stringValue(value.projectId), false));
        case "export_illustrated_project": {
          const format = stringValue(value.format);
          if (format !== "txt" && format !== "epub") throw new Error("请选择 EPUB 或 TXT 导出格式");
          return result(await exportProject(stringValue(value.projectId), false, format));
        }
        case "export_chapter_summary":
          return result(await exportProject(stringValue(value.projectId), true));
        case "get_project_category_config":
        case "get_category_config": {
          const projectId = stringValue(value.projectId);
          if (compactWebImport) {
            const [payload, settings] = await Promise.all([
              options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?view=index`),
              readProjectSettings(options.requestJson, projectId),
            ]);
            return result(await fetchWebCategoryDisplayConfig(payload, settings));
          }
          const payload = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?summaryOnly=true`);
          const document = await fetchProjectTemplateDocument(projectId, record(payload.snapshot), undefined, "summary");
          const identification = record(document.identification);
          return result({
            ...identification,
            categories: categoryEntries(identification.categories),
          });
        }
        case "start_pipeline": {
          const startRequest = record(value.request);
          const projectId = stringValue(startRequest.projectId ?? value.projectId);
          if (!projectId) throw new Error("项目 ID 不能为空");
          // The legacy Continue button and the ordinary bottom Start button
          // share the same IPC command.  Carry the user action explicitly so
          // a cold restart at stage 2 never advances into scene
          // identification merely because all summaries happen to be ready.
          const continueToIdentification = startRequest.continueToIdentification === true
            || stringValue(startRequest.action).toLowerCase() === "continue-identification";
          const automaticExecution = automaticExecutions.get(projectId);
          const rewriteExecution = rewriteExecutions.get(projectId);
          const summaryExecution = summaryExecutions.get(projectId);
          const identificationExecution = identificationExecutions.get(projectId);
          if ((automaticExecutions.has(projectId) && !automaticExecutions.get(projectId)?.cancelRequested)
            || (rewriteExecutions.has(projectId) && !rewriteExecutions.get(projectId)?.cancelRequested)
            || (summaryExecutions.has(projectId) && !summaryExecutions.get(projectId)?.cancelRequested)
            || (identificationExecutions.has(projectId) && !identificationExecutions.get(projectId)?.cancelRequested)) {
            return result({ alreadyRunning: true });
          }
          const executionEpoch = nextProjectExecutionEpoch(projectId);
          commandEpoch = executionEpoch;
          projectCancellationFences.delete(projectId);
          if (automaticExecution?.cancelRequested
            || rewriteExecution?.cancelRequested
            || summaryExecution?.cancelRequested
            || identificationExecution?.cancelRequested) {
            clearProjectRetryState(projectId);
          }
          const startEmit = (event: string, payload: unknown, force = false): void => {
            emit(event, payload, force, executionEpoch);
          };
          // Recovery/settings reads are already part of this Start. Fence
          // concurrent project refreshes before the first await so they cannot
          // restore the previous pending state during startup.
          projectStatusOverrides.set(projectId, "running");
          startEmit("pipeline-project-status", { projectId, status: "running", currentStage: projectStageOverrides.get(projectId) ?? 2 });
          // Every explicit workbench Start is a recovery boundary. Refresh
          // only the provider binding used by the worker; the source, split,
          // and template remain tied to the durable run snapshot. This also
          // covers a cold restart, where the bridge has no in-memory error map
          // left to tell a fresh Start from a retry of a timed-out run.
          const useCurrentSummaryModel = true;
          hydrateRewriteResumeState(projectId);
          const preservedRewriteResults = rewriteSceneResults.get(projectId);
          const preservedRewriteOutcomes = rewriteChapterOutcomes.get(projectId);
          await prepareProjectExecutionStart(projectId, true);
          if (!isCurrentProjectExecution(projectId, executionEpoch)) return result({ cancelled: true });
          const [startWorkspace, startSettings] = await Promise.all([
            options.requestJson<Record<string, unknown>>(
              compactWebImport
                ? executionWorkspacePath(projectId)
                : `/api/projects/${encodeURIComponent(projectId)}/workspace?summaryOnly=true`,
            ),
            readProjectSettings(options.requestJson, projectId),
          ]);
          if (!isCurrentProjectExecution(projectId, executionEpoch)) return result({ cancelled: true });
          const startSnapshot = record(startWorkspace.snapshot);
          const startConfig = parseJson(startSnapshot.configJson ?? startSnapshot.config_json);
          const processingMode = projectProcessingMode(
            startSettings,
            startSnapshot.mode
              ?? startSnapshot.processingMode
              ?? startConfig.processingMode
              ?? startConfig.mode,
          );
          if (!projectStageOverrides.has(projectId)) {
            const skippedChapterIds = await readSummarySkipChapterIds(options.requestJson, projectId);
            applyInferredProjectProgress(record(startWorkspace.project), startWorkspace, skippedChapterIds);
          }
          const currentStage = projectStageOverrides.get(projectId) ?? 2;
          // A Start after pause/restart is always a resume boundary for
          // rewrite products, even when the shared scheduler had temporarily
          // exposed stage 2/3 while no rewrite worker owned a slot. Restore
          // the validated partial results regardless of the inferred stage;
          // runRewrite checks their source/settings binding before use.
          if (preservedRewriteResults) rewriteSceneResults.set(projectId, preservedRewriteResults);
          if (preservedRewriteOutcomes) rewriteChapterOutcomes.set(projectId, preservedRewriteOutcomes);
          // Start is a fresh retry boundary for unfinished work. Preserve
          // successful plans, allocations, and scenes while resetting only
          // the persisted retry counters used by pending tasks.
          if (webExecutionLeaseEnabled) await resetWebRewriteActivity(projectId);
          clearRewriteRetryCounts(projectId);
          resetRewriteFailureState(projectId);
          // A new explicit Start owns the next execution epoch. Do not let a
          // previous provider error remain visible after the durable recovery
          // transaction has reopened the selected stage.
          projectErrorOverrides.delete(projectId);
          projectStatusOverrides.set(projectId, "running");
          startEmit("pipeline-project-status", { projectId, status: "running", currentStage });
          if (currentStage >= 5) {
            await exportProject(projectId, false);
            if (!isCurrentProjectExecution(projectId, executionEpoch)) return result({ cancelled: true });
            projectStageOverrides.set(projectId, 0);
            projectStatusOverrides.set(projectId, "completed");
            startEmit("pipeline-project-status", { projectId, status: "completed", currentStage: 0 });
            startEmit("pipeline-complete", { projectId });
            return result(true);
          }
          if (processingMode === "automatic" && currentStage < 5) {
            await runAutomatic(projectId, useCurrentSummaryModel, executionEpoch);
            if (!isCurrentProjectExecution(projectId, executionEpoch)) return result({ cancelled: true });
            if ((projectStageOverrides.get(projectId) ?? 2) < 5) return result(true);
            projectStageOverrides.set(projectId, 5);
            projectStatusOverrides.set(projectId, (automaticFailureCounts.get(projectId) ?? 0) > 0 ? "completed_with_issues" : "pending");
            startEmit("pipeline-project-status", { projectId, status: projectStatusOverrides.get(projectId), currentStage: 5, processingMode: "automatic" });
            return result(true);
          }
          if (processingMode !== "automatic" && currentStage === 2 && continueToIdentification) {
            const summaryProgress = inspectSummaryProgress(
              startWorkspace,
              await readSummarySkipChapterIds(options.requestJson, projectId),
            );
            if (!isCurrentProjectExecution(projectId, executionEpoch)) return result({ cancelled: true });
            const summaryRun = record(startWorkspace.summaryRun ?? startWorkspace.summary_run);
            const processStage = stringValue(
              summaryRun.processStage
                ?? summaryRun.process_stage
                ?? record(startWorkspace.workspace).stage,
              "summary",
            ).toLowerCase();
            if (summaryProgress.summaryReady && processStage === "summary") {
              projectStageOverrides.set(projectId, 3);
              // Continue is a navigation boundary in semi-automatic mode.
              // Entering the identification panel must not submit provider
              // work; the user presses that panel's Start button explicitly.
              await persistWorkbenchStage(projectId, 3);
              projectStatusOverrides.set(projectId, "pending");
              startEmit("pipeline-project-status", { projectId, status: "pending", currentStage: 3 });
              return result(true);
            }
          }
          if (currentStage >= 4) {
            if (rewriteExecutions.has(projectId)) return result(true);
            const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace`);
            const skippedChapterIds = await readSummarySkipChapterIds(options.requestJson, projectId);
            // A completed rewrite batch may contain provider failures or
            // quality-short results. Those chapters are intentionally kept as
            // original-text fallbacks and remain available to their separate
            // retry buttons; they must not block the explicit Continue action.
            if (rewriteBatchTerminal.get(projectId) === true || workspaceRewriteIsReady(workspace, skippedChapterIds)) {
              if (!isCurrentProjectExecution(projectId, executionEpoch)) return result({ cancelled: true });
              projectStageOverrides.set(projectId, 5);
              projectStatusOverrides.set(projectId, "pending");
              startEmit("pipeline-project-status", { projectId, status: "pending", currentStage: 5 });
              return result(true);
            }
            await executeRewrite(projectId, undefined, {
              ...(await rewriteExecutionOptionsForProject(projectId)),
            });
            if (!isCurrentProjectExecution(projectId, executionEpoch)) return result({ cancelled: true });
            const recoveryStage = rewriteRecoveryStages.get(projectId);
            rewriteRecoveryStages.delete(projectId);
            // Completing generation leaves the project on rewrite.  The
            // legacy Continue button calls start_pipeline again and advances
            // to merge through the workspaceRewriteIsReady branch above.
            projectStageOverrides.set(projectId, recoveryStage ?? 4);
            projectStatusOverrides.set(projectId, "pending");
            startEmit("pipeline-project-status", { projectId, status: "pending", currentStage: projectStageOverrides.get(projectId) });
            return result(true);
          }
          if (currentStage === 3) {
            const nextStage = await ensureSemiAutomaticIdentification(projectId, undefined, useCurrentSummaryModel, executionEpoch);
            if (!isCurrentProjectExecution(projectId, executionEpoch)) return result({ cancelled: true });
            projectStageOverrides.set(projectId, nextStage === 2 ? 2 : 3);
            projectStatusOverrides.set(projectId, "pending");
            startEmit("pipeline-project-status", { projectId, status: "pending", currentStage: nextStage === 2 ? 2 : 3 });
            return result(true);
          }
          const nextStage = await runSummary(projectId, "summary", new Map(), useCurrentSummaryModel);
          if (!isCurrentProjectExecution(projectId, executionEpoch)) return result({ cancelled: true });
          projectStageOverrides.set(projectId, nextStage);
          projectStatusOverrides.set(projectId, "pending");
          startEmit("pipeline-project-status", { projectId, status: "pending", currentStage: nextStage });
          return result(true);
        }
        case "start_rewrite_stage": {
          const projectId = stringValue(value.projectId);
          if (!projectId) throw new Error("项目 ID 不能为空");
          const existingRewriteExecution = rewriteExecutions.get(projectId);
          if (existingRewriteExecution && !existingRewriteExecution.cancelRequested) return result(true);
          const executionEpoch = nextProjectExecutionEpoch(projectId);
          commandEpoch = executionEpoch;
          projectCancellationFences.delete(projectId);
          if (existingRewriteExecution?.cancelRequested) clearProjectRetryState(projectId);
          const startEmit = (event: string, payload: unknown, force = false): void => {
            emit(event, payload, force, executionEpoch);
          };
          // Re-entering the rewrite stage is also a resume boundary. Preserve
          // successful scene results and allocation data for this project.
          await prepareProjectExecutionStart(projectId, false);
          if (!isCurrentProjectExecution(projectId, executionEpoch)) return result({ cancelled: true });
          // A rewrite can be restarted after the user has already visited
          // merge output. Pin the bridge-owned stage back to rewrite before
          // any refresh or provider request can observe the old stage-5
          // checkpoint. Otherwise a concurrent chapter refresh can make the
          // completed run appear to have advanced to merge automatically.
          projectStageOverrides.set(projectId, 4);
          projectStatusOverrides.set(projectId, "running");
          startEmit("pipeline-project-status", { projectId, status: "running", currentStage: 4 });
          projectErrorOverrides.delete(projectId);
          const chapterIds = Array.isArray(value.chapterIds) ? new Set(value.chapterIds.map((chapterId) => stringValue(chapterId)).filter(Boolean)) : undefined;
          await executeRewrite(projectId, chapterIds?.size ? chapterIds : undefined, {
            ...(await rewriteExecutionOptionsForProject(projectId)),
          });
          if (!isCurrentProjectExecution(projectId, executionEpoch)) return result({ cancelled: true });
          const recoveryStage = rewriteRecoveryStages.get(projectId);
          rewriteRecoveryStages.delete(projectId);
          // The rewrite command never advances automatically.  The legacy
          // Continue button is the only transition into merge output.
          const nextStage = recoveryStage ?? 4;
          projectStageOverrides.set(projectId, nextStage);
          projectStatusOverrides.set(projectId, "pending");
          startEmit("pipeline-project-status", { projectId, status: "pending", currentStage: nextStage });
          return result(true);
        }
        case "retry_failed":
        case "regenerate_rewrite": {
          const projectId = stringValue(value.projectId);
          if (!projectId) throw new Error("项目 ID 不能为空");
          hydrateRewriteResumeState(projectId);
          const requestedIds = Array.isArray(value.chapterIds)
            ? new Set(value.chapterIds.map((chapterId) => stringValue(chapterId)).filter(Boolean))
            : new Set<string>();
          const rewriteOnly = value.rewriteOnly === true;
          const qualityRetry = value.qualityRetry === true;
          // Quality retries must be derived from the durable workspace as well
          // as the caller's chapter cache.  A completed automatic run can leave
          // the legacy chapter list stale, which previously made the button
          // report that no chapters needed retry even though currentRewrite
          // still carried a `too_short` quality result.
          if (command === "retry_failed" && rewriteOnly && value.qualityRetry === true) {
            try {
              const workspace = await options.requestJson<Record<string, unknown>>(executionWorkspacePath(projectId));
              const chapters = Array.isArray(workspace.chapters) ? workspace.chapters.map(record) : [];
              for (const chapter of chapters) {
                const rewrite = record(chapter.currentRewrite ?? chapter.current_rewrite);
                const evaluation = record(
                  rewrite.qualityEvaluation
                    ?? rewrite.quality_evaluation
                    ?? rewrite.evaluation
                    ?? rewrite.quality,
                );
                const status = stringValue(
                  evaluation.status ?? rewrite.qualityStatus ?? rewrite.quality_status,
                ).trim().toLowerCase();
                if (status === "too_short") {
                  const chapterId = stringValue(chapter.id);
                  if (chapterId) requestedIds.add(chapterId);
                }
              }
            } catch {
              // Preserve explicit IDs when a workspace refresh races a retry.
            }
          }
          const automaticExecution = automaticExecutions.get(projectId);
          const identificationOnly = value.identificationOnly === true;
          if (command === "retry_failed" && rewriteOnly && requestedIds.size === 0) {
            if (compactWebImport && webObservedProject === projectId) for (const [chapterId, outcome] of webObservedOutcomes) {
              if (outcome.status === "error") requestedIds.add(chapterId);
            }
            for (const [chapterId, outcome] of rewriteChapterOutcomes.get(projectId) ?? []) {
              if (rewriteFailureStatuses.has(stringValue(outcome.status).toLowerCase())) requestedIds.add(chapterId);
            }
            const workspace = await options.requestJson<Record<string, unknown>>(executionWorkspacePath(projectId));
            for (const chapter of (Array.isArray(workspace.chapters) ? workspace.chapters : []).map(record)) {
              if (isTechnicalRewriteFailure(record(chapter.currentRewrite ?? chapter.current_rewrite), chapter)) requestedIds.add(stringValue(chapter.id));
            }
            if (requestedIds.size === 0) return failure("没有可重试的改写章节，请刷新后重试", "REWRITE_RETRY_NOT_FOUND");
          }
          if (command === "retry_failed" && rewriteOnly && automaticExecution && !automaticExecution.cancelRequested && !automaticExecution.terminal) {
            let rewriteExecution = rewriteExecutions.get(projectId);
            const newIds = new Set([...requestedIds].filter(chapterId => !automaticExecution.retrying.has(`4:${chapterId}`)
              && !rewriteExecution?.activeChapterIds.has(chapterId) && !rewriteExecution?.pendingChapters?.has(chapterId)));
            if (qualityRetry && newIds.size) await resetQualityRetryProducts(projectId, newIds);
            if (webExecutionLeaseEnabled) {
              await resetWebRewriteActivity(projectId, newIds);
              if (automaticExecutions.get(projectId) !== automaticExecution || automaticExecution.terminal) {
                return invokeCore(command, { ...value, chapterIds: [...requestedIds] }, transportOptions);
              }
            }
            clearRewriteRetryCounts(projectId, newIds);
            resetRewriteFailureState(projectId, newIds);
            const outcomes = rewriteChapterOutcomes.get(projectId) ?? new Map<string, Record<string, unknown>>();
            rewriteChapterOutcomes.set(projectId, outcomes);
            for (const chapterId of newIds) {
              const key = `4:${chapterId}`;
              automaticExecution.failed.delete(chapterId);
              automaticExecution.terminalRewriteSceneFailures.delete(chapterId);
              automaticExecution.retryReadyAt.delete(key);
              automaticExecution.rewriteRetries.delete(chapterId);
               // A quality-short chapter already has a published, usable
               // revision. Force this explicit repair through planning instead
               // of letting the resumable-rewrite fence treat it as complete.
               if (rewriteExecution) {
                 rewriteExecution.forceChapterIds ??= new Set();
                 rewriteExecution.forceChapterIds.add(chapterId);
               }
              automaticExecution.retrying.add(key);
              const chapterTitle = stringValue(outcomes.get(chapterId)?.chapterTitle, chapterId);
              outcomes.set(chapterId, { status: "queued", chapterTitle });
              emit("pipeline-chapter-status", { projectId, chapterId, chapterTitle, stage: 4, stageName: "AI改写", operation: "rewrite", status: "queued" }, false, automaticExecution.epoch);
            }
            persistRewriteResumeState(projectId);
            automaticExecution.wakeScheduler?.();
            return result({ queued: true, chapterIds: [...requestedIds], alreadyQueued: newIds.size === 0 });
          }
          if (command === "regenerate_rewrite" && automaticExecution && !automaticExecution.cancelRequested && !automaticExecution.terminal) {
            if (!requestedIds.size) return failure("请选择要重新改写的章节", "REWRITE_CHAPTER_REQUIRED");
            const requestedWorkspace = await options.requestJson<Record<string, unknown>>(executionWorkspacePath(projectId));
            const availableChapterIds = new Set(
              (Array.isArray(requestedWorkspace.chapters) ? requestedWorkspace.chapters : [])
                .map(record)
                .map((chapter) => stringValue(chapter.id))
                .filter(Boolean),
            );
            const missingChapterIds = [...requestedIds].filter((chapterId) => !availableChapterIds.has(chapterId));
            if (missingChapterIds.length) return failure(`重写章节不存在：${missingChapterIds.join("、")}`, "REWRITE_RETRY_NOT_FOUND");
            // Keep the request inside the automatic execution so it shares the
            // configured pool. Priority 6 is reserved for this explicit user
            // action and is admitted before retry and ordinary rewrite work.
            let rewriteExecution = rewriteExecutions.get(projectId);
            // A chapter can already have a scheduler reservation or sit in the
            // ordinary rewrite backlog when the user clicks “重新改写”.  That
            // reservation is not a manual request: promote it into the FIFO
            // user lane instead of acknowledging it as an already-queued
            // duplicate.  Only a chapter whose worker has actually started is
            // a duplicate at this point.
            const newIds = new Set([...requestedIds].filter((chapterId) => (
              !automaticExecution.manualRewriteOrder.includes(chapterId)
              && !rewriteExecution?.activeChapterIds.has(chapterId)
            )));
            if (newIds.size === 0) return result({ queued: true, chapterIds: [...requestedIds], alreadyQueued: true, priority: "user" });
            for (const chapterId of newIds) {
              automaticExecution.manualRewriteOrder.push(chapterId);
              automaticExecution.manualRewriteQueue.add(chapterId);
              automaticExecution.manualRewriteDispatchStarted.delete(chapterId);
            }
            persistManualRewriteQueueOrder(projectId, automaticExecution.manualRewriteOrder);
            await clearDurableRewriteCheckpoints(projectId, newIds);
            if (automaticExecutions.get(projectId) !== automaticExecution || automaticExecution.cancelRequested || automaticExecution.terminal) {
              for (const chapterId of newIds) removeManualRewriteChapter(automaticExecution, chapterId);
              return invokeCore(command, { ...value, chapterIds: [...requestedIds] }, transportOptions);
            }
            const rewriteExecutionAfterPreparation = rewriteExecutions.get(projectId);
            if (!rewriteExecutionAfterPreparation
              || rewriteExecutionAfterPreparation !== rewriteExecution
              || rewriteExecutionAfterPreparation.closing
              || rewriteExecutionAfterPreparation.acceptingWork === false
              || rewriteExecutionAfterPreparation.cancelRequested) {
              // Keep the manual order alive. The automatic scheduler will
              // hand it to a fresh worker instead of appending to a closing
              // worker that can no longer wake its dispatcher.
              rewriteExecution = undefined;
            }
            const attempts = rewriteSceneResults.get(projectId);
            const outcomes = rewriteChapterOutcomes.get(projectId) ?? new Map<string, Record<string, unknown>>();
            rewriteChapterOutcomes.set(projectId, outcomes);
            if (rewriteExecution) {
              const candidateRewriteExecution = rewriteExecution;
              candidateRewriteExecution.pendingChapters ??= new Map();
              candidateRewriteExecution.pendingPriorities ??= new Set();
              candidateRewriteExecution.forceChapterIds ??= new Set();
              const queuedChapterIds = new Set(
                [...newIds].filter((chapterId) => !candidateRewriteExecution.activeChapterIds.has(chapterId)),
              );
              let workspaceChapters = new Map<string, Record<string, unknown>>();
              if ([...queuedChapterIds].some((chapterId) => !candidateRewriteExecution.pendingChapters?.has(chapterId))) {
                const workspace = await options.requestJson<Record<string, unknown>>(executionWorkspacePath(projectId));
                workspaceChapters = new Map(
                  (Array.isArray(workspace.chapters) ? workspace.chapters : [])
                    .map(record)
                    .map((chapter) => [stringValue(chapter.id), chapter]),
                );
                const liveRewriteExecution = rewriteExecutions.get(projectId);
                if (!liveRewriteExecution || liveRewriteExecution !== candidateRewriteExecution
                  || liveRewriteExecution.closing
                  || liveRewriteExecution.acceptingWork === false
                  || liveRewriteExecution.cancelRequested) {
                  rewriteExecution = undefined;
                }
              }
              const attachedRewriteExecution = rewriteExecution === candidateRewriteExecution
                ? candidateRewriteExecution
                : undefined;
              for (const chapterId of attachedRewriteExecution ? queuedChapterIds : []) {
                if (attachedRewriteExecution!.activeChapterIds.has(chapterId)) continue;
                const chapter = attachedRewriteExecution!.pendingChapters?.get(chapterId) ?? workspaceChapters.get(chapterId);
                if (!chapter) continue;
                attachedRewriteExecution!.chapterIds?.add(chapterId);
                attachedRewriteExecution!.pendingChapters?.set(chapterId, chapter);
                attachedRewriteExecution!.pendingPriorities?.add(chapterId);
                attachedRewriteExecution!.forceChapterIds?.add(chapterId);
                // The dynamic worker now owns this queue entry. Keep the
                // manual order until the chapter reaches a terminal result.
                automaticExecution.manualRewriteQueue.delete(chapterId);
                automaticExecution.queuedRewrite.add(`4:${chapterId}`);
                const chapterTitle = stringValue(chapter.title, chapterId);
                for (const [key, task] of automaticExecution.rewriteTaskLogs) {
                  if (task.chapterId === chapterId) automaticExecution.rewriteTaskLogs.delete(key);
                }
                automaticExecution.rewriteTaskLogs.set(
                  activeTaskLogKey(activeTaskLog(4, chapterId, chapterTitle, "queued")),
                  activeTaskLog(4, chapterId, chapterTitle, "queued"),
                );
              }
              if (rewriteExecution) {
                rewriteExecution.closing = false;
                rewriteExecution.acceptingWork = true;
                rewriteExecution.publishProgress?.();
                rewriteExecution.onWorkAvailable?.();
              }
            }
            for (const chapterId of newIds) {
              attempts?.delete(chapterId);
              automaticExecution.terminalRewriteSceneFailures.delete(chapterId);
              automaticExecution.publishedRewriteSeen.delete(chapterId);
              automaticExecution.failed.delete(chapterId);
              automaticExecution.retryReadyAt.delete(`4:${chapterId}`);
              const previous = outcomes.get(chapterId);
              outcomes.set(chapterId, {
                ...previous,
                status: "queued",
                chapterTitle: stringValue(previous?.chapterTitle, chapterId),
                manual: true,
              });
              emit("pipeline-chapter-status", {
                projectId,
                chapterId,
                stage: 4,
                stageName: "AI改写",
                operation: "rewrite",
                status: "queued",
                priority: "user",
                manual: true,
              }, false, automaticExecution.epoch);
            }
            persistRewriteResumeState(projectId);
            automaticExecution.wakeScheduler?.();
            return result({ queued: true, chapterIds: [...requestedIds], alreadyQueued: false, priority: "user" });
          }
          if (command === "regenerate_rewrite" && rewriteExecutions.has(projectId)) {
            if (!requestedIds.size) return failure("请选择要重新改写的章节", "REWRITE_CHAPTER_REQUIRED");
            const epoch = projectExecutionEpochs.get(projectId);
            const execution = rewriteExecutions.get(projectId);
            if (!execution || projectCancellationFences.has(projectId) || projectExecutionEpochs.get(projectId) !== epoch || execution.cancelRequested) {
              return failure("任务已暂停，请重新开始后重试", "REWRITE_CANCELLED");
            }
            const continueOpenRewriteExecution = async (): Promise<boolean> => {
              if (rewriteExecutions.get(projectId) !== execution || execution.cancelRequested) return false;
              if (execution.acceptingWork !== false && execution.closing !== true) return true;
              // The worker may have observed an empty queue in the same turn
              // that this command arrived. Wait for its completion fence so a
              // manual request is handed to the next worker instead of being
              // left as a UI-only queued row.
              await execution.completion?.catch(() => undefined);
              return rewriteExecutions.get(projectId) === execution
                && !execution.cancelRequested
                && execution.acceptingWork !== false
                && execution.closing !== true;
            };
            if (!await continueOpenRewriteExecution()) {
              if (execution.cancelRequested) return failure("任务已暂停，请重新开始后重试", "REWRITE_CANCELLED");
              return invokeCore(command, { ...value, chapterIds: [...requestedIds] }, transportOptions);
            }
            const workspace = await options.requestJson<Record<string, unknown>>(executionWorkspacePath(projectId));
            if (!await continueOpenRewriteExecution()) {
              if (execution.cancelRequested) return failure("任务已暂停，请重新开始后重试", "REWRITE_CANCELLED");
              return invokeCore(command, { ...value, chapterIds: [...requestedIds] }, transportOptions);
            }
            const chapters = new Map((Array.isArray(workspace.chapters) ? workspace.chapters : []).map(record).map((chapter) => [stringValue(chapter.id), chapter]));
            if ([...requestedIds].some((chapterId) => !chapters.has(chapterId))) return failure("重试章节不存在，请刷新后重试", "REWRITE_RETRY_NOT_FOUND");
            const newIds = new Set([...requestedIds].filter((chapterId) => (
              !execution.activeChapterIds.has(chapterId)
              && !execution.retryChapterIds.has(chapterId)
              // An ordinary queued chapter can be promoted to the manual
              // priority lane. A chapter already marked as prioritized is a
              // genuine duplicate click.
              && !execution.pendingPriorities?.has(chapterId)
            )));
            if (newIds.size === 0) return result({ queued: true, chapterIds: [...requestedIds], alreadyQueued: true, priority: "user" });
            execution.pendingPriorities ??= new Set();
            for (const chapterId of newIds) execution.pendingPriorities.add(chapterId);
            await clearDurableRewriteCheckpoints(projectId, newIds);
            if (!await continueOpenRewriteExecution()) {
              for (const chapterId of newIds) execution.pendingPriorities.delete(chapterId);
              if (execution.cancelRequested) return failure("任务已暂停，请重新开始后重试", "REWRITE_CANCELLED");
              return invokeCore(command, { ...value, chapterIds: [...requestedIds] }, transportOptions);
            }
            execution.pendingChapters ??= new Map();
            execution.forceChapterIds ??= new Set();
            const outcomes = rewriteChapterOutcomes.get(projectId) ?? new Map<string, Record<string, unknown>>();
            rewriteChapterOutcomes.set(projectId, outcomes);
            for (const chapterId of newIds) {
              const chapter = chapters.get(chapterId)!;
              const chapterTitle = stringValue(chapter.title, chapterId);
              execution.chapterIds?.add(chapterId);
              execution.pendingChapters.set(chapterId, chapter);
              execution.pendingPriorities.add(chapterId);
              execution.forceChapterIds.add(chapterId);
              outcomes.set(chapterId, { status: "queued", chapterTitle, manual: true });
              for (const [key, task] of execution.taskLogs ?? []) if (task.chapterId === chapterId) execution.taskLogs?.delete(key);
              execution.taskLogs?.set(activeTaskLogKey(activeTaskLog(4, chapterId, chapterTitle, "queued")), activeTaskLog(4, chapterId, chapterTitle, "queued"));
              emit("pipeline-chapter-status", { projectId, chapterId, chapterTitle, stage: 4, stageName: "AI改写", operation: "rewrite", status: "queued", priority: "user", manual: true }, false, execution.epoch);
            }
            execution.closing = false;
            execution.acceptingWork = true;
            persistRewriteResumeState(projectId);
            execution.publishProgress?.();
            execution.onWorkAvailable?.();
            return result({ queued: true, chapterIds: [...requestedIds], alreadyQueued: false, priority: "user" });
          }
          if (command === "retry_failed" && rewriteOnly && rewriteExecutions.has(projectId)) {
            const epoch = projectExecutionEpochs.get(projectId);
            const workspace = await options.requestJson<Record<string, unknown>>(executionWorkspacePath(projectId));
            const execution = rewriteExecutions.get(projectId);
            if (projectCancellationFences.has(projectId) || projectExecutionEpochs.get(projectId) !== epoch || execution?.cancelRequested) {
              return failure("任务已暂停，请重新开始后重试", "REWRITE_CANCELLED");
            }
            if (execution) {
              if (execution.acceptingWork === false) return failure("当前任务正在结束，请稍后重试", "REWRITE_BUSY");
              const chapters = new Map((Array.isArray(workspace.chapters) ? workspace.chapters : []).map(record).map(chapter => [stringValue(chapter.id), chapter]));
              if ([...requestedIds].some(chapterId => !chapters.has(chapterId))) return failure("重试章节不存在，请刷新后重试", "REWRITE_RETRY_NOT_FOUND");
              const newIds = new Set([...requestedIds].filter(chapterId => !execution.activeChapterIds.has(chapterId) && !execution.retryChapterIds.has(chapterId)));
              if (qualityRetry && newIds.size) await resetQualityRetryProducts(projectId, newIds);
              if (webExecutionLeaseEnabled) {
                await resetWebRewriteActivity(projectId, newIds);
                if (rewriteExecutions.get(projectId) !== execution) {
                  return invokeCore(command, { ...value, chapterIds: [...requestedIds] }, transportOptions);
                }
              }
              clearRewriteRetryCounts(projectId, newIds);
              resetRewriteFailureState(projectId, newIds);
              execution.pendingChapters ??= new Map();
              execution.pendingPriorities ??= new Set();
              execution.forceChapterIds ??= new Set();
              const outcomes = rewriteChapterOutcomes.get(projectId) ?? new Map<string, Record<string, unknown>>();
              rewriteChapterOutcomes.set(projectId, outcomes);
              for (const chapterId of newIds) {
                const chapter = chapters.get(chapterId)!;
                const chapterTitle = stringValue(chapter.title, chapterId);
                execution.chapterIds?.add(chapterId);
                execution.retryChapterIds.add(chapterId);
                execution.pendingChapters.set(chapterId, chapter);
                execution.pendingPriorities.add(chapterId);
                execution.forceChapterIds.add(chapterId);
                outcomes.set(chapterId, { status: "queued", chapterTitle });
                for (const [key, task] of execution.taskLogs ?? []) if (task.chapterId === chapterId) execution.taskLogs?.delete(key);
                const task = activeTaskLog(4, chapterId, chapterTitle, "queued");
                execution.taskLogs?.set(activeTaskLogKey(task), task);
                emit("pipeline-chapter-status", { projectId, chapterId, chapterTitle, stage: 4, stageName: "AI改写", operation: "rewrite", status: "queued" }, false, execution.epoch);
              }
              persistRewriteResumeState(projectId);
              execution.publishProgress?.();
              execution.onWorkAvailable?.();
              return result({ queued: true, chapterIds: [...requestedIds], alreadyQueued: newIds.size === 0 });
            }
          }
          projectCancellationFences.delete(projectId);
          await prepareProjectExecutionStart(projectId, false);
          if (command === "retry_failed" && !rewriteOnly) {
            const workspace = await options.requestJson<Record<string, unknown>>(executionWorkspacePath(projectId));
            const skippedChapterIds = await readSummarySkipChapterIds(options.requestJson, projectId);
            const progress = inspectSummaryProgress(workspace, skippedChapterIds);
            if (!progress.identificationReady) {
              const failedRetryIds = identificationOnly
                ? progress.failureDetails.filter((failure) => failure.stage === 3).map((failure) => failure.chapterId).filter(Boolean)
                : progress.failedChapterIds;
              const retryChapterIds = requestedIds.size ? [...requestedIds] : failedRetryIds;
              if (retryChapterIds.length > 0) {
                // A previous run may still be draining after the user moved
                // forward and returned to summary. Stop it first so the
                // per-chapter regeneration can acquire the summary lock.
                const settledStatus = await stopActiveSummaryRun(projectId);
                if (settledStatus && !["paused", ...summaryTerminalStatuses].includes(settledStatus)) {
                  return failure("上一轮总结仍在停止，请稍后再重试", "SUMMARY_BUSY");
                }
                return invoke("regenerate_summary", {
                  projectId,
                  chapterIds: retryChapterIds,
                  identificationOnly,
                  ...(value.summaryOnly === true && !identificationOnly ? { summaryOnly: true, stage: "summary" } : {}),
                });
              }
              projectStatusOverrides.set(projectId, "running");
              emit("pipeline-project-status", { projectId, status: "running", currentStage: progress.nextStage });
              const retrySnapshot = record(workspace.snapshot);
              const retryConfig = parseJson(retrySnapshot.configJson ?? retrySnapshot.config_json);
              const retryMode = normalizeProcessingMode(
                retrySnapshot.mode
                  ?? retrySnapshot.processingMode
                  ?? retryConfig.processingMode
                  ?? retryConfig.mode,
              );
              const retryPhase: SummaryPhase = retryMode === "automatic"
                ? "all"
                : identificationOnly || progress.summaryReady ? "identification" : "summary";
              const nextStage = await runSummary(projectId, retryPhase, new Map(), true);
              projectStageOverrides.set(projectId, nextStage);
              projectStatusOverrides.set(projectId, "pending");
              emit("pipeline-project-status", { projectId, status: "pending", currentStage: nextStage });
              return result(true);
            }
            if (identificationOnly) {
              // A stale identification retry button must not turn a completed
              // identification lane into a rewrite request.
              projectStageOverrides.set(projectId, 3);
              projectStatusOverrides.set(projectId, "pending");
              emit("pipeline-project-status", { projectId, status: "pending", currentStage: 3 });
              return result(true);
            }
          }
          if (rewriteExecutions.has(projectId)) return result(true);
          if (command === "regenerate_rewrite") {
            // Explicit regeneration, including quality repair, starts a new
            // attempt. Technical retries alone may reuse partial successes.
            const attempts = rewriteSceneResults.get(projectId);
            if (requestedIds.size) requestedIds.forEach((chapterId) => attempts?.delete(chapterId));
            else rewriteSceneResults.delete(projectId);
            const outcomes = rewriteChapterOutcomes.get(projectId);
            if (requestedIds.size) requestedIds.forEach((chapterId) => outcomes?.delete(chapterId));
            else rewriteChapterOutcomes.delete(projectId);
            await clearDurableRewriteCheckpoints(projectId, requestedIds.size ? requestedIds : undefined);
            persistRewriteResumeState(projectId);
          }
          // The legacy "重试失败章节" action is the technical-failure lane.
          // A too-short candidate is a valid model response with a quality
          // result, so it must remain exclusive to "重试字数不达标章节".
          if (requestedIds.size === 0) try {
            for (const [chapterId, outcome] of rewriteChapterOutcomes.get(projectId) ?? []) {
              if (["error", "failed", "cancelled", "stale"].includes(stringValue(outcome.status).toLowerCase())) {
                requestedIds.add(chapterId);
              }
            }
            const workspace = await options.requestJson<Record<string, unknown>>(executionWorkspacePath(projectId));
            const chapters = Array.isArray(workspace.chapters) ? workspace.chapters.map(record) : [];
            for (const chapter of chapters) {
              const chapterId = stringValue(chapter.id);
              if (!chapterId) continue;
              const rewrite = record(chapter.currentRewrite ?? chapter.current_rewrite);
              if (isTechnicalRewriteFailure(rewrite, chapter)) requestedIds.add(chapterId);
            }
          } catch {
            // Preserve explicit IDs when a workspace refresh races this read.
            // The retry command will surface a later workspace error if the
            // list cannot be refreshed.
          }
          // The chapter-level retry button is a technical rewrite retry lane.
          // Never turn a missing failure record into an implicit whole-project
          // rewrite: that would repeat successful allocations and scenes. The
          // durable resume record is the source of truth for a failed scene;
          // if it is unavailable, ask the user to refresh/recover instead.
          if (value.rewriteOnly === true && requestedIds.size === 0) {
            return failure("没有可重试的改写章节，请刷新后重试", "REWRITE_RETRY_NOT_FOUND");
          }
          if (qualityRetry && requestedIds.size) await resetQualityRetryProducts(projectId, requestedIds);
          // Technical retry starts a new independent retry budget for the
          // selected unfinished chapters while retaining their successful
          // scene products and allocation checkpoint.
          if (webExecutionLeaseEnabled) await resetWebRewriteActivity(projectId, requestedIds.size ? requestedIds : undefined);
          clearRewriteRetryCounts(projectId, requestedIds.size ? requestedIds : undefined);
          resetRewriteFailureState(projectId, requestedIds.size ? requestedIds : undefined);
          projectStatusOverrides.set(projectId, "running");
          projectStageOverrides.set(projectId, 4);
          emit("pipeline-project-status", { projectId, status: "running", currentStage: 4 });
          let rewriteReady = await executeRewrite(projectId, requestedIds.size ? requestedIds : undefined, {
            ...(await rewriteExecutionOptionsForProject(projectId)),
            ...(qualityRetry ? { forceChapterIds: new Set(requestedIds) } : {}),
          });
          if (rewriteReady) {
            try {
              const refreshedWorkspace = await options.requestJson<Record<string, unknown>>(executionWorkspacePath(projectId));
              const skippedChapterIds = await readSummarySkipChapterIds(options.requestJson, projectId);
              rewriteReady = rewriteBatchTerminal.get(projectId) === true
                || workspaceRewriteIsReady(refreshedWorkspace, skippedChapterIds);
            } catch {
              // The batch terminal marker is local to this bridge session. If
              // the refresh races a provider publication, keep that marker as
              // the source of truth instead of hiding a valid Continue action.
              rewriteReady = rewriteBatchTerminal.get(projectId) === true;
            }
          }
          const recoveryStage = rewriteRecoveryStages.get(projectId);
          rewriteRecoveryStages.delete(projectId);
          // A successful retry is still a rewrite-stage result.  Only the
          // user's explicit Continue action may enter merge output.
          const nextStage = recoveryStage ?? 4;
          projectStageOverrides.set(projectId, nextStage);
          projectStatusOverrides.set(projectId, "pending");
          emit("pipeline-project-status", { projectId, status: "pending", currentStage: nextStage });
          return result(true);
        }
        case "cancel_pipeline": {
          const projectId = stringValue(value.projectId ?? record(value.request).projectId);
          if (!projectId) throw new Error("项目 ID 不能为空");
          nextProjectExecutionEpoch(projectId);
          projectCancellationFences.add(projectId);
          const automaticExecution = automaticExecutions.get(projectId);
          if (automaticExecution) {
            automaticExecution.cancelRequested = true;
            notifyManualRewriteDispatchWaiters(automaticExecution);
          }
          const summaryExecution = summaryExecutions.get(projectId);
          if (summaryExecution) summaryExecution.cancelRequested = true;
          const identificationExecution = identificationExecutions.get(projectId);
          if (identificationExecution) identificationExecution.cancelRequested = true;
          const execution = rewriteExecutions.get(projectId);
          if (execution) {
            execution.cancelRequested = true;
            execution.controller.abort();
            // Cancel both the provider transport and any late publication.
            // Dispatch independently so the stop button responds immediately.
            const planIds = [...execution.planIds];
            void Promise.allSettled(planIds.map((planId) => options.requestJson(`/api/rewrite/plans/${encodeURIComponent(planId)}/cancel`, { method: "POST" })));
            resetRunningRewriteChapters(projectId);
            projectStatusOverrides.set(projectId, "pending");
            projectStageOverrides.set(projectId, 4);
            emit("pipeline-project-status", { projectId, status: "pending", currentStage: 4 }, true);
            emit("pipeline-progress", {
              projectId,
              stage: 4,
              stageName: "AI改写",
              operation: "rewrite",
              status: "pending",
              chapterId: "",
              chapterTitle: "",
              activeChapterTitles: [],
              activeTaskLogs: [],
            }, true);
            if (!execution.cancelledEventSent) {
              execution.cancelledEventSent = true;
              emit("pipeline-cancelled", { projectId, stage: 4 }, true);
            }
            if (automaticExecution) await stopActiveSummaryRun(projectId).catch(() => undefined);
            return result(true);
          }
          // Summary runs use a durable server-side worker.  Keep stop useful
          // even when the bridge has no local rewrite controller (for example
          // after a native restart or while the summary stage is active).
          projectStatusOverrides.set(projectId, "pending");
          const rewriteQueued = Boolean(
            automaticExecution
            && (
              automaticExecution.queuedRewrite.size > 0
              || automaticExecution.rewriteQueueOrder.length > 0
              || automaticExecution.rewriteTaskLogs.size > 0
            ),
          );
          const stopStage = rewriteQueued
            ? 4
            : projectStageOverrides.get(projectId) === 3 ? 3 : 2;
          projectStageOverrides.set(projectId, stopStage);
          emit("pipeline-project-status", { projectId, status: "pending", currentStage: stopStage }, true);
          emit("pipeline-progress", {
            projectId,
            stage: stopStage,
            stageName: stopStage === 3 ? "场景识别" : "内容总结",
            operation: stopStage === 3 ? "identification" : "summary",
            status: "pending",
            chapterId: "",
            chapterTitle: "",
            activeChapterTitles: [],
            activeTaskLogs: [],
          }, true);
          emit("pipeline-cancelled", { projectId, stage: stopStage }, true);
          // Stop is a durable request, but the worker may still be inside a
          // provider call. Wait for the run and its settings lock to settle so
          // a following project-model save cannot race the old summary.
          await stopActiveSummaryRun(projectId).catch(() => undefined);
          return result(true);
        }
        case "goto_stage": {
          const projectId = stringValue(value.projectId ?? record(value.request).projectId);
          const stage = numberValue(value.stage ?? value.targetStage ?? record(value.request).stage, 0);
          if (projectId && stage > 0) {
            projectCancellationFences.delete(projectId);
            if (value.cleanupAfter === true || record(value.request).cleanupAfter === true) {
              await resetProjectExecutionState(projectId, stage);
              if (stage <= 3) {
                const skippedChapterIds = await readSummarySkipChapterIds(options.requestJson, projectId);
                if (skippedChapterIds.size > 0) {
                  await writeProjectSettings(options.requestJson, projectId, { summarySkipChapterIds: [] });
                }
              }
            }
            // Stage navigation is also a valid entry point after a native
            // restart or a completed rewrite.  Do not make approval a hidden
            // side effect of the later rewrite call: once identification is
            // durable, entering identification/rewrite must restore the
            // conservative default review for every eligible chapter.
            if (stage >= 3) {
              try {
                const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?summaryOnly=true`);
                const skippedChapterIds = await readSummarySkipChapterIds(options.requestJson, projectId);
                const progress = inspectSummaryProgress(workspace, skippedChapterIds);
                const runs = await options.requestJson<{ runs?: unknown[] }>(`/api/projects/${encodeURIComponent(projectId)}/summary-runs`);
                const run = record((runs.runs ?? []).at(-1));
                const runStatus = stringValue(run.status).toLowerCase();
                const snapshot = record(workspace.snapshot);
                const snapshotConfig = parseJson(snapshot.configJson ?? snapshot.config_json);
                const mode = normalizeProcessingMode(
                  snapshot.mode
                    ?? snapshot.processingMode
                    ?? snapshotConfig.processingMode
                    ?? snapshotConfig.mode,
                );
                const terminal = ["completed", "completed_with_issues", "succeeded", "succeeded_with_review"].includes(runStatus);
                if (mode === "automatic" && terminal && progress.identificationReady && stringValue(run.id)) {
                  await persistDefaultSceneReview(projectId, stringValue(run.id));
                }
              } catch (error) {
                const detail = {
                  projectId,
                  stage,
                  code: "SCENE_APPROVAL_FAILED",
                  message: `场景识别已完成，但阶段跳转前默认审核结果保存失败：${error instanceof Error ? error.message : String(error)}`,
                  retryable: true,
                  timestamp: new Date().toISOString(),
                };
                projectErrorOverrides.set(projectId, detail);
                projectStatusOverrides.set(projectId, "pending");
                emit("pipeline-project-status", { projectId, status: "pending", currentStage: stage });
                emit("pipeline-error", detail);
                return failure(detail.message, detail.code);
              }
            }
            await persistWorkbenchStage(projectId, stage);
            projectStageOverrides.set(projectId, stage);
            projectStatusOverrides.set(projectId, "pending");
            emit("pipeline-project-status", { projectId, status: "pending", currentStage: stage });
          }
          return result({ success: true });
        }
        case "cleanup_after_stage":
        case "cleanup_current_stage": {
          const projectId = stringValue(value.projectId ?? record(value.request).projectId);
          const stage = numberValue(value.targetStage ?? value.stage ?? record(value.request).stage, 0);
          if (projectId && stage > 0) {
            await resetProjectExecutionState(projectId, stage);
            if (stage <= 3) {
              const skippedChapterIds = await readSummarySkipChapterIds(options.requestJson, projectId);
              if (skippedChapterIds.size > 0) {
                await writeProjectSettings(options.requestJson, projectId, { summarySkipChapterIds: [] });
              }
            }
            projectStageOverrides.set(projectId, stage);
            projectStatusOverrides.set(projectId, "pending");
            emit("pipeline-project-status", { projectId, status: "pending", currentStage: stage });
          }
          return result({ success: true });
        }
        case "update_chapter": {
          const chapterId = stringValue(value.id ?? value.chapterId).trim();
          const requestedProjectId = stringValue(value.projectId).trim();
          const projectId = resolveChapterProject(chapterId, requestedProjectId);
          const data = record(value.data);
          const wantsRewrite = data.needsRewrite === true || numberValue(data.needsRewrite, 0) === 1;
          if (!chapterId || !projectId) throw new Error("章节或项目 ID 不能为空");
          if (wantsRewrite) {
            const runs = await options.requestJson<{ runs?: unknown[] }>(`/api/projects/${encodeURIComponent(projectId)}/summary-runs`);
            const runId = stringValue(record((runs.runs ?? []).at(-1)).id);
            if (!runId) return failure("请先完成内容总结和场景识别", "SUMMARY_INCOMPLETE");
            // The server's query extractor has differed between native builds;
            // fetch the authoritative candidate list once and select this
            // chapter locally instead of sending a scalar Vec query parameter.
            const candidates = await options.requestJson<{ candidates?: unknown[] }>(`/api/summary-runs/${encodeURIComponent(runId)}/scene-candidates`);
            const hasCandidate = (candidates.candidates ?? []).some((candidate) => stringValue(record(candidate).chapterId ?? record(candidate).chapter_id) === chapterId);
            if (!hasCandidate) {
              return failure("当前章节没有可批准的原文场景，不能仅靠“恢复改写”授权整章生成；请先重新生成或审核场景识别。", "NO_APPROVED_SCENE");
            }
          } else {
            const outcome = rewriteChapterOutcomes.get(projectId)?.get(chapterId);
            if (outcome?.status === "running") return failure("请等当前章改写结束再更改处理方式。", "REWRITE_ACTIVE");
            const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?chapterId=${encodeURIComponent(chapterId)}`);
            if (!(Array.isArray(workspace.chapters) && workspace.chapters.some(chapter => stringValue(record(chapter).id) === chapterId))) {
              return failure("当前项目中找不到此章节", "CHAPTER_NOT_FOUND");
            }
          }
          const settings = await readProjectSettings(options.requestJson, projectId);
          const strategy = parseJson(settings.strategyJson);
          const keep = new Set(Array.isArray(strategy.rewriteKeepOriginalChapterIds)
            ? strategy.rewriteKeepOriginalChapterIds.map(value => stringValue(value)).filter(Boolean) : []);
          const skipped = summarySkipChapterIdsFromSettings(settings);
          if (wantsRewrite) { keep.delete(chapterId); skipped.delete(chapterId); }
          else keep.add(chapterId);
          await writeProjectSettings(options.requestJson, projectId, {
            rewriteKeepOriginalChapterIds: [...keep], summarySkipChapterIds: [...skipped],
          }, settings);
          emit("pipeline-chapter-status", { projectId, chapterId, stage: 3, status: "completed",
            needsRewrite: wantsRewrite, ignored: false });
          return result({ id: chapterId, needsRewrite: wantsRewrite });
        }
        // The workbench bundle calls the Tauri window plugin for its
        // custom title-bar buttons. The iframe is intentionally isolated from
        // the host IPC object, so route these calls through explicit native
        // commands instead of treating them as unsupported.
        case "plugin:window|minimize":
          if (isNativeRuntime()) await nativeInvoke<void>("native_window_minimize");
          return null;
        case "plugin:window|maximize":
          if (isNativeRuntime()) await nativeInvoke<void>("native_window_maximize");
          return null;
        case "plugin:window|unmaximize":
          if (isNativeRuntime()) await nativeInvoke<void>("native_window_unmaximize");
          return null;
        case "plugin:window|is_maximized":
          return isNativeRuntime() ? await nativeInvoke<boolean>("native_window_is_maximized") : false;
        case "plugin:window|close":
          if (isNativeRuntime()) await nativeInvoke<void>("native_window_close");
          return null;
        case "open_path":
        case "show_in_folder":
          return result(true);
        default:
          return failure(`当前 reNovel 适配层尚未支持工作台命令：${command}`, "UNSUPPORTED_COMMAND");
      }
    } catch (error) {
      lastError = `${command}: ${error instanceof Error ? error.message : String(error)}`;
      if (["start_pipeline", "start_rewrite_stage", "retry_failed", "regenerate_rewrite", "regenerate_summary", "skip_summary_failures"].includes(command)) {
        const errorValue = record(args);
        const projectId = stringValue(errorValue.projectId ?? record(errorValue.request).projectId);
        if (projectId) {
          if (commandEpoch !== undefined && !isCurrentProjectExecution(projectId, commandEpoch)) {
            return failure(error);
          }
          const transportFailure = isTransientFetchError(error);
          const durableState = transportFailure
            ? await inspectDurablePipelineState(projectId)
            : "settled";
          // Losing the WebView response is not proof that the server worker
          // ended.  Keep the project in the paused/running UI state while the
          // durable summary run is active (or while its state cannot yet be
          // read), otherwise the user can press Start again and create a
          // second provider batch over the first one.
          if (transportFailure && (durableState === "running" || durableState === "unknown")) {
            const stage = command === "start_rewrite_stage" ? 4 : (projectStageOverrides.get(projectId) ?? 2);
            projectStatusOverrides.set(projectId, "running");
            projectStageOverrides.set(projectId, stage);
            emit("pipeline-project-status", { projectId, status: "running", currentStage: stage });
          } else {
            summaryExecutions.delete(projectId);
            identificationExecutions.delete(projectId);
            projectStatusOverrides.set(projectId, "pending");
            projectStageOverrides.set(projectId, command === "start_rewrite_stage" ? 4 : (projectStageOverrides.get(projectId) ?? 2));
            emit("pipeline-project-status", { projectId, status: "pending", currentStage: projectStageOverrides.get(projectId) });
          }
        }
        // A transport failure is surfaced by the command response while the
        // durable run remains authoritative. Do not emit a terminal
        // pipeline-error frame in that case: the legacy store would consume
        // it as permission to replace Pause with Start.
        if (!isTransientFetchError(error)) {
          if (!projectErrorOverrides.has(projectId)) {
            emit("pipeline-error", { projectId, message: error instanceof Error ? error.message : String(error), code: "PIPELINE_ERROR", retryable: true, timestamp: new Date().toISOString() });
          } else {
            emit("pipeline-error", projectErrorOverrides.get(projectId));
          }
        }
      }
      return failure(error);
    } finally {
      try { await releaseCreation?.(); }
      catch (error) { console.error("释放后台创作保护失败", error); }
    }
  };

  const webCommands = new Map<string, Promise<LegacyResult | boolean | null>>();
  const invoke = (command: string, args: unknown = {}, transportOptions?: Record<string, unknown>): Promise<LegacyResult | boolean | null> => {
    if (!compactWebImport || !["start_pipeline", "start_rewrite_stage", "retry_failed", "regenerate_rewrite", "regenerate_summary"].includes(command)) return invokeCore(command, args, transportOptions);
    const value = record(args);
    const projectId = stringValue(value.projectId ?? record(value.request).projectId);
    const key = JSON.stringify([command, projectId, Array.isArray(value.chapterIds) ? [...value.chapterIds].sort() : [], value.rewriteOnly, value.identificationOnly, value.summaryOnly]);
    const pending = webCommands.get(key);
    if (pending) return pending;
    const message = command === "retry_failed" ? "已收到重试请求，正在处理；章节进展会显示在下方。" : "已收到任务请求，正在处理；章节进展会显示在下方。";
    emit("web-command-state", { projectId, key, pending: true, message }, true);
    const running = (async (): Promise<LegacyResult | boolean | null> => {
      let leaseHeld = false;
      if (projectId) {
        try {
          const acquired = await requestWebExecutionLease(projectId, "acquire");
          if (!acquired) return result({ alreadyRunning: true, schedulerOwnedElsewhere: true });
          leaseHeld = true;
          webExecutionLeaseRefs.set(projectId, (webExecutionLeaseRefs.get(projectId) ?? 0) + 1);
          webExecutionLeaseLost.delete(projectId);
          startWebExecutionHeartbeat(projectId);
        } catch (error) {
          return failure(error, "WEB_EXECUTION_LEASE");
        }
      }
      try {
        return await invokeCore(command, args, transportOptions);
      } finally {
        if (leaseHeld) releaseWebExecutionLease(projectId);
      }
    })().then(response => {
      const result = record(response);
      emit("web-command-state", { projectId, key, pending: false, error: result.success === false ? stringValue(record(result.error).message, "任务请求失败") : undefined }, true);
      return response;
    }).finally(() => { if (webCommands.get(key) === running) webCommands.delete(key); });
    webCommands.set(key, running);
    return running;
  };

  const ensureWebExecution = (projectId: string, runStatus: string, processingMode: string, tasks: unknown[] = []): void => {
    if (!compactWebImport || !projectId || processingMode.trim().toLowerCase() !== "automatic") return;
    const activeRun = ["queued", "running", "processing"].includes(runStatus.trim().toLowerCase());
    const activeTask = tasks.some((value) => ["queued", "running", "processing", "retrying"].includes(
      stringValue(record(value).status).trim().toLowerCase(),
    ));
    if (!activeRun && !activeTask) return;
    if (automaticExecutions.has(projectId) || webExecutionResumeCommands.has(projectId)) return;
    const cooldownUntil = webExecutionResumeCooldown.get(projectId) ?? 0;
    if (cooldownUntil > Date.now()) return;
    const command = Promise.resolve(invoke("start_pipeline", {
      request: { projectId, action: "web-observer-resume" },
    })).then(() => undefined).catch(() => undefined).finally(() => {
      webExecutionResumeCommands.delete(projectId);
      webExecutionResumeCooldown.set(projectId, Date.now() + 10_000);
    });
    webExecutionResumeCommands.set(projectId, command);
  };

  const exportProject = async (projectId: string, summaryOnly: boolean, requestedFormat?: "txt" | "epub"): Promise<string> => {
    if (!projectId) throw new Error("请选择项目");
    const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?view=index`);
    const source = record(workspace.source);
    const split = record(workspace.split);
    const project = record(workspace.project);
    const settings = await readProjectSettings(options.requestJson, projectId);
    const config = parseJson(settings.configJson);
    const exportFormat = normalizeExportFormat(requestedFormat ?? config.exportFormat);
    const sourceStem = stringValue(source.displayName).replace(/\.[^.]+$/, "").trim();
    const fallbackName = summaryOnly ? "renovel-summary" : sourceStem || "renovel-export";
    const rawName = stringValue(project.name).trim() || fallbackName;
    const name = rawName.replace(/[<>:"/\\|?*]+/g, "_").trim() || fallbackName;
    const mergedTxt = !summaryOnly && exportFormat === "txt";
    const mergedEpub = !summaryOnly && exportFormat === "epub";
    const payload = await options.requestJson<{ result?: unknown }>(`/api/projects/${encodeURIComponent(projectId)}/exports?compact=true`, {
      method: "POST",
      body: JSON.stringify({
        projectId,
        sourceId: stringValue(source.id),
        sourceRevision: numberValue(source.revision),
        splitRevision: numberValue(split.revision),
        mode: "full_with_original_fallback",
        includeShortCandidates: true,
        mergedTxt,
        mergedEpub,
        chaptersZip: false,
        summaryMarkdown: summaryOnly,
        summaryJson: false,
        filenameStem: name,
        conflictPolicy: "increment",
      }),
    });
    const resultValue = record(payload.result);
    const artifacts = Array.isArray(resultValue.artifacts) ? resultValue.artifacts : [];
    const artifact = artifacts.map(record).find((item) => summaryOnly
      ? stringValue(item.format) === "markdown" || stringValue(item.filename).endsWith(".md")
      : stringValue(item.format) === (exportFormat === "epub" ? "merged_epub" : "txt")
        || stringValue(item.filename).endsWith(`.${exportFormat}`));
    if (!artifact) throw new Error(summaryOnly ? "没有可导出的章节总结" : "没有可导出的完整小说");
    const extension = summaryOnly ? "md" : exportFormat;
    const filename = stringValue(artifact.filename, `${name}.${extension}`);
    let content = artifact.content;
    if (typeof artifact.downloadPath === "string") {
      if (!/^\/api\/exports\/[a-f0-9-]+\/files\/renovel-export(?:-summary|-chapters)?\.(?:txt|epub|zip|md|json)$/i.test(artifact.downloadPath)) throw new Error("导出下载地址无效");
      if (compactWebImport) {
        downloadWebExport(`${artifact.downloadPath}?filename=${encodeURIComponent(filename)}`, filename);
        return `browser-download://${filename}`;
      }
      const response = await options.authFetch(artifact.downloadPath);
      if (!response.ok) throw new Error(`下载导出文件失败（${response.status}）`);
      content = new Uint8Array(await response.arrayBuffer());
    }
    const bytes = content instanceof Uint8Array
      ? content
      : typeof content === "string"
        ? new TextEncoder().encode(content)
        : Array.isArray(content)
          ? Uint8Array.from(content.filter((item): item is number => typeof item === "number"))
          : new Uint8Array();
    if (!bytes.length) throw new Error("导出文件内容为空");
    const selectedPath = await openFile(true, {
      title: summaryOnly ? "保存章节总结" : `导出完整小说（${exportFormat.toUpperCase()}）`,
      defaultPath: filename,
      filters: [{ name: summaryOnly ? "Markdown" : exportFormat.toUpperCase(), extensions: [extension] }],
    });
    if (typeof selectedPath !== "string" || !selectedPath) throw new Error("已取消导出");
    await fsWrite(bytes, { headers: { path: encodeURIComponent(selectedPath) } });
    return selectedPath;
  };
  const runSummary = async (
    projectId: string,
    phase: SummaryPhase = "all",
    retryAttempts = new Map<string, number>(),
    useCurrentModel = false,
    selectedChapterIds?: ReadonlySet<string>,
    automaticFailureRetry = selectedChapterIds === undefined,
    epoch = projectExecutionEpochs.get(projectId) ?? 0,
  ): Promise<2 | 3 | 4> => {
    projectErrorOverrides.delete(projectId);
    const summaryExecution: SummaryExecution = {
      projectId,
      epoch,
      phase,
      cancelRequested: false,
    };
    const executionMap = phase === "identification" ? identificationExecutions : summaryExecutions;
    executionMap.set(projectId, summaryExecution);
    const executionEmit = (event: string, payload: unknown, force = false): void => {
      emit(event, payload, force, summaryExecution.epoch);
    };
    const payload = await requestWithTransientRetry(() => options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?summaryOnly=true`));
    await loadModelCatalog();
    if (summaryExecution.cancelRequested) {
      executionMap.delete(projectId);
      return 2;
    }
    const snapshot = record(payload.snapshot);
    const snapshotConfig = parseJson(snapshot.configJson ?? snapshot.config_json);
    const projectRetryCount = Math.max(0, Math.min(10, numberValue(snapshotConfig.autoRetryCount, 3)));
    const summaryRetryDelayMs = retryDelayMsFromConfig(parseJson(snapshotConfig.summaryModelConfig ?? snapshotConfig.modelConfig));
    const source = record(payload.source);
    const split = record(payload.split);
    const skippedChapterIds = await readSummarySkipChapterIds(options.requestJson, projectId);
    const runs = await requestWithTransientRetry(() => options.requestJson<{ runs?: unknown[] }>(`/api/projects/${encodeURIComponent(projectId)}/summary-runs`));
    if (summaryExecution.cancelRequested) {
      executionMap.delete(projectId);
      return 2;
    }
    let run = record((runs.runs ?? []).at(-1));
    const sourceRevision = numberValue(source.revision);
    const splitRevision = numberValue(split.revision);
    const runMatchesSnapshot = stringValue(run.sourceId ?? run.source_id) === stringValue(source.id)
      && numberValue(run.sourceRevision ?? run.source_revision) === sourceRevision
      && numberValue(run.splitRevision ?? run.split_revision) === splitRevision;
    if (!stringValue(run.id) || !runMatchesSnapshot) {
      const snapshotKey = stringValue(snapshot.id, `${sourceRevision}-${splitRevision}`);
      const started = await options.requestJson<{ run?: unknown }>(`/api/projects/${encodeURIComponent(projectId)}/summary-runs`, { method: "POST", body: JSON.stringify({ sourceId: source.id, sourceRevision, splitRevision, snapshotJson: JSON.stringify(snapshot), idempotencyKey: `renovel-summary-${projectId}-${sourceRevision}-${splitRevision}-${snapshotKey}`, options: {} }) });
      run = record(started.run);
    }
    if (summaryExecution.cancelRequested) {
      executionMap.delete(projectId);
      return 2;
    }
    const phaseStage: 2 | 3 = phase === "identification" ? 3 : 2;
    const phaseName = phaseStage === 2 ? "内容总结" : "场景识别";
    const phaseOperation = phaseStage === 2 ? "summary" : "identification";
    executionEmit("pipeline-stage-start", { projectId, stage: phaseStage, stageName: phaseName, operation: phaseOperation });
    let runStatus = stringValue(run.status).toLowerCase();
    // A native restart deliberately recovers an interrupted run as paused.
    // Starting from the workbench must resume that run before invoking the
    // worker endpoint; otherwise the worker sees the paused guard and leaves
    // every queued chapter untouched while the UI claims it is processing.
    if (["paused", "stopping"].includes(runStatus)) {
      if (summaryExecution.cancelRequested) {
        executionMap.delete(projectId);
        return 2;
      }
      const resumed = await options.requestJson<{ run?: unknown }>(`/api/summary-runs/${encodeURIComponent(stringValue(run.id))}/continue`, { method: "POST" });
      run = record(resumed.run ?? run);
      runStatus = stringValue(run.status).toLowerCase();
    }
    summaryExecution.runId = stringValue(run.id);
    const terminalStatuses = summaryTerminalStatuses;
    const inspectProgress = (workspace: Record<string, unknown>): SummaryProgress => selectedChapterIds
      ? inspectSelectedSummaryProgress(workspace, selectedChapterIds, skippedChapterIds)
      : inspectSummaryProgress(workspace, skippedChapterIds);
    const initialProgress = inspectProgress(payload);
    // A terminal run may still contain queued/failed chapter tasks after a
    // crash or an older bridge incorrectly marked the stage complete.  Only
    // skip the worker when every chapter has both durable stage payloads.
    const phaseReady = phase === "summary"
      ? initialProgress.summaryReady
      : phase === "identification"
        ? initialProgress.identificationReady
        : initialProgress.identificationReady;
    // A phase-specific request is already complete when its selected stage is
    // durable, even if the shared run remains `running` for a later stage.
    // This is the normal semi-automatic summary review boundary; dispatching
    // `/process` again on an ordinary Start created a misleading processing
    // cycle after all summaries had already finished.
    let processSettled = phaseReady && (phase !== "all" || terminalStatuses.has(runStatus));
    let processError: unknown;
    if (!processSettled) {
      // `start_summary_run` persists a newly created run as `running` before
      // the worker request is sent. A previous version treated every running
      // row as an already active worker, so a fresh Android project stayed at
      // 0/N forever. Always dispatch /process for an unfinished run; the
      // server-side project lock makes a concurrent invocation harmless and
      // the lock response is handled below as an observer-only path.
      const processRequest: RequestInit = { method: "POST" };
      if (phase !== "all" || useCurrentModel) {
        processRequest.headers = { "content-type": "application/json" };
        processRequest.body = JSON.stringify({
          ...(phase !== "all" ? { stage: phase } : {}),
          ...(selectedChapterIds ? { chapterIds: [...selectedChapterIds] } : {}),
          ...(useCurrentModel ? { useCurrentModel: true } : {}),
        });
      }
      // `/process` mutates durable chapter state and may already be executing
      // when the WebView reports `Failed to fetch`. Retrying that POST here
      // would release the client slot while the server worker is still alive,
      // then submit a second provider call. Observe the durable run through
      // the polling loop instead; the server operation lock/phase state is
      // authoritative for deciding whether a retry is safe.
      void options.requestJson(`/api/summary-runs/${encodeURIComponent(stringValue(run.id))}/process`, processRequest)
        .then(() => { processSettled = true; })
        .catch((error) => {
          const message = error instanceof Error ? error.message : String(error);
          if (message.toLowerCase().includes("locked for summary")) {
            // A concurrent worker is authoritative; continue polling it.
            processError = undefined;
            processSettled = true;
          } else if (isTransientFetchError(error) || isRetryableSummaryFailure(error)) {
            // The provider worker can outlive the WebView's HTTP connection.
            // Do not submit a second mutating request; the polling loop below
            // will observe the durable task/run state.
            processError = undefined;
            processSettled = true;
          } else {
            processError = error;
            processSettled = true;
          }
        });
    }

    type SummaryRefresh = { status: string; progress: SummaryProgress };
    const publishedChapterStages = new Map<string, string>();
    const refreshProgress = async (): Promise<SummaryRefresh> => {
      const refreshed = await requestWithTransientRetry(() => options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?progressOnly=true`));
      const refreshedChapters = (Array.isArray(refreshed.chapters) ? refreshed.chapters : [])
        .map(record)
        .sort(compareChapterOrder);
      const progress = inspectProgress(refreshed);
      const activeTitles: string[] = [];
      const activeTaskLogs: ActiveTaskLog[] = [];
      for (const rawChapter of refreshedChapters) {
        const chapter = record(rawChapter);
        const summary = record(chapter.summary);
        const chapterId = stringValue(chapter.id);
        const chapterTitle = stringValue(chapter.title, chapterId);
        const summaryStage = summaryStageStatus(summary, "summary");
        const identificationStage = summaryStageStatus(summary, "identification");
        const isActive = phase === "summary"
          ? summaryStage === "running"
          : phase === "identification"
            ? identificationStage === "running"
            : summaryStage === "running" || identificationStage === "running";
        if (isActive) activeTitles.push(chapterTitle);
        if (phase !== "identification" && summaryStage === "running") activeTaskLogs.push(activeTaskLog(2, chapterId, chapterTitle, "running"));
        if (phase !== "summary" && identificationStage === "running") activeTaskLogs.push(activeTaskLog(3, chapterId, chapterTitle, "running"));
        const publishedKey = `${summaryStage}:${identificationStage}`;
        if (publishedChapterStages.get(chapterId) !== publishedKey) {
          publishedChapterStages.set(chapterId, publishedKey);
          executionEmit("pipeline-chapter-status", { projectId, chapterId, stage: 2, stageName: "内容总结", operation: "summary", status: summaryStage, chapterTitle });
          executionEmit("pipeline-chapter-status", { projectId, chapterId, stage: 3, stageName: "场景识别", operation: "identification", status: identificationStage, chapterTitle });
        }
      }
      if (activeTitles.length) {
        const firstActive = refreshedChapters.find((chapter) => stringValue(chapter.title) === activeTitles[0]);
        const activeStage = phase === "all"
          ? (activeTitles.some((title) => {
              const chapter = refreshedChapters.find((item) => stringValue(item.title) === title);
              const summary = record(chapter?.summary);
              return summaryStageStatus(summary, "summary") === "running";
            }) ? 2 : 3)
          : phaseStage;
        if (lastActiveStage !== activeStage) {
          lastActiveStage = activeStage;
          executionEmit("pipeline-stage-start", {
            projectId,
            stage: activeStage,
            stageName: activeStage === 2 ? "内容总结" : "场景识别",
            operation: activeStage === 2 ? "summary" : "identification",
          });
        }
        executionEmit("pipeline-progress", {
          projectId,
          stage: activeStage,
          stageName: activeStage === 2 ? "内容总结" : "场景识别",
          operation: activeStage === 2 ? "summary" : "identification",
          status: "running",
          chapterId: stringValue(firstActive?.id),
          chapterTitle: `${phaseStage === 2 ? "正在总结" : "正在识别"}：${activeTitles.join("、")}`,
          activeChapterTitles: activeTitles,
          activeTaskLogs,
        });
      }
      const latestRuns = await requestWithTransientRetry(() => options.requestJson<{ runs?: unknown[] }>(`/api/projects/${encodeURIComponent(projectId)}/summary-runs`));
      return {
        status: stringValue(record((latestRuns.runs ?? []).at(-1)).status).toLowerCase(),
        progress,
      };
    };

    let latestStatus = runStatus;
    let latestProgress = initialProgress;
    let processFinished = false;
    let lastActiveStage: 2 | 3 = 2;
    for (let attempt = 0; attempt < 3600; attempt += 1) {
      if (summaryExecution.cancelRequested) {
        executionMap.delete(projectId);
        return phaseStage;
      }
      const refreshed = await refreshProgress();
      latestStatus = refreshed.status;
      latestProgress = refreshed.progress;
      if (summaryExecution.cancelRequested) {
        executionMap.delete(projectId);
        return latestProgress.nextStage;
      }
      // The durable run is shared by both lanes.  While summary is complete
      // but identification is still queued, the server quite correctly keeps
      // the overall run `running`; a phase-specific request must still settle
      // at its own checkpoint instead of waiting for the other lane forever.
      const phaseReady = phase === "summary"
        ? latestProgress.summaryReady
        : phase === "identification"
          ? latestProgress.identificationReady
          : latestProgress.identificationReady;
      const phaseSettled = phase !== "all"
        && phaseReady
        && !["failed", "cancelled"].includes(latestStatus);
      // A shared run can become terminal before every chapter read-model row
      // has published its stage payload. Never let that aggregate status end
      // a phase-specific wait while chapters are still queued or running;
      // otherwise the bridge returns, clears the footer to Start, and later
      // progress events arrive without a matching running project state.
      const phaseHasErrors = phase === "summary"
        ? latestProgress.summaryErrors > 0
        : phase === "identification"
          ? latestProgress.identificationErrors > 0
          : latestProgress.summaryErrors > 0 || latestProgress.identificationErrors > 0;
      const phaseSettledByChapters = phase === "summary"
        ? latestProgress.summarySettled
        : phase === "identification"
          ? latestProgress.identificationSettled
          : latestProgress.identificationSettled;
      // The list endpoint reconciles the aggregate run, but a provider
      // failure can publish the final chapter row just before that aggregate
      // status changes. Treat an all-terminal chapter read model as settled
      // too; otherwise the last active title remains visible while the
      // footer already reports 0 chapters waiting.
      const terminalPhaseSettled = (terminalStatuses.has(latestStatus) || phaseSettledByChapters)
        && (phaseReady || phaseHasErrors);
      // Chapter rows are the authoritative progress source. A worker may have
      // completed and persisted every chapter while the long-running `/process`
      // HTTP response is still draining (or was lost by the WebView). Do not
      // keep the footer on Pause merely because that transport promise has not
      // settled; an all-terminal chapter phase is safe to reconcile now.
      const chapterRowsSettled = phaseSettledByChapters && (phaseReady || phaseHasErrors);
      if ((terminalPhaseSettled || phaseSettled || chapterRowsSettled) && (processSettled || chapterRowsSettled)) {
        processFinished = true;
        break;
      }
      if (processError) break;
      await new Promise((resolve) => setTimeout(resolve, 1000));
    }
    if (processError) throw processError;
    if (!processFinished) {
      throw new Error("内容总结任务等待超时，尚未确认所有章节完成");
    }
    // Ensure the final read model is visible before deciding whether the
    // pipeline may advance. A run's HTTP request can succeed while individual
    // chapter tasks still report provider/schema failures.
    const finalRefresh = await refreshProgress();
    latestStatus = finalRefresh.status;
    latestProgress = finalRefresh.progress;
    const progressError = summaryProgressError(latestProgress, phase);
    const failedRun = ["failed", "cancelled"].includes(latestStatus);
    if (progressError || failedRun) {
      const stage = progressError?.stage ?? latestProgress.nextStage;
      const message = progressError?.message ?? `内容总结任务未完成（状态：${latestStatus}）`;
      const detail = {
        projectId,
        stage,
        message,
        code: stage === 2 ? "SUMMARY_INCOMPLETE" : "IDENTIFICATION_INCOMPLETE",
        retryable: true,
        chapterIds: progressError?.chapterIds ?? latestProgress.failedChapterIds,
        failures: progressError?.failures ?? latestProgress.failureDetails,
        timestamp: new Date().toISOString(),
      };
      const retryableFailures = (progressError?.failures ?? latestProgress.failureDetails)
        .filter((failure) => failure.stage === stage && isRetryableSummaryFailure(failure));
      const retryableChapterIds = new Set(retryableFailures.map((failure) => failure.chapterId).filter(Boolean));
      const retryChapterIds = [...retryableChapterIds]
        .filter((chapterId) => (retryAttempts.get(`${stage}:${chapterId}`) ?? 0) < projectRetryCount);
      if (automaticFailureRetry && latestStatus !== "cancelled" && retryChapterIds.length > 0) {
        projectStatusOverrides.set(projectId, "running");
        executionEmit("pipeline-project-status", { projectId, status: "running", currentStage: stage });
        const retryStage: SummaryPhase = stage === 2 ? "summary" : "identification";
        const retryTitles = retryableFailures
          .filter((failure) => retryChapterIds.includes(failure.chapterId))
          .map((failure) => failure.chapterTitle);
        // The first batch has already settled before this branch runs.  Do
        // not publish the chapters waiting for their retry delay as active
        // provider tasks: doing so makes the footer show `0章待处理` while
        // the activity panel contains every failed chapter, even though no
        // request is in flight.  Keep the project running so Pause remains
        // available, but expose an empty active pool until the retry batch is
        // actually submitted.
        executionEmit("pipeline-progress", {
          projectId,
          stage,
          stageName: stage === 2 ? "内容总结" : "场景识别",
          operation: stage === 2 ? "summary" : "identification",
          status: "running",
          chapterId: "",
          chapterTitle: "",
          activeChapterTitles: [],
          activeTaskLogs: [],
          retryWaiting: true,
          retryChapterTitles: retryTitles,
        });
        const retrySchedules = retryChapterIds.map((chapterId) => {
          const key = `${stage}:${chapterId}`;
          const attempt = (retryAttempts.get(key) ?? 0) + 1;
          retryAttempts.set(key, attempt);
          const delayMs = retryDelayForFailure(
            summaryRetryDelayMs,
            attempt,
            new Error(detail.message),
          );
          executionEmit("pipeline-retry", {
            projectId,
            chapterId,
            stage,
            retryStage: stage === 2 ? "summary" : "identification",
            attempt,
            maxRetries: projectRetryCount,
            delayMs,
          });
          return delayMs;
        });
        // Retry delays belong to independent chapter attempts. Waiting for
        // them concurrently prevents N failed chapters from turning one
        // configured delay into N sequential delays and leaves the retry pool
        // idle for the whole accumulated interval.
        await Promise.all(retrySchedules.map((delayMs) => (
          delayMs > 0
            ? new Promise<void>((resolve) => setTimeout(resolve, delayMs))
            : Promise.resolve()
        )));
        if (summaryExecution.cancelRequested) {
          executionMap.delete(projectId);
          return stage;
        }
        // Retry the whole failed phase as one selected batch. The server's
        // stage worker applies the project's configured concurrency; issuing
        // one regeneration request per chapter here serialized retries and
        // caused Android to process failed chapters one by one.
        executionMap.delete(projectId);
        return runSummary(projectId, retryStage, retryAttempts, true, new Set(retryChapterIds), true);
      }
      // The legacy progress store only clears its running flag when it sees a
      // terminal progress/stage event.  A run with failed chapters is still a
      // settled batch, so emit an empty pending frame before the error.  The
      // active chapter list is deliberately empty: no provider task is still
      // running at this point and leaving the previous list here makes the
      // Android/desktop panel remain on “处理中...” after the batch ended.
      executionEmit("pipeline-progress", {
        projectId,
        stage,
        stageName: stage === 2 ? "内容总结" : "场景识别",
        operation: stage === 2 ? "summary" : "identification",
        status: "pending",
        chapterId: "",
        chapterTitle: "",
        activeChapterTitles: [],
        completedChapterCount: stage === 2 ? latestProgress.summaryCompleted : latestProgress.identificationCompleted,
        totalChapterCount: latestProgress.chapterCount,
      });
      projectErrorOverrides.set(projectId, detail);
      projectStageOverrides.set(projectId, stage);
      projectStatusOverrides.set(projectId, "pending");
      executionEmit("pipeline-project-status", { projectId, status: "pending", currentStage: stage });
      executionEmit("pipeline-error", detail);
      executionMap.delete(projectId);
      return stage;
    }
    if (summaryExecution.cancelRequested) {
      executionMap.delete(projectId);
      return phaseStage;
    }
    if (phase === "summary") {
      executionEmit("pipeline-stage-complete", { projectId, stage: 2, stageName: "内容总结", operation: "summary" });
      // Summary completion is a durable review boundary in semi-automatic
      // mode. Keep the project on stage 2 until the user presses Continue;
      // stage entry alone must never submit scene-identification work.
      projectStageOverrides.set(projectId, 2);
      projectStatusOverrides.set(projectId, "pending");
      executionEmit("pipeline-project-status", { projectId, status: "pending", currentStage: 2 });
      executionMap.delete(projectId);
      return 2;
    }
    if (phase === "identification") {
      executionEmit("pipeline-stage-complete", { projectId, stage: 3, stageName: "场景识别", operation: "identification" });
      projectStageOverrides.set(projectId, 3);
      projectStatusOverrides.set(projectId, "pending");
      executionEmit("pipeline-project-status", { projectId, status: "pending", currentStage: 3 });
      executionMap.delete(projectId);
      return 3;
    }
    const summaryMode = normalizeProcessingMode(
      snapshot.mode
        ?? snapshot.processingMode
        ?? parseJson(snapshot.configJson ?? snapshot.config_json).processingMode
        ?? parseJson(snapshot.configJson ?? snapshot.config_json).mode,
    );
    if (summaryMode !== "automatic") {
      // Semi-automatic mode intentionally stops at the scene review gate.
      // The user can repair or approve candidates before the rewrite command
      // creates the approved scene set.
      executionEmit("pipeline-stage-complete", { projectId, stage: 2, stageName: "内容总结", operation: "summary" });
      projectStageOverrides.set(projectId, 3);
      projectStatusOverrides.set(projectId, "pending");
      executionEmit("pipeline-project-status", { projectId, status: "pending", currentStage: 3 });
      executionMap.delete(projectId);
      return 3;
    }
    try {
      // Persist the default review before the UI advances to the rewrite
      // stage. This makes an identified scene remain approved across stage
      // navigation and native restarts, instead of relying on the rewrite
      // button to create the approval as a side effect.
      await persistDefaultSceneReview(projectId, stringValue(run.id));
    } catch (error) {
      const detail = {
        projectId,
        stage: 3,
        code: "SCENE_APPROVAL_FAILED",
        message: `场景识别已完成，但默认审核结果保存失败：${error instanceof Error ? error.message : String(error)}`,
        retryable: true,
        chapterIds: latestProgress.failedChapterIds,
        timestamp: new Date().toISOString(),
      };
      projectErrorOverrides.set(projectId, detail);
      projectStageOverrides.set(projectId, 3);
      projectStatusOverrides.set(projectId, "pending");
      executionEmit("pipeline-project-status", { projectId, status: "pending", currentStage: 3 });
      executionEmit("pipeline-error", detail);
      executionMap.delete(projectId);
      return 3;
    }
    executionEmit("pipeline-stage-complete", { projectId, stage: 2, stageName: "内容总结", operation: "summary" });
    executionEmit("pipeline-stage-complete", { projectId, stage: 3, stageName: "场景识别", operation: "identification" });
    executionMap.delete(projectId);
    return 4;
  };

  async function ensureSemiAutomaticIdentification(
    projectId: string,
    expectedRunId?: string,
    useCurrentModel = false,
    epoch = projectExecutionEpochs.get(projectId) ?? 0,
  ): Promise<2 | 3 | 4> {
    if (identificationExecutions.has(projectId) || summaryExecutions.has(projectId)) return 3;
    const workspace = await options.requestJson<Record<string, unknown>>(`/api/projects/${encodeURIComponent(projectId)}/workspace?summaryOnly=true`);
    const snapshot = record(workspace.snapshot);
    const snapshotConfig = parseJson(snapshot.configJson ?? snapshot.config_json);
    const mode = normalizeProcessingMode(
      snapshot.mode
        ?? snapshot.processingMode
        ?? snapshotConfig.processingMode
        ?? snapshotConfig.mode,
    );
    if (mode === "automatic") return 4;
    const skippedChapterIds = await readSummarySkipChapterIds(options.requestJson, projectId);
    const progress = inspectSummaryProgress(workspace, skippedChapterIds);
    if (!progress.summaryReady) {
      projectStageOverrides.set(projectId, 2);
      projectStatusOverrides.set(projectId, "running");
      emit("pipeline-project-status", { projectId, status: "running", currentStage: 2 }, false, epoch);
      // A stage-3 Start can recover missing summary work. Keep the project
      // running during that recovery so the shared footer still offers Pause.
      return runSummary(projectId, "summary", new Map(), useCurrentModel);
    }
    if (progress.identificationReady) return 3;
    // This helper is reached only from the stage-3 Start command.
    // A prior identification error is therefore a recovery checkpoint, not a
    // reason to suppress the next identification worker invocation.
    projectStageOverrides.set(projectId, 3);
    if (expectedRunId) {
      const runs = await options.requestJson<{ runs?: unknown[] }>(`/api/projects/${encodeURIComponent(projectId)}/summary-runs`);
      const currentRunId = stringValue(record((runs.runs ?? []).at(-1)).id);
      if (currentRunId && currentRunId !== expectedRunId) return 3;
    }
    // The footer reads project.status, while activity logs read the pipeline
    // store. Publishing pending here left Start visible throughout an active
    // identification batch on both native hosts, even as its logs progressed.
    projectStatusOverrides.set(projectId, "running");
    emit("pipeline-project-status", { projectId, status: "running", currentStage: 3 }, false, epoch);
    return runSummary(projectId, "identification", new Map(), useCurrentModel);
  }

  type AutomaticExecution = {
    terminal?: boolean;
    projectId: string;
    epoch: number;
    runId: string;
    cancelRequested: boolean;
    retryCount: number;
    summaryRetries: Map<string, number>;
    identificationRetries: Map<string, number>;
    rewriteRetries: Map<string, number>;
    retrying: Set<string>;
    // Scene generation retries are independent within a chapter. Allocation
    // and publication failures still use the chapter-level retry lane above.
    terminalRewriteSceneFailures: Map<string, Set<string>>;
    queuedRewrite: Set<string>;
    activeRewrite: Set<string>;
    failed: Set<string>;
    skipped: Set<string>;
    publishedRewriteSeen: Set<string>;
    summaryRetryDelayMs: number;
    rewriteRetryDelayMs: number;
    rewriteAllocationMode: "proportional" | "model";
    // The automatic scheduler owns one project-local pool and accounts for
    // every summary, identification, and rewrite chapter task in it.
    rewriteConcurrency: number;
    activeSummaryTaskLogs: ActiveTaskLog[];
    retryReadyAt: Map<string, number>;
    // Every entry consumes one slot in this project's scheduler. The map is
    // intentionally stored on the execution object so separate projects can
    // change concurrency without sharing a global pool.
    activeTasks: Map<string, Promise<unknown>>;
    // Summary/identification requests can wait inside the shared provider
    // pool. Keep admission separate from the scheduler reservation so the
    // activity panel reports those waiters as queued until a real slot opens.
    admittedSummaryTasks: Set<string>;
    // Explicit chapter regeneration requests stay attached to the automatic
    // scheduler. They are admitted before the ordinary rewrite backlog and
    // are allowed to replace a durable rewrite result for that chapter.
    manualRewriteQueue: Set<string>;
    // Preserve the order in which the user clicked chapters. The scheduler's
    // durable chapter order is for ordinary automatic work and must not
    // reorder an explicit manual queue.
    manualRewriteOrder: string[];
    manualRewriteDispatchStarted: Set<string>;
    manualRewriteDispatchWaiters: Set<() => void>;
    // Ordered ids of ordinary rewrite chapters that were already discovered
    // before a pause/restart.  Keep this separate from the explicit manual
    // priority lane so a resume does not promote the whole batch again.
    rewriteQueueOrder: string[];
    rewriteTaskLogs: Map<string, ActiveTaskLog>;
    wakeScheduler?: () => void;
    rewritePromise?: Promise<void>;
  };

  const notifyManualRewriteDispatchWaiters = (execution: AutomaticExecution): void => {
    for (const resolve of execution.manualRewriteDispatchWaiters) resolve();
    execution.manualRewriteDispatchWaiters.clear();
  };

  const removeManualRewriteChapter = (execution: AutomaticExecution, chapterId: string): void => {
    if (!chapterId) return;
    execution.manualRewriteQueue.delete(chapterId);
    execution.manualRewriteDispatchStarted.delete(chapterId);
    const nextOrder = execution.manualRewriteOrder.filter((queuedId) => queuedId !== chapterId);
    if (nextOrder.length !== execution.manualRewriteOrder.length) {
      execution.manualRewriteOrder = nextOrder;
      persistManualRewriteQueueOrder(execution.projectId, nextOrder);
      notifyManualRewriteDispatchWaiters(execution);
    }
  };

  /**
   * A compact progress row for the legacy workbench footer.  Rewrite work is
   * performed per scene window internally, but the user needs a chapter-level
   * view of the active pool.  Keeping this payload structured lets the footer
   * show summary, identification, and rewrite lanes together while still
   * de-duplicating several scene calls for the same chapter.
   */
  type ActiveTaskLog = {
    stage: 2 | 3 | 4;
    stageName: "内容总结" | "场景识别" | "AI改写";
    operation: "summary" | "identification" | "rewrite";
    chapterId: string;
    chapterTitle: string;
    label: string;
    taskId?: string;
    status?: "queued" | "running" | "completed" | "error" | "reused";
    // A source-bound rewrite plan is computed locally and never acquires a
    // provider-pool slot. Keep this bit explicit so a planning transition
    // cannot be mistaken for one of the configured concurrent model calls.
    consumesProviderSlot?: boolean;
    // Visibility is a presentation decision, independent from provider-pool
    // accounting. Model-backed allocation remains visible after its lease is
    // released; only local deterministic planning opts out explicitly.
    visibleInTaskLog?: boolean;
  };

  const activeTaskLogKey = (task: Pick<ActiveTaskLog, "operation" | "chapterId" | "taskId">): string => (
    `${task.operation}:${task.chapterId}:${task.taskId ?? ""}`
  );

  const activeTaskLogLabel = (stage: 2 | 3 | 4, chapterTitle: string): string => {
    const name = stage === 2 ? "内容总结" : stage === 3 ? "场景识别" : "AI改写";
    return `${name}：${chapterTitle}`;
  };

  const activeTaskLog = (
    stage: 2 | 3 | 4,
    chapterId: string,
    chapterTitle: string,
    status?: ActiveTaskLog["status"],
  ): ActiveTaskLog => ({
    stage,
    stageName: stage === 2 ? "内容总结" : stage === 3 ? "场景识别" : "AI改写",
    operation: stage === 2 ? "summary" : stage === 3 ? "identification" : "rewrite",
    chapterId,
    chapterTitle,
    label: `${activeTaskLogLabel(stage, chapterTitle)}${status ? `（${rewriteTaskStatusLabel(status)}）` : ""}`,
    ...(status ? { status } : {}),
  });

  /**
   * Build one live activity snapshot for the automatic scheduler and the
   * rewrite worker.  The scheduler keeps chapter-level entries in
   * `activeTasks`, while the rewrite worker keeps scene-level entries in
   * `rewriteTaskLogs`.  Those two maps are updated by different async paths;
   * emitting either one in isolation lets a late planning frame replace a
   * complete frame and makes the footer appear to lose active work.  Read the
   * current maps at emission time and de-duplicate by operation/chapter/task.
   */
  const collectAutomaticActiveTaskLogs = (
    automaticExecution: AutomaticExecution | undefined,
    titleById: ReadonlyMap<string, string> = new Map(),
    rewriteLogs: Iterable<ActiveTaskLog> = [],
    fallbackLogs: Iterable<ActiveTaskLog> = [],
  ): ActiveTaskLog[] => {
    const cachedTitles = new Map<string, string>();
    for (const task of automaticExecution?.activeSummaryTaskLogs ?? []) {
      if (task.chapterId && task.chapterTitle) cachedTitles.set(task.chapterId, task.chapterTitle);
    }
    const resolveTitle = (chapterId: string): string => (
      titleById.get(chapterId) ?? cachedTitles.get(chapterId) ?? chapterId
    );
    const currentRewriteLogs = [...rewriteLogs];
    // Automatic scheduler reservations remain live while a chapter validates
    // or publishes its already-settled scene results.  Terminal scene rows
    // are deliberately removed by `compactActiveTaskLogs`; if they still
    // claim ownership here they hide the chapter fallback and the normalized
    // frame becomes empty even though the scheduler is still running.  Keep
    // terminal rows as the owner for the semi-automatic workbench (which
    // exposes its historical transition frames), but let automatic active
    // reservations stay visible until the chapter really settles.
    const rewriteTaskChapterIds = new Set(
      currentRewriteLogs
        .filter((task) => task.visibleInTaskLog !== false)
        .filter((task) => !automaticExecution
          || !["completed", "reused", "error"].includes(stringValue(task.status).toLowerCase()))
        .map((task) => task.chapterId)
        .filter(Boolean),
    );
    const byKey = new Map<string, ActiveTaskLog>();
    const add = (task: ActiveTaskLog): void => {
      if (!task.chapterId) return;
      // Local /api/rewrite/plan work is useful to the worker internally, but
      // it is not a user-facing model event. Provider-slot accounting and
      // task-log visibility are deliberately independent.
      if (task.visibleInTaskLog === false) return;
      byKey.set(activeTaskLogKey(task), task);
    };

    // Read only the current scheduler map. Entries removed after a provider
    // settles cannot leak into a later planning frame through a cached array.
    for (const key of automaticExecution?.activeTasks.keys() ?? []) {
      const separator = key.indexOf(":");
      if (separator <= 0) continue;
      const stageValue = Number(key.slice(0, separator));
      if (stageValue !== 2 && stageValue !== 3 && stageValue !== 4) continue;
      const stage = stageValue as 2 | 3 | 4;
      const chapterId = key.slice(separator + 1);
      if (!chapterId || (stage === 4 && rewriteTaskChapterIds.has(chapterId))) continue;
      const status = stage === 2 || stage === 3
        ? automaticExecution?.admittedSummaryTasks?.has(key) ? "running" : "queued"
        // A stage-4 scheduler reservation is created before the worker has
        // admitted its first scene/provider call. Keep that reservation
        // visible as queued until a provider-backed scene/allocation row
        // replaces it; otherwise local planning would look like a running
        // model request and inflate the concurrency count.
        : "queued";
      add(activeTaskLog(stage, chapterId, resolveTitle(chapterId), status));
    }

    // A semi-automatic rewrite worker has no AutomaticExecution. Preserve its
    // local chapter fallback when no richer scene row owns that chapter.
    for (const task of fallbackLogs) {
      if (task.stage === 4 && rewriteTaskChapterIds.has(task.chapterId)) continue;
      add(task);
    }

    // Scene/allocation rows carry the most precise status and replace their
    // chapter fallback with the same operation/chapter/task key.
    for (const task of currentRewriteLogs) {
      if (automaticExecution && ["completed", "reused", "error"].includes(stringValue(task.status).toLowerCase())) continue;
      add(task);
    }
    return [...byKey.values()];
  };

  const rewriteTaskStatusLabel = (status: ActiveTaskLog["status"]): string => {
    switch (status) {
      case "queued": return "排队中";
      case "running": return "进行中";
      case "completed": return "成功";
      case "reused": return "成功，复用已有结果";
      case "error": return "失败";
      default: return "";
    }
  };

  const rewriteTaskLog = (
    chapterId: string,
    chapterTitle: string,
    taskId: string,
    taskName: string,
    status: ActiveTaskLog["status"],
    detail = "",
    consumesProviderSlot = true,
    visibleInTaskLog = consumesProviderSlot,
  ): ActiveTaskLog => {
    const statusLabel = rewriteTaskStatusLabel(status);
    // Window IDs are provider-facing implementation details. Scene rows are
    // already numbered for users, so keep the outcome while hiding the
    // internal `window-*` identifier from the event label.
    const visibleDetail = taskName.startsWith("场景改写") ? "" : detail;
    const detailLabel = [visibleDetail, statusLabel].filter(Boolean).join("，");
    return {
      ...activeTaskLog(4, chapterId, chapterTitle),
      taskId,
      status,
      ...(consumesProviderSlot ? {} : { consumesProviderSlot: false }),
      ...(visibleInTaskLog ? {} : { visibleInTaskLog: false }),
      label: `AI改写：${chapterTitle} ${taskName}${detailLabel ? `（${detailLabel}）` : ""}`,
    };
  };

  // A chapter rewrite may contain a word-allocation call, several scene
  // generations, and a publication call. Keep these provider-facing steps
  // as separate rows so the event stream explains each chapter's progress.
  const compactActiveTaskLogs = (value: unknown): ActiveTaskLog[] => {
    if (!Array.isArray(value)) return [];
    const compacted = new Map<string, ActiveTaskLog>();
    for (const raw of value) {
      const item = record(raw);
      const operation = stringValue(item.operation).toLowerCase();
      const stage = operation === "summary" || numberValue(item.stage) === 2
        ? 2
        : operation === "identification" || numberValue(item.stage) === 3
          ? 3
          : 4;
      const chapterId = stringValue(item.chapterId ?? item.chapter_id).trim();
      if (!chapterId) continue;
      if (item.visibleInTaskLog === false) continue;
      const chapterTitle = stringValue(item.chapterTitle ?? item.chapter_title, chapterId);
      const taskId = stringValue(item.taskId ?? item.task_id ?? item.windowId ?? item.window_id ?? item.sceneId ?? item.scene_id).trim();
      const normalized = {
        ...activeTaskLog(stage, chapterId, chapterTitle),
        ...(taskId ? { taskId } : {}),
        ...(stringValue(item.status) ? { status: stringValue(item.status) as ActiveTaskLog["status"] } : {}),
        ...(item.consumesProviderSlot === false ? { consumesProviderSlot: false } : {}),
        ...(item.visibleInTaskLog === false ? { visibleInTaskLog: false } : {}),
        ...(stringValue(item.label) ? { label: stringValue(item.label) } : {}),
      } satisfies ActiveTaskLog;
      const key = activeTaskLogKey(normalized);
      if (!compacted.has(key)) compacted.set(key, normalized);
    }
    // Keep the event panel focused on work that still needs attention. A
    // completed/reused/error rows are durable chapter history and are already
    // reflected by chapter status, retry events, and counters; retaining them
    // here makes a long run look busy and can hide the actual queued work.
    // A retry-backoff row is likewise an internal timer, so it must not count
    // as an active event. Preserve insertion order for live rows and expose
    // only the first three queued rows.
    let queuedCount = 0;
    return [...compacted.values()].filter((task) => {
      if (task.status === "completed" || task.status === "reused" || task.status === "error") return false;
      if (task.label.startsWith("等待重试：")) return false;
      if (task.status !== "queued") return true;
      queuedCount += 1;
      return queuedCount <= 3;
    });
  };

  const chapterOrderValue = (chapter: Record<string, unknown>, fallback = Number.MAX_SAFE_INTEGER): number => numberValue(
    chapter.chapterOrder
      ?? chapter.chapter_order
      ?? chapter.order
      ?? chapter.chapterIndex
      ?? chapter.chapter_index,
    fallback,
  );
  const chapterNumberFallback = (chapter: Record<string, unknown>): number => {
    const text = `${stringValue(chapter.title)} ${stringValue(chapter.id)}`;
    const match = text.match(/(?:chapter|ch|第)\s*(\d+)/i);
    return match ? Number(match[1]) : Number.MAX_SAFE_INTEGER;
  };
  const compareChapterOrder = (left: Record<string, unknown>, right: Record<string, unknown>): number => {
    const orderDelta = chapterOrderValue(left) - chapterOrderValue(right);
    if (orderDelta !== 0) return orderDelta;
    const numberDelta = chapterNumberFallback(left) - chapterNumberFallback(right);
    if (numberDelta !== 0) return numberDelta;
    return stringValue(left.id).localeCompare(stringValue(right.id));
  };
  const uniqueChaptersById = (chapters: Record<string, unknown>[]): Record<string, unknown>[] => {
    const seen = new Set<string>();
    return chapters.filter((chapter) => {
      const chapterId = stringValue(chapter.id);
      if (!chapterId || seen.has(chapterId)) return false;
      seen.add(chapterId);
      return true;
    });
  };

  const isActiveTaskStage = (status: SummaryStageStatus): boolean => status === "running";

  const automaticExecutions = new Map<string, AutomaticExecution>();
  const automaticFailureCounts = new Map<string, number>();

  // Provider requests share one priority-ordered pool. A chapter remains
  // the scheduler's admission unit, while each scene request consumes one
  // actual model slot. Higher-priority rewrite work is selected before scene
  // identification and summary work whenever a slot is released.
  const createPriorityModelRequest = (capacity: number) => {
    type Waiter = {
      priority: 2 | 3 | 4 | 5 | 6;
      sequence: number;
      resolve: (release: () => void) => void;
    };
    let available = Math.max(1, Math.min(64, capacity));
    let sequence = 0;
    const waiters: Waiter[] = [];
    const release = (): void => {
      let nextIndex = -1;
      for (let index = 0; index < waiters.length; index += 1) {
        const candidate = waiters[index];
        const selected = nextIndex < 0 ? undefined : waiters[nextIndex];
        if (!selected || candidate.priority > selected.priority
          || (candidate.priority === selected.priority && candidate.sequence < selected.sequence)) {
          nextIndex = index;
        }
      }
      if (nextIndex >= 0) {
        const next = waiters.splice(nextIndex, 1)[0];
        // Let the operation's consumer publish its terminal task status before
        // admitting the next waiter. Without this turn boundary a queued scene
        // can be marked running in the same microtask that releases the prior
        // provider slot, leaving a transient UI frame with one more "进行中"
        // row than the configured concurrency.
        setTimeout(() => next.resolve(release), 0);
      } else {
        available += 1;
      }
    };
    const acquire = (priority: 2 | 3 | 4 | 5 | 6): Promise<() => void> => {
      if (available > 0) {
        available -= 1;
        return Promise.resolve(release);
      }
      return new Promise((resolve) => {
        waiters.push({ priority, sequence: sequence += 1, resolve });
      });
    };
    return async <T>(
      priority: 2 | 3 | 4 | 5 | 6,
      operation: () => Promise<T>,
      onAdmitted?: () => void,
      onReleased?: () => void,
    ): Promise<T> => {
      const releaseSlot = await acquire(priority);
      onAdmitted?.();
      try {
        return await operation();
      } finally {
        // The provider lease ends when `operation` settles.  Consumers may
        // still validate or publish the response afterwards, so notify them
        // before admitting the next waiter.  This keeps the live event panel
        // aligned with the actual provider pool instead of retaining the old
        // scene row while a newly admitted row is already running.
        onReleased?.();
        releaseSlot();
      }
    };
  };

  const runAutomatic = async (
    projectId: string,
    useCurrentModel = false,
    epoch = projectExecutionEpochs.get(projectId) ?? 0,
  ): Promise<5> => {
    if (automaticExecutions.has(projectId)) return 5;
    projectErrorOverrides.delete(projectId);
    const workspace = await requestUntilConnectionRecovers(
      () => options.requestJson<Record<string, unknown>>(
        compactWebImport ? executionWorkspacePath(projectId) : `/api/projects/` + encodeURIComponent(projectId) + `/workspace?summaryOnly=true`,
      ),
    );
    await loadModelCatalog();
    const snapshot = record(workspace.snapshot);
    const workspaceProject = record(workspace.project);
    const persistedRewriteQueue = hydrateAutomaticRewriteQueueOrder(projectId);
    const persistedManualRewriteQueue = hydrateManualRewriteQueueOrder(projectId);
    const workspaceChapterIds = new Set(
      (Array.isArray(workspace.chapters) ? workspace.chapters : [])
        .map(record)
        .map((chapter) => stringValue(chapter.id))
        .filter(Boolean),
    );
    const persistedManualOutcomes = rewriteChapterOutcomes.get(projectId) ?? new Map<string, Record<string, unknown>>();
    const persistedManualQueue = workspaceChapterIds.size
      ? persistedManualRewriteQueue.filter((chapterId) => {
        if (!workspaceChapterIds.has(chapterId)) return false;
        const outcomeStatus = stringValue(persistedManualOutcomes.get(chapterId)?.status).toLowerCase();
        if (["completed", "skipped"].includes(outcomeStatus)) return false;
        // A missing outcome means the click may have been persisted just
        // before the queued marker. Preserve it so a restart cannot discard
        // a request that was accepted during that small write window.
        return true;
      })
      : persistedManualRewriteQueue;
    if (persistedManualQueue.length !== persistedManualRewriteQueue.length) {
      persistManualRewriteQueueOrder(projectId, persistedManualQueue);
    }
    const durableStage = numberValue(
      workspaceProject.currentStage
        ?? workspaceProject.current_stage
        ?? record(workspace.workspace).stage,
      2,
    );
    const rememberedStage = Math.max(
      durableStage,
      projectStageOverrides.get(projectId) ?? 0,
      persistedRewriteQueue.length || persistedManualQueue.length ? 4 : 0,
    );
    // A pause/resume at rewrite must keep the workbench on rewrite.  The
    // automatic scheduler still shares one pool, but resetting the bridge
    // stage to summary made a resumed rewrite look like it had been inserted
    // ahead of the pipeline and hid the actual active rewrite rows.
    const initialAutomaticStage = Math.max(2, Math.min(4, rememberedStage)) as 2 | 3 | 4;
    const source = record(workspace.source);
    const split = record(workspace.split);
    const snapshotConfig = parseJson(snapshot.configJson ?? snapshot.config_json);
    let retryCount = Math.max(0, Math.min(10, numberValue(
      snapshot.autoRetryCount ?? snapshot.auto_retry_count,
      numberValue(snapshotConfig.autoRetryCount ?? snapshotConfig.auto_retry_count, 3),
    )));
    const summaryRetryDelayMs = retryDelayMsFromConfig(parseJson(
      snapshotConfig.summaryModelConfig ?? snapshotConfig.modelConfig,
    ));
    const rewriteRetryDelayMs = retryDelayMsFromConfig(parseJson(
      snapshotConfig.rewriteModelConfig ?? snapshotConfig.modelConfig,
    ));
    let configuredConcurrency = numberValue(snapshot.concurrency, 3);
    let configuredAllocationMode = normalizeRewriteAllocationMode(snapshotConfig.rewriteAllocationMode);
    try {
      const settings = await readProjectSettings(options.requestJson, projectId);
      const strategy = parseJson(settings.strategyJson);
      configuredAllocationMode = normalizeRewriteAllocationMode(
        strategy.rewriteAllocationMode ?? strategy.rewrite_allocation_mode ?? snapshotConfig.rewriteAllocationMode,
      );
      retryCount = Math.max(0, Math.min(10, numberValue(
        strategy.autoRetryCount ?? strategy.auto_retry_count,
        retryCount,
      )));
      configuredConcurrency = numberValue(strategy.concurrency ?? strategy.maxConcurrency, configuredConcurrency);
    } catch {
      // Older hosts may not expose the settings route.
    }
    configuredConcurrency = Math.max(1, Math.min(64, configuredConcurrency));

    const runs = await requestUntilConnectionRecovers(
      () => options.requestJson<{ runs?: unknown[] }>(
        `/api/projects/` + encodeURIComponent(projectId) + `/summary-runs`,
      ),
    );
    let run = record((runs.runs ?? []).at(-1));
    const sourceRevision = numberValue(source.revision);
    const splitRevision = numberValue(split.revision);
    const matchesSnapshot =
      stringValue(run.sourceId ?? run.source_id) === stringValue(source.id) &&
      numberValue(run.sourceRevision ?? run.source_revision) === sourceRevision &&
      numberValue(run.splitRevision ?? run.split_revision) === splitRevision;
    if (!stringValue(run.id) || !matchesSnapshot) {
      const started = await options.requestJson<{ run?: unknown }>(
        `/api/projects/` + encodeURIComponent(projectId) + `/summary-runs`,
        {
          method: "POST",
          body: JSON.stringify({
            sourceId: source.id,
            sourceRevision,
            splitRevision,
            snapshotJson: JSON.stringify({ ...snapshot, mode: "automatic", processingMode: "automatic" }),
            idempotencyKey: `renovel-auto-summary-` + projectId + `-` + sourceRevision + `-` + splitRevision,
            options: {},
          }),
        },
      );
      run = record(started.run);
    }
    const runId = stringValue(run.id);
    if (!runId) throw new Error("自动模式无法创建内容总结运行");
    if (["paused", "stopping"].includes(stringValue(run.status).toLowerCase())) {
      const resumed = await options.requestJson<{ run?: unknown }>(
        `/api/summary-runs/` + encodeURIComponent(runId) + `/continue`,
        { method: "POST" },
      );
      run = record(resumed.run ?? run);
    }

    const execution: AutomaticExecution = {
      projectId,
      epoch,
      runId,
      cancelRequested: false,
      retryCount,
      summaryRetries: new Map(),
      identificationRetries: new Map(),
      rewriteRetries: new Map(),
      retrying: new Set(),
      terminalRewriteSceneFailures: new Map(),
      queuedRewrite: new Set(),
      activeRewrite: new Set(),
      failed: new Set(),
      skipped: new Set(),
      publishedRewriteSeen: new Set(),
      summaryRetryDelayMs,
      rewriteRetryDelayMs,
      rewriteAllocationMode: configuredAllocationMode,
      rewriteConcurrency: configuredConcurrency,
      activeSummaryTaskLogs: [],
      retryReadyAt: new Map(),
      activeTasks: new Map(),
      admittedSummaryTasks: new Set(),
      manualRewriteQueue: new Set(persistedManualQueue),
      manualRewriteOrder: [...persistedManualQueue],
      manualRewriteDispatchStarted: new Set(),
      manualRewriteDispatchWaiters: new Set(),
      rewriteQueueOrder: hydrateAutomaticRewriteQueueOrder(projectId),
      rewriteTaskLogs: new Map(),
    };
    const modelRequest = createPriorityModelRequest(configuredConcurrency);
    automaticExecutions.set(projectId, execution);
    const executionEmit = (event: string, payload: unknown, force = false): void => {
      emit(event, payload, force, execution.epoch);
    };
    const summaryExecution: SummaryExecution = {
      projectId,
      epoch,
      runId,
      phase: "all",
      cancelRequested: false,
    };
    summaryExecutions.set(projectId, summaryExecution);
    projectStageOverrides.set(projectId, initialAutomaticStage);
    projectStatusOverrides.set(projectId, "running");
    executionEmit("pipeline-project-status", { projectId, status: "running", currentStage: initialAutomaticStage, processingMode: "automatic" });

    const keyFor = (stage: 2 | 3 | 4, chapterId: string): string => `${stage}:${chapterId}`;
    const retryMapFor = (stage: 2 | 3 | 4): Map<string, number> =>
      stage === 2 ? execution.summaryRetries
        : stage === 3 ? execution.identificationRetries
          : execution.rewriteRetries;
    const delayFor = (stage: 2 | 3 | 4): number =>
      stage === 4 ? execution.rewriteRetryDelayMs : execution.summaryRetryDelayMs;
    const nameFor = (stage: 2 | 3 | 4): string =>
      stage === 2 ? "内容总结" : stage === 3 ? "场景识别" : "AI改写";
    const operationFor = (stage: 2 | 3 | 4): "summary" | "identification" | "rewrite" =>
      stage === 2 ? "summary" : stage === 3 ? "identification" : "rewrite";

    const scheduleRetry = (stage: 2 | 3 | 4, chapterId: string, error?: unknown): void => {
      if (execution.cancelRequested || execution.failed.has(chapterId)) return;
      const retries = retryMapFor(stage);
      const current = retries.get(chapterId) ?? 0;
      if (current >= retryCount) {
        execution.failed.add(chapterId);
        if (stage === 4) removeManualRewriteChapter(execution, chapterId);
        executionEmit("pipeline-chapter-status", {
          projectId, chapterId, stage, status: "error", retryExhausted: true, retryCount: current,
        });
        return;
      }
      const attempt = current + 1;
      retries.set(chapterId, attempt);
      const configuredDelayMs = delayFor(stage);
      const delayMs = retryDelayForFailure(configuredDelayMs, attempt, error);
      execution.retryReadyAt.set(keyFor(stage, chapterId), Date.now() + delayMs);
      // Keep rewrite retries ahead of ordinary queued chapters once their
      // backoff expires. The scheduler removes this marker on admission and
      // adds it again if the retry fails again.
      if (stage === 4) execution.retrying.add(keyFor(stage, chapterId));
      executionEmit("pipeline-retry", {
        projectId, chapterId, stage,
        retryStage: stage === 2 ? "summary" : stage === 3 ? "identification" : "rewrite",
        attempt, maxRetries: retryCount, delayMs,
        ...(error ? { message: error instanceof Error ? error.message : String(error) } : {}),
      });
      // A retry may be scheduled after the active provider promise has already
      // released its slot. Wake the scheduler immediately so a ready retry is
      // not left behind an idle pool until the next unrelated poll.
      execution.wakeScheduler?.();
    };
    const retryReady = (stage: 2 | 3 | 4, chapterId: string): boolean => {
      const readyAt = execution.retryReadyAt.get(keyFor(stage, chapterId));
      return readyAt === undefined || readyAt <= Date.now();
    };
    const removeActive = (keys: string[], promise: Promise<unknown>): void => {
      for (const key of keys) {
        if (execution.activeTasks.get(key) === promise) execution.activeTasks.delete(key);
      }
    };
    // A rewrite batch owns one Promise even though its chapters settle at
    // different times. Wake the scheduler when the per-chapter callback frees
    // a slot; otherwise Promise.race would wait for the slowest chapter and
    // the newly available slot could stay idle.
    let schedulerWake: (() => void) | undefined;
    const rewriteSlotWaiters = new Set<() => void>();
    const rewriteWorkWaiters = new Set<() => void>();
    const waitForRewriteSlot = (): Promise<void> => new Promise((resolve) => {
      rewriteSlotWaiters.add(resolve);
    });
    const waitForRewriteWork = (): Promise<void> => new Promise((resolve) => {
      rewriteWorkWaiters.add(resolve);
    });
    const notifyRewriteSlot = (): void => {
      for (const resolve of rewriteSlotWaiters) resolve();
      rewriteSlotWaiters.clear();
    };
    const notifyRewriteWork = (): void => {
      for (const resolve of rewriteWorkWaiters) resolve();
      rewriteWorkWaiters.clear();
    };
    let schedulerWakePending = false;
    const wakeScheduler = (): void => {
      const resolve = schedulerWake;
      schedulerWake = undefined;
      if (resolve) resolve();
      else schedulerWakePending = true;
    };
    execution.wakeScheduler = wakeScheduler;
    const waitForActiveTask = async (): Promise<void> => {
      if (schedulerWakePending) {
        schedulerWakePending = false;
        return;
      }
      const activePromises = [...execution.activeTasks.values()];
      let resolveWake: (() => void) | undefined;
      let retryTimer: ReturnType<typeof setTimeout> | undefined;
      const wakePromise = new Promise<void>((resolve) => {
        resolveWake = resolve;
        schedulerWake = resolve;
      });
      const waits = [...activePromises, wakePromise];
      if (execution.activeTasks.size < configuredConcurrency) {
        const futureRetries = [...execution.retryReadyAt.values()].filter((readyAt) => readyAt > Date.now());
        if (futureRetries.length) {
          waits.push(new Promise<void>((resolve) => {
            retryTimer = setTimeout(resolve, Math.max(1, Math.min(...futureRetries) - Date.now()));
          }));
        }
      }
      try {
        await Promise.race(waits);
      } finally {
        if (retryTimer !== undefined) clearTimeout(retryTimer);
        if (schedulerWake === resolveWake) schedulerWake = undefined;
      }
    };

    const waitForSummaryTaskAfterSubmitFailure = async (
      stage: 2 | 3,
      chapterId: string,
    ): Promise<SummaryStageStatus | "unknown"> => {
      // A fetch rejection says nothing about the server worker. Keep the
      // scheduler slot occupied while reconciling the durable chapter row so
      // a retry cannot overlap a provider request that is still running.
      const deadline = Date.now() + 15 * 60_000;
      let delayMs = 1_000;
      while (Date.now() < deadline && !execution.cancelRequested) {
        try {
          const payload = await requestWithTransientRetry(() => options.requestJson<Record<string, unknown>>(
            `/api/projects/${encodeURIComponent(projectId)}/workspace?progressOnly=true`,
          ));
          const chapter = (Array.isArray(payload.chapters) ? payload.chapters : [])
            .map(record)
            .find((item) => stringValue(item.id) === chapterId);
          if (chapter) {
            const status = summaryStageStatus(record(chapter.summary), stage === 2 ? "summary" : "identification");
            if (status === "completed" || status === "error") return status;
          }
        } catch {
          // Continue holding the slot. A transient read failure cannot be
          // treated as proof that the server-side provider call ended.
        }
        await new Promise((resolve) => setTimeout(resolve, delayMs));
        delayMs = Math.min(5_000, Math.round(delayMs * 1.5));
      }
      return "unknown";
    };

    const startSummaryTask = (chapter: Record<string, unknown>, stage: 2 | 3): void => {
      const chapterId = stringValue(chapter.id);
      const key = keyFor(stage, chapterId);
      if (!chapterId || execution.activeTasks.has(key) || !retryReady(stage, chapterId)) return;
      execution.retryReadyAt.delete(key);
      execution.admittedSummaryTasks.delete(key);
      const chapterTitle = stringValue(chapter.title, chapterId);
      executionEmit("pipeline-chapter-status", {
        projectId, chapterId, stage, stageName: nameFor(stage), operation: operationFor(stage),
        status: "running", chapterTitle,
      });
      const promise = modelRequest(stage, () => options.requestJson(
        `/api/summary-runs/` + encodeURIComponent(runId) + `/process`,
        {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            stage: stage === 2 ? "summary" : "identification",
            chapterIds: [chapterId],
            ...(useCurrentModel ? { useCurrentModel: true } : {}),
          }),
        },
      ), () => {
        execution.admittedSummaryTasks.add(key);
        execution.wakeScheduler?.();
      }).catch(async (error) => {
        if (execution.cancelRequested) return;
        const status = await waitForSummaryTaskAfterSubmitFailure(stage, chapterId);
        if (!execution.cancelRequested && (status === "error" || status === "unknown")) {
          scheduleRetry(stage, chapterId, error);
        }
      }).finally(() => {
        execution.admittedSummaryTasks.delete(key);
        if (execution.activeTasks.get(key) === promise) execution.activeTasks.delete(key);
        execution.wakeScheduler?.();
      });
      execution.activeTasks.set(key, promise);
    };

    const startIdentificationRepair = (chapter: Record<string, unknown>): void => {
      const chapterId = stringValue(chapter.id);
      const key = keyFor(3, chapterId);
      if (!chapterId || execution.activeTasks.has(key) || !retryReady(3, chapterId)) return;
      execution.retryReadyAt.delete(key);
      execution.admittedSummaryTasks.delete(key);
      const chapterTitle = stringValue(chapter.title, chapterId);
      executionEmit("pipeline-chapter-status", {
        projectId, chapterId, stage: 3, stageName: "场景识别", operation: "identification",
        status: "running", chapterTitle, repair: true,
      });
      const promise = modelRequest(3, () => options.requestJson(
        `/api/summary-runs/` + encodeURIComponent(runId) + `/chapters/` +
          encodeURIComponent(chapterId) + `/regenerate`,
        {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ useCurrentModel: true, identificationOnly: true }),
        },
      ), () => {
        execution.admittedSummaryTasks.add(key);
        execution.wakeScheduler?.();
      }).catch((error) => {
        if (!execution.cancelRequested) scheduleRetry(3, chapterId, error);
      }).finally(() => {
        execution.admittedSummaryTasks.delete(key);
        if (execution.activeTasks.get(key) === promise) execution.activeTasks.delete(key);
        execution.wakeScheduler?.();
      });
      execution.activeTasks.set(key, promise);
    };

    const markNoSceneSkipped = (chapter: Record<string, unknown>): void => {
      const chapterId = stringValue(chapter.id);
      if (!chapterId || execution.skipped.has(chapterId)) return;
      execution.skipped.add(chapterId);
      const outcomes = rewriteChapterOutcomes.get(projectId) ?? new Map<string, Record<string, unknown>>();
      rewriteChapterOutcomes.set(projectId, outcomes);
      outcomes.set(chapterId, {
        status: "skipped",
        skipReason: "no_scene",
        chapterTitle: stringValue(chapter.title, chapterId),
        qualityStatus: "no_scene_skipped",
      });
      removeManualRewriteChapter(execution, chapterId);
      removeAutomaticRewriteQueueChapter(projectId, chapterId);
      execution.rewriteQueueOrder = (automaticRewriteQueueOrder.get(projectId) ?? execution.rewriteQueueOrder)
        .filter((queuedChapterId) => queuedChapterId !== chapterId);
      persistRewriteResumeState(projectId);
      executionEmit("pipeline-chapter-status", {
        projectId, chapterId, stage: 4, status: "skipped", skipReason: "no_scene",
        chapterTitle: stringValue(chapter.title, chapterId),
      });
    };

    const markPublishedRewriteCompleted = (chapter: Record<string, unknown>): void => {
      const chapterId = stringValue(chapter.id);
      if (!chapterId) return;
      execution.publishedRewriteSeen.add(chapterId);
      // A provider failure may have scheduled a delayed retry just before the
      // publication became visible in the next workspace poll. A published
      // chapter is terminal; remove the stale retry marker so the footer does
      // not keep showing "等待重试" and pause/resume cannot enqueue it again.
      for (const stage of [2, 3, 4] as const) {
        const stageKey = keyFor(stage, chapterId);
        execution.retryReadyAt.delete(stageKey);
        execution.retrying.delete(stageKey);
      }
      execution.summaryRetries.delete(chapterId);
      execution.identificationRetries.delete(chapterId);
      execution.rewriteRetries.delete(chapterId);
      execution.failed.delete(chapterId);
      execution.queuedRewrite.delete(keyFor(4, chapterId));
      execution.activeRewrite.delete(chapterId);
      removeManualRewriteChapter(execution, chapterId);
      removeAutomaticRewriteQueueChapter(projectId, chapterId);
      execution.rewriteQueueOrder = (automaticRewriteQueueOrder.get(projectId) ?? execution.rewriteQueueOrder)
        .filter((queuedChapterId) => queuedChapterId !== chapterId);
      // A retry may already have been admitted to the rewrite worker before
      // the durable publication became visible in the next workspace poll.
      // Remove that stale snapshot as well; clearing only retryReadyAt leaves
      // the old chapter in pendingChapters, where it can be planned again.
      const rewriteExecution = rewriteExecutions.get(projectId);
      rewriteExecution?.pendingChapters?.delete(chapterId);
      rewriteExecution?.pendingPriorities?.delete(chapterId);
      rewriteExecution?.forceChapterIds?.delete(chapterId);
      for (const [key, task] of execution.rewriteTaskLogs) {
        if (task.chapterId === chapterId) execution.rewriteTaskLogs.delete(key);
      }
      const rewrite = record(chapter.currentRewrite ?? chapter.current_rewrite);
      const outcomes = rewriteChapterOutcomes.get(projectId) ?? new Map<string, Record<string, unknown>>();
      rewriteChapterOutcomes.set(projectId, outcomes);
      const qualityStatus = stringValue(rewrite.qualityStatus ?? rewrite.quality_status).toLowerCase();
      outcomes.set(chapterId, {
        status: "completed",
        chapterTitle: stringValue(chapter.title, chapterId),
        reused: true,
        ...(qualityStatus ? { qualityStatus } : {}),
      });
      persistRewriteResumeState(projectId);
    };

    const markTerminalRewriteSceneFailure = (chapterId: string): boolean => {
      const failedScenes = execution.terminalRewriteSceneFailures.get(chapterId);
      if (!failedScenes?.size) return false;
      const key = keyFor(4, chapterId);
      if (execution.failed.has(chapterId)) return true;
      execution.failed.add(chapterId);
      execution.retryReadyAt.delete(key);
      execution.retrying.delete(key);
      execution.queuedRewrite.delete(key);
      removeManualRewriteChapter(execution, chapterId);
      const outcome = rewriteChapterOutcomes.get(projectId)?.get(chapterId);
      executionEmit("pipeline-chapter-status", {
        projectId,
        chapterId,
        stage: 4,
        stageName: "AI改写",
        operation: "rewrite",
        status: "error",
        retryExhausted: true,
        retryCount,
        maxRetries: retryCount,
        failedWindowIds: [...failedScenes],
        chapterTitle: stringValue(outcome?.chapterTitle, chapterId),
      });
      return true;
    };

    const runRewriteBatch = async (
      chapters: Record<string, unknown>[],
      maxConcurrency: number,
      onChapterStarted?: (chapterId: string) => void,
      onChapterSettled?: (chapterId: string) => void,
      onSlotAvailable?: () => void,
      waitForSlot?: () => Promise<void>,
      onWorkAvailable?: () => void,
      waitForWork?: () => Promise<void>,
      modelRequest?: <T>(priority: 2 | 3 | 4 | 5 | 6, operation: () => Promise<T>) => Promise<T>,
      rewritePriority: 4 | 5 | 6 = 4,
      forceChapterIds: Set<string> = new Set(),
    ): Promise<void> => {
      const chapterIds = new Set(chapters.map((chapter) => stringValue(chapter.id)).filter(Boolean));
      if (!chapterIds.size || execution.cancelRequested) return;
      try {
        await executeRewrite(projectId, chapterIds, {
          automatic: true,
          autoRetryCount: retryCount,
          maxConcurrency,
          retryDelayMs: execution.rewriteRetryDelayMs,
          rewriteAllocationMode: execution.rewriteAllocationMode,
          onChapterStarted: (chapterId) => {
            // Dynamic manual requests are admitted after the initial batch
            // starts. Include them in the batch's terminal cleanup so a
            // final failure releases its manual FIFO entry as well.
            chapterIds.add(chapterId);
            onChapterStarted?.(chapterId);
          },
          onChapterSettled,
          onSlotAvailable,
          waitForSlot,
          pendingChapters: new Map(),
          pendingPriorities: new Set(),
          forceChapterIds,
          rewritePriority,
          taskLogs: execution.rewriteTaskLogs,
          onWorkAvailable,
          waitForWork,
          acceptingWork: true,
          modelRequest,
        });
      } catch (error) {
        for (const chapterId of chapterIds) {
          if (execution.publishedRewriteSeen.has(chapterId)) continue;
          if (!execution.cancelRequested && rewritePriority === 6) execution.manualRewriteQueue.add(chapterId);
          if (!markTerminalRewriteSceneFailure(chapterId)) scheduleRetry(4, chapterId, error);
        }
      }
      const outcomes = rewriteChapterOutcomes.get(projectId);
      for (const chapterId of chapterIds) {
        if (execution.publishedRewriteSeen.has(chapterId)) continue;
        const outcome = outcomes?.get(chapterId);
        if (outcome && ["completed", "skipped"].includes(stringValue(outcome.status))) continue;
        if (!execution.cancelRequested && rewritePriority === 6) execution.manualRewriteQueue.add(chapterId);
        if (!execution.cancelRequested && !markTerminalRewriteSceneFailure(chapterId)) {
          scheduleRetry(4, chapterId, new Error("改写章节未产生可发布结果"));
        }
      }
    };

    const publishedAutomaticChapterStages = new Map<string, string>();
    const publishAutomaticChapterStages = (chapters: Record<string, unknown>[]): void => {
      for (const chapter of chapters) {
        const chapterId = stringValue(chapter.id);
        if (!chapterId) continue;
        const summary = record(chapter.summary);
        const summaryStatus = summaryStageStatus(summary, "summary");
        const identificationStatus = summaryStageStatus(summary, "identification");
        const chapterTitle = stringValue(chapter.title, chapterId);
        const statusKey = `${summaryStatus}:${identificationStatus}`;
        if (publishedAutomaticChapterStages.get(chapterId) === statusKey) continue;
        publishedAutomaticChapterStages.set(chapterId, statusKey);
        executionEmit("pipeline-chapter-status", {
          projectId,
          chapterId,
          stage: 2,
          stageName: "内容总结",
          operation: "summary",
          status: summaryStatus,
          chapterTitle,
        });
        executionEmit("pipeline-chapter-status", {
          projectId,
          chapterId,
          stage: 3,
          stageName: "场景识别",
          operation: "identification",
          status: identificationStatus,
          chapterTitle,
        });
      }
    };

    let lastPublishedAutomaticStage = initialAutomaticStage;
    const emitActiveTaskProgress = (chapters: Record<string, unknown>[]): void => {
      // Automatic polling is the durable read-model refresh boundary. Publish
      // changed summary/identification statuses here so the legacy footer's
      // completed count follows the workspace instead of the last local
      // rewrite frame (which can remain unchanged while a provider request is
      // still open).
      publishAutomaticChapterStages(chapters);
      const titleById = new Map(
        chapters.map((chapter) => [stringValue(chapter.id), stringValue(chapter.title, stringValue(chapter.id))]),
      );
      const rewriteTaskLogs = [...execution.rewriteTaskLogs.values()];
      const logs = collectAutomaticActiveTaskLogs(execution, titleById, rewriteTaskLogs)
        .sort((left, right) => right.stage - left.stage || left.chapterId.localeCompare(right.chapterId));
      // A failed provider call releases its active slot while the retry
      // backoff is pending. Keep that chapter visible in the detail list so a
      // running footer cannot claim work is active while showing no tasks.
      for (const key of execution.retryReadyAt.keys()) {
        const separator = key.indexOf(":");
        const stage = Number(key.slice(0, separator)) as 2 | 3 | 4;
        const chapterId = key.slice(separator + 1);
        if (!chapterId || logs.some((entry) => entry.stage === stage && entry.chapterId === chapterId)) continue;
        const chapterTitle = titleById.get(chapterId) ?? chapterId;
        logs.push({
          ...activeTaskLog(stage, chapterId, chapterTitle, "queued"),
          label: `等待重试：${activeTaskLog(stage, chapterId, chapterTitle, "queued").label}`,
        });
      }
      // Stage-4 rewrite rows are published by the rewrite worker itself. Keep
      // only summary/identification rows here; otherwise the automatic pool
      // event and the rewrite event describe the same chapter twice.
      execution.activeSummaryTaskLogs = logs.filter((entry) => entry.stage !== 4);
      const currentStage: 2 | 3 | 4 = logs[0]?.stage ?? 2;
      executionEmit("pipeline-progress", {
        projectId, stage: currentStage, stageName: nameFor(currentStage), operation: operationFor(currentStage),
        // An empty pool is also a live scheduler state: it can be waiting for
        // the next retry window or for a slow provider response to settle.
        // Only the durable terminal project-status event may release Pause.
        status: "running",
        chapterId: logs[0]?.chapterId ?? "",
        chapterTitle: logs.map((entry) => entry.label).join("、"),
        activeChapterTitles: logs.map((entry) => entry.chapterTitle),
        activeTaskLogs: logs,
      });
      if (currentStage !== lastPublishedAutomaticStage) {
        lastPublishedAutomaticStage = currentStage;
        projectStageOverrides.set(projectId, currentStage);
        executionEmit("pipeline-project-status", {
          projectId,
          status: "running",
          currentStage,
          processingMode: "automatic",
        });
      }
    };

    try {
      const candidateCache = new Map<string, Record<string, unknown>[]>();
      for (let poll = 0; poll < 86_400; poll += 1) {
        if (execution.cancelRequested || summaryExecution.cancelRequested) return 5;
        // Candidate authorization can change when a previously pending
        // identification chapter finishes. Keep this cache scoped to one
        // durable workspace poll so a transient empty result or a newly
        // published revision cannot hide rewrite work on later polls.
        candidateCache.clear();
        let allSceneCandidates: Record<string, unknown>[] | undefined;
        // Automatic scheduling only needs stage metadata and word counts. A
        // full workspace response includes the source text and rewrite
        // history for every chapter; polling that payload once per scheduler
        // turn made long books look like provider failures and amplified
        // WebView memory pressure.
        const refreshed = await requestUntilConnectionRecovers(
          () => options.requestJson<Record<string, unknown>>(
            `/api/projects/` + encodeURIComponent(projectId) + `/workspace?progressOnly=true`,
          ),
          () => execution.cancelRequested || summaryExecution.cancelRequested,
        );
        const chapters = uniqueChaptersById(
          (Array.isArray(refreshed.chapters) ? refreshed.chapters : [])
            .map(record)
            .sort(compareChapterOrder),
        );
        const skipped = await requestUntilConnectionRecovers(
          () => readSummarySkipChapterIds(options.requestJson, projectId),
          () => execution.cancelRequested || summaryExecution.cancelRequested,
        );
        // The approved scene set is the durable authorization for automatic
        // rewrite.  A per-chapter candidate read can be stale, empty, or
        // return the review-required view after a restart; it must not demote
        // an already approved chapter back into the identification lane.
        let approvedRewriteChapterIds = new Set<string>();
        try {
          const approved = await requestUntilConnectionRecovers(
            () => options.requestJson<{ set?: unknown }>(
              `/api/summary-runs/` + encodeURIComponent(runId) + `/approved-scenes`,
            ),
            () => execution.cancelRequested || summaryExecution.cancelRequested,
          );
          const approvedSet = record(approved.set);
          approvedRewriteChapterIds = new Set(
            (Array.isArray(approvedSet.scenes) ? approvedSet.scenes : [])
              .map(record)
              .map((scene) => stringValue(scene.chapterId ?? scene.chapter_id))
              .filter(Boolean),
          );
        } catch {
          // Older hosts may not expose approved-scenes to the automatic lane;
          // the candidate endpoint remains the fallback authorization source.
        }
        const summaryTasks: Record<string, unknown>[] = [];
        const identificationTasks: Record<string, unknown>[] = [];
        const repairTasks: Record<string, unknown>[] = [];
        const manualRewriteTasks: Record<string, unknown>[] = [];
        const retryRewriteTasks: Record<string, unknown>[] = [];
        const rewriteTasks: Record<string, unknown>[] = [];
        const liveRewriteExecutionForCollection = rewriteExecutions.get(projectId);

        for (const chapter of chapters) {
          const chapterId = stringValue(chapter.id);
          if (!chapterId || skipped.has(chapterId) || execution.failed.has(chapterId)) continue;
          // A publication response is the in-memory write fence for this
          // execution.  The next progress-only workspace snapshot may lag
          // that response, so do not enqueue the same chapter again while
          // waiting for the durable read model to catch up.
          if (execution.publishedRewriteSeen.has(chapterId)) continue;
          const summary = record(chapter.summary);
          const summaryStatus = summaryStageStatus(summary, "summary");
          const identificationStatus = summaryStageStatus(summary, "identification");
          const rawIdentificationStatus = stringValue(summaryField(summary, "identificationStatus")).toLowerCase();
          if (summaryStatus === "error") {
            const key = keyFor(2, chapterId);
            if (!execution.activeTasks.has(key) && !execution.failed.has(chapterId)) {
              if (execution.retryReadyAt.has(key)) {
                if (retryReady(2, chapterId)) summaryTasks.push(chapter);
              } else {
                scheduleRetry(
                  2,
                  chapterId,
                  new Error(stringValue(summaryField(summary, "errorMessage"), "内容总结提供商请求失败")),
                );
              }
            }
            continue;
          }
          if (summaryStatus !== "completed") {
            if (!execution.activeTasks.has(keyFor(2, chapterId)) && retryReady(2, chapterId)) summaryTasks.push(chapter);
            continue;
          }
          // An approved scene set is the durable authorization for rewrite.
          // After pause/resume the chapter read model can lag that set and
          // still report identification as pending, running, or
          // `succeeded_with_review`.  Do not demote an already approved,
          // rewrite-needed chapter back into the identification lane; the
          // rewrite worker will use the approved set as its source of truth.
          const approvedChapter = approvedRewriteChapterIds.has(chapterId);
          // The progress-only Web workspace intentionally omits the full
          // rewrite reason (and therefore reports `needsRewrite` as null),
          // while the approved-scene set is the durable authorization for
          // automatic rewrite.  Treat that set as sufficient evidence here;
          // otherwise a page-resumed Web scheduler can keep dispatching
          // summary/identification work forever and never admit stage 4.
          const approvedRewriteReady = approvedChapter
            && !chapterHasResumableRewrite(chapter);
          if (!approvedRewriteReady
            && identificationStatus === "error" && rawIdentificationStatus !== "succeeded_with_review") {
            const key = keyFor(3, chapterId);
            if (!execution.activeTasks.has(key) && !execution.failed.has(chapterId)) {
              if (execution.retryReadyAt.has(key)) {
                if (retryReady(3, chapterId)) identificationTasks.push(chapter);
              } else {
                scheduleRetry(
                  3,
                  chapterId,
                  new Error(stringValue(summaryField(summary, "errorMessage"), "场景识别提供商请求失败")),
                );
              }
            }
            continue;
          }
          if (!approvedRewriteReady && identificationStatus !== "completed") {
            if (!execution.activeTasks.has(keyFor(3, chapterId)) && retryReady(3, chapterId)) identificationTasks.push(chapter);
            continue;
          }
          if (chapter.rewriteKeptOriginal === true) continue;
          const manualRewriteRequested = execution.manualRewriteQueue.has(chapterId)
            || execution.manualRewriteOrder.includes(chapterId);
          // A published rewrite is reusable only after this chapter's summary
          // and scene identification are durable. Otherwise a stale rewrite
          // checkpoint can make the whole automatic run look terminal while
          // the summary worker is still processing the chapter.
          if (!manualRewriteRequested && chapterHasResumableRewrite(chapter)) {
            markPublishedRewriteCompleted(chapter);
            continue;
          }
          if (!manualRewriteRequested && (execution.activeTasks.has(keyFor(4, chapterId)) || execution.queuedRewrite.has(keyFor(4, chapterId)))) continue;
          let candidates = candidateCache.get(chapterId);
          // Approved scenes are already durable authorization.  Use a small
          // chapter marker for scheduling instead of re-reading the full
          // candidate endpoint for every approved chapter after a restart;
          // the rewrite worker later loads the complete approved set for the
          // source-bound plan.
          if (!candidates && approvedRewriteChapterIds.has(chapterId)) {
            candidates = [{ chapterId }];
            candidateCache.set(chapterId, candidates);
          } else if (!candidates) {
            try {
              if (!allSceneCandidates) {
                const payload = await options.requestJson<{ candidates?: unknown[] }>(
                  `/api/summary-runs/` + encodeURIComponent(runId) + `/scene-candidates`,
                );
                allSceneCandidates = (payload.candidates ?? []).map(record);
              }
              candidates = allSceneCandidates.filter((candidate) =>
                stringValue(candidate.chapterId ?? candidate.chapter_id) === chapterId,
              );
              candidateCache.set(chapterId, candidates);
            } catch (error) {
              if (retryReady(4, chapterId)) scheduleRetry(4, chapterId, error);
              continue;
            }
          }
          if (!approvedChapter && candidates.some((candidate) => Boolean(candidate.reviewRequired ?? candidate.review_required))) {
            candidateCache.delete(chapterId);
            if (retryReady(3, chapterId)) repairTasks.push(chapter);
            continue;
          }
          if (!candidates.length) {
            if (approvedChapter) {
              if (retryReady(4, chapterId)) rewriteTasks.push(chapter);
              continue;
            }
            markNoSceneSkipped(chapter);
            continue;
          }
          if (!retryReady(4, chapterId)) continue;
          // A publication can finish before the next progress-only workspace
          // read observes the new rewrite revision. Keep the in-memory
          // outcome as the scheduler's write fence so that stale snapshots
          // cannot enqueue the same chapter for a second rewrite.
          // The durable workspace is the publication fence.  A browser
          // resume record can contain a completed/skipped outcome from an
          // older execution that never reached the database (for example a
          // provider failure during publish).  Do not let that stale local
          // marker hide an approved chapter from the automatic rewrite queue.
          // `chapterHasResumableRewrite` above already handles the durable
          // published case, while the no-candidate branch handles skips.
          if (manualRewriteRequested && liveRewriteExecutionForCollection?.activeChapterIds.has(chapterId)) continue;
          if (manualRewriteRequested) manualRewriteTasks.push(chapter);
          else if (execution.retrying.has(keyFor(4, chapterId))) retryRewriteTasks.push(chapter);
          else rewriteTasks.push(chapter);
        }

        // Preserve the rewrite admission order across a pause/restart.  The
        // durable workspace tells us which chapters are already published;
        // every other saved id remains in its previous position and newly
        // discovered chapters append in novel order.  This keeps a resume
        // from promoting the whole rewrite backlog merely because a fresh
        // automatic execution object was created.
        const rewriteChapterById = new Map(chapters.map((chapter) => [stringValue(chapter.id), chapter]));
        const retainedRewriteOrder = execution.rewriteQueueOrder.filter((chapterId) => {
          const chapter = rewriteChapterById.get(chapterId);
          return Boolean(
            chapter
              && !skipped.has(chapterId) && chapter.rewriteKeptOriginal !== true
              && (approvedRewriteChapterIds.has(chapterId) || chapterNeedsRewrite(chapter))
              && !chapterHasResumableRewrite(chapter),
          );
        });
        const discoveredRewriteIds = [
          ...manualRewriteTasks,
          ...retryRewriteTasks,
          ...rewriteTasks,
        ].map((chapter) => stringValue(chapter.id)).filter(Boolean);
        const retainedIds = new Set(retainedRewriteOrder);
        for (const chapterId of discoveredRewriteIds) {
          if (!retainedIds.has(chapterId)) {
            retainedRewriteOrder.push(chapterId);
            retainedIds.add(chapterId);
          }
        }
        execution.rewriteQueueOrder = retainedRewriteOrder;
        persistAutomaticRewriteQueueOrder(projectId, execution.rewriteQueueOrder);
        const rewriteQueueRank = new Map(execution.rewriteQueueOrder.map((chapterId, index) => [chapterId, index]));
        const manualRewriteRank = new Map(execution.manualRewriteOrder.map((chapterId, index) => [chapterId, index]));
        const sortRewriteTasks = (left: Record<string, unknown>, right: Record<string, unknown>): number => {
          const leftManualRank = manualRewriteRank.get(stringValue(left.id));
          const rightManualRank = manualRewriteRank.get(stringValue(right.id));
          if (leftManualRank !== undefined && rightManualRank !== undefined && leftManualRank !== rightManualRank) return leftManualRank - rightManualRank;
          if (leftManualRank !== undefined && rightManualRank === undefined) return -1;
          if (leftManualRank === undefined && rightManualRank !== undefined) return 1;
          const leftRank = rewriteQueueRank.get(stringValue(left.id));
          const rightRank = rewriteQueueRank.get(stringValue(right.id));
          if (leftRank !== undefined && rightRank !== undefined && leftRank !== rightRank) return leftRank - rightRank;
          if (leftRank !== undefined && rightRank === undefined) return -1;
          if (leftRank === undefined && rightRank !== undefined) return 1;
          return compareChapterOrder(left, right);
        };
        manualRewriteTasks.sort(sortRewriteTasks);
        retryRewriteTasks.sort(sortRewriteTasks);
        rewriteTasks.sort(sortRewriteTasks);

        // Summary/identification entries in `activeTasks` represent requests
        // that the scheduler can submit immediately. Stage-4 entries reserve a
        // rewrite worker; that worker may be waiting at the chapter-order gate
        // before it has an admitted provider request, but its reservation must
        // still prevent lower-priority lanes from filling the same slot.
        // Otherwise a rewrite backlog can sit behind newly admitted summary
        // work even though the provider pool itself is priority ordered.
        let rewriteExecution = rewriteExecutions.get(projectId);
        const activeSummaryTaskCount = [...execution.activeTasks.keys()]
          .filter((key) => !key.startsWith("4:")).length;
        const activeRewriteReservationCount = [...execution.activeTasks.keys()]
          .filter((key) => key.startsWith("4:")).length;
        let slots = Math.max(0, configuredConcurrency - activeSummaryTaskCount - activeRewriteReservationCount);
        // Keep one shared project pool and consume every genuinely free slot
        // from the highest-priority ready lane first. A rewrite backlog may
        // wait in its chapter-order gate without starving otherwise free
        // provider capacity.
        if (rewriteExecution && rewriteExecution.acceptingWork !== false
          && (manualRewriteTasks.length || retryRewriteTasks.length || rewriteTasks.length)) {
          // The workspace poll may discover a chapter after the rewrite
          // worker started planning its original slice. Put it into the same
          // chapter queue so the worker can use the next released slot.
          rewriteExecution.chapterIds ??= new Set();
          rewriteExecution.pendingChapters ??= new Map();
          rewriteExecution.pendingPriorities ??= new Set();
          rewriteExecution.forceChapterIds ??= new Set();
          const activeRewriteExecution = rewriteExecution;
          const enqueue = (chapter: Record<string, unknown>, prioritized: boolean, retry = false): void => {
            const chapterId = stringValue(chapter.id);
            const key = keyFor(4, chapterId);
            if (!chapterId) return;
            if (activeRewriteExecution.pendingChapters?.has(chapterId)) {
              if (prioritized || retry) {
                activeRewriteExecution.forceChapterIds?.add(chapterId);
                activeRewriteExecution.pendingPriorities?.add(chapterId);
                if (prioritized) execution.manualRewriteQueue.delete(chapterId);
                if (retry) {
                  execution.retrying.delete(key);
                  execution.retryReadyAt.delete(key);
                }
              }
              return;
            }
            if (!prioritized && !retry && activeRewriteExecution.chapterIds?.has(chapterId)) return;
            if (prioritized || retry) activeRewriteExecution.forceChapterIds?.add(chapterId);
            activeRewriteExecution.chapterIds?.add(chapterId);
            activeRewriteExecution.pendingChapters?.set(chapterId, chapter);
            if (prioritized || retry) activeRewriteExecution.pendingPriorities?.add(chapterId);
            execution.queuedRewrite.add(key);
            if (prioritized) execution.manualRewriteQueue.delete(chapterId);
            if (retry) {
              execution.retrying.delete(key);
              execution.retryReadyAt.delete(key);
            }
          };
          for (const chapter of manualRewriteTasks.splice(0, manualRewriteTasks.length)) enqueue(chapter, true);
          for (const chapter of retryRewriteTasks.splice(0, retryRewriteTasks.length)) enqueue(chapter, false, true);
          for (const chapter of rewriteTasks.splice(0, rewriteTasks.length)) enqueue(chapter, false);
          rewriteExecution.acceptingWork = true;
          notifyRewriteWork();
        }
        const preferredRewriteTasks = manualRewriteTasks.length
          ? manualRewriteTasks
          : retryRewriteTasks.length
            ? retryRewriteTasks
            : rewriteTasks;
        const preferredRewritePriority: 4 | 5 | 6 = manualRewriteTasks.length ? 6 : retryRewriteTasks.length ? 5 : 4;
        const preferredForceChapterIds = manualRewriteTasks.length || retryRewriteTasks.length
          ? new Set(preferredRewriteTasks.map((chapter) => stringValue(chapter.id)))
          : new Set<string>();
        if (slots > 0 && preferredRewriteTasks.length && !rewriteExecution) {
          // Give the rewrite worker the full ready backlog. It starts only
          // `slots` jobs at once and pulls the next chapter as each job
          // settles, keeping every configured slot occupied throughout a
          // long rewrite queue instead of waiting for a whole batch to drain.
          const batch = preferredRewriteTasks.splice(0, preferredRewriteTasks.length);
          if (preferredRewritePriority === 6) {
            for (const chapter of batch) execution.manualRewriteQueue.delete(stringValue(chapter.id));
          }
          for (const chapter of batch) execution.retrying.delete(keyFor(4, stringValue(chapter.id)));
          const initialBatch = batch.slice(0, slots);
          const keys = batch.map((chapter) => keyFor(4, stringValue(chapter.id)));
          const initialKeys = new Set(initialBatch.map((chapter) => keyFor(4, stringValue(chapter.id))));
          for (const key of keys) execution.retryReadyAt.delete(key);
          let promise: Promise<void>;
          promise = runRewriteBatch(
            batch,
            configuredConcurrency,
            (chapterId) => {
              const key = keyFor(4, chapterId);
              execution.queuedRewrite.delete(key);
              if (!execution.activeTasks.has(key)) execution.activeTasks.set(key, promise);
              wakeScheduler();
            },
            (chapterId) => {
              execution.activeTasks.delete(keyFor(4, chapterId));
              execution.queuedRewrite.delete(keyFor(4, chapterId));
              notifyRewriteSlot();
              wakeScheduler();
            },
            notifyRewriteSlot,
            waitForRewriteSlot,
            notifyRewriteWork,
            waitForRewriteWork,
            modelRequest,
            preferredRewritePriority,
            preferredForceChapterIds,
          );
          for (const key of initialKeys) execution.activeTasks.set(key, promise);
          for (const key of keys) {
            if (!initialKeys.has(key)) execution.queuedRewrite.add(key);
          }
          rewriteExecution = rewriteExecutions.get(projectId);
          promise.finally(() => {
            removeActive(keys, promise);
            for (const key of keys) execution.queuedRewrite.delete(key);
            wakeScheduler();
          }).catch(() => undefined);
          slots -= initialBatch.length;
        }

        // The rewrite worker owns all queued chapters and pulls the next one
        // as each active worker settles. Use any genuinely free capacity for
        // the other lanes only when no rewrite reservation remains.
        const nonRewriteQueues = [
          { stage: 3 as const, chapters: repairTasks, start: startIdentificationRepair },
          { stage: 3 as const, chapters: identificationTasks, start: (chapter: Record<string, unknown>) => startSummaryTask(chapter, 3) },
          { stage: 2 as const, chapters: summaryTasks, start: (chapter: Record<string, unknown>) => startSummaryTask(chapter, 2) },
        ];
        const rewriteHasPendingWork = Boolean(
          rewriteExecution
          && ((rewriteExecution.pendingChapters?.size ?? 0) > 0 || execution.queuedRewrite.size > 0),
        );
        while (slots > 0
          && !rewriteHasPendingWork
          && manualRewriteTasks.length === 0
          && retryRewriteTasks.length === 0
          && rewriteTasks.length === 0) {
          let scheduled = false;
          for (const queue of nonRewriteQueues) {
            const chapter = queue.chapters.shift();
            if (!chapter) continue;
            const chapterId = stringValue(chapter.id);
            queue.start(chapter);
            if (!execution.activeTasks.has(keyFor(queue.stage, chapterId))) continue;
            slots -= 1;
            scheduled = true;
            break;
          }
          if (!scheduled) break;
        }
        if (rewriteExecution) {
          const hasActiveSummary = [...execution.activeTasks.keys()].some((key) => !key.startsWith("4:"));
          const hasActiveRewrite = [...execution.activeTasks.keys()].some((key) => key.startsWith("4:"));
          const hasPendingSummary = summaryTasks.length > 0 || identificationTasks.length > 0 || repairTasks.length > 0;
          if (!hasActiveSummary && !hasPendingSummary && !hasActiveRewrite
            && !rewriteExecution.pendingChapters?.size && !rewriteTasks.length) rewriteExecution.acceptingWork = false;
          notifyRewriteWork();
        }
        emitActiveTaskProgress(chapters);

        const terminal = chapters.every((chapter) => {
          const chapterId = stringValue(chapter.id);
          if (!chapterId || skipped.has(chapterId) || execution.failed.has(chapterId)) return true;
          if (execution.manualRewriteOrder.includes(chapterId)) return false;
          const summary = record(chapter.summary);
          const summaryStatus = summaryStageStatus(summary, "summary");
          const identificationStatus = summaryStageStatus(summary, "identification");
          if (summaryStatus !== "completed" || identificationStatus !== "completed") return false;
          // A quality retry can target a chapter whose previous short result is
          // still a usable fallback. Keep that chapter non-terminal until the
          // retry has entered and settled in the rewrite worker.
          if (execution.retrying.has(keyFor(4, chapterId))) return false;
          if (chapterHasResumableRewrite(chapter)) return true;
          return stringValue(rewriteChapterOutcomes.get(projectId)?.get(chapterId)?.status) === "completed"
            || stringValue(rewriteChapterOutcomes.get(projectId)?.get(chapterId)?.status) === "skipped";
        });
        const hasPendingManualRewrite = execution.manualRewriteOrder.length > 0;
        const hasPendingRewriteWorker = Boolean(
          rewriteExecution
          && ((rewriteExecution.pendingChapters?.size ?? 0) > 0
            || rewriteExecution.activeChapterIds.size > 0
            || execution.queuedRewrite.size > 0
            || execution.retrying.size > 0),
        );
        if (terminal
          && !hasPendingManualRewrite
          && !hasPendingRewriteWorker
          && execution.activeTasks.size === 0
          && execution.queuedRewrite.size === 0) {
          await persistDefaultSceneReview(projectId, runId).catch(() => undefined);
          const failedCount = execution.failed.size;
          execution.terminal = true;
          automaticFailureCounts.set(projectId, failedCount);
          for (const stage of [2, 3, 4] as const) {
            executionEmit("pipeline-stage-complete", {
              projectId, stage, stageName: nameFor(stage), operation: operationFor(stage),
              processingMode: "automatic",
            });
          }
          projectStageOverrides.set(projectId, 5);
          await persistWorkbenchStage(projectId, 5).catch(() => undefined);
          clearAutomaticRewriteQueueOrder(projectId);
          projectStatusOverrides.set(projectId, failedCount ? "completed_with_issues" : "pending");
          executionEmit("pipeline-project-status", {
            projectId,
            status: failedCount ? "completed_with_issues" : "pending",
            currentStage: 5,
            processingMode: "automatic",
            failedChapterCount: failedCount,
          });
          return 5;
        }
        if (execution.activeTasks.size) {
          await waitForActiveTask();
        } else {
          const nextRetryAt = Math.min(...execution.retryReadyAt.values(), Date.now() + 500);
          await new Promise((resolve) => setTimeout(resolve, Math.max(100, Math.min(1000, nextRetryAt - Date.now()))));
        }
      }
      throw new Error("自动模式任务等待超时");
    } finally {
      if (summaryExecutions.get(projectId) === summaryExecution) summaryExecutions.delete(projectId);
      if (automaticExecutions.get(projectId) === execution) automaticExecutions.delete(projectId);
    }
  };

  const rewriteExecutionOptionsForProject = async (
    projectId: string,
  ): Promise<Pick<RewriteExecution, "autoRetryCount" | "maxConcurrency" | "retryDelayMs" | "rewriteAllocationMode">> => {
    // Independent Web reads overlap; absorb the optional settings error here
    // so it cannot become an unhandled rejection while the workspace loads.
    const webSettings = compactWebImport ? options.requestJson<{ settings?: Record<string, unknown> }>(`/api/projects/${encodeURIComponent(projectId)}/settings`).catch(() => undefined) : undefined;
    const workspace = await options.requestJson<Record<string, unknown>>(executionWorkspacePath(projectId));
    const snapshot = record(workspace.snapshot);
    const config = parseJson(snapshot.configJson ?? snapshot.config_json);
    let configuredRetryCount = Math.max(0, Math.min(10, numberValue(
      snapshot.autoRetryCount ?? snapshot.auto_retry_count,
      numberValue(config.autoRetryCount ?? config.auto_retry_count, 3),
    )));
    // The workspace snapshot is refreshed from settings by the server, but
    // read the strategy row as the authoritative scheduling source as well.
    // This matters after a pause/restart where the immutable run snapshot is
    // intentionally still carrying the old model/template inputs.
    let settingsConcurrency = Number.NaN;
    let rewriteAllocationMode = normalizeRewriteAllocationMode(config.rewriteAllocationMode);
    try {
      const settingsResponse = webSettings ? await webSettings : await options.requestJson<{ settings?: Record<string, unknown> }>(`/api/projects/${encodeURIComponent(projectId)}/settings`);
      const settings = record(settingsResponse?.settings);
      const strategy = parseJson(settings.strategyJson ?? settings.strategy_json);
      rewriteAllocationMode = normalizeRewriteAllocationMode(
        strategy.rewriteAllocationMode ?? strategy.rewrite_allocation_mode ?? config.rewriteAllocationMode,
      );
      configuredRetryCount = Math.max(0, Math.min(10, numberValue(
        strategy.autoRetryCount ?? strategy.auto_retry_count,
        configuredRetryCount,
      )));
      settingsConcurrency = numberValue(strategy.concurrency ?? strategy.maxConcurrency, Number.NaN);
    } catch {
      // Older/manual hosts may not expose settings; use the workspace fallback.
    }
    return {
      autoRetryCount: configuredRetryCount,
      maxConcurrency: Math.max(1, Math.min(64, Number.isFinite(settingsConcurrency) ? settingsConcurrency : numberValue(snapshot.concurrency, 3))),
      retryDelayMs: retryDelayMsFromConfig(parseJson(config.rewriteModelConfig ?? config.modelConfig)),
      rewriteAllocationMode,
    };
  };

  const runRewrite = async (projectId: string, execution: RewriteExecution): Promise<boolean> => {
    const executionEmit = (event: string, payload: unknown, force = false): void => {
      emit(event, payload, force, execution.epoch);
    };
    const signal = execution.controller.signal;
    const request = <T>(url: string, init?: RequestInit): Promise<T> => options.requestJson<T>(url, { ...init, signal });
    const cancelled = (): boolean => execution.cancelRequested || signal.aborted;
    const isAbort = (error: unknown): boolean => cancelled() || (error instanceof DOMException && error.name === "AbortError") || record(error).name === "AbortError";
    const ensureActive = (): void => { if (cancelled()) throw new DOMException("改写已停止", "AbortError"); };
    // A cancelled rewrite may still unwind after a new automatic execution has
    // taken ownership of this project.  Never let a late callback resolve the
    // project-global map to that newer execution: doing so would mark the new
    // run's chapters published/failed or remove its queue reservations even
    // though the callback belongs to this older epoch.
    const currentAutomaticExecution = (): AutomaticExecution | undefined => {
      if (!execution.automatic) return undefined;
      const current = automaticExecutions.get(projectId);
      return current?.epoch === execution.epoch ? current : undefined;
    };
    const waitForManualRewriteDispatch = async (chapterId: string): Promise<() => void> => {
      if (!execution.automatic) return () => undefined;
      const automaticExecution = currentAutomaticExecution();
      if (!automaticExecution?.manualRewriteOrder.includes(chapterId)) return () => undefined;
      while (true) {
        ensureActive();
        if (automaticExecution.manualRewriteDispatchStarted.has(chapterId)
          || !automaticExecution.manualRewriteOrder.includes(chapterId)) return () => undefined;
        const nextChapterId = automaticExecution.manualRewriteOrder.find((queuedId) => (
          !automaticExecution.manualRewriteDispatchStarted.has(queuedId)
        ));
        if (nextChapterId === chapterId) {
          return () => {
            if (!automaticExecution.manualRewriteOrder.includes(chapterId)) return;
            automaticExecution.manualRewriteDispatchStarted.add(chapterId);
            notifyManualRewriteDispatchWaiters(automaticExecution);
          };
        }
        await new Promise<void>((resolve) => {
          const signal = execution.controller.signal;
          const wake = (): void => {
            signal.removeEventListener("abort", abort);
            resolve();
          };
          const abort = (): void => {
            automaticExecution.manualRewriteDispatchWaiters.delete(wake);
            resolve();
          };
          automaticExecution.manualRewriteDispatchWaiters.add(wake);
          signal.addEventListener("abort", abort, { once: true });
        });
      }
    };
    const taskLogs = execution.taskLogs ?? new Map<string, ActiveTaskLog>();
    execution.taskLogs = taskLogs;
    let activeChapterAttempts: Map<string, RewriteChapterAttempt> | undefined;
    const durableCheckpointKey = (chapterId: string, kind: DurableRewriteCheckpoint["kind"], windowId: string): string => (
      `${chapterId}:${kind}:${windowId}`
    );
    const hydrateDurableRewriteCheckpoints = async (
      source: Record<string, unknown>,
      split: Record<string, unknown>,
    ): Promise<void> => {
      const sourceId = stringValue(source.id).trim();
      const sourceRevision = numberValue(source.revision);
      const splitRevision = numberValue(split.revision);
      if (!sourceId || !sourceRevision || !splitRevision) return;
      try {
        const selectedChapter = compactWebImport && !execution.automatic && execution.chapterIds?.size === 1 ? [...execution.chapterIds][0] : undefined;
        const payload = await request<{ checkpoints?: unknown[] }>(
          `/api/rewrite/checkpoints?projectId=${encodeURIComponent(projectId)}&sourceId=${encodeURIComponent(sourceId)}&sourceRevision=${sourceRevision}&splitRevision=${splitRevision}${selectedChapter ? `&chapterId=${encodeURIComponent(selectedChapter)}` : ""}`,
        );
        const checkpoints = new Map<string, DurableRewriteCheckpoint>();
        for (const raw of payload.checkpoints ?? []) {
          const item = record(raw);
          const chapterId = stringValue(item.chapterId ?? item.chapter_id).trim();
          const windowId = stringValue(item.windowId ?? item.window_id).trim();
          const kind = stringValue(item.kind).toLowerCase();
          if (!chapterId || !windowId || (kind !== "allocation" && kind !== "scene")) continue;
          checkpoints.set(durableCheckpointKey(chapterId, kind, windowId), {
            chapterId,
            windowId,
            kind,
            status: stringValue(item.status).toLowerCase(),
            retryCount: numberValue(item.retryCount ?? item.retry_count),
            structuralFingerprint: stringValue(item.structuralFingerprint ?? item.structural_fingerprint),
            ...(item.allocation !== undefined ? { allocation: item.allocation } : {}),
            ...(stringValue(item.replacement) ? { replacement: stringValue(item.replacement) } : {}),
            ...(stringValue(item.expectedOriginalHash ?? item.expected_original_hash)
              ? { expectedOriginalHash: stringValue(item.expectedOriginalHash ?? item.expected_original_hash) }
              : {}),
            ...(Object.keys(record(item.generationContext ?? item.generation_context)).length
              ? { generationContext: record(item.generationContext ?? item.generation_context) }
              : {}),
          });
        }
        durableRewriteCheckpoints.set(projectId, checkpoints);
      } catch {
        // Older servers do not expose rewrite checkpoints. LocalStorage and
        // the in-memory attempt remain valid fallbacks for that deployment.
      }
    };
    const persistDurableRewriteCheckpoint = async ({
      source,
      split,
      chapterId,
      windowId,
      kind,
      status,
      structuralFingerprint,
      retryCount = 0,
      allocation,
      replacement,
      expectedOriginalHash,
      generationContext,
      error,
    }: {
      source: Record<string, unknown>;
      split: Record<string, unknown>;
      chapterId: string;
      windowId: string;
      kind: DurableRewriteCheckpoint["kind"];
      status: string;
      structuralFingerprint: string;
      retryCount?: number;
      allocation?: unknown;
      replacement?: string;
      expectedOriginalHash?: string;
      generationContext?: Record<string, unknown>;
      error?: unknown;
    }): Promise<void> => {
      const sourceId = stringValue(source.id).trim();
      const sourceRevision = numberValue(source.revision);
      const splitRevision = numberValue(split.revision);
      if (!sourceId || !sourceRevision || !splitRevision || !chapterId || !windowId) return;
      const context = generationContext ?? {};
      const contextRecord = record(context);
      const checkpoint: Record<string, unknown> = {
        projectId,
        sourceId,
        sourceRevision,
        splitRevision,
        chapterId,
        windowId,
        kind,
        status,
        retryCount: Math.max(0, Math.floor(retryCount)),
        structuralFingerprint,
        generationContext: contextRecord,
        ...(allocation !== undefined ? { allocation } : {}),
        ...(replacement !== undefined ? { replacement } : {}),
        ...(expectedOriginalHash ? { expectedOriginalHash } : {}),
        ...(stringValue(contextRecord.modelId) ? { modelId: stringValue(contextRecord.modelId) } : {}),
        ...(Number.isFinite(numberValue(contextRecord.modelRevision, Number.NaN)) ? { modelRevision: numberValue(contextRecord.modelRevision) } : {}),
        ...(stringValue(contextRecord.templateId) ? { templateId: stringValue(contextRecord.templateId) } : {}),
        ...(Number.isFinite(numberValue(contextRecord.templateRevision, Number.NaN)) ? { templateRevision: numberValue(contextRecord.templateRevision) } : {}),
        ...(error !== undefined ? { error: { message: error instanceof Error ? error.message : String(error) } } : {}),
      };
      const prior = durableRewriteCheckpoints.get(projectId)?.get(durableCheckpointKey(chapterId, kind, windowId));
      if (prior && ["succeeded", "completed", "published", "valid", "reused"].includes(prior.status)) {
        const changed = kind === "allocation"
          ? stableJson(record(prior.allocation).budget ?? prior.allocation) !== stableJson(record(allocation).budget ?? allocation)
          : numberValue(prior.generationContext?.targetDelta, -1) !== numberValue(contextRecord.targetDelta, -1);
        if (changed) {
          const query = new URLSearchParams({ projectId, sourceId, sourceRevision: String(sourceRevision), splitRevision: String(splitRevision), chapterId, windowId, kind });
          await request(`/api/rewrite/checkpoints?${query.toString()}`, { method: "DELETE" });
          durableRewriteCheckpoints.get(projectId)?.delete(durableCheckpointKey(chapterId, kind, windowId));
        }
      }
      try {
        const response = await request<{ checkpoint?: unknown }>("/api/rewrite/checkpoints", {
          method: "POST",
          body: JSON.stringify(checkpoint),
        });
        const saved = record(response.checkpoint);
        const stored = durableRewriteCheckpoints.get(projectId) ?? new Map<string, DurableRewriteCheckpoint>();
        durableRewriteCheckpoints.set(projectId, stored);
        stored.set(durableCheckpointKey(chapterId, kind, windowId), {
          chapterId,
          windowId,
          kind,
          status,
          retryCount,
          structuralFingerprint,
          ...(allocation !== undefined ? { allocation } : {}),
          ...(replacement !== undefined ? { replacement } : {}),
          ...(expectedOriginalHash ? { expectedOriginalHash } : {}),
          ...(Object.keys(contextRecord).length ? { generationContext: contextRecord } : {}),
          ...(Object.keys(saved).length ? { status: stringValue(saved.status, status) } : {}),
        });
      } catch {
        // Checkpoint persistence is additive and must not turn a successful
        // provider response into a failed rewrite on older hosts.
      }
    };
    const mergeDurableAttempt = (
      chapterId: string,
      binding: string,
      attempt: RewriteChapterAttempt,
      windows: Record<string, unknown>[],
    ): void => {
      const checkpoints = durableRewriteCheckpoints.get(projectId);
      if (!checkpoints) return;
      const windowsById = new Map(windows.map((window) => [stringValue(window.windowId), window]));
      const currentBinding = record(parseJson(binding));
      const oldAllocation = checkpoints.get(durableCheckpointKey(chapterId, "allocation", "__allocation__"));
      const savedAllocation = record(oldAllocation?.allocation);
      const oldGroups = Array.isArray(oldAllocation?.allocation) ? oldAllocation.allocation : savedAllocation.groups;
      const oldBudgets = new Map<string, number>();
      for (const group of Array.isArray(oldGroups) ? oldGroups.map(record) : []) {
        for (const budget of Array.isArray(group.budgets) ? group.budgets.map(record) : []) {
          oldBudgets.set(stringValue(budget.windowId), numberValue(budget.targetDelta, -1));
        }
      }
      attempt.sceneBudgets ??= new Map();
      for (const checkpoint of checkpoints.values()) {
        if (checkpoint.chapterId !== chapterId || !["succeeded", "completed", "published", "valid", "reused"].includes(checkpoint.status)) continue;
        if (checkpoint.kind === "allocation") {
          try {
            const finalPlan = readFinalRewritePlan({ windows }, savedAllocation, numberValue(currentBinding.targetCharacters), numberValue(currentBinding.minSceneExpansionCharacters, 150), numberValue(currentBinding.maxSceneExpansionCharacters, 0), normalizeRewriteAllocationMode(currentBinding.rewriteAllocationMode));
            // Source/split scope is fixed by the query; source-bound windows and
            // the budget policy must still agree after a model/template switch.
            attempt.plan = finalPlan;
            attempt.windows = (Array.isArray(finalPlan.windows) ? finalPlan.windows : []).map(record);
            attempt.allocationGroups = parseRewriteAllocation(finalPlan, attempt.windows, savedAllocation);
          } catch { /* Legacy allocation is evidence for old scenes, never a current final plan. */ }
          continue;
        }
        const window = windowsById.get(checkpoint.windowId);
        const expected = stringValue(window?.expectedOriginalHash ?? window?.expected_original_hash);
        const oldTarget = numberValue(checkpoint.generationContext?.targetDelta, oldBudgets.get(checkpoint.windowId) ?? -1);
        if (window && expected && checkpoint.expectedOriginalHash === expected && checkpoint.replacement && Number.isInteger(oldTarget) && oldTarget >= 0) {
          attempt.replacements.set(checkpoint.windowId, checkpoint.replacement);
          attempt.sceneBudgets.set(checkpoint.windowId, oldTarget);
          attempt.sceneGenerationContexts.set(checkpoint.windowId, JSON.stringify(checkpoint.generationContext ?? {}));
        }
      }
    };

    const isPublishedRewriteFence = (chapterId: string): boolean => {
      if (!execution.automatic || !chapterId) return false;
      // Resume outcomes are browser-local hints. They can survive a provider
      // failure that happened before publication and must never suppress the
      // next attempt or its live task rows. The durable workspace fence is
      // rehydrated into publishedRewriteSeen for the current execution.
      return currentAutomaticExecution()?.publishedRewriteSeen.has(chapterId) === true;
    };
    const clearRewriteTaskLogs = (chapterId: string): void => {
      for (const [key, task] of taskLogs) if (task.chapterId === chapterId) taskLogs.delete(key);
    };
    const setRewriteTaskLog = (
      chapterId: string,
      chapterTitle: string,
      taskId: string,
      taskName: string,
      status: ActiveTaskLog["status"],
      detail = "",
      consumesProviderSlot = true,
      visibleInTaskLog = consumesProviderSlot,
    ): void => {
      if (isPublishedRewriteFence(chapterId)) {
        clearRewriteTaskLogs(chapterId);
        return;
      }
      const task = rewriteTaskLog(chapterId, chapterTitle, taskId, taskName, status, detail, consumesProviderSlot, visibleInTaskLog);
      taskLogs.set(`${chapterId}:${taskId}`, task);
      // Keep the footer useful on long books while retaining enough recent
      // scene outcomes to explain a failed chapter and its next retry.
      while (taskLogs.size > 200) {
        const oldest = taskLogs.keys().next().value as string | undefined;
        if (!oldest) break;
        taskLogs.delete(oldest);
      }
    };
    // A provider response can be fast enough that a queued row would jump
    // straight to a terminal row before the WebView paints the admitted
    // state. Keep the admitted state observable for one short frame. This
    // only adds latency to unusually fast local responses; normal model calls
    // already exceed this interval.
    // Two animation frames are enough for the legacy WebView store to receive
    // and paint the admitted row without materially delaying a real request.
    const minimumRunningTaskDisplayMs = 180;
    const keepRunningTaskVisible = async <T>(
      operation: () => Promise<T>,
      admittedAt: () => number,
    ): Promise<T> => {
      try {
        return await operation();
      } finally {
        const startedAt = admittedAt();
        const remaining = startedAt > 0
          ? minimumRunningTaskDisplayMs - (Date.now() - startedAt)
          : 0;
        if (remaining > 0) await new Promise((resolve) => setTimeout(resolve, remaining));
      }
    };
    // The initial per-chapter plan runs before the scene worker has created
    // its chapter-level active map. Emit its task map directly so the word
    // allocation transition is visible in the same event stream as scenes.
    let planProgressTimer: ReturnType<typeof setTimeout> | undefined;
    let planProgressLastEmittedAt = 0;
    const emitPlanTaskProgressNow = (): void => {
      // `automaticExecutions.get(projectId)?.activeSummaryTaskLogs` remains a
      // title cache only; collectAutomaticActiveTaskLogs reads live keys from
      // the same execution before composing this frame.
      const automaticExecution = currentAutomaticExecution();
      const activeTaskLogs = collectAutomaticActiveTaskLogs(
        automaticExecution,
        new Map(),
        taskLogs.values(),
      );
      executionEmit("pipeline-progress", {
        projectId,
        stage: 4,
        stageName: "AI改写",
        operation: "rewrite",
        status: "running",
        chapterId: activeTaskLogs[0]?.chapterId ?? "",
        chapterTitle: activeTaskLogs.map((task) => task.label).join("、"),
        activeChapterTitles: activeTaskLogs.map((task) => task.chapterTitle),
        activeTaskLogs,
      });
    };
    const emitPlanTaskProgress = (): void => {
      // Deterministic plans do not consume a provider slot, so a long book can
      // finish many of them in one event-loop turn. Coalesce those internal
      // transitions; the legacy footer should render the current snapshot,
      // not append hundreds of historical "进行中" rows.
      const now = Date.now();
      const minimumIntervalMs = 120;
      const elapsed = now - planProgressLastEmittedAt;
      if (elapsed >= minimumIntervalMs) {
        if (planProgressTimer) {
          clearTimeout(planProgressTimer);
          planProgressTimer = undefined;
        }
        planProgressLastEmittedAt = now;
        emitPlanTaskProgressNow();
        return;
      }
      if (planProgressTimer) return;
      planProgressTimer = setTimeout(() => {
        planProgressTimer = undefined;
        if (cancelled()) return;
        planProgressLastEmittedAt = Date.now();
        emitPlanTaskProgressNow();
      }, Math.max(0, minimumIntervalMs - elapsed));
    };
    const rewriteModelRequest = <T>(
      operation: () => Promise<T>,
      onAdmitted?: () => void,
      onReleased?: () => void,
      priorityOverride?: 4 | 5 | 6,
      onDispatched?: () => void,
    ): Promise<T> => {
      if (!execution.modelRequest) {
        onAdmitted?.();
        const request = Promise.resolve()
          .then(operation)
          .finally(() => onReleased?.());
        onDispatched?.();
        return request;
      }
      const priority = priorityOverride ?? execution.rewritePriority;
      const request = priority === 6
        ? execution.modelRequest(6, operation, onAdmitted, onReleased)
        : priority === 5
          ? execution.modelRequest(5, operation, onAdmitted, onReleased)
          : execution.modelRequest(4, operation, onAdmitted, onReleased);
      onDispatched?.();
      return request;
    };
    // Automatic mode retries allocation and publication through the shared
    // chapter scheduler. Scene generation is different: each scene owns its
    // own retry budget, so a failure in one window cannot consume another
    // window's retries.
    let retryLimit = Math.max(0, Math.min(10, numberValue(execution.autoRetryCount, 3)));
    let allocationRetryDelayMs = 5_000;
    const isRetryableAutomaticError = (error: unknown): boolean => {
      const message = (error instanceof Error ? error.message : String(error)).toLowerCase();
      // Provider refusals and content filters are terminal for this chapter:
      // repeating the same prompt cannot produce a valid body and would hold
      // the automatic pool for the full provider timeout on every retry.
      return !["unauthorized", "authentication", "api key", "model was not found", "model not found", "policy", "refus", "content_filter", "content filter", "source snapshot", "source revision", "split revision"].some((marker) => message.includes(marker));
    };
    const retryAutomatic = async <T>(
      stage: "allocation" | "rewrite" | "publication",
      operation: () => Promise<T>,
      context: { chapterId?: string; windowId?: string } = {},
    ): Promise<T> => {
      const stageRetryLimit = execution.automatic && stage !== "rewrite" ? 0 : retryLimit;
      let lastError: unknown;
      for (let attempt = 0; attempt <= stageRetryLimit; attempt += 1) {
        ensureActive();
        try {
          return await operation();
        } catch (error) {
          const chapterAttempt = context.chapterId ? activeChapterAttempts?.get(context.chapterId) : undefined;
          if (!isAbort(error) && isRetryableAutomaticError(error) && chapterAttempt) {
            const retryKey = stage === "rewrite" && context.windowId
              ? `scene:${context.windowId}`
              : stage;
            // Count the failed call itself even when the current execution
            // has no in-process retry left. Automatic allocation/publication
            // may be requeued by the chapter scheduler, and a later Start
            // must be able to reset that independent durable counter.
            chapterAttempt.retryCounts.set(retryKey, attempt + 1);
            persistRewriteResumeState(projectId);
          }
          if (isAbort(error) || !isRetryableAutomaticError(error) || attempt >= stageRetryLimit) throw error;
          lastError = error;
          const delayMs = stage === "allocation" ? allocationRetryDelayMs : execution.retryDelayMs ?? 5_000;
          executionEmit("pipeline-retry", {
            projectId,
            stage: 4,
            retryStage: stage,
            attempt: attempt + 1,
            maxRetries: stageRetryLimit,
            delayMs,
            ...context,
            message: error instanceof Error ? error.message : String(error),
          });
          await new Promise((resolve) => setTimeout(resolve, delayMs));
        }
      }
      throw lastError ?? new Error(`${stage} failed`);
    };
    const chapterPayload = (chapter: Record<string, unknown>, protectedRanges: unknown[] = []) => {
      // Generation needs the same chapter-level context that the original
      // RENovel pipeline sent to its one-call-per-chapter request. Keep these
      // values read-only; coordinates and source text remain owned by the plan.
      const summary = chapter.summary ?? chapter.summaryJson ?? chapter.summary_json ?? null;
      const rewriteReason = chapter.rewriteReason ?? chapter.rewrite_reason ?? null;
      return {
        chapterId: stringValue(chapter.id),
        title: stringValue(chapter.title, stringValue(chapter.id)),
        text: stringValue(chapter.text),
        summary,
        rewriteReason,
        protectedRanges,
      };
    };
    const automaticRewriteIsPublished = (chapterId: string): boolean => {
      if (!chapterId) return false;
      // Only a publication observed during this execution (or rehydrated
      // from the durable workspace by markPublishedRewriteCompleted) is a
      // valid write fence.  LocalStorage outcomes are resumable hints and
      // may outlive a failed publication, so they must not suppress the next
      // automatic rewrite attempt or its visible task rows.
      return currentAutomaticExecution()?.publishedRewriteSeen.has(chapterId) === true;
    };
    const publishCancellation = (): void => {
      resetRunningRewriteChapters(projectId);
      projectStatusOverrides.set(projectId, "pending");
      projectStageOverrides.set(projectId, 4);
      executionEmit("pipeline-project-status", { projectId, status: "pending", currentStage: 4 });
      if (!execution.cancelledEventSent) {
        execution.cancelledEventSent = true;
        executionEmit("pipeline-cancelled", { projectId, stage: 4 });
      }
    };

    try {
      ensureActive();
      const workspace = compactWebImport
        ? (await Promise.all([request<Record<string, unknown>>(executionWorkspacePath(projectId)), loadModelCatalog()]))[0]
        : (await loadModelCatalog(), await request<Record<string, unknown>>(executionWorkspacePath(projectId)));
      const snapshot = record(workspace.snapshot);
      const snapshotConfig = parseJson(snapshot.configJson ?? snapshot.config_json);
      retryLimit = Math.max(0, Math.min(10, numberValue(execution.autoRetryCount ?? snapshotConfig.autoRetryCount, 3)));
      allocationRetryDelayMs = execution.retryDelayMs
        ?? retryDelayMsFromConfig(parseJson(snapshotConfig.rewriteModelConfig ?? snapshotConfig.modelConfig));
      const rewriteRetryDelayMs = execution.retryDelayMs
        ?? retryDelayMsFromConfig(parseJson(snapshotConfig.rewriteModelConfig ?? snapshotConfig.modelConfig));
      execution.retryDelayMs = rewriteRetryDelayMs;
      const skippedChapterIds = compactWebImport && Array.isArray(workspace.summarySkipChapterIds)
        ? new Set(workspace.summarySkipChapterIds.map(id => stringValue(id)).filter(Boolean))
        : await readSummarySkipChapterIds(options.requestJson, projectId);
      const source = record(workspace.source);
      const split = record(workspace.split);
      await hydrateDurableRewriteCheckpoints(source, split);
      const runs = compactWebImport && stringValue(record(workspace.summaryRun).id)
        ? { runs: [workspace.summaryRun] }
        : await request<{ runs?: unknown[] }>(`/api/projects/${encodeURIComponent(projectId)}/summary-runs`);
      const run = record((runs.runs ?? []).at(-1));
      if (!stringValue(run.id)) throw new Error("请先完成内容总结");
      const candidates = await request<{ candidates?: unknown[] }>(`/api/summary-runs/${encodeURIComponent(stringValue(run.id))}/scene-candidates`);
      // The scene review contract is deliberately strict: every candidate must
      // carry an explicit decision and every approved category must be present
      // in the project template.  The workbench UI starts the automatic
      // rewrite lane without a separate review screen, so build a conservative
      // review request here.
      let categories: Record<string, unknown>[] = [];
      try {
        const document = await fetchProjectTemplateDocument(projectId, snapshot, { signal }, "summary");
        const identification = record(document.identification);
        categories = categoryEntries(identification.categories)
          .map((item) => {
            const categoryId = categoryEntryId(item);
            const categoryName = categoryEntryName(item, categoryId || "场景识别");
            const rule = stringValue(item.rule ?? item.conditions, "按原文证据范围进行安全改写").trim();
            return { id: categoryId, name: categoryName, rule: rule || "按原文证据范围进行安全改写", enabled: item.enabled !== false };
          })
          .filter((category) => categoryEntryId(category));
      } catch {
        categories = [];
      }
      ensureActive();
      const categoryIds = new Set(categories.map((category) => stringValue(category.id)));
      const categoryEnabled = new Map(categories.map((category) => [stringValue(category.id), category.enabled !== false]));
      const chapters = uniqueChaptersById(
        (Array.isArray(workspace.chapters) ? workspace.chapters : []).map(record)
          .filter((chapter) => !skippedChapterIds.has(stringValue(chapter.id)) && chapter.rewriteKeptOriginal !== true)
          .filter((chapter) => !execution.chapterIds || execution.chapterIds.has(stringValue(chapter.id)))
          .sort(compareChapterOrder),
      );
      const selectedChapterIds = new Set(chapters.map((chapter) => stringValue(chapter.id)));
      const chapterTitles = new Map(chapters.map((chapter) => [stringValue(chapter.id), stringValue(chapter.title, stringValue(chapter.id))]));
      if (chapters.length === 0) {
        executionEmit("pipeline-stage-start", { projectId, stage: 4, stageName: "AI改写", operation: "rewrite" });
        // Automatic mode has one shared scheduler for summary,
        // identification, and rewrite. A rewrite batch can finish while the
        // other lanes still own slots, so publishing a stage-complete frame
        // here would make the legacy progress store clear every active task
        // row prematurely. The scheduler emits the terminal stage-complete
        // frame once all lanes have settled; keep the per-batch event for the
        // semi-automatic stage flow.
        if (!execution.automatic) {
          executionEmit("pipeline-stage-complete", { projectId, stage: 4, completedChapterCount: 0, totalChapterCount: 0, skippedChapterCount: skippedChapterIds.size });
        }
        rewriteBatchTerminal.set(projectId, true);
        return true;
      }
      let unresolvedScenes = 0;
      const unresolvedDetails: Record<string, unknown>[] = [];
      const decisions = (candidates.candidates ?? [])
        .filter((candidate) => selectedChapterIds.has(stringValue(record(candidate).chapterId ?? record(candidate).chapter_id)))
        .map((candidate) => {
        const item = record(candidate);
        const candidateSource = record(item.source);
        const categoryId = stringValue(candidateSource.categoryId ?? candidateSource.category_id).trim() || "default";
        if (categoryId && !categoryIds.has(categoryId)) {
          categories.push({ id: categoryId, name: categoryId, rule: "按原文证据范围进行安全改写", enabled: true });
          categoryIds.add(categoryId);
          categoryEnabled.set(categoryId, true);
        }
        const reviewRequired = Boolean(item.reviewRequired ?? item.review_required);
        if (reviewRequired && categoryEnabled.get(categoryId) !== false) {
          unresolvedScenes += 1;
          const highlight = record(item.highlight);
          unresolvedDetails.push({
            candidateId: stringValue(item.id),
            chapterId: stringValue(item.chapterId ?? item.chapter_id),
            chapterTitle: chapterTitles.get(stringValue(item.chapterId ?? item.chapter_id)) ?? stringValue(item.chapterId ?? item.chapter_id),
            categoryId,
            startParagraphId: stringValue(candidateSource.startParagraphId ?? candidateSource.start_paragraph_id),
            endParagraphId: stringValue(candidateSource.endParagraphId ?? candidateSource.end_paragraph_id),
            startQuote: stringValue(candidateSource.startQuote ?? candidateSource.start_quote),
            endQuote: stringValue(candidateSource.endQuote ?? candidateSource.end_quote),
            highlight: Object.keys(highlight).length ? highlight : null,
          });
        }
        return {
          candidateId: stringValue(item.id),
          action: reviewRequired || categoryEnabled.get(categoryId) === false ? "reject" : "approve",
          ...(categoryId ? { categoryId } : {}),
        };
      });
      if (unresolvedScenes > 0) {
        const affectedChapters = [...new Set(unresolvedDetails.map((detail) => stringValue(detail.chapterId)).filter(Boolean))];
        const chapterText = unresolvedDetails
          .map((detail) => `${stringValue(detail.chapterTitle)}（${stringValue(detail.categoryId, "场景识别")}：${stringValue(detail.startQuote) || "未提供可定位引用"}）`)
          .join("；");
        const message = `场景定位校验失败：${unresolvedScenes} 个场景无法绑定到原文，涉及章节：${chapterText || affectedChapters.join("、") || "未知章节"}。请重新生成总结并重试改写。`;
        rewriteRecoveryStages.set(projectId, 3);
        projectStageOverrides.set(projectId, 3);
        projectStatusOverrides.set(projectId, "pending");
        executionEmit("pipeline-project-status", { projectId, status: "pending", currentStage: 3 });
        const locationError = {
          projectId,
          stage: 3,
          code: "SCENE_LOCATION_REPAIR_REQUIRED",
          message,
          retryable: true,
          chapterIds: affectedChapters,
          sceneDetails: unresolvedDetails,
          timestamp: new Date().toISOString(),
        };
        projectErrorOverrides.set(projectId, locationError);
        executionEmit("pipeline-error", locationError);
        return false;
      }
      if (decisions.length || chapters.length) {
        await request(`/api/summary-runs/${encodeURIComponent(stringValue(run.id))}/approved-scenes`, {
          method: "POST",
          body: JSON.stringify({ sourceRevision: numberValue(source.revision), splitRevision: numberValue(split.revision), chapterIds: chapters.map((chapter) => stringValue(chapter.id)), categories, decisions }),
        });
      }
      ensureActive();
      executionEmit("pipeline-stage-start", { projectId, stage: 4 });
      const approved = await request<{ set?: unknown }>(`/api/summary-runs/${encodeURIComponent(stringValue(run.id))}/approved-scenes`);
      const approvedSet = record(approved.set);
      const targetCharacters = Math.max(300, Math.min(20_000, numberValue(snapshot.targetCharacters ?? snapshot.target_characters, 1000)));
      const allocationConfig = parseJson(snapshot.configJson ?? snapshot.config_json);
      const minSceneExpansionCharacters = numberValue(allocationConfig.minSceneExpansionCharacters, 150);
      const maxSceneExpansionCharacters = numberValue(allocationConfig.maxSceneExpansionCharacters, 0);
      const rewriteAllocationMode = normalizeRewriteAllocationMode(
        execution.rewriteAllocationMode ?? allocationConfig.rewriteAllocationMode,
      );
      // The deterministic planner returns the same id for the same source and
      // scenes. Add a run nonce before publication so a cancelled run's
      // server-side fence cannot poison the next retry of the same chapter.
      const rewriteRunNonce = id();
      const approvedScenes = (Array.isArray(approvedSet.scenes) ? approvedSet.scenes : []).map(record);
      const jobs: Array<{ chapterId: string; title: string; chapter: Record<string, unknown>; plan: Record<string, unknown>; windows: Record<string, unknown>[]; binding: string; generationContext: string }> = [];
      hydrateRewriteResumeState(projectId);
      const chapterAttempts = rewriteSceneResults.get(projectId) ?? new Map<string, RewriteChapterAttempt>();
      rewriteSceneResults.set(projectId, chapterAttempts);
      activeChapterAttempts = chapterAttempts;
      const pendingChapters = execution.pendingChapters ?? new Map<string, Record<string, unknown>>();
      execution.pendingChapters = pendingChapters;
      const concurrency = Math.max(1, Math.min(64, execution.maxConcurrency ?? numberValue(snapshot.concurrency, 3)));
      const modelRequest = execution.modelRequest ?? createPriorityModelRequest(concurrency);
      // Semi-automatic rewrite uses the same scene-level worker as automatic
      // mode. Install a local provider pool when no shared automatic pool was
      // supplied so multiple scenes in one chapter cannot exceed the project
      // concurrency setting.
      execution.modelRequest ??= modelRequest;
      // Planning is deliberately per chapter.  `targetCharacters` is the
      // chapter net-growth budget (for example 1,000), so a single global
      // plan would incorrectly divide that budget between all chapters.
      const prepareChapter = async (chapter: Record<string, unknown>): Promise<typeof jobs[number] | undefined> => {
        ensureActive();
        const chapterId = stringValue(chapter.id);
        if (chapterId && !stringValue(chapter.text).trim()) {
          // Automatic discovery uses progress-only rows. A dynamically queued
          // chapter therefore has no source body, unlike the batch's initial
          // workspace. Hydrate just that chapter before source-bound planning.
          const detail = await request<Record<string, unknown>>(
            `/api/projects/${encodeURIComponent(projectId)}/workspace?chapterId=${encodeURIComponent(chapterId)}`,
          );
          const hydrated = (Array.isArray(detail.chapters) ? detail.chapters : []).map(record)
            .find((item) => stringValue(item.id) === chapterId);
          if (!hydrated) throw new Error(`改写章节不存在：${chapterId}`);
          chapter = { ...chapter, ...hydrated };
          ensureActive();
        }
        if (chapter.rewriteKeptOriginal === true) return undefined;
        const rewriteIsResumable = chapterHasResumableRewrite(chapter);
        const forceRewrite = execution.forceChapterIds?.has(chapterId) === true;
        const publishedFence = execution.automatic && !forceRewrite && automaticRewriteIsPublished(chapterId);
        if (!chapterId || publishedFence || (rewriteIsResumable && !forceRewrite && (execution.automatic || !execution.chapterIds?.has(chapterId)))) return undefined;
        if (execution.chapterIds && !execution.chapterIds.has(chapterId)) return undefined;
        let chapterScenes = approvedScenes.filter((scene) => stringValue(scene.chapterId ?? scene.chapter_id) === chapterId);
        // Chapters discovered after the initial automatic snapshot can arrive
        // after the approved-scene GET. Their scheduler candidate is already
        // approved by the automatic lane; refresh that one chapter so the
        // dynamic worker can plan it without restarting other chapters.
        if (!chapterScenes.length) {
          // A candidate row is not an approved-scene DTO (it lacks fields
          // such as candidateId). Persist the chapter's conservative review
          // and reload the canonical approved set before passing it to Rust.
          if (execution.automatic) await persistDefaultSceneReview(projectId, stringValue(run.id), new Set([chapterId]), { signal });
          const refreshed = await request<{ set?: unknown }>(
            `/api/summary-runs/${encodeURIComponent(stringValue(run.id))}/approved-scenes`,
          );
          chapterScenes = (Array.isArray(record(refreshed.set).scenes) ? record(refreshed.set).scenes as unknown[] : []).map(record)
            .filter((scene) => stringValue(scene.chapterId ?? scene.chapter_id) === chapterId);
          approvedScenes.push(...chapterScenes);
          ensureActive();
        }
        if (!chapterScenes.length) return undefined;
        const chapterApprovedSet = { ...approvedSet, scenes: chapterScenes };
        const chapterTitle = stringValue(chapter.title, chapterId);
        const generationConfig = parseJson(snapshotConfig.rewriteModelConfig ?? snapshotConfig.modelConfig);
        const generationContext = JSON.stringify({
          modelId: stringValue(
            snapshot.rewriteModelId
              ?? snapshot.rewrite_model_id
              ?? snapshot.modelId
              ?? snapshot.model_id
              ?? generationConfig.rewriteModelId
              ?? generationConfig.modelId,
          ),
          modelRevision: numberValue(snapshot.rewriteModelRevision ?? snapshot.modelRevision ?? generationConfig.rewriteModelRevision, 0),
          templateId: stringValue(
            snapshot.rewriteTemplateId
              ?? snapshot.rewrite_template_id
              ?? snapshot.templateId
              ?? snapshot.template_id
              ?? generationConfig.rewriteTemplateId
              ?? generationConfig.templateId,
          ),
          templateRevision: numberValue(snapshot.rewriteTemplateRevision ?? snapshot.templateRevision ?? generationConfig.rewriteTemplateRevision ?? generationConfig.templateRevision, 0),
          config: generationConfig,
        });
        const binding = normalizeRewriteBinding(JSON.stringify({
          source,
          split,
          targetCharacters,
          minSceneExpansionCharacters,
          maxSceneExpansionCharacters,
          rewriteAllocationMode,
          budgetVersion: 3,
          chapter: chapterPayload(chapter),
          scenes: chapterScenes.map((scene) => ({
            id: stringValue(scene.id),
            chapterId: stringValue(scene.chapterId ?? scene.chapter_id),
            source: record(scene.source),
          })),
        }));
        const cachedAttempt = chapterAttempts.get(chapterId);
        if (cachedAttempt && rewriteBindingsMatch(cachedAttempt.binding, binding) && cachedAttempt.plan && rewriteBudgetMatches(cachedAttempt.plan, targetCharacters, minSceneExpansionCharacters, maxSceneExpansionCharacters, rewriteAllocationMode) && cachedAttempt.windows?.length) {
          cachedAttempt.binding = binding;
          cachedAttempt.generationContext = generationContext;
          cachedAttempt.sceneGenerationContexts ??= new Map();
          cachedAttempt.retryCounts ??= new Map();
          mergeDurableAttempt(chapterId, binding, cachedAttempt, cachedAttempt.windows);
          persistRewriteResumeState(projectId);
          setRewriteTaskLog(chapterId, chapterTitle, "allocation", "字数分配", "reused", "", false);
          emitPlanTaskProgress();
          return {
            chapterId,
            title: chapterTitle,
            chapter,
            plan: cachedAttempt.plan,
            windows: cachedAttempt.windows,
            binding,
            generationContext,
          };
        }
        setRewriteTaskLog(chapterId, chapterTitle, "allocation", "字数分配", "queued", "", false);
        let planEnvelope: { plan?: unknown };
        try {
          // /api/rewrite/plan is the source-bound Rust planner. It never
          // calls a provider, so it must not consume a model-pool slot. The
          // previous wrapper admitted it through rewriteModelRequest, which
          // made a local planning operation wait behind provider work and
          // exposed transport/pool races as a single-scene allocation error.
          setRewriteTaskLog(chapterId, chapterTitle, "allocation", "字数分配", "running", "", false);
          emitPlanTaskProgress();
          // This is a deterministic local request, not a provider call. Do
          // not hold every chapter for the running-row display interval: a
          // 960-chapter book would otherwise spend several minutes planning
          // before the first model request can start.
          planEnvelope = await request<{ plan?: unknown }>("/api/rewrite/plan", {
            method: "POST",
            body: JSON.stringify({
              sourceRevision: numberValue(source.revision),
              splitRevision: numberValue(split.revision),
              sourceHash: stringValue(source.hash),
              targetDelta: targetCharacters,
              approvedSceneSet: chapterApprovedSet,
              chapters: [chapterPayload(chapter)],
              rules: Array.isArray(approvedSet.categoryRules) ? approvedSet.categoryRules : [],
              fixedFacts: {},
              contextChars: 1200,
              maxInputTokens: 12000,
              // Output capacity is checked after the model allocation and scene limits.
              maxOutputTokens: 0,
            }),
          });
          ensureActive();
        } catch (error) {
          setRewriteTaskLog(chapterId, chapterTitle, "allocation", "字数分配", "error", "", false);
          emitPlanTaskProgress();
          throw error;
        }
        const plan = record(planEnvelope.plan);
        const windows = (Array.isArray(plan.windows) ? plan.windows : []).map(record);
        if (Boolean(plan.skipped) || windows.length === 0) return undefined;
        // Publication can become visible while a stale retry's local plan
        // request is still settling. Re-check the in-memory terminal fence
        // before admitting that stale snapshot to scene generation.
        if (execution.automatic && !forceRewrite && automaticRewriteIsPublished(chapterId)) {
          return undefined;
        }
        const previousAttempt = chapterAttempts.get(chapterId);
        const reusableAttempt = previousAttempt
          && (rewriteBindingsMatch(previousAttempt.binding, binding)
            || (() => {
              const previousWindows = previousAttempt.windows ?? [];
              if (!previousWindows.length || previousWindows.length !== windows.length) return false;
              const previousById = new Map(previousWindows.map((window) => [stringValue(window.windowId), window]));
              return windows.every((window) => {
                const previous = previousById.get(stringValue(window.windowId));
                const expected = stringValue(window.expectedOriginalHash ?? window.expected_original_hash);
                const previousExpected = stringValue(previous?.expectedOriginalHash ?? previous?.expected_original_hash);
                return Boolean(previous && expected && expected === previousExpected);
              });
            })())
          ? previousAttempt
          : undefined;
        chapterAttempts.set(chapterId, {
          binding,
          generationContext,
          plan,
          windows,
          replacements: reusableAttempt ? reusableAttempt.replacements : new Map(),
          sceneBudgets: reusableAttempt?.sceneBudgets ?? new Map((reusableAttempt?.windows ?? []).map((window) => [stringValue(window.windowId), numberValue(window.targetDelta, -1)])),
          sceneGenerationContexts: reusableAttempt
            ? (reusableAttempt.sceneGenerationContexts ?? new Map())
            : new Map(),
          retryCounts: reusableAttempt
            ? (reusableAttempt.retryCounts ?? new Map())
            : new Map(),
          ...(reusableAttempt?.allocationGroups && rewriteBindingsMatch(reusableAttempt.binding, binding) && rewriteBudgetMatches(record(reusableAttempt.plan), targetCharacters, minSceneExpansionCharacters, maxSceneExpansionCharacters, rewriteAllocationMode)
            ? { allocationGroups: reusableAttempt.allocationGroups, plan: reusableAttempt.plan, windows: reusableAttempt.windows }
            : {}),
        });
        const resumedAttempt = chapterAttempts.get(chapterId);
        if (resumedAttempt) mergeDurableAttempt(chapterId, binding, resumedAttempt, windows);
        persistRewriteResumeState(projectId);
        setRewriteTaskLog(chapterId, chapterTitle, "allocation", "字数分配", "completed", "", false);
        emitPlanTaskProgress();
        return { chapterId, title: stringValue(chapter.title, chapterId), chapter, plan: resumedAttempt?.plan ?? plan, windows: resumedAttempt?.windows ?? windows, binding, generationContext };
      };
      const dispatchedChapterIds = new Set<string>();
      const planChapter = async (chapter: Record<string, unknown>): Promise<typeof jobs[number] | undefined> => {
        const chapterId = stringValue(chapter.id);
        if (execution.activeChapterIds.has(chapterId)) return undefined;
        execution.activeChapterIds.add(chapterId);
        dispatchedChapterIds.add(chapterId);
        let planned;
        try { planned = await prepareChapter(chapter); return planned; }
        finally {
          if (!planned) {
            execution.activeChapterIds.delete(chapterId);
            execution.retryChapterIds.delete(chapterId);
          }
        }
      };
      // Plan chapters on demand. The previous eager loop made Start wait for
      // every chapter's deterministic plan before the first scene could use
      // the provider pool; on a 960-chapter book that looked like a deadlock
      // and also repeatedly serialized a large localStorage record.
      let chapterCursor = 0;
      let total = chapters.length;
      const countedChapterIds = new Set(chapters.map(chapter => stringValue(chapter.id)));
      // `nextJob` admits chapters in novel order.  Do not add a completion
      // gate between chapters: a short earlier chapter (for example, one
      // scene) must leave its other provider slots available to the next
      // chapters.  Each chapter still waits for its own deterministic plan
      // and allocation above, and the shared priority pool keeps queued scene
      // requests in admission order while filling all configured slots.
      let completedCount = 0;
      const active = new Map<string, string>();
      const failures = new Map<string, { title: string; error: string }>();
      let qualityWarnings = 0;
      // Model generations may run in parallel, but publication acquires a
      // project-wide storage lock.  Serialize only the short publication
      // section so the provider calls retain the configured concurrency while
      // avoiding avoidable 409 conflicts between chapters.
      let publishTail: Promise<void> = Promise.resolve();
      const publishSerial = async <T>(operation: () => Promise<T>): Promise<T> => {
        const previous = publishTail;
        let release!: () => void;
        publishTail = new Promise<void>((resolve) => { release = resolve; });
        await previous;
        try {
          return await operation();
        } finally {
          release();
        }
      };
      const emitProgress = (status = "running"): void => {
        const activeTitles = [...active.values()];
        const rewriteTaskChapterIds = new Set([...taskLogs.values()].map((task) => task.chapterId));
        const activeTaskLogs = collectAutomaticActiveTaskLogs(
          currentAutomaticExecution(),
          new Map(chapterTitles),
          taskLogs.values(),
          [...active.entries()]
            .filter(([chapterId]) => !rewriteTaskChapterIds.has(chapterId))
            .map(([chapterId, chapterTitle]) => activeTaskLog(4, chapterId, chapterTitle, "running")),
        );
        executionEmit("pipeline-progress", {
          projectId,
          stage: 4,
          stageName: "AI改写",
          operation: "rewrite",
          status,
          chapterId: active.keys().next().value ?? "",
          chapterTitle: activeTitles.length ? `正在改写：${activeTitles.join("、")}` : `已完成改写 ${completedCount}/${total} 章`,
          activeChapterTitles: activeTitles,
          activeTaskLogs,
          completedChapterCount: completedCount,
          totalChapterCount: total,
        });
      };
      const planNextChapter = async (): Promise<typeof jobs[number] | undefined> => {
        while (chapterCursor < chapters.length) {
          const chapter = chapters[chapterCursor++];
          if (dispatchedChapterIds.has(stringValue(chapter.id))) continue;
          const planned = await planChapter(chapter);
          if (planned) return planned;
        }
        return undefined;
      };
      const nextJob = async (): Promise<typeof jobs[number] | undefined> => {
        while (true) {
          ensureActive();
          // Explicit chapter regeneration is inserted ahead of the normal
          // batch backlog. Already-running scene calls are allowed to settle,
          // but the next released rewrite worker must take this request first.
          const queueRank = new Map<string, number>(
            (currentAutomaticExecution()?.rewriteQueueOrder ?? []).map((chapterId, index): [string, number] => [chapterId, index]),
          );
          const manualRank = new Map<string, number>(
            (currentAutomaticExecution()?.manualRewriteOrder ?? []).map((chapterId, index): [string, number] => [chapterId, index]),
          );
          const pendingEntries = [...pendingChapters.entries()].sort((left, right) => {
            const leftManualRank = manualRank.get(left[0]);
            const rightManualRank = manualRank.get(right[0]);
            if (leftManualRank !== undefined && rightManualRank !== undefined && leftManualRank !== rightManualRank) return leftManualRank - rightManualRank;
            if (leftManualRank !== undefined && rightManualRank === undefined) return -1;
            if (leftManualRank === undefined && rightManualRank !== undefined) return 1;
            const leftRank = queueRank.get(left[0]);
            const rightRank = queueRank.get(right[0]);
            if (leftRank !== undefined && rightRank !== undefined && leftRank !== rightRank) return leftRank - rightRank;
            if (leftRank !== undefined && rightRank === undefined) return -1;
            if (leftRank === undefined && rightRank !== undefined) return 1;
            return 0;
          });
          const prioritized = pendingEntries.find(([chapterId]) => execution.pendingPriorities?.has(chapterId));
          const pending = prioritized as [string, Record<string, unknown>] | undefined;
          if (!pending) {
            const initialJob = await planNextChapter();
            if (initialJob) return initialJob;
            const nextPending = pendingEntries[0] as [string, Record<string, unknown>] | undefined;
            if (!nextPending) {
              // The chapter list passed to this batch is a bounded snapshot.
              // Waiting after that snapshot is exhausted leaves the batch
              // promise in the automatic execution's active-task set forever
              // when another lane finishes at the same time. Dynamic work is
              // explicitly inserted into `pendingChapters` and is consumed
              // above, so an empty queue means this worker can settle.
              return undefined;
            }
            pendingChapters.delete(nextPending[0]);
            execution.pendingPriorities?.delete(nextPending[0]);
            const nextPendingJob = await planChapter(nextPending[1]);
            if (!nextPendingJob) {
              currentAutomaticExecution()?.queuedRewrite.delete(`4:${nextPending[0]}`);
              continue;
            }
            if (!countedChapterIds.has(nextPendingJob.chapterId)) { countedChapterIds.add(nextPendingJob.chapterId); total += 1; }
            return nextPendingJob;
          }
          pendingChapters.delete(pending[0]);
          execution.pendingPriorities?.delete(pending[0]);
          const planned = await planChapter(pending[1]);
          if (!planned) {
            currentAutomaticExecution()?.queuedRewrite.delete(`4:${pending[0]}`);
            continue;
          }
          if (!countedChapterIds.has(planned.chapterId)) { countedChapterIds.add(planned.chapterId); total += 1; }
          return planned;
        }
      };
      execution.publishProgress = () => emitProgress("running");
      const runJob = async (job: typeof jobs[number]): Promise<void> => {
          ensureActive();
          let childPlanId = `${stringValue(job.plan.planId)}:${rewriteRunNonce}:${job.chapterId}`;
          let childPlan: Record<string, unknown> = {
            ...job.plan,
            planId: childPlanId,
          };
          let chapterTarget = numberValue(childPlan.targetDelta);
          const windowCount = job.windows.length;
          let chapterAdmissionReleased = false;
          const releaseChapterAdmission = (): void => {
            if (chapterAdmissionReleased) return;
            chapterAdmissionReleased = true;
            // `active` is the chapter-level fallback used only when no
            // provider-backed scene row exists.  Once all scene leases settle,
            // publication may continue, but it must not recreate a running
            // provider row if the transient scene log is compacted later.
            active.delete(job.chapterId);
            execution.onChapterSettled?.(job.chapterId);
            execution.onWorkAvailable?.();
          };
          execution.planIds.add(childPlanId);
          active.set(job.chapterId, job.title);
          clearRewriteTaskLogs(job.chapterId);
          setRewriteTaskLog(job.chapterId, job.title, "allocation", "字数分配", "completed");
          execution.onChapterStarted?.(job.chapterId);
          const projectOutcomes = rewriteChapterOutcomes.get(projectId) ?? new Map<string, Record<string, unknown>>();
          rewriteChapterOutcomes.set(projectId, projectOutcomes);
          projectOutcomes.set(job.chapterId, { status: "running", chapterTitle: job.title, targetCharacters: chapterTarget, windowCount });
          persistRewriteResumeState(projectId);
          executionEmit("pipeline-chapter-status", { projectId, chapterId: job.chapterId, stage: 4, status: "running", chapterTitle: job.title, targetCharacters: chapterTarget, windowCount, rewriteMode: "window_patch" });
          emitProgress();
          try {
            // The binding is source/plan structure. Model and template
            // changes are recorded as generation context and must preserve
            // already validated scene products.
            const binding = job.binding;
            let attempt = chapterAttempts.get(job.chapterId);
            if (!attempt || !rewriteBindingsMatch(attempt.binding, binding)) {
              attempt = {
                binding,
                generationContext: job.generationContext,
                replacements: new Map(),
                sceneGenerationContexts: new Map(),
                retryCounts: new Map(),
              };
              chapterAttempts.set(job.chapterId, attempt);
            } else {
              attempt.binding = binding;
              attempt.generationContext = job.generationContext;
              attempt.sceneGenerationContexts ??= new Map();
              attempt.retryCounts ??= new Map();
            }
            // Multi-window chapters get one short planning call first.  It may
            // merge only overlapping/directly adjacent continuous windows and
            // must allocate the full chapter budget.  The deterministic child
            // plan remains the publication contract; provider output never
            // receives authority over coordinates or source text.
            let allocationGroups = attempt.allocationGroups ?? defaultRewriteAllocation(childPlan, job.windows);
            if (!attempt.allocationGroups || !rewriteBudgetMatches(childPlan, targetCharacters, minSceneExpansionCharacters, maxSceneExpansionCharacters, rewriteAllocationMode)) {
              const allocationPlanId = `${childPlanId}:allocation`;
              execution.planIds.add(allocationPlanId);
              const allocationNeedsModel = rewriteAllocationMode === "model" && job.windows.length > 1;
              setRewriteTaskLog(job.chapterId, job.title, "allocation", "字数分配", "queued", "", allocationNeedsModel, true);
              emitProgress();
              let allocationAdmittedAt = 0;
              const allocateRequest: typeof rewriteModelRequest = allocationNeedsModel ? rewriteModelRequest : async (operation, onAdmitted, onReleased) => {
                onAdmitted?.();
                try { return await operation(); } finally { onReleased?.(); }
              };
              try {
                try {
                  allocationGroups = await retryAutomatic("allocation", async () => {
                    const allocation = await allocateRequest(
                      () => keepRunningTaskVisible(
                        () => request<Record<string, unknown>>("/api/rewrite/allocate", {
                          method: "POST",
                          body: JSON.stringify({
                            projectId,
                            sourceId: source.id,
                            sourceRevision: numberValue(source.revision),
                            splitRevision: numberValue(split.revision),
                            plan: childPlan,
                            chapters: [chapterPayload(job.chapter as Record<string, unknown>)],
                          }),
                        }),
                        () => allocationAdmittedAt,
                      ),
                      () => {
                        allocationAdmittedAt = Date.now();
                        setRewriteTaskLog(job.chapterId, job.title, "allocation", "字数分配", "running", "", allocationNeedsModel, true);
                        emitProgress();
                      },
                      () => {
                        // The provider response has settled, but parsing the
                        // allocation and constructing scene groups still runs
                        // after the shared lease is released. Hide this row
                        // before another provider waiter is admitted so the
                        // footer never counts both phases as running.
                        setRewriteTaskLog(job.chapterId, job.title, "allocation", "字数分配", "queued", "", false, true);
                        emitProgress();
                      },
                    );
                    childPlan = readFinalRewritePlan(childPlan, allocation, targetCharacters, minSceneExpansionCharacters, maxSceneExpansionCharacters, rewriteAllocationMode);
                    childPlanId = stringValue(childPlan.planId);
                    execution.planIds.add(childPlanId);
                    chapterTarget = numberValue(childPlan.totalTargetDelta);
                    job.windows = (Array.isArray(childPlan.windows) ? childPlan.windows : []).map(record);
                    return parseRewriteAllocation(childPlan, job.windows, allocation);
                  }, { chapterId: job.chapterId });
                  ensureActive();
                  setRewriteTaskLog(job.chapterId, job.title, "allocation", "字数分配", "completed");
                } catch (error) {
                  // Scene generation is valid only after the chapter's word
                  // allocation succeeds. Do not silently fall back to a
                  // default grouping: the whole chapter must enter the
                  // scheduler retry lane so no scene runs against an
                  // unconfirmed budget.
                  ensureActive();
                  setRewriteTaskLog(job.chapterId, job.title, "allocation", "字数分配", "error");
                  await persistDurableRewriteCheckpoint({
                    source,
                    split,
                    chapterId: job.chapterId,
                    windowId: "__allocation__",
                    kind: "allocation",
                    status: "failed",
                    retryCount: attempt.retryCounts.get("allocation") ?? 0,
                    structuralFingerprint: binding,
                    generationContext: record(parseJson(attempt.generationContext ?? "{}")),
                    error,
                  });
                  throw error;
                }
              } finally {
                execution.planIds.delete(allocationPlanId);
                emitProgress();
              }
            }
            attempt.allocationGroups = allocationGroups;
            attempt.plan = childPlan;
            attempt.windows = job.windows;
            attempt.sceneBudgets ??= new Map();
            const budgetSnapshot = record(childPlan.budget);
            const allocationModeLabel = budgetSnapshot.allocationMode === "model" ? "模型分配" : "按原文比例";
            const budgetLabel = `原计划 ${targetCharacters} 字／调整后 ${chapterTarget} 字 · ${allocationModeLabel}${budgetSnapshot.source === "deterministic_fallback" ? " · 本地回退分配" : ""}`;
            setRewriteTaskLog(job.chapterId, job.title, "allocation", `字数分配 · ${budgetLabel}`, "completed");
            projectOutcomes.set(job.chapterId, { status: "running", chapterTitle: job.title, targetCharacters: chapterTarget, windowCount, budget: budgetSnapshot });
            executionEmit("pipeline-chapter-status", { projectId, chapterId: job.chapterId, stage: 4, status: "running", targetCharacters: chapterTarget, budget: budgetSnapshot });
            persistRewriteResumeState(projectId);
            await persistDurableRewriteCheckpoint({
              source,
              split,
              chapterId: job.chapterId,
              windowId: "__allocation__",
              kind: "allocation",
              status: "succeeded",
              retryCount: attempt.retryCounts.get("allocation") ?? 0,
              structuralFingerprint: binding,
              allocation: { groups: allocationGroups, plan: childPlan, budget: budgetSnapshot },
              generationContext: record(parseJson(attempt.generationContext ?? "{}")),
            });
            const windowsById = new Map<string, Record<string, unknown>>(
              job.windows.map((window) => [stringValue(window.windowId), window as Record<string, unknown>]),
            );
            const sceneGroups: Array<{ groupIndex: number; window: Record<string, unknown> }> = allocationGroups.flatMap((group, groupIndex) => group.windowIds.map((windowId) => {
              const window = windowsById.get(windowId);
              if (!window) throw new Error(`场景字数规划引用了未知窗口：${windowId}`);
              const budget = group.budgets.find((item) => item.windowId === windowId);
              return { groupIndex, window: { ...window, targetDelta: budget?.targetDelta ?? numberValue(window.targetDelta, 0) } as Record<string, unknown> };
            }));
            // Keep successful scene responses across a failed batch. The
            // publish endpoint remains atomic, so a partial batch never
            // creates a visible chapter revision; later Start/Retry resumes
            // from the saved allocation and only regenerates failed scenes.
            const sceneResults = attempt.replacements;
            const generationTasks = sceneGroups.map(async ({ groupIndex, window }, sceneIndex) => {
              ensureActive();
              const windowId = stringValue(window.windowId);
              const sceneTaskId = `scene:${windowId}`;
              const finalTarget = numberValue(window.targetDelta);
              const rawBudget = (Array.isArray(budgetSnapshot.windows) ? budgetSnapshot.windows : []).map(record).find((item) => item.windowId === windowId);
              const sceneTaskName = `场景改写${sceneIndex + 1} · ${finalTarget}字${numberValue(rawBudget?.allocatedTargetDelta, finalTarget) < finalTarget ? "（保底）" : ""}`;
              if (attempt.sceneBudgets?.get(windowId) !== finalTarget) {
                sceneResults.delete(windowId);
                attempt.sceneGenerationContexts.delete(windowId);
              }
              const cached = sceneResults.get(windowId);
              if (cached) {
                setRewriteTaskLog(job.chapterId, job.title, sceneTaskId, sceneTaskName, "reused", windowId);
                executionEmit("pipeline-scene-status", {
                  projectId,
                  chapterId: job.chapterId,
                  windowId,
                  sceneIndex,
                  groupIndex,
                  status: "reused",
                });
                emitProgress();
                return cached;
              }
              if (finalTarget === 0) {
                const original = stringValue(window.originalText);
                sceneResults.set(windowId, original);
                attempt.sceneBudgets?.set(windowId, 0);
                setRewriteTaskLog(job.chapterId, job.title, sceneTaskId, sceneTaskName, "completed", "保留原文", false);
                return original;
              }
              const scenePlanId = `${childPlanId}:scene:${sceneIndex}`;
              const scenePlan: Record<string, unknown> = {
                ...childPlan,
                planId: scenePlanId,
                targetDelta: numberValue(window.targetDelta),
                totalTargetDelta: numberValue(window.targetDelta),
                windows: [window],
              };
              execution.planIds.add(scenePlanId);
              setRewriteTaskLog(job.chapterId, job.title, sceneTaskId, sceneTaskName, "queued", windowId);
              emitProgress();
              let sceneAdmittedAt = 0;
              try {
                const result = await retryAutomatic("rewrite", async () => {
                  const automaticExecution = currentAutomaticExecution();
                  const manualPriority = automaticExecution?.manualRewriteOrder.includes(job.chapterId) ? 6 : undefined;
                  const releaseManualDispatch = await waitForManualRewriteDispatch(job.chapterId);
                  const generated = await rewriteModelRequest(
                    () => keepRunningTaskVisible(
                      () => request<Record<string, unknown>>("/api/rewrite/generate", {
                        method: "POST",
                        body: JSON.stringify({
                          projectId,
                          sourceId: source.id,
                          sourceRevision: numberValue(source.revision),
                          splitRevision: numberValue(split.revision),
                          plan: scenePlan,
                          chapters: [chapterPayload(job.chapter as Record<string, unknown>)],
                        }),
                      }),
                      () => sceneAdmittedAt,
                    ),
                    () => {
                      sceneAdmittedAt = Date.now();
                      setRewriteTaskLog(job.chapterId, job.title, sceneTaskId, sceneTaskName, "running", windowId);
                      executionEmit("pipeline-scene-status", {
                        projectId,
                        chapterId: job.chapterId,
                        windowId,
                        sceneIndex,
                        groupIndex,
                        status: "running",
                      });
                      emitProgress();
                    },
                    () => {
                      // Generation's provider lease ends before response
                      // validation and durable scene publication. Remove this
                      // scene from the provider-running set at that boundary;
                      // the next queued scene may then become running without
                      // making the panel show four (or more) running rows.
                      setRewriteTaskLog(job.chapterId, job.title, sceneTaskId, sceneTaskName, "queued", windowId, false, true);
                      emitProgress();
                    },
                    manualPriority,
                    releaseManualDispatch,
                  );
                  const replacements = (Array.isArray(generated.replacements) ? generated.replacements : []).map(record);
                  const replacement = replacements[0];
                  if (replacements.length !== 1
                    || stringValue(replacement?.windowId) !== windowId
                    || !stringValue(replacement?.replacement).trim()) {
                    throw new Error(`模型响应校验失败：场景 ${windowId} 应返回一个非空片段，实际返回 ${replacements.length} 个`);
                  }
                  return stringValue(replacement.replacement);
                }, { chapterId: job.chapterId, windowId });
                ensureActive();
                sceneResults.set(windowId, result);
                attempt.sceneBudgets?.set(windowId, finalTarget);
                attempt.sceneGenerationContexts.set(windowId, attempt.generationContext ?? "");
                persistRewriteResumeState(projectId);
                await persistDurableRewriteCheckpoint({
                  source,
                  split,
                  chapterId: job.chapterId,
                  windowId,
                  kind: "scene",
                  status: "succeeded",
                  retryCount: attempt.retryCounts.get(`scene:${windowId}`) ?? 0,
                  structuralFingerprint: binding,
                  replacement: result,
                  expectedOriginalHash: stringValue(window.expectedOriginalHash ?? window.expected_original_hash),
                  generationContext: { ...record(parseJson(attempt.generationContext ?? "{}")), targetDelta: finalTarget, budgetVersion: 1 },
                });
                setRewriteTaskLog(job.chapterId, job.title, sceneTaskId, sceneTaskName, "completed", windowId);
                executionEmit("pipeline-scene-status", {
                  projectId,
                  chapterId: job.chapterId,
                  windowId,
                  sceneIndex,
                  groupIndex,
                  status: "completed",
                });
                emitProgress();
                return result;
              } catch (error) {
                if (execution.automatic) {
                  const automaticExecution = currentAutomaticExecution();
                  if (automaticExecution) {
                    const failedScenes = automaticExecution.terminalRewriteSceneFailures.get(job.chapterId) ?? new Set<string>();
                    failedScenes.add(windowId);
                    automaticExecution.terminalRewriteSceneFailures.set(job.chapterId, failedScenes);
                  }
                }
                await persistDurableRewriteCheckpoint({
                  source,
                  split,
                  chapterId: job.chapterId,
                  windowId,
                  kind: "scene",
                  status: "failed",
                  retryCount: attempt.retryCounts.get(`scene:${windowId}`) ?? 0,
                  structuralFingerprint: binding,
                  expectedOriginalHash: stringValue(window.expectedOriginalHash ?? window.expected_original_hash),
                  generationContext: { ...record(parseJson(attempt.generationContext ?? "{}")), targetDelta: finalTarget, budgetVersion: 1 },
                  error,
                });
                setRewriteTaskLog(job.chapterId, job.title, sceneTaskId, sceneTaskName, "error", windowId);
                executionEmit("pipeline-scene-status", {
                  projectId,
                  chapterId: job.chapterId,
                  windowId,
                  sceneIndex,
                  groupIndex,
                  status: "error",
                  message: error instanceof Error ? error.message : String(error),
                });
                emitProgress();
                throw error;
              } finally {
                execution.planIds.delete(scenePlanId);
              }
            });
            const settled = await Promise.allSettled(generationTasks);
            ensureActive();
            // The provider work has settled. Publication stays in `inFlight`
            // while this admission becomes available for another chapter.
            releaseChapterAdmission();
            const rejected = settled.filter((item): item is PromiseRejectedResult => item.status === "rejected");
            if (rejected.length > 0) {
              const detail = rejected.map((item) => item.reason instanceof Error ? item.reason.message : String(item.reason)).join("；");
              throw new Error(`场景改写失败 ${rejected.length}/${sceneGroups.length}：${detail}`);
            }
            const replacements = sceneGroups.map(({ window }) => {
              const windowId = stringValue(window.windowId);
              const result = sceneResults.get(windowId);
              if (!result) throw new Error(`场景改写结果缺失：${stringValue(window.windowId)}`);
              return { windowId, replacement: result };
            });
            const expectedWindowIds = new Set(job.windows.map((window) => stringValue(window.windowId)));
            const returnedWindowIds = new Set(replacements.map((replacement) => stringValue(replacement.windowId)).filter(Boolean));
            const missingWindowCount = [...expectedWindowIds].filter((windowId) => !returnedWindowIds.has(windowId)).length;
            const emptyReplacementCount = replacements.filter((replacement) => !stringValue(replacement.replacement).trim()).length;
            const duplicateWindowCount = replacements.length - returnedWindowIds.size;
            if (replacements.length !== expectedWindowIds.size || missingWindowCount > 0 || emptyReplacementCount > 0 || duplicateWindowCount > 0) {
              throw new Error(`模型响应校验失败：应返回${expectedWindowIds.size}个场景片段，实际${replacements.length}个，缺失${missingWindowCount}个，重复${duplicateWindowCount}个，空响应${emptyReplacementCount}个`);
            }
            const responseJson = JSON.stringify({ replacements });
            const published = await retryAutomatic("publication", () => publishSerial(() => request<{ result?: unknown }>("/api/rewrite/publish", {
              method: "POST",
              body: JSON.stringify({
                projectId,
                sourceId: source.id,
                sourceRevision: numberValue(source.revision),
                splitRevision: numberValue(split.revision),
                plan: childPlan,
                chapters: [chapterPayload(job.chapter as Record<string, unknown>)],
                responseJson,
                responseId: `${childPlanId}:response`,
                generation: 1,
                retryKind: "initial",
                qualityRepairRound: 0,
              }),
            })), { chapterId: job.chapterId });
            // Stop/start may advance the project epoch while the publication
            // request is in flight.  Abort the old worker before it mutates
            // resume state or the new execution's queue below.
            ensureActive();
            chapterAttempts.delete(job.chapterId);
            persistRewriteResumeState(projectId);
            const publication = record(published.result);
            const quality = (Array.isArray(publication.quality) ? publication.quality : [])
              .map(record)
              .find((item) => stringValue(item.chapterId ?? item.chapter_id) === job.chapterId);
            const evaluation = record(quality?.evaluation);
            const qualityStatus = stringValue(evaluation.status ?? quality?.status).toLowerCase();
            if (execution.automatic && qualityStatus && !["passed", "too_short", "too_long", "no_scene_skipped"].includes(qualityStatus)) {
              throw new Error(`改写质量校验未通过：${qualityStatus}`);
            }
            if (execution.automatic) {
              const automaticExecution = currentAutomaticExecution();
              const chapterKey = `4:${job.chapterId}`;
              automaticExecution?.publishedRewriteSeen.add(job.chapterId);
              automaticExecution?.retryReadyAt.delete(chapterKey);
              automaticExecution?.retrying.delete(chapterKey);
              automaticExecution?.queuedRewrite.delete(chapterKey);
              automaticExecution?.activeRewrite.delete(job.chapterId);
              automaticExecution?.failed.delete(job.chapterId);
              if (automaticExecution) {
                removeAutomaticRewriteQueueChapter(projectId, job.chapterId);
                removeManualRewriteChapter(automaticExecution, job.chapterId);
                automaticExecution.rewriteQueueOrder = (automaticRewriteQueueOrder.get(projectId) ?? automaticExecution.rewriteQueueOrder)
                  .filter((chapterId) => chapterId !== job.chapterId);
              }
              execution.pendingChapters?.delete(job.chapterId);
              execution.pendingPriorities?.delete(job.chapterId);
              execution.forceChapterIds?.delete(job.chapterId);
            }
            if (qualityStatus === "too_short") qualityWarnings += 1;
            failures.delete(job.chapterId);
            completedCount += 1;
            projectOutcomes.set(job.chapterId, { status: "completed", chapterTitle: job.title, targetCharacters: chapterTarget, windowCount, budget: childPlan.budget, ...(qualityStatus ? { qualityStatus } : {}), actualDelta: numberValue(evaluation.actualDelta ?? evaluation.actual_delta, 0) });
            persistRewriteResumeState(projectId);
            executionEmit("pipeline-chapter-status", { projectId, chapterId: job.chapterId, stage: 4, status: "completed", chapterTitle: job.title, targetCharacters: chapterTarget, windowCount, budget: childPlan.budget, qualityStatus: qualityStatus || undefined, actualDelta: numberValue(evaluation.actualDelta ?? evaluation.actual_delta, 0), rewriteMode: "window_patch" });
            // Scene rows explain an in-flight chapter and failed-chapter
            // retries. Once the whole chapter is published successfully,
            // remove its transient rows so the footer no longer reports a
            // completed chapter as active work.
            clearRewriteTaskLogs(job.chapterId);
          } catch (error) {
            if (isAbort(error)) throw error;
            const message = error instanceof Error ? error.message : String(error);
            if (execution.automatic && automaticRewriteIsPublished(job.chapterId)) {
              // Durable publication wins over any late provider failure from
              // an older attempt. Keep the chapter terminal and suppress the
              // stale retry/error row.
              clearRewriteTaskLogs(job.chapterId);
              projectOutcomes.set(job.chapterId, { status: "completed", chapterTitle: job.title, reused: true, targetCharacters: chapterTarget, windowCount });
              persistRewriteResumeState(projectId);
            } else {
              failures.set(job.chapterId, { title: job.title, error: message });
              projectOutcomes.set(job.chapterId, { status: "error", chapterTitle: job.title, message, errorInfo: message, targetCharacters: chapterTarget, windowCount });
              const automaticExecution = currentAutomaticExecution();
              if (automaticExecution?.terminalRewriteSceneFailures.has(job.chapterId)) {
                // A scene has already spent its independent retry budget.
                // Publish that chapter's terminal fence immediately; waiting
                // for the whole multi-chapter batch to drain lets the outer
                // scheduler re-admit it between error and batch completion.
                automaticExecution.failed.add(job.chapterId);
                removeManualRewriteChapter(automaticExecution, job.chapterId);
                automaticExecution.retryReadyAt.delete(`4:${job.chapterId}`);
                automaticExecution.retrying.delete(`4:${job.chapterId}`);
              }
              persistRewriteResumeState(projectId);
              if (execution.automatic && execution.rewritePriority === 6
                && execution.forceChapterIds?.has(job.chapterId) && !execution.cancelRequested) {
                currentAutomaticExecution()?.manualRewriteQueue.add(job.chapterId);
              }
              executionEmit("pipeline-chapter-status", { projectId, chapterId: job.chapterId, stage: 4, status: "error", chapterTitle: job.title, message, targetCharacters: chapterTarget, windowCount, rewriteMode: "window_patch" });
            }
          } finally {
            execution.activeChapterIds.delete(job.chapterId);
            execution.retryChapterIds.delete(job.chapterId);
            active.delete(job.chapterId);
            execution.planIds.delete(childPlanId);
            // Allocation failures release here; scene jobs may already have
            // released their admission before serialized publication.
            releaseChapterAdmission();
            // An automatic rewrite batch is only one slice of the shared
            // scheduler. Keep the project in the running state between
            // slices so the UI continues to expose the stop/pause action
            // while the next ready chapter is being dispatched.
            emitProgress(active.size > 0 || execution.automatic ? "running" : "pending");
          }
      };
      // One dispatcher owns the chapter queue. Provider admissions and pending
      // publications have separate lifetimes: a publication cannot hold a
      // provider slot, and an idle worker cannot keep a finished batch alive.
      // Dynamic chapters wake this dispatcher while any real job is in flight.
      const inFlight = new Set<Promise<void>>();
      let workerError: unknown;
      const otherLaneCount = (): number => [...(currentAutomaticExecution()?.activeTasks.keys() ?? [])]
        .filter((key) => !key.startsWith("4:")).length;
      try {
      while (true) {
        ensureActive();
        while (!workerError && active.size + otherLaneCount() < concurrency) {
          const job = await nextJob();
          if (!job) break;
          const task: Promise<void> = runJob(job)
            .catch((error) => { workerError ??= error; })
            .finally(() => {
              inFlight.delete(task);
              execution.onWorkAvailable?.();
            });
          inFlight.add(task);
        }
        if (workerError) {
          await Promise.all(inFlight);
          throw workerError;
        }
        if (inFlight.size === 0) {
          // Planning awaits local I/O. The automatic scheduler can enqueue a
          // newly identified chapter during that await, after `nextJob` took
          // its queue snapshot. Recheck the live queue before closing it.
          if (pendingChapters.size > 0 || chapterCursor < chapters.length) continue;
          execution.closing = true;
          // The close fence is checked again after it is published. A manual
          // enqueue that arrived on the same scheduler turn must keep this
          // worker open instead of leaving a UI-only queued row behind.
          if (pendingChapters.size > 0 || chapterCursor < chapters.length) {
            execution.closing = false;
            execution.acceptingWork = true;
            continue;
          }
          execution.acceptingWork = false;
          break;
        }
        await Promise.race([
          ...inFlight,
          ...(execution.waitForWork ? [execution.waitForWork()] : []),
        ]);
      }
      } finally {
        // A local planning/approval failure must not detach the already
        // admitted scene workers. Drain them before releasing the batch so a
        // new batch cannot run the same chapters alongside those old workers.
        execution.acceptingWork = false;
        execution.closing = true;
        await Promise.all(inFlight);
      }
      ensureActive();
      if (failures.size > 0) {
        executionEmit("pipeline-error", { projectId, stage: 4, message: `改写完成 ${completedCount}/${total} 章：${[...failures.values()].map((failure) => `${failure.title}（${failure.error}）`).join("；")}`, code: "REWRITE_INCOMPLETE" });
      }
      // In automatic mode this is an intermediate slice of the shared
      // summary/identification/rewrite pool.  The frontend treats a stage
      // completion as a terminal UI boundary and clears active task logs, so
      // only the scheduler may publish the automatic terminal event below.
      if (!execution.automatic) {
        executionEmit("pipeline-stage-complete", { projectId, stage: 4, completedChapterCount: completedCount, totalChapterCount: total, qualityWarnings });
      }
      // Completion is about the batch settling, not every chapter passing its
      // quality gate. Failed/short chapters keep their separate retry actions.
      rewriteBatchTerminal.set(projectId, true);
      return true;
    } catch (error) {
      if (isAbort(error)) {
        rewriteBatchTerminal.set(projectId, false);
        publishCancellation();
        return false;
      }
      throw error;
    } finally {
      if (planProgressTimer) {
        clearTimeout(planProgressTimer);
        planProgressTimer = undefined;
      }
      // Preserve the latest in-memory attempts before a normal completion,
      // cancellation, or provider failure leaves this bridge execution.
      flushRewriteResumeState(projectId);
    }
  };

  const executeRewrite = async (
    projectId: string,
    chapterIds?: Set<string>,
    executionOptions: Pick<RewriteExecution, "automatic" | "autoRetryCount" | "maxConcurrency" | "retryDelayMs" | "rewriteAllocationMode" | "onChapterStarted" | "onChapterSettled" | "onSlotAvailable" | "waitForSlot" | "pendingChapters" | "pendingPriorities" | "forceChapterIds" | "rewritePriority" | "taskLogs" | "onWorkAvailable" | "waitForWork" | "acceptingWork" | "modelRequest"> = {},
  ): Promise<boolean> => {
    const existing = rewriteExecutions.get(projectId);
    if (existing) return false;
    hydrateRewriteResumeState(projectId);
    rewriteBatchTerminal.set(projectId, false);
    let wake: (() => void) | undefined;
    let workPending = false;
    const execution: RewriteExecution = {
      projectId,
      epoch: projectExecutionEpochs.get(projectId) ?? 0,
      chapterIds,
      controller: new AbortController(),
      cancelRequested: false,
      cancelledEventSent: false,
      planIds: new Set(),
      activeChapterIds: new Set(),
      retryChapterIds: new Set(),
      onWorkAvailable: () => {
        if (wake) { const resolve = wake; wake = undefined; resolve(); }
        else workPending = true;
      },
      waitForWork: () => {
        if (workPending) { workPending = false; return Promise.resolve(); }
        return new Promise<void>(resolve => { wake = resolve; });
      },
      pendingPriorities: new Set(),
      forceChapterIds: new Set(),
      taskLogs: new Map(),
      ...executionOptions,
    };
    execution.acceptingWork ??= true;
    execution.closing = false;
    rewriteExecutions.set(projectId, execution);
    const completion = (async (): Promise<boolean> => {
      try {
        return await runRewrite(projectId, execution);
      } finally {
        if (execution.automatic) {
          const automaticExecution = automaticExecutions.get(projectId);
          if (automaticExecution?.epoch === execution.epoch) {
            // Reservations belong to this batch, including dynamically added
            // chapters. An unplanned chapter must become discoverable by the
            // next batch instead of leaving an orphaned queue key forever.
            for (const chapterId of execution.chapterIds ?? []) {
              automaticExecution.queuedRewrite.delete(`4:${chapterId}`);
            }
            automaticExecution.wakeScheduler?.();
          }
        }
        if (rewriteExecutions.get(projectId) === execution) rewriteExecutions.delete(projectId);
      }
    })();
    execution.completion = completion;
    return await completion;
  };

  const emit = (event: string, payload: unknown, force = false, sourceEpoch?: number) => {
    const frame = options.iframe?.();
    const detail = record(payload);
    const normalizedDetail = event === "pipeline-progress"
      ? { ...detail, activeTaskLogs: compactActiveTaskLogs(detail.activeTaskLogs) }
      : detail;
    const projectId = stringValue(normalizedDetail.projectId);
    if (projectId && sourceEpoch !== undefined && !isCurrentProjectExecution(projectId, sourceEpoch)) return;
    if (!force && projectId && projectCancellationFences.has(projectId)) return;
    if (projectId && event !== "pipeline-progress") readCache.invalidate(projectId);
    const execution = automaticExecutions.get(projectId);
    const automaticActive = Boolean(execution && !execution.cancelRequested && !execution.terminal);
    const startingExecution = projectStatusOverrides.get(projectId) === "running"
      && !projectCancellationFences.has(projectId);
    const outboundPayload = (automaticActive || startingExecution) && event === "pipeline-project-status" && !force
      ? { ...normalizedDetail, status: "running", automaticActive }
      : event === "pipeline-progress" ? normalizedDetail : payload;
    frame?.contentWindow?.postMessage({
      type: "renovel:workbench:event",
      event,
      payload: automaticActive && event !== "pipeline-project-status" ? { ...normalizedDetail, automaticActive } : outboundPayload,
    }, window.location.origin);
  };

  const registerFile = (name: string, bytes: Uint8Array): string => {
    const virtualPath = `renovel-upload://${id()}/${name}`;
    files.set(virtualPath, { name, bytes });
    return virtualPath;
  };
  const registerPendingFile = (name: string, bytes: Promise<ArrayBuffer>): string => {
    const virtualPath = `renovel-upload://${id()}/${name}`;
    files.set(virtualPath, { name, bytes: new Uint8Array() });
    pendingFiles.set(virtualPath, bytes.then((value) => {
      const stored = { name, bytes: new Uint8Array(value) };
      files.set(virtualPath, stored);
      pendingFiles.delete(virtualPath);
      return stored;
    }));
    return virtualPath;
  };

  const openFile = (save: boolean, optionsValue: Record<string, unknown>): Promise<string | string[] | null> => new Promise((resolve) => {
    if (save) {
      const defaultPath = stringValue(optionsValue.defaultPath, "renovel-export.txt");
      if (isNativeRuntime() && !isAndroidRuntime()) {
        void nativeInvoke<{ path?: string } | null>("native_choose_save_file", {
          title: stringValue(optionsValue.title, "另存为"),
          defaultPath,
          fileName: defaultPath,
          filters: Array.isArray(optionsValue.filters) ? optionsValue.filters : undefined,
        })
          .then((selection) => resolve(selection?.path ?? null))
          .catch((error) => { console.error(error); resolve(null); });
      } else if (isAndroidRuntime()) {
        const extension = defaultPath.split(".").pop()?.toLowerCase() ?? "txt";
        const mimeType = extension === "epub" ? "application/epub+zip" : extension === "json" ? "application/json" : extension === "zip" ? "application/zip" : extension === "md" ? "text/markdown" : "text/plain";
        void mobileCreateDocument(defaultPath.split(/[\\/]/).pop() || defaultPath, mimeType)
          .then((selection) => resolve(selection.uri))
          .catch((error) => { console.error(error); resolve(null); });
      } else {
        resolve(`browser-download://${defaultPath}`);
      }
      return;
    }
    if (Boolean(optionsValue.directory)) {
      if (isNativeRuntime()) {
        void nativeInvoke<{ path?: string } | null>("native_choose_directory", {}).then((value) => resolve(value?.path ?? null)).catch(() => resolve(null));
      } else resolve("browser-download://");
      return;
    }
    const browserSelect = () => {
      const input = document.createElement("input");
      input.type = "file";
      input.multiple = Boolean(optionsValue.multiple);
      input.accept = Array.isArray(optionsValue.filters) ? ".txt,.json,.epub,.mobi,.azw3" : "";
      // WebView2 requires the input to be attached to the active document for
      // a native picker to honor the originating click from the workbench
      // iframe. The previous detached input silently ignored click().
      input.style.position = "fixed";
      input.style.left = "50%";
      input.style.top = "50%";
      input.style.width = "1px";
      input.style.height = "1px";
      input.style.opacity = "0.01";
      document.body.appendChild(input);
      const cleanup = () => input.remove();
      input.oncancel = () => { cleanup(); resolve(null); };
      input.onchange = () => {
        const selected = Array.from(input.files ?? []);
        cleanup();
        if (!selected.length) { resolve(null); return; }
        const paths = selected.map((file) => {
          const virtualPath = `renovel-upload://${id()}/${file.name}`;
          const ready = file.arrayBuffer().then((bytes) => {
            const stored = { name: file.name, bytes: new Uint8Array(bytes) };
            files.set(virtualPath, stored);
            pendingFiles.delete(virtualPath);
            return stored;
          });
          pendingFiles.set(virtualPath, ready);
          files.set(virtualPath, { name: file.name, bytes: new Uint8Array() });
          return virtualPath;
        });
        resolve(input.multiple ? paths : paths[0]);
      };
      input.click();
    };
    if (isAndroidRuntime()) {
      // Android's Tauri ActivityCallback can leave the invoke promise blocked
      // after DocumentsUI returns.  The WebView file chooser uses the same
      // SAF provider but delivers the FileList back through the browser event
      // loop, so the legacy workbench can finish the import without a stalled
      // IPC request.
      browserSelect();
      return;
    }
    if (isNativeRuntime()) {
      void nativeInvoke<{ path?: string; name?: string } | null>("native_choose_file", {}).then(async (selection) => {
        if (!selection?.path) { resolve(null); return; }
        const bytes = await nativeInvoke<number[]>("native_read_file", { path: selection.path });
        resolve(registerFile(selection.name || selection.path.split(/[\\/]/).pop() || "uploaded.txt", Uint8Array.from(bytes)));
      }).catch((error) => { console.error(error); resolve(null); });
      return;
    }
    browserSelect();
  });

  const fsWrite = async (bytes: unknown, transportOptions?: Record<string, unknown>): Promise<LegacyResult> => {
    const headers = record(transportOptions?.headers);
    const encodedPath = stringValue(headers.path);
    const path = encodedPath ? decodeURIComponent(encodedPath) : "renovel-export.txt";
    const data = bytes instanceof Uint8Array ? bytes : ArrayBuffer.isView(bytes) ? new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength) : bytes instanceof ArrayBuffer ? new Uint8Array(bytes) : Uint8Array.from(Array.isArray(bytes) ? bytes as number[] : []);
    if (isAndroidRuntime() && path.startsWith("content://")) {
      await mobileWriteDocument(path, data);
      return result(true);
    }
    if (isNativeRuntime() && !isAndroidRuntime() && !path.startsWith("renovel-download://") && !path.startsWith("browser-download://")) {
      await nativeInvoke<void>("native_write_file", { path, bytes: Array.from(data) });
      return result(true);
    }
    if (path.startsWith("renovel-download://") || path.startsWith("browser-download://")) {
      const filename = path.replace(/^\w[\w-]*:\/\//, "") || "renovel-export.txt";
      if (!isNativeRuntime()) {
        downloadWebFile(data, filename.split(/[\\/]/).pop() || "renovel-export.txt");
        return result(true);
      }
      const blob = new Blob([data], { type: "application/octet-stream" });
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url; link.download = filename.split(/[\\/]/).pop() || "renovel-export.txt"; link.click();
      URL.revokeObjectURL(url);
    }
    return result(true);
  };

  return {
    invoke,
    observeWebActivity,
    ensureWebExecution,
    projectArchives,
    get lastCommand() { return lastCommand; },
    get lastError() { return lastError; },
    get commandHistory() { return [...commandHistory]; },
    readVirtualFile: async (path: string): Promise<number[]> => {
      const file = await fileForPath(path);
      return Array.from(file.bytes);
    },
    registerFile,
    registerPendingFile,
    openFile,
    fsWrite,
    emit,
  };

  async function fileForPath(path: string): Promise<VirtualFile> {
    const pending = pendingFiles.get(path);
    if (pending) return pending;
    const file = files.get(path);
    if (!file) throw new Error("文件句柄已失效，请重新选择文件");
    return file;
  }
}

export type WorkbenchBridge = ReturnType<typeof createWorkbenchBridge>;
