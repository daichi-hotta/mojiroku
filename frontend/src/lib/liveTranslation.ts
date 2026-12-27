import type { CaptionTrack } from "./types";
import { LiveTranslationQueue, type TranslationRow, type TranslationSource, type WaitingCaption } from "./liveTranslationQueue";

export type TranslationTarget = "ja" | "en";
export interface SavedLiveTranslation {
  source_id: number;
  source_text: string;
  target: TranslationTarget;
  translation: string;
}
export interface TranslationSession { epoch: number; session_id: string; model_bytes: number }
export interface TranslationProgress { stage: string; done: number; total: number | null }
/** `text` is null when this caption failed. */
export interface TranslatedCaption { id: number; source_text: string; text: string | null }
export interface TranslationTransport {
  begin(target: TranslationTarget): Promise<TranslationSession>;
  end(epoch: number): Promise<unknown>;
  listen<T>(event: string, handler: (payload: T) => void): Promise<() => void>;
  /**
   * Waits for a turn and translates the first of the captions that wait then. An event brings each
   * translation as soon as it is done; the result has them all again, because it can overtake the events.
   */
  translate(epoch: number, captions: WaitingCaption[]): Promise<TranslatedCaption[]>;
  /** Replaces the captions of a `translate` that still waits for its turn. */
  setWaiting(epoch: number, captions: WaitingCaption[]): Promise<unknown>;
}
export interface TranslationView {
  enabled: boolean;
  starting: boolean;
  rows: TranslationRow[];
  progress: TranslationProgress | null;
  failed: boolean;
  unavailable: boolean;
  historyFull: boolean;
}
interface Activity { target: TranslationTarget; session: TranslationSession; queue: LiveTranslationQueue; pumping: boolean; answered: Set<string>; unlisten: () => void }
const bytes = (text: string) => new TextEncoder().encode(text).length;
const answerKey = (caption: TranslatedCaption) => `${caption.id}:${caption.source_text}`;
const emptyView = (): TranslationView => ({ enabled: false, starting: false, rows: [], progress: null, failed: false, unavailable: false, historyFull: false });

/** Owned by the app for the whole meeting; callbacks remain activity-scoped. */
export class LiveTranslationController {
  private generation = 0;
  private archiveBytes = 0;
  private historyFull = false;
  private archive = new Map<string, SavedLiveTranslation>();
  /** Who said each line and when. Its ID does not tell: two people talk at the same time (#472). */
  private places = new Map<number, { track?: CaptionTrack; startMs?: number }>();
  private activity: Activity | null = null;
  private source: { sessionId: string; lines: readonly TranslationSource[] } | null = null;
  /** The language since the last switch of the meeting language; null before the first one (#357). */
  private language: TranslationTarget | null = null;
  private view = emptyView();
  constructor(private transport: TranslationTransport, private changed: (view: TranslationView) => void,
    private limits = { maxRows: 20_000, maxBytes: 32 * 1024 * 1024 }) {}

  private publish(): void {
    const activeRows = this.activity?.queue.snapshot() ?? [];
    const target = this.activity?.target;
    const visibleKeys = new Set(activeRows.map((row) => `${row.sourceId}:${target}`));
    const retained = [...this.archive.values()].filter((row) => !visibleKeys.has(`${row.source_id}:${row.target}`));
    this.view.rows = [
      ...retained.map((row) => ({ sourceId: row.source_id, sourceText: row.source_text, target: row.target,
        track: this.places.get(row.source_id)?.track, translation: row.translation, status: "ready" as const,
        committed: true, error: null })),
      ...activeRows.map((row) => ({ ...row, target })),
    ].sort((a, b) => this.inOrder(a.sourceId, b.sourceId));
    this.view.historyFull = this.historyFull;
    this.changed({ ...this.view });
  }

  /** The order in which the lines were said. */
  private inOrder(a: number, b: number): number {
    return (this.places.get(a)?.startMs ?? 0) - (this.places.get(b)?.startMs ?? 0) || a - b;
  }

  /**
   * Lines in the language from before a switch are never translated into that language. A target
   * that is also the current language is the user's own choice, so then all lines are translated.
   */
  private linesFor(target: TranslationTarget): readonly TranslationSource[] {
    const lines = this.source?.lines ?? [];
    if (!this.language || this.language === target) return lines;
    return lines.filter((line) => line.language !== target);
  }

  /** The meeting goes on in `language`. Lines decoded in the old one can still arrive after this. */
  switchLanguage(language: TranslationTarget): void {
    this.language = language;
    if (this.source) this.update(this.source.sessionId, this.source.lines);
  }

  async start(target: TranslationTarget): Promise<void> {
    if (this.historyFull) return;
    this.stop();
    const generation = this.generation;
    this.view = { ...emptyView(), enabled: true, starting: true };
    this.publish();
    try {
      const session = await this.transport.begin(target);
      const listeners = generation !== this.generation ? [] : await Promise.all([
        this.transport.listen<TranslationProgress>(`translation://progress/${session.epoch}`, (progress) => {
          if (generation !== this.generation) return;
          this.view.progress = progress;
          this.publish();
        }),
        this.transport.listen<TranslatedCaption>(`translation://caption/${session.epoch}`, (caption) => {
          if (generation !== this.generation || !this.activity) return;
          this.activity.answered.add(answerKey(caption));
          this.take(this.activity, [caption]);
        }),
      ]);
      const unlisten = () => listeners.forEach((stop) => stop());
      if (generation !== this.generation) {
        unlisten();
        void this.transport.end(session.epoch).catch(() => {});
        return;
      }
      this.activity = { target, session, queue: new LiveTranslationQueue(), pumping: false, answered: new Set(), unlisten };
      this.view.starting = false;
      if (this.source?.sessionId === session.session_id) this.activity.queue.update(this.linesFor(target));
      this.activity.queue.restore(this.completed().filter((row) => row.target === target));
      this.publish();
      void this.pump(this.activity);
    } catch (error) {
      if (generation !== this.generation) return;
      this.view.starting = false;
      this.view.failed = true;
      this.view.unavailable = String(error) === "translation.requires_16gb";
      this.publish();
    }
  }

  update(sessionId: string, lines: readonly TranslationSource[]): void {
    // A line that was not final can be taken back, for example as a leak of the other side. The next
    // line of that side then gets its ID.
    const texts = new Map(lines.map((line) => [line.id, line.text]));
    for (const line of this.source?.sessionId === sessionId ? this.source.lines : [])
      if (!line.committed && texts.get(line.id) !== line.text) this.forget(line.id);
    this.source = { sessionId, lines };
    for (const line of lines) this.places.set(line.id, { track: line.track, startMs: line.start_ms });
    const active = this.activity;
    if (!active || active.session.session_id !== sessionId) return;
    active.queue.update(this.linesFor(active.target));
    this.publish();
    if (active.pumping) void this.transport.setWaiting(active.session.epoch, active.queue.waiting()).catch(() => {});
    else void this.pump(active);
  }

  private forget(sourceId: number): void {
    for (const target of ["ja", "en"]) {
      const row = this.archive.get(`${sourceId}:${target}`);
      if (!row) continue;
      this.archiveBytes -= bytes(row.source_text) + bytes(row.translation);
      this.archive.delete(`${sourceId}:${target}`);
    }
  }

  stop(): void {
    ++this.generation;
    const active = this.activity;
    this.activity = null;
    if (active) {
      active.unlisten();
      void this.transport.end(active.session.epoch).catch(() => {});
    }
    this.view = emptyView();
    this.publish();
  }

  completed(): SavedLiveTranslation[] {
    return [...this.archive.values()].map((row) => ({ ...row })).sort((a, b) => this.inOrder(a.source_id, b.source_id));
  }

  reset(): void {
    this.stop();
    this.archive.clear();
    this.places.clear();
    this.archiveBytes = 0;
    this.historyFull = false;
    this.source = null;
    this.language = null;
    this.publish();
  }

  retry(target: TranslationTarget): void {
    if (this.view.unavailable) return;
    if (!this.activity) { void this.start(target); return; }
    this.view.failed = false;
    this.activity.queue.retryErrors();
    this.publish();
    void this.pump(this.activity);
  }

  private async pump(active: Activity): Promise<void> {
    if (active !== this.activity || active.pumping || this.view.failed) return;
    active.pumping = true;
    try {
      for (let waiting = active.queue.waiting(); waiting.length > 0; waiting = active.queue.waiting()) {
        active.answered.clear();
        const translated = await this.transport.translate(active.session.epoch, waiting);
        if (active !== this.activity) return;
        this.view.progress = null;
        // An answer that an event brought does not count again: the user can have asked for a retry since.
        this.take(active, translated.filter((caption) => !active.answered.has(answerKey(caption))));
        if (active !== this.activity) return;
      }
    } catch (error) {
      if (active !== this.activity) return;
      this.view.progress = null;
      // The recording ended a moment before the screen was told.
      this.view.failed = String(error) !== "translation.cancelled";
      this.publish();
    } finally {
      active.pumping = false;
    }
  }

  /** Shows the translations and keeps them for the recording. */
  private take(active: Activity, translated: TranslatedCaption[]): void {
    if (translated.every((caption) => this.keep(active, caption))) {
      this.publish();
      return;
    }
    this.historyFull = true;
    this.stop();
  }

  /** Whether the history had room for the translation. */
  private keep(active: Activity, { id, source_text, text }: TranslatedCaption): boolean {
    // A longer text could not be saved with the recording.
    const translation = text !== null && text.trim() && bytes(text) <= 16_384 ? text : null;
    // The caption can have another text by now.
    if (!active.queue.finish(id, source_text, translation) || translation === null) return true;
    const key = `${id}:${active.target}`;
    const previous = this.archive.get(key);
    const total = this.archiveBytes + bytes(source_text) + bytes(translation)
      - (previous ? bytes(previous.source_text) + bytes(previous.translation) : 0);
    if ((!previous && this.archive.size >= this.limits.maxRows) || total > this.limits.maxBytes) return false;
    this.archive.set(key, { source_id: id, source_text, target: active.target, translation });
    this.archiveBytes = total;
    return true;
  }
}
