(function () {
  "use strict";

  var parent = window.parent;
  var mount = null;
  var layoutObserver = null;
  var state = null;
  var plan = null;
  var busy = false;
  var syncRoute = "#/projects?view=sync";
  var selectedPeerDeviceId = "";
  var selectedPeerStorageKey = "renovel.sync.selectedPeerDeviceId";
  var selectedPlanKeys = Object.create(null);
  var activeGrantId = "";
  var activeGrantExpiresAt = 0;
  var activeGrantPeerDeviceId = "";
  var activeGrantDirection = "";
  var handledConnectionRequests = Object.create(null);
  var activeTransferId = "";
  var transferState = null;
  var transferEvents = [];
  var transferEventSeq = 0;
  var previewIssues = [];
  var transferPollTimer = null;
  var transferPollInFlight = false;
  var lastExecuteRequest = null;

  function loadSelectedPeerDevice() {
    try {
      selectedPeerDeviceId = window.localStorage.getItem(selectedPeerStorageKey) || "";
    } catch (_) {
      selectedPeerDeviceId = "";
    }
  }

  function saveSelectedPeerDevice() {
    try {
      if (selectedPeerDeviceId) window.localStorage.setItem(selectedPeerStorageKey, selectedPeerDeviceId);
      else window.localStorage.removeItem(selectedPeerStorageKey);
    } catch (_) {
      // A restricted WebView may not expose localStorage. The current page
      // still keeps the selection in memory for the active sync session.
    }
  }

  function selectPeerDevice(deviceId) {
    selectedPeerDeviceId = String(deviceId || "").trim();
    saveSelectedPeerDevice();
  }

  function bridge() {
    if (!parent.__RENOVEL_WORKBENCH__ || typeof parent.__RENOVEL_WORKBENCH__.invoke !== "function") {
      throw new Error("同步桥接不可用");
    }
    return parent.__RENOVEL_WORKBENCH__;
  }

  function call(command, args) {
    return Promise.resolve(bridge().invoke(command, args || {})).then(function (response) {
      if (!response || !response.success) {
        throw new Error(response && response.error && response.error.message ? response.error.message : "同步请求失败");
      }
      return response.data;
    });
  }

  function routeActive() {
    var hash = String(location.hash || "");
    return hash === syncRoute || hash === "#/sync-center";
  }

  function normalizeLegacyRoute() {
    if (String(location.hash || "") !== "#/sync-center") return;
    // Older builds exposed an unregistered Vue route. Normalize it before the
    // generated router sees the hash so direct links cannot blank the shell.
    window.history.replaceState(window.history.state, "", syncRoute);
  }

  function positionMount() {
    return window.__RENOVEL_SHELL_OVERLAY__.position(mount);
  }

  function watchLayout() {
    if (layoutObserver || !mount) return;
    layoutObserver = new MutationObserver(function () {
      positionMount();
    });
    layoutObserver.observe(document.body, { childList: true, subtree: true });
  }

  function stopWatchingLayout() {
    if (!layoutObserver) return;
    layoutObserver.disconnect();
    layoutObserver = null;
  }

  function ensureMount() {
    if (!mount) {
      mount = document.createElement("main");
      mount.className = "renovel-sync-center";
      mount.setAttribute("aria-label", "同步中心");
      mount.style.zIndex = "30";
    }
    // Keep the application shell mounted so the sidebar remains available.
    // The overlay lives under body rather than inside Vue's routed content
    // node; otherwise Vue can remove the manually mounted page on the first
    // route transition.
    if (mount.parentNode !== document.body) document.body.appendChild(mount);
    mount.style.position = "fixed";
    mount.style.overflow = "auto";
    watchLayout();
    positionMount();
    return mount;
  }

  function showLegacy(show) {
    // The legacy app owns the navigation shell.  Never hide #app here:
    // sync-center is positioned over the main content area, so the sidebar
    // stays visible and can navigate to any other route.
    void show;
  }

  function selectedScopes() {
    return Array.prototype.slice.call(document.querySelectorAll(".renovel-sync-scope:checked")).map(function (input) { return input.value; });
  }

  function defaultDirection() {
    // Android is normally the receiver in the desktop → phone workflow. Keep
    // desktop as the sender while making the common Android action one click
    // away after pairing.
    return /Android/i.test(String(navigator.userAgent || "")) ? "receive_from_peer" : "send_to_peer";
  }

  function values(includePairing) {
    var payload = {
      peerDeviceId: selectedPeerDeviceId || undefined,
      direction: String(document.querySelector("#renovel-sync-direction") && document.querySelector("#renovel-sync-direction").value || defaultDirection()),
      scopes: selectedScopes(),
      grantId: activeGrantId || undefined,
    };
    // A trusted grant binds the endpoint and pairing identity. Do not replay
    // stale form fields after a refresh or when the peer receives a new port.
    if (includePairing || !activeGrantId) {
      payload.address = String(document.querySelector("#renovel-sync-address") && document.querySelector("#renovel-sync-address").value || "").trim();
      payload.port = Number(document.querySelector("#renovel-sync-port") && document.querySelector("#renovel-sync-port").value || 0);
      payload.code = String(document.querySelector("#renovel-sync-code") && document.querySelector("#renovel-sync-code").value || "").trim();
    }
    return payload;
  }

  function planItemKey(item, index) {
    return [item.scope || "", item.entityKind || "", item.entityId || "", item.peerEntityId || "", index].join("/");
  }

  function selectedPlanItems() {
    if (!plan || !Array.isArray(plan.items)) return [];
    return plan.items.filter(function (item, index) { return selectedPlanKeys[planItemKey(item, index)] !== false; });
  }

  function updateExecuteButton() {
    var execute = document.querySelector("#renovel-sync-execute");
    if (execute) execute.disabled = busy || !plan || selectedPlanItems().length === 0;
  }

  function actionLabel(action) {
    return ({ send: "发送", receive: "接收", delete: "删除" })[action] || action;
  }

  function renderPlan() {
    var node = document.querySelector("#renovel-sync-plan");
    if (!node) return;
    if (!plan) {
      node.innerHTML = "";
      return;
    }
    var items = Array.isArray(plan.items) ? plan.items : [];
    var selected = selectedPlanItems().length;
    node.innerHTML = "<p><strong>预览结果</strong>：可同步 " + items.length + " 项，已选择 " + selected + " 项</p>";
    if (previewIssues.length) {
      var issueBox = document.createElement("div");
      issueBox.className = "renovel-sync-preview-issues";
      var issueTitle = document.createElement("strong");
      issueTitle.textContent = "无法加入本次同步的项目";
      issueBox.appendChild(issueTitle);
      var issueList = document.createElement("ul");
      previewIssues.forEach(function (issue) {
        var line = document.createElement("li");
        line.textContent = [
          issue.name || issue.entityId || "未命名项目",
          issue.code || "SYNC_PREVIEW_ISSUE",
          issue.message || "项目数据不可用",
        ].filter(Boolean).join(" · ");
        issueList.appendChild(line);
      });
      issueBox.appendChild(issueList);
      node.appendChild(issueBox);
    }
    if (!items.length) {
      node.innerHTML += '<p class="renovel-sync-empty">两端没有需要同步的当前项目。</p>';
      return;
    }
    items.forEach(function (item, index) {
      var line = document.createElement("label");
      line.className = "renovel-sync-plan-item";
      var checkbox = document.createElement("input");
      checkbox.className = "renovel-sync-plan-select";
      checkbox.type = "checkbox";
      checkbox.checked = selectedPlanKeys[planItemKey(item, index)] !== false;
      checkbox.onchange = function () {
        selectedPlanKeys[planItemKey(item, index)] = checkbox.checked;
        renderPlan();
        updateExecuteButton();
      };
      line.appendChild(checkbox);
      var text = document.createElement("span");
      text.textContent = (item.name || item.entityId) + " · " + actionLabel(item.action) + " · " + (item.reason || "");
      line.appendChild(text);
      node.appendChild(line);
    });
  }

  function setNotice(message, danger) {
    var node = document.querySelector("#renovel-sync-notice");
    if (!node) return;
    node.textContent = message || "";
    node.className = "renovel-sync-notice" + (danger ? " is-danger" : "");
  }

  function transferRecord(payload) {
    if (!payload || typeof payload !== "object") return {};
    if (payload.transfer && typeof payload.transfer === "object") return payload.transfer;
    if (payload.state && typeof payload.state === "object") return payload.state;
    return payload;
  }

  function transferStatus(payload) {
    var status = String((payload || {}).status || (payload || {}).state || (payload || {}).phase || "").toLowerCase();
    if (["done", "complete", "completed", "success", "succeeded"].indexOf(status) >= 0) return "completed";
    if (["cancelled", "canceled", "aborted"].indexOf(status) >= 0) return "cancelled";
    if (["failed", "error", "rejected"].indexOf(status) >= 0) return "failed";
    return status || "running";
  }

  function transferTerminal(payload) {
    return ["completed", "failed", "cancelled"].indexOf(transferStatus(payload)) >= 0;
  }

  function formatBytes(value) {
    var bytes = Math.max(0, Number(value) || 0);
    if (bytes < 1024) return Math.round(bytes) + " B";
    if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + " KB";
    if (bytes < 1024 * 1024 * 1024) return (bytes / (1024 * 1024)).toFixed(1) + " MB";
    return (bytes / (1024 * 1024 * 1024)).toFixed(2) + " GB";
  }

  function numericProgress(payload) {
    var source = transferRecord(payload);
    var direct = Number(source.progress);
    if (Number.isFinite(direct)) return direct <= 1 ? direct * 100 : Math.max(0, Math.min(100, direct));
    var progress = source.progress && typeof source.progress === "object" ? source.progress : {};
    var completedBytes = Number(progress.completedBytes ?? source.completedBytes);
    var totalBytes = Number(progress.totalBytes ?? source.totalBytes);
    if (Number.isFinite(completedBytes) && Number.isFinite(totalBytes) && totalBytes > 0) return Math.max(0, Math.min(100, completedBytes / totalBytes * 100));
    var completed = Number(progress.completedChunks ?? progress.completed ?? progress.done ?? source.completed ?? source.completedUnits ?? source.completedChapters);
    var total = Number(progress.totalChunks ?? progress.total ?? source.total ?? source.totalUnits ?? source.totalChapters);
    if (Number.isFinite(completed) && Number.isFinite(total) && total > 0) return Math.max(0, Math.min(100, completed / total * 100));
    return transferStatus(source) === "completed" ? 100 : 0;
  }

  function transferProjects(payload) {
    var source = transferRecord(payload);
    var rows = source.projects || source.projectProgress || source.projectStatuses || source.items || [];
    if (Array.isArray(rows)) return rows;
    if (!rows || typeof rows !== "object") return [];
    return Object.keys(rows).map(function (key) {
      var row = rows[key];
      return row && typeof row === "object" ? Object.assign({ projectId: key }, row) : { projectId: key, status: row };
    });
  }

  function rowProgress(row) {
    var progress = numericProgress(row);
    if (progress > 0) return progress;
    var chapters = row && (row.chapters || row.chapterProgress || row.chapterCounts);
    if (chapters && typeof chapters === "object") {
      var completed = Number(chapters.completed ?? chapters.done ?? row.completedChapters);
      var total = Number(chapters.total ?? row.totalChapters);
      if (Number.isFinite(completed) && Number.isFinite(total) && total > 0) return completed / total * 100;
    }
    return progress;
  }

  function transferLabel(status) {
    return ({ running: "同步中", completed: "已完成", failed: "失败", cancelled: "已取消" })[status] || status || "同步中";
  }

  function eventRows(payload) {
    if (Array.isArray(payload)) return payload;
    if (!payload || typeof payload !== "object") return [];
    return Array.isArray(payload.events) ? payload.events : (Array.isArray(payload.items) ? payload.items : []);
  }

  function updateTransferControls() {
    var status = transferStatus(transferState || {});
    var active = Boolean(activeTransferId) && !transferTerminal(transferState || {});
    var cancelButton = document.querySelector("#renovel-sync-transfer-cancel");
    var retryButton = document.querySelector("#renovel-sync-transfer-retry");
    if (cancelButton) cancelButton.disabled = !active;
    if (retryButton) retryButton.disabled = !transferState || status === "running" || !failedProjectRows().length;
    var progress = document.querySelector("#renovel-sync-progress");
    if (progress) progress.setAttribute("aria-busy", active ? "true" : "false");
  }

  function failedProjectRows() {
    return transferProjects(transferState).filter(function (row) {
      var status = String(row && row.status || "").toLowerCase();
      return row && (row.failed || row.error || ["failed", "error", "rejected"].indexOf(status) >= 0);
    });
  }

  function renderTransfer() {
    var panel = document.querySelector("#renovel-sync-progress");
    if (!panel) return;
    var source = transferRecord(transferState || {});
    var status = transferStatus(source);
    var percent = numericProgress(source);
    var bar = document.querySelector("#renovel-sync-progress-bar");
    var value = document.querySelector("#renovel-sync-progress-value");
    var label = document.querySelector("#renovel-sync-progress-status");
    var idNode = document.querySelector("#renovel-sync-transfer-id");
    var summary = document.querySelector("#renovel-sync-transfer-summary");
    if (bar) {
      bar.style.width = percent.toFixed(1) + "%";
      bar.setAttribute("aria-valuenow", String(Math.round(percent)));
    }
    if (value) value.textContent = Math.round(percent) + "%";
    if (label) {
      label.textContent = transferLabel(status);
      label.className = "renovel-sync-progress-status" + (status === "failed" ? " is-danger" : status === "completed" ? " is-success" : "");
    }
    if (idNode) idNode.textContent = activeTransferId || source.transferId || "—";
    if (summary) {
      var completedBytes = source.completedBytes ?? (source.progress && source.progress.completedBytes);
      var totalBytes = source.totalBytes ?? (source.progress && source.progress.totalBytes);
      var completed = source.completed ?? source.completedUnits ?? source.completedChapters ?? (source.progress && source.progress.completed);
      var total = source.total ?? source.totalUnits ?? source.totalChapters ?? (source.progress && source.progress.total);
      var phase = source.phase || source.currentPhase || source.stage || "";
      var bytesText = Number.isFinite(Number(completedBytes)) && Number.isFinite(Number(totalBytes)) && Number(totalBytes) > 0
        ? "已传输 " + formatBytes(completedBytes) + " / " + formatBytes(totalBytes)
        : (Number.isFinite(Number(completed)) && Number.isFinite(Number(total)) ? "已完成 " + completed + " / " + total : "");
      summary.textContent = bytesText + (phase ? " · 当前阶段：" + phase : "");
    }
    var projects = document.querySelector("#renovel-sync-project-progress");
    if (projects) {
      projects.innerHTML = "";
      var rows = transferProjects(source);
      rows.forEach(function (row) {
        var item = document.createElement("div");
        item.className = "renovel-sync-project-progress-row";
        item.setAttribute("data-project-id", String(row.projectId || row.id || ""));
        var title = document.createElement("strong");
        title.textContent = row.projectName || row.name || row.projectId || row.id || "未命名项目";
        var detail = document.createElement("span");
        var chapter = row.currentChapter || row.chapter || row.chapterTitle || "";
        var phase = row.phase || row.stage || row.currentPhase || "";
        var chapters = row.chapters || row.chapterProgress || {};
        var counts = Number.isFinite(Number(chapters.completed)) ? Number(chapters.completed) + "/" + (Number(chapters.total) || "?") : (row.completedChapters !== undefined ? String(row.completedChapters) + "/" + (row.totalChapters || "?") : "");
        detail.textContent = [counts ? "章节 " + counts : "", phase ? "阶段 " + phase : "", chapter ? "当前 " + chapter : "", row.error || ""].filter(Boolean).join(" · ");
        var typeProgress = document.createElement("div");
        typeProgress.className = "renovel-sync-project-data-types";
        var typeLabels = { original: "原文", summary: "总结", scene: "场景", rewrite: "改写", illustration: "插画" };
        ["original", "summary", "scene", "rewrite", "illustration"].forEach(function (dataType) {
          var event = transferEvents.slice().reverse().find(function (candidate) {
            return String(candidate && (candidate.projectId || candidate.project_id) || "") === String(row.projectId || row.id || "")
              && String(candidate && (candidate.dataType || candidate.data_type) || "") === dataType;
          });
          if (!event) return;
          var typeItem = document.createElement("span");
          typeItem.className = "renovel-sync-project-data-type" + (event.status === "failed" ? " is-danger" : event.status === "completed" ? " is-success" : "");
          var typeCompleted = Number(event.completed);
          var typeTotal = Number(event.total);
          typeItem.textContent = typeLabels[dataType] + (Number.isFinite(typeCompleted) && Number.isFinite(typeTotal) && typeTotal > 0 ? " " + typeCompleted + "/" + typeTotal : " · " + (event.status || "同步中"));
          typeProgress.appendChild(typeItem);
        });
        var rowBar = document.createElement("div");
        rowBar.className = "renovel-sync-project-progress-track";
        var rowFill = document.createElement("span");
        rowFill.style.width = Math.max(0, Math.min(100, rowProgress(row))) + "%";
        rowBar.appendChild(rowFill);
        item.appendChild(title);
        item.appendChild(detail);
        if (typeProgress.children.length) item.appendChild(typeProgress);
        item.appendChild(rowBar);
        projects.appendChild(item);
      });
      if (!rows.length) projects.innerHTML = '<p class="renovel-sync-empty">等待项目进度事件…</p>';
    }
    var log = document.querySelector("#renovel-sync-transfer-log");
    if (log) {
      log.innerHTML = "";
      transferEvents.slice(-200).forEach(function (event) {
        var line = document.createElement("li");
        line.className = "renovel-sync-log-row" + (event.errorCode || event.error ? " is-danger" : "");
        var seq = event.seq !== undefined ? "#" + event.seq + " " : "";
        var type = event.dataType || event.data_type || "";
        var typeLabels = { original: "原文", summary: "总结", scene: "场景", rewrite: "改写", illustration: "插画" };
        type = typeLabels[type] || type;
        var title = event.projectName || event.projectId || event.chapterTitle || event.chapterId || "同步";
        var detail = event.message || event.errorMessage || event.error || event.phase || event.stage || "";
        line.textContent = seq + title + (type ? " · " + type : "") + (detail ? " · " + detail : "");
        log.appendChild(line);
      });
      if (!log.children.length) log.innerHTML = '<li class="renovel-sync-empty">暂无同步日志</li>';
    }
    var errors = document.querySelector("#renovel-sync-transfer-errors");
    if (errors) {
      errors.innerHTML = "";
      var errorItems = [];
      var sourceErrors = source.errors || source.errorSummary || [];
      if (!Array.isArray(sourceErrors)) sourceErrors = [sourceErrors];
      sourceErrors.concat(transferEvents.filter(function (event) { return event.errorCode || event.error; })).forEach(function (error) {
        if (!error) return;
        var item = document.createElement("li");
        item.textContent = typeof error === "string" ? error : [error.code || error.errorCode || "SYNC_ERROR", error.projectName || error.projectId || "", error.chapterTitle || error.chapterId || "", error.message || error.errorMessage || error.error || ""].filter(Boolean).join(" · ");
        errors.appendChild(item);
        errorItems.push(item);
      });
      if (!errorItems.length) errors.innerHTML = '<li class="renovel-sync-empty">没有错误</li>';
    }
    panel.hidden = !transferState && !transferEvents.length;
    updateTransferControls();
  }

  function render() {
    var root = ensureMount();
    if (!parent.__TAURI_INTERNALS__) {
      root.innerHTML = '<div class="renovel-sync-shell"><header class="renovel-sync-header"><div><p class="renovel-sync-eyebrow">工作空间 / 同步中心</p><h1>云端工作空间</h1><p class="renovel-sync-description">在不同设备的浏览器登录同一网址，即可访问同一份云端项目和配置。</p></div></header>'
        + '<section class="renovel-sync-card"><h2>配置迁移</h2><p>在模型配置或提示词配置中使用“导入配置”和“导出配置”，迁移桌面、Android 与网页之间的模型、提示词和默认选择。</p></section>'
        + '<section class="renovel-sync-card"><h2>本地设备同步</h2><p>局域网发现与配对需要桌面或 Android 应用。网页无法发现手机所在局域网的设备；本地应用数据不会自动上传到云端。</p></section></div>';
      return;
    }
    root.innerHTML = '<div class="renovel-sync-shell">'
      + '<header class="renovel-sync-header"><div><p class="renovel-sync-eyebrow">工作空间 / 同步中心</p><h1>同步中心</h1><p class="renovel-sync-description">在同一 Wi‑Fi 下连接电脑和 Android，选择要发送的内容后再提交。</p></div><div class="renovel-sync-status" id="renovel-sync-status">未连接</div></header>'
      + '<div id="renovel-sync-notice" class="renovel-sync-notice" role="status"></div>'
      + '<section class="renovel-sync-card renovel-sync-connection"><div class="renovel-sync-card-heading"><div><h2>局域网连接</h2><p>打开等待连接后，设备会在本地网络公布临时端口和配对码。</p></div><div class="renovel-sync-actions"><button class="renovel-sync-button primary" id="renovel-sync-start">等待连接</button><button class="renovel-sync-button ghost" id="renovel-sync-stop">停止监听</button></div></div><dl class="renovel-sync-details"><div><dt>设备 ID</dt><dd id="renovel-sync-device">—</dd></div><div><dt>监听地址</dt><dd id="renovel-sync-listener">—</dd></div><div><dt>配对码</dt><dd class="renovel-sync-code" id="renovel-sync-pairing-code">—</dd></div><div><dt>有效期</dt><dd id="renovel-sync-expires">—</dd></div></dl></section>'
      + '<section class="renovel-sync-card"><div class="renovel-sync-card-heading"><div><h2>首次配对 / 重新配对</h2><p>仅首次配对或端点失效时填写地址、端口和 6 位配对码。</p></div><button class="renovel-sync-button ghost" id="renovel-sync-refresh">刷新</button></div><div class="renovel-sync-form"><label>地址<input id="renovel-sync-address" placeholder="例如 192.168.1.20"></label><label>端口<input id="renovel-sync-port" type="number" min="1" max="65535" placeholder="对端监听端口"></label><label>6 位配对码<input id="renovel-sync-code" inputmode="numeric" maxlength="6" placeholder="等待对端显示"></label><button class="renovel-sync-button secondary" id="renovel-sync-pair">配对并信任</button></div><div id="renovel-sync-devices" class="renovel-sync-devices"></div></section>'
      + '<section class="renovel-sync-card"><div class="renovel-sync-card-heading"><div><h2>同步范围</h2><p>项目默认同步；预览只显示当前存在且本端更适合覆盖的项目，可逐项勾选。工程模板和模型配置只有勾选后才会传输。完整项目必须处于停止状态。</p></div></div><div class="renovel-sync-form"><label>方向<select id="renovel-sync-direction"><option value="send_to_peer">发送到对端</option><option value="receive_from_peer">从对端接收</option></select></label></div><div class="renovel-sync-scopes"><label><input class="renovel-sync-scope" type="checkbox" value="projects" checked>完整项目</label><label><input class="renovel-sync-scope" type="checkbox" value="project_templates">工程模板</label><label><input class="renovel-sync-scope" type="checkbox" value="models">模型配置</label></div><div class="renovel-sync-actions"><button class="renovel-sync-button secondary" id="renovel-sync-preview">预览同步</button><button class="renovel-sync-button primary" id="renovel-sync-execute" disabled>确认同步</button><button class="renovel-sync-button ghost" id="renovel-sync-cancel" disabled>取消</button></div><div id="renovel-sync-plan" class="renovel-sync-plan"></div></section>'
      + '<section class="renovel-sync-card renovel-sync-progress-card" id="renovel-sync-progress" aria-live="polite" aria-busy="false" hidden><div class="renovel-sync-card-heading"><div><h2>同步进度</h2><p>任务会持续记录项目、章节、阶段和数据类型；断线后可按事件序号继续查看。</p></div><div class="renovel-sync-actions"><button class="renovel-sync-button ghost" id="renovel-sync-transfer-retry" disabled>重试失败项目</button><button class="renovel-sync-button ghost" id="renovel-sync-transfer-cancel" disabled>取消任务</button></div></div><div class="renovel-sync-progress-meta"><span id="renovel-sync-progress-status" role="status">等待同步</span><strong id="renovel-sync-progress-value">0%</strong><code id="renovel-sync-transfer-id">—</code></div><div class="renovel-sync-progress-track" role="progressbar" aria-label="同步总体进度" aria-valuemin="0" aria-valuemax="100" aria-valuenow="0"><span id="renovel-sync-progress-bar"></span></div><p id="renovel-sync-transfer-summary" class="renovel-sync-progress-summary"></p><div class="renovel-sync-progress-grid"><div><h3>项目与章节</h3><div id="renovel-sync-project-progress"></div></div><div><h3>同步日志</h3><ol id="renovel-sync-transfer-log" class="renovel-sync-transfer-log" role="log" aria-live="polite"></ol><h3>错误</h3><ul id="renovel-sync-transfer-errors" class="renovel-sync-transfer-errors" aria-live="assertive"></ul></div></div></section>'
      + '<section class="renovel-sync-card"><div class="renovel-sync-card-heading"><div><h2>已信任设备</h2><p>点击连接后，手机端确认一次即可建立短期同步授权；地址和端口从首次配对记录自动解析。</p></div></div><div id="renovel-sync-trusted" class="renovel-sync-devices"></div></section>'
      + '</div>';
    bind();
    loadSelectedPeerDevice();
    var direction = document.querySelector("#renovel-sync-direction");
    if (direction) direction.value = defaultDirection();
    renderTransfer();
    void refresh();
    if (!window.__RENOVEL_SYNC_POLL__) window.__RENOVEL_SYNC_POLL__ = window.setInterval(function () {
      if (!routeActive()) return;
      if (!busy) void refresh();
      if (activeTransferId) void pollTransfer();
    }, 1000);
  }

  function bind() {
    document.querySelector("#renovel-sync-start").onclick = function () { void start(); };
    document.querySelector("#renovel-sync-stop").onclick = function () { void stop(); };
    document.querySelector("#renovel-sync-refresh").onclick = function () { void refresh(); };
    document.querySelector("#renovel-sync-pair").onclick = function () { void pair(); };
    document.querySelector("#renovel-sync-preview").onclick = function () { void preview(); };
    document.querySelector("#renovel-sync-execute").onclick = function () { void execute(); };
    document.querySelector("#renovel-sync-cancel").onclick = function () { void cancel(); };
    document.querySelector("#renovel-sync-transfer-cancel").onclick = function () { void cancelTransfer(); };
    document.querySelector("#renovel-sync-transfer-retry").onclick = function () { void retryFailedProjects(); };
  }

  function setBusy(value) {
    busy = value;
    Array.prototype.forEach.call(document.querySelectorAll(".renovel-sync-button"), function (button) { button.disabled = value; });
    Array.prototype.forEach.call(document.querySelectorAll(".renovel-sync-plan-select"), function (checkbox) { checkbox.disabled = value; });
    updateExecuteButton();
    var cancelButton = document.querySelector("#renovel-sync-cancel");
    if (cancelButton) cancelButton.disabled = !value;
  }

  function updateState(next) {
    state = next || {};
    var direction = String(document.querySelector("#renovel-sync-direction") && document.querySelector("#renovel-sync-direction").value || defaultDirection());
    handleConnectionRequests(state);
    var status = document.querySelector("#renovel-sync-status");
    if (!status) return;
    status.textContent = state.listening ? "正在监听" : "未监听";
    status.className = "renovel-sync-status" + (state.listening ? " is-online" : "");
    document.querySelector("#renovel-sync-device").textContent = state.deviceId || "—";
    document.querySelector("#renovel-sync-listener").textContent = state.address && state.port ? state.address + ":" + state.port : "—";
    document.querySelector("#renovel-sync-pairing-code").textContent = state.pairingCode || "—";
    document.querySelector("#renovel-sync-expires").textContent = state.pairingExpiresAt ? new Date(state.pairingExpiresAt * 1000).toLocaleTimeString() : "—";
    var devices = document.querySelector("#renovel-sync-devices");
    var trusted = document.querySelector("#renovel-sync-trusted");
    var trustedDevices = (state.devices || []).filter(function (device) { return device.trusted; });
    if (selectedPeerDeviceId && !trustedDevices.some(function (device) { return device.deviceId === selectedPeerDeviceId; })) {
      selectPeerDevice("");
    }
    if (!selectedPeerDeviceId && trustedDevices.length === 1) {
      selectPeerDevice(trustedDevices[0].deviceId);
    }
    var currentGrant = (state.grants || []).find(function (grant) {
      return (grant.peerDeviceId || grant.peer_device_id) === selectedPeerDeviceId && (grant.direction || grant.syncDirection) === direction && Number(grant.expiresAt || grant.expires_at || 0) > Math.floor(Date.now() / 1000);
    });
    // Keep an already approved grant across state refreshes when the server
    // omits expired/remote grant details from a compact state response.
    if (currentGrant && (currentGrant.grantId || currentGrant.grant_id)) {
      activeGrantId = currentGrant.grantId || currentGrant.grant_id;
      activeGrantExpiresAt = Number(currentGrant.expiresAt || currentGrant.expires_at || 0);
      activeGrantPeerDeviceId = selectedPeerDeviceId;
      activeGrantDirection = direction;
    } else if (!activeGrantId || activeGrantPeerDeviceId !== selectedPeerDeviceId || activeGrantDirection !== direction || (activeGrantExpiresAt && activeGrantExpiresAt <= Math.floor(Date.now() / 1000))) {
      activeGrantId = "";
      activeGrantExpiresAt = 0;
      activeGrantPeerDeviceId = "";
      activeGrantDirection = "";
    }
    var renderDevices = function (list, target, trustedList) {
      target.innerHTML = "";
      (list || []).forEach(function (device) {
        var item = document.createElement("div");
        item.className = "renovel-sync-device" + (trustedList === "trusted" && selectedPeerDeviceId === device.deviceId ? " is-selected" : "");
        item.innerHTML = "<div><strong></strong><span></span></div><div class=\"renovel-sync-device-actions\"><button class=\"renovel-sync-button quiet select\"></button><button class=\"renovel-sync-button quiet revoke\"></button></div>";
        item.querySelector("strong").textContent = device.displayName || device.deviceId || "未知设备";
        item.querySelector("span").textContent = (device.fingerprint || device.deviceId || "") + (device.revokedAt ? " · 已撤销" : "");
        var select = item.querySelector("button.select");
        var revokeButton = item.querySelector("button.revoke");
        if (trustedList === "trusted") {
          select.textContent = "连接";
          select.disabled = busy;
          select.onclick = function () {
            selectPeerDevice(device.deviceId);
            void connect(device);
          };
          var endpoint = device.lastHost && device.lastPort ? device.lastHost + ":" + device.lastPort : "未发现端点";
          item.querySelector("span").textContent = endpoint + (device.fingerprint ? " · " + device.fingerprint : "");
          revokeButton.textContent = "撤销";
          revokeButton.onclick = function () {
            if (selectedPeerDeviceId === device.deviceId) selectPeerDevice("");
            void revoke(device.deviceId);
          };
        } else if (trustedList === "nearby") {
          revokeButton.remove();
          select.textContent = "使用";
          select.onclick = function () {
            var address = document.querySelector("#renovel-sync-address");
            var port = document.querySelector("#renovel-sync-port");
            if (address) address.value = device.host || "";
            if (port) port.value = device.port || "";
            setNotice("已填入 " + (device.displayName || device.deviceId) + "，请输入对端显示的配对码");
          };
        }
        target.appendChild(item);
      });
      if (!target.children.length) target.innerHTML = '<p class="renovel-sync-empty">暂无设备</p>';
    };
    renderDevices(state.nearbyDevices || [], devices, "nearby");
    renderDevices(trustedDevices, trusted, "trusted");
  }

  function refresh() {
    return call("sync_state").then(function (next) {
      updateState(next);
      var current = next && (next.currentTransfer || next.transfer);
      if (current && (current.transferId || current.id)) adoptTransfer(current);
      return activeTransferId ? pollTransfer() : next;
    }).catch(function (error) { setNotice(error.message || String(error), true); });
  }

  function adoptTransfer(payload) {
    var source = transferRecord(payload);
    var transferId = String(source.transferId || source.id || "").trim();
    if (!transferId) return;
    if (activeTransferId !== transferId) {
      activeTransferId = transferId;
      transferEventSeq = 0;
      transferEvents = [];
    }
    transferState = Object.assign({}, transferState || {}, source, { transferId: activeTransferId });
    renderTransfer();
    if (transferTerminal(transferState)) stopTransferPolling();
    else startTransferPolling();
  }

  function stopTransferPolling() {
    if (transferPollTimer) window.clearInterval(transferPollTimer);
    transferPollTimer = null;
  }

  function startTransferPolling() {
    if (!activeTransferId || transferPollTimer) return;
    transferPollTimer = window.setInterval(function () { void pollTransfer(); }, 700);
    void pollTransfer();
  }

  function pollTransfer() {
    if (!activeTransferId || transferPollInFlight) return Promise.resolve();
    transferPollInFlight = true;
    return Promise.all([
      call("sync_transfer_state", { transferId: activeTransferId }),
      call("sync_transfer_events", { transferId: activeTransferId, afterSeq: transferEventSeq }),
    ]).then(function (responses) {
      var next = transferRecord(responses[0]);
      transferState = Object.assign({}, transferState || {}, next, { transferId: activeTransferId });
      var eventPayload = responses[1];
      var rows = eventRows(eventPayload);
      rows.forEach(function (event) {
        var sequence = Number(event && (event.seq ?? event.eventSeq ?? event.event_seq));
        if (Number.isFinite(sequence)) transferEventSeq = Math.max(transferEventSeq, sequence);
        transferEvents.push(event);
      });
      if (eventPayload && typeof eventPayload === "object") {
        var nextSeq = Number(eventPayload.nextSeq ?? eventPayload.next_seq ?? eventPayload.cursor);
        if (Number.isFinite(nextSeq)) transferEventSeq = Math.max(transferEventSeq, nextSeq);
      }
      if (transferEvents.length > 200) transferEvents = transferEvents.slice(-200);
      renderTransfer();
      if (transferTerminal(transferState)) {
        stopTransferPolling();
        setBusy(false);
        setNotice(transferStatus(transferState) === "completed" ? "同步完成，已记录全部项目和章节进度" : "同步任务" + transferLabel(transferStatus(transferState)), transferStatus(transferState) === "failed");
      }
      return transferState;
    }).catch(function (error) {
      setNotice(error.message || String(error), true);
      renderTransfer();
    }).finally(function () { transferPollInFlight = false; });
  }

  function connect(device) {
    var direction = String(document.querySelector("#renovel-sync-direction") && document.querySelector("#renovel-sync-direction").value || defaultDirection());
    activeGrantId = "";
    setBusy(true);
    return call("sync_connect", { peerDeviceId: device.deviceId, direction: direction, scopes: selectedScopes() }).then(function (payload) {
      if (payload && payload.accepted && payload.grantId) {
        activeGrantId = payload.grantId;
        setNotice("已连接：" + (device.displayName || device.deviceId));
      } else {
        setNotice("等待手机确认连接");
      }
      return refresh();
    }).catch(function (error) { setNotice(error.message || String(error), true); }).finally(function () { setBusy(false); });
  }

  function handleConnectionRequests(next) {
    (next.pendingConnectionRequests || []).forEach(function (request) {
      if (handledConnectionRequests[request.requestId]) return;
      handledConnectionRequests[request.requestId] = true;
      var allowed = window.confirm((request.peerDisplayName || "电脑") + " 请求连接同步，是否允许？");
      call("sync_decide_connection", { requestId: request.requestId, accept: allowed }).catch(function (error) { setNotice(error.message || String(error), true); });
    });
  }

  function start() {
    setBusy(true);
    return call("sync_start_discovery").then(function (next) { updateState(next); setNotice("同步监听已启动"); }).catch(function (error) { setNotice(error.message || String(error), true); }).finally(function () { setBusy(false); });
  }

  function stop() {
    setBusy(true);
    return call("sync_stop_discovery").then(function (next) { updateState(next); setNotice("同步监听已停止"); }).catch(function (error) { setNotice(error.message || String(error), true); }).finally(function () { setBusy(false); });
  }

  function pair() {
    var value = values(true);
    if (!value.address || !value.port || !value.code) { setNotice("请填写对端地址、端口和 6 位配对码", true); return Promise.resolve(); }
    setBusy(true);
    return call("sync_pair", value).then(function (payload) {
      // Keep the code visible for an immediate preview. The selected trusted
      // device is persisted as well, so later previews can omit the code.
      if (payload && payload.peer && payload.peer.deviceId) selectPeerDevice(payload.peer.deviceId);
      setNotice("已配对：" + ((payload.peer || {}).displayName || "对端设备"));
      return refresh();
    }).catch(function (error) { setNotice(error.message || String(error), true); }).finally(function () { setBusy(false); });
  }

  function preview() {
    var value = values();
    if (!value.grantId && (!value.address || !value.port) && !value.code) { setNotice("请点击已信任设备的“连接”，或先完成首次配对", true); return Promise.resolve(); }
    if (!value.code && !value.peerDeviceId && !value.grantId) {
      setNotice("请先连接一个已信任设备", true);
      return Promise.resolve();
    }
    setBusy(true);
    return call("sync_preview", value).then(function (payload) {
      plan = payload.plan;
      previewIssues = Array.isArray(payload.issues)
        ? payload.issues
        : (payload.manifest && Array.isArray(payload.manifest.issues) ? payload.manifest.issues : []);
      selectedPlanKeys = Object.create(null);
      renderPlan();
      updateExecuteButton();
      setNotice(previewIssues.length ? "预览已生成，部分项目因数据损坏已跳过，请查看原因" : "预览已生成，请确认同步", Boolean(previewIssues.length));
    }).catch(function (error) { plan = null; previewIssues = []; selectedPlanKeys = Object.create(null); renderPlan(); setNotice(error.message || String(error), true); }).finally(function () { setBusy(false); });
  }

  function execute() {
    if (!plan || busy) return Promise.resolve();
    var items = selectedPlanItems();
    if (!items.length) { setNotice("请至少选择一项同步内容", true); return Promise.resolve(); }
    var value = values();
    setBusy(true);
    var selectedPlan = Object.assign({}, plan, { items: items });
    lastExecuteRequest = Object.assign({}, value, { plan: selectedPlan });
    return call("sync_execute", lastExecuteRequest).then(function (payload) {
      if (payload && (payload.transferId || payload.transfer || payload.status === "running")) {
        adoptTransfer(payload);
        startTransferPolling();
        plan = null;
        previewIssues = [];
        selectedPlanKeys = Object.create(null);
        var asyncPlanNode = document.querySelector("#renovel-sync-plan");
        if (asyncPlanNode) asyncPlanNode.innerHTML = "";
        setNotice("同步任务已启动，正在接收项目和章节进度");
        return payload;
      }
      var report = payload.report || {};
      plan = null;
      previewIssues = [];
      selectedPlanKeys = Object.create(null);
      var planNode = document.querySelector("#renovel-sync-plan");
      if (planNode) planNode.innerHTML = "";
      var projectSummary = (report.projects || []).map(function (item) { return (item.projectName || item.projectId) + " " + (item.chapterCount || 0) + "章/改写" + (item.rewrittenChapterCount || 0); }).join("；");
      setNotice("同步完成：发送 " + (report.sent || 0) + "，接收 " + (report.received || 0) + "，错误 " + ((report.errors || []).length) + (projectSummary ? "。项目：" + projectSummary : ""));
      return refresh();
    }).catch(function (error) { setNotice(error.message || String(error), true); }).finally(function () { setBusy(false); updateExecuteButton(); });
  }

  function cancel() {
    if (activeTransferId && !transferTerminal(transferState || {})) return cancelTransfer();
    return call("sync_cancel").then(function () { plan = null; previewIssues = []; selectedPlanKeys = Object.create(null); renderPlan(); updateExecuteButton(); setNotice("同步已取消"); }).catch(function (error) { setNotice(error.message || String(error), true); });
  }

  function cancelTransfer() {
    if (!activeTransferId) return Promise.resolve();
    return call("sync_transfer_cancel", { transferId: activeTransferId }).then(function (payload) {
      transferState = Object.assign({}, transferState || {}, transferRecord(payload), { status: "cancelled", transferId: activeTransferId });
      stopTransferPolling();
      renderTransfer();
      setNotice("同步任务已取消");
    }).catch(function (error) { setNotice(error.message || String(error), true); });
  }

  function retryFailedProjects() {
    if (!lastExecuteRequest || !transferState || transferStatus(transferState) === "running") return Promise.resolve();
    var failed = failedProjectRows().map(function (row) { return String(row.projectId || row.id || row.projectName || row.name || ""); }).filter(Boolean);
    var originalPlan = lastExecuteRequest.plan || {};
    var originalItems = Array.isArray(originalPlan.items) ? originalPlan.items : [];
    var items = originalItems.filter(function (item) {
      if (!failed.length) return true;
      var id = String(item.projectId || item.entityId || item.id || item.name || "");
      return failed.indexOf(id) >= 0;
    });
    if (!items.length) { setNotice("没有可重试的失败项目", true); return Promise.resolve(); }
    var request = Object.assign({}, lastExecuteRequest, { plan: Object.assign({}, originalPlan, { items: items }) });
    setBusy(true);
    return call("sync_execute", request).then(function (payload) {
      lastExecuteRequest = request;
      if (payload && (payload.transferId || payload.transfer || payload.status === "running")) {
        adoptTransfer(payload);
        startTransferPolling();
        setNotice("失败项目已重新提交");
      } else {
        setNotice("失败项目重试完成");
      }
      return payload;
    }).catch(function (error) { setNotice(error.message || String(error), true); }).finally(function () { setBusy(false); });
  }

  function revoke(deviceId) {
    if (!deviceId || !window.confirm("撤销该设备的信任吗？")) return Promise.resolve();
    return call("sync_revoke_device", { deviceId: deviceId }).then(refresh).catch(function (error) { setNotice(error.message || String(error), true); });
  }

  function installHistoryRouteEvents() {
    ["pushState", "replaceState"].forEach(function (method) {
      var original = window.history[method];
      if (typeof original !== "function" || original.__renovelSyncWrapped) return;
      var wrapped = function () {
        var result = original.apply(this, arguments);
        window.dispatchEvent(new Event("renovel-route-change"));
        return result;
      };
      wrapped.__renovelSyncWrapped = true;
      window.history[method] = wrapped;
    });
  }

  function route() {
    var active = routeActive();
    if (active) {
      showLegacy(false);
      var activeMount = ensureMount();
      activeMount.style.display = "block";
      positionMount();
      if (!mount.dataset.rendered) { mount.dataset.rendered = "1"; render(); }
    } else if (mount) {
      mount.style.display = "none";
      window.__RENOVEL_SHELL_OVERLAY__.hide(mount);
      stopWatchingLayout();
      showLegacy(true);
    }
  }

  window.addEventListener("hashchange", route);
  window.addEventListener("renovel-route-change", route);
  window.addEventListener("resize", positionMount);
  installHistoryRouteEvents();
  normalizeLegacyRoute();
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", route, { once: true });
  else route();
}());
