//! Port of `components/layout/header/AccountXpBar.tsx`, `components/common/Bar.tsx`
//! and the XP parts of `states/header.ts`: the bar under the account button
//! that fills up, levels up and lists the XP breakdown after a result.

use leptos::prelude::*;
use serde_json::Value;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};

/// One breakdown line: (label, amount), the amount a number or text.
#[derive(Clone, PartialEq)]
enum Amount {
    Number(f64),
    Text(String),
}

#[derive(Clone, Copy)]
struct State {
    /// `getAnimatedLevel()`: the level next to the name.
    animated_level: RwSignal<f64>,
    /// `getXpBarData()`: (added xp, breakdown) of the running animation.
    data: StoredValue<Option<(f64, Option<Value>)>>,
    show_bar: RwSignal<bool>,
    show_breakdown: RwSignal<bool>,
    items: RwSignal<Vec<(u64, String, Amount)>>,
    next_item: StoredValue<u64>,
    percent: RwSignal<f64>,
    duration: RwSignal<f64>,
    ease: RwSignal<&'static str>,
    total: RwSignal<f64>,
    /// Bumped on every `setTotal` (`animationEvent`): flashes the total.
    flash: RwSignal<u64>,
    run_id: StoredValue<u64>,
    can_skip: StoredValue<bool>,
    skipped: StoredValue<bool>,
}

thread_local! {
    static STATE: std::cell::Cell<Option<State>> = const { std::cell::Cell::new(None) };
}

fn state() -> Option<State> {
    STATE.with(|s| s.get())
}

/// Set up the XP bar state; call once at startup, after the account exists.
pub fn init() {
    let s = State {
        animated_level: RwSignal::new(0.0),
        data: StoredValue::new(None),
        show_bar: RwSignal::new(false),
        show_breakdown: RwSignal::new(false),
        items: RwSignal::new(Vec::new()),
        next_item: StoredValue::new(0),
        percent: RwSignal::new(0.0),
        duration: RwSignal::new(0.0),
        ease: RwSignal::new("out(5)"),
        total: RwSignal::new(0.0),
        flash: RwSignal::new(0),
        run_id: StoredValue::new(0),
        can_skip: StoredValue::new(true),
        skipped: StoredValue::new(false),
    };
    STATE.with(|x| x.set(Some(s)));
    // Nav.tsx: on sign in and out only; XP gains animate the level through the bar
    if let Some(account) = crate::account::get() {
        let uid = Memo::new(move |_| account.user.with(|u| u.as_ref().and_then(|u| u["uid"].as_str().map(String::from))));
        Effect::new(move |_| {
            let level = match uid.get() {
                None => 0.0,
                Some(_) => account.user.with_untracked(|u| u.as_ref().map(crate::account::level).unwrap_or(0.0)),
            };
            s.animated_level.set(level);
        });
    }
}

/// `getAnimatedLevel()`.
pub fn animated_level() -> f64 {
    state().map(|s| s.animated_level.get()).unwrap_or(0.0)
}

async fn sleep(ms: f64) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms as i32);
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

/// anime.js easings as CSS: `out(p)` is `1 - (1 - t)^p`, sampled for `linear()`.
pub(crate) fn css_ease(ease: &str) -> String {
    let power = ease.strip_prefix("out(").and_then(|r| r.strip_suffix(')')).and_then(|p| p.parse::<f64>().ok());
    match power {
        Some(p) => {
            let points: Vec<String> = (0..=48).map(|i| {
                let t = i as f64 / 48.0;
                format!("{:.4}", 1.0 - (1.0 - t).powf(p))
            }).collect();
            format!("linear({})", points.join(", "))
        }
        None => "linear".into(),
    }
}

/// `element.animate(keyframes, {duration, easing, fill})`.
fn animate(el: &web_sys::Element, keyframes: &[(&str, String)], to: &[(&str, String)], duration: f64, easing: &str, fill: &str) {
    let frame = |props: &[(&str, String)]| {
        let o = js_sys::Object::new();
        for (k, v) in props {
            let _ = js_sys::Reflect::set(&o, &JsValue::from_str(k), &JsValue::from_str(v));
        }
        o
    };
    let frames = js_sys::Array::of2(&frame(keyframes), &frame(to));
    let opts = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&opts, &"duration".into(), &duration.into());
    let _ = js_sys::Reflect::set(&opts, &"easing".into(), &css_ease(easing).into());
    let _ = js_sys::Reflect::set(&opts, &"fill".into(), &fill.into());
    if let Ok(f) = js_sys::Reflect::get(el, &"animate".into()).and_then(|f| f.dyn_into::<js_sys::Function>()) {
        let _ = f.call2(el, &frames, &opts);
    }
}

/// Stop an element's running animations (`getAnimations().forEach(cancel)`).
fn cancel_animations(el: &web_sys::Element) {
    if let Ok(f) = js_sys::Reflect::get(el, &"getAnimations".into()).and_then(|f| f.dyn_into::<js_sys::Function>())
        && let Ok(list) = f.call0(el)
    {
        for a in js_sys::Array::from(&list).iter() {
            if let Ok(c) = js_sys::Reflect::get(&a, &"cancel".into()).and_then(|c| c.dyn_into::<js_sys::Function>()) {
                let _ = c.call0(&a);
            }
        }
    }
}

/// `addXp(xp, breakdown)`: `resulting_xp` is the user's xp with it added.
pub fn show(added_xp: f64, resulting_xp: f64, breakdown: Option<Value>) {
    let Some(s) = state() else { return };
    let my_id = s.run_id.get_value() + 1;
    s.run_id.set_value(my_id);
    s.data.set_value(Some((added_xp, breakdown.clone())));
    let is_stale = move || s.run_id.get_value() != my_id;
    s.skipped.set_value(false);
    s.can_skip.set_value(true);
    leptos::task::spawn_local(async move {
        let breakdown_done = StoredValue::new(true);
        if let Some(b) = breakdown {
            breakdown_done.set_value(false);
            leptos::task::spawn_local(async move {
                run_breakdown(s, b, is_stale).await;
                breakdown_done.set_value(true);
            });
            s.show_breakdown.set(true);
        } else {
            s.show_breakdown.set(false);
            s.items.set(Vec::new());
            set_total(s, added_xp);
        }
        s.show_bar.set(true);
        sleep(125.0).await;
        if is_stale() {
            return;
        }
        full_bar_animation(s, resulting_xp - added_xp, resulting_xp, is_stale).await;
        if s.skipped.get_value() {
            return;
        }
        // Promise.all with the breakdown
        while !breakdown_done.get_value() && !is_stale() {
            sleep(16.0).await;
        }
        s.can_skip.set_value(false);
        sleep(4000.0).await;
        if is_stale() || s.skipped.get_value() {
            return;
        }
        s.show_breakdown.set(false);
        sleep(1000.0).await;
        if is_stale() || s.skipped.get_value() {
            return;
        }
        s.show_bar.set(false);
    });
}

/// `skipBreakdownEvent`: restarting from the result page shows the total only.
pub fn skip_breakdown() {
    let Some(s) = state() else { return };
    if s.skipped.get_value() || !s.can_skip.get_value() {
        return;
    }
    let my_id = s.run_id.get_value();
    let Some((added_xp, breakdown)) = s.data.get_value() else { return };
    if !s.show_breakdown.get_untracked() || breakdown.is_none() {
        return;
    }
    s.skipped.set_value(true);
    s.show_breakdown.set(false);
    s.items.set(Vec::new());
    set_total(s, added_xp);
    leptos::task::spawn_local(async move {
        sleep(3000.0).await;
        if s.run_id.get_value() != my_id {
            return;
        }
        s.show_bar.set(false);
    });
}

fn set_total(s: State, value: f64) {
    s.total.set(value);
    s.flash.update(|f| *f += 1);
}

fn add_item(s: State, label: &str, amount: Amount) {
    let id = s.next_item.get_value();
    s.next_item.set_value(id + 1);
    s.items.update(|v| v.push((id, label.to_string(), amount)));
}

/// `runBreakdown`: one line every 500ms, the total following along.
async fn run_breakdown(s: State, b: Value, is_stale: impl Fn() -> bool) {
    let delay = 500.0;
    let num = |k: &str| b[k].as_f64().filter(|v| v.is_finite());
    s.items.set(Vec::new());
    let mut total = num("base").unwrap_or(0.0);
    set_total(s, total);
    add_item(s, "time typing", Amount::Number(num("base").unwrap_or(0.0)));

    // (key, label, added only when above 0)
    let mut steps: Vec<(&str, &str)> = Vec::new();
    if num("fullAccuracy").is_some() {
        steps.push(("fullAccuracy", "perfect"));
    } else if num("corrected").is_some() {
        steps.push(("corrected", "clean"));
    }
    if num("quote").is_some() {
        steps.push(("quote", "quote"));
    } else {
        steps.push(("punctuation", "punctuation"));
        steps.push(("numbers", "numbers"));
    }
    steps.extend([
        ("funbox", "funbox"),
        ("streak", "streak"),
        ("accPenalty", "accuracy penalty"),
        ("incomplete", "incomplete tests"),
        ("configMultiplier", "global multiplier"),
        ("daily", "daily bonus"),
    ]);
    for (key, label) in steps {
        let Some(v) = num(key) else { continue };
        if matches!(key, "accPenalty" | "incomplete") && v <= 0.0 {
            continue;
        }
        sleep(delay).await;
        if is_stale() || s.skipped.get_value() {
            return;
        }
        let amount = match key {
            "accPenalty" => {
                total -= v;
                Amount::Number(-v)
            }
            "configMultiplier" => {
                total *= v;
                Amount::Text(format!("x{}", js_number(v)))
            }
            _ => {
                total += v;
                Amount::Number(v)
            }
        };
        set_total(s, total);
        add_item(s, label, amount);
    }
}

/// `animateBar`.
async fn animate_bar(s: State, percent: f64, duration: f64, is_stale: &impl Fn() -> bool) {
    if is_stale() {
        return;
    }
    s.duration.set(duration);
    s.percent.set(percent);
    sleep(duration).await;
    if !is_stale() {
        s.duration.set(0.0);
    }
}

/// `fullBarAnimation`.
async fn full_bar_animation(s: State, from_xp: f64, to_xp: f64, is_stale: impl Fn() -> bool) {
    let prev = engine::xp::xp_details(from_xp);
    let new = engine::xp::xp_details(to_xp);
    let starting_level = prev.level_float;
    let ending_level = new.level_float;
    let difference = new.level_float - prev.level_float;

    animate_bar(s, prev.level_progress_percent, 0.0, &is_stale).await;
    if is_stale() {
        return;
    }
    if ending_level % 1.0 == 0.0 {
        // exact level up: to 100%, then back to 0% for the next level
        s.ease.set("out(5)");
        animate_bar(s, 100.0, 1000.0, &is_stale).await;
        if is_stale() {
            return;
        }
        s.animated_level.set(ending_level.floor());
        animate_bar(s, 0.0, 0.0, &is_stale).await;
    } else if starting_level.floor() == ending_level.floor() {
        s.ease.set("out(5)");
        animate_bar(s, new.level_progress_percent, 1000.0, &is_stale).await;
    } else {
        // levels gained: a quick fill for each one
        let quick_speed = (1000.0 / difference).min(200.0);
        let mut to_animate = difference;
        let mut first_one_done = false;
        let mut decrement = 1.0 - starting_level % 1.0;
        let mut current_level = starting_level.floor();
        s.ease.set("linear");
        loop {
            if is_stale() {
                return;
            }
            if first_one_done {
                animate_bar(s, 0.0, 0.0, &is_stale).await;
                decrement = 1.0;
            }
            animate_bar(s, 100.0, quick_speed, &is_stale).await;
            current_level += 1.0;
            s.animated_level.set(current_level);
            to_animate -= decrement;
            first_one_done = true;
            if to_animate <= 1.0 {
                break;
            }
        }
        if is_stale() {
            return;
        }
        animate_bar(s, 0.0, 0.0, &is_stale).await;
        if is_stale() {
            return;
        }
        s.ease.set("out(5)");
        animate_bar(s, new.level_progress_percent, 1000.0, &is_stale).await;
    }
}

/// A number as JavaScript prints it.
fn js_number(v: f64) -> String {
    js_sys::Number::from(v).to_string_with_radix(10).map(String::from).unwrap_or_default()
}

/// `AnimeShow`: fades its content in and out (125ms), unmounting it once hidden.
#[component]
pub(crate) fn FadeShow(#[prop(into)] when: Signal<bool>, #[prop(optional)] class: &'static str, children: ChildrenFn) -> impl IntoView {
    let mounted = RwSignal::new(when.get_untracked());
    let node: NodeRef<leptos::html::Div> = NodeRef::new();
    Effect::new(move |prev: Option<bool>| {
        let show = when.get();
        if show {
            mounted.set(true);
            // shown again while fading out
            if prev == Some(false) && let Some(el) = node.get_untracked() {
                cancel_animations(&el);
                animate(&el, &[("opacity", "0".into())], &[("opacity", "1".into())], 125.0, "out(2)", "none");
            }
        } else if let Some(el) = node.get_untracked() {
            animate(&el, &[("opacity", "1".into())], &[("opacity", "0".into())], 125.0, "out(2)", "forwards");
            // the component may be gone by then
            let cb = Closure::once_into_js(move || {
                if when.try_get_untracked() == Some(false) {
                    mounted.try_set(false);
                }
            });
            let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 125);
        } else {
            mounted.set(false);
        }
        show
    });
    // fade in on mount
    Effect::new(move |_| {
        if let Some(el) = node.get() {
            animate(&el, &[("opacity", "0".into())], &[("opacity", "1".into())], 125.0, "out(2)", "none");
        }
    });
    view! {
        <Show when=move || mounted.get()>
            <div node_ref=node class=class>{children()}</div>
        </Show>
    }
}

/// A breakdown line: slides in from the right (`marginRight: 10 -> 0`).
#[component]
fn BreakdownItem(label: String, amount: Amount) -> impl IntoView {
    let node: NodeRef<leptos::html::Div> = NodeRef::new();
    Effect::new(move |_| {
        if let Some(el) = node.get() {
            animate(
                &el,
                &[("opacity", "0".into()), ("marginRight", "10px".into())],
                &[("opacity", "1".into()), ("marginRight", "0px".into())],
                125.0,
                "out(2)",
                "none",
            );
        }
    });
    let (class, text) = match amount {
        Amount::Text(t) => ("text-main", t),
        Amount::Number(n) if n < 0.0 => ("text-error", js_number(n)),
        Amount::Number(n) => ("text-main", format!("+{}", js_number(n))),
    };
    view! {
        <div node_ref=node class="flex justify-end gap-4 px-2 text-xs">
            <span class="w-max text-text">{label}</span>
            <span class=class>{text}</span>
        </div>
    }
}

/// `AccountXpBar`: goes in a `relative` box under the account button.
#[component]
pub fn AccountXpBar() -> impl IntoView {
    let s = state().expect("xp bar state");
    let ui = use_context::<crate::view_model::Ui>().unwrap();
    let focus = move || ui.focus_mode.get();
    let total_ref: NodeRef<leptos::html::Div> = NodeRef::new();
    // animationEvent: a random scale and tilt that settles over 2s
    Effect::new(move |_| {
        s.flash.track();
        let Some(el) = total_ref.get() else { return };
        let rand = (js_sys::Math::random() * 2.0 - 1.0) / 4.0;
        let rand2 = (js_sys::Math::random() + 1.0) / 2.0;
        cancel_animations(&el);
        animate(
            &el,
            &[("transform", format!("rotate({}deg) scale({})", 10.0 * rand, 1.0 + 0.5 * rand2))],
            &[("transform", "rotate(0deg) scale(1)".into())],
            2000.0,
            "out(5)",
            "none",
        );
    });
    view! {
        <FadeShow when=Signal::derive(move || s.show_bar.get() && !focus())>
            <div class="absolute top-full right-0 mt-1 w-full">
                <div class="text-[0.5em]">
                    <div class="h-[0.5em] flex-1 rounded bg-sub-alt">
                        <div style:width=move || format!("{}%", s.percent.get())
                            style:transition=move || format!("width {}ms {}", s.duration.get(), css_ease(s.ease.get()))>
                            <div class="h-[0.5em] rounded bg-main"></div>
                        </div>
                    </div>
                </div>
            </div>
        </FadeShow>
        <div class="absolute top-full right-0 mt-2 grid min-w-full justify-end rounded-b text-right text-sm backdrop-blur-sm">
            <FadeShow when=Signal::derive(move || s.show_bar.get() && !focus())>
                <div node_ref=total_ref class="w-max justify-self-end p-2 text-base font-bold text-main">
                    "+" {move || js_number(s.total.get())}
                </div>
            </FadeShow>
            <FadeShow when=Signal::derive(move || s.show_breakdown.get() && !focus()) class="mb-2">
                <For each=move || s.items.get() key=|(id, _, _)| *id let:item>
                    <BreakdownItem label=item.1 amount=item.2/>
                </For>
            </FadeShow>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::css_ease;

    #[test]
    fn out_easing_samples_the_curve() {
        let e = css_ease("out(2)");
        let points: Vec<f64> = e.trim_start_matches("linear(").trim_end_matches(')').split(", ").map(|p| p.parse().unwrap()).collect();
        assert_eq!(points.len(), 49);
        assert_eq!((points[0], points[48]), (0.0, 1.0));
        assert_eq!(points[24], 0.75);
        assert!(points.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn other_easings_fall_back_to_linear() {
        assert_eq!(css_ease("linear"), "linear");
        assert_eq!(css_ease("out(x)"), "linear");
    }
}
