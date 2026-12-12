use og_core::{AnalyzedTokenReadings, RuleMatch, SuggestedReplacement};

use super::token_scan::pattern_slice;

fn number_value(word: &str) -> Option<f32> {
    Some(match word {
        "zero" => 0.0,
        "mig" => 0.5,
        "un" | "u" | "una" => 1.0,
        "dos" | "dues" => 2.0,
        "tres" => 3.0,
        "quatre" => 4.0,
        "cinc" => 5.0,
        "sis" => 6.0,
        "set" => 7.0,
        "vuit" | "huit" => 8.0,
        "nou" => 9.0,
        "deu" => 10.0,
        "onze" => 11.0,
        "dotze" => 12.0,
        "tretze" => 13.0,
        "catorze" => 14.0,
        "quinze" => 15.0,
        "setze" => 16.0,
        "disset" | "desset" | "dèsset" => 17.0,
        "divuit" | "devuit" | "díhuit" => 18.0,
        "dinou" | "denou" | "dènou" | "dèneu" => 19.0,
        "vint" => 20.0,
        "trenta" => 30.0,
        "quaranta" => 40.0,
        "cinquanta" => 50.0,
        "seixanta" => 60.0,
        "setanta" => 70.0,
        "vuitanta" => 80.0,
        "huitanta" => 80.0,
        "noranta" => 90.0,
        _ => return None,
    })
}

fn multiplier_value(word: &str) -> Option<f32> {
    Some(match word {
        "cent" | "cents" => 100.0,
        "mil" => 1000.0,
        "milió" | "milions" => 1000000.0,
        "bilió" | "bilions" => 1.0e13,
        "trilió" | "trilions" => 1.0e19,
        _ => return None,
    })
}

fn format_number(d: f32, percentage: bool) -> String {
    let mut result = if d == d.trunc() {
        format!("{}", d as i64)
    } else {
        format!("{d}")
    };
    if percentage {
        result.push_str("\u{202F}%");
    }
    result.replace('.', ",")
}

fn is_percentage(pattern_tokens: &[&AnalyzedTokenReadings], i: usize) -> bool {
    pattern_tokens[i].token().token() == "cent"
        && pattern_tokens[i - 1].token().token().to_lowercase() == "per"
}

pub fn accept_rule_match(
    rm: &RuleMatch,
    tokens: &[&AnalyzedTokenReadings],
    matched_positions: &[usize],
) -> Option<RuleMatch> {
    let pattern_tokens = pattern_slice(tokens, matched_positions);
    let from_pos = rm.offset();
    let to_pos = rm.offset() + rm.length();
    let mut total = 0.0f32;
    let mut current = 0.0f32;
    let mut total_decimal = 0.0f32;
    let mut current_decimal = 0.0f32;
    let mut added_zeros = 0i32;
    let mut percentage = false;
    let mut decimal = false;
    let mut pos_word = 0usize;
    while pos_word < pattern_tokens.len() && pattern_tokens[pos_word].token().end() <= to_pos {
        if pattern_tokens[pos_word].token().start() >= from_pos
            && pattern_tokens[pos_word].token().end() <= to_pos
        {
            let form = pattern_tokens[pos_word].token().token().to_lowercase();
            if pos_word > 0 && is_percentage(pattern_tokens, pos_word) {
                percentage = true;
                break;
            }
            if form.eq_ignore_ascii_case("comma") || form.eq_ignore_ascii_case("coma") {
                decimal = true;
                pos_word += 1;
                continue;
            }
            for sub_form in form.split('-') {
                if !decimal {
                    if let Some(value) = number_value(sub_form) {
                        current += value;
                    } else if let Some(multiplier) = multiplier_value(sub_form) {
                        if current == 0.0 {
                            current = 1.0;
                        }
                        total += current * multiplier;
                        current = 0.0;
                    }
                } else if let Some(value) = number_value(sub_form) {
                    let zeros_to_add = format_number(value, false).len() as i32;
                    current_decimal +=
                        (value as f64 / 10f64.powi(added_zeros + zeros_to_add)) as f32;
                    added_zeros += 1;
                }
            }
        }
        pos_word += 1;
    }
    total += current;
    total_decimal += current_decimal;
    total += total_decimal;
    let suggestion = format_number(total, percentage);
    let mut out = rm.clone();
    let mut replacements = out.replacements().to_vec();
    replacements.push(SuggestedReplacement::new(suggestion));
    out.set_replacements(replacements);
    Some(out)
}
