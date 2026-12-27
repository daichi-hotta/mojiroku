// Keep bilingual privacy copy separate from marketing text.
//
// Google OAuth review requires a dedicated linked policy.
//
// Keep disclosures aligned with the implementation when adding destinations.
//
// Use Japanese as the type source for English.

export interface PolicySection {
  heading: string;
  /** Optional paragraphs */
  body: string[];
  /** Optional bullets */
  bullets: string[];
}

export interface EgressRow {
  /** Destination host */
  host: string;
  /** Request trigger */
  when: string;
  /** Data sent */
  what: string;
  /** Default or user-initiated */
  trigger: string;
}

export interface PrivacyPolicyCopy {
  meta: { title: string; description: string };
  title: string;
  updated: string;
  lead: string[];
  summary: { heading: string; bullets: string[] };
  stored: PolicySection;
  egress: {
    heading: string;
    body: string[];
    columns: { host: string; when: string; what: string; trigger: string };
    rows: EgressRow[];
    note: string;
  };
  /** Explain cross-meeting voiceprints as potentially biometric data. */
  voiceprint: PolicySection;
  /** Cover other meeting participants as well as the user. */
  others: PolicySection;
  /** Operator-run Slack and Notion OAuth broker. */
  broker: PolicySection;
  google: PolicySection;
  /** Disclose information received by the operator and its purposes. */
  purposes: PolicySection;
  notCollected: PolicySection;
  /** Explain retention and excluded uses. */
  retention: PolicySection;
  /** Outline safeguards under Article 32(1)(4). Provide details on request. */
  security: PolicySection;
  /**
   * Requests and complaints under Articles 32 and 33 of Japan's privacy law.
   *
   * External review on August 29, 2026 removed an isolated GDPR complaints clause that could imply full compliance. The policy addresses Japan and Google requirements. Revisit the whole section, including legal basis, rights and representation, before targeting the EU.
   */
  rights: PolicySection;
  /** macOS permissions, minors and governing law */
  misc: PolicySection;
  deletion: PolicySection;
  website: PolicySection;
  changes: PolicySection;
  contact: {
    heading: string;
    /** Operator name under Article 32. No address listed given minimal retained personal data. */
    operatorLabel: string;
    operator: string;
    emailLabel: string;
    email: string;
    body: string[];
    linkLabel: string;
    linkHref: string;
  };
  backLabel: string;
}

const APP_DIR = "~/Library/Application Support/com.daichihotta.mojiroku";
// Up to v0.13.0, and later if the folder could not move (ADR-0079). This page is for every version.
const OLD_APP_DIR = "~/Library/Application Support/com.daichi0812.mojiroku";
const ISSUES = "https://github.com/daichi-hotta/mojiroku/issues";
// Use an already public contact address.
const EMAIL = "daichi8120@gmail.com";

export const ja: PrivacyPolicyCopy = {
  meta: {
    title: "プライバシーポリシー | mojiroku",
    description:
      "mojiroku が扱うデータと、端末の外へ出る場面をすべて明記します。録音・文字起こし・要約は既定でこの Mac の中だけに保存されます。",
  },
  title: "プライバシーポリシー",
  updated: "最終更新: 2026年12月27日",
  lead: [
    "mojiroku は、録音・文字起こし・要約をあなたの Mac の中だけで完結させるデスクトップアプリです。開発・運営は個人が行っています（以下「当方」）。",
    "**アプリから、会議の音声・文字起こし・要約が当方へ自動的に送信されることはありません。**受け取る仕組みを作っていないためです。",
    "当方が運用しているサーバーは mojiroku.com の 1 つだけです。Slack・Notion 連携のための中継（OAuth ブローカー）と、アプリの配布・更新情報の配信を行っています。中継する情報と保存の有無は、以下で説明します。",
    "このページは、mojiroku が何を保存し、どういうときに何が端末の外へ出るのかを、実装に即して書いたものです。アプリのソースは AGPL-3.0 で公開しているので、ここに書いてあることは自分で確かめられます。",
  ],
  summary: {
    heading: "このポリシーの要点",
    bullets: [
      "アカウント登録もログイン機能もなく、アプリの利用に伴って氏名やメールアドレスを取得することはありません。",
      "録音・文字起こし・要約・話者情報・**声の特徴量**は、あなたの Mac の中にだけ保存されます。",
      "利用状況として数えるのは、更新確認とダウンロードの回数と、`?ref=` の付いたリンクからこのサイトへ来た回数だけです。更新確認では、1 回ごとに日時・アプリのバージョン・OS と CPU の種類を記録します。ダウンロードでは、1 回ごとに日時とバージョンを記録し、サイトからのダウンロードなら自動プログラム（ボット）らしいアクセスかどうかも記録します。`?ref=` の付いたリンクについては、下の「このウェブサイトについて」で説明します。IP アドレスや個人・端末を識別する情報は保存しません。クラッシュレポートの送信は行っていません。",
      "会議の内容が端末の外へ出るのは、下の表にある場面だけです。ほとんどはあなたが操作したときだけ動きます。",
      "Slack・Notion 連携の認可だけは当方の中継サーバーを経由します。Google カレンダーは経由しません。",
      "会議には同席者の声も入ります。**録音してよいかの確認は、あなたの責任**です。",
    ],
  },
  stored: {
    heading: "端末に保存されるもの",
    body: [
      `録音した音声、文字起こし、翻訳、要約、議事録、話者、アクションアイテム、処理ジョブは、${APP_DIR} の中の SQLite データベースと音声ファイルとして保存されます。文字起こしと要約に使う AI モデルも同じ場所に置かれます。バージョン 0.13.0 までの保存先は ${OLD_APP_DIR} です。新しいバージョンを初めて起動すると中身が新しい場所へ移り、元の場所には新しい場所へのリンクだけが残ります。移せなかったときは、元の場所を使い続けます。`,
      "API キーと連携トークンは、設定ファイルではなく macOS のキーチェーンに保管します。",
    ],
    bullets: [
      "保存先はすべてあなたの Mac の中で、運営者は参照できません。",
      "音声入力（ほかのアプリに声で入力する機能）は、入力した文章、日時、入力先のアプリの名前と、その音声を、履歴としてあなたの Mac の中にだけ保存します。音声は 3 日たつと削除します（そのとき mojiroku が動いていなければ、次に起動したときに削除します）。文章は、あなたが消すまで残ります。履歴は音声入力の設定でオフにできます。パスワードの入力中だと macOS が知らせているときは、保存しません。",
      "音声入力で文章を入れるときに、macOS のクリップボードを使います。",
      "バックアップやクラウド同期は行いません（Time Machine や iCloud の対象になるかは、あなたの macOS の設定次第です）。",
    ],
  },
  egress: {
    heading: "端末の外へ出る場面",
    body: [
      "mojiroku のアプリケーションコードが意図的に行う外部通信は、次のとおりです。2026年8月29日時点のソースコードを走査して網羅的に列挙しました。例外は「接続した AI アプリの提供元」の行で、これは mojiroku ではなく、あなたが接続したアプリが行う通信です。",
    ],
    columns: {
      host: "宛先",
      when: "発生する場面",
      what: "送られるもの",
      trigger: "実行の条件",
    },
    rows: [
      {
        host: "huggingface.co",
        when: "AI モデルの取得（初回起動時と、そのあと別のモデルが必要になったとき）",
        what: "会議のデータは送りません（モデルの取得のみ）",
        trigger: "自動",
      },
      {
        host: "mojiroku.com / github.com",
        when: "アプリの更新確認とダウンロード",
        what: "会議のデータは送りません。更新確認では、使っているアプリのバージョンと、OS と CPU の種類を送ります。mojiroku.com は回数を数えるために、これを日時とあわせて 1 回ごとに記録します。IP アドレスや識別子は保存しません（バージョンの比較は端末内で行います）",
        trigger: "自動",
      },
      {
        host: "mojiroku.com（OAuth ブローカー）",
        when: "Slack または Notion の連携を有効にしたとき",
        what: "認可コードと、その交換で得た Slack の Webhook URL / Notion のアクセストークン。**議事録や会議の内容は経由しません**",
        trigger: "設定で有効にしたとき",
      },
      {
        host: "accounts.google.com / oauth2.googleapis.com / www.googleapis.com",
        when: "Google カレンダー連携を有効にしたとき",
        what: "認可の要求とトークンの更新。予定の取得（受信のみ）",
        trigger: "設定で有効にしたとき",
      },
      {
        host: "calendar.google.com",
        when: "旧方式の限定公開 iCal URL を設定しているとき",
        what: "その URL への取得要求（受信のみ）",
        trigger: "設定で有効にしたとき",
      },
      {
        host: "api.anthropic.com / api.openai.com",
        when: "クラウド要約（BYOK）を選んで、要約またはタイトルの生成を実行したとき",
        what: "対象になる文字起こしの本文と、要約テンプレートの指示（自分で書いたものを含む）",
        trigger: "既定はオフ。自分の API キーを設定したときだけ",
      },
      {
        host: "api.notion.com / www.notion.so",
        when: "Notion へ書き出すボタンを押したとき",
        what: "書き出す議事録（要約と文字起こし）",
        trigger: "操作するたび",
      },
      {
        host: "hooks.slack.com",
        when: "Slack へ送るボタンを押したとき",
        what: "送信する議事録",
        trigger: "操作するたび",
      },
      {
        host: "chatgpt.com / claude.ai",
        when: "「ChatGPT で開く」「Claude で開く」を押したとき",
        what: "**タイトルと、話者の名前が入った文字起こしのプロンプト**。クリップボードへコピーし、あなたが貼り付けて渡します。**URL には載せません**",
        trigger: "操作するたび",
      },
      {
        host: "接続した AI アプリの提供元（Claude なら Anthropic）",
        when: "Claude Desktop などを MCP で接続し、そのアプリが会議を調べたとき",
        what: "そのアプリが読み取った内容（会議のタイトル・日時・長さ、話者の名前、要約、決まったこと、やることとその担当者・期限、文字起こし）。mojiroku はこの Mac の中でアプリに渡すだけで、そこから先はそのアプリが送ります",
        trigger: "設定で接続したとき。そのあとは mojiroku で操作しなくても渡ります",
      },
      {
        host: "docs.google.com",
        when: "フィードバックフォームを開いたとき",
        what: "アプリと macOS のバージョン、Mac の種別（URL の事前入力として載る）",
        trigger: "操作するたび。フォームの送信もあなたが押したときだけ",
      },
    ],
    note: "広告配信事業者・データブローカー・解析事業者へデータを渡すことはありません。なお、どのような HTTP 要求でも、接続元の IP アドレス・User-Agent・要求したファイル名は接続先から見えます（mojiroku に限らずインターネット通信一般の性質です）。また、配信に CDN やリダイレクトが使われるため、実際の接続先ホストが表の記載と一致しないことがあります。それぞれの宛先での取り扱いは各社のプライバシーポリシーに従い、いずれも日本国外の事業者です。ただし、接続した AI アプリの提供元は、あなたが選ぶアプリによって変わります。",
  },
  voiceprint: {
    heading: "声の特徴量（声紋）について",
    body: [
      "mojiroku は「誰が話したか」を分けるために、話者ごとの**声の特徴量**を計算します。ラベル文字列ではなく数値のベクトルで、`speaker_embeddings` テーブルに保存されます。",
      "話者ライブラリを使うと、この特徴量を過去の録音と照合して同じ人物を推定します。**会議をまたいで個人を識別できる情報**であり、地域によっては生体データとして特別な扱いを受けることがあります。取り扱いに注意が必要な情報として、ここに明記します。",
      "特徴量は端末内でのみ計算・保存・照合され、当方を含むいかなるサーバーへも送信しません。書き出し（Notion・Slack・PDF）にも含まれません。",
    ],
    bullets: [
      "録音を削除すると、その録音の特徴量と照合結果も一緒に削除されます（データベースの外部キー制約による連鎖削除）。",
      "話者ライブラリも、あなたの Mac の中にだけ保存されます。ただし話者に付いた名前は、上の表にある場面で、文字起こしなどと一緒に端末の外へ出ることがあります。",
      "話者分離を使わなければ、特徴量は作られません。",
    ],
  },
  others: {
    heading: "同席者（あなた以外の人）のデータについて",
    body: [
      "会議の録音には、あなた以外の人の声が入ります。その音声・発言内容・話者ラベル・声の特徴量も、上と同じくあなたの Mac の中にだけ保存され、当方には届きません。",
      "**録音してよいかどうかの確認は、あなたの責任で行ってください。** 国や地域によっては、通話や会議の録音に同席者全員の同意が必要です。mojiroku は同意の取得を代行しません。",
      "書き出しやクラウド要約を使うと、同席者の発言もその宛先へ渡ります。誰の情報を、どこへ出すのかを確認したうえで操作してください。AI アプリを MCP で接続すると、そのあとの会議も、アプリが調べたときに提供元へ渡ります。接続する前に、このことも確かめてください。",
    ],
    bullets: [
      "同席者から削除を求められた場合、その録音をアプリの履歴から削除してください。同じ名前が付いた録音がほかにもあれば、その人が話している録音は同じように削除し、声が似ていただけの別の人なら名前だけを消してください。ただし、作成済みの議事録や要約に入った名前は、話者の名前を消しても残ります。それも残さない場合は、その録音ごと削除してください。最後に、話者ライブラリに登録した名前も削除してください。当方が保持しているものはありません。",
    ],
  },
  broker: {
    heading: "Slack・Notion 連携の中継サーバーについて",
    body: [
      "Slack と Notion は、認可コードをトークンに交換する際に「アプリの秘密鍵」を必要とする方式（confidential client）しか認めていません。配布するアプリに秘密鍵を埋め込むと解析により取り出せてしまうため、mojiroku.com 上の中継（Cloudflare Worker）が交換だけを代行しています。",
      "この中継を通るのは、認可コードと、その交換で得た Slack の Webhook URL または Notion のアクセストークンだけです。**議事録・要約・文字起こし・音声は一切通りません。**書き出しの本文は、あなたの Mac から Slack / Notion へ直接送られます。",
      "中継のコードはデータベースもファイルストレージも持たず、通過した値を保存しません。受け取った結果はその場であなたの端末（127.0.0.1）へ転送され、以後は端末の macOS キーチェーンに保管されます。ただし基盤である Cloudflare 側には接続元 IP や時刻などのアクセスログが存在し、その取り扱いは Cloudflare のポリシーに従います。",
    ],
    bullets: [
      "**Google カレンダーはこの中継を経由しません。** 端末が Google と直接やり取りします（PKCE + loopback）。",
      "中継のソースコードも同じリポジトリで公開しています（`landing/worker/index.ts`）。",
      "連携を使わなければ、この中継に接続することはありません。",
    ],
  },
  google: {
    heading: "Google カレンダーのデータについて",
    body: [
      "mojiroku が Google に求める権限は `calendar.events.readonly`（予定の閲覧）ひとつだけです。予定の作成・変更・削除はできません。",
      "使うのは、直近の予定のタイトル・開始と終了の時刻・種類（通常の予定か、不在や集中時間など）・場所・説明・ビデオ会議のリンク・繰り返しの予定かどうかと、主催者と招待された人の情報（名前、メールアドレス、あなた以外の人がいるか、辞退したか）です。",
      "用途は次の 6 つです。これからの予定をアプリの画面に出すこと、会議の開始時刻に「録音しますか」と通知を出すこと、録音のタイトルに予定名を補完すること、招待された人の名前を録音の「参加者」の候補として出すこと、候補から選ばれた名前を文字起こしで正しく書くこと、その名前を話者の名前や、議事録・要約、録音への質問の答えに使うことです。場所・説明・リンクと、招待された人の名前以外の情報は、その予定が会議かどうか、オンラインか対面かを見分けることと、候補に出す人を選ぶことだけに使います。会議ではない予定では通知を出しません。",
      "取得した予定は、上の用途のためにメモリ上で使うだけで、次の 3 つの場合を除いて保存しません。録音を作ると、その録音のタイトルとして予定名があなたの Mac の中に残ることがあります。候補の中からあなたが選んだ人の名前は、その録音の参加者としてあなたの Mac の中に残ります。選んだ名前は、文字起こしで名前を正しく書くために、あなたの Mac の中の AI にも渡します。その名前を話者に付けると、話者の名前として残り、あなたの Mac の中で作る議事録や要約、録音への質問の答えにも使います。同時に話者ライブラリにも登録した場合は、録音を削除しても、話者ライブラリから削除するまで残ります。声がはっきり似た話者には、ほかの録音でもその名前が自動で付くことがあり（設定でオフにできます）、付いた名前はその録音に残ります。招待された人のメールアドレスは保存しません。繰り返しの予定で、録音のしかたや「今後聞かない」を選ぶと、次の回でも同じ扱いにするために、予定名・繰り返しを見分ける ID・選んだ内容があなたの Mac の中に残ります（最大 200 件。超えると古いものから消えます）。",
      "**Google から取得したデータを当方のサーバーへ送信することはありません。**認可も予定の取得も、あなたの端末が Google と直接行います（PKCE + loopback リダイレクト）。前節の Slack・Notion 用の中継サーバーは、Google のデータには一切関与しません。当方が mojiroku を通じてあなたの予定を閲覧することはできません。",
      "⚠️ ただし、予定名が録音のタイトルになった議事録を Notion や Slack へ書き出したり、「ChatGPT で開く」「Claude で開く」で渡したりすると、**そのタイトルも相手に渡ります**。候補から選んだ名前が話者の名前になっている場合は、Notion や Slack へ書き出す議事録と、「ChatGPT で開く」「Claude で開く」で渡る文字起こしに、その名前も入ります。ここまでは、あなたが操作したときだけ起きます。",
      "Claude Desktop などの AI アプリを MCP で接続すると、そのアプリが会議を調べるたびに、タイトルと話者の名前もそのアプリの提供元（Claude なら Anthropic）へ渡ることがあります。接続するかどうかはあなたが決め、いつでも解除できます。Claude Desktop は、mojiroku で解除したあとに再起動すると、会議を読めなくなります。Claude Code のようにコマンドで接続したアプリは、そのアプリの側で解除してください。",
    ],
    bullets: [
      "アクセストークンとリフレッシュトークンは macOS のキーチェーンに保管します。",
      "アプリの「連携を解除」を押すと、保存されたトークンは削除されます。Google アカウント側からも取り消せます。",
      "mojiroku による Google ユーザーデータの取り扱いは、Limited Use requirements を含む Google API Services User Data Policy に準拠します。取得したデータは、上に挙げたアプリ内機能の提供のためだけに使います。上に書いたとおり、あなたが選んだサービスへあなたの操作や接続で渡す場合を除いて、第三者へ移転しません。広告には一切使いません。",
    ],
  },
  purposes: {
    heading: "当方が取得・保存する情報と、その利用目的",
    body: [
      "アプリは端末内で完結するので、あなたの会議データが当方に届くことはありません。当方の手元に届くのは、あなたが自分から送ったものと、個人を識別しない回数の記録だけです。",
    ],
    bullets: [
      "**問い合わせのメール**。送信元のメールアドレスと本文、およびあなたが任意で書いた情報です。利用目的は、問い合わせへの回答と不具合の調査です。",
      "**フィードバックフォームの回答**（Google フォーム）。用途・Mac の種別・macOS のバージョン・ターミナルの利用頻度と、自由記述です。フォームでは氏名もメールアドレスも取得しておらず、Google アカウントでのログインも求めていないため、**通常、当方は回答者を識別できません**（自由記述にご自身で書かれた場合を除きます）。利用目的は、不具合の切り分けと機能の優先順位づけです。",
      "**GitHub の Issue やコメント**。あなたが自分で書き込んだ内容です。利用目的は、不具合の対応と機能の検討です。GitHub 上での取り扱いは GitHub のプライバシーポリシーに従います。",
      "**このサイトの閲覧数**（Cloudflare Web Analytics）。当方が確認できるのは、個人を識別しない集計データです。利用目的は、どのページが読まれているかを把握することです。",
      "**更新確認とダウンロードの回数、`?ref=` の付いたリンクからの訪問の回数**。個人を識別しない記録です。利用目的は、どのくらい使われているかと、どこに載せたリンクが読まれ、ダウンロードにつながったかを知ることです。",
    ],
  },
  retention: {
    heading: "保存期間と、当方が行わないこと",
    body: [
      "問い合わせのメールとフィードバックの回答は、対応と改善に必要な期間だけ保持し、必要がなくなった時点で削除します。GitHub の Issue は公開の記録として残ります。",
      "更新確認・ダウンロード・`?ref=` の付いたリンクからの訪問の記録は、3 か月で自動的に消えます。",
      "このほかに、Slack・Notion の連携では認可コードとトークンが当方の中継サーバーを**経由**しますが、そこには保存しません（前の節を参照）。",
    ],
    bullets: [
      "取得した情報を、広告・プロファイリング・第三者への販売に使うことはありません。",
      "本人の同意なく第三者へ提供することはありません（法令に基づく場合を除きます）。",
    ],
  },
  notCollected: {
    heading: "収集していないもの",
    body: [],
    bullets: [
      "アカウント情報（登録もログインもありません）",
      "行動ログや、個人・端末を識別できる利用状況（更新確認、ダウンロード、`?ref=` の付いたリンクからの訪問は、回数だけを数えています）",
      "クラッシュレポートの自動送信",
      "位置情報、連絡先、広告 ID",
      "録音や文字起こしの内容（運営者が受け取る仕組みがありません）",
    ],
  },
  deletion: {
    heading: "データの削除",
    body: [
      "アプリが扱うデータはすべてあなたの端末にあるので、削除もあなたの手元で完結します。**アプリ本体を消すだけでは残るものがある**ので、順番に消してください。",
    ],
    bullets: [
      "**個別の録音・議事録**は、アプリの履歴から削除できます。音声ファイル、文字起こし、要約、話者、声の特徴量が一緒に消えます。",
      "**音声入力の履歴**は、アプリの音声入力のページから、1 件ずつ、またはすべてまとめて削除できます。文章と音声が一緒に消えます。",
      "**連携トークンと API キー**は、アプリの「連携を解除」または設定から削除できます。⚠️ これは**端末に保管したトークンを消すだけ**で、Slack・Notion・Google 側の認可は取り消されません。各サービスの設定画面から取り消してください。",
      `**すべて消す場合**は、①アプリ内で各連携を解除し API キーを削除 → ②アプリを削除 → ③ ${APP_DIR} と ${OLD_APP_DIR} を、あるものはどちらも削除（名前が com.daichihotta.mojiroku.unused で始まるフォルダがあれば、それも削除）、の順に行ってください。②③ だけではキーチェーンの項目が残ります。アプリから削除できないときは、macOS の「キーチェーンアクセス」で com.daichihotta.mojiroku と com.daichi0812.mojiroku を検索し、見つかった項目を削除してください。`,
    ],
  },
  security: {
    heading: "安全管理措置",
    body: [
      "アプリ側の措置は次のとおりです。API キーと連携トークンは平文の設定ファイルではなく macOS のキーチェーンに保管します。録音と議事録は端末内の SQLite とファイルに保存され、外部へ同期しません。",
      "当方が受け取った情報（問い合わせのメール、フィードバックの回答）については、アクセスできる者を当方本人に限定し、利用する各サービスのアカウントに適切な認証を設定しています。",
      "具体的な内容は、下の連絡先へ問い合わせいただければ遅滞なく回答します。",
    ],
    bullets: [],
  },
  rights: {
    heading: "利用者の権利と請求の手続き",
    body: [
      "アプリが扱うデータはすべてあなたの端末にあるので、内容の確認も削除も当方を通さずに行えます（前の節を参照）。",
      "当方が取得した情報（問い合わせのメール、フィードバックの回答、Issue のやりとり）については、利用目的の通知・開示・訂正・追加・削除・利用停止・第三者提供の停止の請求を受け付けます。下の連絡先へ、請求の対象となる情報を特定できる形でご連絡ください。手数料はかかりません。",
      "ただしフィードバックの回答からは、通常、回答者を特定できません。そのため、回答の内容を指定していただけない限り、対象を絞り込めないことがあります。",
      "当方の住所は、個人が運営しているため公開していません。**本人からの求めに応じて遅滞なく回答します**ので、必要な場合は下の連絡先へご連絡ください。",
    ],
    bullets: [
      "このポリシーやデータの取り扱いについての苦情も、下の連絡先で受け付けます。",
    ],
  },
  misc: {
    heading: "そのほか",
    body: [],
    bullets: [
      "**macOS の権限**: 要求するのは 4 つです。マイク（録音と音声入力のため）、画面とシステムオーディオの収録（会議モードで通話相手の音声を端末内で文字起こしするため）、通知（会議の開始時に録音を促すため。拒否しても通知が出ないだけで、ほかの機能は通常どおり動きます）、アクセシビリティ（macOS 27.3 からの名前は「システムとアプリの保護の上書き」です。音声入力で、設定したキーが押されたことを知り、使っているアプリのカーソル位置に文章を入れるため。音声入力をオンにしたときだけ要求します）。macOS のカレンダーへのアクセス権限は要求しません（予定は Google の API から取得します）。",
      "**未成年の利用**: 13 歳未満の方の利用を想定しておらず、意図的に情報を取得することはありません。",
      "**国外への移転**: このポリシーに挙げた通信先（Cloudflare・GitHub・Google・Anthropic・OpenAI・Hugging Face・Slack・Notion）はいずれも日本国外の事業者です。それぞれの国の制度と各社のポリシーに従って取り扱われます。ほかの AI アプリを接続した場合の提供元は、そのアプリのポリシーで確かめてください。",
      "**準拠法**: このポリシーは日本法に従って解釈されます。",
    ],
  },
  website: {
    heading: "このウェブサイトについて",
    body: [
      "mojiroku.com では、閲覧数の把握のために Cloudflare Web Analytics を使っています。Cookie を使わず、個人を識別する情報も、閲覧者を横断して追跡する識別子も収集しません。",
    ],
    bullets: [
      "広告は掲載していません。広告目的のトラッカーも入れていません。",
      "アプリのダウンロードと更新ファイルは mojiroku.com から配信します。回数を数えるために、1 回ごとに日時とバージョンを記録し、サイトからのダウンロードなら自動プログラム（ボット）らしいアクセスかどうかも記録します。IP アドレスや識別子は保存しません。一部の版は GitHub Releases から配信され、その際は GitHub のプライバシーポリシーが適用されます。",
      "当方が記事や投稿に載せるリンクには、`?ref=zenn` のように、載せた場所の名前を付けることがあります。そのリンクからこのサイトへ来たときと、続けてダウンロードしたときに、1 回ごとに日時とその名前、自動プログラムらしいアクセスかどうかを記録します。名前は載せた場所や投稿ごとに付け、人ごとには分けません。Cookie は使わず、IP アドレスや識別子も保存しません。",
    ],
  },
  changes: {
    heading: "このポリシーの変更",
    body: [
      "内容を変更した場合は、このページの最終更新日を改めます。通信先が増える変更を行うときは、上の表を必ず更新します。",
      "このページの変更履歴は、ソースリポジトリの Git 履歴として公開されています。",
    ],
    bullets: [],
  },
  contact: {
    heading: "運営者と連絡先",
    operatorLabel: "運営者",
    operator: "堀田 大智（Hotta Daichi）",
    emailLabel: "連絡先",
    email: EMAIL,
    body: [
      "mojiroku は個人が開発・運営しています。",
      "このポリシーやデータの扱いについての質問、開示等の請求、苦情は、上のアドレスで受け付けています。",
      "不具合の報告や機能の要望も、同じアドレスかアプリ内のフィードバックフォームからお寄せください。GitHub の Issue は誰でも閲覧できますが、**新規の作成は共同作業者に限っています**。",
    ],
    linkLabel: "GitHub の Issue を見る",
    linkHref: ISSUES,
  },
  backLabel: "トップへ戻る",
};

export const en: PrivacyPolicyCopy = {
  meta: {
    title: "Privacy Policy | mojiroku",
    description:
      "Everything mojiroku stores, and every case where data leaves your Mac. Recordings, transcripts and summaries stay on your device by default.",
  },
  title: "Privacy Policy",
  updated: "Last updated: 27 December 2026",
  lead: [
    "mojiroku is a desktop app that records, transcribes and summarises meetings entirely on your Mac. It is developed and operated by one individual (\"we\" below).",
    "**The app never automatically sends your meeting audio, transcripts or summaries to us.** We built no mechanism to receive them.",
    "We operate exactly one server, mojiroku.com. It relays the Slack and Notion authorisation (an OAuth broker) and serves the app downloads and update information. What passes through it, and what it does not store, is described below.",
    "This page describes what mojiroku stores and exactly when data leaves your device, based on the actual implementation. The source is published under AGPL-3.0, so you can verify every statement here yourself.",
  ],
  summary: {
    heading: "In short",
    bullets: [
      "There is no account and no sign-in, and using the app never gives us your name or email address.",
      "Recordings, transcripts, summaries, speaker data and **voice embeddings** are stored only on your Mac.",
      "The only usage we count is the number of update checks and downloads, and how often someone comes to this site through a link with `?ref=`. For each update check we record the date and time, the app version, and the OS and CPU type. For each download we record the date and time and the version, and for downloads from this site also whether the request looks automated (a bot). Links with `?ref=` are explained under \"About this website\" below. We store no IP address and nothing that identifies a person or a device. No crash reports are sent.",
      "Your meeting content leaves the device only in the cases listed in the table below, and most of them only when you act.",
      "Only the Slack and Notion authorisation passes through a relay we operate. Google Calendar does not.",
      "Meetings contain other people's voices. **Checking that recording is permitted is your responsibility.**",
    ],
  },
  stored: {
    heading: "What is stored on your device",
    body: [
      `Recorded audio, transcripts, translations, summaries, minutes, speakers, action items and processing jobs are stored as a SQLite database and audio files under ${APP_DIR}. The AI models used for transcription and summarisation are kept in the same place. Up to version 0.13.0 that place is ${OLD_APP_DIR}. The first start of a newer version moves everything to the new place and leaves only a link to it at the old one. If the move fails, the app goes on using the old place.`,
      "API keys and integration tokens are stored in the macOS Keychain rather than in a settings file.",
    ],
    bullets: [
      "All of it stays on your Mac; we cannot access any of it.",
      "Dictation (typing into other apps by voice) keeps a history on your Mac only: the text, the date and time, the name of the app it went into, and the audio. The audio is deleted after 3 days, or the next time mojiroku starts if it was not running then. The text stays until you delete it. You can turn the history off in the dictation settings. Nothing is saved while macOS reports that a password is being typed.",
      "Dictation uses the macOS clipboard to put the text into the other app.",
      "We perform no backup and no cloud sync (whether Time Machine or iCloud picks these files up depends on your own macOS settings).",
    ],
  },
  egress: {
    heading: "When data leaves your device",
    body: [
      "These are the only cases in which mojiroku talks to the network. The list was derived mechanically from the source code as of 29 August 2026. The row about the provider of an AI app you connect is an addition: there the app you connected does the sending, not mojiroku.",
    ],
    columns: {
      host: "Destination",
      when: "When it happens",
      what: "What is sent",
      trigger: "Condition",
    },
    rows: [
      {
        host: "huggingface.co",
        when: "Downloading AI models, on first launch and later when another model is needed",
        what: "No meeting data is sent (model download only)",
        trigger: "Automatic",
      },
      {
        host: "mojiroku.com / github.com",
        when: "Checking for and downloading app updates",
        what: "No meeting data is sent. An update check sends the app version and the OS and CPU type in use. To count update checks, mojiroku.com records these for each check, with the date and time. It stores no IP address or identifier (the version comparison happens on your Mac)",
        trigger: "Automatic",
      },
      {
        host: "mojiroku.com (OAuth broker)",
        when: "When you enable the Slack or Notion integration",
        what: "The authorisation code, and the Slack webhook URL / Notion access token obtained by exchanging it. **No minutes or meeting content passes through**",
        trigger: "When you enable it in settings",
      },
      {
        host: "accounts.google.com / oauth2.googleapis.com / www.googleapis.com",
        when: "When you enable Google Calendar",
        what: "Authorisation requests and token refreshes; fetching events (receive only)",
        trigger: "When you enable it in settings",
      },
      {
        host: "calendar.google.com",
        when: "If you use the older secret iCal URL method",
        what: "A fetch request to that URL (receive only)",
        trigger: "When you enable it in settings",
      },
      {
        host: "api.anthropic.com / api.openai.com",
        when: "When you make a summary or generate a title with a cloud model (BYOK)",
        what: "The transcript text, and the instruction of the summary template, including one you wrote yourself",
        trigger: "Off by default; only after you set your own API key",
      },
      {
        host: "api.notion.com / www.notion.so",
        when: "When you press the export-to-Notion button",
        what: "The minutes being exported (summary and transcript)",
        trigger: "Every time you act",
      },
      {
        host: "hooks.slack.com",
        when: "When you press the send-to-Slack button",
        what: "The minutes being sent",
        trigger: "Every time you act",
      },
      {
        host: "chatgpt.com / claude.ai",
        when: "When you press Open in ChatGPT / Open in Claude",
        what: "**A prompt containing the title and the transcript with the speaker names.** It is copied to your clipboard for you to paste. **It is never placed in the URL**",
        trigger: "Every time you act",
      },
      {
        host: "The provider of an AI app you connect (Anthropic for Claude)",
        when: "When you connect Claude Desktop or another app through MCP and that app looks up a meeting",
        what: "What that app reads: the title, date and length of meetings, speaker names, summaries, decisions, to-dos with their owners and due dates, and transcripts. mojiroku only hands it to the app on your Mac; the app sends it on",
        trigger: "Once you connect the app; from then on without any action in mojiroku",
      },
      {
        host: "docs.google.com",
        when: "When you open the feedback form",
        what: "App and macOS version and Mac type, pre-filled into the form URL",
        trigger: "Every time you act; the form is only submitted if you submit it",
      },
    ],
    note: "We never pass data to advertising networks, data brokers or analytics vendors. Note that with any HTTP request, the connecting IP address, User-Agent and requested filename are visible to the destination server — a property of internet communication generally, not something specific to mojiroku. Because CDNs and redirects are involved, the host actually contacted may differ from the entry above. Each destination handles data under its own privacy policy, and all of them are companies outside Japan. The exception is the provider of an AI app you connect, which depends on the app you choose.",
  },
  voiceprint: {
    heading: "Voice embeddings",
    body: [
      "To tell speakers apart, mojiroku computes a **voice embedding** for each speaker. It is a numeric vector rather than a label, stored in the `speaker_embeddings` table.",
      "If you use the speaker library, that embedding is matched against past recordings to suggest the same person. It is therefore information that **can identify an individual across meetings**, and in some jurisdictions it is treated as biometric data with special protections. We state this explicitly because it warrants care.",
      "Embeddings are computed, stored and matched on your device only. They are never sent to us or to any server, and they are not included in exports (Notion, Slack, PDF).",
    ],
    bullets: [
      "Deleting a recording also deletes its embeddings and match results (cascading foreign keys in the database).",
      "The speaker library is also stored only on your Mac. A name shown on a speaker, however, can leave your device together with the transcript, in the cases listed in the table above.",
      "If you do not use speaker diarization, no embedding is created.",
    ],
  },
  others: {
    heading: "Other people in the meeting",
    body: [
      "A meeting recording contains voices other than yours. Their audio, what they said, their speaker labels and their voice embeddings are stored only on your Mac, exactly as above, and never reach us.",
      "**Confirming that recording is permitted is your responsibility.** In some countries and regions, recording a call or meeting requires the consent of everyone present. mojiroku does not obtain that consent for you.",
      "If you use an export or a cloud summary, other people's words go to that destination too. Check whose information you are sending, and where, before you act. If you connect an AI app through MCP, later meetings also go to its provider whenever the app looks them up. Consider this before you connect one.",
    ],
    bullets: [
      "If someone asks you to delete their data, delete that recording from the app's history. If other recordings show the same name, delete those in which the person speaks too, and only clear the name where it is another person with a similar voice. Clearing a name does not remove it from minutes and summaries already made. To remove it there too, delete that recording as well. Then delete the name from the speaker library as well. We hold nothing of it.",
    ],
  },
  broker: {
    heading: "The relay used for Slack and Notion",
    body: [
      "Slack and Notion only support an exchange flow that requires an application secret (a confidential client). Embedding such a secret in a distributed app would let anyone extract it, so a small relay (a Cloudflare Worker) on mojiroku.com performs the exchange instead.",
      "Only two things pass through the relay: the authorisation code, and the Slack webhook URL or Notion access token obtained from it. **No minutes, summaries, transcripts or audio ever pass through it.** Exported content goes directly from your Mac to Slack or Notion.",
      "The relay code has no database and no file storage, and it retains nothing that passes through. The result is redirected straight back to your device (127.0.0.1) and is then kept in your macOS Keychain. Cloudflare, which hosts it, does keep edge access logs (source IP, timestamps) under its own policy.",
    ],
    bullets: [
      "**Google Calendar does not use this relay.** Your device talks to Google directly (PKCE with a loopback redirect).",
      "The relay's source is published in the same repository (`landing/worker/index.ts`).",
      "If you never use those integrations, your device never contacts the relay.",
    ],
  },
  google: {
    heading: "Google Calendar data",
    body: [
      "mojiroku requests a single Google permission: `calendar.events.readonly` (view events). It cannot create, modify or delete anything.",
      "For your upcoming events it uses the title, the start and end time, the type (a normal event, or for example out of office or focus time), the location, the description, the video call link, whether the event repeats, and information about the organiser and the people invited (their names and email addresses, whether anyone other than you takes part, and who declined).",
      "There are six uses: showing your upcoming events in the app, showing a notification asking whether to start recording when a meeting begins, pre-filling the recording's title with the event name, suggesting the names of the people invited as participants of the recording, spelling the names you choose right in the transcript, and using those names for the speakers, in minutes and summaries, and in answers to questions about a recording. The location, the description, the link and everything about the invited people other than their names are used only to tell whether an event is a meeting, whether it is online or in person, and whom to suggest. Events that are not meetings show no notification.",
      "Events are held in memory only, for the uses above, and are not saved, with three exceptions. If you start a recording, the event name may remain on your Mac as that recording's title. The names you choose from the suggestions remain on your Mac as participants of that recording. They are also given to the AI on your Mac that transcribes, so that it spells them right. If you give such a name to a speaker, it remains as that speaker's name and is used in minutes, summaries and answers to questions made on your Mac. If you add it to the speaker library at the same time, it remains there after the recording is deleted, until you delete it from the library. A speaker in another recording whose voice clearly matches can then get that name automatically (you can turn this off in settings), and the name remains in that recording. Email addresses of the people invited are not saved. If you choose how to record a repeating event, or choose not to be asked about it again, the event name, the ID of the series and your choice remain on your Mac so that the next occurrence is treated the same way (at most 200; beyond that, the oldest are removed).",
      "**We never transmit data obtained from Google to a server of ours.** Both the authorisation and the event fetch happen directly between your device and Google (PKCE with a loopback redirect). The Slack and Notion relay described above plays no part in handling Google data. We cannot read your events through mojiroku.",
      "⚠️ However, if an event name has been used as a recording title and you then export those minutes to Notion or Slack, or pass them on with Open in ChatGPT or Open in Claude, **that title goes to that service too**. If a name you chose from the suggestions is the name of a speaker, that name is also part of the minutes that you export to Notion or Slack, and of the transcript that you paste after pressing Open in ChatGPT or Open in Claude. All of this happens only when you act.",
      "If you connect Claude Desktop or another AI app through MCP, the title and the speaker names can also go to that app's provider (Anthropic for Claude) whenever the app looks up a meeting. You decide whether to connect an app, and you can disconnect it at any time. After you disconnect Claude Desktop in mojiroku, restart it, and it can no longer read your meetings. An app connected with a command, such as Claude Code, is disconnected in that app.",
    ],
    bullets: [
      "Access and refresh tokens are stored in the macOS Keychain.",
      "Pressing Disconnect in the app deletes the stored tokens. You can also revoke access from your Google Account.",
      "mojiroku's use of information received from Google APIs adheres to the Google API Services User Data Policy, including the Limited Use requirements. Data obtained is used solely to provide the in-app features described above. It is not transferred to third parties, except when you pass it to a service you chose, by an action or a connection described above. It is never used for advertising.",
    ],
  },
  purposes: {
    heading: "What we collect, and why",
    body: [
      "The app runs entirely on your device, so your meeting data never reaches us. What arrives on our side is only what you send us yourself, and counts that identify no one.",
    ],
    bullets: [
      "**Emails you send us**: your sending address, the body, and anything you choose to include. We use them to answer you and to investigate bugs.",
      "**Feedback form responses** (Google Forms): intended use, Mac type, macOS version, how often you use a terminal, plus free text. The form collects no name and no email address, and does not ask you to sign in with Google, so **we normally cannot identify who responded** (unless you write it in the free text yourself). We use them to diagnose bugs and to decide what to build next.",
      "**GitHub issues and comments** that you write yourself. We use them to fix bugs and consider features. What GitHub does with them is governed by GitHub's own privacy policy.",
      "**Page views on this site** (Cloudflare Web Analytics): what we can see is aggregate data that identifies no one. We use it to see which pages get read.",
      "**The number of update checks and downloads, and of visits through a link with `?ref=`**: counts that identify no one. We use them to see how much mojiroku is used, and which of the places we put a link in gets read and leads to downloads.",
    ],
  },
  retention: {
    heading: "Retention, and what we never do",
    body: [
      "Emails and feedback responses are kept only as long as needed to respond and improve, and deleted once they are no longer needed. GitHub issues remain as a public record.",
      "The records of update checks, downloads and visits through a link with `?ref=` are deleted automatically after three months.",
      "Separately, the Slack and Notion authorisation codes and tokens **pass through** our relay, but nothing is retained there (see above).",
    ],
    bullets: [
      "None of this is used for advertising, profiling, or sale to third parties.",
      "We do not disclose it to third parties without your consent, except where required by law.",
    ],
  },
  notCollected: {
    heading: "What we do not collect",
    body: [],
    bullets: [
      "Account details (there is no sign-up and no sign-in)",
      "Behavioural logs, or any usage data that identifies a person or a device (update checks, downloads and visits through a link with `?ref=` are only counted)",
      "Automatic crash reports",
      "Location, contacts or advertising identifiers",
      "The contents of your recordings or transcripts (no mechanism exists for us to receive them)",
    ],
  },
  deletion: {
    heading: "Deleting your data",
    body: [
      "Everything the app handles lives on your device, so deletion happens entirely in your hands. **Removing the app alone leaves some things behind**, so work through these in order.",
    ],
    bullets: [
      "**Individual recordings and minutes** can be deleted from the app's history. The audio, transcript, summary, speakers and voice embeddings go with them.",
      "**The dictation history** can be deleted on the Dictation page of the app, one entry at a time or all at once. The text and the audio go together.",
      "**Integration tokens and API keys** can be removed with Disconnect, or from Settings. ⚠️ This only deletes the tokens held on your device — it does **not** revoke the authorisation on Slack, Notion or Google. Revoke those from each service's own settings.",
      `**To remove everything**: (1) disconnect each integration and delete your API keys in the app, (2) delete the app, (3) delete ${APP_DIR} and ${OLD_APP_DIR}, whichever of them exist, and any folder there whose name starts with com.daichihotta.mojiroku.unused. Steps 2 and 3 alone leave Keychain entries behind. If the app cannot delete an entry, search for com.daichihotta.mojiroku and com.daichi0812.mojiroku in Keychain Access on your Mac and delete what you find.`,
    ],
  },
  security: {
    heading: "How we protect information",
    body: [
      "On the app side: API keys and integration tokens live in the macOS Keychain rather than a plaintext settings file. Recordings and minutes are stored in a local SQLite database and files, with no external sync.",
      "For what we do receive (emails and feedback responses), access is limited to the operator alone, and the accounts of the services involved are protected with appropriate authentication.",
      "If you would like the specifics, ask at the contact address below and we will answer without delay.",
    ],
    bullets: [],
  },
  rights: {
    heading: "Your rights, and how to exercise them",
    body: [
      "Everything the app handles lives on your device, so you can inspect or delete it without going through us (see the section above).",
      "For the information we do collect (emails, feedback responses and issue threads), you may request notification of purpose, access, correction, addition, deletion, suspension of use, or that we stop sharing it. Write to the address below in a way that identifies the information your request concerns. There is no fee.",
      "Note that we normally cannot identify who submitted a feedback response. Unless you can tell us what the response said, we may be unable to locate it.",
      "We do not publish a postal address, as mojiroku is run by an individual. **We will provide it without delay on request** — just ask at the contact address below.",
    ],
    bullets: [
      "Complaints about this policy or about how data is handled are welcome at the same address.",
    ],
  },
  misc: {
    heading: "Other points",
    body: [],
    bullets: [
      "**macOS permissions**: we request four. The microphone (for recording and dictation), screen and system audio recording (to transcribe the other party's audio on your Mac in meeting mode), notifications (to prompt you to record when a meeting starts — declining only means no notifications; everything else works normally), and accessibility (called System & App Protection Override since macOS 27.3; for dictation, to notice the key you chose and to put the text at the cursor of the app you are using — requested only when you turn dictation on). We do not request macOS calendar permission (events come from Google's API instead).",
      "**Minors**: mojiroku is not intended for children under 13, and we do not knowingly collect their information.",
      "**Transfers outside Japan**: every destination listed in this policy (Cloudflare, GitHub, Google, Anthropic, OpenAI, Hugging Face, Slack, Notion) is a company outside Japan, and handles data under the laws of its country and its own policy. If you connect another AI app, see the policy of that app for its provider.",
      "**Governing law**: this policy is interpreted under the laws of Japan.",
    ],
  },
  website: {
    heading: "About this website",
    body: [
      "mojiroku.com uses Cloudflare Web Analytics to count page views. It sets no cookies and collects no personally identifying information and no identifier that follows visitors across sites.",
    ],
    bullets: [
      "There is no advertising on this site, and no advertising trackers.",
      "App downloads and update files are served from mojiroku.com. To count them, we record the date and time and the version for each one, and for downloads from this site also whether the request looks automated (a bot). We store no IP address or identifier. Some versions are served from GitHub Releases, and GitHub's privacy policy applies to those requests.",
      "The links we put in articles and posts can carry the name of the place, such as `?ref=zenn`. When someone comes to this site through such a link, and when they go on to download the app, we record the date and time, that name, and whether the request looks automated. A name stands for a place or a post, never for a person. We set no cookie and store no IP address or identifier.",
    ],
  },
  changes: {
    heading: "Changes to this policy",
    body: [
      "If this policy changes, the last-updated date above changes with it. Any change that adds a network destination will also update the table above.",
      "The revision history of this page is public as the Git history of the source repository.",
    ],
    bullets: [],
  },
  contact: {
    heading: "Who runs mojiroku, and how to reach us",
    operatorLabel: "Operator",
    operator: "Hotta Daichi (堀田 大智)",
    emailLabel: "Contact",
    email: EMAIL,
    body: [
      "mojiroku is developed and operated by an individual.",
      "Questions about this policy, requests regarding your information, and complaints are all welcome at the address above.",
      "Bug reports and feature requests are welcome at the same address, or through the in-app feedback form. GitHub issues are readable by anyone, but **only collaborators can create new ones**.",
    ],
    linkLabel: "Browse the GitHub issues",
    linkHref: ISSUES,
  },
  backLabel: "Back to home",
};

const dict: Record<string, PrivacyPolicyCopy> = { ja, en };

/** Resolve unknown Astro locales safely. */
export function getPrivacyCopy(locale: string | undefined): PrivacyPolicyCopy {
  return dict[locale ?? "ja"] ?? ja;
}
