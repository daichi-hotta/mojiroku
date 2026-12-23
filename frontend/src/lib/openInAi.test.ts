// Test sending content to AI tools.
//
// Keep meeting content out of URLs.
import { beforeEach, describe, expect, it, vi } from "vitest";

const opened: string[] = [];
const copied: string[] = [];

vi.mock("@tauri-apps/plugin-opener", () => ({
  openUrl: async (url: string) => {
    opened.push(url);
  },
}));

// Mock navigator.clipboard for copyText.
Object.defineProperty(globalThis, "navigator", {
  value: { clipboard: { writeText: async (t: string) => void copied.push(t) } },
  configurable: true,
  writable: true,
});

const { openInAi, AI_CHAT_URL } = await import("./share");

const SECRET = "社外秘の発言そのもの";

describe("openInAi", () => {
  beforeEach(() => {
    opened.length = 0;
    copied.length = 0;
  });

  it.each(["chatgpt", "claude"] as const)("%s: 開く URL にクエリを付けない", async (p) => {
    await openInAi(p, `短いプロンプト ${SECRET}`);
    expect(opened).toEqual([AI_CHAT_URL[p]]);
    expect(opened[0]).not.toContain("?");
  });

  it("keeps even short prompts out of the URL", async () => {
    await openInAi("chatgpt", `${SECRET}`); // Well under 1,500 characters.
    expect(opened[0]).not.toContain(SECRET);
    expect(opened[0]).not.toContain(encodeURIComponent(SECRET));
  });

  it("opens the same URL for long prompts", async () => {
    await openInAi("claude", "あ".repeat(5000));
    expect(opened).toEqual([AI_CHAT_URL.claude]);
  });

  it("always copies the prompt to the clipboard", async () => {
    await openInAi("chatgpt", SECRET);
    expect(copied).toEqual([SECRET]);
  });
});
