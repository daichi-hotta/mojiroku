import { describe, expect, it } from "vitest";
import { addName, addTyped, linesToCommas, namesToSave, separators, suggestPeople } from "./participants";

const typed = (draft: string, names: string[] = []) => addTyped({ names, draft });
const full = Array.from({ length: 30 }, (_, i) => `P${i}`);

describe("addTyped", () => {
  it("adds one name, or several with any comma", () => {
    expect(typed(" 田中 ", ["Lee"])).toEqual({ names: ["Lee", "田中"], draft: "", problem: null });
    expect(typed("田中、鈴木, Kim，Lee").names).toEqual(["田中", "鈴木", "Kim", "Lee"]);
    expect(typed("、 ,")).toEqual({ names: [], draft: "", problem: null });
    expect(typed("\u200B佐藤\u2060").names).toEqual(["佐藤"]);
  });

  it("keeps the names that are not allowed in the field and adds the others", () => {
    expect(typed("Kim, lee@example.com, Park")).toEqual({
      names: ["Kim", "Park"],
      draft: "lee@example.com",
      problem: { kind: "email", name: "lee@example.com" },
    });
    expect(typed("a@x, Kim, b＠x").draft).toBe("a@x, b＠x");
    expect(typed("𠮷".repeat(50)).problem).toBeNull();
    expect(typed("𠮷".repeat(51)).problem?.kind).toBe("too_long");
    expect(typed("Lee, Kim", full)).toEqual({
      names: full,
      draft: "Lee, Kim",
      problem: { kind: "too_many", name: "Lee" },
    });
  });

  it("says that a repeated name is on the list, and does not keep it", () => {
    expect(typed("ＬＥＥ, Kim", ["Lee"])).toEqual({
      names: ["Lee", "Kim"],
      draft: "",
      problem: { kind: "repeated", name: "ＬＥＥ" },
    });
    expect(typed("p3", full).problem?.kind).toBe("repeated");
  });
});

describe("addName", () => {
  it("takes a name of the library with a comma as one person", () => {
    expect(addName(["Lee"], "Tanaka, Taro")).toEqual({ names: ["Lee", "Tanaka, Taro"], problem: null });
  });
});

describe("namesToSave", () => {
  it("counts the typed names, without those that Rust would refuse the whole list for", () => {
    expect(namesToSave({ names: ["Lee"], draft: "Kim" })).toEqual(["Lee", "Kim"]);
    expect(namesToSave({ names: ["Lee"], draft: "lee, kim@example.com, Park" })).toEqual(["Lee", "Park"]);
    expect(namesToSave(undefined)).toEqual([]);
  });
});

describe("pasted text", () => {
  it("gets a comma for each line break", () => {
    expect(linesToCommas("田中\r\n 鈴木\n\nKim\n")).toBe("田中, 鈴木, Kim");
    expect(separators("田中、鈴木, Kim，")).toBe(3);
  });
});

describe("suggestPeople", () => {
  it("offers people that match and are not on the list", () => {
    expect(suggestPeople({ names: [], draft: "佐" }, ["佐藤", "佐々木", "佐藤", "Alex"])).toEqual(["佐藤", "佐々木"]);
    expect(suggestPeople({ names: ["alex"], draft: "ＡＬ" }, ["Alex", "Alexa"])).toEqual(["Alexa"]);
    expect(suggestPeople({ names: [], draft: " " }, ["Alex"])).toEqual([]);
  });

  it("puts the same name first, then names that begin with the text", () => {
    const library = ["Ali", "Alice", "Charlie", "Elin", "Julia", "Li", "Lisa"];
    expect(suggestPeople({ names: [], draft: "li" }, library)).toEqual(["Li", "Lisa", "Ali", "Alice", "Charlie"]);
  });
});
