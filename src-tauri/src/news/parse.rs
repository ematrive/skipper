//! RSS 2.0, RSS 1.0 (RDF) and Atom to a list of news: title, link, plain-text abstract, date.
//! Feeds in the wild are loose (HTML in titles, leading blanks, unknown entities, dates in
//! Italian): what can be read is kept, a page that is not a feed is an error.
use std::sync::LazyLock;

use anyhow::{bail, Result};
use regex::Regex;
use chrono::{DateTime, NaiveDateTime, Utc};
use quick_xml::events::{BytesStart, Event};

/// Characters of an abstract.
pub const SUMMARY_CHARS: usize = 300;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ParsedItem {
    pub title: String,
    pub link: String,
    pub summary: String,
    pub published: Option<DateTime<Utc>>,
    /// The outlet named by the item (Google News: `<source>`).
    pub source: Option<String>,
}

#[derive(Debug, Default)]
pub struct ParsedFeed {
    pub title: String,
    pub items: Vec<ParsedItem>,
}

#[derive(Default)]
struct Raw {
    title: String,
    link: String,
    alt_link: String,
    guid: String,
    description: String,
    content: String,
    date: String,
    source: String,
}

fn attr(e: &BytesStart, name: &str) -> Option<String> {
    #[allow(deprecated)]
    e.attributes().flatten().find(|a| a.key.local_name().as_ref() == name).and_then(|a| a.unescape_value().ok().map(|v| v.into_owned()))
}

/// The field of an item a child element fills (by local name).
fn field_of(name: &str) -> Option<&'static str> {
    Some(match name {
        "title" => "title",
        "link" => "link",
        "guid" | "id" => "guid",
        "description" | "summary" => "description",
        "encoded" | "content" => "content",
        "pubDate" | "published" | "date" | "updated" | "issued" => "date",
        "source" => "source",
        _ => return None,
    })
}

pub fn parse(xml: &str) -> Result<ParsedFeed> {
    let xml = xml.trim_start();
    let mut r = quick_xml::Reader::from_str(xml);
    r.config_mut().check_end_names = false;
    let mut out = ParsedFeed::default();
    let mut root: Option<String> = None;
    let mut depth = 0usize;
    // The item being read and its depth; the field being read and its depth.
    let mut cur: Option<(Raw, usize)> = None;
    let mut field: Option<(&'static str, usize)> = None;
    let mut text = String::new();
    let mut feed_title: Option<usize> = None;
    let mut broken = None;
    loop {
        let ev = match r.read_event() {
            Ok(e) => e,
            Err(e) => {
                broken = Some(e.to_string());
                break;
            }
        };
        match ev {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let empty = matches!(ev, Event::Empty(_));
                let name = e.local_name().as_ref().to_string();
                if root.is_none() {
                    if !matches!(name.as_str(), "rss" | "feed" | "RDF") {
                        bail!("non è un feed RSS o Atom (la pagina inizia con <{name}>)");
                    }
                    root = Some(name.clone());
                }
                if !empty {
                    depth += 1;
                }
                if cur.is_none() {
                    if name == "item" || name == "entry" {
                        if !empty {
                            cur = Some((Raw::default(), depth));
                        }
                    } else if name == "title" && out.title.is_empty() && feed_title.is_none() && !empty {
                        feed_title = Some(depth);
                        text.clear();
                    }
                } else if field.is_none() {
                    let (raw, d) = cur.as_mut().unwrap();
                    let d = *d;
                    if (!empty && depth == d + 1) || (empty && depth == d) {
                        if name == "link" {
                            // Atom: <link rel="alternate" href="…"/>; the first one without rel, or the alternate.
                            if let Some(href) = attr(e, "href") {
                                match attr(e, "rel").as_deref() {
                                    None | Some("alternate") if raw.link.is_empty() => raw.link = href,
                                    Some("related") | Some("via") if raw.alt_link.is_empty() => raw.alt_link = href,
                                    _ => {}
                                }
                            }
                        }
                        // The outlet only from the RSS <source> (Google News): `dc:source` is a citation
                        // (Nature: «Nature, Published online: …; | doi:…»), the Atom one a whole feed.
                        let prefixed = e.name().as_ref() != e.local_name().as_ref();
                        let outlet_ok = name != "source" || (!prefixed && root.as_deref() == Some("rss"));
                        if !empty && outlet_ok {
                            if let Some(f) = field_of(&name) {
                                field = Some((f, depth));
                                text.clear();
                            }
                        }
                    }
                }
            }
            Event::Text(t) => {
                if field.is_some() || feed_title.is_some() {
                    text.push_str(&t.xml10_content());
                }
            }
            Event::CData(c) => {
                if field.is_some() || feed_title.is_some() {
                    text.push_str(&c.into_inner());
                }
            }
            Event::GeneralRef(g) => {
                if field.is_some() || feed_title.is_some() {
                    match g.resolve_char_ref() {
                        Ok(Some(c)) => text.push(c),
                        _ => {
                            let n = g.xml10_content();
                            match n.as_ref() {
                                "amp" => text.push('&'),
                                "lt" => text.push('<'),
                                "gt" => text.push('>'),
                                "quot" => text.push('"'),
                                "apos" => text.push('\''),
                                // An HTML entity in a feed (&nbsp; &egrave;…): left for the HTML cleaning.
                                other => text.push_str(&format!("&{other};")),
                            }
                        }
                    }
                }
            }
            Event::End(_) => {
                if feed_title == Some(depth) {
                    out.title = plain(&text);
                    feed_title = None;
                }
                if let Some((f, d)) = field {
                    if d == depth {
                        if let Some((raw, _)) = cur.as_mut() {
                            let t = std::mem::take(&mut text);
                            let slot = match f {
                                "title" => &mut raw.title,
                                "link" => &mut raw.link,
                                "guid" => &mut raw.guid,
                                "description" => &mut raw.description,
                                "content" => &mut raw.content,
                                "date" => &mut raw.date,
                                _ => &mut raw.source,
                            };
                            if slot.trim().is_empty() {
                                *slot = t;
                            }
                        }
                        field = None;
                    }
                }
                if let Some((_, d)) = &cur {
                    if *d == depth {
                        let (raw, _) = cur.take().unwrap();
                        if let Some(item) = finish(raw) {
                            out.items.push(item);
                        }
                    }
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if root.is_none() {
        bail!("non è un feed RSS o Atom{}", broken.map(|e| format!(": {e}")).unwrap_or_default());
    }
    if out.items.is_empty() {
        if let Some(e) = broken {
            bail!("il feed non è leggibile: {e}");
        }
    }
    Ok(out)
}

static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<(script|style)\b.*?</(script|style)\s*>|<[^>]*>").unwrap());
static ENTITY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&(#[xX][0-9a-fA-F]{1,6}|#[0-9]{1,7}|[a-zA-Z]{2,8});").unwrap());

/// HTML entities to text (the common ones of Italian and English feeds); unknown ones stay.
pub fn unescape(s: &str) -> String {
    ENTITY
        .replace_all(s, |c: &regex::Captures| {
            let e = &c[1];
            let ch = if let Some(h) = e.strip_prefix("#x").or_else(|| e.strip_prefix("#X")) {
                u32::from_str_radix(h, 16).ok().and_then(char::from_u32)
            } else if let Some(d) = e.strip_prefix('#') {
                d.parse().ok().and_then(char::from_u32)
            } else {
                Some(match e {
                    "nbsp" | "ensp" | "emsp" | "thinsp" => ' ',
                    "amp" => '&',
                    "lt" => '<',
                    "gt" => '>',
                    "quot" => '"',
                    "apos" => '\'',
                    "rsquo" | "lsquo" | "prime" => '\'',
                    "ldquo" | "rdquo" | "bdquo" => '"',
                    "laquo" => '«',
                    "raquo" => '»',
                    "hellip" => '…',
                    "ndash" => '–',
                    "mdash" => '—',
                    "euro" => '€',
                    "pound" => '£',
                    "copy" => '©',
                    "reg" => '®',
                    "trade" => '™',
                    "deg" => '°',
                    "middot" => '·',
                    "bull" => '•',
                    "agrave" => 'à',
                    "aacute" => 'á',
                    "egrave" => 'è',
                    "eacute" => 'é',
                    "igrave" => 'ì',
                    "iacute" => 'í',
                    "ograve" => 'ò',
                    "oacute" => 'ó',
                    "ugrave" => 'ù',
                    "uacute" => 'ú',
                    "Agrave" => 'À',
                    "Egrave" => 'È',
                    "Eacute" => 'É',
                    "ccedil" => 'ç',
                    "ntilde" => 'ñ',
                    "uuml" => 'ü',
                    "ouml" => 'ö',
                    "auml" => 'ä',
                    "szlig" => 'ß',
                    _ => return c[0].to_string(),
                })
            };
            ch.map(String::from).unwrap_or_else(|| c[0].to_string())
        })
        .into_owned()
}

/// One line of plain text from HTML or text.
pub fn plain(s: &str) -> String {
    let no_tags = TAG.replace_all(s, " ");
    unescape(&no_tags).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most `n` characters, cut at a word and ended with «…».
pub fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let cut: String = s.chars().take(n).collect();
    let cut = match cut.rfind(' ') {
        Some(i) if i > n / 2 => cut[..i].to_string(),
        _ => cut,
    };
    format!("{}…", cut.trim_end_matches([',', ';', ':', '.', ' ']))
}

/// A name of an outlet, not a citation or an address: short, without «doi:» or links.
pub fn outlet(s: &str) -> Option<String> {
    let s = s.trim();
    let low = s.to_lowercase();
    (!s.is_empty() && s.chars().count() <= OUTLET_MAX && !low.contains("doi:") && !low.contains("http")).then(|| s.to_string())
}
pub const OUTLET_MAX: usize = 60;

fn finish(raw: Raw) -> Option<ParsedItem> {
    let mut title = plain(&raw.title);
    let link = [raw.link.trim(), raw.alt_link.trim(), raw.guid.trim()].into_iter().find(|l| l.starts_with("http://") || l.starts_with("https://"))?.to_string();
    let source = outlet(&plain(&raw.source));
    // Google News: «Titolo - Testata».
    if let Some(src) = &source {
        if let Some(t) = title.strip_suffix(&format!(" - {src}")) {
            title = t.trim().to_string();
        }
    }
    if title.is_empty() {
        return None;
    }
    let body = if raw.description.trim().is_empty() { &raw.content } else { &raw.description };
    let summary = tidy_summary(&plain(body), &title);
    Some(ParsedItem { title, link, summary: clip(&summary, SUMMARY_CHARS), published: parse_date(&raw.date), source })
}

static IT_MONTH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(gen|feb|mar|apr|mag|giu|lug|ago|set|ott|nov|dic)[a-z]*\b").unwrap());
/// What blogs and aggregators append to every abstract («The post … appeared first on …»).
static TRAILER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*(\bThe post\b.*\bappeared first on\b.*|\bL['’]articolo\b.*\bproviene da\b.*|\bLink all['’]articolo originale:.*|\[(…|\.\.\.)\]\s*$|…\s*(continua|leggi tutto|read more)\b.*|\b(Continua a leggere|Read more|Leggi tutto)\b.*)$").unwrap());

/// The abstract without the aggregators' trailers, empty when it says nothing more than the title.
fn tidy_summary(s: &str, title: &str) -> String {
    let mut s = TRAILER.replace(s, "").trim().to_string();
    // «… Leggi <titolo>»: the link back to the article.
    let head: String = title.chars().take(20).collect();
    if let Some(i) = s.rfind(&format!("Leggi {head}")) {
        s.truncate(i);
        s = s.trim().to_string();
    }
    // Hacker News and Lobsters: links and points, not an abstract.
    if s.starts_with("Article URL:") || s.split_whitespace().count() < 3 {
        return String::new();
    }
    // Only the title again (Google News, some blogs).
    if s.starts_with(title) && s.chars().count() < title.chars().count() + 60 {
        return String::new();
    }
    s
}

const IT_MONTHS: [(&str, &str); 12] = [("gen", "Jan"), ("feb", "Feb"), ("mar", "Mar"), ("apr", "Apr"), ("mag", "May"), ("giu", "Jun"), ("lug", "Jul"), ("ago", "Aug"), ("set", "Sep"), ("ott", "Oct"), ("nov", "Nov"), ("dic", "Dec")];

/// RFC 2822 (also with an Italian day or month), RFC 3339 and a few loose forms; UTC.
pub fn parse_date(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d.with_timezone(&Utc));
    }
    // RFC 2822 without the day name (it may be in Italian), months in Italian to English.
    let no_day = match s.find(',') {
        Some(i) if i <= 10 => s[i + 1..].trim(),
        _ => s,
    };
    let en = match IT_MONTH.captures(no_day) {
        Some(c) => {
            let m = c[1].to_lowercase();
            let e = IT_MONTHS.iter().find(|(it, _)| m.starts_with(it)).map(|(_, e)| *e).unwrap_or("");
            IT_MONTH.replace(no_day, e).into_owned()
        }
        None => no_day.to_string(),
    };
    let en = en.replace(" UT", " +0000").replace(" Z", " +0000");
    if let Ok(d) = DateTime::parse_from_rfc2822(&en) {
        return Some(d.with_timezone(&Utc));
    }
    for f in ["%d %b %Y %H:%M:%S %z", "%d %b %Y %H:%M %z", "%Y-%m-%dT%H:%M:%S%z", "%Y-%m-%d %H:%M:%S %z"] {
        if let Ok(d) = DateTime::parse_from_str(&en, f) {
            return Some(d.with_timezone(&Utc));
        }
    }
    for f in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S", "%d %b %Y %H:%M:%S"] {
        if let Ok(d) = NaiveDateTime::parse_from_str(en.trim_end_matches(" GMT"), f) {
            return Some(d.and_utc());
        }
    }
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)).map(|d| d.and_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rss2_with_cdata_entities_and_html() {
        let xml = r#"
<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/" xmlns:dc="http://purl.org/dc/elements/1.1/">
<channel><title>Il Sole 24 Ore &amp; co</title><link>https://www.ilsole24ore.com</link>
<item>
  <title><![CDATA[Borsa, Milano chiude in rialzo: <b>bene</b> le banche]]></title>
  <link>https://www.ilsole24ore.com/art/borsa-milano?utm_source=rss&amp;id=1</link>
  <description><![CDATA[<p>Il Ftse Mib guadagna l&#39;1,2%&nbsp;con Unicredit e Intesa. Perch&egrave; conta.</p><img src="x.jpg"/>]]></description>
  <pubDate>Thu, 03 Dec 2026 17:45:00 +0100</pubDate>
  <category>Finanza</category>
</item>
<item>
  <title>Senza link</title>
</item>
<item>
  <title>Con guid</title>
  <guid isPermaLink="true">https://example.com/a</guid>
  <dc:date>2026-12-03T10:00:00Z</dc:date>
  <content:encoded><![CDATA[<p>Testo lungo dal content.</p>]]></content:encoded>
</item>
</channel></rss>"#;
        let f = parse(xml).unwrap();
        assert_eq!(f.title, "Il Sole 24 Ore & co");
        assert_eq!(f.items.len(), 2, "{:?}", f.items);
        let a = &f.items[0];
        assert_eq!(a.title, "Borsa, Milano chiude in rialzo: bene le banche");
        assert_eq!(a.link, "https://www.ilsole24ore.com/art/borsa-milano?utm_source=rss&id=1");
        assert_eq!(a.summary, "Il Ftse Mib guadagna l'1,2% con Unicredit e Intesa. Perchè conta.");
        assert_eq!(a.published.unwrap().to_rfc3339(), "2026-12-03T16:45:00+00:00");
        let b = &f.items[1];
        assert_eq!((b.link.as_str(), b.summary.as_str()), ("https://example.com/a", "Testo lungo dal content."));
        assert_eq!(b.published.unwrap().to_rfc3339(), "2026-12-03T10:00:00+00:00");
    }

    #[test]
    fn atom_links_and_html_titles() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom"><title type="text">Simon Willison</title>
<entry><title type="html">Claude &amp;lt;3 Rust</title>
<link rel="self" href="https://x.test/self"/><link href="https://simonwillison.net/2026/Dec/3/claude/" rel="alternate"/>
<id>tag:simonwillison.net,2026:1</id><updated>2026-12-03T08:00:00+00:00</updated>
<summary type="html">&lt;p&gt;A short note.&lt;/p&gt;</summary></entry>
<entry><title>Contenuto xhtml</title><link href="https://x.test/2"/><published>2026-12-02T08:00:00Z</published>
<content type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml"><p>Uno <b>due</b> tre</p></div></content></entry>
</feed>"#;
        let f = parse(xml).unwrap();
        assert_eq!(f.title, "Simon Willison");
        assert_eq!(f.items[0].title, "Claude <3 Rust");
        assert_eq!(f.items[0].link, "https://simonwillison.net/2026/Dec/3/claude/");
        assert_eq!(f.items[0].summary, "A short note.");
        assert_eq!(f.items[1].summary, "Uno due tre");
    }

    #[test]
    fn dc_source_is_not_the_outlet() {
        let xml = r#"<?xml version="1.0"?><rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/"><channel><title>Nature</title>
<item><title>A new enzyme</title><link>https://www.nature.com/articles/x</link><dc:source>Nature, Published online: 2026-12-01; | doi:10.1038/d41586-026-03514-0</dc:source><dc:date>2026-12-01</dc:date></item></channel></rss>"#;
        let f = parse(xml).unwrap();
        assert_eq!(f.items[0].source, None, "the feed's name is used");
        assert_eq!(outlet("Nature, Published online: 2026-12-01; | doi:10.1038/x"), None);
        assert_eq!(outlet(&"x".repeat(OUTLET_MAX + 1)), None);
        assert_eq!(outlet(" Il Sole 24 ORE ").as_deref(), Some("Il Sole 24 ORE"));
    }

    #[test]
    fn google_news_source_and_repeated_title() {
        let xml = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><rss version="2.0"><channel><title>"Piazza Affari" - Google News</title>
<item><title>Chiusura mista in Europa, più arretrata Piazza Affari - Borsa Italiana</title><link>https://news.google.com/rss/articles/CBMi1?oc=5</link>
<pubDate>Thu, 03 Dec 2026 16:59:00 GMT</pubDate><description>&lt;a href="https://news.google.com/rss/articles/CBMi1?oc=5"&gt;Chiusura mista in Europa, più arretrata Piazza Affari&lt;/a&gt;&amp;nbsp;&amp;nbsp;&lt;font color="#6f6f6f"&gt;Borsa Italiana&lt;/font&gt;</description>
<source url="https://www.borsaitaliana.it">Borsa Italiana</source></item></channel></rss>"##;
        let f = parse(xml).unwrap();
        let i = &f.items[0];
        assert_eq!(i.title, "Chiusura mista in Europa, più arretrata Piazza Affari");
        assert_eq!(i.source.as_deref(), Some("Borsa Italiana"));
        assert_eq!(i.summary, "", "the abstract only repeats the title");
    }

    #[test]
    fn rdf_and_leading_blanks() {
        let xml = "\n\n  <?xml version=\"1.0\"?><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns=\"http://purl.org/rss/1.0/\"><channel><title>RDF</title></channel><item><title>Uno</title><link>https://a.test/1</link></item></rdf:RDF>";
        let f = parse(xml).unwrap();
        assert_eq!((f.title.as_str(), f.items.len()), ("RDF", 1));
    }

    #[test]
    fn not_a_feed() {
        assert!(parse("<!DOCTYPE html><html><body>Cloudflare</body></html>").unwrap_err().to_string().contains("non è un feed"));
        assert!(parse("Too many requests").unwrap_err().to_string().contains("non è un feed"));
        assert!(parse("").is_err());
    }

    #[test]
    fn broken_feed_keeps_what_was_read() {
        let f = parse("<rss><channel><item><title>A</title><link>https://a.test/</link></item><item><title>B & C</title>").unwrap();
        assert_eq!(f.items.len(), 1);
        assert!(parse("<rss><channel><item><title>B & C</title>").map(|f| f.items.is_empty()).unwrap_or(true));
    }

    #[test]
    fn dates() {
        let iso = |s: &str| parse_date(s).map(|d| d.to_rfc3339());
        assert_eq!(iso("Thu, 03 Dec 2026 17:45:00 GMT").unwrap(), "2026-12-03T17:45:00+00:00");
        assert_eq!(iso("Gio, 03 Dic 2026 17:45:00 +0100").unwrap(), "2026-12-03T16:45:00+00:00");
        assert_eq!(iso("3 dicembre 2026 17:45:00 +0100").unwrap(), "2026-12-03T16:45:00+00:00");
        assert_eq!(iso("2026-12-03T17:45:00.123+01:00").unwrap(), "2026-12-03T16:45:00.123+00:00");
        assert_eq!(iso("2026-12-03 17:45:00").unwrap(), "2026-12-03T17:45:00+00:00");
        assert_eq!(iso("Thu, 3 Dec 2026 17:45 +0000").unwrap(), "2026-12-03T17:45:00+00:00");
        assert_eq!(iso("2026-12-03").unwrap(), "2026-12-03T00:00:00+00:00");
        assert!(parse_date("ieri").is_none());
    }

    #[test]
    fn trailers_go() {
        let t = "Luce e gas con Octopus: fino a 2 anni a prezzo fisso";
        assert_eq!(tidy_summary(&format!("Con Octopus è possibile bloccare il prezzo. Leggi {t} contro i"), t), "Con Octopus è possibile bloccare il prezzo.");
        assert_eq!(tidy_summary("Laravel FFmpeg 9 is a rewrite. The post Laravel FFmpeg 9 appeared first on Laravel News.", "x"), "Laravel FFmpeg 9 is a rewrite.");
        assert_eq!(tidy_summary("iPhone 20 Pro potrebbe tornare al titanio. Link all'articolo originale: Apple potrebbe", "x"), "iPhone 20 Pro potrebbe tornare al titanio.");
        assert_eq!(tidy_summary("Apple has removed 19 fake apps. [...]", "x"), "Apple has removed 19 fake apps.");
        assert_eq!(tidy_summary("Article URL: https://x.test Comments URL: https://news.ycombinator.com/item?id=1 Points: 3", "x"), "");
        assert_eq!(tidy_summary("Comments", "x"), "");
    }

    #[test]
    fn clip_at_a_word() {
        assert_eq!(clip("uno due tre", 50), "uno due tre");
        assert_eq!(clip("uno due tre quattro", 12), "uno due tre…");
    }
}
