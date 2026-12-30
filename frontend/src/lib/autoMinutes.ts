// Makes the minutes of new transcripts by itself, one recording at a time (#603).
import type { InflightSummary } from "@/lib/inflightSummaries";
import type { SavedSummary } from "@/lib/tauri";
import type { RecordingDetail, Settings, Transcript } from "@/lib/types";

export interface AutoMinutesDeps {
  /** A recording runs, starts or stops. It needs the heavy work for its captions, so it goes first. */
  recordingNow: () => boolean;
  /** Something of this recording is being corrected by hand. Starting would close the field. */
  isEditing: (id: string) => boolean;
  inflight: (id: string) => InflightSummary | null;
  getSettings: () => Promise<Settings>;
  getRecording: (id: string) => Promise<RecordingDetail | null>;
  /** Whether the model that these settings choose is on the disk. */
  modelReady: (settings: Settings) => Promise<boolean>;
  /** Starts the minutes and shows them in every open view. */
  start: (id: string, transcript: Transcript) => Promise<SavedSummary>;
  /** `false` when nothing runs under this recording yet. */
  cancel: (id: string) => Promise<boolean>;
  isCancelled: (error: unknown) => boolean;
  /** Whether the run stopped for other work of the user, such as a dictation. */
  gaveWay: (error: unknown) => boolean;
  onDone: (id: string) => void;
  onFailed: (id: string) => void;
}

const RETRY_MS = 500;

export class AutoMinutes {
  private waiting: string[] = [];
  private running: { id: string; yielded: boolean } | null = null;
  private looking = false;
  /** Busy with other work when it was their turn. Looked at again after the next change. */
  private busy = new Set<string>();
  private changes = 0;

  constructor(private readonly deps: AutoMinutesDeps) {}

  /** The transcript of this recording is ready. */
  add(id: string): void {
    if (!this.waiting.includes(id)) this.waiting.push(id);
    this.update();
  }

  /** Call when a recording, a correction by hand, a job or a summary starts or ends. */
  update(): void {
    this.busy.clear();
    this.changes++;
    // The user makes them with the button, so they are not made again after a stop or a failure.
    this.waiting = this.waiting.filter((x) => this.deps.inflight(x)?.templateId !== "minutes");
    if (this.running) {
      if (this.deps.recordingNow()) void this.yield(this.running);
    } else if (!this.looking) {
      void this.next();
    }
  }

  private async next(): Promise<void> {
    this.looking = true;
    try {
      while (!this.deps.recordingNow()) {
        const free = (x: string) => !this.busy.has(x) && !this.deps.isEditing(x) && !this.deps.inflight(x);
        const id = this.waiting.find(free);
        if (id === undefined) return;
        const { changes } = this;
        const transcript = await this.transcriptFor(id).catch((e) => {
          console.error("automatic minutes: cannot read the recording", e);
          return null;
        });
        // All of this can have changed while the settings and the recording were read.
        if (this.deps.recordingNow()) return;
        if (transcript === "busy") {
          if (changes === this.changes) this.busy.add(id);
          continue;
        }
        if (!free(id)) continue;
        this.waiting = this.waiting.filter((x) => x !== id);
        if (transcript) await this.make(id, transcript);
      }
    } finally {
      this.looking = false;
    }
  }

  /** The transcript to make minutes from, or null when this recording gets none. */
  private async transcriptFor(id: string): Promise<Transcript | "busy" | null> {
    const settings = await this.deps.getSettings();
    if (!settings.auto_minutes || settings.engine !== "local") return null;
    if (!(await this.deps.modelReady(settings))) return null;
    const detail = await this.deps.getRecording(id);
    if (detail?.active_job) return "busy";
    if (!detail || detail.transcript.segments.length === 0) return null;
    return detail.summaries.some((s) => s.template_id === "minutes") ? null : detail.transcript;
  }

  private async make(id: string, transcript: Transcript): Promise<void> {
    const run = { id, yielded: false };
    this.running = run;
    try {
      await this.deps.start(id, transcript);
      this.deps.onDone(id);
    } catch (e) {
      // Stopped for a recording or other work: go on after it. Stopped by the user, or failed: the
      // button stays.
      if (!this.deps.isCancelled(e)) this.deps.onFailed(id);
      else if (run.yielded || this.deps.gaveWay(e)) this.waiting.unshift(id);
    } finally {
      this.running = null;
    }
  }

  private async yield(run: { id: string; yielded: boolean }): Promise<void> {
    if (run.yielded) return;
    run.yielded = true;
    while (this.running === run && this.deps.recordingNow()) {
      if (await this.deps.cancel(run.id).catch(() => false)) return;
      await new Promise((resolve) => setTimeout(resolve, RETRY_MS));
    }
    run.yielded = false;
  }
}
