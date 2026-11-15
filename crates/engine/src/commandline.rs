//! Port of `frontend/src/ts/commandline/filter.ts` (`findMatchingCommands`).

/// What the filter needs from a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Searchable {
    pub display: String,
    pub single_list_display_no_icon: Option<String>,
    pub alias: Option<String>,
}

/// `str.replace(/[!"#$%&'()*+,\-./:;<=>?@[\\\]^_`{|}~]/g, "")`.
fn strip_punctuation(s: &str) -> String {
    s.chars().filter(|c| !(c.is_ascii_punctuation())).collect()
}

fn split_words(s: &str) -> Vec<String> {
    s.to_lowercase().split(' ').map(strip_punctuation).collect()
}

/// `findMatchingCommands`: which commands (by index) the search input shows.
pub fn find_matching_commands(
    commands: &[Searchable],
    availability: &[bool],
    input: &str,
    use_single_list_display: bool,
) -> Vec<bool> {
    let no_quick_single = input.strip_prefix('>').unwrap_or(input).to_lowercase();
    let no_quick_single = no_quick_single.trim();
    let input_split: Vec<String> = if no_quick_single.is_empty() {
        Vec::new()
    } else {
        no_quick_single.split(' ').map(strip_punctuation).filter(|s| !s.is_empty()).collect()
    };

    let mut matches: Vec<(i64, i64)> = Vec::with_capacity(commands.len());
    let mut match_counts: Vec<i64> = Vec::new();

    for (index, command) in commands.iter().enumerate() {
        if availability.get(index) != Some(&true) {
            matches.push((-1, -1));
            continue;
        }
        if input_split.is_empty() {
            matches.push((0, 0));
            continue;
        }
        let display = if use_single_list_display {
            command.single_list_display_no_icon.as_deref().filter(|s| !s.is_empty()).unwrap_or(&command.display)
        } else {
            &command.display
        };
        let mut split = split_words(display);
        if let Some(alias) = &command.alias {
            split.extend(split_words(alias));
        }
        let mut matched: Vec<Option<usize>> = vec![None; split.len()];
        let mut strength = 0i64;
        for (input_index, input_word) in input_split.iter().enumerate() {
            for (i, word) in split.iter().enumerate() {
                if word.starts_with(input_word.as_str()) && matched[i].is_none() && !matched.contains(&Some(input_index)) {
                    matched[i] = Some(input_index);
                    strength += input_word.encode_utf16().count() as i64;
                }
            }
        }
        let count = matched.iter().filter(|m| m.is_some()).count() as i64;
        match_counts.push(count);
        matches.push((count, strength));
    }

    let max_strength = matches.iter().map(|m| m.1).max().unwrap_or(i64::MIN);

    let mut min_count = input_split.len() as i64;
    loop {
        if match_counts.iter().any(|&m| m >= min_count) {
            break;
        }
        min_count -= 1;
        if min_count <= 0 {
            break;
        }
    }
    if min_count == 0 {
        min_count = 1;
    }

    matches.iter().map(|&(count, strength)| count >= min_count && strength >= max_strength).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(d: &str) -> Searchable {
        Searchable { display: d.into(), single_list_display_no_icon: None, alias: None }
    }

    #[test]
    fn matches_word_prefixes_and_keeps_the_strongest() {
        let cmds = vec![cmd("Punctuation..."), cmd("Numbers..."), cmd("Theme..."), cmd("Time...")];
        let all = vec![true; 4];
        assert_eq!(find_matching_commands(&cmds, &all, "", false), vec![true; 4]);
        assert_eq!(find_matching_commands(&cmds, &all, "th", false), vec![false, false, true, false]);
        assert_eq!(find_matching_commands(&cmds, &all, "t", false), vec![false, false, true, true]);
        assert_eq!(find_matching_commands(&cmds, &all, ">punc", false), vec![true, false, false, false]);
    }

    #[test]
    fn unavailable_commands_never_match() {
        let cmds = vec![cmd("Theme..."), cmd("Theme...")];
        assert_eq!(find_matching_commands(&cmds, &[true, false], "", false), vec![true, false]);
    }
}
