use og_core::{AnalyzedTokenReadings, RuleMatch};

pub fn accept_rule_match(
    rm: &RuleMatch,
    sentence_text: &str,
    tokens: &[&AnalyzedTokenReadings],
    matched_positions: &[usize],
    whitespace_char: &str,
    position: usize,
) -> Option<RuleMatch> {
    if position == 0 {
        return Some(rm.clone());
    }
    let Some(&idx) = matched_positions.get(position - 1) else {
        return Some(rm.clone());
    };
    let Some(tok) = tokens.get(idx) else {
        return Some(rm.clone());
    };
    let whitespace_before = if idx > 0 {
        let prev_end = tokens[idx - 1].token().end();
        sentence_text
            .get(prev_end..tok.token().start())
            .unwrap_or("")
    } else {
        ""
    };
    if whitespace_before == whitespace_char {
        None
    } else {
        Some(rm.clone())
    }
}
