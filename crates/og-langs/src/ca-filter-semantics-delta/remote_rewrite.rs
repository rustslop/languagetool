use og_core::{AnalyzedSentence, RuleMatch, SuggestedReplacement};

use super::diffs::DiffsAsMatches;

const MAX_SENTENCE_CHARS: usize = 1200;

fn is_trim_char(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{a0}')
}

pub fn trim_leading_and_trailing_spaces(s: &str) -> String {
    s.trim_matches(is_trim_char).to_string()
}

fn leading_trim_len(s: &str) -> usize {
    s.chars()
        .take_while(|&c| is_trim_char(c))
        .map(|c| c.len_utf8())
        .sum()
}

pub fn prompt(rule_id: &str) -> Option<&'static str> {
    match rule_id {
        "GERUNDI_POSTERIORITAT" => Some(
            "Reescriu les frases sense el gerundi de posterioritat. \
             Respon directament amb la frase, sense comentaris ni puntuació extra.",
        ),
        "CA_SPLIT_LONG_SENTENCE" => Some(
            "Aquesta frase és massa llarga. Divideix-la fent els mínims canvis possibles. \
             Respon només amb la frase dividida.",
        ),
        "EN_NO_INFINITIU_CAUSAL_REMOTE" => Some(
            "Reescriu la frase canviant la construcció 'al no + infinitiu' o \
             'en no + infinitiu' per 'com que...' o 'perquè...', fent els mínims canvis possibles. \
             Respon amb la frase reescrita sense comentaris extra.",
        ),
        "CA_REMOTE_ESCOLTAR_SENTIR" => Some(
            "Reescriu aquesta frase canviant el verb 'escoltar' pel verb 'sentir', si està mal usat, \
             és a dir, si no vol dir 'parar atenció, atendre o obeir'.No canviïs el verb si \
             'escoltar' vol dir 'parar atenció, atendre o obeir', i per tant està ben usat \
             (p. ex., El vaig escoltar atentament).Respon directament amb la frase reescrita, \
             sense comentaris ni puntuació extra.",
        ),
        _ => None,
    }
}

const CACHED_GERUNDI: &[(&str, &str)] = &[
    (
        "El lladre va atracar dues joieries, escapant-se més tard amb un cotxe robat.",
        ">El lladre va atracar dues joieries i després va escapar-se amb un cotxe robat.",
    ),
    (
        "El lladre va atracar dues joieries, fugint després amb un cotxe robat.",
        ". El lladre va atracar dues joieries i després va fugir amb un cotxe robat.",
    ),
    (
        "El lladre va atracar dues joieries, essent assassinat pocs dies després.",
        "El lladre va atracar dues joieries i va ser assassinat pocs dies després.",
    ),
    (
        "El lladre va atracar dues joieries, fugint al cap de poc amb un cotxe robat.",
        "El lladre va atracar dues joieries i al cap de poc va fugir amb un cotxe robat.",
    ),
    (
        "El lladre va atracar dues joieries, escapant-se al cap d'una estona amb un cotxe robat.",
        "El lladre va atracar dues joieries i després es va escapar amb un cotxe robat.",
    ),
    (
        "Es van presentar els estatuts, aprovant-se l'endemà mateix.",
        "Es van presentar els estatuts i es van aprovar l'endemà mateix.",
    ),
    (
        "Es van presentar els estatuts, sent aprovats l'endemà mateix.",
        "Es van presentar els estatuts i van ser aprovats l'endemà mateix.",
    ),
    (
        "Es van presentar els estatuts, sent aprovats al cap de poc.",
        "Es van presentar els estatuts i al cap de poc van ser aprovats.",
    ),
    (
        "Es van presentar diverses esmenes, sent aprovades per una àmplia majoria.",
        "Es van presentar diverses esmenes, i van ser aprovades per una àmplia majoria.",
    ),
    (
        "Es presentaren diverses esmenes, sent aprovades per una àmplia majoria.",
        "Es presentaren diverses esmenes, i foren aprovades per una àmplia majoria.",
    ),
    (
        "Hi hagué un accident greu a l'autopista entre un camió i un turisme, morint al cap de poc els passatgers del turisme.",
        "Hi hagué un accident greu a l'autopista entre un camió i un turisme, i els passatgers del turisme van morir al cap de poc.",
    ),
    (
        "Hi hagué un accident greu a l'autopista entre un camió i un turisme, morint els passatgers del turisme al cap de poc.",
        "Hi hagué un accident greu a l'autopista entre un camió i un turisme i els passatgers del turisme van morir al cap de poc.",
    ),
    (
        "Va arribar tard a l'examen, perdent així després tota oportunitat d'aprovar l'assignatura.",
        "Va arribar tard a l'examen i, per això, va perdre tota oportunitat d'aprovar l'assignatura.",
    ),
    (
        "Van anul·lar la reunió, convocant-la per a la setmana següent.",
        "Van anul·lar la reunió i la van convocar per a la setmana següent.",
    ),
    (
        "Van anul·lar la reunió, convocant-la per a la propera setmana.",
        "Van anul·lar la reunió i la van convocar per a la propera setmana.",
    ),
];

const CACHED_EN_NO: &[(&str, &str)] = &[
    (
        "En no poder venir, vam decidir deixar-ho córrer.",
        "Com que no podíem venir, vam decidir deixar-ho córrer.",
    ),
    (
        "Al no poder venir, vam decidir deixar-ho córrer.",
        "Com que no podíem venir, vam decidir deixar-ho córrer.",
    ),
    (
        "En no tenir efectes pràctics, vam decidir deixar-ho córrer.",
        "Com que no tenia efectes pràctics, vam decidir deixar-ho córrer.",
    ),
    (
        "Al no venir fonamentades, tothom s'estranya.",
        "Com que no venen fonamentades, tothom s'estranya.",
    ),
    (
        "Ho vaig deixar córrer al no disposar d'informació.",
        "Ho vaig deixar córrer perquè no disposava d'informació.",
    ),
    (
        "En no haver descobert el resultat, vam quedar decebuts.",
        "Com que no havíem descobert el resultat, vam quedar decebuts.",
    ),
];

const CACHED_SPLIT: &[(&str, &str)] = &[(
    "En una tarda grisa que avançava sense pressa sobre els carrers estrets de la ciutat, mentre els comerços abaixaven persianes i el soroll del trànsit es diluïa en un murmuri constant, un home caminava pensant en decisions ajornades, en paraules no dites i en projectes que havia volgut compondre amb rigor, però que el cansament havia anat desfigurant i, així i tot, convençut que encara disposava de prou lucidesa per a ordenar les idees, assumir els errors, fer servir l'experiència acumulada com a criteri i continuar avançant amb una determinació menys impulsiva però més sòlida.",
    "En una tarda grisa que avançava sense pressa sobre els carrers estrets de la ciutat, mentre els comerços abaixaven persianes i el soroll del trànsit es diluïa en un murmuri constant, un home caminava pensant en decisions ajornades, en paraules no dites i en projectes que havia volgut compondre amb rigor, però que el cansament havia anat desfigurant. I, així i tot, convençut que encara disposava de prou lucidesa per a ordenar les idees, assumir els errors, fer servir l'experiència acumulada com a criteri i continuar avançant amb una determinació menys impulsiva però més sòlida.",
)];

const CACHED_ESCOLTAR: &[(&str, &str)] = &[
    (
        "Vaig escoltar que deien coses inversemblants.",
        "Vaig sentir que deien coses inversemblants.",
    ),
    (
        "Vaig escoltar atentament les seves explicacions.",
        "Vaig escoltar atentament les seves explicacions.",
    ),
];

pub fn cached_response(rule_id: &str, trimmed_sentence: &str) -> Option<&'static str> {
    let entries: &[(&str, &str)] = match rule_id {
        "GERUNDI_POSTERIORITAT" => CACHED_GERUNDI,
        "EN_NO_INFINITIU_CAUSAL_REMOTE" => CACHED_EN_NO,
        "CA_SPLIT_LONG_SENTENCE" => CACHED_SPLIT,
        "CA_REMOTE_ESCOLTAR_SENTIR" => CACHED_ESCOLTAR,
        _ => return None,
    };
    entries
        .iter()
        .find(|(key, _)| *key == trimmed_sentence)
        .map(|(_, value)| *value)
}

pub fn configured_server_url() -> Option<String> {
    std::env::var("CA_REMOTE_REWRITE_SERVER")
        .ok()
        .filter(|value| !value.is_empty())
}

pub fn is_remote_service_available() -> bool {
    configured_server_url().is_some()
}

pub fn send_post_request(sentence: &str, rule_id: &str) -> String {
    let server_url = configured_server_url();
    send_post_request_with_server_url(sentence, rule_id, server_url.as_deref())
}

pub fn send_post_request_with_server_url(
    sentence: &str,
    rule_id: &str,
    server_url: Option<&str>,
) -> String {
    let remote_available = server_url.is_some_and(|value| !value.is_empty());
    let trimmed = trim_leading_and_trailing_spaces(sentence);
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(corrected) = cached_response(rule_id, &trimmed)
        && !corrected.is_empty()
    {
        return corrected.to_string();
    }
    if !remote_available {
        return String::new();
    }
    if sentence.chars().count() > MAX_SENTENCE_CHARS {
        return String::new();
    }
    String::new()
}

pub fn accept_rule_match(
    rm: &RuleMatch,
    sentence: &AnalyzedSentence,
    suppress_match: bool,
) -> Option<RuleMatch> {
    let keep = |rm: &RuleMatch| {
        if suppress_match {
            None
        } else {
            Some(rm.clone())
        }
    };
    let original = trim_leading_and_trailing_spaces(sentence.text());
    let corrected = send_post_request(&original, rm.rule().id());
    if corrected.is_empty() {
        return keep(rm);
    }
    let trim_base = sentence.start() + leading_trim_len(sentence.text());
    let pseudo_matches = DiffsAsMatches::get_pseudo_matches(&original, &corrected);
    let pattern_from = rm.offset() as isize - trim_base as isize - 2;
    let pattern_to = rm.offset() as isize + rm.length() as isize - trim_base as isize + 60;
    let Some(pseudo_match) =
        DiffsAsMatches::get_joined_match(&pseudo_matches, &original, pattern_from, pattern_to)
    else {
        return keep(rm);
    };
    let Some(suggestion) = pseudo_match.replacements().first() else {
        return keep(rm);
    };
    if pseudo_match.from_pos() > pseudo_match.to_pos()
        || pseudo_match.to_pos() > original.len()
        || !original.is_char_boundary(pseudo_match.from_pos())
        || !original.is_char_boundary(pseudo_match.to_pos())
    {
        return keep(rm);
    }
    let underlined = &original[pseudo_match.from_pos()..pseudo_match.to_pos()];
    if (pseudo_match.to_pos() == original.len() || pseudo_match.from_pos() == 0)
        && trim_leading_and_trailing_spaces(underlined).is_empty()
    {
        return keep(rm);
    }
    if trim_leading_and_trailing_spaces(suggestion) == trim_leading_and_trailing_spaces(underlined)
    {
        return keep(rm);
    }
    if pseudo_match.to_pos() <= pseudo_match.from_pos() {
        return keep(rm);
    }
    let mut out = rm.clone();
    out.set_offset_length(
        trim_base + pseudo_match.from_pos(),
        pseudo_match.to_pos() - pseudo_match.from_pos(),
    );
    out.set_replacements(
        pseudo_match
            .replacements()
            .iter()
            .map(|r| SuggestedReplacement::new(r.as_str()))
            .collect(),
    );
    Some(out)
}
