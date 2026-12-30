// Speaker chips in the details header.
import { useEffect, useRef, useState, type RefObject } from "react";
import { speakerChipStyle, speakerName, type Speaker } from "@/lib/types";
import {
  addSpeakerToLibrary,
  getParticipants,
  identifySpeakers,
  linkSpeaker,
  listSpeakerLibrary,
  mergeSpeakers,
  renameSpeaker,
  rejectSpeakerMatch,
  unlinkSpeaker,
  type LibrarySpeaker,
  type SpeakerMatchSuggestion,
} from "@/lib/tauri";
import { useApp } from "@/lib/app";
import { changedOnPage } from "@/lib/minutesFolder";
import { cx } from "@/lib/cx";
import { nameKey, namesake, personKey } from "@/lib/participants";
import { useUnsavedText } from "@/lib/unsavedText";
import { translateError, useI18n } from "@/i18n";
import { ConfirmDialog, Toggle } from "@/components/ui";
import { CheckIcon, PlayIcon } from "@/components/icons";

const VISIBLE = 4;

/** From here on a match counts as a similar voice. On average two people score 0.27 and one person 0.6 (ADR-0018). */
const SIMILAR_MIN = 0.5;

/** Dismiss on outside click or Escape. */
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
  disabled,
}: {
  sp: Speaker;
  speakers: Speaker[];
  onClick: () => void;
  pressed: boolean;
  disabled: boolean;
}) {
  const { lang } = useI18n();
  const name = speakerName(sp.id, speakers, lang);
  const unnamed = sp.display_name === null;
  const style = speakerChipStyle(sp.id);
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      aria-expanded={pressed}
      title={name}
      style={unnamed ? { color: style.color, borderColor: style.color } : style}
      className={cx(
        "inline-flex h-6 max-w-[140px] shrink-0 items-center rounded-md px-2 text-[12px] font-medium transition-opacity hover:opacity-80 disabled:cursor-not-allowed disabled:hover:opacity-100",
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
  onJoined,
  onListen,
  onNaming,
  locked = false,
}: {
  speakers: Speaker[];
  recordingId: string;
  /** Lock names during generation to keep minutes consistent. */
  locked?: boolean;
  /** Update the parent speaker list after renaming. */
  onRenamed: (speakerId: string, displayName: string | null) => void;
  /** All lines of `from` belong to `into` now, and `from` is gone. */
  onJoined: (from: string, into: string) => void;
  /** Play from this speaker's first turn if audio exists. */
  onListen?: (speakerId: string) => void;
  /** The field for a name, or the question after it, opened or closed. Keeps its identity. */
  onNaming?: (open: boolean) => void;
}) {
  const { toast } = useApp();
  const { t } = useI18n();
  const [naming, setNaming] = useState<string | null>(null);
  // The speaker just named and the other one with that name, while the user is asked about them (#606).
  const [twins, setTwins] = useState<{ from: string; into: string; name: string } | null>(null);
  const [joining, setJoining] = useState(false);
  const isNaming = naming !== null || twins !== null;
  useEffect(() => {
    if (!isNaming) return;
    onNaming?.(true);
    return () => onNaming?.(false);
  }, [isNaming, onNaming]);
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

  const onNamed = (speakerId: string, name: string | null) => {
    onRenamed(speakerId, name);
    const other = name === null ? null : namesake(speakers, speakerId, name);
    if (name !== null && other) setTwins({ from: speakerId, into: other.id, name });
  };
  const join = async () => {
    if (!twins) return;
    setJoining(true);
    try {
      await mergeSpeakers(recordingId, twins.from, twins.into);
      changedOnPage(recordingId);
      onJoined(twins.from, twins.into);
      // The field is still open when the name was saved and a step after it failed.
      setNaming(null);
    } catch (e) {
      toast(translateError(e, t), "error");
    }
    setJoining(false);
    setTwins(null);
  };

  return (
    <div ref={boxRef} className="relative flex min-w-0 items-center gap-1.5">
      {shown.map((sp) => (
        <Chip
          key={sp.id}
          sp={sp}
          speakers={speakers}
          pressed={naming === sp.id}
          disabled={locked}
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
                  disabled={locked}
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

      {target && !locked && (
        <NamePopover
          key={target.id}
          speaker={target}
          speakers={speakers}
          recordingId={recordingId}
          onDone={(name) => {
            onNamed(target.id, name);
            setNaming(null);
          }}
          onSaved={(name) => onNamed(target.id, name)}
          onListen={onListen ? () => onListen(target.id) : undefined}
        />
      )}

      <ConfirmDialog
        open={twins !== null}
        title={t.detail.speakerName.joinTitle(twins?.name ?? "")}
        confirmLabel={t.detail.speakerName.join}
        cancelLabel={t.detail.speakerName.keepBoth}
        busy={joining}
        onConfirm={() => void join()}
        onCancel={() => setTwins(null)}
      />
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

/** Rename one speaker. */
function NamePopover({
  speaker,
  speakers,
  recordingId,
  onDone,
  onSaved,
  onListen,
}: {
  speaker: Speaker;
  speakers: Speaker[];
  recordingId: string;
  /** Null restores the default label. */
  onDone: (displayName: string | null) => void;
  /** The name is saved, and a step after it failed. */
  onSaved: (displayName: string | null) => void;
  onListen?: () => void;
}) {
  const { toast } = useApp();
  const { t, lang } = useI18n();
  const copy = t.detail.speakerName;
  const [draft, setDraft] = useState(speaker.display_name ?? "");
  useUnsavedText(draft !== (speaker.display_name ?? ""));
  const [library, setLibrary] = useState<LibrarySpeaker[]>([]);
  const [participants, setParticipants] = useState<string[]>([]);
  const [suggestion, setSuggestion] = useState<SpeakerMatchSuggestion | null>(null);
  const [toLibrary, setToLibrary] = useState(true);
  const [busy, setBusy] = useState(false);
  // Wait for library links before allowing saves.
  const [lookup, setLookup] = useState<"loading" | "ready" | "failed">("loading");

  useEffect(() => {
    let active = true;
    Promise.all([identifySpeakers(recordingId), listSpeakerLibrary()])
      .then(([sug, lib]) => {
        if (!active) return;
        setSuggestion(sug.find((s) => s.speaker_id === speaker.id) ?? null);
        setLibrary(lib);
        setLookup("ready");
      })
      .catch(() => {
        if (active) setLookup("failed");
      });
    return () => {
      active = false;
    };
  }, [recordingId, speaker.id]);

  // Read on each opening, so names just added in the header show too. Without them it works as before.
  useEffect(() => {
    let active = true;
    getParticipants(recordingId)
      .then((names) => {
        if (active) setParticipants(names);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [recordingId]);

  const linkedId = suggestion?.linked_library_id ?? null;
  const linkedName = linkedId ? library.find((l) => l.id === linkedId)?.name : undefined;
  // Handle speakers without voiceprints.
  const hasVoiceprint = suggestion !== null && !suggestion.below_enroll_gate;
  // What saving this text does, typed or a participant's name clicked.
  const plan = (text: string) => {
    const name = text.trim() || null;
    // Track explicit edits separately from saving unchanged text.
    const edited = text.trim() !== (speaker.display_name ?? "").trim();
    // Detect renaming or clearing a linked name.
    const relinking = !!linkedId && edited && (!name || personKey(name) !== personKey(linkedName ?? ""));
    const canRegister = lookup === "ready" && hasVoiceprint && (!linkedId || relinking);
    // Check for a matching library name.
    // 「佐藤花子」 and 「佐藤 花子」 can both be there, so the name as typed comes first. Then the linked
    // person, and another one only when nobody else has that name.
    const people = name && lookup === "ready" ? library.filter((l) => personKey(l.name) === personKey(name)) : [];
    const same =
      people.find((l) => l.id === linkedId && nameKey(l.name) === nameKey(name ?? "")) ??
      people.find((l) => nameKey(l.name) === nameKey(name ?? "")) ??
      people.find((l) => l.id === linkedId) ??
      (people.length === 1 ? people[0] : undefined);
    return { name, edited, relinking, canRegister, same };
  };
  const { edited, canRegister, same } = plan(draft);
  const suggestedId = linkedId ? null : (suggestion?.top_library_id ?? null);
  const q = personKey(draft.trim());
  // Filter candidates by substring. Empty input shows everyone.
  const matches = (n: string) => !q || personKey(n).includes(q);
  const isSimilar = (suggestion?.confidence ?? 0) >= SIMILAR_MIN;
  const similar = library.filter((l) => isSimilar && l.id === suggestedId && matches(l.name));
  // Participants no speaker here is named after yet, each person once.
  const taken = new Set([...speakers.map((s) => s.display_name ?? ""), ...similar.map((l) => l.name)].map(personKey));
  const invited = participants.filter((n) => matches(n) && !taken.has(personKey(n)) && !!taken.add(personKey(n)));
  // A participant in the library is that person. Two people with one name stay two rows.
  const participantRows = invited.flatMap((n): { name: string; person: LibrarySpeaker | null }[] => {
    const people = library.filter((l) => personKey(l.name) === personKey(n));
    return people.length > 0 ? people.map((person) => ({ name: person.name, person })) : [{ name: n, person: null }];
  });
  const listed = new Set([...similar.map((l) => l.id), ...participantRows.map((r) => r.person?.id)]);
  const others = library
    .filter((l) => l.id !== linkedId && matches(l.name) && !listed.has(l.id))
    .sort((a, b) => Number(b.id === suggestedId) - Number(a.id === suggestedId));
  // At most five in all, in the order of the groups. The best match by voice always has a place.
  participantRows.sort((a, b) => Number(b.person?.id === suggestedId) - Number(a.person?.id === suggestedId));
  const weakMatch = others.length > 0 && others[0].id === suggestedId;
  const candidates: { group: string; name: string; person: LibrarySpeaker | null }[] = [
    ...similar.map((l) => ({ group: copy.similar, name: l.name, person: l })),
    ...participantRows.map((r) => ({ group: copy.participants, ...r })).slice(0, weakMatch ? 4 : 5),
    ...others.map((l) => ({ group: copy.fromLibrary, name: l.name, person: l })),
  ].slice(0, 5);
  const namesakes = (name: string) => library.filter((l) => personKey(l.name) === personKey(name)).length;
  // Reflect links inferred from the typed name in the switch. A click on a participant can register a name too.
  const showSwitch =
    ((edited || !speaker.display_name) && (canRegister || (lookup === "ready" && hasVoiceprint && !!same && same.id !== linkedId))) ||
    candidates.some((c) => !c.person && plan(c.name).canRegister);
  const groups = [copy.similar, copy.participants, copy.fromLibrary]
    .map((label) => ({ label, items: candidates.filter((c) => c.group === label) }))
    .filter((g) => g.items.length > 0);

  const rename = async (name: string | null) => {
    if (name === speaker.display_name) return;
    await renameSpeaker(recordingId, speaker.id, name);
    changedOnPage(recordingId);
  };

  // Link the selected library person and adopt their name.
  const pick = async (person: LibrarySpeaker) => {
    if (busy || lookup === "loading") return;
    setBusy(true);
    try {
      const confidence = person.id === suggestedId ? (suggestion?.confidence ?? 1) : 1;
      // Keep unreliable voiceprints out of the person's average.
      if (hasVoiceprint) await linkSpeaker(recordingId, speaker.id, person.id, confidence);
      // Allow unlinking even with an unreliable voiceprint.
      else if (linkedId && linkedId !== person.id) await unlinkSpeaker(recordingId, speaker.id);
      await rename(person.name);
      onDone(person.name);
    } catch (e) {
      toast(translateError(e, t), "error");
      setBusy(false);
    }
  };

  // Save the typed name and link matching library entries.
  const save = async (text = draft) => {
    if (busy || lookup === "loading") return;
    const { name, edited, relinking, canRegister, same } = plan(text);
    if (linkedId && !edited) {
      onDone(speaker.display_name ?? null);
      return;
    }
    // An unchanged name is linked or registered only when the switch is on screen, and never linked
    // to one of several people with it. Those have a row each.
    const useLibrary = toLibrary && (edited || (showSwitch && namesakes(name ?? "") < 2));
    if (same && same.id !== linkedId && useLibrary) {
      if (relinking) await unlinkSpeaker(recordingId, speaker.id).catch(() => undefined);
      return pick(same);
    }
    // A linked person can be written in another way here, as with a space between the names.
    const written = same && same.id !== linkedId ? same.name : name;
    setBusy(true);
    try {
      if (relinking) await unlinkSpeaker(recordingId, speaker.id);
      await rename(written);
      if (name && !same && useLibrary && canRegister) {
        try {
          const id = await addSpeakerToLibrary(name);
          await linkSpeaker(recordingId, speaker.id, id, 1);
        } catch (e) {
          onSaved(written);
          throw e;
        }
      }
      onDone(written);
    } catch (e) {
      toast(translateError(e, t), "error");
      setBusy(false);
    }
  };

  // The name came from the linked person (picked by hand, or named automatically from the
  // speaker library, #227). Rejecting the match removes both the link and the name.
  const namedByLink = !!linkedName && !!speaker.display_name && personKey(speaker.display_name) === personKey(linkedName);
  const unlink = async () => {
    if (busy) return;
    setBusy(true);
    try {
      if (namedByLink) {
        await rejectSpeakerMatch(recordingId, speaker.id);
        changedOnPage(recordingId);
        onDone(null);
        return;
      }
      await unlinkSpeaker(recordingId, speaker.id);
      setSuggestion((s) => (s ? { ...s, linked_library_id: null } : s));
    } catch (e) {
      toast(translateError(e, t), "error");
    }
    setBusy(false);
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
          disabled={busy || lookup === "loading"}
          aria-label={copy.save}
          title={copy.save}
          className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-brand text-on-brand transition-[filter] hover:brightness-110 disabled:opacity-50"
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
            disabled={busy}
            className="shrink-0 text-dim transition-colors hover:text-sub disabled:opacity-50"
          >
            {namedByLink ? copy.notThisPerson : copy.unlink}
          </button>
        </div>
      )}

      {groups.map((g) => (
        <div key={g.label} role="group" aria-label={g.label}>
          <div className="mt-2.5 px-0.5 text-[11px] font-medium text-muted">{g.label}</div>
          <ul className="mt-1 flex flex-col">
            {g.items.map((c) => (
              <li key={c.person?.id ?? c.name}>
                <button
                  type="button"
                  onClick={() => void (c.person ? pick(c.person) : save(c.name))}
                  disabled={busy || lookup === "loading"}
                  className="flex w-full items-center gap-2 rounded-ctl px-1.5 py-1.5 text-left text-[13px] text-ink transition-colors hover:bg-hover disabled:opacity-50"
                >
                  <span className="min-w-0 flex-1 truncate">{c.name}</span>
                  {c.person && namesakes(c.name) > 1 && (
                    <span className="shrink-0 text-[11px] text-dim">{t.speakers.recordingCount(c.person.identified_count)}</span>
                  )}
                  {c.person?.id === suggestedId && suggestion?.confidence != null && (
                    <span className="shrink-0 rounded bg-green/15 px-1.5 py-0.5 font-mono text-[11px] text-green tnum">
                      {Math.round(suggestion.confidence * 100)}%
                    </span>
                  )}
                </button>
              </li>
            ))}
          </ul>
        </div>
      ))}

      {lookup === "failed" && (
        <p role="alert" className="mt-2 px-0.5 text-[11px] text-amber">
          {copy.libraryFailed}
        </p>
      )}

      {showSwitch && (
        <div className="mt-2 flex items-center justify-between gap-2 border-t border-border-3 px-0.5 pt-2 text-[12px] text-sub">
          <span>{copy.saveToLibrary}</span>
          <Toggle checked={toLibrary} onChange={setToLibrary} label={copy.saveToLibrary} />
        </div>
      )}
    </div>
  );
}
