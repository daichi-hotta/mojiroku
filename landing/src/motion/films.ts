// Play the films on the home page: only while they are in view, two at most, loading each one only
// when it is about to play.
import { all, clamp, eachFrame, one, phone, reducedMotion } from "./dom";

/** The picture under each film shows this moment, so the change to the video is not seen. */
const START = 0.4;

interface Film {
  box: HTMLElement;
  video: HTMLVideoElement;
  /** Set for the two films that share the hero. */
  mode: string | undefined;
  line: HTMLElement;
  button: HTMLButtonElement;
  /** Visible share of the film, 0 to 1. */
  seen: number;
  stopped: boolean;
}

export function startFilms() {
  const hero = one("[data-hero]");
  const heroButton = one<HTMLButtonElement>("[data-hero] [data-toggle]");
  let mode = "voice";
  // The hero changes between its films by itself until somebody picks one.
  let auto = true;

  const films: Film[] = all("[data-film]").map((box) => ({
    box,
    video: one<HTMLVideoElement>("video", box),
    mode: box.dataset.mode,
    line: box.dataset.mode ? one(`.hero-tab[data-mode="${box.dataset.mode}"] [data-line]`) : one("[data-line]", box),
    button: box.dataset.mode ? heroButton : one<HTMLButtonElement>("[data-toggle]", box),
    seen: 0,
    stopped: reducedMotion.matches,
  }));
  const isShown = (film: Film) => !film.mode || film.mode === mode;

  const label = (film: Film) => {
    if (!isShown(film)) return;
    film.button.classList.toggle("is-paused", film.stopped);
    film.button.setAttribute("aria-label", (film.stopped ? film.button.dataset.play : film.button.dataset.pause) ?? "");
  };

  const settle = () => {
    const playing = films
      .filter((film) => !film.stopped && film.seen > 0.3 && isShown(film))
      .sort((a, b) => b.seen - a.seen)
      .slice(0, 2);
    for (const film of films) {
      const { video } = film;
      if (!playing.includes(film)) {
        video.pause();
        continue;
      }
      if (!video.src) {
        video.src = (phone.matches ? video.dataset.phone : video.dataset.desktop) ?? "";
        video.currentTime = START;
      }
      // Browsers may refuse to play, for example to save power. The picture stays then.
      if (video.paused) video.play().catch(() => {});
    }
  };

  const show = (next: string, byHand = false) => {
    if (byHand) auto = false;
    const changed = next !== mode;
    mode = next;
    for (const el of all("[data-mode]", hero)) {
      const on = el.dataset.mode === mode;
      el.classList.toggle("is-on", on);
      if (el.matches(".hero-line")) el.classList.toggle("is-hop", on && changed);
      if (el.matches("button")) el.setAttribute("aria-pressed", String(on));
      if (el.matches("[data-film]")) el.toggleAttribute("inert", !on);
    }
    for (const film of films.filter((f) => f.mode)) {
      if (!isShown(film)) {
        film.line.style.transform = "scaleX(0)";
        continue;
      }
      if (changed && film.video.src) film.video.currentTime = 0;
      if (byHand) film.stopped = false;
      label(film);
    }
    settle();
  };

  for (const film of films) {
    film.video.addEventListener("ended", () => {
      if (film.mode && auto) return show(mode === "voice" ? "meeting" : "voice");
      film.video.currentTime = 0;
      settle();
    });
    // Show the video only once it has a frame, so the picture never gives way to an empty box.
    film.video.addEventListener("loadeddata", () => film.video.classList.add("is-ready"), { once: true });
    if (!film.mode) {
      film.button.addEventListener("click", () => {
        film.stopped = !film.stopped;
        label(film);
        settle();
      });
    }
    label(film);
  }
  heroButton.addEventListener("click", () => {
    const heroFilms = films.filter((film) => film.mode);
    const stopped = !heroFilms.find(isShown)?.stopped;
    for (const film of heroFilms) {
      film.stopped = stopped;
      label(film);
    }
    settle();
  });
  for (const el of all("button[data-mode]", hero)) {
    el.addEventListener("click", () => show(el.dataset.mode ?? "voice", true));
  }

  const eye = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        const film = films.find((f) => f.box === entry.target);
        if (film) film.seen = entry.intersectionRatio;
      }
      settle();
    },
    { threshold: Array.from({ length: 11 }, (_, i) => i / 10) },
  );
  films.forEach((film) => eye.observe(film.box));
  document.documentElement.dataset.films = "";

  eachFrame(() => {
    for (const { video, line } of films) {
      if (!video.paused && video.duration) line.style.transform = `scaleX(${clamp(video.currentTime / video.duration)})`;
    }
  });
}
