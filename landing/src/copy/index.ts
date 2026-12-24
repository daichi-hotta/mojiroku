// Japanese defines the copy structure. Check English against Copy.
import ja from "./ja";
import en from "./en";

export const locales = ["ja", "en"] as const;
export type Locale = (typeof locales)[number];
export type Copy = typeof ja;

const dict: Record<Locale, Copy> = { ja, en };

/** Resolve Astro.currentLocale safely. */
export function getCopy(locale: string | undefined): Copy {
  return dict[(locale ?? "ja") as Locale] ?? ja;
}

// Check array lengths recursively at build time.
function assertSameShape(a: unknown, b: unknown, path: string): void {
  if (Array.isArray(a) && Array.isArray(b)) {
    if (a.length !== b.length) {
      throw new Error(`Array lengths differ between locales at ${path} (ja=${a.length}, en=${b.length})`);
    }
    a.forEach((v, i) => assertSameShape(v, b[i], `${path}[${i}]`));
  } else if (a !== null && b !== null && typeof a === "object" && typeof b === "object") {
    for (const key of Object.keys(a as Record<string, unknown>)) {
      assertSameShape(
        (a as Record<string, unknown>)[key],
        (b as Record<string, unknown>)[key],
        `${path}.${key}`,
      );
    }
  }
}
assertSameShape(ja, en, "copy");
