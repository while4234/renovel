import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Button, Card, EmptyState, ErrorState, LoadingState, StatusBadge, TextField } from "./components/ui";

/** The App shell can inject its authenticated requestJson helper. */
export type CatalogRequest = <T>(url: string, init?: RequestInit) => Promise<T>;

export type ProjectCatalogItem = {
  id: string;
  name: string;
  createdAt: number | string;
  updatedAt: number | string;
  revision: number;
};

export type ProjectCatalogSnapshot = {
  id?: string;
  sourceId?: string;
  sourceRevision?: number;
  splitRevision?: number;
  modelId?: string;
  modelRevision?: number;
  templateId?: string;
  templateRevision?: number;
  templateSnapshotId?: string;
  createdAt?: number;
};

export type ProjectCatalogProps = {
  request: CatalogRequest;
  onOpen: (projectId: string) => void;
  onCreate: () => void;
  initialProjectId?: string | null;
};

type RawRecord = Record<string, unknown>;

function record(value: unknown): RawRecord {
  return value && typeof value === "object" && !Array.isArray(value) ? value as RawRecord : {};
}

function stringValue(value: unknown): string {
  return typeof value === "string" ? value : value == null ? "" : String(value);
}

function numberValue(value: unknown, fallback = 0): number {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (typeof value === "string" && value.trim() && Number.isFinite(Number(value))) return Number(value);
  return fallback;
}

function projectFrom(value: unknown): ProjectCatalogItem {
  const source = record(value);
  const createdAt = source.createdAt ?? source.created_at;
  const updatedAt = source.updatedAt ?? source.updated_at;
  return {
    id: stringValue(source.id),
    name: stringValue(source.name) || "未命名项目",
    createdAt: typeof createdAt === "string" || typeof createdAt === "number" ? createdAt : 0,
    updatedAt: typeof updatedAt === "string" || typeof updatedAt === "number" ? updatedAt : 0,
    revision: numberValue(source.revision, 1),
  };
}

function snapshotFrom(value: unknown): ProjectCatalogSnapshot | null {
  if (!value) return null;
  const source = record(value);
  return {
    id: stringValue(source.id) || undefined,
    sourceId: stringValue(source.sourceId ?? source.source_id) || undefined,
    sourceRevision: numberValue(source.sourceRevision ?? source.source_revision) || undefined,
    splitRevision: numberValue(source.splitRevision ?? source.split_revision) || undefined,
    modelId: stringValue(source.modelId ?? source.model_id) || undefined,
    modelRevision: numberValue(source.modelRevision ?? source.model_revision) || undefined,
    templateId: stringValue(source.templateId ?? source.template_id) || undefined,
    templateRevision: numberValue(source.templateRevision ?? source.template_revision) || undefined,
    templateSnapshotId: stringValue(source.templateSnapshotId ?? source.template_snapshot_id) || undefined,
    createdAt: numberValue(source.createdAt ?? source.created_at) || undefined,
  };
}

function formatDate(value: number | string): string {
  const numeric = typeof value === "number" ? value : Number(value);
  const date = new Date(Number.isFinite(numeric) && numeric > 0 ? (numeric < 10_000_000_000 ? numeric * 1000 : numeric) : value);
  return Number.isNaN(date.getTime()) ? "时间未知" : date.toLocaleString();
}

function shortId(value: string | undefined): string {
  if (!value) return "未记录";
  return value.length > 20 ? `${value.slice(0, 8)}…${value.slice(-8)}` : value;
}

function ProjectSnapshotDetails({ snapshot }: { snapshot: ProjectCatalogSnapshot | null }) {
  if (!snapshot) return <div className="project-detail-no-snapshot"><StatusBadge tone="warning">没有项目快照</StatusBadge><p>这个项目缺少可恢复的配置快照。仍可打开项目查看服务端返回的状态。</p></div>;
  return <dl className="project-detail-list">
    <div><dt>原文版本</dt><dd>{shortId(snapshot.sourceId)} · 修订 {snapshot.sourceRevision ?? "未记录"}</dd></div>
    <div><dt>拆分版本</dt><dd>{snapshot.splitRevision ?? "未记录"}</dd></div>
    <div><dt>模型</dt><dd>{shortId(snapshot.modelId)} · 修订 {snapshot.modelRevision ?? "未记录"}</dd></div>
    <div><dt>模板</dt><dd>{shortId(snapshot.templateId)} · 修订 {snapshot.templateRevision ?? "未记录"}</dd></div>
    <div><dt>快照建立时间</dt><dd>{snapshot.createdAt ? formatDate(snapshot.createdAt) : "时间未知"}</dd></div>
  </dl>;
}

export function ProjectCatalog({ request, onOpen, onCreate, initialProjectId = null }: ProjectCatalogProps) {
  const [projects, setProjects] = useState<ProjectCatalogItem[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(initialProjectId);
  const [selectedSnapshot, setSelectedSnapshot] = useState<ProjectCatalogSnapshot | null>(null);
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(true);
  const [detailLoading, setDetailLoading] = useState(false);
  const [error, setError] = useState("");
  const [detailError, setDetailError] = useState("");
  const [detailAttempt, setDetailAttempt] = useState(0);

  const loadProjects = async () => {
    try {
      setLoading(true);
      setError("");
      const payload = await request<{ projects?: unknown[] }>("/api/projects");
      const next = (payload.projects ?? []).map(projectFrom).filter((project) => project.id);
      setProjects(next);
      setSelectedId((current) => current && next.some((project) => project.id === current) ? current : next[0]?.id ?? null);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法加载项目列表");
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => { void loadProjects(); }, []);

  useEffect(() => {
    if (!selectedId) {
      setSelectedSnapshot(null);
      return;
    }
    let active = true;
    setDetailLoading(true);
    setDetailError("");
    void request<{ project?: unknown; snapshot?: unknown }>(`/api/projects/${encodeURIComponent(selectedId)}`)
      .then((payload) => {
        if (active) setSelectedSnapshot(snapshotFrom(payload.snapshot));
      })
      .catch((cause: unknown) => {
        if (active) setDetailError(cause instanceof Error ? cause.message : "无法读取项目详情");
      })
      .finally(() => { if (active) setDetailLoading(false); });
    return () => { active = false; };
  }, [request, selectedId, detailAttempt]);

  const filteredProjects = useMemo(() => {
    const normalized = query.trim().toLowerCase();
    return normalized ? projects.filter((project) => `${project.name} ${project.id}`.toLowerCase().includes(normalized)) : projects;
  }, [projects, query]);
  const selected = projects.find((project) => project.id === selectedId) ?? null;

  const detail: ReactNode = detailLoading ? <LoadingState label="正在读取项目快照" /> : detailError ? <ErrorState title="项目详情加载失败" description={detailError} action={<Button variant="secondary" onClick={() => setDetailAttempt((value) => value + 1)}>重试</Button>} /> : selected ? <>
    <div className="project-detail-heading"><div><p className="eyebrow">项目详情</p><h2>{selected.name}</h2><p className="field-hint">项目修订 {selected.revision} · 最近更新 {formatDate(selected.updatedAt)}</p></div><StatusBadge tone={selectedSnapshot ? "success" : "warning"}>{selectedSnapshot ? "可恢复" : "需检查"}</StatusBadge></div>
    <ProjectSnapshotDetails snapshot={selectedSnapshot} />
    <div className="project-detail-actions"><Button onClick={() => onOpen(selected.id)}>打开项目</Button><Button variant="secondary" onClick={onCreate}>新建项目</Button></div>
  </> : <EmptyState icon="▣" title="选择一个项目" description="从左侧选择项目查看快照和恢复入口。" action={<Button variant="secondary" onClick={onCreate}>新建项目</Button>} />;

  return <section className="project-catalog" aria-label="项目目录">
    <div className="page-heading"><div><p className="eyebrow">工作空间 / 项目</p><h1>项目</h1><p className="page-description">恢复已有项目或创建一个新的可追溯项目快照。</p></div><Button onClick={onCreate}>新建项目</Button></div>
    {error ? <div className="project-catalog-error"><ErrorState title="项目列表加载失败" description={error} action={<Button variant="secondary" onClick={() => void loadProjects()}>重新加载</Button>} /></div> : null}
    {loading && !projects.length ? <Card><LoadingState label="正在加载项目列表" /></Card> : <div className="project-catalog-layout">
      <Card className="project-list-panel"><div className="card-heading"><div><h2>你的项目</h2><p className="field-hint">{filteredProjects.length} 个项目</p></div><Button variant="quiet" size="sm" onClick={() => void loadProjects()} loading={loading}>刷新</Button></div><TextField label="搜索项目" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="按名称或 ID 搜索" />{filteredProjects.length ? <div className="project-list" role="listbox" aria-label="项目列表">{filteredProjects.map((project) => <button type="button" role="option" aria-selected={project.id === selectedId} className={`project-list-item ${project.id === selectedId ? "project-list-item-active" : ""}`} key={project.id} onClick={() => setSelectedId(project.id)}><strong>{project.name}</strong><span>最近更新 {formatDate(project.updatedAt)}</span><small>修订 {project.revision}</small></button>)}</div> : <div className="project-list-empty"><EmptyState icon="＋" title={projects.length ? "没有匹配项目" : "还没有项目"} description={projects.length ? "尝试清空搜索。" : "创建一个项目，开始导入原文。"} action={<Button variant="secondary" onClick={onCreate}>{projects.length ? "新建项目" : "创建第一个项目"}</Button>} /></div>}</Card>
      <Card className="project-detail-panel">{detail}</Card>
    </div>}
  </section>;
}
