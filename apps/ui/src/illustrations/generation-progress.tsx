import type { ImageJob } from "./types";
import { RUNNING_STATUSES } from "./state";
import { ImageErrorDetails, imageJobDiagnostic } from "./image-recovery";

const labels: Record<string, string> = {
  queued: "任务已提交，等待开始", sent: "正在生成，等待图像模型返回", running: "正在生成图片",
  succeeded: "生成完成，图片已保存到下方资产库", failed: "生成失败，请查看错误后重试",
  unknown: "请求已发送，结果尚未确认。请在生成记录中核查后再决定是否重试。",
  cancelled: "任务已取消", abandoned: "已放弃追踪这次请求",
};

export function GenerationProgress({ jobs, submitting, title }: { jobs: ImageJob[]; submitting: boolean; title: string }) {
  const active = jobs.filter(job => RUNNING_STATUSES.has(job.status));
  const latest = [...jobs].sort((left, right) => right.createdAt - left.createdAt)[0];
  if (!submitting && !latest) return null;
  const shown = active.length ? active : latest ? [latest] : [];
  return <section className="ri-generation-progress" aria-label="当前对象生成任务" role="status" aria-live="polite">
    <strong>{title} · {submitting ? "正在提交任务…" : active.length ? `${active.length} 项正在后台生成` : "最近一次生成"}</strong>
    {submitting ? <p>正在保存任务，请勿重复点击。提交完成后可离开此面板。</p> : shown.map(job => <div key={job.id} data-job-status={job.status}>
      <p>{labels[job.status] ?? job.status}</p>
      <small>{new Date(job.createdAt * 1000).toLocaleString("zh-CN")} · 任务 {job.id.slice(0, 8)}</small>
      {job.error ? <p className="ri-progress-error">{job.error}</p> : null}
      <ImageErrorDetails value={imageJobDiagnostic(job)} />
    </div>)}
    {active.length ? <p>关闭面板、阅读正文或切换项目后，生成会继续。可在“媒体任务”的“图片任务”页查看各项目进度。</p> : null}
  </section>;
}
