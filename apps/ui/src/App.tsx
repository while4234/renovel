import { useEffect, useRef, useState, type ChangeEvent, type ReactNode } from "react";
import type { RuntimeResponse, SceneCandidateResponse, SummaryChapterResponse, SummaryRunResponse } from "@renovel/contracts";
import { Button, Card, EmptyState, ErrorState, LoadingState, Modal, SegmentedControl, StatusBadge, TextField, Tooltip } from "./components/ui";
import { Workbench } from "./workbench";
import { ProjectCatalog } from "./project-catalog";
import { WizardSplit } from "./wizard-split";
import { TemplateDocumentEditor, type TemplateDocumentState } from "./template-editor";
import { NovelWorkbench } from "./workbench-frontend";
import { appFetch, isAndroidRuntime, isNativeRuntime, listenMobileLifecycle, listenNativeClose, loadNativeCredential, mobileCreateDocument, mobilePickDocument, mobileWriteDocument, nativeInvoke, persistNativeCredential, removeNativeCredential } from "./native";
import { sourceUploadHeaders } from "./source-upload";
import { createWebRequestLoader } from "./web-request-loader";
import { inferModelCapability, normalizeReasoningSelection, normalizeServerCapability, reasoningLabels, type ModelCapability, type ModelProtocol, type ReasoningSelection } from "./model-capabilities";
import { isLocalHttpProviderUrl, normalizeProviderBaseUrl } from "./provider-url";
import { createRequestId } from "./request-id";

declare global {
  interface Window { __RENOVEL_CSRF_TOKEN__?: string | null }
}

type ConnectionState = "connecting" | "connected" | "unavailable";
type Theme = "light" | "dark" | "system";
type Page = "overview" | "projects" | "models" | "templates" | "settings";
type Model = {
  id: string;
  displayName: string;
  provider: string;
  protocol: ModelProtocol;
  modelId: string;
  revision: number;
  baseUrl: string;
  retryDelaySeconds: number;
  allowInsecureHttp: boolean;
  apiKeyMasked: string;
  hasApiKey: boolean;
  credentialRef?: string;
  isDefault: boolean;
  reasoning: ReasoningSelection;
  capability: ModelCapability;
  promptCacheCapability: "disabled" | "ai2api_codex" | "ai2api_grok_cli" | "openai_native";
  promptCacheLayout: "legacy" | "stable_system_v2";
  promptCacheScopeId?: string;
  status?: "untested" | "testing" | "online" | "offline";
};
type Template = {
  id: string;
  name: string;
  currentRevision: number;
  version?: string;
  summary?: string;
  fieldStatus?: Array<{ name: string; status: "present" | "missing" | "unknown" }>;
  externalId?: string | null;
};
type WizardDraft = {
  id: string; step: number; projectName: string; parsedTitle: string | null; parsedAuthor: string | null; detectedEncoding: string | null; sourceId: string | null; sourceRevision: number | null;
  splitRevision: number | null; modelId: string | null; summaryModelId: string | null; rewriteModelId: string | null;
  templateId: string | null; templateRevision: number | null; summaryTemplateId: string | null; summaryTemplateRevision: number | null; rewriteTemplateId: string | null; rewriteTemplateRevision: number | null;
  mode: "semi_automatic" | "automatic"; autoRetryCount: number; concurrency: number; targetCharacters: number; minSceneExpansionCharacters: number; maxSceneExpansionCharacters: number; rewriteAllocationMode: "proportional" | "model"; idempotencyKey: string;
  createdAt: number; updatedAt: number; revision: number;
};
type ProjectSnapshotData = { id: string; sourceId: string; sourceRevision: number; splitRevision: number; configJson?: string };
type ProjectSettings = { id: string; projectId: string; revision: number; baseJson: string; aiJson: string; strategyJson: string; configJson: string; updatedAt: number };
type SettingsImpactPreview = { projectId: string; currentRevision: number; expectedRevision: number; changedFields: string[]; impacts: { kind: string; affectedChapters: number; affectedResults: number; reason: string }[]; lock: { kind: string; reason: string; affectedChapters: number } | null; canSave: boolean };
type SummaryResult = { run: SummaryRunResponse; chapters: SummaryChapterResponse[]; warnings: { chapterId: string; warning: string; estimatedChars: number; budgetChars: number }[] };
type SceneAnchorOverride = { categoryId: string; startParagraphId: string; endParagraphId: string; startQuote: string; endQuote: string };

const navigation = [
  { id: "overview", label: "概览", icon: "⌂" }, { id: "projects", label: "项目", icon: "▣" },
  { id: "models", label: "模型", icon: "◎" }, { id: "templates", label: "模板", icon: "◇" }, { id: "settings", label: "设置", icon: "⚙" },
] as const;
const wizardSteps = ["导入原文", "拆分预览", "解析信息", "模型与目标", "模板", "最终确认"];
const newId = (): string => createRequestId();

let csrfToken: string | null = null;
type AuthStatus = { initialized: boolean; authenticated: boolean; csrfToken?: string | null };

function setCsrfToken(value: string | null) {
  csrfToken = value;
  window.__RENOVEL_CSRF_TOKEN__ = value;
}

async function authFetch(url: string, init: RequestInit = {}): Promise<Response> {
  const headers = new Headers(init.headers);
  if (init.body && !headers.has("content-type") && !(init.body instanceof ArrayBuffer)) headers.set("content-type", "application/json");
  if (init.method && !["GET", "HEAD", "OPTIONS"].includes(init.method.toUpperCase()) && csrfToken) headers.set("x-csrf-token", csrfToken);
  const requestToken = csrfToken;
  const response = await appFetch(url, { ...init, headers, credentials: "include" });
  if (!isNativeRuntime() && response.status === 401 && !url.startsWith("/api/auth/") && requestToken === csrfToken) {
    setCsrfToken(null);
    window.dispatchEvent(new Event("renovel-session-expired"));
  }
  return response;
}

function readTheme(): Theme {
  if (typeof window === "undefined") return "system";
  const stored = window.localStorage.getItem("renovel-theme");
  return stored === "light" || stored === "dark" || stored === "system" ? stored : "system";
}
function defaultDraft(id = newId()): WizardDraft {
  return { id, step: 1, projectName: "", parsedTitle: null, parsedAuthor: null, detectedEncoding: null, sourceId: null, sourceRevision: null, splitRevision: null, modelId: null, summaryModelId: null, rewriteModelId: null, templateId: null, templateRevision: null, summaryTemplateId: null, summaryTemplateRevision: null, rewriteTemplateId: null, rewriteTemplateRevision: null, mode: "semi_automatic", autoRetryCount: 3, concurrency: 4, targetCharacters: 1000, minSceneExpansionCharacters: 150, maxSceneExpansionCharacters: 0, rewriteAllocationMode: "proportional", idempotencyKey: "", createdAt: 0, updatedAt: 0, revision: 0 };
}
function normalizeRewriteAllocationMode(value: unknown): WizardDraft["rewriteAllocationMode"] {
  return value === "model" ? "model" : "proportional";
}
function normalizeProcessingMode(value: unknown): WizardDraft["mode"] {
  return value === "automatic" || value === "auto" ? "automatic" : "semi_automatic";
}
async function readJson<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await authFetch(url, init);
  if (response.status === 204) return {} as T;
  const payload = await response.json().catch(() => {
    if (!isNativeRuntime() && response.ok) throw Object.assign(new Error("服务器响应传输不完整，请重试。"), { code: "INCOMPLETE_RESPONSE" });
    return {};
  });
  if (typeof payload.csrfToken === "string") setCsrfToken(payload.csrfToken);
  if (!response.ok) throw Object.assign(new Error(!isNativeRuntime() && response.status === 401 && !url.startsWith("/api/auth/") ? "登录已过期，请重新登录后重试，当前填写的配置会保留。" : payload.error ?? payload.message ?? `请求失败 (${response.status})`), { status: response.status });
  return payload as T;
}
const loadWebJson = createWebRequestLoader(readJson);
function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  return isNativeRuntime() ? readJson<T>(url, init) : loadWebJson<T>(url, init);
}

type RawModel = Record<string, unknown>;
type RawTemplate = Record<string, unknown>;

function readRecord(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

function readString(record: Record<string, unknown>, ...keys: string[]): string {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === "string" && value.trim()) return value;
  }
  return "";
}

function readNumber(record: Record<string, unknown>, ...keys: string[]): number {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === "number" && Number.isFinite(value)) return value;
  }
  return 0;
}

function parseConfig(config: unknown): Record<string, unknown> {
  if (typeof config !== "string") return readRecord(config);
  try { return readRecord(JSON.parse(config)); } catch { return {}; }
}

function normalizeModelProtocol(value: unknown, provider: unknown): ModelProtocol {
  const protocol = typeof value === "string" ? value.trim().toLowerCase().replace(/-/g, "_") : "";
  if (protocol === "anthropic_messages" || protocol === "anthropic") return "anthropic_messages";
  if (protocol === "openai_responses" || protocol === "responses") return "openai_responses";
  if (protocol === "openai_chat_completions" || protocol === "chat_completions") return "openai_chat_completions";
  const providerName = typeof provider === "string" ? provider.trim().toLowerCase().replace(/-/g, "_") : "";
  if (providerName === "anthropic" || providerName === "anthropic_messages") return "anthropic_messages";
  if (providerName === "openai_responses" || providerName === "responses") return "openai_responses";
  return "openai_chat_completions";
}

function normalizeModel(raw: RawModel): Model {
  const config = parseConfig(raw.configJson ?? raw.config_json);
  const apiKeyMasked = readString(raw, "apiKeyMasked", "api_key_masked", "credentialRefMasked", "credential_ref_masked", "keyMasked", "key_masked") || readString(config, "apiKeyMasked", "api_key_masked", "credentialRefMasked", "credential_ref_masked", "keyMasked", "key_masked") || (readString(config, "apiKey", "api_key") ? "••••••••" : "");
  const provider = readString(raw, "provider") || "custom";
  const modelId = readString(raw, "modelId", "model_id");
  const protocol = normalizeModelProtocol(raw.protocol ?? config.protocol, provider);
  const inferredCapability = inferModelCapability(provider, modelId, protocol);
  const capability = normalizeServerCapability(raw.capability, inferredCapability);
  const reasoning = normalizeReasoningSelection(raw.reasoning ?? config.reasoning ?? config.reasoningEffort ?? config.reasoning_effort ?? capability.reasoning);
  const promptCacheCapabilityValue = readString(raw, "promptCacheCapability", "prompt_cache_capability") || readString(config, "promptCacheCapability", "prompt_cache_capability") || "disabled";
  const promptCacheCapability = ["disabled", "ai2api_codex", "ai2api_grok_cli", "openai_native"].includes(promptCacheCapabilityValue)
    ? promptCacheCapabilityValue as Model["promptCacheCapability"]
    : "disabled";
  const promptCacheLayoutValue = readString(raw, "promptCacheLayout", "prompt_cache_layout") || readString(config, "promptCacheLayout", "prompt_cache_layout") || "legacy";
  const promptCacheLayout = promptCacheLayoutValue === "stable_system_v2" ? "stable_system_v2" : "legacy";
  const retryDelayValue = raw.retryDelaySeconds ?? raw.retry_delay_seconds ?? raw.retryDelay ?? config.retryDelaySeconds ?? config.retry_delay_seconds ?? config.retryDelay;
  const retryDelaySeconds = typeof retryDelayValue === "number" && Number.isFinite(retryDelayValue)
    ? Math.max(0, Math.min(3600, retryDelayValue))
    : 5;
  return {
    id: readString(raw, "id"),
    provider,
    protocol,
    modelId,
    displayName: readString(raw, "displayName", "display_name") || readString(raw, "modelId", "model_id"),
    revision: readNumber(raw, "revision") || 1,
    baseUrl: normalizeProviderBaseUrl(readString(raw, "baseUrl", "base_url") || readString(config, "baseUrl", "base_url")),
    retryDelaySeconds,
    allowInsecureHttp: Boolean(raw.allowInsecureHttp ?? raw.allow_insecure_http ?? config.allowInsecureHttp ?? config.allow_insecure_http),
    apiKeyMasked,
    hasApiKey: Boolean(raw.hasApiKey ?? raw.has_api_key ?? raw.credentialRefMasked ?? raw.credential_ref_masked ?? apiKeyMasked),
    credentialRef: readString(raw, "credentialRef", "credential_ref") || undefined,
    isDefault: Boolean(raw.isDefault ?? raw.is_default ?? raw.default),
    reasoning,
    promptCacheCapability,
    promptCacheLayout,
    promptCacheScopeId: readString(raw, "promptCacheScopeId", "prompt_cache_scope_id") || readString(config, "promptCacheScopeId", "prompt_cache_scope_id") || undefined,
    capability: { ...capability, reasoning },
    status: "untested",
  };
}

async function hydrateNativeModelCredentials(models: Model[]): Promise<void> {
  if (!isNativeRuntime()) return;
  await Promise.all(models.map(async (model) => {
    if (!model.credentialRef) return;
    try {
      const secret = await loadNativeCredential(model.credentialRef);
      if (secret) {
        await requestJson(`/api/models/${encodeURIComponent(model.id)}/test`, {
          method: "POST",
          body: JSON.stringify({ apiKey: secret, mode: "hydrate" }),
        });
      }
    } catch {
      // A missing platform credential is shown by the normal connection test;
      // catalog loading should remain usable for metadata-only work.
    }
  }));
}

function normalizeTemplate(raw: RawTemplate): Template {
  const metadata = readRecord(raw.metadata);
  const fields = raw.fieldStatus ?? raw.field_status ?? metadata.fieldStatus ?? metadata.field_status;
  const fieldStatus = Array.isArray(fields) ? fields.flatMap((field) => {
    const value = readRecord(field);
    const name = readString(value, "name", "field");
    const status = readString(value, "status");
    return name && (status === "present" || status === "missing" || status === "unknown") ? [{ name, status: status as "present" | "missing" | "unknown" }] : [];
  }) : undefined;
  return {
    id: readString(raw, "id"),
    name: readString(raw, "name") || "未命名模板",
    currentRevision: readNumber(raw, "currentRevision", "current_revision", "revision") || 1,
    version: readString(raw, "version") || readString(metadata, "version") || undefined,
    summary: readString(raw, "summary", "description") || readString(metadata, "summary", "description") || undefined,
    fieldStatus,
    externalId: typeof (raw.externalId ?? raw.external_id) === "string" ? String(raw.externalId ?? raw.external_id) : null,
  };
}

function normalizeTemplateDocument(raw: unknown, fallback: Template): TemplateDocumentState {
  const source = readRecord(raw);
  const identification = readRecord(source.identification);
  const rewriting = readRecord(source.rewriting);
  const categories = Array.isArray(identification.categories) ? identification.categories.map((value, index) => {
    const category = readRecord(value);
    return {
      ...category,
      id: readString(category, "id") || `category-${index + 1}`,
      name: readString(category, "name") || `场景规则 ${index + 1}`,
      conditions: typeof category.conditions === "string" ? category.conditions : "",
      enabled: category.enabled !== false,
      order: readNumber(category, "order") || index,
    };
  }) : [];
  const rawPrompts = readRecord(rewriting.categoryPrompts ?? rewriting.category_prompts);
  const categoryPrompts = Object.fromEntries(Object.entries(rawPrompts).map(([key, value]) => [key, typeof value === "string" ? value : ""]));
  return {
    ...source,
    schemaVersion: readNumber(source, "schemaVersion", "schema_version") || 2,
    id: readString(source, "id") || fallback.externalId || fallback.id,
    name: readString(source, "name") || fallback.name,
    revision: readNumber(source, "revision") || fallback.currentRevision,
    systemPrompt: typeof source.systemPrompt === "string" ? source.systemPrompt : "",
    systemPromptAfter: typeof source.systemPromptAfter === "string"
      ? source.systemPromptAfter
      : typeof source.system_prompt_after === "string" ? source.system_prompt_after : "",
    summaryPrompt: typeof source.summaryPrompt === "string" ? source.summaryPrompt : "",
    identification: { ...identification, categories },
    rewriting: { ...rewriting, commonPrompt: typeof rewriting.commonPrompt === "string" ? rewriting.commonPrompt : "", categoryPrompts },
  };
}

function useRuntime(): { state: ConnectionState; runtime: RuntimeResponse | null; retry: () => void } {
  const [runtime, setRuntime] = useState<RuntimeResponse | null>(null); const [state, setState] = useState<ConnectionState>("connecting"); const [attempt, setAttempt] = useState(0);
  useEffect(() => { const controller = new AbortController(); setState("connecting"); authFetch("/api/runtime", { signal: controller.signal }).then(async (response) => { if (!response.ok) throw new Error(`${response.status}`); return (await response.json()) as RuntimeResponse; }).then((payload) => { setRuntime(payload); setState("connected"); }).catch((error: unknown) => { if ((error as { name?: string }).name !== "AbortError") setState("unavailable"); }); return () => controller.abort(); }, [attempt]);
  return { state, runtime, retry: () => setAttempt((value) => value + 1) };
}
function ThemePicker({ theme, onChange }: { theme: Theme; onChange: (theme: Theme) => void }) { return <SegmentedControl label="外观" options={[{ value: "system", label: "跟随系统" }, { value: "light", label: "浅色" }, { value: "dark", label: "深色" }]} value={theme} onChange={onChange} />; }
function AppSidebar({ active, onNavigate, theme, onThemeChange }: { active: Page; onNavigate: (id: Page) => void; theme: Theme; onThemeChange: (theme: Theme) => void }) {
  return <aside className="app-sidebar" aria-label="主导航"><div className="brand-lockup"><span className="brand-mark" aria-hidden="true">R</span><div><strong>RENovel</strong><span>小说工作台</span></div></div><nav className="sidebar-nav"><p className="nav-label">工作空间</p>{navigation.map((item) => <button className={`nav-item ${active === item.id ? "nav-item-active" : ""}`} key={item.id} type="button" aria-current={active === item.id ? "page" : undefined} onClick={() => onNavigate(item.id)}><span aria-hidden="true">{item.icon}</span>{item.label}</button>)}</nav><div className="sidebar-footer"><div className="sidebar-tip"><span className="tip-dot" aria-hidden="true" /><span>本地数据，随时可控</span><Tooltip label="项目快照和原文版本保存在当前设备。">?</Tooltip></div><button className="theme-toggle" type="button" onClick={() => onThemeChange(theme === "dark" ? "light" : "dark")} aria-label={`切换到${theme === "dark" ? "浅色" : "深色"}模式`}><span aria-hidden="true">{theme === "dark" ? "☀" : "☾"}</span>{theme === "dark" ? "浅色模式" : "深色模式"}</button></div></aside>;
}
function MobileNavigation({ active, onNavigate }: { active: Page; onNavigate: (id: Page) => void }) { return <nav className="mobile-nav" aria-label="移动端主导航">{navigation.map((item) => <button className={`mobile-nav-item ${active === item.id ? "mobile-nav-item-active" : ""}`} key={item.id} type="button" aria-current={active === item.id ? "page" : undefined} onClick={() => onNavigate(item.id)}><span aria-hidden="true">{item.icon}</span><span>{item.label}</span></button>)}</nav>; }
function ConnectionCard({ state, runtime, onRetry }: { state: ConnectionState; runtime: RuntimeResponse | null; onRetry: () => void }) {
  if (state === "connecting") return <Card className="connection-card"><LoadingState label="正在连接本地运行时" /></Card>;
  if (state === "unavailable") return <Card className="connection-card"><ErrorState title="运行时暂不可用" description="请确认本地 Web 服务已启动。连接恢复后可以继续使用工作台。" action={<Button variant="secondary" size="sm" onClick={onRetry}>重新连接</Button>} /></Card>;
  if (!runtime) return null;
  const remote = runtime.mode === "remote" || runtime.host === "web";
  return <Card className="connection-card"><div className="card-heading"><div><p className="eyebrow">运行时状态</p><h2>{remote ? "远端服务已连接" : "本地服务已连接"}</h2><p className="field-hint">{remote ? "远端模式下任务在服务端持久执行；客户端退出不会停止任务。" : "安卓创作任务支持熄屏后台运行，结果持续保存；系统限制可在设置中查看。"}</p></div><StatusBadge tone="success">在线</StatusBadge></div><dl className="runtime-details"><div><dt>宿主</dt><dd>{runtime.host === "web" ? "Web" : "桌面应用"}</dd></div><div><dt>运行模式</dt><dd>{remote ? "远端" : "本地"}</dd></div><div><dt>契约版本</dt><dd>{runtime.contractVersion}</dd></div><div><dt>能力</dt><dd>{runtime.capabilities.length ? runtime.capabilities.join("、") : "基础运行时"}</dd></div></dl></Card>;
}

function AuthForm({ mode, onComplete, notice }: { mode: "initialize" | "login"; onComplete: () => void; notice?: string }) {
  const [password, setPassword] = useState("");
  const [setupToken, setSetupToken] = useState("");
  const [error, setError] = useState("");
  const submit = async () => {
    try {
      setError("");
      const response = await authFetch(`/api/auth/${mode === "initialize" ? "initialize" : "session"}`, {
        method: "POST",
        body: JSON.stringify(mode === "initialize" ? { password, setupToken: setupToken || undefined } : { password }),
      });
      const payload = await response.json() as AuthStatus & { error?: string };
      if (!response.ok) throw new Error(payload.error ?? `请求失败 (${response.status})`);
      setCsrfToken(payload.csrfToken ?? null);
      onComplete();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "认证失败");
    }
  };
  return <div className="auth-shell"><Card className="auth-card"><p className="eyebrow">RENovel Web</p><h1>{mode === "initialize" ? "初始化单用户服务" : "登录远端工作台"}</h1><p className="page-description">{mode === "initialize" ? "首次部署需要设置管理口令。凭据只保存在服务端。" : "输入服务端管理口令以继续。"}</p><TextField label="管理口令" type="password" value={password} onChange={(event) => setPassword(event.target.value)} autoFocus /><p className="field-hint">至少 8 个字符。</p>{notice ? <p role="status" className="field-hint">{notice}</p> : null}{mode === "initialize" ? <TextField label="初始化令牌（如服务端要求）" type="password" value={setupToken} onChange={(event) => setSetupToken(event.target.value)} /> : null}{error ? <p className="field-error" role="alert">{error}</p> : null}<Button onClick={() => void submit()} disabled={password.length < 8}>{mode === "initialize" ? "初始化并登录" : "登录"}</Button></Card></div>;
}

function AuthGate({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<AuthStatus | null>(null);
  const [error, setError] = useState("");
  const [opened, setOpened] = useState(false);
  const [expired, setExpired] = useState(false);
  const refresh = () => { void authFetch("/api/auth/status").then(async (response) => { const payload = await response.json() as AuthStatus & { error?: string }; if (!response.ok) throw new Error(payload.error ?? `认证状态读取失败 (${response.status})`); setCsrfToken(payload.csrfToken ?? null); setStatus(payload); if (payload.authenticated) { setOpened(true); setExpired(false); } }).catch((cause: unknown) => setError(cause instanceof Error ? cause.message : "认证服务不可用")); };
  useEffect(refresh, []);
  useEffect(() => {
    const onExpired = () => { setError(""); setExpired(true); setStatus({ initialized: true, authenticated: false }); };
    window.addEventListener("renovel-session-expired", onExpired);
    return () => window.removeEventListener("renovel-session-expired", onExpired);
  }, []);
  const authorized = Boolean(status?.authenticated) && !error;
  // Keep the iframe mounted while re-authenticating. Draft fields and selected
  // files stay in memory; no model key is written to browser storage.
  return <>
    <div style={{ display: authorized ? "contents" : "none" }}>{opened ? children : null}</div>
    {!authorized && (error ? <div className="auth-shell"><Card className="auth-card"><ErrorState title="认证服务不可用" description={error} action={<Button variant="secondary" onClick={() => { setError(""); refresh(); }}>重新连接</Button>} /></Card></div>
      : !status ? <div className="auth-shell"><Card className="auth-card"><LoadingState label="正在读取服务认证状态" /></Card></div>
      : <AuthForm mode={status.initialized ? "login" : "initialize"} onComplete={refresh} notice={expired ? "登录已过期，请重新登录。当前填写的配置已保留，登录后可继续保存。" : undefined} />)}
  </>;
}
function Overview({ state, runtime, onRetry, onCreateProject }: { state: ConnectionState; runtime: RuntimeResponse | null; onRetry: () => void; onCreateProject: () => void }) { return <><div className="page-heading"><div><p className="eyebrow">工作空间 / 概览</p><h1>准备开始创作</h1><p className="page-description">从一本新小说开始，导入原文并逐步建立可追溯的处理流程。</p></div><Button onClick={onCreateProject}>新建项目</Button></div><ConnectionCard state={state} runtime={runtime} onRetry={onRetry} /><div className="section-heading"><div><h2>你的项目</h2><p>项目和每次处理都会保存在本地。</p></div><Tooltip label="项目数据默认只保存在当前设备。">?</Tooltip></div><Card className="projects-card"><EmptyState icon="＋" title="还没有项目" description="创建一个项目，开始导入你的第一份原文。" action={<Button variant="secondary" onClick={onCreateProject}>创建第一个项目</Button>} /></Card></>; }

type ModelEditorProps = {
  initial?: Model | null;
  submitLabel?: string;
  onSaved: (model: Model) => void;
  onCancel: () => void;
};

function ModelEditorForm({ initial = null, submitLabel = "保存模型", onSaved, onCancel }: ModelEditorProps) {
  const [provider, setProvider] = useState(initial?.provider ?? "openai-compatible");
  const [protocol, setProtocol] = useState<ModelProtocol>(initial?.protocol ?? "openai_chat_completions");
  const [modelId, setModelId] = useState(initial?.modelId ?? "");
  const [displayName, setDisplayName] = useState(initial?.displayName ?? "");
  const [baseUrl, setBaseUrl] = useState(initial?.baseUrl ?? "");
  const [retryDelaySeconds, setRetryDelaySeconds] = useState(initial?.retryDelaySeconds ?? 5);
  const [apiKey, setApiKey] = useState("");
  const [reasoning, setReasoning] = useState<ReasoningSelection>(initial?.reasoning ?? "default");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const inferredCapability = inferModelCapability(provider, modelId, protocol);
  const capability = initial
    && initial.provider === provider
    && initial.modelId === modelId
    && initial.protocol === protocol
    ? initial.capability
    : inferredCapability;
  const selectedReasoning = capability.reasoningOptions.includes(reasoning) ? reasoning : "default";

  const submit = async () => {
    try {
      setSaving(true);
      setError("");
      const normalizedBaseUrl = normalizeProviderBaseUrl(baseUrl);
      const allowInsecureHttp = normalizedBaseUrl
        ? isLocalHttpProviderUrl(normalizedBaseUrl)
        : Boolean(initial?.allowInsecureHttp);
      const config: Record<string, unknown> = {};
      if (normalizedBaseUrl) config.baseUrl = normalizedBaseUrl;
      config.allowInsecureHttp = allowInsecureHttp;
      config.protocol = protocol;
      config.retryDelaySeconds = Math.max(0, Math.min(3600, Number.isFinite(retryDelaySeconds) ? retryDelaySeconds : 5));
      if (capability.reasoningSupported && selectedReasoning !== "default") config.reasoning = selectedReasoning;
      const body = {
        provider: provider.trim(),
        protocol,
        modelId: modelId.trim(),
        displayName: displayName.trim(),
        baseUrl: normalizedBaseUrl || undefined,
        allowInsecureHttp,
        retryDelaySeconds: config.retryDelaySeconds,
        apiKey: apiKey || undefined,
        reasoning: capability.reasoningSupported ? selectedReasoning : undefined,
        configJson: JSON.stringify(config),
      };
      const payload = await requestJson<{ model: RawModel }>(initial ? `/api/models/${encodeURIComponent(initial.id)}` : "/api/models", {
        method: initial ? "PATCH" : "POST",
        body: JSON.stringify(initial ? { ...body, expectedRevision: initial.revision, keepApiKey: !apiKey.trim() } : body),
      });
      const saved = normalizeModel(payload.model);
      if (apiKey.trim() && saved.credentialRef && isNativeRuntime()) {
        await persistNativeCredential(saved.credentialRef, apiKey);
      }
      onSaved(saved);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法保存模型");
    } finally {
      setSaving(false);
    }
  };

  return <div className="inline-model-form model-editor-form">
    <div className="model-editor-grid">
      <TextField label="供应商" value={provider} onChange={(event) => setProvider(event.target.value)} placeholder="例如：openai-compatible" />
      <label className="field"><span>协议</span><select className="text-input" value={protocol} onChange={(event) => setProtocol(event.target.value as ModelProtocol)}><option value="openai_chat_completions">OpenAI Chat Completions</option><option value="openai_responses">OpenAI Responses</option><option value="anthropic_messages">Anthropic Messages</option></select><span className="field-hint">Anthropic Messages 会将系统提示词放入 system，将章节上下文放入 messages。</span></label>
      <TextField label="模型 ID" value={modelId} onChange={(event) => setModelId(event.target.value)} placeholder="例如：gpt-4o-mini" />
      <TextField label="显示名称" value={displayName} onChange={(event) => setDisplayName(event.target.value)} placeholder="例如：写作模型" />
      {capability.reasoningSupported ? <label className="field"><span>思考深度</span><select className="text-input" value={selectedReasoning} onChange={(event) => setReasoning(normalizeReasoningSelection(event.target.value))}>{capability.reasoningOptions.map((option) => <option value={option} key={option}>{reasoningLabels[option]}</option>)}</select><span className="field-hint">已按模型关键词识别为“{capability.displayName}”；保存后会在对应协议请求中发送该档位。{capability.reasoningHint ? ` ${capability.reasoningHint}` : ""}</span></label> : <div className="field"><span>思考深度</span><p className="field-hint">当前模型未识别到受支持的思考深度，保持模型默认行为。</p></div>}
      <TextField label="Base URL" value={baseUrl} onChange={(event) => setBaseUrl(event.target.value)} placeholder={protocol === "anthropic_messages" ? "https://api.anthropic.com" : "https://api.example.com/v1"} hint={protocol === "anthropic_messages" ? "默认请求 /v1/messages；也支持兼容代理。" : "保存前会校验地址。"} />
      <TextField label="重试间隔（秒）" type="number" min={0} max={3600} value={retryDelaySeconds} onChange={(event) => setRetryDelaySeconds(Math.max(0, Math.min(3600, Number(event.target.value))))} hint="模型请求失败后的相邻重试等待时间，默认 5 秒；每个模型独立保存。" />
      <TextField label={initial?.hasApiKey ? "API key（留空则保留现有 key）" : "API key"} type="password" autoComplete="new-password" value={apiKey} onChange={(event) => setApiKey(event.target.value)} placeholder={initial?.apiKeyMasked || "仅在需要时输入"} hint="页面只显示掩码，key 不写入向导草稿或 localStorage。" />
    </div>
    {error ? <p className="field-error" role="alert">{error}</p> : null}
    <div className="wizard-actions"><Button variant="quiet" onClick={onCancel}>取消</Button><Button onClick={() => void submit()} loading={saving} disabled={!provider.trim() || !modelId.trim() || !displayName.trim() || saving}>{submitLabel}</Button></div>
  </div>;
}

function InlineModelForm({ onCreated, onCancel }: { onCreated: (model: Model) => void; onCancel: () => void }) {
  return <ModelEditorForm submitLabel="添加并返回向导" onCancel={onCancel} onSaved={onCreated} />;
}

function WizardModelChoice({
  label,
  hint,
  models,
  selectedId,
  onSelect,
}: {
  label: string;
  hint: string;
  models: Model[];
  selectedId: string | null;
  onSelect: (modelId: string) => void;
}) {
  return <div className="wizard-model-choice"><div><strong>{label}</strong><p className="field-hint">{hint}</p></div>{models.length ? <div className="choice-list">{models.map((model) => <button type="button" className={`choice-card ${selectedId === model.id ? "choice-card-selected" : ""}`} key={model.id} onClick={() => onSelect(model.id)}><strong>{model.displayName}</strong><span>{model.provider} / {model.modelId}{model.apiKeyMasked ? ` · ${model.apiKeyMasked}` : ""}</span></button>)}</div> : <EmptyState title="还没有可用模型" description="添加一个模型后返回向导继续。" />}</div>;
}

function ModelsPage() {
  const [models, setModels] = useState<Model[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [providerFilter, setProviderFilter] = useState("all");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [editorOpen, setEditorOpen] = useState(false);
  const [editing, setEditing] = useState<Model | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const load = async () => {
    try {
      setLoading(true);
      setError("");
      const payload = await requestJson<{ models?: RawModel[] }>("/api/models");
      const next = (payload.models ?? []).map(normalizeModel);
      await hydrateNativeModelCredentials(next);
      setModels(next);
      setSelectedId((current) => current && next.some((model) => model.id === current) ? current : next[0]?.id ?? null);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法加载模型列表");
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => { void load(); }, []);

  const providers = [...new Set(models.map((model) => model.provider).filter(Boolean))].sort();
  const filtered = models.filter((model) => {
    const haystack = `${model.displayName} ${model.provider} ${model.modelId}`.toLowerCase();
    return (providerFilter === "all" || model.provider === providerFilter) && haystack.includes(query.trim().toLowerCase());
  });
  const selected = models.find((model) => model.id === selectedId) ?? null;
  const openCreate = () => { setEditing(null); setEditorOpen(true); setNotice(""); };
  const openEdit = () => { if (selected) { setEditing(selected); setEditorOpen(true); setNotice(""); } };
  const saveModel = (model: Model) => {
    setModels((current) => editing ? current.map((item) => item.id === model.id ? model : item) : [...current, model]);
    setSelectedId(model.id);
    setEditorOpen(false);
    setNotice(editing ? "模型配置已保存。" : "模型已添加。API key 仅以掩码显示。");
  };
  const removeModel = async () => {
    if (!selected || !window.confirm(`确定删除“${selected.displayName}”吗？已创建的项目快照不会被修改。`)) return;
    try {
      setBusyId(selected.id); setError("");
      await requestJson(`/api/models/${encodeURIComponent(selected.id)}?expectedRevision=${selected.revision}`, { method: "DELETE" });
      if (selected.credentialRef && isNativeRuntime()) {
        await removeNativeCredential(selected.credentialRef).catch(() => undefined);
      }
      const remaining = models.filter((model) => model.id !== selected.id);
      setModels(remaining); setSelectedId(remaining[0]?.id ?? null); setNotice("模型已删除。");
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法删除模型"); } finally { setBusyId(null); }
  };
  const setDefault = async () => {
    if (!selected) return;
    try {
      setBusyId(selected.id); setError("");
      await requestJson(`/api/models/${encodeURIComponent(selected.id)}/default`, { method: "POST" });
      setModels((current) => current.map((model) => ({ ...model, isDefault: model.id === selected.id })));
      setNotice("默认模型已更新。");
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法设置默认模型"); } finally { setBusyId(null); }
  };
  const testConnection = async () => {
    if (!selected) return;
    try {
      setBusyId(selected.id); setError(""); setNotice("正在测试连接…");
      setModels((current) => current.map((model) => model.id === selected.id ? { ...model, status: "testing" } : model));
      const payload = await requestJson<{ ok?: boolean; status?: string; message?: string }>(`/api/models/${encodeURIComponent(selected.id)}/test`, { method: "POST", body: JSON.stringify({}) });
      setModels((current) => current.map((model) => model.id === selected.id ? { ...model, status: payload.ok === false ? "offline" : "online" } : model));
      setNotice(payload.message || (payload.ok === false ? "连接失败，请检查地址、权限或模型 ID。" : "连接测试成功。"));
    } catch (cause) {
      setModels((current) => current.map((model) => model.id === selected.id ? { ...model, status: "offline" } : model));
      setError(cause instanceof Error ? `连接测试失败：${cause.message}` : "连接测试失败");
      setNotice("");
    } finally { setBusyId(null); }
  };

  return <div className="workspace-page model-management-page">
    <div className="page-heading"><div><p className="eyebrow">工作空间 / 模型</p><h1>模型管理</h1><p className="page-description">集中管理可用于项目快照的模型连接。API key 只在录入和测试时短暂使用，列表中始终显示掩码。</p></div><Button onClick={openCreate}>新增模型</Button></div>
    {error ? <p className="field-error" role="alert">{error}</p> : null}{notice ? <p className="model-notice" role="status">{notice}</p> : null}
    <Card className="model-toolbar"><TextField label="搜索模型" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="名称、供应商或模型 ID" /><label className="field"><span>供应商筛选</span><select className="text-input" value={providerFilter} onChange={(event) => setProviderFilter(event.target.value)}><option value="all">全部供应商</option>{providers.map((provider) => <option key={provider} value={provider}>{provider}</option>)}</select></label><Button variant="secondary" onClick={() => void load()} loading={loading}>刷新列表</Button></Card>
    {loading && !models.length ? <Card><LoadingState label="正在加载模型列表" /></Card> : error && !models.length ? <Card><ErrorState title="模型列表加载失败" description={error} action={<Button variant="secondary" onClick={() => void load()}>重新加载</Button>} /></Card> : models.length === 0 ? <Card className="placeholder-card"><EmptyState icon="◎" title="还没有模型" description="添加一个 OpenAI、Anthropic 或本地模型后，项目向导就能使用它。" action={<Button onClick={openCreate}>新增第一个模型</Button>} /></Card> : <div className="model-management-layout"><Card className="model-list-card"><div className="card-heading"><div><h2>模型列表</h2><p className="field-hint">{filtered.length} 个匹配项</p></div></div>{filtered.length ? <div className="model-list" role="listbox" aria-label="模型列表">{filtered.map((model) => <button type="button" role="option" aria-selected={model.id === selectedId} className={`model-list-item ${model.id === selectedId ? "model-list-item-active" : ""}`} key={model.id} onClick={() => setSelectedId(model.id)}><span className="model-list-item-heading"><strong>{model.displayName}</strong>{model.isDefault ? <StatusBadge tone="success">默认</StatusBadge> : null}</span><span>{model.provider} · {model.modelId}</span><small>{model.apiKeyMasked || "未配置 API key"}</small></button>)}</div> : <EmptyState title="没有匹配模型" description="尝试清空搜索或切换供应商。" />}</Card><Card className="model-detail-card">{selected ? <><div className="card-heading"><div><p className="eyebrow">模型详情</p><h2>{selected.displayName}</h2><p className="field-hint">{selected.provider} · {selected.modelId}</p></div><StatusBadge tone={selected.status === "online" ? "success" : selected.status === "offline" ? "danger" : selected.status === "testing" ? "warning" : "neutral"}>{selected.status === "online" ? "连接正常" : selected.status === "offline" ? "连接失败" : selected.status === "testing" ? "测试中" : "未测试"}</StatusBadge></div><dl className="model-detail-list"><div><dt>供应商</dt><dd>{selected.provider}</dd></div><div><dt>协议</dt><dd>{selected.protocol === "anthropic_messages" ? "Anthropic Messages" : selected.protocol === "openai_responses" ? "OpenAI Responses" : "OpenAI Chat Completions"}</dd></div><div><dt>模型 ID</dt><dd>{selected.modelId}</dd></div><div><dt>思考深度</dt><dd>{selected.capability.reasoningSupported ? `${reasoningLabels[selected.reasoning]}（${selected.capability.displayName}）` : "不可配置，使用模型默认"}</dd></div><div><dt>Base URL</dt><dd>{selected.baseUrl || "未设置（使用供应商默认地址）"}</dd></div><div><dt>重试间隔</dt><dd>{selected.retryDelaySeconds} 秒</dd></div><div><dt>API key</dt><dd>{selected.apiKeyMasked || "未配置"}</dd></div><div><dt>当前修订</dt><dd>{selected.revision}</dd></div></dl><div className="model-actions"><Button variant="secondary" onClick={openEdit}>编辑</Button><Button variant="secondary" onClick={() => void testConnection()} loading={busyId === selected.id}>测试连接</Button><Button variant="secondary" onClick={() => void setDefault()} disabled={selected.isDefault || busyId === selected.id}>设为默认</Button><Button variant="danger" onClick={() => void removeModel()} disabled={busyId === selected.id}>删除</Button></div></> : <EmptyState title="选择一个模型" description="从左侧选择模型查看详情。" />}</Card></div>}
    <Modal open={editorOpen} onClose={() => setEditorOpen(false)} title={editing ? "编辑模型" : "新增模型"} description="填写连接元数据；完整 API key 不会在列表、日志或向导草稿中显示。"><ModelEditorForm initial={editing} onCancel={() => setEditorOpen(false)} onSaved={saveModel} /></Modal>
  </div>;
}

type TemplateConflictStrategy = "skip" | "overwrite" | "rename";

function validateTemplateFile(text: string): { name?: string; externalId?: string; fieldCount: number } {
  let parsed: unknown;
  try { parsed = JSON.parse(text); } catch { throw new Error("文件不是有效 JSON"); }
  const document = readRecord(parsed);
  const keys = Object.keys(document);
  if (!keys.length) throw new Error("模板 JSON 不能为空对象");
  const name = readString(document, "name", "title", "templateName");
  const externalId = readString(document, "id", "externalId", "external_id") || undefined;
  return { name: name || undefined, externalId, fieldCount: keys.length };
}

function TemplateImportForm({ initial, onSaved, onCancel }: { initial?: Template | null; onSaved: (template: Template) => void; onCancel: () => void }) {
  const [name, setName] = useState(initial?.name ?? "");
  const [content, setContent] = useState("");
  const [fileName, setFileName] = useState("");
  const [fileSize, setFileSize] = useState(0);
  const [fieldCount, setFieldCount] = useState<number | null>(null);
  const [strategy, setStrategy] = useState<TemplateConflictStrategy>(initial ? "overwrite" : "rename");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const [reading, setReading] = useState(false);
  const fileInputRef = useRef<HTMLInputElement>(null);

  const readTemplateFile = async (file: File) => {
    if (!file) return;
    try {
      setReading(true); setError("");
      const text = await file.text();
      const metadata = validateTemplateFile(text);
      setContent(text); setFileName(file.name); setFileSize(file.size); setFieldCount(metadata.fieldCount);
      if (!name.trim() && metadata.name) setName(metadata.name);
    } catch (cause) {
      setContent(""); setFileName(""); setFileSize(0); setFieldCount(null);
      if (fileInputRef.current) fileInputRef.current.value = "";
      setError(cause instanceof Error ? cause.message : "模板文件读取失败");
    } finally { setReading(false); }
  };
  const chooseFile = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    if (file) await readTemplateFile(file);
  };
  const chooseMobileFile = async () => {
    try {
      setReading(true); setError("");
      // JSON files are commonly exposed by Android document providers as
      // application/json rather than text/plain.  Ask the native picker for
      // the broad document filter and validate the selected bytes below.
      await readTemplateFile(await mobilePickDocument("*/*"));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "模板文件读取失败");
      setReading(false);
    }
  };
  const submit = async () => {
    if (!name.trim()) { setError("请填写模板名称"); return; }
    if (!initial && !content) { setError("请选择要导入的 JSON 文件"); return; }
    try {
      setSaving(true); setError("");
      const body = { name: name.trim(), ...(content ? { content } : {}), conflictStrategy: strategy, expectedRevision: initial?.currentRevision };
      const payload = await requestJson<{ template: RawTemplate }>(initial ? `/api/templates/${encodeURIComponent(initial.id)}` : "/api/templates", {
        method: initial ? "PATCH" : "POST",
        body: JSON.stringify(body),
      });
      onSaved(normalizeTemplate(payload.template));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "模板保存失败");
    } finally { setSaving(false); }
  };
  return <div className="template-import-form">
    <TextField label="模板名称" value={name} onChange={(event) => setName(event.target.value)} placeholder="例如：摘要与场景模板" />
    <div className="field"><label htmlFor="template-import-file">模板 JSON 文件</label><input ref={fileInputRef} id="template-import-file" className="text-input template-file-input" type="file" accept=".json,application/json" onChange={(event) => void chooseFile(event)} />{isAndroidRuntime() ? <Button variant="secondary" type="button" onClick={() => void chooseMobileFile()} disabled={reading}>从系统文档选择 JSON</Button> : null}<p className="field-hint">只读取 JSON 结构和元数据，不在此页面展示提示词正文。</p></div>
    {reading ? <LoadingState label="正在校验模板文件" /> : fileName ? <div className="template-file-status" role="status"><StatusBadge tone="success">格式有效</StatusBadge><span>{fileName} · {fileSize.toLocaleString()} bytes · {fieldCount ?? 0} 个顶层字段</span><Button variant="quiet" size="sm" onClick={() => { setContent(""); setFileName(""); setFieldCount(null); if (fileInputRef.current) fileInputRef.current.value = ""; }}>移除文件</Button></div> : null}
    <label className="field"><span>冲突策略</span><select className="text-input" value={strategy} onChange={(event) => setStrategy(event.target.value as TemplateConflictStrategy)}><option value="skip">跳过导入</option><option value="overwrite">覆盖现有模板</option><option value="rename">自动重命名</option></select><span className="field-hint">按模板名称或外部 ID 判断冲突，服务端会返回最终结果。</span></label>
    {initial ? <p className="field-hint">编辑时可只修改名称；上传新 JSON 会追加修订 {initial.currentRevision + 1}。正文始终不会在此页渲染。</p> : null}
    {error ? <p className="field-error" role="alert">{error}</p> : null}
    <div className="wizard-actions"><Button variant="quiet" onClick={onCancel}>取消</Button><Button onClick={() => void submit()} loading={saving} disabled={reading || saving}>{initial ? "保存模板" : "导入模板"}</Button></div>
  </div>;
}

function TemplatesPage() {
  const [templates, setTemplates] = useState<Template[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [editorOpen, setEditorOpen] = useState(false);
  const [editing, setEditing] = useState<Template | null>(null);
  const [busy, setBusy] = useState(false);
  const [documentState, setDocumentState] = useState<TemplateDocumentState | null>(null);
  const [documentLoading, setDocumentLoading] = useState(false);
  const [documentError, setDocumentError] = useState("");
  const [documentAttempt, setDocumentAttempt] = useState(0);

  const load = async () => {
    try {
      setLoading(true); setError("");
      const payload = await requestJson<{ templates?: RawTemplate[] }>("/api/templates");
      const next = (payload.templates ?? []).map(normalizeTemplate);
      setTemplates(next); setSelectedId((current) => current && next.some((template) => template.id === current) ? current : next[0]?.id ?? null);
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法加载模板列表"); } finally { setLoading(false); }
  };
  useEffect(() => { void load(); }, []);
  useEffect(() => {
    if (!selectedId) {
      setDocumentState(null);
      setDocumentError("");
      return;
    }
    let active = true;
    setDocumentLoading(true);
    setDocumentError("");
    void requestJson<{ document?: unknown }>(`/api/templates/${encodeURIComponent(selectedId)}/document`)
      .then((payload) => {
        if (!active) return;
        const selectedTemplate = templates.find((template) => template.id === selectedId);
        if (selectedTemplate) setDocumentState(normalizeTemplateDocument(payload.document, selectedTemplate));
      })
      .catch((cause: unknown) => { if (active) setDocumentError(cause instanceof Error ? cause.message : "无法读取模板正文"); })
      .finally(() => { if (active) setDocumentLoading(false); });
    return () => { active = false; };
  }, [selectedId, documentAttempt, templates]);
  const filtered = templates.filter((template) => `${template.name} ${template.version ?? ""}`.toLowerCase().includes(query.trim().toLowerCase()));
  const selected = templates.find((template) => template.id === selectedId) ?? null;
  const saveTemplate = (template: Template) => {
    setTemplates((current) => editing ? current.map((item) => item.id === template.id ? template : item) : [...current, template]);
    setSelectedId(template.id); setEditorOpen(false); setNotice(editing ? "模板修订已保存。" : "模板已导入，可在项目向导中选择。");
  };
  const saveDocument = (document: TemplateDocumentState, revision: number) => {
    setDocumentState({ ...document, revision });
    setTemplates((current) => current.map((item) => item.id === document.id || item.id === selectedId ? { ...item, name: document.name, currentRevision: revision } : item));
    setNotice("系统提示、场景识别和改写规则已保存为新修订。");
  };
  const remove = async () => {
    if (!selected || !window.confirm(`确定删除“${selected.name}”吗？已有项目快照仍会保留。`)) return;
    try {
      setBusy(true); setError("");
      await requestJson(`/api/templates/${encodeURIComponent(selected.id)}?expectedRevision=${selected.currentRevision}`, { method: "DELETE" });
      const remaining = templates.filter((template) => template.id !== selected.id); setTemplates(remaining); setSelectedId(remaining[0]?.id ?? null); setNotice("模板已删除。");
    } catch (cause) { setError(cause instanceof Error ? cause.message : "模板删除失败"); } finally { setBusy(false); }
  };
  const exportTemplate = async () => {
    if (!selected) return;
    try {
      setBusy(true); setError("");
      const response = await authFetch(`/api/templates/${encodeURIComponent(selected.id)}/export?revision=${selected.currentRevision}`);
      if (!response.ok) { const payload = await response.json().catch(() => ({})); throw new Error(payload.error ?? `导出失败 (${response.status})`); }
      const filename = `${selected.name.replace(/[\\/:*?"<>|]/g, "_")}.json`;
      const bytes = new Uint8Array(await response.arrayBuffer());
      if (isAndroidRuntime()) {
        const destination = await mobileCreateDocument(filename, "application/json");
        await mobileWriteDocument(destination.uri, bytes);
        setNotice("模板已通过系统文档保存。");
      } else {
        const blob = new Blob([bytes], { type: "application/json" });
        const url = URL.createObjectURL(blob); const anchor = document.createElement("a"); anchor.href = url; anchor.download = filename; document.body.appendChild(anchor); anchor.click(); anchor.remove(); URL.revokeObjectURL(url); setNotice("模板已导出。");
      }
    } catch (cause) { setError(cause instanceof Error ? cause.message : "模板导出失败"); } finally { setBusy(false); }
  };

  return <div className="workspace-page template-management-page">
    <div className="page-heading"><div><p className="eyebrow">工作空间 / 模板</p><h1>模板管理</h1><p className="page-description">导入和维护提示词模板的元数据与版本。正文只在服务端保存，本页不会渲染或复述完整提示词。</p></div><Button onClick={() => { setEditing(null); setEditorOpen(true); setNotice(""); }}>导入模板</Button></div>
    {error ? <p className="field-error" role="alert">{error}</p> : null}{notice ? <p className="model-notice" role="status">{notice}</p> : null}
    <Card className="template-toolbar"><TextField label="搜索模板" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="按名称或版本搜索" /><Button variant="secondary" onClick={() => void load()} loading={loading}>刷新列表</Button></Card>
    {loading && !templates.length ? <Card><LoadingState label="正在加载模板列表" /></Card> : error && !templates.length ? <Card><ErrorState title="模板列表加载失败" description={error} action={<Button variant="secondary" onClick={() => void load()}>重新加载</Button>} /></Card> : templates.length === 0 ? <Card className="placeholder-card"><EmptyState icon="◇" title="还没有模板" description="导入一个 JSON 模板，项目向导就能冻结对应修订。" action={<Button onClick={() => { setEditing(null); setEditorOpen(true); }}>导入第一个模板</Button>} /></Card> : <div className="template-management-layout"><Card className="template-list-card"><div className="card-heading"><div><h2>模板列表</h2><p className="field-hint">{filtered.length} 个匹配项</p></div></div>{filtered.length ? <div className="template-list" role="listbox" aria-label="模板列表">{filtered.map((template) => <button type="button" role="option" aria-selected={template.id === selectedId} className={`template-list-item ${template.id === selectedId ? "template-list-item-active" : ""}`} key={template.id} onClick={() => setSelectedId(template.id)}><strong>{template.name}</strong><span>修订 {template.currentRevision}{template.version ? ` · ${template.version}` : ""}</span></button>)}</div> : <EmptyState title="没有匹配模板" description="尝试清空搜索。" />}</Card><Card className="template-detail-card">{selected ? <><div className="card-heading"><div><p className="eyebrow">模板元数据</p><h2>{selected.name}</h2><p className="field-hint">下方按 RENovel 的三个页签编辑完整规则</p></div><StatusBadge tone="success">可用</StatusBadge></div><dl className="template-detail-list"><div><dt>当前修订</dt><dd>{selected.currentRevision}</dd></div><div><dt>版本</dt><dd>{selected.version || "未声明"}</dd></div><div><dt>摘要</dt><dd>{selected.summary ? selected.summary.slice(0, 140) : "未提供摘要"}</dd></div><div><dt>外部 ID</dt><dd>{selected.externalId || "未声明"}</dd></div></dl>{selected.fieldStatus?.length ? <div className="template-field-status"><h3>字段状态</h3><ul>{selected.fieldStatus.map((field) => <li key={field.name}><span>{field.name}</span><StatusBadge tone={field.status === "present" ? "success" : field.status === "missing" ? "danger" : "neutral"}>{field.status === "present" ? "已识别" : field.status === "missing" ? "缺失" : "未知"}</StatusBadge></li>)}</ul></div> : null}<div className="model-actions"><Button variant="secondary" onClick={() => { setEditing(selected); setEditorOpen(true); }}>导入新修订</Button><Button variant="secondary" onClick={() => void exportTemplate()} loading={busy}>导出</Button><Button variant="danger" onClick={() => void remove()} disabled={busy}>删除</Button></div>{documentLoading ? <LoadingState label="正在读取具体规则" /> : documentError ? <ErrorState title="具体规则加载失败" description={documentError} action={<Button variant="secondary" onClick={() => setDocumentAttempt((value) => value + 1)}>重试</Button>} /> : documentState ? <TemplateDocumentEditor request={requestJson} templateId={selected.id} document={documentState} onDocumentChange={setDocumentState} onSaved={saveDocument} onError={setDocumentError} /> : <p className="field-hint">尚未读取模板具体规则。</p>}</> : <EmptyState title="选择一个模板" description="从左侧选择模板查看元数据和完整规则。" />}</Card></div>}
    <Modal open={editorOpen} onClose={() => setEditorOpen(false)} title={editing ? "编辑模板" : "导入模板"} description="只校验 JSON 结构和字段元数据；完整提示词正文不会显示在此页面。"><TemplateImportForm initial={editing} onCancel={() => setEditorOpen(false)} onSaved={saveTemplate} /></Modal>
  </div>;
}

function ProjectWizard({ onClose, onWorkspace }: { onClose: () => void; onWorkspace: (projectId: string) => void }) {
  const [draft, setDraft] = useState<WizardDraft>(() => { const value = window.localStorage.getItem("renovel-project-wizard"); try { const saved = value ? JSON.parse(value) as Partial<WizardDraft> : {}; return { ...defaultDraft(), ...saved, rewriteAllocationMode: normalizeRewriteAllocationMode(saved.rewriteAllocationMode) }; } catch { return defaultDraft(); } });
  const [models, setModels] = useState<Model[]>([]); const [templates, setTemplates] = useState<Template[]>([]); const [error, setError] = useState(""); const [catalogError, setCatalogError] = useState(""); const [validation, setValidation] = useState<{ errors: string[]; warnings: string[] } | null>(null); const [loading, setLoading] = useState(false); const [catalogLoading, setCatalogLoading] = useState(true); const [modelDialog, setModelDialog] = useState(false);
  const [selectedFile, setSelectedFile] = useState<{ file: File; name: string; size: number } | null>(null);
  const [uploadState, setUploadState] = useState<"idle" | "uploading" | "success" | "error">("idle");
  const [uploadMessage, setUploadMessage] = useState("");
  const [uploadHash, setUploadHash] = useState("");
  const update = (patch: Partial<WizardDraft>) => setDraft((current) => ({ ...current, ...patch }));
  useEffect(() => { window.localStorage.setItem("renovel-project-wizard", JSON.stringify(draft)); }, [draft]);
  const loadCatalog = async () => {
    try {
      setCatalogLoading(true); setCatalogError("");
      const [modelPayload, templatePayload] = await Promise.all([requestJson<{ models?: RawModel[] }>("/api/models"), requestJson<{ templates?: RawTemplate[] }>("/api/templates")]);
      const nextModels = (modelPayload.models ?? []).map(normalizeModel);
      await hydrateNativeModelCredentials(nextModels);
      setModels(nextModels); setTemplates((templatePayload.templates ?? []).map(normalizeTemplate));
    } catch (cause) {
      setCatalogError(cause instanceof Error ? cause.message : "模型或模板列表加载失败");
    } finally { setCatalogLoading(false); }
  };
  useEffect(() => { void loadCatalog(); }, []);
  useEffect(() => { const timer = window.setTimeout(() => { void requestJson<{ draft: WizardDraft }>(`/api/project-wizard/drafts/${draft.id}`, { method: "PUT", body: JSON.stringify(draft) }).then((payload) => setDraft({ ...defaultDraft(draft.id), ...payload.draft, mode: payload.draft.mode === "automatic" ? "automatic" : "semi_automatic", rewriteAllocationMode: normalizeRewriteAllocationMode(payload.draft.rewriteAllocationMode), autoRetryCount: Number.isFinite(payload.draft.autoRetryCount) ? Math.max(0, Math.min(10, payload.draft.autoRetryCount)) : 3 })).catch(() => undefined); }, 250); return () => window.clearTimeout(timer); }, [draft]);
  const next = () => { if (draft.step === 2 && draft.splitRevision && !window.confirm("确认保存这次拆分修订吗？旧拆分、总结、场景和改写结果会保留在历史中，新修订只对当前项目生效。")) return; update({ step: Math.min(6, draft.step + 1) }); }; const back = () => update({ step: Math.max(1, draft.step - 1) });
  const validate = async () => { try { setError(""); setValidation(null); const payload = await requestJson<{ valid: boolean; errors: string[]; warnings: string[] }>("/api/project-wizard/validate", { method: "POST", body: JSON.stringify(draft) }); setValidation(payload); if (payload.valid) next(); } catch (cause) { setError(cause instanceof Error ? cause.message : "无法验证向导"); } };
  const uploadSource = async (file: File) => {
    try {
      if (draft.sourceRevision && !window.confirm("替换原文会创建新的 SourceRevision，并使旧拆分、总结、场景和改写结果失效；历史版本仍会保留。继续吗？")) return;
      setSelectedFile({ file, name: file.name, size: file.size });
      setError(""); setUploadState("uploading"); setUploadMessage("正在读取并上传原文…"); setUploadHash("");
      // Persist the draft before uploading. The debounced autosave below is
      // intentionally user-friendly, but a fast Android document selection
      // can otherwise race it and upload against a draft that does not exist.
      const draftForUpload = {
        ...draft,
        step: 1,
        projectName: draft.projectName || file.name.replace(/\.[^.]+$/, ""),
        sourceId: null,
        sourceRevision: null,
        splitRevision: null,
      };
      const savedDraft = await requestJson<{ draft: WizardDraft }>(`/api/project-wizard/drafts/${draft.id}`, { method: "PUT", body: JSON.stringify(draftForUpload) });
      setDraft({ ...defaultDraft(draft.id), ...savedDraft.draft, mode: savedDraft.draft.mode === "automatic" ? "automatic" : "semi_automatic", rewriteAllocationMode: normalizeRewriteAllocationMode(savedDraft.draft.rewriteAllocationMode), autoRetryCount: Number.isFinite(savedDraft.draft.autoRetryCount) ? Math.max(0, Math.min(10, savedDraft.draft.autoRetryCount)) : 3 });
      const response = await authFetch(`/api/project-wizard/drafts/${draft.id}/source`, { method: "POST", headers: sourceUploadHeaders(file.name), body: await file.arrayBuffer() });
      const payload = await response.json().catch(() => ({})) as { sourceRevision?: { sourceId?: string; source_id?: string; revision: number; hash?: string; blobHash?: string; blob_hash?: string; byteLen?: number; byte_len?: number }; source_revision?: { sourceId?: string; source_id?: string; revision: number; hash?: string; blobHash?: string; blob_hash?: string; byteLen?: number; byte_len?: number }; source?: { hash?: string; byteLen?: number; byte_len?: number }; decode?: { rawSha256?: string; raw_sha256?: string; rawByteLen?: number; raw_byte_len?: number }; error?: string; message?: string };
      const rawRevision = payload.sourceRevision ?? payload.source_revision;
      const sourceRevision = rawRevision ? { sourceId: rawRevision.sourceId ?? rawRevision.source_id ?? "", revision: rawRevision.revision } : undefined;
      if (!response.ok || !sourceRevision) throw new Error(payload.error ?? payload.message ?? `上传失败 (${response.status})`);
      update({ sourceId: sourceRevision.sourceId, sourceRevision: sourceRevision.revision, splitRevision: null });
      const confirmedBytes = rawRevision?.byteLen ?? rawRevision?.byte_len ?? payload.source?.byteLen ?? payload.source?.byte_len ?? payload.decode?.rawByteLen ?? payload.decode?.raw_byte_len ?? file.size;
      setUploadHash(payload.decode?.rawSha256 ?? payload.decode?.raw_sha256 ?? payload.source?.hash ?? rawRevision?.hash ?? rawRevision?.blobHash ?? rawRevision?.blob_hash ?? ""); setUploadState("success"); setUploadMessage(`服务器已确认 ${file.name}（${confirmedBytes.toLocaleString()} bytes）`);
    } catch (cause) {
      setUploadState("error"); setUploadMessage(cause instanceof Error ? cause.message : "原文上传失败"); setError("");
    }
  };
  const chooseMobileSource = async () => { try { setError(""); await uploadSource(await mobilePickDocument()); } catch (cause) { setUploadState("error"); setUploadMessage(cause instanceof Error ? cause.message : "无法从系统文档选择原文"); } };
  const create = async () => { try { setLoading(true); setError(""); const rewriteTemplateId = draft.rewriteTemplateId ?? draft.templateId; const summaryTemplateId = draft.summaryTemplateId ?? rewriteTemplateId; const rewriteTemplateRevision = draft.rewriteTemplateRevision ?? draft.templateRevision; const summaryTemplateRevision = draft.summaryTemplateRevision ?? rewriteTemplateRevision; const payload = await requestJson<{ project: { id: string } }>("/api/project-wizard/create", { method: "POST", body: JSON.stringify({ ...draft, modelId: draft.rewriteModelId ?? draft.modelId, rewriteModelId: draft.rewriteModelId ?? draft.modelId, summaryModelId: draft.summaryModelId ?? draft.rewriteModelId ?? draft.modelId, templateId: rewriteTemplateId, templateRevision: rewriteTemplateRevision, rewriteTemplateId, rewriteTemplateRevision, summaryTemplateId, summaryTemplateRevision }) }); window.localStorage.removeItem("renovel-project-wizard"); onWorkspace(payload.project.id); } catch (cause) { setError(cause instanceof Error ? cause.message : "创建失败，请检查输入"); } finally { setLoading(false); } };
  const rewriteModelId = draft.rewriteModelId ?? draft.modelId;
  const summaryModelId = draft.summaryModelId ?? rewriteModelId;
  const selectedRewriteModel = models.find((model) => model.id === rewriteModelId);
  const selectedSummaryModel = models.find((model) => model.id === summaryModelId);
  const rewriteTemplateId = draft.rewriteTemplateId ?? draft.templateId;
  const summaryTemplateId = draft.summaryTemplateId ?? rewriteTemplateId;
  const rewriteTemplateRevision = draft.rewriteTemplateRevision ?? draft.templateRevision;
  const summaryTemplateRevision = draft.summaryTemplateRevision ?? rewriteTemplateRevision;
  const selectedRewriteTemplate = templates.find((template) => template.id === rewriteTemplateId);
  const selectedSummaryTemplate = templates.find((template) => template.id === summaryTemplateId);
  return <section className="wizard-shell" aria-label="六步工程创建向导"><div className="wizard-header"><div><p className="eyebrow">工程创建</p><h1>建立可追溯的项目快照</h1><p className="page-description">每一步都会保存草稿。创建后模型、模板、原文和拆分版本可以独立复现。</p></div><Button variant="quiet" onClick={onClose}>退出向导</Button></div><ol className="wizard-progress" aria-label="创建步骤">{wizardSteps.map((label, index) => <li className={draft.step === index + 1 ? "wizard-step-active" : draft.step > index + 1 ? "wizard-step-complete" : ""} key={label}><span>{index + 1}</span><small>{label}</small></li>)}</ol><Card className="wizard-card">{catalogError ? <div className="wizard-catalog-error" role="alert"><p>模型或模板列表加载失败：{catalogError}</p><Button variant="secondary" size="sm" onClick={() => void loadCatalog()} loading={catalogLoading}>重试加载</Button></div> : null}
    {draft.step === 1 ? <div className="wizard-form"><h2>导入 TXT 原文</h2><p className="field-hint">原文件会复制到应用管理区域，保留原始字节和文件名。</p><div className="wizard-file-picker"><div className="field"><label htmlFor="wizard-source-file">选择或替换文件</label><input id="wizard-source-file" className="text-input wizard-file-input" type="file" accept=".txt,text/plain" disabled={uploadState === "uploading"} onChange={(event) => { const file = event.target.files?.[0]; if (file) void uploadSource(file); }} />{isAndroidRuntime() ? <Button variant="secondary" type="button" onClick={() => void chooseMobileSource()} disabled={uploadState === "uploading"}>从系统文档选择</Button> : null}</div>{selectedFile ? <div className={`wizard-file-status wizard-file-status-${uploadState}`} role="status"><div><strong>{selectedFile.name}</strong><span>{selectedFile.size.toLocaleString()} bytes</span></div>{uploadState === "uploading" ? <LoadingState label="上传中" /> : uploadState === "success" ? <><StatusBadge tone="success">已上传</StatusBadge><span>{uploadMessage}</span>{uploadHash ? <small>SHA-256 {uploadHash.slice(0, 12)}…</small> : null}</> : uploadState === "error" ? <><StatusBadge tone="danger">失败</StatusBadge><span>{uploadMessage}</span><Button variant="secondary" size="sm" onClick={() => void uploadSource(selectedFile.file)}>重试</Button></> : <StatusBadge tone="neutral">待上传</StatusBadge>}</div> : uploadState === "error" ? <div className="wizard-file-status wizard-file-status-error" role="alert"><StatusBadge tone="danger">失败</StatusBadge><span>{uploadMessage}</span></div> : <p className="wizard-file-placeholder">尚未选择文件。请选择 TXT 原文后再继续。</p>}<p className="field-hint">替换文件会清除下游拆分预览。Android 使用系统文档授权读取 content URI。</p></div><TextField label="原文 ID（已有版本可直接粘贴）" value={draft.sourceId ?? ""} onChange={(event) => update({ sourceId: event.target.value || null })} placeholder="粘贴原文 UUID" /><p className="field-hint">当前版本：{draft.sourceRevision ?? "未知"}</p></div> : null}
    {draft.step === 2 ? <div className="wizard-form"><h2>拆分规则与预览</h2><p className="field-hint">服务端先生成可复现的边界预览，确认后才会保存拆分修订。预览只展示结构元数据，不展示原文正文。</p><WizardSplit request={requestJson} sourceId={draft.sourceId} sourceRevision={draft.sourceRevision} onConfirmed={(splitRevision) => update({ splitRevision })} /></div> : null}
    {draft.step === 3 ? <div className="wizard-form"><h2>解析信息与项目命名</h2><p className="field-hint">解析信息来自文件或用户输入；未知字段保持“未知”，不会从文件名猜作者。</p><TextField label="解析出的书名" value={draft.parsedTitle ?? ""} onChange={(event) => update({ parsedTitle: event.target.value || null })} placeholder="未知" /><TextField label="作者" value={draft.parsedAuthor ?? ""} onChange={(event) => update({ parsedAuthor: event.target.value || null })} placeholder="未知" /><TextField label="项目名称" value={draft.projectName} onChange={(event) => update({ projectName: event.target.value })} placeholder="例如：雾港来信" autoFocus /><TextField label="编码" value={draft.detectedEncoding ?? ""} onChange={(event) => update({ detectedEncoding: event.target.value || null })} placeholder="UTF-8 / GB18030 / 未知" /></div> : null}
    {draft.step === 4 ? <div className="wizard-form">
      <div className="wizard-title-row"><div><h2>模型、处理模式与目标</h2><p className="field-hint">半自动模式保留阶段审核；自动模式会按章节持续推进改写。项目创建后模式保持不变。</p></div><Button variant="secondary" size="sm" onClick={() => setModelDialog(true)}>内联新增模型</Button></div>
      <SegmentedControl label="运行模式" options={[{ value: "semi_automatic", label: "半自动模式", description: "分阶段审核后进入下一步" }, { value: "automatic", label: "自动模式", description: "章节完成后立即排队改写" }]} value={draft.mode} onChange={(value) => update({ mode: value as WizardDraft["mode"] })} />
      {catalogLoading ? <LoadingState label="正在加载模型列表" /> : models.length ? <><WizardModelChoice label="总结模型" hint="负责章节总结和场景识别。" models={models} selectedId={summaryModelId} onSelect={(modelId) => update({ summaryModelId: modelId })} /><WizardModelChoice label="改写模型" hint="负责生成最终正文 replacement。" models={models} selectedId={rewriteModelId} onSelect={(modelId) => update({ rewriteModelId: modelId, modelId })} /></> : <EmptyState title="还没有可用模型" description="添加一个模型后返回向导继续。" action={<Button onClick={() => setModelDialog(true)}>新增模型</Button>} />}
      <SegmentedControl label="字数分配模式" options={[{ value: "proportional", label: "按原文比例", description: "默认模式，不调用分配模型，按片段原文字数分配" }, { value: "model", label: "模型分配", description: "由总结模型为各场景规划字数" }]} value={draft.rewriteAllocationMode} onChange={(value) => update({ rewriteAllocationMode: value as WizardDraft["rewriteAllocationMode"] })} />
      <div className="wizard-grid">
        <TextField label="并发数" type="number" min={1} max={64} value={draft.concurrency} onChange={(event) => update({ concurrency: Number(event.target.value) })} hint="1–64 个并行任务" />
        <TextField label="章节计划加料总字数" type="number" min={300} max={20000} value={draft.targetCharacters} onChange={(event) => update({ targetCharacters: Number(event.target.value) })} hint="按所选模式分配给参与改写的场景；上下限会调整最终总数。范围 300～20000 字，含标点不含空白。" />
        <TextField label="每场景最低加料字数" type="number" min={0} max={20000} step={1} value={draft.minSceneExpansionCharacters ?? 150} onChange={(event) => update({ minSceneExpansionCharacters: Number(event.target.value) })} hint="低于此值的场景补至此值，可能使最终总数超过计划值；0 表示关闭保底。" />
        <TextField label="每场景最高加料字数" type="number" min={0} max={20000} step={1} value={draft.maxSceneExpansionCharacters ?? 0} onChange={(event) => update({ maxSceneExpansionCharacters: Number(event.target.value) })} hint="高于此值的场景按此值限额；0 表示不限制上限。启用时不能低于最低值。" />
        <TextField label="重试次数" type="number" min={0} max={10} value={draft.autoRetryCount} onChange={(event) => update({ autoRetryCount: Math.max(0, Math.min(10, Number(event.target.value))) })} hint="自动改写时每个场景独立计数；其他流程按章节计数。默认 3 次；0 表示不重试" />
      </div>
    </div> : null}
    {draft.step === 5 ? <div className="wizard-form"><h2>选择阶段模板并冻结项目副本</h2><p className="field-hint">总结和改写分别绑定模板修订；旧项目只填写一个模板时会自动复用到两个阶段。</p>{catalogLoading ? <LoadingState label="正在加载模板列表" /> : templates.length ? <div className="wizard-template-roles"><div><h3>总结模板</h3><p className="field-hint">负责章节总结、场景识别和字数规划。</p><div className="choice-list">{templates.map((template) => <button type="button" className={`choice-card ${summaryTemplateId === template.id ? "choice-card-selected" : ""}`} key={`summary-${template.id}`} onClick={() => update({ summaryTemplateId: template.id, summaryTemplateRevision: template.currentRevision })}><strong>{template.name}</strong><span>修订 {template.currentRevision}{template.version ? ` · ${template.version}` : ""}</span></button>)}</div></div><div><h3>改写模板</h3><p className="field-hint">负责正文 replacement 的系统、通用和场景规则。</p><div className="choice-list">{templates.map((template) => <button type="button" className={`choice-card ${rewriteTemplateId === template.id ? "choice-card-selected" : ""}`} key={`rewrite-${template.id}`} onClick={() => update({ templateId: template.id, templateRevision: template.currentRevision, rewriteTemplateId: template.id, rewriteTemplateRevision: template.currentRevision })}><strong>{template.name}</strong><span>修订 {template.currentRevision}{template.version ? ` · ${template.version}` : ""}</span></button>)}</div></div></div> : <EmptyState title="还没有可用模板" description="先在模板库创建一个模板，再回到这里。" />}</div> : null}
    {draft.step === 6 ? <div className="wizard-form"><h2>最终确认</h2><p className="field-hint">创建会在一个事务中完成。重复点击创建使用同一个幂等键，不会产生第二个项目。</p><dl className="wizard-summary"><div><dt>项目</dt><dd>{draft.projectName || "未命名"}</dd></div><div><dt>文件与编码</dt><dd>{draft.sourceId ? `${draft.sourceId} · ${draft.detectedEncoding ?? "未知编码"}` : "未选择"}</dd></div><div><dt>拆分</dt><dd>原文 {draft.sourceRevision ?? "?"} / 拆分 {draft.splitRevision ?? "?"}</dd></div><div><dt>处理模式</dt><dd>{draft.mode === "automatic" ? "自动模式" : "半自动模式"}</dd></div><div><dt>字数分配</dt><dd>{draft.rewriteAllocationMode === "model" ? "模型分配" : "按原文比例"}</dd></div><div><dt>总结模型</dt><dd>{selectedSummaryModel?.displayName ?? "未选择"}</dd></div><div><dt>改写模型</dt><dd>{selectedRewriteModel?.displayName ?? "未选择"}</dd></div><div><dt>总结模板</dt><dd>{selectedSummaryTemplate ? `${selectedSummaryTemplate.name} · 修订 ${summaryTemplateRevision}` : "未选择"}</dd></div><div><dt>改写模板</dt><dd>{selectedRewriteTemplate ? `${selectedRewriteTemplate.name} · 修订 ${rewriteTemplateRevision}` : "未选择"}</dd></div><div><dt>自动参数</dt><dd>{draft.targetCharacters} 字／章 · 场景最低 {draft.minSceneExpansionCharacters ?? 150} 字 · 场景最高 {draft.maxSceneExpansionCharacters ? `${draft.maxSceneExpansionCharacters} 字` : "不限"} · 并发 {draft.concurrency} · 重试 {draft.autoRetryCount} 次 · Web/本地存储</dd></div></dl></div> : null}
    {error ? <p className="field-error" role="alert">{error}</p> : null}{validation?.errors.length ? <p className="field-error" role="alert">{validation.errors.join("；")}</p> : null}<div className="wizard-actions">{draft.step > 1 ? <Button variant="quiet" onClick={back}>上一步</Button> : <span />}{draft.step < 6 ? <Button onClick={next} disabled={(draft.step === 1 && !draft.sourceId) || (draft.step === 2 && !draft.splitRevision) || (draft.step === 3 && !draft.projectName.trim()) || (draft.step === 4 && (!rewriteModelId || !summaryModelId)) || (draft.step === 5 && (!rewriteTemplateId || !summaryTemplateId))}>下一步</Button> : null}{draft.step === 6 ? <><Button variant="secondary" onClick={back}>返回修改</Button><Button onClick={() => void create()} loading={loading}>创建工程并进入工作台</Button></> : null}</div></Card><Modal open={modelDialog} onClose={() => setModelDialog(false)} title="新增模型" description="新增后会自动回到当前模型步骤。"><InlineModelForm onCancel={() => setModelDialog(false)} onCreated={(model) => { setModels((current) => [...current, model]); update({ modelId: model.id, rewriteModelId: rewriteModelId ?? model.id, summaryModelId: summaryModelId ?? model.id }); setModelDialog(false); }} /></Modal></section>;
}
function PlaceholderPage({ title, description, action }: { title: string; description: string; action?: ReactNode }) { return <div className="placeholder-page"><p className="eyebrow">工作空间</p><h1>{title}</h1><p className="page-description">{description}</p><Card className="placeholder-card"><EmptyState title="这里还没有内容" description="后续步骤会把相关内容带到这里。" action={action} /></Card></div>; }

function ProjectSettingsPanel({ projectId }: { projectId: string }) {
  const [settings, setSettings] = useState<ProjectSettings | null>(null);
  const [draft, setDraft] = useState<{ baseJson: string; aiJson: string; strategyJson: string; configJson: string } | null>(null);
  const [models, setModels] = useState<Model[]>([]);
  const [templates, setTemplates] = useState<Template[]>([]);
  const [preview, setPreview] = useState<SettingsImpactPreview | null>(null);
  const [processingMode, setProcessingMode] = useState<WizardDraft["mode"]>("semi_automatic");
  const [processingModeChanged, setProcessingModeChanged] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const load = async () => {
    try {
      const [payload, modelPayload, templatePayload, projectPayload] = await Promise.all([
        requestJson<{ settings: ProjectSettings }>(`/api/projects/${projectId}/settings`),
        requestJson<{ models?: RawModel[] }>("/api/models"),
        requestJson<{ templates?: RawTemplate[] }>("/api/templates"),
        requestJson<{ snapshot?: Record<string, unknown> }>(`/api/projects/${projectId}`),
      ]);
      const strategy = parseConfig(payload.settings.strategyJson);
      const snapshot = readRecord(projectPayload.snapshot);
      const snapshotConfig = parseConfig(snapshot.configJson ?? snapshot.config_json);
      setProcessingMode(normalizeProcessingMode(
        strategy.processingMode ?? strategy.processing_mode
          ?? snapshot.mode ?? snapshot.processingMode ?? snapshotConfig.processingMode ?? snapshotConfig.mode,
      ));
      setProcessingModeChanged(false);
      const nextModels = (modelPayload.models ?? []).map(normalizeModel);
      await hydrateNativeModelCredentials(nextModels);
      setModels(nextModels);
      setTemplates((templatePayload.templates ?? []).map(normalizeTemplate));
      setSettings(payload.settings);
      setDraft({ baseJson: payload.settings.baseJson, aiJson: payload.settings.aiJson, strategyJson: payload.settings.strategyJson, configJson: payload.settings.configJson });
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法读取项目设置"); }
  };
  useEffect(() => { void load(); }, [projectId]);
  useEffect(() => {
    if (!settings || !draft) return;
    const timer = window.setTimeout(() => {
      const strategyJson = processingModeChanged
        ? JSON.stringify({ ...parseConfig(draft.strategyJson), processingMode })
        : draft.strategyJson;
      void requestJson<{ preview: SettingsImpactPreview }>(`/api/projects/${projectId}/settings/impact`, {
        method: "POST",
        body: JSON.stringify({ expectedRevision: settings.revision, ...draft, strategyJson }),
      }).then((payload) => setPreview(payload.preview)).catch((cause) => setError(cause instanceof Error ? cause.message : "无法预览设置影响"));
    }, 250);
    return () => window.clearTimeout(timer);
  }, [projectId, settings, draft, processingMode, processingModeChanged]);
  const update = (field: keyof NonNullable<typeof draft>, value: string) => setDraft((current) => current ? { ...current, [field]: value } : current);
  const templateSelection = (() => {
    const base = parseConfig(draft?.baseJson);
    const rewriteId = readString(base, "rewriteTemplateId", "templateId", "rewrite_template_id", "template_id");
    const summaryId = readString(base, "summaryTemplateId", "summary_template_id") || rewriteId;
    return { rewriteId, summaryId };
  })();
  const updateTemplateRole = async (role: "summary" | "rewrite", templateId: string) => {
    if (!draft) return;
    const template = templates.find((item) => item.id === templateId);
    if (!template) return;
    try {
      setError("");
      const payload = await requestJson<{ document?: unknown }>(`/api/templates/${encodeURIComponent(templateId)}/document`);
      const base = parseConfig(draft.baseJson);
      const strategy = parseConfig(draft.strategyJson);
      if (role === "rewrite") {
        base.templateId = template.id;
        base.templateRevision = template.currentRevision;
        base.rewriteTemplateId = template.id;
        base.rewriteTemplateRevision = template.currentRevision;
        strategy.rewriteTemplateDocument = payload.document ?? {};
        strategy.templateDocument = payload.document ?? {};
      } else {
        base.summaryTemplateId = template.id;
        base.summaryTemplateRevision = template.currentRevision;
        strategy.summaryTemplateDocument = payload.document ?? {};
      }
      setDraft({ ...draft, baseJson: JSON.stringify(base, null, 2), strategyJson: JSON.stringify(strategy, null, 2) });
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法读取所选模板");
    }
  };
  const aiSettings = (() => { try { return readRecord(JSON.parse(draft?.aiJson ?? "{}")); } catch { return {}; } })();
  const strategySettings = parseConfig(draft?.strategyJson);
  const projectAllocationMode = normalizeRewriteAllocationMode(
    strategySettings.rewriteAllocationMode ?? parseConfig(draft?.configJson).rewriteAllocationMode,
  );
  const retryValue = strategySettings.autoRetryCount ?? strategySettings.auto_retry_count;
  const projectRetryCount = typeof retryValue === "number" && Number.isFinite(retryValue)
    ? Math.max(0, Math.min(10, retryValue))
    : 3;
  const rewriteModelId = readString(aiSettings, "rewriteModelId", "modelId", "model_id");
  const summaryModelId = readString(aiSettings, "summaryModelId", "summary_model_id") || rewriteModelId;
  const updateModelRole = (role: "summary" | "rewrite", modelId: string) => setDraft((current) => {
    if (!current) return current;
    let ai: Record<string, unknown> = {};
    try { ai = readRecord(JSON.parse(current.aiJson)); } catch { ai = {}; }
    if (role === "rewrite") {
      ai.modelId = modelId;
      ai.rewriteModelId = modelId;
      for (const key of ["modelRevision", "modelConfig", "provider", "modelName", "displayName", "credentialRef", "rewriteModelRevision", "rewriteModelConfig"]) delete ai[key];
    } else {
      ai.summaryModelId = modelId;
      for (const key of ["summaryModelRevision", "summaryModelConfig"]) delete ai[key];
    }
    return { ...current, aiJson: JSON.stringify(ai, null, 2) };
  });
  const updateProjectBudget = (key: string, value: number) => setDraft((current) => {
    if (!current) return current;
    return { ...current, strategyJson: JSON.stringify({ ...parseConfig(current.strategyJson), [key]: value }, null, 2) };
  });
  const updateProjectAllocationMode = (value: WizardDraft["rewriteAllocationMode"]) => setDraft((current) => {
    if (!current) return current;
    return { ...current, strategyJson: JSON.stringify({ ...parseConfig(current.strategyJson), rewriteAllocationMode: value }, null, 2) };
  });
  const updateProjectRetryCount = (value: number) => setDraft((current) => {
    if (!current) return current;
    const strategy = parseConfig(current.strategyJson);
    strategy.autoRetryCount = Math.max(0, Math.min(10, Number.isFinite(value) ? value : 3));
    return { ...current, strategyJson: JSON.stringify(strategy, null, 2) };
  });
  const save = async () => {
    if (!settings || !draft) return;
    try {
      setBusy(true); setError(""); setNotice("");
      const strategyJson = processingModeChanged
        ? JSON.stringify({ ...parseConfig(draft.strategyJson), processingMode })
        : draft.strategyJson;
      const payload = await requestJson<{ settings: ProjectSettings }>(`/api/projects/${projectId}/settings`, {
        method: "PUT",
        body: JSON.stringify({ expectedRevision: settings.revision, ...draft, strategyJson }),
      });
      setSettings(payload.settings);
      setDraft({ baseJson: payload.settings.baseJson, aiJson: payload.settings.aiJson, strategyJson: payload.settings.strategyJson, configJson: payload.settings.configJson });
      setProcessingModeChanged(false);
      setNotice("项目设置已保存，后续新任务将使用所选处理模式。");
    }
    catch (cause) { setError(cause instanceof Error ? cause.message : "无法保存项目设置"); }
    finally { setBusy(false); }
  };
  if (!settings || !draft) return <Card><LoadingState label="正在读取项目副本设置" /></Card>;
  return <div className="workspace-page">
    <div className="page-heading"><div><p className="eyebrow">项目 / 设置</p><h1>项目独立设置</h1><p className="page-description">这是项目副本，来源版本冻结在修订 {settings.revision}。保存前会列出失效范围。</p></div><Button onClick={() => void save()} loading={busy} disabled={busy || preview?.canSave === false}>保存项目副本</Button></div>
    {error ? <p className="field-error" role="alert">{error}</p> : null}
    {notice ? <p className="field-hint" role="status">{notice}</p> : null}
    {preview?.lock ? <Card className="settings-lock-card"><strong>当前已锁定：{preview.lock.kind}</strong><p>{preview.lock.reason}</p><p>影响章节：{preview.lock.affectedChapters.toLocaleString()} 章。任务完成或停止后才能保存。</p></Card> : null}
    <Card>
      <div className="card-heading"><div><h2>处理模式</h2><p className="field-hint">保存后应用于后续新任务，已启动的任务继续使用原设置。</p></div></div>
      <SegmentedControl label="运行模式" options={[{ value: "semi_automatic", label: "半自动模式", description: "分阶段审核后进入下一步" }, { value: "automatic", label: "自动模式", description: "章节完成后立即排队改写" }]} value={processingMode} onChange={(value) => { setProcessingMode(value); setProcessingModeChanged(true); }} />
    </Card>
    <Card>
      <div className="card-heading"><div><h2>阶段模型</h2><p className="field-hint">总结模型负责总结和场景识别；改写模型负责生成正文。字数分配使用下方选定的模式。</p></div></div>
      <div className="wizard-grid">
        <label className="field"><span>总结模型</span><select className="text-input" value={summaryModelId} onChange={(event) => updateModelRole("summary", event.target.value)}>{models.map((model) => <option key={model.id} value={model.id}>{model.displayName} · {model.modelId}</option>)}</select></label>
        <label className="field"><span>改写模型</span><select className="text-input" value={rewriteModelId} onChange={(event) => updateModelRole("rewrite", event.target.value)}>{models.map((model) => <option key={model.id} value={model.id}>{model.displayName} · {model.modelId}</option>)}</select></label>
      </div>
    </Card>
    <Card>
      <div className="card-heading"><div><h2>阶段模板</h2><p className="field-hint">选择后会把对应模板修订复制到项目设置；已有项目的历史运行保持原快照。</p></div></div>
      <div className="wizard-grid">
        <label className="field"><span>总结模板</span><select className="text-input" value={templateSelection.summaryId} onChange={(event) => void updateTemplateRole("summary", event.target.value)}>{templates.map((template) => <option key={`summary-${template.id}`} value={template.id}>{template.name} · 修订 {template.currentRevision}</option>)}</select></label>
        <label className="field"><span>改写模板</span><select className="text-input" value={templateSelection.rewriteId} onChange={(event) => void updateTemplateRole("rewrite", event.target.value)}>{templates.map((template) => <option key={`rewrite-${template.id}`} value={template.id}>{template.name} · 修订 {template.currentRevision}</option>)}</select></label>
      </div>
    </Card>
    <Card>
      <div className="card-heading"><div><h2>字数分配</h2><p className="field-hint">按原文比例模式不调用分配模型；模型分配模式会调用总结模型。两种模式都应用场景字数上下限。</p></div></div>
      <label className="field"><span>字数分配模式</span><select className="text-input" value={projectAllocationMode} disabled={Boolean(preview?.lock)} onChange={(event) => updateProjectAllocationMode(normalizeRewriteAllocationMode(event.target.value))}><option value="proportional">按原文比例（默认）</option><option value="model">模型分配</option></select></label>
    </Card>
    <Card>
      <div className="card-heading"><div><h2>基础配置</h2><p className="field-hint">项目级重试次数对总结、识别、场景分配和正文改写分别计数；模型间隔在模型管理中独立设置。</p></div></div>
      <div className="wizard-grid">
        <TextField label="章节计划加料总字数" type="number" min={300} max={20000} step={1} disabled={Boolean(preview?.lock)} value={Number(strategySettings.targetCharacters ?? parseConfig(draft.configJson).targetCharacters ?? 1000)} onChange={(event) => updateProjectBudget("targetCharacters", Number(event.target.value))} hint="每章按所选模式分配给参与改写的场景；上下限会调整最终总数。" />
        <TextField label="每场景最低加料字数" type="number" min={0} max={20000} step={1} disabled={Boolean(preview?.lock)} value={Number(strategySettings.minSceneExpansionCharacters ?? parseConfig(draft.configJson).minSceneExpansionCharacters ?? 150)} onChange={(event) => updateProjectBudget("minSceneExpansionCharacters", Number(event.target.value))} hint="低于此值时补足，可能使最终总数超过计划值；0 表示关闭保底。" />
        <TextField label="每场景最高加料字数" type="number" min={0} max={20000} step={1} disabled={Boolean(preview?.lock)} value={Number(strategySettings.maxSceneExpansionCharacters ?? parseConfig(draft.configJson).maxSceneExpansionCharacters ?? 0)} onChange={(event) => updateProjectBudget("maxSceneExpansionCharacters", Number(event.target.value))} hint="高于此值时限额；0 表示不限。启用时不能低于最低值。" />
        <TextField label="重试次数" type="number" min={0} max={10} value={projectRetryCount} onChange={(event) => updateProjectRetryCount(Number(event.target.value))} hint="默认 3 次，0 表示不自动重试。保存后对后续执行生效。" />
      </div>
    </Card>
    <Card><div className="settings-json-grid"><label>基础设置<textarea className="text-input settings-json" value={draft.baseJson} onChange={(event) => update("baseJson", event.target.value)} /></label><label>AI 设置<textarea className="text-input settings-json" value={draft.aiJson} onChange={(event) => update("aiJson", event.target.value)} /></label><label>策略设置<textarea className="text-input settings-json" value={draft.strategyJson} onChange={(event) => update("strategyJson", event.target.value)} /></label><label>项目配置快照<textarea className="text-input settings-json" value={draft.configJson} onChange={(event) => update("configJson", event.target.value)} /></label></div></Card>
    {preview ? <Card><div className="card-heading"><div><h2>保存前影响预览</h2><p className="field-hint">只会追加新 config revision，不会原地删除历史结果。</p></div><StatusBadge tone={preview.canSave ? "success" : "warning"}>{preview.canSave ? "可以保存" : "等待锁释放或版本更新"}</StatusBadge></div>{preview.changedFields.length ? <p className="field-hint">变化字段：{preview.changedFields.join("、")}</p> : <p className="field-hint">尚未检测到变化。</p>}<ul className="settings-impact-list">{preview.impacts.map((impact) => <li key={impact.kind}><strong>{impact.kind}</strong><span>{impact.reason}</span><span>{impact.affectedChapters.toLocaleString()} 章 · {impact.affectedResults.toLocaleString()} 个结果</span></li>)}</ul></Card> : null}
  </div>;
}

function SummaryWorkspace({ projectId }: { projectId: string }) {
  const [snapshot, setSnapshot] = useState<ProjectSnapshotData | null>(null);
  const [result, setResult] = useState<SummaryResult | null>(null);
  const [selected, setSelected] = useState<{ chapterId: string; summary: string; identification: string; historyCount: number } | null>(null);
  const [reviewChapterIds, setReviewChapterIds] = useState<string[]>([]);
  const [candidates, setCandidates] = useState<SceneCandidateResponse[]>([]);
  const [decisions, setDecisions] = useState<Record<string, "approve" | "reject"> >({});
  const [overrides, setOverrides] = useState<Record<string, SceneAnchorOverride>>({});
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const load = async () => {
    try {
      setError(""); setNotice("");
      const project = await requestJson<{ snapshot: ProjectSnapshotData }>(`/api/projects/${projectId}`);
      setSnapshot(project.snapshot);
      const runs = await requestJson<{ runs: SummaryRunResponse[] }>(`/api/projects/${projectId}/summary-runs`);
      const latest = runs.runs.at(-1);
      if (latest) setResult(await requestJson<SummaryResult>(`/api/summary-runs/${latest.id}`));
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法读取总结状态"); }
  };
  useEffect(() => { void load(); }, [projectId]);
  const start = async () => {
    if (!snapshot) return;
    try {
      setBusy(true); setError(""); setNotice("");
      const payload = await requestJson<{ run: SummaryRunResponse }>(`/api/projects/${projectId}/summary-runs`, { method: "POST", body: JSON.stringify({ sourceId: snapshot.sourceId, sourceRevision: snapshot.sourceRevision, splitRevision: snapshot.splitRevision, snapshotJson: JSON.stringify(snapshot), idempotencyKey: newId(), options: {} }) });
      setResult(await requestJson<SummaryResult>(`/api/summary-runs/${payload.run.id}/process`, { method: "POST" }));
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法开始总结"); } finally { setBusy(false); }
  };
  const control = async (action: "stop" | "continue" | "") => {
    if (!result) return;
    try { setBusy(true); setError(""); setNotice(""); const path = action ? `/api/summary-runs/${result.run.id}/${action}` : `/api/summary-runs/${result.run.id}`; if (action) await requestJson<{ run: SummaryRunResponse }>(path, { method: "POST" }); setResult(await requestJson<SummaryResult>(`/api/summary-runs/${result.run.id}`)); } catch (cause) { setError(cause instanceof Error ? cause.message : "无法更新总结状态"); } finally { setBusy(false); }
  };
  const loadCandidates = async (chapterIds: string[]) => {
    if (!result || !chapterIds.length) { setCandidates([]); return; }
    const query = chapterIds.map((chapterId) => `chapterIds=${encodeURIComponent(chapterId)}`).join("&");
    const payload = await requestJson<{ candidates: SceneCandidateResponse[] }>(`/api/summary-runs/${result.run.id}/scene-candidates?${query}`);
    setCandidates(payload.candidates);
    setDecisions(Object.fromEntries(payload.candidates.map((candidate) => [candidate.id, candidate.decision === "rejected" || candidate.reviewRequired ? "reject" : "approve"])));
    setOverrides(Object.fromEntries(payload.candidates.map((candidate) => {
      const source = candidate.source as { categoryId?: unknown; startParagraphId?: unknown; endParagraphId?: unknown; startQuote?: unknown; endQuote?: unknown };
      return [candidate.id, {
        categoryId: typeof source.categoryId === "string" ? source.categoryId : "default",
        startParagraphId: typeof source.startParagraphId === "string" ? source.startParagraphId : "",
        endParagraphId: typeof source.endParagraphId === "string" ? source.endParagraphId : "",
        startQuote: typeof source.startQuote === "string" ? source.startQuote : "",
        endQuote: typeof source.endQuote === "string" ? source.endQuote : "",
      } satisfies SceneAnchorOverride];
    })));
  };
  const toggleReviewChapter = (chapterId: string, checked: boolean) => {
    const next = checked ? [...new Set([...reviewChapterIds, chapterId])] : reviewChapterIds.filter((id) => id !== chapterId);
    setReviewChapterIds(next);
    if (selected) void loadCandidates(next).catch((cause: unknown) => setError(cause instanceof Error ? cause.message : "无法读取场景候选"));
  };
  const inspect = async (taskId: string, chapterId: string) => {
    try {
      setError(""); setNotice("");
      const [current, history] = await Promise.all([
        requestJson<{ revision: { summaryJson?: string | null; identificationJson?: string | null } }>(`/api/summary-chapters/${taskId}`),
        requestJson<{ revisions: unknown[] }>(`/api/summary-chapters/${taskId}/history`),
      ]);
      setSelected({ chapterId, summary: current.revision.summaryJson ?? "{}", identification: current.revision.identificationJson ?? "{}", historyCount: history.revisions.length });
      const nextChapterIds = reviewChapterIds.includes(chapterId) ? reviewChapterIds : [...reviewChapterIds, chapterId];
      setReviewChapterIds(nextChapterIds);
      if (result) {
        await loadCandidates(nextChapterIds);
      }
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法读取摘要版本"); }
  };
  const submitReview = async () => {
    if (!result || !selected || !reviewChapterIds.length || !candidates.length) return;
    try {
      setBusy(true); setError(""); setNotice("");
      const categoryIds = [...new Set(candidates.map((candidate) => {
        return overrides[candidate.id]?.categoryId || "default";
      }))];
      const payload = await requestJson<{ set: unknown }>(`/api/summary-runs/${result.run.id}/approved-scenes`, {
        method: "POST",
        body: JSON.stringify({ sourceRevision: result.run.sourceRevision, splitRevision: result.run.splitRevision, chapterIds: reviewChapterIds, categories: categoryIds.map((id) => ({ id, name: id, rule: "用户审核通过的原文场景", enabled: true })), decisions: candidates.map((candidate) => ({ candidateId: candidate.id, action: decisions[candidate.id] ?? "reject", ...(overrides[candidate.id] ?? {}) })) }),
      });
      setNotice(`审核集合已保存（${JSON.stringify(payload.set).length} 字节）`);
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法保存场景审核"); } finally { setBusy(false); }
  };
  const canStop = result?.run.status === "queued" || result?.run.status === "running";
  const canContinue = result?.run.status === "paused" || result?.run.status === "stopping";
  return <div className="workspace-page"><div className="page-heading"><div><p className="eyebrow">工作空间 / 内容总结</p><h1>章节总结与场景证据</h1><p className="page-description">总结和原文识别分别记录。每章绑定源文 hash、快照和历史版本。</p></div><div className="wizard-actions"><Button onClick={() => void start()} loading={busy} disabled={!snapshot}>开始总结</Button>{result && (canStop || canContinue) ? <Button variant="secondary" onClick={() => void control(canContinue ? "continue" : "stop")} disabled={busy}>{canContinue ? "继续" : "停止"}</Button> : null}<Button variant="quiet" onClick={() => void control("")} disabled={!result || busy}>检查状态</Button></div></div>{error ? <p className="field-error" role="alert">{error}</p> : null}{notice ? <p className="field-hint" role="status">{notice}</p> : null}{result?.warnings.length ? <Card><strong>上下文预算提示</strong>{result.warnings.map((warning) => <p className="field-hint" key={`${warning.chapterId}-${warning.warning}`}>{warning.chapterId}：{warning.warning}（{warning.estimatedChars}/{warning.budgetChars}）</p>)}</Card> : null}<Card><div className="card-heading"><div><p className="eyebrow">运行状态</p><h2>{result?.run.status ?? "尚未开始"}</h2></div>{result ? <StatusBadge tone={result.run.status === "completed" ? "success" : result.run.status === "completed_with_issues" ? "warning" : "neutral"}>{result.run.status}</StatusBadge> : null}</div>{result?.chapters.length ? <><div className="field-hint">待审核章节：{reviewChapterIds.length ? `${reviewChapterIds.length} 章` : "尚未选择"}<label><input type="checkbox" checked={reviewChapterIds.length === result.chapters.length && result.chapters.length > 0} onChange={(event) => { const next = event.target.checked ? result.chapters.map((chapter) => chapter.chapterId) : []; setReviewChapterIds(next); if (selected) void loadCandidates(next).catch((cause: unknown) => setError(cause instanceof Error ? cause.message : "无法读取场景候选")); }} /> 全选</label></div><ol className="summary-chapter-list">{result.chapters.map((chapter) => <li key={chapter.id}><label><input type="checkbox" aria-label={`选择${chapter.chapterId}审核`} checked={reviewChapterIds.includes(chapter.chapterId)} onChange={(event) => toggleReviewChapter(chapter.chapterId, event.target.checked)} /><strong>{chapter.chapterId}</strong></label><div><span>源文 {chapter.sourceHash.slice(0, 12)} · 快照 {chapter.snapshotHash.slice(0, 12)}</span><span className="field-hint">总结：{chapter.summaryStatus}；识别：{chapter.identificationStatus}</span></div><StatusBadge tone={chapter.status === "succeeded" ? "success" : chapter.status === "failed" ? "danger" : "neutral"}>{chapter.status}</StatusBadge><Button variant="quiet" size="sm" onClick={() => void inspect(chapter.id, chapter.chapterId)} disabled={!chapter.currentRevisionId}>查看摘要与证据</Button></li>)}</ol></> : <EmptyState title="等待章节任务" description="开始后按章节顺序查看总结和原文证据状态。" />}</Card>{selected ? <><Card><div className="card-heading"><h2>{selected.chapterId} 当前版本（已选 {reviewChapterIds.length} 章；历史 {selected.historyCount}）</h2><Button variant="quiet" size="sm" onClick={() => setSelected(null)}>关闭</Button></div><p className="field-hint">人物、关键事件、剧情</p><pre className="summary-output">{selected.summary}</pre><p className="field-hint">原文场景证据与定位</p><pre className="summary-output">{selected.identification}</pre></Card><Card><div className="card-heading"><div><h2>场景审核</h2><p className="field-hint">证据范围由段落锚点解析；需要复核的候选不能直接进入改写计划。</p></div><Button onClick={() => void submitReview()} disabled={busy || !reviewChapterIds.length || !candidates.length}>保存审核结果</Button></div>{candidates.length ? candidates.map((candidate) => { const source = candidate.source as { categoryId?: unknown; startParagraphId?: unknown; endParagraphId?: unknown; startQuote?: unknown; endQuote?: unknown }; const override = overrides[candidate.id] ?? { categoryId: "default", startParagraphId: "", endParagraphId: "", startQuote: "", endQuote: "" }; const update = (field: keyof SceneAnchorOverride, value: string) => setOverrides((current) => ({ ...current, [candidate.id]: { ...override, [field]: value } })); return <div className="summary-scene-review" key={candidate.id}><div><strong>{String(source.categoryId ?? "未分类")}</strong><span className="field-hint">{candidate.chapterId} · {String(source.startParagraphId ?? "?")} → {String(source.endParagraphId ?? "?")}</span>{candidate.highlight ? <p><mark>{candidate.highlight.text}</mark></p> : <p className="field-error">找不到唯一原文证据，需要调整范围</p>}<div className="scene-anchor-fields"><label>类别<input className="text-input" value={override.categoryId} onChange={(event) => update("categoryId", event.target.value)} /></label><label>起始段落<input className="text-input" value={override.startParagraphId} onChange={(event) => update("startParagraphId", event.target.value)} /></label><label>结束段落<input className="text-input" value={override.endParagraphId} onChange={(event) => update("endParagraphId", event.target.value)} /></label><label>起始引用<input className="text-input" value={override.startQuote} onChange={(event) => update("startQuote", event.target.value)} /></label><label>结束引用<input className="text-input" value={override.endQuote} onChange={(event) => update("endQuote", event.target.value)} /></label></div></div><div className="wizard-actions"><Button variant={decisions[candidate.id] === "approve" ? "secondary" : "quiet"} size="sm" onClick={() => setDecisions((current) => ({ ...current, [candidate.id]: "approve" }))}>确认</Button><Button variant={decisions[candidate.id] === "reject" ? "secondary" : "quiet"} size="sm" onClick={() => setDecisions((current) => ({ ...current, [candidate.id]: "reject" }))}>驳回</Button></div></div>; }) : <EmptyState title="没有待审核场景" description="当前章节没有可供用户确认的原文候选。" />}</Card></> : null}</div>;
}

function AuthenticatedApp() {
  const [mobileNotice, setMobileNotice] = useState("");
  useEffect(() => {
    if (!isNativeRuntime()) return;
    let active = true;
    let unlisten: (() => void) | undefined;
    void listenNativeClose((notice) => {
      if (window.confirm(notice.message)) {
        void nativeInvoke("native_confirm_close");
      } else {
        void nativeInvoke("native_cancel_close");
      }
    }).then((cleanup) => {
      if (active) unlisten = cleanup;
      else cleanup();
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);
  useEffect(() => {
    if (!isAndroidRuntime()) return;
    let active = true;
    let unlisten: (() => void) | undefined;
    void listenMobileLifecycle((lifecycle) => {
      if (!active) return;
      void nativeInvoke("native_mobile_lifecycle", { lifecycle }).catch(() => undefined);
      setMobileNotice(lifecycle === "background" ? "应用已进入后台；创作任务开启后台保护并持续保存结果。" : lifecycle === "low_memory" ? "系统内存紧张；请先回到前台，已保存快照可用于恢复。" : "应用已回到前台，可以继续操作。" );
    }).then((cleanup) => {
      if (active) unlisten = cleanup;
      else cleanup();
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);
  return <NovelWorkbench requestJson={requestJson} authFetch={authFetch} />;
}

export default function App() {
  // Native hosts expose a process-local API and do not use the Web host's
  // remote session gate. Keeping this branch here prevents desktop/Android
  // builds from waiting on a browser cookie that the local runtime does not
  // require, while the Web app keeps its password bootstrap flow.
  return isNativeRuntime() ? <AuthenticatedApp /> : <AuthGate><AuthenticatedApp /></AuthGate>;
}
