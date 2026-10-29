import { useState } from "react";
import { asRecord, type IllustrationClient } from "./client";
import type { ImageJob } from "./types";

const fields = ["category", "summary", "code", "errorType", "httpStatus", "clientStage", "upstreamStage", "generationState", "recoveryAction", "requestId", "operationId", "jobId", "attempt", "timeoutSeconds", "occurredAt", "receivedBytes", "elapsedMillis", "modelId", "serviceHost", "preparedBytes", "gatewayReceivedBytes", "gatewayExpectedBytes"] as const;
const stateLabels: Record<string, string> = { not_started: "尚未提交生成（上传地址可能已计费）", submitted: "上游已受理", unknown: "是否受理尚未确认" };

/** Allowlist copied diagnostics; never serialize model config, prompts or URLs. */
export function safeImageDiagnostic(value: unknown): Record<string, string | number | null> {
  const record = asRecord(value);
  return Object.fromEntries(fields.filter(key => typeof record[key] === "string" || typeof record[key] === "number" || record[key] === null).map(key => [key, record[key] as string | number | null]));
}
export function imageJobDiagnostic(job: ImageJob): unknown {
  const parameters = asRecord(job.request.parameters);
  return parameters.imageError ?? asRecord(parameters.recovery).lastError;
}
export function canRecoverImageJob(job: ImageJob): boolean {
  if (!["unknown", "running", "sent"].includes(job.status)) return false;
  const checkpoint = asRecord(asRecord(job.request.parameters).recovery);
  return (checkpoint.protocol === "jobs" && !["unknown", "failed", "expired"].includes(String(checkpoint.state)))
    || typeof checkpoint.legacyResultUrl === "string" || asRecord(imageJobDiagnostic(job)).category === "save";
}
export function ImageErrorDetails({ value }: { value: unknown }) {
  const [copied, setCopied] = useState("");
  const detail = safeImageDiagnostic(value);
  if (!detail.code) return null;
  const copy = async () => {
    try { await navigator.clipboard.writeText(JSON.stringify(detail, null, 2)); setCopied("已复制脱敏诊断"); }
    catch { setCopied("复制未完成，可选择下方编号手动复制"); }
  };
  return <details className="ri-image-diagnostic"><summary>错误详情</summary>
    <dl><dt>原因</dt><dd>{detail.summary || "具体原因未提供"}</dd><dt>错误码</dt><dd>{detail.code}</dd>
      <dt>生成状态</dt><dd>{stateLabels[String(detail.generationState)] ?? stateLabels.unknown}</dd>
      {detail.httpStatus ? <><dt>HTTP 状态</dt><dd>{detail.httpStatus}</dd></> : null}
      <dt>发生阶段</dt><dd>{detail.clientStage ?? "未知"}{detail.upstreamStage ? ` / ${detail.upstreamStage}` : ""}</dd>
      <dt>本次超时</dt><dd>{detail.timeoutSeconds ? `${detail.timeoutSeconds} 秒` : "未发起网络等待"}</dd>
      {detail.elapsedMillis ? <><dt>阶段耗时</dt><dd>{(Number(detail.elapsedMillis) / 1000).toFixed(1)} 秒</dd></> : null}
      {detail.serviceHost ? <><dt>服务主机</dt><dd>{detail.serviceHost}</dd></> : null}
      {detail.modelId ? <><dt>模型</dt><dd>{detail.modelId}</dd></> : null}
      <dt>客户端接收</dt><dd>{detail.receivedBytes ?? 0} 字节响应；不代表已上传字节数或完整图片</dd>
      {typeof detail.gatewayReceivedBytes === "number" ? <><dt>网关已接收</dt><dd>{detail.gatewayReceivedBytes} / {detail.gatewayExpectedBytes ?? "未知"} 字节请求数据</dd></> : null}
      {detail.occurredAt ? <><dt>时间</dt><dd>{new Date(Number(detail.occurredAt) * 1000).toLocaleString("zh-CN")}</dd></> : null}
      {[["operationId", "操作编号"], ["jobId", "网关任务"], ["requestId", "请求编号"]].map(([key, label]) => detail[key] ? <div key={key} className="ri-diagnostic-row"><dt>{label}</dt><dd>{detail[key]}</dd></div> : null)}
    </dl><p className="ri-hint">提交与恢复请求次数不代表实际计费次数。</p><button type="button" onClick={() => void copy()}>复制脱敏诊断</button>{copied ? <p role="status">{copied}</p> : null}
  </details>;
}
export function RecoverImageJob({ job, projectId, client, onRefresh }: { job?: ImageJob; projectId: string; client: IllustrationClient; onRefresh?: () => Promise<void> }) {
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  if (!job) return null;
  const recover = async () => {
    setBusy(true); setNotice("");
    try { await client.recover(projectId, job.id); await onRefresh?.(); setNotice("正在恢复原任务，图片保存后会更新记录"); }
    catch (error) { setNotice(error instanceof Error ? error.message : "恢复请求失败，请稍后再试"); }
    finally { setBusy(false); }
  };
  const parameters = asRecord(job.request.parameters);
  const queryFailures = asRecord(parameters.recovery).failures;
  const history = [...(Array.isArray(queryFailures) ? queryFailures : []), ...(Array.isArray(parameters.imageErrors) ? parameters.imageErrors : [])];
  return <div className="ri-image-recovery"><ImageErrorDetails value={imageJobDiagnostic(job)} />
    {history.length > 0 ? <details><summary>恢复过程记录（{history.length}）</summary>{history.map((value, index) => <ImageErrorDetails key={index} value={value} />)}</details> : null}
    {canRecoverImageJob(job) && job.status === "unknown" ? <button type="button" disabled={busy} onClick={() => void recover()}>{busy ? "正在连接…" : "恢复原任务"}</button> : null}
    {notice ? <p role="status">{notice}</p> : null}
  </div>;
}

export function BatchImageRecovery({ jobId, projectId, client }: { jobId?: string | null; projectId: string; client: IllustrationClient }) {
  const [job, setJob] = useState<ImageJob>();
  const [error, setError] = useState("");
  const load = async () => {
    try { const result = await client.request<{ job: ImageJob }>("GET", client.path(projectId, `/jobs/${encodeURIComponent(jobId ?? "")}`)); setJob(result.job); setError(""); }
    catch { setError("暂时无法读取原任务，请稍后重试"); }
  };
  if (!jobId) return null;
  return <div className="ri-batch-image-recovery"><button type="button" onClick={() => void load()}>查看错误与恢复</button><RecoverImageJob job={job} projectId={projectId} client={client} onRefresh={load} />{error ? <p role="status">{error}</p> : null}</div>;
}
