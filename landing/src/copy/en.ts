// ── mojiroku landing copy (English) ──
// Updated December 25, 2026 to match ja.ts.
// Same house rules as ja.ts: shipped features only; no absolute "never sent / no server"
// claims (a sign-up cloud tier is planned); the supported OS appears only in the download
// section; MCP is not featured. The "From the maker" text translates @daichi-hotta's own
// Japanese words; check with them before changing it.
// The shape must match `Copy` (= typeof ja); index.ts checks array lengths at build time.
import type { Copy } from "./index";

const en: Copy = {
  layout: {
    ogImageAlt: "mojiroku — voice to text, meetings to notes. An app for dictation and meeting notes.",
    skipLink: "Skip to content",
  },

  meta: {
    title: "mojiroku — Free app for dictation and meeting notes",
    description:
      "mojiroku turns what you say into text. Dictate into other apps, and make notes from meeting recordings. Transcription, summaries and speaker labels run on your own computer, free and with no account. It works offline once the AI models are downloaded.",
  },

  nav: {
    ariaLabel: "Main navigation",
    links: [
      { label: "Features", href: "#features" },
      { label: "FAQ", href: "#faq" },
      { label: "GitHub", href: "https://github.com/daichi-hotta/mojiroku" },
    ],
    cta: { label: "Download", href: "#download" },
    langSwitch: { label: "日本語", href: "/" },
  },

  hero: {
    headline: ["Voice to text,", "meetings to notes."],
    lead: [
      "mojiroku turns what you say into text.",
      "Use it to dictate into other apps and to make notes from meetings.",
      "It runs on your own computer, free and with no account.",
    ],
    primaryCta: { label: "Download", href: "#download" },
    secondaryCta: { label: "What it does", href: "#features" },
    tabs: ["Dictation", "Meeting notes"],
  },

  films: {
    label: "Intro films",
    pause: "Pause the film",
    play: "Play the film",
    dictation: "Film: spoken words appear as text in an email.",
    meeting: "Film: an online meeting is recorded, then the transcript and the notes appear.",
  },

  features: {
    heading: "What it does",
    dictation: {
      title: "Dictation",
      body: "Hold a key while you speak, then let go. The text appears at your cursor.",
      sub: "It works right inside mail, chat and other apps. Fillers like “um” and “uh” are left out automatically.",
      alt: "Film: spoken words appear as text in a chat, in a note and in a browser.",
    },
    recording: {
      title: "Recording",
      body: "Record from your mic or from an online meeting's audio. No bot joins the call.",
      sub: "Live captions and translation can appear while people speak. You can also import audio files (mp3, wav, m4a and more).",
      alt: "Film: live captions of a meeting, with a Japanese translation beside them.",
    },
    search: {
      title: "Speakers and search",
      body: "It tells speakers apart, and you can give them names. You can also search by keyword.",
      sub: "Works with meetings in Japanese and English.",
      alt: "Film: a speaker gets a name, then the transcript is searched for “survey”.",
    },
    minutes: {
      title: "Notes and export",
      body: "It writes up the summary, the decisions and the next steps.",
      sub: "Save as Markdown, PDF or a subtitle file, or send to Notion or Slack.",
      alt: "Film: a to-do in the notes is ticked off, then the notes are exported to a file.",
    },
  },

  example: {
    heading: "A transcript and the notes made from it",
    transcriptLabel: "Transcript",
    lines: [
      { time: "11:52", speaker: "Mia", text: "I feel like the experiment part comes too late in the talk." },
      { time: "12:04", speaker: "Ken", text: "Agreed. Show the results first and keep the background short." },
      { time: "12:21", speaker: "Mia", text: "Okay, I'll reorder the slides by Friday." },
      { time: "12:40", speaker: "Ken", text: "We're a bit short on data, so I'll send the survey out again." },
    ],
    connector: "Create notes",
    minutesLabel: "Notes",
    decidedLabel: "Decisions",
    decided: [{ text: "Move the results chapter up and shorten the background.", line: 1 }],
    todoLabel: "To-dos",
    todos: [
      { text: "Reorder the slides (Mia, by 12/11)", line: 2 },
      { text: "Send out another survey (Ken, by 12/16)", line: 3 },
    ],
  },

  privacy: {
    heading: "Your data",
    body: [
      "Recordings, transcripts and notes are saved on your own computer.",
      "They are not sent anywhere unless you do it yourself or set it up.",
    ],
    alt: "Recordings, transcripts and notes are saved on your computer and go to an outside service only when you send them yourself or save them or a backup in a synced folder.",
    local: { title: "Saved on your computer", items: ["Recordings", "Transcripts", "Notes"] },
    remote: {
      title: "Sent out only when you choose it",
      items: ["Send to Notion or Slack", "Open in ChatGPT or Claude", "Make notes with your own API key", "Save notes or a backup in a synced folder"],
    },
  },

  about: {
    heading: "From the maker",
    paragraphs: [
      "I used to pay for a subscription to make meeting notes, and the monthly cost bothered me.",
      "Local AI has become quite accurate lately, so I thought my own computer might be able to do much the same, and I started building this.",
      "I made it for myself, but I'd be happy if people who feel the same way use it too, for free.",
    ],
    author: { name: "daichi-hotta", href: "https://github.com/daichi-hotta" },
    authorNote: "Independent developer",
  },

  faq: {
    heading: "FAQ",
    items: [
      {
        q: "Is it really free?",
        a: "Yes. You only pay when you use a cloud AI with your own API key, and only for that use.",
      },
      {
        q: "Does it work without the internet?",
        a: "Yes. After the first download of the AI models (a few GB), it works offline.",
      },
      {
        q: "Is it safe to use?",
        a: "All of the app's source code is on GitHub, so anyone can check how it handles data. The app you download is notarized by Apple, which means Apple has scanned it for malware.",
      },
      {
        q: "How do I start dictating?",
        a: "Turn it on under “Dictation” in the app. You choose the key to hold, such as right\u00a0⌘ or fn.",
      },
    ],
  },

  download: {
    heading: "Download mojiroku",
    meta: [["Apple Silicon (M1 or later)", "macOS 11+", "about 20 MB"], ["Japanese and English"], ["Translation needs 16 GB of memory"]],
    cta: { label: "Download for macOS", href: "/download" },
  },

  changelog: {
    meta: {
      title: "Changelog | mojiroku",
      description: "What is new and what is fixed in each version of mojiroku since 0.6.0.",
    },
    title: "Changelog",
    lead: "What is new and what is fixed in each version since 0.6.0. If you already use the app, it tells you when a new version is out.",
    versionsLabel: "Versions",
    backLabel: "Back to the home page",
  },
  footer: {
    ariaLabel: "Footer",
    copyright: "mojiroku",
    links: [
      { label: "Ways to use it", href: "/en/use-cases/" },
      { label: "Open source", href: "/en/open-source/" },
      { label: "Changelog", href: "/en/changelog/" },
      { label: "Privacy policy", href: "/en/privacy/" },
      { label: "GitHub", href: "https://github.com/daichi-hotta/mojiroku" },
    ],
  },
};

export default en;
