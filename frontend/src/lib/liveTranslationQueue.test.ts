import { describe, expect, it } from "vitest";
import { LiveTranslationQueue } from "./liveTranslationQueue";

const line = (id: number, text = `caption ${id}`, committed = true) => ({ id, text, committed });
const ids = (queue: LiveTranslationQueue) => queue.waiting().map((caption) => caption.id);

describe("live translation queue", () => {
  it("does not translate an unchanged caption twice", () => {
    const queue = new LiveTranslationQueue();
    queue.update([line(1)]);
    expect(queue.waiting()).toEqual([{ id: 1, text: "caption 1" }]);
    expect(queue.finish(1, "caption 1", "translated")).toBe(true);
    queue.update([line(1)]);
    expect(queue.waiting()).toEqual([]);
    expect(queue.snapshot()[0].translation).toBe("translated");
  });

  it("rejects stale results after a draft revision", () => {
    const queue = new LiveTranslationQueue();
    queue.update([line(1, "old draft", false)]);
    queue.update([line(1, "new draft", false)]);
    expect(queue.finish(1, "old draft", "stale")).toBe(false);
    expect(queue.waiting()).toEqual([{ id: 1, text: "new draft" }]);
    expect(queue.finish(1, "new draft", "current")).toBe(true);
    expect(queue.snapshot()[0].translation).toBe("current");
  });

  it("keeps a valid translation when a draft becomes committed", () => {
    const queue = new LiveTranslationQueue();
    queue.update([line(1, "same words", false)]);
    queue.finish(1, "same words", "translation");
    queue.update([line(1, "same words", true)]);
    expect(queue.snapshot()[0]).toMatchObject({ committed: true, translation: "translation" });
    expect(queue.waiting()).toEqual([]);
  });

  it("skips no caption on the screen and begins with the newest final ones", () => {
    const queue = new LiveTranslationQueue();
    const lines = Array.from({ length: 20 }, (_, i) => line(i, `caption ${i}`, i < 18));
    queue.update(lines);
    expect(ids(queue)).toEqual([...Array.from({ length: 18 }, (_, i) => 17 - i), 19, 18]);
    queue.update(Array.from({ length: 200 }, (_, i) => line(i)));
    expect(queue.snapshot()).toHaveLength(80);
    expect(queue.waiting()).toHaveLength(80);
  });

  it("rejects oversized UTF-8 input without silently truncating", () => {
    const queue = new LiveTranslationQueue();
    queue.update([line(1, "\u{1f600}".repeat(300)), line(2, "")]);
    queue.retryErrors();
    expect(queue.waiting()).toEqual([]);
    expect(queue.snapshot()).toHaveLength(1);
    expect(queue.snapshot()[0].error).toBe("input_too_long");
  });

  it("keeps who said a line when failed work is tried again", () => {
    const queue = new LiveTranslationQueue();
    queue.update([{ ...line(3), track: "mic" }]);
    queue.finish(3, "caption 3", null);
    expect(queue.snapshot()[0]).toMatchObject({ status: "error", error: "translation_failed" });
    expect(queue.waiting()).toEqual([]);
    queue.retryErrors();
    expect(queue.snapshot()[0]).toMatchObject({ track: "mic", status: "waiting", error: null });
  });
});
