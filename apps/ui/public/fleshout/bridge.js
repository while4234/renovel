(function () {
  "use strict";
  var parentWindow = window.parent;
  var callbacks = new Map();
  var listeners = new Map();
  var nextCallback = 1;
  var nextEvent = 1;

  function bridge() {
    var value = parentWindow.__RENOVEL_FLESHOUT__;
    if (!value || typeof value.invoke !== "function") {
      throw new Error("reNovel FleshOut compatibility bridge is unavailable");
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
    if (message.source !== parentWindow || !message.data || message.data.type !== "renovel:fleshout:event") return;
    dispatch(message.data.event, message.data.payload);
  });
  // FleshOut's drop handler reads the Tauri-specific `file.path` property.
  // Browser File objects do not expose it, so attach a virtual path before
  // the recovered Vue handler sees the event and let the parent bridge finish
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
  // recovered bundle can call it without mutating the host-owned object.
  try {
    Object.defineProperty(window, "__RENOVEL_FLESHOUT_IPC__", {
      configurable: true,
      enumerable: false,
      writable: true,
      value: shim,
    });
  } catch (_) {
    try { window.__RENOVEL_FLESHOUT_IPC__ = shim; } catch (_) {}
  }
  // Tauri may inject its own IPC object after document startup. Keep the
  // recovered bundle pointed at the compatibility adapter for the lifetime of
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
      // IPC object. The private adapter is what the recovered bundle calls.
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
})();
