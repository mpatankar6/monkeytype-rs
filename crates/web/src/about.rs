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
    let stat = |title: &'static str| view! {
        <div class="aboutStat">
            <div class="title">{title}</div>
            <div class="value">"-"</div>
            <div class="sub">"-"</div>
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
                {stat("total tests started")}
                {stat("total typing time")}
                {stat("total tests completed")}
            </section>
            <section class="histogram">
                <div class="histogramChart"></div>
                <div class="histogramNote">"distribution of time 60 leaderboard results (wpm) "<br/>" total results"</div>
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
