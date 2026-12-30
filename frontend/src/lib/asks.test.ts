import { beforeEach, describe, expect, it, vi } from "vitest";
import { askMeetings, askRecording } from "@/lib/tauri";
import type { AskAnswer, Progress } from "@/lib/types";
import {
  MAX_QUESTION_CHARS,
  ask,
  askAbout,
  askProgressOf,
  asksOf,
  clampQuestion,
  clearStoppedAsk,
  forgetAnswers,
  forgetDeletions,
  forgetRecording,
  isAsking,
  lastAsked,
  meetingsKey,
  stoppedAskOf,
  subscribeAsks,
} from "./asks";

const pending = new Map<string, { resolve: (a: AskAnswer) => void; reject: (e: unknown) => void }>();
const progressHandlers: ((p: Progress) => void)[] = [];
const emitProgress = (p: Progress) => progressHandlers.forEach((h) => h(p));
vi.mock("@/lib/tauri", () => ({
  askRecording: vi.fn(
    (recordingId: string) => new Promise((resolve, reject) => pending.set(recordingId, { resolve, reject })),
  ),
  askMeetings: vi.fn(() => new Promise((resolve, reject) => pending.set("meetings", { resolve, reject }))),
  isAskCancelled: (e: unknown) => String(e) === "ask.cancelled",
  onAskProgress: (h: (p: Progress) => void) => {
    progressHandlers.push(h);
    return Promise.resolve(() => {});
  },
}));

const ANSWER: AskAnswer = { text: "Yes", sources: [], found: true, omitted: null };

describe("asks", () => {
  beforeEach(() => {
    vi.mocked(askRecording).mockClear();
  });

  it("keeps the questions of each recording apart", async () => {
    const a = ask("rec-a", "  what was decided?  ");
    const b = ask("rec-b", "who?");
    expect(asksOf("rec-a")).toMatchObject([{ question: "what was decided?", state: "running" }]);
    expect(asksOf("rec-b")).toMatchObject([{ question: "who?", state: "running" }]);
    pending.get("rec-a")!.resolve(ANSWER);
    await a;
    expect(asksOf("rec-a")).toMatchObject([{ state: "answered", answer: ANSWER }]);
    expect(asksOf("rec-b")).toMatchObject([{ state: "running" }]);
    pending.get("rec-b")!.resolve(ANSWER);
    await b;
    expect(asksOf("rec-none")).toBe(asksOf("rec-other"));
  });

  it("ignores an empty question and a second one while one runs", async () => {
    const first = ask("rec-c", "first");
    const list = asksOf("rec-c");
    let calls = 0;
    const off = subscribeAsks(() => calls++);
    await ask("rec-c", "second");
    await ask("rec-d", "   ");
    expect(askRecording).toHaveBeenCalledTimes(1);
    expect(asksOf("rec-c")).toBe(list);
    expect(calls).toBe(0);
    pending.get("rec-c")!.resolve(ANSWER);
    await first;
    off();
    expect(isAsking("rec-c")).toBe(false);
  });

  it("forgets the answers after a passage was removed, also one that is on its way", async () => {
    const first = ask("rec-cut", "first");
    pending.get("rec-cut")!.resolve(ANSWER);
    await first;
    const second = ask("rec-cut", "second");
    forgetAnswers("rec-cut");
    expect(asksOf("rec-cut")).toMatchObject([{ question: "second", state: "running" }]);
    pending.get("rec-cut")!.resolve(ANSWER);
    await second;
    expect(asksOf("rec-cut")).toEqual([]);
    expect(stoppedAskOf("rec-cut")).toBe("second");
    const third = ask("rec-cut", "third");
    pending.get("rec-cut")!.resolve(ANSWER);
    await third;
    expect(asksOf("rec-cut")).toMatchObject([{ question: "third", state: "answered" }]);
  });

  it("keeps a failure as text", async () => {
    const run = ask("rec-e", "why?");
    pending.get("rec-e")!.reject("ask.no_transcript");
    await run;
    expect(stoppedAskOf("rec-e")).toBeNull();
    expect(asksOf("rec-e")).toMatchObject([{ question: "why?", state: "failed", error: "ask.no_transcript" }]);
  });

  it("drops a stopped question and keeps it when nobody waits for ask", async () => {
    // The originating view closed and no caller awaits the answer.
    void ask("rec-f", "when?");
    pending.get("rec-f")!.reject("ask.cancelled");
    await vi.waitFor(() => expect(stoppedAskOf("rec-f")).toBe("when?"));
    expect(asksOf("rec-f")).toEqual([]);
    expect(isAsking("rec-f")).toBe(false);
    expect(stoppedAskOf("rec-g")).toBeNull();
    clearStoppedAsk("rec-f");
    expect(stoppedAskOf("rec-f")).toBeNull();
  });

  it("keeps the last progress of a running question per recording until it ends", async () => {
    const run = ask("rec-p", "how long?");
    const queued: Progress = { stage: "queued", done: 0, total: null, recording_id: "rec-p" };
    const download: Progress = { stage: "download_llm", done: 1, total: 4, recording_id: "rec-p" };
    emitProgress(queued);
    expect(askProgressOf("rec-p")).toEqual(queued);
    emitProgress(download);
    emitProgress({ stage: "ask", done: 0, total: null, recording_id: "rec-q" });
    expect(askProgressOf("rec-p")).toEqual(download);
    expect(askProgressOf("rec-q")).toBeNull();
    pending.get("rec-p")!.resolve(ANSWER);
    await run;
    expect(askProgressOf("rec-p")).toBeNull();
    // Ignore progress after completion.
    emitProgress(download);
    expect(askProgressOf("rec-p")).toBeNull();
  });

  it("drops the progress of a stopped question", async () => {
    const run = ask("rec-s", "who?");
    emitProgress({ stage: "queued", done: 0, total: null, recording_id: "rec-s" });
    pending.get("rec-s")!.reject("ask.cancelled");
    await run;
    expect(askProgressOf("rec-s")).toBeNull();
  });

  it("cuts a question at the limit, counting an emoji once like Rust's chars()", () => {
    const emoji = "😀".repeat(MAX_QUESTION_CHARS);
    expect(clampQuestion(emoji)).toBe(emoji);
    expect(clampQuestion(emoji + "あ")).toBe(emoji);
    expect(Array.from(clampQuestion("あ".repeat(MAX_QUESTION_CHARS + 3)))).toHaveLength(MAX_QUESTION_CHARS);
  });

  it("forgets the stopped question when a new one is asked", async () => {
    const run = ask("rec-h", "first?");
    pending.get("rec-h")!.reject("ask.cancelled");
    await run;
    expect(stoppedAskOf("rec-h")).toBe("first?");
    const next = ask("rec-h", "second?");
    expect(stoppedAskOf("rec-h")).toBeNull();
    pending.get("rec-h")!.resolve(ANSWER);
    await next;
    expect(stoppedAskOf("rec-h")).toBeNull();
  });

  it("keeps a question about several apart from those of each, and forgets it with a passage of one", async () => {
    const meetings = ["rec-m", "rec-n"].map((recording_id) => ({ recording_id, day: "2026-11-05", title: "Sync", imported: false }));
    const key = meetingsKey(meetings);
    expect(meetingsKey(meetings.slice(0, 1))).not.toBe("rec-m");
    const asked = { meetings, without: 1 };
    const first = askAbout(asked, "when?");
    expect(lastAsked()).toBe(asked);
    expect(asksOf("rec-m")).toEqual([]);
    pending.get("meetings")!.resolve(ANSWER);
    await first;
    expect(asksOf(key)).toMatchObject([{ state: "answered" }]);
    forgetAnswers("rec-other");
    expect(asksOf(key)).toHaveLength(1);
    // One on its way can quote the passage too.
    const second = askAbout(asked, "who?");
    forgetAnswers("rec-n");
    pending.get("meetings")!.resolve(ANSWER);
    await second;
    expect(asksOf(key)).toEqual([]);
    clearStoppedAsk(key);
    expect(lastAsked()).toBeNull();
    expect(askMeetings).toHaveBeenCalledTimes(2);
  });

  it("leads back to the question before when the last one is stopped, and to none about a deleted recording", async () => {
    const set = (id: string) => ({ meetings: [{ recording_id: id, day: "2026-11-05", title: "Sync", imported: false }], without: 0 });
    const [before, after] = [set("rec-x"), set("rec-y")];
    const first = askAbout(before, "when?");
    pending.get("meetings")!.resolve(ANSWER);
    await first;
    const second = askAbout(after, "who?");
    expect(lastAsked()).toBe(after);
    pending.get("meetings")!.reject("ask.cancelled");
    await second;
    expect(lastAsked()).toBe(after);
    clearStoppedAsk(meetingsKey(after.meetings));
    expect(lastAsked()).toBe(before);
    // It is still running when its recording goes.
    const third = askAbout(before, "why?");
    forgetRecording("rec-x");
    pending.get("meetings")!.reject("ask.cancelled");
    await third;
    expect(lastAsked()).toBeNull();
    const fourth = askAbout(before, "again?");
    expect(lastAsked()).toBeNull();
    pending.get("meetings")!.reject("ask.cancelled");
    await fourth;
    // It came back from a backup.
    forgetDeletions();
    const fifth = askAbout(before, "again?");
    expect(lastAsked()).toBe(before);
    pending.get("meetings")!.reject("ask.cancelled");
    await fifth;
  });
});
