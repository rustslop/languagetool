use std::sync::LazyLock;

use og_core::{AnalyzedTokenReadings, RuleMatch};
use regex::Regex;

use super::token_scan::full_match;

static P_WHITESPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t\n\x0B\f\r]+").unwrap());

pub fn accept_rule_match(
    rm: &RuleMatch,
    postags_list: &str,
    tag: &dyn Fn(&str) -> Vec<AnalyzedTokenReadings>,
) -> Option<RuleMatch> {
    if postags_list.is_empty() {
        return Some(rm.clone());
    }
    let mut patterns: Vec<&str> = postags_list.split(',').collect();
    while patterns.last().is_some_and(|p| p.is_empty()) {
        patterns.pop();
    }
    let kept: Vec<_> = rm
        .replacements()
        .iter()
        .filter(|replacement| {
            let words: Vec<&str> = P_WHITESPACE.split(replacement.value()).collect();
            if words.len() != patterns.len() || patterns.is_empty() {
                return false;
            }
            words.iter().zip(&patterns).all(|(word, pattern)| {
                tag(word).iter().any(|atr| {
                    atr.readings()
                        .iter()
                        .flat_map(|reading| reading.pos_tags().iter())
                        .any(|t| full_match(pattern, t))
                })
            })
        })
        .cloned()
        .collect();
    if kept.is_empty() {
        return None;
    }
    let mut out = rm.clone();
    out.set_replacements(kept);
    Some(out)
}
