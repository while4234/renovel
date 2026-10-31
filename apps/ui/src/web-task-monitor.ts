type RequestJson = <T>(url: string, init?: RequestInit) => Promise<T>;
export type WebTask = { chapterId: string; chapterTitle?: string; stage: number; status: string; windowId?: string; kind?: string; message?: string | null; retryCount?: number; sceneIndex?: number | null; sceneCount?: number | null };
export type WebSceneProgress = { total: number; succeeded: number; running: number; failed: number; pending: number };
export type WebActivity = { projectId: string; runStatus: string; processingMode?: string; sourceId: string; sourceRevision: number; splitRevision: number; chapters: Array<{ id: string; summaryStatus: string; identificationStatus: string; rewriteStatus: string; rewriteScenes?: WebSceneProgress }>; tasks: WebTask[] };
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
  resetFailedChapters(chapterIds?: string[]) {
    const active = !this.stopped;
    this.stop();
    const selected = chapterIds ? new Set(chapterIds) : undefined;
    const activity = this.state.activity;
    if (activity) this.state = { ...this.state, activity: { ...activity,
      tasks: activity.tasks.filter(task => task.stage !== 4 || selected && !selected.has(task.chapterId) || stageStatus(task.status) !== "error"),
      chapters: activity.chapters.map(chapter => {
        const scenes = chapter.rewriteScenes;
        return scenes && (!selected || selected.has(chapter.id)) ? { ...chapter, rewriteScenes: {
          ...scenes, failed: 0, pending: scenes.pending + scenes.failed,
        } } : chapter;
      }),
    } };
    this.changed(this.state);
    if (active) this.start();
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

export function taskFailureMessage(message?: string | null) {
  const detail = typeof message === "string" ? message : "";
  if (/^请求失败\s*\(524\)$/.test(detail)) return "网关等待模型响应超时（524），请检查任务结果后重试失败场景";
  if (/^请求失败\s*\(502\)$/.test(detail)) return "模型请求未成功返回（502），可重试失败场景";
  return detail.slice(0, 600) || "任务执行失败，请重试该章节";
}

export function taskLabel(task: WebTask) {
  if (task.kind === "allocation") return "字数分配";
  if (task.kind === "scene") return typeof task.sceneIndex === "number" ? `场景 ${task.sceneIndex + 1}` : "场景改写";
  return task.stage === 2 ? "内容总结" : task.stage === 3 ? "场景识别" : "AI改写";
}

/** Preserve every failed scene; the chapter count and scene count are distinct. */
export function webFailureGroups(tasks: WebTask[]) {
  const groups = new Map<string, { task: WebTask; failures: WebTask[]; message: string; failedScenes: number }>();
  for (const task of tasks.filter(task => stageStatus(task.status) === "error")) {
    const key = `${task.stage}:${task.chapterId}`;
    let group = groups.get(key);
    if (!group) { group = { task, failures: [], message: "", failedScenes: 0 }; groups.set(key, group); }
    if (!group.failures.some(old => old.kind === task.kind && old.windowId === task.windowId)) group.failures.push(task);
  }
  for (const group of groups.values()) {
    group.failedScenes = group.failures.filter(task => task.kind === "scene").length;
    const total = Math.max(0, ...group.failures.map(task => task.sceneCount ?? 0));
    const prefix = group.failedScenes ? `场景改写失败 ${group.failedScenes}${total ? `/${total}` : " 个"}：` : "";
    group.message = prefix + group.failures.map(task => `${task.kind ? `${taskLabel(task)}：` : ""}${taskFailureMessage(task.message)}`).join("；");
  }
  return groups;
}
