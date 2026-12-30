// A fake Tauri backend for browser E2E tests (Issue #172).
//
// The UI reaches the Rust side only through Tauri IPC. `mockIPC` replaces that IPC inside the
// page, so the Vite build runs in plain Chromium with canned data. Only an `e2e` mode build
// installs it (see src/main.tsx); production builds never contain this file.
//
// Every command the UI can invoke needs a handler here. `feature-map.test.ts` fails when an
// `invoke` in src/ or a known plugin call has none, and a call to an unknown command at run time
// is recorded in `window.__e2e.unhandled`, which every Playwright test checks.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit, listen } from "@tauri-apps/api/event";
import type {
  CalendarEvent,
  CustomTemplate,
  Dictation,
  Job,
  Recording,
  RecordingDetail,
  RecordingRow,
  Settings,
  Summary,
} from "@/lib/types";
import { normalizeSegmentText } from "@/lib/types";
import type { LibrarySpeaker, SummaryModelInfo, TranscriptionModelInfo } from "@/lib/tauri";
import type { ModelDownload } from "@/lib/modelDownloads";
import type { StoredModel } from "@/lib/modelStorage";
import { E2E_NOW } from "./clock";

type Args = Record<string, unknown>;
type Handler = (args: Args) => unknown;

const DAY = 24 * 60 * 60 * 1000;
// Data is dated relative to the page clock that the Playwright runner fixes at E2E_NOW.
const NOW = E2E_NOW;
const iso = (offsetMs: number) => new Date(NOW + offsetMs).toISOString();

function recording(id: string, title: string, source: Recording["source_type"], ago: number, minutes: number): Recording {
  return { id, source_type: source, title, duration_ms: minutes * 60_000, sample_rate: 16_000, created_at: iso(-ago) };
}

const SUMMARY: Summary = {
  template_id: "summary",
  content: "## Summary\n\n- The team agreed to ship the beta on Friday.\n- QA runs the release checklist on Thursday.",
  action_items: [{ text: "Run the release checklist", assignee: "Sam", due: "2026-12-11" }],
};

// The minutes as Rust saves them since Issue #222: the to-dos are in the text and in action_items.
const MINUTES: Summary = {
  template_id: "minutes",
  content:
    "# Decisions\n- Ship the beta on Friday.\n\n# To-dos\n- Run the release checklist (owner: Sam, due: 2026-12-11)\n\n# Flow\n- 00:00 The release plan for the beta.\n- 00:14 Who drafts the notice.",
  action_items: [{ text: "Run the release checklist", assignee: "Sam", due: "2026-12-11" }],
};

// `?months=1`: the three recordings are from three months and two years.
function seed() {
  const recordings: RecordingDetail[] = [
    {
      recording: recording("rec-1", "Weekly product sync", "live", 2 * 60 * 60 * 1000, 32),
      transcript: {
        language: "en",
        segments: [
          { idx: 0, start_ms: 0, end_ms: 4200, text: "Let's start with the beta release plan.", speaker_id: "s1" },
          { idx: 1, start_ms: 4200, end_ms: 9800, text: "QA can run the checklist on Thursday.", speaker_id: "s2" },
          // `?pause=1`: nobody speaks for six seconds before the last line, for playback that skips silence.
          {
            idx: 2,
            start_ms: urlFlag("pause") ? 16000 : 9800,
            end_ms: urlFlag("pause") ? 19000 : 14000,
            text: "Then we ship on Friday.",
            speaker_id: "s1",
          },
        ],
      },
      summaries: [structuredClone(SUMMARY)],
      speakers: [
        { id: "s1", label: "SPEAKER_00", display_name: "Alex" },
        { id: "s2", label: "SPEAKER_01", display_name: null },
      ],
      active_job: null,
    },
    {
      recording: recording("rec-2", "Interview notes", "mic", (urlFlag("months") ? 60 : 1) * DAY, 12),
      transcript: {
        language: "en",
        segments: [{ idx: 0, start_ms: 0, end_ms: 5000, text: "Thanks for joining today.", speaker_id: null }],
      },
      summaries: [],
      speakers: [],
      active_job: null,
    },
    {
      // ?draft: a meeting whose final transcript is missing (its live captions are shown instead);
      // with &mic a recording of only the microphone (#473).
      // ?lecture: a meeting recorded without the microphone (#349).
      recording: recording("rec-3", "Lecture audio", urlFlag("draft") ? (urlFlag("mic") ? "mic" : "live") : urlFlag("lecture") ? "system" : "file", (urlFlag("months") ? 400 : 3) * DAY, 48),
      transcript: { language: null, segments: [] },
      summaries: [],
      speakers: [],
      active_job: null,
    },
  ];
  const settings: Settings = {
    engine: "local",
    provider: "anthropic",
    model: "",
    save_recordings: true,
    send_usage: false,
    notion_parent_id: "",
    // `ja=1` is mojiroku in Japanese.
    language: urlFlag("ja") ? "ja" : "en",
    transcribe_language: "en",
    auto_record_prompt: false,
    call_record_prompt: false,
    // `recordkeystaken=1`: another app holds the saved keys. `once`: only until the next save.
    record_shortcut: urlFlag("recordkeystaken") ? "Control+Shift+KeyR" : "",
    local_summary_model: "",
    // `cohere=1`: a transcription model that takes no terms (#625).
    transcription_model: urlFlag("cohere") ? "cohere-transcribe-2.0-Q4_K_M.gguf" : "",
    diarization_model: "",
    auto_name_speakers: true,
    auto_minutes: urlFlag("autominutes"),
    // `folder=1`: minutes are kept in a folder. `folder=gone`: its disk is not connected.
    minutes_folder: urlFlag("folder") ? "/Users/me/Notes" : "",
    dictionary: ["Mojiroku"],
    dictation_enabled: urlFlag("dictation"),
    dictation_shortcut: urlFlag("keystaken") ? "Control+Shift+Space" : urlFlag("windows") ? "ControlRight" : "MetaRight",
    dictation_sounds: true,
    dictation_history: true,
    dictation_line_breaks: false,
    dictation_paragraphs: false,
    dictation_history_told: !urlFlag("untold"),
  };
  const library: LibrarySpeaker[] = [{ id: "lib-1", name: "Alex", identified_count: 2 }];
  // `?autonamed=1`: SPEAKER_01 was named "Sam" automatically from the speaker library (#227).
  // `?ownerlabel=1`: the minutes were made before SPEAKER_01 had a name (#551).
  if (urlFlag("ownerlabel")) {
    const [minutes] = recordings[0].summaries;
    minutes.content += "\n- Speaker 2 sends the notes.";
    minutes.action_items[0].assignee = "Speaker 2";
  }
  if (urlFlag("autonamed")) {
    library.push({ id: "lib-2", name: "Sam", identified_count: 2 });
    recordings[0].speakers[1].display_name = "Sam";
  }
  // `?ownvoice=1`: the user speaks in the meeting too, so it has a right side (#472).
  if (urlFlag("ownvoice")) {
    const { transcript, speakers } = recordings[0];
    speakers.unshift({ id: "self", label: "You", display_name: null });
    transcript.segments[1].speaker_id = "self";
    transcript.segments.push(
      { idx: 3, start_ms: 14000, end_ms: 17500, text: "I'll write the release notes tomorrow.", speaker_id: "self" },
      { idx: 4, start_ms: 17500, end_ms: 23000, text: "You can review them before the build goes out.", speaker_id: "self" },
      { idx: 5, start_ms: 23000, end_ms: 26000, text: "Send me the draft, please.", speaker_id: "s2" },
    );
  }
  // `?orphan=1`: the meeting also has a summary from a custom template that was deleted (#324).
  if (urlFlag("orphan")) recordings[0].summaries.push({ ...structuredClone(SUMMARY), template_id: "tpl-gone", content: "- From a deleted template." });
  // `?manytodos=1`: the interview has six more open to-dos, so Home hides some (#343). Two people share the
  // first one, and the owner of the second one is a speaker without a name, and the third one is for everyone.
  if (urlFlag("manytodos")) {
    recordings[0].speakers[1].display_name = "Sam";
    const items = [1, 2, 3, 4, 5, 6].map((n) => ({ text: `Follow-up ${n}`, assignee: ["Me, SAM", "Speaker 2", "Everyone"][n - 1] ?? null, due: null }));
    recordings[1].summaries.push({ ...structuredClone(SUMMARY), action_items: items });
  }
  // `?series=1`: two earlier meetings of the weekly sync, with minutes, a decision and one open to-do each (#421).
  // `?series=N` with N above 3 makes N meetings in all (#431).
  if (urlFlag("series")) {
    const earlier = Math.max(2, Number(new URLSearchParams(location.search).get("series")) - 1);
    for (let n = earlier; n >= 1; n--) {
      const ago = (earlier - n + 1) * 7 * DAY;
      const minutes: Summary = {
        template_id: "minutes",
        content: `# Decisions\n- Decision of week ${n}.\n\n# To-dos\n- Follow up on week ${n}`,
        action_items: [{ text: `Follow up on week ${n}`, assignee: null, due: null }],
      };
      recordings.push({
        recording: recording(`rec-sync-${n}`, `Weekly product sync #${n}`, "live", ago, 30),
        transcript: {
          language: "en",
          segments: Array.from({ length: 40 }, (_, i) => ({
            idx: i,
            start_ms: i * 5000,
            end_ms: i * 5000 + 4000,
            text: i === 30 ? `So that is decided for week ${n}.` : `Week ${n} notes, part ${i + 1}.`,
            speaker_id: null,
          })),
        },
        summaries: [minutes],
        speakers: [],
        active_job: null,
      });
    }
  }
  // `?sttja=1`: Japanese is the transcription language, so a meeting starts in Japanese (#357).
  if (urlFlag("sttja")) settings.transcribe_language = "ja";
  // `?waiting=1`: the weekly sync has no transcript yet, and its start waits for `e2e://release-start` (Issue #641).
  if (urlFlag("waiting")) recordings[0].transcript.segments = [];
  const secrets = new Set<string>();
  // `?busy=1`: speakers of the meeting are being told apart (#38).
  const jobs: Job[] = [];
  if (urlFlag("busy")) {
    const params = { diarize: false, stt_lang: null, transcription_model: "", lang: "en" };
    const job: Job = { id: "job-busy", recording_id: "rec-1", kind: "diarize", status: "running", params, stage: "diarize", error: null, created_at: "", updated_at: "" };
    recordings[0].active_job = job;
    jobs.push(job);
  }
  return { recordings, settings, library, secrets, claudeDesktop: false, jobs, seq: 0 };
}

// The translation model is optional. It is missing by default, so the meeting panel offers
// Download; `?translation=1` in the page URL makes it ready, so the panel starts translating.
// With ?nolivemodel=1, the transcription model is not on the disk (#473).
const modelsReady = (): ModelDownload[] => [
  urlFlag("nolivemodel")
    ? { file: "ggml-large-v3-turbo-q5_0.bin", size_bytes: 574_000_000, downloaded_bytes: 0, status: "missing", error: null }
    : { file: "ggml-large-v3-turbo-q5_0.bin", size_bytes: 574_000_000, downloaded_bytes: 574_000_000, status: "ready", error: null },
  { file: "ggml-silero-v5.1.2.bin", size_bytes: 885_000, downloaded_bytes: 885_000, status: "ready", error: null },
  { file: "Nemotron-3-Diarization-Q8_0.gguf", size_bytes: 108_664_384, downloaded_bytes: 108_664_384, status: "ready", error: null },
  urlFlag("translation")
    ? { file: "translation-Qwen3.5-9B-Q4_K_M.gguf", size_bytes: 5_680_000_000, downloaded_bytes: 5_680_000_000, status: "ready", error: null }
    : { file: "translation-Qwen3.5-9B-Q4_K_M.gguf", size_bytes: 5_680_000_000, downloaded_bytes: 0, status: "missing", error: null },
];

// Settings › Storage. 9B is active and 4B is unused and removable.
const storedModels = (): StoredModel[] => [
  { file: "ggml-large-v3-turbo-q5_0.bin", kind: "transcription", bytes: 574_041_195, complete: true, in_use: true },
  { file: "ggml-silero-v5.1.2.bin", kind: "voice_detection", bytes: 885_098, complete: true, in_use: true },
  { file: "sherpa-pyannote-segmentation-3-0.onnx", kind: "diarization", bytes: 5_900_000, complete: true, in_use: true },
  { file: "nemo_titanet_large.onnx", kind: "diarization", bytes: 101_000_000, complete: true, in_use: true },
  { file: "Nemotron-3-Diarization-Q8_0.gguf", kind: "diarization", bytes: 108_664_384, complete: true, in_use: true },
  { file: "Qwen3.5-4B-Q4_K_M.gguf", kind: "summary", bytes: 2_740_937_888, complete: true, in_use: false },
  { file: "Qwen3.5-9B-Q4_K_M.gguf", kind: "summary", bytes: 5_680_522_464, complete: true, in_use: true },
];

const SUMMARY_MODELS: SummaryModelInfo = {
  auto: { file: "Qwen3.5-9B-Q4_K_M.gguf", label: "Qwen3.5 9B", size: "5.7 GB", downloaded: true, tier: "large", exceeds_tier: false },
  choices: [
    { file: "Qwen3.5-9B-Q4_K_M.gguf", label: "Qwen3.5 9B", size: "5.7 GB", downloaded: true, tier: "large", exceeds_tier: false },
    { file: "Qwen3.5-4B-Q4_K_M.gguf", label: "Qwen3.5 4B", size: "2.7 GB", downloaded: false, tier: "medium", exceeds_tier: false },
  ],
};

const TRANSCRIPTION_MODELS: TranscriptionModelInfo = {
  default_file: "ggml-large-v3-turbo-q5_0.bin",
  live_ready: true,
  choices: [
    { file: "ggml-large-v3-turbo-q5_0.bin", engine: "whisper", label: "Whisper large-v3 turbo", size: "547 MB", downloaded: true },
    { file: "ggml-large-v3-q5_0.bin", engine: "whisper", label: "Whisper large-v3", size: "1.08 GB", downloaded: false },
    { file: "cohere-transcribe-2.0-Q4_K_M.gguf", engine: "cohere", label: "Cohere Transcribe 2.0", size: "1.40 GB", downloaded: false },
  ],
};

const CALENDAR: CalendarEvent[] = [
  { id: "ev-1", title: "Design review", start: iso(2 * 60 * 60 * 1000), end: iso(3 * 60 * 60 * 1000), location: null, kind: "online", series: null, guests: [] },
];

/** A query flag of the page (false outside a browser, such as in unit tests). */
/**
 * 20 seconds of 8 kHz 8-bit mono silence as a data URL (no file on disk in the browser E2E), long
 * enough to play the minutes from their 00:14 topic. `?audio=long`: two minutes, for the remembered place.
 */
function silentWav(): string {
  const rate = 8000;
  const n = rate * (new URLSearchParams(location.search).get("audio") === "long" ? 120 : 20);
  const bytes = new Uint8Array(44 + n);
  const view = new DataView(bytes.buffer);
  const text = (at: number, v: string) => [...v].forEach((c, i) => view.setUint8(at + i, c.charCodeAt(0)));
  text(0, "RIFF");
  view.setUint32(4, 36 + n, true);
  text(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate, true);
  view.setUint16(32, 1, true);
  view.setUint16(34, 8, true);
  text(36, "data");
  view.setUint32(40, n, true);
  bytes.fill(128, 44);
  return `data:audio/wav;base64,${btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join(""))}`;
}

const urlFlag = (name: string) =>
  typeof location !== "undefined" && new URLSearchParams(location.search).has(name);

/** As `shortcuts::key_combination` in Rust: keys that type a letter or belong to other apps. */
function refusesKeys(keys: string): boolean {
  const others = keys.split("+").length - 1;
  if (!urlFlag("windows")) return /^(Shift\+|Super\+)?(Key|Digit|Arrow)/.test(keys);
  if (keys === "" || /^(Control|Alt)Right$/.test(keys)) return false;
  return others === 0 ? !/^F\d+$/.test(keys) : others < 2;
}

/** As `clean_participants` in Rust (Issue #489), one name after the other. */
function cleanParticipants(names: string[]): string[] {
  const cleaned = new Map<string, string>();
  for (const raw of names) {
    const name = raw
      .replace(/[\u00AD\u200B\u200E\u200F\u202A-\u202E\u2060\u2066-\u2069\uFEFF]/g, "")
      .replace(/\p{Cc}/gu, " ")
      .trim();
    if (name === "") continue;
    const key = name.normalize("NFKC").toLowerCase();
    if (key.includes("@")) throw "error.participant.email";
    if ([...name].length > 50) throw "error.participant.too_long";
    if (!cleaned.has(key)) cleaned.set(key, name);
  }
  if (cleaned.size > 30) throw "error.participant.too_many";
  return [...cleaned.values()];
}

function dictations(): Dictation[] {
  if (!urlFlag("dictated")) return [];
  const entry = (id: string, ago: number, app: string | null, text: string, more: Partial<Dictation> = {}): Dictation => ({
    id,
    created_at: iso(-ago),
    app,
    text,
    is_typed: true,
    has_audio: false,
    ...more,
  });
  const MINUTE = 60 * 1000;
  const newest = [
    entry("dic-1", 12 * MINUTE, "Slack", "Thanks for today. The draft of the release notes is in the shared folder. It would help if you could read it by this evening.", { has_audio: true }),
    entry("dic-2", 48 * MINUTE, "Notes", "Milk, coffee beans and three batteries.", { is_typed: false }),
    entry("dic-3", 95 * MINUTE, "Mail", "Any time on Tuesday afternoon works for me."),
    entry("dic-4", DAY, "Safari", "Put the legend of the chart at the top right."),
    entry("dic-5", 3 * DAY, null, "Chapter three starts with the conditions of the experiment."),
  ];
  const dictated = new URLSearchParams(location.search).get("dictated");
  if (dictated === "one") return newest.slice(0, 1);
  if (dictated !== "many") return newest;
  const older = Array.from({ length: 60 }, (_, i) => entry(`old-${i}`, 5 * DAY + i * MINUTE, "Notes", `Older text ${i + 1}`));
  return [...newest, ...older];
}

export function createHandlers(): Record<string, Handler> {
  const db = { ...seed(), claudeDesktop: urlFlag("aliasoff") || urlFlag("claudeaway"), claudeRefused: false, claudeAway: urlFlag("claudeaway"), withoutMic: false, granted: false, grantListened: false, startFailed: false, meetingLanguage: null as string | null, dictationAllowed: urlFlag("allowed"), dictations: dictations(), dictates: false, saves: 0, settingsUnread: urlFlag("termsunread"), owedFiles: new Map<string, number>(urlFlag("owed") ? [["rec-1", 1]] : []), fileChanges: 1, fileSaves: 0, noteReads: 0, noteSaves: 0, recordKeysTaken: urlFlag("recordkeystaken"), stopAgain: () => {}, stopBackup: () => {} };
  const participants = new Map<string, string[]>();
  const notes = new Map<string, string>(urlFlag("note") ? [["rec-1", "Ask for the price again\nhttps://example.com"]] : []);
  let joined = false;
  const sixParticipants = urlFlag("six");
  // `?participants=1`: rec-1 has Alex (the name of SPEAKER_00), Riley (in the speaker library) and
  // Jordan (Issue #517).
  if (urlFlag("participants")) {
    participants.set("rec-1", ["Alex", "Riley", "Jordan"]);
    db.library.push({ id: "lib-riley", name: "Riley", identified_count: 1 });
    // `&unsure=1`: the library has a second Riley, two more people take part, and SPEAKER_01 sounds
    // a little like Alex.
    if (urlFlag("unsure")) {
      db.library.push({ id: "lib-riley-2", name: "Riley", identified_count: 2 });
      participants.set("rec-1", ["Alex", "Riley", "Jordan", "Kim", "Lee"]);
      // `&six=1`: SPEAKER_01 sounds a little like the second Riley, the last one of six.
      if (sixParticipants) participants.set("rec-1", ["Alex", "Jordan", "Kim", "Lee", "Park", "Riley Smith", "Riley"]);
    }
  }
  const eventChoices = new Map<string, { title: string; choice: string }>();
  // As in Rust, a refused list does not stop the save of the recording.
  const saveParticipants = (id: string, names: unknown) => {
    try {
      participants.set(id, cleanParticipants((names ?? []) as string[]));
    } catch {
      participants.delete(id);
    }
  };
  const notesRefused = urlFlag("notefails") ? Number(new URLSearchParams(location.search).get("notefails")) : 0;
  const saveNoteOnStop = (note: unknown) => {
    if (!String(note ?? "").trim()) return {};
    // rec-2 has a page to go to.
    if (db.noteSaves++ < notesRefused) return { recording_id: "rec-2", note_error: "fake: no space left" };
    notes.set("rec-new", String(note));
    return {};
  };
  const claudeStatus = () => ({
    desktop:
      db.claudeDesktop || (urlFlag("staleclaude") && !db.claudeRefused)
        ? "connected"
        : urlFlag("otherclaude") || db.claudeRefused
          ? "other_command"
          : "not_connected",
    command: urlFlag("temporary")
      ? "/Volumes/mojiroku/mojiroku.app/Contents/MacOS/mojiroku-mcp"
      : "/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp",
    temporary: urlFlag("temporary"),
    alias_off: urlFlag("aliasoff") || urlFlag("claudeaway"),
  });
  const find =(id: unknown) => db.recordings.find((r) => r.recording.id === id) ?? null;
  const row = (d: RecordingDetail): RecordingRow => ({
    recording: d.recording,
    segment_count: d.transcript.segments.length,
    speaker_count: d.speakers.length,
    summary_count: d.summaries.length,
    // A recording sent to transcription shows as queued, like the real job queue does.
    latest_job: queued.has(d.recording.id) ? { kind: "transcribe", status: "pending", error: null } : null,
    tags: tags.get(d.recording.id) ?? [],
    // Alex is in as many as the library counts.
    people: ["rec-1", "rec-2"].includes(d.recording.id) ? ["lib-1"] : [],
  });
  // `?minutes=2`: a second recording has minutes too.
  if (urlFlag("minutes")) find("rec-2")!.summaries = [structuredClone(SUMMARY)];
  const queued = new Set<string>();
  // `?tags=1`: two recordings share a tag, and one has another. `?tags=many`: 14 tags.
  const tags = new Map<string, string[]>();
  if (urlFlag("tags")) {
    tags.set("rec-1", ["Client A", "Weekly"]);
    tags.set("rec-2", ["Client A"]);
    if (new URLSearchParams(location.search).get("tags") === "many")
      tags.set("rec-3", Array.from({ length: 12 }, (_, i) => `Topic ${i + 10}`));
  }
  const allTags = () => [...tags.values()].flat();
  let translation: "none" | "running" | "done" | "stopped" = "none";
  // Speakers made by set_segment_new_speaker (they stand in for "no voiceprint" in the core).
  const madeHere = new Set<object>();
  let stored = storedModels();
  const audioBytes = new Map([["rec-1", 1_412_000_000], ["rec-sync-1", 86_000_000], ...(urlFlag("audio2") ? [["rec-2", 40_000_000] as const] : [])]);
  const deletedAudio = new Set<unknown>();
  const runningSummaries = new Map<string, () => void>();
  const runningAsks = new Map<string, () => void>();
  // Saved versions per recording/template, oldest first, like the rows of `summaries` (Issue #287).
  /** Minutes from before a passage was removed: the next version takes their place (ADR-0095). */
  const cutMinutes = new Set<string>();
  const summaryVersions = new Map<string, { id: number; summary: Summary }[]>();
  let summarySeq = 0;
  let templates: CustomTemplate[] = [{ id: "tpl-1", name: "1:1 notes", prompt: "List what each person committed to." }];
  let templateSeq = 1;
  const newJob = (recordingId: string) => ({ recording_id: recordingId, job_id: `job-${++db.seq}` });
  // As `owners` in the core, for the owners in this data: only speakers with a name count.
  const people = (owner: string | null) => {
    const named = db.recordings.flatMap((d) => d.speakers.flatMap((s) => s.display_name ?? []));
    const known = new Map([["me", "self"], ["everyone", "everyone"], ...named.map((name) => [name.toLowerCase(), name] as const)]);
    const names = owner?.split(", ") ?? [];
    const found = names.flatMap((name) => known.get(name.toLowerCase()) ?? []);
    return { people: found, owner_is_clear: found.length > 0 && found.length === names.length };
  };
  const openItems = () =>
    db.recordings.flatMap((d) =>
      d.summaries.flatMap((s) =>
        s.action_items.flatMap((x, index) =>
          x.done
            ? []
            : [{ recording_id: d.recording.id, recording_title: d.recording.title, recording_created_at: d.recording.created_at, recording_source_type: d.recording.source_type, recording_duration_ms: d.recording.duration_ms, template_id: s.template_id, index, text: x.text, assignee: x.assignee, ...people(x.assignee), due: x.due }],
        ),
      ),
    );

  return {
    health: () => "ok",
    // Models
    // With ?nosummarymodel=1, no summary model is on the disk (#423).
    summary_model_info: () =>
      urlFlag("nosummarymodel")
        ? {
            auto: { ...SUMMARY_MODELS.auto, downloaded: false },
            choices: SUMMARY_MODELS.choices.map((c) => ({ ...c, downloaded: false })),
          }
        : SUMMARY_MODELS,
    transcription_model_info: () => TRANSCRIPTION_MODELS,
    download_live_transcription_models: () => null,
    list_model_downloads: () => modelsReady(),
    start_model_download: () => null,
    // The summary model in use follows Settings (automatic = 9B), as the core does.
    list_stored_models: () => {
      const chosen = db.settings.local_summary_model || "Qwen3.5-9B-Q4_K_M.gguf";
      stored = stored.map((m) => (m.kind === "summary" ? { ...m, in_use: m.file === chosen } : m));
      return stored;
    },
    delete_stored_model: ({ file }) => {
      const model = stored.find((m) => m.file === file);
      if (!model) throw "error.model.unknown: fake";
      if (model.in_use) throw "error.model.in_use: fake";
      stored = stored.filter((m) => m !== model);
      return model.bytes;
    },
    // Summary templates (Issue #315). Saving the name "Unsaveable" fails.
    // Like the core, the built-in names follow the app language (Issue #359).
    list_summary_templates: () => {
      const ja = db.settings.language === "ja";
      return {
        builtin: [
          { id: "minutes", name: ja ? "議事録" : "Minutes", kind: "minutes", prompt: "Write the minutes." },
          { id: "summary", name: ja ? "要約" : "Summary", kind: "summary", prompt: "Summarise the meeting." },
          {
            id: "action_items",
            name: ja ? "アクションアイテム" : "Action items",
            kind: "action_items",
            prompt: "List the to-dos.",
          },
        ],
        custom: templates,
      };
    },
    add_summary_template: ({ name, prompt }) => {
      if (name === "Unsaveable") throw "error.template.save_failed: fake";
      const saved = { id: `tpl-${++templateSeq}`, name: String(name), prompt: String(prompt) };
      templates = [...templates, saved];
      return saved;
    },
    update_summary_template: ({ id, name, prompt }) => {
      // `?gonetemplate=1`: the template was deleted elsewhere before the save (#324).
      if (urlFlag("gonetemplate")) templates = [];
      if (!templates.some((x) => x.id === id)) throw "error.template.not_found";
      const saved = { id: String(id), name: String(name), prompt: String(prompt) };
      templates = templates.map((x) => (x.id === id ? saved : x));
      return saved;
    },
    delete_summary_template: ({ id }) => {
      templates = templates.filter((x) => x.id !== id);
      return null;
    },
    // Recording and transcription
    // A file named "Broken" cannot be copied. `?slowadd=1` never finishes the copy (#610).
    transcribe_file: (a) => {
      if (urlFlag("slowadd")) return new Promise(() => {});
      if (String(a.path).includes("Silent")) throw "error.recording.no_sound";
      if (String(a.path).includes("Broken")) throw "error.recording.copy_failed: fake";
      return newJob("rec-3");
    },
    set_tray_recording: () => null,
    ask_for_keys: () => null,
    record_shortcut_works: () => !(db.settings.record_shortcut === "Control+Shift+KeyR" && db.recordKeysTaken),
    start_mic_recording: () => {
      db.meetingLanguage = db.settings.transcribe_language === "ja" ? "ja" : "en";
      return null;
    },
    cancel_mic_recording: () => {
      db.meetingLanguage = null;
      return null;
    },
    // `?slowstop=1` holds the save until the test emits `e2e://release-stop` (Issue #244), so the
    // user can leave the recording screen and come back while Stop is still saving.
    stop_mic_recording: (a) => {
      db.meetingLanguage = null;
      if (urlFlag("slowstop"))
        return new Promise((resolve) => void listen("e2e://release-stop", () => resolve(newJob("rec-2"))));
      saveParticipants("rec-new", a.participants);
      return { ...newJob("rec-new"), ...saveNoteOnStop(a.note) };
    },
    // A meeting without the microphone (#349) has no mic level, as in Rust.
    pause_recording: () => null,
    // `?slept=1`: the computer slept, so the sound is much shorter than the clock says.
    recording_position: () => {
      if (urlFlag("slept")) return 754_000;
      throw "error.meeting.not_running";
    },
    recording_levels: () => ({ mic: db.withoutMic ? null : 0.2, system: null, system_lost: false }),
    // `?denied=1` in the page URL simulates a Mac without the screen and system audio permission.
    // The test grants it later by emitting `e2e://grant`.
    check_system_audio_permission: () => {
      if (!urlFlag("denied") || db.granted) return true;
      if (!db.grantListened) void listen("e2e://grant", () => void (db.granted = true));
      db.grantListened = true;
      return false;
    },
    // `?failstart=1` fails the first start, so the meeting screen keeps its Start card.
    // `?slowstart=1` never finishes it.
    start_meeting_recording: (a) => {
      if (urlFlag("slowstart")) return new Promise(() => {});
      if (urlFlag("failstart") && !db.startFailed) {
        db.startFailed = true;
        throw "error.meeting.start_failed: fake";
      }
      db.withoutMic = a.withoutMic === true;
      db.meetingLanguage = db.settings.transcribe_language === "ja" ? "ja" : "en";
      return null;
    },
    // `?slowdiscard=1`: the capture is not released during the test.
    cancel_meeting_recording: () => {
      db.meetingLanguage = null;
      if (urlFlag("slowdiscard")) return new Promise(() => {});
      return null;
    },
    set_meeting_language: (a) => {
      if (!db.meetingLanguage) throw "error.meeting.not_running";
      db.meetingLanguage = a.language as string;
      return null;
    },
    // `?sttchanged=1`: English was saved in Settings while the meeting screen was closed, without
    // the Settings screen telling App, so only the open-time read can show it (#357).
    meeting_language: () => (db.meetingLanguage && urlFlag("sttchanged") ? "en" : db.meetingLanguage),
    // `?refuse=1` makes the save refuse the translation history, as Rust does when it does not match
    // the recording. Tauri rejects with the error string itself, so throw a string, not an Error.
    // `?failstop=1`: nothing was recorded.
    stop_meeting_recording: (a) => {
      if (urlFlag("refuse")) throw "translation.history_invalid: fake";
      if (urlFlag("failstop")) throw "error.recording.empty";
      db.meetingLanguage = null;
      saveParticipants("rec-new", a.participants);
      return { ...(a.recordOnly ? { recording_id: "rec-new", job_id: null } : newJob("rec-new")), ...saveNoteOnStop(a.note) };
    },
    // Participants (Issue #489)
    // `?refuseparticipants=1` starts rec-1 with Kim and refuses every later save (Issue #512).
    get_participants: (a) =>
      participants.get(String(a.recordingId)) ?? (urlFlag("refuseparticipants") && a.recordingId === "rec-1" ? ["Kim"] : []),
    set_participants: (a) => {
      if (urlFlag("refuseparticipants")) throw "error.participant.too_many";
      const names = cleanParticipants(a.names as string[]);
      if (!find(a.recordingId)) throw "error.recording.not_found";
      participants.set(String(a.recordingId), names);
      return names;
    },
    get_tags: (a) => tags.get(String(a.recordingId)) ?? [],
    list_tags: () => {
      const uses = (name: string) => allTags().filter((x) => x === name).length;
      return [...new Set(allTags())].sort((x, y) => uses(y) - uses(x) || x.localeCompare(y));
    },
    // As in Rust. `?slowtag=1` answers only at the event e2e://tagged.
    set_tag: (a) => {
      const id = String(a.recordingId);
      const name = String(a.tag).replace(/^[\s#＃]+/, "").trim();
      const isIt = (x: string) => x.toLowerCase() === name.toLowerCase();
      const now = tags.get(id) ?? [];
      if (!a.on) tags.set(id, now.filter((x) => !isIt(x)));
      else if (name && !now.some(isIt)) {
        if (name.length > 30) throw "error.tag.too_long";
        if (now.length >= 10) throw "error.tag.too_many";
        tags.set(id, [...now, allTags().find(isIt) ?? name]);
      }
      const all = tags.get(id) ?? [];
      return urlFlag("slowtag") ? new Promise((done) => void listen("e2e://tagged", () => done(all))) : all;
    },
    // The user's own note (Issue #644). `?note=1`: rec-1 has one. `?notefails=N` refuses the first N saves, `?nonote=1`
    // the first read.
    get_recording_note: (a) => {
      if (urlFlag("nonote") && db.noteReads++ === 0) throw "fake: no note";
      return notes.get(String(a.recordingId)) ?? "";
    },
    set_recording_note: (a) => {
      if (db.noteSaves++ < notesRefused) throw "fake: no space left";
      const text = String(a.content);
      if ([...text].length > 20_000) throw "error.note.too_long";
      if (!find(a.recordingId)) throw "error.recording.not_found";
      if (text.trim()) notes.set(String(a.recordingId), text);
      else notes.delete(String(a.recordingId));
      return null;
    },
    // `?event=1`: a calendar event is in progress.
    resolve_current_event: () => (urlFlag("event") ? { title: "Statistics lecture", guests: ["Kim", "Lee"] } : null),
    get_pending_meeting: () => null,
    clear_pending_meeting: () => null,
    // Calendar choices (Issue #500), oldest first in the map as in Rust.
    // `?slowsave=1` finishes a save only at the event e2e://saved, `?failsave=1` refuses it.
    remember_event_choice: (a) => {
      if (urlFlag("failsave")) throw "error.calendar.choices_unreadable: fake";
      const series = String(a.series).trim();
      if (series === "") throw "error.calendar.empty_series";
      if (!["online", "in_person", "silent"].includes(String(a.choice))) throw "error.calendar.unknown_choice";
      eventChoices.delete(series);
      eventChoices.set(series, { title: String(a.title), choice: String(a.choice) });
      if (eventChoices.size > 200) eventChoices.delete(eventChoices.keys().next().value!);
      if (urlFlag("slowsave")) return new Promise((done) => void listen("e2e://saved", () => done(null)));
      return null;
    },
    list_event_choices: () =>
      [...eventChoices].map(([series, e]) => ({ series, ...e })).reverse(),
    forget_event_choice: (a) => {
      const series = String(a.series).trim();
      if (series === "") throw "error.calendar.empty_series";
      eventChoices.delete(series);
      return null;
    },
    // Live translation
    // Same shapes as the Rust commands, so the controller runs as it does in the app.
    begin_live_translation: () => ({ epoch: 1, session_id: "s1", model_bytes: 5_680_000_000 }),
    // `?lowmem=1` simulates a Mac with less than 16 GB of memory.
    live_translation_supported: () => !urlFlag("lowmem"),
    end_live_translation: () => null,
    set_waiting_live_captions: () => null,
    translate_live_captions: (a) => (a.captions as { id: number; text: string }[]).map(({ id, text }) => ({ id, source_text: text, text: `[translated] ${text}` })),
    // Translation of a saved transcript (ADR-0062). It ends at once, or with ?slowtranslation=1
    // it keeps running until Stop, which leaves every line untranslated.
    translate_recording: (a) => {
      translation = urlFlag("slowtranslation") ? "running" : "done";
      return { recording_id: String(a.recordingId), job_id: "translate-1" };
    },
    get_segment_translations: (a) => {
      const segments = find(a.recordingId)?.transcript.segments ?? [];
      const job = translation === "running" ? { id: "translate-1", kind: "translate", status: "running", stage: "translate" } : null;
      // ?sametranslation=1: every line comes back unchanged, as when the transcript is already in that language.
      const text = (s: { text: string }) => (urlFlag("sametranslation") ? s.text : `[${String(a.target)}] ${s.text}`);
      const translations = translation === "done" ? segments.map((s) => ({ source_text: s.text, translation: text(s) })) : [];
      return { translations, untranslated: segments.length - translations.length, job };
    },
    // ?lonetranslation: one of them has no caption.
    list_live_translations: (a) =>
      a.id === "rec-1"
        ? [
            { source_id: 1, source_text: "Let's start with the beta release plan.", target: "ja", translation: "では、ベータ版のリリース計画から始めましょう。" },
            ...(urlFlag("lonetranslation") ? [{ source_id: 9, source_text: "See you.", target: "ja", translation: "ではまた。" }] : []),
          ]
        : [],
    // ?draft: the untranscribed recording also has captions saved during a meeting, so its
    // detail screen shows them as a draft transcript.
    // ?oldcaptions: saved before they had times.
    // ?nocaptions: only the translations were saved.
    list_live_captions: (a) =>
      a.id === "rec-1" && urlFlag("nocaptions")
        ? []
        : a.id === "rec-1" && urlFlag("oldcaptions")
        ? [{ caption_id: 1, text: "Let's start with the beta release plan.", committed: true, track: null, start_ms: null, end_ms: null }]
        : a.id === "rec-1" || (a.id === "rec-3" && urlFlag("draft"))
        ? [
            { caption_id: 1, text: "Let's start with the beta release plan.", committed: true, track: "mic", start_ms: 0, end_ms: 2400 },
            // A recording of one microphone has no other track.
            ...(urlFlag("mic") ? [] : [{ caption_id: 2, text: "The checklist runs on Thursday.", committed: true, track: "system", start_ms: 2600, end_ms: 4800 }]),
          ]
        : [],
    // History
    list_recordings: () => db.recordings.map((d) => d.recording),
    list_recording_rows: () => db.recordings.map(row),
    search_recordings: (a) => {
      const q = String(a.query).toLowerCase();
      // The search for "unsearchable" fails, so the results before it stay.
      if (q === "unsearchable") throw "database disk image is malformed";
      const said = db.recordings.filter((d) => d.transcript.segments.some((s) => s.text.toLowerCase().includes(q)));
      // A hit in the title only has the title as its snippet.
      const titled = db.recordings.filter((d) => !said.includes(d) && d.recording.title?.toLowerCase().includes(q));
      // Like the core (Issue #619): then those with the name of a speaker or a participant, not a label.
      const others = db.recordings.filter((d) => !said.includes(d) && !titled.includes(d));
      const named = others.flatMap((d) => {
        const all = [...d.speakers.map((s) => s.display_name ?? ""), ...(participants.get(d.recording.id) ?? [])];
        const names = all.filter((n, i) => n !== "" && all.findIndex((x) => x.toLowerCase() === n.toLowerCase()) === i);
        if (!names.some((n) => n.toLowerCase().includes(q))) return [];
        const text = names.join(" · ");
        const at = text.toLowerCase().indexOf(q);
        const end = at + q.length;
        return [{ recording: d.recording, snippet: `${text.slice(0, at)}[${text.slice(at, end)}]${text.slice(end)}` }];
      });
      // Like the core (Issue #608): recordings found only by a summary come last, with the word marked.
      const read = others.filter((d) => !named.some((h) => h.recording === d.recording)).flatMap((d) => {
        const text = d.summaries.map((s) => s.content.replace(/\s+/g, " ")).find((c) => c.toLowerCase().includes(q));
        if (text === undefined) return [];
        const at = text.toLowerCase().indexOf(q);
        const end = at + q.length;
        return [{ recording: d.recording, snippet: `…${text.slice(Math.max(0, at - 20), at)}[${text.slice(at, end)}]${text.slice(end, end + 20)}…` }];
      });
      // Last, those found only by the user's note (Issue #644).
      const rest = others.filter((d) => ![...named, ...read].some((h) => h.recording === d.recording));
      const noted = rest.flatMap((d) => {
        const text = (notes.get(d.recording.id) ?? "").replace(/\s+/g, " ").trim();
        const at = text.toLowerCase().indexOf(q);
        if (text === "" || at < 0) return [];
        const end = at + q.length;
        return [{ recording: d.recording, in_note: true, snippet: `${text.slice(0, at)}[${text.slice(at, end)}]${text.slice(end)}` }];
      });
      return [
        ...said.map((d) => ({ recording: d.recording, snippet: d.transcript.segments[0]?.text ?? "" })),
        ...titled.map((d) => ({ recording: d.recording, snippet: d.recording.title ?? "" })),
        ...named,
        ...read,
        ...noted,
      ];
    },
    // Like the core (Issue #342): the open to-dos of every summary, newest recording first.
    list_open_action_items: () => openItems(),
    // Like the core (Issue #417): the recordings whose titles differ only by a trailing counter,
    // or null when there is no other one or only a default title is left. Reads the newest 12 (#431).
    series_digest: (a) => {
      const defaults = ["録音", "recording", "会議", "meeting", "mac の音声", "mac audio"];
      const key = (t: string | null) => {
        const k = t?.toLowerCase().replace(/\s*#\d+$/, "").trim();
        return k && !defaults.includes(k) ? k : null;
      };
      const own = key(find(a.recordingId)?.recording.title ?? null);
      const all = db.recordings
        .filter((d) => own !== null && key(d.recording.title) === own)
        .sort((x, y) => y.recording.created_at.localeCompare(x.recording.created_at));
      if (all.length < 2) return null;
      const series = all.slice(0, 12);
      const ids = series.map((d) => d.recording.id);
      return {
        title: series[0].recording.title,
        total: all.length,
        sessions: series.map((d) => ({ recording_id: d.recording.id, title: d.recording.title, created_at: d.recording.created_at })),
        decisions: series.flatMap((d) => {
          const content = d.summaries.find((s) => s.template_id === "minutes")?.content ?? "";
          const section = content.split(/^# /m).find((s) => s.startsWith("Decisions")) ?? "";
          return section.split("\n").filter((l) => l.startsWith("- ")).map((l) => ({ recording_id: d.recording.id, text: l.slice(2) }));
        }),
        open_items: openItems().filter((x) => ids.includes(x.recording_id)),
      };
    },
    // Nothing in the transcript fits the decision of week 1.
    source_line: (a) =>
      a.item === "Run the release checklist" ? 1 : /^(Decision of|Follow up on) week (?!1\b)/.test(String(a.item)) ? 30 : null,
    // `?unreadjoin=1`: the recording cannot be read any more once two speakers were joined or lines replaced.
    get_recording: (a) => {
      if (joined && urlFlag("unreadjoin")) throw "error.db: disk I/O error";
      const d = find(a.id);
      return d && { ...d };
    },
    // `?keeps=1` holds rec-1 until the test emits `e2e://release-delete` and cannot delete rec-2 (Issue #637).
    delete_recording: async (a) => {
      if (urlFlag("keeps") && a.id === "rec-1") await new Promise((resolve) => void listen("e2e://release-delete", resolve));
      if (urlFlag("audioleft") || (urlFlag("keeps") && a.id === "rec-2")) throw "error.recording.audio_delete";
      db.recordings = db.recordings.filter((d) => d.recording.id !== a.id);
      return null;
    },
    // Like the app (Issue #626): the largest first, and refused while a job reads the audio. `?audioleft=1`: one file
    // of the audio stays. `?audiounread=1`: the folder cannot be read.
    list_recording_audio: () => {
      if (urlFlag("audiounread")) throw "error.recording.audio_read";
      return [...audioBytes].filter(([id]) => !deletedAudio.has(id) && find(id)).map(([recordingId, bytes]) => ({ recordingId, bytes }));
    },
    delete_recording_audio: (a) => {
      if (!find(a.id)) throw "error.recording.not_found";
      const reads = (j: Job) => j.recording_id === a.id && !["title", "translate"].includes(j.kind) && ["pending", "running"].includes(j.status);
      if (db.jobs.some(reads)) throw "error.recording.audio_busy";
      if (deletedAudio.has(a.id)) return 0;
      deletedAudio.add(a.id);
      if (urlFlag("audioleft")) throw "error.recording.audio_delete";
      return audioBytes.get(String(a.id)) ?? 0;
    },
    rename_recording: (a) => {
      const d = find(a.id);
      if (d) d.recording.title = (a.title as string | null) ?? null;
      return null;
    },
    // With ?audio=1, the weekly sync has a short silent WAV so the bottom player renders, and so has
    // its first meeting from ?series=1.
    // ?audio2=1 gives the interview one too, to carry the volume between recordings (#470).
    recording_audio_src: (a) =>
      !deletedAudio.has(a.id) && (((a.id === "rec-1" || a.id === "rec-sync-1") && urlFlag("audio")) || (a.id === "rec-2" && urlFlag("audio2"))) ? silentWav() : null,
    transcribe_recording: async (a) => {
      if (urlFlag("waiting") && a.recordingId === "rec-1") await new Promise((resolve) => void listen("e2e://release-start", resolve));
      queued.add(String(a.recordingId));
      return newJob(String(a.recordingId));
    },
    diarize_recording: (a) => newJob(String(a.recordingId)),
    list_jobs: () => db.jobs,
    cancel_job: () => {
      if (translation === "running") translation = "stopped";
      return true;
    },
    generate_title: () => "Generated title",
    // With ?slowsummary=1, a summary never finishes, so a test can send progress events meanwhile.
    // `cancel_summarize` rejects it like Rust (Issue #223).
    // With ?heldsummary=1, a summary finishes (with different text) when the test emits
    // `e2e://release-summary`, so the test can leave and reopen the recording meanwhile.
    // `?failsummary=1` fails every summary.
    summarize: async (a) => {
      if (urlFlag("failsummary")) throw "error.summarize.sidecar_failed: killed";
      if (urlFlag("slowsummary"))
        return new Promise((_, reject) => runningSummaries.set(String(a.recordingId), () => reject("summarize.cancelled")));
      const held = urlFlag("heldsummary");
      if (held) await new Promise((resolve) => void listen("e2e://release-summary", () => resolve(null)));
      const base = a.templateId === "minutes" ? structuredClone(MINUTES) : { ...structuredClone(SUMMARY), template_id: String(a.templateId) };
      const summary = {
        ...base,
        ...(held ? { content: "## Summary\n\n- Redone while the test was away." } : {}),
      };
      const summaryId = ++summarySeq;
      const d = find(a.recordingId);
      if (d) {
        const key = `${d.recording.id}/${summary.template_id}`;
        const old = d.summaries.find((s) => s.template_id === summary.template_id);
        const versions = cutMinutes.delete(key) ? [] : (summaryVersions.get(key) ?? (old ? [{ id: 0, summary: old }] : []));
        summaryVersions.set(key, [...versions, { id: summaryId, summary }]);
        d.summaries = [...d.summaries.filter((s) => s.template_id !== summary.template_id), summary];
      }
      return { ...summary, summary_id: summaryId, undo: (summaryVersions.get(`${a.recordingId}/${summary.template_id}`)?.length ?? 0) > 1 };
    },
    // `?changedsummary=1` refuses every save, as if another version had been saved meanwhile (#591).
    edit_summary: (a) => {
      if (runningSummaries.has(String(a.recordingId))) throw "error.summary.busy";
      const d = find(a.recordingId);
      const old = d?.summaries.find((s) => s.template_id === a.templateId);
      if (!String(a.content).trim()) throw "error.summary.empty";
      if (!d || !old || old.content !== a.before || urlFlag("changedsummary")) throw "error.summary.changed";
      const summary = { ...old, content: String(a.content) };
      const id = ++summarySeq;
      const key = `${a.recordingId}/${a.templateId}`;
      const versions = cutMinutes.has(key) ? [] : (summaryVersions.get(key) ?? [{ id: 0, summary: old }]);
      summaryVersions.set(key, [...versions, { id, summary }]);
      d.summaries = d.summaries.map((s) => (s === old ? summary : s));
      return { ...summary, summary_id: id, undo: versions.length > 0 };
    },
    cancel_summarize: (a) => {
      const reject = runningSummaries.get(String(a.recordingId));
      runningSummaries.delete(String(a.recordingId));
      reject?.();
      return !!reject;
    },
    // With ?slowask=1, a question never finishes until `cancel_ask` rejects it like Rust (#37).
    ask_recording: (a) => {
      const id = String(a.recordingId);
      if (urlFlag("slowask")) return new Promise((_, reject) => runningAsks.set(id, () => reject("ask.cancelled")));
      if (id !== "rec-1") throw new Error(`fake backend: no answer for ${id}`);
      // Two lines of rec-1, named like the core does: the display name, else the saved label.
      return {
        text: "QA runs the checklist on Thursday, and the beta ships on Friday.",
        sources: [
          { start_ms: 4_200, speaker: "SPEAKER_01", text: "QA can run the checklist on Thursday." },
          { start_ms: 9_800, speaker: "Alex", text: "Then we ship on Friday." },
        ],
        found: true,
        omitted: null,
      };
    },
    // The keys of a question about several recordings are as in Rust.
    ask_meetings: (a) => {
      const meetings = a.meetings as { recording_id: string }[];
      const key = meetings.map((m) => `+${m.recording_id}`).join("");
      if (urlFlag("slowask")) return new Promise((_, reject) => runningAsks.set(key, () => reject("ask.cancelled")));
      const newest = meetings.length;
      const found = !String(a.question).includes("office");
      return {
        text: found ? `The beta ships on Friday [${newest}]. Before, it was planned for Monday [1].` : "The minutes of these meetings do not say.",
        meetings: found ? [newest, 1].map((number) => ({
          number,
          recording_id: meetings[number - 1].recording_id,
          stale: urlFlag("leftout"),
        })) : [],
        found,
        left_out: urlFlag("leftout") ? 2 : 0,
        cut: urlFlag("leftout"),
      };
    },
    cancel_ask: (a) => {
      const reject = runningAsks.get(String(a.recordingId));
      runningAsks.delete(String(a.recordingId));
      reject?.();
      return !!reject;
    },
    // Like the core: only when the newest version is the one the toast named (Issue #287).
    restore_previous_summary: (a) => {
      const key = `${a.recordingId}/${a.templateId}`;
      const versions = summaryVersions.get(key) ?? [];
      const d = find(a.recordingId);
      if (!d || versions.length < 2 || versions[versions.length - 1].id !== a.summaryId) return null;
      versions.pop();
      const earlier = versions[versions.length - 1].summary;
      d.summaries = d.summaries.map((s) => (s.template_id === earlier.template_id ? earlier : s));
      return earlier;
    },
    // Speakers
    set_segment_speaker: (a) => {
      const d = find(a.recordingId);
      const seg = d?.transcript.segments.find((x) => x.idx === a.segmentIdx);
      if (!d || !seg) throw "error.segment.not_found";
      const to = (a.speakerId as string | null) ?? null;
      if (to !== null && !d.speakers.some((x) => x.id === to)) throw "error.speaker.unknown_for_recording";
      const from = seg.speaker_id;
      if (from === to) return { changed: false, removed_speaker_id: null };
      seg.speaker_id = to;
      d.summaries = d.summaries.map((x) => ({ ...x, stale: true }));
      // Like the core: a speaker made by 「Someone else」 (no name; the fake has no voiceprints or
      // links, so only those it made count) is deleted once it has no lines left (Issue #260).
      let removed: string | null = null;
      const sp = d.speakers.find((x) => x.id === from);
      if (sp && madeHere.has(sp) && sp.display_name === null && !d.transcript.segments.some((x) => x.speaker_id === from)) {
        d.speakers = d.speakers.filter((x) => x !== sp);
        removed = sp.id;
      }
      return { changed: true, removed_speaker_id: removed };
    },
    update_segment_text: async (a) => {
      // `?failsave=1` holds the save until the test emits `e2e://release-save`, then fails (Issue #320).
      if (urlFlag("failsave")) {
        await new Promise<void>((resolve) => void listen("e2e://release-save", () => resolve()));
        throw "error.segment.not_found";
      }
      // Like the core: trim, one space per line break, `false` for the same text, stale summaries.
      const text = normalizeSegmentText(a.text as string);
      if (!text) throw "error.segment.empty_text";
      const d = find(a.recordingId);
      const seg = d?.transcript.segments.find((x) => x.idx === a.segmentIdx);
      if (!d || !seg) throw "error.segment.not_found";
      if (seg.text === text) return false;
      seg.text = text;
      d.summaries = d.summaries.map((x) => ({ ...x, stale: true }));
      return true;
    },
    // Like the core (Issue #617): every line is checked before the first one is changed.
    // `?changedline=1` refuses every save, as if a line had been corrected meanwhile (#621).
    update_segment_texts: (a) => {
      const working = db.jobs.some((j) => j.recording_id === a.recordingId && !["title", "translate"].includes(j.kind) && ["pending", "running"].includes(j.status));
      if (working || runningSummaries.has(String(a.recordingId))) throw "error.segment.busy";
      const d = find(a.recordingId);
      const seen = new Set<number>();
      const changes = (a.edits as { idx: number; before: string; after: string }[]).flatMap(({ idx, before, after }) => {
        const text = normalizeSegmentText(after);
        if (!text) throw "error.segment.empty_text";
        const seg = d?.transcript.segments.find((x) => x.idx === idx);
        if (!seg) throw "error.segment.not_found";
        if (normalizeSegmentText(seg.text) !== normalizeSegmentText(before) || seen.has(idx) || urlFlag("changedline")) throw "error.segment.changed";
        seen.add(idx);
        return seg.text === text ? [] : [{ seg, text }];
      });
      const texts = new Map(changes.map(({ seg, text }) => [seg, text]));
      if (d) d.transcript = { ...d.transcript, segments: d.transcript.segments.map((x) => ({ ...x, text: texts.get(x) ?? x.text })) };
      if (d && changes.length > 0) d.summaries = d.summaries.map((x) => ({ ...x, stale: true }));
      joined = true;
      return changes.length;
    },
    // `?cutfail=1`: the audio cannot be written. `?cutfail=lines`: it is silent, but the lines stay.
    // `?cutfail=half`: a part of it is silent.
    // `?slowcut=1` waits until the test emits e2e://cut.
    remove_passage: async (a) => {
      const fails = new URLSearchParams(location.search).get("cutfail");
      if (fails) throw `error.passage.${fails === "1" ? "audio" : fails}: fake`;
      if (urlFlag("slowcut")) await new Promise<void>((done) => void listen("e2e://cut", () => done()));
      const d = find(a.recordingId);
      if (!d) throw "error.recording.not_found";
      const stays = d.transcript.segments.filter((x) => (a.endMs !== null && x.start_ms >= Number(a.endMs)) || Math.max(x.end_ms, x.start_ms + 1) <= Number(a.startMs));
      if (d.transcript.segments.length - stays.length !== a.lines) throw "error.segment.changed";
      d.summaries.forEach((x) => cutMinutes.add(`${a.recordingId}/${x.template_id}`));
      d.transcript = { ...d.transcript, segments: stays.map((x, idx) => ({ ...x, idx })) };
      d.summaries = d.summaries.map((x) => ({ ...x, stale: true }));
      joined = true;
      return null;
    },
    // Like the core (Issue #336): refused when the to-do at that position has another text.
    // `?changedtodo=1` refuses every save, as if the minutes had been made again meanwhile.
    set_action_item_done: (a) => {
      const s = find(a.recordingId)?.summaries.find((x) => x.template_id === a.templateId);
      const item = s?.action_items[a.index as number];
      if (!item || item.text !== a.text || urlFlag("changedtodo")) throw "error.action_item.changed";
      item.done = a.done as boolean;
      return null;
    },
    set_segment_new_speaker: (a) => {
      const d = find(a.recordingId);
      const seg = d?.transcript.segments.find((x) => x.idx === a.segmentIdx);
      if (!d || !seg) throw "error.segment.not_found";
      // Like the core: a meeting's own (self) line stays with you.
      if (seg.speaker_id === "self") throw "error.segment.self_speaker";
      // Like the core: the next number after the people already there; 「Guest N」 only when
      // the recording has a self row or already has Guest N labels; id and label share the number,
      // skipping numbers whose id or label is already used.
      const others = d.speakers.filter((x) => x.id !== "self");
      const guests = d.speakers.some((x) => x.id === "self") || others.some((x) => x.label.startsWith("Guest "));
      const used = new Set<string>([...d.speakers.map((x) => x.id), ...d.transcript.segments.flatMap((x) => (x.speaker_id ? [x.speaker_id] : []))]);
      const labels = new Set(others.map((x) => x.label));
      // Like the core: the language follows the existing labels, then the self label
      // ("You", excluded from numbering), then the app language.
      const self = d.speakers.find((x) => x.id === "self")?.label;
      const ja =
        others.some((x) => /^(話者|相手)/.test(x.label)) ||
        (!others.some((x) => /^(Speaker|Guest) /.test(x.label)) &&
          (self === "あなた" || (self !== "You" && db.settings.language === "ja")));
      const labelOf = (k: number) => (ja ? (guests ? `相手${k}` : `話者${k}`) : guests ? `Guest ${k}` : `Speaker ${k}`);
      let n = others.length + 1;
      while (used.has(`S${n}`) || labels.has(labelOf(n))) n += 1;
      const speaker = { id: `S${n}`, label: labelOf(n), display_name: null };
      d.speakers.push(speaker);
      madeHere.add(speaker);
      seg.speaker_id = speaker.id;
      d.summaries = d.summaries.map((x) => ({ ...x, stale: true }));
      return speaker;
    },
    // Like the core (Issue #602), but the labels in the minutes stay.
    // `?failjoin=1` refuses every join (Issue #606).
    merge_speakers: (a) => {
      const d = find(a.recordingId);
      const [from, into] = [a.from, a.into].map((id) => d?.speakers.find((x) => x.id === id && id !== "self"));
      const inRoom = (label: string) => /^(同席者|In-room )/.test(label);
      if (urlFlag("failjoin") || !d || !from || !into || from === into || inRoom(from.label) !== inRoom(into.label)) throw "error.speaker.cannot_merge";
      into.display_name ??= from.display_name;
      if (!madeHere.has(from)) madeHere.delete(into);
      for (const x of d.transcript.segments) if (x.speaker_id === from.id) x.speaker_id = into.id;
      d.speakers = d.speakers.filter((x) => x !== from);
      joined = true;
      d.summaries = d.summaries.map((x) => ({ ...x, stale: true }));
      return null;
    },
    // `?slowname=1` answers only at the event e2e://named.
    rename_speaker: (a) => {
      const d = find(a.recordingId);
      const s = d?.speakers.find((x) => x.id === a.speakerId);
      const name = (a.displayName as string | null) ?? null;
      // Like the core: a first name takes the place of the label in the minutes.
      if (s && !s.display_name && name) {
        for (const x of d?.summaries ?? []) {
          x.content = x.content.replace(`Speaker ${s.id.slice(1)}`, name);
          for (const item of x.action_items) {
            if (item.assignee === `Speaker ${s.id.slice(1)}`) item.assignee = name;
          }
        }
      }
      if (s) s.display_name = name;
      if (urlFlag("slowname")) return new Promise((done) => void listen("e2e://named", () => done(null)));
      return null;
    },
    list_speaker_library: () => db.library,
    add_speaker_to_library: (a) => {
      const id = `lib-${db.library.length + 1}`;
      db.library.push({ id, name: String(a.name), identified_count: 0 });
      return id;
    },
    rename_speaker_library: (a) => {
      const s = db.library.find((x) => x.id === a.id);
      if (s) s.name = String(a.name);
      return null;
    },
    delete_speaker_library: (a) => {
      db.library = db.library.filter((x) => x.id !== a.id);
      return null;
    },
    // Both speakers of the meeting have a voiceprint; nobody is linked or suggested yet.
    // `?linked=1`: SPEAKER_01 (no display name) is already linked to Alex, as the old speaker
    // panel left it.
    identify_speakers: (a) =>
      a.recordingId === "rec-1"
        ? ["s1", "s2"].map((speaker_id) => ({
            speaker_id,
            linked_library_id:
              speaker_id !== "s2" ? null : urlFlag("linked") ? "lib-1" : urlFlag("autonamed") ? "lib-2" : null,
            ...(speaker_id === "s2" && urlFlag("unsure")
              ? sixParticipants
                ? { top_library_id: "lib-riley-2", top_name: "Riley", confidence: 0.31 }
                : { top_library_id: "lib-1", top_name: "Alex", confidence: 0.31 }
              : { top_library_id: null, top_name: null, confidence: null }),
            margin: null, below_enroll_gate: false,
          }))
        : [],
    link_speaker: () => null,
    unlink_speaker: () => null,
    reject_speaker_match: (a) => {
      const d = find(a.recordingId);
      const s = d?.speakers.find((x) => x.id === a.speakerId);
      if (s) s.display_name = null;
      return null;
    },
    // Settings and secrets
    // `?nosettings=1`: the settings cannot be read (Issue #331).
    get_settings: () => {
      if (urlFlag("nosettings")) throw "error.settings.read_failed: fake";
      return { ...db.settings };
    },
    // `?termsunread=1`: the file is damaged since the start. Reading it gives the defaults, as in Rust, and saving
    // another setting replaces it. `termsunread=slow`: the answer takes a moment.
    change_terms: async (a) => {
      if (new URLSearchParams(location.search).get("termsunread") === "slow") await new Promise((r) => setTimeout(r, 400));
      if (db.settingsUnread) {
        db.settings.dictionary = [];
        throw "error.settings.read_failed: fake";
      }
      const [before, after] = [a.before as string[], a.after as string[]];
      const kept = db.settings.dictionary.filter((x) => after.includes(x) || !before.includes(x));
      const same = db.settings.dictionary.join("\n") === before.join("\n");
      const terms = same ? after : [...kept, ...after.filter((x) => !before.includes(x))];
      // Rust's limits on the terms (settings::clean_dictionary); "Unsaveable" stands in for a refused term.
      if (terms.length > 100 || terms.some((x) => Array.from(x).length > 50 || x === "Unsaveable"))
        throw "error.settings.dictionary_too_long";
      return (db.settings.dictionary = terms);
    },
    set_settings: (a) => {
      // Stands in for keys that macOS does not give to the app.
      const { dictation_enabled: dictates, dictation_shortcut: keys } = a.settings as Settings;
      if (dictates && keys === "Control+Shift+Space" && urlFlag("keystaken")) throw "error.dictation.shortcut";
      if (dictates && refusesKeys(keys)) throw "error.dictation.keys";
      const records = (a.settings as Settings).record_shortcut;
      if (records !== db.settings.record_shortcut) {
        if (refusesKeys(records)) throw "error.dictation.keys";
        if (records && dictates && records === keys) throw "error.dictation.shortcut";
      }
      // `nosave=1`: the disk is full. `nosave=once`: there is space again after the first try.
      const nosave = new URLSearchParams(location.search).get("nosave");
      if (nosave === "1" || (nosave === "once" && db.saves++ === 0)) throw "fake: no space left";
      if (new URLSearchParams(location.search).get("recordkeystaken") === "once") db.recordKeysTaken = false;
      const before = db.settings.transcribe_language;
      db.settingsUnread = false;
      db.settings = { ...(a.settings as Settings), minutes_folder: db.settings.minutes_folder, dictionary: db.settings.dictionary };
      // As in Rust, only a changed transcription language saved during a meeting also changes the
      // meeting (ADR-0061); saving another setting keeps the language the switch chose (#357).
      const stt = db.settings.transcribe_language;
      if (db.meetingLanguage && stt !== before && (stt === "ja" || stt === "en")) db.meetingLanguage = stt;
      return null;
    },
    // Dictation (ADR-0065). `?dictation=1` turns it on; `nospeech` instead of 1 also takes the
    // model away. With `keystaken=1` the saved keys could not be registered at the start.
    // `macos273=1` stands for a macOS that shows no dialog for the permission, `nomic=1` for one where
    // the user has forbidden the microphone, `allowed=1` for one where mojiroku may already type.
    dictation_status: () => {
      const models = new URLSearchParams(location.search).get("dictation");
      return {
        shortcut: !(db.settings.dictation_shortcut === "Control+Shift+Space" && urlFlag("keystaken")),
        accessibility: db.dictationAllowed,
        access_by_hand: urlFlag("macos273"),
        microphone: !urlFlag("nomic"),
        speech_model: models !== "nospeech",
      };
    },
    request_dictation_access: () => {
      db.dictationAllowed = true;
      // Without a dialog, Rust brings the window to the front once macOS allows mojiroku.
      if (urlFlag("macos273")) setTimeout(() => window.dispatchEvent(new Event("focus")));
      return null;
    },
    // The drawn System Settings: `macja=1` for a macOS in Japanese.
    access_guide: () => ({ app_name: "mojiroku.app", mac_language: urlFlag("macja") ? "ja" : "en" }),
    close_access_guide: () => null,
    return_to_system_settings: () => null,
    // The history of dictations (ADR-0072). `?dictated=1` fills it, `dictated=one` with one entry, `dictated=many` with more than one
    // page. The audio of the first entry is there, the older ones have none.
    // `nohistory=1`: the file is damaged. The test adds an entry by emitting `e2e://dictate`.
    list_dictations: (a) => {
      if (urlFlag("nohistory")) throw "error.dictation.history";
      if (!db.dictates) {
        void listen("e2e://dictate", () => {
          db.dictations.unshift({ id: "dic-new", created_at: iso(0), app: "Mail", text: "See you at the station.", is_typed: true, has_audio: true });
          void emit("dictations://changed", null);
        });
      }
      db.dictates = true;
      const search = String(a.search).toLowerCase();
      const found = db.dictations.filter((d) => `${d.text}\n${d.app ?? ""}`.toLowerCase().includes(search));
      const from = a.before ? found.findIndex((d) => d.id === a.before) + 1 : 0;
      return found.slice(from, from + 50);
    },
    count_dictations: () => db.dictations.length,
    correct_dictation: (a) => {
      const entry = db.dictations.find((d) => d.id === a.id);
      if (!entry) throw "error.dictation.gone";
      entry.text = String(a.text);
      return null;
    },
    delete_dictation: (a) => {
      db.dictations = db.dictations.filter((d) => d.id !== a.id);
      return null;
    },
    delete_all_dictations: () => {
      db.dictations = [];
      return null;
    },
    dictation_audio_src: (a) => (db.dictations.find((d) => d.id === a.id)?.has_audio ? silentWav() : null),
    // `again=same` gives the first text once more, `again=empty` none, and `again=slow` waits for the stop.
    transcribe_dictation_again: (a) => {
      const again = new URLSearchParams(location.search).get("again");
      if (again === "slow") return new Promise((_, reject) => (db.stopAgain = () => reject("error.job.canceled")));
      if (again === "empty") return "";
      const text = db.dictations.find((d) => d.id === a.id)?.text ?? "";
      return again === "same" ? text : text.replace("this evening", "five this evening");
    },
    cancel_dictation_again: () => {
      db.stopAgain();
      return null;
    },
    set_secret: (a) => {
      db.secrets.add(String(a.name));
      return null;
    },
    delete_secret: (a) => {
      db.secrets.delete(String(a.name));
      return null;
    },
    has_secret: (a) => db.secrets.has(String(a.name)),
    // Export and integrations
    export_text_file: () => true,
    export_docx: () => true,
    // `?backup=N`: the chosen backup has N recordings that are not here, `?silent=N` of them without audio, and with
    // `?words=1` two terms and a template, with `?terms=N` N terms that replace the list. `?backup=no`: it is another folder. `?slowopen=1` reads the backup until the test emits e2e://backup-read.
    // `?words=full`: no room for them. `?words=damaged`: they cannot be read. `?words=incomplete`: some could not be read for the backup. `?words=fail`: the template
    // cannot be saved. `?words=unread`: the templates that are here cannot be read.
    // `?notemplates=1`: the templates cannot be read for the backup. `?slowbackup=1` copies until the test emits e2e://backup-copied or the user stops it.
    make_backup: async () => {
      if (urlFlag("nofolder")) return null;
      if (urlFlag("slowbackup")) {
        void emit("backup://progress", { stage: "backup", done: 25, total: 100 });
        await new Promise<void>((done, stop) => {
          void listen("e2e://backup-copied", () => done());
          db.stopBackup = () => stop("error.job.canceled");
        });
      }
      return { name: "mojiroku 2026-12-30", problems: urlFlag("notemplates") ? ["error.template.unreadable: fake"] : [] };
    },
    open_backup: async () => {
      const backup = new URLSearchParams(location.search).get("backup") ?? "0";
      if (backup === "no") throw "error.backup.unreadable";
      if (urlFlag("slowopen")) await new Promise<void>((done) => void listen("e2e://backup-read", () => done()));
      const withoutAudio = Number(new URLSearchParams(location.search).get("silent") ?? 0);
      const words = new URLSearchParams(location.search).get("words");
      const [termsLeft, templatesLeft] = words === "full" ? [2, 1] : [0, 0];
      const [terms, templates] = urlFlag("terms") ? [Number(new URLSearchParams(location.search).get("terms")), 0] : words === "1" || words === "fail" ? [2, 1] : [0, 0];
      return urlFlag("nofolder") ? null : { recordings: Number(backup), withoutAudio, terms, templates, termsLeft, templatesLeft, wordsDamaged: words === "damaged", wordsIncomplete: words === "incomplete", problems: words === "unread" ? ["error.template.unreadable: fake"] : [] };
    },
    // `?slowbackup=1` as above.
    restore_backup: async () => {
      if (urlFlag("slowbackup")) await new Promise<void>((done) => void listen("e2e://backup-copied", () => done()));
      const n = Number(new URLSearchParams(location.search).get("backup"));
      for (let i = 1; i <= n; i++) {
        const back = structuredClone(find("rec-2")!);
        back.recording = { ...back.recording, id: `rec-back-${i}`, title: `Brought back ${i}` };
        db.recordings.push(back);
        audioBytes.set(back.recording.id, 100_000_000);
      }
      if (new URLSearchParams(location.search).get("words") === "fail") {
        db.settings.dictionary = [...db.settings.dictionary, "Kanade", "Tsumugi"];
        return { terms: 2, templates: 0, termsLeft: 0, templatesLeft: 0, problems: ["error.template.save_failed: fake"] };
      }
      const many = Number(new URLSearchParams(location.search).get("terms"));
      if (many) {
        db.settings.dictionary = Array.from({ length: many }, (_, i) => `Term ${i}`);
        return { terms: many, templates: 0, termsLeft: 0, templatesLeft: 0, problems: [] };
      }
      if (urlFlag("words")) {
        db.settings.dictionary = [...db.settings.dictionary, "Kanade", "Tsumugi"];
        templates = [...templates, { id: "tpl-back", name: "Weekly notes", prompt: "Only the decisions." }];
      }
      const [terms, templatesBack] = new URLSearchParams(location.search).get("words") === "1" ? [2, 1] : [0, 0];
      return { terms, templates: templatesBack, termsLeft: 0, templatesLeft: 0, problems: [] };
    },
    close_backup: () => null,
    stop_backup: () => (db.stopBackup(), true),
    // `?nofolder=1`: the user cancels the dialog.
    choose_minutes_folder: () => {
      if (urlFlag("nofolder")) return null;
      return (db.settings.minutes_folder = "/Users/me/Documents/Minutes");
    },
    forget_minutes_folder: () => {
      db.settings.minutes_folder = "";
      db.owedFiles.clear();
      return null;
    },
    // `?owed=1`: the minutes of the weekly sync did not get into the folder before. An update is owed as if every
    // recording had a file.
    owe_minutes_file: (a) => {
      if (db.settings.minutes_folder && find(a.recordingId)) db.owedFiles.set(String(a.recordingId), ++db.fileChanges);
      return null;
    },
    // `?owed=old`: its file is there, from a day in another time zone.
    owed_minutes_files: () =>
      [...db.owedFiles].map(([recording_id, revision]) => ({
        recording_id,
        revision,
        date: new URLSearchParams(location.search).get("owed") === "old" ? "2026-01-02" : null,
      })),
    // `?between=N`: a job changes the recording during the first N saves. `?meanwhile=deleted` or `=nofolder`: while
    // the first file is written, rec-2 is deleted or the folder given up.
    save_minutes_file: (a) => {
      const meanwhile = new URLSearchParams(location.search).get("meanwhile");
      if (meanwhile === "deleted") {
        db.recordings = db.recordings.filter((d) => d.recording.id !== "rec-2");
        db.owedFiles.delete("rec-2");
      } else if (meanwhile === "nofolder" && db.fileSaves > 0) {
        db.settings.minutes_folder = "";
        db.owedFiles.clear();
      }
      if (db.settings.minutes_folder === "/Users/me/Notes" && new URLSearchParams(location.search).get("folder") === "gone") throw "error.minutes_folder.write: fake";
      if ((db.owedFiles.get(String(a.recordingId)) ?? 0) <= Number(a.revision)) db.owedFiles.delete(String(a.recordingId));
      return !!db.settings.minutes_folder && db.fileSaves++ >= Number(new URLSearchParams(location.search).get("between") ?? 0);
    },
    // A meeting keeps its tracks, any other recording its file. `?noaudio=1`: all but the weekly sync lost their
    // audio. `?mixleft=1`: only the mix for playback is left of a meeting.
    recording_audio_exports: (a) => {
      if (urlFlag("audiounread")) throw "error.recording.audio_read";
      const gone = deletedAudio.has(a.id) || (a.id !== "rec-1" && urlFlag("noaudio"));
      const source = find(a.id)?.recording.source_type;
      const tracks = source === "live" ? ["mixed", "mic", "system"] : source === "system" ? ["system"] : ["recording"];
      // `?importedmp3=1` or `?importedflac=1`: the audio is there, but not as WAV.
      if (!gone && (urlFlag("importedmp3") || urlFlag("importedflac"))) return { kinds: [], notWav: true, canCut: urlFlag("importedflac") };
      return { kinds: gone ? [] : urlFlag("mixleft") ? ["recording"] : tracks, notWav: false, canCut: true };
    },
    export_recording_audio: () => true,
    export_to_notion: () => "https://www.notion.so/example",
    notion_accessible_pages: () => [{ id: "page-1", title: "Meeting notes" }],
    export_to_slack: () => null,
    // `?guests=1`: the event has guests (#523).
    list_calendar_events: () => (urlFlag("guests") ? CALENDAR.map((ev) => ({ ...ev, guests: ["Kim", "Lee", "Park"] })) : CALENDAR),
    oauth_connect: () => null,
    // Claude (MCP, Issue #199). `?temporary=1` opens the app from the mounted .dmg (Issue #284);
    // `?otherclaude=1` adds an entry registered by another copy (the one in /Applications).
    // `?brokenclaude=1` makes Claude Desktop's settings file unreadable (Issue #304).
    // `?aliasoff=1` is the Store app on Windows, connected, with the alias for Claude turned off.
    // `?claudeaway=1` fails at first. Then the user repairs the file, turns the alias off and comes back.
    // `?staleclaude=1` shows this copy as connected until Disconnect finds that the copy in
    // /Applications has registered itself since (Issue #304).
    claude_mcp_status: () => {
      if (db.claudeAway) {
        db.claudeAway = false;
        setTimeout(() => window.dispatchEvent(new Event("focus")), 100);
        throw "error.mcp.config_invalid";
      }
      if (urlFlag("brokenclaude")) {
        throw urlFlag("temporary") ? "error.mcp.temporary_location: fake" : "error.mcp.config_invalid";
      }
      return claudeStatus();
    },
    connect_claude_desktop: () => {
      if (urlFlag("aliasoff")) throw "error.mcp.alias_off: fake";
      db.claudeDesktop = true;
      return null;
    },
    disconnect_claude_desktop: () => {
      if (urlFlag("staleclaude")) {
        db.claudeRefused = true;
        throw "error.mcp.temporary_location: fake";
      }
      db.claudeDesktop = false;
      return null;
    },
    // Plugins called through IPC by @tauri-apps/plugin-* packages
    "plugin:app|version": () => "0.7.1",
    // `?files=1`: the user chooses three files (#610).
    // `?slowdialog=1` leaves the dialog open until the test emits `e2e://release-dialog`.
    "plugin:dialog|open": async () => {
      if (urlFlag("slowdialog")) await new Promise((resolve) => void listen("e2e://release-dialog", resolve));
      return (urlFlag("files") ? ["One", "Two", "Three"] : ["Lecture"]).map((name) => `/Users/test/${name}.m4a`);
    },
    "plugin:opener|open_url": () => null,
    "plugin:process|restart": () => null,
    // `?update=1` in the page URL simulates a newer release.
    "plugin:updater|download_and_install": () => null,
    "plugin:updater|check": () =>
      new URLSearchParams(location.search).has("update")
        ? { rid: 1, currentVersion: "0.7.1", version: "0.8.0", date: iso(-DAY), body: "Bug fixes", rawJson: {} }
        : null,
  };
}

declare global {
  interface Window {
    __e2e?: { unhandled: string[]; calls: { cmd: string; args: Args }[]; emit: typeof emit };
  }
}

export function installFakeBackend() {
  const handlers = createHandlers();
  const state = { unhandled: [] as string[], calls: [] as { cmd: string; args: Args }[], emit };
  window.__e2e = state;
  // @tauri-apps/plugin-os reads these synchronously instead of calling IPC.
  // `?windows=1` shows the app as on Windows.
  window.__TAURI_OS_PLUGIN_INTERNALS__ = {
    platform: urlFlag("windows") ? "windows" : "macos",
    version: "26.1",
    family: "unix",
    os_type: "macos",
    arch: "aarch64",
    exe_extension: "",
    eol: "\n",
  };
  mockWindows("main");
  mockIPC(
    (cmd, payload) => {
      const args = (payload ?? {}) as Args;
      state.calls.push({ cmd, args });
      const handler = handlers[cmd];
      if (!handler) {
        state.unhandled.push(cmd);
        throw new Error(`fake backend: no handler for ${cmd}`);
      }
      // Real IPC serializes every result. Cloning does the same here, so the UI never holds an
      // object that a later handler mutates.
      const result = handler(args);
      if (result instanceof Promise) return result.then((r) => (r === undefined ? r : structuredClone(r)));
      return result === undefined ? result : structuredClone(result);
    },
    { shouldMockEvents: true },
  );
  // convertFileSrc turns a disk path into an asset URL; the fake already returns a usable URL.
  (window as unknown as { __TAURI_INTERNALS__: { convertFileSrc: (p: string) => string } }).__TAURI_INTERNALS__.convertFileSrc = (
    path,
  ) => path;
}
