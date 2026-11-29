//! Port of `packages/funbox/src/list.ts`.

use super::types::{
    ForcedValue::{self, Bool, Str},
    FunboxCssModification as Css, FunboxMetadata,
    FunboxProperty::{self, *},
};

const NO_NUMBERS: &[(&str, &[ForcedValue])] = &[("numbers", &[Bool(false)])];
const NO_PUNCTUATION_NUMBERS: &[(&str, &[ForcedValue])] =
    &[("punctuation", &[Bool(false)]), ("numbers", &[Bool(false)])];
const HIGHLIGHT_LETTER_OFF: &[(&str, &[ForcedValue])] = &[("highlightMode", &[Str("letter"), Str("off")])];

const fn fb(
    name: &'static str,
    description: &'static str,
    can_get_pb: bool,
    difficulty_level: u32,
    properties: &'static [FunboxProperty],
) -> FunboxMetadata {
    FunboxMetadata {
        name,
        alias: None,
        description,
        properties,
        frontend_forced_config: None,
        frontend_functions: &[],
        difficulty_level,
        can_get_pb,
        css_modifications: &[],
    }
}

/// Every funbox, in upstream's `Object.keys(list)` order.
pub static LIST: &[FunboxMetadata] = &[
    FunboxMetadata {
        alias: Some("numbers"),
        frontend_forced_config: Some(NO_NUMBERS),
        frontend_functions: &["getWord", "punctuateWord", "rememberSettings", "getEmulatedChar"],
        ..fb("58008", "A special mode for accountants.", false, 1, &[IgnoresLanguage, IgnoresLayout, NoLetters])
    },
    FunboxMetadata {
        css_modifications: &[Css::Main],
        ..fb("mirror", "Everything is mirrored!", true, 3, &[HasCssFile])
    },
    FunboxMetadata {
        css_modifications: &[Css::Main],
        ..fb("upside_down", "Everything is upside down!", true, 3, &[HasCssFile])
    },
    FunboxMetadata {
        css_modifications: &[Css::TypingTest],
        ..fb("nausea", "I think I'm gonna be sick.", true, 2, &[HasCssFile, IgnoreReducedMotion])
    },
    FunboxMetadata {
        css_modifications: &[Css::TypingTest],
        ..fb(
            "round_round_baby",
            "...right round, like a record baby. Right, round round round.",
            true,
            3,
            &[HasCssFile, IgnoreReducedMotion],
        )
    },
    FunboxMetadata {
        frontend_forced_config: Some(HIGHLIGHT_LETTER_OFF),
        frontend_functions: &["applyConfig", "rememberSettings"],
        ..fb("simon_says", "Type what simon says.", true, 1, &[HasCssFile, ChangesWordsVisibility, UsesLayout])
    },
    FunboxMetadata {
        frontend_forced_config: Some(HIGHLIGHT_LETTER_OFF),
        frontend_functions: &["applyConfig", "rememberSettings", "toggleScript"],
        css_modifications: &[Css::Words],
        ..fb("tts", "Listen closely.", true, 1, &[HasCssFile, ChangesWordsVisibility, Speaks])
    },
    FunboxMetadata {
        css_modifications: &[Css::Words],
        ..fb(
            "choo_choo",
            "All the letters are spinning!",
            true,
            2,
            &[HasCssFile, NoJoiningScript, ConflictsWithSymmetricChars, IgnoreReducedMotion],
        )
    },
    FunboxMetadata {
        frontend_forced_config: Some(&[
            ("punctuation", &[Bool(false)]),
            ("numbers", &[Bool(false)]),
            ("highlightMode", &[Str("letter"), Str("off")]),
        ]),
        frontend_functions: &["getWord", "rememberSettings", "getEmulatedChar"],
        ..fb(
            "arrows",
            "Play it on a pad!",
            false,
            1,
            &[IgnoresLanguage, IgnoresLayout, Nospace, NoLetters, SymmetricChars],
        )
    },
    FunboxMetadata {
        frontend_functions: &["alterText"],
        ..fb("rAnDoMcAsE", "raNdomIze ThE CApitaLizatIon Of EveRY LeTtEr.", false, 2, &[ChangesCapitalisation])
    },
    FunboxMetadata {
        frontend_functions: &["alterText"],
        ..fb("sPoNgEcAsE", "I kInDa LiKe HoW iNeFfIcIeNt QwErTy Is.", false, 2, &[ChangesCapitalisation])
    },
    FunboxMetadata {
        frontend_functions: &["alterText"],
        ..fb("capitals", "Capitalize Every Word.", false, 1, &[ChangesCapitalisation])
    },
    FunboxMetadata {
        frontend_functions: &["applyConfig", "rememberSettings"],
        ..fb("layout_mirror", "Mirror the keyboard layout", true, 3, &[ChangesLayout])
    },
    FunboxMetadata {
        frontend_functions: &["applyConfig", "rememberSettings", "handleSpace", "getResultContent"],
        ..fb(
            "layoutfluid",
            "Switch between layouts specified below proportionately to the length of the test.",
            true,
            1,
            &[ChangesLayout, NoInfiniteDuration],
        )
    },
    FunboxMetadata {
        css_modifications: &[Css::Words],
        ..fb(
            "earthquake",
            "Everybody get down! The words are shaking!",
            true,
            1,
            &[HasCssFile, NoJoiningScript, IgnoreReducedMotion],
        )
    },
    FunboxMetadata {
        css_modifications: &[Css::Body],
        ..fb("space_balls", "In a galaxy far far away.", true, 0, &[HasCssFile, IgnoreReducedMotion])
    },
    FunboxMetadata {
        frontend_functions: &["getWord"],
        ..fb("gibberish", "Anvbuefl dizzs eoos alsb?", false, 1, &[IgnoresLanguage, Unspeakable])
    },
    FunboxMetadata {
        frontend_forced_config: Some(NO_PUNCTUATION_NUMBERS),
        frontend_functions: &["getWord"],
        ..fb(
            "ascii",
            "Where was the ampersand again?. Only ASCII characters.",
            false,
            1,
            &[IgnoresLanguage, NoLetters, Unspeakable],
        )
    },
    FunboxMetadata {
        frontend_forced_config: Some(NO_PUNCTUATION_NUMBERS),
        frontend_functions: &["getWord"],
        ..fb(
            "specials",
            "!@#$%^&*. Only special characters.",
            false,
            1,
            &[IgnoresLanguage, NoLetters, Unspeakable],
        )
    },
    fb(
        "plus_zero",
        "React quickly! Only the current word is visible.",
        true,
        1,
        &[ChangesWordsVisibility, ToPush(1), NoInfiniteDuration],
    ),
    fb("plus_one", "Only one future word is visible.", true, 0, &[ChangesWordsVisibility, ToPush(2), NoInfiniteDuration]),
    fb("plus_two", "Only two future words are visible.", true, 0, &[ChangesWordsVisibility, ToPush(3), NoInfiniteDuration]),
    fb(
        "plus_three",
        "Only three future words are visible.",
        true,
        0,
        &[ChangesWordsVisibility, ToPush(4), NoInfiniteDuration],
    ),
    FunboxMetadata {
        frontend_forced_config: Some(HIGHLIGHT_LETTER_OFF),
        frontend_functions: &["rememberSettings", "handleKeydown"],
        ..fb("read_ahead_easy", "Only the current word is invisible.", true, 1, &[ChangesWordsVisibility, HasCssFile])
    },
    FunboxMetadata {
        frontend_forced_config: Some(HIGHLIGHT_LETTER_OFF),
        frontend_functions: &["rememberSettings", "handleKeydown"],
        ..fb("read_ahead", "Current and the next word are invisible!", true, 2, &[ChangesWordsVisibility, HasCssFile])
    },
    FunboxMetadata {
        frontend_forced_config: Some(HIGHLIGHT_LETTER_OFF),
        frontend_functions: &["rememberSettings", "handleKeydown"],
        ..fb(
            "read_ahead_hard",
            "Current and the next two words are invisible!",
            true,
            3,
            &[ChangesWordsVisibility, HasCssFile],
        )
    },
    FunboxMetadata {
        frontend_forced_config: Some(&[("mode", &[Str("words"), Str("quote"), Str("custom")])]),
        frontend_functions: &["applyConfig", "rememberSettings", "start", "restart"],
        ..fb(
            "memory",
            "Test your memory. Remember the words and type them blind.",
            true,
            3,
            &[ChangesWordsVisibility, NoInfiniteDuration],
        )
    },
    FunboxMetadata {
        frontend_forced_config: Some(HIGHLIGHT_LETTER_OFF),
        frontend_functions: &["rememberSettings"],
        ..fb("nospace", "Whoneedsspacesanyway?", false, 0, &[Nospace])
    },
    FunboxMetadata {
        frontend_forced_config: Some(NO_PUNCTUATION_NUMBERS),
        frontend_functions: &["pullSection"],
        ..fb("poetry", "Practice typing some beautiful prose.", false, 0, &[NoInfiniteDuration, IgnoresLanguage])
    },
    FunboxMetadata {
        frontend_forced_config: Some(NO_PUNCTUATION_NUMBERS),
        frontend_functions: &["pullSection"],
        ..fb("wikipedia", "Practice typing wikipedia sections.", false, 0, &[NoInfiniteDuration, IgnoresLanguage])
    },
    FunboxMetadata {
        frontend_functions: &["getWord"],
        ..fb("weakspot", "Focus on slow and mistyped letters.", false, 0, &[ChangesWordsFrequency])
    },
    FunboxMetadata {
        frontend_functions: &["withWords"],
        ..fb(
            "pseudolang",
            "Nonsense words that look like the current language.",
            false,
            0,
            &[Unspeakable, IgnoresLanguage],
        )
    },
    FunboxMetadata {
        alias: Some("network"),
        frontend_forced_config: Some(NO_NUMBERS),
        frontend_functions: &["getWord", "punctuateWord", "rememberSettings"],
        ..fb("IPv4", "For sysadmins.", false, 1, &[IgnoresLanguage, IgnoresLayout, NoLetters])
    },
    FunboxMetadata {
        alias: Some("network"),
        frontend_forced_config: Some(NO_NUMBERS),
        frontend_functions: &["getWord", "punctuateWord", "rememberSettings"],
        ..fb("IPv6", "For sysadmins with a long beard.", false, 1, &[IgnoresLanguage, IgnoresLayout, NoLetters])
    },
    FunboxMetadata {
        frontend_forced_config: Some(&[("numbers", &[Bool(false)]), ("punctuation", &[Bool(false)])]),
        frontend_functions: &["getWord"],
        ..fb(
            "binary",
            "01000010 01100101 01100101 01110000 00100000 01100010 01101111 01101111 01110000 00101110",
            false,
            1,
            &[IgnoresLanguage, IgnoresLayout, NoLetters],
        )
    },
    FunboxMetadata {
        frontend_forced_config: Some(NO_NUMBERS),
        frontend_functions: &["getWord", "punctuateWord", "rememberSettings"],
        ..fb(
            "hexadecimal",
            "0x38 0x20 0x74 0x69 0x6D 0x65 0x73 0x20 0x6D 0x6F 0x72 0x65 0x20 0x62 0x6F 0x6F 0x70 0x21",
            false,
            1,
            &[IgnoresLanguage, IgnoresLayout, NoLetters],
        )
    },
    FunboxMetadata {
        frontend_functions: &["getWordsFrequencyMode"],
        ..fb(
            "zipf",
            "Words are generated according to Zipf's law. (not all languages will produce Zipfy results, use with caution)",
            false,
            0,
            &[ChangesWordsFrequency],
        )
    },
    FunboxMetadata {
        frontend_functions: &["alterText"],
        ..fb(
            "morse",
            "-.../././.--./ -.../---/---/.--./-.-.--/ ",
            false,
            1,
            &[IgnoresLanguage, IgnoresLayout, NoLetters, Nospace],
        )
    },
    FunboxMetadata { css_modifications: &[Css::Body], ..fb("crt", "Go back to the 1980s", true, 0, &[NoJoiningScript]) },
    FunboxMetadata {
        frontend_functions: &["alterText"],
        css_modifications: &[Css::Words],
        ..fb(
            "backwards",
            "...sdrawkcab epyt ot yrt woN",
            true,
            3,
            &[HasCssFile, ConflictsWithSymmetricChars, WordOrderReverse, ReverseDirection],
        )
    },
    FunboxMetadata {
        frontend_functions: &["alterText"],
        ..fb("ddoouubblleedd", "TTyyppee eevveerryytthhiinngg ttwwiiccee..", true, 1, &[NoJoiningScript])
    },
    FunboxMetadata {
        frontend_functions: &["alterText"],
        ..fb("instant_messaging", "Who needs shift anyway?", false, 0, &[ChangesCapitalisation])
    },
    FunboxMetadata {
        frontend_functions: &["alterText"],
        ..fb("underscore_spaces", "Underscores_are_better.", false, 1, &[IgnoresLanguage, IgnoresLayout, Nospace])
    },
    FunboxMetadata {
        frontend_functions: &["alterText"],
        ..fb("ALL_CAPS", "WHY ARE WE SHOUTING?", false, 1, &[ChangesCapitalisation])
    },
    FunboxMetadata {
        frontend_functions: &["withWords"],
        ..fb("polyglot", "Use words from multiple languages in a single test.", false, 1, &[IgnoresLanguage])
    },
    FunboxMetadata {
        css_modifications: &[Css::Words],
        ..fb("asl", "Practice american sign language.", true, 1, &[HasCssFile, NoJoiningScript])
    },
    FunboxMetadata {
        frontend_functions: &["alterText"],
        ..fb("rot13", "Vg znl abg or frpher, ohg vg vf sha gb glcr!", true, 1, &[])
    },
    fb("no_quit", "You can't restart the test.", true, 0, &[]),
];

/// `getObject()[name]`.
pub fn get_object(name: &str) -> Option<&'static FunboxMetadata> {
    LIST.iter().find(|f| f.name == name)
}

/// `getFunboxNames()`.
pub fn get_funbox_names() -> Vec<&'static str> {
    LIST.iter().map(|f| f.name).collect()
}

/// `getList()` / `getAllFunboxes()`.
pub fn get_list() -> &'static [FunboxMetadata] {
    LIST
}

/// `getFunbox(name)`; upstream throws `Invalid funbox name: …`.
pub fn get_funbox(name: &str) -> Result<&'static FunboxMetadata, String> {
    get_object(name).ok_or_else(|| format!("Invalid funbox name: {name}"))
}

/// `funboxes.every((f) => f.canGetPb)` over the active funboxes; an unknown
/// name rules PBs out.
pub fn can_get_pb<S: AsRef<str>>(names: &[S]) -> bool {
    get_funboxes(names).is_ok_and(|fs| fs.iter().all(|f| f.can_get_pb))
}

/// `getFunbox(names)`; upstream throws if any name is unknown.
pub fn get_funboxes<S: AsRef<str>>(names: &[S]) -> Result<Vec<&'static FunboxMetadata>, String> {
    let out: Vec<_> = names.iter().map(|n| get_object(n.as_ref())).collect();
    if out.iter().any(Option::is_none) {
        // `nameOrNames.toString()`: comma-joined
        let joined = names.iter().map(|n| n.as_ref()).collect::<Vec<_>>().join(",");
        return Err(format!("One of the funboxes is invalid: {joined}"));
    }
    Ok(out.into_iter().flatten().collect())
}
