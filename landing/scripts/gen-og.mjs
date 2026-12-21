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
const LOGO_FONT = "Space Grotesk, Helvetica Neue, Helvetica, Arial, sans-serif";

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

  <!-- ブランドロックアップ（favicon.svg と同じマーク） -->
  <g transform="translate(90, 80)">
    <g transform="scale(0.4)">
      <rect width="120" height="120" rx="27" fill="${ACCENT}"/>
      <rect x="29" y="48" width="8" height="24" rx="4" fill="${PAPER}"/>
      <rect x="42" y="40" width="8" height="40" rx="4" fill="${PAPER}"/>
      <rect x="55" y="46" width="8" height="28" rx="4" fill="${PAPER}"/>
      <rect x="70" y="44.5" width="21" height="7" rx="3.5" fill="${PAPER}"/>
      <rect x="70" y="56.5" width="21" height="7" rx="3.5" fill="${PAPER}"/>
      <rect x="70" y="68.5" width="13" height="7" rx="3.5" fill="${HIGHLIGHT}"/>
    </g>
    <text x="64" y="34" font-family="${LOGO_FONT}" font-size="32" font-weight="700" fill="${INK}">mojiroku</text>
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
