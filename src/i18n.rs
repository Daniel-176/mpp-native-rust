use serde_json::Value;

macro_rules! langs {
    ($($code:literal => $name:literal),* $(,)?) => {
        pub const LANGS: &[(&str, &str)] = &[$(($code, $name)),*];
        fn raw(code: &str) -> &'static str {
            match code {
                $($code => include_str!(concat!("../locales/", $code, "/translation.json")),)*
                _ => include_str!("../locales/en/translation.json"),
            }
        }
    };
}

langs! {
    "bg" => "Български", "cs" => "Čeština", "de" => "Deutsch", "en" => "English",
    "es" => "Español", "fr" => "Français", "hu" => "Magyar", "is" => "Íslenska",
    "ja" => "日本語", "ka" => "ქართული", "ko" => "한국어", "lv" => "Latviešu",
    "nb" => "Norsk bokmål", "nl" => "Nederlands", "pl" => "Polski", "pt" => "Português",
    "ru" => "Русский", "sk" => "Slovenčina", "sv" => "Svenska", "tr" => "Türkçe", "zh" => "中文",
}

pub struct I18n {
    map: Value,
}

impl I18n {
    pub fn new(code: &str) -> Self {
        Self { map: serde_json::from_str(raw(code)).unwrap_or(Value::Null) }
    }
    /// Translate a key; falls back to the key itself (same as i18next).
    pub fn t(&self, key: &str) -> String {
        self.map.get(key).and_then(|v| v.as_str()).unwrap_or(key).to_string()
    }
}
