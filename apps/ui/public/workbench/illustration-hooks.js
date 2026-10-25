/* Minimal integration with the retained Vue workbench. Feature UI is built from src/illustrations. */
(function () {
  // Every catalog entry point uses the same accessible React editor. The
  // selected row UUID is forwarded without copying keys or legacy form state.
  window.__RENOVEL_OPEN_MODEL_EDITOR__ = function (options) {
    if (!window.__RENOVEL_ILLUSTRATIONS__) throw new Error("模型配置界面尚未准备好，请稍后重试");
    window.__RENOVEL_ILLUSTRATIONS__.open({ view: "model", ...(options || {}) });
  };
  window.__RENOVEL_THUMBNAIL_STYLE__ = function (crop) {
    if (!crop) return {};
    var x = Math.max(0, Math.min(1, Number(crop.x) || 0));
    var y = Math.max(0, Math.min(1, Number(crop.y) || 0));
    var scale = Math.max(1, Math.min(3, Number(crop.scale) || 1));
    return { objectFit: "cover", objectPosition: (x * 100) + "% " + (y * 100) + "%", transform: "scale(" + scale + ")", transformOrigin: (x * 100) + "% " + (y * 100) + "%" };
  };
  window.addEventListener("renovel:illustrations:changed", async function (event) {
    if (event.detail?.kind === "model") {
      await window.__RENOVEL_REFRESH_MODELS__?.();
      window.dispatchEvent(new CustomEvent("renovel-model-catalog-changed"));
    }
    if (event.detail?.kind === "cover") {
      const module = await import("/workbench/assets/project-CxYZdS6r.js?v=20261016c");
      await module.u().fetchProjects();
    }
  });
  // Delegation also covers the Vue reader's chapter-recycling fallback. Only
  // our escaped block renderer creates these controls; novel text is inert.
  const removingPlacements = new Set();
  function invokeIllustrationRequest(args) {
    // WebView2 exposes a host-owned, non-configurable __TAURI_INTERNALS__
    // object.  The compatibility shim in bridge.js cannot replace that
    // object, so calling its native invoke directly leaves legacy commands
    // pending forever.  Prefer the authenticated parent workbench bridge;
    // retain the local Tauri fallback for browser tests and older shells.
    const parentBridge = window.parent && window.parent.__RENOVEL_WORKBENCH__;
    if (parentBridge && typeof parentBridge.invoke === "function") {
      return parentBridge.invoke("illustration_request", args);
    }
    const ipc = window.__TAURI_INTERNALS__;
    if (!ipc || typeof ipc.invoke !== "function") throw new Error("工作台桥接不可用，请重新打开应用");
    return ipc.invoke("illustration_request", args);
  }
  document.addEventListener("click", async function (event) {
    const button = event.target instanceof Element && event.target.closest("button[data-illustration-remove]");
    const controls = button && button.closest(".renovel-illustration-controls");
    if (!controls) return;
    const confirmation = controls.querySelector(".renovel-illustration-remove-confirm");
    const open = controls.querySelector('[data-illustration-remove="open"]');
    const status = controls.querySelector(".renovel-illustration-remove-status");
    const projectId = controls.dataset.projectId, placementId = controls.dataset.placementId;
    const key = projectId + "/" + placementId;
    const action = button.dataset.illustrationRemove;
    if (removingPlacements.has(key)) return;
    if (action === "open" || action === "cancel") {
      confirmation.hidden = action !== "open";
      open.hidden = action === "open";
      status.textContent = "";
      (action === "open" ? confirmation.querySelector("button") : open).focus();
      return;
    }
    if (action !== "confirm") return;
    const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$/i;
    if (!uuid.test(projectId || "") || !uuid.test(placementId || "")) return;
    removingPlacements.add(key);
    controls.querySelectorAll("button").forEach(item => { item.disabled = true; });
    status.textContent = "正在移除插图…";
    try {
      const response = await Promise.race([
        invokeIllustrationRequest({
          method: "DELETE",
          path: `/api/projects/${projectId}/illustrations/placements/${placementId}`,
        }),
        new Promise((_, reject) => setTimeout(() => reject(new Error("移除请求超时，请重试")), 15_000)),
      ]);
      if (response?.success === false) throw new Error(response.error?.message || response.error || "移除失败，请重试");
      if ((response?.success === true ? response.data : response)?.deleted !== true) throw new Error("未收到移除确认，请重试");
      controls.closest(".renovel-inline-illustration")?.remove();
      window.dispatchEvent(new CustomEvent("renovel:illustrations:changed", { detail: { projectId, kind: "placement" } }));
    } catch (error) {
      status.textContent = "移除失败：" + (error.message || String(error));
    } finally {
      removingPlacements.delete(key);
      controls.querySelectorAll("button").forEach(item => { item.disabled = false; });
    }
  });
}());
