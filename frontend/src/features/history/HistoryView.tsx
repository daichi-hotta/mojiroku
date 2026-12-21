// 履歴 + 検索（Studio 05、2026-12 の UI 見直し）。全文検索 / 一覧 / 名前の変更 / 削除 / ハイライト。
// 行の操作は「…」にまとめ、まだ文字起こししていない録音には「文字起こしする」を出す。
// trim 空 → listRecordings、それ以外 → searchRecordings（250ms デバウンス + レースガード）。
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ReactNode } from "react";
import { useApp } from "@/lib/app";
import { cx } from "@/lib/cx";
import { translateError, useI18n } from "@/i18n";
import {
  deleteRecording,
  listRecordingRows,
  renameRecording,
  searchRecordings,
  transcribeRecording,
  useJobUpdate,
} from "@/lib/tauri";
import { getDiarizePref } from "@/lib/prefs";
import type { RecordingRow, SearchHit } from "@/lib/types";
import { canStartTranscription, formatDateWeekday, formatDurationHuman, recordingState, recordingTitle } from "@/lib/types";
import { Chip, ConfirmDialog, MoreMenu, Spinner } from "@/components/ui";
import { EmptyState, RecordingStateBadge, SourceIcon } from "@/components/composite";
import { CheckIcon, ClockIcon, PencilIcon, SearchIcon, TrashIcon, XIcon } from "@/components/icons";

type Filter = "all" | "week" | "untranscribed";
const WEEK_MS = 7 * 24 * 60 * 60 * 1000;

// FTS5 snippet の [..] マッチ部分を <mark> に。ダーク: 文字=brand-tint / 地=indigo 25%。
function highlight(snippet: string): ReactNode[] {
  const parts: ReactNode[] = [];
  const re = /\[([^\]]*)\]/g;
  let last = 0;
  let key = 0;
  let m: RegExpExecArray | null;
  while ((m = re.exec(snippet)) !== null) {
    if (m.index > last) parts.push(snippet.slice(last, m.index));
    parts.push(
      <mark
        key={key++}
        className="rounded-sm bg-brand/28 px-0.5 text-brand-tint"
      >
        {m[1]}
      </mark>,
    );
    last = re.lastIndex;
  }
  if (last < snippet.length) parts.push(snippet.slice(last));
  return parts;
}

export function HistoryView() {
  const { navigate, toast, refreshRecents } = useApp();
  const { t, lang } = useI18n();
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  // null = 初回ロード中。再検索では null に戻さず前結果を残す（チラつき防止・旧実装踏襲）。
  const [items, setItems] = useState<SearchHit[] | null>(null);
  // 削除は取り消し不可なので確認を一段挟む。pending = 確認中の対象。
  const [pending, setPending] = useState<SearchHit | null>(null);
  const [deleting, setDeleting] = useState(false);
  // タイトルのインライン編集。editing = 編集中の録音 id。
  const [editing, setEditing] = useState<string | null>(null);
  const [editValue, setEditValue] = useState("");
  const [savingRename, setSavingRename] = useState(false);
  const reqId = useRef(0);
  // 状態（処理中・失敗…）と絞り込み用の集計。検索結果にも id で引き当てる（#109）。
  const [rowsById, setRowsById] = useState<Map<string, RecordingRow>>(new Map());

  const searching = query.trim().length > 0;

  const load = useCallback(
    async (q: string) => {
      const my = ++reqId.current;
      try {
        const trimmed = q.trim();
        const [rows, hits] = await Promise.all([
          listRecordingRows(),
          trimmed ? searchRecordings(trimmed) : Promise.resolve(null),
        ]);
        const next: SearchHit[] = hits ?? rows.map((r) => ({ recording: r.recording, snippet: "" }));
        if (my === reqId.current) {
          setRowsById(new Map(rows.map((r) => [r.recording.id, r])));
          setItems(next);
        }
      } catch (e) {
        if (my === reqId.current) toast(translateError(e, t), "error");
      }
    },
    [toast, t],
  );

  // ジョブが終わる・失敗すると状態が変わるので取り直す。
  useJobUpdate((u) => {
    if (u.status !== "running") void load(query);
  });

  // 250ms デバウンス（マウント時の初回 load も兼ねる）。
  useEffect(() => {
    const t = setTimeout(() => load(query), 250);
    return () => clearTimeout(t);
  }, [query, load]);

  const confirmRemove = useCallback(async () => {
    if (!pending) return;
    setDeleting(true);
    try {
      await deleteRecording(pending.recording.id);
      await load(query);
      refreshRecents();
      toast(t.history.deleted, "success");
      setPending(null);
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setDeleting(false);
    }
  }, [pending, load, query, refreshRecents, toast, t]);

  const beginEdit = useCallback((h: SearchHit) => {
    setEditing(h.recording.id);
    setEditValue(h.recording.title ?? "");
  }, []);

  const cancelEdit = useCallback(() => {
    setEditing(null);
    setEditValue("");
  }, []);

  const saveRename = useCallback(
    async (id: string) => {
      if (savingRename) return;
      setSavingRename(true);
      try {
        await renameRecording(id, editValue);
        setEditing(null);
        setEditValue("");
        await load(query);
        refreshRecents();
        toast(t.history.renamed, "success");
      } catch (e) {
        toast(translateError(e, t), "error");
      } finally {
        setSavingRename(false);
      }
    },
    [savingRename, editValue, load, query, refreshRecents, toast, t],
  );

  // まだ文字起こししていない録音を、その場で文字起こしに回す（話者分離は設定の既定に従う）。
  const [transcribing, setTranscribing] = useState<string | null>(null);
  const transcribe = useCallback(
    async (id: string) => {
      if (transcribing) return;
      setTranscribing(id);
      try {
        await transcribeRecording(id, getDiarizePref());
        await load(query);
        refreshRecents();
      } catch (e) {
        toast(translateError(e, t), "error");
      } finally {
        setTranscribing(null);
      }
    },
    [transcribing, load, query, refreshRecents, toast, t],
  );

  // 絞り込みはクライアント側（件数は多くない）。「今週」は直近 7 日。
  const filtered = useMemo(() => {
    const list = items ?? [];
    if (filter === "all") return list;
    if (filter === "week") {
      const since = Date.now() - WEEK_MS;
      return list.filter((h) => new Date(h.recording.created_at).getTime() >= since);
    }
    return list.filter((h) => {
      const row = rowsById.get(h.recording.id);
      return !!row && canStartTranscription(row);
    });
  }, [items, filter, rowsById]);

  const count = filtered.length;

  return (
    <div className="mx-auto flex max-w-[840px] flex-col gap-0 px-8 py-8">
      <h1 className="mb-4 text-[18px] font-bold text-ink">{t.history.title}</h1>

      {/* 検索バー */}
      <div className="flex items-center gap-2.5 rounded-ctl border border-border-3 bg-surface-2 px-4 py-3">
        <SearchIcon size={16} className="shrink-0 text-faint" />
        <input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t.history.searchPlaceholder}
          className="min-w-0 flex-1 bg-transparent text-[14px] text-ink outline-none placeholder:text-faint"
        />
        {query && (
          <button
            onClick={() => setQuery("")}
            aria-label={t.history.clearSearch}
            className="shrink-0 text-dim transition-colors hover:text-body"
          >
            <XIcon size={16} />
          </button>
        )}
      </div>

      {/* フィルタ chip */}
      <div className="my-4 flex items-center gap-1.5">
        <Chip active={filter === "all"} onClick={() => setFilter("all")}>
          {t.history.filters.all}
        </Chip>
        <Chip active={filter === "week"} onClick={() => setFilter("week")}>
          {t.history.filters.week}
        </Chip>
        <Chip active={filter === "untranscribed"} onClick={() => setFilter("untranscribed")}>
          {t.history.filters.untranscribed}
        </Chip>
        {items && count > 0 && (
          <span className="ml-auto self-center font-mono text-[11px] text-dim tnum">
            {searching ? t.history.countMatch(count) : t.history.count(count)}
          </span>
        )}
      </div>

      {/* 結果リスト */}
      {items === null ? (
        <div className="flex items-center justify-center gap-2 py-16 text-[13px] text-muted">
          <Spinner size={16} /> {t.common.loading}
        </div>
      ) : count === 0 ? (
        <EmptyState
          icon={<ClockIcon size={28} />}
          title={
            searching
              ? t.history.empty.noMatch(query.trim())
              : filter !== "all" && (items?.length ?? 0) > 0
                ? t.history.empty.noneFiltered
                : t.history.empty.none
          }
          hint={searching || filter !== "all" ? undefined : t.history.empty.hint}
        />
      ) : (
        <div className="flex flex-col gap-2.5">
          {filtered.map((h) => {
            const r = h.recording;
            const isEditing = editing === r.id;
            const row = rowsById.get(r.id);
            const state = row ? recordingState(row) : null;
            return (
              <div
                key={r.id}
                onClick={() => {
                  if (!isEditing) navigate({ view: "detail", id: r.id });
                }}
                className={cx(
                  "group relative rounded-card border bg-surface px-[17px] py-[15px] transition-colors",
                  isEditing
                    ? "cursor-default border-brand/60 ring-[3px] ring-brand/16"
                    : "cursor-pointer border-border hover:bg-hover",
                )}
              >
                <div className="flex items-center justify-between gap-3">
                  <div className="flex min-w-0 flex-1 items-center gap-2">
                    <SourceIcon type={r.source_type} />
                    {isEditing ? (
                      // 行の形はそのまま、タイトルの場所で書き換える（枠つきの入力欄にしない）。
                      <input
                        autoFocus
                        onFocus={(e) => e.currentTarget.select()}
                        value={editValue}
                        aria-label={t.history.renameTitle}
                        onChange={(e) => setEditValue(e.target.value)}
                        onClick={(e) => e.stopPropagation()}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            void saveRename(r.id);
                          } else if (e.key === "Escape") {
                            e.preventDefault();
                            cancelEdit();
                          }
                        }}
                        placeholder={recordingTitle({ ...r, title: null }, lang)}
                        className="min-w-0 flex-1 bg-transparent text-[14px] font-semibold text-ink caret-brand outline-none selection:bg-brand/38"
                        // カードの紫の枠がフォーカスの印なので、全体の focus-visible の枠は出さない。
                        style={{ outline: "none" }}
                      />
                    ) : (
                      // 行全体はマウスで押せる。キーボードではタイトルのボタンで開く。
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          navigate({ view: "detail", id: r.id });
                        }}
                        className="min-w-0 truncate text-left text-[14px] font-semibold text-ink"
                      >
                        {recordingTitle(r, lang)}
                      </button>
                    )}
                  </div>
                  <div className="flex shrink-0 items-center gap-2">
                    {!isEditing && row && canStartTranscription(row) && (
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          void transcribe(r.id);
                        }}
                        disabled={transcribing !== null}
                        className="mr-2 inline-flex shrink-0 items-center gap-1 rounded-tag border border-brand/40 bg-brand/12 px-2 py-0.5 text-[11px] font-medium text-brand-light transition-colors hover:bg-brand/20 disabled:opacity-50"
                      >
                        {transcribing === r.id && <Spinner size={10} />}
                        {t.history.transcribe}
                      </button>
                    )}
                    {/* 処理中・失敗・発話なしだけ印を出す（「要約あり」は出さない）。 */}
                    {!isEditing && state && state !== "untranscribed" && state !== "summarized" && (
                      <RecordingStateBadge state={state} />
                    )}
                    <span className="flex items-center gap-2.5">
                      <span className="text-[12px] text-sub">{formatDateWeekday(r.created_at, lang)}</span>
                      <span className="inline-flex items-center gap-1 rounded-full border border-border-2 bg-surface-2 px-2 py-0.5 text-[11px] text-sub tnum">
                        <ClockIcon size={11} />
                        {formatDurationHuman(r.duration_ms, lang)}
                      </span>
                    </span>
                    {isEditing ? (
                      <span className="ml-1.5 flex items-center gap-1.5">
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            void saveRename(r.id);
                          }}
                          disabled={savingRename}
                          aria-label={t.common.save}
                          title={t.common.save}
                          className="bg-brand-gradient flex h-7 w-7 items-center justify-center rounded-full text-on-brand disabled:opacity-50"
                        >
                          {savingRename ? <Spinner size={14} /> : <CheckIcon size={15} />}
                        </button>
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            cancelEdit();
                          }}
                          disabled={savingRename}
                          aria-label={t.common.cancel}
                          title={t.common.cancel}
                          className="flex h-7 w-7 items-center justify-center rounded-full border border-border-3 bg-surface-2 text-muted transition-colors hover:text-body disabled:opacity-50"
                        >
                          <XIcon size={14} />
                        </button>
                      </span>
                    ) : (
                      <MoreMenu
                        items={[
                          { label: t.history.rename, icon: <PencilIcon size={14} />, onSelect: () => beginEdit(h) },
                          { label: t.common.delete, icon: <TrashIcon size={14} />, danger: true, onSelect: () => setPending(h) },
                        ]}
                      />
                    )}
                  </div>
                </div>
                {h.snippet && !isEditing && (
                  <div className="mt-2 text-[13px] leading-[1.6] text-muted">
                    {highlight(h.snippet)}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      <ConfirmDialog
        open={pending !== null}
        title={t.history.deleteConfirmTitle}
        body={
          pending
            ? t.history.deleteConfirmBody(recordingTitle(pending.recording, lang))
            : undefined
        }
        busy={deleting}
        cancelLabel={t.history.keep}
        onConfirm={confirmRemove}
        onCancel={() => setPending(null)}
      />
    </div>
  );
}
