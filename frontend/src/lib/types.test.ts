import { describe, expect, it } from "vitest";
import {
  SPEAKER_PALETTE,
  effectiveTranscribeLanguage,
  elapsedSeconds,
  formatDateShort,
  formatDateTime,
  formatDateWeekday,
  formatMonth,
  monthOf,
  formatDuration,
  canStartTranscription,
  recordingState,
  recordingTitle,
  segmentAt,
  formatDurationHuman,
  formatRecordingSpan,
  formatEventTime,
  formatTimestamp,
  isMeetingSource,
  normalizeSegmentText,
  speakerIndex,
  speakerLabelFromId,
  speakerName,
  type Speaker,
} from "./types";

describe("months of the history", () => {
  // Local times, so that the test does not depend on the zone it runs in.
  const at = (y: number, m: number, d: number, h = 12) => new Date(y, m - 1, d, h).toISOString();

  it("takes the month in the local zone", () => {
    const file = (created_at: string) => monthOf({ created_at, duration_ms: 3_600_000, source_type: "file" });
    expect(file(at(2026, 9, 1, 0))).toBe("2026-09");
    expect(file(at(2026, 9, 30, 23))).toBe("2026-09");
    expect(file("")).toBeNull();
  });

  it("files a meeting over midnight under the month in which it began", () => {
    expect(monthOf({ created_at: at(2026, 11, 1, 0), duration_ms: 40 * 60_000, source_type: "live" })).toBe("2026-10");
  });

  it("names a month with its year", () => {
    expect(formatMonth("2026-09", "ja")).toBe("2026年9月");
    expect(formatMonth("2025-12", "en")).toBe("December 2025");
  });

  it("shows the year of a date only outside the current year", () => {
    const now = new Date(2026, 11, 10).getTime();
    expect(formatDateWeekday(at(2026, 10, 9), "ja", now)).toBe("10月9日（金）");
    expect(formatDateWeekday(at(2025, 10, 9), "ja", now)).toBe("2025年10月9日（木）");
    expect(formatDateWeekday(at(2025, 10, 9), "en", now)).toBe("Thu, Oct 9, 2025");
  });
});

describe("normalizeSegmentText (#308)", () => {
  it("trims each line and joins the lines with one space, like the core", () => {
    expect(normalizeSegmentText("  承知しました\r\n 次の議題へ\n")).toBe("承知しました 次の議題へ");
    expect(normalizeSegmentText(`a${String.fromCharCode(0x2028)}\n\nb`)).toBe("a b");
    expect(normalizeSegmentText(" \r\n\t ")).toBe("");
  });
});

describe("formatTimestamp", () => {
  it("formats milliseconds as zero-padded mm:ss", () => {
    expect(formatTimestamp(0)).toBe("00:00");
    expect(formatTimestamp(65_000)).toBe("01:05");
    expect(formatTimestamp(599_000)).toBe("09:59");
    // Keep total minutes even past one hour.
    expect(formatTimestamp(3_600_000)).toBe("60:00");
  });
});

describe("elapsedSeconds", () => {
  const t0 = 1_700_000_000_000;

  it("rounds elapsed time down to whole seconds", () => {
    expect(elapsedSeconds(t0, t0)).toBe(0);
    expect(elapsedSeconds(t0, t0 + 999)).toBe(0);
    expect(elapsedSeconds(t0, t0 + 1_000)).toBe(1);
    expect(elapsedSeconds(t0, t0 + 1_999)).toBe(1);
    expect(elapsedSeconds(t0, t0 + 3_600_000)).toBe(3600);
  });

  it("returns zero for a null start", () => {
    expect(elapsedSeconds(null, t0 + 60_000)).toBe(0);
  });

  it("stays nonnegative when the clock moves back", () => {
    expect(elapsedSeconds(t0, t0 - 5_000)).toBe(0);
  });

  it("keeps accurate time across skipped ticks", () => {
    // Handle 30 minutes of skipped interval ticks.
    const thirtyMin = 30 * 60_000;
    expect(elapsedSeconds(t0, t0 + thirtyMin)).toBe(1800);
  });
});

describe("formatDuration", () => {
  it("uses m:ss below one hour", () => {
    expect(formatDuration(0)).toBe("0:00");
    expect(formatDuration(65_000)).toBe("1:05");
  });
  it("uses h:mm:ss from one hour on", () => {
    expect(formatDuration(3_661_000)).toBe("1:01:01");
  });
});

describe("formatDurationHuman", () => {
  it("formats minutes, mixed durations and whole hours in Japanese", () => {
    expect(formatDurationHuman(24 * 60_000, "ja")).toBe("24分");
    expect(formatDurationHuman(72 * 60_000, "ja")).toBe("1時間12分");
    expect(formatDurationHuman(120 * 60_000, "ja")).toBe("2時間");
  });
  it("formats minutes, mixed durations and whole hours in English", () => {
    expect(formatDurationHuman(24 * 60_000, "en")).toBe("24 min");
    expect(formatDurationHuman(72 * 60_000, "en")).toBe("1 hr 12 min");
    expect(formatDurationHuman(120 * 60_000, "en")).toBe("2 hr");
  });
});

describe("formatRecordingSpan (#469)", () => {
  const TZ = "Asia/Tokyo";
  const NOW = Date.parse("2026-12-26T00:00:00Z");
  // Stopped at 15:04 JST on Thursday, December 24, 2026, after 62 minutes.
  const meeting = { created_at: "2026-12-24T06:04:00Z", duration_ms: 62 * 60_000, source_type: "live" as const };
  it("shows the date, the start and the end of a recording made in the app", () => {
    expect(formatRecordingSpan(meeting, "ja", TZ, NOW)).toBe("12月24日（木） 14:02 – 15:04");
    expect(formatRecordingSpan(meeting, "en", TZ, NOW)).toBe("Thu, Dec 24 2:02 PM – 3:04 PM");
    for (const source_type of ["mic", "system"] as const) {
      expect(formatRecordingSpan({ ...meeting, source_type }, "en", TZ, NOW)).toBe("Thu, Dec 24 2:02 PM – 3:04 PM");
    }
  });
  it("uses the date of the start over midnight", () => {
    const late = { created_at: "2026-12-24T15:20:00Z", duration_ms: 40 * 60_000, source_type: "mic" as const };
    expect(formatRecordingSpan(late, "ja", TZ, NOW)).toBe("12月24日（木） 23:40 – 0:20");
    expect(formatRecordingSpan(late, "en", TZ, NOW)).toBe("Thu, Dec 24 11:40 PM – 12:20 AM");
  });
  it("shows one time within the same minute or for no length", () => {
    const short = { ...meeting, created_at: "2026-12-24T06:04:50Z", duration_ms: 30_000 };
    expect(formatRecordingSpan(short, "ja", TZ, NOW)).toBe("12月24日（木） 15:04");
    expect(formatRecordingSpan({ ...meeting, duration_ms: 0 }, "en", TZ, NOW)).toBe("Thu, Dec 24 3:04 PM");
  });
  it("shows the year outside the current one, in the zone of the date", () => {
    // Half past midnight on January 1, 2027 in Tokyo, still 2026 in UTC.
    const later = Date.parse("2026-12-31T15:30:00Z");
    expect(formatRecordingSpan(meeting, "ja", TZ, later)).toBe("2026年12月24日（木） 14:02 – 15:04");
    expect(formatRecordingSpan(meeting, "en", TZ, later)).toBe("Thu, Dec 24, 2026 2:02 PM – 3:04 PM");
  });
  it("keeps the one time of an imported file", () => {
    const file = { ...meeting, source_type: "file" as const };
    expect(formatRecordingSpan(file, "ja", TZ, NOW)).toBe("12月24日（木） 15:04");
    expect(formatRecordingSpan(file, "en", TZ, NOW)).toBe("Thu, Dec 24 3:04 PM");
  });
});

describe("formatDateShort (#431)", () => {
  it("shows the year only outside the current year", () => {
    const year = new Date().getFullYear();
    expect(formatDateShort(`${year}-12-14T12:00:00`, "ja")).toBe("12月14日");
    expect(formatDateShort(`${year - 1}-12-14T12:00:00`, "ja")).toBe(`${year - 1}年12月14日`);
    expect(formatDateShort(`${year - 1}-12-14T12:00:00`, "en")).toBe(`December 14, ${year - 1}`);
  });
});

describe("formatEventTime", () => {
  it("localizes the Today prefix for calendar events", () => {
    const now = new Date();
    const pad = (n: number) => n.toString().padStart(2, "0");
    // Use today's local wall time without an offset.
    const start = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}T23:59:00`;
    expect(formatEventTime(start, "ja")).toBe("今日 23:59");
    expect(formatEventTime(start, "en")).toBe("Today 23:59");
  });
});

describe("speaker helpers", () => {
  it("wraps speakerIndex within the palette", () => {
    expect(speakerIndex("S1")).toBe(0);
    expect(speakerIndex("S2")).toBe(1);
    const len = SPEAKER_PALETTE.length;
    expect(speakerIndex(`S${len + 1}`)).toBe(0); // Wrap to the start.
    const anon = speakerIndex("anon");
    expect(anon).toBeGreaterThanOrEqual(0);
    expect(anon).toBeLessThan(len);
  });

  it("localizes numeric speaker IDs and preserves other labels", () => {
    expect(speakerLabelFromId("S1", "ja")).toBe("話者1");
    expect(speakerLabelFromId("S12", "ja")).toBe("話者12");
    expect(speakerLabelFromId("S1", "en")).toBe("Speaker 1");
    expect(speakerLabelFromId("foo", "ja")).toBe("foo");
    expect(speakerLabelFromId("foo", "en")).toBe("foo");
  });

  it("prefers display name, then label, then default", () => {
    const speakers: Speaker[] = [
      { id: "S1", label: "話者1", display_name: "田中" },
      { id: "S2", label: "話者2", display_name: null },
    ];
    expect(speakerName("S1", speakers, "ja")).toBe("田中"); // display_name
    expect(speakerName("S2", speakers, "ja")).toBe("話者2"); // display_name null → label
    expect(speakerName("S3", speakers, "ja")).toBe("話者3"); // Fall back for missing entries.
    expect(speakerName("S1", undefined, "ja")).toBe("話者1"); // No speaker table.
    expect(speakerName("S3", speakers, "en")).toBe("Speaker 3"); // English fallback.
  });
});

describe("isMeetingSource (#349)", () => {
  it("treats a meeting without the microphone as a meeting", () => {
    expect(isMeetingSource("live")).toBe(true);
    expect(isMeetingSource("system")).toBe(true);
    expect(isMeetingSource("mic")).toBe(false);
    expect(isMeetingSource("file")).toBe(false);
  });
});

describe("recordingTitle / formatDateTime (#105)", () => {
  const base = { id: "r", sample_rate: 16000, duration_ms: 1000, created_at: "2026-09-21T01:00:00Z" };
  it("keeps a real title", () => {
    expect(recordingTitle({ ...base, source_type: "mic", title: " 定例 " }, "ja")).toBe("定例");
  });
  it("names untitled recordings by kind and time, the same way everywhere", () => {
    const ja = recordingTitle({ ...base, source_type: "mic", title: null }, "ja");
    expect(ja.startsWith("マイク録音（")).toBe(true);
    expect(ja).not.toContain("無題");
    const en = recordingTitle({ ...base, source_type: "live", title: "  " }, "en");
    expect(en.startsWith("Meeting (")).toBe(true);
  });
  it("treats the backend's default titles as untitled", () => {
    for (const title of ["録音", "Recording", "会議", "Meeting"]) {
      expect(recordingTitle({ ...base, source_type: "mic", title }, "ja").startsWith("マイク録音（")).toBe(true);
    }
  });
  it("names a meeting recorded without the microphone as Mac audio (#349)", () => {
    expect(recordingTitle({ ...base, source_type: "system", title: "Mac の音声" }, "ja").startsWith("Mac の音声（")).toBe(true);
    expect(recordingTitle({ ...base, source_type: "system", title: "Mac audio" }, "en").startsWith("Mac audio (")).toBe(true);
  });
    it("shows dates without seconds", () => {
    const s = formatDateTime("2026-09-23T02:03:45Z", "ja");
    expect(s).not.toMatch(/:\d\d:\d\d/);
  });
});

describe("segmentAt (#110)", () => {
  const seg = (idx: number, start_ms: number) => ({ idx, start_ms, end_ms: start_ms + 900, text: "", speaker_id: null });
  const segs = [seg(0, 0), seg(1, 1000), seg(2, 2500), seg(3, 4000)];
  it("finds the segment under the playhead", () => {
    expect(segmentAt(segs, 0)).toBe(0);
    expect(segmentAt(segs, 999)).toBe(0);
    expect(segmentAt(segs, 1000)).toBe(1);
    expect(segmentAt(segs, 3000)).toBe(2);
    expect(segmentAt(segs, 99999)).toBe(3);
  });
  it("is null before the first segment or with no segments", () => {
    expect(segmentAt([seg(0, 500)], 100)).toBeNull();
    expect(segmentAt([], 100)).toBeNull();
  });
});

describe("recordingState (#109)", () => {
  const recording = { id: "r", source_type: "mic" as const, title: null, duration_ms: 1, sample_rate: 16000, created_at: "" };
  const row = (over: Partial<import("./types").RecordingRow>) => ({
    recording, segment_count: 10, speaker_count: 0, summary_count: 0, latest_job: null, tags: [], people: [], ...over,
  });
  const job = (status: string) => ({ kind: "transcribe", status, error: null });
  it("puts processing and failure first", () => {
    expect(recordingState(row({ latest_job: job("running") }))).toBe("processing");
    expect(recordingState(row({ latest_job: job("pending"), segment_count: 0 }))).toBe("processing");
    expect(recordingState(row({ latest_job: job("failed"), summary_count: 2 }))).toBe("failed");
  });
  it("then transcript and summary", () => {
    expect(recordingState(row({ segment_count: 0 }))).toBe("untranscribed");
    expect(recordingState(row({ segment_count: 0, latest_job: job("done") }))).toBe("noSpeech");
    expect(recordingState(row({ segment_count: 0, latest_job: job("canceled") }))).toBe("untranscribed");
    expect(recordingState(row({ latest_job: job("done"), summary_count: 1 }))).toBe("summarized");
    expect(recordingState(row({ latest_job: job("canceled") }))).toBe("transcribed");
  });
  it("offers transcription when there is no transcript, also after a failure", () => {
    expect(canStartTranscription(row({ segment_count: 0 }))).toBe(true);
    expect(canStartTranscription(row({ segment_count: 0, latest_job: job("failed") }))).toBe(true);
    expect(canStartTranscription(row({ segment_count: 0, latest_job: job("canceled") }))).toBe(true);
    expect(canStartTranscription(row({ segment_count: 0, latest_job: job("pending") }))).toBe(false);
    expect(canStartTranscription(row({ segment_count: 0, latest_job: job("done") }))).toBe(false);
    expect(canStartTranscription(row({ latest_job: job("failed") }))).toBe(false);
  });
});

describe("effectiveTranscribeLanguage", () => {
  it("matches Rust's effective_transcribe_language (ADR-0051)", () => {
    expect(effectiveTranscribeLanguage({ language: "ja", transcribe_language: "en" })).toBe("en");
    expect(effectiveTranscribeLanguage({ language: "en", transcribe_language: "ja" })).toBe("ja");
    expect(effectiveTranscribeLanguage({ language: "en", transcribe_language: "" })).toBe("en");
    expect(effectiveTranscribeLanguage({ language: "ja", transcribe_language: "" })).toBe("ja");
    expect(effectiveTranscribeLanguage({ language: "", transcribe_language: "" })).toBe("ja");
  });
});
