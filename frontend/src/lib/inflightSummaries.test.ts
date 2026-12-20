import { describe, expect, it, vi } from "vitest";
import type { Summary } from "@/lib/types";
import { inflightSummary, isDetailOpen, isOldestInflight, markDetailOpen, startSummary, subscribeInflight } from "./inflightSummaries";

describe("in-flight summaries", () => {
  it("stays visible until the run settles, also after a failure", async () => {
    let finish!: (s: Summary) => void;
    const run = new Promise<Summary>((resolve) => (finish = resolve));
    startSummary("rec-a", "minutes", run);
    expect(inflightSummary("rec-a")?.templateId).toBe("minutes");
    finish({ template_id: "minutes" } as Summary);
    await run;
    await Promise.resolve();
    expect(inflightSummary("rec-a")).toBeNull();

    const failed = Promise.reject(new Error("boom"));
    startSummary("rec-b", "summary", failed);
    await failed.catch(() => undefined);
    await Promise.resolve();
    expect(inflightSummary("rec-b")).toBeNull();
  });

  it("treats only the run started first as going; later ones wait", async () => {
    let finishA!: (s: Summary) => void;
    const a = new Promise<Summary>((resolve) => (finishA = resolve));
    const b = new Promise<Summary>(() => undefined);
    let calls = 0;
    const off = subscribeInflight(() => calls++);
    startSummary("rec-d", "minutes", a);
    startSummary("rec-e", "minutes", b);
    expect(calls).toBe(2);
    expect(isOldestInflight("rec-d")).toBe(true);
    expect(isOldestInflight("rec-e")).toBe(false);
    finishA({ template_id: "minutes" } as Summary);
    await a;
    await Promise.resolve();
    expect(isOldestInflight("rec-e")).toBe(true);
    expect(calls).toBe(3);
    off();
    expect(isOldestInflight("rec-none")).toBe(false);
  });

  it("ignores another recording's queued event once its own run has started", async () => {
    vi.resetModules();
    const m = await import("./inflightSummaries");
    m.startSummary("rec-f", "minutes", new Promise<Summary>(() => undefined));
    // Waiting for the heavy-job queue, then downloading the model: both its own.
    m.noteSummaryProgress("queued");
    expect(m.isOwnSummaryProgress("rec-f", "queued")).toBe(true);
    m.noteSummaryProgress("download_llm");
    expect(m.isOwnSummaryProgress("rec-f", "download_llm")).toBe(true);
    m.noteSummaryProgress("summarize");
    m.startSummary("rec-g", "minutes", new Promise<Summary>(() => undefined));
    m.noteSummaryProgress("queued");
    expect(m.isOwnSummaryProgress("rec-f", "queued")).toBe(false);
    expect(m.isOwnSummaryProgress("rec-f", "download_llm")).toBe(false);
    expect(m.isOwnSummaryProgress("rec-f", "summarize")).toBe(true);
    // The later run has not started, so it really is waiting.
    expect(m.isOwnSummaryProgress("rec-g", "queued")).toBe(true);
  });

  it("counts open detail screens per recording", () => {
    const close1 = markDetailOpen("rec-c");
    const close2 = markDetailOpen("rec-c");
    close1();
    expect(isDetailOpen("rec-c")).toBe(true);
    close2();
    expect(isDetailOpen("rec-c")).toBe(false);
  });
});
