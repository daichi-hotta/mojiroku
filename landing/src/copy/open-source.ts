// Text of /open-source and /en/open-source (#10).
//
// Say only what a reader can check in the repository, and name what they cannot check.
import type { Locale } from "./index";

const REPO = "https://github.com/daichi-hotta/mojiroku";
const RELEASES = "https://github.com/daichi-hotta/mojiroku-releases/releases";
export const file = (path: string) => `${REPO}/blob/main/${path}`;

export interface OpenSourceCopy {
  meta: { title: string; description: string };
  title: string;
  lead: string[];
  repo: { label: string; href: string };
  code: {
    heading: string;
    body: string[];
    /** `sources`: paths in the repository. */
    rows: { claim: string; sources: string[] }[];
    policyLink: { label: string; href: string };
  };
  try: { heading: string; body: string[] };
  build: { heading: string; body: string[]; links: { label: string; href: string }[] };
  license: {
    heading: string;
    body: string[];
    columns: { can: string; condition: string };
    rows: { can: string; condition: string }[];
    note: string;
    links: { label: string; href: string }[];
  };
  join: { heading: string; body: string[]; links: { label: string; href: string }[] };
  backLabel: string;
}

const ja: OpenSourceCopy = {
  meta: {
    title: "オープンソースの文字起こしアプリ | mojiroku",
    description:
      "mojiroku は、ソースコードを公開しているオープンソース（AGPL-3.0）の文字起こし・議事録アプリです。録音がどう扱われるかをコードで確かめる方法と、ライセンスでできることをまとめています。",
  },
  title: "mojiroku はオープンソースです",
  lead: [
    "mojiroku は、会議の文字起こしと議事録づくり、音声入力ができるアプリです。ソースコードはすべて GitHub で公開しています。",
    "会議の録音を扱うアプリだからこそ、データの扱いを誰でも確かめられるようにしました。",
  ],
  repo: { label: "GitHub でコードを見る", href: REPO },
  code: {
    heading: "コードで確かめられること",
    body: ["データの扱いについて説明していることと、それをしている場所です。"],
    rows: [
      {
        claim: "文字起こしは、自分のパソコンの中で行います。",
        sources: ["crates/mojiroku-core/src/stt"],
      },
      {
        claim: "録音、文字起こし、議事録は、自分のパソコンの中のデータベースとファイルに保存します。",
        sources: ["crates/mojiroku-core/src/store", "src-tauri/src/audio/spool.rs"],
      },
      {
        claim: "mojiroku が要約のために文字起こしをクラウドの AI に送るのは、自分の API キーを入れて、クラウドを選んだときだけです。自分で ChatGPT や Claude に渡す機能は別にあり、プライバシーポリシーに書いています。",
        sources: ["src-tauri/src/commands/transcription.rs", "crates/mojiroku-core/src/summarize"],
      },
      {
        claim: "音声入力の履歴の音声は、3日たつと消します。そのときアプリが動いていなければ、次に起動したときに消します。",
        sources: ["src-tauri/src/dictation/history.rs", "crates/mojiroku-core/src/dictation/history.rs"],
      },
      {
        claim: "アプリの接続先は、プライバシーポリシーの一覧に書いています。コードにある https の接続先が一覧から漏れていないかを、このサイトを作るたびに自動で調べます。",
        sources: ["landing/scripts/check-privacy-hosts.mjs"],
      },
    ],
    policyLink: { label: "通信する相手の一覧を見る", href: "/privacy/" },
  },
  try: {
    heading: "コードを読まずに確かめる",
    body: [
      "まず、インターネットにつないだまま、短い録音を1つして、文字起こしと議事録を作ります。必要な AI のモデルは、このときにダウンロードされます。そのあと Wi-Fi を切って、もう一度試してみてください。録音、文字起こし、議事録づくりは、インターネットがなくても動きます（要約の AI をクラウドに変えている場合を除きます）。",
      "通信を監視するアプリを使っている場合は、mojiroku がいつ、どこにつなぐかも見られます。モデルなどのダウンロードは、一覧にある接続先から配信用の別のサーバーへ移ることがあります。",
    ],
  },
  build: {
    heading: "ダウンロードするアプリとコードの関係",
    body: [
      "配布しているアプリは、公開しているコードから GitHub の上で自動で作っています。どの時点のコードから作ったかは、各バージョンのリリースのページに書いてあります。できたアプリには開発者の署名が付き、Apple がマルウェアの検査をしています。",
      "ただし、配布しているアプリが公開しているコードとまったく同じ内容かどうかを、手元で照らし合わせる仕組みはまだありません。そこまで確かめたいときは、自分でコードからアプリを作れます。",
    ],
    links: [
      { label: "リリースのページ（英語）", href: RELEASES },
      { label: "アプリを作る自動処理の内容", href: file(".github/workflows/release.yml") },
      { label: "コードからアプリを作る手順（英語）", href: `${REPO}#build-from-source` },
    ],
  },
  license: {
    heading: "ライセンスは AGPL-3.0",
    body: [
      "バージョン 0.6.0 からの mojiroku には、AGPL-3.0（またはそれ以降の版）というオープンソースのライセンスが付いています。誰でも使って、調べて、変えて、配れます。変えたものを広めるときは、受け取る人にも同じ自由を渡すのが条件です。",
    ],
    columns: { can: "できること", condition: "条件" },
    rows: [
      { can: "無料で使う。仕事で使うこともできます。", condition: "ありません。" },
      { can: "コードを調べる。自分用に変える。", condition: "ありません。" },
      {
        can: "そのまま、または変えて、ほかの人に配る。",
        condition: "同じライセンスで、ソースコードも渡します。",
      },
      {
        can: "変えたものを、ネットワーク越しにほかの人に使ってもらう。",
        condition: "使う人が、変えたあとのソースコードを受け取れるようにします。",
      },
    ],
    note: "この表は要点だけです。正確な条件はライセンスの本文をご覧ください。AI のモデルには、それぞれ別のライセンスがあります。",
    links: [
      { label: "ライセンスの本文（英語）", href: file("LICENSE") },
      { label: "使っている部品と AI モデルのライセンス（英語）", href: file("NOTICE") },
    ],
  },
  join: {
    heading: "不具合の報告と、開発への参加",
    body: [
      "うまく動かないことや、ほしい機能は、アプリの「フィードバックを送る」か、プライバシーポリシーにあるメールアドレスで教えてください。わかっている不具合や予定は、GitHub の Issue で誰でも読めます。",
      "コードの変更を送るときは、貢献者の同意書（CLA）への同意をお願いしています。書いたコードの著作権は、書いた人に残ります。",
    ],
    links: [
      { label: "連絡先を見る", href: "/privacy/#contact" },
      { label: "GitHub の Issue を読む", href: `${REPO}/issues` },
      { label: "参加の手引き（英語）", href: file("docs/CONTRIBUTING.md") },
    ],
  },
  backLabel: "トップページに戻る",
};

const en: OpenSourceCopy = {
  meta: {
    title: "Open source transcription and meeting notes | mojiroku",
    description:
      "mojiroku is an open source app (AGPL-3.0) for transcription and meeting notes on your own computer. See how to check in the code what happens to your recordings, and what the license lets you do.",
  },
  title: "mojiroku is open source",
  lead: [
    "mojiroku is an app for meeting transcripts, meeting notes and dictation. All of its source code is public on GitHub.",
    "You trust it with recordings of your meetings, so anyone should be able to check what it does with them.",
  ],
  repo: { label: "See the code on GitHub", href: REPO },
  code: {
    heading: "What you can check in the code",
    body: ["What we say about your data, and the place in the code that does it."],
    rows: [
      {
        claim: "Transcription runs on your own computer.",
        sources: ["crates/mojiroku-core/src/stt"],
      },
      {
        claim: "Recordings, transcripts and notes are kept in a database and files on your own computer.",
        sources: ["crates/mojiroku-core/src/store", "src-tauri/src/audio/spool.rs"],
      },
      {
        claim: "mojiroku sends a transcript to a cloud AI for a summary only when you enter your own API key and choose the cloud. You can also hand a transcript to ChatGPT or Claude yourself. The privacy policy describes both ways.",
        sources: ["src-tauri/src/commands/transcription.rs", "crates/mojiroku-core/src/summarize"],
      },
      {
        claim: "The audio in the dictation history is deleted after 3 days, or at the next start if the app was not running then.",
        sources: ["src-tauri/src/dictation/history.rs", "crates/mojiroku-core/src/dictation/history.rs"],
      },
      {
        claim: "The privacy policy lists the hosts the app connects to. Each build of this website checks that none of the https hosts it connects to in the code is missing from the list.",
        sources: ["landing/scripts/check-privacy-hosts.mjs"],
      },
    ],
    policyLink: { label: "See the list of hosts", href: "/en/privacy/" },
  },
  try: {
    heading: "How to check without reading code",
    body: [
      "First make one short recording with its transcript and notes while you are online. The app downloads the AI models it needs as it goes. Then turn off Wi-Fi and do the same again. Recording, transcription and notes work without the internet, unless you changed the summary to a cloud AI.",
      "If you use an app that watches network traffic, you can also see when mojiroku connects and where to. Downloads, such as the AI models, can be passed on from a listed host to a delivery server with another name.",
    ],
  },
  build: {
    heading: "The app you download and the code",
    body: [
      "The app is built automatically on GitHub from the public code. The release page of each version says which state of the code it was built from. The app is signed by the developer, and Apple has scanned it for malware.",
      "There is no way yet to compare the download with the code and prove that they match exactly. If you need that certainty, you can build the app from the code yourself.",
    ],
    links: [
      { label: "Release pages", href: RELEASES },
      { label: "The steps that build the app", href: file(".github/workflows/release.yml") },
      { label: "How to build the app from source", href: `${REPO}#build-from-source` },
    ],
  },
  license: {
    heading: "The license is AGPL-3.0",
    body: [
      "Since version 0.6.0, mojiroku comes under an open source license, the AGPL-3.0 or any later version of it. Anyone may use, study, change and share it. If you pass on a changed version, the people who get it must have the same freedom.",
    ],
    columns: { can: "What you can do", condition: "Condition" },
    rows: [
      { can: "Use it for free, also at work.", condition: "None." },
      { can: "Study the code, and change it for yourself.", condition: "None." },
      {
        can: "Share it with others, changed or not.",
        condition: "Pass on the source code too, under the same license.",
      },
      {
        can: "Let others use your changed version over a network.",
        condition: "Offer those users the source code of your version.",
      },
    ],
    note: "This table covers only the main points. The text of the license is what counts. The AI models have licenses of their own.",
    links: [
      { label: "Text of the license", href: file("LICENSE") },
      { label: "Licenses of the parts and AI models in use", href: file("NOTICE") },
    ],
  },
  join: {
    heading: "Report a problem or take part",
    body: [
      "If something does not work or you miss a feature, use \"Send feedback\" in the app or the mail address in the privacy policy. Known problems and plans are in the GitHub issues, which anyone can read.",
      "To send a change to the code, you need to agree to a contributor agreement (CLA). You keep the copyright of what you write.",
    ],
    links: [
      { label: "See the mail address", href: "/en/privacy/#contact" },
      { label: "Read the GitHub issues", href: `${REPO}/issues` },
      { label: "Guide for contributors", href: file("docs/CONTRIBUTING.md") },
    ],
  },
  backLabel: "Back to the home page",
};

export function getOpenSourceCopy(locale: Locale): OpenSourceCopy {
  return locale === "en" ? en : ja;
}
