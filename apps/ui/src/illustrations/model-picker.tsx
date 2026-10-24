import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import type { RemoteImageModel } from "./model-state";

type PickerPosition = { left: number; top: number; width: number; maxHeight: number; transform?: string };
type ViewportBounds = { left: number; top: number; right: number; bottom: number };
type InitialFocus = "search" | "first" | "last";
type PickerBackdrop = { bounds: CSSProperties; wallpaper: CSSProperties };

function frameContentTransform(frame: HTMLElement) {
  const parent = frame.ownerDocument.defaultView;
  if (!parent) return null;
  const rect = frame.getBoundingClientRect(), style = parent.getComputedStyle(frame);
  const scaleX = frame.offsetWidth ? rect.width / frame.offsetWidth : 1;
  const scaleY = frame.offsetHeight ? rect.height / frame.offsetHeight : 1;
  if (scaleX <= 0 || scaleY <= 0) return null;
  // The native shell puts safe-area padding on the iframe itself. clientTop /
  // clientLeft include only its border; the child viewport starts after padding.
  const paddingLeft = Number.parseFloat(style.paddingLeft) || 0;
  const paddingTop = Number.parseFloat(style.paddingTop) || 0;
  return { parent, scaleX, scaleY,
    left: rect.left + (frame.clientLeft + paddingLeft) * scaleX,
    top: rect.top + (frame.clientTop + paddingTop) * scaleY };
}

function sameOriginViews(local: Window): Window[] {
  const views = [local];
  try {
    let view = local;
    while (view.frameElement) {
      const parent = view.frameElement.ownerDocument.defaultView;
      if (!parent || views.includes(parent)) break;
      views.push(parent); view = parent;
    }
  } catch { /* Cross-origin ancestors cannot expose their viewport geometry. */ }
  return views;
}

function viewportBounds(view: Window): ViewportBounds {
  const viewport = view.visualViewport;
  const left = viewport?.offsetLeft ?? 0, top = viewport?.offsetTop ?? 0;
  return { left, top, right: left + (viewport?.width ?? view.innerWidth), bottom: top + (viewport?.height ?? view.innerHeight) };
}

function pickerViewport(views: Window[]): ViewportBounds {
  const visible = viewportBounds(views[0]);
  let offsetX = 0, offsetY = 0, scaleX = 1, scaleY = 1;
  // Android's keyboard can shrink only the host visual viewport. Intersect every
  // accessible ancestor in local coordinates, including borders/padding/scaling.
  for (let index = 1; index < views.length; index++) {
    const frame = views[index - 1].frameElement as HTMLElement | null;
    if (!frame) break;
    const transform = frameContentTransform(frame);
    if (!transform) break;
    offsetX = transform.left + offsetX * transform.scaleX;
    offsetY = transform.top + offsetY * transform.scaleY;
    scaleX *= transform.scaleX; scaleY *= transform.scaleY;
    const ancestor = viewportBounds(views[index]);
    visible.left = Math.max(visible.left, (ancestor.left - offsetX) / scaleX);
    visible.top = Math.max(visible.top, (ancestor.top - offsetY) / scaleY);
    visible.right = Math.min(visible.right, (ancestor.right - offsetX) / scaleX);
    visible.bottom = Math.min(visible.bottom, (ancestor.bottom - offsetY) / scaleY);
  }
  return visible;
}

// The workbench deliberately delegates its wallpaper to the same-origin host.
// Repaint that viewport behind this one popup, not the intervening form controls.
function pickerBackdrop(element: HTMLElement): PickerBackdrop | null {
  const local = element.ownerDocument.defaultView;
  if (!local || local.document.documentElement.dataset.renovelThemeMode !== "custom") return null;
  let source = local, offsetX = 0, offsetY = 0, scaleX = 1, scaleY = 1;
  try {
    while (source.document.documentElement.dataset.renovelWallpaperOwner === "host") {
      const frame = source.frameElement as HTMLElement | null;
      const transform = frame && frameContentTransform(frame);
      if (!transform || transform.parent === source) break;
      offsetX = transform.left + offsetX * transform.scaleX;
      offsetY = transform.top + offsetY * transform.scaleY;
      scaleX *= transform.scaleX; scaleY *= transform.scaleY; source = transform.parent;
    }
  } catch { /* A standalone/cross-origin embed can only use its own skin surface. */ }
  const painted = source.getComputedStyle(source.document.body, "::before");
  const bounds = element.getBoundingClientRect();
  return {
    bounds: { left: bounds.left, top: bounds.top, width: bounds.width, height: bounds.height,
      backgroundColor: source.getComputedStyle(source.document.documentElement).getPropertyValue("--bg-base") },
    wallpaper: {
      left: -bounds.left - offsetX / scaleX, top: -bounds.top - offsetY / scaleY,
      width: source.innerWidth, height: source.innerHeight, transform: `scale(${1 / scaleX}, ${1 / scaleY})`,
      backgroundImage: painted.backgroundImage, backgroundSize: painted.backgroundSize,
      backgroundPosition: painted.backgroundPosition, backgroundRepeat: painted.backgroundRepeat,
      backgroundColor: painted.backgroundColor, opacity: painted.opacity,
    },
  };
}

function dropdownPosition(anchor: DOMRect, host: DOMRect, viewport: ViewportBounds): PickerPosition {
  const leftEdge = Math.max(host.left, viewport.left) + 8;
  const topEdge = Math.max(host.top, viewport.top) + 8;
  const rightEdge = Math.min(host.right, viewport.right) - 8;
  const bottomEdge = Math.min(host.bottom, viewport.bottom) - 8;
  const width = Math.max(0, Math.min(Math.max(anchor.width, 320), 560, rightEdge - leftEdge));
  const maxHeight = Math.max(0, Math.min(420, bottomEdge - topEdge));
  // An already-open picker can outlive its anchor's visible position on scroll
  // or resize. Measure space from the clipped anchor edges, not offscreen ones.
  const belowTop = Math.max(topEdge, Math.min(anchor.bottom + 6, bottomEdge));
  const aboveBottom = Math.max(topEdge, Math.min(anchor.top - 6, bottomEdge));
  const below = bottomEdge - belowTop, above = aboveBottom - topEdge;
  const minimum = Math.min(220, maxHeight);
  if (below >= minimum) return { left: Math.max(leftEdge, Math.min(anchor.left, rightEdge - width)), top: belowTop, width, maxHeight: Math.min(maxHeight, below) };
  if (above >= minimum) return { left: Math.max(leftEdge, Math.min(anchor.left, rightEdge - width)), top: aboveBottom, width, maxHeight: Math.min(maxHeight, above), transform: "translateY(-100%)" };
  return { left: leftEdge, top: topEdge, width, maxHeight };
}

export function ModelPicker({ label, value, models, onChange, required = false, placeholder }: {
  label: string; value: string; models: RemoteImageModel[]; onChange: (id: string) => void; required?: boolean; placeholder: string;
}) {
  const id = useId(), [open, setOpen] = useState(false), [query, setQuery] = useState("");
  const [position, setPosition] = useState<PickerPosition | null>(null);
  const [backdrop, setBackdrop] = useState<PickerBackdrop | null>(null);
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
    const views = sameOriginViews(window);
    const update = () => {
      if (!anchor.current) return;
      const bounds = portalHost === document.body ? new DOMRect(0, 0, innerWidth, innerHeight) : portalHost.getBoundingClientRect();
      setPosition(dropdownPosition(anchor.current.getBoundingClientRect(), bounds, pickerViewport(views)));
    };
    update();
    const scrolled = (event: Event) => { if (!(event.target instanceof Node) || !popup.current?.contains(event.target)) update(); };
    const viewports = views.map(view => view.visualViewport);
    for (const view of views) {
      view.addEventListener("resize", update); view.document.addEventListener("scroll", scrolled, true);
    }
    for (const viewport of viewports) {
      viewport?.addEventListener("resize", update); viewport?.addEventListener("scroll", update);
    }
    const observer = new ResizeObserver(update); observer.observe(anchor.current); observer.observe(portalHost);
    for (const view of views) if (view.frameElement) observer.observe(view.frameElement);
    return () => {
      observer.disconnect();
      for (const view of views) {
        view.removeEventListener("resize", update); view.document.removeEventListener("scroll", scrolled, true);
      }
      for (const viewport of viewports) {
        viewport?.removeEventListener("resize", update); viewport?.removeEventListener("scroll", update);
      }
    };
  }, [open, portalHost]);
  useLayoutEffect(() => {
    if (!open || !position || !popup.current) { setBackdrop(null); return; }
    const update = () => {
      const next = popup.current ? pickerBackdrop(popup.current) : null;
      setBackdrop(previous => JSON.stringify(previous) === JSON.stringify(next) ? previous : next);
    };
    const documents: Document[] = [document];
    try {
      let view: Window | null = window;
      while (view?.frameElement) {
        const parentDocument: Document = view.frameElement.ownerDocument;
        if (documents.includes(parentDocument)) break;
        documents.push(parentDocument); view = parentDocument.defaultView;
      }
    } catch { /* Cross-origin embeds keep the local wallpaper fallback. */ }
    const observer = new ResizeObserver(update); observer.observe(popup.current);
    const styles = new MutationObserver(update);
    for (const doc of documents) {
      styles.observe(doc.documentElement, { attributes: true, attributeFilter: ["style", "data-renovel-theme-mode", "data-renovel-wallpaper-owner"] });
      doc.defaultView?.addEventListener("renovel-skin-applied", update);
      doc.defaultView?.addEventListener("resize", update); doc.addEventListener("scroll", update, true);
    }
    update();
    return () => {
      observer.disconnect(); styles.disconnect();
      for (const doc of documents) {
        doc.defaultView?.removeEventListener("renovel-skin-applied", update);
        doc.defaultView?.removeEventListener("resize", update); doc.removeEventListener("scroll", update, true);
      }
    };
  }, [open, position]);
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
  // A landscape keyboard can leave only 150px for the popup. Keep one controls
  // row so the searchable, scrollable candidates are not pushed behind it.
  const compact = position !== null && position.maxHeight < 240;
  const dropdown = open ? <div ref={popup} id={`${id}-choices`} className="ri-model-candidates ri-model-dropdown" style={{ ...position, visibility: position ? "visible" : "hidden" }}>
    {!compact ? <div className="ri-picker-heading"><strong>{label}候选</strong><button type="button" onClick={() => close(true)} aria-label={`关闭${label}候选列表`}>关闭</button></div> : null}
    <div className="ri-picker-search"><label className="ri-field"><span className="ri-sr-only">搜索{label}候选</span><input ref={search} type="search" value={query} onChange={event => setQuery(event.target.value)} onKeyDown={openWithArrow} placeholder="按模型 ID 或分组搜索" /></label>{compact ? <button type="button" onClick={() => close(true)} aria-label={`关闭${label}候选列表`}>关闭</button> : <button type="button" onClick={() => { setQuery(""); search.current?.focus(); }}>查看全部（{models.length}）</button>}</div>
    <p className={compact ? "ri-sr-only" : "ri-hint"} role="status">显示 {matches.length} / {models.length} 个候选；当前选择不随列表刷新改变。</p>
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
    {portalHost && dropdown ? createPortal(<>{backdrop ? <div className="ri-model-popup-backdrop" aria-hidden="true" style={backdrop.bounds}><div className="ri-model-popup-wallpaper" style={backdrop.wallpaper} /></div> : null}{dropdown}</>, portalHost) : null}
  </section>;
}
