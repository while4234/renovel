export interface TaskPanelViewport { left: number; top: number; width: number; height: number }

export function clampTaskPanelViewport(viewport: TaskPanelViewport, width: number, height: number): TaskPanelViewport {
  const left = Math.max(0, Math.min(viewport.left, width));
  const top = Math.max(0, Math.min(viewport.top, height));
  return { left, top, width: Math.max(0, Math.min(viewport.width, width - left)), height: Math.max(0, Math.min(viewport.height, height - top)) };
}

export function taskPanelViewport(view: Window): TaskPanelViewport {
  const visual = view.visualViewport;
  const viewport = clampTaskPanelViewport({ left: visual?.offsetLeft ?? 0, top: visual?.offsetTop ?? 0, width: visual?.width ?? view.innerWidth, height: visual?.height ?? view.innerHeight }, view.innerWidth, view.innerHeight);
  try {
    const frame = view.frameElement;
    const host = view.parent.visualViewport;
    if (frame && host) {
      const rect = frame.getBoundingClientRect();
      const padding = Number.parseFloat(view.parent.getComputedStyle(frame).paddingTop) || 0;
      viewport.height = Math.max(0, Math.min(viewport.height, host.offsetTop + host.height - rect.top - padding - viewport.top));
    }
  } catch { /* Cross-origin hosts retain the local visual viewport. */ }
  return viewport;
}

/** Keep one navigation slot when Vue replaces its route shell; the task reader stays mounted. */
export function mountTaskNavigation(document: Document): { element: HTMLElement; dispose: () => void } {
  const slot = document.createElement("div");
  slot.className = "ri-task-navigation-slot";
  slot.dataset.renovelImageTaskNavigation = "true";
  const attach = () => {
    const menu = document.querySelector<HTMLElement>(".sidebar-container .menu-items");
    if (menu && slot.parentElement !== menu) menu.append(slot);
  };
  const observer = new MutationObserver(attach);
  observer.observe(document.body, { childList: true, subtree: true });
  attach();
  return { element: slot, dispose: () => { observer.disconnect(); slot.remove(); } };
}
