// Films and movement of the home page. With reduced motion only the controls work: the films wait
// for their play button, and nothing moves with the scroll.
import { reducedMotion } from "./dom";
import { startExample } from "./example";
import { startFilms } from "./films";
import { startScroll } from "./scroll";
import { releaseLinesOnResize } from "./split";
import { startVoice } from "./voice";

/** Length of the opening in motion.css. */
const OPENING_MS = 2600;

startFilms();
startVoice();
const example = startExample();
if (!reducedMotion.matches) {
  startScroll(example);
  releaseLinesOnResize();
  setTimeout(() => {
    document.documentElement.dataset.opened = "";
  }, OPENING_MS);
}
