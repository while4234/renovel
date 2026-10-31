// Browser downloads may begin after click() returns or require another user
// gesture after an asynchronous export. Keep an attached, reusable link alive.
let dismissCurrentDownload: (() => void) | undefined;

export function downloadWebFile(data: Uint8Array, filename: string): void {
  const url = URL.createObjectURL(new Blob([data], { type: "application/octet-stream" }));
  showWebDownload(url, filename, () => URL.revokeObjectURL(url));
}

export function downloadWebExport(path: string, filename: string): void {
  // Same-origin navigation sends the existing HttpOnly session cookie. Keep
  // large TXT/EPUB bodies in the device's download manager, not fetch memory.
  showWebDownload(path, filename);
}

function showWebDownload(url: string, filename: string, release?: () => void): void {
  dismissCurrentDownload?.();
  const notice = document.createElement("section");
  notice.className = "web-download-notice";
  notice.setAttribute("role", "status");
  notice.setAttribute("aria-label", "文件下载");
  const title = document.createElement("strong");
  title.textContent = "文件已生成";
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  link.textContent = `下载 ${filename}`;
  const hint = document.createElement("p");
  hint.textContent = "若未自动下载，请点击文件名保存到本地。链接保留 5 分钟。";
  const close = document.createElement("button");
  close.type = "button";
  close.textContent = "关闭";
  close.setAttribute("aria-label", "关闭下载提示");

  let dismissed = false;
  const dismiss = () => {
    if (dismissed) return;
    dismissed = true;
    clearTimeout(expiry);
    notice.remove();
    if (dismissCurrentDownload === dismiss) dismissCurrentDownload = undefined;
    // Closing/replacing the notice must not abort a just-started download.
    if (release) setTimeout(release, 60_000);
  };
  const expiry = setTimeout(dismiss, 5 * 60_000);
  dismissCurrentDownload = dismiss;
  close.onclick = dismiss;
  notice.append(title, link, hint, close);
  document.body.appendChild(notice);
  link.click();
}
