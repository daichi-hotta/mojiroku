// Movement tied to the scroll position.
//
// Nothing is hidden before the first scroll, and then only what is still below the window. The page
// is complete for readers without scripts and for search engines.
import { all, clamp, eachFrame, one, phone, smooth } from "./dom";
import type { Example } from "./example";
import { split } from "./split";

interface Mover {
  /** Measured on every frame. It must not move itself. */
  box: HTMLElement;
  where: (box: DOMRect) => number;
  apply: (progress: number) => void;
  value: number | null;
}

/** 0 when the box enters at the bottom of the window, 1 when it has left at the top. */
const passed = (box: DOMRect) => (window.innerHeight - box.top) / (window.innerHeight + box.height);
/** For boxes at the top of the page: 0 before the first scroll, 1 when the box has left. */
const left = (box: DOMRect) => window.scrollY / (box.bottom + window.scrollY);

export function startScroll(example: Example) {
  const movers: Mover[] = [];
  const move = (box: HTMLElement, apply: Mover["apply"], where: Mover["where"] = passed) =>
    movers.push({ box, apply, where, value: null });

  const frame = one("[data-grow]");
  const grow = (progress: number) => {
    frame.style.transform = phone.matches ? "" : `scale(${0.9 + 0.1 * smooth(progress / 0.36)})`;
  };
  grow(0);
  move(one("[data-grow-box]"), grow, left);
  all(".hero-line").forEach((line, i) => {
    const direction = i ? 1 : -1;
    move(
      one(".hero-grid"),
      (progress) => {
        line.style.transform = `translateX(${direction * progress * (phone.matches ? 18 : 46)}px)`;
      },
      left,
    );
  });
  for (const row of all("[data-row]")) {
    const film = one("[data-film]", row);
    const text = one("[data-drift]", row);
    move(row, (progress) => {
      const drift = phone.matches ? 0 : 0.5 - progress;
      film.style.transform = `translateY(${drift * 90}px) scale(${0.93 + 0.07 * smooth(progress / 0.42)})`;
      text.style.transform = `translateY(${drift * -70}px)`;
    });
  }
  const note = all("[data-read]");
  for (const paragraph of note) {
    move(paragraph, (progress) => paragraph.style.setProperty("--p", String(clamp((progress - 0.14) / 0.3))));
  }
  const download = one("[data-open]");
  move(download, (progress) => {
    const closed = 1 - smooth(progress / 0.38);
    download.style.clipPath = closed > 0 ? `inset(0 ${closed * 7}% 0 ${closed * 7}% round ${closed * 48}px)` : "";
  });

  const appear = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        entry.target.classList.remove("is-low");
        appear.unobserve(entry.target);
      }
    },
    { threshold: 0.12, rootMargin: "0px 0px -7% 0px" },
  );
  const write = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        entry.target.classList.replace("is-wait", "is-typed");
        write.unobserve(entry.target);
      }
    },
    { threshold: 0.6, rootMargin: "0px 0px -8% 0px" },
  );
  const flow = one("[data-flow]");
  new IntersectionObserver(
    (entries) => flow.classList.toggle("is-live", entries[entries.length - 1].isIntersecting),
    { threshold: 0.4 },
  ).observe(flow);

  const isBelow = (el: HTMLElement, share = 0.92) => el.getBoundingClientRect().top > window.innerHeight * share;
  const hideWhatIsBelow = () => {
    for (const el of all("[data-rise]").filter((e) => isBelow(e))) {
      el.classList.add("is-low");
      appear.observe(el);
    }
    for (const heading of all("[data-type]").filter((e) => isBelow(e))) {
      split(heading);
      heading.classList.add("typed", "is-wait");
      write.observe(heading);
    }
    for (const paragraph of note.filter((e) => isBelow(e))) {
      split(paragraph);
      paragraph.style.setProperty("--p", "0");
      paragraph.classList.add("is-read");
    }
    if (isBelow(one("[data-example]"), 0.8)) example.hide();
  };

  const header = one("[data-header]");
  let started = false;
  let lastY = window.scrollY;
  document.addEventListener(
    "scroll",
    () => {
      if (!started) {
        started = true;
        hideWhatIsBelow();
      }
      const y = window.scrollY;
      if (Math.abs(y - lastY) <= 6) return;
      header.classList.toggle("is-away", y > lastY && y > 160);
      lastY = y;
    },
    { passive: true },
  );

  // Follow the scroll position with a little delay.
  eachFrame(() => {
    if (!started) return;
    for (const mover of movers) {
      const box = mover.box.getBoundingClientRect();
      const isFar = box.bottom < -200 || box.top > window.innerHeight + 200;
      if (mover.value !== null && isFar) continue;
      const target = clamp(mover.where(box));
      const value = mover.value === null ? target : mover.value + (target - mover.value) * 0.16;
      if (mover.value !== null && Math.abs(value - mover.value) < 0.0002) continue;
      mover.value = value;
      mover.apply(value);
    }
  });
}
