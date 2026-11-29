use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

fn folio_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\d+[rv]\d*$").unwrap())
}

/// A lower-case slug of `label` (folio labels like `1r` get an `f` prefix); empty when nothing is left.
pub fn slugify(label: &str) -> String {
    let l = label.trim();
    if folio_re().is_match(l) {
        return format!("f{l}");
    }
    let mapped: String = l
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    // collapse runs of '-' and trim
    let mut out = String::new();
    for part in mapped.split('-').filter(|p| !p.is_empty()) {
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(part);
    }
    out
}

/// The slug of page `n` (1-based) when its label gives none: `p<n>`, zero-padded to the width of
/// the highest number so the ids sort the way the pages do.
fn fallback(n: usize, total: usize) -> String {
    let width = total.max(1).to_string().len();
    format!("p{n:0width$}")
}

/// Turn page labels into unique URL slugs, never empty. A label with nothing to make a slug of
/// (`-`, blank, punctuation only) becomes `p<n>`, `n` being its 1-based position in `labels`.
/// Duplicates get `-2`, `-3`, ... in order, and a slug never repeats an earlier one, even when
/// a label itself looks like a suffixed slug.
pub fn page_slugs(labels: &[String]) -> Vec<String> {
    let mut used: HashSet<String> = HashSet::new();
    labels
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let mut base = slugify(label);
            if base.is_empty() {
                base = fallback(i + 1, labels.len());
            }
            let mut candidate = base.clone();
            let mut n = 1;
            while used.contains(&candidate) {
                n += 1;
                candidate = format!("{base}-{n}");
            }
            used.insert(candidate.clone());
            candidate
        })
        .collect()
}

/// Cut `slug` to at most `max` bytes at a word boundary (a `-`), so it stays readable. A slug
/// with no usable boundary in its first half is cut hard at `max`. Trailing dashes are dropped.
pub fn truncate_slug(slug: &str, max: usize) -> String {
    if slug.len() <= max {
        return slug.trim_matches('-').to_string();
    }
    let mut end = max;
    while !slug.is_char_boundary(end) {
        end -= 1;
    }
    // Cut at the dash itself when the next character starts a new word, else at the last one before.
    let cut = if slug[end..].starts_with('-') { Some(end) } else { slug[..end].rfind('-') };
    let end = cut.filter(|&c| c >= max / 2).unwrap_or(end);
    slug[..end].trim_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn folio_labels_get_f_prefix() {
        assert_eq!(page_slugs(&v(&["1r", "1v", "67r1"])), v(&["f1r", "f1v", "f67r1"]));
    }
    #[test]
    fn bracket_labels_slugify() {
        assert_eq!(page_slugs(&v(&["[Front cover]"])), v(&["front-cover"]));
    }
    #[test]
    fn labels_without_a_slug_fall_back_to_the_canvas_number() {
        let got = page_slugs(&v(&["1r", "-", "", "  ", "...", "[ ]", "2r"]));
        assert_eq!(got, v(&["f1r", "p2", "p3", "p4", "p5", "p6", "f2r"]));
        let many: Vec<String> = (0..120).map(|i| if i == 6 { "-".to_string() } else { format!("{}r", i + 1) }).collect();
        assert_eq!(page_slugs(&many)[6], "p007", "zero-padded to the width of the page count");
    }
    #[test]
    fn slugs_stay_unique_even_against_lookalikes() {
        assert_eq!(page_slugs(&v(&["a", "a", "a-2", "a"])), v(&["a", "a-2", "a-2-2", "a-3"]));
        assert_eq!(page_slugs(&v(&["p2", "-", "-"])), v(&["p2", "p2-2", "p3"]));
        let got = page_slugs(&v(&["-", "-", "-"]));
        assert_eq!(got, v(&["p1", "p2", "p3"]));
    }
    #[test]
    fn truncation_cuts_at_a_word_boundary() {
        assert_eq!(truncate_slug("short", 60), "short");
        assert_eq!(truncate_slug("the-book-of-hours-for-the-use-of-somewhere", 24), "the-book-of-hours-for");
        assert_eq!(truncate_slug("abcdefghij-klmnop", 10), "abcdefghij");
        assert_eq!(truncate_slug("abcdefghijklmnopqrstuvwxyz", 10), "abcdefghij");
        assert_eq!(truncate_slug("ab-cdefghijklmnopqrstuvwxyz", 12), "ab-cdefghijk", "a boundary in the first half is not worth a stub");
    }
    #[test]
    fn duplicate_labels_dedupe() {
        assert_eq!(page_slugs(&v(&["[Spine]", "[Spine]"])), v(&["spine", "spine-2"]));
    }
}
