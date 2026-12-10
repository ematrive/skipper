//! From the minutes with a message to the hours of each day and project. Pure (tested):
//! 1. a session is active from a message to the next when they are at most `gap` apart, plus a
//!    `tail` after the last one (reading and checking the answer);
//! 2. only the minutes inside the working hours count;
//! 3. a minute is worth one minute, split among the projects active in it (work in parallel does
//!    not count twice);
//! 4. each day at most `max_day`, then rounded to `round` keeping the total; the hours missing to
//!    `max_day` are «non attribuite».
use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};

use super::collect::Session;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Schedule {
    /// 1 = Monday … 7 = Sunday.
    pub days: Vec<u32>,
    /// Working slots, "HH:MM" from–to.
    pub slots: Vec<(String, String)>,
    pub gap_min: i64,
    pub tail_min: i64,
    pub max_day_min: i64,
    pub round_min: i64,
}

impl Default for Schedule {
    fn default() -> Self {
        Schedule { days: vec![1, 2, 3, 4, 5], slots: vec![("09:00".into(), "13:00".into()), ("14:00".into(), "18:00".into())], gap_min: 15, tail_min: 5, max_day_min: 480, round_min: 15 }
    }
}

fn hm(s: &str) -> Option<u32> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 24 && m < 60).then_some(h * 60 + m)
}

impl Schedule {
    fn working(&self, t: NaiveDateTime) -> bool {
        if !self.days.contains(&t.weekday().number_from_monday()) {
            return false;
        }
        let m = t.hour() * 60 + t.minute();
        self.slots.iter().any(|(a, b)| matches!((hm(a), hm(b)), (Some(a), Some(b)) if m >= a && m < b))
    }

    pub fn workday(&self, d: NaiveDate) -> bool {
        self.days.contains(&d.weekday().number_from_monday())
    }

    pub fn check(&self) -> anyhow::Result<()> {
        if self.slots.iter().any(|(a, b)| !matches!((hm(a), hm(b)), (Some(a), Some(b)) if a < b)) {
            anyhow::bail!("fascia oraria non valida: usa HH:MM, con l'inizio prima della fine");
        }
        if self.gap_min < 1 || self.round_min < 1 || self.max_day_min < 1 || self.tail_min < 0 {
            anyhow::bail!("valori non validi nell'orario");
        }
        Ok(())
    }
}

/// A session with where it comes from (server name or «Mac»).
pub struct Sourced<'a> {
    pub source: &'a str,
    pub session: &'a Session,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// source + folder + branch.
    pub key: String,
    pub source: String,
    pub cwd: String,
    pub branch: String,
    pub titles: Vec<String>,
    pub prompts: Vec<String>,
    /// Rounded.
    pub minutes: i64,
    /// Before rounding and the cap (fractions of a minute out).
    pub measured: i64,
    /// First and last working minute, "HH:MM".
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Day {
    /// YYYY-MM-DD
    pub date: String,
    pub rows: Vec<Row>,
    pub unassigned: i64,
}

pub fn key(source: &str, cwd: &str, branch: &str) -> String {
    format!("{source}\u{1f}{cwd}\u{1f}{branch}")
}

/// Rounds `parts` to multiples of `step` so that they add up to `total` (a multiple of `step`):
/// largest remainders first.
pub fn round_parts(parts: &[f64], step: i64, total: i64) -> Vec<i64> {
    let step_f = step as f64;
    let mut out: Vec<i64> = parts.iter().map(|p| (p / step_f).floor() as i64 * step).collect();
    let mut left = total - out.iter().sum::<i64>();
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|&a, &b| {
        let ra = parts[a] - out[a] as f64;
        let rb = parts[b] - out[b] as f64;
        rb.partial_cmp(&ra).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(&b))
    });
    let mut i = 0;
    while left > 0 && !order.is_empty() {
        out[order[i % order.len()]] += step;
        left -= step;
        i += 1;
    }
    out
}

/// What a key is, and the sessions that were active on each day.
struct Meta {
    source: String,
    cwd: String,
    branch: String,
}

/// One day of one key while it is being summed.
struct Acc {
    minutes: f64,
    first: NaiveDateTime,
    last: NaiveDateTime,
    sessions: BTreeSet<usize>,
}

/// The days of `sessions`, with `local` turning epoch seconds into local time.
pub fn days(sessions: &[Sourced], sch: &Schedule, local: impl Fn(i64) -> NaiveDateTime) -> Vec<Day> {
    // Active minutes per key.
    let mut keys: Vec<String> = vec![];
    let mut key_idx: HashMap<String, usize> = HashMap::new();
    let mut meta: Vec<Meta> = vec![];
    // Minute → (key, session) active in it.
    let mut active: BTreeMap<i64, BTreeSet<(usize, usize)>> = BTreeMap::new();
    for (si, s) in sessions.iter().enumerate() {
        let k = key(s.source, &s.session.cwd, &s.session.branch);
        let i = *key_idx.entry(k.clone()).or_insert_with(|| {
            keys.push(k);
            meta.push(Meta { source: s.source.to_string(), cwd: s.session.cwd.clone(), branch: s.session.branch.clone() });
            keys.len() - 1
        });
        let m = &s.session.minutes;
        for (j, &t) in m.iter().enumerate() {
            let end = match m.get(j + 1) {
                Some(&n) if n - t <= sch.gap_min => n,
                _ => t + sch.tail_min.max(1),
            };
            for x in t..end {
                active.entry(x).or_default().insert((i, si));
            }
        }
    }
    // Minutes per day and key, inside the working hours.
    let mut per: BTreeMap<NaiveDate, BTreeMap<usize, Acc>> = BTreeMap::new();
    for (&m, set) in &active {
        let t = local(m * 60);
        if !sch.working(t) {
            continue;
        }
        let in_minute: BTreeSet<usize> = set.iter().map(|(k, _)| *k).collect();
        let share = 1.0 / in_minute.len() as f64;
        let day = per.entry(t.date()).or_default();
        for &i in &in_minute {
            let e = day.entry(i).or_insert(Acc { minutes: 0.0, first: t, last: t, sessions: BTreeSet::new() });
            e.minutes += share;
            e.first = e.first.min(t);
            e.last = e.last.max(t);
        }
        for &(i, si) in set {
            if let Some(e) = day.get_mut(&i) {
                e.sessions.insert(si);
            }
        }
    }
    per.into_iter()
        .map(|(date, by_key)| {
            let measured: f64 = by_key.values().map(|v| v.minutes).sum();
            let capped = measured.min(sch.max_day_min as f64);
            let scale = if measured > 0.0 { capped / measured } else { 0.0 };
            let idx: Vec<usize> = by_key.keys().copied().collect();
            let parts: Vec<f64> = by_key.values().map(|v| v.minutes * scale).collect();
            let total = ((capped / sch.round_min as f64).round() as i64 * sch.round_min).min(sch.max_day_min);
            let rounded = round_parts(&parts, sch.round_min, total);
            let mut rows: Vec<Row> = idx
                .iter()
                .zip(rounded)
                .map(|(&i, minutes)| {
                    let a = &by_key[&i];
                    let m = &meta[i];
                    // Titles and prompts of the sessions active on this day only.
                    let of = |f: fn(&Session) -> &String| -> Vec<String> { a.sessions.iter().map(|&si| f(sessions[si].session).clone()).filter(|x| !x.is_empty()).collect::<BTreeSet<_>>().into_iter().collect() };
                    Row {
                        key: keys[i].clone(),
                        source: m.source.clone(),
                        cwd: m.cwd.clone(),
                        branch: m.branch.clone(),
                        titles: of(|s| &s.title),
                        prompts: of(|s| &s.prompt),
                        minutes,
                        measured: a.minutes.round() as i64,
                        from: a.first.format("%H:%M").to_string(),
                        to: (a.last + chrono::Duration::minutes(1)).format("%H:%M").to_string(),
                    }
                })
                .collect();
            rows.sort_by(|a, b| b.minutes.cmp(&a.minutes).then(a.key.cmp(&b.key)));
            let assigned: i64 = rows.iter().map(|r| r.minutes).sum();
            let unassigned = if sch.workday(date) { (sch.max_day_min - assigned).max(0) } else { 0 };
            Day { date: date.format("%Y-%m-%d").to_string(), rows, unassigned }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minutes of 2026-11-23 (a Monday), UTC as local time.
    fn at(h: i64, m: i64) -> i64 {
        chrono::NaiveDate::from_ymd_opt(2026, 11, 23).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() / 60 + h * 60 + m
    }
    fn utc(t: i64) -> NaiveDateTime {
        chrono::DateTime::from_timestamp(t, 0).unwrap().naive_utc()
    }
    fn sess(cwd: &str, minutes: Vec<i64>) -> Session {
        Session { id: cwd.into(), cwd: cwd.into(), branch: "main".into(), title: format!("titolo {cwd}"), prompt: String::new(), minutes }
    }

    /// The sessions of this machine in the last 7 days: `cargo test -- --ignored worklog::compute::tests::real_week --nocapture`.
    #[test]
    #[ignore]
    fn real_week() {
        use chrono::TimeZone;
        let until = chrono::Utc::now().timestamp();
        let root = dirs::home_dir().unwrap().join(".claude/projects");
        let ss = crate::worklog::collect::local_in(&root, until - 7 * 86400, until);
        let src: Vec<Sourced> = ss.iter().map(|s| Sourced { source: "qui", session: s }).collect();
        for d in days(&src, &Schedule::default(), |t| chrono::Local.timestamp_opt(t, 0).unwrap().naive_local()) {
            println!("{} non attribuite {}", d.date, d.unassigned);
            for r in d.rows {
                println!("  {:>4} min (misurati {:>4}) {}–{} {} [{}] {:?}", r.minutes, r.measured, r.from, r.to, r.cwd, r.branch, r.titles);
            }
        }
    }

    #[test]
    fn rounding_keeps_the_total() {
        assert_eq!(round_parts(&[50.0, 40.0, 30.0], 15, 120), vec![45, 45, 30]);
        assert_eq!(round_parts(&[50.0, 50.0, 20.0], 15, 120), vec![60, 45, 15], "ties: the first");
        assert_eq!(round_parts(&[7.0], 15, 0), vec![0]);
        assert_eq!(round_parts(&[], 15, 0), Vec::<i64>::new());
    }

    #[test]
    fn gaps_tail_and_hours() {
        // 09:00, every 10 minutes until 10:00 (one block), then 11:00 alone (tail 5), and 13:10 at lunch.
        let mut m: Vec<i64> = (0..=6).map(|i| at(9, i * 10)).collect();
        m.push(at(11, 0));
        m.push(at(13, 10));
        let s = sess("/p/a", m);
        let d = days(&[Sourced { source: "initech", session: &s }], &Schedule::default(), utc);
        assert_eq!(d.len(), 1);
        let r = &d[0].rows[0];
        assert_eq!((r.measured, r.minutes, r.from.as_str(), r.to.as_str()), (70, 75, "09:00", "11:05"));
        assert_eq!(d[0].unassigned, 480 - 75);
        assert_eq!(r.titles, vec!["titolo /p/a".to_string()]);
    }

    #[test]
    fn parallel_work_is_split() {
        // Two projects active together 09:00–10:00: one hour in all, half each.
        let a = sess("/p/a", (0..=12).map(|i| at(9, i * 5)).collect());
        let b = sess("/p/b", (0..=12).map(|i| at(9, i * 5)).collect());
        let d = days(&[Sourced { source: "initech", session: &a }, Sourced { source: "mac", session: &b }], &Schedule { tail_min: 0, ..Default::default() }, utc);
        let mins: Vec<i64> = d[0].rows.iter().map(|r| r.minutes).collect();
        assert_eq!(mins, vec![30, 30]);
        // Another session of /p/a on Tuesday: its title is not on Monday's row.
        let mut c = sess("/p/a", vec![at(9, 0) + 1440]);
        c.title = "martedì".into();
        let d = days(&[Sourced { source: "initech", session: &a }, Sourced { source: "initech", session: &c }], &Schedule::default(), utc);
        assert_eq!(d[0].rows[0].titles, vec!["titolo /p/a".to_string()]);
        assert_eq!(d[1].rows[0].titles, vec!["martedì".to_string()]);
        assert_eq!(d[0].unassigned, 420);
    }

    #[test]
    fn cap_and_weekend() {
        // 08:00–20:00 every 10 minutes: only the 8 working hours count, capped at 6h here.
        let a = sess("/p/a", (0..=72).map(|i| at(8, i * 10)).collect());
        let d = days(&[Sourced { source: "initech", session: &a }], &Schedule { max_day_min: 360, ..Default::default() }, utc);
        assert_eq!((d[0].rows[0].measured, d[0].rows[0].minutes, d[0].unassigned), (480, 360, 0));
        // Saturday: outside the working days, nothing.
        let sat = sess("/p/a", vec![at(9, 0) + 5 * 1440]);
        assert!(days(&[Sourced { source: "initech", session: &sat }], &Schedule::default(), utc).is_empty());
        assert!(Schedule { slots: vec![("10:00".into(), "09:00".into())], ..Default::default() }.check().is_err());
    }
}
