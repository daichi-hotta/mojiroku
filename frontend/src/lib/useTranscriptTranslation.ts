import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { TranslationTarget } from "./liveTranslation";
import { startModelDownload, TRANSLATION_MODEL_FILE, useModelDownloads } from "./modelDownloads";
import { cancelJob, liveTranslationSupported, useJobUpdate } from "./tauri";
import { memoryAnswer, missingLines, TranscriptTranslationController, translationOf, type TranscriptTranslationState, type TranscriptTranslationTransport } from "./transcriptTranslation";
import type { Segment } from "./types";

const transport: TranscriptTranslationTransport = {
  translate: (recordingId, target) => invoke("translate_recording", { recordingId, target }),
  read: (recordingId, target) => invoke("get_segment_translations", { recordingId, target }),
  cancel: cancelJob, download: () => startModelDownload(TRANSLATION_MODEL_FILE),
};

export function useTranscriptTranslation(recordingId: string, segments: readonly Segment[]) {
  const [state, setState] = useState<TranscriptTranslationState>({ target: null, view: { kind: "off" }, translations: new Map() });
  // null until the memory check answers (Issue #390).
  const [supported, setSupported] = useState<boolean | null>(null);
  const controller = useMemo(() => new TranscriptTranslationController(transport, setState), []);
  const model = useModelDownloads().downloads[TRANSLATION_MODEL_FILE];
  const texts = segments.map((segment) => segment.text).join("\n");
  useEffect(() => {
    let active = true;
    void memoryAnswer(liveTranslationSupported()).then((yes) => { if (active) setSupported(yes); });
    return () => { active = false; controller.dispose(); };
  }, [controller]);
  useEffect(() => controller.open(recordingId), [controller, recordingId]);
  useEffect(() => controller.setModel(model), [controller, model]);
  useEffect(() => controller.refresh(), [controller, texts]);
  useJobUpdate((u) => controller.update(u));
  return {
    supported, target: state.target, view: state.view,
    missing: missingLines(state.translations, segments.map((segment) => segment.text)),
    translationOf: (segment: Segment) => translationOf(state.translations, segment.text),
    choose: (target: TranslationTarget | null) => controller.choose(target),
    start: () => void controller.start(), stop: () => controller.stop(), download: () => controller.download(),
  };
}
