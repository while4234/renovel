(function () {
  "use strict";
  var card = null, timer = 0;
  async function invoke(command, args) {
    var result = await window.parent.__RENOVEL_WORKBENCH__.invoke(command, args || {});
    if (!result || !result.success) throw new Error(result && result.error && result.error.message || "读取后台创作状态失败");
    return result.data;
  }
  function node(tag, text, className) {
    var element = document.createElement(tag); element.textContent = text;
    if (className) element.className = className;
    return element;
  }
  async function refresh() {
    clearTimeout(timer);
    if (!card || !card.isConnected) return;
    try {
      var status = await invoke("creation_background_status");
      if (!card || !card.isConnected) return;
      card.hidden = !status.supported;
      if (!status.supported) return;
      card.replaceChildren(node("h2", "熄屏后台创作"));
      card.append(node("p", status.active ? "正在保护创作任务，切换应用或熄屏后继续处理。" : "启动创作后自动开启后台保护，全部结束后自动关闭。", "renovel-update-status"));
      card.append(node("p", "支持小说总结与改写、图片生成、一键生成、智能合并。创作期间会显示常驻通知。", "renovel-update-hint"));
      card.append(node("p", status.batteryUnrestricted ? "电池：已允许不受限制的后台运行。" : "电池：仍受系统优化。长时间熄屏创作前，请在系统设置中允许 RENovel 后台运行或设为不优化。", "renovel-update-hint"));
      card.append(node("p", status.notificationsEnabled ? "通知：已开启。" : "通知：未开启，可在系统通知设置中开启以查看创作状态。", "renovel-update-hint"));
      if (status.message) card.append(node("p", status.message, "renovel-update-error"));
      var actions = node("div", "", "renovel-settings-actions");
      [["battery", "电池优化设置"], ["notifications", "通知设置"]].forEach(function (entry) {
        var button = node("button", entry[1], "secondary"); button.type = "button";
        button.onclick = async function () {
          button.disabled = true;
          try { await invoke("creation_background_settings", { kind: entry[0] }); }
          catch (error) { card.append(node("p", error.message, "renovel-update-error")); }
          finally { button.disabled = false; }
        };
        actions.append(button);
      });
      card.append(actions, node("p", "安卓 15 及以上对这类后台服务有累计时限；超长任务请定期返回应用。强制停止、重启手机或厂商省电限制仍可能中断，重新打开后检查进度再继续。", "renovel-update-hint"));
    } catch (error) {
      if (card && card.isConnected) { card.hidden = false; card.replaceChildren(node("h2", "熄屏后台创作"), node("p", error.message, "renovel-update-error")); }
    }
    if (card && card.isConnected) timer = setTimeout(refresh, 5000);
  }
  window.__RENOVEL_BACKGROUND_CREATION__ = { mount: function (element) { card = element; void refresh(); } };
  window.addEventListener("focus", function () { void refresh(); });
  document.addEventListener("visibilitychange", function () { if (!document.hidden) void refresh(); });
})();
