import { useEffect, useState } from "react";
import { asRecord, type IllustrationClient } from "./client";
import { AssetImage, Notice } from "./components";
import type { ImageAsset, Scene } from "./types";

type ReaderBlock = { type: "text"; text: string } | { type: "image"; asset: ImageAsset; caption: string; placement_id?: string; placementId?: string };
type Reader = { outputHash: string; blocks: ReaderBlock[]; unresolvedPlacementIds: string[] };
export function paragraphPositions(text: string): { text: string; afterByte: number }[] {
  const paragraphs = text.match(/[^\n]*(?:\n+|$)/g)?.filter(Boolean) ?? [];
  let offset = 0;
  return paragraphs.map(paragraph => { offset += new TextEncoder().encode(paragraph).length; return { text: paragraph, afterByte: offset }; });
}
export function InsertReader({ projectId, scene, asset, client, onClose, onInserted, onRemoved }: {
  projectId: string; scene: Scene; asset: ImageAsset; client: IllustrationClient; onClose: () => void; onInserted: () => Promise<void>; onRemoved?: () => Promise<void>;
}) {
  const [reader, setReader] = useState<Reader | null>(null);
  const [manual, setManual] = useState(false);
  const [afterByte, setAfterByte] = useState<number | null>(null);
  const [caption, setCaption] = useState("");
  const [error, setError] = useState("");
  const [replacePrompt, setReplacePrompt] = useState(false);
  const [busyAction, setBusyAction] = useState<"insert" | "remove" | null>(null);
  const busy = busyAction !== null;
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    let active = true; setError(""); setReader(null); setAfterByte(null);
    void client.request("GET", client.path(projectId, `/chapters/${encodeURIComponent(scene.source.chapterId)}/reader`)).then(raw => {
    if (active) { const value = asRecord(raw); setReader((value.reader ?? value.chapter ?? value) as unknown as Reader); setReplacePrompt(false); }
    }).catch(reason => { if (active) setError(reason.message ?? String(reason)); });
    return () => { active = false; };
  }, [client, projectId, scene.source.chapterId, revision]);
  const existingPlacementIds = (reader?.blocks ?? []).flatMap(block => {
    if (block.type !== "image" || block.asset.targetId !== scene.id) return [];
    const id = block.placementId ?? block.placement_id;
    return id && block.asset.id !== asset.id ? [id] : [];
  });
  const insert = async (replace = false) => {
    if (!replace && existingPlacementIds.length) { setReplacePrompt(true); return; }
    setBusyAction("insert"); setError("");
    try {
      await client.request("POST", client.path(projectId, "/placements"), { projectId, sceneId: scene.id, assetId: asset.id, caption, expectedOutputHash: reader?.outputHash, ...(manual ? { manualAfterByte: afterByte } : {}) });
      if (replace) for (const placementId of existingPlacementIds) await client.request("DELETE", client.path(projectId, `/placements/${encodeURIComponent(placementId)}`));
      await onInserted(); onClose();
    } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); } finally { setBusyAction(null); }
  };
  const text = reader?.blocks.filter((block): block is Extract<ReaderBlock, { type: "text" }> => block.type === "text").map(block => block.text).join("") ?? "";
  const remove = async (id: string) => {
    setBusyAction("remove"); setError("");
    try { await client.request("DELETE", client.path(projectId, `/placements/${encodeURIComponent(id)}`)); await onRemoved?.(); setReplacePrompt(false); setRevision(value => value + 1); }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); } finally { setBusyAction(null); }
  };
  return <div className="ri-modal-mask"><section className="ri-modal ri-reader-modal" role="dialog" aria-modal="true" aria-labelledby="ri-insert-title"><header><h2 id="ri-insert-title">确认插入位置</h2><button type="button" onClick={onClose} disabled={busy}>关闭</button></header>
    <div className="ri-reader-controls"><p>第 {scene.chapterOrder + 1} 章 · {scene.evidence.slice(0, 100)}</p><div className="ri-segment"><button type="button" aria-pressed={!manual} onClick={() => setManual(false)}>按场景自动定位</button><button type="button" aria-pressed={manual} onClick={() => setManual(true)}>手动选择段落</button></div><label className="ri-field"><span>图片说明（可选）</span><input value={caption} onChange={event => setCaption(event.target.value)} /></label><Notice error>{error}</Notice>{error ? <button type="button" onClick={() => setRevision(value => value + 1)}>重新读取最新正文</button> : null}</div>
    <div className="ri-reader-body">{!reader ? <p role="status">{error ? "正文暂不可用，请重试读取。" : "正在读取正文…"}</p> : manual ? <><button type="button" aria-pressed={afterByte === 0} onClick={() => setAfterByte(0)}>插在章节开头</button>{paragraphPositions(text).map((paragraph, index) => <div className={afterByte === paragraph.afterByte ? "ri-paragraph ri-selected" : "ri-paragraph"} key={index}><p>{paragraph.text}</p><button type="button" aria-pressed={afterByte === paragraph.afterByte} onClick={() => setAfterByte(paragraph.afterByte)}>{afterByte === paragraph.afterByte ? "已选此段之后" : "插在此段之后"}</button></div>)}</> : reader.blocks.map((block, index) => block.type === "text" ? <p className="ri-reading-text" key={index}>{block.text}</p> : <figure key={index}><AssetImage asset={block.asset} client={client} label={block.caption || "已插入的插图"} /><figcaption>{block.caption}</figcaption>{block.placementId || block.placement_id ? <button type="button" disabled={busy} onClick={() => void remove((block.placementId ?? block.placement_id)!)}>从正文移除插图</button> : null}</figure>)}</div>
    <footer><p className="ri-hint">正文已变化或场景位置不明确时，需要重新确认位置。</p><button type="button" className="ri-primary" disabled={busy || !reader || replacePrompt || (manual && afterByte === null)} onClick={() => void insert()}>{busyAction === "remove" ? "正在移除…" : busyAction === "insert" ? "正在插入…" : "确认插入正文"}</button></footer>
  </section>{replacePrompt ? <div className="ri-modal-mask ri-replace-modal-mask" onClick={event => { if (event.target === event.currentTarget && !busy) setReplacePrompt(false); }}><section className="ri-modal ri-replace-modal" role="alertdialog" aria-modal="true" aria-labelledby="ri-replace-title"><header><h2 id="ri-replace-title">替换场景插图</h2><button type="button" onClick={() => setReplacePrompt(false)} disabled={busy}>关闭</button></header><div className="ri-modal-content"><strong>此场景已插入场景插图，是否替换？</strong><p className="ri-hint">确认后会移除当前场景已插入的图片，并插入这张图片。</p></div><footer><button type="button" disabled={busy} onClick={() => setReplacePrompt(false)}>保留原图</button><button type="button" className="ri-primary" disabled={busy} onClick={() => void insert(true)}>{busyAction === "insert" ? "正在替换…" : "确认替换"}</button></footer></section></div> : null}</div>;
}
