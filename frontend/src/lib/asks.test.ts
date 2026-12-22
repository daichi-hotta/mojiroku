import { beforeEach, describe, expect, it, vi } from "vitest";
import { askRecording } from "@/lib/tauri";
import type { AskAnswer } from "@/lib/types";
import { ask, asksOf, clearStoppedAsk, isAsking, stoppedAskOf, subscribeAsks } from "./asks";

const pending = new Map<string, { resolve: (a: AskAnswer) => void; reject: (e: unknown) => void }>();
vi.mock("@/lib/tauri", () => ({
  askRecording: vi.fn(
    (recordingId: string) => new Promise((resolve, reject) => pending.set(recordingId, { resolve, reject })),
  ),
  isAskCancelled: (e: unknown) => String(e) === "ask.cancelled",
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

  it("keeps a failure as text", async () => {
    const run = ask("rec-e", "why?");
    pending.get("rec-e")!.reject("ask.no_transcript");
    await run;
    expect(stoppedAskOf("rec-e")).toBeNull();
    expect(asksOf("rec-e")).toMatchObject([{ question: "why?", state: "failed", error: "ask.no_transcript" }]);
  });

  it("drops a stopped question and keeps it when nobody waits for ask", async () => {
    // 質問した画面はもう閉じていて、誰も ask を待っていない。
    void ask("rec-f", "when?");
    pending.get("rec-f")!.reject("ask.cancelled");
    await vi.waitFor(() => expect(stoppedAskOf("rec-f")).toBe("when?"));
    expect(asksOf("rec-f")).toEqual([]);
    expect(isAsking("rec-f")).toBe(false);
    expect(stoppedAskOf("rec-g")).toBeNull();
    clearStoppedAsk("rec-f");
    expect(stoppedAskOf("rec-f")).toBeNull();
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
});
