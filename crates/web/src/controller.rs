//! Glue between the browser and `engine::session::TestSession`: the real
//! words textarea, timers, fetching data, and the layout pass that upstream
//! does in `words-layout.ts` (line jumps) and `caret.ts`.

use std::{cell::RefCell, collections::HashMap};

use engine::{
    config::{CompositionDisplay, Config, IndicateTypos, Mode, TapeMode},
    format::Formatting,
    random::Random,
    render::{create_letters, create_zen_letters, LetterSettings, RenderedLetter},
    session::{
        BeforeInput, Effect, FinishOutcome, InitError, InputElement, InputKind, KeyEvent, RestartOptions,
        RestartOutcome, TestSession, TimerNext, UiHooks,
    },
    words::{data::{LanguageObject, QuoteFile}, test_words::CommitChar},
};
use leptos::prelude::*;
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::{HtmlElement, HtmlTextAreaElement};

use crate::view_model::*;

// ---------------------------------------------------------------------------
// browser plumbing
// ---------------------------------------------------------------------------

fn window() -> web_sys::Window {
    web_sys::window().expect("window")
}

fn document() -> web_sys::Document {
    window().document().expect("document")
}

pub fn perf_now() -> f64 {
    window().performance().map(|p| p.now()).unwrap_or(0.0)
}

fn date_now() -> f64 {
    js_sys::Date::now()
}

fn set_timeout(ms: f64, f: impl FnOnce() + 'static) -> i32 {
    let cb = Closure::once_into_js(f);
    window()
        .set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), ms.max(0.0).round() as i32)
        .unwrap_or(0)
}

fn clear_timeout(handle: i32) {
    window().clear_timeout_with_handle(handle);
}

/// Resolves after pending renders flush. A zero-delay timeout rather than an
/// animation frame, which never fires while the tab is hidden.
async fn next_frame() {
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 0);
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

fn request_animation_frame(f: impl FnOnce() + 'static) {
    let cb = Closure::once_into_js(f);
    let _ = window().request_animation_frame(cb.unchecked_ref());
}

fn by_id<T: JsCast>(id: &str) -> Option<T> {
    document().get_element_by_id(id).and_then(|e| e.dyn_into::<T>().ok())
}

fn local_storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}

pub async fn fetch_text(path: &str) -> Result<String, String> {
    let resp = wasm_bindgen_futures::JsFuture::from(window().fetch_with_str(path)).await.map_err(|e| format!("{e:?}"))?;
    let resp: web_sys::Response = resp.dyn_into().map_err(|_| "not a response".to_string())?;
    if !resp.ok() {
        return Err(format!("{} {}", resp.status(), path));
    }
    let text = wasm_bindgen_futures::JsFuture::from(resp.text().map_err(|e| format!("{e:?}"))?)
        .await
        .map_err(|e| format!("{e:?}"))?;
    text.as_string().ok_or_else(|| "body is not text".into())
}

/// `Math.random()`.
struct MathRandom;
impl Random for MathRandom {
    fn random(&mut self) -> f64 {
        js_sys::Math::random()
    }
}

/// The real `#wordsInput` textarea.
struct TextArea(HtmlTextAreaElement);
impl InputElement for TextArea {
    fn value(&self) -> String {
        self.0.value()
    }
    fn set_value(&mut self, value: String) {
        self.0.set_value(&value);
    }
}

fn textarea() -> Option<TextArea> {
    by_id::<HtmlTextAreaElement>("wordsInput").map(TextArea)
}

fn active_word_el() -> Option<HtmlElement> {
    document().query_selector("#words .word.active").ok().flatten().and_then(|e| e.dyn_into().ok())
}

fn word_el(index: usize) -> Option<HtmlElement> {
    document()
        .query_selector(&format!("#words .word[data-wordindex=\"{index}\"]"))
        .ok()
        .flatten()
        .and_then(|e| e.dyn_into().ok())
}

/// Layout queries the input handlers make.
struct WebUi {
    first_rendered: usize,
}

impl UiHooks for WebUi {
    fn would_active_word_overflow(&self, _input: &str, data: &str) -> bool {
        // `wouldActiveWordOverflow`: render one more letter into the active
        // word and see whether it moved or wrapped
        let Some(word) = active_word_el() else { return true };
        let base_top = word.offset_top();
        let base_height = word.offset_height();
        let Ok(probe) = document().create_element("letter") else { return false };
        probe.set_text_content(Some(data));
        if word.append_child(&probe).is_err() {
            return false;
        }
        let top = word.offset_top();
        let height = word.offset_height();
        let _ = word.remove_child(&probe);
        top > base_top || height > base_height
    }

    fn is_word_rendered(&self, index: usize) -> bool {
        index >= self.first_rendered
    }
}

// ---------------------------------------------------------------------------
// the controller
// ---------------------------------------------------------------------------

pub struct Controller {
    pub session: TestSession,
    /// `TodayTracker` seconds (signed out: this session).
    today_seconds: f64,
    /// `getLastEventLog()`.
    last_event_log: Option<engine::events::types::EventLog>,
    /// `replay.ts` module state and its pending timeouts.
    replay: engine::replay::Replay,
    replay_timeouts: Vec<i32>,
    replay_state: &'static str,
    /// `practise-words.ts` module state.
    practise: engine::practise_words::PractiseWords,
    languages: HashMap<String, LanguageObject>,
    timer_handle: Option<i32>,
    /// `wordsRenderState.firstRenderedWordIndex`.
    first_rendered: usize,
    current_test_line: u32,
    laid_out_active: Option<(usize, i32)>,
    /// Stop-on-letter shows the rejected letter until the next input.
    visual_override: Option<String>,
    /// `currentLiveStats`.
    live: engine::live_stats::CurrentLiveStats,
    /// Layout emulation (`layout-emulator.ts`) and the loaded layout.
    layout_emulator: engine::layout_emulator::LayoutEmulator,
    layout: Option<(String, engine::layout_emulator::LayoutObject)>,
    /// `pace-caret.ts` state, its pending timeout, and where it is.
    pace: engine::pace_caret::PaceCaret,
    pace_timer: Option<i32>,
    pace_pos: Option<(i64, i64, f64)>,
    ui: Ui,
}

thread_local! {
    static CTRL: RefCell<Option<Controller>> = const { RefCell::new(None) };
    /// The view model, readable while the controller is busy.
    static UI: std::cell::Cell<Option<Ui>> = const { std::cell::Cell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Controller) -> R) -> Option<R> {
    CTRL.with(|c| c.borrow_mut().as_mut().map(f))
}

/// A read for views and commands, which can run while the controller is busy
/// (a signal set inside [`with`] re-renders synchronously): `None` then.
fn peek<R>(f: impl FnOnce(&Controller) -> R) -> Option<R> {
    CTRL.with(|c| c.try_borrow().ok().and_then(|c| c.as_ref().map(f)))
}

const CONFIG_KEY: &str = "config";
const CUSTOM_TEXT_KEY: &str = "customTextSettings";

/// The custom text modal's submit: new settings, custom mode, restart.
pub fn apply_custom_text(form: engine::custom_text::CustomTextForm) -> bool {
    let ok = with(|c| match engine::custom_text::submit(&form, &c.session.custom_text) {
        Ok(r) => {
            for n in r.notices {
                c.ui.notify(n);
            }
            c.session.custom_text = r.settings;
            if let (Some(s), Ok(j)) = (local_storage(), serde_json::to_string(&c.session.custom_text)) {
                let _ = s.set_item(CUSTOM_TEXT_KEY, &j);
            }
            if c.session.config.mode != Mode::Custom {
                c.session.config.set_with_overrides("mode", |cfg| cfg.mode = Mode::Custom);
                save_config(&c.session.config);
                c.ui.config.set(c.session.config.clone());
            }
            true
        }
        Err(msg) => {
            c.ui.notify(msg);
            false
        }
    })
    .unwrap_or(false);
    if ok {
        restart(RestartOptions::default());
    }
    ok
}

/// CustomTextModal `initState`: the form from the current custom text.
pub fn custom_text_form() -> engine::custom_text::CustomTextForm {
    use engine::{custom_text::FormMode, events::types::CustomTextLimitMode, words::data::CustomTextMode};
    with(|c| {
        let ct = &c.session.custom_text;
        let mut mode = match ct.mode {
            CustomTextMode::Repeat => FormMode::Repeat,
            CustomTextMode::Random => FormMode::Random,
            CustomTextMode::Shuffle => FormMode::Shuffle,
        };
        if mode == FormMode::Repeat && ct.limit_mode != CustomTextLimitMode::Time && ct.limit_value as usize == ct.text.len() {
            mode = FormMode::Simple;
        }
        let mut form = engine::custom_text::CustomTextForm {
            mode: Some(mode),
            pipe_delimiter: ct.pipe_delimiter,
            ..Default::default()
        };
        if mode != FormMode::Simple {
            let v = ct.limit_value.to_string();
            match ct.limit_mode {
                CustomTextLimitMode::Word => form.limit_word = v,
                CustomTextLimitMode::Time => form.limit_time = v,
                CustomTextLimitMode::Section => form.limit_section = v,
            }
        }
        // .join(delimiter).replace(/^ +/gm, "")
        let joined = ct.text.join(if ct.pipe_delimiter { "|" } else { " " });
        form.text = joined.split('\n').map(|l| l.trim_start_matches(' ')).collect::<Vec<_>>().join("\n");
        form
    })
    .unwrap_or_default()
}


fn load_config() -> Config {
    local_storage()
        .and_then(|s| s.get_item(CONFIG_KEY).ok().flatten())
        .and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok())
        .map(|v| Config::from_partial_json(&v))
        .unwrap_or_default()
}

thread_local! {
    /// The config as last saved, to find the keys a change touched.
    static SAVED_CONFIG: std::cell::RefCell<Option<serde_json::Map<String, serde_json::Value>>> = const { std::cell::RefCell::new(None) };
    /// Set while applying the server's config, which must not be sent back.
    static NO_DB_SYNC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `saveToLocalStorage`: persist, and queue the changed keys for the
/// signed-in user's server config (`saveToDatabase`).
fn save_config(config: &Config) {
    if let (Some(s), Ok(j)) = (local_storage(), serde_json::to_string(config)) {
        let _ = s.set_item(CONFIG_KEY, &j);
    }
    let Ok(serde_json::Value::Object(now)) = serde_json::to_value(config) else { return };
    let before = SAVED_CONFIG.with(|c| c.borrow_mut().replace(now.clone()));
    if NO_DB_SYNC.with(|n| n.get()) {
        return;
    }
    let Some(before) = before else { return };
    let changes: serde_json::Map<_, _> = now.into_iter().filter(|(k, v)| before.get(k) != Some(v)).collect();
    crate::account::queue_config_changes(changes);
}

/// `RemoteConfig.applyFromServer`: the user's saved config (or the
/// defaults when there is none) replaces the local one.
pub fn apply_remote_config(remote: &serde_json::Value) {
    let cfg = if remote.is_object() {
        // migrateConfig: start from the defaults so missing keys get them
        let mut merged = serde_json::to_value(Config::default()).unwrap_or_default();
        if let (Some(m), Some(r)) = (merged.as_object_mut(), remote.as_object()) {
            for (k, v) in r {
                m.insert(k.clone(), v.clone());
            }
        }
        serde_json::from_value::<Config>(merged).unwrap_or_default()
    } else {
        Config::default()
    };
    let same = with(|c| c.session.config == cfg).unwrap_or(true);
    if same {
        return;
    }
    NO_DB_SYNC.with(|n| n.set(true));
    with(|c| {
        c.session.config = cfg;
        save_config(&c.session.config);
        c.ui.config.set(c.session.config.clone());
    });
    NO_DB_SYNC.with(|n| n.set(false));
    load_layout();
    if current_page() == Page::Test {
        restart(RestartOptions::default());
    }
}

/// `isAuthenticated()` for the test: signed-out results are not saved.
/// The app's view model, once booted.
pub fn ui() -> Option<Ui> {
    UI.with(|u| u.get())
}

/// `getActiveTags()` for the test: saved with the result.
pub fn set_active_tags(ids: Vec<String>) {
    with(|c| c.session.active_tags = ids);
}

/// `PaceCaret.init()` after the active tags change.
pub fn reinit_pace_caret() {
    with(|c| {
        use engine::config::PaceCaret;
        if matches!(c.session.config.pace_caret, PaceCaret::Average | PaceCaret::TagPb | PaceCaret::Daily) && !c.ui.test_active.get_untracked() {
            let sources = c.pace_sources();
            let pace_repeat = c.session.is_pace_repeat;
            let wpm = c.pace.init(&c.session.config, pace_repeat, &sources);
            c.publish_test_notice(wpm);
        }
    });
}

/// The config as JSON.
pub fn config_json() -> serde_json::Value {
    with(|c| serde_json::to_value(&c.session.config).unwrap_or_default()).unwrap_or_default()
}

/// `applyConfig(config)`: missing keys get their defaults; the changes are
/// saved (and synced to the server).
pub fn apply_config(config: &serde_json::Value) {
    let cfg = Config::from_partial_json(config);
    with(|c| {
        c.session.config = cfg;
        save_config(&c.session.config);
        c.ui.config.set(c.session.config.clone());
    });
    load_layout();
}

/// `isTestRestarting()`.
pub fn is_restarting() -> bool {
    peek(|c| c.session.test_restarting).unwrap_or(true)
}

/// `setConfig(key, value, { nosave: true })`: no saving, no restart.
pub fn apply_setting_nosave(key: &str, value: &serde_json::Value) {
    if key == "layout" {
        set_timeout(0.0, load_layout);
    }
    with(|c| {
        crate::commandline::apply(&mut c.session.config, key, value);
        c.ui.config.set(c.session.config.clone());
    });
}

/// Change the custom text settings, and save them.
pub fn set_custom_text(f: impl FnOnce(&mut engine::words::data::CustomTextSettings)) {
    with(|c| {
        f(&mut c.session.custom_text);
        save_custom_text(&c.session.custom_text);
    });
}

/// `setConfig("funbox", list, { nosave: true })` with its checks: false when
/// the funboxes can't be set together or with the current config.
pub fn try_set_funbox(list: &[String]) -> bool {
    let ok = engine::funbox::validation::check_compatibility::<String>(list, None)
        && with(|c| {
            let entries: Vec<(String, engine::funbox::types::ConfigValue)> = match serde_json::to_value(&c.session.config) {
                Ok(serde_json::Value::Object(m)) => m.iter().map(|(k, v)| (k.clone(), engine::funbox::effects::config_value(v))).collect(),
                _ => Vec::new(),
            };
            list.iter().all(|f| matches!(engine::funbox::config_validation::can_set_funbox_with_config(f, &[], &entries), Ok(Ok(()))))
        })
        .unwrap_or(false);
    if ok {
        apply_setting_nosave("funbox", &serde_json::json!(list));
    }
    ok
}

/// `getLastEventLog() !== null`.
pub fn has_last_event_log() -> bool {
    peek(|c| c.last_event_log.is_some()).unwrap_or(false)
}

/// `copyResultStats`: the last event log as JSON, to the clipboard.
pub fn copy_last_event_log() {
    let Some(text) = peek(|c| c.last_event_log.as_ref().map(|l| l.to_json().to_string())).flatten() else { return };
    let Some(ui) = ui() else { return };
    let promise = window().navigator().clipboard().write_text(&text);
    wasm_bindgen_futures::spawn_local(async move {
        match wasm_bindgen_futures::JsFuture::from(promise).await {
            Ok(_) => ui.notify_success("Copied to clipboard".into()),
            Err(e) => ui.notify_error(format!("Failed to copy to clipboard: {}", e.as_string().unwrap_or_default())),
        }
    });
}

/// `getCurrentQuote()`.
pub fn current_quote() -> Option<engine::words::data::Quote> {
    peek(|c| c.session.generator.current_quote.clone()).flatten()
}

/// `canBailOut()` in `lists/bail-out.ts`.
pub fn can_bail_out() -> bool {
    use engine::events::types::CustomTextLimitMode;
    peek(|c| {
        let cfg = &c.session.config;
        let ct = &c.session.custom_text;
        let custom = cfg.mode == Mode::Custom;
        (custom && c.session.custom_text_is_long)
            || (custom && matches!(ct.limit_mode, CustomTextLimitMode::Word | CustomTextLimitMode::Section) && (ct.limit_value >= 5000 || ct.limit_value == 0))
            || (custom && ct.limit_mode == CustomTextLimitMode::Time && (ct.limit_value >= 3600 || ct.limit_value == 0))
            || (cfg.mode == Mode::Words && cfg.words >= 5000)
            || cfg.words == 0
            || (cfg.mode == Mode::Time && (cfg.time >= 3600 || cfg.time == 0))
            || cfg.mode == Mode::Zen
    })
    .unwrap_or(false)
}

/// "Yes, I am sure": `setBailedOut(true)` and `finish()`.
pub fn bail_out() {
    with(|c| {
        if !c.session.test_active {
            return;
        }
        c.session.bailed_out = true;
        c.session.finish(perf_now(), false);
        c.sync();
    });
}

/// The signed-in user's favorite quotes, for the "favorite" quote length.
pub fn set_favorite_quotes(favorites: Vec<(String, Vec<String>)>) {
    with(|c| c.session.favorite_quotes = favorites);
}

pub fn set_authenticated(authenticated: bool) {
    with(|c| c.session.is_authenticated = authenticated);
    crate::alerts::on_auth_change(authenticated);
}

pub fn current_page() -> Page {
    with(|c| c.ui.page.get_untracked()).unwrap_or(Page::Test)
}

/// Start the app: build the session and the first test.
pub fn boot(ui: Ui) {
    UI.with(|u| u.set(Some(ui)));
    crate::monkey_power::init();
    let config = load_config();
    if let Ok(serde_json::Value::Object(m)) = serde_json::to_value(&config) {
        SAVED_CONFIG.with(|c| *c.borrow_mut() = Some(m));
    }
    ui.config.set(config.clone());
    let mut session = TestSession::new(config, Box::new(MathRandom));
    session.set_date_offset(date_now() - perf_now());
    if let Some(ct) = local_storage()
        .and_then(|s| s.get_item(CUSTOM_TEXT_KEY).ok().flatten())
        .and_then(|j| serde_json::from_str(&j).ok())
    {
        session.custom_text = ct;
    }
    CTRL.with(|c| {
        *c.borrow_mut() = Some(Controller {
            session,
            today_seconds: 0.0,
            last_event_log: None,
            practise: engine::practise_words::PractiseWords::new(),
            replay: Default::default(),
            replay_timeouts: Vec::new(),
            replay_state: "start",
            languages: HashMap::new(),
            timer_handle: None,
            first_rendered: 0,
            current_test_line: 0,
            laid_out_active: None,
            visual_override: None,
            live: Default::default(),
            layout_emulator: engine::layout_emulator::LayoutEmulator::new(),
            layout: None,
            pace: engine::pace_caret::PaceCaret::new(),
            pace_timer: None,
            pace_pos: None,
            ui,
        })
    });
    apply_url_actions();
    restart(RestartOptions::default());
    load_layout();
    // a direct load of /settings: open it once the first test is ready
    let initial = window().location().pathname().ok().unwrap_or_default();
    crate::account::init();
    // url actions run after the user data step
    crate::challenges::apply_url_action();
    crate::connections::init();
    crate::alerts::init_after_account();
    // after the user data step, like the test route's url actions
    crate::custom_theme::apply_url_action();
    let initial_page = route(&initial).map(|page| match page {
        Page::Profile | Page::ProfileSearch => crate::profile::set_from_path(&initial),
        page => page,
    });
    if initial_page.is_none() {
        ROUTE_READY.with(|r| r.set(true));
    } else {
        wasm_bindgen_futures::spawn_local(async move {
            for _ in 0..200 {
                next_frame().await;
                // the test waits for the user data step to lift the loading
                // page, which waits for this page: don't wait on each other
                if crate::loading_page::covering_untracked()
                    || with(|c| !c.ui.words.get_untracked().is_empty()).unwrap_or(false)
                {
                    break;
                }
            }
            show_page(initial_page.unwrap_or(Page::Settings));
            ROUTE_READY.with(|r| r.set(true));
        });
    }
}

/// The page boot is about to show for a direct load of its URL, until it
/// shows it.
pub fn boot_page() -> Option<Page> {
    if ROUTE_READY.with(|r| r.get()) {
        return None;
    }
    let path = window().location().pathname().ok()?;
    match route(&path) {
        Some(page @ (Page::Account | Page::Friends)) => Some(page),
        Some(_) => Some(Page::Settings),
        None => None,
    }
}

thread_local! {
    /// Off while boot decides the first page, so its URL is not rewritten.
    static ROUTE_READY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The page a path routes to; `None` is the test (`/` and unknown paths).
/// Both `/profile` and `/profile/<name>` give `Profile`; `profile.rs`
/// tells them apart.
pub(crate) fn route(path: &str) -> Option<Page> {
    Some(match path {
        "/settings" => Page::Settings,
        "/about" => Page::About,
        "/login" => Page::Login,
        "/account" => Page::Account,
        "/leaderboards" => Page::Leaderboards,
        "/account-settings" => Page::AccountSettings,
        "/friends" => Page::Friends,
        p if p == "/profile" || p.starts_with("/profile/") => Page::Profile,
        _ => return None,
    })
}

/// A page's path (a profile's is `/profile/<name>`).
pub(crate) fn page_path(page: Page) -> &'static str {
    match page {
        Page::Settings => "/settings",
        Page::About => "/about",
        Page::Login => "/login",
        Page::Account => "/account",
        Page::Leaderboards => "/leaderboards",
        Page::AccountSettings => "/account-settings",
        Page::Friends => "/friends",
        Page::ProfileSearch | Page::Profile => "/profile",
        Page::Test | Page::Result => "/",
    }
}

pub(crate) fn page_title(page: Page) -> &'static str {
    match page {
        Page::Settings => "Settings | Monkeytype",
        Page::About => "About | Monkeytype",
        Page::Login => "Login | Monkeytype",
        Page::Account => "Account | Monkeytype",
        Page::Leaderboards => "Leaderboards | Monkeytype",
        Page::AccountSettings => "AccountSettings | Monkeytype",
        Page::Friends => "Friends | Monkeytype",
        Page::ProfileSearch | Page::Profile => "Profile | Monkeytype",
        Page::Test | Page::Result => "Monkeytype | A minimalistic, customizable typing test",
    }
}

/// The router: `/` for the test (and its result), `/settings`.
pub fn sync_url(page: Page) {
    let profile_path;
    let path = match page {
        Page::Profile => {
            profile_path = format!("/profile/{}", js_sys::encode_uri_component(&crate::profile::current_name()));
            profile_path.as_str()
        }
        page => page_path(page),
    };
    if let Some(doc) = window().document() {
        doc.set_title(page_title(page));
    }
    if !ROUTE_READY.with(|r| r.get()) {
        return;
    }
    let window = window();
    if window.location().pathname().ok().as_deref() != Some(path)
        && let Ok(history) = window.history()
    {
        let _ = history.push_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(path));
    }
}

/// Back/forward between routes.
pub fn on_popstate() {
    let path = window().location().pathname().unwrap_or_default();
    match route(&path) {
        Some(Page::Profile | Page::ProfileSearch) => show_page(crate::profile::set_from_path(&path)),
        Some(page) => show_page(page),
        None => show_test(),
    }
}

fn is_mac() -> bool {
    window().navigator().user_agent().map(|ua| ua.contains("Mac")).unwrap_or(false)
}

/// Fetch the emulated layout (`Config.layout`) if it changed.
pub fn load_layout() {
    let Some(name) = with(|c| c.session.config.layout.clone()) else { return };
    if name == "default" {
        with(|c| c.layout = None);
        return;
    }
    if with(|c| c.layout.as_ref().is_some_and(|(n, _)| *n == name)).unwrap_or(false) {
        return;
    }
    wasm_bindgen_futures::spawn_local(async move {
        match fetch_text(&format!("layouts/{name}.json")).await.ok().and_then(|t| serde_json::from_str(&t).ok()) {
            Some(layout) => {
                with(|c| c.layout = Some((name, layout)));
            }
            None => {
                with(|c| c.ui.notify_error(format!("Failed to load layout {name}")));
            }
        }
    });
}

/// `setConfig(key, value, { nosave: true })`: change the config for this
/// page only.
pub fn set_config_nosave(f: impl FnOnce(&mut Config)) {
    let cfg = with(|c| {
        f(&mut c.session.config);
        c.session.config.clone()
    });
    if let Some(cfg) = cfg {
        with(|c| c.ui.config.set(cfg));
    }
}

/// Change the config, persist it, and restart (what the config bar does).
fn set_context() -> engine::config_setter::SetContext {
    engine::config_setter::SetContext {
        test_active: peek(|c| c.session.test_active).unwrap_or(false),
        authenticated: crate::account::is_authenticated(),
        custom_themes: crate::theme::custom_themes_untracked().len(),
        user_agent: window().navigator().user_agent().unwrap_or_default(),
    }
}

/// Show a notice from the config checks.
fn show_notice(ui: &Ui, n: engine::config_setter::Notice) {
    let ms = n.duration_ms.map_or(3000, |d| d as i32);
    if n.html {
        let text = n.text.replace("<br />", " ");
        ui.notify_html(text, n.text, 0, None, ms);
    } else {
        ui.notify_with(n.text, 0, None, ms);
    }
}

/// `setConfig`'s checks for `key` = `value`; false (after the notice) when
/// the change is not allowed.
fn can_set(c: &Controller, key: &str, value: &serde_json::Value, ctx: &engine::config_setter::SetContext) -> bool {
    let restart = crate::commandline::key_meta(key).is_some_and(|m| m.restart);
    match engine::config_setter::check_set(&c.session.config, key, value, restart, ctx) {
        Ok(()) => true,
        Err(notice) => {
            if let Some(n) = notice {
                show_notice(&c.ui, n);
            }
            false
        }
    }
}

/// The keys `f` changes, with their new values, checked one by one.
fn changed_keys(before: &Config, after: &Config) -> Vec<(String, serde_json::Value)> {
    let (Ok(serde_json::Value::Object(a)), Ok(serde_json::Value::Object(b))) = (serde_json::to_value(before), serde_json::to_value(after)) else {
        return Vec::new();
    };
    b.into_iter().filter(|(k, v)| a.get(k) != Some(v)).collect()
}

pub fn set_config(f: impl FnOnce(&mut Config)) {
    let ctx = set_context();
    let cfg = with(|c| {
        let mode = c.session.config.mode;
        let mut next = c.session.config.clone();
        f(&mut next);
        for (key, value) in changed_keys(&c.session.config, &next) {
            if !can_set(c, &key, &value, &ctx) {
                return None;
            }
        }
        c.session.config = next;
        if let Some(n) = engine::config_setter::after_set_notice(&c.session.config, "mode").filter(|_| c.session.config.mode != mode) {
            show_notice(&c.ui, n);
        }
        if c.session.config.mode != mode {
            c.practise.reset_before();
        }
        Some(c.session.config.clone())
    })
    .flatten();
    if let Some(cfg) = cfg {
        save_config(&cfg);
        with(|c| c.ui.config.set(cfg));
        restart(RestartOptions::default());
    }
}

/// A command line setting change: `setConfig(key, value)` with upstream's
/// overrides, then a restart if the key requires one.
pub fn apply_setting(key: &str, value: &serde_json::Value) {
    if key == "layout" {
        set_timeout(0.0, load_layout);
    }
    if key == "playSoundOnClick" {
        if let Some(id) = value.as_str().and_then(engine::config::PlaySoundOnClick::parse) {
            crate::sound::preload(id);
        }
    }
    let ctx = set_context();
    let restart_needed = with(|c| {
        if !can_set(c, key, value, &ctx) {
            // the views still show the refused value: put them back
            c.ui.config.set(c.session.config.clone());
            return false;
        }
        let mode = c.session.config.mode;
        let r = crate::commandline::apply(&mut c.session.config, key, value);
        if c.session.config.mode != mode {
            c.practise.reset_before();
        }
        if let Some(n) = engine::config_setter::after_set_notice(&c.session.config, key) {
            show_notice(&c.ui, n);
        }
        save_config(&c.session.config);
        c.ui.config.set(c.session.config.clone());
        r
    });
    // upstream only restarts while the test page is mounted (TestUI.isMounted)
    let on_settings = with(|c| c.ui.page.get_untracked() == Page::Settings).unwrap_or(false);
    if restart_needed == Some(true) && !on_settings {
        restart(RestartOptions::default());
    } else {
        // appearance changes re-lay out the words
        set_timeout(0.0, || {
            with(|c| {
                c.render_words();
                c.layout(true);
            });
            focus_input();
        });
    }
}

/// Go to the settings page (`leaveTestPage`), or back to the test.
pub fn show_settings() {
    show_page(Page::Settings);
}

/// Leave the test for another page (`leaveTestPage`).
pub fn show_page(page: Page) {
    // the routes' auth guards
    let page = match page {
        Page::Login if crate::account::is_authenticated() => Page::Account,
        Page::Account | Page::AccountSettings | Page::Friends if !crate::account::is_authenticated() && !crate::account::is_loading() => Page::Login,
        p => p,
    };
    with(|c| {
        c.stop_timer();
        c.session.stop(perf_now());
        c.ui.test_active.set(false);
        c.ui.set_focus_mode(false);
        c.ui.live.set(None);
        if page != Page::Test {
            clear_funbox_ui(&c.ui);
        }
        c.ui.page.set(page);
    });
    crate::loading_page::navigate(page);
    if let Some(w) = web_sys::window() {
        w.scroll_to_with_x_and_y(0.0, 0.0);
    }
}

/// A link to `page` with a query string (eg. the daily leaderboard on the
/// user's row): the page reads it when it opens.
/// The funbox list, the active word and the test language's `bcp47` tag,
/// for the tts funbox.
pub fn active_word_for_tts() -> Option<(Vec<String>, Option<String>, Option<String>)> {
    peek(|c| {
        let s = &c.session;
        let word = s.words.get(s.active_word_index).map(|w| w.text.clone());
        let bcp47 = c.languages.get(&s.config.language).and_then(|l| l.bcp47.clone());
        (s.config.funbox.clone(), word, bcp47)
    })
}

pub fn show_page_with_search(page: Page, search: &str) {
    if let Ok(history) = window().history() {
        let _ = history.push_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&format!("{}?{search}", page_path(page))));
    }
    show_page(page);
}

pub fn show_test() {
    crate::loading_page::clear_error();
    let on_test = with(|c| c.ui.page.get_untracked() == Page::Test).unwrap_or(true);
    if !on_test {
        restart(RestartOptions::default());
    }
}

thread_local! {
    /// `funbox-memory.ts`: settings as they were before a funbox changed them.
    static FUNBOX_MEMORY: std::cell::RefCell<Vec<(&'static str, serde_json::Value)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// `Funbox.rememberSettings()`: keep the first value of each key the active
/// funboxes change.
fn remember_funbox_settings(config: &Config) {
    FUNBOX_MEMORY.with(|m| {
        let mut m = m.borrow_mut();
        for name in &config.funbox {
            for key in engine::funbox::effects::remember_settings_keys(name, config.keymap_mode.as_str()) {
                if !m.iter().any(|(k, _)| *k == key)
                    && let Some(v) = config.get_json(key)
                {
                    m.push((key, v));
                }
            }
        }
    });
}

/// `FunboxMemory.load()`.
fn load_funbox_memory(config: &mut Config) {
    let saved = FUNBOX_MEMORY.with(|m| std::mem::take(&mut *m.borrow_mut()));
    let layout_before = config.layout.clone();
    for (key, value) in saved {
        config.set_json(key, value);
    }
    if config.layout != layout_before {
        set_timeout(0.0, load_layout);
    }
}

/// `Funbox.clear()`: when the test ends or the page changes.
fn clear_funbox_ui(ui: &Ui) {
    ui.words_wrapper_hidden.set(false);
    ui.memory_timer.set(None);
}

/// `toggleFunbox(name)` / clearing all funboxes.
pub fn toggle_funbox(name: Option<String>) {
    let ctx = set_context();
    let changed = with(|c| {
        let next = match &name {
            None => {
                // `setConfig("funbox", [])`
                if !can_set(c, "funbox", &serde_json::json!([]), &ctx) {
                    return false;
                }
                Vec::new()
            }
            Some(n) => match engine::config_setter::toggle_funbox(&c.session.config, n, &ctx) {
                Ok(list) => list,
                Err(notice) => {
                    show_notice(&c.ui, notice);
                    return false;
                }
            },
        };
        // FunboxMemory.load(): the settings the funboxes changed come back
        load_funbox_memory(&mut c.session.config);
        c.session.config.funbox = next;
        save_config(&c.session.config);
        c.ui.config.set(c.session.config.clone());
        true
    })
    .unwrap_or(false);
    let on_settings = with(|c| c.ui.page.get_untracked() == Page::Settings).unwrap_or(false);
    if changed && !on_settings {
        restart(RestartOptions::default());
    }
}

/// The sound volume slider's preview: `playClick()`, or click sound 1 when off.
pub fn preview_click_sound() {
    with(|c| {
        let cfg = &c.session.config;
        let id = if cfg.play_sound_on_click == engine::config::PlaySoundOnClick::Off {
            engine::config::PlaySoundOnClick::S1
        } else {
            cfg.play_sound_on_click
        };
        crate::sound::play_click(id, cfg.sound_volume);
    });
}

/// ImportExport.tsx "export": copy the config JSON to the clipboard.
pub fn export_config() {
    with(|c| {
        if let Ok(json) = serde_json::to_string(&c.session.config) {
            let _ = window().navigator().clipboard().write_text(&json);
            c.ui.notify("JSON copied to clipboard".into());
        }
    });
}

/// ImportExport.tsx "import": the "import settings" modal.
pub fn import_config() {
    crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
        title: "import settings".into(),
        text: None,
        inputs: vec![crate::simple_modal::SimpleInput { label: None, placeholder: String::new(), init: String::new(), kind: crate::simple_modal::InputKind::Text }],
        button_text: "import".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: std::sync::Arc::new(|v: Vec<String>| apply_config_json(&v[0])),
    });
}

pub fn apply_config_json(text: &str) {
    with(|c| match serde_json::from_str::<engine::config::Config>(text) {
        Ok(cfg) => {
            c.session.config = cfg;
            save_config(&c.session.config);
            c.ui.config.set(c.session.config.clone());
            c.ui.notify("Settings imported".into());
        }
        Err(e) => c.ui.notify_error(format!("Failed to import settings: {e}")),
    });
}

/// "reset settings": back to `getDefaultConfig()`.
pub fn reset_settings() {
    with(|c| {
        c.session.config = engine::config::Config::default();
        save_config(&c.session.config);
        c.ui.config.set(c.session.config.clone());
        c.ui.notify("Settings reset".into());
    });
    if let Some(ui) = with(|c| c.ui) {
        file_store(ui, LOCAL_BACKGROUND_KEY, None);
    }
}

/// `restartTest()`.
pub fn restart(opts: RestartOptions) {
    reset_replay();
    // restartTest: leaving a practice test reverts to the previous settings
    with(|c| {
        let before = c.practise.before.clone();
        if let Some(mode) = before.mode
            && !opts.with_same_wordset
            && !opts.practise_missed
        {
            c.ui.notify("Reverting to previous settings.".into());
            if let Some(p) = before.punctuation {
                c.session.config.punctuation = p;
            }
            if let Some(n) = before.numbers {
                c.session.config.numbers = n;
            }
            if let Some(ct) = before.custom_text {
                c.session.custom_text.set_text(ct.text);
                c.session.custom_text.limit_mode = ct.limit_mode;
                c.session.custom_text.limit_value = ct.limit_value;
                c.session.custom_text.pipe_delimiter = ct.pipe_delimiter;
                save_custom_text(&c.session.custom_text);
            }
            c.session.config.set_with_overrides("mode", |cfg| cfg.mode = mode);
            c.practise.reset_before();
            save_config(&c.session.config);
            c.ui.config.set(c.session.config.clone());
        }
    });
    let outcome = with(|c| {
        remember_funbox_settings(&c.session.config);
        // onTestRestart
        crate::monkey_power::reset(false);
        c.ui.words_hidden.set(false);
        c.ui.layoutfluid_timer.update(|t| t.1 = false);
        let ui = WebUi { first_rendered: c.first_rendered };
        c.stop_timer();
        c.session.restart_test(opts, perf_now(), &ui)
    });
    let Some(RestartOutcome::Proceed { .. }) = outcome else { return };
    // test-ui.ts: restarting from the result page picks the next random theme
    let from_result = with(|c| c.ui.page.get_untracked() == Page::Result).unwrap_or(false);
    if from_result && with(|c| c.session.config.random_theme != engine::config::RandomTheme::Off).unwrap_or(false) {
        crate::theme::randomize();
    }
    crate::banners::on_restart();
    if from_result {
        crate::xp_bar::skip_breakdown();
    }
    wasm_bindgen_futures::spawn_local(async move {
        // the words input lives on the test page; show it before init
        with(|c| c.ui.page.set(Page::Test));
        next_frame().await;
        // the test page mounts once the loading page lifts (the test route
        // waits for the user data step)
        while crate::loading_page::covering_untracked() {
            crate::loading_page::sleep(50.0).await;
        }
        for _attempt in 0..4 {
            let (language, quotes) = with(|c| (c.session.config.language.clone(), c.session.quotes_language_needed()))
                .unwrap_or_default();
            if let Err(e) = ensure_language(&language).await {
                with(|c| c.ui.notify_error(format!("Failed to load language: {e}")));
            }
            if let Some(q) = quotes {
                crate::overlays::loader(true);
                let fetched = fetch_text(&format!("quotes/{q}.json")).await;
                crate::overlays::loader(false);
                if let Ok(text) = fetched {
                    if let Ok(file) = serde_json::from_str::<QuoteFile>(&text) {
                        with(|c| {
                            let lengths = c.session.config.quote_length.clone();
                            let mut rng = MathRandom;
                            c.session.quotes.load(file, Some(&lengths), &mut rng);
                        });
                    }
                }
            }
            let result = with(|c| c.init());
            match result {
                Some(Ok(())) | None => {
                    with(|c| c.ui.test_init_failed.set(None));
                    // test-logic.ts init: Funbox.toggleScript(first word)
                    crate::tts::speak_active();
                    break;
                }
                Some(Err(InitError::Failed(e))) => {
                    // setTestInitFailed(true), setTestInitError
                    with(|c| c.ui.test_init_failed.set(Some(e.unwrap_or_default())));
                    break;
                }
                Some(Err(_)) => continue,
            }
        }
    });
}

async fn ensure_language(name: &str) -> Result<(), String> {
    if with(|c| c.languages.contains_key(name)).unwrap_or(false) {
        return Ok(());
    }
    // showLoaderBar around JSONData.getLanguage
    crate::overlays::loader(true);
    let text = fetch_text(&format!("languages/{name}.json")).await;
    crate::overlays::loader(false);
    let text = text?;
    let lang = LanguageObject::from_json(&text).map_err(|e| e.to_string())?;
    with(|c| c.languages.insert(name.to_string(), lang));
    Ok(())
}

impl Controller {
    /// test-ui.ts: highlight the next key to type on a "next" keymap.
    fn highlight_next_key(&mut self) {
        if self.session.config.keymap_mode != engine::config::KeymapMode::Next {
            return;
        }
        let input_len = self.session.current_input().chars().count();
        let next = self
            .session
            .words
            .current(self.session.active_word_index)
            .and_then(|w| w.text_with_commit.chars().nth(input_len))
            .map(String::from);
        if let Some(k) = next {
            self.ui.keymap_highlight.set(Some(if k.is_empty() { " ".into() } else { k }));
        }
    }

    fn stop_timer(&mut self) {
        if let Some(h) = self.timer_handle.take() {
            clear_timeout(h);
        }
    }

    fn init(&mut self) -> Result<(), InitError> {
        let name = self.session.config.language.clone();
        let Some(mut lang) = self.languages.get(&name).cloned() else {
            return Err(InitError::WrongLanguage);
        };
        if self.ui.preferred_font.get_untracked() != lang.preferred_font {
            self.ui.preferred_font.set(lang.preferred_font.clone());
        }
        let Some(mut el) = textarea() else { return Err(InitError::WrongLanguage) };
        let r = self.session.init(&mut lang, &mut el);
        self.ui.words_have_numbers.set(self.session.words_have_numbers);
        self.pace_reset();
        let mut pace_wpm = None;
        if r.is_ok() {
            let sources = self.pace_sources();
            let pace_repeat = self.session.is_pace_repeat;
            pace_wpm = self.pace.init(&self.session.config, pace_repeat, &sources);
        }
        self.publish_test_notice(pace_wpm);
        // generation may reverse the source list in place (upstream quirk)
        self.languages.insert(name, lang);
        self.first_rendered = 0;
        self.current_test_line = 0;
        self.laid_out_active = None;
        self.visual_override = None;
        self.ui.page.set(Page::Test);
        self.ui.result.set(None);
        self.ui.live.set(None);
        self.ui.set_focus_mode(false);
        self.ui.config.set(self.session.config.clone());
        self.sync();
        self.ui.wrapper_height.set(None);
        // a timeout, not a frame: frames pause while the tab is hidden
        set_timeout(0.0, || {
            with(|c| c.layout(true));
        });
        focus_input();
        r
    }

    /// Process queued effects and re-render.
    fn sync(&mut self) {
        for e in self.session.drain_effects() {
            match e {
                Effect::PaceSpace { correct, word, active_word_index } => {
                    let blind = self.session.config.blind_mode;
                    self.pace.handle_space(correct, &word, active_word_index, blind);
                }
                Effect::TestStarted => {
                    if self.pace.settings().is_some() {
                        let step = {
                            let c = &mut *self;
                            let ctx = engine::pace_caret::UpdateContext {
                                words: &c.session.words,
                                is_test_active: c.session.test_active,
                                is_test_finished: c.session.test_finished,
                                blind_mode: c.session.config.blind_mode,
                                now: perf_now(),
                            };
                            c.pace.start(false, &ctx)
                        };
                        self.apply_pace_step(step);
                    }
                    // onTestStart
                    self.live = engine::live_stats::CurrentLiveStats {
                        wpm: Some(0.0),
                        acc: Some(100.0),
                        raw: Some(0.0),
                        burst: Some(0.0),
                        seconds: Some(0.0),
                    };
                    self.stop_timer();
                    if let Some(start) = self.session.recorder.live_cache().timer_start_ms() {
                        self.schedule_timer(start + 1000.0 - perf_now());
                    }
                    self.ui.test_active.set(true);
                    self.ui.set_focus_mode(true);
                }
                Effect::AfterTextInput { visual_input_override, correct, .. } => {
                    self.ui.set_focus_mode(true);
                    let cfg = &self.session.config;
                    crate::monkey_power::add_power(correct, false, cfg.monkey_power_level, cfg.blind_mode, self.session.slow_timer);
                    self.visual_override = visual_input_override;
                    self.highlight_next_key();
                    // afterAnyTestInput("textInput", correct)
                    let cfg = &self.session.config;
                    if correct || cfg.play_sound_on_error == engine::config::PlaySoundOnError::Off || cfg.blind_mode {
                        crate::sound::play_click(cfg.play_sound_on_click, cfg.sound_volume);
                    } else {
                        crate::sound::play_error(cfg.play_sound_on_error, cfg.sound_volume);
                    }
                }
                Effect::AfterWordChange { last_burst, .. } => {
                    self.visual_override = None;
                    self.highlight_next_key();
                    if let Some(b) = last_burst.filter(|b| b.is_finite()) {
                        self.live.burst = Some(engine::js::math_round(b));
                    }
                }
                Effect::AfterDelete => {
                    self.ui.set_focus_mode(true);
                    self.visual_override = None;
                    self.highlight_next_key();
                    crate::sound::play_click(self.session.config.play_sound_on_click, self.session.config.sound_volume);
                }
                Effect::CompositionUpdate => {
                    self.ui.set_focus_mode(true);
                    crate::sound::play_click(self.session.config.play_sound_on_click, self.session.config.sound_volume);
                }
                Effect::TimeWarning => crate::sound::play_time_warning(self.session.config.sound_volume),
                Effect::HighlightKey(k) => self.ui.keymap_highlight.set(Some(if k.is_empty() { " ".into() } else { k })),
                Effect::FlashKey { key, correct } => {
                    // flashKeymapKey
                    self.ui.keymap_highlight.set(None);
                    if self.session.config.keymap_mode == engine::config::KeymapMode::React {
                        let mapped = if key.is_empty() { " ".to_string() } else { key };
                        self.ui.keymap_flash.update(|f| {
                            let tick = f.get(&mapped).map(|(t, _)| t + 1).unwrap_or(1);
                            f.insert(mapped, (tick, correct));
                        });
                    }
                }
                Effect::LiveStats(s) => {
                    self.live.wpm = Some(s.wpm);
                    self.live.acc = Some(s.acc);
                    self.live.raw = Some(s.raw);
                    self.live.seconds = Some(s.seconds);
                }
                Effect::Layoutfluid(e) => {
                    use engine::funbox::effects::LayoutfluidEffect;
                    match e {
                        LayoutfluidEffect::TimerText(t) => self.ui.layoutfluid_timer.update(|x| x.0 = t),
                        LayoutfluidEffect::TimerVisible(v) => self.ui.layoutfluid_timer.update(|x| x.1 = v),
                        LayoutfluidEffect::SetLayout(_) => {
                            self.ui.config.set(self.session.config.clone());
                            set_timeout(0.0, load_layout);
                        }
                    }
                }
                Effect::MemoryStart => {
                    self.ui.memory_timer.set(None);
                    self.ui.words_hidden.set(true);
                }
                Effect::MemoryRestart(d) => {
                    self.ui.words_hidden.set(false);
                    self.ui.memory_timer.set(Some(d));
                }
                Effect::FunboxConfigApplied => {
                    self.ui.config.set(self.session.config.clone());
                    set_timeout(0.0, load_layout);
                }
                Effect::Notice(m) => self.ui.notify(m),
                Effect::Error(m) => self.ui.notify_error(m),
                Effect::FinishStarted => {
                    self.stop_timer();
                    self.pace_reset();
                    // onTestFinish
                    if self.session.config.play_sound_on_click == engine::config::PlaySoundOnClick::S16 {
                        crate::sound::play_fart_reverb(self.session.config.sound_volume);
                    }
                    self.ui.test_active.set(false);
                    // upstream fades the test out before calculating the result
                    set_timeout(125.0, || {
                        with(|c| {
                            c.session.finish_complete(date_now());
                            c.sync();
                        });
                    });
                }
                Effect::Finished(outcome) => self.show_result(*outcome),
                Effect::ScheduleAutoInsert { data, .. } => {
                    set_timeout(0.0, move || {
                        with(|c| {
                            if let Some(mut el) = textarea() {
                                let ui = WebUi { first_rendered: c.first_rendered };
                                c.session.emulate_insert_text(&data, perf_now(), true, &mut el, &ui);
                                c.sync();
                            }
                        });
                    });
                }
                Effect::DispatchCompositionEnd(data) => {
                    with_composition_end(data);
                }
                Effect::RestartRequested => {
                    set_timeout(0.0, || restart(RestartOptions::default()));
                }
                _ => {}
            }
        }
        // showLiveStats: test active (focus mode)
        if self.session.test_active {
            let s = &self.session;
            let ctx = engine::live_stats::LiveContext {
                config: &s.config,
                custom_text: &s.custom_text,
                active_word_index: s.active_word_index,
                active_section_index: s.words.get(s.active_word_index).map(|w| w.section_index),
                words_len: s.words.len(),
                quote_len: s.generator.current_quote.as_ref().and_then(|q| q.text_split.as_ref()).map(Vec::len),
                stats: self.live,
                result_calculating: s.result_calculating,
                bailed_out: s.bailed_out,
            };
            self.ui.live.set(Some(LiveVm {
                timer: ctx.timer_text(),
                flash_hidden: ctx.is_timer_flash_hidden(),
                speed: ctx.speed_text(),
                acc: ctx.acc_text(),
                burst: ctx.burst_text(),
                bar: ctx.bar_target(),
                wpm: self.live.wpm.unwrap_or(0.0),
                raw: self.live.raw.unwrap_or(0.0),
                seconds: self.live.seconds.unwrap_or(0.0),
            }));
        } else {
            self.ui.live.set(None);
            self.live = Default::default();
        }
        self.render_words();
        request_animation_frame(|| {
            with(|c| c.layout(false));
        });
    }

    fn pace_reset(&mut self) {
        if let Some(h) = self.pace_timer.take() {
            clear_timeout(h);
        }
        self.pace.reset();
        self.pace_pos = None;
        self.ui.pace_caret.set(None);
    }

    /// Move the pace caret and schedule its next step.
    fn apply_pace_step(&mut self, step: Option<engine::pace_caret::PaceCaretStep>) {
        let Some(step) = step else { return };
        if step.hide {
            self.pace_pos = None;
            self.ui.pace_caret.set(None);
        } else {
            self.pace_pos = Some((step.word_index, step.letter_index, step.duration.max(0.0)));
            self.position_pace_caret();
        }
        if let Some(h) = self.pace_timer.take() {
            clear_timeout(h);
        }
        let generation = step.generation;
        let next = step.next_expected_step_end;
        self.pace_timer = Some(set_timeout(step.timeout_ms, move || {
            with(|c| {
                c.pace_timer = None;
                let step = {
                    let ctx = engine::pace_caret::UpdateContext {
                                words: &c.session.words,
                                is_test_active: c.session.test_active,
                                is_test_finished: c.session.test_finished,
                                blind_mode: c.session.config.blind_mode,
                                now: perf_now(),
                            };
                    c.pace.on_timeout(generation, next, false, &ctx)
                };
                c.apply_pace_step(step);
            });
        }));
    }

    /// Place the pace caret on its word and letter (`Caret.goTo` for the pace caret).
    fn position_pace_caret(&mut self) {
        let Some((wi, li, duration)) = self.pace_pos else { return };
        let Some(word) = (wi >= 0).then(|| word_el(wi as usize)).flatten() else {
            self.ui.pace_caret.set(None);
            return;
        };
        let letters = word.get_elements_by_tag_name("letter");
        let wl = self.word_left(wi as usize, &word);
        let wt = word.offset_top() as f64;
        let font_px = font_size_px();
        let li = li.max(0) as u32;
        let (left, top, h) = if li < letters.length() {
            let l: HtmlElement = letters.item(li).unwrap().unchecked_into();
            (wl + l.offset_left() as f64, wt + l.offset_top() as f64, l.offset_height() as f64)
        } else if letters.length() > 0 {
            let l: HtmlElement = letters.item(letters.length() - 1).unwrap().unchecked_into();
            (wl + (l.offset_left() + l.offset_width()) as f64, wt + l.offset_top() as f64, l.offset_height() as f64)
        } else {
            (wl, wt, font_px)
        };
        let caret_h = font_px * 1.2;
        let width = font_px * 0.1;
        self.ui.pace_caret.set(Some(CaretPos {
            left: left - width / 2.0,
            top: top + (h - caret_h) / 2.0,
            width: None,
            duration: duration.round() as u32,
        }));
    }

    fn schedule_timer(&mut self, delay: f64) {
        self.timer_handle = Some(set_timeout(delay, || {
            with(|c| {
                c.timer_handle = None;
                match c.session.on_timer_fire(perf_now()) {
                    TimerNext::After(d) => c.schedule_timer(d),
                    TimerNext::Stop => {}
                }
                c.sync();
            });
        }));
    }

    fn render_words(&mut self) {
        let s = &self.session;
        let cfg = &s.config;
        let settings = LetterSettings {
            replace_typos: matches!(cfg.indicate_typos, IndicateTypos::Replace | IndicateTypos::Both),
            replace_composition: cfg.composition_display == CompositionDisplay::Replace,
        };
        let zen = cfg.mode == Mode::Zen;
        let active = s.active_word_index;
        let mut out = Vec::new();
        let mut any_hints = false;
        let count = if zen { active + 1 } else { s.words.len() };
        for i in self.first_rendered..count {
            let word = s.words.get(i);
            let text = word.map(|w| w.text.clone()).unwrap_or_default();
            let typed = i < active;
            let (input, composition) = if i == active {
                let input = self.visual_override.clone().unwrap_or_else(|| s.current_input());
                let comp = if s.composing && cfg.composition_display != CompositionDisplay::Off {
                    s.composition_data.clone()
                } else {
                    String::new()
                };
                (input, comp)
            } else if typed {
                let mut input = s.input_for_word(i);
                // committed input without its separator
                let commit = word.map(|w| w.commit).unwrap_or(CommitChar::Space);
                if (commit == CommitChar::Space && input.ends_with(' ')) || zen {
                    if input.ends_with(' ') {
                        input.pop();
                    }
                }
                (input, String::new())
            } else {
                (String::new(), String::new())
            };
            let letters: Vec<RenderedLetter> = if zen {
                create_zen_letters(&input, &composition)
            } else {
                create_letters(&text, &input, &composition, settings)
            };
            let error = typed && !zen && input != text;
            let dir = word.map(|w| match w.direction {
                engine::direction::Direction::Rtl => "rtl",
                engine::direction::Direction::Ltr => "ltr",
            });
            let mut html = letters_html(&letters);
            // TypoHints: single-letter hints, merged once measured
            let hints = if zen { Vec::new() } else { create_typo_hints(&text, &input, cfg.indicate_typos) };
            html.push_str(&typo_hints_html(&hints.iter().map(|(i, ch)| (vec![*i], ch.clone(), 0.0)).collect::<Vec<_>>()));
            any_hints |= !hints.is_empty();
            out.push(WordVm { index: i, html, typed, active: i == active, error, dir });
        }
        self.ui.words.set(out);
        if any_hints {
            // after the words render, before they paint
            wasm_bindgen_futures::spawn_local(async { position_typo_hints() });
        }
        if self.ui.language_rtl.get_untracked() != s.language_rtl {
            self.ui.language_rtl.set(s.language_rtl);
        }
        if self.ui.joining_script.get_untracked() != s.joining_script {
            self.ui.joining_script.set(s.joining_script);
        }
    }

    /// Line jump, caret and input positioning (`words-layout.ts`, `caret.ts`).
    fn layout(&mut self, initial: bool) {
        let Some(word) = active_word_el() else { return };
        // updateWordsWrapperHeight
        if self.ui.words_wrapper_hidden.get_untracked() {
            self.ui.words_wrapper_hidden.set(false);
        }
        let index = self.session.active_word_index;
        let top = word.offset_top();

        if initial || self.ui.wrapper_height.get_untracked().is_none() {
            // three lines of words (zen: two)
            let style = window().get_computed_style(&word).ok().flatten();
            let margin = style
                .map(|s| {
                    let px = |p: &str| s.get_property_value(p).ok().and_then(|v| v.trim_end_matches("px").parse::<f64>().ok()).unwrap_or(0.0);
                    px("margin-top") + px("margin-bottom")
                })
                .unwrap_or(0.0);
            let line = word.offset_height() as f64 + margin;
            let tape = self.session.config.tape_mode != TapeMode::Off;
            let height = if self.session.config.mode == Mode::Zen {
                line * 2.0
            } else if tape && !self.session.words_have_newline {
                // updateWordsWrapperHeight: #words' own height in tape mode
                // (it includes the room indicate typos "below" needs)
                by_id::<HtmlElement>("words").map(|w| w.offset_height() as f64).unwrap_or(line)
            } else {
                line * 3.0
            };
            self.ui.wrapper_height.set(Some(height));
        }

        let timed = self.session.config.mode == Mode::Time;
        if let Some((prev_index, prev_top)) = self.laid_out_active {
            if prev_index != index && top > prev_top && (timed || !self.session.config.show_all_lines) && self.session.config.tape_mode == TapeMode::Off {
                // several word changes in one frame can cross more than one
                // line: jump to the line right above the active word
                // (`getLineAboveTop`, `crossedLines`)
                let line_above_top = (self.first_rendered..index)
                    .rev()
                    .filter_map(|i| word_el(i).map(|e| e.offset_top()))
                    .find(|&t| t < top);
                let crossed = line_above_top.is_some_and(|t| t > prev_top);
                let jump_top = if crossed { line_above_top.unwrap_or(prev_top) } else { prev_top };
                if self.current_test_line > 0 || crossed {
                    // hide every word above the line we jump to
                    let mut last_above = None;
                    for i in self.first_rendered..index {
                        if let Some(el) = word_el(i) {
                            if el.offset_top() < jump_top {
                                last_above = Some(i);
                            }
                        }
                    }
                    if let Some(last) = last_above {
                        self.first_rendered = last + 1;
                        self.laid_out_active = None;
                        self.current_test_line += 1;
                        self.render_words();
                        request_animation_frame(|| {
                            with(|c| c.layout(false));
                        });
                        return;
                    }
                }
                self.current_test_line += 1;
            }
        }
        self.laid_out_active = Some((index, top));
        if self.session.config.tape_mode != TapeMode::Off {
            self.scroll_tape(&word);
        } else if self.ui.tape_margin.get_untracked().is_some() {
            self.ui.tape_margin.set(None);
        }
        self.position_caret(&word);
        self.position_pace_caret();
    }

    /// Where word `index` starts inside `#words` in tape mode: the outer
    /// widths of the rendered words before it.
    fn tape_word_x(&self, index: usize) -> f64 {
        let margin_right = active_word_el()
            .and_then(|w| window().get_computed_style(&w).ok().flatten())
            .and_then(|s| s.get_property_value("margin-right").ok())
            .and_then(|v| v.trim_end_matches("px").parse::<f64>().ok())
            .unwrap_or(0.0);
        (self.first_rendered..index)
            .filter_map(word_el)
            .map(|w| w.offset_width() as f64 + margin_right)
            .sum()
    }

    /// `scrollTape()` from `words-layout.ts`: keep the active word (letter
    /// mode: the next letter) at the tape margin by moving `#words`.
    fn scroll_tape(&mut self, word: &HtmlElement) {
        use engine::config::TapeMode;
        let Some(wrapper) = by_id::<HtmlElement>("wordsWrapper") else { return };
        let is_rtl = self.test_rtl();
        let wrapper_width = wrapper.offset_width() as f64;
        // remove the words that scrolled out of view, from the start, keeping
        // the rest in place (`shiftWords`)
        let mut last_to_remove = None;
        let mut width_removed = 0.0;
        let margin_right = window()
            .get_computed_style(word)
            .ok()
            .flatten()
            .and_then(|s| s.get_property_value("margin-right").ok())
            .and_then(|v| v.trim_end_matches("px").parse::<f64>().ok())
            .unwrap_or(0.0);
        for i in self.first_rendered..self.session.active_word_index {
            let Some(el) = word_el(i) else { break };
            let left = (el.offset_left() as f64).floor();
            let width = (el.offset_width() as f64).floor();
            let out = if is_rtl { left > wrapper_width } else { left < -width };
            if !out {
                break;
            }
            last_to_remove = Some(i);
            width_removed += el.offset_width() as f64 + margin_right;
        }
        if let Some(last) = last_to_remove {
            let current = by_id::<HtmlElement>("words")
                .and_then(|w| window().get_computed_style(&w).ok().flatten())
                .and_then(|s| s.get_property_value("margin-left").ok())
                .and_then(|v| v.trim_end_matches("px").parse::<f64>().ok())
                .unwrap_or(0.0);
            let shift = if is_rtl { -width_removed } else { width_removed };
            self.ui.tape_margin.set(Some((current + shift, 0)));
            self.first_rendered = last + 1;
            self.laid_out_active = None;
            self.render_words();
            request_animation_frame(|| {
                with(|c| c.layout(false));
            });
            return;
        }
        let cfg = &self.session.config;
        let before_active = self.tape_word_x(self.session.active_word_index);
        let mut current_word_width = 0.0;
        let input_len = self.session.current_input().chars().count();
        if cfg.tape_mode == TapeMode::Letter && input_len > 0 {
            let letters = word.get_elements_by_tag_name("letter");
            let mut last_positive = 0.0;
            for i in 0..input_len as u32 {
                let Some(l) = letters.item(i) else { continue };
                if (cfg.blind_mode || cfg.hide_extra_letters) && l.class_list().contains("extra") {
                    continue;
                }
                let w = l.unchecked_ref::<HtmlElement>().offset_width() as f64;
                current_word_width += w;
                if w > 0.0 {
                    last_positive = w;
                }
            }
            // a zero width current letter: stop at the previous visible one
            if letters.item(input_len as u32).is_some_and(|l| l.unchecked_ref::<HtmlElement>().offset_width() == 0) {
                current_word_width -= last_positive;
            }
        }
        let tape_margin_px = wrapper_width * (cfg.tape_margin as f64 / 100.0);
        let mut new_margin = tape_margin_px - (before_active + current_word_width);
        if is_rtl {
            new_margin = margin_right - new_margin;
        }
        let first = self.ui.tape_margin.get_untracked().is_none();
        let duration = if cfg.smooth_line_scroll && !first { 125 } else { 0 };
        self.ui.tape_margin.set(Some((new_margin, duration)));
    }

    /// `isTestRightToLeft()`: the language's direction, unless a funbox reverses it.
    fn test_rtl(&self) -> bool {
        self.session.language_rtl != self.session.direction_reversed
    }

    /// A word's left edge in the words wrapper once the tape has scrolled
    /// (its rendered `offsetLeft` may still be animating).
    fn word_left(&self, index: usize, el: &HtmlElement) -> f64 {
        match self.ui.tape_margin.get_untracked() {
            Some((margin, _)) if self.session.config.tape_mode != TapeMode::Off && !self.test_rtl() => margin + self.tape_word_x(index),
            _ => el.offset_left() as f64,
        }
    }

    /// `Caret.goTo` / `getTargetPositionAndWidth` from `elements/caret.ts`.
    fn position_caret(&mut self, word: &HtmlElement) {
        use engine::config::{CaretStyle, SmoothCaret};
        let letters = word.get_elements_by_tag_name("letter");
        let input_len = if self.session.config.mode == Mode::Zen {
            self.session.current_input().chars().count()
        } else {
            self.visual_override.clone().unwrap_or_else(|| self.session.current_input()).chars().count()
                + self.session.composition_data.chars().count()
        };
        let font_px = font_size_px();
        let wl = self.word_left(self.session.active_word_index, word);
        let wt = word.offset_top() as f64;
        let style = self.session.config.caret_style;
        let full_width = matches!(style, CaretStyle::Block | CaretStyle::Outline | CaretStyle::Underline);
        let caret_h = if style == CaretStyle::Underline { font_px * 0.1 } else { font_px * 1.2 };
        let caret_w = match style {
            CaretStyle::Off => 0.0,
            CaretStyle::Default => font_px * 0.1,
            CaretStyle::Carrot => font_px * 0.25,
            CaretStyle::Banana | CaretStyle::Monkey => font_px,
            _ => font_px * 0.5,
        };

        // the letter the caret sits on, or the end of the last letter
        let word_rtl = word.get_attribute("dir").as_deref() == Some("rtl");
        let (mut left, letter_top, letter_h, letter_w) = if word_rtl && letters.length() > 0 {
            // caret.ts getTargetPositionAndWidth for a right-to-left word:
            // before a letter is its right edge, after the last one its left edge
            let after = input_len as u32 >= letters.length();
            let l: HtmlElement = letters.item((input_len as u32).min(letters.length() - 1)).unwrap().unchecked_into();
            let (lol, lw) = (l.offset_left() as f64, l.offset_width() as f64);
            let space_width = total_inline_margin(word);
            let after_correction = match (after, full_width) {
                (false, _) => 0.0,
                (true, true) => -space_width,
                (true, false) => -lw,
            };
            let tape_mode = self.session.config.tape_mode;
            let left = if tape_mode == TapeMode::Off {
                // the tape scrolls by margin; off the tape, the word's own left
                wl + lol + after_correction + if full_width { 0.0 } else { lw }
            } else {
                // the main caret stays at the tape margin, from the right
                let wrapper_w = by_id::<HtmlElement>("wordsWrapper").map(|w| w.offset_width() as f64).unwrap_or(0.0);
                let tape_offset = wrapper_w * (1.0 - self.session.config.tape_margin / 100.0);
                if tape_mode == TapeMode::Word {
                    let ww = word.offset_width() as f64;
                    (if full_width { 0.0 } else { lw }) - ww + lol + after_correction + tape_offset
                } else {
                    let width = if full_width && !after { lw } else { space_width };
                    tape_offset - if full_width { width } else { 0.0 }
                }
            };
            (left, wt + l.offset_top() as f64, l.offset_height() as f64, if after && full_width { space_width } else { lw })
        } else if (input_len as u32) < letters.length() {
            let l: HtmlElement = letters.item(input_len as u32).unwrap().unchecked_into();
            (wl + l.offset_left() as f64, wt + l.offset_top() as f64, l.offset_height() as f64, l.offset_width() as f64)
        } else if letters.length() > 0 {
            let l: HtmlElement = letters.item(letters.length() - 1).unwrap().unchecked_into();
            let w = l.offset_width() as f64;
            (wl + l.offset_left() as f64 + w, wt + l.offset_top() as f64, l.offset_height() as f64, w)
        } else {
            (wl, wt, font_px, font_px * 0.5)
        };
        let top = if style == CaretStyle::Underline {
            letter_top + letter_h
        } else {
            letter_top + (letter_h - caret_h) / 2.0
        };
        let width = if full_width { Some(letter_w) } else {
            left -= caret_w / 2.0;
            None
        };
        let duration = match self.session.config.smooth_caret {
            SmoothCaret::Off => 0,
            SmoothCaret::Slow => 150,
            SmoothCaret::Medium => 100,
            SmoothCaret::Fast => 85,
        };
        self.ui.caret.set(Some(CaretPos { left, top, width, duration }));
        // keep the hidden input on the active word (IME popups appear there)
        if let Some(ta) = by_id::<HtmlElement>("wordsInput") {
            let _ = ta.style().set_property("left", &format!("{wl}px"));
            let _ = ta.style().set_property("top", &format!("{wt}px"));
        }
    }

    /// The modes notice's view of the prepared test.
    fn publish_test_notice(&self, pace_wpm: Option<f64>) {
        let state = crate::view_model::TestNoticeState {
            pace_wpm,
            repeated: self.session.is_repeated,
            pace_repeat: self.session.is_pace_repeat,
            words_have_tab: self.session.words_have_tab,
            words_have_newline: self.session.words_have_newline,
            mode2: self.current_mode2(),
        };
        if self.ui.test_notice.with_untracked(|t| *t != state) {
            self.ui.test_notice.set(state);
        }
    }

    /// `getMode2(Config, getCurrentQuote())`.
    fn current_mode2(&self) -> String {
        self.session.config.mode2(self.session.generator.current_quote.as_ref().map(|q| q.id))
    }

    /// `getLocalPB`, `getActiveTagsPB`, and the results based speeds when the
    /// results are downloaded.
    fn pace_sources(&self) -> engine::pace_caret::PaceSources {
        let cfg = &self.session.config;
        let mode = serde_json::to_value(cfg.mode).ok().and_then(|m| m.as_str().map(String::from)).unwrap_or_default();
        let mode2 = self.current_mode2();
        let language = cfg.language.clone();
        let difficulty = cfg.difficulty.as_str().to_string();
        let key = crate::tags::PbKey {
            mode: &mode,
            mode2: &mode2,
            punctuation: cfg.punctuation,
            numbers: cfg.numbers,
            language: &language,
            difficulty: &difficulty,
            lazy_mode: cfg.lazy_mode,
        };
        let filter = engine::results_query::SettingsFilter {
            mode: &mode,
            mode2: &mode2,
            punctuation: cfg.punctuation,
            numbers: cfg.numbers,
            language: &language,
            difficulty: &difficulty,
            lazy_mode: cfg.lazy_mode,
            tag_ids: &[],
        };
        let pb_wpm = crate::account::get().and_then(|a| {
            a.user.with_untracked(|u| engine::results_query::local_pb(&u.as_ref()?["personalBests"], &filter, &cfg.funbox).and_then(|pb| pb["wpm"].as_f64()))
        });
        let (average10_wpm, daily_best_wpm) = crate::account_page::with_settings_results(cfg, &mode2, |results, filter| {
            (
                engine::results_query::average10(results, filter).map_or(0.0, |a| a.wpm),
                engine::results_query::daily_best(results, filter, js_sys::Date::now()).map_or(0.0, |a| a.wpm),
            )
        })
        .unwrap_or_default();
        engine::pace_caret::PaceSources { pb_wpm, tag_pb_wpm: crate::tags::active_tags_pb(&key), average10_wpm, daily_best_wpm }
    }

    fn show_result(&mut self, outcome: FinishOutcome) {
        let fmt = Formatting {
            typing_speed_unit: self.session.config.typing_speed_unit,
            always_show_decimal_places: self.session.config.always_show_decimal_places,
        };
        let pace_repeat = self.session.is_pace_repeat;
        self.pace.set_last_test_wpm(outcome.result.wpm, pace_repeat);
        let mut vm = ResultVm::from_outcome(&outcome, &self.session.config, fmt);
        // getTestType: "quote <length>"; QuoteSource
        if outcome.result.mode == Mode::Quote {
            vm.quote = self.session.generator.current_quote.clone();
            if let Some(name) = vm.quote.as_ref().and_then(|q| ["short", "medium", "long", "thicc"].get(q.group))
                && let Some(first) = vm.test_type.first_mut()
            {
                *first = format!("quote {name}");
            }
        }
        let r = &outcome.result;
        if crate::the_rest::glarses_mode() {
            let n = engine::format::js_number_to_string;
            web_sys::console::log_1(&format!(
                "Test Completed: {} wpm {}% acc {} raw {}% consistency",
                n(r.wpm), n(r.acc), n(r.raw_wpm), n(r.consistency)
            ).into());
        }
        if r.wpm == 0.0 && !outcome.difficulty_failed && r.test_duration >= 5.0 && crate::the_rest::sarcastic_result_message() {
            let i = (js_sys::Math::random() * SARCASTIC_MESSAGES.len() as f64).floor() as usize;
            let message = SARCASTIC_MESSAGES[i.min(SARCASTIC_MESSAGES.len() - 1)]
                .replacen("{time}", &engine::js::math_round(r.test_duration).to_string(), 1);
            crate::confetti::show(self.session.slow_timer);
            self.ui.notify_with(message, 0, Some("Nice"), 15000);
        }
        update_long_text_progress(self, &outcome.event_log);
        self.ui.can_retry_saving.set(false);
        self.ui.daily_lb_rank.set(None);
        self.ui.crown.set(crate::account::initial_crown(&outcome.result, outcome.dont_save, fmt));
        if let Some(t) = crate::tags::state() {
            let pb_allowed = !outcome.dont_save && crate::account::pb_eligible(&outcome.result);
            t.result_tags.set(crate::tags::result_tags(&outcome.result, pb_allowed, fmt));
            t.result_id.set(String::new());
        }
        // signed out, a valid test (upstream's dontSave is only about validity)
        if outcome.invalid.is_none() && !crate::account::is_authenticated() {
            // offered for saving once signed in
            crate::last_result::set(outcome.result.clone());
        }
        if !outcome.dont_save {
            // ChallengeController.verify, signed in only
            if crate::account::is_authenticated() && !outcome.result.bailed_out {
                crate::challenges::verify(&outcome.result, &self.session.config);
            }
            crate::account::save_result(&outcome.result, self.session.config.result_saving);
        }
        // TodayTracker.addSeconds(testDuration - afkDuration) / getString()
        self.today_seconds += outcome.result.test_duration - outcome.result.afk_duration as f64;
        vm.time_today = format!(
            "{} session",
            engine::live_stats::seconds_to_string(
                engine::js::math_round(self.today_seconds),
                true,
                true,
                engine::live_stats::Delimiter::Colon,
                true,
                false
            )
        );
        let ct = &self.session.custom_text;
        let history: Vec<_> = engine::words_history::build_words_history(&outcome.event_log, ct.limit_mode, ct.limit_value, perf_now())
            .into_iter()
            .filter(|w| !w.letters.is_empty())
            .collect();
        vm.history = history.iter().map(|w| history_word_html(w, fmt)).collect();
        vm.history_bursts = history.iter().map(|w| w.burst).collect();
        self.last_event_log = Some(outcome.event_log.clone());
        self.ui.result.set(Some(vm));
        self.ui.page.set(Page::Result);
        self.ui.test_active.set(false);
        self.ui.set_focus_mode(false);
        clear_funbox_ui(&self.ui);
    }
}

/// `sarcasticMessages` in `test-logic.ts`.
const SARCASTIC_MESSAGES: [&str; 10] = [
    "Congratulations. You just wasted {time} seconds of your life by typing nothing. Be proud of yourself.",
    "Bravo! You've managed to waste {time} seconds and accomplish exactly zero. A true productivity icon.",
    "That was {time} seconds of absolutely legendary idleness. History will remember this moment.",
    "Wow, {time} seconds of typing... nothing. Bold. Mysterious. Completely useless.",
    "Thank you for those {time} seconds of utter nothingness. The keyboard needed the break.",
    "A breathtaking display of inactivity. {time} seconds of absolutely nothing. Powerful.",
    "You just gave {time} seconds of your life to the void. And the void says thanks.",
    "Stunning. {time} seconds of intense... whatever that wasn't. Keep it up, champ.",
    "Is it performance art? A protest? Or just {time} seconds of glorious nothing? We may never know.",
    "You typed nothing for {time} seconds. And in that moment, you became legend.",
];

/// `isSlowTimer()`.
pub fn is_slow_timer() -> bool {
    peek(|c| c.session.slow_timer).unwrap_or(false)
}

fn font_size_px() -> f64 {
    active_word_el()
        .and_then(|w| window().get_computed_style(&w).ok().flatten())
        .and_then(|s| s.get_property_value("font-size").ok())
        .and_then(|v| v.trim_end_matches("px").parse().ok())
        .unwrap_or(32.0)
}

fn letters_html(letters: &[RenderedLetter]) -> String {
    let mut s = String::new();
    for l in letters {
        let class = l.class();
        let text = match l.text.as_str() {
            "\t" => "&#8594;".to_string(),
            "\n" => "&#8629;".to_string(),
            t => escape(t),
        };
        s.push_str(&format!(
            "<letter class=\"{class}\" data-ui-element=\"letter\" data-ui-state=\"{}\" data-char=\"{}\">{text}</letter>",
            l.status.as_str(),
            escape(&l.text)
        ));
    }
    s
}

/// `createTypoHints`: `(letter index, char)` per mistyped letter. Below: the
/// typed char. Both: the expected one (the letter shows the typed char).
fn create_typo_hints(text: &str, input: &str, indicate: IndicateTypos) -> Vec<(usize, String)> {
    if !matches!(indicate, IndicateTypos::Below | IndicateTypos::Both) {
        return Vec::new();
    }
    let word: Vec<char> = text.chars().collect();
    input
        .chars()
        .enumerate()
        .filter_map(|(i, typed)| {
            let expected = *word.get(i)?;
            (expected != typed).then(|| (i, if indicate == IndicateTypos::Both { expected } else { typed }.to_string()))
        })
        .collect()
}

const TYPO_HINT_CLASS: &str = "absolute bottom-[-1.1em] grid -translate-x-1/2 animate-(--correct-letter-animation) justify-center p-px text-center text-[0.75em] leading-[initial] text-(--correct-letter-color) opacity-50 text-shadow-none [.blind_&]:hidden";

/// The hints container of a word: `(letter indices, chars, left)` per hint.
fn typo_hints_html(hints: &[(Vec<usize>, String, f64)]) -> String {
    let mut s = String::from("<div class=\"hints [.joiningScript_&amp;]:wrap-normal\">");
    s.push_str(&typo_hints_inner(hints));
    s.push_str("</div>");
    s
}

fn typo_hints_inner(hints: &[(Vec<usize>, String, f64)]) -> String {
    let mut s = String::new();
    for (letters, chars, left) in hints {
        let idx = letters.iter().map(usize::to_string).collect::<Vec<_>>().join(",");
        s.push_str(&format!(
            "<hint data-ui-element=\"typoHint\" data-letters=\"{idx}\" class=\"{TYPO_HINT_CLASS}\" style=\"left: {left}px;\">{}</hint>",
            escape(chars)
        ));
    }
    s
}

/// One hint being merged (`HintSpan` in `typo-hints.ts`).
struct HintSpan {
    letters: Vec<usize>,
    chars: String,
    top: f64,
    start: f64,
    end: f64,
    width: f64,
}

impl HintSpan {
    fn center(&self) -> f64 {
        (self.start + self.end) / 2.0
    }
}

/// `mergeTypoHints`: hints of adjacent letters on one line that would overlap
/// become one, repeating backwards.
fn merge_typo_hints(spans_in: Vec<HintSpan>) -> Vec<HintSpan> {
    // p-px: one pixel of padding on each side
    const PADDING: f64 = 1.0;
    let mut spans: Vec<HintSpan> = Vec::new();
    for span in spans_in {
        spans.push(span);
        while spans.len() >= 2 {
            let (b, a) = (&spans[spans.len() - 1], &spans[spans.len() - 2]);
            let adjacent = b.letters.first() == a.letters.last().map(|l| l + 1).as_ref();
            if !adjacent || a.top != b.top || (a.center() - b.center()).abs() >= (a.width + b.width) / 2.0 {
                break;
            }
            let b = spans.pop().unwrap();
            let a = spans.pop().unwrap();
            spans.push(HintSpan {
                letters: [a.letters, b.letters].concat(),
                chars: a.chars + &b.chars,
                top: a.top,
                start: a.start.min(b.start),
                end: a.end.max(b.end),
                width: a.width + b.width - 2.0 * PADDING,
            });
        }
    }
    spans
}

/// TypoHints' measuring pass: measure each single-letter hint against its
/// letter, merge, and place the hints under their letters.
fn position_typo_hints() {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let Ok(containers) = doc.query_selector_all("#words .word > .hints") else { return };
    for i in 0..containers.length() {
        let Some(container) = containers.item(i).and_then(|n| n.dyn_into::<web_sys::Element>().ok()) else { continue };
        let hints = container.children();
        if hints.length() == 0 {
            continue;
        }
        let Some(word) = container.parent_element() else { continue };
        let letters = word.query_selector_all(":scope > letter").ok();
        let letter = |i: usize| letters.as_ref().and_then(|l| l.item(i as u32)).and_then(|n| n.dyn_into::<HtmlElement>().ok());
        let mut spans = Vec::new();
        for h in 0..hints.length() {
            let Some(hint) = hints.item(h).and_then(|e| e.dyn_into::<HtmlElement>().ok()) else { continue };
            let Some(index) = hint.get_attribute("data-letters").and_then(|s| s.parse::<usize>().ok()) else { continue };
            let l = letter(index);
            let left = l.as_ref().map(|l| l.offset_left() as f64).unwrap_or(0.0);
            spans.push(HintSpan {
                letters: vec![index],
                chars: hint.text_content().unwrap_or_default(),
                top: l.as_ref().map(|l| l.offset_top() as f64).unwrap_or(0.0),
                start: left,
                end: left + l.as_ref().map(|l| l.offset_width() as f64).unwrap_or(0.0),
                width: hint.offset_width() as f64,
            });
        }
        let merged: Vec<_> = merge_typo_hints(spans).into_iter().map(|s| { let c = s.center(); (s.letters, s.chars, c) }).collect();
        container.set_inner_html(&typo_hints_inner(&merged));
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn focus_input() {
    if let Some(ta) = by_id::<HtmlElement>("wordsInput") {
        let _ = ta.focus();
    }
}

fn with_composition_end(data: String) {
    with(|c| {
        if let Some(mut el) = textarea() {
            let ui = WebUi { first_rendered: c.first_rendered };
            c.session.on_composition_end(&data, perf_now(), &mut el, &ui);
            c.sync();
        }
    });
}

// ---------------------------------------------------------------------------
// DOM event entry points (wired in app.rs)
// ---------------------------------------------------------------------------

fn key_event(e: &web_sys::KeyboardEvent) -> KeyEvent {
    KeyEvent {
        key: e.key(),
        code: e.code(),
        shift: e.shift_key(),
        ctrl: e.ctrl_key(),
        alt: e.alt_key(),
        meta: e.meta_key(),
        repeat: e.repeat(),
    }
}

pub fn on_keydown(e: web_sys::KeyboardEvent) {
    with(|c| {
        let Some(mut el) = textarea() else { return };
        let ui = WebUi { first_rendered: c.first_rendered };
        let k = key_event(&e);
        crate::sound::set_key(&k.code, k.shift);
        c.layout_emulator.update_alt_gr_state(&k.code, engine::layout_emulator::KeyEventType::KeyDown, is_mac());
        // Tab moves focus to the restart button unless the test has tabs
        // (or tab is a hotkey, handled by `on_hotkey` after this)
        if k.key == "Tab" && !c.session.words_have_tab && !k.shift {
            let _ = c.session.on_keydown(&k, perf_now(), date_now(), &mut el, &ui);
            let hotkey = engine::hotkeys::action_for(&hotkey_state_of(c), &k.key, k.shift, k.ctrl, k.alt, k.meta, k.repeat).is_some();
            if !hotkey && let Some(b) = by_id::<HtmlElement>("restartTestButton") {
                e.prevent_default();
                let _ = b.focus();
            }
            c.sync();
            return;
        }
        let now = perf_now();
        if c.session.on_keydown(&k, now, date_now(), &mut el, &ui) {
            e.prevent_default();
            c.sync();
            return;
        }
        // layout emulation: type the emulated layout's character instead
        if let Some((_, layout)) = &c.layout {
            let ev = engine::layout_emulator::KeyEvent { code: &k.code, key: &k.key, shift_key: k.shift };
            let caps = e.get_modifier_state("CapsLock");
            if let Some(ch) = c.layout_emulator.get_char_from_event(&ev, layout, caps) {
                e.prevent_default();
                c.session.emulate_insert_text(&ch, now, false, &mut el, &ui);
            }
        }
        c.sync();
    });
}

fn hotkey_state_of(c: &Controller) -> engine::hotkeys::HotkeyState {
    engine::hotkeys::HotkeyState {
        quick_restart: c.session.config.quick_restart,
        on_test_page: matches!(c.ui.page.get_untracked(), Page::Test | Page::Result),
        words_have_tab: c.session.words_have_tab,
        words_have_newline: c.session.words_have_newline,
        funbox_58008: c.session.config.funbox.iter().any(|f| f == "58008"),
        long_test: !c.session.can_quick_restart(),
    }
}

/// The hotkey a keydown is, if any.
pub fn hotkey_action(e: &web_sys::KeyboardEvent) -> Option<engine::hotkeys::Action> {
    let state = peek(hotkey_state_of)?;
    engine::hotkeys::action_for(&state, &e.key(), e.shift_key(), e.ctrl_key(), e.alt_key(), e.meta_key(), e.repeat())
}

/// `isAnyPopupVisible()`: a modal or the command line is on screen.
pub fn any_popup_visible() -> bool {
    let Some(doc) = window().document() else { return false };
    let Ok(list) = doc.query_selector_all(".modalWrapper, #commandLineWrapper") else { return false };
    (0..list.length())
        .filter_map(|i| list.item(i).and_then(|n| n.dyn_into::<web_sys::Element>().ok()))
        .any(|el| { let r = el.get_bounding_client_rect(); r.width() > 0.0 && r.height() > 0.0 })
}

/// `isInteractiveElementFocused()`: plain tab and enter keep their usual
/// job on links, buttons and other inputs (not the words input).
fn interactive_element_focused() -> bool {
    let Some(el) = window().document().and_then(|d| d.active_element()) else { return false };
    if el.id() == "wordsInput" {
        return false;
    }
    let cl = el.class_list();
    matches!(el.tag_name().as_str(), "A" | "INPUT" | "TEXTAREA" | "SELECT" | "BUTTON")
        || cl.contains("button")
        || cl.contains("textButton")
        || cl.contains("modal")
}

/// `input/hotkeys`: the quick restart and command line hotkeys.
/// Returns true when the key opens the command line (the caller owns it).
pub fn on_hotkey(e: &web_sys::KeyboardEvent) -> bool {
    use engine::hotkeys::Action;
    let Some(action) = hotkey_action(e) else { return false };
    let key = e.key();
    // handleHotkeyOnInteractiveElement
    let plain = !e.shift_key() && !e.ctrl_key() && !e.meta_key();
    if plain && (key == "Tab" || key == "Enter") && interactive_element_focused() {
        return false;
    }
    if any_popup_visible() {
        return false;
    }
    e.prevent_default();
    e.stop_propagation();
    match action {
        Action::OpenCommandline => true,
        Action::QuickRestart { shift } => {
            if matches!(ui().map(|u| u.page.get_untracked()), Some(Page::Test | Page::Result)) {
                restart(RestartOptions { is_quick_restart: !shift, ..Default::default() });
            } else {
                show_test();
            }
            false
        }
    }
}

pub fn on_keyup(e: web_sys::KeyboardEvent) {
    with(|c| {
        c.layout_emulator.update_alt_gr_state(&e.code(), engine::layout_emulator::KeyEventType::KeyUp, is_mac());
        if c.session.on_keyup(&key_event(&e), perf_now()) {
            e.prevent_default();
        }
        c.sync();
    });
}

pub fn on_before_input(e: web_sys::InputEvent) {
    with(|c| {
        let Some(el) = textarea() else { return };
        let ui = WebUi { first_rendered: c.first_rendered };
        let ev = match e.input_type().as_str() {
            "insertText" => match e.data() {
                Some(d) => BeforeInput::InsertText(d),
                None => BeforeInput::Unsupported,
            },
            "insertLineBreak" => BeforeInput::InsertLineBreak,
            "deleteWordBackward" => BeforeInput::DeleteWordBackward,
            "deleteContentBackward" => BeforeInput::DeleteContentBackward,
            "insertCompositionText" | "insertFromComposition" => BeforeInput::Composition { is_composing: e.is_composing() },
            _ => BeforeInput::Unsupported,
        };
        if c.session.on_before_input(&ev, &el, &ui) {
            e.prevent_default();
        }
    });
}

pub fn on_input(e: web_sys::InputEvent) {
    with(|c| {
        let Some(mut el) = textarea() else { return };
        let ui = WebUi { first_rendered: c.first_rendered };
        let kind = match e.input_type().as_str() {
            "insertText" => match e.data() {
                Some(d) => InputKind::InsertText(d),
                None => InputKind::Unsupported,
            },
            "insertLineBreak" => InputKind::InsertLineBreak,
            "deleteWordBackward" => InputKind::Delete(engine::events::types::DeleteInputType::DeleteWordBackward),
            "deleteContentBackward" => InputKind::Delete(engine::events::types::DeleteInputType::DeleteContentBackward),
            "insertCompositionText" | "insertFromComposition" => InputKind::Composition(e.data()),
            _ => InputKind::Unsupported,
        };
        if matches!(kind, InputKind::Unsupported) {
            e.prevent_default();
            return;
        }
        c.session.on_input(kind, perf_now(), &mut el, &ui);
        c.sync();
    });
}

pub fn on_composition_start() {
    with(|c| {
        let ui = WebUi { first_rendered: c.first_rendered };
        c.session.on_composition_start(perf_now(), &ui);
        c.sync();
    });
}

pub fn on_composition_update(data: String) {
    with(|c| {
        c.session.on_composition_update(&data, perf_now());
        c.sync();
    });
}

pub fn on_composition_end(data: String) {
    with_composition_end(data);
}

/// Keep the caret at the end of the input (`onSelectionChange`/`onFocus`).
pub fn keep_caret_at_end() {
    if let Some(ta) = by_id::<HtmlTextAreaElement>("wordsInput") {
        let len = ta.value().encode_utf16().count() as u32;
        let _ = ta.set_selection_range(len, len);
    }
}

pub fn relayout() {
    with(|c| {
        c.ui.wrapper_height.set(None);
        c.layout(true);
    });
}

pub const LOCAL_FONT_KEY: &str = "LocalFontFamilyFile";
pub const LOCAL_BACKGROUND_KEY: &str = "LocalBackgroundFile";

fn file_signal(ui: Ui, key: &str) -> RwSignal<Option<String>> {
    if key == LOCAL_FONT_KEY { ui.local_font } else { ui.local_background }
}

/// `FileStorage.getFile(key)`.
pub fn file_load(key: &str) -> Option<String> {
    window().local_storage().ok().flatten()?.get_item(key).ok().flatten()
}

/// `FileStorage.storeFile` / `deleteFile`.
pub fn file_store(ui: Ui, key: &str, data_url: Option<String>) {
    if let Some(storage) = window().local_storage().ok().flatten() {
        let ok = match &data_url {
            Some(url) => storage.set_item(key, url).is_ok(),
            None => storage.remove_item(key).is_ok(),
        };
        if !ok {
            ui.notify_error("Failed to store the file: it is too large".into());
            return;
        }
    }
    file_signal(ui, key).set(data_url);
}

/// The file inputs' change handlers (`customFontUploadSolid`,
/// `customBackgroundUploadSolid`): validate, read as a data URL, store.
pub fn file_upload(ui: Ui, key: &'static str, input: web_sys::HtmlInputElement) {
    let Some(file) = input.files().and_then(|f| f.get(0)) else { return };
    let valid = if key == LOCAL_FONT_KEY {
        let lower = file.name().to_lowercase();
        ["font/woff", "font/woff2", "font/ttf", "font/otf"].iter().any(|t| file.type_().contains(t))
            || [".woff", ".woff2", ".ttf", ".otf"].iter().any(|e| lower.ends_with(e))
    } else {
        ["image/jpeg", "image/jpg", "image/png", "image/gif", "image/webp"].iter().any(|t| file.type_().contains(t))
    };
    if !valid {
        ui.notify(if key == LOCAL_FONT_KEY {
            "Unsupported font format, must be woff, woff2, ttf or otf.".into()
        } else {
            "Unsupported image format".into()
        });
        input.set_value("");
        return;
    }
    let Ok(reader) = web_sys::FileReader::new() else { return };
    let r2 = reader.clone();
    let onload = wasm_bindgen::closure::Closure::once_into_js(move || {
        if let Some(url) = r2.result().ok().and_then(|v| v.as_string()) {
            file_store(ui, key, Some(url));
        }
    });
    reader.set_onload(Some(onload.unchecked_ref()));
    let _ = reader.read_as_data_url(&file);
    input.set_value("");
}

/// The command line's "Local background..." / "Local font...": a hidden
/// file input, clicked, removed once a file is read (or none picked).
pub fn pick_local_file(ui: Ui, key: &'static str, accept: &str) {
    let Some(doc) = window().document() else { return };
    let Some(input) = doc.create_element("input").ok().and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
    input.set_type("file");
    input.set_accept(accept);
    let _ = input.set_attribute("style", "display: none");
    if let Some(body) = doc.body() {
        let _ = body.append_child(&input);
    }
    let el = input.clone();
    let onchange = wasm_bindgen::closure::Closure::once_into_js(move || {
        file_upload(ui, key, el.clone());
        el.remove();
    });
    input.set_onchange(Some(onchange.unchecked_ref()));
    input.click();
}

/// The custom font button: `showSimpleModal` with a font name input.
pub fn custom_font_prompt(ui: Ui) {
    crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
        title: "Custom font".into(),
        text: Some("Make sure you have the font installed on your computer before applying".into()),
        inputs: vec![crate::simple_modal::SimpleInput { label: None, placeholder: "font name".into(), init: String::new(), kind: crate::simple_modal::InputKind::Text }],
        button_text: "apply".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: std::sync::Arc::new(move |v: Vec<String>| {
            let name = v[0].clone();
            // normalizeName: trim, spaces to underscores
            let name = name.trim().replace(' ', "_");
            let valid = !name.is_empty()
                && name.len() <= 50
                && name.chars().all(|c| c.is_ascii_alphanumeric() || "_-+.".contains(c));
            if !valid {
                ui.notify_error("Invalid font name".into());
                return;
            }
            apply_setting("fontFamily", &serde_json::Value::String(name));
            ui.notify("Font applied".into());
        }),
    });
}

/// `copyToClipboard` in `words-history.ts`.
fn copy_to_clipboard(ui: Ui, content: &str, message: Option<String>) {
    let promise = window().navigator().clipboard().write_text(content);
    wasm_bindgen_futures::spawn_local(async move {
        match wasm_bindgen_futures::JsFuture::from(promise).await {
            Ok(_) => ui.notify(message.unwrap_or_else(|| "Copied to clipboard".into())),
            Err(_) => ui.notify_error("Could not copy to clipboard".into()),
        }
    });
}

/// The words typed so far (`TestWords.words.slice(0, inputHistory.length)`).
fn typed_target_words(c: &Controller, log: &engine::events::types::EventLog, with_commit: bool) -> Vec<String> {
    let typed = engine::events::stats::get_input_history(log).len();
    c.session.words.all().iter().take(typed).map(|w| if with_commit { w.text_with_commit.clone() } else { w.text.clone() }).collect()
}

/// `copyWordsList`.
pub fn copy_words_list() {
    let Some((ui, text)) = with(|c| {
        let log = c.last_event_log.as_ref()?;
        let text = if c.session.config.mode == Mode::Zen {
            engine::events::stats::get_input_history(log).join("")
        } else {
            typed_target_words(c, log, true).join("")
        };
        Some((c.ui, text))
    }).flatten() else { return };
    copy_to_clipboard(ui, &text, None);
}

/// `copyMissedWordsList`.
pub fn copy_missed_words_list() {
    let Some((ui, text)) = with(|c| {
        let log = c.last_event_log.as_ref()?;
        let text = if c.session.config.mode == Mode::Zen {
            engine::events::stats::get_input_history(log).join("")
        } else {
            engine::events::stats::get_missed_words(log).into_iter().map(|(w, _)| w).collect::<Vec<_>>().join(" ")
        };
        Some((c.ui, text))
    }).flatten() else { return };
    copy_to_clipboard(ui, &text, None);
}

/// `copySlowWordsList` (its threshold modal as a prompt).
pub fn copy_slow_words_list() {
    let Some((ui, words, bursts)) = with(|c| {
        let log = c.last_event_log.as_ref()?;
        let bursts = engine::events::stats::get_word_burst_history(log, perf_now());
        let words = if c.session.config.mode == Mode::Zen {
            engine::events::stats::get_input_history(log)
        } else {
            typed_target_words(c, log, false)
        };
        Some((c.ui, words, bursts))
    }).flatten() else { return };
    let valid: Vec<f64> = bursts.iter().copied().filter(|w| w.is_finite() && *w > 0.0).collect();
    let avg = if valid.is_empty() { 80.0 } else { engine::js::math_round(valid.iter().sum::<f64>() / valid.len() as f64) };
    crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
        title: "Copy slow words".into(),
        text: None,
        inputs: vec![crate::simple_modal::SimpleInput {
            label: Some("WPM threshold:".into()),
            placeholder: "80".into(),
            init: engine::format::js_number_to_string(avg),
            kind: crate::simple_modal::InputKind::Number,
        }],
        button_text: "copy".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: std::sync::Arc::new(move |v: Vec<String>| copy_slow_words(ui, &words, &bursts, &v[0])),
    });
}

fn copy_slow_words(ui: Ui, words: &[String], bursts: &[f64], input: &str) {
    let Ok(threshold) = input.trim().parse::<f64>() else { return };
    if !(threshold.is_finite() && threshold > 0.0) {
        return;
    }
    let slow: Vec<String> = words
        .iter()
        .enumerate()
        .filter(|(i, _)| bursts.get(*i).copied().unwrap_or(f64::INFINITY) < threshold)
        .map(|(_, w)| w.clone())
        .collect();
    if slow.is_empty() {
        ui.notify(format!("No words typed under {} WPM", engine::format::js_number_to_string(threshold)));
        return;
    }
    let msg = format!("Copied {} slow word{} to clipboard", slow.len(), if slow.len() > 1 { "s" } else { "" });
    copy_to_clipboard(ui, &slow.join(" "), Some(msg));
}

const BAIL_OUT_NOTE: &str = "You can start an infinite test by inputting 0. Then, to stop the test, use the Bail Out feature:<br>(<kbd>esc</kbd> or <kbd>ctrl/cmd</kbd> + <kbd>shift</kbd> + <kbd>p</kbd> &gt; Bail Out)";

/// `CustomTestDurationModal.tsx`.
pub fn show_test_duration_modal() {
    let Some((ui, time)) = with(|c| (c.ui, c.session.config.time)) else { return };
    crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
        title: "Test Duration".into(),
        text: None,
        inputs: vec![crate::simple_modal::SimpleInput { label: None, placeholder: "duration".into(), init: time.to_string(), kind: crate::simple_modal::InputKind::Text }],
        button_text: "apply".into(),
        live: Some(std::sync::Arc::new(|v: &str| {
            let d = crate::simple_modal::parse_duration(v);
            if d < 0.0 {
                "Negative time? Really?".into()
            } else if d == 0.0 {
                "Infinite test".into()
            } else {
                crate::simple_modal::format_duration(d)
            }
        })),
        note_html: Some(format!("You can use \u{201c}h\u{201d} for hours and \u{201c}m\u{201d} for minutes, for example \u{201c}1h30m\u{201d}.<br><br>{BAIL_OUT_NOTE}")),
        check: None,
        valid: None,
        on_submit: std::sync::Arc::new(move |v: Vec<String>| {
            let v = v[0].clone();
            let val = crate::simple_modal::parse_duration(&v);
            if !val.is_finite() || val < 0.0 {
                ui.notify("Custom time must be a positive number or zero".into());
                return;
            }
            apply_setting("time", &serde_json::json!(val as u32));
            restart(RestartOptions::default());
            if val >= 1800.0 {
                ui.notify("Stay safe and take breaks!".into());
            } else if val == 0.0 {
                ui.notify("Infinite time! Make sure to use Bail Out from the command line to save your result.".into());
            }
        }),
    });
}

/// `CustomWordAmountModal.tsx`.
pub fn show_word_amount_modal() {
    let Some((ui, words)) = with(|c| (c.ui, c.session.config.words)) else { return };
    crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
        title: "Custom word amount".into(),
        text: None,
        inputs: vec![crate::simple_modal::SimpleInput { label: None, placeholder: "word amount".into(), init: words.to_string(), kind: crate::simple_modal::InputKind::Number }],
        button_text: "apply".into(),
        live: None,
        note_html: Some(BAIL_OUT_NOTE.into()),
        check: None,
        valid: None,
        on_submit: std::sync::Arc::new(move |v: Vec<String>| {
            let v = v[0].clone();
            let Ok(val) = v.trim().parse::<u32>() else {
                ui.notify("Word amount must be a non-negative number".into());
                return;
            };
            apply_setting("words", &serde_json::json!(val));
            restart(RestartOptions::default());
            if val > 2000 {
                ui.notify("Stay safe and take breaks!".into());
            } else if val == 0 {
                ui.notify("Infinite words! Make sure to use Bail Out from the command line to save your result.".into());
            }
        }),
    });
}

fn save_custom_text(ct: &engine::words::data::CustomTextSettings) {
    if let (Some(s), Ok(j)) = (local_storage(), serde_json::to_string(ct)) {
        let _ = s.set_item(CUSTOM_TEXT_KEY, &j);
    }
}

/// PractiseWordsModal "start": `PractiseWords.init(missed, slow)`, then
/// `restartTest({ practiseMissed: true })`.
pub fn start_practise(missed: engine::practise_words::Missed, slow: bool) {
    with(|c| {
        let input = engine::practise_words::PractiseInput {
            event_log: c.last_event_log.as_ref(),
            config: &c.session.config,
            words: &c.session.words,
            custom_text: &c.session.custom_text,
            performance_now: perf_now(),
        };
        let outcome = c.practise.init(missed, slow, &input);
        for n in outcome.notices {
            c.ui.notify(n);
        }
        let Some(apply) = outcome.apply else { return };
        // setConfig("mode", "custom", { nosave: true })
        c.session.config.set_with_overrides("mode", |cfg| cfg.mode = apply.mode);
        if !apply.nosave {
            save_config(&c.session.config);
        }
        c.ui.config.set(c.session.config.clone());
        c.session.custom_text = apply.custom_text;
        save_custom_text(&c.session.custom_text);
    });
    // upstream restarts whether or not init started a practice test
    restart(RestartOptions { practise_missed: true, ..Default::default() });
}

/// One quote in the quote search list.
#[derive(Clone, Debug, PartialEq)]
pub struct QuoteRow {
    pub id: i64,
    pub text: String,
    pub source: String,
    pub length: u32,
    pub group: usize,
}

/// QuoteSearchModal `afterShow`: the language's quotes (fetched if needed)
/// and whether the language is right to left.
pub async fn quote_search_data() -> Option<(String, Vec<QuoteRow>, bool)> {
    let language = with(|c| c.session.config.language.clone())?;
    let _ = ensure_language(&language).await;
    let lang = if language.starts_with("swiss_german") { "german".to_string() } else { language.clone() };
    let quotes_lang = engine::text::remove_language_size(&lang);
    if with(|c| c.session.quotes.needs_fetch(&lang)).unwrap_or(false) {
        let text = fetch_text(&format!("quotes/{quotes_lang}.json")).await.ok()?;
        let file = serde_json::from_str::<QuoteFile>(&text).ok()?;
        with(|c| {
            let lengths = c.session.config.quote_length.clone();
            let mut rng = MathRandom;
            c.session.quotes.load(file, Some(&lengths), &mut rng);
        });
    }
    with(|c| {
        let rtl = c.languages.get(&language).is_some_and(|l| l.right_to_left);
        let rows = c
            .session
            .quotes
            .quotes
            .iter()
            .map(|q| QuoteRow { id: q.id, text: q.text.clone(), source: q.source.clone(), length: q.length, group: q.group })
            .collect();
        (quotes_lang.clone(), rows, rtl)
    })
}

/// QuoteSearchModal `applyQuote(id)`.
pub fn apply_quote(id: i64) {
    let Some(ui) = with(|c| c.ui) else { return };
    if id < 0 {
        ui.notify("Quote ID must be at least 1".into());
        return;
    }
    with(|c| {
        c.session.selected_quote_id = id;
        c.session.config.quote_length = vec![-2];
        save_config(&c.session.config);
        c.ui.config.set(c.session.config.clone());
    });
    restart(RestartOptions::default());
}

impl Controller {
    fn push_replay(&self, stats: Option<String>) {
        let stats = stats.or_else(|| self.ui.replay.with_untracked(|r| r.as_ref().map(|r| r.stats.clone()))).unwrap_or_default();
        self.ui.replay.set(Some(crate::view_model::ReplayVm {
            play_state: self.replay_state,
            words: self.replay.words.clone(),
            stats,
        }));
    }

    /// `pauseReplay`.
    fn pause_replay(&mut self) {
        for h in self.replay_timeouts.drain(..) {
            window().clear_timeout_with_handle(h);
        }
        self.replay.target_cur_pos = self.replay.cur_pos;
        self.replay.target_word_pos = self.replay.word_pos;
        if self.replay_state == "playing" {
            self.replay_state = "paused";
        }
    }
}

/// `toggleReplayDisplay`.
pub fn toggle_replay() {
    with(|c| {
        if c.ui.replay.with_untracked(Option::is_none) {
            let Some(log) = c.last_event_log.as_ref() else { return };
            c.replay = engine::replay::Replay::from_log(log);
            c.replay_state = "start";
            c.replay.initialize_prompt();
            let (_, time) = c.replay.load_old();
            let stats = c.replay.stats(time);
            c.push_replay(Some(stats));
        } else {
            if c.replay_state == "playing" {
                c.pause_replay();
            }
            c.ui.replay.set(None);
        }
    });
}

/// `resetReplay`.
fn reset_replay() {
    with(|c| {
        c.pause_replay();
        c.replay_state = "start";
        c.ui.replay.set(None);
    });
}

/// `playSound(error)` in replay.ts.
fn replay_sound(cfg: &Config, error: bool) {
    if error && cfg.play_sound_on_error != engine::config::PlaySoundOnError::Off {
        crate::sound::play_error(cfg.play_sound_on_error, cfg.sound_volume);
    } else {
        crate::sound::play_click(cfg.play_sound_on_click, cfg.sound_volume);
    }
}

/// `togglePlayback`.
pub fn toggle_replay_playback() {
    let playing = with(|c| c.replay_state == "playing").unwrap_or(false);
    if playing {
        with(|c| {
            c.pause_replay();
            c.push_replay(None);
        });
    } else {
        play_replay();
    }
}

/// `playReplay`.
fn play_replay() {
    with(|c| {
        c.replay.cur_pos = 0;
        c.replay.word_pos = 0;
        c.replay_state = "playing";
        c.replay.initialize_prompt();
        let (start, _) = c.replay.load_old();
        let Some(last_time) = c.replay.actions.get(start).map(|a| a.time) else { return };
        let end_time = c.replay.actions.last().map(|a| a.time).unwrap_or(last_time);
        let mut handles = Vec::new();
        let mut sw = engine::js::math_round(last_time / 1000.0) as i64;
        let sw_end = engine::js::math_round(end_time / 1000.0) as i64;
        while sw <= sw_end {
            let t = sw as u32;
            handles.push(set_timeout(t as f64 * 1000.0 - last_time, move || {
                with(|c| {
                    let stats = c.replay.stats(t);
                    c.push_replay(Some(stats));
                });
            }));
            sw += 1;
        }
        for (i, item) in c.replay.actions.clone().into_iter().enumerate().skip(start) {
            let _ = i;
            handles.push(set_timeout(item.time - last_time, move || {
                with(|c| {
                    if c.replay.words.get(c.replay.word_pos).is_some() {
                        let error = c.replay.apply(&item.action);
                        replay_sound(&c.session.config, error);
                    }
                    c.push_replay(None);
                });
            }));
        }
        handles.push(set_timeout(end_time - last_time, || {
            with(|c| {
                c.replay.target_cur_pos = 0;
                c.replay.target_word_pos = 0;
                c.replay_state = "start";
                c.push_replay(None);
            });
        }));
        c.replay_timeouts = handles;
        c.push_replay(None);
    });
}

/// `jumpToLetter(wordIndex, letterIndex)`.
pub fn replay_jump_to(word_index: usize, letter_index: usize) {
    with(|c| {
        c.pause_replay();
        c.replay.target_word_pos = word_index;
        c.replay.target_cur_pos = letter_index;
        c.replay.initialize_prompt();
        let (_, time) = c.replay.load_old();
        let stats = c.replay.stats(time);
        c.push_replay(Some(stats));
    });
}

/// `captureResult` then copy (`captureAndCopyToClipboard`) or download
/// (`captureAndDownload`).
pub fn screenshot_result(download: bool) {
    let Some(ui) = with(|c| {
        // prepare(): pause the replay, enter screenshot mode
        if c.replay_state == "playing" {
            c.pause_replay();
            c.push_replay(None);
        }
        c.ui
    }) else { return };
    ui.screenshotting.set(true);
    wasm_bindgen_futures::spawn_local(async move {
        next_frame().await;
        let _ = window().scroll_to_with_x_and_y(0.0, 0.0);
        next_frame().await;
        let blob = match by_id::<HtmlElement>("resultScreenshotTarget") {
            Some(target) => crate::screenshot::capture(&target, 32.0).await,
            None => Err("Screenshot target element not found".into()),
        };
        ui.screenshotting.set(false);
        let blob = match blob {
            Ok(b) => b,
            Err(e) => {
                ui.notify_error(e);
                return;
            }
        };
        if download {
            let stamp: String = String::from(js_sys::Date::new_0().to_iso_string()).replace([':', '.'], "-");
            match crate::screenshot::download(&blob, &format!("monkeytype-result-{stamp}.png")) {
                Ok(()) => ui.notify("Screenshot download started".into()),
                Err(_) => ui.notify_error("Failed to download screenshot".into()),
            }
        } else {
            match crate::screenshot::copy_to_clipboard(&blob).await {
                Ok(()) => ui.notify("Copied screenshot to clipboard".into()),
                Err(e) => ui.notify(e),
            }
        }
    });
}

/// ShareTestSettings: the current mode2 (`getMode2(config, currentQuote)`)
/// and custom text.
pub fn share_context() -> (String, engine::words::data::CustomTextSettings) {
    with(|c| {
        let quote_id = c.session.generator.current_quote.as_ref().map(|q| q.id);
        (c.session.config.mode2(quote_id), c.session.custom_text.clone())
    })
    .unwrap_or_default()
}

/// `buildTestSettingsLink(settings)`: `null` for a setting left out.
pub fn build_share_link(values: [Option<serde_json::Value>; 8]) -> String {
    let json = serde_json::Value::Array(values.into_iter().map(|v| v.unwrap_or(serde_json::Value::Null)).collect()).to_string();
    let origin = window().location().origin().unwrap_or_default();
    format!("{origin}?testSettings={}", engine::lz::compress_to_uri(&json))
}

/// The `?testSettings=` url action (`url-actions/actions/test-settings.ts`):
/// apply the shared settings without saving them, then drop the param.
fn apply_url_actions() {
    let search = window().location().search().unwrap_or_default();
    // getRawParams: split at the first "=", keep "+"
    let Some(raw) = search.trim_start_matches('?').split('&').find_map(|pair| pair.strip_prefix("testSettings=")) else { return };
    let value = String::from(js_sys::decode_uri_component(raw).unwrap_or_else(|_| raw.into()));
    let parsed = engine::lz::decompress_from_uri(&value).and_then(|json| serde_json::from_str::<Vec<serde_json::Value>>(&json).ok());
    let Some(t) = parsed.filter(|t| t.len() == 8) else {
        with(|c| c.ui.notify_error("Failed to load test settings from URL".into()));
        return;
    };
    use serde_json::Value;
    with(|c| {
        let cfg = &mut c.session.config;
        let mut applied: Vec<String> = Vec::new();
        if let Some(mode) = t[0].as_str().and_then(|m| serde_json::from_value::<Mode>(Value::String(m.into())).ok()) {
            cfg.set_with_overrides("mode", |cfg| cfg.mode = mode);
            applied.push(format!("mode: {}", t[0].as_str().unwrap_or_default()));
        }
        if let Some(mode2) = t[1].as_str() {
            let n = mode2.parse::<i64>().unwrap_or(0);
            match cfg.mode {
                Mode::Time => cfg.time = n.max(0) as u32,
                Mode::Words => cfg.words = n.max(0) as u32,
                Mode::Quote => {
                    cfg.quote_length = vec![-2];
                    c.session.selected_quote_id = n;
                }
                _ => {}
            }
            applied.push(format!("mode2: {mode2}"));
        }
        if !t[2].is_null() {
            let mut ct = c.session.custom_text.clone();
            if let Some(text) = t[2].get("text").and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok()) {
                ct.set_text(text);
            }
            if let Some(mode) = t[2].get("mode").and_then(|v| serde_json::from_value(v.clone()).ok()) {
                ct.set_mode(mode);
            } else {
                ct.set_mode(engine::words::data::CustomTextMode::Repeat);
            }
            if let Some(limit) = t[2].get("limit") {
                if let Some(m) = limit.get("mode").and_then(|v| serde_json::from_value(v.clone()).ok()) {
                    ct.limit_mode = m;
                }
                if let Some(v) = limit.get("value").and_then(Value::as_u64) {
                    ct.limit_value = v as u32;
                }
            }
            if let Some(p) = t[2].get("pipeDelimiter").and_then(Value::as_bool) {
                ct.pipe_delimiter = p;
            }
            c.session.custom_text = ct;
            applied.push("custom text settings".into());
        }
        let cfg = &mut c.session.config;
        if let Some(p) = t[3].as_bool() {
            cfg.punctuation = p;
            applied.push(format!("punctuation: {}", if p { "on" } else { "off" }));
        }
        if let Some(n) = t[4].as_bool() {
            cfg.numbers = n;
            applied.push(format!("numbers: {}", if n { "on" } else { "off" }));
        }
        if let Some(l) = t[5].as_str() {
            cfg.language = l.to_string();
            applied.push(format!("language: {l}"));
        }
        if let Some(d) = t[6].as_str().and_then(|d| serde_json::from_value(Value::String(d.into())).ok()) {
            cfg.difficulty = d;
            applied.push(format!("difficulty: {}", t[6].as_str().unwrap_or_default()));
        }
        // funbox: an array, or a legacy "#" separated string
        let funbox: Option<Vec<String>> = match &t[7] {
            Value::Array(a) => Some(a.iter().filter_map(|v| v.as_str().map(String::from)).collect()),
            Value::String(s) => Some(s.split('#').map(String::from).collect()),
            _ => None,
        };
        if let Some(f) = funbox {
            applied.push(format!("funbox: {}", f.join(", ")));
            cfg.funbox = f;
        }
        c.ui.config.set(c.session.config.clone());
        if !applied.is_empty() {
            c.ui.notify(format!("Settings applied from URL:\n\n{}", applied.join("\n")));
        }
    });
    // drop the param from the url
    if let Ok(history) = window().history() {
        let path = window().location().pathname().unwrap_or_else(|_| "/".into());
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&path));
    }
}

// ---- saved custom texts (`custom-text.ts`: localStorage "customText" / "customTextLong") ----

/// One saved custom text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedText {
    pub text: String,
    pub is_pipe_delimiter: bool,
    pub progress: Option<f64>,
}

fn saved_key(long: bool) -> &'static str {
    if long { "customTextLong" } else { "customText" }
}

/// `getLocalStorage()` / `getLocalStorageLong()`, with `migrateCustomText`.
fn saved_texts_load(long: bool) -> Vec<(String, SavedText)> {
    let Some(raw) = local_storage().and_then(|s| s.get_item(saved_key(long)).ok().flatten()) else { return Vec::new() };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(&raw) else { return Vec::new() };
    map.into_iter()
        .filter_map(|(name, entry)| match entry {
            serde_json::Value::String(text) => Some((name, SavedText { text, ..Default::default() })),
            serde_json::Value::Object(o) => {
                let text = o.get("text")?.as_str()?.to_string();
                Some((
                    name,
                    SavedText {
                        text,
                        is_pipe_delimiter: o.get("isPipeDelimiter").and_then(|v| v.as_bool()) == Some(true),
                        progress: o.get("progress").and_then(|v| v.as_f64()),
                    },
                ))
            }
            _ => None,
        })
        .collect()
}

fn saved_texts_store(long: bool, texts: &[(String, SavedText)]) -> bool {
    let mut map = serde_json::Map::new();
    for (name, t) in texts {
        let mut o = serde_json::Map::new();
        o.insert("text".into(), t.text.clone().into());
        if let Some(p) = t.progress {
            // a JS number: integers have no ".0"
            let v = if p.fract() == 0.0 && p.abs() < 9e15 { serde_json::json!(p as i64) } else { serde_json::json!(p) };
            o.insert("progress".into(), v);
        }
        o.insert("isPipeDelimiter".into(), t.is_pipe_delimiter.into());
        map.insert(name.clone(), serde_json::Value::Object(o));
    }
    local_storage().is_some_and(|s| s.set_item(saved_key(long), &serde_json::Value::Object(map).to_string()).is_ok())
}

/// `getCustomTextNames(long)`.
pub fn saved_text_names(long: bool) -> Vec<String> {
    saved_texts_load(long).into_iter().map(|(n, _)| n).collect()
}

pub fn saved_text(name: &str, long: bool) -> Option<SavedText> {
    saved_texts_load(long).into_iter().find(|(n, _)| n == name).map(|(_, t)| t)
}

/// `getCustomText(name, long)`: split by "|" or / +/.
pub fn saved_text_words(name: &str, long: bool) -> Vec<String> {
    let Some(t) = saved_text(name, long) else { return Vec::new() };
    if t.is_pipe_delimiter {
        t.text.split('|').map(str::to_string).collect()
    } else {
        js_split_spaces(&t.text)
    }
}

/// `"a  b".split(/ +/)`: keeps leading/trailing empty strings like JS.
fn js_split_spaces(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_spaces = false;
    for c in s.chars() {
        if c == ' ' {
            if !in_spaces {
                out.push(std::mem::take(&mut cur));
                in_spaces = true;
            }
        } else {
            in_spaces = false;
            cur.push(c);
        }
    }
    out.push(cur);
    out
}

/// `setCustomText(name, words, long, isPipeDelimiter)`.
pub fn saved_text_save(name: &str, words: &[String], long: bool, is_pipe_delimiter: bool) -> bool {
    let mut texts = saved_texts_load(long);
    let entry = SavedText {
        text: words.join(if is_pipe_delimiter { "|" } else { " " }),
        is_pipe_delimiter,
        progress: long.then_some(0.0),
    };
    match texts.iter_mut().find(|(n, _)| n == name) {
        Some((_, t)) => *t = entry,
        None => texts.push((name.to_string(), entry)),
    }
    saved_texts_store(long, &texts)
}

/// `deleteCustomText(name, long)`.
pub fn saved_text_delete(name: &str, long: bool) {
    let mut texts = saved_texts_load(long);
    texts.retain(|(n, _)| n != name);
    saved_texts_store(long, &texts);
}

/// `getCustomTextLongProgress(name)`.
pub fn saved_text_progress(name: &str) -> usize {
    saved_text(name, true).and_then(|t| t.progress).unwrap_or(0.0).max(0.0) as usize
}

/// `setCustomTextLongProgress(name, progress)`.
pub fn saved_text_set_progress(name: &str, progress: usize) {
    let mut texts = saved_texts_load(true);
    if let Some((_, t)) = texts.iter_mut().find(|(n, _)| n == name) {
        t.progress = Some(progress as f64);
        saved_texts_store(true, &texts);
    }
}

/// `setCustomTextIndicator(...)`.
pub fn set_custom_text_indicator(indicator: Option<(String, bool)>) {
    with(|c| {
        c.session.custom_text_is_long = indicator.as_ref().is_some_and(|(_, long)| *long);
        c.ui.custom_text_indicator.set(indicator);
    });
}

/// `CustomText.setText(words)`: also sets the limit value to the word count.
fn set_custom_text_words(c: &mut Controller, words: Vec<String>) {
    c.session.custom_text.limit_value = words.len() as u32;
    c.session.custom_text.text = words;
    save_custom_text(&c.session.custom_text);
}

/// SavedTextsModal `handleResetProgress`.
pub fn reset_long_text_progress(name: &str) {
    saved_text_set_progress(name, 0);
    let words = saved_text_words(name, true);
    let pipe = saved_text(name, true).is_some_and(|t| t.is_pipe_delimiter);
    with(|c| {
        c.session.custom_text.pipe_delimiter = pipe;
        set_custom_text_words(c, words);
    });
}

/// `finish()`: update a loaded long custom text's progress.
fn update_long_text_progress(c: &mut Controller, log: &engine::events::types::EventLog) {
    let Some((name, true)) = c.ui.custom_text_indicator.get_untracked() else { return };
    if c.session.config.mode != Mode::Custom || name.is_empty() {
        return;
    }
    let history = engine::events::stats::get_input_history(log);
    if c.session.bailed_out || history.len() < c.session.words.len() {
        let mut history_length = history.len();
        let last_len = history_length.checked_sub(1).and_then(|i| history.get(i)).map(|w| w.encode_utf16().count()).unwrap_or(0);
        let display_len = history_length
            .checked_sub(1)
            .and_then(|i| c.session.words.get(i))
            .map(|w| w.display.encode_utf16().count())
            .unwrap_or(0);
        if last_len < display_len {
            history_length = history_length.saturating_sub(1);
        }
        let progress = saved_text_progress(&name) + history_length;
        saved_text_set_progress(&name, progress);
        c.ui.notify("Long custom text progress saved".into());
        let words: Vec<String> = saved_text_words(&name, true).into_iter().skip(progress).collect();
        set_custom_text_words(c, words);
    } else {
        saved_text_set_progress(&name, 0);
        let words = saved_text_words(&name, true);
        set_custom_text_words(c, words);
        c.ui.notify("Long custom text completed".into());
    }
}

/// SavedTextsModal `handleDownload`.
pub fn download_text(filename: &str, text: &str) -> bool {
    let parts = js_sys::Array::of1(&wasm_bindgen::JsValue::from_str(text));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type("text/plain");
    web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts)
        .ok()
        .is_some_and(|b| crate::screenshot::download(&b, filename).is_ok())
}

/// The language's word list (for the words filter).
pub async fn language_words(language: &str) -> Option<Vec<String>> {
    let text = fetch_text(&format!("languages/{language}.json")).await.ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(v.get("words")?.as_array()?.iter().filter_map(|w| w.as_str().map(str::to_string)).collect())
}

/// The layout file (for the words filter presets).
pub async fn layout_rows(layout: &str) -> Option<[Vec<String>; 3]> {
    let text = fetch_text(&format!("layouts/{layout}.json")).await.ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let keys = v.get("keys")?;
    let row = |r: &str| -> Vec<String> {
        keys.get(r)
            .and_then(|a| a.as_array())
            .map(|a| a.iter().filter_map(|k| k.get(0).and_then(|v| v.as_str()).or_else(|| k.as_str()).map(str::to_string)).collect())
            .unwrap_or_default()
    };
    Some([row("row2"), row("row3"), row("row4")])
}

/// `getTotalInlineMargin`: an element's left and right margins (`parseInt`).
fn total_inline_margin(el: &HtmlElement) -> f64 {
    let Some(style) = window().get_computed_style(el).ok().flatten() else { return 0.0 };
    let px = |prop: &str| style.get_property_value(prop).ok().and_then(|v| v.trim_end_matches("px").parse::<f64>().ok()).unwrap_or(0.0).trunc();
    px("margin-right") + px("margin-left")
}

#[cfg(test)]
mod route_tests {
    use super::*;

    const PAGES: [Page; 10] = [
        Page::Settings,
        Page::About,
        Page::Login,
        Page::Account,
        Page::Leaderboards,
        Page::AccountSettings,
        Page::Friends,
        Page::Profile,
        Page::Test,
        Page::Result,
    ];

    #[test]
    fn every_page_path_routes_back_to_it() {
        for page in PAGES {
            let back = route(page_path(page));
            match page {
                Page::Test | Page::Result => assert_eq!(back, None, "{page:?}"),
                page => assert_eq!(back, Some(page), "{page:?}"),
            }
        }
    }

    #[test]
    fn profile_paths() {
        assert_eq!(route("/profile"), Some(Page::Profile));
        assert_eq!(route("/profile/miodec"), Some(Page::Profile));
        assert_eq!(route("/profiles"), None);
    }

    #[test]
    fn unknown_paths_are_the_test() {
        for p in ["/", "", "/nope", "/settings/", "/Settings"] {
            assert_eq!(route(p), None, "{p}");
        }
    }

    #[test]
    fn titles_match_upstream() {
        assert_eq!(page_title(Page::Test), "Monkeytype | A minimalistic, customizable typing test");
        assert_eq!(page_title(Page::AccountSettings), "AccountSettings | Monkeytype");
        assert_eq!(page_title(Page::ProfileSearch), "Profile | Monkeytype");
    }
}
