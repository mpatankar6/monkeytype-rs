//! Port of `frontend/src/ts/test/events/stats.ts`: every result statistic,
//! derived from an [`EventLog`].

use std::collections::HashMap;

use super::{helpers::*, types::*};
use crate::{
    hangul,
    js::{math_round, round_to2},
    numbers::calculate_wpm,
    strings::{count_chars, is_space_char, CharCounts},
};

fn timer_data(e: &TestEventNoMs) -> Option<&TimerEventData> {
    e.timer()
}

fn is_step(e: &TestEventNoMs) -> bool {
    matches!(e.timer(), Some(TimerEventData::Step { .. }))
}

fn is_end(e: &TestEventNoMs) -> bool {
    e.is_timer_boundary(TimerBoundary::End)
}

fn adjusts_for_afk(log: &EventLog) -> bool {
    log.context.mode == Mode::Zen || log.context.bailed_out
}

/// `getTimerBoundaryLabels`: chart x-axis labels for the per-second buckets.
pub fn get_timer_boundary_labels(log: &EventLog, show_lag_labels: bool) -> Vec<String> {
    let boundaries = get_timer_boundaries(log);
    let mut catchup_times = Vec::new();
    if show_lag_labels {
        for e in &log.events {
            if let Some(TimerEventData::Step { catchup: true, .. }) = timer_data(e) {
                catchup_times.push(e.test_ms);
            }
        }
    }

    boundaries
        .iter()
        .enumerate()
        .map(|(i, &boundary)| {
            // only the last boundary can be a tail; everything before it is on the grid
            let is_last = i == boundaries.len() - 1;
            let is_tail = is_last && (boundary - (i as f64 + 1.0) * 1000.0).abs() > 100.0;
            if is_tail {
                return format!("{:.2}", round_to2(boundary / 1000.0));
            }
            if show_lag_labels {
                let prev = if i == 0 { 0.0 } else { boundaries[i - 1] };
                if catchup_times.iter().any(|&t| t > prev && t <= boundary) {
                    return "LAG".into();
                }
            }
            (i + 1).to_string()
        })
        .collect()
}

fn has_fractional_tail(log: &EventLog, end_ms: f64) -> bool {
    !is_timed_test(log) && math_round(round_to2(end_ms / 1000.0) % 1.0) >= 0.5
}

/// `getTimerBoundaries`: ideal 1-second grid between start and end.
pub fn get_timer_boundaries(log: &EventLog) -> Vec<f64> {
    let mut end_ms = None;
    let mut tick_count = 0.0;
    for e in &log.events {
        if is_end(e) {
            end_ms = Some(e.test_ms);
            // derive tick count from wall-clock testMs, not Time.get()
            tick_count = (e.test_ms / 1000.0).floor();
        }
    }
    let Some(mut end_ms) = end_ms else { return Vec::new() };

    // zen/bailout: trim trailing afk and cap tickCount to fit the adjusted end
    if adjusts_for_afk(log) {
        let lkte = get_raw_last_keypress_to_end_ms(log);
        if lkte < 7000.0 {
            end_ms -= lkte;
            tick_count = f64::min(tick_count, (end_ms / 1000.0).floor());
        }
    }

    let mut boundaries = Vec::new();
    let mut i = 1.0;
    while i <= tick_count {
        boundaries.push(i * 1000.0);
        i += 1.0;
    }

    // fractional tail for non-timed tests with a .5s+ remainder
    if has_fractional_tail(log, end_ms) {
        boundaries.push(end_ms);
    }
    boundaries
}

/// `getLaggedTimerBoundaries`: when steps actually fired.
pub fn get_lagged_timer_boundaries(log: &EventLog) -> Vec<f64> {
    let mut boundaries = Vec::new();
    let mut end_ms = None;
    for e in &log.events {
        if is_step(e) {
            boundaries.push(e.test_ms);
        } else if is_end(e) {
            end_ms = Some(e.test_ms);
        }
    }

    if let Some(end) = end_ms.as_mut() {
        if adjusts_for_afk(log) {
            let lkte = get_raw_last_keypress_to_end_ms(log);
            if lkte < 7000.0 {
                *end -= lkte;
                while boundaries.last().is_some_and(|&b| b > *end) {
                    boundaries.pop();
                }
            }
        }
    }

    if let Some(end) = end_ms {
        if has_fractional_tail(log, end) {
            boundaries.push(end);
        }
    }
    boundaries
}

/// `isTimedTest`.
pub fn is_timed_test(log: &EventLog) -> bool {
    let c = &log.context;
    c.mode == Mode::Time
        || (c.mode == Mode::Words && c.mode2 == "0")
        || (c.mode == Mode::Custom && c.custom_text_limit_mode == Some(CustomTextLimitMode::Time))
        || (c.mode == Mode::Custom && c.custom_text_limit_value == Some(0))
}

/// `getStartToFirstKeypressMs`.
pub fn get_start_to_first_keypress_ms(log: &EventLog) -> f64 {
    if log.context.mode == Mode::Zen {
        return 0.0;
    }
    let mut first_keypress = None;
    let mut start = None;
    for e in &log.events {
        if first_keypress.is_some() && start.is_some() {
            break;
        }
        if first_keypress.is_none() && e.is_keydown() {
            first_keypress = Some(e.test_ms);
        }
        if start.is_none() && e.is_timer_boundary(TimerBoundary::Start) {
            start = Some(e.test_ms);
        }
    }
    let (Some(first), Some(start)) = (first_keypress, start) else { return 0.0 };
    let calc = first - start;
    if calc < 0.0 { 0.0 } else { round_to2(calc) }
}

/// Raw version used internally to adjust duration in zen/bailout.
fn get_raw_last_keypress_to_end_ms(log: &EventLog) -> f64 {
    let mut last_keypress = None;
    let mut end = None;
    for e in log.events.iter().rev() {
        if last_keypress.is_some() && end.is_some() {
            break;
        }
        if last_keypress.is_none() && e.is_keydown() {
            last_keypress = Some(e.test_ms);
        }
        if end.is_none() && is_end(e) {
            end = Some(e.test_ms);
        }
    }
    let (Some(last), Some(end)) = (last_keypress, end) else { return 0.0 };
    let calc = end - last;
    if calc < 0.0 { 0.0 } else { round_to2(calc) }
}

/// `getLastKeypressToEndMs`.
pub fn get_last_keypress_to_end_ms(log: &EventLog) -> f64 {
    if log.context.mode == Mode::Zen {
        return 0.0;
    }
    get_raw_last_keypress_to_end_ms(log)
}

fn count_per_interval(log: &EventLog, predicate: impl Fn(&TestEventNoMs) -> bool) -> (Vec<u32>, Vec<f64>) {
    let boundaries = get_timer_boundaries(log);
    let mut counts = Vec::with_capacity(boundaries.len());
    let mut idx = 0;
    for &boundary in &boundaries {
        let mut count = 0;
        while let Some(e) = log.events.get(idx) {
            if e.test_ms > boundary {
                break;
            }
            if predicate(e) {
                count += 1;
            }
            idx += 1;
        }
        counts.push(count);
    }
    (counts, boundaries)
}

fn is_insert_text(e: &TestEventNoMs) -> bool {
    e.input().is_some_and(InputEventData::is_insert_text)
}

/// `getKeypressesPerSecond`.
pub fn get_keypresses_per_second(log: &EventLog) -> Vec<u32> {
    count_per_interval(log, is_insert_text).0
}

/// `getBurstHistory`.
pub fn get_burst_history(log: &EventLog) -> Vec<f64> {
    let (counts, boundaries) = count_per_interval(log, is_insert_text);
    let mut prev = 0.0;
    counts
        .iter()
        .zip(&boundaries)
        .map(|(&kps, &boundary)| {
            let interval = (boundary - prev) / 1000.0;
            prev = boundary;
            math_round(calculate_wpm(kps as f64, interval))
        })
        .collect()
}

/// `getTestDurationMs`.
pub fn get_test_duration_ms(log: &EventLog) -> f64 {
    let Some(mut end) = log.events.iter().rev().find(|e| is_end(e)).map(|e| e.test_ms) else {
        return 0.0;
    };
    if adjusts_for_afk(log) {
        let lkte = get_raw_last_keypress_to_end_ms(log);
        if lkte < 7000.0 {
            end -= lkte;
        }
    }
    if log.context.mode != Mode::Custom {
        end = round_to2(end / 1000.0) * 1000.0;
    }
    end
}

/// `getDateBasedTestDurationMs`.
pub fn get_date_based_test_duration_ms(log: &EventLog) -> f64 {
    let mut start = None;
    let mut end = None;
    for e in &log.events {
        if let Some(TimerEventData::Boundary { event, date, .. }) = timer_data(e) {
            match event {
                TimerBoundary::Start if start.is_none() => start = Some(*date),
                TimerBoundary::End if end.is_none() => end = Some(*date),
                _ => {}
            }
        }
    }
    match (start, end) {
        (Some(s), Some(e)) => e - s,
        _ => 0.0,
    }
}

fn get_target_word(log: &EventLog, word_index: usize) -> Option<&str> {
    log.context.target_words.get(word_index).map(String::as_str)
}

/// `computeBurst`. `now` is upstream's `now ?? performance.now()`, resolved by
/// the caller.
fn compute_burst(events: &[&TestEventNoMs], now: f64) -> f64 {
    let input = get_input_from_dom(events.iter().copied().filter(|e| e.input().is_some()).collect::<Vec<_>>());

    let mut input_length = crate::js::js_len(&input) as f64;
    if !input.ends_with(' ') && !input.ends_with('\n') {
        input_length += 1.0; // account for trigger char (space/newline) on word submit
    }

    let mut first: Option<f64> = None;
    let mut last: Option<f64> = None;
    for e in events {
        if let TestEventData::Composition(CompositionTestEventData::Start { .. }) = e.data {
            if first.is_none() {
                first = Some(e.test_ms);
            }
        }
        if let Some(d) = e.input() {
            if let InputOp::Insert {
                input_type: InsertInputType::InsertText | InsertInputType::InsertCompositionText,
                ..
            } = d.op
            {
                if d.char_index == 0 && first.is_none() {
                    first = Some(e.test_ms);
                }
                if first.is_some() {
                    last = Some(e.test_ms);
                }
            }
        }
    }

    let Some(first) = first else { return 0.0 };
    if input.is_empty() {
        return 0.0;
    }
    if last.is_some_and(|l| l < first) {
        last = None;
    }
    let end_time = last.unwrap_or(now);
    let duration_seconds = (end_time - first) / 1000.0;
    if duration_seconds <= 0.0 {
        return f64::INFINITY;
    }
    math_round(calculate_wpm(input_length, duration_seconds))
}

/// `getWordBurst`. `now` stands in for `now ?? performance.now()`.
pub fn get_word_burst(log: &EventLog, word_index: usize, now: f64) -> f64 {
    let events = get_events_for_word(&log.events, word_index);
    compute_burst(&events, now)
}

/// `getWordBurstHistory`. `performance_now` is used only for a word whose
/// typing never produced an insert event (upstream's `performance.now()`).
pub fn get_word_burst_history(log: &EventLog, performance_now: f64) -> Vec<f64> {
    let per_word = get_events_per_word(&log.events, None);
    (0..per_word.len())
        .map(|i| compute_burst(per_word.get(i).unwrap_or(&[]), performance_now))
        .collect()
}

fn count_chars_for_word_index(
    log: &EventLog,
    word_index: usize,
    word_events: &[&TestEventNoMs],
    last_word: bool,
    count_partial: bool,
) -> CharCounts {
    let raw_input = get_input_from_dom(word_events.iter().copied().collect::<Vec<_>>());
    // normalize IME commit spaces (e.g. U+3000) to a plain space
    let mut simulated: String =
        raw_input.chars().map(|c| if is_space_char(c) { ' ' } else { c }).collect();
    if log.context.has_korean {
        simulated = hangul::disassemble(&simulated);
    }

    let mut target = get_target_word(log, word_index).map(String::from).unwrap_or_else(|| simulated.clone());
    if log.context.has_korean {
        target = hangul::disassemble(&target);
    }

    count_chars(&simulated, &target, last_word && count_partial)
}

fn infer_active_word_index(per_word: &EventsPerWord<'_>) -> usize {
    let mut max: Option<usize> = None;
    let mut last_events: Option<&[&TestEventNoMs]> = None;
    for (k, events) in per_word.iter() {
        if !get_input_from_dom(events.iter().copied().collect::<Vec<_>>()).is_empty()
            && max.is_none_or(|m| k > m)
        {
            max = Some(k);
            last_events = Some(events);
        }
    }
    let (Some(max), Some(events)) = (max, last_events) else { return 0 };
    // committed trailing space → cursor advanced to the next word
    if let Some(last) = events.last().and_then(|e| e.input()) {
        if let InputOp::Insert { input_type: InsertInputType::InsertText, data, .. } = &last.op {
            if data == " " {
                return max + 1;
            }
        }
    }
    max
}

/// `getChars`.
pub fn get_chars(log: &EventLog, count_partial_last_word: bool, test_ms: Option<f64>) -> CharCounts {
    let per_word = get_events_per_word(&log.events, test_ms);
    let last_word_index = infer_active_word_index(&per_word);
    let count_partial = is_timed_test(log) || log.context.bailed_out || count_partial_last_word;

    let mut acc = CharCounts::default();
    for (word_index, events) in per_word.iter() {
        let last_word = word_index == last_word_index;
        acc += count_chars_for_word_index(log, word_index, events, last_word, count_partial);
        if last_word {
            break;
        }
    }
    acc
}

/// `getInputHistory`.
pub fn get_input_history(log: &EventLog) -> Vec<String> {
    let per_word = get_events_per_word(&log.events, None);
    let mut history = Vec::new();
    for (word_index, events) in per_word.iter() {
        let Some(last) = events.last() else {
            history.push(String::new());
            continue;
        };
        // A word is abandoned if the regression destination event, which lives
        // in the previous word's bucket, carries clearedNextWord.
        let previous = word_index.checked_sub(1).and_then(|p| per_word.get(p)).unwrap_or(&[]);
        let abandoned = previous.iter().any(|e| {
            e.test_ms > last.test_ms
                && matches!(e.input(), Some(InputEventData { op: InputOp::Delete { cleared_next_word: true, .. }, .. }))
        });
        history.push(if abandoned {
            String::new()
        } else {
            get_input_from_dom(events.iter().copied().collect::<Vec<_>>())
        });
    }
    history
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Accuracy {
    pub correct: u32,
    pub incorrect: u32,
    pub percentage: Option<f64>,
}

/// `getAccuracy`.
pub fn get_accuracy(log: &EventLog, test_ms: Option<f64>) -> Accuracy {
    let (mut correct, mut incorrect) = (0, 0);
    for e in &log.events {
        if test_ms.is_some_and(|t| e.test_ms > t) {
            break;
        }
        match e.input().and_then(InputEventData::correct) {
            Some(true) => correct += 1,
            Some(false) => incorrect += 1,
            None => {}
        }
    }
    let total = correct + incorrect;
    Accuracy {
        correct,
        incorrect,
        percentage: if total == 0 { None } else { Some(correct as f64 / total as f64 * 100.0) },
    }
}

/// `getKeypressSpacing`.
pub fn get_keypress_spacing(log: &EventLog) -> Vec<f64> {
    let mut spacings = Vec::new();
    let mut last: Option<f64> = None;
    for e in &log.events {
        if e.is_keydown() {
            if let Some(l) = last {
                spacings.push(e.test_ms - l);
            }
            // clamp to 0 so a pre-start keydown matches getStartToFirstKeypressMs
            last = Some(f64::max(0.0, e.test_ms));
        }
    }
    spacings
}

/// `getMsSinceLastInputEvent`: gap between the last two input events.
pub fn get_ms_since_last_input_event(log: &EventLog) -> Option<f64> {
    let mut last = None;
    let mut previous = None;
    for e in &log.events {
        if e.input().is_none() {
            continue;
        }
        previous = last;
        last = Some(e.test_ms);
    }
    Some(round_to2(last? - previous?))
}

fn key_code(e: &TestEventNoMs) -> Option<(&str, bool)> {
    match &e.data {
        TestEventData::Keydown(d) => Some((&d.code, true)),
        TestEventData::Keyup(d) => Some((&d.code, false)),
        _ => None,
    }
}

/// `getKeypressOverlap`.
pub fn get_keypress_overlap(log: &EventLog) -> f64 {
    let mut down: HashMap<&str, f64> = HashMap::new();
    let mut overlap = 0.0;
    let mut last_start: Option<f64> = None;
    for e in &log.events {
        match key_code(e) {
            Some((code, true)) => {
                down.insert(code, e.test_ms);
                if last_start.is_none() && down.len() > 1 {
                    last_start = Some(e.test_ms);
                }
            }
            Some((code, false)) => {
                down.remove(code);
                if let Some(start) = last_start {
                    if down.len() == 1 {
                        overlap += e.test_ms - start;
                        last_start = None;
                    }
                }
            }
            None => {}
        }
    }
    round_to2(overlap)
}

/// `getWordIndexesForSecond`.
pub fn get_word_indexes_for_second(log: &EventLog, second: usize) -> Vec<usize> {
    let boundaries = get_timer_boundaries(log);
    let Some(&boundary) = boundaries.get(second) else { return Vec::new() };
    let prev = if second > 0 { boundaries.get(second - 1).copied() } else { None };

    let mut out = Vec::new();
    for e in &log.events {
        if prev.is_some_and(|p| e.test_ms <= p) {
            continue;
        }
        if e.test_ms > boundary {
            break;
        }
        if let Some(w) = e.data.word_index() {
            if !out.contains(&w) {
                out.push(w);
            }
        }
    }
    out
}

/// `getErrorCountHistory`.
pub fn get_error_count_history(log: &EventLog) -> Vec<u32> {
    count_per_interval(log, |e| e.input().is_some_and(|d| d.is_insert_text() && d.correct() == Some(false))).0
}

/// Shared walk behind `getWpmHistory` and `getRawHistory`: for each boundary,
/// sum `score(counts)` over words up to and including the active one.
fn history_by_boundary(log: &EventLog, score: impl Fn(&CharCounts) -> u32) -> Vec<f64> {
    let boundaries = get_timer_boundaries(log);
    if boundaries.is_empty() {
        return Vec::new();
    }

    let mut per_word = EventsPerWord::default();
    let mut if_last: HashMap<usize, u32> = HashMap::new();
    let mut if_not_last: HashMap<usize, u32> = HashMap::new();
    let mut dirty: Vec<usize> = Vec::new();
    let mut history = Vec::with_capacity(boundaries.len());
    let mut idx = 0;

    for &boundary in &boundaries {
        while let Some(e) = log.events.get(idx) {
            if e.test_ms > boundary {
                break;
            }
            if let Some(w) = e.data.word_index() {
                per_word.push(w, e);
                if !dirty.contains(&w) {
                    dirty.push(w);
                }
            }
            idx += 1;
        }

        for w in dirty.drain(..) {
            let Some(events) = per_word.get(w) else { continue };
            if_not_last.insert(w, score(&count_chars_for_word_index(log, w, events, false, true)));
            if_last.insert(w, score(&count_chars_for_word_index(log, w, events, true, true)));
        }

        let last_word_index = infer_active_word_index(&per_word);
        let mut chars = 0;
        for w in per_word.keys() {
            if w == last_word_index {
                chars += if_last.get(&w).copied().unwrap_or(0);
                break;
            }
            chars += if_not_last.get(&w).copied().unwrap_or(0);
        }
        history.push(math_round(calculate_wpm(chars as f64, boundary / 1000.0)));
    }
    history
}

/// `getWpmHistory`.
pub fn get_wpm_history(log: &EventLog) -> Vec<f64> {
    history_by_boundary(log, |c| c.correct_word)
}

/// `getRawHistory`.
pub fn get_raw_history(log: &EventLog) -> Vec<f64> {
    history_by_boundary(log, |c| c.all_correct + c.extra + c.incorrect)
}

/// `getAfkDuration`: number of 1-second buckets with no keydown or input.
pub fn get_afk_duration(log: &EventLog) -> u32 {
    let (counts, _) = count_per_interval(log, |e| e.is_keydown() || e.input().is_some());
    counts.iter().filter(|&&c| c == 0).count() as u32
}

/// `getIncompleteTestSeconds`. The log must contain a timer end event.
pub fn get_incomplete_test_seconds(log: &EventLog) -> f64 {
    let seconds = round_to2(get_test_duration_ms(log) / 1000.0 - get_afk_duration(log) as f64);
    if seconds < 0.0 { 0.0 } else { seconds }
}

/// `getKeypressDurations`.
pub fn get_keypress_durations(log: &EventLog) -> Vec<f64> {
    let mut down: HashMap<&str, (f64, usize)> = HashMap::new();
    let mut durations = Vec::new();
    for e in &log.events {
        match key_code(e) {
            Some((code, true)) => {
                down.insert(code, (e.test_ms, durations.len()));
                durations.push(0.0); // placeholder
            }
            Some((code, false)) => {
                if let Some((t, i)) = down.remove(code) {
                    durations[i] = e.test_ms - t;
                }
            }
            None => {}
        }
    }
    durations
}

/// True for a canonical array-index string, which a JS object orders first.
fn is_array_index_key(k: &str) -> bool {
    if k == "0" {
        return true;
    }
    if k.is_empty() || k.starts_with('0') || !k.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    k.parse::<u64>().is_ok_and(|n| n < u32::MAX as u64)
}

/// `getMissedWords`, as `(word, count)` in JS object key order: array-index
/// keys ascending, then the rest in insertion order.
pub fn get_missed_words(log: &EventLog) -> Vec<(String, u32)> {
    let mut entries: Vec<(String, u32)> = Vec::new();
    for e in &log.events {
        let Some(d) = e.input() else { continue };
        if !(d.is_insert_text() && d.correct() == Some(false)) {
            continue;
        }
        let Some(word) = log.context.target_words.get(d.word_index) else { continue };
        // strip exactly one trailing separator (space/newline)
        let bare = word.strip_suffix([' ', '\n']).unwrap_or(word);
        match entries.iter_mut().find(|(w, _)| w == bare) {
            Some(entry) => entry.1 += 1,
            None => entries.push((bare.to_string(), 1)),
        }
    }
    let (mut index_keys, rest): (Vec<_>, Vec<_>) = entries.into_iter().partition(|(k, _)| is_array_index_key(k));
    index_keys.sort_by_key(|(k, _)| k.parse::<u64>().unwrap_or(0));
    index_keys.extend(rest);
    index_keys
}

/// `getCorrectedWordsHistory`.
pub fn get_corrected_words_history(log: &EventLog) -> Vec<String> {
    let per_word = get_events_per_word(&log.events, None);
    let mut out = Vec::new();
    for (_, events) in per_word.iter() {
        let mut corrected: Vec<Option<String>> = Vec::new();
        let mut current: Vec<Option<String>> = Vec::new();
        let mut cursor = 0usize;

        let set = |v: &mut Vec<Option<String>>, i: usize, s: String| {
            if v.len() <= i {
                v.resize(i + 1, None);
            }
            v[i] = Some(s);
        };

        for e in events {
            let Some(d) = e.input() else { continue };
            match &d.op {
                InputOp::Insert {
                    input_type: InsertInputType::InsertText | InsertInputType::InsertCompositionText,
                    data,
                    input_stopped,
                    ..
                } => {
                    if *input_stopped {
                        continue;
                    }
                    set(&mut current, cursor, data.clone());
                    cursor += 1;
                }
                InputOp::Delete { input_type: DeleteInputType::DeleteContentBackward, .. } => {
                    if cursor > 0 {
                        cursor -= 1;
                        let c = current.get(cursor).cloned().flatten().unwrap_or_default();
                        set(&mut corrected, cursor, c);
                    }
                }
                InputOp::Delete { input_type: DeleteInputType::DeleteWordBackward, .. } => {
                    while cursor > 0 {
                        cursor -= 1;
                        let c = current.get(cursor).cloned().flatten().unwrap_or_default();
                        set(&mut corrected, cursor, c);
                    }
                }
                _ => {}
            }
        }

        let word: String = (0..current.len())
            .map(|i| {
                corrected
                    .get(i)
                    .cloned()
                    .flatten()
                    .or_else(|| current[i].clone())
                    .unwrap_or_default()
            })
            .collect();
        out.push(word);
    }
    out
}

/// Internals exposed for tests, like upstream's `__testing`.
pub mod testing {
    use super::*;

    pub fn get_target_word(log: &EventLog, word_index: usize) -> Option<&str> {
        super::get_target_word(log, word_index)
    }

    pub fn infer_active_word_index(log: &EventLog) -> usize {
        super::infer_active_word_index(&get_events_per_word(&log.events, None))
    }
}
