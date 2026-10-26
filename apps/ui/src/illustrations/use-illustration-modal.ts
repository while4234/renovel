import { useEffect, useRef, type RefObject } from "react";

export function useIllustrationModal(dialog: RefObject<HTMLElement | null>, host: HTMLElement | null, parentSelector: string, onClose: () => void) {
  const close = useRef(onClose); close.current = onClose;
  useEffect(() => {
    const parent = host?.querySelector<HTMLElement>(parentSelector);
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    parent?.setAttribute("inert", ""); parent?.setAttribute("aria-hidden", "true");
    const controls = () => [...(dialog.current?.querySelectorAll<HTMLElement>('button:not(:disabled),input:not(:disabled),select:not(:disabled),[tabindex="0"]') ?? [])].filter(element => element.getClientRects().length > 0);
    controls()[0]?.focus({ preventScroll: true });
    const keydown = (event: KeyboardEvent) => {
      if (dialog.current?.closest("[inert]")) return;
      if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); close.current(); }
      if (event.key === "Tab") {
        const items = controls(), first = items[0], last = items.at(-1);
        if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); }
        else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); }
      }
    };
    document.addEventListener("keydown", keydown, true);
    return () => { document.removeEventListener("keydown", keydown, true); parent?.removeAttribute("inert"); parent?.removeAttribute("aria-hidden"); if (previous?.isConnected) previous.focus({ preventScroll: true }); };
  }, [dialog, host, parentSelector]);
}
