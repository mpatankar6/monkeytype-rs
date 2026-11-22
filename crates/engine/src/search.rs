//! Port of `utils/search-service.ts` (quote search) with the two npm
//! packages it uses: `stemmer` 2.0.1 (Porter's original algorithm) and
//! `damerau-levenshtein` 1.0.8 (optimal string alignment distance), plus
//! `highlightMatches` and the exact ("quoted") search of `QuoteSearchModal`.

use std::collections::HashMap;

fn is_vowel_char(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u')
}

/// Porter's consonant test: `y` is a vowel after a consonant.
fn is_consonant(w: &[char], i: usize) -> bool {
    match w[i] {
        'a' | 'e' | 'i' | 'o' | 'u' => false,
        'y' => i == 0 || !is_consonant(w, i - 1),
        _ => true,
    }
}

/// The measure m of `[C](VC){m}[V]`.
fn measure(w: &[char]) -> usize {
    let mut m = 0;
    let mut i = 0;
    let n = w.len();
    while i < n && is_consonant(w, i) {
        i += 1;
    }
    loop {
        while i < n && !is_consonant(w, i) {
            i += 1;
        }
        if i >= n {
            return m;
        }
        while i < n && is_consonant(w, i) {
            i += 1;
        }
        m += 1;
        if i >= n {
            return m;
        }
    }
}

fn has_vowel(w: &[char]) -> bool {
    (0..w.len()).any(|i| !is_consonant(w, i))
}

/// `consonantLike`: `^C V [^aeiouwxy]$` (a whole short word such as "hop").
fn is_cvc_word(w: &[char]) -> bool {
    let n = w.len();
    if n < 3 || is_vowel_char(w[0]) {
        return false;
    }
    let mut j = 1;
    while j < n && !is_vowel_char(w[j]) && w[j] != 'y' {
        j += 1;
    }
    j + 2 == n && (is_vowel_char(w[j]) || w[j] == 'y') && !matches!(w[n - 1], 'a' | 'e' | 'i' | 'o' | 'u' | 'w' | 'x' | 'y')
}

fn ends_with(w: &[char], s: &str) -> bool {
    let s: Vec<char> = s.chars().collect();
    w.len() >= s.len() && w[w.len() - s.len()..] == s[..]
}

/// The longest suffix of `list` the word ends with, leaving at least one char.
fn longest_suffix<'a>(w: &[char], list: &[(&'a str, &'a str)]) -> Option<(usize, &'a str)> {
    list.iter()
        .filter(|(s, _)| w.len() > s.chars().count() && ends_with(w, s))
        .max_by_key(|(s, _)| s.chars().count())
        .map(|(s, r)| (w.len() - s.chars().count(), *r))
}

const STEP2: &[(&str, &str)] = &[
    ("ational", "ate"), ("tional", "tion"), ("enci", "ence"), ("anci", "ance"), ("izer", "ize"),
    ("bli", "ble"), ("alli", "al"), ("entli", "ent"), ("eli", "e"), ("ousli", "ous"),
    ("ization", "ize"), ("ation", "ate"), ("ator", "ate"), ("alism", "al"), ("iveness", "ive"),
    ("fulness", "ful"), ("ousness", "ous"), ("aliti", "al"), ("iviti", "ive"), ("biliti", "ble"),
    ("logi", "log"),
];
const STEP3: &[(&str, &str)] = &[
    ("icate", "ic"), ("ative", ""), ("alize", "al"), ("iciti", "ic"), ("ical", "ic"), ("ful", ""), ("ness", ""),
];
const STEP4: &[(&str, &str)] = &[
    ("al", ""), ("ance", ""), ("ence", ""), ("er", ""), ("ic", ""), ("able", ""), ("ible", ""), ("ant", ""),
    ("ement", ""), ("ment", ""), ("ent", ""), ("ou", ""), ("ism", ""), ("ate", ""), ("iti", ""), ("ous", ""),
    ("ive", ""), ("ize", ""),
];

/// `stemmer(value)` from the `stemmer` package.
pub fn stem(value: &str) -> String {
    let lower = value.to_lowercase();
    let mut w: Vec<char> = lower.chars().collect();
    if w.len() < 3 {
        return lower;
    }
    let first_y = w[0] == 'y';
    if first_y {
        w[0] = 'Y';
    }

    // step 1a
    if w.len() > 4 && ends_with(&w, "sses") || w.len() > 3 && ends_with(&w, "ies") {
        w.truncate(w.len() - 2);
    } else if w.len() >= 3 && w[w.len() - 1] == 's' && w[w.len() - 2] != 's' {
        w.pop();
    }

    // step 1b
    if w.len() > 3 && ends_with(&w, "eed") {
        if measure(&w[..w.len() - 3]) > 0 {
            w.pop();
        }
    } else {
        let cut = if w.len() > 2 && ends_with(&w, "ed") {
            Some(w.len() - 2)
        } else if w.len() > 3 && ends_with(&w, "ing") {
            Some(w.len() - 3)
        } else {
            None
        };
        if let Some(cut) = cut
            && has_vowel(&w[..cut])
        {
            w.truncate(cut);
            let n = w.len();
            if ends_with(&w, "at") || ends_with(&w, "bl") || ends_with(&w, "iz") {
                w.push('e');
            } else if n >= 2 && w[n - 1] == w[n - 2] && !matches!(w[n - 1], 'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'l' | 's' | 'z') {
                w.pop();
            } else if is_cvc_word(&w) {
                w.push('e');
            }
        }
    }

    // step 1c: (*v*) y -> i
    let n = w.len();
    if n >= 2 && w[n - 1] == 'y' && has_vowel(&w[..n - 1]) {
        w[n - 1] = 'i';
    }

    // steps 2 and 3
    for list in [STEP2, STEP3] {
        if let Some((cut, rep)) = longest_suffix(&w, list)
            && measure(&w[..cut]) > 0
        {
            w.truncate(cut);
            w.extend(rep.chars());
        }
    }

    // step 4
    if let Some((cut, _)) = longest_suffix(&w, STEP4) {
        if measure(&w[..cut]) > 1 {
            w.truncate(cut);
        } else {
            step4_ion(&mut w);
        }
    } else {
        step4_ion(&mut w);
    }

    // step 5
    let n = w.len();
    if n > 1 && w[n - 1] == 'e' {
        let stem = &w[..n - 1];
        let m = measure(stem);
        if m > 1 || (m == 1 && !is_cvc_word(stem)) {
            w.pop();
        }
    }
    if ends_with(&w, "ll") && measure(&w) > 1 {
        w.pop();
    }

    if first_y {
        w[0] = 'y';
    }
    w.into_iter().collect()
}

/// `/^(.+?(s|t))(ion)$/` with m > 1 on the part before "ion".
fn step4_ion(w: &mut Vec<char>) {
    let n = w.len();
    if n >= 5 && ends_with(w, "ion") && matches!(w[n - 4], 's' | 't') && measure(&w[..n - 3]) > 1 {
        w.truncate(n - 3);
    }
}

/// `damerau-levenshtein`'s `similarity` (1 - steps / longest length), on
/// UTF-16 code units like the JS package.
pub fn similarity(a: &str, b: &str) -> f64 {
    let a: Vec<u16> = a.encode_utf16().collect();
    let b: Vec<u16> = b.encode_utf16().collect();
    let (n, m) = (a.len(), b.len());
    let longest = n.max(m);
    let steps = if n == 0 {
        m
    } else if m == 0 {
        n
    } else {
        let mut d = vec![vec![0usize; m + 1]; n + 1];
        for (i, row) in d.iter_mut().enumerate() {
            row[0] = i;
        }
        for j in 0..=m {
            d[0][j] = j;
        }
        for i in 1..=n {
            for j in 1..=m {
                let cost = usize::from(a[i - 1] != b[j - 1]);
                let mut v = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    v = v.min(d[i - 2][j - 2] + cost);
                }
                d[i][j] = v;
            }
        }
        d[n][m]
    };
    if longest == 0 { 1.0 } else { 1.0 - steps as f64 / longest as f64 }
}

/// `tokenize`: runs of chars outside `\][.,"/#!?$%^&*;:{}=-_`~()` and whitespace.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        let sep = c.is_whitespace() || "\\][.,\"/#!?$%^&*;:{}=-_`~()".contains(c);
        if sep {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// A JS array index key, which `Object.keys` lists first, in numeric order.
fn array_index(key: &str) -> Option<u32> {
    if key == "0" {
        return Some(0);
    }
    if key.is_empty() || key.starts_with('0') || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse::<u64>().ok().filter(|v| *v < u32::MAX as u64).map(|v| v as u32)
}

struct Doc {
    max_tf: u32,
    tf: HashMap<String, u32>,
}

/// `buildSearchService(documents, getSearchableText)`.
pub struct SearchService {
    docs: Vec<Doc>,
    /// The documents' own ids (`quote.id`), for the `ids` filter.
    doc_ids: Vec<i64>,
    /// `reverseIndex`: token -> documents, in insertion order.
    reverse: HashMap<String, Vec<usize>>,
    /// `Object.keys(reverseIndex)`.
    token_set: Vec<String>,
    /// `normalizedTokenToOriginal`, insertion ordered.
    originals: HashMap<String, Vec<String>>,
}

/// `SearchResult`: document indexes, best first, and the matched tokens.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchResult {
    pub results: Vec<usize>,
    pub matched_terms: Vec<String>,
}

const FUZZY: f64 = 0.2;
const SCORE_SIMILAR: f64 = 0.5;
const SCORE_EXACT: f64 = 1.0;
const ALPHA: f64 = 0.4;

impl SearchService {
    pub fn new(texts: &[String], ids: &[i64]) -> Self {
        let mut reverse: HashMap<String, Vec<usize>> = HashMap::new();
        let mut originals: HashMap<String, Vec<String>> = HashMap::new();
        let mut insertion: Vec<String> = Vec::new();
        let mut docs = Vec::with_capacity(texts.len());
        for (index, text) in texts.iter().enumerate() {
            let mut doc = Doc { max_tf: 0, tf: HashMap::new() };
            for token in tokenize(text) {
                let stemmed = stem(&token);
                let o = originals.entry(stemmed.clone()).or_default();
                if !o.contains(&token) {
                    o.push(token.clone());
                }
                let r = reverse.entry(stemmed.clone()).or_insert_with(|| {
                    insertion.push(stemmed.clone());
                    Vec::new()
                });
                if r.last() != Some(&index) {
                    r.push(index);
                }
                let tf = doc.tf.entry(stemmed).or_insert(0);
                *tf += 1;
                doc.max_tf = doc.max_tf.max(*tf);
            }
            docs.push(doc);
        }
        let mut numeric: Vec<(u32, String)> = insertion.iter().filter_map(|k| array_index(k).map(|v| (v, k.clone()))).collect();
        numeric.sort();
        let token_set = numeric
            .into_iter()
            .map(|(_, k)| k)
            .chain(insertion.into_iter().filter(|k| array_index(k).is_none()))
            .collect();
        Self { docs, doc_ids: ids.to_vec(), reverse, token_set, originals }
    }

    /// `query(searchQuery, ids)`.
    pub fn query(&self, search: &str, ids: &[i64]) -> SearchResult {
        let mut query_tokens: Vec<String> = Vec::new();
        for t in tokenize(search) {
            let s = stem(&t);
            if !query_tokens.contains(&s) {
                query_tokens.push(s);
            }
        }
        if query_tokens.is_empty() {
            return SearchResult { results: Vec::new(), matched_terms: Vec::new() };
        }
        let mut order: Vec<usize> = Vec::new();
        let mut scores: HashMap<usize, f64> = HashMap::new();
        let mut matched: Vec<String> = Vec::new();
        for search_token in &query_tokens {
            for token in &self.token_set {
                let exact = token == search_token;
                let similar = similarity(search_token, token) >= 1.0 - FUZZY;
                if !(exact || similar) {
                    continue;
                }
                let doc_matches = &self.reverse[token];
                let idf = if doc_matches.is_empty() { 0.0 } else { (self.docs.len() as f64 / doc_matches.len() as f64).log10() };
                for &d in doc_matches {
                    let doc = &self.docs[d];
                    let tf = ALPHA + (1.0 - ALPHA) * (doc.tf[token] as f64 / doc.max_tf as f64);
                    let score = (if exact { SCORE_EXACT } else { 0.0 }) + (if similar { SCORE_SIMILAR } else { 0.0 });
                    if ids.is_empty() || ids.contains(&self.doc_ids[d]) {
                        let entry = scores.entry(d).or_insert_with(|| {
                            order.push(d);
                            0.0
                        });
                        *entry += score * idf * tf;
                    }
                }
                for original in self.originals.get(token).into_iter().flatten() {
                    if !matched.contains(original) {
                        matched.push(original.clone());
                    }
                }
            }
        }
        // stable sort, best score first
        let mut ranked: Vec<(usize, f64)> = order.iter().map(|d| (*d, scores[d])).collect();
        ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        SearchResult { results: ranked.into_iter().map(|(d, _)| d).collect(), matched_terms: matched }
    }
}

/// `Misc.escapeHTML`.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '/' => out.push_str("&#x2F;"),
            '`' => out.push_str("&#x60;"),
            c => out.push(c),
        }
    }
    out
}

/// The quoted parts of a search (`/"(.*?)"/g`) and the text without them.
pub fn split_exact_queries(text: &str) -> (Vec<String>, String) {
    let mut exact = Vec::new();
    let mut rest = String::new();
    let mut chars = text.char_indices().peekable();
    let mut last = 0;
    while let Some((i, c)) = chars.next() {
        if c == '"'
            && let Some(close) = text[i + 1..].find('"')
        {
            rest.push_str(&text[last..i]);
            exact.push(text[i + 1..i + 1 + close].to_string());
            last = i + 2 + close;
            while chars.peek().is_some_and(|(j, _)| *j < last) {
                chars.next();
            }
        }
    }
    rest.push_str(&text[last..]);
    (exact, rest)
}

/// Case-insensitive find of `needle` in `haystack` (the `new RegExp(escaped, "i")`
/// match), returning the matched slice.
fn find_ci<'a>(haystack: &'a str, needle: &str) -> Option<&'a str> {
    if needle.is_empty() {
        return Some("");
    }
    let lower_needle: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    let hay: Vec<(usize, char)> = haystack.char_indices().collect();
    for start in 0..hay.len() {
        let mut k = 0;
        let mut j = start;
        while j < hay.len() && k < lower_needle.len() {
            let lc: Vec<char> = hay[j].1.to_lowercase().collect();
            if lower_needle[k..].starts_with(&lc) {
                k += lc.len();
                j += 1;
            } else {
                break;
            }
        }
        if k == lower_needle.len() {
            let from = hay[start].0;
            let to = hay.get(j).map(|(b, _)| *b).unwrap_or(haystack.len());
            return Some(&haystack[from..to]);
        }
    }
    None
}

/// `exactSearch(quotes, captured)`: indexes of documents (`text + source`)
/// matching every query, and the matched texts.
pub fn exact_search(texts: &[String], queries: &[String]) -> (Vec<usize>, Vec<String>) {
    let mut matches = Vec::new();
    let mut terms: Vec<String> = Vec::new();
    for (i, text) in texts.iter().enumerate() {
        let mut current = Vec::new();
        let mut ok = true;
        for q in queries {
            match find_ci(text, q) {
                Some(m) => current.push(m.to_string()),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            for m in current {
                if !terms.contains(&m) {
                    terms.push(m);
                }
            }
            matches.push(i);
        }
    }
    (matches, terms)
}

/// `highlightMatches(text, matches)`: wrap terms not touching a letter.
pub fn highlight_matches(text: &str, matches: &[String]) -> String {
    let terms: Vec<&String> = matches.iter().filter(|m| !m.is_empty()).collect();
    if terms.is_empty() {
        return text.to_string();
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let (byte, _) = chars[i];
        let prev_letter = i > 0 && chars[i - 1].1.is_alphabetic();
        let mut hit = None;
        if !prev_letter {
            for t in &terms {
                if text[byte..].starts_with(t.as_str()) {
                    let end = byte + t.len();
                    let next_letter = text[end..].chars().next().is_some_and(char::is_alphabetic);
                    if !next_letter {
                        hit = Some(end);
                        break;
                    }
                }
            }
        }
        match hit {
            Some(end) => {
                out.push_str("<span class=\"highlight\">");
                out.push_str(&text[byte..end]);
                out.push_str("</span>");
                while i < chars.len() && chars[i].0 < end {
                    i += 1;
                }
            }
            None => {
                out.push(chars[i].1);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porter_reference_words() {
        for (word, expected) in [
            ("caresses", "caress"), ("ponies", "poni"), ("ties", "ti"), ("caress", "caress"), ("cats", "cat"),
            ("feed", "feed"), ("agreed", "agre"), ("plastered", "plaster"), ("bled", "bled"), ("motoring", "motor"),
            ("sing", "sing"), ("conflated", "conflat"), ("troubled", "troubl"), ("sized", "size"), ("hopping", "hop"),
            ("tanned", "tan"), ("falling", "fall"), ("hissing", "hiss"), ("fizzed", "fizz"), ("failing", "fail"),
            ("filing", "file"), ("happy", "happi"), ("sky", "sky"), ("relational", "relat"), ("conditional", "condit"),
            ("rational", "ration"), ("valenci", "valenc"), ("digitizer", "digit"), ("triplicate", "triplic"),
            ("formative", "form"), ("electrical", "electr"), ("hopeful", "hope"), ("goodness", "good"),
            ("revival", "reviv"), ("allowance", "allow"), ("adjustment", "adjust"), ("adoption", "adopt"),
            ("controll", "control"), ("roll", "roll"), ("generalization", "gener"), ("oscillators", "oscil"),
            ("yelling", "yell"), ("it", "it"),
        ] {
            assert_eq!(stem(word), expected, "{word}");
        }
    }

    #[test]
    fn osa_similarity() {
        assert_eq!(similarity("hello", "hello"), 1.0);
        assert!((similarity("ab", "ba") - 0.5).abs() < 1e-12);
        assert!((similarity("kitten", "sitting") - (1.0 - 3.0 / 7.0)).abs() < 1e-12);
    }

    #[test]
    fn tokenizes_like_upstream() {
        assert_eq!(tokenize("Don't stop, (now)! 42"), vec!["Don't", "stop", "now", "42"]);
    }

    #[test]
    fn searches_and_ranks() {
        let texts = vec!["the quick brown fox 1 Aesop".to_string(), "lazy dogs sleep 2 Anon".to_string(), "a fox and a dog 3 Anon".to_string()];
        let svc = SearchService::new(&texts, &[1, 2, 3]);
        let r = svc.query("fox", &[]);
        assert_eq!(r.results, vec![0, 2]);
        assert_eq!(r.matched_terms, vec!["fox"]);
        let r = svc.query("dogs", &[]);
        assert!(r.results.contains(&1) && r.results.contains(&2));
    }

    #[test]
    fn highlights_whole_words() {
        assert_eq!(highlight_matches("fox foxes fox", &["fox".to_string()]), "<span class=\"highlight\">fox</span> foxes <span class=\"highlight\">fox</span>");
    }

    #[test]
    fn exact_queries() {
        let (exact, rest) = split_exact_queries("hello \"brown fox\" there");
        assert_eq!(exact, vec!["brown fox"]);
        assert_eq!(rest, "hello  there");
        let (m, terms) = exact_search(&["The Brown Fox".to_string(), "nope".to_string()], &exact);
        assert_eq!(m, vec![0]);
        assert_eq!(terms, vec!["Brown Fox"]);
    }
}
