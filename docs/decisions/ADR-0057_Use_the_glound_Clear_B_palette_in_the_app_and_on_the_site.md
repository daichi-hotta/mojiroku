# ADR-0057: Use the glound "Clear B" palette in the app and on the site

- Date: 2026-12-21
- Status: Accepted (@daichi-hotta chose "Clear B" on 2026-12-21)
- Related: [ADR-0045](ADR-0045_Follow_the_macOS_appearance_with_one_token_set.md) (one token set, follows macOS), #247 (logo), PR #276

## Context

The homepage moved to the glound palette (moss accent, clay highlight, kinari paper) in PR #219. The app
still used the indigo brand, a purple gradient, shadows and a red filled stop button, so the two looked
like different products. A first port of glound to the app looked warm, "like a blue-light filter",
because of the kinari and warm-grey surfaces. Two clearer variants were compared on the Claude Design
canvas; Daichi chose "Clear B".

## Decision

1. **Neutral surfaces, glound accents.** Light: white main area, `#F7F7F6` sidebar, neutral greys.
   Dark: `#19191A` with neutral greys. Accent = moss `#325A4C` (light) / `#8FB8A8` (dark). The site uses
   the same light values.
2. **Brand = accent.** The indigo brand and the brand gradient are gone; `--color-brand` is moss.
   Text on a brand fill uses `--color-on-brand`, which is light in light mode and dark in dark mode.
3. **Clay only for "happening now"** (`--color-live`): the recording dots.
4. **Danger is outlined.** Delete and stop buttons use a danger border and danger text, never a red fill.
5. **Flat.** No shadows, gradients or backdrop blur. Radii: `ctl` 10, `card` 16, `win` 16; `btn` is a
   pill (999px) and is used only on buttons. Boxes, inputs and selects use `ctl`.
6. **Green status = accent.** Because green and brand are now the same hue, "processing" uses a neutral
   tint and only "summarized" stays green.
7. The window `backgroundColor` in `tauri.conf.json` is `#19191a`, the new dark background.

## Rejected

- **Kinari / warm-grey surfaces in the app** (the first port and "Clear A"): read as tinted on a screen
  used for hours.
- **Keeping indigo in the app and glound only on the site**: the app and site would keep looking like
  different products.

## Consequences

- Updates ADR-0045 points 3 (white text on `danger` and the brand gradient no longer apply) and 5
  (radius values), and the `backgroundColor` noted in its Consequences. Its other points stand.
- The glound Design System's role tokens were updated to the same values, so glound.com moves too.
- The OG images must be regenerated on a Mac (`cd landing && npm run og`).
