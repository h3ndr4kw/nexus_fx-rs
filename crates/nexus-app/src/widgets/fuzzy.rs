//! The Dart `FuzzySearchHelper.match` score and the dropdown's ranking
//! (`lib/widgets/fuzzy_searchable_dropdown.dart`, commit 313ba7f).
//!
//! Positions are `char` indices into the target (Dart uses UTF-16 units; they
//! agree for BMP text).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: i32,
    pub positions: Vec<usize>,
}

/// Higher is better; `None` when `query` does not match `text`. An empty
/// query matches everything with score 0 and no positions.
pub fn fuzzy_match(query: &str, text: &str) -> Option<FuzzyMatch> {
    if query.is_empty() {
        return Some(FuzzyMatch { score: 0, positions: vec![] });
    }
    let q = lower(query.trim());
    let t = lower(text);
    let hit = |score: i32, positions: Vec<usize>| Some(FuzzyMatch { score, positions });

    // 1. Exact match.
    if t == q {
        return hit(1000, (0..t.len()).collect());
    }
    // 2. Starts with the query.
    if t.starts_with(&q) {
        return hit(800, (0..q.len()).collect());
    }
    // 3. Substring.
    if let Some(i) = find(&t, &q) {
        return hit(600 - i as i32, (i..i + q.len()).collect());
    }
    // 4. Every token (split on whitespace, '-', '_', '/') is a substring.
    let tokens: Vec<&[char]> = q
        .split(|c: &char| c.is_whitespace() || matches!(c, '-' | '_' | '/'))
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.len() > 1 {
        let mut positions = Vec::new();
        let mut all = true;
        for tok in tokens {
            match find(&t, tok) {
                Some(i) => positions.extend(i..i + tok.len()),
                None => {
                    all = false;
                    break;
                }
            }
        }
        if all {
            return hit(500, positions);
        }
    }
    // 5. Subsequence, rewarding consecutive runs.
    let (mut qi, mut streak, mut streak_score) = (0usize, 0i32, 0i32);
    let mut positions = Vec::new();
    for (ti, c) in t.iter().enumerate() {
        if qi < q.len() && *c == q[qi] {
            positions.push(ti);
            qi += 1;
            streak += 1;
            streak_score += streak * 10;
        } else {
            streak = 0;
        }
    }
    if qi == q.len() {
        return hit(300 + streak_score - (t.len() as i32 - q.len() as i32), positions);
    }
    None
}

/// `toLowerCase` per char, one char out per char in, so positions line up
/// with the original text.
fn lower(s: &str) -> Vec<char> {
    s.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect()
}

fn find(hay: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// One row of the filtered list: index into the items, its score and the
/// matched label positions to highlight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ranked {
    pub index: usize,
    pub score: i32,
    pub positions: Vec<usize>,
}

/// `_applyFilter`: a blank query keeps every item in order; otherwise items
/// whose best score (label, subtitle, search terms) is >= 0 are kept, best
/// first, ties in the original order. Only label matches are highlighted.
/// `entries[i][0]` is the label, the rest subtitle and search terms.
pub fn rank(query: &str, entries: &[Vec<&str>]) -> Vec<Ranked> {
    let query = query.trim();
    if query.is_empty() {
        return (0..entries.len()).map(|index| Ranked { index, score: 0, positions: vec![] }).collect();
    }
    let mut out = Vec::new();
    for (index, texts) in entries.iter().enumerate() {
        let label = texts.first().and_then(|l| fuzzy_match(query, l));
        let mut best = label.as_ref().map_or(-1, |m| m.score);
        for text in texts.iter().skip(1).filter(|t| !t.is_empty()) {
            if let Some(m) = fuzzy_match(query, text)
                && m.score > best
            {
                best = m.score;
            }
        }
        if best >= 0 {
            out.push(Ranked { index, score: best, positions: label.map(|m| m.positions).unwrap_or_default() });
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.score));
    out
}

/// Arrow keys wrap around (`% length`).
pub fn step(highlight: usize, len: usize, delta: i32) -> usize {
    if len == 0 {
        return 0;
    }
    (highlight as i64 + i64::from(delta)).rem_euclid(len as i64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(q: &str, t: &str) -> Option<i32> {
        fuzzy_match(q, t).map(|m| m.score)
    }

    #[test]
    fn empty_query_matches_with_zero() {
        assert_eq!(fuzzy_match("", "anything"), Some(FuzzyMatch { score: 0, positions: vec![] }));
    }

    #[test]
    fn exact_match_is_1000_and_highlights_everything() {
        assert_eq!(fuzzy_match("Classic", "classic"), Some(FuzzyMatch { score: 1000, positions: (0..7).collect() }));
    }

    #[test]
    fn prefix_is_800() {
        assert_eq!(fuzzy_match("cla", "Classic"), Some(FuzzyMatch { score: 800, positions: vec![0, 1, 2] }));
    }

    #[test]
    fn substring_is_600_minus_its_offset() {
        assert_eq!(fuzzy_match("ssi", "Classic"), Some(FuzzyMatch { score: 597, positions: vec![3, 4, 5] }));
    }

    #[test]
    fn tokens_match_anywhere_for_500() {
        // "crb 85" matches "crb1-fecp-02 10.63.23.85".
        let m = fuzzy_match("crb 85", "crb1-fecp-02 10.63.23.85").unwrap();
        assert_eq!(m.score, 500);
        assert_eq!(&m.positions[..3], &[0, 1, 2]);
        assert_eq!(m.positions.len(), 5);
        assert_eq!(score("85 crb", "crb1-fecp-02 10.63.23.85"), Some(500));
        assert_eq!(score("crb zzz", "crb1-fecp-02 10.63.23.85"), None);
    }

    #[test]
    fn subsequence_rewards_runs_and_penalises_length() {
        // "crb02" in "crb1-fecp-02": c r b (streak 10+20+30) then 0 2 (10+20).
        let m = fuzzy_match("crb02", "crb1-fecp-02").unwrap();
        assert_eq!(m.positions, vec![0, 1, 2, 10, 11]);
        assert_eq!(m.score, 300 + 90 - (12 - 5));
    }

    #[test]
    fn no_match_is_none() {
        assert_eq!(score("xyz", "Classic"), None);
        assert_eq!(score("cc", "c"), None);
    }

    #[test]
    fn query_is_trimmed_but_not_the_target() {
        assert_eq!(score("  pill ", "Pill"), Some(1000));
        assert_eq!(score("pill", "Pill "), Some(800));
    }

    #[test]
    fn blank_query_keeps_every_item_in_order() {
        let r = rank("  ", &[vec!["Pill"], vec!["Classic"], vec!["Attached"]]);
        assert_eq!(r.iter().map(|x| x.index).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert!(r.iter().all(|x| x.positions.is_empty()));
    }

    #[test]
    fn items_are_ordered_best_score_first_with_stable_ties() {
        let entries = [vec!["xx att"], vec!["Attached"], vec!["att"], vec!["Pill"], vec!["att two"]];
        let r = rank("att", &entries);
        // exact 1000, prefix 800 (Attached, att two), substring 597, no Pill.
        assert_eq!(r.iter().map(|x| x.index).collect::<Vec<_>>(), vec![2, 1, 4, 0]);
    }

    #[test]
    fn subtitle_and_terms_count_but_only_the_label_is_highlighted() {
        let r = rank("lan", &[vec!["Pill", "LAN box"], vec!["Classic", "", "lan"]]);
        assert_eq!(r.len(), 2);
        assert!(r.iter().all(|x| x.positions.is_empty()));
        assert_eq!(r[0].score, 1000);
    }

    #[test]
    fn arrows_wrap_around() {
        assert_eq!(step(0, 3, -1), 2);
        assert_eq!(step(2, 3, 1), 0);
        assert_eq!(step(1, 3, 1), 2);
        assert_eq!(step(0, 0, 1), 0);
    }
}
