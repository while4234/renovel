import type { IllustrationBatchHistoryDeleteSelection, IllustrationBatchOverviewEntry, ImageHistoryDeleteSelection, ImageJobOverviewEntry } from "@renovel/contracts/illustration";

export const JOB_DISMISSALS_STORAGE_KEY = "renovel.illustration-job-dismissals.v1";
const DISMISSIBLE_STATUSES = new Set<ImageJobOverviewEntry["status"]>(["succeeded", "failed", "cancelled", "unknown", "abandoned"]);
const UNSUCCESSFUL_STATUSES = new Set<ImageJobOverviewEntry["status"]>(["failed", "cancelled", "unknown", "abandoned"]);
const BATCH_DISMISSIBLE_STATUSES = new Set<IllustrationBatchOverviewEntry["status"]>(["completed", "completed_with_failures", "cancelled"]);
const UNSUCCESSFUL_BATCH_STATUSES = new Set<IllustrationBatchOverviewEntry["status"]>(["completed_with_failures", "cancelled"]);
export type NoticeStorage = Pick<Storage, "getItem" | "setItem">;

/** A comparison fingerprint, not a security hash. Error text is never persisted. */
function errorFingerprint(error: string | null): string | null {
  if (error === null) return null;
  let hash = 0xcbf29ce484222325n;
  for (let index = 0; index < error.length; index++) {
    hash ^= BigInt(error.charCodeAt(index));
    hash = BigInt.asUintN(64, hash * 0x100000001b3n);
  }
  return `${error.length}:${hash.toString(16).padStart(16, "0")}`;
}

export function canDismissJob(job: ImageJobOverviewEntry): boolean {
  return DISMISSIBLE_STATUSES.has(job.status);
}

export function isUnsuccessfulJob(job: ImageJobOverviewEntry): boolean {
  return UNSUCCESSFUL_STATUSES.has(job.status);
}

export function canDismissBatch(batch: IllustrationBatchOverviewEntry): boolean {
  return BATCH_DISMISSIBLE_STATUSES.has(batch.status);
}

export function isUnsuccessfulBatch(batch: IllustrationBatchOverviewEntry): boolean {
  return UNSUCCESSFUL_BATCH_STATUSES.has(batch.status);
}

/** Include the event revision so a later result for a cleared unknown job reappears. */
export function jobEventSignature(job: ImageJobOverviewEntry): string {
  return JSON.stringify([job.id, job.status, job.updatedAt, job.assetId, errorFingerprint(job.error)]);
}

export function isDismissedJob(job: ImageJobOverviewEntry, dismissed: ReadonlySet<string>): boolean {
  return canDismissJob(job) && dismissed.has(jobEventSignature(job));
}

export function dismissedJobIds(dismissed: ReadonlySet<string>): Set<string> {
  return new Set([...dismissed].map(signature => (JSON.parse(signature) as unknown[])[0] as string));
}

export function readJobDismissals(storage: NoticeStorage): Set<string> {
  const raw = storage.getItem(JOB_DISMISSALS_STORAGE_KEY);
  if (raw === null) return new Set();
  const document = JSON.parse(raw) as { version?: unknown; events?: unknown };
  if (document.version !== 1 || !Array.isArray(document.events)) throw Error("INVALID_JOB_DISMISSALS");
  for (const signature of document.events) {
    if (typeof signature !== "string") throw Error("INVALID_JOB_DISMISSALS");
    const fields: unknown = JSON.parse(signature);
    if (!Array.isArray(fields) || fields.length !== 5 || typeof fields[0] !== "string"
      || !DISMISSIBLE_STATUSES.has(fields[1] as ImageJobOverviewEntry["status"]) || typeof fields[2] !== "number" || !Number.isFinite(fields[2])
      || (fields[3] !== null && typeof fields[3] !== "string") || (fields[4] !== null && (typeof fields[4] !== "string" || !/^\d+:[a-f0-9]{16}$/.test(fields[4])))) {
      throw Error("INVALID_JOB_DISMISSALS");
    }
  }
  return new Set(document.events as string[]);
}

/** Only retire the legacy snapshot after the server has acknowledged migration.
 * A concurrent window's newly added legacy entries must remain available. */
export function retireLegacyDismissals(storage: NoticeStorage, acknowledged: ReadonlySet<string>): Set<string> {
  const remaining = new Set([...readJobDismissals(storage)].filter(signature => !acknowledged.has(signature)));
  storage.setItem(JOB_DISMISSALS_STORAGE_KEY, JSON.stringify({ version: 1, events: [...remaining] }));
  return remaining;
}

export function historyDeleteSelection(job: ImageJobOverviewEntry): ImageHistoryDeleteSelection {
  return { projectId: job.projectId, jobId: job.id, expectedStatus: job.status, expectedUpdatedAt: job.updatedAt };
}

export function batchEventSignature(batch: IllustrationBatchOverviewEntry): string {
  return `batch:${JSON.stringify([batch.id, batch.status, batch.updatedAt, batch.succeeded, batch.failed, batch.cancelled])}`;
}

export function batchHistoryDeleteSelection(batch: IllustrationBatchOverviewEntry): IllustrationBatchHistoryDeleteSelection {
  return { projectId: batch.projectId, batchId: batch.id, expectedStatus: batch.status, expectedUpdatedAt: batch.updatedAt };
}

/** Resolve only frozen events that are still dismissible; never consume a newer result. */
export function matchingDismissalEvents(jobs: ImageJobOverviewEntry[], frozen: ReadonlySet<string>, dismissed: ReadonlySet<string>): ImageJobOverviewEntry[] {
  return jobs.filter(job => canDismissJob(job) && !isDismissedJob(job, dismissed) && frozen.has(jobEventSignature(job)));
}
