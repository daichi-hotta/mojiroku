// One live caption: the user's own voice on the right, everyone else on the left (#472).
import type { ReactNode } from "react";
import { useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import type { CaptionTrack } from "@/lib/types";

export function CaptionBubble({
  track = "system",
  previous,
  final,
  small = false,
  title,
  className,
  children,
}: {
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
  const own = track === "mic";
  return (
    <div className={cx("flex", own ? "justify-end" : "justify-start", previous && (previous === track ? "mt-1" : "mt-4"))}>
      <p
        title={title}
        className={cx(
          "rounded-card px-3.5 py-2",
          small ? "text-[13px] leading-[1.6]" : "text-[14px] leading-[1.7]",
          own ? "rounded-br-tag bg-brand/16" : "rounded-bl-tag bg-hover",
          final ? "text-speech" : "text-muted",
          className,
        )}
      >
        <span className="sr-only">{own ? t.meeting.live.self : t.meeting.live.other}: </span>
        {children}
      </p>
    </div>
  );
}
