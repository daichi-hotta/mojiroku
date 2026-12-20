// ── mojiroku landing copy (English) ──
// Rewritten on 2026-12-19 to follow the Claude Design homepage draft (案5), like ja.ts.
// Same house rules as ja.ts: shipped features only; no absolute "never sent / no server"
// claims (a sign-up cloud tier is planned); the supported OS appears only in the download
// section; MCP is not featured. The "From the maker" text translates @daichi-hotta's own
// Japanese words; check with them before changing it.
// The shape must match `Copy` (= typeof ja); index.ts checks array lengths at build time.
import type { Copy } from "./index";

const en: Copy = {
  layout: {
    ogImageAlt: "mojiroku — voice to text, meetings to notes. An app that turns meeting recordings into notes.",
    skipLink: "Skip to content",
  },

  meta: {
    title: "mojiroku — Free app that turns meeting recordings into transcripts and notes",
    description:
      "mojiroku turns meeting recordings into notes. Transcription, summaries and speaker labels run on your own computer, free and with no account. It works offline once the AI models are downloaded.",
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
    sub: "mojiroku turns meeting recordings into notes. Transcription and summaries run on your own computer. No account needed, and it's free to start.",
    primaryCta: { label: "Download", href: "#download" },
    secondaryCta: { label: "See what it does", href: "#features" },
  },

  app: {
    alt: "The mojiroku window: recording history on the left, and on the right the notes for “Lab weekly” (summary and to-dos) with a playback bar.",
    newRecording: "＋ New recording",
    historyLabel: "History",
    history: ["Lab weekly", "Thesis interview", "Statistics, lecture 10", "Podcast #12", "Club planning"],
    title: "Lab weekly",
    date: "Thu, Dec 10, 2:00 PM",
    duration: "48 min",
    speakers: ["Mia", "Ken"],
    unnamed: "Speaker 3",
    tabs: ["Notes", "Transcript"],
    summaryLabel: "Summary",
    summary: "We reworked the midterm talk to put the results chapter first. Extra data collection wraps up next week.",
    todoLabel: "To-dos",
    todos: [
      { text: "Reorder the slides", who: "Mia · 12/11" },
      { text: "Send out another survey", who: "Ken · 12/16" },
    ],
    position: "12:04",
    length: "48:10",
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
    decided: ["Move the results chapter up and shorten the background."],
    todoLabel: "To-dos",
    todos: ["Reorder the slides (Mia, by 12/11)", "Send out another survey (Ken, by 12/16)"],
  },

  features: {
    heading: "What it does",
    recording: {
      title: "Recording",
      body: "Record from your mic or from an online meeting's audio. No bot joins the call.",
      sub: "You can also import audio files you already have (mp3, wav, m4a and more).",
      alt: "Recording an online meeting: level meters for the other side and for you, and the live transcript.",
      status: "Recording",
      time: "03:12",
      them: "Them",
      me: "You",
      stop: "Stop and save",
      liveLabel: "Live transcript",
      lines: [
        "Let's start with the structure of the midterm talk.",
        "The experiment part comes too late. I'd like to show results first.",
        "Agreed. We can keep the background short.",
      ],
      typing: "Okay, I'll reorder the slides by",
    },
    search: {
      title: "Speakers and search",
      body: "It tells speakers apart, and you can give them names. Search finds what was said, not just titles.",
      sub: "Works with meetings in Japanese and English.",
      alt: "Searching the transcript for “survey” and naming Speaker 3.",
      query: "survey",
      count: "2 results",
      rows: [
        { time: "12:40", speaker: "Ken", text: "We're a bit short on data, so I'll send the survey out again.", unnamed: false },
        { time: "13:05", speaker: "Speaker 3", text: "How about closing the survey next Wednesday?", unnamed: true },
        { time: "13:20", speaker: "Mia", text: "Wednesday works. I'll put the results together.", unnamed: false },
      ],
      nameLabel: "Name for Speaker 3",
      nameValue: "Yui",
      cancel: "Cancel",
      save: "Save",
    },
    minutes: {
      title: "Notes and export",
      body: "Along with a summary, it lists what was decided and what to do next.",
      sub: "Save as Markdown, PDF or subtitles, or send to Notion or Slack.",
      alt: "The notes view with a menu to copy, export, or send the notes.",
      tabs: ["Notes", "Transcript"],
      share: "Share",
      summaryLabel: "Summary",
      summary: "We reworked the midterm talk to put the results chapter first.",
      decidedLabel: "Decisions",
      decided: "Keep the background short and show results first.",
      todoLabel: "To-dos",
      todos: [
        { text: "Reorder the slides", who: "Mia · 12/11" },
        { text: "Send out another survey", who: "Ken · 12/16" },
      ],
      menuCopy: "Copy notes",
      menuExport: "Export to a file",
      exports: [
        { label: "Markdown", ext: ".md" },
        { label: "PDF", ext: ".pdf" },
        { label: "Subtitles", ext: "SRT" },
      ],
      sends: ["Send to Notion", "Send to Slack"],
    },
  },

  privacy: {
    heading: "Your data",
    body: "Recordings, transcripts and notes are saved on your own computer. They reach an outside service only when you choose to send them.",
    alt: "Recordings, transcripts and notes stay on your computer and go to an outside service only when you choose to send them.",
    local: { title: "Saved on your computer", items: ["Recordings", "Transcripts", "Notes"] },
    remote: {
      title: "Sent out only when you choose",
      items: ["Send to Notion or Slack", "Open in ChatGPT or Claude", "Make notes with your own API key"],
    },
  },

  about: {
    heading: "From the maker",
    paragraphs: [
      "I used to pay for subscription tools to take meeting notes, and the monthly cost kept adding up.",
      "At the same time, AI that runs on your own computer (local LLMs) keeps getting better. I started to think this much could be done without paying for it.",
      "I'm building mojiroku to cut my own costs, and to bring these tools to more people for less.",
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
    ],
  },

  download: {
    heading: "Download mojiroku",
    os: "macOS",
    meta: ["Apple Silicon (M1 or later) · macOS 11+ · about 12 MB", "Works with meetings in Japanese and English"],
    cta: { label: "Download for macOS", href: "/download" },
  },

  footer: {
    ariaLabel: "Footer",
    copyright: "mojiroku",
    links: [
      { label: "Privacy policy", href: "/en/privacy/" },
      { label: "GitHub", href: "https://github.com/daichi-hotta/mojiroku" },
    ],
  },
};

export default en;
