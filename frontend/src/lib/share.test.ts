import { describe, expect, it } from "vitest";
import {
  localDay,
  notesPlain,
  obsidianMarkdown,
  summaryMarkdown,
  transcriptMarkdown,
} from "./share";
import { meetingPrintBody } from "./print";
import type { RecordingDetail } from "./types";

function detail(): RecordingDetail {
  return {
    recording: {
      id: "r1",
      source_type: "file",
      title: "週次",
      duration_ms: 65_000,
      sample_rate: 16_000,
      created_at: "2026-06-27T01:02:03Z",
    },
    transcript: {
      language: "ja",
      segments: [
        { idx: 0, start_ms: 0, end_ms: 1_000, text: "おはよう", speaker_id: "S1" },
        { idx: 1, start_ms: 1_000, end_ms: 2_000, text: "やあ", speaker_id: "S2" },
        { idx: 2, start_ms: 2_000, end_ms: 3_000, text: "（無名）", speaker_id: null },
      ],
    },
    summaries: [{ template_id: "minutes", content: "  # 決定\n- A  ", action_items: [] }],
    speakers: [
      { id: "S1", label: "話者1", display_name: "田中" },
      { id: "S2", label: "話者2", display_name: null },
    ],
  };
}

describe("Exporting speaker corrections (#19)", () => {
  it("exports the corrected speaker name", () => {
    const d = detail();
    // Reassign the second turn from S2 to S1.
    d.transcript.segments[1] = { ...d.transcript.segments[1], speaker_id: "S1" };
    const md = transcriptMarkdown(d, "ja");
    // S1 has a custom display name.
    expect(md).toContain("**田中**: やあ");
  });

  it("drops the speaker prefix for unknown speakers", () => {
    const d = detail();
    d.transcript.segments[0] = { ...d.transcript.segments[0], speaker_id: null };
    const md = transcriptMarkdown(d, "ja");
    expect(md).not.toContain("**田中**: おはよう");
    expect(md).toContain("おはよう");
  });

  // Exercise speakingSpeakers with and without corrections.
  it("omits speakers with no remaining turns from front matter", () => {
    const d = detail();
    // Move the last S2 turn to S1.
    d.transcript.segments[1] = { ...d.transcript.segments[1], speaker_id: "S1" };
    expect(obsidianMarkdown(d, "ja")).toContain('speakers: ["田中"]');
  });

  it("retains all active speakers before corrections", () => {
    // Catch filters that always return an empty array.
    expect(obsidianMarkdown(detail(), "ja")).toContain('speakers: ["田中", "話者2"]');
  });
});

describe("summaryMarkdown", () => {
  it("trims content", () => {
    expect(
      summaryMarkdown({ template_id: "x", content: "  hi \n", action_items: [] }),
    ).toBe("hi");
  });
});

describe("transcriptMarkdown", () => {
  it("includes speaker names without timestamps by default", () => {
    expect(transcriptMarkdown(detail(), "ja")).toBe(
      "**田中**: おはよう\n**話者2**: やあ\n（無名）",
    );
  });

  it("includes timestamps without speaker labels", () => {
    expect(
      transcriptMarkdown(detail(), "ja", { withSpeakers: false, withTimestamps: true }),
    ).toBe("`00:00` おはよう\n`00:01` やあ\n`00:02` （無名）");
  });

  it("uses Speaker N for missing English entries and preserves existing names", () => {
    const d = detail();
    d.speakers = []; // Use the localized default when speaker metadata is missing.
    expect(transcriptMarkdown(d, "en")).toBe(
      "**Speaker 1**: おはよう\n**Speaker 2**: やあ\n（無名）",
    );
  });
});

describe("obsidianMarkdown", () => {
  it("uses templateLabel for summary headings", () => {
    const md = obsidianMarkdown(detail(), "ja");
    expect(md).toContain("## 議事録"); // Preserve the original minutes heading after the C2 refactor.
    expect(md).toContain("# 週次");
    expect(md).toContain("## 文字起こし");
  });

  it("uses English Minutes and Transcript headings", () => {
    const md = obsidianMarkdown(detail(), "en");
    expect(md).toContain("## Minutes");
    expect(md).toContain("## Transcript");
    expect(md).not.toContain("## 文字起こし");
    expect(md).toContain("tags: [mojiroku, meeting]");
  });

  it("has the tags of the user in a form that Obsidian takes", () => {
    const md = obsidianMarkdown(detail(), "ja", null, ["顧客 A", "R&D/2026", "データ"]);
    expect(md).toContain('tags: [mojiroku, meeting, "顧客-A", "R-D/2026", "データ"]');
    expect(obsidianMarkdown(detail(), "ja", null, ["2026", "🎉", "R&D", "R-D"])).toContain('tags: [mojiroku, meeting, "_2026", "R-D"]');
    expect(obsidianMarkdown(detail(), "ja", null, ["Meeting", "mojiroku", "Sales", "sales!"])).toContain('tags: [mojiroku, meeting, "Sales", "sales-"]');
    expect(obsidianMarkdown(detail(), "ja", null, ["R&D", "r-d"])).toContain('tags: [mojiroku, meeting, "R-D"]');
  });

  it("defaults to Meeting for missing English titles", () => {
    const d = detail();
    d.recording.title = null;
    expect(obsidianMarkdown(d, "en")).toContain("# Meeting");
  });
});

describe("Custom template headings (#329)", () => {
  const d = () => ({
    ...detail(),
    summaries: [
      { template_id: "custom:a", content: "A", action_items: [] },
      { template_id: "custom:gone", content: "B", action_items: [] },
    ],
  });
  const custom = [{ id: "custom:a", name: "1on1", prompt: "p" }];

  it("uses the current name or localized Custom after deletion", () => {
    expect(notesPlain(d(), "ja", custom)).toContain("■ 1on1\nA\n\n■ カスタム\nB");
    expect(obsidianMarkdown(d(), "en", custom)).toContain("## 1on1\n\nA\n\n## Custom\n\nB");
    expect(meetingPrintBody(d(), "ja", [{ ...custom[0], name: "<b>&" }])).toContain("<h2>&lt;b&gt;&amp;</h2>");
  });
});

describe("notesPlain", () => {
  it("puts the minutes before the transcript", () => {
    const text = notesPlain(detail(), "ja");
    expect(text.startsWith("週次\n")).toBe(true);
    const t = text.indexOf("文字起こし");
    expect(t).toBeGreaterThan(0);
    for (const s of detail().summaries) expect(text.indexOf(s.content.trim())).toBeLessThan(t);
  });
});

it("takes the day on which the recording began, where the user is", () => {
  // The same moment in every time zone that the tests may run in.
  const end = new Date(2026, 11, 29, 0, 20).toISOString();
  expect(localDay({ created_at: end, duration_ms: 50 * 60_000, source_type: "live" })).toBe("2026-12-28");
  expect(localDay({ created_at: end, duration_ms: 10 * 60_000, source_type: "mic" })).toBe("2026-12-29");
  expect(localDay({ created_at: end, duration_ms: 50 * 60_000, source_type: "file" })).toBe("2026-12-29");
  expect(localDay({ created_at: "2026-12-29 old", duration_ms: 0, source_type: "file" })).toBe("2026-12-29");
});
