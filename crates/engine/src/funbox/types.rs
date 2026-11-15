//! Port of `packages/funbox/src/types.ts`.

/// `FunboxProperty`. [`FunboxProperty::as_str`] gives upstream's string form,
/// which validation matches on (`startsWith("toPush")` etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FunboxProperty {
    HasCssFile,
    IgnoresLanguage,
    IgnoresLayout,
    NoLetters,
    ChangesLayout,
    UsesLayout,
    Nospace,
    ChangesWordsVisibility,
    ChangesWordsFrequency,
    ChangesCapitalisation,
    ConflictsWithSymmetricChars,
    SymmetricChars,
    Speaks,
    Unspeakable,
    NoInfiniteDuration,
    NoJoiningScript,
    /// `toPush:${number}`
    ToPush(u32),
    /// `wordOrder:reverse`
    WordOrderReverse,
    ReverseDirection,
    IgnoreReducedMotion,
}

impl FunboxProperty {
    pub fn as_str(&self) -> String {
        match self {
            Self::HasCssFile => "hasCssFile".into(),
            Self::IgnoresLanguage => "ignoresLanguage".into(),
            Self::IgnoresLayout => "ignoresLayout".into(),
            Self::NoLetters => "noLetters".into(),
            Self::ChangesLayout => "changesLayout".into(),
            Self::UsesLayout => "usesLayout".into(),
            Self::Nospace => "nospace".into(),
            Self::ChangesWordsVisibility => "changesWordsVisibility".into(),
            Self::ChangesWordsFrequency => "changesWordsFrequency".into(),
            Self::ChangesCapitalisation => "changesCapitalisation".into(),
            Self::ConflictsWithSymmetricChars => "conflictsWithSymmetricChars".into(),
            Self::SymmetricChars => "symmetricChars".into(),
            Self::Speaks => "speaks".into(),
            Self::Unspeakable => "unspeakable".into(),
            Self::NoInfiniteDuration => "noInfiniteDuration".into(),
            Self::NoJoiningScript => "noJoiningScript".into(),
            Self::ToPush(n) => format!("toPush:{n}"),
            Self::WordOrderReverse => "wordOrder:reverse".into(),
            Self::ReverseDirection => "reverseDirection".into(),
            Self::IgnoreReducedMotion => "ignoreReducedMotion".into(),
        }
    }
}

/// `FunboxCSSModification`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FunboxCssModification {
    TypingTest,
    Words,
    Body,
    Main,
}

impl FunboxCssModification {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::TypingTest => "typingTest",
            Self::Words => "words",
            Self::Body => "body",
            Self::Main => "main",
        }
    }
}

/// A config value as seen by funbox validation (`ConfigValue` upstream).
/// Comparisons follow JS `===`.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigValue {
    Bool(bool),
    Number(f64),
    String(String),
    /// Arrays, objects, null: never `===` to a forced value.
    Other,
}

impl From<&str> for ConfigValue {
    fn from(s: &str) -> Self {
        Self::String(s.to_string())
    }
}
impl From<bool> for ConfigValue {
    fn from(b: bool) -> Self {
        Self::Bool(b)
    }
}
impl From<f64> for ConfigValue {
    fn from(n: f64) -> Self {
        Self::Number(n)
    }
}

/// One allowed value inside `frontendForcedConfig` (`string[] | boolean[]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForcedValue {
    Str(&'static str),
    Bool(bool),
}

impl ForcedValue {
    pub fn to_config_value(self) -> ConfigValue {
        match self {
            Self::Str(s) => ConfigValue::String(s.to_string()),
            Self::Bool(b) => ConfigValue::Bool(b),
        }
    }
}

/// `FunboxForcedConfig`: key → allowed values, in declaration order.
pub type FunboxForcedConfig = &'static [(&'static str, &'static [ForcedValue])];

/// `FunboxMetadata`. Optional upstream arrays are empty slices here; upstream
/// never distinguishes `undefined` from `[]` for them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FunboxMetadata {
    pub name: &'static str,
    pub alias: Option<&'static str>,
    pub description: &'static str,
    pub properties: &'static [FunboxProperty],
    pub frontend_forced_config: Option<FunboxForcedConfig>,
    pub frontend_functions: &'static [&'static str],
    pub difficulty_level: u32,
    pub can_get_pb: bool,
    pub css_modifications: &'static [FunboxCssModification],
}

impl FunboxMetadata {
    /// A bare metadata object (`{ name } as FunboxMetadata` in upstream tests).
    pub const fn named(name: &'static str) -> Self {
        Self {
            name,
            alias: None,
            description: "",
            properties: &[],
            frontend_forced_config: None,
            frontend_functions: &[],
            difficulty_level: 0,
            can_get_pb: false,
            css_modifications: &[],
        }
    }

    pub fn has_property(&self, p: FunboxProperty) -> bool {
        self.properties.contains(&p)
    }

    /// `properties?.find(fp => fp.startsWith(prefix))`
    pub fn property_starting_with(&self, prefix: &str) -> Option<String> {
        self.properties.iter().map(FunboxProperty::as_str).find(|s| s.starts_with(prefix))
    }

    pub fn has_function(&self, f: &str) -> bool {
        self.frontend_functions.contains(&f)
    }
}
