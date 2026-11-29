/**
 * The desktop and Android hosts deliberately use different platform
 * credential stores.  A migration package is therefore encrypted in the
 * WebView before it leaves the source device.  The package never contains a
 * desktop credential reference and the decrypted API keys are only passed to
 * modelCreate, which immediately persists them in the destination store.
 */
const DESKTOP_BUNDLE_KIND = "renovel-desktop-bundle";
export const DESKTOP_BUNDLE_VERSION = 3;
export const VIDEO_BUNDLE_VERSION = 4;
export const VISION_BUNDLE_VERSION = 5;
const supportedVersions = [1, 2, DESKTOP_BUNDLE_VERSION, VIDEO_BUNDLE_VERSION, VISION_BUNDLE_VERSION];
const DESKTOP_BUNDLE_ITERATIONS = 210_000;

export type DesktopBundleModel = {
  // Required in v3 exports; absent only when reading older configuration packages.
  sourceId?: string;
  provider: string;
  modelId: string;
  displayName: string;
  protocol: "openai_chat_completions" | "openai_responses" | "anthropic_messages" | "openai_images" | "linseek_queue";
  modelKind?: "text" | "image" | "video";
  generationModelId?: string;
  editModelId?: string;
  editModelFollowsGeneration?: boolean;
  imageCapability?: Record<string, unknown>;
  baseUrl: string;
  temperature: number;
  maxTokens: number;
  timeout: number;
  retryDelaySeconds: number;
  reasoning?: "default" | "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "ultra";
  apiKey: string;
};

export type DesktopBundleTemplate = {
  sourceId?: string;
  name: string;
  content: string;
};

export type DesktopBundlePayload = {
  version: typeof DESKTOP_BUNDLE_VERSION | typeof VIDEO_BUNDLE_VERSION | typeof VISION_BUNDLE_VERSION;
  models: DesktopBundleModel[];
  templates: DesktopBundleTemplate[];
  defaults?: DesktopBundleDefaults;
};

const MODEL_DEFAULT_KINDS = {
  imageModelId: "image",
  videoModelId: "video",
  illustrationPromptModelId: "text",
  visionModelId: "text",
  summaryModelId: "text",
  rewriteModelId: "text",
} as const;
const TEMPLATE_DEFAULT_KEYS = ["illustrationPromptTemplateId", "videoPromptTemplateId", "summaryTemplateId", "rewriteTemplateId"] as const;
type ModelDefaultKey = keyof typeof MODEL_DEFAULT_KINDS;
type TemplateDefaultKey = typeof TEMPLATE_DEFAULT_KEYS[number];
// Only configured IDs are transferred. Omitted choices preserve the destination selection.
export type DesktopBundleDefaults = Partial<Record<ModelDefaultKey | TemplateDefaultKey, string>>;
export type ImportedBundleModel = { id: string; modelKind: "text" | "image" | "video" };

function bundleRecord(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

function sourceIds(items: unknown[], required: boolean, label: string): Map<string, Record<string, unknown>> {
  const result = new Map<string, Record<string, unknown>>();
  for (const item of items) {
    const row = bundleRecord(item);
    const sourceId = typeof row.sourceId === "string" ? row.sourceId.trim() : "";
    if (required && !sourceId) throw new Error(`配置包中的${label}缺少来源 ID`);
    if (!sourceId) continue;
    if (result.has(sourceId)) throw new Error(`配置包中的${label}来源 ID 重复，无法确定默认选择`);
    result.set(sourceId, row);
  }
  return result;
}

function bundleModelKind(model: Record<string, unknown>): "text" | "image" | "video" {
  if (model.protocol === "linseek_queue" || model.provider === "linseek_video") return "video";
  return model.protocol === "openai_images" || model.provider === "custom_image" ? "image" : "text";
}

function validatedPayload(value: unknown, envelopeVersion: number): DesktopBundlePayload {
  const payload = bundleRecord(value);
  if (!supportedVersions.includes(envelopeVersion) || payload.version !== envelopeVersion || !Array.isArray(payload.models) || !Array.isArray(payload.templates)) {
    throw new Error("电脑配置包内容或版本不完整");
  }
  const current = envelopeVersion >= DESKTOP_BUNDLE_VERSION;
  const models = sourceIds(payload.models, current, "模型");
  const templates = sourceIds(payload.templates, current, "模板");
  for (const item of payload.models) {
    const model = bundleRecord(item);
    if (typeof model.modelId !== "string" || !model.modelId.trim() || typeof model.provider !== "string" || !model.provider.trim()) throw new Error("电脑配置包包含无效模型");
    if (!["openai_chat_completions", "openai_responses", "anthropic_messages", "openai_images", "linseek_queue"].includes(String(model.protocol))) throw new Error("电脑配置包包含不支持的模型协议");
    if (bundleModelKind(model) === "video" && (envelopeVersion < VIDEO_BUNDLE_VERSION || model.provider !== "linseek_video" || model.protocol !== "linseek_queue")) {
      throw new Error("配置包的视频模型协议或版本不匹配");
    }
    if (current && model.modelKind !== undefined && model.modelKind !== bundleModelKind(model)) throw new Error("电脑配置包中的模型类型与协议不一致");
  }
  let defaults: DesktopBundleDefaults | undefined;
  if (payload.defaults !== undefined) {
    if (!current || !payload.defaults || typeof payload.defaults !== "object" || Array.isArray(payload.defaults)) throw new Error("配置包的默认选择格式或版本不受支持");
    defaults = {};
    for (const [key, value] of Object.entries(payload.defaults)) {
      if (typeof value !== "string" || !value.trim()) throw new Error("配置包包含无效的默认选择 ID");
      const sourceId = value.trim();
      if ((key === "videoModelId" || key === "videoPromptTemplateId") && envelopeVersion < VIDEO_BUNDLE_VERSION) {
        throw new Error("配置包的视频默认设置版本不匹配");
      }
      if (key === "visionModelId" && envelopeVersion < VISION_BUNDLE_VERSION) throw new Error("配置包的识图默认设置版本不匹配");
      if (Object.hasOwn(MODEL_DEFAULT_KINDS, key)) {
        const model = models.get(sourceId);
        if (!model) throw new Error("配置包的默认模型未包含在导出模型中，无法迁移");
        if (bundleModelKind(model) !== MODEL_DEFAULT_KINDS[key as ModelDefaultKey]) throw new Error("配置包的默认模型类型不匹配：生图默认需图像模型，其余默认需文本模型");
      } else if ((TEMPLATE_DEFAULT_KEYS as readonly string[]).includes(key)) {
        if (!templates.has(sourceId)) throw new Error("配置包的默认模板未包含在导出模板中，无法迁移");
      } else throw new Error("配置包包含不支持的默认选择，请升级后再导入");
      defaults[key as keyof DesktopBundleDefaults] = sourceId;
    }
  }
  const version = envelopeVersion < DESKTOP_BUNDLE_VERSION ? DESKTOP_BUNDLE_VERSION : envelopeVersion as DesktopBundlePayload["version"];
  return { version, models: payload.models as DesktopBundleModel[], templates: payload.templates as DesktopBundleTemplate[], ...(defaults === undefined ? {} : { defaults }) };
}

/** Resolve only resources imported by this operation; never guess from a display name or target UUID. */
export function resolveDesktopBundleDefaults(payload: DesktopBundlePayload, models: ReadonlyMap<string, ImportedBundleModel>, templates: ReadonlyMap<string, string>): DesktopBundleDefaults {
  const defaults: DesktopBundleDefaults = {};
  for (const [key, sourceId] of Object.entries(payload.defaults ?? {})) {
    if (Object.hasOwn(MODEL_DEFAULT_KINDS, key)) {
      const model = models.get(sourceId);
      if (!model?.id || model.modelKind !== MODEL_DEFAULT_KINDS[key as ModelDefaultKey]) throw new Error("默认模型未成功导入或类型不匹配，原默认选择保持不变");
      defaults[key as ModelDefaultKey] = model.id;
    } else {
      const templateId = templates.get(sourceId);
      if (!templateId) throw new Error("默认模板未成功导入，原默认选择保持不变");
      defaults[key as TemplateDefaultKey] = templateId;
    }
  }
  return defaults;
}

type EncryptedDesktopBundle = {
  kind: typeof DESKTOP_BUNDLE_KIND;
  version: number;
  kdf: "PBKDF2-SHA-256";
  iterations: number;
  salt: string;
  iv: string;
  ciphertext: string;
};

function transferBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunkSize = 0x8000;
  for (let offset = 0; offset < bytes.length; offset += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunkSize));
  }
  return globalThis.btoa(binary);
}
function transferBytes(value: string): Uint8Array {
  const binary = globalThis.atob(value);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) bytes[index] = binary.charCodeAt(index);
  return bytes;
}

function transferCrypto(): { subtle: SubtleCrypto; random: (bytes: Uint8Array) => Uint8Array } {
  const cryptoApi = globalThis.crypto;
  if (!cryptoApi?.subtle || typeof cryptoApi.getRandomValues !== "function") {
    throw new Error("当前运行时不支持加密配置迁移");
  }
  return {
    subtle: cryptoApi.subtle,
    random: (bytes) => cryptoApi.getRandomValues(bytes),
  };
}

async function transferKey(passphrase: string, salt: Uint8Array): Promise<CryptoKey> {
  const { subtle } = transferCrypto();
  const material = await subtle.importKey(
    "raw",
    new TextEncoder().encode(passphrase),
    "PBKDF2",
    false,
    ["deriveKey"],
  );
  return subtle.deriveKey(
    { name: "PBKDF2", salt, iterations: DESKTOP_BUNDLE_ITERATIONS, hash: "SHA-256" },
    material,
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"],
  );
}

export async function encryptDesktopBundle(payload: DesktopBundlePayload, passphrase: string): Promise<Uint8Array> {
  const validated = validatedPayload(payload, payload.version);
  const { subtle, random } = transferCrypto();
  const salt = random(new Uint8Array(16));
  const iv = random(new Uint8Array(12));
  const key = await transferKey(passphrase, salt);
  const plaintext = new TextEncoder().encode(JSON.stringify(validated));
  let ciphertext: Uint8Array;
  try {
    ciphertext = new Uint8Array(await subtle.encrypt({ name: "AES-GCM", iv }, key, plaintext));
  } finally {
    plaintext.fill(0);
  }
  const envelope: EncryptedDesktopBundle = {
    kind: DESKTOP_BUNDLE_KIND,
    version: validated.version,
    kdf: "PBKDF2-SHA-256",
    iterations: DESKTOP_BUNDLE_ITERATIONS,
    salt: transferBase64(salt),
    iv: transferBase64(iv),
    ciphertext: transferBase64(ciphertext),
  };
  return new TextEncoder().encode(JSON.stringify(envelope));
}

export async function decryptDesktopBundle(bytes: Uint8Array, passphrase: string): Promise<DesktopBundlePayload> {
  const parsed = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes)) as Partial<EncryptedDesktopBundle>;
  if (parsed.kind !== DESKTOP_BUNDLE_KIND || !supportedVersions.includes(parsed.version ?? 0) || parsed.kdf !== "PBKDF2-SHA-256") {
    throw new Error("不是有效的 RENovel 电脑配置包");
  }
  if (parsed.iterations !== DESKTOP_BUNDLE_ITERATIONS || !parsed.salt || !parsed.iv || !parsed.ciphertext) {
    throw new Error("电脑配置包版本或加密参数不受支持");
  }
  const { subtle } = transferCrypto();
  const salt = transferBytes(parsed.salt);
  const iv = transferBytes(parsed.iv);
  const key = await transferKey(passphrase, salt);
  let plaintext: ArrayBuffer;
  try {
    plaintext = await subtle.decrypt({ name: "AES-GCM", iv }, key, transferBytes(parsed.ciphertext));
  } catch {
    throw new Error("配置包密码错误或文件已损坏");
  }
  const plaintextBytes = new Uint8Array(plaintext);
  let payload: unknown;
  try {
    payload = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(plaintextBytes));
  } finally {
    plaintextBytes.fill(0);
  }
  return validatedPayload(payload, parsed.version!);
}
