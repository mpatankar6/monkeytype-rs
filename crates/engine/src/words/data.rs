//! Data the generator works from: the language file (`LanguageObjectSchema`),
//! quotes (`quotes-controller.ts`) and custom text settings (`custom-text.ts`).

use serde::Deserialize;

use crate::{
    events::types::CustomTextLimitMode,
    random::{random_element, shuffle, Random},
    text::remove_language_size,
    words::lazy_mode::Accents,
};

/// `static/languages/<name>.json`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LanguageObject {
    pub name: String,
    #[serde(default)]
    pub right_to_left: bool,
    #[serde(default)]
    pub no_lazy_mode: bool,
    #[serde(default)]
    pub joining_script: bool,
    #[serde(default)]
    pub ordered_by_frequency: bool,
    pub words: Vec<String>,
    #[serde(default)]
    pub additional_accents: Option<Accents>,
    #[serde(default)]
    pub bcp47: Option<String>,
    #[serde(default)]
    pub preferred_font: Option<String>,
    #[serde(default)]
    pub original_punctuation: bool,
}

impl LanguageObject {
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        let lang: Self = serde_json::from_str(json)?;
        if lang.words.is_empty() {
            // schema: words: z.array(z.string()).min(1)
            return Err(serde::de::Error::custom("language has no words"));
        }
        Ok(lang)
    }
}

/// One entry of `static/quotes/<language>.json`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuoteData {
    pub text: String,
    #[serde(default)]
    pub british_text: Option<String>,
    pub source: String,
    pub length: u32,
    pub id: i64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct QuoteFile {
    pub language: String,
    pub groups: Vec<(u32, u32)>,
    #[serde(default)]
    pub quotes: Vec<QuoteData>,
}

/// Upstream's `Quote` (with `textSplit` once chosen).
#[derive(Debug, Clone, PartialEq)]
pub struct Quote {
    pub text: String,
    pub british_text: Option<String>,
    pub source: String,
    pub length: u32,
    pub id: i64,
    pub language: String,
    pub group: usize,
    pub text_split: Option<Vec<String>>,
}

/// Port of `QuotesController`. Fetching is done by the caller, which hands
/// over the parsed file with [`QuotesController::load`].
#[derive(Debug, Clone, Default)]
pub struct QuotesController {
    pub quotes: Vec<Quote>,
    pub groups: Vec<Vec<usize>>,
    pub language: Option<String>,
    queue: Vec<usize>,
    queue_index: usize,
}

impl QuotesController {
    /// The language whose quotes are loaded, or `None`.
    pub fn loaded_language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    /// Whether `getQuotes(language)` would need to fetch.
    pub fn needs_fetch(&self, language: &str) -> bool {
        self.language.as_deref() != Some(remove_language_size(language).as_str())
    }

    /// The body of `getQuotes` after a successful fetch. An empty file leaves
    /// the controller unloaded, like upstream's `defaultQuoteCollection`.
    pub fn load(&mut self, file: QuoteFile, quote_lengths: Option<&[i32]>, rng: &mut dyn Random) {
        if file.quotes.is_empty() {
            return;
        }
        self.quotes = file
            .quotes
            .into_iter()
            .map(|q| Quote {
                text: q.text,
                british_text: q.british_text,
                source: q.source,
                length: q.length,
                id: q.id,
                language: file.language.clone(),
                group: 0,
                text_split: None,
            })
            .collect();
        self.language = Some(file.language);
        self.groups = Vec::with_capacity(file.groups.len());
        for (group_index, (lower, upper)) in file.groups.into_iter().enumerate() {
            let mut members = Vec::new();
            for (i, q) in self.quotes.iter_mut().enumerate() {
                if q.length >= lower && q.length <= upper {
                    q.group = group_index;
                    members.push(i);
                }
            }
            self.groups.push(members);
        }
        if let Some(lengths) = quote_lengths {
            self.update_quote_queue(lengths, rng);
        }
    }

    /// The quote count, or 0 when nothing is loaded (`quotesCollection.length`).
    pub fn len(&self) -> usize {
        self.quotes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.quotes.is_empty()
    }

    /// `getQuoteById`.
    pub fn get_quote_by_id(&self, id: i64) -> Option<&Quote> {
        self.quotes.iter().find(|q| q.id == id)
    }

    /// `updateQuoteQueue`.
    pub fn update_quote_queue(&mut self, quote_groups: &[i32], rng: &mut dyn Random) {
        self.queue.clear();
        for &g in quote_groups {
            if g < 0 {
                continue;
            }
            if let Some(members) = self.groups.get(g as usize) {
                self.queue.extend_from_slice(members);
            }
        }
        shuffle(rng, &mut self.queue);
        self.queue_index = 0;
    }

    /// `getRandomQuote`.
    pub fn get_random_quote(&mut self, rng: &mut dyn Random) -> Option<&Quote> {
        if self.queue.is_empty() {
            return None;
        }
        if self.queue_index >= self.queue.len() {
            self.queue_index = 0;
            shuffle(rng, &mut self.queue);
        }
        let i = self.queue[self.queue_index];
        self.queue_index += 1;
        self.quotes.get(i)
    }

    /// `getRandomFavoriteQuote`. `favorites` is the user's
    /// `favoriteQuotes` (language → quote id strings), `None` when signed out.
    pub fn get_random_favorite_quote(
        &self,
        language: &str,
        favorites: Option<&[(String, Vec<String>)]>,
        rng: &mut dyn Random,
    ) -> Option<&Quote> {
        let favorites = favorites?;
        let normalized = remove_language_size(language);
        let ids: Vec<&String> = favorites
            .iter()
            .filter(|(lang, _)| remove_language_size(lang) == normalized)
            .flat_map(|(_, ids)| ids.iter())
            .collect();
        let id = random_element(rng, &ids)?;
        let parsed = parse_int_radix10(id)?;
        self.get_quote_by_id(parsed)
    }

    /// `isQuoteFavorite`.
    pub fn is_quote_favorite(quote: &Quote, favorites: Option<&[(String, Vec<String>)]>) -> bool {
        let Some(favorites) = favorites else { return false };
        let normalized = remove_language_size(&quote.language);
        let id = quote.id.to_string();
        favorites.iter().any(|(lang, ids)| remove_language_size(lang) == normalized && ids.contains(&id))
    }
}

/// `parseInt(s, 10)`; `None` for NaN.
fn parse_int_radix10(s: &str) -> Option<i64> {
    let t = s.trim_start();
    let (neg, rest) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let n: i64 = digits.parse().ok()?;
    Some(if neg { -n } else { n })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CustomTextMode {
    Repeat,
    Random,
    Shuffle,
}

/// `CustomTextSettings`. Serializes to upstream's localStorage shape:
/// `{ text, mode, limit: { value, mode }, pipeDelimiter }`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, Deserialize)]
#[serde(from = "CustomTextSettingsJson", into = "CustomTextSettingsJson")]
pub struct CustomTextSettings {
    pub text: Vec<String>,
    pub mode: CustomTextMode,
    pub limit_mode: CustomTextLimitMode,
    pub limit_value: u32,
    pub pipe_delimiter: bool,
}

impl Default for CustomTextSettings {
    /// `defaultCustomTextSettings`.
    fn default() -> Self {
        Self {
            text: ["The", "quick", "brown", "fox", "jumps", "over", "the", "lazy", "dog"]
                .map(String::from)
                .to_vec(),
            mode: CustomTextMode::Repeat,
            limit_mode: CustomTextLimitMode::Word,
            limit_value: 9,
            pipe_delimiter: false,
        }
    }
}

impl CustomTextSettings {
    /// `setText`: also resets the limit value to the word count.
    pub fn set_text(&mut self, text: Vec<String>) {
        self.limit_value = text.len() as u32;
        self.text = text;
    }

    /// `setMode`: also resets the limit value to the word count.
    pub fn set_mode(&mut self, mode: CustomTextMode) {
        self.mode = mode;
        self.limit_value = self.text.len() as u32;
    }
}

#[derive(serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CustomTextLimitJson {
    value: u32,
    mode: CustomTextLimitMode,
}

#[derive(serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CustomTextSettingsJson {
    text: Vec<String>,
    mode: CustomTextMode,
    limit: CustomTextLimitJson,
    pipe_delimiter: bool,
}

impl From<CustomTextSettingsJson> for CustomTextSettings {
    fn from(j: CustomTextSettingsJson) -> Self {
        Self { text: j.text, mode: j.mode, limit_mode: j.limit.mode, limit_value: j.limit.value, pipe_delimiter: j.pipe_delimiter }
    }
}

impl From<CustomTextSettings> for CustomTextSettingsJson {
    fn from(s: CustomTextSettings) -> Self {
        Self {
            text: s.text,
            mode: s.mode,
            limit: CustomTextLimitJson { value: s.limit_value, mode: s.limit_mode },
            pipe_delimiter: s.pipe_delimiter,
        }
    }
}
