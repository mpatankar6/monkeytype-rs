//! `buildSettingsResultsQuery`, `getUserAverage10Once` and
//! `getUserDailyBestOnce` (collections/results.ts): the user's saved results
//! for the current test settings, as the server sends them.

use serde_json::Value;

/// `CurrentSettingsFilter` plus the active tag ids.
#[derive(Debug, Clone, Copy)]
pub struct SettingsFilter<'a> {
    pub mode: &'a str,
    pub mode2: &'a str,
    pub punctuation: bool,
    pub numbers: bool,
    pub language: &'a str,
    pub difficulty: &'a str,
    pub lazy_mode: bool,
    /// With tags active, only results carrying one of them count.
    pub tag_ids: &'a [String],
}

/// A speed and accuracy pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeedAcc {
    pub wpm: f64,
    pub acc: f64,
}

fn str_or<'a>(r: &'a Value, key: &str, fallback: &'a str) -> &'a str {
    r[key].as_str().unwrap_or(fallback)
}

fn flag(r: &Value, key: &str) -> bool {
    r[key].as_bool().unwrap_or(false)
}

fn num(r: &Value, key: &str) -> f64 {
    r[key].as_f64().unwrap_or(0.0)
}

/// Whether a result was typed with these settings (the collection fills in
/// the fields old results lack).
pub fn matches(r: &Value, f: &SettingsFilter) -> bool {
    str_or(r, "mode", "time") == f.mode
        && str_or(r, "mode2", "") == f.mode2
        && flag(r, "punctuation") == f.punctuation
        && flag(r, "numbers") == f.numbers
        && str_or(r, "language", "english") == f.language
        && str_or(r, "difficulty", "normal") == f.difficulty
        && flag(r, "lazyMode") == f.lazy_mode
        && (f.tag_ids.is_empty()
            || r["tags"].as_array().is_some_and(|tags| tags.iter().any(|t| t.as_str().is_some_and(|t| f.tag_ids.iter().any(|id| id == t)))))
}

/// The average speed and accuracy of the 10 newest matching results.
/// `None` when there are none (upstream's "no average").
pub fn average10(results: &[Value], f: &SettingsFilter) -> Option<SpeedAcc> {
    let mut list: Vec<&Value> = results.iter().filter(|r| matches(r, f)).collect();
    list.sort_by(|a, b| num(b, "timestamp").total_cmp(&num(a, "timestamp")));
    list.truncate(10);
    if list.is_empty() {
        return None;
    }
    let n = list.len() as f64;
    Some(SpeedAcc {
        wpm: list.iter().map(|r| num(r, "wpm")).sum::<f64>() / n,
        acc: list.iter().map(|r| num(r, "acc")).sum::<f64>() / n,
    })
}

/// `getLocalPB`: the user's PB for these settings (tags aside), unless one
/// of the active funboxes can't get PBs.
pub fn local_pb<'a, S: AsRef<str>>(personal_bests: &'a Value, f: &SettingsFilter, funbox: &[S]) -> Option<&'a Value> {
    if !crate::funbox::can_get_pb(funbox) {
        return None;
    }
    personal_bests[f.mode][f.mode2].as_array()?.iter().find(|pb| {
        flag(pb, "punctuation") == f.punctuation
            && flag(pb, "numbers") == f.numbers
            && pb["difficulty"] == f.difficulty
            && pb["language"] == f.language
            && flag(pb, "lazyMode") == f.lazy_mode
    })
}

/// The fastest matching result of the last 24 hours.
pub fn daily_best(results: &[Value], f: &SettingsFilter, now_ms: f64) -> Option<SpeedAcc> {
    results
        .iter()
        .filter(|r| matches(r, f) && num(r, "timestamp") >= now_ms - 24.0 * 60.0 * 60.0 * 1000.0)
        .max_by(|a, b| num(a, "wpm").total_cmp(&num(b, "wpm")))
        .map(|r| SpeedAcc { wpm: num(r, "wpm"), acc: num(r, "acc") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FILTER: SettingsFilter = SettingsFilter {
        mode: "time",
        mode2: "30",
        punctuation: false,
        numbers: false,
        language: "english",
        difficulty: "normal",
        lazy_mode: false,
        tag_ids: &[],
    };

    fn result(wpm: f64, acc: f64, timestamp: f64) -> Value {
        json!({"mode": "time", "mode2": "30", "language": "english", "wpm": wpm, "acc": acc, "timestamp": timestamp})
    }

    #[test]
    fn missing_fields_take_their_defaults() {
        assert!(matches(&result(1.0, 1.0, 0.0), &FILTER));
        let mut r = result(1.0, 1.0, 0.0);
        r["difficulty"] = json!("expert");
        assert!(!matches(&r, &FILTER));
        r["difficulty"] = json!("normal");
        r["punctuation"] = json!(true);
        assert!(!matches(&r, &FILTER));
        assert!(!matches(&json!({"mode": "words", "mode2": "30"}), &FILTER));
    }

    #[test]
    fn active_tags_need_any_match() {
        let tags = vec!["a".to_string(), "b".to_string()];
        let f = SettingsFilter { tag_ids: &tags, ..FILTER };
        let mut r = result(1.0, 1.0, 0.0);
        assert!(!matches(&r, &f));
        r["tags"] = json!(["c", "b"]);
        assert!(matches(&r, &f));
        r["tags"] = json!(["c"]);
        assert!(!matches(&r, &f));
    }

    #[test]
    fn average_of_the_newest_ten() {
        assert_eq!(average10(&[], &FILTER), None);
        // 12 results: the two oldest (wpm 1000) are left out
        let mut results: Vec<Value> = (0..10).map(|i| result(100.0 + i as f64, 90.0, 100.0 + i as f64)).collect();
        results.push(result(1000.0, 0.0, 1.0));
        results.push(result(1000.0, 0.0, 2.0));
        results.push(json!({"mode": "words", "mode2": "30", "wpm": 5000.0, "timestamp": 999.0}));
        assert_eq!(average10(&results, &FILTER), Some(SpeedAcc { wpm: 104.5, acc: 90.0 }));
    }

    #[test]
    fn local_pb_matches_settings_and_funboxes() {
        let pbs = json!({"time": {"30": [
            {"wpm": 90.0, "language": "english", "difficulty": "normal", "punctuation": true},
            {"wpm": 120.0, "language": "english", "difficulty": "normal"},
            {"wpm": 80.0, "language": "english", "difficulty": "normal", "lazyMode": true},
        ]}});
        let none: [&str; 0] = [];
        assert_eq!(local_pb(&pbs, &FILTER, &none).map(|pb| pb["wpm"].clone()), Some(json!(120.0)));
        let lazy = SettingsFilter { lazy_mode: true, ..FILTER };
        assert_eq!(local_pb(&pbs, &lazy, &none).map(|pb| pb["wpm"].clone()), Some(json!(80.0)));
        let words = SettingsFilter { mode: "words", ..FILTER };
        assert_eq!(local_pb(&pbs, &words, &none), None);
        // a funbox that can get pbs keeps it, one that can't hides it
        assert!(local_pb(&pbs, &FILTER, &["tts"]).is_some());
        assert_eq!(local_pb(&pbs, &FILTER, &["nospace"]), None);
        assert_eq!(local_pb(&pbs, &FILTER, &["not a funbox"]), None);
    }

    #[test]
    fn daily_best_is_the_fastest_today() {
        let day = 24.0 * 60.0 * 60.0 * 1000.0;
        let now = 10.0 * day;
        let results = vec![result(150.0, 95.0, now - day - 1.0), result(120.0, 97.0, now - 1000.0), result(110.0, 99.0, now - day)];
        assert_eq!(daily_best(&results, &FILTER, now), Some(SpeedAcc { wpm: 120.0, acc: 97.0 }));
        assert_eq!(daily_best(&results[..1], &FILTER, now), None);
    }
}
