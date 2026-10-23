import { createSkinRuntime } from "@renovel/skin";
import { isAndroidRuntime, nativeInvoke } from "./native";
import { pickAuthorizedSkinImage } from "./skin-image-picker";

declare global {
  interface Window {
    __RENOVEL_SKIN_PICKER__?: () => Promise<File | null>;
  }
}

/** Each document owns its image URL while sharing the same persistence. */
export function initializeSkinRuntime(): () => void {
  if (isAndroidRuntime()) window.__RENOVEL_SKIN_PICKER__ = () => pickAuthorizedSkinImage(nativeInvoke);
  const updateSystemBars = () => {
    if (!isAndroidRuntime()) return;
    const root = document.documentElement;
    void nativeInvoke<void>("mobile_set_appearance", {
      tone: root.dataset.renovelSkinTone === "light" ? "light" : "dark",
      background: root.style.getPropertyValue("--color-background").trim(),
    }).catch(error => window.dispatchEvent(new CustomEvent("renovel-skin-error", { detail: error })));
  };
  window.addEventListener("renovel-skin-applied", updateSystemBars);
  const runtime = createSkinRuntime();
  void runtime.initialize(document).catch(error => {
    window.dispatchEvent(new CustomEvent("renovel-skin-error", { detail: error }));
  });
  return () => {
    runtime.dispose();
    window.removeEventListener("renovel-skin-applied", updateSystemBars);
    delete window.__RENOVEL_SKIN_PICKER__;
  };
}
