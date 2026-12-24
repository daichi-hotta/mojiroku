// Types for e2e/feature-map.json, shared by the Playwright runner and the unit checks.
import raw from "./feature-map.json" with { type: "json" };

export type Step =
  | { click: string }
  /** Two clicks in a row, as a double-click (the second has `detail` 2). */
  | { dblclick: string }
  | { fill: string; value: string; press?: string }
  | { select: string; value: string }
  /** Keys as Playwright names them, such as "Control+Alt+KeyK", without a field that has the focus. */
  | { press: string }
  | { emit: string; payload: unknown }
  /** Wait until the IPC command has been called, e.g. so an `emit` reaches a run in flight. */
  | { called: string }
  /** Wait two animation frames, so React has rendered what the previous `emit` changed. */
  | { settle: true };

export interface Screen {
  id: string;
  /** The `ViewKind` in src/lib/app.tsx that this screen shows. */
  view: string;
  /** Page URL to load, "/" by default. Query parameters configure the fake backend. */
  url?: string;
  /** Steps from the start page to this screen. */
  open?: Step[];
  /** Why the screen cannot be opened in a release build. Such a screen has no features. */
  unreachable?: string;
}

export interface Feature {
  id: string;
  screen: string;
  action: string;
  steps: Step[];
  /** IPC commands that must reach the backend during the steps. */
  commands: string[];
  /** Arguments the last call of a listed command must include, by command (a subset match). */
  args?: Record<string, Record<string, unknown>>;
  /** IPC commands that must not be called during the steps (checked after `expect` and `absent`). */
  notCommands?: string[];
  /** Selectors that must be visible after the steps. */
  expect?: string[];
  /** Selectors that must match nothing after the steps (something was closed or removed). */
  absent?: string[];
}

export const featureMap = raw as unknown as { screens: Screen[]; features: Feature[] };
