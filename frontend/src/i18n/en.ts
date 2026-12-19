// UI dictionary (English). Must match the shape of ja.ts (`Dict`); tsc enforces it.
import type { Dict } from "./ja";

const en: Dict = {
  common: {
    save: "Save",
    cancel: "Cancel",
    delete: "Delete",
    close: "Close",
    open: "Open",
    retry: "Retry",
    loading: "Loading…",
    clickToRename: "Click to rename",
  },

  app: {
    meetingBar: {
      backToMeeting: "Back to meeting",
      saving: "Saving…",
      stopAndSave: "Stop & save",
    },
    // 会議開始の自動録音プロンプト（ADR-0026）。
    meetingStartPrompt: {
      heading: "Meeting started",
      body: (title: string) => `Record “${title}”?`,
      record: "Record this meeting",
      dismiss: "Dismiss",
    },
    systemAudioDenied:
      "Please allow screen and system audio recording (System Settings > Privacy & Security)",
    longRecordingWarn:
      "Recording has passed 90 minutes — long meetings use more memory. Stopping to save periodically is safer",
    autoStopAtLimit:
      "Reached 3 hours — saving and stopping automatically (memory protection for long meetings)",
  },

  sidebar: {
    collapse: "Collapse sidebar",
    expand: "Expand sidebar",
    newRecording: "New recording",
    newShort: "New",
    meetingRecording: "Meeting in progress",
    micRecording: "Recording",
    nav: {
      history: "History",
      speakers: "Speaker library",
      settings: "Settings",
    },
    recordingDot: "Recording",
    recent: "Recent",
    recentEmpty: "Nothing yet",
    sendFeedback: "Send feedback",
  },

  home: {
    title: "New recording",
    scenePrompt: "What do you want to record?",
    online: {
      title: "Online meeting",
      desc: "Records their voices and yours",
      recording: "Recording",
    },
    inPerson: {
      title: "In person or solo",
      desc: "Records the microphone only",
    },
    file: {
      title: "Audio file",
      desc: "Transcribe a file you already have",
    },
    busyDesc: "Not available while a meeting is recording",
    upcoming: "Coming up",
    recordThisMeeting: "Record this meeting",
    recordOnly: {
      label: "Save audio only",
      title: "Save audio only (transcribe later)",
      desc: "Saves just the audio without transcribing on stop/import. You can process it later from the detail view's “Transcribe” action.",
    },
    micBusy: "A recording is in progress. Stop it first, then try again",
    meetingBusy: "A meeting is being recorded. Stop it first, then try again",
    unsupportedFile: "Unsupported file type",
    audioFilterName: "Audio files",
  },


  history: {
    title: "History",
    searchPlaceholder: "Search titles and what was said",
    clearSearch: "Clear search",
    filters: {
      all: "All",
      week: "This week",
      untranscribed: "Not transcribed",
    },
    count: (n: number) => (n === 1 ? "1 item" : `${n} items`),
    countMatch: (n: number) => (n === 1 ? "1 match" : `${n} matches`),
    empty: {
      noMatch: (q: string) => `No results for “${q}”`,
      noneFiltered: "No recordings match this filter",
      none: "No recordings yet",
      hint: "Transcribe audio from Home and it will show up here",
    },
    state: {
      processing: "Processing",
      failed: "Failed",
      untranscribed: "Not transcribed",
      noSpeech: "No speech",
      summarized: "Has summary",
      transcribed: "Transcribed",
    },
    deleted: "Deleted",
    renamed: "Title updated",
    renameTitle: "Rename",
    rename: "Rename",
    transcribe: "Transcribe",
    keep: "Keep",
    generateTitle: "Generate a title from the transcript",
    titleGenerated: "Title generated",
    generateTitleCloudTitle: "Generate the title in the cloud?",
    generateTitleCloudBody:
      "Your summary engine is set to cloud, so the transcript will be sent to the cloud AI to create the title.",
    generateTitleCloudConfirm: "Send and generate",
    deleteConfirmTitle: "Delete this recording?",
    deleteConfirmBody: (title: string) =>
      `“${title}”, along with its transcript and summaries, will be deleted. This cannot be undone.`,
  },

  setup: {
    readyNextMeeting: "The model is ready. This meeting has no live transcript, but it is transcribed when you stop and save. Live transcripts appear from your next meeting.",
    home: {
      title: "Set up the transcription model first",
      body: "Downloads the model used for transcription. You can record before it finishes.",
    },
    meeting: {
      title: "Live transcription needs a model",
      body: "You can record and save without it. To see the transcript during the meeting, download it first.",
    },
    live: {
      title: "No live transcript for this meeting",
      body: "The transcription model is not downloaded yet. Recording continues and is transcribed when you stop and save. Download it now to see live transcripts from your next meeting.",
    },
  },

  meeting: {
    translation: {
      title: "Live translation",
      preview: "Preview",
      target: "Translate into",
      japanese: "Japanese",
      english: "English",
      enable: "Translate",
      disable: "Turn off",
      description: "Translate captions on this Mac. Completed translations are saved with the meeting.",
      downloadHint: "Requires 16 GB RAM and a 5.68 GB model. Prepare the model in Settings before a meeting.",
      about: "Info",
      retained: "Completed translations stay available when you navigate, change language, or turn translation off.",
      savedTitle: "Live translations",
      savedHint: "Saved live captions; wording may differ from the final transcript.",
      savedEmpty: "No completed live translations were saved for this recording.",
      saveInvalid: "Could not prepare translations for saving. Recording is still running; translations are retained.",
      savedFailed: "Could not load saved translations.",
      historyFull: "Translation history is full. Recording continues; stop and save to start a new meeting.",
      temporary: "Temporary preview only. Translations are cleared when you turn this off, change language, leave this screen, or stop recording. They are not saved.",
      preparing: "Preparing translation…",
      downloading: "Downloading model…",
      waiting: "Waiting for another local AI task…",
      translating: "Translating…",
      listening: "Waiting for live captions…",
      pending: "pending",
      unavailable: "Live translation is unavailable on this Mac. It requires at least 16 GB of RAM. Recording continues.",
      failed: "Translation paused. Check your connection and available storage, then retry. Recording continues.",
      retry: "Retry translation",
      skipped: "Some older captions were skipped to keep up.",
      results: "Translated captions",
      tooLong: "This caption is too long to translate live.",
      rowFailed: "Translation unavailable.",
      rowSkipped: "Skipped to catch up.",
      rowQueued: "Waiting to translate…",
      sameLanguage: (language: string) =>
        `This meeting is transcribed in ${language}, so translating into ${language} changes nothing. To translate a meeting in the other language, set the transcription language to it in Settings before the meeting starts.`,
      show: "Show live translation",
      hide: "Hide live translation",
    },
    idle: {
      title: "Record a meeting",
      desc: "Captures Zoom, Google Meet, and other meetings from both sides — the other participants (system audio) and you (microphone) — locally. When you stop, it is transcribed with speaker separation and saved.",
      permTitle: "System audio permission needed",
      permBody:
        "Allow mojiroku under System Settings > Privacy & Security > Screen & System Audio Recording, then start.",
      permStart: "Check permission and start",
      start: "Start meeting recording",
      privacy: "Audio is processed only on this Mac · nothing goes to the cloud",
      headphoneHint:
        "Headphones recommended — with speakers, the other side's voice can bleed into your mic and be attributed to “you”.",
    },
    live: {
      title: "Recording meeting",
      subtitle: "Recording locally · stopping transcribes with speaker separation and saves",
      meterCapturing: "Recording system audio + mic",
      micLevel: "Microphone (you) input",
      systemLevel: "System audio (others) input",
      silentWarning: "No sound for a while. Check that the microphone is not muted and where the meeting app sends its audio. Recording continues.",
      discard: "Discard",
      privacy: "No bots joined · audio is processed only on this Mac · nothing goes to the cloud",
      transcriptLabel: "Live transcript",
      draftFooter:
        "The live view is a draft (it is rebuilt with speaker separation when you save). Headphones recommended — with speakers, the other side's voice can bleed into your mic and be attributed to “you”.",
      warmupTitle: "Recording system audio + mic",
      warmupHint: "Live transcription will appear here once someone starts speaking",
      aiNotesLabel: "Live AI notes",
      aiNotesAfterStop: "Created after you stop",
      aiNotesDetail:
        "After saving, you can create AI minutes, summaries, and action items locally from the detail view.",
    },
    discardConfirm: {
      title: "Discard this recording?",
      body: "The meeting audio captured so far will be discarded, not saved. This cannot be undone.",
      confirm: "Discard",
    },
  },

  speakers: {
    title: "Speaker library",
    privacyNote:
      "Only voice features (vectors) are stored on this device. The audio itself is never saved.",
    addPlaceholder: "Type a name to add (e.g. Tanaka)",
    add: "Add",
    registered: "Registered speakers",
    empty:
      "No speakers registered yet. Add one above, or link speakers from a recording's detail view.",
    identifiedCount: (n: number) =>
      n === 1 ? "Identified in 1 recording" : `Identified in ${n} recordings`,
    cancelDelete: "Cancel",
    footer: "In a recording's detail view, you can link its speakers to the people registered here.",
  },

  // Background jobs (ADR-0024). Detail-view processing state + completion/failure toasts.
  job: {
    canceling: "Stopping…",
    canceledToast: "Processing stopped",
    cancelConfirmTitle: "Stop processing?",
    cancelConfirmBody: "Partial results are not saved. The recording stays and you can run it again later.",
    cancelConfirm: "Stop",
    processing: "Processing locally",
    queued: "Queued (waiting for another task to finish)",
    elapsed: "Elapsed",
    remaining: (min: number) => (min <= 1 ? "~1 min left" : `~${min} min left`),
    cancel: "Stop",
    transcribeCompletedNamed: (name: string) => `Transcription complete for "${name}"`,
    diarizeCompletedNamed: (name: string) => `Speaker separation complete for "${name}"`,
    open: "Open",
    transcribeCompleted: "Transcription complete",
    diarizeCompleted: "Speaker separation complete",
    failedToast: "Processing failed",
    stages: {
      queued: "Queued",
      download: "Downloading model",
      download_llm: "Downloading model",
      decode: "Decoding audio",
      transcribe: "Transcribing",
      diarization: "Separating speakers",
      merge: "Matching speakers",
    } as Record<string, string>,
  },

  ui: {
    confirmDelete: "Delete",
    more: "More",
  },

  composite: {
    translated: "Translated",
    /** 発言単位の話者訂正（Issue #19）。 */
    speakerUnknown: "?",
    clickToFixSpeaker: "Click to fix the speaker",
    playFromHere: "Play from here",
    fixSpeakerHeading: "Speaker for this line",
    fixSpeakerToUnknown: "Set to unknown",
    speakerFixed: "Speaker corrected",
    speakerUnchanged: "Already set to that speaker",
    valueProps: {
      local: {
        title: "Fully local",
        body: "Recording and inference stay on your Mac. Nothing is uploaded.",
      },
      free: { title: "Free to use", body: "Local inference, no API needed. $0 to run." },
      speakers: {
        title: "Speaker-labeled notes",
        body: "Summaries and minutes with who said what.",
      },
    },
    previewTag: "Preview",
    previewTagTitle:
      "This screen is a design preview (mock data). The backend is not implemented yet.",
  },

  recording: {
    micLevel: "Microphone input",
    silentWarning: "The microphone isn’t picking up any sound. Check that it isn’t muted and that the right input device is selected.",
    discard: "Quit without saving",
    discarded: "Recording discarded",
    saved: "Recording saved",
    discardConfirmTitle: "Quit without saving?",
    discardConfirmBody: "The recording so far will be deleted. This can’t be undone.",
    keepRecording: "Keep recording",
    status: "Recording",
    stopAndSave: "Stop & save",
    stopAndSaveOnly: "Stop & save audio only",
  },


  update: {
    newVersion: (version: string) => `New version ${version}`,
    whatsNew: "See what's new",
    failed: "Update failed",
    openFailed: "Could not open the release notes",
    updating: "Updating…",
    updateNow: "Update & restart",
    later: "Later",
  },

  detail: {
    loadFailed: "Couldn't load this recording",
    backToHistory: "Back to history",
    noAudio: "No audio for this recording",
    templateNames: {
      minutes: "AI minutes",
      summary: "Summary",
      action_items: "Action items",
    },
    summaryCardLabel: (name: string) => `${name} · Generated locally`,
    regenerate: "Regenerate",
    createMinutesCta: "Create AI minutes",
    createMinutesCtaDesc:
      "Generates minutes with decisions, action items, and open questions — locally.",
    tabs: {
      transcript: "Transcript",
      live: "Live transcript",
    },
    // The live transcript saved with a meeting (#154, ADR-0048).
    liveTranscript: {
      hint: "Captions as shown during the meeting. They have no speakers, can have gaps, and may differ from the final transcript.",
      empty: "No live transcript was saved for this recording.",
      unfinished: "Unfinished at Stop",
      failed: "Could not load the live transcript.",
    },
    noTranscriptTitle: "Not transcribed yet",
    noTranscriptHint: "Use “Transcribe” above to transcribe this recording on this Mac.",
    transcriptPendingTitle: "Transcribing",
    transcriptPendingHint: "The transcript appears here when it is done. Processing continues if you leave this screen.",
    needsTranscript: "Available once the recording is transcribed",
    needsJobDone: "Available when processing finishes",
    // Post-hoc processing (ADR-0024).
    runTranscribe: "Transcribe",
    runTranscribeDesc: "Transcribe this recording's audio locally.",
    runTranscribeDiarize: "Separate speakers too",
    runDiarize: "Separate speakers",
    runDiarizeDesc: "Analyze who spoke and assign it to the transcript afterwards.",
    rerunDiarize: "Redetect speakers",
    rerunDiarizeDesc:
      "Analyze the speakers again. Names you gave are kept when the voice matches. In meetings, your own lines stay as they are.",
    summaryStale: "May be out of date",
    summaryStaleTitle: "The transcript or speakers were updated. Regenerating is recommended.",
    aiCreate: "Create with AI",
    createMinutes: "Create minutes",
    createSummary: "Summary (3 lines)",
    createActionItems: "Action items",
    mcpNote: "Also available from Claude and other tools via MCP",
    find: {
      open: "Find in transcript",
      placeholder: "Find in transcript",
      count: (i: number, n: number) => `${i} / ${n}`,
      prev: "Previous match",
      next: "Next match",
    },
    audio: {
      play: "Play",
      pause: "Pause",
      seek: "Playback position",
      spaceHint: "Play / pause (Space)",
      follow: "Back to playback position",
      back5: "Back 5 seconds",
      forward15: "Forward 15 seconds",
      rate: (r: number) => `Playback speed ${r}× (click to change)`,
    },
    speakerPanel: {
      title: "Speakers",
      librarySpeaker: "Library speaker",
      unlink: "Unlink",
      noVoiceprint: "No voiceprint",
      confirmSuggestion: "Confirm this suggestion",
      someoneElse: "Someone else…",
      link: "Link",
      registerPlaceholder: "Register a new name",
      registerAndLink: "Register and link",
    },
    templateModal: {
      titleFor: (what: string) => `Create ${what.toLowerCase()}`,
      templates: {
        minutes: { title: "Minutes", desc: "Decisions, action items, and open questions" },
        summary: { title: "Summary (3 lines)", desc: "Just the key points, kept short" },
        actionItems: { title: "Action items", desc: "To-dos with owners and due dates" },
      },
      engineCloud: (provider: string) => `Cloud / ${provider}`,
      engineLocal: "Local / Metal",
      cloudBadge: (provider: string) => `Cloud (${provider}) · BYOK`,
      cloudWarn: (provider: string) =>
        `To summarize, your transcript is sent to ${provider}.`,
      localBadge: "Local · Free",
      localNote: "Everything is processed on your Mac · nothing is uploaded.",
      engineHint: "You can switch this in Settings › AI models.",
      sendAndGenerate: (provider: string) => `Send to ${provider} and create`,
      replaceNote: (what: string) => `This replaces the current ${what.toLowerCase()}.`,
      progressQueued: "Waiting for another task (transcription, …) to finish…",
      progressDownload: (pct: number) => `Downloading summary model… ${pct}%`,
      progressGenerating: (engine: string) => `Generating summary… (${engine})`,
      created: "Created",
    },
    share: {
      button: "Share",
      secCopy: "Copy",
      minutesMd: "Minutes (Markdown)",
      minutesMdSub: "With headings and bullet lists",
      summaryRow: "Summary (3 lines)",
      transcript: "Transcript",
      needMinutes: "Create minutes first",
      copied: "Copied",
      copyFailed: (e: string) => `Copy failed: ${e}`,
      secAi: "Open in AI",
      openChatGpt: "Open in ChatGPT",
      openClaude: "Open in Claude",
      aiOpened: "Prompt copied — opening in your browser",
      aiOpenFailed: (e: string) => `Couldn't open: ${e}`,
      secExport: "Export to file",
      fmtObsidian: "Markdown (Obsidian)",
      fmtMarkdown: "Markdown",
      fmtText: "Text",
      fmtSrt: "SRT subtitles",
      obsidianNote: "Obsidian note",
      srtButton: ".srt subtitles",
      pdfButton: "PDF (print)",
      exported: "Exported",
      exportFailed: (e: string) => `Export failed: ${e}`,
      pdfFailed: (e: string) => `Couldn't open the PDF: ${e}`,
      exportNote:
        "Obsidian note = frontmatter + summary + transcript. .md/.txt/.srt = transcript. For PDF, choose “Save as PDF” in the print dialog (summary + transcript).",
      secIntegrations: "Integrations",
      notionTitle: "Send to Notion",
      notionSub: "Creates a page with the summary and transcript",
      notionSending: "Sending to Notion…",
      notionSent: "Sent to Notion",
      notionFailed: (e: string) => `Failed to send to Notion: ${e}`,
      slackTitle: "Send to Slack",
      slackSub: "Posts the summary to your channel (transcript is not sent)",
      slackSending: "Sending to Slack…",
      slackSent: "Sent to Slack",
      slackFailed: (e: string) => `Failed to send to Slack: ${e}`,
      integrationsNote:
        "Sends data to external servers (Notion = summary + transcript / Slack = summary only). Set up in Settings › Integrations.",
      privacyFooter:
        "Copy and export stay local · data leaves only when you press AI / Notion / Slack",
    },
  },

  integrations: {
    disconnectFailed: (e: string) => `Failed to disconnect: ${e}`,
    calendarGroup: "Calendar",
    exportGroup: "Send to",
    connect: "Connect",
    connected: "Connected",
    reconnect: "Reconnect",
    calendarCheckFailed: "Can’t read events",
    notionNoPage: "No page selected",
    disconnect: "Disconnect",
    waitingBrowser: "Waiting for approval in your browser…",
    calendar: {
      name: "Google Calendar",
      desc: "Uses event names as recording titles.",
      connectCta: "Connect Google",
      connectedToast: "Connected to Google Calendar",
      connectFailed: (e: string) => `Failed to connect: ${e}`,
      disconnectedToast: "Calendar disconnected",
    },
    notion: {
      desc: "Sends minutes and the transcript.",
      connectCta: "Connect Notion",
      parentLabel: "Destination page",
      parentPlaceholder: "Select a page",
      noPages: "No shared pages. Use Reconnect to choose a page.",
      noPagesToast: "Connected, but no pages are shared. Use Reconnect to choose a destination page.",
      connectedToast: "Connected to Notion",
      connectFailed: (e: string) => `Failed to connect to Notion: ${e}`,
      disconnectedToast: "Notion disconnected",
    },
    slack: {
      desc: "Posts the summary.",
      connectCta: "Connect Slack",
      connectedToast: "Connected to Slack",
      connectFailed: (e: string) => `Failed to connect to Slack: ${e}`,
      disconnectedToast: "Slack disconnected",
    },
  },

  settings: {
    title: "Settings",
    nav: {
      general: "General",
      models: "AI models",
      integrations: "Integrations",
      privacy: "Privacy",
    },
    loadFailed: (e: string) => `Failed to load settings: ${e}`,
    saveFailed: (e: string) => `Failed to save settings: ${e}`,
    models: {
      transcriptionGroup: "Transcription",
      standard: "Standard",
      standardDesc: "Finishes quickly. ",
      accurate: "High accuracy",
      accurateDesc: "Slower, and may hear speech better. ",
      liveMissing: "The model for live transcription in meetings is missing.",
      minutesGroup: "Minutes",
      translationGroup: "Translation",
      translation: "Live translation in meetings",
      fetch: "Download",
      savedBadge: "Downloaded",
      pickerLabel: "Model",
      auto: (label: string) => `Automatic (${label})`,
      needsDownload: "download needed",
      exceedsTier: "Too large for this Mac's memory; it may stop partway.",
    },
    engine: {
      local: { title: "Make on this Mac" },
      cloud: { title: "Make with your own API key", desc: "Uses OpenAI or Anthropic." },
      provider: "Service",
      model: "Model",
      apiKey: "API key",
      keySavedBadge: "Saved",
      keySavedPlaceholder: "(saved · type to replace)",
      keySavedToast: "API key saved to your keychain",
      keySaveFailed: (e: string) => `Failed to save: ${e}`,
      keyDeletedToast: "API key deleted",
      keyDeleteFailed: (e: string) => `Failed to delete: ${e}`,
      cloudNote: (provider: string) => `When minutes are made, the transcript is sent to ${provider}.`,
    },
    privacy: {
      storedHere: "Recordings, transcripts and minutes are stored on this Mac.",
      sentWhen: "Content is sent to an outside service only when you do one of these:",
      sendExport: "Send to Notion or Slack",
      sendAi: "Open in ChatGPT or Claude",
      sendByok: "Make minutes with your own API key",
    },
    general: {
      languageGroup: "Language",
      recordingGroup: "Recording",
      aboutGroup: "About",
      version: "Version",
      diarize: {
        title: "Separate speakers",
        desc: "After recording, finds who spoke when.",
      },
      autoRecordPrompt: {
        title: "Prompt to record when a meeting starts",
        desc: "Needs calendar integration.",
      },
    },
    language: {
      uiLabel: "App language",
      transcribeLabel: "Transcription language",
      transcribeDesc: "Speech-recognition language. Speech in the other language may come out garbled. Match it to the meeting (live translation translates from this language)",
      names: { ja: "日本語", en: "English" },
    },
  },

  // Shared formatting strings referenced by pure functions in lib/ via dicts[lang].
  format: {
    speakerLabel: (n: string) => `Speaker ${n}`,
    durationMin: (m: number) => `${m} min`,
    durationHour: (h: number) => `${h} hr`,
    durationHourMin: (h: number, m: number) => `${h} hr ${m} min`,
    eventToday: (time: string) => `Today ${time}`,
    eventTomorrow: (time: string) => `Tomorrow ${time}`,
    weekdays: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    listSeparator: ", ",
    untitledTitle: (kind: string, when: string) => `${kind} (${when})`,
    sourceKind: { file: "Audio file", mic: "Mic recording", live: "Meeting" } as Record<"file" | "mic" | "live", string>,
  },

  // ⚠️ Output strings for export/print/AI prompts (distinct from in-app UI labels).
  // templateLabels must match Rust's export::template_label in both languages
  // (pinned by tests on both sides; a mismatch breaks Notion/Slack append consistency).
  output: {
    fallbackTitle: "Meeting",
    transcriptHeading: "Transcript",
    aiPromptHead: (title: string) =>
      `Below is the transcript of "${title}". Summarize the key points, decisions, and action items (with owners) in English.\n\n`,
    templateLabels: {
      minutes: "Minutes",
      summary: "Summary",
      action_items: "Action Items",
    },
    templateFallback: "Notes",
  },

  // Err keys from Rust commands ("error.<domain>.<cause>[: detail]") → display text.
  // Looked up by translateError (i18n/index.tsx); unknown keys fall back to the raw message.
  // ja/en key parity is verified by translateError.test.ts (tsc can't check inside Record).
  errors: {
    "error.mic.busy": "Already recording",
    "error.mic.no_input_device": "No microphone (input device) found",
    "error.mic.input_config": "Couldn't read the microphone input configuration",
    "error.recording.empty": "The recording is empty",
    "error.recording.copy_failed": "Couldn't import the audio file",
    "error.recording.mic_start": "Couldn't start microphone recording",
    "error.recording.meeting_silent":
      "The meeting audio was almost silent (check that the permission is still granted and that neither side is muted)",
    "error.recording.not_found": "Recording not found",
    "error.recording.unsupported_file": "Unsupported file type",
    "error.recording.not_a_file": "Only regular files can be imported (folders and similar items are not supported)",
    "error.system_audio.busy": "Already capturing system audio",
    "error.system_audio.permission":
      "Couldn't get system-audio permission (allow mojiroku in System Settings > Privacy & Security > Screen & System Audio Recording)",
    "error.system_audio.no_display": "No display found",
    "error.summarize.api_key_missing": "Cloud summarization requires an API key (Settings › AI models)",
    "error.summarize.sidecar_failed": "Local summarization failed",
    "error.summarize.timeout": "stopped because it took too long",
    "error.title.sidecar_failed": "Local title generation failed",
    "error.title.changed": "The title was changed while generating, so the generated one was not used",
    "error.title.not_generated": "Couldn't create a title. Try again or type one yourself",
    "error.title.model_missing":
      "The summary model isn't downloaded yet. Create a summary once, and title generation will work too",
    "error.model.download": "Model download failed (check your network connection)",
    // Certificate verification failure. Usually a traffic-inspecting middlebox, not the connection.
    "error.model.download_tls":
      "Could not verify the certificate of the model download server. This happens when a corporate or school network, or security software, inspects traffic. Try a different network.",
    "error.model.download_incomplete":
      "Model download was interrupted (check your network connection and try again)",
    "error.model.checksum_mismatch":
      "Downloaded model failed verification (it may be corrupted; please try again)",
    "error.export.notion_parent_missing": "Notion export page is not set (Settings › Integrations › Notion)",
    "error.export.notion_not_connected": "Notion is not connected (Settings › Integrations › Notion)",
    "error.export.notion_unauthorized":
      "The Notion token is invalid (reconnect in Settings › Integrations › Notion)",
    "error.export.notion_page_access":
      "Can't access the Notion page (check that it's shared with the integration and the ID/URL is correct)",
    "error.export.notion_api": "Failed to send to Notion",
    "error.export.slack_not_connected": "Slack is not connected (Settings › Integrations › Slack)",
    "error.export.slack_webhook_invalid":
      "The Slack webhook is invalid (reconnect in Settings › Integrations › Slack)",
    "error.export.slack_api": "Failed to send to Slack",
    "error.export.slack_no_summary":
      "No summary to send to Slack (create minutes or a summary first)",
    "error.calendar.not_connected": "Calendar is not connected (Settings › Integrations › Google Calendar)",
    "error.calendar.google_refresh":
      "Couldn't refresh the Google token (reconnect in Settings › Integrations › Google Calendar)",
    "error.oauth.timeout": "The connection timed out (the browser authorization was not completed)",
    "error.oauth.denied": "Authorization was not granted (complete the authorization in the browser)",
    "error.oauth.state_mismatch":
      "Couldn't verify the authorization response (stopped for safety — please try again)",
    "error.speaker.name_empty": "Name is empty",
    "error.speaker.unknown_for_recording": "That speaker does not exist in this recording",
    "error.segment.not_found": "Could not find that line (try reopening the recording)",
    "error.secret.unknown_key": "Unknown secret name",
    "error.job.no_audio": "The audio file for this recording was not found",
    "error.job.no_transcript": "Transcribe this recording first",
    "error.job.no_pertrack": "This recording has no per-track audio",
    "error.recording.discard_failed": "Recording stopped, but the audio file could not be deleted (it is removed at the next launch)",
    "error.job.canceled": "Processing stopped",
    "error.job.no_speakers_found": "No speakers were detected, so the current speaker assignments were kept",
    "error.job.unknown_kind": "Unknown job kind",
    "error.job.failed": "Processing failed",
  } as Record<string, string>,
};

export default en;
