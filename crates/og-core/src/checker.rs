use crate::{
    AnalyzedSentence, AnalyzedToken, AnalyzedTokenReadings, CheckResult, DetectedLanguageRate,
    ExtendedSentenceRange, Language, LanguageDetectedInfo, LanguageInfo, RuleMatch, SoftwareInfo,
    Warnings, match_filters::LanguageMatchFilter, rule::Rule,
};
use std::sync::Arc;

pub use crate::rule::TextLevelRule;

#[derive(Debug, Clone)]
pub struct SentenceRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone)]
pub struct CheckRequest {
    pub text: String,
    pub language: Language,
    pub mother_tongue: Option<Language>,
    pub enabled_rules: Vec<String>,
    pub disabled_rules: Vec<String>,
    pub enabled_categories: Vec<String>,
    pub disabled_categories: Vec<String>,
    pub level: Option<String>,
    pub picky: bool,
    pub run_all_rules: bool,
    pub user_words: Vec<String>,
}

impl CheckRequest {
    pub fn new(text: impl Into<String>, language: Language) -> Self {
        Self {
            text: text.into(),
            language,
            mother_tongue: None,
            enabled_rules: Vec::new(),
            disabled_rules: Vec::new(),
            enabled_categories: Vec::new(),
            disabled_categories: Vec::new(),
            level: None,
            picky: false,
            run_all_rules: false,
            user_words: Vec::new(),
        }
    }

    fn level_is_default(&self) -> bool {
        !self.picky && matches!(self.level.as_deref(), None | Some("default"))
    }

    pub fn rule_enabled_by_id(&self, rule_id: &str, default_on: bool, picky_tagged: bool) -> bool {
        if !self.enabled_rules.is_empty() && !self.enabled_rules.iter().any(|r| r == rule_id) {
            return false;
        }
        if self.disabled_rules.iter().any(|r| r == rule_id) {
            return false;
        }
        if self.run_all_rules {
            return true;
        }
        if !default_on {
            return self.enabled_rules.iter().any(|r| r == rule_id);
        }
        !(picky_tagged && self.level_is_default())
    }

    pub fn category_enabled(&self, category_id: &str) -> bool {
        if !self.enabled_categories.is_empty()
            && !self.enabled_categories.iter().any(|c| c == category_id)
        {
            return false;
        }
        if self.disabled_categories.iter().any(|c| c == category_id) {
            return false;
        }
        true
    }

    pub fn has_category_filters(&self) -> bool {
        !self.enabled_categories.is_empty() || !self.disabled_categories.is_empty()
    }

    pub fn is_rule_enabled(
        &self,
        rule_id: &str,
        category_id: &str,
        default_on: bool,
        picky_tagged: bool,
    ) -> bool {
        if !self.enabled_rules.is_empty() && !self.enabled_rules.iter().any(|r| r == rule_id) {
            return false;
        }
        if self.disabled_rules.iter().any(|r| r == rule_id) {
            return false;
        }
        if !self.enabled_categories.is_empty()
            && !self.enabled_categories.iter().any(|c| c == category_id)
        {
            return false;
        }
        if self.disabled_categories.iter().any(|c| c == category_id) {
            return false;
        }
        if self.run_all_rules {
            return true;
        }
        if !default_on {
            return self.enabled_rules.iter().any(|r| r == rule_id);
        }
        !(picky_tagged && self.level_is_default())
    }
}

pub fn is_spelling_rule_id(id: &str) -> bool {
    id == "SPELLING_RULE"
        || id.starts_with("MORFOLOGIK_RULE")
        || id.starts_with("HUNSPELL")
        || id.ends_with("_SPELLING_RULE")
        || id.ends_with("_SPELLER_RULE")
}

fn suppress_user_word_spelling_matches(
    matches: Vec<RuleMatch>,
    text: &str,
    user_words: &[String],
) -> Vec<RuleMatch> {
    let mut words: std::collections::HashSet<String> = std::collections::HashSet::new();
    for word in user_words {
        words.insert(word.clone());
        words.insert(word.to_lowercase());
    }
    matches
        .into_iter()
        .filter(|m| {
            if !is_spelling_rule_id(m.rule().id()) {
                return true;
            }
            let start = m.offset();
            let Some(end) = start.checked_add(m.length()) else {
                return true;
            };
            let Some(span) = text.get(start..end) else {
                return true;
            };
            !(words.contains(span) || words.contains(&span.to_lowercase()))
        })
        .collect()
}

pub trait SentenceTokenizer: Send + Sync {
    fn split(&self, text: &str) -> Vec<SentenceRange>;
}

pub trait WordTokenizer: Send + Sync {
    fn tokenize(&self, text: &str, offset: usize) -> Vec<AnalyzedTokenReadings>;
}

pub trait Tagger: Send + Sync {
    fn tag(&self, tokens: &mut [AnalyzedTokenReadings]);
}

pub trait Disambiguator: Send + Sync {
    fn disambiguate(&self, sentence: &mut AnalyzedSentence);
}

pub trait Chunker: Send + Sync {
    fn add_chunk_tags(&self, sentence: &mut AnalyzedSentence);
}

#[derive(Clone)]
pub struct Checker {
    sentence_tokenizer: Option<Arc<dyn SentenceTokenizer>>,
    word_tokenizer: Option<Arc<dyn WordTokenizer>>,
    tagger: Option<Arc<dyn Tagger>>,
    disambiguator: Option<Arc<dyn Disambiguator>>,
    chunker: Option<Arc<dyn Chunker>>,
    post_chunker: Option<Arc<dyn Chunker>>,
    rules: Vec<Arc<dyn Rule>>,
    text_level_rules: Vec<Arc<dyn TextLevelRule>>,
    language_filter: Option<Arc<dyn LanguageMatchFilter>>,
    clean_overlapping_matches: bool,
}

impl Checker {
    pub fn new() -> Self {
        Self {
            sentence_tokenizer: None,
            word_tokenizer: None,
            tagger: None,
            disambiguator: None,
            chunker: None,
            post_chunker: None,
            rules: Vec::new(),
            text_level_rules: Vec::new(),
            language_filter: None,
            clean_overlapping_matches: true,
        }
    }

    pub fn with_sentence_tokenizer(mut self, tokenizer: Arc<dyn SentenceTokenizer>) -> Self {
        self.sentence_tokenizer = Some(tokenizer);
        self
    }

    pub fn with_word_tokenizer(mut self, tokenizer: Arc<dyn WordTokenizer>) -> Self {
        self.word_tokenizer = Some(tokenizer);
        self
    }

    pub fn with_tagger(mut self, tagger: Arc<dyn Tagger>) -> Self {
        self.tagger = Some(tagger);
        self
    }

    pub fn with_chunker(mut self, chunker: Arc<dyn Chunker>) -> Self {
        self.chunker = Some(chunker);
        self
    }

    pub fn with_post_chunker(mut self, chunker: Arc<dyn Chunker>) -> Self {
        self.post_chunker = Some(chunker);
        self
    }

    pub fn with_disambiguator(mut self, disambiguator: Arc<dyn Disambiguator>) -> Self {
        self.disambiguator = Some(disambiguator);
        self
    }

    pub fn add_rule(mut self, rule: Arc<dyn Rule>) -> Self {
        self.rules.push(rule);
        self
    }

    pub fn set_rules(mut self, rules: Vec<Arc<dyn Rule>>) -> Self {
        self.rules = rules;
        self
    }

    pub fn add_text_level_rule(mut self, rule: Arc<dyn TextLevelRule>) -> Self {
        self.text_level_rules.push(rule);
        self
    }

    pub fn set_text_level_rules(mut self, rules: Vec<Arc<dyn TextLevelRule>>) -> Self {
        self.text_level_rules = rules;
        self
    }

    pub fn with_language_filter(mut self, filter: Arc<dyn LanguageMatchFilter>) -> Self {
        self.language_filter = Some(filter);
        self
    }

    pub fn with_clean_overlapping_matches(mut self, clean: bool) -> Self {
        self.clean_overlapping_matches = clean;
        self
    }

    pub fn rules(&self) -> &[Arc<dyn Rule>] {
        &self.rules
    }

    pub fn text_level_rules(&self) -> &[Arc<dyn TextLevelRule>] {
        &self.text_level_rules
    }

    /// Whether `rule` runs for `request`. Pure in the sentence, so the check
    /// pipeline evaluates it once per rule instead of once per sentence.
    fn sentence_rule_enabled(
        request: &CheckRequest,
        rule: &dyn Rule,
        has_cat_filters: bool,
    ) -> bool {
        if has_cat_filters {
            request.is_rule_enabled(
                rule.id(),
                rule.category().id().as_str(),
                rule.is_default_on(),
                rule.is_picky(),
            )
        } else {
            request.rule_enabled_by_id(rule.id(), rule.is_default_on(), rule.is_picky())
        }
    }

    /// The per-sentence analyze + match stage of [`Checker::check`], run in
    /// parallel across sentences with rayon.
    ///
    /// Each worker owns one sentence end to end (analysis plus every enabled
    /// rule), so no shared state mutates across workers: the rule-enablement
    /// filter and the `enabled_rule_ids` set are hoisted out of the loop and
    /// computed once on the calling thread. A slice `par_iter` collected into
    /// a `Vec` preserves slice order, so the flattened matches, the analyzed
    /// sentence list, and the enabled-id set are identical to
    /// [`Checker::check_sentences_serial`], which stays in-tree as the parity
    /// oracle for exactly this stage.
    fn check_sentences_parallel(
        &self,
        text: &str,
        sentence_ranges: &[SentenceRange],
        request: &CheckRequest,
    ) -> (
        Vec<AnalyzedSentence>,
        Vec<RuleMatch>,
        std::collections::HashSet<String>,
    ) {
        use rayon::prelude::*;

        let has_cat_filters = request.has_category_filters();
        let enabled_rule_indices: Vec<usize> = self
            .rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| {
                Self::sentence_rule_enabled(request, rule.as_ref(), has_cat_filters)
            })
            .map(|(index, _)| index)
            .collect();

        let per_sentence: Vec<(AnalyzedSentence, Vec<RuleMatch>)> = sentence_ranges
            .par_iter()
            .map(|range| {
                let sentence = self.analyze_range(text, range);
                let mut sentence_matches = Vec::new();
                for &rule_idx in &enabled_rule_indices {
                    sentence_matches.extend(self.rules[rule_idx].match_sentence(&sentence));
                }
                (sentence, sentence_matches)
            })
            .collect();

        let mut all_matches: Vec<RuleMatch> = Vec::new();
        let mut analyzed_sentences = Vec::with_capacity(per_sentence.len());
        for (sentence, sentence_matches) in per_sentence {
            analyzed_sentences.push(sentence);
            all_matches.extend(sentence_matches);
        }

        let mut enabled_rule_ids: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        // The serial loop inserted these ids once per sentence; after the
        // first sentence the set holds exactly the enabled rule ids, so insert
        // them once — but only when the serial loop body would have run at
        // all (zero sentences left the set without sentence-rule ids).
        if !sentence_ranges.is_empty() {
            for &rule_idx in &enabled_rule_indices {
                enabled_rule_ids.insert(self.rules[rule_idx].id().to_string());
            }
        }

        (analyzed_sentences, all_matches, enabled_rule_ids)
    }

    /// The serial per-sentence stage that [`Checker::check_sentences_parallel`]
    /// replaces in production: the original loop, kept verbatim as the parity
    /// oracle (`parallel_sentence_stage_matches_serial` asserts equality).
    #[cfg(test)]
    fn check_sentences_serial(
        &self,
        text: &str,
        sentence_ranges: &[SentenceRange],
        request: &CheckRequest,
    ) -> (
        Vec<AnalyzedSentence>,
        Vec<RuleMatch>,
        std::collections::HashSet<String>,
    ) {
        let mut all_matches: Vec<RuleMatch> = Vec::new();
        let mut analyzed_sentences = Vec::new();
        let mut enabled_rule_ids: std::collections::HashSet<String> =
            std::collections::HashSet::new();

        for range in sentence_ranges {
            let sentence = self.analyze_range(text, range);

            let has_cat_filters = request.has_category_filters();
            for rule in &self.rules {
                if has_cat_filters {
                    if !request.is_rule_enabled(
                        rule.id(),
                        rule.category().id().as_str(),
                        rule.is_default_on(),
                        rule.is_picky(),
                    ) {
                        continue;
                    }
                } else if !request.rule_enabled_by_id(
                    rule.id(),
                    rule.is_default_on(),
                    rule.is_picky(),
                ) {
                    continue;
                }
                enabled_rule_ids.insert(rule.id().to_string());
                let matches = rule.match_sentence(&sentence);
                all_matches.extend(matches);
            }

            analyzed_sentences.push(sentence);
        }

        (analyzed_sentences, all_matches, enabled_rule_ids)
    }

    pub fn check(&self, request: &CheckRequest) -> CheckResult {
        let text = &request.text;

        let sentence_ranges = self.split_sentences(text);

        let (analyzed_sentences, all_matches, enabled_rule_ids) =
            self.check_sentences_parallel(text, &sentence_ranges, request);

        self.finish_check(
            request,
            &sentence_ranges,
            &analyzed_sentences,
            all_matches,
            enabled_rule_ids,
        )
    }

    /// [`Checker::check`] with the serial sentence stage: the full-pipeline
    /// parity oracle (`check_matches_the_serial_oracle` asserts equality).
    #[cfg(test)]
    fn check_serial(&self, request: &CheckRequest) -> CheckResult {
        let text = &request.text;

        let sentence_ranges = self.split_sentences(text);

        let (analyzed_sentences, all_matches, enabled_rule_ids) =
            self.check_sentences_serial(text, &sentence_ranges, request);

        self.finish_check(
            request,
            &sentence_ranges,
            &analyzed_sentences,
            all_matches,
            enabled_rule_ids,
        )
    }

    /// Everything after the sentence stage, sequential as it always was:
    /// the text-level rules, the match filters, then the result envelope.
    fn finish_check(
        &self,
        request: &CheckRequest,
        sentence_ranges: &[SentenceRange],
        analyzed_sentences: &[AnalyzedSentence],
        mut all_matches: Vec<RuleMatch>,
        mut enabled_rule_ids: std::collections::HashSet<String>,
    ) -> CheckResult {
        let text = &request.text;

        let has_cat_filters = request.has_category_filters();
        for rule in &self.text_level_rules {
            if has_cat_filters {
                if !request.is_rule_enabled(
                    rule.id(),
                    rule.category().id().as_str(),
                    rule.is_default_on(),
                    rule.is_picky(),
                ) {
                    continue;
                }
            } else if !request.rule_enabled_by_id(rule.id(), rule.is_default_on(), rule.is_picky())
            {
                continue;
            }
            enabled_rule_ids.insert(rule.id().to_string());
            let matches = rule.match_text(text, analyzed_sentences);
            all_matches.extend(matches);
        }

        crate::match_filters::same_rule_group_filter(&mut all_matches);
        static BASE: crate::match_filters::BaseLanguageMatchFilter =
            crate::match_filters::BaseLanguageMatchFilter;
        let language_filter: &dyn LanguageMatchFilter =
            self.language_filter.as_deref().unwrap_or(&BASE);
        all_matches = language_filter.filter_rule_matches(all_matches, text, &enabled_rule_ids);
        if self.clean_overlapping_matches {
            all_matches =
                crate::match_filters::clean_overlapping_filter(all_matches, text, language_filter);
        }
        all_matches = language_filter.filter_rule_matches_after_overlapping(all_matches, text);

        if !request.user_words.is_empty() {
            all_matches =
                suppress_user_word_spelling_matches(all_matches, text, &request.user_words);
        }

        let sentence_ranges_json: Vec<Vec<usize>> = sentence_ranges
            .iter()
            .map(|r| vec![r.start, r.end])
            .collect();

        let extended_sentence_ranges: Vec<ExtendedSentenceRange> = sentence_ranges
            .iter()
            .map(|r| {
                let text = &text[r.start..r.end];
                let second_char_is_space = text
                    .char_indices()
                    .nth(1)
                    .is_some_and(|(i, c)| c == ' ' && i == 1);
                let leading = if second_char_is_space {
                    text.len() - text.trim_start().len()
                } else {
                    0
                };
                let trimmed_len = text.trim().len();
                ExtendedSentenceRange {
                    from_offset: r.start + leading,
                    to: r.start + leading + trimmed_len,
                    detected_languages: vec![DetectedLanguageRate {
                        language: request.language.short_code().to_string(),
                        rate: 1.0,
                    }],
                }
            })
            .collect();

        let language_info = LanguageInfo {
            code: request.language.code().to_string(),
            name: request.language.name().to_string(),
            detected: LanguageDetectedInfo {
                name: request.language.name().to_string(),
                code: request.language.code().to_string(),
                confidence: 1.0,
                source: None,
            },
        };

        CheckResult {
            software: SoftwareInfo::default(),
            warnings: Warnings::default(),
            language: language_info,
            matches: all_matches,
            sentence_ranges: sentence_ranges_json,
            extended_sentence_ranges,
        }
    }

    pub fn analyze(&self, text: &str) -> Vec<AnalyzedSentence> {
        let sentence_ranges = self.split_sentences(text);
        sentence_ranges
            .iter()
            .map(|range| self.analyze_range(text, range))
            .collect()
    }

    fn split_sentences(&self, text: &str) -> Vec<SentenceRange> {
        if let Some(ref tokenizer) = self.sentence_tokenizer {
            tokenizer.split(text)
        } else {
            vec![SentenceRange {
                start: 0,
                end: text.len(),
            }]
        }
    }

    fn analyze_range(&self, text: &str, range: &SentenceRange) -> AnalyzedSentence {
        let sentence_text = text[range.start..range.end].to_string();
        let mut sentence = AnalyzedSentence::new(&sentence_text, range.start, range.end);

        if let Some(ref tokenizer) = self.word_tokenizer {
            let mut tokens = tokenizer.tokenize(&sentence_text, range.start);
            let start_token = AnalyzedTokenReadings::new(
                AnalyzedToken::new("<S>", range.start, range.start)
                    .with_pos_tags(vec!["SENT_START".to_string()]),
            );
            tokens.insert(0, start_token);
            sentence.set_tokens(tokens);
        }

        if let Some(ref tagger) = self.tagger {
            let tokens = &mut sentence.tokens_mut();
            tagger.tag(tokens);
        }

        if let Some(ref chunker) = self.chunker {
            chunker.add_chunk_tags(&mut sentence);
        }

        {
            let tokens = sentence.tokens_mut();
            for i in (0..tokens.len()).rev() {
                if !tokens[i].is_whitespace() && !tokens[i].has_pos_tag("SENT_START") {
                    if !tokens[i].has_pos_tag("SENT_END") {
                        tokens[i].add_sent_end();
                    }
                    break;
                }
            }
        }

        if self.disambiguator.is_some() {
            sentence.set_pre_disambiguation_tokens(sentence.tokens().to_vec());
        }

        if let Some(ref disambiguator) = self.disambiguator {
            disambiguator.disambiguate(&mut sentence);
        }

        if let Some(ref chunker) = self.post_chunker {
            chunker.add_chunk_tags(&mut sentence);
        }

        sentence
    }
}

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod rule_enabled_tests {
    use super::*;

    fn request() -> CheckRequest {
        CheckRequest::new("x", Language::English)
    }

    #[test]
    fn default_on_rules_run_without_parameters() {
        assert!(request().is_rule_enabled("SOME_RULE", "GRAMMAR", true, false));
    }

    #[test]
    fn default_off_rules_stay_off_even_at_picky_level() {
        assert!(!request().is_rule_enabled("STYLE_RULE", "STYLE", false, false));
        let mut picky = request();
        picky.picky = true;
        assert!(!picky.is_rule_enabled("STYLE_RULE", "STYLE", false, false));
        let mut leveled = request();
        leveled.level = Some("picky".to_string());
        assert!(!leveled.is_rule_enabled("STYLE_RULE", "STYLE", false, false));
    }

    #[test]
    fn default_off_rules_run_when_explicitly_enabled() {
        let mut req = request();
        req.enabled_rules = vec!["STYLE_RULE".to_string()];
        assert!(req.is_rule_enabled("STYLE_RULE", "STYLE", false, false));
    }

    #[test]
    fn picky_tagged_default_on_rules_need_picky_level() {
        assert!(!request().is_rule_enabled("DASH_RULE", "TYPOGRAPHY", true, true));
        let mut picky = request();
        picky.picky = true;
        assert!(picky.is_rule_enabled("DASH_RULE", "TYPOGRAPHY", true, true));
        let mut leveled = request();
        leveled.level = Some("picky".to_string());
        assert!(leveled.is_rule_enabled("DASH_RULE", "TYPOGRAPHY", true, true));
        let mut enabled = request();
        enabled.enabled_rules = vec!["DASH_RULE".to_string()];
        assert!(
            !enabled.is_rule_enabled("DASH_RULE", "TYPOGRAPHY", true, true),
            "JLanguageTool.isRuleActiveForLevelAndToneTags suppresses picky-tagged rules at Level.DEFAULT even when enabledRules lists them"
        );
    }

    #[test]
    fn picky_tagged_default_on_rules_run_at_named_levels() {
        let mut academic = request();
        academic.level = Some("academic".to_string());
        assert!(academic.is_rule_enabled("DASH_RULE", "TYPOGRAPHY", true, true));
        let mut explicit_default = request();
        explicit_default.level = Some("default".to_string());
        assert!(!explicit_default.is_rule_enabled("DASH_RULE", "TYPOGRAPHY", true, true));
    }

    #[test]
    fn picky_tagged_default_off_rules_need_explicit_enabling() {
        let mut picky = request();
        picky.level = Some("picky".to_string());
        assert!(
            !picky.is_rule_enabled("STYLE_RULE", "STYLE", false, true),
            "Java core never auto-enables default-off rules, not even at picky level"
        );
        picky.enabled_rules = vec!["STYLE_RULE".to_string()];
        assert!(picky.is_rule_enabled("STYLE_RULE", "STYLE", false, true));
    }

    #[test]
    fn disabled_rules_suppress_matches() {
        let mut req = request();
        req.disabled_rules = vec!["SOME_RULE".to_string()];
        assert!(!req.is_rule_enabled("SOME_RULE", "GRAMMAR", true, false));
        assert!(req.is_rule_enabled("OTHER_RULE", "GRAMMAR", true, false));
    }

    #[test]
    fn enabled_rules_restrict_to_the_listed_set() {
        let mut req = request();
        req.enabled_rules = vec!["STYLE_RULE".to_string()];
        assert!(!req.is_rule_enabled("SOME_RULE", "GRAMMAR", true, false));
        assert!(req.is_rule_enabled("STYLE_RULE", "STYLE", false, false));
    }

    #[test]
    fn category_filters_apply() {
        let mut req = request();
        req.disabled_categories = vec!["STYLE".to_string()];
        assert!(!req.is_rule_enabled("STYLE_RULE", "STYLE", true, false));
        assert!(req.is_rule_enabled("SOME_RULE", "GRAMMAR", true, false));

        let mut req = request();
        req.enabled_categories = vec!["GRAMMAR".to_string()];
        assert!(!req.is_rule_enabled("STYLE_RULE", "STYLE", true, false));
        assert!(req.is_rule_enabled("SOME_RULE", "GRAMMAR", true, false));
    }
}

#[cfg(test)]
mod pipeline_order_tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQUENCE: AtomicUsize = AtomicUsize::new(0);

    struct RecordingTagger(usize);
    impl Tagger for RecordingTagger {
        fn tag(&self, _tokens: &mut [AnalyzedTokenReadings]) {
            assert_eq!(
                SEQUENCE.fetch_add(1, Ordering::SeqCst),
                self.0,
                "tagger must run at its pipeline position"
            );
        }
    }

    struct RecordingDisambiguator(usize);
    impl Disambiguator for RecordingDisambiguator {
        fn disambiguate(&self, _sentence: &mut AnalyzedSentence) {
            assert_eq!(
                SEQUENCE.fetch_add(1, Ordering::SeqCst),
                self.0,
                "disambiguator must run after the chunker"
            );
        }
    }

    struct RecordingChunker(usize);
    impl Chunker for RecordingChunker {
        fn add_chunk_tags(&self, _sentence: &mut AnalyzedSentence) {
            assert_eq!(
                SEQUENCE.fetch_add(1, Ordering::SeqCst),
                self.0,
                "chunker must run before the disambiguator (JLanguageTool.java:1806-1808)"
            );
        }
    }

    struct NoSplit;
    impl SentenceTokenizer for NoSplit {
        fn split(&self, text: &str) -> Vec<SentenceRange> {
            vec![SentenceRange {
                start: 0,
                end: text.len(),
            }]
        }
    }

    struct NoTokenize;
    impl WordTokenizer for NoTokenize {
        fn tokenize(&self, text: &str, offset: usize) -> Vec<AnalyzedTokenReadings> {
            vec![AnalyzedTokenReadings::new(AnalyzedToken::new(
                text,
                offset,
                offset + text.len(),
            ))]
        }
    }

    struct RecordingPostChunker(usize);
    impl Chunker for RecordingPostChunker {
        fn add_chunk_tags(&self, _sentence: &mut AnalyzedSentence) {
            assert_eq!(
                SEQUENCE.fetch_add(1, Ordering::SeqCst),
                self.0,
                "post chunker must run after the disambiguator"
            );
        }
    }

    #[test]
    fn checker_runs_tag_chunk_disambiguate_then_post_chunk() {
        SEQUENCE.store(0, Ordering::SeqCst);
        let checker = Checker::new()
            .with_sentence_tokenizer(Arc::new(NoSplit))
            .with_word_tokenizer(Arc::new(NoTokenize))
            .with_tagger(Arc::new(RecordingTagger(0)))
            .with_chunker(Arc::new(RecordingChunker(1)))
            .with_disambiguator(Arc::new(RecordingDisambiguator(2)))
            .with_post_chunker(Arc::new(RecordingPostChunker(3)));
        let request = CheckRequest::new("hi", Language::English);
        checker.check(&request);
        assert_eq!(SEQUENCE.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn checker_works_without_chunker() {
        let checker = Checker::new()
            .with_sentence_tokenizer(Arc::new(NoSplit))
            .with_word_tokenizer(Arc::new(NoTokenize));
        let request = CheckRequest::new("hi", Language::English);
        let result = checker.check(&request);
        assert!(result.matches.is_empty());
    }

    struct SpaceSplit;
    impl WordTokenizer for SpaceSplit {
        fn tokenize(&self, text: &str, offset: usize) -> Vec<AnalyzedTokenReadings> {
            let mut tokens = Vec::new();
            let mut pos = offset;
            for word in text.split(' ') {
                if word.is_empty() {
                    pos += 1;
                    continue;
                }
                tokens.push(AnalyzedTokenReadings::new(AnalyzedToken::new(
                    word,
                    pos,
                    pos + word.len(),
                )));
                pos += word.len() + 1;
            }
            tokens
        }
    }

    struct DeterminerOrPronounTagger;
    impl Tagger for DeterminerOrPronounTagger {
        fn tag(&self, tokens: &mut [AnalyzedTokenReadings]) {
            for atr in tokens.iter_mut() {
                if atr.token().token() == "la" {
                    let token = atr.token().clone();
                    *atr.readings_mut() = vec![
                        AnalyzedToken::new(token.token(), token.start(), token.end())
                            .with_pos_tags(vec!["D0FS0".to_string()]),
                        AnalyzedToken::new(token.token(), token.start(), token.end())
                            .with_pos_tags(vec!["PP3FS000".to_string()]),
                    ];
                }
            }
        }
    }

    struct DropDeterminerReadings;
    impl Disambiguator for DropDeterminerReadings {
        fn disambiguate(&self, sentence: &mut AnalyzedSentence) {
            for atr in sentence.tokens_mut() {
                if atr.token().token() == "la" {
                    atr.readings_mut()
                        .retain(|r| !r.pos_tags().iter().any(|t| t.starts_with('D')));
                }
            }
        }
    }

    #[test]
    fn analyze_snapshots_readings_before_the_disambiguator_mutates_them() {
        let checker = Checker::new()
            .with_sentence_tokenizer(Arc::new(NoSplit))
            .with_word_tokenizer(Arc::new(SpaceSplit))
            .with_tagger(Arc::new(DeterminerOrPronounTagger))
            .with_disambiguator(Arc::new(DropDeterminerReadings));
        let sentences = checker.analyze("la celebre");
        assert_eq!(sentences.len(), 1);
        let sentence = &sentences[0];
        let pre = sentence
            .pre_disambiguation_tokens()
            .iter()
            .find(|t| t.token().token() == "la")
            .expect("snapshot keeps the token");
        assert!(
            pre.readings()
                .iter()
                .any(|r| r.pos_tags().iter().any(|t| t == "D0FS0")),
            "upstream JLanguageTool.java:1772-1777 deep-copies tagger output (copyReadings) \
             because the disambiguator mutates readings in place; the Rust snapshot must keep \
             the determiner reading after in-place mutation"
        );
        let post = sentence
            .tokens()
            .iter()
            .find(|t| t.token().token() == "la")
            .expect("live token present");
        assert!(
            !post
                .readings()
                .iter()
                .any(|r| r.pos_tags().iter().any(|t| t.starts_with('D'))),
            "the live tokens must show the disambiguated readings"
        );
    }
}

#[cfg(test)]
mod check_flow_tests {
    use super::*;
    use crate::{
        Category, IssueType, RuleMatchContext, RuleMatchRule, match_filters::base_priority_for_id,
    };

    struct SplitAt(usize);
    impl SentenceTokenizer for SplitAt {
        fn split(&self, text: &str) -> Vec<SentenceRange> {
            let mid = self.0.min(text.len());
            vec![
                SentenceRange { start: 0, end: mid },
                SentenceRange {
                    start: mid,
                    end: text.len(),
                },
            ]
        }
    }

    struct FixedRanges(Vec<SentenceRange>);
    impl SentenceTokenizer for FixedRanges {
        fn split(&self, _text: &str) -> Vec<SentenceRange> {
            self.0.clone()
        }
    }

    struct WordSplit;
    impl WordTokenizer for WordSplit {
        fn tokenize(&self, text: &str, offset: usize) -> Vec<AnalyzedTokenReadings> {
            let mut tokens = Vec::new();
            let mut pos = 0;
            for word in text.split(' ') {
                if !word.is_empty() {
                    tokens.push(AnalyzedTokenReadings::new(AnalyzedToken::new(
                        word,
                        offset + pos,
                        offset + pos + word.len(),
                    )));
                }
                pos += word.len() + 1;
            }
            tokens
        }
    }

    struct FixedRule {
        id: &'static str,
        category: Category,
        default_on: bool,
    }

    impl FixedRule {
        fn on(id: &'static str) -> Arc<Self> {
            Arc::new(Self {
                id,
                category: Category::new("GRAMMAR", "Grammar"),
                default_on: true,
            })
        }

        fn off(id: &'static str) -> Arc<Self> {
            Arc::new(Self {
                id,
                category: Category::new("STYLE", "Style"),
                default_on: false,
            })
        }

        fn in_category(id: &'static str, category: (&'static str, &'static str)) -> Arc<Self> {
            Arc::new(Self {
                id,
                category: Category::new(category.0, category.1),
                default_on: true,
            })
        }
    }

    impl Rule for FixedRule {
        fn id(&self) -> &str {
            self.id
        }

        fn is_default_on(&self) -> bool {
            self.default_on
        }

        fn category(&self) -> Category {
            self.category.clone()
        }

        fn issue_type(&self) -> IssueType {
            IssueType::Grammar
        }

        fn match_sentence(&self, sentence: &AnalyzedSentence) -> Vec<RuleMatch> {
            sentence
                .non_whitespace_tokens()
                .iter()
                .filter(|t| t.token().token() != "<S>")
                .map(|t| {
                    let start = t.token().start();
                    let length = t.token().token().len();
                    RuleMatch::new(
                        self.id,
                        start,
                        length,
                        RuleMatchRule::new(self.id, "fixed"),
                        RuleMatchContext::new(t.token().token(), start, length),
                    )
                })
                .collect()
        }
    }

    struct SentenceShapeInspector;
    impl Rule for SentenceShapeInspector {
        fn id(&self) -> &str {
            "SHAPE"
        }

        fn match_sentence(&self, sentence: &AnalyzedSentence) -> Vec<RuleMatch> {
            let tokens = sentence.tokens();
            assert!(!tokens.is_empty(), "checker must insert the <S> token");
            assert_eq!(tokens[0].token().token(), "<S>");
            assert!(tokens[0].is_sentence_start());
            assert_eq!(tokens[0].token().start(), sentence.start());
            assert!(
                tokens
                    .iter()
                    .filter(|t| t.is_whitespace())
                    .all(|t| !t.is_sentence_end())
            );
            let last_word = tokens
                .iter()
                .rfind(|t| !t.is_whitespace() && t.token().token() != "<S>")
                .expect("at least one word token");
            assert!(last_word.is_sentence_end());
            Vec::new()
        }
    }

    struct WhitespaceOnlyInspector;
    impl Rule for WhitespaceOnlyInspector {
        fn id(&self) -> &str {
            "WS"
        }

        fn match_sentence(&self, sentence: &AnalyzedSentence) -> Vec<RuleMatch> {
            assert_eq!(sentence.tokens().len(), 1, "only the <S> token remains");
            assert!(!sentence.tokens()[0].is_sentence_end());
            Vec::new()
        }
    }

    struct AssertingTextRule {
        id: &'static str,
        category: Category,
        expected_text: &'static str,
        expected_sentences: usize,
        inspect_snapshot: bool,
    }

    impl TextLevelRule for AssertingTextRule {
        fn id(&self) -> &str {
            self.id
        }

        fn category(&self) -> Category {
            self.category.clone()
        }

        fn match_text(&self, text: &str, sentences: &[AnalyzedSentence]) -> Vec<RuleMatch> {
            assert_eq!(text, self.expected_text);
            assert_eq!(sentences.len(), self.expected_sentences);
            if self.inspect_snapshot {
                let sentence = &sentences[0];
                assert_eq!(sentence.tokens()[0].token().token(), "CHANGED");
                assert_eq!(
                    sentence.pre_disambiguation_tokens()[1].token().token(),
                    "one"
                );
            }
            vec![RuleMatch::new(
                self.id,
                0,
                4,
                RuleMatchRule::new(self.id, "text"),
                RuleMatchContext::new(text.get(0..4).unwrap_or(""), 0, 4),
            )]
        }
    }

    struct ReplaceWithChanged;
    impl Disambiguator for ReplaceWithChanged {
        fn disambiguate(&self, sentence: &mut AnalyzedSentence) {
            let start = sentence.start();
            sentence.set_tokens(vec![AnalyzedTokenReadings::new(AnalyzedToken::new(
                "CHANGED",
                start,
                start + 7,
            ))]);
        }
    }

    struct PriorityFilter;
    impl LanguageMatchFilter for PriorityFilter {
        fn priority_for_id(&self, id: &str) -> i32 {
            match id {
                "HIGH" => 5,
                _ => base_priority_for_id(id),
            }
        }
    }

    struct SuffixFilter;
    impl LanguageMatchFilter for SuffixFilter {
        fn filter_rule_matches(
            &self,
            mut matches: Vec<RuleMatch>,
            _text: &str,
            _enabled_rules: &std::collections::HashSet<String>,
        ) -> Vec<RuleMatch> {
            for m in &mut matches {
                m.set_message(format!("{}-filtered", m.message()));
            }
            matches
        }
    }

    fn ids(result: &CheckResult) -> Vec<&str> {
        let mut ids: Vec<&str> = result.matches.iter().map(|m| m.rule().id()).collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    fn check_request_defaults_and_category_helpers() {
        let request = CheckRequest::new("text", Language::EnglishUs);
        assert_eq!(request.text, "text");
        assert_eq!(request.language, Language::EnglishUs);
        assert!(request.mother_tongue.is_none());
        assert!(request.enabled_rules.is_empty());
        assert!(request.disabled_rules.is_empty());
        assert!(request.enabled_categories.is_empty());
        assert!(request.disabled_categories.is_empty());
        assert!(request.level.is_none());
        assert!(!request.picky);
        assert!(!request.run_all_rules);
        assert!(request.user_words.is_empty());
        assert!(request.category_enabled("ANY"));
        assert!(!request.has_category_filters());

        let mut request = CheckRequest::new("text", Language::EnglishUs);
        request.disabled_categories = vec!["STYLE".to_string()];
        assert!(!request.category_enabled("STYLE"));
        assert!(request.category_enabled("GRAMMAR"));
        assert!(request.has_category_filters());

        let mut request = CheckRequest::new("text", Language::EnglishUs);
        request.enabled_categories = vec!["GRAMMAR".to_string()];
        assert!(!request.category_enabled("STYLE"));
        assert!(request.category_enabled("GRAMMAR"));
        assert!(request.has_category_filters());
    }

    #[test]
    fn empty_user_words_leaves_matches_byte_identical() {
        let checker = Checker::new()
            .with_word_tokenizer(Arc::new(WordSplit))
            .with_clean_overlapping_matches(false)
            .add_rule(FixedRule::on("MORFOLOGIK_RULE_EN_US"))
            .add_rule(FixedRule::on("GRAMMAR_RULE"));
        let baseline = checker.check(&CheckRequest::new("teh hello", Language::English));
        let mut empty = CheckRequest::new("teh hello", Language::English);
        empty.user_words = Vec::new();
        let explicit = checker.check(&empty);
        assert_eq!(
            serde_json::to_string(&baseline.matches).unwrap(),
            serde_json::to_string(&explicit.matches).unwrap()
        );
        assert_eq!(
            serde_json::to_string(&baseline.extended_sentence_ranges).unwrap(),
            serde_json::to_string(&explicit.extended_sentence_ranges).unwrap()
        );
        assert_eq!(
            ids(&baseline),
            vec![
                "GRAMMAR_RULE",
                "GRAMMAR_RULE",
                "MORFOLOGIK_RULE_EN_US",
                "MORFOLOGIK_RULE_EN_US"
            ]
        );
    }

    #[test]
    fn user_words_suppress_only_spelling_matches_for_exact_and_lowercase() {
        let checker = Checker::new()
            .with_word_tokenizer(Arc::new(WordSplit))
            .with_clean_overlapping_matches(false)
            .add_rule(FixedRule::on("MORFOLOGIK_RULE_EN_US"))
            .add_rule(FixedRule::on("FR_SPELLING_RULE"))
            .add_rule(FixedRule::on("GRAMMAR_RULE"));
        let mut request = CheckRequest::new("teh Hello world", Language::English);
        request.user_words = vec!["teh".to_string(), "hello".to_string()];
        let result = checker.check(&request);
        assert_eq!(
            ids(&result),
            vec![
                "FR_SPELLING_RULE",
                "GRAMMAR_RULE",
                "GRAMMAR_RULE",
                "GRAMMAR_RULE",
                "MORFOLOGIK_RULE_EN_US"
            ]
        );
        let mut request = CheckRequest::new("teh hello", Language::English);
        request.user_words = vec!["other".to_string()];
        let result = checker.check(&request);
        assert_eq!(ids(&result).len(), 6);
    }

    #[test]
    fn user_words_suppress_hunspell_and_german_speller_rules() {
        assert!(is_spelling_rule_id("HUNSPELL_RULE"));
        assert!(is_spelling_rule_id("AUSTRIAN_GERMAN_SPELLER_RULE"));
        assert!(is_spelling_rule_id("SWISS_GERMAN_SPELLER_RULE"));
        assert!(is_spelling_rule_id("HUNSPELL_RULE_AR"));
        assert!(is_spelling_rule_id("HUNSPELL_NO_SUGGEST_RULE"));
        let checker = Checker::new()
            .with_word_tokenizer(Arc::new(WordSplit))
            .with_clean_overlapping_matches(false)
            .add_rule(FixedRule::on("HUNSPELL_RULE"))
            .add_rule(FixedRule::on("AUSTRIAN_GERMAN_SPELLER_RULE"))
            .add_rule(FixedRule::on("GRAMMAR_RULE"));
        let mut request = CheckRequest::new("teh hello", Language::English);
        request.user_words = vec!["teh".to_string()];
        let result = checker.check(&request);
        assert_eq!(
            ids(&result),
            vec![
                "AUSTRIAN_GERMAN_SPELLER_RULE",
                "GRAMMAR_RULE",
                "GRAMMAR_RULE",
                "HUNSPELL_RULE"
            ]
        );
    }

    #[test]
    fn rule_enabled_by_id_direct_flags() {
        let mut run_all = CheckRequest::new("t", Language::English);
        run_all.run_all_rules = true;
        assert!(run_all.rule_enabled_by_id("ANY", false, true));
        run_all.disabled_rules = vec!["ANY".to_string()];
        assert!(
            !run_all.rule_enabled_by_id("ANY", false, true),
            "disabled rules win over run_all_rules"
        );
        let plain = CheckRequest::new("t", Language::English);
        assert!(plain.rule_enabled_by_id("ON", true, false));
        assert!(!plain.rule_enabled_by_id("OFF", false, false));
        assert!(!plain.rule_enabled_by_id("PICKY", true, true));
    }

    #[test]
    fn check_reports_one_full_range_without_a_sentence_tokenizer() {
        let checker = Checker::new()
            .with_word_tokenizer(Arc::new(WordSplit))
            .add_rule(FixedRule::on("R"));
        let result = checker.check(&CheckRequest::new("hello", Language::English));
        assert_eq!(result.sentence_ranges, vec![vec![0, 5]]);
        assert_eq!(ids(&result), vec!["R"]);
        assert_eq!(result.matches[0].offset(), 0);
        assert_eq!(result.matches[0].length(), 5);
    }

    #[test]
    fn check_splits_sentences_and_offsets_matches_absolutely() {
        let checker = Checker::new()
            .with_sentence_tokenizer(Arc::new(SplitAt(8)))
            .with_word_tokenizer(Arc::new(WordSplit))
            .add_rule(FixedRule::on("R"));
        let result = checker.check(&CheckRequest::new("one two three", Language::English));
        assert_eq!(result.sentence_ranges, vec![vec![0, 8], vec![8, 13]]);
        let mut spans: Vec<(usize, usize)> = result
            .matches
            .iter()
            .map(|m| (m.offset(), m.length()))
            .collect();
        spans.sort_unstable();
        assert_eq!(spans, vec![(0, 3), (4, 3), (8, 5)]);
    }

    #[test]
    fn check_marks_sentence_start_and_end() {
        let checker = Checker::new()
            .with_sentence_tokenizer(Arc::new(SplitAt(10)))
            .with_word_tokenizer(Arc::new(WordSplit))
            .add_rule(Arc::new(SentenceShapeInspector));
        checker.check(&CheckRequest::new("hi there. bye now.", Language::English));
    }

    #[test]
    fn check_skips_sent_end_for_whitespace_only_input() {
        let checker = Checker::new()
            .with_word_tokenizer(Arc::new(WordSplit))
            .add_rule(Arc::new(WhitespaceOnlyInspector));
        checker.check(&CheckRequest::new("   ", Language::English));
    }

    #[test]
    fn check_filters_rules_by_enabled_and_disabled_lists() {
        let checker = Checker::new()
            .with_word_tokenizer(Arc::new(WordSplit))
            .with_clean_overlapping_matches(false)
            .add_rule(FixedRule::on("ON"))
            .add_rule(FixedRule::off("OFF"));

        let plain = checker.check(&CheckRequest::new("word", Language::English));
        assert_eq!(ids(&plain), vec!["ON"]);

        let mut run_all = CheckRequest::new("word", Language::English);
        run_all.run_all_rules = true;
        assert_eq!(ids(&checker.check(&run_all)), vec!["OFF", "ON"]);

        let mut only_off = CheckRequest::new("word", Language::English);
        only_off.enabled_rules = vec!["OFF".to_string()];
        assert_eq!(ids(&checker.check(&only_off)), vec!["OFF"]);

        let mut disabled = CheckRequest::new("word", Language::English);
        disabled.disabled_rules = vec!["ON".to_string()];
        assert_eq!(ids(&checker.check(&disabled)), Vec::<&str>::new());
    }

    #[test]
    fn check_applies_category_filters_to_rules() {
        let checker = Checker::new()
            .with_word_tokenizer(Arc::new(WordSplit))
            .with_clean_overlapping_matches(false)
            .add_rule(FixedRule::in_category("G", ("GRAMMAR", "Grammar")))
            .add_rule(FixedRule::in_category("S", ("STYLE", "Style")));

        let mut allow_grammar = CheckRequest::new("word", Language::English);
        allow_grammar.enabled_categories = vec!["GRAMMAR".to_string()];
        assert_eq!(ids(&checker.check(&allow_grammar)), vec!["G"]);

        let mut deny_style = CheckRequest::new("word", Language::English);
        deny_style.disabled_categories = vec!["STYLE".to_string()];
        assert_eq!(ids(&checker.check(&deny_style)), vec!["G"]);
    }

    #[test]
    fn check_runs_text_level_rules_over_the_whole_text() {
        let checker = Checker::new()
            .with_sentence_tokenizer(Arc::new(SplitAt(9)))
            .add_text_level_rule(Arc::new(AssertingTextRule {
                id: "TL",
                category: Category::new("GRAMMAR", "Grammar"),
                expected_text: "one two. three.",
                expected_sentences: 2,
                inspect_snapshot: false,
            }));
        let result = checker.check(&CheckRequest::new("one two. three.", Language::English));
        assert_eq!(ids(&result), vec!["TL"]);
        assert_eq!(result.matches[0].offset(), 0);
        assert_eq!(result.matches[0].length(), 4);
    }

    #[test]
    fn check_applies_category_filters_to_text_level_rules() {
        let checker = Checker::new().add_text_level_rule(Arc::new(AssertingTextRule {
            id: "TL_STYLE",
            category: Category::new("STYLE", "Style"),
            expected_text: "word",
            expected_sentences: 1,
            inspect_snapshot: false,
        }));

        let mut allow_grammar = CheckRequest::new("word", Language::English);
        allow_grammar.enabled_categories = vec!["GRAMMAR".to_string()];
        assert_eq!(ids(&checker.check(&allow_grammar)), Vec::<&str>::new());

        assert_eq!(
            ids(&checker.check(&CheckRequest::new("word", Language::English))),
            vec!["TL_STYLE"]
        );
    }

    #[test]
    fn check_snapshots_tokens_before_disambiguation() {
        let checker = Checker::new()
            .with_sentence_tokenizer(Arc::new(SplitAt(8)))
            .with_word_tokenizer(Arc::new(WordSplit))
            .with_disambiguator(Arc::new(ReplaceWithChanged))
            .add_text_level_rule(Arc::new(AssertingTextRule {
                id: "SNAP",
                category: Category::new("GRAMMAR", "Grammar"),
                expected_text: "one two three",
                expected_sentences: 2,
                inspect_snapshot: true,
            }));
        checker.check(&CheckRequest::new("one two three", Language::English));
    }

    #[test]
    fn check_prefers_higher_priority_overlaps_regardless_of_order() {
        let build = |a: &'static str, b: &'static str| {
            Checker::new()
                .with_word_tokenizer(Arc::new(WordSplit))
                .with_language_filter(Arc::new(PriorityFilter))
                .add_rule(FixedRule::on(a))
                .add_rule(FixedRule::on(b))
        };
        let result = build("HIGH", "LOW").check(&CheckRequest::new("word", Language::English));
        assert_eq!(ids(&result), vec!["HIGH"]);
        let result = build("LOW", "HIGH").check(&CheckRequest::new("word", Language::English));
        assert_eq!(ids(&result), vec!["HIGH"]);
    }

    #[test]
    fn check_runs_custom_language_filter_on_matches() {
        let checker = Checker::new()
            .with_word_tokenizer(Arc::new(WordSplit))
            .with_clean_overlapping_matches(false)
            .with_language_filter(Arc::new(SuffixFilter))
            .add_rule(FixedRule::on("R"));
        let result = checker.check(&CheckRequest::new("word", Language::English));
        assert!(
            result
                .matches
                .iter()
                .all(|m| m.message().ends_with("-filtered"))
        );
    }

    #[test]
    fn check_runs_after_overlapping_hook_regardless_of_clean_filter() {
        struct AfterFilter;
        impl LanguageMatchFilter for AfterFilter {
            fn filter_rule_matches_after_overlapping(
                &self,
                mut matches: Vec<RuleMatch>,
                _text: &str,
            ) -> Vec<RuleMatch> {
                for m in &mut matches {
                    m.set_message(format!("{}-after", m.message()));
                }
                matches
            }
        }
        for clean in [true, false] {
            let checker = Checker::new()
                .with_word_tokenizer(Arc::new(WordSplit))
                .with_clean_overlapping_matches(clean)
                .with_language_filter(Arc::new(AfterFilter))
                .add_rule(FixedRule::on("R"));
            let result = checker.check(&CheckRequest::new("word", Language::English));
            assert!(
                result
                    .matches
                    .iter()
                    .all(|m| m.message().ends_with("-after")),
                "JLanguageTool.java:1197 calls filterRuleMatchesAfterOverlapping unconditionally"
            );
        }
    }

    #[test]
    fn check_passes_enabled_rule_ids_to_the_language_filter() {
        struct RecordingFilter(std::sync::Mutex<Vec<String>>);
        impl LanguageMatchFilter for RecordingFilter {
            fn filter_rule_matches(
                &self,
                matches: Vec<RuleMatch>,
                _text: &str,
                enabled_rules: &std::collections::HashSet<String>,
            ) -> Vec<RuleMatch> {
                let mut seen = self.0.lock().unwrap();
                seen.extend(enabled_rules.iter().cloned());
                matches
            }
        }
        let recorder = Arc::new(RecordingFilter(std::sync::Mutex::new(Vec::new())));
        let checker = Checker::new()
            .with_word_tokenizer(Arc::new(WordSplit))
            .with_clean_overlapping_matches(false)
            .with_language_filter(recorder.clone())
            .add_rule(FixedRule::on("ON"))
            .add_rule(FixedRule::off("OFF"));
        checker.check(&CheckRequest::new("word", Language::English));
        let mut seen = recorder.0.lock().unwrap().clone();
        seen.sort_unstable();
        assert_eq!(seen, vec!["ON"]);
    }

    #[test]
    fn check_keeps_overlapping_matches_without_clean_filter() {
        let dirty = Checker::new()
            .with_word_tokenizer(Arc::new(WordSplit))
            .with_clean_overlapping_matches(false)
            .add_rule(FixedRule::on("A"))
            .add_rule(FixedRule::on("B"));
        let result = dirty.check(&CheckRequest::new("word", Language::English));
        assert_eq!(ids(&result), vec!["A", "B"]);

        let clean = Checker::new()
            .with_word_tokenizer(Arc::new(WordSplit))
            .add_rule(FixedRule::on("A"))
            .add_rule(FixedRule::on("B"));
        let result = clean.check(&CheckRequest::new("word", Language::English));
        assert_eq!(ids(&result), vec!["B"]);
    }

    #[test]
    fn check_reports_request_language_metadata() {
        let checker = Checker::new();
        let result = checker.check(&CheckRequest::new("salut", Language::French));
        assert_eq!(result.language.code, "fr");
        assert_eq!(result.language.name, "French");
        assert_eq!(result.language.detected.code, "fr");
        assert_eq!(result.language.detected.name, "French");
        assert_eq!(result.language.detected.confidence, 1.0);
        assert!(result.matches.is_empty());
    }

    #[test]
    fn extended_ranges_trim_whitespace_edges() {
        let checker = Checker::new()
            .with_sentence_tokenizer(Arc::new(FixedRanges(vec![
                SentenceRange { start: 0, end: 7 },
                SentenceRange { start: 7, end: 11 },
            ])))
            .with_word_tokenizer(Arc::new(WordSplit));
        let result = checker.check(&CheckRequest::new("  Hi.  Bye.", Language::German));
        assert_eq!(result.sentence_ranges, vec![vec![0, 7], vec![7, 11]]);
        let first = &result.extended_sentence_ranges[0];
        assert_eq!(first.from_offset, 2);
        assert_eq!(
            first.to, 5,
            "Java adds whitespaceFix to the trimmed length (JLanguageTool.java:2195)"
        );
        assert_eq!(first.detected_languages[0].language, "de");
        assert_eq!(first.detected_languages[0].rate, 1.0);
        let second = &result.extended_sentence_ranges[1];
        assert_eq!(second.from_offset, 7);
        assert_eq!(second.to, 11);
    }

    #[test]
    fn rules_and_text_level_rules_accessors_track_registration() {
        let checker = Checker::new()
            .add_rule(FixedRule::on("A"))
            .add_rule(FixedRule::on("B"));
        assert_eq!(checker.rules().len(), 2);
        assert_eq!(checker.rules()[0].id(), "A");

        let checker = checker.set_rules(vec![FixedRule::on("C")]);
        assert_eq!(checker.rules().len(), 1);
        assert_eq!(checker.rules()[0].id(), "C");

        let text_rule: Arc<dyn TextLevelRule> = Arc::new(AssertingTextRule {
            id: "TL",
            category: Category::new("GRAMMAR", "Grammar"),
            expected_text: "t",
            expected_sentences: 1,
            inspect_snapshot: false,
        });
        let checker = checker.add_text_level_rule(text_rule);
        assert_eq!(checker.text_level_rules().len(), 1);
        assert_eq!(checker.text_level_rules()[0].id(), "TL");

        let checker = checker.set_text_level_rules(Vec::new());
        assert!(checker.text_level_rules().is_empty());
    }
}

/// Parity of the rayon sentence stage against the serial oracle: same
/// analyzed sentences, same matches in the same order, same enabled-id set.
#[cfg(test)]
mod parallel_sentence_stage_tests {
    use super::*;
    use crate::{Category, RuleMatchContext, RuleMatchRule};

    /// Splits at every ". " so a text yields several sentences with real
    /// byte offsets; the empty text yields no sentences at all.
    struct SplitSentences;
    impl SentenceTokenizer for SplitSentences {
        fn split(&self, text: &str) -> Vec<SentenceRange> {
            let mut ranges = Vec::new();
            let mut start = 0;
            while let Some(idx) = text[start..].find(". ") {
                let end = start + idx + 1;
                ranges.push(SentenceRange { start, end });
                start = end + 1;
            }
            if start < text.len() {
                ranges.push(SentenceRange {
                    start,
                    end: text.len(),
                });
            }
            ranges
        }
    }

    struct WordSplit;
    impl WordTokenizer for WordSplit {
        fn tokenize(&self, text: &str, offset: usize) -> Vec<AnalyzedTokenReadings> {
            let mut tokens = Vec::new();
            let mut pos = 0;
            for word in text.split(' ') {
                if !word.is_empty() {
                    tokens.push(AnalyzedTokenReadings::new(AnalyzedToken::new(
                        word,
                        offset + pos,
                        offset + pos + word.len(),
                    )));
                }
                pos += word.len() + 1;
            }
            tokens
        }
    }

    /// Tags every token with its uppercase form so the analyzed sentences
    /// carry per-token state that must survive the parallel stage unchanged.
    struct UppercaseTagger;
    impl Tagger for UppercaseTagger {
        fn tag(&self, tokens: &mut [AnalyzedTokenReadings]) {
            for atr in tokens.iter_mut() {
                let token = atr.token().clone();
                if token.token() == "<S>" {
                    continue;
                }
                *atr.readings_mut() = vec![
                    AnalyzedToken::new(token.token(), token.start(), token.end())
                        .with_pos_tags(vec![token.token().to_uppercase()]),
                ];
            }
        }
    }

    /// One match per word whose message names the rule and the word, so any
    /// reordering across sentences or rules shows up in the comparison.
    struct TokenRule {
        id: &'static str,
        category: Category,
        default_on: bool,
    }

    impl TokenRule {
        fn new(id: &'static str, category: &'static str, default_on: bool) -> Arc<Self> {
            Arc::new(Self {
                id,
                category: Category::new(category, category),
                default_on,
            })
        }
    }

    impl Rule for TokenRule {
        fn id(&self) -> &str {
            self.id
        }

        fn is_default_on(&self) -> bool {
            self.default_on
        }

        fn category(&self) -> Category {
            self.category.clone()
        }

        fn match_sentence(&self, sentence: &AnalyzedSentence) -> Vec<RuleMatch> {
            sentence
                .non_whitespace_tokens()
                .iter()
                .filter(|t| t.token().token() != "<S>")
                .map(|t| {
                    let start = t.token().start();
                    let length = t.token().token().len();
                    RuleMatch::new(
                        format!("{} hit {:?} at {start}", self.id, t.token().token()),
                        start,
                        length,
                        RuleMatchRule::new(self.id, "token"),
                        RuleMatchContext::new(t.token().token(), start, length),
                    )
                })
                .collect()
        }
    }

    fn checker() -> Checker {
        Checker::new()
            .with_sentence_tokenizer(Arc::new(SplitSentences))
            .with_word_tokenizer(Arc::new(WordSplit))
            .with_tagger(Arc::new(UppercaseTagger))
            .add_rule(TokenRule::new("G1", "GRAMMAR", true))
            .add_rule(TokenRule::new("OFF1", "STYLE", false))
            .add_rule(TokenRule::new("S1", "STYLE", true))
            .add_rule(TokenRule::new("G2", "GRAMMAR", true))
    }

    const TEXT: &str = "one two. three four five. six. seven eight nine ten. eleven";

    /// Every rule-selection shape the serial loop branches on.
    fn request_variants() -> Vec<(&'static str, CheckRequest)> {
        let base = || CheckRequest::new(TEXT, Language::English);
        let mut run_all = base();
        run_all.run_all_rules = true;
        let mut disabled = base();
        disabled.disabled_rules = vec!["G1".to_string()];
        let mut only_off = base();
        only_off.enabled_rules = vec!["OFF1".to_string()];
        let mut grammar_only = base();
        grammar_only.enabled_categories = vec!["GRAMMAR".to_string()];
        let mut no_style = base();
        no_style.disabled_categories = vec!["STYLE".to_string()];
        let mut nothing = base();
        nothing.disabled_rules = vec!["G1".to_string(), "S1".to_string(), "G2".to_string()];
        vec![
            ("default", base()),
            ("run_all_rules", run_all),
            ("disabled_rules", disabled),
            ("enabled_rules", only_off),
            ("enabled_categories", grammar_only),
            ("disabled_categories", no_style),
            ("everything_disabled", nothing),
        ]
    }

    fn sorted(ids: &std::collections::HashSet<String>) -> Vec<&str> {
        let mut ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        ids.sort_unstable();
        ids
    }

    fn assert_stage_parity(checker: &Checker, name: &str, request: &CheckRequest) {
        let ranges = checker.split_sentences(&request.text);
        let (serial_sentences, serial_matches, serial_ids) =
            checker.check_sentences_serial(&request.text, &ranges, request);
        let (parallel_sentences, parallel_matches, parallel_ids) =
            checker.check_sentences_parallel(&request.text, &ranges, request);

        let serial_sentences: Vec<String> =
            serial_sentences.iter().map(|s| format!("{s:?}")).collect();
        let parallel_sentences: Vec<String> = parallel_sentences
            .iter()
            .map(|s| format!("{s:?}"))
            .collect();
        assert_eq!(
            serial_sentences, parallel_sentences,
            "{name}: analyzed sentences differ"
        );
        assert_eq!(
            format!("{serial_matches:?}"),
            format!("{parallel_matches:?}"),
            "{name}: matches differ (content or order)"
        );
        assert_eq!(
            sorted(&serial_ids),
            sorted(&parallel_ids),
            "{name}: enabled rule ids differ"
        );
    }

    #[test]
    fn parallel_sentence_stage_matches_serial() {
        let checker = checker();
        for (name, request) in request_variants() {
            assert_stage_parity(&checker, name, &request);
        }
    }

    #[test]
    fn parallel_sentence_stage_keeps_sentence_then_rule_order() {
        let checker = checker();
        let request = CheckRequest::new(TEXT, Language::English);
        let ranges = checker.split_sentences(TEXT);
        assert_eq!(ranges.len(), 5, "the fixture must span several sentences");
        let (_, matches, _) = checker.check_sentences_parallel(TEXT, &ranges, &request);

        let mut expected = Vec::new();
        for range in &ranges {
            for id in ["G1", "S1", "G2"] {
                let mut pos = range.start;
                for word in TEXT[range.start..range.end].split(' ') {
                    if !word.is_empty() {
                        expected.push((id, pos));
                    }
                    pos += word.len() + 1;
                }
            }
        }
        let actual: Vec<(&str, usize)> = matches
            .iter()
            .map(|m| (m.rule().id(), m.offset()))
            .collect();
        assert_eq!(
            actual, expected,
            "sentence-major, then rule registration order"
        );
    }

    #[test]
    fn parallel_sentence_stage_with_zero_sentences_matches_serial() {
        let checker = checker();
        let request = CheckRequest::new("", Language::English);
        let ranges = checker.split_sentences("");
        assert!(
            ranges.is_empty(),
            "the empty text yields no sentence ranges"
        );
        assert_stage_parity(&checker, "zero_sentences", &request);
        let (sentences, matches, ids) = checker.check_sentences_parallel("", &ranges, &request);
        assert!(sentences.is_empty());
        assert!(matches.is_empty());
        assert!(
            ids.is_empty(),
            "the serial loop never ran, so no sentence-rule id was inserted"
        );
    }

    #[test]
    fn check_matches_the_serial_oracle() {
        let checker = checker();
        for (name, request) in request_variants() {
            let parallel = checker.check(&request);
            let serial = checker.check_serial(&request);
            assert_eq!(
                serde_json::to_string(&parallel).unwrap(),
                serde_json::to_string(&serial).unwrap(),
                "{name}: the parallel check must serialize identically to the serial oracle"
            );
        }
    }

    #[test]
    fn check_matches_the_serial_oracle_with_filters_and_text_rules() {
        struct OneTextRule;
        impl TextLevelRule for OneTextRule {
            fn id(&self) -> &str {
                "TL"
            }
            fn category(&self) -> Category {
                Category::new("GRAMMAR", "Grammar")
            }
            fn match_text(&self, text: &str, _sentences: &[AnalyzedSentence]) -> Vec<RuleMatch> {
                vec![RuleMatch::new(
                    format!("text rule over {text:?}"),
                    0,
                    3,
                    RuleMatchRule::new("TL", "text"),
                    RuleMatchContext::new(&text[0..3], 0, 3),
                )]
            }
        }

        for clean in [true, false] {
            let checker = checker()
                .with_clean_overlapping_matches(clean)
                .add_text_level_rule(Arc::new(OneTextRule));
            let request = CheckRequest::new(TEXT, Language::English);
            assert_eq!(
                serde_json::to_string(&checker.check(&request)).unwrap(),
                serde_json::to_string(&checker.check_serial(&request)).unwrap(),
                "clean_overlapping_matches = {clean}"
            );
        }
    }
}
