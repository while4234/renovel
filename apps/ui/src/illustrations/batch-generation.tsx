import { BatchImageRecovery } from "./image-recovery";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { IllustrationClient, CreateIllustrationBatchInput } from "./client";
import { Pager } from "./components";
import { IMAGE_STYLES } from "./state";
import type { IllustrationBatch, IllustrationBatchOptions, ImageModel, GenerationMode, Scene, StyleId } from "./types";
import { useBatchDimensions } from "./use-batch-dimensions";
import { RandomSelectionDialog } from "./random-selection-dialog";
import { isBatchSceneSelectable, sceneParticipants, type SelectionSummary } from "./batch-selection";
import type { SceneAssetTarget } from "./batch-navigation";

type CatalogOption = { id: string; name: string };
const BATCH_CHAPTER_PAGE_SIZE = 5;

function records(value: unknown): Record<string, unknown>[] {
  return Array.isArray(value) ? value.filter(item => item && typeof item === "object" && !Array.isArray(item)) as Record<string, unknown>[] : [];
}
function text(value: unknown, fallback = ""): string { return typeof value === "string" ? value : fallback; }
function number(value: unknown, fallback: number): number { return typeof value === "number" && Number.isFinite(value) ? value : fallback; }
function sceneNumberMap(scenes: Scene[]): Map<string, number> {
  const counts = new Map<string, number>();
  return new Map(scenes.map(scene => {
    const next = (counts.get(scene.source.chapterId) ?? 0) + 1;
    counts.set(scene.source.chapterId, next);
    return [scene.id, next] as const;
  }));
}
function sceneChapterLabel(scene: Pick<Scene, "chapterOrder" | "chapterTitle">): string {
  return scene.chapterTitle?.trim() || `第${scene.chapterOrder + 1}章`;
}
function sceneDisplayLabel(scene: Pick<Scene, "chapterOrder" | "chapterTitle" | "categoryName">, sceneNumber: number): string {
  return `${sceneChapterLabel(scene)} 场景${sceneNumber}${scene.categoryName?.trim() ? ` ${scene.categoryName.trim()}` : ""}`;
}
function statusLabel(status: string): string {
  return ({ queued: "等待中", prompting: "生成提示词", generating: "生成插图", placing: "插入正文", running: "批量生成中", cancelling: "正在取消", completed: "已完成", completed_with_failures: "部分失败", succeeded: "已完成", failed: "失败", cancelled: "已取消", unknown: "待核查", placement_pending: "插入待处理" } as Record<string, string>)[status] ?? status;
}

export function BatchGenerationDialog({ projectId, client, workspace, initialBatch, onClose, onStarted, onOpenSceneAsset, restorePosition }: {
  projectId: string; client: IllustrationClient; workspace: { projectName?: string; scenes: Scene[]; models: ImageModel[] };
  initialBatch?: IllustrationBatch | null;
  onClose: () => void; onStarted: (batch: IllustrationBatch) => void;
  onOpenSceneAsset?: (target: SceneAssetTarget) => Promise<void>;
  restorePosition?: { scrollTop: number; sceneId: string };
}) {
  const [options, setOptions] = useState<IllustrationBatchOptions | null>(null);
  const [templates, setTemplates] = useState<CatalogOption[]>([]);
  const [promptModels, setPromptModels] = useState<CatalogOption[]>([]);
  const [mode, setMode] = useState<GenerationMode>("text_to_image");
  const [styleId, setStyleId] = useState<StyleId>("photorealistic");
  const [promptModelId, setPromptModelId] = useState("");
  const [promptTemplateId, setPromptTemplateId] = useState("");
  const [imageModelId, setImageModelId] = useState("");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [participants, setParticipants] = useState<Record<string, string[]>>({});
  const [concurrency, setConcurrency] = useState(2);
  const [promptAttempts, setPromptAttempts] = useState(2);
  const imageAttempts = 1;
  const [batch, setBatch] = useState<IllustrationBatch | null>(initialBatch ?? null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [chapterPage, setChapterPage] = useState(1);
  const [randomOpen, setRandomOpen] = useState(false);
  const [randomSummary, setRandomSummary] = useState<SelectionSummary | null>(null);
  const progress = useRef<HTMLDivElement>(null);
  const restored = useRef(false);
  const openRequest = useRef(0);
  const [openingAsset, setOpeningAsset] = useState("");
  useEffect(() => () => { openRequest.current += 1; }, []);
  useLayoutEffect(() => {
    if (!batch || !restorePosition || !progress.current || restored.current) return;
    restored.current = true;
    progress.current.scrollTop = restorePosition.scrollTop;
    progress.current.querySelector<HTMLButtonElement>(`button[data-scene-id="${CSS.escape(restorePosition.sceneId)}"]`)?.focus({ preventScroll: true });
  }, [batch, restorePosition]);
  const openAsset = async (target: Omit<SceneAssetTarget, "scrollTop">) => {
    const request = ++openRequest.current;
    setError(""); setOpeningAsset(target.assetId);
    try { await onOpenSceneAsset?.({ ...target, scrollTop: progress.current?.scrollTop ?? 0 }); }
    catch (reason) { if (request === openRequest.current) setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { if (request === openRequest.current) setOpeningAsset(""); }
  };
  const dimensions = useBatchDimensions(client, imageModelId, !loading && !batch);
  const availableImageModels = useMemo(() => workspace.models.filter(model => mode === "image_to_image" ? Boolean(model.editModelId) : Boolean(model.generationModelId)), [mode, workspace.models]);
  const numberByScene = useMemo(() => sceneNumberMap(options?.scenes.map(row => row.scene) ?? workspace.scenes), [options, workspace.scenes]);
  const host = typeof document === "undefined" ? null : document.querySelector<HTMLElement>(".renovel-illustrations");

  useEffect(() => {
    let active = true;
    void Promise.all([
      client.batchOptions(projectId),
      client.command<{ models?: unknown[] }>("list_ai_models"),
      client.command<{ templates?: unknown[] }>("list_prompt_templates"),
    ]).then(([nextOptions, modelPayload, templatePayload]) => {
      if (!active) return;
      const defaults = nextOptions.defaults;
      setOptions(nextOptions);
      setMode(defaults.mode ?? "text_to_image");
      setStyleId(defaults.styleId ?? "photorealistic");
      // An empty value is intentional: the server resolves the current global
      // illustration prompt model when the batch is created. This keeps the
      // selector aligned with the "使用默认提示词模型" option even if the
      // global default changes after this panel was opened.
      setPromptModelId("");
      setPromptTemplateId(defaults.promptTemplateId ?? "");
      setImageModelId(defaults.imageModelId ?? nextOptions.models[0]?.id ?? "");
      setConcurrency(defaults.concurrency ?? 2);
      setPromptAttempts(defaults.promptMaxAttempts ?? 2);
      const running = nextOptions.batches.find(item => ["queued", "running", "cancelling"].includes(item.status));
      // A deep link may already provide a completed batch to inspect. Only
      // fall back to the newest running batch when no batch was requested.
      if (!initialBatch && running) { setBatch(running); onStarted(running); }
      setPromptModels(records(modelPayload.models).filter(model => {
        const kind = text(model.modelKind ?? model.model_kind).toLowerCase();
        const protocol = text(model.protocol).toLowerCase();
        const provider = text(model.provider).toLowerCase();
        return kind !== "image" && protocol !== "openai_images" && provider !== "custom_image";
      }).map(model => ({ id: text(model.id), name: text(model.name ?? model.displayName, "提示词模型") })).filter(model => model.id));
      setTemplates(records(templatePayload.templates).map(template => ({ id: text(template.id), name: text(template.name, "未命名模板") })).filter(template => template.id));
      // Keep the batch empty by default so the user explicitly chooses the
      // chapters/scenes to generate. The old default silently queued every
      // selectable scene, which made a large batch easy to start by mistake.
      setSelected(new Set());
      setLoading(false);
    }).catch(reason => { if (active) { setError(reason instanceof Error ? reason.message : String(reason)); setLoading(false); } });
    return () => { active = false; };
  }, [client, onStarted, projectId]);

  useEffect(() => {
    if (loading) return;
    if (!availableImageModels.some(model => model.id === imageModelId)) setImageModelId(availableImageModels[0]?.id ?? "");
  }, [availableImageModels, imageModelId, loading]);

  useEffect(() => {
    const content = host?.querySelector<HTMLElement>(".ri-overlay-content");
    if (!content) return;
    content.setAttribute("aria-hidden", "true");
    content.setAttribute("inert", "");
    host?.setAttribute("data-ri-batch-modal-open", "true");
    return () => { content.removeAttribute("aria-hidden"); content.removeAttribute("inert"); host?.removeAttribute("data-ri-batch-modal-open"); };
  }, [host, batch]);

  useEffect(() => {
    if (!batch || ["completed", "completed_with_failures", "cancelled"].includes(batch.status)) return;
    let active = true;
    const timer = window.setInterval(() => { void client.getBatch(projectId, batch.id).then(next => { if (active) { setBatch(next); onStarted(next); } }).catch(() => undefined); }, 2000);
    return () => { active = false; window.clearInterval(timer); };
  }, [batch, client, onStarted, projectId]);

  const selectable = useMemo(() => options?.scenes.filter(row => isBatchSceneSelectable(row, mode)) ?? [], [mode, options]);
  const chapters = useMemo(() => {
    const rows = options?.scenes ?? [];
    return [...new Map(rows.map(row => [row.scene.source.chapterId, row.scene])).values()].sort((left, right) => left.chapterOrder - right.chapterOrder);
  }, [options]);
  const chapterPages = Math.max(1, Math.ceil(chapters.length / BATCH_CHAPTER_PAGE_SIZE));
  const currentChapterPage = Math.min(chapterPage, chapterPages);
  const visibleChapters = chapters.slice((currentChapterPage - 1) * BATCH_CHAPTER_PAGE_SIZE, currentChapterPage * BATCH_CHAPTER_PAGE_SIZE);
  useEffect(() => {
    setChapterPage(previous => Math.min(previous, chapterPages));
  }, [chapterPages]);
  const selectedCount = selected.size;
  const toggleScene = (rowId: string, checked: boolean) => setSelected(previous => { const next = new Set(previous); if (checked) next.add(rowId); else next.delete(rowId); return next; });
  const selectAll = () => setSelected(new Set(selectable.map(row => row.scene.id)));
  const invert = () => setSelected(previous => new Set(selectable.filter(row => !previous.has(row.scene.id)).map(row => row.scene.id)));
  const selectChapter = (chapterId: string, checked: boolean) => {
    const chapterRows = selectable.filter(row => row.scene.source.chapterId === chapterId);
    setSelected(previous => { const next = new Set(previous); chapterRows.forEach(row => checked ? next.add(row.scene.id) : next.delete(row.scene.id)); return next; });
  };
  const changeMode = (nextMode: GenerationMode) => {
    setMode(nextMode);
    // Changing mode changes the availability rules, so require an explicit
    // selection again instead of carrying an implicit all-scenes selection.
    setSelected(new Set());
    setRandomSummary(null);
    if (nextMode === "text_to_image") {
      setStyleId("photorealistic");
      return;
    }
    const rows = options?.scenes.filter(row => row.imageToImageSelectable) ?? [];
    setParticipants(previous => {
      const next = { ...previous };
      rows.forEach(row => { next[row.scene.id] = [...row.eligibleCharacterIds]; });
      return next;
    });
  };
  const submit = async () => {
    if (!selectedCount || busy || !dimensions.ready || !dimensions.choice) return;
    setBusy(true); setError("");
    const input: CreateIllustrationBatchInput = {
      sceneIds: [...selected], mode, styleId: mode === "text_to_image" ? styleId : null,
      promptModelId: promptModelId || null, promptTemplateId: promptTemplateId || null,
      imageModelId: imageModelId || null, requestedSize: dimensions.choice.size, resolution: dimensions.choice.resolution || null,
      concurrency, promptMaxAttempts: promptAttempts, imageMaxAttempts: imageAttempts,
      ...(mode === "image_to_image" ? { participantsByScene: Object.fromEntries([...selected].map(id => [id, participants[id] ?? options?.scenes.find(row => row.scene.id === id)?.eligibleCharacterIds ?? []])) } : {}),
    };
    try { const created = await client.createBatch(projectId, input); setBatch(created); onStarted(created); }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { setBusy(false); }
  };
  const cancel = async () => {
    if (!batch || busy) return;
    setBusy(true); setError("");
    try { const cancelled = await client.cancelBatch(projectId, batch.id); setBatch(cancelled); onStarted(cancelled); }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { setBusy(false); }
  };
  if (!host) return null;
  const body = <div className="ri-modal-mask ri-batch-modal-mask" role="dialog" aria-modal="true" aria-labelledby="ri-batch-title">
    <section className="ri-modal ri-batch-modal">
      <header><div><p className="ri-eyebrow">{workspace.projectName ? `${workspace.projectName} · 场景插图` : "场景插图"}</p><h2 id="ri-batch-title">{batch ? "一键生成进度" : "一键生成插图"}</h2></div><button type="button" onClick={onClose} disabled={busy && !batch}>关闭</button></header>
      {batch ? <div ref={progress} className="ri-modal-content ri-batch-progress" aria-live="polite">
        <div className="ri-batch-summary"><strong>{batch.succeeded} / {batch.total} 个场景已完成</strong><span>{statusLabel(batch.status)}</span></div>
        <p className="ri-hint">成功场景会立即自动定位插入正文；关闭此窗口不会停止后台任务。</p>
        {error ? <p className="ri-notice-error" role="alert">{error}</p> : null}
        <div className="ri-batch-scene-status">{batch.scenes.map(batchScene => { const option = options?.scenes.find(row => row.scene.id === batchScene.sceneId); const workspaceScene = workspace.scenes.find(scene => scene.id === batchScene.sceneId); const scene = option?.scene ?? workspaceScene; const label = scene ? sceneDisplayLabel(scene, numberByScene.get(scene.id) ?? 1) : `第${batchScene.chapterOrder + 1}章 场景分类待读取`; return <article key={batchScene.id}><div><strong>{label}</strong><span data-status={batchScene.status}>{statusLabel(batchScene.status)}</span></div><small>提示词 {batchScene.promptAttempts} 次 · 生成操作 {batchScene.imageAttempts} 次</small>{batchScene.error ? <p className="ri-notice-error">{batchScene.error}</p> : null}{batchScene.error ? <BatchImageRecovery jobId={batchScene.imageJobId} projectId={projectId} client={client} /> : null}{batchScene.assetId && onOpenSceneAsset ? <button type="button" className="ri-view-scene-asset" data-scene-id={batchScene.sceneId} aria-busy={openingAsset === batchScene.assetId} onClick={() => void openAsset({ projectId, batchId: batch.id, chapterId: batchScene.chapterId, sceneId: batchScene.sceneId, assetId: batchScene.assetId! })}>{openingAsset === batchScene.assetId ? "正在定位…" : "查看插图"}</button> : null}</article>; })}</div>
        {batch.status === "running" || batch.status === "cancelling" || batch.status === "queued" ? <footer><button type="button" className="ri-danger" disabled={busy || batch.cancelRequested} onClick={() => void cancel()}>{batch.cancelRequested ? "正在取消…" : "取消批次"}</button></footer> : null}
      </div> : <div className="ri-modal-content ri-batch-content">
        {loading ? <p role="status">正在读取可生成场景…</p> : <>
          <section className="ri-batch-settings"><h3>生成设置</h3><p className="ri-hint">图片请求中断后恢复原任务，不自动再次生成。</p><div className="ri-form-grid"><label className="ri-field"><span>提示词模板</span><select value={promptTemplateId} onChange={event => setPromptTemplateId(event.target.value)}><option value="">使用默认生图提示词模板</option>{templates.map(option => <option value={option.id} key={option.id}>{option.name}</option>)}</select></label><label className="ri-field"><span>提示词模型</span><select value={promptModelId} onChange={event => setPromptModelId(event.target.value)}><option value="">使用默认提示词模型</option>{promptModels.map(option => <option value={option.id} key={option.id}>{option.name}</option>)}</select><small className="ri-hint">默认保持“不选择”，创建批次时使用模型设置中的提示词默认模型。</small></label></div>
            <div className="ri-segment" aria-label="批量生成方式"><button type="button" aria-pressed={mode === "text_to_image"} className={mode === "text_to_image" ? "ri-active" : ""} onClick={() => changeMode("text_to_image")}>文生图</button><button type="button" aria-pressed={mode === "image_to_image"} className={mode === "image_to_image" ? "ri-active" : ""} onClick={() => changeMode("image_to_image")}>图生图</button></div>
            {mode === "text_to_image" ? <fieldset className="ri-style-field"><legend>画面风格</legend><div className="ri-style-grid">{IMAGE_STYLES.map(style => <button type="button" key={style.id} aria-pressed={styleId === style.id} className={styleId === style.id ? "ri-active" : ""} onClick={() => setStyleId(style.id)}><strong>{style.label}</strong><small>{style.description}</small></button>)}</div></fieldset> : <p className="ri-notice">图生图沿用角色主立绘的原图风格。勾选场景后会默认选择该场景全部有主立绘的角色，可在下方取消部分角色。</p>}
            {mode === "image_to_image" ? <div className="ri-batch-participants">{(options?.scenes.filter(row => selected.has(row.scene.id)) ?? []).map(row => <fieldset key={row.scene.id}><legend>{sceneDisplayLabel(row.scene, numberByScene.get(row.scene.id) ?? 1)}</legend>{row.eligibleCharacterIds.map(id => { const selectedIds = participants[row.scene.id] ?? row.eligibleCharacterIds; const checked = selectedIds.includes(id); const character = options?.characters.find(item => item.id === id); return <label key={id}><input type="checkbox" checked={checked} disabled={checked && selectedIds.length <= 1} onChange={event => setParticipants(previous => ({ ...previous, [row.scene.id]: event.target.checked ? [...new Set([...(previous[row.scene.id] ?? row.eligibleCharacterIds), id])] : (previous[row.scene.id] ?? row.eligibleCharacterIds).filter(value => value !== id) }))} /><span>{character?.name ?? id}</span><small>{checked && selectedIds.length <= 1 ? "至少保留一个主立绘角色" : "已有主立绘"}</small></label>; })}</fieldset>)}</div> : null}
            <div className="ri-form-grid"><label className="ri-field"><span>生图模型</span><select aria-label="生图模型" value={imageModelId} disabled={!availableImageModels.length} onChange={event => setImageModelId(event.target.value)}>{availableImageModels.map(model => <option value={model.id} key={model.id}>{model.name}</option>)}</select>{!availableImageModels.length ? <small className="ri-hint">当前模式没有可用的生图模型。</small> : null}</label><label className="ri-field"><span>画面尺寸</span><select aria-label="画面尺寸" value={dimensions.ready ? dimensions.choice?.size ?? "" : ""} disabled={!dimensions.ready} onChange={event => dimensions.select(event.target.value)}>{!dimensions.ready ? <option value="">{dimensions.error ? "画面尺寸读取失败" : !imageModelId ? "没有可用生图模型" : "正在读取画面尺寸…"}</option> : dimensions.sizes.map(option => <option value={option.size} key={option.size}>{option.ratio} · {option.size.replace("x", " × ")}</option>)}</select>{dimensions.choice?.notice && dimensions.ready ? <small className="ri-hint">{dimensions.choice.notice}</small> : null}{dimensions.error ? <span className="ri-notice-error" role="alert">{dimensions.error}<button type="button" onClick={dimensions.retry}>重试尺寸读取</button></span> : null}</label></div>
            <div className="ri-form-grid"><label className="ri-field"><span>并发场景数（1–8）</span><input type="number" min={1} max={8} value={concurrency} onChange={event => setConcurrency(Math.min(8, Math.max(1, number(event.target.value, 2))))} /></label><label className="ri-field"><span>提示词最多尝试（含首次）</span><input type="number" min={1} max={5} value={promptAttempts} onChange={event => setPromptAttempts(Math.min(5, Math.max(1, number(event.target.value, 2))))} /></label></div>
            <p className="ri-hint">文生图和图生图都会自动使用所选提示词模板的改写规则作为基础上下文；用户补充要求会在其后追加并优先覆盖剧情设定。图生图不重复描述参考立绘角色的静态外貌，角色立绘默认沿用参考图表情；场景插画会按剧情和高优先级改写要求描述表情，模板可以修改或禁止表情，模型会按规则处理。未绑定参考图的路人等角色仍可按剧情描述。</p>
          </section>
          <section className="ri-batch-selection"><div className="ri-section-heading ri-batch-selection-heading"><div><h3>选择章节和场景</h3><p className="ri-hint">已选 {selectedCount} 个，可选 {selectable.length} 个；可手动勾选或按章节随机选择。已有插图的场景无法勾选。</p><p className="ri-hint">文生图不要求确认场景角色；图生图只需场景中至少一名角色有主立绘，选中场景后默认勾选其可用主立绘角色。</p></div><div className="ri-actions"><button type="button" onClick={() => setRandomOpen(true)}>随机选择</button><button type="button" onClick={selectAll}>一键全选</button><button type="button" onClick={invert}>一键反选</button></div></div>
             {randomSummary ? <p className="ri-notice" role="status">上次随机选择：{randomSummary.chapters} 章、{randomSummary.scenes} 个场景；{randomSummary.insufficient} 章数量不足，{randomSummary.skipped} 章无可选场景。{randomSummary.illustrated > 0 ? `另跳过 ${randomSummary.illustrated} 章已有插画的章节。` : ""}可继续手动调整。</p> : null}<div className="ri-batch-tree">{visibleChapters.map(chapter => { const rows = options?.scenes.filter(row => row.scene.source.chapterId === chapter.source.chapterId) ?? []; const available = rows.filter(row => mode === "image_to_image" ? row.imageToImageSelectable : row.textToImageSelectable); const checked = available.length > 0 && available.every(row => selected.has(row.scene.id)); return <section key={chapter.source.chapterId}><label className="ri-batch-chapter"><input type="checkbox" checked={checked} disabled={!available.length} onChange={event => selectChapter(chapter.source.chapterId, event.target.checked)} /><strong>{sceneChapterLabel(chapter)}</strong><small>{available.length} 个可选</small></label>{rows.map(row => <label className={`ri-batch-scene-row${selected.has(row.scene.id) ? " ri-selected" : ""}${row.locked || (mode === "image_to_image" && !row.imageToImageSelectable) ? " ri-batch-locked" : ""}`} key={row.scene.id}><input type="checkbox" checked={selected.has(row.scene.id)} disabled={row.locked || !(mode === "image_to_image" ? row.imageToImageSelectable : row.textToImageSelectable)} onChange={event => toggleScene(row.scene.id, event.target.checked)} /><span><strong>{sceneDisplayLabel(row.scene, numberByScene.get(row.scene.id) ?? 1)}</strong><small>{row.lockReason ?? (mode === "image_to_image" && !row.imageToImageSelectable ? "没有可用的主立绘角色" : "可生成")}</small></span></label>)}</section>; })}</div>{chapterPages > 1 ? <Pager page={currentChapterPage} totalPages={chapterPages} total={chapters.length} onChange={setChapterPage} showJump /> : null}
          </section>
        </>}
        {error ? <p className="ri-notice ri-notice-error" role="alert">{error}</p> : null}
      </div>}
      {!batch ? <footer><button type="button" onClick={onClose}>取消</button><button type="button" className="ri-primary" disabled={busy || loading || !selectedCount || !dimensions.ready} onClick={() => void submit()}>{busy ? "正在创建…" : `开始一键生成（${selectedCount}）`}</button></footer> : null}
    </section>
  </div>;
  return <>{createPortal(body, host)}{randomOpen && options && !batch ? <RandomSelectionDialog projectId={projectId} client={client} mode={mode} options={options} host={host} onClose={() => setRandomOpen(false)} onApplied={(fresh, ids, summary) => {
    setOptions(fresh); setSelected(ids); setRandomSummary(summary);
    setParticipants(previous => sceneParticipants(fresh.scenes, ids, previous));
    setRandomOpen(false);
  }} /> : null}</>;
}
