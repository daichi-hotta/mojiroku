// Local speaker library (ADR-0018).
import { useEffect, useState } from "react";
import { onRestored } from "@/features/backup/backupWork";
import { useApp } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import { speakerInk } from "@/lib/types";
import { useUnsavedText } from "@/lib/unsavedText";
import { ConfirmDialog, MoreMenu, Spinner } from "@/components/ui";
import { CheckIcon, PencilIcon, TrashIcon, UsersIcon, XIcon } from "@/components/icons";
import {
  listSpeakerLibrary,
  renameSpeakerLibrary,
  deleteSpeakerLibrary,
  type LibrarySpeaker,
} from "@/lib/tauri";

/** 32 px circular avatar colored by ID. */
function Avatar({ id, initial }: { id: string; initial: string }) {
  return (
    <span
      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full text-[12px] font-semibold text-on-brand"
      style={{ background: speakerInk(id).dot }}
    >
      {initial}
    </span>
  );
}

export function SpeakersView() {
  const { navigate, toast } = useApp();
  const { t } = useI18n();
  const [library, setLibrary] = useState<LibrarySpeaker[]>([]);
  const [loading, setLoading] = useState(true);
  const [editing, setEditing] = useState<string | null>(null);
  useUnsavedText(editing !== null);
  const [draft, setDraft] = useState("");
  const [saving, setSaving] = useState(false);
  const [pending, setPending] = useState<LibrarySpeaker | null>(null);
  const [deleting, setDeleting] = useState(false);

  const reload = async () => {
    try {
      setLibrary(await listSpeakerLibrary());
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => {
    void reload();
    return onRestored(() => void reload());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const beginEdit = (v: LibrarySpeaker) => {
    setEditing(v.id);
    setDraft(v.name);
  };

  const saveRename = async (v: LibrarySpeaker) => {
    const name = draft.trim();
    if (!name || name === v.name) {
      setEditing(null);
      return;
    }
    setSaving(true);
    try {
      await renameSpeakerLibrary(v.id, name);
      setEditing(null);
      await reload();
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setSaving(false);
    }
  };

  const remove = async () => {
    if (!pending) return;
    setDeleting(true);
    try {
      await deleteSpeakerLibrary(pending.id);
      setPending(null);
      await reload();
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setDeleting(false);
    }
  };

  return (
    <div className="mx-auto flex max-w-[720px] flex-col gap-5 px-8 py-7">
      <header className="flex items-center gap-2.5">
        <UsersIcon size={20} className="text-brand-light" />
        <h1 className="text-[18px] font-bold text-ink">{t.speakers.title}</h1>
      </header>

      {loading ? (
        <p className="text-[12px] text-muted">{t.common.loading}</p>
      ) : library.length === 0 ? (
        <div className="flex flex-col items-center gap-2 rounded-card border border-dashed border-border px-6 py-12 text-center">
          <UsersIcon size={22} className="text-muted" />
          <p className="text-[14px] font-semibold text-ink">{t.speakers.emptyTitle}</p>
          <p className="text-[12px] leading-relaxed text-muted">{t.speakers.emptyBody}</p>
        </div>
      ) : (
        <ul className="rounded-card border border-border bg-surface">
          {library.map((v, i) => {
            const isEditing = editing === v.id;
            return (
              <li
                key={v.id}
                className={
                  // Keep menus visible even with one row.
                  "flex items-center gap-3 px-3.5 py-2.5 first:rounded-t-card last:rounded-b-card " +
                  (i > 0 ? "border-t border-border " : "") +
                  (isEditing ? "bg-brand/[0.06] ring-[3px] ring-inset ring-brand/16" : "")
                }
              >
                <Avatar id={v.id} initial={v.name.slice(0, 1)} />
                {isEditing ? (
                  <input
                    autoFocus
                    onFocus={(e) => e.currentTarget.select()}
                    value={draft}
                    aria-label={t.speakers.nameLabel}
                    onChange={(e) => setDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        void saveRename(v);
                      } else if (e.key === "Escape") {
                        e.preventDefault();
                        setEditing(null);
                      }
                    }}
                    className="min-w-0 flex-1 bg-transparent text-[14px] font-semibold text-ink caret-brand outline-none selection:bg-brand/38"
                    // Use the purple row border for focus.
                    style={{ outline: "none" }}
                  />
                ) : (
                  <span className="min-w-0 flex-1 truncate text-[14px] font-semibold text-ink">{v.name}</span>
                )}
                {isEditing ? (
                  <span className="flex items-center gap-1.5">
                    <button
                      onClick={() => void saveRename(v)}
                      disabled={saving}
                      aria-label={t.common.save}
                      title={t.common.save}
                      className="bg-brand-gradient flex h-7 w-7 items-center justify-center rounded-full text-on-brand disabled:opacity-50"
                    >
                      {saving ? <Spinner size={14} /> : <CheckIcon size={15} />}
                    </button>
                    <button
                      onClick={() => setEditing(null)}
                      disabled={saving}
                      aria-label={t.common.cancel}
                      title={t.common.cancel}
                      className="flex h-7 w-7 items-center justify-center rounded-full border border-border-3 bg-surface-2 text-muted transition-colors hover:text-body disabled:opacity-50"
                    >
                      <XIcon size={14} />
                    </button>
                  </span>
                ) : (
                  <>
                    {v.identified_count > 0 ? (
                      <button
                        onClick={() => navigate({ view: "history", person: { id: v.id, name: v.name } })}
                        title={t.speakers.showRecordings(v.name)}
                        aria-label={`${t.speakers.recordingCount(v.identified_count)}: ${t.speakers.showRecordings(v.name)}`}
                        className="shrink-0 rounded px-1 text-[12px] text-sub underline decoration-border-3 underline-offset-2 transition-colors tnum hover:text-ink"
                      >
                        {t.speakers.recordingCount(v.identified_count)}
                      </button>
                    ) : (
                      <span className="shrink-0 px-1 text-[12px] text-sub tnum">{t.speakers.recordingCount(0)}</span>
                    )}
                    <MoreMenu
                      items={[
                        { label: t.speakers.rename, icon: <PencilIcon size={14} />, onSelect: () => beginEdit(v) },
                        {
                          label: t.common.delete,
                          icon: <TrashIcon size={14} />,
                          danger: true,
                          onSelect: () => setPending(v),
                        },
                      ]}
                    />
                  </>
                )}
              </li>
            );
          })}
        </ul>
      )}

      <ConfirmDialog
        open={pending !== null}
        title={t.speakers.deleteTitle}
        body={t.speakers.deleteBody}
        confirmLabel={t.speakers.deleteConfirm}
        cancelLabel={t.speakers.keep}
        busy={deleting}
        onConfirm={() => void remove()}
        onCancel={() => setPending(null)}
      />
    </div>
  );
}
