use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

fn folio_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\d+[rv]\d*$").unwrap())
}

fn slugify(label: &str) -> String {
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

/// Turn page labels into unique URL slugs. Duplicates get `-2`, `-3`, ... in order.
pub fn page_slugs(labels: &[String]) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    labels
        .iter()
        .map(|label| {
            let base = slugify(label);
            let n = seen.entry(base.clone()).or_insert(0);
            *n += 1;
            if *n == 1 { base } else { format!("{base}-{n}") }
        })
        .collect()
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
    fn duplicate_labels_dedupe() {
        assert_eq!(page_slugs(&v(&["[Spine]", "[Spine]"])), v(&["spine", "spine-2"]));
    }
}
