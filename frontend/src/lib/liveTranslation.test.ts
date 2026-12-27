import { describe, expect, it, vi } from "vitest";
import { LiveTranslationController, type TranslationProgress, type TranslatedCaption, type TranslationSession, type TranslationTransport, type TranslationView } from "./liveTranslation";
import type { WaitingCaption } from "./liveTranslationQueue";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}
async function flush() { for (let i = 0; i < 12; i++) await Promise.resolve(); }
const session = (epoch = 1): TranslationSession => ({ epoch, session_id: "meeting-a", model_bytes: 100 });
const line = (text = "source caption") => ({ id: 1, text, committed: false });
function setup(limits?: { maxRows: number; maxBytes: number }) {
  const calls: { epoch: number; captions: WaitingCaption[]; result: ReturnType<typeof deferred<TranslatedCaption[]>> }[] = [];
  const listeners = new Map<string, (payload: never) => void>();
  const unlisten = vi.fn();
  const transport: TranslationTransport = {
    begin: vi.fn(async () => session()),
    end: vi.fn(async () => {}),
    listen: vi.fn(async (event, handler) => {
      listeners.set(event, handler);
      return () => { unlisten(); listeners.delete(event); };
    }),
    translate: vi.fn((epoch, captions) => {
      const result = deferred<TranslatedCaption[]>();
      calls.push({ epoch, captions, result });
      return result.promise;
    }),
    setWaiting: vi.fn(async () => {}),
  };
  let view!: TranslationView;
  const controller = new LiveTranslationController(transport, (next) => { view = next; }, limits);
  /** The turn takes the first captions of the call, as many as there are texts. */
  const complete = (index: number, ...texts: (string | null)[]) => {
    const { captions, result } = calls[index];
    result.resolve(texts.map((text, i) => ({ id: captions[i].id, source_text: captions[i].text, text })));
  };
  const emit = (event: string, payload: TranslationProgress | TranslatedCaption) => listeners.get(event)?.(payload as never);
  return { controller, transport, calls, listeners, unlisten, complete, emit, view: () => view };
}

describe("live translation lifecycle", () => {
  it("marks only the line that failed or came back without a text that can be saved", async () => {
    for (const text of [null, "   ", "x".repeat(16_385), "\u3042".repeat(6000)]) {
      const x = setup();
      const lines = [{ ...line("one"), id: 1 }, { ...line("two"), id: 2 }];
      x.controller.update("meeting-a", lines);
      await x.controller.start("ja"); await flush();
      x.complete(0, text, "translated"); await flush();
      expect(x.view().failed).toBe(false);
      expect(x.view().rows).toMatchObject([
        { sourceText: "one", translation: "translated" },
        { sourceText: "two", translation: null, error: "translation_failed" },
      ]);
      expect(x.controller.completed().map((row) => row.source_text)).toEqual(["one"]);
      // It is not tried again and again.
      expect(x.calls).toHaveLength(1);
    }
  });

  it("shows and keeps each translation when it is done, also if the turn never ends well", async () => {
    for (const error of ["translation.timeout", "translation.cancelled"]) {
      const x = setup();
      x.controller.update("meeting-a", [{ ...line("one"), id: 1 }, { ...line("two"), id: 2 }]);
      await x.controller.start("ja"); await flush();
      x.emit("translation://caption/1", { id: 2, source_text: "two", text: "second" });
      expect(x.view().rows.map((row) => row.translation)).toEqual([null, "second"]);
      x.calls[0].result.reject(error); await flush();
      x.controller.stop();
      expect(x.controller.completed()).toEqual([{ source_id: 2, source_text: "two", target: "ja", translation: "second" }]);
    }
  });

  it("tries a caption that failed again when the user asks for it", async () => {
    const x = setup();
    x.controller.update("meeting-a", [{ ...line("one"), id: 1 }, { ...line("two"), id: 2 }]);
    await x.controller.start("ja"); await flush();
    x.complete(0, "second", null); await flush();
    expect(x.calls).toHaveLength(1);
    x.controller.retry("ja"); await flush();
    expect(x.calls[1].captions).toEqual([{ id: 1, text: "one" }]);
    x.complete(1, "first"); await flush();
    expect(x.view().rows.map((row) => row.translation)).toEqual(["first", "second"]);
  });

  it("keeps a retry that the user asks for while the turn still runs", async () => {
    const x = setup();
    x.controller.update("meeting-a", [{ ...line("one"), id: 1 }, { ...line("two"), id: 2 }]);
    await x.controller.start("ja"); await flush();
    x.emit("translation://caption/1", { id: 2, source_text: "two", text: null });
    x.controller.retry("ja"); await flush();
    expect(x.calls).toHaveLength(1);
    x.complete(0, null, "first"); await flush();
    expect(x.calls[1].captions).toEqual([{ id: 2, text: "two" }]);
    x.complete(1, "second"); await flush();
    expect(x.view().rows.map((row) => row.translation)).toEqual(["first", "second"]);
  });

  it("asks again until every caption has its translation", async () => {
    const x = setup();
    x.controller.update("meeting-a", [1, 2, 3].map((id) => ({ id, text: `line ${id}`, committed: true })));
    await x.controller.start("ja"); await flush();
    x.complete(0, "third", "second"); await flush();
    expect(x.calls[1].captions).toEqual([{ id: 1, text: "line 1" }]);
    x.complete(1, "first"); await flush();
    expect(x.calls).toHaveLength(2);
    expect(x.view().rows.map((row) => row.translation)).toEqual(["first", "second", "third"]);
  });

  it("pauses translation before its history would exceed the save budget", async () => {
    for (const limits of [{ maxRows: 1, maxBytes: 1000 }, { maxRows: 10, maxBytes: 4 }]) {
      const x = setup(limits);
      x.controller.update("meeting-a", [{ ...line("a"), committed: true }]);
      await x.controller.start("ja"); await flush();
      x.complete(0, "b"); await flush();
      x.controller.update("meeting-a", [{ id: 2, text: "cc", committed: true }]);
      await flush(); x.complete(1, "dd"); await flush();
      expect(x.view().historyFull).toBe(true);
      expect(x.view().enabled).toBe(false);
      expect(x.controller.completed()).toEqual([{ source_id: 1, source_text: "a", target: "ja", translation: "b" }]);
      x.controller.stop();
      expect(x.controller.completed()).toHaveLength(1);
      await x.controller.start("ja");
      expect(x.transport.begin).toHaveBeenCalledTimes(1);
      x.controller.reset();
      expect(x.view().historyFull).toBe(false);
    }
  });

  it("retains completed captions after disable, target change, and queue eviction", async () => {
    const x = setup();
    x.controller.update("meeting-a", [{ ...line(), committed: true }]);
    await x.controller.start("ja");
    await flush();
    x.complete(0, "completed Japanese caption");
    await flush();
    x.controller.update("meeting-a", [{ id: 90, text: "later caption", committed: true }]);
    x.controller.stop();
    expect(x.controller.completed()).toEqual([{ source_id: 1, source_text: "source caption", target: "ja", translation: "completed Japanese caption" }]);
    expect(x.view().rows[0].translation).toBe("completed Japanese caption");
    x.transport.begin = async () => session(2);
    await x.controller.start("en");
    await flush();
    x.complete(x.calls.length - 1, "completed English caption");
    await flush();
    expect(x.controller.completed()).toHaveLength(2);
    x.controller.reset();
    expect(x.controller.completed()).toEqual([]);
    expect(x.view().rows).toEqual([]);
  });

  // A meeting in Japanese, translated into English, that goes on in English: the target moves to Japanese.
  const old = { id: 1, text: "old line", committed: true, language: "ja" as const };
  const open = { id: 2, text: "open line", committed: false, language: "ja" as const };
  const fresh = { id: 3, text: "new line", committed: false, language: "en" as const };
  const epoch = (x: ReturnType<typeof setup>, n: number) => {
    x.transport.begin = async () => session(n);
    return () => x.calls.filter((c) => c.epoch === n).flatMap((c) => c.captions.map((caption) => caption.text));
  };

  it("does not translate lines from before a language switch into their own language", async () => {
    const x = setup();
    x.controller.update("meeting-a", [old]);
    await x.controller.start("en"); await flush();
    x.complete(0, "old translation"); await flush();
    x.controller.switchLanguage("en");
    const japanese = epoch(x, 2);
    await x.controller.start("ja"); await flush();
    // A window that was being decoded at the switch still ends in Japanese, after it.
    x.controller.update("meeting-a", [old, open]); await flush();
    x.controller.update("meeting-a", [old, { ...open, committed: true }, fresh]); await flush();
    expect(japanese()).toEqual(["new line"]);
    expect(x.view().rows.filter((r) => r.sourceId === 1)).toMatchObject([{ target: "en", translation: "old translation" }]);
  });

  it("keeps to that when translation is turned off and on, and when it was off at the switch", async () => {
    const x = setup();
    x.controller.update("meeting-a", [old]);
    x.controller.switchLanguage("en");
    x.controller.update("meeting-a", [old, open, fresh]);
    const japanese = epoch(x, 2);
    await x.controller.start("ja"); await flush();
    x.controller.stop();
    const again = epoch(x, 3);
    await x.controller.start("ja"); await flush();
    expect([...japanese(), ...again()]).toEqual(["new line", "new line"]);
  });

  it("still translates those lines into the other language when the user picks it", async () => {
    const x = setup();
    x.controller.update("meeting-a", [old]);
    x.controller.switchLanguage("en");
    const english = epoch(x, 2);
    await x.controller.start("en"); await flush();
    expect(english()).toEqual(["old line"]);
    x.controller.reset();
    x.controller.update("meeting-b", [{ ...old, text: "next meeting" }]);
    x.transport.begin = async () => ({ ...session(3), session_id: "meeting-b" });
    await x.controller.start("ja"); await flush();
    expect(x.calls[x.calls.length - 1].captions[0].text).toBe("next meeting");
  });

  it("reuses saved captions when translation is turned back on", async () => {
    const x = setup();
    x.controller.update("meeting-a", [line()]);
    await x.controller.start("en");
    await flush();
    x.complete(0, "saved caption");
    await flush();
    x.controller.stop();
    x.transport.begin = async () => session(2);
    await x.controller.start("en");
    await flush();
    expect(x.calls).toHaveLength(1);
    expect(x.view().rows[0].translation).toBe("saved caption");
  });

  it("does not save a late completion after Stop", async () => {
    const x = setup();
    x.controller.update("meeting-a", [line()]);
    await x.controller.start("ja");
    await flush();
    x.controller.stop();
    x.complete(0, "late result");
    await flush();
    expect(x.controller.completed()).toEqual([]);
  });

  it("ends a late begin response after the screen stopped", async () => {
    const x = setup();
    const begin = deferred<TranslationSession>();
    x.transport.begin = () => begin.promise;
    const starting = x.controller.start("en");
    x.controller.stop();
    begin.resolve(session(7));
    await starting;
    expect(x.transport.end).toHaveBeenCalledWith(7);
    expect(x.view().enabled).toBe(false);
    expect(x.calls).toHaveLength(0);
  });

  it("marks unsupported memory as unavailable and does not retry or translate", async () => {
    const x = setup();
    x.transport.begin = vi.fn(async () => { throw "translation.requires_16gb"; });
    x.controller.update("meeting-a", [line()]);
    await x.controller.start("ja");
    expect(x.view().unavailable).toBe(true);
    expect(x.view().failed).toBe(true);
    expect(x.view().starting).toBe(false);
    x.controller.retry("ja");
    await flush();
    expect(x.transport.begin).toHaveBeenCalledOnce();
    expect(x.calls).toHaveLength(0);
    expect(x.listeners.size).toBe(0);
    x.controller.stop();
    expect(x.view().unavailable).toBe(false);
  });

  it("allows retry after a generic start error", async () => {
    const x = setup();
    x.transport.begin = vi.fn(async () => { throw "translation.start_failed"; });
    await x.controller.start("en");
    expect(x.view().failed).toBe(true);
    expect(x.view().unavailable).toBe(false);
    x.transport.begin = vi.fn(async () => session());
    x.controller.retry("en");
    await flush();
    expect(x.transport.begin).toHaveBeenCalledOnce();
    expect(x.view().failed).toBe(false);
  });

  it("ignores a previous meeting snapshot", async () => {
    const x = setup();
    x.controller.update("old-meeting", [line()]);
    await x.controller.start("ja");
    await flush();
    expect(x.calls).toHaveLength(0);
    x.controller.update("meeting-a", [line()]);
    await flush();
    expect(x.calls).toHaveLength(1);
    x.complete(0, "translated");
    await flush();
    expect(x.view().rows[0].translation).toBe("translated");
  });

  it("hands over revised captions while it waits, keeps progress, and discards late text", async () => {
    const x = setup();
    x.controller.update("meeting-a", [line("old")]);
    await x.controller.start("ja");
    await flush();
    x.emit("translation://progress/1", { stage: "download", done: 50, total: 100 });
    x.controller.update("meeting-a", [line("new")]);
    expect(x.transport.setWaiting).toHaveBeenLastCalledWith(1, [{ id: 1, text: "new" }]);
    expect(x.view().progress?.done).toBe(50);
    x.complete(0, "stale text");
    await flush();
    expect(x.view().progress).toBeNull();
    expect(x.calls).toHaveLength(2);
    expect(x.calls[1].captions).toEqual([{ id: 1, text: "new" }]);
    expect(x.view().rows[0].translation).toBeNull();
    x.complete(1, "fresh text");
    await flush();
    expect(x.view().rows[0].translation).toBe("fresh text");
  });

  it("disposes old listeners and ignores old failures after target change", async () => {
    const x = setup();
    x.controller.update("meeting-a", [line()]);
    await x.controller.start("ja");
    await flush();
    const [oldProgress, oldCaption] = x.listeners.values();
    x.transport.begin = async () => session(2);
    await x.controller.start("en");
    await flush();
    expect(x.transport.end).toHaveBeenCalledWith(1);
    oldProgress({ stage: "queued", done: 0, total: null } as never);
    oldCaption({ id: 1, source_text: "source caption", text: "old target" } as never);
    expect(x.view().progress).toBeNull();
    expect(x.view().rows[0].translation).toBeNull();
    x.calls[0].result.reject("cancelled");
    await flush();
    expect(x.view().failed).toBe(false);
    x.complete(1, "new target");
    await flush();
    expect(x.view().rows[0].translation).toBe("new target");
    expect([...x.listeners.keys()]).toEqual(["translation://progress/2", "translation://caption/2"]);
  });

  it("pauses on a current failure and retries without restarting the model session", async () => {
    const x = setup();
    x.controller.update("meeting-a", [line()]);
    await x.controller.start("ja");
    await flush();
    x.calls[0].result.reject("private filesystem details");
    await flush();
    expect(x.view().failed).toBe(true);
    x.controller.update("meeting-a", [line()]);
    await flush();
    expect(x.calls).toHaveLength(1);
    x.controller.retry("ja");
    await flush();
    expect(x.calls).toHaveLength(2);
    expect(x.transport.begin).toHaveBeenCalledOnce();
    x.complete(1, "recovered");
    await flush();
    expect(x.view().failed).toBe(false);
    expect(x.view().rows[0].translation).toBe("recovered");
  });

  it("does not submit a request when disabled during listener registration", async () => {
    const x = setup();
    const registered = deferred<() => void>();
    x.transport.listen = () => registered.promise;
    x.controller.update("meeting-a", [line()]);
    const starting = x.controller.start("ja");
    await flush();
    x.controller.stop();
    registered.resolve(x.unlisten);
    await starting;
    expect(x.transport.end).toHaveBeenCalledWith(1);
    expect(x.calls).toHaveLength(0);
    expect(x.unlisten).toHaveBeenCalledTimes(2);
    expect(x.view().rows).toHaveLength(0);
  });

  it("pauses on a download failure even after the source caption changed", async () => {
    const x = setup();
    x.controller.update("meeting-a", [line("old")]);
    await x.controller.start("ja");
    await flush();
    x.controller.update("meeting-a", [line("new")]);
    x.calls[0].result.reject("download failed");
    await flush();
    expect(x.view().failed).toBe(true);
    expect(x.calls).toHaveLength(1);
    x.controller.retry("ja");
    await flush();
    expect(x.calls[1].captions[0].text).toBe("new");
  });

  it("removes its listeners immediately on stop before the process exits", async () => {
    const x = setup();
    x.controller.update("meeting-a", [line()]);
    await x.controller.start("ja");
    await flush();
    expect(x.listeners.size).toBe(2);
    x.controller.stop();
    expect(x.listeners.size).toBe(0);
    x.calls[0].result.reject("translation.cancelled");
    await flush();
    expect(x.view().failed).toBe(false);
    expect(x.unlisten).toHaveBeenCalledTimes(2);
  });

  it("shows no error when the recording ended before the screen was told", async () => {
    const x = setup();
    x.controller.update("meeting-a", [line()]);
    await x.controller.start("ja"); await flush();
    x.calls[0].result.reject("translation.cancelled"); await flush();
    expect(x.view().failed).toBe(false);
    expect(x.calls).toHaveLength(1);
  });

  it("forgets the translation of a line that is taken back, but keeps final lines", async () => {
    const x = setup();
    const final = { id: 1, text: "final", committed: true, track: "mic" as const, start_ms: 0 };
    const open = { id: 3, text: "leak", committed: false, track: "mic" as const, start_ms: 900 };
    const own = { ...open, id: 5, text: "own words" };
    x.controller.update("meeting-a", [final, open]);
    await x.controller.start("ja"); await flush();
    x.complete(0, "translated final", "translated leak"); await flush();
    expect(x.controller.completed()).toHaveLength(2);
    // The user's own words take the ID of the leak and are not translated yet.
    x.controller.update("meeting-a", [final, open, own]);
    x.controller.update("meeting-a", [final, { ...own, id: open.id }]);
    expect(x.controller.completed().map((row) => row.source_text)).toEqual(["final"]);
    // The screen shows only the last lines, so a final one may be missing too.
    x.controller.update("meeting-a", []);
    expect(x.view().rows.map((row) => row.sourceText)).toEqual(["final"]);
    expect(x.controller.completed().map((row) => row.source_text)).toEqual(["final"]);
  });

  it("orders lines by when they were said and keeps their side", async () => {
    const x = setup();
    // The user began first, but the caption of the other track was numbered first.
    const other = { id: 2, text: "other", committed: true, track: "system" as const, start_ms: 2000 };
    const own = { id: 5, text: "own", committed: true, track: "mic" as const, start_ms: 500 };
    x.controller.update("meeting-a", [other]);
    await x.controller.start("ja"); await flush();
    x.complete(0, "translated other"); await flush();
    x.controller.update("meeting-a", [own, other]);
    await flush(); x.complete(1, "translated own"); await flush();
    const sides = () => x.view().rows.map((row) => [row.sourceId, row.track]);
    expect(sides()).toEqual([[5, "mic"], [2, "system"]]);
    // Also for the rows kept after translation is turned off, and for the saved ones.
    x.controller.stop();
    expect(sides()).toEqual([[5, "mic"], [2, "system"]]);
    expect(x.controller.completed().map((row) => row.source_id)).toEqual([5, 2]);
  });
});
