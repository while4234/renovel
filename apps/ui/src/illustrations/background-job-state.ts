import type { IllustrationBatchOverviewEntry, ImageJobOverviewEntry } from "@renovel/contracts/illustration";
import { RUNNING_STATUSES } from "./state";
import { canDismissJob, dismissedJobIds, isDismissedJob, jobEventSignature } from "./background-job-dismissals";

export const IMAGE_JOBS_CHANGED_EVENT = "renovel:illustration-jobs:changed";
export const ACTIVE_JOB_POLL_MS = 2_500;
export const IDLE_JOB_POLL_MS = 15_000;

export type BackgroundJobEvent =
  | { kind: "job"; value: ImageJobOverviewEntry }
  | { kind: "batch"; value: IllustrationBatchOverviewEntry };

/** One timeline and pagination boundary for all image-task types. */
export function orderBackgroundEvents(jobs: ImageJobOverviewEntry[], batches: IllustrationBatchOverviewEntry[]): BackgroundJobEvent[] {
  const events: BackgroundJobEvent[] = [
    ...jobs.map(value => ({ kind: "job" as const, value })),
    ...batches.map(value => ({ kind: "batch" as const, value })),
  ];
  return events.sort((left, right) => right.value.createdAt - left.value.createdAt
    || right.value.updatedAt - left.value.updatedAt || left.value.id.localeCompare(right.value.id));
}

export interface BackgroundJobSnapshot {
  jobs: ImageJobOverviewEntry[];
  unreadIds: string[];
  initialized: boolean;
}

export function initialBackgroundJobs(): BackgroundJobSnapshot {
  return { jobs: [], unreadIds: [], initialized: false };
}

export function updateBackgroundJobs(previous: BackgroundJobSnapshot, jobs: ImageJobOverviewEntry[], dismissed: ReadonlySet<string> = new Set()): BackgroundJobSnapshot {
  const previousEvents = new Map(previous.jobs.map(job => [job.id, jobEventSignature(job)]));
  const visibleIds = new Set(jobs.filter(job => !isDismissedJob(job, dismissed)).map(job => job.id));
  const unread = new Set(previous.unreadIds.filter(id => visibleIds.has(id)));
  const previouslyDismissedIds = dismissedJobIds(dismissed);
  // Ordinary saved history is quiet on startup. A newer event for a cleared job
  // is still new, including one that finished while this app was closed.
  for (const job of jobs) {
    if (canDismissJob(job) && !isDismissedJob(job, dismissed)
      && (previous.initialized ? previousEvents.get(job.id) !== jobEventSignature(job) : previouslyDismissedIds.has(job.id))) unread.add(job.id);
  }
  // Keep the notification stream chronological. Running state controls the
  // polling cadence, not the position of an event in the user's history.
  const ordered = [...jobs].sort((left, right) => right.createdAt - left.createdAt || right.updatedAt - left.updatedAt || left.id.localeCompare(right.id));
  return { jobs: ordered, unreadIds: [...unread], initialized: true };
}

export function backgroundJobPollDelay(jobs: ImageJobOverviewEntry[]): number {
  return jobs.some(job => RUNNING_STATUSES.has(job.status)) ? ACTIVE_JOB_POLL_MS : IDLE_JOB_POLL_MS;
}

interface PollTimer {
  schedule: (callback: () => void, delay: number) => ReturnType<typeof setTimeout>;
  clear: (timer: ReturnType<typeof setTimeout>) => void;
}
const defaultTimer: PollTimer = { schedule: (callback, delay) => setTimeout(callback, delay), clear: timer => clearTimeout(timer) };

/** One document-level reader: leaving an illustration view never stops upstream jobs. */
export class BackgroundJobPoller {
  private active = false;
  private inFlight = false;
  private refreshQueued = false;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private revision = 0;

  constructor(
    private readonly fetchJobs: () => Promise<ImageJobOverviewEntry[]>,
    private readonly receive: (jobs: ImageJobOverviewEntry[]) => void,
    private readonly fail: (error: unknown) => void,
    private readonly clock: PollTimer = defaultTimer,
  ) {}

  start(): void { if (!this.active) { this.active = true; void this.refresh(); } }
  stop(): void { this.active = false; this.refreshQueued = false; this.clearTimer(); }
  /** A mutation invalidates any read that started before it was acknowledged. */
  invalidate(): void { this.revision += 1; void this.refresh(); }
  private clearTimer(): void {
    if (this.timer !== null) this.clock.clear(this.timer);
    this.timer = null;
  }
  async refresh(): Promise<void> {
    if (!this.active) return;
    this.clearTimer();
    if (this.inFlight) { this.refreshQueued = true; return; }
    this.inFlight = true;
    const revision = this.revision;
    let delay = IDLE_JOB_POLL_MS;
    try {
      const jobs = await this.fetchJobs();
      if (this.active && revision === this.revision) { this.receive(jobs); delay = backgroundJobPollDelay(jobs); }
    } catch (error) { if (this.active && revision === this.revision) this.fail(error); }
    finally {
      this.inFlight = false;
      if (this.active) {
        if (this.refreshQueued) { this.refreshQueued = false; void this.refresh(); }
        else this.timer = this.clock.schedule(() => { this.timer = null; void this.refresh(); }, delay);
      }
    }
  }
}
