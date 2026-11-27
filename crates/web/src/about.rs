//! Port of `components/pages/AboutPage.tsx`.

use leptos::prelude::*;

use crate::{controller, view_model::Ui};

fn h2(id: &'static str, icon: &'static str, text: &'static str) -> impl IntoView {
    view! { <h2 id=id class="aboutH2"><i class=format!("{icon} fas")></i>{text}</h2> }
}

fn h3(icon: &'static str, text: &'static str) -> impl IntoView {
    view! { <h3 class="aboutH3"><i class=format!("{icon} fas")></i>{text}</h3> }
}

fn names(list: RwSignal<Option<Vec<String>>>) -> impl IntoView {
    view! {
        <div class="nameGrid">
            {move || list.get().unwrap_or_default().into_iter().map(|n| view! { <div>{n}</div> }).collect_view()}
        </div>
    }
}

#[component]
pub fn AboutPage() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let contributors = RwSignal::new(None::<Vec<String>>);
    let supporters = RwSignal::new(None::<Vec<String>>);
    for (file, sig) in [("contributors.json", contributors), ("supporters.json", supporters)] {
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(text) = controller::fetch_text(file).await {
                sig.set(serde_json::from_str(&text).ok());
            }
        });
    }
    let quick_restart = move || match ui.config.with(|c| c.quick_restart) {
        engine::config::QuickRestart::Off => "tab > enter",
        engine::config::QuickRestart::Tab => "tab",
        engine::config::QuickRestart::Esc => "escape",
        engine::config::QuickRestart::Enter => "enter",
    };
    let commandline = move || if ui.config.with(|c| c.quick_restart == engine::config::QuickRestart::Esc) { "tab" } else { "escape" };
    let is_mac = web_sys::window().and_then(|w| w.navigator().user_agent().ok()).is_some_and(|ua| ua.contains("Mac"));
    // getTypingStatsQueryOptions: (text, subText) per stat
    let typing_stats = RwSignal::new(None::<[(String, String); 3]>);
    let histogram = RwSignal::new(None::<Vec<Bucket>>);
    leptos::task::spawn_local(async move {
        let (status, body) = crate::account::call("GET", "/public/typingStats", None).await;
        if status == 200 {
            typing_stats.set(Some(typing_stats_display(&body["data"])));
        } else {
            ui.notify_error(format!("Failed to get global typing stats: {}", body["message"].as_str().unwrap_or("")));
        }
    });
    leptos::task::spawn_local(async move {
        let (status, body) = crate::account::call("GET", "/public/speedHistogram?language=english&mode=time&mode2=60", None).await;
        if status == 200 {
            histogram.set(Some(buckets(&body["data"])));
        } else {
            ui.notify_error(format!("Failed to get global speed stats for histogram: {}", body["message"].as_str().unwrap_or("")));
        }
    });
    let stat = move |title: &'static str, i: usize| view! {
        <div class="aboutStat">
            <div class="title">{title}</div>
            <div class="value">{move || typing_stats.with(|s| s.as_ref().map(|s| s[i].0.clone()).unwrap_or_else(|| "-".into()))}</div>
            <div class="sub">{move || typing_stats.with(|s| s.as_ref().map(|s| s[i].1.clone()).unwrap_or_else(|| "-".into()))}</div>
        </div>
    };
    let big_button = |text: &'static str, icon: &'static str, href: Option<&'static str>| match href {
        Some(h) => view! { <a class="button aboutButton" href=h target="_blank" rel="noreferrer noopener"><i class=icon></i>{text}</a> }.into_any(),
        None => view! {
            <button class="button aboutButton" on:click=move |_| crate::modals::show(
                if text == "support" { crate::modals::ModalId::Support } else { crate::modals::ModalId::Contact }
            )><i class=icon></i>{text}</button>
        }.into_any(),
    };
    let credit = |text: &'static str, href: &'static str, rest: &'static str| view! {
        <p><a class="textButton creditLink" href=href target="_blank" rel="noreferrer noopener">{text}</a>{rest}</p>
    };
    view! {
        <div id="pageAbout" class="page pageAbout">
            <section class="created">
                "Created with love by Miodec."<br/>
                <a href="#supporters_title">"Supported"</a>" and "<a href="#contributors_title">"expanded"</a>" by many awesome people."<br/>
                "Launched on 15th of May, 2020."
            </section>
            <section class="aboutStats">
                {stat("total tests started", 0)}
                {stat("total typing time", 1)}
                {stat("total tests completed", 2)}
            </section>
            <section class="histogram">
                <SpeedHistogram buckets=histogram/>
                <div class="histogramNote">
                    "distribution of time 60 leaderboard results (wpm) "<br/>
                    {move || histogram.with(|h| h.as_ref().map(|h| {
                        let m = number_with_magnitude(h.iter().map(|b| b.count).sum());
                        format!("{} {}", engine::format::js_number_to_string(m.1), m.2)
                    }).unwrap_or_default())}
                    " total results"
                </div>
            </section>
            <section>
                {h2("", "fa-info-circle", "about")}
                <p>
                    "Monkeytype is a minimalistic and customizable typing test. It features many test modes, an account system to save your typing speed history, and user-configurable features such as themes, sounds, a smooth caret, and more. Monkeytype attempts to emulate the experience of natural keyboard typing during a typing test, by unobtrusively presenting the text prompts and displaying typed characters in-place, providing straightforward, real-time feedback on typos, speed, and accuracy."
                    <br/><br/>
                    "Test yourself in various modes, track your progress and improve your speed."
                </p>
            </section>
            <section>
                {h3("fa-align-left", "word set")}
                <p>"By default, this website uses the most common 200 words in the English language to generate its tests. You can change to an expanded set (1000 most common words) in the options, or change the language entirely."</p>
            </section>
            <section>
                {h3("fa-keyboard", "keybinds")}
                <p>
                    "You can use "<kbd>{quick_restart}</kbd>" to restart the typing test. Open the command line by pressing "
                    <kbd>{commandline}</kbd>"\u{a0}or\u{a0}"<kbd>{if is_mac { "shift + cmd + p" } else { "shift + ctrl + p" }}</kbd>
                    " - there you can access all the functionality you need without touching your mouse."
                </p>
            </section>
            <section>
                {h3("fa-list-ol", "stats")}
                <dl class="aboutDl">
                    <dt>"wpm"</dt><dd>"- total number of characters in the correctly typed words (including spaces), divided by 5 and normalised to 60 seconds."</dd>
                    <dt>"raw wpm"</dt><dd>" - calculated just like wpm, but also includes incorrect words."</dd>
                    <dt>"acc"</dt><dd>" - percentage of correctly pressed keys."</dd>
                    <dt>"char"</dt><dd>"- correct characters / incorrect characters. Calculated after the test has ended."</dd>
                    <dt>"consistency"</dt><dd>"- based on the variance of your raw wpm. Closer to 100% is better. Calculated using the coefficient of variation of raw wpm and mapped onto a scale from 0 to 100."</dd>
                </dl>
            </section>
            <section>
                {h3("fa-chart-area", "results screen")}
                <p>"After completing a test you will be able to see your wpm, raw wpm, accuracy, character stats, test length, leaderboards info and test info (you can hover over some values to get floating point numbers). You can also see a graph of your wpm and raw over the duration of the test. Remember that the wpm line is a global average, while the raw wpm line is a local, momentary value (meaning if you stop, the value is 0)."</p>
            </section>
            <section>
                {h3("fa-bug", "bug report or feature request")}
                <p>"If you encounter a bug, or have a feature request - join the Discord server, send me an email, a direct message on Twitter or create an issue on GitHub."</p>
            </section>
            <div></div>
            <section>
                {h2("", "fa-life-ring", "support")}
                <p>"Thanks to everyone who has supported this project. It would not be possible without you and your continued support."</p>
                <div class="aboutButtons single">{big_button("support", "fa-donate fas", None)}</div>
            </section>
            <div></div>
            <section>
                {h2("", "fa-envelope", "contact")}
                <p>"If you encounter a bug, have a feature request or just want to say hi - here are the different ways you can contact me directly."</p>
                <div class="aboutButtons">
                    {big_button("mail", "fa-envelope fas", None)}
                    {big_button("twitter", "fa-twitter fab", Some("https://x.com/monkeytype"))}
                    {big_button("discord", "fa-discord fab", Some("https://discord.gg/monkeytype"))}
                    {big_button("github", "fa-github fab", Some("https://github.com/monkeytypegame/monkeytype"))}
                </div>
            </section>
            <div></div>
            <section>
                {h2("", "fa-users", "credits")}
                {credit("Montydrei", "https://www.reddit.com/user/montydrei", "for the name suggestion")}
                {credit("Everyone", "https://www.reddit.com/r/MechanicalKeyboards/comments/gc6wx3/experimenting_with_a_completely_new_type_of/", "who provided valuable feedback on the original reddit post for the prototype of this website")}
                {credit("Supporters", "#supporters_title", "who helped financially by donating, enabling optional ads or buying merch")}
                {credit("Contributors", "https://github.com/monkeytypegame/monkeytype/graphs/contributors", "on GitHub that have helped with implementing various features, adding themes and more")}
            </section>
            <div></div>
            <section>
                {h2("supporters_title", "fa-hand-holding-usd", "top supporters")}
                {names(supporters)}
            </section>
            <div></div>
            <section>
                {h2("contributors_title", "fa-code-branch", "contributors")}
                {names(contributors)}
            </section>
        </div>
    }
}

/// `getNumberWithMagnitude`: (rounded, roundedTo2, orderOfMagnitude).
fn number_with_magnitude(num: f64) -> (f64, f64, &'static str) {
    const UNITS: [&str; 12] =
        ["", "thousand", "million", "billion", "trillion", "quadrillion", "quintillion", "sextillion", "septillion", "octillion", "nonillion", "decillion"];
    let mut n = num;
    let mut i = 0;
    while n >= 1000.0 {
        n /= 1000.0;
        i += 1;
    }
    (engine::js::math_round(n), engine::js::round_to2(n), UNITS.get(i).copied().unwrap_or("unknown"))
}

/// `fetchTypingStats`: tests started, years typed and tests completed, as
/// (text, subText).
fn typing_stats_display(data: &serde_json::Value) -> [(String, String); 3] {
    let n = engine::format::js_number_to_string;
    let magnitude = |v: f64| {
        let (rounded, to2, unit) = number_with_magnitude(v);
        (n(if rounded < 10.0 { to2 } else { rounded }), unit.to_string())
    };
    // intervalToDuration({start: 0, end}).years, left out when zero
    let seconds = engine::js::math_round(data["timeTyping"].as_f64().unwrap_or(0.0));
    let start = js_sys::Date::new(&0.0.into());
    let end = js_sys::Date::new(&(seconds * 1000.0).into());
    let mut years = end.get_full_year() as i64 - start.get_full_year() as i64;
    let later_in_year = |d: &js_sys::Date| (d.get_month(), d.get_date(), d.get_hours(), d.get_minutes(), d.get_seconds());
    if later_in_year(&end) < later_in_year(&start) {
        years -= 1;
    }
    [
        magnitude(data["testsStarted"].as_f64().unwrap_or(0.0)),
        (if years > 0 { years.to_string() } else { String::new() }, "years".into()),
        magnitude(data["testsCompleted"].as_f64().unwrap_or(0.0)),
    ]
}

#[derive(Clone, Debug, PartialEq)]
struct Bucket {
    label: String,
    count: f64,
    top_percentage: Option<String>,
}

/// `fetchSpeedHistogram`: buckets in order with the gaps filled in.
fn buckets(data: &serde_json::Value) -> Vec<Bucket> {
    let Some(o) = data.as_object() else { return Vec::new() };
    let sum: f64 = o.values().filter_map(serde_json::Value::as_f64).sum();
    let mut keys: Vec<i64> = o.keys().filter_map(|k| k.parse().ok()).collect();
    keys.sort();
    let mut top = 100.0;
    let mut out = Vec::new();
    for (i, bucket) in keys.iter().enumerate() {
        let count = o[&bucket.to_string()].as_f64().unwrap_or(0.0);
        top -= count / sum * 100.0;
        out.push(Bucket {
            label: format!("{bucket} - {}", bucket + 9),
            count,
            top_percentage: (top > 0.01).then(|| format!("top {}%", engine::js::to_fixed(top, 2))),
        });
        if let Some(next) = keys.get(i + 1) {
            let mut j = bucket + 10;
            while j < *next {
                out.push(Bucket { label: format!("{j} - {}", j + 9), count: 0.0, top_percentage: None });
                j += 10;
            }
        }
    }
    out
}

/// Chart.js's default tick label: the number with thousands separators.
fn with_commas(v: f64) -> String {
    let s = engine::format::js_number_to_string(v);
    let (int, frac) = s.split_once('.').map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
    let digits: Vec<char> = int.chars().collect();
    let mut out = String::new();
    for (i, c) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(*c);
    }
    match frac {
        Some(f) => format!("{out}.{f}"),
        None => out,
    }
}

/// The speed histogram (a Chart.js bar chart upstream): bars of at least
/// 2px, rotated labels that are skipped when they don't fit, and a tooltip
/// per column.
#[component]
fn SpeedHistogram(buckets: RwSignal<Option<Vec<Bucket>>>) -> impl IntoView {
    use leptos::ev;
    let el = NodeRef::<leptos::html::Div>::new();
    let width = RwSignal::new(0.0);
    let measure = move || {
        if let Some(e) = el.get_untracked() {
            width.set(e.client_width() as f64);
        }
    };
    Effect::new(move |_| {
        if el.get().is_some() {
            measure();
        }
    });
    let handle = window_event_listener(ev::resize, move |_| measure());
    on_cleanup(move || handle.remove());
    let hover = RwSignal::new(None::<usize>);
    // layout in px, measured against monkeytype.com: 192px tall, the y axis
    // title and ticks on the left, half a tick label above the plot
    const HEIGHT: f64 = 192.0;
    const LEFT: f64 = 78.0;
    const TOP: f64 = 12.0;
    const CHAR: f64 = 7.2;
    let layout = Memo::new(move |_| {
        let list = buckets.get().unwrap_or_default();
        let n = list.len().max(1) as f64;
        let plot_w = (width.get() - LEFT - 8.0).max(1.0);
        let slot = plot_w / n;
        let label_w = list.iter().map(|b| b.label.chars().count()).max().unwrap_or(0) as f64 * CHAR;
        // labelRotation: up to 50 degrees when the labels don't fit
        let rot = if label_w + 6.0 > slot { (18.0 / slot).min(1.0).asin().to_degrees().min(50.0) } else { 0.0 };
        let (sin, cos) = (rot.to_radians().sin(), rot.to_radians().cos());
        let axis_h = label_w * sin + 12.0 * cos + 16.0;
        let plot_h = HEIGHT - TOP - axis_h;
        // the x axis: _tickSize with autoSkipPadding 20 (the label height
        // calibrated against monkeytype.com, which shows every second label)
        let (w, h) = (label_w + 20.0, 11.0 + 20.0);
        let tick_size = if rot == 0.0 { w } else if h * cos > w * sin { w / cos } else { h / sin };
        let shown: Vec<usize> = crate::app::chartjs_skip_every((0..list.len()).collect(), plot_w / tick_size);
        let max = list.iter().map(|b| b.count).fold(0.0, f64::max);
        let all_ticks = crate::app::chartjs_ticks_step(0.0, max, plot_h, Some(10.0), None);
        let top = all_ticks.last().copied().unwrap_or(1.0).max(f64::MIN_POSITIVE);
        let y_ticks = crate::app::chartjs_skip(all_ticks, plot_h);
        (list, rot, axis_h, plot_h, shown, top, y_ticks)
    });
    view! {
        <div node_ref=el class="resultChartWrapper accountChart speedHistogram" style=format!("height: {HEIGHT}px")>
            <div class="yTitle">"Users"</div>
            {move || {
                let (list, rot, axis_h, plot_h, shown, top, y_ticks) = layout.get();
                let n = list.len().max(1) as f64;
                let pct = move |i: f64| 100.0 * i / n;
                view! {
                    <div class="plot" style=format!("inset: {TOP}px 8px {axis_h}px {LEFT}px") on:mouseleave=move |_| hover.set(None)>
                        {y_ticks.into_iter().map(|t| {
                            let y = 100.0 * (1.0 - t / top);
                            view! {
                                <div class="gridLine" style:top=format!("{y}%")></div>
                                <div class="tick left" style:top=format!("{y}%")>{with_commas(t)}</div>
                            }
                        }).collect_view()}
                        {shown.iter().map(|i| view! {
                            <div class="vGridLine" style:left=format!("{}%", pct(*i as f64))></div>
                        }).collect_view()}
                        {list.iter().enumerate().map(|(i, b)| {
                            let h = (plot_h * b.count / top).max(2.0);
                            let tooltip = match &b.top_percentage {
                                Some(t) => format!("{}\nUsers: {}\n{t}", b.label, with_commas(b.count)),
                                None => format!("{}\nUsers: {}", b.label, with_commas(b.count)),
                            };
                            let label = shown.contains(&i).then(|| {
                                let style = if rot > 0.0 {
                                    format!("left: {}%; transform-origin: 100% 0; transform: translateX(-100%) rotate(-{rot}deg)", pct(i as f64 + 0.5))
                                } else {
                                    format!("left: {}%", pct(i as f64 + 0.5))
                                };
                                view! { <div class="tick bottom" style=style>{b.label.clone()}</div> }
                            });
                            view! {
                                <div class="column" style:left=format!("{}%", pct(i as f64)) style:width=format!("{}%", pct(1.0))
                                    on:mouseenter=move |_| hover.set(Some(i))></div>
                                <div class="bar" style:left=format!("{}%", pct(i as f64 + 0.14)) style:width=format!("{}%", pct(0.72))
                                    style:height=format!("{h}px")></div>
                                {label}
                                <Show when=move || hover.get() == Some(i)>
                                    <div class="chartTooltip" style:left=format!("{}%", pct(i as f64 + 0.5)) style:top=format!("{}px", plot_h - h)>{tooltip.clone()}</div>
                                </Show>
                            }
                        }).collect_view()}
                    </div>
                }
            }}
        </div>
    }
}
