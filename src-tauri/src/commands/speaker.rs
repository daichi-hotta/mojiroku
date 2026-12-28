//! Speaker names and cross-meeting library matches.

use super::*;
use tauri::State;

/// Update a speaker's display name.
#[tauri::command]
pub(crate) fn rename_speaker(
    store: State<'_, SqliteStore>,
    recording_id: String,
    speaker_id: String,
    display_name: Option<String>,
) -> Result<(), String> {
    // Treat blank names as NULL to restore the default.
    let name = display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    store
        .rename_speaker(&recording_id, &speaker_id, name)
        .map_err(|e| e.to_string())
}

/// Correct one turn's speaker (Issue #19).
///
/// Use the segment index returned by get_recording.
///
/// Unlike renaming a whole cluster, change only this turn.
///
/// Report whether the assignment actually changed.
#[tauri::command]
pub(crate) fn set_segment_speaker(
    store: State<'_, SqliteStore>,
    recording_id: String,
    segment_idx: u32,
    speaker_id: Option<String>,
) -> Result<mojiroku_core::store::SegmentSpeakerChange, String> {
    let sid = speaker_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    store
        .set_segment_speaker(&recording_id, segment_idx, sid)
        .map_err(core_err)
}

/// Move one turn to a newly created speaker.
///
/// Core creates the speaker, moves the turn and marks summaries stale in one transaction.
#[tauri::command]
pub(crate) fn set_segment_new_speaker(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    recording_id: String,
    segment_idx: u32,
) -> Result<mojiroku_core::Speaker, String> {
    let lang = mojiroku_core::lang::Lang::from_code(load_settings(&app)?.effective_language());
    store
        .set_segment_new_speaker(&recording_id, segment_idx, lang)
        .map_err(core_err)
}

/// Join two speakers who are the same person: `from` goes away and `into` stays (Issue #602).
///
/// Core refuses it while a job runs on the recording, as for the other corrections.
#[tauri::command]
pub(crate) fn merge_speakers(
    store: State<'_, SqliteStore>,
    recording_id: String,
    from: String,
    into: String,
) -> Result<(), String> {
    store
        .merge_speakers(&recording_id, &from, &into)
        .map_err(core_err)
}

// Cross-meeting speaker library (ADR-0018)

/// List local people alphabetically with match counts.
#[tauri::command]
pub(crate) fn list_speaker_library(
    store: State<'_, SqliteStore>,
) -> Result<Vec<mojiroku_core::store::LibrarySpeaker>, String> {
    store.list_library_speakers().map_err(|e| e.to_string())
}

/// Register a person and return the new ID.
#[tauri::command]
pub(crate) fn add_speaker_to_library(
    store: State<'_, SqliteStore>,
    name: String,
) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("error.speaker.name_empty".into());
    }
    let id = uuid::Uuid::new_v4().to_string();
    store
        .add_library_speaker(&id, name)
        .map_err(|e| e.to_string())?;
    Ok(id)
}

/// Rename a registered person.
#[tauri::command]
pub(crate) fn rename_speaker_library(
    store: State<'_, SqliteStore>,
    id: String,
    name: String,
) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("error.speaker.name_empty".into());
    }
    store
        .rename_library_speaker(&id, name)
        .map_err(|e| e.to_string())
}

/// Delete a person and cascade to links.
#[tauri::command]
pub(crate) fn delete_speaker_library(
    store: State<'_, SqliteStore>,
    id: String,
) -> Result<(), String> {
    store.delete_library_speaker(&id).map_err(|e| e.to_string())
}

/// Suggest library matches for each recorded speaker.
#[tauri::command]
pub(crate) fn identify_speakers(
    store: State<'_, SqliteStore>,
    recording_id: String,
) -> Result<Vec<mojiroku_core::store::SpeakerMatchSuggestion>, String> {
    store
        .identify_speakers(&recording_id)
        .map_err(|e| e.to_string())
}

/// Confirm a match between a recording speaker and a person.
#[tauri::command]
pub(crate) fn link_speaker(
    store: State<'_, SqliteStore>,
    recording_id: String,
    speaker_id: String,
    library_id: String,
    confidence: f64,
) -> Result<(), String> {
    store
        .link_speaker(&recording_id, &speaker_id, &library_id, confidence)
        .map_err(|e| e.to_string())
}

/// Reject a match, clear its name and prevent automatic naming from putting that person
/// back in this recording (Issue #227, ADR-0058).
#[tauri::command]
pub(crate) fn reject_speaker_match(
    store: State<'_, SqliteStore>,
    recording_id: String,
    speaker_id: String,
) -> Result<(), String> {
    store
        .reject_speaker_match(&recording_id, &speaker_id)
        .map_err(|e| e.to_string())
}

/// Unlink a speaker from the library.
#[tauri::command]
pub(crate) fn unlink_speaker(
    store: State<'_, SqliteStore>,
    recording_id: String,
    speaker_id: String,
) -> Result<(), String> {
    store
        .unlink_speaker(&recording_id, &speaker_id)
        .map_err(|e| e.to_string())
}
