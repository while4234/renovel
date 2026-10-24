type RecordValue = Record<string, unknown>;
function record(value: unknown): RecordValue { return value && typeof value === "object" ? value as RecordValue : {}; }
const escapeHtml = (value: unknown): string => String(value ?? "").replace(/[&<>"']/g, character => ({ "&":"&amp;", "<":"&lt;", ">":"&gt;", '"':"&quot;", "'":"&#39;" })[character]!);

/** Only our block renderer produces HTML. Novel text and captions remain escaped. */
export async function illustrationReaderHtml(blocks: unknown[], assetUrl: (id: string) => Promise<string>, projectId?: string): Promise<string> {
  const html: string[] = [];
  for (const value of blocks) {
    const block = record(value);
    if (block.type === "text") {
      html.push(String(block.text ?? "").split(/\r?\n/).filter(line => line.trim()).map(line => `<p class="paragraph">${escapeHtml(line)}</p>`).join(""));
    } else if (block.type === "image") {
      const asset = record(block.asset);
      const url = await assetUrl(String(asset.id ?? ""));
      if (!url.startsWith("blob:")) throw new Error("正文插图必须从本地资产读取");
      const placementId = String(block.placementId ?? "");
      const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$/i;
      const controls = projectId && uuid.test(projectId) && uuid.test(placementId)
        ? `<div class="renovel-illustration-controls" data-project-id="${escapeHtml(projectId)}" data-placement-id="${escapeHtml(placementId)}"><button type="button" data-illustration-remove="open">移除插图</button><div class="renovel-illustration-remove-confirm" hidden><p>从正文移除此插图？图片仍保留在资产库中。</p><button type="button" data-illustration-remove="confirm">确认移除</button><button type="button" data-illustration-remove="cancel">取消</button></div><p class="renovel-illustration-remove-status" role="status" aria-live="polite"></p></div>` : "";
      html.push(`<figure class="renovel-inline-illustration"><img src="${escapeHtml(url)}" alt="${escapeHtml(block.caption || "章节插图")}" loading="lazy" />${block.caption ? `<figcaption>${escapeHtml(block.caption)}</figcaption>` : ""}${controls}</figure>`);
    }
  }
  return html.join("");
}
