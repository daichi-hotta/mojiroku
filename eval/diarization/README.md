# 話者分離の評価ハーネス

[ADR-0028](../../docs/decisions/ADR-0028_話者分離segmentationをpyannoteに差し替え.md) の出荷ゲート
（segmentation を reverb-diarization-v1 → pyannote-segmentation-3.0 に差し替える purity A/B）を
2026-08-21 に実行したときの資材。**次に同じ測定をするときの再現手順**を残す。

正解ラベル（GT）は [ADR-0009](../../docs/decisions/ADR-0009_話者分離スパイク結果.md) のスパイクで
手作業で付けたもので、当時セッションの記録にしか残っていなかった。2026-08-21 に復元して
`gt_adr0009.py` に固定した。**数値は当時のまま**である。

## 前提: 対象音声はリポジトリに含まれない

評価に使う音声は**非公開の実会議録音**で、リポジトリには入っていない。会議名・参加者名も残さない
（GT の話者は A / B / C のまま）。作者の手元では次の手順で同じ音声を再取得できる。

1. mojiroku の履歴 DB（`~/Library/Application Support/com.daichi0812.mojiroku/mojiroku.db`）の
   `recordings` テーブルから、作者の手元にある評価用の録音を **録音 ID** で引く
   （ID は repo に書かず、作者の運用メモにある）。

   ```bash
   sqlite3 "$HOME/Library/Application Support/com.daichi0812.mojiroku/mojiroku.db" \
     "SELECT id, duration_ms FROM recordings WHERE id = '<recording-id>';"
   ```
2. その `.wav` の **3:00〜13:00 の 600 秒**を 16kHz mono に切り出す（GT の時刻はこの抜粋の相対秒）。

```bash
mkdir -p /tmp/purity-ab && cd /tmp/purity-ab
SRC="$HOME/Library/Application Support/com.daichi0812.mojiroku/recordings/<recording-id>.wav"
ffmpeg -y -ss 180 -t 600 -i "$SRC" -ac 1 -ar 16000 jp_3to13.wav -loglevel error
```

## 分かっていること: 未割当 8.0% の正体（2026-08-22）

`unassigned_analysis.py` で分類した結果。**しきい値の調整では減らない種類の残り**だった。

| | 値 |
|---|---|
| 未割当 | 30.2 s（母数 378.1 s の 8.0%） |
| 連続区間 | **68 本**（`< 0.5s` が 37 本、`0.5–1s` が 29 本、`1–3s` が 2 本） |
| 最長 | **1.0 秒** |
| 話者交替の近傍（±0.3s） | **0 本** |
| GT 区間の端に接する | **0 本** |
| 話者別の未割当率 | A=4.2% / **B=10.6%** / C=2.7% |

**発話の重なりでも、区間の境界でもない。** 話者の発話の**内部**に散らばる 1 秒未満の穴が 68 個ある。
Silero VAD は発話と言うが pyannote segmentation はセグメントを出さない、息継ぎ・間の部分と考えられる。
270 秒の連続発話を持つ B が最も高い（発話量で正規化しても A の 2.5 倍）。

**consolidate は未割当を減らさない。** クラスタを anchor に付け替えるだけで、覆っていない場所を
埋めないため、生セグメントと同値になる。

**製品粒度ではほぼ吸収される。** `product_proxy.py` では話者無し発話が **1.3 秒**まで落ちる
（30.2 → 1.3 秒、96% が吸収）。発話セグメント単位で見れば、1 秒未満の穴は多数決に飲まれる。

→ **フレーム単位の未割当を追うのは、利用者に見える品質と対応しない可能性が高い。**

## 環境とモデル

`sherpa-onnx` は **1.13.3 にピンする**。バージョンを指定しないと 1.13.6 が入る。

```bash
cd /tmp/purity-ab
python3 -m venv venv
./venv/bin/pip install "sherpa-onnx==1.13.3" numpy soundfile
```

モデルは 3 本。segmentation の 2 本目（reverb）は**比較対象としてのみ**使う。

```bash
cd /tmp/purity-ab
# pyannote-segmentation-3.0（MIT, CNRS）
curl -sL -O https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2
shasum -a 256 sherpa-onnx-pyannote-segmentation-3-0.tar.bz2
# 24615ee884c897d9d2ba09bb4d30da6bb1b15e685065962db5b02e76e4996488
tar xjf sherpa-onnx-pyannote-segmentation-3-0.tar.bz2   # model.onnx = 5,992,913 bytes (f32)

# 参照 VAD（Silero）
curl -sL -O https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx
```

embedding（`nemo_titanet_large.onnx`）と旧 segmentation（`sherpa-reverb-diarization-v1.onnx`）は、
アプリのモデルキャッシュ `~/Library/Application Support/com.daichi0812.mojiroku/models/` を直接読む。

## 実行

スクリプトは `/tmp/purity-ab` を作業ディレクトリとして**パスを直書き**している。
2026-08-21 に実際に走ったものをそのまま置いてあるので、編集せずコピーして使う。

```bash
mkdir -p /tmp/purity-ab && cp eval/diarization/*.py /tmp/purity-ab/   # リポジトリルートで実行
cd /tmp/purity-ab
./venv/bin/python run_infer.py       # 推論 → results/*.json + *.npz
./venv/bin/python make_vad.py        # 参照 VAD → vad.json
./venv/bin/python metrics.py         # 表①（ADR-0009 の規約。母数 = GT 全フレーム）
./venv/bin/python vad_analysis.py    # 表②（母数 = GT∩VAD発話）+ recall/precision
./venv/bin/python detail.py          # 区間別の得失・誤り内訳（誤帰属 / 未割当）
./venv/bin/python product_proxy.py   # 表③（merge.rs 相当の発話粒度）
./venv/bin/python unassigned_analysis.py  # 未割当フレームの原因分類（Issue #5）
```

`gt_adr0009.py` は復元した GT の原本で、実行はしない。同じ配列が `metrics.py` の先頭に埋め込まれており、
`vad_analysis.py` / `detail.py` / `product_proxy.py` はそれを読み込んで使う。

## 各スクリプトが出すもの

| スクリプト | 出力 |
|---|---|
| `run_infer.py` | sherpa の推論。segmentation × threshold の全条件で raw セグメントと turn ごとの TitaNet 埋め込みを `results/` へ |
| `make_vad.py` | Silero VAD の発話区間 `vad.json`（表②以降の母数） |
| `metrics.py` | 表①。ADR-0009 と同じ規約の purity / 被覆 / oracle 整合。consolidation の複製もここ |
| `vad_analysis.py` | 表②。実発話フレームだけを母数にした purity と、segmentation の recall / precision |
| `detail.py` | GT 区間ごとの得失と、誤りの内訳（他話者へ誤帰属 / 未割当） |
| `product_proxy.py` | 表③。発話セグメント単位に話者を付けてから測る製品粒度のプロキシ |
| `unassigned_analysis.py` | 未割当フレームを長さ・話者交替との距離・話者別に分類する（Issue #5 の手順2） |

## 固定パラメータ

測定条件を変えるとき、ここを変えたかどうかを必ず記録する。

- クラスタリング: `num_clusters=-1`（人数を教えない）、threshold は 0.70 / 0.75 / 0.80 / 0.85 / 0.90 をスイープ
- segmentation: `min_duration_on=0.3`, `min_duration_off=0.5`, `num_threads=4`
- embedding: `nemo_titanet_large.onnx`（dim 192, `num_threads=4`）。両条件で共通
- consolidation は本番実装（`crates/mojiroku-core/src/diarization/`）どおり
  - 埋め込み窓は `EMBED_MIN=0.3s` / `EMBED_MAX=120s`（中心から拡張・切詰め）
  - anchor floor = `max(15s, 6%×塗り総尺)`
  - 埋め込みと centroid は L2 正規化。turn は最近接 anchor centroid（cosine）へ再割当
- フレーム割当は 100ms 粒度・重なり最大（同点は開始が早い方）

## 生成物は残していない

`results/`（推論結果）・`vad.json`・`metrics.json`・音声・モデルは**リポジトリに置かない**。
測定結果そのものは ADR-0028 の「検証」節が正本である。


## 利用者の訂正から誤り率を測る（Issue #340）

`from_corrections.py` は、アプリで話者を直した行（`speaker_corrections`、スキーマ v11 以降）から
1 本の録音の誤り時間を出す。履歴 DB は**読み取り専用**で開き、標準ライブラリだけで動く。
出力は数値だけで、会議の本文・タイトル・話者名は出さない。

```bash
python3 eval/diarization/from_corrections.py \
  --db "$HOME/Library/Application Support/com.daichi0812.mojiroku/mojiroku.db" \
  --recording <recording-id> --out /tmp/corrections.json
```

- **誤帰属**: 予測と訂正の両方に話者があり、違う行の時間。
- **未割当**: 予測が「話者なし」で、訂正で話者が付いた行の時間。
- **話者の削除**: 予測に話者があり、訂正で「話者なし」にした行の時間（雑音に話者が付いた等）。
  母数には入れず、割合は同じ母数に対して出す。
- 会議の `self`（マイク側の自分の声）は話者分離が割り当てないので、予測か訂正のどちらかが `self` の行は
  どの数にも入れず、`own voice` として時間だけ別に出す（`self` と相手の間の移動は音漏れ、ADR-0050）。
- 割合の母数は、訂正後に話者がある行の合計時間。話者の再実行で新しい予測が訂正と一致した行
  （予測と訂正が同じ行）は正解に数える。
- 話者を再実行すると `predicted` は新しい検出の結果に置き換わる（ADR-0060）。数値は最新の検出を、
  前の検出を見ながら付けた訂正と比べたものになる。
- `--out` は `{start, end, speaker, predicted}`（秒。`speaker` は訂正後）の JSON を書く。
  リポジトリの中は git が無視するパスでない限り拒否する。

**この率は下限である。** 訂正は利用者が誤りに気づいた行にしか無いので、直されていない行は
正しいものとして数えられる。

## Public brief-speaker regression

`check_brief_speakers.py` checks four checksum-pinned WAVs from the provider's
[speaker-segmentation release](https://github.com/k2-fsa/sherpa-onnx/releases/tag/speaker-segmentation-models):
`0-four-speakers-zh.wav` and `1-two-speakers-en.wav` through `3-two-speakers-en.wav`.
Download them into an untracked directory; audio is not bundled in this repository.
The harness derives single-speaker and unequal-participation controls, executes
one product CLI at a time, and records binary/model/audio hashes. Speaker counts
are a focused retention gate, not independent diarization error rates (ADR-0040).

```sh
cargo build --release -p mojiroku-core --example diarize_cli
python3 eval/diarization/check_brief_speakers.py \
  --audio-dir /path/to/provider-wavs --models /path/to/models \
  --binary target/release/examples/diarize_cli \
  --baseline /path/to/previous/diarize_cli --output /tmp/brief-speaker-results
```

## Speaker consistency regression

Use `check_consistency.py` for annotated recordings so a correct total speaker count
cannot hide one voice split across labels or multiple voices merged together.
The reference JSON contains `audio_sha256` and `intervals`, a list of
`[start_seconds, end_seconds, anonymous_speaker]`. Keep private recordings and their
references outside tracked files. The existing 600-second fixture and `GT` intervals
above can be used without collecting new annotations.

```sh
python3 eval/diarization/check_consistency.py \
  --audio /path/to/fixture.wav --reference /path/to/reference.json \
  --models /path/to/models --baseline /path/to/v0.6.1-diarize_cli \
  --binary /path/to/candidate-diarize_cli --output /tmp/consistency-results
python3 -B -m unittest discover -s eval/diarization -p 'test_*.py'
```

The gate requires at least 95% dominant-label share within assigned frames for each
annotated speaker, different dominant labels across speakers, and coverage no more
than one percentage point below baseline. Coarse time annotations are not a complete
DER benchmark. See ADR-0041 for the cleanup policy and its limitations.
