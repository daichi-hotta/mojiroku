//! 非機密のアプリ設定（要約エンジン選択・プロバイダ・プライバシートグル）の永続化。
//!
//! 保存先は `app_data_dir/settings.json`（DB やモデルと同じ親）。`std::fs` で直接書くため
//! JS の fs プラグイン/capability は不要。シークレット（API キー）は **ここには入れず**
//! キーチェーン（[`crate::secrets`]）に保管する。

use serde::{Deserialize, Serialize};
use std::path::Path;

/// settings.json のファイル名。
const FILE: &str = "settings.json";

/// 要約エンジンのプロバイダ既定モデル（`model` が空のときに使う）。
/// ⚠️ モデル名は将来変わり得るうえ、利用可否は各ユーザーのアカウント次第。
/// UI で編集可能にしてあり、これは「未指定時の出発点」に過ぎない。
/// claude-3-5-sonnet 系は 2025-10-28 に提供終了（API 404）のため現行 4 系を既定にする。
const ANTHROPIC_DEFAULT_MODEL: &str = "claude-sonnet-4-6";
const OPENAI_DEFAULT_MODEL: &str = "gpt-4o-mini";

fn default_engine() -> String {
    "local".into()
}
fn default_provider() -> String {
    "anthropic".into()
}
fn default_true() -> bool {
    true
}

/// 永続化するアプリ設定。フィールドが欠けた古い settings.json でも安全に既定へ倒れるよう
/// per-field `serde(default)` を付ける。シークレットは含めない（キーチェーン管轄）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// "local"（同梱モデル, 既定） | "cloud"（BYOK）。
    #[serde(default = "default_engine")]
    pub engine: String,
    /// "anthropic" | "openai"（cloud のとき有効）。
    #[serde(default = "default_provider")]
    pub provider: String,
    /// モデル名の上書き。空なら provider 既定（[`Settings::effective_model`]）。
    #[serde(default)]
    pub model: String,
    /// 録音原本を保存するか（既定 ON）。
    #[serde(default = "default_true")]
    pub save_recordings: bool,
    /// 匿名の使用状況送信（既定 OFF）。
    #[serde(default)]
    pub send_usage: bool,
    /// Notion 連携の親ページ ID または URL（空なら未設定）。
    /// トークンはここに置かずキーチェーン（[`crate::secrets`]）管轄。
    #[serde(default)]
    pub notion_parent_id: String,
    /// アプリ言語 "ja" | "en"。UI 表示のほか、要約の出力言語・話者ラベル・
    /// エクスポート見出しにも使う（コンテンツ言語を兼ねる）。
    /// 空 = 未設定（初回起動でフロントが OS 言語から解決して保存する）。
    #[serde(default)]
    pub language: String,
    /// Transcription (Whisper) language, `"ja"` or `"en"` (ADR-0051). Empty = not chosen yet:
    /// it follows the app language until the first [`load`] after the app language is set,
    /// which writes that language here (as it does for the retired `"auto"` and `"mixed"`).
    /// The next save keeps it, so later app-language changes no longer move it.
    #[serde(default)]
    pub transcribe_language: String,
    /// 会議開始時に録音を促す通知を出すか（ADR-0026・増分1）。既定 OFF＝明示オプトイン。
    /// カレンダー連携が前提（未接続時はスケジューラが何もしない）。
    #[serde(default)]
    pub auto_record_prompt: bool,
    /// Explicit local summary model (catalog file name, e.g. `Qwen3.5-9B-Q4_K_M.gguf`).
    /// Empty = automatic (chosen from the Mac's memory and the models already on disk,
    /// ADR-0030). Distinct from the BYOK `model`. Values outside the adopted catalog fall
    /// back to automatic in core ([`mojiroku_core::models::select_summary_model_with`]).
    #[serde(default)]
    pub local_summary_model: String,
    /// Explicit offline Whisper model. Empty/unknown values resolve to turbo.
    #[serde(default)]
    pub transcription_model: String,
    /// After speaker separation, name speakers whose voice clearly matches a person in the
    /// speaker library (Issue #227, ADR-0058). Default ON; old settings files turn it on too.
    #[serde(default = "default_true")]
    pub auto_name_speakers: bool,
    /// Names and jargon given to Whisper in every transcription (Issue #327, ADR-0059).
    /// Cleaned on save ([`clean_dictionary`]) and clamped on [`load`]; a value that is not a list of strings loads
    /// as what it holds of strings, so the rest of the settings still load.
    #[serde(default, deserialize_with = "lenient_terms")]
    pub dictionary: Vec<String>,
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
            local_summary_model: String::new(),
            transcription_model: String::new(),
            auto_name_speakers: true,
            dictionary: Vec::new(),
        }
    }
}

impl Settings {
    /// API へ送る実モデル名。`model` 未指定なら provider 既定へ解決する
    /// （空文字を API に送ると 400 になるため、ここで必ず非空にする）。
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

    /// アプリ言語（コンテンツ言語を兼ねる）。未設定（旧 settings.json / 初回起動前）は
    /// 従来挙動の "ja" に倒す。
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

    /// The local summary model chosen in Settings. Empty (the default) is `None` = automatic.
    /// Whether it is adopted is checked in core, which owns the catalog, not here.
    pub fn requested_local_summary_model(&self) -> Option<&str> {
        let m = self.local_summary_model.trim();
        (!m.is_empty()).then_some(m)
    }
}

/// settings.json を読む。無い/壊れているなら既定。
pub fn load(data_dir: &Path) -> Settings {
    let mut settings = match std::fs::read(data_dir.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => Settings::default(),
    };
    settings.migrate_transcribe_language();
    settings.dictionary = clamp_dictionary(&settings.dictionary);
    settings
}

/// settings.json を原子的に書く（temp → rename。半端な JSON を残さない）。
pub fn save(data_dir: &Path, settings: &Settings) -> Result<(), String> {
    let path = data_dir.join(FILE);
    let json = serde_json::to_vec_pretty(settings).map_err(|e| format!("settings encode: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &json).map_err(|e| format!("settings write: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("settings rename: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 言語フィールドの無い旧 settings.json（v0.4.0 以前）は language="" に倒れ、
    /// effective_* が従来挙動（日本語）を返すこと（後方互換）。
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

    /// 未知の language 値は "ja" に倒す（設定ファイルの手編集耐性）。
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
