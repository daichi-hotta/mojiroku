// The prompt at the start of a calendar meeting (ADR-0026, #471) or of a call that is not in the
// calendar (ADR-0081).
import { useState } from "react";
import { useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import type { StartingMeeting } from "@/lib/types";
import { Button } from "@/components/ui";
import { MicIcon, VideoIcon } from "@/components/icons";

/** The two ways to record a meeting. */
export type MeetingKind = "online" | "in_person";
const KINDS: MeetingKind[] = ["online", "in_person"];

/**
 * Mirrors the scheduled notification. The kind of the event is selected at first, and nothing is
 * recorded without a click. Render it with the event's id as its key, so that the next event starts
 * with its own kind.
 */
export function MeetingStartPrompt({
  meeting,
  busy,
  onRecord,
  onSilence,
  onDismiss,
}: {
  meeting: StartingMeeting;
  busy: boolean;
  onRecord: (kind: MeetingKind) => void;
  onSilence: () => void;
  onDismiss: () => void;
}) {
  const { t } = useI18n();
  const copy = t.app.meetingStartPrompt;
  const [kind, setKind] = useState<MeetingKind>(meeting.kind === "in_person" ? "in_person" : "online");
  const heading = meeting.app ? copy.callHeading : copy.heading;
  const about = meeting.app ?? meeting.title;
  const KindIcon = kind === "online" ? VideoIcon : MicIcon;
  return (
    <section
      aria-label={heading}
      className="fixed bottom-5 right-5 z-[58] w-[340px] max-w-[calc(100vw-2.5rem)] rounded-win border border-border-3 bg-surface p-4 shadow-pop"
    >
      <div className="flex items-start gap-3">
        <span className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-brand/15 text-brand-light">
          <KindIcon size={16} />
        </span>
        <div className="min-w-0">
          <p className="text-[13px] font-semibold text-ink">{heading}</p>
          <p className="mt-0.5 truncate text-[13px] text-body" title={about}>{about}</p>
        </div>
      </div>
      {/* A call is always online. */}
      {!meeting.app && (
        <div role="radiogroup" aria-label={copy.kind} className="mt-3.5 flex rounded-full bg-hover p-0.5">
          {KINDS.map((k) => (
            <button
              key={k}
              role="radio"
              aria-checked={kind === k}
              disabled={busy}
              onClick={() => setKind(k)}
              className={cx(
                "flex h-8 flex-1 items-center justify-center gap-1.5 rounded-full border text-[12px] transition-colors",
                kind === k ? "border-border-3 bg-surface font-semibold text-ink" : "border-transparent text-sub hover:text-ink",
              )}
            >
              {k === "online" ? <VideoIcon size={13} /> : <MicIcon size={13} />}
              {copy.kinds[k].name}
            </button>
          ))}
        </div>
      )}
      <p className="mt-2 text-[12px] text-muted">{copy.kinds[kind].records}</p>
      <div className="mt-3.5 flex justify-end gap-2">
        <Button size="sm" disabled={busy} onClick={onDismiss}>{copy.dismiss}</Button>
        <Button size="sm" variant="primary" disabled={busy} onClick={() => onRecord(kind)}>{copy.record}</Button>
      </div>
      {/* One event cannot come back, so there is nothing to silence. */}
      {meeting.series && (
        <div className="mt-3 border-t border-line pt-3">
          <button
            disabled={busy}
            onClick={onSilence}
            className="text-[12px] text-muted underline underline-offset-[3px] hover:text-ink disabled:opacity-45"
          >
            {copy.silence}
          </button>
        </div>
      )}
    </section>
  );
}
