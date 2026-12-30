// Japanese landing copy defines the schema.
// Describe only shipped features. Avoid absolute claims about sending data or running servers.
// Mention the OS only in the download section. Ask the author before editing the personal note.

const ja = {
  layout: {
    ogImageAlt: "mojiroku — 声を文字に、会議を記録に。音声入力と会議の議事録づくりに使えるアプリ",
    skipLink: "本文へスキップ",
  },

  meta: {
    title: "mojiroku（もじろく）— 音声入力と会議の議事録に使える無料の文字起こしアプリ",
    description:
      "mojiroku は、話した言葉を文字にするアプリです。ほかのアプリへの音声入力と、会議の録音からの議事録づくりに使えます。文字起こし・要約・話者分けを自分のパソコンで行い、登録なし・無料で使えます。AI のモデルを入れたあとはオフラインでも動きます。",
  },

  nav: {
    ariaLabel: "メインナビゲーション",
    links: [
      { label: "できること", href: "#features" },
      { label: "よくある質問", href: "#faq" },
      { label: "GitHub", href: "https://github.com/daichi-hotta/mojiroku" },
    ],
    cta: { label: "ダウンロード", href: "#download" },
    // Link to the other language.
    langSwitch: { label: "English", href: "/en/" },
  },

  hero: {
    headline: ["声を文字に、", "会議を記録に。"],
    // One sentence per line.
    lead: [
      "mojiroku は、話した言葉を文字にするアプリです。",
      "ほかのアプリへの音声入力と、会議の議事録づくりに使えます。",
      "自分のパソコンだけで動き、アカウント登録なし・無料で使えます。",
    ],
    primaryCta: { label: "ダウンロード", href: "#download" },
    secondaryCta: { label: "できること", href: "#features" },
    // The films below the headline, in the order of its lines.
    tabs: ["音声入力", "会議の記録"],
  },

  // Descriptions of the films in the hero, and their controls.
  films: {
    label: "紹介動画",
    pause: "動画を止める",
    play: "動画を再生する",
    dictation: "メールの本文に、話した言葉が文章で入る動画。",
    meeting: "オンライン会議を録音して、文字起こしと議事録ができるまでの動画。",
  },

  features: {
    heading: "できること",
    // A part between { and } stays on one line.
    dictation: {
      title: "音声入力",
      body: "キーを押しながら話して離すと、カーソルの位置に文章が入ります。",
      sub: "メールやチャットなど、ほかのアプリでそのまま使えます。「えーと」「あのー」などの言い淀みは自動で省きます。",
      alt: "チャット、メモ、ブラウザーの順に、話した言葉が文章で入る動画。",
    },
    recording: {
      title: "録音",
      body: "マイクでも、オンライン会議の音声でも録音できます。会議にボットは入りません。",
      sub: "話しながら、リアルタイムで字幕や翻訳も出せます。音声ファイル{（mp3・wav・m4a など）}の読み込みにも対応しています。",
      alt: "会議の字幕が出て、となりに英語の翻訳が並ぶ動画。",
    },
    search: {
      title: "話者分けと検索",
      body: "誰が話したかを聞き分けて、名前をつけられます。キーワード検索もできます。",
      sub: "日本語と英語の会議に対応しています。",
      alt: "話者に名前をつけて、文字起こしを「アンケート」で検索する動画。",
    },
    minutes: {
      title: "議事録と書き出し",
      body: "要約・決まったこと・{次にやることを}まとめます。",
      sub: "Markdown・PDF・字幕ファイルで保存でき、Notion や Slack にも送れます。",
      alt: "議事録のやることに印をつけて、ファイルに書き出す動画。",
    },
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
    // `line` is the transcript line that a point comes from, counted from 0.
    decidedLabel: "決まったこと",
    decided: [{ text: "中間発表は実験の章を前に出し、背景は短くする。", line: 1 }],
    todoLabel: "やること",
    todos: [
      { text: "スライドの順番を入れ替える（佐藤・12/11 まで）", line: 2 },
      { text: "追加のアンケートを配る（鈴木・12/16 まで）", line: 3 },
    ],
  },

  privacy: {
    heading: "データの扱い",
    body: [
      "録音も文字起こしも議事録も、自分のパソコンの中に保存されます。",
      "自分で操作や設定をしないかぎり、外部へ送信されることはありません。",
    ],
    alt: "録音・文字起こし・議事録はパソコンの中に保存され、自分で操作したり、同期しているフォルダを保存先に選んだりしたときだけ外部のサービスに送られる。",
    local: { title: "パソコンの中に保存", items: ["録音", "文字起こし", "議事録"] },
    remote: {
      title: "自分で操作・設定したときだけ外部へ",
      items: ["Notion・Slack に送る", "ChatGPT・Claude で開く", "自分の API キーで議事録を作る", "同期しているフォルダに議事録やバックアップを保存する"],
    },
  },

  // Creator's note by @daichi-hotta.
  about: {
    heading: "作った人より",
    paragraphs: [
      "もともと議事録づくりに有料のサブスクを使っていましたが、毎月の出費が気になっていました。",
      "最近のローカル AI はかなり精度が上がってきたので、「手元のパソコンだけでも同じようなことができるのでは」と思い、作りはじめました。",
      "自分用に作ったツールですが、同じように感じている人にも無料で使ってもらえたらうれしいです。",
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
      {
        q: "安全に使えますか？",
        a: "アプリのソースコードをすべて GitHub で公開しているので、データの扱いを誰でも確かめられます。配布しているアプリは、マルウェアがないかを Apple が調べる「公証」を受けています。",
      },
      {
        q: "音声入力はどうやって始めますか？",
        a: "アプリの「音声入力」でオンにします。押すキーは、右\u00a0⌘ や fn などから選べます。",
      },
    ],
  },

  download: {
    heading: "mojiroku をダウンロード",
    // Lines of parts that each stay in one piece.
    meta: [["Apple Silicon（M1 以降）", "macOS 11 以降", "約 20 MB"], ["日本語・英語に対応"], ["翻訳はメモリ 16 GB 以上"]],
    cta: { label: "macOS 版をダウンロード", href: "/download" },
  },

  changelog: {
    meta: {
      title: "更新履歴 | mojiroku",
      description: "mojiroku 0.6.0 以降の各バージョンでの機能追加・改善と、不具合の修正内容をまとめています。",
    },
    title: "更新履歴",
    lead: "0.6.0 以降の各バージョンでの機能追加・改善と、不具合の修正内容です。アプリをお使いの場合は、新しいバージョンが公開されるとアプリ内でお知らせします。",
    versionsLabel: "バージョン",
    backLabel: "トップページに戻る",
  },
  footer: {
    ariaLabel: "フッター",
    copyright: "mojiroku",
    links: [
      { label: "使い方の例", href: "/use-cases/" },
      { label: "オープンソース", href: "/open-source/" },
      { label: "更新履歴", href: "/changelog/" },
      { label: "プライバシーポリシー", href: "/privacy/" },
      { label: "GitHub", href: "https://github.com/daichi-hotta/mojiroku" },
    ],
  },
};

export default ja;
