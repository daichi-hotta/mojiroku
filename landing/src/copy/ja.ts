// ── mojiroku ランディングのコピー（日本語・形の単一情報源） ──
// 2026-12-19 に Claude Design のホームページ案（案5）に合わせて全面的に書き直した。
// 文言の決まりごと（@daichi-hotta と決めたもの）:
//   - 出荷済みの機能だけを書く。まだ無い機能は書かない。
//   - 「送られることは決してない」「サーバーを持たない」のような言い切りはしない
//     （将来、登録して使うクラウドの版を出す予定があるため）。今も先も本当のことだけを書く。
//   - 「あなた」を主語にしない。同じ言い回しを節ごとに繰り返さない。見出しは素直に。
//   - 対応 OS はダウンロード欄にだけ書く（ブランドを Mac 専用にしない）。MCP は前に出さない。
// 「作った人より」は @daichi-hotta 本人の文章。手を入れるときは本人に確認する。
// 英語版（./en.ts）は本ファイルの型（Copy = typeof ja）に従う。

const ja = {
  layout: {
    ogImageAlt: "mojiroku — 声を文字に、会議を記録に。会議の録音から議事録をつくるアプリ",
    skipLink: "本文へスキップ",
  },

  meta: {
    title: "mojiroku（もじろく）— 会議の録音から議事録を作る無料の文字起こしアプリ",
    description:
      "mojiroku は、会議の録音から議事録をつくるアプリです。文字起こし・要約・話者分けを手元のパソコンで行い、登録なし・無料で使えます。AI のモデルを入れたあとはオフラインでも動きます。",
  },

  nav: {
    ariaLabel: "メインナビゲーション",
    links: [
      { label: "できること", href: "#features" },
      { label: "よくある質問", href: "#faq" },
      { label: "GitHub", href: "https://github.com/daichi-hotta/mojiroku" },
    ],
    cta: { label: "ダウンロード", href: "#download" },
    // 言語スイッチャー（「もう一方の言語」を指す）
    langSwitch: { label: "English", href: "/en/" },
  },

  hero: {
    headline: ["声を文字に、", "会議を記録に。"],
    sub: "mojiroku は、会議の録音から議事録をつくるアプリです。文字起こしも要約も、手元のパソコンで完結します。登録なしで、無料ではじめられます。",
    primaryCta: { label: "ダウンロード", href: "#download" },
    secondaryCta: { label: "できることを見る", href: "#features" },
  },

  // ヒーロー下のアプリ画面（HTML で描いた絵。データは架空）
  app: {
    alt: "mojiroku の画面。左に録音の履歴、右に「ゼミ定例」の議事録（要約とやること）と再生バー。",
    newRecording: "＋ 新しい録音",
    historyLabel: "履歴",
    history: ["ゼミ定例", "卒論インタビュー", "統計学 第10回", "ポッドキャスト #12", "サークル打ち合わせ"],
    title: "ゼミ定例",
    date: "12月10日（木）14:00",
    duration: "48分",
    speakers: ["佐藤", "鈴木"],
    unnamed: "話者3",
    tabs: ["議事録", "文字起こし"],
    summaryLabel: "要約",
    summary: "中間発表の構成を見直し、実験の章を前に出すことにした。データの追加収集は来週までに終える。",
    todoLabel: "やること",
    todos: [
      { text: "スライドの順番を入れ替える", who: "佐藤 · 12/11" },
      { text: "追加のアンケートを配る", who: "鈴木 · 12/16" },
    ],
    position: "12:04",
    length: "48:10",
  },

  example: {
    heading: "文字起こしと議事録の例",
    transcriptLabel: "文字起こし",
    lines: [
      { time: "11:52", speaker: "佐藤", text: "中間発表、実験の話が後ろすぎる気がしていて。" },
      { time: "12:04", speaker: "鈴木", text: "たしかに。先に結果を見せて、背景はあとで短くでいいと思います。" },
      { time: "12:21", speaker: "佐藤", text: "じゃあスライドの順番、金曜までに入れ替えます。" },
      { time: "12:40", speaker: "鈴木", text: "データが少し足りないので、アンケートをもう一回配ります。" },
    ],
    connector: "議事録を作成",
    minutesLabel: "議事録",
    decidedLabel: "決まったこと",
    decided: ["中間発表は実験の章を前に出し、背景は短くする。"],
    todoLabel: "やること",
    todos: ["スライドの順番を入れ替える（佐藤・12/11 まで）", "追加のアンケートを配る（鈴木・12/16 まで）"],
  },

  features: {
    heading: "できること",
    recording: {
      title: "録音",
      body: "マイクでも、オンライン会議の音声でも録音できます。会議にボットは入りません。",
      sub: "手元の音声ファイル（mp3・wav・m4a など）も読み込めます。",
      alt: "オンライン会議を録音している画面。相手と自分の声のメーターと、ライブ文字起こし。",
      status: "録音中",
      time: "03:12",
      them: "相手",
      me: "自分",
      stop: "停止して保存",
      liveLabel: "ライブ文字起こし",
      lines: [
        "じゃあ、今日は中間発表の構成から決めましょうか。",
        "実験の話が後ろすぎる気がしていて。先に結果を見せたいです。",
        "たしかに。背景はあとで短くでいいと思います。",
      ],
      typing: "じゃあスライドの順番、金曜までに",
    },
    search: {
      title: "話者分けと検索",
      body: "誰が話したかを聞き分けて、名前をつけられます。話した内容からも探せます。",
      sub: "日本語と英語の会議に対応しています。",
      alt: "文字起こしを「アンケート」で検索し、話者3 に名前をつけている画面。",
      query: "アンケート",
      count: "2 件",
      rows: [
        { time: "12:40", speaker: "鈴木", text: "データが少し足りないので、アンケートをもう一回配ります。", unnamed: false },
        { time: "13:05", speaker: "話者3", text: "アンケートの締め切りは来週の水曜でどうですか。", unnamed: true },
        { time: "13:20", speaker: "佐藤", text: "じゃあ水曜にしましょう。集計は私がやります。", unnamed: false },
      ],
      nameLabel: "話者3 の名前",
      nameValue: "山田",
      cancel: "やめる",
      save: "保存",
    },
    minutes: {
      title: "議事録と書き出し",
      body: "要約に加えて、決まったことと次にやることをまとめます。",
      sub: "Markdown・PDF・字幕で保存でき、Notion や Slack にも送れます。",
      alt: "議事録の画面と、コピー・書き出し・送り先のメニュー。",
      tabs: ["議事録", "文字起こし"],
      share: "共有",
      summaryLabel: "要約",
      summary: "中間発表の構成を見直し、実験の章を前に出すことにした。",
      decidedLabel: "決まったこと",
      decided: "背景は短くし、結果を先に見せる。",
      todoLabel: "やること",
      todos: [
        { text: "スライドの順番を入れ替える", who: "佐藤 · 12/11" },
        { text: "追加のアンケートを配る", who: "鈴木 · 12/16" },
      ],
      menuCopy: "議事録をコピー",
      menuExport: "ファイルに書き出す",
      exports: [
        { label: "Markdown", ext: ".md" },
        { label: "PDF", ext: ".pdf" },
        { label: "字幕", ext: "SRT" },
      ],
      sends: ["Notion に送る", "Slack に送る"],
    },
  },

  privacy: {
    heading: "データの扱い",
    body: "録音も文字起こしも議事録も、手元のパソコンに保存されます。外部のサービスへは、送ると決めたときにだけ届きます。",
    alt: "録音・文字起こし・議事録は手元のパソコンに保存され、送ると決めたときだけ外部のサービスに届く。",
    local: { title: "手元のパソコンに保存", items: ["録音", "文字起こし", "議事録"] },
    remote: {
      title: "送ると決めたときだけ外へ",
      items: ["Notion・Slack に送る", "ChatGPT・Claude で開く", "自分の API キーで議事録を作る"],
    },
  },

  // 「作った人より」— @daichi-hotta 本人の文章（2026-12-19）
  about: {
    heading: "作った人より",
    paragraphs: [
      "もともとミーティングノートや議事録の作成には、サブスクの有料ツールを使っていましたが、毎月のコストがかさむのが悩みでした。",
      "一方で、手元で動く AI（ローカルLLM）の性能が日々向上しているのを見て、「これくらいの機能なら課金せずに実現できるのでは」と考えるようになりました。",
      "自分の支出を抑えるだけでなく、こうした便利な機能をより安価に多くの人へ届けたいという思いから開発しています。",
    ],
    author: { name: "daichi-hotta", href: "https://github.com/daichi-hotta" },
    authorNote: "個人で開発しています",
  },

  faq: {
    heading: "よくある質問",
    items: [
      {
        q: "本当に無料ですか？",
        a: "はい。自分の API キーでクラウドの AI を使ったときだけ、その分の料金がかかります。",
      },
      {
        q: "ネットがなくても使えますか？",
        a: "はい。最初に AI のモデル（数 GB）をダウンロードしたあとは、オフラインで動きます。",
      },
    ],
  },

  download: {
    heading: "mojiroku をダウンロード",
    os: "macOS",
    meta: ["Apple Silicon（M1 以降）・ macOS 11 以降 ・ 約 12 MB", "日本語と英語の会議に対応"],
    cta: { label: "macOS 版をダウンロード", href: "/download" },
  },

  footer: {
    ariaLabel: "フッター",
    copyright: "mojiroku",
    links: [
      { label: "プライバシーポリシー", href: "/privacy/" },
      { label: "GitHub", href: "https://github.com/daichi-hotta/mojiroku" },
    ],
  },
};

export default ja;
