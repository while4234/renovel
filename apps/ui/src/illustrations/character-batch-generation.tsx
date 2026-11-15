import { BatchImageRecovery } from "./image-recovery";
import { generationProgress, generatedCharacterItems } from "./batch-progress";
import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { asRecord, type CreateCharacterBatchInput, type IllustrationClient } from "./client";
import { AssetImage, Pager } from "./components";
import { IMAGE_STYLES, styleLabel } from "./state";
import { CHARACTER_BATCH_PAGE_SIZE, characterBatchSummary, characterUnavailableReason, pendingCharacterStyles, reconcileCharacterReferences } from "./character-batch-selection";
import { GenerationModeSelector, ImageDimensionFields, ImageStyleSelector, PromptTemplateSelector, type NamedOption } from "./generation-settings";
import { AppearanceSelectionDialog } from "./appearance-selection-dialog";
import { useCharacterDimensions } from "./use-character-dimensions";
import { useIllustrationModal } from "./use-illustration-modal";
import { createRequestId } from "../request-id";
import type { BatchCharacterOption, CharacterBatchOptions, GenerationMode, IllustrationBatch, ImageAsset, StyleId } from "./types";

function namedOptions(value: unknown): NamedOption[] {
  return (Array.isArray(value) ? value : []).map(asRecord).filter(item => item.id).map(item => ({ id: String(item.id), name: String(item.name ?? item.displayName ?? "未命名") }));
}
function statusLabel(status: string): string {
  return ({ queued: "等待中", prompting: "生成提示词", generating: "生成立绘", running: "批量生成中", cancelling: "正在取消", completed: "已完成", completed_with_failures: "部分失败", succeeded: "已完成", failed: "失败", cancelled: "已取消", unknown: "待核查", skipped: "已跳过" } as Record<string, string>)[status] ?? status;
}
function ReferencePreview({ asset, host, client, onClose }: { asset: ImageAsset; host: HTMLElement; client: IllustrationClient; onClose: () => void }) {
  const dialog = useRef<HTMLElement>(null);
  useIllustrationModal(dialog, host, ".ri-character-batch-mask", onClose);
  return createPortal(<div className="ri-modal-mask ri-random-modal-mask" role="dialog" aria-modal="true" aria-label="参考立绘预览"><section className="ri-modal ri-image-modal" ref={dialog}><header><h3>参考立绘预览</h3><button type="button" onClick={onClose}>关闭</button></header><div className="ri-modal-content"><AssetImage asset={asset} client={client} label="参考立绘原图" /><p>{styleLabel(asset.originStyleGroup)} · {asset.width}×{asset.height}</p></div></section></div>, host);
}

export function CharacterBatchGenerationDialog({ projectId, projectName, client, initialBatch, onClose, onStarted, onOpenCharacter }: {
  projectId: string; projectName: string; client: IllustrationClient; initialBatch?: IllustrationBatch | null;
  onClose: () => void; onStarted: (batch: IllustrationBatch) => void; onOpenCharacter: (id: string) => void;
}) {
  const [options, setOptions] = useState<CharacterBatchOptions | null>(null);
  const [templates, setTemplates] = useState<NamedOption[]>([]), [promptModels, setPromptModels] = useState<NamedOption[]>([]);
  const [mode, setMode] = useState<GenerationMode>("text_to_image");
  const [styles, setStyles] = useState<StyleId[]>(["photorealistic"]), [skipExisting, setSkipExisting] = useState(false);
  const [modelId, setModelId] = useState(""), [templateId, setTemplateId] = useState(""), [promptModelId, setPromptModelId] = useState("");
  const [concurrency, setConcurrency] = useState("2"), [promptAttempts, setPromptAttempts] = useState("2");
  const [selected, setSelected] = useState<Set<string>>(new Set()), [references, setReferences] = useState<Record<string, string>>({});
  const [page, setPage] = useState(1), [progressPage, setProgressPage] = useState(1);
  const [batch, setBatch] = useState<IllustrationBatch | null>(initialBatch ?? null);
  const [appearanceOpen, setAppearanceOpen] = useState(false), [preview, setPreview] = useState<ImageAsset | null>(null);
  const [loading, setLoading] = useState(true), [busy, setBusy] = useState(false), [loadAttempt, setLoadAttempt] = useState(0);
  const [error, setError] = useState(""), [notice, setNotice] = useState("");
  const dialog = useRef<HTMLElement>(null), submission = useRef<{ intent: string; id: string } | null>(null);
  const host = typeof document === "undefined" ? null : document.querySelector<HTMLElement>(".renovel-illustrations");
  const dimensions = useCharacterDimensions(client, batch ? "" : modelId);
  useIllustrationModal(dialog, host, ".ri-overlay-content", () => { if (!busy || batch) onClose(); });
  useEffect(() => { host?.setAttribute("data-ri-batch-modal-open", "true"); return () => host?.removeAttribute("data-ri-batch-modal-open"); }, [host]);
  useEffect(() => {
    let active = true; setLoading(true); setError("");
    void Promise.all([client.characterBatchOptions(projectId), client.command<{ models?: unknown[] }>("list_ai_models"), client.command<{ templates?: unknown[] }>("list_prompt_templates")]).then(([fresh, models, catalog]) => {
      if (!active) return;
      setOptions(fresh); setReferences(previous => reconcileCharacterReferences(fresh.characterOptions, previous));
      setModelId(fresh.defaults.imageModelId ?? ""); setPromptModelId(""); setTemplateId(fresh.defaults.promptTemplateId ?? "");
      setTemplates(namedOptions(catalog.templates));
      setPromptModels(namedOptions((models.models ?? []).filter(raw => { const row = asRecord(raw); return row.modelKind !== "image" && row.model_kind !== "image" && row.protocol !== "openai_images" && row.provider !== "custom_image"; })));
      const running = fresh.batches.find(item => ["queued", "running", "cancelling"].includes(item.status));
      if (!initialBatch && running) { setBatch(running); onStarted(running); }
    }).catch(reason => { if (active) setError(reason instanceof Error ? reason.message : String(reason)); }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [client, projectId, initialBatch?.id, onStarted, loadAttempt]);
  const models = useMemo(() => options?.models.filter(model => mode === "text_to_image" ? model.generationModelId : model.editModelId) ?? [], [options, mode]);
  useEffect(() => { if (!loading && !models.some(model => model.id === modelId)) setModelId(models[0]?.id ?? ""); }, [loading, models, modelId]);
  useEffect(() => {
    if (!batch || ["completed", "completed_with_failures", "cancelled"].includes(batch.status)) return;
    let active = true, pending = false;
    const timer = window.setInterval(() => {
      if (pending) return; pending = true;
      void client.getBatch(projectId, batch.id).then(next => { if (active) { setBatch(next); onStarted(next); setError(""); } }).catch(reason => { if (active) setError(`进度读取失败，可稍后重试。${reason instanceof Error ? reason.message : String(reason)}`); }).finally(() => { pending = false; });
    }, 2000);
    return () => { active = false; window.clearInterval(timer); };
  }, [batch?.id, batch?.status, client, projectId, onStarted]);

  const rows = options?.characterOptions ?? [];
  const unavailable = (row: BatchCharacterOption) => characterUnavailableReason(row, mode, styles, skipExisting);
  const selectable = rows.filter(row => !unavailable(row));
  const pages = Math.max(1, Math.ceil(rows.length / CHARACTER_BATCH_PAGE_SIZE)), currentPage = Math.min(page, pages);
  const visible = rows.slice((currentPage - 1) * CHARACTER_BATCH_PAGE_SIZE, currentPage * CHARACTER_BATCH_PAGE_SIZE);
  const summary = characterBatchSummary(rows, selected, mode, styles, skipExisting);
  const missingReferences = mode === "image_to_image" ? rows.filter(row => selected.has(row.character.id) && !row.portraits.some(asset => asset.id === references[row.character.id])).length : 0;
  const validNumber = (text: string, maximum: number) => /^\d+$/.test(text) && Number(text) >= 1 && Number(text) <= maximum;
  const limitsValid = validNumber(concurrency, 8) && validNumber(promptAttempts, 5);
  const modeSupported = !dimensions.modes.length || dimensions.modes.includes(mode);
  const canSubmit = !busy && !loading && Boolean(options) && dimensions.ready && modeSupported && limitsValid && summary.pending > 0 && !missingReferences && !rows.some(row => selected.has(row.character.id) && unavailable(row));
  const applyOptions = (fresh: CharacterBatchOptions) => { setOptions(fresh); setReferences(previous => reconcileCharacterReferences(fresh.characterOptions, previous)); setSelected(previous => new Set([...previous].filter(id => fresh.characterOptions.some(row => row.character.id === id)))); };
  const submit = async () => {
    if (!canSubmit) return;
    const body: Omit<CreateCharacterBatchInput, "requestId"> = { purpose: "character", mode, characterIds: [...selected].sort(), styleIds: mode === "text_to_image" ? IMAGE_STYLES.filter(style => styles.includes(style.id)).map(style => style.id) : [], skipExistingPortraits: mode === "text_to_image" && skipExisting,
      referenceAssetByCharacter: mode === "image_to_image" ? Object.fromEntries([...selected].sort().map(id => [id, references[id]])) : {}, imageModelId: modelId, promptModelId: promptModelId || null, promptTemplateId: templateId || null,
      requestedSize: dimensions.size, resolution: dimensions.resolution || null, concurrency: Number(concurrency), promptMaxAttempts: Number(promptAttempts), imageMaxAttempts: 1 };
    const intent = JSON.stringify(body);
    if (submission.current?.intent !== intent) submission.current = { intent, id: createRequestId() };
    setBusy(true); setError(""); setNotice("");
    try {
      const result = await client.createCharacterBatch(projectId, { ...body, requestId: submission.current.id });
      if (result.batch) { setBatch(result.batch); onStarted(result.batch); }
      else if (result.allSkipped) { setNotice("所选角色已具备全部所选风格，本次没有启动生成。"); applyOptions(await client.characterBatchOptions(projectId)); }
      else throw new Error("批次尚未确认，请重试核查同一请求。");
      submission.current = null;
    } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { setBusy(false); }
  };
  const cancel = async () => {
    if (!batch || busy) return; setBusy(true); setError("");
    try { const next = await client.cancelBatch(projectId, batch.id); setBatch(next); onStarted(next); }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { setBusy(false); }
  };
  const progress = batch ? generationProgress({ ...batch, purpose: "character" }) : null;
  const items = generatedCharacterItems(batch), progressPages = Math.max(1, Math.ceil(items.length / 10)), currentProgressPage = Math.min(progressPage, progressPages);
  if (!host) return null;
  return <>{createPortal(<div className="ri-modal-mask ri-batch-modal-mask ri-character-batch-mask" role="dialog" aria-modal="true" aria-labelledby="ri-character-batch-title"><section className="ri-modal ri-batch-modal ri-character-batch-modal" ref={dialog}>
    <header><div><p className="ri-eyebrow">{projectName} · 角色立绘</p><h2 id="ri-character-batch-title">{batch ? "角色立绘生成进度" : "一键生成角色立绘"}</h2></div><button type="button" disabled={busy && !batch} onClick={onClose}>关闭</button></header>
    <div className="ri-modal-content ri-character-batch-content">
      {batch ? <section className="ri-batch-progress"><div className="ri-batch-summary"><strong>已处理 {progress?.processed} / {progress?.total} 项</strong><span>{statusLabel(batch.status)}</span></div><p className="ri-hint">成功 {batch.succeeded} · 失败 {batch.failed} · 取消 {batch.cancelled} · 剩余 {progress?.remaining}</p><p className="ri-hint">仅展示本轮需要生成的角色立绘。新图保存为角色立绘版本，主立绘由你手动选择。关闭窗口后后台继续运行。</p>
        <div className="ri-batch-scene-status">{items.slice((currentProgressPage - 1) * 10, currentProgressPage * 10).map(item => <article key={item.id}><div><strong>{item.characterName} · {styleLabel(item.styleId ?? item.referenceStyleId)}</strong><span data-status={item.status}>{statusLabel(item.status)}</span></div><small>提示词 {item.promptAttempts} 次 · 生成操作 {item.imageAttempts} 次</small>{item.error ? <p className={item.status === "skipped" ? "ri-hint" : "ri-notice-error"}>{item.error}</p> : null}{item.error ? <BatchImageRecovery jobId={item.imageJobId} projectId={projectId} client={client} /> : null}{item.assetId ? <button type="button" onClick={() => onOpenCharacter(item.characterId)}>查看角色立绘</button> : null}</article>)}</div>
        <Pager page={currentProgressPage} totalPages={progressPages} total={items.length} onChange={setProgressPage} showJump />
      </section> : loading ? <p role="status">正在读取角色和生成配置…</p> : options ? <>
        <fieldset className="ri-character-batch-settings" disabled={busy}><legend>生成设置</legend>
          <GenerationModeSelector mode={mode} onChange={value => { if (value !== mode) { setMode(value); setSelected(new Set()); setPage(1); setNotice(""); } }} />
          <ImageDimensionFields models={models} modelId={modelId} size={dimensions.size} sizes={dimensions.sizes} resolution={dimensions.resolution} resolutions={dimensions.resolutions} ready={dimensions.ready} onModel={setModelId} onSize={dimensions.selectSize} onResolution={dimensions.selectResolution} />
          {dimensions.ready && !dimensions.sizes.some(option => option.ratio === "2:3") ? <p className="ri-hint">当前模型在此分辨率下不支持 2:3，已使用可用画面比例，可手动调整。</p> : null}
          {!models.length ? <p className="ri-notice-error">当前方式没有可用的图像模型。</p> : null}
          {dimensions.error ? <p className="ri-notice-error" role="alert">{dimensions.error}<button type="button" onClick={dimensions.retry}>重试尺寸读取</button></p> : null}
          {!modeSupported ? <p className="ri-notice-error">当前模型能力不支持此生成方式。</p> : null}
          <PromptTemplateSelector value={templateId} options={templates} onChange={setTemplateId} />
          <label className="ri-field"><span>提示词模型</span><select value={promptModelId} onChange={event => setPromptModelId(event.target.value)}><option value="">使用默认提示词模型</option>{promptModels.map(option => <option key={option.id} value={option.id}>{option.name}</option>)}</select><small className="ri-hint">默认保持“不选择”，创建批次时使用模型设置中的提示词默认模型。</small></label>
          <p className="ri-hint">优先选择竖屏 2:3；切换模型时重新选择最低分辨率及可用比例。通用生成要求请配置在生图提示词模板的改写规则中。</p>
          {mode === "text_to_image" ? <><ImageStyleSelector selected={styles} multiple onChange={setStyles} /><label className="ri-check"><input type="checkbox" checked={skipExisting} onChange={event => setSkipExisting(event.target.checked)} />跳过已有角色立绘</label><p className="ri-hint">已有对应风格的角色立绘将跳过，仅生成缺少的风格。上传图片等未标明风格的立绘不计入已有风格。</p>{!styles.length ? <p className="ri-notice-error">请至少选择一种画面风格。</p> : null}</> : <p className="ri-notice">每个角色使用一张参考立绘，沿用该图风格。默认选择主立绘，可分别更换版本。</p>}
          <div className="ri-form-grid">{[{ label: "并发任务数（1–8）", value: concurrency, change: setConcurrency, max: 8 }, { label: "提示词最多尝试（含首次）", value: promptAttempts, change: setPromptAttempts, max: 5 }].map(field => <label className="ri-field" key={field.label}><span>{field.label}</span><input type="number" min={1} max={field.max} step={1} value={field.value} aria-invalid={!validNumber(field.value, field.max)} onChange={event => field.change(event.target.value)} /></label>)}</div>
          {!limitsValid ? <p className="ri-notice-error">请输入有效整数：并发 1～8，最多尝试 1～5。</p> : null}
        </fieldset>
        <section className="ri-batch-selection"><div className="ri-section-heading ri-batch-selection-heading"><div><h3>选择角色</h3><p className="ri-hint">按出现率排序，每页 10 位 · 已选 {selected.size} 位，可选 {selectable.length} 位</p></div><div className="ri-actions"><button type="button" disabled={busy} onClick={() => setAppearanceOpen(true)}>按出现率勾选</button><button type="button" disabled={busy} onClick={() => setSelected(new Set(selectable.map(row => row.character.id)))}>一键全选</button><button type="button" disabled={busy} onClick={() => setSelected(new Set(selectable.filter(row => !selected.has(row.character.id)).map(row => row.character.id)))}>一键反选</button></div><p className="ri-hint">全选、反选和按出现率勾选均作用于全部页面。</p></div>
          {!rows.length ? <p className="ri-notice">尚无可选角色，请先完成章节总结。</p> : <div className="ri-batch-character-grid">{visible.map(row => { const character = row.character, checked = selected.has(character.id), reason = unavailable(row), pending = pendingCharacterStyles(row, styles, skipExisting), reference = row.portraits.find(asset => asset.id === references[character.id]); return <article key={character.id} className={`ri-batch-character-card${checked ? " ri-selected" : ""}`}>
            <label><input type="checkbox" checked={checked} disabled={busy || Boolean(reason) && !checked} aria-label={`选择角色：${character.name}`} onChange={event => setSelected(previous => { const next = new Set(previous); if (event.target.checked) next.add(character.id); else next.delete(character.id); return next; })} /><span><strong>{character.name}</strong><small>{(character.appearanceProbability * 100).toFixed(2).replace(/\.?0+$/, "") || "0"}%</small></span></label>
            <p className="ri-hint">{character.appearanceChapters} / {character.summarizedChapters} 章出现</p>
            {reason ? <p className="ri-notice-error">{reason}</p> : mode === "text_to_image" && styles.length ? <p className="ri-hint">{pending.length ? `将生成：${pending.map(styleLabel).join("、")}` : "所选风格均已有，将跳过"}</p> : null}
            {mode === "image_to_image" && checked ? <><label className="ri-field"><span>参考立绘</span><select disabled={busy} aria-label={`${character.name}的参考立绘`} value={references[character.id] ?? ""} onChange={event => setReferences(previous => ({ ...previous, [character.id]: event.target.value }))}><option value="">请选择参考版本</option>{row.portraits.map((asset, index) => <option key={asset.id} value={asset.id}>{asset.id === character.primaryPortraitAssetId ? "主立绘 · " : ""}版本 {index + 1} · {styleLabel(asset.originStyleGroup)} · {asset.width}×{asset.height}</option>)}</select></label>{reference ? <button type="button" onClick={() => setPreview(reference)}>预览参考图</button> : <p className="ri-notice-error">请选择参考立绘后开始生成</p>}</> : null}
          </article>; })}</div>}
          <Pager page={currentPage} totalPages={pages} total={rows.length} onChange={setPage} showJump />
        </section>
        <div className="ri-notice" role="status">已选 {summary.characters} 位角色{mode === "text_to_image" ? `、${styles.length} 种风格` : ""}；预计生成 {summary.pending} 张，跳过已有 {summary.skipped} 张，其中 {summary.skippedCharacters} 位角色无需生成。</div>
        {summary.total > 0 && !summary.pending ? <p className="ri-hint">所选角色已具备全部所选风格。</p> : null}
        {missingReferences ? <p className="ri-notice-error">还有 {missingReferences} 位角色需要选择参考立绘。</p> : null}
      </> : <button type="button" onClick={() => setLoadAttempt(value => value + 1)}>重新读取配置</button>}
      {notice ? <p className="ri-notice" role="status">{notice}</p> : null}{error ? <p className="ri-notice ri-notice-error" role="alert">{error}</p> : null}
    </div>
    <footer>{batch ? <>{["queued", "running", "cancelling"].includes(batch.status) ? <button type="button" className="ri-danger" disabled={busy || batch.cancelRequested} onClick={() => void cancel()}>{batch.cancelRequested ? "正在取消…" : "取消批次"}</button> : null}<button type="button" onClick={onClose}>关闭</button></> : <><button type="button" disabled={busy} onClick={onClose}>取消</button><button type="button" className="ri-primary" disabled={!canSubmit} onClick={() => void submit()}>{busy ? "正在创建…" : `开始生成（${summary.pending} 张）`}</button></>}</footer>
  </section></div>, host)}{appearanceOpen && options ? <AppearanceSelectionDialog host={host} projectId={projectId} client={client} options={options} eligible={row => !unavailable(row)} onClose={() => setAppearanceOpen(false)} onApply={(fresh, ids) => { applyOptions(fresh); setSelected(ids); setPage(1); setAppearanceOpen(false); setNotice(`已按出现率勾选 ${ids.size} 位角色，可继续手动调整。`); }} /> : null}{preview ? <ReferencePreview asset={preview} host={host} client={client} onClose={() => setPreview(null)} /> : null}</>;
}
