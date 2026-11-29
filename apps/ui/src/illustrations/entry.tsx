import { createRoot, type Root } from "react-dom/client";
import { IllustrationClient } from "./client";
import { ModelEditor } from "./model-editor";
import { BackgroundJobs } from "./background-jobs";
import { IllustrationWorkspace, announceIllustrationChange } from "./workspace";
import type { Invoke, OpenView } from "./types";
import "./styles.css";
import "./model-editor.css";

type OverlayPositioner = { position: (mount: HTMLElement) => boolean; hide: (mount: HTMLElement) => void };
declare global {
  interface Window {
    __RENOVEL_ILLUSTRATIONS__?: { open: (view: OpenView) => void; close: () => void };
    __RENOVEL_SHELL_OVERLAY__?: OverlayPositioner;
  }
}
let mount: HTMLElement | null = null;
let root: Root | null = null;
let previousFocus: HTMLElement | null = null;
let resizeObserver: ResizeObserver | null = null;
let modalObserver: MutationObserver | null = null;
let current: OpenView | null = null;
const invoke: Invoke = async (command, args) => {
  const bridge = window.parent.__RENOVEL_WORKBENCH__;
  if (!bridge) throw new Error("工作台连接不可用，请重新打开应用");
  return bridge.invoke(command, args);
};
const client = new IllustrationClient(invoke);

function position(): void {
  if (!mount) return;
  if (!window.__RENOVEL_SHELL_OVERLAY__?.position(mount)) {
    mount.style.inset = "0"; mount.style.width = "100%"; mount.style.height = `${window.visualViewport?.height ?? innerHeight}px`; mount.style.visibility = "visible";
  }
}
function close(): void {
  if (!mount) return;
  window.__RENOVEL_SHELL_OVERLAY__?.hide(mount);
  resizeObserver?.disconnect(); resizeObserver = null;
  modalObserver?.disconnect(); modalObserver = null;
  window.removeEventListener("resize", position);
  window.visualViewport?.removeEventListener("resize", position);
  window.removeEventListener("hashchange", close);
  document.removeEventListener("click", leaveForNavigation, true);
  root?.unmount(); root = null; mount.remove(); mount = null; current = null;
  previousFocus?.focus(); previousFocus = null;
}
function leaveForNavigation(event: MouseEvent): void {
  if (event.target instanceof Element && event.target.closest(".sidebar-container .menu-item")) close();
}
function trapFocus(event: KeyboardEvent): void {
  if (event.key === "Escape") { const modal = mount?.querySelector<HTMLElement>(".ri-modal-mask:last-of-type"); event.preventDefault(); if (modal) modal.querySelector<HTMLButtonElement>("header button:not(:disabled)")?.click(); else close(); return; }
  if (event.key !== "Tab" || !mount) return;
  const scope = mount.querySelector<HTMLElement>(".ri-modal-mask:last-of-type");
  if (!scope) return;
  const controls = [...scope.querySelectorAll<HTMLElement>('button:not(:disabled),input:not(:disabled),select:not(:disabled),textarea:not(:disabled),[tabindex="0"]')].filter(element => element.getClientRects().length);
  const first = controls[0], last = controls.at(-1);
  if (!first) return;
  if (!scope.contains(document.activeElement)) { event.preventDefault(); (event.shiftKey ? last : first)?.focus(); return; }
  if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); }
  if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first.focus(); }
}
function open(view: OpenView): void {
  if (view.view !== "model" && !view.projectId) throw new Error("请选择一个项目");
  close(); current = view;
  previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  mount = document.createElement("section"); mount.className = "renovel-illustrations"; mount.dataset.renovelIllustrationView = view.view;
  mount.setAttribute("role", "dialog"); mount.setAttribute("aria-modal", "false"); mount.setAttribute("aria-label", view.view === "model" ? "模型配置" : view.view === "cover" ? "封面编辑" : "媒体工作台");
  mount.addEventListener("keydown", trapFocus); document.body.append(mount);
  root = createRoot(mount);
  root.render(<><header className="ri-overlay-header"><strong>{view.view === "model" ? "模型配置" : view.view === "cover" ? "作品封面" : "媒体工作台"}</strong><button type="button" onClick={close} aria-label="关闭并返回工作台">关闭</button></header><div className="ri-overlay-content">{view.view === "model" ? <ModelEditor modelId={view.modelId} provider={view.provider} client={client} onChanged={() => announceIllustrationChange(view.projectId, "model")} /> : <IllustrationWorkspace projectId={view.projectId} coverOnly={view.view === "cover"} client={client} initialTarget={view.purpose && view.targetId ? { purpose: view.purpose, targetId: view.targetId } : undefined} initialBatchId={view.batchId ?? undefined} initialRecordKind={view.initialRecordKind} />}</div></>);
  position(); window.addEventListener("resize", position); window.visualViewport?.addEventListener("resize", position); window.addEventListener("hashchange", close);
  document.addEventListener("click", leaveForNavigation, true);
  const navigation = document.querySelector(".sidebar-container");
  if (navigation) { resizeObserver = new ResizeObserver(position); resizeObserver.observe(navigation); }
  let previousModal: Element | null = null;
  let modalFocus: HTMLElement | null = null;
  modalObserver = new MutationObserver(() => {
    const modal = mount?.querySelector(".ri-modal-mask:last-of-type") ?? null;
    if (modal === previousModal) return;
    if (modal) { modalFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null; modal.querySelector<HTMLButtonElement>("header button")?.focus(); }
    else if (modalFocus?.isConnected) modalFocus.focus();
    previousModal = modal;
  });
  modalObserver.observe(mount, { childList: true, subtree: true });
  requestAnimationFrame(() => { if (current === view) mount?.querySelector<HTMLButtonElement>(".ri-overlay-header button")?.focus(); });
}
window.__RENOVEL_ILLUSTRATIONS__ = { open, close };

// This root lives for the workbench document, independently of every project overlay.
if (!document.querySelector("[data-renovel-image-task-center]")) {
  const tasksMount = document.createElement("div");
  tasksMount.dataset.renovelImageTaskCenter = "true";
  document.body.append(tasksMount);
  createRoot(tasksMount).render(<BackgroundJobs client={client} onOpen={open} />);
}
