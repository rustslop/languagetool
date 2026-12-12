use og_core::{AnalyzedTokenReadings, RuleMatch, SuggestedReplacement};

use super::token_scan::{
    is_capitalized_word, is_punctuation_mark, pattern_slice, uppercase_first_char,
    whitespace_before,
};

fn is_not_all_lowercase(s: &str) -> bool {
    s.chars().any(|c| c.is_alphabetic() && !c.is_lowercase())
}

fn normalized_case(atr: &AnalyzedTokenReadings) -> String {
    let mut token_lowercase = atr.token().token().to_lowercase();
    if atr.has_typographic_apostrophe() {
        token_lowercase = token_lowercase.replace('\'', "\u{2019}");
    }
    let token_capitalized = uppercase_first_char(&token_lowercase);
    let mut lemma_is_capitalized = false;
    let mut lemma_is_lowercase = false;
    for reading in atr.readings() {
        if reading.pos_tags().is_empty() || reading.lemma().is_none() {
            return token_capitalized;
        }
        let lemma_first = reading
            .lemma()
            .unwrap_or("")
            .split(' ')
            .next()
            .unwrap_or("");
        lemma_is_capitalized = lemma_is_capitalized || is_capitalized_word(lemma_first);
        lemma_is_lowercase = lemma_is_lowercase || !is_not_all_lowercase(lemma_first);
    }
    if lemma_is_lowercase {
        token_lowercase
    } else if lemma_is_capitalized {
        token_capitalized
    } else {
        atr.token().token().to_string()
    }
}

pub fn accept_rule_match(
    rm: &RuleMatch,
    tokens: &[&AnalyzedTokenReadings],
    matched_positions: &[usize],
) -> Option<RuleMatch> {
    let slice = pattern_slice(tokens, matched_positions);
    if slice.is_empty() {
        return Some(rm.clone());
    }
    let first_index = matched_positions.first().copied().unwrap_or(0);
    let last_index = first_index + slice.len() - 1;
    let from_pos = rm.offset();
    let to_pos = rm.offset() + rm.length();
    let mut first_done = false;
    let mut replacement = String::new();
    let mut original = String::new();
    for (offset_in_slice, atr) in slice.iter().enumerate() {
        let start = atr.token().start();
        let end = atr.token().end();
        if start < from_pos || end > to_pos {
            continue;
        }
        let mut normalized = normalized_case(atr);
        let i = first_index + offset_in_slice;
        if i < last_index && tokens[i + 1].token().token() == "." {
            if normalized.chars().count() == 1 {
                normalized = normalized.to_uppercase();
            } else if normalized == "corp" {
                normalized = "Corp".to_string();
            }
        }
        let token_string = atr.token().token();
        if !first_done && !is_punctuation_mark(token_string) && !token_string.is_empty() {
            first_done = true;
            replacement.push_str(&uppercase_first_char(&normalized));
            original.push_str(token_string);
        } else {
            if whitespace_before(tokens, i) {
                replacement.push(' ');
                original.push(' ');
            }
            replacement.push_str(&normalized);
            original.push_str(token_string);
        }
    }
    if replacement == original {
        return None;
    }
    let mut out = rm.clone();
    out.set_replacements(vec![SuggestedReplacement::new(replacement)]);
    Some(out)
}
