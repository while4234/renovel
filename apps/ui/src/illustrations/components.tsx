import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { IllustrationClient } from "./client";
import type { ImageAsset, ImageJob, ImageModel } from "./types";
import { imageAspectRatioMismatch, styleLabel } from "./state";

export function Notice({ children, error = false }: { children?: ReactNode; error?: boolean }) {
  return children ? <div className={`ri-notice${error ? " ri-notice-error" : ""}`} role={error ? "alert" : "status"}>{children}</div> : null;
}
export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return <div className="ri-empty"><span className="ri-empty-mark" aria-hidden="true">◇</span><strong>{title}</strong>{children ? <p>{children}</p> : null}</div>;
}
function ImageSizeNotice({ asset }: { asset: ImageAsset }) {
  if (!asset.requestedSize || !imageAspectRatioMismatch(asset.requestedSize, asset.width, asset.height)) return null;
  return <p className="ri-size-warning" role="status">模型返回的画面比例与所选比例不同：请求 {asset.requestedSize.replace("x", " × ")}，实际 {asset.width} × {asset.height}。已完整保留原图。</p>;
}
export function AssetImage({ asset, client, label, className = "", thumbnail = false }: { asset: ImageAsset; client: IllustrationClient; label: string; className?: string; thumbnail?: boolean }) {
  const container = useRef<HTMLDivElement>(null);
  const [visible, setVisible] = useState(false);
  const [url, setUrl] = useState("");
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (!container.current) return;
    if (typeof IntersectionObserver === "undefined") { setVisible(true); return; }
    // Web keeps a displayed image mounted while scrolling. Native keeps its
    // established visibility-driven lifecycle; the host cache is Web-only too.
    const web = Boolean((window as Window & { __RENOVEL_WEB_IMPORT__?: boolean }).__RENOVEL_WEB_IMPORT__);
    const observer = new IntersectionObserver(entries => setVisible(previous => (web && previous) || entries.some(entry => entry.isIntersecting)), { rootMargin: "200px" });
    observer.observe(container.current);
    return () => observer.disconnect();
  }, []);
  useEffect(() => {
    let active = true; setUrl(""); setError("");
    if (!visible) return;
    const lease = client.acquirePreview(asset.projectId, asset.id, thumbnail);
    void lease.url.then(value => { if (active) setUrl(value); }).catch(reason => { if (active) setError(String(reason.message ?? reason)); });
    return () => { active = false; lease.release(); };
  }, [asset.id, asset.projectId, client, attempt, thumbnail, visible]);
  return <div ref={container} className={`ri-image ${className}`} style={{ aspectRatio: `${asset.width || 1} / ${asset.height || 1}` }}>
    {error ? <div className="ri-image-error" role="alert"><span>{error}</span><button type="button" onClick={() => setAttempt(value => value + 1)}>重试预览</button></div> : url ? <img src={url} alt={label} loading="lazy" onError={() => setError("图片加载失败")} /> : <span role="status">{visible ? "正在读取图片…" : "图片预览"}</span>}
  </div>;
}
export function Pager({ page, totalPages, total, onChange, showJump = false }: { page: number; totalPages: number; total: number; onChange: (page: number) => void; showJump?: boolean }) {
  const [jumpPage, setJumpPage] = useState(String(page));
  useEffect(() => setJumpPage(String(page)), [page]);
  const submitJump = () => {
    const requested = Number.parseInt(jumpPage, 10);
    if (!Number.isFinite(requested)) { setJumpPage(String(page)); return; }
    onChange(Math.min(Math.max(requested, 1), Math.max(1, totalPages)));
  };
  return <nav className={`ri-pager${showJump ? " ri-pager-jump" : ""}`} aria-label="分页">
    <button type="button" disabled={page <= 1} onClick={() => onChange(page - 1)}>上一页</button>
    <span>{page} / {Math.max(1, totalPages)}<small>共 {total} 项</small></span>
    {showJump ? <><input aria-label="跳转页码" inputMode="numeric" value={jumpPage} onChange={event => setJumpPage(event.target.value)} onKeyDown={event => { if (event.key === "Enter") { event.preventDefault(); submitJump(); } }} /><button type="button" onClick={submitJump}>跳转</button></> : null}
    <button type="button" disabled={page >= totalPages} onClick={() => onChange(page + 1)}>下一页</button>
  </nav>;
}
export function assetDeletionError(reason: unknown): string {
  const message = reason instanceof Error ? reason.message : String(reason);
  if (message.includes("ILLUSTRATION_ASSET_IN_USE")) {
    return "这张图片仍被进行中或结果未确认的生成任务引用，暂时无法删除。请等待任务结束；结果未知时，请先在生成记录中核查并明确放弃追踪后再试。";
  }
  return message;
}
type JsonRecord = Record<string, unknown>;
function asRecord(value: unknown): JsonRecord {
  return typeof value === "object" && value !== null && !Array.isArray(value) ? value as JsonRecord : {};
}
function firstText(...values: unknown[]): string | null {
  for (const value of values) if (typeof value === "string" && value.trim()) return value.trim();
  return null;
}
export interface AssetModelInfo { label: string; title: string; }
export function assetModelInfo(asset: ImageAsset, jobs: ImageJob[] = [], models: ImageModel[] = []): AssetModelInfo {
  const provenance = asRecord(asset.provenance);
  const provider = asRecord(provenance.provider);
  const recordedJobId = firstText(provenance.jobId);
  const job = jobs.find(item => item.assetId === asset.id || item.id === recordedJobId);
  const parameters = asRecord(job?.request.parameters);
  const localModelId = firstText(provenance.modelId, job?.request.modelId);
  const remoteModelId = firstText(provenance.remoteModelId, provider.remoteModelId, parameters.remoteModelId, provider.modelId);
  const model = models.find(item => item.id === localModelId || item.generationModelId === remoteModelId || item.editModelId === remoteModelId);
  const modelName = firstText(provenance.modelName, provider.modelName, model?.name);
  const resolvedModelId = remoteModelId ?? firstText(model?.generationModelId, localModelId);
  if (modelName && resolvedModelId && modelName !== resolvedModelId) {
    const value = `${modelName} · ${resolvedModelId}`;
    return { label: `生图模型：${value}`, title: `生图模型：${value}` };
  }
  if (modelName) return { label: `生图模型：${modelName}`, title: `生图模型：${modelName}` };
  if (resolvedModelId) return { label: `生图模型：${resolvedModelId}`, title: `生图模型：${resolvedModelId}` };
  const origin = firstText(provenance.origin, provider.origin);
  if (origin === "import" || provenance.imported === true) return { label: "来源：上传图片", title: "来源：上传图片" };
  return { label: "生图模型：未记录", title: "生图模型：未记录" };
}
export function AssetLibrary({ assets, client, jobs = [], models = [], selectedIds = [], onSelect, onApplyCover, onInsert, onRemove, onSaved, coverId, primaryPortraitId, isPrimaryPortrait, onSetPrimaryPortrait, heading, description, assetContext, isInserted, onPageChange, emptyState, focusTarget }: {
  assets: ImageAsset[]; client: IllustrationClient; jobs?: ImageJob[]; models?: ImageModel[]; selectedIds?: string[]; coverId?: string | null;
  onSelect?: (asset: ImageAsset) => void; onApplyCover?: (asset: ImageAsset) => Promise<void>;
  onInsert?: (asset: ImageAsset) => void; onRemove: (asset: ImageAsset) => Promise<void>; onSaved?: () => void;
  primaryPortraitId?: string | null; isPrimaryPortrait?: (asset: ImageAsset) => boolean;
  onSetPrimaryPortrait?: (assetId: string | null, asset?: ImageAsset) => Promise<void>;
  heading?: string; description?: string; assetContext?: (asset: ImageAsset) => string | null; isInserted?: (asset: ImageAsset) => boolean;
  onPageChange?: () => void; emptyState?: { title: string; description: string };
  focusTarget?: { assetId: string; requestId: number } | null;
}) {
  const [page, setPage] = useState(1);
  const [preview, setPreview] = useState<ImageAsset | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const actionPending = useRef(false);
  const library = useRef<HTMLElement>(null);
  const consumedFocus = useRef<number | null>(null);
  const [highlightedAsset, setHighlightedAsset] = useState("");
  const pages = Math.max(1, Math.ceil(assets.length / 6));
  const current = Math.min(page, pages);
  const previousPage = useRef(current);
  useLayoutEffect(() => {
    if (previousPage.current === current) return;
    previousPage.current = current;
    onPageChange?.();
  }, [current, onPageChange]);
  useEffect(() => {
    if (!focusTarget || consumedFocus.current === focusTarget.requestId) return;
    const index = assets.findIndex(asset => asset.id === focusTarget.assetId);
    if (index < 0) return;
    const targetPage = Math.floor(index / 6) + 1;
    if (current !== targetPage) { setPage(targetPage); return; }
    const card = library.current?.querySelector<HTMLElement>(`[data-asset-id="${CSS.escape(focusTarget.assetId)}"]`);
    if (!card) return;
    // Run after the batch modal's passive cleanup removes inert. A layout
    // effect's animation frame can run before that cleanup in native WebViews.
    const frame = requestAnimationFrame(() => {
      consumedFocus.current = focusTarget.requestId;
      card.scrollIntoView({ block: "center", behavior: "instant" });
      card.focus({ preventScroll: true });
      setHighlightedAsset(focusTarget.assetId);
    });
    return () => cancelAnimationFrame(frame);
  }, [assets, current, focusTarget]);
  useEffect(() => {
    if (!highlightedAsset) return;
    const timer = window.setTimeout(() => setHighlightedAsset(""), 2400);
    return () => window.clearTimeout(timer);
  }, [highlightedAsset, focusTarget]);
  const perform = async (id: string, action: () => Promise<void>) => {
    if (actionPending.current) return;
    actionPending.current = true;
    setBusy(id); setError("");
    try { await action(); setDeleting(null); } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); } finally { actionPending.current = false; setBusy(""); }
  };
  const remove = (asset: ImageAsset) => perform(asset.id, async () => {
    try { await onRemove(asset); }
    catch (reason) { throw new Error(assetDeletionError(reason)); }
    setPreview(currentPreview => currentPreview?.id === asset.id ? null : currentPreview);
  });
  return <section ref={library} className="ri-library" aria-label={heading ?? "图片资产库"}><div className="ri-section-heading"><h3>{heading ?? "资产库"} <span>{assets.length}</span></h3><p>{description ?? "原图按实际比例完整显示"}</p></div>
    {!deleting ? <Notice error>{error}</Notice> : null}
    {!assets.length ? <Empty title={emptyState?.title ?? "还没有图片资产"}>{emptyState?.description ?? "生成或上传后，图片会保存在当前项目中。"}</Empty> : <div className="ri-asset-grid">{assets.slice((current - 1) * 6, current * 6).map(asset => { const modelInfo = assetModelInfo(asset, jobs, models); return <article tabIndex={-1} data-asset-id={asset.id} className={`ri-asset${selectedIds.includes(asset.id) ? " ri-selected" : ""}${highlightedAsset === asset.id ? " ri-asset-located" : ""}`} key={asset.id}>
      <div className="ri-asset-preview"><AssetImage asset={asset} client={client} thumbnail label={`${styleLabel(asset.originStyleGroup)}生成图片`} /></div>
      <div className="ri-asset-meta"><strong>{styleLabel(asset.originStyleGroup)}</strong><span>{asset.width} × {asset.height}</span>{coverId === asset.id ? <span className="ri-badge">当前封面</span> : null}{primaryPortraitId === asset.id || isPrimaryPortrait?.(asset) ? <span className="ri-badge ri-primary-portrait-badge">主立绘</span> : null}{assetContext?.(asset) ? <span className="ri-asset-context">{assetContext(asset)}</span> : null}<span className="ri-asset-model" title={modelInfo.title}>{modelInfo.label}</span></div>
      <ImageSizeNotice asset={asset} />
      <div className="ri-actions ri-asset-actions"><button type="button" onClick={() => setPreview(asset)}>预览原图</button>{onSelect ? <button type="button" aria-pressed={selectedIds.includes(asset.id)} onClick={() => onSelect(asset)}>{selectedIds.includes(asset.id) ? "已选参考图" : "用作参考"}</button> : null}
        {onApplyCover ? <button type="button" disabled={Boolean(busy) || coverId === asset.id} onClick={() => void perform(asset.id, () => onApplyCover(asset))}>应用封面</button> : null}
        {onSetPrimaryPortrait && asset.purpose === "character" ? <button type="button" aria-pressed={primaryPortraitId === asset.id || isPrimaryPortrait?.(asset) === true} disabled={Boolean(busy)} onClick={() => void perform(asset.id, () => onSetPrimaryPortrait(primaryPortraitId === asset.id || isPrimaryPortrait?.(asset) === true ? null : asset.id, asset))}>{primaryPortraitId === asset.id || isPrimaryPortrait?.(asset) === true ? "取消主立绘" : "设为主立绘"}</button> : null}
        {onInsert && asset.purpose === "scene" ? <button type="button" disabled={isInserted?.(asset) === true} aria-disabled={isInserted?.(asset) === true} onClick={() => onInsert(asset)}>{isInserted?.(asset) === true ? "已插入" : "插入正文"}</button> : null}
        <button type="button" disabled={Boolean(busy)} onClick={() => void perform(asset.id, async () => { if (await client.save(asset.projectId, asset.id)) onSaved?.(); })}>保存图片</button>
        <button className="ri-danger-text" type="button" disabled={Boolean(busy)} onClick={() => { setError(""); setDeleting(asset.id); }}>删除</button></div>
      {deleting === asset.id ? <div className="ri-delete-confirm" role="alert"><p>确认删除这张图片？正文中引用它的插图会同步移除，封面和主立绘绑定也会一并解除。图片删除后无法撤销。</p><p className="ri-hint">如仍有进行中或结果未确认的任务使用这张参考图，需要先等待任务结束，或核查后明确放弃追踪。</p><Notice error>{error}</Notice><div className="ri-actions"><button type="button" disabled={Boolean(busy)} onClick={() => { setDeleting(null); setError(""); }}>保留</button><button className="ri-danger" type="button" disabled={Boolean(busy)} onClick={() => void remove(asset)}>{busy === asset.id ? "正在删除…" : "确认删除"}</button></div></div> : null}
    </article>; })}</div>}
    {pages > 1 ? <Pager page={current} totalPages={pages} total={assets.length} onChange={setPage} /> : null}
    {preview ? <div className="ri-modal-mask" onClick={event => { if (event.target === event.currentTarget) setPreview(null); }}><section className="ri-modal ri-image-modal" role="dialog" aria-modal="true" aria-label="图片原图预览"><header><h3>原图预览</h3><button type="button" onClick={() => setPreview(null)} aria-label="关闭图片预览">关闭</button></header><AssetImage asset={preview} client={client} label="图片完整预览" /><p>{preview.width} × {preview.height} · {styleLabel(preview.originStyleGroup)} · {assetModelInfo(preview, jobs, models).label}</p><ImageSizeNotice asset={preview} /></section></div> : null}
  </section>;
}
