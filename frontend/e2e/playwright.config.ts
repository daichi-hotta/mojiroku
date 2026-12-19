import { defineConfig, devices } from "@playwright/test";

// @ts-expect-error process is a nodejs global (no @types/node in this package)
const CI = !!process.env.CI;

// Browser E2E against the Vite build with the fake Tauri backend (Issue #172).
// `npm run e2e` builds with `--mode e2e`, serves it, and runs every feature in e2e/feature-map.json.
export default defineConfig({
  testDir: ".",
  testMatch: "*.e2e.ts",
  outputDir: "test-results",
  fullyParallel: true,
  forbidOnly: CI,
  reporter: CI ? [["list"], ["github"]] : "list",
  use: {
    baseURL: "http://localhost:4173",
    viewport: { width: 1280, height: 800 },
    locale: "en-US",
    timezoneId: "Asia/Tokyo",
    trace: "off",
    // The share menu copies to the clipboard before opening an AI chat.
    permissions: ["clipboard-read", "clipboard-write"],
  },
  projects: [
    { name: "light", use: { ...devices["Desktop Chrome"], viewport: { width: 1280, height: 800 }, colorScheme: "light" } },
    // Behaviour does not depend on the appearance, so the dark project only takes screenshots.
    {
      name: "dark",
      grep: /screenshot/,
      use: { ...devices["Desktop Chrome"], viewport: { width: 1280, height: 800 }, colorScheme: "dark" },
    },
  ],
  webServer: {
    command: "npm run e2e:serve",
    url: "http://localhost:4173",
    reuseExistingServer: !CI,
    timeout: 120_000,
  },
});
