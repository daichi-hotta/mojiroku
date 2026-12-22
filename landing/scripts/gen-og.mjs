// OG 画像生成（1200×630、ja/en の2枚）。SVG を sharp で PNG にラスタライズ（ブラウザ非依存・決定論的）。
// 実行: node scripts/gen-og.mjs  → public/og.png（ja）+ public/og.en.png（en）
// フォントはシステム（Hiragino=日本語 / Helvetica=ラテン）。Mac で実行する前提。
// 見た目は 2026-12 のホームページ（glound の配色・ライト）に合わせる。影・グラデーションは使わない。
import sharp from "sharp";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const __dirname = dirname(fileURLToPath(import.meta.url));

const W = 1200;
const H = 630;

const JP_FONT = "Hiragino Sans, 'Hiragino Kaku Gothic ProN', sans-serif";
const EN_FONT = "Helvetica Neue, Helvetica, Arial, sans-serif";

// glound の色（landing/src/styles/global.css と同じ値）
const PAPER = "#F7F3ED"; // ロゴの形（生成り）
const BG = "#FFFFFF"; // 地（クリアB）
const LINE = "#E3E3E1";
const INK = "#1A1A1A";
const INK_MUTED = "#4D4D4B";
const ACCENT = "#325A4C";
const HIGHLIGHT = "#CF7D4C";

// 言語別の描画内容。headline は行ごとに持つ（librsvg は自動で折り返さないため）。
const LOCALES = {
  ja: {
    out: "og.png",
    font: JP_FONT,
    headline: { lines: ["声を文字に、", "会議を記録に。"], size: 84, startY: 300, lineHeight: 110 },
    sub: { text: "会議の録音から議事録をつくるアプリ。登録なし・無料ではじめられます。", size: 30, y: 500 },
  },
  en: {
    out: "og.en.png",
    font: EN_FONT,
    headline: { lines: ["Voice to text,", "meetings to notes."], size: 84, startY: 300, lineHeight: 104 },
    sub: { text: "Turn meeting recordings into notes. No account, free to start.", size: 30, y: 500 },
  },
};

function renderSvg(cfg) {
  const headline = cfg.headline.lines
    .map(
      (line, i) =>
        `<text x="90" y="${cfg.headline.startY + i * cfg.headline.lineHeight}" font-family="${cfg.font}" font-size="${cfg.headline.size}" font-weight="700" fill="${INK}">${line}</text>`,
    )
    .join("\n  ");

  return `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}">
  <rect width="${W}" height="${H}" fill="${BG}"/>
  <rect x="0.5" y="0.5" width="${W - 1}" height="${H - 1}" fill="none" stroke="${LINE}" stroke-width="1"/>

  <!-- ブランドロックアップ（design/icon/mojiroku-lockup.svg と同じマークと文字。文字は輪郭なのでフォントに依らない） -->
  <g transform="translate(90, 80)">
    <g transform="scale(0.4)">
      <rect width="120" height="120" rx="27" fill="${ACCENT}"/>
      <g transform="translate(60 60) scale(0.92) translate(-57.4 -63.0)"><path d="M22 50 C25 43 31 42 31 52 C31 64 30 76 30 84 C32 66 38 40 46 40 C54 40 51 66 51 84 C53 66 59 40 67 40 C75 40 72 70 74 80 C76 89 82 86 87 76" fill="none" stroke="${PAPER}" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"/><g transform="translate(88 74) rotate(32) scale(1.15)"><path d="M0 0 L-6 -14 Q-6 -24 0 -26 Q6 -24 6 -14 Z" fill="${HIGHLIGHT}"/><path d="M0 -3 V-15" stroke="${ACCENT}" stroke-width="1.6" stroke-linecap="round"/><circle cx="0" cy="-16" r="1.8" fill="${ACCENT}"/></g></g>
    </g>
    <g transform="translate(64, 12.23) scale(1.5552)">
      <path d="M1.44 14V3.79H3.99V4.91H4.36Q4.63 4.39 5.25 4.01Q5.86 3.63 6.87 3.63Q7.96 3.63 8.62 4.05Q9.28 4.47 9.63 5.15H10Q10.35 4.49 10.99 4.06Q11.63 3.63 12.8 3.63Q13.74 3.63 14.52 4.03Q15.29 4.43 15.75 5.24Q16.21 6.06 16.21 7.29V14H13.62V7.48Q13.62 6.63 13.19 6.21Q12.76 5.79 11.98 5.79Q11.09 5.79 10.61 6.36Q10.12 6.92 10.12 7.97V14H7.53V7.48Q7.53 6.63 7.1 6.21Q6.67 5.79 5.88 5.79Q5 5.79 4.52 6.36Q4.03 6.92 4.03 7.97V14Z" fill="${INK}"/><path d="M23.87 14.29Q22.35 14.29 21.13 13.67Q19.92 13.05 19.22 11.88Q18.52 10.71 18.52 9.06V8.73Q18.52 7.09 19.22 5.91Q19.92 4.74 21.13 4.12Q22.35 3.51 23.87 3.51Q25.39 3.51 26.6 4.12Q27.82 4.74 28.52 5.91Q29.22 7.09 29.22 8.73V9.06Q29.22 10.71 28.52 11.88Q27.82 13.05 26.6 13.67Q25.39 14.29 23.87 14.29ZM23.87 11.98Q25.06 11.98 25.84 11.21Q26.63 10.44 26.63 9V8.79Q26.63 7.35 25.85 6.58Q25.08 5.81 23.87 5.81Q22.67 5.81 21.89 6.58Q21.11 7.35 21.11 8.79V9Q21.11 10.44 21.89 11.21Q22.67 11.98 23.87 11.98Z" fill="${INK}"/><path d="M29.71 18.12V15.89H31.07Q31.65 15.89 31.65 15.28V3.79H34.24V15.81Q34.24 16.86 33.62 17.49Q33 18.12 31.98 18.12Z" fill="${INK}"/><path d="M32.94 2.6Q32.24 2.6 31.76 2.15Q31.28 1.7 31.28 0.95Q31.28 0.21 31.76 -0.24Q32.24 -0.69 32.94 -0.69Q33.66 -0.69 34.14 -0.24Q34.61 0.21 34.61 0.95Q34.61 1.7 34.14 2.15Q33.66 2.6 32.94 2.6Z" fill="${HIGHLIGHT}"/><path d="M37.12 14V3.79H39.71V14ZM38.42 2.6Q37.72 2.6 37.23 2.15Q36.75 1.7 36.75 0.95Q36.75 0.21 37.23 -0.24Q37.72 -0.69 38.42 -0.69Q39.14 -0.69 39.61 -0.24Q40.08 0.21 40.08 0.95Q40.08 1.7 39.61 2.15Q39.14 2.6 38.42 2.6Z" fill="${INK}"/><path d="M42.59 14V3.79H45.14V4.95H45.51Q45.74 4.33 46.27 4.04Q46.79 3.75 47.49 3.75H48.72V6.06H47.45Q46.46 6.06 45.82 6.58Q45.19 7.11 45.19 8.2V14Z" fill="${INK}"/><path d="M55.6 14.29Q54.07 14.29 52.86 13.67Q51.65 13.05 50.95 11.88Q50.25 10.71 50.25 9.06V8.73Q50.25 7.09 50.95 5.91Q51.65 4.74 52.86 4.12Q54.07 3.51 55.6 3.51Q57.12 3.51 58.33 4.12Q59.55 4.74 60.25 5.91Q60.95 7.09 60.95 8.73V9.06Q60.95 10.71 60.25 11.88Q59.55 13.05 58.33 13.67Q57.12 14.29 55.6 14.29ZM55.6 11.98Q56.79 11.98 57.57 11.21Q58.35 10.44 58.35 9V8.79Q58.35 7.35 57.58 6.58Q56.81 5.81 55.6 5.81Q54.4 5.81 53.62 6.58Q52.84 7.35 52.84 8.79V9Q52.84 10.44 53.62 11.21Q54.4 11.98 55.6 11.98Z" fill="${INK}"/><path d="M63.33 14V-0.4H65.93V7.56H66.3L69.67 3.79H73.05L68.33 8.73L73.21 14H69.88L66.3 9.95H65.93V14Z" fill="${INK}"/><path d="M78.83 14.16Q77.63 14.16 76.74 13.62Q75.84 13.07 75.35 12.11Q74.86 11.14 74.86 9.88V3.79H77.45V9.68Q77.45 10.83 78.01 11.41Q78.58 11.98 79.63 11.98Q80.82 11.98 81.48 11.19Q82.14 10.4 82.14 8.98V3.79H84.73V14H82.18V12.66H81.81Q81.56 13.18 80.88 13.67Q80.21 14.16 78.83 14.16Z" fill="${INK}"/>
    </g>
  </g>

  <!-- 見出し -->
  ${headline}

  <!-- サブ -->
  <text x="92" y="${cfg.sub.y}" font-family="${cfg.font}" font-size="${cfg.sub.size}" font-weight="400" fill="${INK_MUTED}">${cfg.sub.text}</text>

  <text x="${W - 90}" y="${H - 56}" text-anchor="end" font-family="${EN_FONT}" font-size="24" fill="${INK_MUTED}">mojiroku.com</text>
</svg>`;
}

for (const cfg of Object.values(LOCALES)) {
  const out = join(__dirname, "..", "public", cfg.out);
  await sharp(Buffer.from(renderSvg(cfg))).png().toFile(out);
  console.log("wrote", out);
}
