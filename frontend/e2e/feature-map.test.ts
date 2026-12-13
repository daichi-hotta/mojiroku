// Static checks for the browser E2E (Issue #172). They run with `npm test`, so they need no
// browser: every command the UI can invoke has a fake handler, and the feature map names only
// real screens and commands, with every screen covered.
import { describe, expect, it } from "vitest";
import { createHandlers } from "./fake-backend";
import { featureMap } from "./featureMap";

const sources = import.meta.glob(["../src/**/*.ts", "../src/**/*.tsx", "!../src/**/*.test.ts", "!../src/**/*.test.tsx"], {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

/** Command names passed as string literals to `invoke(...)` anywhere in src/. */
function invokedCommands(): string[] {
  const names = new Set<string>();
  for (const source of Object.values(sources)) {
    for (const m of source.matchAll(/\binvoke(?:<[^>()]*>)?\(\s*["'`]([^"'`]+)["'`]/g)) {
      names.add(m[1]);
    }
  }
  return [...names].sort();
}

/** The members of `ViewKind` in src/lib/app.tsx. */
function viewKinds(): string[] {
  const source = sources["../src/lib/app.tsx"];
  const union = source?.match(/export type ViewKind =([^;]+);/);
  if (!union) throw new Error("ViewKind not found in src/lib/app.tsx");
  return [...union[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
}

const handlers = createHandlers();

describe("fake backend", () => {
  it("finds the commands in src/", () => {
    // Guards the regex: if it stopped matching, the next check would pass vacuously.
    expect(invokedCommands().length).toBeGreaterThan(40);
  });

  it("has a handler for every command the UI invokes", () => {
    const missing = invokedCommands().filter((name) => !(name in handlers));
    expect(missing, "add these to createHandlers() in e2e/fake-backend.ts").toEqual([]);
  });
});

describe("feature map", () => {
  const screens = new Map(featureMap.screens.map((s) => [s.id, s]));

  it("has unique screen and feature ids", () => {
    const ids = [...featureMap.screens.map((s) => s.id), ...featureMap.features.map((f) => f.id)];
    expect(ids.filter((id, i) => ids.indexOf(id) !== i)).toEqual([]);
  });

  it("has a screen for every view in the app", () => {
    const mapped = new Set(featureMap.screens.map((s) => s.view));
    expect(viewKinds().filter((v) => !mapped.has(v)), "add these views to e2e/feature-map.json").toEqual([]);
  });

  it("names only views that exist", () => {
    const views = new Set(viewKinds());
    expect(featureMap.screens.filter((s) => !views.has(s.view)).map((s) => s.id)).toEqual([]);
  });

  it("has at least one feature for every reachable screen", () => {
    const covered = new Set(featureMap.features.map((f) => f.screen));
    const uncovered = featureMap.screens.filter((s) => !s.unreachable && !covered.has(s.id)).map((s) => s.id);
    expect(uncovered, "add a feature for these screens").toEqual([]);
  });

  it("puts features only on reachable screens that exist", () => {
    const bad = featureMap.features.filter((f) => !screens.get(f.screen) || screens.get(f.screen)?.unreachable);
    expect(bad.map((f) => f.id)).toEqual([]);
  });

  it("expects only commands the fake backend knows", () => {
    const unknown = featureMap.features.flatMap((f) => f.commands.filter((c) => !(c in handlers)).map((c) => `${f.id}: ${c}`));
    expect(unknown).toEqual([]);
  });

  it("gives every feature an action and something to check", () => {
    const empty = featureMap.features.filter((f) => !f.action || (f.commands.length === 0 && !f.expect?.length));
    expect(empty.map((f) => f.id)).toEqual([]);
  });
});
