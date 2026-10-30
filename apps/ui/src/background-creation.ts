import { isAndroidRuntime, nativeInvoke } from "./native";
import { createRequestId } from "./request-id";

const CREATION_COMMANDS = new Set([
  "start_pipeline", "start_rewrite_stage", "retry_failed", "regenerate_rewrite",
  "regenerate_summary", "skip_summary_failures", "export_manual_project",
  "export_illustrated_project", "export_chapter_summary",
]);

/** Hold one lease for the whole workflow, including gaps between native requests. */
export async function beginCreationWorkflow(command: string): Promise<() => Promise<void>> {
  if (!isAndroidRuntime() || !CREATION_COMMANDS.has(command)) return async () => {};
  const id = createRequestId();
  await nativeInvoke("native_creation_begin", { id });
  return async () => {
    await nativeInvoke("native_creation_end", { id });
  };
}
