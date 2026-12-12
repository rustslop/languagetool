use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use og_core::{AnalyzedSentence, RuleMatch};
use og_rules::language_filter::{LanguageFilterCall, LanguageFilterHook};

use super::adjust_pronouns::accept_rule_match as adjust_pronouns_accept;
use super::adjust_verb_suggestions::{
    AdjustArgs, AdjustServices, accept_rule_match as adjust_verb_accept,
};
use super::advanced_synthesizer::{AdvancedArgs, accept_rule_match as advanced_synthesizer_accept};
use super::anar_a::accept_rule_match as anar_a_accept;
use super::ca_adapt::adapt_suggestion_ca;
use super::check_postags::accept_rule_match as check_postags_accept;
use super::convert_gender_number::{ConvertArgs, accept_rule_match as convert_accept};
use super::convert_sentence_case::accept_rule_match as convert_sentence_case_accept;
use super::determiner_suggest::{
    DaArgs, accept_synthesize_with_any_determiner as any_determiner_accept,
    accept_synthesize_with_da as da_accept,
};
use super::donar_temps::accept_rule_match as donar_temps_accept;
use super::donarseli_be::accept_rule_match as donarseli_be_accept;
use super::en_no_infinitiu::accept_rule_match as en_no_infinitiu_accept;
use super::number_speller::accept_rule_match as number_speller_accept;
use super::oblidarse_suggestions::accept_rule_match as oblidarse_accept;
use super::portar_gerundi::accept_rule_match as portar_gerundi_accept;
use super::portar_temps::accept_rule_match as adjust_portar_temps_accept;
use super::possessius_redundants::accept_rule_match as possessius_accept;
use super::que_inici::accept_rule_match as que_inici_accept;
use super::remote_rewrite::accept_rule_match as remote_rewrite_accept;
use super::remove_suggestions::accept_rule_match as remove_suggestions_accept;
use super::text_to_number::accept_rule_match as text_to_number_accept;
use super::token_scan::pattern_slice;
use super::whitespace_check::accept_rule_match as whitespace_check_accept;

pub struct CatalanPatternFilterHook {
    tagger: Option<Arc<crate::ca::tagger::CatalanTagger>>,
    ca_synth: Option<Arc<super::ca_synthesizer::CaSynthesizer>>,
}

fn arg<'a>(args: &'a HashMap<&'a str, String>, key: &str) -> &'a str {
    args.get(key).map(String::as_str).unwrap_or("")
}

fn offset_aligned_sentence_text(sentence: &AnalyzedSentence) -> Cow<'_, str> {
    let base = sentence.start();
    if base == 0 {
        return Cow::Borrowed(sentence.text());
    }
    Cow::Owned(format!("{}{}", " ".repeat(base), sentence.text()))
}

impl CatalanPatternFilterHook {
    pub fn new(
        tagger: Option<Arc<crate::ca::tagger::CatalanTagger>>,
        synthesizer: Option<Arc<og_rules::postponed_adjective::LangSynthesizer>>,
    ) -> Self {
        let ca_synth = synthesizer.as_ref().map(|synth| {
            let dir = crate::ca::tagger::ca_resource_dir()
                .unwrap_or_else(|| std::path::PathBuf::from("ca-resource-missing"));
            Arc::new(super::ca_synthesizer::CaSynthesizer::build(
                &dir,
                synth.clone(),
            ))
        });
        Self { tagger, ca_synth }
    }

    fn tag(&self, word: &str) -> Vec<og_core::AnalyzedTokenReadings> {
        self.tagger
            .as_ref()
            .map(|tagger| og_tagger::Tagger::tag(tagger.as_ref(), &[word]))
            .unwrap_or_default()
    }

    fn synth_regexp(&self, lemma: &str, postag: &str) -> Vec<String> {
        self.ca_synth
            .as_ref()
            .map(|synth| synth.synthesize_regexp(lemma, postag))
            .unwrap_or_default()
    }

    fn synth_plain(&self, lemma: &str, postag: &str) -> Vec<String> {
        self.ca_synth
            .as_ref()
            .map(|synth| synth.synthesize_plain(lemma, postag))
            .unwrap_or_default()
    }

    fn synth_tagged(&self, lemma: &str, regexp: &str) -> Vec<(String, String)> {
        self.ca_synth
            .as_ref()
            .map(|synth| synth.synthesize_tagged(lemma, regexp))
            .unwrap_or_default()
    }
}

impl LanguageFilterHook for CatalanPatternFilterHook {
    fn apply_filter(&self, call: LanguageFilterCall<'_>, rm: RuleMatch) -> Option<RuleMatch> {
        match call.class {
            "org.languagetool.rules.ca.QueIniciFilter" => {
                let mode = call.args.get("mode").map(String::as_str);
                if que_inici_accept(rm.rule().id(), mode, call.tokens) {
                    Some(rm)
                } else {
                    None
                }
            }
            "org.languagetool.rules.ca.ConvertToGenderAndNumberFilter" => {
                let args = ConvertArgs {
                    gender: arg(call.args, "gender"),
                    number: arg(call.args, "number"),
                    lemma_select: arg(call.args, "lemmaSelect"),
                    new_lemma: arg(call.args, "newLemma"),
                    keep_original: arg(call.args, "keepOriginal").eq_ignore_ascii_case("true"),
                };
                let sentence_text = offset_aligned_sentence_text(call.sentence);
                convert_accept(
                    &rm,
                    &sentence_text,
                    rm.offset(),
                    call.tokens,
                    &args,
                    &|word| self.tag(word),
                    &|lemma, postag| self.synth_regexp(lemma, postag),
                )
            }
            "org.languagetool.rules.ca.EnNoInfinitiuSuggestionFilter" => {
                let sentence_text = offset_aligned_sentence_text(call.sentence);
                en_no_infinitiu_accept(
                    &rm,
                    &sentence_text,
                    rm.offset(),
                    rm.offset() + rm.length(),
                    call.tokens,
                    &|lemma, postag| self.synth_plain(lemma, postag),
                    &|s| adapt_suggestion_ca(s, ""),
                )
            }
            "org.languagetool.rules.ca.PortarTempsSuggestionsFilter" => {
                adjust_portar_temps_accept(&rm, rm.offset(), call.tokens, &|lemma, postag| {
                    self.synth_regexp(lemma, postag)
                })
            }
            "org.languagetool.rules.ca.PortarGerundiSuggestionsFilter" => portar_gerundi_accept(
                &rm,
                rm.offset(),
                call.tokens,
                arg(call.args, "newLemma"),
                &|lemma, postag| self.synth_regexp(lemma, postag),
            ),
            "org.languagetool.rules.AdaptSuggestionsFilter" => {
                let sentence_text = offset_aligned_sentence_text(call.sentence);
                let original = sentence_text
                    .get(rm.offset()..rm.offset() + rm.length())
                    .unwrap_or("")
                    .to_string();
                let adapted: Vec<og_core::SuggestedReplacement> = rm
                    .replacements()
                    .iter()
                    .map(|r| {
                        og_core::SuggestedReplacement::new(&adapt_suggestion_ca(
                            r.value(),
                            &original,
                        ))
                    })
                    .collect();
                let mut out = rm;
                out.set_replacements(adapted);
                Some(out)
            }
            "org.languagetool.rules.ca.AdjustPronounsFilter" => {
                let services = AdjustServices {
                    tagger: &|word| self.tag(word),
                    synth: &|lemma, postag| self.synth_regexp(lemma, postag),
                };
                let _ = &services;
                adjust_pronouns_accept(
                    &rm,
                    rm.offset(),
                    call.tokens,
                    arg(call.args, "actions"),
                    arg(call.args, "newLemma"),
                    arg(call.args, "newOnlyLemma"),
                    &|lemma, postag| self.synth_regexp(lemma, postag),
                )
            }
            "org.languagetool.rules.ca.AdjustVerbSuggestionsFilter" => {
                let sentence_text = offset_aligned_sentence_text(call.sentence);
                let services = AdjustServices {
                    tagger: &|word| self.tag(word),
                    synth: &|lemma, postag| self.synth_plain(lemma, postag),
                };
                adjust_verb_accept(
                    &rm,
                    &sentence_text,
                    rm.offset(),
                    rm.offset() + rm.length(),
                    &AdjustArgs {
                        actions: arg(call.args, "actions"),
                        number_from_next_words: arg(call.args, "numberFromNextWords")
                            .eq_ignore_ascii_case("true"),
                        force_number: arg(call.args, "forceNumber"),
                    },
                    call.tokens,
                    &services,
                )
            }
            "org.languagetool.rules.ca.OblidarseSugestionsFilter" => {
                oblidarse_accept(&rm, rm.offset(), call.tokens, &|lemma, postag| {
                    self.synth_plain(lemma, postag)
                })
            }
            "org.languagetool.rules.ca.PossessiusRedundantsFilter" => {
                let pattern_token_pos = call.matched_positions.first().copied().unwrap_or(0);
                let mut rm = rm;
                possessius_accept(&mut rm, pattern_token_pos, call.tokens).map(|()| rm)
            }
            "org.languagetool.rules.ca.DiacriticsCheckFilter" => {
                super::diacritics_check::accept_rule_match(
                    &rm,
                    call.args,
                    call.tokens,
                    call.matched_positions,
                )
            }
            "org.languagetool.rules.ca.RemoveSuggestionsFilter" => {
                remove_suggestions_accept(&rm, arg(call.args, "removeSuggestionsRegexp"))
            }
            "org.languagetool.rules.WhitespaceCheckFilter" => {
                let position: usize = arg(call.args, "position").parse().unwrap_or(0);
                if position == 0 {
                    return Some(rm);
                }
                let sentence_text = offset_aligned_sentence_text(call.sentence);
                whitespace_check_accept(
                    &rm,
                    &sentence_text,
                    call.tokens,
                    call.matched_positions,
                    arg(call.args, "whitespaceChar"),
                    position,
                )
            }
            "org.languagetool.rules.CheckPostagsInSuggestionFilter" => {
                check_postags_accept(&rm, arg(call.args, "PostagsList"), &|word| self.tag(word))
            }
            "org.languagetool.rules.ConvertToSentenceCaseFilter" => {
                convert_sentence_case_accept(&rm, call.tokens, call.matched_positions)
            }
            "org.languagetool.rules.ca.TextToNumberFilter" => {
                text_to_number_accept(&rm, call.tokens, call.matched_positions)
            }
            "org.languagetool.rules.ca.AdvancedSynthesizerFilter" => {
                let pattern_tokens = pattern_slice(call.tokens, call.matched_positions);
                advanced_synthesizer_accept(
                    &rm,
                    pattern_tokens,
                    &AdvancedArgs {
                        postag_select: arg(call.args, "postagSelect"),
                        lemma_select: arg(call.args, "lemmaSelect"),
                        postag_from: arg(call.args, "postagFrom"),
                        lemma_from: arg(call.args, "lemmaFrom"),
                        new_lemma: arg(call.args, "newLemma"),
                        postag_replace: call.args.get("postagReplace").map(String::as_str),
                    },
                    &|lemma, postag| self.synth_regexp(lemma, postag),
                )
            }
            "org.languagetool.rules.ca.SynthesizeWithDAFilter" => da_accept(
                &rm,
                call.tokens,
                call.matched_positions,
                &DaArgs {
                    lemma_from: arg(call.args, "lemmaFrom"),
                    lemma_select: arg(call.args, "lemmaSelect"),
                    preposition_from: call
                        .args
                        .get("prepositionFrom")
                        .map(String::as_str)
                        .unwrap_or(""),
                    synth_all_forms: arg(call.args, "synthAllForms").eq_ignore_ascii_case("true"),
                },
                &|lemma, regexp| self.synth_tagged(lemma, regexp),
            ),
            "org.languagetool.rules.ca.SynthesizeWithAnyDeterminerFilter" => any_determiner_accept(
                &rm,
                call.tokens,
                arg(call.args, "lemmaSelect"),
                arg(call.args, "synthAllForms").eq_ignore_ascii_case("true"),
                &|lemma, regexp| self.synth_tagged(lemma, regexp),
                &|lemma, postag| self.synth_regexp(lemma, postag),
            ),
            "org.languagetool.rules.ca.DonarTempsSuggestionsFilter" => {
                donar_temps_accept(&rm, call.tokens, &|lemma, postag| {
                    self.synth_plain(lemma, postag)
                })
            }
            "org.languagetool.rules.ca.AnarASuggestionsFilter" => {
                anar_a_accept(&rm, call.tokens, &|lemma, postag| {
                    self.synth_regexp(lemma, postag)
                })
            }
            "org.languagetool.rules.ca.DonarseliBeFilter" => {
                donarseli_be_accept(&rm, call.tokens, &|lemma, postag| {
                    self.synth_plain(lemma, postag)
                })
            }
            "org.languagetool.rules.ca.CatalanRemoteRewriteFilter" => remote_rewrite_accept(
                &rm,
                call.sentence,
                arg(call.args, "suppressMatch").eq_ignore_ascii_case("true"),
            ),
            "org.languagetool.rules.ca.CatalanNumberSpellerFilter" => {
                let pattern_token_pos = call.matched_positions.first().copied().unwrap_or(0);
                number_speller_accept(
                    &rm,
                    call.tokens,
                    pattern_token_pos,
                    arg(call.args, "number_to_spell"),
                    arg(call.args, "gender"),
                )
            }
            _ => Some(rm),
        }
    }
}

#[cfg(test)]
mod tests {
    use og_core::{AnalyzedToken, AnalyzedTokenReadings};

    use super::*;

    #[test]
    fn unknown_classes_stay_untouched() {
        let hook = CatalanPatternFilterHook::new(None, None);
        let rm = RuleMatch::new(
            "m",
            0,
            1,
            og_core::RuleMatchRule::new("R", "d"),
            og_core::RuleMatchContext::new("c", 0, 1),
        );
        let out = hook
            .apply_filter(
                LanguageFilterCall {
                    class: "org.languagetool.rules.some.OtherFilter",
                    args: &HashMap::new(),
                    matched_texts: &[],
                    matched_positions: &[],
                    element_positions: &[],
                    tokens: &[],
                    sentence: &AnalyzedSentence::new("a", 0, 1),
                },
                rm,
            )
            .expect("kept");
        assert_eq!(out.rule().id(), "R");
    }

    #[test]
    fn adjust_verb_and_oblidarse_route_into_the_module() {
        let hook = CatalanPatternFilterHook::new(None, None);
        for class in [
            "org.languagetool.rules.ca.AdjustVerbSuggestionsFilter",
            "org.languagetool.rules.ca.OblidarseSugestionsFilter",
        ] {
            let rm = RuleMatch::new(
                "m",
                0,
                1,
                og_core::RuleMatchRule::new("R", "d"),
                og_core::RuleMatchContext::new("c", 0, 1),
            );
            let out = hook.apply_filter(
                LanguageFilterCall {
                    class,
                    args: &HashMap::new(),
                    matched_texts: &[],
                    matched_positions: &[],
                    element_positions: &[],
                    tokens: &[],
                    sentence: &AnalyzedSentence::new("a", 0, 1),
                },
                rm,
            );
            assert!(
                out.is_none(),
                "{class} must reach the ported filter, not the default keep"
            );
        }
    }

    fn dispatch_atr(text: &str, start: usize, lemma: &str, tag: &str) -> AnalyzedTokenReadings {
        let end = start + text.len();
        AnalyzedTokenReadings::new(AnalyzedToken::new(text, start, end)).with_readings(vec![
            AnalyzedToken::new(text, start, end)
                .with_lemma(lemma)
                .with_pos_tags(vec![tag.to_string()]),
        ])
    }

    fn dispatch_gv(text: &str, start: usize, lemma: &str, tag: &str) -> AnalyzedTokenReadings {
        let mut atr = dispatch_atr(text, start, lemma, tag);
        atr.set_chunks(vec!["GV".to_string()]);
        atr
    }

    fn dispatch_sent_start() -> AnalyzedTokenReadings {
        AnalyzedTokenReadings::new(
            AnalyzedToken::new("<S>", 0, 0).with_pos_tags(vec!["SENT_START".to_string()]),
        )
        .with_readings(vec![
            AnalyzedToken::new("<S>", 0, 0).with_pos_tags(vec!["SENT_START".to_string()]),
        ])
    }

    fn dispatch_rm(offset: usize, length: usize, replacements: &[&str]) -> RuleMatch {
        RuleMatch::new(
            "m",
            offset,
            length,
            og_core::RuleMatchRule::new("R", "d"),
            og_core::RuleMatchContext::new("c", offset, length),
        )
        .with_replacements(
            replacements
                .iter()
                .map(|r| og_core::SuggestedReplacement::new(*r))
                .collect(),
        )
    }

    fn dispatch_args<'a>(pairs: &'a [(&'a str, &'a str)]) -> HashMap<&'a str, String> {
        pairs
            .iter()
            .map(|(key, value)| (*key, value.to_string()))
            .collect()
    }

    fn dispatch_values(rm: &RuleMatch) -> Vec<String> {
        rm.replacements()
            .iter()
            .map(|r| r.value().to_string())
            .collect()
    }

    #[test]
    fn wave1_filters_route_into_the_module() {
        let hook = CatalanPatternFilterHook::new(None, None);

        let out = hook
            .apply_filter(
                LanguageFilterCall {
                    class: "org.languagetool.rules.ca.RemoveSuggestionsFilter",
                    args: &dispatch_args(&[("removeSuggestionsRegexp", "roigs")]),
                    matched_texts: &[],
                    matched_positions: &[],
                    element_positions: &[],
                    tokens: &[],
                    sentence: &AnalyzedSentence::new("vermells", 0, 1),
                },
                dispatch_rm(0, 8, &["roigs", "roig"]),
            )
            .expect("kept");
        assert_eq!(dispatch_values(&out), vec!["roig".to_string()]);

        let ws_tokens = [
            dispatch_sent_start(),
            dispatch_atr("3", 0, "3", "DN100000"),
            dispatch_atr("km", 4, "km", "Y"),
        ];
        let ws_refs: Vec<&AnalyzedTokenReadings> = ws_tokens.iter().collect();
        let ws_text = "3\u{2006}km";
        let out = hook.apply_filter(
            LanguageFilterCall {
                class: "org.languagetool.rules.WhitespaceCheckFilter",
                args: &dispatch_args(&[("whitespaceChar", "\u{2006}"), ("position", "2")]),
                matched_texts: &[],
                matched_positions: &[1, 2],
                element_positions: &[],
                tokens: &ws_refs,
                sentence: &AnalyzedSentence::new(ws_text, 0, 1),
            },
            dispatch_rm(0, 6, &["3 km"]),
        );
        assert!(out.is_none(), "narrow space must suppress through dispatch");

        let out = hook.apply_filter(
            LanguageFilterCall {
                class: "org.languagetool.rules.CheckPostagsInSuggestionFilter",
                args: &dispatch_args(&[("PostagsList", "VAI.*,V.N.*")]),
                matched_texts: &[],
                matched_positions: &[],
                element_positions: &[],
                tokens: &[],
                sentence: &AnalyzedSentence::new("vafer", 0, 1),
            },
            dispatch_rm(0, 5, &["va fer"]),
        );
        assert!(out.is_none(), "without a tagger no suggestion can match");

        let case_tokens = [
            dispatch_sent_start(),
            dispatch_atr("QU\u{00c8}", 0, "qu\u{00e8}", "PD3CS000"),
            dispatch_atr("\u{00c9}S", 5, "ser", "VSIP3S00"),
        ];
        let case_refs: Vec<&AnalyzedTokenReadings> = case_tokens.iter().collect();
        let out = hook
            .apply_filter(
                LanguageFilterCall {
                    class: "org.languagetool.rules.ConvertToSentenceCaseFilter",
                    args: &dispatch_args(&[("startFrom", "marker")]),
                    matched_texts: &[],
                    matched_positions: &[1, 2],
                    element_positions: &[],
                    tokens: &case_refs,
                    sentence: &AnalyzedSentence::new("QU\u{00c8} \u{00c9}S", 0, 1),
                },
                dispatch_rm(0, 8, &[]),
            )
            .expect("kept");
        assert_eq!(
            dispatch_values(&out),
            vec!["Qu\u{00e8} \u{00e9}s".to_string()]
        );

        let number_tokens = [
            dispatch_sent_start(),
            dispatch_atr("quinze", 0, "quinze", "DN100000"),
        ];
        let number_refs: Vec<&AnalyzedTokenReadings> = number_tokens.iter().collect();
        let out = hook
            .apply_filter(
                LanguageFilterCall {
                    class: "org.languagetool.rules.ca.TextToNumberFilter",
                    args: &dispatch_args(&[("ignore", "ignore")]),
                    matched_texts: &[],
                    matched_positions: &[1],
                    element_positions: &[],
                    tokens: &number_refs,
                    sentence: &AnalyzedSentence::new("quinze", 0, 1),
                },
                dispatch_rm(0, 6, &[]),
            )
            .expect("kept");
        assert_eq!(dispatch_values(&out), vec!["15".to_string()]);

        let donar_tokens = [
            dispatch_sent_start(),
            dispatch_atr("em", 0, "em", "PP1CS000"),
            dispatch_atr("d\u{00f3}na", 3, "donar", "VMIP3S00"),
            dispatch_atr("temps", 9, "temps", "NCMS000"),
        ];
        let donar_refs: Vec<&AnalyzedTokenReadings> = donar_tokens.iter().collect();
        let out = hook.apply_filter(
            LanguageFilterCall {
                class: "org.languagetool.rules.ca.DonarTempsSuggestionsFilter",
                args: &dispatch_args(&[("none", "none")]),
                matched_texts: &[],
                matched_positions: &[1, 2, 3],
                element_positions: &[],
                tokens: &donar_refs,
                sentence: &AnalyzedSentence::new("em d\u{00f3}na temps", 0, 1),
            },
            dispatch_rm(0, 14, &[]),
        );
        assert!(
            out.is_none(),
            "empty synthesis must suppress through dispatch"
        );

        let anar_tokens = [
            dispatch_sent_start(),
            dispatch_atr("ho", 0, "ho", "PP3CN000"),
            dispatch_gv("vaig", 3, "anar", "VAIP1S00"),
            dispatch_gv("a", 8, "a", "SPS00"),
            dispatch_gv("saber", 10, "saber", "VMN0000"),
        ];
        let anar_refs: Vec<&AnalyzedTokenReadings> = anar_tokens.iter().collect();
        let out = hook.apply_filter(
            LanguageFilterCall {
                class: "org.languagetool.rules.ca.AnarASuggestionsFilter",
                args: &dispatch_args(&[("none", "none")]),
                matched_texts: &[],
                matched_positions: &[2, 3, 4],
                element_positions: &[],
                tokens: &anar_refs,
                sentence: &AnalyzedSentence::new("ho vaig a saber", 0, 1),
            },
            dispatch_rm(0, 15, &["ho he de saber"]),
        );
        assert!(
            out.is_none(),
            "empty synthesis must suppress through dispatch"
        );

        let da_tokens = [
            dispatch_sent_start(),
            dispatch_atr("a", 0, "a", "SPS00"),
            dispatch_atr("el", 2, "el", "DA0MS0"),
            dispatch_atr("camions", 5, "cami\u{00f3}", "NCMP000"),
        ];
        let da_refs: Vec<&AnalyzedTokenReadings> = da_tokens.iter().collect();
        let out = hook
            .apply_filter(
                LanguageFilterCall {
                    class: "org.languagetool.rules.ca.SynthesizeWithDAFilter",
                    args: &dispatch_args(&[
                        ("prepositionFrom", "1"),
                        ("lemmaFrom", "3"),
                        ("lemmaSelect", "N.*"),
                        ("synthAllForms", "true"),
                    ]),
                    matched_texts: &[],
                    matched_positions: &[1, 2, 3],
                    element_positions: &[],
                    tokens: &da_refs,
                    sentence: &AnalyzedSentence::new("a el camions", 0, 1),
                },
                dispatch_rm(0, 12, &[]),
            )
            .expect("kept");
        assert_eq!(dispatch_values(&out), vec!["Als camions".to_string()]);

        let any_tokens = [
            dispatch_sent_start(),
            dispatch_atr("aquell", 0, "aquell", "DI0MS0"),
            dispatch_atr("camions", 7, "cami\u{00f3}", "NCMP000"),
        ];
        let any_refs: Vec<&AnalyzedTokenReadings> = any_tokens.iter().collect();
        let out = hook
            .apply_filter(
                LanguageFilterCall {
                    class: "org.languagetool.rules.ca.SynthesizeWithAnyDeterminerFilter",
                    args: &dispatch_args(&[("lemmaSelect", "N.*"), ("synthAllForms", "true")]),
                    matched_texts: &[],
                    matched_positions: &[2],
                    element_positions: &[],
                    tokens: &any_refs,
                    sentence: &AnalyzedSentence::new("aquell camions", 0, 1),
                },
                dispatch_rm(7, 7, &["aquells camions"]),
            )
            .expect("kept");
        assert_eq!(out.offset(), 0, "the span must expand to the determiner");
        assert!(dispatch_values(&out).is_empty());
    }

    #[test]
    fn advanced_synthesizer_route_preserves_backslash_postag_replace() {
        let Some(dir) = crate::ca::tagger::ca_resource_dir() else {
            return;
        };
        let Some(synth) = og_rules::postponed_adjective::LangSynthesizer::for_language(&dir, "ca")
        else {
            return;
        };
        let hook = CatalanPatternFilterHook::new(None, Some(Arc::new(synth)));
        let tokens = [
            dispatch_sent_start(),
            dispatch_atr("passat", 0, "passat", "NCMS000"),
            dispatch_atr("s'", 7, "se", "PP3CN000"),
            dispatch_atr("ha", 10, "haver", "VAIP3S00"),
            dispatch_atr("fet", 13, "fer", "VMP00SM"),
        ];
        let refs: Vec<&AnalyzedTokenReadings> = tokens.iter().collect();
        let out = hook
            .apply_filter(
                LanguageFilterCall {
                    class: "org.languagetool.rules.ca.AdvancedSynthesizerFilter",
                    args: &dispatch_args(&[
                        ("lemmaFrom", "marker2"),
                        ("lemmaSelect", "V.P.*"),
                        ("postagFrom", "marker1"),
                        ("postagSelect", "V.IP(..).."),
                        ("postagReplace", "V.IS\\b100"),
                    ]),
                    matched_texts: &[],
                    matched_positions: &[1, 2, 3, 4],
                    element_positions: &[],
                    tokens: &refs,
                    sentence: &AnalyzedSentence::new("passat s' ha fet", 0, 1),
                },
                dispatch_rm(7, 9, &["es va fer", "es {suggestion}"]),
            )
            .expect("kept");
        let values = dispatch_values(&out);
        assert_eq!(values.first().map(String::as_str), Some("es va fer"));
        assert!(
            values
                .iter()
                .any(|v| v.contains("feu") || v.contains("f\u{00e9}u")),
            "\\b100 must reach the composite postag splice intact: {values:?}"
        );
    }

    #[test]
    fn wave2_filters_route_into_the_module() {
        let hook = CatalanPatternFilterHook::new(None, None);

        let donar_tokens = [
            dispatch_sent_start(),
            dispatch_atr("se", 0, "se", "PP3CN000"),
            dispatch_atr("li", 3, "li", "PP3CSD00"),
            dispatch_atr("donen", 6, "donar", "VMIP3P00"),
            dispatch_atr("bé", 12, "bé", "RG"),
        ];
        let donar_refs: Vec<&AnalyzedTokenReadings> = donar_tokens.iter().collect();
        let out = hook
            .apply_filter(
                LanguageFilterCall {
                    class: "org.languagetool.rules.ca.DonarseliBeFilter",
                    args: &dispatch_args(&[("none", "none")]),
                    matched_texts: &[],
                    matched_positions: &[1, 2, 3, 4],
                    element_positions: &[],
                    tokens: &donar_refs,
                    sentence: &AnalyzedSentence::new("se li donen bé", 0, 1),
                },
                dispatch_rm(0, 15, &["orig"]),
            )
            .expect("kept");
        let values = dispatch_values(&out);
        assert_eq!(
            values.len(),
            5,
            "filter must build its five suggestions: {values:?}"
        );
        assert!(values[0].contains("traça"), "{values:?}");
        assert_ne!(values, vec!["orig".to_string()]);

        let text = "El lladre va atracar dues joieries, escapant-se més tard amb un cotxe robat.";
        let comma = text.find(", escapant").unwrap();
        let out = hook
            .apply_filter(
                LanguageFilterCall {
                    class: "org.languagetool.rules.ca.CatalanRemoteRewriteFilter",
                    args: &dispatch_args(&[("none", "none")]),
                    matched_texts: &[],
                    matched_positions: &[],
                    element_positions: &[],
                    tokens: &[],
                    sentence: &AnalyzedSentence::new(text, 0, 1),
                },
                RuleMatch::new(
                    "m",
                    comma,
                    ", escapant-se més tard".len(),
                    og_core::RuleMatchRule::new("GERUNDI_POSTERIORITAT", "d"),
                    og_core::RuleMatchContext::new(text, comma, ", escapant-se més tard".len()),
                )
                .with_replacements(vec![og_core::SuggestedReplacement::new("orig")]),
            )
            .expect("kept");
        assert_eq!(
            dispatch_values(&out),
            vec![" i després va escapar-se".to_string()]
        );

        let number_tokens = [
            dispatch_sent_start(),
            dispatch_atr("24", 0, "24", "DN100000"),
        ];
        let number_refs: Vec<&AnalyzedTokenReadings> = number_tokens.iter().collect();
        let out = hook
            .apply_filter(
                LanguageFilterCall {
                    class: "org.languagetool.rules.ca.CatalanNumberSpellerFilter",
                    args: &dispatch_args(&[("number_to_spell", "24"), ("gender", "masculine")]),
                    matched_texts: &[],
                    matched_positions: &[1],
                    element_positions: &[],
                    tokens: &number_refs,
                    sentence: &AnalyzedSentence::new("24 anys", 0, 1),
                },
                dispatch_rm(0, 2, &["orig"]),
            )
            .expect("kept");
        assert_eq!(dispatch_values(&out), vec!["Vint-i-quatre".to_string()]);
    }
}
