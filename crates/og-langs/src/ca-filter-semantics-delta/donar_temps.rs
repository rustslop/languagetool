use og_core::{AnalyzedTokenReadings, RuleMatch, SuggestedReplacement};

use super::token_scan::{preserve_case, reading_with_full_tag_match, substring, whitespace_before};

pub fn accept_rule_match(
    rm: &RuleMatch,
    tokens: &[&AnalyzedTokenReadings],
    synth_plain: &dyn Fn(&str, &str) -> Vec<String>,
) -> Option<RuleMatch> {
    let mut pos_word = 0usize;
    while pos_word < tokens.len()
        && (tokens[pos_word].token().start() < rm.offset() || tokens[pos_word].is_sentence_start())
    {
        pos_word += 1;
    }
    let pronom_atr = tokens.get(pos_word)?;
    let (_, pronom_postag) = reading_with_full_tag_match(pronom_atr, "P.*")?;
    if pronom_postag.chars().count() < 5 {
        return None;
    }
    let gender_number = format!(
        "{}{}",
        substring(pronom_postag, 2, 3),
        substring(pronom_postag, 4, 5)
    );
    let index_first_verb = pos_word + 1;
    let mut index_main_verb = index_first_verb;
    while index_main_verb < tokens.len() && !tokens[index_main_verb].has_lemma("donar") {
        index_main_verb += 1;
    }
    if index_main_verb >= tokens.len() {
        return None;
    }
    let (_, verb_postag) = reading_with_full_tag_match(tokens[index_main_verb], "V.*")?;
    if verb_postag.chars().count() < 8 {
        return None;
    }

    let mut replacements: Vec<String> = Vec::new();
    let synth_forms = synth_plain("haver", &format!("VA{}", substring(verb_postag, 2, 8)));
    let mut suggestion1 = String::new();
    if let Some(first) = synth_forms.first() {
        suggestion1.push_str("hi");
        let mut index = index_first_verb;
        while index < index_main_verb {
            if whitespace_before(tokens, index) || suggestion1.len() == 2 {
                suggestion1.push(' ');
            }
            suggestion1.push_str(tokens[index].token().token());
            index += 1;
        }
        suggestion1.push_str(&format!(" {first} temps"));
    }
    let sugg1 = preserve_case(
        &suggestion1.replace("de haver", "d'haver"),
        tokens[pos_word].token().token(),
    );
    if !sugg1.is_empty() {
        replacements.push(sugg1);
    }

    let mut suggestion2 = String::new();
    if index_first_verb == index_main_verb {
        let pattern = format!(
            "{}{}{}",
            substring(verb_postag, 0, 4),
            gender_number,
            substring(verb_postag, 6, 8)
        );
        if let Some(first) = synth_plain("tenir", &pattern).first() {
            suggestion2.push_str(&format!("{first} temps"));
        }
    } else {
        let first_reading = tokens[index_first_verb].readings().first()?;
        let first_tag = first_reading
            .pos_tags()
            .first()
            .map(String::as_str)
            .unwrap_or("");
        if first_tag.chars().count() >= 8 {
            let pattern = format!(
                "{}{}{}",
                substring(first_tag, 0, 4),
                gender_number,
                substring(first_tag, 6, 8)
            );
            let lemma = first_reading.lemma().unwrap_or("");
            if let Some(first) = synth_plain(lemma, &pattern).first() {
                suggestion2.push_str(first);
                let mut index = index_first_verb + 1;
                while index < index_main_verb {
                    if whitespace_before(tokens, index) {
                        suggestion2.push(' ');
                    }
                    suggestion2.push_str(tokens[index].token().token());
                    index += 1;
                }
                let main_tag = tokens[index_main_verb]
                    .readings()
                    .first()
                    .and_then(|reading| reading.pos_tags().first())
                    .map(String::as_str)
                    .unwrap_or("");
                if let Some(form) = synth_plain("tenir", main_tag).first() {
                    suggestion2.push_str(&format!(" {form} temps"));
                } else {
                    suggestion2.clear();
                }
            }
        }
    }
    let sugg2 = preserve_case(&suggestion2, tokens[pos_word].token().token());
    if !sugg2.is_empty() {
        replacements.push(sugg2);
    }
    if replacements.is_empty() {
        return None;
    }
    let start = tokens[pos_word].token().start();
    let end_index = (index_main_verb + 1).min(tokens.len() - 1);
    let end = tokens[end_index].token().end();
    let mut out = rm.clone();
    out.set_offset_length(start, end - start);
    out.set_replacements(
        replacements
            .into_iter()
            .map(SuggestedReplacement::new)
            .collect(),
    );
    Some(out)
}
