import { useState } from "react";
import { Button, Card, StatusBadge, TextField } from "./components/ui";
import type { CatalogRequest } from "./project-catalog";

export type TemplateCategoryDocument = {
  id: string;
  name: string;
  conditions: string;
  enabled: boolean;
  order: number;
  [key: string]: unknown;
};

export type TemplateDocumentState = {
  schemaVersion: number;
  id: string;
  name: string;
  revision: number;
  systemPrompt: string;
  systemPromptAfter: string;
  summaryPrompt: string;
  identification: { categories: TemplateCategoryDocument[]; [key: string]: unknown };
  rewriting: { commonPrompt: string; categoryPrompts: Record<string, string>; [key: string]: unknown };
  [key: string]: unknown;
};

export type TemplateDocumentEditorProps = {
  request: CatalogRequest;
  templateId: string;
  document: TemplateDocumentState;
  onDocumentChange: (document: TemplateDocumentState) => void;
  onSaved: (document: TemplateDocumentState, revision: number) => void;
  onError: (message: string) => void;
};

const newCategoryId = () => `category-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;

function updateCategory(
  document: TemplateDocumentState,
  index: number,
  patch: Partial<TemplateCategoryDocument>,
): TemplateDocumentState {
  const categories = document.identification.categories.map((category, categoryIndex) => categoryIndex === index ? { ...category, ...patch } : category);
  return { ...document, identification: { ...document.identification, categories } };
}

export function TemplateDocumentEditor({ request, templateId, document, onDocumentChange, onSaved, onError }: TemplateDocumentEditorProps) {
  const [activeTab, setActiveTab] = useState<"system" | "scene" | "rewrite">("system");
  const [systemPromptPart, setSystemPromptPart] = useState<"before" | "after">("before");
  const [saving, setSaving] = useState(false);
  const update = (patch: Partial<TemplateDocumentState>) => onDocumentChange({ ...document, ...patch });
  const updateRewriting = (patch: Partial<TemplateDocumentState["rewriting"]>) => onDocumentChange({ ...document, rewriting: { ...document.rewriting, ...patch } });
  const save = async () => {
    if (saving) return;
    try {
      setSaving(true);
      const payload = await request<{ document?: TemplateDocumentState; revision?: number }>(`/api/templates/${encodeURIComponent(templateId)}/document`, {
        method: "PUT",
        body: JSON.stringify({ expectedRevision: document.revision, document }),
      });
      const saved = payload.document ?? { ...document, revision: payload.revision ?? document.revision + 1 };
      onSaved(saved, payload.revision ?? saved.revision);
    } catch (cause) {
      onError(cause instanceof Error ? cause.message : "模板正文保存失败");
    } finally {
      setSaving(false);
    }
  };
  const addCategory = () => {
    const id = newCategoryId();
    const categories = [...document.identification.categories, { id, name: "新场景规则", conditions: "", enabled: true, order: document.identification.categories.length }];
    onDocumentChange({ ...document, identification: { ...document.identification, categories }, rewriting: { ...document.rewriting, categoryPrompts: { ...document.rewriting.categoryPrompts, [id]: "" } } });
  };
  const removeCategory = (index: number) => {
    const category = document.identification.categories[index];
    if (!category) return;
    const categories = document.identification.categories.filter((_, categoryIndex) => categoryIndex !== index).map((item, order) => ({ ...item, order }));
    const categoryPrompts = { ...document.rewriting.categoryPrompts };
    delete categoryPrompts[category.id];
    onDocumentChange({ ...document, identification: { ...document.identification, categories }, rewriting: { ...document.rewriting, categoryPrompts } });
  };
  const categoryCount = document.identification.categories.length;
  const selectedSystemPrompt = systemPromptPart === "before" ? document.systemPrompt : document.systemPromptAfter;
  const selectedSystemPromptLabel = systemPromptPart === "before" ? "前置系统提示词" : "后置系统提示词";
  const selectedSystemPromptHint = systemPromptPart === "before"
    ? "放在所有上下文的开头。"
    : "放在 system 指令的尾部，高于章节原文等 user 数据；旧模板默认为空，可手动填写并保存。";
  const updateSelectedSystemPrompt = (value: string) => {
    onDocumentChange({
      ...document,
      ...(systemPromptPart === "before" ? { systemPrompt: value } : { systemPromptAfter: value }),
    });
  };
  const jumpTo = (tab: "system" | "scene" | "rewrite") => {
    setActiveTab(tab);
    globalThis.document.getElementById(`template-tab-${tab}`)?.scrollIntoView({ behavior: "smooth", block: "start" });
  };

  return <div className="template-document-editor">
    <div className="template-editor-header"><div><p className="eyebrow">RENovel 对应编辑器</p><h2>模板具体规则</h2><p className="field-hint">系统破甲、场景识别条件、通用改写和每个场景的改写规则都以结构化字段保存。修订 {document.revision}。</p></div><StatusBadge tone="success">可编辑</StatusBadge></div>
    <div className="template-editor-actions"><Button onClick={() => void save()} loading={saving} disabled={saving}>保存全部规则</Button><span className="field-hint">保存会追加新修订，项目快照继续绑定旧修订。</span></div>
    <div className="template-editor-tabs" role="tablist" aria-label="模板规则页签"><button type="button" role="tab" aria-selected={activeTab === "system"} className={activeTab === "system" ? "template-editor-tab template-editor-tab-active" : "template-editor-tab"} onClick={() => jumpTo("system")}>🔒 系统破甲</button><button type="button" role="tab" aria-selected={activeTab === "scene"} className={activeTab === "scene" ? "template-editor-tab template-editor-tab-active" : "template-editor-tab"} onClick={() => jumpTo("scene")}>◎ 场景识别 <span>{categoryCount}</span></button><button type="button" role="tab" aria-selected={activeTab === "rewrite"} className={activeTab === "rewrite" ? "template-editor-tab template-editor-tab-active" : "template-editor-tab"} onClick={() => jumpTo("rewrite")}>✎ 改写规则</button></div>
    <div id="template-tab-system"><Card className="template-prompt-section"><div className="card-heading"><div><p className="eyebrow">系统破甲</p><h3>{selectedSystemPromptLabel}</h3><p className="field-hint">{selectedSystemPromptHint}</p></div><StatusBadge tone={selectedSystemPrompt.trim() ? "success" : systemPromptPart === "before" ? "warning" : "neutral"}>{selectedSystemPrompt.trim() ? "已配置" : "为空"}</StatusBadge></div><label className="field template-prompt-selector"><span>提示词位置</span><select className="text-input" value={systemPromptPart} onChange={(event) => setSystemPromptPart(event.target.value as "before" | "after")} aria-label="选择系统提示词位置"><option value="before">前置系统提示词</option><option value="after">后置系统提示词</option></select></label><textarea className="text-input template-prompt-textarea" value={selectedSystemPrompt} onChange={(event) => updateSelectedSystemPrompt(event.target.value)} aria-label={selectedSystemPromptLabel} /></Card><Card className="template-prompt-section"><div className="card-heading"><div><p className="eyebrow">章节总结</p><h3>总结规则</h3></div><StatusBadge tone={document.summaryPrompt.trim() ? "success" : "neutral"}>{document.summaryPrompt.trim() ? "已配置" : "未配置"}</StatusBadge></div><textarea className="text-input template-prompt-textarea" value={document.summaryPrompt} onChange={(event) => update({ summaryPrompt: event.target.value })} aria-label="章节总结规则" /></Card></div>
    <div id="template-tab-scene"><Card className="template-prompt-section"><div className="card-heading"><div><p className="eyebrow">场景识别</p><h3>剧情场景规则 <span className="template-count">{categoryCount}</span></h3><p className="field-hint">每条规则对应 RENovel 的一个场景卡片；条件文本用于识别，启用状态会随模板保存。</p></div><Button variant="secondary" size="sm" onClick={addCategory}>添加规则</Button></div><div className="template-category-editor-list">{document.identification.categories.map((category, index) => <div className="template-category-editor" key={`${category.id}-${index}`}><div className="template-category-editor-heading"><strong>#{String(index + 1).padStart(2, "0")} {category.name || "未命名场景"}</strong><span className="template-category-id">{category.id}</span><label className="template-enabled-toggle"><input type="checkbox" checked={category.enabled} onChange={(event) => onDocumentChange(updateCategory(document, index, { enabled: event.target.checked }))} />启用</label><Button variant="quiet" size="sm" onClick={() => removeCategory(index)}>删除</Button></div><div className="template-category-fields"><TextField label="ID 标识" value={category.id} onChange={(event) => { const nextId = event.target.value.trim() || category.id; const prompts = { ...document.rewriting.categoryPrompts }; if (nextId !== category.id) { prompts[nextId] = prompts[category.id] ?? ""; delete prompts[category.id]; } onDocumentChange(updateCategory({ ...document, rewriting: { ...document.rewriting, categoryPrompts: prompts } }, index, { id: nextId })); }} /><TextField label="场景名称" value={category.name} onChange={(event) => onDocumentChange(updateCategory(document, index, { name: event.target.value }))} /><label className="field"><span>触发条件 / 场景规则</span><textarea className="text-input template-rule-textarea" value={category.conditions} onChange={(event) => onDocumentChange(updateCategory(document, index, { conditions: event.target.value }))} aria-label={`${category.name || "场景"}触发条件`} /></label></div></div>)}</div>{categoryCount === 0 ? <p className="field-hint">还没有场景规则。点击“添加规则”创建第一条。</p> : null}</Card></div>
    <div id="template-tab-rewrite" className="template-rewrite-grid"><Card className="template-prompt-section"><div className="card-heading"><div><p className="eyebrow">改写规则</p><h3>通用指导</h3></div><StatusBadge tone={document.rewriting.commonPrompt.trim() ? "success" : "warning"}>{document.rewriting.commonPrompt.trim() ? "已配置" : "为空"}</StatusBadge></div><textarea className="text-input template-prompt-textarea template-common-prompt" value={document.rewriting.commonPrompt} onChange={(event) => updateRewriting({ commonPrompt: event.target.value })} aria-label="通用改写规则" /></Card><Card className="template-prompt-section"><div className="card-heading"><div><p className="eyebrow">改写规则</p><h3>场景特定 <span className="template-count">{categoryCount}</span></h3></div><StatusBadge tone="success">按场景保存</StatusBadge></div><div className="template-category-prompts">{document.identification.categories.map((category, index) => <label className="field" key={`${category.id}-prompt`}><span>{String(index + 1).padStart(2, "0")} · {category.name || category.id}</span><textarea className="text-input template-rule-textarea" value={document.rewriting.categoryPrompts[category.id] ?? ""} onChange={(event) => updateRewriting({ categoryPrompts: { ...document.rewriting.categoryPrompts, [category.id]: event.target.value } })} aria-label={`${category.name || "场景"}改写规则`} /></label>)}</div>{categoryCount === 0 ? <p className="field-hint">添加场景识别规则后，可为每个场景填写具体改写规则。</p> : null}</Card></div>
  </div>;
}
