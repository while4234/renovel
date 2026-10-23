import { inspectImageBytes, MAX_INPUT_BYTES, sniffImageMime } from "@renovel/skin";
import type { MobileDocument, MobileDocumentContent } from "./native";

type InvokeDocumentCommand = <T>(command: string, args: Record<string, unknown>) => Promise<T>;

/** Copy an authorized content URI into an owned File before processing it. */
export async function pickAuthorizedSkinImage(invoke: InvokeDocumentCommand): Promise<File | null> {
  let selected: MobileDocument;
  try {
    selected = await invoke<MobileDocument>("mobile_open_document", { mimeType: "image/*" });
  } catch (error) {
    if (/cancelled|canceled|取消/i.test(String(error))) return null;
    throw new Error("无法打开系统图片选择器，请重试", { cause: error });
  }
  if (selected.byteLen > MAX_INPUT_BYTES) throw new Error("图片大小不能超过 10 MiB");
  let content: MobileDocumentContent;
  try {
    content = await invoke<MobileDocumentContent>("mobile_read_document", { uri: selected.uri });
  } catch (error) {
    throw new Error("读取图片失败，请重新选择一张已下载到本机的图片", { cause: error });
  }
  if (content.byteLen > MAX_INPUT_BYTES || content.contentBase64.length > Math.ceil(MAX_INPUT_BYTES / 3) * 4) {
    throw new Error("图片大小不能超过 10 MiB");
  }
  const bytes = Uint8Array.from(atob(content.contentBase64), character => character.charCodeAt(0));
  const mime = sniffImageMime(bytes);
  if (!mime) throw new Error("仅支持 PNG、JPEG 或 WebP 图片");
  inspectImageBytes(bytes, mime);
  return new File([bytes], selected.displayName || content.displayName || "皮肤图片", { type: mime });
}
