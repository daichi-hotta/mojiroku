import { describe, expect, it } from "vitest";
import { splitFlowSection, splitTodoSection } from "./minutes";

describe("splitFlowSection", () => {
  it("cuts out the topics under the flow heading", () => {
    const minutes = "# 決まったこと\n- 出す\n\n# 話の流れ\n- 00:00 計画\n- 00:14 告知の担当\n\n# メモ\n- x";
    expect(splitFlowSection(minutes)).toEqual({
      before: "# 決まったこと\n- 出す\n\n# 話の流れ",
      topics: [
        { ms: 0, time: "00:00", text: "計画", more: "" },
        { ms: 14_000, time: "00:14", text: "告知の担当", more: "" },
      ],
      after: "# メモ\n- x",
    });
  });

  it("reads long minutes, hours, bold times and ranges", () => {
    const split = splitFlowSection(
      "## Flow:\n- 75:04 Late\n- 1:02:03 Hour\n* **00:14** Bold\n- 00:11〜00:40 Range\n- **00:41-00:50**: Both",
    );
    expect(split?.topics.map((t) => [t.ms, t.time, t.text])).toEqual([
      [4_504_000, "75:04", "Late"],
      [3_723_000, "1:02:03", "Hour"],
      [14_000, "00:14", "Bold"],
      [11_000, "00:11〜00:40", "Range"],
      [41_000, "00:41-00:50", "Both"],
    ]);
    expect(split?.after).toBe("");
  });

  it("keeps the lines between topics with the topic above", () => {
    const split = splitFlowSection("**Flow**\n- 00:00 Plan\n  - Sam asked about QA.\nA note.\n\n- 00:14 Notice");
    expect(split?.topics.map((t) => t.more)).toEqual(["  - Sam asked about QA.\nA note.", ""]);
  });

  it("returns null without a heading or without a topic with a time", () => {
    expect(splitFlowSection("# 決まったこと\n- 00:00 出す")).toBeNull();
    expect(splitFlowSection("# 話の流れ\n- なし")).toBeNull();
    expect(splitFlowSection("# Flow\nNone\n- 00:00 Plan")).toBeNull();
    expect(splitFlowSection("# Flow\n# Notes")).toBeNull();
  });
});

describe("splitTodoSection", () => {
  it("cuts out the list under the to-do heading", () => {
    const minutes = "# 決まったこと\n- 金曜に出す\n\n# やること\n- 資料を送る（担当: 自分）\n\n# 話の流れ\n- 00:00 計画";
    expect(splitTodoSection(minutes)).toEqual({
      before: "# 決まったこと\n- 金曜に出す\n\n# やること",
      after: "# 話の流れ\n- 00:00 計画",
      plain: true,
    });
  });

  it("handles English, bold headings and a to-do list at the end", () => {
    expect(splitTodoSection("**Decisions**\n- Ship\n**To-dos:**\n- Draft (owner: Sam)")).toEqual({
      before: "**Decisions**\n- Ship\n**To-dos:**",
      after: "",
      plain: true,
    });
  });

  it("keeps a to-do section with lines the rows cannot show as Markdown", () => {
    const withNote = "# やること\n- Send the report\n  Include only the approved figures.\n# 話の流れ";
    expect(splitTodoSection(withNote)?.plain).toBe(false);
    expect(splitTodoSection("# やること\n- Send the report\n+ Book the room")?.plain).toBe(false);
    expect(splitTodoSection("# やること\n1. Send\n\n・Book\n  - Ask Sam")?.plain).toBe(true);
  });

  it("keeps the minutes as Markdown when a later heading is also a to-do heading", () => {
    const ja = "# やること\n- A\n# 話の流れ\n- 00:00 x\n# やること\n- B";
    expect(splitTodoSection(ja)?.plain).toBe(false);
    const en = "# やること\n- A\n# 話の流れ\n- 00:00 x\n## To-dos\n- B";
    expect(splitTodoSection(en)?.plain).toBe(false);
  });

  it("leaves minutes without a to-do heading alone", () => {
    expect(splitTodoSection("# 議題\n- 進捗\n\n# 決定事項\n- 出す")).toBeNull();
  });
});
