import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import type { RemoteImageModel } from "./model-state";

type PickerPosition = { left: number; top: number; width: number; maxHeight: number; transform?: string };
type InitialFocus = "search" | "first" | "last";

function dropdownPosition(anchor: DOMRect, host: DOMRect, viewport: VisualViewport | null): PickerPosition {
  const leftEdge = Math.max(host.left, viewport?.offsetLeft ?? 0) + 8;
  const topEdge = Math.max(host.top, viewport?.offsetTop ?? 0) + 8;
  const rightEdge = Math.min(host.right, (viewport?.offsetLeft ?? 0) + (viewport?.width ?? innerWidth)) - 8;
  const bottomEdge = Math.min(host.bottom, (viewport?.offsetTop ?? 0) + (viewport?.height ?? innerHeight)) - 8;
  const width = Math.max(0, Math.min(Math.max(anchor.width, 320), 560, rightEdge - leftEdge));
  const maxHeight = Math.max(0, Math.min(420, bottomEdge - topEdge));
  const below = bottomEdge - anchor.bottom - 6, above = anchor.top - topEdge - 6;
  const minimum = Math.min(220, maxHeight);
  if (below >= minimum) return { left: Math.max(leftEdge, Math.min(anchor.left, rightEdge - width)), top: anchor.bottom + 6, width, maxHeight: Math.min(maxHeight, below) };
  if (above >= minimum) return { left: Math.max(leftEdge, Math.min(anchor.left, rightEdge - width)), top: anchor.top - 6, width, maxHeight: Math.min(maxHeight, above), transform: "translateY(-100%)" };
  return { left: leftEdge, top: topEdge, width, maxHeight };
}

export function ModelPicker({ label, value, models, onChange, required = false, placeholder }: {
  label: string; value: string; models: RemoteImageModel[]; onChange: (id: string) => void; required?: boolean; placeholder: string;
}) {
  const id = useId(), [open, setOpen] = useState(false), [query, setQuery] = useState("");
  const [position, setPosition] = useState<PickerPosition | null>(null);
  const root = useRef<HTMLElement>(null), anchor = useRef<HTMLDivElement>(null), popup = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null), listTrigger = useRef<HTMLButtonElement>(null);
  const search = useRef<HTMLInputElement>(null), initialFocus = useRef<InitialFocus>("search");
  const matches = models.filter(model => `${model.id} ${model.group ?? ""}`.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()));
  const portalHost = root.current?.closest<HTMLElement>(".renovel-illustrations") ?? (typeof document === "undefined" ? null : document.body);
  const close = (restoreFocus = false) => { setOpen(false); if (restoreFocus) trigger.current?.focus({ preventScroll: true }); };
  const focusOption = (edge: "first" | "last") => {
    const options = popup.current?.querySelectorAll<HTMLButtonElement>('[role="option"]');
    if (options?.length) options[edge === "first" ? 0 : options.length - 1].focus();
  };
  const show = (focus: InitialFocus = "search") => {
    initialFocus.current = focus; setQuery(""); setPosition(null); setOpen(true);
    anchor.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  };
  const toggle = () => { if (open) close(); else show(); };
  useLayoutEffect(() => {
    if (!open || !anchor.current || !portalHost) return;
    const update = () => {
      if (!anchor.current) return;
      const bounds = portalHost === document.body ? new DOMRect(0, 0, innerWidth, innerHeight) : portalHost.getBoundingClientRect();
      setPosition(dropdownPosition(anchor.current.getBoundingClientRect(), bounds, window.visualViewport));
    };
    update();
    const scrolled = (event: Event) => { if (!(event.target instanceof Node) || !popup.current?.contains(event.target)) update(); };
    window.addEventListener("resize", update); document.addEventListener("scroll", scrolled, true);
    window.visualViewport?.addEventListener("resize", update); window.visualViewport?.addEventListener("scroll", update);
    const observer = new ResizeObserver(update); observer.observe(anchor.current); observer.observe(portalHost);
    return () => {
      observer.disconnect(); window.removeEventListener("resize", update); document.removeEventListener("scroll", scrolled, true);
      window.visualViewport?.removeEventListener("resize", update); window.visualViewport?.removeEventListener("scroll", update);
    };
  }, [open, portalHost]);
  const positioned = Boolean(position);
  useEffect(() => {
    if (!open || !positioned) return;
    if (initialFocus.current === "search") search.current?.focus({ preventScroll: true }); else focusOption(initialFocus.current);
    const outside = (event: Event) => {
      if (event.target instanceof Node && !trigger.current?.contains(event.target) && !listTrigger.current?.contains(event.target) && !popup.current?.contains(event.target)) close();
    };
    const escape = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); close(true); }
    };
    document.addEventListener("pointerdown", outside, true); document.addEventListener("focusin", outside);
    document.addEventListener("keydown", escape, true);
    return () => { document.removeEventListener("pointerdown", outside, true); document.removeEventListener("focusin", outside); document.removeEventListener("keydown", escape, true); };
  }, [open, positioned]);
  const openWithArrow = (event: KeyboardEvent<HTMLElement>) => {
    if (!["ArrowDown", "ArrowUp"].includes(event.key)) return;
    event.preventDefault(); const edge = event.key === "ArrowDown" ? "first" : "last";
    if (open) focusOption(edge); else show(edge);
  };
  const moveFocus = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    const buttons = [...event.currentTarget.parentElement!.querySelectorAll<HTMLButtonElement>('[role="option"]')];
    const index = buttons.indexOf(event.currentTarget);
    const next = event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1 : (index + (event.key === "ArrowDown" ? 1 : -1) + buttons.length) % buttons.length;
    buttons[next]?.focus();
  };
  const dropdown = open ? <div ref={popup} id={`${id}-choices`} className="ri-model-candidates ri-model-dropdown" style={{ ...position, visibility: position ? "visible" : "hidden" }}>
    <div className="ri-picker-heading"><strong>{label}候选</strong><button type="button" onClick={() => close(true)} aria-label={`关闭${label}候选列表`}>关闭</button></div>
    <div className="ri-picker-search"><label className="ri-field"><span className="ri-sr-only">搜索{label}候选</span><input ref={search} type="search" value={query} onChange={event => setQuery(event.target.value)} onKeyDown={openWithArrow} placeholder="按模型 ID 或分组搜索" /></label><button type="button" onClick={() => { setQuery(""); search.current?.focus(); }}>查看全部（{models.length}）</button></div>
    <p className="ri-hint" role="status">显示 {matches.length} / {models.length} 个候选；当前选择不随列表刷新改变。</p>
    <div id={`${id}-listbox`} className="ri-model-options" role="listbox" aria-label={`${label}候选列表`}>{matches.map(model => <button type="button" role="option" key={model.id} tabIndex={model.id === value ? 0 : -1} aria-selected={model.id === value} onKeyDown={moveFocus} onClick={() => { onChange(model.id); close(true); }}><span className="ri-model-id-value">{model.id}</span>{model.group ? <small>{model.group}</small> : null}{model.id === value ? <small>已选</small> : null}</button>)}</div>
    {!models.length ? <p className="ri-hint">尚无候选，请先获取模型列表，也可以直接填写模型 ID。</p> : !matches.length ? <p className="ri-hint">没有匹配项；清空搜索即可查看完整清单。</p> : null}
  </div> : null;
  return <section ref={root} className="ri-model-picker" aria-label={`${label}选择器`}>
    <div className="ri-field"><label className="ri-model-picker-label" htmlFor={id}>{label} {required ? <b>*</b> : null}</label>
      <div className="ri-model-input-row" ref={anchor}><textarea id={id} className="ri-model-id-input" rows={2} wrap="soft" spellCheck={false} autoComplete="off" value={value} placeholder={placeholder}
        onKeyDown={event => { if (event.altKey) openWithArrow(event); }} onChange={event => onChange(event.target.value.replace(/[\r\n]/g, ""))} />
        <button ref={trigger} className="ri-model-dropdown-trigger" type="button" aria-label={`选择${label}`} aria-expanded={open} aria-controls={`${id}-listbox`} aria-haspopup="listbox" onClick={toggle} onKeyDown={openWithArrow}><svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true"><path d={open ? "m6 15 6-6 6 6" : "m6 9 6 6 6-6"} /></svg></button></div>
    </div>
    {value ? <p className="ri-selected-model-id"><span>当前 ID</span><code className="ri-model-id-value">{value}</code></p> : null}
    <div className="ri-picker-actions"><button ref={listTrigger} type="button" aria-expanded={open} aria-controls={`${id}-listbox`} aria-haspopup="listbox" onClick={toggle} onKeyDown={openWithArrow}>{open ? "收起模型列表" : `查看完整模型列表（${models.length}）`}</button><span className="ri-hint">可手动填写；搜索仅筛选候选</span></div>
    {portalHost && dropdown ? createPortal(dropdown, portalHost) : null}
  </section>;
}
