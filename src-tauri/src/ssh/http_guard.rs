//! DNS rebinding on the tunnels a browser can reach (`TunnelKind::Http`, Node-RED): a web page
//! of any site can make its name resolve to 127.0.0.1 and then read, with the browser's fetch, a
//! service listening on a fixed port of this Mac. The browser still sends the page's own name in
//! `Host`: the first request of a connection passes only when `Host` names this computer
//! (127.0.0.1, localhost, `*.localhost`, a name of /etc/hosts on a loopback address). What is not
//! HTTP (TLS, a database's protocol, a server that speaks first) passes as before.
use std::time::Duration;

use anyhow::Result;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Headers of the first request: at most this much, within this time.
const MAX_HEAD: usize = 16 * 1024;
const HEAD_TIME: Duration = Duration::from_secs(10);

const REFUSED: &str = "HTTP/1.1 421 Misdirected Request\r\nContent-Type: text/plain; charset=utf-8\r\nConnection: close\r\n\r\nSkipper: questo tunnel risponde solo a 127.0.0.1 o localhost (o a un nome di /etc/hosts che punta a questo computer).\n";

/// The bytes start like an HTTP/1 request line (`GET /`, `POST /`…).
fn looks_like_http(b: &[u8]) -> bool {
    const METHODS: &[&[u8]] = &[b"GET ", b"POST ", b"PUT ", b"DELETE ", b"PATCH ", b"HEAD ", b"OPTIONS ", b"CONNECT ", b"TRACE ", b"PROPFIND "];
    METHODS.iter().any(|m| b.len() >= m.len() && b[..m.len()].eq_ignore_ascii_case(m) || m.starts_with(b) && !b.is_empty())
}

/// The value of `Host` in the request's head (up to the blank line).
fn host_header(head: &str) -> Option<&str> {
    head.split("\r\n").skip(1).take_while(|l| !l.is_empty()).find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case("host").then(|| v.trim())
    })
}

/// `Host` (with or without the port) names this computer. `etc_hosts`: the text of /etc/hosts.
pub fn allowed(host: &str, etc_hosts: &str) -> bool {
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map_or(host, |(n, _)| n)
    };
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    if name.is_empty() {
        return false;
    }
    if let Ok(ip) = name.parse::<std::net::IpAddr>() {
        return ip.is_loopback();
    }
    if name == "localhost" || name.ends_with(".localhost") {
        return true;
    }
    etc_hosts.lines().map(|l| l.split('#').next().unwrap_or("")).any(|l| {
        let mut w = l.split_whitespace();
        w.next().and_then(|ip| ip.parse::<std::net::IpAddr>().ok()).is_some_and(|ip| ip.is_loopback()) && w.any(|n| n.trim_end_matches('.').eq_ignore_ascii_case(&name))
    })
}

/// Before the copy of a connection: whatever the remote end says first goes to the client, the
/// client's first request goes on only if its `Host` is allowed. Ok(false): refused (421 sent).
pub async fn check<C, R>(client: &mut C, remote: &mut R) -> Result<bool>
where
    C: AsyncRead + AsyncWrite + Unpin,
    R: AsyncRead + AsyncWrite + Unpin,
{
    let mut buf = vec![0u8; 8192];
    let mut greeting = vec![0u8; 8192];
    // Who speaks first: a server that greets (MySQL, SSH, VNC) is not HTTP.
    let n = tokio::select! {
        r = client.read(&mut buf) => r?,
        r = remote.read(&mut greeting) => {
            let n = r?;
            client.write_all(&greeting[..n]).await?;
            return Ok(true);
        }
    };
    let mut head = buf[..n].to_vec();
    if n == 0 || !looks_like_http(&head) {
        remote.write_all(&head).await?;
        return Ok(true);
    }
    let complete = |h: &[u8]| h.windows(4).any(|w| w == b"\r\n\r\n");
    let read_head = async {
        while !complete(&head) && head.len() < MAX_HEAD {
            let n = client.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            head.extend_from_slice(&buf[..n]);
        }
        anyhow::Ok(())
    };
    let timed_out = tokio::time::timeout(HEAD_TIME, read_head).await.is_err();
    let etc = tokio::fs::read_to_string("/etc/hosts").await.unwrap_or_default();
    let ok = !timed_out && complete(&head) && host_header(&String::from_utf8_lossy(&head)).is_some_and(|h| allowed(h, &etc));
    if !ok {
        log::info!("tunnel: richiesta HTTP rifiutata (Host {:?})", host_header(&String::from_utf8_lossy(&head)));
        let _ = client.write_all(REFUSED.as_bytes()).await;
        let _ = client.shutdown().await;
        return Ok(false);
    }
    remote.write_all(&head).await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_of_this_computer() {
        let etc = "127.0.0.1 localhost\n::1 localhost\n127.0.0.1\tapp.test api.test # sviluppo\n10.0.0.5 nas.local\n# 127.0.0.1 commentato.test\n";
        for h in ["127.0.0.1:11880", "localhost:8080", "LOCALHOST", "[::1]:3000", "127.0.0.2:80", "app.test:8080", "API.TEST", "editor.localhost:1880", "localhost.:80"] {
            assert!(allowed(h, etc), "{h}");
        }
        for h in ["evil.example:11880", "nas.local:80", "commentato.test", "10.0.0.5:80", "", "127.0.0.1.evil.example", "localhost.evil.example:80", "[::2]:80"] {
            assert!(!allowed(h, etc), "{h}");
        }
    }

    #[test]
    fn requests_and_headers() {
        assert!(looks_like_http(b"GET / HTTP/1.1\r\n") && looks_like_http(b"post /x") && looks_like_http(b"GE"));
        assert!(!looks_like_http(b"\x16\x03\x01") && !looks_like_http(b"*1\r\n$4\r\nPING") && !looks_like_http(b""));
        assert_eq!(host_header("GET / HTTP/1.1\r\nUser-Agent: x\r\nhost:  localhost:1880 \r\n\r\n"), Some("localhost:1880"));
        assert_eq!(host_header("GET / HTTP/1.1\r\n\r\nHost: a\r\n"), None, "only in the head");
    }

    async fn through(first: &[u8]) -> (bool, Vec<u8>, Vec<u8>) {
        let (mut client, mut c_end) = tokio::io::duplex(64 * 1024);
        let (mut remote, mut r_end) = tokio::io::duplex(64 * 1024);
        client.write_all(first).await.unwrap();
        let ok = check(&mut c_end, &mut r_end).await.unwrap();
        drop(c_end);
        drop(r_end);
        let (mut to_remote, mut to_client) = (vec![], vec![]);
        remote.read_to_end(&mut to_remote).await.unwrap();
        client.read_to_end(&mut to_client).await.unwrap();
        (ok, to_remote, to_client)
    }

    #[tokio::test]
    async fn first_request() {
        let req = b"GET /flows HTTP/1.1\r\nHost: 127.0.0.1:11880\r\n\r\n";
        assert_eq!(through(req).await, (true, req.to_vec(), vec![]));
        let (ok, to_remote, to_client) = through(b"GET /flows HTTP/1.1\r\nHost: evil.example:11880\r\nCookie: x\r\n\r\n").await;
        assert!(!ok && to_remote.is_empty() && String::from_utf8_lossy(&to_client).starts_with("HTTP/1.1 421"));
        // Not HTTP: as it is.
        assert_eq!(through(b"\x16\x03\x01\x02\x00").await, (true, b"\x16\x03\x01\x02\x00".to_vec(), vec![]));
    }

    #[tokio::test]
    async fn the_server_speaks_first() {
        let (mut client, mut c_end) = tokio::io::duplex(1024);
        let (mut remote, mut r_end) = tokio::io::duplex(1024);
        remote.write_all(b"SSH-2.0-x\r\n").await.unwrap();
        assert!(check(&mut c_end, &mut r_end).await.unwrap());
        let mut got = [0u8; 11];
        client.read_exact(&mut got).await.unwrap();
        assert_eq!(&got, b"SSH-2.0-x\r\n");
    }
}
