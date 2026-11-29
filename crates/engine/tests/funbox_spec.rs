//! Ports of upstream Monkeytype funbox tests:
//! - `packages/funbox/__test__/validation.spec.ts`
//! - `frontend/__tests__/test/funbox.spec.ts`
//! - `frontend/__tests__/test/funbox/funbox-validation.spec.ts`
//! - `frontend/__tests__/test/funbox/funbox.spec.ts` (skipped, see below)
//! - `frontend/__tests__/utils/generate.spec.ts` and
//!   `frontend/__tests__/utils/ip-addresses.spec.ts` (the generators behind
//!   the `getWord` funboxes), with a seeded RNG standing in for `Math.random`.
//!
//! Followed by focused unit tests for the ported word functions.

use std::cell::RefCell;

use engine::funbox::active::ActiveFunboxes;
use engine::funbox::config_validation::{can_set_config_with_current_funboxes, get_funbox_unsupported_reason};
use engine::funbox::effects::{
    body_classes, css_file, layoutfluid_handle_space, memory_timer_duration, read_ahead_handle_keydown,
    LayoutfluidEffect,
};
use engine::funbox::functions::{self, implemented_functions};
use engine::funbox::generate::{self, DdrState, SPECIALS};
use engine::funbox::list::get_funbox;
use engine::funbox::get_all_funboxes;
use engine::funbox::polyglot::{check_polyglot_languages, PolyglotError, PolyglotWordset};
use engine::funbox::pseudolang::{CharDistribution, PseudolangWordGenerator};
use engine::funbox::types::{ConfigValue, FunboxCssModification as Css, FunboxMetadata};
use engine::funbox::validation::{
    check_compatibility, check_compatibility_with, check_forced_config, GetFunboxCall, GetFunboxResult,
};
use engine::funbox::SharedRandom;
use engine::random::{Random, Seeded};
use engine::words::data::LanguageObject;
use engine::words::generator::{FunboxHooks, WordOrder};
use engine::words::wordset::{FunboxWordsFrequency, Wordset};

// ---------------------------------------------------------------------------
// packages/funbox/__test__/validation.spec.ts
// describe("validation") > describe("checkCompatibility")
// ---------------------------------------------------------------------------

/// A `vi.spyOn(List, "getFunbox")` stand-in: returns queued values in order
/// (`mockReturnValueOnce`), then `fallback` (`mockReturnValue`), and records
/// every call.
struct GetFunboxMock {
    once: Vec<Vec<Option<FunboxMetadata>>>,
    fallback: Option<Vec<Option<FunboxMetadata>>>,
    calls: RefCell<Vec<GetFunboxCall>>,
}

impl GetFunboxMock {
    fn new(once: Vec<Vec<Option<FunboxMetadata>>>, fallback: Option<Vec<Option<FunboxMetadata>>>) -> Self {
        Self { once, fallback, calls: RefCell::new(Vec::new()) }
    }

    fn call(&mut self, call: GetFunboxCall) -> GetFunboxResult {
        self.calls.borrow_mut().push(call.clone());
        if !self.once.is_empty() {
            return Ok(self.once.remove(0));
        }
        if let Some(f) = &self.fallback {
            return Ok(f.clone());
        }
        // an unmocked spy calls through to the real getFunbox
        match call {
            GetFunboxCall::Many(names) => engine::funbox::get_funboxes(&names).map(|v| v.into_iter().map(|f| Some(*f)).collect()),
            GetFunboxCall::One(name) => get_funbox(&name).map(|f| vec![Some(*f)]),
        }
    }
}

fn meta(name: &'static str) -> FunboxMetadata {
    FunboxMetadata::named(name)
}

#[test]
fn should_pass_without_funbox_names() {
    let empty: [&str; 0] = [];
    assert!(check_compatibility(&empty, None));
}

#[test]
fn should_fail_for_undefined_funbox_names() {
    let mut mock = GetFunboxMock::new(vec![vec![Some(meta("plus_one")), None]], None);
    assert!(!check_compatibility_with(&["plus_one", "plus_two"], None, &mut |c| mock.call(c)));
}

#[test]
fn should_fail_for_undefined_with_funbox_param() {
    let mut mock = GetFunboxMock::new(vec![vec![]], Some(vec![None]));
    assert!(!check_compatibility_with(&["plus_one", "plus_two"], Some("plus_three"), &mut |c| mock.call(c)));
}

#[test]
fn should_check_for_optional_with_funbox_param() {
    let mut mock = GetFunboxMock::new(
        vec![
            vec![
                Some(FunboxMetadata { css_modifications: &[Css::Body, Css::Main], ..meta("plus_one") }),
                Some(meta("plus_two")),
            ],
            vec![Some(FunboxMetadata { css_modifications: &[Css::Main, Css::TypingTest], ..meta("plus_three") })],
        ],
        None,
    );
    let result = check_compatibility_with(&["plus_one", "plus_two"], Some("plus_three"), &mut |c| mock.call(c));
    assert!(!result);
    let calls = mock.calls.borrow();
    assert_eq!(calls[0], GetFunboxCall::Many(vec!["plus_one".into(), "plus_two".into()]));
    assert_eq!(calls[1], GetFunboxCall::One("plus_three".into()));
}

#[test]
fn should_reject_two_funboxes_modifying_the_same_css_element() {
    let mut mock = GetFunboxMock::new(
        vec![vec![
            Some(FunboxMetadata { css_modifications: &[Css::Body, Css::Main], ..meta("plus_one") }),
            Some(FunboxMetadata { css_modifications: &[Css::Main, Css::TypingTest], ..meta("plus_two") }),
        ]],
        None,
    );
    assert!(!check_compatibility_with(&["plus_one", "plus_two"], None, &mut |c| mock.call(c)));
}

#[test]
fn should_allow_two_funboxes_modifying_different_css_elements() {
    let mut mock = GetFunboxMock::new(
        vec![vec![
            Some(FunboxMetadata { css_modifications: &[Css::Body, Css::Main], ..meta("plus_one") }),
            Some(FunboxMetadata { css_modifications: &[Css::Words], ..meta("plus_two") }),
        ]],
        None,
    );
    assert!(check_compatibility_with(&["plus_one", "plus_two"], None, &mut |c| mock.call(c)));
}

// describe("should validate two funboxes modifying the wordset")
fn wordset_case(first: &'static [&'static str], second: &'static [&'static str], compatible: bool) {
    let mut mock = GetFunboxMock::new(
        vec![vec![
            Some(FunboxMetadata { frontend_functions: first, ..meta("plus_one") }),
            Some(FunboxMetadata { frontend_functions: second, ..meta("plus_two") }),
        ]],
        None,
    );
    assert_eq!(check_compatibility_with(&["plus_one", "plus_two"], None, &mut |c| mock.call(c)), compatible);
}

#[test]
fn expect_with_words_and_with_words_to_be_compatible_false() {
    wordset_case(&["withWords"], &["withWords"], false);
}

#[test]
fn expect_with_words_and_get_word_to_be_compatible_false() {
    wordset_case(&["withWords"], &["getWord"], false);
}

#[test]
fn expect_get_word_and_pull_section_to_be_compatible_false() {
    wordset_case(&["getWord"], &["pullSection"], false);
}

// ---------------------------------------------------------------------------
// frontend/__tests__/test/funbox.spec.ts — describe("funbox") > describe("list")
// ---------------------------------------------------------------------------

#[test]
fn should_have_every_frontend_functions_function_defined() {
    for funbox in get_all_funboxes() {
        let mut package: Vec<&str> = funbox.frontend_functions.to_vec();
        package.sort();
        let mut implementations: Vec<&str> = implemented_functions(funbox.name).to_vec();
        implementations.sort();
        let message = if package.len() > implementations.len() {
            "missing function implementation in frontend"
        } else if implementations.len() > package.len() {
            "missing properties in frontendFunctions in the package"
        } else {
            "has mismatched functions"
        };
        assert_eq!(package, implementations, "Funbox {} {message}", funbox.name);
    }
}

// ---------------------------------------------------------------------------
// frontend/__tests__/test/funbox/funbox-validation.spec.ts
// describe("funbox-validation") > describe("canSetConfigWithCurrentFunboxes")
// ---------------------------------------------------------------------------

fn can_set(key: &str, value: &str, funbox: &str, expected: bool) {
    assert_eq!(
        can_set_config_with_current_funboxes(key, &ConfigValue::from(value), &[funbox]).unwrap(),
        expected,
        "check {funbox} with {key}={value}"
    );
}

#[test]
fn check_memory_with_mode_zen() {
    can_set("mode", "zen", "memory", false);
}
#[test]
fn check_memory_with_mode_words() {
    can_set("mode", "words", "memory", true);
}
#[test]
fn check_58008_with_mode_zen() {
    can_set("mode", "zen", "58008", false);
}
#[test]
fn check_wikipedia_with_mode_zen() {
    can_set("mode", "zen", "wikipedia", false);
}
#[test]
fn check_morse_with_mode_zen() {
    can_set("mode", "zen", "morse", false);
}
#[test]
fn check_polyglot_with_mode_zen() {
    can_set("mode", "zen", "polyglot", false);
}
#[test]
fn check_random_case_with_mode_zen() {
    can_set("mode", "zen", "rAnDoMcAsE", false);
}
#[test]
fn check_nospace_with_mode_zen() {
    can_set("mode", "zen", "nospace", false);
}
#[test]
fn check_plus_one_with_mode_zen() {
    can_set("mode", "zen", "plus_one", false);
}
#[test]
fn check_read_ahead_easy_with_mode_zen() {
    can_set("mode", "zen", "read_ahead_easy", false);
}
#[test]
fn check_tts_with_mode_zen() {
    can_set("mode", "zen", "tts", false);
}
#[test]
fn check_layout_mirror_with_mode_zen() {
    can_set("mode", "zen", "layout_mirror", false);
}
#[test]
fn check_zipf_with_mode_zen() {
    can_set("mode", "zen", "zipf", false);
}
#[test]
fn check_mirror_with_mode_zen() {
    can_set("mode", "zen", "mirror", true);
}
#[test]
fn check_space_balls_with_mode_zen() {
    can_set("mode", "zen", "space_balls", true);
}
#[test]
fn check_58008_with_mode_quote() {
    can_set("mode", "quote", "58008", false);
}
#[test]
fn check_wikipedia_with_mode_quote() {
    can_set("mode", "quote", "wikipedia", false);
}
#[test]
fn check_polyglot_with_mode_quote() {
    can_set("mode", "quote", "polyglot", false);
}
#[test]
fn check_zipf_with_mode_quote() {
    can_set("mode", "quote", "zipf", false);
}
#[test]
fn check_58008_with_mode_custom() {
    can_set("mode", "custom", "58008", false);
}
#[test]
fn check_wikipedia_with_mode_custom() {
    can_set("mode", "custom", "wikipedia", false);
}
#[test]
fn check_polyglot_with_mode_custom() {
    can_set("mode", "custom", "polyglot", false);
}
#[test]
fn check_zipf_with_mode_custom() {
    can_set("mode", "custom", "zipf", false);
}
#[test]
fn check_space_balls_with_mode_quote() {
    can_set("mode", "quote", "space_balls", true);
}

// describe("getFunboxUnsupportedReason")
const SAFARI_165: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/16.5 Safari/605.1.15";
const SAFARI_17: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15";
const CHROME: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

#[test]
fn blocks_crt_on_safari_16_5_or_earlier() {
    assert!(get_funbox_unsupported_reason("crt", SAFARI_165).is_some());
}
#[test]
fn allows_crt_on_safari_17_user_agent() {
    assert!(get_funbox_unsupported_reason("crt", SAFARI_17).is_none());
}
#[test]
fn allows_crt_on_chrome_user_agent() {
    assert!(get_funbox_unsupported_reason("crt", CHROME).is_none());
}
#[test]
fn allows_other_funboxes_on_safari_16_5() {
    assert!(get_funbox_unsupported_reason("nausea", SAFARI_165).is_none());
}

// ---------------------------------------------------------------------------
// frontend/__tests__/test/funbox/funbox.spec.ts — describe("funbox")
// ---------------------------------------------------------------------------

// SKIPPED: "keeps the test's funboxes while the test page is shown" — tests a
// Solid reactive effect on the router's visible page clearing the
// `states/test` signals (applied funboxes, words-wrapper visibility, memory
// timer). That UI state and page router are not part of the engine.

// SKIPPED: "clears the test's funboxes once another page is shown" — same
// reason as above.

// ---------------------------------------------------------------------------
// frontend/__tests__/utils/generate.spec.ts
// ---------------------------------------------------------------------------

#[test]
fn should_generate_a_random_hexadecimal_string() {
    let mut rng = Seeded::new(1);
    let hex = generate::get_hexadecimal(&mut rng);
    assert_eq!(hex.len() % 2, 0, "The length of the hexadecimal string should be even.");
    assert!(hex.len() >= 2);
    assert!(hex.len() <= 16);
    assert!(!hex.is_empty() && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
}

#[test]
fn should_generate_valid_special_character_strings() {
    let mut rng = Seeded::new(2);
    let mut found_comma = false;
    let mut found_period = false;
    for _ in 0..1000 {
        let specials = generate::get_specials(&mut rng);
        let len = specials.encode_utf16().count();
        assert!(len >= 1);
        assert!(len <= 7);
        for c in specials.chars() {
            let s = c.to_string();
            assert!(SPECIALS.contains(&s.as_str()), "{s}");
            if c == ',' {
                found_comma = true;
            }
            if c == '.' {
                found_period = true;
            }
        }
    }
    assert!(found_comma);
    assert!(found_period);
}

// ---------------------------------------------------------------------------
// frontend/__tests__/utils/ip-addresses.spec.ts — describe("IP Addresses")
// ---------------------------------------------------------------------------

const IP_GENERATE_COUNT: usize = 50;

#[test]
fn should_compress_ipv6_according_to_the_official_rules() {
    let raw = [
        "0000:0000:0000:0000:0001:0000:0000:0000",
        "b70b:ad23:3d4b:23a9:8000:0000:0000:0000",
        "ad69:0005:02a4:a8a9:5dae:55f4:d87a:0000",
        "0000:0000:0000:0001:0002:0000:0000:0000",
        "0000:0000:0000:0000:0000:0000:0000:0000",
        "2001:db8:0:0:0:0:2:1",
        "2001:db8:0000:1:1:1:1:1",
        "9ffd:7895:b4ae:36f6:b50a:8300:0000:0000/88",
    ];
    let compressed = [
        "::1:0:0:0",
        "b70b:ad23:3d4b:23a9:8000::",
        "ad69:5:2a4:a8a9:5dae:55f4:d87a:0",
        "::1:2:0:0:0",
        "::",
        "2001:db8::2:1",
        "2001:db8:0:1:1:1:1:1",
        "9ffd:7895:b4ae:36f6:b50a:8300::/88",
    ];
    for (r, c) in raw.iter().zip(compressed) {
        assert_eq!(generate::compress_ipv6(r), c);
    }
}

#[test]
fn should_generate_valid_ipv4_addresses() {
    let mut rng = Seeded::new(3);
    for _ in 0..IP_GENERATE_COUNT {
        let ip = generate::get_random_ipv4_address(&mut rng);
        let parts: Vec<&str> = ip.split('.').collect();
        assert_eq!(parts.len(), 4);
        for part in parts {
            let num: f64 = part.parse().unwrap();
            assert!(num >= 0.0);
            assert!(num <= 255.0);
            assert_eq!(num.fract(), 0.0);
        }
    }
}

#[test]
fn should_generate_valid_ipv6_addresses() {
    let mut rng = Seeded::new(4);
    for _ in 0..IP_GENERATE_COUNT {
        let ip = generate::get_random_ipv6_address(&mut rng);
        let parts: Vec<&str> = ip.split(':').collect();
        assert_eq!(parts.len(), 8);
        for part in parts {
            assert!(!part.is_empty());
            assert!(part.len() <= 4);
            let num = u32::from_str_radix(part, 16).unwrap();
            assert!(num <= 0xffff);
        }
    }
}

#[test]
fn should_convert_an_ipv4_address_to_cidr_notation() {
    let mut rng = Seeded::new(5);
    let cidr = generate::address_to_cidr("192.168.1.1", &mut rng);
    let parts: Vec<&str> = cidr.split('/').collect();
    assert_eq!(parts.len(), 2, "There should only be one '/' in the ip addresss");
    let mask: f64 = parts[1].parse().unwrap();
    assert!(mask >= 0.0);
    assert!(mask <= 32.0);
}

#[test]
fn should_convert_an_ipv6_address_to_cidr_notation() {
    let mut rng = Seeded::new(6);
    let cidr = generate::address_to_cidr("b70b:ad23:3d4b:23a9:8000:0000:0000:0000", &mut rng);
    let parts: Vec<&str> = cidr.split('/').collect();
    assert_eq!(parts.len(), 2, "There should only be one '/' in the ip addresss");
    let mask: f64 = parts[1].parse().unwrap();
    assert!(mask >= 1.0);
    assert!(mask <= 128.0);
}

// ===========================================================================
// Own unit tests
// ===========================================================================

/// An RNG replaying a fixed sequence (panics when exhausted).
fn seq(values: &[f64]) -> impl FnMut() -> f64 {
    let mut v = values.to_vec();
    v.reverse();
    move || v.pop().expect("rng sequence exhausted")
}

fn konst(x: f64) -> impl FnMut() -> f64 {
    move || x
}

// ---- metadata / list ----

#[test]
fn list_has_every_funbox_in_upstream_order() {
    let names = engine::funbox::get_funbox_names();
    assert_eq!(names.len(), 48);
    assert_eq!(names[0], "58008");
    assert_eq!(names[1], "mirror");
    assert_eq!(*names.last().unwrap(), "no_quit");
    let f = get_funbox("58008").unwrap();
    assert_eq!(f.alias, Some("numbers"));
    assert!(!f.can_get_pb);
    assert_eq!(get_funbox("plus_one").unwrap().properties[1].as_str(), "toPush:2");
    assert_eq!(get_funbox("nope").unwrap_err(), "Invalid funbox name: nope");
    assert_eq!(
        engine::funbox::get_funboxes(&["plus_one", "nope"]).unwrap_err(),
        "One of the funboxes is invalid: plus_one,nope"
    );
}

#[test]
fn real_compatibility_rules() {
    assert!(check_compatibility(&["plus_one"], Some("rAnDoMcAsE")));
    // two toPush
    assert!(!check_compatibility(&["plus_one"], Some("plus_two")));
    // nospace + toPush
    assert!(!check_compatibility(&["nospace"], Some("plus_one")));
    // two capitalisation changers
    assert!(!check_compatibility(&["capitals"], Some("ALL_CAPS")));
    // noLetters + changesCapitalisation
    assert!(!check_compatibility(&["58008"], Some("capitals")));
    // changesLayout + ignoresLayout
    assert!(!check_compatibility(&["layoutfluid"], Some("IPv4")));
    // symmetric chars conflict
    assert!(!check_compatibility(&["arrows"], Some("backwards")));
    // css elements: mirror + upside_down both modify "main"
    assert!(!check_compatibility(&["mirror"], Some("upside_down")));
    // unknown name
    assert!(!check_compatibility(&["plus_one"], Some("nope")));
    // forced config conflict: memory (mode) is fine with nospace (highlightMode)
    assert!(check_compatibility(&["memory"], Some("nospace")));
}

#[test]
fn forced_config_checks() {
    let mem = get_funbox("memory").unwrap();
    let r = check_forced_config("mode", &ConfigValue::from("time"), &[mem]).unwrap();
    assert!(!r.result);
    assert_eq!(
        r.forced_configs.unwrap(),
        vec![ConfigValue::from("words"), ConfigValue::from("quote"), ConfigValue::from("custom")]
    );
    let r = check_forced_config("time", &ConfigValue::Number(0.0), &[mem]).unwrap();
    assert_eq!(r.forced_configs, Some(vec![ConfigValue::Number(15.0)]));
    let r = check_forced_config("words", &ConfigValue::Number(0.0), &[mem]).unwrap();
    assert_eq!(r.forced_configs, Some(vec![ConfigValue::Number(10.0)]));
    let ascii = get_funbox("ascii").unwrap();
    let arrows = get_funbox("arrows").unwrap();
    let r = check_forced_config("punctuation", &ConfigValue::Bool(false), &[ascii, arrows]).unwrap();
    assert!(r.result);
    assert!(check_forced_config("language", &ConfigValue::from("x"), &[ascii]).unwrap().result);
}

// ---- alterText ----

#[test]
fn alter_text_functions() {
    assert_eq!(functions::sponge_case("hello"), "hElLo");
    assert_eq!(functions::rot13("Hello, World!"), "Uryyb, Jbeyq!");
    assert_eq!(functions::rot13("\u{212A}"), "X"); // Kelvin sign lowercases to k
    assert_eq!(functions::backwards("abc"), "cba");
    assert_eq!(functions::capitals("hello world"), "Hello World");
    assert_eq!(functions::ddoouubblleedd("ab\n"), "aabb\n");
    assert_eq!(functions::instant_messaging("It's."), "its\n");
    assert_eq!(functions::instant_messaging("(Hey)!"), "hey\n");
    assert_eq!(functions::morse("Hé"), concat!("..../", "./"));
    assert_eq!(functions::morse("a b"), ".-/-.../");
    assert_eq!(functions::underscore_spaces("a", 0, 2), "a_");
    assert_eq!(functions::underscore_spaces("a", 1, 2), "a");
    assert_eq!(functions::all_caps("straße"), "STRASSE");
}

#[test]
fn random_case_draws_once_per_code_point() {
    assert_eq!(functions::random_case("abc", &mut seq(&[0.1, 0.9, 0.2])), "AbC");
    assert_eq!(functions::random_case("ABC", &mut konst(0.7)), "abc");
}

// ---- punctuateWord ----

#[test]
fn punctuate_58008_replaces_digits() {
    let mut rng = seq(&[0.1, 0.0, 0.1, 0.99, 0.0]);
    assert_eq!(functions::punctuate_58008("12345", &mut rng), "1.3/5");
    // short words are untouched and draw nothing
    assert_eq!(functions::punctuate_58008("123", &mut seq(&[])), "123");
}

#[test]
fn punctuate_ip_and_hex() {
    assert_eq!(functions::punctuate_hexadecimal("ff"), "0xff");
    // 0.0 < 0.25 → CIDR with mask randomIntFromRange(8, 32) = 8
    assert_eq!(functions::punctuate_ipv4("192.168.1.1", &mut konst(0.0)), "192.0.0.0/8");
    assert_eq!(functions::punctuate_ipv4("192.168.1.1", &mut konst(0.5)), "192.168.1.1");
    assert_eq!(
        functions::punctuate_ipv6("2001:0db8:0000:0000:0000:ff00:0042:8329", &mut konst(0.5)),
        "2001:db8::ff00:42:8329"
    );
    // mask 16*4 = 64 keeps the first four groups
    assert_eq!(
        functions::punctuate_ipv6("2001:0db8:0001:0002:0003:ff00:0042:8329", &mut konst(0.0)),
        "2001:db8:1:2::/64"
    );
}

// ---- getWord sources ----

#[test]
fn get_word_sources() {
    assert_eq!(generate::get_binary(&mut konst(0.5)), "10000000");
    assert_eq!(generate::get_binary(&mut konst(0.0)), "00000000");
    assert_eq!(generate::get_hexadecimal(&mut konst(0.0)), "00");
    assert_eq!(generate::get_hexadecimal(&mut seq(&[0.99, 0.999, 0.0, 0.5, 0.06])), "ff00800f");
    assert_eq!(generate::get_gibberish(&mut konst(0.0)), "a");
    assert_eq!(generate::get_gibberish(&mut seq(&[0.2, 0.99, 0.0])), "za");
    assert_eq!(generate::get_ascii(&mut konst(0.0)), "!");
    assert_eq!(generate::get_specials(&mut konst(0.0)), "`");
    assert_eq!(generate::get_random_ipv4_address(&mut konst(0.9999999)), "255.255.255.255");
    assert_eq!(
        generate::get_random_ipv6_address(&mut konst(0.0)),
        "0000:0000:0000:0000:0000:0000:0000:0000"
    );
}

#[test]
fn get_word_58008_converts_digits_by_language() {
    // getNumbers(7): length 1, then first digit randomIntFromRange(1, 9)
    assert_eq!(functions::get_word_58008("english", &mut konst(0.0)), "1");
    assert_eq!(functions::get_word_58008("kurdish_central", &mut konst(0.0)), "١");
    assert_eq!(functions::get_word_58008("nepali", &mut konst(0.0)), "१");
}

#[test]
fn ddr_first_measure_starts_with_override() {
    let mut ddr = DdrState::default();
    // step 1 (override): randomStep, stepValue, footTrack = round(0.9) → right (3)
    let mut rng = seq(&[0.0, 0.0, 0.9, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let word = ddr.chart2_word(true, &mut rng);
    assert_eq!(word.chars().count(), 4);
    assert!(word.starts_with('→'));
    let mut rng = Seeded::new(11);
    for i in 0..50 {
        let w = ddr.chart2_word(i == 0, &mut rng);
        assert_eq!(w.chars().count(), 4);
        assert!(w.chars().all(|c| "←↓↑→".contains(c)), "{w}");
    }
}

#[test]
fn emulated_chars() {
    assert_eq!(functions::get_emulated_char("arrows", "ArrowLeft"), Some("←"));
    assert_eq!(functions::get_emulated_char("arrows", "k"), Some("↓"));
    assert_eq!(functions::get_emulated_char("arrows", "x"), None);
    assert_eq!(functions::get_emulated_char("58008", "Enter"), Some(" "));
    assert_eq!(functions::get_emulated_char("58008", "a"), None);
}

// ---- pseudolang / polyglot ----

#[test]
fn char_distribution_uses_js_object_key_order() {
    let mut d = CharDistribution::default();
    for c in ["b", "1", "a", "0", "1"] {
        d.add_char(c);
    }
    let keys: Vec<&str> = d.entries().iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["0", "1", "b", "a"]);
    assert_eq!(d.count, 5);
    // index 0 → "0"; index 4 → "a"
    assert_eq!(d.random_char(&mut konst(0.0)), "0");
    assert_eq!(d.random_char(&mut konst(0.99)), "a");
}

#[test]
fn pseudolang_single_word_reproduces_it() {
    let g = PseudolangWordGenerator::new(vec!["abc".into()]);
    let mut rng = Seeded::new(1);
    assert_eq!(g.random_word(&mut rng).as_deref(), Some("abc"));
    let g = PseudolangWordGenerator::new(vec!["ab".into(), "ac".into()]);
    for _ in 0..20 {
        let w = g.random_word(&mut rng).unwrap();
        assert!(w == "ab" || w == "ac", "{w}");
    }
    assert_eq!(PseudolangWordGenerator::new(vec![]).random_word(&mut rng), None);
}

fn lang(name: &str, words: &[&str], rtl: bool) -> LanguageObject {
    LanguageObject {
        name: name.into(),
        right_to_left: rtl,
        no_lazy_mode: false,
        joining_script: name == "arabic",
        ordered_by_frequency: false,
        words: words.iter().map(|s| s.to_string()).collect(),
        additional_accents: None,
        bcp47: None,
        preferred_font: None,
        original_punctuation: false,
    }
}

#[test]
fn polyglot_wordset_maps_words_to_languages() {
    let langs = [lang("english", &["a", "the"], false), lang("spanish", &["a", "el"], false)];
    let pw = PolyglotWordset::new(&langs, &mut Seeded::new(3));
    let mut sorted = pw.words.clone();
    sorted.sort();
    assert_eq!(sorted, ["a", "el", "the"]);
    assert_eq!(pw.words_with_language["a"], "spanish");
    assert_eq!(pw.words_with_language["the"], "english");
    assert!(!pw.any_joining_script());
}

#[test]
fn polyglot_language_checks() {
    let en = lang("english", &["a"], false);
    let es = lang("spanish", &["b"], false);
    let ar = lang("arabic", &["c"], true);
    let cfg = vec!["english".to_string(), "spanish".to_string()];
    assert!(matches!(check_polyglot_languages(&[], &cfg, false), Err(PolyglotError::NoValidLanguages { .. })));
    assert_eq!(
        check_polyglot_languages(std::slice::from_ref(&en), &cfg, false),
        Err(PolyglotError::SingleLanguage {
            language: "english".into(),
            notice: "Disabled polyglot funbox because only one valid language was found. Check your polyglot languages config (english, spanish).".into()
        })
    );
    assert!(matches!(
        check_polyglot_languages(&[en.clone(), es.clone()], &cfg, true),
        Err(PolyglotError::DirectionConflict { ref fallback_language, .. }) if fallback_language == "english"
    ));
    assert_eq!(check_polyglot_languages(&[en, ar], &cfg, false), Ok(()));
}

// ---- ActiveFunboxes ----

fn active(names: &[&str]) -> ActiveFunboxes {
    ActiveFunboxes::new(names, "english", Box::new(Seeded::new(1))).unwrap()
}

#[test]
fn active_funboxes_rejects_incompatible_sets() {
    let err = ActiveFunboxes::new(&["plus_one", "plus_two"], "english", Box::new(Seeded::new(1))).err().unwrap();
    assert_eq!(err, "Failed to activate funbox: funboxes plus one, plus two are not compatible");
}

#[test]
fn active_funboxes_properties() {
    let none = active(&[]);
    assert_eq!(none.to_push(), None);
    assert_eq!(none.word_order(), WordOrder::Normal);
    assert!(!none.has_nospace());
    assert!(!none.has_get_word());

    let fb = active(&["plus_one", "backwards"]);
    assert_eq!(fb.to_push().as_deref(), Some("toPush:2"));
    assert_eq!(fb.word_order(), WordOrder::Reverse);

    assert!(active(&["nospace"]).has_nospace());
    assert!(active(&["morse"]).has_nospace());
    assert_eq!(active(&["zipf"]).words_frequency_mode(), Some(FunboxWordsFrequency::Zipf));
    assert!(active(&["wikipedia"]).has_pull_section());
    assert_eq!(active(&["poetry"]).pull_section_funbox_name().as_deref(), Some("poetry"));
    assert!(active(&["gibberish"]).has_get_word());
    assert_eq!(active(&["arrows"]).get_emulated_char("w"), Some("↑"));
    assert_eq!(
        active(&["layoutfluid"]).get_result_content(&["qwerty".into(), "dvorak".into()]).as_deref(),
        Some("qwerty dvorak")
    );
}

#[test]
fn active_funboxes_alter_text_in_config_order() {
    let mut fb = active(&["ALL_CAPS", "backwards", "underscore_spaces"]);
    assert_eq!(fb.alter_text("hello".into(), 0, 3), "OLLEH_");
    assert_eq!(fb.alter_text("hello".into(), 2, 3), "OLLEH");
}

#[test]
fn active_funboxes_get_word() {
    let ws = Wordset::new(vec!["x".into()]);
    let mut fb = active(&["binary"]);
    assert_eq!(fb.get_word(&ws, 0, &mut konst(0.5)).as_deref(), Some("10000000"));
    let mut fb = active(&["58008"]);
    fb.language = "nepali".into();
    assert_eq!(fb.get_word(&ws, 0, &mut konst(0.0)).as_deref(), Some("१"));
    // weakspot without a provider leaves the word alone
    let mut fb = active(&["weakspot"]);
    assert_eq!(fb.get_word(&ws, 0, &mut konst(0.0)), None);
    fb.set_weak_spot_provider(Box::new(|ws: &Wordset, _rng: &mut dyn Random| ws.words[0].clone()));
    assert_eq!(fb.get_word(&ws, 0, &mut konst(0.0)).as_deref(), Some("x"));
    // no getWord funbox
    assert_eq!(active(&["capitals"]).get_word(&ws, 0, &mut konst(0.0)), None);
}

#[test]
fn active_funboxes_pull_section_uses_provider() {
    let mut fb = active(&["wikipedia"]);
    assert_eq!(fb.pull_section(""), None);
    fb.set_section_provider(Box::new(|name: &str, lang: &str| Some(vec![name.to_string(), lang.to_string()])));
    assert_eq!(fb.pull_section(""), Some(vec!["wikipedia".to_string(), "english".to_string()]));
    assert_eq!(fb.pull_section("french"), Some(vec!["wikipedia".to_string(), "french".to_string()]));
}

#[test]
fn active_funboxes_punctuate_with_shared_rng() {
    let shared = SharedRandom::new(Box::new(seq(&[0.1, 0.5])));
    let mut fb = ActiveFunboxes::new(&["IPv4"], "english", Box::new(shared.clone())).unwrap();
    // 0.1 < 0.25 → CIDR, mask = floor(0.5 * 25 + 8) = 20
    assert_eq!(fb.punctuate_word("10.20.30.40").as_deref(), Some("10.20.16.0/20"));
    assert_eq!(active(&["hexadecimal"]).punctuate_word("ab").as_deref(), Some("0xab"));
    assert_eq!(active(&["capitals"]).punctuate_word("ab"), None);
}

#[test]
fn active_funboxes_with_words() {
    let words: Vec<String> = vec!["ab".into(), "ac".into()];
    let mut fb = active(&["pseudolang"]);
    let ws = fb.with_words(&words).unwrap();
    assert_eq!(ws.words, words);
    assert!(fb.pseudolang().is_some());
    assert!(!fb.is_polyglot());
    // the wordset is the generator: invented words, and an infinite length
    assert_eq!(ws.len(), usize::MAX);
    let mut rng = Seeded::new(3);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..50 {
        seen.insert(ws.random_word(engine::words::wordset::FunboxWordsFrequency::Zipf, &mut rng).unwrap());
    }
    assert!(seen.iter().all(|w| w == "ab" || w == "ac"), "{seen:?}");

    let mut fb = active(&["polyglot"]);
    assert_eq!(fb.with_words(&words), None);
    fb.set_polyglot_languages(vec![lang("english", &["the"], false), lang("arabic", &["في"], true)]);
    let ws = fb.with_words(&words).unwrap();
    assert_eq!(ws.len(), 2);
    assert!(fb.is_polyglot());
    assert_eq!(fb.polyglot_any_joining_script(), Some(true));
    let w = fb.polyglot_word_language("في").unwrap();
    assert_eq!(w.language, "arabic");
    assert_eq!(w.properties, Some((false, None)));
    assert_eq!(fb.polyglot_word_language("nope"), None);

    assert_eq!(active(&["capitals"]).with_words(&words), None);
}

// ---- effects ----

#[test]
fn body_classes_and_css() {
    assert_eq!(
        body_classes(&["round_round_baby", "plus_one"], &["crt".to_string()], false),
        ["fb-round-round-baby", "fb-plus-one", "ignore-reduced-motion", "crtmode"]
    );
    assert_eq!(body_classes(&["plus_one"], &["crt".to_string()], true), ["fb-plus-one"]);
    assert_eq!(css_file("mirror").as_deref(), Some("funbox/mirror.css"));
    assert_eq!(css_file("crt"), None);
}

#[test]
fn layoutfluid_space_handling() {
    use LayoutfluidEffect::*;
    let layouts: Vec<String> = vec!["qwerty".into(), "dvorak_prog".into()];
    assert!(layoutfluid_handle_space(true, &layouts, 20, 0).is_empty());
    // 10 words per layout; after word index 6 → mod 3
    assert_eq!(
        layoutfluid_handle_space(false, &layouts, 20, 6),
        [TimerText("Dvorak prog in: 3 words".into()), TimerVisible(true)]
    );
    assert_eq!(
        layoutfluid_handle_space(false, &layouts, 20, 8),
        [TimerText("Dvorak prog starting next word".into()), TimerVisible(true)]
    );
    assert_eq!(
        layoutfluid_handle_space(false, &layouts, 20, 9),
        [TimerVisible(false), SetLayout("dvorak_prog".into()), TimerVisible(false)]
    );
    assert_eq!(layoutfluid_handle_space(false, &layouts, 20, 19), [TimerVisible(false)]);
}

#[test]
fn read_ahead_keydown() {
    // wrong char then backspace → disabled
    assert_eq!(read_ahead_handle_keydown("Backspace", "hx", Some("hello"), "", Some(""), false), Some(true));
    // correct char → nothing
    assert_eq!(read_ahead_handle_keydown("Backspace", "he", Some("hello"), "", Some(""), false), None);
    // empty input, previous word fully correct → nothing
    assert_eq!(read_ahead_handle_keydown("Backspace", "", Some("hello"), "a ", Some("a "), false), None);
    // space re-enables
    assert_eq!(read_ahead_handle_keydown(" ", "hello", Some("hello"), "", Some(""), false), Some(false));
    // no current word
    assert_eq!(read_ahead_handle_keydown(" ", "", None, "", None, false), None);
}

#[test]
fn memory_timer() {
    assert_eq!(memory_timer_duration(25), 48.0); // 25^1.2 = 47.59
    assert_eq!(memory_timer_duration(0), 0.0);
}

#[test]
fn compatibility_of_every_single_funbox() {
    for f in get_all_funboxes() {
        assert!(check_compatibility(&[f.name], None), "{}", f.name);
    }
}

// ---- generator integration ----

fn generate_with(names: &[&str], seed: u32) -> Vec<String> {
    use engine::events::types::Mode;
    use engine::words::data::{CustomTextSettings, QuotesController};
    use engine::words::generator::{GenConfig, GenContext, GenState, WordGenerator};
    let cfg = GenConfig {
        mode: Mode::Words,
        words: 10,
        time: 30,
        language: "english".into(),
        punctuation: false,
        numbers: false,
        lazy_mode: false,
        british_english: false,
        show_all_lines: false,
        quote_length: vec![1],
    };
    let shared = SharedRandom::new(Box::new(Seeded::new(seed)));
    let mut fb = ActiveFunboxes::new(names, "english", Box::new(shared.clone())).unwrap();
    let mut rng = shared;
    let mut custom = CustomTextSettings::default();
    let mut quotes = QuotesController::default();
    let state = GenState::default();
    let mut ctx = GenContext {
        config: &cfg,
        custom_text: &mut custom,
        quotes: &mut quotes,
        state: &state,
        funbox: &mut fb,
        rng: &mut rng,
    };
    let mut language = lang("english", &["the", "be", "of", "and", "a", "to", "in", "he"], false);
    WordGenerator::new().generate_words(&mut ctx, &mut language).unwrap().words
}

#[test]
fn generator_uses_get_word_and_alter_text() {
    let words = generate_with(&["binary"], 1);
    assert_eq!(words.len(), 10);
    assert!(words.iter().all(|w| w.len() == 9 && w.trim_end().chars().all(|c| c == '0' || c == '1')), "{words:?}");

    let words = generate_with(&["ALL_CAPS"], 2);
    assert!(words.iter().all(|w| w.trim_end() == w.trim_end().to_uppercase()), "{words:?}");

    // plus_one limits generation to 2 words
    assert_eq!(generate_with(&["plus_one"], 3).len(), 2);

    // same seed, same output (one shared random stream)
    assert_eq!(generate_with(&["rAnDoMcAsE"], 4), generate_with(&["rAnDoMcAsE"], 4));
}

#[test]
fn activate_forces_configs_and_applies_funbox_settings() {
    use engine::config::{Config, HighlightMode, KeymapMode};
    use engine::funbox::effects::{activate_config, ActivateFailure};
    // read_ahead forces highlight mode to letter or off: the first of them
    let mut c = Config { funbox: vec!["read_ahead".into()], highlight_mode: HighlightMode::Word, ..Config::default() };
    assert_eq!(activate_config(&mut c, false), Ok(()));
    assert_eq!(c.highlight_mode, HighlightMode::Letter);
    // layoutfluid's applyConfig: the first layout, and the keymap turns on
    let mut c = Config { funbox: vec!["layoutfluid".into()], keymap_mode: KeymapMode::Off, ..Config::default() };
    c.custom_layoutfluid = vec!["dvorak".into(), "colemak".into()];
    assert_eq!(activate_config(&mut c, false), Ok(()));
    assert_eq!((c.layout.as_str(), c.keymap_layout.as_str(), c.keymap_mode), ("dvorak", "dvorak", KeymapMode::Static));
    // a joining script language turns noJoiningScript funboxes off
    let names: Vec<&str> = engine::funbox::list::get_funbox_names().into_iter().filter(|n| {
        get_funbox(n).is_ok_and(|f| f.has_property(engine::funbox::types::FunboxProperty::NoJoiningScript))
    }).collect();
    if let Some(name) = names.first() {
        let mut c = Config { funbox: vec![name.to_string()], ..Config::default() };
        assert_eq!(activate_config(&mut c, true), Err(ActivateFailure::Notice("Current language does not support this funbox mode".into())));
    }
}

#[test]
fn layoutfluid_timer_counts_down_and_switches() {
    use engine::funbox::effects::layoutfluid_timer;
    let layouts: Vec<String> = vec!["qwerty".into(), "dvorak".into(), "colemak".into()];
    // 30s over 3 layouts: switches at 10 and 20
    assert!(layoutfluid_timer(true, 5, 30, &layouts, "qwerty").is_empty());
    assert_eq!(
        layoutfluid_timer(true, 7, 30, &layouts, "qwerty"),
        [LayoutfluidEffect::TimerText("Dvorak in: 3s".into()), LayoutfluidEffect::TimerVisible(true)]
    );
    assert_eq!(
        layoutfluid_timer(true, 10, 30, &layouts, "qwerty"),
        [LayoutfluidEffect::TimerVisible(false), LayoutfluidEffect::SetLayout("dvorak".into())]
    );
    // nothing outside time mode
    assert!(layoutfluid_timer(false, 10, 30, &layouts, "qwerty").is_empty());
}
