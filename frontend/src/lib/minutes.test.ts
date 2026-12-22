import { describe, expect, it } from "vitest";
import { splitTodoSection } from "./minutes";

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
