//! Port of `controllers/challenge-controller.ts`, the challenge list of
//! `packages/challenges` (as `challenges.json`), `lists/load-challenge.ts` and
//! the `?challenge=` url action. Challenge results aren't sent to the server
//! (upstream's only use for them is handing out Discord roles).

use std::sync::LazyLock;

use leptos::prelude::*;
use serde_json::{json, Value};

use crate::view_model::Ui;

static CHALLENGES: LazyLock<Vec<Value>> =
    LazyLock::new(|| serde_json::from_str(include_str!("challenges.json")).unwrap_or_default());

thread_local! {
    /// `getLoadedChallenge()`.
    static LOADED: std::cell::Cell<Option<RwSignal<Option<usize>>>> = const { std::cell::Cell::new(None) };
    /// `challengeLoading`.
    static LOADING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn loaded_signal() -> Option<RwSignal<Option<usize>>> {
    LOADED.with(|l| l.get())
}

/// The loaded challenge's display name (`TestModesNotice`'s challenge notice).
pub fn loaded_display() -> Option<String> {
    let i = loaded_signal()?.get()?;
    CHALLENGES.get(i)?["display"].as_str().map(String::from)
}

/// `(name, display)` of each challenge with settings (`getChallenges()`).
pub fn names() -> Vec<(String, String)> {
    CHALLENGES
        .iter()
        .filter(|c| c["settings"].is_object())
        .map(|c| (c["name"].as_str().unwrap_or_default().to_string(), c["display"].as_str().unwrap_or_default().to_string()))
        .collect()
}

/// Set up the state and `clearActive` when the settings a challenge sets change.
pub fn init(ui: Ui) {
    let loaded = RwSignal::new(None);
    LOADED.with(|l| l.set(Some(loaded)));
    Effect::new(move |prev: Option<Value>| {
        let watched = ui.config.with(|c| {
            json!([
                c.difficulty, c.numbers, c.punctuation, c.mode, c.funbox, c.pace_caret, c.show_all_lines, c.highlight_mode,
                c.time, c.words, c.keymap_mode, c.keymap_layout, c.layout, c.font_family,
            ])
        });
        if prev.is_some_and(|p| p != watched) {
            clear_active(ui);
        }
        watched
    });
}

/// `clearActive()`.
fn clear_active(ui: Ui) {
    let Some(loaded) = loaded_signal() else { return };
    if loaded.get_untracked().is_some() && !LOADING.with(|l| l.get()) && !crate::controller::is_restarting() {
        ui.notify("Challenge cleared".into());
        loaded.set(None);
    }
}

/// `setLoadedChallenge(null)`, from the custom text modal.
pub fn clear() {
    if let Some(l) = loaded_signal() {
        l.set(None);
    }
}

/// `getLoadedChallenge() !== null`.
pub fn is_loaded() -> bool {
    loaded_signal().is_some_and(|l| l.get_untracked().is_some())
}

/// The load challenge command: the test page, `setup(name)`, then a restart.
pub fn load(index: usize) {
    let Some(name) = names().get(index).map(|(n, _)| n.clone()) else { return };
    if crate::controller::current_page() != crate::view_model::Page::Test {
        crate::controller::show_page(crate::view_model::Page::Test);
    }
    leptos::task::spawn_local(async move {
        if setup(&name).await {
            crate::controller::restart(engine::session::RestartOptions { nosave: true, ..Default::default() });
        }
    });
}

/// `?challenge=<name>`, any case: load it, then drop the param. Waits for
/// the user's data (and their saved config) to load first.
pub fn apply_url_action() {
    if let Some(account) = crate::account::get()
        && account.loading.get_untracked()
    {
        let done = StoredValue::new(false);
        Effect::new(move |_| {
            if !account.loading.get() && !done.get_value() {
                done.set_value(true);
                apply_url_action_now();
            }
        });
        return;
    }
    apply_url_action_now();
}

fn apply_url_action_now() {
    let search = window().location().search().unwrap_or_default();
    let Some(raw) = search.trim_start_matches('?').split('&').find_map(|p| p.strip_prefix("challenge=")) else { return };
    let value = String::from(js_sys::decode_uri_component(raw).unwrap_or_else(|_| raw.into())).to_lowercase();
    if let Ok(history) = window().history() {
        let path = window().location().pathname().unwrap_or_else(|_| "/".into());
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&path));
    }
    let Some(name) = CHALLENGES.iter().filter_map(|c| c["name"].as_str()).find(|n| n.to_lowercase() == value).map(String::from) else {
        if let Some(ui) = crate::controller::ui() {
            ui.notify_error(format!("Failed to load challenge: unknown challenge {value}"));
        }
        return;
    };
    leptos::task::spawn_local(async move {
        if setup(&name).await {
            crate::controller::restart(engine::session::RestartOptions { nosave: true, ..Default::default() });
        }
    });
}

/// `setup(challengeName)`: the challenge's settings, without saving them.
async fn setup(name: &str) -> bool {
    let Some(ui) = crate::controller::ui() else { return false };
    LOADING.with(|l| l.set(true));
    crate::controller::apply_setting_nosave("funbox", &json!([]));
    let index = CHALLENGES.iter().position(|c| c["name"] == name);
    let ok = match index.map(|i| &CHALLENGES[i]) {
        Some(challenge) if challenge["settings"].is_object() => match apply(name, &challenge["settings"]).await {
            Ok(()) => {
                let display = challenge["display"].as_str().unwrap_or_default();
                match challenge["settings"]["message"].as_str() {
                    None => ui.notify_success(format!("Challenge '{display}' loaded.")),
                    Some(m) => ui.notify_success(format!("Challenge loaded. {m}")),
                }
                if let Some(l) = loaded_signal() {
                    l.set(index);
                }
                true
            }
            Err(e) => {
                ui.notify_error(format!("Failed to load challenge: {e}"));
                false
            }
        },
        _ => {
            ui.notify("Challenge not found or missing settings".into());
            false
        }
    };
    // the config effects run before the flag drops
    leptos::task::tick().await;
    LOADING.with(|l| l.set(false));
    ok
}

async fn apply(name: &str, settings: &Value) -> Result<(), String> {
    use crate::controller::apply_setting_nosave as set;
    let p = &settings["parameters"];
    match settings["type"].as_str().unwrap_or_default() {
        "customTime" => {
            set("time", &p["time"]);
            set("mode", &json!("time"));
            set("difficulty", &json!("normal"));
            if name == "englishMaster" {
                set("language", &json!("english_10k"));
                set("numbers", &json!(true));
                set("punctuation", &json!(true));
            }
        }
        "customWords" => {
            set("words", &p["words"]);
            set("mode", &json!("words"));
            set("difficulty", &json!("normal"));
        }
        "customText" => {
            let text: Vec<String> = p["text"].as_str().unwrap_or_default().split(' ').map(String::from).collect();
            let mode = serde_json::from_value(p["mode"].clone()).map_err(|e| e.to_string())?;
            let limit_mode = serde_json::from_value(p["limitMode"].clone()).map_err(|e| e.to_string())?;
            let limit = p["limit"].as_u64().unwrap_or(0) as u32;
            let pipe = p["isPipeDelimiter"].as_bool().unwrap_or(false);
            crate::controller::set_custom_text(|ct| {
                ct.set_text(text);
                ct.set_mode(mode);
                ct.limit_value = limit;
                ct.limit_mode = limit_mode;
                ct.pipe_delimiter = pipe;
            });
            set("mode", &json!("custom"));
            set("difficulty", &json!("normal"));
        }
        "script" => {
            let script = p["script"].as_str().unwrap_or_default();
            crate::overlays::loader(true);
            let text = crate::controller::fetch_text(&format!("challenges/{script}")).await;
            crate::overlays::loader(false);
            let text = text?;
            let text = text.trim().replace(['\n', '\r', '\t'], " ");
            let words: Vec<String> = text.split(' ').filter(|w| !w.is_empty()).map(String::from).collect();
            crate::controller::set_custom_text(|ct| {
                ct.set_text(words);
                ct.set_mode(engine::words::data::CustomTextMode::Repeat);
                ct.limit_mode = engine::events::types::CustomTextLimitMode::Word;
                ct.pipe_delimiter = false;
            });
            set("mode", &json!("custom"));
            set("difficulty", &json!("normal"));
            if p["theme"].is_string() {
                crate::controller::apply_setting("theme", &p["theme"]);
            }
            if p["funboxes"].is_array() {
                set("funbox", &p["funboxes"]);
            }
        }
        "accuracy" => {
            set("time", &json!(0));
            set("mode", &json!("time"));
            set("difficulty", &json!("master"));
        }
        "funbox" => {
            set("difficulty", &json!("normal"));
            match p["mode"].as_str() {
                Some("words") => set("words", &p["mode2"]),
                Some("time") => set("time", &p["mode2"]),
                _ => {}
            }
            set("mode", &p["mode"]);
            if p["difficulty"].is_string() {
                set("difficulty", &p["difficulty"]);
            }
            if !crate::controller::try_set_funbox(&[p["funbox"].as_str().unwrap_or_default().to_string()]) {
                return Err("Can't load challenge with current config".into());
            }
        }
        "other" if name == "wingdings" => {
            set("mode", &json!("words"));
            set("words", &json!(10));
            set("difficulty", &json!("master"));
            set("fontFamily", &json!("Wingdings"));
            set("keymapMode", &json!("off"));
        }
        _ => {}
    }
    Ok(())
}

fn exact_or_min(req: &Value, value: f64, round: bool, label: &str, reasons: &mut Vec<String>) {
    let v = if round { value.round() } else { value };
    if let Some(e) = req["exact"].as_f64() {
        if v != e {
            reasons.push(format!("{label} not {}", engine::format::js_number_to_string(e)));
        }
    } else if let Some(m) = req["min"].as_f64()
        && value < m
    {
        reasons.push(format!("{label} below {}", engine::format::js_number_to_string(m)));
    }
}

/// What a challenge's requirements read from a result.
struct Outcome<'a> {
    wpm: f64,
    raw: f64,
    acc: f64,
    con: f64,
    duration: f64,
    /// The AFK share of the test, in percent.
    afk: f64,
    funbox: &'a [String],
}

/// `verifyRequirement` for each requirement: why the result fails them
/// (empty when it passes). `config` is the current config as JSON.
fn fail_reasons(reqs: &serde_json::Map<String, Value>, r: &Outcome, config: &Value) -> Vec<String> {
    let mut reasons = Vec::new();
    let n = engine::format::js_number_to_string;
    for (kind, req) in reqs {
        match kind.as_str() {
            // wpm and its exact value are compared rounded, accuracy as is
            "wpm" => exact_or_min(req, r.wpm, req["exact"].is_number(), "WPM", &mut reasons),
            "acc" => exact_or_min(req, r.acc, false, "Accuracy", &mut reasons),
            "afk" => {
                if let Some(max) = req["max"].as_f64().filter(|m| *m != 0.0)
                    && r.afk.round() > max
                {
                    reasons.push(format!("AFK percentage above {}", n(max)));
                }
            }
            "time" => {
                if let Some(min) = req["min"].as_f64().filter(|m| *m != 0.0)
                    && r.duration.round() < min
                {
                    reasons.push(format!("Test time below {}", n(min)));
                }
            }
            "funbox" => {
                let wanted: Vec<String> = req["exact"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
                let mut a = wanted.clone();
                let mut b = r.funbox.to_vec();
                a.sort();
                b.sort();
                if a != b {
                    for f in &wanted {
                        if !r.funbox.contains(f) {
                            reasons.push(format!("{f} funbox not active"));
                        }
                    }
                    for f in r.funbox {
                        if !wanted.contains(f) {
                            reasons.push(format!("{f} funbox active"));
                        }
                    }
                }
            }
            "raw" => {
                if let Some(e) = req["exact"].as_f64().filter(|e| *e != 0.0)
                    && r.raw.round() != e
                {
                    reasons.push(format!("Raw WPM not {}", n(e)));
                }
            }
            "con" => {
                if let Some(e) = req["exact"].as_f64().filter(|e| *e != 0.0)
                    && r.con.round() != e
                {
                    reasons.push(format!("Consistency not {}", n(e)));
                }
            }
            "config" => {
                for (key, value) in req.as_object().into_iter().flatten() {
                    if &config[key] != value {
                        let shown = match value {
                            Value::String(s) => s.clone(),
                            v => v.to_string(),
                        };
                        reasons.push(format!("{key} not set to {shown}"));
                    }
                }
            }
            _ => {}
        }
    }
    reasons
}

/// `verify(result)`: tell the user whether the loaded challenge passed.
pub fn verify(result: &engine::result::CompletedResult, config: &engine::config::Config) {
    let Some(i) = loaded_signal().and_then(|l| l.get_untracked()) else { return };
    let Some(ui) = crate::controller::ui() else { return };
    let challenge = &CHALLENGES[i];
    let display = challenge["display"].as_str().unwrap_or_default();
    let afk = result.afk_duration as f64 / result.test_duration * 100.0;
    if afk > 10.0 {
        ui.notify("Challenge failed: AFK time is greater than 10%".into());
        return;
    }
    let Some(reqs) = challenge["settings"]["requirements"].as_object() else {
        ui.notify_success(format!("{display} challenge passed!"));
        return;
    };
    let outcome = Outcome {
        wpm: result.wpm,
        raw: result.raw_wpm,
        acc: result.acc,
        con: result.consistency,
        duration: result.test_duration,
        afk,
        funbox: &result.funbox,
    };
    let reasons = fail_reasons(reqs, &outcome, &serde_json::to_value(config).unwrap_or(Value::Null));
    if reasons.is_empty() {
        if challenge["settings"]["autoRole"] == true {
            ui.notify_with("You will receive a role shortly. Please don't post a screenshot in challenge submissions.".into(), 1, None, 5000);
        }
        ui.notify_success(format!("{display} challenge passed!"));
    } else {
        ui.notify(format!("{display} challenge failed: {}", reasons.join(", ")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn outcome(funbox: &[String]) -> Outcome<'_> {
        Outcome { wpm: 100.4, raw: 110.6, acc: 96.5, con: 80.2, duration: 60.2, afk: 2.0, funbox }
    }

    fn reasons(reqs: Value, r: &Outcome) -> Vec<String> {
        fail_reasons(reqs.as_object().unwrap(), r, &json!({"tapeMode": "off", "punctuation": true, "language": "english"}))
    }

    #[test]
    fn every_bundled_challenge_parses() {
        for c in CHALLENGES.iter() {
            assert!(c["name"].is_string() && c["display"].is_string(), "{c}");
            if let Some(reqs) = c["settings"]["requirements"].as_object() {
                for kind in reqs.keys() {
                    assert!(["wpm", "acc", "afk", "time", "funbox", "raw", "con", "config"].contains(&kind.as_str()), "{kind}");
                }
            }
        }
    }

    #[test]
    fn passing_result_has_no_reasons() {
        let r = outcome(&[]);
        assert!(reasons(json!({"wpm": {"min": 100}, "acc": {"min": 96}, "time": {"min": 60}, "afk": {"max": 5}}), &r).is_empty());
    }

    #[test]
    fn wpm_exact_rounds_but_min_does_not() {
        let r = outcome(&[]);
        assert!(reasons(json!({"wpm": {"exact": 100}}), &r).is_empty());
        assert_eq!(reasons(json!({"wpm": {"min": 100.5}}), &r), ["WPM below 100.5"]);
        assert_eq!(reasons(json!({"wpm": {"exact": 101}}), &r), ["WPM not 101"]);
    }

    #[test]
    fn accuracy_exact_is_not_rounded() {
        let r = outcome(&[]);
        assert_eq!(reasons(json!({"acc": {"exact": 97}}), &r), ["Accuracy not 97"]);
        assert_eq!(reasons(json!({"acc": {"min": 97}}), &r), ["Accuracy below 97"]);
    }

    #[test]
    fn time_afk_raw_and_consistency_round() {
        let r = outcome(&[]);
        assert_eq!(reasons(json!({"time": {"min": 61}}), &r), ["Test time below 61"]);
        assert_eq!(reasons(json!({"afk": {"max": 1}}), &r), ["AFK percentage above 1"]);
        assert!(reasons(json!({"raw": {"exact": 111}, "con": {"exact": 80}}), &r).is_empty());
        assert_eq!(reasons(json!({"raw": {"exact": 110}, "con": {"exact": 81}}), &r), ["Raw WPM not 110", "Consistency not 81"]);
    }

    #[test]
    fn funbox_lists_missing_then_extra() {
        let active = ["nospace".to_string(), "mirror".to_string()];
        let r = outcome(&active);
        assert!(reasons(json!({"funbox": {"exact": ["mirror", "nospace"]}}), &r).is_empty());
        assert_eq!(
            reasons(json!({"funbox": {"exact": ["mirror", "read_ahead"]}}), &r),
            ["read_ahead funbox not active", "nospace funbox active"]
        );
    }

    #[test]
    fn config_reasons_print_values_like_javascript() {
        let r = outcome(&[]);
        assert!(reasons(json!({"config": {"tapeMode": "off", "punctuation": true}}), &r).is_empty());
        assert_eq!(
            reasons(json!({"config": {"language": "english_10k", "numbers": true}}), &r),
            ["language not set to english_10k", "numbers not set to true"]
        );
    }
}
