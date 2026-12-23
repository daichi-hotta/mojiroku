// Map Japanese and English versions of a page.
//
// Centralize locale paths so all links target the same page.
//
// Use JS for direct Node tests, like inline-markup.js.

/**
 * Return both localized paths and preserve trailing slashes.
 * @returns {{ ja: string, en: string }}
 */
export function localePaths(pathname) {
  const p = pathname || "/";
  const isEn = p === "/en" || p.startsWith("/en/");
  const ja = isEn ? p.replace(/^\/en(?=\/|$)/, "") || "/" : p;
  const en = isEn ? p : `/en${ja === "/" ? "/" : ja}`;
  return { ja, en };
}

/**
 * Equivalent page in the other language.
 * @param {string} pathname
 * @param {"ja" | "en"} target
 * @returns {string}
 */
export function counterpartPath(pathname, target) {
  const { ja, en } = localePaths(pathname);
  return target === "en" ? en : ja;
}
