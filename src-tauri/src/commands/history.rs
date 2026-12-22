//! 履歴コマンド（一覧・全文検索・詳細・削除・改名）。

use super::*;
use tauri::State;

/// 履歴一覧（created_at 降順）。
#[tauri::command]
pub(crate) fn list_recordings(
    store: State<'_, SqliteStore>,
) -> Result<Vec<mojiroku_core::Recording>, String> {
    store.list_recordings().map_err(|e| e.to_string())
}

/// 履歴一覧を状態つきで（文字起こし・話者・要約の有無と直近ジョブ・Issue #109）。
#[tauri::command]
pub(crate) fn list_recording_rows(
    store: State<'_, SqliteStore>,
) -> Result<Vec<mojiroku_core::store::RecordingRow>, String> {
    store.list_recording_rows().map_err(|e| e.to_string())
}

/// 履歴の全文検索（title + 本文）。空クエリは呼び出し側で list_recordings に切替える前提。
#[tauri::command]
pub(crate) fn search_recordings(
    store: State<'_, SqliteStore>,
    query: String,
) -> Result<Vec<mojiroku_core::store::SearchHit>, String> {
    store.search_recordings(&query).map_err(|e| e.to_string())
}

/// 履歴詳細（文字起こし＋全要約）。無ければ null。
#[tauri::command]
pub(crate) fn get_recording(
    store: State<'_, SqliteStore>,
    id: String,
) -> Result<Option<mojiroku_core::store::RecordingDetail>, String> {
    store.get_recording_detail(&id).map_err(|e| e.to_string())
}

/// 履歴 1 件削除（FK CASCADE で関連も削除）。録音原本があれば一緒に消す。
#[tauri::command]
pub(crate) fn delete_recording(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    id: String,
) -> Result<(), String> {
    // 原本の削除は id の前方一致（belongs_to_recording）なので、UUID 以外の id では他の録音の
    // ファイルまで一致しうる。DB にもファイルにも触れる前に拒否する。
    if !is_recording_id(&id) {
        return Err("error.recording.not_found".to_string());
    }
    store.delete_recording(&id).map_err(|e| e.to_string())?;
    // 録音原本（recordings/<id>.*）を best-effort で削除（孤立防止）。
    // file 取込=<id>.<元拡張子> / mic・結合ミックス=<id>.wav に加え、会議のデュアルトラック原本
    // <id>-mic.wav / <id>-system.wav（native rate・大容量）も消す（belongs_to_recording 参照）。
    if let Ok(rec_dir) = resolve_recordings_dir(&app) {
        if let Ok(entries) = std::fs::read_dir(&rec_dir) {
            for entry in entries.flatten() {
                if entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| belongs_to_recording(n, &id))
                {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
    Ok(())
}

/// recordings/ 内のファイル名が録音 `id` の原本かを判定する。
/// `<id>.<ext>`（file 取込・mic・会議の結合ミックス）と `<id>-mic.wav` / `<id>-system.wav`
/// （会議のトラック別原本）の両系統を対象にする。id は 36 文字 UUID 固定なので、別録音の
/// `<id2>.wav`（37 文字目は必ず `.`）が `<id>-` に一致することはなく、prefix 衝突は起きない。
fn belongs_to_recording(name: &str, id: &str) -> bool {
    name.starts_with(&format!("{id}.")) || name.starts_with(&format!("{id}-"))
}

/// 録音 id が `Uuid::new_v4().to_string()` の形（小文字・ハイフン区切りの 36 文字）か。
/// `Uuid::parse_str` は波括弧つき・ハイフン無し・`urn:uuid:` も受け付けるので、正規形と一致まで確かめる。
pub(super) fn is_recording_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|u| u.hyphenated().to_string() == id)
}

/// 録音タイトルを変更する。`title` が null/空白なら既定の「無題」表示へ戻す（NULL）。
/// 全文検索（rec_fts）も同期されるので履歴検索と整合する。
#[tauri::command]
pub(crate) fn rename_recording(
    store: State<'_, SqliteStore>,
    id: String,
    title: Option<String>,
) -> Result<(), String> {
    store
        .rename_recording(&id, title.as_deref())
        .map_err(|e| e.to_string())
}

/// 発言 1 件の本文を書き換える（文字起こしの手動訂正・Issue #294）。
///
/// `segment_idx` は `get_recording` が返す `Segment.idx`。整形・検索の同期・要約の stale 化は
/// コア側で 1 トランザクション。戻り値は「実際に変えたか」（同じ本文なら `false`）。
///
/// この録音の議事録・要約を `summarize` で作成中なら `error.segment.busy` で拒否する。
/// `summarize` はジョブではない（`jobs` 表に行を作らない）ので、コア側のジョブ判定には入らない。
/// 通すと、直す前の本文から作った要約が stale でないまま保存される。
#[tauri::command]
pub(crate) fn update_segment_text(
    store: State<'_, SqliteStore>,
    cancels: State<'_, super::transcription::SummarizeCancels>,
    recording_id: String,
    segment_idx: u32,
    text: String,
) -> Result<bool, String> {
    if cancels.0.is_running(&recording_id) {
        return Err("error.segment.busy".to_string());
    }
    store
        .update_segment_text(&recording_id, segment_idx, &text)
        .map_err(core_err)
}

#[cfg(test)]
mod tests {
    use super::{belongs_to_recording, is_recording_id};

    #[test]
    fn is_recording_id_accepts_only_canonical_uuids() {
        assert!(is_recording_id("11111111-1111-4111-8111-111111111111"));
        assert!(is_recording_id(&uuid::Uuid::new_v4().to_string()));
        // 前方一致で他の録音に当たりうる短い id・空文字・パス区切りは拒否する。
        assert!(!is_recording_id(""));
        assert!(!is_recording_id("11111111"));
        assert!(!is_recording_id("../11111111-1111-4111-8111-111111111111"));
        // parse_str が受け付ける別表記も拒否する（原本のファイル名は正規形だけ）。
        assert!(!is_recording_id("11111111111141118111111111111111"));
        assert!(!is_recording_id("{11111111-1111-4111-8111-111111111111}"));
        assert!(!is_recording_id(
            "urn:uuid:11111111-1111-4111-8111-111111111111"
        ));
        assert!(!is_recording_id("AAAAAAAA-1111-4111-8111-111111111111"));
    }

    #[test]
    fn belongs_to_recording_matches_all_track_wavs_without_collision() {
        let id = "11111111-1111-4111-8111-111111111111";
        let other = "22222222-2222-4222-8222-222222222222";
        // 会議の 3 本（結合ミックス＋トラック別）＋ file 取込がすべて一致する。
        assert!(belongs_to_recording(&format!("{id}.wav"), id));
        assert!(belongs_to_recording(&format!("{id}-mic.wav"), id));
        assert!(belongs_to_recording(&format!("{id}-system.wav"), id));
        assert!(belongs_to_recording(&format!("{id}.m4a"), id));
        // 別録音のファイルは巻き込まない（UUID なので prefix 衝突しない）。
        assert!(!belongs_to_recording(&format!("{other}.wav"), id));
        assert!(!belongs_to_recording(&format!("{other}-mic.wav"), id));
    }
}
