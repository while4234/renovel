import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import type { ImageJobOverviewEntry, ImageJobOverviewResponse } from "@renovel/contracts/illustration";
import type { IllustrationClient } from "./client";
import { BackgroundJobPoller, IMAGE_JOBS_CHANGED_EVENT, initialBackgroundJobs, updateBackgroundJobs } from "./background-job-state";
import { PURPOSE_LABELS, RUNNING_STATUSES } from "./state";
import type { OpenView } from "./types";
import { mountTaskNavigation, taskPanelViewport, type TaskPanelViewport } from "./background-job-layout";
import { canDismissJob, isDismissedJob, isUnsuccessfulJob, JOB_DISMISSALS_STORAGE_KEY, jobEventSignature, matchingDismissalEvents, readJobDismissals, saveJobDismissals } from "./background-job-dismissals";
import "./background-jobs.css";

const STATUS_LABELS: Record<ImageJobOverviewEntry["status"], string> = {
  queued: "等待生成", sent: "等待模型", running: "正在生成", succeeded: "已完成",
  failed: "生成失败", cancelled: "已取消", unknown: "结果未知", abandoned: "已放弃追踪",
};

interface LocalNotices { events: Set<string>; error: string }
interface ClearConfirmation { kind: "single" | "selected" | "unsuccessful" | "all"; jobs: ImageJobOverviewEntry[]; signatures: Set<string> }
const READ_NOTICE_ERROR = "无法读取本机通知清理记录，已显示全部图片任务。";
function loadLocalNotices(): LocalNotices {
  try { return { events: typeof window === "undefined" ? new Set() : readJobDismissals(window.localStorage), error: "" }; }
  catch { return { events: new Set(), error: READ_NOTICE_ERROR }; }
}

function trapPanelFocus(event: KeyboardEvent<HTMLElement>) {
  if (event.key !== "Tab") return;
  const controls = [...event.currentTarget.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled):not([type="hidden"]), select:not(:disabled), textarea:not(:disabled), a[href], [tabindex]:not([tabindex="-1"])')]
    .filter(control => control.getClientRects().length && getComputedStyle(control).visibility !== "hidden");
  const first = controls[0], last = controls.at(-1);
  if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); }
  if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); }
}

export function BackgroundJobs({ client, onOpen }: { client: IllustrationClient; onOpen: (view: OpenView) => void }) {
  const [snapshot, setSnapshot] = useState(initialBackgroundJobs);
  const [opened, setOpened] = useState(false);
  const [error, setError] = useState("");
  const [page, setPage] = useState(1);
  const [localNotices, setLocalNotices] = useState(loadLocalNotices);
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [confirmation, setConfirmation] = useState<ClearConfirmation | null>(null);
  const [noticeMessage, setNoticeMessage] = useState("");
  const [navigation, setNavigation] = useState<HTMLElement | null>(null);
  const [viewport, setViewport] = useState<TaskPanelViewport | null>(null);
  const openRef = useRef(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLElement>(null);
  const poller = useRef<BackgroundJobPoller | null>(null);
  const dismissedRef = useRef(localNotices.events);
  const jobsRef = useRef(snapshot.jobs);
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
    const reader = new BackgroundJobPoller(
      async () => (await client.request<ImageJobOverviewResponse>("GET", "/api/illustration-jobs")).jobs,
      jobs => { jobsRef.current = jobs; setError(""); setSnapshot(previous => { const next = updateBackgroundJobs(previous, jobs, dismissedRef.current); return openRef.current && !confirmationRef.current ? { ...next, unreadIds: [] } : next; }); },
      reason => setError(reason instanceof Error ? reason.message : String(reason)),
    );
    poller.current = reader;
    const refresh = () => { void reader.refresh(); };
    window.addEventListener(IMAGE_JOBS_CHANGED_EVENT, refresh);
    window.addEventListener("focus", refresh);
    reader.start();
    return () => { reader.stop(); window.removeEventListener(IMAGE_JOBS_CHANGED_EVENT, refresh); window.removeEventListener("focus", refresh); poller.current = null; };
  }, [client]);
  useEffect(() => {
    const synchronize = (event: StorageEvent) => {
      if (event.key !== JOB_DISMISSALS_STORAGE_KEY && event.key !== null) return;
      const next = loadLocalNotices();
      dismissedRef.current = next.events;
      setLocalNotices(next);
      setSnapshot(previous => ({ ...previous, unreadIds: previous.unreadIds.filter(id => previous.jobs.some(job => job.id === id && !isDismissedJob(job, next.events))) }));
    };
    window.addEventListener("storage", synchronize);
    return () => window.removeEventListener("storage", synchronize);
  }, []);
  useEffect(() => {
    const visibleEvents = new Set(snapshot.jobs.filter(job => canDismissJob(job) && !isDismissedJob(job, localNotices.events)).map(jobEventSignature));
    setSelected(previous => {
      const next = new Set([...previous].filter(signature => visibleEvents.has(signature)));
      return next.size === previous.size ? previous : next;
    });
  }, [snapshot.jobs, localNotices.events]);
  useLayoutEffect(() => {
    if (confirmation) panel.current?.querySelector<HTMLButtonElement>("[data-notice-cancel]")?.focus();
    else if (opened) setSnapshot(previous => ({ ...previous, unreadIds: [] }));
  }, [confirmation, opened]);
  const activeCount = snapshot.jobs.filter(job => RUNNING_STATUSES.has(job.status)).length;
  const visibleJobs = snapshot.jobs.filter(job => !isDismissedJob(job, localNotices.events));
  const clearableJobs = visibleJobs.filter(canDismissJob);
  const unsuccessfulJobs = clearableJobs.filter(isUnsuccessfulJob);
  const selectedJobs = matchingDismissalEvents(visibleJobs, selected, localNotices.events);
  const pages = Math.max(1, Math.ceil(visibleJobs.length / 10));
  const currentPage = Math.min(page, pages);
  const pageJobs = visibleJobs.slice((currentPage - 1) * 10, currentPage * 10);
  useEffect(() => { if (list.current) list.current.scrollTop = 0; }, [currentPage]);
  const resetSelection = () => { setSelected(new Set()); setConfirmation(null); confirmationRef.current = null; };
  const closePanel = () => { openRef.current = false; setOpened(false); resetSelection(); requestAnimationFrame(() => trigger.current?.focus({ preventScroll: true })); };
  const togglePanel = () => {
    if (opened) { closePanel(); return; }
    openRef.current = true; setOpened(true); setSnapshot(previous => ({ ...previous, unreadIds: [] }));
    void poller.current?.refresh();
    requestAnimationFrame(() => panel.current?.querySelector<HTMLButtonElement>("header button")?.focus({ preventScroll: true }));
  };
  const openProject = (job: ImageJobOverviewEntry) => {
    openRef.current = false; setOpened(false); resetSelection();
    trigger.current?.focus({ preventScroll: true });
    onOpen({ projectId: job.projectId, view: job.purpose === "cover" ? "cover" : "workspace", purpose: job.purpose, targetId: job.targetId });
  };
  const restoreConfirmationFocus = () => requestAnimationFrame(() => {
    if (confirmationOrigin.current?.isConnected) confirmationOrigin.current.focus();
    else panel.current?.querySelector<HTMLButtonElement>("header button")?.focus();
  });
  const cancelClear = () => { setConfirmation(null); confirmationRef.current = null; restoreConfirmationFocus(); };
  const askClear = (kind: ClearConfirmation["kind"], jobs: ImageJobOverviewEntry[]) => {
    const targets = jobs.filter(job => canDismissJob(job) && !isDismissedJob(job, dismissedRef.current));
    if (!targets.length) return;
    const next = { kind, jobs: targets, signatures: new Set(targets.map(jobEventSignature)) };
    confirmationOrigin.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    confirmationRef.current = next; setConfirmation(next); setNoticeMessage("");
    setLocalNotices(previous => ({ ...previous, error: "" }));
  };
  const confirmClear = () => {
    const frozen = confirmationRef.current;
    if (!frozen) return;
    const matching = matchingDismissalEvents(jobsRef.current, frozen.signatures, dismissedRef.current);
    if (!matching.length) { setNoticeMessage("任务状态已更新，新的通知已保留。"); cancelClear(); return; }
    try {
      const events = saveJobDismissals(window.localStorage, dismissedRef.current, matching.map(jobEventSignature));
      dismissedRef.current = events;
      setLocalNotices({ events, error: "" });
      setSnapshot(previous => ({ ...previous, unreadIds: previous.unreadIds.filter(id => previous.jobs.some(job => job.id === id && !isDismissedJob(job, events))) }));
      setSelected(previous => new Set([...previous].filter(signature => !frozen.signatures.has(signature))));
      setNoticeMessage(`已清理 ${matching.length} 条本机通知，图片资产和项目生成历史已保留。`);
      cancelClear();
      requestAnimationFrame(() => { if (list.current) list.current.scrollTop = 0; });
    } catch {
      setLocalNotices(previous => ({ ...previous, error: "无法保存本机通知清理记录，通知仍然保留。请检查存储空间或权限后重试。" }));
    }
  };
  const confirmationTitle = confirmation ? confirmation.kind === "single" ? "删除这条图片任务通知？" : confirmation.kind === "unsuccessful" ? `清空 ${confirmation.jobs.length} 条失败事件通知？` : `${confirmation.kind === "all" ? "清空" : "删除所选"} ${confirmation.jobs.length} 条图片任务通知？` : "图片任务";
  const triggerLabel = `图片任务${activeCount ? `，${activeCount} 项进行中` : ""}${snapshot.unreadIds.length ? `，${snapshot.unreadIds.length} 项新结果` : ""}`;
  return <div className="renovel-image-tasks">
    {opened ? <div className="ri-background-mask" style={viewport ? { left: viewport.left, top: viewport.top, width: viewport.width, height: viewport.height } : undefined} onMouseDown={event => { if (event.target === event.currentTarget) { if (confirmation) cancelClear(); else closePanel(); } }}><section ref={panel} id="renovel-image-task-panel" className="ri-background-panel" role={confirmation ? "alertdialog" : "dialog"} aria-modal="true" aria-label={confirmation ? "清理图片任务通知确认" : "后台图片任务"} onKeyDown={event => {
      if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); if (confirmation) cancelClear(); else closePanel(); }
      trapPanelFocus(event);
    }}>
      <header><div><h2>{confirmationTitle}</h2>{!confirmation ? <p>{activeCount ? `${activeCount} 项正在后台生成` : "查看各项目的生成结果"}</p> : null}</div><button type="button" onClick={confirmation ? cancelClear : closePanel} aria-label={confirmation ? "取消通知清理" : "关闭图片任务面板"}>关闭</button></header>
      {confirmation ? <>
        <div className="ri-background-confirm">
          <p>仅清理此设备的图片任务通知。图片资产、项目生成历史和任务追溯会保留，此操作不会取消上游生成。</p>
          {confirmation.kind === "unsuccessful" ? <p>失败事件包括生成失败、已取消、结果未知和已放弃追踪。已成功生图的通知会保留。</p> : null}
          <p>只清理本次确认的通知，进行中的任务和之后到达的新结果会保留。</p>
          {confirmation.jobs.some(job => job.status === "unknown") ? <p className="ri-background-unknown">结果未知的请求可能仍在上游运行，清理通知不会停止它；后续状态变化会重新显示。</p> : null}
          <ul>{confirmation.jobs.map(job => <li key={jobEventSignature(job)}>{job.projectName || "未命名项目"} · {PURPOSE_LABELS[job.purpose]} · {STATUS_LABELS[job.status]}</li>)}</ul>
          {localNotices.error ? <p className="ri-background-error" role="alert">{localNotices.error}</p> : null}
        </div>
        <footer className="ri-background-confirm-actions"><button type="button" data-notice-cancel onClick={cancelClear}>取消</button><button type="button" className="ri-background-delete" onClick={confirmClear}>确认清理通知</button></footer>
      </> : <>
      <p className="ri-background-hint">可关闭插图工作台、阅读正文或切换项目，图片会继续生成并保存。</p>
      <div ref={list} className="ri-background-list">
        {snapshot.initialized && visibleJobs.length ? <div className="ri-background-cleanup" aria-label="图片任务通知清理">
          <p>仅清理本机通知，图片资产和项目历史保留。进行中的任务不可清理。</p>
          <div className="ri-background-cleanup-actions">
            <button type="button" disabled={!pageJobs.some(canDismissJob)} onClick={() => setSelected(previous => new Set([...previous, ...pageJobs.filter(canDismissJob).map(jobEventSignature)]))}>选择当前页</button>
            <button type="button" disabled={!selectedJobs.length} onClick={() => setSelected(new Set())}>取消选择</button>
            <button type="button" className="ri-background-delete" disabled={!selectedJobs.length} onClick={() => askClear("selected", selectedJobs)}>删除已选（{selectedJobs.length}）</button>
            <button type="button" className="ri-background-delete" disabled={!unsuccessfulJobs.length} onClick={() => askClear("unsuccessful", unsuccessfulJobs)}>清空失败事件</button>
            <button type="button" className="ri-background-delete" disabled={!clearableJobs.length} onClick={() => askClear("all", clearableJobs)}>清空全部通知</button>
          </div>
        </div> : null}
        {localNotices.error ? <p className="ri-background-error" role="alert">{localNotices.error}</p> : null}
        {noticeMessage ? <p className="ri-background-feedback" role="status">{noticeMessage}</p> : null}
        {error ? <div className="ri-background-error" role="status"><p>{error}</p><button type="button" onClick={() => void poller.current?.refresh()}>重新读取</button></div> : null}
        {!snapshot.initialized && !error ? <p className="ri-background-empty" role="status">正在读取图片任务…</p> : null}
        {snapshot.initialized && !visibleJobs.length ? <p className="ri-background-empty">{snapshot.jobs.length ? "当前没有待查看的图片任务通知。已保存的图片和历史仍可在所属项目中查看。" : "还没有图片任务。生成封面、角色立绘或场景插图后，可在这里查看进度。"}</p> : null}
        {pageJobs.map(job => <article key={job.id} data-job-id={job.id}>
          <div className="ri-background-job-row"><label className="ri-background-checkbox" title={canDismissJob(job) ? "选择此通知" : "进行中的任务不可清理"}><input type="checkbox" disabled={!canDismissJob(job)} checked={selected.has(jobEventSignature(job))} aria-label={`选择${job.projectName || "未命名项目"}的${PURPOSE_LABELS[job.purpose]}通知`} onChange={event => setSelected(previous => {
            const next = new Set(previous), signature = jobEventSignature(job);
            if (event.target.checked) next.add(signature); else next.delete(signature);
            return next;
          })} /></label><div className="ri-background-job-title"><strong>{job.projectName || "未命名项目"}</strong><span data-status={job.status}>{STATUS_LABELS[job.status] ?? job.status}</span></div></div>
          <p>{PURPOSE_LABELS[job.purpose]} · {new Date(job.createdAt * 1000).toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" })}</p>
          {job.error ? <p className="ri-background-error">{job.error}</p> : null}
          {job.status === "unknown" ? <p>请求结果尚未确认，请进入项目核查。</p> : null}
          <div className="ri-background-job-actions"><button type="button" onClick={() => openProject(job)}>{job.status === "succeeded" ? "查看所属项目图片" : "打开所属项目插图"}</button><button type="button" className="ri-background-delete" disabled={!canDismissJob(job)} onClick={() => askClear("single", [job])}>删除通知</button></div>
        </article>)}
      </div>
      {pages > 1 ? <nav className="ri-background-pages" aria-label="图片任务分页"><button type="button" disabled={currentPage <= 1} onClick={() => setPage(currentPage - 1)}>上一页</button><span>{currentPage} / {pages}</span><button type="button" disabled={currentPage >= pages} onClick={() => setPage(currentPage + 1)}>下一页</button></nav> : null}
      </>}
    </section></div> : null}
    {navigation ? createPortal(<button ref={trigger} type="button" className="ri-background-trigger" aria-label={triggerLabel} title={triggerLabel} aria-expanded={opened} aria-controls="renovel-image-task-panel" onClick={togglePanel}>
      <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7"><rect x="3" y="3" width="18" height="18" rx="3" /><circle cx="8.5" cy="8.5" r="1.5" /><path d="m3 17 5-5 4 4 3-3 6 6" /></svg><span className="ri-background-trigger-label">图片任务</span>{activeCount || snapshot.unreadIds.length ? <span aria-hidden="true" className={snapshot.unreadIds.length ? "ri-background-new" : "ri-background-count"}>{Math.min(99, snapshot.unreadIds.length || activeCount)}{(snapshot.unreadIds.length || activeCount) > 99 ? "+" : ""}</span> : null}
    </button>, navigation) : null}
    <span className="ri-background-sr" role="status" aria-live="polite">{snapshot.unreadIds.length ? `图片任务有 ${snapshot.unreadIds.length} 项新结果` : ""}</span>
  </div>;
}
