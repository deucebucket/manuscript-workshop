//! `robots.txt`: the rules of one host for our agent.
//!
//! The group whose `User-agent` names our product token is used; when there
//! is none, the `*` group. Within a group the longest matching rule wins and
//! `Allow` wins a tie; `*` and a closing `$` work as in the usual extension.
//! No rule matching means allowed. `Crawl-delay` is kept so the limiter can
//! honour it.
use std::time::Duration;

/// Longest `Crawl-delay` that is honoured; a host asking for more is treated as asking for this.
pub const MAX_CRAWL_DELAY: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Robots {
    rules: Vec<(bool, String)>,
    crawl_delay: Option<Duration>,
}

#[derive(Default)]
struct Group {
    agents: Vec<String>,
    rules: Vec<(bool, String)>,
    delay: Option<Duration>,
}

impl Robots {
    /// No restrictions (a host without a robots.txt).
    pub fn allow_all() -> Robots {
        Robots::default()
    }

    /// The rules in `text` that apply to `agent` (our product token, for
    /// example `manuscript-workshop`).
    pub fn parse(text: &str, agent: &str) -> Robots {
        let agent = agent.to_ascii_lowercase();
        let mut groups: Vec<Group> = Vec::new();
        let mut open_agents = false; // the last group may still collect User-agent lines
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((key, value)) = line.split_once(':') else { continue };
            let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
            match key.as_str() {
                "user-agent" => {
                    if !open_agents || groups.is_empty() {
                        groups.push(Group::default());
                    }
                    open_agents = true;
                    groups.last_mut().unwrap().agents.push(value.to_ascii_lowercase());
                }
                "allow" | "disallow" | "crawl-delay" => {
                    open_agents = false;
                    let Some(g) = groups.last_mut() else { continue };
                    match key.as_str() {
                        "crawl-delay" => {
                            if let Ok(s) = value.parse::<f64>() {
                                if s.is_finite() && s >= 0.0 {
                                    g.delay = Some(Duration::from_secs_f64(s).min(MAX_CRAWL_DELAY));
                                }
                            }
                        }
                        // An empty Disallow allows everything: no rule.
                        _ if value.is_empty() => {}
                        k => g.rules.push((k == "allow", value.to_string())),
                    }
                }
                _ => {}
            }
        }
        let specific = |g: &Group| g.agents.iter().any(|a| a != "*" && !a.is_empty() && agent.contains(a.as_str()));
        let chosen: Vec<&Group> = if groups.iter().any(specific) {
            groups.iter().filter(|g| specific(g)).collect()
        } else {
            groups.iter().filter(|g| g.agents.iter().any(|a| a == "*")).collect()
        };
        Robots {
            rules: chosen.iter().flat_map(|g| g.rules.iter().cloned()).collect(),
            crawl_delay: chosen.iter().filter_map(|g| g.delay).max(),
        }
    }

    /// May `path_and_query` (for example `/search/?q=x`) be requested?
    pub fn allows(&self, path_and_query: &str) -> bool {
        let mut best: Option<(usize, bool)> = None;
        for (allow, pattern) in &self.rules {
            if pattern_matches(pattern, path_and_query) {
                let len = pattern.len();
                best = match best {
                    Some((l, a)) if l > len || (l == len && a) => Some((l, a)),
                    _ => Some((len, *allow)),
                };
            }
        }
        best.is_none_or(|(_, allow)| allow)
    }

    pub fn crawl_delay(&self) -> Option<Duration> {
        self.crawl_delay
    }
}

fn pattern_matches(pattern: &str, path: &str) -> bool {
    let (pattern, anchored) = match pattern.strip_suffix('$') {
        Some(p) => (p, true),
        None => (pattern, false),
    };
    let parts: Vec<&str> = pattern.split('*').collect();
    if !path.starts_with(parts[0]) {
        return false;
    }
    let mut pos = parts[0].len();
    if parts.len() == 1 {
        return !anchored || path.len() == pos;
    }
    let last = parts.len() - 1;
    for (i, part) in parts.iter().enumerate().skip(1) {
        if i == last && anchored {
            return path[pos..].ends_with(part);
        }
        match path[pos..].find(part) {
            Some(j) => pos += j + part.len(),
            None => return false,
        }
    }
    true
}
