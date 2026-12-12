use super::token_scan::is_punctuation_mark;

#[derive(Clone, Debug)]
pub struct PseudoMatch {
    replacements: Vec<String>,
    from_pos: usize,
    to_pos: usize,
}

impl PseudoMatch {
    pub fn new(replacement: String, from_pos: usize, to_pos: usize) -> Self {
        Self {
            replacements: vec![replacement],
            from_pos,
            to_pos,
        }
    }

    pub fn replacements(&self) -> &[String] {
        &self.replacements
    }

    pub fn replacement(&self) -> &str {
        self.replacements.first().map(String::as_str).unwrap_or("")
    }

    pub fn from_pos(&self) -> usize {
        self.from_pos
    }

    pub fn to_pos(&self) -> usize {
        self.to_pos
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DeltaType {
    Insert,
    Delete,
    Change,
}

#[derive(Clone, Debug)]
struct Delta {
    ty: DeltaType,
    source_pos: isize,
    source_lines: Vec<String>,
    target_lines: Vec<String>,
}

struct PathNode {
    i: isize,
    j: isize,
    snake: bool,
    bootstrap: bool,
    prev: Option<usize>,
}

fn path_node_new(
    arena: &mut Vec<PathNode>,
    i: isize,
    j: isize,
    snake: bool,
    bootstrap: bool,
    prev: Option<usize>,
) -> usize {
    let prev = if snake {
        prev
    } else {
        prev.and_then(|idx| previous_snake(arena, idx))
    };
    arena.push(PathNode {
        i,
        j,
        snake,
        bootstrap,
        prev,
    });
    arena.len() - 1
}

fn previous_snake(arena: &[PathNode], idx: usize) -> Option<usize> {
    let node = &arena[idx];
    if node.bootstrap {
        return None;
    }
    if !node.snake
        && let Some(prev) = node.prev
    {
        return previous_snake(arena, prev);
    }
    Some(idx)
}

fn node_i(arena: &[PathNode], idx: Option<usize>) -> isize {
    idx.map(|i| arena[i].i).unwrap_or(0)
}

fn build_path(orig: &[String], rev: &[String]) -> (Vec<PathNode>, Option<usize>) {
    let mut arena: Vec<PathNode> = Vec::new();
    let n = orig.len() as isize;
    let m = rev.len() as isize;
    let max = n + m + 1;
    let size = 1 + 2 * max;
    let middle = size / 2;
    let mut diagonal: Vec<Option<usize>> = vec![None; size as usize];
    let boot = path_node_new(&mut arena, 0, -1, true, true, None);
    diagonal[(middle + 1) as usize] = Some(boot);
    for d in 0..max {
        let mut k = -d;
        while k <= d {
            let kmiddle = middle + k;
            let kplus = kmiddle + 1;
            let kminus = kmiddle - 1;
            let (prev, mut i) = if k == -d
                || (k != d
                    && node_i(&arena, diagonal[kminus as usize])
                        < node_i(&arena, diagonal[kplus as usize]))
            {
                let p = diagonal[kplus as usize];
                (p, node_i(&arena, p))
            } else {
                let p = diagonal[kminus as usize];
                (p, node_i(&arena, p) + 1)
            };
            diagonal[kminus as usize] = None;
            let mut j = i - k;
            let mut node = path_node_new(&mut arena, i, j, false, false, prev);
            while i < n && j < m && orig[i as usize] == rev[j as usize] {
                i += 1;
                j += 1;
            }
            if i != arena[node].i {
                node = path_node_new(&mut arena, i, j, true, false, Some(node));
            }
            diagonal[kmiddle as usize] = Some(node);
            if i >= n && j >= m {
                return (arena, Some(node));
            }
            k += 2;
        }
        let clear = middle + d - 1;
        if clear >= 0 && (clear as usize) < diagonal.len() {
            diagonal[clear as usize] = None;
        }
    }
    (arena, None)
}

#[derive(Clone, Copy)]
struct Change {
    ty: DeltaType,
    start_original: isize,
    end_original: isize,
    start_revised: isize,
    end_revised: isize,
}

fn build_revision(arena: &[PathNode], actual: Option<usize>) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut path = actual;
    if let Some(idx) = path
        && arena[idx].snake
    {
        path = arena[idx].prev;
    }
    while let Some(idx) = path
        && let Some(prev_idx) = arena[idx].prev
        && arena[prev_idx].j >= 0
    {
        if arena[idx].snake {
            break;
        }
        let i = arena[idx].i;
        let j = arena[idx].j;
        path = arena[prev_idx].prev;
        let ianchor = arena[prev_idx].i;
        let janchor = arena[prev_idx].j;
        let ty = if ianchor == i && janchor != j {
            DeltaType::Insert
        } else if ianchor != i && janchor == j {
            DeltaType::Delete
        } else {
            DeltaType::Change
        };
        changes.push(Change {
            ty,
            start_original: ianchor,
            end_original: i,
            start_revised: janchor,
            end_revised: j,
        });
        if let Some(p) = path
            && arena[p].snake
        {
            path = arena[p].prev;
        }
    }
    changes
}

fn diff_deltas(orig: &[String], rev: &[String]) -> Vec<Delta> {
    let (arena, end) = build_path(orig, rev);
    let mut changes = build_revision(&arena, end);
    changes.sort_by_key(|c| c.start_original);
    changes
        .into_iter()
        .map(|c| Delta {
            ty: c.ty,
            source_pos: c.start_original,
            source_lines: orig[c.start_original as usize..c.end_original as usize].to_vec(),
            target_lines: rev[c.start_revised as usize..c.end_revised as usize].to_vec(),
        })
        .collect()
}

fn is_word_whitespace_char(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

fn is_split_punct_char(c: char) -> bool {
    matches!(
        c,
        ',' | '.' | '[' | ']' | '(' | ')' | '{' | '}' | '/' | '\\' | '*' | '+' | '-' | '#'
    )
}

pub fn split_by_word(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        let mut token = String::new();
        if is_word_whitespace_char(c) {
            while let Some(&ch) = chars.peek() {
                if !is_word_whitespace_char(ch) {
                    break;
                }
                token.push(ch);
                chars.next();
            }
        } else if is_split_punct_char(c) {
            token.push(c);
            chars.next();
        } else {
            while let Some(&ch) = chars.peek() {
                if is_word_whitespace_char(ch) || is_split_punct_char(ch) {
                    break;
                }
                token.push(ch);
                chars.next();
            }
        }
        out.push(token);
    }
    out
}

fn is_whitespace_str(s: &str) -> bool {
    if s == "\u{2}" || s == "\u{1}" {
        return false;
    }
    if s == "\u{feff}" {
        return true;
    }
    let trimmed = s.trim_matches(|c: char| c <= ' ');
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.chars().count() == 1 {
        if s == "\u{200b}" || s == "\u{a0}" || s == "\u{202f}" {
            return true;
        }
        return trimmed.chars().next().is_some_and(char::is_whitespace);
    }
    false
}

fn first_char(s: &str) -> Option<char> {
    s.chars().next()
}

fn last_char(s: &str) -> Option<char> {
    s.chars().next_back()
}

fn drop_first_char(s: &str) -> &str {
    &s[first_char(s).map_or(0, |c| c.len_utf8())..]
}

fn drop_last_char(s: &str) -> &str {
    match last_char(s) {
        Some(c) => &s[..s.len() - c.len_utf8()],
        None => s,
    }
}

fn byte_slice(s: &str, from: isize, to: isize) -> String {
    let len = s.len() as isize;
    let from = from.clamp(0, len) as usize;
    let to = to.clamp(0, len) as usize;
    if from >= to {
        return String::new();
    }
    let mut from = from;
    while from < to && !s.is_char_boundary(from) {
        from += 1;
    }
    let mut to = to;
    while to > from && !s.is_char_boundary(to) {
        to -= 1;
    }
    s[from..to].to_string()
}

fn position_from_token_index(tokens: &[String], token_index: isize) -> isize {
    let mut position = 0isize;
    let mut i = 0isize;
    while i < token_index && i < tokens.len() as isize {
        position += tokens[i as usize].len() as isize;
        i += 1;
    }
    position
}

fn suffix_after_underlined(replacement: &str, underlined: &str) -> String {
    let skip = underlined.chars().count();
    replacement.chars().skip(skip).collect()
}

const MAX_CONTIGUOUS_DISTANCE: isize = 3;
const INSERT_LOOKBACK_MAX: isize = 2;

pub struct DiffsAsMatches;

impl DiffsAsMatches {
    pub fn get_pseudo_matches(original: &str, revised: &str) -> Vec<PseudoMatch> {
        let original_tokens = split_by_word(original);
        let revised_tokens = split_by_word(revised);
        let deltas = diff_deltas(&original_tokens, &revised_tokens);
        let matches = process_deltas_into_matches(&deltas, &original_tokens, original);
        let matches = filter_out_apostrophe_diffs(matches, original);
        join_contiguous_matches(matches, original)
    }

    pub fn get_joined_match(
        pseudo_matches: &[PseudoMatch],
        original_sentence: &str,
        pattern_from: isize,
        pattern_to: isize,
    ) -> Option<PseudoMatch> {
        if pseudo_matches.is_empty() {
            return None;
        }
        let mut min_from: isize = -1;
        let mut max_to: isize = -1;
        let mut previous_to: isize = -1;
        let mut suggestion = String::new();
        for mat in pseudo_matches {
            let from = mat.from_pos as isize;
            let to = mat.to_pos as isize;
            if (min_from != -1 && max_to == -1) || is_match_in_range(mat, pattern_from, pattern_to)
            {
                if min_from == -1 {
                    min_from = from;
                } else if from > previous_to {
                    suggestion.push_str(&byte_slice(original_sentence, previous_to, from));
                }
                suggestion.push_str(mat.replacement());
                max_to = to;
            }
            previous_to = to;
        }
        if min_from > -1 && max_to > 0 {
            Some(PseudoMatch::new(
                suggestion,
                min_from.max(0) as usize,
                max_to.max(0) as usize,
            ))
        } else {
            None
        }
    }
}

fn is_match_in_range(mat: &PseudoMatch, pattern_from: isize, pattern_to: isize) -> bool {
    let from = mat.from_pos as isize;
    let to = mat.to_pos as isize;
    (from >= pattern_from && from <= pattern_to) || (to >= pattern_from && to <= pattern_to)
}

fn process_deltas_into_matches(
    deltas: &[Delta],
    original_tokens: &[String],
    original_text: &str,
) -> Vec<PseudoMatch> {
    let mut matches: Vec<PseudoMatch> = Vec::new();
    let mut last_match: Option<PseudoMatch> = None;
    let mut last_delta: Option<Delta> = None;
    for delta in deltas {
        let mut replacement = delta.target_lines.concat();
        let error_index = delta.source_pos;
        let mut index_correction: isize = 0;
        if delta.ty == DeltaType::Insert {
            index_correction = INSERT_LOOKBACK_MAX;
            while error_index - index_correction < 0 && index_correction > 0 {
                index_correction -= 1;
            }
        }
        let mut from_pos =
            position_from_token_index(original_tokens, error_index - index_correction);
        let was_previous_whitespace = error_index > 0
            && (error_index - 1) < original_tokens.len() as isize
            && is_whitespace_str(&original_tokens[(error_index - 1) as usize]);
        let last_punctuation = if error_index > 0
            && (error_index - 1) < original_tokens.len() as isize
            && is_punctuation_mark(&original_tokens[(error_index - 1) as usize])
        {
            original_tokens[(error_index - 1) as usize].clone()
        } else {
            String::new()
        };
        let mut underlined_error = delta.source_lines.concat();
        let mut to_pos = from_pos + underlined_error.len() as isize;
        let mut prefix = String::new();
        let mut i = error_index - index_correction;
        while i < error_index {
            if i >= 0 && i < original_tokens.len() as isize {
                prefix.push_str(&original_tokens[i as usize]);
            }
            i += 1;
        }
        to_pos += prefix.len() as isize;
        replacement = format!("{prefix}{replacement}");
        underlined_error = byte_slice(original_text, from_pos, to_pos);
        while !underlined_error.is_empty()
            && !replacement.is_empty()
            && first_char(&underlined_error).is_some_and(|c| is_whitespace_str(&c.to_string()))
            && first_char(&replacement).is_some_and(|c| is_whitespace_str(&c.to_string()))
        {
            from_pos += first_char(&underlined_error).map_or(0, |c| c.len_utf8() as isize);
            underlined_error = drop_first_char(&underlined_error).to_string();
            replacement = drop_first_char(&replacement).to_string();
        }
        if from_pos == 0 && to_pos == 0 && !original_tokens.is_empty() {
            to_pos = original_tokens[0].len() as isize;
            replacement.push_str(&original_tokens[0].clone());
        }
        while !underlined_error.is_empty()
            && !replacement.is_empty()
            && last_char(&underlined_error).is_some_and(|c| is_whitespace_str(&c.to_string()))
            && last_char(&replacement).is_some_and(|c| is_whitespace_str(&c.to_string()))
        {
            to_pos -= last_char(&underlined_error).map_or(0, |c| c.len_utf8() as isize);
            underlined_error = drop_last_char(&underlined_error).to_string();
            replacement = drop_last_char(&replacement).to_string();
        }
        let mat = if should_merge_change_with_insert(
            delta,
            last_delta.as_ref(),
            last_match.as_ref(),
            was_previous_whitespace,
            &last_punctuation,
        ) {
            let prev = last_match.clone().unwrap();
            let mut new_replacement = prev.replacement().to_string();
            new_replacement.push_str(&last_punctuation);
            new_replacement.push_str(&suffix_after_underlined(&replacement, &underlined_error));
            matches.pop();
            PseudoMatch::new(new_replacement, prev.from_pos, to_pos.max(0) as usize)
        } else if should_merge_with_delete(
            delta,
            last_match.as_ref(),
            from_pos,
            was_previous_whitespace,
            original_text,
        ) {
            let prev = last_match.clone().unwrap();
            matches.pop();
            let shrink = last_char(&underlined_error).map_or(1, |c| c.len_utf8() as isize);
            let new_to = if to_pos - shrink < 0 {
                0
            } else {
                to_pos - shrink
            };
            PseudoMatch::new(
                prev.replacement().to_string(),
                prev.from_pos,
                new_to.max(0) as usize,
            )
        } else {
            PseudoMatch::new(
                replacement,
                from_pos.max(0) as usize,
                to_pos.max(0) as usize,
            )
        };
        matches.push(mat.clone());
        last_match = Some(mat);
        last_delta = Some(delta.clone());
    }
    matches
}

fn should_merge_change_with_insert(
    current: &Delta,
    previous_delta: Option<&Delta>,
    previous_match: Option<&PseudoMatch>,
    was_previous_whitespace: bool,
    last_punctuation: &str,
) -> bool {
    if previous_match.is_none() || previous_delta.is_none() {
        return false;
    }
    let previous_delta = previous_delta.unwrap();
    if previous_delta.ty != DeltaType::Change || current.ty != DeltaType::Insert {
        return false;
    }
    if !was_previous_whitespace && last_punctuation.is_empty() {
        return false;
    }
    let previous_end = previous_delta.source_pos + previous_delta.source_lines.len() as isize;
    current.source_pos - 1 == previous_end
}

fn should_merge_with_delete(
    current: &Delta,
    previous_match: Option<&PseudoMatch>,
    current_from: isize,
    was_previous_whitespace: bool,
    original_text: &str,
) -> bool {
    let Some(previous_match) = previous_match else {
        return false;
    };
    if current.ty != DeltaType::Delete || !was_previous_whitespace {
        return false;
    }
    let previous_to = previous_match.to_pos as isize;
    if previous_to + 1 == current_from {
        return true;
    }
    if previous_to < current_from {
        let between = byte_slice(original_text, previous_to, current_from);
        return between.chars().count() == 1;
    }
    false
}

fn filter_out_apostrophe_diffs(
    pseudo_matches: Vec<PseudoMatch>,
    original: &str,
) -> Vec<PseudoMatch> {
    let mut results = Vec::new();
    for mat in pseudo_matches {
        let original_part = byte_slice(original, mat.from_pos as isize, mat.to_pos as isize);
        let normalized_original = original_part.replace('\u{2019}', "'");
        let normalized_replacement = mat.replacement().replace('\u{2019}', "'");
        if normalized_original != normalized_replacement {
            results.push(mat);
        }
    }
    results
}

fn join_contiguous_matches(pseudo_matches: Vec<PseudoMatch>, original: &str) -> Vec<PseudoMatch> {
    let mut results: Vec<PseudoMatch> = Vec::new();
    let mut previous_end_position: isize = -1;
    for mat in pseudo_matches {
        if previous_end_position > -1
            && (mat.from_pos as isize) - previous_end_position < MAX_CONTIGUOUS_DISTANCE
            && !results.is_empty()
        {
            let joined = join_with_previous_match(&mat, results.last().unwrap(), original);
            let last = results.len() - 1;
            results[last] = joined;
        } else {
            results.push(mat.clone());
        }
        previous_end_position = mat.to_pos as isize;
    }
    results
}

fn join_with_previous_match(
    current: &PseudoMatch,
    previous: &PseudoMatch,
    original: &str,
) -> PseudoMatch {
    let mut replacement = previous.replacement().to_string();
    if previous.to_pos < current.from_pos {
        replacement.push_str(&byte_slice(
            original,
            previous.to_pos as isize,
            current.from_pos as isize,
        ));
    }
    replacement.push_str(current.replacement());
    PseudoMatch::new(replacement, previous.from_pos, current.to_pos)
}
