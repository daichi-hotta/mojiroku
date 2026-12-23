# Logo and icons

The mark shows a handwritten m ending in a clay-colored pen nib, as if someone were taking notes during a meeting. We chose design K3 from issue #247 on 2026-12-21. Both themes use the glound palette of moss green `#325A4C`, ivory `#F7F3ED` and clay `#CF7D4C`.

| File | Use |
| --- | --- |
| `mojiroku-icon-rounded.svg` | 33 px and up, including social previews and documents |
| `mojiroku-icon-small.svg` | Up to 32 px, including the favicon, website header and footer, and app sidebar. The stroke is thicker and the larger nib has no slit. |
| `mojiroku-icon.svg` | macOS app icon. An 824 px tile on a 1024 px canvas follows Apple's icon grid. |
| `mojiroku-icon-macos-small.svg` | Same canvas for the 16 and 32 px ICNS sizes |
| `mojiroku-tray-template.svg` | Black and transparent menu bar template. macOS supplies the color. |
| `mojiroku-wordmark.svg` | Space Grotesk 700 outlines with a clay dot over the j |
| `mojiroku-lockup.svg`, `mojiroku-lockup-dark.svg` | Mark and wordmark for light and dark backgrounds |

## Layout

- Place the wordmark to the right. Leave a gap of one quarter of the mark's width. The lowercase letters are just under half the height of the mark.
- Use `#1F1D1B` on light backgrounds and `#EDE9E3` on dark ones. Keep the dot over the j clay in both.
- Keep the original colors, angle and proportions. Avoid shadows and outlines.

## Rebuild the icons

Render the SVG in a browser as a 1024 px PNG. Run `npx tauri icon <path-to-png>` to generate `src-tauri/icons/`. Then replace these assets by hand.

- For `icon.icns`, use `mojiroku-icon-macos-small.svg` only for 16 and 32 px and their 2x versions.
- For Windows and Linux (`icon.ico` and `32x32.png`), use the borderless `mojiroku-icon-small.svg` up to 32 px and `mojiroku-icon-rounded.svg` from 48 px.
- Render `mojiroku-tray-template.svg` at 88 px tall for `tray-template.png`. The tray library maps pixels to points and caps the height at 22 pt. This leaves the mark about 14 pt tall.
