import { WebTaskMonitor, stageStatus, taskFailureMessage, taskLabel, webFailureGroups, type WebTask, type WebTaskState, type WebActivity } from "./web-task-monitor";

type RequestJson = <T>(url: string, init?: RequestInit) => Promise<T>;
const stageName = (stage: number) => ({ 2: "内容总结", 3: "场景识别", 4: "AI改写" })[stage] ?? "任务";

function activityMessage(runStatus: string, activeCount: number): string {
  if (activeCount > 0) return "当前任务";
  switch (runStatus.trim().toLowerCase()) {
    case "queued":
      return "任务已排队，等待模型请求";
    case "running":
    case "processing":
      return "任务仍在运行，等待下一批模型请求";
    case "stopping":
      return "任务正在收尾，等待已提交请求完成";
    case "paused":
      return "任务已暂停，已完成结果已保留";
    default:
      return "暂无正在执行的模型请求";
  }
}

function objectValue(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

function textValue(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value.trim() || fallback : fallback;
}

function numberValue(value: unknown): number | undefined {
  return typeof value === "number" && Number.isFinite(value) ? value : undefined;
}

/** Convert the shared bridge's local progress frame into the same task shape
 * used by the server activity endpoint. This keeps Web task rows as useful as
 * the native footer while the server is between provider requests. */
export function activeTaskLogsToWebTasks(value: unknown): WebTask[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((raw): WebTask[] => {
    const item = objectValue(raw);
    const operation = textValue(item.operation).toLowerCase();
    const stageValue = numberValue(item.stage);
    const stage = stageValue === 2 || operation === "summary"
      ? 2
      : stageValue === 3 || operation === "identification"
        ? 3
        : 4;
    const chapterId = textValue(item.chapterId ?? item.chapter_id);
    if (!chapterId) return [];
    const chapterTitle = textValue(item.chapterTitle ?? item.chapter_title, chapterId);
    const label = textValue(item.label);
    const suppliedKind = textValue(item.kind).toLowerCase();
    const kind = suppliedKind === "scene" || suppliedKind === "allocation"
      ? suppliedKind
      : stage === 4 && /字数分配/.test(label)
        ? "allocation"
        : stage === 4 && /场景改写/.test(label)
          ? "scene"
          : undefined;
    const taskId = textValue(item.taskId ?? item.task_id ?? item.windowId ?? item.window_id ?? item.sceneId ?? item.scene_id);
    const sceneMatch = label.match(/场景改写\s*(\d+)/);
    const sceneIndex = numberValue(item.sceneIndex ?? item.scene_index)
      ?? (sceneMatch ? Number(sceneMatch[1]) - 1 : undefined);
    const rawStatus = textValue(item.status).toLowerCase();
    const status = rawStatus === "queued" || rawStatus === "retrying" || rawStatus === "running"
      ? rawStatus
      : "running";
    if (["completed", "reused", "error", "failed"].includes(rawStatus)) return [];
    return [{
      chapterId,
      chapterTitle,
      stage,
      status,
      ...(taskId ? { windowId: taskId } : {}),
      ...(kind ? { kind } : {}),
      ...(textValue(item.message) ? { message: textValue(item.message) } : {}),
      ...(numberValue(item.retryCount ?? item.retry_count) !== undefined ? { retryCount: numberValue(item.retryCount ?? item.retry_count) } : {}),
      ...(sceneIndex !== undefined ? { sceneIndex } : {}),
      ...(numberValue(item.sceneCount ?? item.scene_count) !== undefined ? { sceneCount: numberValue(item.sceneCount ?? item.scene_count) } : {}),
    }];
  });
}

function taskKey(task: WebTask): string {
  return `${task.stage}:${task.chapterId}:${task.kind ?? ""}:${task.windowId ?? task.sceneIndex ?? ""}`;
}

function mergeTaskSources(serverTasks: WebTask[], localTasks: WebTask[]): WebTask[] {
  const merged = [...localTasks];
  const keys = new Set(localTasks.map(taskKey));
  for (const task of serverTasks) {
    const key = taskKey(task);
    if (!keys.has(key)) { keys.add(key); merged.push(task); }
  }
  return merged;
}

/** Mounted only by the authenticated browser host. Native markup and layout
 * keep their existing task display and local event transport. */
export function installWebTaskStatus(frame: HTMLIFrameElement, request: RequestJson, observed?: (activity?: WebActivity) => void) {
  const win = frame.contentWindow, doc = frame.contentDocument;
  if (!win || !doc) return () => undefined;
  let projectId = "", monitor: WebTaskMonitor | undefined;
  let localTasks: WebTask[] = [];
  let state: WebTaskState = { loading: true };
  let signatures = new Map<string, string>();
  const commands = new Map<string, string>();
  const panel = doc.createElement("section"); panel.className = "renovel-web-task-status";
  panel.setAttribute("aria-label", "云端任务状态");
  const notice = doc.createElement("div"); notice.className = "renovel-web-task-notice";
  notice.setAttribute("role", "status"); notice.hidden = true;
  doc.body.append(notice);
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  const style = doc.createElement("style");
  style.textContent = `
    .renovel-web-task-status,.renovel-web-task-notice {
      box-sizing:border-box;border:1px solid var(--border-default,currentColor);
      color:var(--text-primary,CanvasText);font-size:14px;line-height:1.6;overflow-wrap:anywhere;
    }
    .renovel-web-task-status {
      margin:12px 0;padding:14px 16px;border-radius:12px;
      background:var(--surface-0,Canvas);box-shadow:var(--shadow-card,none);
    }
    .renovel-web-task-status p { margin:4px 0; }
    .renovel-web-task-status summary { cursor:pointer;font-weight:600; }
    .renovel-web-task-status summary::marker { color:var(--color-danger); }
    .renovel-web-task-status summary:focus-visible { outline:2px solid var(--accent-primary);outline-offset:3px; }
    .renovel-web-task-status ul { padding-left:20px;margin:6px 0;max-height:210px;overflow:auto; }
    .renovel-web-task-status [data-connection-error] { border-inline-start:3px solid var(--color-warning);padding-inline-start:8px; }
    .renovel-web-task-status [data-command-state] { border-inline-start:3px solid var(--accent-primary);padding-inline-start:8px; }
    .renovel-web-task-notice {
      position:fixed;bottom:20px;left:50%;transform:translateX(-50%);z-index:99999;
      max-width:calc(100% - 32px);width:max-content;padding:12px 16px;border-radius:10px;
      background:var(--surface-2,Canvas);box-shadow:var(--shadow-modal,none);pointer-events:none;
    }
    /* A single tinted glass layer keeps task text legible even over bright wallpaper. */
    html[data-renovel-theme-mode="custom"] :is(.renovel-web-task-status,.renovel-web-task-notice) {
      background:color-mix(in srgb,var(--bg-base) 72%,transparent);
      -webkit-backdrop-filter:blur(5px) saturate(1.15);backdrop-filter:blur(5px) saturate(1.15);
      box-shadow:inset 0 1px 0 color-mix(in srgb,var(--text-primary) 12%,transparent),var(--shadow-card);
    }
    html[data-renovel-web-tasks] .active-task-logs { display:none; }
  `;
  doc.head.append(style);
  const post = (event: string, payload: unknown) => win.postMessage({ type: "renovel:workbench:event", event, payload }, window.location.origin);
  const paragraph = (text: string, attribute?: string) => { const p = doc.createElement("p"); p.textContent = text; if (attribute) p.setAttribute(attribute, ""); return p; };
  const render = () => {
    if (!projectId) return;
    // The route container is replaced by Vue; reattach this small independent
    // observer without remounting the workbench or disrupting its scroll.
    const target = doc.querySelector(".workspace-main");
    if (!target) return;
    if (!panel.isConnected) target.insertBefore(panel, target.querySelector(".workspace-content"));
    doc.documentElement.setAttribute("data-renovel-web-tasks", "");
    const detailsOpen = panel.querySelector("details")?.open ?? false;
    const failureScroll = panel.querySelector("[data-task-failures]")?.scrollTop ?? 0;
    const children: HTMLElement[] = [];
    children.push(paragraph(state.loading ? "正在同步云端任务状态…" : state.error ?? `云端任务 · ${new Date(state.updatedAt ?? Date.now()).toLocaleTimeString()} 更新`, state.error ? "data-connection-error" : "data-task-updated"));
    if (state.error && state.updatedAt) children.push(paragraph(`以下为 ${new Date(state.updatedAt).toLocaleTimeString()} 的最近状态`));
    for (const message of commands.values()) children.push(paragraph(message, "data-command-state"));
    if (state.activity) {
      const { chapters } = state.activity;
      const tasks = mergeTaskSources(state.activity.tasks, localTasks);
      const completed = (key: "summaryStatus" | "identificationStatus" | "rewriteStatus") => chapters.filter(row => stageStatus(row[key]) === "completed").length;
      children.push(paragraph(`共 ${chapters.length} 章 · 总结 ${completed("summaryStatus")} · 识别 ${completed("identificationStatus")} · 改写 ${completed("rewriteStatus")}`));
      const active = tasks.filter(task => ["running", "queued", "retrying"].includes(task.status));
      children.push(paragraph(activityMessage(state.activity.runStatus, active.length)));
      const list = doc.createElement("ul"); list.setAttribute("data-active-tasks", "");
      const activeGroups = new Map<string, { task: typeof tasks[number]; names: string[] }>();
      for (const task of active) {
        const key = `${task.stage}:${task.chapterId}:${task.kind ?? ""}`;
        const group = activeGroups.get(key); if (group) group.names.push(taskLabel(task)); else activeGroups.set(key, { task, names: [taskLabel(task)] });
      }
      for (const { task, names } of activeGroups.values()) {
        const row = doc.createElement("li"); row.textContent = `${stageName(task.stage)} · ${task.chapterTitle || task.chapterId} · ${names.join("、")} · ${task.status === "running" ? "进行中" : "等待执行"}`; list.append(row);
      }
      if (active.length) children.push(list);
      const failures = webFailureGroups(tasks);
      if (failures.size) {
        const recent = failures.values().next().value!;
        children.push(paragraph(`最近失败 · ${recent.task.chapterTitle || recent.task.chapterId}：${recent.message.slice(0, 240)}`));
        const details = doc.createElement("details"); details.open = detailsOpen;
        const failedScenes = [...failures.values()].reduce((count, group) => count + group.failedScenes, 0);
        const summary = doc.createElement("summary"); summary.textContent = `失败信息（${failures.size} 章${failedScenes ? `，${failedScenes} 个改写场景` : ""}）`; details.append(summary);
        const errors = doc.createElement("ul"); errors.setAttribute("data-task-failures", "");
        for (const { task, failures: scenes } of failures.values()) {
          const progress = chapters.find(chapter => chapter.id === task.chapterId)?.rewriteScenes;
          const row = doc.createElement("li");
          row.append(paragraph(`${stageName(task.stage)} · ${task.chapterTitle || task.chapterId}${task.stage === 4 && progress?.total ? ` · 场景已成功 ${progress.succeeded}/${progress.total}，失败 ${progress.failed}，进行中 ${progress.running}，待处理 ${progress.pending}` : ""}`));
          for (const scene of scenes) row.append(paragraph(`${taskLabel(scene)}：${taskFailureMessage(scene.message)}`));
          errors.append(row);
        }
        details.append(errors); children.push(details);
      }
    }
    panel.replaceChildren(...children);
    const failureList = panel.querySelector("[data-task-failures]"); if (failureList) failureList.scrollTop = failureScroll;
  };
  const changed = (next: WebTaskState) => {
    state = next;
    if (state.activity) {
      observed?.(state.activity);
      const fresh = new Map<string, string>();
      for (const chapter of state.activity.chapters) for (const [stage, status] of [[2, chapter.summaryStatus], [3, chapter.identificationStatus], [4, chapter.rewriteStatus]] as const) {
        const key = `${chapter.id}:${stage}`, value = stageStatus(status); fresh.set(key, value);
        // One project aggregate event refreshes the visible chapter index;
        // individual deltas keep the selected chapter and counters current.
        if (signatures.size && signatures.get(key) !== value) post("pipeline-chapter-status", { projectId, chapterId: chapter.id, stage, status: value, timestamp: new Date().toISOString() });
      }
      signatures = fresh;
    }
    render();
  };
  const route = () => {
    const next = /^#\/progress\/([^/?]+)/.exec(win.location.hash)?.[1] ?? "";
    if (next === projectId) { render(); return; }
    monitor?.stop(); monitor = undefined; panel.remove(); doc.documentElement.removeAttribute("data-renovel-web-tasks");
    observed?.();
    projectId = next; signatures = new Map(); commands.clear(); localTasks = []; state = { loading: true };
    if (projectId) { monitor = new WebTaskMonitor(request, projectId, changed); if (!doc.hidden) monitor.start(); render(); }
  };
  const visibility = () => { if (doc.hidden) monitor?.stop(); else { monitor?.start(); render(); } };
  const refresh = () => { if (!doc.hidden) void monitor?.refresh(); };
  const message = (event: MessageEvent) => {
    if (event.origin !== window.location.origin || event.source !== window || event.data?.type !== "renovel:workbench:event" || event.data.payload?.projectId !== projectId) return;
    if (event.data.event === "pipeline-progress") {
      localTasks = activeTaskLogsToWebTasks(event.data.payload?.activeTaskLogs);
      render();
    }
    if (event.data.event === "pipeline-project-status") {
      const status = String(event.data.payload?.status ?? "").toLowerCase();
      if (["paused", "stopping", "completed", "completed_with_issues", "error", "failed"].includes(status)) localTasks = [];
      render();
    }
    if (event.data.event === "web-rewrite-reset") monitor?.resetFailedChapters(event.data.payload.chapterIds);
    if (event.data.event === "web-command-state") {
      const { key, pending, message } = event.data.payload;
      if (pending) commands.set(key, message); else commands.delete(key);
      if (!pending && event.data.payload.error) commands.set(key, `操作失败：${event.data.payload.error}`);
      if (pending || event.data.payload.error) {
        notice.textContent = pending ? message : `操作失败：${event.data.payload.error}`; notice.hidden = false;
        clearTimeout(noticeTimer); noticeTimer = setTimeout(() => { notice.hidden = true; }, 6000);
      }
      render(); refresh();
    }
    if (["pipeline-error", "pipeline-retry", "pipeline-chapter-status"].includes(event.data.event)) refresh();
  };
  // Vue Router uses history.pushState for hash routes, which does not fire a
  // hashchange event. Its DOM replacement is the other navigation boundary.
  const observer = new MutationObserver(() => {
    const next = /^#\/progress\/([^/?]+)/.exec(win.location.hash)?.[1] ?? "";
    if (next !== projectId) route(); else if (!panel.isConnected) render();
  });
  observer.observe(doc.body, { childList: true, subtree: true });
  win.addEventListener("hashchange", route); win.addEventListener("message", message);
  doc.addEventListener("visibilitychange", visibility); window.addEventListener("focus", refresh);
  route();
  return () => { monitor?.stop(); observed?.(); observer.disconnect(); clearTimeout(noticeTimer); notice.remove(); panel.remove(); style.remove(); doc.documentElement.removeAttribute("data-renovel-web-tasks"); win.removeEventListener("hashchange", route); win.removeEventListener("message", message); doc.removeEventListener("visibilitychange", visibility); window.removeEventListener("focus", refresh); };
}
