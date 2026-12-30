// Custom summary templates in AI model settings.
import { useEffect, useState } from "react";
import { useApp } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import { addSummaryTemplate, deleteSummaryTemplate, listSummaryTemplates, updateSummaryTemplate } from "@/lib/tauri";
import type { CustomTemplate, SummaryTemplate } from "@/lib/types";
import { useUnsavedText } from "@/lib/unsavedText";
import { Button, ConfirmDialog, Modal, ModalHeader } from "@/components/ui";
import { onRestored } from "@/features/backup/backupWork";
import { GroupLabel, SettingsCard } from "../SettingsView";

const NAME_MAX = 40;
const FIELD =
  "w-full rounded-ctl border border-border-2 bg-surface-2 px-3 py-2 text-[13px] text-body focus:border-brand focus:outline-none";

type Draft = { id?: string; name: string; prompt: string };

export function SummaryTemplates({ visible }: { visible: boolean }) {
  const { toast } = useApp();
  const { t } = useI18n();
  const tt = t.settings.models.templates;
  const [list, setList] = useState<{ builtin: SummaryTemplate[]; custom: CustomTemplate[] } | null>(null);
  const [listError, setListError] = useState<unknown>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  useUnsavedText(draft !== null);
  const [saveError, setSaveError] = useState<unknown>(null);
  const [confirm, setConfirm] = useState<CustomTemplate | null>(null);
  // Serialize saves and deletes. Keep form and confirmation separate.
  const [busy, setBusy] = useState(false);

  const reload = () => listSummaryTemplates().then((l) => (setList(l), setListError(null)), setListError);
  useEffect(() => void reload(), []);
  useEffect(() => onRestored(() => void reload()), []);
  // Reload on each opening because hidden sections stay mounted.
  useEffect(() => {
    if (visible) listSummaryTemplates().then((l) => (setList(l), setListError(null)), () => {});
  }, [visible]);
  // Remove templates deleted elsewhere.
  const reloadIfGone = (e: unknown) => {
    if (String(e).startsWith("error.template.not_found")) void reload();
  };

  const open = (d: Draft) => (setSaveError(null), setDraft(d));
  // Limit names to 40 Unicode code points.
  const duplicate = (src: { name: string; prompt: string }) => {
    const keep = NAME_MAX - Array.from(tt.copyName("")).length;
    open({ name: tt.copyName(Array.from(src.name).slice(0, keep).join("")), prompt: src.prompt });
  };
  const close = () => !busy && setDraft(null);

  const save = async () => {
    if (!draft) return;
    setBusy(true);
    setSaveError(null);
    try {
      const [name, prompt] = [draft.name.trim(), draft.prompt.trim()];
      await (draft.id ? updateSummaryTemplate(draft.id, name, prompt) : addSummaryTemplate(name, prompt));
      setDraft(null);
      await reload();
    } catch (e) {
      setSaveError(e);
      reloadIfGone(e);
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!confirm) return;
    setBusy(true);
    try {
      await deleteSummaryTemplate(confirm.id);
      await reload();
    } catch (e) {
      toast(translateError(e, t), "error");
      reloadIfGone(e);
    } finally {
      setBusy(false);
      setConfirm(null);
    }
  };

  const action = (label: string, name: string, onClick: () => void, danger = false) => (
    <Button size="sm" variant={danger ? "danger" : "ghost"} aria-label={`${label} ${name}`} onClick={onClick}>
      {label}
    </Button>
  );
  const row = (tpl: CustomTemplate, builtin: boolean) => (
    <li key={tpl.id} className="flex items-center gap-2 border-b border-border px-4 py-2.5 last:border-b-0">
      <span className="min-w-0 flex-1 truncate text-[13px] text-ink">{tpl.name}</span>
      {builtin && <span className="text-[12px] text-dim">{tt.builtin}</span>}
      {!builtin && action(tt.edit, tpl.name, () => open({ ...tpl }))}
      {action(tt.duplicate, tpl.name, () => duplicate(tpl))}
      {!builtin && action(t.common.delete, tpl.name, () => setConfirm(tpl), true)}
    </li>
  );
  const ready = !!draft?.name.trim() && !!draft.prompt.trim() && !busy;

  return (
    <>
      <GroupLabel>{tt.group}</GroupLabel>
      <p className="mb-2 ml-0.5 text-[12px] text-muted">{tt.localNote}</p>
      <SettingsCard>
        {listError ? (
          <p role="alert" className="px-4 py-3 text-[12px] text-red">{translateError(listError, t)}</p>
        ) : (
          <ul aria-label={tt.group}>
            {list?.builtin.map((b) => row(b, true))}
            {list?.custom.map((c) => row(c, false))}
          </ul>
        )}
      </SettingsCard>
      {list && !listError && (
        <Button size="sm" className="mt-2" onClick={() => open({ name: "", prompt: "" })}>
          {tt.add}
        </Button>
      )}

      <Modal open={draft !== null} onClose={close} width={560}>
        <ModalHeader title={draft?.id ? tt.editTitle : tt.add} onClose={close} />
        <div className="flex flex-col gap-3 px-5 py-4 text-[12px] text-sub">
          <label className="flex flex-col gap-1">
            {tt.name}
            <input
              value={draft?.name ?? ""}
              onChange={(e) => setDraft((d) => d && { ...d, name: e.target.value })}
              className={FIELD}
            />
          </label>
          <label className="flex flex-col gap-1">
            {tt.prompt}
            <textarea
              value={draft?.prompt ?? ""}
              rows={8}
              onChange={(e) => setDraft((d) => d && { ...d, prompt: e.target.value })}
              className={FIELD}
            />
          </label>
          {saveError !== null && <p role="alert" className="text-red">{translateError(saveError, t)}</p>}
        </div>
        <div className="flex justify-end gap-2 border-t border-border px-5 py-3">
          <Button size="sm" variant="ghost" disabled={busy} onClick={close}>
            {t.common.cancel}
          </Button>
          <Button size="sm" variant="primary" disabled={!ready} onClick={() => void save()}>
            {t.common.save}
          </Button>
        </div>
      </Modal>
      <ConfirmDialog
        open={confirm !== null}
        title={confirm ? tt.confirmTitle(confirm.name) : ""}
        body={tt.confirmBody}
        busy={busy}
        onConfirm={() => void remove()}
        onCancel={() => setConfirm(null)}
      />
    </>
  );
}
