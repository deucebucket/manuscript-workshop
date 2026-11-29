//! robots.txt: fetched once per host, honoured for the `*` agent.
//! A robots.txt that cannot be fetched allows everything.
use crate::fetch::Fetcher;
use std::collections::HashMap;
use std::sync::Mutex;

/// Largest robots.txt read.
const MAX_ROBOTS: u64 = 512 << 10;

#[derive(Debug, Clone, Default, PartialEq)]
struct Rules {
    /// `(allow, path prefix)`; the longest matching prefix wins, `allow` on a tie.
    rules: Vec<(bool, String)>,
}

impl Rules {
    fn parse(text: &str) -> Rules {
        let mut rules = Vec::new();
        let (mut in_group, mut group_is_star, mut last_was_agent) = (false, false, false);
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((key, value)) = line.split_once(':') else { continue };
            let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
            match key.as_str() {
                "user-agent" => {
                    if !last_was_agent {
                        group_is_star = false;
                    }
                    group_is_star |= value == "*";
                    in_group = true;
                    last_was_agent = true;
                    continue;
                }
                "allow" | "disallow" if in_group && group_is_star => {
                    if !value.is_empty() {
                        rules.push((key == "allow", value.to_string()));
                    }
                }
                _ => {}
            }
            last_was_agent = false;
        }
        Rules { rules }
    }

    fn allows(&self, path_and_query: &str) -> bool {
        let matches = |pat: &str| {
            let (pat, anchored) = pat.strip_suffix('$').map_or((pat, false), |p| (p, true));
            if pat.contains('*') {
                glob(pat, path_and_query, anchored)
            } else if anchored {
                path_and_query == pat
            } else {
                path_and_query.starts_with(pat)
            }
        };
        let best = self.rules.iter().filter(|(_, p)| matches(p)).max_by_key(|(allow, p)| (p.len(), *allow));
        best.is_none_or(|(allow, _)| *allow)
    }
}

/// `*` matches any run of characters.
fn glob(pat: &str, text: &str, anchored: bool) -> bool {
    let parts: Vec<&str> = pat.split('*').collect();
    let mut pos = 0;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            if !text.starts_with(part) {
                return false;
            }
            pos = part.len();
        } else if let Some(at) = text[pos..].find(part) {
            pos += at + part.len();
        } else {
            return false;
        }
    }
    !anchored || parts.last().is_some_and(|l| l.is_empty() || text.ends_with(l))
}

/// A per-host cache of robots.txt rules.
#[derive(Default)]
pub struct Robots {
    hosts: Mutex<HashMap<String, Rules>>,
}

impl Robots {
    pub fn new() -> Robots {
        Robots::default()
    }

    /// Whether `url` may be fetched. Fetches `/robots.txt` of its host the first time.
    pub fn allowed(&self, fetcher: &Fetcher, url: &str) -> bool {
        let Ok(parsed) = reqwest::Url::parse(url) else { return true };
        let Some(host) = parsed.host_str() else { return true };
        let origin = format!("{}://{}{}", parsed.scheme(), host, parsed.port().map_or(String::new(), |p| format!(":{p}")));
        let cached = self.hosts.lock().unwrap_or_else(|e| e.into_inner()).get(&origin).cloned();
        let rules = cached.unwrap_or_else(|| {
            let one_try = Fetcher { retry: ws_library::mirror::RetryPolicy { retries: 0, ..fetcher.retry }, ..*fetcher };
            let rules = match one_try.get(&format!("{origin}/robots.txt"), MAX_ROBOTS, true) {
                Ok(f) => Rules::parse(&String::from_utf8_lossy(&f.bytes)),
                Err(_) => Rules::default(),
            };
            self.hosts.lock().unwrap_or_else(|e| e.into_inner()).insert(origin.clone(), rules.clone());
            rules
        });
        let target = match parsed.query() {
            Some(q) => format!("{}?{q}", parsed.path()),
            None => parsed.path().to_string(),
        };
        rules.allows(&target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disallow_and_allow() {
        let r = Rules::parse("User-agent: bot\nDisallow: /\n\nUser-agent: *\nDisallow: /private\nAllow: /private/open\n");
        assert!(r.allows("/public"));
        assert!(!r.allows("/private/x"));
        assert!(r.allows("/private/open/y"));
    }

    #[test]
    fn empty_disallow_and_wildcards() {
        assert!(Rules::parse("User-agent: *\nDisallow:\n").allows("/anything"));
        let r = Rules::parse("User-agent: *\nDisallow: /*.json$\n");
        assert!(!r.allows("/a/b.json"));
        assert!(r.allows("/a/b.json.html"));
    }
}
