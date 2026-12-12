use og_core::{AnalyzedTokenReadings, RuleMatch, SuggestedReplacement};

use super::ca_adapt::adapt_suggestion_ca;
use super::pronoms_davant::transform_davant;
use super::token_scan::{preserve_case, reading_with_full_tag_match, substring};
use super::verb_synthesizer::VerbSynthesizer;

pub fn accept_rule_match(
    rm: &RuleMatch,
    tokens: &[&AnalyzedTokenReadings],
    synth_regexp: &dyn Fn(&str, &str) -> Vec<String>,
) -> Option<RuleMatch> {
    let mut init_pos = 0usize;
    while init_pos < tokens.len()
        && (tokens[init_pos].token().start() < rm.offset() || tokens[init_pos].is_sentence_start())
    {
        init_pos += 1;
    }
    let verb_synthesizer = VerbSynthesizer::new(tokens, init_pos as isize);
    if verb_synthesizer.is_undefined() {
        return None;
    }
    let last_verb = verb_synthesizer.last_verb_index();
    if last_verb < 0 || last_verb as usize >= tokens.len() {
        return None;
    }
    if tokens[last_verb as usize].token().end() > rm.offset() + rm.length() {
        return None;
    }
    let first_verb = verb_synthesizer.first_verb_index();
    if first_verb < 0 || first_verb as usize >= tokens.len() {
        return None;
    }
    let init_pos = first_verb as usize;
    let (_, verb_postag) = reading_with_full_tag_match(tokens[init_pos], "V.IP.*")?;
    if verb_postag.chars().count() < 8 {
        return None;
    }
    let infinitive = tokens.get(init_pos + 2)?;
    let lemma = reading_with_full_tag_match(infinitive, "V.N.*")
        .and_then(|(reading, _)| reading.lemma())?
        .to_string();
    let tail = substring(verb_postag, 4, 8);
    let mut synth_forms = synth_regexp(&lemma, &format!("V[MS]IF{tail}"));
    synth_forms.extend(synth_regexp(&lemma, &format!("V[MS]IP{tail}")));
    if synth_forms.is_empty() {
        return None;
    }
    let pronoms_darrere = verb_synthesizer.get_pronouns_str_after();
    let adjust_end = verb_synthesizer.num_pronouns_after();
    let pronoms_davant = verb_synthesizer.get_pronouns_str_before();
    let adjust_start = verb_synthesizer.num_pronouns_before();
    let start_index = (init_pos as isize - adjust_start).max(0) as usize;
    let model = tokens[start_index].token().token().to_string();
    let mut replacements: Vec<String> = rm
        .replacements()
        .iter()
        .map(|r| r.value().to_string())
        .collect();
    for verb in &synth_forms {
        let mut suggestion = String::new();
        if !pronoms_darrere.is_empty() {
            suggestion.push_str(&transform_davant(&pronoms_darrere, verb));
        } else if !pronoms_davant.is_empty() {
            suggestion.push_str(&transform_davant(&pronoms_davant, verb));
        }
        suggestion.push_str(verb);
        replacements.push(preserve_case(&suggestion, &model));
    }
    if replacements.is_empty() {
        return None;
    }
    let adapted: Vec<SuggestedReplacement> = replacements
        .iter()
        .map(|r| SuggestedReplacement::new(adapt_suggestion_ca(r, "")))
        .collect();
    let start = tokens[start_index].token().start();
    let end_index =
        ((init_pos + 2) as isize + adjust_end).clamp(0, tokens.len() as isize - 1) as usize;
    let end = tokens[end_index].token().end();
    let mut out = rm.clone();
    out.set_offset_length(start, end.saturating_sub(start));
    out.set_replacements(adapted);
    Some(out)
}
