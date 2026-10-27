import { useEffect, useMemo, useRef, useState } from "react";
import type {
  ApprovedSceneSetResponse,
  RewritePlan,
  RewriteAllocationResponse,
  RewritePublicationResponse,
  RewritePublicationRequest,
  RewriteQualityResponse,
  SceneCandidateResponse,
  SummaryChapterResponse,
  SummaryRunResponse,
} from "@renovel/contracts";
import { countGraphemesNonWhitespace, qualityMetricVersion } from "@renovel/contracts/quality";
import { Button, Card, EmptyState, ErrorState, LoadingState, StatusBadge, TextField } from "./components/ui";
import { appFetch, isAndroidRuntime, isNativeRuntime, mobileCreateDocument, mobileWriteDocument, nativeInvoke } from "./native";

type JsonRecord = Record<string, unknown>;
type Stage = "summary" | "review" | "rewrite" | "retry" | "compare" | "export";
type ChapterFilter = "all" | "needs-review" | "running" | "failed" | "changed";

type RewriteRevision = {
  id: string;
  sourceRevision: number;
  splitRevision: number;
  chapterId: string;
  sourceHash: string;
  resultHash: string;
  status: string;
  qualityStatus: string;
  qualityConfigChanged?: boolean;
  qualityConfigChangeReason?: string | null;
  createdAt: number;
  text: string;
};

type WorkbenchChapter = {
  id: string;
  order: number;
  title?: string | null;
  kind: string;
  text: string;
  byteStart: number;
  byteEnd: number;
  sourceHash: string;
  currentRewrite?: RewriteRevision | null;
  rewriteHistory: RewriteRevision[];
  summary?: SummaryChapterResponse | null;
};

type WorkbenchPayload = {
  project: { id: string; name: string };
  snapshot: {
    sourceId: string;
    sourceRevision: number;
    splitRevision: number;
    targetCharacters: number;
    configJson?: string;
  };
  source: { id: string; revision: number; hash: string; byteLen: number; encoding: string; text?: string };
  split: { revision: number; inputHash: string; nodeCount: number; chapterCount: number; nodes?: JsonRecord[] };
  summaryRun?: SummaryRunResponse | null;
  summaryChapters: SummaryChapterResponse[];
  approvedSceneSet?: ApprovedSceneSetResponse | null;
  chapters: WorkbenchChapter[];
};

type SummaryResult = {
  run: SummaryRunResponse;
  chapters: SummaryChapterResponse[];
  warnings: { chapterId: string; warning: string; estimatedChars: number; budgetChars: number }[];
};

type SceneAnchorOverride = {
  categoryId: string;
  startParagraphId: string;
  endParagraphId: string;
  startQuote: string;
  endQuote: string;
};

type DiffRow = {
  id: string;
  kind: "equal" | "changed" | "added" | "removed";
  original: string;
  rewritten: string;
  oldLine: number | null;
  newLine: number | null;
};

const stageItems: Array<{ id: Stage; label: string; description: string }> = [
  { id: "summary", label: "总结", description: "章节摘要与运行状态" },
  { id: "review", label: "审核", description: "确认原文场景证据" },
  { id: "rewrite", label: "改写", description: "冻结范围并生成候选" },
  { id: "retry", label: "重试", description: "技术失败与质量修复" },
  { id: "compare", label: "对比", description: "审阅当前与历史版本" },
  { id: "export", label: "导出", description: "部分正文、总结与统计" },
];

const rowHeight = 62;
const newId = () => globalThis.crypto?.randomUUID?.() ?? `workbench-${Date.now()}-${Math.random().toString(16).slice(2)}`;

type RewriteAllocationBudget = { windowId: string; targetDelta: number };
type RewriteAllocationGroup = { windowIds: string[]; budgets: RewriteAllocationBudget[] };

function readRewriteAllocation(plan: RewritePlan, windows: RewritePlan["windows"], payload: unknown): RewriteAllocationGroup[] {
  const groups = Array.isArray((payload as JsonRecord | null)?.groups) ? ((payload as JsonRecord).groups as unknown[]) : [];
  if (!groups.length) throw new Error("场景字数规划响应为空");
  const known = new Set(windows.map((window) => window.windowId));
  const seen = new Set<string>();
  let total = 0;
  const result = groups.map((raw, index) => {
    const item = raw && typeof raw === "object" && !Array.isArray(raw) ? raw as JsonRecord : {};
    const ids = Array.isArray(item.windowIds) ? item.windowIds.filter((value): value is string => typeof value === "string" && Boolean(value)) : [];
    const rawBudgets = Array.isArray(item.budgets) ? item.budgets : [];
    if (!ids.length || rawBudgets.length !== ids.length) throw new Error(`场景字数规划第 ${index + 1} 组格式无效`);
    const local = new Set<string>();
    const budgets = rawBudgets.map((rawBudget) => {
      const budget = rawBudget && typeof rawBudget === "object" && !Array.isArray(rawBudget) ? rawBudget as JsonRecord : {};
      const windowId = typeof budget.windowId === "string" ? budget.windowId : "";
      const targetDelta = typeof budget.targetDelta === "number" ? budget.targetDelta : -1;
      if (!known.has(windowId) || local.has(windowId) || seen.has(windowId) || !Number.isInteger(targetDelta) || targetDelta < 0) throw new Error(`场景字数规划窗口无效：${windowId}`);
      local.add(windowId); seen.add(windowId); total += targetDelta;
      return { windowId, targetDelta };
    });
    if (local.size !== ids.length || ids.some((windowId) => !local.has(windowId))) throw new Error(`场景字数规划第 ${index + 1} 组未覆盖窗口`);
    return { windowIds: ids, budgets };
  });
  if (seen.size !== windows.length || total !== plan.totalTargetDelta) throw new Error(`场景字数规划总预算 ${total} 与章节目标 ${plan.totalTargetDelta} 不一致`);
  return result;
}

async function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  const headers = new Headers(init?.headers);
  headers.set("content-type", "application/json");
  if (init?.method && !["GET", "HEAD", "OPTIONS"].includes(init.method.toUpperCase())) {
    const csrf = window.__RENOVEL_CSRF_TOKEN__;
    if (csrf) headers.set("x-csrf-token", csrf);
  }
  const response = await appFetch(url, {
    ...init,
    headers,
    credentials: "include",
  });
  const payload = await response.json().catch(() => ({}));
  if (typeof payload.csrfToken === "string") window.__RENOVEL_CSRF_TOKEN__ = payload.csrfToken;
  if (!response.ok) throw new Error(typeof payload.error === "string" ? payload.error : `请求失败（${response.status}）`);
  return payload as T;
}

function statusTone(status: string): "success" | "warning" | "danger" | "neutral" {
  if (["succeeded", "completed", "passed", "current"].includes(status)) return "success";
  if (["running", "queued", "retry_wait", "stopping", "too_short", "too_long", "review_required"].includes(status)) return "warning";
  if (["failed", "error", "policy_blocked", "rejected"].includes(status)) return "danger";
  return "neutral";
}

function buildDiffRows(original: string, rewritten: string): DiffRow[] {
  if (original === rewritten) {
    return original.split("\n").map((line, index) => ({ id: `equal-${index}`, kind: "equal", original: line, rewritten: line, oldLine: index + 1, newLine: index + 1 }));
  }
  const oldLines = original.split("\n");
  const newLines = rewritten.split("\n");
  let prefix = 0;
  while (prefix < oldLines.length && prefix < newLines.length && oldLines[prefix] === newLines[prefix]) prefix += 1;
  let suffix = 0;
  while (
    suffix < oldLines.length - prefix &&
    suffix < newLines.length - prefix &&
    oldLines[oldLines.length - suffix - 1] === newLines[newLines.length - suffix - 1]
  ) suffix += 1;
  const rows: DiffRow[] = [];
  for (let index = 0; index < prefix; index += 1) rows.push({ id: `prefix-${index}`, kind: "equal", original: oldLines[index], rewritten: newLines[index], oldLine: index + 1, newLine: index + 1 });
  const oldMiddle = oldLines.slice(prefix, oldLines.length - suffix);
  const newMiddle = newLines.slice(prefix, newLines.length - suffix);
  const middleLength = Math.max(oldMiddle.length, newMiddle.length);
  for (let index = 0; index < middleLength; index += 1) {
    const oldLine = oldMiddle[index];
    const newLine = newMiddle[index];
    rows.push({
      id: `middle-${prefix + index}`,
      kind: oldLine !== undefined && newLine !== undefined ? "changed" : oldLine !== undefined ? "removed" : "added",
      original: oldLine ?? "",
      rewritten: newLine ?? "",
      oldLine: oldLine === undefined ? null : prefix + index + 1,
      newLine: newLine === undefined ? null : prefix + index + 1,
    });
  }
  for (let index = 0; index < suffix; index += 1) {
    const oldIndex = oldLines.length - suffix + index;
    const newIndex = newLines.length - suffix + index;
    rows.push({ id: `suffix-${index}`, kind: "equal", original: oldLines[oldIndex], rewritten: newLines[newIndex], oldLine: oldIndex + 1, newLine: newIndex + 1 });
  }
  return rows;
}

function StageNavigation({ stage, onChange }: { stage: Stage; onChange: (stage: Stage) => void }) {
  return (
    <nav className="workbench-stage-nav" aria-label="长文工作台阶段">
      {stageItems.map((item, index) => (
        <button
          className={`workbench-stage ${stage === item.id ? "workbench-stage-active" : ""}`}
          key={item.id}
          type="button"
          aria-current={stage === item.id ? "step" : undefined}
          onClick={() => onChange(item.id)}
        >
          <span className="workbench-stage-number" aria-hidden="true">{index + 1}</span>
          <span><strong>{item.label}</strong><small>{item.description}</small></span>
        </button>
      ))}
    </nav>
  );
}

function VirtualChapterTree({ chapters, selectedId, filter, onFilterChange, onSelect }: {
  chapters: WorkbenchChapter[];
  selectedId: string | null;
  filter: ChapterFilter;
  onFilterChange: (filter: ChapterFilter) => void;
  onSelect: (id: string) => void;
}) {
  const [scrollTop, setScrollTop] = useState(0);
  const viewportRef = useRef<HTMLDivElement>(null);
  const filtered = useMemo(() => chapters.filter((chapter) => {
    const status = chapter.summary?.status ?? "queued";
    if (filter === "needs-review") return Boolean(chapter.summary?.identificationStatus === "succeeded" || chapter.summary?.summaryStatus === "succeeded") && !chapter.currentRewrite;
    if (filter === "running") return ["queued", "running", "stopping", "retry_wait"].includes(status);
    if (filter === "failed") return ["failed", "error"].includes(status) || chapter.summary?.errorKind;
    if (filter === "changed") return Boolean(chapter.currentRewrite);
    return true;
  }), [chapters, filter]);
  const viewportHeight = 430;
  const firstVisible = Math.max(0, Math.floor(scrollTop / rowHeight) - 5);
  const lastVisible = Math.min(filtered.length, firstVisible + Math.ceil(viewportHeight / rowHeight) + 10);
  const visible = filtered.slice(firstVisible, lastVisible);
  return (
    <Card className="chapter-tree-card" aria-label="章节树">
      <div className="card-heading"><div><p className="eyebrow">章节树</p><h2>{filtered.length.toLocaleString()} / {chapters.length.toLocaleString()} 章</h2></div><span className="field-hint">虚拟列表</span></div>
      <div className="chapter-filter" role="group" aria-label="章节状态筛选">
        {(["all", "needs-review", "running", "failed", "changed"] as ChapterFilter[]).map((option) => <button className={filter === option ? "chapter-filter-active" : ""} type="button" key={option} onClick={() => { setScrollTop(0); viewportRef.current?.scrollTo({ top: 0 }); onFilterChange(option); }}>{({ all: "全部", "needs-review": "待审核", running: "进行中", failed: "失败", changed: "已改写" } as Record<ChapterFilter, string>)[option]}</button>)}
      </div>
      {filtered.length === 0 ? <EmptyState icon="⌁" title="没有匹配章节" description="切换筛选条件，或先运行总结和审核。" /> : <div ref={viewportRef} className="chapter-tree-viewport" role="listbox" aria-label="章节列表" onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}>
        <div className="chapter-tree-spacer" style={{ height: filtered.length * rowHeight }}>
          {visible.map((chapter, index) => {
            const status = chapter.currentRewrite?.qualityStatus ?? chapter.summary?.status ?? "queued";
            const position = firstVisible + index;
            return <button className={`chapter-tree-row ${selectedId === chapter.id ? "chapter-tree-row-selected" : ""}`} data-chapter-id={chapter.id} role="option" aria-selected={selectedId === chapter.id} type="button" key={chapter.id} onClick={() => onSelect(chapter.id)} style={{ top: position * rowHeight, height: rowHeight }}>
              <span className="chapter-tree-order">{chapter.order + 1}</span><span className="chapter-tree-copy"><strong>{chapter.title || chapter.id}</strong><small>{chapter.currentRewrite ? `已生成当前候选${chapter.currentRewrite.qualityConfigChanged ? " · 配置已变化" : ""}` : chapter.summary?.summaryStatus ? `总结：${chapter.summary.summaryStatus}` : "尚未运行"}</small></span><StatusBadge tone={statusTone(status)}>{status}</StatusBadge>
            </button>;
          })}
        </div>
      </div>}
    </Card>
  );
}

function VersionStats({ chapter, target }: { chapter: WorkbenchChapter; target: number }) {
  const originalCount = countGraphemesNonWhitespace(chapter.text);
  const rewrittenText = chapter.currentRewrite?.text ?? chapter.text;
  const resultCount = countGraphemesNonWhitespace(rewrittenText);
  const delta = resultCount - originalCount;
  return <div className="version-stats" aria-label={`${chapter.id}版本统计`} data-quality-metric={qualityMetricVersion}><div><span>原文字符</span><strong>{originalCount.toLocaleString()}</strong></div><div><span>当前版本</span><strong>{resultCount.toLocaleString()}</strong></div><div><span>净增</span><strong className={delta < 0 ? "stat-negative" : ""}>{delta >= 0 ? "+" : ""}{delta.toLocaleString()}</strong></div><div><span>目标</span><strong>{target.toLocaleString()}</strong></div><div><span>来源</span><strong>源 {chapter.currentRewrite?.sourceRevision ?? "—"} · 拆分 {chapter.currentRewrite?.splitRevision ?? "—"}</strong></div>{chapter.currentRewrite?.qualityConfigChanged ? <div><span>质量依据</span><strong title={chapter.currentRewrite.qualityConfigChangeReason ?? undefined}>旧结果 · 配置已变化</strong></div> : null}</div>;
}

function SummaryStage({ payload, result, onStart, onControl, busy, error }: {
  payload: WorkbenchPayload;
  result: SummaryResult | null;
  onStart: () => void;
  onControl: (action: "stop" | "continue" | "refresh") => void;
  busy: boolean;
  error: string;
}) {
  const status = result?.run.status ?? payload.summaryRun?.status ?? "尚未开始";
  const stopping = status === "stopping";
  return <div className="workbench-stage-panel"><div className="stage-panel-header"><div><p className="eyebrow">第一阶段 / 总结</p><h2>建立章节摘要与原文证据</h2><p className="page-description">状态来自持久化运行记录；停止后只显示服务端确认的 stopping/paused。</p></div><div className="stage-panel-actions"><Button onClick={onStart} loading={busy} disabled={busy || !payload.chapters.length}>开始总结</Button>{["running", "queued", "stopping"].includes(status) ? <Button variant="secondary" onClick={() => onControl(stopping ? "refresh" : "stop")} disabled={busy}>{stopping ? "等待停止" : "停止"}</Button> : null}{["paused", "stopping"].includes(status) ? <Button variant="secondary" onClick={() => onControl("continue")} disabled={busy}>继续</Button> : null}<Button variant="quiet" onClick={() => onControl("refresh")} disabled={busy}>刷新状态</Button></div></div>{error ? <p className="field-error" role="alert">{error}</p> : null}<Card className="run-state-card"><div className="card-heading"><div><p className="eyebrow">运行状态</p><h3>{status}</h3></div><StatusBadge tone={statusTone(status)}>{status}</StatusBadge></div>{stopping ? <p className="stopping-banner" role="status">正在停止：不会派发新的章节任务，已完成结果会保留。</p> : null}<div className="task-stat-grid"><div><span>章节</span><strong>{result?.chapters.length ?? payload.chapters.length}</strong></div><div><span>已完成</span><strong>{result?.chapters.filter((chapter) => ["succeeded", "succeeded_with_review"].includes(chapter.status)).length ?? 0}</strong></div><div><span>失败</span><strong>{result?.chapters.filter((chapter) => chapter.status === "failed").length ?? 0}</strong></div><div><span>审核入口</span><strong>{payload.approvedSceneSet ? "已保存" : "待审核"}</strong></div></div></Card>{result?.warnings.length ? <Card><h3>上下文预算提示</h3>{result.warnings.map((warning) => <p className="field-hint" key={`${warning.chapterId}-${warning.warning}`}>{warning.chapterId}：{warning.warning}（{warning.estimatedChars}/{warning.budgetChars}）</p>)}</Card> : null}</div>;
}

function ReviewStage({ chapter, target, result, candidates, decisions, overrides, busy, onLoad, onDecision, onOverride, onSave }: {
  chapter: WorkbenchChapter;
  target: number;
  result: SummaryResult | null;
  candidates: SceneCandidateResponse[];
  decisions: Record<string, "approve" | "reject">;
  overrides: Record<string, SceneAnchorOverride>;
  busy: boolean;
  onLoad: () => void;
  onDecision: (id: string, decision: "approve" | "reject") => void;
  onOverride: (id: string, value: SceneAnchorOverride) => void;
  onSave: () => void;
}) {
  return <div className="workbench-stage-panel"><div className="stage-panel-header"><div><p className="eyebrow">第二阶段 / 审核</p><h2>{chapter.title || chapter.id} 的原文场景证据</h2><p className="page-description">审核决定哪些原文 byte range 可以进入改写计划；对比视图不会改变授权。</p></div><div className="stage-panel-actions"><Button variant="secondary" onClick={onLoad} loading={busy} disabled={busy || !result}>读取证据</Button><Button onClick={onSave} loading={busy} disabled={busy || candidates.length === 0}>保存审核结果</Button></div></div><VersionStats chapter={chapter} target={target} />{candidates.length === 0 ? <EmptyState icon="⌖" title="等待原文证据" description={result ? "读取当前章节的候选场景后逐项确认。" : "先完成总结，再回到这里审核。"} action={result ? <Button variant="secondary" onClick={onLoad} disabled={busy}>加载当前章节</Button> : undefined} /> : <div className="review-candidate-list">{candidates.map((candidate) => { const source = candidate.source as JsonRecord; const current = overrides[candidate.id] ?? { categoryId: String(source.categoryId ?? "default"), startParagraphId: String(source.startParagraphId ?? ""), endParagraphId: String(source.endParagraphId ?? ""), startQuote: String(source.startQuote ?? ""), endQuote: String(source.endQuote ?? "") }; return <article className="review-candidate" key={candidate.id}><div className="review-candidate-body"><div className="review-candidate-heading"><strong>{String(source.categoryId ?? "未分类")}</strong><span className="field-hint">{candidate.chapterId} · {candidate.startByte ?? "?"}–{candidate.endByte ?? "?"} bytes</span><StatusBadge tone={candidate.highlight ? "success" : "warning"}>{candidate.highlight ? "定位成功" : "需要调整"}</StatusBadge></div>{candidate.highlight ? <p className="review-highlight"><mark>{candidate.highlight.text}</mark></p> : <p className="field-error">找不到唯一原文证据，不能直接进入改写。</p>}<div className="scene-anchor-fields"><TextField label="类别" value={current.categoryId} onChange={(event) => onOverride(candidate.id, { ...current, categoryId: event.target.value })} /><TextField label="起始段落" value={current.startParagraphId} onChange={(event) => onOverride(candidate.id, { ...current, startParagraphId: event.target.value })} /><TextField label="结束段落" value={current.endParagraphId} onChange={(event) => onOverride(candidate.id, { ...current, endParagraphId: event.target.value })} /><TextField label="起始引用" value={current.startQuote} onChange={(event) => onOverride(candidate.id, { ...current, startQuote: event.target.value })} /><TextField label="结束引用" value={current.endQuote} onChange={(event) => onOverride(candidate.id, { ...current, endQuote: event.target.value })} /></div></div><div className="review-candidate-actions"><Button variant={decisions[candidate.id] === "approve" ? "secondary" : "quiet"} size="sm" onClick={() => onDecision(candidate.id, "approve")}>确认</Button><Button variant={decisions[candidate.id] === "reject" ? "secondary" : "quiet"} size="sm" onClick={() => onDecision(candidate.id, "reject")}>驳回</Button></div></article>; })}</div>}</div>;
}

function RewriteStage({ chapter, plan, responseDraft, target, busy, error, onBuildPlan, onDraftChange, onPublish }: {
  chapter: WorkbenchChapter;
  plan: RewritePlan | null;
  responseDraft: Record<string, string>;
  target: number;
  busy: boolean;
  error: string;
  onBuildPlan: () => void;
  onDraftChange: (windowId: string, text: string) => void;
  onPublish: () => void;
}) {
  return <div className="workbench-stage-panel"><div className="stage-panel-header"><div><p className="eyebrow">第三阶段 / 改写</p><h2>冻结范围，生成可审阅候选</h2><p className="page-description">计划只来自已审核场景。候选由 Rust 补丁校验和质量门槛发布，不把 diff 当作权限。</p></div><div className="stage-panel-actions"><Button variant="secondary" onClick={onBuildPlan} loading={busy} disabled={busy}>建立改写计划</Button>{plan ? <Button onClick={onPublish} loading={busy} disabled={busy || plan.skipped}>提交候选</Button> : null}</div></div><VersionStats chapter={chapter} target={target} />{error ? <p className="field-error" role="alert">{error}</p> : null}{!plan ? <EmptyState icon="✎" title="还没有改写计划" description="先在审核阶段保存当前章节的批准场景，再建立 source-bound 计划。" /> : plan.skipped ? <EmptyState icon="⊘" title="当前章节没有可改写场景" description={plan.skipReason ?? "已按原文跳过，质量统计不会把它算作失败。"} /> : <div className="rewrite-window-list">{plan.windows.map((window) => <article className="rewrite-window" key={window.windowId}><div className="rewrite-window-heading"><div><strong>{window.windowId}</strong><span className="field-hint">{window.startByte}–{window.endByte} bytes · 目标净增 {window.targetDelta}</span></div><StatusBadge tone="neutral">原文固定</StatusBadge></div><pre className="rewrite-original">{window.originalText}</pre><label className="rewrite-editor"><span>候选文本</span><textarea value={responseDraft[window.windowId] ?? window.originalText} onChange={(event) => onDraftChange(window.windowId, event.target.value)} aria-label={`${window.windowId} 候选文本`} /></label></article>)}</div>}</div>;
}

function RetryStage({ chapter, plan, responseDraft, quality, busy, error, onRetry, onEdit }: {
  chapter: WorkbenchChapter;
  plan: RewritePlan | null;
  responseDraft: Record<string, string>;
  quality: RewriteQualityResponse | null;
  busy: boolean;
  error: string;
  onRetry: (lane: "technical" | "quality") => void;
  onEdit: () => void;
}) {
  const hasPlan = Boolean(plan && !plan.skipped);
  return <div className="workbench-stage-panel"><div className="stage-panel-header"><div><p className="eyebrow">第四阶段 / 重试</p><h2>分离技术失败与质量修复</h2><p className="page-description">两条按钮调用不同的后端 retryKind；每次候选从原文重建，不叠加上一版。</p></div></div>{error ? <p className="field-error" role="alert">{error}</p> : null}<Card className="retry-lane-card"><div><h3>技术失败重试</h3><p className="field-hint">只处理网络、格式或提交失败。策略拒绝、过期源文与无场景不会被自动归入此集合。</p></div><Button variant="secondary" onClick={() => onRetry("technical")} loading={busy} disabled={busy || !hasPlan}>重试技术失败</Button></Card><Card className="retry-lane-card"><div><h3>质量修复</h3><p className="field-hint">根据实测净增与目标修复，最多两个服务端 round；当前候选仍绑定源文。</p>{quality ? <p className="quality-readout"><StatusBadge tone={statusTone(quality.status)}>{quality.status}</StatusBadge> 净增 {quality.actualDelta} / 目标 {quality.targetDelta} · {quality.originalCount} → {quality.resultCount}</p> : null}</div><Button onClick={() => onRetry("quality")} loading={busy} disabled={busy || !hasPlan}>修复质量</Button></Card><Card className="retry-lane-card retry-user-lane"><div><h3>用户重新生成</h3><p className="field-hint">用户可以在改写阶段编辑候选后重新提交；这条路径不消耗质量修复预算。</p></div><Button variant="quiet" onClick={onEdit} disabled={busy || !hasPlan || Object.keys(responseDraft).length === 0}>编辑候选</Button></Card><p className="field-hint">当前章节：{chapter.id}。重试完成后进入对比阶段，历史版本仍可读取。</p></div>;
}

function DiffReview({ chapter }: { chapter: WorkbenchChapter }) {
  const rewritten = chapter.currentRewrite?.text ?? chapter.text;
  const rows = useMemo(() => buildDiffRows(chapter.text, rewritten), [chapter.text, rewritten]);
  const [changedOnly, setChangedOnly] = useState(false);
  const [cursor, setCursor] = useState(0);
  const [diffScrollTop, setDiffScrollTop] = useState(0);
  const diffViewportRef = useRef<HTMLDivElement>(null);
  const visibleRows = changedOnly ? rows.filter((row) => row.kind !== "equal") : rows;
  const changedRows = rows.filter((row) => row.kind !== "equal");
  const diffRowHeight = 54;
  const firstVisible = Math.max(0, Math.floor(diffScrollTop / diffRowHeight) - 6);
  const lastVisible = Math.min(visibleRows.length, firstVisible + 25);
  const renderedRows = visibleRows.slice(firstVisible, lastVisible);
  const jump = (direction: 1 | -1) => {
    if (!changedRows.length) return;
    const next = (cursor + direction + changedRows.length) % changedRows.length;
    setCursor(next);
    const nextIndex = visibleRows.findIndex((row) => row.id === changedRows[next].id);
    if (nextIndex >= 0) diffViewportRef.current?.scrollTo({ top: Math.max(0, nextIndex * diffRowHeight - diffRowHeight * 3), behavior: "smooth" });
  };
  return <div className="diff-review"><div className="diff-toolbar"><label className="toggle-field"><input type="checkbox" checked={changedOnly} onChange={(event) => { setChangedOnly(event.target.checked); setDiffScrollTop(0); diffViewportRef.current?.scrollTo({ top: 0 }); }} />只看变更</label><span className="diff-count" role="status">{changedRows.length.toLocaleString()} 处变更 · {rows.length.toLocaleString()} 行</span><div className="diff-jump"><Button variant="quiet" size="sm" onClick={() => jump(-1)} disabled={!changedRows.length}>上一个变更</Button><Button variant="quiet" size="sm" onClick={() => jump(1)} disabled={!changedRows.length}>下一个变更</Button></div></div><div className="diff-legend" aria-label="差异图例"><span><i className="diff-marker diff-marker-equal" aria-hidden="true"> </i>相同</span><span><i className="diff-marker diff-marker-changed" aria-hidden="true">~</i>修改</span><span><i className="diff-marker diff-marker-added" aria-hidden="true">+</i>新增</span><span><i className="diff-marker diff-marker-removed" aria-hidden="true">−</i>删除</span></div><div className="diff-grid" aria-label={`${chapter.id}原文与改写对比`}><div className="diff-header"><strong>原文（源版本 {chapter.currentRewrite?.sourceRevision ?? "当前"}）</strong><strong>改写（当前版本）</strong></div><div ref={diffViewportRef} className="diff-body" onScroll={(event) => setDiffScrollTop(event.currentTarget.scrollTop)}><div className="diff-spacer" style={{ height: visibleRows.length * diffRowHeight }}>{renderedRows.map((row, index) => <article className={`diff-row diff-row-${row.kind}`} data-diff-id={row.id} key={row.id} style={{ top: (firstVisible + index) * diffRowHeight }}><div className="diff-cell diff-original"><span className="diff-line-number">{row.oldLine ?? "·"}</span><span>{row.original || " "}</span></div><div className="diff-cell diff-rewritten"><span className="diff-line-number">{row.newLine ?? "·"}</span><span>{row.rewritten || " "}</span></div><span className="diff-row-label">{row.kind === "equal" ? "相同" : row.kind === "changed" ? "修改" : row.kind === "added" ? "新增" : "删除"}</span></article>)}</div></div></div></div>;
}

function CompareStage({ chapter, target, onRefresh }: { chapter: WorkbenchChapter; target: number; onRefresh: () => void }) {
  const [historyId, setHistoryId] = useState<string | null>(null);
  const selected = historyId ? chapter.rewriteHistory.find((revision) => revision.id === historyId) : chapter.currentRewrite;
  const displayChapter = selected && selected !== chapter.currentRewrite ? { ...chapter, currentRewrite: selected } : chapter;
  return <div className="workbench-stage-panel"><div className="stage-panel-header"><div><p className="eyebrow">第五阶段 / 对比</p><h2>{chapter.title || chapter.id} 的差异审阅</h2><p className="page-description">差异来自相同 sourceRevision 的原文和当前/历史 rewrite revision；查看不会授权或提交改写。</p></div><Button variant="quiet" onClick={onRefresh}>刷新当前版本</Button></div><VersionStats chapter={displayChapter} target={target} /><div className="version-picker"><label htmlFor="history-revision">对比版本</label><select id="history-revision" value={historyId ?? "current"} onChange={(event) => setHistoryId(event.target.value === "current" ? null : event.target.value)}><option value="current">当前版本</option>{chapter.rewriteHistory.map((revision, index) => <option key={revision.id} value={revision.id}>历史 {index + 1} · {revision.qualityStatus}{revision.qualityConfigChanged ? " · 配置已变化" : ""} · 源 {revision.sourceRevision}</option>)}</select><span className="field-hint">历史版本 {chapter.rewriteHistory.length} 个；当前指针独立保存。</span></div>{selected ? <DiffReview chapter={displayChapter} /> : <EmptyState icon="⇄" title="还没有改写版本" description="完成审核和改写后，这里会显示原文与当前候选。" />}</div>;
}

type ExportSnapshotView = {
  snapshot: { id: string; mode: string; chapters: Array<{ chapterId: string; source: string; qualityStatus: string; warning?: string | null }>; };
  manifest: {
    statistics: { fullOriginalCount: number; sameScopeOriginalCount: number; outputCount: number; actualDelta: number; growthRate?: number | null };
    warnings: string[];
    files: Array<{ filename: string; format: string; byteLen: number; sha256: string }>;
  };
  destinationNotice: string;
};

function ExportStage({ projectId, payload }: { projectId: string; payload: WorkbenchPayload }) {
  const [mode, setMode] = useState<"full_with_original_fallback" | "selected">("full_with_original_fallback");
  const [selected, setSelected] = useState<string[]>(payload.chapters.filter((chapter) => Boolean(chapter.currentRewrite)).map((chapter) => chapter.id));
  const [formats, setFormats] = useState({ mergedTxt: true, chaptersZip: false, summaryMarkdown: true, summaryJson: true });
  const [preview, setPreview] = useState<ExportSnapshotView | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [nativeDirectory, setNativeDirectory] = useState<string | null>(null);
  useEffect(() => {
    if (!isNativeRuntime()) return;
    void nativeInvoke("native_set_task_activity", { active: busy }).catch(() => undefined);
  }, [busy]);
  const request = () => ({
    projectId,
    sourceId: payload.snapshot.sourceId,
    sourceRevision: payload.snapshot.sourceRevision,
    splitRevision: payload.snapshot.splitRevision,
    mode,
    chapterIds: selected,
    includeShortCandidates: false,
    ...formats,
    mergedEpub: false,
    filenameStem: payload.project.name,
    destination: "browser_download",
    conflictPolicy: "fail",
  });
  const chooseNativeDirectory = async (): Promise<string | null> => {
    if (!isNativeRuntime()) return null;
    const selectedDirectory = await nativeInvoke<{ path: string; writable: boolean } | null>("native_choose_directory", { initial: nativeDirectory });
    if (!selectedDirectory) {
      setNotice("已取消目录选择");
      return null;
    }
    setNativeDirectory(selectedDirectory.path);
    return selectedDirectory.path;
  };
  const nativeRequest = (directory: string) => ({
    ...request(),
    destination: { native_directory: { path: directory } },
  });
  const previewExport = async () => {
    try {
      setBusy(true); setError("");
      if (isAndroidRuntime()) {
        const value = await nativeInvoke<ExportSnapshotView>("preview_export", { request: request() });
        setPreview(value);
      } else if (isNativeRuntime()) {
        const directory = await chooseNativeDirectory();
        if (!directory) return;
        const value = await nativeInvoke<ExportSnapshotView>("preview_export", { request: nativeRequest(directory) });
        setPreview(value);
      } else {
        const value = await requestJson<{ preview: ExportSnapshotView }>(`/api/projects/${projectId}/exports/preview`, { method: "POST", body: JSON.stringify(request()) });
        setPreview(value.preview);
      }
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法预览导出"); } finally { setBusy(false); }
  };
  const createExport = async () => {
    try {
      setBusy(true); setError(""); setNotice("");
      if (isAndroidRuntime()) {
        const result = await nativeInvoke<ExportSnapshotView & { artifacts: Array<{ filename: string; content?: number[] }> }>("create_export", { request: request() });
        setPreview(result);
        let saved = 0;
        for (const artifact of result.artifacts) {
          if (!artifact.content) continue;
          const mimeType = artifact.filename.endsWith(".zip") ? "application/zip" : artifact.filename.endsWith(".json") ? "application/json" : "text/plain";
          const destination = await mobileCreateDocument(artifact.filename, mimeType);
          await mobileWriteDocument(destination.uri, Uint8Array.from(artifact.content));
          saved += 1;
        }
        setNotice(saved ? `已通过系统文档保存 ${saved} 个文件。` : result.destinationNotice);
      } else if (isNativeRuntime()) {
        const directory = await chooseNativeDirectory();
        if (!directory) return;
        const result = await nativeInvoke<ExportSnapshotView & { artifacts: Array<{ filename: string; path?: string }> }>("create_export", { request: nativeRequest(directory) });
        setPreview(result);
        setNotice(result.destinationNotice);
      } else {
        const value = await requestJson<{ result: ExportSnapshotView & { artifacts: Array<{ filename: string; content?: number[] }> } }>(`/api/projects/${projectId}/exports`, { method: "POST", body: JSON.stringify(request()) });
        setPreview(value.result);
        for (const artifact of value.result.artifacts) {
          if (!artifact.content) continue;
          const blob = new Blob([Uint8Array.from(artifact.content)], { type: artifact.filename.endsWith(".json") ? "application/json" : "text/plain" });
          const url = URL.createObjectURL(blob); const anchor = document.createElement("a"); anchor.href = url; anchor.download = artifact.filename; anchor.click(); URL.revokeObjectURL(url);
        }
        setNotice(value.result.destinationNotice);
      }
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法创建导出"); } finally { setBusy(false); }
  };
  const toggleFormat = (key: keyof typeof formats) => setFormats((current) => ({ ...current, [key]: !current[key] }));
  return <div className="workbench-stage-panel"><div className="stage-panel-header"><div><p className="eyebrow">第六阶段 / 部分导出</p><h2>正文、总结与同范围统计</h2><p className="page-description">未完成章节会在 manifest 中说明并回填原文；导出前冻结快照，后续任务不会改变正在生成的文件。</p></div><div className="stage-panel-actions"><Button variant="secondary" onClick={() => void previewExport()} loading={busy}>预览导出</Button><Button onClick={() => void createExport()} loading={busy}>创建导出</Button></div></div>{error ? <p className="field-error" role="alert">{error}</p> : null}{notice ? <p className="workbench-notice" role="status">{notice}</p> : null}<Card><div className="export-options"><label>模式<select value={mode} onChange={(event) => setMode(event.target.value as typeof mode)}><option value="full_with_original_fallback">整书（未完成章回填原文）</option><option value="selected">选定章节</option></select></label><fieldset><legend>文件</legend>{([ ["mergedTxt", "合并 TXT"], ["chaptersZip", "逐章 ZIP"], ["summaryMarkdown", "总结 Markdown"], ["summaryJson", "总结 JSON"] ] as Array<[keyof typeof formats, string]>).map(([key, label]) => <label key={key}><input type="checkbox" checked={formats[key]} onChange={() => toggleFormat(key)} />{label}</label>)}</fieldset></div>{mode === "selected" ? <div className="export-chapter-picker"><strong>选择章节（至少一章）</strong>{payload.chapters.map((chapter) => <label key={chapter.id}><input type="checkbox" checked={selected.includes(chapter.id)} onChange={(event) => setSelected((current) => event.target.checked ? [...new Set([...current, chapter.id])] : current.filter((id) => id !== chapter.id))} />{chapter.title || chapter.id}{chapter.currentRewrite ? " · 已改写" : " · 原文回填"}</label>)}</div> : null}{isNativeRuntime() && !isAndroidRuntime() ? <p className="field-hint">导出目录：{nativeDirectory ?? "点击预览或创建导出选择目录"}{nativeDirectory ? <Button variant="quiet" size="sm" onClick={() => void nativeInvoke("native_open_directory", { path: nativeDirectory })}>打开目录</Button> : null}</p> : isAndroidRuntime() ? <p className="field-hint">Android 导出会逐个打开系统文档保存位置，并通过 SAF 写入 content URI。</p> : null}</Card>{preview ? <Card><div className="card-heading"><div><p className="eyebrow">ExportSnapshot {preview.snapshot.id.slice(0, 8)}</p><h3>同范围统计</h3></div><StatusBadge tone={preview.manifest.warnings.length ? "warning" : "success"}>{preview.manifest.warnings.length ? "含回填说明" : "可导出"}</StatusBadge></div><div className="version-stats"><div><span>整书原文</span><strong>{preview.manifest.statistics.fullOriginalCount.toLocaleString()}</strong></div><div><span>本次范围原文</span><strong>{preview.manifest.statistics.sameScopeOriginalCount.toLocaleString()}</strong></div><div><span>输出</span><strong>{preview.manifest.statistics.outputCount.toLocaleString()}</strong></div><div><span>净增</span><strong>{preview.manifest.statistics.actualDelta >= 0 ? "+" : ""}{preview.manifest.statistics.actualDelta.toLocaleString()}</strong></div></div>{preview.manifest.warnings.length ? <ul className="export-warning-list">{preview.manifest.warnings.map((warning) => <li key={warning}>{warning}</li>)}</ul> : null}<p className="field-hint">{preview.destinationNotice}</p><ul className="export-file-list">{preview.manifest.files.map((file) => <li key={file.filename}><span>{file.filename}</span><span>{file.byteLen.toLocaleString()} bytes · {file.sha256.slice(0, 12)}</span></li>)}</ul></Card> : null}</div>;
}

export function Workbench({ projectId }: { projectId: string }) {
  const [payload, setPayload] = useState<WorkbenchPayload | null>(null);
  const [summaryResult, setSummaryResult] = useState<SummaryResult | null>(null);
  const [stage, setStage] = useState<Stage>("summary");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [filter, setFilter] = useState<ChapterFilter>("all");
  const [candidates, setCandidates] = useState<SceneCandidateResponse[]>([]);
  const [decisions, setDecisions] = useState<Record<string, "approve" | "reject"> >({});
  const [overrides, setOverrides] = useState<Record<string, SceneAnchorOverride>>({});
  const [plans, setPlans] = useState<Record<string, RewritePlan>>({});
  const [drafts, setDrafts] = useState<Record<string, Record<string, string>>>({});
  const [quality, setQuality] = useState<Record<string, RewriteQualityResponse | null>>({});
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  useEffect(() => {
    if (!isNativeRuntime()) return;
    void nativeInvoke("native_set_task_activity", { active: busy }).catch(() => undefined);
  }, [busy]);

  const load = async () => {
    try {
      setError("");
      const next = await requestJson<WorkbenchPayload>(`/api/projects/${projectId}/workspace`);
      setPayload(next);
      setSummaryResult(next.summaryRun ? await requestJson<SummaryResult>(`/api/summary-runs/${next.summaryRun.id}`) : null);
      setSelectedId((current) => current && next.chapters.some((chapter) => chapter.id === current) ? current : next.chapters[0]?.id ?? null);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "无法读取工作台");
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => { void load(); }, [projectId]);
  const chapter = payload?.chapters.find((item) => item.id === selectedId) ?? payload?.chapters[0] ?? null;
  const plan = chapter ? plans[chapter.id] ?? null : null;
  const responseDraft = chapter ? drafts[chapter.id] ?? {} : {};

  useEffect(() => {
    setCandidates([]);
    setDecisions({});
    setOverrides({});
    setNotice("");
  }, [selectedId]);

  const controlSummary = async (action: "stop" | "continue" | "refresh") => {
    if (!summaryResult) return;
    try {
      setBusy(true); setError("");
      if (action !== "refresh") await requestJson(`/api/summary-runs/${summaryResult.run.id}/${action}`, { method: "POST" });
      const result = await requestJson<SummaryResult>(`/api/summary-runs/${summaryResult.run.id}`);
      setSummaryResult(result); await load();
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法更新总结状态"); } finally { setBusy(false); }
  };
  const startSummary = async () => {
    if (!payload) return;
    try {
      setBusy(true); setError("");
      const created = await requestJson<{ run: SummaryRunResponse }>(`/api/projects/${projectId}/summary-runs`, { method: "POST", body: JSON.stringify({ sourceId: payload.snapshot.sourceId, sourceRevision: payload.snapshot.sourceRevision, splitRevision: payload.snapshot.splitRevision, snapshotJson: JSON.stringify(payload.snapshot), idempotencyKey: newId(), options: {} }) });
      const result = await requestJson<SummaryResult>(`/api/summary-runs/${created.run.id}/process`, { method: "POST" });
      setSummaryResult(result); setStage("review"); await load();
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法开始总结"); } finally { setBusy(false); }
  };
  const loadCandidates = async () => {
    if (!summaryResult || !chapter) return;
    try {
      setBusy(true); setError("");
      const response = await requestJson<{ candidates: SceneCandidateResponse[] }>(`/api/summary-runs/${summaryResult.run.id}/scene-candidates?chapterIds=${encodeURIComponent(chapter.id)}`);
      setCandidates(response.candidates);
      setDecisions(Object.fromEntries(response.candidates.map((candidate) => [candidate.id, candidate.decision === "rejected" || candidate.reviewRequired ? "reject" : "approve"])));
      setOverrides(Object.fromEntries(response.candidates.map((candidate) => { const source = candidate.source as JsonRecord; return [candidate.id, { categoryId: String(source.categoryId ?? "default"), startParagraphId: String(source.startParagraphId ?? ""), endParagraphId: String(source.endParagraphId ?? ""), startQuote: String(source.startQuote ?? ""), endQuote: String(source.endQuote ?? "") } satisfies SceneAnchorOverride]; })));
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法读取场景证据"); } finally { setBusy(false); }
  };
  const saveReview = async () => {
    if (!payload || !summaryResult || !chapter || !candidates.length) return;
    try {
      setBusy(true); setError("");
      const categories = [...new Set(candidates.map((candidate) => overrides[candidate.id]?.categoryId || "default"))].map((id) => ({ id, name: id, rule: "用户审核通过的原文场景", enabled: true }));
      await requestJson(`/api/summary-runs/${summaryResult.run.id}/approved-scenes`, { method: "POST", body: JSON.stringify({ sourceRevision: payload.snapshot.sourceRevision, splitRevision: payload.snapshot.splitRevision, chapterIds: [chapter.id], categories, decisions: candidates.map((candidate) => ({ candidateId: candidate.id, action: decisions[candidate.id] ?? "reject", ...(overrides[candidate.id] ?? {}) })) }) });
      setNotice("审核集合已保存。现在可以建立改写计划。"); await load(); setStage("rewrite");
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法保存场景审核"); } finally { setBusy(false); }
  };
  const buildPlan = async () => {
    if (!payload || !chapter || !payload.approvedSceneSet) { setError("请先完成当前章节审核；改写计划需要 source-bound approved scene set。"); return; }
    try {
      setBusy(true); setError("");
      const approved = { ...payload.approvedSceneSet, scenes: payload.approvedSceneSet.scenes.filter((scene) => scene.chapterId === chapter.id) };
      const response = await requestJson<{ plan: RewritePlan }>("/api/rewrite/plan", { method: "POST", body: JSON.stringify({ sourceRevision: payload.snapshot.sourceRevision, splitRevision: payload.snapshot.splitRevision, sourceHash: payload.source.hash, targetDelta: payload.snapshot.targetCharacters, approvedSceneSet: approved, chapters: [{ chapterId: chapter.id, text: chapter.text, protectedRanges: [], precedingContext: "", followingContext: "" }], rules: approved.categoryRules.map((rule) => ({ id: rule.id, name: rule.name, rule: rule.rule, enabled: rule.enabled })), fixedFacts: {}, contextChars: 200, maxInputTokens: 12000, maxOutputTokens: 0, tokenLimit: 0 }) });
      const generated = new Map<string, string>();
      if (!response.plan.skipped && response.plan.windows.length) {
        const runId = newId();
        let groups: RewriteAllocationGroup[] = response.plan.windows.map((window) => ({ windowIds: [window.windowId], budgets: [{ windowId: window.windowId, targetDelta: window.targetDelta }] }));
        if (response.plan.windows.length > 0) {
          const allocation = await requestJson<RewriteAllocationResponse>("/api/rewrite/allocate", { method: "POST", body: JSON.stringify({ projectId, sourceId: payload.snapshot.sourceId, sourceRevision: payload.snapshot.sourceRevision, splitRevision: payload.snapshot.splitRevision, plan: response.plan, chapters: [{ chapterId: chapter.id, title: chapter.title ?? chapter.id, text: chapter.text, protectedRanges: [], precedingContext: "", followingContext: "" }] }) });
          if (!allocation.plan?.budget) throw new Error("字数分配缺少最终预算，请更新服务端后重试");
          response.plan = allocation.plan;
          groups = readRewriteAllocation(response.plan, response.plan.windows, allocation);
        }
        const windowsById = new Map(response.plan.windows.map((window) => [window.windowId, window]));
        for (const [groupIndex, group] of groups.entries()) {
          const budgets = new Map(group.budgets.map((budget) => [budget.windowId, budget.targetDelta]));
          const groupWindows = group.windowIds.map((windowId) => {
            const window = windowsById.get(windowId);
            if (!window) throw new Error(`场景字数规划引用了未知窗口：${windowId}`);
            return { ...window, targetDelta: budgets.get(windowId) ?? window.targetDelta };
          });
          for (const window of groupWindows.filter((window) => window.targetDelta === 0)) generated.set(window.windowId, window.originalText);
          const executableWindows = groupWindows.filter((window) => window.targetDelta > 0);
          if (!executableWindows.length) continue;
          const groupTarget = group.budgets.reduce((sum, budget) => sum + budget.targetDelta, 0);
          const groupPlan: RewritePlan = {
            ...response.plan,
            planId: `${response.plan.planId}:${runId}:group:${groupIndex}`,
            targetDelta: groupTarget,
            totalTargetDelta: groupTarget,
            windows: executableWindows,
          };
          const generatedResponse = await requestJson<{ replacements: Array<{ windowId: string; replacement: string }> }>("/api/rewrite/generate", { method: "POST", body: JSON.stringify({ projectId, sourceId: payload.snapshot.sourceId, sourceRevision: payload.snapshot.sourceRevision, splitRevision: payload.snapshot.splitRevision, plan: groupPlan, chapters: [{ chapterId: chapter.id, title: chapter.title ?? chapter.id, text: chapter.text, protectedRanges: [], precedingContext: "", followingContext: "" }] }) });
          for (const replacement of generatedResponse.replacements) generated.set(replacement.windowId, replacement.replacement);
        }
      }
      setPlans((current) => ({ ...current, [chapter.id]: response.plan }));
      setDrafts((current) => ({ ...current, [chapter.id]: Object.fromEntries(response.plan.windows.map((window) => [window.windowId, generated.get(window.windowId) ?? window.originalText])) }));
      setNotice(response.plan.skipped ? "当前章节没有可执行场景。" : `已完成 ${response.plan.windows.length} 个场景；原计划 ${response.plan.budget?.requestedTargetDelta ?? response.plan.targetDelta} 字／保底后 ${response.plan.totalTargetDelta} 字。`);
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法建立改写计划"); } finally { setBusy(false); }
  };
  const publish = async (lane: "initial" | "technical_failure" | "quality_repair") => {
    if (!payload || !chapter || !plan || plan.skipped) return;
    try {
      setBusy(true); setError("");
      const replacements = plan.windows.map((window) => ({ windowId: window.windowId, replacement: responseDraft[window.windowId] ?? window.originalText }));
      if (lane !== "initial" && replacements.every((replacement, index) => replacement.replacement === plan.windows[index].originalText)) {
        replacements[0].replacement = `${replacements[0].replacement}\n\n（用户触发的第${lane === "quality_repair" ? "质量修复" : "技术重试"}候选）`;
      }
      const responseJson = JSON.stringify({ replacements });
      const request: RewritePublicationRequest = { projectId, sourceId: payload.snapshot.sourceId, sourceRevision: payload.snapshot.sourceRevision, splitRevision: payload.snapshot.splitRevision, plan, chapters: [{ chapterId: chapter.id, text: chapter.text, protectedRanges: [], precedingContext: "", followingContext: "" }], responseJson, responseId: newId(), retryKind: lane, qualityRepairRound: lane === "quality_repair" ? 1 : 0 };
      const endpoint = lane === "technical_failure" ? "/api/rewrite/technical-retry" : lane === "quality_repair" ? "/api/rewrite/quality-retry" : "/api/rewrite/publish";
      const result = await requestJson<{ result: RewritePublicationResponse }>(endpoint, { method: "POST", body: JSON.stringify(request) });
      const chapterQuality = result.result.quality.find((item) => item.chapterId === chapter.id)?.evaluation ?? null;
      setQuality((current) => ({ ...current, [chapter.id]: chapterQuality }));
      setNotice(`候选已发布（${result.result.patchSets.length} 个章节补丁）。`); await load(); setStage(lane === "initial" ? "retry" : "compare");
    } catch (cause) { setError(cause instanceof Error ? cause.message : "无法发布改写候选"); } finally { setBusy(false); }
  };
  if (loading) return <div className="workbench-loading"><LoadingState label="正在加载工作台源文、章节和历史版本" /></div>;
  if (!payload) return <ErrorState title="工作台无法加载" description={error || "服务端没有返回可复现的源文快照。"} action={<Button variant="secondary" onClick={() => { setLoading(true); void load(); }}>重新加载</Button>} />;
  if (!payload.chapters.length) return <EmptyState icon="⌘" title="当前拆分没有章节" description="先在拆分预览中确认至少一个章节，再打开长文工作台。" />;
  return <div className="workbench-page"><StageNavigation stage={stage} onChange={setStage} /><div className="workbench-layout"><aside className="workbench-sidebar"><VirtualChapterTree chapters={payload.chapters} selectedId={chapter?.id ?? null} filter={filter} onFilterChange={setFilter} onSelect={setSelectedId} /><Card className="workbench-project-meta"><p className="eyebrow">项目快照</p><strong>{payload.project.name}</strong><span>源版本 {payload.snapshot.sourceRevision} · 拆分 {payload.snapshot.splitRevision}</span><span>{payload.source.encoding} · {payload.source.byteLen.toLocaleString()} bytes</span></Card></aside><main className="workbench-main" aria-live="polite">{error && stage !== "summary" && stage !== "review" && stage !== "rewrite" && stage !== "retry" ? <p className="field-error" role="alert">{error}</p> : null}{notice ? <p className="workbench-notice" role="status">{notice}</p> : null}{stage === "export" ? <ExportStage projectId={projectId} payload={payload} /> : chapter ? stage === "summary" ? <SummaryStage payload={payload} result={summaryResult} onStart={() => void startSummary()} onControl={(action) => void controlSummary(action)} busy={busy} error={error} /> : stage === "review" ? <ReviewStage chapter={chapter} target={payload.snapshot.targetCharacters} result={summaryResult} candidates={candidates} decisions={decisions} overrides={overrides} busy={busy} onLoad={() => void loadCandidates()} onDecision={(id, decision) => setDecisions((current) => ({ ...current, [id]: decision }))} onOverride={(id, value) => setOverrides((current) => ({ ...current, [id]: value }))} onSave={() => void saveReview()} /> : stage === "rewrite" ? <RewriteStage chapter={chapter} plan={plan} responseDraft={responseDraft} target={payload.snapshot.targetCharacters} busy={busy} error={error} onBuildPlan={() => void buildPlan()} onDraftChange={(windowId, text) => setDrafts((current) => ({ ...current, [chapter.id]: { ...(current[chapter.id] ?? {}), [windowId]: text } }))} onPublish={() => void publish("initial")} /> : stage === "retry" ? <RetryStage chapter={chapter} plan={plan} responseDraft={responseDraft} quality={quality[chapter.id] ?? null} busy={busy} error={error} onRetry={(lane) => void publish(lane === "technical" ? "technical_failure" : "quality_repair")} onEdit={() => setStage("rewrite")} /> : <CompareStage chapter={chapter} target={payload.snapshot.targetCharacters} onRefresh={() => { setLoading(true); void load(); }} /> : null}</main></div></div>;
}
