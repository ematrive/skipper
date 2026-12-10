//! The cleaning of a customer's mail before an investigation (rules and Claude's answer).
use connector_lib::google::{clean_mail_text, image_size, small_image};
use connector_lib::mailclean::{apply, context, parse, CleanImage, CleanMessage};

#[test]
fn notices_and_noise_go_the_report_stays() {
    let mail = "Buongiorno,\nil lavoro 58796 della M12 non è in export_jobs.\nVedi https://track.example.com/ls/click?upn=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n[cid:image001.png@01DA1234.5678]\n\nInviato da iPhone\n\nQuesto messaggio e gli eventuali allegati sono riservati ai destinatari indicati. Ai sensi del D.Lgs. 196/2003 e del Regolamento (UE) 2016/679 (GDPR)…\n\nThis e-mail is intended only for the addressee and may contain privileged information.\n\nPrima di stampare questa e-mail pensa all'ambiente.";
    let out = clean_mail_text(mail);
    assert!(out.contains("il lavoro 58796 della M12"), "{out}");
    assert!(out.contains("https://track.example.com/…"), "{out}");
    for gone in ["cid:", "iPhone", "196/2003", "privileged", "stampare"] {
        assert!(!out.contains(gone), "{gone} in {out}");
    }
    // A customer who writes about privacy in their report keeps it.
    let report = "La pagina privacy dell'app non salva il consenso GDPR del dipendente: quando premo Salva ricompare vuota, e lo stesso succede nella scheda anagrafica, nella scheda badge e nella pagina dei turni. Vi allego le schermate di ieri e di oggi, con l'orario esatto e l'utente con cui ho provato. ".repeat(4);
    assert_eq!(clean_mail_text(&report), report.trim_end());
    // Short sentences of a report with one word of a notice stay.
    for line in ["Prima di stampare l'etichetta compare l'errore", "Nell'area riservata compare il messaggio di errore", "Abbiamo chiesto di non stampare le etichette doppie", "Non salva il consenso GDPR del dipendente", "Il link della pagina è https://app.vega.example/ordini/58796/modifica?tab=righe&filtro=aperti&pagina=3&ordina=data_desc&riga=12"] {
        assert_eq!(clean_mail_text(&format!("Buongiorno,\n\n{line}\n\nGrazie")), format!("Buongiorno,\n\n{line}\n\nGrazie"));
    }
}

#[test]
fn sizes_of_images() {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend(1200u32.to_be_bytes());
    png.extend(800u32.to_be_bytes());
    assert_eq!(image_size(&png), Some((1200, 800)));
    let gif = [b"GIF89a".as_slice(), &120u16.to_le_bytes(), &40u16.to_le_bytes()].concat();
    assert_eq!(image_size(&gif), Some((120, 40)));
    // JPEG: SOI, an APP0 segment, then SOF0 with height 600 and width 900.
    let jpg = [&[0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0][..], &[0xff, 0xc0, 0, 11, 8], &600u16.to_be_bytes(), &900u16.to_be_bytes(), &[3, 0, 0]].concat();
    assert_eq!(image_size(&jpg), Some((900, 600)));
    assert!(small_image(120, 40).is_some());
    assert!(small_image(400, 80).is_none(), "a low and wide one may be a snipped error line: Claude decides");
    assert!(small_image(1200, 800).is_none());
}

#[test]
fn claude_cuts_signatures_and_images() {
    let msg = |body: &str| CleanMessage { from: "Luca <luca@vega.example>".into(), when: "09/12/2026 10:00".into(), body: body.into() };
    let messages = vec![msg("Buongiorno,\nil lavoro 58796 non arriva.\nGrazie\nLuca Bianchi\nResponsabile IT\nTel 0521 123456"), msg("Saluti\nLuca")];
    let img = |n: &str| CleanImage { name: n.into(), mime: "image/png".into(), data_url: String::new(), width: Some(800), height: Some(600), message: 0, inline: true, repeated: false, discarded: None };
    let images = [img("errore.png"), img("logo.png"), img("social.png")];
    let ctx = context("M12", &messages, &images.iter().collect::<Vec<_>>());
    assert!(ctx.contains("  3| Grazie") && ctx.contains("2. logo.png · 800×600 px"), "{ctx}");
    let a = parse("```json\n{\"firme\": [{\"messaggio\": 1, \"da_riga\": 3}, {\"messaggio\": 2, \"da_riga\": 1}], \"immagini\": [{\"n\": 1, \"utile\": true}, {\"n\": 2, \"utile\": false, \"motivo\": \"logo nella firma\"}]}\n```").unwrap();
    // Images sent: the 1st and the 2nd of the mail (the 3rd stayed out).
    let c = apply(&messages, 3, &[0, 1], &a);
    let text = c.text.unwrap();
    assert!(text.contains("il lavoro 58796 non arriva.") && !text.contains("Tel 0521"), "{text}");
    assert!(text.contains("Saluti\nLuca"), "a message that would be left empty keeps its lines");
    assert_eq!(c.signatures, 1);
    assert_eq!(c.discard, vec![None, Some("logo nella firma".into()), None]);
    assert!(parse("non so").is_err());
}

/// With Claude Code for real (Haiku): `CONNECTOR_CLAUDE_IMAGES` = a folder with errore.png,
/// logo.png and linkedin.png (the error screenshot is kept, the logo and the icon left out).
#[tokio::test]
async fn claude_sees_the_images() {
    let Ok(dir) = std::env::var("CONNECTOR_CLAUDE_IMAGES") else { return };
    use base64::Engine;
    let names = ["logo.png", "errore.png", "linkedin.png"];
    let images: Vec<CleanImage> = names
        .iter()
        .map(|n| {
            let b = std::fs::read(std::path::Path::new(&dir).join(n)).unwrap();
            let (w, h) = image_size(&b).unwrap();
            CleanImage { name: n.to_string(), mime: "image/png".into(), data_url: format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&b)), width: Some(w), height: Some(h), message: 0, inline: true, repeated: false, discarded: None }
        })
        .collect();
    let messages = vec![CleanMessage { from: "Giorgio <g@vega.example>".into(), when: "09/12/2026 10:12".into(), body: "Buongiorno,\nil lavoro 58796 della M12 non è in export_jobs.\nAllego la schermata dell'errore.\nCordiali saluti\nGiorgio Bianchi\nResponsabile Produzione\nTel 0521 123456".into() }];
    let payload: Vec<(String, String)> = images.iter().map(|i| ("image/png".into(), i.data_url.split_once("base64,").unwrap().1.to_string())).collect();
    let req = connector_lib::ai::AiRequest { task: connector_lib::ai::AiTask::MailClean, context: context("Lavoro 58796", &messages, &images.iter().collect::<Vec<_>>()), question: None, model: "haiku".into(), mask: true, truncated: false };
    let answer = connector_lib::ai::ask_text_with_images(req, &payload).await.unwrap();
    let c = apply(&messages, 3, &[0, 1, 2], &parse(&answer).unwrap());
    assert!(c.discard[0].is_some() && c.discard[1].is_none() && c.discard[2].is_some(), "{answer}");
    assert!(!c.text.unwrap().contains("0521"), "{answer}");
}
