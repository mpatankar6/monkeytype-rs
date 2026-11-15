//! Port of `packages/funbox/src/validation.ts`.

use super::list::{get_funbox, get_funboxes};
use super::types::{ConfigValue, ForcedValue, FunboxMetadata, FunboxProperty};

/// `intersect(a, b, removeDuplicates)` from `@monkeytype/util/arrays`.
pub fn intersect<T: Clone + PartialEq>(a: &[T], b: &[T], remove_duplicates: bool) -> Vec<T> {
    let (a, b) = if b.len() > a.len() { (b, a) } else { (a, b) };
    let filtered: Vec<T> = a.iter().filter(|e| b.contains(e)).cloned().collect();
    if !remove_duplicates {
        return filtered;
    }
    let mut out: Vec<T> = Vec::new();
    for e in filtered {
        if !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

/// Result of [`check_forced_config`].
#[derive(Debug, Clone, PartialEq)]
pub struct ForcedConfigCheck {
    pub result: bool,
    pub forced_configs: Option<Vec<ConfigValue>>,
}

/// `checkForcedConfig`. `Err` is upstream's thrown
/// `"No intersection of forced configs"`.
pub fn check_forced_config(
    key: &str,
    value: &ConfigValue,
    funboxes: &[&FunboxMetadata],
) -> Result<ForcedConfigCheck, String> {
    let ok = ForcedConfigCheck { result: true, forced_configs: None };
    if funboxes.is_empty() {
        return Ok(ok);
    }

    if key == "words" || key == "time" {
        if *value == ConfigValue::Number(0.0) {
            let any = funboxes.iter().any(|f| f.has_property(FunboxProperty::NoInfiniteDuration));
            if any {
                return Ok(ForcedConfigCheck {
                    result: false,
                    forced_configs: Some(vec![ConfigValue::Number(if key == "words" { 10.0 } else { 15.0 })]),
                });
            }
        }
        return Ok(ok);
    }

    // collect all forced configs, intersecting per key
    let mut forced: Vec<(&str, Vec<ForcedValue>)> = Vec::new();
    for fb in funboxes {
        let Some(cfg) = fb.frontend_forced_config else { continue };
        for (forced_key, values) in cfg {
            match forced.iter_mut().find(|(k, _)| k == forced_key) {
                None => forced.push((forced_key, values.to_vec())),
                Some((_, existing)) => *existing = intersect(existing, values, true),
            }
        }
    }

    match forced.iter().find(|(k, _)| *k == key) {
        None => Ok(ok),
        Some((_, values)) => {
            if values.is_empty() {
                return Err("No intersection of forced configs".into());
            }
            let values: Vec<ConfigValue> = values.iter().map(|v| v.to_config_value()).collect();
            Ok(ForcedConfigCheck { result: values.contains(value), forced_configs: Some(values) })
        }
    }
}

/// The argument upstream's `getFunbox` was called with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetFunboxCall {
    Many(Vec<String>),
    One(String),
}

/// What `getFunbox` returned: a list that may contain `undefined` (only
/// possible when mocked), or a thrown error.
pub type GetFunboxResult = Result<Vec<Option<FunboxMetadata>>, String>;

fn real_get_funbox(call: GetFunboxCall) -> GetFunboxResult {
    match call {
        GetFunboxCall::Many(names) => get_funboxes(&names).map(|v| v.into_iter().map(|f| Some(*f)).collect()),
        GetFunboxCall::One(name) => get_funbox(&name).map(|f| vec![Some(*f)]),
    }
}

/// `checkCompatibility(funboxNames, withFunbox)`.
pub fn check_compatibility<S: AsRef<str>>(funbox_names: &[S], with_funbox: Option<&str>) -> bool {
    check_compatibility_with(funbox_names, with_funbox, &mut real_get_funbox)
}

/// [`check_compatibility`] with an injectable `getFunbox` (upstream tests
/// spy on and mock it).
pub fn check_compatibility_with<S: AsRef<str>>(
    funbox_names: &[S],
    with_funbox: Option<&str>,
    get_funbox: &mut dyn FnMut(GetFunboxCall) -> GetFunboxResult,
) -> bool {
    if funbox_names.is_empty() {
        return true;
    }

    let names: Vec<String> = funbox_names.iter().map(|s| s.as_ref().to_string()).collect();
    let mut to_check = match get_funbox(GetFunboxCall::Many(names)) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if let Some(with) = with_funbox {
        match get_funbox(GetFunboxCall::One(with.to_string())) {
            Ok(v) => to_check.extend(v),
            Err(_) => return false,
        }
    }

    if to_check.iter().any(Option::is_none) {
        return false;
    }
    let fbs: Vec<FunboxMetadata> = to_check.into_iter().flatten().collect();
    compatible(&fbs)
}

fn compatible(fbs: &[FunboxMetadata]) -> bool {
    let count = |pred: &dyn Fn(&FunboxMetadata) -> bool| fbs.iter().filter(|f| pred(f)).count();
    let prop = |name: &'static str| move |f: &FunboxMetadata| f.properties.iter().any(|p| p.as_str() == name);
    let prop_prefix =
        |prefix: &'static str| move |f: &FunboxMetadata| f.properties.iter().any(|p| p.as_str().starts_with(prefix));
    let func = |name: &'static str| move |f: &FunboxMetadata| f.has_function(name);

    let one_word_modifier_max =
        count(&|f| f.has_function("getWord") || f.has_function("pullSection") || f.has_function("withWords")) <= 1;
    let one_word_order_max = count(&prop_prefix("wordOrder")) <= 1;
    let layout_usability =
        count(&prop("changesLayout")) == 0 || count(&|f| prop("ignoresLayout")(f) || prop("usesLayout")(f)) == 0;
    let one_nospace_or_to_push_max = count(&|f| {
        f.properties.iter().any(|p| {
            let s = p.as_str();
            s == "nospace" || s.starts_with("toPush")
        })
    }) <= 1;
    let one_changes_words_visibility_max = count(&prop("changesWordsVisibility")) <= 1;
    let one_frequency_changes_max = count(&prop("changesWordsFrequency")) <= 1;
    let no_frequency_changes_conflicts =
        count(&prop("changesWordsFrequency")) == 0 || count(&prop("ignoresLanguage")) == 0;
    let capitalisation_change_posibility =
        count(&prop("noLetters")) == 0 || count(&prop("changesCapitalisation")) == 0;
    let no_conflicts_with_symmetric_chars =
        count(&prop("conflictsWithSymmetricChars")) == 0 || count(&prop("symmetricChars")) == 0;
    let speaks = count(&prop("speaks"));
    let one_can_speak_max = speaks <= 1;
    let has_language_to_speak_and_no_unspeakable = speaks == 0
        || (speaks == 1 && count(&prop("unspeakable")) == 0)
        || count(&prop("ignoresLanguage")) == 0;
    let one_to_push_or_pull_section_max =
        count(&|f| prop_prefix("toPush:")(f) || f.has_function("pullSection")) <= 1;
    let one_punctuate_word_max = count(&func("punctuateWord")) <= 1;
    let one_get_emulated_char_max = count(&func("getEmulatedChar")) <= 1;
    let one_changes_capitalisation_max = count(&prop("changesCapitalisation")) <= 1;

    let mut css_counts: Vec<(&str, usize)> = Vec::new();
    for m in fbs.iter().flat_map(|f| f.css_modifications.iter()) {
        match css_counts.iter_mut().find(|(k, _)| *k == m.as_str()) {
            Some((_, c)) => *c += 1,
            None => css_counts.push((m.as_str(), 1)),
        }
    }
    let one_css_modification_per_element = css_counts.iter().all(|(_, c)| *c <= 1);

    let mut allowed: Vec<(&str, &[ForcedValue])> = Vec::new();
    let mut no_config_conflicts = true;
    for f in fbs {
        let Some(cfg) = f.frontend_forced_config else { continue };
        for (key, values) in cfg {
            if let Some((_, existing)) = allowed.iter().find(|(k, _)| k == key) {
                if intersect(existing, values, true).is_empty() {
                    no_config_conflicts = false;
                    break;
                }
            } else {
                allowed.push((key, values));
            }
        }
    }

    one_word_modifier_max
        && layout_usability
        && one_nospace_or_to_push_max
        && one_changes_words_visibility_max
        && one_frequency_changes_max
        && no_frequency_changes_conflicts
        && capitalisation_change_posibility
        && no_conflicts_with_symmetric_chars
        && one_can_speak_max
        && has_language_to_speak_and_no_unspeakable
        && one_to_push_or_pull_section_max
        && one_punctuate_word_max
        && one_get_emulated_char_max
        && one_changes_capitalisation_max
        && one_css_modification_per_element
        && no_config_conflicts
        && one_word_order_max
}
