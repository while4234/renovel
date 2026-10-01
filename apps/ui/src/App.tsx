import { useEffect, useState, type ReactNode } from "react";
import type { RuntimeResponse, SceneCandidateResponse, SummaryChapterResponse, SummaryRunResponse } from "@renovel/contracts";
import { Button, Card, EmptyState, ErrorState, LoadingState, Modal, SegmentedControl, StatusBadge, TextField, Tooltip } from "./components/ui";
import { Workbench } from "./workbench";
import { appFetch, isAndroidRuntime, isNativeRuntime, listenMobileLifecycle, listenNativeClose, mobilePickDocument, nativeInvoke } from "./native";

declare global {
  interface Window { __RENOVEL_CSRF_TOKEN__?: string | null }
}

type ConnectionState = "connecting" | "connected" | "unavailable";
type Theme = "light" | "dark" | "system";
type Page = "overview" | "projects" | "templates" | "settings";
type Model = { id: string; displayName: string; provider: string; modelId: string; revision: number };
type Template = { id: string; name: string; currentRevision: number };
type WizardDraft = {
  id: string; step: number; projectName: string; parsedTitle: string | null; parsedAuthor: string | null; detectedEncoding: string | null; sourceId: string | null; sourceRevision: number | null;
  splitRevision: number | null; modelId: string | null; templateId: string | null; templateRevision: number | null;
  mode: "automatic"; concurrency: number; targetCharacters: number; idempotencyKey: string;
  createdAt: number; updatedAt: number; revision: number;
};
type ProjectSnapshotData = { id: string; sourceId: string; sourceRevision: number; splitRevision: number; configJson?: string };
type ProjectSettings = { id: string; projectId: string; revision: number; baseJson: string; aiJson: string; strategyJson: string; configJson: string; updatedAt: number };
type SettingsImpactPreview = { projectId: string; currentRevision: number; expectedRevision: number; changedFields: string[]; impacts: { kind: string; affectedChapters: number; affectedResults: number; reason: string }[]; lock: { kind: string; reason: string; affectedChapters: number } | null; canSave: boolean };
type SummaryResult = { run: SummaryRunResponse; chapters: SummaryChapterResponse[]; warnings: { chapterId: string; warning: string; estimatedChars: number; budgetChars: number }[] };
type SceneAnchorOverride = { categoryId: string; startParagraphId: string; endParagraphId: string; startQuote: string; endQuote: string };

const navigation = [
  { id: "overview", label: "概览", icon: "⌂" }, { id: "projects", label: "项目", icon: "▣" },
  { id: "templates", label: "模板", icon: "◇" }, { id: "settings", label: "设置", icon: "⚙" },
] as const;
const wizardSteps = ["导入原文", "拆分预览", "解析信息", "模型与目标", "模板", "最终确认"];
const newId = () => globalThis.crypto?.randomUUID?.() ?? `draft-${Date.now()}`;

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
  return appFetch(url, { ...init, headers, credentials: "include" });
}

function readTheme(): Theme {
  if (typeof window === "undefined") return "system";
  const stored = window.localStorage.getItem("renovel-theme");
  return stored === "light" || stored === "dark" || stored === "system" ? stored : "system";
}
function defaultDraft(id = newId()): WizardDraft {
  return { id, step: 1, projectName: "", parsedTitle: null, parsedAuthor: null, detectedEncoding: null, sourceId: null, sourceRevision: null, splitRevision: null, modelId: null, templateId: null, templateRevision: null, mode: "automatic", concurrency: 4, targetCharacters: 5000, idempotencyKey: "", createdAt: 0, updatedAt: 0, revision: 0 };
}
async function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await authFetch(url, init);
  const payload = await response.json().catch(() => ({}));
  if (typeof payload.csrfToken === "string") setCsrfToken(payload.csrfToken);
  if (!response.ok) throw new Error(payload.error ?? `请求失败 (${response.status})`);
  return payload as T;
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
  return <Card className="connection-card"><div className="card-heading"><div><p className="eyebrow">运行时状态</p><h2>{remote ? "远端服务已连接" : "本地服务已连接"}</h2><p className="field-hint">{remote ? "远端模式下任务在服务端持久执行；客户端退出不会停止任务。" : "移动端退到后台时会保存快照，回到前台后继续本地任务。"}</p></div><StatusBadge tone="success">在线</StatusBadge></div><dl className="runtime-details"><div><dt>宿主</dt><dd>{runtime.host === "web" ? "Web" : "桌面应用"}</dd></div><div><dt>运行模式</dt><dd>{remote ? "远端" : "本地"}</dd></div><div><dt>契约版本</dt><dd>{runtime.contractVersion}</dd></div><div><dt>能力</dt><dd>{runtime.capabilities.length ? runtime.capabilities.join("、") : "基础运行时"}</dd></div></dl></Card>;
}

function AuthForm({ mode, onComplete }: { mode: "initialize" | "login"; onComplete: () => void }) {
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
  return <div className="auth-shell"><Card className="auth-card"><p className="eyebrow">RENovel Web</p><h1>{mode === "initialize" ? "初始化单用户服务" : "登录远端工作台"}</h1><p className="page-description">{mode === "initialize" ? "首次部署需要设置管理口令。凭据只保存在服务端。" : "输入服务端管理口令以继续。"}</p><TextField label="管理口令" type="password" value={password} onChange={(event) => setPassword(event.target.value)} autoFocus /><p className="field-hint">至少 8 个字符。</p>{mode === "initialize" ? <TextField label="初始化令牌（如服务端要求）" type="password" value={setupToken} onChange={(event) => setSetupToken(event.target.value)} /> : null}{error ? <p className="field-error" role="alert">{error}</p> : null}<Button onClick={() => void submit()} disabled={password.length < 8}>{mode === "initialize" ? "初始化并登录" : "登录"}</Button></Card></div>;
}

function AuthGate({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<AuthStatus | null>(null);
  const [error, setError] = useState("");
  const refresh = () => { void authFetch("/api/auth/status").then(async (response) => { const payload = await response.json() as AuthStatus & { error?: string }; if (!response.ok) throw new Error(payload.error ?? `认证状态读取失败 (${response.status})`); setCsrfToken(payload.csrfToken ?? null); setStatus(payload); }).catch((cause: unknown) => setError(cause instanceof Error ? cause.message : "认证服务不可用")); };
  useEffect(refresh, []);
  if (error) return <div className="auth-shell"><Card className="auth-card"><ErrorState title="认证服务不可用" description={error} action={<Button variant="secondary" onClick={() => { setError(""); refresh(); }}>重新连接</Button>} /></Card></div>;
  if (!status) return <div className="auth-shell"><Card className="auth-card"><LoadingState label="正在读取服务认证状态" /></Card></div>;
  if (!status.initialized) return <AuthForm mode="initialize" onComplete={refresh} />;
  if (!status.authenticated) return <AuthForm mode="login" onComplete={refresh} />;
  return <>{children}</>;
}
function Overview({ state, runtime, onRetry, onCreateProject }: { state: ConnectionState; runtime: RuntimeResponse | null; onRetry: () => void; onCreateProject: () => void }) { return <><div className="page-heading"><div><p className="eyebrow">工作空间 / 概览</p><h1>准备开始创作</h1><p className="page-description">从一本新小说开始，导入原文并逐步建立可追溯的处理流程。</p></div><Button onClick={onCreateProject}>新建项目</Button></div><ConnectionCard state={state} runtime={runtime} onRetry={onRetry} /><div className="section-heading"><div><h2>你的项目</h2><p>项目和每次处理都会保存在本地。</p></div><Tooltip label="项目数据默认只保存在当前设备。">?</Tooltip></div><Card className="projects-card"><EmptyState icon="＋" title="还没有项目" description="创建一个项目，开始导入你的第一份原文。" action={<Button variant="secondary" onClick={onCreateProject}>创建第一个项目</Button>} /></Card></>; }

function InlineModelForm({ onCreated, onCancel }: { onCreated: (model: Model) => void; onCancel: () => void }) {
  const [provider, setProvider] = useState("mock"); const [modelId, setModelId] = useState(""); const [displayName, setDisplayName] = useState(""); const [error, setError] = useState("");
  const submit = async () => { try { setError(""); const payload = await requestJson<{ model: Model }>("/api/models", { method: "POST", body: JSON.stringify({ provider, modelId, displayName }) }); onCreated(payload.model); } catch (cause) { setError(cause instanceof Error ? cause.message : "无法新增模型"); } };
  return <div className="inline-model-form"><TextField label="供应商" value={provider} onChange={(event) => setProvider(event.target.value)} /><TextField label="模型 ID" value={modelId} onChange={(event) => setModelId(event.target.value)} placeholder="例如：mock-writer" /><TextField label="显示名称" value={displayName} onChange={(event) => setDisplayName(event.target.value)} placeholder="例如：本地测试模型" error={error || undefined} /><div className="wizard-actions"><Button variant="quiet" onClick={onCancel}>取消</Button><Button onClick={() => void submit()} disabled={!provider.trim() || !modelId.trim() || !displayName.trim()}>添加并返回向导</Button></div></div>;
}

function ProjectWizard({ onClose, onWorkspace }: { onClose: () => void; onWorkspace: (projectId: string) => void }) {
  const [draft, setDraft] = useState<WizardDraft>(() => { const value = window.localStorage.getItem("renovel-project-wizard"); try { return value ? { ...defaultDraft(), ...JSON.parse(value) as Partial<WizardDraft> } : defaultDraft(); } catch { return defaultDraft(); } });
  const [models, setModels] = useState<Model[]>([]); const [templates, setTemplates] = useState<Template[]>([]); const [error, setError] = useState(""); const [validation, setValidation] = useState<{ errors: string[]; warnings: string[] } | null>(null); const [loading, setLoading] = useState(false); const [modelDialog, setModelDialog] = useState(false);
  const update = (patch: Partial<WizardDraft>) => setDraft((current) => ({ ...current, ...patch }));
  useEffect(() => { window.localStorage.setItem("renovel-project-wizard", JSON.stringify(draft)); }, [draft]);
  useEffect(() => { void Promise.all([requestJson<{ models: Model[] }>("/api/models").then((payload) => setModels(payload.models)).catch(() => undefined), requestJson<{ templates: Template[] }>("/api/templates").then((payload) => setTemplates(payload.templates)).catch(() => undefined)]); }, []);
  useEffect(() => { const timer = window.setTimeout(() => { void requestJson<{ draft: WizardDraft }>(`/api/project-wizard/drafts/${draft.id}`, { method: "PUT", body: JSON.stringify(draft) }).then((payload) => setDraft(payload.draft)).catch(() => undefined); }, 250); return () => window.clearTimeout(timer); }, [draft]);
  const next = () => { if (draft.step === 2 && draft.splitRevision && !window.confirm("确认保存这次拆分修订吗？旧拆分、总结、场景和改写结果会保留在历史中，新修订只对当前项目生效。")) return; update({ step: Math.min(6, draft.step + 1) }); }; const back = () => update({ step: Math.max(1, draft.step - 1) });
  const validate = async () => { try { setError(""); setValidation(null); const payload = await requestJson<{ valid: boolean; errors: string[]; warnings: string[] }>("/api/project-wizard/validate", { method: "POST", body: JSON.stringify(draft) }); setValidation(payload); if (payload.valid) next(); } catch (cause) { setError(cause instanceof Error ? cause.message : "无法验证向导"); } };
  const uploadSource = async (file: File) => { try { if (draft.sourceRevision && !window.confirm("替换原文会创建新的 SourceRevision，并使旧拆分、总结、场景和改写结果失效；历史版本仍会保留。继续吗？")) return; setError(""); const response = await authFetch(`/api/project-wizard/drafts/${draft.id}/source`, { method: "POST", headers: { "x-file-name": file.name }, body: await file.arrayBuffer() }); const payload = await response.json() as { sourceRevision?: { sourceId: string; revision: number }; source_revision?: { source_id: string; revision: number }; error?: string }; const sourceRevision = payload.sourceRevision ?? (payload.source_revision ? { sourceId: payload.source_revision.source_id, revision: payload.source_revision.revision } : undefined); if (!response.ok || !sourceRevision) throw new Error(payload.error ?? "原文导入失败"); update({ sourceId: sourceRevision.sourceId, sourceRevision: sourceRevision.revision, splitRevision: null }); } catch (cause) { setError(cause instanceof Error ? cause.message : "原文导入失败"); } };
  const chooseMobileSource = async () => { try { setError(""); await uploadSource(await mobilePickDocument()); } catch (cause) { setError(cause instanceof Error ? cause.message : "无法从系统文档选择原文"); } };
  const create = async () => { try { setLoading(true); setError(""); const payload = await requestJson<{ project: { id: string } }>("/api/project-wizard/create", { method: "POST", body: JSON.stringify(draft) }); window.localStorage.removeItem("renovel-project-wizard"); onWorkspace(payload.project.id); } catch (cause) { setError(cause instanceof Error ? cause.message : "创建失败，请检查输入"); } finally { setLoading(false); } };
  const selectedModel = models.find((model) => model.id === draft.modelId); const selectedTemplate = templates.find((template) => template.id === draft.templateId);
  return <section className="wizard-shell" aria-label="六步工程创建向导"><div className="wizard-header"><div><p className="eyebrow">工程创建</p><h1>建立可追溯的项目快照</h1><p className="page-description">每一步都会保存草稿。创建后模型、模板、原文和拆分版本可以独立复现。</p></div><Button variant="quiet" onClick={onClose}>退出向导</Button></div><ol className="wizard-progress" aria-label="创建步骤">{wizardSteps.map((label, index) => <li className={draft.step === index + 1 ? "wizard-step-active" : draft.step > index + 1 ? "wizard-step-complete" : ""} key={label}><span>{index + 1}</span><small>{label}</small></li>)}</ol><Card className="wizard-card">
    {draft.step === 1 ? <div className="wizard-form"><h2>导入 TXT 原文</h2><p className="field-hint">原文件会复制到应用管理区域，保留原始字节和文件名。</p><div className="field"><label htmlFor="wizard-source-file">选择或替换文件</label><input id="wizard-source-file" className="text-input" type="file" accept=".txt,text/plain" onChange={(event) => { const file = event.target.files?.[0]; if (file) void uploadSource(file); }} />{isAndroidRuntime() ? <Button variant="secondary" type="button" onClick={() => void chooseMobileSource()}>从系统文档选择</Button> : null}<p className="field-hint">替换文件会清除下游拆分预览。Android 使用系统文档授权读取 content URI。</p></div><TextField label="原文 ID（已有版本可直接粘贴）" value={draft.sourceId ?? ""} onChange={(event) => update({ sourceId: event.target.value || null })} placeholder="粘贴原文 UUID" /><p className="field-hint">当前版本：{draft.sourceRevision ?? "未知"}</p></div> : null}
    {draft.step === 2 ? <div className="wizard-form"><h2>拆分规则与预览</h2><p className="field-hint">确认拆分版本和预览边界。向导不会重复执行已经确认的拆分。</p><div className="wizard-grid"><TextField label="原文版本" type="number" min={1} value={draft.sourceRevision ?? ""} onChange={(event) => update({ sourceRevision: Number(event.target.value) || null, splitRevision: null })} /><TextField label="拆分版本" type="number" min={1} value={draft.splitRevision ?? ""} onChange={(event) => update({ splitRevision: Number(event.target.value) || null })} /></div><p className="field-hint">更换原文版本后，旧拆分预览会显示为失效，需要回到拆分工作台重新确认。</p></div> : null}
    {draft.step === 3 ? <div className="wizard-form"><h2>解析信息与项目命名</h2><p className="field-hint">解析信息来自文件或用户输入；未知字段保持“未知”，不会从文件名猜作者。</p><TextField label="解析出的书名" value={draft.parsedTitle ?? ""} onChange={(event) => update({ parsedTitle: event.target.value || null })} placeholder="未知" /><TextField label="作者" value={draft.parsedAuthor ?? ""} onChange={(event) => update({ parsedAuthor: event.target.value || null })} placeholder="未知" /><TextField label="项目名称" value={draft.projectName} onChange={(event) => update({ projectName: event.target.value })} placeholder="例如：雾港来信" autoFocus /><TextField label="编码" value={draft.detectedEncoding ?? ""} onChange={(event) => update({ detectedEncoding: event.target.value || null })} placeholder="UTF-8 / GB18030 / 未知" /></div> : null}
    {draft.step === 4 ? <div className="wizard-form"><div className="wizard-title-row"><div><h2>模型、自动模式与目标</h2><p className="field-hint">项目会复制模型参数，之后全局变更不会覆盖此快照。</p></div><Button variant="secondary" size="sm" onClick={() => setModelDialog(true)}>内联新增模型</Button></div><SegmentedControl label="运行模式" options={[{ value: "automatic", label: "自动模式", description: "按目标字数排队" }]} value="automatic" onChange={() => update({ mode: "automatic" })} />{models.length ? <div className="choice-list">{models.map((model) => <button type="button" className={`choice-card ${draft.modelId === model.id ? "choice-card-selected" : ""}`} key={model.id} onClick={() => update({ modelId: model.id })}><strong>{model.displayName}</strong><span>{model.provider} / {model.modelId}</span></button>)}</div> : <EmptyState title="还没有可用模型" description="添加一个模型后返回向导继续。" action={<Button onClick={() => setModelDialog(true)}>新增模型</Button>} />}<div className="wizard-grid"><TextField label="并发数" type="number" min={1} max={64} value={draft.concurrency} onChange={(event) => update({ concurrency: Number(event.target.value) })} hint="1–64 个并行任务" /><TextField label="净增目标（字符）" type="number" min={500} max={20000} value={draft.targetCharacters} onChange={(event) => update({ targetCharacters: Number(event.target.value) })} hint="500–20000，含标点不含空白" /></div></div> : null}
    {draft.step === 5 ? <div className="wizard-form"><h2>选择模板并冻结项目副本</h2><p className="field-hint">模板会复制为项目副本，保留所选修订。</p>{templates.length ? <div className="choice-list">{templates.map((template) => <button type="button" className={`choice-card ${draft.templateId === template.id ? "choice-card-selected" : ""}`} key={template.id} onClick={() => update({ templateId: template.id, templateRevision: template.currentRevision })}><strong>{template.name}</strong><span>修订 {template.currentRevision}</span></button>)}</div> : <EmptyState title="还没有可用模板" description="先在模板库创建一个模板，再回到这里。" />}</div> : null}
    {draft.step === 6 ? <div className="wizard-form"><h2>最终确认</h2><p className="field-hint">创建会在一个事务中完成。重复点击创建使用同一个幂等键，不会产生第二个项目。</p><dl className="wizard-summary"><div><dt>项目</dt><dd>{draft.projectName || "未命名"}</dd></div><div><dt>文件与编码</dt><dd>{draft.sourceId ? `${draft.sourceId} · ${draft.detectedEncoding ?? "未知编码"}` : "未选择"}</dd></div><div><dt>拆分</dt><dd>原文 {draft.sourceRevision ?? "?"} / 拆分 {draft.splitRevision ?? "?"}</dd></div><div><dt>模型</dt><dd>{selectedModel?.displayName ?? "未选择"}</dd></div><div><dt>模板</dt><dd>{selectedTemplate ? `${selectedTemplate.name} · 修订 ${draft.templateRevision}` : "未选择"}</dd></div><div><dt>自动参数</dt><dd>{draft.targetCharacters} 字符 · 并发 {draft.concurrency} · Web/本地存储</dd></div></dl></div> : null}
    {error ? <p className="field-error" role="alert">{error}</p> : null}{validation?.errors.length ? <p className="field-error" role="alert">{validation.errors.join("；")}</p> : null}<div className="wizard-actions">{draft.step > 1 ? <Button variant="quiet" onClick={back}>上一步</Button> : <span />}{draft.step < 6 ? <Button onClick={next} disabled={(draft.step === 1 && !draft.sourceId) || (draft.step === 3 && !draft.projectName.trim()) || (draft.step === 4 && !draft.modelId) || (draft.step === 5 && !draft.templateId)}>下一步</Button> : null}{draft.step === 6 ? <><Button variant="secondary" onClick={back}>返回修改</Button><Button onClick={() => void create()} loading={loading}>创建工程并进入工作台</Button></> : null}</div></Card><Modal open={modelDialog} onClose={() => setModelDialog(false)} title="新增模型" description="新增后会自动回到当前模型步骤。"><InlineModelForm onCancel={() => setModelDialog(false)} onCreated={(model) => { setModels((current) => [...current, model]); update({ modelId: model.id }); setModelDialog(false); }} /></Modal></section>;
}
function PlaceholderPage({ title, description, action }: { title: string; description: string; action?: ReactNode }) { return <div className="placeholder-page"><p className="eyebrow">工作空间</p><h1>{title}</h1><p className="page-description">{description}</p><Card><EmptyState title="这里还没有内容" description="后续步骤会把相关内容带到这里。" action={action} /></Card></div>; }

function ProjectSettingsPanel({ projectId }: { projectId: string }) {
  const [settings, setSettings] = useState<ProjectSettings | null>(null);
  const [draft, setDraft] = useState<{ baseJson: string; aiJson: string; strategyJson: string; configJson: string } | null>(null);
  const [preview, setPreview] = useState<SettingsImpactPreview | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const load = async () => {
    try {
      const payload = await requestJson<{ settings: ProjectSettings }>(`/api/projects/${projectId}/settings`);
      setSettings(payload.settings);
      setDraft({ baseJson: payload.settings.baseJson, aiJson: payload.settings.aiJson, strategyJson: payload.settings.strategyJson, configJson: payload.settings.configJson });
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法读取项目设置"); }
  };
  useEffect(() => { void load(); }, [projectId]);
  useEffect(() => {
    if (!settings || !draft) return;
    const timer = window.setTimeout(() => { void requestJson<{ preview: SettingsImpactPreview }>(`/api/projects/${projectId}/settings/impact`, { method: "POST", body: JSON.stringify({ expectedRevision: settings.revision, ...draft }) }).then((payload) => setPreview(payload.preview)).catch((cause) => setError(cause instanceof Error ? cause.message : "无法预览设置影响")); }, 250);
    return () => window.clearTimeout(timer);
  }, [projectId, settings, draft]);
  const update = (field: keyof NonNullable<typeof draft>, value: string) => setDraft((current) => current ? { ...current, [field]: value } : current);
  const save = async () => {
    if (!settings || !draft) return;
    try { setBusy(true); setError(""); setNotice(""); const payload = await requestJson<{ settings: ProjectSettings }>(`/api/projects/${projectId}/settings`, { method: "PUT", body: JSON.stringify({ expectedRevision: settings.revision, ...draft }) }); setSettings(payload.settings); setNotice("项目副本已保存；受影响结果已标记为失效，历史版本仍可查看。"); }
    catch (cause) { setError(cause instanceof Error ? cause.message : "无法保存项目设置"); }
    finally { setBusy(false); }
  };
  if (!settings || !draft) return <Card><LoadingState label="正在读取项目副本设置" /></Card>;
  return <div className="workspace-page"><div className="page-heading"><div><p className="eyebrow">项目 / 设置</p><h1>项目独立设置</h1><p className="page-description">这是项目副本，来源版本冻结在修订 {settings.revision}。保存前会列出失效范围。</p></div><Button onClick={() => void save()} loading={busy} disabled={busy || preview?.canSave === false}>保存项目副本</Button></div>{error ? <p className="field-error" role="alert">{error}</p> : null}{notice ? <p className="field-hint" role="status">{notice}</p> : null}{preview?.lock ? <Card className="settings-lock-card"><strong>当前已锁定：{preview.lock.kind}</strong><p>{preview.lock.reason}</p><p>影响章节：{preview.lock.affectedChapters.toLocaleString()} 章。任务完成或停止后才能保存。</p></Card> : null}<Card><div className="settings-json-grid"><label>基础设置<textarea className="text-input settings-json" value={draft.baseJson} onChange={(event) => update("baseJson", event.target.value)} /></label><label>AI 设置<textarea className="text-input settings-json" value={draft.aiJson} onChange={(event) => update("aiJson", event.target.value)} /></label><label>策略设置<textarea className="text-input settings-json" value={draft.strategyJson} onChange={(event) => update("strategyJson", event.target.value)} /></label><label>项目配置快照<textarea className="text-input settings-json" value={draft.configJson} onChange={(event) => update("configJson", event.target.value)} /></label></div></Card>{preview ? <Card><div className="card-heading"><div><h2>保存前影响预览</h2><p className="field-hint">只会追加新 config revision，不会原地删除历史结果。</p></div><StatusBadge tone={preview.canSave ? "success" : "warning"}>{preview.canSave ? "可以保存" : "等待锁释放或版本更新"}</StatusBadge></div>{preview.changedFields.length ? <p className="field-hint">变化字段：{preview.changedFields.join("、")}</p> : <p className="field-hint">尚未检测到变化。</p>}<ul className="settings-impact-list">{preview.impacts.map((impact) => <li key={impact.kind}><strong>{impact.kind}</strong><span>{impact.reason}</span><span>{impact.affectedChapters.toLocaleString()} 章 · {impact.affectedResults.toLocaleString()} 个结果</span></li>)}</ul></Card> : null}</div>;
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
      const payload = await requestJson<{ run: SummaryRunResponse }>(`/api/projects/${projectId}/summary-runs`, { method: "POST", body: JSON.stringify({ sourceId: snapshot.sourceId, sourceRevision: snapshot.sourceRevision, splitRevision: snapshot.splitRevision, snapshotJson: snapshot.configJson ?? JSON.stringify(snapshot), idempotencyKey: newId(), options: {} }) });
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
  const { state, runtime, retry } = useRuntime(); const [theme, setTheme] = useState<Theme>(readTheme); const [active, setActive] = useState<Page>("overview"); const [wizardOpen, setWizardOpen] = useState(false); const [workspaceProject, setWorkspaceProject] = useState<string | null>(null); const [mobileNotice, setMobileNotice] = useState("");
  useEffect(() => { document.documentElement.dataset.theme = theme; window.localStorage.setItem("renovel-theme", theme); }, [theme]);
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
      setMobileNotice(lifecycle === "background" ? "应用已进入后台；本地任务会保存快照并在回到前台后继续。" : lifecycle === "low_memory" ? "系统内存紧张；请先回到前台，已保存快照可用于恢复。" : "应用已回到前台，可以继续操作。" );
    }).then((cleanup) => {
      if (active) unlisten = cleanup;
      else cleanup();
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);
  const openWizard = () => { setWizardOpen(true); setActive("projects"); };
  if (wizardOpen) return <div className="wizard-app-shell"><div className="app-main"><main className="content" tabIndex={-1}><ProjectWizard onClose={() => setWizardOpen(false)} onWorkspace={(projectId) => { setWizardOpen(false); setWorkspaceProject(projectId); setActive("projects"); }} /></main></div></div>;
  return <div className="app-shell"><AppSidebar active={active} onNavigate={setActive} theme={theme} onThemeChange={setTheme} /><div className="app-main"><header className="mobile-header"><div className="brand-lockup"><span className="brand-mark" aria-hidden="true">R</span><strong>RENovel</strong></div><button className="icon-button" type="button" aria-label="切换主题" onClick={() => setTheme(theme === "dark" ? "light" : "dark")}>{theme === "dark" ? "☀" : "☾"}</button></header>{mobileNotice ? <p className="mobile-runtime-notice" role="status" aria-live="polite">{mobileNotice}</p> : null}<main className="content" tabIndex={-1}>{active === "overview" ? <Overview state={state} runtime={runtime} onRetry={retry} onCreateProject={openWizard} /> : null}{active === "projects" ? (workspaceProject ? <Workbench projectId={workspaceProject} /> : <PlaceholderPage title="项目" description="集中查看和管理你的小说项目。" action={<Button onClick={openWizard}>新建项目</Button>} />) : null}{active === "templates" ? <PlaceholderPage title="模板" description="管理摘要、识别和改写所使用的提示词模板。" /> : null}{active === "settings" ? (workspaceProject ? <ProjectSettingsPanel projectId={workspaceProject} /> : <><div className="page-heading"><div><p className="eyebrow">工作空间 / 设置</p><h1>设置</h1><p className="page-description">选择一个项目后查看其独立副本、锁定原因与失效影响。</p></div></div><Card className="settings-card"><ThemePicker theme={theme} onChange={setTheme} /><p className="field-hint">尚未打开项目工作台。</p></Card></>) : null}</main><MobileNavigation active={active} onNavigate={setActive} /></div></div>;
}

export default function App() {
  // Native hosts expose a process-local API and do not use the Web host's
  // remote session gate. Keeping this branch here prevents desktop/Android
  // builds from waiting on a browser cookie that the local runtime does not
  // require, while the Web app keeps its password bootstrap flow.
  return isNativeRuntime() ? <AuthenticatedApp /> : <AuthGate><AuthenticatedApp /></AuthGate>;
}
