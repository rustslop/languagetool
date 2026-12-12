use std::cell::RefCell;

use og_core::{
    AnalyzedSentence, AnalyzedToken, AnalyzedTokenReadings, RuleMatch, RuleMatchContext,
    RuleMatchRule, SuggestedReplacement,
};

use super::adjust_verb_suggestions::{
    AdjustArgs, AdjustServices, accept_rule_match as adjust_verb_accept, get_target_postag,
};
use super::advanced_synthesizer::{AdvancedArgs, accept_rule_match as advanced_accept};
use super::anar_a::accept_rule_match as anar_a_accept;
use super::apostophation::{
    all_need_same_apostrophation_ms, get_preposition_and_determiner, needs_apostrophation_ms,
};
use super::ca_adapt::adapt_suggestion_ca;
use super::check_postags::accept_rule_match as check_postags_accept;
use super::consumers::{
    any_change_vowel_consonant, find_suggestions_es_verb3_allowed, oblidarse_word_after_suffix,
};
use super::convert_gender_number::{ConvertArgs, accept_rule_match as convert_accept};
use super::convert_sentence_case::accept_rule_match as convert_sentence_case_accept;
use super::determiner_suggest::{
    DaArgs, accept_synthesize_with_any_determiner as any_det_accept,
    accept_synthesize_with_da as da_accept,
};
use super::diffs::{DiffsAsMatches, split_by_word};
use super::donar_temps::accept_rule_match as donar_temps_accept;
use super::donarseli_be::accept_rule_match as donarseli_be_accept;
use super::en_no_infinitiu::accept_rule_match as en_no_infinitiu_accept;
use super::noun_to_verb::get_verb_from_noun;
use super::number_speller::{accept_rule_match as number_speller_accept, get_spelled_number};
use super::oblidarse_suggestions::accept_rule_match as oblidarse_accept;
use super::portar_gerundi::accept_rule_match as portar_gerundi_accept;
use super::possessius_redundants::accept_rule_match as possessius_accept;
use super::pronoms_actions::{
    convert_pronouns_for_intransitive_verb, do_add_pronoun_reflexive, do_remove_pronoun_reflexive,
    fix_apostrophes, get_dative_pronoun, get_reflexive_pronoun,
};
use super::pronoms_davant::transform_davant;
use super::que_inici::{accept_rule_match as que_inici_accept, predicts_accent};
use super::remote_rewrite::{
    accept_rule_match as remote_rewrite_accept, send_post_request,
    send_post_request_with_server_url, trim_leading_and_trailing_spaces,
};
use super::remove_suggestions::accept_rule_match as remove_suggestions_accept;
use super::simple_replace_lemmas::matched_lemma_and_postag;
use super::suppress_misspelled::is_misspelled;
use super::text_to_number::accept_rule_match as text_to_number_accept;
use super::token_scan::{
    composite_postag, get_position, get_position_without_sent_start, is_match_at_sentence_start,
    pattern_slice,
};
use super::verb_classifier::is_intransitive;
use super::verb_synthesizer::{VerbSynthesizer, adjust_postag_to_lemma};
use super::verbs_helper::is_verb_dicendi_before;
use super::whitespace_check::accept_rule_match as whitespace_check_accept;

struct Spec<'a> {
    text: &'a str,
    readings: &'a [(&'a str, &'a str)],
    chunks: &'a [&'a str],
}

fn spec<'a>(text: &'a str, readings: &'a [(&'a str, &'a str)]) -> Spec<'a> {
    Spec {
        text,
        readings,
        chunks: &[],
    }
}

fn spec_gv<'a>(text: &'a str, readings: &'a [(&'a str, &'a str)]) -> Spec<'a> {
    Spec {
        text,
        readings,
        chunks: &["GV"],
    }
}

fn build(specs: &[Spec]) -> (String, Vec<AnalyzedTokenReadings>) {
    let mut text = String::new();
    let mut tokens = Vec::with_capacity(specs.len() + 1);
    tokens.push(
        AnalyzedTokenReadings::new(
            AnalyzedToken::new("<S>", 0, 0).with_pos_tags(vec!["SENT_START".to_string()]),
        )
        .with_readings(vec![
            AnalyzedToken::new("<S>", 0, 0).with_pos_tags(vec!["SENT_START".to_string()]),
        ]),
    );
    let mut offset = 0usize;
    for s in specs {
        if !text.is_empty() {
            text.push(' ');
            offset += 1;
        }
        let start = offset;
        let end = start + s.text.len();
        offset = end;
        text.push_str(s.text);
        let mut atr = AnalyzedTokenReadings::new(AnalyzedToken::new(s.text, start, end));
        if !s.chunks.is_empty() {
            atr.set_chunks(s.chunks.iter().map(|c| c.to_string()).collect());
        }
        let readings = s
            .readings
            .iter()
            .map(|(lemma, tag)| {
                AnalyzedToken::new(s.text, start, end)
                    .with_lemma(*lemma)
                    .with_pos_tags(vec![tag.to_string()])
            })
            .collect();
        tokens.push(atr.with_readings(readings));
    }
    (text, tokens)
}

fn refs(tokens: &[AnalyzedTokenReadings]) -> Vec<&AnalyzedTokenReadings> {
    tokens.iter().collect()
}

fn make_match(id: &str, offset: usize, length: usize, context: &str) -> RuleMatch {
    RuleMatch::new(
        "msg".to_string(),
        offset,
        length,
        RuleMatchRule::new(id, "desc"),
        RuleMatchContext::new(context.to_string(), offset.saturating_sub(10), length + 20),
    )
}

fn replacement_values(rm: &RuleMatch) -> Vec<String> {
    rm.replacements()
        .iter()
        .map(|r| r.value().to_string())
        .collect()
}

#[test]
fn needs_apostrophation_ms_follows_the_java_patterns() {
    assert!(needs_apostrophation_ms("avi"), "l'avi");
    assert!(needs_apostrophation_ms("home"), "l'home");
    assert!(needs_apostrophation_ms("ús"));
    assert!(needs_apostrophation_ms("enterramorts"));
    assert!(
        !needs_apostrophation_ms("iola"),
        "h?[ui][aeioàèéóò].+ blocks it"
    );
    assert!(!needs_apostrophation_ms("uixó"));
    assert!(!needs_apostrophation_ms("hip-hop"), "hac aspirada");
    assert!(!needs_apostrophation_ms("Utah"), "hac aspirada");
    assert!(!needs_apostrophation_ms("haiku"), "hac aspirada");
    assert!(!needs_apostrophation_ms("hàndicap"), "hac aspirada");
    assert!(
        needs_apostrophation_ms("ham"),
        "plain h+vowel is not in the hac list"
    );
}

#[test]
fn all_need_same_apostrophation_ms_compares_lemmas_against_the_first_word() {
    let sec = AnalyzedToken::new("sec", 0, 3).with_lemma("sec");
    let hip = AnalyzedToken::new("hip-hop", 0, 7).with_lemma("hip-hop");
    assert!(all_need_same_apostrophation_ms("avi", &[]));
    assert!(all_need_same_apostrophation_ms("gos", &[&sec]));
    assert!(!all_need_same_apostrophation_ms("avi", &[&sec]));
    assert!(!all_need_same_apostrophation_ms("avi", &[&sec, &hip]));
    assert!(!all_need_same_apostrophation_ms("home", &[&sec]));
}

#[test]
fn get_preposition_and_determiner_pins_the_prep_det_table() {
    assert_eq!(get_preposition_and_determiner("avi", "MS", ""), Some("l'"));
    assert_eq!(get_preposition_and_determiner("home", "MS", ""), Some("l'"));
    assert_eq!(
        get_preposition_and_determiner("hip-hop", "MS", ""),
        Some("el ")
    );
    assert_eq!(get_preposition_and_determiner("gat", "MS", ""), Some("el "));
    assert_eq!(
        get_preposition_and_determiner("casa", "FS", ""),
        Some("la ")
    );
    assert_eq!(get_preposition_and_determiner("ira", "FS", ""), Some("la "));
    assert_eq!(
        get_preposition_and_determiner("avi", "MS", "de"),
        Some("de l'")
    );
    assert_eq!(
        get_preposition_and_determiner("hip-hop", "MS", "de"),
        Some("del ")
    );
    assert_eq!(
        get_preposition_and_determiner("casa", "FS", "a"),
        Some("a la ")
    );
    assert_eq!(get_preposition_and_determiner("avi", "CN", ""), Some("l'"));
    assert_eq!(
        get_preposition_and_determiner("cases", "MP", "per"),
        Some("pels ")
    );
}

#[test]
fn transform_davant_uses_needs_apostrophation_ms() {
    assert_eq!(transform_davant("en", "anar"), "n'");
    assert_eq!(transform_davant("en", "menjar"), "en ");
    assert_eq!(transform_davant("en", "iogurt"), "en ");
    assert_eq!(transform_davant("en", "hip-hop"), "en ");
    assert_eq!(transform_davant("es", "seguir"), "se ");
    assert_eq!(transform_davant("es", "cendre"), "se ");
    assert_eq!(transform_davant("es", "passar"), "es ");
}

#[test]
fn verb_classifier_loads_the_java_table() {
    assert!(is_intransitive("ser"));
    assert!(is_intransitive("agradar"));
    assert!(!is_intransitive("passar"));
    assert!(!is_intransitive("dir"));
    assert!(!is_intransitive("fer"));
    assert!(!is_intransitive("verb inexistent"));
}

#[test]
fn verb_synthesizer_set_indexes_guard_keeps_out_of_range_starts_undefined() {
    let (_t, tokens) = build(&[
        spec("ha", &[("haver", "VAIP3S0")]),
        spec("passat", &[("passar", "VMP00SM")]),
        spec("?", &[]),
    ]);
    let r = refs(&tokens);
    assert!(VerbSynthesizer::new(&r, -1).is_undefined());
    assert!(VerbSynthesizer::new(&r, r.len() as isize).is_undefined());
    assert!(VerbSynthesizer::new(&r, r.len() as isize + 4).is_undefined());
    let forward = VerbSynthesizer::new(&r, 2);
    assert!(!forward.is_undefined());
    assert_eq!(forward.first_verb_index(), 2);
    assert_eq!(forward.last_verb_index(), 2);
}

#[test]
fn verb_synthesizer_finds_multitoken_groups_and_pronouns() {
    let (_t, tokens) = build(&[
        spec("Que", &[]),
        spec("ho", &[("ho", "PP3CN000")]),
        spec_gv("ha", &[("haver", "VAIP3S0")]),
        spec_gv("passat", &[("passar", "VMP00SM")]),
        spec("?", &[]),
    ]);
    let r = refs(&tokens);
    let vs = VerbSynthesizer::new(&r, 2);
    assert!(!vs.is_undefined());
    assert_eq!(vs.first_verb_index(), 3);
    assert_eq!(vs.last_verb_index(), 4);
    assert_eq!(vs.num_pronouns_before(), 1);
    assert_eq!(vs.get_pronouns_str_before(), "ho");
    assert_eq!(vs.get_verb_str(), "ha passat");
    assert_eq!(vs.get_whole_original_str(), "ho ha passat");
    assert_eq!(vs.get_first_verb_is_postag().as_deref(), Some("VAIP3S0"));
    assert_eq!(vs.get_first_verb_persona_number(), "3S");
}

#[test]
fn verb_synthesizer_last_verb_null_falls_back_to_the_first_verb_reading() {
    let (_t, tokens) = build(&[
        spec_gv("he", &[("haver", "VAIP1S0")]),
        Spec {
            text: "anat",
            readings: &[("anar", "_GV_")],
            chunks: &["GV"],
        },
        spec("?", &[]),
    ]);
    let r = refs(&tokens);
    let vs = VerbSynthesizer::new(&r, 1);
    assert_eq!((vs.first_verb_index(), vs.last_verb_index()), (1, 2));
    let calls: RefCell<Vec<(String, String)>> = RefCell::new(Vec::new());
    let synth = |lemma: &str, pattern: &str| {
        calls
            .borrow_mut()
            .push((lemma.to_string(), pattern.to_string()));
        match (lemma, pattern) {
            ("haver", "VAIP1S0") => vec!["he".to_string()],
            ("fer", "VAIP1S0") => vec!["vaig".to_string()],
            _ => vec![],
        }
    };
    let adapt = |s: &str| s.to_string();
    let out = vs.synthesize("fer", "VMIP1S0", &synth, &adapt);
    assert_eq!(out, "he vaig");
    assert_eq!(
        calls.borrow().last().unwrap(),
        &("fer".to_string(), "VAIP1S0".to_string())
    );
}

#[test]
fn adjust_postag_follows_the_java_lemma_swaps() {
    assert_eq!(adjust_postag_to_lemma("haver", "VMIP3S0"), "VAIP3S0");
    assert_eq!(adjust_postag_to_lemma("ser", "VMIP3S0"), "VSIP3S0");
    assert_eq!(adjust_postag_to_lemma("fer", "VMIP3S0"), "VMIP3S0");
}

#[test]
fn que_inici_voler_dir_takes_the_accent() {
    let (_t, tokens) = build(&[
        spec("Que", &[]),
        spec_gv("vol", &[("voler", "VMIP3S0")]),
        spec_gv("dir", &[("dir", "VMN0000")]),
        spec("això", &[("això", "PD3CS000")]),
        spec("?", &[]),
    ]);
    assert_eq!(predicts_accent(&refs(&tokens), false), Some(true));
    assert!(que_inici_accept(
        "QUE_INICIAL_AMBACCENT_VERB",
        Some("volerDir"),
        &refs(&tokens)
    ));
    assert!(!que_inici_accept(
        "QUE_INICIAL_SENSEACCENT_VERB",
        Some("volerDir"),
        &refs(&tokens)
    ));
}

#[test]
fn que_inici_voler_dir_with_indefinite_object_stays_unaccented() {
    let (_t, tokens) = build(&[
        spec("Que", &[]),
        spec_gv("vols", &[("voler", "VMIP2S0")]),
        spec_gv("dir", &[("dir", "VMN0000")]),
        spec("res", &[("res", "PI0CS000")]),
        spec("?", &[]),
    ]);
    assert_eq!(predicts_accent(&refs(&tokens), false), Some(false));
    assert!(!que_inici_accept(
        "QUE_INICIAL_AMBACCENT_VERB",
        Some("volerDir"),
        &refs(&tokens)
    ));
}

#[test]
fn que_inici_si_no_tail_uses_the_length_minus_three_index() {
    let (_t, tokens) = build(&[
        spec("Que", &[]),
        spec_gv("vol", &[("voler", "VMIP3S0")]),
        spec_gv("dir", &[("dir", "VMN0000")]),
        spec("això", &[("això", "PD3CS000")]),
        spec(",", &[]),
        spec("no", &[]),
        spec("?", &[]),
    ]);
    assert_eq!(
        predicts_accent(&refs(&tokens), false),
        Some(false),
        "', no?' tail flips voler dir to the si/no reading via tokens[len-3]"
    );
}

#[test]
fn que_inici_passar_subject_keeps_the_accent() {
    let (_t, tokens) = build(&[
        spec("Que", &[]),
        spec_gv("ha", &[("haver", "VAIP3S0")]),
        spec_gv("passat", &[("passar", "VMP00SM")]),
        spec("?", &[]),
    ]);
    assert_eq!(predicts_accent(&refs(&tokens), false), Some(true));
    assert!(que_inici_accept(
        "QUE_INICIAL_AMBACCENT_VERB",
        Some("completive"),
        &refs(&tokens)
    ));
}

#[test]
fn que_inici_saturated_completive_drops_the_accent() {
    let (_t, tokens) = build(&[
        spec("Que", &[]),
        spec("creus", &[("creure", "VMIP2S0")]),
        spec("que", &[("que", "CS")]),
        spec("té", &[("tenir", "VMIP3S0")]),
        spec("raó", &[("raó", "NCFS000")]),
        spec("?", &[]),
    ]);
    assert_eq!(predicts_accent(&refs(&tokens), true), Some(false));
}

#[test]
fn que_inici_completive_gap_keeps_the_accent() {
    let (_t, tokens) = build(&[
        spec("Què", &[]),
        spec("creus", &[("creure", "VMIP2S0")]),
        spec("que", &[("que", "CS")]),
        spec_gv("ha", &[("haver", "VAIP3S0")]),
        spec_gv("passat", &[("passar", "VMP00SM")]),
        spec("?", &[]),
    ]);
    assert_eq!(predicts_accent(&refs(&tokens), true), Some(true));
}

#[test]
fn que_inici_without_que_is_undecidable_and_keeps_the_match() {
    let (_t, tokens) = build(&[
        spec("Com", &[]),
        spec("anem", &[("anar", "VMIP1P0")]),
        spec("?", &[]),
    ]);
    assert_eq!(predicts_accent(&refs(&tokens), false), None);
    assert!(que_inici_accept(
        "QUE_INICIAL_AMBACCENT_VERB",
        None,
        &refs(&tokens)
    ));
}

#[test]
fn lemma_replace_skips_sentence_end_only_readings() {
    let mut wrong: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    wrong.insert("dia".to_string(), vec!["dia".to_string()]);
    let readings = vec![
        AnalyzedToken::new("?", 0, 1)
            .with_lemma("?")
            .with_pos_tags(vec!["SENT_END".to_string()]),
        AnalyzedToken::new("dia", 0, 3)
            .with_lemma("dia")
            .with_pos_tags(vec!["NCMS000".to_string()]),
    ];
    let matched = matched_lemma_and_postag(&readings, &wrong);
    assert_eq!(matched, Some(("dia", Some("NCMS000"))));
    let only_end = vec![readings[0].clone()];
    assert_eq!(matched_lemma_and_postag(&only_end, &wrong), None);
    let mut end_key = std::collections::HashMap::new();
    end_key.insert("?".to_string(), vec!["x".to_string()]);
    assert_eq!(matched_lemma_and_postag(&only_end, &end_key), None);
    let no_postag = vec![AnalyzedToken::new("dia", 0, 3).with_lemma("dia")];
    assert_eq!(
        matched_lemma_and_postag(&no_postag, &wrong),
        Some(("dia", None)),
        "a lemma reading without a POSTag is not a SENT_END reading and still matches"
    );
}

#[test]
fn en_no_infinitiu_clamps_the_start_pos_guard() {
    let (text, tokens) = build(&[
        spec("Estudiar", &[("estudiar", "VMN0000")]),
        spec("així", &[("així", "RG")]),
        spec("no", &[("no", "RN")]),
        spec("aprèn", &[("aprendre", "VMIP3S0")]),
        spec("?", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[1].token().start();
    let rm = make_match("EN_NO_INFINITIU", start, "Estudiar".len(), &text);
    let synth = |lemma: &str, pattern: &str| {
        assert_eq!((lemma, pattern), ("estudiar", "VMIP3S0"));
        vec!["estudia".to_string()]
    };
    let adapt = |s: &str| s.to_string();
    let out = en_no_infinitiu_accept(
        &rm,
        &text,
        start,
        tokens[1].token().end(),
        &r,
        &synth,
        &adapt,
    )
    .expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["Com que no estudia".to_string()]
    );
    assert_eq!(out.offset(), tokens[0].token().start());
}

#[test]
fn portar_gerundi_synthesizes_the_java_suggestions() {
    let (text, tokens) = build(&[
        spec("Porto", &[("portar", "VMIP1S0")]),
        spec("fent", &[("fer", "VMG0000")]),
        spec("?", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[1].token().start();
    let rm = make_match("PORTAR_GERUNDI", start, "Porto fent".len(), &text);
    let synth = |lemma: &str, pattern: &str| match (lemma, pattern) {
        ("haver", "VAIP1S0") => vec!["he".to_string()],
        ("fer", "V.P..SM.") => vec!["fet".to_string()],
        ("fer", "V.IP1S0") => vec!["faig".to_string()],
        _ => vec![],
    };
    let out = portar_gerundi_accept(&rm, start, &r, "", &synth).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["He fet".to_string(), "Faig".to_string()]
    );
}

#[test]
fn portar_gerundi_empty_synthesis_drops_the_match() {
    let (text, tokens) = build(&[
        spec("Porto", &[("portar", "VMIP1S0")]),
        spec("fent", &[("fer", "VMG0000")]),
        spec("?", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[1].token().start();
    let rm = make_match("PORTAR_GERUNDI", start, "Porto fent".len(), &text);
    let synth = |_lemma: &str, _pattern: &str| Vec::<String>::new();
    assert!(portar_gerundi_accept(&rm, start, &r, "", &synth).is_none());
}

#[test]
fn suppress_misspelled_takes_the_raw_sentence_fast_path_for_single_tokens() {
    let full_calls = RefCell::new(0usize);
    let raw = |s: &str| s == "menjar";
    let full = |_s: &str| {
        *full_calls.borrow_mut() += 1;
        super::suppress_misspelled::FullAnalysis {
            has_incorrect_verb_chunk: false,
            speller_flags: false,
        }
    };
    assert!(is_misspelled("menjar", &raw, &full));
    assert_eq!(
        *full_calls.borrow(),
        0,
        "fast path avoids the disambiguator"
    );
    assert!(!is_misspelled("parlar", &raw, &full));
    assert_eq!(
        *full_calls.borrow(),
        1,
        "single token that passes raw goes full"
    );
    *full_calls.borrow_mut() = 0;
    assert!(!is_misspelled("menjar ràpid", &raw, &full));
    assert_eq!(
        *full_calls.borrow(),
        1,
        "multi-token suggestions skip the fast path per CatalanSuppressMisspelledSuggestionsFilter:49"
    );
}

#[test]
fn possessius_redundants_builds_the_l_apostrophe_suggestion() {
    let (text, tokens) = build(&[
        spec("El", &[("el", "DA0MS0")]),
        spec("metge", &[("metge", "NCMS000")]),
        spec("mira", &[("mirar", "VMIP3S0")]),
        spec("el", &[("el", "DA0MS0")]),
        spec("teu", &[("teu", "PX2MS0S0")]),
        spec("ull", &[("ull", "NCMS000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[3].token().start();
    let mut rm = make_match("POSSESSIUS_PARTS_COS", start, 13, &text);
    assert_eq!(possessius_accept(&mut rm, 3, &r), Some(()));
    assert_eq!(
        replacement_values(&rm),
        vec!["et mira l'ull".to_string()],
        "grammar.xml POSSESSIUS_PARTS_COS: correction 'et mira l'ull'"
    );
    assert_eq!(rm.offset(), tokens[3].token().start());
}

#[test]
fn possessius_redundants_with_pronoun_deletes_the_possessive() {
    let (text, tokens) = build(&[
        spec("Em", &[("em", "PP1CS000")]),
        spec("toquí", &[("tocar", "VMIS1S0")]),
        spec("el", &[("el", "DA0MS0")]),
        spec("meu", &[("meu", "PX1MS0S0")]),
        spec("braç", &[("braç", "NCMS000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[2].token().start();
    let mut rm = make_match("POSSESSIUS_PARTS_COS", start, 7, &text);
    assert_eq!(possessius_accept(&mut rm, 2, &r), Some(()));
    assert_eq!(replacement_values(&rm), vec![String::new()]);
    assert_eq!(rm.offset(), tokens[4].token().start());
    assert_eq!(
        rm.length(),
        tokens[4].token().end() - tokens[4].token().start()
    );
}

#[test]
fn convert_gender_number_rebuilds_the_determiner_with_the_synth() {
    let (text, tokens) = build(&[
        spec("el", &[("el", "DA0MS0")]),
        spec("gat", &[("gat", "NCMS000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[2].token().start();
    let rm = make_match("CONVERT_GN", start, 3, &text);
    let tagger = |_w: &str| Vec::<AnalyzedTokenReadings>::new();
    let synth = |lemma: &str, pattern: &str| {
        if lemma == "gat" && pattern == "NC[MC][SN]000" {
            vec!["gos".to_string()]
        } else {
            vec![]
        }
    };
    let out = convert_accept(
        &rm,
        &text,
        start,
        &r,
        &ConvertArgs {
            gender: "",
            number: "",
            lemma_select: "N.*",
            new_lemma: "",
            keep_original: false,
        },
        &tagger,
        &synth,
    )
    .expect("kept");
    assert_eq!(replacement_values(&out), vec!["el gos".to_string()]);
    assert_eq!(out.offset(), tokens[1].token().start());
}

#[test]
fn convert_gender_number_captures_de_when_apostrophation_disagrees() {
    let (text, tokens) = build(&[
        spec("d'", &[("de", "SPS00")]),
        spec("gos", &[("gos", "NCMS000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[2].token().start();
    let rm = make_match("CONVERT_GN", start, 3, &text);
    let tagger = |_w: &str| Vec::<AnalyzedTokenReadings>::new();
    let synth = |_lemma: &str, _pattern: &str| Vec::<String>::new();
    let out = convert_accept(
        &rm,
        &text,
        start,
        &r,
        &ConvertArgs {
            gender: "",
            number: "",
            lemma_select: "N.*",
            new_lemma: "àcid",
            keep_original: true,
        },
        &tagger,
        &synth,
    )
    .expect("kept");
    assert_eq!(replacement_values(&out), vec!["de gos".to_string()]);
    assert_eq!(out.offset(), tokens[1].token().start());
}

#[test]
fn convert_gender_number_apostrophates_de_before_vowel_initial_suggestions() {
    let (text, tokens) = build(&[
        spec("de", &[("de", "SPS00")]),
        spec("àcid", &[("àcid", "AQ0MS0")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[2].token().start();
    let rm = make_match("CONVERT_GN", start, 4, &text);
    let tagger = |_w: &str| Vec::<AnalyzedTokenReadings>::new();
    let synth = |_lemma: &str, _pattern: &str| Vec::<String>::new();
    let out = convert_accept(
        &rm,
        &text,
        start,
        &r,
        &ConvertArgs {
            gender: "",
            number: "",
            lemma_select: "A.*",
            new_lemma: "sec",
            keep_original: true,
        },
        &tagger,
        &synth,
    )
    .expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["d'àcid".to_string()],
        "de -> d' before a vowel-initial builder word"
    );
}

#[test]
fn consumers_pin_the_changed_predicates() {
    assert!(any_change_vowel_consonant("ha", &["menjava".to_string()]));
    assert!(!any_change_vowel_consonant("ha", &["havia".to_string()]));
    assert!(!find_suggestions_es_verb3_allowed("ha"));
    assert!(find_suggestions_es_verb3_allowed("menjava"));
    assert_eq!(oblidarse_word_after_suffix("ull"), (" d'", 1));
    assert_eq!(oblidarse_word_after_suffix("braç"), (" de", 0));
}

#[test]
fn pronoms_actions_pin_the_java_do_family() {
    assert_eq!(get_reflexive_pronoun("3S"), "es");
    assert_eq!(get_reflexive_pronoun("1P"), "ens");
    assert_eq!(get_reflexive_pronoun("3C"), "");
    assert_eq!(get_dative_pronoun("3S"), "li");
    assert_eq!(get_dative_pronoun("3P"), "els");
    assert_eq!(get_dative_pronoun("3C"), "li");
    assert_eq!(
        do_add_pronoun_reflexive("", "menja", "3S", false),
        "es menja"
    );
    assert_eq!(do_remove_pronoun_reflexive("em", "menjo", false), "menjo");
    assert_eq!(
        do_remove_pronoun_reflexive("em", "menjo", true),
        "menjo",
        "no pronouns survive the strip, darrere stays empty"
    );
    assert_eq!(
        convert_pronouns_for_intransitive_verb("se'l menja"),
        "se li menja"
    );
    assert_eq!(fix_apostrophes("em oblidat"), "m'oblidat");
    assert_eq!(fix_apostrophes("d'viatge"), "de viatge");
    assert_eq!(fix_apostrophes("t'comença"), "et comença");
}

#[test]
fn adapt_suggestion_ca_pins_the_catalan_rewrites() {
    assert_eq!(adapt_suggestion_ca("de el gos", ""), "del gos");
    assert_eq!(adapt_suggestion_ca("per els gossos", ""), "pels gossos");
    assert_eq!(adapt_suggestion_ca("l' avi", ""), "l'avi");
    assert_eq!(adapt_suggestion_ca("t'comença", ""), "et comença");
    assert_eq!(adapt_suggestion_ca("la avi", ""), "l'avi");
    assert_eq!(
        adapt_suggestion_ca("la una cosa", ""),
        "la una cosa",
        "CA_APOSTROPHES4 vowel class has no plain u"
    );
    assert_eq!(adapt_suggestion_ca("d'viatge", ""), "de viatge");
    assert_eq!(adapt_suggestion_ca("de ha perdut", ""), "d'ha perdut");
    assert_eq!(adapt_suggestion_ca("a ls coses", ""), "als coses");
    assert_eq!(
        adapt_suggestion_ca("a l'avi", ""),
        "a l'avi",
        "CA_REMOVE_SPACES lookahead keeps l' untouched"
    );
    assert_eq!(adapt_suggestion_ca("menjava", "menjava"), "menjava");
    assert_eq!(adapt_suggestion_ca("De el Gos", "El gos"), "Del gos");
}

#[test]
fn get_target_postag_sorts_like_the_java_comparator() {
    assert_eq!(get_target_postag(&[], ""), "");
    assert_eq!(
        get_target_postag(&["VMIP1S00".to_string(), "VMIP3S00".to_string()], ""),
        "VMIP3S00"
    );
    assert_eq!(
        get_target_postag(&["VMSP3S00".to_string(), "VMIP3S00".to_string()], ""),
        "VMIP3S00",
        "indicative outranks subjunctive"
    );
    assert_eq!(
        get_target_postag(&["VMIS3S00".to_string(), "VMIP2P00".to_string()], ""),
        "VMIP2P00",
        "feu present beats passat"
    );
}

#[test]
fn adjust_verb_suggestions_prefixes_de_when_apostrophation_flips() {
    let (text, tokens) = build(&[
        spec("De", &[("de", "SPS00")]),
        spec_gv("menjava", &[("menjava", "VMII3S00")]),
        spec("pomes", &[("pomes", "NCFP000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[2].token().start();
    let rm = make_match("VERB_SUGG", start, "menjava".len(), &text)
        .with_replacements(vec![SuggestedReplacement::new("ha perdut")]);
    let tagger = |_w: &str| Vec::<AnalyzedTokenReadings>::new();
    let synth = |lemma: &str, postag: &str| {
        assert_eq!((lemma, postag), ("ha", "VMII3S00"));
        vec!["ha".to_string()]
    };
    let out = adjust_verb_accept(
        &rm,
        &text,
        start,
        tokens[2].token().end(),
        &AdjustArgs {
            actions: "",
            number_from_next_words: false,
            force_number: "",
        },
        &r,
        &AdjustServices {
            tagger: &tagger,
            synth: &synth,
        },
    )
    .expect("kept");
    assert_eq!(replacement_values(&out), vec!["D'ha perdut".to_string()]);
    assert_eq!(out.offset(), tokens[1].token().start());
    assert_eq!(
        out.length(),
        tokens[2].token().end() - tokens[1].token().start()
    );
}

#[test]
fn adjust_verb_suggestions_synthesizes_the_reflexive_suffix_action() {
    let (text, tokens) = build(&[
        spec("Se", &[("se", "PP3CS000")]),
        spec_gv("menja", &[("menja", "VMIP3S00")]),
        spec("pomes", &[("pomes", "NCFP000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[2].token().start();
    let rm = make_match("VERB_SUGG", start, "menja".len(), &text)
        .with_replacements(vec![SuggestedReplacement::new("menjar-se")]);
    let tagger = |_w: &str| Vec::<AnalyzedTokenReadings>::new();
    let synth = |lemma: &str, postag: &str| {
        assert_eq!((lemma, postag), ("menjar", "VMIP3S00"));
        vec!["menja".to_string()]
    };
    let out = adjust_verb_accept(
        &rm,
        &text,
        start,
        tokens[2].token().end(),
        &AdjustArgs {
            actions: "",
            number_from_next_words: false,
            force_number: "",
        },
        &r,
        &AdjustServices {
            tagger: &tagger,
            synth: &synth,
        },
    )
    .expect("kept");
    assert_eq!(replacement_values(&out), vec!["es menja".to_string()]);
    assert_eq!(out.offset(), tokens[2].token().start());
}

#[test]
fn adjust_verb_suggestions_drops_the_match_without_postags() {
    let (text, tokens) = build(&[spec_gv("menjava", &[]), spec(".", &[])]);
    let r = refs(&tokens);
    let start = tokens[1].token().start();
    let rm = make_match("VERB_SUGG", start, "menjava".len(), &text)
        .with_replacements(vec![SuggestedReplacement::new("menjava")]);
    let tagger = |_w: &str| Vec::<AnalyzedTokenReadings>::new();
    let synth = |_lemma: &str, _postag: &str| Vec::<String>::new();
    assert!(
        adjust_verb_accept(
            &rm,
            &text,
            start,
            tokens[1].token().end(),
            &AdjustArgs {
                actions: "",
                number_from_next_words: false,
                force_number: "",
            },
            &r,
            &AdjustServices {
                tagger: &tagger,
                synth: &synth,
            },
        )
        .is_none()
    );
}

#[test]
fn oblidarse_builds_the_reflexive_and_en_suggestions() {
    let (text, tokens) = build(&[
        spec("se", &[("se", "PP3CS000")]),
        spec("m'", &[("m'", "PP1CS000")]),
        spec_gv("ha", &[("haver", "VAIP3S00")]),
        spec_gv("oblidat", &[("oblidar", "VMP00SM")]),
        spec("de", &[("de", "SPS00")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[1].token().start();
    let mut rm = make_match("OBLIDARSE", start, 16, &text)
        .with_replacements(vec![SuggestedReplacement::new("me n'he oblidat")]);
    rm.set_message("oblidar o passar");
    let synth = |lemma: &str, postag: &str| {
        assert_eq!((lemma, postag), ("haver", "VAIP1S00"));
        vec!["he".to_string()]
    };
    let out = oblidarse_accept(&rm, start, &r, &synth).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["m'he oblidat".to_string(), "me n'he oblidat".to_string()]
    );
    assert_eq!(out.offset(), tokens[1].token().start());
    assert_eq!(
        out.length(),
        tokens[4].token().end() - tokens[1].token().start()
    );
    assert_eq!(out.message(), "oblidar o descuidar");
}

#[test]
fn oblidarse_apostrophates_the_word_after_and_extends_the_match() {
    let (text, tokens) = build(&[
        spec("se", &[("se", "PP3CS000")]),
        spec("m'", &[("m'", "PP1CS000")]),
        spec_gv("ha", &[("haver", "VAIP3S00")]),
        spec_gv("oblidat", &[("oblidar", "VMP00SM")]),
        spec("ull", &[("ull", "NCMS000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[1].token().start();
    let rm = make_match("OBLIDARSE", start, 16, &text)
        .with_replacements(vec![SuggestedReplacement::new("x")]);
    let synth = |_lemma: &str, _postag: &str| vec!["he".to_string()];
    let out = oblidarse_accept(&rm, start, &r, &synth).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["m'he oblidat d'".to_string(), "x ".to_string()],
        "Java appends just \" d'\"; the word after stays in the text covered by the +1 extension"
    );
    assert_eq!(
        out.length(),
        tokens[4].token().end() - tokens[1].token().start() + 1
    );
}

#[test]
fn oblidarse_takes_the_de_path_for_an_infinitive_after_the_verb() {
    let (text, tokens) = build(&[
        spec("se", &[("se", "PP3CS000")]),
        spec("m'", &[("m'", "PP1CS000")]),
        spec_gv("ha", &[("haver", "VAIP3S00")]),
        spec_gv("oblidat", &[("oblidar", "VMP00SM")]),
        spec("dur", &[("dur", "VMN00000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[1].token().start();
    let mut rm = make_match("OBLIDARSE", start, 16, &text)
        .with_replacements(vec![SuggestedReplacement::new("me n'he oblidat")]);
    rm.set_message("oblidar o passar");
    let synth = |lemma: &str, postag: &str| {
        assert_eq!((lemma, postag), ("haver", "VAIP1S00"));
        vec!["he".to_string()]
    };
    let out = oblidarse_accept(&rm, start, &r, &synth).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["m'he oblidat de".to_string(), "me n'he oblidat".to_string()],
        "VMN00000 matches V.N.* with the LT any-char dot, so wordAfter is set and the en path is skipped"
    );
    assert_eq!(
        out.length(),
        tokens[4].token().end() - tokens[1].token().start()
    );
}

#[test]
fn ca_synth_dictionary_resolves_real_forms() {
    let dir = crate::ca::tagger::ca_resource_dir().expect("ca resource dir");
    let Some(synth) = og_rules::postponed_adjective::LangSynthesizer::for_language(&dir, "ca")
    else {
        panic!("ca-ES_synth.dict + .info must construct the ca synthesizer");
    };
    let forms = synth.synthesize_exact("el", "DA0MS0");
    assert!(
        forms.iter().any(|f| f == "el"),
        "el|DA0MS0 must synthesize from ca-ES_synth.dict: {forms:?}"
    );
}

fn sent_start_atr() -> AnalyzedTokenReadings {
    AnalyzedTokenReadings::new(
        AnalyzedToken::new("<S>", 0, 0).with_pos_tags(vec!["SENT_START".to_string()]),
    )
    .with_readings(vec![
        AnalyzedToken::new("<S>", 0, 0).with_pos_tags(vec!["SENT_START".to_string()]),
    ])
}

fn atr_at(text: &str, start: usize, lemma: &str, tag: &str) -> AnalyzedTokenReadings {
    let end = start + text.len();
    AnalyzedTokenReadings::new(AnalyzedToken::new(text, start, end)).with_readings(vec![
        AnalyzedToken::new(text, start, end)
            .with_lemma(lemma)
            .with_pos_tags(vec![tag.to_string()]),
    ])
}

fn atr_at_gv(text: &str, start: usize, lemma: &str, tag: &str) -> AnalyzedTokenReadings {
    let mut atr = atr_at(text, start, lemma, tag);
    atr.set_chunks(vec!["GV".to_string()]);
    atr
}

fn match_with_replacements(
    id: &str,
    offset: usize,
    length: usize,
    context: &str,
    replacements: &[&str],
) -> RuleMatch {
    make_match(id, offset, length, context).with_replacements(
        replacements
            .iter()
            .map(|r| SuggestedReplacement::new(*r))
            .collect(),
    )
}

#[test]
fn token_scan_get_position_marker_numeric_and_bounds() {
    let (_t, tokens) = build(&[
        spec("El", &[("el", "DA0MS0")]),
        spec("passat", &[("passat", "NCMS000")]),
        spec("s'", &[("se", "PP3CN000")]),
        spec("ha", &[("haver", "VAIP3S00")]),
        spec("fet", &[("fer", "VMP00SM")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let slice = pattern_slice(&r, &[3, 4, 5]);
    assert_eq!(slice.len(), 3);
    let from = tokens[3].token().start();
    assert_eq!(get_position("marker", slice, from), Some(0));
    assert_eq!(get_position("marker1", slice, from), Some(1));
    assert_eq!(get_position("marker2", slice, from), Some(2));
    assert_eq!(get_position("2", slice, from), Some(1));
    assert_eq!(get_position("0", slice, from), None);
    assert_eq!(get_position("4", slice, from), None);
    assert_eq!(get_position("marker3", slice, from), None);
    assert_eq!(get_position("bogus", slice, from), None);
    let head_slice = pattern_slice(&r, &[0, 1, 2]);
    assert_eq!(
        get_position("marker", head_slice, tokens[1].token().start()),
        Some(1),
        "the SENT_START token is consumed by the marker scan"
    );
}

#[test]
fn advanced_synthesizer_marker_at_offset_zero_keeps_sent_start_window() {
    let (text, tokens) = build(&[
        spec("fet", &[("fer", "VMP00SM")]),
        spec("efectiu", &[("efectiu", "AQ0MS0")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let head_slice = pattern_slice(&r, &[0, 1, 2]);
    let from = tokens[1].token().start();
    assert_eq!(from, 0);
    assert_eq!(get_position("marker", head_slice, from), Some(1));
    assert_eq!(
        get_position_without_sent_start("marker", head_slice, from),
        Some(0)
    );
    assert_eq!(
        get_position_without_sent_start("marker1", head_slice, from),
        Some(1)
    );
    assert_eq!(
        get_position_without_sent_start("marker2", head_slice, from),
        Some(2)
    );
    assert_eq!(
        get_position_without_sent_start("marker3", head_slice, from),
        None
    );
    assert_eq!(
        get_position_without_sent_start("2", head_slice, from),
        Some(1)
    );
    let rm = match_with_replacements("R", from, 3, &text, &["{suggestion} efectiu"]);
    let synth = |lemma: &str, postag: &str| {
        assert_eq!((lemma, postag), ("fer", "VMP00SM"));
        vec!["feu".to_string()]
    };
    let out = advanced_accept(
        &rm,
        &r[0..=2],
        &AdvancedArgs {
            postag_select: "V.P.*",
            lemma_select: "V.P.*",
            postag_from: "marker1",
            lemma_from: "marker1",
            new_lemma: "",
            postag_replace: None,
        },
        &synth,
    )
    .expect("kept");
    assert_eq!(replacement_values(&out), vec!["feu efectiu".to_string()]);
}

#[test]
fn token_scan_is_match_at_sentence_start_pins_the_java_walk() {
    let (_t, tokens) = build(&[
        spec("Al", &[("el", "DA0MS0")]),
        spec("cap", &[("cap", "NCMS000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    assert!(is_match_at_sentence_start(&r, 0));
    assert!(!is_match_at_sentence_start(&r, tokens[2].token().start()));
    let (_t2, tokens2) = build(&[
        spec("\u{00BF}", &[("\u{00BF}", "_QM_OPEN")]),
        spec("Al", &[("el", "DA0MS0")]),
        spec("cap", &[("cap", "NCMS000")]),
    ]);
    let r2 = refs(&tokens2);
    assert!(is_match_at_sentence_start(&r2, 0));
    assert!(!is_match_at_sentence_start(&r2, tokens2[2].token().start()));
}

#[test]
fn composite_postag_splices_a_and_b_capture_groups() {
    assert_eq!(
        composite_postag(
            "V(...)..(..)",
            "PP(.).(.)...",
            "VMIP3S00",
            "PP1CS000",
            r"V\a1\b1\b2\a2"
        ),
        "VMIP1S00"
    );
    assert_eq!(
        composite_postag("V.P.*", "V.IP(..)..", "VMP00SM", "VAIP3S00", r"V.IS\b100"),
        "V.IS3S00"
    );
    assert_eq!(
        composite_postag("X.*", "Y.*", "VMIP3S00", "VAIP3S00", "V."),
        "V.",
        "no full match on either side leaves the template untouched"
    );
}

#[test]
fn remove_suggestions_drops_full_matches_and_suppresses_when_empty() {
    let rm = match_with_replacements("R", 0, 3, "vermells", &["roigs", "roig", "roges"]);
    let out = remove_suggestions_accept(&rm, "roigs").expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["roig".to_string(), "roges".to_string()]
    );
    let all = match_with_replacements("R", 0, 3, "x", &["roigs", "roig"]);
    assert!(remove_suggestions_accept(&all, "roigs|roig").is_none());
    let upper = match_with_replacements("R", 0, 3, "x", &["ROIGS", "roig"]);
    let out = remove_suggestions_accept(&upper, "roigs").expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["ROIGS".to_string(), "roig".to_string()],
        "UNICODE_CASE without IGNORECASE stays case-sensitive"
    );
    let invalid = match_with_replacements("R", 0, 3, "x", &["roigs"]);
    assert!(remove_suggestions_accept(&invalid, "[").is_some());
}

#[test]
fn whitespace_check_suppresses_only_on_the_exact_narrow_space() {
    let (text, tokens) = build(&[
        spec("3", &[("3", "DN100000")]),
        spec("km", &[("km", "Y")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let rm = make_match("ESPAI_FI", tokens[1].token().start(), 4, &text);
    assert!(
        whitespace_check_accept(&rm, &text, &r, &[1, 2], "\u{2006}", 2).is_some(),
        "a plain space is not the narrow no-break space"
    );
    assert!(
        whitespace_check_accept(&rm, &text, &r, &[1, 2], "\u{2006}", 3).is_some(),
        "out-of-range positions keep the match"
    );
    let narrow_text = "3\u{2006}km.";
    let narrow_tokens = vec![
        sent_start_atr(),
        atr_at("3", 0, "3", "DN100000"),
        atr_at("km", 4, "km", "Y"),
    ];
    let nr = refs(&narrow_tokens);
    let rm2 = make_match("ESPAI_FI", 0, 6, narrow_text);
    assert!(whitespace_check_accept(&rm2, narrow_text, &nr, &[1, 2], "\u{2006}", 2).is_none());
    let nbsp_text = "3\u{00A0}km.";
    let nbsp_tokens = vec![
        sent_start_atr(),
        atr_at("3", 0, "3", "DN100000"),
        atr_at("km", 3, "km", "Y"),
    ];
    let br = refs(&nbsp_tokens);
    let rm3 = make_match("ESPAI_FI", 0, 5, nbsp_text);
    assert!(whitespace_check_accept(&rm3, nbsp_text, &br, &[1, 2], "\u{2006}", 2).is_some());
}

#[test]
fn check_postags_keeps_only_suggestions_whose_tokens_match() {
    let tag = |word: &str| -> Vec<AnalyzedTokenReadings> {
        let tag = match word {
            "va" => "VAIP3S00",
            "fer" | "dur" => "VMN0000",
            "menja" => "VMIP3S00",
            _ => "",
        };
        vec![
            AnalyzedTokenReadings::new(AnalyzedToken::new(word, 0, word.len())).with_readings(
                vec![
                    AnalyzedToken::new(word, 0, word.len())
                        .with_lemma(word)
                        .with_pos_tags(vec![tag.to_string()]),
                ],
            ),
        ]
    };
    let rm = match_with_replacements(
        "VA_INFINITIU_SEPARAR",
        0,
        5,
        "vafer",
        &["va fer", "va menja", "vafer"],
    );
    let out = check_postags_accept(&rm, "VAI.*,V.N.*", &tag).expect("kept");
    assert_eq!(replacement_values(&out), vec!["va fer".to_string()]);
    let none = match_with_replacements("R", 0, 5, "vafer", &["va menja"]);
    assert!(check_postags_accept(&none, "VAI.*,V.N.*", &tag).is_none());
    assert!(check_postags_accept(&rm, "", &tag).is_some());
}

#[test]
fn convert_sentence_case_all_uppercase_sentence() {
    let (text, tokens) = build(&[
        spec("QU\u{00c8}", &[("qu\u{00e8}", "PD3CS000")]),
        spec("\u{00c9}S", &[("ser", "VSIP3S00")]),
        spec("TOT", &[("tot", "PI0MS000")]),
        spec("AIX\u{00d2}", &[("aix\u{00f2}", "PD3NS000")]),
        spec("?", &[]),
    ]);
    let r = refs(&tokens);
    let start = tokens[1].token().start();
    let rm = make_match(
        "CA_ALL_UPPERCASE",
        start,
        tokens[4].token().end() - start,
        &text,
    );
    let out = convert_sentence_case_accept(&rm, &r, &[1, 2, 3, 4]).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["Qu\u{00e8} \u{00e9}s tot aix\u{00f2}".to_string()],
        "grammar.xml CA_ALL_UPPERCASE correction"
    );
    let (text2, tokens2) = build(&[
        spec("Qu\u{00e8}", &[("qu\u{00e8}", "PD3CS000")]),
        spec("\u{00e9}s", &[("ser", "VSIP3S00")]),
        spec("tot", &[("tot", "PI0MS000")]),
        spec("aix\u{00f2}", &[("aix\u{00f2}", "PD3NS000")]),
        spec("?", &[]),
    ]);
    let r2 = refs(&tokens2);
    let rm2 = make_match(
        "CA_ALL_UPPERCASE",
        tokens2[1].token().start(),
        tokens2[4].token().end() - tokens2[1].token().start(),
        &text2,
    );
    assert!(
        convert_sentence_case_accept(&rm2, &r2, &[1, 2, 3, 4]).is_none(),
        "already sentence-case text produces no change"
    );
}

#[test]
fn text_to_number_pins_the_grammar_corrections() {
    let number_case = |words: &[&str]| -> String {
        let specs: Vec<Spec> = words.iter().map(|w| spec(w, &[])).collect();
        let (_t, tokens) = build(&specs);
        let r = refs(&tokens);
        let positions: Vec<usize> = (1..=words.len()).collect();
        let rm = make_match(
            "NOMBRES_NO_LLETRES",
            tokens[1].token().start(),
            tokens[words.len()].token().end() - tokens[1].token().start(),
            "",
        );
        let out = text_to_number_accept(&rm, &r, &positions).expect("kept");
        replacement_values(&out).last().unwrap().clone()
    };
    assert_eq!(number_case(&["quinze"]), "15");
    assert_eq!(number_case(&["dos-cents", "quinze"]), "215");
    assert_eq!(number_case(&["d\u{00ed}huit"]), "18");
    assert_eq!(
        number_case(&["dos", "coma", "quatre", "per", "cent"]),
        "2,4\u{202F}%"
    );
    assert_eq!(
        number_case(&["dos", "i", "mig", "per", "cent"]),
        "2,5\u{202F}%"
    );
    assert_eq!(
        number_case(&["dos", "coma", "zero", "cinc", "per", "cent"]),
        "2,05\u{202F}%"
    );
    assert_eq!(
        number_case(&[
            "dos",
            "coma",
            "zero",
            "cinquanta",
            "i",
            "sis",
            "per",
            "cent"
        ]),
        "2,056\u{202F}%"
    );
    assert_eq!(
        number_case(&["cent", "cinquanta", "per", "cent"]),
        "150\u{202F}%"
    );
    assert_eq!(number_case(&["quinze", "per", "cent"]), "15\u{202F}%");
}

#[test]
fn advanced_synthesizer_marker2_marker1_and_composite_postag() {
    let (text, tokens) = build(&[
        spec("passat", &[("passat", "NCMS000")]),
        spec("s'", &[("se", "PP3CN000")]),
        spec("ha", &[("haver", "VAIP3S00")]),
        spec("fet", &[("fer", "VMP00SM")]),
        spec("efectiu", &[("efectiu", "AQ0MS0")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let pattern_tokens = &r[1..=4];
    let rm = match_with_replacements(
        "HA_APROVAT_VA_APROVAR",
        tokens[2].token().start(),
        "s' ha fet".len(),
        &text,
        &["es va fer", "es {suggestion}"],
    );
    let synth = |lemma: &str, postag: &str| {
        assert_eq!((lemma, postag), ("fer", "V.IS3S00"));
        vec!["feu".to_string()]
    };
    let out = advanced_accept(
        &rm,
        pattern_tokens,
        &AdvancedArgs {
            postag_select: "V.IP(..)..",
            lemma_select: "V.P.*",
            postag_from: "marker1",
            lemma_from: "marker2",
            new_lemma: "",
            postag_replace: Some(r"V.IS\b100"),
        },
        &synth,
    )
    .expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["es va fer".to_string(), "es feu".to_string()]
    );
}

#[test]
fn advanced_synthesizer_noun_to_verb_and_null_lemma_suppression() {
    assert_eq!(
        get_verb_from_noun("Instal\u{00b7}laci\u{00f3}"),
        Some("instal\u{00b7}lar".to_string())
    );
    assert_eq!(get_verb_from_noun("reuni\u{00f3}"), None);
    assert_eq!(get_verb_from_noun("formaci\u{00f3}"), None);
    let (text, tokens) = build(&[
        spec("realitzar", &[("realitzar", "VMIP3P00")]),
        spec("la", &[("el", "DA0FS0")]),
        spec(
            "instal\u{00b7}laci\u{00f3}",
            &[("instal\u{00b7}laci\u{00f3}", "NCFS000")],
        ),
        spec("del", &[("de", "SPS00")]),
        spec("videoporter", &[("videoporter", "NCMS000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let rm = match_with_replacements(
        "REALITZAR_LA_INSTALLACIO_DE",
        tokens[1].token().start(),
        tokens[4].token().end() - tokens[1].token().start(),
        &text,
        &["{suggestion} el"],
    );
    let synth = |lemma: &str, postag: &str| {
        assert_eq!((lemma, postag), ("instal\u{00b7}lar", "VMIP3P00"));
        vec!["instal\u{00b7}lar".to_string()]
    };
    let out = advanced_accept(
        &rm,
        &r[1..=4],
        &AdvancedArgs {
            postag_select: "V(.*)",
            lemma_select: "N.*",
            postag_from: "1",
            lemma_from: "3",
            new_lemma: "_NounToVerb",
            postag_replace: Some(r"V\b1"),
        },
        &synth,
    )
    .expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["instal\u{00b7}lar el".to_string()],
        "grammar.xml REALITZAR_LA_INSTALLACIO_DE correction"
    );
    let (text2, tokens2) = build(&[
        spec("realitzar", &[("realitzar", "VMIP3P00")]),
        spec("la", &[("el", "DA0FS0")]),
        spec("reuni\u{00f3}", &[("reuni\u{00f3}", "NCFS000")]),
        spec("del", &[("de", "SPS00")]),
        spec(".", &[]),
    ]);
    let r2 = refs(&tokens2);
    let rm2 = match_with_replacements(
        "REALITZAR_LA_INSTALLACIO_DE",
        tokens2[1].token().start(),
        10,
        &text2,
        &["{suggestion} el"],
    );
    assert!(
        advanced_accept(
            &rm2,
            &r2[1..=4],
            &AdvancedArgs {
                postag_select: "V(.*)",
                lemma_select: "N.*",
                postag_from: "1",
                lemma_from: "3",
                new_lemma: "_NounToVerb",
                postag_replace: Some(r"V\b1"),
            },
            &synth
        )
        .is_none(),
        "a noun without a verb entry suppresses the match"
    );
}

#[test]
fn advanced_synthesizer_literal_new_lemma_and_empty_synthesis_keeps() {
    let (text, tokens) = build(&[
        spec("ha", &[("haver", "VAIP3S00")]),
        spec("donat", &[("donar", "VMP00SM")]),
        spec("temps", &[("temps", "NCMS000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let rm = match_with_replacements("R", tokens[1].token().start(), 10, &text, &["original"]);
    let synth = |lemma: &str, postag: &str| {
        assert_eq!((lemma, postag), ("tenir", "VAIP3S00"));
        vec!["t\u{00e9}".to_string()]
    };
    let out = advanced_accept(
        &rm,
        &r[1..=3],
        &AdvancedArgs {
            postag_select: "V.IP.*",
            lemma_select: "V.P.*",
            postag_from: "1",
            lemma_from: "2",
            new_lemma: "tenir",
            postag_replace: None,
        },
        &synth,
    )
    .expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["original".to_string(), "t\u{00e9}".to_string()]
    );
    let empty = |_lemma: &str, _postag: &str| Vec::<String>::new();
    let kept = advanced_accept(
        &rm,
        &r[1..=3],
        &AdvancedArgs {
            postag_select: "V.IP.*",
            lemma_select: "V.P.*",
            postag_from: "1",
            lemma_from: "2",
            new_lemma: "tenir",
            postag_replace: None,
        },
        &empty,
    )
    .expect("kept");
    assert_eq!(replacement_values(&kept), vec!["original".to_string()]);
}

#[test]
fn synthesize_with_da_sentence_start_corrections() {
    let (text, tokens) = build(&[
        spec("a", &[("a", "SPS00")]),
        spec("el", &[("el", "DA0MS0")]),
        spec("camions", &[("cami\u{00f3}", "NCMP000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "CONCORDANCES_DET_NOM",
        tokens[1].token().start(),
        tokens[3].token().end() - tokens[1].token().start(),
        &text,
    );
    let synth_tagged = |lemma: &str, regexp: &str| {
        assert_eq!((lemma, regexp), ("cami\u{00f3}", "N.*"));
        vec![
            ("NCMS000".to_string(), "cami\u{00f3}".to_string()),
            ("NCMP000".to_string(), "camions".to_string()),
        ]
    };
    let out = da_accept(
        &rm,
        &r,
        &[1, 2, 3],
        &DaArgs {
            lemma_from: "3",
            lemma_select: "N.*",
            preposition_from: "1",
            synth_all_forms: true,
        },
        &synth_tagged,
    )
    .expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["Als camions".to_string(), "Al cami\u{00f3}".to_string()],
        "grammar.xml CONCORDANCES_DET_NOM corrections Als camions|Al cami\u{00f3}"
    );
}

#[test]
fn synthesize_with_da_without_preposition_keeps_lowercase() {
    let (text, tokens) = build(&[
        spec("Porta", &[("portar", "VMIP3S00")]),
        spec("el", &[("el", "DA0MS0")]),
        spec("camions", &[("cami\u{00f3}", "NCMP000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "CONCORDANCES_DET_NOM",
        tokens[2].token().start(),
        tokens[3].token().end() - tokens[2].token().start(),
        &text,
    );
    let synth_tagged = |_lemma: &str, _regexp: &str| {
        vec![
            ("NCMS000".to_string(), "cami\u{00f3}".to_string()),
            ("NCMP000".to_string(), "camions".to_string()),
        ]
    };
    let out = da_accept(
        &rm,
        &r,
        &[1, 2, 3],
        &DaArgs {
            lemma_from: "3",
            lemma_select: "N.*",
            preposition_from: "",
            synth_all_forms: true,
        },
        &synth_tagged,
    )
    .expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["els camions".to_string(), "el cami\u{00f3}".to_string()]
    );
    let no_reading = da_accept(
        &rm,
        &r,
        &[1, 2, 3],
        &DaArgs {
            lemma_from: "3",
            lemma_select: "A.*",
            preposition_from: "",
            synth_all_forms: true,
        },
        &synth_tagged,
    )
    .expect("kept");
    assert!(
        replacement_values(&no_reading).is_empty(),
        "a missing reading for lemmaSelect keeps the match without new suggestions"
    );
}

#[test]
fn synthesize_with_any_determiner_aquell_camions() {
    let (text, tokens) = build(&[
        spec("Porta", &[("portar", "VMIP3S00")]),
        spec("aquell", &[("aquell", "DI0MS0")]),
        spec("camions", &[("cami\u{00f3}", "NCMP000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "CONCORDANCES_DET_NOM",
        tokens[3].token().start(),
        tokens[3].token().token().len(),
        &text,
    );
    let synth_tagged = |lemma: &str, _regexp: &str| {
        assert_eq!(lemma, "cami\u{00f3}");
        vec![
            ("NCMS000".to_string(), "cami\u{00f3}".to_string()),
            ("NCMP000".to_string(), "camions".to_string()),
        ]
    };
    let synth_regexp = |lemma: &str, postag: &str| match postag {
        "DI.[CM]S." => {
            assert_eq!(lemma, "aquell");
            vec!["aquell".to_string()]
        }
        "DI.[CM]P." => vec!["aquells".to_string()],
        _ => vec![],
    };
    let out = any_det_accept(&rm, &r, "N.*", true, &synth_tagged, &synth_regexp).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec![
            "aquells camions".to_string(),
            "aquell cami\u{00f3}".to_string()
        ],
        "grammar.xml correction aquells camions|aquell cami\u{00f3}"
    );
    assert_eq!(out.offset(), tokens[2].token().start());
    assert_eq!(out.offset() + out.length(), tokens[3].token().end());
}

#[test]
fn synthesize_with_any_determiner_keeps_the_between_quote() {
    let (text, tokens) = build(&[
        spec("Farem", &[("fer", "VMIF1P00")]),
        spec("una", &[("un", "DI0FS0")]),
        spec("\"", &[("\"", "_QM_OPEN")]),
        spec("arreplec", &[("arreplec", "NCMS000")]),
        spec("de", &[("de", "SPS00")]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "CONCORDANCES_DET_NOM",
        tokens[4].token().start(),
        tokens[4].token().token().len(),
        &text,
    );
    let synth_tagged = |_lemma: &str, _regexp: &str| {
        vec![
            ("NCMS000".to_string(), "arreplec".to_string()),
            ("NCMP000".to_string(), "arreplecs".to_string()),
        ]
    };
    let synth_regexp = |lemma: &str, postag: &str| match postag {
        "DI.[CM]S." => {
            assert_eq!(lemma, "un");
            vec!["una".to_string()]
        }
        "DI.[CM]P." => vec!["uns".to_string()],
        _ => vec![],
    };
    let out = any_det_accept(&rm, &r, "N.*", true, &synth_tagged, &synth_regexp).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["una \"arreplec".to_string(), "uns \"arreplecs".to_string()],
        "grammar.xml correction uns \"arreplecs keeps the opening quote between determiner and noun"
    );
    assert_eq!(out.offset(), tokens[2].token().start());
}

#[test]
fn donar_temps_simple_present() {
    let (text, tokens) = build(&[
        spec("No", &[("no", "RN")]),
        spec("em", &[("em", "PP1CS000")]),
        spec("d\u{00f3}na", &[("donar", "VMIP3S00")]),
        spec("temps", &[("temps", "NCMS000")]),
        spec("de", &[("de", "SPS00")]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "DONAR_TEMPS",
        tokens[2].token().start(),
        tokens[4].token().end() - tokens[2].token().start(),
        &text,
    );
    let synth_plain = |lemma: &str, postag: &str| match (lemma, postag) {
        ("haver", "VAIP3S00") => vec!["ha".to_string()],
        ("tenir", "VMIP1S00") => vec!["tinc".to_string()],
        _ => vec![],
    };
    let out = donar_temps_accept(&rm, &r, &synth_plain).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["hi ha temps".to_string(), "tinc temps".to_string()],
        "grammar.xml DONAR_TEMPS correction"
    );
    assert_eq!(out.offset(), tokens[2].token().start());
    assert_eq!(out.offset() + out.length(), tokens[4].token().end());
}

#[test]
fn donar_temps_with_auxiliary_verb() {
    let (text, tokens) = build(&[
        spec("No", &[("no", "RN")]),
        spec("m'", &[("em", "PP1CS000")]),
        spec("ha", &[("haver", "VAIP3S00")]),
        spec("donat", &[("donar", "VMP00SM0")]),
        spec("temps", &[("temps", "NCMS000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "DONAR_TEMPS",
        tokens[2].token().start(),
        tokens[5].token().end() - tokens[2].token().start(),
        &text,
    );
    let synth_plain = |lemma: &str, postag: &str| match (lemma, postag) {
        ("haver", "VAP00SM0") => vec!["hagut".to_string()],
        ("haver", "VAIP1S00") => vec!["he".to_string()],
        ("tenir", "VMP00SM0") => vec!["tingut".to_string()],
        _ => vec![],
    };
    let out = donar_temps_accept(&rm, &r, &synth_plain).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec![
            "hi ha hagut temps".to_string(),
            "he tingut temps".to_string()
        ],
        "grammar.xml DONAR_TEMPS correction for m'ha donat temps"
    );
}

#[test]
fn donar_temps_without_donar_suppresses() {
    let (text, tokens) = build(&[
        spec("em", &[("em", "PP1CS000")]),
        spec("d\u{00f3}na", &[("donarx", "VMIP3S00")]),
        spec("temps", &[("temps", "NCMS000")]),
    ]);
    let r = refs(&tokens);
    let rm = make_match("DONAR_TEMPS", tokens[1].token().start(), 12, &text);
    let synth_plain = |_lemma: &str, _postag: &str| vec!["ha".to_string()];
    assert!(donar_temps_accept(&rm, &r, &synth_plain).is_none());
}

#[test]
fn anar_a_ho_vaig_a_saber_corrections() {
    let (text, tokens) = build(&[
        spec("Com", &[]),
        spec("ho", &[("ho", "PP3CN000")]),
        spec_gv("vaig", &[("anar", "VAIP1S00")]),
        spec_gv("a", &[("a", "SPS00")]),
        spec_gv("saber", &[("saber", "VMN0000")]),
        spec("!", &[]),
    ]);
    let r = refs(&tokens);
    let rm = match_with_replacements(
        "ANAR_A_INFINITIU",
        tokens[2].token().start(),
        tokens[5].token().end() - tokens[2].token().start(),
        &text,
        &["ho he de saber"],
    );
    let synth_regexp = |lemma: &str, postag: &str| match (lemma, postag) {
        ("saber", "V[MS]IF1S00") => vec!["sabr\u{00e9}".to_string()],
        ("saber", "V[MS]IP1S00") => vec!["s\u{00e9}".to_string()],
        _ => vec![],
    };
    let out = anar_a_accept(&rm, &r, &synth_regexp).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec![
            "ho he de saber".to_string(),
            "ho sabr\u{00e9}".to_string(),
            "ho s\u{00e9}".to_string()
        ],
        "grammar.xml ANAR_A_INFINITIU correction"
    );
    assert_eq!(out.offset(), tokens[2].token().start());
    assert_eq!(out.offset() + out.length(), tokens[5].token().end());
}

#[test]
fn anar_a_darrere_pronouns() {
    let tokens = vec![
        sent_start_atr(),
        atr_at_gv("Vaig", 0, "anar", "VAIP1S00"),
        atr_at_gv("a", 6, "a", "SPS00"),
        atr_at_gv("dir", 8, "dir", "VMN0000"),
        atr_at("-li", 11, "-li", "PP3CN000"),
        atr_at("que", 15, "que", "CS"),
    ];
    let r = refs(&tokens);
    let rm = make_match("ANAR_A_INFINITIU", 0, 14, "Vaig a dir-li que");
    let synth_regexp = |lemma: &str, postag: &str| match (lemma, postag) {
        ("dir", "V[MS]IF1S00") => vec!["dir\u{00e9}".to_string()],
        ("dir", "V[MS]IP1S00") => vec!["dic".to_string()],
        _ => vec![],
    };
    let out = anar_a_accept(&rm, &r, &synth_regexp).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["Li dir\u{00e9}".to_string(), "Li dic".to_string()],
        "grammar.xml correction Li dire|Li dic"
    );
    assert_eq!(out.offset(), 0);
    assert_eq!(out.length(), 14);
}

#[test]
fn anar_a_without_inflected_verb_suppresses() {
    let (text, tokens) = build(&[
        spec("vaig", &[("vaig", "NCMS000")]),
        spec("a", &[("a", "SPS00")]),
        spec("saber", &[("saber", "VMN0000")]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "ANAR_A_INFINITIU",
        tokens[1].token().start(),
        tokens[3].token().end() - tokens[1].token().start(),
        &text,
    );
    let synth_regexp = |_lemma: &str, _postag: &str| vec!["sabr\u{00e9}".to_string()];
    assert!(anar_a_accept(&rm, &r, &synth_regexp).is_none());
}

#[test]
fn verbs_helper_walks_back_over_adverbs_and_verbs_until_a_dicendi_verb() {
    let (_text, tokens) = build(&[
        spec("Diu", &[("dir", "VMIP3S00")]),
        spec("molt", &[("molt", "RG")]),
        spec("menja", &[("menjar", "VMIP3S00")]),
        spec("coses", &[("cosa", "NCMP000")]),
    ]);
    let r = refs(&tokens);
    assert!(is_verb_dicendi_before(&r, 2), "molt (RG) then Diu (dir)");
    assert!(is_verb_dicendi_before(&r, 3), "menja then molt then Diu");
    assert!(!is_verb_dicendi_before(&r, 4), "coses blocks the walk");
    let (_text, tokens) = build(&[
        spec("menja", &[("menjar", "VMIP3S00")]),
        spec("molt", &[("molt", "RG")]),
    ]);
    let r = refs(&tokens);
    assert!(!is_verb_dicendi_before(&r, 2), "menjar is no dicendi verb");
    assert!(!is_verb_dicendi_before(&r, 0));
}

#[test]
fn donarseli_be_davant_with_dicendi_que_cancellation() {
    let (text, tokens) = build(&[
        spec("Diu", &[("dir", "VMIP3S00")]),
        spec("que", &[("que", "CS")]),
        spec("no", &[("no", "RN")]),
        spec("se", &[("se", "PP3CN000")]),
        spec("li", &[("li", "PP3CSD00")]),
        spec_gv("donen", &[("donar", "VMIP3P00")]),
        spec("bé", &[("bé", "RG")]),
        spec("les", &[("el", "DA3FP000")]),
        spec("matemàtiques", &[("matemàtica", "NCMP000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "DONARSELI_BE",
        tokens[3].token().start(),
        tokens[7].token().end() - tokens[3].token().start(),
        &text,
    );
    let synth_plain = |lemma: &str, postag: &str| match (lemma, postag) {
        ("tenir", "VMIP3S00") => vec!["té".to_string()],
        ("fer", "VMIP3S00") => vec!["fa".to_string()],
        ("sortir", "VMIP3S00") => vec!["surt".to_string()],
        ("anar", "VMIP3P00") => vec!["van".to_string()],
        ("sortir", "VMIP3P00") => vec!["surten".to_string()],
        _ => vec![],
    };
    let out = donarseli_be_accept(&rm, &r, &synth_plain).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec![
            "no té traça per a".to_string(),
            "no fa bé".to_string(),
            "no se'n surt en".to_string(),
            "no li van bé".to_string(),
            "no li surten bé".to_string(),
        ],
        "grammar.xml DONARSELI_BE correction for Diu que no se li donen bé"
    );
    assert_eq!(out.offset(), tokens[3].token().start());
    assert_eq!(out.offset() + out.length(), tokens[7].token().end());
}

#[test]
fn donarseli_be_que_accent_at_sentence_start() {
    let (text, tokens) = build(&[
        spec("Què", &[("què", "PD3CS000")]),
        spec("se", &[("se", "PP3CN000")]),
        spec("'m", &[("em", "PP3CSD00")]),
        spec_gv("donava", &[("donar", "VMII3S00")]),
        spec("millor", &[("millor", "RG")]),
        spec("?", &[]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "DONARSELI_BE",
        tokens[1].token().start(),
        tokens[5].token().end() - tokens[1].token().start(),
        &text,
    );
    let synth_plain = |lemma: &str, postag: &str| match (lemma, postag) {
        ("tenir", "VMII3S00") => vec!["tenia".to_string()],
        ("fer", "VMII3S00") => vec!["feia".to_string()],
        ("sortir", "VMII3S00") => vec!["sortia".to_string()],
        ("anar", "VMII3S00") => vec!["anava".to_string()],
        _ => vec![],
    };
    let out = donarseli_be_accept(&rm, &r, &synth_plain).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec![
            "En què tenia traça".to_string(),
            "Què feia millor".to_string(),
            "En què me'n sortia".to_string(),
            "Què m'anava millor".to_string(),
            "Què em sortia millor".to_string(),
        ],
        "grammar.xml DONARSELI_BE correction for Què se'm donava millor"
    );
}

#[test]
fn donarseli_be_a_ells_with_multitoken_verb() {
    let (text, tokens) = build(&[
        spec("Eren", &[("ser", "VAII3P00")]),
        spec("coses", &[("cosa", "NCMP000")]),
        spec("que", &[("que", "CS")]),
        spec("a", &[("a", "SPS00")]),
        spec("ells", &[("ell", "PD3MP000")]),
        spec("no", &[("no", "RN")]),
        spec("se", &[("se", "PP3CN000")]),
        spec("'ls", &[("els", "PP3CP000")]),
        spec_gv("havien", &[("haver", "VAII3P00")]),
        spec_gv("donat", &[("donar", "VMP00SM0")]),
        spec("mai", &[("mai", "RG")]),
        spec("bé", &[("bé", "RG")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "DONARSELI_BE",
        tokens[3].token().start(),
        tokens[12].token().end() - tokens[3].token().start(),
        &text,
    );
    let synth_plain = |lemma: &str, postag: &str| match (lemma, postag) {
        ("haver", "VAII3P00") => vec!["havien".to_string()],
        ("tenir", "VMP00SM0") => vec!["tingut".to_string()],
        ("fer", "VMP00SM0") => vec!["fet".to_string()],
        ("sortir", "VMP00SM0") => vec!["sortit".to_string()],
        ("anar", "VMP00SM0") => vec!["anat".to_string()],
        _ => vec![],
    };
    let out = donarseli_be_accept(&rm, &r, &synth_plain).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec![
            "en què no havien tingut mai traça".to_string(),
            "que no havien fet mai bé".to_string(),
            "en què no se n'havien sortit".to_string(),
            "que a ells no els havien anat mai bé".to_string(),
            "que a ells no els havien sortit mai bé".to_string(),
        ],
        "grammar.xml DONARSELI_BE correction for que a ells no se'ls havien donat mai bé"
    );
    assert_eq!(out.offset(), tokens[3].token().start());
}

#[test]
fn donarseli_be_darrere_clitics() {
    let tokens = vec![
        sent_start_atr(),
        atr_at_gv("Continuarà", 0, "continuar", "VMIF3S00"),
        atr_at_gv("donant", 12, "donar", "VMG0000"),
        atr_at("-se", 18, "se", "PP3CN000"),
        atr_at("-li", 21, "li", "PP3CSD00"),
        atr_at("bé", 25, "bé", "RG"),
    ];
    let r = refs(&tokens);
    let rm = make_match("DONARSELI_BE", 0, 28, "Continuarà donant-se-li bé");
    let synth_plain = |lemma: &str, postag: &str| match (lemma, postag) {
        ("continuar", "VMIF3S00") => vec!["continuarà".to_string()],
        ("tenir", "VMG0000") => vec!["tenint".to_string()],
        ("fer", "VMG0000") => vec!["fent".to_string()],
        ("sortir", "VMG0000") => vec!["sortint".to_string()],
        ("anar", "VMG0000") => vec!["anant".to_string()],
        _ => vec![],
    };
    let out = donarseli_be_accept(&rm, &r, &synth_plain).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec![
            "Hi continuarà tenint traça".to_string(),
            "Ho continuarà fent bé".to_string(),
            "Continuarà sortint-se'n".to_string(),
            "Continuarà anant-li bé".to_string(),
            "Continuarà sortint-li bé".to_string(),
        ],
        "grammar.xml DONARSELI_BE correction for Continuarà donant-se-li bé"
    );
}

#[test]
fn donarseli_be_mai_no_malament() {
    let (text, tokens) = build(&[
        spec("Mai", &[("mai", "RG")]),
        spec("no", &[("no", "RN")]),
        spec("se", &[("se", "PP3CN000")]),
        spec("li", &[("li", "PP3CSD00")]),
        spec_gv("ha", &[("haver", "VAIP3S00")]),
        spec_gv("donat", &[("donar", "VMP00SM0")]),
        spec("malament", &[("malament", "RG")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "DONARSELI_BE",
        tokens[1].token().start(),
        tokens[7].token().end() - tokens[1].token().start(),
        &text,
    );
    let synth_plain = |lemma: &str, postag: &str| match (lemma, postag) {
        ("haver", "VAIP3S00") => vec!["ha".to_string()],
        ("tenir", "VMP00SM0") => vec!["tingut".to_string()],
        ("fer", "VMP00SM0") => vec!["fet".to_string()],
        ("sortir", "VMP00SM0") => vec!["sortit".to_string()],
        ("anar", "VMP00SM0") => vec!["anat".to_string()],
        _ => vec![],
    };
    let out = donarseli_be_accept(&rm, &r, &synth_plain).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec![
            "Hi ha tingut traça".to_string(),
            "Mai no ho ha fet malament".to_string(),
            "Se n'ha sortit".to_string(),
            "Mai no li ha anat malament".to_string(),
            "Mai no li ha sortit malament".to_string(),
        ],
        "grammar.xml DONARSELI_BE correction for Mai no se li ha donat malament"
    );
}

#[test]
fn donarseli_be_el_ballet_right_context() {
    let (text, tokens) = build(&[
        spec("Al", &[("a", "SPS00")]),
        spec("seu", &[("seu", "DP3CS000")]),
        spec("fill", &[("fill", "NCMS000")]),
        spec("se", &[("se", "PP3CN000")]),
        spec("li", &[("li", "PP3CSD00")]),
        spec_gv("dona", &[("donar", "VMIP3S00")]),
        spec("molt", &[("molt", "RG")]),
        spec("bé", &[("bé", "RG")]),
        spec("el", &[("el", "DA0MS0")]),
        spec("ballet", &[("ballet", "NCMS000")]),
        spec(".", &[]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "DONARSELI_BE",
        tokens[4].token().start(),
        tokens[9].token().end() - tokens[4].token().start(),
        &text,
    );
    let synth_plain = |lemma: &str, postag: &str| match (lemma, postag) {
        ("tenir", "VMIP3S00") => vec!["té".to_string()],
        ("fer", "VMIP3S00") => vec!["fa".to_string()],
        ("sortir", "VMIP3S00") => vec!["surt".to_string()],
        ("anar", "VMIP3S00") => vec!["va".to_string()],
        _ => vec![],
    };
    let out = donarseli_be_accept(&rm, &r, &synth_plain).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec![
            "té molta traça per al".to_string(),
            "fa molt bé el".to_string(),
            "se'n surt en el".to_string(),
            "li va molt bé el".to_string(),
            "li surt molt bé el".to_string(),
        ],
        "grammar.xml DONARSELI_BE correction for se li dona molt bé el ballet"
    );
    assert_eq!(out.offset() + out.length(), tokens[9].token().end());
}

#[test]
fn donarseli_be_el_que_suppresses_traca_and_surto() {
    let (text, tokens) = build(&[
        spec("És", &[("ser", "VSIP3S00")]),
        spec("un", &[("un", "DI0MS0")]),
        spec("alumne", &[("alumne", "NCMS000")]),
        spec("que", &[("que", "CS")]),
        spec("se", &[("se", "PP3CN000")]),
        spec("li", &[("li", "PP3CSD00")]),
        spec_gv("donen", &[("donar", "VMIP3P00")]),
        spec("bé", &[("bé", "RG")]),
        spec("les", &[("el", "DA3FP000")]),
        spec("matemàtiques", &[("matemàtica", "NCMP000")]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "DONARSELI_BE",
        tokens[5].token().start(),
        tokens[8].token().end() - tokens[5].token().start(),
        &text,
    );
    let synth_plain = |lemma: &str, postag: &str| match (lemma, postag) {
        ("fer", "VMIP3S00") => vec!["fa".to_string()],
        ("anar", "VMIP3P00") => vec!["van".to_string()],
        ("sortir", "VMIP3P00") => vec!["surten".to_string()],
        _ => vec![],
    };
    let out = donarseli_be_accept(&rm, &r, &synth_plain).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec![
            "fa bé".to_string(),
            "li van bé".to_string(),
            "li surten bé".to_string(),
        ],
        "grammar.xml DONARSELI_BE correction for alumne que se li donen bé"
    );
}

#[test]
fn donarseli_be_single_clitic_suppresses() {
    let (text, tokens) = build(&[
        spec("se", &[("se", "PP3CN000")]),
        spec_gv("dona", &[("donar", "VMIP3S00")]),
        spec("bé", &[("bé", "RG")]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "DONARSELI_BE",
        tokens[1].token().start(),
        tokens[3].token().end() - tokens[1].token().start(),
        &text,
    );
    let synth_plain = |_lemma: &str, _postag: &str| vec!["té".to_string()];
    assert!(donarseli_be_accept(&rm, &r, &synth_plain).is_none());
}
#[test]
fn diffs_splitter_preserves_every_character() {
    let original = "El lladre, escapant-se més tard.";
    let tokens = split_by_word(original);
    assert_eq!(tokens.concat(), original);
    assert_eq!(
        tokens,
        vec![
            "El", " ", "lladre", ",", " ", "escapant", "-", "se", " ", "més", " ", "tard", "."
        ]
    );
}

#[test]
fn diffs_apostrophe_only_change_is_filtered_out() {
    assert!(
        DiffsAsMatches::get_pseudo_matches("l'home va venir.", "l\u{2019}home va venir.")
            .is_empty()
    );
}

#[test]
fn diffs_sentence_start_insert_underlines_the_first_word() {
    let matches = DiffsAsMatches::get_pseudo_matches("va venir ahir.", "Ell va venir ahir.");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].from_pos(), 0);
    assert_eq!(matches[0].to_pos(), 2);
    assert_eq!(matches[0].replacement(), "Ell va");
}

#[test]
fn diffs_joined_match_replaces_the_changed_word() {
    let matches = DiffsAsMatches::get_pseudo_matches("Va venir ahir.", "Va marxar ahir.");
    let joined =
        DiffsAsMatches::get_joined_match(&matches, "Va venir ahir.", 0, 100).expect("joined");
    assert_eq!(joined.replacement(), "marxar");
    assert_eq!(joined.from_pos(), 3);
    assert_eq!(joined.to_pos(), 8);
}

#[test]
fn remote_rewrite_cached_gerundi_matches_grammar_correction() {
    let text = "El lladre va atracar dues joieries, escapant-se més tard amb un cotxe robat.";
    let sentence = AnalyzedSentence::new(text, 0, text.len());
    let offset = text.find(", escapant").unwrap();
    let rm = make_match(
        "GERUNDI_POSTERIORITAT",
        offset,
        ", escapant-se més tard".len(),
        text,
    );
    let out = remote_rewrite_accept(&rm, &sentence, false).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec![" i després va escapar-se".to_string()],
        "grammar.xml GERUNDI_POSTERIORITAT correction"
    );
    assert_eq!(out.offset(), offset);
    assert_eq!(
        out.offset() + out.length(),
        offset + ", escapant-se més tard".len()
    );
}

#[test]
fn remote_rewrite_cached_en_no_matches_grammar_correction() {
    let text = "En no tenir efectes pràctics, vam decidir deixar-ho córrer.";
    let sentence = AnalyzedSentence::new(text, 0, text.len());
    let rm = make_match(
        "EN_NO_INFINITIU_CAUSAL_REMOTE",
        0,
        "En no tenir".len(),
        text,
    );
    let out = remote_rewrite_accept(&rm, &sentence, false).expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["Com que no tenia".to_string()],
        "grammar.xml EN_NO_INFINITIU_CAUSAL_REMOTE correction"
    );
    assert_eq!(out.offset(), 0);
}

#[test]
fn remote_rewrite_nonzero_sentence_start_offsets_align() {
    let text = "El lladre va atracar dues joieries, escapant-se més tard amb un cotxe robat.";
    let sentence = AnalyzedSentence::new(text, 5, 5 + text.len());
    let local = text.find(", escapant").unwrap();
    let rm = make_match(
        "GERUNDI_POSTERIORITAT",
        5 + local,
        ", escapant-se més tard".len(),
        text,
    );
    let out = remote_rewrite_accept(&rm, &sentence, false).expect("kept");
    assert_eq!(out.offset(), 5 + local);
    assert_eq!(
        replacement_values(&out),
        vec![" i després va escapar-se".to_string()]
    );
}

#[test]
fn remote_rewrite_uncached_offline_keeps_and_suppresses() {
    let text = "Això no té res a veure amb el gerundi.";
    let sentence = AnalyzedSentence::new(text, 0, text.len());
    let rm = make_match("GERUNDI_POSTERIORITAT", 0, 4, text);
    let out = remote_rewrite_accept(&rm, &sentence, false).expect("kept unchanged");
    assert_eq!(out.offset(), 0);
    assert!(replacement_values(&out).is_empty());
    assert!(remote_rewrite_accept(&rm, &sentence, true).is_none());
}

#[test]
fn remote_rewrite_cached_hit_precedes_availability_and_long_sentences_return_empty() {
    assert_eq!(
        send_post_request(
            "El lladre va atracar dues joieries, escapant-se més tard amb un cotxe robat.",
            "GERUNDI_POSTERIORITAT"
        ),
        ">El lladre va atracar dues joieries i després va escapar-se amb un cotxe robat."
    );
    assert_eq!(trim_leading_and_trailing_spaces("  x\u{a0}"), "x");
    let server_url = Some("http://127.0.0.1:1");
    let long = "x".repeat(1201);
    assert_eq!(
        send_post_request_with_server_url(&long, "GERUNDI_POSTERIORITAT", server_url),
        ""
    );
    assert_eq!(
        send_post_request_with_server_url(
            "Frase sense cache.",
            "GERUNDI_POSTERIORITAT",
            server_url
        ),
        ""
    );
    assert_eq!(
        send_post_request_with_server_url("Frase sense cache.", "GERUNDI_POSTERIORITAT", None),
        ""
    );
}

#[test]
fn number_speller_spells_the_ca_sor_core_range() {
    assert_eq!(get_spelled_number("0"), "zero");
    assert_eq!(get_spelled_number("1"), "un");
    assert_eq!(get_spelled_number("18"), "divuit");
    assert_eq!(get_spelled_number("19"), "dinou");
    assert_eq!(get_spelled_number("21"), "vint-i-un");
    assert_eq!(get_spelled_number("feminine 21"), "vint-i-una");
    assert_eq!(get_spelled_number("24"), "vint-i-quatre");
    assert_eq!(get_spelled_number("feminine 22"), "vint-i-dues");
    assert_eq!(get_spelled_number("100"), "cent");
    assert_eq!(get_spelled_number("101"), "cent un");
    assert_eq!(get_spelled_number("feminine 101"), "cent una");
    assert_eq!(get_spelled_number("200"), "dos-cents");
    assert_eq!(get_spelled_number("feminine 200"), "dues-centes");
    assert_eq!(get_spelled_number("feminine 201"), "dues-centes una");
    assert_eq!(get_spelled_number("999"), "nou-cents noranta-nou");
    assert_eq!(get_spelled_number("1000"), "mil");
    assert_eq!(get_spelled_number("2000000"), "dos milions");
    assert_eq!(get_spelled_number("feminine 1000000"), "un milió");
    assert_eq!(get_spelled_number("feminine 2000001"), "dos milions una");
    assert_eq!(get_spelled_number("1000000000000"), "un bilió");
    assert_eq!(get_spelled_number("-5"), "menys cinc");
    assert_eq!(get_spelled_number("2k"), "dos mil");
    assert_eq!(get_spelled_number(""), "");
    assert_eq!(get_spelled_number("abc"), "");
}

#[test]
fn number_speller_filter_matches_the_grammar_examples() {
    let (text, tokens) = build(&[
        spec("24", &[("24", "DN100000")]),
        spec("anys", &[("any", "NCMS000")]),
    ]);
    let r = refs(&tokens);
    let rm = make_match("SPELLOUT_NUMBERS", tokens[1].token().start(), 2, &text);
    let out = number_speller_accept(&rm, &r, 1, "24", "masculine").expect("kept");
    assert_eq!(replacement_values(&out), vec!["Vint-i-quatre".to_string()]);

    let (text, tokens) = build(&[
        spec("22", &[("22", "DN100000")]),
        spec("dècades", &[("dècada", "NCFS000")]),
    ]);
    let r = refs(&tokens);
    let rm = make_match("SPELLOUT_NUMBERS", tokens[1].token().start(), 2, &text);
    let out = number_speller_accept(&rm, &r, 1, "22", "feminine").expect("kept");
    assert_eq!(replacement_values(&out), vec!["Vint-i-dues".to_string()]);

    let (text, tokens) = build(&[
        spec("2.000.000", &[("2.000.000", "DN100000")]),
        spec("d'anys", &[("de", "SPS00")]),
    ]);
    let r = refs(&tokens);
    let rm = make_match(
        "SPELLOUT_NUMBERS",
        tokens[1].token().start(),
        "2.000.000".len(),
        &text,
    );
    let out = number_speller_accept(&rm, &r, 1, "2.000.000", "masculine").expect("kept");
    assert_eq!(replacement_values(&out), vec!["Dos milions".to_string()]);
}

#[test]
fn number_speller_filter_capitalization_and_word_count_guard() {
    let (text, tokens) = build(&[
        spec("El", &[("el", "SENT_START")]),
        spec("201", &[("201", "DN100000")]),
        spec("cases", &[("case", "NCFP000")]),
    ]);
    let r = refs(&tokens);
    let rm = make_match("SPELLOUT_NUMBERS", tokens[2].token().start(), 3, &text);
    let out = number_speller_accept(&rm, &r, 2, "201", "feminine").expect("kept");
    assert_eq!(
        replacement_values(&out),
        vec!["Dues-centes una".to_string()],
        "previous token carries SENT_START, so the spelled number is capitalized"
    );

    let (text, tokens) = build(&[
        spec("999", &[("999", "DN100000")]),
        spec("anys", &[("any", "NCMS000")]),
    ]);
    let r = refs(&tokens);
    let rm = make_match("SPELLOUT_NUMBERS", tokens[1].token().start(), 3, &text);
    assert!(
        number_speller_accept(&rm, &r, 1, "999", "masculine").is_none(),
        "nou-cents noranta-nou has four words after hyphen splitting"
    );
}
