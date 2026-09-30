import { useEffect, useState, type ReactNode } from "react";
import type { RuntimeResponse } from "@renovel/contracts";
import { Button, Card, EmptyState, ErrorState, LoadingState, Modal, SegmentedControl, StatusBadge, TextField, Tooltip } from "./components/ui";

type ConnectionState = "connecting" | "connected" | "unavailable";
type Theme = "light" | "dark" | "system";

const navigation = [
  { id: "overview", label: "概览", icon: "⌂" },
  { id: "projects", label: "项目", icon: "▣" },
  { id: "templates", label: "模板", icon: "◇" },
  { id: "settings", label: "设置", icon: "⚙" },
] as const;

function readTheme(): Theme {
  if (typeof window === "undefined") return "system";
  const stored = window.localStorage.getItem("renovel-theme");
  return stored === "light" || stored === "dark" || stored === "system" ? stored : "system";
}

function useRuntime(): { state: ConnectionState; runtime: RuntimeResponse | null; retry: () => void } {
  const [runtime, setRuntime] = useState<RuntimeResponse | null>(null);
  const [state, setState] = useState<ConnectionState>("connecting");
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    setState("connecting");
    fetch("/api/runtime", { signal: controller.signal })
      .then(async (response) => {
        if (!response.ok) throw new Error(`runtime request failed: ${response.status}`);
        return (await response.json()) as RuntimeResponse;
      })
      .then((payload) => { setRuntime(payload); setState("connected"); })
      .catch((error: unknown) => { if ((error as { name?: string }).name !== "AbortError") setState("unavailable"); });
    return () => controller.abort();
  }, [attempt]);

  return { state, runtime, retry: () => setAttempt((value) => value + 1) };
}

function ThemePicker({ theme, onChange }: { theme: Theme; onChange: (theme: Theme) => void }) {
  return <SegmentedControl label="外观" options={[{ value: "system", label: "跟随系统" }, { value: "light", label: "浅色" }, { value: "dark", label: "深色" }]} value={theme} onChange={onChange} />;
}

function AppSidebar({ active, onNavigate, theme, onThemeChange }: { active: string; onNavigate: (id: string) => void; theme: Theme; onThemeChange: (theme: Theme) => void }) {
  return <aside className="app-sidebar" aria-label="主导航">
    <div className="brand-lockup"><span className="brand-mark" aria-hidden="true">R</span><div><strong>RENovel</strong><span>小说工作台</span></div></div>
    <nav className="sidebar-nav"><p className="nav-label">工作空间</p>{navigation.map((item) => <button className={`nav-item ${active === item.id ? "nav-item-active" : ""}`} key={item.id} type="button" aria-current={active === item.id ? "page" : undefined} onClick={() => onNavigate(item.id)}><span aria-hidden="true">{item.icon}</span>{item.label}</button>)}</nav>
    <div className="sidebar-footer"><div className="sidebar-tip"><span className="tip-dot" aria-hidden="true" /><span>本地数据，随时可控</span><Tooltip label="RENovel 会先把原文保存在本地，再执行后续处理。">?</Tooltip></div><button className="theme-toggle" type="button" onClick={() => onThemeChange(theme === "dark" ? "light" : "dark")} aria-label={`切换到${theme === "dark" ? "浅色" : "深色"}模式`}><span aria-hidden="true">{theme === "dark" ? "☀" : "☾"}</span>{theme === "dark" ? "浅色模式" : "深色模式"}</button></div>
  </aside>;
}

function MobileNavigation({ active, onNavigate }: { active: string; onNavigate: (id: string) => void }) {
  return <nav className="mobile-nav" aria-label="移动端主导航">{navigation.map((item) => <button className={`mobile-nav-item ${active === item.id ? "mobile-nav-item-active" : ""}`} key={item.id} type="button" aria-current={active === item.id ? "page" : undefined} onClick={() => onNavigate(item.id)}><span aria-hidden="true">{item.icon}</span><span>{item.label}</span></button>)}</nav>;
}

function ConnectionCard({ state, runtime, onRetry }: { state: ConnectionState; runtime: RuntimeResponse | null; onRetry: () => void }) {
  if (state === "connecting") return <Card className="connection-card"><LoadingState label="正在连接本地运行时" /></Card>;
  if (state === "unavailable") return <Card className="connection-card"><ErrorState title="运行时暂不可用" description="请确认本地 Web 服务已启动。连接恢复后可以继续使用工作台。" action={<Button variant="secondary" size="sm" onClick={onRetry}>重新连接</Button>} /></Card>;
  if (!runtime) return null;
  return <Card className="connection-card"><div className="card-heading"><div><p className="eyebrow">运行时状态</p><h2>本地服务已连接</h2></div><StatusBadge tone="success">在线</StatusBadge></div><dl className="runtime-details"><div><dt>宿主</dt><dd>{runtime.host === "web" ? "Web" : "桌面应用"}</dd></div><div><dt>契约版本</dt><dd>{runtime.contractVersion}</dd></div><div><dt>能力</dt><dd>{runtime.capabilities.length ? runtime.capabilities.join("、") : "基础运行时"}</dd></div></dl></Card>;
}

function Overview({ state, runtime, onRetry, onCreateProject }: { state: ConnectionState; runtime: RuntimeResponse | null; onRetry: () => void; onCreateProject: () => void }) {
  return <><div className="page-heading"><div><p className="eyebrow">工作空间 / 概览</p><h1>准备开始创作</h1><p className="page-description">从一本新小说开始，导入原文并逐步建立可追溯的处理流程。</p></div><Button onClick={onCreateProject}>新建项目</Button></div><ConnectionCard state={state} runtime={runtime} onRetry={onRetry} /><div className="section-heading"><div><h2>你的项目</h2><p>项目和每次处理都会保存在本地。</p></div><Tooltip label="项目数据默认只保存在当前设备。">?</Tooltip></div><Card className="projects-card"><EmptyState icon="＋" title="还没有项目" description="创建一个项目，开始导入你的第一份原文。" action={<Button variant="secondary" onClick={onCreateProject}>创建第一个项目</Button>} /></Card></>;
}

function PlaceholderPage({ title, description, action }: { title: string; description: string; action?: ReactNode }) {
  return <div className="placeholder-page"><p className="eyebrow">工作空间</p><h1>{title}</h1><p className="page-description">{description}</p><Card><EmptyState title="这里还没有内容" description="后续步骤会把相关内容带到这里。" action={action} /></Card></div>;
}

export default function App() {
  const { state, runtime, retry } = useRuntime();
  const [theme, setTheme] = useState<Theme>(readTheme);
  const [active, setActive] = useState("overview");
  const [createOpen, setCreateOpen] = useState(false);
  const [projectName, setProjectName] = useState("");
  const [projectType, setProjectType] = useState<"novel" | "adaptation">("novel");

  useEffect(() => { document.documentElement.dataset.theme = theme; window.localStorage.setItem("renovel-theme", theme); }, [theme]);
  const closeCreate = () => setCreateOpen(false);
  const createProject = () => { if (projectName.trim()) closeCreate(); };

  return <div className="app-shell"><AppSidebar active={active} onNavigate={setActive} theme={theme} onThemeChange={setTheme} /><div className="app-main"><header className="mobile-header"><div className="brand-lockup"><span className="brand-mark" aria-hidden="true">R</span><strong>RENovel</strong></div><button className="icon-button" type="button" aria-label="切换主题" onClick={() => setTheme(theme === "dark" ? "light" : "dark")}>{theme === "dark" ? "☀" : "☾"}</button></header><main className="content" tabIndex={-1}>{active === "overview" ? <Overview state={state} runtime={runtime} onRetry={retry} onCreateProject={() => setCreateOpen(true)} /> : null}{active === "projects" ? <PlaceholderPage title="项目" description="集中查看和管理你的小说项目。" action={<Button onClick={() => setCreateOpen(true)}>新建项目</Button>} /> : null}{active === "templates" ? <PlaceholderPage title="模板" description="管理摘要、识别和改写所使用的提示词模板。" /> : null}{active === "settings" ? <><div className="page-heading"><div><p className="eyebrow">工作空间 / 设置</p><h1>设置</h1><p className="page-description">调整界面外观，保持专注。</p></div></div><Card className="settings-card"><ThemePicker theme={theme} onChange={setTheme} /></Card></> : null}</main><MobileNavigation active={active} onNavigate={setActive} /></div><Modal open={createOpen} onClose={closeCreate} title="新建项目" description="先保存项目基本信息，之后可以导入原文。" footer={<><Button variant="quiet" onClick={closeCreate}>取消</Button><Button onClick={createProject} disabled={!projectName.trim()}>创建项目</Button></>}><TextField label="项目名称" placeholder="例如：雾港来信" value={projectName} onChange={(event) => setProjectName(event.target.value)} autoFocus hint="名称只用于识别项目，之后可以修改。" /><div className="modal-field-gap"><SegmentedControl label="项目类型" options={[{ value: "novel", label: "长篇小说", description: "按章节处理" }, { value: "adaptation", label: "改编项目", description: "保留场景信息" }]} value={projectType} onChange={setProjectType} /></div></Modal></div>;
}
