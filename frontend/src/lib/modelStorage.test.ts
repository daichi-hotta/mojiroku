import { describe, expect, it } from "vitest";
import { formatModelBytes, groupModelRows, type StoredModel } from "./modelStorage";

const m = (file: string, kind: StoredModel["kind"], bytes: number, in_use = false, complete = true): StoredModel => ({
  file,
  kind,
  bytes,
  in_use,
  complete,
});

describe("groupModelRows", () => {
  it("joins standard transcription with voice detection and both diarization files", () => {
    const rows = groupModelRows([
      m("ggml-large-v3-turbo-q5_0.bin", "transcription", 574_000_000, true),
      m("ggml-silero-v5.1.2.bin", "voice_detection", 885_000, true),
      m("sherpa-pyannote-segmentation-3-0.onnx", "diarization", 6_000_000, true),
      m("nemo_titanet_large.onnx", "diarization", 101_000_000, true),
    ]);
    expect(rows.map((r) => [r.label, r.bytes, r.inUse, r.file])).toEqual([
      ["transcriptionStandard", 574_885_000, true, null],
      ["diarization", 107_000_000, true, null],
    ]);
  });

  it("names each transcription model", () => {
    const rows = groupModelRows([
      m("ggml-large-v3-turbo-q5_0.bin", "transcription", 1, true),
      m("ggml-large-v3-q5_0.bin", "transcription", 1),
      m("cohere-transcribe-2.0-Q4_K_M.gguf", "transcription", 1),
    ]);
    expect(rows.map((r) => r.label)).toEqual(["transcriptionStandard", "transcriptionAccurate", "transcriptionCohere"]);
  });

  it("keeps the trial model for speakers apart from the standard ones, so it can be deleted", () => {
    const rows = groupModelRows([
      m("sherpa-pyannote-segmentation-3-0.onnx", "diarization", 6_000_000, true),
      m("nemo_titanet_large.onnx", "diarization", 101_000_000, true),
      m("Nemotron-3-Diarization-Q8_0.gguf", "diarization", 109_000_000),
    ]);
    expect(rows.map((r) => [r.label, r.file])).toEqual([
      ["diarization", null],
      ["diarizationNemotron", "Nemotron-3-Diarization-Q8_0.gguf"],
    ]);
  });

  it("offers deletion only for an unused single file", () => {
    const rows = groupModelRows([
      m("Qwen3.5-9B-Q4_K_M.gguf", "summary", 5_680_000_000, true),
      m("Qwen3.5-4B-Q4_K_M.gguf", "summary", 2_740_000_000),
      m("translation-Qwen3.5-9B-Q4_K_M.gguf", "translation", 1_000_000_000, false, false),
    ]);
    expect(rows).toEqual([
      { key: "Qwen3.5-9B-Q4_K_M.gguf", label: "summary", bytes: 5_680_000_000, inUse: true, partial: false, file: null },
      { key: "Qwen3.5-4B-Q4_K_M.gguf", label: "summaryLight", bytes: 2_740_000_000, inUse: false, partial: false, file: "Qwen3.5-4B-Q4_K_M.gguf" },
      {
        key: "translation-Qwen3.5-9B-Q4_K_M.gguf",
        label: "translation",
        bytes: 1_000_000_000,
        inUse: false,
        partial: true,
        file: "translation-Qwen3.5-9B-Q4_K_M.gguf",
      },
    ]);
  });
});

describe("formatModelBytes", () => {
  it("uses decimal units like the download sizes", () => {
    expect(formatModelBytes(574_041_195)).toBe("574 MB");
    expect(formatModelBytes(5_680_522_464)).toBe("5.7 GB");
    expect(formatModelBytes(885_098)).toBe("1 MB");
    // Nothing on disk, or a file that was already gone when deleted.
    expect(formatModelBytes(0)).toBe("0 MB");
  });
});
