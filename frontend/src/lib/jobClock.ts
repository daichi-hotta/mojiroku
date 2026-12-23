// Track elapsed time by job ID.
//
// Measure from first observation, which may follow actual job start.
const startedAt = new Map<string, number>();
// Anchor stage estimates to measured progress.
const stageStartedAt = new Map<string, number>();

const stageKey = (jobId: string, stage: string) => `${jobId}:${stage}`;

/** Set the start only once per job. */
export function markJobStart(jobId: string): number {
  let t = startedAt.get(jobId);
  if (t === undefined) {
    t = Date.now();
    startedAt.set(jobId, t);
  }
  return t;
}

/** Retrieve the start or undefined. */
export function getJobStart(jobId: string): number | undefined {
  return startedAt.get(jobId);
}

/** Record first progress by job and stage. */
export function markStageStart(jobId: string, stage: string): number {
  const key = stageKey(jobId, stage);
  let t = stageStartedAt.get(key);
  if (t === undefined) {
    t = Date.now();
    stageStartedAt.set(key, t);
  }
  return t;
}

/** Read the stage progress anchor. */
export function getStageStart(jobId: string, stage: string): number | undefined {
  return stageStartedAt.get(stageKey(jobId, stage));
}

/** Clear completed, failed or canceled jobs. */
export function clearJobStart(jobId: string): void {
  startedAt.delete(jobId);
  const prefix = `${jobId}:`;
  for (const key of stageStartedAt.keys()) {
    if (key.startsWith(prefix)) stageStartedAt.delete(key);
  }
}
