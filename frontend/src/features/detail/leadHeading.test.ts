import { describe, expect, it } from "vitest";
import { withoutLeadHeading } from "./DetailView";

describe("withoutLeadHeading", () => {
  it("drops a first heading that repeats the section name", () => {
    expect(withoutLeadHeading("## 要約\n\n- 金曜に出す", "summary")).toBe("- 金曜に出す");
    expect(withoutLeadHeading("# Summary\n- Ship Friday", "summary")).toBe("- Ship Friday");
  });
  it("keeps other headings and plain text", () => {
    expect(withoutLeadHeading("# 議題\n- リリース", "minutes")).toBe("# 議題\n- リリース");
    expect(withoutLeadHeading("- 金曜に出す", "summary")).toBe("- 金曜に出す");
  });
});
