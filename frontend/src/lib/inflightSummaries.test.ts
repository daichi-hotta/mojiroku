import { describe, expect, it } from "vitest";
import type { Summary } from "@/lib/types";
import { inflightSummary, isDetailOpen, markDetailOpen, startSummary } from "./inflightSummaries";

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

  it("counts open detail screens per recording", () => {
    const close1 = markDetailOpen("rec-c");
    const close2 = markDetailOpen("rec-c");
    close1();
    expect(isDetailOpen("rec-c")).toBe(true);
    close2();
    expect(isDetailOpen("rec-c")).toBe(false);
  });
});
