import { useEffect, useRef, useState } from "react";
import type { IllustrationClient } from "./client";
import { Empty, Notice, Pager } from "./components";
import { PURPOSE_LABELS, RUNNING_STATUSES } from "./state";
import type { ImageJob } from "./types";
import { RecoverImageJob } from "./image-recovery";

const JOB_LABELS: Record<string, string> = {
  queued: "等待生成", running: "正在生成", sending: "正在发送", sent: "等待模型", generating: "正在生成",
  succeeded: "已完成", completed: "已完成", failed: "生成失败", canceled: "已取消", cancelled: "已取消",
  unknown: "结果未知", abandoned: "已放弃追踪",
};
export function JobHistory({ jobs, projectId, client, onRefresh, onReuse }: {
  jobs: ImageJob[]; projectId: string; client: IllustrationClient; onRefresh: () => Promise<void>; onReuse: (job: ImageJob) => void;
}) {
  const [page, setPage] = useState(1);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [abandoning, setAbandoning] = useState<ImageJob | null>(null);
  const [checked, setChecked] = useState(false);
  const pending = useRef(false);
  useEffect(() => { setAbandoning(value => value && !jobs.some(job => job.id === value.id) ? null : value); }, [jobs]);
  const pages = Math.max(1, Math.ceil(jobs.length / 10));
  const current = Math.min(page, pages);
  const perform = async (job: ImageJob, abandon = false) => {
    if (pending.current) return;
    pending.current = true;
    setBusy(job.id); setError("");
    try {
      if (abandon) await client.abandon(projectId, job.id);
      else await client.cancel(projectId, job.id);
      await onRefresh(); setAbandoning(null);
    } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { pending.current = false; setBusy(""); }
  };
  return <section className="ri-job-list" aria-label="生成记录"><h2>生成记录</h2>
    {!abandoning ? <Notice error>{error}</Notice> : null}
    {!jobs.length ? <Empty title="还没有生成记录">真实生成任务及结果会记录在这里。</Empty> : jobs.slice((current - 1) * 10, current * 10).map(job => <article key={job.id} data-job-id={job.id}>
      <div><strong>{PURPOSE_LABELS[job.request.purpose]} · {job.request.mode === "image_to_image" ? "图生图" : "文生图"}</strong><span className={`ri-badge${job.status === "failed" || job.status === "unknown" ? " ri-warning" : ""}`}>{JOB_LABELS[job.status] ?? job.status}</span></div>
      <p>{job.error || (job.status === "unknown" ? "请求可能已发送，结果尚未确认。请先核对中转端记录与资产库。" : job.request.effectivePrompt.slice(0, 120))}</p>
      <RecoverImageJob job={job} projectId={projectId} client={client} onRefresh={onRefresh} />
      <div className="ri-actions">{RUNNING_STATUSES.has(job.status) ? <button type="button" disabled={Boolean(busy)} onClick={() => void perform(job)}>停止等待</button> : <button type="button" disabled={Boolean(busy)} onClick={() => onReuse(job)}>载入此草稿</button>}
        {job.status === "unknown" ? <button type="button" className="ri-danger-text" disabled={Boolean(busy)} onClick={() => { setAbandoning(job); setChecked(false); setError(""); }}>核查后放弃</button> : null}
      </div>
    </article>)}
    {pages > 1 ? <Pager page={current} totalPages={pages} total={jobs.length} onChange={setPage} /> : null}
    {abandoning ? <div className="ri-modal-mask"><section className="ri-modal" role="dialog" aria-modal="true" aria-labelledby="ri-abandon-title"><header><h2 id="ri-abandon-title">放弃结果未知任务的追踪</h2><button type="button" disabled={Boolean(busy)} onClick={() => setAbandoning(null)}>关闭</button></header>
      <div className="ri-modal-content"><p>将移除此任务的通知、项目生成记录及不再被其他任务使用的提示词草稿，同时放弃本地追踪，不代表上游停止。成功图片和正文插图会保留。</p><p className="ri-hint">请先核查中转端记录及当前项目资产库，避免重复生成同一图片。</p>
        <label className="ri-check"><input type="checkbox" checked={checked} disabled={Boolean(busy)} onChange={event => setChecked(event.target.checked)} />我已核查结果，确认放弃此任务的本地追踪</label><Notice error>{error}</Notice>
      </div><footer><button type="button" disabled={Boolean(busy)} onClick={() => setAbandoning(null)}>保留记录</button><button type="button" className="ri-danger" disabled={!checked || Boolean(busy)} onClick={() => void perform(abandoning, true)}>{busy ? "正在处理…" : "确认放弃追踪"}</button></footer>
    </section></div> : null}
  </section>;
}
