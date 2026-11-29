#![allow(unused_parens)] // the view! macro needs parentheses around complex attribute values
//! Port of `LastSignedOutResultModal.tsx`: a test finished while signed out
//! can be saved once you sign in.

use leptos::{ev, prelude::*};
use serde_json::json;

use crate::account_page::{button_class, Variant};
use engine::result::CompletedResult;

thread_local! {
    /// `getLastSignedOutResult()`.
    static LAST: std::cell::RefCell<Option<CompletedResult>> = const { std::cell::RefCell::new(None) };
    static OPEN: std::cell::Cell<Option<RwSignal<bool>>> = const { std::cell::Cell::new(None) };
}

fn open() -> Option<RwSignal<bool>> {
    OPEN.with(|o| o.get())
}

/// `setLastSignedOutResult(result)`, after a signed out test.
pub fn set(result: CompletedResult) {
    LAST.with(|l| *l.borrow_mut() = Some(result));
}

/// Once the signed in user's data loaded: offer to save it.
pub fn on_user_loaded() {
    if LAST.with(|l| l.borrow().is_some())
        && let Some(o) = open()
    {
        o.set(true);
    }
}

fn notify(f: impl FnOnce(crate::view_model::Ui)) {
    if let Some(ui) = crate::controller::ui() {
        f(ui);
    }
}

/// `syncLastSignedOutResult()`.
fn save(close: impl Fn() + Copy + 'static) {
    let uid = crate::account::get().and_then(|a| a.user.with_untracked(|u| u.as_ref().and_then(|u| u["uid"].as_str().map(String::from))));
    let Some(uid) = uid else {
        notify(|ui| ui.notify("Failed to save last test result: user not authenticated".into()));
        close();
        return;
    };
    let Some(result) = LAST.with(|l| l.borrow().clone()) else {
        notify(|ui| ui.notify("Failed to save last test result: no last result".into()));
        close();
        return;
    };
    // updateUidAndHash
    let event = result.to_signed_event(&uid);
    leptos::task::spawn_local(async move {
        let (status, body) = crate::account::call("POST", "/results", Some(&json!({ "result": event }))).await;
        if status != 200 {
            notify(|ui| ui.notify_error(format!("Failed to save last result: {}", body["message"].as_str().unwrap_or("Unknown error"))));
            close();
            return;
        }
        let data = &body["data"];
        if let Some(xp) = data["xp"].as_f64() {
            crate::account::add_xp(xp, None);
        }
        crate::account::refresh_user().await;
        if let Some(a) = crate::account::get() {
            a.results.set(None);
        }
        LAST.with(|l| *l.borrow_mut() = None);
        let pb = if data["isPb"] == true { "(new pb!)" } else { "" };
        notify(|ui| ui.notify_success(format!("Last test result saved {pb}")));
        close();
    });
}

/// `formatTestType`.
fn test_type(r: &CompletedResult) -> Vec<String> {
    let mode = serde_json::to_value(r.mode).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    let mut out = vec![format!("{mode} {}", r.mode2), r.language.clone()];
    if r.numbers {
        out.push("numbers".into());
    }
    if r.punctuation {
        out.push("punctuation".into());
    }
    if r.blind_mode {
        out.push("blind".into());
    }
    if r.lazy_mode {
        out.push("lazy".into());
    }
    if !r.funbox.is_empty() {
        out.push(r.funbox.iter().map(|f| f.replace('_', " ")).collect::<Vec<_>>().join(","));
    }
    if r.difficulty != "normal" {
        out.push(r.difficulty.clone());
    }
    if !r.tags.is_empty() {
        out.push(format!("{} tags", r.tags.len()));
    }
    out
}

#[component]
pub fn LastSignedOutResultModal() -> impl IntoView {
    let shown = RwSignal::new(false);
    OPEN.with(|o| o.set(Some(shown)));
    let ui = use_context::<crate::view_model::Ui>().unwrap();
    let close = move || shown.set(false);
    let discard = move || {
        ui.notify("Last test result discarded".into());
        close();
        let cb = wasm_bindgen::closure::Closure::once_into_js(|| LAST.with(|l| *l.borrow_mut() = None));
        let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(wasm_bindgen::JsCast::unchecked_ref(&cb), 125);
    };
    let value = |class: &'static str, label: String, value: AnyView| view! {
        // cn(): a text size of its own replaces text-sm
        <div class=format!("flex flex-col {} {class}", if class.contains("text-") { "" } else { "text-sm" })>
            <span class="text-em-xs text-sub">{label}</span>
            <span>{value}</span>
        </div>
    };
    move || {
        if !shown.get() {
            return ().into_any();
        }
        let Some(r) = LAST.with(|l| l.borrow().clone()) else { return ().into_any() };
        let fmt = ui.config.with_untracked(|c| engine::format::Formatting {
            typing_speed_unit: c.typing_speed_unit,
            always_show_decimal_places: c.always_show_decimal_places,
        });
        let unit = ui.config.with_untracked(|c| c.typing_speed_unit.as_str().to_string());
        let lines = test_type(&r);
        view! {
            <div id="LastSignedOutResult" class="modalWrapper animatedModalWrapper"
                on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close() }
                on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close() }>
                <div node_ref=crate::modals::focus_on_mount() class="modal animatedModal max-w-2xl" tabindex="-1">
                    <div class="modalTitle">"Last signed out result"</div>
                    <p class="">"Would you like to save it?"</p>
                    <div class="h-1 w-full rounded bg-sub-alt"></div>
                    <div class="grid grid-cols-2 gap-2">
                        {value("text-2xl", unit, fmt.typing_speed(Some(r.wpm), None).into_any())}
                        {value("text-2xl", "accuracy".into(), fmt.accuracy(Some(r.acc), None).into_any())}
                        {value("", "raw".into(), fmt.typing_speed(Some(r.raw_wpm), None).into_any())}
                        {value("", "consistency".into(), fmt.percentage(Some(r.consistency), None).into_any())}
                        {value("col-span-2", "characters".into(), r.char_stats.iter().map(u32::to_string).collect::<Vec<_>>().join("/").into_any())}
                        {value("col-span-2", "test type".into(), lines.into_iter().enumerate().map(|(i, l)| view! { {(i > 0).then(|| view! { <br/> })}{l} }).collect_view().into_any())}
                    </div>
                    // two sets: tab reaches save first on wide screens, discard first on small ones
                    <div class="grid grid-cols-1 gap-2 sm:hidden">
                        <button type="button" class=button_class(Variant::Button, false, false, "") on:click=move |_| save(close)>"save"</button>
                        <button type="button" class=button_class(Variant::Button, false, false, "") on:click=move |_| discard()>"discard"</button>
                    </div>
                    <div class="tw-hidden grid-cols-2 gap-2 sm:grid">
                        <button type="button" class=button_class(Variant::Button, false, false, "") on:click=move |_| discard()>"discard"</button>
                        <button type="button" class=button_class(Variant::Button, false, false, "") on:click=move |_| save(close)>"save"</button>
                    </div>
                </div>
            </div>
        }
        .into_any()
    }
}
