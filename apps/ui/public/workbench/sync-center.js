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
  var handledConnectionRequests = Object.create(null);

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
    if (!mount) return;
    var main = document.querySelector(".main-container");
    if (!main) {
      mount.style.visibility = "hidden";
      mount.style.inset = "0";
      mount.style.width = "auto";
      mount.style.height = "auto";
      return false;
    }
    var rect = main.getBoundingClientRect();
    mount.style.inset = "auto";
    mount.style.top = Math.max(0, rect.top) + "px";
    mount.style.left = Math.max(0, rect.left) + "px";
    mount.style.width = Math.max(0, rect.width) + "px";
    mount.style.height = Math.max(0, rect.height) + "px";
    mount.style.visibility = "visible";
    return true;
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

  function values() {
    return {
      address: String(document.querySelector("#renovel-sync-address") && document.querySelector("#renovel-sync-address").value || "").trim(),
      port: Number(document.querySelector("#renovel-sync-port") && document.querySelector("#renovel-sync-port").value || 0),
      code: String(document.querySelector("#renovel-sync-code") && document.querySelector("#renovel-sync-code").value || "").trim(),
      peerDeviceId: selectedPeerDeviceId || undefined,
      direction: String(document.querySelector("#renovel-sync-direction") && document.querySelector("#renovel-sync-direction").value || defaultDirection()),
      scopes: selectedScopes(),
      grantId: activeGrantId || undefined,
    };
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

  function render() {
    var root = ensureMount();
    root.innerHTML = '<div class="renovel-sync-shell">'
      + '<header class="renovel-sync-header"><div><p class="renovel-sync-eyebrow">工作空间 / 同步中心</p><h1>同步中心</h1><p class="renovel-sync-description">在同一 Wi‑Fi 下连接电脑和 Android，选择要发送的内容后再提交。</p></div><div class="renovel-sync-status" id="renovel-sync-status">未连接</div></header>'
      + '<div id="renovel-sync-notice" class="renovel-sync-notice" role="status"></div>'
      + '<section class="renovel-sync-card renovel-sync-connection"><div class="renovel-sync-card-heading"><div><h2>局域网连接</h2><p>打开等待连接后，设备会在本地网络公布临时端口和配对码。</p></div><div class="renovel-sync-actions"><button class="renovel-sync-button primary" id="renovel-sync-start">等待连接</button><button class="renovel-sync-button ghost" id="renovel-sync-stop">停止监听</button></div></div><dl class="renovel-sync-details"><div><dt>设备 ID</dt><dd id="renovel-sync-device">—</dd></div><div><dt>监听地址</dt><dd id="renovel-sync-listener">—</dd></div><div><dt>配对码</dt><dd class="renovel-sync-code" id="renovel-sync-pairing-code">—</dd></div><div><dt>有效期</dt><dd id="renovel-sync-expires">—</dd></div></dl></section>'
      + '<section class="renovel-sync-card"><div class="renovel-sync-card-heading"><div><h2>首次配对 / 重新配对</h2><p>仅首次配对或端点失效时填写地址、端口和 6 位配对码。</p></div><button class="renovel-sync-button ghost" id="renovel-sync-refresh">刷新</button></div><div class="renovel-sync-form"><label>地址<input id="renovel-sync-address" placeholder="例如 192.168.1.20"></label><label>端口<input id="renovel-sync-port" type="number" min="1" max="65535" placeholder="对端监听端口"></label><label>6 位配对码<input id="renovel-sync-code" inputmode="numeric" maxlength="6" placeholder="等待对端显示"></label><button class="renovel-sync-button secondary" id="renovel-sync-pair">配对并信任</button></div><div id="renovel-sync-devices" class="renovel-sync-devices"></div></section>'
      + '<section class="renovel-sync-card"><div class="renovel-sync-card-heading"><div><h2>同步范围</h2><p>项目默认同步；预览只显示当前存在且本端更适合覆盖的项目，可逐项勾选。工程模板和模型配置只有勾选后才会传输。完整项目必须处于停止状态。</p></div></div><div class="renovel-sync-form"><label>方向<select id="renovel-sync-direction"><option value="send_to_peer">发送到对端</option><option value="receive_from_peer">从对端接收</option></select></label></div><div class="renovel-sync-scopes"><label><input class="renovel-sync-scope" type="checkbox" value="projects" checked>完整项目</label><label><input class="renovel-sync-scope" type="checkbox" value="project_templates">工程模板</label><label><input class="renovel-sync-scope" type="checkbox" value="models">模型配置</label></div><div class="renovel-sync-actions"><button class="renovel-sync-button secondary" id="renovel-sync-preview">预览同步</button><button class="renovel-sync-button primary" id="renovel-sync-execute" disabled>确认同步</button><button class="renovel-sync-button ghost" id="renovel-sync-cancel" disabled>取消</button></div><div id="renovel-sync-plan" class="renovel-sync-plan"></div></section>'
      + '<section class="renovel-sync-card"><div class="renovel-sync-card-heading"><div><h2>已信任设备</h2><p>点击连接后，手机端确认一次即可建立短期同步授权；地址和端口从首次配对记录自动解析。</p></div></div><div id="renovel-sync-trusted" class="renovel-sync-devices"></div></section>'
      + '</div>';
    bind();
    loadSelectedPeerDevice();
    var direction = document.querySelector("#renovel-sync-direction");
    if (direction) direction.value = defaultDirection();
    void refresh();
    if (!window.__RENOVEL_SYNC_POLL__) window.__RENOVEL_SYNC_POLL__ = window.setInterval(function () { if (routeActive() && !busy) void refresh(); }, 1000);
  }

  function bind() {
    document.querySelector("#renovel-sync-start").onclick = function () { void start(); };
    document.querySelector("#renovel-sync-stop").onclick = function () { void stop(); };
    document.querySelector("#renovel-sync-refresh").onclick = function () { void refresh(); };
    document.querySelector("#renovel-sync-pair").onclick = function () { void pair(); };
    document.querySelector("#renovel-sync-preview").onclick = function () { void preview(); };
    document.querySelector("#renovel-sync-execute").onclick = function () { void execute(); };
    document.querySelector("#renovel-sync-cancel").onclick = function () { void cancel(); };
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
    var currentGrant = (state.grants || []).find(function (grant) {
      return grant.peerDeviceId === selectedPeerDeviceId && grant.direction === direction && Number(grant.expiresAt || 0) > Math.floor(Date.now() / 1000);
    });
    activeGrantId = currentGrant ? currentGrant.grantId : "";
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
    return call("sync_state").then(updateState).catch(function (error) { setNotice(error.message || String(error), true); });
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
    var value = values();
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
      selectedPlanKeys = Object.create(null);
      renderPlan();
      updateExecuteButton();
      setNotice("预览已生成，请确认同步");
    }).catch(function (error) { plan = null; selectedPlanKeys = Object.create(null); renderPlan(); setNotice(error.message || String(error), true); }).finally(function () { setBusy(false); });
  }

  function execute() {
    if (!plan || busy) return Promise.resolve();
    var items = selectedPlanItems();
    if (!items.length) { setNotice("请至少选择一项同步内容", true); return Promise.resolve(); }
    var value = values();
    setBusy(true);
    var selectedPlan = Object.assign({}, plan, { items: items });
    return call("sync_execute", Object.assign({}, value, { plan: selectedPlan })).then(function (payload) {
      var report = payload.report || {};
      plan = null;
      selectedPlanKeys = Object.create(null);
      var planNode = document.querySelector("#renovel-sync-plan");
      if (planNode) planNode.innerHTML = "";
      var projectSummary = (report.projects || []).map(function (item) { return (item.projectName || item.projectId) + " " + (item.chapterCount || 0) + "章/改写" + (item.rewrittenChapterCount || 0); }).join("；");
      setNotice("同步完成：发送 " + (report.sent || 0) + "，接收 " + (report.received || 0) + "，错误 " + ((report.errors || []).length) + (projectSummary ? "。项目：" + projectSummary : ""));
      return refresh();
    }).catch(function (error) { setNotice(error.message || String(error), true); }).finally(function () { setBusy(false); updateExecuteButton(); });
  }

  function cancel() {
    return call("sync_cancel").then(function () { plan = null; selectedPlanKeys = Object.create(null); renderPlan(); updateExecuteButton(); setNotice("同步已取消"); }).catch(function (error) { setNotice(error.message || String(error), true); });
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
      if (!mount.dataset.rendered) { mount.dataset.rendered = "1"; render(); }
    } else if (mount) {
      mount.style.display = "none";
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
