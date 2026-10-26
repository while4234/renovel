import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { IllustrationClient } from "./client";
import type { GenerationMode, IllustrationBatchOptions } from "./types";
import { EMPTY_CATEGORY_CATALOG, loadRandomRules, parseSceneCount, reconcileRandomRules, saveRandomRules, selectionSummary, selectRandomScenes, type SelectionSummary } from "./batch-selection";

export function RandomSelectionDialog({ projectId, client, mode, options, host, onClose, onApplied }: {
  projectId: string; client: IllustrationClient; mode: GenerationMode; options: IllustrationBatchOptions; host: HTMLElement;
  onClose: () => void;
  onApplied: (options: IllustrationBatchOptions, ids: Set<string>, summary: SelectionSummary) => void;
}) {
  const [initial] = useState(() => reconcileRandomRules(loadRandomRules(projectId), options.sceneCategoryCatalog ?? EMPTY_CATEGORY_CATALOG));
  const [countText, setCountText] = useState(String(initial.rules.count));
  const [rules, setRules] = useState(initial.rules);
  const [currentOptions, setCurrentOptions] = useState(options);
  const [notice, setNotice] = useState(initial.notice);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const dialog = useRef<HTMLElement>(null);
  const countInput = useRef<HTMLInputElement>(null);
  const mounted = useRef(true);
  const closeRef = useRef(onClose); closeRef.current = onClose;
  const count = parseSceneCount(countText);
  const categories = currentOptions.sceneCategoryCatalog?.categories ?? [];
  const summary = selectionSummary(currentOptions.scenes, mode, count ?? 1, rules.skipIllustratedChapters);

  useEffect(() => {
    mounted.current = true;
    const parent = host.querySelector<HTMLElement>(".ri-batch-modal-mask");
    const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    parent?.setAttribute("inert", ""); parent?.setAttribute("aria-hidden", "true");
    countInput.current?.focus({ preventScroll: true });
    const keydown = (event: KeyboardEvent) => {
      if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); closeRef.current(); }
      if (event.key !== "Tab" || !dialog.current) return;
      const controls = [...dialog.current.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), select:not(:disabled), [tabindex="0"]')];
      const first = controls[0], last = controls.at(-1);
      if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); }
      else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); }
    };
    document.addEventListener("keydown", keydown, true);
    return () => {
      mounted.current = false;
      document.removeEventListener("keydown", keydown, true);
      parent?.removeAttribute("inert"); parent?.removeAttribute("aria-hidden");
      if (previousFocus?.isConnected) previousFocus.focus({ preventScroll: true });
    };
  }, [host]);

  const editPriorities = (priorityIds: string[]) => { setRules(value => ({ ...value, priorityIds })); setError(""); };
  const move = (index: number, step: number) => {
    const ids = [...rules.priorityIds];
    [ids[index], ids[index + step]] = [ids[index + step], ids[index]];
    editPriorities(ids);
  };
  const apply = async () => {
    if (count === null || busy) return;
    setBusy(true); setError("");
    try {
      const fresh = await client.batchOptions(projectId);
      if (!mounted.current) return;
      setCurrentOptions(fresh);
      const checked = reconcileRandomRules({ ...rules, count }, fresh.sceneCategoryCatalog ?? EMPTY_CATEGORY_CATALOG);
      if (checked.notice) { setRules(checked.rules); setNotice(`${checked.notice}请确认后再次应用。`); return; }
      const result = selectRandomScenes(fresh.scenes, mode, checked.rules);
      if (!result.ids.size) { setError("当前没有可选场景，已保留原有勾选。请检查场景状态或生成模式。"); return; }
      saveRandomRules(projectId, checked.rules);
      onApplied(fresh, result.ids, result.summary);
    } catch (reason) {
      if (mounted.current) setError(`未能更新可选场景，已保留原有勾选。${reason instanceof Error ? reason.message : String(reason)}`);
    } finally { if (mounted.current) setBusy(false); }
  };

  return createPortal(<div className="ri-modal-mask ri-random-modal-mask" role="dialog" aria-modal="true" aria-labelledby="ri-random-title">
    <section className="ri-modal ri-random-modal" ref={dialog}>
      <header><div><p className="ri-eyebrow">应用到全部章节 · {mode === "image_to_image" ? "图生图" : "文生图"}</p><h2 id="ri-random-title">按章节随机选择</h2></div><button type="button" onClick={onClose}>关闭</button></header>
      <div className="ri-modal-content">
        <label className="ri-field"><span>每章场景数量</span><input ref={countInput} type="number" min={1} step={1} inputMode="numeric" value={countText} disabled={busy} aria-invalid={count === null} aria-describedby="ri-random-count-hint" onChange={event => setCountText(event.target.value)} /></label>
        <p id="ri-random-count-hint" className={count === null ? "ri-notice-error" : "ri-hint"}>{count === null ? "请输入大于 0 的整数。" : "每章共选这些场景；不足时按实际可选数量选择，无可选场景的章节自动跳过。"}</p>
        <label className="ri-random-skip"><input type="checkbox" checked={rules.skipIllustratedChapters} disabled={busy} onChange={event => setRules(value => ({ ...value, skipIllustratedChapters: event.target.checked }))} /><span>跳过已有插画的章节</span></label>
        <p className="ri-hint">勾选后，章节中只要有一个场景已有插画，就跳过整章。</p>
        <div className="ri-random-priority-heading"><h3>场景类型优先级</h3><button type="button" disabled={busy || rules.priorityIds.length >= categories.length} onClick={() => { const next = categories.find(category => !rules.priorityIds.includes(category.id)); if (next) editPriorities([...rules.priorityIds, next.id]); }}>添加优先级</button></div>
        <p className="ri-hint">按从上到下的顺序优先选取，不足时随机选择其他类型补足。同一类型内随机选择，不重复。</p>
        {!categories.length ? <p className="ri-notice">当前总结模板没有可用类别，可以直接进行完全随机选择。</p> : !rules.priorityIds.length ? <p className="ri-notice">尚未设置优先级，将从所有可选场景中随机选择。</p> : null}
        <div className="ri-random-priorities">{rules.priorityIds.map((id, index) => <div className="ri-random-priority" key={id}>
          <label className="ri-field"><span>第 {index + 1} 优先</span><select aria-label={`第${index + 1}优先场景类型`} value={id} disabled={busy} onChange={event => editPriorities(rules.priorityIds.map((value, i) => i === index ? event.target.value : value))}>{categories.filter(category => category.id === id || !rules.priorityIds.includes(category.id)).map(category => <option key={category.id} value={category.id}>{category.name}</option>)}</select><small className="ri-hint ri-random-category-name">{categories.find(category => category.id === id)?.name}</small></label>
          <div className="ri-actions"><button type="button" aria-label={`上移第${index + 1}优先级`} disabled={busy || index === 0} onClick={() => move(index, -1)}>上移</button><button type="button" aria-label={`下移第${index + 1}优先级`} disabled={busy || index === rules.priorityIds.length - 1} onClick={() => move(index, 1)}>下移</button><button type="button" aria-label={`删除第${index + 1}优先级`} disabled={busy} onClick={() => editPriorities(rules.priorityIds.filter(value => value !== id))}>删除</button></div>
        </div>)}</div>
        {notice ? <p className="ri-notice" role="status">{notice}</p> : null}
        <div className="ri-notice" aria-live="polite"><strong>预计选择</strong><p>{count !== null ? `${summary.chapters} 章 · ${summary.scenes} 个场景；${summary.insufficient} 章数量不足，${summary.skipped} 章无可选场景。` : "填写有效数量后显示预计结果。"}</p>{rules.skipIllustratedChapters ? <p>另跳过 {summary.illustrated} 章已有插画的章节。</p> : null}<p>应用后将替换当前勾选，之后仍可手动调整。不会直接开始生成。</p></div>
        {!summary.scenes ? <p className="ri-hint">当前模式和筛选规则下没有可选场景，可取消跳过选项或调整生成模式。</p> : null}
        {error ? <p className="ri-notice ri-notice-error" role="alert">{error}</p> : null}
      </div>
      <footer><button type="button" onClick={onClose}>取消</button><button type="button" className="ri-primary" disabled={busy || count === null || !summary.scenes} onClick={() => void apply()}>{busy ? "正在更新场景…" : "应用随机选择"}</button></footer>
    </section>
  </div>, host);
}
