//! Focused tests for `weak-spot.ts` (no upstream spec exists).

use engine::weak_spot::{Score, WeakSpot, INCORRECT_PENALTY, PER_CHAR_COUNT, WORD_SAMPLES};
use engine::words::wordset::Wordset;

#[test]
fn score_is_running_mean_then_ema() {
    let mut s = Score::new();
    s.update(100.0);
    assert_eq!((s.average, s.count), (100.0, 1));
    s.update(200.0);
    assert_eq!((s.average, s.count), (150.0, 2));
    s.update(300.0);
    assert_eq!((s.average, s.count), (200.0, 3));

    // count saturates at PER_CHAR_COUNT; rate stays 1/50
    let mut s = Score::new();
    for _ in 0..PER_CHAR_COUNT + 10 {
        s.update(10.0);
    }
    assert_eq!(s.count, PER_CHAR_COUNT);
    let before = s.average;
    s.update(60.0);
    assert_eq!(s.average, 60.0 * (1.0 / 50.0) + before * (1.0 - 1.0 / 50.0));
}

#[test]
fn update_score_skips_without_spacing_and_penalises_errors() {
    let mut ws = WeakSpot::new();
    ws.update_score("a", true, None);
    assert!(ws.scores().is_empty());

    ws.update_score("a", true, Some(120.0));
    assert_eq!(ws.scores()["a"].average, 120.0);
    ws.update_score("b", false, Some(100.0));
    assert_eq!(ws.scores()["b"].average, 100.0 + INCORRECT_PENALTY);
    ws.update_score("a", false, Some(80.0));
    assert_eq!(ws.scores()["a"].average, (120.0 + 5080.0) / 2.0);
}

#[test]
fn word_score_averages_known_code_points() {
    let mut ws = WeakSpot::new();
    assert_eq!(ws.score("abc"), 0.0);
    ws.update_score("a", true, Some(100.0));
    ws.update_score("b", true, Some(300.0));
    ws.update_score("😀", true, Some(1000.0));
    // unknown chars are ignored, repeats count each time
    assert_eq!(ws.score("abz"), 200.0);
    assert_eq!(ws.score("aab"), (100.0 + 100.0 + 300.0) / 3.0);
    assert_eq!(ws.score("😀a"), 550.0);
    assert_eq!(ws.score(""), 0.0);
}

/// An rng that yields the given values in order, then repeats the last.
fn seq(values: Vec<f64>) -> impl FnMut() -> f64 {
    let mut i = 0;
    move || {
        let v = values[i.min(values.len() - 1)];
        i += 1;
        v
    }
}

#[test]
fn get_word_picks_highest_scoring_sample_first_wins_ties() {
    let wordset = Wordset::new(vec!["aaa".into(), "bbb".into(), "ccc".into(), "abc".into()]);
    let mut ws = WeakSpot::new();
    ws.update_score("a", true, Some(100.0));
    ws.update_score("b", false, Some(100.0)); // 5100
    ws.update_score("c", true, Some(200.0));

    // draws: index floor(r*4)
    // "aaa"(100), then "ccc"(200) repeatedly
    let mut rng = seq(vec![0.0, 0.5]);
    assert_eq!(ws.get_word(&wordset, &mut rng).as_deref(), Some("ccc"));
    // "aaa", "abc"(1800), then "ccc"(200) never beats it
    let mut rng = seq(vec![0.0, 0.75, 0.5]);
    assert_eq!(ws.get_word(&wordset, &mut rng).as_deref(), Some("abc"));
    // samples "aaa", then "bbb" (5100) beats it; later samples all "bbb"
    let mut rng = seq(vec![0.0, 0.3]);
    assert_eq!(ws.get_word(&wordset, &mut rng).as_deref(), Some("bbb"));

    // with no scores, every word ties at 0 → the first sample wins
    let fresh = WeakSpot::new();
    let mut rng = seq(vec![0.8, 0.0]);
    assert_eq!(fresh.get_word(&wordset, &mut rng).as_deref(), Some("abc"));
}

#[test]
fn get_word_draws_exactly_word_samples() {
    let wordset = Wordset::new(vec!["x".into(), "y".into()]);
    let ws = WeakSpot::new();
    let mut calls = 0usize;
    let mut rng = || {
        calls += 1;
        0.0
    };
    ws.get_word(&wordset, &mut rng);
    assert_eq!(calls, WORD_SAMPLES);
}

#[test]
fn get_word_on_empty_wordset_is_none() {
    let ws = WeakSpot::new();
    let mut rng = || 0.0;
    assert_eq!(ws.get_word(&Wordset::new(vec![]), &mut rng), None);
}
