//! Which network destinations a download may reach.
//!
//! Manifests and the image URLs inside them come from outside, so a
//! download is a request this machine makes on someone else's say-so
//! (server-side request forgery). Unless private addresses are explicitly
//! allowed, nothing is fetched from this machine, the local network or a
//! private overlay network. The rule is applied at three points, so that every address a
//! connection could be made to is checked:
//!
//! 1. [`NetPolicy::check_url`] on the URL about to be requested: scheme,
//!    and the address when the host is an IP literal (those never reach a
//!    resolver);
//! 2. the client's DNS resolver, for every hostname, on every connection:
//!    a name is refused if any address it resolves to is refused, and the
//!    connection is made to the addresses that were checked, which is what
//!    defeats DNS rebinding;
//! 3. the client's redirect policy, which repeats (1) for every hop;
//!    hostnames in a redirect go through (2) like any other.
//!
//! The client ignores proxy settings from the environment: a proxy would
//! resolve names itself, out of reach of (2).
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::error::Error as StdError;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

/// Redirects followed for one request before giving up.
pub const MAX_REDIRECTS: usize = 5;

/// A connection that is not made within this long is a transient failure.
pub const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// The default refuses every address that is not public.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NetPolicy {
    /// Also allow loopback, private, link-local and other non-public
    /// addresses. For tests and for a deliberately local IIIF server.
    pub allow_private: bool,
}

/// Why a destination was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocked(String);

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl StdError for Blocked {}

/// An absolute `http` or `https` URL that came from remote data, normalised (lower-case scheme
/// and host). It can only be made by [`RemoteUrl::parse`], so code that takes one can fetch it
/// without any chance of it being read as a local path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteUrl(String);

impl RemoteUrl {
    /// `s` as a remote URL, or `None`. Refused: any whitespace or control character anywhere
    /// (nothing is trimmed), a local path, a relative or scheme-relative reference, `file:`,
    /// `data:` and every other scheme, a missing host, and embedded credentials. It does not look
    /// at the address; use [`NetPolicy::check_url`] for that.
    pub fn parse(s: &str) -> Option<RemoteUrl> {
        if s.is_empty() || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return None;
        }
        // The spelling must be `http://` or `https://` (any case): the parser would also take
        // `http:/x` or `http:x`, which no remote source should hand us.
        let head = s.get(..8).unwrap_or(s).to_ascii_lowercase();
        if !(head.starts_with("http://") || head.starts_with("https://")) {
            return None;
        }
        let url = reqwest::Url::parse(s).ok()?;
        let ok = matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|h| !h.is_empty()) && url.username().is_empty() && url.password().is_none();
        ok.then(|| RemoteUrl(url.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for RemoteUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// [`RemoteUrl::parse`] as the normalised string.
pub fn remote_http_url(s: &str) -> Option<String> {
    RemoteUrl::parse(s).map(|u| u.0)
}

/// The kind of non-public address `ip` is, or `None` for a public one.
fn v4_class(ip: Ipv4Addr) -> Option<&'static str> {
    let [a, b, c, _] = ip.octets();
    let class = if ip.is_unspecified() {
        "unspecified"
    } else if ip.is_loopback() {
        "loopback"
    } else if ip.is_private() {
        "private"
    } else if ip.is_link_local() {
        "link-local"
    } else if a == 100 && (b & 0xc0) == 64 {
        "shared (CGNAT)"
    } else if ip.is_broadcast() {
        "broadcast"
    } else if ip.is_multicast() {
        "multicast"
    } else if ip.is_documentation() {
        "documentation"
    } else if a == 0 || a >= 240 || (a == 198 && (b & 0xfe) == 18) || (a == 192 && b == 0 && c == 0) || (a == 192 && b == 88 && c == 99) {
        // 0/8, 240/4, benchmarking 198.18/15, protocol assignments 192.0.0/24, the old 6to4
        // relay anycast range 192.88.99/24.
        "reserved"
    } else {
        return None;
    };
    Some(class)
}

/// The IPv4 address an IPv6 address stands for: IPv4-mapped
/// (`::ffff:a.b.c.d`), IPv4-compatible (`::a.b.c.d`), NAT64
/// (`64:ff9b::/96`) or 6to4 (`2002::/16`).
fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let s = ip.segments();
    let v4 = |hi: u16, lo: u16| Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo));
    match s {
        [0, 0, 0, 0, 0, 0xffff | 0, hi, lo] => Some(v4(hi, lo)),
        [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] => Some(v4(hi, lo)),
        [0x2002, hi, lo, ..] => Some(v4(hi, lo)),
        _ => None,
    }
}

fn v6_class(ip: Ipv6Addr) -> Option<&'static str> {
    let first = ip.segments()[0];
    let class = if ip.is_unspecified() {
        "unspecified"
    } else if ip.is_loopback() {
        "loopback"
    } else if let Some(v4) = embedded_v4(ip) {
        return v4_class(v4);
    } else if (first & 0xfe00) == 0xfc00 {
        "private"
    } else if (first & 0xffc0) == 0xfe80 {
        "link-local"
    } else if ip.is_multicast() {
        "multicast"
    } else if (first == 0x2001 && ip.segments()[1] == 0x0db8) || (first & 0xfff0) == 0x3ff0 {
        "documentation"
    } else if first == 0x2001 && ip.segments()[1] == 0 {
        // Teredo (2001::/32): a tunnel whose far end is an IPv4 address of its own choosing.
        "tunnel"
    } else if (first & 0xffc0) == 0xfec0 {
        // Deprecated site-local.
        "reserved"
    } else {
        return None;
    };
    Some(class)
}

impl NetPolicy {
    /// Refuse an address that is not public, unless private ones are allowed.
    pub fn check_ip(&self, ip: IpAddr) -> Result<(), Blocked> {
        let class = match ip {
            _ if self.allow_private => None,
            IpAddr::V4(v4) => v4_class(v4),
            IpAddr::V6(v6) => v6_class(v6),
        };
        match class {
            Some(class) => Err(Blocked(format!("{ip} is a {class} address"))),
            None => Ok(()),
        }
    }

    /// Refuse a URL that is not `http`/`https` (under any policy), or whose
    /// host is an IP literal [`check_ip`](Self::check_ip) refuses.
    /// Hostnames pass here and are checked when they are resolved.
    pub fn check_url(&self, url: &str) -> Result<(), Blocked> {
        let url = reqwest::Url::parse(url).map_err(|e| Blocked(format!("not a URL ({e})")))?;
        self.check_parsed(&url)
    }

    fn check_parsed(&self, url: &reqwest::Url) -> Result<(), Blocked> {
        if !matches!(url.scheme(), "http" | "https") {
            return Err(Blocked(format!("scheme {:?} is not http or https", url.scheme())));
        }
        let host = url.host_str().ok_or_else(|| Blocked("URL has no host".into()))?;
        // The parser has already normalised odd spellings (`0x7f.1`,
        // `2130706433`) into dotted form, and IPv6 into brackets.
        let literal = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
        match literal.parse::<IpAddr>() {
            Ok(ip) => self.check_ip(ip),
            Err(_) => Ok(()),
        }
    }

    /// At most [`MAX_REDIRECTS`] hops, each held to
    /// [`check_url`](Self::check_url).
    pub fn redirect_policy(&self) -> reqwest::redirect::Policy {
        let policy = *self;
        reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() > MAX_REDIRECTS {
                return attempt.error(Blocked(format!("more than {MAX_REDIRECTS} redirects")));
            }
            match policy.check_parsed(attempt.url()) {
                Ok(()) => attempt.follow(),
                Err(blocked) => {
                    let why = format!("redirect to {}: {blocked}", attempt.url());
                    attempt.error(Blocked(why))
                }
            }
        })
    }

    /// The only client downloads are made with: this policy's resolver and
    /// redirect rule, and no proxy. Check each request URL with
    /// [`check_url`](Self::check_url) first; the client cannot see IP
    /// literals in the URLs it is given.
    pub fn client(&self) -> reqwest::Result<reqwest::Client> {
        reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(CONNECT_TIMEOUT)
            .dns_resolver(Arc::new(GuardedResolver(*self)))
            .redirect(self.redirect_policy())
            .build()
    }
}

/// System DNS through tokio, refusing a name if any of its addresses is refused.
struct GuardedResolver(NetPolicy);

impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let policy = self.0;
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await
                .map_err(|e| DnsFailure::new(name.as_str(), &e))?
                .collect();
            for addr in &addrs {
                if let Err(Blocked(why)) = policy.check_ip(addr.ip()) {
                    return Err(Blocked(format!("{} resolves to an address that is refused: {why}", name.as_str())).into());
                }
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

/// A host name that did not resolve. `transient` says whether asking again could help (the
/// resolver was unreachable or busy) or not (the name does not exist).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsFailure {
    pub host: String,
    pub transient: bool,
}

impl DnsFailure {
    fn new(host: &str, err: &std::io::Error) -> DnsFailure {
        DnsFailure { host: host.to_string(), transient: dns_error_is_transient(&err.to_string()) }
    }
}

impl std::fmt::Display for DnsFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.transient {
            write!(f, "cannot look up {}: the name server did not answer (check the network connection)", self.host)
        } else {
            write!(f, "cannot find {}: no such host (check the address for typos)", self.host)
        }
    }
}

impl StdError for DnsFailure {}

/// `getaddrinfo` reports an unreachable or overloaded resolver as "Temporary failure in name
/// resolution" (`EAI_AGAIN`), the one case worth retrying; a name that does not exist
/// ("Name or service not known", "No address associated with hostname", ...) never will.
fn dns_error_is_transient(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    m.contains("temporary failure") || m.contains("try again") || m.contains("timed out") || m.contains("timeout")
}

/// The failed name lookup behind `err`, if that is what it was.
pub fn dns_failure(err: &reqwest::Error) -> Option<DnsFailure> {
    let mut source: Option<&(dyn StdError + 'static)> = Some(err);
    while let Some(e) = source {
        if let Some(d) = e.downcast_ref::<DnsFailure>() {
            return Some(d.clone());
        }
        source = e.source();
    }
    None
}

/// Why this policy refused the request behind `err`, if it did. A refusal
/// is final: trying again cannot change it.
pub fn blocked_reason(err: &reqwest::Error) -> Option<String> {
    let mut source: Option<&(dyn StdError + 'static)> = Some(err);
    while let Some(e) = source {
        if let Some(blocked) = e.downcast_ref::<Blocked>() {
            return Some(blocked.to_string());
        }
        source = e.source();
    }
    None
}

#[cfg(test)]
mod remote_url_tests {
    use super::{dns_error_is_transient, remote_http_url, RemoteUrl};

    #[test]
    fn only_a_busy_resolver_is_worth_retrying() {
        assert!(!dns_error_is_transient("failed to lookup address information: Name or service not known"));
        assert!(!dns_error_is_transient("failed to lookup address information: No address associated with hostname"));
        assert!(!dns_error_is_transient("failed to lookup address information: nodename nor servname provided, or not known"));
        assert!(dns_error_is_transient("failed to lookup address information: Temporary failure in name resolution"));
        assert!(dns_error_is_transient("failed to lookup address information: Try again"));
    }

    #[test]
    fn only_absolute_http_urls_pass() {
        for ok in ["http://example.org/m", "https://example.org/a/manifest.json?x=1", "https://[2001:4860::1]/m"] {
            assert!(remote_http_url(ok).is_some(), "{ok}");
        }
        for bad in [
            "file:///etc/passwd",
            concat!("/ho", "me/user/x"),
            " /etc/passwd",
            "../x",
            "./x",
            "x/y.json",
            concat!("C:\\Us", "ers\\x"),
            "data:application/json;base64,e30=",
            "ftp://example.org/m",
            "javascript:alert(1)",
            "//example.org/m",
            "//x/y",
            "http:/x",
            concat!("https://user", ":pw@example.org/m"),
            " https://example.org/m",
            "https://example.org/m ",
            "\thttp://x",
            "http://x\n/etc/passwd",
            "http://x/\r\n",
            "http://exa mple.org/",
            "http://x/\u{0}",
            "",
        ] {
            assert!(remote_http_url(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn the_value_is_normalised_so_it_always_looks_like_a_url() {
        assert_eq!(RemoteUrl::parse("HTTP://Example.ORG/Path").unwrap().as_str(), "http://example.org/Path");
        assert_eq!(RemoteUrl::parse("HTTPS://example.org").unwrap().as_str(), "https://example.org/");
    }
}
