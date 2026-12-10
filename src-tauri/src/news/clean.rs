//! «Ripulisci con Claude» in the reader: Claude gets the text of the article in numbered blocks
//! (the paragraphs of the markdown) and answers only with the numbers of the blocks that are not
//! the article (menus, newsletters, author bio, the outlet's AI questions…). The text stays the
//! one of the page, word for word: nothing is rewritten. The result stays in `news_articles` (one
//! row per address, 30 days, with a hash of the text it came from: an article updated by the
//! outlet is shown whole again), so an article is cleaned once.
use anyhow::Result;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::Row;

use super::{now_s, url_key, AiPrefs};
use crate::store::Store;

/// When Claude would remove more than this share of the text, nothing is removed.
const MAX_REMOVED: f64 = 0.6;
pub const KEEP_DAYS: i64 = 30;

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Cleaned {
    pub text: String,
    /// Blocks removed.
    pub removed: usize,
}

/// The blocks of the reader's markdown: paragraphs, headings and lists, apart by a blank line.
pub fn blocks(text: &str) -> Vec<&str> {
    text.split("\n\n").map(str::trim).filter(|b| !b.is_empty()).collect()
}

/// The text Claude gets: the title, then the blocks numbered from 1.
pub fn clean_context(title: &str, text: &str) -> String {
    let mut out = format!("Titolo: {title}\n");
    for (n, b) in blocks(text).iter().enumerate() {
        out.push_str(&format!("\n[{}] {b}\n", n + 1));
    }
    out
}

/// The block numbers in Claude's answer: «3, 5, 9-11», also on more lines, in brackets or after
/// «Blocchi:»; «nessuno» or nothing: none. A line with words («il blocco 4 resta») is not read,
/// and numbers out of 1..=count are ignored.
pub fn parse_drop(answer: &str, count: usize) -> Vec<usize> {
    let mut out = std::collections::BTreeSet::new();
    let numbers: Vec<&str> = answer
        .lines()
        .map(|l| l.rsplit_once(':').map(|(_, r)| r).unwrap_or(l))
        .filter(|l| !l.chars().any(char::is_alphabetic))
        .collect();
    let norm: String = numbers.join(" ").chars().map(|c| if c.is_ascii_digit() || c == '-' || c == '–' { c } else { ' ' }).collect();
    for tok in norm.split_whitespace() {
        let tok = tok.replace('–', "-");
        let mut parts = tok.split('-').filter(|p| !p.is_empty());
        let (Some(a), b) = (parts.next().and_then(|p| p.parse::<usize>().ok()), parts.next().and_then(|p| p.parse::<usize>().ok())) else { continue };
        let b = b.unwrap_or(a);
        if b < a || b - a > count {
            continue;
        }
        out.extend((a..=b).filter(|n| (1..=count).contains(n)));
    }
    out.into_iter().collect()
}

/// The text without the blocks in `drop` (1-based); the text as it is when they are most of it.
pub fn apply(text: &str, drop: &[usize]) -> Cleaned {
    let all = blocks(text);
    let total: usize = all.iter().map(|b| b.chars().count()).sum();
    let gone: usize = all.iter().enumerate().filter(|(i, _)| drop.contains(&(i + 1))).map(|(_, b)| b.chars().count()).sum();
    if drop.is_empty() || total == 0 || gone as f64 > total as f64 * MAX_REMOVED {
        if !drop.is_empty() {
            log::warn!("notizie, pulizia di Claude scartata: toglieva {gone} caratteri su {total}");
        }
        return Cleaned { text: all.join("\n\n"), removed: 0 };
    }
    let kept: Vec<&str> = all.iter().enumerate().filter(|(i, _)| !drop.contains(&(i + 1))).map(|(_, b)| *b).collect();
    Cleaned { text: kept.join("\n\n"), removed: all.len() - kept.len() }
}

fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// The article already cleaned by Claude, if it was, from this same `source` text.
pub async fn cached(store: &Store, url: &str, source: &str) -> Result<Option<Cleaned>> {
    let row = sqlx::query("SELECT text, removed FROM news_articles WHERE url_key = ? AND source_hash = ?").bind(url_key(url)).bind(hash(source)).fetch_optional(store.pool()).await?;
    Ok(row.map(|r| Cleaned { text: r.get("text"), removed: r.get::<i64, _>("removed") as usize }))
}

pub async fn save(store: &Store, url: &str, source: &str, c: &Cleaned) -> Result<()> {
    sqlx::query("INSERT OR REPLACE INTO news_articles (url_key, text, removed, cleaned_at, source_hash) VALUES (?, ?, ?, ?, ?)")
        .bind(url_key(url))
        .bind(&c.text)
        .bind(c.removed as i64)
        .bind(now_s())
        .bind(hash(source))
        .execute(store.pool())
        .await?;
    Ok(())
}

/// Claude cleans the text of the article at `url`; the result is kept.
pub async fn clean(store: &Store, url: &str, title: &str, text: &str, ai: &AiPrefs) -> Result<Cleaned> {
    let count = blocks(text).len();
    let answer = crate::ai::ask_text(crate::ai::AiRequest { task: crate::ai::AiTask::NewsClean, context: clean_context(title, text), question: None, model: ai.model.clone(), mask: ai.mask, truncated: false }).await?;
    let c = apply(text, &parse_drop(&answer, count));
    save(store, url, text, &c).await?;
    Ok(c)
}

pub async fn prune(store: &Store, now: chrono::DateTime<chrono::Utc>) -> Result<u64> {
    let cutoff = super::ts(now - chrono::Duration::days(KEEP_DAYS));
    Ok(sqlx::query("DELETE FROM news_articles WHERE cleaned_at < ?").bind(cutoff).execute(store.pool()).await?.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_from_a_loose_answer() {
        assert_eq!(parse_drop("3, 5, 9-11", 12), vec![3, 5, 9, 10, 11]);
        assert_eq!(parse_drop("nessuno", 12), Vec::<usize>::new());
        assert_eq!(parse_drop("", 12), Vec::<usize>::new());
        assert_eq!(parse_drop("Blocchi da togliere:\n- [2]\n- [7–8]\n`14`", 10), vec![2, 7, 8], "out of range ignored");
        assert_eq!(parse_drop("0, 4-2, 1-999999", 5), Vec::<usize>::new(), "nonsense ignored");
        assert_eq!(parse_drop("Il blocco 4 resta, tolgo il 2.\nBlocchi da togliere: 2, 6", 8), vec![2, 6], "words are not numbers");
    }

    #[test]
    fn blocks_removed_but_not_most_of_the_text() {
        let text = "### Titoletto\n\nPrimo paragrafo vero dell'articolo, abbastanza lungo.\n\nNewsletter\n\nSecondo paragrafo vero dell'articolo, anche lui lungo.";
        assert_eq!(clean_context("T", text), "Titolo: T\n\n[1] ### Titoletto\n\n[2] Primo paragrafo vero dell'articolo, abbastanza lungo.\n\n[3] Newsletter\n\n[4] Secondo paragrafo vero dell'articolo, anche lui lungo.\n");
        let c = apply(text, &[3]);
        assert_eq!(c.removed, 1);
        assert!(!c.text.contains("Newsletter") && c.text.contains("Primo") && c.text.contains("\n\nSecondo"), "{}", c.text);
        let c = apply(text, &[2, 3, 4]);
        assert_eq!((c.removed, c.text.as_str()), (0, text), "most of the text: kept");
        assert_eq!(apply(text, &[]).removed, 0);
    }

    /// Claude on a saved page: `NEWS_FILE=/tmp/pagina.html cargo test news::clean::tests::clean_live -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn clean_live() {
        let html = std::fs::read_to_string(std::env::var("NEWS_FILE").unwrap()).unwrap();
        let (title, text) = super::super::article_text(&html, None);
        let ctx = clean_context(&title, &text);
        let answer = crate::ai::ask_text(crate::ai::AiRequest { task: crate::ai::AiTask::NewsClean, context: ctx.clone(), question: None, model: String::new(), mask: true, truncated: false }).await.unwrap();
        let c = apply(&text, &parse_drop(&answer, blocks(&text).len()));
        println!("{ctx}\n--- risposta: {answer}\n--- tolti {}\n{}", c.removed, c.text);
    }

    #[tokio::test]
    async fn kept_per_address_and_pruned() {
        let dir = std::env::temp_dir().join(format!("connector-news-clean-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let st = Store::open(&dir.join("t.db")).await.unwrap();
        assert!(cached(&st, "https://a.it/x", "intero").await.unwrap().is_none());
        let c = Cleaned { text: "testo".into(), removed: 2 };
        save(&st, "https://a.it/x?utm_source=rss", "intero", &c).await.unwrap();
        assert_eq!(cached(&st, "https://a.it/x", "intero").await.unwrap(), Some(c));
        assert_eq!(cached(&st, "https://a.it/x", "aggiornato dalla testata").await.unwrap(), None, "another text: cleaned again");
        assert_eq!(prune(&st, chrono::Utc::now()).await.unwrap(), 0);
        assert_eq!(prune(&st, chrono::Utc::now() + chrono::Duration::days(KEEP_DAYS + 1)).await.unwrap(), 1);
    }
}
