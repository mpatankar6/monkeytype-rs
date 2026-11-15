//! Port of upstream `frontend/__tests__/test/events/helpers.spec.ts`.
//!
//! Upstream mocks `Config.funbox` as a `#`-separated string and checks it with
//! `String.includes`; the Rust `get_test_event_code` takes the funbox list, so
//! the mocked string is split on `#`.

use engine::events::{
    helpers::{find_input_value_mismatches, get_input_from_dom, get_test_event_code, InputValueMismatch},
    types::*,
};

/// The spec's module-level `nextMs`/`charIndex`/`wordIndex`/`currentInput`
/// state, reset in `beforeEach`.
#[derive(Default)]
struct Gen {
    next_ms: f64,
    char_index: usize,
    word_index: usize,
    current_input: String,
}

fn ev(ms: f64, data: InputEventData) -> TestEventNoMs {
    TestEventNoMs { test_ms: ms, data: TestEventData::Input(data) }
}

fn insert_op(input_type: InsertInputType, data: &str, correct: bool, input_stopped: bool) -> InputOp {
    InputOp::Insert {
        input_type,
        data: data.into(),
        correct,
        is_composition_ending: false,
        input_stopped,
        commits_word: false,
        last_word: false,
    }
}

/// `str.replace(/(?:\S+\s*|\s+)$/, "")`, written independently of the engine.
fn regex_delete_word_backward(s: &str) -> String {
    let t = s.trim_end();
    if t.is_empty() {
        return String::new();
    }
    match t.rfind(char::is_whitespace) {
        Some(i) => t[..i + t[i..].chars().next().unwrap().len_utf8()].to_string(),
        None => String::new(),
    }
}

impl Gen {
    fn insert_with(&mut self, chars: &str, input_type: InsertInputType, input_stopped: bool) -> Vec<TestEventNoMs> {
        chars
            .chars()
            .map(|c| {
                self.next_ms += 10.0;
                if !input_stopped {
                    self.current_input.push(c);
                }
                let e = ev(
                    self.next_ms,
                    InputEventData {
                        char_index: self.char_index,
                        word_index: self.word_index,
                        input_value: self.current_input.clone(),
                        automatic: false,
                        op: insert_op(input_type, &c.to_string(), true, input_stopped),
                    },
                );
                if c != ' ' {
                    self.char_index += 1;
                }
                if c == ' ' {
                    self.word_index += 1;
                    self.char_index = 0;
                }
                e
            })
            .collect()
    }

    fn insert(&mut self, chars: &str) -> Vec<TestEventNoMs> {
        self.insert_with(chars, InsertInputType::InsertText, false)
    }

    fn delete_backward(&mut self, count: usize) -> Vec<TestEventNoMs> {
        (0..count)
            .map(|_| {
                self.next_ms += 10.0;
                self.current_input.pop();
                let e = ev(
                    self.next_ms,
                    InputEventData {
                        char_index: self.char_index,
                        word_index: self.word_index,
                        input_value: self.current_input.clone(),
                        automatic: false,
                        op: InputOp::Delete {
                            input_type: DeleteInputType::DeleteContentBackward,
                            cleared_next_word: false,
                        },
                    },
                );
                if self.char_index > 0 {
                    self.char_index -= 1;
                }
                e
            })
            .collect()
    }

    fn delete_word_backward(&mut self) -> TestEventNoMs {
        self.next_ms += 10.0;
        self.char_index = 0;
        self.current_input = regex_delete_word_backward(&self.current_input);
        let e = ev(
            self.next_ms,
            InputEventData {
                char_index: self.char_index,
                word_index: self.word_index,
                input_value: self.current_input.clone(),
                automatic: false,
                op: InputOp::Delete { input_type: DeleteInputType::DeleteWordBackward, cleared_next_word: false },
            },
        );
        if self.word_index > 0 {
            self.word_index -= 1;
        }
        e
    }
}

fn cat(parts: Vec<Vec<TestEventNoMs>>) -> Vec<TestEventNoMs> {
    parts.into_iter().flatten().collect()
}

fn dom(events: &[TestEventNoMs]) -> String {
    get_input_from_dom(events.iter())
}

fn space_commit(last_word: bool) -> TestEventNoMs {
    ev(
        100.0,
        InputEventData {
            char_index: 2,
            word_index: 0,
            input_value: "hi ".into(),
            automatic: false,
            op: InputOp::Insert {
                input_type: InsertInputType::InsertText,
                data: " ".into(),
                correct: false,
                is_composition_ending: false,
                input_stopped: false,
                commits_word: true,
                last_word,
            },
        },
    )
}

mod get_input_from_dom_tests {
    use super::*;

    #[test]
    fn returns_the_last_events_input_value() {
        let mut g = Gen::default();
        assert_eq!(dom(&g.insert("hello")), "hello");
    }

    #[test]
    fn returns_input_value_with_trailing_space() {
        let mut g = Gen::default();
        assert_eq!(dom(&g.insert("hello ")), "hello ");
    }

    #[test]
    fn returns_input_value_after_delete_content_backward() {
        let mut g = Gen::default();
        let e = cat(vec![g.insert("abc"), g.delete_backward(1)]);
        assert_eq!(dom(&e), "ab");
    }

    #[test]
    fn returns_input_value_after_delete_content_backward_across_space() {
        let mut g = Gen::default();
        let e = cat(vec![g.insert("abc "), g.delete_backward(1)]);
        assert_eq!(dom(&e), "abc");
    }

    #[test]
    fn returns_input_value_after_multiple_deletes() {
        let mut g = Gen::default();
        let e = cat(vec![g.insert("ab"), g.delete_backward(2)]);
        assert_eq!(dom(&e), "");
    }

    #[test]
    fn returns_input_value_after_delete_word_backward() {
        let mut g = Gen::default();
        let e = cat(vec![g.insert("hello"), vec![g.delete_word_backward()]]);
        assert_eq!(dom(&e), "");
    }

    #[test]
    fn returns_input_value_after_delete_word_backward_across_trailing_space() {
        let mut g = Gen::default();
        let e = cat(vec![g.insert("hello "), vec![g.delete_word_backward()]]);
        assert_eq!(dom(&e), "");
    }

    #[test]
    fn returns_empty_string_for_no_events() {
        assert_eq!(dom(&[]), "");
    }

    #[test]
    fn returns_empty_after_delete_content_backward_on_empty_string() {
        let mut g = Gen::default();
        assert_eq!(dom(&g.delete_backward(1)), "");
    }

    #[test]
    fn input_stopped_events_keep_prior_input_value() {
        // inputStopped events should not advance currentInput in the helper, so
        // the next character continues from "he"
        let mut g = Gen::default();
        let e = cat(vec![
            g.insert("he"),
            g.insert_with("x", InsertInputType::InsertText, true),
            g.insert("llo"),
        ]);
        assert_eq!(dom(&e), "hello");
    }

    #[test]
    fn returns_input_value_after_delete_word_backward_mid_word() {
        let mut g = Gen::default();
        let e = cat(vec![g.insert("a a"), vec![g.delete_word_backward()]]);
        assert_eq!(dom(&e), "a ");
    }

    #[test]
    fn returns_input_value_after_delete_word_backward_with_multiple_words() {
        let mut g = Gen::default();
        let e = cat(vec![g.insert("foo bar baz"), vec![g.delete_word_backward()]]);
        assert_eq!(dom(&e), "foo bar ");
    }

    #[test]
    fn returns_input_value_after_consecutive_delete_word_backward_events() {
        let mut g = Gen::default();
        let ins = g.insert("foo bar baz");
        let d1 = g.delete_word_backward();
        let d2 = g.delete_word_backward();
        let e = cat(vec![ins, vec![d1, d2]]);
        assert_eq!(dom(&e), "foo ");
    }

    #[test]
    fn trims_trailing_space_when_last_event_is_incorrect_last_word_commit() {
        let mut g = Gen::default();
        let e = cat(vec![g.insert("hi"), vec![space_commit(true)]]);
        assert_eq!(dom(&e), "hi");
    }

    #[test]
    fn does_not_trim_trailing_space_when_commit_is_on_non_last_word() {
        let mut g = Gen::default();
        let e = cat(vec![g.insert("hi"), vec![space_commit(false)]]);
        assert_eq!(dom(&e), "hi ");
    }
}

mod find_input_value_mismatches_tests {
    use super::*;

    fn datas(events: &[TestEventNoMs]) -> Vec<InputEventData> {
        events.iter().map(|e| e.input().expect("input event").clone()).collect()
    }

    fn ins(data: &str, char_index: usize, input_value: &str) -> InputEventData {
        InputEventData {
            char_index,
            word_index: 0,
            input_value: input_value.into(),
            automatic: false,
            op: insert_op(InsertInputType::InsertText, data, true, false),
        }
    }

    #[test]
    fn returns_empty_when_no_events_have_recorded_input_value() {
        let mut g = Gen::default();
        assert_eq!(find_input_value_mismatches(&datas(&g.insert("hello"))), vec![]);
    }

    #[test]
    fn returns_empty_when_recorded_values_match_derivation() {
        let events = vec![ins("a", 0, "a"), ins("b", 1, "ab")];
        assert_eq!(find_input_value_mismatches(&events), vec![]);
    }

    #[test]
    fn returns_mismatches_when_recorded_value_differs_from_derivation() {
        let events = vec![ins("a", 0, "DIFFERENT")];
        assert_eq!(
            find_input_value_mismatches(&events),
            vec![InputValueMismatch { index: 0, derived: "a".into(), recorded: "DIFFERENT".into() }]
        );
    }

    #[test]
    fn skips_events_without_input_value_still_tracks_ones_with_it() {
        let mut g = Gen::default();
        let mut events = datas(&g.insert("hello")); // no inputValue on these
        events.push(InputEventData {
            char_index: 5,
            word_index: 0,
            input_value: "hell".into(),
            automatic: false,
            op: InputOp::Delete { input_type: DeleteInputType::DeleteContentBackward, cleared_next_word: false },
        });
        // derivation: "hello" then slice = "hell". Recorded = "hell". Match.
        assert_eq!(find_input_value_mismatches(&events), vec![]);
    }
}

mod get_test_event_code_tests {
    use super::*;

    /// `mockConfig.funbox`, a `#`-separated string upstream.
    fn funbox(s: &str) -> Vec<String> {
        if s.is_empty() {
            vec![]
        } else {
            s.split('#').map(String::from).collect()
        }
    }

    fn code(code: &str, key: &str, fb: &str) -> String {
        get_test_event_code(code, key, &funbox(fb))
    }

    #[test]
    fn returns_the_event_code_as_is_for_normal_keys() {
        assert_eq!(code("KeyA", "", ""), "KeyA");
        assert_eq!(code("Space", "", ""), "Space");
        assert_eq!(code("Digit1", "", ""), "Digit1");
    }

    #[test]
    fn returns_no_code_when_code_is_empty_string() {
        assert_eq!(code("", "", ""), "NoCode");
    }

    #[test]
    fn returns_no_code_when_key_is_unidentified_even_with_a_valid_code() {
        assert_eq!(code("Semicolon", "Unidentified", ""), "NoCode");
    }

    #[test]
    fn returns_no_code_when_key_is_unidentified() {
        assert_eq!(code("KeyA", "Unidentified", ""), "NoCode");
    }

    #[test]
    fn returns_space_for_numpad_enter_when_58008_funbox_is_active() {
        assert_eq!(code("NumpadEnter", "", "58008"), "Space");
    }

    #[test]
    fn does_not_remap_numpad_enter_without_58008_funbox() {
        assert_eq!(code("NumpadEnter", "", ""), "NumpadEnter");
    }

    #[test]
    fn returns_no_code_for_arrow_keys_when_arrows_funbox_is_active() {
        assert_eq!(code("ArrowUp", "", "arrows"), "NoCode");
        assert_eq!(code("ArrowDown", "", "arrows"), "NoCode");
        assert_eq!(code("ArrowLeft", "", "arrows"), "NoCode");
        assert_eq!(code("ArrowRight", "", "arrows"), "NoCode");
    }

    #[test]
    fn does_not_remap_arrow_keys_without_arrows_funbox() {
        assert_eq!(code("ArrowUp", "", ""), "ArrowUp");
    }

    #[test]
    fn handles_58008_funbox_combined_with_other_funboxes() {
        assert_eq!(code("NumpadEnter", "", "other#58008"), "Space");
    }

    #[test]
    fn handles_arrows_funbox_combined_with_other_funboxes() {
        assert_eq!(code("ArrowLeft", "", "arrows#other"), "NoCode");
    }
}
