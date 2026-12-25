// What happens in the picture of System Settings, and when.

/** What System Settings shows: the list of apps, the menu of its "+", and the windows after that. */
export type Scene = "empty" | "menu" | "dialog" | "sheet" | "confirm" | "done";
/** What the camera looks at. */
export type Camera = "window" | "list" | "dialog" | "sheet" | "sheet-top" | "sheet-end" | "confirm" | "done";

/** An element of the picture that is clicked. */
export type Target = "plus" | "app" | "override" | `ok-${number}` | "allow";

type Kind =
  /** Nothing moves, so that the viewer can read. */
  | "look"
  /** The pointer goes to the target, waits there, and presses. */
  | "go"
  | "aim"
  | "press"
  /** The list of the sheet goes from its start to its end. */
  | "scroll"
  /** A finger on Touch ID. */
  | "touch"
  /** The end, without a pointer. */
  | "rest";

export interface Action {
  kind: Kind;
  /** One of the four steps in words, from 0. */
  step: number;
  start: number;
  secs: number;
  scene: Scene;
  /** How many items of the sheet are confirmed. */
  confirmed: number;
  /** The list of the sheet stands at its end. */
  scrolled: boolean;
  camera: Camera;
  target?: Target;
}

export const RISKS = 5;
export const STEPS = 4;

const ACTIONS = buildActions();

function buildActions(): Action[] {
  const actions: Action[] = [];
  let now = { step: 0, scene: "empty" as Scene, confirmed: 0, scrolled: false, camera: "window" as Camera };
  let start = 0;
  const act = (kind: Kind, secs: number, target?: Target) => {
    actions.push({ ...now, kind, start, secs, target });
    start += secs;
  };
  const click = (target: Target, travel: number) => {
    act("go", travel, target);
    act("aim", 0.42, target);
    act("press", 0.16, target);
  };
  const change = (next: Partial<typeof now>) => (now = { ...now, ...next });

  act("look", 1);
  change({ camera: "list" });
  click("plus", 1);
  change({ scene: "menu" });
  act("look", 0.35);
  click("app", 0.7);

  change({ step: 1, scene: "dialog", camera: "dialog" });
  act("look", 0.8);
  click("override", 1);

  change({ step: 2, scene: "sheet", camera: "sheet" });
  act("look", 1);
  change({ camera: "sheet-top" });
  click("ok-0", 0.9);
  change({ confirmed: 1 });
  act("look", 0.3);
  change({ camera: "sheet-end" });
  act("scroll", 1.1);
  change({ scrolled: true });
  for (let item = 1; item < RISKS; item++) {
    act("go", item === 1 ? 0.6 : 0.34, `ok-${item}`);
    act("press", 0.15, `ok-${item}`);
    change({ confirmed: item + 1 });
  }

  change({ step: 3 });
  act("look", 0.4);
  click("allow", 0.8);
  change({ scene: "confirm", camera: "confirm" });
  act("touch", 1.6);
  change({ scene: "done", camera: "done" });
  act("rest", 2.4);
  return actions;
}

export const TOTAL = ACTIONS.reduce((sum, a) => sum + a.secs, 0);
export const stepStart = (step: number) => ACTIONS.find((a) => a.step === step)!.start;

/** A still picture for each step, for people who turned motion off: the pointer is where to click. */
export const stepStill = (step: number) =>
  ACTIONS.find((a) => a.step === step && a.kind === "aim" && a.target !== "plus")!.start;

export interface Moment {
  action: Action;
  /** The camera of the action before, from which this one moves on. */
  cameraBefore: Camera;
  /** How much of the action is over, and how much of its step, from 0 to 1. */
  progress: number;
  stepProgress: number;
}

export function momentAt(time: number): Moment {
  const next = ACTIONS.findIndex((a) => a.start > time);
  const index = (next === -1 ? ACTIONS.length : next) - 1;
  const action = ACTIONS[index];
  const from = stepStart(action.step);
  const to = action.step + 1 < STEPS ? stepStart(action.step + 1) : TOTAL;
  return {
    action,
    cameraBefore: ACTIONS[Math.max(0, index - 1)].camera,
    progress: Math.min(1, (time - action.start) / action.secs),
    stepProgress: Math.min(1, (time - from) / (to - from)),
  };
}
