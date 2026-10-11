/**
 * The desktop and Android hosts deliberately use different platform
 * credential stores.  A migration package is therefore encrypted in the
 * WebView before it leaves the source device.  The package never contains a
 * desktop credential reference and the decrypted API keys are only passed to
 * modelCreate, which immediately persists them in the destination store.
 */
const DESKTOP_BUNDLE_KIND = "renovel-desktop-bundle";
export const DESKTOP_BUNDLE_VERSION = 1;
const DESKTOP_BUNDLE_ITERATIONS = 210_000;

export type DesktopBundleModel = {
  provider: string;
  modelId: string;
  displayName: string;
  protocol: "openai_chat_completions" | "openai_responses" | "anthropic_messages";
  baseUrl: string;
  temperature: number;
  maxTokens: number;
  timeout: number;
  retryDelaySeconds: number;
  reasoning?: "default" | "none" | "low" | "medium" | "high" | "xhigh" | "max";
  apiKey: string;
};

export type DesktopBundleTemplate = {
  name: string;
  content: string;
};

export type DesktopBundlePayload = {
  version: typeof DESKTOP_BUNDLE_VERSION;
  models: DesktopBundleModel[];
  templates: DesktopBundleTemplate[];
};

type EncryptedDesktopBundle = {
  kind: typeof DESKTOP_BUNDLE_KIND;
  version: typeof DESKTOP_BUNDLE_VERSION;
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
  const { subtle, random } = transferCrypto();
  const salt = random(new Uint8Array(16));
  const iv = random(new Uint8Array(12));
  const key = await transferKey(passphrase, salt);
  const plaintext = new TextEncoder().encode(JSON.stringify(payload));
  let ciphertext: Uint8Array;
  try {
    ciphertext = new Uint8Array(await subtle.encrypt({ name: "AES-GCM", iv }, key, plaintext));
  } finally {
    plaintext.fill(0);
  }
  const envelope: EncryptedDesktopBundle = {
    kind: DESKTOP_BUNDLE_KIND,
    version: DESKTOP_BUNDLE_VERSION,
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
  if (parsed.kind !== DESKTOP_BUNDLE_KIND || parsed.version !== DESKTOP_BUNDLE_VERSION || parsed.kdf !== "PBKDF2-SHA-256") {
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
  let payload: Partial<DesktopBundlePayload>;
  try {
    payload = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(plaintextBytes)) as Partial<DesktopBundlePayload>;
  } finally {
    plaintextBytes.fill(0);
  }
  if (payload.version !== DESKTOP_BUNDLE_VERSION || !Array.isArray(payload.models) || !Array.isArray(payload.templates)) {
    throw new Error("电脑配置包内容不完整");
  }
  return {
    version: DESKTOP_BUNDLE_VERSION,
    models: payload.models as DesktopBundleModel[],
    templates: payload.templates as DesktopBundleTemplate[],
  };
}
