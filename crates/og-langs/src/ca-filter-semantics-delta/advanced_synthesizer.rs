use og_core::{AnalyzedTokenReadings, RuleMatch, SuggestedReplacement};

use super::ca_adapt::adapt_suggestion_ca;
use super::noun_to_verb::get_verb_from_noun;
use super::token_scan::{
    composite_postag, get_position_without_sent_start, is_all_uppercase_word, is_capitalized_word,
    select_reading, uppercase_first_char,
};

pub struct AdvancedArgs<'a> {
    pub postag_select: &'a str,
    pub lemma_select: &'a str,
    pub postag_from: &'a str,
    pub lemma_from: &'a str,
    pub new_lemma: &'a str,
    pub postag_replace: Option<&'a str>,
}

pub fn accept_rule_match(
    rm: &RuleMatch,
    pattern_tokens: &[&AnalyzedTokenReadings],
    args: &AdvancedArgs,
    synth: &dyn Fn(&str, &str) -> Vec<String>,
) -> Option<RuleMatch> {
    let postag_select = args.postag_select;
    let lemma_select = args.lemma_select;
    let postag_from = args.postag_from;
    let lemma_from_str = args.lemma_from;
    let new_lemma = args.new_lemma;
    if pattern_tokens.is_empty()
        || postag_select.is_empty()
        || lemma_select.is_empty()
        || postag_from.is_empty()
        || lemma_from_str.is_empty()
    {
        return Some(rm.clone());
    }
    let Some(lemma_from) =
        get_position_without_sent_start(lemma_from_str, pattern_tokens, rm.offset())
    else {
        return Some(rm.clone());
    };
    let Some(postag_from) =
        get_position_without_sent_start(postag_from, pattern_tokens, rm.offset())
    else {
        return Some(rm.clone());
    };
    let (lemma, original_postag) = select_reading(pattern_tokens[lemma_from], lemma_select);
    let desired_postag_raw = select_reading(pattern_tokens[postag_from], postag_select).1;
    let mut desired_lemma = lemma.map(str::to_string);
    if !new_lemma.is_empty() {
        if new_lemma.starts_with('_') {
            desired_lemma = desired_lemma.and_then(|word| get_verb_from_noun(&word));
        } else {
            desired_lemma = Some(new_lemma.to_string());
        }
    }
    let desired_lemma = desired_lemma?;
    let desired_postag = match args.postag_replace {
        Some(replace) => composite_postag(
            lemma_select,
            postag_select,
            original_postag,
            desired_postag_raw,
            replace,
        ),
        None => desired_postag_raw.to_string(),
    };
    let surface = pattern_tokens[lemma_from].token().token();
    let is_word_capitalized = is_capitalized_word(surface);
    let is_word_all_upper = is_all_uppercase_word(surface);
    let replacements = synth(&desired_lemma, &desired_postag);
    if replacements.is_empty() {
        return Some(rm.clone());
    }
    let mut list: Vec<String> = Vec::new();
    let mut suggestion_used = false;
    for r in rm.replacements().iter().map(|r| r.value().to_string()) {
        for nr in &replacements {
            if r.contains("{suggestion}")
                || r.contains("{Suggestion}")
                || r.contains("{SUGGESTION}")
            {
                suggestion_used = true;
            }
            let mut nr = nr.clone();
            if is_word_capitalized {
                nr = uppercase_first_char(&nr);
            }
            if is_word_all_upper {
                nr = nr.to_uppercase();
            }
            let complete = r
                .replace("{suggestion}", &nr)
                .replace("{Suggestion}", &uppercase_first_char(&nr))
                .replace("{SUGGESTION}", &nr.to_uppercase());
            if !list.contains(&complete) {
                list.push(complete);
            }
        }
    }
    if !suggestion_used {
        list.extend(replacements.iter().cloned());
    }
    let adapted: Vec<SuggestedReplacement> = list
        .iter()
        .map(|r| SuggestedReplacement::new(adapt_suggestion_ca(r, "")))
        .collect();
    let mut out = rm.clone();
    out.set_replacements(adapted);
    Some(out)
}
