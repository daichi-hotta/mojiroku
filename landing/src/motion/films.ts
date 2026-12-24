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
  /** When somebody pressed play, in ms. The latest one goes before films that play by themselves. */
  asked: number;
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
    asked: 0,
  }));
  const isShown = (film: Film) => !film.mode || film.mode === mode;
  /** The films that a button belongs to. Those of the hero share one, and stop and start together. */
  const sharing = (button: HTMLButtonElement) => films.filter((film) => film.button === button);

  const label = (film: Film, isPlaying: boolean) => {
    if (!isShown(film)) return;
    film.button.classList.toggle("is-paused", !isPlaying);
    film.button.setAttribute("aria-label", (isPlaying ? film.button.dataset.pause : film.button.dataset.play) ?? "");
  };

  const settle = () => {
    const playing = films
      .filter((film) => !film.stopped && film.seen > 0.3 && isShown(film))
      .sort((a, b) => b.asked - a.asked || b.seen - a.seen)
      .slice(0, 2);
    for (const film of films) {
      const { video } = film;
      label(film, playing.includes(film));
      if (!playing.includes(film)) {
        video.pause();
        continue;
      }
      if (!video.src) {
        video.src = (phone.matches ? video.dataset.phone : video.dataset.desktop) ?? "";
        video.currentTime = START;
      }
      if (!video.paused) continue;
      video.play().catch((error: DOMException) => {
        // Browsers may refuse to play, for example to save power. The picture stays, with a play button.
        // Any other error comes from pausing or from a new source.
        if (error.name !== "NotAllowedError") return;
        for (const other of sharing(film.button)) other.stopped = true;
        label(film, false);
      });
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
      if (changed && film.video.src) film.video.currentTime = film.stopped ? START : 0;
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
    film.video.addEventListener("loadeddata", () => film.video.classList.add("is-ready"));
  }
  for (const button of new Set(films.map((film) => film.button))) {
    button.addEventListener("click", () => {
      const isPlaying = !button.classList.contains("is-paused");
      for (const film of sharing(button)) {
        film.stopped = isPlaying;
        film.asked = isPlaying ? 0 : performance.now();
      }
      settle();
    });
  }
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
  // A turned phone needs the other cut of the films.
  phone.addEventListener("change", () => {
    for (const { video } of films.filter((film) => film.video.src)) {
      video.classList.remove("is-ready");
      video.removeAttribute("src");
      video.load();
    }
    settle();
  });
  // The buttons are off in the page itself, because they need this script.
  for (const el of all<HTMLButtonElement>("button[data-mode]", hero)) el.disabled = false;
  show(mode);
  document.documentElement.dataset.films = "";

  eachFrame(() => {
    for (const { video, line } of films) {
      if (!video.paused && video.duration) line.style.transform = `scaleX(${clamp(video.currentTime / video.duration)})`;
    }
  });
}
