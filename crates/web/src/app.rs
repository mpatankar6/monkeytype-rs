#![allow(unused_parens)] // the view! macro needs parentheses around complex attribute values
//! The page: header, test config bar, the test, the result, footer.

use engine::config::{Config, Mode};
use leptos::{ev, prelude::*};
use wasm_bindgen::JsCast;

use crate::{
    controller::{self, focus_input},
    view_model::*,
};

/// A theme's bg, main, sub and text colors, for its bubbles.
fn theme_bubble_colors(name: &str) -> Option<(String, String, String, String)> {
    crate::theme::preset_colors(name).map(|c| (c[0].clone(), c[1].clone(), c[3].clone(), c[5].clone()))
}

fn document() -> web_sys::Document {
    web_sys::window().and_then(|w| w.document()).expect("document")
}

/// `convertRemToPixels`.
fn rem_to_px(rem: f64) -> f64 {
    let size = document()
        .document_element()
        .and_then(|e| window().get_computed_style(&e).ok().flatten())
        .and_then(|s| s.get_property_value("font-size").ok())
        .and_then(|s| s.trim_end_matches("px").parse::<f64>().ok())
        .unwrap_or(16.0);
    rem * size
}

#[component]
pub fn App() -> impl IntoView {
    let ui = Ui::new();
    provide_context(ui);
    crate::loading_page::init();
    let account = crate::account::Account::new();
    account.register(ui);
    provide_context(account);
    crate::tags::init();
    crate::profile::init();
    crate::account_settings::init();
    crate::version_history::init();
    crate::alerts::init();
    crate::banners::init();
    crate::the_rest::init();
    crate::quotes_ui::init();
    crate::challenges::init(ui);
    crate::xp_bar::init();
    // boot.ts: the offline banner (the merch banner is left out of this remake)
    crate::banners::init_connection();

    crate::theme::init(ui);
    crate::tts::init(ui);
    // Funbox.tsx: body classes and funbox stylesheets
    Effect::new(move |_| {
        let funbox = ui.config.with(|c| c.funbox.clone());
        let screenshotting = ui.screenshotting.get();
        let Some(body) = document().body() else { return };
        let classes: Vec<String> = engine::funbox::effects::body_classes(&funbox, &funbox, screenshotting);
        // crt mode: its stylesheet and the scanline, on every page
        let crt = funbox.iter().any(|f| f == "crt") && !screenshotting;
        for id in ["globalFunBoxTheme", "scanline"] {
            if let Some(el) = document().get_element_by_id(id) {
                el.remove();
            }
        }
        if crt {
            if let (Some(head), Ok(link)) = (document().head(), document().create_element("link")) {
                let _ = link.set_attribute("rel", "stylesheet");
                link.set_id("globalFunBoxTheme");
                let _ = link.set_attribute("href", "funbox/crt.css");
                let _ = head.append_child(&link);
            }
            if let Ok(line) = document().create_element("div") {
                line.set_id("scanline");
                let _ = body.append_child(&line);
            }
        }
        let keep: Vec<String> = body.class_name().split_whitespace()
            .filter(|c| !c.starts_with("fb-") && *c != "ignore-reduced-motion" && *c != "crtmode")
            .map(String::from).collect();
        body.set_class_name(&keep.into_iter().chain(classes).collect::<Vec<_>>().join(" "));
        if let Ok(old) = document().query_selector_all("link[data-funbox]") {
            for i in 0..old.length() {
                if let Some(n) = old.item(i).and_then(|n| n.dyn_into::<web_sys::Element>().ok()) { n.remove(); }
            }
        }
        if let Some(head) = document().head() {
            for name in &funbox {
                if let Some(href) = engine::funbox::effects::css_file(name) {
                    if let Ok(link) = document().create_element("link") {
                        let _ = link.set_attribute("rel", "stylesheet");
                        let _ = link.set_attribute("href", &href);
                        let _ = link.set_attribute("data-funbox", name);
                        let _ = head.append_child(&link);
                    }
                }
            }
        }
    });
    // components/core/Font.tsx: --font from the local font or the config,
    // then the language's preferred font
    Effect::new(move |_| {
        let font = if ui.local_font.with(|f| f.is_some()) {
            "LOCALCUSTOM".to_string()
        } else {
            ui.config.with(|c| c.font_family.clone())
        };
        let mut fonts = vec![format!("\"{}\"", font.replace('_', " "))];
        if let Some(p) = ui.preferred_font.get() {
            fonts.push(format!("\"{}\"", p.replace('_', " ")));
        }
        fonts.extend(["\"Roboto Mono\"".to_string(), "\"Vazirharf\"".to_string(), "monospace".to_string()]);
        let fonts = fonts.join(",");
        if let Some(root) = document().document_element().and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()) {
            let _ = root.style().set_property("--font", &fonts);
        }
    });

    // Font.tsx: the uploaded local font's @font-face
    Effect::new(move |_| {
        let doc = document();
        let existing = doc.get_element_by_id("localFontFace");
        match ui.local_font.get() {
            Some(url) => {
                let el = existing.unwrap_or_else(|| {
                    let el = doc.create_element("style").expect("style");
                    el.set_id("localFontFace");
                    if let Some(head) = doc.head() {
                        let _ = head.append_child(&el);
                    }
                    el
                });
                el.set_text_content(Some(&format!(
                    "@font-face {{ font-family: LOCALCUSTOM; src: url({url}); font-weight: 400; font-style: normal; font-display: block; }}"
                )));
            }
            None => {
                if let Some(el) = existing {
                    el.remove();
                }
            }
        }
    });

    // boot after the first render so the textarea exists
    // a timeout, not an animation frame: frames pause while the tab is hidden
    let _ = set_timeout(move || controller::boot(ui), std::time::Duration::ZERO);

    // typing anywhere focuses the test; resizes re-lay out the words
    let konami = std::cell::RefCell::new(engine::hotkeys::Sequence::new(&engine::hotkeys::KONAMI));
    let _ = window_event_listener(ev::keydown, move |e: web_sys::KeyboardEvent| {
        // konami.ts; like tanstack, keys typed into inputs don't count
        let typing = e.target().and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok()).is_some_and(|el| {
            matches!(el.tag_name().as_str(), "INPUT" | "TEXTAREA" | "SELECT") || el.is_content_editable()
        });
        if !typing {
            let modified = e.ctrl_key() || e.alt_key() || e.meta_key() || e.shift_key();
            if konami.borrow_mut().feed(&e.key(), modified, e.repeat(), js_sys::Date::now()) {
                let _ = window().open_with_url_and_target("https://keymash.io/", "_blank");
            }
        }
        let target_is_input = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|el| matches!(el.tag_name().as_str(), "INPUT" | "TEXTAREA" | "BUTTON" | "SELECT"));
        if !target_is_input && ui.page.get_untracked() == Page::Test && e.key().chars().count() == 1 {
            focus_input();
        }
        if !target_is_input && e.key() == "Tab" && controller::hotkey_action(&e).is_none() {
            if let Some(b) = document().get_element_by_id("restartTestButton") {
                e.prevent_default();
                let _ = b.dyn_into::<web_sys::HtmlElement>().map(|b| b.focus());
            }
        }
    });
    let _ = window_event_listener(ev::resize, move |_| controller::relayout());
    // states/modifiers.ts: isCapsLockOn()
    let caps = move |e: web_sys::KeyboardEvent| {
        let on = e.get_modifier_state("CapsLock");
        if ui.caps_lock.get_untracked() != on {
            ui.caps_lock.set(on);
        }
    };
    let _ = window_event_listener(ev::keydown, caps);
    let _ = window_event_listener(ev::keyup, caps);
    // FocusModeExit: leave focus mode when the mouse moves more than 3px
    let _ = window_event_listener(ev::mousemove, move |e: web_sys::MouseEvent| {
        if ui.focus_mode.get_untracked() && (e.movement_x().abs() > 3 || e.movement_y().abs() > 3) {
            ui.set_focus_mode(false);
        }
    });
    let _ = window_event_listener(ev::popstate, move |_| controller::on_popstate());
    Effect::new(move |_| controller::sync_url(ui.page.get()));

    // command line: esc (unless esc is quick restart) or ctrl/cmd + shift + p
    let cl = CommandLineState::new();
    provide_context(cl);
    // opening the command line leaves focus mode
    Effect::new(move |_| {
        if cl.open.get() {
            ui.set_focus_mode(false);
        }
    });
    provide_context(CommandLineOpener(std::sync::Arc::new(move |key: &str| cl.show_subgroup(ui, key))));
    // states/test.ts keymapLayoutObject: fetch the keymap's layout
    Effect::new(move |_| {
        let (on, name, mirrored) = ui.config.with(|c| {
            (
                c.keymap_mode != engine::config::KeymapMode::Off,
                crate::keymap::keymap_layout_name(c).0,
                c.funbox.iter().any(|f| f == "layout_mirror"),
            )
        });
        if !on {
            return;
        }
        wasm_bindgen_futures::spawn_local(async move {
            let Ok(text) = controller::fetch_text(&format!("layouts/{name}.json")).await else {
                ui.notify_error(format!("Failed to load keymap layout {name}"));
                return;
            };
            if let Ok(layout) = serde_json::from_str::<crate::keymap::LayoutObject>(&text) {
                ui.keymap_layout.set(Some(if mirrored { layout.mirrored() } else { layout }));
            }
        });
    });
    let custom_text_open = RwSignal::new(false);
    provide_context(CustomTextOpen(custom_text_open));
    provide_context(crate::modals::CustomTextChain::register(custom_text_open));
    let simple_modal = crate::simple_modal::SimpleModalState(RwSignal::new(None));
    crate::simple_modal::register(simple_modal);
    provide_context(simple_modal);
    // input/hotkeys: quick restart, and the command line on esc (tab when
    // esc restarts) or ctrl/cmd + shift + p
    let _ = window_event_listener(ev::keydown, move |e: web_sys::KeyboardEvent| {
        if controller::on_hotkey(&e) && !cl.open.get_untracked() {
            cl.show();
        }
    });

    view! {
        <crate::banners::Banners/>
        <div id="app" class="content-grid" style:padding-top=move || format!("{}px", crate::banners::offset_top() + rem_to_px(2.0))>
            <Header/>
            <main class="pageTest">
                {move || if crate::loading_page::covering() { view! { <crate::loading_page::LoadingPage/> }.into_any() } else { match ui.page.get() {
                    Page::Test => view! { <TestPage/> }.into_any(),
                    Page::Result => view! { <ResultPage/> }.into_any(),
                    Page::Settings => view! { <crate::settings::SettingsPage/> }.into_any(),
                    Page::About => view! { <crate::about::AboutPage/> }.into_any(),
                    Page::Login => view! { <crate::account::LoginPage/> }.into_any(),
                    Page::Account => view! { <crate::account_page::AccountPage/> }.into_any(),
                    Page::Leaderboards => view! { <crate::leaderboards::LeaderboardPage/> }.into_any(),
                    Page::Profile => view! { <crate::profile::ProfilePage/> }.into_any(),
                    Page::ProfileSearch => view! { <crate::profile::ProfileSearchPage/> }.into_any(),
                    Page::AccountSettings => view! { <crate::account_settings::AccountSettingsPage/> }.into_any(),
                    Page::Friends => view! { <crate::friends::FriendsPage/> }.into_any(),
                }}}
            </main>
            <Footer/>
            <Notifications/>
            <CommandLine/>
            <CustomTextModal/>
            <CustomBackground/>
            <crate::simple_modal::SimpleModal/>
            <crate::modals::Modals/>
            <crate::the_rest::TheRestModal/>
            <crate::quotes_ui::QuoteRateModal/>
            <crate::quotes_ui::QuoteReportModal/>
            <crate::quotes_ui::QuoteSubmitModal/>
            <crate::quotes_ui::QuoteApproveModal/>
            <crate::overlays::Overlays/>
            <crate::overlays::LoaderBar/>
            <crate::last_result::LastSignedOutResultModal/>
            <crate::tags::TagModals/>
            <crate::account_settings::AccountSettingsModals/>
            <crate::version_history::VersionHistoryModal/>
            <crate::alerts::AlertsModal/>
            <crate::profile::EditProfileModal/>
            <crate::profile::UserReportModal/>
            <ScrollToTop/>
            // Overlays.tsx: the touch-device command line button
            <button type="button" id="commandLineMobileButton" tabindex="-1" on:click=move |_| cl.show()>
                <i class="fa-terminal fas"></i>
            </button>
        </div>
    }
}

/// `footer/ScrollToTop.tsx`.
#[component]
fn ScrollToTop() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let visible = RwSignal::new(false);
    let handle = window_event_listener(ev::scroll, move |_| {
        let y = web_sys::window().and_then(|w| w.scroll_y().ok()).unwrap_or(0.0);
        visible.set(y > 100.0);
    });
    on_cleanup(move || handle.remove());
    let hidden = move || matches!(ui.page.get(), Page::Test | Page::Result) || !visible.get();
    view! {
        <div class="contentGrid scrollToTop">
            <button type="button" tabindex="-1" class:invisibleButton=hidden on:click=move |_| {
                visible.set(false);
                if let Some(w) = web_sys::window() {
                    let opts = web_sys::ScrollToOptions::new();
                    opts.set_top(0.0);
                    opts.set_behavior(web_sys::ScrollBehavior::Smooth);
                    w.scroll_to_with_scroll_to_options(&opts);
                }
            }>
                <i class="fa-angle-double-up fas"></i>
            </button>
        </div>
    }
}

#[component]
fn Header() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    view! {
        <header id="header" class:focus=move || ui.focus_mode.get()>
            <button class="logo" aria-label="Monkeytype Home" on:click=move |_| controller::show_test()>
                <svg xmlns="http://www.w3.org/2000/svg" viewBox="-680 -1030 300 180" class="logoIcon"><g>
                    <path d="M -430 -910 L -430 -910 C -424.481 -910 -420 -905.519 -420 -900 L -420 -900 C -420 -894.481 -424.481 -890 -430 -890 L -430 -890 C -435.519 -890 -440 -894.481 -440 -900 L -440 -900 C -440 -905.519 -435.519 -910 -430 -910 Z"></path>
                    <path d="M -570 -910 L -510 -910 C -504.481 -910 -500 -905.519 -500 -900 L -500 -900 C -500 -894.481 -504.481 -890 -510 -890 L -570 -890 C -575.519 -890 -580 -894.481 -580 -900 L -580 -900 C -580 -905.519 -575.519 -910 -570 -910 Z"></path>
                    <path d="M -590 -970 L -590 -970 C -584.481 -970 -580 -965.519 -580 -960 L -580 -940 C -580 -934.481 -584.481 -930 -590 -930 L -590 -930 C -595.519 -930 -600 -934.481 -600 -940 L -600 -960 C -600 -965.519 -595.519 -970 -590 -970 Z"></path>
                    <path d="M -639.991 -960.515 C -639.72 -976.836 -626.385 -990 -610 -990 L -610 -990 C -602.32 -990 -595.31 -987.108 -590 -982.355 C -584.69 -987.108 -577.68 -990 -570 -990 L -570 -990 C -553.615 -990 -540.28 -976.836 -540.009 -960.515 C -540.001 -960.345 -540 -960.172 -540 -960 L -540 -960 L -540 -940 C -540 -934.481 -544.481 -930 -550 -930 L -550 -930 C -555.519 -930 -560 -934.481 -560 -940 L -560 -960 L -560 -960 C -560 -965.519 -564.481 -970 -570 -970 C -575.519 -970 -580 -965.519 -580 -960 L -580 -960 L -580 -960 L -580 -940 C -580 -934.481 -584.481 -930 -590 -930 L -590 -930 C -595.519 -930 -600 -934.481 -600 -940 L -600 -960 L -600 -960 L -600 -960 L -600 -960 L -600 -960 L -600 -960 L -600 -960 L -600 -960 C -600 -965.519 -604.481 -970 -610 -970 C -615.519 -970 -620 -965.519 -620 -960 L -620 -960 L -620 -940 C -620 -934.481 -624.481 -930 -630 -930 L -630 -930 C -635.519 -930 -640 -934.481 -640 -940 L -640 -960 L -640 -960 C -640 -960.172 -639.996 -960.344 -639.991 -960.515 Z"></path>
                    <path d="M -460 -930 L -460 -900 C -460 -894.481 -464.481 -890 -470 -890 L -470 -890 C -475.519 -890 -480 -894.481 -480 -900 L -480 -930 L -508.82 -930 C -514.99 -930 -520 -934.481 -520 -940 L -520 -940 C -520 -945.519 -514.99 -950 -508.82 -950 L -431.18 -950 C -425.01 -950 -420 -945.519 -420 -940 L -420 -940 C -420 -934.481 -425.01 -930 -431.18 -930 L -460 -930 Z"></path>
                    <path d="M -470 -990 L -430 -990 C -424.481 -990 -420 -985.519 -420 -980 L -420 -980 C -420 -974.481 -424.481 -970 -430 -970 L -470 -970 C -475.519 -970 -480 -974.481 -480 -980 L -480 -980 C -480 -985.519 -475.519 -990 -470 -990 Z"></path>
                    <path d="M -630 -910 L -610 -910 C -604.481 -910 -600 -905.519 -600 -900 L -600 -900 C -600 -894.481 -604.481 -890 -610 -890 L -630 -890 C -635.519 -890 -640 -894.481 -640 -900 L -640 -900 C -640 -905.519 -635.519 -910 -630 -910 Z"></path>
                    <path d="M -515 -990 L -510 -990 C -504.481 -990 -500 -985.519 -500 -980 L -500 -980 C -500 -974.481 -504.481 -970 -510 -970 L -515 -970 C -520.519 -970 -525 -974.481 -525 -980 L -525 -980 C -525 -985.519 -520.519 -990 -515 -990 Z"></path>
                    <path d="M -660 -910 L -680 -910 L -680 -980 C -680 -1007.596 -657.596 -1030 -630 -1030 L -430 -1030 C -402.404 -1030 -380 -1007.596 -380 -980 L -380 -900 C -380 -872.404 -402.404 -850 -430 -850 L -630 -850 C -657.596 -850 -680 -872.404 -680 -900 L -680 -920 L -660 -920 L -660 -900 C -660 -883.443 -646.557 -870 -630 -870 L -430 -870 C -413.443 -870 -400 -883.443 -400 -900 L -400 -980 C -400 -996.557 -413.443 -1010 -430 -1010 L -630 -1010 C -646.557 -1010 -660 -996.557 -660 -980 L -660 -910 Z"></path>
                </g></svg>
                <div class="logoTextWrapper">
                    <div class="logoSubtext">"monkey see"</div>
                    <h1 class="logoText">"monkeytype"</h1>
                </div>
            </button>
            <nav class="nav">
                <button class="textButton navButton" aria-label="test" data-nav-item="test" on:click=move |_| controller::show_test()><i class="fas fa-fw fa-keyboard"></i></button>
                <button class="textButton navButton" aria-label="leaderboards" data-nav-item="leaderboards" on:click=move |_| controller::show_page(Page::Leaderboards)><i class="fas fa-fw fa-crown"></i></button>
                <button class="textButton navButton" aria-label="about" data-nav-item="about" on:click=move |_| controller::show_page(Page::About)><i class="fas fa-fw fa-info"></i></button>
                <button class="textButton navButton" aria-label="settings" data-nav-item="settings" on:click=move |_| controller::show_settings()><i class="fas fa-fw fa-cog"></i></button>
                <div class="grow"></div>
                <button class="textButton navButton relative" aria-label="notifications" data-nav-item="alerts" on:click=move |_| crate::alerts::show()>
                    <Show when=crate::alerts::has_unread>
                        <div class="notificationBubble fromCorner" data-ui-element="notificationBubble"></div>
                    </Show>
                    <i class="fas fa-fw fa-bell"></i>
                </button>
                <crate::account::NavAccount/>
            </nav>
        </header>
    }
}

/// `TCButton` in `TestConfig.tsx`: a text button with an optional fixed-width icon.
#[component]
fn TcButton(
    #[prop(optional, into)] text: String,
    #[prop(into)] active: Signal<bool>,
    #[prop(optional, into)] disabled: Signal<bool>,
    #[prop(optional, into)] icon: Option<&'static str>,
    #[prop(optional, into)] class: &'static str,
    on_click: impl Fn() + 'static,
) -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let class = format!("textButton tcButton {class}");
    view! {
        <button type="button"
            class=class
            class:active=move || active.get()
            disabled=move || disabled.get() || ui.focus_mode.get() || ui.page.get() == Page::Result
            on:click=move |_| on_click()
        >
            {icon.map(|i| view! { <i class=format!("{i} fas fa-fw")></i> })}
            {text}
        </button>
    }
}

#[component]
fn TestConfigBar() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let cfg = ui.config;
    let mode = move || cfg.with(|c| c.mode);
    // isFocusMode() || isTestFinished(): faded out, but still taking space
    let faded = move || ui.focus_mode.get() || ui.page.get() == Page::Result;

    let set_mode = |m: Mode| controller::set_config(move |c: &mut Config| c.set_with_overrides("mode", |c| c.mode = m));
    let custom_open = use_context::<CustomTextOpen>().unwrap();
    let is_zen = move || mode() == Mode::Zen;

    view! {
        <div id="testConfig" data-ui-element="testConfig" class:faded=faded>
            // PuncAndNum
            <div class="puncAndNum" style:opacity=move || if is_zen() { "0" } else { "1" }>
                <div class="card">
                    <TcButton icon="fa-at" text="punctuation"
                        active=Signal::derive(move || cfg.with(|c| c.punctuation))
                        disabled=Signal::derive(move || matches!(mode(), Mode::Zen | Mode::Quote))
                        on_click=|| controller::set_config(|c| c.punctuation = !c.punctuation)/>
                    <TcButton icon="fa-hashtag" text="numbers"
                        active=Signal::derive(move || cfg.with(|c| c.numbers))
                        disabled=Signal::derive(move || matches!(mode(), Mode::Zen | Mode::Quote))
                        on_click=|| controller::set_config(|c| c.numbers = !c.numbers)/>
                </div>
            </div>
            // Mode
            <div class="card mode">
                <TcButton icon="fa-clock" text="time" active=Signal::derive(move || mode() == Mode::Time) on_click=move || set_mode(Mode::Time)/>
                <TcButton icon="fa-font" text="words" active=Signal::derive(move || mode() == Mode::Words) on_click=move || set_mode(Mode::Words)/>
                <TcButton icon="fa-quote-left" text="quote" active=Signal::derive(move || mode() == Mode::Quote) on_click=move || set_mode(Mode::Quote)/>
                <TcButton icon="fa-mountain" text="zen" active=Signal::derive(move || mode() == Mode::Zen) on_click=move || set_mode(Mode::Zen)/>
                <TcButton icon="fa-wrench" text="custom" active=Signal::derive(move || mode() == Mode::Custom) on_click=move || set_mode(Mode::Custom)/>
            </div>
            // Mode2
            <div class="mode2Wrapper">
                <div class="mode2Inner" style:opacity=move || if is_zen() { "0" } else { "1" }>
                    <div class="card mode2" class:hidden=move || mode() != Mode::Time>
                        {[15u32, 30, 60, 120].into_iter().map(|t| view! {
                            <TcButton text=t.to_string()
                                active=Signal::derive(move || cfg.with(|c| c.time == t))
                                on_click=move || controller::set_config(move |c| c.time = t)/>
                        }).collect_view()}
                        <TcButton icon="fa-tools"
                            active=Signal::derive(move || cfg.with(|c| ![15, 30, 60, 120].contains(&c.time)))
                            on_click=controller::show_test_duration_modal/>
                    </div>
                    <div class="card mode2" class:hidden=move || mode() != Mode::Words>
                        {[10u32, 25, 50, 100].into_iter().map(|w| view! {
                            <TcButton text=w.to_string()
                                active=Signal::derive(move || cfg.with(|c| c.words == w))
                                on_click=move || controller::set_config(move |c| c.words = w)/>
                        }).collect_view()}
                        <TcButton icon="fa-tools"
                            active=Signal::derive(move || cfg.with(|c| ![10, 25, 50, 100].contains(&c.words)))
                            on_click=controller::show_word_amount_modal/>
                    </div>
                    <div class="card mode2" class:hidden=move || mode() != Mode::Quote>
                        {[("all", -1i32), ("short", 0), ("medium", 1), ("long", 2), ("thicc", 3)].into_iter().map(|(label, len)| view! {
                            <TcButton text=label
                                active=Signal::derive(move || cfg.with(|c| {
                                    let mut q = c.quote_length.clone();
                                    q.sort();
                                    if len == -1 { q == vec![0, 1, 2, 3] } else { q == vec![len] }
                                }))
                                on_click=move || controller::set_config(move |c| c.quote_length = if len == -1 { vec![0, 1, 2, 3] } else { vec![len] })/>
                        }).collect_view()}
                        <TcButton icon="fa-search"
                            active=Signal::derive(move || cfg.with(|c| c.quote_length == vec![-2]))
                            on_click=|| crate::modals::show(crate::modals::ModalId::QuoteSearch)/>
                    </div>
                    <div class="card mode2" class:hidden=move || mode() != Mode::Custom>
                        <TcButton text="change" active=Signal::derive(|| false)
                            on_click=(move || custom_open.0.set(true))/>
                    </div>
                </div>
                <TcButton icon="fa-share" class="shareButton" active=Signal::derive(|| false)
                    on_click=|| crate::modals::show(crate::modals::ModalId::ShareTestSettings)/>
            </div>
        </div>
        <button type="button" class="button mobileTestConfig" on:click=move |_| crate::modals::show(crate::modals::ModalId::MobileTestConfig)>
            <i class="fa-cog fas"></i>"test settings"
        </button>
    }
}

/// `modes-notice/TestModesNotice.tsx`: the row of active mode notices.
#[component]
fn TestModesNotice() -> impl IntoView {
    use engine::config::*;
    let ui = use_context::<Ui>().unwrap();
    let cl = use_context::<CommandLineState>().unwrap();
    let cfg = ui.config;
    // Notice.tsx: a text button opening the commandline, or a plain div
    let notice = move |when: Signal<bool>, icon: Option<&'static str>, class: &'static str, text: Signal<String>, open: Option<&'static str>| {
        view! {
            <Show when=move || when.get()>
                {match open {
                    Some(key) => view! {
                        <button type="button" class=format!("textButton notice {class}") on:click=move |_| cl.show_subgroup(ui, key)>
                            {icon.map(|i| view! { <i class=format!("{i} fas")></i> })}
                            {move || text.get()}
                        </button>
                    }.into_any(),
                    None => view! {
                        <div class=format!("notice divNotice {class}")>
                            {icon.map(|i| view! { <i class=format!("{i} fas")></i> })}
                            {move || text.get()}
                        </div>
                    }.into_any(),
                }}
            </Show>
        }
    };
    let fmt = move || cfg.with(|c| engine::format::Formatting {
        typing_speed_unit: c.typing_speed_unit,
        always_show_decimal_places: c.always_show_decimal_places,
    });
    let unit = move || cfg.with(|c| c.typing_speed_unit.as_str().to_string());
    let s = |f: fn(&Config) -> bool| Signal::derive(move || cfg.with(f));
    let t = |f: fn(&Config) -> String| Signal::derive(move || cfg.with(f));
    let speed = move |wpm: f64| format!("{} {}", fmt().typing_speed(Some(wpm), Some(false)), unit());
    let signed_in = move || crate::account::get().is_some_and(|a| a.user.with(Option::is_some));
    // the average notice reads the results (useUserAverage10LiveQuery downloads them)
    Effect::new(move |_| {
        if signed_in() && cfg.with(|c| c.show_average != ShowAverage::Off) && crate::account::get().is_some_and(|a| a.results.with(Option::is_none)) {
            crate::account_page::ensure_results_loaded();
        }
    });
    let hotkey_state = move || engine::hotkeys::HotkeyState {
        quick_restart: cfg.with(|c| c.quick_restart),
        on_test_page: true,
        words_have_tab: ui.test_notice.with(|t| t.words_have_tab),
        words_have_newline: ui.test_notice.with(|t| t.words_have_newline),
        funbox_58008: cfg.with(|c| c.funbox.iter().any(|f| f == "58008")),
        long_test: false,
    };
    let quick_restart_kbd = move || engine::hotkeys::quick_restart_hotkey(&hotkey_state()).map(|h| h.display()).unwrap_or_default();
    view! {
        <div class="testModesNotice" class:faded=move || ui.focus_mode.get()>
            {notice(Signal::derive(move || ui.test_notice.with(|t| t.repeated) && cfg.with(|c| c.mode != Mode::Quote)), Some("fa-sync-alt"), "text-error",
                t(|_| "repeated".into()), None)}
            {notice(s(|c| !c.result_saving), Some("fa-save"), "text-error", t(|_| "saving disabled".into()), Some("resultSaving"))}
            <Show when=move || ui.test_notice.with(|t| t.words_have_tab) && cfg.with(|c| c.quick_restart == QuickRestart::Esc)>
                <div class="notice divNotice"><kbd>{move || engine::hotkeys::commandline_hotkey(&hotkey_state()).display()}</kbd>" to open commandline"</div>
            </Show>
            <Show when=move || ui.test_notice.with(|t| t.words_have_tab) && cfg.with(|c| matches!(c.quick_restart, QuickRestart::Tab | QuickRestart::Esc))>
                <div class="notice divNotice"><kbd>{move || quick_restart_kbd()}</kbd>" to restart"</div>
            </Show>
            <Show when=move || cfg.with(|c| c.quick_restart == QuickRestart::Enter && c.funbox.iter().any(|f| f == "58008")) || (ui.test_notice.with(|t| t.words_have_newline) && cfg.with(|c| c.quick_restart == QuickRestart::Enter))>
                <div class="notice divNotice"><kbd>{move || quick_restart_kbd()}</kbd>" to restart"</div>
            </Show>
            <Show when=move || cfg.with(|c| c.mode == Mode::Custom) && ui.custom_text_indicator.with(|i| i.as_ref().is_some_and(|(_, long)| *long))>
                <div class="notice divNotice">
                    <i class="fa-book fas"></i>
                    {move || ui.custom_text_indicator.with(|i| i.as_ref().map(|(n, _)| n.clone()).unwrap_or_default())}
                    " ("<kbd>"shift + enter"</kbd>" to save progress)"
                </div>
            </Show>
            {notice(Signal::derive(|| crate::challenges::loaded_display().is_some()), Some("fa-award"), "",
                Signal::derive(|| crate::challenges::loaded_display().unwrap_or_default()), Some("loadChallenge"))}
            <Show when=move || cfg.with(|c| c.mode == Mode::Zen)>
                <div class="notice divNotice"><kbd>"shift + enter"</kbd>" to finish zen"</div>
            </Show>
            {notice(s(|c| c.mode != Mode::Zen && !c.funbox.iter().any(|f| f == "polyglot")), Some("fa-globe-americas"), "",
                t(|c| {
                    let l = if c.mode == Mode::Quote { engine::text::remove_language_size(&c.language) } else { c.language.clone() };
                    l.replace('_', " ")
                }), Some("language"))}
            {notice(s(|c| c.funbox.iter().any(|f| f == "polyglot")), Some("fa-globe-americas"), "",
                t(|c| c.custom_polyglot.iter().map(|l| engine::text::remove_language_size(l).replace('_', " ")).collect::<Vec<_>>().join(", ")), Some("customPolyglot"))}
            {notice(s(|c| c.difficulty == Difficulty::Expert), Some("fa-star-half-alt"), "", t(|_| "expert".into()), Some("difficulty"))}
            {notice(s(|c| c.difficulty == Difficulty::Master), Some("fa-star"), "", t(|_| "master".into()), Some("difficulty"))}
            {notice(s(|c| c.blind_mode), Some("fa-eye-slash"), "", t(|_| "blind".into()), Some("blindMode"))}
            {notice(s(|c| c.lazy_mode), Some("fa-couch"), "", t(|_| "lazy".into()), Some("lazyMode"))}
            {notice(Signal::derive(move || cfg.with(|c| c.pace_caret != PaceCaret::Off) || (cfg.with(|c| c.repeated_pace) && ui.test_notice.with(|t| t.pace_repeat))),
                Some("fa-tachometer-alt"), "",
                Signal::derive(move || {
                    let kind = cfg.with(|c| c.pace_caret);
                    let label = match kind { PaceCaret::Off => "custom".to_string(), PaceCaret::TagPb => "tag pb".to_string(), k => k.as_str().to_string() };
                    format!("{label} pace {}", speed(ui.test_notice.with(|t| t.pace_wpm).unwrap_or(0.0)))
                }), Some("paceCaret"))}
            {notice(Signal::derive(move || signed_in() && cfg.with(|c| c.show_average != ShowAverage::Off)), Some("fa-chart-bar"), "",
                Signal::derive(move || {
                    let mode2 = ui.test_notice.with(|t| t.mode2.clone());
                    let config = cfg.get();
                    let Some(Some(avg)) = crate::account_page::with_settings_results(&config, &mode2, engine::results_query::average10) else {
                        return "no average".to_string();
                    };
                    let f = fmt();
                    let mut parts = Vec::new();
                    if matches!(config.show_average, ShowAverage::Both | ShowAverage::Speed) {
                        parts.push(format!("{} {}", f.typing_speed(Some(avg.wpm), None), unit()));
                    }
                    if matches!(config.show_average, ShowAverage::Both | ShowAverage::Acc) {
                        parts.push(format!("{} acc", f.accuracy(Some(avg.acc), None)));
                    }
                    parts.join(" ")
                }), Some("showAverage"))}
            {notice(Signal::derive(move || signed_in() && cfg.with(|c| c.show_pb)), Some("fa-crown"), "",
                Signal::derive(move || {
                    let mode2 = ui.test_notice.with(|t| t.mode2.clone());
                    match cfg.with(|c| crate::account::local_pb_for(c, &mode2)) {
                        None => "no pb".to_string(),
                        Some((wpm, acc)) => {
                            let f = fmt();
                            format!("{} {} {} acc", f.typing_speed(Some(wpm), Some(true)), unit(), f.accuracy(Some(acc), None))
                        }
                    }
                }), Some("showPb"))}
            {notice(s(|c| c.min_wpm != MinWpm::Off), Some("fa-bomb"), "",
                Signal::derive(move || format!("min {}", speed(cfg.with(|c| c.min_wpm_custom_speed)))), Some("minWpm"))}
            {notice(s(|c| c.min_acc != MinAcc::Off), Some("fa-bomb"), "",
                Signal::derive(move || format!("min {} acc", fmt().accuracy(Some(cfg.with(|c| c.min_acc_custom)), Some(false)))), Some("minAcc"))}
            {notice(s(|c| c.min_burst != MinBurst::Off), Some("fa-bomb"), "",
                Signal::derive(move || {
                    let flex = cfg.with(|c| c.min_burst == MinBurst::Flex);
                    format!("min {} burst {}", speed(cfg.with(|c| c.min_burst_custom_speed)), if flex { "(flex)" } else { "" })
                }), Some("minBurst"))}
            {notice(s(|c| !c.funbox.is_empty()), Some("fa-gamepad"), "",
                t(|c| c.funbox.iter().map(|f| f.replace('_', " ")).collect::<Vec<_>>().join(", ")), Some("funbox"))}
            {notice(s(|c| c.confidence_mode != ConfidenceMode::Off), Some("fa-backspace"), "",
                t(|c| if c.confidence_mode == ConfidenceMode::Max { "max confidence".into() } else { "confidence".into() }), Some("confidenceMode"))}
            {notice(s(|c| c.stop_on_error != StopOnError::Off), Some("fa-hand-paper"), "",
                t(|c| format!("stop on {}", c.stop_on_error.as_str())), Some("stopOnError"))}
            {notice(s(|c| c.delete_on_error != DeleteOnError::Off), Some("fa-eraser"), "",
                t(|c| format!("delete on {}", c.delete_on_error.as_str().replace('_', " "))), Some("deleteOnError"))}
            {notice(s(|c| c.layout != "default"), Some("fa-keyboard"), "",
                t(|c| format!("emulating {}", c.layout.replace('_', " "))), Some("layout"))}
            {notice(s(|c| c.opposite_shift_mode != OppositeShiftMode::Off), Some("fa-exchange-alt"), "",
                t(|c| format!("opposite shift{}", if c.opposite_shift_mode == OppositeShiftMode::Keymap { " (keymap)" } else { "" })), Some("oppositeShiftMode"))}
            {move || crate::tags::active_tags_text().map(|(text, icon)| view! {
                <button type="button" class="textButton notice " on:click=move |_| cl.show_subgroup(ui, "tags")>
                    <i class=format!("{icon} fas")></i>
                    {text}
                </button>
            })}
        </div>
    }
}

#[component]
fn TestPage() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let cfg = ui.config;
    view! {
        <div class="full-width testConfigRow">
            <TestConfigBar/>
        </div>
        <Show when=move || ui.test_init_failed.with(Option::is_some)>
            // TestInitFailed.tsx
            <div id="testInitFailed" class="content-grid mt-8 text-center text-base">
                <div class="max-w-[800px] justify-self-center [grid-area:content]">
                    <div>"Test initialization failed. Please try different settings or refreshing the page. If the problem persists, please contact support."</div>
                    {move || ui.test_init_failed.get().filter(|e| !e.is_empty()).map(|e| view! { <div class="mt-8">{e}</div> })}
                    <button type="button" class=crate::account_page::button_class(crate::account_page::Variant::Button, true, false, "mt-8 px-8 py-4")
                        on:click=move |_| controller::restart(Default::default())>
                        <i class="fas fa-redo-alt fa-fw"></i>"Restart"
                    </button>
                </div>
            </div>
        </Show>
        <div id="typingTest" class:hidden=move || ui.test_init_failed.with(Option::is_some)>
            <CapsWarning/>
            <MemoryFunboxTimer/>
            <FunboxTimer
                id="layoutfluidTimer"
                visible=Signal::derive(move || ui.layoutfluid_timer.with(|t| t.1))
                text=Signal::derive(move || ui.layoutfluid_timer.with(|t| t.0.clone()))
            />
            <TestModesNotice/>
            <LiveStats/>
            <div
                id="wordsWrapper"
                class:hidden=move || ui.words_wrapper_hidden.get()
                class:tape=move || cfg.with(|c| c.tape_mode != engine::config::TapeMode::Off)
                style:font-size=move || cfg.with(|c| format!("{}rem", c.font_size))
                style:height=move || ui.wrapper_height.get().map(|h| format!("{h}px")).unwrap_or_default()
                on:click=move |_| focus_input()
            >
                <textarea
                    id="wordsInput"
                    autocapitalize="off"
                    autocomplete="off"
                    spellcheck="false"
                    tabindex="0"
                    on:keydown=controller::on_keydown
                    on:keyup=controller::on_keyup
                    on:beforeinput=controller::on_before_input
                    on:input=move |e: ev::Event| {
                        if let Ok(ie) = e.dyn_into::<web_sys::InputEvent>() { controller::on_input(ie) }
                    }
                    on:compositionstart=|_| controller::on_composition_start()
                    on:compositionupdate=|e: web_sys::CompositionEvent| controller::on_composition_update(e.data().unwrap_or_default())
                    on:compositionend=|e: web_sys::CompositionEvent| controller::on_composition_end(e.data().unwrap_or_default())
                    on:focus=move |_| { ui.focused.set(true); controller::keep_caret_at_end(); }
                    on:blur=move |_| ui.focused.set(false)
                    on:select=|_| controller::keep_caret_at_end()
                    on:copy=|e| e.prevent_default()
                    on:paste=|e| e.prevent_default()
                ></textarea>
                <div
                    id="caret"
                    class=move || {
                        let c = cfg.with(|c| (c.caret_style.as_str(), c.smooth_caret == engine::config::SmoothCaret::Off));
                        // blinking stops while typing (focus mode); hard blink when smooth caret is off
                        let blink = if ui.focus_mode.get() { "" } else if c.1 { " flashHard" } else { " flashing" };
                        format!("{}{}", c.0, blink)
                    }
                    class:hidden=move || !ui.focused.get() || ui.caret.get().is_none()
                    style:left=move || ui.caret.get().map(|c| format!("{}px", c.left)).unwrap_or_default()
                    style:top=move || ui.caret.get().map(|c| format!("{}px", c.top)).unwrap_or_default()
                    style:width=move || ui.caret.get().and_then(|c| c.width).map(|w| format!("{w}px")).unwrap_or_default()
                    style:transition-duration=move || ui.caret.get().map(|c| format!("{}ms", c.duration)).unwrap_or_default()
                ></div>
                <div
                    id="paceCaret"
                    class=move || cfg.with(|c| c.pace_caret_style.as_str().to_string())
                    class:hidden=move || ui.pace_caret.get().is_none()
                    style:left=move || ui.pace_caret.get().map(|c| format!("{}px", c.left)).unwrap_or_default()
                    style:top=move || ui.pace_caret.get().map(|c| format!("{}px", c.top)).unwrap_or_default()
                    style:transition-duration=move || ui.pace_caret.get().map(|c| format!("{}ms", c.duration)).unwrap_or_default()
                ></div>
                <div
                    id="words"
                    class:tape=move || cfg.with(|c| c.tape_mode != engine::config::TapeMode::Off)
                    style:margin-left=move || ui.tape_margin.get().map(|(m, _)| format!("{m}px")).unwrap_or_default()
                    style:transition=move || ui.tape_margin.get().map(|(_, d)| format!("margin-left {d}ms ease-in-out")).unwrap_or_default()
                    class:blurred=move || !ui.focused.get() && cfg.with(|c| c.show_out_of_focus_warning)
                    class:hidden=move || ui.words_hidden.get()
                    class:noErrorBorder=move || cfg.with(|c| !c.custom_background.is_empty())
                    class:blind=move || cfg.with(|c| c.blind_mode)
                    class:flipped=move || cfg.with(|c| c.flip_test_colors)
                    class:colorfulMode=move || cfg.with(|c| c.colorful_mode)
                    class:hideExtraLetters=move || cfg.with(|c| c.hide_extra_letters)
                    class:rightToLeftTest=move || ui.language_rtl.get()
                    data-ui-rtl=move || ui.language_rtl.get().then_some("")
                    class:joiningScript=move || ui.joining_script.get()
                    data-ui-joining-script=move || ui.joining_script.get().then_some("")
                    class=move || cfg.with(|c| format!("highlight-{} typed-effect-{}", c.highlight_mode.as_str().replace('_', "-"), c.typed_effect.as_str()))
                >
                    <For each=move || ui.words.get() key=|w| (w.index, w.html.clone(), w.typed, w.active, w.error) let:w>
                        <div
                            class="word"
                            class:active=w.active
                            class:typed=w.typed
                            class:error=w.error
                            class=("[unicode-bidi:bidi-override]", w.dir.is_some())
                            dir=w.dir
                            data-wordindex=w.index.to_string()
                            inner_html=w.html.clone()
                        ></div>
                    </For>
                </div>
                <div id="outOfFocusWarning" class:hidden=move || ui.focused.get() || !cfg.with(|c| c.show_out_of_focus_warning)>
                    "Click here or press any key to focus"
                </div>
            </div>
            <crate::keymap::Keymap/>
            <crate::monkey::Monkey/>
            <Premid/>
            <button
                id="restartTestButton"
                data-ui-element="restartTestButton"
                class="textButton restart"
                class:hidden=move || cfg.with(|c| c.quick_restart != engine::config::QuickRestart::Off)
                class:faded=move || ui.focus_mode.get()
                aria-label="Restart Test"
                tabindex="0"
                on:click=move |_| controller::restart(Default::default())
            >
                <i class="fa-redo-alt fas fa-fw"></i>
            </button>
        </div>
    }
}

/// `buildHeatmap` in `ResultWordsHistory.tsx`: five burst buckets.
#[derive(Clone)]
struct Heatmap {
    /// `(value, colorId)` lower bounds.
    steps: Vec<(f64, usize)>,
    colors: Vec<String>,
    unreached: String,
    legend: Vec<String>,
}

fn theme_var(name: &str) -> String {
    document()
        .document_element()
        .and_then(|e| web_sys::window()?.get_computed_style(&e).ok().flatten())
        .and_then(|s| s.get_property_value(name).ok())
        .map(|v| v.trim().to_string())
        .unwrap_or_default()
}

/// `blendTwoHexColors(a, b, opacity)` for opaque colors.
fn blend_hex(a: &str, b: &str, opacity: f64) -> String {
    let parse = |h: &str| {
        let h = h.trim_start_matches('#');
        let h = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect::<String>() } else { h.to_string() };
        (0..3).map(|i| u8::from_str_radix(h.get(i * 2..i * 2 + 2).unwrap_or("00"), 16).unwrap_or(0) as f64).collect::<Vec<f64>>()
    };
    let (x, y) = (parse(a), parse(b));
    let c: Vec<u8> = (0..3).map(|i| engine::js::math_round(x[i] * (1.0 - opacity) + y[i] * opacity) as u8).collect();
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

impl Heatmap {
    fn build(bursts: &[Option<f64>], unit: engine::config::TypingSpeedUnit) -> Option<Self> {
        let factor = engine::format::convert_factor(unit);
        let mut list: Vec<f64> = bursts
            .iter()
            .flatten()
            .map(|&x| if x >= 1000.0 { f64::INFINITY } else { x })
            .map(|b| engine::js::math_round(b * factor))
            .collect();
        list.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let (error, text, main, sub, sub_alt) =
            (theme_var("--colorful-error-color"), theme_var("--text-color"), theme_var("--main-color"), theme_var("--sub-color"), theme_var("--sub-alt-color"));
        let (colors, unreached) = if main.eq_ignore_ascii_case(&text) {
            (vec![error.clone(), blend_hex(&error, &text, 0.5), sub.clone(), blend_hex(&sub, &text, 0.5), main.clone()], sub_alt)
        } else {
            (vec![error.clone(), blend_hex(&error, &text, 0.5), text.clone(), blend_hex(&main, &text, 0.5), main.clone()], sub)
        };
        let len = list.len();
        let at = |f: f64| list.get((len as f64 * f) as usize).copied().unwrap_or(f64::NAN);
        let steps = vec![(0.0, 0), (at(0.15), 1), (at(0.35), 2), (at(0.65), 3), (at(0.85), 4)];
        let n = |v: f64| engine::format::js_number_to_string(engine::js::math_round(v));
        let legend = (0..5)
            .map(|i| {
                let next = steps.get(i + 1);
                match (i, next) {
                    (0, Some(nx)) => format!("<{}", n(nx.0)),
                    (4, _) => format!("{}+", n(steps[4].0)),
                    (_, Some(nx)) if steps[i].0 != nx.0 => format!("{}-{}", n(steps[i].0), n(engine::js::math_round(nx.0) - 1.0)),
                    (_, Some(_)) => format!("{}-{}", n(steps[i].0), n(steps[i].0)),
                    _ => String::new(),
                }
            })
            .collect();
        Some(Self { steps, colors, unreached, legend })
    }

    /// `getWordColor(burst, heatmap)`.
    fn word_color(&self, burst: Option<f64>, unit: engine::config::TypingSpeedUnit) -> Option<String> {
        let Some(burst) = burst else { return Some(self.unreached.clone()) };
        if !burst.is_finite() {
            return None;
        }
        let value = engine::js::math_round(burst.trunc() * engine::format::convert_factor(unit));
        let mut color = None;
        for (val, id) in &self.steps {
            if value >= *val {
                color = self.colors.get(*id).cloned();
            }
        }
        color
    }
}

/// The watermark's `format(new Date(), "dd MMM yyyy HH:mm")`.
fn screenshot_date() -> String {
    let d = js_sys::Date::new_0();
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!(
        "{:02} {} {} {:02}:{:02}",
        d.get_date(),
        MONTHS[d.get_month() as usize % 12],
        d.get_full_year(),
        d.get_hours(),
        d.get_minutes()
    )
}

/// `Crown` in `ResultMainStats.tsx`.
#[component]
fn ResultCrown() -> impl IntoView {
    use crate::account::CrownKind;
    let ui = use_context::<Ui>().unwrap();
    move || {
        ui.crown.get().map(|c| {
            let kind = match c.kind {
                CrownKind::Normal => "normal",
                CrownKind::Pending => "pending",
                CrownKind::Ineligible => "ineligible",
                CrownKind::Error => "error",
                CrownKind::Warning => "warning",
            };
            let shown = |k: bool| if k { "" } else { "faded" };
            view! {
                <div class=format!("crown {kind}") aria-label=c.text.clone() data-balloon-pos="up"
                    data-balloon-length=(c.wide.then_some("medium"))>
                    <i class=format!("fas fa-question {}", shown(c.kind == CrownKind::Error))></i>
                    <i class=format!("fas fa-crown {}", shown(!matches!(c.kind, CrownKind::Error | CrownKind::Warning)))></i>
                    <i class=format!("fas fa-slash slash {}", shown(c.kind == CrownKind::Ineligible))></i>
                    <i class=format!("fas fa-exclamation-triangle {}", shown(c.kind == CrownKind::Warning))></i>
                </div>
            }
        })
    }
}

#[component]
fn ResultPage() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let account = use_context::<crate::account::Account>().unwrap();
    let history_open = RwSignal::new(ui.result.with_untracked(|r| r.as_ref().is_some_and(|r| r.show_history)));
    Effect::new(move |_| {
        if let Some(show) = ui.result.with(|r| r.as_ref().map(|r| r.show_history)) {
            history_open.set(show);
        }
    });
    // toggleResultWords() from the command line
    Effect::new(move |prev: Option<u32>| {
        let n = ui.history_toggle.get();
        if prev.is_some_and(|p| p != n) {
            history_open.update(|o| *o = !*o);
        }
        n
    });
    let prefocus: NodeRef<leptos::html::Div> = NodeRef::new();
    // createKeyHold("Shift"): the screenshot button shows "download" while held
    let shift_held = RwSignal::new(false);
    let h1 = window_event_listener(ev::keydown, move |e| if e.key() == "Shift" { shift_held.set(true) });
    let h2 = window_event_listener(ev::keyup, move |e| if e.key() == "Shift" { shift_held.set(false) });
    on_cleanup(move || {
        h1.remove();
        h2.remove();
    });
    // ResultButtons: focus a hidden element so tab lands on "next test"
    Effect::new(move |_| {
        if let Some(el) = prefocus.get() {
            let _ = el.focus();
        }
    });
    let stat = |label: &'static str, value: String, balloon: Option<String>, brk: bool| view! {
        <div class="resultStat secondary">
            <div class="label">{label}</div>
            <div class="value" aria-label=balloon.clone() data-balloon-pos=balloon.is_some().then_some("up") data-balloon-break=brk.then_some("")>{value}</div>
        </div>
    };
    let button = |id: &'static str, label: &'static str, icon: &'static str, f: Box<dyn Fn()>| view! {
        <button type="button" class="text resultButton" id=id aria-label=label on:click=move |_| f()>
            <i class=format!("{icon} fa-fw")></i>
        </button>
    };
    view! {
        <div id="result">
            <Show when=crate::the_rest::glarses_mode>
                <div class="col-span-full pb-8 text-center text-[2rem]"><i class="fas fa-check"></i></div>
            </Show>
            {move || ui.result.get().map(|r| {
                let history = StoredValue::new(r.history.clone());
                let bursts = StoredValue::new(r.history_bursts.clone());
                let unit = move || ui.config.with(|c| c.typing_speed_unit);
                let heat = move || ui.config.with(|c| c.burst_heatmap).then(|| bursts.with_value(|b| Heatmap::build(b, unit()))).flatten();
                view! {
                <div id="resultScreenshotTarget">
                    <div class="resultTop" class:hidden=crate::the_rest::glarses_mode>
                        <div class="mainStats">
                            <div class="resultStat main">
                                <div class="label wpmLabel"><div>{r.unit.clone()}</div><ResultCrown/></div>
                                <div class="value" aria-label=r.balloons.wpm.clone() data-balloon-pos=r.balloons.wpm.is_some().then_some("up")>{r.wpm.clone()}</div>
                            </div>
                            <div class="resultStat main">
                                <div class="label">"acc"</div>
                                <div class="value" aria-label=r.balloons.acc.clone() data-balloon-pos="up" data-balloon-break="">{r.acc.clone()}</div>
                            </div>
                        </div>
                        <ResultChart chart=r.chart.clone()/>
                    </div>
                    <div class="secondaryStats" class:hidden=crate::the_rest::glarses_mode>
                        <div class="resultStat secondary">
                            <div class="label">"test type"</div>
                            <div class="text">{r.test_type.iter().enumerate().map(|(i, t)| view! { {(i > 0).then(|| view! { <br/> })}{t.clone()} }).collect_view()}</div>
                            <crate::tags::ResultTags/>
                        </div>
                        {(!r.other.is_empty()).then(|| view! {
                            <div class="resultStat secondary">
                                <div class="label">"other"</div>
                                <div class="text">{r.other.iter().enumerate().map(|(i, t)| view! { {(i > 0).then(|| view! { <br/> })}{t.clone()} }).collect_view()}</div>
                            </div>
                        })}
                        {stat("raw", r.raw.clone(), r.balloons.raw.clone(), false)}
                        {stat("characters", r.characters.clone(), Some("correct\nincorrect\nextra\nmissed".into()), true)}
                        {stat("consistency", r.consistency.clone(), Some(r.balloons.consistency.clone()), false)}
                        <div class="resultStat secondary">
                            <div class="label">"time"</div>
                            <div class="value" aria-label=r.balloons.time.clone() data-balloon-pos="up">
                                <div>{r.time.clone()}</div>
                                <div class="timeNote">{r.time_afk.clone()}</div>
                                <div class="timeNote">{r.time_today.clone()}</div>
                            </div>
                        </div>
                        {
                            let search = r.daily_lb_search.clone();
                            view! {
                                <Show when=move || ui.daily_lb_rank.get().is_some()>
                                    <div class="resultStat secondary dailyLeaderboard">
                                        <div class="label">"daily leaderboard"</div>
                                        <a class="value" href=format!("/leaderboards?{search}") aria-label="Show daily leaderboard" data-balloon-pos="up"
                                            on:click={
                                                let search = search.clone();
                                                move |e: web_sys::MouseEvent| {
                                                    e.prevent_default();
                                                    controller::show_page_with_search(Page::Leaderboards, &search);
                                                }
                                            }>
                                            {move || engine::format::rank(ui.daily_lb_rank.get(), "")}
                                        </a>
                                    </div>
                                </Show>
                            }
                        }
                        {r.quote.clone().map(crate::quotes_ui::quote_source)}
                    </div>
                    <div id="resultWordsHistory" class:hidden=move || !history_open.get() || crate::the_rest::glarses_mode()>
                        <div class="title">
                            <span>"input history"</span>
                            <button type="button" tabindex="-1" id="copyWordsListButton" class="textButton titleButton first" aria-label="Copy words list"
                                on:click=|_| controller::copy_words_list()><i class="fa-align-left fas fa-fw"></i></button>
                            <button type="button" tabindex="-1" class="textButton titleButton" aria-label="Copy missed words list"
                                on:click=|_| controller::copy_missed_words_list()><i class="fa-times fas fa-fw"></i></button>
                            <button type="button" tabindex="-1" class="textButton titleButton" aria-label="Copy slow words list"
                                on:click=|_| controller::copy_slow_words_list()><i class="fa-tachometer-alt fas fa-fw"></i></button>
                            <button type="button" tabindex="-1" class="textButton titleButton" aria-label="Toggle burst heatmap"
                                on:click=move |_| controller::apply_setting("burstHeatmap", &serde_json::Value::Bool(!ui.config.with_untracked(|c| c.burst_heatmap)))>
                                <i class="fa-fire-alt fas fa-fw"></i>
                            </button>
                            {move || heat().map(|h| view! {
                                <div class="heatmapLegend">
                                    <div class="heatmapSteps">
                                        {h.legend.iter().zip(h.colors.iter()).map(|(text, color)| view! {
                                            <div class="heatmapStep" style:background=color.clone()><div>{text.clone()}</div></div>
                                        }).collect_view()}
                                    </div>
                                </div>
                            })}
                        </div>
                        <div class="words" class:rightToLeftTest=move || ui.language_rtl.get() class:joiningScript=move || ui.joining_script.get() inner_html=move || {
                            let h = heat();
                            history.with_value(|history| bursts.with_value(|bursts| {
                                history.iter().zip(bursts.iter()).map(|(html, burst)| match h.as_ref().and_then(|h| h.word_color(*burst, unit())) {
                                    // letters take the heatmap color instead of their own
                                    Some(color) => html.replacen("<div class=\"word", &format!("<div style=\"color:{color}\" class=\"heat word"), 1),
                                    None => html.clone(),
                                }).collect::<String>()
                            }))
                        }></div>
                    </div>
                    <Show when=move || ui.replay.with(Option::is_some) && !ui.screenshotting.get() && !crate::the_rest::glarses_mode()>
                        <div id="resultReplay">
                            <div class="title">
                                "watch replay "
                                <button type="button" id="playpauseReplayButton" class="textButton titleButton first" tabindex="-1"
                                    aria-label=move || match ui.replay.with(|r| r.as_ref().map(|r| r.play_state)) {
                                        Some("playing") => "Pause replay",
                                        Some("paused") => "Resume replay",
                                        _ => "Start replay",
                                    }
                                    on:click=|_| controller::toggle_replay_playback()>
                                    <i class=move || if ui.replay.with(|r| r.as_ref().is_some_and(|r| r.play_state == "playing")) { "fa-pause fas" } else { "fa-play fas" }></i>
                                </button>
                                <p id="replayStats">{move || ui.replay.with(|r| r.as_ref().map(|r| r.stats.clone()).unwrap_or_default())}</p>
                            </div>
                            <div id="replayWordsWrapper">
                                <div id="replayWords" class="words" class:rightToLeftTest=move || ui.language_rtl.get() class:joiningScript=move || ui.joining_script.get() data-ui-element="replayWords">
                                    {move || ui.replay.with(|r| r.as_ref().map(|r| r.words.clone()).unwrap_or_default()).into_iter().enumerate().map(|(wi, w)| {
                                        let html: String = w.letters.iter().enumerate().map(|(li, l)| {
                                            let class = match l.state {
                                                engine::replay::LetterState::Correct => "correct",
                                                engine::replay::LetterState::Incorrect if l.extra => "incorrect extra",
                                                engine::replay::LetterState::Incorrect => "incorrect",
                                                engine::replay::LetterState::Untyped => "",
                                            };
                                            let ch = l.ch.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                                            format!("<letter class=\"{class}\" data-li=\"{li}\">{ch}</letter>")
                                        }).collect();
                                        view! {
                                            <div class="word" class:error=w.error class:typed=w.typed
                                                inner_html=html
                                                on:click=move |e: ev::MouseEvent| {
                                                    let li = e.target()
                                                        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                                                        .and_then(|t| t.get_attribute("data-li"))
                                                        .and_then(|v| v.parse::<usize>().ok());
                                                    if let Some(li) = li { controller::replay_jump_to(wi, li) }
                                                }>
                                            </div>
                                        }
                                    }).collect_view()}
                                </div>
                            </div>
                        </div>
                    </Show>
                    <Show when=move || ui.screenshotting.get()>
                        <div class="watermark">
                            <span>{screenshot_date()}</span>
                            <span>"|"</span>
                            <span>"monkeytype.com"</span>
                        </div>
                    </Show>
                    <Show when=move || ui.can_retry_saving.get() && !crate::the_rest::glarses_mode()>
                        <div class="retrySaving">
                            <button type="button" class="button" id="retrySavingResultButton" on:click=move |_| crate::account::retry_saving_result()>
                                <i class="fa-redo fas"></i>"Retry saving result"
                            </button>
                        </div>
                    </Show>
                    <div class="loginPrompt" class:hidden=move || ui.screenshotting.get() || account.user.with(Option::is_some) || crate::the_rest::glarses_mode()>
                        <a href="/login" on:click=move |e: ev::MouseEvent| { e.prevent_default(); controller::show_page(Page::Login); }>"Sign in"</a>
                        " to save your result"
                    </div>
                </div>
                }
            })}
            <div tabindex="-1" class="prefocus" node_ref=prefocus></div>
            <div class="resultButtons" class:hidden=move || ui.screenshotting.get()>
                {button("restartTestButton", "Next test", "fa-chevron-right fas", Box::new(|| controller::restart(Default::default())))}
                {button("restartTestButtonWithSameWordset", "Repeat test", "fa-sync-alt fas",
                    Box::new(|| controller::restart(engine::session::RestartOptions { with_same_wordset: true, ..Default::default() })))}
                {button("practiseWordsButton", "Practice words", "fa-exclamation-triangle fas", Box::new(move || {
                    if ui.config.with_untracked(|c| c.mode == Mode::Zen) {
                        ui.notify("Practice words is unsupported in zen mode".into());
                        return;
                    }
                    crate::modals::show(crate::modals::ModalId::PractiseWords);
                }))}
                <Show when=move || !crate::the_rest::glarses_mode()>
                    {button("showWordHistoryButton", "Toggle words history", "fa-align-left fas", Box::new(move || history_open.update(|o| *o = !*o)))}
                    {button("watchReplayButton", "Watch replay", "fa-backward fas", Box::new(controller::toggle_replay))}
                    <button type="button" class="text resultButton" id="saveScreenshotButton"
                        aria-label="Copy screenshot to clipboard (shift click to download)"
                        on:click=move |e: ev::MouseEvent| controller::screenshot_result(e.shift_key())>
                        <i class=move || if shift_held.get() { "fa-download fas fa-fw" } else { "fa-image far fa-fw" }></i>
                    </button>
                </Show>
            </div>
        </div>
    }
}

/// Chart.js's `niceNum`.
pub(crate) fn nice_num(range: f64) -> f64 {
    let rounded = range.round();
    let range = if (range - rounded).abs() < 1e-14 { rounded } else { range };
    let nice_range = 10f64.powf(range.log10().floor());
    let fraction = range / nice_range;
    let nice = if fraction <= 1.0 { 1.0 } else if fraction <= 2.0 { 2.0 } else if fraction <= 5.0 { 5.0 } else { 10.0 };
    nice * nice_range
}

/// Chart.js's linear scale ticks (`getTickLimit` and `generateTicks`,
/// bounds "ticks") for data from `lo` to `hi` on an axis `px` tall, with
/// 12px tick labels.
pub(crate) fn chartjs_ticks(lo: f64, hi: f64, px: f64, precision: Option<i32>) -> Vec<f64> {
    chartjs_ticks_step(lo, hi, px, None, precision)
}

/// `chartjs_ticks` with a `stepSize`.
pub(crate) fn chartjs_ticks_step(lo: f64, hi: f64, px: f64, step: Option<f64>, precision: Option<i32>) -> Vec<f64> {
    let (lo, hi) = if hi > lo { (lo, hi) } else { (lo, lo + 1.0) };
    let (max_ticks, unit) = match step {
        Some(s) => (((hi / s).ceil() - (lo / s).floor() + 1.0).clamp(2.0, 1000.0), s),
        None => ((px / 14.4).ceil().clamp(2.0, 11.0), 1.0),
    };
    let max_spaces = max_ticks - 1.0;
    let mut spacing = nice_num((hi - lo) / max_spaces / unit) * unit;
    let spaces = (hi / spacing).ceil() - (lo / spacing).floor();
    if spaces > max_spaces {
        spacing = nice_num(spaces * spacing / max_spaces / unit) * unit;
    }
    if let Some(p) = precision {
        let factor = 10f64.powi(p);
        spacing = (spacing * factor).ceil() / factor;
    }
    let nice_min = (lo / spacing).floor() * spacing;
    let nice_max = (hi / spacing).ceil() * spacing;
    let n = ((nice_max - nice_min) / spacing).round() as usize;
    (0..=n).map(|i| ((nice_min + i as f64 * spacing) * 1e10).round() / 1e10).collect()
}

/// Chart.js's tick auto skip with `autoSkipPadding: 20` on a vertical axis
/// `px` tall (12px labels).
pub(crate) fn chartjs_skip<T>(ticks: Vec<T>, px: f64) -> Vec<T> {
    chartjs_skip_every(ticks, px / 32.0 + 1.0)
}

/// Auto skip down to `max_scale` ticks (`determineMaxTicks`): every n-th tick
/// from the first.
pub(crate) fn chartjs_skip_every<T>(ticks: Vec<T>, max_scale: f64) -> Vec<T> {
    let limit = max_scale.floor().max(1.0) as usize;
    if ticks.len() <= limit {
        return ticks;
    }
    let step = (ticks.len() as f64 / limit as f64).ceil() as usize;
    ticks.into_iter().step_by(step).collect()
}

/// The result chart: wpm and raw (burst) lines, errors as crosses
/// (`ResultChart.tsx`, drawn as SVG instead of Chart.js). `mini` is the
/// account page's result graph (`MiniResultChart.tsx`): no legend, its own
/// y axis title.
#[component]
pub(crate) fn ResultChart(chart: ChartVm, #[prop(optional)] mini: bool, #[prop(optional, into)] y_title: Option<String>) -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    // resultChartDataVisibility (raw, burst, errors)
    let show_raw = RwSignal::new(true);
    let show_burst = RwSignal::new(true);
    let show_errors = RwSignal::new(true);
    let at_zero = Memo::new(move |_| ui.config.with(|c| c.start_graphs_at_zero));
    let n = chart.wpm.len().max(1);
    // smoothWithValueWindow(burst, 1, max * 0.25) unless "smoothed burst" is off
    let burst_data = Memo::new({
        let burst = chart.burst.clone();
        move |_| {
            if mini || !crate::the_rest::smoothed_burst() {
                return burst.clone();
            }
            let window = burst.iter().cloned().fold(f64::NEG_INFINITY, f64::max) * 0.25;
            smooth_with_value_window(&burst, 1, window)
        }
    });
    // getMinMax: the visible lines
    let raw_data = chart.raw.clone();
    let wpm_data = chart.wpm.clone();
    let shown_values = Memo::new(move |_| {
        let mut v = wpm_data.clone();
        if show_burst.get() {
            v.extend(burst_data.get());
        }
        if show_raw.get() {
            v.extend(raw_data.iter().cloned());
        }
        v
    });
    let max_speed = move || shown_values.with(|v| v.iter().cloned().fold(0.0_f64, f64::max).max(10.0));
    let min_speed = move || shown_values.with(|v| v.iter().cloned().fold(f64::INFINITY, f64::min));
    let max_err = chart.err.iter().cloned().max().unwrap_or(0).max(1) as f64;
    // in percent of the plot area
    let x = move |i: usize| if n <= 1 { 0.0 } else { 100.0 * i as f64 / (n - 1) as f64 };
    // the mini chart leaves its scales to Chart.js (no min / max), about
    // 208px tall
    let mini_ticks = move |lo: f64, hi: f64, precision: Option<i32>| chartjs_ticks(lo, hi, 208.0, precision);
    let bounds = move || {
        let (min_speed, max_speed) = (min_speed(), max_speed());
        if mini {
            let lo = if at_zero.get() || !min_speed.is_finite() { 0.0 } else { min_speed };
            let t = mini_ticks(lo, max_speed, None);
            return (t.first().copied().unwrap_or(0.0), t.last().copied().unwrap_or(10.0));
        }
        let top = (max_speed / 10.0).ceil() * 10.0;
        let bottom = if at_zero.get() || !min_speed.is_finite() { 0.0 } else { ((min_speed / 10.0).floor() * 10.0).max(0.0) };
        (bottom, if top > bottom { top } else { bottom + 10.0 })
    };
    let y = move |v: f64, (b, t): (f64, f64)| 100.0 * (1.0 - (v - b) / (t - b));
    let err_top = if mini { chartjs_ticks(0.0, max_err, 208.0, Some(0)).last().copied().unwrap_or(max_err) } else { max_err };
    let ye = move |v: f64| 100.0 * (1.0 - v / err_top);
    let wpm = chart.wpm.clone();
    let raw = StoredValue::new(chart.raw.clone());
    let path = move |data: &[f64], bt: (f64, f64)| {
        data.iter().enumerate().map(|(i, v)| format!("{}{:.2},{:.2}", if i == 0 { "M" } else { "L" }, x(i), y(*v, bt))).collect::<String>()
    };
    let ticks = move || {
        let (b, t) = bounds();
        if mini {
            return chartjs_skip(mini_ticks(b, t, None), 208.0);
        }
        (0..=4).map(|i| b + (t - b) * i as f64 / 4.0).collect::<Vec<f64>>()
    };
    // integer error ticks
    let err_step = (max_err / 4.0).ceil().max(1.0);
    let err_ticks: Vec<f64> = if mini {
        chartjs_skip(mini_ticks(0.0, max_err, Some(0)), 208.0)
    } else {
        (0..).map(|i| i as f64 * err_step).take_while(|t| *t <= max_err).collect()
    };
    let err = chart.err.clone();
    let labels = chart.labels.clone();
    let legend = |text: &'static str, sig: RwSignal<bool>, marker: AnyView, class: &'static str| view! {
        <button type="button" tabindex="-1" class=format!("textButton legendButton {class}") on:click=move |_| sig.update(|v| *v = !*v)>
            {marker}
            <div class:lineThrough=move || !sig.get()>{text}</div>
        </button>
    };
    let y_title = y_title.unwrap_or_else(|| "Words per Minute".into());
    view! {
        <div class="resultChartWrapper" class:miniResultChart=mini>
            <div class="chartLegend" class:hidden=mini>
                <button type="button" tabindex="-1" class="textButton legendButton"
                    on:click=move |_| controller::apply_setting("startGraphsAtZero", &serde_json::Value::Bool(!ui.config.with_untracked(|c| c.start_graphs_at_zero)))>
                    <i class="fa-chart-line fas"></i>"scale"
                </button>
                {legend("raw", show_raw, view! { <div class="legendLine dashed"></div> }.into_any(), "legendMain")}
                {legend("burst", show_burst, view! { <div class="legendLine"></div> }.into_any(), "legendSub")}
                {legend("errors", show_errors, view! { <i class="fa-times fas"></i> }.into_any(), "legendError")}
            </div>
            <div class="yTitle">{y_title}</div>
            <div class="yTitle right">"Errors"</div>
            <div class="plot">
                {move || ticks().into_iter().map(|t| {
                    let top = y(t, bounds());
                    view! {
                        <div class="gridLine" style:top=format!("{top}%")></div>
                        <div class="tick left" style:top=format!("{top}%")>{engine::format::js_number_to_string(t)}</div>
                    }
                }).collect_view()}
                {err_ticks.iter().map(|t| view! {
                    <div class="tick right" style:top=format!("{}%", ye(*t))>{engine::format::js_number_to_string(engine::js::math_round(*t))}</div>
                }).collect_view()}
                {labels.iter().enumerate().map(|(i, l)| view! {
                    <div class="tick bottom" style:left=format!("{}%", x(i))>{l.clone()}</div>
                }).collect_view()}
                <svg class="resultChart" viewBox="0 0 100 100" preserveAspectRatio="none">
                    <path class="burst" class:hidden=move || !show_burst.get() d=move || path(&burst_data.get(), bounds())/>
                    <path class="raw" class:hidden=move || !show_raw.get() || raw.with_value(Vec::is_empty) d=move || raw.with_value(|r| path(r, bounds()))/>
                    <path class="wpm" d=move || path(&wpm, bounds())/>
                </svg>
                {err.iter().enumerate().filter(|(_, e)| **e > 0).map(|(i, e)| view! {
                    <i class="fa-times fas errMark" class:hidden=move || !show_errors.get()
                        style:left=format!("{}%", x(i)) style:top=format!("{}%", ye(*e as f64))></i>
                }).collect_view()}
            </div>
        </div>
    }
}

#[component]
fn Footer() -> impl IntoView {
    use engine::config::QuickRestart;
    let ui = use_context::<Ui>().unwrap();
    let cl = use_context::<CommandLineState>().unwrap();
    let cfg = ui.config;
    let focus = move || ui.focus_mode.get();
    // states/hotkeys.ts + Kbd.tsx
    let quick_restart_key = move || match cfg.with(|c| c.quick_restart) {
        QuickRestart::Off => "tab > enter",
        QuickRestart::Tab => "tab",
        QuickRestart::Esc => "escape",
        QuickRestart::Enter => "enter",
    };
    let commandline_key = move || if cfg.with(|c| c.quick_restart == QuickRestart::Esc) { "tab" } else { "escape" };
    let is_mac = web_sys::window().and_then(|w| w.navigator().user_agent().ok()).is_some_and(|ua| ua.contains("Mac"));
    let is_firefox = web_sys::window().and_then(|w| w.navigator().user_agent().ok()).is_some_and(|ua| ua.contains("Firefox"));
    let link = |text: &'static str, icon: &'static str, href: &'static str| view! {
        <a class="textButton" href=href target="_blank" rel="noreferrer noopener">
            <i class=format!("{icon} fa-fw")></i>{text}
        </a>
    };
    let indicator = Memo::new(move |_| crate::theme::indicator());
    let theme_text = move || indicator.get().0;
    let theme_fav = move || indicator.get().1;
    view! {
        <footer id="footer">
            <Show when=move || cfg.with(|c| c.show_key_tips)>
                <div class="keyTips" class:faded=focus>
                    <div><kbd>{quick_restart_key}</kbd><span>"- restart test"</span></div>
                    <div>
                        <kbd>{commandline_key}</kbd>
                        {(!is_firefox).then(|| view! {
                            "\u{a0}or\u{a0}"<kbd>{if is_mac { "shift + cmd + p" } else { "shift + ctrl + p" }}</kbd>
                        })}
                        <span>"- command line"</span>
                    </div>
                </div>
            </Show>
            <div class="footerBottom" class:faded=focus>
                <div class="footerLinks">
                    <button type="button" class="textButton" on:click=move |_| crate::modals::show(crate::modals::ModalId::Contact)>
                        <i class="fa-envelope fas fa-fw"></i>"contact"
                    </button>
                    <button type="button" class="textButton" on:click=move |_| crate::modals::show(crate::modals::ModalId::Support)>
                        <i class="fa-donate fas fa-fw"></i>"support"
                    </button>
                    {link("github", "fa-code fas", "https://github.com/monkeytypegame/monkeytype")}
                    {link("discord", "fa-discord fab", "https://www.discord.gg/monkeytype")}
                    {link("twitter", "fa-twitter fab", "https://x.com/monkeytype")}
                    {link("terms", "fa-file-contract fas", "https://monkeytype.com/terms-of-service.html")}
                    {link("security", "fa-shield-alt fas", "https://monkeytype.com/security-policy.html")}
                    {link("privacy", "fa-lock fas", "https://monkeytype.com/privacy-policy.html")}
                </div>
                <div class="footerRight">
                    <button type="button" class="textButton" aria-label="Shift-click to toggle custom theme"
                        data-balloon-pos="left"
                        on:click=move |e: ev::MouseEvent| if let Some(key) = crate::theme::indicator_click(e.shift_key()) { cl.show_subgroup(ui, key) }>
                        <div class="relative">
                            <Show when=theme_fav>
                                <div class="favIndicator"><i class="fa-star fas" style="font-size: 0.5em"></i></div>
                            </Show>
                            <i class="fa-palette fas fa-fw"></i>
                        </div>
                        <div class="text">{theme_text}</div>
                    </button>
                    <button type="button" class="textButton flex" on:click=move |_| crate::version_history::show()>
                        <i class="fa-code-branch fas fa-fw"></i>
                        <div class="text">"localhost"</div>
                    </button>
                </div>
            </div>
        </footer>
    }
}

#[component]
fn Notifications() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    view! {
        <div id="notifications" data-ui-element="notifications" style:margin-top=move || format!("{}px", crate::banners::offset_top())>
            <Show when=move || ui.notifications.with(|n| n.iter().filter(|(_, _, l, _)| *l == 2).count() > 1)>
                <button type="button" class="clearAll" on:click=move |_| ui.notifications.set(Vec::new())>
                    <i class="fa-times fas"></i>"Clear all"
                </button>
            </Show>
            <For each=move || ui.notifications.get() key=|(id, _, _, _)| *id let:n>
                {
                    let (id, message, level, custom_title) = n;
                    let error = level == 2;
                    let (icon, title) = match level {
                        1 => ("fa-check-circle fas", "Success"),
                        2 => ("fa-times-circle fas", "Error"),
                        _ => ("fa-info-circle fas", "Notice"),
                    };
                    let title = custom_title.unwrap_or_else(|| title.to_string());
                    view! {
                        <div class="notificationWrap" class:hidden=move || ui.focus_mode.get()>
                            <div class="notification" class:error=error class:success=level == 1 class:notice=level == 0
                                on:click=move |_| ui.notifications.update(|v| v.retain(|(i, _, _, _)| *i != id))>
                                <div class="inner">
                                    <div class="title">
                                        <i class=icon></i>
                                        {title}
                                    </div>
                                    <div inner_html=message></div>
                                </div>
                            </div>
                        </div>
                    }
                }
            </For>
        </div>
    }
}

/// `showCommandline({ subgroupOverride })` for components outside the command line.
#[derive(Clone)]
pub struct CommandLineOpener(pub std::sync::Arc<dyn Fn(&str) + Send + Sync>);

/// Command line state (`CommandlineModal.tsx`).
#[derive(Clone, Copy)]
pub struct CommandLineState {
    /// Input mode: `(config key, prompt)`.
    pub input_mode: RwSignal<Option<(String, String)>>,
    pub open: RwSignal<bool>,
    pub input: RwSignal<String>,
    pub subgroup: RwSignal<Option<usize>>,
    /// The subgroups opened on the way to `subgroup` (`CommandlineLists` stack).
    pub parents: RwSignal<Vec<usize>>,
    pub active: RwSignal<usize>,
    /// The typed value's validation message.
    pub warning: RwSignal<Option<String>>,
    /// `hasError`: shakes for half a second after an invalid submit.
    pub has_error: RwSignal<bool>,
}

impl CommandLineState {
    fn new() -> Self {
        Self {
            input_mode: RwSignal::new(None),
            open: RwSignal::new(false),
            input: RwSignal::new(String::new()),
            subgroup: RwSignal::new(None),
            parents: RwSignal::new(Vec::new()),
            active: RwSignal::new(0),
            warning: RwSignal::new(None),
            has_error: RwSignal::new(false),
        }
    }

    /// An invalid submit: shake, and keep the command line open.
    fn shake(&self) {
        let has_error = self.has_error;
        has_error.set(true);
        let _ = set_timeout(move || has_error.set(false), std::time::Duration::from_millis(500));
    }

    fn show(&self) {
        self.input_mode.set(None);
        self.input.set(String::new());
        self.warning.set(None);
        self.subgroup.set(None);
        self.parents.set(Vec::new());
        self.active.set(0);
        self.open.set(true);
        let _ = set_timeout(
            || {
                if let Some(el) = document().get_element_by_id("commandLineInput") {
                    let _ = el.dyn_into::<web_sys::HtmlElement>().map(|e| e.focus());
                }
            },
            std::time::Duration::ZERO,
        );
    }

    /// `showCommandline({ subgroupOverride })`: open on one config key's list.
    fn show_subgroup(&self, ui: Ui, key: &str) {
        self.show();
        let (_, groups) = crate::commandline::build(&ui.config.get_untracked());
        if let Some(i) = groups.iter().position(|g| g.config_key.as_deref() == Some(key)) {
            self.subgroup.set(Some(i));
        }
    }


    fn hide(&self, ui: Ui) {
        self.open.set(false);
        // drop any theme preview
        let _ = ui;
        crate::theme::clear_preview();
        let _ = set_timeout(focus_input, std::time::Duration::ZERO);
    }
}

#[component]
fn CommandLine() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let cl = use_context::<CommandLineState>().unwrap();

    let custom_text_open = use_context::<CustomTextOpen>().unwrap().0;
    // rebuilt on open too: the commands' `available()` reads the page and the user
    let built = Memo::new(move |_| {
        cl.open.track();
        ui.page.track();
        crate::commandline::build(&ui.config.get())
    });
    let visible = Memo::new(move |_| {
        let (root, groups) = built.get();
        if cl.input_mode.get().is_some() {
            return Vec::new();
        }
        let input = cl.input.get();
        let single = ui.config.with(|c| c.single_list_command_line == engine::config::SingleListCommandLine::On);
        match cl.subgroup.get() {
            Some(i) => crate::commandline::filter(&groups[i].list, &input, false),
            // single list: nothing until something is typed
            None if single && input.is_empty() => Vec::new(),
            None if single && !input.trim_start_matches('>').trim().is_empty() => {
                // the auto switch theme pickers are not part of the single list
                // root order, each subgroup expanded in place; subgroups with no
                // root command (presets) at the end
                let skip = |g: &crate::commandline::Subgroup| matches!(g.config_key.as_deref(), Some("themeLight" | "themeDark"));
                let mut used = vec![false; groups.len()];
                let mut all: Vec<_> = Vec::new();
                // nested subgroups (custom font) expand in place too
                fn expand(
                    list: &[crate::commandline::Command],
                    groups: &[crate::commandline::Subgroup],
                    used: &mut [bool],
                    all: &mut Vec<crate::commandline::Command>,
                    skip: &dyn Fn(&crate::commandline::Subgroup) -> bool,
                ) {
                    for c in list {
                        match c.action {
                            crate::commandline::Action::Open(i) if !used[i] => {
                                used[i] = true;
                                if !skip(&groups[i]) {
                                    expand(&groups[i].list, groups, used, all, skip);
                                }
                            }
                            crate::commandline::Action::Open(_) => {}
                            _ => all.push(c.clone()),
                        }
                    }
                }
                expand(&root, &groups, &mut used, &mut all, &skip);
                for i in 0..groups.len() {
                    if !used[i] {
                        let list = groups[i].list.clone();
                        expand(&list, &groups, &mut used, &mut all, &skip);
                    }
                }
                crate::commandline::filter(&all, &input, true)
            }
            None => crate::commandline::filter(&root, &input, false),
        }
    });

    // theme preview while moving through themes
    Effect::new(move |_| {
        if !cl.open.get() {
            return;
        }
        let list = visible.get();
        if let Some(c) = list.get(cl.active.get()) {
            match &c.action {
                crate::commandline::Action::Set { key, value } if key == "theme" => {
                    if let Some(name) = value.as_str() {
                        crate::theme::preview(name, None);
                    }
                    return;
                }
                crate::commandline::Action::SetCustomTheme(colors) => {
                    crate::theme::preview("custom", Some(colors.clone()));
                    return;
                }
                _ => {}
            }
        }
        crate::theme::clear_preview();
    });

    let run = move |index: usize| {
        let list = visible.get_untracked();
        let Some(cmd) = list.get(index).cloned() else { return };
        match cmd.action {
            crate::commandline::Action::Open(g) => {
                if let Some(current) = cl.subgroup.get_untracked() {
                    cl.parents.update(|p| p.push(current));
                }
                cl.subgroup.set(Some(g));
                cl.input.set(String::new());
                cl.active.set(0);
            }
            crate::commandline::Action::Set { key, value } => {
                cl.hide(ui);
                controller::apply_setting(&key, &value);
            }
            crate::commandline::Action::ToggleFunbox(name) => {
                cl.hide(ui);
                controller::toggle_funbox(name);
            }
            crate::commandline::Action::SetCustomTheme(colors) => {
                cl.hide(ui);
                controller::apply_setting("customTheme", &serde_json::json!(true));
                controller::apply_setting("customThemeColors", &serde_json::json!(colors));
            }
            crate::commandline::Action::RandomizeTheme => {
                cl.hide(ui);
                crate::theme::randomize();
            }
            crate::commandline::Action::ToggleTag(id) => match id {
                Some(id) => crate::tags::toggle_tag_active(&id),
                None => crate::tags::set_active_tags(Vec::new()),
            },
            crate::commandline::Action::CreateTag => {
                cl.hide(ui);
                crate::tags::show_add_tag_modal();
            }
            crate::commandline::Action::ApplyPreset(id) => {
                cl.hide(ui);
                crate::tags::apply_preset(&id);
            }
            crate::commandline::Action::CreatePreset => {
                cl.hide(ui);
                if let Some(s) = crate::tags::state() {
                    s.modal.set(Some(crate::tags::TagModal::AddPreset));
                }
            }
            crate::commandline::Action::Input { key, display } => {
                let current = crate::commandline::current_value_string(&ui.config.get_untracked(), &key);
                cl.warning.set(None);
                cl.input_mode.set(Some((key, display)));
                cl.input.set(current);
            }
            crate::commandline::Action::RunInput(what, display, initial) => {
                cl.warning.set(None);
                cl.input_mode.set(Some((what.key(), display)));
                cl.input.set(initial);
            }
            crate::commandline::Action::Run(r) => {
                cl.hide(ui);
                run_command(ui, r, custom_text_open);
            }
        }
    };

    let on_keydown = move |e: web_sys::KeyboardEvent| {
        let len = visible.get_untracked().len().max(1);
        match e.key().as_str() {
            "ArrowDown" => {
                e.prevent_default();
                cl.active.update(|a| *a = (*a + 1) % len);
            }
            "Tab" if !e.shift_key() => {
                e.prevent_default();
                cl.active.update(|a| *a = (*a + 1) % len);
            }
            "ArrowUp" => {
                e.prevent_default();
                cl.active.update(|a| *a = (*a + len - 1) % len);
            }
            "Tab" => {
                e.prevent_default();
                cl.active.update(|a| *a = (*a + len - 1) % len);
            }
            "Enter" => {
                e.prevent_default();
                let input_mode = cl.input_mode.get_untracked();
                let input = cl.input.get_untracked();
                let config = ui.config.get_untracked();
                if let Some((key, _)) = &input_mode
                    && let Some(warning) = crate::commandline::input_warning(key, &input, &config)
                {
                    cl.warning.set(Some(warning));
                    cl.shake();
                } else if let Some((key, _)) = &input_mode
                    && key.starts_with('@')
                {
                    cl.hide(ui);
                    match key.as_str() {
                        "@searchProfile" if !input.trim().is_empty() => crate::profile::show(input.trim()),
                        "@importSettings" if !input.is_empty() => controller::apply_config_json(&input),
                        // lists/font-family.ts: spaces become underscores
                        "@customFontName" => controller::apply_setting("fontFamily", &serde_json::json!(input.replace(' ', "_"))),
                        k => {
                            if let Some(i) = k.strip_prefix("@backgroundFilter").and_then(|i| i.parse().ok())
                                && let Some(filter) = crate::commandline::background_filter_with(&config, i, &input)
                            {
                                controller::apply_setting("customBackgroundFilter", &serde_json::json!(filter));
                            }
                        }
                    }
                } else if let Some((key, _)) = input_mode {
                    // overrideValue: the background url is trimmed
                    let input = if key == "customBackground" { input.trim().to_string() } else { input };
                    if let Ok(value) = crate::commandline::parse_input(&key, &input, &config) {
                        cl.hide(ui);
                        controller::apply_setting(&key, &value);
                    }
                } else {
                    run(cl.active.get_untracked());
                }
            }
            "Escape" => {
                e.prevent_default();
                e.stop_propagation();
                // goBackOrHide
                if cl.input_mode.get_untracked().is_some() {
                    cl.input_mode.set(None);
                    cl.input.set(String::new());
                    cl.warning.set(None);
                } else if cl.subgroup.get_untracked().is_some() {
                    let mut parent = None;
                    cl.parents.update(|p| parent = p.pop());
                    cl.subgroup.set(parent);
                    cl.input.set(String::new());
                    cl.active.set(0);
                } else {
                    cl.hide(ui);
                }
            }
            _ => {}
        }
    };

    view! {
        <Show when=move || cl.open.get()>
            <div id="commandLineWrapper" on:mousedown=(move |e: ev::MouseEvent| {
                if e.target() == e.current_target() { cl.hide(ui); }
            })>
                <div id="commandLine" class="modal" class:animate-shake=move || cl.has_error.get()>
                    <div class="searchRow">
                        <i class=move || {
                            let icon = if cl.input_mode.get().is_some() || cl.subgroup.get().is_some() { "fa-chevron-right" } else { "fa-search" };
                            format!("{icon} fas fa-fw searchIcon")
                        }></i>
                        <input
                            id="commandLineInput"
                            type="text"
                            autocomplete="off"
                            placeholder=(move || match (cl.input_mode.get(), cl.subgroup.get()) {
                                (Some((_, d)), _) => d,
                                (None, Some(i)) => built.with(|(_, g)| g[i].title.clone()),
                                (None, None) => "Search...".to_string(),
                            })
                            prop:value=move || cl.input.get()
                            on:input=(move |e: ev::Event| {
                                let value = event_target_value(&e);
                                // the input commands' validation, as you type
                                let warning = cl.input_mode.with_untracked(|m| {
                                    m.as_ref().and_then(|(key, _)| ui.config.with_untracked(|c| crate::commandline::input_warning(key, &value, c)))
                                });
                                cl.warning.set(warning);
                                cl.input.set(value);
                                cl.active.set(0);
                            })
                            on:keydown=on_keydown
                        />
                    </div>
                    {move || cl.warning.get().map(|message| view! {
                        <div class="grid grid-cols-[auto_1fr] bg-sub-alt py-2 text-xs">
                            <i class="fas fa-fw fa-exclamation-triangle mx-[1.15rem] text-error"></i>
                            <div class="text-error">{message}</div>
                        </div>
                    })}
                    <div class="suggestions" class:hasItems=move || !visible.with(|v| v.is_empty())>
                        <For
                            each=(move || visible.get().into_iter().enumerate().collect::<Vec<(usize, crate::commandline::Command)>>())
                            key=(|(i, c): &(usize, crate::commandline::Command)| (*i, c.id.clone()))
                            let:item
                        >
                            {
                                let (i, c) = item;
                                let active_cfg = { let c = c.clone(); move || crate::commandline::is_active(&c, &ui.config.get()) };
                                let single = cl.subgroup.get_untracked().is_none() && c.parent.is_some();
                                let parent = c.parent.clone().unwrap_or_default();
                                let is_row_active = move || cl.active.get() == i;
                                let color = move || if is_row_active() { "textBg" } else { "textSub" };
                                let is_config = matches!(c.action, crate::commandline::Action::Set { .. } | crate::commandline::Action::ToggleFunbox(_) | crate::commandline::Action::ToggleTag(Some(_)));
                                // CommandIcon: in list mode the leading icon is the active check
                                let use_check = !single && is_config;
                                let fa = c.fa.clone().unwrap_or_else(|| "fa-chevron-right".into());
                                let theme = match &c.action {
                                    crate::commandline::Action::Set { key, value } if matches!(key.as_str(), "theme" | "themeLight" | "themeDark") =>
                                        value.as_str().and_then(theme_bubble_colors).map(|b| (value.as_str().unwrap_or_default().to_string(), b)),
                                    _ => None,
                                };
                                let is_theme = theme.is_some();
                                let font = match &c.action {
                                    crate::commandline::Action::Set { key, value } if key == "fontFamily" => value.as_str().map(|f| {
                                        if f == "Comic_Sans_MS" { "Comic Sans MS".to_string() } else {
                                            let system = crate::commandline::FONTS.iter().find(|(n, _)| n == f).is_none();
                                            format!("{}{}", f.replace('_', " "), if system { "" } else { " Preview" })
                                        }
                                    }),
                                    _ => None,
                                };
                                let check_class = { let a = active_cfg.clone(); move || format!("fa-check fas fa-fw mr2 {}{}", color(), if a() { "" } else { " invisible" }) };
                                let check_class2 = check_class.clone();
                                view! {
                                    <div
                                        class="entry"
                                        class:active=is_row_active
                                        class:themeEntry=is_theme
                                        style:font-family=font
                                        on:mousemove=(move |_| if cl.active.get_untracked() != i { cl.active.set(i) })
                                        on:click=(move |_| run(i))
                                    >
                                        <div>
                                            {if use_check {
                                                view! { <i class=check_class></i> }.into_any()
                                            } else {
                                                let fa = fa.clone();
                                                view! { <i class=move || format!("{fa} fas fa-fw mr2 {}", color())></i> }.into_any()
                                            }}
                                        </div>
                                        <div>
                                            {single.then(|| view! {
                                                {parent.clone()}
                                                <i class=move || format!("fa-chevron-right fas fa-fw mx2 {}", color())></i>
                                                {is_config.then(|| view! { <i class=check_class2.clone()></i> })}
                                            })}
                                            {c.display.clone()}
                                        </div>
                                        {theme.map(|(name, (bg, main, sub, text))| {
                                            let fav = move || ui.config.with(|c| c.fav_themes.contains(&name));
                                            view! {
                                                <div class="mr1" class:hidden=move || !fav()><i class="fa-star fas"></i></div>
                                                <div class="themeBubbles inset"
                                                    style=format!("--bubble-bg: {bg}; --bubble-main: {main}; --bubble-sub: {sub}; --bubble-text: {text};")></div>
                                            }
                                        })}
                                    </div>
                                }
                            }
                        </For>
                    </div>
                </div>
            </div>
        </Show>
    }
}

/// Whether the custom text modal is open.
#[derive(Clone, Copy)]
pub struct CustomTextOpen(pub RwSignal<bool>);

/// `CustomTextModal.tsx`.
/// `Strings.cleanTypographySymbols`.
fn clean_typography_symbols(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{201C}' | '\u{201D}' => out.push('"'),
            '\u{2019}' | '\u{2018}' => out.push('\''),
            ',' => out.push(','),
            '\u{2014}' | '\u{2013}' => out.push('-'),
            '\u{2026}' => out.push_str("..."),
            '\u{AB}' => out.push_str("<<"),
            '\u{BB}' => out.push_str(">>"),
            '\u{2007}' | '\u{202F}' | '\u{A0}' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// `Strings.replaceControlCharacters`.
fn replace_control_characters(text: &str) -> String {
    // /(?<!\\)\\t/g -> "\t"
    let chars: Vec<char> = text.chars().collect();
    let mut s = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && chars.get(i + 1) == Some(&'t') && (i == 0 || chars[i - 1] != '\\') {
            s.push('\t');
            i += 2;
        } else {
            s.push(chars[i]);
            i += 1;
        }
    }
    // /\\n/g -> " \n"
    let s = s.replace("\\n", " \n");
    // /([^\\]|^)\\n/gm -> "$1\n" (nothing is left to match after the line above)
    // /\\\\t/gm -> "\\t", /\\\\n/gm -> "\\n"
    s.replace("\\\\t", "\\t").replace("\\\\n", "\\n")
}

/// Collapse runs of spaces (`/ +/gm` -> " ").
fn collapse_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev = false;
    for c in text.chars() {
        if c == ' ' {
            if !prev {
                out.push(' ');
            }
            prev = true;
        } else {
            out.push(c);
            prev = false;
        }
    }
    out
}

/// `CustomTextModal.tsx`.
#[component]
fn CustomTextModal() -> impl IntoView {
    use engine::custom_text::{CustomTextForm, FormMode};
    let ui = use_context::<Ui>().unwrap();
    let open = use_context::<CustomTextOpen>().unwrap().0;
    let text = RwSignal::new(String::new());
    let pipe = RwSignal::new(false);
    let mode = RwSignal::new(FormMode::Simple);
    let limit_word = RwSignal::new(String::new());
    let limit_time = RwSignal::new(String::new());
    let limit_section = RwSignal::new(String::new());
    let file_ref: NodeRef<leptos::html::Input> = NodeRef::new();

    let chain = use_context::<crate::modals::CustomTextChain>().unwrap();
    let long_warning = RwSignal::new(false);
    let challenge_warning = RwSignal::new(false);
    let is_long_loaded = move || ui.custom_text_indicator.with_untracked(|i| i.as_ref().is_some_and(|(_, long)| *long));
    let disable_long_tracking = move || {
        controller::set_custom_text_indicator(None);
        ui.notify("Disabled long custom text progress tracking".into());
        long_warning.set(false);
    };
    let clean_up = move || engine::custom_text::clean_up_text(&text.get_untracked(), pipe.get_untracked());

    // handleIncomingData
    let handle_incoming = move || {
        let Some(data) = chain.incoming.get_untracked() else { return };
        chain.incoming.set(None);
        if !data.long && is_long_loaded() {
            disable_long_tracking();
        }
        if data.long {
            long_warning.set(true);
        }
        let delimiter = data.pipe_delimiter.unwrap_or(pipe.get_untracked());
        let incoming = match data.split_text {
            Some(words) => words.join(if delimiter { "|" } else { " " }),
            None => data.text.unwrap_or_default(),
        };
        let new_text = if data.set { incoming } else { format!("{} {incoming}", text.get_untracked()) };
        if let Some(p) = data.pipe_delimiter {
            pipe.set(p);
        }
        text.set(new_text);
        mode.set(FormMode::Simple);
        limit_word.set(clean_up().len().to_string());
        limit_time.set(String::new());
        limit_section.set(String::new());
    };

    // beforeShow: initState, or the chained child's data
    Effect::new(move |_| {
        if open.get() {
            if chain.chained.get_untracked() {
                chain.chained.set(false);
                handle_incoming();
                return;
            }
            let f = controller::custom_text_form();
            text.set(f.text);
            pipe.set(f.pipe_delimiter);
            mode.set(f.mode.unwrap_or(FormMode::Simple));
            limit_word.set(f.limit_word);
            limit_time.set(f.limit_time);
            limit_section.set(f.limit_section);
            long_warning.set(is_long_loaded());
            challenge_warning.set(crate::challenges::is_loaded());
        }
    });

    let submit = move || {
        let form = CustomTextForm {
            text: text.get_untracked(),
            mode: Some(mode.get_untracked()),
            limit_word: limit_word.get_untracked(),
            limit_time: limit_time.get_untracked(),
            limit_section: limit_section.get_untracked(),
            pipe_delimiter: pipe.get_untracked(),
        };
        if crate::challenges::is_loaded() {
            ui.notify("Challenge cleared".into());
            crate::challenges::clear();
        }
        if controller::apply_custom_text(form) {
            open.set(false);
        }
    };
    let limit_disabled = move || mode.get() == FormMode::Simple || long_warning.get() || challenge_warning.get();

    // handleDelimiterChange
    let set_delimiter = move |new_pipe: bool| {
        let current = pipe.get_untracked();
        let mut t = text.get_untracked();
        if current && !new_pipe {
            t = t.split('|').collect::<Vec<_>>().join(" ");
        } else if !current && new_pipe && !t.contains('|') {
            t = t.split(' ').collect::<Vec<_>>().join("|");
        }
        t = t.replace("\n ", "\n");
        text.set(t);
        pipe.set(new_pipe);
        if new_pipe && !limit_word.get_untracked().is_empty() {
            limit_word.set(String::new());
        }
        if !new_pipe {
            limit_section.set(String::new());
            limit_word.set(String::new());
        }
    };

    let group = |title: &'static str, icon: &'static str, sub: &'static str, children: AnyView| view! {
        <div class="ctGroup">
            <div class="ctGroupTitle"><i class=format!("{icon} fas fa-fw")></i>{title}</div>
            <div class="ctGroupSub">{sub}</div>
            {children}
        </div>
    };
    let mode_button = move |label: &'static str, m: FormMode| view! {
        <button type="button" class="button ctButton flex1" class:active=move || mode.get() == m on:click=move |_| mode.set(m)>{label}</button>
    };
    let tool = move |label: &'static str, f: fn(&str) -> String| view! {
        <button type="button" class="button ctButton fullWidth" on:click=move |_| text.update(|t| *t = f(t))>{label}</button>
    };
    let show_child = move |id: crate::modals::ModalId| move |_| chain.show_child(id);

    view! {
        <Show when=move || open.get()>
            <div id="CustomTextModal" class="modalWrapper ctWrapper" on:mousedown=(move |e: ev::MouseEvent| {
                if e.target() == e.current_target() { open.set(false); }
            })>
                <div class="modal customTextModal" tabindex="-1" on:keydown=(move |e: web_sys::KeyboardEvent| {
                    if e.key() == "Escape" { e.stop_propagation(); open.set(false); }
                })>
                    <form class="contents" on:submit=move |e: ev::SubmitEvent| { e.prevent_default(); submit(); }>
                        <div class="separatorLine ctSeparator"></div>
                        <div class="ctMain">
                            <div class="ctTopButtons">
                                <button type="button" class="button" on:click=move |_| {
                                    chain.to_save.set((clean_up(), pipe.get_untracked()));
                                    chain.show_child(crate::modals::ModalId::SaveCustomText);
                                }><i class="fa-save fas"></i>"save"</button>
                                <button type="button" class="button" on:click=show_child(crate::modals::ModalId::SavedTexts)><i class="fa-folder fas"></i>"saved texts"</button>
                            </div>
                            <div class="ctTextareaWrap">
                                <Show when=move || long_warning.get()>
                                    <div class="ctLongWarning" on:click=move |_| long_warning.set(false)>
                                        <div>
                                            <p class="ctLongWarningTitle">"A long custom text is currently loaded."<br/>"Editing the text will disable progress tracking."</p>
                                            <p class="ctLongWarningSub">"Click anywhere to start editing the text."</p>
                                        </div>
                                    </div>
                                </Show>
                                <Show when=move || challenge_warning.get()>
                                    <div class="ctLongWarning" on:click=move |_| challenge_warning.set(false)>
                                        <div>
                                            <p class="ctLongWarningTitle">"A challenge is currently loaded."<br/>"Editing the settings will clear the challenge."</p>
                                            <p class="ctLongWarningSub">"Click anywhere to edit."</p>
                                        </div>
                                    </div>
                                </Show>
                                <textarea class="ctTextarea" placeholder="type or paste your custom text"
                                    prop:value=move || text.get()
                                    on:input=(move |e: ev::Event| text.set(event_target_value(&e)))
                                    on:keydown=(move |e: web_sys::KeyboardEvent| {
                                        // handleTextareaKeydown: ctrl/cmd + enter submits, tab inserts a tab
                                        if e.key() == "Enter" && (e.ctrl_key() || e.meta_key()) {
                                            e.prevent_default();
                                            submit();
                                        }
                                    })
                                    on:keypress=(move |e: web_sys::KeyboardEvent| {
                                        // handleTextareaKeypress
                                        if long_warning.get_untracked() {
                                            e.prevent_default();
                                            return;
                                        }
                                        if is_long_loaded() {
                                            disable_long_tracking();
                                        }
                                    })
                                ></textarea>
                            </div>
                            <button type="submit" class="button ctOk" disabled=move || long_warning.get() || challenge_warning.get()>"ok"</button>
                        </div>
                        <div class="ctSidebar" class:ctDisabled=move || long_warning.get() || challenge_warning.get()>
                            {group("Mode", "fa-cog", "Change the way words are generated.", view! {
                                <div class="ctRow">
                                    {mode_button("simple", FormMode::Simple)}
                                    {mode_button("repeat", FormMode::Repeat)}
                                    {mode_button("shuffle", FormMode::Shuffle)}
                                    {mode_button("random", FormMode::Random)}
                                </div>
                            }.into_any())}
                            {group("Limit", "fa-step-forward", "Control how many words to generate or for how long you want to type.", view! {
                                <div class="ctRow ctLimit">
                                    <input type="number" min="0" placeholder="words" class="input" class:hidden=move || pipe.get()
                                        disabled=limit_disabled prop:value=move || limit_word.get()
                                        on:input=move |e| { limit_word.set(event_target_value(&e)); limit_time.set(String::new()); limit_section.set(String::new()); }/>
                                    <input type="number" min="0" placeholder="sections" class="input" class:hidden=move || !pipe.get()
                                        disabled=limit_disabled prop:value=move || limit_section.get()
                                        on:input=move |e| { limit_section.set(event_target_value(&e)); limit_word.set(String::new()); limit_time.set(String::new()); }/>
                                    <span class="ctOr">"or"</span>
                                    <input type="number" min="0" placeholder="time" class="input"
                                        disabled=limit_disabled prop:value=move || limit_time.get()
                                        on:input=move |e| { limit_time.set(event_target_value(&e)); limit_word.set(String::new()); limit_section.set(String::new()); }/>
                                </div>
                            }.into_any())}
                            {group("Word delimiter", "fa-grip-lines-vertical", "Change how words are separated. Using the pipe delimiter allows you to randomize groups of words.", view! {
                                <div class="ctRow">
                                    <button type="button" class="button ctButton flex1" class:active=move || pipe.get() on:click=move |_| set_delimiter(true)>"pipe"</button>
                                    <button type="button" class="button ctButton flex1" class:active=move || !pipe.get() on:click=move |_| set_delimiter(false)>"space"</button>
                                </div>
                            }.into_any())}
                            <div class="separatorLine"></div>
                            <div class="ctTools">
                                <input type="file" class="hidden" accept=".txt" node_ref=file_ref on:change=move |e: ev::Event| {
                                    use wasm_bindgen::JsCast;
                                    let Some(input) = e.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
                                    let Some(file) = input.files().and_then(|f| f.get(0)) else { return };
                                    let promise = file.text();
                                    wasm_bindgen_futures::spawn_local(async move {
                                        if let Ok(v) = wasm_bindgen_futures::JsFuture::from(promise).await
                                            && let Some(t) = v.as_string()
                                        {
                                            text.set(t);
                                        }
                                    });
                                    input.set_value("");
                                }/>
                                <button type="button" class="button ctButton" on:click=move |_| if let Some(f) = file_ref.get_untracked() { f.click() }>
                                    <i class="fa-file-import fas"></i>"open file"
                                </button>
                                <button type="button" class="button ctButton" on:click=show_child(crate::modals::ModalId::WordFilter)><i class="fa-filter fas"></i>"words filter"</button>
                                <button type="button" class="button ctButton" on:click=show_child(crate::modals::ModalId::CustomGenerator)><i class="fa-cogs fas"></i>"custom generator"</button>
                            </div>
                            {group("Remove zero-width characters", "fa-text-width", "Fully remove zero-width characters.",
                                tool("apply", |t| t.chars().filter(|c| !matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}')).collect()).into_any())}
                            {group("Remove fancy typography", "fa-pen-fancy", "Standardises typography symbols (for example \u{201c} and \u{201d} become \")",
                                tool("apply", clean_typography_symbols).into_any())}
                            {group("Replace control characters", "fa-code", "Replace control characters (\\n becomes a new line and \\t becomes a tab)",
                                tool("apply", replace_control_characters).into_any())}
                            <div class="ctGroup">
                                <div class="ctGroupTitle"><i class="fa-level-down-alt fas fa-fw fa-rotate-90"></i>"Replace new lines with spaces"</div>
                                <div class="ctGroupSub">"Replace all new line characters with spaces. Can automatically add periods to the end of lines if you wish."</div>
                                <div class="ctRow">
                                    <button type="button" class="button ctButton flex1" on:click=move |_| text.update(|t| *t = collapse_spaces(&t.replace('\n', " ")))>"space"</button>
                                    <button type="button" class="button ctButton flex1" on:click=move |_| text.update(|t| *t = collapse_spaces(&t.replace('\n', ". ").replace(".. ", ". ")))>"period + space"</button>
                                </div>
                            </div>
                        </div>
                    </form>
                </div>
            </div>
        </Show>
    }
}

#[component]
fn LiveStats() -> impl IntoView {
    use engine::config::{LiveStyle, TimerColor, TimerStyle};
    let ui = use_context::<Ui>().unwrap();
    let cfg = ui.config;
    // showLiveStats: isTestActive() && isFocusMode()
    let live = move || ui.live.get().filter(|_| ui.focus_mode.get());
    let color_class = move || match cfg.with(|c| c.timer_color) {
        TimerColor::Main => "timerColorMain",
        TimerColor::Sub => "timerColorSub",
        TimerColor::Text => "timerColorText",
        TimerColor::Black => "timerColorBlack",
    };
    let opacity = move || cfg.with(|c| c.timer_opacity.as_str().to_string());
    let timer_style = move || cfg.with(|c| c.timer_style);
    let shown = move |style: LiveStyle, which: fn(&engine::config::Config) -> LiveStyle| {
        live().is_some() && cfg.with(|c| which(c) == style)
    };
    view! {
        <div id="barTimer" class=color_class
            style:opacity=move || if live().is_some() && timer_style() == TimerStyle::Bar && cfg.with(|c| c.mode != Mode::Zen) { opacity() } else { "0".to_string() }
            style:width=move || live().map(|l| format!("{}vw", l.bar.0)).unwrap_or_else(|| "0vw".into())
            style:transition-duration=move || live().map(|l| format!("{}ms", l.bar.1)).unwrap_or_default()
            style:transition-timing-function=move || if live().is_some_and(|l| l.bar.2) { "linear" } else { "ease" }
        ></div>
        <div id="liveStatsTextTop" class=color_class style:opacity=opacity>
            <div class="wrapper">
                <Show when=move || live().is_some() && matches!(timer_style(), TimerStyle::Text | TimerStyle::FlashText)>
                    <div>{move || live().map(|l| if l.flash_hidden { String::new() } else { l.timer }).unwrap_or_default()}</div>
                </Show>
            </div>
        </div>
        <div id="liveStatsMini" class=color_class style:opacity=opacity><div class="inner">
            <Show when=move || live().is_some() && matches!(timer_style(), TimerStyle::Mini | TimerStyle::FlashMini)>
                <div style:opacity=move || if live().is_some_and(|l| l.flash_hidden) { "0" } else { "1" }>
                    {move || live().map(|l| l.timer).unwrap_or_default()}
                </div>
            </Show>
            <Show when=move || shown(LiveStyle::Mini, |c| c.live_speed_style)><div>{move || live().map(|l| l.speed).unwrap_or_default()}</div></Show>
            <Show when=move || shown(LiveStyle::Mini, |c| c.live_acc_style)><div>{move || live().map(|l| l.acc).unwrap_or_default()}</div></Show>
            <Show when=move || shown(LiveStyle::Mini, |c| c.live_burst_style)><div>{move || live().map(|l| l.burst).unwrap_or_default()}</div></Show>
        </div></div>
        <div id="liveStatsTextBottom" class=color_class style:opacity=opacity>
            <div class="wrapper">
                <Show when=move || shown(LiveStyle::Text, |c| c.live_speed_style)><div>{move || live().map(|l| l.speed).unwrap_or_default()}</div></Show>
                <Show when=move || shown(LiveStyle::Text, |c| c.live_acc_style)><div>{move || live().map(|l| l.acc).unwrap_or_default()}</div></Show>
                <Show when=move || shown(LiveStyle::Text, |c| c.live_burst_style)><div>{move || live().map(|l| l.burst).unwrap_or_default()}</div></Show>
            </div>
        </div>
    }
}

/// `components/core/CustomBackground.tsx`.
#[component]
fn CustomBackground() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let cfg = ui.config;
    let loaded = ui.custom_background_loaded;
    // a local file takes priority over the url; a memo, so only a new url
    // (not any config change) resets `loaded`
    let url_memo = Memo::new(move |_| ui.local_background.get().unwrap_or_else(|| cfg.with(|c| c.custom_background.clone())));
    let url = move || url_memo.get();
    Effect::new(move |_| {
        url_memo.track();
        loaded.set(false);
    });
    let style = move || {
        cfg.with(|c| {
            let [blur, brightness, saturate, opacity] = c.custom_background_filter;
            let n = engine::format::js_number_to_string;
            let mut filters = Vec::new();
            if blur != 0.0 { filters.push(format!("blur({}rem)", n(blur))); }
            if brightness != 1.0 { filters.push(format!("brightness({})", n(brightness))); }
            if saturate != 1.0 { filters.push(format!("saturate({})", n(saturate))); }
            if opacity != 1.0 { filters.push(format!("opacity({})", n(opacity))); }
            let fit = match c.custom_background_size {
                engine::config::CustomBackgroundSize::Max => String::new(),
                s => format!("object-fit:{};", s.as_str()),
            };
            format!(
                "filter:{};width:calc(100% + {}rem);height:calc(100% + {}rem);transform:scale({});top:-{}rem;{fit}",
                filters.join(" "),
                n(blur * 8.0),
                n(blur * 8.0),
                n(1.0 + blur / 100.0),
                n(blur * 4.0)
            )
        })
    };
    view! {
        <div class="customBackground">
            <Show when=move || !url().is_empty()>
                <img src=url alt="" class:hidden=move || !loaded.get() style=style
                    on:load=move |_| loaded.set(true)
                    on:error=move |_| {
                        loaded.set(false);
                        ui.notify("Custom background link is either temporarily unavailable or expired. Please make sure the URL is correct or change it".into());
                    }/>
            </Show>
        </div>
    }
}

/// `CapsWarning.tsx`.
#[component]
fn CapsWarning() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let shown = move || ui.config.with(|c| c.caps_lock_warning) && ui.caps_lock.get();
    view! {
        <Show when=shown>
            <div class="pointer-events-none absolute -top-10 left-1/2 z-999 flex -translate-x-1/2 -translate-y-1/2 items-center gap-2 rounded-(--roundness) bg-main p-4 px-8 text-base text-bg">
                <i class="fas fa-lock"></i>
                "Caps Lock"
            </div>
        </Show>
    }
}

/// `FunboxTimer.tsx`.
#[component]
fn FunboxTimer(id: &'static str, #[prop(into)] visible: Signal<bool>, #[prop(into)] text: Signal<String>, #[prop(default = true)] animated: bool) -> impl IntoView {
    let content = move || view! {
        <div class="pointer-events-none absolute -top-24 left-1/2 w-max -translate-x-1/2 select-none">
            <div id=id class="rounded-(--roundness) bg-main p-4 text-center text-base text-bg">{move || text.get()}</div>
        </div>
    };
    if animated {
        view! { <crate::xp_bar::FadeShow when=visible>{content()}</crate::xp_bar::FadeShow> }.into_any()
    } else {
        view! { <Show when=move || visible.get()>{content()}</Show> }.into_any()
    }
}

/// `MemoryFunboxTimer.tsx`: counts the time to memorise the words down, then
/// hides them.
#[component]
fn MemoryFunboxTimer() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let remaining = RwSignal::new(0i64);
    let interval = StoredValue::new(None::<leptos::leptos_dom::helpers::IntervalHandle>);
    Effect::new(move |_| {
        let duration = ui.memory_timer.get();
        if let Some(h) = interval.get_value() {
            h.clear();
            interval.set_value(None);
        }
        let Some(duration) = duration else {
            remaining.set(0);
            return;
        };
        remaining.set(duration);
        let handle = leptos::leptos_dom::helpers::set_interval(
            move || {
                remaining.update(|r| *r -= 1);
                if remaining.get_untracked() <= 0 {
                    ui.memory_timer.set(None);
                    ui.words_wrapper_hidden.set(true);
                }
            },
            std::time::Duration::from_secs(1),
        );
        interval.set_value(handle.ok());
    });
    view! {
        <FunboxTimer
            id="memoryTimer"
            visible=Signal::derive(move || remaining.get() > 0)
            text=Signal::derive(move || format!("Time left to memorise all words: {}s", remaining.get()))
            animated=false
        />
    }
}

/// `smoothWithValueWindow(arr, windowSize, valueWindowSize)`: each value
/// averaged with its neighbours that are within the value window.
fn smooth_with_value_window(arr: &[f64], window: usize, value_window: f64) -> Vec<f64> {
    (0..arr.len())
        .map(|i| {
            let current = arr[i];
            let from = i.saturating_sub(window);
            let to = (i + window + 1).min(arr.len());
            let (sum, count) = arr[from..to]
                .iter()
                .filter(|v| (*v - current).abs() <= value_window)
                .fold((0.0, 0), |(s, c), v| (s + v, c + 1));
            if count > 0 { sum / count as f64 } else { current }
        })
        .collect()
}

/// The `exec` of the command line's commands that aren't settings.
fn run_command(ui: Ui, r: crate::commandline::Run, custom_text_open: RwSignal<bool>) {
    use crate::commandline::Run;
    use engine::session::RestartOptions;
    match r {
        Run::NextTest => controller::restart(RestartOptions::default()),
        Run::RepeatTest => controller::restart(RestartOptions { with_same_wordset: true, ..Default::default() }),
        Run::PractiseMissed => controller::start_practise(engine::practise_words::Missed::Words, false),
        Run::PractiseSlow => controller::start_practise(engine::practise_words::Missed::Off, true),
        Run::PractiseBoth => controller::start_practise(engine::practise_words::Missed::Words, true),
        Run::PractiseCustom => crate::modals::show(crate::modals::ModalId::PractiseWords),
        Run::ToggleWordHistory => ui.history_toggle.update(|n| *n += 1),
        Run::CopyScreenshot => {
            let _ = set_timeout(|| controller::screenshot_result(false), std::time::Duration::from_millis(500));
        }
        Run::DownloadScreenshot => {
            let _ = set_timeout(|| controller::screenshot_result(true), std::time::Duration::from_millis(500));
        }
        Run::CopyWords => controller::copy_words_list(),
        Run::CustomText => custom_text_open.set(true),
        Run::QuoteSearch => {
            controller::apply_setting("mode", &serde_json::json!("quote"));
            crate::modals::show(crate::modals::ModalId::QuoteSearch);
        }
        Run::AddQuoteFavorite => crate::quotes_ui::set_current_quote_favorite(true),
        Run::RemoveQuoteFavorite => crate::quotes_ui::set_current_quote_favorite(false),
        Run::BailOutNo => {}
        Run::BailOut => controller::bail_out(),
        Run::ShareTestSettings => crate::modals::show(crate::modals::ModalId::ShareTestSettings),
        Run::AddThemeFavorite | Run::RemoveThemeFavorite => {
            let (mut favs, theme) = ui.config.with_untracked(|c| (c.fav_themes.clone(), c.theme.clone()));
            let theme = crate::theme::current_random_theme().unwrap_or(theme);
            if r == Run::AddThemeFavorite {
                if !favs.contains(&theme) {
                    favs.push(theme);
                }
            } else {
                favs.retain(|t| *t != theme);
            }
            controller::apply_setting("favThemes", &serde_json::json!(favs));
        }
        Run::ViewTypingPage => controller::show_test(),
        Run::ViewLeaderboards => controller::show_page(Page::Leaderboards),
        Run::ViewAbout => controller::show_page(Page::About),
        Run::ViewSettings => controller::show_page(Page::Settings),
        Run::ViewAccount => controller::show_page(if crate::account::is_authenticated() { Page::Account } else { Page::Login }),
        Run::ToggleFullscreen => toggle_fullscreen(),
        Run::ClearNotifications => ui.notifications.set(Vec::new()),
        Run::LocalBackground => controller::pick_local_file(ui, controller::LOCAL_BACKGROUND_KEY, "image/*"),
        Run::LocalFont => controller::pick_local_file(ui, controller::LOCAL_FONT_KEY, "font/woff,font/woff2,font/ttf,font/otf"),
        Run::RemoveCustomBackground => {
            controller::file_store(ui, controller::LOCAL_BACKGROUND_KEY, None);
            controller::apply_setting("customBackground", &serde_json::json!(""));
        }
        Run::RemoveLocalFont => controller::file_store(ui, controller::LOCAL_FONT_KEY, None),
        Run::ClearSwCache => {
            wasm_bindgen_futures::spawn_local(async {
                if let Some(caches) = js_get(&window(), "caches") {
                    for name in js_call_array(&caches, "keys").await {
                        let _ = js_call_promise(&caches, "delete", &name).await;
                    }
                }
                let _ = window().location().reload();
            });
        }
        Run::GetSwCache => {
            wasm_bindgen_futures::spawn_local(async {
                let names = match js_get(&window(), "caches") {
                    Some(caches) => js_call_array(&caches, "keys").await.iter().filter_map(|v| v.as_string()).collect::<Vec<_>>().join(","),
                    None => String::new(),
                };
                let _ = window().alert_with_message(&names);
            });
        }
        Run::CopyResultStats => controller::copy_last_event_log(),
        Run::ShowFpsCounter => crate::overlays::show_fps_counter(true),
        Run::HideFpsCounter => crate::overlays::show_fps_counter(false),
        Run::FixSkillIssue => crate::overlays::fix_skill_issue(),
        Run::JoinDiscord => {
            let _ = window().open_with_url("https://discord.gg/monkeytype");
        }
        Run::SignOut => crate::account::sign_out(),
        Run::LoadChallenge(i) => crate::challenges::load(i),
    }
}

fn js_get(target: &wasm_bindgen::JsValue, key: &str) -> Option<wasm_bindgen::JsValue> {
    js_sys::Reflect::get(target, &key.into()).ok().filter(|v| !v.is_undefined() && !v.is_null())
}

async fn js_call_promise(target: &wasm_bindgen::JsValue, method: &str, arg: &wasm_bindgen::JsValue) -> Option<wasm_bindgen::JsValue> {
    let f: js_sys::Function = js_get(target, method)?.dyn_into().ok()?;
    let p: js_sys::Promise = f.call1(target, arg).ok()?.dyn_into().ok()?;
    wasm_bindgen_futures::JsFuture::from(p).await.ok()
}

async fn js_call_array(target: &wasm_bindgen::JsValue, method: &str) -> Vec<wasm_bindgen::JsValue> {
    let Some(f) = js_get(target, method).and_then(|f| f.dyn_into::<js_sys::Function>().ok()) else { return Vec::new() };
    let Some(p) = f.call0(target).ok().and_then(|p| p.dyn_into::<js_sys::Promise>().ok()) else { return Vec::new() };
    match wasm_bindgen_futures::JsFuture::from(p).await {
        Ok(v) => js_sys::Array::from(&v).iter().collect(),
        Err(_) => Vec::new(),
    }
}

/// `toggleFullscreen()`.
fn toggle_fullscreen() {
    let doc: wasm_bindgen::JsValue = document().into();
    let call = |target: &wasm_bindgen::JsValue, method: &str| {
        if let Some(f) = js_get(target, method).and_then(|f| f.dyn_into::<js_sys::Function>().ok()) {
            let _ = f.call0(target);
        }
    };
    if js_get(&doc, "fullscreenElement").is_some() {
        call(&doc, "exitFullscreen");
    } else if let Some(root) = document().document_element() {
        call(&root.into(), "requestFullscreen");
    }
}

/// `Premid.tsx`: hidden elements the PreMiD browser extension reads to show
/// Discord rich presence.
#[component]
fn Premid() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let test_mode = move || {
        // getMode2(config, getCurrentQuote())
        let quote_id = controller::current_quote().map(|q| q.id);
        ui.config.with(|c| {
            let mode2 = c.mode2(quote_id);
            let funbox = if c.funbox.is_empty() { String::new() } else { format!(" {}", c.funbox.join(" ")) };
            let mode = serde_json::to_value(c.mode).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            format!("{mode} {mode2} {}{funbox}", c.language.replace('_', " "))
        })
    };
    let seconds_left = move || {
        let seconds = ui.live.with(|l| l.as_ref().map(|l| l.seconds).unwrap_or(0.0));
        engine::format::js_number_to_string(ui.config.with(|c| c.time) as f64 - seconds)
    };
    view! {
        <div id="premidTestMode" class="hidden">{test_mode}</div>
        <div id="premidSecondsLeft" class="hidden">{seconds_left}</div>
    }
}
