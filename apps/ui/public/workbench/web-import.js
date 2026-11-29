(function () {
  "use strict";
  // Native bundles keep their existing manual import flow and module URLs.
  if (window.parent === window || window.parent.__TAURI_INTERNALS__) return;
  window.__RENOVEL_WEB_IMPORT__ = true;
  // Legacy chunk names are fixed even when patched. Version the changed web
  // modules so an ordinary refresh also updates previously cached imports.
  var imports = {};
  ["Wizard-DMWAeO_F.js", "project-CxYZdS6r.js", "Progress-DLX7DR-T.js"].forEach(function (name) {
    var path = "/workbench/assets/" + name;
    imports[path] = path + (name === "Progress-DLX7DR-T.js" ? "?v=2.0.0" : "?web-txt=20261031-layout-category");
  });
  var map = document.createElement("script");
  map.type = "importmap";
  map.textContent = JSON.stringify({ imports: imports });
  document.head.appendChild(map);
})();
