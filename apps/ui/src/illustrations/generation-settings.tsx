import { IMAGE_STYLES } from "./state";
import type { GenerationMode, ImageModel, ResolutionOption, SizeOption, StyleId } from "./types";

export interface NamedOption { id: string; name: string }
export function GenerationModeSelector({ mode, onChange }: { mode: GenerationMode; onChange: (mode: GenerationMode) => void }) {
  return <div className="ri-segment" aria-label="生成方式">{(["text_to_image", "image_to_image"] as const).map(value => <button type="button" key={value} aria-pressed={mode === value} className={mode === value ? "ri-active" : ""} onClick={() => onChange(value)}>{value === "text_to_image" ? "文生图" : "图生图"}</button>)}</div>;
}
export function ImageDimensionFields({ models, modelId, size, sizes, resolution, resolutions, ready = true, onModel, onSize, onResolution }: {
  models: ImageModel[]; modelId: string; size: string; sizes: SizeOption[]; resolution: string; resolutions: ResolutionOption[]; ready?: boolean;
  onModel: (id: string) => void; onSize: (size: string) => void; onResolution: (resolution: string) => void;
}) {
  const valid = sizes.some(option => option.size === size);
  return <div className="ri-form-grid">
    <label className="ri-field"><span>图像模型</span><select aria-label="图像模型" value={modelId} onChange={event => onModel(event.target.value)}><option value="">选择已接入的图像模型</option>{models.map(model => <option key={model.id} value={model.id}>{model.name}</option>)}</select></label>
    <label className="ri-field"><span>画面比例</span><select aria-label="画面比例" disabled={!ready} value={ready ? size : ""} onChange={event => onSize(event.target.value)}>{!ready ? <option value="">正在读取可用尺寸…</option> : !valid ? <option value={size}>{size} {sizes.length ? "（当前模型不支持）" : "（读取能力中）"}</option> : null}{ready ? sizes.map(option => <option key={option.size} value={option.size}>{option.ratio} · {option.size.replace("x", " × ")}</option>) : null}</select></label>
    <label className="ri-field"><span>分辨率</span><select aria-label="分辨率" disabled={!ready || !resolutions.length} value={resolutions.length ? resolution : ""} onChange={event => onResolution(event.target.value)}>{resolutions.length ? resolutions.map(option => <option key={option.value} value={option.value}>{option.value}</option>) : <option value="">默认</option>}</select></label>
  </div>;
}
export function PromptTemplateSelector({ value, options, onChange }: { value: string; options: NamedOption[]; onChange: (id: string) => void }) {
  return <label className="ri-field"><span>生图提示词模板</span><select aria-label="生图提示词模板" value={value} onChange={event => onChange(event.target.value)}><option value="">使用默认生图提示词模板</option>{options.map(option => <option key={option.id} value={option.id}>{option.name}</option>)}</select><small className="ri-hint">不选择时使用全局默认生图提示词模板。</small></label>;
}
export function PromptModelSelector({ value, options, onChange }: { value: string; options: NamedOption[]; onChange: (id: string) => void }) {
  return <label className="ri-field"><span>提示词模型</span><select aria-label="提示词模型" value={value} onChange={event => onChange(event.target.value)}><option value="">使用默认提示词模型</option>{options.map(option => <option key={option.id} value={option.id}>{option.name}</option>)}</select><small className="ri-hint">默认保持“不选择”，提交时使用模型设置中的提示词默认模型；只有手动选择时才覆盖默认模型。</small></label>;
}
export function ImageStyleSelector({ selected, multiple = false, onChange }: { selected: StyleId[]; multiple?: boolean; onChange: (styles: StyleId[]) => void }) {
  return <fieldset className="ri-style-field"><legend>画面风格{multiple ? "（可多选）" : ""}</legend><div className="ri-style-grid">{IMAGE_STYLES.map(style => <button type="button" key={style.id} aria-pressed={selected.includes(style.id)} className={selected.includes(style.id) ? "ri-active" : ""} onClick={() => onChange(multiple ? selected.includes(style.id) ? selected.filter(id => id !== style.id) : [...selected, style.id] : [style.id])}><strong>{style.label}</strong><small>{style.description}</small></button>)}</div></fieldset>;
}
