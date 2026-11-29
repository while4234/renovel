import { useEffect, useState } from "react";
import type { IllustrationClient } from "./client";
import { VIDEO_JOB_LABELS } from "./video-panel";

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
};

type VideoJobPage = { jobs: VideoJobOverview[]; page: number; totalPages: number };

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
        const mode = job.mode === "t2v" ? "文生视频" : job.mode === "i2v" ? "图生视频" : "场景视频";
        const duration = job.durationSeconds ? `${job.durationSeconds} 秒` : null;
        const updated = new Date(job.updatedAt * 1000).toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
        return <article key={job.id} data-video-job-id={job.id}>
          <div className="ri-background-job-title"><strong>{job.projectName || "未命名项目"}</strong><span data-status={job.status}>{VIDEO_JOB_LABELS[job.status] ?? job.status}</span></div>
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
