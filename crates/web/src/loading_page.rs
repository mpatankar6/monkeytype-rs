//! Port of `router/loading-bar.ts`, `states/loading-page.ts`,
//! `components/pages/LoadingPage.tsx` and `LoadingErrorPage.tsx`: while a
//! navigation waits on a blocking load (the user data after signing in, the
//! account page's results, the friends list) the loading page covers the
//! page with one bar split between the loads, and a failed load shows its
//! error with Retry (and a way past it, if the load has one).

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;

use leptos::html;
use leptos::prelude::*;

use crate::account_page::{button_class, Variant};
use crate::view_model::Page;

/// Where the bar fill should animate to, and how long it takes.
#[derive(Clone, Copy, PartialEq)]
struct Target {
    percentage: f64,
    duration_ms: f64,
}

/// A failed load, as the error page shows it.
#[derive(Clone)]
pub struct LoadError {
    pub message: String,
    /// Smaller, below the message: eg. the server's reason.
    pub detail: Option<String>,
    /// Instead of the cross.
    pub icon: Option<&'static str>,
    /// The fallback button's text.
    pub fallback: Option<&'static str>,
}

#[derive(Clone, Copy)]
struct State {
    bar_shown: RwSignal<bool>,
    /// `None` hides the text line; an empty string holds its space.
    text: RwSignal<Option<String>>,
    bar_start: RwSignal<f64>,
    target: RwSignal<Option<Target>>,
    error: RwSignal<Option<LoadError>>,
    retried_at: RwSignal<Option<f64>>,
    now: RwSignal<f64>,
}

type Action = Rc<dyn Fn()>;

thread_local! {
    static STATE: Cell<Option<State>> = const { Cell::new(None) };
    /// (planned steps, finished steps) of the navigation's bar.
    static PLAN: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
    /// Bumped by every finish and step: a stale "Done" doesn't hide the bar.
    static FINISHING: Cell<u32> = const { Cell::new(0) };
    static ACTIONS: RefCell<Option<(Action, Option<Action>)>> = const { RefCell::new(None) };
    static TICKER: Cell<Option<i32>> = const { Cell::new(None) };
}

/// The last step stops here, leaving the rest of the bar for "Done".
const BAR_END: f64 = 90.0;
/// How long Retry stays disabled after a press.
const RETRY_COOLDOWN_MS: f64 = 15_000.0;

/// A blocking load that shows the loading bar.
pub struct Step {
    /// Used in the error message, eg. "the account page".
    pub label: &'static str,
    /// (percentage out of 90, duration, text), shown in order while the step
    /// runs and cut short if the load finishes first.
    pub keyframes: &'static [(f64, f64, Option<&'static str>)],
}

pub const USER_DATA: Step = Step { label: "user data", keyframes: &[(90.0, 1000.0, Some("Downloading user data..."))] };
const ACCOUNT: Step = Step { label: "the account page", keyframes: &[(90.0, 2000.0, Some("Downloading results..."))] };
const FRIENDS: Step = Step {
    label: "the friends page",
    keyframes: &[(50.0, 1500.0, Some("Downloading friends...")), (50.0, 1500.0, Some("Downloading friend requests..."))],
};

fn state() -> Option<State> {
    STATE.with(Cell::get)
}

/// Create the state; call once inside the app's owner.
pub fn init() {
    let s = State {
        bar_shown: RwSignal::new(false),
        text: RwSignal::new(None),
        bar_start: RwSignal::new(0.0),
        target: RwSignal::new(None),
        error: RwSignal::new(None),
        retried_at: RwSignal::new(None),
        now: RwSignal::new(js_sys::Date::now()),
    };
    STATE.with(|c| c.set(Some(s)));
}

/// Whether the loading page covers the routed page.
pub fn covering() -> bool {
    state().is_some_and(|s| s.bar_shown.get() || s.error.with(Option::is_some))
}

/// [`covering`], outside a reactive scope.
pub fn covering_untracked() -> bool {
    state().is_some_and(|s| s.bar_shown.get_untracked() || s.error.with_untracked(Option::is_some))
}

pub async fn sleep(ms: f64) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms as i32);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

/// `updateLoadingPageBar`: point the fill at `percentage`, resolve after `duration_ms`.
async fn update_bar(percentage: f64, duration_ms: f64) {
    if let Some(s) = state() {
        s.target.set(Some(Target { percentage, duration_ms }));
    }
    sleep(duration_ms).await;
}

/// `planLoadingBar`: how many steps this navigation's bar is split between.
pub fn plan(steps: u32) {
    PLAN.with(|p| p.set((steps, 0)));
}

/// A plan with steps still to run after one already ran (the user data
/// step, then the page's own).
fn plan_in_progress() -> bool {
    PLAN.with(|p| {
        let (steps, done) = p.get();
        done > 0 && steps > done
    })
}

/// `finishLoadingBar`: fill to "Done" and hide, or hide at once on failure.
pub fn finish(failed: bool) {
    PLAN.with(|p| p.set((0, 0)));
    if !failed {
        clear_retry_cooldown();
    }
    let Some(s) = state() else { return };
    if !s.bar_shown.get_untracked() {
        return;
    }
    let id = FINISHING.with(|f| {
        f.set(f.get() + 1);
        f.get()
    });
    if failed {
        s.bar_shown.set(false);
        return;
    }
    s.text.set(Some("Done".into()));
    leptos::task::spawn_local(async move {
        update_bar(100.0, 125.0).await;
        if FINISHING.with(Cell::get) == id {
            s.bar_shown.set(false);
        }
    });
}

/// `runLoadingStep`: shows the loading page while `load` runs, filling this
/// step's share of the bar. The error is "Failed to load <label>: <reason>".
pub async fn run_step<F: Future<Output = Result<(), String>>>(step: &Step, load: F) -> Result<(), String> {
    let Some(s) = state() else { return load.await };
    let (steps, done) = PLAN.with(Cell::get);
    let (start, end) = step_span(steps, done);
    FINISHING.with(|f| f.set(f.get() + 1));
    s.error.set(None);
    s.bar_shown.set(true);
    s.text.set(Some(step.keyframes.iter().find_map(|k| k.2).unwrap_or_default().to_string()));
    s.bar_start.set(start);
    update_bar(start, 0.0).await;
    let finished = Rc::new(Cell::new(false));
    let flag = finished.clone();
    let keyframes = step.keyframes;
    leptos::task::spawn_local(async move {
        for &(percentage, duration, text) in keyframes {
            if flag.get() {
                break;
            }
            if let Some(t) = text {
                s.text.set(Some(t.into()));
            }
            update_bar(keyframe_at(start, end, percentage), duration).await;
        }
    });
    let result = load.await;
    finished.set(true);
    PLAN.with(|p| {
        let (steps, done) = p.get();
        p.set((steps, done + 1));
    });
    result.map_err(|e| format!("Failed to load {}: {e}", step.label))
}

/// Show a failed load on the loading page. `retry` runs on Retry,
/// `fallback` on the fallback button.
pub fn fail(error: LoadError, retry: impl Fn() + 'static, fallback: Option<Rc<dyn Fn()>>) {
    finish(true);
    ACTIONS.with(|a| *a.borrow_mut() = Some((Rc::new(retry), fallback)));
    if let Some(s) = state() {
        s.error.set(Some(error));
    }
}

/// A navigation away from a failed load drops its error.
pub fn clear_error() {
    if let Some(s) = state()
        && s.error.with_untracked(Option::is_some)
    {
        s.error.set(None);
        ACTIONS.with(|a| a.borrow_mut().take());
    }
}

fn retry_cooldown(s: State) -> u32 {
    cooldown_secs(s.retried_at.get(), s.now.get())
}

/// The bar's share for step `done` of `steps`: an even split, with the last
/// step stopping at 90% (`finish` fills the rest).
fn step_span(steps: u32, done: u32) -> (f64, f64) {
    let steps = steps.max(done + 1);
    let start = done as f64 * 100.0 / steps as f64;
    let end = if done == steps - 1 { BAR_END } else { (done + 1) as f64 * 100.0 / steps as f64 };
    (start, end)
}

/// A step's keyframe (a percentage out of 90) scaled into its share.
fn keyframe_at(start: f64, end: f64, percentage: f64) -> f64 {
    start + percentage / BAR_END * (end - start)
}

/// Whole seconds left before Retry works again, rounded up.
fn cooldown_secs(retried_at: Option<f64>, now: f64) -> u32 {
    match retried_at {
        Some(at) => ((at + RETRY_COOLDOWN_MS - now) / 1000.0).ceil().max(0.0) as u32,
        None => 0,
    }
}

fn clear_retry_cooldown() {
    if let Some(t) = TICKER.with(|t| t.take())
        && let Some(w) = web_sys::window()
    {
        w.clear_interval_with_handle(t);
    }
    if let Some(s) = state() {
        s.retried_at.set(None);
    }
}

fn start_retry_cooldown(s: State) {
    clear_retry_cooldown();
    let now = js_sys::Date::now();
    s.now.set(now);
    s.retried_at.set(Some(now));
    let Some(w) = web_sys::window() else { return };
    let tick = wasm_bindgen::closure::Closure::<dyn Fn()>::new(move || {
        s.now.set(js_sys::Date::now());
        if retry_cooldown(s) == 0 && let Some(t) = TICKER.with(|t| t.take()) && let Some(w) = web_sys::window() {
            w.clear_interval_with_handle(t);
        }
    });
    use wasm_bindgen::JsCast;
    let id = w.set_interval_with_callback_and_timeout_and_arguments_0(tick.as_ref().unchecked_ref(), 250).ok();
    tick.forget();
    TICKER.with(|t| t.set(id));
}

/// The step `page`'s route runs, if it has to run now.
fn route_step(page: Page) -> Option<&'static Step> {
    let account = crate::account::get()?;
    match page {
        Page::Account if account.results.with_untracked(Option::is_none) => Some(&ACCOUNT),
        Page::Friends if !crate::connections::is_ready_untracked() => Some(&FRIENDS),
        _ => None,
    }
}

/// The steps a navigation to `page` runs, for the bar's plan.
pub fn route_steps(page: Page) -> u32 {
    u32::from(route_step(page).is_some())
}

async fn load_route(page: Page) -> Result<(), String> {
    match page {
        Page::Account => crate::account_page::load_results().await,
        Page::Friends => crate::connections::load().await,
        _ => Ok(()),
    }
}

/// A navigation to `page` (already shown): run its route's loading step, if
/// it needs one, then finish the bar. While the user data downloads, that
/// download navigates once it's done.
pub fn navigate(page: Page) {
    clear_error();
    if crate::account::is_loading() {
        return;
    }
    if !plan_in_progress() {
        plan(route_steps(page));
    }
    let Some(step) = route_step(page) else {
        finish(false);
        return;
    };
    leptos::task::spawn_local(async move {
        let result = run_step(step, load_route(page)).await;
        // navigated away meanwhile: that navigation owns the bar now
        if crate::controller::current_page() != page {
            return;
        }
        match result {
            Ok(()) => finish(false),
            Err(message) => fail(
                LoadError { message, detail: None, icon: None, fallback: None },
                move || navigate(page),
                None,
            ),
        }
    });
}

fn set_style(el: &web_sys::HtmlElement, key: &str, value: &str) {
    let _ = web_sys::HtmlElement::style(el).set_property(key, value);
}

/// `LoadingPage.tsx` in its page wrapper (`createNonRouterPage("loading")`).
#[component]
pub fn LoadingPage() -> impl IntoView {
    let s = state().expect("loading page state");
    let fill = NodeRef::<html::Div>::new();
    // mounted mid-navigation: start where the current step's share begins
    Effect::new(move |_| {
        if let Some(el) = fill.get() {
            set_style(&el, "width", &format!("{}%", s.bar_start.get_untracked()));
        }
    });
    Effect::new(move |_| {
        let Some(target) = s.target.get() else { return };
        let Some(el) = fill.get() else { return };
        let ease = crate::xp_bar::css_ease("out(2)");
        set_style(&el, "transition", &format!("width {}ms {ease}", target.duration_ms));
        set_style(&el, "width", &format!("{}%", target.percentage));
    });
    let indicator = move || {
        if s.error.with(Option::is_some) {
            "error"
        } else if s.bar_shown.get() {
            "bar"
        } else {
            "spinner"
        }
    };
    let text = move || match s.error.with(|e| e.as_ref().map(|e| e.message.clone())) {
        Some(m) => Some(m),
        None if indicator() == "bar" => s.text.get(),
        None => None,
    };
    let hidden = |hide: bool| if hide { " hidden" } else { "" };
    let retry = move |_: leptos::ev::MouseEvent| {
        start_retry_cooldown(s);
        if let Some(r) = ACTIONS.with(|a| a.borrow().as_ref().map(|(r, _)| r.clone())) {
            r();
        }
    };
    let run_fallback = move |_: leptos::ev::MouseEvent| {
        if let Some(f) = ACTIONS.with(|a| a.borrow().as_ref().and_then(|(_, f)| f.clone())) {
            f();
        }
    };
    view! {
        <div id="pageLoading" class="page pageLoading full-width content-grid">
            <div class="grid h-full w-full content-center items-center gap-4 place-self-center text-center">
                <div class=move || format!("text-[2rem] text-main{}", hidden(indicator() != "spinner"))>
                    <i class="fas fa-fw fa-circle-notch fa-spin"></i>
                </div>
                <div class=move || format!("text-[2rem] text-error{}", hidden(indicator() != "error"))>
                    <i class=move || format!("fas fa-fw {}", s.error.with(|e| e.as_ref().and_then(|e| e.icon)).unwrap_or("fa-times"))></i>
                </div>
                <div class=move || format!("h-2 w-full max-w-80 justify-self-center rounded bg-sub-alt{}", hidden(indicator() != "bar"))>
                    <div node_ref=fill class="h-full rounded bg-main"></div>
                </div>
                <div
                    class=move || format!("min-h-[1.25em] whitespace-pre-line{}", hidden(text().is_none()))
                    inner_html=move || text().unwrap_or_default()
                ></div>
                {move || s.error.with(|e| e.as_ref().and_then(|e| e.detail.clone())).map(|d| view! {
                    <div class="-mt-3 text-sm text-sub">{d}</div>
                })}
                {move || s.error.with(|e| e.as_ref().map(|e| e.fallback)).map(|fallback| {
                    let cooldown = move || retry_cooldown(s);
                    view! {
                        <div class="mt-4 flex flex-wrap justify-center gap-4">
                            <button
                                type="button"
                                class=move || button_class(Variant::Button, false, cooldown() > 0, "px-8 py-4")
                                disabled=move || { cooldown() > 0 }
                                on:click=retry
                            >
                                <i class="fas fa-fw fa-redo-alt"></i>
                                {move || if cooldown() > 0 { format!("Retry ({})", cooldown()) } else { "Retry".into() }}
                            </button>
                            {fallback.map(|text| view! {
                                <button type="button" class=button_class(Variant::Button, false, false, "px-8 py-4") on:click=run_fallback>
                                    <i class="fas fa-fw fa-sign-out-alt"></i>
                                    {text}
                                </button>
                            })}
                        </div>
                    }
                })}
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_step_fills_to_ninety() {
        assert_eq!(step_span(1, 0), (0.0, 90.0));
        assert_eq!(keyframe_at(0.0, 90.0, 90.0), 90.0);
    }

    #[test]
    fn steps_split_the_bar_evenly() {
        // user data, then the account page's results
        assert_eq!(step_span(2, 0), (0.0, 50.0));
        assert_eq!(step_span(2, 1), (50.0, 90.0));
        // the friends page's two keyframes (50% each) land on its share's middle and end
        assert_eq!(keyframe_at(50.0, 90.0, 50.0), 50.0 + 50.0 / 90.0 * 40.0);
        assert_eq!(keyframe_at(50.0, 90.0, 90.0), 90.0);
    }

    #[test]
    fn unplanned_steps_extend_the_plan() {
        // a step that was not planned for takes the rest of the bar
        assert_eq!(step_span(0, 0), (0.0, 90.0));
        assert_eq!(step_span(1, 1), (50.0, 90.0));
    }

    #[test]
    fn retry_cooldown_counts_down_whole_seconds() {
        assert_eq!(cooldown_secs(None, 5_000.0), 0);
        assert_eq!(cooldown_secs(Some(0.0), 0.0), 15);
        assert_eq!(cooldown_secs(Some(0.0), 1.0), 15);
        assert_eq!(cooldown_secs(Some(0.0), 2_000.0), 13);
        assert_eq!(cooldown_secs(Some(0.0), 14_999.0), 1);
        assert_eq!(cooldown_secs(Some(0.0), 15_000.0), 0);
        assert_eq!(cooldown_secs(Some(0.0), 60_000.0), 0);
    }
}
