// The voice above the footer: rows of dots like the app's dictation display. They run while in view
// and rise under the pointer.
import { clamp, eachFrame, one, reducedMotion, smooth } from "./dom";

const ROWS = 11;
/** Seconds between two columns of dots. */
const STEP = 0.075;
/** A moment of the voice with a clear shape, for the still picture. */
const STILL = 41.2;

/** Loudness of a made-up voice at a moment, 0 to 1. */
function level(t: number) {
  const phrase = smooth((Math.sin(t * 2.35 + 0.2) + 0.62) * 2.2);
  const syllable = Math.pow(Math.max(0, Math.sin(t * 19 + Math.sin(t * 3.1) * 1.6) * 0.5 + 0.5), 1.4);
  return phrase * (0.22 + 0.78 * syllable) * (0.78 + 0.22 * Math.sin(t * 5.3));
}

/** The same number between 0 and 1 for the same dot. */
function noise(dot: number, seed: number) {
  const v = Math.sin(dot * 12.9898 + seed * 78.233) * 43758.5453;
  return v - Math.floor(v);
}

const bell = (distance: number, width: number) => Math.exp(-Math.pow(distance, 2) / width);

export function startVoice() {
  const canvas = one<HTMLCanvasElement>("[data-voice]");
  const section = canvas.closest("section");
  const context = canvas.getContext("2d");
  if (!context || !section) return;
  const pointer = { x: 0, strength: 0, target: 0 };

  const draw = (seconds: number) => {
    const width = canvas.clientWidth;
    const height = canvas.clientHeight;
    if (!width) return;
    const scale = Math.min(2, window.devicePixelRatio || 1);
    if (canvas.width !== Math.round(width * scale) || canvas.height !== Math.round(height * scale)) {
      canvas.width = Math.round(width * scale);
      canvas.height = Math.round(height * scale);
    }
    context.setTransform(scale, 0, 0, scale, 0, 0);
    context.clearRect(0, 0, width, height);

    const narrow = width < 700;
    const pitch = narrow ? 9 : 13;
    const edge = width * (narrow ? 0.94 : 0.88);
    const columns = Math.ceil(edge / pitch / 0.78) + 6;
    const now = seconds / STEP;
    const newest = Math.floor(now);
    for (let row = ROWS - 1; row >= 0; row--) {
      const far = row / (ROWS - 1);
      for (let column = 0; column < columns; column++) {
        const n = newest - column;
        const flat = edge - (column + (now % 1)) * pitch;
        const x = width / 2 + (flat - width / 2) * (1 - far * 0.2);
        if (x < -8 || x > width + 8) continue;

        // Two bands of the voice wander over the rows, like formants.
        const t = n * STEP;
        const dot = (((n % 997) + 997) % 997) * 9 + row;
        const low = 1.7 + Math.sin(t * 2.9) * 1.1;
        const high = 6.3 + Math.sin(t * 2.1 + 1) * 2.3;
        const bands = bell(row - low, 2) + 0.8 * bell(row - high, 1.6) + 0.14 * noise(dot, 1);
        const heard = clamp(bands * (0.25 + level(t) * 0.95));
        const lifted = pointer.strength * bell((x - pointer.x) / 110, 1) * (0.35 + 0.4 * noise(dot, 2));
        const energy = Math.min(1, heard + lifted);

        const y = height - 22 - far * height * 0.36 - energy * height * 0.4 * (1 - far * 0.35);
        context.globalAlpha = clamp((0.2 + 0.85 * energy) * (1 - 0.4 * far));
        // --color-highlight for the live edge, --color-on-accent for the rest.
        context.fillStyle = column === 0 && energy > 0.05 ? "#cf7d4c" : "#f7f3ed";
        context.beginPath();
        context.arc(x, y, (1.3 + 1.5 * energy) * (1 - 0.3 * far), 0, 7);
        context.fill();
      }
    }
    context.globalAlpha = 1;
  };

  draw(STILL);
  if (reducedMotion.matches) {
    window.addEventListener("resize", () => draw(STILL));
    return;
  }

  section.addEventListener("pointermove", (event) => {
    pointer.x = event.clientX - canvas.getBoundingClientRect().left;
    pointer.target = 1;
  });
  section.addEventListener("pointerleave", () => {
    pointer.target = 0;
  });
  let inView = false;
  let last = 0;
  new IntersectionObserver((entries) => {
    inView = entries[entries.length - 1].isIntersecting;
  }).observe(canvas);
  eachFrame((now) => {
    if (!inView || now - last < 30) return;
    last = now;
    pointer.strength += (pointer.target - pointer.strength) * 0.12;
    draw(40 + now / 1000);
  });
}
