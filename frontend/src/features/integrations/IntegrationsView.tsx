// 設定 › 連携。カレンダー（取り込み）と書き出し先 Notion / Slack を 1 行ずつ並べる。
// 以前は独立した「連携」画面だったが、2026-12 の UI 見直しで設定の中の 1 区分になった。
// 外に送られる内容の説明は「設定 › プライバシー」に 1 か所だけ置く。
// 最後の「Claude」区分は、同梱の mojiroku-mcp を Claude Desktop / Claude Code につなぐ（Issue #199）。
import { useEffect, useState } from "react";
import { useApp } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import { useSettingsPatch } from "@/lib/useSettingsPatch";
import { claudeCodeCommand } from "@/lib/claudeMcp";
import { copyText } from "@/lib/share";
import {
  claudeMcpStatus,
  connectClaudeDesktop,
  deleteSecret,
  disconnectClaudeDesktop,
  getSettings,
  hasSecret,
  listCalendarEvents,
  notionAccessiblePages,
  oauthConnect,
  setSettings,
} from "@/lib/tauri";
import {
  CALENDAR_ICAL_KEY,
  type ClaudeMcpStatus,
  GOOGLE_OAUTH_ACCESS_KEY,
  GOOGLE_OAUTH_REFRESH_KEY,
  GOOGLE_TOKEN_EXPIRY_KEY,
  NOTION_TOKEN_KEY,
  SLACK_WEBHOOK_KEY,
  type NotionPage,
  type Settings,
} from "@/lib/types";
import { Button } from "@/components/ui";
import { ChevronDownIcon } from "@/components/icons";

/**
 * 1 つの連携先の行。未連携なら「連携する」、連携済みなら「連携済み」（または注意の一言）と
 * 「連携し直す」「解除」。連携し直すのは、Notion のページやSlack のチャンネルを選び直すときと、
 * トークンが切れたとき。
 */
function IntegrationRow({
  name,
  desc,
  connected,
  busy,
  connectLabel,
  onConnect,
  onDisconnect,
  warning,
  busyLabel,
  canReconnect = true,
  children,
  last,
}: {
  name: string;
  desc: string;
  /** null = 確認中。 */
  connected: boolean | null;
  busy: boolean;
  /** 「連携する」ボタンの読み上げ名（"Connect Google" など）。 */
  connectLabel: string;
  onConnect: () => void;
  onDisconnect: () => void;
  /** 連携済みだが使えない状態の一言（「ページ未選択」など）。あれば緑の「連携済み」の代わりに出す。 */
  warning?: string | null;
  /** 作業中のボタン表示。既定は OAuth 用の「ブラウザで許可を待っています…」。 */
  busyLabel?: string;
  /** false なら連携済みでも「連携し直す」を出さない（Claude Desktop を一時の場所から開いたとき）。 */
  canReconnect?: boolean;
  children?: React.ReactNode;
  last?: boolean;
}) {
  const { t } = useI18n();
  const busyText = busyLabel ?? t.integrations.waitingBrowser;
  return (
    <div className={cx("px-4 py-3", !last && "border-b border-line")}>
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <div className="text-[13px] font-semibold text-ink">{name}</div>
          <div className="mt-0.5 text-[12px] text-muted">{desc}</div>
        </div>
        {connected ? (
          <>
            {warning ? (
              <span className="flex items-center gap-1.5 text-[12px] text-amber">
                <span className="inline-block h-1.5 w-1.5 rounded-full bg-amber" />
                {warning}
              </span>
            ) : (
              <span className="flex items-center gap-1.5 text-[12px] text-green">
                <span className="inline-block h-1.5 w-1.5 rounded-full bg-green" />
                {t.integrations.connected}
              </span>
            )}
            {canReconnect && (
              <Button size="sm" variant="ghost" onClick={onConnect} disabled={busy}>
                {busy ? busyText : t.integrations.reconnect}
              </Button>
            )}
            <Button size="sm" variant="secondary" onClick={onDisconnect} disabled={busy}>
              {t.integrations.disconnect}
            </Button>
          </>
        ) : connected === false ? (
          <Button size="sm" variant="primary" onClick={onConnect} disabled={busy} aria-label={connectLabel}>
            {busy ? busyText : t.integrations.connect}
          </Button>
        ) : null}
      </div>
      {children}
    </div>
  );
}

/**
 * 「Claude」区分。Claude Desktop は設定ファイルに同梱の mojiroku-mcp を登録・解除し、
 * Claude Code はコマンドを見せてコピーさせる（ターミナルの設定はアプリから触らない）。
 * 状態が取れないとき（同梱版が無い開発ビルドなど）は、行を出さずに理由だけを出す。
 * .dmg や一時フォルダから開いているとき（Issue #284）は、アプリケーションフォルダへ移すよう
 * 案内し、「接続」と Claude Code のコマンドを出さない。この一時のパスが登録されているときだけ
 * 「解除」を出す。別のパス（ふつうは /Applications の版）が登録されているなら、そちらが残すべき
 * 登録なので、「別の mojiroku-mcp」の警告も「解除」も出さない。
 */
function ClaudeGroup() {
  const { toast } = useApp();
  const { t } = useI18n();
  const [status, setStatus] = useState<ClaudeMcpStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let active = true;
    claudeMcpStatus()
      .then((s) => active && setStatus(s))
      .catch((e) => active && setError(translateError(e, t)));
    return () => {
      active = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const run = async (action: () => Promise<void>, done: string, fail: (e: string) => string) => {
    if (busy) return;
    setBusy(true);
    try {
      await action();
      setStatus(await claudeMcpStatus());
      toast(done, "success");
    } catch (e) {
      toast(fail(translateError(e, t)), "error");
      // 断られたのは状態が古いからかもしれない（別の版があとから登録した。Issue #304）。読み直す。
      // 読み直しも失敗したら、古い行を残さず、開いたときと同じく理由を出す。
      await claudeMcpStatus().then(setStatus, (e2) => setError(translateError(e2, t)));
    } finally {
      setBusy(false);
    }
  };

  const desktop = status?.desktop;
  const temporary = status?.temporary === true;
  const command = status ? claudeCodeCommand(status.command) : "";
  const c = t.integrations.claude;

  return (
    <>
      <h3 className="mb-2 ml-0.5 mt-6 text-[11px] font-bold tracking-[0.08em] text-dim">{t.integrations.claudeGroup}</h3>
      <div className="overflow-hidden rounded-card border border-border bg-surface">
        {error ? (
          <div className="px-4 py-3 text-[12px] text-muted">{error}</div>
        ) : (
          <>
            <IntegrationRow
              name="Claude Desktop"
              desc={c.desktopDesc}
              connected={
                desktop === undefined || desktop === "not_installed" || (temporary && desktop !== "connected")
                  ? null
                  : desktop !== "not_connected"
              }
              canReconnect={!temporary}
              busy={busy}
              busyLabel={c.working}
              connectLabel={c.desktopCta}
              onConnect={() => void run(connectClaudeDesktop, c.connectedToast, c.connectFailed)}
              onDisconnect={() =>
                void run(disconnectClaudeDesktop, c.disconnectedToast, t.integrations.disconnectFailed)
              }
              warning={desktop === "other_command" && !temporary ? c.otherCommand : null}
              last={temporary}
            >
              {temporary ? (
                <div className="mt-2 text-[12px] text-amber">{c.temporary}</div>
              ) : (
                desktop === "not_installed" && <div className="mt-2 text-[12px] text-muted">{c.notInstalled}</div>
              )}
            </IntegrationRow>
            {!temporary && (
            <div className="px-4 py-3">
              <div className="text-[13px] font-semibold text-ink">Claude Code</div>
              <div className="mt-0.5 text-[12px] text-muted">{c.codeDesc}</div>
              {status && (
                <div className="mt-2.5 flex items-center gap-3">
                  <code className="min-w-0 flex-1 truncate rounded-ctl border border-border-2 bg-surface-2 px-3 py-1.5 font-mono text-[12px] text-body" title={command}>
                    {command}
                  </code>
                  <Button
                    size="sm"
                    variant="secondary"
                    aria-label={c.copyCta}
                    onClick={() =>
                      void copyText(command)
                        .then(() => toast(c.copied, "success"))
                        .catch((e) => toast(translateError(e, t), "error"))
                    }
                  >
                    {c.copy}
                  </Button>
                </div>
              )}
            </div>
            )}
          </>
        )}
      </div>
    </>
  );
}

export function IntegrationsSection() {
  const { toast } = useApp();
  const { t } = useI18n();

  // connected: null=確認中 / true=接続済み / false=未接続。URL やトークン自体は JS に読み戻さない。
  const [calendar, setCalendar] = useState<boolean | null>(null);
  const [calendarBusy, setCalendarBusy] = useState(false);
  // 連携済みなのに予定を読めない（トークン切れ・iCal URL の故障など）。
  const [calendarBroken, setCalendarBroken] = useState(false);
  const [cfg, setCfg] = useState<Settings | null>(null);
  const [notion, setNotion] = useState<boolean | null>(null);
  const [notionPages, setNotionPages] = useState<NotionPage[]>([]);
  const [notionBusy, setNotionBusy] = useState(false);
  const [slack, setSlack] = useState<boolean | null>(null);
  const [slackBusy, setSlackBusy] = useState(false);

  // 設定の部分更新 + 永続化（read-modify-write）。他の区分と同じ settings.json を触るため、
  // 古いスナップショットでの巻き戻しを防ぐよう useSettingsPatch に集約している。
  const patch = useSettingsPatch(cfg, setCfg);

  // マウント時: 設定を読み、各連携の状態を確認する。1 つの確認が失敗しても、ほかの行は正しく出す
  // （失敗した行は確認中のまま＝ボタンを出さない）。Notion 連携済みなら書き出し先候補を取得し、
  // 候補が 1 件だけなら自動で選ぶ。カレンダー連携済みなら予定を 1 度読んで、使えるか確かめる。
  useEffect(() => {
    let active = true;
    const has = (key: string) => hasSecret(key);
    (async () => {
      const [sR, googleR, icalR, notionR, slackR] = await Promise.allSettled([
        getSettings(),
        has(GOOGLE_OAUTH_REFRESH_KEY),
        // OAuth（新方式）または iCal（旧方式・既存ユーザー）のどちらかで連携済みとみなす。
        has(CALENDAR_ICAL_KEY),
        has(NOTION_TOKEN_KEY),
        has(SLACK_WEBHOOK_KEY),
      ]);
      if (!active) return;
      const failed = [sR, googleR, icalR, notionR, slackR].find((r) => r.status === "rejected");
      if (failed) toast(t.settings.loadFailed(translateError((failed as PromiseRejectedResult).reason, t)), "error");
      const s = sR.status === "fulfilled" ? sR.value : null;
      if (s) setCfg(s);
      const ok = (r: PromiseSettledResult<boolean>) => (r.status === "fulfilled" ? r.value : null);
      const google = ok(googleR);
      const ical = ok(icalR);
      const cal = google || ical ? true : google === null || ical === null ? null : false;
      setCalendar(cal);
      const notionHas = ok(notionR);
      setNotion(notionHas);
      setSlack(ok(slackR));
      if (cal) {
        listCalendarEvents()
          .then(() => active && setCalendarBroken(false))
          .catch(() => active && setCalendarBroken(true));
      }
      if (notionHas) {
        try {
          const pages = await notionAccessiblePages();
          if (!active) return;
          setNotionPages(pages);
          if (s && !s.notion_parent_id.trim() && pages.length === 1) {
            setCfg({ ...s, notion_parent_id: pages[0].id });
            // 読み直してから差し替え（言語設定など他の区分の変更を巻き戻さない）。
            void getSettings()
              .then((cur) => setSettings({ ...cur, notion_parent_id: pages[0].id }))
              .catch(() => {});
          }
        } catch {
          /* ページ取得失敗は致命的でない（連携自体は保たれる） */
        }
      }
    })();
    return () => {
      active = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // 各 OAuth はブラウザで同意するまで解決しないので busy 表示を出す。
  const connectCalendar = async () => {
    if (calendarBusy) return;
    setCalendarBusy(true);
    try {
      await oauthConnect("google");
      setCalendar(true);
      setCalendarBroken(false);
      toast(t.integrations.calendar.connectedToast, "success");
    } catch (e) {
      toast(t.integrations.calendar.connectFailed(translateError(e, t)), "error");
    } finally {
      setCalendarBusy(false);
    }
  };

  // 連携解除（OAuth トークン・旧 iCal URL の両方を削除）。
  const disconnectCalendar = async () => {
    if (calendarBusy) return;
    setCalendarBusy(true);
    try {
      await Promise.all([
        deleteSecret(GOOGLE_OAUTH_ACCESS_KEY),
        deleteSecret(GOOGLE_OAUTH_REFRESH_KEY),
        deleteSecret(GOOGLE_TOKEN_EXPIRY_KEY),
        deleteSecret(CALENDAR_ICAL_KEY),
      ]);
      setCalendar(false);
      setCalendarBroken(false);
      toast(t.integrations.calendar.disconnectedToast, "info");
    } catch (e) {
      toast(t.integrations.disconnectFailed(translateError(e, t)), "error");
    } finally {
      setCalendarBusy(false);
    }
  };

  // Notion と OAuth 連携（mojiroku.com の Worker ブローカー経由）。完了後、共有を許可した
  // ページを取得し、書き出し先候補として出す。
  const connectNotion = async () => {
    if (notionBusy) return;
    setNotionBusy(true);
    try {
      await oauthConnect("notion");
      setNotion(true);
      const pages = await notionAccessiblePages();
      setNotionPages(pages);
      if (pages.length === 1 && cfg && !cfg.notion_parent_id.trim()) {
        patch({ notion_parent_id: pages[0].id });
      }
      toast(pages.length === 0 ? t.integrations.notion.noPagesToast : t.integrations.notion.connectedToast, pages.length === 0 ? "info" : "success");
    } catch (e) {
      toast(t.integrations.notion.connectFailed(translateError(e, t)), "error");
    } finally {
      setNotionBusy(false);
    }
  };

  // 連携解除（保存済みトークンを削除し、書き出し先も初期化）。
  const disconnectNotion = async () => {
    if (notionBusy) return;
    setNotionBusy(true);
    try {
      await deleteSecret(NOTION_TOKEN_KEY);
      setNotion(false);
      setNotionPages([]);
      patch({ notion_parent_id: "" });
      toast(t.integrations.notion.disconnectedToast, "info");
    } catch (e) {
      toast(t.integrations.disconnectFailed(translateError(e, t)), "error");
    } finally {
      setNotionBusy(false);
    }
  };

  // Slack と OAuth 連携（loopback + PKCE）。投稿先チャンネルは Slack の同意画面で選び、
  // Webhook URL に含まれるので、こちらでは選ばない。
  const connectSlack = async () => {
    if (slackBusy) return;
    setSlackBusy(true);
    try {
      await oauthConnect("slack");
      setSlack(true);
      toast(t.integrations.slack.connectedToast, "success");
    } catch (e) {
      toast(t.integrations.slack.connectFailed(translateError(e, t)), "error");
    } finally {
      setSlackBusy(false);
    }
  };

  const disconnectSlack = async () => {
    if (slackBusy) return;
    setSlackBusy(true);
    try {
      await deleteSecret(SLACK_WEBHOOK_KEY);
      setSlack(false);
      toast(t.integrations.slack.disconnectedToast, "info");
    } catch (e) {
      toast(t.integrations.disconnectFailed(translateError(e, t)), "error");
    } finally {
      setSlackBusy(false);
    }
  };

  return (
    <section aria-label={t.settings.nav.integrations}>
      <h3 className="mb-2 ml-0.5 text-[11px] font-bold tracking-[0.08em] text-dim">{t.integrations.calendarGroup}</h3>
      <div className="overflow-hidden rounded-card border border-border bg-surface">
        <IntegrationRow
          name={t.integrations.calendar.name}
          desc={t.integrations.calendar.desc}
          connected={calendar}
          busy={calendarBusy}
          connectLabel={t.integrations.calendar.connectCta}
          onConnect={() => void connectCalendar()}
          onDisconnect={() => void disconnectCalendar()}
          warning={calendarBroken ? t.integrations.calendarCheckFailed : null}
          last
        />
      </div>

      <h3 className="mb-2 ml-0.5 mt-6 text-[11px] font-bold tracking-[0.08em] text-dim">{t.integrations.exportGroup}</h3>
      <div className="overflow-hidden rounded-card border border-border bg-surface">
        <IntegrationRow
          name="Notion"
          desc={t.integrations.notion.desc}
          connected={notion}
          busy={notionBusy}
          connectLabel={t.integrations.notion.connectCta}
          onConnect={() => void connectNotion()}
          onDisconnect={() => void disconnectNotion()}
          warning={notion && cfg && !cfg.notion_parent_id.trim() ? t.integrations.notionNoPage : null}
        >
          {/* 書き出し先ページ（連携後に共有を許可したページから選ぶ） */}
          {notion && (
            <div className="mt-2.5 flex items-center gap-3">
              <span className="flex-1 text-[12px] text-sub">{t.integrations.notion.parentLabel}</span>
              {notionPages.length > 0 ? (
                <div className="relative shrink-0">
                  <select
                    value={cfg?.notion_parent_id ?? ""}
                    onChange={(e) => patch({ notion_parent_id: e.target.value })}
                    aria-label={t.integrations.notion.parentLabel}
                    className="max-w-[280px] appearance-none rounded-ctl border border-border-2 bg-surface-2 px-3 py-1.5 pr-8 text-[13px] text-body focus:border-brand focus:outline-none"
                  >
                    <option value="">{t.integrations.notion.parentPlaceholder}</option>
                    {notionPages.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.title}
                      </option>
                    ))}
                  </select>
                  <ChevronDownIcon size={14} className="pointer-events-none absolute right-3 top-1/2 -translate-y-1/2 text-faint" />
                </div>
              ) : (
                <span className="text-[12px] text-muted">{t.integrations.notion.noPages}</span>
              )}
            </div>
          )}
        </IntegrationRow>
        <IntegrationRow
          name="Slack"
          desc={t.integrations.slack.desc}
          connected={slack}
          busy={slackBusy}
          connectLabel={t.integrations.slack.connectCta}
          onConnect={() => void connectSlack()}
          onDisconnect={() => void disconnectSlack()}
          last
        />
      </div>

      <ClaudeGroup />
    </section>
  );
}
