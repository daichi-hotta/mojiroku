// 設定。左のたて並びで「一般／AIモデル／連携／プライバシー」を切り替える（2026-12 の UI 見直し）。
// 設定は settings.json（app_data_dir）に永続化し、BYOK API キーは OS キーチェーンに保管する。
// マウント時に load、変更で即 save（getSettings/setSettings + set_secret/has_secret/delete_secret）。
// 連携（カレンダー / Notion / Slack）は以前は独立した画面だったが、設定の中の 1 区分になった。
import { useEffect, useState, type ReactNode } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { useApp, type SettingsSection } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import { getDiarizePref, setDiarizePref } from "@/lib/prefs";
import { byokKeyName, effectiveTranscribeLanguage, type Settings } from "@/lib/types";
import {
  deleteSecret,
  getMeetingLanguage,
  getSettings,
  hasSecret,
  setSecret,
  summaryModelInfo,
  transcriptionModelInfo,
  type SummaryModelInfo,
  type TranscriptionModelInfo,
} from "@/lib/tauri";
import { useModelDownloads, startModelDownload, TRANSLATION_MODEL_FILE, LIVE_MODEL_FILE, VAD_MODEL_FILE, type ModelDownload } from "@/lib/modelDownloads";
import { shownSummaryModel } from "@/lib/summaryModel";
import { useSettingsPatch } from "@/lib/useSettingsPatch";
import { deleteStoredModel, formatModelBytes, groupModelRows, listStoredModels, type ModelRow, type StoredModel } from "@/lib/modelStorage";
import { Button, ConfirmDialog, Popover, StatusBadge, Toggle } from "@/components/ui";
import { ChevronDownIcon } from "@/components/icons";
import { IntegrationsSection } from "@/features/integrations/IntegrationsView";
import { SummaryTemplates } from "./components/SummaryTemplates";
import { Terms } from "./components/Terms";

// プロバイダ別の既定モデル/キー形式（プレースホルダ表示用。実値は編集可能）。
// Rust 側 settings.rs の *_DEFAULT_MODEL と揃える（claude-3-5-sonnet は提供終了済み）。
const MODEL_PLACEHOLDER: Record<Settings["provider"], string> = {
  anthropic: "claude-sonnet-4-6",
  openai: "gpt-4o-mini",
};
const PROVIDER_LABEL: Record<Settings["provider"], string> = {
  anthropic: "Anthropic",
  openai: "OpenAI",
};
const KEY_PLACEHOLDER: Record<Settings["provider"], string> = {
  anthropic: "sk-ant-••••",
  openai: "sk-••••",
};

// ラベルは t.settings.nav[key] から引く（言語切替に追従させるため文字列は持たない）。
const NAV_KEYS: SettingsSection[] = ["general", "models", "integrations", "privacy"];

/** 区分の中の小見出し（「言語」「録音」など）。 */
export function GroupLabel({ children, first }: { children: ReactNode; first?: boolean }) {
  return (
    <h3 className={cx("mb-2 ml-0.5 text-[11px] font-bold tracking-[0.08em] text-dim", first ? "mt-0" : "mt-6")}>
      {children}
    </h3>
  );
}

/** 行を束ねるカード。 */
export function SettingsCard({ children }: { children: ReactNode }) {
  return <div className="overflow-hidden rounded-card border border-border bg-surface">{children}</div>;
}

export function SettingsView({ section = "general" }: { section?: SettingsSection }) {
  const { t } = useI18n();
  const [active, setActive] = useState<SettingsSection>(section);
  // 別の場所から「設定 › 連携」などへ直接来たとき（navigate({ view: "settings", section })）に追従する。
  useEffect(() => setActive(section), [section]);

  return (
    <div className="flex min-h-full">
      {/* h-full は sticky を無効化する（内容と同じ高さになり貼り付く余地が消える）。
          h-screen + self-start でビューポート高に固定し、スクロール中も追従させる。 */}
      <nav
        aria-label={t.settings.title}
        className="sticky top-0 h-screen w-[200px] shrink-0 self-start border-r border-line bg-surface px-3 py-4"
      >
        <h1 className="px-3 pb-3.5 pt-1.5 text-[15px] font-bold text-ink">{t.settings.title}</h1>
        {NAV_KEYS.map((key) => (
          <button
            key={key}
            onClick={() => setActive(key)}
            aria-current={active === key ? "page" : undefined}
            className={cx(
              "mb-0.5 flex w-full items-center rounded-lg px-3 py-2.5 text-left text-[13px] transition-colors",
              active === key ? "bg-selected font-semibold text-ink" : "text-sub hover:bg-hover",
            )}
          >
            {t.settings.nav[key]}
          </button>
        ))}
      </nav>

      <div className="min-w-0 flex-1 px-8 py-6">
        <div className="mx-auto max-w-[640px] pb-6">
          {/* 区分は切り替えても外さない（連携の OAuth 待ちなど、画面内の状態を保つため）。 */}
          <div hidden={active !== "general"}><GeneralSection /></div>
          <div hidden={active !== "models"}><ModelsSection visible={active === "models"} /></div>
          <div hidden={active !== "integrations"}><IntegrationsSection /></div>
          <div hidden={active !== "privacy"}><PrivacySection /></div>
        </div>
      </div>
    </div>
  );
}

/** 設定を読み、部分更新を返す（read-modify-write は useSettingsPatch に集約）。 */
function useSettings() {
  const { toast } = useApp();
  const { t } = useI18n();
  const [cfg, setCfg] = useState<Settings | null>(null);
  useEffect(() => {
    let active = true;
    getSettings()
      .then((s) => {
        if (active) setCfg(s);
      })
      .catch((e) => {
        if (active) toast(t.settings.loadFailed(translateError(e, t)), "error");
      });
    return () => {
      active = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const patch = useSettingsPatch(cfg, setCfg);
  return { cfg, setCfg, patch };
}

// ── 一般 ──
function GeneralSection() {
  const { t, lang, setLang } = useI18n();
  const { cfg, patch } = useSettings();
  const { applyMeetingLanguage } = useApp();
  const [diarize, setDiarize] = useState(getDiarizePref);
  const [appVersion, setAppVersion] = useState("");
  useEffect(() => {
    getVersion().then(setAppVersion).catch(() => {});
  }, []);

  return (
    <section aria-label={t.settings.nav.general}>
      <GroupLabel first>{t.settings.general.languageGroup}</GroupLabel>
      <SettingsCard>
        <SelectRow
          title={t.settings.language.uiLabel}
          value={lang}
          onChange={(v) => setLang(v as "ja" | "en")}
          options={[
            { value: "ja", label: t.settings.language.names.ja },
            { value: "en", label: t.settings.language.names.en },
          ]}
        />
        <SelectRow
          title={t.settings.language.transcribeLabel}
          desc={t.settings.language.transcribeDesc}
          // Unset follows the saved app language, or "ja" while that is unset, as Rust does
          // (ADR-0051). Not the OS locale.
          value={cfg ? effectiveTranscribeLanguage(cfg) : "ja"}
          // Rust applies the saved language to a running meeting, so App follows it at once (#357).
          onChange={(v) =>
            patch({ transcribe_language: v as Settings["transcribe_language"] }, () => {
              getMeetingLanguage()
                .then((l) => l && applyMeetingLanguage(l))
                .catch(() => {});
            })
          }
          options={[
            { value: "ja", label: t.settings.language.names.ja },
            { value: "en", label: t.settings.language.names.en },
          ]}
          last
        />
      </SettingsCard>

      <GroupLabel>{t.settings.general.recordingGroup}</GroupLabel>
      <SettingsCard>
        <ToggleRow
          title={t.settings.general.diarize.title}
          desc={t.settings.general.diarize.desc}
          checked={diarize}
          onChange={(v) => {
            setDiarize(v);
            setDiarizePref(v);
          }}
        />
        {/* Name speakers from the speaker library (Issue #227, ADR-0058). */}
        <ToggleRow
          title={t.settings.general.autoName.title}
          desc={t.settings.general.autoName.desc}
          checked={cfg?.auto_name_speakers ?? true}
          onChange={(v) => patch({ auto_name_speakers: v })}
        />
        {/* 会議開始の自動録音プロンプト（ADR-0026）。カレンダー連携が前提。 */}
        <ToggleRow
          title={t.settings.general.autoRecordPrompt.title}
          desc={t.settings.general.autoRecordPrompt.desc}
          checked={cfg?.auto_record_prompt ?? false}
          onChange={(v) => patch({ auto_record_prompt: v })}
          last
        />
      </SettingsCard>

      <GroupLabel>{t.settings.general.aboutGroup}</GroupLabel>
      <SettingsCard>
        <div className="flex items-center px-4 py-3.5">
          <div className="text-[13px] font-semibold text-ink">
            {t.settings.general.version} <span className="font-mono">{appVersion || "—"}</span>
          </div>
        </div>
      </SettingsCard>
    </section>
  );
}

// ── AIモデル ──
function ModelsSection({ visible }: { visible: boolean }) {
  const { toast } = useApp();
  const { t } = useI18n();
  const { cfg, patch } = useSettings();

  // 要約モデルは端末のメモリで変わる（ADR-0030）。**固定文字列で書かない。**
  const [summaryModel, setSummaryModel] = useState<SummaryModelInfo | null>(null);
  const [transcriptionModel, setTranscriptionModel] = useState<TranscriptionModelInfo | null>(null);
  const { downloads, error: downloadError } = useModelDownloads();
  useEffect(() => {
    transcriptionModelInfo().then(setTranscriptionModel).catch(() => {});
    summaryModelInfo().then(setSummaryModel).catch(() => {});
  }, []);

  // 入力中の API キー（平文。保存後は state に残さない）と、キーチェーン保存済みフラグ。
  const [apiKey, setApiKey] = useState("");
  const [keySaved, setKeySaved] = useState(false);
  const [keyBusy, setKeyBusy] = useState(false);
  const provider = cfg?.provider ?? "anthropic";
  const engine = cfg?.engine ?? "local";
  useEffect(() => {
    if (!cfg) return;
    hasSecret(byokKeyName(cfg.provider)).then(setKeySaved).catch(() => setKeySaved(false));
    // 保存済みかは provider ごとに違う。provider が変わったときだけ読み直す。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [cfg?.provider]);

  const isDownloaded = (file: string | undefined, fallback = false) =>
    file && downloads[file] ? downloads[file].status === "ready" : fallback;
  const downloadControl = (file: string | undefined) => (file ? <DownloadControl model={downloads[file]} /> : null);

  // The summary row shows the model that will actually run. With an explicit choice the row
  // is derived from `choices` on the client, so it updates the moment the user picks. A stale
  // file name that is no longer offered counts as automatic, matching core.
  const summaryChoice = summaryModel?.choices.find((c) => c.file === cfg?.local_summary_model);
  const shownSummary = shownSummaryModel(summaryModel, cfg?.local_summary_model);
  const selectedTranscription =
    transcriptionModel?.choices.find((m) => m.file === cfg?.transcription_model.trim())?.file ??
    transcriptionModel?.default_file;
  const liveReady =
    isDownloaded(LIVE_MODEL_FILE, transcriptionModel?.live_ready) &&
    isDownloaded(VAD_MODEL_FILE, transcriptionModel?.live_ready);

  // provider 切替: model をリセット（前 provider 用モデル名の誤送信を防ぐ）し、入力中キーを破棄する。
  const changeProvider = (next: Settings["provider"]) => {
    if (next === provider) return;
    patch({ provider: next, model: "" });
    setApiKey("");
  };

  const saveKey = async () => {
    const v = apiKey.trim();
    if (!v || keyBusy) return;
    setKeyBusy(true);
    try {
      await setSecret(byokKeyName(provider), v);
      setKeySaved(true);
      setApiKey("");
      toast(t.settings.engine.keySavedToast, "success");
    } catch (e) {
      toast(t.settings.engine.keySaveFailed(translateError(e, t)), "error");
    } finally {
      setKeyBusy(false);
    }
  };

  const clearKey = async () => {
    if (keyBusy) return;
    setKeyBusy(true);
    try {
      await deleteSecret(byokKeyName(provider));
      setKeySaved(false);
      setApiKey("");
      toast(t.settings.engine.keyDeletedToast, "info");
    } catch (e) {
      toast(t.settings.engine.keyDeleteFailed(translateError(e, t)), "error");
    } finally {
      setKeyBusy(false);
    }
  };

  return (
    <section aria-label={t.settings.nav.models}>
      {downloadError && <p role="alert" className="mb-3 text-[12px] text-red">{translateError(downloadError, t)}</p>}

      <GroupLabel first>{t.settings.models.transcriptionGroup}</GroupLabel>
      <SettingsCard>
        {transcriptionModel?.choices.map((model, i) => {
          const standard = model.file === transcriptionModel.default_file;
          const ready = isDownloaded(model.file, model.downloaded);
          return (
            <RadioRow
              key={model.file}
              name="transcription-model"
              checked={selectedTranscription === model.file}
              onSelect={() => patch({ transcription_model: model.file })}
              title={standard ? t.settings.models.standard : t.settings.models.accurate}
              desc={`${standard ? t.settings.models.standardDesc : t.settings.models.accurateDesc}${model.size}`}
              right={ready ? undefined : downloadControl(model.file)}
              last={i === transcriptionModel.choices.length - 1 && liveReady}
            />
          );
        })}
        {/* 会議中の文字起こしは常に turbo + 声の区間検出を使う。どちらかが無いときだけ出す。 */}
        {transcriptionModel && !liveReady && (
          <div className="flex items-center gap-3 px-4 py-3">
            <div className="min-w-0 flex-1 text-[12px] text-muted">{t.settings.models.liveMissing}</div>
            {!isDownloaded(LIVE_MODEL_FILE) && downloadControl(LIVE_MODEL_FILE)}
            {!isDownloaded(VAD_MODEL_FILE) && downloadControl(VAD_MODEL_FILE)}
          </div>
        )}
      </SettingsCard>
      <Terms visible={visible} />

      <GroupLabel>{t.settings.models.minutesGroup}</GroupLabel>
      <SettingsCard>
        <RadioRow
          name="summary-engine"
          checked={engine === "local"}
          onSelect={() => patch({ engine: "local" })}
          title={t.settings.engine.local.title}
          right={
            engine === "local" && !isDownloaded(shownSummary?.file, shownSummary?.downloaded)
              ? downloadControl(shownSummary?.file)
              : undefined
          }
        >
          {engine === "local" && summaryModel && (
            <>
              <div className="mt-2.5 flex items-center gap-3">
                <span className="flex-1 text-[12px] text-sub">{t.settings.models.pickerLabel}</span>
                <Select
                  label={t.settings.models.pickerLabel}
                  value={summaryChoice?.file ?? ""}
                  onChange={(v) => patch({ local_summary_model: v })}
                  options={[
                    { value: "", label: t.settings.models.auto(summaryModel.auto.label) },
                    ...summaryModel.choices.map((c) => ({
                      value: c.file,
                      label: isDownloaded(c.file, c.downloaded)
                        ? `${c.label} · ${c.size}`
                        : `${c.label} · ${c.size} · ${t.settings.models.needsDownload}`,
                    })),
                  ]}
                />
              </div>
              {summaryChoice?.exceeds_tier && (
                <p className="mt-2 text-[12px] text-amber">{t.settings.models.exceedsTier}</p>
              )}
            </>
          )}
        </RadioRow>
        <RadioRow
          name="summary-engine"
          checked={engine === "cloud"}
          onSelect={() => patch({ engine: "cloud" })}
          title={t.settings.engine.cloud.title}
          desc={t.settings.engine.cloud.desc}
          last
        >
          {engine === "cloud" && (
            <div className="mt-3 flex flex-col gap-2.5">
              <div className="flex items-center gap-3">
                <span className="w-[72px] shrink-0 text-[12px] text-sub">{t.settings.engine.provider}</span>
                <div role="radiogroup" aria-label={t.settings.engine.provider} className="flex rounded-ctl border border-border-2 bg-surface-2 p-0.5">
                  {(["anthropic", "openai"] as const).map((p) => (
                    <button
                      key={p}
                      role="radio"
                      aria-checked={provider === p}
                      onClick={() => changeProvider(p)}
                      className={cx(
                        "rounded-tag px-3 py-1 text-[12px] transition-colors",
                        provider === p ? "bg-hover font-semibold text-ink" : "text-sub hover:text-body",
                      )}
                    >
                      {PROVIDER_LABEL[p]}
                    </button>
                  ))}
                </div>
              </div>
              <div className="flex items-center gap-3">
                <span className="w-[72px] shrink-0 text-[12px] text-sub">{t.settings.engine.model}</span>
                <input
                  type="text"
                  value={cfg?.model ?? ""}
                  onChange={(e) => patch({ model: e.target.value })}
                  placeholder={MODEL_PLACEHOLDER[provider]}
                  aria-label={t.settings.engine.model}
                  className="min-w-0 flex-1 rounded-ctl border border-border-2 bg-surface-2 px-3 py-2 font-mono text-[12px] text-body placeholder:text-faint focus:border-brand focus:outline-none"
                />
              </div>
              <div className="flex items-center gap-3">
                <span className="flex w-[72px] shrink-0 items-center gap-1.5 text-[12px] text-sub">
                  {t.settings.engine.apiKey}
                </span>
                <input
                  type="password"
                  value={apiKey}
                  onChange={(e) => setApiKey(e.target.value)}
                  placeholder={keySaved ? t.settings.engine.keySavedPlaceholder : KEY_PLACEHOLDER[provider]}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") void saveKey();
                  }}
                  className="min-w-0 flex-1 rounded-ctl border border-border-2 bg-surface-2 px-3 py-2 font-mono text-[12px] tracking-wide text-body placeholder:text-faint focus:border-brand focus:outline-none"
                />
                <Button size="sm" variant="primary" onClick={() => void saveKey()} disabled={keyBusy || !apiKey.trim()}>
                  {t.common.save}
                </Button>
                {keySaved && (
                  <Button size="sm" variant="secondary" onClick={() => void clearKey()} disabled={keyBusy}>
                    {t.common.delete}
                  </Button>
                )}
              </div>
              {keySaved && (
                <div className="ml-[84px]">
                  <StatusBadge tone="green">{t.settings.engine.keySavedBadge}</StatusBadge>
                </div>
              )}
              <p className="text-[12px] text-amber">{t.settings.engine.cloudNote(PROVIDER_LABEL[provider])}</p>
            </div>
          )}
        </RadioRow>
      </SettingsCard>

      <GroupLabel>{t.settings.models.translationGroup}</GroupLabel>
      <SettingsCard>
        <div className="flex items-center gap-3 px-4 py-3">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] font-semibold text-ink">{t.settings.models.translation}</div>
            <div className="mt-0.5 text-[12px] text-muted">5.7 GB</div>
          </div>
          {isDownloaded(TRANSLATION_MODEL_FILE) ? (
            <span className="text-[12px] text-sub">{t.settings.models.savedBadge}</span>
          ) : (
            downloadControl(TRANSLATION_MODEL_FILE)
          )}
        </div>
      </SettingsCard>

      <ModelStorage downloads={downloads} />
      <SummaryTemplates visible={visible} />
    </section>
  );
}

// ── 保存容量（Issue #225）──
// この Mac にあるモデルの合計と、「整理する」で開く一覧。使用中のモデルは消せない（Rust が判定して断る）。
function ModelStorage({ downloads }: { downloads: Record<string, ModelDownload> }) {
  const { toast } = useApp();
  const { t } = useI18n();
  const [models, setModels] = useState<StoredModel[] | null>(null);
  const [confirm, setConfirm] = useState<ModelRow | null>(null);
  const [busy, setBusy] = useState(false);
  // 取得が終わるたびに読み直す（取得の途中や完了で合計が変わる）。
  const doneKey = Object.values(downloads)
    .map((d) => `${d.file}:${d.status}`)
    .sort()
    .join(",");
  const reload = () => listStoredModels().then(setModels).catch(() => {});
  useEffect(() => {
    void reload();
  }, [doneKey]);

  if (!models) return null;
  const rows = groupModelRows(models);
  const total = rows.reduce((sum, r) => sum + r.bytes, 0);
  const labels = t.settings.models.storage.labels;
  const nameOf = (row: ModelRow) => (row.label === "other" ? row.key : labels[row.label]);

  const remove = async () => {
    if (!confirm?.file || busy) return;
    setBusy(true);
    try {
      const freed = await deleteStoredModel(confirm.file);
      toast(t.settings.models.storage.deleted(nameOf(confirm), formatModelBytes(freed)), "success");
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setBusy(false);
      setConfirm(null);
      void reload();
    }
  };

  return (
    <>
      <GroupLabel>{t.settings.models.storage.group}</GroupLabel>
      <div className="relative rounded-card border border-border bg-surface">
        <div className="flex items-center gap-4 px-4 py-3">
          <div className="min-w-0 flex-1 text-[13px] font-semibold text-ink">
            {t.settings.models.storage.total(formatModelBytes(total))}
          </div>
          {rows.length > 0 && (
            <Popover
              width={300}
              trigger={({ open, toggle }) => (
                <Button
                  size="sm"
                  variant="secondary"
                  aria-expanded={open}
                  aria-haspopup="dialog"
                  onClick={() => {
                    // What is in use follows the chosen models, which can change while Settings is open.
                    if (!open) void reload();
                    toggle();
                  }}
                >
                  {t.settings.models.storage.tidy}
                </Button>
              )}
            >
              {(close) => (
                <ul aria-label={t.settings.models.storage.group} className="-m-1.5">
                  {rows.map((row, i) => (
                    <li
                      key={row.key}
                      className={cx("flex items-center gap-3 px-3 py-[9px]", i < rows.length - 1 && "border-b border-line")}
                    >
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-[13px] text-ink">{nameOf(row)}</div>
                        <div className="mt-px text-[11px] text-muted">
                          {row.partial
                            ? t.settings.models.storage.partial(formatModelBytes(row.bytes))
                            : formatModelBytes(row.bytes)}
                        </div>
                      </div>
                      {row.file ? (
                        <button
                          type="button"
                          aria-label={`${t.settings.models.storage.delete} ${nameOf(row)}`}
                          onClick={() => {
                            close();
                            setConfirm(row);
                          }}
                          className="shrink-0 text-[12px] text-red-light hover:underline"
                        >
                          {t.settings.models.storage.delete}
                        </button>
                      ) : (
                        <span className="shrink-0 text-[12px] text-dim">{t.settings.models.storage.inUse}</span>
                      )}
                    </li>
                  ))}
                </ul>
              )}
            </Popover>
          )}
        </div>
      </div>
      <ConfirmDialog
        open={confirm !== null}
        title={confirm ? t.settings.models.storage.confirmTitle(nameOf(confirm)) : ""}
        body={confirm ? t.settings.models.storage.confirmBody(formatModelBytes(confirm.bytes)) : undefined}
        confirmLabel={t.settings.models.storage.delete}
        busy={busy}
        onConfirm={() => void remove()}
        onCancel={() => setConfirm(null)}
      />
    </>
  );
}

// ── プライバシー ──
function PrivacySection() {
  const { t } = useI18n();
  return (
    <section aria-label={t.settings.nav.privacy}>
      <SettingsCard>
        <div className="px-4 py-4">
          <h2 className="text-[13px] font-semibold text-ink">{t.settings.privacy.storedHere}</h2>
          <p className="mt-2 text-[12px] text-muted">{t.settings.privacy.sentWhen}</p>
          <ul className="mt-1.5 list-disc pl-5 text-[12px] leading-[1.9] text-body marker:text-dim">
            <li>{t.settings.privacy.sendExport}</li>
            <li>{t.settings.privacy.sendAi}</li>
            <li>{t.settings.privacy.sendByok}</li>
          </ul>
        </div>
      </SettingsCard>
    </section>
  );
}

/** ラジオボタンの行。children は選んでいるときだけ出す追加の入力欄。 */
function RadioRow({
  name,
  checked,
  onSelect,
  title,
  desc,
  right,
  children,
  last,
}: {
  name: string;
  checked: boolean;
  onSelect: () => void;
  title: string;
  desc?: string;
  right?: ReactNode;
  children?: ReactNode;
  last?: boolean;
}) {
  return (
    <div className={cx("px-4 py-3", !last && "border-b border-line")}>
      <div className="flex items-center gap-3">
        <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-3">
          <input
            type="radio"
            name={name}
            checked={checked}
            onChange={onSelect}
            className="box-border h-4 w-4 shrink-0 cursor-pointer appearance-none rounded-full border-[1.5px] border-border-3 checked:border-[5px] checked:border-brand checked:bg-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand/50"
          />
          <span className="min-w-0 flex-1">
            <span className="block text-[13px] font-semibold text-ink">{title}</span>
            {desc && <span className="mt-0.5 block text-[12px] text-muted">{desc}</span>}
          </span>
        </label>
        {right}
      </div>
      {children && <div className="ml-7">{children}</div>}
    </div>
  );
}

/** 小さなセレクト（右寄せ）。 */
function Select({
  label,
  value,
  onChange,
  options,
}: {
  label: string;
  value: string;
  onChange: (next: string) => void;
  options: { value: string; label: string }[];
}) {
  return (
    <div className="relative shrink-0">
      <select
        value={value}
        onChange={(e) => onChange(e.target.value)}
        aria-label={label}
        className="max-w-[280px] appearance-none rounded-ctl border border-border-2 bg-surface-2 px-3 py-1.5 pr-8 text-[13px] text-body focus:border-brand focus:outline-none"
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
      <ChevronDownIcon size={14} className="pointer-events-none absolute right-3 top-1/2 -translate-y-1/2 text-faint" />
    </div>
  );
}

export function DownloadControl({ model }: { model: ModelDownload | undefined }) {
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { t } = useI18n();
  if (!model) return <span className="text-[11px] text-muted">{t.common.loading}</span>;
  if (model.status === "ready") return null;
  const busy = starting || model.status === "downloading";
  const percent = Math.min(100, Math.floor(model.downloaded_bytes * 100 / model.size_bytes));
  const start = async () => {
    setStarting(true);
    setError(null);
    try { await startModelDownload(model.file); }
    catch (reason) { setError(String(reason)); }
    finally { setStarting(false); }
  };
  return <div className="max-w-[220px] text-right">
    <Button size="sm" aria-label={`${t.settings.models.fetch} ${model.file}`} disabled={busy} onClick={() => void start()}>
      {busy ? `${t.job.stages.download} · ${percent}%` : model.downloaded_bytes > 0 ? t.common.retry : t.settings.models.fetch}
    </Button>
    {(error || model.error) && <p role="alert" className="mt-1 text-[11px] text-red">{translateError(error || model.error || "", t)}</p>}
  </div>;
}

// ── セレクト行（言語設定など） ──
export function SelectRow({
  title,
  desc,
  value,
  onChange,
  options,
  last,
}: {
  title: string;
  desc?: string;
  value: string;
  onChange: (next: string) => void;
  options: { value: string; label: string }[];
  last?: boolean;
}) {
  return (
    <div className={cx("flex items-center gap-3 px-4 py-3", !last && "border-b border-line")}>
      <div className="min-w-0 flex-1">
        <div className="text-[13px] font-semibold text-ink">{title}</div>
        {desc && <div className="mt-0.5 text-[12px] text-muted">{desc}</div>}
      </div>
      <Select label={title} value={value} onChange={onChange} options={options} />
    </div>
  );
}

// ── トグル行 ──
export function ToggleRow({
  title,
  desc,
  checked,
  onChange,
  last,
}: {
  title: string;
  desc?: string;
  checked: boolean;
  onChange: (next: boolean) => void;
  last?: boolean;
}) {
  return (
    <div className={cx("flex items-center gap-4 px-4 py-3", !last && "border-b border-line")}>
      <div className="min-w-0 flex-1">
        <div className="text-[13px] font-semibold text-ink">{title}</div>
        {desc && <div className="mt-0.5 text-[12px] text-muted">{desc}</div>}
      </div>
      <Toggle checked={checked} onChange={onChange} label={title} />
    </div>
  );
}
