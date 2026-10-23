import {
  processSkinImageOnCurrentThread,
  type SkinImageWorkerRequest,
  type SkinImageWorkerResponse,
} from "./image-processor.ts";

interface ImageWorkerScope {
  onmessage: ((event: MessageEvent<SkinImageWorkerRequest>) => void) | null;
  postMessage(message: SkinImageWorkerResponse): void;
}

const workerScope = globalThis as unknown as ImageWorkerScope;

workerScope.onmessage = (event) => {
  const { id, file, focus } = event.data;
  void processSkinImageOnCurrentThread(file, focus)
    .then((result) => workerScope.postMessage({ id, ok: true, result }))
    .catch((error: unknown) => workerScope.postMessage({
      id,
      ok: false,
      error: error instanceof Error ? error.message : "图片处理失败",
    }));
};
