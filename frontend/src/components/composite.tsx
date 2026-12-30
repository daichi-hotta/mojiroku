// Shared composite components.
import { memo, useEffect, useRef, useState, type ReactNode } from "react";
import { useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import { placesOf } from "@/lib/find";
import {
  formatTimestamp,
  speakerChipStyle,
  speakerName,
  type RecordingState,
  type Segment,
  type SourceType,
  type Speaker,
} from "@/lib/types";
import { CheckIcon, FileAudioIcon, MicIcon, PencilIcon, SpeakerIcon, UsersIcon, VideoIcon } from "./icons";
import { Button, IconButton, Spinner } from "./ui";

// Input meter (#113)
/**
 * Show levels from 0 to 1 in green, yellow and red. Null means inactive.
 */
export function LevelMeter({
  value,
  segments = 24,
  height = 10,
  label,
  className,
}: {
  value: number | null;
  segments?: number;
  height?: number;
  label: string;
  className?: string;
}) {
  const lit = Math.round((value ?? 0) * segments);
  return (
    <div
      role="meter"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round((value ?? 0) * 100)}
      className={cx("flex items-center gap-[2px]", className)}
      style={{ height }}
    >
      {Array.from({ length: segments }, (_, i) => {
        const on = i < lit;
        const zone = i / segments;
        return (
          <span
            key={i}
            className={cx(
              "h-full flex-1 rounded-xs",
              !on ? "bg-border-2" : zone > 0.9 ? "bg-red-light" : zone > 0.75 ? "bg-amber" : "bg-green",
            )}
          />
        );
      })}
    </div>
  );
}

// Recording kind and state (#109)
export function SourceIcon({ type, size = 14 }: { type: SourceType; size?: number }) {
  const { t } = useI18n();
  const label = t.format.sourceKind[type];
  const Icon = type === "live" ? VideoIcon : type === "system" ? SpeakerIcon : type === "mic" ? MicIcon : FileAudioIcon;
  return (
    <span role="img" aria-label={label} title={label} className="inline-flex shrink-0 text-muted">
      <Icon size={size} />
    </span>
  );
}

const STATE_TONE: Record<RecordingState, string> = {
  processing: "bg-selected text-ink",
  failed: "bg-red/13 text-red-light",
  untranscribed: "bg-hover text-sub",
  noSpeech: "bg-hover text-sub",
  summarized: "bg-green/13 text-green",
  transcribed: "",
};

/** Omit the default transcribed badge. */
export function RecordingStateBadge({ state }: { state: RecordingState }) {
  const { t } = useI18n();
  if (state === "transcribed") return null;
  return (
    <span
      className={cx(
        "inline-flex shrink-0 items-center gap-1 rounded-tag px-1.5 py-0.5 text-[11px] font-medium",
        STATE_TONE[state],
      )}
    >
      {state === "processing" && <Spinner size={10} />}
      {t.history.state[state]}
    </span>
  );
}

// Speaker chips and dots
export function SpeakerChip({
  id,
  name,
  onClick,
  title,
  block,
}: {
  /** Neutral color for unknown speakers. */
  id: string | null;
  name: string;
  onClick?: () => void;
  title?: string;
  /** Truncate names to fit narrow panes. */
  block?: boolean;
}) {
  const Tag = onClick ? "button" : "span";
  return (
    <Tag
      onClick={onClick}
      title={title}
      style={speakerChipStyle(id)}
      className={cx(
        "inline-flex items-center rounded-md px-1.5 py-0.5 text-[11px] font-medium",
        block ? "max-w-full" : "shrink-0",
        onClick && "transition-opacity hover:opacity-80",
      )}
    >
      <span className={cx(block && "min-w-0 truncate")}>{name}</span>
    </Tag>
  );
}

/** Highlight case-insensitive matches (#111). */
export function markMatches(text: string, query: string): ReactNode {
  const out: ReactNode[] = [];
  let from = 0;
  for (const [at, end] of placesOf(text, query)) {
    if (at > from) out.push(text.slice(from, at));
    out.push(
      <mark key={at} className="rounded-sm bg-amber/30 px-px text-ink">
        {text.slice(at, end)}
      </mark>,
    );
    from = end;
  }
  if (from < text.length) out.push(text.slice(from));
  return out;
}

// Speech bubbles of a meeting: the user's own voice right, everyone else left (#472).
export const bubbleClass = (own: boolean) =>
  cx("rounded-card px-3.5 py-2", own ? "rounded-br-tag bg-brand/16" : "rounded-bl-tag bg-hover");

/** One saved bubble with its time and actions beside it. The live screen uses only `bubbleClass`. */
export function SpeechBubble({
  own,
  header,
  aside,
  wide = false,
  className,
  children,
}: {
  own: boolean;
  /** Above the bubble, e.g. the speaker. */
  header?: ReactNode;
  aside?: ReactNode;
  /** Take the full bubble width, whatever the text. */
  wide?: boolean;
  className?: string;
  children: ReactNode;
}) {
  return (
    <div className={cx("flex flex-col gap-1", own ? "items-end" : "items-start")}>
      {header}
      <div className={cx("flex w-full items-start gap-1.5", own && "flex-row-reverse")}>
        <div
          className={cx(
            "min-w-0 text-[14px] leading-[1.7] transition-colors",
            wide ? "w-[78%]" : "max-w-[78%]",
            bubbleClass(own),
            className,
          )}
        >
          {children}
        </div>
        {aside}
      </div>
    </div>
  );
}

/** The speaker of the user's own microphone in a meeting; `SELF_SPEAKER_ID` in the core. */
const SELF_SPEAKER_ID = "self";

// Speaker-labeled transcript
export function TranscriptList({
  segments,
  sides = false,
  speakers,
  showTimestamps = true,
  translate,
  onSpeakerClick,
  activeIdx,
  onSeek,
  query = "",
  currentMatchIdx = null,
  edit,
  below,
  pick,
  className,
}: {
  segments: Segment[];
  /**
   * Show a meeting as bubbles, the user's own voice on the right. Without any known speaker, as when
   * only the microphone had sound, nobody can tell the sides and the rows stay plain.
   */
  sides?: boolean;
  speakers?: Speaker[];
  showTimestamps?: boolean;
  /** Preview translations below their source segments. */
  translate?: (seg: Segment) => string | null;
  /**
   * Enable per-turn speaker corrections (#19).
   *
   * When provided, add clickable question marks for unknown speakers to align text.
   */
  onSpeakerClick?: (seg: Segment) => void;
  /** Highlight the playing segment by index (#110). */
  activeIdx?: number | null;
  /** Optional seek on timestamp click (#110). */
  onSeek?: (seg: Segment) => void;
  /** Transcript search highlights (#111). */
  query?: string;
  /** Current search result by segment index. */
  currentMatchIdx?: number | null;
  /**
   * Edit one row at a time (#308). onEdit(null) closes it. The parent preserves drafts and save state across tabs. Explain disabled edits with lockedTitle (#320).
   */
  edit?: {
    idx: number | null;
    draft: string;
    saving: boolean;
    lockedTitle: string;
    onEdit: (seg: Segment | null) => void;
    onDraft: (text: string) => void;
    onSave: (seg: Segment, text: string) => Promise<void>;
  };
  /** Shown under one line while it is not edited (#625). */
  below?: { idx: number; content: ReactNode };
  /** Choose lines instead of anything else (ADR-0095). A click on the time still plays. */
  pick?: { chosen: ReadonlySet<number>; onPick: (seg: Segment) => void };
  className?: string;
}) {
  const bubbles = sides && segments.some((seg) => seg.speaker_id);
  return (
    // The buttons that lie over the lines must not lie over the bars of the page.
    <ol className={cx(!bubbles && "divide-y divide-line", pick && "isolate", className)}>
      {segments.map((seg, i) => (
        <TranscriptRow
          key={seg.idx}
          seg={seg}
          sides={bubbles}
          // Two unknown speakers in a row can be two people.
          sameSpeaker={i > 0 && seg.speaker_id !== null && segments[i - 1].speaker_id === seg.speaker_id}
          speakers={speakers}
          showTimestamps={showTimestamps}
          translated={translate?.(seg) ?? null}
          onSpeakerClick={onSpeakerClick}
          onSeek={onSeek}
          active={activeIdx === seg.idx}
          query={query}
          currentMatch={currentMatchIdx === seg.idx}
          // Pass only to the active row to avoid rerendering others per keystroke.
          editor={edit?.idx === seg.idx ? edit : undefined}
          editLockedTitle={edit && edit.idx !== null ? edit.lockedTitle : undefined}
          onEdit={edit?.onEdit}
          below={below?.idx === seg.idx ? below.content : undefined}
          onPick={pick?.onPick}
          picked={pick?.chosen.has(seg.idx) ?? false}
        />
      ))}
    </ol>
  );
}

/**
 * Enter saves and Escape cancels outside IME composition (#308). WebKit also emits Enter with keyCode 229 after composition ends.
 */
export const editorKey = (e: { key: string; isComposing: boolean; keyCode: number }) =>
  e.isComposing || e.keyCode === 229 ? null : e.key === "Enter" ? "save" : e.key === "Escape" ? "cancel" : null;

function LineEditor({
  seg,
  draft,
  saving,
  onDraft,
  onSave,
  onCancel,
}: {
  seg: Segment;
  draft: string;
  saving: boolean;
  onDraft: (text: string) => void;
  onSave: (seg: Segment, text: string) => Promise<void>;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const canSave = !!draft.trim() && !saving;
  const save = () => {
    if (canSave) void onSave(seg, draft);
  };
  return (
    <div className="flex flex-col gap-2">
      <textarea
        autoFocus
        value={draft}
        onChange={(e) => onDraft(e.target.value)}
        onKeyDown={(e) => {
          const key = editorKey({ key: e.key, isComposing: e.nativeEvent.isComposing, keyCode: e.keyCode });
          if (key) e.preventDefault();
          // Prevent cancellation while saving so canceled text cannot reappear (#320).
          if (key === "cancel") {
            if (!saving) onCancel();
          } else if (key === "save") void save();
        }}
        aria-label={t.composite.editLine}
        rows={2}
        className="w-full resize-y rounded-ctl border border-border-2 bg-surface-2 px-2 py-1 text-[15px] text-ink"
      />
      <div className="flex gap-2">
        <Button size="sm" variant="primary" disabled={!canSave} onClick={() => void save()}>
          {t.common.save}
        </Button>
        <Button size="sm" variant="ghost" disabled={saving} onClick={onCancel}>
          {t.common.cancel}
        </Button>
      </div>
    </div>
  );
}

// Memoize rows so only the previously and currently highlighted rows rerender during playback.
const TranscriptRow = memo(function TranscriptRow({
  seg,
  sides,
  sameSpeaker,
  speakers,
  showTimestamps,
  translated: ja,
  onSpeakerClick,
  onSeek,
  active,
  query,
  currentMatch,
  editor,
  editLockedTitle,
  onEdit,
  below,
  onPick,
  picked,
}: {
  seg: Segment;
  sides: boolean;
  /** The line above is from the same speaker. */
  sameSpeaker: boolean;
  speakers?: Speaker[];
  showTimestamps: boolean;
  translated: string | null;
  onSpeakerClick?: (seg: Segment) => void;
  onSeek?: (seg: Segment) => void;
  active: boolean;
  query: string;
  currentMatch: boolean;
  editor?: {
    draft: string;
    saving: boolean;
    onDraft: (text: string) => void;
    onSave: (seg: Segment, text: string) => Promise<void>;
  };
  editLockedTitle?: string;
  onEdit?: (seg: Segment | null) => void;
  below?: ReactNode;
  onPick?: (seg: Segment) => void;
  picked: boolean;
}) {
  const { t, lang } = useI18n();
  const own = seg.speaker_id === SELF_SPEAKER_ID;
  const name = seg.speaker_id ? speakerName(seg.speaker_id, speakers, lang) : t.composite.speakerUnknown;
  const time =
    showTimestamps &&
    (onSeek ? (
      <button
        data-seek
        onClick={() => onSeek(seg)}
        title={t.composite.playFromHere}
        aria-label={`${t.composite.playFromHere} ${formatTimestamp(seg.start_ms)}`}
        className={cx(
          "h-fit shrink-0 rounded-tag px-1 font-mono text-[11px] tnum transition-colors hover:bg-hover hover:text-brand-light",
          onPick && "relative z-20",
          sides ? "py-1" : "pt-1",
          active ? "text-brand-light" : "text-dim",
        )}
      >
        {formatTimestamp(seg.start_ms)}
      </button>
    ) : (
      <span className={cx("shrink-0 font-mono text-[11px] text-dim tnum", sides ? "px-1 py-1" : "pt-1")}>
        {formatTimestamp(seg.start_ms)}
      </span>
    ));
  // In bubbles a missing name would read as the speaker above.
  const chip = (seg.speaker_id || onSpeakerClick || sides) && (
    <span data-speaker className={cx("shrink-0", !sides && "self-start")}>
      <SpeakerChip
        id={seg.speaker_id}
        name={name}
        onClick={onSpeakerClick ? () => onSpeakerClick(seg) : undefined}
        title={onSpeakerClick ? t.composite.clickToFixSpeaker : undefined}
      />
    </span>
  );
  const body = (
    <>
      {editor && onEdit ? (
        <LineEditor
          seg={seg}
          draft={editor.draft}
          saving={editor.saving}
          onDraft={editor.onDraft}
          onSave={editor.onSave}
          onCancel={() => onEdit(null)}
        />
      ) : (
        <p className="text-speech break-words">{markMatches(seg.text, query)}</p>
      )}
      {ja && (
        <p className="mt-1 flex gap-1.5 text-[13px] text-sub">
          <span className="mt-px h-fit shrink-0 rounded bg-cyan/13 px-1 text-[11px] font-medium text-cyan">
            {t.composite.translated}
          </span>
          <span>{ja}</span>
        </p>
      )}
    </>
  );
  // Over the whole line, so that any place of it can be clicked.
  const picker = onPick && (
    <button
      aria-pressed={picked}
      aria-label={`${t.passage.pick} ${formatTimestamp(seg.start_ms)} ${seg.text}`}
      onClick={() => onPick(seg)}
      className={cx("absolute -inset-x-1 inset-y-0 z-10 rounded-ctl transition-colors", picked ? "bg-red/13" : "hover:bg-hover/50")}
    />
  );
  // Shown on hover and focus.
  const action = "h-6 w-6 shrink-0 self-start opacity-0 group-focus-within:opacity-100 group-hover:opacity-100";
  const pencil = onEdit && !editor && (
    <IconButton
      label={t.composite.editLine}
      // Lock other rows during edits and saves to protect drafts (#320).
      disabled={editLockedTitle !== undefined}
      title={editLockedTitle}
      onClick={() => onEdit(seg)}
      className={action}
    >
      <PencilIcon size={13} />
    </IconButton>
  );
  if (sides) {
    return (
      <li
        data-seg-idx={seg.idx}
        aria-current={active ? "true" : undefined}
        className={cx("group", onPick && "relative", sameSpeaker ? "mt-1" : "mt-4 first:mt-0")}
      >
        {picker}
        <SpeechBubble
          own={own}
          // Name a speaker once for consecutive lines.
          header={sameSpeaker ? <span className="sr-only">{name}</span> : chip}
          wide={!!editor}
          className={cx(active && "ring-2 ring-brand/60", currentMatch && "outline outline-2 outline-amber/60")}
          aside={
            <span className={cx("flex shrink-0 items-center gap-0.5 pt-1", own && "flex-row-reverse")}>
              {time}
              {sameSpeaker && onSpeakerClick && (
                <IconButton
                  data-speaker
                  label={t.composite.clickToFixSpeaker}
                  onClick={() => onSpeakerClick(seg)}
                  className={action}
                >
                  <UsersIcon size={13} />
                </IconButton>
              )}
              {pencil}
            </span>
          }
        >
          {body}
        </SpeechBubble>
        {below && !editor && <div className={cx("flex", own && "justify-end")}>{below}</div>}
      </li>
    );
  }
  return (
    <li
      data-seg-idx={seg.idx}
      aria-current={active ? "true" : undefined}
      className={cx(
        "group flex gap-3 rounded-ctl px-1 py-2.5 text-[15px] leading-relaxed transition-colors",
        onPick && "relative",
        active && "bg-brand/10",
        currentMatch && "outline outline-2 outline-amber/60",
      )}
    >
      {picker}
      {time}
      {chip}
      <div className={cx("min-w-0", onEdit && "flex-1")}>
        {body}
        {!editor && below}
      </div>
      {pencil}
    </li>
  );
});

// Live waveform (mjbar)
/**
 * Append currentColor bars from the right at fixed intervals so steady input keeps moving.
 */
export function LevelWave({
  value,
  label,
  bars = 22,
  maxHeight = 24,
  className,
}: {
  value: number;
  label: string;
  bars?: number;
  /** Maximum bar height in pixels. */
  maxHeight?: number;
  className?: string;
}) {
  const [heights, setHeights] = useState<number[]>(() => Array(bars).fill(0));
  const last = useRef(value);
  last.current = value;
  useEffect(() => {
    const id = window.setInterval(() => setHeights((b) => [...b.slice(1), last.current]), 120);
    return () => clearInterval(id);
  }, []);
  const thin = maxHeight < 20;
  return (
    <span
      role="meter"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(value * 100)}
      className={cx("flex items-center", thin ? "gap-[2px]" : "gap-[3px]", className)}
      style={{ height: maxHeight + 4 }}
    >
      {heights.map((v, i) =>
        v < 0.03 ? (
          <span key={i} aria-hidden="true" className={cx("rounded-full bg-border-3", thin ? "h-[3px] w-[3px]" : "h-1 w-1")} />
        ) : (
          <span
            key={i}
            aria-hidden="true"
            className={cx("rounded-sm bg-current", thin ? "w-[3px]" : "w-1")}
            style={{ height: 3 + Math.round(v * maxHeight) }}
          />
        ),
      )}
    </span>
  );
}

export function Waveform({
  active = true,
  bars = 48,
  height = 40,
  className,
}: {
  active?: boolean;
  bars?: number;
  height?: number;
  className?: string;
}) {
  return (
    <div
      className={cx("flex items-center justify-center gap-[3px]", className)}
      style={{ height }}
    >
      {Array.from({ length: bars }).map((_, i) => {
        const base = 0.2 + ((i * 37) % 100) / 140; // Pseudorandom baseline height.
        return (
          <span
            key={i}
            className="w-[3px] rounded-full"
            style={{
              height: height * (active ? 1 : base * 0.6),
              transformOrigin: "center",
              background: i % 2 === 0 ? "var(--color-brand-light)" : "var(--color-cyan)",
              animation: active
                ? `mjbar ${0.8 + (i % 5) * 0.16}s ease-in-out ${(i % 7) * 0.05}s infinite`
                : "none",
              transform: active ? undefined : `scaleY(${base})`,
            }}
          />
        );
      })}
    </div>
  );
}

// Processing pipeline
export type PipeState = "done" | "active" | "pending";
export interface PipeStep {
  key: string;
  label: string;
  state: PipeState;
}

export function Pipeline({ steps }: { steps: PipeStep[] }) {
  return (
    <ol className="flex flex-col gap-1.5">
      {steps.map((s) => (
        <li
          key={s.key}
          className={cx(
            "flex items-center gap-3 rounded-ctl border px-3 py-2.5 text-[13px]",
            s.state === "active"
              ? "border-brand/50 bg-selected text-ink ring-[3px] ring-brand/12"
              : s.state === "done"
                ? "border-border bg-surface-2 text-sub"
                : "border-border bg-surface-2 text-dim",
          )}
        >
          <span className="flex h-5 w-5 shrink-0 items-center justify-center">
            {s.state === "done" ? (
              <span className="flex h-5 w-5 items-center justify-center rounded-full bg-green/16 text-green">
                <CheckIcon size={13} />
              </span>
            ) : s.state === "active" ? (
              <Spinner size={16} />
            ) : (
              <span className="h-2.5 w-2.5 rounded-full border border-border-3" />
            )}
          </span>
          <span>{s.label}</span>
        </li>
      ))}
    </ol>
  );
}

// Benefits (local, free, private)
export function ValueProps({ className }: { className?: string }) {
  const { t } = useI18n();
  const items = [
    { ...t.composite.valueProps.local, tone: "text-green" },
    { ...t.composite.valueProps.free, tone: "text-brand-lighter" },
    { ...t.composite.valueProps.speakers, tone: "text-cyan" },
  ];
  return (
    <div className={cx("grid grid-cols-3 gap-3", className)}>
      {items.map((it) => (
        <div key={it.title} className="rounded-card border border-border bg-surface-2 px-4 py-3">
          <div className={cx("text-[13px] font-bold", it.tone)}>{it.title}</div>
          <div className="mt-1 text-[12px] leading-relaxed text-muted">{it.body}</div>
        </div>
      ))}
    </div>
  );
}

// Empty state
export function EmptyState({
  icon,
  title,
  hint,
}: {
  icon?: ReactNode;
  title: string;
  hint?: string;
}) {
  return (
    <div className="flex flex-col items-center justify-center gap-3 rounded-card border border-dashed border-border-2 px-6 py-16 text-center">
      {icon && <div className="text-dim">{icon}</div>}
      <div className="text-[14px] text-sub">{title}</div>
      {hint && <div className="max-w-sm text-[12px] text-muted">{hint}</div>}
    </div>
  );
}

/** Blinks while sound is recorded. */
export function RecordingDot({ paused, title }: { paused: boolean; title?: string }) {
  return (
    <span
      title={title}
      className={cx("h-2 w-2 rounded-full ring-[3px]", paused ? "bg-amber ring-amber/20" : "animate-mjpulse bg-live ring-live/20")}
    />
  );
}
