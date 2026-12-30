// Tauri commands. See https://tauri.app/develop/calling-rust/
//
// Group implementations by domain under commands/.

mod audio;
mod calls;
mod commands;
#[cfg(target_os = "macos")]
mod data_folder;
#[cfg(not(target_os = "macos"))]
#[path = "data_folder_windows.rs"]
mod data_folder;
mod dictation;
#[cfg_attr(not(windows), allow(dead_code))] // only Windows starts it
mod first_use;
mod jobs;
mod line_translation;
mod live_stt;
mod live_translation;
mod live_translator;
mod meeting_language;
mod mic;
mod model_downloads;
mod oauth;
#[cfg(target_os = "macos")]
mod quit;
mod saving;
mod scheduler;
mod secrets;
mod settings;
mod shortcuts;
mod smaller_tracks;
mod system_audio;
mod transcript_translation;
mod translation_history;
mod tray;

#[cfg(target_os = "macos")]
use mojiroku_core::app_data;
use mojiroku_core::store::SqliteStore;
use tauri::Manager;

/// Skip update checks only for CI app runs.
const NO_UPDATE_CHECK: &str = "MOJIROKU_NO_UPDATE_CHECK";

fn set_up_dictation(app: &tauri::App) {
    app.manage(dictation::DictationState::default());
    app.manage(dictation::history::AgainCancels::default());
    dictation::setup(app.handle());
    #[cfg(target_os = "macos")]
    if let Some(data) = app.try_state::<data_folder::DataFolder>() {
        if data.move_open {
            // For the other permissions too, whose dialogs come from macOS.
            let quit = std::thread::spawn(dictation::guide::quit_system_settings);
            let path = data.path.clone();
            dictation::ask_for_access_again(app.handle(), move || {
                std::thread::spawn(move || {
                    // If System Settings did not quit, the next start tries again.
                    if !quit.join().unwrap_or(false) {
                        return;
                    }
                    if let Err(e) = app_data::finish_move(&path) {
                        eprintln!("[data-folder] the next start tells the user again: {e}");
                    }
                });
            });
        }
    }
}

/// Keeps the sidecars from calling into a Vulkan library that is not there: the library comes with the
/// graphics driver, and a call without it ends the process. They get the environment of the app. The
/// whisper.cpp in this process looks for the library itself (`ggml-backend-reg.cpp`).
#[cfg(windows)]
fn without_vulkan_driver() {
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let library = std::path::Path::new(&system).join(r"System32\vulkan-1.dll");
    if !library.is_file() {
        std::env::set_var("GGML_DISABLE_VULKAN", "1");
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    without_vulkan_driver();
    let context = tauri::generate_context!();
    secrets::use_bundle_id(&context.config().identifier);
    // Before the first window: WebKit opens its folder with it.
    let data = data_folder::prepare(&context.config().identifier);
    let mut builder = tauri::Builder::default();
    // First of all: a second copy ends here and only shows the window of the one that runs. macOS does
    // that itself.
    #[cfg(windows)]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show_main(app);
        }));
    }
    if let Some(data) = data {
        builder = builder.manage(data);
    }
    if std::env::var(NO_UPDATE_CHECK).as_deref() == Ok("1") {
        // Omit the plugin so frontend update checks fail safely.
        eprintln!("[updater] {NO_UPDATE_CHECK}=1 のため更新を確認しない");
    } else if !cfg!(windows) {
        // In-app updates through Tauri v2. On Windows the Microsoft Store does this (ADR-0087), so the app
        // asks nobody for a new version there.
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    builder
        // Keys that work in other apps: to dictate (ADR-0065), and to start and stop a recording.
        .plugin(shortcuts::plugin())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        // Read macOS version and architecture for feedback.
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_process::init())
        // Prompt to record when meetings begin (ADR-0026).
        .plugin(tauri_plugin_notification::init())
        // Closing the window leaves the app in the menu bar (ADR-0026).
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(|app| {
            // Fail startup if the history database cannot open.
            let data_dir = commands::resolve_app_data_dir(app.handle())?;
            std::fs::create_dir_all(&data_dir)?;
            let store = SqliteStore::open(&data_dir.join("mojiroku.db"))?;
            app.manage(store);
            app.manage(mic::MicState::new());
            app.manage(system_audio::SystemAudioState::new());
            app.manage(live_stt::LiveSttState::new());
            app.manage(meeting_language::MeetingLanguageState::default());
            app.manage(live_translation::LiveTranslationState::default());
            app.manage(model_downloads::ModelDownloadsState::default());
            app.manage(model_downloads::ModelReservations::default());
            app.manage(commands::transcription::SummarizeCancels::default());
            app.manage(commands::ask::AskCancels::default());
            app.manage(commands::backup::BackupState::default());
            let _ = std::fs::remove_dir_all(data_dir.join(commands::backup::SCRATCH_DIR));
            // Allow detail playback through convertFileSrc and the asset protocol.
            let rec_dir = data_dir.join("recordings");
            std::fs::create_dir_all(&rec_dir)?;
            app.asset_protocol_scope()
                .allow_directory(&rec_dir, false)?;
            // Clean up temporary recording files left by crashes (ADR-0023).
            for folder in [
                commands::recording::SPOOL_DIR,
                ".spool",
                mojiroku_core::backup::INCOMING,
            ] {
                let _ = std::fs::remove_dir_all(rec_dir.join(folder));
            }
            commands::audio_storage::remove_unfinished(&rec_dir);
            // Start persistent background processing (ADR-0024). It writes files like the ones removed above.
            app.manage(jobs::JobQueue::new());
            jobs::spawn_worker(app.handle().clone());
            // Keep the app in the menu bar for meeting prompts (ADR-0026).
            let settings = commands::load_settings(app.handle()).unwrap_or_default();
            let lang = mojiroku_core::lang::Lang::from_code(settings.effective_language());
            tray::setup_tray(app.handle(), lang)?;
            // Schedule prompts at calendar event start times (ADR-0026).
            app.manage(scheduler::SchedulerState::new());
            scheduler::spawn(app.handle().clone());
            calls::spawn(app.handle().clone());
            first_use::spawn(app.handle().clone());
            set_up_dictation(app);
            shortcuts::setup(app.handle(), &settings);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            model_downloads::list_model_downloads,
            model_downloads::start_model_download,
            model_downloads::list_stored_models,
            model_downloads::delete_stored_model,
            translation_history::list_live_translations,
            translation_history::list_live_captions,
            live_translation::begin_live_translation,
            live_translation::live_translation_supported,
            live_translation::end_live_translation,
            live_translation::set_waiting_live_captions,
            live_translation::translate_live_captions,
            commands::transcription::health,
            commands::transcription::transcribe_file,
            commands::transcription::summarize,
            commands::transcription::cancel_summarize,
            commands::transcription::edit_summary,
            commands::transcription::restore_previous_summary,
            commands::transcription::set_action_item_done,
            commands::transcription::list_open_action_items,
            commands::transcription::series_digest,
            commands::transcription::source_line,
            commands::transcription::generate_title,
            commands::ask::ask_recording,
            commands::ask::ask_meetings,
            commands::ask::cancel_ask,
            commands::transcription::summary_model_info,
            commands::transcription::transcription_model_info,
            commands::transcription::download_live_transcription_models,
            commands::history::list_recordings,
            commands::history::list_recording_rows,
            commands::recording::cancel_mic_recording,
            commands::recording::recording_levels,
            commands::recording::pause_recording,
            commands::recording::recording_position,
            commands::history::search_recordings,
            commands::history::get_recording,
            commands::history::delete_recording,
            commands::audio_storage::list_recording_audio,
            commands::audio_storage::delete_recording_audio,
            commands::history::rename_recording,
            commands::history::update_segment_text,
            commands::history::update_segment_texts,
            commands::speaker::rename_speaker,
            commands::speaker::set_segment_speaker,
            commands::speaker::set_segment_new_speaker,
            commands::speaker::merge_speakers,
            commands::speaker::list_speaker_library,
            commands::speaker::add_speaker_to_library,
            commands::speaker::rename_speaker_library,
            commands::speaker::delete_speaker_library,
            commands::speaker::identify_speakers,
            commands::speaker::link_speaker,
            commands::speaker::unlink_speaker,
            commands::speaker::reject_speaker_match,
            commands::recording::recording_audio_src,
            commands::recording::recording_audio_exports,
            commands::recording::export_recording_audio,
            commands::recording::start_mic_recording,
            commands::recording::stop_mic_recording,
            commands::recording::check_system_audio_permission,
            commands::recording::start_meeting_recording,
            commands::recording::cancel_meeting_recording,
            commands::recording::stop_meeting_recording,
            commands::recording::set_meeting_language,
            commands::recording::meeting_language,
            commands::recording::get_participants,
            commands::recording::set_participants,
            commands::recording::get_tags,
            commands::recording::set_tag,
            commands::recording::list_tags,
            commands::recording::get_recording_note,
            commands::recording::set_recording_note,
            commands::jobs::transcribe_recording,
            commands::jobs::diarize_recording,
            commands::jobs::translate_recording,
            commands::jobs::get_segment_translations,
            commands::jobs::list_jobs,
            commands::jobs::cancel_job,
            commands::settings::get_settings,
            tray::set_tray_recording,
            commands::settings::set_settings,
            commands::settings::change_terms,
            commands::settings::ask_for_keys,
            commands::settings::record_shortcut_works,
            commands::settings::set_secret,
            commands::settings::delete_secret,
            commands::settings::has_secret,
            commands::settings::export_text_file,
            commands::backup::make_backup,
            commands::backup::open_backup,
            commands::backup::restore_backup,
            commands::backup::close_backup,
            commands::backup::stop_backup,
            commands::minutes_folder::choose_minutes_folder,
            commands::minutes_folder::forget_minutes_folder,
            commands::minutes_folder::owe_minutes_file,
            commands::minutes_folder::owed_minutes_files,
            commands::minutes_folder::save_minutes_file,
            commands::passage::remove_passage,
            commands::settings::export_docx,
            dictation::dictation_status,
            dictation::request_dictation_access,
            #[cfg(target_os = "macos")]
            dictation::guide::access_guide,
            #[cfg(target_os = "macos")]
            dictation::guide::close_access_guide,
            #[cfg(target_os = "macos")]
            dictation::guide::return_to_system_settings,
            dictation::history::list_dictations,
            dictation::history::count_dictations,
            dictation::history::correct_dictation,
            dictation::history::delete_dictation,
            dictation::history::delete_all_dictations,
            dictation::history::dictation_audio_src,
            dictation::history::transcribe_dictation_again,
            dictation::history::cancel_dictation_again,
            commands::export::export_to_notion,
            commands::export::export_to_slack,
            commands::export::list_calendar_events,
            commands::export::oauth_connect,
            commands::export::notion_accessible_pages,
            commands::mcp::claude_mcp_status,
            commands::mcp::connect_claude_desktop,
            commands::mcp::disconnect_claude_desktop,
            commands::templates::list_summary_templates,
            commands::templates::add_summary_template,
            commands::templates::update_summary_template,
            commands::templates::delete_summary_template,
            scheduler::get_pending_meeting,
            scheduler::clear_pending_meeting,
            scheduler::resolve_current_event,
            scheduler::remember_event_choice,
            scheduler::list_event_choices,
            scheduler::forget_event_choice
        ])
        .build(context)
        .expect("error while running tauri application")
        .run(|app_handle, event| match event {
            // Handle macOS reactivation such as clicking the Dock icon.
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => tray::show_main(app_handle),
            // Every way to quit or restart comes through here.
            tauri::RunEvent::Exit => {
                app_handle.state::<commands::backup::BackupState>().stop();
                saving::wait();
                first_use::cut_off(app_handle);
                #[cfg(target_os = "macos")]
                quit::skip_cleanup();
            }
            _ => {}
        });
}
