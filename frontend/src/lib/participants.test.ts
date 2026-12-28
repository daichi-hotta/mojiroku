import { describe, expect, it } from "vitest";
import {
  NO_PARTICIPANTS,
  addGuests,
  addName,
  addTyped,
  finishParticipants,
  guestsToAdd,
  linesToCommas,
  namesake,
  personKey,
  separators,
  suggestPeople,
  withGuests,
} from "./participants";

const list = (draft: string, names: string[] = [], library: string[] = []) => ({ ...NO_PARTICIPANTS, draft, names, library });
const typed = (draft: string, names?: string[], library?: string[]) => {
  const { names: added, draft: left, problem } = addTyped(list(draft, names, library));
  return { names: added, draft: left, problem };
};
const full = Array.from({ length: 30 }, (_, i) => `P${i}`);

describe("personKey", () => {
  it("is one for a name with and without a space, in any width and case", () => {
    expect(personKey("佐藤 花子")).toBe(personKey("佐藤花子"));
    expect(personKey("Ａｌｉｃｅ　Lee")).toBe(personKey("alice lee"));
    expect(personKey("佐藤 花子")).not.toBe(personKey("佐藤 花"));
  });
});

describe("namesake", () => {
  const speaker = (id: string, label: string, display_name: string | null = null) => ({ id, label, display_name });
  const find = (...others: ReturnType<typeof speaker>[]) =>
    namesake([speaker("S1", "相手1"), ...others], "S1", "佐藤 花子")?.id ?? null;

  it("is the only other speaker with the name", () => {
    expect(find(speaker("S2", "相手2", "佐藤花子"), speaker("S3", "相手3", "田中"), speaker("S4", "相手4"))).toBe("S2");
    expect(find(speaker("S2", "相手2", "田中"))).toBeNull();
    expect(find(speaker("S2", "相手2", "佐藤花子"), speaker("S3", "相手3", "佐藤花子"))).toBeNull();
  });

  it("is never the user, and the user has none", () => {
    expect(find(speaker("self", "あなた", "佐藤花子"))).toBeNull();
    expect(namesake([speaker("self", "You"), speaker("S1", "Guest 1", "Kim")], "self", "Kim")).toBeNull();
  });

  it("is in the same room only when the named speaker is too", () => {
    expect(find(speaker("S2", "同席者2", "佐藤花子"))).toBeNull();
    expect(find(speaker("S2", "In-room 2", "佐藤花子"))).toBeNull();
    expect(namesake([speaker("S1", "In-room 1"), speaker("S2", "同席者2", "Kim")], "S1", "Kim")?.id).toBe("S2");
  });
});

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

  it("writes a name as the library does", () => {
    expect(typed("ａｌｅｘ, kim", [], ["Alex", "Sam"]).names).toEqual(["Alex", "kim"]);
  });
});

describe("addName", () => {
  it("takes a name of the library with a comma as one person", () => {
    expect(addName(["Lee"], "Tanaka, Taro")).toEqual({ names: ["Lee", "Tanaka, Taro"], problem: null });
  });
});

describe("finishParticipants", () => {
  it("counts the typed names, without those that Rust would refuse the whole list for", () => {
    expect(finishParticipants(list("alex", ["Lee"], ["Alex"]))).toEqual({ names: ["Lee", "Alex"], refused: "" });
    expect(finishParticipants(list("lee, kim@example.com, Park", ["Lee"]))).toEqual({
      names: ["Lee", "Park"],
      refused: "kim@example.com",
    });
    expect(finishParticipants(undefined)).toEqual({ names: [], refused: "" });
  });
});

describe("pasted text", () => {
  it("gets a comma for each line break", () => {
    expect(linesToCommas("田中\r\n 鈴木\n\nKim\n")).toBe("田中, 鈴木, Kim");
    expect(separators("田中、鈴木, Kim，")).toBe(3);
  });
});

describe("withGuests", () => {
  it("suggests a guest before other people of the library, and keeps the library's spelling", () => {
    const library = ["Kai", "Kate", "Ken", "Kevin", "Kyle", "Lee"];
    const suggest = (draft: string, guests: string[]) => suggestPeople(list(draft, [], withGuests(library, guests)), guests.length);
    expect(suggest("k", ["Kim", "KEN"])).toEqual(["Kim", "Ken", "Kai", "Kate", "Kevin"]);
    expect(suggest("k", ["Ann Kim"])).toEqual(["Ann Kim", "Kai", "Kate", "Ken", "Kevin"]);
    expect(suggest("kai", ["Kaito"])).toEqual(["Kai", "Kaito"]);
    expect(withGuests(library)).toEqual(library);
  });
});

describe("suggestPeople", () => {
  const suggest = (draft: string, library: string[], names?: string[]) => suggestPeople(list(draft, names, library));

  it("offers people that match and can be added", () => {
    expect(suggest("佐", ["佐藤", "佐々木", "佐藤", "Alex"])).toEqual(["佐藤", "佐々木"]);
    expect(suggest("ＡＬ", ["Alex", "Alexa", "Al @ Acme"], ["alex"])).toEqual(["Alexa"]);
    expect(suggest(" ", ["Alex"])).toEqual([]);
  });

  it("puts the same name first, then names that begin with the text", () => {
    const library = ["Ali", "Alice", "Charlie", "Elin", "Julia", "Li", "Lisa"];
    expect(suggest("li", library)).toEqual(["Li", "Lisa", "Ali", "Alice", "Charlie"]);
  });
});

describe("guests (#523)", () => {
  it("offers the guests that are not on the list, compared as names are", () => {
    expect(guestsToAdd(["ｋｉｍ"], ["Kim", "Lee", " lee ", "", "x@example.com", "Park"])).toEqual(["Lee", "Park"]);
    expect(guestsToAdd([], undefined)).toEqual([]);
  });

  it("adds all guests, but stops at the limit and says so", () => {
    expect(addGuests(list("", ["Kim"]), ["Lee", "Park"])).toMatchObject({ names: ["Kim", "Lee", "Park"], problem: null });
    const got = addGuests(list("", full.slice(0, 29)), ["Lee", "Park"]);
    expect(got.names).toEqual([...full.slice(0, 29), "Lee"]);
    expect(got.problem).toEqual({ kind: "too_many", name: "Park" });
  });

  it("clears typed text that begins the name or a word of it, and keeps other text with its problem", () => {
    expect(addGuests(list("ｋｉ"), ["Kim"])).toMatchObject({ names: ["Kim"], draft: "" });
    expect(addGuests(list("ki"), ["Ann Kim"])).toMatchObject({ names: ["Ann Kim"], draft: "" });
    expect(addGuests(list("林"), ["小林"])).toMatchObject({ names: ["小林"], draft: "林" });
    expect(addGuests(list("Ken"), ["Kenji", "Lee"])).toMatchObject({ names: ["Kenji", "Lee"], draft: "Ken" });
    expect(addGuests(list("Pa"), ["Kim"])).toMatchObject({ names: ["Kim"], draft: "Pa", problem: null });
    const refused = addTyped(list("lee@example.com"));
    expect(addGuests(refused, ["Kim"])).toEqual({ ...refused, names: ["Kim"] });
    const repeated = addTyped(list("Lee", ["Lee"]));
    expect(addGuests(repeated, ["Kim"])).toMatchObject({ names: ["Lee", "Kim"], draft: "", problem: null });
  });
});
