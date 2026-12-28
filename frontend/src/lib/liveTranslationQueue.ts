import type { CaptionTrack } from "./types";

export interface TranslationSource {
  id: number;
  text: string;
  committed: boolean;
  track?: CaptionTrack;
  start_ms?: number;
  /** The language the line was decoded in. */
  language?: "ja" | "en" | null;
}

export type TranslationRowStatus = "waiting" | "ready" | "error";

export interface TranslationRow {
  sourceId: number;
  target?: "ja" | "en";
  sourceText: string;
  committed: boolean;
  track?: CaptionTrack;
  status: TranslationRowStatus;
  translation: string | null;
  error: string | null;
}

export interface WaitingCaption {
  id: number;
  text: string;
}

export const MAX_TRANSLATION_INPUT_BYTES = 1024;
const MAX_ROWS = 80;

/** The captions on the screen, each with its translation as soon as there is one. */
export class LiveTranslationQueue {
  private rows: TranslationRow[] = [];

  update(source: readonly TranslationSource[]): void {
    const previous = new Map(this.rows.map((row) => [row.sourceId, row]));
    this.rows = source.slice(-MAX_ROWS).filter((line) => line.text.trim()).map((line) => {
      const old = previous.get(line.id);
      if (old && old.sourceText === line.text) return { ...old, committed: line.committed };
      const tooLong = new TextEncoder().encode(line.text).byteLength > MAX_TRANSLATION_INPUT_BYTES;
      return {
        sourceId: line.id, sourceText: line.text, committed: line.committed, track: line.track,
        status: tooLong ? "error" : "waiting", translation: null,
        error: tooLong ? "input_too_long" : null,
      };
    });
  }

  restore(completed: readonly { source_id: number; source_text: string; translation: string }[]): void {
    for (const row of completed) this.finish(row.source_id, row.source_text, row.translation);
  }

  /**
   * The captions without a translation, the most urgent first: new ones before old ones, and those
   * that can still change last. When translation falls behind, the old ones follow in the next pause.
   */
  waiting(): WaitingCaption[] {
    const rows = this.rows.filter((row) => row.status === "waiting").reverse();
    return [...rows.filter((row) => row.committed), ...rows.filter((row) => !row.committed)]
      .map((row) => ({ id: row.sourceId, text: row.sourceText }));
  }

  /** Whether the caption still has this text. */
  finish(sourceId: number, text: string, translation: string | null): boolean {
    const row = this.rows.find((candidate) => candidate.sourceId === sourceId && candidate.sourceText === text);
    if (!row) return false;
    row.translation = translation;
    row.status = translation === null ? "error" : "ready";
    row.error = translation === null ? "translation_failed" : null;
    return true;
  }

  retryErrors(): void {
    for (const row of this.rows) {
      if (row.error !== "translation_failed") continue;
      row.status = "waiting";
      row.error = null;
    }
  }

  snapshot(): TranslationRow[] { return this.rows.map((row) => ({ ...row })); }
}
