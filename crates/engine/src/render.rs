//! Port of the letter display rules in
//! `frontend/src/ts/components/pages/test/letters.ts` and the class names from
//! `WordLetter.tsx`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LetterStatus {
    Untyped,
    Correct,
    Incorrect,
    Extra,
    Dead,
    DeadCorrect,
}

impl LetterStatus {
    /// `STATUS_CLASS` (without the leading space).
    pub fn class(self) -> &'static str {
        match self {
            Self::Untyped => "",
            Self::Correct => "correct",
            Self::Incorrect => "incorrect",
            Self::Extra => "incorrect extra",
            Self::Dead => "dead",
            Self::DeadCorrect => "dead correct",
        }
    }

    /// `data-ui-state`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Untyped => "untyped",
            Self::Correct => "correct",
            Self::Incorrect => "incorrect",
            Self::Extra => "extra",
            Self::Dead => "dead",
            Self::DeadCorrect => "deadCorrect",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedLetter {
    pub text: String,
    pub status: LetterStatus,
    pub invisible: bool,
}

impl RenderedLetter {
    fn new(text: impl Into<String>, status: LetterStatus) -> Self {
        Self { text: text.into(), status, invisible: false }
    }

    /// `letterClass`.
    pub fn class(&self) -> String {
        let mut cls = String::from(self.status.class());
        let mut push = |c: &str| {
            if !cls.is_empty() {
                cls.push(' ');
            }
            cls.push_str(c);
        };
        if self.text == "\t" {
            push("tabChar");
        }
        if self.text == "\n" {
            push("nlChar");
        }
        if self.invisible {
            push("invisible");
        }
        cls
    }
}

/// Settings `createLetters` reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LetterSettings {
    /// indicate typos replace/both: typos show the typed char
    pub replace_typos: bool,
    /// composition display replace: composing chars show as typed
    pub replace_composition: bool,
}

/// typed space shows as "_"
fn visible_char(typed: &str) -> String {
    if typed == " " { "_".into() } else { typed.into() }
}

fn chars(s: &str) -> Vec<String> {
    s.chars().map(String::from).collect()
}

/// `createZenLetters`.
pub fn create_zen_letters(input: &str, composition: &str) -> Vec<RenderedLetter> {
    if input.is_empty() && composition.is_empty() {
        return vec![RenderedLetter { text: "_".into(), status: LetterStatus::Untyped, invisible: true }];
    }
    let mut letters: Vec<RenderedLetter> = chars(input)
        .into_iter()
        .map(|c| {
            let invisible = c == "\t" || c == "\n";
            RenderedLetter { text: c, status: LetterStatus::Correct, invisible }
        })
        .collect();
    for c in chars(composition) {
        letters.push(RenderedLetter::new(c, LetterStatus::Dead));
    }
    letters
}

/// `createLetters`: letters of `text`, marked against `input`.
pub fn create_letters(text: &str, input: &str, composition: &str, settings: LetterSettings) -> Vec<RenderedLetter> {
    let word_chars = chars(text);
    let input_chars = chars(input);
    let composition_chars = chars(composition);
    let mut letters = Vec::new();

    for (i, input_char) in input_chars.iter().enumerate() {
        let target = word_chars.get(i);
        let status = match target {
            Some(t) if t == input_char => LetterStatus::Correct,
            None => LetterStatus::Extra,
            Some(_) => LetterStatus::Incorrect,
        };
        let mut shown = visible_char(input_char);
        // typos show the expected letter unless replaced
        if status == LetterStatus::Incorrect && !settings.replace_typos {
            if let Some(t) = target {
                shown = t.clone();
            }
        }
        letters.push(RenderedLetter::new(shown, status));
    }

    for (i, c) in composition_chars.iter().enumerate() {
        let expected = word_chars.get(input_chars.len() + i);
        let shown = if settings.replace_composition {
            visible_char(c)
        } else {
            expected.cloned().unwrap_or_else(|| c.clone())
        };
        let status = if Some(c) == expected { LetterStatus::DeadCorrect } else { LetterStatus::Dead };
        letters.push(RenderedLetter::new(shown, status));
    }

    for t in word_chars.iter().skip(input_chars.len() + composition_chars.len()) {
        letters.push(RenderedLetter::new(t.clone(), LetterStatus::Untyped));
    }
    letters
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_letters() {
        let l = create_letters("hello", "hxllo!", "", LetterSettings::default());
        let s: Vec<_> = l.iter().map(|l| (l.text.as_str(), l.status)).collect();
        assert_eq!(
            s,
            vec![
                ("h", LetterStatus::Correct),
                ("e", LetterStatus::Incorrect),
                ("l", LetterStatus::Correct),
                ("l", LetterStatus::Correct),
                ("o", LetterStatus::Correct),
                ("!", LetterStatus::Extra),
            ]
        );
        assert_eq!(l[5].class(), "incorrect extra");
    }

    #[test]
    fn replace_typos_and_untyped() {
        let l = create_letters("abc", "x", "", LetterSettings { replace_typos: true, ..Default::default() });
        assert_eq!(l[0].text, "x");
        assert_eq!(l[1].status, LetterStatus::Untyped);
        assert_eq!(create_letters("a", "a ", "", LetterSettings::default())[1].text, "_");
    }

    #[test]
    fn zen_placeholder() {
        let l = create_zen_letters("", "");
        assert!(l[0].invisible);
        assert_eq!(l[0].class(), "invisible");
    }
}
