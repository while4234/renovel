(() => {
  const maxProjects = 256;
  let activeDialog;

  function element(tag, text, className) {
    const node = document.createElement(tag);
    if (text) node.textContent = text;
    if (className) node.className = className;
    return node;
  }

  function button(text, primary = false) {
    const node = element("button", text, primary ? "archive-primary" : "");
    node.type = "button";
    return node;
  }

  function dialog(title, submitLabel) {
    if (activeDialog?.open) return;
    const opener = document.activeElement;
    const modal = element("dialog", "", "project-archive-dialog");
    const heading = element("h2", title);
    heading.id = "project-archive-title";
    modal.setAttribute("aria-labelledby", heading.id);
    const header = element("header", "", "archive-header");
    const body = element("div", "", "archive-body");
    const fields = element("fieldset", "", "archive-fields");
    const status = element("p", "", "archive-status");
    const alert = element("p", "", "archive-error");
    status.setAttribute("role", "status");
    status.setAttribute("aria-live", "polite");
    alert.setAttribute("role", "alert");
    const footer = element("footer", "", "archive-footer");
    const close = button("关闭");
    const submit = button(submitLabel, true);
    close.addEventListener("click", () => modal.close());
    header.append(heading, close);
    body.append(fields, status, alert);
    footer.append(submit);
    modal.append(header, body, footer);
    modal.addEventListener("cancel", event => { if (close.disabled) event.preventDefault(); });
    modal.addEventListener("close", () => {
      modal.remove();
      if (activeDialog === modal) activeDialog = undefined;
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
    });
    document.body.append(modal);
    activeDialog = modal;
    return {
      modal, fields, status, alert, footer, submit,
      setBusy(busy) {
        modal.setAttribute("aria-busy", String(busy));
        fields.disabled = busy;
        close.disabled = busy;
        submit.disabled = busy;
      },
      async perform(message, operation, refresh) {
        if (close.disabled) return;
        this.setBusy(true);
        status.textContent = message;
        alert.textContent = "";
        try {
          await operation();
        } catch (error) {
          status.textContent = "";
          alert.textContent = error?.message || String(error);
        } finally {
          this.setBusy(false);
          refresh();
        }
      },
    };
  }

  function archiveBridge() {
    const actions = window.parent.__RENOVEL_WORKBENCH__?.projectArchives;
    if (!actions) throw new Error("项目包功能尚未加载，请刷新工作台。");
    return actions;
  }

  function openExport(projects, selectedId) {
    const panel = dialog("导出项目包", "生成 ZIP");
    if (!panel) return;
    const selection = new Set(projects.some(project => project.id === selectedId) ? [selectedId] : []);
    const hint = element("p", "勾选要带走的项目，打包为一个 ZIP。");
    const filter = element("input");
    filter.type = "search";
    filter.placeholder = "搜索项目名称";
    filter.setAttribute("aria-label", "搜索要打包的项目");
    const all = button("全选当前结果");
    const clear = button("清空选择");
    const list = element("div", "", "archive-list");
    list.setAttribute("role", "group");
    list.setAttribute("aria-label", "要打包的项目");
    const summary = element("span", "", "archive-count");
    summary.setAttribute("aria-live", "polite");
    const tools = element("div", "", "archive-toolbar");
    tools.append(all, clear);
    panel.fields.append(hint, filter, tools, list);
    panel.footer.prepend(summary);

    function matching() {
      const query = filter.value.trim().toLocaleLowerCase();
      return projects.filter(project => (project.name || "").toLocaleLowerCase().includes(query));
    }

    function updateSelection() {
      panel.submit.disabled = !selection.size || selection.size > maxProjects;
      clear.disabled = !selection.size;
      all.disabled = !matching().some(project => !selection.has(project.id));
      summary.textContent = selection.size > maxProjects
        ? "已选 " + selection.size + " 个，单包最多 " + maxProjects + " 个" : "已选 " + selection.size + " 个项目";
    }

    function render() {
      const rows = matching();
      list.replaceChildren(...rows.map(project => {
        const label = element("label", "", "archive-project");
        const check = element("input");
        check.type = "checkbox";
        check.checked = selection.has(project.id);
        check.addEventListener("change", () => {
          if (check.checked) selection.add(project.id);
          else selection.delete(project.id);
          updateSelection();
        });
        label.append(check, element("span", project.name));
        return label;
      }));
      if (!rows.length) list.append(element("p", "没有匹配的项目。"));
      updateSelection();
    }

    filter.addEventListener("input", render);
    all.addEventListener("click", () => { matching().forEach(project => selection.add(project.id)); render(); });
    clear.addEventListener("click", () => { selection.clear(); render(); });
    panel.submit.addEventListener("click", () => {
      const selected = projects.filter(project => selection.has(project.id)).map(project => project.id);
      void panel.perform("正在生成项目包…", async () => {
        const state = await archiveBridge().export(selected);
        if (state === "download") panel.modal.close();
        else panel.status.textContent = state === "saved" ? "项目包已保存。" : "已取消保存。";
      }, updateSelection);
    });
    render();
    panel.modal.showModal();
  }

  function openImport(refreshProjects) {
    const panel = dialog("导入项目包", "导入项目");
    if (!panel) return;
    const input = element("input");
    input.type = "file";
    input.accept = ".zip,application/zip";
    input.setAttribute("aria-label", "选择 ZIP 项目包");
    const results = element("ul", "", "archive-results");
    const models = element("p");
    panel.fields.append(element("p", "选择 RENovel 导出的 ZIP。项目以副本导入，重名时自动改名。"), input, results, models);
    const update = () => { panel.submit.disabled = !input.files?.[0]; };
    input.addEventListener("change", () => {
      panel.status.textContent = "";
      panel.alert.textContent = "";
      results.replaceChildren();
      models.textContent = "";
      update();
    });
    panel.submit.addEventListener("click", () => {
      const file = input.files?.[0];
      if (!file) return;
      void panel.perform("正在上传并导入项目包…", async () => {
        const projects = await archiveBridge().import(file);
        input.value = "";
        const count = projects.filter(project => !project.alreadyImported).length;
        const existing = projects.length - count;
        panel.status.textContent = [count && "已导入 " + count + " 个项目", existing && existing + " 个项目已导入过"]
          .filter(Boolean).join("，") + "。";
        results.replaceChildren(...projects.map(project => element("li", project.name)));
        if (projects.some(project => project.modelsNeedSetup)) {
          models.textContent = "继续创作前，请在项目设置检查模型绑定和密钥。";
        }
        try { await refreshProjects(projects); }
        catch { panel.alert.textContent = "项目已导入，请刷新工作台查看。"; }
      }, update);
    });
    update();
    panel.modal.showModal();
  }

  window.__RENOVEL_PROJECT_ARCHIVES__ = { openExport, openImport };
})();
