import type { TranslationTarget } from "./liveTranslation";
import type { ModelDownload } from "./modelDownloads";
import { TRANSLATE_JOB_KIND, type Job, type JobUpdate, type StartJobResult } from "./types";

export interface SavedSegmentTranslations { translations: { source_text: string; translation: string }[]; untranslated: number; job: Job | null }
export interface TranscriptTranslationTransport {
  translate(recordingId: string, target: TranslationTarget): Promise<StartJobResult>;
  read(recordingId: string, target: TranslationTarget): Promise<SavedSegmentTranslations>;
  cancel(jobId: string): Promise<boolean>;
  download(): Promise<unknown>;
}
export type TranscriptTranslationView =
  | { kind: "off" } | { kind: "loading" } | { kind: "running"; done: number; total: number | null }
  | { kind: "waiting" } | { kind: "failed"; error: string } | { kind: "complete" }
  | { kind: "downloading"; done: number; total: number } | { kind: "modelMissing"; sizeBytes: number; error: string | null }
  | { kind: "incomplete"; missing: number };
export interface TranscriptTranslationState { target: TranslationTarget | null; view: TranscriptTranslationView; translations: ReadonlyMap<string, string> }
interface RunningJob { id: string; status: string; stage: string | null; done: number; total: number | null }

/** Translation of a saved transcript (ADR-0062) for one detail view. Every answer is scoped to its choice. */
export class TranscriptTranslationController {
  private recordingId: string | null = null;
  private target: TranslationTarget | null = null;
  private generation = 0;
  private readSeq = 0;
  private loaded = false;
  private translations = new Map<string, string>();
  private untranslated = 0;
  private job: RunningJob | null = null;
  /** The last job of this choice, also after it ended. Reads and updates arrive in any order. */
  private lastJobId: string | null = null;
  /** Jobs that ended while this choice was open, with the error of a failed one. */
  private ended = new Map<string, string | null>();
  /** Set until `translate` answers. There is no job to stop yet, so Stop leaves its wish here. */
  private starting: { stop: boolean } | null = null;
  private error: string | null = null;
  private readError: string | null = null;
  private model?: ModelDownload;
  private downloadError: string | null = null;
  /** A start that waits for the model: its state is not known yet, or the download still runs. */
  private startWhenReady = false;
  private pollTimer?: ReturnType<typeof setTimeout>;
  constructor(private transport: TranscriptTranslationTransport, private changed: (state: TranscriptTranslationState) => void) {}

  view(): TranscriptTranslationView {
    const { job, model } = this;
    if (!this.target) return { kind: "off" };
    if (!this.loaded) return { kind: "loading" };
    if (job?.status === "running" && job.stage === "translate") return { kind: "running", done: job.done, total: job.total };
    if (job || this.starting) return { kind: "waiting" };
    const error = this.error ?? this.readError ?? this.ended.get(this.lastJobId ?? "");
    if (error) return { kind: "failed", error };
    if (this.untranslated === 0) return { kind: "complete" };
    if (model?.status === "downloading") return { kind: "downloading", done: model.downloaded_bytes, total: model.size_bytes };
    if (model && model.status !== "ready") return { kind: "modelMissing", sizeBytes: model.size_bytes, error: model.error ?? this.downloadError };
    return { kind: "incomplete", missing: this.untranslated };
  }

  private publish(): void { this.changed({ target: this.target, view: this.view(), translations: this.translations }); }

  /** Leaving a recording forgets the choice; choosing again reads the running job back. */
  open(recordingId: string | null): void {
    if (recordingId !== this.recordingId) { this.recordingId = recordingId; this.choose(null); }
  }

  choose(target: TranslationTarget | null): void {
    this.dispose();
    Object.assign(this, { target, loaded: false, translations: new Map(), untranslated: 0, job: null, lastJobId: null, ended: new Map() });
    Object.assign(this, { starting: null, error: null, readError: null, downloadError: null, startWhenReady: false });
    this.publish();
    void this.read();
  }

  /** Reads the saved translations again, e.g. after the texts of the segments changed. */
  refresh(): void { void this.read(); }

  private async read(): Promise<void> {
    const { recordingId, target, generation } = this;
    if (!recordingId || !target) return;
    const seq = ++this.readSeq;
    const auto = !this.loaded;
    let saved: SavedSegmentTranslations;
    try { saved = await this.transport.read(recordingId, target); } catch (error) {
      if (generation !== this.generation || seq !== this.readSeq) return;
      Object.assign(this, { loaded: true, readError: String(error) });
      this.publish();
      return;
    }
    if (generation !== this.generation || seq !== this.readSeq) return;
    const previous = this.job?.id === saved.job?.id ? this.job : null;
    Object.assign(this, { loaded: true, readError: null });
    this.translations = new Map(saved.translations.map((row) => [row.source_text, row.translation]));
    this.untranslated = saved.untranslated;
    // A job that ended before this answer arrived. If its update came before its id, read the result.
    const late = saved.job !== null && this.ended.has(saved.job.id);
    if (late && saved.job?.id !== this.lastJobId) this.refresh();
    if (saved.job) this.lastJobId = saved.job.id;
    this.job = late ? null : saved.job && { id: saved.job.id, status: saved.job.status, stage: saved.job.stage, done: previous?.done ?? 0, total: previous?.total ?? null };
    this.publish();
    if (!auto || saved.translations.length || saved.job || saved.untranslated === 0) return;
    if (this.model) void this.start();
    else this.startWhenReady = true;
  }

  async start(): Promise<void> {
    const { recordingId, target, generation } = this;
    if (!recordingId || !target || this.job || this.starting) return;
    // After a failed read nobody knows what is missing, so trying again reads first.
    if (this.readError) return this.choose(target);
    // Without the model the view shows or offers the download, and the start waits for its end.
    const starting = !this.model || this.model.status === "ready" ? { stop: false } : null;
    Object.assign(this, { error: null, lastJobId: null, starting, startWhenReady: !starting });
    this.publish();
    if (!starting) return;
    let started: StartJobResult | null = null;
    let error: string | null = null;
    try { started = await this.transport.translate(recordingId, target); } catch (reason) { error = String(reason); }
    // Stop counts also when the user has chosen another language or recording since.
    if (starting.stop && started?.job_id) this.cancel(started.job_id);
    if (generation !== this.generation) return;
    Object.assign(this, { starting: null, error });
    if (started?.job_id) {
      this.lastJobId = started.job_id;
      this.job = this.ended.has(started.job_id) ? null : { id: started.job_id, status: "pending", stage: null, done: 0, total: null };
    }
    this.publish();
    // Replaces a read sent before the job existed, and catches a job that ended before this answer.
    if (started) this.refresh();
  }

  stop(): void {
    if (this.starting) this.starting.stop = true;
    if (this.job) this.cancel(this.job.id);
  }

  /**
   * A waiting job ends without an update, so it is dropped here and the state is read again.
   * If it had just begun to run, the read brings it back. A failed Stop leaves the job shown.
   */
  private cancel(jobId: string): void {
    const generation = this.generation;
    this.transport.cancel(jobId).catch(() => false).then((stopped) => {
      if (generation !== this.generation) return;
      if (stopped && this.job?.id === jobId && this.job.status === "pending") this.job = null;
      this.refresh();
    });
  }

  download(): void {
    const generation = this.generation;
    Object.assign(this, { startWhenReady: true, error: null, downloadError: null });
    this.publish();
    this.transport.download().catch((error: unknown) => {
      if (generation !== this.generation) return;
      Object.assign(this, { startWhenReady: false, downloadError: String(error) });
      this.publish();
    });
  }

  setModel(model: ModelDownload | undefined): void {
    this.model = model;
    const start = model?.status === "ready" && this.startWhenReady;
    if (model?.status === "ready" || model?.status === "error") this.startWhenReady = false;
    if (start) void this.start();
    this.publish();
  }

  /** Only updates of the job of the current choice count; an update does not name the language. */
  update(u: JobUpdate): void {
    const { job } = this;
    if (u.kind !== TRANSLATE_JOB_KIND || u.recording_id !== this.recordingId) return;
    const active = u.status === "pending" || u.status === "running";
    // Kept for every job, because a job can end before `translate` or a read has told its id.
    if (!active) this.ended.set(u.job_id, u.status === "failed" ? u.error ?? "error.job.failed" : null);
    if (u.job_id !== this.lastJobId) return;
    if (active) {
      if (!job) return;
      this.job = { ...job, status: u.status, stage: u.stage, done: u.done, total: u.total };
      this.pollTimer ??= setTimeout(() => { this.pollTimer = undefined; this.refresh(); }, 1000);
    } else {
      this.clearPoll();
      this.job = null;
      this.refresh();
    }
    this.publish();
  }

  dispose(): void {
    this.generation++;
    this.clearPoll();
  }
  private clearPoll(): void { clearTimeout(this.pollTimer); this.pollTimer = undefined; }
}

const MAX_SOURCE_BYTES = 4096;

/**
 * How many lines on the screen have no translation. The store counts each text once, so a
 * repeated line is counted here for every time it appears. Like the store, empty lines and
 * lines over 4096 bytes are left out, because they are never translated (Issue #390).
 */
export function missingLines(translations: ReadonlyMap<string, string>, texts: readonly string[]): number {
  const encoder = new TextEncoder();
  return texts.filter((text) => text.trim() !== "" && encoder.encode(text).length <= MAX_SOURCE_BYTES && !translations.has(text)).length;
}

/** The answer of the memory check. A failed check counts as yes, because translate_recording checks the memory itself. */
export function memoryAnswer(check: Promise<boolean>): Promise<boolean> {
  return check.catch(() => true);
}

/** Percent of a running job, or null before it knows its total. */
export function runningPercent(done: number, total: number | null): number | null {
  return total ? Math.min(100, Math.floor((done * 100) / total)) : null;
}

/** The translation of a line, or null when there is none or when it repeats the line. */
export function translationOf(translations: ReadonlyMap<string, string>, text: string): string | null {
  const translation = translations.get(text);
  return translation && translation.trim() !== text.trim() ? translation : null;
}
