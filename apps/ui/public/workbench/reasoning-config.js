(() => {
  "use strict";

  const labels = {
    default: "默认（由模型决定）",
    none: "关闭思考",
    low: "低",
    medium: "中",
    high: "高",
    xhigh: "超高",
    max: "最大",
  };
  const state = { value: "default", pending: false, modelId: "" };

  const normalize = (value) => String(value || "").trim().toLowerCase().replace(/[\s_/]+/g, "-");
  const stable = (value) => !["-preview", ":preview", "-beta", ":beta", "-experimental"].some((suffix) => value.endsWith(suffix));
  const contains = (model, keyword) => {
    const index = model.indexOf(keyword);
    if (index < 0) return false;
    const end = index + keyword.length;
    const boundary = (character) => !character || !/[a-z0-9]/i.test(character);
    return boundary(model[index - 1]) && boundary(model[end]);
  };
  const inferredOptions = (modelId) => {
    const model = normalize(modelId);
    if (!model || !stable(model)) return [];
    if (["claude-opus"].some((keyword) => contains(model, keyword))) return ["default", "low", "medium", "high", "xhigh", "max"];
    if (["deepseek-v4", "deepseek-flash", "deepseek-reasoner", "deepseek-r1"].some((keyword) => contains(model, keyword))) return ["default", "none", "low", "high", "max"];
    if (contains(model, "kimi-k3")) return ["default", "low", "high", "max"];
    if (["glm-4.5", "glm-4.6", "glm-5", "chatglm"].some((keyword) => contains(model, keyword))) return ["default", "none", "low", "medium", "high", "max"];
    if (["qwen3", "qwen-3", "qwen-plus-thinking", "qwen-turbo-thinking"].some((keyword) => contains(model, keyword))) return ["default", "none", "low", "medium", "high", "max"];
    if (contains(model, "gemini")) return ["default", "none", "low", "medium", "high", "max"];
    if (["gpt-5", "gpt-6", "o1", "o3", "o4", "codex"].some((keyword) => contains(model, keyword))) return ["default", "none", "low", "medium", "high", "xhigh", "max"];
    return [];
  };

  const catalogEntry = (modelId) => {
    const catalog = Array.isArray(window.__RENOVEL_MODEL_REASONING_CATALOG__) ? window.__RENOVEL_MODEL_REASONING_CATALOG__ : [];
    return catalog.map((item) => item && typeof item === "object" ? item : {}).find((item) => String(item.model || "").trim() === modelId);
  };

  const modelInput = (dialog) => dialog.querySelector(".model-select input, input[placeholder*='模型']");

  const modelIdFromDialog = (dialog) => {
    const inputValue = String(modelInput(dialog)?.value || "").trim();
    if (inputValue) return inputValue;
    const dialogText = String(dialog.textContent || "");
    const catalog = Array.isArray(window.__RENOVEL_MODEL_REASONING_CATALOG__)
      ? window.__RENOVEL_MODEL_REASONING_CATALOG__
      : [];
    // a-select keeps the selected model in its rendered label while its
    // search input can be empty. Recover the exact saved model from that
    // label so prefixed IDs such as openai-codex-oauth:gpt-5.6-sol still
    // reach the same capability resolver as typed model IDs.
    const renderedModel = catalog
      .map((item) => String(item?.model || "").trim())
      .find((model) => model && dialogText.includes(model));
    return renderedModel || "";
  };

  const render = () => {
    const dialog = document.querySelector(".model-dialog");
    if (!dialog) return;
    const modelId = modelIdFromDialog(dialog);
    const entry = catalogEntry(modelId);
    const options = entry && entry.reasoningSupported === false
      ? ["default"]
      : Array.isArray(entry?.reasoningOptions) && entry.reasoningOptions.length
        ? entry.reasoningOptions.map((value) => String(value))
        : inferredOptions(modelId);
    if (state.modelId !== modelId) {
      state.modelId = modelId;
      state.value = options.includes(String(entry?.reasoning || "default")) ? String(entry?.reasoning) : "default";
    }
    let host = dialog.querySelector("[data-renovel-reasoning]");
    if (!host) {
      host = document.createElement("div");
      host.dataset.renovelReasoning = "true";
      host.className = "form-field renovel-reasoning-field";
      const anchor = dialog.querySelector(".params-grid")?.parentElement || dialog.querySelector(".form-section:last-child") || dialog;
      anchor.insertBefore(host, anchor.querySelector(".params-grid") || null);
    }
    const signature = `${modelId}|${options.join(",")}|${String(entry?.reasoning || "default")}|${state.value}`;
    if (host.dataset.signature === signature) return;
    host.dataset.signature = signature;
    host.replaceChildren();
    const label = document.createElement("label");
    label.className = "field-label";
    label.textContent = "思考深度";
    host.appendChild(label);
    if (options.length <= 1) {
      state.value = "default";
      window.__RENOVEL_MODEL_REASONING__ = "default";
      const hint = document.createElement("span");
      hint.className = "field-hint";
      hint.textContent = "当前模型未识别到受支持的思考深度，保持模型默认行为。";
      host.appendChild(hint);
      return;
    }
    const select = document.createElement("select");
    select.className = "field-input renovel-reasoning-select";
    const current = options.includes(state.value) ? state.value : String(entry?.reasoning || "default");
    state.value = options.includes(current) ? current : "default";
    for (const option of options) {
      const item = document.createElement("option");
      item.value = option;
      item.textContent = labels[option] || option;
      item.selected = option === state.value;
      select.appendChild(item);
    }
    select.addEventListener("change", () => {
      state.value = select.value;
      window.__RENOVEL_MODEL_REASONING__ = state.value;
    });
    host.appendChild(select);
    const hint = document.createElement("span");
    hint.className = "field-hint";
    hint.textContent = "已按模型 ID 关键词匹配能力；保存时会写入对应协议参数。";
    host.appendChild(hint);
    window.__RENOVEL_MODEL_REASONING__ = state.value;
  };

  window.__RENOVEL_MODEL_REASONING__ = "default";
  const schedule = () => {
    if (state.pending) return;
    state.pending = true;
    window.requestAnimationFrame(() => {
      state.pending = false;
      render();
    });
  };
  new MutationObserver(schedule).observe(document.documentElement, { childList: true, subtree: true });
  document.addEventListener("input", schedule, true);
  document.addEventListener("change", schedule, true);
  schedule();
})();
