import { useEffect, useRef, useState } from "react";
import type { IllustrationClient } from "./client";
import { VIDEO_JOB_LABELS } from "./video-panel";
import { VIDEO_JOBS_CHANGED } from "./video-composer";

type VideoJobOverview = {
  id: string;
  projectId: string;
  projectName: string;
  status: string;
  error: string | null;
  updatedAt: number;
  chapterTitle: string | null;
  categoryName: string | null;
  mode: string | null;
  durationSeconds: number | null;
  origin?: "scene" | "custom";
  operation?: string;
  revision: number;
  clearable: boolean;
};

type VideoJobPage = { jobs: VideoJobOverview[]; page: number; totalPages: number; clearableCount: number; failedCount: number };
type Selection = { id: string; revision: number };
type Cleanup = { scope: "selected"; jobs: Selection[] } | { scope: "all" | "failed" };
type CleanupResult = { cleared: number; skipped: number };
const noticeSelection = (job: VideoJobOverview): Selection => ({ id: job.id, revision: job.revision });

const seenKey = "renovel.video-notifications.v1";
type NotificationSummary = { activeCount: number; results: Array<{ id: string; revision: number }> };

function readSeen(): Set<string> | null {
  try {
    const raw = localStorage.getItem(seenKey);
    if (!raw) return null;
    const values: unknown = JSON.parse(raw);
    return Array.isArray(values) ? new Set(values.filter(item => typeof item === "string")) : null;
  } catch { return null; }
}
function saveSeen(seen: Set<string>) {
  try { localStorage.setItem(seenKey, JSON.stringify([...seen].slice(-400))); } catch { /* Session state remains usable. */ }
}

export function useVideoTaskCounts(client: IllustrationClient, reading: boolean) {
  const [state, setState] = useState<NotificationSummary>({ activeCount: 0, results: [] });
  const seen = useRef<Set<string> | null>(readSeen());
  const [seenRevision, setSeenRevision] = useState(0);
  useEffect(() => {
    let active = true, readingNow = false, timer = 0;
    const poll = async () => {
      if (!active || readingNow) return;
      window.clearTimeout(timer);
      readingNow = true;
      try {
        if (!document.hidden) {
          const next = await client.request<NotificationSummary>("GET", "/api/video-jobs/notifications");
          if (active && Number.isInteger(next.activeCount) && Array.isArray(next.results)) {
            if (!seen.current) {
              seen.current = new Set(next.results.map(job => job.id + "/" + job.revision));
              saveSeen(seen.current);
            }
            setState(next);
          }
        }
      } catch { /* A failed read keeps the latest successfully observed counts. */ }
      finally {
        readingNow = false;
        if (active) timer = window.setTimeout(() => void poll(), 5000);
      }
    };
    const refresh = () => void poll();
    const onStorage = (event: StorageEvent) => {
      if (event.key === seenKey) { seen.current = readSeen(); setSeenRevision(value => value + 1); }
    };
    window.addEventListener(VIDEO_JOBS_CHANGED, refresh);
    window.addEventListener("focus", refresh);
    window.addEventListener("storage", onStorage);
    document.addEventListener("visibilitychange", refresh);
    refresh();
    return () => {
      active = false;
      window.clearTimeout(timer);
      window.removeEventListener(VIDEO_JOBS_CHANGED, refresh);
      window.removeEventListener("focus", refresh);
      window.removeEventListener("storage", onStorage);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [client]);
  useEffect(() => {
    if (!reading || !seen.current) return;
    const unread = state.results.map(job => job.id + "/" + job.revision).filter(signature => !seen.current?.has(signature));
    if (unread.length) {
      seen.current = new Set([...seen.current, ...unread].slice(-400));
      saveSeen(seen.current);
      setSeenRevision(value => value + 1);
    }
  }, [reading, state, seenRevision]);
  return {
    active: state.activeCount,
    unread: reading ? 0 : state.results.filter(job => !seen.current?.has(job.id + "/" + job.revision)).length,
  };
}

export function BackgroundVideoJobs({ client, onOpenProject }: {
  client: IllustrationClient;
  onOpenProject: (projectId: string) => void;
}) {
  const [page, setPage] = useState(1);
  const [result, setResult] = useState<VideoJobPage | null>(null);
  const [error, setError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [selection, setSelection] = useState<Map<string, Selection>>(() => new Map());
  const [confirmation, setConfirmation] = useState<Cleanup | null>(null);
  const [feedback, setFeedback] = useState("");
  const [clearError, setClearError] = useState("");
  const [clearing, setClearing] = useState(false);
  const mutation = useRef({ active: false, revision: 0 });
  const cancelButton = useRef<HTMLButtonElement>(null);
  const initiatingButton = useRef<HTMLElement | null>(null);

  useEffect(() => {
    let active = true;
    let timer = 0;
    const read = async () => {
      const revision = mutation.current.revision;
      if (!document.hidden && !mutation.current.active) {
        try {
          const response = await client.request<VideoJobPage>("GET", `/api/video-jobs?page=${page}`);
          if (active && revision === mutation.current.revision) {
            setResult(response);
            setError("");
            setSelection(previous => {
              const next = new Map(previous);
              for (const job of response.jobs) {
                if (!job.clearable || next.get(job.id)?.revision !== job.revision) next.delete(job.id);
              }
              return next;
            });
          }
        } catch (reason) {
          if (active && revision === mutation.current.revision) setError(reason instanceof Error ? reason.message : "视频任务读取失败");
        }
      }
      if (active) timer = window.setTimeout(() => void read(), 5000);
    };
    void read();
    return () => { active = false; window.clearTimeout(timer); };
  }, [client, page, refresh]);

  useEffect(() => { if (confirmation) cancelButton.current?.focus(); }, [confirmation]);

  const changePage = (next: number) => {
    setResult(null);
    setError("");
    setPage(next);
  };
  const ask = (cleanup: Cleanup) => {
    initiatingButton.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setConfirmation(cleanup);
    setClearError("");
    setFeedback("");
  };
  const cancel = () => {
    setConfirmation(null);
    requestAnimationFrame(() => initiatingButton.current?.focus());
  };
  const clear = async () => {
    if (!confirmation || mutation.current.active) return;
    mutation.current.active = true;
    mutation.current.revision += 1;
    setClearing(true);
    setClearError("");
    try {
      const response = await client.request<CleanupResult>("POST", "/api/video-jobs/cleanup", confirmation);
      if (!Number.isInteger(response?.cleared) || !Number.isInteger(response?.skipped)) throw new Error("未收到视频通知清理结果，请重新读取。");
      setSelection(new Map());
      setConfirmation(null);
      setFeedback("已清理 " + response.cleared + " 条视频通知。" + (response.skipped ? " " + response.skipped + " 条记录状态已变化。" : ""));
      changePage(1);
      setRefresh(value => value + 1);
      window.dispatchEvent(new Event(VIDEO_JOBS_CHANGED));
    } catch (reason) {
      setClearError(reason instanceof Error ? reason.message : "清理视频通知失败");
    } finally {
      mutation.current.active = false;
      setClearing(false);
    }
  };

  return <>
    <div className="ri-background-list" key={page}>
      {confirmation ? <section className="ri-background-cleanup" aria-labelledby="ri-video-cleanup-confirm">
        <h3 id="ri-video-cleanup-confirm">{confirmation.scope === "selected" ? "清理已选视频通知" : confirmation.scope === "failed" ? "清空视频失败事件" : "清空全部视频通知"}</h3>
        <p>待核对或保存失败的任务仍可在项目生成记录中处理。已保存的首帧和成片可在项目资产库查看。</p>
        {clearError && <p className="ri-background-error" role="alert">{clearError}</p>}
        <div className="ri-background-cleanup-actions">
          <button ref={cancelButton} type="button" disabled={clearing} onClick={cancel}>取消</button>
          <button type="button" className="ri-background-delete" disabled={clearing} onClick={() => void clear()}>{clearing ? "正在清理…" : "确认清理通知"}</button>
        </div>
      </section> : result?.jobs.length ? <div className="ri-background-cleanup" aria-label="视频任务通知清理">
        <p>可清理已结束的通知。成片和首帧可在项目资产库查看。</p>
        <div className="ri-background-cleanup-actions">
          <button type="button" disabled={!result.jobs.some(job => job.clearable && !selection.has(job.id))}
            onClick={() => setSelection(previous => new Map([...previous, ...result.jobs.filter(job => job.clearable).map(job => [job.id, noticeSelection(job)] as const)]))}>选择当前页</button>
          <button type="button" disabled={!selection.size} onClick={() => setSelection(new Map())}>取消选择</button>
          <button type="button" className="ri-background-delete" disabled={!selection.size}
            onClick={() => ask({ scope: "selected", jobs: [...selection.values()] })}>删除已选（{selection.size}）</button>
          <button type="button" className="ri-background-delete" disabled={!result.failedCount} onClick={() => ask({ scope: "failed" })}>清空失败事件</button>
          <button type="button" className="ri-background-delete" disabled={!result.clearableCount} onClick={() => ask({ scope: "all" })}>清空全部通知</button>
        </div>
      </div> : null}
      {feedback && <p className="ri-background-feedback" role="status">{feedback}</p>}
      {error ? <div className="ri-background-error" role="status"><p>{error}</p><button type="button" onClick={() => setRefresh(value => value + 1)}>重新读取</button></div> : null}
      {!result && !error ? <p className="ri-background-empty" role="status">正在读取视频任务…</p> : null}
      {result && !result.jobs.length ? <p className="ri-background-empty">当前没有视频任务记录。</p> : null}
      {result?.jobs.map(job => {
        const mode = job.operation === "frame_only" ? "首帧图片" : job.origin === "custom" ? "定制视频" :
          job.mode === "t2v" ? "文生视频" : job.mode === "i2v" ? "图生视频" : "场景视频";
        const duration = job.durationSeconds ? `${job.durationSeconds} 秒` : null;
        const updated = new Date(job.updatedAt * 1000).toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
        return <article key={job.id} data-video-job-id={job.id}>
          <div className="ri-background-job-row">
            <label className="ri-background-checkbox"><input type="checkbox" aria-label={"选择" + job.projectName + "的视频通知"}
              disabled={!job.clearable || Boolean(confirmation)} checked={selection.get(job.id)?.revision === job.revision && selection.has(job.id)}
              onChange={event => setSelection(previous => {
                const next = new Map(previous);
                if (event.target.checked) next.set(job.id, noticeSelection(job));
                else next.delete(job.id);
                return next;
              })} /></label>
            <div className="ri-background-job-title"><strong>{job.projectName || "未命名项目"}</strong><span data-status={job.status}>{job.status === "succeeded" && job.operation === "frame_only" ? "首帧已保存" : VIDEO_JOB_LABELS[job.status] ?? job.status}</span></div>
          </div>
          <p>{[job.chapterTitle, job.categoryName, mode, duration, updated].filter(Boolean).join(" · ")}</p>
          {job.error ? <p className="ri-background-error">{job.error}</p> : null}
          <div className="ri-background-job-actions">
            <button type="button" disabled={clearing} onClick={() => onOpenProject(job.projectId)}>查看所属项目视频</button>
            <button type="button" className="ri-background-delete" disabled={!job.clearable || Boolean(confirmation)}
              onClick={() => ask({ scope: "selected", jobs: [noticeSelection(job)] })}>删除通知</button>
          </div>
        </article>;
      })}
    </div>
    {result && result.totalPages > 1 ? <nav className="ri-background-pages" aria-label="视频任务分页">
      <button type="button" disabled={result.page <= 1 || Boolean(confirmation)} onClick={() => changePage(result.page - 1)}>上一页</button>
      <span>{result.page} / {result.totalPages}</span>
      <button type="button" disabled={result.page >= result.totalPages || Boolean(confirmation)} onClick={() => changePage(result.page + 1)}>下一页</button>
    </nav> : null}
  </>;
}
