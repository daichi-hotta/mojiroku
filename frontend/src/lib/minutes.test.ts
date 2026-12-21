import { describe, expect, it } from "vitest";
import { splitTodoSection } from "./minutes";

describe("splitTodoSection", () => {
  it("cuts out the list under the to-do heading", () => {
    const minutes = "# 決まったこと\n- 金曜に出す\n\n# やること\n- 資料を送る（担当: 自分）\n\n# 話の流れ\n- 00:00 計画";
    expect(splitTodoSection(minutes)).toEqual({
      before: "# 決まったこと\n- 金曜に出す\n\n# やること",
      after: "# 話の流れ\n- 00:00 計画",
    });
  });

  it("handles English, bold headings and a to-do list at the end", () => {
    expect(splitTodoSection("**Decisions**\n- Ship\n**To-dos:**\n- Draft (owner: Sam)")).toEqual({
      before: "**Decisions**\n- Ship\n**To-dos:**",
      after: "",
    });
  });

  it("leaves minutes without a to-do heading alone", () => {
    expect(splitTodoSection("# 議題\n- 進捗\n\n# 決定事項\n- 出す")).toBeNull();
  });
});
