import { useEffect, useRef, useState } from "react";
import { createRequestId } from "../request-id";
import { Empty, Notice, Pager } from "./components";
import type { IllustrationClient } from "./client";
import type { ImageAsset } from "./types";
import { VIDEO_JOBS_CHANGED, videoApi as api, type ComposerReuse } from "./video-composer";
import { VideoPlayer } from "./video-player";

type VideoJob = {
  id: string; sceneId: string | null; status: string; revision: number; blobHash?: string; frameBlobHash?: string;
  error?: string; input: {
    operation?: "frame_only" | "video_only" | "chain";
    request: { input: NonNullable<ComposerReuse["input"]>; prompt?: string; firstFramePrompt?: string; videoPrompt?: string };
    chapterTitle?: string; categoryName?: string;
  };
};
export const VIDEO_JOB_LABELS: Record<string, string> = {
  queued: "等待执行", generating_frame: "生成首帧中", frame_unknown: "首帧结果待核对",
  uploading: "上传首帧", waiting_slot: "等待包月名额", submitting: "提交中",
  polling: "LinSeek 排队或生成中", downloading: "保存成片", succeeded: "已完成",
  failed: "生成失败", cancelled: "已取消", unknown: "提交结果待核对", paused: "待恢复",
  download_failed: "成片保存失败",
};
const recoverable = new Set(["unknown", "frame_unknown", "paused", "download_failed"]);
const cancellable = new Set(["queued", "uploading", "waiting_slot"]);
const errorText = (error: unknown) => error instanceof Error ? error.message : String(error);
const assetOriginOf = (job: VideoJob) => job.sceneId === null ? "custom" : "scene";

export function VideoRecords({ client, project, sceneId, refresh = 0, assetOrigin, onOpenComposer }: {
  client: IllustrationClient; project: string; sceneId?: string; refresh?: number; assetOrigin?: "scene" | "custom";
  onOpenComposer?: (sceneId: string | null, reused: ComposerReuse) => void;
}) {
  const [jobs, setJobs] = useState<VideoJob[]>([]);
  const command = useRef(false);
  const retryRequests = useRef(new Map<string, string>());
  const [frames, setFrames] = useState<Record<string, string>>({});
  const [selected, setSelected] = useState<{ id: string; url: string } | null>(null);
  const [error, setError] = useState("");
  const [readError, setReadError] = useState("");
  const [pending, setPending] = useState("");
  const [page, setPage] = useState(1);
  useEffect(() => {
    let active = true;
    let timer = 0;
    let pendingRead = false, readAgain = false;
    const params = new URLSearchParams();
    if (!assetOrigin) params.set("history", "true");
    if (sceneId) params.set("sceneId", sceneId);
    const query = params.size ? "?" + params.toString() : "";
    const read = async () => {
      if (pendingRead) { readAgain = true; return; }
      window.clearTimeout(timer);
      pendingRead = true;
      readAgain = false;
      try {
        if (!document.hidden) {
          const result = await client.request<VideoJob[]>("GET", api(project, "/jobs" + query));
          if (active && !readAgain) {
            setJobs(previous => {
              const current = new Map(previous.map(job => [job.id,job]));
              return result.map(job => (current.get(job.id)?.revision ?? 0) > job.revision ? current.get(job.id)! : job);
            });
            setReadError("");
          }
        }
      } catch (reason) { if (active && !readAgain) setReadError(errorText(reason)); }
      finally { pendingRead = false; }
      if (active) timer = window.setTimeout(() => void read(), readAgain ? 0 : 5000);
    };
    const update = () => void read();
    window.addEventListener(VIDEO_JOBS_CHANGED, update);
    void read();
    return () => { active = false; window.clearTimeout(timer); window.removeEventListener(VIDEO_JOBS_CHANGED, update); };
  }, [client, project, sceneId, assetOrigin, refresh]);
  const action = async (job: VideoJob, operation: () => Promise<void>) => {
    if (command.current) return;
    command.current = true;
    setPending(job.id); setError("");
    try { await operation(); } catch (reason) { setError(errorText(reason)); } finally { command.current = false; setPending(""); }
  };
  const mutate = (job: VideoJob, operation: string) => action(job, async () => {
    const saved = await client.request<VideoJob>("POST", api(project, "/jobs/" + job.id + "/" + operation));
    setJobs(previous => previous.map(item => item.id === saved.id ? saved : item));
    window.dispatchEvent(new Event(VIDEO_JOBS_CHANGED));
  });
  const retryJob = (job: VideoJob) => action(job, async () => {
    const requestId = retryRequests.current.get(job.id) ?? createRequestId();
    retryRequests.current.set(job.id, requestId);
    const saved = await client.request<VideoJob>("POST", api(project, "/jobs/" + job.id + "/retry"), { requestId });
    retryRequests.current.delete(job.id);
    setJobs(previous => [saved, ...previous.filter(item => item.id !== saved.id)]);
    window.dispatchEvent(new Event(VIDEO_JOBS_CHANGED));
  });
  const openDraft = (job: VideoJob) => action(job, async () => {
    const request = job.input.request;
    const reused: ComposerReuse = { firstFramePrompt: request.firstFramePrompt ?? "", videoPrompt: request.videoPrompt ?? request.prompt ?? "" };
    if (request.input.source) {
      const assets = job.frameBlobHash ? await client.request<ImageAsset[]>("GET", api(project, "/first-frames")) : [];
      const frame = assets.find(asset => asset.targetId === job.id) ?? assets.find(asset => asset.blobHash === job.frameBlobHash);
      reused.input = { ...request.input, firstFrameAssetId: frame?.id ?? null };
    }
    onOpenComposer?.(job.sceneId, reused);
  });
  const visible = assetOrigin ? jobs.filter(job => job.blobHash && assetOriginOf(job) === assetOrigin) : jobs;
  const assetLabel = assetOrigin === "custom" ? "定制视频" : "场景视频";
  const pages = Math.max(1, Math.ceil(visible.length/5));
  const currentPage = Math.min(page,pages);
  return <section className="ri-video-records">
    {assetOrigin ? <h3>{assetLabel}资产库</h3> : sceneId && <h3>场景视频记录</h3>}
    <Notice error>{error || readError}</Notice>
    {!visible.length && <Empty title={assetOrigin ? `暂无已保存的${assetLabel}` : "暂无视频任务"} />}
    {visible.slice((currentPage-1)*5,currentPage*5).map(job => <article className="ri-video-job" key={job.id}>
      <strong>{job.input.chapterTitle ?? (assetOriginOf(job) === "custom" ? "定制视频" : "场景视频")}{job.input.categoryName ? " · " + job.input.categoryName : ""}</strong>
      <p className="ri-hint">{job.status === "succeeded" && job.input.operation === "frame_only" ? "首帧已保存" : VIDEO_JOB_LABELS[job.status] ?? job.status} · {job.input.request.input.durationSeconds} 秒 · {job.input.request.input.aspectRatio} · 480p</p>
      {job.error && <Notice error>{job.error}</Notice>}
      {frames[job.id] && <img className="ri-video-frame-preview" src={frames[job.id]} alt="任务首帧" />}
      <div className="ri-actions">
        {job.frameBlobHash && <button type="button" disabled={Boolean(pending)} onClick={() => void action(job, async () => {
          if (frames[job.id]) setFrames(previous => ({ ...previous, [job.id]: "" }));
          else {
            const url = await client.command<string>("video_media_url", { path: api(project, "/jobs/" + job.id + "/first-frame") });
            setFrames(previous => ({ ...previous, [job.id]: url }));
          }
        })}>{frames[job.id] ? "收起首帧" : "查看首帧"}</button>}
        {job.blobHash && <><button type="button" disabled={Boolean(pending)} onClick={() => void action(job, async () => {
          const url = await client.command<string>("video_media_url", { path: api(project, "/jobs/" + job.id + "/content") });
          setSelected({ id: job.id, url });
        })}>播放视频</button>
        <button type="button" disabled={Boolean(pending)} onClick={() => void action(job, async () => {
          await client.command("save_video_asset", { projectId: project, jobId: job.id });
        })}>下载 MP4</button></>}
        {recoverable.has(job.status) && <button type="button" disabled={Boolean(pending)} onClick={() => void mutate(job, "recover")}>{job.status === "download_failed" ? "重新保存成片" : "恢复任务"}</button>}
        {cancellable.has(job.status) && <button type="button" disabled={Boolean(pending)} onClick={() => void mutate(job, "cancel")}>取消等待</button>}
        {job.status === "failed" && job.input.operation && <button type="button" disabled={Boolean(pending)} onClick={() => void retryJob(job)}>{job.frameBlobHash ? "用原首帧重试视频" : "重新生成首帧"}</button>}
        {onOpenComposer && <button type="button" disabled={Boolean(pending)} onClick={() => void openDraft(job)}>{job.frameBlobHash && job.input.operation ? "复用首帧与提示词" : "复用提示词"}</button>}
      </div>
      {selected?.id === job.id && <VideoPlayer src={selected.url} onClose={() => setSelected(null)} onError={() => setError("无法播放视频，可以尝试下载成片。")} />}
    </article>)}
    {pages > 1 && <Pager page={currentPage} totalPages={pages} total={visible.length} onChange={setPage} />}
  </section>;
}
