// Format content for AI, copy and export.
import { openUrl } from "@tauri-apps/plugin-opener";
import { dicts } from "@/i18n";
import {
  formatTimestamp,
  speakerName,
  type CustomTemplate,
  recordingStart,
  type Lang,
  type Recording,
  type RecordingDetail,
  type Summary,
  speakingSpeakerNames,
} from "./types";
import { templateLabel } from "./templates";

/** Format one summary as Markdown. */
export function summaryMarkdown(summary: Summary): string {
  return summary.content.trim();
}

/** Transcript Markdown with optional speaker labels. */
export function transcriptMarkdown(
  detail: RecordingDetail,
  lang: Lang,
  opts: { withSpeakers?: boolean; withTimestamps?: boolean } = {},
): string {
  const { withSpeakers = true, withTimestamps = false } = opts;
  const lines = detail.transcript.segments.map((seg) => {
    const time = withTimestamps ? `\`${formatTimestamp(seg.start_ms)}\` ` : "";
    const who =
      withSpeakers && seg.speaker_id
        ? `**${speakerName(seg.speaker_id, detail.speakers, lang)}**: `
        : "";
    return `${time}${who}${seg.text}`;
  });
  return lines.join("\n");
}

/** Plain text with speaker labels. */
export function transcriptPlain(detail: RecordingDetail, lang: Lang): string {
  return detail.transcript.segments
    .map((seg) => {
      const who = seg.speaker_id
        ? `${speakerName(seg.speaker_id, detail.speakers, lang)}: `
        : "";
      return `${who}${seg.text}`;
    })
    .join("\n");
}

/** Export title, available minutes and transcript.
 * Use current custom templates for headings. */
export function notesPlain(detail: RecordingDetail, lang: Lang, custom?: CustomTemplate[] | null): string {
  const r = detail.recording;
  const parts: string[] = [r.title?.trim() || dicts[lang].output.fallbackTitle, ""];
  for (const s of detail.summaries) {
    parts.push(`■ ${templateLabel(s.template_id, lang, custom)}`, s.content.trim(), "");
  }
  parts.push(`■ ${dicts[lang].output.transcriptHeading}`, transcriptPlain(detail, lang), "");
  return parts.join("\n");
}

/** SRT subtitles. */
export function transcriptSrt(detail: RecordingDetail, lang: Lang): string {
  const ts = (ms: number) => {
    const h = Math.floor(ms / 3600000);
    const m = Math.floor((ms % 3600000) / 60000);
    const s = Math.floor((ms % 60000) / 1000);
    const msPart = Math.floor(ms % 1000);
    const p = (n: number, w = 2) => n.toString().padStart(w, "0");
    return `${p(h)}:${p(m)}:${p(s)},${p(msPart, 3)}`;
  };
  return detail.transcript.segments
    .map((seg, i) => {
      const who = seg.speaker_id
        ? `${speakerName(seg.speaker_id, detail.speakers, lang)}: `
        : "";
      return `${i + 1}\n${ts(seg.start_ms)} --> ${ts(seg.end_ms)}\n${who}${seg.text}\n`;
    })
    .join("\n");
}

/** Escape YAML quotes and line breaks. */
function yamlStr(s: string): string {
  return `"${s.replace(/["\\]/g, "\\$&").replace(/[\r\n]+/g, " ")}"`;
}

/** The tags of the front matter, each once: capitals make no other tag. Obsidian takes only letters, numbers, `_`, `-` and `/` in a tag, and no tag that is only a number. */
function obsidianTags(tags: string[]): string[] {
  const names = tags
    .filter((tag) => /[\p{L}\p{N}]/u.test(tag))
    .map((tag) => tag.replace(/[^\p{L}\p{M}\p{N}_/-]+/gu, "-"))
    .map((tag) => (/^\p{N}+$/u.test(tag) ? `_${tag}` : tag));
  const all = new Map(["mojiroku", "meeting"].map((tag) => [tag, tag]));
  for (const name of names) if (!all.has(name.toLowerCase())) all.set(name.toLowerCase(), yamlStr(name));
  return [...all.values()];
}

/** Obsidian Markdown with YAML front matter. */
export function obsidianMarkdown(detail: RecordingDetail, lang: Lang, custom?: CustomTemplate[] | null, tags: string[] = [], date = localDay(detail.recording)): string {
  const r = detail.recording;
  const title = r.title?.trim() || dicts[lang].output.fallbackTitle;
  const durMin = Math.round(r.duration_ms / 60000);
  const speakers = speakingSpeakerNames(detail);

  const frontmatter = [
    "---",
    `title: ${yamlStr(title)}`,
    `date: ${date}`,
    `duration_min: ${durMin}`,
    `source: ${r.source_type}`,
    `speakers: [${speakers.map(yamlStr).join(", ")}]`,
    `tags: [${obsidianTags(tags).join(", ")}]`,
    "---",
    "",
  ].join("\n");

  const parts: string[] = [frontmatter, `# ${title}`, ""];
  for (const s of detail.summaries) {
    parts.push(`## ${templateLabel(s.template_id, lang, custom)}`, "", s.content.trim(), "");
  }
  parts.push(
    `## ${dicts[lang].output.transcriptHeading}`,
    "",
    transcriptMarkdown(detail, lang, { withSpeakers: true }),
    "",
  );
  return parts.join("\n");
}

/** The day on which the recording began, where the user is: YYYY-MM-DD. `created_at` is in UTC. */
export function localDay(rec: Pick<Recording, "created_at" | "duration_ms" | "source_type">): string {
  const d = recordingStart(rec);
  if (Number.isNaN(d.getTime())) return rec.created_at.slice(0, 10);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
}

/** Export basename without extension. */
export function exportBaseName(detail: RecordingDetail): string {
  const raw = detail.recording.title?.trim() || "mojiroku";
  const safe = raw.replace(/[/\\:*?"<>|\n\r\t]/g, "_").slice(0, 80);
  const date = localDay(detail.recording);
  return `${safe}_${date}`;
}

/** The prompt for ChatGPT and Claude: the title and the transcript with speaker names. */
export function aiPrompt(detail: RecordingDetail, lang: Lang): string {
  const o = dicts[lang].output;
  const title = detail.recording.title ?? o.fallbackTitle;
  return o.aiPromptHead(title) + transcriptMarkdown(detail, lang, { withSpeakers: true });
}

/** Copy via the webview clipboard. */
export async function copyText(text: string): Promise<void> {
  await navigator.clipboard.writeText(text);
}

export type AiProvider = "chatgpt" | "claude";

/** Keep meeting text out of AI chat URLs. */
export const AI_CHAT_URL: Record<AiProvider, string> = {
  chatgpt: "https://chatgpt.com/",
  claude: "https://claude.ai/new",
};

/**
 * Copy prompts to the clipboard before opening chat.
 *
 * Even short prompts in query parameters can leak meeting content.
 *
 * Avoid exposing text merely to save a paste.
 */
export async function openInAi(provider: AiProvider, prompt: string): Promise<void> {
  await copyText(prompt);
  await openUrl(AI_CHAT_URL[provider]);
}
