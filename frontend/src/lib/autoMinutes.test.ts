import { beforeEach, describe, expect, it, vi } from "vitest";
import type { InflightSummary } from "@/lib/inflightSummaries";
import type { SavedSummary } from "@/lib/tauri";
import type { RecordingDetail, Settings, Transcript } from "@/lib/types";
import { AutoMinutes, type AutoMinutesDeps } from "./autoMinutes";

const CANCELLED = "cancelled";
const GAVE_WAY = "gave way";

/** Lets everything that waits for a settled promise go on. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

let settings: Settings;
let details: Record<string, RecordingDetail | null>;
let recording: boolean;
let editing: Set<string>;
/** The template of the summary that is being made. */
let inflight: Map<string, string>;
let modelReady: boolean;
/** The runs that have started, in order, with the way to end each. */
let runs: { id: string; finish: () => void; fail: (e: unknown) => void }[];
let done: string[];
let failed: string[];
let cancel: ReturnType<typeof vi.fn<(id: string) => Promise<boolean>>>;
let getRecording: ReturnType<typeof vi.fn<AutoMinutesDeps["getRecording"]>>;
let auto: AutoMinutes;

const detail = (over: Partial<RecordingDetail> = {}) =>
  ({ transcript: { segments: [{ text: "Hello." }] }, summaries: [], active_job: null, ...over }) as unknown as RecordingDetail;
const started = () => runs.map((r) => r.id);

beforeEach(() => {
  settings = { auto_minutes: true, engine: "local" } as Settings;
  details = { a: detail(), b: detail() };
  recording = false;
  editing = new Set();
  inflight = new Map();
  modelReady = true;
  runs = [];
  done = [];
  failed = [];
  cancel = vi.fn(async (id: string) => {
    runs.filter((r) => r.id === id).pop()?.fail(CANCELLED);
    return true;
  });
  getRecording = vi.fn(async (id: string) => details[id] ?? null);
  const deps: AutoMinutesDeps = {
    recordingNow: () => recording,
    isEditing: (id) => editing.has(id),
    inflight: (id) => (inflight.has(id) ? ({ templateId: inflight.get(id) } as InflightSummary) : null),
    getSettings: async () => settings,
    getRecording,
    modelReady: async () => modelReady,
    start: (id: string, _transcript: Transcript) =>
      new Promise<SavedSummary>((resolve, reject) =>
        runs.push({ id, finish: () => resolve({} as SavedSummary), fail: reject }),
      ),
    cancel,
    isCancelled: (e) => e === CANCELLED || e === GAVE_WAY,
    gaveWay: (e) => e === GAVE_WAY,
    onDone: (id) => done.push(id),
    onFailed: (id) => failed.push(id),
  };
  auto = new AutoMinutes(deps);
});

describe("automatic minutes", () => {
  it("makes them one recording at a time", async () => {
    auto.add("a");
    auto.add("b");
    auto.add("b");
    await settle();
    expect(started()).toEqual(["a"]);
    runs[0].finish();
    await settle();
    expect(started()).toEqual(["a", "b"]);
    runs[1].finish();
    await settle();
    expect(done).toEqual(["a", "b"]);
    expect(started()).toEqual(["a", "b"]);
  });

  it.each<[string, () => void]>([
    ["the switch is off", () => (settings.auto_minutes = false)],
    ["the cloud AI is chosen", () => (settings.engine = "cloud" as Settings["engine"])],
    ["the model is not on the disk", () => (modelReady = false)],
    ["the recording is gone", () => (details.a = null)],
    ["the transcript is empty", () => (details.a = detail({ transcript: { segments: [] } as unknown as Transcript }))],
    ["it has minutes", () => (details.a = detail({ summaries: [{ template_id: "minutes" }] as RecordingDetail["summaries"] }))],
  ])("drops a recording when %s", async (_why, given) => {
    given();
    auto.add("a");
    await settle();
    settings = { auto_minutes: true, engine: "local" } as Settings;
    modelReady = true;
    details.a = detail();
    auto.update();
    await settle();
    expect(started()).toEqual([]);
  });

  it.each<[string, () => void]>([
    ["another job works on it", () => (details.a = detail({ active_job: {} as RecordingDetail["active_job"] }))],
    ["another summary is being made", () => inflight.set("a", "summary")],
  ])("lets the next one go first while %s", async (_why, given) => {
    given();
    auto.add("a");
    auto.add("b");
    await settle();
    expect(started()).toEqual(["b"]);
    details.a = detail();
    inflight.clear();
    auto.update();
    runs[0].finish();
    await settle();
    expect(started()).toEqual(["b", "a"]);
  });

  it("leaves a waiting recording to the user who made its minutes with the button", async () => {
    auto.add("a");
    auto.add("b");
    await settle();
    inflight.set("b", "minutes");
    auto.update();
    // Stopped by the user, so there are still no minutes.
    inflight.clear();
    auto.update();
    runs[0].finish();
    await settle();
    expect(started()).toEqual(["a"]);
  });

  it("looks again when the other job ends during the lookup", async () => {
    details.a = detail({ active_job: {} as RecordingDetail["active_job"] });
    const busy = details.a;
    getRecording.mockImplementationOnce(async () => {
      details.a = detail();
      auto.update();
      return busy;
    });
    auto.add("a");
    await settle();
    expect(started()).toEqual(["a"]);
  });

  it("starts again after it made room for other work", async () => {
    auto.add("a");
    auto.add("b");
    await settle();
    runs[0].fail(GAVE_WAY);
    await settle();
    expect(started()).toEqual(["a", "a"]);
    expect(failed).toEqual([]);
  });

  it("makes them beside a summary of another template", async () => {
    details.a = detail({ summaries: [{ template_id: "summary" }] as RecordingDetail["summaries"] });
    auto.add("a");
    await settle();
    expect(started()).toEqual(["a"]);
  });

  it("waits until a recording has ended", async () => {
    recording = true;
    auto.add("a");
    await settle();
    expect(started()).toEqual([]);
    recording = false;
    auto.update();
    await settle();
    expect(started()).toEqual(["a"]);
  });

  it("stops for a recording and goes on with the same one after it", async () => {
    auto.add("a");
    auto.add("b");
    await settle();
    recording = true;
    auto.update();
    auto.update();
    await settle();
    expect(cancel.mock.calls).toEqual([["a"]]);
    recording = false;
    auto.update();
    await settle();
    expect(started()).toEqual(["a", "a"]);
    expect(done).toEqual([]);
  });

  it("asks again to stop when the run was not known yet", async () => {
    vi.useFakeTimers();
    try {
      auto.add("a");
      await vi.advanceTimersByTimeAsync(0);
      cancel.mockResolvedValueOnce(false);
      recording = true;
      auto.update();
      await vi.advanceTimersByTimeAsync(499);
      expect(cancel).toHaveBeenCalledTimes(1);
      await vi.advanceTimersByTimeAsync(1);
      expect(cancel).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it("does not start again what the user stopped or what failed", async () => {
    auto.add("a");
    auto.add("b");
    await settle();
    runs[0].fail(CANCELLED);
    await settle();
    runs[1].fail("boom");
    await settle();
    auto.update();
    await settle();
    expect(started()).toEqual(["a", "b"]);
    expect(done).toEqual([]);
    expect(failed).toEqual(["b"]);
  });

  it("leaves a recording that is being corrected until the field is closed", async () => {
    editing.add("a");
    auto.add("a");
    auto.add("b");
    await settle();
    expect(started()).toEqual(["b"]);
    runs[0].finish();
    editing.clear();
    await settle();
    auto.update();
    await settle();
    expect(started()).toEqual(["b", "a"]);
  });
});
