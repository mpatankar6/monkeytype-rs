//! Port of `frontend/src/ts/test/words-generator.ts` and `getNumbers` from
//! `frontend/src/ts/utils/generate.ts`.
//!
//! Upstream reads `Config`, funboxes, custom text, quotes and test state from
//! module globals. Here they are passed in: [`GenConfig`], [`FunboxHooks`],
//! [`CustomTextSettings`], [`QuotesController`] and [`GenState`].

use std::collections::VecDeque;

use super::{
    british_english,
    data::{CustomTextMode, CustomTextSettings, LanguageObject, Quote, QuotesController},
    english_punctuation, lazy_mode,
    wordset::{FunboxWordsFrequency, Wordset},
};
use crate::{
    events::types::{CustomTextLimitMode, Mode},
    js::trim_end,
    random::{random_element, random_int_from_range, Random},
    text::{
        capitalize_first_letter_of_each_word, convert_number_to_arabic, convert_number_to_bangla,
        convert_number_to_hindi, convert_number_to_nepali, get_last_char, remove_language_size,
    },
};

/// The `Config` fields the generator reads.
#[derive(Debug, Clone, PartialEq)]
pub struct GenConfig {
    pub mode: Mode,
    pub words: u32,
    pub time: u32,
    pub language: String,
    pub punctuation: bool,
    pub numbers: bool,
    pub lazy_mode: bool,
    pub british_english: bool,
    pub show_all_lines: bool,
    pub quote_length: Vec<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WordOrder {
    #[default]
    Normal,
    Reverse,
}

/// Funbox behaviour the generator consults. The defaults are "no funbox
/// active"; the funbox port implements this trait.
pub trait FunboxHooks {
    /// `findSingleActiveFunboxWithFunction("punctuateWord")`.
    fn punctuate_word(&mut self, _word: &str) -> Option<String> {
        None
    }
    /// `getFunboxWordsFrequency()`.
    fn words_frequency_mode(&self) -> Option<FunboxWordsFrequency> {
        None
    }
    /// `isFunboxActiveWithFunction("pullSection")`.
    fn has_pull_section(&self) -> bool {
        false
    }
    /// `funbox.functions.pullSection(language)`; `None` is upstream's
    /// `false`/`undefined` (which turns the funbox off and throws).
    fn pull_section(&mut self, _language: &str) -> Option<Vec<String>> {
        None
    }
    /// Name of the pull-section funbox, so the caller can toggle it off.
    fn pull_section_funbox_name(&self) -> Option<String> {
        None
    }
    /// `isFunboxActiveWithFunction("getWord")`.
    fn has_get_word(&self) -> bool {
        false
    }
    /// `funbox.functions.getWord(wordset, wordIndex)`.
    fn get_word(&mut self, _wordset: &Wordset, _word_index: usize, _rng: &mut dyn Random) -> Option<String> {
        None
    }
    /// Every `alterText` funbox, in order.
    fn alter_text(&mut self, word: String, _word_index: usize, _words_bound: i64) -> String {
        word
    }
    /// `getWordOrder()`.
    fn word_order(&self) -> WordOrder {
        WordOrder::Normal
    }
    /// The `toPush:` property value, if a funbox sets one.
    fn to_push(&self) -> Option<String> {
        None
    }
    /// `isFunboxActiveWithProperty("nospace")`.
    fn has_nospace(&self) -> bool {
        false
    }
    /// `funbox.functions.withWords(wordList)`; `None` when no funbox has it.
    fn with_words(&mut self, _words: &[String]) -> Option<Wordset> {
        None
    }
    /// Polyglot: the language a word came from, with its lazy-mode properties
    /// `(no_lazy_mode, additional_accents)`. `None` outside polyglot.
    fn polyglot_word_language(&self, _word: &str) -> Option<PolyglotWord> {
        None
    }
    /// Whether the current wordset is a `PolyglotWordset`.
    fn is_polyglot(&self) -> bool {
        false
    }
    /// Polyglot: whether any of its languages is a joining script.
    fn polyglot_any_joining_script(&self) -> Option<bool> {
        None
    }
}

/// Per-word language facts in polyglot mode.
#[derive(Debug, Clone, PartialEq)]
pub struct PolyglotWord {
    pub language: String,
    /// `None` when the language has no properties entry.
    pub properties: Option<(bool, Option<lazy_mode::Accents>)>,
}

/// No funboxes active.
pub struct NoFunbox;
impl FunboxHooks for NoFunbox {}

/// A follow-up the caller must apply when generation fails, mirroring the
/// config changes upstream makes before throwing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorSideEffect {
    /// `setConfig("mode", "words")`
    SetModeWords,
    /// `setQuoteLengthAll()`
    SetQuoteLengthAll,
    /// `toggleFunbox(name)`
    ToggleFunbox(String),
}

/// `WordGenError` (and the plain `Error`s thrown along the way).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordGenError {
    pub message: String,
    pub side_effect: Option<ErrorSideEffect>,
}

impl WordGenError {
    fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), side_effect: None }
    }

    fn with(message: impl Into<String>, effect: ErrorSideEffect) -> Self {
        Self { message: message.into(), side_effect: Some(effect) }
    }
}

impl std::fmt::Display for WordGenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for WordGenError {}

/// Test state the generator reads besides its own (`states/test`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GenState {
    pub is_repeated: bool,
    pub selected_quote_id: i64,
    /// `PractiseWords.before.mode !== null`.
    pub practise_words_active: bool,
    /// The user's favorite quotes (`language` → ids); `None` when signed out.
    pub favorite_quotes: Option<Vec<(String, Vec<String>)>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GetNextWordReturn {
    pub word: String,
    pub word_raw: String,
    pub section_index: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TestWordFacts {
    pub has_tab: bool,
    pub has_newline: bool,
    pub has_numbers: bool,
    pub has_korean: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GenerateWordsReturn {
    pub words: Vec<String>,
    pub section_indexes: Vec<usize>,
    pub facts: TestWordFacts,
    pub all_joining_script: bool,
}

fn is_korean(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11ff | 0x3130..=0x318f | 0xa960..=0xa97f | 0xac00..=0xd7af | 0xd7b0..=0xd7ff)
}

/// `getTestWordFacts`.
pub fn get_test_word_facts(word_lists: &[&[String]]) -> TestWordFacts {
    let text = word_lists.iter().flat_map(|l| l.iter()).cloned().collect::<Vec<_>>().join(" ");
    TestWordFacts {
        has_tab: text.contains('\t'),
        has_newline: text.contains('\n'),
        has_numbers: text.chars().any(char::is_numeric),
        has_korean: text.chars().any(is_korean),
    }
}

/// `getNumbers(len)`.
pub fn get_numbers(len: u32, rng: &mut dyn Random) -> String {
    let rand_len = random_int_from_range(rng, 1.0, len as f64) as i64;
    let mut ret = String::new();
    for i in 0..rand_len {
        let n = if i == 0 { random_int_from_range(rng, 1.0, 9.0) } else { random_int_from_range(rng, 0.0, 9.0) };
        ret.push_str(&(n as i64).to_string());
    }
    ret
}

/// `/[?!.؟]/.test(lastChar)`.
fn should_capitalize(last: Option<u16>) -> bool {
    matches!(last.and_then(|u| char::from_u32(u as u32)), Some('?' | '!' | '.' | '؟'))
}

fn is(last: Option<u16>, c: char) -> bool {
    last == Some(c as u16)
}

/// `str.replace(/ +/g, " ")`.
fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for c in s.chars() {
        if c == ' ' {
            if !prev_space {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    out
}

/// `str.replace(/(^ )|( $)/g, "")`: drop one leading and one trailing space.
fn trim_one_space(s: &str) -> String {
    let s = s.strip_prefix(' ').unwrap_or(s);
    s.strip_suffix(' ').unwrap_or(s).to_string()
}

/// `str.replace(/(^ )|( $)/gm, "")`: with the `m` flag, `^`/`$` match at every
/// line boundary (`\n`, `\r`, U+2028, U+2029), so each line loses one leading
/// and one trailing space.
fn trim_one_space_multiline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut line = String::new();
    for c in s.chars() {
        if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            out.push_str(&trim_one_space(&line));
            out.push(c);
            line.clear();
        } else {
            line.push(c);
        }
    }
    out.push_str(&trim_one_space(&line));
    out
}

/// `str.replace(/[.?!":\-,]/g, "").toLowerCase()`.
fn raw1(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '.' | '?' | '!' | '"' | ':' | '-' | ',')).collect::<String>().to_lowercase()
}

/// `str.replace(/[.?!":\-,']/g, "").toLowerCase()`.
fn raw2(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '.' | '?' | '!' | '"' | ':' | '-' | ',' | '\''))
        .collect::<String>()
        .to_lowercase()
}

/// `/[-=_+[\]{};'\\:"|,./<>?]/i`.
fn has_special(s: &str) -> bool {
    s.chars().any(|c| "-=_+[]{};'\\:\"|,./<>?".contains(c))
}

/// Quote text normalization from `getQuoteWordList`.
fn clean_quote_text(text: &str) -> String {
    // / +/gm → " "
    let t = collapse_spaces(text);
    // /( *(\r\n|\r|\n) *)/g → "\n "
    let mut out = String::with_capacity(t.len());
    let chars: Vec<char> = t.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // find a run of spaces followed by a line break
        let mut j = i;
        while j < chars.len() && chars[j] == ' ' {
            j += 1;
        }
        let brk = if j < chars.len() && chars[j] == '\r' && chars.get(j + 1) == Some(&'\n') {
            Some(2)
        } else if j < chars.len() && (chars[j] == '\r' || chars[j] == '\n') {
            Some(1)
        } else {
            None
        };
        match brk {
            Some(len) => {
                let mut k = j + len;
                while k < chars.len() && chars[k] == ' ' {
                    k += 1;
                }
                out.push_str("\n ");
                i = k;
            }
            None => {
                // no break after this space run; emit one char and move on
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    // /…/g → "..."
    let out = out.replace('…', "...");
    // trim() with JS whitespace semantics
    let start = out.trim_start_matches(crate::js::is_js_whitespace);
    trim_end(start).to_string()
}

/// Generator state (upstream's module-level `let`s).
#[derive(Debug, Clone, Default)]
pub struct WordGenerator {
    pub current_wordset: Option<Wordset>,
    pub current_language: Option<LanguageObject>,
    pub is_currently_using_funbox_section: bool,
    pub previous_random_quote: Option<Quote>,
    /// `getCurrentQuote()` from the test state.
    pub current_quote: Option<Quote>,
    pub section_index: usize,
    pub current_section: VecDeque<String>,
    pub section_history: Vec<String>,
    pub previous_get_next_word_returns: Vec<GetNextWordReturn>,
    spanish_sentence_tracker: String,
}

/// Everything a generation step reads or mutates outside the generator.
pub struct GenContext<'a> {
    pub config: &'a GenConfig,
    pub custom_text: &'a mut CustomTextSettings,
    pub quotes: &'a mut QuotesController,
    pub state: &'a GenState,
    pub funbox: &'a mut dyn FunboxHooks,
    pub rng: &'a mut dyn Random,
}

impl WordGenerator {
    pub fn new() -> Self {
        Self::default()
    }

    /// `punctuateWord`.
    pub fn punctuate_word(
        &mut self,
        ctx: &mut GenContext<'_>,
        previous_word: Option<&str>,
        current_word: &str,
        index: i64,
        maxindex: i64,
    ) -> String {
        let mut word = current_word.to_string();
        let config_language = ctx.config.language.as_str();
        let lang = config_language.split('_').next().unwrap_or("");
        let last_char = previous_word.and_then(get_last_char);
        let rng = &mut *ctx.rng;

        if let Some(w) = ctx.funbox.punctuate_word(&word) {
            return w;
        }

        if lang != "code" && lang != "georgian" && (index == 0 || should_capitalize(last_char)) {
            // always capitalise the first word or after a sentence end
            word = capitalize_first_letter_of_each_word(&word);
            if lang == "turkish" {
                word = word.replace('I', "İ");
            }
            if lang == "spanish" {
                let rand = rng.random();
                if rand > 0.9 {
                    word = format!("¿{word}");
                    self.spanish_sentence_tracker = "?".into();
                } else if rand > 0.8 {
                    word = format!("¡{word}");
                    self.spanish_sentence_tracker = "!".into();
                }
            }
        } else if (rng.random() < 0.1 && !is(last_char, '.') && !is(last_char, ',') && index != maxindex - 2)
            || index == maxindex - 1
        {
            if lang == "spanish" {
                if self.spanish_sentence_tracker == "?" || self.spanish_sentence_tracker == "!" {
                    word.push_str(&self.spanish_sentence_tracker);
                    self.spanish_sentence_tracker.clear();
                }
            } else {
                let rand = rng.random();
                if rand <= 0.8 {
                    if lang == "kurdish" {
                        word.push('.');
                    } else if lang == "nepali" || lang == "bangla" || lang == "hindi" {
                        word.push('।');
                    } else if lang == "japanese" || lang == "chinese" {
                        word.push('。');
                    } else {
                        word.push('.');
                    }
                } else if rand > 0.8 && rand < 0.9 {
                    if lang == "french" {
                        word = "?".into();
                    } else if matches!(lang, "arabic" | "persian" | "urdu" | "kurdish") {
                        word.push('؟');
                    } else if lang == "greek" {
                        word.push(';');
                    } else if lang == "japanese" || lang == "chinese" {
                        word.push('？');
                    } else {
                        word.push('?');
                    }
                } else if lang == "french" {
                    word = "!".into();
                } else if lang == "japanese" || lang == "chinese" {
                    word.push('！');
                } else {
                    word.push('!');
                }
            }
        } else if rng.random() < 0.01 && !is(last_char, ',') && !is(last_char, '.') && lang != "russian" {
            word = format!("\"{word}\"");
        } else if rng.random() < 0.011
            && !is(last_char, ',')
            && !is(last_char, '.')
            && lang != "russian"
            && lang != "ukrainian"
            && lang != "slovak"
        {
            word = format!("'{word}'");
        } else if rng.random() < 0.012 && !is(last_char, ',') && !is(last_char, '.') {
            if lang == "code" {
                let r = rng.random();
                let mut brackets = vec!["()", "{}", "[]", "<>"];
                if config_language.starts_with("code_javascript") {
                    brackets.push("``");
                }
                let bracket = brackets[(r * brackets.len() as f64).floor() as usize];
                let mut b = bracket.chars();
                let (open, close) = (b.next().unwrap(), b.next().unwrap());
                word = format!("{open}{word}{close}");
            } else if lang == "japanese" || lang == "chinese" {
                word = format!("（{word}）");
            } else {
                word = format!("({word})");
            }
        } else if rng.random() < 0.013
            && ![',', '.', ';', '؛', ':', '；', '：'].iter().any(|&c| is(last_char, c))
        {
            if lang == "french" {
                word = ":".into();
            } else if lang == "chinese" {
                word.push('：');
            } else {
                word.push(':');
            }
        } else if rng.random() < 0.014 && !is(last_char, ',') && !is(last_char, '.') && previous_word != Some("-") {
            word = "-".into();
        } else if rng.random() < 0.015 && ![',', '.', ';', '؛', '；', '：'].iter().any(|&c| is(last_char, c)) {
            if lang == "french" {
                word = ";".into();
            } else if lang == "greek" {
                // U+00B7 has fallen out of use and has no dedicated key
                word = ".".into();
            } else if lang == "arabic" || lang == "kurdish" {
                word.push('؛');
            } else if lang == "chinese" {
                word.push('；');
            } else {
                word.push(';');
            }
        } else if rng.random() < 0.2 && !is(last_char, ',') {
            if matches!(lang, "arabic" | "urdu" | "persian" | "kurdish") {
                word.push('،');
            } else if lang == "japanese" {
                word.push('、');
            } else if lang == "chinese" {
                word.push('，');
            } else {
                word.push(',');
            }
        } else if rng.random() < 0.25 && lang == "code" {
            const SPECIALS: &[&str] = &["{", "}", "[", "]", "(", ")", ";", "=", "+", "%", "/"];
            const SPECIALS_C: &[&str] = &[
                "{", "}", "[", "]", "(", ")", ";", "=", "+", "%", "/", "/*", "*/", "//", "!=", "==", "<=", ">=", "||",
                "&&", "<<", ">>", "%=", "&=", "*=", "++", "+=", "--", "-=", "/=", "^=", "|=",
            ];
            let pool: Vec<&str> = if (config_language.starts_with("code_c") && !config_language.starts_with("code_css"))
                || config_language.starts_with("code_arduino")
            {
                SPECIALS_C.to_vec()
            } else if config_language.starts_with("code_javascript") {
                SPECIALS.iter().copied().chain(["`"]).collect()
            } else {
                SPECIALS.to_vec()
            };
            word = random_element(rng, &pool).map(|s| s.to_string()).unwrap_or_default();
        } else if rng.random() < 0.5 && lang == "english" && english_punctuation::check(&word) {
            word = english_punctuation::replace(&word, rng);
        }

        if word.contains('\t') {
            word = word.replace('\t', "");
            word.push('\t');
        }
        if word.contains('\n') {
            word = word.replace('\n', "");
            word.push('\n');
        }
        word
    }

    /// `getFunboxSection`.
    fn get_funbox_section(&mut self, ctx: &mut GenContext<'_>) -> Result<Vec<String>, WordGenError> {
        let mut ret = Vec::new();
        if ctx.funbox.has_pull_section() {
            let Some(section) = ctx.funbox.pull_section(&ctx.config.language) else {
                let name = ctx.funbox.pull_section_funbox_name().unwrap_or_default();
                return Err(WordGenError::with("Failed to pull section", ErrorSideEffect::ToggleFunbox(name)));
            };
            for word in section {
                if ret.len() as u32 >= ctx.config.words && ctx.config.mode == Mode::Words {
                    break;
                }
                ret.push(word);
            }
        }
        Ok(ret)
    }

    /// `applyLazyModeToWord`.
    fn apply_lazy_mode_to_word(&self, ctx: &GenContext<'_>, word: &str, language: &LanguageObject) -> String {
        if ctx.funbox.is_polyglot() {
            let info = ctx.funbox.polyglot_word_language(word);
            let props = info.and_then(|i| i.properties);
            let allow = props.as_ref().is_some_and(|(no_lazy, _)| !no_lazy) || ctx.config.mode == Mode::Custom;
            if ctx.config.lazy_mode && allow {
                if let Some((_, accents)) = &props {
                    return lazy_mode::replace_accents(word, accents.as_ref());
                }
            }
            return word.to_string();
        }
        let allow = !language.no_lazy_mode || ctx.config.mode == Mode::Custom;
        if ctx.config.lazy_mode && allow {
            return lazy_mode::replace_accents(word, language.additional_accents.as_ref());
        }
        word.to_string()
    }

    fn quote_text_split_len(&self) -> Option<usize> {
        self.current_quote.as_ref().and_then(|q| q.text_split.as_ref()).map(Vec::len)
    }

    /// `getLimit`.
    pub fn get_limit(&self, ctx: &GenContext<'_>) -> Result<i64, WordGenError> {
        let c = ctx.config;
        if c.mode == Mode::Zen {
            return Ok(0);
        }
        let mut limit: i64 = 100;

        if c.mode == Mode::Quote && self.current_quote.is_none() {
            return Err(WordGenError::new("Random quote is null"));
        }
        let quote_len = || self.quote_text_split_len().unwrap_or(0) as i64;
        let custom = &*ctx.custom_text;

        if c.show_all_lines {
            if c.mode == Mode::Custom {
                limit = custom.limit_value as i64;
            }
            if c.mode == Mode::Words {
                limit = c.words as i64;
            }
            if c.mode == Mode::Quote {
                limit = quote_len();
            }
        }

        // infinite words
        if c.mode == Mode::Words && c.words == 0 {
            limit = 100;
        }

        if c.mode == Mode::Custom {
            if custom.limit_value == 0 || custom.limit_mode == CustomTextLimitMode::Time {
                limit = 100;
            } else {
                limit = (custom.limit_value as i64).min(100);
            }
        }

        if let Some(to_push) = ctx.funbox.to_push() {
            // `+(prop.split(":")[1])`: JS unary plus; malformed values become NaN,
            // which then fails every later comparison
            let value = to_push.split(':').nth(1).unwrap_or("").trim();
            match value.parse::<f64>() {
                Ok(v) if v.fract() == 0.0 => limit = v as i64,
                _ => return Err(WordGenError::new(format!("Invalid toPush value: {to_push}"))),
            }
        }

        if c.mode == Mode::Words && c.words != 0 && (c.words as i64) < limit {
            limit = c.words as i64;
        }
        if c.mode == Mode::Quote && quote_len() < limit {
            limit = quote_len();
        }
        if c.mode == Mode::Custom
            && custom.limit_mode == CustomTextLimitMode::Word
            && (custom.limit_value as i64) < limit
            && custom.limit_value != 0
        {
            limit = custom.limit_value as i64;
        }
        Ok(limit)
    }

    /// `getQuoteWordList`. The caller must have loaded the quote file for the
    /// language into `ctx.quotes` (upstream's `QuotesController.getQuotes`).
    fn get_quote_word_list(
        &mut self,
        ctx: &mut GenContext<'_>,
        language: &LanguageObject,
        word_order: WordOrder,
    ) -> Result<Vec<String>, WordGenError> {
        if ctx.state.is_repeated {
            let Some(ws) = self.current_wordset.as_mut() else {
                return Err(WordGenError::new("Current wordset is null"));
            };
            self.current_quote = self.previous_random_quote.clone();
            // re-reverse, because generateWords reverses again
            if word_order == WordOrder::Reverse {
                ws.words.reverse();
            }
            return Ok(ws.words.clone());
        }

        let language_to_get = if language.name.starts_with("swiss_german") { "german" } else { language.name.as_str() };
        let normalized = remove_language_size(language_to_get);
        if ctx.quotes.loaded_language() != Some(normalized.as_str()) || ctx.quotes.is_empty() {
            let pretty = remove_language_size(&ctx.config.language).replace('_', " ");
            return Err(WordGenError::with(format!("No {pretty} quotes found"), ErrorSideEffect::SetModeWords));
        }

        let ql = &ctx.config.quote_length;
        let rq_id = if ql.contains(&-2) && ql.len() == 1 {
            match ctx.quotes.get_quote_by_id(ctx.state.selected_quote_id) {
                Some(q) => q.id,
                None => {
                    return Err(WordGenError::with(
                        format!("Quote {} does not exist", ctx.state.selected_quote_id),
                        ErrorSideEffect::SetQuoteLengthAll,
                    ))
                }
            }
        } else if ql.contains(&-3) {
            match ctx.quotes.get_random_favorite_quote(&ctx.config.language, ctx.state.favorite_quotes.as_deref(), ctx.rng)
            {
                Some(q) => q.id,
                None => {
                    return Err(WordGenError::with("No favorite quotes found", ErrorSideEffect::SetQuoteLengthAll))
                }
            }
        } else {
            match ctx.quotes.get_random_quote(ctx.rng) {
                Some(q) => q.id,
                None => {
                    return Err(WordGenError::with(
                        "No quotes found for selected quote length",
                        ErrorSideEffect::SetQuoteLengthAll,
                    ))
                }
            }
        };

        // upstream mutates the stored quote object in place
        let config_language = remove_language_size(&ctx.config.language);
        let british = ctx.config.british_english;
        let rq = ctx
            .quotes
            .quotes
            .iter_mut()
            .find(|q| q.id == rq_id)
            .expect("quote id came from this collection");
        rq.language = config_language;
        rq.text = clean_quote_text(&rq.text);
        let split_source = match &rq.british_text {
            Some(bt) if !bt.is_empty() && british => bt.clone(),
            _ => rq.text.clone(),
        };
        rq.text_split = Some(split_source.split(' ').map(String::from).collect());

        self.current_quote = Some(rq.clone());
        Ok(self.current_quote.as_ref().and_then(|q| q.text_split.clone()).unwrap_or_default())
    }

    /// `generateWords`. `language` is the loaded language object; upstream's
    /// in-place `reverse()` of the source list is reproduced on it and on
    /// `ctx.custom_text`.
    pub fn generate_words(
        &mut self,
        ctx: &mut GenContext<'_>,
        language: &mut LanguageObject,
    ) -> Result<GenerateWordsReturn, WordGenError> {
        if !ctx.state.is_repeated {
            self.previous_get_next_word_returns.clear();
        }
        self.previous_random_quote = self.current_quote.take();
        self.current_section.clear();
        self.section_index = 0;
        self.section_history.clear();
        self.current_language = Some(language.clone());

        let mut ret = GenerateWordsReturn { all_joining_script: language.joining_script, ..Default::default() };

        self.is_currently_using_funbox_section = ctx.funbox.has_pull_section();
        let word_order = ctx.funbox.word_order();

        // which list the words come from; reversing below mutates it in place
        enum Source {
            Language,
            Custom,
            Owned(Vec<String>),
        }
        let source = match ctx.config.mode {
            Mode::Custom => Source::Custom,
            Mode::Quote => Source::Owned(self.get_quote_word_list(ctx, language, word_order)?),
            Mode::Zen => Source::Owned(Vec::new()),
            _ => Source::Language,
        };

        let custom_and_pipe = ctx.config.mode == Mode::Custom && ctx.custom_text.pipe_delimiter;
        let limit = self.get_limit(ctx)?;

        let word_list: Vec<String> = match source {
            Source::Language => {
                if word_order == WordOrder::Reverse {
                    language.words.reverse();
                }
                language.words.clone()
            }
            Source::Custom => {
                if word_order == WordOrder::Reverse {
                    ctx.custom_text.text.reverse();
                }
                ctx.custom_text.text.clone()
            }
            Source::Owned(mut v) => {
                if word_order == WordOrder::Reverse {
                    v.reverse();
                }
                v
            }
        };
        // keep the language object we generate from in sync with the reversal
        if let Some(cl) = self.current_language.as_mut() {
            cl.words = language.words.clone();
        }

        match ctx.funbox.with_words(&word_list) {
            Some(ws) => {
                if let Some(any_joining) = ctx.funbox.polyglot_any_joining_script() {
                    ret.all_joining_script = any_joining;
                }
                self.current_wordset = Some(ws);
            }
            None => {
                let mut ws = Wordset::new(word_list);
                ws.reset_indexes();
                self.current_wordset = Some(ws);
            }
        }

        if limit == 0 {
            return Ok(ret);
        }

        let mut raw_word_list: Vec<String> = Vec::new();
        let mut i = 0usize;
        loop {
            let prev1 = raw_word_list.last().cloned().unwrap_or_default();
            let prev2 = if raw_word_list.len() >= 2 { raw_word_list[raw_word_list.len() - 2].clone() } else { String::new() };
            let next = self.get_next_word(ctx, i, limit, Some(&prev1), Some(&prev2))?;
            raw_word_list.push(next.word_raw);
            ret.words.push(next.word);
            ret.section_indexes.push(next.section_index);

            if custom_and_pipe {
                // generate whole sections, but never more than 100 words
                let section_finished_and_over_limit =
                    self.current_section.is_empty() && self.section_index as i64 >= limit;
                if section_finished_and_over_limit || ret.words.len() >= 100 {
                    break;
                }
            } else if ret.words.len() as i64 >= limit {
                break;
            }
            i += 1;
        }

        if ctx.config.mode == Mode::Quote && self.current_quote.is_none() {
            return Err(WordGenError::new("Random quote is null"));
        }

        let wordset_words = self.current_wordset.as_ref().map(|w| w.words.clone()).unwrap_or_default();
        let quote_split = if ctx.config.mode == Mode::Quote {
            self.current_quote.as_ref().and_then(|q| q.text_split.clone()).unwrap_or_default()
        } else {
            Vec::new()
        };
        ret.facts = get_test_word_facts(&[&ret.words, &wordset_words, &quote_split]);

        self.section_history.clear();
        Ok(ret)
    }

    /// `getNextWord`.
    pub fn get_next_word(
        &mut self,
        ctx: &mut GenContext<'_>,
        word_index: usize,
        words_bound: i64,
        previous_word: Option<&str>,
        previous_word2: Option<&str>,
    ) -> Result<GetNextWordReturn, WordGenError> {
        if self.current_wordset.is_none() {
            return Err(WordGenError::new("Current wordset is null"));
        }
        let Some(language) = self.current_language.clone() else {
            return Err(WordGenError::new("Current language is null"));
        };
        let c = ctx.config;

        // a quote test can be repeated mid-test, so stored returns may not
        // cover the whole quote
        if ctx.state.is_repeated && c.mode != Mode::Quote {
            match self.previous_get_next_word_returns.get(word_index) {
                Some(repeated) => {
                    let repeated = repeated.clone();
                    self.section_index += 1;
                    return Ok(repeated);
                }
                None => {
                    let custom = &*ctx.custom_text;
                    let continue_random = c.mode == Mode::Time
                        || (c.mode == Mode::Custom && custom.limit_mode == CustomTextLimitMode::Time)
                        || (c.mode == Mode::Custom
                            && custom.limit_mode == CustomTextLimitMode::Word
                            && (word_index as u32) < custom.limit_value)
                        || (c.mode == Mode::Custom
                            && custom.limit_mode == CustomTextLimitMode::Section
                            && (self.section_index as u32) < custom.limit_value)
                        || (c.mode == Mode::Words && (word_index as u32) < c.words);
                    if !continue_random {
                        return Err(WordGenError::new("Repeated word is undefined"));
                    }
                }
            }
        }

        let frequency = ctx.funbox.words_frequency_mode().unwrap_or_default();
        let ws = self.current_wordset.as_ref().expect("checked above");
        let mut random_word: Option<String> = ws.random_word(frequency, ctx.rng);
        let previous_word_raw = previous_word.map(raw1);
        let previous_word2_raw = previous_word2.map(raw2);

        let word = if self.current_section.is_empty() {
            let funbox_section = self.get_funbox_section(ctx)?;
            let custom_mode = ctx.custom_text.mode;
            let ws = self.current_wordset.as_mut().expect("checked above");

            if c.mode == Mode::Quote {
                random_word = ws.next_word();
            } else if c.mode == Mode::Custom && custom_mode == CustomTextMode::Repeat {
                random_word = ws.next_word();
            } else if c.mode == Mode::Custom
                && custom_mode == CustomTextMode::Random
                && (ws.len() < 4 || ctx.state.practise_words_active)
            {
                random_word = ws.random_word(frequency, ctx.rng);
            } else if c.mode == Mode::Custom && custom_mode == CustomTextMode::Shuffle {
                random_word = ws.shuffled_word(ctx.rng);
            } else if c.mode == Mode::Custom && ctx.custom_text.limit_mode == CustomTextLimitMode::Section {
                random_word = ws.random_word(frequency, ctx.rng);
                let prev_section = self.section_history.last().cloned();
                let prev_section2 =
                    if self.section_history.len() >= 2 { Some(self.section_history[self.section_history.len() - 2].clone()) } else { None };
                let mut regeneration_count = 0;
                while regeneration_count < 100 && (prev_section == random_word || prev_section2 == random_word) {
                    regeneration_count += 1;
                    random_word = ws.random_word(frequency, ctx.rng);
                }
            } else if self.is_currently_using_funbox_section {
                random_word = Some(funbox_section.join(" "));
            } else {
                // infinite loop emergency stop
                let mut regeneration_count = 0;
                let word0 = random_word.clone().unwrap_or_default();
                let first_after_split = word0.split(' ').next().unwrap_or("").to_lowercase();
                let mut first_lazy = self.apply_lazy_mode_to_word(ctx, &first_after_split, &language);
                loop {
                    let rw = random_word.clone().unwrap_or_default();
                    let reject = previous_word_raw.as_deref() == Some(first_lazy.as_str())
                        || previous_word2_raw.as_deref() == Some(first_lazy.as_str())
                        || (c.mode != Mode::Custom && !c.punctuation && rw == "I")
                        || (c.mode != Mode::Custom
                            && !c.punctuation
                            && !c.language.starts_with("code")
                            && has_special(&rw))
                        || (c.mode != Mode::Custom && !c.numbers && rw.chars().any(|ch| ch.is_ascii_digit()));
                    if !(regeneration_count < 100 && reject) {
                        break;
                    }
                    regeneration_count += 1;
                    let ws = self.current_wordset.as_ref().expect("checked above");
                    random_word = ws.random_word(frequency, ctx.rng);
                    let rw = random_word.clone().unwrap_or_default();
                    // upstream does not lowercase on regeneration
                    let first = rw.split(' ').next().unwrap_or("").to_string();
                    first_lazy = self.apply_lazy_mode_to_word(ctx, &first, &language);
                }
            }

            let Some(rw) = random_word else {
                // `undefined.replace` throws a TypeError upstream
                return Err(WordGenError::new("Random word is undefined"));
            };
            let mut rw = trim_one_space(&collapse_spaces(&rw));

            if let Some(w) = {
                let ws = self.current_wordset.as_ref().expect("checked above");
                ctx.funbox.get_word(ws, word_index, ctx.rng)
            } {
                rw = w;
            }

            self.current_section = rw.split(' ').map(String::from).collect();
            self.section_history.push(rw);
            self.section_index += 1;
            self.current_section.pop_front()
        } else {
            self.current_section.pop_front()
        };

        let Some(mut word) = word else {
            return Err(WordGenError::new("Random word is undefined"));
        };
        if word.is_empty() {
            return Err(WordGenError::new("Random word is empty"));
        }
        if word.contains(' ') {
            return Err(WordGenError::new("Random word contains spaces"));
        }

        let using_get_word = ctx.funbox.has_get_word();
        let word_language = if ctx.funbox.is_polyglot() {
            ctx.funbox.polyglot_word_language(&word).map(|p| p.language).unwrap_or_else(|| c.language.clone())
        } else {
            c.language.clone()
        };

        if c.mode != Mode::Custom
            && c.mode != Mode::Quote
            && word.chars().any(|ch| ch.is_ascii_uppercase())
            && !c.punctuation
            && !word_language.starts_with("german")
            && !word_language.starts_with("swiss_german")
            && !word_language.starts_with("code")
            && !word_language.starts_with("klingon")
            && !self.is_currently_using_funbox_section
            && !using_get_word
        {
            word = word.to_lowercase();
        }

        word = trim_one_space_multiline(&collapse_spaces(&word));
        word = self.apply_lazy_mode_to_word(ctx, &word, &language);

        if c.language.starts_with("swiss_german") {
            word = word.replace('ß', "ss");
        }

        if c.punctuation && !language.original_punctuation && !self.is_currently_using_funbox_section {
            word = self.punctuate_word(ctx, previous_word, &word, word_index as i64, words_bound);
        }

        word = self.apply_british_english_to_word(ctx, &word, previous_word_raw.as_deref());

        if c.numbers && ctx.rng.random() < 0.1 {
            word = get_numbers(4, ctx.rng);
            if c.language.starts_with("kurdish") {
                word = convert_number_to_arabic(&word);
            } else if c.language.starts_with("nepali") {
                word = convert_number_to_nepali(&word);
            } else if c.language.starts_with("bangla") {
                word = convert_number_to_bangla(&word);
            } else if c.language.starts_with("hindi") {
                word = convert_number_to_hindi(&word);
            }
        }

        word = ctx.funbox.alter_text(word, word_index, words_bound);

        let ret = GetNextWordReturn {
            word: append_commit_character(&word, ctx.funbox.has_nospace()),
            word_raw: word,
            section_index: self.section_index,
        };
        self.previous_get_next_word_returns.push(ret.clone());
        Ok(ret)
    }

    /// `applyBritishEnglishToWord`.
    fn apply_british_english_to_word(&self, ctx: &GenContext<'_>, word: &str, previous_word: Option<&str>) -> String {
        let c = ctx.config;
        if !c.british_english || !c.language.contains("english") {
            return word.to_string();
        }
        if c.mode == Mode::Quote
            && self.current_quote.as_ref().and_then(|q| q.british_text.as_deref()).is_some_and(|t| !t.is_empty())
        {
            return word.to_string();
        }
        british_english::replace(word, previous_word, c.mode == Mode::Quote)
    }

    /// `areAllWordsGenerated`.
    pub fn are_all_words_generated(&self, ctx: &GenContext<'_>, words_len: usize) -> bool {
        let c = ctx.config;
        let custom = &*ctx.custom_text;
        let n = words_len as u32;
        (c.mode == Mode::Words && n >= c.words && c.words > 0)
            || (c.mode == Mode::Custom
                && custom.limit_mode == CustomTextLimitMode::Word
                && n >= custom.limit_value
                && custom.limit_value != 0)
            || (c.mode == Mode::Quote && words_len >= self.quote_text_split_len().unwrap_or(0))
            || (c.mode == Mode::Custom
                && custom.limit_mode == CustomTextLimitMode::Section
                && self.section_index as u32 >= custom.limit_value
                && self.current_section.is_empty()
                && custom.limit_value != 0)
    }
}

/// `appendCommitCharacter`.
pub fn append_commit_character(word: &str, nospace: bool) -> String {
    if word.ends_with('\n') || nospace {
        word.to_string()
    } else {
        format!("{word} ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random::Seeded;

    fn english() -> LanguageObject {
        LanguageObject {
            name: "english".into(),
            right_to_left: false,
            no_lazy_mode: true,
            joining_script: false,
            ordered_by_frequency: true,
            words: ["the", "be", "of", "and", "a", "to", "in", "he", "have", "it", "that", "for", "they", "I"]
                .map(String::from)
                .to_vec(),
            additional_accents: None,
            bcp47: None,
            preferred_font: None,
            original_punctuation: false,
        }
    }

    fn config(mode: Mode) -> GenConfig {
        GenConfig {
            mode,
            words: 25,
            time: 30,
            language: "english".into(),
            punctuation: false,
            numbers: false,
            lazy_mode: false,
            british_english: false,
            show_all_lines: false,
            quote_length: vec![1],
        }
    }

    fn run(cfg: &GenConfig, seed: u32) -> GenerateWordsReturn {
        let mut custom = CustomTextSettings::default();
        let mut quotes = QuotesController::default();
        let state = GenState::default();
        let mut fb = NoFunbox;
        let mut rng = Seeded::new(seed);
        let mut ctx = GenContext {
            config: cfg,
            custom_text: &mut custom,
            quotes: &mut quotes,
            state: &state,
            funbox: &mut fb,
            rng: &mut rng,
        };
        let mut lang = english();
        WordGenerator::new().generate_words(&mut ctx, &mut lang).unwrap()
    }

    #[test]
    fn words_mode_generates_word_count() {
        let r = run(&config(Mode::Words), 1);
        assert_eq!(r.words.len(), 25);
        assert!(r.words.iter().all(|w| w.ends_with(' ')));
        // no immediate repeats, no "I" without punctuation
        for pair in r.words.windows(2) {
            assert_ne!(pair[0], pair[1]);
        }
        assert!(!r.words.iter().any(|w| w == "I "));
    }

    #[test]
    fn time_mode_generates_100() {
        assert_eq!(run(&config(Mode::Time), 2).words.len(), 100);
    }

    #[test]
    fn zen_generates_nothing() {
        assert!(run(&config(Mode::Zen), 3).words.is_empty());
    }

    #[test]
    fn custom_repeat_is_in_order() {
        let r = run(&config(Mode::Custom), 4);
        let joined: String = r.words.concat();
        assert_eq!(joined, "The quick brown fox jumps over the lazy dog ");
    }

    #[test]
    fn punctuation_capitalizes_first_and_ends_sentence() {
        let mut cfg = config(Mode::Words);
        cfg.punctuation = true;
        cfg.words = 10;
        for seed in 0..50 {
            let r = run(&cfg, seed);
            let first = r.words[0].chars().next().unwrap();
            assert!(first.is_uppercase() || !first.is_alphabetic(), "{r:?}");
            let last = r.words.last().unwrap().trim_end();
            assert!(last.ends_with(['.', '?', '!']), "{last}");
        }
    }

    #[test]
    fn clean_quote_text_matches_regexes() {
        assert_eq!(clean_quote_text("  a  b \r\n  c…  "), "a b\n c...");
        assert_eq!(clean_quote_text("x\ny"), "x\n y");
    }

    #[test]
    fn get_numbers_shape() {
        let mut rng = Seeded::new(9);
        for _ in 0..1000 {
            let n = get_numbers(4, &mut rng);
            assert!((1..=4).contains(&n.len()));
            assert!(!n.starts_with('0'));
        }
    }
}
