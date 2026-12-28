// Support only bold and inline code in policy text.
//
// Emphasize important privacy disclosures for readability.
//
// Escape HTML before applying formatting.
//
// Use plain JS for direct Node tests.

/** @type {Record<string, string>} */
const ESCAPES = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};

/**
 * @param {string} s
 * @returns {string}
 */
function escapeHtml(s) {
  return s.replace(/[&<>"']/g, (c) => ESCAPES[c]);
}

/**
 * Convert bold and code markers.
 * @param {string} source
 * @returns {string}
 */
export function inlineMarkup(source) {
  return escapeHtml(source)
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
    .replace(/`([^`]+)`/g, '<code class="rounded bg-hover px-1 py-0.5 text-[0.9em] wrap-anywhere">$1</code>');
}
