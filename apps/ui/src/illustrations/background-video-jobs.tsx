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
};

type VideoJobPage = { jobs: VideoJobOverview[]; page: number; totalPages: number };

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

  useEffect(() => {
    let active = true;
    let timer = 0;
    const read = async () => {
      if (!document.hidden) {
        try {
          const response = await client.request<VideoJobPage>("GET", `/api/video-jobs?page=${page}`);
          if (active) { setResult(response); setError(""); }
        } catch (reason) {
          if (active) setError(reason instanceof Error ? reason.message : "视频任务读取失败");
        }
      }
      if (active) timer = window.setTimeout(() => void read(), 5000);
    };
    void read();
    return () => { active = false; window.clearTimeout(timer); };
  }, [client, page, refresh]);

  const changePage = (next: number) => {
    setResult(null);
    setError("");
    setPage(next);
  };

  return <>
    <div className="ri-background-list" key={page}>
      {error ? <div className="ri-background-error" role="status"><p>{error}</p><button type="button" onClick={() => setRefresh(value => value + 1)}>重新读取</button></div> : null}
      {!result && !error ? <p className="ri-background-empty" role="status">正在读取视频任务…</p> : null}
      {result && !result.jobs.length ? <p className="ri-background-empty">当前没有视频任务记录。</p> : null}
      {result?.jobs.map(job => {
        const mode = job.operation === "frame_only" ? "首帧图片" : job.origin === "custom" ? "视频定制" :
          job.mode === "t2v" ? "文生视频" : job.mode === "i2v" ? "图生视频" : "场景视频";
        const duration = job.durationSeconds ? `${job.durationSeconds} 秒` : null;
        const updated = new Date(job.updatedAt * 1000).toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
        return <article key={job.id} data-video-job-id={job.id}>
          <div className="ri-background-job-title"><strong>{job.projectName || "未命名项目"}</strong><span data-status={job.status}>{job.status === "succeeded" && job.operation === "frame_only" ? "首帧已保存" : VIDEO_JOB_LABELS[job.status] ?? job.status}</span></div>
          <p>{[job.chapterTitle, job.categoryName, mode, duration, updated].filter(Boolean).join(" · ")}</p>
          {job.error ? <p className="ri-background-error">{job.error}</p> : null}
          <div className="ri-background-job-actions"><button type="button" onClick={() => onOpenProject(job.projectId)}>查看所属项目视频</button></div>
        </article>;
      })}
    </div>
    {result && result.totalPages > 1 ? <nav className="ri-background-pages" aria-label="视频任务分页">
      <button type="button" disabled={result.page <= 1} onClick={() => changePage(result.page - 1)}>上一页</button>
      <span>{result.page} / {result.totalPages}</span>
      <button type="button" disabled={result.page >= result.totalPages} onClick={() => changePage(result.page + 1)}>下一页</button>
    </nav> : null}
  </>;
}
