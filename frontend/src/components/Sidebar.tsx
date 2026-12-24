// Sidebar with navigation, recents, feedback and updates. Collapses from 236 to 64 px (#115). The
// active meeting link is the only way back.
import { useState } from "react";
import { useApp, type ViewKind } from "@/lib/app";
import { getSidebarCollapsed, setSidebarCollapsed } from "@/lib/prefs";
import { useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import { openFeedbackForm } from "@/lib/feedback";
import { formatDurationHuman, formatTimestamp, recordingState, recordingTitle, type RecordingRow } from "@/lib/types";
import { useElapsed } from "@/lib/useElapsed";
import { UpdateCard } from "@/features/update/UpdateBanner";
import {
  BrandMark,
  CalendarIcon,
  ChevronDownIcon,
  DictationIcon,
  MessageIcon,
  MicIcon,
  PlusIcon,
  SettingsIcon,
  UsersIcon,
  VideoIcon,
} from "./icons";

// Keep view keys static and translate labels at render time.
type NavView = Extract<ViewKind, "history" | "dictation" | "speakers" | "settings">;

interface NavItem {
  view: NavView;
  icon: (p: { size?: number; className?: string }) => React.ReactNode;
}

const NAV: NavItem[] = [
  // New recording already leads home (#115). Start meetings there and return via MeetingNavItem.
  { view: "history", icon: CalendarIcon },
  { view: "dictation", icon: DictationIcon },
  { view: "speakers", icon: UsersIcon },
  { view: "settings", icon: SettingsIcon },
];

export function Sidebar({
  recents,
  activeJobIds,
}: {
  recents: RecordingRow[];
  /** Show activity dots for pending or running jobs (ADR-0024). */
  activeJobIds?: Set<string>;
}) {
  const { route, navigate, meeting, meetingStarting, mic } = useApp();
  const { t, lang } = useI18n();
  const active = route.view;
  // Pin active capture and disable new recordings. App retains capture across views.
  const meetingRecording = meeting.status !== "idle";
  const busy = meetingRecording || !!mic;
  // Remember collapse preference to free space at 920 px.
  const [collapsed, setCollapsedState] = useState(getSidebarCollapsed);
  const toggleCollapsed = () => {
    setCollapsedState((c) => {
      setSidebarCollapsed(!c);
      return !c;
    });
  };

  return (
    <aside
      className={cx(
        "flex h-full shrink-0 flex-col border-r border-border bg-sidebar transition-[width]",
        collapsed ? "w-16" : "w-[236px]",
      )}
    >
      {/* Logo and collapse control */}
      <div className={cx("flex items-center gap-2.5 pb-3 pt-4", collapsed ? "flex-col px-2" : "px-4")}>
        <BrandMark size={28} className="rounded-ctl" />
        {!collapsed && (
          <span className="flex-1 text-[15px] font-bold tracking-tight text-ink">mojiroku</span>
        )}
        <button
          onClick={toggleCollapsed}
          aria-label={collapsed ? t.sidebar.expand : t.sidebar.collapse}
          title={collapsed ? t.sidebar.expand : t.sidebar.collapse}
          aria-expanded={!collapsed}
          className="rounded-tag p-1 text-muted transition-colors hover:bg-hover hover:text-ink"
        >
          <ChevronDownIcon size={15} className={collapsed ? "-rotate-90" : "rotate-90"} />
        </button>
      </div>

      {/* Use an outlined label to distinguish New from the collapsed logo. */}
      {collapsed && <div className="mx-3 mb-2.5 border-t border-line" />}
      <div className="px-3 pb-2">
        <button
          onClick={() => navigate({ view: "home" })}
          disabled={busy || meetingStarting}
          aria-label={t.sidebar.newRecording}
          title={collapsed ? t.sidebar.newRecording : undefined}
          className={cx(
            "flex w-full items-center justify-center rounded-btn transition-[filter,background-color] disabled:cursor-not-allowed disabled:opacity-40",
            collapsed
              ? "flex-col gap-0.5 border border-brand/40 bg-brand/12 pb-[5px] pt-1.5 text-brand-light hover:bg-brand/20 disabled:hover:bg-brand/12"
              : "bg-brand-gradient gap-2 py-2.5 text-[13px] font-medium text-on-brand hover:brightness-110 disabled:hover:brightness-100",
          )}
        >
          <PlusIcon size={16} />
          {collapsed ? (
            <span className="text-[11px] leading-none">{t.sidebar.newShort}</span>
          ) : (
            t.sidebar.newRecording
          )}
        </button>
      </div>

      {/* Navigation */}
      <nav className="flex flex-col gap-0.5 px-3 py-2">
        {meetingRecording && (
          <RecordingNavItem
            collapsed={collapsed}
            icon={<VideoIcon size={17} />}
            label={t.sidebar.meetingRecording}
            startedAt={meeting.startedAt}
            active={active === "meeting"}
            onClick={() => navigate({ view: "meeting" })}
          />
        )}
        {mic && (
          <RecordingNavItem
            collapsed={collapsed}
            icon={<MicIcon size={17} />}
            label={t.sidebar.micRecording}
            startedAt={mic.startedAt}
            stoppedAt={mic.stoppedAt ?? null}
            active={active === "recording"}
            onClick={() => navigate({ view: "recording" })}
          />
        )}
        {NAV.map((item) => {
          const Icon = item.icon;
          const isActive = active === item.view;
          return (
            <button
              key={item.view}
              onClick={() => navigate({ view: item.view })}
              aria-label={collapsed ? t.sidebar.nav[item.view] : undefined}
              title={collapsed ? t.sidebar.nav[item.view] : undefined}
              aria-current={isActive ? "page" : undefined}
              className={cx(
                "relative flex items-center gap-2.5 rounded-ctl px-2.5 py-2 text-[13px] transition-colors",
                collapsed && "justify-center",
                isActive
                  ? "bg-hover text-ink"
                  : "text-sub hover:bg-hover/60 hover:text-body",
              )}
            >
              <Icon size={17} className={isActive ? "text-brand-light" : undefined} />
              {!collapsed && <span className="flex-1 text-left">{t.sidebar.nav[item.view]}</span>}
            </button>
          );
        })}
      </nav>

      {/* Hide recents when collapsed. */}
      {collapsed ? <div className="flex-1" /> : (
      <div className="mt-1 flex min-h-0 flex-1 flex-col px-3">
        <div className="px-2.5 pb-1.5 pt-2 text-[11px] font-medium uppercase tracking-[0.08em] text-dim">
          {t.sidebar.recent}
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto">
          {recents.length === 0 ? (
            <div className="px-2.5 py-2 text-[12px] text-dim">{t.sidebar.recentEmpty}</div>
          ) : (
            recents.slice(0, 12).map(({ recording: r, ...row }) => (
              <button
                key={r.id}
                onClick={() => navigate({ view: "detail", id: r.id })}
                  className={cx(
                  "flex w-full flex-col rounded-ctl px-2.5 py-1.5 text-left transition-colors hover:bg-hover/60",
                  route.view === "detail" && route.id === r.id && "bg-hover",
                  )}
              >
                <span className="flex items-center gap-1.5">
                  <span className="truncate text-[13px] text-body">
                    {recordingTitle(r, lang)}
                  </span>
                  {activeJobIds?.has(r.id) ? (
                    <span
                      className="h-1.5 w-1.5 shrink-0 animate-mjpulse rounded-full bg-brand-light"
                      title={t.job.processing}
                    />
                  ) : recordingState({ recording: r, ...row }) === "failed" ? (
                    // Persist failures across restarts (#109).
                    <span
                      role="img"
                      aria-label={t.history.state.failed}
                      title={t.history.state.failed}
                      className="h-1.5 w-1.5 shrink-0 rounded-full bg-red-light"
                    />
                  ) : null}
                </span>
                <span className="font-mono text-[11px] text-dim tnum">
                  {formatDurationHuman(r.duration_ms, lang)}
                </span>
              </button>
            ))
          )}
        </div>
      </div>

      )}

      {/* Feedback opens externally and stays available while recording. */}
      <div className="px-3 pb-3 pt-2">
        <button
          onClick={() => void openFeedbackForm().catch(() => {})}
          aria-label={collapsed ? t.sidebar.sendFeedback : undefined}
          title={collapsed ? t.sidebar.sendFeedback : undefined}
          className={cx(
            "flex w-full items-center gap-2.5 rounded-ctl px-2.5 py-2 text-[13px] text-sub transition-colors hover:bg-hover/60 hover:text-body",
            collapsed && "justify-center",
          )}
        >
          <MessageIcon size={16} />
          {!collapsed && <span className="flex-1 text-left">{t.sidebar.sendFeedback}</span>}
        </button>
      </div>

      {/* Show available updates here so banners never obscure titles. */}
      <UpdateCard collapsed={collapsed} recording={busy} />
    </aside>
  );
}

/** Red link back to active capture with elapsed time. */
function RecordingNavItem({
  collapsed,
  icon,
  label,
  startedAt,
  stoppedAt = null,
  active,
  onClick,
}: {
  collapsed: boolean;
  icon: React.ReactNode;
  label: string;
  startedAt: number | null;
  stoppedAt?: number | null;
  active: boolean;
  onClick: () => void;
}) {
  const { t } = useI18n();
  const elapsed = formatTimestamp(useElapsed(startedAt, stoppedAt) * 1000);
  return (
    <button
      onClick={onClick}
      aria-current={active ? "page" : undefined}
      aria-label={collapsed ? `${label} ${elapsed}` : undefined}
      title={collapsed ? label : undefined}
      className={cx(
        "relative mb-1 flex items-center rounded-ctl border border-border-3 bg-hover text-ink transition-colors hover:bg-selected",
        collapsed ? "flex-col gap-0.5 px-1 py-1.5" : "gap-2.5 px-2.5 py-2 text-[13px]",
      )}
    >
      {icon}
      {collapsed ? (
        <>
          <span className="font-mono text-[11px] leading-none text-muted tnum">{elapsed}</span>
          <span className="absolute right-1 top-1 h-1.5 w-1.5 animate-mjpulse rounded-full bg-live" />
        </>
      ) : (
        <>
          <span className="flex-1 text-left">{label}</span>
          <span className="font-mono text-[12px] text-muted tnum">{elapsed}</span>
          <span
            className="h-2 w-2 animate-mjpulse rounded-full bg-live ring-[3px] ring-live/20"
            title={t.sidebar.recordingDot}
          />
        </>
      )}
    </button>
  );
}
