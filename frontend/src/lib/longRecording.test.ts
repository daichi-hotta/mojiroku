import { describe, expect, it } from "vitest";
import { AUTO_STOP_SEC, LONG_WARN_SEC, longRecordingAction } from "./longRecording";

const fresh = { warned: false, autoStopTried: false };

describe("longRecordingAction", () => {
  it("does nothing before 90 minutes", () => {
    expect(longRecordingAction(LONG_WARN_SEC - 1, fresh)).toBeNull();
  });

  it("warns once at 90 minutes", () => {
    expect(longRecordingAction(LONG_WARN_SEC, fresh)).toBe("warn");
    expect(longRecordingAction(LONG_WARN_SEC + 5, { ...fresh, warned: true })).toBeNull();
  });

  it("stops at 3 hours even without the warning", () => {
    expect(longRecordingAction(AUTO_STOP_SEC, fresh)).toBe("auto-stop");
  });

  it("does not stop again after a refused auto-stop", () => {
    expect(longRecordingAction(AUTO_STOP_SEC + 5, { warned: true, autoStopTried: true })).toBeNull();
    expect(longRecordingAction(AUTO_STOP_SEC + 5, { warned: false, autoStopTried: true })).toBeNull();
  });
});
