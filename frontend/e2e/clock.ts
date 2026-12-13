// The fixed "now" of the browser E2E. The fake data is dated relative to it, and the Playwright
// runner sets the page clock to it, so dates in screenshots and "upcoming" lists stay stable.
export const E2E_NOW = Date.parse("2026-12-10T10:00:00+09:00");
