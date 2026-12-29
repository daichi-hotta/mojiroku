// The texts are written for the Mac. On Windows they name what the user has there.
import type { Dict } from "./ja";

export const WORDS: [RegExp, string][] = [
  [/API キーをキーチェーンに保存しました/g, "API キーを Windows の資格情報マネージャーに保存しました"],
  [/API key saved to your keychain/g, "API key saved to Windows Credential Manager"],
  // Windows asks for no permission to record its sound.
  [/許可の失効や相手\/自分のミュートを/g, "相手/自分のミュートや、音の出力先を"],
  [/check that the permission is still granted and that neither side is muted/g, "check the sound output and that neither side is muted"],
  [/ \/ Metal$/g, ""],
  // The keys of dictation, and where Windows allows the microphone.
  [/⌃ か ⌥ を含む組み合わせ（例：⌃⌥ K）か、/g, "Ctrl+Alt+K のような組み合わせ（Ctrl、Alt、Shift のうち2つ以上）か、"],
  [/a combination with ⌃ or ⌥, such as ⌃⌥ K,/g, "a combination such as Ctrl+Alt+K, with two or more of Ctrl, Alt and Shift,"],
  [/⌃、⌥、⇧⌘ のどれかを含む組み合わせか、/g, "Ctrl、Alt、Shift のうち2つ以上を含む組み合わせか、"],
  [/a combination with ⌃, ⌥ or ⇧⌘,/g, "a combination with two or more of Ctrl, Alt and Shift,"],
  [/システム設定(?=の「プライバシーとセキュリティ」の「マイク」)/g, "Windows の設定"],
  [/in System Settings, under Privacy & Security > Microphone/g, "in the settings of Windows, under Privacy & security > Microphone"],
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
