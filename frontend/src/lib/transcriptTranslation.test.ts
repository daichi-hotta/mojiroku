import { afterEach, describe, expect, it, vi } from "vitest";
import { TranscriptTranslationController, translationOf, type SavedSegmentTranslations, type TranscriptTranslationState } from "./transcriptTranslation";
import type { ModelDownload } from "./modelDownloads";
import type { Job, JobUpdate } from "./types";

async function flush() { for (let i = 0; i < 12; i++) await Promise.resolve(); }
const model = (status: ModelDownload["status"], downloaded = 0): ModelDownload => ({ file: "m", size_bytes: 100, downloaded_bytes: downloaded, status, error: null });
const job = (id: string, status = "running", stage: string | null = "translate") => ({ id, recording_id: "r1", kind: "translate", status, stage } as Job);
const saved = (rows: [string, string][], untranslated: number, running: Job | null = null): SavedSegmentTranslations =>
  ({ translations: rows.map(([source_text, translation]) => ({ source_text, translation })), untranslated, job: running });
const update = (patch: Partial<JobUpdate>): JobUpdate =>
  ({ job_id: "j1", recording_id: "r1", kind: "translate", status: "running", stage: "translate", done: 1, total: 3, error: null, ...patch });

function setup() {
  const pending: ((value: SavedSegmentTranslations) => void)[] = [];
  const transport = {
    translate: vi.fn(async () => ({ recording_id: "r1", job_id: "j1" })),
    read: vi.fn(() => new Promise<SavedSegmentTranslations>((resolve) => pending.push(resolve))),
    cancel: vi.fn(async () => true), download: vi.fn(async () => {}),
  };
  let state!: TranscriptTranslationState;
  const controller = new TranscriptTranslationController(transport, (next) => { state = next; });
  controller.open("r1");
  const answer = async (value = saved([], 2)) => { pending.shift()!(value); await flush(); };
  return { controller, transport, answer, view: () => state.view, of: (text: string) => translationOf(state.translations, text) };
}
afterEach(() => vi.useRealTimers());

describe("transcript translation view", () => {
  it("is off, then loading, complete, incomplete after a correction, or failed", async () => {
    const t = setup();
    t.controller.setModel(model("ready"));
    expect(t.view()).toEqual({ kind: "off" });
    t.controller.choose("en");
    expect(t.view()).toEqual({ kind: "loading" });
    await t.answer(saved([["a", "A"], ["b", " b "]], 0));
    expect(t.view()).toEqual({ kind: "complete" });
    expect([t.of("a"), t.of("b")]).toEqual(["A", null]);
    // The texts changed: the hook reads again, and the corrected line has no translation.
    t.controller.refresh();
    await t.answer(saved([["b", "b"]], 1));
    expect(t.of("a")).toBeNull();
    expect(t.view()).toEqual({ kind: "incomplete", missing: 1 });
    expect(t.transport.translate).not.toHaveBeenCalled();
    t.transport.translate.mockRejectedValueOnce("error.busy");
    await t.controller.start();
    expect(t.view()).toEqual({ kind: "failed", error: "error.busy" });
  });

  it("starts by itself only with the model on disk, and after a download from here", async () => {
    const t = setup();
    t.controller.setModel(model("missing"));
    t.controller.choose("en");
    await t.answer();
    expect(t.view()).toEqual({ kind: "modelMissing", sizeBytes: 100, error: null });
    t.controller.download();
    t.controller.setModel(model("downloading", 40));
    expect(t.view()).toEqual({ kind: "downloading", done: 40, total: 100 });
    t.controller.setModel(model("ready", 100));
    await flush();
    expect(t.transport.translate).toHaveBeenCalledWith("r1", "en");
    expect(t.view()).toEqual({ kind: "waiting" });
    const auto = setup();
    auto.controller.setModel(model("ready"));
    auto.controller.choose("ja");
    await auto.answer();
    expect(auto.transport.translate).toHaveBeenCalledWith("r1", "ja");
  });

  it("starts later when the model was not known yet, or was still downloading from Settings", async () => {
    const early = setup();
    early.controller.choose("en");
    await early.answer();
    expect(early.transport.translate).not.toHaveBeenCalled();
    early.controller.setModel(model("ready"));
    expect(early.transport.translate).toHaveBeenCalledTimes(1);
    const t = setup();
    t.controller.setModel(model("downloading", 40));
    t.controller.choose("en");
    await t.answer();
    expect(t.view()).toEqual({ kind: "downloading", done: 40, total: 100 });
    t.controller.setModel(model("ready", 100));
    t.controller.setModel(model("ready", 100));
    await flush();
    expect(t.transport.translate).toHaveBeenCalledTimes(1);
    expect(t.view()).toEqual({ kind: "waiting" });
  });

  it("keeps offering the download when it fails, with the reason", async () => {
    const t = setup();
    t.controller.setModel(model("missing"));
    t.controller.choose("en");
    await t.answer();
    t.controller.download();
    t.controller.setModel({ ...model("error", 40), error: "disk full" });
    expect(t.view()).toEqual({ kind: "modelMissing", sizeBytes: 100, error: "disk full" });
    t.controller.setModel(model("ready", 100));
    expect(t.transport.translate).not.toHaveBeenCalled();
    t.controller.setModel(model("missing"));
    t.transport.download.mockRejectedValueOnce("offline");
    t.controller.download();
    await flush();
    expect(t.view()).toEqual({ kind: "modelMissing", sizeBytes: 100, error: "offline" });
  });

  it("starts one job however often it is asked, and stops it as soon as it has an id", async () => {
    const t = setup();
    t.controller.choose("en");
    await t.answer();
    void t.controller.start();
    void t.controller.start();
    expect(t.view()).toEqual({ kind: "waiting" });
    t.controller.stop();
    expect(t.transport.cancel).not.toHaveBeenCalled();
    await flush();
    expect(t.transport.translate).toHaveBeenCalledTimes(1);
    expect(t.transport.cancel).toHaveBeenCalledWith("j1");
    // The user goes on to another language before the first job has an id.
    t.controller.choose("ja");
    await flush();
    const start = t.controller.start();
    t.controller.stop();
    t.controller.choose(null);
    await start;
    expect(t.transport.cancel).toHaveBeenCalledTimes(2);
    expect(t.view()).toEqual({ kind: "off" });
  });

  it("reads again after Stop, because a waiting job ends without an update", async () => {
    const t = setup();
    t.controller.choose("en");
    await t.answer(saved([], 2, job("j1", "pending", null)));
    t.controller.stop();
    await flush();
    await t.answer();
    expect(t.view()).toEqual({ kind: "incomplete", missing: 2 });
    // Also when that read fails, the job is gone and trying again works.
    t.controller.choose("en");
    await t.answer(saved([], 2, job("j1", "pending", null)));
    t.transport.read.mockRejectedValueOnce("locked");
    t.controller.stop();
    await flush();
    expect(t.view()).toEqual({ kind: "failed", error: "locked" });
    void t.controller.start();
    expect(t.view()).toEqual({ kind: "loading" });
  });

  it("lets go of a job that Stop caught while it gave way, also when its update comes late", async () => {
    const t = setup();
    t.controller.setModel(model("ready"));
    t.controller.choose("en");
    await t.answer(saved([["a", "A"]], 1, job("j1")));
    expect(t.view()).toMatchObject({ kind: "running" });
    // The job was `pending` again in the store, so Stop ended it there without an update.
    t.controller.stop();
    await flush();
    await t.answer(saved([["a", "A"]], 1));
    expect(t.view()).toEqual({ kind: "incomplete", missing: 1 });
    t.controller.update(update({ status: "pending", stage: null }));
    expect(t.view()).toEqual({ kind: "incomplete", missing: 1 });
  });

  it("shows a failed read until the next read, and tries the read again", async () => {
    const t = setup();
    t.controller.choose("en");
    await t.answer(saved([["a", "A"]], 0, job("j1")));
    t.transport.read.mockRejectedValueOnce("locked");
    t.controller.refresh();
    await flush();
    t.controller.update(update({ status: "done" }));
    expect(t.view()).toEqual({ kind: "failed", error: "locked" });
    await t.answer(saved([["a", "A"]], 0));
    expect(t.view()).toEqual({ kind: "complete" });
    t.transport.read.mockRejectedValueOnce("locked");
    t.controller.refresh();
    await flush();
    void t.controller.start();
    expect(t.view()).toEqual({ kind: "loading" });
    await t.answer(saved([["a", "A"]], 0));
    expect(t.view()).toEqual({ kind: "complete" });
    expect(t.transport.translate).not.toHaveBeenCalled();
  });

  it("shows why a job failed when a read or the start answers in between, and offers a missing model", async () => {
    const t = setup();
    t.controller.choose("en");
    await t.answer(saved([], 2, job("j1")));
    t.controller.refresh();
    await t.answer();
    expect(t.view()).toEqual({ kind: "incomplete", missing: 2 });
    t.controller.update(update({ status: "failed", error: "first" }));
    expect(t.view()).toEqual({ kind: "failed", error: "first" });
    await t.answer();
    t.transport.translate.mockResolvedValueOnce({ recording_id: "r1", job_id: "j2" });
    const started = t.controller.start();
    t.controller.update(update({ job_id: "j2", status: "failed", error: "second" }));
    await started;
    await t.answer();
    expect(t.view()).toEqual({ kind: "failed", error: "second" });
    t.controller.setModel(model("missing"));
    await t.controller.start();
    expect(t.view()).toEqual({ kind: "modelMissing", sizeBytes: 100, error: null });
    expect(t.transport.translate).toHaveBeenCalledTimes(1);
  });

  it("finds a running job, polls at most once a second and reads once more at the end", async () => {
    vi.useFakeTimers();
    const t = setup();
    t.controller.choose("en");
    await t.answer(saved([], 3, job("j1", "pending", null)));
    t.controller.update(update({ stage: "queued" }));
    expect(t.view()).toEqual({ kind: "waiting" });
    t.controller.update(update({ done: 2 }));
    expect(t.view()).toEqual({ kind: "running", done: 2, total: 3 });
    vi.advanceTimersByTime(999);
    expect(t.transport.read).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(1);
    expect(t.transport.read).toHaveBeenCalledTimes(2);
    await t.answer(saved([["a", "A"]], 2, job("j1")));
    expect(t.view()).toEqual({ kind: "running", done: 2, total: 3 });
    t.controller.update(update({ status: "failed", error: "translation.failed" }));
    expect(t.transport.read).toHaveBeenCalledTimes(3);
    await t.answer(saved([["a", "A"]], 2));
    expect(t.view()).toEqual({ kind: "failed", error: "translation.failed" });
  });

  it("reads once more when the job ended before the first answer arrived", async () => {
    const t = setup();
    t.controller.setModel(model("ready"));
    t.controller.choose("en");
    t.controller.update(update({ status: "done" }));
    await t.answer(saved([], 2, job("j1")));
    expect(t.transport.read).toHaveBeenCalledTimes(2);
    await t.answer(saved([["a", "A"], ["b", "B"]], 0));
    expect(t.view()).toEqual({ kind: "complete" });
    t.controller.choose("en");
    t.controller.update(update({ status: "failed", error: "why" }));
    await t.answer(saved([], 2, job("j1")));
    expect(t.view()).toEqual({ kind: "failed", error: "why" });
    await t.answer();
    expect(t.view()).toEqual({ kind: "failed", error: "why" });
    expect(t.transport.translate).not.toHaveBeenCalled();
  });

  it("ignores a late answer and an update of the job for the other language", async () => {
    const t = setup();
    t.controller.choose("en");
    t.controller.choose("ja");
    await t.answer(saved([], 5, job("en-job")));
    expect(t.view()).toEqual({ kind: "loading" });
    await t.answer(saved([], 2, job("j1", "pending", null)));
    t.controller.update(update({ job_id: "en-job", done: 9 }));
    t.controller.update(update({ recording_id: "r2" }));
    expect(t.view()).toEqual({ kind: "waiting" });
    t.controller.stop();
    expect(t.transport.cancel).toHaveBeenCalledWith("j1");
  });
});
