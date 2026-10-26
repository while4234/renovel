import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { IllustrationClient } from "./client";
import type { BatchCharacterOption, CharacterBatchOptions } from "./types";
import { parseAppearanceThreshold, selectByAppearance } from "./character-batch-selection";
import { useIllustrationModal } from "./use-illustration-modal";

export function AppearanceSelectionDialog({ host, projectId, client, options, eligible, onClose, onApply }: {
  host: HTMLElement; projectId: string; client: IllustrationClient; options: CharacterBatchOptions;
  eligible: (row: BatchCharacterOption) => boolean; onClose: () => void;
  onApply: (fresh: CharacterBatchOptions, selected: Set<string>) => void;
}) {
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const dialog = useRef<HTMLElement>(null);
  const threshold = parseAppearanceThreshold(text);
  const count = threshold === null ? null : selectByAppearance(options.characterOptions, threshold, eligible).size;
  useIllustrationModal(dialog, host, ".ri-character-batch-mask", onClose);
  const apply = async () => {
    if (threshold === null || busy) return;
    setBusy(true); setError("");
    try {
      const fresh = await client.characterBatchOptions(projectId);
      if (dialog.current?.isConnected) onApply(fresh, selectByAppearance(fresh.characterOptions, threshold, eligible));
    } catch (reason) { if (dialog.current?.isConnected) setError(`读取角色失败，原勾选保持不变。${reason instanceof Error ? reason.message : String(reason)}`); }
    finally { if (dialog.current?.isConnected) setBusy(false); }
  };
  return createPortal(<div className="ri-modal-mask ri-random-modal-mask ri-appearance-modal-mask" role="dialog" aria-modal="true" aria-labelledby="ri-appearance-title"><section className="ri-modal ri-random-modal" ref={dialog}>
    <header><div><p className="ri-eyebrow">应用到全部页面</p><h2 id="ri-appearance-title">按出现率勾选</h2></div><button type="button" onClick={onClose}>关闭</button></header>
    <div className="ri-modal-content"><label className="ri-field"><span>出现率至少为（%）</span><input type="text" inputMode="decimal" value={text} disabled={busy} placeholder="例如 20 表示 20%" aria-invalid={Boolean(text) && threshold === null} aria-describedby="ri-appearance-hint" onChange={event => setText(event.target.value)} /></label>
      <p id="ri-appearance-hint" className="ri-hint">请输入 0～100，最多两位小数。出现率 = 出现章节数 ÷ 当前有效已总结章节数。</p>
      {text && threshold === null ? <p className="ri-notice-error">请输入有效的百分比。</p> : null}
      <div className="ri-notice" aria-live="polite">{count === null ? "填写后显示预计匹配人数。" : `预计勾选 ${count} 位角色。`}</div>
      <p className="ri-hint">确认后替换全部勾选，仅选中出现率大于等于此值的可选角色，之后仍可手动调整。此操作不会开始生成。</p>
      {error ? <p className="ri-notice-error" role="alert">{error}</p> : null}
    </div><footer><button type="button" onClick={onClose}>取消</button><button type="button" className="ri-primary" disabled={busy || threshold === null} onClick={() => void apply()}>{busy ? "正在更新角色…" : "确认勾选"}</button></footer>
  </section></div>, host);
}
