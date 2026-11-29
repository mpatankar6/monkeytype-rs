//! Port of `states/hotkeys.ts` and the key matching of
//! `input/hotkeys/{quickrestart,commandline}.ts`: which keys restart the test
//! and which open the command line, for the current config and test.

use crate::config::QuickRestart;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Tab,
    Enter,
    Escape,
}

impl Key {
    fn parse(key: &str) -> Option<Key> {
        match key {
            "Tab" => Some(Key::Tab),
            "Enter" => Some(Key::Enter),
            "Escape" => Some(Key::Escape),
            _ => None,
        }
    }
}

/// A hotkey: the key, with or without shift (and no other modifier).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub key: Key,
    pub shift: bool,
}

impl Hotkey {
    /// `<Kbd hotkey>`: tanstack's display name, lowercased, "shift + tab".
    pub fn display(self) -> String {
        let key = match self.key {
            Key::Tab => "tab",
            Key::Enter => "enter",
            Key::Escape => "esc",
        };
        if self.shift { format!("shift + {key}") } else { key.to_string() }
    }
}

/// What the hotkeys depend on.
#[derive(Debug, Clone, Copy)]
pub struct HotkeyState {
    pub quick_restart: QuickRestart,
    pub on_test_page: bool,
    pub words_have_tab: bool,
    pub words_have_newline: bool,
    /// The 58008 funbox types numbers, and enter is its space.
    pub funbox_58008: bool,
    /// `isLongTest`: `!canQuickRestart(...)`.
    pub long_test: bool,
}

impl Default for HotkeyState {
    fn default() -> Self {
        HotkeyState {
            quick_restart: QuickRestart::Off,
            on_test_page: false,
            words_have_tab: false,
            words_have_newline: false,
            funbox_58008: false,
            long_test: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// `restartTest({ isQuickRestart: !shift })` on the test page, else go to it.
    QuickRestart { shift: bool },
    OpenCommandline,
}

fn quick_restart_key(q: QuickRestart) -> Option<Key> {
    match q {
        QuickRestart::Off => None,
        QuickRestart::Esc => Some(Key::Escape),
        QuickRestart::Tab => Some(Key::Tab),
        QuickRestart::Enter => Some(Key::Enter),
    }
}

/// `hotkeys.quickRestart`: shift is needed when the plain key would type
/// something (tabs, newlines) or the test is long.
pub fn quick_restart_hotkey(s: &HotkeyState) -> Option<Hotkey> {
    let key = quick_restart_key(s.quick_restart)?;
    let is_tab = s.quick_restart == QuickRestart::Tab;
    let is_enter = s.quick_restart == QuickRestart::Enter;
    let shift = s.on_test_page
        && ((s.words_have_tab && is_tab) || ((s.words_have_newline || s.funbox_58008) && is_enter) || s.long_test);
    Some(Hotkey { key, shift })
}

/// Both quick restart hotkeys that are live. In a long test the plain key
/// still fires, so the user hears why it did not restart; with enter, the
/// shifted one is left to bail out.
pub fn quick_restart_hotkeys(s: &HotkeyState) -> Vec<Hotkey> {
    let mut out = Vec::new();
    let Some(main) = quick_restart_hotkey(s) else { return out };
    if !s.long_test || s.quick_restart != QuickRestart::Enter {
        out.push(main);
    }
    let plain = Hotkey { key: main.key, shift: false };
    let plain_types = (s.words_have_tab && s.quick_restart == QuickRestart::Tab)
        || (s.words_have_newline && s.quick_restart == QuickRestart::Enter);
    if s.long_test && !plain_types && !out.contains(&plain) {
        out.push(plain);
    }
    out
}

/// `hotkeys.commandline`: tab when escape restarts, else escape.
pub fn commandline_hotkey(s: &HotkeyState) -> Hotkey {
    let tab = s.quick_restart == QuickRestart::Esc;
    Hotkey {
        key: if tab { Key::Tab } else { Key::Escape },
        shift: s.on_test_page && s.words_have_tab && tab,
    }
}

/// The action a keydown triggers. Hotkeys need exact modifiers, ignore key
/// repeats (`requireReset`), and the quick restart wins over the command line.
/// `Mod+Shift+P` always opens the command line.
pub fn action_for(s: &HotkeyState, key: &str, shift: bool, ctrl: bool, alt: bool, meta: bool, repeat: bool) -> Option<Action> {
    if (ctrl || meta) && shift && !alt && key.eq_ignore_ascii_case("p") {
        return Some(Action::OpenCommandline);
    }
    if repeat || ctrl || alt || meta {
        return None;
    }
    let pressed = Hotkey { key: Key::parse(key)?, shift };
    if quick_restart_hotkeys(s).contains(&pressed) {
        return Some(Action::QuickRestart { shift });
    }
    if commandline_hotkey(s) == pressed {
        return Some(Action::OpenCommandline);
    }
    None
}

/// `input/hotkeys/konami.ts`: opens keymash.io.
pub const KONAMI: [&str; 10] = ["ArrowUp", "ArrowUp", "ArrowDown", "ArrowDown", "ArrowLeft", "ArrowRight", "ArrowLeft", "ArrowRight", "B", "A"];

/// A key sequence hotkey (tanstack's `SequenceManager`): each step must come
/// within `timeout_ms` of the last, with no modifiers; letters match either
/// case. It fires when the latest keys spell the sequence, so a stray or
/// repeated key just shifts where it starts.
#[derive(Debug, Clone)]
pub struct Sequence {
    steps: &'static [&'static str],
    timeout_ms: f64,
    recent: Vec<String>,
    last_ms: f64,
}

impl Sequence {
    pub const fn new(steps: &'static [&'static str]) -> Self {
        Sequence { steps, timeout_ms: 1000.0, recent: Vec::new(), last_ms: 0.0 }
    }

    /// Feeds a keydown; true when it completes the sequence.
    pub fn feed(&mut self, key: &str, modified: bool, repeat: bool, now_ms: f64) -> bool {
        if repeat || matches!(key, "Shift" | "Control" | "Alt" | "Meta") {
            return false;
        }
        if now_ms - self.last_ms > self.timeout_ms {
            self.recent.clear();
        }
        self.last_ms = now_ms;
        if modified {
            self.recent.clear();
            return false;
        }
        self.recent.push(key.to_string());
        if self.recent.len() > self.steps.len() {
            self.recent.remove(0);
        }
        let done = self.recent.len() == self.steps.len() && self.recent.iter().zip(self.steps).all(|(k, s)| k.eq_ignore_ascii_case(s));
        if done {
            self.recent.clear();
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(q: QuickRestart) -> HotkeyState {
        HotkeyState { quick_restart: q, on_test_page: true, ..Default::default() }
    }

    fn act(s: &HotkeyState, key: &str, shift: bool) -> Option<Action> {
        action_for(s, key, shift, false, false, false, false)
    }

    #[test]
    fn off_only_opens_the_commandline() {
        let s = state(QuickRestart::Off);
        assert_eq!(act(&s, "Tab", false), None);
        assert_eq!(act(&s, "Enter", false), None);
        assert_eq!(act(&s, "Escape", false), Some(Action::OpenCommandline));
    }

    #[test]
    fn each_key_restarts() {
        for (q, key) in [(QuickRestart::Tab, "Tab"), (QuickRestart::Esc, "Escape"), (QuickRestart::Enter, "Enter")] {
            let s = state(q);
            assert_eq!(act(&s, key, false), Some(Action::QuickRestart { shift: false }), "{key}");
            // the shifted key is a different hotkey
            assert_eq!(act(&s, key, true), None, "{key}");
        }
    }

    #[test]
    fn esc_moves_the_commandline_to_tab() {
        let s = state(QuickRestart::Esc);
        assert_eq!(act(&s, "Tab", false), Some(Action::OpenCommandline));
        let tabs = HotkeyState { words_have_tab: true, ..s };
        assert_eq!(act(&tabs, "Tab", false), None);
        assert_eq!(act(&tabs, "Tab", true), Some(Action::OpenCommandline));
        // off the test page the words don't matter
        let away = HotkeyState { on_test_page: false, ..tabs };
        assert_eq!(act(&away, "Tab", false), Some(Action::OpenCommandline));
    }

    #[test]
    fn typed_characters_need_shift() {
        let s = HotkeyState { words_have_tab: true, ..state(QuickRestart::Tab) };
        assert_eq!(act(&s, "Tab", false), None);
        assert_eq!(act(&s, "Tab", true), Some(Action::QuickRestart { shift: true }));
        let s = HotkeyState { words_have_newline: true, ..state(QuickRestart::Enter) };
        assert_eq!(act(&s, "Enter", false), None);
        assert_eq!(act(&s, "Enter", true), Some(Action::QuickRestart { shift: true }));
        let s = HotkeyState { funbox_58008: true, ..state(QuickRestart::Enter) };
        assert_eq!(act(&s, "Enter", true), Some(Action::QuickRestart { shift: true }));
    }

    #[test]
    fn long_tests_take_both_keys() {
        // the plain key warns (restartTest refuses it), shift confirms
        let s = HotkeyState { long_test: true, ..state(QuickRestart::Tab) };
        assert_eq!(act(&s, "Tab", false), Some(Action::QuickRestart { shift: false }));
        assert_eq!(act(&s, "Tab", true), Some(Action::QuickRestart { shift: true }));
        // shift + enter is bail out
        let s = HotkeyState { long_test: true, ..state(QuickRestart::Enter) };
        assert_eq!(act(&s, "Enter", true), None);
        assert_eq!(act(&s, "Enter", false), Some(Action::QuickRestart { shift: false }));
        // a long test with tabs: only shift + tab
        let s = HotkeyState { long_test: true, words_have_tab: true, ..state(QuickRestart::Tab) };
        assert_eq!(act(&s, "Tab", false), None);
        assert_eq!(act(&s, "Tab", true), Some(Action::QuickRestart { shift: true }));
    }

    #[test]
    fn other_pages_never_need_shift() {
        let s = HotkeyState { on_test_page: false, long_test: true, words_have_tab: true, ..state(QuickRestart::Tab) };
        assert_eq!(act(&s, "Tab", false), Some(Action::QuickRestart { shift: false }));
    }

    #[test]
    fn display_like_kbd() {
        assert_eq!(Hotkey { key: Key::Tab, shift: true }.display(), "shift + tab");
        assert_eq!(Hotkey { key: Key::Escape, shift: false }.display(), "esc");
        assert_eq!(commandline_hotkey(&state(QuickRestart::Esc)).display(), "tab");
    }

    #[test]
    fn modifiers_and_repeats() {
        let s = state(QuickRestart::Tab);
        assert_eq!(action_for(&s, "Tab", false, true, false, false, false), None);
        assert_eq!(action_for(&s, "Tab", false, false, false, false, true), None);
        assert_eq!(action_for(&s, "P", true, true, false, false, false), Some(Action::OpenCommandline));
        assert_eq!(action_for(&s, "p", true, false, false, true, true), Some(Action::OpenCommandline));
        assert_eq!(act(&s, "a", false), None);
    }

    fn konami_after(keys: &[&str], gap_ms: f64) -> bool {
        let mut seq = Sequence::new(&KONAMI);
        let mut done = false;
        for (i, k) in keys.iter().enumerate() {
            done = seq.feed(k, false, false, i as f64 * gap_ms);
        }
        done
    }

    #[test]
    fn konami_code() {
        assert!(konami_after(&KONAMI, 100.0));
        // letters in either case
        let mut lower = KONAMI;
        lower[8] = "b";
        lower[9] = "a";
        assert!(konami_after(&lower, 100.0));
        // a stray key first, or an extra up (the matcher starts over on it)
        let mut extra = vec!["x", "ArrowUp"];
        extra.extend(KONAMI);
        assert!(konami_after(&extra, 100.0));
        // too slow, or incomplete
        assert!(!konami_after(&KONAMI, 1500.0));
        assert!(!konami_after(&KONAMI[..9], 100.0));
    }

    #[test]
    fn konami_ignores_modifiers_and_repeats() {
        let mut seq = Sequence::new(&KONAMI);
        for (i, k) in KONAMI[..9].iter().enumerate() {
            assert!(!seq.feed(k, false, false, i as f64));
        }
        // holding shift is not a step, a repeat is not a step
        assert!(!seq.feed("Shift", false, false, 9.0));
        assert!(!seq.feed("B", false, true, 9.5));
        assert!(seq.feed("A", false, false, 10.0));
        // a modified key breaks it
        let mut seq = Sequence::new(&KONAMI);
        for (i, k) in KONAMI[..9].iter().enumerate() {
            seq.feed(k, false, false, i as f64);
        }
        assert!(!seq.feed("A", true, false, 10.0));
    }
}
