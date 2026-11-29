import { asRecord } from "./client";
import { normalizeReasoningSelection, type ModelProtocol, type ReasoningSelection } from "../model-capabilities";

export interface ImageCapabilityMetadata extends Record<string, unknown> {
  modelId?: string;
  generationModelId?: string | null;
  editModelId?: string | null;
}
export interface RemoteImageModel { id: string; group?: string; imageCapability?: ImageCapabilityMetadata | null }
export type PromptCacheCapability = "disabled" | "ai2api_codex" | "ai2api_grok_cli" | "openai_native";
export type PromptCacheLayout = "legacy" | "stable_system_v2";
export interface ImageModelForm {
  name: string; baseUrl: string; apiKey: string; generationModelId: string; editModelId: string; timeout: number;
  editModelFollowsGeneration?: boolean; credentialRef?: string;
}
export interface ModelForm extends ImageModelForm {
  provider: string; protocol: ModelProtocol; model: string; temperature: number; maxTokens: number;
  retryDelaySeconds: number; reasoning: ReasoningSelection; editModelFollowsGeneration: boolean;
  promptCacheCapability: PromptCacheCapability; promptCacheLayout: PromptCacheLayout; promptCacheScopeId: string;
}
export const MODEL_PROVIDERS = [
  { id: "custom", label: "Custom (OpenAI Compatible)" },
  { id: "anthropic", label: "Custom (Anthropic Compatible)" },
  { id: "ollama", label: "Ollama (Local)" },
  { id: "custom_image", label: "Custom (OpenAI Image Compatible)" },
  { id: "linseek_video", label: "LinSeek 视频" },
];
export function isImageModel(value: Record<string, unknown>): boolean {
  return value.provider === "custom_image" || value.protocol === "openai_images" || value.modelKind === "image";
}
export function newModelForm(provider = "custom_image"): ModelForm {
  if (provider === "linseek_video") {
    return { ...newModelForm("custom"), provider, protocol: "linseek_queue", model: "minimax-h3", baseUrl: "https://www.linseekai.com/v1" };
  }
  return { name: "", provider, protocol: provider === "custom_image" ? "openai_images" : provider === "anthropic" ? "anthropic_messages" : "openai_chat_completions",
    baseUrl: provider === "ollama" ? "http://localhost:11434" : "", apiKey: "", model: "", generationModelId: "", editModelId: "",
    editModelFollowsGeneration: true, timeout: 300, temperature: 0.7, maxTokens: 128000, retryDelaySeconds: 5, reasoning: "default",
    promptCacheCapability: "disabled", promptCacheLayout: "legacy", promptCacheScopeId: "" };
}
export function modelFormFromRecord(value: Record<string, unknown>): ModelForm {
  const image = isImageModel(value), provider = image ? "custom_image" : String(value.provider || "custom");
  const initial = newModelForm(provider);
  const config = parseConfig(value.configJson ?? value.config_json);
  const generationModelId = String(value.generationModelId ?? value.model ?? ""), editModelId = String(value.editModelId ?? "");
  const explicitFollow = value.editModelFollowsGeneration;
  const promptCacheCapability = normalizePromptCacheCapability(value.promptCacheCapability ?? value.prompt_cache_capability ?? config.promptCacheCapability ?? config.prompt_cache_capability);
  const promptCacheLayout = normalizePromptCacheLayout(value.promptCacheLayout ?? value.prompt_cache_layout ?? config.promptCacheLayout ?? config.prompt_cache_layout);
  return { ...initial, name: String(value.name ?? value.displayName ?? ""), apiKey: "", baseUrl: String(value.baseUrl ?? initial.baseUrl),
    protocol: (value.protocol ?? initial.protocol) as ModelProtocol, credentialRef: String(value.credentialRef ?? ""),
    model: String(value.model ?? ""), generationModelId, editModelId,
    editModelFollowsGeneration: generationModelId !== "" && explicitFollow !== false && (generationModelId === editModelId || (explicitFollow === true && followingEditId(generationModelId, storedImageCapability(value)) === editModelId)),
    temperature: Number(value.temperature ?? initial.temperature), maxTokens: Number(value.maxTokens ?? initial.maxTokens), timeout: Number(value.timeout ?? initial.timeout),
    retryDelaySeconds: Number(value.retryDelaySeconds ?? initial.retryDelaySeconds), reasoning: normalizeReasoningSelection(value.reasoning),
    promptCacheCapability, promptCacheLayout,
    promptCacheScopeId: String(value.promptCacheScopeId ?? value.prompt_cache_scope_id ?? config.promptCacheScopeId ?? config.prompt_cache_scope_id ?? "").trim() };
}

function parseConfig(value: unknown): Record<string, unknown> {
  if (typeof value !== "string") return asRecord(value);
  try { return asRecord(JSON.parse(value)); } catch { return {}; }
}
function normalizePromptCacheCapability(value: unknown): PromptCacheCapability {
  return value === "ai2api_codex" || value === "ai2api_grok_cli" || value === "openai_native" ? value : "disabled";
}
function normalizePromptCacheLayout(value: unknown): PromptCacheLayout {
  return value === "stable_system_v2" ? value : "legacy";
}
function followingEditId(id: string, capability?: ImageCapabilityMetadata | null): string {
  // Reviewed generation-only models have no edit endpoint to auto-fill. Keep
  // generic gateway metadata and explicitly independent IDs user-controlled.
  return capabilityMatchesModel(capability, id) && asRecord(capability?.profile).model && capability?.editModelId === null && capability.maxReferences === 0 ? "" : id;
}
export function changeGenerationBinding(form: ModelForm, id: string, capability?: ImageCapabilityMetadata | null): ModelForm {
  return { ...form, generationModelId: id, ...(form.editModelFollowsGeneration ? { editModelId: followingEditId(id, capability) } : {}) };
}
export function changeEditBinding(form: ModelForm, id: string): ModelForm {
  return { ...form, editModelId: id, editModelFollowsGeneration: false };
}
export function followGenerationBinding(form: ModelForm, capability?: ImageCapabilityMetadata | null): ModelForm {
  return { ...form, editModelId: followingEditId(form.generationModelId, capability), editModelFollowsGeneration: true };
}
export function matchingImageCapability(form: ImageModelForm, candidates: RemoteImageModel[], saved: ImageCapabilityMetadata | null): ImageCapabilityMetadata | null {
  const capabilities = [...candidates.filter(item => item.id === form.generationModelId).map(item => item.imageCapability), saved];
  // Output evidence belongs to the selected model. Endpoint IDs remain user
  // choices; the provider resolves separate edit limits without rewriting them.
  return capabilities.find(capability => capabilityMatchesModel(capability, form.generationModelId)) ?? null;
}
function capabilityMatchesModel(capability: ImageCapabilityMetadata | null | undefined, modelId: string): boolean {
  if (!capability || !modelId) return false;
  return typeof capability.modelId === "string" ? capability.modelId === modelId : capability.generationModelId === modelId;
}
export function storedImageCapability(value: unknown): ImageCapabilityMetadata | null {
  const record = asRecord(value);
  let config = asRecord(record.config);
  if (typeof record.configJson === "string") {
    try { config = asRecord(JSON.parse(record.configJson)); } catch { /* Invalid saved metadata must be refreshed from the provider. */ }
  }
  const capability = record.imageCapability ?? config.imageCapability;
  return capability && typeof capability === "object" && !Array.isArray(capability) ? capability as ImageCapabilityMetadata : null;
}
export function imageModelConfig(form: ImageModelForm, savedId: string, imageCapability: ImageCapabilityMetadata | null): Record<string, unknown> {
  return { name: form.name, baseUrl: form.baseUrl, apiKey: form.apiKey, timeout: form.timeout,
    generationModelId: form.generationModelId, editModelId: form.editModelId,
    ...(typeof form.editModelFollowsGeneration === "boolean" ? { editModelFollowsGeneration: form.editModelFollowsGeneration } : {}),
    ...(savedId ? { id: savedId, credentialRef: form.credentialRef } : {}), imageCapability,
    provider: "custom_image", protocol: "openai_images", modelKind: "image", model: form.generationModelId };
}
export function remoteGenerationChoice(id: string, models: RemoteImageModel[]): { imageCapability: ImageCapabilityMetadata | null; editModelId?: string } {
  const capability = models.find(model => model.id === id)?.imageCapability ?? null;
  return { imageCapability: capabilityMatchesModel(capability, id) ? capability : null, editModelId: followingEditId(id, capability) };
}
export function modelConfig(form: ModelForm, savedId: string, imageCapability: ImageCapabilityMetadata | null): Record<string, unknown> {
  if (form.provider === "linseek_video") return {
    name: form.name, provider: form.provider, protocol: form.protocol, modelKind: "video", model: "minimax-h3",
    baseUrl: form.baseUrl, apiKey: form.apiKey, ...(savedId ? { id: savedId, credentialRef: form.credentialRef } : {}),
  };
  if (form.provider === "custom_image") return imageModelConfig(form, savedId, imageCapability);
  return { name: form.name, provider: form.provider, protocol: form.protocol, modelKind: "text", model: form.model,
    baseUrl: form.baseUrl, apiKey: form.apiKey, temperature: form.temperature, maxTokens: form.maxTokens,
    timeout: form.timeout, retryDelaySeconds: form.retryDelaySeconds, reasoning: form.reasoning,
    ...(savedId ? { id: savedId, credentialRef: form.credentialRef } : {}) };
}
