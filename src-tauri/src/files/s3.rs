//! S3 and compatibles (MinIO, Wasabi, R2…) with SigV4 signed requests on reqwest.
//!
//! Paths shown in the browser: with a configured bucket "/" is the bucket root and "/a/b" the
//! prefix "a/b/"; without one "/" lists the buckets and "/bucket/a/b" is inside them.
//! "Folders" are common prefixes (delimiter "/"); creating one writes an empty "name/" object.
use std::collections::HashMap;
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use futures::{StreamExt, TryStreamExt};
use hmac::{Hmac, KeyInit, Mac};
use reqwest::{Method, StatusCode};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use super::{base_name, cancelled, CopyCtl, FsEntry, FsInfo};
use crate::model::S3Options;
use crate::ssh::Tunnel;

/// Multipart part size (S3 allows 10 000 parts: up to ~80 GB per object).
const PART: usize = 8 * 1024 * 1024;
const UNSIGNED: &str = "UNSIGNED-PAYLOAD";

pub struct S3Fs {
    http: reqwest::Client,
    /// scheme://host[:port] (AWS: built from the region).
    endpoint: url::Url,
    region: String,
    bucket: Option<String>,
    path_style: bool,
    access_key: String,
    secret_key: String,
    /// Keeps the SSH tunnel to the endpoint open.
    _tunnel: Option<Tunnel>,
    server: String,
}

/// RFC 3986 encoding as SigV4 wants it (unreserved kept; '/' kept in paths).
fn enc(s: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b'/' if keep_slash => out.push('/'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hmac(key: &[u8], data: &str) -> Vec<u8> {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC accepts any key length");
    m.update(data.as_bytes());
    m.finalize().into_bytes().to_vec()
}

/// Text of the direct children of every `record` element (e.g. "Contents" → Key, Size…).
fn xml_records(xml: &str, record: &str) -> Vec<HashMap<String, String>> {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(xml);
    let mut out = Vec::new();
    let mut cur: Option<HashMap<String, String>> = None;
    let mut field: Option<String> = None;
    let mut text = String::new();
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.local_name().as_ref().to_string();
                if name == record {
                    cur = Some(HashMap::new());
                } else if cur.is_some() {
                    field = Some(name);
                    text.clear();
                }
            }
            Ok(Event::Text(t)) if field.is_some() => text.push_str(&t.xml10_content()),
            Ok(Event::GeneralRef(g)) if field.is_some() => match g.resolve_char_ref() {
                Ok(Some(c)) => text.push(c),
                _ => text.push_str(match g.xml10_content().as_ref() {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    _ => "",
                }),
            },
            Ok(Event::End(e)) => {
                let name = e.local_name().as_ref().to_string();
                if name == record {
                    if let Some(c) = cur.take() {
                        out.push(c);
                    }
                } else if field.as_deref() == Some(name.as_str()) {
                    if let Some(c) = cur.as_mut() {
                        c.insert(name, std::mem::take(&mut text));
                    }
                    field = None;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// First element named `tag` anywhere (wraps it as a record of the root).
fn xml_first(xml: &str, tag: &str) -> Option<String> {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(xml);
    let mut inside = false;
    let mut text = String::new();
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) if e.local_name().as_ref() == tag => inside = true,
            Ok(Event::Text(t)) if inside => text.push_str(&t.xml10_content()),
            Ok(Event::GeneralRef(g)) if inside => {
                if let Ok(Some(c)) = g.resolve_char_ref() {
                    text.push(c)
                } else if g.xml10_content() == "amp" {
                    text.push('&')
                }
            }
            Ok(Event::End(e)) if inside && e.local_name().as_ref() == tag => return Some(text),
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

fn parse_time(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp())
}

impl S3Fs {
    pub async fn connect(
        opts: &S3Options,
        access_key: &str,
        secret_key: Option<String>,
        tunnel: Option<(std::sync::Arc<crate::ssh::SshPool>, crate::ssh::SshTarget)>,
    ) -> Result<S3Fs> {
        let region = if opts.region.trim().is_empty() { "us-east-1".to_string() } else { opts.region.trim().to_string() };
        let aws = opts.endpoint.trim().is_empty();
        let mut endpoint = if aws {
            url::Url::parse(&format!("https://s3.{region}.amazonaws.com"))?
        } else {
            let e = opts.endpoint.trim();
            let e = if e.contains("://") { e.to_string() } else { format!("https://{e}") };
            url::Url::parse(&e).with_context(|| format!("endpoint non valido: {e}"))?
        };
        let host = endpoint.host_str().context("endpoint senza host")?.to_string();
        let port = endpoint.port_or_known_default().unwrap_or(443);
        let bucket = opts.bucket.clone().map(|b| b.trim().to_string()).filter(|b| !b.is_empty());
        let path_style = opts.path_style || (!aws && host.parse::<std::net::IpAddr>().is_ok()) || host == "localhost";
        let mut builder = reqwest::Client::builder().connect_timeout(std::time::Duration::from_secs(15)).read_timeout(std::time::Duration::from_secs(120));
        let mut kept = None;
        if let Some((pool, target)) = tunnel {
            // The endpoint host (and bucket.host) resolve to the local end of the tunnel, so
            // TLS still checks the real name.
            let t = Tunnel::open(pool, target, host.clone(), port).await?;
            let local = std::net::SocketAddr::from(([127, 0, 0, 1], t.local_port));
            builder = builder.resolve(&host, local);
            if let (Some(b), false) = (&bucket, path_style) {
                builder = builder.resolve(&format!("{b}.{host}"), local);
            }
            kept = Some(t);
            // reqwest prefers a port written in the URL over the overridden address.
            let _ = endpoint.set_port(None);
        }
        let server = format!("{}{}", if aws { format!("AWS {region}") } else { host.clone() }, bucket.as_ref().map(|b| format!(" / {b}")).unwrap_or_default());
        Ok(S3Fs {
            http: builder.build()?,
            endpoint,
            region,
            bucket,
            path_style,
            access_key: access_key.to_string(),
            secret_key: secret_key.unwrap_or_default(),
            _tunnel: kept,
            server,
        })
    }

    pub fn info(&self) -> FsInfo {
        FsInfo { protocol: "s3", home: "/".into(), start: "/".into(), server: self.server.clone(), can_chmod: false }
    }

    /// (bucket, key) of a browser path; key without leading "/".
    fn split<'a>(&'a self, path: &'a str) -> (Option<&'a str>, &'a str) {
        let p = path.trim_start_matches('/');
        match &self.bucket {
            Some(b) => (Some(b.as_str()), p),
            None if p.is_empty() => (None, ""),
            None => match p.split_once('/') {
                Some((b, k)) => (Some(b), k),
                None => (Some(p), ""),
            },
        }
    }

    fn browser_path(&self, bucket: &str, key: &str) -> String {
        let key = key.trim_end_matches('/');
        match &self.bucket {
            Some(_) => format!("/{key}"),
            None if key.is_empty() => format!("/{bucket}"),
            None => format!("/{bucket}/{key}"),
        }
    }

    /// URL for an object (or bucket when `key` is empty, or the service when no bucket).
    fn url(&self, bucket: Option<&str>, key: &str, query: &[(&str, &str)]) -> Result<url::Url> {
        let scheme = self.endpoint.scheme();
        let host = self.endpoint.host_str().unwrap_or_default();
        let port = self.endpoint.port().map(|p| format!(":{p}")).unwrap_or_default();
        let mut path = String::new();
        let authority = match bucket {
            Some(b) if !self.path_style => format!("{b}.{host}{port}"),
            Some(b) => {
                path.push('/');
                path.push_str(&enc(b, false));
                format!("{host}{port}")
            }
            None => format!("{host}{port}"),
        };
        path.push('/');
        path.push_str(&enc(key, true));
        let mut q: Vec<(String, String)> = query.iter().map(|(k, v)| (enc(k, false), enc(v, false))).collect();
        q.sort();
        let qs = q.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");
        let s = format!("{scheme}://{authority}{path}{}{qs}", if qs.is_empty() { "" } else { "?" });
        Ok(url::Url::parse(&s)?)
    }

    /// Signed request (payload never signed: UNSIGNED-PAYLOAD).
    fn request(&self, method: Method, url: url::Url, extra: &[(&str, String)]) -> reqwest::RequestBuilder {
        let now = Utc::now();
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date = now.format("%Y%m%d").to_string();
        let host = match url.port() {
            Some(p) => format!("{}:{p}", url.host_str().unwrap_or_default()),
            None => url.host_str().unwrap_or_default().to_string(),
        };
        let mut headers: Vec<(String, String)> = vec![("host".into(), host), ("x-amz-content-sha256".into(), UNSIGNED.into()), ("x-amz-date".into(), amz_date.clone())];
        for (k, v) in extra {
            if k.starts_with("x-amz-") {
                headers.push((k.to_string(), v.trim().to_string()));
            }
        }
        headers.sort();
        let signed = headers.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(";");
        let canonical_headers: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
        let canonical = format!("{}\n{}\n{}\n{}\n{}\n{}", method.as_str(), url.path(), url.query().unwrap_or(""), canonical_headers, signed, UNSIGNED);
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let to_sign = format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}", hex(&Sha256::digest(canonical.as_bytes())));
        let k = hmac(format!("AWS4{}", self.secret_key).as_bytes(), &date);
        let k = hmac(&k, &self.region);
        let k = hmac(&k, "s3");
        let k = hmac(&k, "aws4_request");
        let sig = hex(&hmac(&k, &to_sign));
        let mut rb = self
            .http
            .request(method, url)
            .header("x-amz-content-sha256", UNSIGNED)
            .header("x-amz-date", amz_date)
            .header("authorization", format!("AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={sig}", self.access_key));
        for (k, v) in extra {
            rb = rb.header(*k, v.as_str());
        }
        rb
    }

    /// Sends and turns S3 errors into readable messages.
    async fn send(&self, rb: reqwest::RequestBuilder, what: &str) -> Result<reqwest::Response> {
        let resp = rb.send().await.map_err(|e| {
            let msg = format!("{e:#}");
            if e.is_connect() || e.is_timeout() {
                anyhow!("{what}: endpoint non raggiungibile ({msg})")
            } else {
                anyhow!("{what}: {msg}")
            }
        })?;
        if resp.status().is_success() {
            return Ok(resp);
        }
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        let code = xml_first(&body, "Code").unwrap_or_default();
        let message = xml_first(&body, "Message").unwrap_or_default();
        Err(match (status, code.as_str()) {
            (_, "AccessDenied") | (StatusCode::FORBIDDEN, "") => anyhow!("permesso negato: {what}{}", if message.is_empty() { String::new() } else { format!(" ({message})") }),
            (_, "NoSuchKey") | (StatusCode::NOT_FOUND, "") => anyhow!("non esiste: {what}"),
            (_, "NoSuchBucket") => anyhow!("il bucket non esiste: {what}"),
            (_, "SignatureDoesNotMatch") => anyhow!("firma non valida: secret access key errata (o orologio del computer sbagliato)"),
            (_, "InvalidAccessKeyId") => anyhow!("access key ID non riconosciuta dal server"),
            (_, "AuthorizationHeaderMalformed") | (_, "PermanentRedirect") => anyhow!("regione sbagliata per questo bucket: {message}"),
            _ => anyhow!("{what}: {status} {code} {message}"),
        })
    }

    pub async fn list(&self, path: &str) -> Result<Vec<FsEntry>> {
        let (bucket, key) = self.split(path);
        let Some(bucket) = bucket else {
            let resp = self.send(self.request(Method::GET, self.url(None, "", &[])?, &[]), "elenco dei bucket").await?;
            let xml = resp.text().await?;
            return Ok(xml_records(&xml, "Bucket")
                .into_iter()
                .filter_map(|b| {
                    let name = b.get("Name")?.clone();
                    Some(FsEntry {
                        path: format!("/{name}"),
                        name,
                        dir: true,
                        link: false,
                        target: None,
                        size: 0,
                        modified: b.get("CreationDate").and_then(|d| parse_time(d)),
                        mode: None,
                        owner: None,
                        group: None,
                    })
                })
                .collect());
        };
        let prefix = if key.is_empty() { String::new() } else { format!("{}/", key.trim_end_matches('/')) };
        let mut out = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut q = vec![("list-type", "2"), ("delimiter", "/"), ("prefix", prefix.as_str())];
            if let Some(t) = &token {
                q.push(("continuation-token", t.as_str()));
            }
            let resp = self.send(self.request(Method::GET, self.url(Some(bucket), "", &q)?, &[]), path).await?;
            let xml = resp.text().await?;
            for p in xml_records(&xml, "CommonPrefixes") {
                if let Some(pfx) = p.get("Prefix") {
                    let name = pfx[prefix.len()..].trim_end_matches('/').to_string();
                    if !name.is_empty() {
                        out.push(FsEntry { path: self.browser_path(bucket, pfx), name, dir: true, link: false, target: None, size: 0, modified: None, mode: None, owner: None, group: None });
                    }
                }
            }
            for c in xml_records(&xml, "Contents") {
                let Some(k) = c.get("Key") else { continue };
                if k == &prefix || !k.starts_with(&prefix) {
                    continue;
                }
                out.push(FsEntry {
                    path: self.browser_path(bucket, k),
                    name: k[prefix.len()..].to_string(),
                    dir: false,
                    link: false,
                    target: None,
                    size: c.get("Size").and_then(|s| s.parse().ok()).unwrap_or(0),
                    modified: c.get("LastModified").and_then(|d| parse_time(d)),
                    mode: None,
                    owner: None,
                    group: None,
                });
            }
            token = xml_first(&xml, "NextContinuationToken").filter(|_| xml_first(&xml, "IsTruncated").as_deref() == Some("true"));
            if token.is_none() || out.len() > 100_000 {
                break;
            }
        }
        Ok(out)
    }

    /// Every object key under a prefix (no delimiter).
    async fn keys_under(&self, bucket: &str, prefix: &str, cancel: &CancellationToken) -> Result<Vec<(String, u64)>> {
        let mut out = Vec::new();
        let mut token: Option<String> = None;
        loop {
            if cancel.is_cancelled() {
                return Err(cancelled());
            }
            let mut q = vec![("list-type", "2"), ("prefix", prefix)];
            if let Some(t) = &token {
                q.push(("continuation-token", t.as_str()));
            }
            let xml = self.send(self.request(Method::GET, self.url(Some(bucket), "", &q)?, &[]), prefix).await?.text().await?;
            for c in xml_records(&xml, "Contents") {
                if let Some(k) = c.get("Key") {
                    out.push((k.clone(), c.get("Size").and_then(|s| s.parse().ok()).unwrap_or(0)));
                }
            }
            token = xml_first(&xml, "NextContinuationToken").filter(|_| xml_first(&xml, "IsTruncated").as_deref() == Some("true"));
            if token.is_none() {
                return Ok(out);
            }
        }
    }

    async fn head(&self, bucket: &str, key: &str) -> Result<Option<(u64, Option<i64>)>> {
        let resp = self.request(Method::HEAD, self.url(Some(bucket), key, &[])?, &[]).send().await?;
        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(self.send(self.request(Method::GET, self.url(Some(bucket), key, &[])?, &[("range", "bytes=0-0".into())]), key).await.err().unwrap_or_else(|| anyhow!("{key}: {}", resp.status())));
        }
        let size = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0);
        let modified = resp
            .headers()
            .get("last-modified")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| chrono::DateTime::parse_from_rfc2822(v).ok())
            .map(|d| d.timestamp());
        Ok(Some((size, modified)))
    }

    pub async fn stat(&self, path: &str) -> Result<Option<FsEntry>> {
        let (bucket, key) = self.split(path);
        let dir = |p: &str| FsEntry { name: base_name(p).to_string(), path: p.to_string(), dir: true, link: false, target: None, size: 0, modified: None, mode: None, owner: None, group: None };
        let Some(bucket) = bucket else { return Ok(Some(dir("/"))) };
        let key = key.trim_end_matches('/');
        if key.is_empty() {
            return Ok(Some(dir(path)));
        }
        if let Some((size, modified)) = self.head(bucket, key).await? {
            return Ok(Some(FsEntry { name: base_name(key).to_string(), path: path.to_string(), dir: false, link: false, target: None, size, modified, mode: None, owner: None, group: None }));
        }
        let q = [("list-type", "2"), ("prefix", &format!("{key}/")[..]), ("max-keys", "1")];
        let xml = self.send(self.request(Method::GET, self.url(Some(bucket), "", &q)?, &[]), path).await?.text().await?;
        Ok(xml_first(&xml, "KeyCount").filter(|n| n != "0").map(|_| dir(path)))
    }

    fn need_bucket(&self, path: &str) -> Result<(String, String)> {
        match self.split(path) {
            (Some(b), k) if !k.trim_end_matches('/').is_empty() => Ok((b.to_string(), k.trim_end_matches('/').to_string())),
            (Some(_), _) => bail!("operazione non possibile su un bucket intero"),
            (None, _) => bail!("scegli prima un bucket"),
        }
    }

    pub async fn mkdir(&self, path: &str) -> Result<()> {
        // "New folder" at the root of an account: a new bucket.
        if let (Some(b), "") = self.split(path)
            && self.bucket.is_none()
        {
            let body = if self.region == "us-east-1" {
                String::new()
            } else {
                format!("<CreateBucketConfiguration><LocationConstraint>{}</LocationConstraint></CreateBucketConfiguration>", self.region)
            };
            self.send(self.request(Method::PUT, self.url(Some(b), "", &[])?, &[]).body(body), &format!("creazione del bucket {b}")).await?;
            return Ok(());
        }
        let (bucket, key) = self.need_bucket(path)?;
        if self.stat(path).await?.is_some() {
            bail!("esiste già: {path}");
        }
        self.send(self.request(Method::PUT, self.url(Some(&bucket), &format!("{key}/"), &[])?, &[]).body(Vec::new()), path).await?;
        Ok(())
    }

    async fn copy_object(&self, bucket: &str, from: &str, to: &str) -> Result<()> {
        let source = format!("/{}/{}", enc(bucket, false), enc(from, true));
        let resp = self.send(self.request(Method::PUT, self.url(Some(bucket), to, &[])?, &[("x-amz-copy-source", source)]), to).await?;
        // A copy can fail with 200 and an <Error> body.
        let body = resp.text().await.unwrap_or_default();
        if body.contains("<Error>") {
            bail!("copia di {from}: {}", xml_first(&body, "Message").unwrap_or(body));
        }
        Ok(())
    }

    async fn delete_object(&self, bucket: &str, key: &str) -> Result<()> {
        self.send(self.request(Method::DELETE, self.url(Some(bucket), key, &[])?, &[]), key).await?;
        Ok(())
    }

    /// Rename = copy + delete (a folder: every object under it).
    pub async fn rename(&self, from: &str, to: &str) -> Result<()> {
        let (fb, fk) = self.need_bucket(from)?;
        let (tb, tk) = self.need_bucket(to)?;
        if fb != tb {
            bail!("non si può spostare tra bucket diversi");
        }
        let src = self.stat(from).await?.with_context(|| format!("non esiste: {from}"))?;
        if !src.dir {
            self.copy_object(&fb, &fk, &tk).await?;
            return self.delete_object(&fb, &fk).await;
        }
        let none = CancellationToken::new();
        let keys = self.keys_under(&fb, &format!("{fk}/"), &none).await?;
        for (k, _) in &keys {
            let rest = &k[fk.len()..];
            self.copy_object(&fb, k, &format!("{tk}{rest}")).await?;
        }
        for (k, _) in &keys {
            self.delete_object(&fb, k).await?;
        }
        Ok(())
    }

    /// Copy on the server (same bucket): an object, or every object under a folder.
    pub async fn copy(&self, from: &str, to: &str, cancel: &CancellationToken) -> Result<()> {
        let (fb, fk) = self.need_bucket(from)?;
        let (tb, tk) = self.need_bucket(to)?;
        if fb != tb {
            bail!("non si può copiare tra bucket diversi");
        }
        let src = self.stat(from).await?.with_context(|| format!("non esiste: {from}"))?;
        if !src.dir {
            return self.copy_object(&fb, &fk, &tk).await;
        }
        let keys = self.keys_under(&fb, &format!("{fk}/"), cancel).await?;
        if keys.is_empty() {
            return self.mkdir(to).await;
        }
        for (k, _) in &keys {
            if cancel.is_cancelled() {
                return Err(cancelled());
            }
            let rest = &k[fk.len()..];
            self.copy_object(&fb, k, &format!("{tk}{rest}")).await?;
        }
        Ok(())
    }

    /// Bytes and files under a folder (folder markers not counted).
    pub async fn dir_size(&self, path: &str, cancel: &CancellationToken) -> Result<(u64, u64)> {
        let (Some(bucket), key) = self.split(path) else { bail!("scegli prima un bucket") };
        let (bucket, key) = (bucket.to_string(), key.trim_end_matches('/'));
        let prefix = if key.is_empty() { String::new() } else { format!("{key}/") };
        let keys = self.keys_under(&bucket, &prefix, cancel).await?;
        let files = keys.iter().filter(|(k, _)| !k.ends_with('/'));
        Ok((files.clone().map(|(_, n)| n).sum(), files.count() as u64))
    }

    pub async fn remove(&self, path: &str, cancel: &CancellationToken) -> Result<()> {
        let (bucket, key) = self.need_bucket(path)?;
        let Some(e) = self.stat(path).await? else { return Ok(()) };
        if !e.dir {
            return self.delete_object(&bucket, &key).await;
        }
        let keys = self.keys_under(&bucket, &format!("{key}/"), cancel).await?;
        futures::stream::iter(keys.into_iter().map(|(k, _)| {
            let bucket = bucket.clone();
            async move {
                if cancel.is_cancelled() {
                    return Err(cancelled());
                }
                self.delete_object(&bucket, &k).await
            }
        }))
        .buffer_unordered(8)
        .try_collect::<Vec<_>>()
        .await?;
        Ok(())
    }

    pub async fn read_range(&self, path: &str, tail: bool, max: usize) -> Result<(Vec<u8>, u64, u64)> {
        let (bucket, key) = self.need_bucket(path)?;
        let (size, _) = self.head(&bucket, &key).await?.with_context(|| format!("non esiste: {path}"))?;
        if size == 0 {
            return Ok((Vec::new(), 0, 0));
        }
        let offset = if tail { size.saturating_sub(max as u64) } else { 0 };
        let range = format!("bytes={offset}-{}", (offset + max as u64).min(size) - 1);
        let resp = self.send(self.request(Method::GET, self.url(Some(&bucket), &key, &[])?, &[("range", range)]), path).await?;
        let mut bytes = resp.bytes().await?.to_vec();
        bytes.truncate(max);
        Ok((bytes, size, offset))
    }

    pub async fn put(&self, reader: &mut (dyn AsyncRead + Unpin + Send), remote: &str, ctl: CopyCtl<'_>) -> Result<()> {
        let (bucket, key) = self.need_bucket(remote)?;
        if self.stat(remote).await?.is_some_and(|e| e.dir) {
            bail!("{remote} è una cartella: non si sovrascrive con un file");
        }
        let first = read_part(reader).await?;
        if ctl.cancel.is_cancelled() {
            return Err(cancelled());
        }
        if first.len() < PART {
            let n = first.len() as u64;
            self.send(self.request(Method::PUT, self.url(Some(&bucket), &key, &[])?, &[]).body(first), remote).await?;
            (ctl.on_bytes)(n);
            return Ok(());
        }
        // Multipart: aborted on any error (no orphan parts billed on AWS).
        let xml = self.send(self.request(Method::POST, self.url(Some(&bucket), &key, &[("uploads", "")])?, &[]), remote).await?.text().await?;
        let upload_id = xml_first(&xml, "UploadId").context("risposta senza UploadId")?;
        let result: Result<Vec<String>> = async {
            let mut etags = Vec::new();
            let mut part = first;
            loop {
                if ctl.cancel.is_cancelled() {
                    return Err(cancelled());
                }
                let n = part.len() as u64;
                let num = (etags.len() + 1).to_string();
                let url = self.url(Some(&bucket), &key, &[("partNumber", &num), ("uploadId", &upload_id)])?;
                let resp = self.send(self.request(Method::PUT, url, &[]).body(part), remote).await?;
                let etag = resp.headers().get("etag").and_then(|v| v.to_str().ok()).context("parte senza ETag")?.to_string();
                etags.push(etag);
                (ctl.on_bytes)(n);
                part = read_part(reader).await?;
                if part.is_empty() {
                    return Ok(etags);
                }
            }
        }
        .await;
        let abort = || async {
            if let Ok(u) = self.url(Some(&bucket), &key, &[("uploadId", &upload_id)]) {
                let _ = self.request(Method::DELETE, u, &[]).send().await;
            }
        };
        let etags = match result {
            Ok(e) => e,
            Err(e) => {
                abort().await;
                return Err(e);
            }
        };
        let body: String = format!(
            "<CompleteMultipartUpload>{}</CompleteMultipartUpload>",
            etags.iter().enumerate().map(|(i, e)| format!("<Part><PartNumber>{}</PartNumber><ETag>{}</ETag></Part>", i + 1, e.replace('&', "&amp;"))).collect::<String>()
        );
        let url = self.url(Some(&bucket), &key, &[("uploadId", &upload_id)])?;
        match self.send(self.request(Method::POST, url, &[]).body(body), remote).await {
            Ok(resp) => {
                let text = resp.text().await.unwrap_or_default();
                if text.contains("<Error>") {
                    abort().await;
                    bail!("{remote}: {}", xml_first(&text, "Message").unwrap_or(text));
                }
                Ok(())
            }
            Err(e) => {
                abort().await;
                Err(e)
            }
        }
    }

    pub async fn get(&self, remote: &str, local: &Path, ctl: CopyCtl<'_>) -> Result<()> {
        let (bucket, key) = self.need_bucket(remote)?;
        let name = local.file_name().context("percorso locale non valido")?.to_string_lossy();
        let part = local.with_file_name(format!("{name}.part"));
        let result: Result<()> = async {
            let resp = self.send(self.request(Method::GET, self.url(Some(&bucket), &key, &[])?, &[]), remote).await?;
            let mut dst = tokio::fs::File::create(&part).await.with_context(|| format!("impossibile scrivere {}", part.display()))?;
            let mut stream = resp.bytes_stream();
            while let Some(chunk) = stream.next().await {
                if ctl.cancel.is_cancelled() {
                    return Err(cancelled());
                }
                let chunk = chunk.with_context(|| format!("download di {remote} interrotto"))?;
                dst.write_all(&chunk).await?;
                (ctl.on_bytes)(chunk.len() as u64);
            }
            dst.flush().await?;
            Ok(())
        }
        .await;
        if let Err(e) = result {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(e);
        }
        tokio::fs::rename(&part, local).await?;
        Ok(())
    }

    #[cfg(test)]
    fn test_new(endpoint: &str, path_style: bool, bucket: Option<&str>) -> S3Fs {
        S3Fs {
            http: reqwest::Client::new(),
            endpoint: url::Url::parse(endpoint).unwrap(),
            region: "us-east-1".into(),
            bucket: bucket.map(String::from),
            path_style,
            access_key: "AKIDEXAMPLE".into(),
            secret_key: "secret".into(),
            _tunnel: None,
            server: String::new(),
        }
    }
}

/// Up to PART bytes (less only at the end of the input).
async fn read_part(r: &mut (dyn AsyncRead + Unpin + Send)) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; PART];
    let mut n = 0;
    while n < PART {
        let m = r.read(&mut buf[n..]).await?;
        if m == 0 {
            break;
        }
        n += m;
    }
    buf.truncate(n);
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_and_urls() {
        assert_eq!(enc("a b/ç+&.txt", true), "a%20b/%C3%A7%2B%26.txt");
        assert_eq!(enc("a/b", false), "a%2Fb");
        let fs = S3Fs::test_new("http://127.0.0.1:9000", true, None);
        assert_eq!(fs.split("/"), (None, ""));
        assert_eq!(fs.split("/bkt/dir/f.txt"), (Some("bkt"), "dir/f.txt"));
        assert_eq!(fs.browser_path("bkt", "dir/sub/"), "/bkt/dir/sub");
        assert_eq!(
            fs.url(Some("bkt"), "dir/f 1.txt", &[("prefix", "a/"), ("list-type", "2")]).unwrap().as_str(),
            "http://127.0.0.1:9000/bkt/dir/f%201.txt?list-type=2&prefix=a%2F"
        );
        let vh = S3Fs::test_new("https://s3.example.com", false, Some("bkt"));
        assert_eq!(vh.split("/dir"), (Some("bkt"), "dir"));
        assert_eq!(vh.browser_path("bkt", "dir/x"), "/dir/x");
        assert_eq!(vh.url(Some("bkt"), "x", &[]).unwrap().as_str(), "https://bkt.s3.example.com/x");
    }

    #[test]
    fn xml_parsing() {
        let xml = r#"<?xml version="1.0"?><ListBucketResult><IsTruncated>false</IsTruncated>
            <Contents><Key>a/b &amp; c.txt</Key><Size>12</Size><LastModified>2026-11-07T10:00:00.000Z</LastModified></Contents>
            <CommonPrefixes><Prefix>a/sub/</Prefix></CommonPrefixes></ListBucketResult>"#;
        let c = xml_records(xml, "Contents");
        assert_eq!(c[0]["Key"], "a/b & c.txt");
        assert_eq!(c[0]["Size"], "12");
        assert_eq!(parse_time(&c[0]["LastModified"]), Some(1794045600));
        assert_eq!(xml_records(xml, "CommonPrefixes")[0]["Prefix"], "a/sub/");
        assert_eq!(xml_first(xml, "IsTruncated").as_deref(), Some("false"));
    }
}
