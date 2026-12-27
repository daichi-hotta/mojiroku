import { describe, expect, it } from "vitest";
import { claudeCodeCommand } from "./claudeMcp";

describe("claudeCodeCommand", () => {
  it("leaves a plain path unquoted", () => {
    expect(claudeCodeCommand("/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp")).toBe(
      "claude mcp add mojiroku /Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp",
    );
  });

  it("quotes a path with spaces or quotes so the shell sees one argument", () => {
    expect(claudeCodeCommand("/Users/a/My Apps/mojiroku-mcp")).toBe(
      "claude mcp add mojiroku '/Users/a/My Apps/mojiroku-mcp'",
    );
    expect(claudeCodeCommand("/Users/a/it's/mojiroku-mcp")).toBe(
      "claude mcp add mojiroku '/Users/a/it'\\''s/mojiroku-mcp'",
    );
  });

  it("uses double quotes on Windows, which cmd.exe, PowerShell and Git Bash understand", () => {
    expect(claudeCodeCommand("C:\\Users\\me\\AppData\\Local\\mojiroku\\mojiroku-mcp.exe")).toBe(
      `claude mcp add mojiroku "C:\\Users\\me\\AppData\\Local\\mojiroku\\mojiroku-mcp.exe"`,
    );
    expect(claudeCodeCommand("C:\\Users\\Ann O'Neil\\mojiroku-mcp.exe")).toBe(
      `claude mcp add mojiroku "C:\\Users\\Ann O'Neil\\mojiroku-mcp.exe"`,
    );
  });
});
