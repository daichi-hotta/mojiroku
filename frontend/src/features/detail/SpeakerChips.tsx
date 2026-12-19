// 詳細画面の見出しに並べる話者チップ（右の列をやめた代わり）。
// 名前の無い話者は点線のチップ。押すとその場で名前をつけられる（話者ライブラリからも選べる・ADR-0018）。
// 多いときは先頭 4 人と「+N」。+N を押すと全員の一覧が出る。
import { useEffect, useRef, useState, type RefObject } from "react";
import { speakerChipStyle, speakerName, type Speaker } from "@/lib/types";
import {
  addSpeakerToLibrary,
  identifySpeakers,
  linkSpeaker,
  listSpeakerLibrary,
  renameSpeaker,
  unlinkSpeaker,
  type LibrarySpeaker,
  type SpeakerMatchSuggestion,
} from "@/lib/tauri";
import { useApp } from "@/lib/app";
import { cx } from "@/lib/cx";
import { translateError, useI18n } from "@/i18n";
import { Toggle } from "@/components/ui";
import { CheckIcon, PlayIcon } from "@/components/icons";

const VISIBLE = 4;

/** 外側を押す・Esc で閉じる。 */
function useDismiss(open: boolean, ref: RefObject<HTMLElement | null>, close: () => void) {
  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open, ref, close]);
}

function Chip({
  sp,
  speakers,
  onClick,
  pressed,
}: {
  sp: Speaker;
  speakers: Speaker[];
  onClick: () => void;
  pressed: boolean;
}) {
  const { lang } = useI18n();
  const name = speakerName(sp.id, speakers, lang);
  const unnamed = sp.display_name === null;
  const style = speakerChipStyle(sp.id);
  return (
    <button
      type="button"
      onClick={onClick}
      aria-expanded={pressed}
      title={name}
      style={unnamed ? { color: style.color, borderColor: style.color } : style}
      className={cx(
        "inline-flex h-6 max-w-[140px] shrink-0 items-center rounded-md px-2 text-[12px] font-medium transition-opacity hover:opacity-80",
        unnamed ? "border border-dashed bg-transparent" : "border border-transparent",
      )}
    >
      <span className="truncate">{name}</span>
    </button>
  );
}

export function SpeakerChips({
  speakers,
  recordingId,
  onRenamed,
  onListen,
}: {
  speakers: Speaker[];
  recordingId: string;
  /** 表示名を変えたら親の detail.speakers を直す。 */
  onRenamed: (speakerId: string, displayName: string | null) => void;
  /** その話者の最初の発言から再生する（音声があるときだけ渡す）。 */
  onListen?: (speakerId: string) => void;
}) {
  const { t } = useI18n();
  const [naming, setNaming] = useState<string | null>(null);
  const [listOpen, setListOpen] = useState(false);
  const boxRef = useRef<HTMLDivElement>(null);
  const closeAll = () => {
    setNaming(null);
    setListOpen(false);
  };
  useDismiss(naming !== null || listOpen, boxRef, closeAll);

  const shown = speakers.slice(0, VISIBLE);
  const hidden = speakers.length - shown.length;
  const target = speakers.find((s) => s.id === naming) ?? null;

  return (
    <div ref={boxRef} className="relative flex min-w-0 items-center gap-1.5">
      {shown.map((sp) => (
        <Chip
          key={sp.id}
          sp={sp}
          speakers={speakers}
          pressed={naming === sp.id}
          onClick={() => {
            setListOpen(false);
            setNaming((cur) => (cur === sp.id ? null : sp.id));
          }}
        />
      ))}
      {hidden > 0 && (
        <button
          type="button"
          onClick={() => {
            setNaming(null);
            setListOpen((o) => !o);
          }}
          aria-expanded={listOpen}
          aria-label={t.detail.speakerName.more(hidden)}
          title={t.detail.speakerName.more(hidden)}
          className="inline-flex h-6 shrink-0 items-center rounded-full border border-border-2 bg-surface-2 px-2 text-[12px] text-sub transition-colors hover:bg-hover"
        >
          +{hidden}
        </button>
      )}

      {listOpen && (
        <div
          role="dialog"
          aria-label={t.detail.speakerName.all(speakers.length)}
          className="absolute left-0 top-8 z-30 w-[240px] rounded-card border border-border-3 bg-popover p-2 shadow-pop"
        >
          <div className="px-1.5 pb-1.5 text-[12px] font-semibold text-ink">
            {t.detail.speakerName.all(speakers.length)}
          </div>
          <ul className="flex max-h-[260px] flex-col gap-0.5 overflow-y-auto">
            {speakers.map((sp) => (
              <li key={sp.id}>
                <button
                  type="button"
                  onClick={() => {
                    setListOpen(false);
                    setNaming(sp.id);
                  }}
                  className="flex w-full items-center gap-2 rounded-ctl px-1.5 py-1.5 text-left text-[13px] text-ink transition-colors hover:bg-hover"
                >
                  <span
                    className="h-2 w-2 shrink-0 rounded-full"
                    style={{ background: speakerChipStyle(sp.id).color }}
                  />
                  <SpeakerLabel sp={sp} speakers={speakers} />
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}

      {target && (
        <NamePopover
          key={target.id}
          speaker={target}
          speakers={speakers}
          recordingId={recordingId}
          onDone={(name) => {
            onRenamed(target.id, name);
            setNaming(null);
          }}
          onListen={onListen ? () => onListen(target.id) : undefined}
        />
      )}
    </div>
  );
}

function SpeakerLabel({ sp, speakers }: { sp: Speaker; speakers: Speaker[] }) {
  const { t, lang } = useI18n();
  return (
    <>
      <span className="min-w-0 flex-1 truncate">{speakerName(sp.id, speakers, lang)}</span>
      {sp.display_name === null && (
        <span className="shrink-0 text-[11px] text-dim">{t.detail.speakerName.placeholder}…</span>
      )}
    </>
  );
}

/** 1 人の話者に名前をつける小さな画面。打った名前で保存するか、話者ライブラリの人を選ぶ。 */
function NamePopover({
  speaker,
  speakers,
  recordingId,
  onDone,
  onListen,
}: {
  speaker: Speaker;
  speakers: Speaker[];
  recordingId: string;
  /** 保存した表示名（null は既定のラベルへ戻した）。 */
  onDone: (displayName: string | null) => void;
  onListen?: () => void;
}) {
  const { toast } = useApp();
  const { t, lang } = useI18n();
  const copy = t.detail.speakerName;
  const [draft, setDraft] = useState(speaker.display_name ?? "");
  const [library, setLibrary] = useState<LibrarySpeaker[]>([]);
  const [suggestion, setSuggestion] = useState<SpeakerMatchSuggestion | null>(null);
  const [toLibrary, setToLibrary] = useState(true);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let active = true;
    Promise.all([identifySpeakers(recordingId), listSpeakerLibrary()])
      .then(([sug, lib]) => {
        if (!active) return;
        setSuggestion(sug.find((s) => s.speaker_id === speaker.id) ?? null);
        setLibrary(lib);
      })
      .catch(() => {
        /* ライブラリが読めなくても名前はつけられる */
      });
    return () => {
      active = false;
    };
  }, [recordingId, speaker.id]);

  const linkedId = suggestion?.linked_library_id ?? null;
  const linkedName = linkedId ? library.find((l) => l.id === linkedId)?.name : undefined;
  const suggestedId = linkedId ? null : (suggestion?.top_library_id ?? null);
  const q = draft.trim().toLowerCase();
  // 候補: 打った文字を含む人（何も打っていなければ全員）。声紋で近い人を先頭に。
  const candidates = library
    .filter((l) => l.id !== linkedId && (!q || l.name.toLowerCase().includes(q)))
    .sort((a, b) => (a.id === suggestedId ? -1 : b.id === suggestedId ? 1 : 0))
    .slice(0, 5);

  const rename = async (name: string | null) => {
    if (name === speaker.display_name) return;
    await renameSpeaker(recordingId, speaker.id, name);
  };

  // ライブラリの人を選ぶ: 対応づけて、その人の名前を表示名にする。
  const pick = async (person: LibrarySpeaker) => {
    if (busy) return;
    setBusy(true);
    try {
      const confidence = person.id === suggestedId ? (suggestion?.confidence ?? 1) : 1;
      await linkSpeaker(recordingId, speaker.id, person.id, confidence);
      await rename(person.name);
      onDone(person.name);
    } catch (e) {
      toast(translateError(e, t), "error");
      setBusy(false);
    }
  };

  // 打った名前で保存。ライブラリに同じ名前の人がいればその人とつなぐ。
  const save = async () => {
    if (busy) return;
    const name = draft.trim() || null;
    const same = name ? library.find((l) => l.name === name) : undefined;
    if (same) return pick(same);
    setBusy(true);
    try {
      await rename(name);
      if (name && toLibrary && !linkedId) {
        const id = await addSpeakerToLibrary(name);
        await linkSpeaker(recordingId, speaker.id, id, 1);
      }
      onDone(name);
    } catch (e) {
      toast(translateError(e, t), "error");
      setBusy(false);
    }
  };

  const unlink = async () => {
    try {
      await unlinkSpeaker(recordingId, speaker.id);
      setSuggestion((s) => (s ? { ...s, linked_library_id: null } : s));
    } catch (e) {
      toast(translateError(e, t), "error");
    }
  };

  const label = speakerName(speaker.id, speakers, lang);
  return (
    <div
      role="dialog"
      aria-label={copy.title(label)}
      className="absolute left-0 top-8 z-30 w-[280px] rounded-card border border-border-3 bg-popover p-2.5 shadow-pop"
    >
      <div className="flex items-center justify-between gap-2 px-0.5">
        <span className="truncate text-[12px] font-semibold text-ink">{copy.title(label)}</span>
        {onListen && (
          <button
            type="button"
            onClick={onListen}
            className="inline-flex h-6 shrink-0 items-center gap-1 rounded-full border border-border-2 px-2 text-[11px] text-sub transition-colors hover:bg-hover hover:text-ink"
          >
            <PlayIcon size={10} />
            {copy.listen}
          </button>
        )}
      </div>
      <div className="mt-2 flex items-center gap-1.5 rounded-ctl border border-brand bg-surface px-2 py-1 ring-2 ring-brand/25">
        <input
          autoFocus
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              void save();
            }
          }}
          placeholder={copy.placeholder}
          aria-label={copy.placeholder}
          style={{ outline: "none" }}
          className="min-w-0 flex-1 bg-transparent text-[13px] text-ink placeholder:text-dim"
        />
        <button
          type="button"
          onClick={() => void save()}
          disabled={busy}
          aria-label={copy.save}
          title={copy.save}
          className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-brand text-white transition-[filter] hover:brightness-110 disabled:opacity-50"
        >
          <CheckIcon size={13} />
        </button>
      </div>

      {linkedName && (
        <div className="mt-2 flex items-center gap-1.5 px-0.5 text-[11px] text-green-light">
          <CheckIcon size={11} className="shrink-0" />
          <span className="min-w-0 flex-1 truncate">{copy.linkedTo(linkedName)}</span>
          <button
            type="button"
            onClick={() => void unlink()}
            className="shrink-0 text-dim transition-colors hover:text-sub"
          >
            {copy.unlink}
          </button>
        </div>
      )}

      {candidates.length > 0 && (
        <>
          <div className="mt-2.5 px-0.5 text-[11px] font-medium text-muted">{copy.fromLibrary}</div>
          <ul className="mt-1 flex flex-col">
            {candidates.map((l) => (
              <li key={l.id}>
                <button
                  type="button"
                  onClick={() => void pick(l)}
                  disabled={busy}
                  className="flex w-full items-center gap-2 rounded-ctl px-1.5 py-1.5 text-left text-[13px] text-ink transition-colors hover:bg-hover disabled:opacity-50"
                >
                  <span className="min-w-0 flex-1 truncate">{l.name}</span>
                  {l.id === suggestedId && suggestion?.confidence != null && (
                    <span className="shrink-0 rounded bg-green/15 px-1.5 py-0.5 font-mono text-[11px] text-green tnum">
                      {Math.round(suggestion.confidence * 100)}%
                    </span>
                  )}
                </button>
              </li>
            ))}
          </ul>
        </>
      )}

      {!linkedId && (
        <div className="mt-2 flex items-center justify-between gap-2 border-t border-border-3 px-0.5 pt-2 text-[12px] text-sub">
          <span>{copy.saveToLibrary}</span>
          <Toggle checked={toLibrary} onChange={setToLibrary} label={copy.saveToLibrary} />
        </div>
      )}
    </div>
  );
}
