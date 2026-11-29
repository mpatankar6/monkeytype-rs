#![allow(unused_parens)] // the view! macro needs parentheses around complex attribute values
//! Port of `components/modals/SimpleModal.tsx` on `AnimatedModal.tsx`:
//! a title, optional text, an optional input and a submit button.

use std::sync::Arc;

use leptos::{ev, html, prelude::*};

#[derive(Clone, Copy, PartialEq)]
pub enum InputKind {
    Text,
    Number,
    Password,
    /// `Checkbox.tsx` with the input's `label`; its value is "true" or "false".
    Checkbox,
    /// `TextareaField.tsx`. A modal with one is `max-w-2xl` (the only
    /// upstream caller, the custom theme url, sets that `class`).
    Textarea,
}

#[derive(Clone)]
pub struct SimpleInput {
    pub label: Option<String>,
    pub placeholder: String,
    pub init: String,
    pub kind: InputKind,
}

impl SimpleInput {
    pub fn new(kind: InputKind, placeholder: &str) -> Self {
        Self { label: None, placeholder: placeholder.into(), init: String::new(), kind }
    }

    pub fn checkbox(label: &str) -> Self {
        Self { label: Some(label.into()), placeholder: String::new(), init: "false".into(), kind: InputKind::Checkbox }
    }
}

/// A line computed from the first input's value.
pub type LiveText = Arc<dyn Fn(&str) -> String + Send + Sync>;
/// A check over every input's value.
pub type Validator = Arc<dyn Fn(&[String]) -> bool + Send + Sync>;
/// The first input's own validation (`validation.isValid`): an error message,
/// or None when the value is valid.
pub type AsyncCheck = Arc<dyn Fn(String) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<String>>>> + Send + Sync>;

#[derive(Clone)]
pub struct SimpleModalConfig {
    pub title: String,
    pub text: Option<String>,
    pub inputs: Vec<SimpleInput>,
    /// Empty: no submit button (`buttonText` undefined).
    pub button_text: String,
    /// A line above the input computed from its value (`text-xs`).
    pub live: Option<LiveText>,
    /// HTML under the input (`text-xs`).
    pub note_html: Option<String>,
    /// The form's schema check: the submit button is disabled until it
    /// passes (`SubmitButton`).
    pub valid: Option<Validator>,
    /// The first input's validation and its debounce in ms: the input gets
    /// `InputField`'s indicator, and submitting waits for a valid value.
    pub check: Option<(AsyncCheck, u32)>,
    /// Called with the inputs' values, in order.
    pub on_submit: Arc<dyn Fn(Vec<String>) + Send + Sync>,
}

/// `showSimpleModal(...)`.
#[derive(Clone, Copy)]
pub struct SimpleModalState(pub RwSignal<Option<SimpleModalConfig>>);

impl SimpleModalState {
    pub fn show(&self, config: SimpleModalConfig) {
        self.0.set(Some(config));
    }
}

thread_local! {
    static MODAL: std::cell::Cell<Option<SimpleModalState>> = const { std::cell::Cell::new(None) };
}

/// Register the app's modal (event handlers have no reactive owner to look it up).
pub fn register(state: SimpleModalState) {
    MODAL.with(|m| m.set(Some(state)));
}

/// `showSimpleModal(config)`.
pub fn show(config: SimpleModalConfig) {
    if let Some(m) = MODAL.with(|m| m.get()) {
        m.show(config);
    }
}

#[component]
pub fn SimpleModal() -> impl IntoView {
    let state = use_context::<SimpleModalState>().unwrap();
    let values = RwSignal::new(Vec::<String>::new());
    let input_ref: NodeRef<html::Input> = NodeRef::new();
    let modal_ref: NodeRef<html::Div> = NodeRef::new();
    let close = move || state.0.set(None);
    // the checked first input (`InputField` with an async validator)
    let field = crate::account::Field::new(true);
    let check_generation = StoredValue::new(0u32);
    let run_check = move || {
        let Some((check, delay)) = state.0.with_untracked(|c| c.as_ref().and_then(|c| c.check.clone())) else { return };
        check_generation.update_value(|g| *g += 1);
        let mine = check_generation.get_value();
        field.validating.set(true);
        let _ = set_timeout(
            move || {
                if check_generation.get_value() != mine {
                    return;
                }
                let value = field.value.get_untracked();
                leptos::task::spawn_local(async move {
                    let result = check(value).await;
                    if check_generation.get_value() == mine {
                        field.errors.set(result.into_iter().collect());
                        field.validating.set(false);
                    }
                });
            },
            std::time::Duration::from_millis(delay as u64),
        );
    };
    let check_blocks = move || state.0.with(|c| c.as_ref().is_some_and(|c| c.check.is_some())) && (field.validating.get() || !field.errors.with(Vec::is_empty) || !field.touched.get());
    // beforeShow: reset the form; focusFirstInput
    Effect::new(move |_| {
        if let Some(cfg) = state.0.get() {
            values.set(cfg.inputs.iter().map(|i| i.init.clone()).collect());
            check_generation.update_value(|g| *g += 1);
            field.value.set(cfg.inputs.first().map(|i| i.init.clone()).unwrap_or_default());
            field.touched.set(false);
            field.errors.set(Vec::new());
            field.validating.set(false);
            let _ = set_timeout(
                move || {
                    if let Some(i) = input_ref.get_untracked() {
                        let _ = i.focus();
                        i.select();
                    } else if let Some(m) = modal_ref.get_untracked() {
                        let _ = m.focus();
                    }
                },
                std::time::Duration::ZERO,
            );
        }
    });
    let submit = move || {
        if let Some(cfg) = state.0.get_untracked() {
            if cfg.valid.as_ref().is_some_and(|f| !values.with_untracked(|v| v.len() == cfg.inputs.len() && f(v))) {
                return;
            }
            if untrack(check_blocks) {
                return;
            }
            close();
            (cfg.on_submit)(values.get_untracked());
        }
    };
    view! {
        <Show when=move || state.0.with(|c| c.is_some())>
            <div id="SimpleModalModal" class="modalWrapper simpleModalWrapper"
                on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close() }
                on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close() }
            >
                <div class="modal simpleModal" tabindex="-1" node_ref=modal_ref
                    class:wide=move || state.0.with(|c| c.as_ref().is_some_and(|c| c.inputs.iter().any(|i| i.kind == InputKind::Textarea)))>
                    {move || state.0.get().map(|cfg| {
                        let title = cfg.title.clone();
                        view! {
                            {(!title.is_empty()).then(|| view! { <div class="modalTitle">{title}</div> })}
                            <form class="simpleModalForm" on:submit=move |e: ev::SubmitEvent| { e.prevent_default(); submit(); }>
                                {cfg.text.clone().map(|t| view! { <div class="modalText">{t}</div> })}
                                {cfg.live.clone().map(|f| view! {
                                    <div class="modalSmall">{move || f(&values.with(|v| v.first().cloned().unwrap_or_default()))}</div>
                                })}
                                {(!cfg.inputs.is_empty()).then(|| view! {
                                    <div class="modalInputs">
                                        {cfg.inputs.clone().into_iter().enumerate().map(|(n, i)| {
                                            let value = move || values.with(|v| v.get(n).cloned().unwrap_or_default());
                                            let set = move |t: String| values.update(|v| if let Some(x) = v.get_mut(n) { *x = t });
                                            if i.kind == InputKind::Checkbox {
                                                let checked = RwSignal::new(false);
                                                Effect::new(move |_| set(checked.get().to_string()));
                                                return crate::tags::checkbox(checked, i.label.clone().unwrap_or_default()).into_any();
                                            }
                                            if n == 0 && cfg.check.is_some() {
                                                return crate::account::input_field(field, i.placeholder.clone(), "off", false, Signal::derive(|| false), move || {
                                                    set(field.value.get_untracked());
                                                    run_check();
                                                }).into_any();
                                            }
                                            if i.kind == InputKind::Textarea {
                                                return view! {
                                                    <div class="grid w-full">
                                                        <textarea placeholder=i.placeholder.clone() autocomplete="off" dir="auto"
                                                            prop:value=value
                                                            on:input=move |e| set(event_target_value(&e))></textarea>
                                                    </div>
                                                }.into_any();
                                            }
                                            let kind = match i.kind { InputKind::Number => "number", InputKind::Password => "password", _ => "text" };
                                            let field = view! {
                                                <input class="input" type=kind
                                                    placeholder=i.placeholder.clone()
                                                    autocomplete="off"
                                                    node_ref=(if n == 0 { input_ref } else { NodeRef::new() })
                                                    prop:value=value
                                                    on:input=move |e| set(event_target_value(&e))/>
                                            };
                                            match i.label.clone() {
                                                Some(l) => view! { <label class="modalLabel"><div>{l}</div>{field}</label> }.into_any(),
                                                None => field.into_any(),
                                            }
                                        }).collect_view()}
                                    </div>
                                })}
                                {cfg.note_html.clone().map(|h| view! { <div class="modalSmall" inner_html=h></div> })}
                                {
                                    let valid = cfg.valid.clone();
                                    let count = cfg.inputs.len();
                                    // the values are reset to this modal's inputs after it renders
                                    let disabled = move || valid.as_ref().is_some_and(|f| !values.with(|v| v.len() == count && f(v))) || check_blocks();
                                    (!cfg.button_text.is_empty()).then(|| view! { <button type="submit" class="button fullWidth" disabled=disabled>{cfg.button_text.clone()}</button> })
                                }
                            </form>
                        }
                    })}
                </div>
            </div>
        </Show>
    }
}

/// `parseInput` in `CustomTestDurationModal.tsx`: "1h30m" -> 5400.
pub fn parse_duration(input: &str) -> f64 {
    let chars: Vec<char> = input.to_lowercase().chars().collect();
    let mut total = 0.0;
    let mut i = 0;
    while i < chars.len() {
        // /((-\s*)?\d+(\.\d+)?\s*[hms]?)/g
        let mut j = i;
        let mut negative = false;
        if chars[j] == '-' {
            let mut k = j + 1;
            while k < chars.len() && chars[k].is_whitespace() {
                k += 1;
            }
            if k < chars.len() && chars[k].is_ascii_digit() {
                negative = true;
                j = k;
            }
        }
        if j >= chars.len() || !chars[j].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = j;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j + 1 < chars.len() && chars[j] == '.' && chars[j + 1].is_ascii_digit() {
            j += 1;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
        }
        let number: String = chars[start..j].iter().collect();
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        let unit = chars.get(j).copied().filter(|c| matches!(c, 'h' | 'm' | 's'));
        if unit.is_some() {
            j += 1;
        }
        let value = number.parse::<f64>().unwrap_or(0.0) * if negative { -1.0 } else { 1.0 };
        total += match unit {
            Some('h') => 3600.0 * value,
            Some('m') => 60.0 * value,
            _ => value,
        };
        i = j;
    }
    total.floor()
}

/// `format` in `CustomTestDurationModal.tsx`.
pub fn format_duration(duration: f64) -> String {
    let hours = (duration / 3600.0).floor();
    let minutes = ((duration % 3600.0) / 60.0).floor();
    let seconds = duration % 60.0;
    let n = engine::format::js_number_to_string;
    let mut parts = Vec::new();
    if hours > 0.0 {
        parts.push(format!("{} hour{}", n(hours), if hours == 1.0 { "" } else { "s" }));
    }
    if minutes > 0.0 {
        parts.push(format!("{} minute{}", n(minutes), if minutes == 1.0 { "" } else { "s" }));
    }
    if seconds > 0.0 {
        parts.push(format!("{} second{}", n(seconds), if seconds == 1.0 { "" } else { "s" }));
    }
    match parts.len() {
        0 => "0 seconds".into(),
        3 => format!("{}, {} and {}", parts[0], parts[1], parts[2]),
        2 => format!("{} and {}", parts[0], parts[1]),
        _ => parts[0].clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_durations_like_upstream() {
        assert_eq!(parse_duration("1h30m"), 5400.0);
        assert_eq!(parse_duration("90"), 90.0);
        assert_eq!(parse_duration("1.5m"), 90.0);
        assert_eq!(parse_duration(""), 0.0);
        assert_eq!(parse_duration("-5"), -5.0);
        assert_eq!(parse_duration("2 h 3 s"), 7203.0);
        assert_eq!(format_duration(3725.0), "1 hour, 2 minutes and 5 seconds");
        assert_eq!(format_duration(60.0), "1 minute");
    }
}
