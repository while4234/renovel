import { isNativeRuntime, nativeInvoke } from "./native";
import { downloadWebExport } from "./web-download";

type RequestJson = <T>(url: string, init?: RequestInit) => Promise<T>;
type ReaderProgress = { chapterId: string; index: number | null };
type ImportedProject = {
  projectId: string;
  name: string;
  alreadyImported: boolean;
  readerProgress: ReaderProgress | null;
  modelsNeedSetup: boolean;
};
type ExportReceipt = { id: string; filename: string; downloadPath: string };

const readerKey = (projectId: string) => "renovel.merge-reader.last-chapter.v1." + projectId;
const maxArchiveBytes = 2 * 1024 * 1024 * 1024;

function readProgress(projectId: string): ReaderProgress | null {
  try {
    const progress = JSON.parse(window.localStorage.getItem(readerKey(projectId)) ?? "null") as Partial<ReaderProgress> | null;
    if (!progress || typeof progress.chapterId !== "string" || !progress.chapterId.trim()) return null;
    const index = progress.index;
    return { chapterId: progress.chapterId, index: typeof index === "number" && Number.isInteger(index) && index >= 0 && index <= 0xffffffff ? index : null };
  } catch { return null; }
}

function seedProgress(project: ImportedProject) {
  if (!project.readerProgress) return;
  try {
    const key = readerKey(project.projectId);
    if (!window.localStorage.getItem(key)) {
      window.localStorage.setItem(key, JSON.stringify({ ...project.readerProgress, updatedAt: Date.now() }));
    }
  } catch { /* Reading remains available when WebView storage is disabled. */ }
}

export function createProjectArchives(request: RequestJson, onImport: (projects: ImportedProject[]) => void) {
  return {
    async export(projectIds: string[]): Promise<"saved" | "cancelled" | "download"> {
      const readerProgress = Object.fromEntries(projectIds.flatMap(projectId => {
        const position = readProgress(projectId);
        return position ? [[projectId, position]] : [];
      }));
      const receipt = await request<ExportReceipt>("/api/project-archives/export", {
        method: "POST", body: JSON.stringify({ projectIds, readerProgress }),
      });
      if (isNativeRuntime()) {
        const saved = await nativeInvoke<boolean>("native_save_project_archive", { archiveId: receipt.id, filename: receipt.filename });
        return saved ? "saved" : "cancelled";
      }
      downloadWebExport(receipt.downloadPath, receipt.filename);
      return "download";
    },
    async import(file: File): Promise<ImportedProject[]> {
      if (!file.size) throw new Error("所选文件为空，请选择有效的 ZIP 项目包。");
      if (file.size > maxArchiveBytes) throw new Error("项目包超过 2 GiB，请分批导出后再导入。");
      const { projects } = await request<{ projects: ImportedProject[] }>("/api/project-archives/import", {
        method: "POST", headers: { "Content-Type": "application/zip" }, body: file,
      });
      projects.forEach(seedProgress);
      onImport(projects);
      return projects;
    },
  };
}
