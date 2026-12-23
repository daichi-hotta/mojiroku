// The fake backend answers `series_digest` like the core (Issue #421).
import { afterEach, describe, expect, it, vi } from "vitest";
import { createHandlers } from "./fake-backend";
import type { SeriesDigest } from "@/lib/types";

afterEach(() => vi.unstubAllGlobals());

describe("series_digest in the fake backend", () => {
  it("is null for every recording without ?series=1", () => {
    const h = createHandlers();
    for (const id of ["rec-1", "rec-2", "rec-3"]) expect(h.series_digest({ recordingId: id })).toBeNull();
  });

  it("collects the weekly sync with ?series=1", () => {
    vi.stubGlobal("location", { search: "?series=1" });
    const h = createHandlers();
    const d = h.series_digest({ recordingId: "rec-1" }) as SeriesDigest;
    expect(d.title).toBe("Weekly product sync");
    expect(d.total).toBe(3);
    expect(d.sessions.map((s) => s.recording_id)).toEqual(["rec-1", "rec-sync-2", "rec-sync-1"]);
    expect(d.decisions).toEqual([
      { recording_id: "rec-sync-2", text: "Decision of week 2." },
      { recording_id: "rec-sync-1", text: "Decision of week 1." },
    ]);
    expect(d.open_items.filter((x) => x.recording_id !== "rec-1").map((x) => x.text)).toEqual([
      "Follow up on week 2",
      "Follow up on week 1",
    ]);
    expect(h.series_digest({ recordingId: "rec-sync-1" })).toMatchObject({ total: 3 });
    expect(h.series_digest({ recordingId: "rec-2" })).toBeNull();
  });
});
