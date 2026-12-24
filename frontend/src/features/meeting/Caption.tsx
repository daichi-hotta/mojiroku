// One live caption. In a meeting the user's own voice is on the right and everyone else on the left
// (#472). A recording of one microphone has no sides (#473).
import type { ReactNode } from "react";
import { useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import type { CaptionTrack } from "@/lib/types";

export function Caption({
  track,
  previous,
  final,
  small = false,
  title,
  className,
  children,
}: {
  /** Undefined without sides. */
  track?: CaptionTrack;
  /** The track of the line above; undefined for the first line. */
  previous?: CaptionTrack;
  /** False while the text can still change. */
  final: boolean;
  small?: boolean;
  title?: string;
  className?: string;
  children: ReactNode;
}) {
  const { t } = useI18n();
  const color = final ? "text-speech" : "text-muted";
  if (!track) {
    return (
      <p title={title} className={cx("border-b border-line py-3 text-[14px] leading-[1.7]", color)}>
        {children}
      </p>
    );
  }
  const own = track === "mic";
  return (
    <div className={cx("flex", own ? "justify-end" : "justify-start", previous && (previous === track ? "mt-1" : "mt-4"))}>
      <p
        title={title}
        className={cx(
          "rounded-card px-3.5 py-2",
          small ? "text-[13px] leading-[1.6]" : "text-[14px] leading-[1.7]",
          own ? "rounded-br-tag bg-brand/16" : "rounded-bl-tag bg-hover",
          color,
          className,
        )}
      >
        <span className="sr-only">{own ? t.meeting.live.self : t.meeting.live.other}: </span>
        {children}
      </p>
    </div>
  );
}
