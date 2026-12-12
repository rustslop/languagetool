use std::sync::LazyLock;

use og_core::{AnalyzedTokenReadings, RuleMatch, SuggestedReplacement};
use regex::Regex;

use super::ca_adapt::adapt_suggestion_ca;
use super::pronoms_davant::transform_davant;
use super::token_scan::{
    eq_ignore_case, has_pos_tag_starting_with, preserve_case, reading_with_tag_regex, substring,
    whitespace_before,
};
use super::verb_synthesizer::{P_PRONOM_FEBLE, P_VERB, VerbSynthesizer};
use super::verbs_helper::is_verb_dicendi_before;
use crate::ca::pronoms_febles::{PronounPosition, transform, transform_darrere};

static P_DESPRE_DARRER_ADVERBI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^V.N.*$|^D.*$|^PD.*$").unwrap());

const ADVERBI_FINAL: [&str; 6] = ["bé", "malament", "mal", "millor", "pitjor", "fatal"];
const PRONOMS_PERSONALS: [&str; 8] = [
    "mi",
    "tu",
    "ell",
    "ella",
    "nosaltres",
    "vosaltres",
    "ells",
    "elles",
];
const EXCEPTIONS_QUE: [&str; 6] = ["ja", "ara", "per", "de", "a", "en"];
const DICENDI_LEMMAS_QUE: [&str; 4] = ["alumne", "persona", "estudiant", "professor"];

fn token_text<'a>(tokens: &[&'a AnalyzedTokenReadings], idx: isize) -> Option<&'a str> {
    if idx < 0 || idx as usize >= tokens.len() {
        return None;
    }
    Some(tokens[idx as usize].token().token())
}

fn replace_first_ignore_case(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    let needle_chars: Vec<char> = needle.chars().collect();
    let haystack_chars: Vec<(usize, char)> = haystack.char_indices().collect();
    for start in 0..haystack_chars.len() {
        let mut matches = true;
        for (offset, needle_char) in needle_chars.iter().enumerate() {
            match haystack_chars.get(start + offset) {
                Some((_, haystack_char))
                    if haystack_char.to_lowercase().eq(needle_char.to_lowercase()) =>
                {
                    continue;
                }
                _ => {
                    matches = false;
                    break;
                }
            }
        }
        if matches {
            let byte_start = haystack_chars[start].0;
            let byte_end = haystack_chars
                .get(start + needle_chars.len())
                .map(|(pos, _)| *pos)
                .unwrap_or(haystack.len());
            let mut out = String::with_capacity(haystack.len() + replacement.len());
            out.push_str(&haystack[..byte_start]);
            out.push_str(replacement);
            out.push_str(&haystack[byte_end..]);
            return out;
        }
    }
    haystack.to_string()
}

fn get_adverbs_for(
    tokens: &[&AnalyzedTokenReadings],
    primer_adverbi: isize,
    darrer_adverbi: isize,
    target: &str,
) -> String {
    let mut result = String::new();
    let mut i = primer_adverbi.max(0);
    while i < darrer_adverbi && i >= 0 && (i as usize) < tokens.len() {
        if whitespace_before(tokens, i as usize) {
            result.push(' ');
        }
        result.push_str(tokens[i as usize].token().token());
        i += 1;
    }
    if target == "traça" {
        if eq_ignore_case(&result, " molt") {
            result = " molta".to_string();
        } else if eq_ignore_case(&result, " gens") {
            result = " gens de".to_string();
        } else if eq_ignore_case(&result, " tan") {
            result = " tanta".to_string();
        }
    }
    result
}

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
    let verb_synth = VerbSynthesizer::new(tokens, pos_word as isize);
    if verb_synth.is_undefined() {
        return None;
    }
    let pos_donar = verb_synth.last_verb_index();
    let pos_primer_verb = verb_synth.first_verb_index();
    if pos_donar < 0
        || pos_primer_verb < 0
        || pos_donar as usize >= tokens.len()
        || pos_primer_verb as usize >= tokens.len()
    {
        return None;
    }
    if tokens[pos_donar as usize].token().end() > rm.offset() + rm.length() {
        return None;
    }
    let pos_init_underline = pos_primer_verb - verb_synth.num_pronouns_before();
    let is_pronom_feble_davant = verb_synth.num_pronouns_before() > 0;
    let mut pos_pronom_feble_relevant: isize = -1;
    if verb_synth.num_pronouns_after() == 2 {
        pos_pronom_feble_relevant = pos_donar + 2;
    } else if verb_synth.num_pronouns_before() >= 2 {
        pos_pronom_feble_relevant = pos_primer_verb - (verb_synth.num_pronouns_before() - 1);
    }
    if pos_pronom_feble_relevant < 1 {
        return None;
    }
    let pronom_atr = tokens.get(pos_pronom_feble_relevant as usize)?;
    let pronom_feble_relevant = reading_with_tag_regex(pronom_atr, &P_PRONOM_FEBLE)?;
    let pronom_tag = pronom_feble_relevant
        .pos_tags()
        .first()
        .map(String::as_str)
        .unwrap_or("");
    if pronom_tag.chars().count() < 5 {
        return None;
    }
    let pronom_token = pronom_feble_relevant.token().to_string();

    let mut scan = pos_donar + verb_synth.num_pronouns_after() + 1;
    let primer_adverbi = scan;
    while scan >= 0
        && (scan as usize) < tokens.len()
        && !ADVERBI_FINAL.contains(
            &tokens[scan as usize]
                .token()
                .token()
                .to_lowercase()
                .as_str(),
        )
    {
        scan += 1;
    }
    if scan < 0
        || scan as usize >= tokens.len()
        || !ADVERBI_FINAL.contains(
            &tokens[scan as usize]
                .token()
                .token()
                .to_lowercase()
                .as_str(),
        )
    {
        return None;
    }
    let darrer_adverbi = scan;
    let mut darrer_adverbi_str = tokens[darrer_adverbi as usize].token().token().to_string();
    if eq_ignore_case(&darrer_adverbi_str, "mal") || eq_ignore_case(&darrer_adverbi_str, "fatal") {
        darrer_adverbi_str = "malament".to_string();
    }
    let despres: Option<(String, String)> =
        if darrer_adverbi + 1 >= 0 && ((darrer_adverbi + 1) as usize) < tokens.len() {
            let next = tokens[(darrer_adverbi + 1) as usize];
            reading_with_tag_regex(next, &P_DESPRE_DARRER_ADVERBI).map(|reading| {
                (
                    reading.token().to_string(),
                    reading
                        .pos_tags()
                        .first()
                        .map(String::as_str)
                        .unwrap_or("")
                        .to_string(),
                )
            })
        } else {
            None
        };

    let tok_eq = |idx: isize, word: &str| -> bool {
        token_text(tokens, idx).is_some_and(|text| eq_ignore_case(text, word))
    };
    let is_no = pos_init_underline - 1 > 0
        && (tok_eq(pos_init_underline - 1, "no") || tok_eq(pos_init_underline - 1, "mai"));
    let is_mai_no = is_no && pos_init_underline - 2 > 0 && tok_eq(pos_init_underline - 2, "mai");
    let is_malament0 = eq_ignore_case(&darrer_adverbi_str, "malament")
        || eq_ignore_case(&darrer_adverbi_str, "pitjor");
    let is_no_malament = is_no && is_malament0;
    let is_malament = is_malament0 && !is_no_malament;
    let mut add_tokens_to_left: isize = 0;
    if is_mai_no {
        add_tokens_to_left += 1;
    }
    if is_no {
        add_tokens_to_left += 1;
    }
    let mut a_mi_string = String::new();
    if pos_init_underline - add_tokens_to_left - 2 > 0
        && tok_eq(pos_init_underline - add_tokens_to_left - 2, "a")
        && token_text(tokens, pos_init_underline - add_tokens_to_left - 1)
            .is_some_and(|text| PRONOMS_PERSONALS.contains(&text.to_lowercase().as_str()))
    {
        a_mi_string = format!(
            "{} {} ",
            token_text(tokens, pos_init_underline - add_tokens_to_left - 2).unwrap_or(""),
            token_text(tokens, pos_init_underline - add_tokens_to_left - 1).unwrap_or("")
        );
        add_tokens_to_left += 2;
    }
    let mut is_que = pos_init_underline - add_tokens_to_left - 1 > 0
        && tok_eq(pos_init_underline - add_tokens_to_left - 1, "que")
        && !is_verb_dicendi_before(tokens, pos_init_underline - add_tokens_to_left - 2);
    let mut is_que_accent = pos_init_underline - add_tokens_to_left - 1 > 0
        && tok_eq(pos_init_underline - add_tokens_to_left - 1, "què");
    if pos_init_underline - add_tokens_to_left - 2 > 0
        && token_text(tokens, pos_init_underline - add_tokens_to_left - 2)
            .is_some_and(|text| EXCEPTIONS_QUE.contains(&text.to_lowercase().as_str()))
    {
        is_que_accent = false;
        is_que = false;
    }
    let mut is_el_que = false;
    let mut is_a_qui = false;
    if pos_init_underline - add_tokens_to_left - 1 > 0
        && tok_eq(pos_init_underline - add_tokens_to_left - 1, "qui")
    {
        is_el_que = true;
        if pos_init_underline - add_tokens_to_left - 2 > 0
            && tok_eq(pos_init_underline - add_tokens_to_left - 2, "a")
        {
            is_a_qui = true;
        }
    }
    if is_que
        && pos_init_underline - add_tokens_to_left - 2 > 0
        && (tokens
            .get((pos_init_underline - add_tokens_to_left - 2) as usize)
            .is_some_and(|token| has_pos_tag_starting_with(token, "DA"))
            || tokens
                .get((pos_init_underline - add_tokens_to_left - 2) as usize)
                .is_some_and(|token| {
                    DICENDI_LEMMAS_QUE
                        .iter()
                        .any(|lemma| token.has_lemma(lemma))
                }))
    {
        is_el_que = true;
        is_que = false;
    }
    if is_que {
        add_tokens_to_left += 1;
    }
    if is_que_accent {
        add_tokens_to_left += 1;
    }
    let mut add_string_to_left = String::new();
    let mut j = pos_init_underline - add_tokens_to_left;
    while j < pos_init_underline {
        if let Some(text) = token_text(tokens, j) {
            add_string_to_left.push_str(text);
            add_string_to_left.push(' ');
        }
        j += 1;
    }

    let persona = substring(pronom_tag, 2, 3);
    let nombre = substring(pronom_tag, 4, 5);
    let primer_verb = reading_with_tag_regex(tokens[pos_primer_verb as usize], &P_VERB)?;
    let verb_postag = primer_verb
        .pos_tags()
        .first()
        .map(String::as_str)
        .unwrap_or("");
    if verb_postag.chars().count() < 8 {
        return None;
    }
    let primer_verb_token = primer_verb.token().to_string();
    let new_verb_postag = format!(
        "{}{}{}{}",
        substring(verb_postag, 0, 4),
        persona,
        nombre,
        substring(verb_postag, 6, 8)
    );
    let adapt = |s: &str| adapt_suggestion_ca(s, "");
    let synthesize =
        |lemma: &str, postag: &str| verb_synth.synthesize(lemma, postag, synth_plain, &adapt);

    let model_index = (pos_init_underline - add_tokens_to_left).clamp(0, tokens.len() as isize - 1);
    let model = tokens[model_index as usize].token().token();

    let mut add_tokens_to_right: isize = 0;
    let mut add_string_to_right = String::new();
    let mut replacements: Vec<String> = Vec::new();

    let mut add_string_to_left_tinc_traca =
        replace_first_ignore_case(&add_string_to_left, "què ", "en què ");
    add_string_to_left_tinc_traca =
        replace_first_ignore_case(&add_string_to_left_tinc_traca, "que ", "en què ");
    add_string_to_left_tinc_traca =
        replace_first_ignore_case(&add_string_to_left_tinc_traca, &a_mi_string, "");
    if is_no_malament {
        add_string_to_left_tinc_traca =
            replace_first_ignore_case(&add_string_to_left_tinc_traca, "no ", "");
        add_string_to_left_tinc_traca =
            replace_first_ignore_case(&add_string_to_left_tinc_traca, "mai ", "");
    }

    let mut suggestion = String::new();
    suggestion.push_str(&add_string_to_left_tinc_traca);
    if is_malament {
        suggestion.push_str("no ");
    }
    if !add_string_to_left.to_lowercase().starts_with("qu") && despres.is_none() {
        suggestion.push_str("hi ");
    }
    suggestion.push_str(&synthesize("tenir", &new_verb_postag));
    if !is_no_malament && !is_malament {
        suggestion.push_str(&get_adverbs_for(
            tokens,
            primer_adverbi,
            darrer_adverbi,
            "traça",
        ));
    }
    suggestion.push_str(" traça");
    if let Some((despres_token, _)) = &despres {
        if despres_token.to_lowercase().as_str() == "el" {
            suggestion.push_str(" per al");
            add_tokens_to_right = 1;
            add_string_to_right = " el".to_string();
        } else if despres_token.to_lowercase().as_str() == "els" {
            suggestion.push_str(" per als");
            add_tokens_to_right = 1;
            add_string_to_right = " els".to_string();
        } else {
            suggestion.push_str(" per a");
        }
    }
    if !is_el_que {
        replacements.push(preserve_case(&suggestion, model));
    }

    let mut suggestion = replace_first_ignore_case(&add_string_to_left, &a_mi_string, "");
    if !add_string_to_left.to_lowercase().starts_with("qu") && despres.is_none() && !is_el_que {
        suggestion.push_str("ho ");
    }
    suggestion.push_str(&synthesize("fer", &new_verb_postag));
    suggestion.push_str(&get_adverbs_for(
        tokens,
        primer_adverbi,
        darrer_adverbi,
        "bé",
    ));
    suggestion.push_str(&format!(" {darrer_adverbi_str}"));
    suggestion.push_str(&add_string_to_right);
    if !is_a_qui {
        replacements.push(preserve_case(&suggestion, model));
    }

    let mut suggestion = String::new();
    suggestion.push_str(&add_string_to_left_tinc_traca);
    if is_malament {
        suggestion.push_str("no ");
    }
    if is_pronom_feble_davant {
        let mut pronom = pronom_token.clone();
        if eq_ignore_case(&pronom, "'ls") || eq_ignore_case(&pronom, "li") {
            pronom = "es".to_string();
        }
        let pronoms_normalitzats =
            format!("{} en", transform(&pronom, PronounPosition::Normalized));
        suggestion.push_str(&transform_davant(&pronoms_normalitzats, &primer_verb_token));
    }
    suggestion.push_str(&synthesize("sortir", &new_verb_postag));
    if !is_pronom_feble_davant {
        let mut pronom = pronom_token.clone();
        if eq_ignore_case(&pronom, "'ls") || eq_ignore_case(&pronom, "-li") {
            pronom = "es".to_string();
        }
        let pronoms_normalitzats =
            format!("{} en", transform(&pronom, PronounPosition::Normalized));
        suggestion.push_str(&transform_darrere(
            &pronoms_normalitzats,
            &primer_verb_token,
        ));
    }
    if let Some((_, despres_tag)) = &despres {
        if despres_tag.starts_with('V') {
            suggestion.push_str(" a");
        } else {
            suggestion.push_str(" en");
        }
    }
    suggestion.push_str(&add_string_to_right);
    if !is_el_que {
        replacements.push(preserve_case(&suggestion, model));
    }

    let mut suggestion = add_string_to_left.clone();
    let verb = synthesize("anar", verb_postag);
    if is_pronom_feble_davant {
        suggestion.push_str(&transform_davant(&pronom_token, &verb));
    }
    suggestion.push_str(&verb);
    if !is_pronom_feble_davant {
        suggestion.push_str(&transform_darrere(&pronom_token, &verb));
    }
    suggestion.push_str(&get_adverbs_for(
        tokens,
        primer_adverbi,
        darrer_adverbi,
        "bé",
    ));
    suggestion.push_str(&format!(" {darrer_adverbi_str}"));
    suggestion.push_str(&add_string_to_right);
    replacements.push(preserve_case(&suggestion, model));

    let mut suggestion = add_string_to_left;
    let verb = synthesize("sortir", verb_postag);
    if is_pronom_feble_davant {
        suggestion.push_str(&transform_davant(&pronom_token, &verb));
    }
    suggestion.push_str(&verb);
    if !is_pronom_feble_davant {
        suggestion.push_str(&transform_darrere(&pronom_token, &verb));
    }
    suggestion.push_str(&get_adverbs_for(
        tokens,
        primer_adverbi,
        darrer_adverbi,
        "bé",
    ));
    suggestion.push_str(&format!(" {darrer_adverbi_str}"));
    suggestion.push_str(&add_string_to_right);
    replacements.push(preserve_case(&suggestion, model));

    if replacements.is_empty() {
        return None;
    }
    let start = tokens[model_index as usize].token().start();
    let end_index =
        (darrer_adverbi + add_tokens_to_right).clamp(0, tokens.len() as isize - 1) as usize;
    let end = tokens[end_index].token().end();
    let mut out = rm.clone();
    out.set_offset_length(start, end.saturating_sub(start));
    out.set_replacements(
        replacements
            .into_iter()
            .map(SuggestedReplacement::new)
            .collect(),
    );
    Some(out)
}
