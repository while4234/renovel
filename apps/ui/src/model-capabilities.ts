export type ModelProtocol = "openai_chat_completions" | "openai_responses" | "anthropic_messages" | "openai_images" | "linseek_queue";

export type ReasoningSelection = "default" | "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "ultra";

export type ThinkingMode = "locked_default" | "optional" | "always_on" | "adaptive";

export type ModelCapability = {
  profileId: string;
  displayName: string;
  verified: boolean;
  evidence: string;
  thinkingMode: ThinkingMode;
  reasoningSupported: boolean;
  reasoningOptions: ReasoningSelection[];
  defaultReasoning: ReasoningSelection;
  reasoning: ReasoningSelection;
  reasoningHint?: string;
};

const defaultCapability = (): ModelCapability => ({
  profileId: "unknown.conservative",
  displayName: "自定义模型（能力未验证）",
  verified: false,
  evidence: "unknown",
  thinkingMode: "locked_default",
  reasoningSupported: false,
  reasoningOptions: ["default"],
  defaultReasoning: "default",
  reasoning: "default",
    reasoningHint: undefined,
});

function normalizeModelToken(value: string): string {
  return value.trim().toLowerCase().replace(/[\s_/]+/g, "-");
}

function hasUnstableSuffix(modelId: string): boolean {
  return ["-preview", ":preview", "-beta", ":beta", "-experimental"].some((suffix) => modelId.endsWith(suffix));
}

function containsKeyword(modelId: string, keyword: string): boolean {
  const start = modelId.indexOf(keyword);
  if (start < 0) return false;
  const end = start + keyword.length;
  const isBoundary = (value: string | undefined) => !value || !/[a-z0-9]/i.test(value);
  return isBoundary(modelId[start - 1]) && isBoundary(modelId[end]);
}

function familyCapability(
  profileId: string,
  displayName: string,
  options: ReasoningSelection[],
  defaultReasoning: ReasoningSelection,
  thinkingMode: ThinkingMode,
  keywords: string[],
  modelId: string,
  excludedKeywords: string[] = [],
  reasoningHint?: string,
): ModelCapability | null {
  if (!keywords.some((keyword) => containsKeyword(modelId, keyword))) return null;
  if (excludedKeywords.some((keyword) => containsKeyword(modelId, keyword))) return null;
  const reasoningOptions = ["default", ...options] as ReasoningSelection[];
  return {
    profileId,
    displayName,
    verified: false,
    evidence: "manually_declared",
    thinkingMode,
    reasoningSupported: options.length > 0,
    reasoningOptions,
    defaultReasoning,
    reasoning: "default",
    reasoningHint,
  };
}

/** Infer a conservative capability for an unsaved model form. */
export function inferModelCapability(provider: string, modelIdValue: string, _protocol: ModelProtocol): ModelCapability {
  if (_protocol === "openai_images" || _protocol === "linseek_queue" || provider === "custom_image") return defaultCapability();
  const modelId = normalizeModelToken(modelIdValue);
  const providerName = normalizeModelToken(provider);
  if (!modelId || hasUnstableSuffix(modelId)) return defaultCapability();
  const hintedModelId = providerName.includes("kimi") && modelId === "k3"
    ? "kimi-k3"
    : providerName.includes("deepseek") && modelId === "v4"
      ? "deepseek-v4"
      : modelId;

  const candidates: Array<ModelCapability | null> = [
    familyCapability(
      "family.mimo-v2-reasoning",
      "MiMo V2 系列思考模型（兼容中转）",
      ["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"],
      "default",
      "optional",
      ["mimo-v2.6", "mimo-v2-6", "mimo-v2,6", "mimo-v2.5", "mimo-v2-5", "mimo-v2,5"],
      hintedModelId,
      ["mimo-v2.5-asr", "mimo-v2.5-tts", "mimo-v2-5-asr", "mimo-v2-5-tts", "mimo-v2,5-asr", "mimo-v2,5-tts"],
      "MiMo 当前除“关闭思考”外均为启用思考；minimal 映射为 low，xhigh/max/ultra 映射为 high，档位强度暂不区分。",
    ),
    familyCapability("family.grok-4.7-build-fast-reasoning", "Grok 4.7 Fast 思考模型", ["low", "medium", "high", "xhigh"], "high", "optional", ["grok-4.7-build-fast", "grok-4.7-fast"], hintedModelId),
    familyCapability("family.grok-4.7-reasoning", "Grok 4.7 思考模型", ["low", "medium", "high", "xhigh"], "high", "optional", ["grok-4.7"], hintedModelId),
    familyCapability("family.grok-4.6-reasoning", "Grok 4.6 思考模型", ["low", "medium", "high", "xhigh"], "high", "optional", ["grok-4.6"], hintedModelId),
    familyCapability("family.grok-4.5-reasoning", "Grok 4.5 思考模型", ["low", "medium", "high"], "high", "optional", ["grok-4.5"], hintedModelId),
    familyCapability("family.grok-4.3-reasoning", "Grok 4.3 思考模型", ["none", "low", "medium", "high"], "low", "optional", ["grok-4.3"], hintedModelId),
    familyCapability("family.grok-4.20-multi-agent", "Grok 4.20 多智能体", ["low", "medium", "high", "xhigh"], "high", "optional", ["grok-4.20-multi-agent"], hintedModelId),
    familyCapability("family.grok-3-mini-reasoning", "Grok 3 Mini 思考模型", ["low", "high"], "high", "optional", ["grok-3-mini"], hintedModelId),
    familyCapability("family.grok-4.20-reasoning-fixed", "Grok 4.20 Reasoning（固定思考）", [], "default", "always_on", ["grok-4.20-0309-reasoning"], hintedModelId),
    familyCapability("family.grok-4.20-non-reasoning", "Grok 4.20 Non-Reasoning", [], "none", "locked_default", ["grok-4.20-0309-non-reasoning"], hintedModelId),
    familyCapability("family.grok-build-fixed", "Grok Build 0.1（固定思考）", [], "default", "always_on", ["grok-build", "grok-code-fast"], hintedModelId),
    familyCapability("family.claude-opus-reasoning", "Claude Opus 思考模型", ["low", "medium", "high", "xhigh", "max"], "medium", "adaptive", ["claude-opus"], hintedModelId),
    familyCapability("family.deepseek-reasoning", "DeepSeek 思考模型", ["none", "low", "high", "max"], "high", "optional", ["deepseek-v4", "deepseek-flash", "deepseek-reasoner", "deepseek-r1"], hintedModelId),
    familyCapability("family.kimi-k3-reasoning", "Kimi K3 思考模型", ["low", "high", "max"], "max", "always_on", ["kimi-k3"], hintedModelId),
    familyCapability("family.glm-reasoning", "GLM 思考模型", ["none", "low", "medium", "high", "max"], "medium", "optional", ["glm-4.5", "glm-4.6", "glm-5", "chatglm"], hintedModelId),
    familyCapability("family.qwen-reasoning", "Qwen 思考模型", ["none", "low", "medium", "high", "max"], "medium", "optional", ["qwen3", "qwen-3", "qwen-plus-thinking", "qwen-turbo-thinking"], hintedModelId),
    familyCapability("family.gemini-reasoning", "Gemini 思考模型", ["none", "low", "medium", "high", "max"], "medium", "optional", ["gemini"], hintedModelId),
    familyCapability("family.gpt-reasoning", "GPT 思考模型", ["none", "low", "medium", "high", "xhigh", "max"], "medium", "optional", ["gpt-5", "gpt-6", "o1", "o3", "o4", "codex"], hintedModelId),
  ];
  // Provider names are intentionally not used as a whitelist. AI2API, LOVE,
  // GCLI and custom OpenAI-compatible gateways can expose the same model
  // family under different labels.
  return candidates.find((candidate): candidate is ModelCapability => candidate !== null) ?? defaultCapability();
}

export function normalizeReasoningSelection(value: unknown): ReasoningSelection {
  const normalized = typeof value === "string" ? value.trim().toLowerCase().replace(/[- ]/g, "_") : "";
  if (["none", "off", "disabled"].includes(normalized)) return "none";
  if (["minimal", "minimum"].includes(normalized)) return "minimal";
  if (normalized === "low") return "low";
  if (["medium", "balanced"].includes(normalized)) return "medium";
  if (normalized === "high") return "high";
  if (["xhigh", "extra_high"].includes(normalized)) return "xhigh";
  if (["max", "maximum"].includes(normalized)) return "max";
  if (["ultra", "ultrahigh", "ultra_high"].includes(normalized)) return "ultra";
  return "default";
}

function record(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

/** Merge server evidence with local keyword inference for a model row. */
export function normalizeServerCapability(raw: unknown, fallback: ModelCapability): ModelCapability {
  const value = record(raw);
  const rawOptions = Array.isArray(value.reasoningOptions) ? value.reasoningOptions.map(normalizeReasoningSelection).filter((item, index, all) => all.indexOf(item) === index) : [];
  const reasoningOptions = rawOptions.length ? rawOptions : fallback.reasoningOptions;
  const reasoningSupported = typeof value.reasoningSupported === "boolean" ? value.reasoningSupported : reasoningOptions.some((item) => item !== "default");
  const defaultReasoning = normalizeReasoningSelection(value.defaultReasoning ?? fallback.defaultReasoning);
  const reasoning = normalizeReasoningSelection(value.reasoning ?? fallback.reasoning);
  return {
    profileId: typeof value.profileId === "string" ? value.profileId : fallback.profileId,
    displayName: typeof value.displayName === "string" ? value.displayName : fallback.displayName,
    verified: typeof value.verified === "boolean" ? value.verified : fallback.verified,
    evidence: typeof value.evidence === "string" ? value.evidence : fallback.evidence,
    thinkingMode: typeof value.thinkingMode === "string" ? value.thinkingMode as ThinkingMode : fallback.thinkingMode,
    reasoningSupported,
    reasoningOptions,
    defaultReasoning,
    reasoning: reasoningOptions.includes(reasoning) ? reasoning : "default",
    reasoningHint: typeof value.reasoningHint === "string" ? value.reasoningHint : fallback.reasoningHint,
  };
}

export const reasoningLabels: Record<ReasoningSelection, string> = {
  default: "默认（由模型决定）",
  none: "关闭思考",
  minimal: "最小",
  low: "低",
  medium: "中",
  high: "高",
  xhigh: "超高",
  max: "最大",
  ultra: "极高",
};
