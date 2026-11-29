//! Port of `test/tts.ts` and the tts funbox's `toggleScript`: with tts on,
//! each word is read out as it becomes the active word, in the voice of the
//! test language's `bcp47` tag.

use leptos::prelude::*;

use crate::view_model::Ui;

/// What to say for the active word: the word and its language tag, when
/// the tts funbox is on.
fn utterance(funbox: &[String], word: Option<&str>, bcp47: Option<&str>) -> Option<(String, String)> {
    if !funbox.iter().any(|f| f == "tts") {
        return None;
    }
    let word = word.filter(|w| !w.is_empty())?;
    Some((word.to_string(), bcp47.unwrap_or("en-US").to_string()))
}

/// `TTS.speak`: cut off the last word and say this one. False when the
/// browser has no speech synthesis.
fn speak(text: &str, lang: &str) -> bool {
    let Some(synth) = web_sys::window().and_then(|w| w.speech_synthesis().ok()) else { return false };
    synth.cancel();
    if let Ok(voice) = web_sys::SpeechSynthesisUtterance::new_with_text(text) {
        voice.set_lang(lang);
        synth.speak(&voice);
    }
    true
}

/// Say the active word, if tts is on.
pub fn speak_active() {
    let Some((funbox, word, bcp47)) = crate::controller::active_word_for_tts() else { return };
    let Some((text, lang)) = utterance(&funbox, word.as_deref(), bcp47.as_deref()) else { return };
    if !speak(&text, &lang) && let Some(ui) = crate::controller::ui() {
        ui.notify_error("Failed to load text-to-speech script".into());
    }
}

/// Speak the word that becomes active while typing (the next word, or back
/// to the previous one); [`speak_active`] covers the test's start.
pub fn init(ui: Ui) {
    let active = Memo::new(move |_| ui.words.with(|words| words.iter().find(|w| w.active).map(|w| w.index)));
    Effect::new(move |prev: Option<Option<usize>>| {
        let index = active.get();
        // the first run is the test's start; a restart's word 0 is said
        // again by speak_active, which cuts this one off
        if prev.is_some() && index.is_some() && ui.page.get_untracked() == crate::view_model::Page::Test {
            speak_active();
        }
        index
    });
    // switching tts off stops the last word
    Effect::new(move |_| {
        if !ui.config.with(|c| c.funbox.iter().any(|f| f == "tts"))
            && let Some(synth) = web_sys::window().and_then(|w| w.speech_synthesis().ok())
        {
            synth.cancel();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_only_with_tts() {
        let tts = vec!["tts".to_string()];
        assert_eq!(utterance(&[], Some("hello"), None), None);
        assert_eq!(utterance(&tts, Some("hello"), None), Some(("hello".into(), "en-US".into())));
        assert_eq!(utterance(&tts, Some("hallo"), Some("de-DE")), Some(("hallo".into(), "de-DE".into())));
        assert_eq!(utterance(&tts, Some(""), None), None);
        assert_eq!(utterance(&tts, None, None), None);
    }
}
