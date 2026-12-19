import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { I18nCtx, dicts } from "@/i18n";
import { LiveTranslationPanel } from "./LiveTranslationPanel";
import type { useLiveTranslation } from "@/lib/useLiveTranslation";

const failedView = (unavailable: boolean): ReturnType<typeof useLiveTranslation> => ({
  enabled: true, historyFull: false, starting: false, rows: [], progress: null, failed: true,
  completed: vi.fn(() => []), reset: vi.fn(), unavailable, pending: 0, skipped: 0, start: vi.fn(), stop: vi.fn(), retry: vi.fn(),
});
const renderFailure = (unavailable: boolean) => renderToStaticMarkup(
  <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
    <LiveTranslationPanel translation={failedView(unavailable)} target="en" setTarget={vi.fn()} capturing />
  </I18nCtx.Provider>,
);

describe("live translation availability", () => {
  it("keeps completed translations visible after translation is turned off", () => {
    const html = renderToStaticMarkup(
      <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
        <LiveTranslationPanel translation={{ ...failedView(false), enabled: false, failed: false, rows: [
          { sourceId: 1, sourceText: "Original caption", target: "en", translation: "Completed caption",
            status: "ready", committed: true, error: null },
        ] }} target="en" setTarget={vi.fn()} capturing />
      </I18nCtx.Provider>,
    );
    expect(html).toContain("Original caption");
    expect(html).toContain("Completed caption");
    expect(html).not.toContain("They are not saved");
    expect(html).not.toContain("AI minutes");
  });

  it("collapses to a strip with a toggle (#196)", () => {
    const view = { ...failedView(false), failed: false, rows: [
      { sourceId: 1, sourceText: "Original caption", target: "en" as const, translation: "Completed caption",
        status: "ready" as const, committed: true, error: null },
    ] };
    const render = (open: boolean, translation: ReturnType<typeof useLiveTranslation> = view) => renderToStaticMarkup(
      <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
        <LiveTranslationPanel translation={translation} target="en" setTarget={vi.fn()} capturing open={open} onToggle={vi.fn()} />
      </I18nCtx.Provider>,
    );
    const closed = render(false);
    expect(closed).toContain('aria-expanded="false"');
    expect(closed).toContain('aria-label="Show live translation"');
    expect(closed).not.toContain("Completed caption");
    expect(closed).toContain('title="Waiting for live captions…"');
    expect(closed).toContain("bg-green");
    const opened = render(true);
    expect(opened).toContain('aria-expanded="true"');
    expect(opened).toContain('aria-label="Hide live translation"');
    expect(opened).toContain("Completed caption");
  });

  it("shows the translation state in the closed strip (#196)", () => {
    const render = (translation: ReturnType<typeof useLiveTranslation>) => renderToStaticMarkup(
      <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
        <LiveTranslationPanel translation={translation} target="en" setTarget={vi.fn()} capturing open={false} onToggle={vi.fn()} />
      </I18nCtx.Provider>,
    );
    const failed = render(failedView(false));
    expect(failed).toContain("Translation paused.");
    expect(failed).toContain("bg-amber");
    const off = render({ ...failedView(false), enabled: false, failed: false });
    expect(off).not.toContain('role="status"');
    const skipped = render({ ...failedView(false), failed: false, skipped: 2 });
    expect(skipped).toContain("Some older captions were skipped");
    expect(skipped).toContain("bg-amber");
  });

  it("shows the same-language warning in the closed strip", () => {
    const html = renderToStaticMarkup(
      <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
        <LiveTranslationPanel translation={{ ...failedView(false), failed: false }} target="en" setTarget={vi.fn()}
          capturing open={false} onToggle={vi.fn()} sourceLanguage="en" />
      </I18nCtx.Provider>,
    );
    expect(html).toContain("This meeting is transcribed in English");
    expect(html).toContain("bg-amber");
  });

  it("explains unsupported memory without offering a retry", () => {
    const html = renderFailure(true);
    expect(html).toContain("Live translation is unavailable on this Mac.");
    expect(html).toContain("at least 16 GB of RAM");
    expect(html).not.toContain("Retry translation");
  });
  it("warns when the meeting is transcribed in the target language", () => {
    const render = (sourceLanguage: "ja" | "en" | null) => renderToStaticMarkup(
      <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
        <LiveTranslationPanel translation={{ ...failedView(false), enabled: false, failed: false }}
          target="en" setTarget={vi.fn()} capturing sourceLanguage={sourceLanguage} />
      </I18nCtx.Provider>,
    );
    expect(render("en")).toContain("This meeting is transcribed in English");
    expect(render("ja")).not.toContain("This meeting is transcribed in");
    expect(render(null)).not.toContain("This meeting is transcribed in");
  });
  it("offers retry for recoverable failures", () => {
    const html = renderFailure(false);
    expect(html).toContain("Translation paused.");
    expect(html).toContain("Retry translation");
  });
});
