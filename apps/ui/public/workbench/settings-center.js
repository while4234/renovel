(function () {
  "use strict";

  var SETTINGS_ROUTE = "#/projects?view=settings";
  var LEGACY_SETTINGS_ROUTE = "#/settings";
  var MAX_FILE_BYTES = 10 * 1024 * 1024;
  var ACCEPTED_IMAGE_TYPES = ["image/png", "image/jpeg", "image/webp"];
  var DEFAULT_FOCUS = { x: 0.5, y: 0.5, scale: 1 };
  var mount = null;
  var layoutObserver = null;
  var navigationObserver = null;
  var runtimeUnsubscribe = null;
  var libraryRefreshTimer = null;
  var libraryDirty = false;
  var editorFile = null;
  var editingSkinId = "";
  var focusState = copyFocus(DEFAULT_FOCUS);
  var selectedCustomSkinId = "";
  var editorPreviewUrls = { desktop: "", mobile: "" };
  var libraryPreviewUrls = [];
  var previewTimer = null;
  var previewSequence = 0;
  var librarySequence = 0;
  var operationBusy = false;
  var pendingSubmitAction = "apply";

  function skinRuntime() {
    return window.__RENOVEL_SKIN__ || null;
  }

  function routeActive() {
    var hash = String(window.location.hash || "");
    return hash === SETTINGS_ROUTE || hash === LEGACY_SETTINGS_ROUTE;
  }

  function normalizeLegacyRoute() {
    if (String(window.location.hash || "") !== LEGACY_SETTINGS_ROUTE) return;
    window.history.replaceState(window.history.state, "", SETTINGS_ROUTE);
  }

  function copyFocus(value) {
    value = value || DEFAULT_FOCUS;
    return {
      x: clamp(value.x, 0, 1),
      y: clamp(value.y, 0, 1),
      scale: clamp(value.scale || 1, 1, 4),
    };
  }

  function clamp(value, minimum, maximum) {
    var number = Number(value);
    if (!Number.isFinite(number)) number = minimum;
    return Math.min(maximum, Math.max(minimum, number));
  }

  function navigationRoot() {
    return document.querySelector(".menu-items");
  }

  function insertNavigation() {
    var root = navigationRoot();
    if (!root) return;
    var link = root.querySelector(".renovel-settings-nav");
    if (!link) {
      link = document.createElement("a");
      link.className = "menu-item renovel-settings-nav";
      link.innerHTML = '<div class="menu-icon" aria-hidden="true">⚙</div><span class="renovel-settings-nav-label">设置</span>';
    }
    if (link.getAttribute("href") !== "/workbench/index.html" + SETTINGS_ROUTE) {
      link.setAttribute("href", "/workbench/index.html" + SETTINGS_ROUTE);
    }
    link.setAttribute("aria-label", "应用设置");
    link.title = "应用设置";
    var syncLink = root.querySelector(".renovel-sync-nav");
    if (syncLink) {
      if (link.parentNode !== root || link.nextSibling !== syncLink) root.insertBefore(link, syncLink);
    } else if (link.parentNode !== root) {
      root.appendChild(link);
    }
    var active = routeActive();
    link.classList.toggle("active", active);
    link.setAttribute("aria-current", active ? "page" : "false");
  }

  function positionMount() {
    return window.__RENOVEL_SHELL_OVERLAY__.position(mount);
  }

  function watchLayout() {
    if (layoutObserver || !mount || !document.body) return;
    layoutObserver = new MutationObserver(positionMount);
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
      mount.className = "renovel-settings-center";
      mount.setAttribute("aria-label", "应用设置");
      mount.style.zIndex = "31";
      buildPage(mount);
      bindPage(mount);
    }
    if (mount.parentNode !== document.body) document.body.appendChild(mount);
    window.__RENOVEL_BACKGROUND_CREATION__?.mount(mount.querySelector(".renovel-background-creation"));
    mount.style.position = "fixed";
    mount.style.overflow = "auto";
    watchLayout();
    positionMount();
    ensureRuntimeSubscription();
    return mount;
  }

  function buildPage(page) {
    var web = !window.parent.__TAURI_INTERNALS__;
    page.setAttribute("aria-labelledby", "renovel-settings-title");
    page.innerHTML = [
      '<div class="renovel-settings-shell">',
      '<header class="renovel-settings-header"><div><p class="renovel-settings-eyebrow">工作空间 / 应用设置</p><h1 id="renovel-settings-title">应用设置</h1><p>' + (web ? '管理显示模式和此浏览器的皮肤。网页由服务端统一更新。' : '管理应用更新、显示模式和本机皮肤。图片只保存在当前设备。') + '</p></div><button type="button" class="renovel-settings-close" data-busy-control>返回项目</button></header>',
      web ? '' : '<section class="renovel-settings-card renovel-app-update" aria-label="应用更新"></section>',
      '<section class="renovel-settings-card renovel-update-card renovel-background-creation" aria-label="熄屏后台创作" hidden></section>',
      '<section class="renovel-settings-card renovel-theme-mode-card" aria-labelledby="renovel-theme-mode-title"><div class="renovel-settings-card-heading"><div><h2 id="renovel-theme-mode-title">主题模式</h2><p>跟随系统会根据设备的明暗偏好自动切换。</p></div><div class="renovel-settings-feedback"><span class="renovel-settings-status" role="status" aria-live="polite" aria-atomic="true"></span><span class="renovel-settings-error" role="alert" aria-live="assertive"></span></div></div><div class="renovel-theme-modes" role="group" aria-label="主题模式"><button type="button" class="renovel-mode-button" data-mode="system" data-busy-control>跟随系统</button><button type="button" class="renovel-mode-button" data-mode="light" data-busy-control>日间模式</button><button type="button" class="renovel-mode-button" data-mode="dark" data-busy-control>夜间模式</button><button type="button" class="renovel-mode-button" data-mode="custom" data-busy-control>自定义皮肤</button></div><div class="renovel-custom-picker"><label for="renovel-custom-skin-select"><span>切换到已保存皮肤</span><select id="renovel-custom-skin-select" data-busy-control data-base-disabled="true" disabled><option value="">暂无已保存皮肤</option></select></label><button type="button" class="renovel-custom-apply" data-busy-control data-base-disabled="true" disabled>应用所选皮肤</button></div></section>',
      '<div class="renovel-settings-grid">',
      '<section class="renovel-settings-card renovel-skin-create-card" aria-labelledby="renovel-skin-editor-title"><div class="renovel-settings-card-heading"><div><h2 id="renovel-skin-editor-title">新增自定义皮肤</h2><p>同一焦点会生成 16:9 桌面图和 9:16 手机图。</p></div></div><p class="renovel-editor-mode" hidden></p><form class="renovel-settings-form" novalidate><label class="renovel-upload-field" for="renovel-skin-image"><span class="renovel-upload-title">选择或拖入图片</span><input id="renovel-skin-image" name="image" type="file" accept="image/png,image/jpeg,image/webp" data-busy-control><small class="renovel-upload-filename">PNG、JPEG、WebP，最大 10 MiB</small></label><div class="renovel-skin-previews" aria-label="真实裁剪预览"><div><span>电脑横屏 16:9</span><div class="renovel-skin-preview renovel-skin-preview-desktop" tabindex="0" role="group" aria-label="电脑端裁剪预览，可用方向键移动焦点，加减键缩放"><img alt="电脑端皮肤裁剪预览" draggable="false"></div></div><div><span>手机竖屏 9:16</span><div class="renovel-skin-preview renovel-skin-preview-mobile" tabindex="0" role="group" aria-label="手机端裁剪预览，可用方向键移动焦点，加减键缩放"><img alt="手机端皮肤裁剪预览" draggable="false"></div></div></div><label class="renovel-zoom-field" for="renovel-skin-zoom"><span>焦点缩放 <output class="renovel-skin-zoom-value" for="renovel-skin-zoom">1.00×</output></span><input id="renovel-skin-zoom" class="renovel-skin-zoom" name="scale" type="range" min="1" max="4" step="0.05" value="1" data-busy-control><small class="renovel-skin-focus-hint">拖动预览移动焦点；滚轮、双指或加减键缩放；方向键也可微调。</small></label><section class="renovel-local-preview" aria-labelledby="renovel-local-preview-title" hidden><div class="renovel-local-preview-heading"><strong id="renovel-local-preview-title">本地配色与可读性</strong><span class="renovel-local-tone"></span></div><div class="renovel-palette-swatches" aria-label="图片生成的配色"></div><div class="renovel-readability-preview"><strong>正文阅读预览</strong><p>这段文字用于检查背景、正文、弱化文字和强调色是否清晰。</p><button type="button" tabindex="-1">强调按钮</button></div></section><label for="renovel-skin-name"><span>皮肤名称</span><input id="renovel-skin-name" name="name" type="text" maxlength="60" autocomplete="off" placeholder="例如：海边黄昏" required data-busy-control></label><label for="renovel-skin-description"><span>描述（可选）</span><textarea id="renovel-skin-description" name="description" maxlength="120" rows="2" placeholder="记录这张图片的来源或用途" data-busy-control></textarea></label><div class="renovel-settings-actions"><button type="submit" name="action" value="apply" class="primary renovel-skin-save-apply" data-busy-control>保存并应用</button><button type="submit" name="action" value="save" class="secondary renovel-skin-save-only" data-busy-control>仅保存</button><button type="button" class="secondary renovel-skin-clear" data-busy-control>清空</button></div></form></section>',
      '<section class="renovel-settings-card renovel-library-card" aria-labelledby="renovel-skin-library-title"><div class="renovel-settings-card-heading"><div><h2 id="renovel-skin-library-title">已保存的皮肤</h2><p>皮肤保存在当前设备，可以随时应用、编辑或删除。</p></div><span class="renovel-storage-usage" aria-live="polite"></span></div><div class="renovel-skin-library" aria-live="polite" aria-busy="false"></div></section>',
      '</div>',
      '</div>',
    ].join("");
    window.__RENOVEL_APP_UPDATES__?.mount(page.querySelector(".renovel-app-update"));
  }

  function bindPage(page) {
    var form = page.querySelector(".renovel-settings-form");
    var input = page.querySelector('input[name="image"]');
    var dropField = page.querySelector(".renovel-upload-field");
    var zoom = page.querySelector(".renovel-skin-zoom");
    var nativePicker = window.parent.__RENOVEL_SKIN_PICKER__;
    if (typeof nativePicker === "function") {
      input.hidden = true;
      dropField.removeAttribute("for");
      var chooseImage = document.createElement("button");
      chooseImage.type = "button";
      chooseImage.className = "secondary renovel-upload-select";
      chooseImage.textContent = "从本机选择图片";
      chooseImage.setAttribute("data-busy-control", "");
      dropField.insertBefore(chooseImage, input);
      chooseImage.addEventListener("click", async function (event) {
        event.preventDefault();
        if (operationBusy) return;
        setOperationBusy(page, true, "正在读取系统授权图片…");
        try {
          var file = await nativePicker();
          if (file) await acceptEditorFile(page, file);
          else setFeedback(page, "已取消选择图片");
        } catch (error) {
          setFeedback(page, "", errorMessage(error, "读取图片失败，请重新选择"));
        } finally {
          setOperationBusy(page, false);
        }
      });
    }
    page.querySelector(".renovel-settings-close").addEventListener("click", function () {
      window.location.hash = "#/projects";
    });
    page.querySelectorAll("[data-mode]").forEach(function (button) {
      button.addEventListener("click", function () { void chooseMode(page, button.getAttribute("data-mode")); });
    });
    var customSelect = page.querySelector("#renovel-custom-skin-select");
    customSelect.addEventListener("change", function () { selectedCustomSkinId = customSelect.value; });
    page.querySelector(".renovel-custom-apply").addEventListener("click", function () { void chooseMode(page, "custom"); });
    input.addEventListener("change", function () {
      var file = input.files && input.files[0];
      if (file) void acceptEditorFile(page, file);
    });
    ["dragenter", "dragover"].forEach(function (eventName) {
      dropField.addEventListener(eventName, function (event) {
        event.preventDefault();
        if (!operationBusy) dropField.classList.add("is-dragging");
      });
    });
    ["dragleave", "dragend"].forEach(function (eventName) {
      dropField.addEventListener(eventName, function () { dropField.classList.remove("is-dragging"); });
    });
    dropField.addEventListener("drop", function (event) {
      event.preventDefault();
      dropField.classList.remove("is-dragging");
      if (operationBusy) return;
      var file = event.dataTransfer && event.dataTransfer.files && event.dataTransfer.files[0];
      if (file) void acceptEditorFile(page, file);
    });
    zoom.addEventListener("input", function () {
      updateFocus(page, { scale: zoom.value }, false);
    });
    zoom.addEventListener("change", function () {
      updateFocus(page, { scale: zoom.value }, true);
    });
    page.querySelector(".renovel-skin-clear").addEventListener("click", function () {
      clearEditor(page);
      setFeedback(page, "已清空编辑区");
    });
    page.querySelectorAll('button[type="submit"]').forEach(function (button) {
      button.addEventListener("click", function () { pendingSubmitAction = button.value || "apply"; });
    });
    form.addEventListener("submit", function (event) { void saveEditor(event, page); });
    installPreviewControls(page);
  }

  function setFeedback(page, message, error) {
    if (!page) return;
    var status = page.querySelector(".renovel-settings-status");
    var errorNode = page.querySelector(".renovel-settings-error");
    if (status) status.textContent = error ? "" : String(message || "");
    if (errorNode) errorNode.textContent = error ? String(error) : "";
  }

  function setOperationBusy(page, busy, message) {
    operationBusy = Boolean(busy);
    page.setAttribute("aria-busy", operationBusy ? "true" : "false");
    page.classList.toggle("is-busy", operationBusy);
    page.querySelectorAll("[data-busy-control]").forEach(function (control) {
      control.disabled = operationBusy || control.getAttribute("data-base-disabled") === "true";
    });
    if (message) setFeedback(page, message);
    if (!operationBusy && libraryDirty) scheduleLibraryRefresh();
  }

  function scheduleLibraryRefresh() {
    libraryDirty = true;
    if (operationBusy || !routeActive() || !mount) return;
    clearTimeout(libraryRefreshTimer);
    libraryRefreshTimer = window.setTimeout(function () {
      if (operationBusy || !routeActive() || !mount) return;
      libraryDirty = false;
      void renderLibrary(mount);
    }, 0);
  }

  function setModeButtons(page, selection) {
    selection = selection || { mode: "dark" };
    page.querySelectorAll("[data-mode]").forEach(function (button) {
      var active = button.getAttribute("data-mode") === selection.mode;
      button.classList.toggle("active", active);
      button.setAttribute("aria-pressed", active ? "true" : "false");
    });
  }

  async function chooseMode(page, mode) {
    var api = skinRuntime();
    if (!api || typeof api.setSelection !== "function") {
      setFeedback(page, "", "皮肤运行时尚未加载");
      return;
    }
    var customSelect = page.querySelector("#renovel-custom-skin-select");
    var customSkinId = customSelect ? customSelect.value : selectedCustomSkinId;
    if (mode === "custom" && !customSkinId) {
      setFeedback(page, "", "请先保存或选择一张自定义皮肤");
      if (customSelect) customSelect.focus();
      return;
    }
    setOperationBusy(page, true, mode === "custom" ? "正在应用所选皮肤…" : "正在更新主题模式…");
    try {
      await api.setSelection({ mode: mode, customSkinId: mode === "custom" ? customSkinId : null });
      if (mode === "custom") selectedCustomSkinId = customSkinId;
      await renderLibrary(page);
      setFeedback(page, mode === "custom" ? "已应用所选自定义皮肤" : "主题模式已更新");
    } catch (error) {
      setFeedback(page, "", errorMessage(error, "主题模式更新失败"));
    } finally {
      setOperationBusy(page, false);
    }
  }

  function validateImageFile(file) {
    if (!file || ACCEPTED_IMAGE_TYPES.indexOf(String(file.type || "")) < 0) {
      throw new Error("请选择 PNG、JPEG 或 WebP 图片");
    }
    if (!Number.isFinite(file.size) || file.size < 1) throw new Error("图片文件为空");
    if (file.size > MAX_FILE_BYTES) throw new Error("图片大小不能超过 10 MiB");
  }

  async function acceptEditorFile(page, file) {
    try {
      validateImageFile(file);
    } catch (error) {
      page.querySelector('input[name="image"]').value = "";
      setFeedback(page, "", errorMessage(error, "无法读取图片"));
      return;
    }
    var wasEditing = Boolean(editingSkinId);
    editingSkinId = "";
    editorFile = file;
    focusState = copyFocus(DEFAULT_FOCUS);
    page.querySelector(".renovel-skin-zoom").value = "1";
    page.querySelector(".renovel-skin-zoom-value").textContent = "1.00×";
    page.querySelector(".renovel-upload-filename").textContent = (file.name || "拖入的图片") + " · " + formatBytes(file.size);
    page.querySelector(".renovel-editor-mode").hidden = true;
    page.querySelector("#renovel-skin-editor-title").textContent = "新增自定义皮肤";
    page.querySelector(".renovel-skin-save-apply").textContent = "保存并应用";
    if (wasEditing) {
      page.querySelector('input[name="name"]').value = fileBaseName(file.name);
      page.querySelector('textarea[name="description"]').value = "";
    } else if (!page.querySelector('input[name="name"]').value.trim()) {
      page.querySelector('input[name="name"]').value = fileBaseName(file.name);
    }
    await requestPreview(page, true);
  }

  function fileBaseName(name) {
    return String(name || "未命名皮肤").replace(/\.[^.]+$/, "");
  }

  function updateFocus(page, patch, immediate) {
    focusState = copyFocus({
      x: patch.x === undefined ? focusState.x : patch.x,
      y: patch.y === undefined ? focusState.y : patch.y,
      scale: patch.scale === undefined ? focusState.scale : patch.scale,
    });
    var zoom = page.querySelector(".renovel-skin-zoom");
    var output = page.querySelector(".renovel-skin-zoom-value");
    if (zoom) zoom.value = String(focusState.scale);
    if (output) output.textContent = focusState.scale.toFixed(2) + "×";
    if (editorFile) void requestPreview(page, Boolean(immediate));
  }

  function installPreviewControls(page) {
    page.querySelectorAll(".renovel-skin-preview").forEach(function (preview) {
      var pointers = new Map();
      var pinchStart = null;

      function pointerDistance() {
        var values = Array.from(pointers.values());
        if (values.length < 2) return 0;
        return Math.hypot(values[0].x - values[1].x, values[0].y - values[1].y);
      }

      function beginPinch() {
        var distance = pointerDistance();
        pinchStart = distance > 0 ? { distance: distance, scale: focusState.scale } : null;
      }

      preview.addEventListener("pointerdown", function (event) {
        if (!editorFile || operationBusy) return;
        event.preventDefault();
        try { preview.focus({ preventScroll: true }); } catch (_) { preview.focus(); }
        pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
        try { preview.setPointerCapture(event.pointerId); } catch (_) {}
        preview.classList.add("is-adjusting");
        if (pointers.size === 2) beginPinch();
      });
      preview.addEventListener("pointermove", function (event) {
        var previous = pointers.get(event.pointerId);
        if (!previous || operationBusy) return;
        event.preventDefault();
        pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
        if (pointers.size >= 2) {
          if (!pinchStart) beginPinch();
          var distance = pointerDistance();
          if (pinchStart && distance > 0) updateFocus(page, { scale: pinchStart.scale * distance / pinchStart.distance }, false);
          return;
        }
        var sensitivity = 1 / Math.max(1, focusState.scale);
        updateFocus(page, {
          x: focusState.x - (event.clientX - previous.x) / Math.max(1, preview.clientWidth) * sensitivity,
          y: focusState.y - (event.clientY - previous.y) / Math.max(1, preview.clientHeight) * sensitivity,
        }, false);
      });

      function endPointer(event) {
        pointers.delete(event.pointerId);
        pinchStart = null;
        if (pointers.size < 1) preview.classList.remove("is-adjusting");
      }

      preview.addEventListener("pointerup", endPointer);
      preview.addEventListener("pointercancel", endPointer);
      preview.addEventListener("lostpointercapture", endPointer);
      preview.addEventListener("wheel", function (event) {
        if (!editorFile || operationBusy) return;
        event.preventDefault();
        updateFocus(page, { scale: focusState.scale + (event.deltaY < 0 ? 0.1 : -0.1) }, false);
      }, { passive: false });
      preview.addEventListener("keydown", function (event) {
        if (!editorFile || operationBusy) return;
        var step = event.shiftKey ? 0.08 : 0.025;
        var patch = null;
        if (event.key === "ArrowLeft") patch = { x: focusState.x - step };
        else if (event.key === "ArrowRight") patch = { x: focusState.x + step };
        else if (event.key === "ArrowUp") patch = { y: focusState.y - step };
        else if (event.key === "ArrowDown") patch = { y: focusState.y + step };
        else if (["+", "=", "Add"].indexOf(event.key) >= 0) patch = { scale: focusState.scale + 0.1 };
        else if (["-", "_", "Subtract"].indexOf(event.key) >= 0) patch = { scale: focusState.scale - 0.1 };
        else if (event.key === "0") patch = copyFocus(DEFAULT_FOCUS);
        if (!patch) return;
        event.preventDefault();
        updateFocus(page, patch, false);
      });
    });
  }

  function requestPreview(page, immediate) {
    clearTimeout(previewTimer);
    var sequence = ++previewSequence;
    if (!editorFile) return Promise.resolve();
    if (immediate) return generatePreview(page, sequence);
    previewTimer = setTimeout(function () { void generatePreview(page, sequence); }, 90);
    return Promise.resolve();
  }

  async function generatePreview(page, sequence) {
    var api = skinRuntime();
    var previewRegion = page.querySelector(".renovel-skin-previews");
    if (!api || typeof api.preview !== "function") {
      if (sequence === previewSequence) setFeedback(page, "", "皮肤预览运行时尚未加载");
      return;
    }
    previewRegion.setAttribute("aria-busy", "true");
    setFeedback(page, "正在生成真实裁剪与本地配色预览…");
    try {
      var result = await api.preview(editorFile, copyFocus(focusState));
      if (sequence !== previewSequence || !routeActive()) return;
      var desktop = previewBlob(result, "desktop");
      var mobile = previewBlob(result, "mobile");
      if (!desktop || !mobile) throw new Error("皮肤预览未返回桌面和手机图片");
      focusState = copyFocus(result && result.focus ? result.focus : focusState);
      replaceEditorPreviewUrls(page, desktop, mobile);
      renderPalettePreview(page, result && result.tokens, result && result.tone, result && result.readability);
      var zoom = page.querySelector(".renovel-skin-zoom");
      zoom.value = String(focusState.scale);
      page.querySelector(".renovel-skin-zoom-value").textContent = focusState.scale.toFixed(2) + "×";
      setFeedback(page, "真实裁剪与配色预览已更新");
    } catch (error) {
      if (sequence === previewSequence) setFeedback(page, "", errorMessage(error, "生成皮肤预览失败"));
    } finally {
      if (sequence === previewSequence) previewRegion.setAttribute("aria-busy", "false");
    }
  }

  function previewBlob(result, target) {
    if (!result) return null;
    var value = result[target] || (result.assets && result.assets[target]);
    return value && typeof value.size === "number" ? value : null;
  }

  function replaceEditorPreviewUrls(page, desktopBlob, mobileBlob) {
    var next = {
      desktop: URL.createObjectURL(desktopBlob),
      mobile: URL.createObjectURL(mobileBlob),
    };
    revokeEditorPreviewUrls();
    editorPreviewUrls = next;
    setPreviewImage(page.querySelector(".renovel-skin-preview-desktop"), next.desktop);
    setPreviewImage(page.querySelector(".renovel-skin-preview-mobile"), next.mobile);
  }

  function setPreviewImage(container, url) {
    if (!container) return;
    var image = container.querySelector("img");
    if (image) image.src = url || "";
    container.classList.toggle("has-image", Boolean(url));
  }

  function revokeEditorPreviewUrls() {
    [editorPreviewUrls.desktop, editorPreviewUrls.mobile].forEach(revokeUrl);
    editorPreviewUrls = { desktop: "", mobile: "" };
  }

  function revokeLibraryPreviewUrls() {
    libraryPreviewUrls.forEach(revokeUrl);
    libraryPreviewUrls = [];
  }

  function revokeUrl(url) {
    if (!url) return;
    try { URL.revokeObjectURL(url); } catch (_) {}
  }

  function renderPalettePreview(page, tokens, tone, readability) {
    var region = page.querySelector(".renovel-local-preview");
    if (!tokens || !region) {
      if (region) region.hidden = true;
      return;
    }
    region.hidden = false;
    page.querySelector(".renovel-local-tone").textContent = tone === "light" ? "明亮配色" : "深色配色";
    var palette = [
      ["背景", tokens.background],
      ["卡片", tokens.surface],
      ["正文", tokens.text],
      ["弱化", tokens.textSecondary],
      ["强调", tokens.accent],
    ];
    var swatches = page.querySelector(".renovel-palette-swatches");
    swatches.innerHTML = "";
    palette.forEach(function (item) {
      var swatch = document.createElement("span");
      swatch.className = "renovel-palette-swatch";
      swatch.style.setProperty("--swatch-color", item[1] || "var(--surface-1)");
      swatch.title = item[0] + " " + String(item[1] || "");
      swatch.innerHTML = '<i aria-hidden="true"></i><small></small>';
      swatch.querySelector("small").textContent = item[0];
      swatches.appendChild(swatch);
    });
    var readabilitySample = page.querySelector(".renovel-readability-preview");
    readabilitySample.style.setProperty("--preview-background", tokens.background || "var(--bg-base)");
    readabilitySample.style.setProperty("--preview-surface", tokens.surface || "var(--surface-0)");
    readabilitySample.style.setProperty("--preview-text", tokens.text || "var(--text-primary)");
    readabilitySample.style.setProperty("--preview-muted", tokens.textSecondary || "var(--text-secondary)");
    readabilitySample.style.setProperty("--preview-accent", tokens.accent || "var(--accent-primary)");
    readabilitySample.style.setProperty("--preview-contrast", tokens.accentContrast || "var(--accent-contrast)");
    renderContrastResults(region, readability);
  }

  function renderContrastResults(region, readability) {
    var results = region.querySelector(".renovel-contrast-results");
    if (!results) {
      results = document.createElement("div");
      results.className = "renovel-contrast-results";
      results.setAttribute("aria-label", "文字对比度检查");
      region.insertBefore(results, region.querySelector(".renovel-readability-preview"));
    }
    var checks = readabilityChecks(readability);
    results.innerHTML = "";
    results.hidden = !checks.length;
    if (readability && typeof readability.passed === "boolean") {
      var summary = document.createElement("div");
      summary.className = "renovel-contrast-summary";
      var summaryLabel = document.createElement("strong");
      summaryLabel.textContent = "WCAG AA 正常文字";
      var summaryState = document.createElement("em");
      summaryState.className = readability.passed ? "is-pass" : "is-fail";
      summaryState.textContent = readability.passed ? "全部达标" : "存在未达标项";
      summary.appendChild(summaryLabel);
      summary.appendChild(summaryState);
      results.appendChild(summary);
    }
    checks.forEach(function (check, index) {
      var ratio = Number(check && (check.ratio === undefined ? check.value : check.ratio));
      if (!Number.isFinite(ratio)) return;
      var minimum = Number(check.minimum === undefined ? check.threshold : check.minimum);
      var passed = check.pass;
      if (passed === undefined) passed = check.passes;
      var row = document.createElement("div");
      row.className = "renovel-contrast-row";
      var label = document.createElement("span");
      label.textContent = String(check.label || check.name || check.key || "对比度 " + (index + 1));
      var value = document.createElement("strong");
      value.textContent = ratio.toFixed(2) + ":1";
      var target = document.createElement("small");
      target.textContent = Number.isFinite(minimum) ? "目标 ≥ " + minimum.toFixed(1) + ":1" : "运行时检测";
      var state = document.createElement("em");
      state.className = passed === true ? "is-pass" : passed === false ? "is-fail" : "is-unknown";
      state.textContent = passed === true ? "达标" : passed === false ? "未达标" : "待确认";
      row.appendChild(label);
      row.appendChild(value);
      row.appendChild(target);
      row.appendChild(state);
      results.appendChild(row);
    });
    results.hidden = !results.childElementCount;
  }

  function readabilityChecks(readability) {
    if (Array.isArray(readability)) return readability;
    if (!readability || typeof readability !== "object") return [];
    if ([readability.text, readability.secondary, readability.accent].every(Number.isFinite)) {
      return [
        { key: "text", label: "正文 / 卡片", ratio: readability.text, minimum: 4.5, pass: readability.text >= 4.5 },
        { key: "secondary", label: "次要文字 / 卡片", ratio: readability.secondary, minimum: 4.5, pass: readability.secondary >= 4.5 },
        { key: "accent", label: "按钮文字 / 强调色", ratio: readability.accent, minimum: 4.5, pass: readability.accent >= 4.5 },
      ];
    }
    if (Array.isArray(readability.checks)) return readability.checks;
    return Object.keys(readability).map(function (key) {
      var value = readability[key];
      if (typeof value === "number") return { key: key, label: key, ratio: value };
      if (!value || typeof value !== "object") return null;
      return Object.assign({ key: key, label: value.label || key }, value);
    }).filter(Boolean);
  }

  function clearEditor(page) {
    clearTimeout(previewTimer);
    previewSequence += 1;
    editorFile = null;
    editingSkinId = "";
    focusState = copyFocus(DEFAULT_FOCUS);
    pendingSubmitAction = "apply";
    page.querySelector(".renovel-settings-form").reset();
    page.querySelector(".renovel-skin-zoom").value = "1";
    page.querySelector(".renovel-skin-zoom-value").textContent = "1.00×";
    page.querySelector(".renovel-upload-filename").textContent = "PNG、JPEG、WebP，最大 10 MiB";
    page.querySelector(".renovel-editor-mode").hidden = true;
    page.querySelector("#renovel-skin-editor-title").textContent = "新增自定义皮肤";
    page.querySelector(".renovel-skin-save-apply").textContent = "保存并应用";
    revokeEditorPreviewUrls();
    setPreviewImage(page.querySelector(".renovel-skin-preview-desktop"), "");
    setPreviewImage(page.querySelector(".renovel-skin-preview-mobile"), "");
    page.querySelector(".renovel-local-preview").hidden = true;
    page.querySelector(".renovel-skin-previews").setAttribute("aria-busy", "false");
  }

  async function saveEditor(event, page) {
    event.preventDefault();
    if (operationBusy) return;
    var form = page.querySelector(".renovel-settings-form");
    var name = form.elements.name.value.trim();
    if (!editorFile) {
      setFeedback(page, "", "请先选择图片");
      page.querySelector('input[name="image"]').focus();
      return;
    }
    if (!name) {
      setFeedback(page, "", "请填写皮肤名称");
      form.elements.name.focus();
      return;
    }
    var api = skinRuntime();
    if (!api || typeof api.createSkin !== "function") {
      setFeedback(page, "", "皮肤运行时尚未加载");
      return;
    }
    var submitter = event.submitter;
    var action = submitter && submitter.value ? submitter.value : pendingSubmitAction;
    var applyAfterSave = action !== "save";
    var skinId = editingSkinId;
    setOperationBusy(page, true, skinId ? "正在更新皮肤…" : "正在保存皮肤…");
    try {
      if (skinId) {
        if (typeof api.updateSkin !== "function") throw new Error("当前运行时不支持编辑皮肤");
        await api.updateSkin(skinId, { name: name, description: form.elements.description.value, focus: copyFocus(focusState) });
        if (applyAfterSave) await api.setSelection({ mode: "custom", customSkinId: skinId });
      } else {
        var created = await api.createSkin(editorFile, {
          name: name,
          description: form.elements.description.value,
          focus: copyFocus(focusState),
          applyAfterCreate: applyAfterSave,
        });
        if (created && created.id) selectedCustomSkinId = created.id;
      }
      clearEditor(page);
      await renderLibrary(page);
      setFeedback(page, applyAfterSave ? "皮肤已保存并应用" : "皮肤已保存，可在列表中随时应用");
    } catch (error) {
      setFeedback(page, "", await storageAwareError(error, skinId ? "更新皮肤失败" : "保存皮肤失败"));
    } finally {
      setOperationBusy(page, false);
    }
  }

  async function loadSkinForEditing(page, skin) {
    var api = skinRuntime();
    if (!api || typeof api.readAsset !== "function") return;
    setOperationBusy(page, true, "正在读取「" + skin.name + "」…");
    try {
      var blob = await api.readAsset(skin.id, "original");
      var extension = blob.type === "image/png" ? ".png" : blob.type === "image/jpeg" ? ".jpg" : ".webp";
      try {
        editorFile = new File([blob], skin.name + extension, { type: blob.type || "image/webp" });
      } catch (_) {
        editorFile = blob;
      }
      editingSkinId = skin.id;
      selectedCustomSkinId = skin.id;
      focusState = copyFocus(skin.focus);
      var form = page.querySelector(".renovel-settings-form");
      form.elements.name.value = skin.name || "";
      form.elements.description.value = skin.description || "";
      form.elements.scale.value = String(focusState.scale);
      page.querySelector(".renovel-skin-zoom-value").textContent = focusState.scale.toFixed(2) + "×";
      page.querySelector(".renovel-upload-filename").textContent = "正在编辑已保存的原图 · " + formatBytes(blob.size);
      var editingNote = page.querySelector(".renovel-editor-mode");
      editingNote.hidden = false;
      editingNote.textContent = "正在编辑「" + skin.name + "」。选择新图片会改为新建皮肤。";
      page.querySelector("#renovel-skin-editor-title").textContent = "编辑自定义皮肤";
      page.querySelector(".renovel-skin-save-apply").textContent = "更新并应用";
      setOperationBusy(page, false);
      await requestPreview(page, true);
      page.querySelector(".renovel-skin-create-card").scrollIntoView({ behavior: "smooth", block: "start" });
    } catch (error) {
      setFeedback(page, "", errorMessage(error, "读取皮肤失败"));
      setOperationBusy(page, false);
    }
  }

  async function renderLibrary(page) {
    var api = skinRuntime();
    var library = page.querySelector(".renovel-skin-library");
    if (!api || typeof api.listSkins !== "function" || typeof api.getSelection !== "function") {
      library.innerHTML = '<p class="renovel-settings-empty">皮肤运行时尚未加载。</p>';
      return;
    }
    var sequence = ++librarySequence;
    library.setAttribute("aria-busy", "true");
    try {
      var values = await Promise.all([api.getSelection(), api.listSkins()]);
      if (sequence !== librarySequence || !page.isConnected) return;
      var selection = values[0] || { mode: "dark", customSkinId: null };
      var records = Array.isArray(values[1]) ? values[1] : [];
      setModeButtons(page, selection);
      renderCustomPicker(page, records, selection);
      revokeLibraryPreviewUrls();
      library.innerHTML = "";
      if (!records.length) {
        library.innerHTML = '<p class="renovel-settings-empty">还没有可用皮肤。</p>';
        return;
      }
      records.forEach(function (skin) { appendLibrarySkin(page, library, skin, selection, sequence); });
      void updateStorageUsage(page);
    } catch (error) {
      if (sequence === librarySequence) {
        library.innerHTML = '<p class="renovel-settings-empty">读取皮肤失败，请稍后重试。</p>';
        setFeedback(page, "", errorMessage(error, "读取皮肤失败"));
      }
    } finally {
      if (sequence === librarySequence) library.setAttribute("aria-busy", "false");
    }
  }

  function renderCustomPicker(page, records, selection) {
    var picker = page.querySelector("#renovel-custom-skin-select");
    var applyButton = page.querySelector(".renovel-custom-apply");
    var custom = records.filter(function (skin) { return !skin.builtin; });
    var availableIds = custom.map(function (skin) { return skin.id; });
    if (selection.mode === "custom" && selection.customSkinId) selectedCustomSkinId = selection.customSkinId;
    if (availableIds.indexOf(selectedCustomSkinId) < 0) selectedCustomSkinId = availableIds[0] || "";
    picker.innerHTML = "";
    if (!custom.length) {
      var empty = document.createElement("option");
      empty.value = "";
      empty.textContent = "暂无已保存皮肤";
      picker.appendChild(empty);
    } else {
      custom.forEach(function (skin) {
        var option = document.createElement("option");
        option.value = skin.id;
        option.textContent = skin.name;
        picker.appendChild(option);
      });
      picker.value = selectedCustomSkinId;
    }
    picker.setAttribute("data-base-disabled", custom.length ? "false" : "true");
    picker.disabled = operationBusy || !custom.length;
    applyButton.setAttribute("data-base-disabled", custom.length ? "false" : "true");
    applyButton.disabled = operationBusy || !custom.length;
  }

  function appendLibrarySkin(page, library, skin, selection, sequence) {
    var api = skinRuntime();
    var active = (selection.mode === "custom" && selection.customSkinId === skin.id)
      || (selection.mode === "dark" && skin.id === "builtin-dark")
      || (selection.mode === "light" && skin.id === "builtin-light");
    var row = document.createElement("article");
    row.className = "renovel-skin-library-item";
    if (active) row.classList.add("is-active");
    var previews = document.createElement("div");
    previews.className = "renovel-skin-library-previews";
    previews.setAttribute("role", "group");
    previews.setAttribute("aria-label", skin.name + " 皮肤预览");
    var desktopPreview = document.createElement("div");
    desktopPreview.className = "renovel-skin-library-preview is-desktop";
    desktopPreview.setAttribute("role", "img");
    desktopPreview.setAttribute("aria-label", skin.builtin ? skin.name + " 配色预览" : skin.name + " 电脑横屏 16:9 预览");
    applySkinPreviewTokens(desktopPreview, skin.tokens || {});
    previews.appendChild(desktopPreview);
    var mobilePreview = null;
    if (!skin.builtin) {
      mobilePreview = document.createElement("div");
      mobilePreview.className = "renovel-skin-library-preview is-mobile";
      mobilePreview.setAttribute("role", "img");
      mobilePreview.setAttribute("aria-label", skin.name + " 手机竖屏 9:16 预览");
      applySkinPreviewTokens(mobilePreview, skin.tokens || {});
      previews.appendChild(mobilePreview);
    }
    var copy = document.createElement("div");
    copy.className = "renovel-skin-library-copy";
    var heading = document.createElement("strong");
    heading.textContent = skin.name || "未命名皮肤";
    var description = document.createElement("small");
    description.textContent = skin.description || (skin.builtin ? "内置主题" : "本地图片皮肤");
    copy.appendChild(heading);
    copy.appendChild(description);
    var actions = document.createElement("div");
    actions.className = "renovel-skin-actions";
    var useButton = actionButton(active ? "已应用" : "应用", "renovel-skin-use");
    useButton.setAttribute("data-base-disabled", active ? "true" : "false");
    useButton.disabled = active || operationBusy;
    useButton.addEventListener("click", function () { void applyLibrarySkin(page, skin); });
    actions.appendChild(useButton);
    if (!skin.builtin) {
      var editButton = actionButton("编辑", "renovel-skin-edit");
      editButton.addEventListener("click", function () { void loadSkinForEditing(page, skin); });
      actions.appendChild(editButton);
      actions.appendChild(deleteButton(page, skin, selection));
    }
    row.appendChild(previews);
    row.appendChild(copy);
    row.appendChild(actions);
    library.appendChild(row);
    if (!skin.builtin && api && typeof api.readAsset === "function") {
      loadLibraryPreview(api, skin, "desktop", desktopPreview, sequence);
      loadLibraryPreview(api, skin, "mobile", mobilePreview, sequence);
    } else {
      desktopPreview.classList.add("has-palette");
    }
  }

  function loadLibraryPreview(api, skin, target, preview, sequence) {
    if (!preview) return;
    api.readAsset(skin.id, target).then(function (blob) {
      if (sequence !== librarySequence || !preview.isConnected) return;
      var url = URL.createObjectURL(blob);
      libraryPreviewUrls.push(url);
      preview.style.backgroundImage = 'url("' + url + '")';
      preview.classList.add("has-image");
    }).catch(function () {
      if (sequence === librarySequence && preview.isConnected) preview.classList.add("has-palette");
    });
  }

  function applySkinPreviewTokens(node, tokens) {
    node.style.setProperty("--skin-card-background", tokens.background || "var(--bg-base)");
    node.style.setProperty("--skin-card-surface", tokens.surface || "var(--surface-0)");
    node.style.setProperty("--skin-card-accent", tokens.accent || "var(--accent-primary)");
  }

  function actionButton(label, className) {
    var button = document.createElement("button");
    button.type = "button";
    button.className = "renovel-skin-action " + className;
    button.textContent = label;
    button.setAttribute("data-busy-control", "");
    button.disabled = operationBusy;
    return button;
  }

  function deleteButton(page, skin, selection) {
    var button = actionButton("删除", "renovel-skin-delete danger");
    var armed = false;
    var resetTimer = null;
    button.addEventListener("click", function () {
      if (!armed) {
        armed = true;
        button.textContent = "再次点击删除";
        button.classList.add("is-confirming");
        button.setAttribute("aria-label", "再次点击确认删除「" + skin.name + "」");
        setFeedback(page, "请再次点击删除以确认移除「" + skin.name + "」");
        clearTimeout(resetTimer);
        resetTimer = setTimeout(function () {
          armed = false;
          button.textContent = "删除";
          button.classList.remove("is-confirming");
          button.removeAttribute("aria-label");
        }, 5000);
        return;
      }
      clearTimeout(resetTimer);
      void removeLibrarySkin(page, skin, selection);
    });
    return button;
  }

  async function applyLibrarySkin(page, skin) {
    var api = skinRuntime();
    if (!api) return;
    setOperationBusy(page, true, "正在应用「" + skin.name + "」…");
    try {
      var mode = skin.builtin ? (skin.id === "builtin-light" ? "light" : "dark") : "custom";
      await api.setSelection({ mode: mode, customSkinId: skin.builtin ? null : skin.id });
      if (!skin.builtin) selectedCustomSkinId = skin.id;
      await renderLibrary(page);
      setFeedback(page, "已应用「" + skin.name + "」");
    } catch (error) {
      setFeedback(page, "", errorMessage(error, "应用皮肤失败"));
    } finally {
      setOperationBusy(page, false);
    }
  }

  async function removeLibrarySkin(page, skin, selection) {
    var api = skinRuntime();
    if (!api || typeof api.deleteSkin !== "function") return;
    var wasActive = selection.mode === "custom" && selection.customSkinId === skin.id;
    setOperationBusy(page, true, "正在删除「" + skin.name + "」…");
    try {
      await api.deleteSkin(skin.id);
      var current = await api.getSelection();
      if (current && current.mode === "custom" && current.customSkinId === skin.id) {
        await api.setSelection({ mode: "dark", customSkinId: null });
      }
      if (editingSkinId === skin.id) clearEditor(page);
      if (selectedCustomSkinId === skin.id) selectedCustomSkinId = "";
      await renderLibrary(page);
      setFeedback(page, wasActive ? "皮肤已删除，已切回夜间模式" : "皮肤已删除");
    } catch (error) {
      setFeedback(page, "", errorMessage(error, "删除皮肤失败"));
    } finally {
      setOperationBusy(page, false);
    }
  }

  function errorMessage(error, fallback) {
    var message = String(error && error.message || "").replace(/[\u0000-\u001f]/g, " ").trim();
    if (/NotReadableError|permission|file could not be read/i.test(message)) return "读取图片失败，请重新选择一张已下载到本机的图片";
    if (/[\u4e00-\u9fff]/.test(message)) return message.slice(0, 180);
    return fallback;
  }

  function isQuotaError(error) {
    var name = String(error && error.name || "").toLowerCase();
    var message = String(error && error.message || "").toLowerCase();
    return name.indexOf("quota") >= 0 || message.indexOf("quota") >= 0 || message.indexOf("存储") >= 0 && message.indexOf("不足") >= 0;
  }

  async function storageAwareError(error, fallback) {
    if (!isQuotaError(error)) return errorMessage(error, fallback);
    var detail = await storageEstimateText();
    return "设备存储空间不足" + (detail ? "（" + detail + "）" : "") + "。请删除不用的已保存皮肤后重试。";
  }

  async function storageEstimateText() {
    if (!navigator.storage || typeof navigator.storage.estimate !== "function") return "";
    try {
      var estimate = await navigator.storage.estimate();
      if (!Number.isFinite(estimate.usage) || !Number.isFinite(estimate.quota)) return "";
      return "已用 " + formatBytes(estimate.usage) + " / 可用配额 " + formatBytes(estimate.quota);
    } catch (_) {
      return "";
    }
  }

  async function updateStorageUsage(page) {
    var node = page.querySelector(".renovel-storage-usage");
    if (!node) return;
    var text = await storageEstimateText();
    if (page.isConnected) node.textContent = text || "皮肤存储仅限当前设备";
  }

  function formatBytes(value) {
    var bytes = Number(value);
    if (!Number.isFinite(bytes) || bytes < 0) return "未知大小";
    if (bytes < 1024) return Math.round(bytes) + " B";
    if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(bytes < 10240 ? 1 : 0) + " KiB";
    if (bytes < 1024 * 1024 * 1024) return (bytes / (1024 * 1024)).toFixed(bytes < 10 * 1024 * 1024 ? 1 : 0) + " MiB";
    return (bytes / (1024 * 1024 * 1024)).toFixed(1) + " GiB";
  }

  function ensureRuntimeSubscription() {
    if (runtimeUnsubscribe) return;
    var api = skinRuntime();
    if (!api || typeof api.subscribe !== "function") return;
    runtimeUnsubscribe = api.subscribe(function () {
      scheduleLibraryRefresh();
    });
  }

  function route() {
    insertNavigation();
    if (routeActive()) {
      normalizeLegacyRoute();
      var page = ensureMount();
      page.style.display = "block";
      positionMount();
      void renderLibrary(page);
      if (editorFile && (!editorPreviewUrls.desktop || !editorPreviewUrls.mobile)) void requestPreview(page, true);
      return;
    }
    if (mount) { mount.style.display = "none"; window.__RENOVEL_SHELL_OVERLAY__.hide(mount); }
    librarySequence += 1;
    revokeLibraryPreviewUrls();
    stopWatchingLayout();
  }

  function start() {
    normalizeLegacyRoute();
    insertNavigation();
    route();
    if (document.body && !navigationObserver) {
      navigationObserver = new MutationObserver(insertNavigation);
      navigationObserver.observe(document.body, { childList: true, subtree: true });
    }
  }

  function cleanup() {
    clearTimeout(previewTimer);
    clearTimeout(libraryRefreshTimer);
    previewSequence += 1;
    librarySequence += 1;
    revokeEditorPreviewUrls();
    revokeLibraryPreviewUrls();
    stopWatchingLayout();
    if (navigationObserver) navigationObserver.disconnect();
    navigationObserver = null;
    if (typeof runtimeUnsubscribe === "function") runtimeUnsubscribe();
    runtimeUnsubscribe = null;
  }

  window.addEventListener("renovel-before-update", function (event) {
    if (editorFile) event.detail.errors.push("请先保存或清空正在编辑的皮肤，再安装更新");
  });
  window.addEventListener("hashchange", route);
  window.addEventListener("renovel-route-change", route);
  window.addEventListener("resize", positionMount, { passive: true });
  window.addEventListener("beforeunload", cleanup, { once: true });
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, { once: true });
  else start();
}());
