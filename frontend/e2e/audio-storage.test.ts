// The fake backend deletes only the audio of a recording, like the app (Issue #626).
import { afterEach, expect, it, vi } from "vitest";
import { createHandlers } from "./fake-backend";

afterEach(() => vi.unstubAllGlobals());

it("frees the audio once and keeps the recording", () => {
  const h = createHandlers();
  expect(h.list_recording_audio({})).toEqual([{ recordingId: "rec-1", bytes: 1_412_000_000 }]);
  expect(h.delete_recording_audio({ id: "rec-1" })).toBe(1_412_000_000);
  expect(h.delete_recording_audio({ id: "rec-1" })).toBe(0);
  expect(h.list_recording_audio({})).toEqual([]);
  expect(h.recording_audio_exports({ id: "rec-1" })).toEqual({ kinds: [], notWav: false, canCut: false });
  expect(h.get_recording({ id: "rec-1" })).toBeTruthy();
});

it("refuses an unknown recording, and one whose audio is being read", () => {
  expect(() => createHandlers().delete_recording_audio({ id: "nope" })).toThrow("error.recording.not_found");
  vi.stubGlobal("location", { search: "?busy=1" });
  expect(() => createHandlers().delete_recording_audio({ id: "rec-1" })).toThrow("error.recording.audio_busy");
});
