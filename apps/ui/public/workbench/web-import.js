(function () {
  "use strict";
  // Native bundles keep their existing manual import flow and module URLs.
  if (window.parent === window || window.parent.__TAURI_INTERNALS__) return;
  window.__RENOVEL_WEB_IMPORT__ = true;
  var hostBridge = window.parent.__RENOVEL_WORKBENCH__;
  var hostVersionRefreshKey = "renovel-workbench-host-allocation-mode-v1";
  if (hostBridge && hostBridge.allocationModeBridgeVersion !== 1) {
    try {
      if (window.parent.sessionStorage.getItem(hostVersionRefreshKey) !== "1") {
        window.parent.sessionStorage.setItem(hostVersionRefreshKey, "1");
        window.parent.location.reload();
        return;
      }
    } catch (_) {}
  } else if (hostBridge) {
    try { window.parent.sessionStorage.removeItem(hostVersionRefreshKey); } catch (_) {}
  }
  // Legacy chunk names are fixed even when patched. Version the changed web
  // modules so an ordinary refresh also updates previously cached imports.
  var imports = {};
  ["Wizard-DMWAeO_F.js", "project-CxYZdS6r.js", "Progress-DLX7DR-T.js"].forEach(function (name) {
    var path = "/workbench/assets/" + name;
    imports[path] = path + "?web-txt=2.3.8-web1";
  });
  var map = document.createElement("script");
  map.type = "importmap";
  map.textContent = JSON.stringify({ imports: imports });
  document.head.appendChild(map);
})();
