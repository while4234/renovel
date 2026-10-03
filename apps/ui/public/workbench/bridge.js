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
    return Promise.resolve(bridge().invoke(command, args || {}, options));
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
    var match = String(location.hash || "").match(/#\/(?:progress|manual)\/([^/?]+)/);
    return match ? decodeURIComponent(match[1]) : "";
  }

  function plain(value, fallback) {
    return typeof value === "string" && value ? value : (fallback || "");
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
      prose.parentNode.insertBefore(panel, prose);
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
