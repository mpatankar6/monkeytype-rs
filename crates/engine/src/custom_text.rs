//! The custom text form (`components/modals/CustomTextModal.tsx`): turning
//! what the user typed into custom text settings.

use unicode_normalization::UnicodeNormalization;

use crate::{
    events::types::CustomTextLimitMode,
    words::data::{CustomTextMode, CustomTextSettings},
};

/// The form's mode select: "simple" or one of the custom text modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormMode {
    Simple,
    Repeat,
    Random,
    Shuffle,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CustomTextForm {
    pub text: String,
    pub mode: Option<FormMode>,
    pub limit_word: String,
    pub limit_time: String,
    pub limit_section: String,
    pub pipe_delimiter: bool,
}

/// `cleanUpText`.
pub fn clean_up_text(text: &str, pipe_delimiter: bool) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    // text.normalize() is NFC
    let text: String = text.nfc().collect();
    // /[ -    ]/g → " "
    let text: String = text
        .chars()
        .map(|c| if matches!(c, '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{00A0}') { ' ' } else { c })
        .collect();
    // / +/gm → " "
    let mut collapsed = String::with_capacity(text.len());
    let mut prev_space = false;
    for c in text.chars() {
        if c == ' ' {
            if !prev_space {
                collapsed.push(' ');
            }
            prev_space = true;
        } else {
            collapsed.push(c);
            prev_space = false;
        }
    }
    // /( *(\r\n|\r|\n) *)/g → "\n "
    let chars: Vec<char> = collapsed.chars().collect();
    let mut out = String::with_capacity(collapsed.len());
    let mut i = 0;
    while i < chars.len() {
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
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out.split(if pipe_delimiter { '|' } else { ' ' }).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// What submitting the form does: new settings, plus notices to show.
#[derive(Debug, Clone, PartialEq)]
pub struct SubmitResult {
    pub settings: CustomTextSettings,
    pub notices: Vec<String>,
}

/// JS `parseInt(s)` for a limit field; NaN becomes 0.
fn parse_limit(s: &str) -> u32 {
    let t = s.trim_start();
    let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().unwrap_or(0)
}

/// `onSubmit`. `Err` is the notice upstream shows when it refuses.
pub fn submit(form: &CustomTextForm, current: &CustomTextSettings) -> Result<SubmitResult, String> {
    if form.text.is_empty() {
        return Err("Text cannot be empty".into());
    }
    let limits = [&form.limit_word, &form.limit_time, &form.limit_section];
    if limits.iter().filter(|l| !l.is_empty()).count() > 1 {
        return Err("You can only specify one limit".into());
    }
    let mode = form.mode.unwrap_or(FormMode::Simple);
    if mode != FormMode::Simple && limits.iter().all(|l| l.is_empty()) {
        return Err("You need to specify a limit".into());
    }
    let mut notices = Vec::new();
    if form.limit_section == "0" || form.limit_word == "0" || form.limit_time == "0" {
        notices.push("Infinite test! Make sure to use Bail Out from the command line to save your result.".into());
    }
    let text = clean_up_text(&form.text, form.pipe_delimiter);
    if text.is_empty() {
        return Err("Text cannot be empty".into());
    }

    let mut s = current.clone();
    s.set_mode(match mode {
        FormMode::Simple | FormMode::Repeat => CustomTextMode::Repeat,
        FormMode::Random => CustomTextMode::Random,
        FormMode::Shuffle => CustomTextMode::Shuffle,
    });
    s.pipe_delimiter = form.pipe_delimiter;
    let len = text.len() as u32;
    s.set_text(text);

    if mode == FormMode::Simple && form.pipe_delimiter {
        s.limit_mode = CustomTextLimitMode::Section;
        s.limit_value = len;
    } else if mode == FormMode::Simple {
        s.limit_mode = CustomTextLimitMode::Word;
        s.limit_value = len;
    } else if !form.limit_word.is_empty() {
        s.limit_mode = CustomTextLimitMode::Word;
        s.limit_value = parse_limit(&form.limit_word);
    } else if !form.limit_time.is_empty() {
        s.limit_mode = CustomTextLimitMode::Time;
        s.limit_value = parse_limit(&form.limit_time);
    } else if !form.limit_section.is_empty() {
        s.limit_mode = CustomTextLimitMode::Section;
        s.limit_value = parse_limit(&form.limit_section);
    }
    Ok(SubmitResult { settings: s, notices })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_text_like_upstream() {
        assert_eq!(clean_up_text("hello  world", false), vec!["hello", "world"]);
        assert_eq!(clean_up_text("a\u{00A0}b", false), vec!["a", "b"]);
        // the newline stays on the word it ends
        assert_eq!(clean_up_text("one \r\n two", false), vec!["one\n", "two"]);
        assert_eq!(clean_up_text("a b|c d", true), vec!["a b", "c d"]);
        // NFC: e + combining acute becomes é
        assert_eq!(clean_up_text("e\u{0301}", false), vec!["\u{00E9}"]);
    }

    #[test]
    fn simple_mode_repeats_the_whole_text() {
        let form = CustomTextForm { text: "a b c".into(), ..Default::default() };
        let r = submit(&form, &CustomTextSettings::default()).unwrap();
        assert_eq!(r.settings.mode, CustomTextMode::Repeat);
        assert_eq!(r.settings.limit_mode, CustomTextLimitMode::Word);
        assert_eq!(r.settings.limit_value, 3);
    }

    #[test]
    fn validation_messages() {
        let base = CustomTextForm { text: "a b".into(), ..Default::default() };
        assert_eq!(submit(&CustomTextForm::default(), &Default::default()).unwrap_err(), "Text cannot be empty");
        let two = CustomTextForm { limit_word: "5".into(), limit_time: "5".into(), ..base.clone() };
        assert_eq!(submit(&two, &Default::default()).unwrap_err(), "You can only specify one limit");
        let none = CustomTextForm { mode: Some(FormMode::Random), ..base.clone() };
        assert_eq!(submit(&none, &Default::default()).unwrap_err(), "You need to specify a limit");
        let time = CustomTextForm { mode: Some(FormMode::Random), limit_time: "30".into(), ..base };
        let r = submit(&time, &Default::default()).unwrap();
        assert_eq!((r.settings.limit_mode, r.settings.limit_value), (CustomTextLimitMode::Time, 30));
    }
}

#[cfg(test)]
mod json_tests {
    use crate::words::data::CustomTextSettings;

    #[test]
    fn settings_use_upstream_json_shape() {
        let json = serde_json::to_value(CustomTextSettings::default()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "text": ["The", "quick", "brown", "fox", "jumps", "over", "the", "lazy", "dog"],
                "mode": "repeat",
                "limit": { "value": 9, "mode": "word" },
                "pipeDelimiter": false
            })
        );
        let back: CustomTextSettings = serde_json::from_value(json).unwrap();
        assert_eq!(back, CustomTextSettings::default());
    }
}
