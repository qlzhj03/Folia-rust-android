// Interface languages and the user's language preference.

use serde::{Deserialize, Deserializer, Serialize};

/// Interface languages that ship a maintained locale file. `zh-TW` is generated from
/// `zh-CN` at build time, so only `zh-CN.toml` and `en.toml` are edited by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "en")]
    En,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "zh-TW")]
    ZhTw,
}

impl Language {
    pub const ALL: [Language; 3] = [Language::En, Language::ZhCn, Language::ZhTw];

    pub fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::ZhCn => "zh-CN",
            Language::ZhTw => "zh-TW",
        }
    }

    /// Maps a stored code or OS locale tag such as `zh-Hant-TW` to a supported language,
    /// English otherwise. Codes for retired locales therefore degrade to English.
    pub fn from_locale(tag: &str) -> Language {
        let tag = tag.to_ascii_lowercase().replace('_', "-");
        let mut parts = tag.split('-');
        match parts.next() {
            Some("zh") if parts.any(|part| matches!(part, "hant" | "tw" | "hk" | "mo")) => Language::ZhTw,
            Some("zh") => Language::ZhCn,
            Some("en") => Language::En,
            // "system" reaches here too; LanguagePreference reads it before delegating.
            _ => Language::En,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguagePreference {
    #[default]
    System,
    #[serde(untagged)]
    Fixed(Language),
}

impl<'de> Deserialize<'de> for LanguagePreference {
    /// Reads the stored string as `system` or a language code, mapping codes for locales that
    /// are no longer shipped to English instead of failing and resetting every other preference.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let stored = String::deserialize(deserializer)?;
        Ok(if stored == "system" {
            LanguagePreference::System
        } else {
            LanguagePreference::Fixed(Language::from_locale(&stored))
        })
    }
}

impl LanguagePreference {
    /// Resolves the preference, using `system_locale` when it follows the system.
    pub fn resolve(self, system_locale: Option<&str>) -> Language {
        match self {
            LanguagePreference::Fixed(language) => language,
            LanguagePreference::System => system_locale.map_or(Language::En, Language::from_locale),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Language, LanguagePreference};

    /// The workspace denies `unwrap`, `expect` and `panic`, so tests propagate parse failures.
    type TestResult = Result<(), serde_json::Error>;

    fn read(json: &str) -> Result<LanguagePreference, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn stored_codes_keep_their_serialized_shape() -> TestResult {
        assert_eq!(serde_json::to_string(&LanguagePreference::System)?, "\"system\"");
        assert_eq!(serde_json::to_string(&LanguagePreference::Fixed(Language::En))?, "\"en\"");
        assert_eq!(serde_json::to_string(&LanguagePreference::Fixed(Language::ZhCn))?, "\"zh-CN\"");
        assert_eq!(serde_json::to_string(&LanguagePreference::Fixed(Language::ZhTw))?, "\"zh-TW\"");
        assert_eq!(read("\"system\"")?, LanguagePreference::System);
        assert_eq!(read("\"zh-TW\"")?, LanguagePreference::Fixed(Language::ZhTw));
        Ok(())
    }

    #[test]
    fn retired_locales_fall_back_to_english() -> TestResult {
        assert_eq!(read("\"in\"")?, LanguagePreference::Fixed(Language::En));
        assert_eq!(read("\"id\"")?, LanguagePreference::Fixed(Language::En));
        assert_eq!(read("\"vi\"")?, LanguagePreference::Fixed(Language::En));
        Ok(())
    }

    #[test]
    fn system_locales_map_to_supported_languages() {
        assert_eq!(Language::from_locale("zh-Hant-HK"), Language::ZhTw);
        assert_eq!(Language::from_locale("zh_CN"), Language::ZhCn);
        assert_eq!(Language::from_locale("en-GB"), Language::En);
        assert_eq!(LanguagePreference::System.resolve(Some("vi-VN")), Language::En);
        assert_eq!(LanguagePreference::Fixed(Language::ZhCn).resolve(Some("en-US")), Language::ZhCn);
    }
}
