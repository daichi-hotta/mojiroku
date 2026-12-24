import { describe, expect, it } from "vitest";
import type { SummaryModelChoice } from "@/lib/tauri";
import { shownSummaryModel } from "./summaryModel";

const model = (file: string, downloaded = true): SummaryModelChoice => ({
  file,
  label: file,
  size: "5.7 GB",
  downloaded,
  tier: "large",
  exceeds_tier: false,
});
const info = { auto: model("auto.gguf"), choices: [model("9b.gguf"), model("4b.gguf", false)] };

describe("shownSummaryModel", () => {
  it("returns the chosen model", () => {
    expect(shownSummaryModel(info, "4b.gguf")?.file).toBe("4b.gguf");
  });

  it("falls back to automatic for an empty or stale choice", () => {
    expect(shownSummaryModel(info, "")?.file).toBe("auto.gguf");
    expect(shownSummaryModel(info, "gone.gguf")?.file).toBe("auto.gguf");
  });

  it("has nothing before the info arrives", () => {
    expect(shownSummaryModel(null, "9b.gguf")).toBeUndefined();
  });
});
