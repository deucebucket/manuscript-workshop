use std::time::Duration;
use ws_discover::robots::Robots;

const AGENT: &str = "manuscript-workshop";

#[test]
fn star_group_applies_when_no_specific_group() {
    let r = Robots::parse("User-agent: *\nDisallow: /search\nAllow: /search/public\n", AGENT);
    assert!(!r.allows("/search?q=x"));
    assert!(!r.allows("/search/private"));
    assert!(r.allows("/search/public/1"), "longer Allow beats shorter Disallow");
    assert!(r.allows("/item/1"));
}

#[test]
fn our_group_beats_the_star_group() {
    let text = "User-agent: *\nDisallow:\n\nUser-agent: manuscript-workshop\nDisallow: /\n";
    assert!(!Robots::parse(text, AGENT).allows("/anything"));
    let other = "User-agent: *\nDisallow: /\n\nUser-agent: SomeoneElse\nDisallow:\n";
    assert!(!Robots::parse(other, AGENT).allows("/anything"), "another bot's group is not ours");
}

#[test]
fn consecutive_user_agent_lines_share_rules() {
    let r = Robots::parse("User-agent: a\nUser-agent: manuscript-workshop\nDisallow: /x\n", AGENT);
    assert!(!r.allows("/x/1"));
    assert!(r.allows("/y"));
}

#[test]
fn empty_disallow_and_empty_file_allow_everything() {
    assert!(Robots::parse("User-agent: *\nDisallow:\n", AGENT).allows("/a"));
    assert!(Robots::parse("", AGENT).allows("/a"));
    assert!(Robots::parse("<html>not a robots file</html>", AGENT).allows("/a"));
}

#[test]
fn wildcards_and_end_anchor() {
    let r = Robots::parse("User-agent: *\nDisallow: /*.json$\nDisallow: /tmp*/cache\n", AGENT);
    assert!(!r.allows("/a/b.json"));
    assert!(r.allows("/a/b.json?x=1"), "`$` anchors the end of the path and query");
    assert!(!r.allows("/tmp123/cache"));
    assert!(r.allows("/tmp123/other"));
}

#[test]
fn comments_and_case_are_ignored() {
    let r = Robots::parse("# hi\nUSER-AGENT: *   # everyone\nDISALLOW: /p # private\n", AGENT);
    assert!(!r.allows("/p"));
}

#[test]
fn crawl_delay_is_read_and_capped() {
    assert_eq!(Robots::parse("User-agent: *\nCrawl-delay: 5\n", AGENT).crawl_delay(), Some(Duration::from_secs(5)));
    assert_eq!(Robots::parse("User-agent: *\nCrawl-delay: 0.5\n", AGENT).crawl_delay(), Some(Duration::from_millis(500)));
    assert_eq!(Robots::parse("User-agent: *\nCrawl-delay: 100000\n", AGENT).crawl_delay(), Some(ws_discover::robots::MAX_CRAWL_DELAY));
    assert_eq!(Robots::parse("User-agent: *\nDisallow: /x\n", AGENT).crawl_delay(), None);
}

#[test]
fn the_loc_style_file() {
    let text = "User-agent: 008\nDisallow: /\n\nUser-agent: *\nDisallow: /search\nDisallow: /fedsearch\nCrawl-Delay: 5\n";
    let r = Robots::parse(text, AGENT);
    assert!(!r.allows("/search/?q=herbal&fo=json"));
    assert!(r.allows("/manuscripts/?q=herbal&fo=json"));
    assert_eq!(r.crawl_delay(), Some(Duration::from_secs(5)));
}
