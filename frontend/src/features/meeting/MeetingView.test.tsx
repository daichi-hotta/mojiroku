import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { I18nCtx, dicts } from "@/i18n";
import { AppCtx, type AppApi, type MeetingState } from "@/lib/app";
import { MeetingView } from "./MeetingView";

const levels = vi.hoisted(() => ({ systemLost: false, mic: { silentSec: 0 } }));
vi.mock("@/lib/levels", () => ({ SILENCE_WARN_SEC: 10, useRecordingLevels: () => levels }));
vi.mock("@/lib/modelDownloads", async (original) => ({
  ...(await original<typeof import("@/lib/modelDownloads")>()),
  useModelDownloads: () => ({ downloads: {} }),
}));

const translation = { enabled: false, starting: false, unavailable: false, historyFull: false, items: [], start: vi.fn() };

function render(meeting: MeetingState) {
  const app = {
    meeting,
    route: { view: "recording" },
    liveSnapshot: { session_id: "s", lines: [{ id: 1, text: "Hello", committed: true, track: "mic", start_ms: 0 }] },
    translation,
    translationTarget: "ja",
    meetingLanguage: "en",
  };
  return renderToStaticMarkup(
    <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
      <AppCtx.Provider value={app as unknown as AppApi}>
        <MeetingView />
      </AppCtx.Provider>
    </I18nCtx.Provider>,
  );
}

const stop = (html: string) => (html.match(/<button[^>]*>.*?<\/button>/g) ?? []).find((b) => /Stop|Saving/.test(b)) ?? "";
const isDisabled = (button: string) => /\sdisabled=""/.test(button);

describe("the screen of a microphone recording", () => {
  const startedAt = Date.now() - 65_000;
  const mic: MeetingState = { status: "capturing", startedAt, title: null, micOnly: { diarize: true } };

  it("can be stopped while recording", () => {
    const button = stop(render(mic));
    expect(button).not.toBe("");
    expect(isDisabled(button)).toBe(false);
  });

  it("stays stopped when opened again while Stop is still saving", () => {
    // Coming back from another screen mounts the view again; Stop must not be pressable twice.
    const html = render({ ...mic, status: "stopping", stoppedAt: startedAt + 42_000 });
    expect(isDisabled(stop(html))).toBe(true);
    expect(html).toContain(">00:42<");
  });

  it("tells that the sound of the computer is missing, also while the user speaks", () => {
    const meeting = { ...mic, micOnly: undefined };
    expect(render(meeting)).not.toContain('role="alert"');
    levels.systemLost = true;
    expect(render(meeting)).toContain(dicts.en.meeting.live.systemLost);
    levels.systemLost = false;
  });

  it("does not warn of silence in a pause", () => {
    levels.mic.silentSec = 60;
    expect(render(mic)).toContain('role="alert"');
    const html = render({ ...mic, paused: true });
    levels.mic.silentSec = 0;
    expect(html).not.toContain('role="alert"');
    expect(html).toContain(dicts.en.recording.pausedNote);
    expect(html).toContain(dicts.en.recording.resume);
    expect(render(mic)).not.toContain(dicts.en.recording.pausedNote);
  });

  it("stays paused while Stop is saving", () => {
    const html = render({ ...mic, paused: true, status: "stopping", stoppedAt: startedAt + 42_000 });
    expect(html).toContain(dicts.en.recording.resume);
    expect(html).not.toContain(dicts.en.recording.pausedNote);
  });

  it("shows one column and one level", () => {
    const own = render(mic);
    const both = render({ ...mic, micOnly: undefined });
    expect(both).toContain(dicts.en.meeting.live.systemLevel);
    expect(own).not.toContain(dicts.en.meeting.live.systemLevel);
    expect(own).not.toContain(dicts.en.meeting.live.micLevel);
    expect(own).toContain(dicts.en.recording.title);
    expect(own).not.toContain("max-w-[76%]");
  });
});
