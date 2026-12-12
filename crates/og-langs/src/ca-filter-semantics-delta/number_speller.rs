use og_core::{AnalyzedTokenReadings, RuleMatch, SuggestedReplacement};

use super::token_scan::{has_any_partial_pos_tag, uppercase_first_char};

const UNDER_TWENTY: [&str; 20] = [
    "zero", "un", "dos", "tres", "quatre", "cinc", "sis", "set", "vuit", "nou", "deu", "onze",
    "dotze", "tretze", "catorze", "quinze", "setze", "disset", "divuit", "dinou",
];

const TENS: [&str; 10] = [
    "",
    "",
    "vint",
    "trenta",
    "quaranta",
    "cinquanta",
    "seixanta",
    "setanta",
    "vuitanta",
    "noranta",
];

const MAX_SPELLED: u128 = 1_000_000_000_000_000_000_000_000_000_000;

pub fn get_spelled_number(spec: &str) -> String {
    let (feminine, rest) = if let Some(stripped) = spec.strip_prefix("feminine ") {
        (true, stripped.trim_start())
    } else if let Some(stripped) = spec.strip_prefix("masculine ") {
        (false, stripped.trim_start())
    } else {
        (false, spec)
    };
    let Some(masculine) = spell_number_masculine(rest) else {
        return String::new();
    };
    if feminine {
        feminine_convert(&masculine)
    } else {
        masculine
    }
}

fn spell_number_masculine(rest: &str) -> Option<String> {
    if rest.is_empty() || rest.contains('.') || rest.contains(',') {
        return None;
    }
    if let Some(prefix) = rest.strip_suffix(['k', 'K'])
        && !prefix.is_empty()
        && prefix.bytes().all(|b| b.is_ascii_digit())
    {
        let head = spell_int(prefix.parse::<u128>().ok()?)?;
        return Some(format!("{head} mil"));
    }
    let (negative, digits) = match rest
        .strip_prefix('-')
        .or_else(|| rest.strip_prefix('\u{2212}'))
    {
        Some(stripped) => (true, stripped),
        None => (false, rest),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value: u128 = digits.parse().ok()?;
    let spelled = spell_int(value)?;
    Some(if negative {
        format!("menys {spelled}")
    } else {
        spelled
    })
}

fn spell_int(value: u128) -> Option<String> {
    if value >= MAX_SPELLED {
        return None;
    }
    if value < 20 {
        return Some(UNDER_TWENTY[value as usize].to_string());
    }
    if value < 30 {
        if value == 20 {
            return Some("vint".to_string());
        }
        return Some(format!("vint-i-{}", spell_int(value - 20)?));
    }
    if value < 100 {
        let tens = TENS[(value / 10) as usize];
        let unit = value % 10;
        return Some(if unit == 0 {
            tens.to_string()
        } else {
            format!("{tens}-{}", spell_int(unit)?)
        });
    }
    if value < 1000 {
        let digit = value / 100;
        let rest = value % 100;
        let head = if digit == 1 {
            "cent".to_string()
        } else {
            format!("{}-cents", spell_int(digit)?)
        };
        return Some(if rest == 0 {
            head
        } else {
            format!("{head} {}", spell_int(rest)?)
        });
    }
    for (scale, singular, plural) in [
        (
            1_000_000_000_000_000_000_000_000u128,
            "un quadrilió",
            "quadrilions",
        ),
        (1_000_000_000_000_000_000u128, "un trilió", "trilions"),
        (1_000_000_000_000u128, "un bilió", "bilions"),
        (1_000_000u128, "un milió", "milions"),
    ] {
        if value >= scale {
            let quotient = value / scale;
            let rest = value % scale;
            let head = if quotient == 1 {
                singular.to_string()
            } else {
                format!("{} {plural}", spell_int(quotient)?)
            };
            return Some(if rest == 0 {
                head
            } else {
                format!("{head} {}", spell_int(rest)?)
            });
        }
    }
    let quotient = value / 1000;
    let rest = value % 1000;
    let head = if quotient == 1 {
        "mil".to_string()
    } else {
        format!("{} mil", spell_int(quotient)?)
    };
    Some(if rest == 0 {
        head
    } else {
        format!("{head} {}", spell_int(rest)?)
    })
}

fn last_un_position(s: &str) -> Option<usize> {
    let mut found = None;
    let mut idx = 0usize;
    while idx + 1 < s.len() {
        if s.is_char_boundary(idx) && s[idx..].starts_with("un") {
            let after = s[idx + 2..].chars().next();
            if after != Some('a') {
                found = Some(idx);
            }
        }
        idx += 1;
    }
    found
}

fn feminine_convert(s: &str) -> String {
    if let Some(idx) = s.rfind("ili") {
        let (prefix, rest) = s.split_at(idx + 3);
        return format!("{prefix}{}", feminine_convert(rest));
    }
    if let Some(pos) = last_un_position(s) {
        let converted = format!("{}una{}", &s[..pos], &s[pos + 2..]);
        return feminine_convert(&converted);
    }
    if let Some(pos) = s.rfind("dos") {
        let converted = format!("{}dues{}", &s[..pos], &s[pos + 3..]);
        return feminine_convert(&converted);
    }
    if let Some(pos) = s.rfind("cents") {
        let converted = format!("{}centes{}", &s[..pos], &s[pos + 5..]);
        return feminine_convert(&converted);
    }
    s.to_string()
}

pub fn accept_rule_match(
    rm: &RuleMatch,
    tokens: &[&AnalyzedTokenReadings],
    pattern_token_pos: usize,
    number_to_spell: &str,
    gender: &str,
) -> Option<RuleMatch> {
    let stripped = number_to_spell.replace('.', "");
    let spec = if gender == "feminine" {
        format!("feminine {stripped}")
    } else {
        stripped
    };
    let mut spelled_number = get_spelled_number(&spec);
    let at_sentence_start = pattern_token_pos <= 1
        || pattern_token_pos
            .checked_sub(1)
            .and_then(|prev| tokens.get(prev))
            .is_some_and(|token| has_any_partial_pos_tag(token, &["SENT_START"]));
    if at_sentence_start {
        spelled_number = uppercase_first_char(&spelled_number);
    }
    let word_count_source = spelled_number.replace("-i-", " ").replace('-', " ");
    let mut words: Vec<&str> = word_count_source.split(' ').collect();
    while words.last().is_some_and(|w| w.is_empty()) {
        words.pop();
    }
    if !spelled_number.is_empty() && words.len() < 4 {
        let mut out = rm.clone();
        out.set_replacements(vec![SuggestedReplacement::new(spelled_number)]);
        Some(out)
    } else {
        None
    }
}
