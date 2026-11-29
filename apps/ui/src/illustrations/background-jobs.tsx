import { generationProgress } from "./batch-progress";
import { BackgroundVideoJobs, useVideoTaskCounts } from "./background-video-jobs";
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import type { IllustrationBatchOverviewEntry, ImageJobOverviewEntry, ImageJobOverviewResponse } from "@renovel/contracts/illustration";
import type { IllustrationClient, ImageJobsChange } from "./client";
import { BackgroundJobPoller, IMAGE_JOBS_CHANGED_EVENT, initialBackgroundJobs, orderBackgroundEvents, updateBackgroundJobs } from "./background-job-state";
import { PURPOSE_LABELS, RUNNING_STATUSES } from "./state";
import type { OpenView } from "./types";
import { mountTaskNavigation, taskPanelViewport, type TaskPanelViewport } from "./background-job-layout";
import { batchEventSignature, batchHistoryDeleteSelection, canDismissBatch, canDismissJob, historyDeleteSelection, isUnsuccessfulBatch, isUnsuccessfulJob, JOB_DISMISSALS_STORAGE_KEY, jobEventSignature, matchingDismissalEvents, readJobDismissals, retireLegacyDismissals } from "./background-job-dismissals";
import "./background-jobs.css";

const STATUS_LABELS: Record<ImageJobOverviewEntry["status"], string> = {
  queued: "等待生成", sent: "等待模型", running: "正在生成", succeeded: "已完成",
  failed: "生成失败", cancelled: "已取消", unknown: "结果未知", abandoned: "已放弃追踪",
};
const BATCH_STATUS_LABELS: Record<IllustrationBatchOverviewEntry["status"], string> = {
  queued: "等待调度", running: "批量生成中", cancelling: "正在取消", completed: "已完成", completed_with_failures: "部分失败", cancelled: "已取消",
};

interface LocalNotices { events: Set<string>; error: string }
type MediaTab = "image" | "video";
interface ClearConfirmation { kind: "single" | "selected" | "unsuccessful" | "all"; jobs: ImageJobOverviewEntry[]; batches: IllustrationBatchOverviewEntry[]; signatures: Set<string> }
const READ_NOTICE_ERROR = "无法读取旧版通知清理记录，已显示服务器中的图片任务。请重试迁移。";
function loadLocalNotices(): LocalNotices {
  try { return { events: typeof window === "undefined" ? new Set() : readJobDismissals(window.localStorage), error: "" }; }
  catch { return { events: new Set(), error: READ_NOTICE_ERROR }; }
}

function trapPanelFocus(event: KeyboardEvent<HTMLElement>) {
  if (event.key !== "Tab") return;
  const controls = [...event.currentTarget.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled):not([type="hidden"]), select:not(:disabled), textarea:not(:disabled), a[href], [tabindex]:not([tabindex="-1"])')]
    .filter(control => control.tabIndex >= 0 && control.getClientRects().length && getComputedStyle(control).visibility !== "hidden");
  const first = controls[0], last = controls.at(-1);
  if (!first) { event.preventDefault(); return; }
  if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); }
  if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); }
}

export function BackgroundJobs({ client, onOpen }: { client: IllustrationClient; onOpen: (view: OpenView) => void }) {
  const [snapshot, setSnapshot] = useState(initialBackgroundJobs);
  const [batchRows, setBatchRows] = useState<IllustrationBatchOverviewEntry[]>([]);
  const [opened, setOpened] = useState(false);
  const [media, setMedia] = useState<MediaTab>("image");
  const mediaRef = useRef(media);
  mediaRef.current = media;
  const [error, setError] = useState("");
  const [clearError, setClearError] = useState("");
  const [page, setPage] = useState(1);
  const [localNotices, setLocalNotices] = useState(loadLocalNotices);
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [confirmation, setConfirmation] = useState<ClearConfirmation | null>(null);
  const [noticeMessage, setNoticeMessage] = useState("");
  const [clearing, setClearing] = useState(false);
  const [navigation, setNavigation] = useState<HTMLElement | null>(null);
  const [viewport, setViewport] = useState<TaskPanelViewport | null>(null);
  const openRef = useRef(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLElement>(null);
  const poller = useRef<BackgroundJobPoller | null>(null);
  const legacyRef = useRef(localNotices.events);
  const migrationAttempted = useRef(false);
  const migrationRunning = useRef(false);
  const clearingRef = useRef(false);
  const deletedIds = useRef(new Set<string>());
  const deletedBatchIds = useRef(new Set<string>());
  const confirmationRef = useRef<ClearConfirmation | null>(null);
  const confirmationOrigin = useRef<HTMLElement | null>(null);
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const dock = mountTaskNavigation(document);
    setNavigation(dock.element);
    return dock.dispose;
  }, []);
  useEffect(() => {
    if (!opened) return;
    const update = () => setViewport(taskPanelViewport(window));
    const surfaces: (Window | VisualViewport)[] = [window];
    if (window.visualViewport) surfaces.push(window.visualViewport);
    try { if (window.parent !== window && window.parent.visualViewport) surfaces.push(window.parent.visualViewport); } catch { /* Local viewport remains available. */ }
    surfaces.forEach(surface => { surface.addEventListener("resize", update); surface.addEventListener("scroll", update); });
    update();
    return () => surfaces.forEach(surface => { surface.removeEventListener("resize", update); surface.removeEventListener("scroll", update); });
  }, [opened]);
  useEffect(() => {
    let active = true;
    const migrateLegacy = async (jobs: ImageJobOverviewEntry[]) => {
      if (!legacyRef.current.size || migrationAttempted.current || migrationRunning.current) return;
      migrationAttempted.current = true; migrationRunning.current = true;
      const frozen = new Set(legacyRef.current);
      let acknowledged = false;
      try {
        const matching = matchingDismissalEvents(jobs, frozen, new Set());
        if (matching.length) await client.deleteHistory(matching.map(historyDeleteSelection));
        acknowledged = true;
        const remaining = retireLegacyDismissals(window.localStorage, frozen);
        legacyRef.current = remaining;
        if (active) setLocalNotices({ events: remaining, error: "" });
        migrationAttempted.current = false;
      } catch {
        if (active) setLocalNotices(previous => ({ ...previous, error: acknowledged
          ? "旧清理记录已同步，但本机迁移标记无法保存。请重试迁移；新的任务结果不会被删除。"
          : "旧清理记录尚未同步，服务器记录仍保留。请检查连接或存储空间后重试迁移。" }));
      } finally { migrationRunning.current = false; }
    };
    const reader = new BackgroundJobPoller(
      async () => {
        const payload = await client.request<ImageJobOverviewResponse>("GET", "/api/illustration-jobs");
        if (active) setBatchRows((payload.batches ?? []).filter(batch => !deletedBatchIds.current.has(batch.id)));
        return payload.jobs;
      },
      jobs => {
        const visible = jobs.filter(job => !deletedIds.current.has(job.id));
        setError("");
        setSnapshot(previous => { const next = updateBackgroundJobs(previous, visible, legacyRef.current); return openRef.current && mediaRef.current === "image" && !confirmationRef.current ? { ...next, unreadIds: [] } : next; });
        void migrateLegacy(visible);
      },
      reason => setError(reason instanceof Error ? reason.message : String(reason)),
    );
    poller.current = reader;
    const refresh = () => { void reader.refresh(); };
    const changed = (event: Event) => {
      const change = (event as CustomEvent<ImageJobsChange | undefined>).detail;
      for (const id of change?.deletedJobIds ?? []) deletedIds.current.add(id);
      setSnapshot(previous => ({ ...previous, jobs: previous.jobs.filter(job => !deletedIds.current.has(job.id)), unreadIds: previous.unreadIds.filter(id => !deletedIds.current.has(id)) }));
      for (const id of change?.deletedBatchIds ?? []) deletedBatchIds.current.add(id);
      setBatchRows(previous => previous.filter(batch => !deletedBatchIds.current.has(batch.id)));
      reader.invalidate();
    };
    window.addEventListener(IMAGE_JOBS_CHANGED_EVENT, changed);
    window.addEventListener("focus", refresh);
    reader.start();
    return () => { active = false; reader.stop(); window.removeEventListener(IMAGE_JOBS_CHANGED_EVENT, changed); window.removeEventListener("focus", refresh); poller.current = null; };
  }, [client]);
  useEffect(() => {
    const synchronize = (event: StorageEvent) => {
      if (event.key !== JOB_DISMISSALS_STORAGE_KEY && event.key !== null) return;
      const next = loadLocalNotices();
      legacyRef.current = next.events; migrationAttempted.current = false;
      setLocalNotices(next);
      poller.current?.invalidate();
    };
    window.addEventListener("storage", synchronize);
    return () => window.removeEventListener("storage", synchronize);
  }, []);
  useEffect(() => {
    const visibleEvents = new Set([
      ...snapshot.jobs.filter(canDismissJob).map(jobEventSignature),
      ...batchRows.filter(canDismissBatch).map(batchEventSignature),
    ]);
    setSelected(previous => {
      const next = new Set([...previous].filter(signature => visibleEvents.has(signature)));
      return next.size === previous.size ? previous : next;
    });
  }, [snapshot.jobs, batchRows]);
  useLayoutEffect(() => {
    if (clearing) panel.current?.focus();
    else if (confirmation) panel.current?.querySelector<HTMLButtonElement>("[data-notice-cancel]")?.focus();
    else if (opened && media === "image") setSnapshot(previous => ({ ...previous, unreadIds: [] }));
  }, [confirmation, opened, clearing, media]);
  const videoCounts = useVideoTaskCounts(client, opened && media === "video");
  const activeCount = snapshot.jobs.filter(job => RUNNING_STATUSES.has(job.status)).length;
  const activeBatchCount = batchRows.filter(batch => ["queued", "running", "cancelling"].includes(batch.status)).length;
  const visibleJobs = snapshot.jobs;
  const visibleBatches = batchRows.filter(batch => batch.purpose !== "character" || generationProgress(batch).total > 0);
  const orderedEvents = orderBackgroundEvents(visibleJobs, visibleBatches);
  const clearableJobs = visibleJobs.filter(canDismissJob);
  const clearableBatches = visibleBatches.filter(canDismissBatch);
  const unsuccessfulJobs = clearableJobs.filter(isUnsuccessfulJob);
  const unsuccessfulBatches = clearableBatches.filter(isUnsuccessfulBatch);
  const selectedJobs = matchingDismissalEvents(visibleJobs, selected, new Set());
  const selectedBatches = visibleBatches.filter(batch => canDismissBatch(batch) && selected.has(batchEventSignature(batch)));
  const selectedEventCount = selectedJobs.length + selectedBatches.length;
  const pages = Math.max(1, Math.ceil(orderedEvents.length / 10));
  const currentPage = Math.min(page, pages);
  const pageEvents = orderedEvents.slice((currentPage - 1) * 10, currentPage * 10);
  const selectableCurrentPageEvents = pageEvents.flatMap(event => event.kind === "batch"
    ? canDismissBatch(event.value) ? [batchEventSignature(event.value)] : []
    : canDismissJob(event.value) ? [jobEventSignature(event.value)] : []);
  useEffect(() => { if (list.current) list.current.scrollTop = 0; }, [currentPage]);
  const resetSelection = () => { setSelected(new Set()); setConfirmation(null); confirmationRef.current = null; };
  const closePanel = () => { if (clearingRef.current) return; openRef.current = false; setOpened(false); resetSelection(); requestAnimationFrame(() => trigger.current?.focus({ preventScroll: true })); };
  const togglePanel = () => {
    if (opened) { closePanel(); return; }
    openRef.current = true; setMedia("image"); setOpened(true);
    void poller.current?.refresh();
    requestAnimationFrame(() => panel.current?.querySelector<HTMLButtonElement>("header button")?.focus({ preventScroll: true }));
  };
  const selectMedia = (next: MediaTab) => {
    openRef.current = next === "image";
    setMedia(next);
  };
  const handleTabKey = (event: KeyboardEvent<HTMLDivElement>) => {
    const next = event.key === "Home" ? "image" : event.key === "End" ? "video"
      : event.key === "ArrowLeft" || event.key === "ArrowRight" ? (media === "image" ? "video" : "image") : null;
    if (!next) return;
    event.preventDefault();
    selectMedia(next);
    document.getElementById(`renovel-media-tab-${next}`)?.focus();
  };
  const openWorkspace = (view: OpenView) => {
    openRef.current = false; setOpened(false); resetSelection();
    trigger.current?.focus({ preventScroll: true });
    onOpen(view);
  };
  const openProject = (job: ImageJobOverviewEntry) => openWorkspace({ projectId: job.projectId, view: job.purpose === "cover" ? "cover" : "workspace", purpose: job.purpose, targetId: job.targetId });
  const openBatch = (batch: IllustrationBatchOverviewEntry) => openWorkspace({ projectId: batch.projectId, view: "workspace", purpose: batch.purpose ?? "scene", targetId: null, batchId: batch.id });
  const restoreConfirmationFocus = () => requestAnimationFrame(() => {
    if (confirmationOrigin.current?.isConnected) confirmationOrigin.current.focus();
    else panel.current?.querySelector<HTMLButtonElement>("header button")?.focus();
  });
  const cancelClear = () => { if (clearingRef.current) return; setConfirmation(null); confirmationRef.current = null; restoreConfirmationFocus(); };
  const askClear = (kind: ClearConfirmation["kind"], jobs: ImageJobOverviewEntry[], batches: IllustrationBatchOverviewEntry[] = []) => {
    const targets = jobs.filter(canDismissJob).map(job => ({ ...job }));
    const batchTargets = batches.filter(canDismissBatch).map(batch => ({ ...batch }));
    if (!targets.length && !batchTargets.length) return;
    const next = { kind, jobs: targets, batches: batchTargets, signatures: new Set([...targets.map(jobEventSignature), ...batchTargets.map(batchEventSignature)]) };
    confirmationOrigin.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    confirmationRef.current = next; setConfirmation(next); setNoticeMessage("");
    setClearError("");
  };
  const confirmClear = async () => {
    const frozen = confirmationRef.current;
    if (!frozen || clearingRef.current) return;
    clearingRef.current = true; setClearing(true); setClearError("");
    try {
      const result = await client.deleteHistory(frozen.jobs.map(historyDeleteSelection), frozen.batches.map(batchHistoryDeleteSelection));
      setSelected(previous => new Set([...previous].filter(signature => !frozen.signatures.has(signature))));
      const deletedCount = result.deletedJobIds.length + (result.deletedBatchIds?.length ?? 0);
      const skippedCount = result.skipped.length + (result.skippedBatches?.length ?? 0);
      setNoticeMessage(`已清理 ${deletedCount} 条图片任务及不再使用的提示词草稿，成功图片和正文插图已保留。${skippedCount ? ` ${skippedCount} 条记录因状态变化、正在生成或已不存在而跳过。` : ""}`);
      setConfirmation(null); confirmationRef.current = null; restoreConfirmationFocus();
      requestAnimationFrame(() => { if (list.current) list.current.scrollTop = 0; });
    } catch { setClearError("清理未完成，记录仍然保留。请检查连接或存储空间后重试。"); }
    finally { clearingRef.current = false; setClearing(false); }
  };
  const retryMigration = () => {
    const next = loadLocalNotices(); legacyRef.current = next.events; setLocalNotices(next);
    migrationAttempted.current = false; poller.current?.invalidate();
  };
  const confirmationCount = confirmation ? confirmation.jobs.length + confirmation.batches.length : 0;
  const confirmationTitle = confirmation ? confirmation.kind === "single" ? "删除这条图片任务通知？" : confirmation.kind === "unsuccessful" ? `清空 ${confirmationCount} 条失败事件通知？` : `${confirmation.kind === "all" ? "清空" : "删除所选"} ${confirmationCount} 条图片任务通知？` : "媒体任务";
  const imageActive = activeCount + activeBatchCount;
  const unreadCount = snapshot.unreadIds.length + videoCounts.unread;
  const badgeCount = unreadCount || imageActive + videoCounts.active;
  const triggerLabel = "媒体任务" + (imageActive ? "，" + imageActive + " 项图片任务进行中" : "")
    + (videoCounts.active ? "，" + videoCounts.active + " 项视频任务进行中" : "")
    + (unreadCount ? "，" + unreadCount + " 项新结果" : "");
  return <div className="renovel-image-tasks">
    {opened ? <div className="ri-background-mask" style={viewport ? { left: viewport.left, top: viewport.top, width: viewport.width, height: viewport.height } : undefined} onMouseDown={event => { if (event.target === event.currentTarget) { if (confirmation) cancelClear(); else closePanel(); } }}><section ref={panel} tabIndex={-1} id="renovel-media-task-panel" className="ri-background-panel" role={confirmation ? "alertdialog" : "dialog"} aria-modal="true" aria-label={confirmation ? "清理图片任务通知确认" : "媒体任务"} onKeyDown={event => {
      if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); if (confirmation) cancelClear(); else closePanel(); }
      trapPanelFocus(event);
    }}>
      <header><div><h2>{confirmationTitle}</h2>{!confirmation && media === "image" && activeCount + activeBatchCount > 0 ? <p>{activeCount + activeBatchCount} 项图片任务正在后台生成</p> : null}</div><button type="button" disabled={clearing} onClick={confirmation ? cancelClear : closePanel} aria-label={confirmation ? "取消通知清理" : "关闭媒体任务面板"}>关闭</button></header>
      {confirmation ? <>
        <div className="ri-background-confirm">
          <p>将同时清理图片任务通知、项目生成记录及不再被其他任务使用的提示词草稿。成功图片、封面和正文插图会保留。</p>
          {confirmation.kind === "unsuccessful" ? <p>失败事件包括生成失败、已取消、结果未知和已放弃追踪。已成功生图的通知会保留。</p> : null}
          <p>只清理本次确认的通知，进行中的任务和之后到达的新结果会保留。</p>
          {confirmation.jobs.some(job => job.status === "unknown") ? <p className="ri-background-unknown">清理结果未知的任务会同时放弃本地追踪，不代表上游停止。请先核查中转端与项目资产库，避免重复生成。</p> : null}
          <ul>{confirmation.batches.map(batch => <li key={batchEventSignature(batch)}>{batch.projectName || "未命名项目"} · 一键生成 · {BATCH_STATUS_LABELS[batch.status] ?? batch.status}</li>)}{confirmation.jobs.map(job => <li key={jobEventSignature(job)}>{job.projectName || "未命名项目"} · {PURPOSE_LABELS[job.purpose]} · {STATUS_LABELS[job.status]}</li>)}</ul>
          {clearError ? <p className="ri-background-error" role="alert">{clearError}</p> : null}
        </div>
        <footer className="ri-background-confirm-actions"><button type="button" data-notice-cancel disabled={clearing} onClick={cancelClear}>取消</button><button type="button" className="ri-background-delete" disabled={clearing} onClick={() => void confirmClear()}>{clearing ? "正在清理…" : "确认清理通知"}</button></footer>
      </> : <>
      <div className="ri-background-tabs" role="tablist" aria-label="媒体任务类型" onKeyDown={handleTabKey}>
        {(["image", "video"] as const).map(tab => <button key={tab} id={`renovel-media-tab-${tab}`} type="button" role="tab" tabIndex={media === tab ? 0 : -1} aria-selected={media === tab} aria-controls="renovel-media-task-tabpanel"
          aria-description={tab === "video" && (videoCounts.unread || videoCounts.active) ? (videoCounts.unread || videoCounts.active) + (videoCounts.unread ? " 项新结果" : " 项任务进行中") : undefined}
          onClick={() => selectMedia(tab)}>{tab === "image" ? "图片任务" : "视频任务"}{tab === "video" && (videoCounts.unread || videoCounts.active) > 0
          ? <span aria-hidden="true" className={videoCounts.unread ? "ri-background-new" : "ri-background-count"}>{Math.min(99, videoCounts.unread || videoCounts.active)}</span> : null}</button>)}
      </div>
      <div className="ri-background-tab-panel" id="renovel-media-task-tabpanel" role="tabpanel" aria-labelledby={`renovel-media-tab-${media}`}>
      {media === "video" ? <BackgroundVideoJobs client={client} onOpenProject={projectId => openWorkspace({ projectId, view: "workspace", initialRecordKind: "video" })} /> : <>
       <p className="ri-background-hint">关闭媒体工作台或切换项目后，图片会继续生成并保存。</p>
      <div ref={list} className="ri-background-list">
        {snapshot.initialized && (visibleJobs.length || visibleBatches.length) ? <div className="ri-background-cleanup" aria-label="图片任务通知清理">
          <p>清理通知会同步移除项目生成记录及不再使用的提示词草稿，保留成功图片。进行中的任务不可清理。</p>
          <div className="ri-background-cleanup-actions">
            <button type="button" disabled={!selectableCurrentPageEvents.length} onClick={() => setSelected(previous => new Set([...previous, ...selectableCurrentPageEvents]))}>选择当前页</button>
            <button type="button" disabled={!selectedEventCount} onClick={() => setSelected(new Set())}>取消选择</button>
            <button type="button" className="ri-background-delete" disabled={!selectedEventCount} onClick={() => askClear("selected", selectedJobs, selectedBatches)}>删除已选（{selectedEventCount}）</button>
            <button type="button" className="ri-background-delete" disabled={!unsuccessfulJobs.length && !unsuccessfulBatches.length} onClick={() => askClear("unsuccessful", unsuccessfulJobs, unsuccessfulBatches)}>清空失败事件</button>
            <button type="button" className="ri-background-delete" disabled={!clearableJobs.length && !clearableBatches.length} onClick={() => askClear("all", clearableJobs, clearableBatches)}>清空全部通知</button>
          </div>
        </div> : null}
        {localNotices.error ? <div className="ri-background-error" role="alert"><p>{localNotices.error}</p><button type="button" onClick={retryMigration}>重试迁移</button></div> : null}
        {noticeMessage ? <p className="ri-background-feedback" role="status">{noticeMessage}</p> : null}
        {error ? <div className="ri-background-error" role="status"><p>{error}</p><button type="button" onClick={() => void poller.current?.refresh()}>重新读取</button></div> : null}
         {!snapshot.initialized && !error ? <p className="ri-background-empty" role="status">正在读取图片任务…</p> : null}
         {snapshot.initialized && !visibleJobs.length && !visibleBatches.length ? <p className="ri-background-empty">当前没有图片任务记录。已保存的图片仍可在所属项目资产库中查看。</p> : null}
         {pageEvents.map(event => {
           if (event.kind === "batch") {
             const batch = event.value;
             return <article key={`batch-${batch.id}`} data-batch-id={batch.id} className="ri-background-batch"><div className="ri-background-job-row"><label className="ri-background-checkbox" title={canDismissBatch(batch) ? "选择此通知" : "进行中的批量任务不可清理"}><input type="checkbox" disabled={!canDismissBatch(batch)} checked={selected.has(batchEventSignature(batch))} aria-label={`选择${batch.projectName || "未命名项目"}的一键生成通知`} onChange={event => setSelected(previous => { const next = new Set(previous), signature = batchEventSignature(batch); if (event.target.checked) next.add(signature); else next.delete(signature); return next; })} /></label><div className="ri-background-job-title"><strong>{batch.projectName || "未命名项目"} · {batch.purpose === "character" ? "角色立绘" : "场景插图"}一键生成</strong><span data-status={batch.status}>{BATCH_STATUS_LABELS[batch.status] ?? batch.status}</span></div></div><p>一键生成 · {new Date(batch.createdAt * 1000).toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" })}</p><p>已完成 {batch.succeeded} / {generationProgress(batch).total} {batch.purpose === "character" ? "项立绘" : "个场景"} · 失败 {batch.failed} · 取消 {batch.cancelled}</p><div className="ri-background-job-actions"><button type="button" onClick={() => openBatch(batch)}>{batch.purpose === "character" ? "查看角色立绘批次" : "查看批次场景"}</button><button type="button" className="ri-background-delete" disabled={!canDismissBatch(batch)} onClick={() => askClear("single", [], [batch])}>删除通知</button></div></article>;
           }
           const job = event.value;
           return <article key={`job-${job.id}`} data-job-id={job.id}>
          <div className="ri-background-job-row"><label className="ri-background-checkbox" title={canDismissJob(job) ? "选择此通知" : "进行中的任务不可清理"}><input type="checkbox" disabled={!canDismissJob(job)} checked={selected.has(jobEventSignature(job))} aria-label={`选择${job.projectName || "未命名项目"}的${PURPOSE_LABELS[job.purpose]}通知`} onChange={event => setSelected(previous => {
            const next = new Set(previous), signature = jobEventSignature(job);
            if (event.target.checked) next.add(signature); else next.delete(signature);
            return next;
          })} /></label><div className="ri-background-job-title"><strong>{job.projectName || "未命名项目"}</strong><span data-status={job.status}>{STATUS_LABELS[job.status] ?? job.status}</span></div></div>
          <p>{PURPOSE_LABELS[job.purpose]} · {new Date(job.createdAt * 1000).toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" })}</p>
          {job.error ? <p className="ri-background-error">{job.error}</p> : null}
          <ImageErrorDetails value={job.errorDetail} />
          {job.canRecover && job.status === "unknown" ? <button type="button" onClick={() => { void client.recover(job.projectId, job.id).then(() => poller.current?.refresh()).catch(() => setError("恢复请求未完成，请进入项目继续恢复原任务")); }}>恢复原任务</button> : null}
          {job.status === "unknown" ? <p>请求结果尚未确认，请进入项目核查。</p> : null}
          <div className="ri-background-job-actions"><button type="button" onClick={() => openProject(job)}>{job.status === "succeeded" ? "查看所属项目图片" : "打开所属项目插图"}</button><button type="button" className="ri-background-delete" disabled={!canDismissJob(job)} onClick={() => askClear("single", [job])}>删除通知</button></div>
        </article>;
         })}
      </div>
      {pages > 1 ? <nav className="ri-background-pages" aria-label="图片任务分页"><button type="button" disabled={currentPage <= 1} onClick={() => setPage(currentPage - 1)}>上一页</button><span>{currentPage} / {pages}</span><button type="button" disabled={currentPage >= pages} onClick={() => setPage(currentPage + 1)}>下一页</button></nav> : null}
      </>}
      </div>
      </>}
    </section></div> : null}
    {navigation ? createPortal(<button ref={trigger} type="button" className="ri-background-trigger" aria-label={triggerLabel} title={triggerLabel} aria-expanded={opened} aria-controls="renovel-media-task-panel" onClick={togglePanel}>
      <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7"><rect x="3" y="3" width="18" height="18" rx="3" /><circle cx="8.5" cy="8.5" r="1.5" /><path d="m3 17 5-5 4 4 3-3 6 6" /></svg><span className="ri-background-trigger-label">媒体任务</span>{badgeCount ? <span aria-hidden="true" className={unreadCount ? "ri-background-new" : "ri-background-count"}>{Math.min(99, badgeCount)}{badgeCount > 99 ? "+" : ""}</span> : null}
    </button>, navigation) : null}
    <span className="ri-background-sr" role="status" aria-live="polite">{unreadCount ? (snapshot.unreadIds.length ? "图片任务有 " + snapshot.unreadIds.length + " 项新结果" : "") + (videoCounts.unread ? " 视频任务有 " + videoCounts.unread + " 项新结果" : "") : ""}</span>
  </div>;
}
import { ImageErrorDetails } from "./image-recovery";
