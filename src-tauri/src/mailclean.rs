//! A customer's mail cleaned before it fills an investigation: the rules of `google`
//! (`clean_mail_text`, small and repeated images) first, then Claude, who sees the images and
//! says which are useful and where each message's signature starts. Claude never rewrites the
//! customer's text: only whole lines from the signature on are cut.
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};

use crate::error::CmdResult;
use crate::manager::AppState;

const SETTINGS_KEY: &str = "mailclean";
/// Bigger images are not sent to Claude (and kept).
const MAX_SENT_BYTES: usize = 3_500_000;
/// Lines a message keeps at least when its signature is cut.
const MIN_LINES: usize = 2;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MailCleanSettings {
    pub enabled: bool,
    pub model: String,
}

impl Default for MailCleanSettings {
    fn default() -> Self {
        MailCleanSettings { enabled: true, model: "haiku".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanMessage {
    pub from: String,
    pub when: String,
    pub body: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanImage {
    pub name: String,
    pub mime: String,
    pub data_url: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub message: usize,
    #[serde(default)]
    pub inline: bool,
    #[serde(default)]
    pub repeated: bool,
    /// Already left out by the rules: not sent.
    #[serde(default)]
    pub discarded: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Cleaned {
    /// The thread again, signatures cut (None: Claude not asked, keep the text as it is).
    pub text: Option<String>,
    /// For each image, in order: why to leave it out (None: keep it as it was).
    pub discard: Vec<Option<String>>,
    /// Signatures cut.
    pub signatures: usize,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Answer {
    pub firme: Vec<Signature>,
    pub immagini: Vec<Verdict>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Signature {
    pub messaggio: usize,
    pub da_riga: usize,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Verdict {
    pub n: usize,
    pub utile: Option<bool>,
    pub motivo: String,
}

pub fn parse(answer: &str) -> Result<Answer> {
    let start = answer.find('{').ok_or_else(|| anyhow!("risposta senza JSON"))?;
    let end = answer.rfind('}').ok_or_else(|| anyhow!("risposta senza JSON"))?;
    Ok(serde_json::from_str(&answer[start..=end])?)
}

/// What Claude reads: the messages with numbered lines and the list of the images it sees.
pub fn context(subject: &str, messages: &[CleanMessage], sent: &[&CleanImage]) -> String {
    let mut s = format!("Oggetto: {subject}\n");
    for (i, m) in messages.iter().enumerate() {
        s.push_str(&format!("\n=== Messaggio {} · da {} · {}\n", i + 1, m.from, m.when));
        for (n, l) in m.body.lines().enumerate() {
            s.push_str(&format!("{:>3}| {l}\n", n + 1));
        }
    }
    if !sent.is_empty() {
        s.push_str("\nImmagini:\n");
        for (i, im) in sent.iter().enumerate() {
            let px = match (im.width, im.height) {
                (Some(w), Some(h)) => format!("{w}×{h} px"),
                _ => "misura ignota".into(),
            };
            s.push_str(&format!(
                "{}. {} · {px} · messaggio {} · {}{}\n",
                i + 1,
                im.name,
                im.message + 1,
                if im.inline { "nel corpo della mail" } else { "allegata" },
                if im.repeated { " · ripetuta anche nei messaggi successivi (firma, o schermata citata di nuovo)" } else { "" }
            ));
        }
    }
    s
}

/// The thread as `gmail_thread` writes it.
pub fn join(messages: &[CleanMessage]) -> String {
    messages.iter().map(|m| format!("Da: {} · {}\n\n{}", m.from, m.when, m.body)).collect::<Vec<_>>().join("\n\n---\n\n")
}

/// Claude's answer on the messages and the images (`sent[k]` = index of the k-th image sent).
pub fn apply(messages: &[CleanMessage], images: usize, sent: &[usize], a: &Answer) -> Cleaned {
    let mut out: Vec<CleanMessage> = messages.to_vec();
    let mut signatures = 0;
    for f in &a.firme {
        let Some(m) = f.messaggio.checked_sub(1).and_then(|i| out.get_mut(i)) else { continue };
        let lines: Vec<&str> = m.body.lines().collect();
        let cut = f.da_riga.saturating_sub(1);
        // Never the whole report: at least two lines with something in them stay.
        if cut >= lines.len() || lines[..cut].iter().filter(|l| !l.trim().is_empty()).count() < MIN_LINES {
            continue;
        }
        m.body = lines[..cut].join("\n").trim_end().to_string();
        signatures += 1;
    }
    let mut discard = vec![None; images];
    for v in &a.immagini {
        if v.utile == Some(false)
            && let Some(&i) = v.n.checked_sub(1).and_then(|k| sent.get(k))
            && i < images
        {
            discard[i] = Some(if v.motivo.trim().is_empty() { "non utile all'indagine".into() } else { v.motivo.trim().chars().take(60).collect() });
        }
    }
    Cleaned { text: Some(join(&out)), discard, signatures }
}

#[tauri::command]
pub async fn mail_clean_settings(state: tauri::State<'_, AppState>) -> CmdResult<MailCleanSettings> {
    Ok(state.store.get_setting(SETTINGS_KEY).await.ok().flatten().unwrap_or_default())
}

#[tauri::command]
pub async fn mail_clean_save_settings(state: tauri::State<'_, AppState>, settings: MailCleanSettings) -> CmdResult<()> {
    state.store.set_setting(SETTINGS_KEY, Some(&settings)).await?;
    Ok(())
}

/// Cleans a thread from Gmail: off in the settings, nothing to do.
#[tauri::command]
pub async fn mail_clean(state: tauri::State<'_, AppState>, subject: String, messages: Vec<CleanMessage>, images: Vec<CleanImage>) -> CmdResult<Cleaned> {
    let s: MailCleanSettings = state.store.get_setting(SETTINGS_KEY).await.ok().flatten().unwrap_or_default();
    if !s.enabled {
        return Ok(Cleaned { discard: vec![None; images.len()], ..Default::default() });
    }
    let mut sent_idx = vec![];
    let mut payload = vec![];
    for (i, im) in images.iter().enumerate() {
        let b64 = im.data_url.split_once("base64,").map(|(_, d)| d).unwrap_or("");
        if im.discarded.is_some() || b64.is_empty() || b64.len() * 3 / 4 > MAX_SENT_BYTES || !matches!(im.mime.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp") {
            continue;
        }
        sent_idx.push(i);
        payload.push((im.mime.clone(), b64.to_string()));
    }
    let sent: Vec<&CleanImage> = sent_idx.iter().map(|&i| &images[i]).collect();
    let req = crate::ai::AiRequest { task: crate::ai::AiTask::MailClean, context: context(&subject, &messages, &sent), question: None, model: s.model.clone(), mask: true, truncated: false };
    let answer = if payload.is_empty() { crate::ai::ask_text(req).await? } else { crate::ai::ask_text_with_images(req, &payload).await? };
    Ok(apply(&messages, images.len(), &sent_idx, &parse(&answer)?))
}
