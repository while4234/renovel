(function () {
  "use strict";
  // Workbench commands depend on the authenticated host bridge. Direct links
  // must enter through the host instead of displaying misleading empty lists.
  if (window.parent === window) {
    window.location.replace("/" + window.location.hash);
    return;
  }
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
  var roleModelGeneration = 0;
  var imageModelCache = null;
  var imageModelLoad = null;
  var imageModelGeneration = 0;
  var roleTemplateCache = null;
  var roleTemplateLoad = null;
  var roleTemplateGeneration = 0;
  // The legacy wizard unmounts the model step when the user moves to the
  // confirmation step. Keep the two role bindings in the bridge so the
  // create command still carries the values selected before that unmount.
  var roleSelections = { summary: "", rewrite: "" };
  var templateSelections = { summary: "", rewrite: "" };
  var wizardPromptEdited = false;
  var roleSelectionRoute = "";

  function roleRouteKey() {
    return String(location.hash || location.pathname || "");
  }

  function resetRoleSelectionsOnRouteChange() {
    var route = roleRouteKey();
    if (roleSelectionRoute && route !== roleSelectionRoute) {
      roleSelections = { summary: "", rewrite: "" };
      templateSelections = { summary: "", rewrite: "" };
      wizardPromptEdited = false;
    }
    roleSelectionRoute = route;
  }

  function roleProjectId() {
    var hash = String(location.hash || "");
    var route = hash + " " + String(location.pathname || "") + " " + String(location.href || "");
    var uuid = route.match(/[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}/i);
    if (uuid) return decodeURIComponent(uuid[0]);
    var match = hash.match(/#\/(?:progress|manual)\/([^/?]+)/);
    if (match) return decodeURIComponent(match[1]);
    return typeof mergeReaderProjectIdState !== "undefined" && mergeReaderProjectIdState
      ? String(mergeReaderProjectIdState.id || "")
      : "";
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

  function projectDialog() {
    return document.querySelector(".ped");
  }

  function roleScope() {
    return projectDialog() || document;
  }

  function bridgeData(response) {
    return response && response.success && response.data && typeof response.data === "object" ? response.data : {};
  }

  function loadGlobalDefaults() {
    return Promise.resolve(bridge().invoke("get_global_defaults", {})).then(function (response) {
      var defaults = bridgeData(response).defaults || {};
      return {
        imageModelId: String(defaults.imageModelId || ""),
        ...(defaults.videoModelId ? { videoModelId: String(defaults.videoModelId) } : {}),
        ...(defaults.videoPromptTemplateId ? { videoPromptTemplateId: String(defaults.videoPromptTemplateId) } : {}),
        illustrationPromptModelId: String(defaults.illustrationPromptModelId || ""),
        ...(defaults.visionModelId ? { visionModelId: String(defaults.visionModelId) } : {}),
        illustrationPromptTemplateId: String(defaults.illustrationPromptTemplateId || ""),
        summaryModelId: String(defaults.summaryModelId || ""),
        rewriteModelId: String(defaults.rewriteModelId || ""),
        summaryTemplateId: String(defaults.summaryTemplateId || ""),
        rewriteTemplateId: String(defaults.rewriteTemplateId || ""),
      };
    }).catch(function () {
      return { imageModelId: "", illustrationPromptModelId: "", illustrationPromptTemplateId: "", summaryModelId: "", rewriteModelId: "", summaryTemplateId: "", rewriteTemplateId: "" };
    });
  }

  function saveGlobalDefaults(values) {
    return Promise.resolve(bridge().invoke("save_global_defaults", { defaults: values })).then(function (response) {
      if (!response || !response.success) {
        var error = response && response.error && response.error.message ? response.error.message : "默认配置保存失败";
        throw new Error(String(error));
      }
      return bridgeData(response).defaults || values;
    });
  }

  function roleModelList() {
    if (roleModelCache) return Promise.resolve(roleModelCache);
    if (roleModelLoad) return roleModelLoad;
    var generation = roleModelGeneration;
    var loading = Promise.resolve(bridge().invoke("list_ai_models", {})).then(function (response) {
      var models = response && response.success && response.data && Array.isArray(response.data.models) ? response.data.models : [];
      models = models.filter(function (model) { return model.modelKind !== "video" && model.modelKind !== "image" && model.protocol !== "openai_images" && model.provider !== "custom_image"; });
      // A model may be saved while this request is in flight. Never let that
      // old response repopulate the catalog after a mutation invalidated it,
      // or leak the old list to a selector that was waiting on this request.
      if (generation === roleModelGeneration) roleModelCache = models;
      if (generation !== roleModelGeneration) {
        if (roleModelLoad === loading) roleModelLoad = null;
        return roleModelList();
      }
      return models;
    }).catch(function () { return []; }).finally(function () {
      if (generation === roleModelGeneration && roleModelLoad === loading) roleModelLoad = null;
    });
    roleModelLoad = loading;
    return loading;
  }

  function fillRoleModelSelect(select, selected, models, imageModels) {
    while (select.options && select.options.length) select.remove(0);
    var role = select.className;
    var imageDefault = role === "renovel-image-model";
    var videoDefault = role === "renovel-video-model";
    var emptyLabels = {
      "renovel-image-model": "请选择生图模型",
      "renovel-video-model": "请选择视频模型",
      "renovel-illustration-prompt-model": "请选择提示词模型",
      "renovel-vision-model": "沿用提示词默认模型",
    };
    var emptyLabel = emptyLabels[role];
    if (emptyLabel) {
      var empty = document.createElement("option");
      empty.value = "";
      empty.textContent = emptyLabel;
      select.appendChild(empty);
    }
    var choices = imageDefault || videoDefault ? imageModels.filter(function (model) {
      return (model.modelKind === "video") === videoDefault;
    }) : models;
    choices.forEach(function (model) {
      var option = document.createElement("option");
      option.value = String(model.id || "");
      option.textContent = String(model.name || model.model || model.id || "");
      select.appendChild(option);
    });
    select.value = choices.some(function (model) { return String(model.id || "") === selected; })
      ? selected : !emptyLabel && choices[0] ? String(choices[0].id || "") : "";
  }

  function invalidateRoleModelCatalog() {
    roleModelGeneration += 1;
    roleModelCache = null;
    roleModelLoad = null;
    imageModelGeneration += 1;
    imageModelCache = null;
    imageModelLoad = null;
    // Model management and project settings can already be mounted when a
    // model is created. Refill those selects immediately from the new catalog
    // instead of waiting for the next route or dialog mount.
    Promise.all([roleModelList(), imageModelList()]).then(function (catalogs) {
      var models = catalogs[0] || [];
      var imageModels = catalogs[1] || [];
      var selects = document.querySelectorAll("select.renovel-summary-model, select.renovel-rewrite-model, select.renovel-illustration-prompt-model, select.renovel-vision-model, select.renovel-image-model, select.renovel-video-model");
      Array.prototype.forEach.call(selects, function (select) {
        fillRoleModelSelect(select, String(select.value || ""), models, imageModels);
      });
    }).catch(function () {});
  }

  function imageModelList() {
    if (imageModelCache) return Promise.resolve(imageModelCache);
    if (imageModelLoad) return imageModelLoad;
    var generation = imageModelGeneration;
    var loading = Promise.resolve(bridge().invoke("list_ai_models", {})).then(function (response) {
      var models = response && response.success && response.data && Array.isArray(response.data.models) ? response.data.models : [];
      models = models.filter(function (model) { return model.modelKind === "video" || model.modelKind === "image" || model.protocol === "openai_images" || model.provider === "custom_image"; });
      if (generation === imageModelGeneration) imageModelCache = models;
      if (generation !== imageModelGeneration) {
        if (imageModelLoad === loading) imageModelLoad = null;
        return imageModelList();
      }
      return models;
    }).catch(function () { return []; }).finally(function () {
      if (generation === imageModelGeneration && imageModelLoad === loading) imageModelLoad = null;
    });
    imageModelLoad = loading;
    return loading;
  }

  window.addEventListener("renovel-model-catalog-changed", invalidateRoleModelCatalog);

  function roleTemplateList() {
    if (roleTemplateCache) return Promise.resolve(roleTemplateCache);
    if (roleTemplateLoad) return roleTemplateLoad;
    var generation = roleTemplateGeneration;
    var loading = Promise.resolve(bridge().invoke("list_prompt_templates", {})).then(function (response) {
      if (generation !== roleTemplateGeneration) return roleTemplateList();
      if (!response || !response.success || !response.data || !Array.isArray(response.data.templates)) throw new Error("模板列表读取失败");
      var templates = response.data.templates;
      roleTemplateCache = templates;
      return templates;
    }).catch(function (error) {
      if (generation !== roleTemplateGeneration) return roleTemplateList();
      throw error;
    }).finally(function () {
      if (generation === roleTemplateGeneration && roleTemplateLoad === loading) roleTemplateLoad = null;
    });
    roleTemplateLoad = loading;
    return loading;
  }

  function fillTemplateSelect(select, templates, selected, chooseFirst) {
    var promptDefault = select.classList.contains("renovel-illustration-prompt-template");
    var videoDefault = select.classList.contains("renovel-video-prompt-template");
    selected = String(selected || "");
    while (select.options.length) select.remove(0);
    if (promptDefault || videoDefault || (!selected && !chooseFirst)) {
      var empty = document.createElement("option");
      empty.value = ""; empty.textContent = promptDefault ? "使用内置生图提示词规则" : videoDefault ? "通用场景视频" : "请选择模板";
      select.appendChild(empty);
    }
    templates.forEach(function (template) {
      var option = document.createElement("option");
      option.value = String(template.id || "");
      option.textContent = String(template.name || template.id || "");
      var revision = Number(template.currentRevision || template.revision);
      if (Number.isFinite(revision) && revision > 0) option.setAttribute("data-revision", String(revision));
      select.appendChild(option);
    });
    if (selected && !templates.some(function (template) { return String(template.id) === selected; })) {
      var missing = document.createElement("option");
      missing.value = selected; missing.textContent = "已删除的模板，请重新选择";
      missing.setAttribute("data-missing", "true"); select.appendChild(missing);
    }
    select.value = selected || (!promptDefault && chooseFirst && templates[0] ? String(templates[0].id || "") : "");
    select.setAttribute("data-template-ready", "true");
    rememberTemplateRevision(select);
  }

  function invalidateRoleTemplateCatalog() {
    roleTemplateGeneration += 1;
    roleTemplateCache = null;
    roleTemplateLoad = null;
    var generation = roleTemplateGeneration;
    return roleTemplateList().then(function (templates) {
      if (generation !== roleTemplateGeneration) return;
      var selects = document.querySelectorAll("select.renovel-summary-template, select.renovel-rewrite-template, select.renovel-illustration-prompt-template, select.renovel-video-prompt-template");
      Array.prototype.forEach.call(selects, function (select) {
        // Initial mounting waits for both defaults and the latest catalog. Do
        // not replace that pending binding with the browser's first option.
        if (select.getAttribute("data-template-ready") !== "true") return;
        var selected = String(select.value || "");
        var revision = selectedTemplateRevision(select);
        var frozenProjectBinding = Boolean(select.closest(".renovel-project-template-role-panel"));
        fillTemplateSelect(select, templates, selected, false);
        if (frozenProjectBinding && revision > 0) select.setAttribute("data-revision", String(revision));
      });
    }).catch(function () {});
  }

  function roleSelect(label, className) {
    var wrapper = document.createElement("label");
    wrapper.className = "renovel-model-role-field";
    wrapper.style.cssText = "display:flex;flex-direction:column;gap:6px;margin:12px 0;padding:10px 12px;border:1px solid var(--border-default);border-radius:8px;background:var(--surface-1);";
    var title = document.createElement("span");
    title.textContent = label;
    title.style.cssText = "font-size:13px;font-weight:600;color:var(--text-primary);";
    var select = document.createElement("select");
    select.className = className;
    select.style.cssText = "min-height:34px;padding:6px 9px;border-radius:6px;border:1px solid var(--border-default);background:var(--bg-input);color:var(--text-primary);";
    wrapper.appendChild(title);
    wrapper.appendChild(select);
    return { wrapper: wrapper, select: select };
  }

  function roleCurrentLegacyModel() {
    var candidate = roleScope().querySelector("select.ped-select, select:not(.renovel-summary-model):not(.renovel-rewrite-model), .select-trigger");
    if (!candidate) return "";
    if (candidate.value) return candidate.value;
    return candidate.getAttribute("data-model-id") || "";
  }

  function roleCurrentLegacyTemplate() {
    var candidate = roleScope().querySelector("select.ped-select:not(.renovel-summary-template):not(.renovel-rewrite-template), select.renovel-template-select, select[data-template-id]");
    return candidate && candidate.value ? String(candidate.value) : "";
  }

  function rememberTemplateRevision(select) {
    if (!select) return;
    var option = select.options && select.options[select.selectedIndex];
    var revision = Number(option && option.getAttribute("data-revision"));
    select.setAttribute("data-revision", Number.isFinite(revision) && revision > 0 ? String(revision) : "");
  }

  function selectedTemplateRevision(select) {
    if (!select) return 0;
    var selectedRevision = Number(select.getAttribute("data-revision"));
    if (Number.isFinite(selectedRevision) && selectedRevision > 0) return selectedRevision;
    var option = select.options && select.options[select.selectedIndex];
    var optionRevision = Number(option && option.getAttribute("data-revision"));
    return Number.isFinite(optionRevision) && optionRevision > 0 ? optionRevision : 0;
  }

  function collapsibleDefaults(panel, heading) {
    var details = document.createElement("details");
    details.className = "renovel-default-settings";
    var summary = document.createElement("summary");
    summary.textContent = heading.textContent;
    heading.remove();
    details.appendChild(summary);
    details.appendChild(panel);
    return details;
  }

  // ManagementPageShell owns the shared content measure. Dynamic controls
  // must live inside that measure as well; placing them beside the shell
  // makes their left edge drift on wide Web and Windows windows.
  function managementContentHost(management) {
    if (!management) return management;
    return management.closest(".mgmt-inner") || management.querySelector(".mgmt-inner") || management;
  }

  function moveManagementControl(management, control) {
    var host = managementContentHost(management);
    if (!host || !control) return host;
    if (control.parentNode !== host) host.insertBefore(control, host.firstChild || null);
    return host;
  }

  function templateInsertControls() {
    resetRoleSelectionsOnRouteChange();
    var dialog = projectDialog();
    var management = document.querySelector(".prompt-management");
    var wizard = document.querySelector(".wizard-page");
    var root = dialog || management || wizard;
    if (!root) return;
    var existing = dialog
      ? root.querySelector(".renovel-project-template-role-panel, .renovel-template-role-panel")
      : root.querySelector(management ? ".renovel-template-default-panel" : ".renovel-template-role-panel");
    if (existing) {
      if (management && !dialog) moveManagementControl(management, existing.closest(".renovel-default-settings") || existing);
      return;
    }
    var labels = Array.prototype.slice.call(root.querySelectorAll(".label,.select-label,label,h1,h3"));
    var templateLabel = labels.find(function (element) {
      var text = roleText(element);
      return text.indexOf("提示词模板") >= 0 || text.indexOf("提示词策略") >= 0 || text.indexOf("选择模板") >= 0;
    });
    if (wizard && !management && !dialog && !templateLabel) return;
    var anchor = templateLabel && (dialog ? templateLabel.parentNode : templateLabel.closest(".step-content"));
    if (!anchor) anchor = root;
    var panel = document.createElement("div");
    panel.className = dialog ? "renovel-project-template-role-panel" : management ? "renovel-template-default-panel" : "renovel-template-role-panel";
    panel.style.cssText = "margin:0 0 12px;padding:12px;border:1px solid var(--border-default);border-radius:10px;background:var(--surface-1);";
    var heading = document.createElement("div");
    heading.textContent = management && !dialog ? "默认模板" : "阶段模板（项目独立配置）";
    heading.style.cssText = "font-size:14px;font-weight:700;color:var(--text-primary);margin-bottom:4px;";
    var hint = document.createElement("div");
    hint.textContent = dialog || (wizard && !management)
      ? "本项目的总结和改写分别使用不同模板；保存后只影响后续运行。"
      : "新工程使用总结和改写默认模板。生图提示词默认模板只用于起草绘图提示词，仅读取系统前置和后置部分。";
    hint.style.cssText = "font-size:12px;line-height:1.5;color:var(--text-secondary);margin-bottom:8px;";
    panel.appendChild(heading);
    panel.appendChild(hint);
    var summary = roleSelect("总结模板", "renovel-summary-template");
    var rewrite = roleSelect("改写模板", "renovel-rewrite-template");
    summary.select.addEventListener("change", function () {
      summary.select.setAttribute("data-template-user-selected", "true");
      rememberTemplateRevision(summary.select);
      if (!management && !dialog) templateSelections.summary = String(summary.select.value || "");
    });
    rewrite.select.addEventListener("change", function () {
      rewrite.select.setAttribute("data-template-user-selected", "true");
      rememberTemplateRevision(rewrite.select);
      if (!management && !dialog) templateSelections.rewrite = String(rewrite.select.value || "");
    });
    panel.appendChild(summary.wrapper);
    panel.appendChild(rewrite.wrapper);
    var illustrationPromptTemplate = management && !dialog ? roleSelect("生图提示词默认模板", "renovel-illustration-prompt-template") : null;
    var videoPromptTemplate = management && !dialog ? roleSelect("默认视频提示词模板", "renovel-video-prompt-template") : null;
    if (videoPromptTemplate) {
      videoPromptTemplate.select.addEventListener("change", function () { videoPromptTemplate.select.setAttribute("data-template-user-selected", "true"); });
      panel.appendChild(videoPromptTemplate.wrapper);
    }
    if (illustrationPromptTemplate) {
      illustrationPromptTemplate.select.addEventListener("change", function () { illustrationPromptTemplate.select.setAttribute("data-template-user-selected", "true"); });
      panel.appendChild(illustrationPromptTemplate.wrapper);
    }
    var status;
    var saveButton;
    if (management && !dialog) {
      var actions = document.createElement("div");
      actions.style.cssText = "display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin-top:8px;";
      saveButton = document.createElement("button");
      saveButton.type = "button";
      saveButton.className = "m-btn primary renovel-default-save";
      saveButton.textContent = "保存默认模板";
      status = document.createElement("span");
      status.style.cssText = "font-size:12px;color:var(--text-secondary);";
      status.textContent = "";
      saveButton.addEventListener("click", function () {
        saveButton.disabled = true;
        status.textContent = "保存中…";
        saveGlobalDefaults({
          summaryTemplateId: String(summary.select.value || ""),
          rewriteTemplateId: String(rewrite.select.value || ""),
          illustrationPromptTemplateId: String(illustrationPromptTemplate.select.value || ""),
          videoPromptTemplateId: String(videoPromptTemplate.select.value || ""),
        }).then(function (defaults) {
          status.textContent = "默认模板已保存";
        }).catch(function (error) {
          status.textContent = error && error.message ? String(error.message) : "默认模板保存失败";
        }).finally(function () { saveButton.disabled = false; });
      });
      actions.appendChild(saveButton);
      actions.appendChild(status);
      panel.appendChild(actions);
    }
    if (management && !dialog) {
      moveManagementControl(management, collapsibleDefaults(panel, heading));
    } else {
      anchor.insertBefore(panel, anchor.firstChild || null);
    }
    Promise.all([
      roleTemplateList(),
      dialog
        ? resolveRoleProjectId().then(function (projectId) {
          return projectId ? bridge().invoke("get_project_settings", { id: projectId }) : null;
        })
        : loadGlobalDefaults(),
    ]).then(function (values) {
      var settings = dialog ? values[1] : null;
      var defaults = dialog ? null : values[1] || {};
      function populateLatestTemplates() {
        var generation = roleTemplateGeneration;
        return roleTemplateList().then(function (templates) {
          if (!panel.isConnected) return;
          if (generation !== roleTemplateGeneration) return populateLatestTemplates();
          var summaryId = dialog && settings && settings.success && settings.data ? settings.data.summaryTemplateId : defaults && defaults.summaryTemplateId;
          var rewriteId = dialog && settings && settings.success && settings.data ? settings.data.rewriteTemplateId : defaults && defaults.rewriteTemplateId;
          if (videoPromptTemplate) {
            var videoTemplateId = videoPromptTemplate.select.getAttribute("data-template-user-selected") === "true"
              ? videoPromptTemplate.select.value : defaults && defaults.videoPromptTemplateId || "";
            fillTemplateSelect(videoPromptTemplate.select, templates, videoTemplateId, false);
          }
          if (illustrationPromptTemplate) {
            var promptTemplateId = illustrationPromptTemplate.select.getAttribute("data-template-user-selected") === "true"
              ? illustrationPromptTemplate.select.value : defaults && defaults.illustrationPromptTemplateId || "";
            fillTemplateSelect(illustrationPromptTemplate.select, templates, promptTemplateId, false);
          }
          var legacy = dialog ? roleCurrentLegacyTemplate() : "";
          if (!rewriteId) rewriteId = legacy;
          if (!summaryId) summaryId = rewriteId;
          if (!dialog && !management && templateSelections.summary) summaryId = templateSelections.summary;
          if (!dialog && !management && templateSelections.rewrite) rewriteId = templateSelections.rewrite;
          [summary.select, rewrite.select].forEach(function (select, index) {
            var selected = select.getAttribute("data-template-user-selected") === "true" ? select.value : index === 0 ? summaryId : rewriteId;
            fillTemplateSelect(select, templates, selected, true);
          });
          if (dialog && settings && settings.success && settings.data) {
            var summaryRevision = Number(settings.data.summaryTemplateRevision || 0);
            var rewriteRevision = Number(settings.data.rewriteTemplateRevision || 0);
            if (summaryRevision > 0 && summary.select.value === summaryId && summary.select.getAttribute("data-template-user-selected") !== "true") summary.select.setAttribute("data-revision", String(summaryRevision));
            if (rewriteRevision > 0 && rewrite.select.value === rewriteId && rewrite.select.getAttribute("data-template-user-selected") !== "true") rewrite.select.setAttribute("data-revision", String(rewriteRevision));
          }
          if (!dialog && !management) {
            templateSelections.summary = String(summary.select.value || "");
            templateSelections.rewrite = String(rewrite.select.value || "");
          }
        });
      }
      return populateLatestTemplates();
    }).catch(function () { if (status) status.textContent = "模板列表读取失败，请重新进入页面重试"; });
  }

  function modelDefaultInsertControls() {
    if (projectDialog()) return;
    var management = document.querySelector(".model-management");
    if (!management) return;
    var existingPanel = management.querySelector(".renovel-model-default-panel");
    var existingControl = existingPanel && (existingPanel.closest(".renovel-default-settings") || existingPanel);
    if (existingControl) {
      moveManagementControl(management, existingControl);
      return;
    }
    var panel = document.createElement("div");
    panel.className = "renovel-model-default-panel";
    panel.style.cssText = "margin:0 0 16px;padding:12px;border:1px solid var(--border-default);border-radius:10px;background:var(--surface-1);";
    var heading = document.createElement("div");
    heading.textContent = "默认模型（供应商独立配置）";
    heading.style.cssText = "font-size:14px;font-weight:700;color:var(--text-primary);margin-bottom:4px;";
    var hint = document.createElement("div");
    hint.textContent = "新工程使用这里的总结和改写默认模型。提示词默认模型负责起草文字；识图默认模型读取视频首帧。";
    hint.style.cssText = "font-size:12px;line-height:1.5;color:var(--text-secondary);margin-bottom:8px;";
    panel.appendChild(heading);
    panel.appendChild(hint);
    var summary = roleSelect("总结默认模型 / 供应商", "renovel-summary-model");
    var rewrite = roleSelect("改写默认模型 / 供应商", "renovel-rewrite-model");
    var illustrationPrompt = roleSelect("提示词默认模型 / 供应商", "renovel-illustration-prompt-model");
    var vision = roleSelect("默认识图模型 / 供应商", "renovel-vision-model");
    var image = roleSelect("默认生图模型 / 供应商", "renovel-image-model");
    var video = roleSelect("默认视频模型 / 供应商", "renovel-video-model");
    panel.appendChild(summary.wrapper);
    panel.appendChild(rewrite.wrapper);
    panel.appendChild(illustrationPrompt.wrapper);
    panel.appendChild(vision.wrapper);
    panel.appendChild(image.wrapper);
    panel.appendChild(video.wrapper);
    var actions = document.createElement("div");
    actions.style.cssText = "display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin-top:8px;";
    var saveButton = document.createElement("button");
    saveButton.type = "button";
    saveButton.className = "m-btn primary renovel-default-save";
    saveButton.textContent = "保存默认模型";
    var status = document.createElement("span");
    status.style.cssText = "font-size:12px;color:var(--text-secondary);";
    saveButton.addEventListener("click", function () {
      saveButton.disabled = true;
      status.textContent = "保存中…";
      saveGlobalDefaults({
        summaryModelId: String(summary.select.value || ""),
        rewriteModelId: String(rewrite.select.value || ""),
        illustrationPromptModelId: String(illustrationPrompt.select.value || ""),
        visionModelId: String(vision.select.value || ""),
        imageModelId: String(image.select.value || ""),
        videoModelId: String(video.select.value || ""),
      }).then(function (defaults) {
        status.textContent = "默认模型已保存";
      }).catch(function (error) {
        status.textContent = error && error.message ? String(error.message) : "默认模型保存失败";
      }).finally(function () { saveButton.disabled = false; });
    });
    actions.appendChild(saveButton);
    actions.appendChild(status);
    panel.appendChild(actions);
    moveManagementControl(management, collapsibleDefaults(panel, heading));
    Promise.all([roleModelList(), imageModelList(), loadGlobalDefaults()]).then(function (values) {
      var models = values[0] || [];
      var imageModels = values[1] || [];
      var defaults = values[2] || {};
      [
        [summary.select, defaults.summaryModelId], [rewrite.select, defaults.rewriteModelId],
        [illustrationPrompt.select, defaults.illustrationPromptModelId], [vision.select, defaults.visionModelId],
        [image.select, defaults.imageModelId], [video.select, defaults.videoModelId],
      ].forEach(function (entry) {
        fillRoleModelSelect(entry[0], entry[1] || "", models, imageModels);
      });
    });
  }

  function roleInsertControls() {
    resetRoleSelectionsOnRouteChange();
    var dialog = projectDialog();
    var wizard = document.querySelector(".wizard-page");
    var root = dialog || wizard;
    if (!root) return;
    if (root.querySelector(".renovel-project-model-role-panel, .renovel-model-role-panel")) return;
    var labels = Array.prototype.slice.call(root.querySelectorAll(".label,.select-label"));
    var modelLabel = labels.find(function (element) { return roleText(element).indexOf("选择 AI 模型") >= 0; });
    if (!modelLabel || !modelLabel.parentNode) return;
    var panel = document.createElement("div");
    panel.className = dialog ? "renovel-project-model-role-panel" : "renovel-model-role-panel";
    panel.style.cssText = "margin:0 0 12px;padding:12px;border:1px solid var(--border-default);border-radius:10px;background:var(--surface-1);";
    var heading = document.createElement("div");
    heading.textContent = "阶段模型（独立配置）";
    heading.style.cssText = "font-size:14px;font-weight:700;color:var(--text-primary);margin-bottom:4px;";
    var hint = document.createElement("div");
    hint.textContent = "总结模型负责总结、场景识别和多场景字数规划；改写模型只负责生成正文。";
    hint.style.cssText = "font-size:12px;line-height:1.5;color:var(--text-secondary);margin-bottom:8px;";
    panel.appendChild(heading);
    panel.appendChild(hint);
    var summary = roleSelect("总结模型", "renovel-summary-model");
    var rewrite = roleSelect("改写模型", "renovel-rewrite-model");
    summary.select.addEventListener("change", function () {
      roleSelections.summary = String(summary.select.value || "");
    });
    rewrite.select.addEventListener("change", function () {
      roleSelections.rewrite = String(rewrite.select.value || "");
    });
    panel.appendChild(summary.wrapper);
    panel.appendChild(rewrite.wrapper);
    modelLabel.parentNode.insertBefore(panel, modelLabel);

    Promise.all([
      roleModelList(),
      dialog ? resolveRoleProjectId().then(function (projectId) {
        return projectId ? bridge().invoke("get_project_settings", { id: projectId }) : null;
      }) : loadGlobalDefaults(),
    ]).then(function (values) {
      var models = values[0] || [];
      var settings = dialog ? bridgeData(values[1]) : values[1] || {};
      var summaryId = settings.summaryModelId || "";
      var rewriteId = settings.rewriteModelId || "";
      var legacy = roleCurrentLegacyModel();
      if (!rewriteId) rewriteId = legacy;
      if (!summaryId) summaryId = rewriteId;
      if (!dialog && roleSelections.summary) summaryId = roleSelections.summary;
      if (!dialog && roleSelections.rewrite) rewriteId = roleSelections.rewrite;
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
      roleSelections.summary = String(summary.select.value || "");
      roleSelections.rewrite = String(rewrite.select.value || "");
    });
  }

  function rolePayload(command, args) {
    if (command !== "update_project" && command !== "create_project") return args;
    if (!args || typeof args !== "object") return args;
    var scope = roleScope();
    var summary = scope.querySelector(".renovel-summary-model");
    var rewrite = scope.querySelector(".renovel-rewrite-model");
    var dialog = projectDialog();
    var summaryValue = summary && summary.value ? String(summary.value) : roleSelections.summary;
    var rewriteValue = rewrite && rewrite.value ? String(rewrite.value) : roleSelections.rewrite;
    var summaryTemplate = scope.querySelector(".renovel-summary-template");
    var rewriteTemplate = scope.querySelector(".renovel-rewrite-template");
    var summaryTemplateValue = summaryTemplate && summaryTemplate.value ? String(summaryTemplate.value) : (dialog ? "" : templateSelections.summary);
    var rewriteTemplateValue = rewriteTemplate && rewriteTemplate.value ? String(rewriteTemplate.value) : (dialog ? "" : templateSelections.rewrite);
    var patch = {};
    if (summaryValue) patch.summaryModelId = summaryValue;
    if (rewriteValue) {
      patch.modelId = rewriteValue;
      patch.rewriteModelId = rewriteValue;
    }
    if (summaryTemplateValue) patch.summaryTemplateId = summaryTemplateValue;
    if (rewriteTemplateValue) patch.rewriteTemplateId = rewriteTemplateValue;
    var summaryTemplateRevision = selectedTemplateRevision(summaryTemplate);
    var rewriteTemplateRevision = selectedTemplateRevision(rewriteTemplate);
    if (summaryTemplateValue && summaryTemplateRevision > 0) patch.summaryTemplateRevision = summaryTemplateRevision;
    if (rewriteTemplateValue && rewriteTemplateRevision > 0) patch.rewriteTemplateRevision = rewriteTemplateRevision;
    if (summaryTemplateValue || rewriteTemplateValue) {
      patch.roleTemplatesOnly = !(dialog ? dialog.__renovelPromptEdited : wizardPromptEdited);
    }
    if ((summaryValue || rewriteValue) && !(dialog && dialog.__renovelPromptEdited) && !wizardPromptEdited) {
      // Model-only edits must not require a full source workspace read.  An
      // older imported project can have a missing source blob or stale model
      // binding, while the selected catalog rows are still sufficient to save
      // its two role bindings.
      patch.roleModelsOnly = true;
      delete patch.summaryTemplateId;
      delete patch.rewriteTemplateId;
      delete patch.summaryTemplateRevision;
      delete patch.rewriteTemplateRevision;
      delete patch.roleTemplatesOnly;
    }
    if (!Object.keys(patch).length) return args;
    if (command === "update_project" && args.data && typeof args.data === "object") {
      return Object.assign({}, args, { data: Object.assign({}, args.data, patch) });
    }
    if (command === "create_project" && args.data && typeof args.data === "object") {
      return Object.assign({}, args, { data: Object.assign({}, args.data, patch) });
    }
    return args;
  }

  function startRoleControls() {
    try {
      document.addEventListener("input", function (event) {
        var target = event.target;
        if (!target || !target.closest || !target.closest(".content-prompt,.prompt-tabs")) return;
        var dialog = projectDialog();
        if (dialog && dialog.contains(target)) dialog.__renovelPromptEdited = true;
        else if (document.querySelector(".wizard-page")) wizardPromptEdited = true;
      }, true);
      var observer = new MutationObserver(function () {
        roleInsertControls();
        templateInsertControls();
        modelDefaultInsertControls();
        transferInsertControls();
        syncInsertNavigation();
      });
      observer.observe(document.documentElement || document.body, { childList: true, subtree: true });
      roleInsertControls();
      templateInsertControls();
      modelDefaultInsertControls();
      transferInsertControls();
      syncInsertNavigation();
    } catch (_) {}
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
    [".model-management", ".prompt-management"].forEach(function (selector) {
      var root = document.querySelector(selector);
      if (!root) return;
      var existing = root.querySelector(".renovel-transfer-panel");
      if (existing) {
        moveManagementControl(root, existing);
        return;
      }
      var panel = document.createElement("div");
      panel.className = "renovel-transfer-panel";
      panel.style.cssText = "display:flex;align-items:center;gap:10px;flex-wrap:wrap;padding:0;margin:0 0 20px;border:0;background:transparent;";
      panel.appendChild(transferAction("导入配置", "import_desktop_bundle", "导入中…"));
      panel.appendChild(transferAction("导出配置", "export_desktop_bundle", "导出中…"));
      moveManagementControl(root, panel);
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
      // Keep the legacy hash assignment for source compatibility, then make
      // the final URL absolute because this document declares a /workbench/
      // base and a bare hash would otherwise escape to the outer React app.
      anchor.href = "#/projects?view=sync";
      anchor.setAttribute("href", "/workbench/index.html#/projects?view=sync");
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
    var modelCatalogMutation = command === "create_ai_model"
      || command === "update_ai_model"
      || command === "delete_ai_model";
    if (modelCatalogMutation) invalidateRoleModelCatalog();
    return Promise.resolve(bridge().invoke(command, rolePayload(command, args || {}), options)).then(function (response) {
      // Keep all model selectors on the next catalog snapshot after a save,
      // including selectors mounted by the project settings dialog.
      if (modelCatalogMutation && response && response.success) invalidateRoleModelCatalog();
      return response;
    });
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
    if (message.data.event === "template-catalog-changed") invalidateRoleTemplateCatalog();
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
      ".renovel-scene-annotations{margin:0 0 14px;padding:12px 14px;border:1px solid var(--accent-primary);border-radius:10px;background:var(--accent-muted);color:var(--text-primary);font-size:12px}",
      ".renovel-scene-annotations-title{display:flex;align-items:center;gap:8px;font-weight:600;color:var(--accent-primary);margin-bottom:8px}",
      ".renovel-scene-annotations-title span{color:var(--text-secondary);font-weight:400}",
      ".renovel-scene-annotation-item{display:flex;gap:8px;align-items:flex-start;padding:6px 0;border-top:1px solid rgba(148,163,184,.16);line-height:1.55}",
      ".renovel-scene-annotation-item:first-of-type{border-top:0}",
      ".renovel-scene-annotation-tag{flex:0 0 auto;color:var(--accent-primary)}",
      ".renovel-scene-annotation-text{color:var(--text-secondary);overflow-wrap:anywhere}",
      ".renovel-scene-match{position:relative;border-left:3px solid var(--accent-primary)!important;padding-left:10px!important;background:var(--accent-muted);border-radius:4px}",
      ".renovel-scene-label{display:inline-block;margin:0 8px 4px 0;padding:1px 6px;border-radius:999px;background:var(--accent-muted);color:var(--text-primary);font-size:11px;line-height:1.5;vertical-align:middle}",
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

  // The compact workspace used by the legacy project refresh intentionally
  // omits chapter text. Scene markers still carry source-bound byte ranges,
  // so the annotation layer can rebuild the visible quote after it loads the
  // selected chapter's original text.
  function utf8RangeText(text, startValue, endValue) {
    var start = Number(startValue);
    var end = Number(endValue);
    if (!Number.isInteger(start) || !Number.isInteger(end) || start < 0 || end <= start) return "";
    try {
      var bytes = new TextEncoder().encode(String(text || ""));
      if (end > bytes.length) return "";
      return new TextDecoder("utf-8", { fatal: true }).decode(bytes.slice(start, end));
    } catch (_) {
      return "";
    }
  }

  function sceneMarkerText(item, original) {
    var marker = item || {};
    var source = marker.source || {};
    var quoted = plain(
      marker.highlightText
        || marker.highlight && marker.highlight.text
        || marker.startQuote
        || marker.start_quote
        || source.startQuote
        || source.start_quote
    );
    if (quoted) return quoted;
    return utf8RangeText(
      original,
      marker.startByte ?? marker.start_byte ?? source.startByte ?? source.start_byte,
      marker.endByte ?? marker.end_byte ?? source.endByte ?? source.end_byte,
    );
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

  // Merge output is the reader-facing stage.  It reuses the legacy stage
  // renderer, so keep the scene-review decorations out of this view while
  // leaving them available in the identify/rewrite stages.
  function isMergeOutputView() {
    var stageMain = document.querySelector(".stage-main-view");
    var activeLabel = document.querySelector(".stage-node.is-active .label-text");
    if (!stageMain) return Boolean(activeLabel && roleText(activeLabel).indexOf("合并输出") >= 0);
    // StageDetailMerge is the only legacy stage whose chapter header carries
    // the source-tag badge. The active stage label covers bundles that omit
    // that badge while the chapter is loading.
    if (stageMain.querySelector(".source-tag")) return true;
    return Boolean(activeLabel && roleText(activeLabel).indexOf("合并输出") >= 0);
  }

  function removeSceneDecorations(prose) {
    if (!prose) return;
    var parent = prose.parentNode;
    var scope = parent || prose;
    Array.prototype.slice.call(scope.querySelectorAll(".renovel-scene-annotations")).forEach(function (panel) {
      if (panel.parentNode) panel.parentNode.removeChild(panel);
    });
    Array.prototype.slice.call(scope.querySelectorAll(".renovel-scene-label")).forEach(function (label) {
      if (label.parentNode) label.parentNode.removeChild(label);
    });
    Array.prototype.slice.call(scope.querySelectorAll(".renovel-scene-match")).forEach(function (paragraph) {
      paragraph.classList.remove("renovel-scene-match");
    });
    if (parent && parent.classList) parent.classList.remove("renovel-scene-flow");
    prose.removeAttribute("data-renovel-scene-key");
    prose.removeAttribute("data-renovel-scene-loading");
  }

  function installMergeReaderStyles() {
    if (document.getElementById("renovel-merge-reader-style")) return;
    var style = document.createElement("style");
    style.id = "renovel-merge-reader-style";
    style.textContent = [
      "[data-renovel-reading-view=merge] .chapter-reader-nav{display:flex;align-items:center;justify-content:space-between;gap:12px;width:100%;margin:22px 0 8px;padding:14px 0 2px;border-top:1px solid rgba(148,163,184,.18)}",
      "[data-renovel-reading-view=merge] .chapter-reader-nav button{flex:1 1 0;min-width:0;min-height:44px;padding:9px 14px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;font-size:14px;line-height:1.3}",
      "[data-renovel-reading-view=merge] .chapter-reader-nav button:disabled{opacity:.42;cursor:not-allowed}",
      "@media (max-width:520px){[data-renovel-reading-view=merge] .chapter-reader-nav{gap:8px;margin-top:18px;padding-top:12px}[data-renovel-reading-view=merge] .chapter-reader-nav button{padding:9px 8px;font-size:13px}}",
    ].join("");
    document.head.appendChild(style);
  }

  var mergeReaderChapterOrderState = { projectId: "", chapters: null, loading: null };
  var mergeReaderContentState = { projectId: "", chapterId: "", loading: null };
  var mergeReaderProjectIdState = { id: "", loading: null };
  var mergeReaderRestoreState = { projectId: "", attempted: false, inFlight: false, lastMismatchKey: "" };
  var mergeReaderRestoreTimer = 0;
  var mergeReaderLoadSequence = 0;
  var mergeReaderBodyInflight = new Map();
  var mergeReaderScrollMemory = new Map();
  var mergeReaderScrollListenerInstalled = false;

  function mergeReaderProgressKey(projectId) {
    return "renovel.merge-reader.last-chapter.v1." + String(projectId || "");
  }

  function mergeReaderStorage() {
    try {
      if (window.localStorage) return window.localStorage;
    } catch (_) {}
    // The iframe and host normally share storage, but Android WebView builds
    // have shipped with iframe storage disabled. Use the same-origin host as
    // a durable fallback when the iframe store is unavailable.
    try {
      if (parentWindow && parentWindow.localStorage) return parentWindow.localStorage;
    } catch (_) {}
    return null;
  }

  function mergeReaderResolveProjectId(attempt) {
    var direct = currentProjectId();
    if (direct) {
      mergeReaderProjectIdState.id = direct;
      return Promise.resolve(direct);
    }
    if (mergeReaderProjectIdState.id) return Promise.resolve(mergeReaderProjectIdState.id);
    if (mergeReaderProjectIdState.loading) return mergeReaderProjectIdState.loading;
    var retry = Number.isFinite(Number(attempt)) ? Number(attempt) : 0;
    mergeReaderProjectIdState.loading = Promise.resolve().then(function () {
      return bridge().invoke("get_current_project_id", {});
    }).then(function (response) {
      var data = response && response.success ? response.data || {} : response || {};
      var id = String(data.projectId || data.project_id || "").trim();
      if (id) {
        mergeReaderProjectIdState.id = id;
        return id;
      }
      if (retry < 8) {
        return new Promise(function (resolve) {
          window.setTimeout(function () {
            mergeReaderProjectIdState.loading = null;
            resolve(mergeReaderResolveProjectId(retry + 1));
          }, 100);
        });
      }
      return "";
    }).catch(function () { return ""; }).finally(function () {
      mergeReaderProjectIdState.loading = null;
    });
    return mergeReaderProjectIdState.loading;
  }

  function mergeReaderScheduleRestore() {
    if (mergeReaderRestoreTimer) return;
    mergeReaderRestoreTimer = window.setTimeout(function () {
      mergeReaderRestoreTimer = 0;
      if (isMergeOutputView()) {
        syncMergeReader();
        if (!mergeReaderRestoreState.attempted) mergeReaderScheduleRestore();
      }
    }, 250);
  }

  function mergeReaderReadProgress(projectId) {
    var storage = mergeReaderStorage();
    if (!projectId || !storage) return null;
    try {
      var raw = storage.getItem(mergeReaderProgressKey(projectId));
      if (!raw) return null;
      var value = JSON.parse(raw);
      if (!value || typeof value !== "object") return null;
      var chapterId = String(value.chapterId || "").trim();
      var index = Number(value.index);
      return { chapterId: chapterId, index: Number.isFinite(index) && index >= 0 ? Math.floor(index) : null };
    } catch (_) {
      return null;
    }
  }

  function mergeReaderSaveProgress(projectId, chapterId, index) {
    if (!chapterId) return;
    if (!projectId) {
      void mergeReaderResolveProjectId().then(function (resolved) {
        if (resolved) mergeReaderSaveProgress(resolved, chapterId, index);
      });
      return;
    }
    var storage = mergeReaderStorage();
    if (!storage) return;
    try {
      storage.setItem(mergeReaderProgressKey(projectId), JSON.stringify({
        chapterId: String(chapterId),
        index: Number.isFinite(Number(index)) && Number(index) >= 0 ? Math.floor(Number(index)) : null,
        updatedAt: Date.now(),
      }));
    } catch (_) {}
  }

  function mergeReaderScrollKey(projectId, chapterId) {
    return String(projectId || "") + "|" + String(chapterId || "");
  }

  function mergeReaderChapterTitle(chapter) {
    if (!chapter || typeof chapter !== "object") return "";
    return String(chapter.title || chapter.name || chapter.chapterTitle || chapter.chapter_title || "").replace(/\s+/g, " ").trim();
  }

  function mergeReaderChapterId(chapter) {
    if (!chapter || typeof chapter !== "object") return "";
    return String(chapter.id || chapter.chapterId || chapter.chapter_id || "").trim();
  }

  function mergeReaderChapterOrderValue(chapter, fallback) {
    if (!chapter || typeof chapter !== "object") return fallback;
    var value = Number(chapter.index ?? chapter.order ?? chapter.chapterIndex ?? chapter.chapter_index);
    return Number.isFinite(value) ? value : fallback;
  }

  function mergeReaderChapterOrder(projectId) {
    if (!projectId) return Promise.resolve(null);
    if (mergeReaderChapterOrderState.projectId !== projectId) {
      mergeReaderChapterOrderState = { projectId: projectId, chapters: null, loading: null };
    }
    if (mergeReaderChapterOrderState.chapters !== null) return Promise.resolve(mergeReaderChapterOrderState.chapters);
    if (mergeReaderChapterOrderState.loading) return mergeReaderChapterOrderState.loading;
    var requestState = mergeReaderChapterOrderState;
    requestState.loading = Promise.resolve().then(function () {
      return bridge().invoke("list_chapters", { projectId: projectId });
    }).then(function (response) {
      var data = response && response.success ? response.data || {} : {};
      var chapters = Array.isArray(data.chapters) ? data.chapters.slice() : [];
      chapters.sort(function (left, right) {
        return mergeReaderChapterOrderValue(left, 0) - mergeReaderChapterOrderValue(right, 0);
      });
      if (mergeReaderChapterOrderState === requestState) requestState.chapters = chapters;
      return chapters;
    }).catch(function () {
      // Keep a failed request from firing on every MutationObserver tick. A
      // later project change resets the cache and permits a fresh request.
      if (mergeReaderChapterOrderState === requestState) requestState.chapters = [];
      return [];
    }).finally(function () {
      if (mergeReaderChapterOrderState === requestState) requestState.loading = null;
    });
    return requestState.loading;
  }

  function mergeReaderChapterNumber(title) {
    var match = String(title || "").match(/第\s*(\d+)\s*(?:章|回|节|集|幕|卷)/);
    return match ? Number(match[1]) : null;
  }

  function mergeReaderChapterOrderIndex(chapters, title, chapterId) {
    if (!Array.isArray(chapters)) return -1;
    if (chapterId) {
      var identifiedIndex = chapters.findIndex(function (chapter) { return mergeReaderChapterId(chapter) === chapterId; });
      if (identifiedIndex >= 0) return identifiedIndex;
    }
    if (!title) return -1;
    var exactIndex = chapters.findIndex(function (chapter) { return mergeReaderChapterTitle(chapter) === title; });
    if (exactIndex >= 0) return exactIndex;
    var chapterNumber = mergeReaderChapterNumber(title);
    if (chapterNumber !== null) {
      var numberedIndex = chapters.findIndex(function (chapter) {
        var value = mergeReaderChapterOrderValue(chapter, -1);
        return value === chapterNumber || value === chapterNumber - 1;
      });
      if (numberedIndex >= 0) return numberedIndex;
    }
    return -1;
  }

  function mergeReaderRestoreLastChapter() {
    var projectId = currentProjectId();
    if (!projectId) {
      if (mergeReaderRestoreState.inFlight) return;
      mergeReaderRestoreState.inFlight = true;
      void mergeReaderResolveProjectId().then(function (resolved) {
        mergeReaderRestoreState.inFlight = false;
        if (resolved && isMergeOutputView()) mergeReaderRestoreLastChapter();
        else if (isMergeOutputView()) mergeReaderScheduleRestore();
      });
      return;
    }
    if (mergeReaderRestoreState.projectId !== projectId) {
      mergeReaderRestoreState = { projectId: projectId, attempted: false, inFlight: false, lastMismatchKey: "" };
    }
    var progress = mergeReaderReadProgress(projectId);
    if (!progress) {
      mergeReaderRestoreState.attempted = true;
      return;
    }
    var current = document.querySelector(".stage-main-view");
    var currentId = current && current.getAttribute("data-renovel-reader-chapter-id");
    var targetId = progress.chapterId;
    // A user click records its target before Vue finishes mounting the new
    // chapter. Do not let the observer mistake that short transition for an
    // external refresh and select the old chapter again.
    if ((currentId && targetId && currentId === targetId)
      || (mergeReaderContentState.loading && targetId && mergeReaderContentState.loading === targetId)) {
      mergeReaderRestoreState.attempted = true;
      mergeReaderRestoreState.lastMismatchKey = "";
      return;
    }
    if (mergeReaderRestoreState.inFlight) return;
    var mismatchKey = [targetId, currentId || "", progress.index === null ? "" : progress.index].join("|");
    if (mergeReaderRestoreState.attempted && mergeReaderRestoreState.lastMismatchKey === mismatchKey) return;
    mergeReaderRestoreState.lastMismatchKey = mismatchKey;
    mergeReaderRestoreState.inFlight = true;
    mergeReaderChapterOrder(projectId).then(function (chapters) {
      if (!isMergeOutputView()) return;
      if (!Array.isArray(chapters) || chapters.length === 0) {
        // A fresh merge stage can ask for its chapter list before the host has
        // finished hydrating the project. Allow a later poll to refetch it.
        if (mergeReaderChapterOrderState.projectId === projectId) {
          mergeReaderChapterOrderState = { projectId: projectId, chapters: null, loading: null };
        }
        mergeReaderScheduleRestore();
        return;
      }
      mergeReaderRestoreState.attempted = true;
      var index = progress.chapterId
        ? chapters.findIndex(function (chapter) { return mergeReaderChapterId(chapter) === progress.chapterId; })
        : -1;
      if (index < 0 && progress.index !== null && progress.index < chapters.length) index = progress.index;
      if (index < 0) return;
      var targetChapterId = mergeReaderChapterId(chapters[index]);
      var latest = document.querySelector(".stage-main-view");
      var latestId = latest && latest.getAttribute("data-renovel-reader-chapter-id");
      if ((latestId && latestId === targetChapterId)
        || (mergeReaderContentState.loading && mergeReaderContentState.loading === targetChapterId)) return;
      mergeReaderSelectChapter(index);
    }).finally(function () {
      mergeReaderRestoreState.inFlight = false;
    });
  }

  function mergeReaderChapterItems() {
    return Array.prototype.slice.call(document.querySelectorAll(".chapter-navigation .chapter-item"));
  }

  function mergeReaderMountedChapterItem(title, chapterId) {
    if (chapterId) {
      var identifiedItem = mergeReaderChapterItems().find(function (item) { return item.getAttribute("data-chapter-id") === chapterId; });
      if (identifiedItem) return identifiedItem;
    }
    if (!title) return null;
    var normalized = String(title).replace(/\s+/g, " ").trim();
    return mergeReaderChapterItems().find(function (item) {
      return roleText(item.querySelector(".chapter-title")).replace(/\s+/g, " ").trim() === normalized;
    }) || null;
  }

  var mergeReaderChapterPageSize = 10;

  function mergeReaderChapterPaginationRoot() {
    var navigation = document.querySelector(".chapter-navigation");
    if (!navigation) return null;
    // The footer owns the page controls.  Prefer it over the chapter list so
    // cross-page reader navigation can drive the visible input and jump
    // button instead of dispatching onto the virtualized list.
    var marker = navigation.querySelector("[data-renovel-chapter-pagination]")
      || navigation.querySelector("[data-renovel-page-items]");
    if (marker) return marker;
    return navigation.hasAttribute("data-renovel-chapter-pagination") || navigation.hasAttribute("data-renovel-page-items")
      ? navigation
      : null;
  }

  function mergeReaderChapterPage(index) {
    return Math.floor(Number(index) / mergeReaderChapterPageSize) + 1;
  }

  function mergeReaderVisiblePage(pagination) {
    if (!pagination) return null;
    var current = pagination.querySelector("[data-renovel-page] .page-current")
      || pagination.querySelector(".page-current");
    var value = Number(roleText(current));
    return Number.isInteger(value) && value > 0 ? value : null;
  }

  function mergeReaderChangePage(pagination, page) {
    var current = mergeReaderVisiblePage(pagination);
    if (current === page) return true;
    var input = pagination && pagination.querySelector("[data-renovel-page-input]");
    var jump = pagination && pagination.querySelector("[data-renovel-page-jump-button]");
    if (input && jump) {
      input.value = String(page);
      try { input.dispatchEvent(new Event("input", { bubbles: true })); } catch (_) {}
      try { input.dispatchEvent(new Event("change", { bubbles: true })); } catch (_) {}
      jump.click();
      return true;
    }
    var button = pagination && pagination.querySelector(page > (current || 0)
      ? "[data-renovel-page-next]"
      : "[data-renovel-page-prev]");
    if (button && !button.disabled) {
      button.click();
      return true;
    }
    return false;
  }

  function mergeReaderDispatchChapterGoTo(index, title, chapterId) {
    var pagination = mergeReaderChapterPaginationRoot();
    if (!pagination || !Number.isFinite(Number(index)) || Number(index) < 0) return false;
    var chapterIndex = Math.floor(Number(index));
    var page = mergeReaderChapterPage(chapterIndex);
    if (mergeReaderChangePage(pagination, page)) return true;
    var detail = {
      index: chapterIndex,
      chapterIndex: chapterIndex,
      page: page,
      pageNumber: page,
      pageSize: mergeReaderChapterPageSize,
      title: String(title || ""),
      chapterId: String(chapterId || ""),
    };
    var event = null;
    try {
      if (typeof CustomEvent === "function") {
        event = new CustomEvent("renovel:chapter-go-to", { bubbles: true, composed: true, detail: detail });
      } else if (document.createEvent) {
        event = document.createEvent("CustomEvent");
        event.initCustomEvent("renovel:chapter-go-to", true, false, detail);
      }
      if (!event || typeof pagination.dispatchEvent !== "function") return false;
      pagination.dispatchEvent(event);
      return true;
    } catch (_) {
      return false;
    }
  }

  function mergeReaderScrollToChapter(index, title, chapterId) {
    // Paged ChapterNavigation instances expose a stable DOM marker and handle
    // this event by switching pages. Dispatching on the marked element lets
    // Vue, document-level, and window-level listeners all receive the same
    // request through normal event bubbling.
    if (mergeReaderDispatchChapterGoTo(index, title, chapterId)) return true;
    var scroller = document.querySelector(".chapter-navigation .chapter-list");
    if (!scroller || index < 0) return false;
    var component = scroller.__vueParentComponent;
    var candidates = [];
    while (component && candidates.length < 4) {
      candidates.push(component.exposed, component.proxy);
      component = component.parent;
    }
    var moved = candidates.some(function (candidate) {
      if (!candidate || typeof candidate.scrollToItem !== "function") return false;
      try {
        candidate.scrollToItem(index);
        return true;
      } catch (_) {
        return false;
      }
    });
    if (!moved) {
      // The production Vue build does not expose component instances on every
      // WebView. ChapterNavigation uses a fixed 70px item size, so this is a
      // safe fallback that still wakes the recycle scroller's scroll handler.
      scroller.scrollTop = index * 70;
      try {
        scroller.dispatchEvent(new Event("scroll", { bubbles: true }));
      } catch (_) {}
    }
    return moved;
  }

  function mergeReaderResetContentScroll() {
    var scrollTargets = Array.prototype.slice.call(document.querySelectorAll(".stage-content-scroll, .stage-content-box, .stage-main-view"));
    scrollTargets.forEach(function (element) { element.scrollTop = 0; });
    var prose = document.querySelector("[data-renovel-reading-view=merge] .prose-content");
    var mobileViewport = (typeof window.matchMedia === "function" && window.matchMedia("(max-width: 768px)").matches) || (window.innerWidth > 0 && window.innerWidth <= 768);
    if (mobileViewport && prose && typeof prose.scrollIntoView === "function") {
      try {
        prose.scrollIntoView({ block: "start", inline: "nearest" });
        return;
      } catch (_) {
        try { prose.scrollIntoView(); return; } catch (_) {}
      }
    }
    if (!mobileViewport) return;
    var documentScroller = document.scrollingElement || document.documentElement || document.body;
    if (documentScroller) documentScroller.scrollTop = 0;
    if (typeof window.scrollTo === "function") {
      try { window.scrollTo(0, 0); } catch (_) {}
    }
  }

  function mergeReaderCaptureContentScroll() {
    var selectors = [".stage-content-scroll", ".stage-content-box", ".stage-main-view"];
    var snapshot = selectors.map(function (selector) {
      var element = document.querySelector(selector);
      return { selector: selector, element: element, top: element ? element.scrollTop : 0, left: element ? element.scrollLeft : 0 };
    });
    var documentScroller = document.scrollingElement || document.documentElement || document.body;
    return {
      targets: snapshot,
      documentTop: documentScroller ? documentScroller.scrollTop : 0,
      windowTop: typeof window.scrollY === "number" ? window.scrollY : 0,
    };
  }

  function mergeReaderRestoreContentScroll(snapshot) {
    if (!snapshot) return;
    var restore = function () {
      snapshot.targets.forEach(function (entry) {
        var element = entry.element && entry.element.isConnected
          ? entry.element
          : entry.selector && document.querySelector(entry.selector);
        if (!element) return;
        element.scrollTop = entry.top;
        element.scrollLeft = entry.left;
      });
      var documentScroller = document.scrollingElement || document.documentElement || document.body;
      if (documentScroller) documentScroller.scrollTop = snapshot.documentTop;
      if (typeof window.scrollTo === "function" && snapshot.windowTop) {
        try { window.scrollTo(0, snapshot.windowTop); } catch (_) {}
      }
    };
    restore();
    [0, 50, 180].forEach(function (delay) { window.setTimeout(restore, delay); });
  }

  function mergeReaderRememberContentScroll() {
    var projectId = currentProjectId();
    var stageMain = document.querySelector(".stage-main-view");
    var chapterId = stageMain && stageMain.getAttribute("data-renovel-reader-chapter-id");
    if (!projectId || !chapterId || !isMergeOutputView()) return;
    var snapshot = mergeReaderCaptureContentScroll();
    mergeReaderScrollMemory.set(mergeReaderScrollKey(projectId, chapterId), {
      targets: snapshot.targets.map(function (entry) {
        return { selector: entry.selector, top: entry.top, left: entry.left };
      }),
      documentTop: snapshot.documentTop,
      windowTop: snapshot.windowTop,
    });
  }

  function mergeReaderRememberedScroll(projectId, chapterId) {
    var snapshot = mergeReaderScrollMemory.get(mergeReaderScrollKey(projectId, chapterId));
    if (!snapshot) return null;
    return {
      targets: snapshot.targets.map(function (entry) {
        return { selector: entry.selector, top: entry.top, left: entry.left };
      }),
      documentTop: snapshot.documentTop,
      windowTop: snapshot.windowTop,
    };
  }

  function installMergeReaderScrollMemory() {
    if (mergeReaderScrollListenerInstalled || !document.body) return;
    mergeReaderScrollListenerInstalled = true;
    // Capture scrolling from both the WebView document and nested reader
    // containers.  Only numeric offsets are retained, so a replaced stage
    // can restore the same chapter without retaining chapter DOM or text.
    document.addEventListener("scroll", mergeReaderRememberContentScroll, true);
  }

  function mergeReaderAfterChapterChange(preserveScroll) {
    if (preserveScroll) {
      mergeReaderRestoreContentScroll(preserveScroll);
      return;
    }
    mergeReaderResetContentScroll();
    [0, 50, 180].forEach(function (delay) {
      window.setTimeout(mergeReaderResetContentScroll, delay);
    });
  }

  function mergeReaderClickChapter(title, chapterId) {
    var item = mergeReaderMountedChapterItem(title, chapterId);
    if (!item) return false;
    var current = document.querySelector(".stage-main-view");
    var currentId = current && current.getAttribute("data-renovel-reader-chapter-id");
    item.click();
    if (typeof item.focus === "function") {
      try { item.focus({ preventScroll: true }); } catch (_) { item.focus(); }
    }
    if (!current?.hasAttribute("data-renovel-reader-vue")) {
      mergeReaderAfterChapterChange(currentId && chapterId && currentId === chapterId ? mergeReaderCaptureContentScroll() : null);
    }
    return true;
  }

  function mergeReaderDisplayText(data) {
    if (!data || typeof data !== "object") return "";
    return String(data.content || data.originalContent || "");
  }

  function mergeReaderEnsureStageMain(chapter, title) {
    var container = document.querySelector(".stage-container");
    if (!container || !isMergeOutputView()) return null;
    var existing = container.querySelector(".stage-main-view");
    if (existing) return existing;
    container.textContent = "";
    var stageMain = document.createElement("div");
    stageMain.className = "stage-main-view";
    var header = document.createElement("div");
    header.className = "chapter-header";
    var info = document.createElement("div");
    info.className = "chapter-info";
    var heading = document.createElement("h2");
    heading.className = "chapter-title";
    heading.textContent = title || mergeReaderChapterTitle(chapter) || "章节";
    var meta = document.createElement("div");
    meta.className = "chapter-meta";
    var wordCount = document.createElement("span");
    wordCount.className = "meta-item";
    wordCount.textContent = "加载中";
    var sourceTag = document.createElement("span");
    sourceTag.className = "meta-item source-tag is-origin";
    sourceTag.textContent = "原文";
    meta.appendChild(wordCount);
    meta.appendChild(sourceTag);
    info.appendChild(heading);
    info.appendChild(meta);
    header.appendChild(info);
    var box = document.createElement("div");
    box.className = "stage-content-box";
    var scroll = document.createElement("div");
    scroll.className = "stage-content-scroll";
    var inner = document.createElement("div");
    inner.className = "stage-content-inner";
    var prose = document.createElement("div");
    prose.className = "prose-content";
    inner.appendChild(prose);
    scroll.appendChild(inner);
    box.appendChild(scroll);
    stageMain.appendChild(header);
    stageMain.appendChild(box);
    container.appendChild(stageMain);
    return stageMain;
  }

  function mergeReaderRenderContent(data, chapter) {
    var stageMain = document.querySelector(".stage-main-view");
    var prose = stageMain && stageMain.querySelector(".prose-content");
    if (!stageMain || !prose || !isMergeOutputView()) return false;
    var previousChapterId = stageMain.getAttribute("data-renovel-reader-chapter-id");
    var projectId = currentProjectId();
    var scrollSnapshot = previousChapterId ? mergeReaderCaptureContentScroll() : null;
    var text = mergeReaderDisplayText(data);
    prose.textContent = "";
    if (data.illustratedHtml) {
      // The shared reader bridge escapes manuscript/captions and resolves only local asset URLs.
      // Keep the same text-image order when Android's recycled chapter row uses this fallback.
      var illustrated = document.createElement("div");
      illustrated.className = "renovel-illustrated-reader";
      illustrated.innerHTML = data.illustratedHtml;
      prose.appendChild(illustrated);
    } else {
      var lines = text.split(/\r?\n/).filter(function (line) { return line.trim(); });
      if (!lines.length) lines = ["（本章暂无可显示正文）"];
      lines.forEach(function (line) {
        var paragraph = document.createElement("p");
        paragraph.className = "paragraph";
        paragraph.textContent = line;
        prose.appendChild(paragraph);
      });
    }
    if (data.unresolvedPlacementIds && data.unresolvedPlacementIds.length) {
      var warning = document.createElement("p");
      warning.className = "renovel-illustration-warning";
      warning.setAttribute("role", "status");
      warning.textContent = "部分插图位置已失效，请在媒体工作台重新定位。";
      prose.insertBefore(warning, prose.firstChild);
    }
    var title = String(data.title || mergeReaderChapterTitle(chapter) || "").trim();
    var titleElement = stageMain.querySelector(".chapter-title");
    if (titleElement && title) titleElement.textContent = title;
    var sourceTag = stageMain.querySelector(".source-tag");
    if (sourceTag) {
      sourceTag.classList.toggle("is-ai", data.source === "rewrite");
      sourceTag.classList.toggle("is-origin", data.source !== "rewrite");
      sourceTag.textContent = data.source === "rewrite" ? "AI改写" : "原文";
    }
    var renderedChapterId = String(data.chapterId || data.id || mergeReaderChapterId(chapter));
    stageMain.setAttribute("data-renovel-reader-chapter-id", renderedChapterId);
    mergeReaderContentState.chapterId = renderedChapterId;
    mergeReaderContentState.loading = null;
    var renderedIndex = mergeReaderChapterOrderIndex(
      mergeReaderChapterOrderState.projectId === currentProjectId() ? mergeReaderChapterOrderState.chapters : null,
      title,
      renderedChapterId,
    );
    mergeReaderSaveProgress(currentProjectId(), renderedChapterId, renderedIndex);
    removeSceneDecorations(prose);
    var rememberedSnapshot = previousChapterId && previousChapterId === renderedChapterId
      ? scrollSnapshot
      : mergeReaderRememberedScroll(projectId, renderedChapterId);
    mergeReaderAfterChapterChange(rememberedSnapshot);
    if (rememberedSnapshot) mergeReaderRememberContentScroll();
    syncMergeReader();
    return true;
  }

  function mergeReaderLoadChapter(index, title, attempt) {
    var projectId = currentProjectId();
    var chapters = mergeReaderChapterOrderState.projectId === projectId ? mergeReaderChapterOrderState.chapters : null;
    var chapter = chapters && chapters[index];
    var chapterId = mergeReaderChapterId(chapter);
    if (!projectId || !chapterId) return Promise.resolve(false);
    var stageMain = document.querySelector(".stage-main-view");
    if (!stageMain || !stageMain.querySelector(".prose-content")) {
      if ((attempt || 0) >= 3) mergeReaderEnsureStageMain(chapter, title);
      stageMain = document.querySelector(".stage-main-view");
    }
    if (!stageMain || !stageMain.querySelector(".prose-content")) {
      if ((attempt || 0) < 20) {
        return new Promise(function (resolve) {
          window.setTimeout(function () { resolve(mergeReaderLoadChapter(index, title, (attempt || 0) + 1)); }, 35);
        });
      }
      return Promise.resolve(false);
    }
    if (stageMain.hasAttribute("data-renovel-reader-vue")) {
      if (stageMain.getAttribute("data-renovel-reader-chapter-id") === chapterId) return Promise.resolve(true);
      if ((attempt || 0) < 3) {
        return new Promise(function (resolve) {
          window.setTimeout(function () { resolve(mergeReaderLoadChapter(index, title, (attempt || 0) + 1)); }, 35);
        });
      }
      return Promise.resolve(false);
    }
    var rewrite = chapter && (chapter.currentRewrite || chapter.current_rewrite || {});
    var key = [projectId, chapterId, chapter && (chapter.sourceHash || chapter.source_hash) || "", rewrite.resultHash || rewrite.result_hash || ""].join("|");
    var requestSequence = ++mergeReaderLoadSequence;
    mergeReaderContentState.projectId = projectId;
    mergeReaderContentState.chapterId = chapterId;
    mergeReaderContentState.loading = chapterId;
    stageMain.setAttribute("data-renovel-reader-loading", "true");
    // The parent bridge owns the bounded, version-aware body cache. Keep
    // only in-flight requests here so stale navigation metadata cannot pin a
    // superseded rewrite in the iframe for the lifetime of the project.
    var request = mergeReaderBodyInflight.get(key) || Promise.resolve(bridge().invoke("get_chapter_reader_content", { id: chapterId, projectId: projectId })).finally(function () { mergeReaderBodyInflight.delete(key); });
    mergeReaderBodyInflight.set(key, request);
    return request.then(function (response) {
      if (!response || !response.success || !response.data) return false;
      if (requestSequence !== mergeReaderLoadSequence || currentProjectId() !== projectId || !isMergeOutputView()) return false;
      return mergeReaderRenderContent(response.data, chapter);
    }).catch(function () { return false; }).finally(function () {
      if (mergeReaderContentState.chapterId === chapterId) {
        mergeReaderContentState.loading = null;
        stageMain.removeAttribute("data-renovel-reader-loading");
      }
    });
  }

  function mergeReaderSelectChapter(index) {
    var projectId = currentProjectId();
    var chapters = mergeReaderChapterOrderState.projectId === projectId ? mergeReaderChapterOrderState.chapters : null;
    var chapter = chapters && chapters[index];
    var title = mergeReaderChapterTitle(chapter);
    if (!title) return;
    // Keep Vue's selectedChapter in sync when the virtualized item is mounted.
    // The direct reader request below is the reliable fallback for Android
    // WebView instances where the recycled item is not present in the DOM.
    var chapterId = mergeReaderChapterId(chapter);
    mergeReaderSaveProgress(projectId, chapterId, index);
    if (!mergeReaderClickChapter(title, chapterId)) mergeReaderRevealAndClick(index, title, chapterId);
    void mergeReaderLoadChapter(index, title, 0);
  }

  function mergeReaderRevealAndClick(index, title, chapterId) {
    var moved = mergeReaderScrollToChapter(index, title, chapterId);
    var attempts = 0;
    var find = function () {
      if (mergeReaderClickChapter(title, chapterId)) return;
      attempts += 1;
      if (attempts < 30) {
        // The paged component renders its ten rows asynchronously after the
        // event. The virtual-list fallback also benefits from a second wake-up
        // when a recycled row has not appeared yet.
        if (!moved) mergeReaderScrollToChapter(index, title, chapterId);
        window.setTimeout(find, 40);
      }
    };
    find();
  }

  function mergeReaderNavigate(direction) {
    var stageMain = document.querySelector("[data-renovel-reading-view=merge]");
    if (!stageMain) return;
    var title = roleText(stageMain.querySelector(".chapter-title"));
    var projectId = currentProjectId();
    if (!projectId) return;
    var chapters = mergeReaderChapterOrderState.projectId === projectId ? mergeReaderChapterOrderState.chapters : null;
    if (chapters === null) {
      mergeReaderChapterOrder(projectId).then(function () { mergeReaderNavigate(direction); });
      return;
    }
    var currentIndex = mergeReaderChapterOrderIndex(chapters, title, stageMain.getAttribute("data-renovel-reader-chapter-id"));
    var target = currentIndex + direction;
    if (currentIndex < 0 || target < 0 || target >= chapters.length) return;
    var targetTitle = mergeReaderChapterTitle(chapters[target]);
    if (!targetTitle) return;
    mergeReaderSelectChapter(target);
  }

  function mergeReaderNavigation(contentRoot, title) {
    var navigation = contentRoot.querySelector(".chapter-reader-nav");
    if (!navigation) {
      navigation = document.createElement("nav");
      navigation.className = "chapter-reader-nav";
      navigation.setAttribute("aria-label", "章节阅读导航");
      var previous = document.createElement("button");
      previous.type = "button";
      previous.className = "m-btn ghost chapter-reader-prev";
      previous.setAttribute("aria-label", "上一章");
      previous.textContent = "上一章";
      previous.addEventListener("click", function () { mergeReaderNavigate(-1); });
      var next = document.createElement("button");
      next.type = "button";
      next.className = "m-btn ghost chapter-reader-next";
      next.setAttribute("aria-label", "下一章");
      next.textContent = "下一章";
      next.addEventListener("click", function () { mergeReaderNavigate(1); });
      navigation.appendChild(previous);
      navigation.appendChild(next);
      contentRoot.appendChild(navigation);
    }
    var projectId = currentProjectId();
    var chapters = mergeReaderChapterOrderState.projectId === projectId ? mergeReaderChapterOrderState.chapters : null;
    if (projectId && chapters === null) {
      mergeReaderChapterOrder(projectId).then(function () {
        if (isMergeOutputView()) syncMergeReader();
      });
    }
    var stageMain = contentRoot.closest(".stage-main-view");
    var currentIndex = chapters === null ? -1 : mergeReaderChapterOrderIndex(chapters, title, stageMain && stageMain.getAttribute("data-renovel-reader-chapter-id"));
    var previousButton = navigation.querySelector(".chapter-reader-prev");
    var nextButton = navigation.querySelector(".chapter-reader-next");
    if (previousButton) previousButton.disabled = currentIndex <= 0;
    if (nextButton) nextButton.disabled = currentIndex < 0 || currentIndex >= (chapters ? chapters.length : 1) - 1;
    return navigation;
  }

  function syncMergeReader() {
    var stageMain = document.querySelector(".stage-main-view");
    var prose = stageMain && stageMain.querySelector(".prose-content");
    var mergeView = isMergeOutputView();
    if (!mergeView) {
      if (mergeReaderRestoreTimer) {
        window.clearTimeout(mergeReaderRestoreTimer);
        mergeReaderRestoreTimer = 0;
      }
      mergeReaderRestoreState = { projectId: "", attempted: false, inFlight: false, lastMismatchKey: "" };
      mergeReaderProjectIdState = { id: "", loading: null };
      Array.prototype.slice.call(document.querySelectorAll("[data-renovel-reading-view=merge]")).forEach(function (root) {
        root.removeAttribute("data-renovel-reading-view");
        var navigation = root.querySelector(".chapter-reader-nav");
        if (navigation && navigation.parentNode) navigation.parentNode.removeChild(navigation);
      });
      return;
    }
    if (!stageMain) {
      // StageDetailMerge renders the chapter navigation and an empty
      // "select a chapter" shell before Vue has a selected chapter. Restore
      // the saved selection at that point so a fresh launch does not wait for
      // a prose mutation that can never arrive until a chapter is selected.
      if (document.querySelector(".stage-container")) {
        mergeReaderRestoreLastChapter();
        mergeReaderScheduleRestore();
      }
      return;
    }
    // The merge stage initially renders only the empty "select a chapter"
    // shell. Restore must run before a prose node exists; otherwise a clean
    // reopen has no MutationObserver event that could ever trigger the saved
    // chapter load.
    if (!prose) {
      mergeReaderRestoreLastChapter();
      mergeReaderScheduleRestore();
      return;
    }
    var contentRoot = prose.parentNode;
    if (!contentRoot) return;
    removeSceneDecorations(prose);
    installMergeReaderStyles();
    stageMain.setAttribute("data-renovel-reading-view", "merge");
    contentRoot.setAttribute("data-renovel-reading-view", "merge");
    var title = roleText(stageMain.querySelector(".chapter-title"));
    mergeReaderNavigation(contentRoot, title);
    mergeReaderRestoreLastChapter();
  }

  function liveMergeReader(projectId, chapterId) {
    var stage = document.querySelector(".stage-main-view[data-renovel-reader-vue]");
    return stage && stage.getAttribute("data-renovel-reader-vue") === projectId
      && stage.getAttribute("data-renovel-reader-chapter-id") === chapterId ? stage : null;
  }

  function readingScroller(prose) {
    for (var node = prose.parentElement; node && node !== document.body; node = node.parentElement) {
      if (node.scrollHeight > node.clientHeight && /auto|scroll/.test(window.getComputedStyle(node).overflowY)) return node;
    }
    return document.scrollingElement || document.documentElement;
  }

  function readingViewportTop(scroller) {
    var documentScroller = document.scrollingElement || document.documentElement;
    return scroller === documentScroller ? 0 : scroller.getBoundingClientRect().top + scroller.clientTop;
  }

  function installVueMergeScroll() {
    window.__RENOVEL_MERGE_SCROLL__ = {
      capture: function (projectId, chapterId) {
        var prose = liveMergeReader(projectId, chapterId)?.querySelector(".prose-content");
        if (!prose) return null;
        var scroller = readingScroller(prose);
        var top = readingViewportTop(scroller);
        var paragraphs = Array.from(prose.querySelectorAll("p.paragraph"));
        var ordinal = paragraphs.findIndex(function (paragraph) { return paragraph.getBoundingClientRect().bottom > top; });
        var paragraph = paragraphs[ordinal];
        return {
          text: paragraph?.textContent?.trim().slice(0, 96) || "",
          ordinal: ordinal,
          offset: paragraph ? paragraph.getBoundingClientRect().top - top : 0,
          fraction: scroller.scrollTop / Math.max(1, scroller.scrollHeight - scroller.clientHeight),
        };
      },
      restore: function (projectId, chapterId, position) {
        var stage = liveMergeReader(projectId, chapterId);
        window.requestAnimationFrame(function () {
          var next = liveMergeReader(projectId, chapterId);
          if (!next || next !== stage && stage?.isConnected) return;
          if (!position) {
            mergeReaderResetContentScroll();
            return;
          }
          var prose = next.querySelector(".prose-content");
          if (!prose) return;
          var scroller = readingScroller(prose);
          var paragraphs = Array.from(prose.querySelectorAll("p.paragraph"));
          var closest = null;
          var distance = Infinity;
          if (position.text) paragraphs.forEach(function (paragraph, index) {
            if (paragraph.textContent.trim().slice(0, 96) === position.text && Math.abs(index - position.ordinal) < distance) {
              closest = paragraph;
              distance = Math.abs(index - position.ordinal);
            }
          });
          if (closest) {
            scroller.scrollTop += closest.getBoundingClientRect().top - readingViewportTop(scroller) - position.offset;
          } else {
            scroller.scrollTop = position.fraction * Math.max(0, scroller.scrollHeight - scroller.clientHeight);
          }
        });
      },
    };
  }

  // A small explicit navigation adapter for the independent native audio session.
  // Reader navigation never sends pause/start commands or rewrites listening progress.
  function installListeningReaderAdapter() {
  window.__RENOVEL_READER__ = {
    context: async function () {
      if (!isMergeOutputView()) return null;
      var projectId = await mergeReaderResolveProjectId();
      if (!projectId) return null;
      var chapters = await mergeReaderChapterOrder(projectId);
      var stage = document.querySelector(".stage-main-view");
      var title = roleText(stage && stage.querySelector(".chapter-title"));
      var id = stage && stage.getAttribute("data-renovel-reader-chapter-id");
      var identified = (chapters || []).find(function (chapter) { return mergeReaderChapterId(chapter) === id; });
      if (identified && mergeReaderChapterTitle(identified) !== title) id = "";
      var index = mergeReaderChapterOrderIndex(chapters, title, id);
      return index < 0 ? null : { projectId: projectId, chapterId: mergeReaderChapterId(chapters[index]) };
    },
    open: async function (projectId, chapterId) {
      if (currentProjectId() !== projectId) location.hash = "#/progress/" + encodeURIComponent(projectId);
      for (var attempt = 0; attempt < 80; attempt++) {
        var node = Array.prototype.find.call(document.querySelectorAll(".stage-node"), function (item) { return roleText(item.querySelector(".label-text")).indexOf("合并输出") >= 0; });
        if (node && !node.classList.contains("is-active")) node.click();
        if (node && isMergeOutputView() && currentProjectId() === projectId) break;
        await new Promise(function (resolve) { setTimeout(resolve, 50); });
      }
      if (!isMergeOutputView() || currentProjectId() !== projectId) throw new Error("无法打开合并输出，请从项目中进入合并输出页");
      var chapters = await mergeReaderChapterOrder(projectId);
      var index = (chapters || []).findIndex(function (chapter) { return mergeReaderChapterId(chapter) === chapterId; });
      if (index < 0) throw new Error("正在朗读的章节已不存在");
      mergeReaderSelectChapter(index);
      // Wait for the final delayed reader scroll reset before sentence positioning.
      for (var wait = 0; wait < 100; wait++) {
        await new Promise(function (resolve) { setTimeout(resolve, 50); });
        var stage = document.querySelector(".stage-main-view");
        if (stage && stage.getAttribute("data-renovel-reader-chapter-id") === chapterId && !mergeReaderContentState.loading) {
          await new Promise(function (resolve) { setTimeout(resolve, 220); }); return;
        }
      }
      throw new Error("章节加载超时，请重试");
    }
  };

  }

  var sceneAnnotationRequestSequence = 0;
  var sceneAnnotationChapterClickInstalled = false;

  function sceneChapterId(value) {
    if (!value || typeof value !== "object") return "";
    return plain(value.id || value.chapterId || value.chapter_id);
  }

  function sceneMarkerChapterId(value) {
    if (!value || typeof value !== "object") return "";
    var source = value.source && typeof value.source === "object" ? value.source : {};
    var chapter = value.chapter && typeof value.chapter === "object" ? value.chapter : {};
    return plain(
      value.chapterId || value.chapter_id || value.chapterID
        || source.chapterId || source.chapter_id || source.chapterID
        || chapter.id || chapter.chapterId || chapter.chapter_id,
    );
  }

  function sceneMarkersForChapter(markers, chapterId) {
    if (!Array.isArray(markers) || !chapterId) return Array.isArray(markers) ? markers : [];
    var withChapterId = markers.filter(function (marker) { return Boolean(sceneMarkerChapterId(marker)); });
    if (!withChapterId.length) return markers;
    return markers.filter(function (marker) {
      var markerChapterId = sceneMarkerChapterId(marker);
      return !markerChapterId || markerChapterId === chapterId;
    });
  }

  function clearSceneAnnotationDecorations(prose) {
    if (!prose) return;
    var parent = prose.parentNode;
    var scope = parent || prose;
    Array.prototype.slice.call(scope.querySelectorAll(".renovel-scene-annotations")).forEach(function (panel) {
      if (panel.parentNode) panel.parentNode.removeChild(panel);
    });
    Array.prototype.slice.call(scope.querySelectorAll(".renovel-scene-label")).forEach(function (label) {
      if (label.parentNode) label.parentNode.removeChild(label);
    });
    Array.prototype.slice.call(scope.querySelectorAll(".renovel-scene-match")).forEach(function (paragraph) {
      if (paragraph.classList && typeof paragraph.classList.remove === "function") paragraph.classList.remove("renovel-scene-match");
    });
    prose.removeAttribute("data-renovel-scene-key");
    prose.removeAttribute("data-renovel-scene-loading");
    prose.removeAttribute("data-renovel-scene-loading-key");
  }

  function sceneAnnotationSelection(titleElement) {
    var stageMain = document.querySelector(".stage-main-view");
    var activeItem = document.querySelector(
      ".chapter-navigation .chapter-item.chapter-active[data-chapter-id],"
        + ".chapter-navigation .chapter-item.is-active[data-chapter-id],"
        + ".chapter-navigation .chapter-item[data-chapter-id][aria-current='true']",
    );
    var activeChapterId = activeItem && activeItem.getAttribute("data-chapter-id");
    var chapterId = plain(
      activeChapterId
        || stageMain && (stageMain.getAttribute("data-renovel-scene-chapter-id") || stageMain.getAttribute("data-renovel-reader-chapter-id")),
    );
    if (stageMain && activeChapterId) stageMain.setAttribute("data-renovel-scene-chapter-id", String(activeChapterId));
    var title = String(titleElement && titleElement.textContent || "").trim();
    return { chapterId: chapterId, title: title };
  }

  function sceneAnnotationRequestIsCurrent(request) {
    if (!request || request.sequence !== sceneAnnotationRequestSequence || isMergeOutputView()) return false;
    var prose = document.querySelector(".prose-content");
    var titleElement = document.querySelector(".stage-main-view .chapter-title");
    if (prose !== request.prose || currentProjectId() !== request.projectId || !titleElement) return false;
    var selection = sceneAnnotationSelection(titleElement);
    var expectedChapterId = request.chapterId || request.resolvedChapterId;
    if (expectedChapterId && selection.chapterId && expectedChapterId !== selection.chapterId) return false;
    return selection.title === request.title;
  }

  function installSceneAnnotationChapterClicks() {
    if (sceneAnnotationChapterClickInstalled || !document.body) return;
    sceneAnnotationChapterClickInstalled = true;
    document.addEventListener("click", function (event) {
      var target = event.target && event.target.closest ? event.target.closest(".chapter-navigation .chapter-item[data-chapter-id]") : null;
      if (!target) return;
      var stageMain = document.querySelector(".stage-main-view");
      var prose = document.querySelector(".prose-content");
      var chapterId = plain(target.getAttribute("data-chapter-id"));
      if (!chapterId) return;
      if (stageMain) stageMain.setAttribute("data-renovel-scene-chapter-id", chapterId);
      sceneAnnotationRequestSequence += 1;
      if (prose) {
        clearSceneAnnotationDecorations(prose);
      }
      scheduleSceneAnnotations();
    }, true);
  }

  function addSceneAnnotations() {
    var prose = document.querySelector(".prose-content");
    if (isMergeOutputView()) {
      removeSceneDecorations(prose);
      return;
    }
    var titleElement = document.querySelector(".stage-main-view .chapter-title");
    var projectId = currentProjectId();
    if (!prose || !titleElement || !projectId) return;
    var selection = sceneAnnotationSelection(titleElement);
    var title = selection.title;
    var requestedChapterId = selection.chapterId;
    var key = projectId + "|" + (requestedChapterId || title);
    var previousLoadingKey = prose.getAttribute("data-renovel-scene-loading-key");
    if (prose.getAttribute("data-renovel-scene-key") === key) return;
    if (prose.getAttribute("data-renovel-scene-loading") === "1" && previousLoadingKey === key) return;
    var requestSequence = ++sceneAnnotationRequestSequence;
    var request = {
      sequence: requestSequence,
      projectId: projectId,
      chapterId: requestedChapterId,
      resolvedChapterId: requestedChapterId,
      title: title,
      prose: prose,
    };
    installSceneAnnotationStyles();
    // Clear decorations before marking the new request. The cleanup helper
    // also clears the old loading/key attributes, which prevents a recycled
    // prose node from suppressing the new chapter's request.
    clearSceneAnnotationDecorations(prose);
    var proseParent = markSceneAnnotationFlow(prose);
    if (!proseParent) {
      return;
    }
    prose.setAttribute("data-renovel-scene-loading", "1");
    prose.setAttribute("data-renovel-scene-loading-key", key);
    bridge().invoke("get_project", { id: projectId }).then(async function (response) {
      if (!sceneAnnotationRequestIsCurrent(request)) return;
      var data = response && response.success ? response.data || {} : {};
      var chapters = Array.isArray(data.chapters) ? data.chapters : [];
      var chapter = requestedChapterId
        ? chapters.find(function (item) { return sceneChapterId(item) === requestedChapterId; })
        : chapters.find(function (item) { return plain(item && item.title) === title; });
      if (!chapter && requestedChapterId) {
        var direct = await bridge().invoke("get_chapter", { id: requestedChapterId, projectId: projectId });
        if (direct && direct.success) chapter = direct.data;
      }
      if (!sceneAnnotationRequestIsCurrent(request)) return;
      var chapterId = sceneChapterId(chapter);
      var resolvedChapterId = requestedChapterId || chapterId;
      request.resolvedChapterId = resolvedChapterId;
      // Keep the selection key used to start this request. A title-only
      // renderer still has no chapter ID on the next observer pass; changing
      // the key after lookup would make our own panel insertion reload it.
      var initialReason = chapter && chapter.rewriteReason;
      var initialMarkers = initialReason && Array.isArray(initialReason.markers) ? initialReason.markers : [];
      if (!initialMarkers.length && chapter && chapter.id) {
        var detail = await bridge().invoke("get_chapter", { id: chapter.id, projectId: projectId });
        if (detail && detail.success) chapter = detail.data;
        if (!sceneAnnotationRequestIsCurrent(request)) return;
      }
      var reason = chapter && chapter.rewriteReason;
      var markers = sceneMarkersForChapter(reason && reason.markers, request.resolvedChapterId || sceneChapterId(chapter));
      if (!markers.length) {
        if (!sceneAnnotationRequestIsCurrent(request)) return;
        prose.removeAttribute("data-renovel-scene-loading");
        prose.removeAttribute("data-renovel-scene-loading-key");
        prose.setAttribute("data-renovel-scene-key", key);
        return;
      }
      var chapterIdForContent = request.resolvedChapterId || sceneChapterId(chapter);
      var originalRequest = chapterIdForContent
        ? Promise.resolve(bridge().invoke("get_chapter_original_content", { id: chapterIdForContent, projectId: projectId })).catch(function () { return null; })
        : Promise.resolve(null);
      return originalRequest.then(function (originalResponse) {
        if (!sceneAnnotationRequestIsCurrent(request)) return;
        var originalData = originalResponse && originalResponse.success ? originalResponse.data || {} : {};
        var original = plain(originalData.content || originalData.originalContent || chapter.originalContent || chapter.content);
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
          var needle = sceneMarkerText(item, original);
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
        if (!sceneAnnotationRequestIsCurrent(request)) {
          clearSceneAnnotationDecorations(prose);
          return;
        }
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
          var snippet = sceneMarkerText(item, original) || "未找到可显示的原文片段";
          text.textContent = snippet + (item.reviewRequired ? "（待修复定位）" : "");
          row.appendChild(tag);
          row.appendChild(text);
          panel.appendChild(row);
        });
        proseParent.insertBefore(panel, prose);
        panel.setAttribute("data-renovel-scene-panel", "flow");
        prose.removeAttribute("data-renovel-scene-loading");
        prose.removeAttribute("data-renovel-scene-loading-key");
        prose.setAttribute("data-renovel-scene-key", key);
      });
    }).catch(function () {
      if (sceneAnnotationRequestIsCurrent(request)) {
        prose.removeAttribute("data-renovel-scene-loading");
        prose.removeAttribute("data-renovel-scene-loading-key");
      }
    });
  }

  var annotationTimer = 0;
  var mergeReaderChapterClickInstalled = false;
  function installMergeReaderChapterClicks() {
    if (mergeReaderChapterClickInstalled || !document.body) return;
    mergeReaderChapterClickInstalled = true;
    // Capture the click before the virtual list recycles its row. The legacy
    // Vue handler still receives the event; this listener only supplies a
    // direct, project-aware content load so Android never depends on a
    // particular WebView exposing Vue component internals.
    document.addEventListener("click", function (event) {
      var target = event.target && event.target.closest ? event.target.closest(".chapter-navigation .chapter-item") : null;
      if (!target || !isMergeOutputView()) return;
      var title = roleText(target.querySelector(".chapter-title"));
      var chapterId = target.getAttribute("data-chapter-id");
      if (!title) return;
      var loadForProject = function (projectId) {
        if (!projectId || !isMergeOutputView()) return;
        var chapters = mergeReaderChapterOrderState.projectId === projectId ? mergeReaderChapterOrderState.chapters : null;
        if (chapters === null) {
          mergeReaderChapterOrder(projectId).then(function () {
            if (isMergeOutputView()) {
              var resolved = mergeReaderChapterOrderIndex(mergeReaderChapterOrderState.chapters, title, chapterId);
              if (resolved >= 0) {
                mergeReaderSaveProgress(projectId, chapterId || mergeReaderChapterId(mergeReaderChapterOrderState.chapters[resolved]), resolved);
                void mergeReaderLoadChapter(resolved, title, 0);
              }
            }
          });
          return;
        }
        var index = mergeReaderChapterOrderIndex(chapters, title, chapterId);
        if (index >= 0) {
          mergeReaderSaveProgress(projectId, chapterId || mergeReaderChapterId(chapters[index]), index);
          window.setTimeout(function () { void mergeReaderLoadChapter(index, title, 0); }, 0);
        }
      };
      var projectId = currentProjectId();
      if (projectId) loadForProject(projectId);
      else void mergeReaderResolveProjectId().then(loadForProject);
    }, true);
  }
  function scheduleSceneAnnotations() {
    if (annotationTimer) window.clearTimeout(annotationTimer);
    annotationTimer = window.setTimeout(function () {
      annotationTimer = 0;
      addSceneAnnotations();
      syncMergeReader();
    }, 180);
  }
  function startSceneAnnotations() {
    try {
      if (!document.body) return;
      new MutationObserver(scheduleSceneAnnotations).observe(document.body, { childList: true, subtree: true });
      installSceneAnnotationChapterClicks();
      installMergeReaderChapterClicks();
      installMergeReaderScrollMemory();
      installVueMergeScroll();
      installListeningReaderAdapter();
      window.addEventListener("hashchange", scheduleSceneAnnotations);
      scheduleSceneAnnotations();
      // The legacy Vue stage can replace the workbench root without emitting
      // a mutation in this isolated iframe. A small lifecycle poll makes the
      // reopen restore reliable when the merge stage appears after the first
      // observer pass (and is harmless once the reader is mounted).
      window.setInterval(function () {
        if (!isMergeOutputView()) return;
        var stageMain = document.querySelector(".stage-main-view");
        if (!stageMain || !stageMain.hasAttribute("data-renovel-reading-view")) syncMergeReader();
      }, 300);
    } catch (_) {}
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", startSceneAnnotations, { once: true });
  else startSceneAnnotations();
})();
