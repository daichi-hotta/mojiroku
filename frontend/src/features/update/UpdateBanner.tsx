// 新しいバージョンのお知らせ。起動時に更新の有無を確認し、あればサイドバーの一番下に小さなカードで出す。
// 以前は画面上部に浮かべていて、各画面のタイトルを隠していた（2026-12 の UI 見直し）。
// 「更新して再起動」で DL → インストール → relaunch。チェック失敗は何も出さない。
import { useEffect, useState } from "react";
import type { Update } from "@tauri-apps/plugin-updater";
import { openUrl } from "@tauri-apps/plugin-opener";
import { translateError, useI18n } from "@/i18n";
import { checkForUpdate, downloadAndApply, type UpdateProgress } from "@/lib/updater";

/** リリースノート（docs/release-notes/v<version>.md）。 */
export const releaseNotesUrl = (version: string) =>
  `https://github.com/daichi-hotta/mojiroku/blob/main/docs/release-notes/v${version}.md`;

export function UpdateCard({ collapsed, recording }: { collapsed: boolean; recording: boolean }) {
  const { t } = useI18n();
  const [update, setUpdate] = useState<Update | null>(null);
  const [progress, setProgress] = useState<UpdateProgress>({ status: "idle" });
  const [dismissed, setDismissed] = useState(false);
  const [openFailed, setOpenFailed] = useState(false);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      const u = await checkForUpdate();
      if (!cancelled && u) setUpdate(u);
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  if (!update || dismissed) return null;

  const downloading = progress.status === "downloading";
  const pct =
    downloading && progress.total ? Math.round((progress.downloaded / progress.total) * 100) : null;

  const openNotes = () => {
    setOpenFailed(false);
    openUrl(releaseNotesUrl(update.version)).catch(() => setOpenFailed(true));
  };

  // 更新すると再起動し、録音中の音声は次の起動で消える。録音中は更新させない。
  const onUpdate = async () => {
    if (recording) return;
    try {
      setProgress({ status: "downloading", downloaded: 0, total: null });
      await downloadAndApply(update, setProgress);
      // 成功時は downloadAndApply 内で relaunch するため通常ここには戻らない。
    } catch (e) {
      setProgress({ status: "error", message: translateError(e, t) });
    }
  };

  const label = downloading
    ? pct !== null
      ? `${t.update.updating} ${pct}%`
      : t.update.updating
    : t.update.updateNow;

  // 畳んだサイドバーでは緑の点つきボタンだけ。押すと変更点を開く（更新は広げたカードから）。
  if (collapsed) {
    return (
      <div className="flex justify-center px-3 pb-3">
        <button
          onClick={openNotes}
          aria-label={`${t.update.newVersion(update.version)} · ${t.update.whatsNew}`}
          title={`${t.update.newVersion(update.version)} · ${t.update.whatsNew}`}
          className="relative flex h-9 w-9 items-center justify-center rounded-ctl border border-green/30 bg-green/10 disabled:opacity-60"
        >
          <span className="h-2 w-2 rounded-full bg-green" />
        </button>
      </div>
    );
  }

  return (
    <div className="p-3 pt-0">
      <div className="rounded-card border border-green/25 bg-green/10 px-3 py-2.5">
        <div className="flex items-center gap-2 text-[12px] font-semibold text-ink">
          <span className="h-1.5 w-1.5 rounded-full bg-green" />
          {t.update.newVersion(update.version)}
        </div>
        <button
          onClick={openNotes}
          className="mt-0.5 text-[11px] text-brand-light hover:underline"
        >
          {t.update.whatsNew}
        </button>
        {recording && !downloading && <p className="mt-1 text-[11px] text-body/60">{t.update.busy}</p>}
        {(progress.status === "error" || openFailed) && (
          <p role="alert" className="mt-1 text-[11px] text-red-light">
            {progress.status === "error" ? t.update.failed : t.update.openFailed}
          </p>
        )}
        <div className="mt-2 flex items-center gap-2">
          <button
            onClick={() => void onUpdate()}
            disabled={downloading || recording}
            title={recording ? t.update.busy : undefined}
            className="flex-1 rounded-md border border-green/40 bg-surface px-2.5 py-1 text-[12px] text-green-light hover:border-green/70 disabled:opacity-50"
          >
            {label}
          </button>
          {!downloading && (
            <button
              onClick={() => setDismissed(true)}
              className="rounded-md px-2 py-1 text-[12px] text-body/60 hover:text-body"
            >
              {t.update.later}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
