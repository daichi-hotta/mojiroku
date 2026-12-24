//! Language for summaries, speaker labels and export headings.
//!
//! Read the language preference from the app settings.

/// Use Japanese for absent or unknown languages for compatibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    Ja,
    En,
}

impl Lang {
    /// Only en selects English. All other values select Japanese.
    pub fn from_code(s: &str) -> Self {
        if s == "en" {
            Lang::En
        } else {
            Lang::Ja
        }
    }

    /// Return the language code for the summary sidecar's --lang argument.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ja => "ja",
            Lang::En => "en",
        }
    }
}

/// English speaker labels use a space before the number. Japanese labels omit it.
pub fn default_speaker_label<N: std::fmt::Display>(n: N, lang: Lang) -> String {
    match lang {
        Lang::Ja => format!("話者{n}"),
        Lang::En => format!("Speaker {n}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_code_maps_en_and_falls_back_to_ja() {
        assert_eq!(Lang::from_code("en"), Lang::En);
        assert_eq!(Lang::from_code("ja"), Lang::Ja);
        // Unknown and empty values fall back to Japanese.
        assert_eq!(Lang::from_code("fr"), Lang::Ja);
        assert_eq!(Lang::from_code(""), Lang::Ja);
    }

    #[test]
    fn code_roundtrips() {
        assert_eq!(Lang::Ja.code(), "ja");
        assert_eq!(Lang::En.code(), "en");
        assert_eq!(Lang::from_code(Lang::En.code()), Lang::En);
        // Keep Japanese as the default for legacy settings.
        assert_eq!(Lang::default(), Lang::Ja);
    }

    #[test]
    fn default_speaker_label_matches_diar_and_summary_forms() {
        // Check spacing for sequential speaker numbers in both languages.
        assert_eq!(default_speaker_label(1usize, Lang::Ja), "話者1");
        assert_eq!(default_speaker_label(1usize, Lang::En), "Speaker 1");
        // Keep leading zeros when extracting digits from S007.
        assert_eq!(default_speaker_label("007", Lang::Ja), "話者007");
        assert_eq!(default_speaker_label("007", Lang::En), "Speaker 007");
    }
}
