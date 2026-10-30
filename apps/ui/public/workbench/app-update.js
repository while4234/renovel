(function () {
  "use strict";
  if (!window.parent.__TAURI_INTERNALS__) {
    window.__RENOVEL_APP_UPDATES__ = { mount: function (root) { if (root) root.remove(); } };
    return;
  }
  var state = null;
  var card = null;
  var localError = "";
  var busy = false;
  var needsPause = false;
  var poll = 0;

  async function invoke(command, args) {
    var bridge = window.parent.__RENOVEL_WORKBENCH__;
    if (!bridge) throw new Error("应用运行时尚未就绪，请稍后重试");
    var result = await bridge.invoke(command, args || {});
    if (!result || !result.success) throw new Error(result && result.error && result.error.message || "更新操作未完成");
    return result.data;
  }
  function bytes(value) { return ((Number(value) || 0) / 1048576).toFixed(1) + " MB"; }
  function setState(next) { if (next) state = next; render(); schedulePoll(); }
  function schedulePoll() {
    clearTimeout(poll);
    if (state && ["downloading", "installing"].includes(state.state)) poll = setTimeout(refresh, 1000);
  }
  async function refresh() {
    try { setState(await invoke("app_update_status")); } catch (error) { localError = error.message; render(); }
  }
  function node(tag, text, className) {
    var element = document.createElement(tag);
    if (text) element.textContent = text;
    if (className) element.className = className;
    return element;
  }
  function action(label, command, disabled) {
    var button = node("button", label);
    button.type = "button"; button.disabled = Boolean(disabled);
    button.dataset.updateAction = command;
    return button;
  }
  function render() {
    var nav = document.querySelector(".renovel-settings-nav-label");
    var available = state && state.release && ["available", "downloading", "ready", "installing", "failed"].includes(state.state);
    if (nav) {
      var label = available ? "设置 · 有更新" : "设置";
      if (nav.textContent !== label) nav.textContent = label;
    }
    if (!card) return;
    var focused = document.activeElement && document.activeElement.dataset.updateAction;
    var sourceFocused = document.activeElement && document.activeElement.id === "renovel-update-source";
    card.replaceChildren();
    var heading = node("div", "", "renovel-update-heading");
    heading.append(node("h2", "应用更新"), node("span", state ? "当前版本 " + state.currentVersion : "读取版本中…", "renovel-update-current"));
    card.append(heading);
    if (!state) {
      card.append(node("p", localError || "正在读取本机更新状态"));
      card.append(action("重新读取", "refresh", busy));
      return;
    }
    var phase = state.state;
    var sourceNames = { gitee: "Gitee 国内源", github: "GitHub", auto: "自动选择（优先国内源）" };
    var sourceField = node("div", "", "renovel-update-source");
    var sourceLabel = node("label", "更新源"); sourceLabel.htmlFor = "renovel-update-source";
    var sourceSelect = node("select"); sourceSelect.id = "renovel-update-source";
    ["auto", "gitee", "github"].forEach(function (value) {
      var option = node("option", sourceNames[value]); option.value = value; sourceSelect.append(option);
    });
    sourceSelect.value = state.source || "auto";
    sourceSelect.disabled = busy || ["checking", "downloading", "installing"].includes(phase);
    sourceSelect.onchange = function () { void run("set_source", { source: sourceSelect.value }); };
    sourceField.append(sourceLabel, sourceSelect); card.append(sourceField);
    card.append(node("p", "自动模式优先使用国内源，网络失败时尝试 GitHub。" + (state.activeSource ? " 本次来源：" + sourceNames[state.activeSource] + "。" : ""), "renovel-update-hint"));
    var labels = { idle: "可手动检查新版本，也会每天自动检查一次。", checking: "正在检查更新…", up_to_date: "当前已是最新版本。",
      available: "发现新版本", downloading: "正在下载更新…", ready: "更新包已验证，可以安装。", installing: "正在进入安装流程…", failed: "更新暂未完成，可以重试。" };
    var message = node("p", labels[phase] || "", "renovel-update-status");
    message.setAttribute("role", "status"); message.setAttribute("aria-live", "polite");
    card.append(message);
    if (state.release) {
      var release = state.release;
      card.append(node("p", "新版 " + release.version + " · " + bytes(release.size), "renovel-update-version"));
      var notes = node("div", release.notes || "本次更新包含功能改进和问题修复。", "renovel-update-notes");
      notes.setAttribute("aria-label", "更新说明"); notes.tabIndex = 0;
      card.append(notes);
    }
    if (phase === "downloading") {
      var progress = document.createElement("progress");
      progress.max = state.release ? state.release.size : 1; progress.value = state.downloadedBytes;
      progress.setAttribute("aria-label", "更新下载进度");
      card.append(progress, node("p", bytes(state.downloadedBytes) + " / " + bytes(state.release && state.release.size)));
    }
    var error = localError || state.message;
    if (error) { var notice = node("p", error, "renovel-update-message"); notice.setAttribute("role", phase === "failed" || localError ? "alert" : "status"); card.append(notice); }
    var controls = node("div", "", "renovel-update-actions");
    if (phase === "downloading") controls.append(action("取消下载", "cancel", false));
    else if (phase === "ready") {
      controls.append(action(needsPause ? "保存并暂停任务后安装" : state.platform === "android-aarch64" ? "安装更新" : "安装并重启", "install", busy));
      card.append(node("p", needsPause ? "仍有任务在运行。你可以稍后安装，或保存进度并暂停任务。" : "安装前会暂停听书并保存进度；小说和已安装语音模型会保留。", "renovel-update-hint"));
    } else if (phase !== "installing") {
      if (state.release && phase !== "checking") controls.append(action("下载更新", "download", busy));
      controls.append(action("检查更新", "check", busy || phase === "checking"));
    }
    card.append(controls);
    if (focused) { var replacement = card.querySelector('[data-update-action="' + focused + '"]'); if (replacement && !replacement.disabled) replacement.focus({ preventScroll: true }); }
    else if (sourceFocused && !sourceSelect.disabled) sourceSelect.focus({ preventScroll: true });
  }
  async function run(command, args) {
    if (busy && command !== "cancel") return;
    localError = "";
    busy = true;
    render();
    try {
      if (command === "refresh") await refresh();
      else if (command === "set_source") {
        needsPause = false;
        setState(await invoke("app_update_set_source", args));
        setState(await invoke("app_update_check", { background: false }));
      }
      else if (command === "install") {
        var preparation = { errors: [], promises: [] };
        window.dispatchEvent(new CustomEvent("renovel-before-update", { detail: preparation }));
        await Promise.all(preparation.promises);
        if (preparation.errors.length) throw new Error(preparation.errors.join("；"));
        var result = await invoke("app_update_prepare", { pause: needsPause });
        if (result.activeTasks) { needsPause = true; return; }
        needsPause = false;
        setState(await invoke("app_update_install"));
      } else setState(await invoke("app_update_" + command, command === "check" ? { background: false } : {}));
    } catch (error) { localError = error.message; await refresh(); }
    finally { busy = false; render(); }
  }
  window.__RENOVEL_APP_UPDATES__ = {
    mount: function (element) {
      card = element;
      if (!card) return;
      card.classList.add("renovel-update-card");
      card.onclick = function (event) { var target = event.target.closest("[data-update-action]"); if (target && !target.disabled) void run(target.dataset.updateAction); };
      render(); void refresh();
    }
  };
  window.addEventListener("message", function (event) {
    if (event.source !== window.parent || event.origin !== window.location.origin || !event.data || event.data.type !== "renovel-app-update") return;
    setState(event.data.status);
  });
  window.addEventListener("focus", function () { if (state && state.state === "installing") void refresh(); });
  window.addEventListener("hashchange", render);
})();
