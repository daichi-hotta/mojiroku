import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { I18nCtx, dicts } from "@/i18n";
import { AppCtx, type AppApi } from "@/lib/app";
import type { SeriesDigest } from "@/lib/types";
import { SeriesDigestBody } from "./SeriesDigest";

const t = dicts.en;

function render(digest: SeriesDigest) {
  return renderToStaticMarkup(
    <AppCtx.Provider value={{ navigate: vi.fn(), toast: vi.fn() } as unknown as AppApi}>
      <I18nCtx.Provider value={{ lang: "en", t, setLang: vi.fn() }}>
        <SeriesDigestBody digest={digest} loadTodos={() => Promise.resolve([])} />
      </I18nCtx.Provider>
    </AppCtx.Provider>,
  );
}

const sessions = [
  { recording_id: "r3", title: "Weekly sync", created_at: "2026-12-14T12:00:00Z" },
  { recording_id: "r2", title: "Weekly sync", created_at: "2026-12-07T12:00:00Z" },
  { recording_id: "r1", title: "Weekly sync", created_at: "2026-11-30T12:00:00Z" },
];

describe("SeriesDigestBody (#428)", () => {
  it("puts decisions under the meeting they come from and leaves out a meeting without any", () => {
    const html = render({
      title: "Weekly sync",
      total: 3,
      sessions,
      decisions: [
        { recording_id: "r3", text: "Ship on Friday" },
        { recording_id: "r1", text: "Hire a designer" },
      ],
      open_items: [],
    });
    expect(html).toContain("Weekly sync");
    expect(html).toContain(t.digest.note(3));
    expect(html).not.toContain(t.digest.newest(3));
    // Newest meetings first.
    expect(html.indexOf("December 14")).toBeLessThan(html.indexOf("December 7"));
    expect(html.indexOf("December 7")).toBeLessThan(html.indexOf("November 30"));
    const decisions = html.slice(html.indexOf(t.digest.decisions));
    expect(decisions.indexOf("Ship on Friday")).toBeLessThan(decisions.indexOf("Hire a designer"));
    expect(decisions).toContain("December 14");
    expect(decisions).toContain("November 30");
    expect(decisions).not.toContain("December 7");
    expect(html).not.toContain(t.digest.noDecisions);
  });

  it("says so when no minutes have decisions", () => {
    const html = render({ title: "Weekly sync", total: 3, sessions, decisions: [], open_items: [] });
    expect(html).toContain(t.digest.noDecisions);
  });

  it("says that only the newest are shown when there are more recordings than sessions", () => {
    const html = render({ title: "Weekly sync", total: 15, sessions, decisions: [], open_items: [] });
    expect(html).toContain(t.digest.note(15));
    expect(html).toContain(t.digest.newest(3));
  });

  it("shows the loaded open to-dos at once", () => {
    const html = render({
      title: "Weekly sync",
      total: 3,
      sessions,
      decisions: [],
      open_items: [
        {
          recording_id: "r2",
          recording_title: "Weekly sync",
          recording_created_at: "2026-12-07T12:00:00Z",
          template_id: "minutes",
          index: 0,
          text: "Send the agenda",
          assignee: null,
          people: [],
          owner_is_clear: false,
          due: null,
        },
      ],
    });
    expect(html).toContain(t.digest.todos);
    expect(html).toContain("Send the agenda");
    expect(html).not.toContain(t.digest.noTodos);
  });

  it("keeps the to-do section and says so when nothing is open", () => {
    const html = render({ title: "Weekly sync", total: 3, sessions, decisions: [], open_items: [] });
    expect(html).toContain(t.digest.todos);
    expect(html).toContain(t.digest.noTodos);
  });
});
