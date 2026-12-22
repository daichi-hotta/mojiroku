import type { TranslationTarget } from "./liveTranslation";
import type { ModelDownload } from "./modelDownloads";
import { TRANSLATE_JOB_KIND, type Job, type JobUpdate, type StartJobResult } from "./types";

export interface SavedSegmentTranslations { translations: { source_text: string; translation: string }[]; untranslated: number; job: Job | null }
export interface TranscriptTranslationTransport {
  translate(recordingId: string, target: TranslationTarget): Promise<StartJobResult>;
  read(recordingId: string, target: TranslationTarget): Promise<SavedSegmentTranslations>;
  cancel(jobId: string): Promise<unknown>;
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
  private failures = new Map<string, string>();
  /** `translate` has not answered yet, so there is no job to stop. */
  private starting = false;
  private stopAfterStart = false;
  private error: string | null = null;
  private model?: ModelDownload;
  private downloadError: string | null = null;
  private startAfterDownload = false;
  private pollTimer?: ReturnType<typeof setTimeout>;
  constructor(private transport: TranscriptTranslationTransport, private changed: (state: TranscriptTranslationState) => void) {}

  view(): TranscriptTranslationView {
    const { job, model } = this;
    if (!this.target) return { kind: "off" };
    if (!this.loaded) return { kind: "loading" };
    if (job?.status === "running" && job.stage === "translate") return { kind: "running", done: job.done, total: job.total };
    if (job || this.starting) return { kind: "waiting" };
    const error = this.error ?? this.failures.get(this.lastJobId ?? "");
    if (error) return { kind: "failed", error };
    if (this.untranslated === 0) return { kind: "complete" };
    if (model?.status === "downloading") return { kind: "downloading", done: model.downloaded_bytes, total: model.size_bytes };
    if (model && model.status !== "ready") return { kind: "modelMissing", sizeBytes: model.size_bytes, error: model.error ?? this.downloadError };
    return { kind: "incomplete", missing: this.untranslated };
  }

  private publish(): void { this.changed({ target: this.target, view: this.view(), translations: this.translations }); }
  private fail(generation: number, error: unknown): void { if (generation === this.generation) { this.error = String(error); this.publish(); } }

  /** Leaving a recording forgets the choice; choosing again reads the running job back. */
  open(recordingId: string | null): void {
    if (recordingId !== this.recordingId) { this.recordingId = recordingId; this.choose(null); }
  }

  choose(target: TranslationTarget | null): void {
    this.dispose();
    Object.assign(this, { target, loaded: false, translations: new Map(), untranslated: 0, job: null, lastJobId: null, failures: new Map() });
    Object.assign(this, { starting: false, stopAfterStart: false, error: null, downloadError: null, startAfterDownload: false });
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
      if (seq === this.readSeq) { this.loaded = true; this.fail(generation, error); }
      return;
    }
    if (generation !== this.generation || seq !== this.readSeq) return;
    const previous = this.job?.id === saved.job?.id ? this.job : null;
    this.loaded = true;
    this.translations = new Map(saved.translations.map((row) => [row.source_text, row.translation]));
    this.untranslated = saved.untranslated;
    if (saved.job) this.lastJobId = saved.job.id;
    this.job = saved.job && { id: saved.job.id, status: saved.job.status, stage: saved.job.stage, done: previous?.done ?? 0, total: previous?.total ?? null };
    this.publish();
    if (auto && !saved.translations.length && !saved.job && saved.untranslated > 0 && this.model?.status === "ready") void this.start();
  }

  async start(): Promise<void> {
    const { recordingId, target, generation } = this;
    if (!recordingId || !target || this.job || this.starting) return;
    // Without the model the view offers the download, also when the user tries a failed job again.
    const starting = !this.model || this.model.status === "ready";
    Object.assign(this, { error: null, lastJobId: null, starting, stopAfterStart: false });
    this.publish();
    if (!starting) return;
    let started: StartJobResult | null = null;
    let error: string | null = null;
    try { started = await this.transport.translate(recordingId, target); } catch (reason) { error = String(reason); }
    if (generation !== this.generation) return;
    Object.assign(this, { starting: false, error });
    if (started?.job_id) {
      this.lastJobId = started.job_id;
      this.job = { id: started.job_id, status: "pending", stage: null, done: 0, total: null };
      if (this.stopAfterStart) this.stop();
    }
    this.publish();
    // Replaces a read sent before the job existed, and catches a job that ended before this answer.
    if (started) this.refresh();
  }

  stop(): void {
    const generation = this.generation;
    if (this.starting) this.stopAfterStart = true;
    if (this.job) this.transport.cancel(this.job.id).catch((error: unknown) => this.fail(generation, error));
  }

  download(): void {
    const generation = this.generation;
    Object.assign(this, { startAfterDownload: true, error: null, downloadError: null });
    this.publish();
    this.transport.download().catch((error: unknown) => {
      if (generation !== this.generation) return;
      Object.assign(this, { startAfterDownload: false, downloadError: String(error) });
      this.publish();
    });
  }

  setModel(model: ModelDownload | undefined): void {
    this.model = model;
    const start = model?.status === "ready" && this.startAfterDownload;
    if (model?.status === "ready" || model?.status === "error") this.startAfterDownload = false;
    if (start) void this.start();
    this.publish();
  }

  /** Only updates of the job of the current choice count; an update does not name the language. */
  update(u: JobUpdate): void {
    const { job } = this;
    if (u.kind !== TRANSLATE_JOB_KIND || u.recording_id !== this.recordingId) return;
    // Kept for every job, because a job can fail before `translate` has told its id.
    if (u.status === "failed") this.failures.set(u.job_id, u.error ?? "error.job.failed");
    if (u.job_id !== this.lastJobId) return;
    if (u.status === "pending" || u.status === "running") {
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

/** The translation of a line, or null when there is none or when it repeats the line. */
export function translationOf(translations: ReadonlyMap<string, string>, text: string): string | null {
  const translation = translations.get(text);
  return translation && translation.trim() !== text.trim() ? translation : null;
}
