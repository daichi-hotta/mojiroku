// A drawing of System Settings in macOS 27.3, as far as one sees it while allowing mojiroku. It shows
// what to click and imitates nothing else, so grey bars stand for the longer texts.
import type { ReactNode } from "react";
import { BrandMark } from "@/components/icons";
import { cx } from "@/lib/cx";
import type { MacTexts } from "./macos";
import type { Scene } from "./timeline";
import "./guide.css";

const Bars = ({ widths, centred }: { widths: string[]; centred?: boolean }) => (
  <span className={cx("mac-bars", centred && "mac-bars-centred")}>
    {widths.map((width, i) => <i key={i} style={{ width }} />)}
  </span>
);

const StopSign = ({ size }: { size: number }) => (
  <svg width={size} height={size} viewBox="0 0 58 58" className="mac-stop">
    <path d="M18.4 2h21.2a4 4 0 0 1 2.8 1.2l12.4 12.4a4 4 0 0 1 1.2 2.8v21.2a4 4 0 0 1-1.2 2.8L42.4 54.8a4 4 0 0 1-2.8 1.2H18.4a4 4 0 0 1-2.8-1.2L3.2 42.4A4 4 0 0 1 2 39.6V18.4a4 4 0 0 1 1.2-2.8L15.6 3.2A4 4 0 0 1 18.4 2z" />
    <path d="M29 15v18M29 42v.1" className="mac-stop-mark" />
  </svg>
);

const Lock = ({ open }: { open: boolean }) => (
  <svg width="22" height="24" viewBox="0 0 22 24" fill="none" stroke="currentColor" strokeWidth="2">
    <path d={open ? "M12 11V7a4 4 0 0 1 8 0v2" : "M7 11V7.5a4 4 0 0 1 8 0V11"} strokeLinecap="round" />
    <rect x={open ? 1 : 4} y="10.5" width="14" height="11" rx="2" fill="currentColor" />
  </svg>
);

/** The sign of "Privacy & Security". */
const Hand = () => (
  <svg viewBox="0 0 20 20" fill="currentColor">
    <path d="M7 10.5V5.2a1 1 0 0 1 2 0V9M9 9V3.8a1 1 0 0 1 2 0V9M11 9V4.4a1 1 0 0 1 2 0V10M13 10V6.2a1 1 0 0 1 2 0V12c0 3-1.8 5-4.6 5-2.2 0-3.4-1-4.4-2.8L4.3 11.4a1 1 0 0 1 1.7-1L7 12z" />
  </svg>
);

/** The lines turn red one after the other as the finger is read. */
const Fingerprint = () => (
  <svg width="45" height="45" viewBox="0 0 45 45" className="mac-finger">
    <circle cx="22.5" cy="22.5" r="22.5" />
    <g transform="translate(5.5 5) scale(0.78)">
      <path d="M10 28c1-3 1-6 1-8a11 11 0 0 1 22 0c0 5 0 9-2 14" />
      <path d="M15 33c2-4 2-9 2-13a5 5 0 0 1 10 0c0 6-1 12-4 17" />
      <path d="M22 20c0 7-1 12-3 16" />
      <path d="M6 24c0-2 0-3 .2-5A16 16 0 0 1 38 20c0 4 0 7-1 11" />
    </g>
  </svg>
);

/** The longer texts of the sheet below each of its headings. */
const RISK_BARS = [["96%", "90%", "32%"], ["92%", "70%"], ["86%", "96%", "58%"], ["64%"], ["94%", "70%"]];

export function MacSettings({
  mac,
  app,
  scene,
  confirmed,
}: {
  mac: MacTexts;
  /** The name of mojiroku as macOS shows it. */
  app: string;
  scene: Scene;
  confirmed: number;
}) {
  const named = (text: string) => text.replace("%@", app);
  const icon = <BrandMark className="mac-icon" />;
  const button = (label: ReactNode, look?: string, target?: string) => (
    <span className={cx("mac-button", look)} data-target={target}>{label}</span>
  );
  const allConfirmed = confirmed === mac.risks.length;
  return (
    <div className="mac-window">
      <div className="mac-body">
        <div className="mac-sidebar">
          <div className="mac-lights"><i /><i /><i /></div>
          <div className="mac-search">{mac.search}</div>
          {mac.sidebar.map((name, i) =>
            name === null ? (
              <div key={i} className="mac-gap" />
            ) : (
              <div key={i} className={cx("mac-nav", i === 5 && "mac-nav-on")}>
                <b>{i === 5 && <Hand />}</b>
                {name}
              </div>
            ),
          )}
        </div>
        <div className="mac-main">
          <div className="mac-title">{mac.pane}</div>
          <div className="mac-card mac-intro">
            <i><Hand /></i>
            <div>
              {mac.pane}
              <small>{mac.paneText}</small>
            </div>
          </div>
          <div className="mac-card mac-apps">
            {scene === "done" ? (
              <div className="mac-app">
                {icon}
                <div>
                  {app}
                  <small><StopSign size={11} />{mac.controlsAll}</small>
                </div>
              </div>
            ) : (
              <div className="mac-no-apps">{mac.noApps}</div>
            )}
            <div className="mac-plus-minus">
              <span data-target="plus">+</span>
              <span>−</span>
            </div>
          </div>
          {scene === "menu" && (
            <div className="mac-menu">
              <em>{mac.recent}</em>
              <span className="mac-menu-hot" data-target="app">{icon}{app}</span>
              <hr />
              <span>{mac.chooseApp}</span>
            </div>
          )}
        </div>
      </div>

      {scene === "dialog" && (
        <>
          <div className="mac-veil" />
          <div className="mac-front mac-dialog">
            {icon}
            <h4>{named(mac.dialogTitle)}</h4>
            <Bars centred widths={["430px", "236px"]} />
            <Bars centred widths={["440px", "232px"]} />
            <Bars centred widths={["356px"]} />
            <div className="mac-foot">
              {button(mac.override, "mac-button-first", "override")}
              {button(mac.cancel)}
              {button(mac.chooseApps, "mac-button-blue")}
            </div>
          </div>
        </>
      )}

      {(scene === "sheet" || scene === "confirm") && (
        <>
          <div className="mac-veil" />
          <div className="mac-front mac-sheet">
            <StopSign size={58} />
            <h4>{named(mac.sheetTitle)}</h4>
            <p>{mac.sheetText}</p>
            <div className="mac-risks" data-scrolls>
              {mac.risks.map((risk, i) => {
                const done = i < confirmed;
                return (
                  <div key={risk} className={cx("mac-card mac-risk", done && "mac-risk-done")}>
                    <Lock open={done} />
                    {risk}
                    <Bars widths={RISK_BARS[i]} />
                    {button(done ? mac.undo : mac.ok, done ? undefined : "mac-button-red", `ok-${i}`)}
                    {/* The photos and apps on the Mac, which make the first item the tallest. */}
                    {i === 0 && <div className="mac-data">{[...Array(57)].map((_, j) => <i key={j} />)}</div>}
                  </div>
                );
              })}
            </div>
            <div className="mac-foot">
              {button(mac.allow, cx("mac-button-first", allConfirmed ? "mac-button-red" : "mac-button-off"), "allow")}
              {button(mac.cancel)}
            </div>
            {scene === "confirm" && <div className="mac-veil" />}
          </div>
        </>
      )}

      {scene === "confirm" && (
        <div className="mac-front mac-confirm">
          <div className="mac-touch"><Fingerprint /><i><Hand /></i></div>
          <h4>{named(mac.confirmTitle)}</h4>
          <p>{mac.confirmText}</p>
          {button(mac.usePassword)}
          {button(mac.cancel)}
        </div>
      )}
    </div>
  );
}
