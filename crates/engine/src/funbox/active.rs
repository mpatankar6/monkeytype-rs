//! The active funboxes: port of `frontend/src/ts/test/funbox/{active,list}.ts`
//! and the generator-facing parts of `funbox-functions.ts`, as an
//! implementation of [`FunboxHooks`].

use std::cell::RefCell;
use std::rc::Rc;

use crate::random::Random;
use crate::words::data::LanguageObject;
use crate::words::generator::{FunboxHooks, PolyglotWord, WordOrder};
use crate::words::wordset::{FunboxWordsFrequency, Wordset};

use super::functions::{alter_text_for, get_emulated_char, get_word_58008, implemented_functions, punctuate_word_for};
use super::generate::{
    get_ascii, get_binary, get_gibberish, get_hexadecimal, get_random_ipv4_address, get_random_ipv6_address,
    get_specials, DdrState,
};
use super::list::get_object;
use super::polyglot::PolyglotWordset;
use super::pseudolang::PseudolangWordGenerator;
use super::types::{FunboxMetadata, FunboxProperty};
use super::validation::check_compatibility;

/// A [`Random`] handle that can be cloned and shared, so the funboxes and the
/// word generator draw from one stream in upstream's `Math.random()` order.
#[derive(Clone)]
pub struct SharedRandom(Rc<RefCell<Box<dyn Random>>>);

impl SharedRandom {
    pub fn new(rng: Box<dyn Random>) -> Self {
        Self(Rc::new(RefCell::new(rng)))
    }
}

impl Random for SharedRandom {
    fn random(&mut self) -> f64 {
        self.0.borrow_mut().random()
    }
}

/// `weakspot.getWord(wordset)`: supplied by the caller (`WeakSpot.getWord`).
pub type WeakSpotProvider = Box<dyn FnMut(&Wordset, &mut dyn Random) -> String>;
/// `pullSection(language)` of `poetry` / `wikipedia` (network): called with
/// the funbox name and the language upstream passes; returns the section's
/// words, or `None` for upstream's `false`.
pub type SectionProvider = Box<dyn FnMut(&str, &str) -> Option<Vec<String>>>;

/// The active funboxes (`Config.funbox`) with the state their functions keep.
pub struct ActiveFunboxes {
    active: Vec<&'static FunboxMetadata>,
    /// Randomness for hooks the trait gives no RNG to (`punctuateWord`,
    /// `alterText`, `withWords`). Pass a [`SharedRandom`] clone of the
    /// generator's RNG to keep upstream's single `Math.random()` stream.
    rng: Box<dyn Random>,
    /// `Config.language` (read by `58008.getWord`).
    pub language: String,
    ddr: DdrState,
    weak_spot: Option<WeakSpotProvider>,
    section_provider: Option<SectionProvider>,
    polyglot_languages: Option<Vec<LanguageObject>>,
    current_polyglot: Option<PolyglotWordset>,
    current_pseudolang: Option<PseudolangWordGenerator>,
}

impl ActiveFunboxes {
    /// Builds the active set from `Config.funbox`. Like `activate()`, an
    /// incompatible (or unknown) combination is rejected with upstream's
    /// error message.
    pub fn new<S: AsRef<str>>(names: &[S], language: &str, rng: Box<dyn Random>) -> Result<Self, String> {
        if !check_compatibility(names, None) {
            let list = names.iter().map(|n| n.as_ref().replace('_', " ")).collect::<Vec<_>>().join(", ");
            return Err(format!("Failed to activate funbox: funboxes {list} are not compatible"));
        }
        Ok(Self {
            active: names.iter().filter_map(|n| get_object(n.as_ref())).collect(),
            rng,
            language: language.to_string(),
            ddr: DdrState::default(),
            weak_spot: None,
            section_provider: None,
            polyglot_languages: None,
            current_polyglot: None,
            current_pseudolang: None,
        })
    }

    pub fn set_weak_spot_provider(&mut self, p: WeakSpotProvider) {
        self.weak_spot = Some(p);
    }

    pub fn set_section_provider(&mut self, p: SectionProvider) {
        self.section_provider = Some(p);
    }

    /// The loaded `Config.customPolyglot` languages, already checked with
    /// [`super::polyglot::check_polyglot_languages`].
    pub fn set_polyglot_languages(&mut self, languages: Vec<LanguageObject>) {
        self.polyglot_languages = Some(languages);
    }

    /// `getActiveFunboxNames()`.
    pub fn names(&self) -> Vec<&'static str> {
        self.active.iter().map(|f| f.name).collect()
    }

    /// `getActiveFunboxes()`.
    pub fn funboxes(&self) -> &[&'static FunboxMetadata] {
        &self.active
    }

    /// `isFunboxActive(name)`.
    pub fn is_active(&self, name: &str) -> bool {
        self.active.iter().any(|f| f.name == name)
    }

    /// `isFunboxActiveWithProperty(property)`.
    pub fn is_active_with_property(&self, p: FunboxProperty) -> bool {
        self.active.iter().any(|f| f.has_property(p))
    }

    /// `getActiveFunboxesWithProperty(property)`.
    pub fn with_property(&self, p: FunboxProperty) -> Vec<&'static FunboxMetadata> {
        self.active.iter().copied().filter(|f| f.has_property(p)).collect()
    }

    /// `getActiveFunboxesWithFunction(name)`.
    pub fn with_function(&self, function: &str) -> Vec<&'static FunboxMetadata> {
        self.active.iter().copied().filter(|f| implemented_functions(f.name).contains(&function)).collect()
    }

    /// `isFunboxActiveWithFunction(name)`.
    pub fn is_active_with_function(&self, function: &str) -> bool {
        !self.with_function(function).is_empty()
    }

    /// `findSingleActiveFunboxWithFunction(name)`; `Err` is upstream's throw.
    pub fn find_single_with_function(&self, function: &str) -> Result<Option<&'static FunboxMetadata>, String> {
        let m = self.with_function(function);
        match m.len() {
            0 => Ok(None),
            1 => Ok(Some(m[0])),
            n => Err(format!("Expecting exactly one funbox implementing \"{function} but found {n}")),
        }
    }

    /// `findSingleActiveFunboxWithProperty(property)`; `Err` is upstream's throw.
    pub fn find_single_with_property(&self, p: FunboxProperty) -> Result<Option<&'static FunboxMetadata>, String> {
        let m = self.with_property(p);
        match m.len() {
            0 => Ok(None),
            1 => Ok(Some(m[0])),
            n => Err(format!("Expecting exactly one funbox with property \"{} but found {n}", p.as_str())),
        }
    }

    /// The single funbox implementing `function`. Construction checked
    /// compatibility, which rules out two of any generator-facing function.
    fn single(&self, function: &str) -> Option<&'static FunboxMetadata> {
        self.with_function(function).first().copied()
    }

    /// `getEmulatedChar(event)` of the single funbox implementing it.
    pub fn get_emulated_char(&self, key: &str) -> Option<&'static str> {
        self.single("getEmulatedChar").and_then(|f| get_emulated_char(f.name, key))
    }

    /// `punctuateWord` with an explicit RNG.
    pub fn punctuate_word_with(&self, word: &str, rng: &mut dyn Random) -> Option<String> {
        let fb = self.single("punctuateWord")?;
        punctuate_word_for(fb.name, word, rng)
    }

    /// `applyFunboxesToWord` with an explicit RNG.
    pub fn alter_text_with(&self, mut word: String, word_index: usize, words_bound: i64, rng: &mut dyn Random) -> String {
        for fb in self.with_function("alterText") {
            if let Some(w) = alter_text_for(fb.name, &word, word_index, words_bound, rng) {
                word = w;
            }
        }
        word
    }

    /// `withWords` with an explicit RNG.
    pub fn with_words_with(&mut self, words: &[String], rng: &mut dyn Random) -> Option<Wordset> {
        self.current_polyglot = None;
        self.current_pseudolang = None;
        let fb = self.single("withWords")?;
        match fb.name {
            "pseudolang" => {
                let generator = PseudolangWordGenerator::new(words.to_vec());
                let mut ws = Wordset::new(generator.words.clone());
                ws.pseudolang = Some(Box::new(generator.clone()));
                self.current_pseudolang = Some(generator);
                Some(ws)
            }
            "polyglot" => {
                let languages = self.polyglot_languages.as_ref()?;
                let pw = PolyglotWordset::new(languages, rng);
                let ws = Wordset::new(pw.words.clone());
                self.current_polyglot = Some(pw);
                Some(ws)
            }
            _ => None,
        }
    }

    /// The pseudolang generator built by the last `withWords`, whose
    /// `random_word` upstream uses in place of `Wordset.randomWord`.
    pub fn pseudolang(&self) -> Option<&PseudolangWordGenerator> {
        self.current_pseudolang.as_ref()
    }

    /// The polyglot wordset built by the last `withWords`.
    pub fn polyglot(&self) -> Option<&PolyglotWordset> {
        self.current_polyglot.as_ref()
    }

    /// `getResultContent()` of `layoutfluid` (the only implementation).
    pub fn get_result_content(&self, custom_layoutfluid: &[String]) -> Option<String> {
        self.single("getResultContent").map(|_| custom_layoutfluid.join(" "))
    }
}

impl FunboxHooks for ActiveFunboxes {
    fn punctuate_word(&mut self, word: &str) -> Option<String> {
        let fb = self.single("punctuateWord")?;
        punctuate_word_for(fb.name, word, self.rng.as_mut())
    }

    fn words_frequency_mode(&self) -> Option<FunboxWordsFrequency> {
        // zipf is the only implementation
        self.single("getWordsFrequencyMode").map(|_| FunboxWordsFrequency::Zipf)
    }

    fn has_pull_section(&self) -> bool {
        self.is_active_with_function("pullSection")
    }

    fn pull_section(&mut self, language: &str) -> Option<Vec<String>> {
        let fb = self.single("pullSection")?;
        let lang = match fb.name {
            // getSection((lang ?? "") || "english")
            "wikipedia" if language.is_empty() => "english",
            _ => language,
        };
        let provider = self.section_provider.as_mut()?;
        provider(fb.name, lang)
    }

    fn pull_section_funbox_name(&self) -> Option<String> {
        self.single("pullSection").map(|f| f.name.to_string())
    }

    fn has_get_word(&self) -> bool {
        self.is_active_with_function("getWord")
    }

    fn get_word(&mut self, wordset: &Wordset, word_index: usize, rng: &mut dyn Random) -> Option<String> {
        let fb = self.single("getWord")?;
        Some(match fb.name {
            "58008" => get_word_58008(&self.language, rng),
            "arrows" => self.ddr.chart2_word(word_index == 0, rng),
            "gibberish" => get_gibberish(rng),
            "ascii" => get_ascii(rng),
            "specials" => get_specials(rng),
            "weakspot" => {
                let provider = self.weak_spot.as_mut()?;
                provider(wordset, rng)
            }
            "IPv4" => get_random_ipv4_address(rng),
            "IPv6" => get_random_ipv6_address(rng),
            "binary" => get_binary(rng),
            "hexadecimal" => get_hexadecimal(rng),
            _ => return None,
        })
    }

    fn alter_text(&mut self, mut word: String, word_index: usize, words_bound: i64) -> String {
        for fb in self.with_function("alterText") {
            if let Some(w) = alter_text_for(fb.name, &word, word_index, words_bound, self.rng.as_mut()) {
                word = w;
            }
        }
        word
    }

    fn word_order(&self) -> WordOrder {
        let prop = self.active.iter().flat_map(|f| f.properties.iter()).map(|p| p.as_str()).find(|p| p.starts_with("wordOrder:"));
        match prop.as_deref().and_then(|p| p.split(':').nth(1)) {
            Some("reverse") => WordOrder::Reverse,
            _ => WordOrder::Normal,
        }
    }

    fn to_push(&self) -> Option<String> {
        self.active.iter().flat_map(|f| f.properties.iter()).map(|p| p.as_str()).find(|p| p.starts_with("toPush:"))
    }

    fn has_nospace(&self) -> bool {
        self.is_active_with_property(FunboxProperty::Nospace)
    }

    fn with_words(&mut self, words: &[String]) -> Option<Wordset> {
        // take the RNG out so `with_words_with` can borrow `self` mutably
        let mut rng = std::mem::replace(&mut self.rng, Box::new(|| 0.0));
        let out = self.with_words_with(words, rng.as_mut());
        self.rng = rng;
        out
    }

    fn polyglot_word_language(&self, word: &str) -> Option<PolyglotWord> {
        let pw = self.current_polyglot.as_ref()?;
        let language = pw.words_with_language.get(word)?.clone();
        let properties = pw.language_properties_of(&language).map(|p| (p.no_lazy_mode, p.additional_accents.clone()));
        Some(PolyglotWord { language, properties })
    }

    fn is_polyglot(&self) -> bool {
        self.current_polyglot.is_some()
    }

    fn polyglot_any_joining_script(&self) -> Option<bool> {
        self.current_polyglot.as_ref().map(PolyglotWordset::any_joining_script)
    }
}
