// How much each person spoke, above the transcript.
import { useMemo } from "react";
import { useI18n } from "@/i18n";
import { distinctColors, speakingTimes } from "@/lib/speakingTime";
import { SPEAKER_PALETTE, formatDuration, speakerName, type Segment, type Speaker } from "@/lib/types";

export function SpeakingShare({ segments, speakers }: { segments: Segment[]; speakers: Speaker[] }) {
  const { t, lang } = useI18n();
  const times = useMemo(() => speakingTimes(segments), [segments]);
  if (times.length < 2) return null;
  // Here the colour alone links a part of the bar to its name.
  const colors = distinctColors(times.map((x) => x.speakerId));
  const dot = (id: string) => ({ background: SPEAKER_PALETTE[colors.get(id)!].dot });
  return (
    <section aria-label={t.detail.speakingShare} title={t.detail.speakingShare} className="mb-5">
      <div aria-hidden="true" className="flex h-1.5 gap-0.5 overflow-hidden rounded-full">
        {times.map((x) => (
          <span key={x.speakerId} style={{ flexGrow: x.ms, flexBasis: 0, ...dot(x.speakerId) }} />
        ))}
      </div>
      <ul className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-[12px] text-sub">
        {times.map((x) => (
          <li key={x.speakerId} title={formatDuration(x.ms)} className="flex min-w-0 items-center gap-1.5">
            <span aria-hidden="true" className="h-2 w-2 shrink-0 rounded-full" style={dot(x.speakerId)} />
            <span className="max-w-[160px] truncate">{speakerName(x.speakerId, speakers, lang)}</span>
            <span className="text-muted tnum">{x.percent === 0 ? "<1" : x.percent}%</span>
          </li>
        ))}
      </ul>
    </section>
  );
}
