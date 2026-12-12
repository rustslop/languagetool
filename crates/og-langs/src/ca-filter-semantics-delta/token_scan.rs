use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use og_core::{AnalyzedToken, AnalyzedTokenReadings};
use regex::Regex;

static FULL_MATCH_CACHE: LazyLock<Mutex<HashMap<String, Regex>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static PUNCTUATION_MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{P}$").unwrap());

pub fn full_matcher(pattern: &str) -> Option<Regex> {
    let anchored = format!("^(?:{pattern})$");
    let mut guard = FULL_MATCH_CACHE
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    if let Some(re) = guard.get(&anchored) {
        return Some(re.clone());
    }
    let re = Regex::new(&anchored).ok()?;
    guard.insert(anchored, re.clone());
    Some(re)
}

pub fn full_match(pattern: &str, value: &str) -> bool {
    full_matcher(pattern).is_some_and(|re| re.is_match(value))
}

pub fn pattern_slice<'a>(
    tokens: &'a [&'a AnalyzedTokenReadings],
    matched_positions: &[usize],
) -> &'a [&'a AnalyzedTokenReadings] {
    match (matched_positions.first(), matched_positions.last()) {
        (Some(&first), Some(&last)) if first <= last && last < tokens.len() => {
            &tokens[first..=last]
        }
        _ => &[],
    }
}

pub fn get_position(
    from_str: &str,
    pattern_tokens: &[&AnalyzedTokenReadings],
    rm_from: usize,
) -> Option<usize> {
    get_position_inner(from_str, pattern_tokens, rm_from, true)
}

pub fn get_position_without_sent_start(
    from_str: &str,
    pattern_tokens: &[&AnalyzedTokenReadings],
    rm_from: usize,
) -> Option<usize> {
    get_position_inner(from_str, pattern_tokens, rm_from, false)
}

fn get_position_inner(
    from_str: &str,
    pattern_tokens: &[&AnalyzedTokenReadings],
    rm_from: usize,
    skip_sent_start: bool,
) -> Option<usize> {
    let one_based: isize = if from_str.starts_with("marker") {
        let mut i = 0usize;
        while i < pattern_tokens.len()
            && (pattern_tokens[i].token().start() < rm_from
                || (skip_sent_start && pattern_tokens[i].is_sentence_start()))
        {
            i += 1;
        }
        let mut one_based = i as isize + 1;
        if from_str.len() > 6 {
            one_based += from_str.replace("marker", "").parse::<isize>().ok()?;
        }
        one_based
    } else {
        from_str.parse::<isize>().ok()?
    };
    if one_based < 1 || one_based > pattern_tokens.len() as isize {
        return None;
    }
    Some((one_based - 1) as usize)
}

pub fn is_punctuation_mark(s: &str) -> bool {
    s == "'" || PUNCTUATION_MARK.is_match(s)
}

pub fn is_match_at_sentence_start(tokens: &[&AnalyzedTokenReadings], rm_from: usize) -> bool {
    let mut i = 0usize;
    while i < tokens.len() && tokens[i].token().start() < rm_from {
        i += 1;
    }
    while i > 0 && i < tokens.len() && is_punctuation_mark(tokens[i].token().token()) {
        i -= 1;
    }
    i == 0
}

pub fn reading_with_full_tag_match<'a>(
    atr: &'a AnalyzedTokenReadings,
    select: &str,
) -> Option<(&'a AnalyzedToken, &'a str)> {
    let re = full_matcher(select)?;
    atr.readings().iter().find_map(|reading| {
        reading
            .pos_tags()
            .iter()
            .find(|tag| re.is_match(tag.as_str()))
            .map(|tag| (reading, tag.as_str()))
    })
}

pub fn select_reading<'a>(
    atr: &'a AnalyzedTokenReadings,
    select: &str,
) -> (Option<&'a str>, &'a str) {
    const UNKNOWN: &str = "UNKNOWN";
    for reading in atr.readings() {
        if reading.pos_tags().is_empty() && full_match(select, UNKNOWN) {
            return (reading.lemma(), UNKNOWN);
        }
        for tag in reading.pos_tags() {
            if full_match(select, tag) {
                return (reading.lemma(), tag);
            }
        }
    }
    match atr.readings().first() {
        Some(reading) => (
            reading.lemma(),
            reading
                .pos_tags()
                .first()
                .map(String::as_str)
                .unwrap_or(UNKNOWN),
        ),
        None => (None, UNKNOWN),
    }
}

pub fn marker_or_index(
    spec: &str,
    pattern_tokens: &[&AnalyzedTokenReadings],
    rm_from: usize,
) -> Option<usize> {
    get_position(spec, pattern_tokens, rm_from)
}

pub fn composite_postag(
    lemma_select: &str,
    postag_select: &str,
    original_postag: &str,
    desired_postag: &str,
    postag_replace: &str,
) -> String {
    let a = full_matcher(lemma_select).and_then(|re| re.captures(original_postag));
    let b = full_matcher(postag_select).and_then(|re| re.captures(desired_postag));
    let mut result = postag_replace.to_string();
    if let (Some(a), Some(b)) = (a, b) {
        for i in 1..a.len() {
            if let Some(group) = a.get(i) {
                result = result.replace(&format!(r"\a{i}"), group.as_str());
            }
        }
        for i in 1..b.len() {
            if let Some(group) = b.get(i) {
                result = result.replace(&format!(r"\b{i}"), group.as_str());
            }
        }
    }
    result
}

pub fn reading_with_tag_regex<'a>(
    atr: &'a AnalyzedTokenReadings,
    re: &Regex,
) -> Option<&'a AnalyzedToken> {
    reading_and_tag_matching(atr, re).map(|(reading, _)| reading)
}

pub fn reading_and_tag_matching<'a>(
    atr: &'a AnalyzedTokenReadings,
    re: &Regex,
) -> Option<(&'a AnalyzedToken, &'a str)> {
    atr.readings().iter().find_map(|reading| {
        reading
            .pos_tags()
            .iter()
            .find(|tag| re.is_match(tag))
            .map(|tag| (reading, tag.as_str()))
    })
}

pub fn matches_pos_tag_regex(atr: &AnalyzedTokenReadings, re: &Regex) -> bool {
    reading_with_tag_regex(atr, re).is_some()
}

pub fn has_pos_tag_starting_with(atr: &AnalyzedTokenReadings, prefix: &str) -> bool {
    atr.readings()
        .iter()
        .any(|r| r.pos_tags().iter().any(|t| t.starts_with(prefix)))
}

pub fn has_any_partial_pos_tag(atr: &AnalyzedTokenReadings, partials: &[&str]) -> bool {
    atr.readings().iter().any(|r| {
        r.pos_tags()
            .iter()
            .any(|t| partials.iter().any(|p| t.contains(p)))
    })
}

pub fn eq_ignore_case(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

pub fn whitespace_before(tokens: &[&AnalyzedTokenReadings], idx: usize) -> bool {
    idx > 0 && idx < tokens.len() && tokens[idx].token().start() > tokens[idx - 1].token().end()
}

pub fn substring(s: &str, from: usize, to: usize) -> String {
    s.chars().skip(from).take(to.saturating_sub(from)).collect()
}

pub fn uppercase_first_char(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => s.to_string(),
    }
}

pub fn is_capitalized_word(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(char::is_uppercase)
        && chars.all(|c| !c.is_alphabetic() || c.is_lowercase())
}

pub fn is_all_uppercase_word(s: &str) -> bool {
    !s.chars().any(|c| c.is_alphabetic() && c.is_lowercase())
}

pub fn preserve_case(input: &str, model: &str) -> String {
    if model.is_empty() {
        return input.to_string();
    }
    if is_capitalized_word(model) {
        return uppercase_first_char(&input.to_lowercase());
    }
    if is_all_uppercase_word(model) {
        return input.to_uppercase();
    }
    input.to_string()
}

pub fn preserve_case_word_by_word(input: &str, model: &str) -> String {
    let input_words: Vec<&str> = input.split(' ').collect();
    let model_words: Vec<&str> = model.split(' ').collect();
    if input_words.len() != model_words.len() {
        return preserve_case(input, model);
    }
    input_words
        .iter()
        .zip(model_words.iter())
        .map(|(i, m)| preserve_case(i, m))
        .collect::<Vec<_>>()
        .join(" ")
}
