(function () {
  "use strict";
  var coveredVisibility = new WeakMap();
  var activeMount = null;
  var observedMain = null;
  var observedNavigation = null;
  var resizeObserver = null;

  function watchWebLayout(main, navigation, mount) {
    if (window.parent && window.parent.__TAURI_INTERNALS__ || typeof ResizeObserver !== "function") return;
    activeMount = mount;
    if (observedMain === main && observedNavigation === navigation) return;
    if (!resizeObserver) resizeObserver = new ResizeObserver(function () {
      if (activeMount) position(activeMount);
    });
    resizeObserver.disconnect();
    observedMain = main;
    observedNavigation = navigation;
    resizeObserver.observe(main);
    if (navigation) resizeObserver.observe(navigation);
  }

  function updateShellFocus() {
    var main = document.querySelector(".main-container");
    if (!main) return;
    var covered = Boolean(document.querySelector('[data-renovel-overlay-active="true"]'));
    main.inert = covered;
    if (covered) {
      if (!coveredVisibility.has(main)) coveredVisibility.set(main, main.style.visibility);
      main.style.visibility = "hidden";
    } else if (coveredVisibility.has(main)) {
      main.style.visibility = coveredVisibility.get(main);
      coveredVisibility.delete(main);
    }
  }

  function hide(mount) {
    if (!mount) return;
    if (activeMount === mount) activeMount = null;
    delete mount.dataset.renovelOverlayActive;
    updateShellFocus();
  }

  function position(mount) {
    if (!mount) return false;
    var main = document.querySelector(".main-container");
    if (!main || mount.style.display === "none") {
      hide(mount);
      mount.style.visibility = "hidden";
      return false;
    }
    var rect = main.getBoundingClientRect();
    var navigation = document.querySelector(".sidebar-container");
    // Width transitions continue after the resize event. Follow the actual
    // Web shell geometry until the sidebar settles, not its first-frame bounds.
    watchWebLayout(main, navigation, mount);
    var navBottom = window.innerWidth <= 900 && navigation ? navigation.getBoundingClientRect().bottom : 0;
    var top = Math.max(0, rect.top, navBottom);
    var left = Math.max(0, rect.left);
    mount.style.inset = "auto";
    mount.style.top = top + "px";
    mount.style.left = left + "px";
    mount.style.width = Math.max(0, Math.min(rect.width, window.innerWidth - left)) + "px";
    mount.style.height = Math.max(0, window.innerHeight - top) + "px";
    mount.style.visibility = "visible";
    mount.dataset.renovelOverlayActive = "true";
    updateShellFocus();
    return true;
  }

  window.__RENOVEL_SHELL_OVERLAY__ = { position: position, hide: hide };
}());
