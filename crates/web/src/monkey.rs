//! Port of `components/pages/test/Monkey.tsx` and `states/monkey.ts`: the
//! monkey typing along with the hands the pressed keys belong to.

use leptos::{ev, prelude::*};

use crate::view_model::Ui;

/// `leftSideKeys` in `constants/keys.ts`.
const LEFT_SIDE: &[&str] = &[
    "Backquote", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "KeyQ", "KeyW", "KeyE", "KeyR", "KeyT", "KeyY", "KeyA",
    "KeyS", "KeyD", "KeyF", "KeyG", "ShiftLeft", "IntlBackslash", "KeyZ", "KeyX", "KeyC", "KeyV", "KeyB", "Space",
];

/// `rightSideKeys`.
const RIGHT_SIDE: &[&str] = &[
    "Digit6", "Digit7", "Digit8", "Digit9", "Digit0", "Minus", "Equal", "Backspace", "KeyY", "KeyU", "KeyI", "KeyO", "KeyP",
    "BracketLeft", "BracketRight", "Backslash", "KeyH", "KeyJ", "KeyK", "KeyL", "Semicolon", "Quote", "Enter", "KeyB", "KeyN",
    "KeyM", "Comma", "Period", "Slash", "ShiftRight", "ArrowUp", "ArrowLeft", "ArrowDown", "ArrowRight", "NumpadMultiply",
    "NumpadSubtract", "NumpadAdd", "NumpadDecimal", "NumpadEqual", "NumpadDivide", "Numpad0", "Numpad1", "Numpad2", "Numpad3",
    "Numpad4", "Numpad5", "Numpad6", "Numpad7", "Numpad8", "Numpad9", "NumpadEnter", "Space",
];

/// `middleKeysState`: which hand a middle key (Y, B, 6, space) went to.
#[derive(Clone, Copy)]
struct Middle {
    left: bool,
    right: bool,
    last_left: bool,
}

/// `handleKey`.
fn handle_key(state: (bool, bool), middle: &mut Middle, code: &str, down: bool) -> (bool, bool) {
    let left_side = LEFT_SIDE.contains(&code);
    let right_side = RIGHT_SIDE.contains(&code);
    let (mut left, mut right) = state;
    if down {
        if left_side && right_side {
            if middle.last_left {
                if !right {
                    right = true;
                    middle.last_left = false;
                    middle.right = true;
                } else if !left {
                    left = true;
                    middle.last_left = true;
                    middle.left = true;
                }
            } else if !left {
                left = true;
                middle.last_left = true;
                middle.left = true;
            } else if !right {
                right = true;
                middle.last_left = false;
                middle.right = true;
            }
        } else {
            left = left || left_side;
            right = right || right_side;
        }
    } else if left_side && right_side {
        if middle.left && middle.last_left {
            left = false;
            middle.left = false;
        } else if middle.right && !middle.last_left {
            right = false;
            middle.right = false;
        } else {
            left = left && !middle.left;
            right = right && !middle.right;
        }
    } else {
        left = left && !left_side;
        right = right && !right_side;
    }
    (left, right)
}

/// `mapRange` (clamped).
fn map_range(value: f64, in_min: f64, in_max: f64, out_min: f64, out_max: f64) -> f64 {
    engine::xp::map_range(value, in_min, in_max, out_min, out_max, true)
}

const MIN_WPM: f64 = 130.0;
const MAX_WPM: f64 = 180.0;

#[component]
pub fn Monkey() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let cfg = ui.config;
    let hands = RwSignal::new((false, false));
    let middle = StoredValue::new(Middle { left: false, right: false, last_left: false });
    // reset when the setting changes
    Effect::new(move |_| {
        cfg.with(|c| c.monkey);
        hands.set((false, false));
    });
    let key = move |e: web_sys::KeyboardEvent, down: bool| {
        if !cfg.with_untracked(|c| c.monkey) || (down && e.repeat()) {
            return;
        }
        let mut m = middle.get_value();
        let next = handle_key(hands.get_untracked(), &mut m, &e.code(), down);
        middle.set_value(m);
        if next != hands.get_untracked() {
            hands.set(next);
        }
    };
    let h1 = window_event_listener(ev::keydown, move |e| key(e, true));
    let h2 = window_event_listener(ev::keyup, move |e| key(e, false));
    on_cleanup(move || {
        h1.remove();
        h2.remove();
    });

    let speed = move || ui.live.with(|l| l.as_ref().map(|l| if cfg.with(|c| c.blind_mode) { l.raw } else { l.wpm }).unwrap_or(0.0));
    let fast_opacity = move || map_range(speed(), MIN_WPM, MAX_WPM, 0.0, 1.0);
    let anim_duration = move || {
        let d = map_range(speed(), MIN_WPM, MAX_WPM, 0.25, 0.01);
        if d == 0.25 { 0.0 } else { d }
    };
    let state = move || match hands.get() {
        (true, false) => 1,
        (false, true) => 2,
        (false, false) => 3,
        (true, true) => 4,
    };
    let images = move |suffix: &'static str| {
        (1..=4)
            .map(|i| {
                view! {
                    <img
                        src=format!("/images/monkey/m{i}{suffix}.png")
                        class=move || format!("absolute inset-0 {}", if state() == i { "visible" } else { "hidden" })
                    />
                }
            })
            .collect_view()
    };
    let shown = Signal::derive(move || cfg.with(|c| c.monkey) && ui.test_active.get());
    view! {
        <div>
            <crate::xp_bar::FadeShow when=shown>
                <div class="animate-shake mx-auto flex h-0 w-fit justify-center" style:animation-duration=move || format!("{}s", anim_duration())>
                    <div class="absolute h-50 w-77">
                        {images("")}
                        <div class="absolute inset-0 transition-all duration-1000" style:opacity=move || fast_opacity().to_string()>
                            {images("_fast")}
                        </div>
                    </div>
                </div>
            </crate::xp_bar::FadeShow>
        </div>
    }
}
