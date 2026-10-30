(function markRenovelPlatform() {
  var host = window;
  var userAgent = "";
  var parentWindow = window;

  try {
    userAgent = String(window.navigator && window.navigator.userAgent || "");
  } catch (_error) {
    userAgent = "";
  }

  try {
    if (window.parent && window.parent !== window) {
      parentWindow = window.parent;
      userAgent += " " + String(parentWindow.navigator && parentWindow.navigator.userAgent || "");
    }
  } catch (_error) {
    parentWindow = window;
  }

  var isAndroid = /Android/i.test(userAgent);
  var isNative = false;
  try {
    isNative = Boolean(host.__TAURI_INTERNALS__ || parentWindow.__TAURI_INTERNALS__);
  } catch (_error) {
    isNative = false;
  }

  document.documentElement.dataset.renovelPlatform = isAndroid ? "android" : (isNative ? "windows" : "web");
})();
