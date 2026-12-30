// Typed UI translations without extra dependencies.
import { createContext, useContext } from "react";
import ja, { type Dict } from "./ja";
import en from "./en";
import { forWindows } from "./windows";
import { isWindows } from "@/lib/platform";

export type Locale = "ja" | "en";

export const dicts: Record<Locale, Dict> = isWindows ? { ja: forWindows(ja), en: forWindows(en) } : { ja, en };

/** Choose the initial locale from the webview. */
export function detectLocale(): Locale {
  return (navigator.language ?? "").toLowerCase().startsWith("ja") ? "ja" : "en";
}

/** Resolve the saved language. */
export function resolveLocale(value: string): Locale {
  return value === "en" ? "en" : value === "ja" ? "ja" : detectLocale();
}

/**
 * Translate structured Rust error keys.
 */
export function translateError(e: unknown, t: Dict): string {
  const raw = String(e);
  const idx = raw.indexOf(": ");
  const key = idx === -1 ? raw : raw.slice(0, idx);
  const detail = idx === -1 ? "" : raw.slice(idx + 2);
  const msg = (t.errors as Record<string, string>)[key];
  if (!msg) return raw; // Return unkeyed errors unchanged.
  if (!detail) return msg;
  return `${msg} (${translateError(detail, t)})`;
}

export interface I18nApi {
  lang: Locale;
  t: Dict;
  /** Switch and persist the UI language. Resolves after the save, also when it failed. */
  setLang: (lang: Locale) => Promise<void>;
}

export const I18nCtx = createContext<I18nApi | null>(null);

export function useI18n(): I18nApi {
  const ctx = useContext(I18nCtx);
  if (!ctx) throw new Error("useI18n must be used within <I18nCtx.Provider>");
  return ctx;
}
