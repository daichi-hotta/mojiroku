// The texts are written for the Mac. On Windows they name what the user has there.
import type { Dict } from "./ja";

export const WORDS: [RegExp, string][] = [
  [/API キーをキーチェーンに保存しました/g, "API キーを Windows の資格情報マネージャーに保存しました"],
  [/API key saved to your keychain/g, "API key saved to Windows Credential Manager"],
  // Windows asks for no permission to record its sound.
  [/許可の失効や相手\/自分のミュートを/g, "相手/自分のミュートや、音の出力先を"],
  [/check that the permission is still granted and that neither side is muted/g, "check the sound output and that neither side is muted"],
  [/ \/ Metal$/g, ""],
  [/\bMac\b/g, "PC"],
];

export function windowsText(text: string): string {
  return WORDS.reduce((result, [mac, windows]) => result.replace(mac, windows), text);
}

/** Leaves alone what the user wrote, such as a title with "Mac" in it. */
function windowsTextAround(text: string, values: unknown[]): string {
  const own = values.filter((v): v is string => typeof v === "string" && v !== "");
  const [first, ...rest] = own;
  if (first === undefined) return windowsText(text);
  return text.split(first).map((part) => windowsTextAround(part, rest)).join(first);
}

function convert(value: unknown): unknown {
  if (typeof value === "string") return windowsText(value);
  if (typeof value === "function") {
    return (...args: unknown[]) => {
      const result = value(...args);
      return typeof result === "string" ? windowsTextAround(result, args) : convert(result);
    };
  }
  if (Array.isArray(value)) return value.map(convert);
  if (value && typeof value === "object" && Object.getPrototypeOf(value) === Object.prototype) {
    return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, convert(inner)]));
  }
  return value;
}

/** The same dictionary with the words of Windows. */
export const forWindows = (dict: Dict): Dict => convert(dict) as Dict;
