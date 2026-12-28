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

/**
 * Tauri API bindings imported in src/ and the IPC commands they send. The plugin packages call
 * `invoke` themselves, so the literal scan above cannot see these. A binding missing from this
 * table fails the test below, so a new plugin call cannot skip the fake backend.
 */
const BINDINGS: Record<string, Record<string, string[]>> = {
  "@tauri-apps/api/core": { invoke: [], convertFileSrc: [] },
  "@tauri-apps/api/event": { listen: [] }, // mockIPC's shouldMockEvents handles plugin:event|*
  "@tauri-apps/api/webview": { getCurrentWebview: [] }, // drag-and-drop listens to events only
  "@tauri-apps/api/app": { getVersion: ["plugin:app|version"] },
  "@tauri-apps/plugin-dialog": { open: ["plugin:dialog|open"] },
  "@tauri-apps/plugin-opener": { openUrl: ["plugin:opener|open_url"] },
  "@tauri-apps/plugin-os": { arch: [], platform: [], version: [] }, // read from __TAURI_OS_PLUGIN_INTERNALS__
  "@tauri-apps/plugin-process": { relaunch: ["plugin:process|restart"] },
  "@tauri-apps/plugin-updater": { check: ["plugin:updater|check"], Update: [] },
};
/** Methods on objects a plugin returns, matched by name in src/. */
const METHODS: Record<string, string[]> = {
  downloadAndInstall: ["plugin:updater|download_and_install"],
};

/** `module: name` for every value or type imported from a Tauri package in src/. */
function importedBindings(): string[] {
  const found = new Set<string>();
  for (const source of Object.values(sources)) {
    for (const m of source.matchAll(/import\s+(?:type\s+)?\{([^}]*)\}\s+from\s+"(@tauri-apps\/[^"]+)"/g)) {
      for (const part of m[1].split(",")) {
        const name = part.trim().replace(/^type\s+/, "").split(/\s+as\s+/)[0];
        if (name) found.add(`${m[2]}: ${name}`);
      }
    }
  }
  return [...found].sort();
}

const handlers = createHandlers();

describe("fake backend", () => {
  it("finds the commands in src/", () => {
    // Guards the regex: if it stopped matching, the next check would pass vacuously.
    expect(invokedCommands().length).toBeGreaterThan(40);
  });

  it("knows the IPC commands of every Tauri API the UI imports", () => {
    const unknown = importedBindings().filter((b) => {
      const [module, name] = b.split(": ");
      return !BINDINGS[module]?.[name];
    });
    expect(unknown, "add these to BINDINGS with the commands they send").toEqual([]);
  });

  it("has a handler for every plugin command the UI sends", () => {
    const used = Object.values(sources).join("\n");
    const commands = [
      ...Object.values(BINDINGS).flatMap((names) => Object.values(names).flat()),
      ...Object.entries(METHODS)
        .filter(([method]) => new RegExp(`\\.${method}\\(`).test(used))
        .flatMap(([, cmds]) => cmds),
    ];
    expect(commands.filter((c) => !(c in handlers))).toEqual([]);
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

  it("checks arguments only of commands the feature expects", () => {
    const bad = featureMap.features.flatMap((f) =>
      Object.keys(f.args ?? {}).filter((c) => !f.commands.includes(c)).map((c) => `${f.id}: ${c}`),
    );
    expect(bad).toEqual([]);
  });

  it("gives every feature an action and something to check", () => {
    const empty = featureMap.features.filter((f) => !f.action || (f.commands.length === 0 && !f.expect?.length && !f.absent?.length));
    expect(empty.map((f) => f.id)).toEqual([]);
  });
});
