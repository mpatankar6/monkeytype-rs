//! Ports of `components/layout/overlays/FpsCounter.tsx` and `SkillIssueFix.tsx`.

use leptos::prelude::*;
use wasm_bindgen::{closure::Closure, JsCast};

/// (FPS counter shown, skill issue fix shown, its wait message shown).
type State = (RwSignal<bool>, RwSignal<bool>, RwSignal<bool>);

thread_local! {
    static STATE: std::cell::Cell<Option<State>> = const { std::cell::Cell::new(None) };
}

/// `showFpsCounter()` / `hideFpsCounter()`.
pub fn show_fps_counter(show: bool) {
    if let Some((fps, _, _)) = STATE.with(|s| s.get()) {
        fps.set(show);
    }
}

/// `fixSkillIssue()`.
pub fn fix_skill_issue() {
    if let Some((_, skill, wait)) = STATE.with(|s| s.get()) {
        skill.set(true);
        let cb = Closure::once_into_js(move || wait.set(true));
        let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 5000);
    }
}

fn frame(visible: RwSignal<bool>, fps: RwSignal<f64>, start: f64, count: u32) {
    let cb = Closure::once_into_js(move |timestamp: f64| {
        if !visible.get_untracked() {
            return;
        }
        let count = count + 1;
        let elapsed = timestamp - start;
        if elapsed > 500.0 {
            fps.set(engine::js::round_to2(count as f64 * 1000.0 / elapsed));
            frame(visible, fps, timestamp, 0);
        } else {
            frame(visible, fps, start, count);
        }
    });
    let _ = window().request_animation_frame(cb.unchecked_ref());
}

#[component]
pub fn Overlays() -> impl IntoView {
    let visible = RwSignal::new(false);
    let skill = RwSignal::new(false);
    let wait = RwSignal::new(false);
    STATE.with(|s| s.set(Some((visible, skill, wait))));
    let fps = RwSignal::new(0.0);
    Effect::new(move |_| {
        if visible.get() {
            let now = window().performance().map(|p| p.now()).unwrap_or(0.0);
            frame(visible, fps, now, 0);
        }
    });
    let color = move || {
        let f = fps.get();
        if f > 55.0 { "white" } else if f < 30.0 { "red" } else { "yellow" }
    };
    view! {
        <Show when=move || visible.get()>
            <div class="fixed top-0 left-0 z-9999 bg-sub-alt px-2 py-1" style:color=color>
                {move || format!("FPS {}", engine::js::to_fixed(fps.get(), 2))}
            </div>
        </Show>
        // easter egg: covers the whole app, there's no way back short of a reload
        <Show when=move || skill.get()>
            <div class="fixed inset-0 z-99999 bg-bg text-text">
                <div class="pointer-events-none fixed top-1/2 left-1/2 w-full max-w-200 -translate-1/2 text-center">
                    <h1 class="mb-4 text-[3rem]">"Fixing skill issue..."</h1>
                    <iframe
                        class="aspect-4/3 w-full border-0"
                        src="https://www.youtube.com/embed/dQw4w9WgXcQ?si=Kr48u8WHcwvX95G7&controls=0&autoplay=1&mute=0&disablekb=1&fs=0&modestbranding=1"
                        title="YouTube video player"
                        allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; web-share"
                        referrerpolicy="strict-origin-when-cross-origin"
                        allowfullscreen
                    ></iframe>
                    <Show when=move || wait.get()>
                        <p class="mt-4 text-[1.5rem]">"If your skill issue is not fixed yet, please wait a bit longer..."</p>
                    </Show>
                </div>
            </div>
        </Show>
    }
}

// ---------------------------------------------------------------------------
// LoaderBar.tsx and states/loader-bar.ts

thread_local! {
    /// Shown loader bars (nested `showLoaderBar` calls), and the element's state.
    static LOADER: std::cell::Cell<(u32, Option<RwSignal<bool>>)> = const { std::cell::Cell::new((0, None)) };
}

/// `showLoaderBar()` / `hideLoaderBar()`.
pub fn loader(show: bool) {
    let (count, signal) = LOADER.with(|l| l.get());
    let count = if show { count + 1 } else { count.saturating_sub(1) };
    LOADER.with(|l| l.set((count, signal)));
    if let Some(s) = signal {
        s.set(count > 0);
    }
}

/// The loading bar at the top of the page: fades in after 125ms, then out.
#[component]
pub fn LoaderBar() -> impl IntoView {
    let visible = RwSignal::new(false);
    LOADER.with(|l| l.set((l.get().0, Some(visible))));
    let el: NodeRef<leptos::html::Div> = NodeRef::new();
    Effect::new(move |_| {
        let show = visible.get();
        let Some(el) = el.get() else { return };
        let style = web_sys::HtmlElement::style(&el);
        if show {
            let el2 = el.clone();
            let cb = Closure::once_into_js(move || {
                if visible.get_untracked() {
                    let s = web_sys::HtmlElement::style(&el2);
                    let _ = s.set_property("display", "block");
                    let _ = s.set_property("transition", "opacity 125ms");
                    let _ = s.set_property("opacity", "1");
                }
            });
            let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 125);
        } else {
            let _ = style.set_property("opacity", "0");
            let el2 = el.clone();
            let cb = Closure::once_into_js(move || {
                if !visible.get_untracked() {
                    let _ = web_sys::HtmlElement::style(&el2).set_property("display", "none");
                }
            });
            let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 125);
        }
    });
    view! {
        <div node_ref=el class="pointer-events-none fixed top-0 z-9999 hidden h-1 w-full animate-[loader] bg-main"
            style="animation-duration: 2s; animation-iteration-count: infinite; opacity: 0;"></div>
    }
}
