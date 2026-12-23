// Track the job visible in details (#107).
let shown: string | null = null;

export const setShownJob = (jobId: string | null) => {
  shown = jobId;
};
export const isJobShown = (jobId: string) => shown === jobId;
