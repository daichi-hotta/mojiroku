// Group models into rows for Settings › AI models › Storage (#225).
// Rust determines which models are in use (`mojiroku_core::models::storage`).
import { invoke } from "@tauri-apps/api/core";

export type StoredModelKind = "transcription" | "voice_detection" | "diarization" | "summary" | "translation";

export interface StoredModel {
  file: string;
  kind: StoredModelKind;
  bytes: number;
  /** The model file is there, not only a partial download. */
  complete: boolean;
  in_use: boolean;
}

export const listStoredModels = () => invoke<StoredModel[]>("list_stored_models");
/** Resolves to the bytes freed. Rust refuses a model in use or one being downloaded. */
export const deleteStoredModel = (file: string) => invoke<number>("delete_stored_model", { file });

export type ModelRowLabel =
  | "transcriptionStandard"
  | "transcriptionAccurate"
  | "transcriptionCohere"
  | "diarization"
  | "diarizationNemotron"
  | "summary"
  | "summaryLight"
  | "summaryPrevious"
  | "translation"
  | "other";

export interface ModelRow {
  /** Stable key; for a deletable row the one file it deletes. */
  key: string;
  label: ModelRowLabel;
  bytes: number;
  inUse: boolean;
  /** Only a partial download is on disk. */
  partial: boolean;
  /** The file to delete, or null when the row is never deletable (several files, always needed). */
  file: string | null;
}

const LIVE_FILE = "ggml-large-v3-turbo-q5_0.bin";

function labelOf(m: StoredModel): ModelRowLabel {
  switch (m.kind) {
    case "transcription":
      if (m.file.startsWith("cohere-transcribe")) return "transcriptionCohere";
      return m.file === LIVE_FILE ? "transcriptionStandard" : "transcriptionAccurate";
    case "voice_detection":
      // Live captions need it with the standard model, so it is shown inside that row.
      return "transcriptionStandard";
    case "diarization":
      return m.file.startsWith("Nemotron") ? "diarizationNemotron" : "diarization";
    case "translation":
      return "translation";
    case "summary":
      if (m.file.startsWith("Qwen3.5-4B")) return "summaryLight";
      if (m.file.startsWith("Qwen2.5-7B")) return "summaryPrevious";
      if (m.file.startsWith("Qwen3.5-9B")) return "summary";
      return "other";
  }
}

/** One row per label; rows made of several files (standard + voice detection, both standard diarization files) stay undeletable. */
export function groupModelRows(models: StoredModel[]): ModelRow[] {
  const rows = new Map<string, ModelRow & { files: StoredModel[] }>();
  for (const m of models) {
    const label = labelOf(m);
    const key = label === "other" ? m.file : label;
    const row = rows.get(key) ?? { key, label, bytes: 0, inUse: false, partial: true, file: null, files: [] };
    row.bytes += m.bytes;
    row.inUse ||= m.in_use;
    row.partial &&= !m.complete;
    row.files.push(m);
    rows.set(key, row);
  }
  return [...rows.values()].map(({ files, ...row }) => ({
    ...row,
    key: files.length === 1 ? files[0].file : row.key,
    file: files.length === 1 && !row.inUse ? files[0].file : null,
  }));
}

/** Decimal units, as the download sizes elsewhere in Settings (547 MB, 5.7 GB). */
export function formatModelBytes(bytes: number): string {
  if (bytes <= 0) return "0 MB";
  if (bytes >= 1_000_000_000) return `${(bytes / 1_000_000_000).toFixed(1)} GB`;
  return `${Math.max(1, Math.round(bytes / 1_000_000))} MB`;
}
