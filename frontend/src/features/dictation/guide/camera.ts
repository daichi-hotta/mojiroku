// Where the camera of the guide looks. The sizes are those in guide.css.
import type { Camera } from "./timeline";

/** The middle of the picture in pixels of the drawn window, and how much larger it appears. */
export interface View {
  x: number;
  y: number;
  scale: number;
}

const WINDOW = { x: 369, y: 312, width: 738, height: 625 };
const APPS = { x: 485, y: 184 };
const DIALOG = { x: 369, y: 312, width: 540, height: 337 };
const SHEET = { x: 369, top: 52, bottom: 763, width: 540 };
const CONFIRM = { x: 369, y: 296, width: 259, height: 304 };

/** `closeUp` is for a small picture, which shows less around the thing to click. */
export function viewOf(camera: Camera, closeUp: boolean, width: number, height: number): View {
  const fit = (x: number, y: number, w: number, h: number) => ({
    x,
    y,
    scale: Math.min(width / w, height / h, 2.2),
  });
  /** A part of the sheet as wide as the picture. */
  const part = (middle: (half: number) => number) => {
    const scale = width / (closeUp ? 556 : 700);
    return { x: SHEET.x, y: middle(height / scale / 2), scale };
  };
  switch (camera) {
    case "window":
      return closeUp ? viewOf("list", closeUp, width, height) : fit(WINDOW.x, WINDOW.y, WINDOW.width + 48, WINDOW.height + 44);
    case "list":
      return closeUp ? fit(APPS.x - 48, APPS.y + 15, 392, 276) : fit(APPS.x, APPS.y + 14, 540, 330);
    case "done":
      return closeUp ? fit(APPS.x - 40, APPS.y, 392, 200) : fit(APPS.x, APPS.y + 14, 540, 330);
    case "dialog":
      return fit(DIALOG.x, DIALOG.y, DIALOG.width + (closeUp ? 16 : 120), DIALOG.height + 46);
    case "sheet":
      return closeUp
        ? part((half) => SHEET.top - 10 + half)
        : fit(SHEET.x, (SHEET.top + SHEET.bottom) / 2, SHEET.width + 40, SHEET.bottom - SHEET.top + 28);
    case "sheet-top":
      return part((half) => SHEET.top + (closeUp ? 54 : 84) + half);
    case "sheet-end":
      return part((half) => SHEET.bottom + 12 - half);
    case "confirm":
      return fit(CONFIRM.x, CONFIRM.y, CONFIRM.width + 60, CONFIRM.height + (closeUp ? 24 : 60));
  }
}

/** On the way from one view to the next. The scale grows evenly to the eye. */
export const between = (from: View, to: View, share: number): View => ({
  x: from.x + (to.x - from.x) * share,
  y: from.y + (to.y - from.y) * share,
  scale: from.scale * (to.scale / from.scale) ** share,
});
