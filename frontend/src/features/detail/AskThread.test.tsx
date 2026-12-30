import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { I18nCtx, dicts } from "@/i18n";
import type { AskEntry } from "@/lib/asks";
import type { AskAnswer, Progress } from "@/lib/types";
import { AskThread } from "./AskThread";

const t = dicts.en;
const play = () => () => {};
const noPlay = () => undefined;

function render(
  entries: AskEntry[],
  { progress = null, onSeek = play }: { progress?: Progress | null; onSeek?: (ms: number) => (() => void) | undefined } = {},
) {
  return renderToStaticMarkup(
    <I18nCtx.Provider value={{ lang: "en", t, setLang: vi.fn() }}>
      <AskThread entries={entries} progress={progress} about={{ recordingId: "rec-1", onSeek }} />
    </I18nCtx.Provider>,
  );
}

const answered = (answer: Partial<AskAnswer>): AskEntry => ({
  id: 1,
  question: "What was decided?",
  state: "answered",
  answer: { text: "Ship it.\nOn Friday.", sources: [], found: true, omitted: null, ...answer },
});

const source = { start_ms: 62_000, speaker: "Sato", text: "Let's ship on Friday." };

describe("AskThread", () => {
  it("announces new entries politely", () => {
    expect(render([])).toContain('aria-live="polite"');
  });

  it("shows the question and the working text while running", () => {
    const html = render([{ id: 1, question: "What was decided?", state: "running" }]);
    expect(html).toContain("What was decided?");
    expect(html).toContain(t.detail.ask.working);
  });

  it("shows the queued and download stages with the texts of the template dialog", () => {
    const running: AskEntry[] = [{ id: 1, question: "q", state: "running" }];
    expect(render(running, { progress: { stage: "queued", done: 0, total: null } })).toContain(
      t.detail.templateModal.progressQueued,
    );
    expect(render(running, { progress: { stage: "download_llm", done: 1, total: 4 } })).toContain(
      t.detail.templateModal.progressDownload(25),
    );
    expect(render(running, { progress: { stage: "ask", done: 0, total: null } })).toContain(t.detail.ask.working);
  });

  it("shows a percentage only for a download of known size, and never above 100", () => {
    const running: AskEntry[] = [{ id: 1, question: "q", state: "running" }];
    const unknown = render(running, { progress: { stage: "download_llm", done: 5, total: null } });
    expect(unknown).toContain(`<span aria-hidden="true">${t.detail.ask.working}</span>`);
    expect(unknown).not.toContain(t.detail.templateModal.progressDownload(0));
    expect(render(running, { progress: { stage: "download_llm", done: 9, total: 4 } })).toContain(
      t.detail.templateModal.progressDownload(100),
    );
  });

  it("hides the changing stage from screen readers and gives them the working text instead", () => {
    const html = render([{ id: 1, question: "q", state: "running" }], {
      progress: { stage: "download_llm", done: 1, total: 4 },
    });
    expect(html).toContain(`<span aria-hidden="true">${t.detail.templateModal.progressDownload(25)}</span>`);
    expect(html).toContain(`<span class="sr-only">${t.detail.ask.working}</span>`);
  });

  it("shows an answer with its line breaks and its sources", () => {
    const html = render([answered({ sources: [source] })]);
    expect(html).toContain("whitespace-pre-wrap");
    expect(html).toContain("Ship it.\nOn Friday.");
    expect(html).toContain(t.detail.ask.sources);
    expect(html).toContain("01:02");
    expect(html).toContain("Sato");
    expect(html).toContain("Let&#x27;s ship on Friday.");
    expect(html).not.toContain(t.detail.ask.noSource);
  });

  it("makes a source a button that reads as its time, speaker and line when it can be played", () => {
    const html = render([answered({ sources: [source] })]);
    expect(html).toContain("<button");
    expect(html).toContain('aria-label="01:02 Sato Let&#x27;s ship on Friday."');
  });

  it("shows a source as plain text when it cannot be played", () => {
    const html = render([answered({ sources: [{ ...source, speaker: null }] })], { onSeek: noPlay });
    expect(html).not.toContain("<button");
    expect(html).toContain("Let&#x27;s ship on Friday.");
    expect(html).not.toContain("Sato");
  });

  it("warns about a found answer without a source, but not about one that found nothing", () => {
    expect(render([answered({ found: true })])).toContain(t.detail.ask.noSource);
    expect(render([answered({ found: false })])).not.toContain(t.detail.ask.noSource);
  });

  it("names the part it did not read, also when nothing was found", () => {
    const omitted = { start_ms: 600_000, end_ms: 1_200_000 };
    const text = t.detail.ask.omitted("10:00", "20:00");
    expect(render([answered({ omitted })])).toContain(text);
    expect(render([answered({ omitted, found: false })])).toContain(text);
  });

  it("shows a failure through translateError", () => {
    const html = render([{ id: 1, question: "q", state: "failed", error: "error.summarize.sidecar_failed" }]);
    expect(html).toContain(t.errors["error.summarize.sidecar_failed"]);
    expect(html).not.toContain("error.summarize.sidecar_failed");
  });
});
