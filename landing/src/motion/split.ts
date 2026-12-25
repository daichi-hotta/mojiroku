import { all } from "./dom";

/**
 * Wrap every character in a span, numbered by --n, so CSS can write the text one by one.
 *
 * Screen readers get the text in one piece. Spans change where Japanese text wraps, so the lines
 * found here stay together until the window gets another width.
 */
export function split(el: HTMLElement) {
  const text = el.textContent ?? "";
  const source = el.firstChild;
  if (el.childNodes.length !== 1 || !(source instanceof Text)) return;

  const range = document.createRange();
  const shown = document.createElement("span");
  shown.setAttribute("aria-hidden", "true");

  let line: HTMLSpanElement | null = null;
  let top = 0;
  let offset = 0;
  const characters = [...text];
  characters.forEach((character, n) => {
    range.setStart(source, offset);
    range.setEnd(source, offset + character.length);
    offset += character.length;
    const box = range.getBoundingClientRect();
    if (!line || box.top - top > box.height / 2) {
      // Safari does not wrap after a space inside a line, so the place to wrap is marked.
      if (line) shown.append(document.createElement("wbr"));
      line = document.createElement("span");
      line.className = "ln";
      shown.append(line);
      top = box.top;
    }
    const span = document.createElement("span");
    span.className = n === characters.length - 1 ? "ch is-last" : "ch";
    span.style.setProperty("--n", String(n));
    span.textContent = character;
    line.append(span);
  });

  const spoken = document.createElement("span");
  spoken.className = "sr-only";
  spoken.textContent = text;
  el.replaceChildren(spoken, shown);
  el.style.setProperty("--len", String(characters.length));
}

/** Let split text wrap freely again when the window gets another width. */
export function releaseLinesOnResize() {
  let width = window.innerWidth;
  window.addEventListener("resize", () => {
    // The address bar of a phone changes only the height.
    if (window.innerWidth === width) return;
    width = window.innerWidth;
    all(".ln").forEach((line) => line.classList.remove("ln"));
  });
}
