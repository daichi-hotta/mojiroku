import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { I18nCtx, dicts } from "@/i18n";
import { LiveTranslationPanel } from "./LiveTranslationPanel";
import type { useLiveTranslation } from "@/lib/useLiveTranslation";
import type { ModelDownload } from "@/lib/modelDownloads";

type View = ReturnType<typeof useLiveTranslation>;
const failedView = (unavailable: boolean): View => ({
  enabled: true, historyFull: false, starting: false, rows: [], progress: null, failed: true,
  completed: vi.fn(() => []), reset: vi.fn(), unavailable, start: vi.fn(), stop: vi.fn(), retry: vi.fn(), switchLanguage: vi.fn(),
});
const model = (status: ModelDownload["status"]): ModelDownload => ({
  file: "translation-Qwen3.5-9B-Q4_K_M.gguf", size_bytes: 100, downloaded_bytes: status === "ready" ? 100 : 0, status, error: null,
});
const render = (translation: View, m: ModelDownload | undefined = model("ready")) => renderToStaticMarkup(
  <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
    <LiveTranslationPanel translation={translation} target="en" setTarget={vi.fn()} capturing
      model={m} onDownload={vi.fn(async () => {})} onClose={vi.fn()} />
  </I18nCtx.Provider>,
);

describe("live translation panel", () => {
  it("keeps completed translations visible after translation is turned off", () => {
    const html = render({ ...failedView(false), enabled: false, failed: false, rows: [
      { sourceId: 1, sourceText: "Original caption", target: "en", translation: "Completed caption",
        status: "ready", committed: true, error: null },
    ] });
    expect(html).toContain("Completed caption");
    expect(html).toContain('aria-label="Hide translation"');
  });

  it("asks to download the model instead of starting a download by itself", () => {
    const html = render({ ...failedView(false), enabled: false, failed: false }, model("missing"));
    expect(html).toContain("Translation model needed");
    expect(html).toContain(">Download<");
  });

  it("explains unsupported memory without offering a retry", () => {
    const html = render(failedView(true));
    expect(html).toContain("Live translation is unavailable on this Mac.");
    expect(html).toContain("at least 16 GB of RAM");
    expect(html).not.toContain("Retry translation");
  });

  it("does not offer the model download on a Mac without enough memory", () => {
    const html = renderToStaticMarkup(
      <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
        <LiveTranslationPanel translation={{ ...failedView(false), enabled: false, failed: false }} target="en" setTarget={vi.fn()}
          capturing model={model("missing")} onDownload={vi.fn(async () => {})} onClose={vi.fn()} supported={false} />
      </I18nCtx.Provider>,
    );
    expect(html).toContain("at least 16 GB of RAM");
    expect(html).not.toContain(">Download<");
  });

  it("offers neither the download nor the memory notice while support is unknown", () => {
    const html = renderToStaticMarkup(
      <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
        <LiveTranslationPanel translation={{ ...failedView(false), enabled: false, failed: false }} target="en" setTarget={vi.fn()}
          capturing model={model("missing")} onDownload={vi.fn(async () => {})} onClose={vi.fn()} supported={null} />
      </I18nCtx.Provider>,
    );
    expect(html).not.toContain("at least 16 GB of RAM");
    expect(html).not.toContain(">Download<");
  });

  it("warns when the meeting is transcribed in the target language", () => {
    const html = (sourceLanguage: "ja" | "en" | null) => renderToStaticMarkup(
      <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
        <LiveTranslationPanel translation={{ ...failedView(false), failed: false }} target="en" setTarget={vi.fn()}
          capturing model={model("ready")} onDownload={vi.fn(async () => {})} onClose={vi.fn()} sourceLanguage={sourceLanguage} />
      </I18nCtx.Provider>,
    );
    expect(html("en")).toContain("This recording is in English");
    expect(html("ja")).not.toContain("This recording is in");
    expect(html(null)).not.toContain("This recording is in");
  });

  it("offers retry for recoverable failures", () => {
    const html = render(failedView(false));
    expect(html).toContain("Translation paused.");
    expect(html).toContain("Retry translation");
  });

  it("offers retry for one caption that failed while the others go on", () => {
    const row = { sourceId: 1, sourceText: "Original caption", target: "en" as const, translation: null, committed: true };
    const html = (error: string) => render({ ...failedView(false), failed: false, rows: [{ ...row, status: "error", error }] });
    expect(html("translation_failed")).toContain("Retry translation");
    expect(html("translation_failed")).not.toContain("Translation paused.");
    expect(html("input_too_long")).not.toContain("Retry translation");
  });
});
