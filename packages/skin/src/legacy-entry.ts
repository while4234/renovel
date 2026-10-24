import { createSkinRuntime, applyCachedSelection, installSkinStyles } from "./runtime.ts";
import { createSkinRepository } from "./store.ts";
import { previewSkin } from "./image-processor.ts";
import READING_CSS from "./reading.css";
import PROJECT_OVERLAYS_CSS from "./project-overlays.css";

const repository = createSkinRepository();
const runtime = createSkinRuntime(repository);
applyCachedSelection(document);
installSkinStyles(document, true);
const readingStyle = document.createElement("style");
readingStyle.id = "renovel-shared-reading-styles";
readingStyle.textContent = READING_CSS;
document.head.appendChild(readingStyle);
const projectOverlayStyle = document.createElement("style");
projectOverlayStyle.id = "renovel-project-overlay-styles";
projectOverlayStyle.textContent = PROJECT_OVERLAYS_CSS;
document.head.appendChild(projectOverlayStyle);
// This adapter owns no palette, persistence, or rendering logic.
const api = {
  ...runtime,
  preview: previewSkin,
  getSelection: repository.getSelection.bind(repository),
  setSelection: async (...args: Parameters<typeof repository.setSelection>) => { await repository.setSelection(...args); return runtime.apply(); },
  listSkins: repository.listSkins.bind(repository),
  getSkin: repository.getSkin.bind(repository),
  createSkin: repository.createSkin.bind(repository),
  updateSkin: repository.updateSkin.bind(repository),
  deleteSkin: repository.deleteSkin.bind(repository),
  readAsset: repository.readAsset.bind(repository),
  subscribe(listener: (event: Event) => void) {
    const events = ["renovel-skin-change", "renovel-skin-applied", "renovel-skin-library-change"];
    events.forEach(event => window.addEventListener(event, listener));
    return () => events.forEach(event => window.removeEventListener(event, listener));
  },
};
Object.assign(window, { __RENOVEL_SKIN__: api });
const start = () => { void runtime.initialize().catch(error => window.dispatchEvent(new CustomEvent("renovel-skin-error", { detail: error }))); };
if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, { once: true });
else start();
