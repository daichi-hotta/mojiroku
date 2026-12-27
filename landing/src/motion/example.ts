// The example: the transcript is written line by line, then a thread runs from a line to each point
// of the minutes that came from it. Hovering a point lights up its line.
import { all, eachFrame, one, phone, reducedMotion, smooth } from "./dom";
import { split } from "./split";

/** Time for the thread to reach its point. */
const DRAW_MS = 1100;
const NEXT_MS = 2600;
/** The writing of the first round takes this long. */
const WRITING_MS = 4300;

export interface Example {
  /** Hide the example before it comes into view, so it can be written. */
  hide: () => void;
}

export function startExample(): Example {
  const example = one("[data-example]");
  const wire = one<SVGSVGElement>("[data-wire]", example);
  const path = one<SVGPathElement>("path", wire);
  const dot = one<SVGCircleElement>("circle", wire);
  const arrow = one<SVGSVGElement>("[data-arrow]", example);
  const lines = all("[data-line-of]", example);
  const points = all("[data-from]", example);
  const lineOf = (n: string) => lines.find((line) => line.dataset.lineOf === n);
  const writing = all("[data-line-of] .ex-mark", example);

  let hovering = false;
  const light = (n: string | null) => {
    for (const line of lines) line.classList.toggle("is-lit", line.dataset.lineOf === n);
    for (const point of points) point.classList.toggle("is-lit", point.dataset.from === n);
  };

  let run: { point: HTMLElement; start: number; length: number } | null = null;
  const clearWire = () => {
    run = null;
    wire.classList.remove("is-on");
  };
  const drawWire = (point: HTMLElement, line: HTMLElement) => {
    const origin = example.getBoundingClientRect();
    const place = (el: Element) => {
      const box = el.getBoundingClientRect();
      return { left: box.left - origin.left, right: box.right - origin.left, y: box.top + box.height / 2 - origin.top };
    };
    const from = place(one(".ex-mark", line));
    const middle = place(arrow);
    const to = place(point);
    const start = from.right + 10;
    const end = to.left - 12;
    const bend1 = (middle.left - start) / 2;
    const bend2 = (end - middle.right) / 2;
    path.setAttribute(
      "d",
      `M${start} ${from.y}C${start + bend1} ${from.y} ${middle.left - bend1} ${middle.y} ${middle.left} ${middle.y}` +
        `L${middle.right} ${middle.y}C${middle.right + bend2} ${middle.y} ${end - bend2} ${to.y} ${end} ${to.y}`,
    );
    path.style.strokeDashoffset = "1";
    run = { point, start: 0, length: path.getTotalLength() };
  };

  for (const point of points) {
    point.addEventListener("pointerenter", () => {
      hovering = true;
      clearWire();
      light(point.dataset.from ?? null);
    });
    point.addEventListener("pointerleave", () => {
      hovering = false;
      light(null);
    });
  }
  if (reducedMotion.matches) return { hide: () => {} };

  eachFrame((now) => {
    if (!run) return;
    if (!run.start) {
      run.start = now;
      wire.classList.add("is-on");
    }
    const progress = smooth((now - run.start) / DRAW_MS);
    const tip = path.getPointAtLength(run.length * progress);
    path.style.strokeDashoffset = String(1 - progress);
    dot.setAttribute("cx", String(tip.x));
    dot.setAttribute("cy", String(tip.y));
    dot.style.opacity = progress < 1 ? "1" : "0";
    if (progress === 1) {
      run.point.classList.add("is-lit");
      run = null;
    }
  });

  // Each time the example comes into view, its points are shown one after the other.
  let round = 0;
  new IntersectionObserver(
    (entries) => {
      const mine = ++round;
      const later = (step: () => void, ms: number) =>
        setTimeout(() => {
          if (mine === round && !hovering) step();
        }, ms);
      if (!entries[entries.length - 1].isIntersecting) {
        clearWire();
        light(null);
        return;
      }
      const first = example.classList.contains("is-low");
      if (first) {
        example.classList.remove("is-low");
        writing.forEach((text) => text.classList.replace("is-wait", "is-typed"));
      }
      const begin = first ? WRITING_MS : 500;
      points.forEach((point, i) => {
        const line = lineOf(point.dataset.from ?? "");
        if (!line) return;
        later(() => {
          light(null);
          line.classList.add("is-lit");
          if (phone.matches) later(() => point.classList.add("is-lit"), 500);
          else drawWire(point, line);
        }, begin + i * NEXT_MS);
      });
      later(() => {
        clearWire();
        light(null);
      }, begin + points.length * NEXT_MS);
    },
    // A share of the example would never be reached in a window that is much lower than it.
    { rootMargin: "0px 0px -22% 0px" },
  ).observe(example);

  return {
    hide() {
      example.classList.add("is-low");
      writing.forEach((text, i) => {
        split(text);
        text.style.setProperty("--pace", document.documentElement.lang === "en" ? "10ms" : "20ms");
        text.style.setProperty("--at", `${i * 640 + 150}ms`);
        text.classList.add("typed", "is-wait");
      });
    },
  };
}
