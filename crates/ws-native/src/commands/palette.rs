//! Palette ranking: fuzzy matching on label, keywords and id, recently used first.

/// Score of `query` against `text` (both compared case-insensitively), `None` when the query's
/// characters do not all appear in order. Higher is better: word starts, runs of consecutive
/// characters, a prefix and a whole-substring match all count.
pub fn fuzzy(query: &str, text: &str) -> Option<i32> {
    // Try every place the first character occurs, jumping to word starts or not, and keep the
    // best alignment (texts are short).
    let first = query.to_lowercase().chars().find(|c| !c.is_whitespace());
    let Some(first) = first else { return Some(0) };
    let starts: Vec<usize> = text.to_lowercase().chars().enumerate().filter(|(_, c)| *c == first).map(|(i, _)| i).collect();
    starts.into_iter().flat_map(|s| [walk(query, text, true, s), walk(query, text, false, s)]).flatten().max()
}

fn walk(query: &str, text: &str, prefer_words: bool, from: usize) -> Option<i32> {
    let q: Vec<char> = query.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let boundary = |i: usize| i == 0 || matches!(t[i - 1], ' ' | '.' | '_' | '-' | ':' | '/' | '(');
    let mut score = 0;
    let mut ti = from;
    let mut last: Option<usize> = None;
    for &qc in &q {
        let next = (ti..t.len()).find(|&i| t[i] == qc)?;
        let consecutive = last.is_some_and(|l| next == l + 1);
        let jump = prefer_words && !consecutive && last.is_some();
        let i = if jump { (next..t.len()).find(|&i| t[i] == qc && boundary(i)).unwrap_or(next) } else { next };
        score += 1;
        if boundary(i) {
            score += 10;
        }
        if last.is_some_and(|l| i == l + 1) {
            score += 5;
        }
        if let Some(l) = last {
            score -= ((i - l - 1).min(10)) as i32 / 2;
        }
        last = Some(i);
        ti = i + 1;
    }
    let ql: String = q.iter().collect();
    let tl: String = t.iter().collect();
    if tl.starts_with(&ql) {
        score += 20;
    } else if tl.contains(&ql) {
        score += 6;
    }
    Some(score)
}

/// One entry to rank.
pub struct Candidate<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub keywords: &'a str,
    pub enabled: bool,
}

/// Indices of the candidates that match, best first. With an empty query: recently used first
/// (most recent first), then the rest in their given order. Disabled entries sink to the end.
pub fn rank(cands: &[Candidate<'_>], query: &str, recent: &[String]) -> Vec<usize> {
    let rec = |id: &str| recent.iter().position(|r| r == id);
    let mut scored: Vec<(usize, i32)> = Vec::new();
    for (i, c) in cands.iter().enumerate() {
        let s = if query.trim().is_empty() {
            Some(match rec(c.id) {
                Some(r) => 1000 - r as i32,
                None => 0,
            })
        } else {
            let label = fuzzy(query, c.label).map(|s| s * 3);
            let words = c.keywords.split_whitespace().filter_map(|w| fuzzy(query, w)).max().map(|s| s * 2);
            let id = fuzzy(query, c.id);
            [label, words, id].into_iter().flatten().max().map(|s| s + rec(c.id).map_or(0, |r| 24 - 2 * r.min(10) as i32))
        };
        if let Some(s) = s {
            scored.push((i, if c.enabled { s } else { s - 10_000 }));
        }
    }
    // Stable: ties keep the registry order.
    scored.sort_by_key(|&(_, s)| std::cmp::Reverse(s));
    scored.into_iter().map(|(i, _)| i).collect()
}

/// Remember `id` as just used (most recent first, at most `keep`).
pub fn remember(recent: &mut Vec<String>, id: &str, keep: usize) {
    recent.retain(|r| r != id);
    recent.insert(0, id.to_string());
    recent.truncate(keep);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c<'a>(id: &'a str, label: &'a str, keywords: &'a str) -> Candidate<'a> {
        Candidate { id, label, keywords, enabled: true }
    }

    fn list() -> Vec<Candidate<'static>> {
        vec![
            c("view.mirror", "Mirror page", "flip reverse"),
            c("page.next", "Next page", "forward turn"),
            c("page.prev", "Previous page", "back"),
            c("theme.toggle", "Switch light and dark", "theme mode"),
            c("view.zoom_in", "Zoom in", "bigger magnify"),
            c("layout.reading", "Reading layout", "workspace"),
        ]
    }

    fn top(q: &str, recent: &[String]) -> &'static str {
        let l = list();
        l[rank(&l, q, recent)[0]].id
    }

    #[test]
    fn subsequences_match_and_others_do_not() {
        assert!(fuzzy("nxp", "Next page").is_some());
        assert!(fuzzy("pxn", "Next page").is_none());
        assert!(fuzzy("", "anything") == Some(0));
        assert!(fuzzy("NEXT", "next page").is_some(), "case-insensitive");
    }

    #[test]
    fn word_starts_and_prefixes_rank_higher() {
        assert!(fuzzy("np", "Next page").unwrap() > fuzzy("np", "Unpinned").unwrap());
        assert!(fuzzy("zoom", "Zoom in").unwrap() > fuzzy("zoom", "Reset the zoom").unwrap());
        assert_eq!(top("next", &[]), "page.next");
        assert_eq!(top("nxt", &[]), "page.next");
        assert_eq!(top("mir", &[]), "view.mirror");
    }

    #[test]
    fn keywords_and_ids_match_too() {
        assert_eq!(top("flip", &[]), "view.mirror");
        assert_eq!(top("theme.t", &[]), "theme.toggle");
        assert_eq!(top("dark", &[]), "theme.toggle");
        assert_eq!(top("workspace", &[]), "layout.reading");
    }

    #[test]
    fn recently_used_comes_first() {
        let recent = vec!["view.zoom_in".to_string(), "page.prev".to_string()];
        let l = list();
        let order = rank(&l, "", &recent);
        assert_eq!((l[order[0]].id, l[order[1]].id), ("view.zoom_in", "page.prev"));
        assert_eq!(order.len(), l.len(), "an empty query lists everything");
        // "page" matches both page commands equally; the recent one wins.
        assert_eq!(top("page", &["page.prev".to_string()]), "page.prev");
    }

    #[test]
    fn disabled_entries_sink() {
        let mut l = list();
        l[1].enabled = false;
        let order = rank(&l, "next", &[]);
        assert_eq!(l[order[0]].id, "page.next", "still listed when it is the only match");
        let order = rank(&l, "page", &[]);
        assert_eq!(l[*order.last().unwrap()].id, "page.next", "but below every enabled match");
    }

    #[test]
    fn remember_keeps_most_recent_first() {
        let mut r = vec![];
        for id in ["a", "b", "a", "c"] {
            remember(&mut r, id, 2);
        }
        assert_eq!(r, vec!["c".to_string(), "a".to_string()]);
    }
}
