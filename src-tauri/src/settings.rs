//! Nonsecret settings for summary engines, providers and privacy.
//!
//! Store in app_data_dir/settings.json.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Settings filename.
const FILE: &str = "settings.json";

/// Default summary models by provider when model is empty.
const ANTHROPIC_DEFAULT_MODEL: &str = "claude-sonnet-4-6";
const OPENAI_DEFAULT_MODEL: &str = "gpt-6-luna";

fn default_engine() -> String {
    "local".into()
}
fn default_provider() -> String {
    "anthropic".into()
}
fn default_true() -> bool {
    true
}

/// Use defaults for fields missing from older settings files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// Local by default or cloud
    #[serde(default = "default_engine")]
    pub engine: String,
    /// Anthropic or OpenAI for cloud
    #[serde(default = "default_provider")]
    pub provider: String,
    /// Model override. Empty selects the provider default.
    #[serde(default)]
    pub model: String,
    /// Keep original audio by default.
    #[serde(default = "default_true")]
    pub save_recordings: bool,
    /// Anonymous usage reporting is off by default.
    #[serde(default)]
    pub send_usage: bool,
    /// Notion parent page ID or URL.
    #[serde(default)]
    pub notion_parent_id: String,
    /// App language for UI and generated content (ja or en).
    #[serde(default)]
    pub language: String,
    /// Transcription (Whisper) language, `"ja"` or `"en"` (ADR-0051). Empty = not chosen yet:
    /// it follows the app language until the first [`load`] after the app language is set,
    /// which writes that language here (as it does for the retired `"auto"` and `"mixed"`).
    /// The next save keeps it, so later app-language changes no longer move it.
    #[serde(default)]
    pub transcribe_language: String,
    /// Prompt to record when a meeting starts (ADR-0026).
    #[serde(default)]
    pub auto_record_prompt: bool,
    /// Prompt to record when Zoom or Teams uses the microphone (ADR-0081).
    #[serde(default)]
    pub call_record_prompt: bool,
    /// The keys that start and stop a recording from any app, in the notation of
    /// tauri-plugin-global-shortcut. Empty = none, the default.
    #[serde(default)]
    pub record_shortcut: String,
    /// Explicit local summary model (catalog file name, e.g. `Qwen3.5-9B-Q4_K_M.gguf`).
    /// Empty = automatic (chosen from the Mac's memory and the models already on disk,
    /// ADR-0030). Distinct from the BYOK `model`. Values outside the adopted catalog fall
    /// back to automatic in core ([`mojiroku_core::models::select_summary_model_with`]).
    #[serde(default)]
    pub local_summary_model: String,
    /// Explicit offline Whisper model. Empty/unknown values resolve to turbo.
    #[serde(default)]
    pub transcription_model: String,
    /// Explicit model to tell speakers apart. Empty/unknown values are Nemotron, the default
    /// (ADR-0070).
    #[serde(default)]
    pub diarization_model: String,
    /// After speaker separation, name speakers whose voice clearly matches a person in the
    /// speaker library (Issue #227, ADR-0058). Default ON; old settings files turn it on too.
    #[serde(default = "default_true")]
    pub auto_name_speakers: bool,
    /// Make minutes automatically after transcription (ADR-0089). Off by default; the app
    /// window reads it (`frontend/src/lib/autoMinutes.ts`).
    #[serde(default)]
    pub auto_minutes: bool,
    /// Where minutes are kept as Markdown files (ADR-0092). Empty = nowhere, the default. Only the
    /// folder dialog sets it (`commands/minutes_folder.rs`), never the app window.
    #[serde(default)]
    pub minutes_folder: String,
    /// Names and jargon given to Whisper in every transcription (Issue #327, ADR-0059).
    /// Cleaned on save ([`clean_dictionary`]) and clamped on [`load`]; a value that is not a list of strings loads
    /// as what it holds of strings, so the rest of the settings still load.
    #[serde(default, deserialize_with = "lenient_terms")]
    pub dictionary: Vec<String>,
    /// Type into other apps by voice while the shortcut is held (ADR-0065). Off by default.
    #[serde(default)]
    pub dictation_enabled: bool,
    /// The keys to hold, in the notation of tauri-plugin-global-shortcut, or one key alone:
    /// "MetaRight", "AltRight" or "Fn" on the Mac, "ControlRight" or "AltRight" on Windows.
    #[serde(default = "default_dictation_shortcut")]
    pub dictation_shortcut: String,
    /// Play a sound when dictation starts to listen and when it stops.
    #[serde(default = "default_true")]
    pub dictation_sounds: bool,
    /// Keep what was dictated on this Mac.
    #[serde(default = "default_true")]
    pub dictation_history: bool,
    /// Type a new line where the user says 「改行」 or "new line". Off by default.
    #[serde(default)]
    pub dictation_line_breaks: bool,
    /// Put an empty line where a long dictation has a long pause. Off by default.
    #[serde(default)]
    pub dictation_paragraphs: bool,
    /// Whether the user knows about the history. Not so after an update from a version without it, and
    /// nothing is kept until then.
    #[serde(default)]
    pub dictation_history_told: bool,
}

/// The right ⌘: every Mac keyboard has it, and shortcuts are usually typed with the left one. On Windows
/// the right Ctrl key, because the right Alt key types signs on many keyboards.
fn default_dictation_shortcut() -> String {
    match cfg!(windows) {
        true => "ControlRight",
        false => "MetaRight",
    }
    .into()
}

/// The most terms, and characters per term, that Settings saves.
const MAX_TERMS: usize = 100;
const MAX_TERM_CHARS: usize = 50;

fn lenient_terms<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default())
}

/// Trims each term and drops empty ones and repeats, keeping the first. Too many or too
/// long terms fail with a key the UI translates.
pub fn clean_dictionary(terms: &[String]) -> Result<Vec<String>, String> {
    let cleaned = dedupe_terms(terms);
    if cleaned.len() > MAX_TERMS || cleaned.iter().any(|t| t.chars().count() > MAX_TERM_CHARS) {
        return Err("error.settings.dictionary_too_long".into());
    }
    Ok(cleaned)
}

fn dedupe_terms(terms: &[String]) -> Vec<String> {
    let mut cleaned: Vec<String> = Vec::new();
    for term in terms.iter().map(|t| t.trim()) {
        if !term.is_empty() && !cleaned.iter().any(|t| t == term) {
            cleaned.push(term.to_string());
        }
    }
    cleaned
}

/// What [`load`] keeps of a hand-edited list: the first [`MAX_TERMS`] usable terms, without
/// those over [`MAX_TERM_CHARS`], so that saving the loaded settings again never fails.
fn clamp_dictionary(terms: &[String]) -> Vec<String> {
    let mut kept = dedupe_terms(terms);
    kept.retain(|t| t.chars().count() <= MAX_TERM_CHARS);
    kept.truncate(MAX_TERMS);
    kept
}

/// The terms of a backup that are not in `here`, as many as there is room for, and how many do not fit.
pub fn missing_terms(here: &[String], from: &[String]) -> (Vec<String>, usize) {
    let mut new = clamp_dictionary(from);
    new.retain(|t| !here.contains(t));
    let all = new.len();
    new.truncate(MAX_TERMS.saturating_sub(here.len()));
    let left = all - new.len();
    (new, left)
}

/// The terms after a change that the window made to `before`. What was added or removed here meanwhile stays so.
pub fn change_terms(now: &[String], before: &[String], after: Vec<String>) -> Vec<String> {
    if now == before {
        return after;
    }
    let mut terms = now.to_vec();
    terms.retain(|t| after.contains(t) || !before.contains(t));
    let new = after.into_iter().filter(|t| !before.contains(t));
    terms.extend(new);
    terms
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            engine: default_engine(),
            provider: default_provider(),
            model: String::new(),
            save_recordings: true,
            send_usage: false,
            notion_parent_id: String::new(),
            language: String::new(),
            transcribe_language: String::new(),
            auto_record_prompt: false,
            call_record_prompt: false,
            record_shortcut: String::new(),
            local_summary_model: String::new(),
            transcription_model: String::new(),
            diarization_model: String::new(),
            auto_name_speakers: true,
            auto_minutes: false,
            minutes_folder: String::new(),
            dictionary: Vec::new(),
            dictation_enabled: false,
            dictation_shortcut: default_dictation_shortcut(),
            dictation_sounds: true,
            dictation_history: true,
            dictation_line_breaks: false,
            dictation_paragraphs: false,
            dictation_history_told: false,
        }
    }
}

impl Settings {
    /// Resolve the API model name using the provider default if needed.
    pub fn effective_model(&self) -> String {
        let m = self.model.trim();
        if !m.is_empty() {
            return m.to_string();
        }
        match self.provider.as_str() {
            "openai" => OPENAI_DEFAULT_MODEL,
            _ => ANTHROPIC_DEFAULT_MODEL,
        }
        .to_string()
    }

    /// Resolve the content language for older settings too.
    pub fn effective_language(&self) -> &str {
        if self.language == "en" {
            "en"
        } else {
            "ja"
        }
    }

    /// The language passed to Whisper: always `"ja"` or `"en"` (ADR-0051). Anything else
    /// (empty, the retired `"auto"` / `"mixed"`, a hand-edited value) follows the app language.
    pub fn effective_transcribe_language(&self) -> &str {
        match self.transcribe_language.as_str() {
            "ja" => "ja",
            "en" => "en",
            _ => self.effective_language(),
        }
    }

    /// Replaces a retired or unknown transcription language with the app language, so that
    /// Settings shows the language actually used. While the app language itself is unset
    /// (before the first launch resolves it) the value is left unchanged; it is still
    /// resolved through [`Settings::effective_transcribe_language`] when used.
    fn migrate_transcribe_language(&mut self) {
        if matches!(self.language.as_str(), "ja" | "en") {
            self.transcribe_language = self.effective_transcribe_language().to_string();
        }
    }

    /// The first versions for Windows had no dictation and saved the key of the Mac.
    fn migrate_dictation_shortcut(&mut self) {
        if cfg!(windows) && self.dictation_shortcut == "MetaRight" {
            self.dictation_shortcut = default_dictation_shortcut();
        }
    }

    /// The local summary model chosen in Settings. Empty (the default) is `None` = automatic.
    /// Whether it is adopted is checked in core, which owns the catalog, not here.
    pub fn requested_local_summary_model(&self) -> Option<&str> {
        let m = self.local_summary_model.trim();
        (!m.is_empty()).then_some(m)
    }
}

/// Use defaults if settings.json is missing or invalid.
pub fn load(data_dir: &Path) -> Settings {
    ready(read(data_dir).unwrap_or_default())
}

/// Like [`load`], but settings that cannot be read are an error. For what must not take the defaults for the
/// choices of the user.
pub fn load_readable(data_dir: &Path) -> Result<Settings, String> {
    read(data_dir).map(ready)
}

fn read(data_dir: &Path) -> Result<Settings, String> {
    let unreadable = |e: String| format!("error.settings.read_failed: {e}");
    match std::fs::read(data_dir.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| unreadable(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(unreadable(e.to_string())),
    }
}

fn ready(mut settings: Settings) -> Settings {
    settings.migrate_transcribe_language();
    settings.migrate_dictation_shortcut();
    settings.dictionary = clamp_dictionary(&settings.dictionary);
    settings
}

/// Hold it from loading to saving, so that two changes at the same time do not undo each other.
pub fn lock() -> MutexGuard<'static, ()> {
    static CHANGING: Mutex<()> = Mutex::new(());
    CHANGING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Write settings.json atomically through a temporary file. A file that cannot be read stays beside it under a name
/// of its own, first `settings.damaged.json`, because it can still hold the terms of the user.
pub fn save(data_dir: &Path, settings: &Settings) -> Result<(), String> {
    let path = data_dir.join(FILE);
    let failed = |e: std::io::Error| format!("error.settings.save_failed: {e}");
    let json = serde_json::to_vec_pretty(settings).map_err(|e| failed(e.into()))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &json).map_err(failed)?;
    if read(data_dir).is_err() {
        // An earlier one stays: the app saves its defaults over a damaged file by itself at the next start.
        let mut kept = path.with_extension("damaged.json");
        let mut number = 2;
        while kept.exists() {
            kept = path.with_extension(format!("damaged-{number}.json"));
            number += 1;
        }
        std::fs::rename(&path, kept).map_err(failed)?;
    }
    std::fs::rename(&tmp, &path).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Older settings without a language field.
    #[test]
    fn old_settings_json_defaults_to_ja() {
        let s: Settings =
            serde_json::from_str(r#"{"engine":"local","provider":"anthropic"}"#).unwrap();
        assert_eq!(s.language, "");
        assert_eq!(s.transcribe_language, "");
        assert_eq!(s.effective_language(), "ja");
        assert_eq!(s.effective_transcribe_language(), "ja");
    }

    /// Without a choice, transcription follows the app language; a choice overrides it.
    #[test]
    fn transcription_language_is_always_ja_or_en() {
        let mut s = Settings {
            language: "en".into(),
            ..Settings::default()
        };
        assert_eq!(s.effective_transcribe_language(), "en");
        for retired in ["", "auto", "mixed", "fr"] {
            s.transcribe_language = retired.into();
            assert_eq!(s.effective_transcribe_language(), "en");
        }
        s.transcribe_language = "ja".into();
        assert_eq!(s.effective_transcribe_language(), "ja");
    }

    /// `""`, `"auto"` and `"mixed"` saved by an older version load as the app language
    /// (ADR-0051), so Settings shows it. An explicit choice is kept, and an unset app
    /// language leaves the value to follow it once the first launch resolves it.
    #[test]
    fn load_migrates_retired_transcription_languages() {
        let dir = std::env::temp_dir().join(format!("mojiroku-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (app, stored, expected) in [
            ("en", "auto", "en"),
            ("ja", "mixed", "ja"),
            ("en", "", "en"),
            ("en", "ja", "ja"),
            ("", "auto", "auto"),
        ] {
            let cfg = Settings {
                language: app.into(),
                transcribe_language: stored.into(),
                ..Settings::default()
            };
            save(&dir, &cfg).unwrap();
            assert_eq!(load(&dir).transcribe_language, expected, "{app}/{stored}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An old settings.json without the field means automatic (None); whitespace-only too.
    /// An explicit value is returned as-is (core decides whether it is adopted).
    #[test]
    fn local_summary_model_defaults_to_auto() {
        let s: Settings = serde_json::from_str(r#"{"engine":"local"}"#).unwrap();
        assert_eq!(s.local_summary_model, "");
        assert_eq!(s.requested_local_summary_model(), None);

        let mut s = Settings {
            local_summary_model: "  ".into(),
            ..Settings::default()
        };
        assert_eq!(s.requested_local_summary_model(), None);
        s.local_summary_model = "Qwen3.5-9B-Q4_K_M.gguf".into();
        assert_eq!(
            s.requested_local_summary_model(),
            Some("Qwen3.5-9B-Q4_K_M.gguf")
        );
    }

    /// Fall back to ja for unknown language values.
    #[test]
    fn unknown_language_falls_back_to_ja() {
        let s = Settings {
            language: "fr".into(),
            ..Settings::default()
        };
        assert_eq!(s.effective_language(), "ja");
    }

    #[test]
    fn old_settings_keep_turbo_and_model_choice_roundtrips() {
        let mut cfg: Settings = serde_json::from_str("{}").unwrap();
        assert!(cfg.transcription_model.is_empty());
        cfg.transcription_model = mojiroku_core::models::FULL_WHISPER_MODEL.to_string();
        let restored: Settings =
            serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(
            restored.transcription_model,
            mojiroku_core::models::FULL_WHISPER_MODEL
        );
    }

    /// An update must not turn dictation on or leave it without a shortcut.
    #[test]
    fn old_settings_have_dictation_off_with_a_shortcut() {
        let s: Settings = serde_json::from_str(r#"{"language":"en"}"#).unwrap();
        assert!(!s.dictation_enabled);
        assert_eq!(s.dictation_shortcut, default_dictation_shortcut());
    }

    /// An update must not start making minutes, and a stored choice survives a save and a load.
    #[test]
    fn auto_minutes_is_off_in_old_files_and_roundtrips() {
        let dir = std::env::temp_dir().join(format!("mojiroku-minutes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), r#"{"language":"en"}"#).unwrap();
        let mut cfg = load(&dir);
        assert_eq!(cfg.language, "en");
        assert!(!cfg.auto_minutes);
        assert_eq!(cfg.minutes_folder, "");
        cfg.auto_minutes = true;
        save(&dir, &cfg).unwrap();
        // Saving another setting keeps it.
        let mut cfg = load(&dir);
        assert!(cfg.auto_minutes);
        cfg.send_usage = true;
        save(&dir, &cfg).unwrap();
        assert!(load(&dir).auto_minutes);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn terms_of_a_backup_come_after_those_that_are_here() {
        let list = |terms: &[&str]| terms.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        let here = list(&["Tauri", "文字録"]);
        let from = list(&["文字録", " Whisper ", "", "Whisper"]);
        assert_eq!(missing_terms(&here, &from), (list(&["Whisper"]), 0));
        let full: Vec<_> = (0..MAX_TERMS - 1).map(|i| i.to_string()).collect();
        assert_eq!(missing_terms(&full, &list(&["a", "b"])), (list(&["a"]), 1));
    }

    /// An old file has no terms, and a malformed list never stops the rest from loading.
    #[test]
    fn dictionary_loads_from_old_and_malformed_files() {
        let s: Settings = serde_json::from_str(r#"{"language":"en"}"#).unwrap();
        assert!(s.dictionary.is_empty());
        for (json, expected) in [
            (r#"{"language":"en","dictionary":"Tauri"}"#, vec![]),
            (r#"{"language":"en","dictionary":null}"#, vec![]),
            (
                r#"{"language":"en","dictionary":["Tauri",3]}"#,
                vec!["Tauri"],
            ),
        ] {
            let s: Settings = serde_json::from_str(json).unwrap();
            assert_eq!(s.language, "en", "{json}");
            assert_eq!(s.dictionary, expected, "{json}");
        }
    }

    #[test]
    fn settings_that_cannot_be_read_are_no_defaults_for_everybody() {
        let dir = std::env::temp_dir().join(format!("mojiroku-settings-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(load_readable(&dir).unwrap().dictionary.is_empty());
        std::fs::write(dir.join(FILE), "{").unwrap();
        let e = load_readable(&dir).unwrap_err();
        assert!(e.starts_with("error.settings.read_failed: "), "{e}");
        assert!(load(&dir).save_recordings);
        // Saving the defaults over it keeps what was in it.
        save(&dir, &Settings::default()).unwrap();
        save(&dir, &Settings::default()).unwrap();
        let kept = std::fs::read_to_string(dir.join("settings.damaged.json")).unwrap();
        assert_eq!(kept, "{");
        assert!(load_readable(&dir).is_ok());
        // One that is damaged later does not take its place.
        std::fs::write(dir.join(FILE), "[").unwrap();
        save(&dir, &Settings::default()).unwrap();
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        assert_eq!(read("settings.damaged.json"), "{");
        assert_eq!(read("settings.damaged-2.json"), "[");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_of_the_terms_keeps_what_came_meanwhile() {
        let list = |terms: &str| terms.split(' ').map(String::from).collect::<Vec<_>>();
        let change = |now, before, after| change_terms(&list(now), &list(before), list(after));
        assert_eq!(change("a b", "a b", "x b c"), list("x b c"));
        // "back" came from a backup, "b" was edited to "x".
        assert_eq!(change("a b back", "a b", "a x"), list("a back x"));
        // "a" was removed meanwhile.
        assert_eq!(change("b", "a b", "a b c"), list("b c"));
    }

    #[test]
    fn saving_cleans_and_bounds_the_dictionary() {
        let terms = |list: &[&str]| list.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        assert_eq!(
            clean_dictionary(&terms(&[" 文字録 ", "", "  ", "Tauri", "文字録", "tauri"])).unwrap(),
            ["文字録", "Tauri", "tauri"]
        );
        let fifty = "字".repeat(MAX_TERM_CHARS);
        assert!(clean_dictionary(std::slice::from_ref(&fifty)).is_ok());
        let too_long = format!("{fifty}字");
        assert_eq!(
            clean_dictionary(&[too_long]).unwrap_err(),
            "error.settings.dictionary_too_long"
        );
        let hundred: Vec<String> = (0..MAX_TERMS).map(|i| format!("t{i}")).collect();
        let mut with_repeats = hundred.clone();
        with_repeats.push("t0".into());
        assert_eq!(clean_dictionary(&with_repeats).unwrap(), hundred);
        let mut too_many = hundred;
        too_many.push("extra".into());
        assert_eq!(
            clean_dictionary(&too_many).unwrap_err(),
            "error.settings.dictionary_too_long"
        );
    }

    /// A hand-edited file with 101 terms and a long one loads, and saving it again works.
    #[test]
    fn load_clamps_a_dictionary_over_the_limits() {
        let dir = std::env::temp_dir().join(format!("mojiroku-dict-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut terms: Vec<String> = vec![" t0 ".into(), String::new(), "字".repeat(51)];
        terms.extend((0..101).map(|i| format!("t{i}")));
        let cfg = Settings {
            dictionary: terms,
            ..Settings::default()
        };
        save(&dir, &cfg).unwrap();
        let loaded = load(&dir).dictionary;
        let expected: Vec<String> = (0..MAX_TERMS).map(|i| format!("t{i}")).collect();
        assert_eq!(loaded, expected);
        assert_eq!(clean_dictionary(&loaded).unwrap(), expected);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
