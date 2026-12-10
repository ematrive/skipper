//! «Per rilevanza»: Claude scores the news of a category against what the user wrote in «Cosa ti
//! interessa» (0 out of the interests … 3 not to miss). Only the news of the last 48 hours not
//! scored yet, at most 150 per run; the scores stay in `news_items.relevance` and go when the
//! interests change (`save_category`).
use std::collections::HashMap;

use anyhow::{anyhow, bail, Result};
use sqlx::Row;

use super::{categories, now_s, AiPrefs, Category};
use crate::store::Store;

const MAX: usize = 150;
const HOURS: i64 = 48;

pub struct Pending {
    pub key: String,
    pub title: String,
    pub source: String,
    pub summary: String,
}

/// The text Claude gets: the interests, then the news numbered from 1.
pub fn rank_context(cat: &Category, list: &[Pending]) -> String {
    let mut lines = vec![format!("Categoria: {}", cat.name), format!("Cosa interessa all'utente: {}", cat.interests.trim()), "Notizie:".to_string()];
    for (n, p) in list.iter().enumerate() {
        let sum = if p.summary.is_empty() { String::new() } else { format!(" — {}", super::parse::clip(&p.summary, 240)) };
        lines.push(format!("{}. [{}] {}{sum}", n + 1, p.source, p.title));
    }
    lines.join("\n")
}

/// The scores in Claude's answer, by position (1-based): «12: 2», also «12. 2» or «- 12: 2».
pub fn parse_scores(answer: &str, count: usize) -> HashMap<usize, i64> {
    let mut out = HashMap::new();
    for line in answer.lines() {
        let l = line.trim().trim_start_matches(['-', '*', '`', ' ']).trim_end_matches('`');
        let Some((n, v)) = l.split_once([':', '.', '=']) else { continue };
        let (Ok(n), Some(v)) = (n.trim().parse::<usize>(), v.trim().chars().next().and_then(|c| c.to_digit(10))) else { continue };
        if (1..=count).contains(&n) && v <= 3 {
            out.insert(n, v as i64);
        }
    }
    out
}

async fn pending(store: &Store, category: &str) -> Result<Vec<Pending>> {
    let since = super::ts(chrono::Utc::now() - chrono::Duration::hours(HOURS));
    let rows = sqlx::query("SELECT url_key, title, source, summary FROM news_items WHERE category_id = ? AND relevance IS NULL AND published >= ? ORDER BY published DESC LIMIT ?")
        .bind(category)
        .bind(since)
        .bind(MAX as i64)
        .fetch_all(store.pool())
        .await?;
    Ok(rows.iter().map(|r| Pending { key: r.get("url_key"), title: r.get("title"), source: r.get("source"), summary: r.get("summary") }).collect())
}

/// Scores the news of the category not scored yet; how many got a score.
pub async fn rank(store: &Store, category: &str, ai: &AiPrefs) -> Result<usize> {
    let cats = categories(store).await?;
    let cat = cats.iter().find(|c| c.id == category).ok_or_else(|| anyhow!("categoria non trovata"))?;
    if cat.interests.trim().is_empty() {
        bail!("scrivi prima cosa ti interessa nelle Fonti di «{}»: Claude ordina secondo quello", cat.name);
    }
    let list = pending(store, category).await?;
    if list.is_empty() {
        return Ok(0);
    }
    let answer = crate::ai::ask_text(crate::ai::AiRequest { task: crate::ai::AiTask::NewsRank, context: rank_context(cat, &list), question: None, model: ai.model.clone(), mask: ai.mask, truncated: false }).await?;
    let scores = parse_scores(&answer, list.len());
    if scores.is_empty() {
        bail!("Claude non ha dato i punteggi nel formato atteso");
    }
    let now = now_s();
    for (n, v) in &scores {
        sqlx::query("UPDATE news_items SET relevance = ?, relevance_at = ? WHERE category_id = ? AND url_key = ?").bind(v).bind(&now).bind(category).bind(&list[n - 1].key).execute(store.pool()).await?;
    }
    Ok(scores.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_from_a_loose_answer() {
        let a = "Ecco i punteggi:\n1: 3\n2. 0\n- 3: 2 (banche)\n`4: 1`\n5: 7\n9: 2\nx: 1\n6 = 1";
        let s = parse_scores(a, 6);
        assert_eq!(s.get(&1), Some(&3));
        assert_eq!(s.get(&2), Some(&0));
        assert_eq!(s.get(&3), Some(&2));
        assert_eq!(s.get(&4), Some(&1));
        assert_eq!(s.get(&5), None, "out of range score");
        assert_eq!(s.get(&9), None, "no such news");
        assert_eq!(s.get(&6), Some(&1));
    }

    #[test]
    fn context_numbers_the_news() {
        let cat = Category { id: "c".into(), name: "Finanza".into(), interests: " banche ".into(), catalog_id: None, feeds: vec![] };
        let t = rank_context(&cat, &[Pending { key: "k".into(), title: "Titolo".into(), source: "ANSA".into(), summary: "Abstract.".into() }]);
        assert_eq!(t, "Categoria: Finanza\nCosa interessa all'utente: banche\nNotizie:\n1. [ANSA] Titolo — Abstract.");
    }
}
