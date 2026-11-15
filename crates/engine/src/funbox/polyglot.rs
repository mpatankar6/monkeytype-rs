//! `PolyglotWordset` and the pure parts of `polyglot.withWords` from
//! `funbox-functions.ts`. Fetching the languages is the caller's job.

use std::collections::HashMap;

use crate::random::{shuffle, Random};
use crate::words::data::LanguageObject;
use crate::words::lazy_mode::Accents;

/// `JSONData.LanguageProperties`.
#[derive(Debug, Clone, PartialEq)]
pub struct LanguageProperties {
    pub no_lazy_mode: bool,
    pub joining_script: bool,
    pub right_to_left: bool,
    pub additional_accents: Option<Accents>,
}

/// `PolyglotWordset`.
#[derive(Debug, Clone, PartialEq)]
pub struct PolyglotWordset {
    /// The shuffled word array (`Wordset.words`).
    pub words: Vec<String>,
    /// `wordsWithLanguage`: a later language wins for a duplicated word.
    pub words_with_language: HashMap<String, String>,
    /// `languageProperties`, in `Map` insertion order.
    pub language_properties: Vec<(String, LanguageProperties)>,
}

impl PolyglotWordset {
    /// `new PolyglotWordset(wordsWithLanguage, languageProperties)`, built from
    /// the loaded languages; shuffles the unique words like upstream.
    pub fn new(languages: &[LanguageObject], rng: &mut dyn Random) -> Self {
        let mut language_properties: Vec<(String, LanguageProperties)> = Vec::new();
        for lang in languages {
            let props = LanguageProperties {
                no_lazy_mode: lang.no_lazy_mode,
                joining_script: lang.joining_script,
                right_to_left: lang.right_to_left,
                additional_accents: lang.additional_accents.clone(),
            };
            match language_properties.iter_mut().find(|(n, _)| *n == lang.name) {
                Some((_, p)) => *p = props,
                None => language_properties.push((lang.name.clone(), props)),
            }
        }
        let mut words: Vec<String> = Vec::new();
        let mut words_with_language: HashMap<String, String> = HashMap::new();
        for lang in languages {
            for w in &lang.words {
                if words_with_language.insert(w.clone(), lang.name.clone()).is_none() {
                    words.push(w.clone());
                }
            }
        }
        shuffle(rng, &mut words);
        Self { words, words_with_language, language_properties }
    }

    pub fn language_properties_of(&self, language: &str) -> Option<&LanguageProperties> {
        self.language_properties.iter().find(|(n, _)| n == language).map(|(_, p)| p)
    }

    /// `allJoiningScript` as computed in `generateWords`.
    pub fn any_joining_script(&self) -> bool {
        self.language_properties.iter().any(|(_, p)| p.joining_script)
    }
}

/// Why `polyglot.withWords` refused to build a wordset. Upstream shows a
/// notice, changes config, and throws; the variants carry what the caller
/// must apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolyglotError {
    /// No language loaded: `toggleFunbox("polyglot")` then throw `Error(message)`.
    NoValidLanguages { message: String },
    /// Exactly one language loaded: `setConfig("language", language, nosave)`,
    /// `toggleFunbox("polyglot", true)`, notice, throw `WordGenError("")`.
    SingleLanguage { language: String, notice: String },
    /// Every polyglot language has the opposite direction to the main one:
    /// `setConfig("language", fallback_language)`, notice, throw `WordGenError("")`.
    DirectionConflict { fallback_language: String, notice: String },
}

/// The checks `polyglot.withWords` does before building the wordset.
/// `languages` are the ones that loaded (failed ones are already dropped,
/// each with a "Failed to load language" notice); `custom_polyglot` is
/// `Config.customPolyglot`; `main_language_rtl` is the current language's
/// `rightToLeft` (false if it failed to load).
pub fn check_polyglot_languages(
    languages: &[LanguageObject],
    custom_polyglot: &[String],
    main_language_rtl: bool,
) -> Result<(), PolyglotError> {
    let joined = custom_polyglot.join(", ");
    if languages.is_empty() {
        return Err(PolyglotError::NoValidLanguages {
            message: format!("No valid languages found. Please check your polyglot languages config ({joined})."),
        });
    }
    if languages.len() == 1 {
        return Err(PolyglotError::SingleLanguage {
            language: languages[0].name.clone(),
            notice: format!(
                "Disabled polyglot funbox because only one valid language was found. Check your polyglot languages config ({joined})."
            ),
        });
    }
    let all_rtl = languages.iter().all(|l| l.right_to_left);
    let all_ltr = languages.iter().all(|l| !l.right_to_left);
    if (main_language_rtl && all_ltr) || (!main_language_rtl && all_rtl) {
        let fallback = languages[0].name.clone();
        return Err(PolyglotError::DirectionConflict {
            notice: format!("Language direction conflict: switched to {fallback} for consistency."),
            fallback_language: fallback,
        });
    }
    Ok(())
}
