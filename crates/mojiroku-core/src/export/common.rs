//! Pure helpers shared by Notion and Slack.
//!
//! Keep heading parsing separate because Notion and Slack handle inner hashes differently.

use std::collections::HashMap;

use crate::lang::Lang;
use crate::summarize::custom::ID_PREFIX;

/// Map template IDs to export headings, including custom names.
pub(crate) fn template_label<'a>(
    id: &str,
    lang: Lang,
    names: &'a HashMap<String, String>,
) -> &'a str {
    if id.starts_with(ID_PREFIX) {
        return names.get(id).map_or(
            match lang {
                Lang::Ja => "カスタム",
                Lang::En => "Custom",
            },
            String::as_str,
        );
    }
    match (lang, id) {
        (Lang::Ja, "minutes") => "議事録",
        (Lang::Ja, "summary") => "要約",
        (Lang::Ja, "action_items") => "アクションアイテム",
        (Lang::Ja, _) => "メモ",
        (Lang::En, "minutes") => "Minutes",
        (Lang::En, "summary") => "Summary",
        (Lang::En, "action_items") => "Action Items",
        (Lang::En, _) => "Notes",
    }
}

/// Extract bullet text after a dash, asterisk or plus.
pub(crate) fn parse_bullet(line: &str) -> Option<&str> {
    for p in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(p) {
            return Some(rest.trim());
        }
    }
    None
}

/// Limit by Unicode character count.
pub(crate) fn cap_chars(s: &str, limit: usize) -> String {
    s.chars().take(limit).collect()
}

/// Trim the meeting title and use a localized default if empty.
pub(crate) fn meeting_title(raw: Option<&str>, lang: Lang) -> &str {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(match lang {
            Lang::Ja => "会議",
            Lang::En => "Meeting",
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keep expectations aligned with frontend templates.test.ts.
    #[test]
    fn template_label_maps_known_and_falls_back() {
        let none = HashMap::new();
        let template_label = |id, lang| template_label(id, lang, &none);
        assert_eq!(template_label("minutes", Lang::Ja), "議事録");
        assert_eq!(template_label("summary", Lang::Ja), "要約");
        assert_eq!(
            template_label("action_items", Lang::Ja),
            "アクションアイテム"
        );
        assert_eq!(template_label("unknown", Lang::Ja), "メモ");
        assert_eq!(template_label("", Lang::Ja), "メモ");
        assert_eq!(template_label("minutes", Lang::En), "Minutes");
        assert_eq!(template_label("summary", Lang::En), "Summary");
        assert_eq!(template_label("action_items", Lang::En), "Action Items");
        assert_eq!(template_label("unknown", Lang::En), "Notes");
        assert_eq!(template_label("", Lang::En), "Notes");
    }

    /// Match custom template behavior in frontend templates.test.ts.
    #[test]
    fn template_label_uses_custom_names() {
        let names = HashMap::from([("custom:a".to_string(), "1on1".to_string())]);
        assert_eq!(template_label("custom:a", Lang::Ja, &names), "1on1");
        assert_eq!(template_label("custom:a", Lang::En, &names), "1on1");
        assert_eq!(template_label("custom:gone", Lang::Ja, &names), "カスタム");
        assert_eq!(template_label("custom:gone", Lang::En, &names), "Custom");
        assert_eq!(template_label("other:a", Lang::Ja, &names), "メモ");
        assert_eq!(template_label("other:a", Lang::En, &names), "Notes");
        assert_eq!(template_label("minutes", Lang::Ja, &names), "議事録");
    }

    #[test]
    fn meeting_title_trims_and_falls_back_per_lang() {
        assert_eq!(meeting_title(Some("  定例  "), Lang::Ja), "定例");
        assert_eq!(meeting_title(Some("   "), Lang::Ja), "会議");
        assert_eq!(meeting_title(None, Lang::Ja), "会議");
        assert_eq!(meeting_title(None, Lang::En), "Meeting");
        assert_eq!(meeting_title(Some(""), Lang::En), "Meeting");
    }

    #[test]
    fn parse_bullet_accepts_three_markers_and_trims() {
        assert_eq!(parse_bullet("- 箇条"), Some("箇条"));
        assert_eq!(parse_bullet("*  星  "), Some("星"));
        assert_eq!(parse_bullet("+ プラス"), Some("プラス"));
        // Require a space after the bullet marker.
        assert_eq!(parse_bullet("-ダッシュ"), None);
        assert_eq!(parse_bullet("本文"), None);
    }

    #[test]
    fn cap_chars_is_multibyte_safe() {
        // Avoid splitting multibyte characters.
        assert_eq!(cap_chars("あいうえお", 3), "あいう");
        assert_eq!(cap_chars("あいうえお", 2), "あい");
        assert_eq!(cap_chars("あいうえお", 10), "あいうえお");
        assert_eq!(cap_chars("", 5), "");
        assert_eq!(cap_chars("abc", 0), "");
    }
}
