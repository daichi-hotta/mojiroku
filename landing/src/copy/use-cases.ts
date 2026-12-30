// Text of /use-cases and of the three pages below it, in both languages (#250).
//
// Describe only what the released app does. Mention the OS only in the download section of the home
// page. The pictures show the real app with invented meetings (src/images/use-cases).
import type { Locale } from "./index";

export const useCases = ["seminar", "interview", "lecture"] as const;
export type UseCase = (typeof useCases)[number];

interface Step {
  heading: string;
  body: string[];
  /** File in src/images/use-cases/<locale>/ and what it shows. */
  image?: { file: string; alt: string };
}

interface CaseCopy {
  meta: { title: string; description: string };
  title: string;
  /** What the list of all pages says about this one. */
  summary: string;
  lead: string[];
  steps: Step[];
  /** What to know before the first recording. */
  notes: string[];
}

export interface UseCasesCopy {
  index: { meta: { title: string; description: string }; title: string; lead: string };
  notesHeading: string;
  othersHeading: string;
  download: { label: string; note: string };
  allLabel: string;
  backLabel: string;
  cases: Record<UseCase, CaseCopy>;
}

const ja: UseCasesCopy = {
  index: {
    meta: {
      title: "使い方の例 | mojiroku",
      description:
        "無料の文字起こしアプリ mojiroku を、ゼミの議事録、インタビューの文字起こし、講義の録音に使う手順を、実際の画面で紹介します。",
    },
    title: "使い方の例",
    lead: "mojiroku でできることを、場面ごとに実際の画面で紹介します。",
  },
  notesHeading: "はじめる前に",
  othersHeading: "ほかの使い方",
  download: {
    label: "ダウンロードへ",
    note: "無料で、アカウント登録もいりません。最初に AI のモデル（数 GB）をダウンロードします。",
  },
  allLabel: "使い方の例",
  backLabel: "トップページに戻る",
  cases: {
    seminar: {
      meta: {
        title: "ゼミや研究室の議事録を録音から作る方法 | mojiroku",
        description:
          "ゼミや研究室の打ち合わせを録音して、決まったことと「やること」の入った議事録にする手順です。対面でもオンラインでも使えて、無料です。録音は自分のパソコンの中に残ります。",
      },
      title: "ゼミや研究室の打ち合わせを議事録にする",
      summary: "録音から、決まったことと「やること」をまとめます。次の回には、前回までの続きから話を始められます。",
      lead: [
        "ゼミの議論に加わりながら、メモも取るのは大変です。mojiroku で録音しておけば、終わったあとに文字起こしと議事録を作れます。",
        "録音も議事録も、自分のパソコンの中に保存されます。まだ発表していない研究の話も、自分で送ったり、同期しているフォルダに保存したりしないかぎり外に出ません。",
      ],
      steps: [
        {
          heading: "会議を録音する",
          body: [
            "教室や研究室で集まるときは「対面・ひとりで」、Zoom などを使うときは「オンライン会議」を選びます。オンラインの会議にボットは入りません。",
            "話した言葉は、その場で字幕になります。オンライン会議では、自分の発言が右に、相手の発言が左に出ます。",
          ],
          image: { file: "seminar-live", alt: "録音中の画面。参加者の名前と、左右に分かれた字幕が出ている。" },
        },
        {
          heading: "議事録を作る",
          body: [
            "録音を止めると、誰の発言かを分けた文字起こしができます。そこから「議事録を作成」を押すと、決まったこと、やること、話の流れの3つにまとまります。",
            "話の流れの時刻を押すと、その話題の音声を聞けます。",
          ],
          image: { file: "seminar-minutes", alt: "議事録の画面。決まったことが2つ、担当者と期限の付いたやることが2つ、話の流れが並んでいる。" },
        },
        {
          heading: "前回の続きから始める",
          body: [
            "毎回同じ名前を付けて議事録を作ると、「この定例のまとめ」に、最近12回分の決まったことと、終わっていない「やること」が集まります。",
            "決まったことを押すと、文字起こしの中で、その話をしている所が開きます。",
          ],
          image: { file: "seminar-series", alt: "「この定例のまとめ」の画面。3回分のゼミで決まったことが日付ごとに並んでいる。" },
        },
        {
          heading: "みんなに配る",
          body: [
            "議事録だけを配るときは、「共有」からコピーして貼り付けるか、つないだ Slack に送ります。",
            "Markdown や PDF で保存したり、Notion に送ったりすることもできます。こちらには、文字起こしの全文も入ります。",
          ],
        },
      ],
      notes: [
        "録音する前に、参加する人みんなに許可をもらってください。",
        "先生や学生の名前、専門用語は、設定の「用語」に登録しておくと、正しく書かれやすくなります。",
        "9人以上が話すときは、設定の「AIモデル」で「9人以上の会議」を選びます。はじめの設定で分けられるのは8人までです。",
        "とても長い会議では、議事録から途中の話が抜けることがあります。Mac の中の AI を使うときの目安は、メモリが 16 GB 以上で Qwen3.5 のモデルなら2時間半、それ以外は1時間半です。抜けた部分は画面に出ます。「オンライン会議」の録音は、1回3時間までです。",
        "議事録は AI が作るので、間違えることがあります。名前を付けていない人は「話者1」や「相手1」のように書かれます。配る前に、日付や担当者を確かめてください。",
      ],
    },
    interview: {
      meta: {
        title: "インタビューの文字起こしを無料で、パソコンの中だけで | mojiroku",
        description:
          "卒論や取材のインタビューを文字起こしする手順です。スマートフォンや IC レコーダーの録音も読み込めます。話者を分け、音声を聞きながら直して、テキストで書き出せます。",
      },
      title: "インタビューを文字起こしする",
      summary: "話した人ごとに分かれた文字起こしを、音声を聞きながら直して、分析や原稿に使えます。",
      lead: [
        "1時間のインタビューを手で書き起こすと、何時間もかかります。mojiroku は、話した人ごとに分かれた下書きを作ります。あとは、使う所を音声で確かめて直すだけです。",
        "文字起こしは自分のパソコンの中で行います。協力してくれた人の声を、文字起こしのサービスに預けずにすみます。",
      ],
      steps: [
        {
          heading: "録音するか、ファイルを読み込む",
          body: [
            "その場で録音するときは「対面・ひとりで」を、オンラインのインタビューでは「オンライン会議」を選びます。",
            "スマートフォンや IC レコーダーで録った音声は、「音声ファイル」から読み込めます。mp3、m4a、wav などに対応しています。",
          ],
        },
        {
          heading: "話した人ごとに読む",
          body: [
            "声の違いから、誰の発言かを分けます。名前は自由に付けられるので、「協力者C」のように、本名を出さない書き方もできます。",
            "名前を付けると、声の特徴も「話者ライブラリ」に登録され、次の録音で同じ人を見分けるのに使われます。残したくないときは、名前を付ける画面で「話者ライブラリにも登録する」をオフにします。",
            "文字起こしの中を、キーワードで検索できます。",
          ],
          image: { file: "interview-transcript", alt: "インタビューの文字起こしの画面。聞き手と「協力者C」の発言が、時刻と一緒に並んでいる。" },
        },
        {
          heading: "音声を聞いて、引用する所を直す",
          body: ["行の時刻を押すと、そこから音声が流れます。違っている所は、鉛筆の印を押すとその場で直せます。"],
          image: { file: "interview-edit", alt: "文字起こしの1行を直している画面。" },
        },
        {
          heading: "分析や原稿に使う",
          body: ["テキストや Markdown、字幕ファイルで書き出せます。文字起こし全体をコピーすることもできます。"],
          image: { file: "interview-export", alt: "書き出しのメニュー。Markdown、テキスト、字幕、PDF、音声ファイルから選べる。" },
        },
      ],
      notes: [
        "録音の同意の取り方や、データを置いてよい場所は、所属する学校や会社の決まりに従ってください。",
        "「えーと」などの言い淀みや、短い相づちは、文字起こしに出ないことがあります。一字一句の記録が要るときは、音声と照らし合わせてください。",
        "声が重なった所や、周りがうるさい所は、間違いが増えます。録音する機器は、話す人の近くに置いてください。",
      ],
    },
    lecture: {
      meta: {
        title: "講義の録音を文字起こしして復習に使う方法 | mojiroku",
        description:
          "オンライン講義や授業を録音して、文字起こしと、話題ごとの目次を作る手順です。分からない所は録音に質問できます。無料で、パソコンの中だけで動きます。",
      },
      title: "講義を録音して、あとから探せるノートにする",
      summary: "話題ごとに聞き直したり、分からない所を録音に質問したりできます。",
      lead: [
        "講義では、書き写している間に話が先へ進みます。mojiroku で録音しておけば、聞くことに集中して、あとから必要な所だけを読み直せます。",
        "文字起こしも質問への答えも、自分のパソコンの中で作ります。",
      ],
      steps: [
        {
          heading: "自分の声を入れずに録音する",
          body: [
            "オンラインの講義では、始める前に「自分の声は録音しない」をオンにして、「オンライン会議」を押します。パソコンから出る音だけが録音され、マイクは使いません。",
            "教室では「対面・ひとりで」を選びます。録音したファイルがあれば、「音声ファイル」から読み込めます。",
          ],
          image: { file: "lecture-home", alt: "録音を始める画面。「自分の声は録音しない」がオンになっている。" },
        },
        {
          heading: "話題ごとに聞き直す",
          body: [
            "議事録を作ると、講義の話題が、始まった時刻と一緒に並びます。時刻を押すと、そこから聞けます。",
            "レポートの締め切りのような、やることも拾い出します。",
          ],
          image: { file: "lecture-flow", alt: "統計学の講義の議事録。レポートの締め切りと、時刻の付いた5つの話題が並んでいる。" },
        },
        {
          heading: "分からない所を録音に質問する",
          body: [
            "「質問する」に書くと、講義で話された内容から答えます。もとになった発言も出るので、答えが合っているかを自分で確かめられます。",
          ],
          image: { file: "lecture-ask", alt: "「有意水準を先に決めるのはなぜ？」という質問に、答えと、もとになった2つの発言が出ている画面。" },
        },
        {
          heading: "英語の講義に訳を付ける",
          body: [
            "録音やファイルの読み込みの前に、文字起こしの言語を英語にします。設定か、録音中の画面の上で選べます。日本語のままだと、英語の話が正しく文字になりません。",
            "できた文字起こしの各行の下に、日本語の訳を付けられます。訳は、メモリが 16 GB 以上のパソコンで使えます。",
          ],
        },
      ],
      notes: [
        "録音してよいかを、先に先生に確かめてください。録音や文字起こしを人に配るときも、許可が要ります。",
        "「オンライン会議」の録音は、1回3時間までです。3時間になると、自動で保存して止まります。",
        "とても長い講義では、議事録や質問の答えから、途中の話が抜けることがあります。Mac の中の AI を使うときの目安は、メモリが 16 GB 以上で Qwen3.5 のモデルなら2時間半、それ以外は1時間半です。抜けた部分は画面に出ます。休憩の所などで録音を分けると、抜けにくくなります。",
        "AI の答えは間違えることがあります。試験やレポートに使う前に、もとになった発言か教科書で確かめてください。",
      ],
    },
  },
};

const en: UseCasesCopy = {
  index: {
    meta: {
      title: "Ways to use mojiroku",
      description:
        "How to use mojiroku, a free transcription app, for meeting notes in a lab, for interviews and for lectures, step by step and with pictures of the app.",
    },
    title: "Ways to use mojiroku",
    lead: "What mojiroku does in three situations, with pictures of the app.",
  },
  notesHeading: "Before you start",
  othersHeading: "Other ways to use it",
  download: {
    label: "Go to the download",
    note: "It is free and needs no account. At first it downloads AI models of a few GB.",
  },
  allLabel: "Ways to use it",
  backLabel: "Back to the home page",
  cases: {
    seminar: {
      meta: {
        title: "Meeting notes for your lab or seminar from a recording | mojiroku",
        description:
          "How to record a lab meeting or seminar and turn it into notes with decisions and to-dos. It works in a room and online, it is free, and the recording stays on your own computer.",
      },
      title: "Turn lab meetings and seminars into notes",
      summary: "Get the decisions and to-dos out of a recording, and start the next meeting where the last one ended.",
      lead: [
        "It is hard to take part in a discussion and write it down at the same time. Record it with mojiroku, and make the transcript and the notes afterwards.",
        "The recording and the notes are kept on your own computer. Research you have not published yet stays there unless you send it or save it in a synced folder yourself.",
      ],
      steps: [
        {
          heading: "Record the meeting",
          body: [
            "Choose \"In person or solo\" when you meet in a room, and \"Online meeting\" for Zoom and similar apps. No bot joins the online meeting.",
            "You see captions while people speak. In an online meeting, your own words are on the right and those of the others on the left.",
          ],
          image: { file: "seminar-live", alt: "A running recording with the names of the participants and captions on two sides." },
        },
        {
          heading: "Make the notes",
          body: [
            "When you stop, you get a transcript that tells the speakers apart. Press \"Create minutes\", and it becomes three parts: decisions, to-dos and the flow of the talk.",
            "Click a time in the flow to hear that topic.",
          ],
          image: { file: "seminar-minutes", alt: "Minutes with two decisions, two to-dos with a person and a date, and the topics with their times." },
        },
        {
          heading: "Start where the last meeting ended",
          body: [
            "Give the meeting the same name and create the minutes every time. \"Digest of this series\" then collects the decisions and open to-dos of the last 12 meetings.",
            "Click a decision to open the place in the transcript where it was discussed.",
          ],
          image: { file: "seminar-series", alt: "The digest of a series, with the decisions of three meetings by date." },
        },
        {
          heading: "Share it with the others",
          body: [
            "To share only the minutes, copy them from the \"Share\" menu or send them to Slack once it is connected.",
            "You can also save a Markdown or PDF file or send the meeting to Notion. These contain the whole transcript too.",
          ],
        },
      ],
      notes: [
        "Ask everyone for permission before you record.",
        "Add names and technical terms to \"Terms\" in Settings, so that they are more often spelled right.",
        "If more than 8 people speak, choose \"More than 8 people\" under AI models in Settings. The first setting separates up to 8.",
        "In a very long meeting, the minutes can miss a part in the middle. With the AI on your Mac, this starts at about two and a half hours with 16 GB of memory or more and a Qwen3.5 model, and at an hour and a half otherwise. The app tells you which part is missing. An \"Online meeting\" recording can be 3 hours long.",
        "An AI writes the notes, and it can be wrong. Somebody without a name is called \"Speaker 1\" or \"Guest 1\". Check dates and names before you share them.",
      ],
    },
    interview: {
      meta: {
        title: "Transcribe interviews for free on your own computer | mojiroku",
        description:
          "How to transcribe an interview for a thesis or an article. Import recordings from your phone, tell the speakers apart, correct the text while you listen, and export it.",
      },
      title: "Transcribe an interview",
      summary: "Get a transcript by speaker, correct it while you listen, and use it for your analysis or article.",
      lead: [
        "Typing out an hour of interview takes many hours. mojiroku writes a draft that tells the speakers apart. You then listen to the parts you need and correct them.",
        "The transcript is made on your own computer, so you do not have to give the voice of the person you interviewed to a transcription service.",
      ],
      steps: [
        {
          heading: "Record it, or import a file",
          body: [
            "Choose \"In person or solo\" to record on the spot, or \"Online meeting\" for an interview online.",
            "Use \"Audio file\" for a recording from your phone or voice recorder. mp3, m4a, wav and other formats work.",
          ],
        },
        {
          heading: "Read it by speaker",
          body: [
            "mojiroku tells the speakers apart by their voices. You choose the names, so you can write \"Participant C\" and leave the real name out.",
            "When you name a speaker, a voiceprint is saved in the speaker library too, to recognize that person in later recordings. If you must not keep it, turn off \"Also add to the speaker library\" where you type the name.",
            "You can search the transcript for a word.",
          ],
          image: { file: "interview-transcript", alt: "The transcript of an interview, with the lines of the interviewer and of \"Participant C\" and their times." },
        },
        {
          heading: "Listen, and correct what you quote",
          body: ["Click the time of a line to hear it. If a word is wrong, press the pencil and correct it on the spot."],
          image: { file: "interview-edit", alt: "One line of the transcript while it is being corrected." },
        },
        {
          heading: "Use it for your analysis or article",
          body: ["Export the transcript as text, Markdown or subtitles, or copy all of it."],
          image: { file: "interview-export", alt: "The export menu with Markdown, text, subtitles, PDF and the audio file." },
        },
      ],
      notes: [
        "Follow the rules of your school or company on consent and on where recordings may be kept.",
        "Fillers such as \"um\" and short replies can be missing from the transcript. If you need every word, compare it with the audio.",
        "There are more mistakes where people talk at the same time or the room is loud. Put the recorder close to the people who speak.",
      ],
    },
    lecture: {
      meta: {
        title: "Record a lecture and turn it into searchable notes | mojiroku",
        description:
          "How to record an online lecture or a class and get a transcript and a list of topics with times. Ask the recording about what you did not understand. Free, and on your own computer.",
      },
      title: "Turn a lecture into notes you can search",
      summary: "Listen to one topic again, or ask the recording about something you did not understand.",
      lead: [
        "While you write down one sentence, the lecture moves on to the next. Record it with mojiroku, listen, and read only the parts you need later.",
        "The transcript and the answers to your questions are made on your own computer.",
      ],
      steps: [
        {
          heading: "Record without your own voice",
          body: [
            "For an online lecture, turn on \"Leave my voice out\" and then press \"Online meeting\". Only the sound of your computer is recorded, and the microphone stays off.",
            "In a classroom, choose \"In person or solo\". If you already have a recording, import it with \"Audio file\".",
          ],
          image: { file: "lecture-home", alt: "The start of a recording with \"Leave my voice out\" turned on." },
        },
        {
          heading: "Listen again by topic",
          body: [
            "Create the minutes, and the topics of the lecture appear with the time each one started. Click a time to listen from there.",
            "To-dos, such as the deadline of a report, are listed too.",
          ],
          image: { file: "lecture-flow", alt: "Minutes of a statistics lecture with the deadline of a report and five topics with times." },
        },
        {
          heading: "Ask the recording",
          body: [
            "Write a question under \"Ask\", and the answer comes from what was said in the lecture. The lines behind it are shown, so you can check it yourself.",
          ],
          image: { file: "lecture-ask", alt: "The question \"Why choose the significance level first?\" with an answer and the two lines behind it." },
        },
        {
          heading: "Add a translation",
          body: [
            "For a lecture in Japanese, set the transcription language to Japanese before you record or import it. You find it in Settings and at the top of a running recording. With English selected, Japanese speech does not come out right.",
            "Then add an English translation below each line of the transcript. This needs a computer with 16 GB of memory or more.",
          ],
        },
      ],
      notes: [
        "Ask the teacher first if you may record. You also need permission to pass on the recording or the transcript.",
        "An \"Online meeting\" recording can be up to 3 hours long. At 3 hours it is saved and stops by itself.",
        "In a very long lecture, the minutes and answers can miss a part in the middle. With the AI on your Mac, this starts at about two and a half hours with 16 GB of memory or more and a Qwen3.5 model, and at an hour and a half otherwise. The app tells you which part is missing. It helps to start a new recording at a break.",
        "Answers of an AI can be wrong. Check them against the lines behind them or your textbook before you use them.",
      ],
    },
  },
};

export function getUseCasesCopy(locale: Locale): UseCasesCopy {
  return locale === "en" ? en : ja;
}
