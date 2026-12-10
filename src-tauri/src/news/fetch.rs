//! GET of a feed or of an article page from the Internet only. The address comes from a feed or a
//! chat, so it is not trusted: every hop (redirects are followed here, at most 5) must resolve to
//! public addresses only, and the connection goes to exactly those addresses (no second lookup).
//! No cookies, no credentials, a generic User-Agent, a size cap.
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use url::{Host, Url};

const USER_AGENT: &str = "Skipper (lettore di notizie)";
const MAX_HOPS: usize = 5;

/// Public Internet address: not this computer, a private or link-local network, the shared
/// address space (NetBird, CGNAT), multicast or documentation ranges.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            !(a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified() || a.is_broadcast() || a.is_multicast() || a.is_documentation() || o[0] == 0 || (o[0] == 100 && (o[1] & 0xc0) == 64) || (o[0] == 198 && (o[1] & 0xfe) == 18) || o[0] >= 240)
        }
        IpAddr::V6(a) => {
            if let Some(v4) = a.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            let s = a.segments();
            !(a.is_loopback() || a.is_unspecified() || a.is_multicast() || (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80 || (s[0] == 0x2001 && s[1] == 0x0db8))
        }
    }
}

/// The address checked: http(s), a host, and every address it resolves to public.
async fn resolve(u: &Url) -> Result<Vec<SocketAddr>> {
    if !matches!(u.scheme(), "http" | "https") {
        bail!("l'indirizzo deve iniziare con http:// o https://");
    }
    let port = u.port_or_known_default().unwrap_or(443);
    let addrs: Vec<SocketAddr> = match u.host() {
        Some(Host::Ipv4(a)) => vec![SocketAddr::new(IpAddr::V4(a), port)],
        Some(Host::Ipv6(a)) => vec![SocketAddr::new(IpAddr::V6(a), port)],
        Some(Host::Domain(d)) => {
            if d.eq_ignore_ascii_case("localhost") || d.to_ascii_lowercase().ends_with(".localhost") || d.to_ascii_lowercase().ends_with(".local") {
                bail!("{d} è un indirizzo di questo computer o della rete locale: le notizie si leggono solo da Internet");
            }
            tokio::time::timeout(Duration::from_secs(10), tokio::net::lookup_host((d, port))).await.map_err(|_| anyhow!("{d}: il nome non si risolve (tempo scaduto)"))?.with_context(|| format!("{d}: il nome non si risolve"))?.collect()
        }
        None => bail!("manca l'host nell'indirizzo"),
    };
    if addrs.is_empty() {
        bail!("{}: nessun indirizzo", u.host_str().unwrap_or(""));
    }
    if let Some(a) = addrs.iter().find(|a| !is_public(a.ip())) {
        bail!("{} porta a {} (rete locale): le notizie si leggono solo da Internet", u.host_str().unwrap_or(""), a.ip());
    }
    Ok(addrs)
}

pub struct Fetched {
    /// The address after the redirects.
    pub url: String,
    pub body: String,
}

/// GET `url` (redirects followed and checked), at most `max` bytes, as text.
pub async fn get(url: &str, accept: &str, max: usize) -> Result<Fetched> {
    let mut u = Url::parse(url.trim()).map_err(|_| anyhow!("indirizzo non valido: {url}"))?;
    for _ in 0..=MAX_HOPS {
        let addrs = resolve(&u).await?;
        let mut b = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(25));
        if let Some(Host::Domain(d)) = u.host() {
            b = b.resolve_to_addrs(d, &addrs);
        }
        let client = b.build()?;
        let mut resp = client.get(u.clone()).header("User-Agent", USER_AGENT).header("Accept", accept).header("Accept-Language", "it,en;q=0.8").send().await.map_err(|e| anyhow!("{}: {}", u.host_str().unwrap_or(""), short_err(&e)))?;
        let st = resp.status();
        if st.is_redirection() {
            let loc = resp.headers().get("location").and_then(|v| v.to_str().ok()).ok_or_else(|| anyhow!("reindirizzamento senza destinazione"))?;
            u = u.join(loc).map_err(|_| anyhow!("reindirizzamento non valido: {loc}"))?;
            continue;
        }
        if !st.is_success() {
            bail!("il sito risponde {}{}", st.as_u16(), st.canonical_reason().map(|r| format!(" {r}")).unwrap_or_default());
        }
        if resp.content_length().is_some_and(|n| n as usize > max) {
            bail!("la risposta è troppo grande (oltre {} MB)", max / 1_000_000);
        }
        let mut bytes: Vec<u8> = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|e| anyhow!("lettura interrotta: {}", short_err(&e)))? {
            if bytes.len() + chunk.len() > max {
                bail!("la risposta è troppo grande (oltre {} MB)", max / 1_000_000);
            }
            bytes.extend_from_slice(&chunk);
        }
        return Ok(Fetched { url: u.to_string(), body: decode(&bytes) });
    }
    bail!("troppi reindirizzamenti")
}

fn short_err(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "tempo scaduto".into()
    } else if e.is_connect() {
        "connessione non riuscita".into()
    } else {
        let mut s = e.to_string();
        let mut src = std::error::Error::source(e);
        while let Some(x) = src {
            s = x.to_string();
            src = x.source();
        }
        s
    }
}

/// Text of a body: UTF-8 (without BOM), or Latin-1 when it is not valid UTF-8 (old Italian feeds).
pub fn decode(bytes: &[u8]) -> String {
    let b = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_internet_addresses() {
        for ip in ["127.0.0.1", "10.1.2.3", "192.168.1.1", "172.16.0.1", "169.254.169.254", "100.64.0.1", "100.127.1.1", "0.0.0.0", "::1", "fe80::1", "fd00::1", "::ffff:192.168.1.1", "224.0.0.1"] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "151.101.1.1", "100.128.0.1", "2a00:1450:4001:80b::200e"] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[tokio::test]
    async fn local_hosts_refused_before_connecting() {
        for u in ["http://localhost:8080/feed", "http://127.0.0.1/rss", "http://[::1]/", "http://192.168.1.10/feed.xml", "http://nas.local/rss", "ftp://example.com/x", "file:///etc/passwd"] {
            let e = get(u, "*/*", 1000).await.err().unwrap_or_else(|| panic!("{u} accepted")).to_string();
            assert!(e.contains("rete locale") || e.contains("questo computer") || e.contains("http://"), "{u}: {e}");
        }
    }

    #[test]
    fn latin1_fallback() {
        assert_eq!(decode(b"perch\xe9"), "perché");
        assert_eq!(decode("perché".as_bytes()), "perché");
        assert_eq!(decode(b"\xEF\xBB\xBF<rss/>"), "<rss/>");
    }
}
