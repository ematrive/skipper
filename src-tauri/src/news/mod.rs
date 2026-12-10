//! «Notizie»: the news of the categories the user follows (Tecnologia, Finanza…), read from RSS
//! and Atom feeds, kept on this Mac for 30 days (the saved ones longer), with what was read and
//! saved. Claude only comes in on request: the digest of a category and the Italian abstract of
//! an article are one-shot tasks of `ai.rs` (`newsDigest`, `newsArticle`), the chats read the
//! news with the `news_read` tool (`tool.rs`). Nothing here goes to the team.
//!
//! - `news_categories`: one row per category, the category and its feeds as JSON in `data`;
//! - `news_items`: one row per news and category (`url_key`: the address without tracking);
//! - `news_digests`: the digests written by Claude, per category;
//! - `news_articles`: the articles cleaned by Claude in the reader (`clean.rs`).
pub mod clean;
pub mod fetch;
pub mod parse;
pub mod rank;
pub mod tool;
pub mod watch;

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;
use tauri::State;

use crate::error::CmdResult;
use crate::manager::AppState;
use crate::store::Store;

/// A feed is read again only after this long (the page, the chats and the boxes share it).
const FRESH: Duration = Duration::from_secs(10 * 60);
/// ↻ reads again sooner, but not more than this often.
const FRESH_FORCED: Duration = Duration::from_secs(60);
/// News are kept this long (the saved ones always).
const KEEP_DAYS: i64 = 30;
/// Newest news taken from one feed at a time (some feeds carry their whole history).
const PER_FEED: usize = 100;
const MAX_FEED_BYTES: usize = 5_000_000;
const MAX_PAGE_BYTES: usize = 4_000_000;
/// Characters of article text sent to Claude.
const ARTICLE_CHARS: usize = 24_000;
const ACCEPT_FEED: &str = "application/rss+xml, application/atom+xml, application/xml;q=0.9, text/xml;q=0.9, */*;q=0.5";

static CATALOG_JSON: &str = include_str!("catalog.json");
/// One refresh at a time: a second one waits and then finds the feeds just read.
static REFRESH: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Feed {
    pub id: String,
    pub name: String,
    pub url: String,
    /// "it", "en" or "" (any).
    pub lang: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Last read (RFC 3339), successful or not.
    pub checked_at: Option<String>,
    /// Last successful read.
    pub ok_at: Option<String>,
    /// Error of the last read, if it failed.
    pub error: Option<String>,
    /// News in the feed at the last read.
    pub count: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Category {
    pub id: String,
    pub name: String,
    /// «Cosa mi interessa»: what the digests put first (or leave out).
    pub interests: String,
    /// The catalog's category it was added from.
    pub catalog_id: Option<String>,
    pub feeds: Vec<Feed>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CatalogFeed {
    pub name: String,
    pub url: String,
    pub lang: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CatalogCategory {
    pub id: String,
    pub group: String,
    pub name: String,
    /// Example for «Cosa mi interessa».
    pub hint: String,
    pub feeds: Vec<CatalogFeed>,
}

pub fn catalog() -> Vec<CatalogCategory> {
    serde_json::from_str(CATALOG_JSON).expect("catalog.json")
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub category_id: String,
    pub key: String,
    pub url: String,
    pub title: String,
    pub summary: String,
    pub source: String,
    pub published: String,
    pub read: bool,
    pub saved: bool,
    /// Other outlets with the same news.
    pub also: Vec<String>,
    /// Claude's score for the category's interests (0 out of them … 3 not to miss); none: not scored.
    pub relevance: Option<i64>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Digest {
    pub id: String,
    pub category_id: String,
    pub hours: i64,
    pub items: i64,
    pub text: String,
    pub created_at: String,
    /// Made by the morning digest, not asked from the page.
    pub auto: bool,
}

fn now_s() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn ts(d: DateTime<Utc>) -> String {
    d.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn parse_ts(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}

// ---------- keys ----------

/// The address without what only tracks the reader (utm_*, fbclid…), fragment, scheme and «www.»:
/// the same news from two feeds (or http and https) is one.
pub fn url_key(url: &str) -> String {
    let Ok(mut u) = url::Url::parse(url.trim()) else { return url.trim().to_string() };
    u.set_fragment(None);
    let kept: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| {
            let k = k.to_ascii_lowercase();
            !(k.starts_with("utm_") || matches!(k.as_str(), "fbclid" | "gclid" | "ref" | "ref_src" | "cmpid" | "src" | "rss" | "ito" | "smid" | "mc_cid" | "mc_eid" | "at_medium" | "at_campaign"))
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        u.set_query(None);
    } else {
        u.query_pairs_mut().clear().extend_pairs(kept);
    }
    let host = u.host_str().unwrap_or("").trim_start_matches("www.").to_ascii_lowercase();
    let path = u.path().trim_end_matches('/');
    format!("{host}{path}{}", u.query().map(|q| format!("?{q}")).unwrap_or_default())
}

/// The title for spotting the same news from two outlets: lowercase letters and digits only.
/// Short titles («Borsa», «Editoriale») are not compared.
pub fn title_key(title: &str) -> Option<String> {
    let k: String = title.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    (k.chars().count() >= 25).then_some(k)
}

// ---------- categories ----------

pub async fn categories(store: &Store) -> Result<Vec<Category>> {
    let rows = sqlx::query("SELECT data FROM news_categories ORDER BY ord, rowid").fetch_all(store.pool()).await?;
    Ok(rows.iter().filter_map(|r| serde_json::from_str(&r.get::<String, _>("data")).ok()).collect())
}

async fn write_category(store: &Store, c: &Category, ord: Option<i64>) -> Result<()> {
    let data = serde_json::to_string(c)?;
    let ord = match ord {
        Some(o) => o,
        None => sqlx::query("SELECT COALESCE(MAX(ord), -1) + 1 AS o FROM news_categories").fetch_one(store.pool()).await?.get::<i64, _>("o"),
    };
    sqlx::query("INSERT INTO news_categories (id, ord, data) VALUES (?, ?, ?) ON CONFLICT(id) DO UPDATE SET data = excluded.data").bind(&c.id).bind(ord).bind(data).execute(store.pool()).await?;
    Ok(())
}

/// The category by id or by name (case ignored).
pub fn find<'a>(cats: &'a [Category], name: &str) -> Result<&'a Category> {
    let n = name.trim();
    cats.iter().find(|c| c.id == n || c.name.eq_ignore_ascii_case(n)).ok_or_else(|| anyhow!("categoria «{n}» non trovata; ci sono: {}", cats.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")))
}

fn clean_feed_url(url: &str) -> Result<String> {
    let url = url.trim();
    // «ilpost.it/feed»: https:// is understood.
    let full = if !url.contains("://") && url.contains('.') && !url.contains(' ') { format!("https://{url}") } else { url.to_string() };
    let u = url::Url::parse(&full).map_err(|_| anyhow!("indirizzo del feed non valido: {url}"))?;
    if !matches!(u.scheme(), "http" | "https") {
        bail!("l'indirizzo del feed deve iniziare con http:// o https://");
    }
    Ok(u.to_string())
}

/// Saves a category written in the page (new: empty id). The status of the feeds already there is kept.
pub async fn save_category(store: &Store, mut c: Category) -> Result<Category> {
    c.name = c.name.split_whitespace().collect::<Vec<_>>().join(" ");
    if c.name.is_empty() {
        bail!("scrivi il nome della categoria");
    }
    let all = categories(store).await?;
    if all.iter().any(|x| x.id != c.id && x.name.eq_ignore_ascii_case(&c.name)) {
        bail!("c'è già una categoria «{}»", c.name);
    }
    let old = all.iter().find(|x| x.id == c.id);
    if c.id.is_empty() {
        c.id = uuid::Uuid::new_v4().to_string();
    } else if old.is_none() {
        bail!("categoria non trovata");
    }
    c.interests = c.interests.trim().chars().take(2000).collect();
    let mut seen = HashSet::new();
    let mut feeds = Vec::new();
    for mut f in std::mem::take(&mut c.feeds) {
        f.url = clean_feed_url(&f.url)?;
        if !seen.insert(f.url.clone()) {
            continue;
        }
        f.name = f.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if f.id.is_empty() {
            f.id = uuid::Uuid::new_v4().to_string();
        }
        // The status is the backend's: kept from before, cleared when the address changed.
        match old.and_then(|o| o.feeds.iter().find(|x| x.id == f.id)) {
            Some(prev) if prev.url == f.url => {
                f.checked_at = prev.checked_at.clone();
                f.ok_at = prev.ok_at.clone();
                f.error = prev.error.clone();
                f.count = prev.count;
            }
            _ => {
                f.checked_at = None;
                f.ok_at = None;
                f.error = None;
                f.count = 0;
            }
        }
        if f.name.is_empty() {
            f.name = url::Url::parse(&f.url).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string())).unwrap_or_default();
        }
        feeds.push(f);
    }
    if feeds.len() > 40 {
        bail!("al massimo 40 fonti per categoria");
    }
    c.feeds = feeds;
    write_category(store, &c, None).await?;
    // Other interests: Claude's scores were for the old ones.
    if old.is_some_and(|o| o.interests != c.interests) {
        sqlx::query("UPDATE news_items SET relevance = NULL, relevance_at = NULL WHERE category_id = ?").bind(&c.id).execute(store.pool()).await?;
    }
    // News of feeds taken away go with them (the saved ones stay).
    if let Some(o) = old {
        for f in o.feeds.iter().filter(|f| !c.feeds.iter().any(|x| x.id == f.id)) {
            sqlx::query("DELETE FROM news_items WHERE category_id = ? AND feed_id = ? AND saved = 0").bind(&c.id).bind(&f.id).execute(store.pool()).await?;
        }
    }
    Ok(c)
}

pub async fn add_from_catalog(store: &Store, catalog_id: &str) -> Result<Category> {
    let cat = catalog().into_iter().find(|c| c.id == catalog_id).ok_or_else(|| anyhow!("categoria del catalogo non trovata"))?;
    let all = categories(store).await?;
    if let Some(c) = all.iter().find(|c| c.catalog_id.as_deref() == Some(catalog_id) || c.name.eq_ignore_ascii_case(&cat.name)) {
        bail!("«{}» è già tra le tue categorie", c.name);
    }
    let c = Category {
        id: String::new(),
        name: cat.name,
        interests: String::new(),
        catalog_id: Some(cat.id),
        feeds: cat.feeds.into_iter().map(|f| Feed { name: f.name, url: f.url, lang: f.lang, enabled: true, ..Default::default() }).collect(),
    };
    save_category(store, c).await
}

pub async fn delete_category(store: &Store, id: &str) -> Result<()> {
    for t in ["DELETE FROM news_items WHERE category_id = ?", "DELETE FROM news_digests WHERE category_id = ?", "DELETE FROM news_categories WHERE id = ?"] {
        sqlx::query(t).bind(id).execute(store.pool()).await?;
    }
    Ok(())
}

pub async fn reorder(store: &Store, ids: &[String]) -> Result<()> {
    for (i, id) in ids.iter().enumerate() {
        sqlx::query("UPDATE news_categories SET ord = ? WHERE id = ?").bind(i as i64).bind(id).execute(store.pool()).await?;
    }
    Ok(())
}

// ---------- reading the feeds ----------

pub async fn fetch_feed(url: &str) -> Result<parse::ParsedFeed> {
    let f = fetch::get(url, ACCEPT_FEED, MAX_FEED_BYTES).await?;
    parse::parse(&f.body)
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RefreshReport {
    /// Feeds read now (the others were read a moment ago).
    pub read: usize,
    pub new_items: usize,
    pub errors: Vec<String>,
}

/// Reads the enabled feeds of a category (all with `None`) not read in the last minutes, and
/// keeps the news not seen yet.
pub async fn refresh(store: &Store, category: Option<&str>, force: bool) -> Result<RefreshReport> {
    let _one = REFRESH.lock().await;
    let mut cats = categories(store).await?;
    let now = Utc::now();
    let fresh = chrono::Duration::from_std(if force { FRESH_FORCED } else { FRESH }).unwrap();
    // Each address read once, even when two categories have it.
    let mut urls: Vec<String> = Vec::new();
    for c in cats.iter().filter(|c| category.is_none_or(|id| c.id == id)) {
        for f in c.feeds.iter().filter(|f| f.enabled) {
            let due = f.checked_at.as_deref().and_then(parse_ts).is_none_or(|t| now - t >= fresh);
            if due && !urls.contains(&f.url) {
                urls.push(f.url.clone());
            }
        }
    }
    let mut report = RefreshReport { read: urls.len(), ..Default::default() };
    if urls.is_empty() {
        return Ok(report);
    }
    let results: HashMap<String, Result<parse::ParsedFeed, String>> = futures::stream::iter(urls)
        .map(|u| async move {
            let r = fetch_feed(&u).await.map_err(|e| format!("{e:#}"));
            (u, r)
        })
        .buffer_unordered(4)
        .collect()
        .await;
    let cutoff = now - chrono::Duration::days(KEEP_DAYS);
    for c in cats.iter_mut() {
        let mut changed = false;
        for f in c.feeds.iter_mut() {
            let Some(r) = results.get(&f.url) else { continue };
            if category.is_some_and(|id| c.id != id) {
                continue;
            }
            changed = true;
            f.checked_at = Some(ts(now));
            match r {
                Ok(feed) => {
                    let first = f.ok_at.is_none();
                    f.ok_at = Some(ts(now));
                    f.error = None;
                    f.count = feed.items.len();
                    let mut items: Vec<&parse::ParsedItem> = feed.items.iter().collect();
                    // News kept before the outlet was read only from the RSS <source>: the citation
                    // of `dc:source` (Nature) back to the feed's name.
                    sqlx::query("UPDATE news_items SET source = ? WHERE feed_id = ? AND (length(source) > ? OR source LIKE '%doi:%' OR source LIKE '%http%')")
                        .bind(&f.name)
                        .bind(&f.id)
                        .bind(parse::OUTLET_MAX as i64)
                        .execute(store.pool())
                        .await?;
                    items.sort_by(|a, b| b.published.cmp(&a.published));
                    for it in items.into_iter().take(PER_FEED) {
                        let published = it.published.map(|p| p.min(now)).unwrap_or(now);
                        if published < cutoff {
                            continue;
                        }
                        // The first time a feed is read its older news are not «new».
                        let read = first && published < now - chrono::Duration::hours(24);
                        let source = it.source.clone().unwrap_or_else(|| f.name.clone());
                        if insert_item(store, &c.id, &f.id, it, &source, published, read).await? {
                            report.new_items += 1;
                        }
                    }
                }
                Err(e) => {
                    f.error = Some(e.chars().take(300).collect());
                    report.errors.push(format!("{} ({}): {e}", f.name, c.name));
                }
            }
        }
        if changed {
            sqlx::query("UPDATE news_categories SET data = ? WHERE id = ?").bind(serde_json::to_string(&*c)?).bind(&c.id).execute(store.pool()).await?;
        }
    }
    prune(store, now).await?;
    Ok(report)
}

/// Keeps a news not seen yet; the same news from another outlet (same title in the last 3 days)
/// is added to the first one's «anche su». True when it is new.
async fn insert_item(store: &Store, category: &str, feed: &str, it: &parse::ParsedItem, source: &str, published: DateTime<Utc>, read: bool) -> Result<bool> {
    let key = url_key(&it.link);
    let exists = sqlx::query("SELECT 1 FROM news_items WHERE category_id = ? AND url_key = ?").bind(category).bind(&key).fetch_optional(store.pool()).await?;
    if exists.is_some() {
        return Ok(false);
    }
    let tkey = title_key(&it.title);
    if let Some(t) = &tkey {
        let since = ts(published - chrono::Duration::days(3));
        let twin = sqlx::query("SELECT url_key, source, also FROM news_items WHERE category_id = ? AND title_key = ? AND published >= ? LIMIT 1").bind(category).bind(t).bind(since).fetch_optional(store.pool()).await?;
        if let Some(row) = twin {
            let mut also: Vec<String> = serde_json::from_str(&row.get::<String, _>("also")).unwrap_or_default();
            if row.get::<String, _>("source") != source && !also.iter().any(|a| a == source) {
                also.push(source.to_string());
                sqlx::query("UPDATE news_items SET also = ? WHERE category_id = ? AND url_key = ?").bind(serde_json::to_string(&also)?).bind(category).bind(row.get::<String, _>("url_key")).execute(store.pool()).await?;
            }
            return Ok(false);
        }
    }
    // Read elsewhere (another category, same address): read here too.
    let read_elsewhere = sqlx::query("SELECT 1 FROM news_items WHERE url_key = ? AND read = 1 LIMIT 1").bind(&key).fetch_optional(store.pool()).await?.is_some();
    sqlx::query("INSERT INTO news_items (category_id, url_key, url, title, title_key, summary, source, feed_id, published, first_seen, read, saved, also) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, '[]')")
        .bind(category)
        .bind(&key)
        .bind(&it.link)
        .bind(&it.title)
        .bind(tkey.unwrap_or_else(|| format!("~{key}")))
        .bind(&it.summary)
        .bind(source)
        .bind(feed)
        .bind(ts(published))
        .bind(now_s())
        .bind(read || read_elsewhere)
        .execute(store.pool())
        .await?;
    Ok(true)
}

async fn prune(store: &Store, now: DateTime<Utc>) -> Result<u64> {
    let cutoff = ts(now - chrono::Duration::days(KEEP_DAYS));
    clean::prune(store, now).await?;
    Ok(sqlx::query("DELETE FROM news_items WHERE saved = 0 AND published < ? AND first_seen < ?").bind(&cutoff).bind(&cutoff).execute(store.pool()).await?.rows_affected())
}

// ---------- the news ----------

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Filter {
    /// Category id; none: all.
    pub category: Option<String>,
    /// "all", "unread" or "saved".
    pub show: String,
    /// Words that must all be in the title, the abstract or the outlet.
    pub query: String,
    /// Only the last hours (by date of the news).
    pub since_hours: Option<i64>,
    pub limit: Option<usize>,
    /// "relevance": day by day (local time, the newest day first), within the day Claude's score
    /// first (the news not scored last), then the newest.
    pub sort: String,
    /// From local midnight: "today", "yesterday" (since yesterday), "week" (the last 7 days); "": always.
    pub period: String,
    /// «In evidenza»: only Claude's score at least this (2: interesting and not to miss).
    pub min_relevance: Option<i64>,
    /// Only this outlet (exactly); "": all.
    pub source: String,
}

/// The start of a `Filter.period` in UTC, from `now` in local time.
pub fn period_start(period: &str, now: chrono::DateTime<chrono::Local>) -> Option<DateTime<Utc>> {
    use chrono::TimeZone;
    let back = match period {
        "today" => 0,
        "yesterday" => 1,
        "week" => 6,
        _ => return None,
    };
    let day = now.date_naive() - chrono::Duration::days(back);
    let midnight = day.and_hms_opt(0, 0, 0)?;
    // A midnight that does not exist (a change of time at 0:00): the first time that does.
    chrono::Local.from_local_datetime(&midnight).earliest().or_else(|| chrono::Local.from_local_datetime(&(midnight + chrono::Duration::hours(1))).earliest()).map(|d| d.with_timezone(&Utc))
}

#[derive(Serialize, Debug, PartialEq)]
pub struct SourceCount {
    pub name: String,
    pub count: i64,
}

/// The outlets of a category (none: of all), the ones with more news first.
pub async fn sources(store: &Store, category: Option<&str>) -> Result<Vec<SourceCount>> {
    let rows = sqlx::query("SELECT source, COUNT(DISTINCT url_key) AS n FROM news_items WHERE (? IS NULL OR category_id = ?) AND source <> '' GROUP BY source ORDER BY n DESC, source")
        .bind(category)
        .bind(category)
        .fetch_all(store.pool())
        .await?;
    Ok(rows.iter().map(|r| SourceCount { name: r.get("source"), count: r.get("n") }).collect())
}

/// Not judged by Claude out of the interests (score 0): those are not «to read», nor counted.
const IN_INTERESTS: &str = "(relevance IS NULL OR relevance <> 0)";

pub async fn items(store: &Store, f: &Filter) -> Result<Vec<Item>> {
    let mut sql = String::from("SELECT category_id, url_key, url, title, summary, source, published, read, saved, also, relevance FROM news_items WHERE 1 = 1");
    let mut binds: Vec<String> = Vec::new();
    if let Some(c) = f.category.as_deref().filter(|c| !c.is_empty()) {
        sql.push_str(" AND category_id = ?");
        binds.push(c.to_string());
    }
    match f.show.as_str() {
        // To read: not those Claude judged out of the interests (they stay in «Tutte»).
        "unread" => sql.push_str(&format!(" AND read = 0 AND {IN_INTERESTS}")),
        "saved" => sql.push_str(" AND saved = 1"),
        _ => {}
    }
    if let Some(h) = f.since_hours.filter(|h| *h > 0) {
        sql.push_str(" AND published >= ?");
        binds.push(ts(Utc::now() - chrono::Duration::hours(h)));
    }
    if let Some(start) = period_start(&f.period, chrono::Local::now()) {
        sql.push_str(" AND published >= ?");
        binds.push(ts(start));
    }
    if let Some(n) = f.min_relevance {
        // A number between 0 and 3, not a value of the user.
        sql.push_str(&format!(" AND relevance >= {}", n.clamp(0, 3)));
    }
    if !f.source.is_empty() {
        sql.push_str(" AND source = ?");
        binds.push(f.source.clone());
    }
    for w in f.query.split_whitespace().take(8) {
        sql.push_str(" AND (title LIKE ? ESCAPE '\\' OR summary LIKE ? ESCAPE '\\' OR source LIKE ? ESCAPE '\\')");
        let like = format!("%{}%", w.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        binds.extend([like.clone(), like.clone(), like]);
    }
    let limit = f.limit.unwrap_or(300).clamp(1, 1000);
    sql.push_str(if f.sort == "relevance" {
        " ORDER BY date(published, 'localtime') DESC, relevance IS NULL, relevance DESC, published DESC, first_seen DESC LIMIT ?"
    } else {
        " ORDER BY published DESC, first_seen DESC LIMIT ?"
    });
    // Only fixed fragments are added to `sql`; every value is bound.
    let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
    for b in &binds {
        q = q.bind(b);
    }
    // All the categories: the same address once (the first, newest).
    let fetch = if f.category.as_deref().is_some_and(|c| !c.is_empty()) { limit } else { limit * 2 };
    let rows = q.bind(fetch as i64).fetch_all(store.pool()).await?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for r in rows {
        let key: String = r.get("url_key");
        if !seen.insert(key.clone()) {
            continue;
        }
        out.push(Item {
            category_id: r.get("category_id"),
            key,
            url: r.get("url"),
            title: r.get("title"),
            summary: r.get("summary"),
            source: r.get("source"),
            published: r.get("published"),
            read: r.get::<bool, _>("read"),
            saved: r.get::<bool, _>("saved"),
            also: serde_json::from_str(&r.get::<String, _>("also")).unwrap_or_default(),
            relevance: r.get("relevance"),
        });
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

/// News to read per category.
pub async fn unread_counts(store: &Store) -> Result<HashMap<String, i64>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT category_id, COUNT(*) AS n FROM news_items WHERE read = 0 AND {IN_INTERESTS} GROUP BY category_id"))).fetch_all(store.pool()).await?;
    Ok(rows.iter().map(|r| (r.get::<String, _>("category_id"), r.get::<i64, _>("n"))).collect())
}

/// Read or saved, by address key: in every category that has it.
pub async fn mark(store: &Store, keys: &[String], read: Option<bool>, saved: Option<bool>) -> Result<()> {
    for k in keys {
        if let Some(r) = read {
            sqlx::query("UPDATE news_items SET read = ? WHERE url_key = ?").bind(r).bind(k).execute(store.pool()).await?;
        }
        if let Some(s) = saved {
            sqlx::query("UPDATE news_items SET saved = ? WHERE url_key = ?").bind(s).bind(k).execute(store.pool()).await?;
        }
    }
    Ok(())
}

// ---------- digests ----------

pub async fn digests(store: &Store, category: &str) -> Result<Vec<Digest>> {
    let rows = sqlx::query("SELECT id, category_id, hours, items, text, created_at, auto FROM news_digests WHERE category_id = ? ORDER BY created_at DESC LIMIT 30").bind(category).fetch_all(store.pool()).await?;
    Ok(rows
        .iter()
        .map(|r| Digest { id: r.get("id"), category_id: r.get("category_id"), hours: r.get("hours"), items: r.get("items"), text: r.get("text"), created_at: r.get("created_at"), auto: r.get::<bool, _>("auto") })
        .collect())
}

pub async fn save_digest(store: &Store, category: &str, hours: i64, items: i64, text: &str, auto: bool) -> Result<Digest> {
    if text.trim().is_empty() {
        bail!("lo specchietto è vuoto");
    }
    let d = Digest { id: uuid::Uuid::new_v4().to_string(), category_id: category.to_string(), hours, items, text: text.trim().to_string(), created_at: now_s(), auto };
    sqlx::query("INSERT INTO news_digests (id, category_id, hours, items, text, created_at, auto) VALUES (?, ?, ?, ?, ?, ?, ?)").bind(&d.id).bind(&d.category_id).bind(d.hours).bind(d.items).bind(&d.text).bind(&d.created_at).bind(auto).execute(store.pool()).await?;
    // The last 30 of the category.
    sqlx::query("DELETE FROM news_digests WHERE category_id = ? AND id NOT IN (SELECT id FROM news_digests WHERE category_id = ? ORDER BY created_at DESC LIMIT 30)").bind(category).bind(category).execute(store.pool()).await?;
    Ok(d)
}

// ---------- settings, news not seen yet ----------

const SETTINGS: &str = "news";
const SEEN: &str = "news_seen_at";
pub const CHANGED_EVENT: &str = "news:changed";

/// The options of «Notizie» (⋯ → Impostazioni delle Notizie).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Read the feeds every 30 minutes also with the page closed.
    pub background: bool,
    pub morning: Morning,
    /// The Assistente's choices, copied from the window (they live in its localStorage): the
    /// morning digest and the relevance run without a window.
    pub ai: AiPrefs,
    /// «Ripulisci con Claude» in the reader: "button" (on request) or "auto" (every article opened).
    pub clean: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Morning {
    pub enabled: bool,
    /// "HH:MM", local time.
    pub time: String,
    pub weekdays_only: bool,
    /// Category ids, one digest each.
    pub categories: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AiPrefs {
    pub enabled: bool,
    pub model: String,
    pub mask: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { background: true, morning: Morning::default(), ai: AiPrefs::default(), clean: "button".into() }
    }
}
impl Default for Morning {
    fn default() -> Self {
        Self { enabled: false, time: "08:00".into(), weekdays_only: true, categories: vec![] }
    }
}
impl Default for AiPrefs {
    fn default() -> Self {
        Self { enabled: false, model: String::new(), mask: true }
    }
}

/// Minutes after midnight of "HH:MM".
pub fn minutes_of(t: &str) -> Option<u32> {
    let (h, m) = t.trim().split_once(':')?;
    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

pub async fn settings(store: &Store) -> Settings {
    store.get_setting::<Settings>(SETTINGS).await.ok().flatten().unwrap_or_default()
}

pub async fn save_settings(store: &Store, mut s: Settings) -> Result<Settings> {
    if minutes_of(&s.morning.time).is_none() {
        bail!("ora dello specchietto non valida: {}", s.morning.time);
    }
    let cats = categories(store).await?;
    s.morning.categories.retain(|id| cats.iter().any(|c| &c.id == id));
    if s.morning.enabled && s.morning.categories.is_empty() {
        bail!("scegli almeno una categoria per lo specchietto del mattino");
    }
    if !matches!(s.clean.as_str(), "button" | "auto") {
        s.clean = "button".into();
    }
    if s.morning.enabled && !s.ai.enabled {
        bail!("lo specchietto del mattino usa l'Assistente, che è spento (Impostazioni → Assistente)");
    }
    store.set_setting(SETTINGS, Some(&s)).await?;
    Ok(s)
}

/// When the user last looked at the page; the first time: now.
async fn seen_at(store: &Store) -> Result<String> {
    if let Some(s) = store.get_setting::<String>(SEEN).await? {
        return Ok(s);
    }
    let now = now_s();
    store.set_setting(SEEN, Some(&now)).await?;
    Ok(now)
}

/// News to read that arrived after the last look at the page (the same address once).
pub async fn fresh_count(store: &Store) -> Result<i64> {
    let since = seen_at(store).await?;
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(DISTINCT url_key) FROM news_items WHERE read = 0 AND {IN_INTERESTS} AND first_seen > ?"))).bind(since).fetch_one(store.pool()).await?)
}

/// Counts for the sidebar and the page, after anything that changes them.
pub async fn changed(app: &tauri::AppHandle) {
    use tauri::{Emitter, Manager};
    let state = app.state::<AppState>();
    let (Ok(unread), Ok(fresh)) = (unread_counts(&state.store).await, fresh_count(&state.store).await) else { return };
    let _ = app.emit(CHANGED_EVENT, json!({ "unread": unread, "fresh": fresh }));
}

// ---------- what Claude gets ----------

const IT_MONTHS: [&str; 12] = ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"];

/// «4 dic, 09:00» in local time.
fn short_date(iso: &str) -> String {
    use chrono::{Datelike, Timelike};
    match DateTime::parse_from_rfc3339(iso) {
        Ok(d) => {
            let d = d.with_timezone(&chrono::Local);
            format!("{} {}, {:02}:{:02}", d.day(), IT_MONTHS[d.month0() as usize], d.hour(), d.minute())
        }
        Err(_) => iso.to_string(),
    }
}

pub struct DigestContext {
    pub text: String,
    pub count: usize,
}

/// The text Claude gets for a digest: one line per news, newest first (or as given), at most `max`.
pub fn digest_context(cat: &Category, items: &[Item], hours: i64, max: usize) -> DigestContext {
    let list = &items[..items.len().min(max)];
    let interests = cat.interests.trim();
    let mut lines = vec![
        format!("Categoria: {}", cat.name),
        format!("Periodo: ultime {hours} ore"),
        if interests.is_empty() { "Cosa interessa all'utente: non indicato (scegli tu le notizie più importanti)".to_string() } else { format!("Cosa interessa all'utente: {interests}") },
        format!("Notizie ({}{}):", list.len(), if items.len() > list.len() { format!(" delle {} più recenti", items.len()) } else { String::new() }),
    ];
    for i in list {
        let also = if i.also.is_empty() { String::new() } else { format!(" (anche su {})", i.also.join(", ")) };
        let sum = if i.summary.is_empty() { String::new() } else { format!(" — {}", i.summary) };
        let rel = match i.relevance {
            Some(3) => " ★ da non perdere",
            Some(2) => " ★ interessante",
            _ => "",
        };
        lines.push(format!("- [{}{also}, {}]{rel} {}{sum} <{}>", i.source, short_date(&i.published), i.title, i.url));
    }
    DigestContext { text: lines.join("\n"), count: list.len() }
}

#[derive(Serialize)]
pub struct DigestContextOut {
    pub text: String,
    pub count: usize,
}

// ---------- articles ----------

static ARTICLE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?is)<article\b[^>]*>(.*?)</article\s*>").unwrap());
static MAIN: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?is)<main\b[^>]*>(.*?)</main\s*>").unwrap());
static BODY: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?is)<body\b[^>]*>(.*)</body\s*>").unwrap());
static NOISE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?is)<(nav|header|footer|aside|form|figure|noscript|svg|button|iframe|script|style|template)\b.*?</(nav|header|footer|aside|form|figure|noscript|svg|button|iframe|script|style|template)\s*>").unwrap()
});
static COMMENT: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?s)<!--.*?-->").unwrap());
static PAGE_TITLE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?is)<title\b[^>]*>(.*?)</title\s*>").unwrap());
static H1: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?is)<h1\b[^>]*>(.*?)</h1\s*>").unwrap());
static META: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?is)<meta\b([^>]*)>").unwrap());
static ATTR: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"(?is)([a-z:_-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap());
static HEADING: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?is)<h([1-6])\b[^>]*>(.*?)</h[1-6]\s*>").unwrap());
static LI: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?is)<li\b[^>]*>(.*?)</li\s*>").unwrap());
static BREAK: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i)<br\s*/?>").unwrap());
static BLOCK_END: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i)</(p|div|section|tr|table|ul|ol|blockquote|pre|dd|dt)\s*>|<(p|div|section|ul|ol|blockquote|pre)\b[^>]*>").unwrap());
/// Tags inside a sentence: gone without a space («dall’<a>Oms</a>» is «dall’Oms»).
static INLINE_TAG: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i)</?(a|b|i|em|strong|span|u|s|small|sup|sub|mark|abbr|cite|q|time|code|font)\b[^>]*>").unwrap());
static ANY_TAG: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?s)<[^>]*>").unwrap());

/// The `content` of a `<meta property|name="…">` of the page.
pub fn meta(html: &str, name: &str) -> Option<String> {
    META.captures_iter(html).find_map(|m| {
        let attrs: Vec<(String, String)> = ATTR.captures_iter(&m[1]).map(|a| (a[1].to_ascii_lowercase(), a.get(2).or(a.get(3)).map(|v| v.as_str()).unwrap_or("").to_string())).collect();
        let named = attrs.iter().any(|(k, v)| (k == "property" || k == "name") && v.eq_ignore_ascii_case(name));
        named.then(|| attrs.iter().find(|(k, _)| k == "content").map(|(_, v)| parse::plain(v))).flatten().filter(|v| !v.is_empty())
    })
}

/// A paragraph worth keeping: real text, not a menu entry or a button.
fn is_text(s: &str) -> bool {
    let words = s.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count();
    s.chars().count() >= 40 || (words >= 3 && s.ends_with(['.', ':', '?', '!', '»', '"', '”']))
}

/// Letters and digits only, lower case: the same title with other quotes or dashes.
fn folded(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Class and id with these pieces are not the article: sharing, newsletters, «read also», ads,
/// pop-ups, cookie walls (ANSA: `prompt-to-accept`), the questions of the outlet's AI (Il Sole 24 Ore:
/// `gpt24-suggest`). Not `paywall` nor `subscriber`: by Google's convention they mark the article
/// text itself.
const NOISE_PARTS: &[&str] = &[
    "newsletter", "social", "share", "sharing", "breadcrumb", "cookie", "related", "correlat", "leggi-anche", "readmore", "read-more", "promo", "sponsor",
    "popup", "tooltip", "dropdown", "banner", "advert", "consent", "accept", "gdpr", "gpt24", "outbrain", "taboola",
];
/// The same, but only as a whole word of the class (`cta` yes, `actual` no).
const NOISE_WORDS: &[&str] = &["cta", "ad", "ads", "adv", "tag", "tags", "bio", "author", "authors", "comment", "comments", "modal", "toolbar", "widget", "sidebar", "rating", "print", "skip", "menu", "nav"];
/// A short paragraph with one of these is a line of the site, not of the article: only phrases
/// that a news does not use («Netflix ha perso 200mila abbonati» stays).
const NOISE_PHRASES: &[&str] = &[
    "translated by ai", "ai preferiti su google", "riproduzione riservata", "iscriviti alla newsletter", "iscriviti alla nostra", "abbonati ora", "sign up for our", "subscribe to our",
    "chiedilo al sole", "domande di approfondimento generate", "contenuto basato su fatti", "lingue parlate:", "calcola il tuo preventivo", "all rights reserved", "tutti i diritti riservati",
];
/// A very short paragraph that starts with one of these is a button or a label of the site.
const NOISE_LABELS: &[&str] = &["newsletter", "leggi anche", "leggi pure", "pubblicità", "advertisement", "abbonati", "iscriviti", "subscribe", "sign up", "scopri di più", "read more", "related"];
/// Paragraphs at least this long are text, whatever they say.
const NOISE_PHRASE_MAX: usize = 200;
const NOISE_LABEL_MAX: usize = 60;
/// Inside a sentence: never removed for the class (a `<span class="tooltip">` is a word of the text).
const INLINE: &[&str] = &["a", "span", "b", "i", "em", "strong", "small", "sup", "sub", "time", "abbr", "code", "mark", "q", "cite", "u", "s", "label", "font"];
/// A node with more text than this is not removed for its class: it may wrap the article.
const NOISE_NODE_MAX: usize = 3000;

fn noisy_name(v: &str) -> bool {
    let v = v.to_ascii_lowercase();
    NOISE_PARTS.iter().any(|p| v.contains(p)) || v.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| NOISE_WORDS.contains(&w))
}

/// The page without the nodes whose class or id says they are not the article, and without
/// footers, menus and forms (a short article would lose to the long text of a footer).
fn without_noise(html: &str) -> dom_query::Document {
    let doc = dom_query::Document::from(html);
    doc.select("footer, nav, aside, form, dialog, script, style, noscript, template").remove();
    let sel = doc.select("[class], [id]");
    let noisy: Vec<_> = sel
        .nodes()
        .iter()
        .filter(|n| n.node_name().is_some_and(|t| !matches!(t.as_ref(), "html" | "body" | "article" | "main") && !INLINE.contains(&t.as_ref())))
        .filter(|n| n.attr("class").is_some_and(|c| noisy_name(&c)) || n.attr("id").is_some_and(|i| noisy_name(&i)))
        .filter(|n| n.text().chars().count() <= NOISE_NODE_MAX)
        .cloned()
        .collect();
    for n in noisy {
        n.remove_from_parent();
    }
    doc
}

/// The article found by Readability (the reader mode of Firefox) in the page without noise, as HTML.
fn readable_part(doc: dom_query::Document, url: Option<&str>) -> Option<String> {
    let url = url.filter(|u| u.starts_with("http"));
    let mut r = dom_smoothie::Readability::with_document(doc, url, Some(dom_smoothie::Config { max_elements_to_parse: 20_000, ..Default::default() })).ok()?;
    let a = r.parse().ok()?;
    Some(a.content.to_string())
}

/// The part of the page by the old way: the longest `<article>`, or `<main>`, or the body.
fn tagged_part(html: &str) -> String {
    let html = COMMENT.replace_all(html, "");
    ARTICLE
        .captures_iter(&html)
        .map(|c| c.get(1).unwrap().as_str())
        .max_by_key(|s| s.len())
        .filter(|s| s.len() > 500)
        .or_else(|| MAIN.captures(&html).map(|c| c.get(1).unwrap().as_str()))
        .or_else(|| BODY.captures(&html).map(|c| c.get(1).unwrap().as_str()))
        .unwrap_or(&html)
        .to_string()
}

/// The readable text of an article page as simple markdown (paragraphs, `###` headings, `- `
/// lists). Returns (title, text): the title from `og:title`, the first `<h1>` or `<title>`.
/// The article is found by Readability, after removing the nodes with a class of sharing,
/// newsletter, ads…; when it finds too little (a short article), the `<article>` (the longest),
/// or `<main>`, or the body of the same page without noise.
pub fn article_text(html: &str, url: Option<&str>) -> (String, String) {
    let title = meta(html, "og:title")
        .or_else(|| H1.captures(html).map(|c| parse::plain(&c[1])).filter(|t| !t.is_empty()))
        .or_else(|| PAGE_TITLE.captures(html).map(|c| parse::plain(&c[1])))
        .unwrap_or_default();
    let doc = without_noise(html);
    let quiet = doc.html().to_string();
    let text = readable_part(doc, url).map(|p| markdown_of(&p, &title)).filter(|t| t.chars().count() >= 400).unwrap_or_else(|| markdown_of(&tagged_part(&quiet), &title));
    (title, parse::clip(&text, ARTICLE_CHARS))
}

/// Short paragraphs of the site (newsletter, «translated by AI», «read also»…) and repeated ones out.
fn without_site_lines(blocks: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    blocks
        .into_iter()
        .filter(|b| {
            let low = b.trim_start_matches(['#', '-', ' ']).to_lowercase();
            let n = low.chars().count();
            !(n < NOISE_PHRASE_MAX && NOISE_PHRASES.iter().any(|p| low.contains(p))) && !(n < NOISE_LABEL_MAX && NOISE_LABELS.iter().any(|p| low.starts_with(p)))
        })
        .filter(|b| b.starts_with('#') || seen.insert(folded(b)))
        .collect()
}

/// A piece of HTML as the markdown of the reader.
fn markdown_of(part: &str, title: &str) -> String {
    let part = COMMENT.replace_all(part, "");
    let mut s = NOISE.replace_all(&part, "").into_owned();
    s = LI.replace_all(&s, |c: &regex::Captures| format!("\n- {}", parse::plain(&c[1]))).into_owned();
    s = HEADING.replace_all(&s, |c: &regex::Captures| format!("\n\n{} {}\n\n", if &c[1] <= "3" { "###" } else { "####" }, parse::plain(&c[2]))).into_owned();
    s = BREAK.replace_all(&s, "\n").into_owned();
    s = BLOCK_END.replace_all(&s, "\n\n").into_owned();
    s = INLINE_TAG.replace_all(&s, "").into_owned();
    s = ANY_TAG.replace_all(&s, " ").into_owned();
    let s = parse::unescape(&s);
    let lines: Vec<String> = s.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    let title_key = folded(title);
    let mut blocks: Vec<String> = vec![];
    for b in lines.join("\n").split("\n\n") {
        let b = b.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>();
        if b.is_empty() {
            continue;
        }
        if b.iter().all(|l| l.starts_with("- ")) {
            // A list: kept when its entries are sentences, not a row of links.
            let items: Vec<&str> = b.into_iter().filter(|l| l.chars().count() >= 25 || is_text(l)).collect();
            if !items.is_empty() {
                blocks.push(items.join("\n"));
            }
            continue;
        }
        let text = b.join(" ");
        if let Some(h) = text.strip_prefix("### ").or_else(|| text.strip_prefix("#### ")) {
            if !h.is_empty() && h.chars().count() <= 160 && folded(h) != title_key {
                blocks.push(text.clone());
            }
        } else if is_text(&text) {
            blocks.push(text);
        }
    }
    // No heading left at the end, nor two in a row with nothing between them.
    let mut out: Vec<String> = vec![];
    for b in without_site_lines(blocks) {
        if b.starts_with('#') && out.last().is_some_and(|l| l.starts_with('#')) {
            out.pop();
        }
        out.push(b);
    }
    while out.last().is_some_and(|l| l.starts_with('#')) {
        out.pop();
    }
    out.join("\n\n")
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Article {
    pub url: String,
    pub title: String,
    pub text: String,
    /// The outlet (`og:site_name`). No lead image: the webview would load it without the checks of `fetch`.
    pub site: Option<String>,
    /// Why the text could not be read (paywall, redirect page, error).
    pub problem: Option<String>,
    /// The text cleaned by Claude, when it was (`clean.rs`); `text` stays the whole one.
    pub cleaned: Option<clean::Cleaned>,
}

pub async fn article(url: &str) -> Article {
    match fetch::get(url, "text/html,application/xhtml+xml;q=0.9,*/*;q=0.5", MAX_PAGE_BYTES).await {
        Ok(f) => {
            let (title, text) = article_text(&f.body, Some(&f.url));
            let problem = (text.chars().count() < 400).then(|| "la pagina ha pochissimo testo (forse è a pagamento, o un rimando come quelli di Google News)".to_string());
            Article { url: f.url, title, text, site: meta(&f.body, "og:site_name"), problem, cleaned: None }
        }
        Err(e) => Article { url: url.to_string(), title: String::new(), text: String::new(), site: None, problem: Some(format!("{e:#}")), cleaned: None },
    }
}

// ---------- export ----------

pub async fn export(store: &Store) -> Result<Value> {
    let cats = categories(store).await?;
    Ok(json!({
        "skipper": "news",
        "version": 1,
        "categories": cats.iter().map(|c| json!({
            "name": c.name, "interests": c.interests, "catalogId": c.catalog_id,
            "feeds": c.feeds.iter().map(|f| json!({ "name": f.name, "url": f.url, "lang": f.lang, "enabled": f.enabled })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    }))
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub added: Vec<String>,
    /// Categories with the same name: their feeds were merged.
    pub merged: Vec<String>,
}

pub async fn import(store: &Store, v: &Value) -> Result<ImportReport> {
    if v["skipper"] != "news" {
        bail!("non è un file di categorie delle Notizie di Skipper");
    }
    let list: Vec<Category> = serde_json::from_value(v["categories"].clone()).map_err(|e| anyhow!("file non valido: {e}"))?;
    let mut report = ImportReport { added: vec![], merged: vec![] };
    for mut c in list {
        let existing = categories(store).await?.into_iter().find(|x| x.name.eq_ignore_ascii_case(c.name.trim()));
        for f in c.feeds.iter_mut() {
            f.id = String::new();
        }
        match existing {
            Some(mut e) => {
                for f in c.feeds {
                    if !e.feeds.iter().any(|x| x.url == f.url) {
                        e.feeds.push(f);
                    }
                }
                if e.interests.trim().is_empty() {
                    e.interests = c.interests;
                }
                report.merged.push(e.name.clone());
                save_category(store, e).await?;
            }
            None => {
                c.id = String::new();
                let saved = save_category(store, c).await?;
                report.added.push(saved.name);
            }
        }
    }
    Ok(report)
}

// ---------- commands ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub categories: Vec<Category>,
    pub unread: HashMap<String, i64>,
    /// News arrived since the user last looked at the page (`news_seen`).
    pub fresh: i64,
}

#[tauri::command]
pub async fn news_settings_get(state: State<'_, AppState>) -> CmdResult<Settings> {
    Ok(settings(&state.store).await)
}

#[tauri::command]
pub async fn news_settings_set(state: State<'_, AppState>, settings: Settings) -> CmdResult<Settings> {
    Ok(save_settings(&state.store, settings).await?)
}

/// The Assistente's choices of the window (on, model, masking), for the jobs without a window.
#[tauri::command]
pub async fn news_ai_prefs(state: State<'_, AppState>, prefs: AiPrefs) -> CmdResult<()> {
    let mut s = settings(&state.store).await;
    if s.ai != prefs {
        s.ai = prefs;
        state.store.set_setting(SETTINGS, Some(&s)).await?;
    }
    Ok(())
}

/// The page was looked at: nothing is «new» any more.
#[tauri::command]
pub async fn news_seen(app: tauri::AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    state.store.set_setting(SEEN, Some(&now_s())).await?;
    changed(&app).await;
    Ok(())
}

/// The text of a digest for Claude, the same the morning digest uses.
#[tauri::command]
pub async fn news_digest_context(state: State<'_, AppState>, category: String, hours: i64) -> CmdResult<DigestContextOut> {
    let cats = categories(&state.store).await?;
    let cat = cats.iter().find(|c| c.id == category).ok_or_else(|| anyhow!("categoria non trovata"))?;
    let list = items(&state.store, &Filter { category: Some(category.clone()), since_hours: Some(hours), limit: Some(400), ..Default::default() }).await?;
    let c = digest_context(cat, &list, hours, 150);
    Ok(DigestContextOut { text: c.text, count: c.count })
}

/// Claude scores the news of the category not scored yet; how many were scored.
#[tauri::command]
pub async fn news_rank(app: tauri::AppHandle, state: State<'_, AppState>, category: String, model: String, mask: bool) -> CmdResult<usize> {
    let n = rank::rank(&state.store, &category, &AiPrefs { enabled: true, model, mask }).await?;
    changed(&app).await;
    Ok(n)
}

#[tauri::command]
pub async fn news_overview(state: State<'_, AppState>) -> CmdResult<Overview> {
    Ok(Overview { categories: categories(&state.store).await?, unread: unread_counts(&state.store).await?, fresh: fresh_count(&state.store).await? })
}

#[tauri::command]
pub fn news_catalog() -> Vec<CatalogCategory> {
    catalog()
}

#[tauri::command]
pub async fn news_category_add_catalog(state: State<'_, AppState>, catalog_id: String) -> CmdResult<Category> {
    Ok(add_from_catalog(&state.store, &catalog_id).await?)
}

#[tauri::command]
pub async fn news_category_save(state: State<'_, AppState>, category: Category) -> CmdResult<Category> {
    Ok(save_category(&state.store, category).await?)
}

#[tauri::command]
pub async fn news_category_delete(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    Ok(delete_category(&state.store, &id).await?)
}

#[tauri::command]
pub async fn news_categories_reorder(state: State<'_, AppState>, ids: Vec<String>) -> CmdResult<()> {
    Ok(reorder(&state.store, &ids).await?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedTest {
    pub title: String,
    pub count: usize,
    pub newest: Option<String>,
    pub sample: Vec<String>,
    /// The address was a web page, not a feed: the feeds found for that site (the fields above empty).
    pub candidates: Vec<FeedCandidate>,
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FeedCandidate {
    pub url: String,
    pub title: String,
    pub count: usize,
    pub newest: Option<String>,
    /// "it" or "en" from the page's `<html lang>`, when it says.
    pub lang: Option<String>,
}

static LINK_TAG: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?is)<link\b([^>]*)>").unwrap());
static HTML_LANG: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"(?is)<html\b[^>]*\blang\s*=\s*["']?([a-z]{2})"#).unwrap());
/// Where sites usually keep their feed, tried when the page does not say.
const FEED_PATHS: [&str; 6] = ["/feed", "/rss", "/feed.xml", "/rss.xml", "/atom.xml", "/index.xml"];

/// The feeds a page announces (`<link rel="alternate" type="application/rss+xml" href>`), absolute.
pub fn feed_links(html: &str, base: &url::Url) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for m in LINK_TAG.captures_iter(html) {
        let attrs: HashMap<String, String> = ATTR.captures_iter(&m[1]).map(|a| (a[1].to_ascii_lowercase(), parse::unescape(a.get(2).or(a.get(3)).map(|v| v.as_str()).unwrap_or("")))).collect();
        let rel = attrs.get("rel").map(|r| r.to_ascii_lowercase()).unwrap_or_default();
        let kind = attrs.get("type").map(|r| r.to_ascii_lowercase()).unwrap_or_default();
        if !rel.split_whitespace().any(|r| r == "alternate") || !(kind.contains("rss") || kind.contains("atom")) {
            continue;
        }
        let Some(u) = attrs.get("href").and_then(|h| base.join(h.trim()).ok()) else { continue };
        if matches!(u.scheme(), "http" | "https") && !out.contains(&u.to_string()) {
            out.push(u.to_string());
        }
    }
    out
}

/// The feeds of a site, from the page `html` read at `page_url`: those it announces, otherwise
/// the usual paths. Only those that answer with news, read in parallel (each one checked by `fetch`).
async fn discover(page_url: &str, html: &str) -> Vec<FeedCandidate> {
    let Ok(base) = url::Url::parse(page_url) else { return vec![] };
    let mut urls = feed_links(html, &base);
    if urls.is_empty() {
        urls = FEED_PATHS.iter().filter_map(|p| base.join(p).ok().map(|u| u.to_string())).collect();
    }
    urls.truncate(6);
    let lang = HTML_LANG.captures(html).map(|c| c[1].to_ascii_lowercase()).filter(|l| l == "it" || l == "en");
    let found = futures::future::join_all(urls.iter().map(|u| async move { (u.clone(), fetch_feed(u).await) })).await;
    let mut out: Vec<FeedCandidate> = vec![];
    for (url, r) in found {
        let Ok(f) = r else { continue };
        if f.items.is_empty() || out.iter().any(|c| c.title == f.title && c.count == f.items.len()) {
            continue;
        }
        out.push(FeedCandidate { newest: f.items.iter().filter_map(|i| i.published).max().map(ts), url, title: f.title, count: f.items.len(), lang: lang.clone() });
    }
    out
}

/// Reads a feed before it is saved: its name, how many news, the newest. The address of a site
/// (a web page) gives instead the feeds found for it.
#[tauri::command]
pub async fn news_feed_test(url: String) -> CmdResult<FeedTest> {
    let url = clean_feed_url(&url)?;
    let page = fetch::get(&url, ACCEPT_FEED, MAX_FEED_BYTES).await?;
    match parse::parse(&page.body) {
        Ok(f) if f.items.is_empty() => Err(anyhow!("il feed è vuoto: nessuna notizia").into()),
        Ok(f) => {
            let newest = f.items.iter().filter_map(|i| i.published).max().map(ts);
            Ok(FeedTest { title: f.title, count: f.items.len(), newest, sample: f.items.iter().take(3).map(|i| i.title.clone()).collect(), candidates: vec![] })
        }
        Err(e) => {
            if !page.body.trim_start().get(..600).unwrap_or(page.body.trim_start()).to_ascii_lowercase().contains("<html") {
                return Err(e.into());
            }
            let candidates = discover(&page.url, &page.body).await;
            if candidates.is_empty() {
                return Err(anyhow!("è una pagina web, non un feed, e non ho trovato il feed del sito: cerca «RSS» sul sito, oppure usa una ricerca di Google News").into());
            }
            Ok(FeedTest { title: String::new(), count: 0, newest: None, sample: vec![], candidates })
        }
    }
}

#[tauri::command]
pub async fn news_refresh(app: tauri::AppHandle, state: State<'_, AppState>, category: Option<String>, force: bool) -> CmdResult<RefreshReport> {
    let r = refresh(&state.store, category.as_deref(), force).await?;
    changed(&app).await;
    Ok(r)
}

#[tauri::command]
pub async fn news_items(state: State<'_, AppState>, filter: Filter) -> CmdResult<Vec<Item>> {
    Ok(items(&state.store, &filter).await?)
}

#[tauri::command]
pub async fn news_sources(state: State<'_, AppState>, category: Option<String>) -> CmdResult<Vec<SourceCount>> {
    Ok(sources(&state.store, category.as_deref().filter(|c| !c.is_empty())).await?)
}

#[tauri::command]
pub async fn news_mark(app: tauri::AppHandle, state: State<'_, AppState>, keys: Vec<String>, read: Option<bool>, saved: Option<bool>) -> CmdResult<()> {
    mark(&state.store, &keys, read, saved).await?;
    if read.is_some() {
        changed(&app).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn news_digests(state: State<'_, AppState>, category: String) -> CmdResult<Vec<Digest>> {
    Ok(digests(&state.store, &category).await?)
}

#[tauri::command]
pub async fn news_digest_save(state: State<'_, AppState>, category: String, hours: i64, items: i64, text: String) -> CmdResult<Digest> {
    Ok(save_digest(&state.store, &category, hours, items, &text, false).await?)
}

#[tauri::command]
pub async fn news_digest_delete(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    sqlx::query("DELETE FROM news_digests WHERE id = ?").bind(&id).execute(state.store.pool()).await.map_err(anyhow::Error::from)?;
    Ok(())
}

/// The article for the reader, with the text cleaned by Claude when it was already.
#[tauri::command]
pub async fn news_article(state: State<'_, AppState>, url: String) -> CmdResult<Article> {
    let mut a = article(&url).await;
    if !a.text.is_empty() {
        a.cleaned = clean::cached(&state.store, &url, &a.text).await?;
    }
    Ok(a)
}

/// «Ripulisci con Claude»: the text of the reader without the blocks that are not the article.
#[tauri::command]
pub async fn news_article_clean(state: State<'_, AppState>, url: String, title: String, text: String, model: String, mask: bool) -> CmdResult<clean::Cleaned> {
    if text.trim().is_empty() {
        return Err(anyhow!("l'articolo non ha testo da ripulire").into());
    }
    Ok(clean::clean(&state.store, &url, &title, &text, &AiPrefs { enabled: true, model, mask }).await?)
}

#[tauri::command]
pub async fn news_export(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    let v = export(&state.store).await?;
    std::fs::write(&path, serde_json::to_string_pretty(&v).map_err(anyhow::Error::from)?).map_err(|e| anyhow!("non riesco a scrivere {path}: {e}"))?;
    Ok(())
}

#[tauri::command]
pub async fn news_import(state: State<'_, AppState>, path: String) -> CmdResult<ImportReport> {
    let text = std::fs::read_to_string(&path).map_err(|e| anyhow!("non riesco a leggere {path}: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| anyhow!("il file non è JSON valido: {e}"))?;
    Ok(import(&state.store, &v).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn store() -> Store {
        let dir = std::env::temp_dir().join(format!("connector-news-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Store::open(&dir.join("t.db")).await.unwrap()
    }

    fn item(title: &str, link: &str, hours_ago: i64) -> parse::ParsedItem {
        parse::ParsedItem { title: title.into(), link: link.into(), summary: "abstract".into(), published: Some(Utc::now() - chrono::Duration::hours(hours_ago)), source: None }
    }

    #[test]
    fn keys() {
        assert_eq!(url_key("https://www.ilsole24ore.com/art/x/?utm_source=rss&utm_medium=feed#top"), "ilsole24ore.com/art/x");
        assert_eq!(url_key("http://ilsole24ore.com/art/x"), "ilsole24ore.com/art/x");
        assert_eq!(url_key("https://a.test/p?id=3&fbclid=zz"), "a.test/p?id=3");
        assert_eq!(title_key("Borsa: Milano chiude in RIALZO, bene le banche!").as_deref(), Some("borsa milano chiude in rialzo bene le banche"));
        assert!(title_key("Editoriale").is_none());
    }

    #[test]
    fn catalog_is_whole() {
        let c = catalog();
        assert!(c.len() >= 15);
        let mut ids = HashSet::new();
        for cat in &c {
            assert!(ids.insert(cat.id.clone()), "{} twice", cat.id);
            assert!(cat.feeds.len() >= 4, "{}", cat.id);
            assert!(!cat.hint.is_empty());
            for f in &cat.feeds {
                assert!(f.url.starts_with("https://") && matches!(f.lang.as_str(), "it" | "en"), "{}", f.url);
            }
        }
    }

    #[tokio::test]
    async fn fresh_relevance_and_context() {
        let st = store().await;
        let c = save_category(&st, Category { name: "Finanza".into(), interests: "banche".into(), feeds: vec![Feed { url: "https://a.test/feed".into(), enabled: true, ..Default::default() }], ..Default::default() }).await.unwrap();
        let f = &c.feeds[0].id;
        let now = Utc::now();
        assert!(insert_item(&st, &c.id, f, &item("Prima notizia sulle banche italiane di oggi", "https://a.test/1", 1), "A", now - chrono::Duration::minutes(1), false).await.unwrap());
        // The first look at the page: what is there is not «new».
        assert_eq!(fresh_count(&st).await.unwrap(), 0);
        st.set_setting(SEEN, Some(&ts(now - chrono::Duration::minutes(1)))).await.unwrap();
        sqlx::query("UPDATE news_items SET first_seen = ?").bind(ts(now - chrono::Duration::minutes(5))).execute(st.pool()).await.unwrap();
        assert!(insert_item(&st, &c.id, f, &item("Seconda notizia, sul petrolio e sul gas", "https://a.test/2", 1), "B", now - chrono::Duration::minutes(2), false).await.unwrap());
        sqlx::query("UPDATE news_items SET first_seen = ? WHERE url = 'https://a.test/2'").bind(ts(now + chrono::Duration::seconds(5))).execute(st.pool()).await.unwrap();
        assert_eq!(fresh_count(&st).await.unwrap(), 1);
        mark(&st, &[url_key("https://a.test/2")], Some(true), None).await.unwrap();
        assert_eq!(fresh_count(&st).await.unwrap(), 0, "read: not new any more");

        // By relevance (the same day): scored first, then the newest; other interests clear the scores.
        sqlx::query("UPDATE news_items SET relevance = 3 WHERE url = 'https://a.test/2'").execute(st.pool()).await.unwrap();
        let by_date = items(&st, &Filter { category: Some(c.id.clone()), ..Default::default() }).await.unwrap();
        let by_rel = items(&st, &Filter { category: Some(c.id.clone()), sort: "relevance".into(), ..Default::default() }).await.unwrap();
        assert_eq!((by_date[0].url.as_str(), by_rel[0].url.as_str(), by_rel[0].relevance, by_rel[1].relevance), ("https://a.test/1", "https://a.test/2", Some(3), None));
        let ctx = digest_context(&c, &by_rel, 24, 1);
        assert_eq!(ctx.count, 1);
        assert!(ctx.text.starts_with("Categoria: Finanza\nPeriodo: ultime 24 ore\nCosa interessa all'utente: banche\nNotizie (1 delle 2 più recenti):\n- [B, "), "{}", ctx.text);
        assert!(ctx.text.ends_with("] ★ da non perdere Seconda notizia, sul petrolio e sul gas — abstract <https://a.test/2>"), "{}", ctx.text);
        save_category(&st, Category { interests: "petrolio".into(), ..c.clone() }).await.unwrap();
        assert!(items(&st, &Filter::default()).await.unwrap().iter().all(|i| i.relevance.is_none()));
        assert!(digest_context(&Category { interests: " ".into(), ..c }, &by_date, 168, 150).text.contains("non indicato"));
    }

    #[tokio::test]
    async fn categories_items_read_saved_and_twins() {
        let st = store().await;
        let ai = add_from_catalog(&st, "ai").await.unwrap();
        assert!(add_from_catalog(&st, "ai").await.unwrap_err().to_string().contains("già"));
        assert!(ai.feeds.iter().all(|f| !f.id.is_empty() && f.enabled));
        let mine = save_category(&st, Category { name: "  Il   mio stack ".into(), feeds: vec![Feed { url: "https://laravel-news.com/feed".into(), enabled: true, ..Default::default() }, Feed { url: "https://laravel-news.com/feed".into(), ..Default::default() }], ..Default::default() }).await.unwrap();
        assert_eq!((mine.name.as_str(), mine.feeds.len(), mine.feeds[0].name.as_str()), ("Il mio stack", 1, "laravel-news.com"));
        assert!(save_category(&st, Category { name: "il MIO stack".into(), ..Default::default() }).await.is_err());
        assert!(save_category(&st, Category { name: "x".into(), feeds: vec![Feed { url: "file:///etc/passwd".into(), ..Default::default() }], ..Default::default() }).await.is_err());

        let fa = &ai.feeds[0].id;
        let now = Utc::now();
        let t = "OpenAI presenta un nuovo modello per programmare";
        assert!(insert_item(&st, &ai.id, fa, &item(t, "https://a.test/1?utm_source=x", 1), "A", now - chrono::Duration::hours(1), false).await.unwrap());
        assert!(!insert_item(&st, &ai.id, fa, &item(t, "https://a.test/1", 1), "A", now, false).await.unwrap(), "same address");
        assert!(!insert_item(&st, &ai.id, fa, &item(&format!("{t}!"), "https://b.test/9", 1), "B", now, false).await.unwrap(), "same news elsewhere");
        assert!(insert_item(&st, &mine.id, &mine.feeds[0].id, &item(t, "https://a.test/1", 1), "A", now, false).await.unwrap(), "another category keeps it");
        assert!(insert_item(&st, &ai.id, fa, &item("Altro", "https://a.test/2", 3), "A", now - chrono::Duration::hours(3), false).await.unwrap());

        let all = items(&st, &Filter { category: Some(ai.id.clone()), ..Default::default() }).await.unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].title.as_str(), all[0].also.clone()), (t, vec!["B".to_string()]));
        assert_eq!(items(&st, &Filter::default()).await.unwrap().len(), 2, "the same address once in «Tutte»");
        assert_eq!(unread_counts(&st).await.unwrap()[&ai.id], 2);

        mark(&st, &[all[0].key.clone()], Some(true), Some(true)).await.unwrap();
        assert_eq!(unread_counts(&st).await.unwrap()[&ai.id], 1);
        assert!(!unread_counts(&st).await.unwrap().contains_key(&mine.id), "read in every category");
        assert_eq!(items(&st, &Filter { show: "saved".into(), ..Default::default() }).await.unwrap().len(), 1);
        assert_eq!(items(&st, &Filter { query: "modello OpenAI".into(), category: Some(ai.id.clone()), ..Default::default() }).await.unwrap().len(), 1);
        assert_eq!(items(&st, &Filter { query: "100%".into(), ..Default::default() }).await.unwrap().len(), 0);
        assert_eq!(items(&st, &Filter { since_hours: Some(2), category: Some(ai.id.clone()), ..Default::default() }).await.unwrap().len(), 1);

        // Old news go, the saved ones stay (saved in both categories).
        assert_eq!(prune(&st, now + chrono::Duration::days(KEEP_DAYS + 1)).await.unwrap(), 1);
        assert_eq!(items(&st, &Filter::default()).await.unwrap().len(), 1);

        let d = save_digest(&st, &ai.id, 24, 2, "## Oggi\n- uno", true).await.unwrap();
        assert_eq!(digests(&st, &ai.id).await.unwrap()[0].id, d.id);
        assert!(digests(&st, &ai.id).await.unwrap()[0].auto);
        delete_category(&st, &ai.id).await.unwrap();
        assert!(digests(&st, &ai.id).await.unwrap().is_empty());
        assert_eq!(categories(&st).await.unwrap().len(), 1);

        // Export and import: same name merges the feeds.
        let v = export(&st).await.unwrap();
        let r = import(&st, &v).await.unwrap();
        assert_eq!((r.added.len(), r.merged.len()), (0, 1));
        assert_eq!(categories(&st).await.unwrap()[0].feeds.len(), 1);
        assert!(import(&st, &json!({ "x": 1 })).await.is_err());
    }

    /// «Per rilevanza» day by day; the news out of the interests (0) not «to read» nor counted.
    #[tokio::test]
    async fn relevance_within_the_day_and_zero_hidden() {
        use chrono::{Local, TimeZone};
        let st = store().await;
        let c = save_category(&st, Category { name: "Finanza".into(), interests: "banche".into(), feeds: vec![Feed { url: "https://a.test/feed".into(), enabled: true, ..Default::default() }], ..Default::default() }).await.unwrap();
        let f = &c.feeds[0].id;
        let today = Local::now().date_naive();
        let at = |d: chrono::NaiveDate, h: u32| Local.from_local_datetime(&d.and_hms_opt(h, 0, 0).unwrap()).unwrap().with_timezone(&Utc);
        let yesterday = today.pred_opt().unwrap();
        let titles = ["", "Il governo vara la manovra di bilancio", "Le banche superano gli stress test europei", "Petrolio in rialzo dopo il vertice Opec", "Bitcoin torna sopra i centomila dollari", "Nuovo record per le esportazioni di vino"];
        for (n, when, rel) in [(1, at(today, 10), Some(1)), (2, at(today, 9), Some(3)), (3, at(yesterday, 23), Some(3)), (4, at(today, 11), Some(0)), (5, at(today, 8), None)] {
            let url = format!("https://a.test/{n}");
            assert!(insert_item(&st, &c.id, f, &item(titles[n], &url, 1), "A", when, false).await.unwrap());
            sqlx::query("UPDATE news_items SET relevance = ? WHERE url = ?").bind(rel).bind(&url).execute(st.pool()).await.unwrap();
        }
        let order = |l: Vec<Item>| l.iter().map(|i| i.url.trim_start_matches("https://a.test/").to_string()).collect::<Vec<_>>().join(",");
        let all = items(&st, &Filter { category: Some(c.id.clone()), sort: "relevance".into(), ..Default::default() }).await.unwrap();
        assert_eq!(order(all), "2,1,4,5,3", "today by score (not scored last), then yesterday");
        let unread = items(&st, &Filter { category: Some(c.id.clone()), show: "unread".into(), ..Default::default() }).await.unwrap();
        assert_eq!(order(unread), "1,2,5,3", "the 0 is not to read");
        assert_eq!(unread_counts(&st).await.unwrap().get(&c.id), Some(&4));
        // Today, «In evidenza», one outlet.
        let today_only = items(&st, &Filter { category: Some(c.id.clone()), sort: "relevance".into(), period: "today".into(), ..Default::default() }).await.unwrap();
        assert_eq!(order(today_only), "2,1,4,5", "yesterday out");
        let hot = items(&st, &Filter { category: Some(c.id.clone()), min_relevance: Some(2), ..Default::default() }).await.unwrap();
        assert_eq!(order(hot), "2,3");
        sqlx::query("UPDATE news_items SET source = 'Il Sole' WHERE url IN ('https://a.test/1', 'https://a.test/3')").execute(st.pool()).await.unwrap();
        let sole = items(&st, &Filter { category: Some(c.id.clone()), source: "Il Sole".into(), ..Default::default() }).await.unwrap();
        assert_eq!(order(sole), "1,3");
        assert_eq!(sources(&st, Some(&c.id)).await.unwrap(), vec![SourceCount { name: "A".into(), count: 3 }, SourceCount { name: "Il Sole".into(), count: 2 }]);
        assert_eq!(sources(&st, None).await.unwrap().len(), 2);
    }

    #[test]
    fn period_from_local_midnight() {
        use chrono::{Local, TimeZone};
        let now = Local.with_ymd_and_hms(2026, 12, 4, 0, 30, 0).unwrap();
        let at = |d: u32| Local.with_ymd_and_hms(2026, 12, d, 0, 0, 0).unwrap().with_timezone(&Utc);
        assert_eq!(period_start("today", now), Some(at(4)), "just after midnight: from midnight, not 24 hours");
        assert_eq!(period_start("yesterday", now), Some(at(3)));
        assert_eq!(period_start("week", now), Some(Local.with_ymd_and_hms(2026, 11, 28, 0, 0, 0).unwrap().with_timezone(&Utc)), "today and the 6 days before");
        assert_eq!(period_start("", now), None);
        assert_eq!(period_start("boh", now), None);
    }

    #[test]
    fn article_text_without_menus() {
        let html = format!(
            "<html><head><title>Titolo &amp; pezzo</title></head><body><nav><a>Home</a><a>Economia</a></nav><article><h1>Il titolo</h1><p>{}</p><aside>Leggi anche</aside><p>Seconda frase dell'articolo che continua abbastanza a lungo.</p></article><footer>Copyright</footer></body></html>",
            "Prima frase lunga dell'articolo, con abbastanza parole per essere testo vero. ".repeat(10)
        );
        let (title, text) = article_text(&html, None);
        assert_eq!(title, "Il titolo", "the <h1> before the page title");
        assert!(text.contains("Prima frase") && text.contains("Seconda frase"), "{text}");
        assert!(text.contains("vero.\n\nSeconda frase"), "paragraphs apart: {text}");
        assert!(!text.contains("Economia") && !text.contains("Copyright") && !text.contains("Leggi anche"), "{text}");
        assert!(!text.contains("### Il titolo"), "the title is not repeated: {text}");
    }

    #[test]
    fn feed_links_of_a_page() {
        let base = url::Url::parse("https://www.sito.it/economia/").unwrap();
        let html = r#"<head><link rel="stylesheet" href="/a.css"><link rel="alternate" type="application/rss+xml" title="Tutto" href="/feed/"><link type='application/atom+xml' rel='alternate' href='https://www.sito.it/atom.xml'><link rel="alternate" hreflang="en" href="/en/"><link rel="alternate" type="application/rss+xml" href="/feed/"><link rel="alternate" type="application/rss+xml" href="javascript:x"></head>"#;
        assert_eq!(feed_links(html, &base), vec!["https://www.sito.it/feed/", "https://www.sito.it/atom.xml"]);
        assert!(feed_links("<html></html>", &base).is_empty());
    }

    #[test]
    fn article_markdown_and_meta() {
        let body = "Una frase dell'articolo abbastanza lunga da essere considerata testo vero.";
        let html = format!(
            r#"<html><head><title>Pagina - Sito</title><meta content="Il vero titolo &amp; basta" property="og:title"><meta property='og:site_name' content='Il Sito'><meta property="og:image" content="/img/a.jpg"></head>
<body><main><h2>Il contesto</h2><p>{body}</p><!-- <p>commento nascosto che non deve comparire da nessuna parte.</p> --><ul><li><a href="/">Home</a></li><li><a href="/x">Esteri</a></li></ul>
<ul><li>Primo punto dell'elenco con un po' di testo.</li><li>Secondo punto dell'elenco, anche lui lungo.</li></ul><h3>Nota</h3><h3>Fine</h3><p>Ultimo<br>paragrafo dell'articolo che chiude il discorso.</p><h4>Leggi anche</h4></main></body></html>"#
        );
        let (title, text) = article_text(&html, None);
        assert_eq!(title, "Il vero titolo & basta");
        assert_eq!(meta(&html, "og:site_name").as_deref(), Some("Il Sito"));
        assert_eq!(meta(&html, "og:image").as_deref(), Some("/img/a.jpg"));
        assert_eq!(
            text,
            format!("### Il contesto\n\n{body}\n\n- Primo punto dell'elenco con un po' di testo.\n- Secondo punto dell'elenco, anche lui lungo.\n\n### Fine\n\nUltimo paragrafo dell'articolo che chiude il discorso.")
        );
    }

    #[test]
    fn article_text_without_the_lines_of_the_site() {
        let para = |n: usize| format!("<p>Paragrafo {n} dell'articolo: il consiglio di amministrazione ha approvato il bilancio, con ricavi in crescita e un dividendo più alto di quello dell'anno scorso.</p>");
        let body: String = (1..=6).map(para).collect();
        let html = format!(
            r#"<html><head><meta property="og:title" content="Il bilancio approvato"></head><body>
<div class="hmarket-head-breadcrumb"><a href="/">Finanza</a> <a href="/">Homepage</a></div>
<article><h1>Il bilancio approvato</h1>
<span class="agoogle-pref-txt">Aggiungi Il Sole 24 Ore ai preferiti su Google</span>
<div class="dropdown-menu"><p class="atranslate-help-txt">Translated by AI. Questo testo è stato tradotto automaticamente.</p></div>
{body}
<p>Translated by AI. Questo testo è stato tradotto automaticamente.</p>
<section class="gpt24-suggest"><h3>Chiedilo al Sole</h3><p>Domande di approfondimento generate da 24Ore AI: quanto vale il dividendo rispetto al 2025?</p></section>
<div class="author-bio"><p>Antonella Olivieri, inviato. Lingue parlate: italiano, inglese. Argomenti: finanza e banche.</p></div>
<h2 class="scta-title">Newsletter</h2><p>Iscriviti alla newsletter del mattino.</p>
<p>Paragrafo finale dell'articolo, che chiude il discorso sul bilancio con le prossime scadenze del gruppo.</p>
</article></body></html>"#
        );
        let (title, text) = article_text(&html, Some("https://www.ilsole24ore.com/art/x"));
        assert_eq!(title, "Il bilancio approvato");
        assert!(text.contains("Paragrafo 1 dell'articolo") && text.contains("Paragrafo 6") && text.contains("Paragrafo finale"), "{text}");
        for junk in ["Homepage", "preferiti su Google", "Translated by AI", "Chiedilo al Sole", "24Ore AI", "Lingue parlate", "Newsletter", "Iscriviti"] {
            assert!(!text.contains(junk), "«{junk}» in: {text}");
        }
    }

    #[test]
    fn real_sentences_with_site_words_stay() {
        let blocks = ["Netflix ha perso 200mila abbonati.", "### Il mercato della pubblicità", "La newsletter di Substack conta un milione di iscritti.", "Iscriviti alla newsletter", "Leggi anche", "Pubblicità", "Translated by AI. Il testo è tradotto."]
            .map(String::from)
            .to_vec();
        assert_eq!(without_site_lines(blocks), vec!["Netflix ha perso 200mila abbonati.", "### Il mercato della pubblicità", "La newsletter di Substack conta un milione di iscritti."]);
        // A word with a class inside a sentence, and the text marked `paywall`, stay.
        let html = format!("<html><body><article><div class=\"paywall\"><p>Primo paragrafo con una <span class=\"tooltip\">parola</span> spiegata, abbastanza lungo da essere testo vero.</p>{}</div></article></body></html>", "<p>Altro paragrafo dell'articolo, anche lui abbastanza lungo da essere considerato testo.</p>".repeat(6));
        let (_, text) = article_text(&html, None);
        assert!(text.contains("con una parola spiegata"), "{text}");
    }

    #[test]
    fn noisy_class_names() {
        for c in ["gpt24-suggest", "scta newsletter-box", "social-share", "ad", "box ad-top", "author-bio", "dropdown-menu"] {
            assert!(noisy_name(c), "{c}");
        }
        for c in ["article-body", "headline", "read", "content", "badge", "biography-text-of-the-article lead", "story"] {
            assert!(!noisy_name(c) || c.starts_with("biography"), "{c}");
        }
    }

    /// The reader on a saved page: `NEWS_FILE=/tmp/pagina.html cargo test news::tests::article_file -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn article_file() {
        let html = std::fs::read_to_string(std::env::var("NEWS_FILE").unwrap()).unwrap();
        let (title, text) = article_text(&html, std::env::var("NEWS_URL").ok().as_deref());
        println!("{title}\n\n{text}");
    }

    /// The reader on a real page: `NEWS_URL=https://… cargo test news::tests::article_live -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn article_live() {
        let a = article(&std::env::var("NEWS_URL").unwrap()).await;
        println!("{} | {:?} | {:?}\n\n{}", a.title, a.site, a.problem, a.text);
    }

    /// The feeds of a real site: `NEWS_URL=ilpost.it cargo test news::tests::discover_live -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn discover_live() {
        match news_feed_test(std::env::var("NEWS_URL").unwrap()).await {
            Ok(t) => println!("{} {} {:?}", t.title, t.count, t.candidates),
            Err(e) => println!("errore: {e:?}"),
        }
    }

    /// Reads every feed of the catalog from the Internet: `cargo test news::tests::catalog_feeds_answer -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn catalog_feeds_answer() {
        let mut bad = vec![];
        for c in catalog() {
            for f in c.feeds {
                match fetch_feed(&f.url).await {
                    Ok(p) if !p.items.is_empty() => {
                        let newest = p.items.iter().filter_map(|i| i.published).max();
                        println!("ok {:4} {:>6}h {}", p.items.len(), newest.map(|n| (Utc::now() - n).num_hours()).unwrap_or(-1), f.url);
                        println!("     «{}» {} — {}", p.items[0].title, p.items[0].source.as_deref().unwrap_or(""), p.items[0].summary);
                    }
                    Ok(_) => bad.push(format!("vuoto: {}", f.url)),
                    Err(e) => bad.push(format!("{e:#}: {}", f.url)),
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
