import type { ListeningCommand, ListeningSnapshot, ListeningBookmark, TtsModelStatus } from "@renovel/contracts/listening";
export async function request<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  const result = await window.parent.__RENOVEL_WORKBENCH__?.invoke(command, args) as { success: boolean; data?: T; error?: { message?: string } | string } | undefined;
  if (!result?.success) throw new Error(typeof result?.error === "string" ? result.error : result?.error?.message || "离线听书暂不可用");
  return result.data as T;
}
export const listening = {
  snapshot: () => request<ListeningSnapshot>("listening_snapshot"),
  command: (command: ListeningCommand) => request<ListeningSnapshot>("listening_command", { command }),
  models: () => request<TtsModelStatus[]>("listening_models"),
  history: (projectId: string) => request<ListeningBookmark | null>("listening_history", { projectId }),
  model: (action: string, modelId: string) => request<void>("listening_model_action", { action, modelId }),
};
