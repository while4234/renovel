(function () {
  "use strict";
  var parentWindow = window.parent;
  var callbacks = new Map();
  var listeners = new Map();
  var nextCallback = 1;
  var nextEvent = 1;

  function bridge() {
    var value = parentWindow.__RENOVEL_WORKBENCH__;
    if (!value || typeof value.invoke !== "function") {
      throw new Error("reNovel workbench bridge is unavailable");
    }
    return value;
  }

  // The bundled workbench is intentionally kept backward-compatible with
  // older project dialogs.  Newer backend snapshots have two independent
  // model roles, so expose the small role selector here instead of relying on
  // a second generated bundle.  The controls are ordinary DOM elements and
  // are only used to enrich the existing create/update payloads.
  var roleModelCache = null;
  var roleModelLoad = null;

  function roleProjectId() {
    var hash = String(location.hash || "");
    var route = hash + " " + String(location.pathname || "") + " " + String(location.href || "");
    var uuid = route.match(/[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}/i);
    if (uuid) return decodeURIComponent(uuid[0]);
    var match = hash.match(/#\/(?:progress|manual)\/([^/?]+)/);
    return match ? decodeURIComponent(match[1]) : "";
  }

  function roleProjectName() {
    var subtitle = document.querySelector(".ped-subtitle");
    var value = roleText(subtitle);
    var separator = value.lastIndexOf("·");
    return (separator >= 0 ? value.slice(separator + 1) : value).trim();
  }

  function resolveRoleProjectId() {
    var direct = roleProjectId();
    if (direct) return Promise.resolve(direct);
    var name = roleProjectName();
    if (!name) return Promise.resolve("");
    return Promise.resolve(bridge().invoke("list_projects", {})).then(function (response) {
      var projects = response && response.success && response.data && Array.isArray(response.data.projects) ? response.data.projects : [];
      var match = projects.find(function (project) { return String(project && project.name || "").trim() === name; });
      return match && match.id ? String(match.id) : "";
    }).catch(function () { return ""; });
  }

  function roleText(element) {
    return String(element && (element.textContent || "")).replace(/\s+/g, " ").trim();
  }

  function roleModelList() {
    if (roleModelCache) return Promise.resolve(roleModelCache);
    if (roleModelLoad) return roleModelLoad;
    roleModelLoad = Promise.resolve(bridge().invoke("list_ai_models", {})).then(function (response) {
      var models = response && response.success && response.data && Array.isArray(response.data.models) ? response.data.models : [];
      roleModelCache = models;
      return models;
    }).catch(function () { return []; }).finally(function () { roleModelLoad = null; });
    return roleModelLoad;
  }

  function roleSelect(label, className) {
    var wrapper = document.createElement("label");
    wrapper.className = "renovel-model-role-field";
    wrapper.style.cssText = "display:flex;flex-direction:column;gap:6px;margin:12px 0;padding:10px 12px;border:1px solid rgba(148,163,184,.22);border-radius:8px;background:rgba(15,23,42,.22);";
    var title = document.createElement("span");
    title.textContent = label;
    title.style.cssText = "font-size:13px;font-weight:600;color:#dbeafe;";
    var select = document.createElement("select");
    select.className = className;
    select.style.cssText = "min-height:34px;padding:6px 9px;border-radius:6px;border:1px solid rgba(148,163,184,.35);background:#111827;color:#e5e7eb;";
    wrapper.appendChild(title);
    wrapper.appendChild(select);
    return { wrapper: wrapper, select: select };
  }

  function roleCurrentLegacyModel() {
    var candidate = document.querySelector(".ped select, select.ped-select, .select-trigger");
    if (!candidate) return "";
    if (candidate.value) return candidate.value;
    return candidate.getAttribute("data-model-id") || "";
  }

  function roleInsertControls() {
    if (document.querySelector(".renovel-model-role-panel")) return;
    var labels = Array.prototype.slice.call(document.querySelectorAll(".label,.select-label"));
    var modelLabel = labels.find(function (element) { return roleText(element).indexOf("选择 AI 模型") >= 0; });
    if (!modelLabel || !modelLabel.parentNode) return;
    var panel = document.createElement("div");
    panel.className = "renovel-model-role-panel";
    panel.style.cssText = "margin:0 0 12px;padding:12px;border:1px solid rgba(96,165,250,.35);border-radius:10px;background:rgba(30,41,59,.55);";
    var heading = document.createElement("div");
    heading.textContent = "阶段模型（独立配置）";
    heading.style.cssText = "font-size:14px;font-weight:700;color:#bfdbfe;margin-bottom:4px;";
    var hint = document.createElement("div");
    hint.textContent = "总结模型负责总结、场景识别和多场景字数规划；改写模型只负责生成正文。";
    hint.style.cssText = "font-size:12px;line-height:1.5;color:#cbd5e1;margin-bottom:8px;";
    panel.appendChild(heading);
    panel.appendChild(hint);
    var summary = roleSelect("总结模型", "renovel-summary-model");
    var rewrite = roleSelect("改写模型", "renovel-rewrite-model");
    panel.appendChild(summary.wrapper);
    panel.appendChild(rewrite.wrapper);
    modelLabel.parentNode.insertBefore(panel, modelLabel);

    Promise.all([
      roleModelList(),
      resolveRoleProjectId().then(function (projectId) {
        return projectId ? bridge().invoke("get_project_settings", { id: projectId }) : null;
      }),
    ]).then(function (values) {
      var models = values[0] || [];
      var settings = values[1];
      var summaryId = settings && settings.success && settings.data ? settings.data.summaryModelId : "";
      var rewriteId = settings && settings.success && settings.data ? settings.data.rewriteModelId : "";
      var legacy = roleCurrentLegacyModel();
      if (!rewriteId) rewriteId = legacy;
      if (!summaryId) summaryId = rewriteId;
      [summary.select, rewrite.select].forEach(function (select, index) {
        models.forEach(function (model) {
          var option = document.createElement("option");
          option.value = String(model.id || "");
          option.textContent = String(model.name || model.model || model.id || "");
          select.appendChild(option);
        });
        select.value = index === 0 ? summaryId : rewriteId;
      });
      if (!summary.select.value && models[0]) summary.select.value = String(models[0].id || "");
      if (!rewrite.select.value && models[0]) rewrite.select.value = String(models[0].id || "");
    });
  }

  function rolePayload(command, args) {
    if (!args || typeof args !== "object") return args;
    var summary = document.querySelector(".renovel-summary-model");
    var rewrite = document.querySelector(".renovel-rewrite-model");
    if (!summary || !rewrite || !summary.value || !rewrite.value) return args;
    if (command === "update_project" && args.data && typeof args.data === "object") {
      return Object.assign({}, args, { data: Object.assign({}, args.data, { modelId: rewrite.value, summaryModelId: summary.value, rewriteModelId: rewrite.value }) });
    }
    if (command === "create_project" && args.data && typeof args.data === "object") {
      return Object.assign({}, args, { data: Object.assign({}, args.data, { modelId: rewrite.value, summaryModelId: summary.value, rewriteModelId: rewrite.value }) });
    }
    return args;
  }

  function startRoleControls() {
    try {
      var observer = new MutationObserver(function () {
        roleInsertControls();
        transferInsertControls();
        syncInsertNavigation();
      });
      observer.observe(document.documentElement || document.body, { childList: true, subtree: true });
      roleInsertControls();
      transferInsertControls();
      syncInsertNavigation();
    } catch (_) {}
  }

  function transferNativeRuntime() {
    return Boolean(parentWindow.__TAURI_INTERNALS__);
  }

  function transferMessage(response) {
    if (response && response.success) return "";
    return response && response.error && response.error.message ? String(response.error.message) : "配置迁移失败";
  }

  function transferAction(label, command, busyLabel) {
    var button = document.createElement("button");
    button.type = "button";
    button.className = "m-btn ghost renovel-transfer-button";
    button.textContent = label;
    button.addEventListener("click", function () {
      if (button.disabled) return;
      button.disabled = true;
      var previous = button.textContent;
      button.textContent = busyLabel;
      Promise.resolve(bridge().invoke(command, {})).then(function (response) {
        var error = transferMessage(response);
        if (error) throw new Error(error);
        if (command === "export_desktop_bundle") {
          window.alert("配置已导出");
        } else {
          window.alert("配置已导入");
          window.location.reload();
        }
      }).catch(function (error) {
        window.alert(error && error.message ? String(error.message) : "配置迁移失败");
      }).finally(function () {
        button.disabled = false;
        button.textContent = previous;
      });
    });
    return button;
  }

  function transferInsertControls() {
    if (!transferNativeRuntime()) return;
    [".model-management", ".prompt-management"].forEach(function (selector) {
      var root = document.querySelector(selector);
      if (!root || root.querySelector(".renovel-transfer-panel")) return;
      var panel = document.createElement("div");
      panel.className = "renovel-transfer-panel";
      panel.style.cssText = "display:flex;align-items:center;gap:10px;flex-wrap:wrap;padding:0;margin:0 0 20px;border:0;background:transparent;";
      panel.appendChild(transferAction("导入配置", "import_desktop_bundle", "导入中…"));
      panel.appendChild(transferAction("导出配置", "export_desktop_bundle", "导出中…"));
      root.insertBefore(panel, root.firstChild);
    });
  }

  // The legacy workbench owns the original three-item navigation. Keep the
  // synchronization entry beside those items without editing its hashed Vue
  // bundle; sync-center.js owns the route and page contents.
  function syncRefreshNavigationState() {
    var anchor = document.querySelector(".renovel-sync-nav");
    if (!anchor) return;
    var hash = String(window.location.hash || "");
    var active = hash === "#/sync-center" || hash === "#/projects?view=sync";
    if (anchor.classList.contains("active") !== active) anchor.classList.toggle("active", active);
    var ariaCurrent = active ? "page" : "false";
    if (anchor.getAttribute("aria-current") !== ariaCurrent) anchor.setAttribute("aria-current", ariaCurrent);
  }

  function syncInsertNavigation() {
    var menu = document.querySelector(".menu-items");
    if (!menu) return;
    var anchor = menu.querySelector(".renovel-sync-nav");
    if (!anchor) {
      anchor = document.createElement("a");
      anchor.className = "menu-item renovel-sync-nav";
      // The generated Vue router has no standalone sync route. Reuse the
      // existing projects route with a view query so Vue keeps the shell
      // mounted while sync-center.js overlays the main content area.
      anchor.href = "#/projects?view=sync";
      anchor.setAttribute("aria-label", "同步");
      anchor.title = "同步";
      // Keep the same two-part structure as the three bundled navigation
      // entries.  The previous bidirectional glyph looked like a separate action rather
      // than a route; a compact neutral glyph plus the visible label makes
      // this entry read as a regular navigation button on both form factors.
      anchor.innerHTML = '<div class="menu-icon" aria-hidden="true">◎</div><span class="renovel-sync-nav-label">同步</span>';
      menu.appendChild(anchor);
    } else {
      // MutationObserver may find an entry created by an older cached bridge.
      // Repair its label in place without duplicating the navigation item.
      if (anchor.getAttribute("aria-label") !== "同步") anchor.setAttribute("aria-label", "同步");
      if (anchor.title !== "同步") anchor.title = "同步";
      var label = anchor.querySelector(".renovel-sync-nav-label");
      if (!label) {
        label = document.createElement("span");
        label.className = "renovel-sync-nav-label";
        anchor.appendChild(label);
      }
      if (label.textContent !== "同步") label.textContent = "同步";
      var icon = anchor.querySelector(".menu-icon");
      if (icon && icon.textContent !== "◎") icon.textContent = "◎";
    }
    syncRefreshNavigationState();
  }

  window.addEventListener("hashchange", syncRefreshNavigationState);
  window.addEventListener("renovel-route-change", syncRefreshNavigationState);

  function invoke(command, args, options) {
    if (command === "plugin:event|listen") {
      var eventName = args && args.event;
      var callbackId = args && args.handler;
      var eventId = nextEvent++;
      listeners.set(eventId, { event: eventName, callback: callbackId });
      return Promise.resolve(eventId);
    }
    if (command === "plugin:event|unlisten") {
      listeners.delete(args && args.eventId);
      return Promise.resolve(null);
    }
    if (command === "plugin:event|emit" || command === "plugin:event|emit_to") {
      var eventName = args && args.event;
      dispatch(eventName, args && args.payload);
      return Promise.resolve(null);
    }
    if (command === "plugin:dialog|open") {
      return bridge().openFile(false, (args && args.options) || {}).then(function (value) {
        return value;
      });
    }
    if (command === "plugin:dialog|save") {
      return bridge().openFile(true, (args && args.options) || {}).then(function (value) {
        return value;
      });
    }
    if (command === "plugin:fs|read_text_file") {
      var path = args && args.path;
      return bridge().readVirtualFile(String(path));
    }
    if (command === "plugin:fs|write_text_file") {
      return Promise.resolve(bridge().fsWrite(args, options));
    }
    return Promise.resolve(bridge().invoke(command, rolePayload(command, args || {}), options));
  }

  function openIframeFile(options) {
    return new Promise(function (resolve) {
      var input = document.createElement("input");
      input.type = "file";
      input.multiple = Boolean(options && options.multiple);
      input.accept = Array.isArray(options && options.filters) ? ".txt,.json,.epub,.mobi,.azw3" : "";
      input.style.position = "fixed";
      input.style.left = "50%";
      input.style.top = "50%";
      input.style.width = "1px";
      input.style.height = "1px";
      input.style.opacity = "0.01";
      document.body.appendChild(input);
      var cleanup = function () { input.remove(); };
      input.oncancel = function () { cleanup(); resolve(null); };
      input.onchange = function () {
        var selected = Array.prototype.slice.call(input.files || []);
        cleanup();
        if (!selected.length) { resolve(null); return; }
        Promise.all(selected.map(function (file) {
          return file.arrayBuffer().then(function (bytes) {
            var bridgeObject = bridge();
            if (typeof bridgeObject.registerFile !== "function") throw new Error("file registration bridge is unavailable");
            return bridgeObject.registerFile(file.name || "uploaded.txt", new Uint8Array(bytes));
          });
        })).then(function (paths) {
          resolve(options && options.multiple ? paths : paths[0]);
        }).catch(function () { resolve(null); });
      };
      input.click();
    });
  }

  function dispatch(eventName, payload) {
    listeners.forEach(function (entry) {
      if (entry.event !== eventName) return;
      var callback = callbacks.get(entry.callback);
      if (typeof callback === "function") callback({ event: eventName, id: entry.callback, payload: payload });
    });
  }

  function transformCallback(callback, once) {
    var callbackId = nextCallback++;
    callbacks.set(callbackId, callback);
    if (once) {
      var original = callback;
      callbacks.set(callbackId, function (value) {
        callbacks.delete(callbackId);
        return original(value);
      });
    }
    return callbackId;
  }

  window.addEventListener("message", function (message) {
    if (message.source !== parentWindow || !message.data || message.data.type !== "renovel:workbench:event") return;
    dispatch(message.data.event, message.data.payload);
  });
  // The workbench drop handler reads the Tauri-specific `file.path` property.
  // Browser File objects do not expose it, so attach a virtual path before
  // the workbench handler sees the event and let the parent bridge finish
  // reading the bytes asynchronously.
  document.addEventListener("drop", function (event) {
    var files = event.dataTransfer && event.dataTransfer.files;
    if (!files || !files.length) return;
    var bridgeObject;
    try { bridgeObject = bridge(); } catch (_) { return; }
    for (var index = 0; index < files.length; index += 1) {
      var file = files[index];
      if (file && !file.path && typeof bridgeObject.registerPendingFile === "function") {
        try {
          var virtualPath = bridgeObject.registerPendingFile(file.name || "uploaded.txt", file.arrayBuffer());
          Object.defineProperty(file, "path", { configurable: true, value: virtualPath });
        } catch (_) {}
      }
    }
  }, true);
  var shim = {
    invoke: invoke,
    transformCallback: transformCallback,
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
  };
  // The native Tauri IPC object is a non-configurable host property in
  // WebView2. Expose the compatibility adapter under a private name so the
  // workbench bundle can call it without mutating the host-owned object.
  try {
    Object.defineProperty(window, "__RENOVEL_WORKBENCH_IPC__", {
      configurable: true,
      enumerable: false,
      writable: true,
      value: shim,
    });
  } catch (_) {
    try { window.__RENOVEL_WORKBENCH_IPC__ = shim; } catch (_) {}
  }
  // Tauri may inject its own IPC object after document startup. Keep the
  // workbench bundle pointed at the compatibility adapter for the lifetime of
  // the iframe; the real desktop API remains behind the parent bridge.
  function installShim() {
    try {
      var current = window.__TAURI_INTERNALS__;
      var patched = false;
      if (current && current !== shim && typeof current === "object") {
        try { Object.defineProperty(current, "invoke", { configurable: true, writable: true, value: invoke }); patched = current.invoke === invoke; } catch (_) { try { current.invoke = invoke; patched = current.invoke === invoke; } catch (_) {} }
        try { Object.defineProperty(current, "transformCallback", { configurable: true, writable: true, value: transformCallback }); } catch (_) { try { current.transformCallback = transformCallback; } catch (_) {} }
        try { Object.defineProperty(current, "metadata", { configurable: true, writable: true, value: shim.metadata }); } catch (_) { try { current.metadata = shim.metadata; } catch (_) {} }
      }
      if (window.__TAURI_INTERNALS__ !== shim) {
        try {
          Object.defineProperty(window, "__TAURI_INTERNALS__", { value: shim, configurable: true, writable: true });
        } catch (_) {
          try { window.__TAURI_INTERNALS__ = shim; } catch (_) {}
        }
      }
      // Keep the adapter installed even when WebView2 exposes a host-owned
      // IPC object. The private adapter is what the workbench calls.
    } catch (_) {}
  }
  installShim();
  // Lock the global when the host created it as a configurable property. This
  // removes the short startup race in which the native Tauri injector can
  // replace the object between module evaluation and Vue's mounted hooks.
  try {
    Object.defineProperty(window, "__TAURI_INTERNALS__", {
      configurable: false,
      enumerable: true,
      get: function () { return shim; },
      set: function (_) {},
    });
  } catch (_) {
    try {
      var descriptor2 = Object.getOwnPropertyDescriptor(window, "__TAURI_INTERNALS__");
      if (descriptor2 && descriptor2.configurable === false && descriptor2.writable === true) {
        Object.defineProperty(window, "__TAURI_INTERNALS__", { value: shim, writable: false });
      }
    } catch (_) {}
  }
  window.setInterval(installShim, 250);
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", startRoleControls, { once: true });
  else startRoleControls();
  var unregisterListener = function (_event, eventId) { listeners.delete(eventId); };
  try {
    Object.defineProperty(window, "__TAURI_EVENT_PLUGIN_INTERNALS__", {
      configurable: false,
      enumerable: true,
      writable: false,
      value: { unregisterListener: unregisterListener },
    });
  } catch (_) {
    try {
      if (window.__TAURI_EVENT_PLUGIN_INTERNALS__) window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener = unregisterListener;
    } catch (_) {}
  }

  // The original workbench already had a "查看原文" view.  Keep that view
  // and add a small source-bound annotation layer on top of it: the parent
  // bridge owns the immutable chapter coordinates, while this iframe only
  // decorates the paragraphs that those coordinates cover.  This avoids a
  // second frontend and makes a bad coordinate visible before rewrite starts.
  function installSceneAnnotationStyles() {
    if (document.getElementById("renovel-scene-annotation-style")) return;
    var style = document.createElement("style");
    style.id = "renovel-scene-annotation-style";
    style.textContent = [
      ".renovel-scene-annotations{margin:0 0 14px;padding:12px 14px;border:1px solid rgba(88,166,255,.35);border-radius:10px;background:rgba(22,34,51,.72);color:#dbeafe;font-size:12px}",
      ".renovel-scene-annotations-title{display:flex;align-items:center;gap:8px;font-weight:600;color:#93c5fd;margin-bottom:8px}",
      ".renovel-scene-annotations-title span{color:#bfdbfe;font-weight:400}",
      ".renovel-scene-annotation-item{display:flex;gap:8px;align-items:flex-start;padding:6px 0;border-top:1px solid rgba(148,163,184,.16);line-height:1.55}",
      ".renovel-scene-annotation-item:first-of-type{border-top:0}",
      ".renovel-scene-annotation-tag{flex:0 0 auto;color:#60a5fa}",
      ".renovel-scene-annotation-text{color:#cbd5e1;overflow-wrap:anywhere}",
      ".renovel-scene-match{position:relative;border-left:3px solid #60a5fa!important;padding-left:10px!important;background:rgba(37,99,235,.12);border-radius:4px}",
      ".renovel-scene-label{display:inline-block;margin:0 8px 4px 0;padding:1px 6px;border-radius:999px;background:rgba(37,99,235,.28);color:#bfdbfe;font-size:11px;line-height:1.5;vertical-align:middle}",
    ].join("");
    document.head.appendChild(style);
  }

  function currentProjectId() {
    var hash = String(location.hash || "");
    var route = hash + " " + String(location.pathname || "") + " " + String(location.href || "");
    var uuid = route.match(/[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}/i);
    if (uuid) return decodeURIComponent(uuid[0]);
    var match = hash.match(/#\/(?:progress|manual)\/([^/?]+)/);
    return match ? decodeURIComponent(match[1]) : "";
  }

  function plain(value, fallback) {
    return typeof value === "string" && value ? value : (fallback || "");
  }

  // The legacy stage renderer keeps its content wrapper scoped to the
  // generated bundle.  Mark the wrapper that owns the runtime annotation so
  // mobile.css can restore a normal block flow without changing desktop
  // layout or relying on a generated scope hash.
  function markSceneAnnotationFlow(prose) {
    var parent = prose && prose.parentNode;
    if (parent && parent.classList) parent.classList.add("renovel-scene-flow");
    return parent;
  }

  function addSceneAnnotations() {
    var prose = document.querySelector(".prose-content");
    var titleElement = document.querySelector(".chapter-title");
    var projectId = currentProjectId();
    if (!prose || !titleElement || !projectId) return;
    var title = String(titleElement.textContent || "").trim();
    var key = projectId + "|" + title;
    if (prose.getAttribute("data-renovel-scene-key") === key || prose.getAttribute("data-renovel-scene-loading") === "1") return;
    prose.setAttribute("data-renovel-scene-loading", "1");
    installSceneAnnotationStyles();
    var proseParent = markSceneAnnotationFlow(prose);
    if (!proseParent) {
      prose.removeAttribute("data-renovel-scene-loading");
      return;
    }
    // A route transition can reuse the same content wrapper for another
    // chapter. Remove its old panel before loading the new marker set so a
    // stale annotation cannot sit over the new prose on a phone.
    Array.prototype.slice.call(proseParent.querySelectorAll(".renovel-scene-annotations")).forEach(function (panel) {
      if (panel.parentNode === proseParent) panel.parentNode.removeChild(panel);
    });
    bridge().invoke("get_project", { id: projectId }).then(function (response) {
      var data = response && response.success ? response.data || {} : {};
      var chapters = Array.isArray(data.chapters) ? data.chapters : [];
      var chapter = chapters.find(function (item) { return plain(item && item.title) === title; });
      var reason = chapter && chapter.rewriteReason;
      var markers = reason && Array.isArray(reason.markers) ? reason.markers : [];
      if (!markers.length) {
        prose.removeAttribute("data-renovel-scene-loading");
        prose.setAttribute("data-renovel-scene-key", key);
        return;
      }
      var original = plain(chapter.originalContent || chapter.content);
      var paragraphs = Array.prototype.slice.call(prose.querySelectorAll("p"));
      var paragraphRanges = [];
      var cursor = 0;
      paragraphs.forEach(function (paragraph) {
        var value = String(paragraph.textContent || "");
        var start = original.indexOf(value, cursor);
        if (start < 0) start = cursor;
        var end = start + value.length;
        paragraphRanges.push({ element: paragraph, start: start, end: end });
        cursor = end;
      });
      var matched = [];
      markers.forEach(function (marker) {
        var item = marker || {};
        var highlight = plain(item.highlightText || item.highlight && item.highlight.text);
        var quote = plain(item.startQuote || item.source && item.source.startQuote);
        var needle = highlight || quote;
        var start = needle ? original.indexOf(needle) : -1;
        var end = start >= 0 ? start + needle.length : -1;
        if (start >= 0) {
          paragraphRanges.forEach(function (range) {
            if (range.start < end && start < range.end) {
              range.element.classList.add("renovel-scene-match");
              var label = range.element.querySelector(".renovel-scene-label");
              if (!label) {
                label = document.createElement("span");
                label.className = "renovel-scene-label";
                range.element.insertBefore(label, range.element.firstChild);
              }
              var names = label.getAttribute("data-scene-names") ? label.getAttribute("data-scene-names").split("、") : [];
              var name = plain(item.categoryName, "场景识别");
              if (names.indexOf(name) < 0) names.push(name);
              label.setAttribute("data-scene-names", names.join("、"));
              label.textContent = names.join("、");
            }
          });
          matched.push({ marker: item, text: needle });
        }
      });
      var panel = document.createElement("div");
      panel.className = "renovel-scene-annotations";
      var heading = document.createElement("div");
      heading.className = "renovel-scene-annotations-title";
      heading.textContent = "场景识别批注";
      var count = document.createElement("span");
      count.textContent = "已匹配 " + matched.length + "/" + markers.length + " 个场景";
      heading.appendChild(count);
      panel.appendChild(heading);
      markers.forEach(function (marker) {
        var item = marker || {};
        var row = document.createElement("div");
        row.className = "renovel-scene-annotation-item";
        var tag = document.createElement("span");
        tag.className = "renovel-scene-annotation-tag";
        tag.textContent = plain(item.categoryName, "场景识别");
        var text = document.createElement("span");
        text.className = "renovel-scene-annotation-text";
        var snippet = plain(item.highlightText || item.highlight && item.highlight.text || item.startQuote, "未找到可显示的原文片段");
        text.textContent = snippet + (item.reviewRequired ? "（待修复定位）" : "");
        row.appendChild(tag);
        row.appendChild(text);
        panel.appendChild(row);
      });
      proseParent.insertBefore(panel, prose);
      panel.setAttribute("data-renovel-scene-panel", "flow");
      prose.removeAttribute("data-renovel-scene-loading");
      prose.setAttribute("data-renovel-scene-key", key);
    }).catch(function () {
      prose.removeAttribute("data-renovel-scene-loading");
    });
  }

  var annotationTimer = 0;
  function scheduleSceneAnnotations() {
    if (annotationTimer) window.clearTimeout(annotationTimer);
    annotationTimer = window.setTimeout(function () {
      annotationTimer = 0;
      addSceneAnnotations();
    }, 180);
  }
  function startSceneAnnotations() {
    try {
      if (!document.body) return;
      new MutationObserver(scheduleSceneAnnotations).observe(document.body, { childList: true, subtree: true });
      window.addEventListener("hashchange", scheduleSceneAnnotations);
      scheduleSceneAnnotations();
    } catch (_) {}
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", startSceneAnnotations, { once: true });
  else startSceneAnnotations();
})();
