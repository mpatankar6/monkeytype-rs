//! Port of `frontend/__tests__/test/layout-emulator.spec.ts`, plus focused
//! tests for `getCharFromEvent` (which has no upstream spec).
//!
//! Upstream's `afterEach` resets the AltGr state with an `AltRight` keyup;
//! each test here starts from a fresh emulator (the same state), and also
//! replays that reset at the end for fidelity.

use engine::layout_emulator::{KeyEvent, KeyEventType, LayoutEmulator, LayoutObject, LayoutType};

const NOT_MAC: bool = false;

fn after_each(emu: &mut LayoutEmulator) {
    emu.update_alt_gr_state("AltRight", KeyEventType::KeyUp, NOT_MAC);
    assert!(!emu.get_is_alt_gr_pressed());
}

// describe("LayoutEmulator") > describe("updateAltGrState")

#[test]
fn should_set_is_alt_gr_pressed_to_true_on_alt_right_keydown() {
    let mut emu = LayoutEmulator::new();
    emu.update_alt_gr_state("AltRight", KeyEventType::KeyDown, NOT_MAC);
    assert!(emu.get_is_alt_gr_pressed());
    after_each(&mut emu);
}

#[test]
fn should_set_is_alt_gr_pressed_to_false_on_alt_right_keyup() {
    let mut emu = LayoutEmulator::new();
    emu.update_alt_gr_state("AltRight", KeyEventType::KeyUp, NOT_MAC);
    assert!(!emu.get_is_alt_gr_pressed());
    after_each(&mut emu);
}

#[test]
fn should_set_is_alt_gr_pressed_to_true_on_alt_left_keydown_on_mac() {
    let mut emu = LayoutEmulator::new();
    let user_agent = "Mac";
    emu.update_alt_gr_state("AltLeft", KeyEventType::KeyDown, user_agent.contains("Mac"));
    assert!(emu.get_is_alt_gr_pressed());
    after_each(&mut emu);
}

#[test]
fn should_set_is_alt_gr_pressed_to_false_on_alt_left_keyup_on_mac() {
    let mut emu = LayoutEmulator::new();
    let user_agent = "Mac";
    emu.update_alt_gr_state("AltLeft", KeyEventType::KeyUp, user_agent.contains("Mac"));
    assert!(!emu.get_is_alt_gr_pressed());
    after_each(&mut emu);
}

#[test]
fn should_not_change_is_alt_gr_pressed_on_alt_left_keydown_on_non_mac() {
    let mut emu = LayoutEmulator::new();
    let user_agent = "Windows";
    emu.update_alt_gr_state("AltLeft", KeyEventType::KeyDown, user_agent.contains("Mac"));
    assert!(!emu.get_is_alt_gr_pressed());
    after_each(&mut emu);
}

#[test]
fn should_not_change_is_alt_gr_pressed_on_alt_left_keyup_on_non_mac() {
    let mut emu = LayoutEmulator::new();
    let user_agent = "Windows";
    emu.update_alt_gr_state("AltLeft", KeyEventType::KeyUp, user_agent.contains("Mac"));
    assert!(!emu.get_is_alt_gr_pressed());
    after_each(&mut emu);
}

#[test]
fn should_not_change_is_alt_gr_pressed_on_keydown_of_other_keys() {
    let mut emu = LayoutEmulator::new();
    emu.update_alt_gr_state("KeyA", KeyEventType::KeyDown, NOT_MAC);
    assert!(!emu.get_is_alt_gr_pressed());
    after_each(&mut emu);
}

#[test]
fn should_not_change_is_alt_gr_pressed_on_keyup_of_other_keys() {
    let mut emu = LayoutEmulator::new();
    emu.update_alt_gr_state("KeyA", KeyEventType::KeyUp, NOT_MAC);
    assert!(!emu.get_is_alt_gr_pressed());
    after_each(&mut emu);
}

// ---------------------------------------------------------------------------
// getCharFromEvent (own tests)
// ---------------------------------------------------------------------------

/// `frontend/static/layouts/qwerty.json` (ANSI), verbatim.
const QWERTY: &str = r##"{"keymapShowTopRow":false,"type":"ansi","keys":{"row1":[["`","~"],["1","!"],["2","@"],["3","#"],["4","$"],["5","%"],["6","^"],["7","&"],["8","*"],["9","("],["0",")"],["-","_"],["=","+"]],"row2":[["q","Q"],["w","W"],["e","E"],["r","R"],["t","T"],["y","Y"],["u","U"],["i","I"],["o","O"],["p","P"],["[","{"],["]","}"],["\\","|"]],"row3":[["a","A"],["s","S"],["d","D"],["f","F"],["g","G"],["h","H"],["j","J"],["k","K"],["l","L"],[";",":"],["'","\""]],"row4":[["z","Z"],["x","X"],["c","C"],["v","V"],["b","B"],["n","N"],["m","M"],[",","<"],[".",">"],["/","?"]],"row5":[[" "]]}}"##;

/// `frontend/static/layouts/qwertz.json` (ISO), verbatim.
const QWERTZ: &str = r##"{"keymapShowTopRow":false,"type":"iso","keys":{"row1":[["^","°"],["1","!"],["2","\""],["3","§"],["4","$"],["5","%"],["6","&"],["7","/"],["8","("],["9",")"],["0","="],["ß","?"],["´","`"]],"row2":[["q","Q"],["w","W"],["e","E"],["r","R"],["t","T"],["z","Z"],["u","U"],["i","I"],["o","O"],["p","P"],["ü","Ü"],["+","*"]],"row3":[["a","A"],["s","S"],["d","D"],["f","F"],["g","G"],["h","H"],["j","J"],["k","K"],["l","L"],["ö","Ö"],["ä","Ä"],["#","'"]],"row4":[["<",">"],["y","Y"],["x","X"],["c","C"],["v","V"],["b","B"],["n","N"],["m","M"],[",",";"],[".",":"],["-","_"]],"row5":[[""]]}}"##;

fn layout(json: &str) -> LayoutObject {
    serde_json::from_str(json).unwrap()
}

fn ev(code: &str, shift: bool) -> KeyEvent<'_> {
    KeyEvent { code, key: "", shift_key: shift }
}

#[test]
fn parses_layout_json() {
    let l = layout(QWERTY);
    assert_eq!(l.layout_type, LayoutType::Ansi);
    assert_eq!(l.keys.row1.len(), 13);
    assert_eq!(l.keys.row5, vec![vec![" ".to_string()]]);
    assert_eq!(layout(QWERTZ).layout_type, LayoutType::Iso);
}

#[test]
fn ansi_maps_codes_with_shift_and_caps() {
    let l = layout(QWERTY);
    let emu = LayoutEmulator::new();
    assert_eq!(emu.get_char_from_event(&ev("KeyQ", false), &l, false).as_deref(), Some("q"));
    assert_eq!(emu.get_char_from_event(&ev("KeyQ", true), &l, false).as_deref(), Some("Q"));
    assert_eq!(emu.get_char_from_event(&ev("KeyQ", false), &l, true).as_deref(), Some("Q"));
    assert_eq!(emu.get_char_from_event(&ev("KeyQ", true), &l, true).as_deref(), Some("q"));
    // caps lock does not affect keys whose legends contain punctuation
    assert_eq!(emu.get_char_from_event(&ev("Digit1", false), &l, true).as_deref(), Some("1"));
    assert_eq!(emu.get_char_from_event(&ev("Semicolon", false), &l, true).as_deref(), Some(";"));
    assert_eq!(emu.get_char_from_event(&ev("Slash", true), &l, false).as_deref(), Some("?"));
    assert_eq!(emu.get_char_from_event(&ev("Backslash", false), &l, false).as_deref(), Some("\\"));
    assert_eq!(emu.get_char_from_event(&ev("Space", true), &l, false).as_deref(), Some(" "));
    // Backslash index 25 on ANSI → row2 last; KeyA follows
    assert_eq!(emu.get_char_from_event(&ev("KeyA", false), &l, false).as_deref(), Some("a"));
}

#[test]
fn unknown_codes_return_null() {
    let l = layout(QWERTY);
    let emu = LayoutEmulator::new();
    assert_eq!(emu.get_char_from_event(&ev("IntlBackslash", false), &l, false), None);
    assert_eq!(emu.get_char_from_event(&ev("Numpad1", false), &l, false), None);
    assert_eq!(emu.get_char_from_event(&ev("Enter", false), &l, false), None);
}

#[test]
fn iso_maps_codes() {
    let l = layout(QWERTZ);
    let emu = LayoutEmulator::new();
    assert_eq!(emu.get_char_from_event(&ev("KeyY", false), &l, false).as_deref(), Some("z"));
    assert_eq!(emu.get_char_from_event(&ev("Backslash", false), &l, false).as_deref(), Some("#"));
    assert_eq!(emu.get_char_from_event(&ev("IntlBackslash", true), &l, false).as_deref(), Some(">"));
    assert_eq!(emu.get_char_from_event(&ev("Quote", false), &l, true).as_deref(), Some("Ä"));
    // `"` is punctuation: caps lock ignored
    assert_eq!(emu.get_char_from_event(&ev("Digit2", false), &l, true).as_deref(), Some("2"));
    // empty legend falls through to the (empty) default
    assert_eq!(emu.get_char_from_event(&ev("Space", false), &l, false).as_deref(), Some(""));
}

#[test]
fn alt_gr_uses_third_and_fourth_legends() {
    let mut l = layout(QWERTY);
    l.keys.row2[2] = vec!["e".into(), "E".into(), "€".into(), "".into()];
    l.keys.row3[0] = vec!["a".into(), "A".into(), "æ".into(), "Æ".into()];
    let mut emu = LayoutEmulator::new();
    emu.update_alt_gr_state("AltRight", KeyEventType::KeyDown, NOT_MAC);
    assert_eq!(emu.get_char_from_event(&ev("KeyE", false), &l, false).as_deref(), Some("€"));
    // empty altgr+shift legend falls back to the non-alt shifted one
    assert_eq!(emu.get_char_from_event(&ev("KeyE", true), &l, false).as_deref(), Some("E"));
    assert_eq!(emu.get_char_from_event(&ev("KeyA", true), &l, false).as_deref(), Some("Æ"));
    assert_eq!(emu.get_char_from_event(&ev("KeyA", false), &l, true).as_deref(), Some("Æ"));
    // only two legends → AltGr ignored
    assert_eq!(emu.get_char_from_event(&ev("KeyQ", false), &l, false).as_deref(), Some("q"));
    emu.update_alt_gr_state("AltRight", KeyEventType::KeyUp, NOT_MAC);
    assert_eq!(emu.get_char_from_event(&ev("KeyA", false), &l, false).as_deref(), Some("a"));
}

#[test]
fn single_legend_key_with_shift_falls_back_to_default() {
    let mut l = layout(QWERTY);
    l.keys.row2[0] = vec!["q".into()];
    let emu = LayoutEmulator::new();
    assert_eq!(emu.get_char_from_event(&ev("KeyQ", true), &l, false).as_deref(), Some("q"));
}
