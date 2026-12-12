use og_core::RuleMatch;
use regex::Regex;

pub fn accept_rule_match(rm: &RuleMatch, regexp: &str) -> Option<RuleMatch> {
    let Ok(re) = Regex::new(&format!("^(?:{regexp})$")) else {
        return Some(rm.clone());
    };
    let kept: Vec<_> = rm
        .replacements()
        .iter()
        .filter(|r| !re.is_match(r.value()))
        .cloned()
        .collect();
    if kept.is_empty() {
        return None;
    }
    let mut out = rm.clone();
    out.set_replacements(kept);
    Some(out)
}
