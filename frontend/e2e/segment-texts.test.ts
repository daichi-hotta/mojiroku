// The fake backend refuses `update_segment_texts` like the app (Issue #621).
import { afterEach, expect, it, vi } from "vitest";
import { createHandlers } from "./fake-backend";

afterEach(() => vi.unstubAllGlobals());

const ship = { idx: 2, before: "Then we ship on Friday.", after: "We ship." };
const save = (h: ReturnType<typeof createHandlers>, ...edits: object[]) => () => h.update_segment_texts({ recordingId: "rec-1", edits });

it("refuses the first wrong line, and all while a job runs or a summary is made", () => {
  const changed = { idx: 1, before: "Other", after: "New" };
  expect(save(createHandlers(), changed, { ...ship, after: " " })).toThrow("error.segment.changed");
  vi.stubGlobal("location", { search: "?busy=1" });
  expect(save(createHandlers(), ship)).toThrow("error.segment.busy");
  vi.stubGlobal("location", { search: "?slowsummary=1" });
  const h = createHandlers();
  void h.summarize({ recordingId: "rec-1", templateId: "minutes" });
  expect(save(h, ship)).toThrow("error.segment.busy");
});
