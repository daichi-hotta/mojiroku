// Keep bilingual privacy copy separate from marketing text.
//
// Google OAuth review requires a dedicated linked policy.
//
// Keep disclosures aligned with the implementation when adding destinations.
//
// Use Japanese as the type source for English.

/** A list between two paragraphs */
export interface PolicyList {
  numbered: boolean;
  items: string[];
}

/** A bullet with bullets of its own */
export interface NestedBullet {
  text: string;
  items: string[];
}

export interface PolicySection {
  heading: string;
  /** Optional paragraphs and lists, in reading order */
  body: (string | PolicyList)[];
  /** Optional bullets after the body */
  bullets: (string | NestedBullet)[];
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
  /** What differs in the app for Windows. The rest of the page is written for the Mac. */
  windows: PolicySection;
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
      "mojiroku が扱うデータと、端末の外へ送信される場面をすべて明記しています。録音・文字起こし・要約は、初期設定ではお使いの Mac 内にのみ保存されます。",
  },
  title: "プライバシーポリシー",
  updated: "最終更新：2026年12月30日",
  lead: [
    "mojiroku は、録音・文字起こし・要約をすべて Mac 内で完結させるデスクトップアプリです。個人が開発・運営しています（以下「当方」）。",
    "そもそもサーバー側で受け取る仕組みを設けていないため、会議の音声や文字起こし、要約がアプリから当方へ自動で送信されることはありません。",
    "当方が運用しているサーバーは mojiroku.com の1つだけです。Slack・Notion 連携の認可中継（OAuth ブローカー）と、アプリの配布・更新情報の配信、このウェブサイトの公開に使っています。中継する情報と保存の有無は、それぞれの項目で詳しく説明します。",
    "このページの内容は、実際の実装をもとに記載しています。アプリのソースコードは AGPL-3.0 で公開しており、記載どおりに動作しているかどなたでも確認できます。",
  ],
  summary: {
    heading: "このポリシーの要点",
    bullets: [
      "アカウント登録やログイン機能はなく、アプリの利用に伴って氏名やメールアドレスを取得することはありません。",
      "録音データ・文字起こし・要約・話者情報・声の特徴量は、すべてお使いの Mac 内にのみ保存されます。例外は、議事録を保存するフォルダやバックアップの保存先に、別の場所や同期サービスの中を選んだ場合だけです。",
      "利用状況として当方が集計しているのは、更新確認の回数、ダウンロード回数、`?ref=` 付きのリンクから本サイトへ訪問した回数だけです。更新確認では1回ごとに日時・アプリのバージョン・OS・CPU の種類を、ダウンロードでは日時とバージョンを記録します（サイト経由のダウンロード時は、ボットなどの自動アクセスらしいかどうかも記録します）。`?ref=` 付きのリンクの扱いは「このウェブサイトについて」をご覧ください。IP アドレスや、個人・端末を識別できる情報は保存しません。クラッシュレポートの送信も行っていません。このほか、Windows 版については Microsoft Store から統計・障害情報が提供されます（「Windows 版について」を参照）。",
      "アプリが会議の内容を端末の外へ送信するのは、次の表に挙げた場面に限られます。そのほとんどは、ご自身で操作したときだけ発生します。",
      "Slack・Notion 連携の認可のみ当方の中継サーバーを経由します。Google カレンダー連携は経由しません。",
      "会議には同席者の声も入ります。録音してよいかどうかの確認は、利用者の責任で行ってください。",
      "このページは Mac 版をもとに記載しています。Windows 版で異なる点は「Windows 版について」をご覧ください。",
    ],
  },
  stored: {
    heading: "端末に保存されるもの",
    body: [
      `録音した音声、文字起こし、翻訳、要約、議事録、録音に書いたメモ、録音に付けたタグ、参加者の名前、話者、アクションアイテム、処理ジョブは、\`${APP_DIR}\` 内の SQLite データベースと音声ファイルとして保存されます。文字起こしや要約に使う AI モデルも同じ場所に配置されます。`,
      `バージョン 0.13.0 までの保存先は \`${OLD_APP_DIR}\` です。新しいバージョンを初めて起動すると中身が新しい保存先へ移行され、元の場所には新しい場所へのリンクだけが残ります。移行できなかった場合は、元の場所をそのまま使い続けます。`,
    ],
    bullets: [
      "API キーと連携トークンは、設定ファイルではなく macOS のキーチェーンに保管します。",
      "保存先は、議事録やバックアップのために別の場所を選んだ場合を除き、すべてお使いの Mac 内に限られます。運営者から参照することはできません。",
      "録音に書いたメモは、アプリの画面での表示と履歴の検索にだけ使います。要約や質問への回答を作る AI、MCP で接続した AI アプリ、書き出しには渡しません。",
      "録音に付けたタグは、アプリの画面での表示と履歴の絞り込みに使うほか、Markdown での書き出しと、選んだフォルダに保存する議事録のファイルに入ります。AI や、MCP で接続した AI アプリには渡しません。",
      "設定でフォルダを選ぶと、議事録を作るたびに、タイトル・日付・長さ・録音の種類（マイク、会議、ファイル）・タグ・議事録・要約と文字起こし（話者名を含む）を Markdown ファイルとしてそのフォルダに保存し、内容が変わると更新します。履歴で録音を選んで、これまでの議事録を保存することもできます。初期設定ではどこにも保存しません。iCloud Drive などで同期しているフォルダを選ぶと、ファイルはその同期サービスにも送られます。",
      "音声入力（他アプリへ音声で入力する機能）では、入力した文章・日時・入力先アプリ名・音声を履歴として Mac 内にのみ保存します。音声は3日経過すると自動削除されます（その時点でアプリが起動していない場合は、次回起動時に削除されます）。文章は手動で削除するまで残ります。履歴の保存は音声入力の設定からオフにでき、パスワード入力中であると macOS から通知されている間は保存しません。",
      "音声入力で文章を挿入する際、macOS のクリップボードを使用します。",
      "設定の「バックアップを作る」を押すと、選んだ場所にフォルダを作り、録音に関するデータベースの内容（文字起こし、翻訳、議事録・要約、メモ、タグ、参加者と話者の名前、声の特徴量、話者ライブラリなど）と、設定の「用語」、要約テンプレートをコピーします。音声を含めるかどうかも選べます。音声入力の履歴、そのほかの設定、API キーと連携トークンは含みません。バックアップは暗号化しないため、その場所を開ける人は中身を読めます。iCloud Drive などで同期しているフォルダを選ぶと、コピーはその同期サービスにも送られます。",
      "アプリが自動でバックアップやクラウド同期を行うことはありません（Time Machine や iCloud の対象になるかどうかは macOS の設定に従います）。",
    ],
  },
  egress: {
    heading: "外部と通信する場面",
    body: [
      "mojiroku のアプリ本体が意図的に行う外部通信は、以下のとおりです。2026年8月29日時点のソースコードを確認し、該当箇所をすべて洗い出しています。なお、「接続した AI アプリの提供元」と「選んだフォルダの同期サービス」の行のみ、mojiroku ではなく外部のアプリやサービス側が行う通信です。",
    ],
    columns: {
      host: "通信先",
      when: "発生する場面",
      what: "送信される内容",
      trigger: "実行条件",
    },
    rows: [
      {
        host: "huggingface.co / github.com",
        when: "AI モデルのダウンロード（初回起動時、および別のモデルが必要になったとき）",
        what: "会議データは送信しません（モデルの取得のみ）",
        trigger: "自動",
      },
      {
        host: "mojiroku.com / github.com",
        when: "アプリの更新確認とダウンロード",
        what: "会議データは送信しません。更新確認ではアプリのバージョンと OS・CPU の種類を送信し、`mojiroku.com` 側で回数集計のため日時とあわせて1回ごとに記録します。IP アドレスや識別子は保存しません（バージョンの比較は端末内で行います）",
        trigger: "自動",
      },
      {
        host: "mojiroku.com（OAuth ブローカー）",
        when: "Slack または Notion 連携を有効にしたとき",
        what: "認可コードと、交換で取得した Slack の Webhook URL または Notion のアクセストークン（議事録や会議内容は経由しません）",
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
        when: "クラウド要約（BYOK）を選び、要約やタイトル生成を実行したとき",
        what: "対象となる文字起こし本文と、要約テンプレートの指示（自作のものを含む）",
        trigger: "初期設定はオフ。自身の API キーを設定したときのみ",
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
        what: "タイトルと話者名を含む文字起こしのプロンプト（クリップボードにコピーされ、手動で貼り付けて渡します。URL には含めません）",
        trigger: "操作するたび",
      },
      {
        host: "接続した AI アプリの提供元（Claude なら Anthropic）",
        when: "Claude Desktop などを MCP で接続し、そのアプリから会議を参照したとき",
        what: "そのアプリが読み取った内容（会議のタイトル・日時・長さ、話者名、要約、決まったこと、やることとその担当者・期限、文字起こし）。mojiroku は Mac 内でアプリへ渡すのみで、外部への送信はそのアプリ側が行います",
        trigger: "設定で接続したとき（以降は mojiroku 側で操作しなくても参照されます）",
      },
      {
        host: "選んだフォルダの同期サービス（iCloud Drive など）",
        when: "議事録を保存するフォルダやバックアップの保存先として、同期サービスの対象になっているフォルダを選んだとき",
        what: "そのフォルダに保存した議事録のファイル（タイトル、日付、長さ、録音の種類、タグ、話者名、議事録・要約、文字起こし）。バックアップの場合は、録音に関するデータベースの内容すべて（メモ、参加者の名前、声の特徴量を含む）、設定の「用語」、要約テンプレートと、含めることを選んだ音声。mojiroku はフォルダに保存するのみで、外部への送信は同期サービス側が行います",
        trigger: "設定でフォルダを選んだとき（以降は議事録を作るたび、または内容が変わったときに自動）と、履歴で録音を選んでフォルダに保存したとき。バックアップは作るたび",
      },
      {
        host: "docs.google.com",
        when: "フィードバックフォームを開いたとき",
        what: "アプリと macOS のバージョン、Mac の種別（フォームの URL に事前入力されます）",
        trigger: "操作するたび（フォームの送信も手動で押したときのみ）",
      },
    ],
    note: "広告配信事業者・データブローカー・解析事業者へデータを渡すことはありません。なお、一般的な HTTP 通信の仕組み上、接続元の IP アドレス・User-Agent・要求したファイル名は接続先から確認できます。また、CDN やリダイレクトの経由により、実際の接続先ホストが表の記載と異なる場合があります。各通信先でのデータ取り扱いはそれぞれのプライバシーポリシーに従います。記載の事業者はいずれも日本国外の事業者ですが、MCP で接続した AI アプリの提供元と、選んだフォルダの同期サービスは、利用するものによって異なります。",
  },
  voiceprint: {
    heading: "声の特徴量（声紋）について",
    body: [
      "mojiroku では発言者を区別するため、話者ごとの声の特徴量を計算しています。ラベル文字列ではなく数値のベクトルとして扱い、`speaker_embeddings` テーブルに保存されます。",
      "話者ライブラリを使うと、この特徴量を過去の録音と照合して同一人物を推定します。会議をまたいで個人を識別しうる情報であり、地域によっては生体データとして特別な扱いを受ける場合もあるため、取り扱いの仕組みを以下に明記します。",
    ],
    bullets: [
      "特徴量の計算・保存・照合はすべて端末内で完結し、当方を含むいかなるサーバーへも mojiroku から送信しません。Notion・Slack・PDF への書き出しにも含まれません。ただし、ご自身で作るバックアップには含まれます。",
      "録音を削除すると、その録音に紐づく特徴量と照合結果も同時に削除されます（データベースの外部キー制約による連鎖削除）。以前に作ったバックアップの中には残ります。",
      "話者ライブラリも、バックアップを除き Mac 内にのみ保存されます。ただし、話者に付いた名前は、自動で付いたものも含めて、「外部と通信する場面」の表にある場面で文字起こし等と一緒に外部へ送られることがあります。",
      "話者分離を使わなければ、特徴量は作成されません。",
    ],
  },
  others: {
    heading: "同席者のデータについて",
    body: [
      "会議の録音には、ご本人以外の同席者の声も含まれます。同席者の音声・発言内容・話者ラベル・声の特徴量も Mac 内に保存され、当方には届きません。議事録を保存するフォルダを選んだ場合は、議事録・文字起こしと話者名、録音のタイトルとタグがそのフォルダにも保存されます。バックアップを作った場合は、同席者の発言・名前・声の特徴量と、含めることを選んだ音声が、その保存先にもコピーされます。",
    ],
    bullets: [
      "録音してよいかどうかの確認は、利用者の責任で行ってください。国や地域によっては通話や会議の録音に同席者全員の同意が必要ですが、mojiroku は同意の取得を代行しません。",
      "書き出しやクラウド要約を使うと、同席者の発言も送信先へ渡ります。誰の情報をどこへ出すのかを確認したうえで操作してください。AI アプリを MCP で接続すると、以降の会議もアプリが参照した際に提供元へ渡るため、接続前にあらかじめ確認してください。議事録やバックアップの保存先に同期しているフォルダを選ぶ場合も同様です。",
      "同席者から削除を求められた場合は、該当する録音をアプリの履歴から削除してください。同じ名前が付いた録音がほかにもあるときは、本人が話している録音は同様に削除し、声が似ていた別人に誤って付いただけであれば名前だけを削除してください。なお、作成済みの議事録や要約に入った名前は、話者名を消しても残ります。それも残したくない場合は録音ごと削除してください。最後に、話者ライブラリに登録されている名前も必ず削除してください。当方で保持しているデータはありません。",
      "その人の名前は、ほかの場所にも残っていることがあります。残す録音のタイトル・参加者・タグ・メモ・文字起こし、設定の「用語」と要約テンプレート、音声入力の履歴を確認し、名前があれば削除または修正してください。予定名に名前が入っている場合は、設定の「録音のしかたを覚えている予定」で「選択を消す」を押すと、保存された予定名が消えます（0.14.0 以前のバージョンにはこの操作がないため、先にアプリを更新してください）。",
      "画面上で名前を直しても、録音のデータには直す前の名前が残ります。たとえば、以前の議事録や要約（ToDo を含む）、録音中のライブ文字起こしとその翻訳、文字起こしに使った用語の控えです。用語の控えは、その用語を登録している間に文字起こし・翻訳・話者の検出を始めたすべての録音に（途中で止めた場合や失敗した場合も）残り、本人が話していない録音も含みます。これらは個別に修正や削除ができないため、残したくない場合は録音ごと削除してください。",
      "削除した内容はアプリには表示されなくなりますが、Mac 内のデータベースのファイルには、新しいデータで上書きされるまで断片が残ることがあります。書き出したファイル、選んだフォルダに保存した議事録のファイル、以前に作ったバックアップ、Slack・Notion などへ送った内容は、mojiroku で録音を削除しても残ります。それぞれの場所で削除してください。バックアップの一部だけを消すことはできないため、バックアップのフォルダごと削除し、必要なら作り直してください。",
    ],
  },
  broker: {
    heading: "Slack・Notion 連携の中継サーバーについて",
    body: [
      "Slack と Notion では、認可コードをトークンに交換する際にアプリの秘密鍵を必要とする方式（confidential client）のみが認められています。配布するアプリ本体に秘密鍵を埋め込むと解析によって取り出せてしまうため、`mojiroku.com` 上の中継サーバー（Cloudflare Worker）がトークン交換だけを代行しています。",
    ],
    bullets: [
      "中継を通るのは、認可コードと、交換で得た Slack の Webhook URL または Notion のアクセストークンだけです。議事録・要約・文字起こし・音声は一切経由せず、書き出し本文は Mac から Slack や Notion へ直接送信されます。",
      "中継のプログラムにはデータベースもファイルストレージもなく、通過した値を保存しません。受け取った結果はその場で端末（`127.0.0.1`）へ転送され、以降は macOS のキーチェーンに保管されます。ただし、基盤となる Cloudflare 側には接続元 IP や時刻などのアクセスログが残るため、その取り扱いは Cloudflare のポリシーに従います。",
      "Google カレンダーはこの中継を経由せず、端末と Google が直接やり取りします（PKCE + loopback）。",
      "中継サーバーのソースコードも同じリポジトリで公開しています（`landing/worker/index.ts`）。",
      "Slack・Notion 連携を使わなければ、この中継を使うことはありません。",
    ],
  },
  google: {
    heading: "Google カレンダーのデータについて",
    body: [
      "mojiroku が Google に求める権限は `calendar.events.readonly`（予定の閲覧）のみです。予定の作成・変更・削除はできません。",
      "参照するのは、直近の予定のタイトル・開始と終了の時刻・種類（通常の予定、不在、集中時間など）・場所・説明・ビデオ会議のリンク・繰り返し予定かどうか、および主催者と、予定に招待された人（以下「招待者」）の情報（名前、メールアドレス、自分以外の参加者がいるか、辞退しているか）です。",
      "これらの情報は、次の7つの用途に使います。",
      {
        numbered: true,
        items: [
          "これからの予定をアプリの画面に表示すること",
          "会議の開始時刻に「録音しますか」と通知を出すこと",
          "録音のタイトルに予定名を補完すること",
          "招待者の名前を録音の「参加者」候補として表示すること",
          "候補から選ばれた名前を、文字起こしで正確に表記すること",
          "その名前を話者名や議事録・要約、録音への質問の回答に使うこと",
          "その名前で、アプリの履歴から録音を探せるようにすること",
        ],
      },
      "なお、場所・説明・リンクと、招待者の情報のうち名前以外のものは、「その予定が会議かどうか」「オンラインか対面か」の判定と、参加者候補の絞り込みにのみ使います。会議ではない予定で通知を出すことはありません。",
      "取得した予定は上記の用途のためにメモリ上で扱うのみで、次の3つの場合を除き保存しません。",
      {
        numbered: false,
        items: [
          "録音を作成すると、予定名が録音のタイトルとして Mac 内に残ることがあります。",
          "候補から選んだ人の名前は、その録音の参加者として Mac 内に残ります。文字起こしで名前を正確に認識させるため、端末内の AI モデルにも渡します。話者に割り当てると話者名として残り、Mac 内で作る議事録や要約、録音への質問の回答にも使われます。あわせて話者ライブラリにも登録した場合は、録音を削除しても話者ライブラリから消すまで残ります。声がはっきり似ている話者には、ほかの録音でもその名前が自動で付くことがあり（設定でオフにできます）、付与された名前はその録音に残ります。招待者のメールアドレスは保存しません。",
          "繰り返しの予定で録音方法（オンラインか対面か）や「今後聞かない」を選ぶと、次回以降も同じ扱いにするため、予定名・繰り返し予定を識別する ID・選択した内容が Mac 内に保存されます（最大200件まで。超えると古いものから削除されます）。",
        ],
      },
      "Google から取得したデータを当方のサーバーへ送信することはありません。認可も予定の取得も、端末と Google の間で直接行います（PKCE + loopback リダイレクト）。Slack・Notion 用の中継サーバーは一切関与せず、当方が mojiroku を通じて予定を閲覧することもできません。",
      "**外部サービスへの送信に関する注意**：予定名がタイトルになっている議事録を Notion や Slack へ書き出したり、「ChatGPT で開く」「Claude で開く」で渡したりすると、そのタイトルも外部へ渡ります。候補から選んだ名前が話者名になっている場合は、書き出す議事録や渡す文字起こしにその名前も含まれます。ここまでは、ご自身で操作したときだけ発生します。",
      "また、Claude Desktop などの AI アプリを MCP で接続すると、そのアプリが会議を参照するたびに、タイトルと話者名も提供元（Claude なら Anthropic）へ渡ることがあります。接続するかどうかは任意で、いつでも解除できます。Claude Desktop は mojiroku 側で解除したあとに再起動すると会議を読めなくなります。Claude Code のようにコマンドで接続したアプリは、アプリ側で解除してください。",
      "議事録を保存するフォルダとして、iCloud Drive などで同期しているフォルダを選ぶと、議事録を作るたび、内容が変わるたび、または履歴で録音を選んでフォルダに保存したときに、タイトルと話者名を含むファイルがその同期サービスにも渡ります。議事録の自動作成をオンにしている場合は、録音ごとに操作しなくても渡ります。保存は設定でいつでもやめられますが、保存済みのファイルは残ります。同期しているフォルダにバックアップを作った場合も、タイトル・参加者・話者名が含まれるため、同様にその同期サービスへ渡ります。",
    ],
    bullets: [
      "アクセストークンとリフレッシュトークンは macOS のキーチェーンに保管します。",
      "アプリの「連携を解除」を押すと、保存されたトークンは削除されます。Google アカウント側からも取り消せます。",
      "mojiroku による Google ユーザーデータの取り扱いは、Limited Use requirements を含む Google API Services User Data Policy に準拠します。取得したデータは上に挙げたアプリ内機能の提供のみに使用し、上に書いたとおり、利用者の操作や接続、保存先のフォルダの選択によって選んだサービスへ渡る場合を除き、第三者へ移転しません。広告には一切使用しません。",
    ],
  },
  purposes: {
    heading: "当方が取得・保存する情報と利用目的",
    body: [
      "アプリは端末内で完結するため、会議データがアプリから当方へ送信されることはありません。当方の手元に届くのは、ご自身から送られた情報と、個人を識別しない回数データ、そして Windows 版について Microsoft Store から提供される統計・障害情報だけです。",
    ],
    bullets: [
      "**問い合わせのメール**：送信元のメールアドレスと本文、および任意で記載いただいた情報を受け取ります。問い合わせへの回答と不具合の調査に使います。",
      "**フィードバックフォームの回答（Google フォーム）**：用途・Mac の種別・macOS のバージョン・ターミナルの利用頻度・自由記述を受け取ります。氏名やメールアドレスは取得せず Google アカウントでのログインも求めていないため、自由記述に本人が書かないかぎり、通常は回答者を識別できません。不具合の切り分けと機能開発の優先順位づけに使います。",
      "**GitHub の Issue やコメント**：ご自身で書き込んだ内容が対象です。不具合の対応や機能の検討に使います。GitHub 上での取り扱いは GitHub のプライバシーポリシーに従います。",
      "**本サイトの閲覧数（Cloudflare Web Analytics）**：個人を識別しない集計データのみ確認できます。どのページが読まれているかを把握するために使います。",
      "**更新確認・ダウンロード・`?ref=` 付きリンクからの訪問回数**：個人を識別しない回数記録です。おおよその利用規模や、どの記事・投稿のリンクから訪問やダウンロードにつながったかを把握するために使います。",
      "**Microsoft Store の統計・障害情報（Windows 版のみ）**：利用規模の把握と、不具合の調査に使います。内容は「Windows 版について」をご覧ください。",
    ],
  },
  retention: {
    heading: "保存期間と当方が行わないこと",
    body: [],
    bullets: [
      "問い合わせのメールとフィードバックの回答は、対応や改善に必要な期間だけ保持し、不要になり次第削除します。GitHub の Issue は公開の記録として残ります。",
      "更新確認・ダウンロード・`?ref=` 付きリンクからの訪問記録は、3か月で自動的に削除されます。",
      "Microsoft Store の統計・障害情報は Microsoft が保管しています。障害の詳細を当方が確認できるのは、直近30日分です。",
      "Slack・Notion 連携の認可コードとトークンは当方の中継サーバーを経由しますが、サーバー側には保存しません（詳細は「Slack・Notion 連携の中継サーバーについて」をご覧ください）。",
      "取得した情報を、広告・プロファイリング・第三者への販売に使うことはありません。",
      "法令に基づく場合を除き、本人の同意なく第三者へ提供することはありません。",
    ],
  },
  notCollected: {
    heading: "収集していないもの",
    body: [],
    bullets: [
      "アカウント情報（登録・ログイン機能自体がありません）",
      "行動ログや、個人・端末を識別できる利用状況（更新確認・ダウンロード・`?ref=` 付きリンクからの訪問は回数のみ集計しています）",
      "クラッシュレポートの自動送信（Microsoft Store 経由の統計・障害情報については「Windows 版について」を参照）",
      "位置情報、連絡先、広告 ID",
      "録音や文字起こしの内容（アプリから運営者へ送信する仕組みがありません。Windows 版の解析用ファイルについては「Windows 版について」を参照）",
    ],
  },
  deletion: {
    heading: "データの削除",
    body: [
      "アプリのデータは端末内にあるため、手元で削除できます。ただしアプリ本体を消すだけでは残るデータがあるため、以下の手順で削除してください。書き出し・連携・フォルダの同期などで外部のサービスに渡ったデータは、手元で削除しても残ることがあります。それぞれのサービスでも削除してください。",
    ],
    bullets: [
      "**個別の録音・議事録**：アプリの履歴から削除できます。音声ファイル・文字起こし・要約・メモ・タグ・話者・声の特徴量がまとめて消えます。文字起こしや議事録を残して、音声だけを削除することもできます。議事録を保存するフォルダを選んでいる場合、そこに保存したファイルは残るため、Finder などで削除してください。以前に作ったバックアップの中にも残ります。録音の一部だけを消した場合も、消した部分は、以前に作ったバックアップの中に残ります。",
      "**音声入力の履歴**：アプリの音声入力ページから、1件ずつ、または一括で削除できます。文章と音声が同時に消えます。",
      "**連携トークンと API キー**：アプリの「連携を解除」や設定画面から削除できます。なお、これは端末に保存されたトークンを削除するのみで、Slack・Notion・Google 側の認可自体は取り消されません。各サービスの設定画面から別途取り消してください。",
      `**すべてのデータを消す場合**：①アプリ内で各連携を解除し API キーを削除 → ②アプリ本体を削除 → ③ \`${APP_DIR}\` と \`${OLD_APP_DIR}\` のうち存在するものを削除（\`com.daichihotta.mojiroku.unused\` で始まるフォルダがあれば、あわせて削除）の順に進めてください。②と③だけではキーチェーンの項目が残ります。アプリから削除できない場合は、macOS の「キーチェーンアクセス」で \`com.daichihotta.mojiroku\` と \`com.daichi0812.mojiroku\` を検索し、見つかった項目を削除してください。議事録を保存するフォルダを選んでいた場合は、そこに保存されたファイルも削除してください。③のあとではどのフォルダかをアプリで確かめられなくなるため、先に設定で確認してください。設定に表示されるのは今のフォルダだけです。以前に選んだフォルダにも、保存したファイルが残っています。バックアップを作った場合は、保存先にある「mojiroku」と日付が付いたフォルダも削除してください。バックアップの保存先はアプリに記録されません。`,
    ],
  },
  security: {
    heading: "安全管理措置",
    body: [
      "アプリ側では、API キーや連携トークンを平文の設定ファイルではなく macOS のキーチェーンに保管しています。録音や議事録も端末内の SQLite とファイルに保存し、アプリが外部へ同期することはありません。",
      "当方が受け取った情報（問い合わせメール、フィードバックの回答、Microsoft Store の統計・障害情報）については、アクセス権限を当方本人に限定し、利用する各サービスのアカウントに適切な認証を設定しています。",
      "具体的な管理内容については、末尾の連絡先へお問い合わせいただければ遅滞なく回答します。",
    ],
    bullets: [],
  },
  rights: {
    heading: "利用者の権利と請求の手続き",
    body: [
      "アプリのデータは端末内にあるため、内容の確認や削除は当方を介さず手元で行えます（手順は「データの削除」をご覧ください）。「外部と通信する場面」の表にある場面で外部のサービスに渡ったデータは、アプリのデータを削除しても残ることがあります。それぞれのサービスで確認・削除してください。",
      "当方が取得した情報（問い合わせメール、フィードバックの回答、Issue でのやり取り）については、利用目的の通知・開示・訂正・追加・削除・利用停止・第三者提供の停止の請求を受け付けています。対象となる情報を特定できる形で、末尾の連絡先までご連絡ください。手数料はかかりません。",
      "ただし、フィードバックの回答からは通常回答者を特定できないため、回答の内容をご指定いただけないかぎり対象を絞り込めない場合があります。Microsoft Store の統計・障害情報も、通常はどの利用者のものか特定できません。",
      "個人で運営しているため当方の住所は公開していませんが、ご本人からの求めに応じて遅滞なく回答します。必要な場合は末尾の連絡先までご連絡ください。",
      "本ポリシーやデータの取り扱いに関する苦情も、同じ連絡先で受け付けています。",
    ],
    bullets: [],
  },
  misc: {
    heading: "その他",
    body: [],
    bullets: [
      {
        text: "**macOS の権限**：要求する権限は次の4つです。なお、macOS のカレンダーへのアクセス権限は要求しません（予定は Google の API から取得します）。",
        items: [
          "マイク（録音と音声入力のため）",
          "画面とシステムオーディオの収録（会議モードで通話相手の音声を端末内で文字起こしするため）",
          "通知（会議の開始時に録音を案内し、録音の止め忘れや一時停止をお知らせするため。拒否しても通知が出ないだけで、ほかの機能は通常どおり動きます）",
          "アクセシビリティ（macOS 27.3 からの名称は「システムとアプリの保護の上書き」。音声入力で設定したキーの押下を検知し、使用中アプリのカーソル位置へ文章を入力するため。音声入力をオンにしたときだけ要求します）",
        ],
      },
      "**未成年の利用**：13歳未満の方の利用は想定しておらず、意図的に情報を取得することはありません。",
      "**国外への移転**：本ポリシーに記載した通信先（Cloudflare・GitHub・Google・Anthropic・OpenAI・Hugging Face・Slack・Notion）と、Windows 版を配布する Microsoft はいずれも日本国外の事業者であり、それぞれの国の制度と各社のポリシーに従って取り扱われます。ほかの AI アプリを接続した場合の提供元と、議事録を保存するフォルダやバックアップの保存先の同期サービスについては、それぞれのポリシーをご確認ください。",
      "**準拠法**：本ポリシーは日本法に従って解釈されます。",
    ],
  },
  windows: {
    heading: "Windows 版について",
    body: [
      "本ページ内の「Mac」は、Windows 版では「PC」と読み替えてください。Mac 版と異なる点は次のとおりです。",
    ],
    bullets: [
      "**保存先**：Microsoft Store 版では、録音・文字起こし・議事録・設定をユーザーフォルダー内の `mojiroku\\com.daichihotta.mojiroku`（例：`C:\\Users\\<ユーザー名>\\mojiroku\\com.daichihotta.mojiroku`）に保存します。AI モデルはアプリ専用の領域に保存され、アンインストール時に自動で削除されます。",
      "**API キーと連携トークン**：macOS のキーチェーンではなく、Windows の資格情報マネージャーに保管します。",
      "**更新**：Microsoft Store 経由で行われるため、アプリから `mojiroku.com` への更新確認は行いません。",
      "**権限**：許可が必要なのはマイクだけです。オンライン会議の相手の声は PC のシステム音声として録音します（Windows ではこの録音に事前の許可は求められません）。会議の開始を知らせる通知は、カレンダーを連携し、アプリの設定でオンにした場合だけ表示します（初期設定はオフ）。録音の止め忘れや一時停止のお知らせは、録音中に表示することがあります。",
      "**音声入力**：バージョン 0.15.0 から使えます（初期設定はオフ）。キーを1つだけ押して使う設定では、そのキーに気づくために、オンにしている間、キーボードの入力の通知を Windows から受け取ります。使うのは、設定したキーと Ctrl・Alt・Shift・Windows キーが押されているかどうか、そしてほかのキーやマウスのボタン、ホイールが操作された時刻だけです。どのキーを押したかは保存も送信もしません。文章の挿入には Windows のクリップボードを使用します。履歴の扱いは Mac 版と同じです。パスワードの入力欄かどうかは、使用中のアプリが Windows のアクセシビリティ機能に伝える情報で判断します。パスワードの入力欄だと分かったときと、アプリから答えが得られないときは、履歴に保存しません。ただし、パスワードの入力欄であることを伝えないアプリでは見分けられず、履歴に残ることがあります。",
      "**フィードバックフォーム**：アプリと Windows のバージョンが URL パラメータとして事前入力されます。",
      "**Microsoft Store 経由で届く情報**：アプリ自体からクラッシュレポートを送信する仕組みはありませんが、Microsoft Store の管理画面（Partner Center）を通じて、ダウンロード数や、アプリが異常終了した回数・日時・機種・Windows のバージョンなどの統計・障害情報を確認できる場合があります。また、Windows の設定でオプションの診断データの送信をオンにしていると、アプリが異常終了したときに、Windows がメモリの内容を Microsoft へ送信することがあります。その中には、アプリが扱っていた情報の一部が含まれる可能性があります。これは、データを端末内にのみ保存し外部へ送信しないという本ページの説明の例外です。Windows Insider Program のプレビュー版 Windows では、この内容を含む解析用のファイル（CAB ファイル）が Microsoft から当方に提供されることもありますが、当方はダウンロードしません。Microsoft によるデータの取り扱いは、Microsoft のプライバシーに関する声明に従います。",
      "**すべて削除する場合**：議事録を保存するフォルダを選んでいた場合は、設定でその場所を確認し、保存されたファイルを削除してください（以前に選んだフォルダにもファイルが残っています）。アプリ内で各連携を解除し API キーを削除したあと、アプリをアンインストールしてください。AI モデルはアンインストール時に削除されますが、録音や議事録は残るため、上記の保存先フォルダーも手動で削除してください。アプリから削除できなかったトークンや API キーがある場合は、Windows の「資格情報マネージャー」を開き、「Windows 資格情報」から、名前に `com.daichihotta.mojiroku` を含む項目を削除してください。バックアップを作った場合は、保存先にある「mojiroku」と日付が付いたフォルダも削除してください。バックアップの保存先はアプリに記録されません。",
    ],
  },
  website: {
    heading: "このウェブサイトについて",
    body: [
      "mojiroku.com では、閲覧数を把握するために Cloudflare Web Analytics を使っています。Cookie は使わず、個人を識別する情報や、閲覧者を横断して追跡する識別子も収集しません。",
      "広告は掲載しておらず、広告目的のトラッカーも導入していません。",
      "アプリ本体と更新ファイルは mojiroku.com から配信しています。回数を数えるため、1回ごとに日時とバージョンを記録し、サイト経由のダウンロードではボット（自動プログラム）によるアクセスらしいかどうかも記録します。IP アドレスや識別子は保存しません。一部のバージョンは GitHub Releases から配信しており、その場合は GitHub のプライバシーポリシーが適用されます。",
      "当方が記事や投稿に載せるリンクには、`?ref=zenn` のように掲載元の名前を付けることがあります。そのリンクから本サイトを訪れたときと、続けてダウンロードしたときに、1回ごとに日時・掲載元の名前・ボットによるアクセスらしいかどうかを記録します。名前は掲載場所や投稿ごとに付けるもので、人ごとには分けません。Cookie は使わず、IP アドレスや識別子も保存しません。",
    ],
    bullets: [],
  },
  changes: {
    heading: "このポリシーの変更",
    body: [
      "内容を変更したときは、ページ上部の最終更新日を更新します。通信先が増える変更を行う場合は、外部通信の表も必ず更新します。",
      "このページの変更履歴は、ソースリポジトリの Git 履歴として公開しています。",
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
      "本ポリシーやデータの扱いに関する質問、開示等の請求、苦情は上記のメールアドレスで受け付けています。不具合の報告や機能のご要望も、同じアドレスかアプリ内のフィードバックフォームからお送りください。GitHub の Issue は誰でも閲覧できますが、新規作成は共同作業者に限っています。",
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
  updated: "Last updated: 30 December 2026",
  lead: [
    "mojiroku is a desktop app that records, transcribes and summarises meetings entirely on your Mac. It is developed and operated by one individual (\"we\" below).",
    "**The app never automatically sends your meeting audio, transcripts or summaries to us.** We built no mechanism to receive them.",
    "We operate exactly one server, mojiroku.com. It relays the Slack and Notion authorisation (an OAuth broker), serves the app downloads and update information, and hosts this website. What passes through it, and what it does not store, is described below.",
    "This page describes what mojiroku stores and exactly when data leaves your device, based on the actual implementation. The source is published under AGPL-3.0, so you can verify every statement here yourself.",
  ],
  summary: {
    heading: "In short",
    bullets: [
      "There is no account and no sign-in, and using the app never gives us your name or email address.",
      "Recordings, transcripts, summaries, speaker data and **voice embeddings** are stored only on your Mac. The one exception is a folder for minutes or a place for a backup that you choose somewhere else or inside a synced folder.",
      "The only usage we count ourselves is the number of update checks and downloads, and how often someone comes to this site through a link with `?ref=`. For each update check we record the date and time, the app version, and the OS and CPU type. For each download we record the date and time and the version, and for downloads from this site also whether the request looks automated (a bot). Links with `?ref=` are explained under \"About this website\" below. We store no IP address and nothing that identifies a person or a device. The app sends no crash reports. For the Windows version, the Microsoft Store also gives us statistics and failure reports (see \"The Windows version\" below).",
      "The app sends your meeting content off the device only in the cases listed in the table below, and most of them only when you act.",
      "Only the Slack and Notion authorisation passes through a relay we operate. Google Calendar does not.",
      "Meetings contain other people's voices. **Checking that recording is permitted is your responsibility.**",
      "This page is written for the Mac version. \"The Windows version\" below lists what differs on Windows.",
    ],
  },
  stored: {
    heading: "What is stored on your device",
    body: [
      `Recorded audio, transcripts, translations, summaries, minutes, your notes and tags, the names of participants, speakers, action items and processing jobs are stored as a SQLite database and audio files under \`${APP_DIR}\`. The AI models used for transcription and summarisation are kept in the same place.`,
      `Up to version 0.13.0 that place is \`${OLD_APP_DIR}\`. The first start of a newer version moves everything to the new place and leaves only a link to it at the old one. If the move fails, the app goes on using the old place.`,
      "API keys and integration tokens are stored in the macOS Keychain rather than in a settings file.",
    ],
    bullets: [
      "All of it stays on your Mac, except where you choose another place for minutes or for a backup. We cannot access any of it.",
      "The notes you write for a recording are used only to show them in the app and to search the history. They are not given to the AI that makes summaries and answers, to AI apps connected through MCP, or to exports.",
      "The tags you give a recording are shown in the app and filter the history. They are also part of the Markdown export and of the files in a folder you choose for minutes. They are not given to an AI or to AI apps connected through MCP.",
      "If you choose a folder in Settings, the app saves the title, the date, the length, the kind of recording (microphone, meeting or file), the tags, the minutes and summaries, and the transcript with the names of the speakers as a Markdown file there each time you make them, and updates the file when they change. You can also select recordings in the history to save their earlier minutes. By default nothing is saved in a folder. If iCloud Drive or a similar service syncs the folder you choose, the files also go to that service.",
      "Dictation (typing into other apps by voice) keeps a history on your Mac only: the text, the date and time, the name of the app it went into, and the audio. The audio is deleted after 3 days, or the next time mojiroku starts if it was not running then. The text stays until you delete it. You can turn the history off in the dictation settings. Nothing is saved while macOS reports that a password is being typed.",
      "Dictation uses the macOS clipboard to put the text into the other app.",
      "If you press “Back up” in Settings, the app makes a folder in the place you choose and copies what its database holds about your recordings: the transcripts, translations, minutes and summaries, notes, tags, the names of participants and speakers, the voice embeddings, the speaker library and more. It also copies the terms and the summary templates from Settings. You choose whether the audio is included. The dictation history, the other settings, the API keys and the integration tokens are not. A backup is not encrypted, so anyone who can open that place can read it. If iCloud Drive or a similar service syncs it, the copy also goes to that service.",
      "The app makes no backup and no cloud sync by itself (whether Time Machine or iCloud picks these files up depends on your own macOS settings).",
    ],
  },
  egress: {
    heading: "When data leaves your device",
    body: [
      "These are the only cases in which mojiroku talks to the network. The list was derived mechanically from the source code as of 29 August 2026. The rows about the provider of an AI app you connect and about the service that syncs a folder you choose are additions: there the app or the service does the sending, not mojiroku.",
    ],
    columns: {
      host: "Destination",
      when: "When it happens",
      what: "What is sent",
      trigger: "Condition",
    },
    rows: [
      {
        host: "huggingface.co / github.com",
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
        host: "The service that syncs a folder you choose (such as iCloud Drive)",
        when: "When you choose a folder for minutes, or a place for a backup, that such a service syncs",
        what: "The files with the minutes saved there: the title, the date, the length, the kind of recording, the tags, speaker names, minutes and summaries, and the transcript. For a backup, everything the database holds about your recordings, including notes, the names of participants and the voice embeddings, the terms and the summary templates from Settings, and the audio if you include it. mojiroku only saves them in the folder; the service sends them on",
        trigger: "Once you choose the folder; from then on automatically, whenever minutes are made or their content changes, and each time you save selected recordings to the folder from the history. For a backup, each time you make one",
      },
      {
        host: "docs.google.com",
        when: "When you open the feedback form",
        what: "App and macOS version and Mac type, pre-filled into the form URL",
        trigger: "Every time you act; the form is only submitted if you submit it",
      },
    ],
    note: "We never pass data to advertising networks, data brokers or analytics vendors. Note that with any HTTP request, the connecting IP address, User-Agent and requested filename are visible to the destination server — a property of internet communication generally, not something specific to mojiroku. Because CDNs and redirects are involved, the host actually contacted may differ from the entry above. Each destination handles data under its own privacy policy, and all of them are companies outside Japan. The exceptions are the provider of an AI app you connect and the service that syncs a folder you choose, which depend on your choice.",
  },
  voiceprint: {
    heading: "Voice embeddings",
    body: [
      "To tell speakers apart, mojiroku computes a **voice embedding** for each speaker. It is a numeric vector rather than a label, stored in the `speaker_embeddings` table.",
      "If you use the speaker library, that embedding is matched against past recordings to suggest the same person. It is therefore information that **can identify an individual across meetings**, and in some jurisdictions it is treated as biometric data with special protections. We state this explicitly because it warrants care.",
      "Embeddings are computed, stored and matched on your device only. mojiroku never sends them to us or to any server, and they are not included in exports (Notion, Slack, PDF). A backup that you make does include them.",
    ],
    bullets: [
      "Deleting a recording also deletes its embeddings and match results (cascading foreign keys in the database). They stay in backups made before.",
      "Apart from backups, the speaker library is also stored only on your Mac. A name shown on a speaker, however, can leave your device together with the transcript, in the cases listed in the table above.",
      "If you do not use speaker diarization, no embedding is created.",
    ],
  },
  others: {
    heading: "Other people in the meeting",
    body: [
      "A meeting recording contains voices other than yours. Their audio, what they said, their speaker labels and their voice embeddings are stored on your Mac, exactly as above, and never reach us. If you choose a folder for minutes, the minutes, the transcript, the speaker names, and the title and the tags of the recording are saved there too. If you make a backup, what they said, their names, their voice embeddings and, if you include it, their audio are copied to the place you choose.",
      "**Confirming that recording is permitted is your responsibility.** In some countries and regions, recording a call or meeting requires the consent of everyone present. mojiroku does not obtain that consent for you.",
      "If you use an export or a cloud summary, other people's words go to that destination too. Check whose information you are sending, and where, before you act. If you connect an AI app through MCP, later meetings also go to its provider whenever the app looks them up. Consider this before you connect one, and before you choose a synced folder for minutes or for a backup.",
    ],
    bullets: [
      "If someone asks you to delete their data, delete that recording from the app's history. If other recordings show the same name, delete those in which the person speaks too, and only clear the name where it is another person with a similar voice. Clearing a name does not remove it from minutes and summaries already made. To remove it there too, delete that recording as well. Then delete the name from the speaker library as well. We hold nothing of it.",
      "The name can also remain in other places. Look at the title, the participants, the tags, the notes and the transcript of the recordings you keep, at the terms and the summary templates in Settings, and at the dictation history, and remove or change the name there. If the name is part of an event name, press “Forget” next to the event under “Events with a saved choice” in Settings, which deletes the saved event name. Version 0.14.0 and earlier cannot do this, so update the app first.",
      "When you correct a name on the screen, the data of the recording still holds the name from before. Examples are earlier versions of the minutes and summaries with their to-dos, the live captions and their translation, and a copy of the terms used for the transcript. The copy of the terms is in every recording for which a transcription, a translation or a detection of the speakers was started while the term was in the list, even if it was stopped or failed, also where the person does not speak. These cannot be changed or deleted by themselves. If you do not want to keep them, delete the recording.",
      "The app no longer shows what you deleted, but fragments can stay in the database file on your Mac until new data overwrites them. Files you exported, minutes saved in a folder you chose, backups made before, and what you sent to Slack, Notion or another service stay when you delete the recording in mojiroku. Delete those where they are. A single recording cannot be removed from a backup: delete the folder of the backup, and make a new one if you need it.",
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
      "There are seven uses:",
      {
        numbered: true,
        items: [
          "Showing your upcoming events in the app",
          "Showing a notification asking whether to start recording when a meeting begins",
          "Pre-filling the recording's title with the event name",
          "Suggesting the names of the people invited as participants of the recording",
          "Spelling the names you choose right in the transcript",
          "Using those names for the speakers, in minutes and summaries, and in answers to questions about a recording",
          "Finding a recording by those names in the history of the app",
        ],
      },
      "The location, the description, the link and everything about the invited people other than their names are used only to tell whether an event is a meeting, whether it is online or in person, and whom to suggest. Events that are not meetings show no notification.",
      "Events are held in memory only, for the uses above, and are not saved, with three exceptions:",
      {
        numbered: false,
        items: [
          "If you start a recording, the event name may remain on your Mac as that recording's title.",
          "The names you choose from the suggestions remain on your Mac as participants of that recording. They are also given to the AI on your Mac that transcribes, so that it spells them right. If you give such a name to a speaker, it remains as that speaker's name and is used in minutes, summaries and answers to questions made on your Mac. If you add it to the speaker library at the same time, it remains there after the recording is deleted, until you delete it from the library. A speaker in another recording whose voice clearly matches can then get that name automatically (you can turn this off in settings), and the name remains in that recording. Email addresses of the people invited are not saved.",
          "If you choose how to record a repeating event, or choose not to be asked about it again, the event name, the ID of the series and your choice remain on your Mac so that the next occurrence is treated the same way (at most 200; beyond that, the oldest are removed).",
        ],
      },
      "**We never transmit data obtained from Google to a server of ours.** Both the authorisation and the event fetch happen directly between your device and Google (PKCE with a loopback redirect). The Slack and Notion relay described above plays no part in handling Google data. We cannot read your events through mojiroku.",
      "However, if an event name has been used as a recording title and you then export those minutes to Notion or Slack, or pass them on with Open in ChatGPT or Open in Claude, **that title goes to that service too**. If a name you chose from the suggestions is the name of a speaker, that name is also part of the minutes that you export to Notion or Slack, and of the transcript that you paste after pressing Open in ChatGPT or Open in Claude. All of this happens only when you act.",
      "If you connect Claude Desktop or another AI app through MCP, the title and the speaker names can also go to that app's provider (Anthropic for Claude) whenever the app looks up a meeting. You decide whether to connect an app, and you can disconnect it at any time. After you disconnect Claude Desktop in mojiroku, restart it, and it can no longer read your meetings. An app connected with a command, such as Claude Code, is disconnected in that app.",
      "If you choose a folder for minutes that iCloud Drive or a similar service syncs, a file with the title and the speaker names also goes to that service whenever minutes are made or their content changes, and when you save selected recordings to the folder from the history. If minutes are made automatically, this happens without any action for that recording. You can stop saving to the folder in Settings at any time. The files already saved stay. A backup made in a synced folder holds the titles and the names of participants and speakers, so they go to that service in the same way.",
    ],
    bullets: [
      "Access and refresh tokens are stored in the macOS Keychain.",
      "Pressing Disconnect in the app deletes the stored tokens. You can also revoke access from your Google Account.",
      "mojiroku's use of information received from Google APIs adheres to the Google API Services User Data Policy, including the Limited Use requirements. Data obtained is used solely to provide the in-app features described above. It is not transferred to third parties, except when you pass it to a service you chose, by an action, a connection or the choice of a folder described above. It is never used for advertising.",
    ],
  },
  purposes: {
    heading: "What we collect, and why",
    body: [
      "The app runs entirely on your device, so it never sends us your meeting data. What arrives on our side is only what you send us yourself, counts that identify no one, and, for the Windows version, the statistics and failure reports of the Microsoft Store.",
    ],
    bullets: [
      "**Emails you send us**: your sending address, the body, and anything you choose to include. We use them to answer you and to investigate bugs.",
      "**Feedback form responses** (Google Forms): intended use, Mac type, macOS version, how often you use a terminal, plus free text. The form collects no name and no email address, and does not ask you to sign in with Google, so **we normally cannot identify who responded** (unless you write it in the free text yourself). We use them to diagnose bugs and to decide what to build next.",
      "**GitHub issues and comments** that you write yourself. We use them to fix bugs and consider features. What GitHub does with them is governed by GitHub's own privacy policy.",
      "**Page views on this site** (Cloudflare Web Analytics): what we can see is aggregate data that identifies no one. We use it to see which pages get read.",
      "**The number of update checks and downloads, and of visits through a link with `?ref=`**: counts that identify no one. We use them to see how much mojiroku is used, and which of the places we put a link in gets read and leads to downloads.",
      "**Statistics and failure reports of the Microsoft Store** (Windows version only): we use them to see how much mojiroku is used and to investigate bugs. For what they contain, see \"The Windows version\".",
    ],
  },
  retention: {
    heading: "Retention, and what we never do",
    body: [
      "Emails and feedback responses are kept only as long as needed to respond and improve, and deleted once they are no longer needed. GitHub issues remain as a public record.",
      "The records of update checks, downloads and visits through a link with `?ref=` are deleted automatically after three months.",
      "The statistics and failure reports of the Microsoft Store are kept by Microsoft. We can see the details of a failure for the last 30 days.",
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
      "Automatic crash reports (for the statistics and failure reports of the Microsoft Store, see \"The Windows version\")",
      "Location, contacts or advertising identifiers",
      "The contents of your recordings or transcripts (the app has no mechanism to send them to us; for crash files on Windows, see \"The Windows version\")",
    ],
  },
  deletion: {
    heading: "Deleting your data",
    body: [
      "The data of the app lives on your device, so you can delete it yourself. **Removing the app alone leaves some things behind**, so work through these in order. Data that went to another service, by an export, a connection or a synced folder, can stay there. Delete it at that service too.",
    ],
    bullets: [
      "**Individual recordings and minutes** can be deleted from the app's history. The audio, transcript, summary, notes, tags, speakers and voice embeddings go with them. You can also delete only the audio and keep the transcript and the minutes. If you chose a folder for minutes, the files saved there stay. Delete them in Finder. Backups made before keep the recording too. If you remove only a part of a recording, backups made before still hold that part.",
      "**The dictation history** can be deleted on the Dictation page of the app, one entry at a time or all at once. The text and the audio go together.",
      "**Integration tokens and API keys** can be removed with Disconnect, or from Settings. This only deletes the tokens held on your device. It does **not** revoke the authorisation on Slack, Notion or Google. Revoke those from each service's own settings.",
      `**To remove everything**: (1) disconnect each integration and delete your API keys in the app, (2) delete the app, (3) delete \`${APP_DIR}\` and \`${OLD_APP_DIR}\`, whichever of them exist, and any folder there whose name starts with \`com.daichihotta.mojiroku.unused\`. Steps 2 and 3 alone leave Keychain entries behind. If the app cannot delete an entry, search for \`com.daichihotta.mojiroku\` and \`com.daichi0812.mojiroku\` in Keychain Access on your Mac and delete what you find. If you chose a folder for minutes, delete the files saved there too. Look up the folder in Settings first, because after step 3 the app no longer knows it. Settings shows only the current folder. Files also stay in the folders you chose before. If you made backups, delete those folders too: their names are “mojiroku” and a date. The app does not remember where you put them.`,
    ],
  },
  security: {
    heading: "How we protect information",
    body: [
      "On the app side: API keys and integration tokens live in the macOS Keychain rather than a plaintext settings file. Recordings and minutes are stored in a local SQLite database and files, and the app itself syncs nothing to an outside service.",
      "For what we do receive (emails, feedback responses, and the statistics and failure reports of the Microsoft Store), access is limited to the operator alone, and the accounts of the services involved are protected with appropriate authentication.",
      "If you would like the specifics, ask at the contact address below and we will answer without delay.",
    ],
    bullets: [],
  },
  rights: {
    heading: "Your rights, and how to exercise them",
    body: [
      "The data of the app lives on your device, so you can inspect or delete it without going through us (see the section above). Data that went to another service, in the cases listed in the table of transfers, does not go away with it. Inspect and delete it at that service.",
      "For the information we do collect (emails, feedback responses and issue threads), you may request notification of purpose, access, correction, addition, deletion, suspension of use, or that we stop sharing it. Write to the address below in a way that identifies the information your request concerns. There is no fee.",
      "Note that we normally cannot identify who submitted a feedback response. Unless you can tell us what the response said, we may be unable to locate it. We normally cannot tell either whose app a statistic or failure report of the Microsoft Store is about.",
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
      {
        text: "**macOS permissions**: we request four. We do not request macOS calendar permission (events come from Google's API instead).",
        items: [
          "Microphone (for recording and dictation)",
          "Screen and system audio recording (to transcribe the other party's audio on your Mac in meeting mode)",
          "Notifications (to prompt you to record when a meeting starts, and to tell you about a forgotten or paused recording; if you decline, you get no notifications and everything else works normally)",
          "Accessibility (called System & App Protection Override since macOS 27.3; for dictation, to notice the key you chose and to put the text at the cursor of the app you are using; requested only when you turn dictation on)",
        ],
      },
      "**Minors**: mojiroku is not intended for children under 13, and we do not knowingly collect their information.",
      "**Transfers outside Japan**: every destination listed in this policy (Cloudflare, GitHub, Google, Anthropic, OpenAI, Hugging Face, Slack, Notion), and Microsoft, which distributes the Windows version, is a company outside Japan, and handles data under the laws of its country and its own policy. If you connect another AI app, see the policy of that app for its provider. For the service that syncs a folder you chose for minutes or for a backup, see the policy of that service.",
      "**Governing law**: this policy is interpreted under the laws of Japan.",
    ],
  },
  windows: {
    heading: "The Windows version",
    body: [
      "On Windows, read \"Mac\" on this page as \"PC\". The Windows version differs from the Mac version in these points:",
    ],
    bullets: [
      "**Where data is stored**: the Microsoft Store version keeps recordings, transcripts, minutes and settings in `mojiroku\\com.daichihotta.mojiroku` in your user folder (for example `C:\\Users\\<user name>\\mojiroku\\com.daichihotta.mojiroku`). The AI models are kept in an area of the app's own and are removed when you uninstall it.",
      "**API keys and integration tokens** are stored in Windows Credential Manager instead of the macOS Keychain.",
      "**Updates** come through the Microsoft Store, so the app does not ask `mojiroku.com` for a newer version.",
      "**Permissions**: only the microphone needs your permission. The other party's voice in an online meeting is recorded as the system audio of the PC, and Windows asks for no permission for that. The app shows a notification when a meeting starts only if you connect a calendar and turn this on in the app's settings (it is off by default). While you record, it can also show one about a forgotten or paused recording.",
      "**Dictation** is available from version 0.15.0 (off by default). If you dictate with one key alone, Windows tells the app about keyboard input while dictation is on, so that it notices that key. The app uses only whether the key you chose and the Ctrl, Alt, Shift and Windows keys are down, and when another key, a mouse button or the wheel was used. It neither saves nor sends which keys you press. The text is put in through the Windows clipboard. The history works as on the Mac. Whether a password field is in use is judged by what the app in front tells the accessibility features of Windows. If it is a password field, or if the app gives no answer, nothing is saved in the history. An app that does not say that its field is for a password cannot be recognized, and the text may then stay in the history.",
      "**Feedback form**: the versions of the app and of Windows are pre-filled as URL parameters.",
      "**What reaches us through the Microsoft Store**: the app itself has no mechanism to send crash reports. In the Store's developer dashboard (Partner Center), however, we may see statistics and failure reports, such as the number of downloads, and how often and when the app crashed, on which device model and which version of Windows. If optional diagnostic data is turned on in the Windows settings, Windows may also send the contents of memory to Microsoft when the app crashes, and these may include part of the information the app was handling. This is an exception to the statements on this page that data is stored only on your device and sent to no server. On preview versions of Windows from the Windows Insider Program, Microsoft may offer us a file for analysis with these contents (a CAB file). We do not download it. How Microsoft handles data is governed by the Microsoft Privacy Statement.",
      "**To remove everything**: if you chose a folder for minutes, look it up in Settings and delete the files saved there, and those in folders you chose before. Disconnect each integration and delete your API keys in the app, then uninstall it. The AI models are removed with it, but recordings and minutes stay, so delete the folder named above as well. If a token or API key could not be deleted in the app, open Credential Manager in Windows and, under Windows Credentials, delete the entries whose name contains `com.daichihotta.mojiroku`. If you made backups, delete those folders too: their names are “mojiroku” and a date. The app does not remember where you put them.",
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
