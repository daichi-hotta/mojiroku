import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { editorKey, markMatches } from "@/components/composite";
import { I18nCtx, dicts } from "@/i18n";
import { AudioPlayer, nextRate, PLAYBACK_RATES } from "./AudioPlayer";

describe("nextRate (#111)", () => {
  it("cycles through the speeds and wraps", () => {
    expect(PLAYBACK_RATES.map((r) => nextRate(r))).toEqual([1.25, 1.5, 2, 1]);
  });
  it("falls back to the first speed from an unknown value", () => {
    expect(nextRate(3)).toBe(1);
  });
});

describe("AudioPlayer", () => {
  const html = (blocked: boolean) =>
    renderToStaticMarkup(
      <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: async () => {} }}>
        <AudioPlayer src="a.wav" fallbackDurationMs={1000} blocked={blocked} />
      </I18nCtx.Provider>,
    );
  it("cannot play while a recording would take in the sound, and says why", () => {
    expect(html(false)).not.toContain("disabled=");
    expect(html(true)).toContain('disabled=""');
    expect(html(true)).toContain(dicts.en.detail.audio.blocked);
  });
});

describe("editorKey (#308)", () => {
  it("saves on Enter and cancels on Esc, but not while an IME conversion uses the key", () => {
    expect(editorKey({ key: "Enter", isComposing: false, keyCode: 13 })).toBe("save");
    expect(editorKey({ key: "Enter", isComposing: true, keyCode: 13 })).toBeNull();
    expect(editorKey({ key: "Enter", isComposing: false, keyCode: 229 })).toBeNull();
    expect(editorKey({ key: "Escape", isComposing: false, keyCode: 27 })).toBe("cancel");
    expect(editorKey({ key: "Escape", isComposing: true, keyCode: 229 })).toBeNull();
  });
});

describe("markMatches (#111)", () => {
  const html = (text: string, q: string) => renderToStaticMarkup(<p>{markMatches(text, q)}</p>);
  it("marks every match, ignoring case", () => {
    expect(html("Test the test", "test")).toBe("<p><mark class=\"rounded-sm bg-amber/30 px-px text-ink\">Test</mark> the <mark class=\"rounded-sm bg-amber/30 px-px text-ink\">test</mark></p>");
  });
  it("leaves text alone for an empty query", () => {
    expect(html("リリース範囲", "  ")).toBe("<p>リリース範囲</p>");
  });
  it("works for Japanese", () => {
    expect(html("今週のリリース範囲", "リリース")).toContain("<mark");
  });
});
