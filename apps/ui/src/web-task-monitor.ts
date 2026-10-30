type RequestJson = <T>(url: string, init?: RequestInit) => Promise<T>;
export type WebTask = { chapterId: string; chapterTitle?: string; stage: number; status: string; windowId?: string; kind?: string; message?: string; retryCount?: number };
export type WebActivity = { projectId: string; runStatus: string; sourceId: string; sourceRevision: number; splitRevision: number; chapters: Array<{ id: string; summaryStatus: string; identificationStatus: string; rewriteStatus: string }>; tasks: WebTask[] };
export type WebTaskState = { activity?: WebActivity; error?: string; updatedAt?: number; loading: boolean };

/** One bounded read at a time, separate from provider calls and scheduling.
 * No timers or late responses survive project navigation or unmount. */
export class WebTaskMonitor {
  private timer?: ReturnType<typeof setTimeout>;
  private controller?: AbortController;
  private generation = 0;
  private stopped = true;
  private state: WebTaskState = { loading: true };
  constructor(private request: RequestJson, private projectId: string, private changed: (state: WebTaskState) => void) {}

  start() { this.stopped = false; void this.refresh(); }
  stop() {
    this.stopped = true; this.generation++;
    clearTimeout(this.timer); this.controller?.abort(); this.controller = undefined;
  }
  async refresh() {
    if (this.stopped || this.controller) return;
    clearTimeout(this.timer);
    const generation = this.generation;
    const controller = new AbortController(); this.controller = controller;
    const timeout = setTimeout(() => controller.abort(), 8000);
    try {
      const activity = await this.request<WebActivity>(`/api/projects/${encodeURIComponent(this.projectId)}/activity`, { signal: controller.signal, cache: "no-store" });
      if (this.stopped || generation !== this.generation) return;
      this.state = { activity, updatedAt: Date.now(), loading: false };
    } catch (error) {
      if (this.stopped || generation !== this.generation) return;
      this.state = { ...this.state, loading: false, error: controller.signal.aborted ? "读取任务状态超时，正在重新连接" : `任务状态暂未更新：${error instanceof Error ? error.message : String(error)}` };
    } finally {
      clearTimeout(timeout);
      if (!this.stopped && generation === this.generation) {
        this.controller = undefined; this.changed(this.state);
        this.timer = setTimeout(() => void this.refresh(), this.state.error ? 5000 : 2000);
      }
    }
  }
}

export function stageStatus(status: string) {
  if (["succeeded", "completed", "skipped"].includes(status)) return "completed";
  if (["succeeded_with_review", "failed", "error", "refused", "truncated", "empty", "json_error", "schema_error", "context_budget_exceeded", "provider_error", "timeout"].includes(status)) return "error";
  return status;
}

export function taskFailureMessage(message = "") {
  if (/\b524\b/.test(message)) return "网关等待模型响应超时（524），请检查任务结果后重试失败章节";
  if (/\b502\b/.test(message)) return "模型请求未成功返回（502），可重试失败章节";
  return message.slice(0, 600) || "任务执行失败，请重试该章节";
}
