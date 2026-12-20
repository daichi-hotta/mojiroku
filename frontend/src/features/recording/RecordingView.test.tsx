import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { I18nCtx, dicts } from "@/i18n";
import { AppCtx, type AppApi, type MicSession } from "@/lib/app";
import { RecordingView } from "./RecordingView";

vi.mock("@/lib/levels", () => ({ SILENCE_WARN_SEC: 10, useRecordingLevels: () => ({}) }));
vi.mock("@/lib/tauri", () => ({ stopMicRecording: vi.fn(), cancelMicRecording: vi.fn() }));

function render(mic: MicSession) {
  const app = { mic, setMic: vi.fn(), navigate: vi.fn(), toast: vi.fn(), refreshRecents: vi.fn() };
  return renderToStaticMarkup(
    <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
      <AppCtx.Provider value={app as unknown as AppApi}>
        <RecordingView />
      </AppCtx.Provider>
    </I18nCtx.Provider>,
  );
}

const buttons = (html: string) => html.match(/<button[^>]*>/g) ?? [];
const isDisabled = (button: string) => /\sdisabled=""/.test(button);

describe("mic recording screen", () => {
  const startedAt = Date.now() - 65_000;

  it("can be stopped while recording", () => {
    const html = render({ startedAt, diarize: true, recordOnly: false });
    expect(buttons(html).some(isDisabled)).toBe(false);
  });

  it("stays stopped when opened again while Stop is still saving", () => {
    // Coming back from another screen mounts the view again; Stop must not be pressable twice.
    const html = render({ startedAt, diarize: true, recordOnly: false, stoppedAt: startedAt + 42_000 });
    expect(buttons(html).length).toBeGreaterThanOrEqual(2);
    expect(buttons(html).every(isDisabled)).toBe(true);
    expect(html).toContain(">0:42<");
  });
});
