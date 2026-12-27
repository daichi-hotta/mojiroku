// The texts are written for the Mac. On Windows they name what the user has there.
import type { Dict } from "./ja";

const WORDS: [RegExp, string][] = [
  [/API キーをキーチェーンに保存しました/g, "API キーを Windows の資格情報マネージャーに保存しました"],
  [/API key saved to your keychain/g, "API key saved to Windows Credential Manager"],
  [/\bMac\b/g, "PC"],
];

export function windowsText(text: string): string {
  return WORDS.reduce((result, [mac, windows]) => result.replace(mac, windows), text);
}

function convert(value: unknown): unknown {
  if (typeof value === "string") return windowsText(value);
  if (typeof value === "function") return (...args: unknown[]) => convert(value(...args));
  if (Array.isArray(value)) return value.map(convert);
  if (value && typeof value === "object" && Object.getPrototypeOf(value) === Object.prototype) {
    return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, convert(inner)]));
  }
  return value;
}

/** The same dictionary with the words of Windows. */
export const forWindows = (dict: Dict): Dict => convert(dict) as Dict;
