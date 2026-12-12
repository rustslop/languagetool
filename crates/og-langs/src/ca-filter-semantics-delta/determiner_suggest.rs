use std::sync::LazyLock;

use og_core::{AnalyzedTokenReadings, RuleMatch, SuggestedReplacement};
use regex::Regex;

use super::apostophation::get_preposition_and_determiner;
use super::token_scan::{
    get_position, is_match_at_sentence_start, pattern_slice, preserve_case,
    reading_with_full_tag_match, substring, uppercase_first_char,
};

static GN_MS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(N|A.).[MC][SN].*|V.P.*SM.)$").unwrap());
static GN_FS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(N|A.).[FC][SN].*|V.P.*SF.)$").unwrap());
static GN_MP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(N|A.).[MC][PN].*|V.P.*PM.)$").unwrap());
static GN_FP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(N|A.).[FC][PN].*|V.P.*PF.)$").unwrap());

const GENDER_NUMBERS: [&str; 4] = ["MS", "FS", "MP", "FP"];

type TaggedSynth<'a> = &'a dyn Fn(&str, &str) -> Vec<(String, String)>;

pub struct DaArgs<'a> {
    pub lemma_from: &'a str,
    pub lemma_select: &'a str,
    pub preposition_from: &'a str,
    pub synth_all_forms: bool,
}

#[derive(Clone)]
struct PotentialSuggestion {
    form: String,
    tag: String,
    lemma: String,
}

fn gender_number_matches(gender_number: &str, tag: &str) -> bool {
    match gender_number {
        "MS" => GN_MS.is_match(tag),
        "FS" => GN_FS.is_match(tag),
        "MP" => GN_MP.is_match(tag),
        "FP" => GN_FP.is_match(tag),
        _ => false,
    }
}

fn swapped(gender_number: &str) -> String {
    gender_number.chars().rev().collect()
}

fn build_potential_suggestions(
    original: PotentialSuggestion,
    lemma_select: &str,
    synth_all_forms: bool,
    second_gender_number: &str,
    dedup_by_lemma_and_tag_only: bool,
    synth_tagged: TaggedSynth,
) -> Vec<PotentialSuggestion> {
    let original_word = original.form.clone();
    let lemma = original.lemma.clone();
    let mut potentials = vec![original];
    for (tag, form) in synth_tagged(&lemma, lemma_select) {
        if !synth_all_forms && form.to_lowercase() != original_word.to_lowercase() {
            continue;
        }
        let candidate = PotentialSuggestion {
            form: form.clone(),
            tag: tag.clone(),
            lemma: lemma.clone(),
        };
        let already_present = potentials.iter().any(|item| {
            if dedup_by_lemma_and_tag_only {
                item.lemma == candidate.lemma && item.tag == candidate.tag
            } else {
                item.form == candidate.form
                    && item.tag == candidate.tag
                    && item.lemma == candidate.lemma
            }
        });
        if already_present {
            continue;
        }
        let prefer_second = tag.contains(second_gender_number)
            || (second_gender_number.chars().count() == 2
                && tag.contains(&swapped(second_gender_number)));
        if prefer_second {
            potentials.insert(1, candidate);
        } else {
            potentials.push(candidate);
        }
    }
    potentials
}

fn original_potential(
    atr: &AnalyzedTokenReadings,
    lemma_select: &str,
) -> Option<PotentialSuggestion> {
    let (reading, tag) = reading_with_full_tag_match(atr, lemma_select)?;
    Some(PotentialSuggestion {
        form: reading.token().to_string(),
        tag: tag.to_string(),
        lemma: reading.lemma().unwrap_or("").to_string(),
    })
}

pub fn accept_synthesize_with_da(
    rm: &RuleMatch,
    tokens: &[&AnalyzedTokenReadings],
    matched_positions: &[usize],
    args: &DaArgs,
    synth_tagged: TaggedSynth,
) -> Option<RuleMatch> {
    let lemma_from = args.lemma_from;
    let lemma_select = args.lemma_select;
    let preposition_from = args.preposition_from;
    let synth_all_forms = args.synth_all_forms;
    let pattern_tokens = pattern_slice(tokens, matched_positions);
    if pattern_tokens.is_empty() || lemma_from.is_empty() || lemma_select.is_empty() {
        return Some(rm.clone());
    }
    let Some(lemma_from) = get_position(lemma_from, pattern_tokens, rm.offset()) else {
        return Some(rm.clone());
    };
    let mut preposition = String::new();
    if !preposition_from.is_empty() && preposition_from.chars().all(|c| c.is_ascii_digit()) {
        if let Some(index) = get_position(preposition_from, pattern_tokens, rm.offset())
            && let Some(first) = pattern_tokens[index].token().token().chars().next()
        {
            preposition = first.to_lowercase().collect();
        }
    } else if !preposition_from.is_empty()
        && let Some(first) = preposition_from.chars().next()
    {
        preposition = first.to_string();
    }
    let original_word = pattern_tokens[lemma_from].token().token().to_string();
    let Some(original) = original_potential(pattern_tokens[lemma_from], lemma_select) else {
        return Some(rm.clone());
    };
    let mut second_gender_number = String::new();
    if lemma_from >= 2
        && let Some((_, tag)) = reading_with_full_tag_match(pattern_tokens[lemma_from - 1], "D.*")
        && tag.chars().count() >= 5
    {
        second_gender_number = substring(tag, 3, 5);
    }
    let is_sentence_start = is_match_at_sentence_start(tokens, rm.offset());
    let potentials = build_potential_suggestions(
        original,
        lemma_select,
        synth_all_forms,
        &second_gender_number,
        false,
        synth_tagged,
    );
    let mut suggestions: Vec<String> = Vec::new();
    for potential in &potentials {
        for gender_number in GENDER_NUMBERS {
            if !gender_number_matches(gender_number, &potential.tag) {
                continue;
            }
            let determiner =
                get_preposition_and_determiner(&potential.form, gender_number, &preposition)
                    .unwrap_or("");
            let mut suggestion = format!(
                "{}{}",
                determiner,
                preserve_case(&potential.form, &original_word)
            );
            if is_sentence_start {
                suggestion = uppercase_first_char(&suggestion);
            }
            if !suggestions.contains(&suggestion) {
                suggestions.push(suggestion);
            }
        }
    }
    let mut out = rm.clone();
    let mut replacements = out.replacements().to_vec();
    replacements.extend(suggestions.into_iter().map(SuggestedReplacement::new));
    out.set_replacements(replacements);
    Some(out)
}

pub fn accept_synthesize_with_any_determiner(
    rm: &RuleMatch,
    tokens: &[&AnalyzedTokenReadings],
    lemma_select: &str,
    synth_all_forms: bool,
    synth_tagged: TaggedSynth,
    synth_regexp: &dyn Fn(&str, &str) -> Vec<String>,
) -> Option<RuleMatch> {
    if tokens.is_empty() || lemma_select.is_empty() {
        return Some(rm.clone());
    }
    let mut pos_word = 0usize;
    while pos_word < tokens.len()
        && (tokens[pos_word].token().start() < rm.offset() || tokens[pos_word].is_sentence_start())
    {
        pos_word += 1;
    }
    if pos_word >= tokens.len() {
        pos_word = tokens.len() - 1;
    }
    let original_word = tokens[pos_word].token().token().to_string();
    let Some(original) = original_potential(tokens[pos_word], lemma_select) else {
        return Some(rm.clone());
    };
    let mut second_gender_number = String::new();
    let mut determiner_type = String::new();
    let mut determiner_reading: Option<(String, String)> = None;
    let mut between_token: Option<String> = None;
    let mut preposition = String::new();
    let mut first_underlined = pos_word;
    let mut done = false;
    let mut k = 1usize;
    while pos_word > k && !done {
        done = true;
        if determiner_reading.is_none()
            && let Some((reading, tag)) = reading_with_full_tag_match(tokens[pos_word - k], "D.*")
        {
            if tag.chars().count() >= 5 {
                second_gender_number = substring(tag, 3, 5);
                determiner_type = substring(tag, 0, 2);
            }
            done = determiner_type != "DA";
            first_underlined = pos_word - k;
            determiner_reading = Some((reading.lemma().unwrap_or("").to_string(), tag.to_string()));
        }
        if tokens[pos_word - k].has_pos_tag("_QM_OPEN") {
            between_token = Some(tokens[pos_word - k].token().token().to_string());
            done = false;
        }
        let token_text = tokens[pos_word - k].token().token();
        if ["a", "de", "per", "pe"].contains(&token_text) {
            if let Some(first) = token_text.chars().next() {
                preposition = first.to_lowercase().collect();
            }
            first_underlined = pos_word - k;
        }
        k += 1;
    }
    let between_string = between_token.unwrap_or_default();
    let potentials = build_potential_suggestions(
        original,
        lemma_select,
        synth_all_forms,
        &second_gender_number,
        true,
        synth_tagged,
    );
    let first_token_text = tokens[first_underlined].token().token().to_string();
    let mut suggestions: Vec<String> = Vec::new();
    for potential in &potentials {
        for gender_number in GENDER_NUMBERS {
            if !gender_number_matches(gender_number, &potential.tag) {
                continue;
            }
            if determiner_type == "DA" || determiner_type.is_empty() {
                let determiner =
                    get_preposition_and_determiner(&potential.form, gender_number, &preposition)
                        .unwrap_or("");
                let mut suggestion = format!(
                    "{}{}{}",
                    preserve_case(determiner, &first_token_text),
                    between_string,
                    preserve_case(&potential.form, &original_word)
                );
                if first_underlined == 1 {
                    suggestion = uppercase_first_char(&suggestion);
                }
                if !suggestions.contains(&suggestion) {
                    suggestions.push(suggestion);
                }
            } else if let Some((determiner_lemma, _)) = &determiner_reading {
                let pattern = format!(
                    "{}.[C{}]{}.",
                    determiner_type,
                    gender_number.chars().next().unwrap_or_default(),
                    gender_number.chars().nth(1).unwrap_or_default()
                );
                for form in synth_regexp(determiner_lemma, &pattern) {
                    let mut suggestion = format!(
                        "{} {}{}",
                        preserve_case(&form, &first_token_text),
                        between_string,
                        preserve_case(&potential.form, &original_word)
                    );
                    if first_underlined == 1 {
                        suggestion = uppercase_first_char(&suggestion);
                    }
                    if !suggestions.contains(&suggestion) {
                        suggestions.push(suggestion);
                    }
                }
            }
        }
    }
    let start = tokens[first_underlined].token().start();
    let end = rm.offset() + rm.length();
    if end <= start {
        return Some(rm.clone());
    }
    let mut out = rm.clone();
    out.set_offset_length(start, end - start);
    out.set_replacements(
        suggestions
            .into_iter()
            .map(SuggestedReplacement::new)
            .collect(),
    );
    Some(out)
}
