/// Active UI display language (defaults to English).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiLang {
    #[default]
    En,
    Id,
}

impl UiLang {
    pub fn display_name(self) -> &'static str {
        match self {
            UiLang::En => "English",
            UiLang::Id => "Bahasa Indonesia",
        }
    }
}

/// Returns the English or Indonesian UI string matching `lang`.
#[inline]
pub fn t(lang: UiLang, en: &'static str, id: &'static str) -> &'static str {
    match lang {
        UiLang::En => en,
        UiLang::Id => id,
    }
}
