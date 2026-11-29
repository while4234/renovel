import type { Capabilities, Character, CharacterPage, ImageAsset, ImageInput, ImageJob, ImageModel, Invoke, Placement, PromptDraft, Scene, Workspace, IllustrationBatch, IllustrationBatchOptions, GenerationMode, StyleId } from "./types";
import { ratioFromSize } from "./state";
import { IMAGE_JOBS_CHANGED_EVENT } from "./background-job-state";
import { createRequestId } from "../request-id";
import type { CharacterBatchOptions } from "./types";
import type { IllustrationBatchHistoryDeleteSelection, ImageHistoryAbandonResponse, ImageHistoryDeleteResult, ImageHistoryDeleteSelection } from "@renovel/contracts/illustration";

export function asRecord(value: unknown): Record<string, unknown> { return value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : {}; }
const array = (value: unknown): unknown[] => Array.isArray(value) ? value : [];
export function unwrapBridge<T>(response: unknown): T {
  const value = asRecord(response);
  if (value.success === false) throw new Error(String(asRecord(value.error).message ?? value.message ?? "操作失败，请重试"));
  return (value.success === true && "data" in value ? value.data : response) as T;
}
export function normalizeModel(raw: unknown): ImageModel {
  const value = asRecord(raw);
  let config = asRecord(value.config);
  if (typeof value.configJson === "string") { try { config = asRecord(JSON.parse(value.configJson)); } catch { /* Invalid metadata is shown as an unconfigured binding. */ } }
  return { id: String(value.id ?? ""), name: String(value.name ?? value.displayName ?? "图像模型"),
    generationModelId: String(value.generationModelId ?? config.generationModelId ?? value.modelId ?? value.model ?? ""),
    editModelId: String(value.editModelId ?? config.editModelId ?? ""), revision: Number(value.revision ?? 1) };
}
export function normalizeWorkspace(raw: unknown): Workspace {
  const payload = asRecord(raw);
  const value = asRecord(payload.workspace ?? payload);
  const page = asRecord(value.characters);
  const recovery = asRecord(value.identityRecovery);
  return { projectName: String(value.projectName ?? asRecord(value.project).name ?? "媒体工作台"),
    characters: { items: array(page.items) as CharacterPage["items"], page: Number(page.page ?? 1), pageSize: 5,
      total: Number(page.total ?? 0), totalPages: Math.max(1, Number(page.totalPages ?? 1)), summarizedChapters: Number(page.summarizedChapters ?? 0) },
    characterIndex: array(value.characterIndex) as Workspace["characterIndex"],
    characterRedirects: Object.fromEntries(Object.entries(asRecord(value.characterRedirects)).filter((entry): entry is [string, string] => typeof entry[1] === "string" && Boolean(entry[1]))),
    identityRecovery: recovery.version === 1 ? { version: 1,
      uncertainAssetIds: array(recovery.uncertainAssetIds).filter((id): id is string => typeof id === "string" && Boolean(id)),
      restoredCharacterIds: array(recovery.restoredCharacterIds).filter((id): id is string => typeof id === "string" && Boolean(id)),
      requiresSceneConfirmation: recovery.requiresSceneConfirmation === true,
    } : null,
    scenes: array(value.scenes).map(rawScene => ({ ...asRecord(rawScene), candidateCharacterIds: array(asRecord(rawScene).candidateCharacterIds).filter((id): id is string => typeof id === "string"), participantSelectionRequired: asRecord(rawScene).participantSelectionRequired === true })) as unknown as Scene[],
    assets: array(value.assets) as ImageAsset[], jobs: array(value.jobs) as ImageJob[], placements: array(value.placements) as Placement[],
    cover: value.cover ? { assetId: String(asRecord(value.cover).assetId ?? asRecord(value.cover).id ?? value.cover), thumbnailCrop: value.thumbnailCrop as { x: number; y: number; scale: number } | undefined } : null,
    models: array(value.models ?? value.imageModels).map(normalizeModel) };
}

export interface PreviewLease { url: Promise<string>; release: () => void }
interface PreviewEntry {
  projectId: string; assetId: string; thumbnail: boolean; references: number;
  promise: Promise<string>; url: string; settled: boolean; released: boolean;
}

type SubmissionStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;
interface ImageSubmission {
  requestId: string;
  pending: Promise<ImageJob> | null;
}
export interface GenerateOptions { newAttempt?: boolean }
export interface CreateIllustrationBatchInput {
  sceneIds: string[]; mode: GenerationMode; styleId: StyleId | null; promptModelId?: string | null;
  promptTemplateId?: string | null; imageModelId?: string | null; requestedSize?: string;
  resolution?: string | null; concurrency: number; promptMaxAttempts: number; imageMaxAttempts: number;
  participantsByScene?: Record<string, string[]>;
}
export interface CreateCharacterBatchInput {
  purpose: "character"; requestId: string; characterIds: string[]; styleIds: StyleId[];
  mode: GenerationMode; referenceAssetByCharacter: Record<string, string>; skipExistingPortraits: boolean;
  promptModelId: string | null; promptTemplateId: string | null; imageModelId: string;
  requestedSize: string; resolution: string | null; concurrency: number; promptMaxAttempts: number; imageMaxAttempts: number;
}
export interface CharacterBatchCreateResult { batch: IllustrationBatch | null; allSkipped?: boolean; skipped?: number }
export interface ImageJobsChange {
  projectId?: string; projectIds?: string[]; job?: ImageJob;
  deletedJobIds?: string[]; deletedBatchIds?: string[]; deletedPromptDraftIds?: string[];
}
export function historyChangeAffectsProject(change: ImageJobsChange | undefined, projectId: string): boolean {
  return !change || (change.projectIds ? change.projectIds.includes(projectId) : !change.projectId || change.projectId === projectId);
}

function browserSubmissionStorage(): SubmissionStorage | null {
  try { return typeof window === "undefined" ? null : window.localStorage; } catch { return null; }
}
function canonicalJson(value: unknown): string {
  return JSON.stringify(value, (_key, item) => item && typeof item === "object" && !Array.isArray(item)
    ? Object.fromEntries(Object.keys(item).sort().map(key => [key, item[key]])) : item);
}
async function submissionStorageKey(intent: string): Promise<string | null> {
  if (!globalThis.crypto?.subtle) return null;
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(intent));
  const hash = [...new Uint8Array(digest)].map(byte => byte.toString(16).padStart(2, "0")).join("");
  return `renovel.illustrations.pending-submission.v1.${hash}`;
}

export class IllustrationClient {
  private previews = new Map<string, PreviewEntry>();
  private imageSubmissions = new Map<string, ImageSubmission>();
  private acknowledgedImageRequests = new Set<string>();
  private acknowledgedBatchRequests = new Set<string>();
  constructor(private readonly invoke: Invoke, private readonly submissionStorage: SubmissionStorage | null = browserSubmissionStorage()) {}
  async command<T>(command: string, args: Record<string, unknown> = {}): Promise<T> { return unwrapBridge<T>(await this.invoke(command, args)); }
  async request<T>(method: string, path: string, body?: unknown): Promise<T> { return this.command<T>("illustration_request", { method, path, ...(body === undefined ? {} : { body }) }); }
  path(projectId: string, suffix = ""): string { return `/api/projects/${encodeURIComponent(projectId)}/illustrations${suffix}`; }
  batchPath(projectId: string, suffix = ""): string { return `/api/projects/${encodeURIComponent(projectId)}/illustration-batches${suffix}`; }
  async workspace(projectId: string, page: number, search: string): Promise<Workspace> {
    return normalizeWorkspace(await this.request("GET", `${this.path(projectId)}?characterPage=${page}&search=${encodeURIComponent(search)}`));
  }
  async batchOptions(projectId: string): Promise<IllustrationBatchOptions> {
    const payload = await this.request<{ scenes?: unknown[]; characters?: unknown[]; models?: unknown[]; defaults?: unknown; batches?: unknown[] }>("GET", this.batchPath(projectId, "/options"));
    return payload as unknown as IllustrationBatchOptions;
  }
  async characterBatchOptions(projectId: string): Promise<CharacterBatchOptions> {
    const payload = await this.request<CharacterBatchOptions>("GET", this.batchPath(projectId, "/options?purpose=character"));
    return { ...payload, models: array(payload.models).map(normalizeModel) };
  }
  async createCharacterBatch(projectId: string, input: CreateCharacterBatchInput): Promise<CharacterBatchCreateResult> {
    const intent = canonicalJson({ ...input, projectId, requestId: undefined });
    const key = this.submissionStorage ? await submissionStorageKey(`character-batch/${intent}`) : null;
    let requestId = input.requestId;
    if (key) {
      try { const previous = this.submissionStorage?.getItem(key); if (previous && !this.acknowledgedBatchRequests.has(previous) && /^[a-f0-9-]{36}$/i.test(previous)) requestId = previous; this.submissionStorage?.setItem(key, requestId); }
      catch { /* The in-memory request identity still protects this mounted dialog. */ }
    }
    try {
      const result = await this.request<CharacterBatchCreateResult>("POST", this.batchPath(projectId), { ...input, requestId });
      if (!result?.batch?.id && !result?.allSkipped) throw new Error("批次尚未确认，请重试核查同一请求。");
      this.acknowledgedBatchRequests.add(requestId);
      if (key) { try { if (this.submissionStorage?.getItem(key) === requestId) this.submissionStorage.removeItem(key); } catch { /* The next explicit submission gets its own request identity. */ } }
      return result;
    } finally {
      if (typeof window !== "undefined") window.dispatchEvent(new CustomEvent(IMAGE_JOBS_CHANGED_EVENT, { detail: { projectId } }));
    }
  }
  async listBatches(projectId: string, purpose: "scene" | "character" = "scene"): Promise<IllustrationBatch[]> {
    const payload = await this.request<{ batches?: IllustrationBatch[] }>("GET", this.batchPath(projectId, purpose === "character" ? "?purpose=character" : ""));
    return payload.batches ?? [];
  }
  async createBatch(projectId: string, input: CreateIllustrationBatchInput): Promise<IllustrationBatch> {
    const payload = await this.request<{ batch: IllustrationBatch }>("POST", this.batchPath(projectId), input);
    return payload.batch;
  }
  async getBatch(projectId: string, batchId: string): Promise<IllustrationBatch> {
    const payload = await this.request<{ batch: IllustrationBatch }>("GET", this.batchPath(projectId, `/${encodeURIComponent(batchId)}`));
    return payload.batch;
  }
  async cancelBatch(projectId: string, batchId: string): Promise<IllustrationBatch> {
    const payload = await this.request<{ batch: IllustrationBatch }>("POST", this.batchPath(projectId, `/${encodeURIComponent(batchId)}/cancel`));
    return payload.batch;
  }
  async capabilities(modelId = ""): Promise<Capabilities> {
    const payload = asRecord(await this.request("GET", `/api/illustration-capabilities${modelId ? `?modelId=${encodeURIComponent(modelId)}` : ""}`));
    const value = asRecord(payload.capability ?? payload.capabilities ?? payload);
    const sizes = array(value.sizes ?? value.supportedSizes).map(item => typeof item === "string" ? { size: item, ratio: ratioFromSize(item) } : { size: String(asRecord(item).size ?? asRecord(item).value ?? ""), ratio: String(asRecord(item).ratio ?? ratioFromSize(String(asRecord(item).size ?? ""))) }).filter(item => item.size);
    const editLimits = asRecord(asRecord(value.modeLimits).image_to_image);
    const rawMaximum = editLimits.maxReferenceImages ?? value.maxReferenceImages ?? value.maxReferences;
    const maxReferenceImages = typeof rawMaximum === "number" && Number.isInteger(rawMaximum) && rawMaximum >= 0 ? rawMaximum : null;
    const referenceLimitSource = value.referenceLimitSource === "conservative" ? "conservative" : value.referenceLimitSource === "reviewed" ? "reviewed" : undefined;
    const resolution = asRecord(value.resolution);
    const resolutionCapability = ["resolution", "image_size", "size"].includes(String(resolution.parameter)) && Array.isArray(resolution.options)
      ? { parameter: resolution.parameter as NonNullable<Capabilities["resolution"]>["parameter"], options: resolution.options.map(item => ({ value: String(asRecord(item).value ?? ""), ...(Array.isArray(asRecord(item).sizes) ? { sizes: asRecord(item).sizes as string[] } : {}) })).filter(option => option.value) } : undefined;
    return { sizes, modes: array(value.modes ?? ["text_to_image", "image_to_image"]) as Capabilities["modes"], maxReferenceImages, ...(resolutionCapability ? { resolution: resolutionCapability } : {}), ...(referenceLimitSource ? { referenceLimitSource } : {}) };
  }
  async prompt(input: ImageInput, requestId = createRequestId(), imageModelId?: string, promptTemplateId?: string, promptModelId?: string): Promise<PromptDraft> {
    const payload = asRecord(await this.request("POST", `/api/projects/${encodeURIComponent(input.projectId)}/illustration-prompt-drafts`, {
      ...input, requestId, ...(imageModelId ? { imageModelId } : {}), ...(promptModelId ? { promptModelId } : {}), ...(promptTemplateId ? { promptTemplateId } : {}),
    }));
    return (payload.draft ?? payload.promptDraft ?? payload) as unknown as PromptDraft;
  }
  async saveManualPrompt(input: ImageInput, effectivePrompt: string, requestId = createRequestId()): Promise<PromptDraft> {
    const payload = asRecord(await this.request("POST", `/api/projects/${encodeURIComponent(input.projectId)}/illustration-prompt-drafts/manual`, { ...input, requestId, effectivePrompt }));
    return (payload.draft ?? payload.promptDraft ?? payload) as unknown as PromptDraft;
  }
  async deletePromptDraft(projectId: string, draftId: string): Promise<void> {
    const payload = asRecord(await this.request<{ deleted?: unknown }>("DELETE", `/api/projects/${encodeURIComponent(projectId)}/illustration-prompt-drafts/${encodeURIComponent(draftId)}`));
    if (payload.deleted !== true) throw new Error("提示词历史删除尚未确认，请刷新后重试。");
    this.announceHistoryDeletion([projectId], { deletedJobIds: [], deletedPromptDraftIds: [draftId] });
  }
  async cancelPrompt(projectId: string, requestId: string): Promise<void> { await this.request("POST", `/api/projects/${encodeURIComponent(projectId)}/illustration-prompt-drafts/${encodeURIComponent(requestId)}/cancel`); }
  async generate(input: ImageInput, modelId: string, prompt: string, draftId: string | null, options: GenerateOptions = {}): Promise<ImageJob> {
    const body = JSON.parse(JSON.stringify({ ...input, modelId, effectivePrompt: prompt, promptDraftId: draftId })) as Record<string, unknown>;
    // The server excludes this derived revision from its idempotency hash too.
    const intent = canonicalJson({ ...body, contextRevision: null });
    let submission = options.newAttempt ? undefined : this.imageSubmissions.get(intent);
    if (!submission) {
      submission = { requestId: createRequestId(), pending: null };
      this.imageSubmissions.set(intent, submission);
    }
    if (submission.pending) return submission.pending;
    const attempt = submission;
    const pending = this.submitImage(input.projectId, body, intent, attempt, Boolean(options.newAttempt))
      .finally(() => { if (attempt.pending === pending) attempt.pending = null; });
    attempt.pending = pending;
    return pending;
  }
  private async submitImage(projectId: string, body: Record<string, unknown>, intent: string, attempt: ImageSubmission, newAttempt: boolean): Promise<ImageJob> {
    // Only an opaque hash and request ID are persisted; manuscript and prompts stay out of this journal.
    const key = this.submissionStorage ? await submissionStorageKey(intent) : null;
    if (key && this.imageSubmissions.get(intent) === attempt) {
      try {
        const previous = newAttempt ? null : this.submissionStorage?.getItem(key);
        if (previous && /^[a-f0-9-]{36}$/i.test(previous) && !this.acknowledgedImageRequests.has(previous)) attempt.requestId = previous;
        this.submissionStorage?.setItem(key, attempt.requestId);
      } catch { /* The in-memory attempt still protects retries when browser storage is restricted. */ }
    }
    let confirmedJob: ImageJob | undefined;
    try {
      const payload = asRecord(await this.request("POST", this.path(projectId, "/jobs"), { ...body, requestId: attempt.requestId }));
      const job = asRecord(payload.job ?? payload);
      if (typeof job.id !== "string" || !job.id || typeof job.status !== "string" || !job.status) {
        throw new Error("生成请求尚未确认，请重试以核查同一任务，不会另建任务。");
      }
      confirmedJob = job as unknown as ImageJob;
      this.acknowledgedImageRequests.add(attempt.requestId);
      if (this.imageSubmissions.get(intent) === attempt) this.imageSubmissions.delete(intent);
      if (key) {
        try { if (this.submissionStorage?.getItem(key) === attempt.requestId) this.submissionStorage.removeItem(key); }
        catch {
          try { if (this.submissionStorage?.getItem(key) === attempt.requestId) this.submissionStorage.setItem(key, `acknowledged:${attempt.requestId}`); }
          catch { /* The in-memory acknowledgement prevents a stale journal from permanently reusing this task. */ }
        }
      }
      return confirmedJob;
    } finally {
      // The submitting panel may already be unmounted. Reconcile once even if its acknowledgement was lost;
      // listeners only read the durable task list, and an unconfirmed request retains its retry identity.
      if (typeof window !== "undefined") window.dispatchEvent(new CustomEvent<ImageJobsChange>(IMAGE_JOBS_CHANGED_EVENT, { detail: { projectId, ...(confirmedJob ? { job: confirmedJob } : {}) } }));
    }
  }
  async cancel(projectId: string, jobId: string): Promise<void> { await this.request("POST", this.path(projectId, `/jobs/${encodeURIComponent(jobId)}/cancel`)); }
  async recover(projectId: string, jobId: string): Promise<void> {
    await this.request("POST", this.path(projectId, `/jobs/${encodeURIComponent(jobId)}/recover`));
    if (typeof window !== "undefined") window.dispatchEvent(new CustomEvent<ImageJobsChange>(IMAGE_JOBS_CHANGED_EVENT, { detail: { projectId } }));
  }
  async deleteHistory(jobs: ImageHistoryDeleteSelection[], batches: IllustrationBatchHistoryDeleteSelection[] = []): Promise<ImageHistoryDeleteResult> {
    const result = await this.request<ImageHistoryDeleteResult>("POST", "/api/illustration-jobs/delete", { jobs, batches });
    this.announceHistoryDeletion([...new Set([...jobs, ...batches].map(item => item.projectId))], result);
    return result;
  }
  async abandon(projectId: string, jobId: string): Promise<void> {
    const result = await this.request<ImageHistoryAbandonResponse>("POST", this.path(projectId, `/jobs/${encodeURIComponent(jobId)}/abandon`));
    this.announceHistoryDeletion([projectId], result);
  }
  private announceHistoryDeletion(projectIds: string[], result: Pick<ImageHistoryDeleteResult, "deletedJobIds" | "deletedPromptDraftIds"> & Partial<Pick<ImageHistoryDeleteResult, "deletedBatchIds">>): void {
    if (!Array.isArray(result?.deletedJobIds) || !Array.isArray(result?.deletedPromptDraftIds)) throw new Error("清理结果尚未确认，请刷新记录后重试。");
    if (typeof window !== "undefined") window.dispatchEvent(new CustomEvent<ImageJobsChange>(IMAGE_JOBS_CHANGED_EVENT, {
      detail: { projectIds, deletedJobIds: result.deletedJobIds, deletedBatchIds: result.deletedBatchIds ?? [], deletedPromptDraftIds: result.deletedPromptDraftIds },
    }));
  }
  acquirePreview(projectId: string, assetId: string, thumbnail = false): PreviewLease {
    const key = `${projectId}/${assetId}/${thumbnail}`;
    let entry = this.previews.get(key);
    if (!entry) {
      const created: PreviewEntry = { projectId, assetId, thumbnail, references: 0, promise: Promise.resolve(""), url: "", settled: false, released: false };
      this.previews.set(key, created);
      created.promise = this.command<unknown>("illustration_asset_url", { projectId, assetId, thumbnail }).then(value => {
        const url = typeof value === "string" ? value : String(asRecord(value).url ?? "");
        if (!url || !/^(blob:|data:image\/)/.test(url)) throw new Error("图片预览不可用");
        created.url = url;
        return url;
      }).catch(error => { if (this.previews.get(key) === created) this.previews.delete(key); throw error; }).finally(() => {
        created.settled = true;
        if (!created.references) this.releasePreview(key, created);
      });
      entry = created;
    }
    entry.references += 1;
    let released = false;
    return { url: entry.promise, release: () => {
      if (released) return;
      released = true;
      entry.references -= 1;
      if (!entry.references && entry.settled) this.releasePreview(key, entry);
    } };
  }
  private releasePreview(key: string, entry: PreviewEntry): void {
    if (entry.released) return;
    entry.released = true;
    if (this.previews.get(key) === entry) this.previews.delete(key);
    if (entry.url) void this.command("illustration_release_asset_url", { projectId: entry.projectId, assetId: entry.assetId, thumbnail: entry.thumbnail, url: entry.url }).catch(() => { /* The host releases remaining URLs with its own document lifetime. */ });
  }
  async save(projectId: string, assetId: string): Promise<boolean> { return (await this.command<{ saved: boolean }>("illustration_save_asset", { projectId, assetId })).saved; }
  async remove(projectId: string, assetId: string): Promise<void> { await this.request("DELETE", this.path(projectId, `/assets/${encodeURIComponent(assetId)}`)); }
  async setPrimaryPortrait(projectId: string, characterId: string, assetId: string | null): Promise<Character> {
    const result = await this.request<{ character: Character }>("PUT", this.path(projectId, `/characters/${encodeURIComponent(characterId)}/primary-portrait`), { assetId });
    return result.character;
  }
  async setCover(projectId: string, assetId: string | null): Promise<void> { await this.request("PUT", this.path(projectId, "/cover"), { assetId }); }
  async importImage(projectId: string, purpose: string, targetId: string | null): Promise<ImageAsset | null> {
    const file = await this.command<{ name: string; mimeType: string; contentBase64: string } | null>("illustration_pick_image");
    if (!file) return null;
    const payload = asRecord(await this.request("POST", this.path(projectId, "/assets"), { projectId, purpose, targetId, ...file, originStyleGroup: null, provenance: { imported: true, name: file.name } }));
    return (payload.asset ?? payload) as unknown as ImageAsset;
  }
  async sceneDraft(projectId: string, scene: Scene, userInstructions: string, characterIds: string[], expectedRevision: number): Promise<number> {
    // Retain the compatible wire field; the identified scene evidence is never updated here.
    const result = asRecord(await this.request("PUT", this.path(projectId, `/scenes/${encodeURIComponent(scene.id)}/draft`), { projectId, sceneId: scene.id, expectedRevision, description: userInstructions, characterIds, charactersConfirmed: true }));
    return Number(asRecord(result.draft ?? result).revision ?? expectedRevision + 1);
  }
  async place(projectId: string, sceneId: string, assetId: string, caption: string): Promise<void> {
    await this.request("POST", this.path(projectId, "/placements"), { projectId, sceneId, assetId, caption });
  }
}
