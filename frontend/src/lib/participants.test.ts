import { describe, expect, it } from "vitest";
import { addTyped, namesToSave, suggestPeople } from "./participants";

const typed = (draft: string, names: string[] = []) => addTyped({ names, draft });

describe("addTyped", () => {
  it("adds one name, or several with any comma", () => {
    expect(typed(" 田中 ", ["Lee"])).toEqual({ names: ["Lee", "田中"], draft: "", problem: null });
    expect(typed("田中、鈴木, Kim，Lee\nPark").names).toEqual(["田中", "鈴木", "Kim", "Lee", "Park"]);
    expect(typed("、 ,")).toEqual({ names: [], draft: "", problem: null });
    expect(typed("\u200B佐藤\u2060").names).toEqual(["佐藤"]);
  });

  it("keeps a name that is not allowed in the field and says why", () => {
    expect(typed("ＬＥＥ", ["Lee"])).toEqual({ names: ["Lee"], draft: "ＬＥＥ", problem: "repeated" });
    expect(typed("Kim, lee@example.com, Park")).toEqual({
      names: ["Kim"],
      draft: "lee@example.com, Park",
      problem: "email",
    });
    expect(typed("lee＠example.com").problem).toBe("email");
    expect(typed("𠮷".repeat(50)).problem).toBeNull();
    expect(typed("𠮷".repeat(51)).problem).toBe("too_long");
    const full = Array.from({ length: 30 }, (_, i) => `P${i}`);
    expect(typed("Lee", full).problem).toBe("too_many");
    expect(typed("p3", full).problem).toBe("repeated");
  });
});

describe("namesToSave", () => {
  it("counts a typed name, but not one that Rust would refuse the whole list for", () => {
    expect(namesToSave({ names: ["Lee"], draft: "Kim" })).toEqual(["Lee", "Kim"]);
    expect(namesToSave({ names: ["Lee"], draft: "kim@example.com" })).toEqual(["Lee"]);
    expect(namesToSave(undefined)).toEqual([]);
  });
});

describe("suggestPeople", () => {
  it("offers people that match and are not on the list", () => {
    const library = ["佐藤", "佐々木", "Alex", "Alexa", "Al", "Alan", "Alma", "Ali"];
    expect(suggestPeople({ names: [], draft: "佐" }, library)).toEqual(["佐藤", "佐々木"]);
    expect(suggestPeople({ names: ["alex"], draft: "ＡＬ" }, library)).toEqual(["Alexa", "Al", "Alan", "Alma", "Ali"]);
    expect(suggestPeople({ names: [], draft: " " }, library)).toEqual([]);
  });
});
