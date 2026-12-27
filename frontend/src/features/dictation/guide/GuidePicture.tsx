// The moving picture of how to allow mojiroku in System Settings (ADR-0065).
import { useCallback, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { between, viewOf } from "./camera";
import { MacSettings } from "./MacSettings";
import { MAC_TEXTS } from "./macos";
import { momentAt, stepStart, stepStill, TOTAL } from "./timeline";

/** Where the pointer comes from at the start of a step. */
const POINTER_START = { x: 458, y: 488 };
/** The camera needs this long for its way, also when the pointer is faster. */
const CAMERA_SECS = 0.7;

const ease = (share: number) => {
  const s = Math.max(0, Math.min(1, share));
  return s < 0.5 ? 4 * s ** 3 : 1 - (2 - 2 * s) ** 3 / 2;
};

const REDUCED_MOTION = matchMedia("(prefers-reduced-motion: reduce)");
const isStill = () => REDUCED_MOTION.matches;
const onStillChange = (changed: () => void) => {
  REDUCED_MOTION.addEventListener("change", changed);
  return () => REDUCED_MOTION.removeEventListener("change", changed);
};

/** A step to go to. A new object goes there again. */
export interface Jump {
  step: number;
}

export function GuidePicture({
  macLanguage,
  app,
  closeUp = false,
  paused = false,
  jump,
  onStep,
  onProgress,
}: {
  macLanguage: "ja" | "en";
  app: string;
  closeUp?: boolean;
  paused?: boolean;
  jump: Jump;
  onStep: (step: number) => void;
  /** How much of the step is over, from 0 to 1, many times a second. */
  onProgress?: (share: number) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const camera = useRef<HTMLDivElement>(null);
  const pointer = useRef<SVGSVGElement>(null);
  const time = useRef(0);
  /** Where the pointer is, and where its present way began, in pixels of the drawn window. */
  const at = useRef(POINTER_START);
  const way = useRef({ start: -1, from: POINTER_START });
  const [shown, setShown] = useState(() => momentAt(0).action);
  const still = useSyncExternalStore(onStillChange, isStill);

  const draw = useCallback(() => {
    const [stage, drawing, arrow] = [box.current, camera.current, pointer.current];
    if (!stage || !drawing || !arrow || !stage.clientWidth) return;
    const { action, cameraBefore, progress, stepProgress } = momentAt(time.current);
    // React draws the scene. The rest of this frame needs it, so it follows once that is done.
    setShown((s) => (s.scene === action.scene && s.confirmed === action.confirmed ? s : action));
    onStep(action.step);
    onProgress?.(stepProgress);

    const { clientWidth: width, clientHeight: height } = stage;
    const moved = ease((time.current - action.start) / Math.max(action.secs, CAMERA_SECS));
    const still = isStill();
    const { x, y, scale } = between(
      viewOf(cameraBefore, closeUp, width, height),
      viewOf(action.camera, closeUp, width, height),
      still ? 1 : moved,
    );
    const left = width / 2 - x * scale;
    const top = height / 2 - y * scale;
    drawing.style.transform = `translate(${left}px, ${top}px) scale(${scale})`;

    const list = drawing.querySelector("[data-scrolls]");
    if (list) {
      const share = action.kind === "scroll" ? ease(progress) : action.scrolled ? 1 : 0;
      list.scrollTop = share * (list.scrollHeight - list.clientHeight);
    }
    if (action.kind === "touch") drawing.style.setProperty("--finger", String(Math.min(1, progress * 1.5)));

    const aimed = action.kind === "aim" || action.kind === "press";
    for (const e of drawing.querySelectorAll("[data-aimed]")) e.removeAttribute("data-aimed");
    const target = action.target && drawing.querySelector(`[data-target="${action.target}"]`);
    if (target) {
      if (aimed) target.setAttribute("data-aimed", "");
      if (action.kind === "go" && way.current.start !== action.start) {
        way.current = { start: action.start, from: at.current };
      }
      const area = target.getBoundingClientRect();
      const origin = drawing.getBoundingClientRect();
      const to = {
        x: (area.left + area.width / 2 - origin.left) / scale,
        y: (area.top + area.height / 2 - origin.top) / scale,
      };
      const { from } = way.current;
      const gone = action.kind === "go" ? ease(progress) : 1;
      at.current = { x: from.x + (to.x - from.x) * gone, y: from.y + (to.y - from.y) * gone };
    }
    const pressed = action.kind === "press" ? 1 - 0.18 * Math.sin(Math.PI * progress) : 1;
    const size = Math.max(0.8, Math.min(1.25, scale)) * pressed;
    arrow.style.transform = `translate(${left + at.current.x * scale - 4}px, ${top + at.current.y * scale - 2}px) scale(${size})`;
    arrow.style.opacity = action.kind === "touch" || action.kind === "rest" ? "0" : "1";
  }, [closeUp, onStep, onProgress]);

  useEffect(() => {
    time.current = isStill() ? stepStill(jump.step) : stepStart(jump.step);
    way.current = { start: -1, from: POINTER_START };
    at.current = POINTER_START;
    draw();
  }, [jump, draw]);

  // After a new scene, before the browser shows it.
  useLayoutEffect(draw, [shown, draw]);

  useEffect(() => {
    // The size of the box and the fonts change what is where.
    const resized = new ResizeObserver(draw);
    if (box.current) resized.observe(box.current);
    if (still) {
      // The user may turn motion off in the middle of a step.
      time.current = stepStill(momentAt(time.current).action.step);
      draw();
    }
    if (paused || still) return () => resized.disconnect();
    let last = performance.now();
    let frame = requestAnimationFrame(function next(now) {
      // A window that was hidden goes on where it was, and the first frame may have begun before `last`.
      time.current += Math.max(0, Math.min(0.1, (now - last) / 1000));
      last = now;
      if (time.current >= TOTAL) {
        time.current = 0;
        at.current = POINTER_START;
      }
      draw();
      frame = requestAnimationFrame(next);
    });
    return () => {
      resized.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [paused, still, draw]);

  return (
    <div ref={box} className="guide-picture" aria-hidden="true">
      <div ref={camera} className="guide-camera">
        <MacSettings mac={MAC_TEXTS[macLanguage]} app={app} scene={shown.scene} confirmed={shown.confirmed} />
      </div>
      <svg ref={pointer} width="26" height="32" viewBox="0 0 26 32" className="guide-pointer">
        <path d="M3 2v22l5.5-5 3.7 8.6 4-1.7-3.7-8.4H20z" fill="black" stroke="white" strokeWidth="1.8" strokeLinejoin="round" />
      </svg>
    </div>
  );
}
