//! The user manual (docs/manuale) inside the app, for the Assistente's `manual_search` and
//! `manual_read`: same sections and search as the Guida (src/features/help/manual.ts).

/// Every chapter, by file name (a test checks that none is missing).
pub const CHAPTERS: &[(&str, &str)] = &[
    ("01-introduzione.md", include_str!("../../../docs/manuale/01-introduzione.md")),
    ("015-installazione.md", include_str!("../../../docs/manuale/015-installazione.md")),
    ("02-connessioni.md", include_str!("../../../docs/manuale/02-connessioni.md")),
    ("021-team.md", include_str!("../../../docs/manuale/021-team.md")),
    ("03-dati.md", include_str!("../../../docs/manuale/03-dati.md")),
    ("04-query.md", include_str!("../../../docs/manuale/04-query.md")),
    ("05-struttura.md", include_str!("../../../docs/manuale/05-struttura.md")),
    ("06-cerca.md", include_str!("../../../docs/manuale/06-cerca.md")),
    ("07-utenti.md", include_str!("../../../docs/manuale/07-utenti.md")),
    ("08-backup-e-trasferimenti.md", include_str!("../../../docs/manuale/08-backup-e-trasferimenti.md")),
    ("09-server-e-code.md", include_str!("../../../docs/manuale/09-server-e-code.md")),
    ("091-file.md", include_str!("../../../docs/manuale/091-file.md")),
    ("092-terminale.md", include_str!("../../../docs/manuale/092-terminale.md")),
    ("0925-procedure.md", include_str!("../../../docs/manuale/0925-procedure.md")),
    ("093-questo-mac.md", include_str!("../../../docs/manuale/093-questo-mac.md")),
    ("0935-pagine-web.md", include_str!("../../../docs/manuale/0935-pagine-web.md")),
    ("0936-password.md", include_str!("../../../docs/manuale/0936-password.md")),
    ("0937-note.md", include_str!("../../../docs/manuale/0937-note.md")),
    ("09371-prompt.md", include_str!("../../../docs/manuale/09371-prompt.md")),
    ("09375-notizie.md", include_str!("../../../docs/manuale/09375-notizie.md")),
    ("09376-multitasking.md", include_str!("../../../docs/manuale/09376-multitasking.md")),
    ("0938-servizi-mcp.md", include_str!("../../../docs/manuale/0938-servizi-mcp.md")),
    ("0939-ore-lavorate.md", include_str!("../../../docs/manuale/0939-ore-lavorate.md")),
    ("094-api.md", include_str!("../../../docs/manuale/094-api.md")),
    ("095-docker.md", include_str!("../../../docs/manuale/095-docker.md")),
    ("0955-tunnel.md", include_str!("../../../docs/manuale/0955-tunnel.md")),
    ("0956-desktop-remoto.md", include_str!("../../../docs/manuale/0956-desktop-remoto.md")),
    ("0957-seriale.md", include_str!("../../../docs/manuale/0957-seriale.md")),
    ("096-spazio-disco.md", include_str!("../../../docs/manuale/096-spazio-disco.md")),
    ("097-cpu-memoria.md", include_str!("../../../docs/manuale/097-cpu-memoria.md")),
    ("098-sistema-e-servizi.md", include_str!("../../../docs/manuale/098-sistema-e-servizi.md")),
    ("099-git.md", include_str!("../../../docs/manuale/099-git.md")),
    ("10-redis.md", include_str!("../../../docs/manuale/10-redis.md")),
    ("101-mqtt.md", include_str!("../../../docs/manuale/101-mqtt.md")),
    ("102-influxdb.md", include_str!("../../../docs/manuale/102-influxdb.md")),
    ("1021-node-red.md", include_str!("../../../docs/manuale/1021-node-red.md")),
    ("103-agenti.md", include_str!("../../../docs/manuale/103-agenti.md")),
    ("104-assistente.md", include_str!("../../../docs/manuale/104-assistente.md")),
    ("11-multi-cliente.md", include_str!("../../../docs/manuale/11-multi-cliente.md")),
    ("12-sicurezza.md", include_str!("../../../docs/manuale/12-sicurezza.md")),
    ("13-problemi.md", include_str!("../../../docs/manuale/13-problemi.md")),
    ("14-impostazioni.md", include_str!("../../../docs/manuale/14-impostazioni.md")),
];

pub struct Section {
    pub chapter: String,
    pub chapter_title: String,
    /// Anchor of the section ("" for the chapter's opening text).
    pub id: String,
    pub title: String,
    /// Markdown as written.
    pub body: String,
}

/// Chapter id: the file name without number and extension (`099-git.md` → `git`).
pub fn chapter_id(file: &str) -> String {
    let f = file.trim_end_matches(".md");
    match f.split_once('-') {
        Some((n, rest)) if n.chars().all(|c| c.is_ascii_digit()) => rest.to_string(),
        _ => f.to_string(),
    }
}

/// Lowercase, accents removed (the Italian ones and a few more).
pub fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            c => c,
        })
        .collect()
}

/// The anchor of a heading, as the Guida builds it.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in fold(s).chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

pub fn sections() -> Vec<Section> {
    let mut out = vec![];
    for (file, src) in CHAPTERS {
        let chapter = chapter_id(file);
        let chapter_title = src.lines().find_map(|l| l.strip_prefix("# ")).unwrap_or(&chapter).trim().to_string();
        let mut cur = Section { chapter: chapter.clone(), chapter_title: chapter_title.clone(), id: String::new(), title: chapter_title.clone(), body: String::new() };
        let mut code = false;
        for line in src.lines() {
            if line.starts_with("```") {
                code = !code;
            }
            if let Some(h) = line.strip_prefix("## ").filter(|_| !code) {
                out.push(std::mem::replace(&mut cur, Section { chapter: chapter.clone(), chapter_title: chapter_title.clone(), id: slug(h), title: h.trim().to_string(), body: String::new() }));
            } else if !line.starts_with("# ") {
                cur.body.push_str(line);
                cur.body.push('\n');
            }
        }
        out.push(cur);
    }
    out
}

/// Sections with the most words of `q` (at least half of them), best first: (chapter, id, title, snippet).
pub fn search(q: &str, max: usize) -> Vec<(String, String, String, String)> {
    let words: Vec<String> = fold(q).split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2).map(String::from).collect();
    if words.is_empty() {
        return vec![];
    }
    let need = words.len().div_ceil(2);
    let mut hits: Vec<(usize, bool, Section)> = sections()
        .into_iter()
        .filter_map(|s| {
            let hay = fold(&format!("{} {}", s.title, s.body));
            let n = words.iter().filter(|w| hay.contains(w.as_str())).count();
            let in_title = words.iter().any(|w| fold(&s.title).contains(w.as_str()));
            (n >= need).then_some((n, in_title, s))
        })
        .collect();
    hits.sort_by_key(|h| std::cmp::Reverse((h.0, h.1)));
    hits.into_iter()
        .take(max)
        .map(|(_, _, s)| {
            let text: String = s.body.split_whitespace().collect::<Vec<_>>().join(" ");
            let folded = fold(&text);
            let at = words.iter().filter_map(|w| folded.find(w.as_str())).min().unwrap_or(0);
            // Byte offsets of `folded` match `text` only for ASCII: snap to a char boundary.
            let mut start = at.saturating_sub(80).min(text.len());
            while !text.is_char_boundary(start) {
                start -= 1;
            }
            let snippet: String = text[start..].chars().take(260).collect();
            (s.chapter, s.id, s.title, format!("{}{snippet}…", if start > 0 { "…" } else { "" }))
        })
        .collect()
}

/// A chapter (by id or file name), or one of its sections: the Markdown, at most `max` bytes.
pub fn read(chapter: &str, section: Option<&str>, max: usize) -> Option<String> {
    let want = chapter_id(chapter.trim_start_matches("docs/manuale/"));
    let all: Vec<Section> = sections().into_iter().filter(|s| s.chapter == want).collect();
    if all.is_empty() {
        return None;
    }
    let text = match section.map(str::trim).filter(|s| !s.is_empty()) {
        Some(sec) => {
            let id = slug(sec.trim_start_matches('#'));
            let s = all.iter().find(|s| s.id == id || fold(&s.title) == fold(sec))?;
            format!("## {}\n{}", s.title, s.body)
        }
        None => all.iter().map(|s| if s.id.is_empty() { format!("# {}\n{}", s.title, s.body) } else { format!("## {}\n{}", s.title, s.body) }).collect::<Vec<_>>().join("\n"),
    };
    let (t, _) = crate::ai::cap(&text, max);
    Some(t)
}

/// The chapters: id and title.
pub fn index() -> Vec<(String, String)> {
    sections().into_iter().filter(|s| s.id.is_empty()).map(|s| (s.chapter, s.title)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_chapter_is_included() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/manuale");
        let mut on_disk: Vec<String> = std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|f| f.ends_with(".md")).collect();
        on_disk.sort();
        let listed: Vec<String> = CHAPTERS.iter().map(|(f, _)| f.to_string()).collect();
        assert_eq!(listed, on_disk, "add the new chapter to mcp/manual.rs");
    }

    #[test]
    fn search_and_read() {
        assert_eq!(slug("Più terminali, due alla volta"), "piu-terminali-due-alla-volta");
        assert_eq!(chapter_id("099-git.md"), "git");
        let hits = search("vista per cartelle delle changes", 5);
        assert!(hits.iter().any(|h| h.0 == "git" && h.1 == "changes"), "{hits:?}");
        let s = read("git", Some("Changes"), 100_000).unwrap();
        assert!(s.starts_with("## Changes\n") && s.contains("Elenco o cartelle"));
        assert!(read("099-git.md", None, 100_000).unwrap().starts_with("# Git\n"));
        assert!(read("nessuno", None, 1000).is_none());
        assert!(index().iter().any(|(id, t)| id == "assistente" && t == "Assistente"));
        assert!(search("xyzzy plugh", 5).is_empty());
    }
}
