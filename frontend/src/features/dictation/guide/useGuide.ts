// What the page and the small window of the guide have in common: the four steps and which one is on.
import { useCallback, useEffect, useRef, useState } from "react";
import type { Dict } from "@/i18n/ja";
import { accessGuide, type AccessGuide } from "@/lib/tauri";
import type { Jump } from "./GuidePicture";
import { MAC_TEXTS } from "./macos";

export function useGuide(t: Dict) {
  // Null until macOS has said what it shows.
  const [guide, setGuide] = useState<AccessGuide | null>(null);
  const [step, setStep] = useState(0);
  const [jump, setJump] = useState<Jump>({ step: 0 });
  /** Its variable `--progress` is how much of the step is over. */
  const steps = useRef<HTMLDivElement>(null);
  const onProgress = useCallback((share: number) => steps.current?.style.setProperty("--progress", String(share)), []);
  useEffect(() => {
    accessGuide().then(setGuide, () => {});
  }, []);
  const mac = MAC_TEXTS[guide?.mac_language ?? "en"];
  return {
    texts: t.dictation.access.steps(mac.override, mac.chooseApps, mac.ok, mac.allowShort),
    step,
    goTo: (step: number) => setJump({ step }),
    steps,
    picture: guide && { macLanguage: guide.mac_language, app: guide.app_name, jump, onStep: setStep, onProgress },
  };
}
