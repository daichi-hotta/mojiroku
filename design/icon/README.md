# ロゴとアイコン

2026-12-21 に決めた mojiroku のマーク（Issue #247 の案K3）。手で書いた m の書き終わりに粘土色のペン先があり、会議の声をいま書き留めている途中を表す。色は glound のブランド色（苔緑 `#325A4C`、生成り `#F7F3ED`、粘土 `#CF7D4C`）で、テーマで変わらない。

| ファイル | 使う場所 |
| --- | --- |
| `mojiroku-icon-rounded.svg` | 33px 以上のマーク（OG 画像、資料） |
| `mojiroku-icon-small.svg` | 32px 以下のマーク（favicon、サイトのヘッダーとフッター、アプリのサイドバー）。線を太く、ペン先を大きくして、ペン先の切れ込みを省いてある |
| `mojiroku-icon.svg` | macOS のアプリアイコンの元。1024px の中に 824px のタイル（Apple のアイコングリッド） |
| `mojiroku-icon-macos-small.svg` | 上と同じ枠で、icns の 16px と 32px 用 |
| `mojiroku-tray-template.svg` | macOS のメニューバー用テンプレート画像（黒と透明だけ。macOS が明るさに合わせて塗る） |
| `mojiroku-wordmark.svg` | ロゴの文字。Space Grotesk 700 を輪郭にしたもので、j の点だけ粘土色 |
| `mojiroku-lockup.svg`、`mojiroku-lockup-dark.svg` | マークと文字の組み合わせ（ライト用とダーク用） |

## 組み方

- マークの右に文字を置く。間はマークの幅の 1/4、文字の x ハイトはマークの半分弱。
- 文字の色はライトで `#1F1D1B`、ダークで `#EDE9E3`。j の点はどちらも粘土色。
- しないこと：色を入れ替える、ペン先や j の点を別の色にする、傾ける、縦横比を変える、影や縁取りをつける。

## アイコンの作り直し

`src-tauri/icons/` は上の SVG から作った。SVG を PNG にしてから（ブラウザで描いた）、`npx tauri icon <1024px の PNG>` で一式を作り、次の3つは手で差し替えている。

- `icon.icns`：16px と 32px（と 2x）だけ `mojiroku-icon-macos-small.svg` から作る。
- `icon.ico` と `32x32.png`：Windows と Linux 用なので枠なしの `mojiroku-icon-small.svg`（32px 以下）と `mojiroku-icon-rounded.svg`（48px 以上）から作る。
- `tray-template.png`：`mojiroku-tray-template.svg` を高さ 88px で描く。tray-icon は 22pt を上限に 1px を 1pt として描くので、高さ 88px が 22pt に縮み、マークは約14pt になる。
