export const all = <T extends Element = HTMLElement>(selector: string, root: ParentNode = document) => [
  ...root.querySelectorAll<T>(selector),
];

export function one<T extends Element = HTMLElement>(selector: string, root: ParentNode = document): T {
  const found = root.querySelector<T>(selector);
  if (!found) throw new Error(`The home page has no ${selector}`);
  return found;
}

export const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");
export const phone = matchMedia("(max-width: 760px)");

export const clamp = (v: number) => Math.max(0, Math.min(1, v));

/** Smoothstep from 0 to 1. */
export const smooth = (v: number) => {
  const x = clamp(v);
  return x * x * (3 - 2 * x);
};

type Step = (now: number) => void;
const steps: Step[] = [];

/** Run a step on every frame. All steps share one loop. */
export function eachFrame(step: Step) {
  steps.push(step);
  if (steps.length > 1) return;
  const loop = (now: number) => {
    steps.forEach((s) => s(now));
    requestAnimationFrame(loop);
  };
  requestAnimationFrame(loop);
}
