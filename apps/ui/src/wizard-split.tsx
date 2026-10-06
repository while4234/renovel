import { useEffect, useRef, useState } from "react";
import { Button, Card, ErrorState, LoadingState, StatusBadge, TextField } from "./components/ui";
import type { CatalogRequest } from "./project-catalog";

export type SplitPreset = "auto" | "chinese" | "english" | "custom";

export type SplitOptions = {
  preset: SplitPreset;
  custom_pattern: string | null;
  max_input_bytes: number;
  max_chapters: number;
  max_nodes: number;
  allow_short_numeric: boolean;
};

export type SplitPreviewNode = {
  kind: string;
  title: string | null;
  /** Kept only to replay the exact server preview during confirmation; never rendered. */
  text: string;
  byteStart: number;
  byteEnd: number;
  volumeNumber: number | null;
  chapterNumber: number | null;
  rule: string;
  score: number;
};

export type SplitPreview = {
  inputHash: string;
  inputByteLen: number;
  options: SplitOptions;
  preset: SplitPreset;
  nodes: SplitPreviewNode[];
  chapterCount: number;
  volumeCount: number;
  warnings: string[];
  requiresConfirmation: boolean;
};

export type WizardSplitProps = {
  request: CatalogRequest;
  sourceId: string | null;
  sourceRevision: number | null;
  onConfirmed: (splitRevision: number) => void;
};

type RawRecord = Record<string, unknown>;

const DEFAULT_OPTIONS: SplitOptions = {
  preset: "auto",
  custom_pattern: null,
  max_input_bytes: 50 * 1024 * 1024,
  max_chapters: 20_000,
  max_nodes: 50_000,
  allow_short_numeric: false,
};

function record(value: unknown): RawRecord {
  return value && typeof value === "object" && !Array.isArray(value) ? value as RawRecord : {};
}

function stringValue(value: unknown): string {
  return typeof value === "string" ? value : value == null ? "" : String(value);
}

function numberValue(value: unknown, fallback = 0): number {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (typeof value === "string" && value.trim() && Number.isFinite(Number(value))) return Number(value);
  return fallback;
}

function boolValue(value: unknown): boolean {
  return value === true || value === "true";
}

function presetValue(value: unknown): SplitPreset {
  const normalized = stringValue(value).toLowerCase();
  return normalized === "chinese" || normalized === "english" || normalized === "custom" ? normalized : "auto";
}

function optionsFrom(value: unknown): SplitOptions {
  const source = record(value);
  return {
    preset: presetValue(source.preset),
    custom_pattern: stringValue(source.custom_pattern ?? source.customPattern) || null,
    max_input_bytes: numberValue(source.max_input_bytes ?? source.maxInputBytes, DEFAULT_OPTIONS.max_input_bytes),
    max_chapters: numberValue(source.max_chapters ?? source.maxChapters, DEFAULT_OPTIONS.max_chapters),
    max_nodes: numberValue(source.max_nodes ?? source.maxNodes, DEFAULT_OPTIONS.max_nodes),
    allow_short_numeric: boolValue(source.allow_short_numeric ?? source.allowShortNumeric),
  };
}

function previewFrom(value: unknown): SplitPreview {
  const source = record(value);
  const nodes = Array.isArray(source.nodes) ? source.nodes.map((item) => {
    const node = record(item);
    return {
      kind: stringValue(node.kind) || "matter",
      title: stringValue(node.title) || null,
      text: stringValue(node.text),
      byteStart: numberValue(node.byte_start ?? node.byteStart),
      byteEnd: numberValue(node.byte_end ?? node.byteEnd),
      volumeNumber: numberValue(node.volume_number ?? node.volumeNumber) || null,
      chapterNumber: numberValue(node.chapter_number ?? node.chapterNumber) || null,
      rule: stringValue(node.rule) || "未标注",
      score: numberValue(node.score),
    } satisfies SplitPreviewNode;
  }) : [];
  return {
    inputHash: stringValue(source.input_hash ?? source.inputHash),
    inputByteLen: numberValue(source.input_byte_len ?? source.inputByteLen),
    options: optionsFrom(source.options),
    preset: presetValue(source.preset),
    nodes,
    chapterCount: numberValue(source.chapter_count ?? source.chapterCount, nodes.filter((node) => node.kind === "chapter").length),
    volumeCount: numberValue(source.volume_count ?? source.volumeCount),
    warnings: Array.isArray(source.warnings) ? source.warnings.map(stringValue).filter(Boolean) : [],
    requiresConfirmation: boolValue(source.requires_confirmation ?? source.requiresConfirmation),
  };
}

function previewToRequest(preview: SplitPreview): RawRecord {
  return {
    input_hash: preview.inputHash,
    input_byte_len: preview.inputByteLen,
    options: preview.options,
    preset: preview.preset,
    nodes: preview.nodes.map((node) => ({
      kind: node.kind,
      title: node.title,
      text: node.text,
      byte_start: node.byteStart,
      byte_end: node.byteEnd,
      volume_number: node.volumeNumber,
      chapter_number: node.chapterNumber,
      volume_index: null,
      chapter_index: null,
      rule: node.rule,
      score: node.score,
    })),
    chapter_count: preview.chapterCount,
    volume_count: preview.volumeCount,
    warnings: preview.warnings,
    requires_confirmation: preview.requiresConfirmation,
  };
}

function displayKind(kind: string): string {
  const labels: Record<string, string> = { chapter: "章节", volume: "卷", "front-matter": "前置内容", "back-matter": "后置内容", matter: "正文片段", "volume-matter": "卷内内容", "whole-document": "全文" };
  return labels[kind] ?? kind;
}

function displayPreset(preset: SplitPreset): string {
  return ({ auto: "自动", chinese: "中文", english: "英文", custom: "自定义" } satisfies Record<SplitPreset, string>)[preset];
}

export function WizardSplit({ request, sourceId, sourceRevision, onConfirmed }: WizardSplitProps) {
  const [options, setOptions] = useState<SplitOptions>(DEFAULT_OPTIONS);
  const [preview, setPreview] = useState<SplitPreview | null>(null);
  const [busy, setBusy] = useState<"preview" | "confirm" | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const operation = useRef(0);

  useEffect(() => {
    operation.current += 1;
    setPreview(null);
    setError("");
    setNotice("");
    setBusy(null);
  }, [sourceId, sourceRevision]);

  const previewSplit = async () => {
    if (busy || !sourceId || !sourceRevision) return;
    const currentOperation = ++operation.current;
    try {
      setBusy("preview"); setError(""); setNotice("");
      let requestOptions = options;
      let payload = await request<{ preview?: unknown }>(`/api/sources/${encodeURIComponent(sourceId)}/split/preview?source_revision=${sourceRevision}`, { method: "POST", body: JSON.stringify(requestOptions) });
      let nextPreview = previewFrom(payload.preview ?? payload);
      if (nextPreview.chapterCount === 0 && options.preset === "custom") {
        // A stale custom rule must not make the Android and desktop wizard
        // disagree. Retry with the same automatic parser used by the legacy
        // workbench bridge, then confirm that exact preview below.
        requestOptions = DEFAULT_OPTIONS;
        payload = await request<{ preview?: unknown }>(`/api/sources/${encodeURIComponent(sourceId)}/split/preview?source_revision=${sourceRevision}`, { method: "POST", body: JSON.stringify(requestOptions) });
        nextPreview = previewFrom(payload.preview ?? payload);
        if (nextPreview.chapterCount > 0) setOptions(requestOptions);
      }
      if (currentOperation !== operation.current) return;
      setPreview(nextPreview);
      setNotice(nextPreview.chapterCount > 0 ? "拆分预览已生成。确认前请检查章数和边界元数据。" : "未识别到章节，请检查原文标题格式。");
    } catch (cause) {
      if (currentOperation === operation.current) setError(cause instanceof Error ? cause.message : "拆分预览失败");
    } finally {
      if (currentOperation === operation.current) setBusy(null);
    }
  };

  const confirmSplit = async () => {
    if (busy || !sourceId || !sourceRevision || !preview) return;
    const currentOperation = ++operation.current;
    try {
      setBusy("confirm"); setError(""); setNotice("");
      const payload = await request<{ split_revision?: unknown; splitRevision?: unknown; revision?: number }>(`/api/sources/${encodeURIComponent(sourceId)}/split/confirm?source_revision=${sourceRevision}`, { method: "POST", body: JSON.stringify({ options: preview.options, preview: previewToRequest(preview) }) });
      if (currentOperation !== operation.current) return;
      const saved = record(payload.split_revision ?? payload.splitRevision);
      const revision = numberValue(saved.revision ?? payload.revision);
      if (!revision) throw new Error("服务端未返回拆分修订号");
      setNotice(`拆分修订 ${revision} 已确认并保存。`);
      onConfirmed(revision);
    } catch (cause) {
      if (currentOperation === operation.current) setError(cause instanceof Error ? cause.message : "确认拆分失败");
    } finally {
      if (currentOperation === operation.current) setBusy(null);
    }
  };

  if (!sourceId || !sourceRevision) return <Card className="wizard-split-card"><div className="wizard-split-empty"><StatusBadge tone="warning">需要原文</StatusBadge><h2>先导入原文</h2><p>选择 TXT 原文并等待服务端确认版本后，才能生成拆分预览。</p></div></Card>;

  return <Card className="wizard-split-card"><div className="wizard-split-header"><div><p className="eyebrow">拆分预览</p><h2>确认章节边界</h2><p className="field-hint">原文版本 {sourceRevision}。此处只展示章数、标题、字节边界和规则评分，不展示原文正文。</p></div><StatusBadge tone={preview ? "success" : "neutral"}>{preview ? "已生成预览" : "尚未预览"}</StatusBadge></div>
    <div className="wizard-split-options"><label className="field"><span>拆分规则</span><select className="text-input" value={options.preset} disabled={busy !== null} onChange={(event) => setOptions((current) => ({ ...current, preset: event.target.value as SplitPreset, custom_pattern: event.target.value === "custom" ? current.custom_pattern : null }))}><option value="auto">自动识别</option><option value="chinese">中文章节</option><option value="english">英文章节</option><option value="custom">自定义正则</option></select></label><TextField label="自定义正则（可选）" value={options.custom_pattern ?? ""} disabled={busy !== null || options.preset !== "custom"} onChange={(event) => setOptions((current) => ({ ...current, custom_pattern: event.target.value || null }))} placeholder="例如：^第.+章" hint="仅用于识别边界，不会被写入原文。" /></div>
    <div className="wizard-split-actions"><Button variant="secondary" onClick={() => void previewSplit()} loading={busy === "preview"} disabled={busy !== null}>生成预览</Button><Button onClick={() => void confirmSplit()} loading={busy === "confirm"} disabled={!preview || busy !== null}>确认拆分并继续</Button></div>
    {error ? <ErrorState title="拆分操作失败" description={error} action={<Button variant="secondary" onClick={() => void (preview ? previewSplit() : previewSplit())} disabled={busy !== null}>重试</Button>} /> : null}{notice ? <p className="wizard-split-notice" role="status">{notice}</p> : null}
    {preview ? <div className="wizard-split-preview" aria-live="polite"><div className="wizard-split-summary"><div><strong>{preview.chapterCount.toLocaleString()}</strong><span>章节</span></div><div><strong>{preview.volumeCount.toLocaleString()}</strong><span>卷</span></div><div><strong>{preview.nodes.length.toLocaleString()}</strong><span>节点</span></div><div><strong>{preview.inputByteLen.toLocaleString()}</strong><span>输入字节</span></div><div><strong>{displayPreset(preview.preset)}</strong><span>规则</span></div></div>{preview.warnings.length ? <ul className="wizard-split-warnings">{preview.warnings.map((warning) => <li key={warning}>{warning}</li>)}</ul> : null}<div className="wizard-split-node-list" role="list" aria-label="拆分节点元数据">{preview.nodes.slice(0, 200).map((node, index) => <div className="wizard-split-node" role="listitem" key={`${node.byteStart}-${node.byteEnd}-${index}`}><div><strong>{node.title || `${displayKind(node.kind)} ${index + 1}`}</strong><span>{displayKind(node.kind)} · {node.rule}</span></div><span className="wizard-split-boundary">byte {node.byteStart.toLocaleString()}–{node.byteEnd.toLocaleString()} · score {node.score}</span></div>)}</div>{preview.nodes.length > 200 ? <p className="field-hint">仅显示前 200 个节点；完整边界已由服务端保存在当前预览中。</p> : null}</div> : null}
  </Card>;
}
