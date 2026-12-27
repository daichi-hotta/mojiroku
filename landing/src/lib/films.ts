// The films of the home page, filmed in the real app with made-up data.
//
// Every film has a wide cut (2560 px) and a tall one for phones (960 px), and two pictures of each:
// `first` is the frame at 0.4 s, where the video starts (START in motion/films.ts), and `still` is a
// telling moment for readers who see no video. The Worker serves the videos (worker/films.ts).
const files = import.meta.glob<string>("../films/*/*.{mp4,webp}", { query: "?url", import: "default", eager: true });

export type FilmName = "dictation-hero" | "meeting" | "dictation-apps" | "recording" | "speakers" | "minutes";

export function filmFiles(name: FilmName, locale: string | undefined) {
  const url = (file: string) => {
    const path = `../films/${locale === "en" ? "en" : "ja"}/${name}-${file}`;
    const found = files[path];
    if (!found) throw new Error(`Missing film file ${path}`);
    return found;
  };
  const cut = (shape: "wide" | "tall") => ({
    video: url(`${shape}.mp4`),
    first: url(`${shape}-first.webp`),
    still: url(`${shape}-still.webp`),
  });
  return { wide: cut("wide"), tall: cut("tall") };
}
